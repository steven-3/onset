//! Live previews from the real recognizer, fed at speaking pace like a microphone.
//!
//! Needs the speech models (Cohere Transcribe 2 Nano, Parakeet) in the models folder and the
//! speech fixtures from `make fixtures`. Without them a test says so and passes.
#![cfg(feature = "native")]

use inflect_core::{SAMPLE_RATE, SttEngine, SttOptions};
use inflect_stt::native::{NativeSttEngine, PassCancel};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Each test drives a model on the GPU at speaking pace. Two at once would slow each other's
/// previews, so they take turns.
static GPU: Mutex<()> = Mutex::new(());

const MODEL_FILE: &str = "cohere-transcribe-2.0-nano-Q8_0.gguf";
const PARAKEET_FILE: &str = "parakeet-unified-en-0.6b-Q8_0.gguf";
const CLIP: &str = "normal-pace.wav";
const VOCAB_CLIP: &str = "vocab-notesector.wav";

fn model_path(file: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("INFLECT_MODELS_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join("Library/Application Support/Inflect/models"))
        })?;
    let path = dir.join(file);
    path.is_file().then_some(path)
}

fn clip(name: &str) -> Option<Vec<f32>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    let mut reader = hound::WavReader::open(path).ok()?;
    assert_eq!(reader.spec().sample_rate, SAMPLE_RATE);
    Some(
        reader
            .samples::<i16>()
            .map(|s| f32::from(s.unwrap()) / 32_768.0)
            .collect(),
    )
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

struct Dictation {
    /// Each change of the shown text, with the audio position it arrived at.
    shown: Vec<(Duration, String)>,
    text: String,
}

/// Feeds `audio` in 20 ms pieces at the pace it was spoken, then 300 ms of silence, then
/// releases.
fn dictate(engine: &mut NativeSttEngine, audio: &[f32], opts: &SttOptions) -> Dictation {
    dictate_at(engine, audio, opts, 1.0)
}

/// Like [`dictate`], with the audio arriving `pace` times as fast as it was spoken. At a pace
/// of 2 every decode takes twice as long against the speech, as on a GPU that something else
/// keeps busy.
fn dictate_at(
    engine: &mut NativeSttEngine,
    audio: &[f32],
    opts: &SttOptions,
    pace: f64,
) -> Dictation {
    let mut stream = engine.start_stream(opts).unwrap();
    let piece = SAMPLE_RATE as usize / 50;
    let silence = vec![0.0; SAMPLE_RATE as usize * 3 / 10];
    let started = Instant::now();
    let mut fed = 0usize;
    let mut revision = 0;
    let mut shown = Vec::new();
    let position = |fed: usize| Duration::from_secs_f64(fed as f64 / f64::from(SAMPLE_RATE));
    for chunk in audio.chunks(piece).chain(silence.chunks(piece)) {
        if let Some(wait) = position(fed).div_f64(pace).checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
        stream.feed(chunk).unwrap();
        fed += chunk.len();
        let live = stream.live();
        if live.revision != revision {
            revision = live.revision;
            if let Some(text) = live.shown
                && shown.last().is_none_or(|(_, last)| *last != text)
            {
                shown.push((position(fed), text));
            }
        }
    }
    let text = stream.finish().unwrap().text;
    Dictation { shown, text }
}

#[test]
fn previews_follow_continuous_speech_and_leave_the_transcript_unchanged() {
    let (Some(model), Some(audio)) = (model_path(MODEL_FILE), clip(CLIP)) else {
        eprintln!("skipped: needs {MODEL_FILE} and fixtures/{CLIP} (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut timed = NativeSttEngine::new();
    timed.load(&model).unwrap();
    let opts = SttOptions {
        word_timings: true,
        ..SttOptions::default()
    };
    let reference = timed.transcribe(&audio, &opts).unwrap();
    let last_word_end = Duration::from_millis(u64::from(
        reference.segments.last().expect("word timings").end_ms,
    ));
    let spoken_by = |at: Duration| {
        reference
            .segments
            .iter()
            .filter(|w| Duration::from_millis(u64::from(w.start_ms)) < at)
            .count()
    };
    drop(timed);

    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    let without = dictate(&mut engine, &audio, &SttOptions::default());
    let with = dictate(
        &mut engine,
        &audio,
        &SttOptions {
            live_preview: true,
            ..SttOptions::default()
        },
    );

    let during_speech: Vec<_> = with
        .shown
        .iter()
        .filter(|(at, _)| *at < last_word_end)
        .collect();
    assert!(
        during_speech.len() >= 3,
        "the bar must follow continuous speech, got {:?}",
        with.shown
    );
    for (at, text) in &with.shown {
        assert!(
            words(text).len() <= spoken_by(*at),
            "a preview at {at:?} shows words not yet spoken: {text:?}"
        );
    }
    assert_eq!(
        with.text, without.text,
        "previews must not change the delivered text"
    );
}

/// Sentences spoken one after another with no pause between them: each fixture with the
/// silence around its speech cut off.
fn without_pauses(names: &[&str]) -> Option<Vec<f32>> {
    with_pauses(names, 0)
}

/// Sentences spoken one after another with `pause_ms` of silence between them: each fixture
/// with the silence around its speech cut off.
fn with_pauses(names: &[&str], pause_ms: u32) -> Option<Vec<f32>> {
    let frame = SAMPLE_RATE as usize / 50;
    let pause = vec![0.0; SAMPLE_RATE as usize * pause_ms as usize / 1000];
    let loud = |f: &[f32]| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt() >= 0.008;
    let mut out = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let audio = clip(name)?;
        let frames: Vec<&[f32]> = audio.chunks(frame).collect();
        let first = frames.iter().position(|f| loud(f))?;
        let last = frames.iter().rposition(|f| loud(f))?;
        if i > 0 {
            out.extend_from_slice(&pause);
        }
        out.extend(frames[first..=last].iter().flat_map(|f| f.iter()));
    }
    Some(out)
}

/// Fewest single-word edits that turn `a` into the start of `b`, however long.
fn edits_to_start_of(a: &[String], b: &[String]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(diag + usize::from(x != y));
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row.into_iter().min().unwrap_or(0)
}

/// A preview decodes only a short window at the end of the speech and keeps the words before
/// it as earlier previews showed them. Over several seconds without a pause it must still
/// follow the speaker, without freezing once the speech outgrows the window, repeating or
/// dropping words where one window's words meet the next, or showing words not yet spoken.
#[test]
fn previews_follow_long_speech_without_pauses() {
    let (Some(model), Some(audio)) = (
        model_path(MODEL_FILE),
        without_pauses(&["fast-260.wav", "fast-320.wav", "fast-260.wav"]),
    ) else {
        eprintln!("skipped: needs {MODEL_FILE} and the fixtures (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    let reference = engine
        .transcribe(
            &audio,
            &SttOptions {
                word_timings: true,
                ..SttOptions::default()
            },
        )
        .unwrap();
    let ms = |m: u32| Duration::from_millis(u64::from(m));
    let first_word = ms(reference.segments.first().expect("word timings").start_ms);
    let last_word_end = ms(reference.segments.last().expect("word timings").end_ms);
    let spoken_by = |at: Duration| {
        reference
            .segments
            .iter()
            .filter(|w| ms(w.start_ms) < at)
            .count()
    };

    let without = dictate(&mut engine, &audio, &SttOptions::default());
    let with = dictate(
        &mut engine,
        &audio,
        &SttOptions {
            live_preview: true,
            ..SttOptions::default()
        },
    );
    assert_eq!(
        with.text, without.text,
        "previews must not change the delivered text"
    );

    let during: Vec<_> = with
        .shown
        .iter()
        .filter(|(at, _)| *at < last_word_end)
        .collect();
    let mut last = first_word;
    for (at, _) in &during {
        assert!(
            at.saturating_sub(last) <= Duration::from_millis(1500),
            "the bar froze from {last:?} to {at:?} while the speaker went on: {:?}",
            with.shown
        );
        last = *at;
    }
    assert!(
        last_word_end.saturating_sub(last) <= Duration::from_millis(1500),
        "no new words after {last:?} while the speaker went on to {last_word_end:?}: {:?}",
        with.shown
    );

    let delivered = words(&with.text);
    for (at, text) in &with.shown {
        let shown = words(text);
        assert!(
            shown.len() <= spoken_by(*at),
            "a preview at {at:?} shows words not yet spoken: {text:?}"
        );
        // A seam that repeated or dropped a word every time the window moved would add an edit
        // each time. The recognizer alone gets a word or two wrong.
        assert!(
            edits_to_start_of(&shown, &delivered) <= 2.max(shown.len() / 8),
            "a preview at {at:?} strays from the delivered text: {text:?} against {:?}",
            with.text
        );
    }
}

/// On a busy GPU previews fall behind the speaker and decode the oldest part of the speech
/// they have not shown yet. Where that part ends in a pause between sentences, and the decode
/// at the pause was cut short because the speaker went on, a preview must still move on, and
/// the bar must not wait for the next pause to change.
#[test]
fn previews_keep_up_across_short_pauses_on_a_busy_gpu() {
    let (Some(model), Some(audio)) = (
        model_path(MODEL_FILE),
        with_pauses(
            &[
                "fast-320.wav",
                "fast-260.wav",
                "normal-pace.wav",
                "fast-320.wav",
                "fast-260.wav",
            ],
            400,
        ),
    ) else {
        eprintln!("skipped: needs {MODEL_FILE} and the fixtures (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    let reference = engine
        .transcribe(
            &audio,
            &SttOptions {
                word_timings: true,
                ..SttOptions::default()
            },
        )
        .unwrap();
    let ms = |m: u32| Duration::from_millis(u64::from(m));
    let first_word = ms(reference.segments.first().expect("word timings").start_ms);
    let last_word_end = ms(reference.segments.last().expect("word timings").end_ms);

    // Every decode takes three times as long against the speech, so the decodes at most pauses
    // are cut short.
    const PACE: f64 = 3.0;
    let without = dictate_at(&mut engine, &audio, &SttOptions::default(), PACE);
    let with = dictate_at(
        &mut engine,
        &audio,
        &SttOptions {
            live_preview: true,
            ..SttOptions::default()
        },
        PACE,
    );
    assert_eq!(
        with.text, without.text,
        "previews must not change the delivered text"
    );

    // A second of the clock at most, not until the next pause.
    let longest = Duration::from_secs(1).mul_f64(PACE);
    let mut last = first_word;
    for (at, _) in with.shown.iter().filter(|(at, _)| *at < last_word_end) {
        assert!(
            at.saturating_sub(last) <= longest,
            "the bar froze from {last:?} to {at:?} of the audio while the speaker went on: {:?}",
            with.shown
        );
        last = *at;
    }
    assert!(
        last_word_end.saturating_sub(last) <= longest,
        "no new words after {last:?} while the speaker went on to {last_word_end:?}: {:?}",
        with.shown
    );
}

/// The key going down interrupts a pass on cancelled audio, which gives the recognizer back
/// within one decoding step: the encoder cannot be stopped, the decoder stops between steps. A
/// key that ends a dictation early, Escape or Cancel, drops its stream, and a preview in flight
/// must give the recognizer back as fast.
#[test]
fn a_preview_gives_way_to_a_key_press_as_fast_as_an_interrupted_pass() {
    let (Some(model), Some(speech)) = (model_path(MODEL_FILE), without_pauses(&["fast-320.wav"]))
    else {
        eprintln!("skipped: needs {MODEL_FILE} and the fixtures (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    // 1.2 s of speech that ends in the middle of a word, so the stream decodes no pause, and a
    // preview hears all of it, as the longest window does.
    let audio = &speech[..SAMPLE_RATE as usize * 6 / 5];
    let previews = SttOptions {
        live_preview: true,
        ..SttOptions::default()
    };

    // Previews start on this audio: one finishes and is shown.
    let mut stream = engine.start_stream(&previews).unwrap();
    stream.feed(audio).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while stream.live().shown.is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(stream.live().shown.is_some(), "no preview ran on the audio");
    drop(stream);

    let mut pass = Vec::new();
    let mut preview = Vec::new();
    for into in (2..=24).step_by(2).map(Duration::from_millis) {
        let cancel = PassCancel::new();
        pass.push(std::thread::scope(|scope| {
            let run = scope
                .spawn(|| engine.transcribe_cancellable(audio, &SttOptions::default(), &cancel));
            std::thread::sleep(into);
            let pressed = Instant::now();
            cancel.cancel();
            let _ = run.join();
            pressed.elapsed()
        }));

        let mut stream = engine.start_stream(&previews).unwrap();
        stream.feed(audio).unwrap();
        std::thread::sleep(into);
        let pressed = Instant::now();
        drop(stream);
        preview.push(pressed.elapsed());
    }
    let median = |waits: &mut Vec<Duration>| {
        waits.sort();
        waits[waits.len() / 2]
    };
    let (pass_median, preview_median) = (median(&mut pass), median(&mut preview));
    assert!(
        // About 1 and 3 ms. A stream that waited for its preview to finish took about 15.
        preview_median <= pass_median + Duration::from_millis(5),
        "a preview gave the recognizer back in {preview_median:?} at the median, an \
         interrupted pass in {pass_median:?}: previews {preview:?}, passes {pass:?}"
    );
}

/// With vocabulary Parakeet decodes whole stretches like Cohere does, but each of its passes
/// costs about ten times the CPU, so it shows only what it decodes at pauses.
#[test]
fn parakeet_with_vocabulary_shows_no_previews_while_speech_continues() {
    let (Some(model), Some(audio)) = (model_path(PARAKEET_FILE), clip(VOCAB_CLIP)) else {
        eprintln!("skipped: needs {PARAKEET_FILE} and fixtures/{VOCAB_CLIP} (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let opts = SttOptions {
        hints: vec!["NoteSector".to_owned()],
        ..SttOptions::default()
    };

    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    let without = dictate(&mut engine, &audio, &opts);
    let with = dictate(
        &mut engine,
        &audio,
        &SttOptions {
            live_preview: true,
            ..opts.clone()
        },
    );

    // Previews would change the text every few hundred milliseconds. Decodes at pauses change
    // it once or twice on this sentence, and one of them can finish in one run and be cut
    // short by speech in the other.
    assert!(
        with.shown.len() <= without.shown.len() + 1,
        "Parakeet with vocabulary must not preview: {:?} against {:?} without previews",
        with.shown,
        without.shown
    );
    assert_eq!(with.text, without.text);
}
