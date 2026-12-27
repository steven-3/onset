//! Pauses, cuts and joins: what decides which sound a decode hears.

use crate::core_voice::{noise, samples, span, spoken};
use crate::table::Module;
use crate::texts::Random;
use open_stt::vad::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const RATE: usize = 16_000;

/// Speech, noise and quiet of about `seconds`, as a microphone gives it.
pub fn dictation(said: &[Vec<f32>], seconds: usize, random: &mut Random) -> Vec<i16> {
    let mut sound = Vec::new();
    let level = 10f32.powf(-(random.fraction() as f32) * 2.2);
    while sound.len() < seconds * RATE {
        let long = random.below(2 * RATE) + 160;
        let quiet = random.below(RATE * 7 / 10);
        match random.below(8) {
            0 => sound.extend(noise(long, 10f32.powf(-1.0 - random.fraction() as f32 * 3.0), random)),
            1..=6 if !said.is_empty() => {
                let line = random.pick(said);
                let from = random.below(line.len());
                sound.extend(line[from..].iter().take(3 * long).map(|s| s * level));
            }
            _ => sound.extend((0..long).map(|i| (i as f32 * 0.05).sin() * f32::from(u8::from(i % 3_200 < 2_400)) * level * 0.2)),
        }
        sound.extend(vec![0.0; quiet]);
    }
    sound.truncate(seconds * RATE + random.below(500));
    let room = noise(sound.len(), 10f32.powf(-2.6 - random.fraction() as f32 * 2.0), random);
    sound.iter().zip(room).map(|(s, room)| ((s + room) * 32_767.0).clamp(-32_768.0, 32_767.0) as i16).collect()
}

/// A number that tells two sounds apart.
pub fn mark(sound: &[f32]) -> u32 {
    sound.iter().fold(sound.len() as u32, |all, s| all.rotate_left(5) ^ s.to_bits())
}

#[derive(Serialize, Deserialize)]
struct Followed {
    sound: Vec<i16>,
    part: usize,
    enabled: bool,
    rms_threshold: f32,
    min_pause_ms: u32,
    min_audio_before_chunk_ms: u32,
    min_chunk_ms: u32,
    max_chunk_ms: u32,
    quiet_samples: usize,
    silence_samples: usize,
    /// After which part how many samples of what waits are dropped.
    drops: Vec<(usize, usize)>,
}

fn chunk(chunk: &AudioChunk) -> Value {
    json!({"start": chunk.start_sample, "start_ms": chunk.start_ms(), "mark": mark(&chunk.samples)})
}

fn follow(it: &Followed) -> Value {
    let sound = samples(&it.sound);
    let mut chunker = PauseChunker::new(PauseChunkConfig {
        enabled: it.enabled,
        rms_threshold: it.rms_threshold,
        min_pause_ms: it.min_pause_ms,
        min_audio_before_chunk_ms: it.min_audio_before_chunk_ms,
        min_chunk_ms: it.min_chunk_ms,
        max_chunk_ms: it.max_chunk_ms,
    });
    let policy = TailPolicy { quiet_samples: it.quiet_samples, silence_samples: it.silence_samples };
    let mut tracker = SpeechEndTracker::new();
    let (mut chunks, mut cuts, mut heard) = (Vec::new(), Vec::new(), Vec::new());
    for (i, part) in sound.chunks(it.part).enumerate() {
        chunks.extend(chunker.push(part).iter().map(chunk));
        let news = tracker.push(part);
        for (_, by) in it.drops.iter().filter(|(at, _)| *at == i) {
            let split = chunker.discard_prefix(chunker.base_sample() + by);
            cuts.push(json!([split]));
        }
        if i % 4 == 0 {
            heard.push(json!([usize::from(news), tracker.speech_end().unwrap_or(0), tracker.quiet_samples().unwrap_or(0), chunker.pending_len(), chunker.base_sample(), chunker.total_samples()]));
            if let Some(cut) = chunker.tail_cut(tracker.speech_end(), &policy) {
                cuts.push(json!([cut.start_sample, cut.end_sample, cut.silence_fill, usize::from(cut.settled), mark(chunker.pending_until(cut.end_sample))]));
            }
        }
    }
    json!({"chunks": chunks, "cuts": cuts, "heard": heard, "rest": chunker.take_remaining().as_ref().map(chunk)})
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Word {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

pub fn timed(words: &[Word]) -> Vec<TimedWord> {
    words.iter().map(|w| TimedWord { text: w.text.clone(), start_ms: w.start_ms, end_ms: w.end_ms }).collect()
}

const WORDS: &[&str] = &[
    "Send", "the", "report", "today.", "It", "works.", "Dr.", "Smith", "e.g.", "is", "at", "3.", "p.m.", "Then", "we", "go", "home!", "Why?", "Mr.", "U.S.", "ok.", "\"Done.\"", "Größe.", "Über", "你好。", "再见",
    "etc.", "no.", "No.", "Vol.", "a.", "I", "…", "wait...", "Yes.)",
];

pub fn words(random: &mut Random) -> Vec<Word> {
    let mut at = random.below(400) as u32;
    (0..random.below(26))
        .map(|_| {
            let start_ms = at;
            let end_ms = at + 60 + random.below(500) as u32;
            at = (end_ms + random.below(600) as u32).saturating_sub(40);
            Word { text: (*random.pick(WORDS)).to_owned(), start_ms, end_ms }
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Sentence {
    text: String,
    words: Vec<Word>,
    sound: Vec<i16>,
    lead: usize,
    min_commit_ms: u32,
    min_trailing_words: usize,
    min_trailing_ms: u32,
    max_cut_rms: f32,
}

fn sentence(random: &mut Random) -> Sentence {
    let words = words(random);
    let mut text = if random.one_in(3) { " ".to_owned() } else { String::new() };
    for word in &words {
        text += &word.text;
        text += *random.mostly(&[" "], &["", "  ", "\n"]);
    }
    if random.one_in(12) {
        text = text.replacen("the", "a", 1);
    }
    let lead = random.below(3) * 4_000;
    let long = lead + words.last().map_or(0, |last| last.end_ms as usize * 16) + random.below(4_000);
    // Quiet between the words, now and then not.
    let mut sound = noise(long, 0.002, random);
    for word in &words {
        let from = lead + word.start_ms as usize * 16;
        for s in sound.iter_mut().skip(from).take((word.end_ms - word.start_ms) as usize * 16 - 100) {
            *s += (random.fraction() as f32 - 0.5) * 0.2;
        }
    }
    if random.one_in(12) {
        sound.truncate(random.below(long + 1));
    }
    Sentence {
        text,
        words,
        sound: sound.iter().map(|s| (s * 32_767.0) as i16).collect(),
        lead,
        min_commit_ms: *random.mostly(&[3_500, 500], &[0]),
        min_trailing_words: *random.pick(&[4, 1]),
        min_trailing_ms: *random.mostly(&[1_500, 200], &[0]),
        max_cut_rms: *random.mostly(&[0.025], &[0.0, 0.2]),
    }
}

/// What was said before, and how much of it the recognizer gets.
#[derive(Serialize, Deserialize)]
struct Told {
    text: String,
    most: usize,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let said = spoken();
    let sounds: Vec<Vec<i16>> = (0..200).map(|_| { let long = random.below(8); dictation(&said, long, &mut random) }).collect();
    module.case("trim", sounds, |sound| {
        let sound = samples(sound);
        trim_silence(&sound, &TrimConfig::default()).map(|it| span(&(it.lead_samples..it.lead_samples + it.samples.len())))
    });
    let all: Vec<Followed> = (0..160)
        .map(|_| {
            let long = 3 + random.below(38);
            let least = *random.pick(&[1_000, 4_000]);
            Followed {
                sound: dictation(&said, long, &mut random),
                part: *random.mostly(&[800, 1_600, 4_800], &[333, 16_001]),
                enabled: !random.one_in(5),
                rms_threshold: *random.mostly(&[0.012], &[0.001, 0.05]),
                min_pause_ms: *random.mostly(&[200], &[40, 600]),
                min_audio_before_chunk_ms: *random.mostly(&[10_000, 2_000], &[0]),
                min_chunk_ms: least,
                max_chunk_ms: least + *random.pick(&[11_000, 2_000]),
                quiet_samples: *random.mostly(&[960], &[0, 3_200]),
                silence_samples: *random.mostly(&[4_800], &[0, 1_000]),
                drops: (0..random.below(4)).map(|_| (random.below(60), random.below(40_000))).collect(),
            }
        })
        .collect();
    let chunks: usize = all.iter().map(|it| follow(it)["chunks"].as_array().unwrap().len()).sum();
    assert!(chunks > 200, "{chunks} clauses");
    module.case("follow", all, follow);
    let all: Vec<Sentence> = (0..6_000).map(|_| sentence(&mut random)).collect();
    let commit = |it: &Sentence| {
        let cfg = SentenceCommitConfig { min_commit_ms: it.min_commit_ms, min_trailing_words: it.min_trailing_words, min_trailing_ms: it.min_trailing_ms, max_cut_rms: it.max_cut_rms };
        find_confirmed_sentence_commit(&it.text, &timed(&it.words), &samples(&it.sound), it.lead, &cfg)
            .map(|it| json!({"committed": it.committed_text, "rest": it.remainder_text, "words": it.committed_word_count, "at": it.split_sample}))
    };
    let found = all.iter().filter(|it| commit(it).is_some()).count();
    assert!(found > 500, "{found} sentences");
    module.case("commit", all, commit);
    let texts = module.texts();
    let pairs: Vec<[String; 2]> = (0..20_000).map(|_| [random.pick(&texts).clone(), random.pick(&texts).clone()]).collect();
    module.case("join", pairs, |it| join_chunk_text(&it[0], &it[1]));
    let long: Vec<Told> = texts.iter().map(|text| Told { text: format!("{text} <|en|> {text}"), most: *random.mostly(&[240, 60], &[0, 1, 7]) }).collect();
    module.case("prompt_tail", long, |it| context_prompt_tail(&it.text, it.most));
    module.case("unspaced", (0..0x2_ffff_u32).step_by(7).filter_map(char::from_u32).map(String::from), |c| is_unspaced(c.chars().next().unwrap()));
}
