//! Takes from a model's edit the cuts that are safe, one at a time. The model says which words
//! could go; a word goes only when it is filler where it stands, or when the speaker says it
//! again right after. Every other word of the source stays, in its place: a word the model
//! added, changed or moved is not used.

use super::own_words::line_up;
use super::prompt::{
    check_prompt_edit, corrects_itself, lower_words, opens_a_question, without_opener, word_spans,
    word_stem,
};
use super::tidy::{capitalized, has_a_subject, join, only_leads_in, split_sentences};
use super::{
    AcceptanceDecision, Formatting, NEGATION_WORDS, RejectReason, check_model_output,
    expanded_words, has_preamble_or_meta, small_number_word,
};
use crate::common_words::is_common_english_word;
use crate::false_starts::{accept_clean_false_start_output, has_false_start_candidate};
use crate::fillers::{
    clash, collide, drops_a_named_word, is_function_stutter_word, is_mention_word, is_plain_action,
    is_plain_verb, joins_with_a_comma, names_what_it_takes, opens_with_a_verb, waits_for_a_clause,
};
use inflect_core::ModeKind;

/// What of a model's edit goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelRewrite {
    /// All of it.
    Whole(String),
    /// The rules text without some of the words it leaves out; `reason` is why not all of it.
    Part { text: String, reason: RejectReason },
    /// None of it: the rules text goes out.
    Refused(RejectReason),
}

/// Decides what of `candidate`, a model's edit of `raw`, replaces `rules`, the rules text of the
/// same dictation: all of it, or the words it may leave out.
pub fn rewrite_from_model(
    raw: &str,
    candidate: &str,
    rules: &str,
    mode: &ModeKind,
    formatting: Formatting,
) -> ModelRewrite {
    let reason = match check_model_output(raw, candidate, mode, formatting) {
        AcceptanceDecision::Accept(text) => return ModelRewrite::Whole(text),
        AcceptanceDecision::Reject(reason) => reason,
    };
    // The instructions of a mode the user wrote may ask for anything.
    let cuts = matches!(
        mode,
        ModeKind::Clean | ModeKind::Professional | ModeKind::Prompt
    ) && !matches!(
        reason,
        RejectReason::PreambleOrMeta | RejectReason::AddedMarkup
    );
    match cuts.then(|| safe_cuts(rules, candidate, mode)).flatten() {
        Some(text) => ModelRewrite::Part { text, reason },
        None => ModelRewrite::Refused(reason),
    }
}

/// What Clean and Prompt take of the built-in model's edit of their own text: only words it
/// leaves out.
pub fn cuts_from_model(rules: &str, candidate: &str, mode: &ModeKind) -> ModelRewrite {
    if has_preamble_or_meta(rules, candidate) {
        return ModelRewrite::Refused(RejectReason::PreambleOrMeta);
    }
    let wrote = lower_words(candidate);
    let holds = |all: &[String], some: &[String]| {
        line_up(some, all).is_some_and(|partners| partners.iter().all(Option::is_some))
    };
    // Nothing the model left out is still there, and it wrote no word of its own.
    let whole =
        |text: &str| holds(&wrote, &lower_words(text)) && holds(&lower_words(rules), &wrote);
    let text = match safe_cuts(rules, candidate, mode) {
        Some(text) if whole(&text) => text,
        Some(text) => {
            return ModelRewrite::Part {
                text,
                reason: RejectReason::DroppedContent,
            };
        }
        None if whole(rules) => rules.to_owned(),
        None => return ModelRewrite::Refused(RejectReason::DroppedContent),
    };
    // Speech the recognizer wrote without a mark takes the model's marks and capitals.
    let unmarked = matches!(mode, ModeKind::Prompt) && !rules.contains(['.', ',', '?', '!']);
    if unmarked
        && lower_words(&text) == wrote
        && let AcceptanceDecision::Accept(marked) =
            check_prompt_edit(rules, candidate.trim(), Formatting::Smart)
    {
        return ModelRewrite::Whole(marked);
    }
    ModelRewrite::Whole(text)
}

/// How far after an abandoned start its words must come back, past its own length.
const COMES_BACK_WITHIN: usize = 6;

/// `source` without the words `candidate` leaves out and that may go, or `None` when none may.
fn safe_cuts(source: &str, candidate: &str, mode: &ModeKind) -> Option<String> {
    let sentences = split_sentences(source);
    let words: Vec<Vec<String>> = sentences.iter().map(|s| lower_words(s.text)).collect();
    let gone = left_out(&words.concat(), &lower_words(candidate))?;

    let mut from = 0;
    let mut in_quote = false;
    let cuts: Vec<Option<String>> = sentences
        .iter()
        .enumerate()
        .map(|(at, sentence)| {
            let gone = &gone[from..from + words[at].len()];
            from += words[at].len();
            let quotes = sentence.text.matches(QUOTES).count();
            let quoted = in_quote || quotes > 0;
            in_quote ^= quotes % 2 == 1;
            if quoted || (!gone.contains(&true) && !matches!(mode, ModeKind::Prompt)) {
                return None;
            }
            let next = words.get(at + 1).map_or(&[][..], Vec::as_slice);
            let line_ends = sentence.gap.contains('\n');
            if gone.iter().all(|&gone| gone) && !line_ends && starts_over(&words[at], next) {
                return Some(String::new());
            }
            // A sentence the model left out or wrote anew says nothing about its words.
            let left = gone.iter().filter(|&&gone| !gone).count();
            if left * 4 < gone.len() && gone.len() > 3 {
                return None;
            }
            cut_sentence(sentence.text, &words[at], gone, mode)
                .filter(|cut| !cut.is_empty() || (sentences.len() > 1 && !line_ends))
                .filter(|cut| !drops_a_named_word(sentence.text, cut))
        })
        .collect();
    if cuts.iter().all(Option::is_none) {
        return None;
    }
    let out = join(&sentences, &cuts);
    (out != source && !drops_a_named_word(source, &out)).then_some(out)
}

/// Whether the rules left something in `text` a model may be asked to cut: a filler word where
/// it could go, or words said twice close together. Costs no more than a look at each word.
pub fn is_messy(text: &str) -> bool {
    split_sentences(text).iter().any(|sentence| {
        let words = lower_words(sentence.text);
        let line = Line::new(sentence.text, &words);
        let filler = (0..words.len()).any(|at| filler_len(&line, at, &ModeKind::Clean).is_some());
        let again = (0..words.len().saturating_sub(1)).any(|at| {
            (at + 1..words.len().min(at + 8)).any(|then| {
                words[at] == words[then]
                    && (then <= at + 2 || words.get(at + 1) == words.get(then + 1))
            })
        });
        filler || again
    }) || has_false_start_candidate(text)
}

/// Whether an edit of `text` by the built-in model can make [`cuts_from_model`] return anything
/// but what a word for word copy gives. If it cannot, there is nothing to ask the model about.
pub fn model_may_cut(text: &str, mode: &ModeKind) -> bool {
    if matches!(mode, ModeKind::Clean) && !is_messy(text) {
        return false;
    }
    // Speech without a mark takes the model's marks.
    if matches!(mode, ModeKind::Prompt) && !text.contains(['.', ',', '?', '!']) {
        return true;
    }
    if matches!(mode, ModeKind::Clean) && has_false_start_candidate(text) {
        return true;
    }
    let sentences = split_sentences(text);
    let words: Vec<Vec<String>> = sentences.iter().map(|s| lower_words(s.text)).collect();
    words.windows(2).any(|two| starts_over(&two[0], &two[1]))
        || sentences
            .iter()
            .zip(&words)
            .any(|(sentence, words)| sentence_may_lose_words(sentence.text, words, mode))
}

const QUOTES: [char; 4] = ['"', '`', '“', '”'];

fn sentence_may_lose_words(text: &str, words: &[String], mode: &ModeKind) -> bool {
    let line = Line::new(text, words);
    // Neither a quote nor a sentence that takes something back is cut.
    if line.spans.len() != words.len() || text.contains(QUOTES) || corrects_itself(text) {
        return false;
    }
    if (0..words.len()).any(|at| filler_len(&line, at, mode).is_some()) {
        return true;
    }
    let started_again =
        (0..words.len()).any(|from| (from + 1..words.len()).any(|to| abandoned(&line, from, to)));
    if started_again {
        return true;
    }
    if !matches!(mode, ModeKind::Prompt) {
        return false;
    }
    let ask = without_opener(text);
    ask.len() < text.len() && sentence_may_lose_words(&ask, &lower_words(&ask), mode)
}

/// One sentence, its words, and the marks between them.
struct Line<'a> {
    text: &'a str,
    words: &'a [String],
    spans: Vec<(usize, usize)>,
}

impl<'a> Line<'a> {
    fn new(text: &'a str, words: &'a [String]) -> Self {
        Self {
            text,
            words,
            spans: word_spans(text),
        }
    }

    fn word(&self, at: usize) -> &str {
        self.words.get(at).map_or("", String::as_str)
    }

    /// What stands between the word before `at` and the one at `at`.
    fn gap(&self, at: usize) -> &str {
        let from = at.checked_sub(1).map_or(0, |before| self.spans[before].1);
        let to = self.spans.get(at).map_or(self.text.len(), |span| span.0);
        &self.text[from..to]
    }

    /// A pause, a mark or an end of the sentence stands before the word at `at`.
    fn pause(&self, at: usize) -> bool {
        at == 0 || at >= self.words.len() || !self.gap(at).trim().is_empty()
    }
}

fn cut_sentence(text: &str, words: &[String], gone: &[bool], mode: &ModeKind) -> Option<String> {
    let line = Line::new(text, words);
    if line.spans.len() != words.len() {
        return None;
    }
    // What the rules were not sure about: the model leaves out one stretch up to the words that
    // announce a correction.
    if has_false_start_candidate(text) {
        // With the marks inside "well-known" and "3:30", which are one word there.
        let mut kept = String::with_capacity(text.len());
        for at in (0..words.len()).filter(|&at| !gone[at]) {
            let follows = at > 0 && !gone[at - 1];
            kept.push_str(if follows { line.gap(at) } else { " " });
            kept.push_str(&text[line.spans[at].0..line.spans[at].1]);
        }
        if let Some(cut) = accept_clean_false_start_output(text, &kept) {
            return Some(cut);
        }
    }
    // "Actually" and "I mean" may take back what stands before them.
    if corrects_itself(text) {
        return None;
    }
    if matches!(mode, ModeKind::Prompt) {
        // "Can you add a retry?" is "Add a retry.", as in a rewrite used whole.
        let ask = without_opener(text);
        let opened = lower_words(&ask);
        let frame = words.len() - opened.len();
        let kept = gone.iter().skip(frame).filter(|&&gone| !gone).count();
        let passes = || {
            matches!(
                check_prompt_edit(text, &ask, Formatting::Plain),
                AcceptanceDecision::Accept(_)
            )
        };
        // The model took it for an order only when it kept what is asked.
        let ordered = text.ends_with('?') && !ask.ends_with('?');
        // The rules cut a "so" that only begins. One they left says what follows from what.
        let concludes = frame == 1 && words[0] == "so" && !text.ends_with('?');
        if frame > 0 && !concludes && (!ordered || kept * 4 >= opened.len() * 3) && passes() {
            let rest = cut_sentence(&ask, &opened, &gone[frame..], mode);
            return Some(rest.unwrap_or(ask));
        }
    }
    let mut cut = vec![false; words.len()];
    let mut at = 0;
    while at < words.len() {
        if !gone[at] {
            at += 1;
            continue;
        }
        let end = (at..words.len()).find(|&k| !gone[k]).unwrap_or(words.len());
        cut_run(&line, at, end, mode, &mut cut);
        at = end;
    }
    let left = render(&line, &cut)?;
    // "And yeah, you know what I mean?" leaves "And yeah."
    let nothing_left = matches!(mode, ModeKind::Prompt) && only_leads_in(&left);
    Some(if nothing_left { String::new() } else { left })
}

/// Whether all words of the sentence `text` between the bytes `from` and `to` may go: filler, or
/// a start that was dropped and made again.
pub(super) fn may_all_go(text: &str, from: usize, to: usize) -> bool {
    let words = lower_words(text);
    let line = Line::new(text, &words);
    let first = line.spans.iter().take_while(|span| span.0 < from).count();
    let end = line.spans.iter().take_while(|span| span.1 <= to).count();
    if line.spans.len() != words.len() || first >= end {
        return false;
    }
    let mut cut = vec![false; words.len()];
    cut_run(&line, first, end, &ModeKind::Clean, &mut cut);
    cut.iter().filter(|&&cut| cut).count() == end - first
}

/// Nobody drops a longer start than this and makes it again word for word. Without a limit, a
/// service that leaves out most of ten minutes of speech would hold the text back for seconds.
const LONGEST_START: usize = 30;

/// Marks what may go of the words the model left out from `from` to `to`.
fn cut_run(line: &Line<'_>, from: usize, to: usize, mode: &ModeKind, cut: &mut [bool]) {
    cut_starts(line, (from, to), LONGEST_START, mode, cut);
}

/// `cut_run` where no start of more than `longest` words can go.
fn cut_starts(
    line: &Line<'_>,
    (from, to): (usize, usize),
    longest: usize,
    mode: &ModeKind,
    cut: &mut [bool],
) {
    // The longest abandoned start first. Its last words may stand before or after the run: in
    // "the red the blue" either "the" can be the one that goes.
    for len in (1..=(to - from).min(longest)).rev() {
        for start in from..=to - len {
            let mut place = (start, start + len);
            while place.0 > 0 && line.word(place.0 - 1) == line.word(place.1 - 1) {
                place = (place.0 - 1, place.1 - 1);
            }
            let found = (place.0..=start).find(|&at| abandoned(line, at, at + len));
            if let Some(at) = found {
                cut[at..at + len].fill(true);
                // Longer ones were looked for on both sides, and before it one as long.
                if from < start {
                    cut_starts(line, (from, start), len - 1, mode, cut);
                }
                if start + len < to {
                    cut_starts(line, (start + len, to), len, mode, cut);
                }
                return;
            }
        }
    }
    let mut at = from;
    while at < to {
        match filler_len(line, at, mode).filter(|len| at + len <= to) {
            // "It seems to, like, with the lid."
            Some(len) if at > 0 && runs_together(line, at, at + len) => at += len,
            Some(len) => {
                cut[at..at + len].fill(true);
                at += len;
            }
            None => at += 1,
        }
    }
}

/// Without the words from `from` to `to` the ones around them would not read on, and no comma
/// stood there to keep.
fn runs_together(line: &Line<'_>, from: usize, to: usize) -> bool {
    let (word, next) = (line.word(from - 1), line.word(to));
    let after = if line.pause(to + 1) {
        ""
    } else {
        line.word(to + 1)
    };
    collide(word, next) || (!line.pause(from) && !line.pause(to) && clash(word, next, after))
}

/// The words from `from` to `to` are a start the speaker dropped and made again: what follows
/// opens with the same word and holds every word of them that says something.
fn abandoned(line: &Line<'_>, from: usize, to: usize) -> bool {
    // "End-to-end".
    if (from.max(1)..=to.min(line.words.len() - 1)).any(|at| line.gap(at) == "-") {
        return false;
    }
    let (dropped, after) = (&line.words[from..to], &line.words[to..]);
    let empty = |word: &String| LEADS_IN.contains(&word.as_str());
    let first = |words: &[String]| {
        let opens = words.iter().find(|word| !empty(word))?;
        expanded_words(opens).into_iter().next()
    };
    let Some(anchor) = first(dropped) else {
        return false;
    };
    if first(after).as_ref() != Some(&anchor) {
        return false;
    }
    // "As well as" and "if and only if" say a word twice.
    if anchor == "as" || dropped.windows(2).any(|two| two == ["and", "only"]) {
        return false;
    }
    // "She called it again and it rang" goes on, "and it, and it rang" starts over.
    let joins =
        |word: &String| ["and", "but", "so", "or", "then", "because"].contains(&word.as_str());
    if (joins(&after[0]) && after[0] != dropped[0]) || dropped.last().is_some_and(joins) {
        return false;
    }
    // "You and you and you, come here."
    if joins(&dropped[0]) && from > 0 && dropped.last() == Some(&line.words[from - 1]) {
        return false;
    }
    // "It's late, so we, we stop": the word that says why goes with the first try.
    if matches!(dropped[0].as_str(), "so" | "because") && after[0] != dropped[0] {
        return false;
    }
    if let [word] = dropped {
        // "I'm, I think". The rules cut a word said twice; one they left is meant.
        return word
            .strip_prefix(after[0].as_str())
            .is_some_and(|rest| rest.starts_with('\''))
            && !expanded_words(word).iter().any(|w| w == "not");
    }
    // "Love love love this" and "waited and waited" are meant. "He kicked the ball, the ball hit
    // the window" is two clauses, and "if I, if I open it" is one.
    // "If you like, you can".
    let is_the_verb_like = |at: usize| {
        line.word(at) == "like"
            && at > from
            && matches!(line.word(at - 1), "i" | "we" | "you" | "they")
    };
    let ends_there = (from + 1..=to).any(|at| {
        let before = line.word(at - 1);
        !line.gap(at).trim().is_empty()
            && (is_the_verb_like(at - 1)
                || (!LEFT_OPEN.contains(&before) && !empty(&line.words[at - 1])))
    });
    if ends_there || dropped[1..].contains(&dropped[0]) {
        return false;
    }
    if after.starts_with(dropped) {
        return true;
    }
    // "What they want is they want a list."
    let asks_or_names = |word: &String| ["what", "how", "where", "why"].contains(&word.as_str());
    if line.words[from.saturating_sub(2)..from]
        .iter()
        .any(asks_or_names)
    {
        return false;
    }
    // "We should, we could": the helper verb is what changed.
    let helper = |words: &[String]| {
        let words = expanded_words(&words.join(" "));
        words.into_iter().find(|w| HELPERS.contains(&w.as_str()))
    };
    if helper(dropped).is_some_and(|verb| helper(after) != Some(verb)) {
        return false;
    }
    // Without a pause a word that does not come back may be meant: "disable the disable button".
    // "Until the until it's dry" can only be a start said twice.
    let paused = !line.gap(to).trim().is_empty() || is_function_stutter_word(&anchor);
    let within = if paused { COMES_BACK_WITHIN } else { 1 };
    let window = after.len().min(dropped.len() + within);
    let again = expanded_words(&after[..window].join(" "));
    dropped.iter().all(|word| {
        // "The mig the migrations".
        let half_said = !is_common_english_word(word)
            && word.chars().all(char::is_alphabetic)
            && again
                .iter()
                .any(|said| said != word && said.starts_with(word.as_str()));
        half_said
            || expanded_words(word).iter().all(|part| {
                let must_match = NEGATION_WORDS.contains(&part.as_str())
                    || CHANGES_THE_REST.contains(&part.as_str())
                    || is_number(part);
                again
                    .iter()
                    .any(|said| said == part || (!must_match && word_stem(said) == word_stem(part)))
                    || (paused && !must_match && WEAK.contains(&part.as_str()))
            })
    })
}

fn stems(text: &str) -> Vec<String> {
    lower_words(text)
        .iter()
        .map(|word| word_stem(word).to_owned())
        .collect()
}

/// `wrote`, an edit of `said`, holds no word of one of its sentences ("Yes, you can.").
pub(super) fn leaves_out_a_sentence(said: &str, wrote: &str) -> bool {
    let sentences: Vec<Vec<String>> = split_sentences(said)
        .iter()
        .map(|sentence| stems(sentence.text))
        .collect();
    let Some(gone) = left_out(&sentences.concat(), &stems(wrote)) else {
        return true;
    };
    let mut from = 0;
    sentences.iter().enumerate().any(|(at, words)| {
        let gone = &gone[from..from + words.len()];
        from += words.len();
        let next = sentences.get(at + 1).map_or(&[][..], Vec::as_slice);
        words.len() > 1 && gone.iter().all(|&gone| gone) && !starts_over(words, next)
    })
}

/// Every word of a sentence opens the next one, which goes on: "I don't know. I don't know why
/// it stops."
fn starts_over(sentence: &[String], next: &[String]) -> bool {
    sentence.len() > 1 && next.len() > sentence.len() && next.starts_with(sentence)
}

fn is_number(word: &str) -> bool {
    word.chars().any(|c| c.is_ascii_digit())
        || (0..=20)
            .chain((30..=100).step_by(10))
            .chain([1000])
            .any(|n| small_number_word(n) == Some(word))
}

/// How many words the filler at `at` takes, when it says nothing there. The model already
/// chose to leave it out; this only looks for a reason to keep it.
fn filler_len(line: &Line<'_>, at: usize, mode: &ModeKind) -> Option<usize> {
    let word = |k: usize| line.word(at + k);
    let prev = at.checked_sub(1).map_or("", |before| line.word(before));
    if is_mention_word(prev) {
        return None;
    }
    let joined = JOINS.contains(&prev);
    match (word(0), word(1)) {
        // What "but" leads to is not said.
        ("you" | "right", _) if matches!(prev, "and" | "but" | "so") && line.pause(at) => None,
        ("like", _) => (!like_means_something(line, at)).then_some(1),
        // "Obviously, bring another chair" is no order without its "obviously".
        ("basically" | "honestly" | "literally" | "obviously", _)
            if at == 0 && !has_a_subject(&line.words[1..]) =>
        {
            None
        }
        ("basically" | "honestly", _) => {
            // "He answered honestly, and she cried."
            let says_how = BE.contains(&prev)
                || word(1) == "the" && word(2) == "same"
                || (at > 0 && !line.pause(at) && line.pause(at + 1));
            (!says_how).then_some(1)
        }
        ("you", "know") => {
            let tag = [word(2), word(3), word(4)] == ["what", "i", "mean"];
            let len = if tag { 5 } else { 2 };
            is_set_off(line, at, len).then_some(len)
        }
        ("kind" | "sort", "of") => {
            let names = KIND_OF_WHAT.contains(&prev) || line.pause(at + 2);
            let object = matches!(
                word(2),
                "a" | "an" | "the" | "this" | "that" | "these" | "those" | "it" | "my" | "our"
            );
            // "He's kind of slow" is a hedge the speaker means.
            (!names && !object && is_plain_action(word(2)) && at > 0).then_some(2)
        }
        ("yeah" | "okay" | "ok", _) => {
            let said = matches!(prev, "like" | "oh") || BE.contains(&prev);
            let aside =
                (joined && !said) || (at > 0 && !said && line.pause(at) && line.pause(at + 1));
            (aside && prev != word(0) && word(1) != word(0)).then_some(1)
        }
        ("oh", "yeah") if at == 0 && line.pause(2) => Some(2),
        ("right", "") if at > 0 && line.pause(at) => {
            // "If it opens, right?" asks nothing. "It is on main, right?" does.
            let opens = line
                .words
                .iter()
                .find(|word| !JOINS.contains(&word.as_str()));
            let half = opens.is_some_and(|word| matches!(word.as_str(), "if" | "when" | "because"));
            (half || matches!(prev, "whatever" | "stuff" | "everything" | "know")).then_some(1)
        }
        ("literally" | "obviously", _) if matches!(mode, ModeKind::Prompt) => {
            (at > 0 || line.pause(at + 1)).then_some(1)
        }
        _ => None,
    }
}

/// "It opens, you know, when it wants to" and "you know, it's late": what is only talk has a pause
/// on both sides. In "just so you know, it's late", "for all you know, it's gone" and "if you've
/// been there, you know" the sentence needs it.
fn is_set_off(line: &Line<'_>, at: usize, len: usize) -> bool {
    let prev = at.checked_sub(1).map_or("", |before| line.word(before));
    let ends = at + len >= line.words.len();
    let joins = |word: &str| matches!(word, "and" | "but" | "so" | "or");
    // "It works, and you know, it's fast".
    let joined = !ends && matches!(prev, "and" | "but" | "because" | "well" | "yeah");
    let clause = (0..at).rev().find(|&k| line.pause(k)).unwrap_or(0);
    let opener = (clause..at)
        .map(|k| line.word(k))
        .find(|word| !joins(word) && *word != "even");
    let goes_on = !ends && !joins(line.word(at + len));
    // "You know what I mean, but he doesn't."
    let needed = !goes_on
        && if at == 0 {
            !ends
        } else {
            line.pause(at) && opener.is_some_and(waits_for_a_clause)
        };
    line.pause(at + len)
        && (line.pause(at) || joined)
        && !needed
        && !matches!(prev, "know" | "knows")
}

/// The phrases somebody talks with, each with a meaning of its own where it is not set off.
const TALK: &[[&str; 2]] = &[
    ["you", "know"],
    ["i", "mean"],
    ["i", "guess"],
    ["i", "suppose"],
    ["i", "think"],
];

/// `wrote`, an edit of `said`, leaves out a "you know" or an "I guess" that the sentence needs.
pub(super) fn loses_more_than_talk(said: &str, wrote: &str) -> bool {
    let wrote = lower_words(wrote);
    let count = |words: &[String], phrase: &[&str; 2]| {
        words.windows(2).filter(|two| *two == phrase).count()
    };
    let meant: Vec<[&str; 2]> = split_sentences(said)
        .iter()
        .flat_map(|sentence| {
            let words = lower_words(sentence.text);
            let line = Line::new(sentence.text, &words);
            let whole = line.spans.len() == words.len();
            (0..words.len().saturating_sub(1))
                .filter(|&at| !whole || !is_set_off(&line, at, 2))
                .filter_map(|at| {
                    let phrase = TALK
                        .iter()
                        .find(|phrase| words[at] == phrase[0] && words[at + 1] == phrase[1])?;
                    // What stands beside a word like it was said twice.
                    let again = words[at + 2..].starts_with(&words[at..at + 2]);
                    (!again).then_some(*phrase)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    TALK.iter()
        .any(|phrase| meant.iter().filter(|other| *other == phrase).count() > count(&wrote, phrase))
}

/// "Like" is a verb, compares, or gives an example.
fn like_means_something(line: &Line<'_>, at: usize) -> bool {
    let prev = at.checked_sub(1).map_or("", |before| line.word(before));
    let (next, then) = (line.word(at + 1), line.word(at + 2));
    if line.pause(at + 1) && next.is_empty() {
        // "The button we like."
        return !matches!(
            prev,
            "good" | "bad" | "a" | "the" | "or" | "and" | "but" | "so"
        );
    }
    // "If you like, you can".
    if line.pause(at + 1) && !line.pause(at) && matches!(prev, "i" | "we" | "you" | "they") {
        return true;
    }
    // "To me it's like, okay, rent could go up": what was thought follows.
    let who = WHO_IS.contains(&prev)
        || (at > 1 && BE.contains(&prev) && WHO.contains(&line.word(at - 2)));
    let thought = [WHO, WHO_IS, THOUGHTS]
        .iter()
        .any(|words| words.contains(&next));
    let reports = line.pause(at + 1)
        && if line.pause(at) {
            who && thought
        } else {
            BE.contains(&prev)
        };
    if reports {
        return true;
    }
    if line.pause(at + 1) && line.pause(at) {
        return false;
    }
    let degree = matches!(
        next,
        "really"
            | "super"
            | "way"
            | "so"
            | "too"
            | "very"
            | "completely"
            | "literally"
            | "actually"
            | "totally"
            | "just"
            | "not"
            | "right"
    );
    let as_said = matches!(next, "i" | "you" | "we" | "he" | "she" | "they")
        && matches!(
            then,
            "said" | "say" | "mentioned" | "told" | "did" | "do" | "asked" | "wanted" | "had"
        );
    let points = matches!(
        next,
        "that"
            | "this"
            | "these"
            | "those"
            | "it"
            | "him"
            | "her"
            | "them"
            | "me"
            | "us"
            | "last"
            | "before"
            | "always"
            | "usual"
            | "normal"
            | "crazy"
            | "hell"
    ) && (line.pause(at + 2) || matches!(next, "last" | "before" | "always"));
    let asks_how_it_is =
        line.word(0) == "what" && matches!(next, "" | "on" | "in" | "at" | "for" | "with");
    // "Styled like the old one", "do it like that one".
    let compares = !line.pause(at)
        && !degree
        && (prev.ends_with("ed")
            || (matches!(prev, "it" | "them" | "this" | "that" | "him" | "her" | "me")
                && OBJECTS.contains(&next)));
    // "Kind of like the old one".
    let kind_of = prev == "of" && at > 1 && matches!(line.word(at - 2), "kind" | "sort");
    if kind_of || as_said || points || asks_how_it_is || compares || is_number(next) {
        return true;
    }
    if line.pause(at) {
        // "It is slow, like the old one." compares; "Like, the old one is slow." does not.
        let opens = CLAUSE_OPENERS.contains(&next) && !COMPARED.contains(&next);
        return !(line.pause(at + 1) || degree || opens);
    }
    let acts = opens_with_a_verb(next, Some(then).filter(|word| !word.is_empty()));
    if SENSES.contains(&prev) || SOMETHING.contains(&prev) {
        return !degree || prev.starts_with("feel");
    }
    if BEFORE_A_VERB.contains(&prev) {
        // "To like click it", but "to like the page" and "an editor can like posts".
        let may = matches!(prev, "can" | "could" | "should" | "will" | "might");
        return OBJECTS.contains(&next) || (may && !acts);
    }
    if LIKERS.contains(&prev) {
        return !(acts || degree && next != "really" || line.pause(at + 1));
    }
    if BE.contains(&prev) {
        // "It is like putting a lock on an open door."
        return !(degree || next.ends_with("ly") || line.pause(at + 1));
    }
    // "My kids like the pool", "he runs like the wind", "shoes like these": without a pause it may
    // go only where the word before it cannot end anything.
    // "Check the pump and like listen for a rattle."
    let joined = JOINS.contains(&prev) && is_plain_verb(next);
    !(degree || joined || names_what_it_takes(prev) || NEEDS_A_NOUN.contains(&prev))
}

/// `line` without the words marked in `cut`. A pause before them stays, unless they stood
/// between two pauses that hold nothing now.
fn render(line: &Line<'_>, cut: &[bool]) -> Option<String> {
    if !cut.contains(&true) {
        return None;
    }
    let mut out = String::with_capacity(line.text.len());
    let mut at = 0;
    while at < cut.len() {
        if !cut[at] {
            out.push_str(line.gap(at));
            out.push_str(&line.text[line.spans[at].0..line.spans[at].1]);
            at += 1;
            continue;
        }
        let end = (at..cut.len()).find(|&k| !cut[k]).unwrap_or(cut.len());
        if end == cut.len() {
            break;
        }
        if at > 0 {
            let gap = line.gap(at).trim_start();
            let after = line.gap(end).trim_start().starts_with(',');
            let rest = &line.text[line.spans[end].0..];
            if gap.starts_with(['—', '–', ';']) {
                out.push_str(line.gap(at));
            } else {
                if joins_with_a_comma(&out, rest, gap.starts_with([',', '-']), after) {
                    out.push(',');
                }
                out.push(' ');
            }
        }
        let kept = &line.text[line.spans[end].0..line.spans[end].1];
        if at == 0 && line.text.starts_with(char::is_uppercase) {
            out.push_str(&capitalized(kept));
        } else {
            out.push_str(kept);
        }
        at = end + 1;
    }
    if out.trim().is_empty() {
        return Some(String::new());
    }
    let tail = &line.text[line.spans.last()?.1..];
    // "You know what I mean?" took its question mark with it.
    if cut.last() == Some(&true) && !opens_a_question(line.words) {
        out.push_str(&tail.replace('?', "."));
    } else {
        out.push_str(tail);
    }
    Some(out)
}

/// Which of the words `said` the edit `wrote` leaves out.
fn left_out(said: &[String], wrote: &[String]) -> Option<Vec<bool>> {
    Some(line_up(said, wrote)?.iter().map(Option::is_none).collect())
}

/// Words a dropped start may open with, and that say nothing about where it was taken up again.
const LEADS_IN: &[&str] = &[
    "and", "but", "so", "or", "then", "like", "yeah", "well", "okay",
];

/// Words of a dropped start that need not come back.
const WEAK: &[&str] = &[
    "a", "an", "the", "to", "of", "and", "so", "then", "that", "like", "yeah", "well", "okay",
    "just", "is", "gonna",
];

/// Verbs that say whether something is so, could be or must be.
const HELPERS: &[&str] = &[
    "can", "could", "should", "would", "will", "must", "might", "may", "do", "does", "did", "not",
];

/// Words of a dropped start that must come back as they were.
const CHANGES_THE_REST: &[&str] = &[
    "if", "unless", "until", "only", "except", "without", "instead", "or", "but",
];

/// Words that end no clause, so one before a pause was dropped there.
const LEFT_OPEN: &[&str] = &[
    "i", "the", "a", "an", "to", "we", "of", "my", "your", "our", "if", "is", "are", "was", "with",
    "or", "but", "should", "could", "can", "would", "will", "be", "for", "i'm", "it's", "just",
    "like", "because", "when", "gonna", "gotta", "wanna", "have", "that's", "there's",
];

/// Words that something has to follow, so a "like" between is none of the sentence: "put like a
/// small lamp there".
const NEEDS_A_NOUN: &[&str] = &[
    "a", "an", "at", "for", "in", "my", "of", "on", "our", "put", "the", "their", "with", "your",
];

/// Words that join a filler to what stands before it ("and yeah", "also yeah").
const JOINS: &[&str] = &[
    "and", "but", "so", "also", "then", "or", "because", "oh", "okay",
];

const BE: &[&str] = &[
    "is", "was", "are", "were", "be", "it's", "that's", "he's", "she's", "they're", "i'm",
    "you're", "we're", "isn't", "wasn't",
];

const WHO: &[&str] = &["i", "you", "we", "they", "he", "she", "it"];

const WHO_IS: &[&str] = &["i'm", "you're", "we're", "they're", "he's", "she's", "it's"];

/// Words that open what someone said or thought.
const THOUGHTS: &[&str] = &[
    "okay", "ok", "oh", "no", "yes", "yeah", "hey", "wait", "well",
];

/// Who or what stands right before the verb "like".
const LIKERS: &[&str] = &[
    "i", "you", "we", "they", "who", "people", "users", "really", "also", "would", "i'd", "you'd",
    "we'd", "they'd", "don't", "didn't", "doesn't", "do", "did", "does", "still", "never",
];

/// Words with a verb after them, which "like" is when an object follows it.
const BEFORE_A_VERB: &[&str] = &[
    "to", "can", "could", "should", "will", "gonna", "gotta", "i'll", "we'll", "you'll", "might",
    "let's",
];

/// Words that open the object of a verb.
const OBJECTS: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "it", "them", "him", "her", "my", "your",
    "our", "their", "his", "me", "us", "you", "to", "how", "when", "what", "some", "any", "",
];

/// Verbs that take "like" with them ("looks like").
const SENSES: &[&str] = &[
    "feel", "feels", "feeling", "felt", "look", "looks", "looked", "looking", "sound", "sounds",
    "seem", "seems", "seemed", "act", "acts", "acting", "work", "works", "behaves", "smells",
];

/// Nouns that "like" gives an example of or compares ("something like", "things like").
const SOMETHING: &[&str] = &[
    "something",
    "anything",
    "nothing",
    "everything",
    "someone",
    "stuff",
    "things",
    "thing",
    "shit",
    "one",
    "ones",
    "people",
    "apps",
    "sites",
    "tools",
];

const KIND_OF_WHAT: &[&str] = &[
    "what",
    "which",
    "this",
    "that",
    "these",
    "those",
    "some",
    "any",
    "the",
    "a",
    "same",
    "other",
    "every",
    "each",
    "all",
    "different",
    "certain",
    "one",
    "no",
    "another",
    "right",
    "of",
];

/// Words that open what "like" compares with as often as they open a clause.
const COMPARED: &[&str] = &["a", "the", "this", "that", "my", "our", "your", "when"];

/// Words that open a clause.
const CLAUSE_OPENERS: &[&str] = &[
    "a", "i", "i'm", "i'll", "i'd", "i've", "you", "you're", "we", "we're", "we'll", "they",
    "they're", "he", "she", "he's", "she's", "it", "it's", "this", "that", "that's", "there",
    "there's", "the", "if", "when", "what", "how", "why", "where", "who", "can", "could", "do",
    "does", "is", "are", "let's", "please", "my", "our", "your", "because",
];
