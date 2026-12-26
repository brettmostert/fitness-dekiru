//! The voice coach's microphone and speaker on Android, with AAudio: Rune's echo-cancelled voice
//! unit has no Android backend yet.
//!
//! Two streams, each fed by its own callback through a queue: the speaker plays what the worker
//! pushes (silence when there's nothing), and the microphone fills a queue the worker reads. The
//! coach never listens while it talks (see voice.rs), so no echo cancellation is needed, and the
//! microphone uses AAudio's default, the speech-recognition input.
//!
//! The microphone is opened only while listening is on, after Android's permission: the app asks
//! for it (`crate::WANTS_MIC`) and `DekiruActivity` answers (`crate::MIC`). While it's off, or
//! refused, the coach still speaks.

use crate::voice::{Duplex, log};
use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioSharingMode, AudioStream, AudioStreamBuilder, AudioStreamState};
use sherpa_onnx::LinearResampler;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// What either queue holds at most, in seconds.
const QUEUE_SECONDS: usize = 2;

type Queue = Arc<Mutex<VecDeque<f32>>>;
type Failed = Arc<Mutex<Option<String>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens the speaker; the microphone waits for [`Duplex::listen`]. Mono at `rate`.
pub(crate) fn open(rate: u32) -> Result<Box<dyn Duplex>, String> {
    let failed: Failed = Arc::default();
    let speaker: Queue = Arc::default();
    let spoken_until: Arc<AtomicI64> = Arc::default();
    let out = stream(AudioDirection::Output, rate, Arc::clone(&speaker), Arc::clone(&spoken_until), Arc::clone(&failed))?;
    let out_rate = out.sample_rate() as u32;
    log(&format!("speaker opened at {out_rate} Hz, {} frames a burst", out.frames_per_burst()));
    Ok(Box::new(AndroidDuplex {
        rate,
        to_out: resampler(rate, out_rate)?,
        out_rate,
        out,
        speaker,
        spoken_until,
        mic: None,
        mic_queue: Arc::default(),
        from_mic: None,
        mic_rate: rate,
        heard: VecDeque::new(),
        level: None,
        failed,
        want_mic: false,
        denied: false,
        started: false,
    }))
}

fn resampler(from: u32, to: u32) -> Result<Option<LinearResampler>, String> {
    if from == to {
        return Ok(None);
    }
    LinearResampler::create(from as i32, to as i32).map(Some).ok_or_else(|| format!("no resampler from {from} to {to} Hz"))
}

/// A float mono stream at `rate` (Android may give another rate), moving samples through `queue`.
/// `spoken_until`, for the speaker: the stream's frame count where the last real sample (not the
/// silence it plays when there's nothing to say) ends.
fn stream(direction: AudioDirection, rate: u32, queue: Queue, spoken_until: Arc<AtomicI64>, failed: Failed) -> Result<AudioStream, String> {
    let cap = rate as usize * QUEUE_SECONDS;
    let builder = AudioStreamBuilder::new()
        .map_err(|e| e.to_string())?
        .direction(direction)
        .format(AudioFormat::PCM_Float)
        .channel_count(1)
        .sample_rate(rate as i32)
        .sharing_mode(AudioSharingMode::Shared)
        .error_callback(Box::new(move |_, e| {
            *lock(&failed) = Some(e.to_string());
        }));
    let builder = match direction {
        AudioDirection::Output => builder.data_callback(Box::new(move |s, data, frames| {
            // SAFETY: AAudio hands a buffer of `frames` frames of the stream's format, f32 mono.
            let out = unsafe { std::slice::from_raw_parts_mut(data.cast::<f32>(), frames.max(0) as usize) };
            let mut q = lock(&queue);
            let real = q.len().min(out.len());
            for (x, y) in out.iter_mut().zip(q.drain(..real)) {
                *x = y;
            }
            out[real..].fill(0.0);
            if real > 0 {
                spoken_until.store(s.frames_written() + real as i64, Ordering::Relaxed);
            }
            AudioCallbackResult::Continue
        })),
        _ => builder.data_callback(Box::new(move |_, data, frames| {
            // SAFETY: as above, `frames` frames of f32 mono, to read.
            let input = unsafe { std::slice::from_raw_parts(data.cast::<f32>(), frames.max(0) as usize) };
            let mut q = lock(&queue);
            q.extend(input);
            let over = q.len().saturating_sub(cap);
            q.drain(..over);
            AudioCallbackResult::Continue
        })),
    };
    builder.open_stream().map_err(|e| e.to_string())
}

struct AndroidDuplex {
    /// The worker's rate.
    rate: u32,
    out: AudioStream,
    out_rate: u32,
    to_out: Option<LinearResampler>,
    /// Samples to play, at `out_rate`.
    speaker: Queue,
    spoken_until: Arc<AtomicI64>,
    mic: Option<AudioStream>,
    mic_rate: u32,
    from_mic: Option<LinearResampler>,
    /// Samples heard, at `mic_rate`.
    mic_queue: Queue,
    /// Samples heard, at `rate`, not yet read.
    heard: VecDeque<f32>,
    /// The loudest sample in the first seconds after the microphone opens, and how many samples
    /// that was, logged once: a microphone that gives only silence shows up in voice.log.
    level: Option<(f32, usize)>,
    failed: Failed,
    want_mic: bool,
    denied: bool,
    started: bool,
}

impl AndroidDuplex {
    /// Samples at `out_rate` as samples at the worker's rate.
    fn at_rate(&self, n: usize) -> usize {
        n * self.rate as usize / self.out_rate as usize
    }

    fn open_mic(&mut self) {
        match stream(AudioDirection::Input, self.rate, Arc::clone(&self.mic_queue), Arc::default(), Arc::clone(&self.failed)) {
            Ok(m) => {
                self.mic_rate = m.sample_rate() as u32;
                self.from_mic = resampler(self.mic_rate, self.rate).unwrap_or_else(|e| {
                    log(&e);
                    None
                });
                if self.started
                    && let Err(e) = m.request_start()
                {
                    log(&format!("microphone didn't start: {e}"));
                }
                log(&format!("microphone opened at {} Hz", self.mic_rate));
                self.mic = Some(m);
                self.level = Some((0.0, 0));
            }
            // Allowed, but not to be had (another app holds it): try again on the next read.
            Err(e) => log(&format!("microphone didn't open: {e}")),
        }
    }

    fn close_mic(&mut self) {
        if let Some(m) = self.mic.take() {
            let _ = m.request_stop();
            log("microphone closed");
        }
        lock(&self.mic_queue).clear();
        self.heard.clear();
    }
}

impl Duplex for AndroidDuplex {
    fn start(&mut self) {
        self.started = true;
        if let Err(e) = self.out.request_start() {
            *lock(&self.failed) = Some(format!("speaker didn't start: {e}"));
        }
        if let Some(m) = &self.mic {
            let _ = m.request_start();
        }
    }

    fn stop(&mut self) {
        self.started = false;
        let _ = self.out.request_stop();
        self.close_mic();
    }

    fn listen(&mut self, on: bool) {
        self.want_mic = on;
        if on {
            // Asked again after a refusal (the mic button pressed): Android may show its question
            // again, or say no at once if it was refused for good.
            if self.denied {
                self.denied = false;
                crate::MIC.store(0, Ordering::Relaxed);
            }
            crate::WANTS_MIC.store(true, Ordering::Relaxed);
        } else {
            crate::WANTS_MIC.store(false, Ordering::Relaxed);
            self.close_mic();
        }
    }

    fn read(&mut self, buf: &mut [f32]) -> usize {
        if self.want_mic && self.mic.is_none() {
            match crate::MIC.load(Ordering::Relaxed) {
                1 => {
                    self.denied = false;
                    self.open_mic();
                }
                2 => self.denied = true,
                _ => {}
            }
        }
        if self.mic.is_some() {
            let got: Vec<f32> = lock(&self.mic_queue).drain(..).collect();
            match &self.from_mic {
                Some(r) => self.heard.extend(r.resample(&got, false)),
                None => self.heard.extend(got),
            }
        }
        if let Some((peak, count)) = self.level.as_mut() {
            *peak = self.heard.iter().fold(*peak, |p, x| p.max(x.abs()));
            *count += self.heard.len();
            if *count >= self.rate as usize * 3 {
                log(&format!("microphone level over its first 3 s: peak {peak:.4}{}", if *peak < 1e-4 { " (silence: is the microphone muted?)" } else { "" }));
                self.level = None;
            }
        }
        let n = buf.len().min(self.heard.len());
        for (b, x) in buf.iter_mut().zip(self.heard.drain(..n)) {
            *b = x;
        }
        n
    }

    fn free_frames(&self) -> usize {
        (self.rate as usize * QUEUE_SECONDS).saturating_sub(self.queued_frames())
    }

    fn queued_frames(&self) -> usize {
        // Also speech that has gone to the device but not been played yet (not the silence after).
        let in_device = (self.spoken_until.load(Ordering::Relaxed) - self.out.frames_read()).max(0) as usize;
        self.at_rate(lock(&self.speaker).len() + in_device)
    }

    fn push(&mut self, samples: &[f32]) {
        let samples = match &self.to_out {
            Some(r) => r.resample(samples, false),
            None => samples.to_vec(),
        };
        lock(&self.speaker).extend(samples);
    }

    fn clear(&mut self) {
        lock(&self.speaker).clear();
    }

    fn check(&mut self) -> Result<(), String> {
        if let Some(e) = lock(&self.failed).take() {
            return Err(e);
        }
        if self.out.state() == AudioStreamState::Disconnected {
            return Err("the speaker was disconnected".into());
        }
        Ok(())
    }

    fn mic_denied(&self) -> bool {
        self.want_mic && self.denied
    }
}
