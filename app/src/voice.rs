//! The voice coach: speaks cues and listens for commands, all on this machine.
//!
//! One worker thread owns the models and the audio. Speech is made with Piper, Supertonic or
//! Kokoro (switchable; each downloaded only when chosen), played through a [`Duplex`]: Rune's
//! echo-cancelled [`rune::Voice`] on the desktop, AAudio on Android (`android_audio.rs`, as Rune
//! has no Android voice unit yet); the microphone feeds Silero, which cuts out the
//! stretches that are speech, and each is turned into text with Parakeet. The worker never
//! decides what a phrase means: it hands the text back, and the app parses it.
//!
//! While the coach is talking the microphone is ignored (and for a short tail after), so it never
//! takes its own words for a command.
#![cfg_attr(not(feature = "voice"), allow(unused_imports, dead_code))]

#[cfg(feature = "voice")]
use sherpa_onnx::{
    GenerationConfig, LinearResampler, OfflineRecognizer, OfflineRecognizerConfig, OfflineTts, OfflineTtsConfig, VadModelConfig, VoiceActivityDetector,
};
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The audio rate of the duplex voice unit, and of what the recogniser wants.
const IO_RATE: u32 = 48_000;
const ASR_RATE: i32 = 16_000;
/// Silero works on windows of this many 16 kHz samples.
const VAD_WINDOW: usize = 512;
/// Audio kept before each stretch of speech, so its first sound isn't clipped.
const PREROLL: usize = ASR_RATE as usize / 4;
/// The mic stays ignored this long after the coach stops talking: the room's echo. Short, so a
/// quick one-word answer is caught (the voice unit cancels the coach's own voice anyway).
const TAIL: Duration = Duration::from_millis(150);
/// How often the loudness of what's being said is passed on (and the player redrawn) while the
/// coach speaks or speech comes in.
const LEVEL_EVERY: Duration = Duration::from_millis(70);

/// A stretch of microphone audio's loudness, 0 to 1: its RMS on a 50 dB scale, so a quiet voice
/// still moves the indicator and a loud one fills it.
fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let rms = (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt();
    ((20.0 * rms.max(1e-6).log10() + 55.0) / 50.0).clamp(0.0, 1.0)
}

/// A file or archive of model files, downloaded once.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub title: String,
    pub url: String,
    pub mb: u32,
    /// What is there when it is installed, relative to the models folder.
    pub check: String,
    /// A .tar.bz2 to unpack, or a single file saved as `check`.
    pub archive: bool,
}

/// Downloads come only from the sherpa-onnx releases, and its author's model pages.
const SOURCES: [&str; 2] = ["https://github.com/k2-fsa/sherpa-onnx/releases/download/", "https://huggingface.co/csukuangfj/"];
const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
const LISTEN_DIR: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8";
const SUPERTONIC_DIR: &str = "sherpa-onnx-supertonic-3-tts-int8-2026-05-11";
const KOKORO_DIR: &str = "kokoro-int8-multi-lang-v1_0";

fn pack(title: &str, url: String, mb: u32, check: &str, archive: bool) -> Pack {
    Pack { title: title.into(), url, mb, check: check.into(), archive }
}

/// What listening needs, whatever the voice.
fn base_packs() -> Vec<Pack> {
    vec![
        pack("Speech detection (Silero)", format!("{RELEASES}/asr-models/silero_vad.onnx"), 1, "silero_vad.onnx", false),
        pack(
            "Speech recognition (Parakeet TDT 0.6B v2)",
            format!("{RELEASES}/asr-models/{LISTEN_DIR}.tar.bz2"),
            482,
            &format!("{LISTEN_DIR}/tokens.txt"),
            true,
        ),
    ]
}

/// The speech engines the coach can talk with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Piper,
    Supertonic,
    Kokoro,
}

/// One voice of an engine.
pub struct Voice {
    pub name: &'static str,
    /// Piper: the model ("en_US-amy-medium"); each Piper voice is its own download.
    pub model: &'static str,
    /// Speaker number within the model.
    pub sid: i32,
}

const fn v(name: &'static str, model: &'static str, sid: i32) -> Voice {
    Voice { name, model, sid }
}

const PIPER: [Voice; 9] = [
    v("Amy (US)", "en_US-amy-medium", 0),
    v("Lessac (US)", "en_US-lessac-medium", 0),
    v("Kristin (US)", "en_US-kristin-medium", 0),
    v("Ryan (US)", "en_US-ryan-medium", 0),
    v("John (US)", "en_US-john-medium", 0),
    v("Alba (GB)", "en_GB-alba-medium", 0),
    v("Cori (GB)", "en_GB-cori-medium", 0),
    v("Alan (GB)", "en_GB-alan-medium", 0),
    v("Northern English (GB)", "en_GB-northern_english_male-medium", 0),
];
const SUPERTONIC: [Voice; 10] =
    [v("1", "", 0), v("2", "", 1), v("3", "", 2), v("4", "", 3), v("5", "", 4), v("6", "", 5), v("7", "", 6), v("8", "", 7), v("9", "", 8), v("10", "", 9)];
const KOKORO: [Voice; 28] = [
    v("Heart (US)", "", 3),
    v("Alloy (US)", "", 0),
    v("Aoede (US)", "", 1),
    v("Bella (US)", "", 2),
    v("Jessica (US)", "", 4),
    v("Kore (US)", "", 5),
    v("Nicole (US)", "", 6),
    v("Nova (US)", "", 7),
    v("River (US)", "", 8),
    v("Sarah (US)", "", 9),
    v("Sky (US)", "", 10),
    v("Adam (US)", "", 11),
    v("Echo (US)", "", 12),
    v("Eric (US)", "", 13),
    v("Fenrir (US)", "", 14),
    v("Liam (US)", "", 15),
    v("Michael (US)", "", 16),
    v("Onyx (US)", "", 17),
    v("Puck (US)", "", 18),
    v("Santa (US)", "", 19),
    v("Alice (GB)", "", 20),
    v("Emma (GB)", "", 21),
    v("Isabella (GB)", "", 22),
    v("Lily (GB)", "", 23),
    v("Daniel (GB)", "", 24),
    v("Fable (GB)", "", 25),
    v("George (GB)", "", 26),
    v("Lewis (GB)", "", 27),
];

impl Engine {
    pub const ALL: [Engine; 3] = [Engine::Piper, Engine::Supertonic, Engine::Kokoro];

    pub fn key(self) -> &'static str {
        match self {
            Engine::Piper => "piper",
            Engine::Supertonic => "supertonic",
            Engine::Kokoro => "kokoro",
        }
    }

    pub fn from_key(k: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|e| e.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::Piper => "Piper",
            Engine::Supertonic => "Supertonic",
            Engine::Kokoro => "Kokoro",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Engine::Piper => "Fast and clear, light enough for phones. 67 MB a voice. MIT; voices vary (see each model card).",
            Engine::Supertonic => "Clear, about a second to start a line. 129 MB for all 10 voices. OpenRAIL-M.",
            Engine::Kokoro => "The most natural, but slow: several seconds per line. 132 MB for 28 English voices. Apache 2.0.",
        }
    }

    pub fn voices(self) -> &'static [Voice] {
        match self {
            Engine::Piper => &PIPER,
            Engine::Supertonic => &SUPERTONIC,
            Engine::Kokoro => &KOKORO,
        }
    }
}

/// What a voice needs on disk, besides the base packs.
pub fn voice_packs(engine: Engine, voice: usize) -> Vec<Pack> {
    let vo = &engine.voices()[voice.min(engine.voices().len() - 1)];
    match engine {
        Engine::Piper => {
            let gb = vo.model.starts_with("en_GB");
            let lex = if gb { "lexicon-gb-en.txt" } else { "lexicon-us-en.txt" };
            vec![
                pack(
                    &format!("Piper voice: {}", vo.name),
                    format!("{RELEASES}/tts-models/vits-piper-{}.tar.bz2", vo.model),
                    67,
                    &format!("vits-piper-{0}/{0}.onnx", vo.model),
                    true,
                ),
                pack(
                    if gb { "Pronunciation dictionary (GB English)" } else { "Pronunciation dictionary (US English)" },
                    format!("https://huggingface.co/csukuangfj/kokoro-multi-lang-v1_0/resolve/main/{lex}"),
                    6,
                    lex,
                    false,
                ),
            ]
        }
        Engine::Supertonic => {
            vec![pack(
                "Voices: Supertonic 3",
                format!("{RELEASES}/tts-models/{SUPERTONIC_DIR}.tar.bz2"),
                129,
                &format!("{SUPERTONIC_DIR}/vocoder.int8.onnx"),
                true,
            )]
        }
        Engine::Kokoro => {
            vec![pack("Voices: Kokoro", format!("{RELEASES}/tts-models/{KOKORO_DIR}.tar.bz2"), 132, &format!("{KOKORO_DIR}/model.int8.onnx"), true)]
        }
    }
}

/// Everything not yet downloaded for listening and this voice.
pub fn missing(dir: &Path, style: &VoiceStyle) -> Vec<Pack> {
    let mut all = base_packs();
    all.extend(voice_packs(style.engine, style.voice));
    all.retain(|p| !dir.join(&p.check).exists());
    all
}

pub fn installed(dir: &Path, style: &VoiceStyle) -> bool {
    missing(dir, style).is_empty()
}

/// The voice to use: the one asked for if it is here, else any voice that is.
pub fn usable(dir: &Path, wanted: VoiceStyle) -> Option<VoiceStyle> {
    if installed(dir, &wanted) {
        return Some(wanted);
    }
    Engine::ALL
        .into_iter()
        .flat_map(|e| (0..e.voices().len()).map(move |i| VoiceStyle { engine: e, voice: i, speed: wanted.speed }))
        .find(|st| installed(dir, st))
}

/// Where models live: `DEKIRU_MODELS`, else a folder beside the database.
pub fn models_dir() -> PathBuf {
    if let Ok(p) = std::env::var("DEKIRU_MODELS") {
        return p.into();
    }
    crate::data::db_path().parent().map_or_else(|| PathBuf::from("models"), |d| d.join("models"))
}

/// Appends a line to voice.log beside the database, for when the coach misbehaves.
pub fn log(line: &str) {
    use std::io::Write;
    if cfg!(test) {
        return;
    }
    let path = crate::data::db_path().with_file_name("voice.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {line}", crate::data::now_ms());
    }
}

/// Whether to keep recordings of what was said, and its words in voice.log: off unless turned on
/// in Settings (`voice.keep_clips`), for checking recognition against a real voice and room.
pub static KEEP_RECORDINGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn keeping() -> bool {
    KEEP_RECORDINGS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Where kept recordings go: beside the database.
pub fn clips_dir() -> PathBuf {
    crate::data::db_path().with_file_name("voice-clips")
}

/// How many recordings are kept.
pub fn clip_count() -> usize {
    std::fs::read_dir(clips_dir()).map_or(0, |d| d.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x == "wav")).count())
}

/// Deletes every kept recording.
pub fn delete_clips() {
    if let Ok(d) = std::fs::read_dir(clips_dir()) {
        for e in d.filter_map(Result::ok) {
            if e.path().extension().is_some_and(|x| x == "wav") {
                std::fs::remove_file(e.path()).ok();
            }
        }
    }
}

/// Keeps the last few utterances as 16 kHz WAV files beside the database, when recordings are
/// turned on. Returns the file name.
fn save_clip(audio: &[f32]) -> String {
    const KEEP: usize = 50;
    if cfg!(test) || !keeping() {
        return String::new();
    }
    let dir = clips_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return String::new();
    }
    let name = format!("{}.wav", crate::data::now_ms());
    let mut b = Vec::with_capacity(44 + audio.len() * 2);
    let data_len = (audio.len() * 2) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&(ASR_RATE as u32).to_le_bytes());
    b.extend_from_slice(&(ASR_RATE as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for x in audio {
        b.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    let _ = std::fs::write(dir.join(&name), b);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut all: Vec<_> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "wav")).collect();
        all.sort();
        for old in all.iter().take(all.len().saturating_sub(KEEP)) {
            let _ = std::fs::remove_file(old);
        }
    }
    name
}

/// How a download is going.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub current: String,
    pub finished: bool,
    pub error: Option<String>,
}

/// Downloads `packs` into `dir` on a thread, waking the app as it goes.
pub fn download(dir: PathBuf, packs: Vec<Pack>, wake: Option<rune::Waker>) -> Arc<Mutex<Progress>> {
    let progress = Arc::new(Mutex::new(Progress { total: packs.iter().map(|p| u64::from(p.mb) * 1_000_000).sum(), ..Default::default() }));
    let p = Arc::clone(&progress);
    std::thread::spawn(move || {
        let result = (|| -> Result<(), String> {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            for pack in packs.iter().filter(|p| !dir.join(&p.check).exists()) {
                p.lock().unwrap().current = pack.title.clone();
                fetch(pack, &dir, &p, wake.as_ref())?;
            }
            Ok(())
        })();
        let mut g = p.lock().unwrap();
        g.finished = true;
        g.error = result.err();
        drop(g);
        if let Some(w) = &wake {
            w();
        }
    });
    progress
}

/// Counts bytes as they are read, for the progress bar.
#[cfg(feature = "voice")]
struct Counting<'a, R> {
    inner: R,
    progress: &'a Mutex<Progress>,
    wake: Option<&'a rune::Waker>,
    since_wake: u64,
}

#[cfg(feature = "voice")]
impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.progress.lock().unwrap().done += n as u64;
        self.since_wake += n as u64;
        if self.since_wake > 1_000_000 {
            self.since_wake = 0;
            if let Some(w) = self.wake {
                w();
            }
        }
        Ok(n)
    }
}

#[cfg(not(feature = "voice"))]
fn fetch(pack: &Pack, _: &Path, _: &Mutex<Progress>, _: Option<&rune::Waker>) -> Result<(), String> {
    Err(format!("{}: voice isn't in this build", pack.title))
}

#[cfg(feature = "voice")]
fn fetch(pack: &Pack, dir: &Path, progress: &Mutex<Progress>, wake: Option<&rune::Waker>) -> Result<(), String> {
    if !SOURCES.iter().any(|s| pack.url.starts_with(s)) {
        return Err(format!("{}: not a known model source", pack.title));
    }
    let resp = ureq::get(&pack.url).call().map_err(|e| format!("{}: {e}", pack.title))?;
    let body = Counting { inner: resp.into_reader(), progress, wake, since_wake: 0 };
    // Unpack beside the final place, then move in, so a half download never looks installed.
    let tmp = dir.join(".partial");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    if pack.archive {
        let mut archive = tar::Archive::new(bzip2::read::BzDecoder::new(body));
        // `unpack` refuses entries that would land outside `tmp`.
        archive.unpack(&tmp).map_err(|e| format!("{}: {e}", pack.title))?;
        let top = pack.check.split('/').next().unwrap_or_default();
        let _ = std::fs::remove_dir_all(dir.join(top));
        std::fs::rename(tmp.join(top), dir.join(top)).map_err(|e| e.to_string())?;
    } else {
        let mut body = body;
        let mut f = std::fs::File::create(tmp.join(&pack.check)).map_err(|e| e.to_string())?;
        std::io::copy(&mut body, &mut f).map_err(|e| e.to_string())?;
        std::fs::rename(tmp.join(&pack.check), dir.join(&pack.check)).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

/// How the coach is doing, for the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Loading,
    Ready,
    Failed(String),
}

#[derive(Default)]
pub struct Shared {
    pub status: Status,
    pub speaking: bool,
    pub listening: bool,
    /// Speech is coming in right now.
    pub hearing: bool,
    /// Listening is on, but the microphone wasn't allowed (Android).
    pub mic_denied: bool,
    /// How loud the coach's voice (while it speaks) or the microphone (while it hears you) has
    /// been lately, 0 to 1, newest last: one per [`LEVEL_EVERY`], for the player's indicator.
    pub levels: [f32; 5],
    /// Counts the worker's changes to all this, each with a wake: the app redraws when it moved.
    updates: u64,
    heard: VecDeque<Heard>,
    /// The screen in a line (`coach::screen_line`), for the command model.
    screen: Option<String>,
}

/// A phrase heard, with what the command model made of it when it is installed.
#[derive(Clone, Debug)]
pub struct Heard {
    pub text: String,
    pub decision: Option<crate::decide::Decision>,
}

enum Cmd {
    Say(String),
    /// Stop talking and drop what was queued.
    Hush,
    Listen(bool),
    Voice(VoiceStyle),
    Quit,
}

/// The running coach. Dropping it stops the worker and frees the microphone.
pub struct Coach {
    tx: Sender<Cmd>,
    pub shared: Arc<Mutex<Shared>>,
    /// Signalled when the worker has stopped.
    done: Receiver<()>,
    /// The worker's [`Shared::updates`] when the app last looked.
    seen: std::sync::atomic::AtomicU64,
}

impl Drop for Coach {
    /// Stops the worker and waits a moment for it, so speech is rarely being made as the app
    /// exits; never long, since closing the audio unit can stall (a permission prompt, a device
    /// change) and the screen must not.
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        let _ = self.done.recv_timeout(Duration::from_millis(1_500));
    }
}

/// A handle that only speaks, for the player to hold.
#[derive(Clone)]
pub struct Mouth(Sender<Cmd>);

impl Mouth {
    pub fn say(&self, text: impl Into<String>) {
        let _ = self.0.send(Cmd::Say(text.into()));
    }

    pub fn hush(&self) {
        let _ = self.0.send(Cmd::Hush);
    }
}

/// What the coach sounds like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceStyle {
    pub engine: Engine,
    /// Index into `engine.voices()`.
    pub voice: usize,
    pub speed: f32,
}

/// The microphone and speaker as the worker uses them, mono at [`IO_RATE`].
pub(crate) trait Duplex {
    fn start(&mut self);
    fn stop(&mut self);
    /// Whether the microphone is wanted. Android asks for it only then, so a coach that only
    /// speaks never asks.
    fn listen(&mut self, _on: bool) {}
    /// Microphone samples since the last read, up to `buf.len()`, without waiting.
    fn read(&mut self, buf: &mut [f32]) -> usize;
    /// Room for this many more samples to play.
    fn free_frames(&self) -> usize;
    /// Samples given to play that haven't been heard yet.
    fn queued_frames(&self) -> usize;
    fn push(&mut self, samples: &[f32]);
    /// Stops what's playing.
    fn clear(&mut self);
    /// `Err` once the audio has stopped working (a device came or went): the worker opens it again.
    fn check(&mut self) -> Result<(), String>;
    /// The microphone was asked for and refused.
    fn mic_denied(&self) -> bool {
        false
    }
}

/// Rune's voice unit: one echo-cancelled duplex stream. (Not on Android, which has none.)
#[cfg_attr(target_os = "android", allow(dead_code))]
struct RuneDuplex(rune::Voice, rune::VoiceMic, rune::VoiceSpeaker);

impl Duplex for RuneDuplex {
    fn start(&mut self) {
        self.0.start();
    }

    fn stop(&mut self) {
        self.0.stop();
    }

    fn read(&mut self, buf: &mut [f32]) -> usize {
        self.1.read(buf)
    }

    fn free_frames(&self) -> usize {
        self.2.free_frames()
    }

    fn queued_frames(&self) -> usize {
        self.2.queued_frames()
    }

    fn push(&mut self, samples: &[f32]) {
        let _ = self.2.push(samples);
    }

    fn clear(&mut self) {
        self.2.clear();
    }

    fn check(&mut self) -> Result<(), String> {
        for e in self.0.take_events() {
            log(&format!("audio event: {e:?}"));
        }
        match self.0.state() {
            rune::VoiceState::Failed(e) => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn rune_duplex(v: Result<(rune::Voice, rune::VoiceMic, rune::VoiceSpeaker), rune::VoiceError>) -> Result<Box<dyn Duplex>, String> {
    v.map(|(v, m, s)| Box::new(RuneDuplex(v, m, s)) as Box<dyn Duplex>).map_err(|e| e.to_string())
}

type Open = Box<dyn FnMut() -> Result<Box<dyn Duplex>, String> + Send>;

impl Coach {
    /// Starts the coach with the models in `dir`, on the real microphone and speaker.
    pub fn start(dir: PathBuf, style: VoiceStyle, listen: bool, wake: Option<rune::Waker>) -> Coach {
        #[cfg(all(target_os = "android", feature = "voice"))]
        let open: Open = Box::new(|| crate::android_audio::open(IO_RATE));
        #[cfg(not(all(target_os = "android", feature = "voice")))]
        let open: Open = Box::new(|| rune_duplex(rune::Voice::open(rune::VoiceSpec::new(IO_RATE, 1).echo_cancellation(true))));
        Self::start_with(dir, style, listen, wake, open)
    }

    fn start_with(dir: PathBuf, style: VoiceStyle, listen: bool, wake: Option<rune::Waker>, open: Open) -> Coach {
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared { listening: listen, ..Default::default() }));
        let sh = Arc::clone(&shared);
        let (done_tx, done) = channel();
        std::thread::Builder::new()
            .name("kb-voice".into())
            .spawn(move || {
                #[cfg(feature = "voice")]
                let result = worker(&dir, style, rx, &sh, wake.as_ref(), open, &done_tx);
                #[cfg(not(feature = "voice"))]
                let result: Result<(), String> = {
                    let _ = (dir, style, rx, open);
                    Err("Voice isn't in this build yet".to_string())
                };
                if let Err(e) = result {
                    log(&format!("failed: {e}"));
                    let mut g = sh.lock().unwrap();
                    g.status = Status::Failed(e);
                    g.updates += 1;
                    drop(g);
                    if let Some(w) = &wake {
                        w();
                    }
                }
                let _ = done_tx.send(());
            })
            .expect("voice thread");
        Coach { tx, shared, done, seen: Default::default() }
    }

    /// Whether the worker has changed what the app shows (speaking, hearing, the levels, the
    /// status) since this was last asked.
    pub fn changed(&self) -> bool {
        let now = self.shared.lock().unwrap().updates;
        self.seen.swap(now, std::sync::atomic::Ordering::Relaxed) != now
    }

    pub fn mouth(&self) -> Mouth {
        Mouth(self.tx.clone())
    }

    pub fn say(&self, text: impl Into<String>) {
        let _ = self.tx.send(Cmd::Say(text.into()));
    }

    pub fn listen(&self, on: bool) {
        self.shared.lock().unwrap().listening = on;
        let _ = self.tx.send(Cmd::Listen(on));
    }

    pub fn set_voice(&self, style: VoiceStyle) {
        let _ = self.tx.send(Cmd::Voice(style));
    }

    /// Phrases heard since last asked, oldest first.
    pub fn take_heard(&self) -> Vec<Heard> {
        self.shared.lock().unwrap().heard.drain(..).collect()
    }

    /// What is on screen, so what is heard next is understood against it.
    pub fn set_screen(&self, line: Option<String>) {
        let mut sh = self.shared.lock().unwrap();
        if sh.screen != line {
            sh.screen = line;
        }
    }

    pub fn status(&self) -> Status {
        self.shared.lock().unwrap().status.clone()
    }
}

/// A loaded voice, and how to turn text into its audio at the voice unit's rate.
#[cfg(feature = "voice")]
struct Voicebox {
    tts: OfflineTts,
    style: VoiceStyle,
    /// Piper reads phonemes, looked up here.
    lex: Option<crate::phonemes::Lexicon>,
    to_io: LinearResampler,
}

#[cfg(feature = "voice")]
impl Voicebox {
    fn load(dir: &Path, style: VoiceStyle) -> Result<Voicebox, String> {
        let t0 = Instant::now();
        let p = |d: &str, n: &str| Some(dir.join(d).join(n).to_string_lossy().into_owned());
        let mut cfg = OfflineTtsConfig::default();
        cfg.model.num_threads = 2;
        let vo = &style.engine.voices()[style.voice.min(style.engine.voices().len() - 1)];
        let mut lex = None;
        match style.engine {
            Engine::Piper => {
                let d = format!("vits-piper-{}", vo.model);
                let m = &mut cfg.model.vits;
                m.model = p(&d, &format!("{}.onnx", vo.model));
                m.tokens = p(&d, "tokens.txt");
                m.noise_scale = 0.667;
                m.noise_scale_w = 0.8;
                m.length_scale = 1.0;
                let file = if vo.model.starts_with("en_GB") { "lexicon-gb-en.txt" } else { "lexicon-us-en.txt" };
                lex = Some(crate::phonemes::Lexicon::load(&dir.join(file), &dir.join(&d).join("tokens.txt"))?);
            }
            Engine::Supertonic => {
                let st = &mut cfg.model.supertonic;
                st.duration_predictor = p(SUPERTONIC_DIR, "duration_predictor.int8.onnx");
                st.text_encoder = p(SUPERTONIC_DIR, "text_encoder.int8.onnx");
                st.vector_estimator = p(SUPERTONIC_DIR, "vector_estimator.int8.onnx");
                st.vocoder = p(SUPERTONIC_DIR, "vocoder.int8.onnx");
                st.tts_json = p(SUPERTONIC_DIR, "tts.json");
                st.unicode_indexer = p(SUPERTONIC_DIR, "unicode_indexer.bin");
                st.voice_style = p(SUPERTONIC_DIR, "voice.bin");
            }
            Engine::Kokoro => {
                let k = &mut cfg.model.kokoro;
                k.model = p(KOKORO_DIR, "model.int8.onnx");
                k.voices = p(KOKORO_DIR, "voices.bin");
                k.tokens = p(KOKORO_DIR, "tokens.txt");
                let gb = vo.name.ends_with("(GB)");
                k.lexicon = p(KOKORO_DIR, if gb { "lexicon-gb-en.txt" } else { "lexicon-us-en.txt" });
                k.length_scale = 1.0;
            }
        }
        let tts = OfflineTts::create(&cfg).ok_or_else(|| format!("Couldn't load the {} voice", style.engine.label()))?;
        let to_io = LinearResampler::create(tts.sample_rate(), IO_RATE as i32).ok_or("resampler")?;
        log(&format!(
            "voice {} {} loaded in {} ms{}",
            style.engine.label(),
            vo.name,
            t0.elapsed().as_millis(),
            lex.as_ref().map(|l| format!(", {} words", l.len())).unwrap_or_default()
        ));
        Ok(Voicebox { tts, style, lex, to_io })
    }

    /// The line as audio at the voice unit's rate.
    fn make(&self, text: &str) -> Option<Vec<f32>> {
        let vo = &self.style.engine.voices()[self.style.voice.min(self.style.engine.voices().len() - 1)];
        let mut g = GenerationConfig { sid: vo.sid, speed: self.style.speed, ..Default::default() };
        let mut text = speakable(text);
        if self.style.engine != Engine::Supertonic {
            // Dictionaries hold words, not digits.
            text = dekiru_core::voice::numbers_in_words(&text);
        }
        if let Some(lex) = &self.lex {
            let spelled = lex.spelled(&text);
            if !spelled.is_empty() {
                log(&format!("not in the dictionary, spelled out: {}", spelled.join(", ")));
            }
            g.phoneme_codepoints = Some(lex.phonemes(&text));
        }
        let a = self.tts.generate_with_config(&text, &g, None::<fn(&[f32], f32) -> bool>)?;
        Some(self.to_io.resample(a.samples(), true))
    }
}

#[cfg(feature = "voice")]
fn recogniser(dir: &Path) -> Result<OfflineRecognizer, String> {
    let d = dir.join(LISTEN_DIR);
    let f = |n: &str| Some(d.join(n).to_string_lossy().into_owned());
    let mut cfg = OfflineRecognizerConfig::default();
    cfg.model_config.transducer.encoder = f("encoder.int8.onnx");
    cfg.model_config.transducer.decoder = f("decoder.int8.onnx");
    cfg.model_config.transducer.joiner = f("joiner.int8.onnx");
    cfg.model_config.model_type = Some("nemo_transducer".into());
    cfg.model_config.tokens = f("tokens.txt");
    cfg.model_config.num_threads = 4;
    OfflineRecognizer::create(&cfg).ok_or_else(|| "Couldn't load the speech recognition model".to_string())
}

#[cfg(feature = "voice")]
fn vad(dir: &Path) -> Result<VoiceActivityDetector, String> {
    let mut cfg = VadModelConfig::default();
    cfg.silero_vad.model = Some(dir.join("silero_vad.onnx").to_string_lossy().into_owned());
    // Short answers ("go", "six", "yes") are short: a little more sensitive, and a phrase ends
    // after 0.4 s of quiet.
    cfg.silero_vad.threshold = 0.45;
    cfg.silero_vad.min_silence_duration = 0.4;
    cfg.silero_vad.min_speech_duration = 0.15;
    cfg.silero_vad.max_speech_duration = 6.0;
    cfg.silero_vad.window_size = VAD_WINDOW as i32;
    cfg.sample_rate = ASR_RATE;
    cfg.num_threads = 1;
    VoiceActivityDetector::create(&cfg, 10.0).ok_or_else(|| "Couldn't load the speech detector".to_string())
}

/// Text made ready for the voice: digits it reads well, symbols it may not.
#[cfg_attr(not(feature = "voice"), allow(dead_code))]
fn speakable(text: &str) -> String {
    let text = text.replace('–', " to ").replace('×', " by ");
    // Short forms are said in full, whole words only: "Wed" is Wednesday, "16kg" is 16 kilos.
    let mut out = String::with_capacity(text.len() + 16);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.is_empty() {
            return;
        }
        let full = match word.as_str() {
            "Mon" => "Monday",
            "Tue" | "Tues" => "Tuesday",
            "Wed" => "Wednesday",
            "Thu" | "Thur" | "Thurs" => "Thursday",
            "Fri" => "Friday",
            "Sat" => "Saturday",
            "Sun" => "Sunday",
            "kg" | "kgs" => "kilos",
            w => w,
        };
        if full == "kilos" && out.ends_with(|c: char| c.is_ascii_digit()) {
            out.push(' ');
        }
        out.push_str(full);
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphabetic() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// A new voice, or only a new speed. A voice that won't load leaves the old one talking.
#[cfg(feature = "voice")]
fn switch_voice(dir: &Path, mouth: &mut Voicebox, st: VoiceStyle) {
    if (st.engine, st.voice) == (mouth.style.engine, mouth.style.voice) {
        mouth.style.speed = st.speed;
        return;
    }
    match Voicebox::load(dir, st) {
        Ok(v) => *mouth = v,
        Err(e) => log(&format!("voice switch failed: {e}")),
    }
}

#[cfg(feature = "voice")]
fn worker(
    dir: &Path,
    style: VoiceStyle,
    rx: Receiver<Cmd>,
    shared: &Mutex<Shared>,
    wake: Option<&rune::Waker>,
    mut open: Open,
    done: &Sender<()>,
) -> Result<(), String> {
    // Something the app shows has changed: count it, so the app knows to redraw, and wake it.
    let woke = || {
        shared.lock().unwrap().updates += 1;
        if let Some(w) = wake {
            w();
        }
    };
    let t0 = Instant::now();
    let mut mouth = Voicebox::load(dir, style)?;
    let rec = recogniser(dir)?;
    let vad = vad(dir)?;
    // Optional: without it, the word rules in dekiru-core decide alone.
    let mut decider = if crate::decide::Decider::installed(dir) {
        match crate::decide::Decider::load(dir, 4) {
            Ok(d) => Some(d),
            Err(e) => {
                log(&format!("command model not loaded: {e}"));
                None
            }
        }
    } else {
        None
    };
    log(&format!("models loaded in {} ms{}", t0.elapsed().as_millis(), if decider.is_some() { ", with the command model" } else { "" }));
    let mut audio = open().map_err(|e| format!("Couldn't open the microphone and speaker: {e}"))?;
    let mut listening = shared.lock().unwrap().listening;
    audio.listen(listening);
    audio.start();
    log("audio opened");
    let to_asr = LinearResampler::create(IO_RATE as i32, ASR_RATE).ok_or("resampler")?;
    let mut out: VecDeque<f32> = VecDeque::new();
    let mut said: VecDeque<String> = VecDeque::new();
    let mut quiet_since = Instant::now();
    let mut denied = false;
    let (mut loudest, mut level_at) = (0.0f32, Instant::now());
    // The loudness of the coach's speech, and when each stretch of it will be heard: worked out
    // as it goes to the speaker, behind whatever is queued there.
    let mut playing: VecDeque<(Instant, f32)> = VecDeque::new();
    let mut mic_buf = vec![0.0f32; IO_RATE as usize / 10];
    let mut pending: Vec<f32> = Vec::new();
    // Everything fed to the detector lately, so a segment can be cut out again with some lead-in:
    // `fed` counts samples given to the detector since it was reset, and `hist_start` is where
    // `hist` starts on that count (below zero for audio from before the mic opened).
    let mut hist: VecDeque<f32> = VecDeque::new();
    let mut fed: usize = 0;
    let mut hist_start: i64 = 0;
    // The last moment of mic audio while it was ignored: an answer that starts as the coach
    // finishes keeps its first sound.
    let mut gated: VecDeque<f32> = VecDeque::new();
    let mut open_mic = false;
    let mut was = (false, false);
    // Reopens that failed again soon after: past a few, the audio is truly broken.
    let mut reopened_at: Option<Instant> = None;
    let mut streak = 0;
    shared.lock().unwrap().status = Status::Ready;
    woke();
    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(Cmd::Say(t)) => {
                log(&format!("say: {t}"));
                said.push_back(t);
            }
            Ok(Cmd::Hush) => {
                said.clear();
                out.clear();
                audio.clear();
                playing.clear();
            }
            Ok(Cmd::Listen(on)) => {
                listening = on;
                audio.listen(on);
                vad.reset();
                pending.clear();
                hist.clear();
                gated.clear();
                fed = 0;
                hist_start = 0;
            }
            Ok(Cmd::Voice(st)) => switch_voice(dir, &mut mouth, st),
            Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // Make the next line once the last has nearly played, so lines queue without a gap.
        if out.len() < IO_RATE as usize / 4
            && let Some(t) = said.pop_front()
        {
            // Making a line holds this loop up for a moment: lay the waveform flat first, so it
            // doesn't stand frozen mid-word.
            shared.lock().unwrap().levels = [0.0; 5];
            woke();
            if let Some(a) = mouth.make(&t) {
                out.extend(a);
                // A breath between lines said together; none after the last, so the mic opens sooner.
                if !said.is_empty() {
                    out.extend(std::iter::repeat_n(0.0, IO_RATE as usize / 8));
                }
            }
        }
        let free = audio.free_frames().min(out.len());
        if free > 0 {
            let chunk: Vec<f32> = out.drain(..free).collect();
            let starts = Instant::now() + Duration::from_secs_f64(audio.queued_frames() as f64 / f64::from(IO_RATE));
            let step = (IO_RATE as f64 * LEVEL_EVERY.as_secs_f64()) as usize;
            for (i, piece) in chunk.chunks(step).enumerate() {
                playing.push_back((starts + LEVEL_EVERY * i as u32, loudness(piece)));
            }
            audio.push(&chunk);
        }
        let speaking = !out.is_empty() || !said.is_empty() || audio.queued_frames() > 0;
        if speaking {
            quiet_since = Instant::now();
        }
        // The microphone: read it always (so it never backs up), use it only when it is our turn.
        let n = audio.read(&mut mic_buf);
        if audio.mic_denied() != denied {
            denied = !denied;
            log(if denied { "microphone not allowed" } else { "microphone allowed" });
            shared.lock().unwrap().mic_denied = denied;
            woke();
        }
        let use_mic = listening && !speaking && quiet_since.elapsed() > TAIL;
        if use_mic && !open_mic {
            // Just opened: start the history with what came before, for the lead-in.
            open_mic = true;
            hist = std::mem::take(&mut gated);
            hist_start = -(hist.len() as i64);
            fed = 0;
        }
        if n > 0 && use_mic {
            loudest = loudest.max(loudness(&mic_buf[..n]));
            pending.extend(to_asr.resample(&mic_buf[..n], false));
            while pending.len() >= VAD_WINDOW {
                let w: Vec<f32> = pending.drain(..VAD_WINDOW).collect();
                vad.accept_waveform(&w);
                hist.extend(&w);
                fed += w.len();
                while hist.len() > ASR_RATE as usize * 10 {
                    hist.pop_front();
                    hist_start += 1;
                }
            }
        } else if !use_mic {
            if open_mic {
                open_mic = false;
                pending.clear();
                vad.reset();
                hist.clear();
                fed = 0;
            }
            if n > 0 && listening {
                gated.extend(to_asr.resample(&mic_buf[..n], false));
                let over = gated.len().saturating_sub(PREROLL);
                gated.drain(..over);
            }
        }
        while let Some(seg) = vad.front() {
            vad.pop();
            // The segment again, from the history, with a quarter second before it.
            let start = seg.start().max(0);
            let from = (start - PREROLL as i64).max(hist_start);
            let to = (start + seg.samples().len() as i64).min(fed as i64);
            let audio: Vec<f32> =
                if from < to { hist.range((from - hist_start) as usize..(to - hist_start) as usize).copied().collect() } else { seg.samples().to_vec() };
            let decode_start = Instant::now();
            let st = rec.create_stream();
            st.accept_waveform(ASR_RATE, &audio);
            rec.decode(&st);
            if let Some(r) = st.get_result() {
                let text = r.text.trim().to_string();
                let clip = save_clip(&audio);
                // The words go in the log only while recordings are kept.
                let words = if keeping() { text.as_str() } else { "…" };
                log(&format!("heard: {words} ({} ms, {clip})", decode_start.elapsed().as_millis()));
                if !text.is_empty() {
                    let screen = shared.lock().unwrap().screen.clone();
                    let decision = match (decider.as_mut(), screen) {
                        (Some(d), Some(screen)) => {
                            let t = Instant::now();
                            match d.decide(&screen, &text) {
                                Ok(dec) => {
                                    log(&format!("decided: {} {:.2} ({} ms) on {screen:?}", dec.intent, dec.p, t.elapsed().as_millis()));
                                    Some(dec)
                                }
                                Err(e) => {
                                    log(&format!("command model failed: {e}"));
                                    None
                                }
                            }
                        }
                        _ => None,
                    };
                    shared.lock().unwrap().heard.push_back(Heard { text, decision });
                    woke();
                }
            }
        }
        if let Err(e) = audio.check() {
            // Usually a microphone or speaker plugged in or out mid-session: the audio unit
            // couldn't follow the change. Close it and open a fresh one on the current devices.
            log(&format!("audio failed: {e}; reopening"));
            streak = if reopened_at.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) { streak + 1 } else { 0 };
            if streak >= 3 {
                return Err(format!("Audio stopped: {e}"));
            }
            shared.lock().unwrap().status = Status::Loading;
            woke();
            audio.stop();
            out.clear();
            pending.clear();
            vad.reset();
            hist.clear();
            gated.clear();
            fed = 0;
            hist_start = 0;
            open_mic = false;
            let mut tries = 0;
            let reopened = loop {
                // Keep answering commands while waiting, so the app can still quit.
                match rx.recv_timeout(Duration::from_millis(1_000)) {
                    Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => {
                        let _ = done.send(());
                        return Ok(());
                    }
                    Ok(Cmd::Listen(on)) => listening = on,
                    Ok(Cmd::Voice(st)) => switch_voice(dir, &mut mouth, st),
                    _ => {}
                }
                tries += 1;
                match open() {
                    Ok(v) => break Some(v),
                    Err(err) if tries >= 10 => {
                        break {
                            log(&format!("reopen failed: {err}"));
                            None
                        };
                    }
                    Err(err) => log(&format!("reopen failed ({tries}): {err}")),
                }
            };
            let Some(a) = reopened else { return Err(format!("Audio stopped: {e}")) };
            audio = a;
            audio.listen(listening);
            audio.start();
            log("audio reopened");
            reopened_at = Some(Instant::now());
            shared.lock().unwrap().status = Status::Ready;
            woke();
            continue;
        }
        if level_at.elapsed() >= LEVEL_EVERY {
            level_at = Instant::now();
            let hearing = use_mic && vad.detected();
            // What the coach is saying right now, else what the microphone hears.
            let mut spoken = None;
            while playing.front().is_some_and(|(at, _)| *at <= level_at) {
                spoken = playing.pop_front().map(|(_, l)| l);
            }
            let mut g = shared.lock().unwrap();
            g.levels.rotate_left(1);
            g.levels[4] = match spoken {
                Some(l) if speaking => l,
                _ if use_mic => loudest,
                _ => 0.0,
            };
            drop(g);
            loudest = 0.0;
            if hearing || speaking {
                woke();
            }
        }
        let now = (speaking, use_mic && vad.detected());
        if now != was {
            was = now;
            let mut g = shared.lock().unwrap();
            g.speaking = now.0;
            g.hearing = now.1;
            drop(g);
            woke();
        }
    }
    // Speech has stopped: say so before closing the audio unit, which can take a while.
    let _ = done.send(());
    audio.stop();
    Ok(())
}

#[cfg(all(test, feature = "voice"))]
mod tests {
    use super::*;

    /// The download from the sherpa-onnx releases, unpacked and installed. Slow and online:
    /// `cargo test -p dekiru downloads -- --ignored`, with `DEKIRU_DOWNLOAD_TO` set to an empty folder.
    #[test]
    #[ignore]
    fn downloads_and_installs() {
        let dir = PathBuf::from(std::env::var("DEKIRU_DOWNLOAD_TO").expect("DEKIRU_DOWNLOAD_TO"));
        let style = VoiceStyle { engine: Engine::Piper, voice: 0, speed: 1.0 };
        let p = download(dir.clone(), missing(&dir, &style), None);
        let start = Instant::now();
        while !p.lock().unwrap().finished && start.elapsed() < Duration::from_secs(600) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let g = p.lock().unwrap().clone();
        assert_eq!(g.error, None);
        assert!(installed(&dir, &style), "all packs in place");
        assert!(!dir.join(".partial").exists(), "nothing half-done left");
        assert!(g.done > 100_000_000, "{} bytes", g.done);
        // And the voice it fetched talks.
        assert!(Voicebox::load(&dir, style).unwrap().make("Set 2 of 4.").is_some_and(|a| a.len() > IO_RATE as usize / 2));
    }

    /// Each engine whose files are in `DEKIRU_MODELS` loads and speaks, digits and all.
    #[test]
    fn every_installed_engine_speaks() {
        let Ok(dir) = std::env::var("DEKIRU_MODELS").map(PathBuf::from) else { return };
        let mut spoke = Vec::new();
        for e in Engine::ALL {
            let st = VoiceStyle { engine: e, voice: 0, speed: 1.0 };
            if !installed(&dir, &st) {
                continue;
            }
            let t = Instant::now();
            let vb = Voicebox::load(&dir, st).unwrap();
            let a = vb.make("Set 2 of 4. Goblet squat, 16 kilos.").unwrap();
            eprintln!("{}: {} ms, {:.1} s of audio", e.label(), t.elapsed().as_millis(), a.len() as f32 / IO_RATE as f32);
            assert!(a.len() > IO_RATE as usize, "{} made under a second of audio", e.label());
            spoke.push(e);
        }
        eprintln!("spoke: {spoke:?}");
    }

    /// End to end with a fake microphone: the coach speaks, its words are fed back in as if a
    /// person said them, and they come out as text. Needs the models (`DEKIRU_MODELS`).
    /// Exercise names the dictionary only has in parts are said as words: Piper says them and
    /// Parakeet must hear them back. Needs `DEKIRU_MODELS`.
    #[test]
    #[ignore]
    fn run_together_names_are_said_as_words() {
        let dir = PathBuf::from(std::env::var("DEKIRU_MODELS").expect("DEKIRU_MODELS"));
        let rec = recogniser(&dir).unwrap();
        let to_asr = LinearResampler::create(IO_RATE as i32, ASR_RATE).unwrap();
        for (engine, voice) in [(Engine::Piper, 0), (Engine::Piper, 7)] {
            let style = VoiceStyle { engine, voice, speed: 1.0 };
            let v = Voicebox::load(&dir, style).unwrap();
            for line in ["Kettlebell deadlift.", "Bodyweight squat.", "Unloaded hip hinge."] {
                let audio = to_asr.resample(&v.make(line).unwrap(), true);
                let st = rec.create_stream();
                st.accept_waveform(ASR_RATE, &audio);
                rec.decode(&st);
                let got = st.get_result().map(|r| r.text).unwrap_or_default().to_lowercase().replace(['.', ',', '-', ' '], "");
                assert_eq!(got, line.to_lowercase().replace(['.', ' '], ""), "{} said {line:?}", style.engine.voices()[voice].name);
            }
        }
    }

    /// A one-word answer straight after the coach's question, starting before the mic is back
    /// on, is still heard whole. Needs `DEKIRU_MODELS`.
    #[test]
    fn catches_a_quick_answer_after_the_coach_speaks() {
        let Ok(dir) = std::env::var("DEKIRU_MODELS").map(PathBuf::from) else { return };
        let fake = rune::FakeVoice::new();
        let f2 = fake.clone();
        let open: Open = Box::new(move || rune_duplex(rune::Voice::open_fake(rune::VoiceSpec::new(IO_RATE, 1), &f2)));
        let style = usable(&dir, VoiceStyle { engine: Engine::Piper, voice: 0, speed: 1.0 }).expect("a voice in DEKIRU_MODELS");
        let coach = Coach::start_with(dir.clone(), style, true, None, open);
        let mut answer = Voicebox::load(&dir, style).unwrap().make("Six.").unwrap();
        // A person answering quickly: the word starts at once, with none of the voice's lead-in.
        let first = answer.iter().position(|x| x.abs() > 0.02).unwrap_or(0);
        answer.drain(..first);
        answer.extend(std::iter::repeat_n(0.0, IO_RATE as usize));
        let start = Instant::now();
        while coach.status() != Status::Ready && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        coach.say("How many reps?");
        // Play the question out, as a speaker would, with the mic hearing the room (silence).
        let mut buf = vec![0.0f32; IO_RATE as usize / 100];
        let (mut played, mut quiet) = (0, 0);
        let start = Instant::now();
        while quiet < 2 && start.elapsed() < Duration::from_secs(10) {
            let n = fake.drain_speaker(&mut buf);
            played += n;
            quiet = if played > 0 && n == 0 { quiet + 1 } else { 0 };
            fake.push_mic(&vec![0.0; IO_RATE as usize / 100]);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(played > IO_RATE as usize / 2, "the question was played");
        // The answer comes at once: its start lands inside the mic's tail.
        for chunk in answer.chunks(IO_RATE as usize / 100) {
            fake.push_mic(chunk);
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut heard = Vec::new();
        let start = Instant::now();
        while heard.is_empty() && start.elapsed() < Duration::from_secs(10) {
            heard = coach.take_heard();
            std::thread::sleep(Duration::from_millis(20));
        }
        let text: Vec<String> = heard.iter().map(|h| h.text.to_lowercase()).collect();
        assert!(text.iter().any(|t| t.contains("six")), "heard {text:?}");
    }

    #[test]
    fn loudness_spreads_a_voice_over_the_scale() {
        assert_eq!(loudness(&[]), 0.0);
        assert_eq!(loudness(&[0.0; 480]), 0.0);
        let quiet = loudness(&[0.01; 480]);
        let loud = loudness(&[0.3; 480]);
        assert!(quiet > 0.1 && quiet < loud && loud < 1.0, "{quiet} {loud}");
        assert_eq!(loudness(&[1.0; 480]), 1.0);
    }

    #[test]
    fn short_forms_are_said_in_full() {
        assert_eq!(speakable("Week 2, Wed: Basics B 2."), "Week 2, Wednesday: Basics B 2.");
        assert_eq!(speakable("Mon, Tue, Thur, Thurs, Fri, Sat and Sun"), "Monday, Tuesday, Thursday, Thursday, Friday, Saturday and Sunday");
        assert_eq!(speakable("16kg, 8–12 kg, 3×10"), "16 kilos, 8 to 12 kilos, 3 by 10");
        // Only whole words: these stay as they are.
        assert_eq!(speakable("Sunday, Monitor, Friend, Saturn"), "Sunday, Monitor, Friend, Saturn");
    }

    #[test]
    fn hears_what_is_said() {
        let Ok(dir) = std::env::var("DEKIRU_MODELS").map(PathBuf::from) else {
            eprintln!("DEKIRU_MODELS not set: skipped");
            return;
        };
        let fake = rune::FakeVoice::new();
        let f2 = fake.clone();
        let open: Open = Box::new(move || rune_duplex(rune::Voice::open_fake(rune::VoiceSpec::new(IO_RATE, 1), &f2)));
        let style = usable(&dir, VoiceStyle { engine: Engine::Piper, voice: 0, speed: 1.0 }).expect("a voice in DEKIRU_MODELS");
        let coach = Coach::start_with(dir.clone(), style, true, None, open);
        // A person saying "Done, twelve reps", made with the same voice.
        let mut said = Voicebox::load(&dir, style).unwrap().make("Done, twelve reps.").unwrap();
        said.extend(std::iter::repeat_n(0.0, IO_RATE as usize));
        let start = Instant::now();
        while coach.status() != Status::Ready && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(coach.status(), Status::Ready);
        std::thread::sleep(Duration::from_millis(500));
        for chunk in said.chunks(IO_RATE as usize / 100) {
            fake.push_mic(chunk);
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut heard = Vec::new();
        let start = Instant::now();
        while heard.is_empty() && start.elapsed() < Duration::from_secs(10) {
            heard = coach.take_heard();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(heard.len(), 1, "{heard:?}");
        assert_eq!(dekiru_core::voice::parse(&heard[0].text), Some(dekiru_core::voice::Command::Done { reps: Some(12), kg: None }), "heard {:?}", heard[0]);

        // And the coach's own speech reaches the speaker.
        coach.say("Set one of three.");
        let mut got = vec![0.0f32; IO_RATE as usize];
        let start = Instant::now();
        let mut total = 0;
        while total == 0 && start.elapsed() < Duration::from_secs(5) {
            total += fake.drain_speaker(&mut got);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(total > 0, "nothing played");
    }
}
