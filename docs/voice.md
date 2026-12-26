# Voice coach

The coach talks you through a workout and listens for commands. All of it runs on the device: no
audio or text leaves it, and there are no cloud APIs.

```
           ┌────────────── coach::lines / coach::timer ──────────────┐
 player ──►│ text ─► speakable() ─► TTS (Piper | Supertonic | Kokoro) ─► speaker
 events    └─────────────────────────────────────────────────────────┘
                                                  (mic off while the coach speaks)
 mic ─► echo cancellation ─► Silero VAD ─► Parakeet ASR ─► text
        (macOS voice unit)                                  │
                         screen_line ──► command model ─────┤  dekiru-core grammar (numbers, fallback)
                                                            ▼
                                          talk.rs verdict: act / ask to confirm / ignore ─► player event
```

One worker thread (`app/src/voice.rs`) owns the models and the audio. The app sends it lines to
say and gets back what was heard, with the model's decision attached.

## Models

All of these are downloaded by the app on first use, from the
[sherpa-onnx releases](https://github.com/k2-fsa/sherpa-onnx/releases) unless noted, into the
models folder (`~/Library/Application Support/app.dekiru/models`). They run with
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) 2.0.4, statically linked.

| Job | Model | Size | Notes |
|---|---|---|---|
| Find speech | Silero VAD (`silero_vad.onnx`) | 1 MB | |
| Speech to text | Parakeet TDT 0.6B v2, int8 (`sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8`) | 482 MB download, 631 MB on disk | English. Fast, and good with numbers. |
| Text to speech | Piper voices (`vits-piper-en_US-amy-medium` and others) | ~80 MB each | Driven by our own phonemes (below). Downloaded only when chosen. |
| Pronunciation | Kokoro lexicons `lexicon-us-en.txt`, `lexicon-gb-en.txt` (from `csukuangfj/kokoro-multi-lang-v1_0` on Hugging Face) | 6 MB each | Downloaded with any Piper voice. |
| Text to speech (default) | Supertonic 3, int8: voice 1 | ~130 MB | The voice "Set up voice" downloads, unless another was chosen. |
| Text to speech | Kokoro multi-lang v1.0, int8 | ~130 MB | Downloaded only when chosen. |
| Which command was meant | `kb-commands-v1` (fine-tuned Laya, 4-bit) | 174 MB | Built by `tools/commands`. No download yet: see [command-model.md](command-model.md). |

Settings → Voice coach chooses the engine, the voice and the speed. Other engines' voices
download when you pick them.

## Speaking

- **What's said.** `dekiru_core::coach` (see [architecture.md](architecture.md)). Each thing is
  said once and only if it changed: a new exercise, with its rep target and bell, as its set
  starts, and just "Set 2 of 3." when it's the same exercise again. A rest says how long it is,
  not what's next: the screen shows that. Every set starts with a 3 s count-in (the clock shows
  it below zero, in red), so the coach finishes before the set's clock runs. A question
  ("How many reps?") always comes last, so the answer isn't spoken over. A whole workout is
  roughly 250 to 280 words. The `whole_workouts_are_talked_through_briefly` test holds it there.
- **Text clean-up.** `speakable()` turns `–` into "to" and `×` into "by", and expands short forms
  as whole words: `kg` becomes "kilos", and Mon…Sun (with Tues and Thur/Thurs) become full day
  names. Digits are written out in words for the voices.
- **Piper phonemes.** sherpa-onnx 2.0 dropped the espeak phonemizer Piper was built around, so
  `phonemes.rs` makes phonemes itself. It maps Kokoro's lexicon (misaki shorthand) to the espeak
  IPA Piper voices know. Words it doesn't have are split into known parts (deadlift = dead + lift,
  unloaded = un + loaded), get standard `-s` / `-ing` / `-ed` endings, or, as a last resort, are
  spelled out. Spelled words are logged to `voice.log`, and the
  `every_exercise_is_said_not_spelled` test checks the whole library.

## Listening

Speaking and listening take turns (half duplex): the microphone is ignored while the coach talks.
The macOS voice-processing unit cancels the coach's own voice, which lets the mic open again
almost as soon as the coach stops.

### Timing

These values were tuned so a quick one-word answer ("six", "go", "yes") is caught whole:

| Setting | Value | Why |
|---|---|---|
| `TAIL` | 150 ms | The mic stays off this long after the coach stops, for room echo. |
| Pause between lines | 125 ms | Only *between* lines said together, never after the last one. |
| Lead-in kept across the gap | 250 ms | Mic audio from just before the mic opens goes in front of the first word, so an answer that starts as the coach finishes keeps its first sound. |
| VAD threshold | 0.45 | |
| VAD minimum speech | 0.15 s | |
| VAD end of phrase | 0.4 s of quiet | |

`catches_a_quick_answer_after_the_coach_speaks` feeds an answer through a fake mic that starts
inside the tail. With the old timing (a 350 ms tail and no lead-in) "Six" was heard as "yeah".

### From words to a command

1. Parakeet turns the speech segment into text.
2. If the command model is installed, it picks the command that fits best among those that make
   sense on the current screen, and says how sure it is (`decide.rs`, about 125 ms on 4 threads).
   The screen is described by `coach::screen_line`, for example
   `Resting after Goblet squat set 2 of 3. Next: Goblet squat set 3 of 3`.
3. The `dekiru-core` grammar (`voice.rs`) supplies the numbers ("ten with the twenty" gives
   10 reps at 20 kg). Without the model, the grammar decides on its own.
4. `talk.rs` turns that into a verdict:
   - **act** when the model is at least 60% sure, or the model and the grammar agree;
   - **ask** ("Did you finish the set?") between 35% and 60%;
   - **ignore** below 35%.

   Skip and undo need 90% to act without asking. Ending the workout always asks. A question waits
   10 seconds for yes or no.

What was heard, and what was done about it, shows in the player's header for a few seconds.

## Logs

`voice.log` (in the app's folder) records model loading, every line said, each decision with its
confidence and time, and audio device events. What was heard is recorded only with **Keep
recordings** on in Settings (off by default): then the log has the words, and the last 50 heard
clips are kept in `voice-clips/` for debugging recognition. Settings can delete them. Both stay on
the device.
