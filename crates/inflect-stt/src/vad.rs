use inflect_core::SAMPLE_RATE;
use inflect_core::voice::{VoiceTracker, sound_range};

/// Analysis frame duration in milliseconds (20 ms = 320 samples at 16 kHz).
pub const FRAME_MS: u32 = 20;
pub const FRAME_SAMPLES: usize = (SAMPLE_RATE as usize * FRAME_MS as usize) / 1000;

/// Alignment stride (80 ms = 1280 samples) matching FastConformer 8x subsampling frames.
const TRIM_ALIGN_SAMPLES: usize = (SAMPLE_RATE as usize * 80) / 1000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimConfig {
    /// Sound kept before the first speech and after the last.
    pub pad_ms: u32,
    /// Minimum total silence removed (leading + trailing) before slicing the buffer.
    /// Avoids perturbing short natural lead-ins while still trimming long push-to-talk pauses.
    pub min_trim_ms: u32,
}

impl Default for TrimConfig {
    fn default() -> Self {
        Self {
            pad_ms: 300,
            min_trim_ms: 400,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimmedAudio<'a> {
    pub samples: &'a [f32],
    pub lead_samples: usize,
}

impl TrimmedAudio<'_> {
    pub fn lead_ms(&self) -> u32 {
        samples_to_ms(self.lead_samples)
    }
}

/// Trim leading and trailing silence while retaining `cfg.pad_ms` around active speech.
///
/// The buffer is a piece of sound with a voice in it, so whatever stands out from the room counts.
/// Returns `None` when nothing does.
/// Leaves the buffer untouched when fewer than `cfg.min_trim_ms` of outer silence would be removed.
pub fn trim_silence<'a>(samples: &'a [f32], cfg: &TrimConfig) -> Option<TrimmedAudio<'a>> {
    let speech = sound_range(samples)?;
    let pad_samples = ms_to_samples(cfg.pad_ms);
    let raw_start = speech.start.saturating_sub(pad_samples);
    let start = (raw_start / TRIM_ALIGN_SAMPLES) * TRIM_ALIGN_SAMPLES;
    let end = (speech.end + pad_samples).min(samples.len());
    let saved_samples = start + samples.len().saturating_sub(end);

    if saved_samples < ms_to_samples(cfg.min_trim_ms) {
        return Some(TrimmedAudio {
            samples,
            lead_samples: 0,
        });
    }

    Some(TrimmedAudio {
        samples: &samples[start..end],
        lead_samples: start,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PauseChunkConfig {
    pub enabled: bool,
    pub rms_threshold: f32,
    pub min_pause_ms: u32,
    pub min_audio_before_chunk_ms: u32,
    pub min_chunk_ms: u32,
    pub max_chunk_ms: u32,
}

impl PauseChunkConfig {
    /// Policy for models whose encoder scales linearly with audio duration (Cohere Nano, Parakeet).
    pub fn for_linear_model() -> Self {
        Self {
            enabled: true,
            rms_threshold: 0.012,
            min_pause_ms: 200,
            min_audio_before_chunk_ms: 10_000,
            min_chunk_ms: 4_000,
            max_chunk_ms: 15_000,
        }
    }

    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::for_linear_model()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioChunk {
    pub samples: Vec<f32>,
    pub start_sample: usize,
}

impl AudioChunk {
    pub fn start_ms(&self) -> u32 {
        samples_to_ms(self.start_sample)
    }
}

#[derive(Debug, Clone, Copy)]
struct SilenceGap {
    start_frame: usize,
    end_frame: usize,
}

impl SilenceGap {
    fn midpoint_frame(self) -> usize {
        self.start_frame + (self.end_frame - self.start_frame) / 2
    }
}

/// Buffers streaming audio and emits finished clauses at energy pauses once a recording is long
/// enough for chunking to reduce release latency.
#[derive(Debug)]
pub struct PauseChunker {
    cfg: PauseChunkConfig,
    pending: Vec<f32>,
    base_sample: usize,
    total_samples: usize,
    frame_rms: Vec<f32>,
    in_silence_start: Option<usize>,
    pauses: Vec<SilenceGap>,
}

impl PauseChunker {
    pub fn new(cfg: PauseChunkConfig) -> Self {
        Self {
            cfg,
            pending: Vec::new(),
            base_sample: 0,
            total_samples: 0,
            frame_rms: Vec::new(),
            in_silence_start: None,
            pauses: Vec::new(),
        }
    }

    pub fn total_samples(&self) -> usize {
        self.total_samples
    }

    pub fn base_sample(&self) -> usize {
        self.base_sample
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Drops the first `split_sample` samples from the pending buffer after their text has been
    /// committed out-of-band (e.g. confirmed sentence commit). Returns the number of samples
    /// actually discarded.
    pub fn discard_prefix(&mut self, split_sample: usize) -> usize {
        let clamped = split_sample.min(self.pending.len());
        if clamped == 0 {
            return 0;
        }
        let split_frame = clamped / FRAME_SAMPLES;
        let _ = self.drain_prefix(split_frame, clamped);
        clamped
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<AudioChunk> {
        self.total_samples = self.total_samples.saturating_add(samples.len());
        self.pending.extend_from_slice(samples);
        if !self.cfg.enabled {
            return Vec::new();
        }

        self.scan_new_frames();

        let min_trigger_samples = ms_to_samples(self.cfg.min_audio_before_chunk_ms);
        let max_chunk_samples = ms_to_samples(self.cfg.max_chunk_ms);
        let min_chunk_frames = ms_to_frames(self.cfg.min_chunk_ms).max(1);
        let min_pause_frames = ms_to_frames(self.cfg.min_pause_ms).max(1);

        let mut emitted = Vec::new();
        while self.pending.len() >= min_trigger_samples {
            let split_frame = self
                .find_pause_split(min_chunk_frames, min_pause_frames)
                .or_else(|| {
                    if self.pending.len() >= max_chunk_samples {
                        self.find_quietest_frame(min_chunk_frames)
                    } else {
                        None
                    }
                });

            let Some(frame_idx) = split_frame else {
                break;
            };
            let split_sample = (frame_idx * FRAME_SAMPLES).min(self.pending.len());
            if split_sample == 0 {
                break;
            }
            emitted.push(self.drain_prefix(frame_idx, split_sample));
        }

        emitted
    }

    /// The audio a decode of everything not yet taken would hear, given where speech last
    /// ended in the whole stream. `None` when that audio holds no speech.
    ///
    /// Recorded audio more than `quiet_samples` past the last speech is left out, so the cut
    /// stops moving once the speaker has been quiet that long and a decode started then stays
    /// valid.
    pub fn tail_cut(&self, speech_end: Option<usize>, policy: &TailPolicy) -> Option<TailCut> {
        let speech_end = speech_end.filter(|&end| end > self.base_sample)?;
        let total = self.base_sample + self.pending.len();
        let quiet_end = speech_end.saturating_add(policy.quiet_samples);
        let end_sample = quiet_end.min(total);
        Some(TailCut {
            start_sample: self.base_sample,
            end_sample,
            silence_fill: policy
                .silence_samples
                .saturating_sub(end_sample - speech_end),
            settled: quiet_end <= total,
        })
    }

    /// Audio not yet taken, up to an absolute sample index.
    pub fn pending_until(&self, end_sample: usize) -> &[f32] {
        let len = end_sample
            .saturating_sub(self.base_sample)
            .min(self.pending.len());
        &self.pending[..len]
    }

    pub fn take_remaining(&mut self) -> Option<AudioChunk> {
        if self.pending.is_empty() {
            return None;
        }
        let samples = std::mem::take(&mut self.pending);
        let start_sample = self.base_sample;
        self.base_sample = self.base_sample.saturating_add(samples.len());
        self.frame_rms.clear();
        self.in_silence_start = None;
        self.pauses.clear();
        Some(AudioChunk {
            samples,
            start_sample,
        })
    }

    fn scan_new_frames(&mut self) {
        let min_pause_frames = ms_to_frames(self.cfg.min_pause_ms).max(1);
        let total_full_frames = self.pending.len() / FRAME_SAMPLES;
        let already = self.frame_rms.len();

        for idx in already..total_full_frames {
            let start = idx * FRAME_SAMPLES;
            let rms = frame_rms(&self.pending[start..start + FRAME_SAMPLES]);
            self.frame_rms.push(rms);

            if rms < self.cfg.rms_threshold {
                if self.in_silence_start.is_none() {
                    self.in_silence_start = Some(idx);
                }
            } else if let Some(s) = self.in_silence_start.take()
                && idx - s >= min_pause_frames
            {
                self.pauses.push(SilenceGap {
                    start_frame: s,
                    end_frame: idx,
                });
            }
        }
    }

    fn find_pause_split(&self, min_chunk_frames: usize, min_pause_frames: usize) -> Option<usize> {
        if let Some(s) = self.in_silence_start {
            let end = self.frame_rms.len();
            if end.saturating_sub(s) >= min_pause_frames {
                let mid = s + (end - s) / 2;
                if mid >= min_chunk_frames {
                    return Some(mid);
                }
            }
        }

        self.pauses
            .iter()
            .rev()
            .map(|gap| gap.midpoint_frame())
            .find(|&mid| mid >= min_chunk_frames && mid < self.frame_rms.len())
    }

    fn find_quietest_frame(&self, min_chunk_frames: usize) -> Option<usize> {
        let lookback_guard = ms_to_frames(1_000);
        let search_end = self.frame_rms.len().saturating_sub(lookback_guard);
        if search_end <= min_chunk_frames {
            return None;
        }
        let mut best_idx = min_chunk_frames;
        let mut best_rms = f32::INFINITY;
        for (offset, &rms) in self.frame_rms[min_chunk_frames..search_end]
            .iter()
            .enumerate()
        {
            if rms < best_rms {
                best_rms = rms;
                best_idx = min_chunk_frames + offset;
            }
        }
        Some(best_idx)
    }

    fn drain_prefix(&mut self, split_frame: usize, split_sample: usize) -> AudioChunk {
        let remainder = self.pending.split_off(split_sample);
        let chunk_samples = std::mem::replace(&mut self.pending, remainder);
        let start_sample = self.base_sample;
        self.base_sample = self.base_sample.saturating_add(split_sample);

        if split_frame <= self.frame_rms.len() {
            self.frame_rms.drain(..split_frame);
        } else {
            self.frame_rms.clear();
        }

        self.in_silence_start = self.in_silence_start.map(|s| s.saturating_sub(split_frame));

        let mut next_pauses = Vec::with_capacity(self.pauses.len());
        for gap in self.pauses.drain(..) {
            if gap.end_frame > split_frame {
                next_pauses.push(SilenceGap {
                    start_frame: gap.start_frame.saturating_sub(split_frame),
                    end_frame: gap.end_frame - split_frame,
                });
            }
        }
        self.pauses = next_pauses;

        AudioChunk {
            samples: chunk_samples,
            start_sample,
        }
    }
}

/// How the end of a recording is handed to the recognizer.
///
/// The recognizer punctuates reliably only when it hears a stretch of silence after the last
/// word. Waiting for that much real silence would delay decoding, so the recorded part is cut
/// short and the rest is filled in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailPolicy {
    /// Recorded audio kept after the last speech. Once the speaker has been quiet this long
    /// the tail can be decoded ahead of release.
    pub quiet_samples: usize,
    /// Silence the recognizer hears after the last speech, recorded and filled together.
    pub silence_samples: usize,
}

/// The span of a stream, in absolute samples, that a decode of the unsent audio hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailCut {
    pub start_sample: usize,
    pub end_sample: usize,
    /// Digital silence to append so the recognizer hears the whole tail the policy asks for.
    pub silence_fill: usize,
    /// The speaker has been quiet long enough that more silence will not move the cut.
    pub settled: bool,
}

/// Follows a stream and remembers where speech last ended.
#[derive(Debug, Default)]
pub struct SpeechEndTracker {
    voice: VoiceTracker,
}

impl SpeechEndTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Absolute sample index just past the last word.
    pub fn speech_end(&self) -> Option<usize> {
        self.voice.words_end()
    }

    /// Quiet since the last word, in samples of whole frames.
    pub fn quiet_samples(&self) -> Option<usize> {
        self.speech_end().map(|end| self.voice.heard() - end)
    }

    /// Returns `true` when these samples revealed words.
    pub fn push(&mut self, samples: &[f32]) -> bool {
        let before = self.speech_end();
        self.voice.push(samples);
        self.speech_end() != before
    }
}

/// Whether `c` is written without a space before the next word: Chinese and Japanese letters and
/// marks.
pub(crate) fn is_unspaced(c: char) -> bool {
    matches!(c,
        '\u{3001}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff9f}'
        | '\u{20000}'..='\u{3ffff}')
}

pub fn join_chunk_text(existing: &str, next: &str) -> String {
    let left = existing.trim_end();
    let right = next.trim();
    if right.is_empty() {
        return left.to_owned();
    }
    if left.is_empty() {
        return right.to_owned();
    }
    let (last, first) = (left.chars().next_back(), right.chars().next());
    let starts_with_punct = first.is_some_and(|c| matches!(c, ',' | '.' | '!' | '?' | ';' | ':'));
    if starts_with_punct || last.is_some_and(is_unspaced) && first.is_some_and(is_unspaced) {
        format!("{left}{right}")
    } else {
        format!("{left} {right}")
    }
}

/// Extract a trailing context prompt slice safe to pass to `RunOptions::prompt`.
pub fn context_prompt_tail(committed: &str, max_chars: usize) -> Option<String> {
    let sanitized = strip_control_tokens(committed);
    let trimmed = sanitized.trim();
    if trimmed.is_empty() || max_chars == 0 {
        return None;
    }
    if trimmed.chars().count() <= max_chars {
        return Some(trimmed.to_owned());
    }

    let char_indices: Vec<(usize, char)> = trimmed.char_indices().collect();
    let start_char_idx = char_indices.len().saturating_sub(max_chars);
    let start_byte = char_indices[start_char_idx].0;
    let slice = &trimmed[start_byte..];
    if let Some(ws) = slice.find(char::is_whitespace) {
        let candidate = slice[ws..].trim_start();
        if !candidate.is_empty() {
            return Some(candidate.to_owned());
        }
    }
    Some(slice.to_owned())
}

fn strip_control_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find("<|") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        if let Some(close) = after_open.find("|>") {
            rest = &after_open[close + 2..];
        } else {
            rest = &rest[open..];
            break;
        }
    }
    out.push_str(rest);
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedWord {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceCommit {
    pub committed_text: String,
    pub remainder_text: String,
    pub committed_word_count: usize,
    pub split_sample: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SentenceCommitConfig {
    pub min_commit_ms: u32,
    pub min_trailing_words: usize,
    pub min_trailing_ms: u32,
    pub max_cut_rms: f32,
}

impl Default for SentenceCommitConfig {
    fn default() -> Self {
        Self {
            min_commit_ms: 3_500,
            min_trailing_words: 4,
            min_trailing_ms: 1_500,
            max_cut_rms: 0.025,
        }
    }
}

/// Finds the latest internal sentence boundary in `words` that is confirmed by subsequent speech
/// in the same full-context decode and backed by a quiet acoustic cut in `pending_audio`.
///
/// Timestamps in `words` are relative to `pending_audio[lead_samples..]`.
pub fn find_confirmed_sentence_commit(
    full_text: &str,
    words: &[TimedWord],
    pending_audio: &[f32],
    lead_samples: usize,
    cfg: &SentenceCommitConfig,
) -> Option<SentenceCommit> {
    if words.len() <= cfg.min_trailing_words || pending_audio.is_empty() {
        return None;
    }

    let last_end_ms = words.last()?.end_ms;
    let word_byte_ends = map_words_to_text_ends(full_text, words)?;

    let max_idx = words.len() - cfg.min_trailing_words - 1;
    for i in (0..=max_idx).rev() {
        let cur = &words[i];
        let next = &words[i + 1];

        if cur.end_ms < cfg.min_commit_ms {
            break;
        }
        if last_end_ms.saturating_sub(cur.end_ms) < cfg.min_trailing_ms {
            continue;
        }
        if !is_strong_sentence_end(&cur.text) || !starts_capitalized(&next.text) {
            continue;
        }
        // Reject wildly inverted timestamps from failed alignment.
        if next.start_ms.saturating_add(40) < cur.end_ms {
            continue;
        }

        let Some(split_sample) = find_quiet_cut_sample(
            pending_audio,
            lead_samples,
            cur.end_ms,
            next.start_ms,
            cfg.max_cut_rms,
        ) else {
            continue;
        };

        let byte_end = word_byte_ends[i];
        let committed_text = full_text[..byte_end].trim().to_owned();
        let remainder_text = full_text[byte_end..].trim().to_owned();
        if committed_text.is_empty() || remainder_text.is_empty() {
            continue;
        }

        return Some(SentenceCommit {
            committed_text,
            remainder_text,
            committed_word_count: i + 1,
            split_sample,
        });
    }

    None
}

fn map_words_to_text_ends(full_text: &str, words: &[TimedWord]) -> Option<Vec<usize>> {
    let mut ends = Vec::with_capacity(words.len());
    let mut cursor = 0usize;
    for w in words {
        let needle = w.text.trim();
        if needle.is_empty() {
            ends.push(cursor);
            continue;
        }
        let rest = &full_text[cursor..];
        let ws = rest.len() - rest.trim_start().len();
        cursor += ws;
        if !full_text[cursor..].starts_with(needle) {
            return None;
        }
        cursor += needle.len();
        ends.push(cursor);
    }
    Some(ends)
}

fn is_strong_sentence_end(word: &str) -> bool {
    let trimmed = word
        .trim()
        .trim_end_matches(['"', '\'', ')', ']', '\u{201D}', '\u{2019}']);
    if trimmed.is_empty() || trimmed.ends_with("...") {
        return false;
    }
    let Some(last) = trimmed.chars().last() else {
        return false;
    };
    if matches!(last, '!' | '?') {
        return true;
    }
    if last != '.' {
        return false;
    }
    let stem = &trimmed[..trimmed.len() - 1];
    if stem.is_empty() {
        return false;
    }
    // Single-letter initials (e.g. "J.") or multi-dot acronyms (e.g. "U.S.", "e.g.").
    if stem.chars().count() == 1 || stem.contains('.') {
        return false;
    }
    let lower = stem.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "mr" | "mrs"
            | "ms"
            | "dr"
            | "prof"
            | "st"
            | "jr"
            | "sr"
            | "vs"
            | "etc"
            | "inc"
            | "ltd"
            | "corp"
            | "no"
            | "fig"
            | "approx"
            | "dept"
            | "gov"
            | "gen"
            | "col"
            | "lt"
            | "sgt"
            | "capt"
            | "rev"
            | "hon"
            | "sen"
            | "rep"
            | "jan"
            | "feb"
            | "mar"
            | "apr"
            | "jun"
            | "jul"
            | "aug"
            | "sep"
            | "sept"
            | "oct"
            | "nov"
            | "dec"
    )
}

fn starts_capitalized(word: &str) -> bool {
    let trimmed = word
        .trim_start()
        .trim_start_matches(['"', '\'', '(', '[', '\u{201C}', '\u{2018}']);
    trimmed.chars().next().is_some_and(char::is_uppercase)
}

fn find_quiet_cut_sample(
    pending_audio: &[f32],
    lead_samples: usize,
    prev_end_ms: u32,
    next_start_ms: u32,
    max_cut_rms: f32,
) -> Option<usize> {
    let end_sample = lead_samples.saturating_add(ms_to_samples(prev_end_ms));
    let start_sample = lead_samples.saturating_add(ms_to_samples(next_start_ms));
    let lo = end_sample.min(start_sample);
    let hi = end_sample.max(start_sample).min(pending_audio.len());
    if lo >= pending_audio.len() {
        return None;
    }

    // Search a 20 ms-stepped window across the inter-word gap (with tiny 20 ms slack for tiny
    // alignment jitter when the words nearly touch) and pick the quietest frame.
    let slack = ms_to_samples(20);
    let win_start = lo.saturating_sub(slack);
    let win_end = hi.saturating_add(slack).min(pending_audio.len());
    if win_end.saturating_sub(win_start) < FRAME_SAMPLES {
        return None;
    }

    // Prefer the exact midpoint when it is already quiet so both sides get clean silence padding.
    let mid = lo + (hi.saturating_sub(lo)) / 2;
    if hi.saturating_sub(lo) >= FRAME_SAMPLES
        && mid >= FRAME_SAMPLES / 2
        && mid + FRAME_SAMPLES / 2 <= pending_audio.len()
    {
        let mid_rms = frame_rms(&pending_audio[mid - FRAME_SAMPLES / 2..mid + FRAME_SAMPLES / 2]);
        if mid_rms <= max_cut_rms {
            return Some(aligned_within(mid, lo, hi));
        }
    }

    let mut best_pos = None;
    let mut best_rms = f32::INFINITY;
    let step = FRAME_SAMPLES / 2; // 10 ms hop
    let mut pos = win_start;
    while pos + FRAME_SAMPLES <= win_end {
        let rms = frame_rms(&pending_audio[pos..pos + FRAME_SAMPLES]);
        if rms < best_rms {
            best_rms = rms;
            best_pos = Some(pos + FRAME_SAMPLES / 2);
        }
        pos += step;
    }

    let cut = best_pos.filter(|_| best_rms <= max_cut_rms)?;
    Some(aligned_within(cut, lo, hi))
}

/// `cut` moved to a frame of the recognizer, when one is between the two words.
fn aligned_within(cut: usize, lo: usize, hi: usize) -> usize {
    let before = (cut / TRIM_ALIGN_SAMPLES) * TRIM_ALIGN_SAMPLES;
    [before, before + TRIM_ALIGN_SAMPLES]
        .into_iter()
        .find(|at| *at > 0 && (lo..=hi).contains(at))
        .unwrap_or(cut)
}

pub fn frame_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s);
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

pub fn ms_to_samples(ms: u32) -> usize {
    (SAMPLE_RATE as usize * ms as usize) / 1000
}

pub fn samples_to_ms(samples: usize) -> u32 {
    ((samples as u64 * 1000) / u64::from(SAMPLE_RATE)).min(u64::from(u32::MAX)) as u32
}

fn ms_to_frames(ms: u32) -> usize {
    (ms as usize) / (FRAME_MS as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_between_two_words_goes_into_neither() {
        let ms = |ms| ms_to_samples(ms);
        // A frame of the recognizer that lies between the words is taken, and no other one.
        assert_eq!(aligned_within(ms(200), ms(150), ms(260)), ms(160));
        assert_eq!(aligned_within(ms(230), ms(170), ms(260)), ms(240));
        assert_eq!(aligned_within(ms(200), ms(170), ms(230)), ms(200));
    }

    #[test]
    fn chinese_and_japanese_clauses_are_joined_without_a_space() {
        assert_eq!(join_chunk_text("你好。", "我来了。"), "你好。我来了。");
        assert_eq!(join_chunk_text("One.", "Two."), "One. Two.");
        assert_eq!(join_chunk_text("안녕", "하세요"), "안녕 하세요");
    }
}
