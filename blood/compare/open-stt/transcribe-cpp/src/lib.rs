//! Hears a word in every tenth of a second that is not silent. The word, the language and the
//! mistakes follow from the sound and the options, so that two sides that ask the same get the
//! same, and any difference in what they ask shows in the text.
//! `cases/stt/scripted.blood` is its twin.
#![allow(clippy::all, clippy::pedantic)]

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
pub use transcribe_cpp_types::*;

pub mod sys {
    pub const TRANSCRIBE_EXT_KIND_PARAKEET_BUFFERED_STREAM: u32 = 0x5342_4B50;
}

#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
    message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn disable_logging() {}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
pub struct ModelOptions {
    pub backend: Backend,
    pub no_mmap: bool,
}

/// The name of its file says what it can.
#[derive(Clone)]
pub struct Model(String);

impl Model {
    pub fn load_with(path: &Path, _: &ModelOptions) -> Result<Self> {
        Ok(Self(path.to_string_lossy().into_owned()))
    }
    pub fn capabilities(&self) -> Result<Capabilities> {
        let mut found = Capabilities {
            native_sample_rate: 16_000,
            languages: Vec::new(),
            translate_target_languages: Vec::new(),
            max_timestamp_kind: TimestampKind::None,
            supports_language_detect: false,
            supports_translate: false,
            supports_streaming: false,
            supports_spec_decode: false,
            max_audio_ms: 0,
        };
        found.languages = LANGUAGES.iter().filter(|_| self.0.contains("languages")).map(ToString::to_string).collect();
        found.max_timestamp_kind = if self.0.contains("times") { TimestampKind::Word } else { TimestampKind::Segment };
        found.supports_streaming = self.0.contains("streams");
        Ok(found)
    }
    pub fn supports(&self, feature: Feature) -> bool {
        self.0.contains(match feature {
            Feature::Vocabulary => "vocabulary",
            Feature::ContextPrompt => "context",
            Feature::TranscriptStyle => "style",
            _ => return false,
        })
    }
    pub fn accepts_ext(&self, _: ExtSlot, _: u32) -> bool {
        self.0.contains("streams")
    }
    pub fn arch(&self) -> String {
        self.0.rsplit('/').next().unwrap().split('.').next().unwrap().to_owned()
    }
    pub fn variant(&self) -> String {
        "scripted".to_owned()
    }
    pub fn backend(&self) -> String {
        "none".to_owned()
    }
    pub fn session_with(&self, _: &SessionOptions) -> Result<Session> {
        Ok(Session { heard: Transcript::default() })
    }
    pub fn diarize_session_with(&self, _: &DiarizeSessionOptions) -> Result<DiarizeSession> {
        Ok(DiarizeSession)
    }
}

#[derive(Default)]
pub struct DiarizeSessionOptions {
    pub n_threads: i32,
}

pub struct DiarizeSession;

impl DiarizeSession {
    pub fn set_cancel_token(&mut self, _: &CancelToken) {}
    pub fn run(&mut self, _: &[f32], _: &DiarizeOptions) -> Result<Vec<SpeakerSegment>> {
        Ok(Vec::new())
    }
}

const LANGUAGES: [&str; 4] = ["en", "de", "zh", "fil"];
const WORDS: [&str; 8] = ["so", "um,", "we", "ship", "it.", "Größe", "你好", "Then"];

pub struct Session {
    heard: Transcript,
}

fn mix(hash: u32, bits: u32) -> u32 {
    (hash ^ bits).wrapping_mul(0x0100_0193)
}

impl Session {
    pub fn set_cancel_token(&mut self, _: &CancelToken) {}
    pub fn clear_cancel_token(&mut self) {}
    pub fn was_aborted(&self) -> bool {
        false
    }

    pub fn run(&mut self, pcm: &[f32], opts: &RunOptions) -> Result<Transcript> {
        if opts.language.as_deref() == Some("zh") {
            return Err(Error { kind: ErrorKind::Unsupported, message: "unsupported request: run".to_owned() });
        }
        if pcm.len() == 1_600 {
            return Err(Error { kind: ErrorKind::InputTooShort, message: "input too short: run".to_owned() });
        }
        let mut out = Transcript::default();
        let mut hash = 0x811c_9dc5;
        let mut said = Vec::new();
        for (i, part) in pcm.chunks(1_600).enumerate() {
            // Raising soft speech differs in the last bit between the languages, and a sum does not.
            hash = mix(mix(hash, part.len() as u32), part.iter().map(|sample| sample.abs()).sum::<f32>() as u32);
            if part.iter().any(|sample| sample.abs() > 0.01) {
                let text = WORDS[(hash >> 8) as usize % WORDS.len()].to_owned();
                said.push(text.clone());
                let t0_ms = i as i64 * 100 - 20;
                out.words.push(Word { t0_ms, t1_ms: t0_ms + 90, text, ..Word::default() });
            }
        }
        let asked = format!(
            "{:08x} {} {:?} {:?} {:?} {}",
            hash,
            opts.timestamps != TimestampKind::None,
            opts.language.as_deref().unwrap_or("-"),
            opts.vocabulary.join("|"),
            opts.prompt.as_deref().unwrap_or("-"),
            opts.transcript_style == TranscriptStyle::Clean,
        );
        out.text = format!(" {} [{asked}] ", said.join(" "));
        out.segments.push(Segment { t0_ms: -5, t1_ms: pcm.len() as i64 / 16, text: format!(" {} ", said.join(" ")), ..Segment::default() });
        out.language = match hash % 4 {
            0 => None,
            n => Some(LANGUAGES[n as usize].to_owned()),
        };
        self.heard = out.clone();
        Ok(out)
    }

    pub fn stream(&mut self, _: &RunOptions, _: &StreamOptions) -> Result<Stream<'_>> {
        Ok(Stream { session: self })
    }
}

/// Nothing is compared with it.
pub struct Stream<'a> {
    session: &'a mut Session,
}

impl Stream<'_> {
    pub fn feed(&mut self, _: &[f32]) -> Result<StreamUpdate> {
        Ok(StreamUpdate::default())
    }
    pub fn text(&self) -> StreamText {
        StreamText::default()
    }
    pub fn finalize(&mut self) -> Result<StreamUpdate> {
        Ok(StreamUpdate::default())
    }
    pub fn snapshot(&self) -> Transcript {
        self.session.heard.clone()
    }
    pub fn reset(&mut self) {}
}
