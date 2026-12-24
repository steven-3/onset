//! Sentences the recognizer joined with commas. Someone who dictates without long pauses gets
//! "the lamp is broken, it came on Friday, could you send a new one": three sentences. Written
//! prose has an end mark there. No word changes, so a wrong end mark costs little, and still one
//! is set only between two sides that can each stand alone.

use crate::fillers::{is_auxiliary, opens_with_a_verb};
use crate::format;
use crate::letter::sign_off_start;

/// Subjects a clause opens with, with and without their verb.
const SUBJECTS: &[&str] = &[
    "he", "he'd", "he'll", "he's", "i", "i'd", "i'll", "i'm", "i've", "it", "it'll", "it's", "she",
    "she'd", "she'll", "she's", "that's", "there's", "they", "they'd", "they'll", "they're",
    "they've", "we", "we'd", "we'll", "we're", "we've", "you", "you'd", "you'll", "you're",
    "you've",
];
const POINTERS: &[&str] = &["that", "there", "these", "this", "those"];
const DETERMINERS: &[&str] = &[
    "a", "an", "her", "his", "my", "our", "some", "the", "their", "these", "this", "those", "your",
];
/// A part that opens with one of these waits for the main clause after its comma.
const WAITS: &[&str] = &[
    "about", "after", "although", "as", "at", "because", "before", "besides", "by", "during",
    "even", "for", "from", "given", "how", "if", "in", "instead", "of", "on", "once", "over",
    "since", "though", "through", "to", "under", "unless", "until", "what", "whatever", "when",
    "whenever", "where", "wherever", "whether", "which", "while", "who", "why", "with", "without",
];
/// Words no clause ends on.
const NOT_LAST: &[&str] = &[
    "a", "an", "from", "going", "gonna", "gotta", "he", "hello", "hey", "hi", "i", "into", "its",
    "like", "my", "of", "our", "she", "the", "their", "they", "to", "wanna", "we", "with", "your",
];
/// More words whose part waits for the main clause: "now that it is dry", "like I said", "based on
/// what they sent".
const WAITS_AT_THE_START: &[&str] = &[
    "assuming",
    "based",
    "compared",
    "considering",
    "depending",
    "despite",
    "except",
    "given",
    "having",
    "like",
    "now",
    "provided",
    "providing",
    "rather",
    "regardless",
    "seeing",
    "supposing",
];
/// Words that open a clause inside another one. A verb after one of them is not the main verb.
const OPENS_A_CLAUSE: &[&str] = &[
    "because", "how", "if", "once", "since", "that", "though", "unless", "until", "what",
    "whatever", "when", "whenever", "where", "whether", "which", "while", "who", "whose", "why",
];
/// Words a main clause may have before its subject.
const LEADS: &[&str] = &[
    "actually",
    "also",
    "and",
    "but",
    "glad",
    "happy",
    "hope",
    "just",
    "maybe",
    "no",
    "oh",
    "okay",
    "or",
    "perhaps",
    "so",
    "sorry",
    "then",
    "today",
    "tomorrow",
    "well",
    "yeah",
    "yes",
    "yesterday",
];
/// "The day we moved in", "every time it rains".
const TIMES: &[&str] = &[
    "afternoon",
    "day",
    "evening",
    "hour",
    "instant",
    "minute",
    "moment",
    "month",
    "morning",
    "night",
    "second",
    "time",
    "way",
    "week",
    "weekend",
    "year",
];
/// What a sentence may end on after a comma.
const ASIDES: &[&str] = &["i am afraid", "it turns out"];
const JOINS: &[&str] = &["and", "but", "or", "so"];
/// Words that no "if" or "when" belongs to, so the clause it opens waits for what follows: "a bell
/// where if I ring it, it stays on". In "call me when you arrive" it does not.
const LEADS_INTO_A_CLAUSE: &[&str] = &[
    "and", "because", "but", "how", "is", "like", "or", "so", "then", "where", "which",
];
/// Verbs whose object may be the clause after the comma: "I think, we should".
const TAKES_A_CLAUSE: &[&str] = &[
    "ask", "asked", "believe", "guess", "hope", "know", "mean", "means", "said", "say", "saying",
    "says", "see", "sure", "tell", "that", "think", "thought", "told", "wrote",
];
const PAST: &[&str] = &[
    "broke", "came", "fell", "forgot", "found", "gave", "got", "left", "made", "paid", "ran",
    "said", "sent", "told", "took", "went", "wrote",
];
/// Openings of a new sentence that are no subject with its verb.
const OPENINGS: &[&str] = &[
    "also",
    "another thing",
    "as for",
    "feel free",
    "let me know",
    "let us know",
    "looking forward",
    "on a different note",
    "on another note",
    "one more thing",
    "one other thing",
    "one thing",
    "regarding",
    "thank you for",
    "thanks for",
];

/// As [`format::asks`], but "do it like that one" is an order.
fn asks(sentence: &str) -> bool {
    let mut words = sentence.split_whitespace();
    let order = words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("do"))
        && words.next().is_some_and(|word| {
            ["it", "that", "the", "these", "this", "those"].contains(&word.to_lowercase().as_str())
        });
    !order && format::asks(sentence)
}

struct Word<'a> {
    start: usize,
    raw: &'a str,
    lower: String,
}

impl Word<'_> {
    fn ends_with_comma(&self) -> bool {
        self.raw.ends_with(',')
    }
}

fn split(sentence: &str) -> Vec<Word<'_>> {
    let mut from = 0;
    let mut out = Vec::new();
    for chunk in sentence.split_inclusive(char::is_whitespace) {
        let raw = chunk.trim_end();
        if !raw.is_empty() {
            out.push(Word {
                start: from,
                raw,
                lower: raw
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .replace('’', "'")
                    .to_lowercase(),
            });
        }
        from += chunk.len();
    }
    out
}

/// Where the commas of `sentence` stand that could be full stops.
pub(crate) fn breaks(sentence: &str) -> Vec<usize> {
    let words = split(sentence);
    let mut out = Vec::new();
    let mut from = 0;
    // The sentence opened with "if it rains," and its main clause is still to come.
    let mut waiting = false;
    let mut quoted = false;
    for at in 0..words.len() {
        quoted ^= words[at].raw.matches(['"', '“', '”', '`']).count() % 2 == 1;
        if !words[at].ends_with_comma() {
            continue;
        }
        let part = &words[from..=at];
        from = at + 1;
        let joined = JOINS.contains(&part[0].lower.as_str());
        let opens_with = part[usize::from(joined && part.len() > 1)].lower.as_str();
        // "What I want is when you open it, it should ring", "and if it rains, we stay".
        let within = part.windows(2).any(|pair| {
            (LEADS_INTO_A_CLAUSE.contains(&pair[0].lower.as_str())
                || TAKES_A_CLAUSE.contains(&pair[0].lower.as_str()))
                && matches!(
                    pair[1].lower.as_str(),
                    "after"
                        | "before"
                        | "if"
                        | "instead"
                        | "once"
                        | "unless"
                        | "until"
                        | "when"
                        | "whenever"
                        | "while"
                )
        });
        if within
            || WAITS.contains(&opens_with)
            || (opens_with == "the" && is_more(part))
            || waits(part)
            || (joined && waits(&part[1..]))
        {
            waiting = true;
            continue;
        }
        let whole = stands_alone(part);
        if waiting {
            waiting = !whole || joined;
        }
        let rest = &words[at + 1..];
        if !quoted && whole && !waiting && opens_a_sentence(rest) && !lists_what_is_done(part, rest)
        {
            out.push(words[at].start + words[at].raw.len() - 1);
        }
    }
    out
}

/// "We washed the car, we dried the car, and we went home": one sentence that lists three things,
/// all said of the same one. `part` is one of them and `rest` what follows.
fn lists_what_is_done(part: &[Word<'_>], mut rest: &[Word<'_>]) -> bool {
    let joined = JOINS.contains(&part[0].lower.as_str());
    let who = part.get(usize::from(joined)).map(|word| &word.lower);
    while let Some(first) = rest.first() {
        if matches!(first.lower.as_str(), "and" | "or") {
            return rest.get(1).map(|word| &word.lower) == who;
        }
        let Some(comma) = rest.iter().position(Word::ends_with_comma) else {
            return false;
        };
        if Some(&first.lower) != who {
            return false;
        }
        rest = &rest[comma + 1..];
    }
    false
}

fn is_more(part: &[Word<'_>]) -> bool {
    part.get(1).is_some_and(|word| {
        matches!(
            word.lower.as_str(),
            "better" | "earlier" | "faster" | "less" | "longer" | "more" | "sooner"
        )
    })
}

/// `part` only says when, how or on what terms the main clause after it holds: "every time I open
/// the app", "having read it", "should you need anything".
fn waits(part: &[Word<'_>]) -> bool {
    let word = |k: usize| part.get(k).map_or("", |word| word.lower.as_str());
    let names_someone = |k: usize| {
        SUBJECTS.contains(&word(k))
            || DETERMINERS.contains(&word(k))
            || part
                .get(k)
                .is_some_and(|word| word.raw.starts_with(char::is_uppercase))
    };
    // "Having" and "looking at the plan", but "parking is free" and "something came up".
    let verb_form = word(0).ends_with("ing")
        && !word(0).ends_with("thing")
        && !is_auxiliary(word(1))
        && !PAST.contains(&word(1));
    // "Should you need it", but "should I send it" asks.
    let turned_round = matches!(word(0), "had" | "should" | "were")
        && (names_someone(1) || word(1) == "there")
        && !(word(0) == "should" && matches!(word(1), "i" | "we"));
    let when = |k: usize| {
        let counted = matches!(
            word(k),
            "any" | "each" | "every" | "first" | "last" | "next" | "the"
        );
        (counted && TIMES.contains(&word(k + 1)) && names_someone(k + 2))
            || (word(k) == "no" && word(k + 1) == "matter")
            || (word(k) == "now" && word(k + 1) == "that")
    };
    WAITS_AT_THE_START.contains(&word(0))
        || matches!(
            (word(0), word(1)),
            ("just", "to") | ("not", "only") | ("no", "sooner") | ("all", "things")
        )
        || (word(0) == "so" && word(1) == "that" && !is_auxiliary(word(2)))
        // "So it doesn't tip over, we screwed it to the wall" says what for.
        || (word(0) == "so"
            && SUBJECTS.contains(&word(1))
            && matches!(
                word(2),
                "can" | "can't" | "cannot" | "could" | "couldn't" | "doesn't" | "don't" | "won't"
            ))
        || verb_form
        || turned_round
        || (0..part.len()).any(when)
}

/// `part` has a verb of its own, and does not end on one that waits for the next clause.
fn stands_alone(part: &[Word<'_>]) -> bool {
    let last = &part[part.len() - 1].lower;
    // "I want to", "the lid should be", "it's sort of": the speaker broke off.
    let broken_off = is_auxiliary(last) || NOT_LAST.contains(&last.as_str());
    if part.len() < 3 || broken_off || TAKES_A_CLAUSE.contains(&last.as_str()) {
        return false;
    }
    let word = |k: usize| part.get(k).map_or("", |word| word.lower.as_str());
    // "Hi Jonas I wanted to ask", and "okay so maybe".
    let first = if matches!(word(0), "hello" | "hey" | "hi") {
        part.iter()
            .position(|word| SUBJECTS.contains(&word.lower.as_str()))
            .unwrap_or(1)
    } else {
        part.iter()
            .take_while(|word| LEADS.contains(&word.lower.as_str()) || word.lower.ends_with("ly"))
            .count()
    };
    // "Sorry for the late reply", "quick update on the move" and "just wanted to say thanks".
    let short = usize::from(matches!(word(0), "and" | "but" | "so" | "also" | "then"));
    let short_form = part.len() > 3
        && (matches!(
            (word(short), word(short + 1)),
            ("sorry" | "thanks", "for" | "about")
                | ("thank", "you")
                | ("quick", "update" | "question" | "note")
        ) || (word(short) == "just" && word(short + 1).ends_with("ed")));
    short_form
        || opens_with_a_verb(word(first), Some(word(first + 1)))
        || matches!(word(first), "please" | "let" | "let's" | "feel")
        || has_a_main_verb(&part[first.min(part.len() - 1)..])
}

/// `part` has the verb of its subject, not only one of a clause inside it: "the bus we took was
/// late", not "the bus we took".
fn has_a_main_verb(part: &[Word<'_>]) -> bool {
    let word = |k: usize| part.get(k).map_or("", |word| word.lower.as_str());
    let is_verb = |k: usize| is_auxiliary(word(k)) || word(k).ends_with("n't");
    // "Could you send it", "don't wait".
    if is_verb(0) {
        return true;
    }
    if SUBJECTS.contains(&word(0)) {
        return part.len() > 1;
    }
    let anyone = matches!(
        word(0),
        "anybody" | "anyone" | "everybody" | "everyone" | "people" | "those"
    );
    for k in 1..part.len() {
        let before = word(k - 1);
        // "The client wants it".
        if k > 1 && word(k) == "it" && before.len() > 3 && before.ends_with('s') {
            return true;
        }
        let clause = SUBJECTS.contains(&word(k))
            || (matches!(word(k), "that" | "which" | "who") && is_verb(k + 1));
        if clause || OPENS_A_CLAUSE.contains(&word(k)) {
            // Past the verb of the clause, only one that never follows another verb is sure.
            return clause
                && (k + 2..part.len()).any(|k| {
                    !SUBJECTS.contains(&word(k - 1))
                        && matches!(
                            word(k),
                            "are"
                                | "can"
                                | "could"
                                | "has"
                                | "is"
                                | "should"
                                | "was"
                                | "were"
                                | "will"
                                | "would"
                        )
                });
        }
        // "The updated list" and "anyone interested in it" have no verb yet.
        let past = word(k).len() > 4
            && word(k).ends_with("ed")
            && !DETERMINERS.contains(&before)
            && !(anyone && k == 1);
        // "Nice to have you here": the verb after "to" has no subject.
        if before != "to" && (is_verb(k) || PAST.contains(&word(k)) || past) {
            return true;
        }
    }
    false
}

/// A sentence of its own may open at the first of `rest`: at least three words, with a subject
/// and its verb, an order, or a question.
fn opens_a_sentence(rest: &[Word<'_>]) -> bool {
    let len = rest
        .iter()
        .position(Word::ends_with_comma)
        .map_or(rest.len(), |at| at + 1);
    let word = |k: usize| rest.get(k).map_or("", |word| word.lower.as_str());
    let starts = |phrase: &&str| {
        phrase
            .split(' ')
            .enumerate()
            .all(|(k, part)| word(k) == part)
    };
    if OPENINGS.iter().any(starts) {
        return rest.len() > 2;
    }
    // "Her name is Dana Hale, that's with one L, and she starts in June": an aside.
    if word(0) == "that's"
        && rest
            .get(len)
            .is_some_and(|word| JOINS.contains(&word.lower.as_str()))
    {
        return false;
    }
    // "They come on Monday, which is great."
    if matches!(word(0), "which" | "who") && is_auxiliary(word(1)) {
        return false;
    }
    // "It was late, I am afraid" is one sentence.
    if len < 3 || (len == rest.len() && ASIDES.iter().any(|aside| len == 3 && starts(aside))) {
        return false;
    }
    if word(0) == "please" {
        return len > 3
            && ![DETERMINERS, WAITS, JOINS, &["not"]]
                .concat()
                .contains(&word(1));
    }
    let part = &rest[..len];
    if SUBJECTS.contains(&word(0)) {
        return true;
    }
    if POINTERS.contains(&word(0)) && is_auxiliary(word(1)) {
        return true;
    }
    // "The gray one is too dark", not "the one that is broken", "the one you are using" or "a
    // third when they are in".
    if DETERMINERS.contains(&word(0)) {
        return part[1..]
            .iter()
            .take(5)
            .take_while(|word| {
                !SUBJECTS.contains(&word.lower.as_str())
                    && !OPENS_A_CLAUSE.contains(&word.lower.as_str())
            })
            .skip(1)
            .any(|word| is_auxiliary(&word.lower));
    }
    !word(0).ends_with("n't")
        && asks(
            &part
                .iter()
                .map(|word| word.raw)
                .collect::<Vec<_>>()
                .join(" "),
        )
}

/// `text` with an end mark at each such comma, or `None` without any.
pub(crate) fn end_run_ons(text: &str) -> Option<String> {
    // The commas of "best, Robin" are not sentence ends.
    let (text, signed) = text.split_at(sign_off_start(text));
    let mut out = String::with_capacity(text.len() + signed.len());
    let mut changed = false;
    for sentence in crate::accept::split_sentences(text) {
        out.push_str(sentence.marker);
        let at = if sentence.marker.is_empty() {
            breaks(sentence.text)
        } else {
            Vec::new()
        };
        let mut from = 0;
        for &comma in &at {
            let part = sentence.text[from..comma].trim_start();
            out.push_str(&capitalized_after(part, from));
            out.push_str(if asks(part) { "? " } else { ". " });
            from = comma + 1;
        }
        let rest = sentence.text[from..].trim_start();
        if at.is_empty() {
            out.push_str(rest);
        } else {
            changed = true;
            let body = rest.trim_end_matches('.');
            out.push_str(&capitalized_after(body, from));
            out.push_str(if body.len() < rest.len() && asks(body) {
                "?"
            } else {
                &rest[body.len()..]
            });
        }
        out.push_str(sentence.gap);
    }
    out.push_str(signed);
    changed.then_some(out)
}

fn capitalized_after(part: &str, from: usize) -> String {
    if from == 0 {
        part.to_owned()
    } else {
        crate::accept::capitalized(part)
    }
}

#[cfg(test)]
mod tests {
    use super::end_run_ons;

    #[test]
    fn sentences_joined_with_commas_get_their_end_marks() {
        for (said, written) in [
            (
                "The lamp is broken, it came on Friday, could you send a new one.",
                "The lamp is broken. It came on Friday. Could you send a new one?",
            ),
            (
                "We moved the shelves, feel free to look at them, let me know what you think.",
                "We moved the shelves. Feel free to look at them. Let me know what you think.",
            ),
            (
                "Sorry for the late reply, I was at the lake, the red boat is fine, the blue one is leaking.",
                "Sorry for the late reply. I was at the lake. The red boat is fine. The blue one is leaking.",
            ),
            (
                "The plumber came by, he said the pipe is old, would Tuesday morning work for you.",
                "The plumber came by. He said the pipe is old. Would Tuesday morning work for you?",
            ),
            (
                "If it rains, we can go inside, the hall is open.",
                "If it rains, we can go inside. The hall is open.",
            ),
            (
                "Every time I open it, the bell is ringing, you can hear it outside.",
                "Every time I open it, the bell is ringing. You can hear it outside.",
            ),
            (
                "Everything is packed, we can leave at noon.",
                "Everything is packed. We can leave at noon.",
            ),
            (
                "Dana and Marcus are here, they brought the tools.",
                "Dana and Marcus are here. They brought the tools.",
            ),
            (
                "Can you call the shop, I need the part today.",
                "Can you call the shop? I need the part today.",
            ),
            (
                "Just send it to me, I will have a look.",
                "Just send it to me. I will have a look.",
            ),
            (
                "Yesterday we painted the fence, it looks good.",
                "Yesterday we painted the fence. It looks good.",
            ),
            (
                "The item you ordered is out of stock, we expect it on Friday.",
                "The item you ordered is out of stock. We expect it on Friday.",
            ),
            (
                "Okay so maybe add a lamp to the hall, it is dark.",
                "Okay so maybe add a lamp to the hall. It is dark.",
            ),
            (
                "Hi Jonas I wanted to ask about the van, we need it on Friday.",
                "Hi Jonas I wanted to ask about the van. We need it on Friday.",
            ),
            (
                "Just wanted to say thanks for dinner, we had a great time.",
                "Just wanted to say thanks for dinner. We had a great time.",
            ),
            (
                "Should I refund the lamp or send a new one, let me know.",
                "Should I refund the lamp or send a new one? Let me know.",
            ),
            (
                "The last bus was full, we had to walk.",
                "The last bus was full. We had to walk.",
            ),
            (
                "Sorry I missed your call, I was in a meeting.",
                "Sorry I missed your call. I was in a meeting.",
            ),
        ] {
            assert_eq!(end_run_ons(said).as_deref(), Some(written));
        }
    }

    #[test]
    fn a_comma_inside_a_sentence_stays() {
        for said in [
            "If it's already open, you can come in.",
            "You pay a third at the start, a third when the doors are in, and the rest later.",
            "As soon as we know, I'll tell you.",
            "In the letter you sent, we found a mistake.",
            "You're coming on Friday, aren't you?",
            "I think, we should wait.",
            "When I looked at it, and I did look, it was fine.",
            "The more you wait, the more it is going to cost.",
            "He took the car, the one that is red.",
            "Dana, you can come in.",
            "We need eggs, milk, and the bread is gone.",
            "He said, \"The door is open, you can come in.\"",
            "I bought a lamp, a chair, and a table.",
            "Last week, we moved the shelves.",
            "What I want is when you open it, it should ring.",
            "I wanted to, I just couldn't.",
            "The lid should be, it is closing too fast.",
            "I'd like a chair, please, not a table.",
            "Every time I open the app, it crashes right away.",
            "Every time Dana opens the door, it was stuck.",
            "I know that every time I open it, it crashes.",
            "Now that we have the keys, we can start on Monday.",
            "Now that we have the keys, and the floor is dry, we can start.",
            "Based on what we discussed, I will send the offer today.",
            "Having reviewed the contract, I have two questions.",
            "Assuming you are fine with it, I will book the room.",
            "The next time you come over, we can look at it.",
            "The last time we spoke, you said it was fine.",
            "The day we moved in, it was raining.",
            "The moment you are ready, we can leave.",
            "No matter what you decide, I am with you.",
            "Like I mentioned, the shop is closed on Monday.",
            "Just to be clear, I am not leaving.",
            "Looking at the numbers you sent, we are fine.",
            "Provided that it is dry, we can paint tomorrow.",
            "Depending on what they decided, we can start.",
            "Should you need anything, I am here.",
            "Had I known it was closed, I would have called.",
            "Were it my house, I would paint it.",
            "I think if we leave now, we can make it.",
            "I know when it rains, it leaks.",
            "The van that was parked outside, it is gone.",
            "The proposal I sent last week, we can change it.",
            "All things considered, it was a good week.",
            "So that everyone is prepared, I am sending the plan.",
            "Not only was it late, it was broken.",
            "Were there any problems, I would know.",
            "The lamp is broken, I am afraid.",
            "The updated list, I sent it yesterday.",
            "Anyone interested in the van, please let me know.",
            "So it doesn't fall, we tied it to the fence.",
            "We need a bell where if I ring it twice, it stays on.",
            "There is another one where instead of lamps, it was a row of candles.",
            "The van comes on Monday, which is great.",
            "Her name is Dana Hale, that's with one L, and she starts in June.",
            "I spoke to the baker, who is on holiday from Friday.",
            "So we can park the van, they opened the gate.",
            "We packed the van, we locked the shed, and we drove off.",
            "It was cold, it was dark, it was wet, and it was far.",
        ] {
            assert_eq!(end_run_ons(said), None, "{said}");
        }
    }
}
