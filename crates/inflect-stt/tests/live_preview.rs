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
const NAMES_CLIP: &str = "names.wav";
const HEARD_RIGHT_CLIP: &str = "names-heard-right.wav";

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

/// The air of a quiet room: more low sound than high, and it swells a little.
fn room(seconds: usize, rms: f32) -> Vec<f32> {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    // How much of itself each part keeps from one sample to the next: 25, 200 and 1,600 Hz.
    let mut parts = [(0.990, 0.0f32), (0.925, 0.0), (0.53, 0.0)];
    let sound: Vec<f32> = (0..seconds * SAMPLE_RATE as usize)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let even = (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5;
            for (keep, part) in &mut parts {
                *part = *part * *keep + even * (1.0 - *keep * *keep).sqrt();
            }
            let turn = std::f32::consts::TAU * i as f32 / SAMPLE_RATE as f32;
            let swell = 1.0 + 0.4 * (0.9 * turn).sin();
            swell * parts.iter().map(|(_, part)| part).sum::<f32>()
        })
        .collect();
    let own = (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt();
    sound.iter().map(|s| s * rms / own).collect()
}

const LIVE: SttOptions = SttOptions {
    language: None,
    hints: Vec::new(),
    names: Vec::new(),
    word_timings: false,
    live_preview: true,
    without_slips: false,
};

/// Raised to the loudness of a voice, the sound of a room makes the recognizer write "Yeah" and
/// "Thank you".
#[test]
fn a_room_in_which_nobody_speaks_shows_no_word() {
    let Some(model) = model_path(MODEL_FILE) else {
        eprintln!("skipped: needs {MODEL_FILE}");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    for rms in [0.000_2, 0.000_6, 0.002] {
        let heard = dictate(&mut engine, &room(12, rms), &LIVE);
        assert_eq!(heard.shown, [], "in a room at {rms}");
    }
}

/// The room after the last word is no word either, and a full stop shows only once words follow:
/// the recognizer puts one before every silence.
#[test]
fn nothing_shows_after_the_last_word_and_no_end_mark_comes_and_goes() {
    let (Some(model), Some(speech)) = (
        model_path(MODEL_FILE),
        with_pauses(&["normal-pace.wav", "fast-260.wav"], 700),
    ) else {
        eprintln!("skipped: needs {MODEL_FILE} and the fixtures (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    let ends = Duration::from_secs_f64(speech.len() as f64 / f64::from(SAMPLE_RATE));
    let mut audio = room(speech.len() / SAMPLE_RATE as usize + 7, 0.001_5);
    for (room, said) in audio.iter_mut().zip(&speech) {
        *room += said;
    }
    let in_a_room = dictate(&mut engine, &audio, &LIVE);
    let alone = dictate(&mut engine, &speech, &LIVE);
    assert_eq!(words(&in_a_room.text), words(&alone.text));
    let (_, last) = in_a_room.shown.last().expect("words in the bar");
    assert_eq!(words(last), words(&in_a_room.text));
    for (at, text) in &in_a_room.shown {
        assert!(
            text.ends_with(char::is_alphanumeric),
            "an end mark at {at:?} with nothing after it: {text:?}"
        );
        assert!(
            *at < ends + Duration::from_secs(1),
            "the bar changed at {at:?}, after the last word at {ends:?}: {text:?}"
        );
    }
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

#[test]
fn a_name_on_the_list_is_heard_and_one_nobody_said_changes_nothing() {
    let (Some(model), Some(audio)) = (model_path(MODEL_FILE), clip(NAMES_CLIP)) else {
        eprintln!("skipped: needs {MODEL_FILE} and fixtures/{NAMES_CLIP} (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    let listening_for = |names: &[&str]| SttOptions {
        names: names.iter().map(|&name| name.to_owned()).collect(),
        ..SttOptions::default()
    };
    let said = listening_for(&["Siobhan", "Xiomara", "Resend"]);
    let plain = engine.transcribe(&audio, &listening_for(&[])).unwrap().text;
    let named = engine.transcribe(&audio, &said).unwrap().text;
    println!("{plain}\n{named}");
    assert!(!said.names.iter().all(|name| plain.contains(name.as_str())));
    assert!(said.names.iter().all(|name| named.contains(name.as_str())));
    // "we send the invoices" is no "Resend", and every other word stays.
    assert!(named.ends_with("we send the invoices by post."), "{named}");

    let unsaid = listening_for(&["Caoimhe", "Bramblewick", "Turso", "Raghunathan"]);
    assert_eq!(engine.transcribe(&audio, &unsaid).unwrap().text, plain);

    // The names of a window arrive when the stream already runs.
    let mut stream = engine.start_stream(&SttOptions::default()).unwrap();
    for (n, piece) in audio.chunks(SAMPLE_RATE as usize / 10).enumerate() {
        if n == 3 {
            stream.listen_for(&said.names).unwrap();
        }
        stream.feed(piece).unwrap();
    }
    let streamed = stream.finish().unwrap().text;
    assert_eq!(words(&streamed), words(&named));
}

#[test]
fn a_listed_name_replaces_no_word_that_was_heard_right() {
    let (Some(model), Some(audio)) = (model_path(MODEL_FILE), clip(HEARD_RIGHT_CLIP)) else {
        eprintln!("skipped: needs {MODEL_FILE} and fixtures/{HEARD_RIGHT_CLIP} (make fixtures)");
        return;
    };
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let mut engine = NativeSttEngine::new();
    engine.load(&model).unwrap();
    // Somebody else, and a sentence that would say the opposite.
    let names = ["Erin", "Marlin", "node.js"].map(str::to_owned).to_vec();
    let opts = SttOptions {
        names,
        ..SttOptions::default()
    };
    let named = engine.transcribe(&audio, &opts).unwrap().text;
    for said in ["Aaron", "Marlon", "want no JS on"] {
        assert!(named.contains(said), "{named}");
    }
}

/// A window can show such text, and the words said into it must not be lost over it.
#[test]
fn a_word_the_library_refuses_fails_no_dictation() {
    let _gpu = GPU.lock().unwrap_or_else(|e| e.into_inner());
    for (file, name) in [(MODEL_FILE, NAMES_CLIP), (PARAKEET_FILE, VOCAB_CLIP)] {
        let (Some(model), Some(audio)) = (model_path(file), clip(name)) else {
            eprintln!("skipped: needs {file} and fixtures/{name} (make fixtures)");
            continue;
        };
        let mut engine = NativeSttEngine::new();
        engine.load(&model).unwrap();
        let odd = ["Lorcan\0", "\0", "<unk>", "<|en|>", "\nmeeting\n"].map(str::to_owned);
        let opts = SttOptions {
            hints: odd.to_vec(),
            names: odd.to_vec(),
            ..SttOptions::default()
        };
        let plain = engine.transcribe(&audio, &SttOptions::default()).unwrap();
        assert_eq!(engine.transcribe(&audio, &opts).unwrap().text, plain.text);

        let mut stream = engine.start_stream(&SttOptions::default()).unwrap();
        stream.listen_for(&odd).unwrap();
        for piece in audio.chunks(SAMPLE_RATE as usize / 10) {
            stream.feed(piece).unwrap();
        }
        assert_eq!(words(&stream.finish().unwrap().text), words(&plain.text));
    }
}
