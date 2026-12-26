//! The Prompt style's acceptance check: a rewrite may cut fluff, never the request. It may turn
//! a polite request to act into an instruction; every other question stays a question, a hedged
//! claim stays in doubt, everyone keeps their part, and a dictation that corrects itself is not
//! rewritten at all.

use super::own_words::changes_what_was_said;
use super::tidy::cut;
use super::{
    AcceptanceDecision, RejectReason, added_content, dropped_conclusion, dropped_name,
    expanded_words, extract_numbers, has_added_markup, has_preamble_or_meta, length_drifted,
    list_item_changed, literals_changed, looks_like_answered_input, lost_layout, negations_changed,
    numbers_changed, same_word_family,
};
use crate::fillers::{drops_a_named_word, remove_fillers};
use crate::smart::{Formatting, looks_foreign};
use inflect_core::ModeKind;
use std::sync::LazyLock;

/// A Prompt edit may cut greetings, hedging and thinking aloud (`FLUFF`). The request itself, the
/// transcript without its fluff, must survive in the speaker's own words and order
/// (`own_words.rs`), with every name, number, negation, quote and code token.
pub(super) fn check_prompt_output(
    raw: &str,
    cand: &str,
    formatting: Formatting,
) -> AcceptanceDecision {
    // Which value a correction keeps is for the speaker to say: Clean keeps every word of it.
    if corrects_itself(raw) {
        return AcceptanceDecision::Reject(RejectReason::SelfCorrection);
    }
    match check_prompt_edit(raw, cand, formatting) {
        AcceptanceDecision::Accept(edit) => {
            let passes = |text: &String| {
                *text != edit
                    && text.contains(char::is_alphanumeric)
                    && matches!(
                        check_prompt_edit(raw, text, formatting),
                        AcceptanceDecision::Accept(_)
                    )
            };
            // "So" opens a German order and is no filler there.
            if formatting == Formatting::Foreign || looks_foreign(raw) {
                return AcceptanceDecision::Accept(edit);
            }
            let opened = without_openers(&edit);
            // The model copies most of what it reads, fillers included.
            let cleaned =
                remove_fillers(&opened).map_or_else(|_| opened.clone(), |text| cut(&text));
            let tidied = [cleaned, opened].into_iter().find(passes);
            AcceptanceDecision::Accept(tidied.unwrap_or(edit))
        }
        rejected => rejected,
    }
}

pub(super) fn check_prompt_edit(
    raw: &str,
    cand: &str,
    formatting: Formatting,
) -> AcceptanceDecision {
    let mode = &ModeKind::Prompt;
    let request = without_fluff(raw, is_list(cand));
    let reject = AcceptanceDecision::Reject;
    if has_preamble_or_meta(raw, cand) {
        return reject(RejectReason::PreambleOrMeta);
    }
    if has_added_markup(raw, cand, mode) {
        return reject(RejectReason::AddedMarkup);
    }
    if looks_like_answered_input(raw, cand, mode) || lost_a_question(raw, cand) {
        return reject(RejectReason::AnsweredInput);
    }
    if literals_changed(raw, cand) {
        return reject(RejectReason::ChangedLiteral);
    }
    if formatting == Formatting::Smart && lost_layout(raw, cand) {
        return reject(RejectReason::LostLayout);
    }
    if formatting == Formatting::Smart && list_item_changed(raw, cand, mode) {
        return reject(RejectReason::ChangedListItem);
    }
    if dropped_name(&request, cand, mode) {
        return reject(RejectReason::DroppedName);
    }
    if numbers_changed(raw, cand) || numbers_traded_places(raw, cand) {
        return reject(RejectReason::ChangedNumbers);
    }
    // Fluff can hold a negation ("I'm not sure if"): the edit keeps the request's or all of them.
    if negations_changed(raw, cand) && negations_changed(&request, cand) {
        return reject(RejectReason::ChangedNegation);
    }
    if length_drifted(&request, cand) {
        return reject(RejectReason::LengthDrift);
    }
    if added_content(raw, cand, mode, inflected_family) {
        return reject(RejectReason::AddedContent);
    }
    if drops_a_named_word(raw, cand) {
        return reject(RejectReason::DroppedContent);
    }
    if dropped_conclusion(raw, cand) {
        return reject(RejectReason::DroppedContent);
    }
    if stated_a_hedged_claim(raw, cand) {
        return reject(RejectReason::ChangedCertainty);
    }
    if added_a_person(&request, &without_fluff(cand, is_list(cand))) {
        return reject(RejectReason::ChangedActor);
    }
    if let Some(reason) = changes_what_was_said(raw, &fluff_in(raw, is_list(cand)), cand) {
        return reject(reason);
    }
    AcceptanceDecision::Accept(cand.to_owned())
}

/// The same numbers in another order: "move 30 rows, keep 12" became "move 12 rows, keep 30".
fn numbers_traded_places(raw: &str, cand: &str) -> bool {
    let (mut said, mut wrote) = (extract_numbers(raw), extract_numbers(cand));
    if said == wrote {
        return false;
    }
    said.sort_unstable();
    wrote.sort_unstable();
    said == wrote
}

/// Short words that bound a request ("any", "only", "below 375 pixels", "also mark them"). The
/// content check passes over them as grammar; an edit must keep each one the request holds.
const QUALIFIERS: &[&str] = &[
    "all", "any", "every", "each", "only", "also", "always", "both", "before", "after", "until",
    "unless", "except", "least", "most", "more", "less", "over", "under", "above", "below",
    "within", "between", "same",
];

pub(super) fn dropped_qualifier(request: &str, cand: &str) -> bool {
    let kept = expanded_words(cand);
    expanded_words(request)
        .iter()
        .filter(|word| QUALIFIERS.contains(&word.as_str()))
        .any(|word| !kept.contains(word))
}

/// `raw` without the phrases a Prompt edit may cut. A phrase matches whole words in a row,
/// whatever punctuation stands between them ("the right approach, but").
/// With `listed`, the edit is a list, and the spoken markers it replaced may go too: "a few
/// things", and an ordinal set off by a comma ("First, bump the version").
pub(super) fn without_fluff(raw: &str, listed: bool) -> String {
    let cut = fluff_in(raw, listed);
    raw.char_indices()
        .map(|(at, ch)| if cut[at] { ' ' } else { ch })
        .collect()
}

/// For each byte of `raw`, whether it is part of a phrase a Prompt edit may cut.
fn fluff_in(raw: &str, listed: bool) -> Vec<bool> {
    let words = word_spans(raw);
    let lower: Vec<String> = words
        .iter()
        .map(|&(start, end)| raw[start..end].replace('’', "'").to_ascii_lowercase())
        .collect();
    let mut cut = vec![false; raw.len()];
    let markers: &[String] = if listed { &LIST_MARKERS } else { &[] };
    let phrases = FLUFF
        .iter()
        .copied()
        .chain(markers.iter().map(String::as_str))
        .chain(LEADING_ORDINALS.iter().copied());
    for phrase in phrases {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        for at in 0..lower.len() {
            if lower.len() - at >= phrase.len()
                && phrase
                    .iter()
                    .zip(&lower[at..])
                    .all(|(want, got)| want == got)
            {
                let (start, _) = words[at];
                let (_, end) = words[at + phrase.len() - 1];
                let ordinal = phrase.len() == 1 && ORDINALS.contains(&phrase[0]);
                if ordinal && !raw[end..].starts_with(',') {
                    continue;
                }
                if wishes_an_ability(&lower[at + phrase.len()..]) {
                    continue;
                }
                cut[start..end].iter_mut().for_each(|c| *c = true);
            }
        }
    }
    cut
}

/// The dictation asks questions that the edit no longer asks: it has fewer question marks than
/// the dictation has questions other than polite requests to act. "Could you tell me if it ran?"
/// may become "Tell me if it ran."; "I was wondering if it ran?" and "Maybe it ran?" stay
/// questions. A sentence that opens with a verb before its subject ("would the skill copy it")
/// asks even without its question mark, as a recognizer or a typist may leave it out.
pub(super) fn lost_a_question(raw: &str, cand: &str) -> bool {
    let said: Vec<&str> = sentences(raw).collect();
    let questions = said
        .iter()
        .enumerate()
        .filter(|(at, sentence)| {
            if empty_tag(sentence, said.get(at + 1).copied()).is_some() {
                return false;
            }
            let words = lower_words(sentence);
            let first = words
                .iter()
                .find(|word| !LEAD_INS.contains(&word.as_str()))
                .map_or("", String::as_str);
            let marked = sentence.trim_end().ends_with('?');
            (marked || INVERTED.contains(&first))
                && (WH_WORDS.contains(&first) || !requests_an_action(&words))
        })
        .count();
    cand.matches('?').count() < questions
}

/// Where the tag at the end of `sentence` starts, the comma before it included, when it asks
/// nothing: "it is big, you know what I mean?", and "it is full, right? So put it down", where
/// the speaker goes on without an answer.
pub(super) fn empty_tag(sentence: &str, next: Option<&str>) -> Option<usize> {
    let body = sentence.trim_end().strip_suffix('?')?;
    let words = lower_words(body);
    let ends_with = |tag: &str| {
        let at = body.len().checked_sub(tag.len())?;
        (at > 0 && body.is_char_boundary(at) && body[at..].eq_ignore_ascii_case(tag)).then_some(at)
    };
    let goes_on = || {
        next.is_some_and(|next| {
            let words = lower_words(next);
            words.first().is_some_and(|word| word == "so") && !next.trim_end().ends_with('?')
        })
    };
    if opens_a_question(&words) {
        return None;
    }
    ends_with(", you know what i mean").or_else(|| ends_with(", right").filter(|_| goes_on()))
}

/// The words of a sentence start as a question does.
pub(super) fn opens_a_question(words: &[String]) -> bool {
    let mut words = words
        .iter()
        .map(String::as_str)
        .skip_while(|word| LEAD_INS.contains(word));
    words.next().is_none_or(|first| {
        // "What I want is" states something.
        let second = words.next().unwrap_or_default();
        let names = PERSONS.iter().any(|person| person.contains(&second));
        INVERTED.contains(&first)
            || (WH_WORDS.contains(&first) && !names)
            || matches!(first, "do" | "have" | "should" | "has")
    })
}

/// Words that lead into a sentence without starting what it says ("so would it").
const LEAD_INS: &[&str] = &[
    "so", "and", "but", "also", "then", "well", "ok", "okay", "hey", "hi", "um", "uh", "oh",
    "yeah", "alright", "please",
];

/// Verbs that open a question before its subject ("is it", "would the skill"). "Do", "don't"
/// and "have" also open orders ("Don't touch it", "Have it return 404") and are left out.
const INVERTED: &[&str] = &[
    "is", "are", "was", "were", "does", "did", "would", "could", "can", "will", "isn't", "aren't",
    "doesn't", "didn't", "wouldn't", "couldn't",
];

const WH_WORDS: &[&str] = &[
    "what", "why", "how", "when", "where", "who", "whom", "whose", "which",
];

/// The frames of a polite request to the assistant. With a verb after them, other than "be",
/// the question asks for an action, and the edit may state it as an instruction.
const POLITE_FRAMES: &[&str] = &[
    "would you mind",
    "do you mind",
    "i was wondering if you could",
    "i wonder if you could",
    "i wanted to ask if you could",
    "i wanted to ask if you can",
    "do you think you could",
    "would you be able to",
    "can you",
    "could you",
    "would you",
    "will you",
];

/// Words between a polite frame and its verb ("could you maybe bump").
const SOFTENERS: &[&str] = &[
    "please", "just", "maybe", "possibly", "perhaps", "also", "quickly", "like",
];

/// `words` hold a polite frame and a task for the one who is asked. "Could you manage a bigger
/// garden?" asks whether that is possible, and stays a question.
fn requests_an_action(words: &[String]) -> bool {
    POLITE_FRAMES.iter().any(|frame| {
        find_run(words, frame).is_some_and(|after| {
            let rest = &words[after..];
            let soft = rest
                .iter()
                .take_while(|word| SOFTENERS.contains(&word.as_str()))
                .count();
            let rest = &rest[soft..];
            let Some(verb) = rest.first().filter(|verb| *verb != "be" && *verb != "not") else {
                return false;
            };
            if is_unfinished(rest) {
                return false;
            }
            let begs = ALWAYS_ASKS.contains(frame)
                || words.iter().any(|word| word == "please")
                || (verb == "go" && rest.get(1).is_some_and(|word| word == "ahead"));
            begs || is_a_task(rest)
        })
    })
}

/// `text` asks the assistant to do something: "can you rename it?".
pub(crate) fn asks_for_an_action(text: &str) -> bool {
    requests_an_action(&lower_words(text))
}

/// The request stops before what its last word waits for: "shut the gate instead of". After a
/// question word or a second subject a preposition may end it: "tell me what it is for".
fn is_unfinished(rest: &[String]) -> bool {
    let Some(last) = rest.last().map(String::as_str) else {
        return false;
    };
    match last {
        "a" | "an" | "the" | "my" | "our" | "your" | "their" | "every" | "and" | "or" | "but"
        | "because" | "if" | "than" | "without" | "gonna" => true,
        "of" | "from" | "into" => !rest.iter().any(|word| {
            WH_WORDS.contains(&word.as_str())
                || matches!(
                    word.as_str(),
                    "that" | "i" | "we" | "you" | "they" | "he" | "she"
                )
        }),
        _ => false,
    }
}

/// Frames that ask for the action itself, whatever the verb.
const ALWAYS_ASKS: &[&str] = &[
    "would you mind",
    "do you mind",
    "i was wondering if you could",
    "i wonder if you could",
];

/// The words after "can you" name something to do now: a verb people give as an order, a thing
/// in sight, and nothing that asks how or whether it can be done at all.
fn is_a_task(rest: &[String]) -> bool {
    let word = |at: usize| rest.get(at).map_or("", String::as_str);
    let (verb, object) = (word(0), word(1));
    match (verb, object) {
        ("tell" | "show" | "give" | "send" | "help" | "remind", "me" | "us")
        | ("look", "at" | "into" | "through")
        | ("find" | "figure", "out")
        | ("make", "sure")
        | ("clean" | "set", "up")
        | ("double" | "let", "check" | "me") => return true,
        ("take" | "have", "a") if word(2) == "look" => return true,
        (_, "") => return false,
        ("check" | "verify" | "confirm" | "explain" | "investigate" | "ask", _) => return true,
        _ => {}
    }
    let in_sight = THINGS_IN_SIGHT.contains(&object);
    !rest
        .iter()
        .any(|word| ASKS_IF_POSSIBLE.contains(&word.as_str()))
        && (HANDIWORK.contains(&verb) && in_sight
            || TASKS.contains(&verb) && (in_sight || matches!(object, "a" | "an" | "another"))
            || verb == "make" && in_sight && object != "it")
}

/// Words of a question about whether or how something can be done.
const ASKS_IF_POSSIBLE: &[&str] = &[
    "if", "when", "or", "somehow", "still", "ever", "even", "yourself", "alone", "without",
    "later", "anywhere", "anymore", "already", "by", "actually", "really",
];

/// Verbs that are orders to someone who works on a text or a program.
const TASKS: &[&str] = &[
    "add",
    "bump",
    "clean",
    "commit",
    "compare",
    "debug",
    "delete",
    "deploy",
    "draft",
    "fix",
    "implement",
    "log",
    "merge",
    "push",
    "refactor",
    "remove",
    "rename",
    "replace",
    "revert",
    "review",
    "rewrite",
    "summarize",
    "test",
    "undo",
    "update",
    "verify",
    "write",
];

/// Everyday verbs, which count only with a thing both know: "open the report", not "open a shop".
const HANDIWORK: &[&str] = &[
    "change", "close", "copy", "create", "generate", "hide", "list", "move", "open", "print",
    "pull", "put", "run", "save", "send", "start", "stop", "switch",
];

const THINGS_IN_SIGHT: &[&str] = &[
    "the", "this", "that", "these", "those", "my", "our", "your", "it", "them", "all", "both",
    "every", "each", "up", "out",
];

/// Where `phrase` ends in `words`, at its first whole-word match.
fn find_run(words: &[String], phrase: &str) -> Option<usize> {
    let want: Vec<&str> = phrase.split(' ').collect();
    (0..words.len())
        .find(|&at| {
            words.len() - at >= want.len() && want.iter().zip(&words[at..]).all(|(w, got)| w == got)
        })
        .map(|at| at + want.len())
}

/// Lowercase words with straight apostrophes kept inside them.
pub(crate) fn lower_words(text: &str) -> Vec<String> {
    let text = text.replace('’', "'");
    word_spans(&text)
        .into_iter()
        .map(|(start, end)| text[start..end].to_lowercase())
        .collect()
}

/// The sentences of `text`. One ends at a line break, or at a '.', '?' or '!' that a space, a
/// closing quote or the end follows, so "checkout.spec.ts" and "v1.0.8" stay inside one.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let bytes = rest.as_bytes();
        let end = (0..bytes.len())
            .find(|&at| {
                bytes[at] == b'\n'
                    || (matches!(bytes[at], b'.' | b'?' | b'!')
                        && bytes
                            .get(at + 1)
                            .is_none_or(|&next| next.is_ascii_whitespace() || next == b'"'))
            })
            .map_or(rest.len(), |at| at + 1);
        let (sentence, tail) = rest.split_at(end);
        rest = tail;
        Some(sentence)
    })
    .filter(|sentence| sentence.chars().any(char::is_alphanumeric))
}

/// Hedges that leave a claim in doubt: "I think it's the parser", "maybe the panel was empty".
/// Lowercase, straight apostrophes.
const HEDGES: &[&str] = &[
    "i think",
    "i guess",
    "i suppose",
    "i believe",
    "i feel like",
    "i assume",
    "i'm guessing",
    "i was thinking",
    "not sure",
    "pretty sure",
    "i was wondering if",
    "i wonder if",
    "i wonder whether",
    "it seems",
    "seems like",
    "looks like",
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "might",
    "apparently",
];

/// What keeps a claim in doubt in an edit: a hedge, a modal verb, or a clause that only asks
/// whether ("check if the address is still there").
const DOUBT: &[&str] = &[
    "may",
    "might",
    "could",
    "would",
    "should",
    "likely",
    "unlikely",
    "whether",
    "if",
    "unsure",
    "uncertain",
    "seems",
    "seem",
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "think",
    "guess",
    "suppose",
    "believe",
    "wonder",
    "wondering",
    "assume",
    "apparently",
    "looks",
    "something",
    "thinking",
];

/// Words that say nothing of what a sentence is about.
pub(super) const FUNCTION_WORDS: &[&str] = &[
    "i", "me", "my", "we", "our", "you", "your", "it", "it's", "its", "the", "a", "an", "that",
    "this", "there", "there's", "is", "are", "was", "were", "be", "to", "of", "in", "on", "at",
    "and", "or", "but", "so", "just", "really", "already", "also", "then", "when", "with", "for",
    "can", "do", "does", "did", "have", "has", "had", "will", "i'm", "we're", "you're", "they",
    "them", "their", "he", "she", "him", "her", "his", "um", "uh", "hey", "okay", "like",
];

/// A sentence of the dictation hedges a claim, and the sentence of the edit that holds most of
/// its words keeps neither doubt nor a question: "I think I saw a second alert" became "I saw a
/// second alert". A hedge right after a polite frame softens the request instead ("could you
/// maybe bump it") and does not count, nor does a frame that opens a request ("I was wondering
/// if you could").
fn stated_a_hedged_claim(raw: &str, cand: &str) -> bool {
    let edited: Vec<(Vec<String>, bool)> = sentences(cand)
        .map(|sentence| (lower_words(sentence), sentence.trim_end().ends_with('?')))
        .collect();
    sentences(raw).any(|sentence| {
        let words = lower_words(sentence);
        if !HEDGES.iter().any(|hedge| hedges_a_claim(&words, hedge)) {
            return false;
        }
        let content: Vec<&String> = words
            .iter()
            .filter(|w| !FUNCTION_WORDS.contains(&w.as_str()) && !DOUBT.contains(&w.as_str()))
            .collect();
        let shared = |edit: &[String]| {
            content
                .iter()
                .filter(|w| edit.iter().any(|e| inflected_family(e, w)))
                .count()
        };
        let Some((edit, asks)) = edited.iter().max_by_key(|(edit, _)| shared(edit)) else {
            return false;
        };
        shared(edit) > 0
            && !asks
            && !edit.iter().any(|w| DOUBT.contains(&w.as_str()))
            && !HEDGES.iter().any(|hedge| find_run(edit, hedge).is_some())
    })
}

/// `hedge` stands in `words` other than as part of a polite request.
fn hedges_a_claim(words: &[String], hedge: &str) -> bool {
    let len = hedge.split(' ').count();
    (0..words.len()).any(|at| {
        find_run(&words[at..], hedge) == Some(len)
            && !POLITE_FRAMES.iter().any(|frame| {
                let n = frame.split(' ').count();
                find_run(&words[at..], frame) == Some(n)
                    || (at >= n && find_run(&words[at - n..at], frame) == Some(n))
            })
    })
}

/// Pronouns by person.
const PERSONS: &[&[&str]] = &[
    &[
        "i", "me", "my", "mine", "myself", "i'm", "i'd", "i'll", "i've",
    ],
    &[
        "we",
        "us",
        "our",
        "ours",
        "ourselves",
        "we're",
        "we'd",
        "we'll",
        "we've",
        "let's",
    ],
    &[
        "you", "your", "yours", "yourself", "you're", "you'd", "you'll", "you've",
    ],
    &[
        "he", "him", "his", "himself", "he's", "he'd", "she", "her", "hers", "herself", "she's",
    ],
    &[
        "they",
        "them",
        "their",
        "theirs",
        "themselves",
        "they're",
        "they'd",
        "they'll",
    ],
];

/// The edit names a person more often than the request does: "While you're in there" became
/// "While I'm in there", or "the thing I need" became "the thing you need". Both sides are
/// compared without their fluff, which holds the frame "I need you to" a request may lose.
fn added_a_person(request: &str, cand: &str) -> bool {
    let (said, wrote) = (lower_words(request), lower_words(cand));
    PERSONS.iter().any(|person| {
        let count = |words: &[String]| {
            words
                .iter()
                .filter(|w| person.contains(&w.as_str()))
                .count()
        };
        count(&wrote) > count(&said)
    })
}

/// The speaker takes back what they said and says it again: "90, no wait, 19", "I mean the
/// other one" (not "I mean it"), and "actually" where it opens a sentence or follows "no", "or"
/// or a number ("no actually static"), not where it only stresses a verb ("it actually runs").
pub(super) fn corrects_itself(raw: &str) -> bool {
    const MARKERS: &[&str] = &[
        "no wait",
        "wait no",
        "oh wait",
        "i meant",
        "or rather",
        "scratch that",
        "no sorry",
        "sorry no",
    ];
    let number = |word: &String| word.chars().all(|c| c.is_ascii_digit());
    sentences(raw).any(|sentence| {
        let words = lower_words(sentence);
        let actually = words.iter().enumerate().any(|(at, word)| {
            word == "actually"
                && (words[..at].iter().all(|w| LEAD_INS.contains(&w.as_str()))
                    || ["no", "or", "wait", "oh", "sorry"].contains(&words[at - 1].as_str())
                    || number(&words[at - 1])
                    || words.get(at + 1).is_some_and(number))
        });
        let i_mean = (0..words.len()).any(|at| {
            find_run(&words[at..], "i mean") == Some(2)
                && words.get(at + 2).is_none_or(|next| next != "it")
                && (at == 0 || words[at - 1] != "what")
        });
        actually || i_mean || MARKERS.iter().any(|m| find_run(&words, m).is_some())
    })
}

/// Two or more lines that start with "- " or a number and a full stop.
fn is_list(text: &str) -> bool {
    text.lines()
        .filter(|line| {
            let line = line.trim_start();
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            line.starts_with("- ") || (digits > 0 && line[digits..].starts_with(". "))
        })
        .count()
        >= 2
}

const ORDINALS: &[&str] = &[
    "first", "second", "third", "fourth", "fifth", "finally", "lastly",
];

/// An ordinal set off by a comma that any edit may drop, list or not: the first ask stays first
/// ("So first, run the linter. Then run the tests.").
const LEADING_ORDINALS: &[&str] = &["first"];

/// Spoken list markers a list in the edit takes the place of: an ordinal, which counts only when
/// a comma follows it, so "newest first" keeps its "first"; an item's lead-in; and the count that
/// announces the list, alone or after "I need" ("So I need two things.").
static LIST_MARKERS: LazyLock<Vec<String>> = LazyLock::new(|| {
    const LEAD_INS: &[&str] = &[
        "one thing is",
        "another thing is",
        "the second thing is",
        "and then the second thing is",
    ];
    const COUNTS: &[&str] = &[
        "a few things",
        "a couple of things",
        "a couple things",
        "two things",
        "three things",
        "four things",
    ];
    const ANNOUNCERS: &[&str] = &["i need", "i want", "i have", "i've got", "there are"];
    let announced = ANNOUNCERS
        .iter()
        .flat_map(|who| COUNTS.iter().map(move |count| format!("{who} {count}")));
    let plain = ORDINALS.iter().chain(LEAD_INS).chain(COUNTS);
    announced
        .chain(plain.map(|marker| (*marker).to_owned()))
        .collect()
});

/// The byte ranges of the words of `text`: letters, digits and apostrophes inside a word.
pub(crate) fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (at, ch) in text.char_indices() {
        let in_word = ch.is_alphanumeric() || (matches!(ch, '\'' | '’') && start.is_some());
        match (in_word, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                spans.push((from, at));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        spans.push((from, text.len()));
    }
    spans
        .into_iter()
        .map(|(from, to)| {
            (
                from,
                from + text[from..to].trim_end_matches(['\'', '’']).len(),
            )
        })
        .collect()
}

/// What a request to a coding assistant can lose without losing what it asks: greetings and
/// thanks, the frame around an ask ("I was wondering if you could"), hedging, and thinking
/// aloud. Lowercase, with straight apostrophes.
const FLUFF: &[&str] = &[
    "hey there",
    "hi there",
    "hey claude",
    "hi claude",
    "hey codex",
    "hey chatgpt",
    "hi codex",
    "hi chatgpt",
    "hey",
    "hi",
    "hello",
    "yo",
    "okay so",
    "ok so",
    "alright so",
    "so basically",
    "so yeah",
    "okay",
    "alright",
    "oh yeah",
    "yeah",
    "anyway",
    "anyways",
    "please",
    "thanks in advance",
    "thank you",
    "thanks",
    "if you don't mind",
    "if you can",
    "if possible",
    "when you get a chance",
    "would you mind",
    "do you mind",
    "can you please",
    "could you please",
    "would you please",
    "can you",
    "could you",
    "would you",
    "will you",
    "can we",
    "could we",
    "i was wondering if you could",
    "i was wondering if it's possible to",
    "i was wondering if",
    "i was thinking",
    "i wonder if you could",
    "is it possible to",
    "would it be possible to",
    "do you think you could",
    "what do you think",
    "i want you to",
    "i need you to",
    "i'd like you to",
    "i would like you to",
    "i'd really like",
    "can you help me",
    "could you help me",
    "go ahead and",
    "what i want is",
    "what i'm asking is",
    "the thing i need is",
    "the thing is",
    "let's do this",
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "i think",
    "i guess",
    "i suppose",
    "i feel like",
    "i'm pretty sure",
    "pretty sure",
    "kind of",
    "sort of",
    "kinda",
    "sorta",
    "a little bit",
    "or something",
    "or whatever",
    "basically",
    "actually",
    "literally",
    "honestly",
    "you know what i mean",
    "you know what",
    "you know",
    "i mean",
    "does that make sense",
    "if that makes sense",
    "i'm not sure if this is the right approach but",
    "i'm not sure if",
    "i don't know why but",
    "i don't know",
    "let me think",
    "let me see",
    "let's see",
    "hmm",
    "um",
    "uh",
    "wait",
    "quick question",
    "quick thing",
    "just a heads up",
    "heads up",
    "real quick",
];

/// A Prompt edit states an ask in the imperative: "refactoring" becomes "Refactor" and "cuts"
/// becomes "cut". Besides `same_word_family`, two words with one stem under an English ending.
fn inflected_family(a: &str, b: &str) -> bool {
    same_word_family(a, b) || word_stem(a) == word_stem(b)
}

/// `word` without "ing", "ed", "es", "s" or "e", and without the doubled consonant before it
/// ("running" is "run", "moving" is "move"), when at least three letters remain.
pub(crate) fn word_stem(word: &str) -> &str {
    for ending in ["ing", "ed", "es", "s", "e"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.len() >= 3
            && stem.is_ascii()
        {
            let bytes = stem.as_bytes();
            let doubled = bytes[bytes.len() - 1] == bytes[bytes.len() - 2];
            return if doubled && stem.len() > 3 && ending != "e" {
                &stem[..stem.len() - 1]
            } else {
                stem
            };
        }
    }
    word
}

/// An accepted edit without the openers the model left at the start of a sentence, the ones
/// the Prompt instructions ask it to delete: "Can you please rename it?" becomes "Rename it."
/// Only whole phrases from `OPENERS` go, only at a sentence's start, and never when what
/// follows would change meaning without them ("Can you not", "So far", "I think that").
fn without_openers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let marker = list_marker_len(body);
        out.push_str(&body[..marker]);
        let mut rest = &body[marker..];
        while !rest.is_empty() {
            let (sentence, tail) = rest.split_at(sentence_len(rest));
            out.push_str(&without_opener(sentence));
            rest = tail;
        }
        out.push_str(newline);
    }
    out
}

/// The length of a leading "- " or "12. " list marker.
pub(super) fn list_marker_len(line: &str) -> usize {
    let indent = line.len() - line.trim_start().len();
    let line = &line[indent..];
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if line.starts_with("- ") {
        indent + 2
    } else if digits > 0 && line[digits..].starts_with(". ") {
        indent + digits + 2
    } else {
        0
    }
}

/// "Dr." and "Mrs." stand before a name, so no sentence ends there.
pub(crate) fn ends_in_a_title(text: &str) -> bool {
    let word = text.split_whitespace().next_back().unwrap_or_default();
    matches!(
        word.trim_start_matches(|c: char| !c.is_alphanumeric()),
        "Dr." | "Mr." | "Mrs." | "Ms." | "Mx." | "Prof."
    )
}

/// The length of the first sentence of `text`, with the spaces after its end mark.
pub(super) fn sentence_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    for (at, &byte) in bytes.iter().enumerate() {
        if matches!(byte, b'.' | b'?' | b'!')
            && bytes.get(at + 1) == Some(&b' ')
            && !ends_in_a_title(&text[..=at])
        {
            let spaces = bytes[at + 1..].iter().take_while(|&&b| b == b' ').count();
            return at + 1 + spaces;
        }
    }
    text.len()
}

pub(crate) fn without_opener(sentence: &str) -> String {
    let mut rest = sentence;
    let mut was_framed_as_question = false;
    while let Some((len, frame)) = leading_opener(rest) {
        // The question whether something can be done is no order to do it.
        if frame && !requests_an_action(&lower_words(rest)) {
            break;
        }
        rest = rest[len..].trim_start_matches([',', ' ']);
        // "Could you maybe look into it" is no doubt about looking.
        for softener in ["maybe ", "possibly ", "perhaps "] {
            rest = rest
                .strip_prefix(softener)
                .filter(|_| frame)
                .unwrap_or(rest);
        }
        was_framed_as_question |= frame;
    }
    if rest.len() == sentence.len() || !rest.chars().any(char::is_alphanumeric) {
        return sentence.to_owned();
    }
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars();
    if let Some(first) = chars.next() {
        out.extend(first.to_uppercase());
    }
    out.push_str(chars.as_str());
    if was_framed_as_question {
        let body = out.trim_end_matches(' ');
        if let Some(stem) = body.strip_suffix('?') {
            let spaces = out.len() - body.len();
            out = format!("{stem}.{}", " ".repeat(spaces));
        }
    }
    out
}

/// The byte length of the opener `text` starts with, and whether it frames an ask as a question.
fn leading_opener(text: &str) -> Option<(usize, bool)> {
    let spans = word_spans(text);
    let words: Vec<String> = spans
        .iter()
        .map(|&(start, end)| text[start..end].replace('’', "'").to_lowercase())
        .collect();
    OPENERS.iter().find_map(|&(phrase, frame)| {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        let next = words.get(phrase.len())?;
        let matches = phrase.iter().zip(&words).all(|(want, got)| want == got);
        // "Hi there" alone is one greeting, not "hi" and more.
        let half = next == "there" && matches!(phrase[..], ["hi" | "hey"]);
        let rest = &words[phrase.len()..];
        // "So it doesn't tip over": without "so" the aim becomes a claim.
        let aims = phrase == ["so"] && so_says_what_for(rest);
        (matches
            && !half
            && !aims
            && !wishes_an_ability(rest)
            && !KEEP_OPENER_BEFORE.contains(&next.as_str()))
        .then(|| (spans[phrase.len() - 1].1, frame))
    })
}

/// The words after "so" say what something is for: "so it doesn't tip over", "so we can see it".
/// "So I don't know" and "so we have two lists" only begin.
pub(crate) fn so_says_what_for(rest: &[String]) -> bool {
    let word = |at: usize| rest.get(at).map_or("", String::as_str);
    let someone = matches!(
        word(0),
        "it" | "we" | "they" | "you" | "he" | "she" | "i" | "nobody" | "everyone" | "people"
    );
    let begins = matches!(word(2), "think" | "know" | "guess" | "really" | "believe")
        || (word(1) == "don't" && matches!(word(2), "see" | "want" | "like"));
    someone
        && !begins
        && matches!(
            word(1),
            "can"
                | "can't"
                | "could"
                | "couldn't"
                | "doesn't"
                | "don't"
                | "won't"
                | "will"
                | "would"
                | "wouldn't"
        )
}

/// "I want you to be able to read it" is a wish; "be able to read it" is no order.
fn wishes_an_ability(rest: &[String]) -> bool {
    matches!(rest, [be, able, ..] if be == "be" && able == "able")
}

/// Sentence openers, longest first, and whether each frames an ask as a question.
const OPENERS: &[(&str, bool)] = &[
    ("can you please", true),
    ("could you please", true),
    ("would you please", true),
    ("can you just", true),
    ("could you just", true),
    ("can you", true),
    ("could you", true),
    ("i was wondering if you could", true),
    ("i wanted to ask if you could", true),
    ("i wanted to ask if you can", true),
    ("i would like you to", false),
    ("i'd like you to", false),
    ("i need you to", false),
    ("i want you to", false),
    ("go ahead and", false),
    ("just a heads up", false),
    ("heads up", false),
    ("quick question", false),
    ("quick thing", false),
    ("hey there", false),
    ("hi there", false),
    ("okay so", false),
    ("ok so", false),
    ("alright so", false),
    ("so basically", false),
    ("so yeah", false),
    ("hey so", false),
    ("yeah so", false),
    ("hey", false),
    ("hi", false),
    ("hello", false),
    ("okay", false),
    ("ok", false),
    ("alright", false),
    ("so", false),
    ("anyway", false),
    ("honestly", false),
    ("basically", false),
    ("please", false),
];

/// Words after which an opener carries meaning and stays: "Can you not", "So far", "I think so",
/// "I think that is wrong", "Okay to merge?".
const KEEP_OPENER_BEFORE: &[&str] = &[
    "not", "that", "so", "far", "much", "many", "long", "too", "of", "to", "about", "what", "yes",
    "no", "if",
];
