use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub fn words(text: &str) -> Vec<&str> {
    words_of(text)
}

pub fn steadied(shown: &str, text: &str) -> Option<String> {
    steady(shown, text)
}

pub fn stray_stops(text: &str) -> String {
    without_stray_stops(text)
}

/// A text that comes in, with what it is or what happens to it.
#[derive(Serialize, Deserialize, Clone)]
pub struct Seen {
    pub kind: u8,
    pub text: String,
}

/// What is shown of previews, one after the other. Those of `kind` 1 were whole.
pub fn finished(previews: &[Seen]) -> Vec<String> {
    let mut last = None;
    previews.iter().map(|it| finished_words(&it.text, it.kind == 1, &mut last).to_owned()).collect()
}

pub fn paused(text: &str) -> Value {
    let it = PauseText { committed: String::new(), text: text.to_owned(), end: 0 };
    json!({"sure_after": it.sure_after(), "before": it.without_last_word(7).text})
}

/// The live text after each step: 0 settles, 1 shows, 2 shows a preview, and 3 takes back what was
/// settled.
pub fn lived(steps: &[Seen]) -> Vec<LiveText> {
    let shared = Mutex::new(StreamSharedState::default());
    let after = |Seen { kind, text }: &Seen| {
        match kind {
            0 => settle(&shared, text.clone()),
            1 => _ = show(&shared, text),
            2 => _ = show_preview(&shared, text),
            _ => unsettle(&shared),
        }
        shared.lock().unwrap().live.clone()
    };
    steps.iter().map(after).collect()
}

#[derive(Serialize, Deserialize)]
pub struct Said {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

/// A dictation, the words in it, and what goes wrong in the `n`th preview.
#[derive(Serialize, Deserialize)]
pub struct Previewed {
    pub sound: Vec<i16>,
    pub part: usize,
    pub words: Vec<Said>,
    pub faults: Vec<u8>,
    /// After which part a decode at a pause heard everything.
    pub pauses: Vec<usize>,
}

/// What a recognizer writes for `window`: the words in it, the last one as far as it goes.
fn hear(it: &Previewed, window: &PreviewWindow, n: usize) -> Clause {
    let (from, to) = (samples_to_ms(window.start), samples_to_ms(window.end));
    let mut words = Vec::new();
    for word in it.words.iter().filter(|word| word.end_ms > from && word.start_ms < to) {
        words.push(TimedWord {
            text: word.text.clone(),
            start_ms: word.start_ms.saturating_sub(from),
            end_ms: word.end_ms.min(to) - from,
        });
    }
    let fault = it.faults[n % it.faults.len()];
    match (fault, words.len()) {
        (_, 0) => {}
        (1, n) => words[n - 1].text = "so".to_owned(),
        (2, _) => words[0].text = "Then".to_owned(),
        (3, n) => words[n - 1].text += ".",
        (4, _) => words[0].text = "- ".to_owned() + &words[0].text,
        (5, _) => words.clear(),
        _ => {}
    }
    let text = words.iter().fold(String::new(), |text, word| join_chunk_text(&text, &word.text));
    if fault == 6 {
        words.clear();
    }
    let lead_samples = if fault == 7 { 1_280 } else { 0 };
    Clause { text, segments: Vec::new(), language: None, words, lead_samples }
}

/// Follows a dictation and gives every window that a preview decodes and what it shows.
pub fn previewed(it: &Previewed) -> Value {
    let sound: Vec<f32> = it.sound.iter().map(|&s| f32::from(s) / 32_768.0).collect();
    let mut chunker = PauseChunker::new(PauseChunkConfig::disabled());
    let mut tracker = crate::vad::SpeechEndTracker::new();
    let mut schedule = PreviewSchedule::new();
    let policy = TailPolicy { quiet_samples: ms_to_samples(60), silence_samples: ms_to_samples(300) };
    let mut out = Vec::new();
    for (i, part) in sound.chunks(it.part).enumerate() {
        chunker.push(part);
        tracker.push(part);
        if it.pauses.contains(&i) {
            let all = PreviewWindow { start: 0, end: chunker.total_samples(), silence_fill: 0, catching_up: false };
            let heard = hear(it, &all, 0).text;
            out.push(json!({"window": [], "shown": null, "heard_last": schedule.heard_last(&heard)}));
            schedule.restart(chunker.base_sample(), chunker.total_samples(), &heard);
        }
        if let Some(Ok(window)) = schedule.due(&chunker, tracker.speech_end(), &policy, &TrimConfig::default()) {
            let speech_end = tracker.speech_end().unwrap_or(0);
            let clause = hear(it, &window, out.len());
            let shown = schedule.shown_after(&clause, &window, speech_end, &chunker);
            out.push(json!({
                "window": [window.start, window.end, window.silence_fill, usize::from(window.catching_up)],
                "shown": shown,
                "heard_last": schedule.heard_last(&clause.text),
            }));
            schedule.heard_until = speech_end;
        }
    }
    json!(out)
}
