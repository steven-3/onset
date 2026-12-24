use inflect_core::SAMPLE_RATE;
use inflect_stt::vad::{
    PauseChunkConfig, PauseChunker, SentenceCommitConfig, SpeechEndTracker, TailCut, TailPolicy,
    TimedWord, TrimConfig, context_prompt_tail, find_confirmed_sentence_commit, join_chunk_text,
    trim_silence,
};

fn ms_to_samples(ms: u32) -> usize {
    (SAMPLE_RATE as usize * ms as usize) / 1000
}

fn silence(ms: u32) -> Vec<f32> {
    vec![0.0; ms_to_samples(ms)]
}

fn tone(ms: u32, amp: f32) -> Vec<f32> {
    // 440 Hz sine wave at 16 kHz.
    let n = ms_to_samples(ms);
    (0..n)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            amp * (2.0 * std::f32::consts::PI * 440.0 * t).sin()
        })
        .collect()
}

#[test]
fn trim_silence_returns_none_for_empty_and_all_silent_audio() {
    let cfg = TrimConfig::default();
    assert!(trim_silence(&[], &cfg).is_none());
    assert!(trim_silence(&silence(2_000), &cfg).is_none());
    assert!(trim_silence(&tone(1_000, 0.000_1), &cfg).is_none());
}

#[test]
fn trim_silence_keeps_an_ending_spoken_far_more_softly() {
    let pcm = [
        silence(1_000),
        tone(1_500, 0.1),
        silence(120),
        tone(700, 0.003),
        silence(1_500),
    ]
    .concat();
    let trimmed = trim_silence(&pcm, &TrimConfig::default()).expect("speech must remain");
    let end = trimmed.lead_samples + trimmed.samples.len();
    assert!(end >= ms_to_samples(3_320), "cut at {end}");
    assert!(end <= ms_to_samples(3_700), "cut at {end}");
}

#[test]
fn trim_silence_trims_outer_silence_while_preserving_safety_pad_and_offset() {
    let cfg = TrimConfig::default();
    let mut pcm = Vec::new();
    pcm.extend(silence(1_500));
    pcm.extend(tone(2_000, 0.1));
    pcm.extend(silence(1_500));

    let trimmed = trim_silence(&pcm, &cfg).expect("speech must remain");
    assert!(
        trimmed.lead_ms() >= 1_100 && trimmed.lead_ms() <= 1_300,
        "expected ~1200ms lead offset after 300ms pad, got {}ms",
        trimmed.lead_ms()
    );
    assert_eq!(
        trimmed.lead_samples % ms_to_samples(80),
        0,
        "lead offset must align to 80 ms stride for FastConformer subsampling"
    );
    let trimmed_ms = (trimmed.samples.len() * 1000) / SAMPLE_RATE as usize;
    assert!(
        (2_500..=2_800).contains(&trimmed_ms),
        "expected ~2600ms (2000ms speech + 2x300ms pad), got {trimmed_ms}ms"
    );
}

#[test]
fn trim_silence_skips_trimming_when_outer_silence_savings_are_small() {
    let cfg = TrimConfig::default();
    let mut pcm = Vec::new();
    pcm.extend(silence(360));
    pcm.extend(tone(2_000, 0.1));
    pcm.extend(silence(360));

    let trimmed = trim_silence(&pcm, &cfg).expect("speech must remain");
    assert_eq!(trimmed.lead_samples, 0);
    assert_eq!(trimmed.samples.len(), pcm.len());
}

#[test]
fn trim_silence_preserves_internal_pauses_without_cutting_speech() {
    let cfg = TrimConfig::default();
    let mut pcm = Vec::new();
    pcm.extend(tone(500, 0.1));
    pcm.extend(silence(800));
    pcm.extend(tone(500, 0.1));

    let trimmed = trim_silence(&pcm, &cfg).expect("speech must remain");
    assert_eq!(trimmed.lead_samples, 0);
    assert_eq!(trimmed.samples.len(), pcm.len());
}

#[test]
fn pause_chunker_never_splits_short_utterances_below_threshold() {
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    let mut pcm = Vec::new();
    pcm.extend(tone(3_000, 0.1));
    pcm.extend(silence(600));
    pcm.extend(tone(3_000, 0.1));
    pcm.extend(silence(600));
    pcm.extend(tone(2_000, 0.1));
    // Total is 9.2s (< 10s threshold).

    let mut emitted = Vec::new();
    for piece in pcm.chunks(ms_to_samples(100)) {
        emitted.extend(chunker.push(piece));
    }
    assert!(emitted.is_empty(), "short clip must stay single-pass");

    let rem = chunker.take_remaining().expect("remaining audio");
    assert_eq!(rem.start_sample, 0);
    assert_eq!(rem.samples.len(), pcm.len());
}

#[test]
fn pause_chunker_retroactively_splits_at_clean_pause_once_audio_crosses_threshold() {
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    let mut pcm = Vec::new();
    pcm.extend(tone(4_200, 0.1));
    pcm.extend(silence(600)); // pause 1 at 4.2..4.8s
    pcm.extend(tone(4_200, 0.1));
    pcm.extend(silence(600)); // pause 2 at 9.0..9.6s (midpoint 9.3s)
    pcm.extend(tone(3_800, 0.1)); // total 13.4s

    let mut emitted = Vec::new();
    for piece in pcm.chunks(ms_to_samples(100)) {
        emitted.extend(chunker.push(piece));
    }
    assert_eq!(emitted.len(), 1, "should commit once after crossing 10s");
    let first_ms = (emitted[0].samples.len() * 1000) / SAMPLE_RATE as usize;
    assert!(
        (9_000..=9_600).contains(&first_ms),
        "first chunk should split inside pause 2 (9.0..9.6s), got {first_ms}ms"
    );

    let tail = chunker.take_remaining().expect("tail clause");
    assert_eq!(tail.start_sample, emitted[0].samples.len());
    assert_eq!(emitted[0].samples.len() + tail.samples.len(), pcm.len());
    let tail_ms = (tail.samples.len() * 1000) / SAMPLE_RATE as usize;
    assert!(
        (3_800..=4_400).contains(&tail_ms),
        "tail should be clause 3 (~4.1s), got {tail_ms}ms"
    );
}

#[test]
fn pause_chunker_enforces_hard_cap_when_speaker_never_pauses() {
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    let mut pcm = Vec::new();
    // 20 seconds of continuous speech with one quieter dip around 10s, no full silence.
    pcm.extend(tone(10_000, 0.15));
    pcm.extend(tone(100, 0.03));
    pcm.extend(tone(9_900, 0.15));

    let mut emitted = Vec::new();
    for piece in pcm.chunks(ms_to_samples(100)) {
        emitted.extend(chunker.push(piece));
    }
    assert!(
        !emitted.is_empty(),
        "continuous speech past max_chunk_ms must force a split"
    );
    let tail = chunker.take_remaining().expect("tail");
    let total: usize = emitted.iter().map(|c| c.samples.len()).sum::<usize>() + tail.samples.len();
    assert_eq!(total, pcm.len());
    let tail_ms = (tail.samples.len() * 1000) / SAMPLE_RATE as usize;
    assert!(tail_ms < 15_000, "tail {tail_ms}ms exceeded hard cap");
}

#[test]
fn disabled_chunker_accumulates_without_splitting() {
    let mut chunker = PauseChunker::new(PauseChunkConfig::disabled());
    let mut pcm = Vec::new();
    pcm.extend(tone(12_000, 0.1));
    pcm.extend(silence(500));
    pcm.extend(tone(12_000, 0.1));

    let emitted = chunker.push(&pcm);
    assert!(emitted.is_empty());
    let rem = chunker.take_remaining().expect("all audio");
    assert_eq!(rem.samples.len(), pcm.len());
}

#[test]
fn join_chunk_text_handles_empty_whitespace_and_punctuation() {
    assert_eq!(join_chunk_text("", "  Hello world. "), "Hello world.");
    assert_eq!(join_chunk_text("Hello world.", "   "), "Hello world.");
    assert_eq!(
        join_chunk_text("First clause.", "Second clause."),
        "First clause. Second clause."
    );
    assert_eq!(join_chunk_text("Hello", ", world!"), "Hello, world!");
}

#[test]
fn context_prompt_tail_truncates_on_word_boundary_and_strips_control_tokens() {
    assert_eq!(context_prompt_tail("   ", 100), None);
    assert_eq!(
        context_prompt_tail("hello <|endoftext|> world", 100),
        Some("hello  world".to_owned())
    );
    let long = "alpha beta gamma delta epsilon zeta";
    let tail = context_prompt_tail(long, 15).expect("tail");
    assert!(tail.len() <= 15);
    assert!(tail.ends_with("zeta"));
    assert!(!tail.starts_with(' '));
}

/// Decode once the speaker has been quiet 160 ms. The recognizer hears 300 ms after the last
/// speech, the part that was not recorded yet as digital silence.
fn tail_policy() -> TailPolicy {
    TailPolicy {
        quiet_samples: ms_to_samples(160),
        silence_samples: ms_to_samples(300),
    }
}

fn tracked(parts: &[Vec<f32>], push_len: usize) -> (SpeechEndTracker, Vec<bool>) {
    let all: Vec<f32> = parts.concat();
    let mut tracker = SpeechEndTracker::new();
    let signals = all.chunks(push_len).map(|c| tracker.push(c)).collect();
    (tracker, signals)
}

#[test]
fn speech_end_tracker_reports_no_speech_for_silence_and_faint_hum() {
    let (tracker, signals) = tracked(&[silence(700), tone(700, 0.000_1)], 240);
    assert_eq!(tracker.speech_end(), None);
    assert!(signals.iter().all(|s| !s));
}

#[test]
fn speech_end_tracker_finds_the_same_end_however_the_audio_is_split() {
    let parts = [silence(300), tone(1_000, 0.1), silence(400)];
    let whole = tracked(&parts, 100_000).0.speech_end();
    assert!(whole.is_some_and(|end| end.abs_diff(ms_to_samples(1_300)) <= ms_to_samples(20)));
    for push_len in [1, 240, 333, 4_096] {
        let (tracker, _) = tracked(&parts, push_len);
        assert_eq!(tracker.speech_end(), whole, "push length {push_len}");
    }
}

#[test]
fn speech_end_tracker_does_not_wait_for_a_breath_after_the_last_word() {
    let mut noise = 1u32;
    let mut hiss = |ms: u32, peak: f32| -> Vec<f32> {
        (0..ms_to_samples(ms))
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (noise as f32 / u32::MAX as f32 - 0.5) * 2.0 * peak
            })
            .collect()
    };
    let mut tracker = SpeechEndTracker::new();
    tracker.push(&hiss(300, 0.000_1));
    tracker.push(&tone(1_000, 0.1));
    assert!(tracker.push(&hiss(70, 0.001)));
    let end = tracker.speech_end().unwrap();
    assert!(end.abs_diff(ms_to_samples(1_350)) <= ms_to_samples(10));
    assert!(
        !tracker.push(&hiss(200, 0.001)),
        "a decode would start again"
    );
    assert_eq!(tracker.quiet_samples(), Some(ms_to_samples(1_570) - end));
    // So long can be whispered words.
    assert!(tracker.push(&hiss(180, 0.001)));
    assert_eq!(tracker.speech_end(), Some(ms_to_samples(1_750)));
}

#[test]
fn speech_end_tracker_signals_the_pushes_that_reveal_speech() {
    let mut tracker = SpeechEndTracker::new();
    assert!(!tracker.push(&silence(200)));
    // A moment of sound is not a voice yet.
    assert!(!tracker.push(&tone(40, 0.1)));
    assert_eq!(tracker.speech_end(), None);
    assert!(tracker.push(&tone(80, 0.1)));
    assert_eq!(tracker.speech_end(), Some(ms_to_samples(320)));
    tracker.push(&silence(150));
    let end = tracker.speech_end();
    assert!(!tracker.push(&silence(300)));
    assert_eq!(tracker.speech_end(), end);
    assert!(tracker.push(&tone(100, 0.002)), "a soft word counts");
    assert!(tracker.speech_end() > end);
}

#[test]
fn tail_cut_is_none_until_the_unsent_audio_holds_speech() {
    let policy = tail_policy();
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    chunker.push(&silence(500));
    assert_eq!(chunker.tail_cut(None, &policy), None);

    // Speech that was already taken does not count for the audio that follows it.
    chunker.push(&tone(1_000, 0.1));
    let speech_end = Some(ms_to_samples(1_500));
    assert!(chunker.tail_cut(speech_end, &policy).is_some());
    chunker.take_remaining();
    chunker.push(&silence(500));
    assert_eq!(chunker.tail_cut(speech_end, &policy), None);
}

#[test]
fn tail_cut_keeps_all_audio_while_trailing_silence_is_shorter_than_the_pad() {
    let policy = tail_policy();
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    chunker.push(&tone(1_000, 0.1));
    chunker.push(&silence(100));
    assert_eq!(
        chunker.tail_cut(Some(ms_to_samples(1_000)), &policy),
        Some(TailCut {
            start_sample: 0,
            end_sample: ms_to_samples(1_100),
            silence_fill: ms_to_samples(200),
            settled: false,
        })
    );
}

#[test]
fn tail_cut_stops_moving_once_trailing_silence_covers_the_pad() {
    let policy = tail_policy();
    let speech_end = Some(ms_to_samples(1_000));
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    chunker.push(&tone(1_000, 0.1));
    chunker.push(&silence(160));
    let settled = TailCut {
        start_sample: 0,
        end_sample: ms_to_samples(1_160),
        silence_fill: ms_to_samples(140),
        settled: true,
    };
    assert_eq!(chunker.tail_cut(speech_end, &policy), Some(settled));
    chunker.push(&silence(900));
    assert_eq!(chunker.tail_cut(speech_end, &policy), Some(settled));
    assert_eq!(
        chunker.pending_until(settled.end_sample).len(),
        ms_to_samples(1_160)
    );
}

#[test]
fn tail_cut_changes_when_speech_resumes_or_earlier_audio_is_taken() {
    let policy = tail_policy();
    let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
    chunker.push(&tone(1_000, 0.1));
    chunker.push(&silence(400));
    let before = chunker
        .tail_cut(Some(ms_to_samples(1_000)), &policy)
        .unwrap();

    chunker.push(&tone(500, 0.1));
    let resumed = chunker
        .tail_cut(Some(ms_to_samples(1_900)), &policy)
        .unwrap();
    assert_ne!(before, resumed);
    assert!(!resumed.settled);

    // A long recording hands finished clauses over early, which moves the start.
    let mut long = PauseChunker::new(PauseChunkConfig::for_linear_model());
    long.push(&tone(9_000, 0.1));
    let whole = long.tail_cut(Some(ms_to_samples(9_000)), &policy).unwrap();
    long.push(&tone(1_500, 0.1));
    long.push(&silence(500));
    long.push(&tone(1_000, 0.1));
    let after = long.tail_cut(Some(ms_to_samples(12_000)), &policy).unwrap();
    assert_eq!(whole.start_sample, 0);
    assert!(after.start_sample > 0);
}

#[test]
fn tail_cut_fills_with_silence_whatever_was_recorded_after_the_last_speech() {
    let policy = tail_policy();
    let speech_end = Some(ms_to_samples(1_000));
    let heard_after_speech = |recorded_ms: u32| {
        let mut chunker = PauseChunker::new(PauseChunkConfig::for_linear_model());
        chunker.push(&tone(1_000, 0.1));
        chunker.push(&silence(recorded_ms));
        let cut = chunker.tail_cut(speech_end, &policy).unwrap();
        cut.end_sample - ms_to_samples(1_000) + cut.silence_fill
    };
    for recorded_ms in [0, 40, 160, 900] {
        assert_eq!(
            heard_after_speech(recorded_ms),
            ms_to_samples(300),
            "{recorded_ms} ms recorded after speech"
        );
    }
}

fn timed_words(spec: &[(&str, u32, u32)]) -> Vec<TimedWord> {
    spec.iter()
        .map(|&(text, start_ms, end_ms)| TimedWord {
            text: text.to_owned(),
            start_ms,
            end_ms,
        })
        .collect()
}

#[test]
fn confirmed_sentence_commit_rejects_trailing_period_short_tail_lowercase_abbreviations_and_loud_cuts()
 {
    let cfg = SentenceCommitConfig::default();

    // 1. Period at end of buffer (no continuation heard) must never commit.
    let mut pcm = tone(5_000, 0.1);
    pcm.extend(silence(300));
    let words = timed_words(&[
        ("Most", 0, 1_000),
        ("tools", 1_100, 2_200),
        ("wait", 2_300, 3_500),
        ("here.", 3_600, 5_000),
    ]);
    assert!(
        find_confirmed_sentence_commit("Most tools wait here.", &words, &pcm, 0, &cfg).is_none(),
        "trailing period without continuation must not commit"
    );

    // 2. Too few trailing words or too short trailing audio must not commit.
    let mut short_tail_pcm = tone(5_000, 0.1);
    short_tail_pcm.extend(silence(300));
    short_tail_pcm.extend(tone(800, 0.1));
    let short_tail_words = timed_words(&[
        ("First", 0, 1_500),
        ("sentence", 1_600, 3_200),
        ("ends.", 3_300, 5_000),
        ("Next", 5_300, 5_700),
        ("one", 5_750, 6_100),
    ]);
    assert!(
        find_confirmed_sentence_commit(
            "First sentence ends. Next one",
            &short_tail_words,
            &short_tail_pcm,
            0,
            &cfg
        )
        .is_none(),
        "short continuation must not commit"
    );

    // 3. Lowercase word after period (broken clause) must not commit.
    let mut lower_pcm = tone(5_000, 0.1);
    lower_pcm.extend(silence(300));
    lower_pcm.extend(tone(3_000, 0.1));
    let lower_words = timed_words(&[
        ("First", 0, 1_500),
        ("sentence", 1_600, 3_200),
        ("ends.", 3_300, 5_000),
        ("drop", 5_300, 6_000),
        ("proper", 6_100, 6_800),
        ("nouns", 6_900, 7_500),
        ("now", 7_600, 8_300),
    ]);
    assert!(
        find_confirmed_sentence_commit(
            "First sentence ends. drop proper nouns now",
            &lower_words,
            &lower_pcm,
            0,
            &cfg
        )
        .is_none(),
        "lowercase continuation must not commit"
    );

    // 4. Common abbreviations and ellipsis before capitalized words must not commit.
    for (abbrev, text) in [
        ("Dr.", "We met Dr. Smith at the office yesterday"),
        ("Mr.", "We met Mr. Smith at the office yesterday"),
        ("St.", "We met St. Smith at the office yesterday"),
        ("U.S.", "We met U.S. Smith at the office yesterday"),
        ("J.", "We met J. Smith at the office yesterday"),
        ("well...", "We met well... Smith at the office yesterday"),
    ] {
        let abbrev_words = timed_words(&[
            ("We", 0, 1_500),
            ("met", 1_600, 3_200),
            (abbrev, 3_300, 5_000),
            ("Smith", 5_300, 6_000),
            ("at", 6_100, 6_500),
            ("the", 6_600, 7_000),
            ("office", 7_100, 7_600),
            ("yesterday", 7_700, 8_300),
        ]);
        assert!(
            find_confirmed_sentence_commit(text, &abbrev_words, &lower_pcm, 0, &cfg).is_none(),
            "abbreviation/ellipsis '{abbrev}' must not split sentence"
        );
    }

    // 5. Loud continuous audio across the supposed word gap (misaligned timestamps) must not cut.
    let loud_pcm = tone(8_500, 0.15);
    let loud_words = timed_words(&[
        ("First", 0, 1_500),
        ("sentence", 1_600, 3_200),
        ("ends.", 3_300, 5_000),
        ("Second", 5_300, 6_000),
        ("sentence", 6_100, 6_800),
        ("starts", 6_900, 7_500),
        ("cleanly.", 7_600, 8_300),
    ]);
    assert!(
        find_confirmed_sentence_commit(
            "First sentence ends. Second sentence starts cleanly.",
            &loud_words,
            &loud_pcm,
            0,
            &cfg
        )
        .is_none(),
        "must not cut when audio at boundary is active speech"
    );
}

#[test]
fn confirmed_sentence_commit_picks_latest_safe_boundary_and_preserves_exact_text() {
    let cfg = SentenceCommitConfig::default();
    let mut pcm = Vec::new();
    pcm.extend(silence(400)); // trimmed leading silence (lead_samples = 400 ms)
    pcm.extend(tone(4_500, 0.1)); // S1: 0..4500 ms relative to trimmed start
    pcm.extend(silence(300)); // gap 1: 4500..4800 ms
    pcm.extend(tone(4_200, 0.1)); // S2: 4800..9000 ms
    pcm.extend(silence(300)); // gap 2: 9000..9300 ms
    pcm.extend(tone(3_200, 0.1)); // S3: 9300..12500 ms

    let text = "Concord returned to the tents. The English greeted the princess. The French invited everyone to supper.";
    let words = timed_words(&[
        ("Concord", 0, 900),
        ("returned", 950, 1_800),
        ("to", 1_850, 2_200),
        ("the", 2_250, 2_800),
        ("tents.", 2_850, 4_500),
        ("The", 4_800, 5_300),
        ("English", 5_350, 6_200),
        ("greeted", 6_250, 7_200),
        ("the", 7_250, 7_800),
        ("princess.", 7_850, 9_000),
        ("The", 9_300, 9_800),
        ("French", 9_850, 10_400),
        ("invited", 10_450, 11_100),
        ("everyone", 11_150, 11_700),
        ("to", 11_750, 12_000),
        ("supper.", 12_050, 12_500),
    ]);

    let commit = find_confirmed_sentence_commit(text, &words, &pcm, ms_to_samples(400), &cfg)
        .expect("must commit S1 + S2 and keep S3");
    assert_eq!(
        commit.committed_text,
        "Concord returned to the tents. The English greeted the princess."
    );
    assert_eq!(
        commit.remainder_text,
        "The French invited everyone to supper."
    );
    assert_eq!(commit.committed_word_count, 10);
    // Split must land inside gap 2: absolute 400ms + 9000..9300ms = 9400..9700ms.
    assert!(
        commit.split_sample >= ms_to_samples(9_400) && commit.split_sample <= ms_to_samples(9_700),
        "expected split inside gap 2 (9400..9700ms), got {}ms",
        commit.split_sample * 1000 / SAMPLE_RATE as usize
    );

    // Chunker prefix discard keeps base_sample and remaining audio aligned.
    let mut chunker = PauseChunker::new(PauseChunkConfig::disabled());
    chunker.push(&pcm);
    let dropped = chunker.discard_prefix(commit.split_sample);
    assert_eq!(dropped, commit.split_sample);
    assert_eq!(chunker.base_sample(), commit.split_sample);
    assert_eq!(chunker.pending_len(), pcm.len() - commit.split_sample);
}
