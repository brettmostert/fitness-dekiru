//! Working out what was meant: a small decision model (Laya, fine-tuned on workout commands)
//! scores each command that makes sense on the current screen and says how sure it is. It is
//! not a chat model: it never writes text, only picks among the options it is given, in a
//! single pass of a 300M-parameter encoder (4-bit, about 175 MB, 100–250 ms on a phone-class CPU).
//!
//! The folder holds the model, its tokenizer, and `decider.json`: the exact wording it was
//! trained with and the commands each screen allows, so the prompt here can't drift from training.
#![cfg_attr(not(feature = "voice"), allow(unused_imports, dead_code))]
use std::collections::HashMap;
use std::path::Path;

#[cfg(feature = "voice")]
use ort::session::Session;
#[cfg(feature = "voice")]
use ort::value::Tensor;
#[cfg(feature = "voice")]
use tokenizers::Tokenizer;

/// The command model's folder, inside the models folder.
pub const DIR: &str = "kb-commands-v1";

// sherpa-onnx links onnxruntime statically; `ort` is handed that copy rather than loading its own.
#[cfg(feature = "voice")]
unsafe extern "C" {
    fn OrtGetApiBase() -> *const ort_sys::OrtApiBase;
}

#[cfg(feature = "voice")]
fn use_linked_onnxruntime() -> Result<(), String> {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ok = *ONCE.get_or_init(|| unsafe {
        let base = OrtGetApiBase();
        if base.is_null() {
            return false;
        }
        let api = ((*base).GetApi)(ort_sys::ORT_API_VERSION);
        if api.is_null() {
            return false;
        }
        ort::set_api((*api).clone());
        true
    });
    if ok { Ok(()) } else { Err("onnxruntime is too old for the command model".into()) }
}

#[cfg(feature = "voice")]
#[derive(serde::Deserialize)]
struct Prompt {
    /// With `{screen}` and `{heard}`.
    state: String,
    instructions: String,
    /// Command → its description, as trained.
    options: HashMap<String, String>,
    /// Screen prefix ("Resting", "Set in progress", …) → its own commands, before `common`.
    phases: Vec<(String, Vec<String>)>,
    common: Vec<String>,
    temperature: f32,
}

/// What the model made of a phrase.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub intent: String,
    /// Probability of `intent`, 0 to 1.
    pub p: f32,
    /// The next most likely command and its probability, for "did you mean…".
    pub second: Option<(String, f32)>,
}

/// The question half of the model's input: token ids, where each option's [MASK] sits, the options.
#[cfg(feature = "voice")]
type Head = (Vec<i64>, Vec<i64>, Vec<String>);

#[cfg(feature = "voice")]
pub struct Decider {
    session: Session,
    tok: Tokenizer,
    /// Tokenizer id → model row: the model keeps only the vocabulary English needs.
    vmap: Vec<i32>,
    cls: i64,
    sep: i64,
    mask: i64,
    unk: i64,
    prompt: Prompt,
    /// Options rendered and tokenized once per screen kind.
    heads: HashMap<String, Head>,
}

/// ONNX Runtime allows one environment per process: made once, shared by every load (the coach
/// restarts when the voice changes or the audio comes back).
#[cfg(feature = "voice")]
fn environment() -> Result<ort::environment::Environment, String> {
    static ENV: std::sync::OnceLock<Result<ort::environment::Environment, String>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| ort::init().with_name("kb-commands").build().map_err(|e| e.to_string())).clone()
}

#[cfg(feature = "voice")]
impl Decider {
    pub fn installed(models: &Path) -> bool {
        let d = models.join(DIR);
        ["model.onnx", "tokenizer.json", "vocab_map.bin", "decider.json"].iter().all(|f| d.join(f).exists())
    }

    pub fn load(models: &Path, threads: usize) -> Result<Decider, String> {
        let d = models.join(DIR);
        use_linked_onnxruntime()?;
        let prompt: Prompt =
            serde_json::from_str(&std::fs::read_to_string(d.join("decider.json")).map_err(|e| e.to_string())?).map_err(|e| format!("decider.json: {e}"))?;
        let mut tok = Tokenizer::from_file(d.join("tokenizer.json")).map_err(|e| format!("tokenizer: {e}"))?;
        tok.with_truncation(None).map_err(|e| e.to_string())?;
        let id = |s: &str| tok.token_to_id(s).map(i64::from).ok_or(format!("tokenizer has no {s}"));
        let (cls, sep, mask, unk) = (id("<bos>")?, id("<eos>")?, id("<mask>")?, id("<unk>")?);
        let vmap: Vec<i32> =
            std::fs::read(d.join("vocab_map.bin")).map_err(|e| e.to_string())?.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect();
        let env = environment()?;
        let err = |e: &dyn std::fmt::Display| format!("command model: {e}");
        let session = Session::builder(&env)
            .map_err(|e| err(&e))?
            .with_intra_threads(threads)
            .map_err(|e| err(&e))?
            .commit_from_file(d.join("model.onnx"))
            .map_err(|e| err(&e))?;
        let unk = vmap.get(unk as usize).map_or(0, |&u| i64::from(u));
        Ok(Decider { session, tok, vmap, cls, sep, mask, unk, prompt, heads: HashMap::new() })
    }

    fn ids(&self, text: &str) -> Vec<i64> {
        let Ok(enc) = self.tok.encode(text, false) else { return Vec::new() };
        enc.get_ids().iter().map(|&i| self.vmap.get(i as usize).map_or(self.unk, |&m| i64::from(m))).collect()
    }

    /// The commands that make sense on this screen, in the order the model was trained with.
    pub fn options(&self, screen: &str) -> Vec<String> {
        let own = self.prompt.phases.iter().find(|(p, _)| screen.starts_with(p.as_str())).map(|(_, o)| o.clone()).unwrap_or_default();
        own.into_iter().chain(self.prompt.common.iter().cloned()).collect()
    }

    /// Laya's layout: [CLS] question [SEP] ([MASK] option)* [SEP] — the same for every phrase
    /// on a screen kind, so it is built once.
    fn head(&mut self, screen: &str) -> Head {
        let opts = self.options(screen);
        let key = opts.join(",");
        if let Some(h) = self.heads.get(&key) {
            return h.clone();
        }
        let mut ids = vec![self.cls];
        ids.extend(self.ids(&format!("choice question: {}", self.prompt.instructions)));
        ids.push(self.sep);
        let mut markers = Vec::new();
        for o in &opts {
            markers.push(ids.len() as i64);
            ids.push(self.mask);
            let desc = self.prompt.options.get(o).map(String::as_str).unwrap_or("");
            ids.extend(self.ids(&format!(" {o}: {desc}")).into_iter().take(48));
        }
        ids.push(self.sep);
        let h = (ids, markers, opts);
        self.heads.insert(key, h.clone());
        h
    }

    /// Which command `heard` most likely was, given what is on screen.
    pub fn decide(&mut self, screen: &str, heard: &str) -> Result<Decision, String> {
        let (mut ids, markers, opts) = self.head(screen);
        let state = self.prompt.state.replace("{screen}", screen).replace("{heard}", heard);
        ids.extend(self.ids(&state).into_iter().take(400));
        ids.push(self.sep);
        let (n, k) = (ids.len(), markers.len());
        let tensor = |shape: Vec<usize>, v: Vec<i64>| Tensor::from_array((shape, v)).map_err(|e| e.to_string());
        let inputs = ort::inputs![
            "input_ids" => tensor(vec![1, n], ids)?,
            "attention_mask" => tensor(vec![1, n], vec![1; n])?,
            "marker_pos" => tensor(vec![1, k], markers)?,
            "marker_mask" => Tensor::from_array(([1usize, k], vec![true; k])).map_err(|e| e.to_string())?,
            "qtype" => tensor(vec![1], vec![0])?,
        ];
        let out = self.session.run(inputs).map_err(|e| e.to_string())?;
        let (_, logits) = out["logits"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
        let p = softmax(&logits[..k.min(logits.len())], self.prompt.temperature.clamp(0.5, 5.0));
        let mut order: Vec<usize> = (0..p.len()).collect();
        order.sort_by(|&a, &b| p[b].total_cmp(&p[a]));
        let best = *order.first().ok_or("no options")?;
        Ok(Decision { intent: opts[best].clone(), p: p[best], second: order.get(1).map(|&i| (opts[i].clone(), p[i])) })
    }
}

#[cfg(feature = "voice")]
fn softmax(logits: &[f32], t: f32) -> Vec<f32> {
    let m = logits.iter().fold(f32::MIN, |a, &b| a.max(b));
    let e: Vec<f32> = logits.iter().map(|&l| ((l - m) / t).exp()).collect();
    let s: f32 = e.iter().sum();
    e.into_iter().map(|x| x / s).collect()
}

#[cfg(all(test, feature = "voice"))]
mod tests {
    use super::*;

    #[test]
    fn softmax_sums_to_one_and_keeps_order() {
        let p = softmax(&[2.0, 1.0, -1.0], 1.8);
        assert!((p.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(p[0] > p[1] && p[1] > p[2]);
    }

    /// Needs the model: `DEKIRU_MODELS` pointing at a folder with kb-commands-v1.
    #[test]
    #[ignore]
    fn understands_tired_phrasing() {
        let dir = std::path::PathBuf::from(std::env::var("DEKIRU_MODELS").expect("DEKIRU_MODELS"));
        let mut d = Decider::load(&dir, 4).expect("load");
        // The coach restarts (a new voice, the audio back): the model loads again in the process.
        drop(Decider::load(&dir, 1).expect("load again"));
        let rest = "Resting after Goblet squat set 2 of 3. Next: Goblet squat set 3 of 3";
        let work = "Set in progress: Two-hand swing, set 2 of 4, target 12-15 reps, 16 kg";
        for (screen, heard, want) in [
            (work, "that's me done", "end_set"),
            (rest, "give me another minute", "more_rest"),
            (rest, "I did ten with the twenty", "log"),
            (work, "honey can you grab the door", "not_for_coach"),
        ] {
            let got = d.decide(screen, heard).expect("decide");
            assert_eq!(got.intent, want, "{heard:?} -> {got:?}");
        }
    }
}
