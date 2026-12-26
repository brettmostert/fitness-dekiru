//! Speaks training phrases with our own voices and writes down what Parakeet hears, so the
//! decision model learns from real recognition mistakes.
//!
//! usage: roundtrip <tts2 dir> <asr dir> <in.tsv> <out.tsv> [copies]
//! in: screen<TAB>heard<TAB>want   out: screen<TAB>recognised<TAB>want<TAB>original<TAB>voice
use sherpa_onnx::*;
use std::io::Write;

/// A tiny xorshift so runs repeat without pulling in a crate.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        (self.next() % 1_000_000) as f32 / 1_000_000.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn gauss(&mut self) -> f32 {
        let (a, b) = (self.f().max(1e-6), self.f());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }
}

fn number(n: u32) -> String {
    const W: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const T: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    match n {
        0..=19 => W[n as usize].into(),
        20..=99 if n.is_multiple_of(10) => T[(n / 10) as usize].into(),
        20..=99 => format!("{} {}", T[(n / 10) as usize], W[(n % 10) as usize]),
        _ => n.to_string(),
    }
}

/// Digits to words, as the app does before speaking.
fn words(l: &str) -> String {
    l.split(' ')
        .map(|w| {
            let num: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
            let rest: String = w.chars().skip_while(|c| c.is_ascii_digit()).collect();
            match num.parse::<u32>() {
                Ok(n) => format!("{}{rest}", number(n)),
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn phonemize(lex: &std::collections::HashMap<String, String>, text: &str) -> Vec<Vec<i32>> {
    let mut cur = String::new();
    for raw in text.split_whitespace() {
        let w: String = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase();
        for p in w.split('-') {
            let ph = lex.get(p).or_else(|| lex.get(p.trim_end_matches("'s")));
            if let Some(ph) = ph {
                cur.push_str(ph);
                cur.push(' ');
            }
        }
        if raw.ends_with([',', '.', '?', '!']) {
            cur = cur.trim_end().to_string();
            cur.push(raw.chars().last().unwrap());
            cur.push(' ');
        }
    }
    vec![cur.trim().chars().map(|c| c as i32).collect()]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, asr, input, output) = (&a[1], &a[2], &a[3], &a[4]);
    let copies: usize = a.get(5).and_then(|c| c.parse().ok()).unwrap_or(1);
    let mut rc = OfflineRecognizerConfig::default();
    let p = format!("{asr}/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8");
    rc.model_config.transducer.encoder = Some(format!("{p}/encoder.int8.onnx"));
    rc.model_config.transducer.decoder = Some(format!("{p}/decoder.int8.onnx"));
    rc.model_config.transducer.joiner = Some(format!("{p}/joiner.int8.onnx"));
    rc.model_config.model_type = Some("nemo_transducer".into());
    rc.model_config.tokens = Some(format!("{p}/tokens.txt"));
    rc.model_config.num_threads = 4;
    let rec = OfflineRecognizer::create(&rc).expect("asr");

    let lex: std::collections::HashMap<String, String> = std::fs::read_to_string(format!("{dir}/piper-lexicon.txt"))
        .expect("piper lexicon")
        .lines()
        .filter_map(|l| {
            let mut it = l.split(' ');
            let w = it.next()?;
            Some((w.to_string(), it.collect::<String>()))
        })
        .collect();

    // (name, tts, voices). Piper three ways, Supertonic and Kokoro with many speakers.
    let mut engines: Vec<(String, OfflineTts, i32)> = Vec::new();
    for v in ["en_US-amy-medium", "en_US-lessac-medium", "en_GB-alan-medium"] {
        let mut c = OfflineTtsConfig::default();
        c.model.num_threads = 4;
        let d = format!("{dir}/vits-piper-{v}");
        c.model.vits.model = Some(format!("{d}/{v}.onnx"));
        c.model.vits.tokens = Some(format!("{d}/tokens.txt"));
        c.model.vits.noise_scale = 0.667;
        c.model.vits.noise_scale_w = 0.8;
        c.model.vits.length_scale = 1.0;
        engines.push((format!("piper-{v}"), OfflineTts::create(&c).expect("piper"), 1));
    }
    {
        let mut c = OfflineTtsConfig::default();
        c.model.num_threads = 4;
        let d = format!("{dir}/sherpa-onnx-supertonic-3-tts-int8-2026-05-11");
        let s = &mut c.model.supertonic;
        s.duration_predictor = Some(format!("{d}/duration_predictor.int8.onnx"));
        s.text_encoder = Some(format!("{d}/text_encoder.int8.onnx"));
        s.vector_estimator = Some(format!("{d}/vector_estimator.int8.onnx"));
        s.vocoder = Some(format!("{d}/vocoder.int8.onnx"));
        s.tts_json = Some(format!("{d}/tts.json"));
        s.unicode_indexer = Some(format!("{d}/unicode_indexer.bin"));
        s.voice_style = Some(format!("{d}/voice.bin"));
        engines.push(("supertonic".into(), OfflineTts::create(&c).expect("supertonic"), 10));
    }
    {
        let mut c = OfflineTtsConfig::default();
        c.model.num_threads = 4;
        let d = format!("{dir}/kokoro-int8-multi-lang-v1_0");
        let k = &mut c.model.kokoro;
        k.model = Some(format!("{d}/model.int8.onnx"));
        k.voices = Some(format!("{d}/voices.bin"));
        k.tokens = Some(format!("{d}/tokens.txt"));
        k.lexicon = Some(format!("{d}/lexicon-us-en.txt"));
        k.length_scale = 1.0;
        engines.push(("kokoro".into(), OfflineTts::create(&c).expect("kokoro"), 28));
    }
    // Kokoro is the slowest; give it fewer lines. Weights per engine, in the order above.
    let weights = [2.0f32, 2.0, 2.0, 3.0, 1.5];
    let total: f32 = weights.iter().sum();

    let mut rng = Rng(0x9E3779B97F4A7C15);
    let text = std::fs::read_to_string(input).expect("input");
    let mut out = std::fs::File::create(output).expect("output");
    let lines: Vec<&str> = text.lines().collect();
    let t0 = std::time::Instant::now();
    let mut changed = 0;
    let mut n = 0;
    for (i, line) in lines.iter().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let (screen, heard, want) = (f[0], f[1], f[2]);
        for _ in 0..copies {
            let mut x = rng.f() * total;
            let mut e = 0;
            while x > weights[e] {
                x -= weights[e];
                e += 1;
            }
            let (name, tts, voices) = &engines[e];
            let sid = rng.below(*voices as usize) as i32;
            let speed = 0.85 + rng.f() * 0.35;
            let spoken = if name == "supertonic" { heard.to_string() } else { words(heard) };
            let mut g = GenerationConfig { sid, speed, ..Default::default() };
            if name.starts_with("piper") {
                g.phoneme_codepoints = Some(phonemize(&lex, &spoken));
            }
            let Some(au) = tts.generate_with_config(&spoken, &g, None::<fn(&[f32], f32) -> bool>) else { continue };
            let rs = LinearResampler::create(au.sample_rate(), 16000).unwrap();
            let mut pcm = rs.resample(au.samples(), true);
            // Quieter or louder, plus room noise from barely there to a busy gym (SNR 8 to 40 dB).
            let peak = pcm.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-4);
            let gain = (0.15 + rng.f() * 0.8) / peak;
            let rms = (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32).sqrt() * gain;
            let snr = 8.0 + rng.f() * 32.0;
            let noise = rms / 10f32.powf(snr / 20.0);
            let mut hum = 0.0f32;
            for s in pcm.iter_mut() {
                hum = 0.97 * hum + 0.03 * rng.gauss();
                *s = *s * gain + noise * (0.6 * rng.gauss() + 2.0 * hum);
            }
            let lead: Vec<f32> = (0..1600).map(|_| noise * rng.gauss() * 0.6).collect();
            let mut clip = lead.clone();
            clip.extend_from_slice(&pcm);
            clip.extend_from_slice(&lead);
            let s = rec.create_stream();
            s.accept_waveform(16000, &clip);
            rec.decode(&s);
            let got = s.get_result().map(|r| r.text.trim().to_string()).unwrap_or_default();
            let norm = |t: &str| t.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>();
            if norm(&got).split_whitespace().collect::<Vec<_>>() != norm(&spoken).split_whitespace().collect::<Vec<_>>() {
                changed += 1;
            }
            n += 1;
            writeln!(out, "{screen}\t{got}\t{want}\t{heard}\t{name}/{sid}/{speed:.2}/{snr:.0}dB").unwrap();
        }
        if i % 200 == 0 {
            eprintln!("{i}/{} lines, {:.0} s, {changed}/{n} heard differently", lines.len(), t0.elapsed().as_secs_f32());
        }
    }
    eprintln!("done: {n} clips in {:.0} s, {changed} heard differently", t0.elapsed().as_secs_f32());
}
