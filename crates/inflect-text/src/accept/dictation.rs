//! What a model made for dictation may do to the rules' text. Such a model does more than leave
//! words out: it writes "7 30" as "7:30", takes back what was taken back and puts marks where
//! they belong. A sentence of its edit is used only when every word that changed can be explained
//! by what was said. Any other sentence stays as the rules wrote it, and so does every line break.

use super::cuts::may_all_go;
use super::own_words::line_up;
use super::prompt::{lower_words, opens_a_question, word_stem};
use super::tidy::{Sentence, capitalized, join, split_sentences};
use super::{
    ModelRewrite, NEGATION_WORDS, RejectReason, expanded_words, has_added_markup,
    has_preamble_or_meta, small_number_word,
};
use crate::common_words::is_common_english_word;
use crate::phonetic::{ascii_letters_lower, damerau_levenshtein, phonetic_code};
use crate::smart::looks_foreign;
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
    if sentences.iter().any(|sentence| !sentence.marker.is_empty()) {
        return ModelRewrite::Refused(RejectReason::ChangedListItem);
    }
    let mut said = Vec::new();
    for (at, sentence) in sentences.iter().enumerate() {
        words_of(sentence.text, at, &mut said);
    }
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
        });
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
        for (first, last, reason) in refusals {
            judged.refuse(first, last, reason);
        }
        judged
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
            let keeps = ours.iter().any(Word::has_digit) || value.len() < 3;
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
        let ordinary = ours.iter().all(|word| is_common_english_word(&word.key));
        let most = a.len().max(b.len());
        most >= 3
            && (phonetic_code(a, true) == phonetic_code(b, true)
                || (!ordinary && damerau_levenshtein(a, b) * 3 <= most))
    }

    /// "At 7 30" as "at 7:30": a time only where the words around say so, for "four eighteen
    /// Willow Street" is an address.
    fn is_a_time(&self, (from, to): (usize, usize), theirs: &[Word<'_>]) -> bool {
        const BEFORE: &[&str] = &["at", "by", "until", "till", "til", "before", "after", "to"];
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
        let evidence = near(Some(to), AFTER) || (near(from.checked_sub(1), BEFORE) && ends);
        let spoken: Vec<&str> = self.said[from..to].iter().map(|w| w.key.as_str()).collect();
        let is = |words: &[&str], figure: &str| {
            words.join(" ") == figure
                || spoken_number(words).is_some_and(|n| format!("{n}") == figure)
                || matches!(words, ["o" | "oh", digit] if spoken_number(&[digit])
                    .is_some_and(|n| n < 10 && format!("0{n}") == figure))
        };
        let split = match spoken.as_slice() {
            [one] => one.split_once('.') == Some((hour, minute)),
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
        let (first, last) = self.sentences_of((from, to));
        let one = first == last && {
            let text = self.sentences[first].text;
            may_all_go(text, self.said[from].span.0, self.said[to - 1].span.1)
        };
        one || self.said_again(from, to) || self.taken_back(from, to)
    }

    /// Of "I keep, I keep seeing" the second "I keep" may be the one that is missing: then the
    /// words before it are the same, and the first one can go in its place.
    fn one_copy_may_go(&self, (from, to): (usize, usize)) -> bool {
        let key = |at: usize| self.said[at].key.as_str();
        let earlier = (0..from)
            .rev()
            .take_while(|&at| key(at) == key(at + to - from));
        let later = (to..self.said.len()).take_while(|&at| key(at) == key(at + from - to));
        self.may_go(from, to)
            || earlier
                .into_iter()
                .any(|at| self.may_go(at, at + to - from))
            || later
                .into_iter()
                .any(|at| self.may_go(at + 1 + from - to, at + 1))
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
        if to - from > MOST_DROPPED || to == self.said.len() {
            return false;
        }
        let all = self.keys(from, to);
        // "The change is, it's due", "could you, could someone", "just, they just".
        let subject = |word: &&str| SUBJECTS.contains(word);
        let is_twice = from > 0 && self.said[from - 1].key == "is" && matches!(all[..], ["it's"]);
        if is_twice
            || (all[0] == self.said[to].key && all.len() > 1 && all[1..].iter().all(subject))
        {
            return true;
        }
        let words = without_asides(&all);
        if words.is_empty() {
            return false;
        }
        let after: Vec<String> = expanded_words(&self.keys(to, to + words.len() + 4).join(" "));
        let words = expanded_words(&words.join(" "));
        if after.first() != words.first() {
            return false;
        }
        if let [word] = words.as_slice() {
            // "Very very" and "I know that that is late" are meant.
            return to - from > 1 || !SAID_TWICE_ON_PURPOSE.contains(&word.as_str());
        }
        words.iter().all(|word| {
            after.iter().any(|again| {
                again == word
                    || (!denies(word)
                        && figure(word).is_none()
                        && word_stem(again) == word_stem(word))
            })
        })
    }

    /// "Tuesday the 14th, no wait, Wednesday the 15th": what stands before words that take it
    /// back, those words, and nothing else that the speaker did not say again.
    fn taken_back(&self, from: usize, to: usize) -> bool {
        let words = self.keys(from, to);
        if to == self.said.len() || words.iter().any(|word| denies(word) && *word != "no") {
            return false;
        }
        (1..words.len()).any(|at| {
            let Some(cue) = cue_len(&words[at..]) else {
                return false;
            };
            let (old, between) = (&words[..at], &words[at + cue..]);
            if old.len() > MOST_DROPPED || between.len() > MOST_BETWEEN || old.contains(&"no") {
                return false;
            }
            // "Is it Monday? No, Tuesday." asks and answers.
            let asked = self.said[from..from + at]
                .iter()
                .any(|w| w.tail.contains('?'));
            let before = self.keys(from.saturating_sub(6), from);
            let leads = |word: &&str| {
                LEADS_TO_IT.contains(word) || old.contains(word) || before.contains(word)
            };
            let after = &self.said[to];
            let alike = |word: &Word<'_>| word.key == after.key || same_kind(word, after);
            // The new words open as the old ones did, or stand for the last of them.
            let anchored =
                alike(&self.said[from]) || (old.len() <= 3 && alike(&self.said[from + at - 1]));
            !asked && anchored && between.iter().all(leads)
        })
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
                    return near && moved.iter().all(said_before) && self.taken_back(old.said.0, old.said.1);
                }
                let words = self.keys(cue.said.0, cue.said.1);
                let (was, is) = (
                    self.keys(old.said.0, old.said.1),
                    &self.new[old.new.0..old.new.1],
                );
                let Some(taken) = cue_len(&words) else {
                    return false;
                };
                let rest = &words[taken..];
                let near = cue.said.0 - old.said.1 <= MOST_BETWEEN;
                let one_kind = matches!((&self.said[old.said.0..old.said.1], is), ([a], [b]) if same_kind(a, b))
                    || rest.contains(&"not");
                let named = |word: &&str| {
                    LEADS_TO_IT.contains(word)
                        || *word == "not"
                        || was.contains(word)
                        || is.iter().any(|new| new.key == *word)
                        || self.keys(old.said.0.saturating_sub(4), cue.said.0).contains(word)
                };
                cue.new.0 == cue.new.1
                    && !is.is_empty()
                    && !was.is_empty()
                    && near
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
            let ours = judged.copies[k].map(|i| &self.said[i]);
            out.push_str(ours.map_or(word.core, |ours| spelled(ours, word)));
            // Whether a full stop stands inside the quotes or after them is the rules' to say.
            const QUOTES: &[char] = &['"', '“', '”'];
            let quoted = ours.filter(|w| w.tail.contains(QUOTES) && word.tail.contains(QUOTES));
            out.push_str(quoted.map_or(word.tail, |ours| ours.tail));
        }
        out.trim_end().to_owned()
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

/// Words nobody says by accident when they stand twice, and ones that grammar puts twice.
const SAID_TWICE_ON_PURPOSE: &[&str] = &[
    "again", "big", "blah", "bye", "do", "far", "go", "ha", "had", "hey", "in", "is", "long",
    "love", "many", "more", "much", "never", "no", "now", "off", "on", "out", "over", "please",
    "really", "so", "sorry", "stop", "super", "that", "thank", "thanks", "too", "up", "very",
    "wait", "way", "yeah", "yes",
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

fn cue_len(words: &[&str]) -> Option<usize> {
    CUES.iter()
        .find(|cue| words.starts_with(cue))
        .map(|cue| cue.len())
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
            && word.core.starts_with(char::is_uppercase)
            && !word.key.starts_with("i'")
            && word.key != "i"
            && !DAYS.contains(&word.key.as_str())
            && !MONTHS.contains(&word.key.as_str())
    };
    (number(a) && number(b)) || one_of(DAYS) || one_of(MONTHS) || (name(a) && name(b))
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
/// were, and "it's" is not "its" by accident.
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
    let one_word = |words: &[Word<'_>], word: &str| matches!(words, [one] if one.key == word);
    let its = (one_word(ours, "its") && one_word(theirs, "it's"))
        || (one_word(ours, "it's") && one_word(theirs, "its"));
    let may_be = ours.len() == 2 && one_word(theirs, "maybe");
    letters(ours) == letters(theirs)
        && numbers(ours) == numbers(theirs)
        && !new_sign
        && !may_be
        && (its || apostrophes(ours) == apostrophes(theirs))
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
        capitals(theirs.core) && ordinary
    };
    if keeps_ours { ours.core } else { theirs.core }
}
