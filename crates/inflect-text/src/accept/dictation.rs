//! What a model made for dictation may do to the rules' text. Such a model does more than leave
//! words out: it writes "7 30" as "7:30", takes back what was taken back and puts marks where
//! they belong. A sentence of its edit is used only when every word that changed can be explained
//! by what was said. Any other sentence stays as the rules wrote it, and so does every line break.

use super::cuts::may_all_go;
use super::own_words::line_up;
use super::prompt::{lower_words, opens_a_question, word_stem};
use super::tidy::{Sentence, capitalized, has_a_subject, join, split_sentences};
use super::{
    ModelRewrite, NEGATION_WORDS, RejectReason, expanded_words, has_added_markup,
    has_preamble_or_meta, small_number_word,
};
use crate::common_words::is_common_english_word;
use crate::fillers::{is_auxiliary, is_function_stutter_word, opens_with_a_verb};
use crate::phonetic::{ascii_letters_lower, damerau_levenshtein, phonetic_code};
use crate::smart::{is_spoken_english_word, looks_foreign};
use inflect_core::ModeKind;

/// How many words a speaker may drop or take back at once.
const MOST_DROPPED: usize = 12;
/// How many words may stand between taking something back and saying it anew.
const MOST_BETWEEN: usize = 8;

/// Whether a model made for dictation is asked about `rules`. A list, a word or two and another
/// language stay as the rules wrote them.
pub fn dictation_model_may_help(rules: &str) -> bool {
    rules.split_whitespace().nth(2).is_some()
        && !looks_foreign(rules)
        && split_sentences(rules)
            .iter()
            .all(|sentence| sentence.marker.is_empty())
}

/// Takes from `wrote`, what a model made for dictation wrote for `rules`, the sentences whose
/// every change is explained. `names` are words the user taught or the window shows.
pub fn edit_from_dictation_model(rules: &str, wrote: &str, names: &[String]) -> ModelRewrite {
    let wrote = wrote.trim();
    if wrote.is_empty() {
        return ModelRewrite::Refused(RejectReason::Empty);
    }
    if has_preamble_or_meta(rules, wrote) {
        return ModelRewrite::Refused(RejectReason::PreambleOrMeta);
    }
    if has_added_markup(rules, wrote, &ModeKind::Clean) {
        return ModelRewrite::Refused(RejectReason::AddedMarkup);
    }
    let sentences = split_sentences(rules);
    if sentences.is_empty() {
        return ModelRewrite::Refused(RejectReason::Empty);
    }
    if sentences.iter().any(|sentence| !sentence.marker.is_empty()) {
        return ModelRewrite::Refused(RejectReason::ChangedListItem);
    }
    let mut said = Vec::new();
    for (at, sentence) in sentences.iter().enumerate() {
        words_of(sentence.text, at, &mut said);
    }
    find_quoted(&mut said);
    let mut new = Vec::new();
    words_of(wrote, 0, &mut new);
    let keys =
        |words: &[Word<'_>]| -> Vec<String> { words.iter().map(|w| w.key.clone()).collect() };
    let Some(partners) = line_up(&keys(&said), &keys(&new)) else {
        return ModelRewrite::Refused(RejectReason::LengthDrift);
    };

    let edit = Edit {
        sentences: &sentences,
        said: &said,
        new: &new,
        names,
    };
    let mut judged = edit.judge(&partners);
    let texts = edit.write(&mut judged);
    let out = join(&sentences, &texts);
    let changed = out != rules.trim_end() && out.contains(char::is_alphanumeric);
    match judged.reason {
        None if changed => ModelRewrite::Whole(out),
        None => ModelRewrite::Whole(rules.to_owned()),
        Some(reason) if changed => ModelRewrite::Part { text: out, reason },
        Some(reason) => ModelRewrite::Refused(reason),
    }
}

/// A word with the marks around it: `“`, `Hello`, `,`.
struct Word<'a> {
    lead: &'a str,
    core: &'a str,
    tail: &'a str,
    /// Where the core stands in the text of its sentence.
    span: (usize, usize),
    /// In lower case, with straight apostrophes and no commas inside a number.
    key: String,
    sentence: usize,
    /// It starts a sentence.
    opens: bool,
    /// It stands between quotation marks.
    quoted: bool,
}

impl Word<'_> {
    fn has_digit(&self) -> bool {
        self.key.contains(|c: char| c.is_ascii_digit())
    }
}

fn words_of<'a>(text: &'a str, sentence: usize, out: &mut Vec<Word<'a>>) {
    let first = out.len();
    let mut at = 0;
    for token in text.split_inclusive(char::is_whitespace) {
        let start = at;
        at += token.len();
        let body = token.trim_end();
        let Some(letter) = body.find(char::is_alphanumeric) else {
            // "@/", "../..", "&&".
            const SIGNS: &[char] = &[
                '@', '/', '\\', '$', '#', '%', '&', '+', '=', '<', '>', '~', '_', '^', '|', '*',
            ];
            if body.contains(SIGNS) {
                out.push(Word {
                    lead: "",
                    core: body,
                    tail: "",
                    span: (start, start + body.len()),
                    key: body.to_owned(),
                    sentence,
                    opens: false,
                    quoted: false,
                });
                continue;
            }
            // A dash on its own belongs to the word before it.
            if let Some(word) = out[first..].last_mut() {
                word.tail = &text[word.span.1..start + body.len()];
            }
            continue;
        };
        // "$20", ".env", "--force", "@home", "/points".
        let own = |c: char| matches!(c, '$' | '€' | '£' | '#' | '@' | '/' | '.' | '-' | '~' | '_');
        let from = letter
            - body[..letter]
                .chars()
                .rev()
                .take_while(|&c| own(c))
                .map(char::len_utf8)
                .sum::<usize>();
        let ends_word = |c: char| c.is_alphanumeric() || matches!(c, '%' | '+' | '#' | '/');
        let to = body
            .rfind(ends_word)
            .and_then(|i| Some(i + body[i..].chars().next()?.len_utf8()))
            .unwrap_or(body.len());
        let core = &body[from..to];
        let mut key = core.replace('’', "'").to_lowercase();
        if key.contains(|c: char| c.is_ascii_digit()) {
            key.retain(|c| c != ',');
        }
        let opens = out[first..]
            .last()
            .is_none_or(|word| ends_a_sentence(word.tail));
        out.push(Word {
            lead: &body[..from],
            core,
            tail: &body[to..],
            span: (start + from, start + to),
            key,
            sentence,
            opens,
            quoted: false,
        });
    }
}

const QUOTES: &[char] = &['"', '“', '”'];

fn find_quoted(words: &mut [Word<'_>]) {
    let mut inside = false;
    for word in words {
        inside ^= word.lead.matches(QUOTES).count() % 2 == 1;
        word.quoted = inside;
        inside ^= word.tail.matches(QUOTES).count() % 2 == 1;
    }
}

fn ends_a_sentence(tail: &str) -> bool {
    tail.contains(['.', '?', '!', '…'])
}

/// A place where the texts differ: words of the rules' text and what the model has for them.
struct Change {
    said: (usize, usize),
    new: (usize, usize),
    /// The words of the rules' text that stand there, when both say the same thing in another
    /// way ("2" and "two"): how it is written is not the model's to change.
    keeps: Option<(usize, usize)>,
}

/// What stands for a change that is explained: the model's words, or these of the rules' text.
type Stands = Option<(usize, usize)>;

struct Judged {
    /// For each word of the model, the word it is a copy of and the sentence it belongs to.
    copies: Vec<Option<usize>>,
    sentence: Vec<usize>,
    changes: Vec<Change>,
    /// The sentences that stay as the rules wrote them.
    refused: Vec<bool>,
    /// Sentences that share a change are used together or not at all.
    tied: Vec<(usize, usize)>,
    reason: Option<RejectReason>,
}

impl Judged {
    fn refuse(&mut self, first: usize, last: usize, reason: RejectReason) {
        self.reason.get_or_insert(reason);
        self.refused[first..=last].fill(true);
        loop {
            let before = self.refused.clone();
            for &(first, last) in &self.tied {
                if self.refused[first..=last].contains(&true) {
                    self.refused[first..=last].fill(true);
                }
            }
            if self.refused == before {
                return;
            }
        }
    }
}

struct Edit<'a> {
    sentences: &'a [Sentence<'a>],
    said: &'a [Word<'a>],
    new: &'a [Word<'a>],
    names: &'a [String],
}

impl Edit<'_> {
    fn judge(&self, partners: &[Option<usize>]) -> Judged {
        let mut judged = Judged {
            copies: vec![None; self.new.len()],
            sentence: vec![0; self.new.len()],
            changes: Vec::new(),
            refused: vec![false; self.sentences.len()],
            tied: Vec::new(),
            reason: None,
        };
        let (mut i, mut k) = (0, 0);
        while i < self.said.len() || k < self.new.len() {
            if i < self.said.len() && partners[i] == Some(k) {
                judged.copies[k] = Some(i);
                judged.sentence[k] = self.said[i].sentence;
                (i, k) = (i + 1, k + 1);
                continue;
            }
            let j = (i..self.said.len())
                .find(|&at| partners[at].is_some())
                .unwrap_or(self.said.len());
            let l = partners.get(j).copied().flatten().unwrap_or(self.new.len());
            judged.changes.push(Change {
                said: (i, j),
                new: (k, l),
                keeps: None,
            });
            (i, k) = (j, l);
        }

        let corrected = self.corrected_later(&judged.changes);
        let mut refusals = Vec::new();
        for at in 0..judged.changes.len() {
            let Change { said, new, .. } = judged.changes[at];
            let (first, last) = self.sentences_of(said);
            judged.sentence[new.0..new.1].fill(last);
            judged.tied.push((first, last));
            let pair = corrected.iter().find(|pair| pair.0 == at || pair.1 == at);
            if let Some(&(old, cue)) = pair {
                let old = self.sentences_of(judged.changes[old].said).0;
                let cue = self.sentences_of(judged.changes[cue].said).1;
                judged.tied.push((old, cue));
                continue;
            }
            match self.explain(said, new) {
                Some(stands) => judged.changes[at].keeps = stands,
                None => refusals.push((first, last, self.why_not(said, new))),
            }
        }
        for (k, i) in judged.copies.iter().enumerate() {
            if let Some(i) = i.filter(|&i| self.splits_what_someone_said(i, k)) {
                let at = self.said[i].sentence;
                refusals.push((at, at, RejectReason::ChangedLiteral));
            }
        }
        for (first, last, reason) in refusals {
            judged.refuse(first, last, reason);
        }
        judged
    }

    /// "And he goes well I never said that" as "And he goes well. I never said that".
    fn splits_what_someone_said(&self, i: usize, k: usize) -> bool {
        const SAY: &[&str] = &[
            "go", "goes", "going", "went", "say", "says", "said", "saying", "like",
        ];
        let ours = &self.said[i];
        let ends = ends_a_sentence(self.new[k].tail) && !ends_a_sentence(ours.tail);
        let goes_on = self
            .said
            .get(i + 1)
            .is_some_and(|w| w.sentence == ours.sentence);
        ends && goes_on && !ours.opens && i > 0 && SAY.contains(&self.said[i - 1].key.as_str())
    }

    /// The first and the last sentence a change is in. Words put in between two sentences are in
    /// both.
    fn sentences_of(&self, (from, to): (usize, usize)) -> (usize, usize) {
        let of = |at: usize| {
            self.said
                .get(at)
                .or(self.said.last())
                .map_or(0, |w| w.sentence)
        };
        if from == to {
            (of(from.saturating_sub(1)), of(from))
        } else {
            (of(from), of(to - 1))
        }
    }

    fn why_not(&self, said: (usize, usize), new: (usize, usize)) -> RejectReason {
        let words = || {
            self.said[said.0..said.1]
                .iter()
                .chain(&self.new[new.0..new.1])
        };
        if words().any(Word::has_digit) {
            RejectReason::ChangedNumbers
        } else if words().any(|word| denies(&word.key)) {
            RejectReason::ChangedNegation
        } else if new.0 == new.1 {
            RejectReason::DroppedContent
        } else {
            RejectReason::AddedContent
        }
    }

    /// Whether what was said explains a change, and what stands there then.
    fn explain(&self, said: (usize, usize), new: (usize, usize)) -> Option<Stands> {
        if self.said[said.0..said.1].iter().any(|word| word.quoted) {
            return None;
        }
        if new.0 == new.1 {
            return self.one_copy_may_go(said).then_some(None);
        }
        if said.0 == said.1 {
            return None;
        }
        if let Some(stands) = self.same_thing(said, new) {
            return Some(stands);
        }
        // Filler or a dropped start beside words that are only written in another way.
        (said.0 + 1..said.1).find_map(|at| {
            let after = self
                .same_thing((at, said.1), new)
                .filter(|_| self.may_go(said.0, at));
            after.or_else(|| {
                self.same_thing((said.0, at), new)
                    .filter(|_| self.may_go(at, said.1))
            })
        })
    }

    /// Both say the same, letter for letter or as a figure, a name or a short form.
    fn same_thing(&self, said: (usize, usize), new: (usize, usize)) -> Option<Stands> {
        let (ours, theirs) = (&self.said[said.0..said.1], &self.new[new.0..new.1]);
        if is_an_address(ours, theirs) || same_letters(ours, theirs) {
            return Some(None);
        }
        if self.is_a_time(said, theirs) {
            return Some(None);
        }
        if let Some(value) = value_of(ours).filter(|value| value_of(theirs).as_ref() == Some(value))
        {
            // Figures the rules wrote, or left as words, stay. "A hundred" becomes "100".
            let digits = value.bytes().filter(u8::is_ascii_digit).count();
            let keeps = ours.iter().any(Word::has_digit) || digits < 3;
            return Some(keeps.then_some(said));
        }
        if short_forms(ours) == short_forms(theirs) {
            return Some(Some(said));
        }
        self.is_a_name(ours, theirs).then_some(None)
    }

    /// A word the user taught or the window shows, for words that sound like it.
    fn is_a_name(&self, ours: &[Word<'_>], theirs: &[Word<'_>]) -> bool {
        let text: Vec<&str> = theirs.iter().map(|word| word.core).collect();
        let text = text.join(" ");
        if ours
            .iter()
            .any(|word| word.has_digit() || denies(&word.key))
            || !self.names.iter().any(|name| name.trim() == text)
        {
            return false;
        }
        let (a, b) = (
            ascii_letters_lower(&letters(ours)),
            ascii_letters_lower(&letters(theirs)),
        );
        let (a, b) = (a.as_bytes(), b.as_bytes());
        // "Ask Jonah" with a Jonas in the window: somebody else, as in "Leo and Lea".
        let ordinary = ours.iter().all(|word| is_common_english_word(&word.key));
        let somebody = ours.iter().any(is_capitalized);
        let said_too = theirs
            .iter()
            .any(|name| self.said.iter().any(|word| word.key == name.key));
        let most = a.len().max(b.len());
        most >= 3
            && !said_too
            && (phonetic_code(a, true) == phonetic_code(b, true)
                || (!ordinary && !somebody && damerau_levenshtein(a, b) * 3 <= most))
    }

    /// "At 7 30" as "at 7:30": a time only where the words around say so, for "four eighteen
    /// Willow Street" is an address and "the bill came to 7 30" an amount.
    fn is_a_time(&self, (from, to): (usize, usize), theirs: &[Word<'_>]) -> bool {
        const BEFORE: &[&str] = &["at", "by", "until", "till", "til", "before", "after"];
        const AFTER: &[&str] = &["am", "pm", "a.m", "p.m", "tonight", "today", "tomorrow"];
        let [their] = theirs else {
            return false;
        };
        let Some((hour, minute)) = their.key.split_once(':') else {
            return false;
        };
        let near = |at: Option<usize>, words: &[&str]| {
            at.and_then(|at| self.said.get(at))
                .is_some_and(|word| words.contains(&word.key.as_str()))
        };
        let ends = to == self.said.len()
            || !self.said[to - 1].tail.is_empty()
            || self.said[to].sentence != self.said[to - 1].sentence;
        let here = self.said.get(from).map(|word| word.sentence);
        let sentence = || self.said.iter().filter(|word| Some(word.sentence) == here);
        let amount = || sentence().any(|word| AMOUNTS.contains(&word.key.as_str()));
        let other_time = || {
            sentence().any(|word| {
                DAYS.contains(&word.key.as_str())
                    || (word.key.contains(':') && word.has_digit())
                    || matches!(word.key.as_str(), "am" | "pm" | "a.m" | "p.m" | "o'clock")
            })
        };
        let evidence = near(Some(to), AFTER)
            || (ends && near(from.checked_sub(1), BEFORE) && !amount())
            || (ends && near(from.checked_sub(1), &["to"]) && !amount() && other_time());
        let spoken: Vec<&str> = self.said[from..to].iter().map(|w| w.key.as_str()).collect();
        let is = |words: &[&str], figure: &str| {
            words.join(" ") == figure
                || spoken_number(words).is_some_and(|n| format!("{n}") == figure)
                || matches!(words, ["o" | "oh", digit] if spoken_number(&[digit])
                    .is_some_and(|n| n < 10 && format!("0{n}") == figure))
        };
        let split = match spoken.as_slice() {
            // "It stopped at 4.20" may be an amount.
            [one] => near(Some(to), AFTER) && one.split_once('.') == Some((hour, minute)),
            [first, rest @ ..] => is(&[first], hour) && is(rest, minute),
            [] => false,
        };
        evidence
            && split
            && minute.len() == 2
            && hour.parse().is_ok_and(|h: u32| (1..=24).contains(&h))
            && minute.parse().is_ok_and(|m: u32| m < 60)
    }

    /// The words from `from` to `to` are filler, were said again, or were taken back.
    fn may_go(&self, from: usize, to: usize) -> bool {
        self.is_filler(from, to)
            || self.said_again(from, to)
            || self.taken_back(from, to, self.said[to..].iter())
    }

    fn is_filler(&self, from: usize, to: usize) -> bool {
        // Of two copies either may be the one that is missing.
        let twice = from > 0 && self.said[from - 1].key == self.said[to - 1].key;
        let (first, last) = self.sentences_of((from, to));
        if first != last || twice || self.starts_the_same(from, to) {
            return false;
        }
        // "What I didn't like" is the verb, and "it takes like an hour" says about how long.
        let like = (from..to).any(|at| {
            let word = |at: usize| self.said.get(at).map_or("", |w| w.key.as_str());
            let before = word(at.max(1) - 1);
            let about =
                matches!(word(at + 1), "a" | "an") && ABOUT_HOW_MUCH.contains(&word(at + 2));
            word(at) == "like" && (about || denies(before) || ASKS_WITH.contains(&before))
        });
        let text = self.sentences[first].text;
        !like && may_all_go(text, self.said[from].span.0, self.said[to - 1].span.1)
    }

    /// What follows the words from `from` to `to` opens as they do.
    fn starts_the_same(&self, from: usize, to: usize) -> bool {
        let first = |at: usize| {
            let word = self.said.get(at)?;
            expanded_words(&word.key).into_iter().next()
        };
        first(from) == first(to)
    }

    /// The words from `from` to `to` start as the ones behind them do, and yet both count.
    fn is_meant_twice(&self, from: usize, to: usize) -> bool {
        let words = without_asides(&self.keys(from, to));
        let Some(last) = words.last() else {
            return false;
        };
        // "It's possible, it's not possible in a day".
        let after = expanded_words(&self.keys(to, to + words.len() + 4).join(" "));
        let dropped = expanded_words(&words.join(" "));
        let new_no = after
            .iter()
            .any(|word| denies(word) && !dropped.contains(word));
        // "Do you like him like him?"
        let end = to + words.len();
        let ends = self.keys(to, end) == words
            && self.said.get(end).map(|w| w.sentence) != Some(self.said[to].sentence);
        // "Waited and waited and waited".
        let joins = matches!(*last, "and" | "or" | "but" | "so" | "then");
        // "You and you and you, come here".
        let one_more =
            matches!(words[0], "and" | "or") && from > 0 && self.said[from - 1].key == *last;
        // "Ask Ann and Ben. Ann knows the way and Ben the time."
        let ended = self.said[from..to].iter().any(|w| ends_a_sentence(w.tail));
        self.grammar_says_it_twice(from, to)
            || self.is_denied(from)
            || new_no
            || ends
            || joins
            || one_more
            || (ended && !self.said[from].opens)
            || words[1..].contains(&words[0])
    }

    /// "New York, New York", "four four, four four, two", "one egg, one egg yolk", "the bus, the
    /// other bus": a name, a number or a thing, whole as it stands.
    fn is_a_thing(&self, from: usize, to: usize) -> bool {
        let words = &self.said[from..to];
        let number = |word: &Word<'_>| word.has_digit() || figure(&word.key).is_some();
        let named = words
            .iter()
            .all(|word| number(word) || is_capitalized(word));
        let opens = number(&words[0]) || A_THING.contains(&words[0].key.as_str());
        let last = &words[words.len() - 1];
        named || (opens && !last.tail.is_empty() && !NEVER_LAST.contains(&last.key.as_str()))
    }

    /// "What he does he does well", "if I win I win big": both times are needed.
    fn grammar_says_it_twice(&self, from: usize, to: usize) -> bool {
        const BEFORE: &[&str] = &[
            "what",
            "whatever",
            "who",
            "whoever",
            "whom",
            "which",
            "whichever",
            "where",
            "wherever",
            "when",
            "whenever",
            "how",
            "however",
            "why",
            "whether",
            "that",
            "if",
            "as",
            "than",
            "all",
            "everything",
            "anything",
            "way",
            "day",
            "time",
            "because",
            "once",
            "unless",
            "until",
            "while",
            "before",
            "after",
            "since",
        ];
        let before = from.saturating_sub(to - from + 1);
        self.said[before..from]
            .iter()
            .any(|w| w.sentence == self.said[from].sentence && BEFORE.contains(&&*w.key))
    }

    /// Of "I keep, I keep seeing" the second "I keep" may be the one that is missing: then the
    /// words before it are the same, and the first one can go in its place.
    fn one_copy_may_go(&self, (from, to): (usize, usize)) -> bool {
        self.may_go(from, to)
            || self
                .each_copy(from, to)
                .any(|(from, to)| self.may_go(from, to))
    }

    /// The other places where the same number of words can go and leave the same text.
    fn each_copy(&self, from: usize, to: usize) -> impl Iterator<Item = (usize, usize)> {
        let key = |at: usize| self.said[at].key.as_str();
        let earlier = (1..=from).take_while(move |n| key(from - n) == key(to - n));
        let later =
            (1..=self.said.len() - to).take_while(move |n| key(from + n - 1) == key(to + n - 1));
        earlier
            .map(move |n| (from - n, to - n))
            .chain(later.map(move |n| (from + n, to + n)))
    }

    fn keys(&self, from: usize, to: usize) -> Vec<&str> {
        let to = to.min(self.said.len());
        self.said[from.min(to)..to]
            .iter()
            .map(|w| w.key.as_str())
            .collect()
    }

    /// "It feels a bit, how do I say this? It feels a bit cheap": a start that was dropped, and
    /// what follows opens the same way and holds every word of it.
    fn said_again(&self, from: usize, to: usize) -> bool {
        if to - from > MOST_DROPPED
            || to == self.said.len()
            || !self.starts_the_same(from, to)
            || self.is_a_thing(from, to)
            || self
                .each_copy(from, to)
                .any(|(from, to)| self.is_a_thing(from, to))
            || self.is_meant_twice(from, to)
        {
            return false;
        }
        let all = self.keys(from, to);
        let subject = |word: &&str| SUBJECTS.contains(word);
        let before = from.checked_sub(1).map(|at| &self.said[at]);
        let starts = self.said[from].opens || before.is_some_and(|word| !word.tail.is_empty());
        if let [first, subjects @ ..] = all.as_slice()
            && *first == self.said[to].key
            && !subjects.is_empty()
            && subjects.iter().all(subject)
        {
            // "Could you, could someone", but "he did, she did too".
            let joined = before.is_some_and(|w| matches!(&*w.key, "and" | "but" | "or" | "so"));
            let asks = ASKS_WITH.contains(first) && (starts || joined);
            // "The baker just, they just sent".
            let just = *first == "just"
                && !self.said[from].tail.is_empty()
                && before.is_some_and(|word| !subject(&&*word.key));
            if asks || just {
                return true;
            }
        }
        let words = without_asides(&all);
        if words.is_empty() {
            return false;
        }
        if let [word] = words.as_slice() {
            // The rules cut a word said twice. One they left is meant: "Walla Walla", "what he
            // does does not matter". "The, you know, the" and "I kind of, I wanted" are starts.
            return all.len() > 1
                && *word == self.said[to].key
                && (NEVER_LAST.contains(word) || (starts && subject(word)));
        }
        let after = expanded_words(&self.keys(to, to + words.len() + 4).join(" "));
        let words = expanded_words(&words.join(" "));
        // "Year after year, day after day" is no start that was dropped.
        let paused = self.said[from..to].iter().any(|w| !w.tail.is_empty());
        if after.first() != words.first() || (!paused && !after.starts_with(&words)) {
            return false;
        }
        let mut rest = after.iter();
        words.iter().all(|word| {
            rest.any(|again| {
                again == word
                    || (!denies(word)
                        && figure(word).is_none()
                        && word_stem(again) == word_stem(word))
            })
        })
    }

    /// "Tuesday the 14th, no wait, Wednesday the 15th": what stands before words that take it
    /// back, those words, and nothing else that the speaker did not say again. What follows,
    /// `after`, runs like the old words: each one is the same or a number, a day or a name for
    /// one.
    fn taken_back<'w>(
        &'w self,
        from: usize,
        to: usize,
        after: impl Iterator<Item = &'w Word<'w>> + Clone,
    ) -> bool {
        let words = self.keys(from, to);
        if words.iter().any(|word| denies(word) && *word != "no") || self.is_denied(from) {
            return false;
        }
        (1..words.len()).any(|at| {
            let Some(cue) = self.cue_len(from + at, to) else {
                return false;
            };
            let (old, between) = (&self.said[from..from + at], &words[at + cue..]);
            if old.len() > MOST_DROPPED
                || between.len() > MOST_BETWEEN
                // "Sorry, Rosa, sorry, Karl" speaks to both.
                || self.said[from.saturating_sub(1)..from + at]
                    .iter()
                    .any(|w| w.key == words[at])
                || old.iter().any(|w| w.key == "no")
            {
                return false;
            }
            // "Is it Monday? No, Tuesday." asks and answers.
            let asked = old.iter().any(|w| w.tail.contains('?'));
            let before = self.keys(from.saturating_sub(6), from);
            let leads = |word: &&str| LEADS_TO_IT.contains(word) || words[..at].contains(word);
            // "Starting at 9, sorry, starting at 10", but in "two cups and three plates, no, two
            // plates" the second "two" is what is meant.
            let own = between.iter().take_while(|word| leads(word)).count();
            let leads_again = before.ends_with(between) || before.ends_with(&between[own..]);
            // "From Monday to Friday, no, Monday to Thursday": the new version starts further back.
            let to = |word: Option<&str>| matches!(word, Some("to" | "until" | "till"));
            let next = after.clone().nth(old.len()).map(|word| word.key.as_str());
            let half = to(before.last().copied()) && to(next);
            // "Six thirty, no, seven", "Gate B, no, Gate D": what goes started a word earlier.
            let longer = from
                .checked_sub(1)
                .map(|at| &self.said[at])
                .filter(|word| word.tail.is_empty())
                .zip(after.clone().next())
                .is_some_and(|(before, new)| before.key == new.key || same_kind(before, new));
            let mut new = after.clone();
            let alike = old.iter().all(|old| {
                new.next()
                    .is_some_and(|new| old.key == new.key || same_kind(old, new))
            });
            let same = old.iter().zip(after.clone()).all(|(a, b)| a.key == b.key);
            let ends = after.clone().nth(old.len() - 1);
            let goes_on = ends.is_some_and(|word| word.tail.is_empty());
            !asked
                && alike
                && !half
                && !longer
                && (leads_again || between.iter().all(leads))
                && self.only_corrects(old, same, after.clone().skip(old.len()))
                && (!goes_on || ends_what_it_began(after.clone().skip(old.len())))
        })
    }

    /// After words that stand for `old`, or are the `same`, nothing comes that says something
    /// else: "Monday, actually Tuesday too", "Thanks Ann. Sorry, Ben is late", "set it to 5
    /// minutes, actually 5 minutes is too long".
    fn only_corrects<'w>(
        &self,
        old: &[Word<'_>],
        same: bool,
        rest: impl Iterator<Item = &'w Word<'w>>,
    ) -> bool {
        const ADDS: &[&str] = &[
            "too", "also", "well", "both", "more", "another", "either", "extra",
        ];
        let rest: Vec<&str> = rest
            .take_while(|word| !word.opens)
            .map(|word| word.key.as_str())
            .collect();
        if same && old[0].opens {
            return true;
        }
        let other_sentence = old.iter().any(|w| ends_a_sentence(w.tail));
        let first = rest.first().is_some_and(|word| ASKS_WITH.contains(word));
        // "Invite Anna, no, Bob and Carla": Anna may still come.
        let one_more = !same
            && old.last().is_some_and(is_capitalized)
            && rest
                .first()
                .is_some_and(|word| matches!(*word, "and" | "or"));
        !(other_sentence && !rest.is_empty())
            && !first
            && !one_more
            && !rest.iter().take(3).any(|word| ADDS.contains(word))
    }

    /// Before the word at `at` its sentence says "not": "not to milk, sorry, to milk and nuts"
    /// would say the opposite without the words in the middle.
    fn is_denied(&self, at: usize) -> bool {
        let opens = (0..=at).rev().find(|&k| self.said[k].opens).unwrap_or(0);
        self.said[opens..at].iter().any(|word| denies(&word.key))
    }

    /// How many words from `at` on take back what stands before them, up to `to` at most.
    fn cue_len(&self, at: usize, to: usize) -> Option<usize> {
        let words = self.keys(at, to);
        let cue = CUES.iter().find(|cue| words.starts_with(cue))?;
        // "Rosa said no, Karl said yes", "Rosa can wait, Karl can not".
        let before = &self.said[at - 1];
        let set_off =
            !before.tail.is_empty() || matches!(&*before.key, "and" | "but" | "the" | "a");
        if !set_off && **cue != ["or", "rather"] {
            return None;
        }
        let last = &self.said[at + cue.len() - 1];
        // "The tent, no. The cabin, yes."
        if **cue == ["no"] && ends_a_sentence(last.tail) {
            return None;
        }
        let waits = last.key == "wait" && last.tail.is_empty() && self.is_waited(at + cue.len());
        (!waits).then_some(cue.len())
    }

    /// What follows says where or how long to wait: "No, wait at the mill."
    fn is_waited(&self, at: usize) -> bool {
        const TIMES: &[&str] = &["second", "minute", "hour", "day", "week", "month", "year"];
        let word = |at: usize| self.said.get(at).map_or("", |w| w.key.as_str());
        WAIT_FOR.contains(&word(at)) || TIMES.contains(&word(at + 1).trim_end_matches('s'))
    }

    /// "15 seconds, actually make it 20" as "20 seconds": a word that is changed, and the
    /// correction behind it that is gone. Pairs of changes that explain each other.
    fn corrected_later(&self, changes: &[Change]) -> Vec<(usize, usize)> {
        changes
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| {
                let (old, cue) = (&pair[0], &pair[1]);
                // "20 seconds" out of "15 seconds, actually make it 20".
                let old_words = self.keys(old.said.0, old.said.1);
                let said_before = |word: &Word<'_>| old_words.contains(&word.key.as_str());
                if old.new.0 == old.new.1 && cue.said.0 == cue.said.1 {
                    let near = cue.said.0 - old.said.1 <= 3;
                    let moved = &self.new[cue.new.0..cue.new.1];
                    let after = self.said[old.said.1..cue.said.0]
                        .iter()
                        .chain(moved)
                        .chain(&self.said[cue.said.0..]);
                    return near
                        && moved.iter().all(said_before)
                        && self.taken_back(old.said.0, old.said.1, after);
                }
                let words = self.keys(cue.said.0, cue.said.1);
                let (was, is) = (
                    self.keys(old.said.0, old.said.1),
                    &self.new[old.new.0..old.new.1],
                );
                if cue.said.0 == cue.said.1 || was.is_empty() || self.is_denied(old.said.0) {
                    return false;
                }
                let Some(taken) = self.cue_len(cue.said.0, cue.said.1) else {
                    return false;
                };
                let rest = &words[taken..];
                let near = cue.said.0 - old.said.1 <= MOST_BETWEEN;
                let one_kind = matches!((&self.said[old.said.0..old.said.1], is), ([a], [b]) if same_kind(a, b))
                    || denied_word(rest).is_some_and(|word| was.contains(&word));
                // "It was 5 before. Actually it is 6."
                let clause = self.keys(old.said.0.saturating_sub(6), cue.said.0);
                let past = |words: &[&str]| words.iter().any(|w| matches!(*w, "was" | "were"));
                let present = |words: &[&str]| {
                    words
                        .iter()
                        .any(|w| matches!(*w, "is" | "are" | "it's" | "that's"))
                };
                let two_times = (past(&clause) && present(rest)) || (present(&clause) && past(rest));
                let ends = cue.said.1 == self.said.len()
                    || !self.said[cue.said.1 - 1].tail.is_empty();
                let named = |word: &&str| {
                    LEADS_TO_IT.contains(word)
                        || *word == "not"
                        || was.contains(word)
                        || is.iter().any(|new| new.key == *word)
                        || self.keys(old.said.0.saturating_sub(4), cue.said.0).contains(word)
                };
                cue.new.0 == cue.new.1
                    && !is.is_empty()
                    && near
                    && ends
                    && !two_times
                    && one_kind
                    && is.iter().all(|new| rest.contains(&new.key.as_str()))
                    && rest.iter().all(named)
            })
            .map(|(at, _)| (at, at + 1))
            .collect()
    }

    /// What each sentence becomes: `None` when it stays, an empty text when it goes.
    fn write(&self, judged: &mut Judged) -> Vec<Option<String>> {
        // A sentence that is refused for its marks can take others with it.
        loop {
            let texts: Vec<String> = (0..self.sentences.len())
                .map(|at| self.sentence(at, judged))
                .collect();
            let wrong = (0..texts.len()).find_map(|at| {
                let reason = (!judged.refused[at])
                    .then(|| self.marks_changed(at, &texts, &judged.refused))
                    .flatten()?;
                Some((at, reason))
            });
            if let Some((at, reason)) = wrong {
                judged.refuse(at, at, reason);
                continue;
            }
            return texts
                .into_iter()
                .enumerate()
                .map(|(at, text)| {
                    (!judged.refused[at])
                        .then(|| self.fit(at, text, &judged.refused))
                        .filter(|text| text != self.sentences[at].text)
                })
                .collect();
        }
    }

    /// The model's words for the sentence at `at`.
    fn sentence(&self, at: usize, judged: &Judged) -> String {
        let mut out = String::new();
        let mut change = judged.changes.iter().peekable();
        for (k, word) in self.new.iter().enumerate() {
            while change.next_if(|c| c.new.1 <= k).is_some() {}
            if judged.sentence[k] != at {
                continue;
            }
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            let ours = judged.copies[k].map(|i| &self.said[i]);
            if let Some(ours) = ours.filter(|ours| ours.quoted) {
                // What stands in quotes stays as it was said.
                out.extend([ours.lead, ours.core, ours.tail]);
                continue;
            }
            out.push_str(word.lead);
            let kept = change
                .peek()
                .filter(|c| c.new.0 <= k)
                .and_then(|c| Some((c, c.keeps?)));
            if let Some((change, (from, to))) = kept {
                if k == change.new.0 {
                    let cores: Vec<&str> = self.said[from..to].iter().map(|w| w.core).collect();
                    out.push_str(&cores.join(" "));
                }
                if k + 1 == change.new.1 {
                    out.push_str(word.tail);
                }
                continue;
            }
            out.push_str(ours.map_or(word.core, |ours| spelled(ours, word)));
            let keeps = ours.filter(|ours| match (ours.tail, word.tail) {
                ("", ",") => {
                    let i = judged.copies[k].unwrap_or_default();
                    self.comma_says_something(i) || self.calls_somebody(i)
                }
                (",", "") => {
                    // "Let's eat, Leo": a pause that was heard, with nothing gone behind it.
                    let next = |copy: Option<usize>| copy.map(|i| i + 1);
                    judged.copies.get(k + 1).copied().flatten() == next(judged.copies[k])
                }
                _ => false,
            });
            out.push_str(keeps.map_or(word.tail, |ours| ours.tail));
        }
        out.trim_end().to_owned()
    }

    /// "I don't know, Leo" speaks to him and "I don't know Leo" about him.
    fn calls_somebody(&self, at: usize) -> bool {
        self.said
            .get(at + 1)
            .is_some_and(|next| !next.opens && is_capitalized(next))
    }

    /// With a comma "actually read it" and "clearly mark the box" say something else, and so do
    /// "no dogs" and "however you do it".
    fn comma_says_something(&self, at: usize) -> bool {
        let word = &self.said[at];
        let next = self.said.get(at + 1).map_or("", |next| next.key.as_str());
        if word.key == "no" {
            return !SUBJECTS.contains(&next);
        }
        let opens_a_clause = has_a_subject(&[next.to_owned()]);
        let says_how = word.key.ends_with("ly") || matches!(&*word.key, "still" | "just" | "even");
        word.opens
            && (matches!(&*word.key, "however" | "now" | "once") || (says_how && !opens_a_clause))
    }

    /// Marks the speaker did not ask for, or a question that is none now.
    fn marks_changed(&self, at: usize, texts: &[String], refused: &[bool]) -> Option<RejectReason> {
        let (said, wrote) = (self.sentences[at].text, texts[at].as_str());
        if wrote.is_empty() {
            return None;
        }
        let count = |text: &str, marks: &[char]| text.matches(marks).count();
        const KEPT: &[&[char]] = &[&['"', '“', '”'], &['`'], &['(', ')', '[', ']', '{', '}']];
        const NOT_ADDED: &[&[char]] = &[&['—', '–'], &['!'], &[';'], &['*', '|', '<', '>'], &['…']];
        if KEPT
            .iter()
            .any(|marks| count(said, marks) != count(wrote, marks))
            || NOT_ADDED
                .iter()
                .any(|marks| count(said, marks) < count(wrote, marks))
        {
            return Some(RejectReason::AddedMarkup);
        }
        let (asked, asks) = (said.contains('?'), wrote.contains('?'));
        // "Can you get milk? And bread?" may be one question now.
        let goes_on = !wrote.ends_with(['.', '?', '!'])
            && texts.get(at + 1).is_some_and(|next| next.contains('?'))
            && !refused[at + 1];
        if asked && !asks && !goes_on {
            return Some(RejectReason::AnsweredInput);
        }
        (asks && !asked && !opens_a_question(&lower_words(wrote)))
            .then_some(RejectReason::ChangedLiteral)
    }

    /// `text` between sentences that may have stayed as they were.
    fn fit(&self, at: usize, text: String, refused: &[bool]) -> String {
        if text.is_empty() {
            return text;
        }
        const ENDS: &[char] = &['.', '?', '!', '…', ':'];
        let said = self.sentences[at].text;
        let opens = said.chars().find(|c| c.is_alphanumeric());
        let mut text = if opens.is_some_and(char::is_uppercase) && (at == 0 || refused[at - 1]) {
            capitalized(&text)
        } else {
            text
        };
        let last = at + 1 == self.sentences.len();
        if last && !said.ends_with(ENDS) {
            // A piece that ends inside a sentence, or a text the rules end without a mark.
            text.truncate(text.trim_end_matches(['.', ',']).len());
            if said.ends_with(',') {
                text.push(',');
            }
        } else if (last || refused[at + 1]) && !text.ends_with(ENDS) {
            text.truncate(text.trim_end_matches(',').len());
            text.push(
                said.chars()
                    .last()
                    .filter(|c| ENDS.contains(c))
                    .unwrap_or('.'),
            );
        }
        text
    }
}

/// Words that no phrase ends with, so what stands before their second time was dropped.
const NEVER_LAST: &[&str] = &[
    "the", "a", "an", "my", "your", "our", "their", "and", "but", "or", "because",
];

/// Words that open the name of a thing.
const A_THING: &[&str] = &[
    "the", "a", "an", "my", "your", "his", "her", "its", "our", "their", "this", "that", "these",
    "those", "some", "every", "each", "no",
];

const ABOUT_HOW_MUCH: &[&str] = &[
    "second",
    "minute",
    "hour",
    "day",
    "week",
    "month",
    "year",
    "couple",
    "few",
    "dozen",
    "hundred",
    "thousand",
    "million",
    "half",
    "quarter",
    "third",
    "mile",
    "kilometer",
];

const ASKS_WITH: &[&str] = &[
    "are", "can", "could", "did", "do", "does", "has", "have", "is", "should", "was", "were",
    "will", "would",
];

/// Where a sentence with one of these has "7 30", it may be an amount.
const AMOUNTS: &[&str] = &[
    "bid", "bill", "bought", "buy", "cost", "costs", "each", "paid", "pay", "price", "priced",
    "prices", "rate", "ratio", "rose", "score", "sell", "sells", "sold", "total", "valued",
    "worth",
];

/// What stands behind "wait" when it means to wait: "no, wait at the mill".
const WAIT_FOR: &[&str] = &[
    "a",
    "about",
    "after",
    "an",
    "and",
    "another",
    "around",
    "at",
    "because",
    "before",
    "behind",
    "beside",
    "by",
    "downstairs",
    "for",
    "here",
    "if",
    "in",
    "inside",
    "just",
    "near",
    "next",
    "on",
    "out",
    "outside",
    "over",
    "there",
    "til",
    "till",
    "to",
    "under",
    "until",
    "up",
    "upstairs",
    "while",
    "with",
    "your",
];

const SUBJECTS: &[&str] = &["i", "you", "we", "they", "he", "she", "it"];

/// Words that stand between taking something back and saying it anew, and mean nothing there.
const LEADS_TO_IT: &[&str] = &[
    "a", "an", "be", "i", "is", "it", "it's", "make", "mean", "meant", "should", "that", "that's",
    "the", "to", "was", "were",
];

/// What takes back the words before it. The longest first.
const CUES: &[&[&str]] = &[
    &["what", "i", "mean", "is"],
    &["actually", "no", "wait"],
    &["no", "wait"],
    &["wait", "no"],
    &["no", "sorry"],
    &["sorry", "no"],
    &["oh", "wait"],
    &["scratch", "that"],
    &["strike", "that"],
    &["or", "rather"],
    &["actually", "no"],
    &["no", "actually"],
    &["i", "meant"],
    &["i", "mean"],
    &["make", "that"],
    &["sorry"],
    &["wait"],
    &["actually"],
    &["no"],
];

/// The word behind "not" in "actually not the red one, the blue one".
fn denied_word<'a>(words: &[&'a str]) -> Option<&'a str> {
    let mut words = words.iter().skip_while(|word| **word != "not").skip(1);
    words
        .find(|word| !matches!(**word, "a" | "an" | "the"))
        .copied()
}

/// `words` without what a speaker says while looking for words.
fn without_asides<'a>(words: &[&'a str]) -> Vec<&'a str> {
    const ASIDES: &[&[&str]] = &[
        &["how", "do", "i", "say", "this"],
        &["how", "do", "i", "say", "it"],
        &["how", "should", "i", "say"],
        &["what's", "it", "called"],
        &["what's", "the", "word"],
        &["you", "know"],
        &["i", "mean"],
        &["kind", "of"],
        &["sort", "of"],
        &["um"],
        &["uh"],
        &["er"],
        &["hmm"],
        &["like"],
        &["just"],
    ];
    let mut out = Vec::new();
    let mut at = 0;
    while at < words.len() {
        match ASIDES.iter().find(|aside| words[at..].starts_with(aside)) {
            Some(aside) => at += aside.len(),
            None => {
                out.push(words[at]);
                at += 1;
            }
        }
    }
    out
}

/// The words up to the next pause belong to the version that was just said: "6 chairs", "Wednesday
/// at noon". With a verb they are a clause of their own: "I asked Ana, no, Mia asked her".
fn ends_what_it_began<'w>(rest: impl Iterator<Item = &'w Word<'w>>) -> bool {
    let mut paused = false;
    let run: Vec<&str> = rest
        .take_while(|word| !std::mem::replace(&mut paused, !word.tail.is_empty()))
        .map(|word| word.key.as_str())
        .collect();
    let first = run.first().copied().unwrap_or_default();
    let acts = |word: &&str| {
        let verb = word.strip_suffix('s').unwrap_or(word);
        is_auxiliary(word)
            || opens_with_a_verb(verb, Some("the"))
            || (word.len() > 4 && word.ends_with("ed"))
    };
    let joined = matches!(
        first,
        "and" | "or" | "with" | "in" | "at" | "on" | "for" | "from" | "to"
    );
    let counts = figure(first).is_some() || first.starts_with(|c: char| c.is_ascii_digit());
    run.is_empty() || ((joined || counts || run.len() == 1) && !run.iter().any(acts))
}

fn denies(word: &str) -> bool {
    NEGATION_WORDS.contains(&word) || word.ends_with("n't") || word == "cannot"
}

const DAYS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "today",
    "tomorrow",
    "tonight",
];
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Both are numbers, days, months or names, so that one can stand for the other.
fn same_kind(a: &Word<'_>, b: &Word<'_>) -> bool {
    let number = |word: &Word<'_>| word.has_digit() || figure(&word.key).is_some();
    let one_of = |list: &[&str]| list.contains(&a.key.as_str()) && list.contains(&b.key.as_str());
    let name = |word: &Word<'_>| {
        !word.opens
            && is_capitalized(word)
            && !DAYS.contains(&word.key.as_str())
            && !MONTHS.contains(&word.key.as_str())
    };
    (number(a) && number(b)) || one_of(DAYS) || one_of(MONTHS) || (name(a) && name(b))
}

fn is_capitalized(word: &Word<'_>) -> bool {
    word.core.starts_with(char::is_uppercase) && !word.key.starts_with("i'") && word.key != "i"
}

fn figure(word: &str) -> Option<u32> {
    let known = (0..=20).chain((30..=90).step_by(10));
    known
        .into_iter()
        .find(|&n| small_number_word(n) == Some(word))
}

/// "Seven", "forty two", "a hundred", "12".
fn spoken_number(words: &[&str]) -> Option<u32> {
    match words {
        [word] => figure(word).or_else(|| word.parse().ok()),
        [tens, ones] => {
            let small = figure(ones).filter(|n| (1..10).contains(n));
            if let (Some(tens), Some(ones)) =
                (figure(tens).filter(|n| (20..100).contains(n)), small)
            {
                return Some(tens + ones);
            }
            let scale = match *ones {
                "hundred" => 100,
                "thousand" => 1000,
                _ => return None,
            };
            let count = if *tens == "a" {
                1
            } else {
                spoken_number(&[tens])?
            };
            count.checked_mul(scale)
        }
        _ => None,
    }
}

/// What a figure or number words say, with the coin or the percent they count: "$89".
fn value_of(words: &[Word<'_>]) -> Option<String> {
    let mut keys: Vec<&str> = words.iter().flat_map(|w| w.key.split('-')).collect();
    let mut unit = match *keys.last()? {
        "dollars" | "bucks" => "$",
        "euros" => "€",
        "pounds" => "£",
        "percent" => "%",
        _ => "",
    };
    if !unit.is_empty() {
        keys.pop();
    }
    if let [word] = keys.as_mut_slice()
        && unit.is_empty()
        && let Some((sign, rest)) = ["$", "€", "£"]
            .iter()
            .find_map(|sign| Some((*sign, word.strip_prefix(sign)?)))
            .or_else(|| Some(("%", word.strip_suffix('%')?)))
    {
        unit = sign;
        *word = rest;
    }
    let ordinal = match keys.as_slice() {
        [word] => ORDINALS
            .iter()
            .find(|(said, written)| said == word || written == word),
        _ => None,
    };
    if let Some((_, written)) = ordinal {
        return Some((*written).to_owned());
    }
    let number = match keys.as_slice() {
        [word]
            if word.starts_with(|c: char| c.is_ascii_digit())
                && word.chars().all(|c| c.is_ascii_digit() || c == '.') =>
        {
            (*word).to_owned()
        }
        words => spoken_number(words)?.to_string(),
    };
    Some(format!("{number}{unit}"))
}

const ORDINALS: &[(&str, &str)] = &[
    ("first", "1st"),
    ("second", "2nd"),
    ("third", "3rd"),
    ("fourth", "4th"),
    ("fifth", "5th"),
    ("sixth", "6th"),
    ("seventh", "7th"),
    ("eighth", "8th"),
    ("ninth", "9th"),
    ("tenth", "10th"),
    ("eleventh", "11th"),
    ("twelfth", "12th"),
    ("thirteenth", "13th"),
    ("fourteenth", "14th"),
    ("fifteenth", "15th"),
    ("sixteenth", "16th"),
    ("seventeenth", "17th"),
    ("eighteenth", "18th"),
    ("nineteenth", "19th"),
    ("twentieth", "20th"),
    ("thirtieth", "30th"),
];

/// The words with short forms and contractions written out.
fn short_forms(words: &[Word<'_>]) -> Vec<String> {
    let long: Vec<&str> = words
        .iter()
        .map(|word| match word.key.as_str() {
            "gonna" => "going to",
            "wanna" => "want to",
            "gotta" => "got to",
            "kinda" => "kind of",
            "sorta" => "sort of",
            "lemme" => "let me",
            "gimme" => "give me",
            "ok" => "okay",
            "cause" | "'cause" | "cuz" => "because",
            "til" | "till" => "until",
            other => other,
        })
        .collect();
    expanded_words(&long.join(" "))
}

fn letters(words: &[Word<'_>]) -> String {
    let mut out = String::new();
    for word in words {
        out.extend(word.key.chars().filter(|c| c.is_alphanumeric()));
    }
    out
}

/// "Hard coded" and "hard-coded", "docker file" and "Dockerfile". Figures stay apart as they
/// were, and so do "its" and "it's".
fn same_letters(ours: &[Word<'_>], theirs: &[Word<'_>]) -> bool {
    let numbers = |words: &[Word<'_>]| -> Vec<String> {
        let part = |c: char| !(c.is_ascii_digit() || matches!(c, '.' | ':' | '/'));
        words
            .iter()
            .flat_map(|word| word.key.split(part))
            .filter(|run| run.contains(|c: char| c.is_ascii_digit()))
            .map(|run| run.trim_matches(['.', ':', '/']).to_owned())
            .collect()
    };
    let signs = |words: &[Word<'_>], sign: char| words.iter().any(|w| w.key.contains(sign));
    let apostrophes =
        |words: &[Word<'_>]| -> usize { words.iter().map(|w| w.key.matches('\'').count()).sum() };
    let new_sign = ['@', '$', '€', '£', '%', '#', '/', '\\', '_', '~']
        .iter()
        .any(|&sign| signs(theirs, sign) != signs(ours, sign));
    letters(ours) == letters(theirs)
        && numbers(ours) == numbers(theirs)
        && !new_sign
        && apostrophes(ours) == apostrophes(theirs)
        && !becomes_another_word(ours, theirs)
}

/// "A part" and "apart", "some times" and "sometimes", "may be" and "maybe", "re-signed" and
/// "resigned" have the same letters and say something else. "Make file" may become "Makefile" and
/// "docker file" one word: a name, or words nobody knows.
fn becomes_another_word(ours: &[Word<'_>], theirs: &[Word<'_>]) -> bool {
    let parts = |words: &[Word<'_>]| -> Vec<String> {
        words
            .iter()
            .flat_map(|word| word.key.split('-').map(str::to_owned))
            .collect()
    };
    let (said, wrote) = (parts(ours), parts(theirs));
    if said.len() == wrote.len() {
        return said != wrote;
    }
    let known = |word: &String| is_common_english_word(word) || is_spoken_english_word(word);
    let one_name = matches!(theirs, [one] if is_capitalized(one) && !one.opens);
    let joined = wrote.len() < said.len() && !ours.iter().any(|word| word.key.contains('-'));
    !(joined && (one_name || !said.iter().all(known)))
}

/// "Ops at northwind.io" and "ops@northwind.io".
fn is_an_address(ours: &[Word<'_>], theirs: &[Word<'_>]) -> bool {
    let [their] = theirs else {
        return false;
    };
    let spelled: String = ours
        .iter()
        .map(|word| match word.key.as_str() {
            "at" => "@",
            "dot" => ".",
            other => other,
        })
        .collect();
    their.key.matches('@').count() == 1 && ours.len() > 2 && spelled == their.key
}

/// The word both texts have, with the capitals that belong to it.
fn spelled<'a>(ours: &Word<'a>, theirs: &Word<'a>) -> &'a str {
    if ours.core == theirs.core {
        return ours.core;
    }
    let capitals = |core: &str| core.chars().skip(1).any(char::is_uppercase);
    let ordinary = is_common_english_word(&ours.key);
    // "useTheme", "API": no sentence start changes them.
    if capitals(ours.core) {
        return ours.core;
    }
    if theirs.opens {
        return if capitals(theirs.core) && ordinary {
            ours.core
        } else {
            theirs.core
        };
    }
    let was_capital = ours.core.starts_with(char::is_uppercase);
    let keeps_ours = if was_capital {
        // "And" that opens no sentence now. A name keeps its capital.
        !(ours.opens && ordinary)
    } else {
        // "Forget what I said about The".
        let small = theirs.key != "i" && is_function_stutter_word(&theirs.key);
        small || (capitals(theirs.core) && ordinary)
    };
    if keeps_ours { ours.core } else { theirs.core }
}
