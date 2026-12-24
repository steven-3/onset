//! Whether the lines a model wrote say what the speaker's lines say. Each of the speaker's lines
//! is looked for in the model's; where one lost, added or turned something, the rules' own line
//! stands for it.

use super::ask::item_text;
use super::lines::{Line, ended};
use super::words::{
    Word, exact, hard, is_empty_word, is_order, key, number_word, order_of, says, wishes, words_of,
};
use super::{LONGEST_LEAD, takes_back};
use crate::accept::{RejectReason, capitalized, lower_words, split_sentences};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// A line of the prompt under its first one.
#[derive(Debug, Clone)]
pub(super) struct Out {
    pub text: String,
    /// The speaker's lines it says.
    pub from: Vec<usize>,
    pub step: bool,
    pub by_model: bool,
}

/// What the speaker says in one go: a line, with the lines that take it back.
struct Said {
    lines: Range<usize>,
    text: String,
    /// The last of them, which holds.
    last: String,
    says: BTreeSet<String>,
    hard: BTreeSet<String>,
}

pub(super) struct Checked<'a> {
    source: &'a [Line],
    /// Every word the speaker said.
    all: BTreeSet<String>,
    all_hard: BTreeSet<String>,
    /// The same with the words that only join others.
    all_words: BTreeSet<String>,
    /// The code, paths, options and labels said, which stay as they are.
    all_exact: BTreeSet<String>,
    pub refused: Option<RejectReason>,
}

impl<'a> Checked<'a> {
    pub fn new(source: &'a [Line]) -> Self {
        Self {
            source,
            all: source.iter().flat_map(|line| says(&line.text)).collect(),
            all_hard: source.iter().flat_map(|line| hard(&line.text)).collect(),
            all_words: source
                .iter()
                .flat_map(|line| lower_words(&line.text))
                .map(|word| key(&word))
                .collect(),
            all_exact: source.iter().flat_map(|line| exact(&line.text)).collect(),
            refused: None,
        }
    }

    fn refuse(&mut self, reason: RejectReason) {
        self.refused.get_or_insert(reason);
    }

    /// A group of lines as the model wrote them.
    pub fn lines(&mut self, wrote: &str, group: Range<usize>) -> Vec<Out> {
        let lines = written(wrote);
        // One line for several of the speaker's is a paragraph.
        let lines = if lines.len() == 1 && group.len() > 1 {
            split_sentences(&lines[0])
                .iter()
                .map(|s| ended(&capitalized(s.text)))
                .collect()
        } else {
            lines
        };
        self.aligned(None, lines, group)
    }

    /// A whole prompt: its first line, when it holds, and the lines under it.
    pub fn whole(
        &mut self,
        first: &str,
        rest: &str,
        all: Range<usize>,
    ) -> (Option<String>, Vec<Out>) {
        let lead = written(first).into_iter().next().unwrap_or_default();
        let mut lines = written(rest);
        let holds = self
            .lead_holds(&lead)
            .map_err(|reason| self.refuse(reason))
            .is_ok();
        if !holds {
            // What it says of the speaker's lines may still be right.
            lines.insert(0, lead.clone());
        }
        let items = self.aligned(holds.then_some(lead.as_str()), lines, all);
        (holds.then_some(lead), items)
    }

    /// The first line, when it says what to do in the speaker's sense.
    pub fn lead(&mut self, wrote: &str) -> Option<String> {
        let lead = written(wrote).into_iter().next()?;
        match self.lead_holds(&lead) {
            Ok(()) => Some(lead),
            Err(reason) => {
                self.refuse(reason);
                None
            }
        }
    }

    /// Puts each of the speaker's lines beside the model's line that says it.
    fn aligned(&mut self, lead: Option<&str>, lines: Vec<String>, group: Range<usize>) -> Vec<Out> {
        let said = self.said(group.clone());
        let mut wrote: Vec<(String, BTreeSet<String>)> = Vec::new();
        let has_lead = lead.is_some();
        wrote.extend(lead.map(|lead| (lead.to_owned(), says(lead))));
        wrote.extend(lines.into_iter().map(|line| {
            let says = says(&line);
            (line, says)
        }));
        if wrote.is_empty() {
            self.refuse(RejectReason::Empty);
        }

        let mut often: BTreeMap<&str, f64> = BTreeMap::new();
        for word in said.iter().flat_map(|said| &said.says) {
            *often.entry(word).or_default() += 1.0;
        }
        let weight = |word: &String| 1.0 / often.get(word.as_str()).copied().unwrap_or(1.0);
        let mut from: Vec<Vec<usize>> = vec![Vec::new(); wrote.len()];
        let mut best_of = Vec::new();
        for (i, one) in said.iter().enumerate() {
            let place =
                |j: usize| (j as f64 / wrote.len() as f64 - i as f64 / said.len() as f64).abs();
            let score = |j: usize| -> f64 {
                let shared: f64 = one.says.intersection(&wrote[j].1).map(weight).sum();
                if shared == 0.0 {
                    return 0.0;
                }
                shared + if has_lead && j == 0 { 0.0 } else { 0.3 } - 0.2 * place(j)
            };
            let best = (0..wrote.len())
                .max_by(|&a, &b| score(a).total_cmp(&score(b)))
                .filter(|&j| score(j) > 0.0);
            if let Some(best) = best {
                from[best].push(i);
            }
            best_of.push(best);
        }

        let mut wrote: Vec<String> = wrote.into_iter().map(|(text, _)| text).collect();
        self.join_halves(&said, &mut wrote, &mut from, usize::from(has_lead));

        // Lines whose sources are said by the rules instead, and those sources.
        let mut wrong: BTreeSet<usize> = BTreeSet::new();
        for (j, text) in wrote.iter().enumerate().skip(usize::from(has_lead)) {
            if text.is_empty() {
                continue;
            }
            let sources: Vec<&Said> = from[j].iter().map(|&i| &said[i]).collect();
            if let Some(reason) = self.adds(text, &sources) {
                wrong.insert(j);
                self.refuse(reason);
            }
        }
        // What one line lost may stand in the next, as long as that one is used.
        let mut lost: BTreeSet<usize> = BTreeSet::new();
        loop {
            let before = (wrong.len(), lost.len());
            for (i, said) in said.iter().enumerate() {
                if best_of[i].is_some_and(|j| wrong.contains(&j)) {
                    continue;
                }
                let reason = match best_of[i] {
                    // "Okay, so that's the thing." has no words to look for.
                    None => Some(RejectReason::DroppedContent),
                    Some(best) => {
                        let near: Vec<&str> = (best.saturating_sub(1)..=best + 1)
                            .filter(|j| *j < wrote.len() && !wrong.contains(j))
                            .map(|j| wrote[j].as_str())
                            .collect();
                        loses(said, &wrote[best], &near, from[best].len())
                    }
                };
                if let Some(reason) = reason
                    && lost.insert(i)
                {
                    self.refuse(reason);
                    // The first line may say a part of it, and still holds.
                    if let Some(best) = best_of[i].filter(|&j| !(has_lead && j == 0)) {
                        wrong.insert(best);
                    }
                }
            }
            if before == (wrong.len(), lost.len()) {
                break;
            }
        }
        for &j in &wrong {
            lost.extend(&from[j]);
        }

        let mut out: Vec<(usize, Out)> = Vec::new();
        for (j, text) in wrote.iter().enumerate().skip(usize::from(has_lead)) {
            let Some(&first) = from[j].first().filter(|_| !wrong.contains(&j)) else {
                continue;
            };
            out.push((
                first,
                Out {
                    text: ended(&capitalized(text)),
                    from: from[j]
                        .iter()
                        .flat_map(|&i| said[i].lines.clone())
                        .collect(),
                    step: false,
                    by_model: true,
                },
            ));
        }
        // The rules' lines go where they were said.
        for &i in &lost {
            for at in said[i].lines.clone() {
                let line = &self.source[at];
                out.push((
                    i,
                    Out {
                        text: line.text.clone(),
                        from: vec![at],
                        step: line.step,
                        by_model: false,
                    },
                ));
            }
        }
        out.sort_by_key(|(at, out)| (*at, out.from[0]));
        out.into_iter().map(|(_, out)| out).collect()
    }

    /// The model may cut one line of the speaker's in two: "It is in src/app.rs." The half that
    /// is not beside the speaker's line goes back to the other one.
    fn join_halves(
        &mut self,
        said: &[Said],
        wrote: &mut [String],
        from: &mut [Vec<usize>],
        first: usize,
    ) {
        for j in first..wrote.len() {
            if !from[j].is_empty() {
                continue;
            }
            let half = says(&wrote[j]);
            let shared = |other: usize| {
                let sources = from.get(other).into_iter().flatten();
                sources
                    .map(|&i| said[i].says.intersection(&half).count())
                    .max()
                    .unwrap_or(0)
            };
            let before = if j > first { shared(j - 1) } else { 0 };
            let after = shared(j + 1);
            if before.max(after) == 0 {
                self.refuse(RejectReason::AddedContent);
                continue;
            }
            let text = ended(&capitalized(&std::mem::take(&mut wrote[j])));
            // Nothing new in it: it says a part of the other line again.
            let with = if before >= after { j - 1 } else { j + 1 };
            if half.is_subset(&says(&wrote[with])) && hard(&text).is_subset(&says(&wrote[with])) {
                continue;
            }
            wrote[with] = if with < j {
                format!("{} {text}", ended(&wrote[with]))
            } else {
                format!("{text} {}", capitalized(&wrote[with]))
            };
        }
    }

    /// The speaker's lines of a group, each with the lines that take it back.
    fn said(&self, group: Range<usize>) -> Vec<Said> {
        let mut out: Vec<Said> = Vec::new();
        for at in group {
            let line = &self.source[at];
            if line.topic && at == 0 {
                continue;
            }
            if takes_back(&line.text)
                && let Some(before) = out.last_mut()
            {
                // "No, 9" gives another value. "No, leave it" gives none.
                let values = if hard(&line.text).is_empty() {
                    BTreeSet::new()
                } else {
                    std::mem::replace(&mut before.hard, hard(&line.text))
                };
                before.lines.end = at + 1;
                before.text = format!("{} {}", before.text, line.text);
                before.last.clone_from(&line.text);
                before.says.retain(|word| !values.contains(word));
                before.says.extend(says(&line.text));
                continue;
            }
            out.push(Said {
                lines: at..at + 1,
                text: line.text.clone(),
                last: line.text.clone(),
                says: says(&line.text),
                hard: hard(&line.text),
            });
        }
        out
    }

    /// A path, an option or a name in code that nobody said this way. A label may get its marks.
    fn writes_other_code(&self, line: &str) -> bool {
        exact(line)
            .iter()
            .any(|piece| !piece.starts_with('"') && !self.all_exact.contains(piece))
    }

    /// What a line says that the speaker did not.
    fn adds(&self, line: &str, sources: &[&Said]) -> Option<RejectReason> {
        let words = words_of(line);
        if words.is_empty() {
            return Some(RejectReason::Empty);
        }
        if !hard(line).is_subset(&self.all_hard.union(&self.all).cloned().collect()) {
            return Some(RejectReason::AddedContent);
        }
        if self.writes_other_code(line) {
            return Some(RejectReason::ChangedLiteral);
        }
        let new: Vec<String> = says(line)
            .into_iter()
            .filter(|word| !self.all.contains(word) && !is_plain_verb(word))
            .collect();
        if !new.is_empty() {
            return Some(RejectReason::AddedContent);
        }
        let said: String = if sources.is_empty() {
            self.source
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            sources
                .iter()
                .map(|said| said.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let wrote = lower_words(line);
        let spoke = lower_words(&said);
        let has =
            |words: &[String], any: &[&str]| words.iter().any(|word| any.contains(&word.as_str()));
        const YOU: &[&str] = &["you", "your", "yours", "you're", "you'll"];
        const ME: &[&str] = &[
            "i", "me", "my", "i'm", "i'd", "i've", "i'll", "we", "us", "our", "we're",
        ];
        if (has(&wrote, YOU) && !has(&spoke, YOU)) || (has(&wrote, ME) && !has(&spoke, ME)) {
            return Some(RejectReason::ChangedActor);
        }
        if negations(line).len() > negations(&said).len()
            && !keeps_doing(&said)
            && !has(
                &spoke,
                &[
                    "stop",
                    "forget",
                    "leave",
                    "instead",
                    "only",
                    "out",
                    "wrong",
                    "now",
                    "currently",
                ],
            )
        {
            return Some(RejectReason::ChangedNegation);
        }
        // "Tell me that it is too big" may be "tell me if it is too big".
        let may_ask = [
            "if", "unless", "when", "whether", "once", "until", "or", "in", "tell", "tells", "say",
            "says", "check",
        ];
        if has(&wrote, &["if", "unless"]) && !has(&spoke, &may_ask) {
            return Some(RejectReason::ChangedCertainty);
        }
        if line.contains('?') && !said.contains('?') {
            return Some(RejectReason::AnsweredInput);
        }
        // "The search finds nothing" does not say what the speaker wants.
        let speaks_of_a_wish = |words: &[String]| {
            words.windows(2).any(|two| {
                two[0] == "i" && matches!(two[1].as_str(), "want" | "need" | "wish" | "prefer")
            }) || words
                .windows(2)
                .any(|two| two[0] == "i'd" && two[1] == "like")
        };
        if speaks_of_a_wish(&wrote) && !speaks_of_a_wish(&spoke) {
            return Some(RejectReason::AddedContent);
        }
        // "You should be able to search" is no order to be able to.
        if wrote.starts_with(&["be".to_owned(), "able".to_owned()]) {
            return Some(RejectReason::ChangedActor);
        }
        // "I click the button and nothing happens" does not ask for a click.
        let first = &wrote[0];
        if first != "don't"
            && spoke
                .windows(2)
                .any(|two| two[0] == "i" && two[1] == *first)
        {
            return Some(RejectReason::ChangedActor);
        }
        // Nothing goes on that would have to stop.
        if matches!(first.as_str(), "stop" | "avoid" | "prevent")
            && !spoke.contains(first)
            && negations(&said).is_empty()
            && !keeps_doing(&said)
        {
            return Some(RejectReason::ChangedNegation);
        }
        if let Some(reason) = turns_an_order(&said, line) {
            return Some(reason);
        }
        // What is so became an order: "The timer keeps running" and "Keep the timer running".
        if is_order(line) && !asks(&said) && !keeps_doing(&said) {
            return Some(RejectReason::ChangedCertainty);
        }
        None
    }

    /// The first line says what a question asks, or what the speaker's own first line says, or
    /// an order that came after the first one. Then the speaker's own words do better: nothing
    /// stands there twice, and no side wish comes first.
    fn takes_the_place_of_a_line(&self, lead: &str, first_ask: usize) -> bool {
        let content = |text: &str| -> BTreeSet<String> {
            says(text)
                .into_iter()
                .filter(|word| {
                    !is_plain_verb(word) && !LEAD_WORDS.iter().any(|plain| key(plain) == *word)
                })
                .collect()
        };
        let wrote = content(lead);
        let holds = |line: &Line| !wrote.is_empty() && wrote.is_subset(&content(&line.text));
        let verb = order_of(lead).map(|verb| key(&verb));
        // "The upload fails. ... Find out why it fails." names what the order points at.
        let given = verb.as_ref().is_some_and(|verb| {
            let mut asked = self.source.iter().filter(|line| asks(&line.text));
            asked.any(|line| {
                lower_words(&line.text)
                    .iter()
                    .any(|word| key(word) == *verb)
            })
        });
        self.source.iter().enumerate().any(|(at, line)| {
            holds(line)
                && (line.text.ends_with('?')
                    || (at == 0 && (!given || asks(&line.text)))
                    || (at > first_ask
                        && !holds(&self.source[first_ask])
                        && verb
                            .as_ref()
                            .is_some_and(|verb| says(&line.text).contains(verb))))
        })
    }

    /// The first line may say less than the others, and nothing else.
    fn lead_holds(&self, lead: &str) -> Result<(), RejectReason> {
        let words = words_of(lead);
        if words.is_empty() {
            return Err(RejectReason::Empty);
        }
        // "I'm not happy with the start page. What do you think?" asks for no work, and "Fix the
        // start page" would start it.
        let Some(first_ask) = self
            .source
            .iter()
            .position(|line| !line.text.ends_with('?') && asks(&line.text))
        else {
            return Err(RejectReason::ChangedCertainty);
        };
        if self.takes_the_place_of_a_line(lead, first_ask) {
            return Err(RejectReason::ChangedOrder);
        }
        if words.len() > LONGEST_LEAD {
            return Err(RejectReason::LengthDrift);
        }
        let asks = lead.ends_with('?');
        if asks && !self.source.iter().any(|line| line.text.ends_with('?')) {
            return Err(RejectReason::AnsweredInput);
        }
        if !asks && !is_order(lead) {
            return Err(RejectReason::ChangedOrder);
        }
        if !hard(lead).is_subset(&self.all_hard.union(&self.all).cloned().collect()) {
            return Err(RejectReason::AddedContent);
        }
        if self.writes_other_code(lead) {
            return Err(RejectReason::ChangedLiteral);
        }
        let lead_says = says(lead);
        let new: Vec<&String> = lead_says
            .iter()
            .filter(|word| {
                !self.all.contains(*word)
                    && !is_plain_verb(word)
                    && !LEAD_WORDS.iter().any(|plain| key(plain) == **word)
            })
            .collect();
        if !new.is_empty() {
            return Err(RejectReason::AddedContent);
        }
        let known: Vec<&String> = lead_says
            .iter()
            .filter(|word| self.all.contains(*word))
            .collect();
        if known.is_empty() {
            return Err(RejectReason::AddedContent);
        }
        // "Fix the feedback on the header": what to do about it is what the speaker said.
        let its_own = matches!(words[0].lower.as_str(), "find" | "make" | "stop" | "let");
        if !asks
            && !its_own
            && order_of(lead).is_some_and(|verb| !self.all_words.contains(&key(&verb)))
        {
            return Err(RejectReason::AddedContent);
        }
        // "The field is empty after I go back" does not say to find out why.
        const WANTS_TO_KNOW: &[&str] = &[
            "why",
            "find",
            "check",
            "look",
            "figure",
            "know",
            "see",
            "what",
            "how",
            "reason",
            "cause",
            "idea",
            "whether",
            "understand",
            "investigate",
            "wonder",
            "wondering",
            "sure",
        ];
        let wants_to_know = self.source.iter().any(|line| {
            line.text.contains('?')
                || lower_words(&line.text)
                    .iter()
                    .any(|word| WANTS_TO_KNOW.contains(&word.as_str()))
        });
        if words[0].lower == "find" && !wants_to_know {
            return Err(RejectReason::AddedContent);
        }
        // What the speaker only guesses, has tried or rules out is not what to do.
        let doubted = |text: &str| {
            let words = lower_words(text);
            // "I think there should be a better one" is an ask.
            let thinks = text.to_lowercase().starts_with("i think") && wishes(text);
            (guesses(text) && !thinks)
                || words.iter().any(|word| word == "tried")
                || words.windows(2).any(|two| two == ["i", "already"])
                // "Check if the export still works" does not say that it is broken.
                || words.windows(2).any(|two| {
                    matches!(two[0].as_str(), "check" | "see" | "test" | "look" | "out" | "me")
                        && matches!(two[1].as_str(), "if" | "whether")
                })
                // "Did anybody ask for a chart?" does not ask for one.
                // "Can we go back to the old ones?" does.
                || (text.ends_with('?')
                    && !words.windows(2).any(|two| {
                        matches!(two[0].as_str(), "can" | "could")
                            && matches!(two[1].as_str(), "we" | "you")
                    }))
        };
        let sure: BTreeSet<String> = self
            .source
            .iter()
            .filter(|line| !doubted(&line.text))
            .flat_map(|line| says(&line.text))
            .collect();
        let checks = lower_words(lead);
        let asks_whether = checks.iter().any(|word| {
            matches!(
                word.as_str(),
                "check"
                    | "whether"
                    | "if"
                    | "why"
                    | "maybe"
                    | "find"
                    | "explain"
                    | "figure"
                    | "tell"
            )
        });
        // "Is that a mistake?" is asked, and not to be found out. "Can we go back to it?" asks
        // for it.
        let asked_only = |word: &String| {
            let mut lines = self
                .source
                .iter()
                .filter(|line| says(&line.text).contains(word))
                .peekable();
            lines.peek().is_some()
                && lines.all(|line| {
                    let first = lower_words(&line.text);
                    line.text.ends_with('?')
                        && matches!(
                            first.first().map(String::as_str),
                            Some("is" | "are" | "was" | "were" | "does" | "do" | "did" | "has")
                        )
                })
        };
        if !asks && known.iter().any(|word| asked_only(word)) {
            return Err(RejectReason::ChangedCertainty);
        }
        if !asks_whether && known.iter().any(|word| !sure.contains(*word)) {
            return Err(RejectReason::ChangedCertainty);
        }
        let everything: String = self
            .source
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let spoke = lower_words(&everything);
        for word in [
            "outside", "except", "without", "other", "all", "every", "only", "always", "both",
        ] {
            if checks.iter().any(|w| w == word) && !spoke.iter().any(|w| w == word) {
                return Err(RejectReason::AddedContent);
            }
        }
        let negated = negations(lead);
        if !negated.is_empty() && !self.source.iter().any(|line| keeps_doing(&line.text)) {
            let said = negations(&everything);
            if !negated.iter().all(|not| {
                said.iter()
                    .any(|other| not.is_about(other) || other.is_about(not))
            }) {
                return Err(RejectReason::ChangedNegation);
            }
        }
        // "Let's do the pricing page" and "look at the avatar" do not ask for a repair.
        if order_of(lead).is_some_and(|verb| key(&verb) == key("fix"))
            && order_of(&self.source[0].text).is_some_and(|verb| key(&verb) != key("fix"))
        {
            return Err(RejectReason::ChangedCertainty);
        }
        // "The one called syncs after reconnect" is a name, not "the test that syncs".
        let named = spoke
            .iter()
            .position(|word| word == "called" || word == "named");
        if let Some(at) = named
            && let Some(name) = spoke.get(at + 1..at + 3)
            && let Some(at) = checks.windows(2).position(|two| two == name)
            && at > 0
            && matches!(checks[at - 1].as_str(), "that" | "which" | "to" | "it")
        {
            return Err(RejectReason::DroppedName);
        }
        // "I've actually made you a draft" does not ask for one.
        let verb = key(&words[0].lower);
        let done = |line: &Line| {
            let words = words_of(&line.text);
            words.iter().enumerate().any(|(at, word)| {
                let past = match word.lower.as_str() {
                    "made" => "make",
                    "built" => "build",
                    "wrote" | "written" => "write",
                    "sent" => "send",
                    same if same.ends_with("ed") || matches!(same, "put" | "set") => same,
                    _ => return false,
                };
                key(past) == verb
                    && words[at.saturating_sub(3)..at].iter().any(|before| {
                        matches!(before.lower.as_str(), "i" | "i've" | "we" | "we've")
                    })
            })
        };
        let named = |line: &&Line| says(&line.text).contains(&verb);
        if self.source.iter().any(done) && self.source.iter().filter(named).all(done) {
            return Err(RejectReason::ChangedCertainty);
        }
        // "Don't touch the login" is all that was said of the login, so it is not what to fix.
        if negated.is_empty() {
            let is_kept_off = |word: &String| {
                let mut named = self
                    .source
                    .iter()
                    .flat_map(|line| clauses(&line.text))
                    .filter(|clause| says(clause).contains(word))
                    .peekable();
                named.peek().is_some()
                    && named.all(|clause| is_order(clause) && !negations(clause).is_empty())
            };
            if known.iter().any(|word| is_kept_off(word)) {
                return Err(RejectReason::ChangedNegation);
            }
        }
        // The other way round: the speaker says not to.
        if negated.is_empty() {
            let content: Vec<String> = words
                .iter()
                .filter(|w| !is_empty_word(&w.lower))
                .map(|w| key(&w.lower))
                .collect();
            if let Some(first) = content.first()
                && self.source.iter().any(|line| {
                    let ruled_out = negations(&line.text)
                        .iter()
                        .any(|not| not.first() == Some(first));
                    ruled_out
                        && content
                            .iter()
                            .skip(1)
                            .any(|word| says(&line.text).contains(word))
                })
            {
                return Err(RejectReason::ChangedNegation);
            }
        }
        // A verb of the speaker's keeps what it was said of: "round the price" is not "round the tax".
        let content: Vec<String> = words
            .iter()
            .filter(|word| !is_empty_word(&word.lower) || word.is_hard())
            .map(|word| key(&word.lower))
            .collect();
        // "The text and the lines" are said of each other nowhere.
        let listed = |pair: &[String]| {
            words.windows(2).any(|two| {
                key(&two[0].lower) == pair[0] && lead[two[0].end..two[1].start].contains(',')
            }) || words
                .windows(3)
                .any(|three| key(&three[0].lower) == pair[0] && three[1].lower == "and")
        };
        for pair in content.windows(2).filter(|pair| !listed(pair)) {
            let in_both = pair.iter().all(|word| self.all.contains(word));
            let own = |word: &String| {
                is_plain_verb(word) || LEAD_WORDS.iter().any(|plain| key(plain) == *word)
            };
            if in_both && !own(&pair[0]) {
                let near = self.source.windows(2).any(|two| {
                    let says: BTreeSet<String> =
                        two.iter().flat_map(|line| says(&line.text)).collect();
                    pair.iter().all(|word| says.contains(word))
                }) || self.source.iter().any(|line| {
                    let says = says(&line.text);
                    pair.iter().all(|word| says.contains(word))
                });
                if !near {
                    return Err(RejectReason::ChangedOrder);
                }
            }
        }
        if let Some(first) = words.first()
            && self.all.contains(&key(&first.lower))
            && !is_plain_verb(&key(&first.lower))
            // "Find out why it fails" gets the name of what fails.
            && first.lower != "find"
            && let Some(object) = content.get(1).filter(|word| self.all.contains(*word))
            && !self.source.iter().any(|line| {
                let says = says(&line.text);
                says.contains(&content[0]) && says.contains(object)
            })
        {
            return Err(RejectReason::ChangedOrder);
        }
        Ok(())
    }
}

/// The lines of an answer, without marks and without what is no line of a prompt.
fn written(wrote: &str) -> Vec<String> {
    wrote
        .lines()
        .map(|line| item_text(line).replace("**", ""))
        .filter(|line| {
            let line = line.trim();
            !line.is_empty()
                && !line.starts_with('#')
                && !line.starts_with("```")
                && !line.contains("transcript>")
        })
        .collect()
}

/// What of `said` is not in the model's line for it. `near` is that line and the ones beside it,
/// and `beside` how many of the speaker's lines it stands for.
fn loses(said: &Said, line: &str, near: &[&str], beside: usize) -> Option<RejectReason> {
    // What a correction in doubt means only the speaker knows.
    if split_sentences(&said.text)
        .iter()
        .skip(1)
        .any(|sentence| takes_back(sentence.text))
    {
        return Some(RejectReason::ChangedOrder);
    }
    let around = near.join(" ");
    let near_says = says(&around);
    let near_hard: BTreeSet<String> = hard(&around).union(&near_says).cloned().collect();
    if let Some(gone) = said.hard.difference(&near_hard).next() {
        return Some(if gone.starts_with(|c: char| c.is_ascii_digit()) {
            RejectReason::ChangedNumbers
        } else {
            RejectReason::DroppedName
        });
    }
    if !exact(&said.last).is_subset(&exact(&around)) {
        return Some(RejectReason::ChangedLiteral);
    }
    if !rough_numbers(&said.last).is_subset(&rough_numbers(&around))
        || names_fewer_than_it_counts(line)
    {
        return Some(RejectReason::ChangedNumbers);
    }
    if said.lines.len() == 1 {
        // "Table 2, one lamp and two chairs" has two twos.
        if fewer_numbers(&said.last, &around) {
            return Some(RejectReason::ChangedNumbers);
        }
        // "Keep 30 rows and move 12" is no "Move 30 rows and keep 12", and what comes after
        // "instead of" stays there.
        if beside == 1
            && (hard_words_moved(&said.last, line)
                || number_joins_an_order(&said.last, line)
                || changes_sides(&said.last, line))
        {
            return Some(RejectReason::ChangedOrder);
        }
    }
    let line_says = says(line);
    // An order to change it says that it is wrong.
    let implied = |word: &&String| {
        is_order(line)
            && ["wrong", "place", "annoying", "broken"]
                .iter()
                .any(|other| key(other) == **word)
    };
    let gone: Vec<&String> = said
        .says
        .difference(&near_says)
        .filter(|word| !implied(word))
        .collect();
    let far: usize = said.says.difference(&line_says).count();
    // No word that says something goes. A few of them may stand in the line beside.
    if !gone.is_empty() || far > 2 {
        return Some(RejectReason::DroppedContent);
    }
    // A clause that is gone as a whole: ", because the callers check for it".
    if said.lines.len() == 1 {
        for clause in clauses(&said.last) {
            let words = says(clause);
            let missing = words
                .difference(&near_says)
                .filter(|word| !implied(word))
                .count();
            if missing > 0 && missing * 3 >= words.len() {
                return Some(RejectReason::DroppedContent);
            }
        }
    }
    let line_words = lower_words(line);
    let has = |any: &[&str]| line_words.iter().any(|word| any.contains(&word.as_str()));
    let said_words = lower_words(&said.last);
    let speaks = |any: &[&str]| said_words.iter().any(|word| any.contains(&word.as_str()));

    // "Not the branch" has to stay a "not" about the branch.
    let wrote = negations(line);
    let negated = negations(&said.last);
    if said.lines.len() == 1 {
        let kept = |not: &Not| wrote.iter().any(|other| not.is_about(other));
        let said_of = |not: &Not| not.first().is_none_or(|first| line_says.contains(first));
        if negated
            .iter()
            .any(|not| !kept(not) && (said_of(not) || wrote.is_empty()))
            && !turned_positive(&said.last, line)
        {
            return Some(RejectReason::ChangedNegation);
        }
        if negated.len() > wrote.len() + 1 {
            return Some(RejectReason::ChangedNegation);
        }
        // "I don't need it perfect" is no "Don't make it perfect".
        if waives(&said.last) && !waives(line) && !wrote.is_empty() {
            return Some(RejectReason::ChangedNegation);
        }
    }
    for (spoken, kept) in BOUNDS {
        if speaks(spoken) && !has(spoken) && !has(kept) {
            return Some(RejectReason::DroppedContent);
        }
    }
    let lower = said.last.replace('’', "'").to_lowercase();
    if lower.contains("just the") && !has(&["just", "only"]) {
        return Some(RejectReason::DroppedContent);
    }
    if speaks(&["because", "since"])
        && !has(&["because", "since", "so", "as", "otherwise"])
        && !line.trim_end_matches('.').contains([',', '.', ':', ';'])
    {
        return Some(RejectReason::DroppedContent);
    }
    // "Maybe look at that, I think it is new" has two.
    let guessed = |text: &str| clauses(text).iter().filter(|part| guesses(part)).count();
    let finds_out = || {
        let mut words = line_words.windows(2);
        words.any(|two| two[1] == "if" && matches!(two[0].as_str(), "check" | "see" | "out"))
    };
    if guessed(&said.last) > guessed(line)
        && !has(&["whether", "could", "seems", "about"])
        && !finds_out()
    {
        return Some(RejectReason::ChangedCertainty);
    }
    // "What if we ask for the camera first" asks too.
    let wonders = |text: &str| text.to_lowercase().contains("what if ");
    if said.last.ends_with('?') && !line.contains('?') || wonders(&said.last) && !wonders(line) {
        return Some(RejectReason::AnsweredInput);
    }
    if moves_a_pronoun(&said.last, line, &said.says) {
        return Some(RejectReason::ChangedOrder);
    }
    // "I want it to check the size" is no "It checks the size".
    if wishes(&said.last) && !asks(line) && !split_sentences(line).iter().any(|s| wishes(s.text)) {
        return Some(RejectReason::ChangedCertainty);
    }
    // One "not" for two lines that each have one.
    if beside > 1 && !negated.is_empty() && wrote.is_empty() {
        return Some(RejectReason::ChangedNegation);
    }
    None
}

/// Words that bound what is asked, and what may stand for each.
const BOUNDS: &[(&[&str], &[&str])] = &[
    (&["only"], &["just", "nothing", "except", "alone"]),
    (
        &["if", "unless"],
        &[
            "when", "whenever", "unless", "once", "until", "whether", "with",
        ],
    ),
    (&["until"], &["before", "unless", "till", "wait"]),
    (&["before"], &["until", "first", "earlier"]),
    (&["after", "afterwards"], &["once", "when", "then", "later"]),
    (&["first"], &["before", "start", "then"]),
    (&["again"], &["twice", "re"]),
    (&["yet"], &["now", "until", "still", "before"]),
    (&["most", "mostly"], &["often", "usually"]),
    (&["half"], &[]),
    (&["both"], &["two", "and"]),
    (&["twice"], &["two", "duplicate", "duplicates", "double"]),
    (&["except"], &["not", "but", "other"]),
    (
        &["every", "each"],
        &[
            "all", "any", "per", "everyone", "always", "each", "hourly", "daily", "nightly",
            "weekly",
        ],
    ),
    (&["all"], &["every", "each", "everything", "any"]),
    (&["always"], &["every", "never", "must"]),
    (&["never"], &["not", "don't", "no", "can't", "ever"]),
    (&["later"], &["future", "after", "now", "yet"]),
    (&["least"], &["minimum", "least"]),
    (&["instead"], &["not", "rather", "than", "but", "no"]),
    (&["without"], &["no", "not", "don't"]),
    (
        &["once"],
        &["one", "single", "time", "when", "after", "daily", "if"],
    ),
    (&["under", "below"], &["less", "within", "max", "most"]),
    (&["over", "above"], &["more", "than"]),
];

/// An order in `line` that `said` gives to somebody else, only allows, or never gives.
fn turns_an_order(said: &str, line: &str) -> Option<RejectReason> {
    let (spoke, wrote) = (lower_words(said), lower_words(line));
    let same = |one: &String, other: &String| key(one) == key(other);
    // "If it's fine I'll tell you" is no "if it's fine, tell me".
    for two in wrote
        .windows(2)
        .filter(|two| two[1] == "me" || two[1] == "you")
    {
        let other = if two[1] == "me" { "you" } else { "me" };
        let has = |who: &str| {
            spoke
                .windows(2)
                .any(|said| same(&said[0], &two[0]) && said[1] == who)
        };
        if has(other) && !has(&two[1]) {
            return Some(RejectReason::ChangedActor);
        }
    }
    // "In the app they look fine" does not say how the app looks.
    if let ["the", place, ..] = &wrote.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        let named: Vec<usize> = (1..spoke.len())
            .filter(|&k| spoke[k] == *place && spoke[k - 1] == "the")
            .collect();
        let only_where = named.iter().all(|&k| {
            k >= 2
                && matches!(
                    spoke[k - 2].as_str(),
                    "in" | "on" | "at" | "with" | "for" | "from"
                )
        });
        if !named.is_empty() && only_where {
            return Some(RejectReason::ChangedActor);
        }
    }
    // "If it takes less than a day, use it" is no "decide if it takes less than a day".
    let weighs = |words: &[String]| {
        words.windows(2).any(|two| {
            matches!(two[1].as_str(), "if" | "whether")
                && matches!(
                    two[0].as_str(),
                    "decide" | "check" | "see" | "out" | "test" | "verify" | "determine" | "ask"
                )
        })
    };
    if weighs(&wrote) && !weighs(&spoke) && !said.contains('?') {
        return Some(RejectReason::ChangedCertainty);
    }
    let words = words_of(line);
    for (at, word) in words.iter().enumerate() {
        let opens = at == 0
            || line[words[at - 1].end..word.start].contains([',', '.', ':', ';'])
            || matches!(words[at - 1].lower.as_str(), "and" | "then" | "but");
        let from = &line[word.start..];
        // "We say this email doesn't exist" is what happens now, and no "say this email doesn't
        // exist".
        let on = words.get(at + 1).map_or("", |word| word.lower.as_str());
        let theirs = |k: usize| {
            k > 0
                && matches!(
                    spoke[k - 1].as_str(),
                    "i" | "we" | "he" | "she" | "they" | "you"
                )
        };
        let mut said_at = (0..spoke.len())
            .filter(|&k| spoke[k] == word.lower && spoke.get(k + 1).is_some_and(|w| w == on))
            .peekable();
        if opens && at > 0 && !said.contains('?') && said_at.peek().is_some() && said_at.all(theirs)
        {
            return Some(RejectReason::ChangedActor);
        }
        if !opens || !is_order(from) || matches!(word.lower.as_str(), "and" | "then" | "but") {
            continue;
        }
        let Some(verb) = order_of(from) else {
            continue;
        };
        let places: Vec<usize> = (0..spoke.len())
            .filter(|&k| same(&spoke[k], &verb))
            .collect();
        if places.is_empty() {
            // "The logo should go to the start page" moves nothing. "It should be at the top" may
            // be "put it at the top".
            if !matches!(
                verb.as_str(),
                "make"
                    | "keep"
                    | "let"
                    | "put"
                    | "leave"
                    | "don't"
                    | "never"
                    | "do"
                    | "stop"
                    | "avoid"
                    | "prevent"
                    | "only"
                    | "no"
                    | "have"
            ) {
                return Some(RejectReason::AddedContent);
            }
            continue;
        }
        let before = |k: usize, words: &[&str]| {
            spoke[k.saturating_sub(2)..k]
                .iter()
                .any(|word| words.contains(&word.as_str()))
        };
        // "I'll merge it", "you can upload it then".
        const OTHERS: &[&str] = &["i", "i'll", "we", "we'll", "he", "she", "they", "i've"];
        let given_away = |k: usize| {
            before(k, OTHERS)
                && !before(k, &["want", "need", "should", "like", "to", "can", "could"])
        };
        // "We could buy one" weighs it.
        let allowed = |k: usize| {
            k >= 2
                && !said.contains('?')
                && matches!(spoke[k - 2].as_str(), "you" | "we" | "i" | "they")
                && matches!(spoke[k - 1].as_str(), "can" | "may" | "could" | "might")
        };
        if places.iter().all(|&k| given_away(k)) {
            return Some(RejectReason::ChangedActor);
        }
        if places.iter().all(|&k| allowed(k)) {
            return Some(RejectReason::ChangedCertainty);
        }
    }
    None
}

/// "About 20", "nearly 20": the number is a rough one.
fn rough_numbers(text: &str) -> BTreeSet<String> {
    let words = words_of(text);
    words
        .windows(2)
        .filter(|two| {
            matches!(
                two[0].lower.as_str(),
                "about" | "around" | "roughly" | "nearly" | "almost" | "like" | "approximately"
            ) && (two[1].is_number() || number_word(&two[1].lower).is_some())
        })
        .map(|two| key(&two[1].lower))
        .collect()
}

/// "Create three roles: owner, editor." names fewer than it counts.
fn names_fewer_than_it_counts(line: &str) -> bool {
    let Some((counts, names)) = line.split_once(": ") else {
        return false;
    };
    let count = words_of(counts)
        .iter()
        .rev()
        .take(3)
        .find_map(|word| key(&word.lower).parse::<usize>().ok());
    let named = names
        .split([',', ';'])
        .flat_map(|part| part.split(" and "))
        .count();
    count.is_some_and(|count| (2..=9).contains(&count) && (2..count).contains(&named))
}

/// The parts of a line between its pauses, and what a "because" adds.
fn clauses(text: &str) -> Vec<&str> {
    let mut cuts = vec![0];
    let words = words_of(text);
    for (at, word) in words.iter().enumerate().skip(1) {
        let gap = &text[words[at - 1].end..word.start];
        let joins = matches!(
            word.lower.as_str(),
            "because" | "but" | "instead" | "so" | "unless" | "that" | "which" | "who"
        ) || (word.lower == "then" && words[at - 1].lower == "and");
        if gap.contains([',', ';', ':', '.', '!', '?']) || joins {
            cuts.push(word.start);
        }
    }
    cuts.push(text.len());
    cuts.windows(2)
        .map(|cut| text[cut[0]..cut[1]].trim())
        .collect()
}

/// What a "not" is about: the words after it in its clause that name something.
struct Not(Vec<String>);

impl Not {
    fn first(&self) -> Option<&String> {
        self.0.first()
    }

    /// Both rule out the same: "not the one in packages" and "don't delete the one in packages".
    fn is_about(&self, other: &Self) -> bool {
        self.first().is_none_or(|first| other.0.contains(first))
    }
}

/// "Fix that, but don't move the bubble" is no "Fix the bubble": what the pronoun stands for is
/// not in the line.
fn moves_a_pronoun(said: &str, line: &str, says: &BTreeSet<String>) -> bool {
    let (spoke, wrote) = (words_of(said), words_of(line));
    let pronoun = |word: &Word<'_>| {
        matches!(
            word.lower.as_str(),
            "it" | "that" | "this" | "them" | "those" | "these"
        )
    };
    spoke.windows(2).any(|two| {
        let ends = said[two[1].end..].starts_with([',', '.']) || two[1].end == said.len();
        is_order(&said[two[0].start..])
            && pronoun(&two[1])
            && ends
            && wrote.iter().enumerate().any(|(at, word)| {
                key(&word.lower) == key(&two[0].lower)
                    && wrote[at + 1..]
                        .iter()
                        .take(3)
                        .take_while(|next| !pronoun(next))
                        .any(|next| !is_empty_word(&next.lower) && says.contains(&key(&next.lower)))
            })
    })
}

fn negations(text: &str) -> Vec<Not> {
    let words = words_of(text);
    let not = |word: &Word<'_>| {
        matches!(
            word.lower.as_str(),
            "not"
                | "no"
                | "never"
                | "none"
                | "nothing"
                | "nobody"
                | "without"
                | "neither"
                | "nor"
                | "cannot"
        ) || word.lower.ends_with("n't")
    };
    let mut out = Vec::new();
    for (at, word) in words.iter().enumerate() {
        // "No, on the right" answers.
        if !not(word) || (word.lower == "no" && text[word.end..].starts_with(',')) {
            continue;
        }
        let mut about = Vec::new();
        let mut before = word.end;
        for next in words[at + 1..].iter().take(9) {
            let paused = text[before..next.start].contains([',', '.', ';', ':', '!', '?']);
            // "I don't know, just leave it" ends at the pause. "Not, say, five" does not.
            if paused && !about.is_empty() {
                break;
            }
            before = next.end;
            if !is_empty_word(&next.lower) || next.is_hard() {
                about.push(key(&next.lower));
            }
        }
        out.push(Not(about));
    }
    out
}

/// "Don't open it" for "it keeps opening", and "leave it alone" for "don't touch it".
fn turned_positive(said: &str, line: &str) -> bool {
    let said = says(said);
    let words = lower_words(line);
    let turns = words.iter().any(|word| {
        matches!(
            word.as_str(),
            "stop"
                | "avoid"
                | "prevent"
                | "leave"
                | "forget"
                | "except"
                | "instead"
                | "rather"
                | "only"
                | "remove"
                | "skip"
        )
    });
    turns
        && says(line)
            .iter()
            .filter(|word| said.contains(*word))
            .count()
            * 2
            >= said.len()
}

/// Something may be, but need not.
fn waives(text: &str) -> bool {
    let words = lower_words(text);
    words
        .windows(2)
        .any(|two| two[0].ends_with("n't") && matches!(two[1].as_str(), "need" | "care" | "mind"))
        || words
            .windows(3)
            .any(|three| three[0].ends_with("n't") && three[1] == "have" && three[2] == "to")
        || words
            .iter()
            .any(|word| matches!(word.as_str(), "needn't" | "optional" | "unnecessary"))
}

/// Something goes on, or went wrong once, that has to stop: "it keeps jumping", "that can't
/// happen again".
fn keeps_doing(text: &str) -> bool {
    let words = lower_words(text);
    if words.windows(2).any(|two| two == ["happen", "again"]) {
        return true;
    }
    words.iter().enumerate().any(|(at, word)| {
        matches!(word.as_str(), "keeps" | "keep")
            && words[at + 1..]
                .iter()
                .take(3)
                .any(|next| next.ends_with("ing") && next.len() > 4 && !next.ends_with("thing"))
    })
}

fn guesses(text: &str) -> bool {
    let lower = format!(" {} ", lower_words(text).join(" "));
    [
        " i think ",
        " maybe ",
        " might ",
        " perhaps ",
        " i guess ",
        " my guess ",
        " probably ",
        " not sure ",
        " possibly ",
        " i suspect ",
        " i believe ",
        " i suppose ",
        " i assume ",
        " just a guess ",
        " may be ",
        " i'm guessing ",
        " apparently ",
        " seems ",
        " likely ",
        " could be ",
    ]
    .iter()
    .any(|hedge| lower.contains(hedge))
}

/// `line` lacks a number that `said` has, or has it less often.
fn fewer_numbers(said: &str, line: &str) -> bool {
    let count = |text: &str| {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for word in words_of(text) {
            if word.is_number() || number_word(&word.lower).is_some() {
                *counts.entry(key(&word.lower)).or_default() += 1;
            }
        }
        counts
    };
    let wrote = count(line);
    count(said)
        .iter()
        .any(|(number, times)| wrote.get(number).is_none_or(|written| written < times))
}

/// The numbers, names and code both have stand in another order in `line`.
fn hard_words_moved(said: &str, line: &str) -> bool {
    let of = |text: &str| -> Vec<String> {
        words_of(text)
            .iter()
            .filter(|word| word.is_hard())
            .map(|word| key(&word.lower))
            .collect()
    };
    let (spoke, wrote) = (of(said), of(line));
    let both = |one: &[String], other: &[String]| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for word in one {
            if other.contains(word) && !out.contains(word) {
                out.push(word.clone());
            }
        }
        out
    };
    both(&spoke, &wrote) != both(&wrote, &spoke)
}

/// "It's 4 megabytes, make it smaller" is no "Make it smaller, 4 megabytes".
fn number_joins_an_order(said: &str, line: &str) -> bool {
    let first_order = |text: &str| {
        clauses(text)
            .into_iter()
            .find(|clause| is_order(clause))
            .map(|clause| clause.as_ptr() as usize - text.as_ptr() as usize)
    };
    let (Some(spoken), Some(written)) = (first_order(said), first_order(line)) else {
        return false;
    };
    let numbers = |text: &str, from: usize| -> Vec<(bool, String)> {
        words_of(text)
            .iter()
            .filter(|word| word.is_number())
            .map(|word| (word.start >= from, key(&word.lower)))
            .collect()
    };
    let told = numbers(said, spoken);
    numbers(line, written).iter().any(|(ordered, number)| {
        *ordered
            && told.contains(&(false, number.clone()))
            && !told.contains(&(true, number.clone()))
    })
}

/// What follows an "instead of" or an "if" came before it when it was said.
fn changes_sides(said: &str, line: &str) -> bool {
    const TURNS: &[&str] = &[
        "instead", "rather", "than", "if", "unless", "before", "after", "until", "when",
    ];
    let (spoke, wrote) = (words_of(said), words_of(line));
    let content =
        |word: &Word<'_>| (!is_empty_word(&word.lower) || word.is_hard()).then(|| key(&word.lower));
    TURNS.iter().any(|turn| {
        let at = |words: &[Word<'_>]| words.iter().position(|word| word.lower == *turn);
        let (Some(from), Some(to)) = (at(&spoke), at(&wrote)) else {
            return false;
        };
        let Some(first) = wrote[to + 1..].iter().find_map(content) else {
            return false;
        };
        let has = |words: &[Word<'_>]| words.iter().filter_map(content).any(|word| word == first);
        has(&spoke[..from]) && !has(&spoke[from..])
    })
}

/// The line says something besides its verb: "Fix it." does not.
pub(super) fn names_something(text: &str) -> bool {
    says(text)
        .iter()
        .any(|word| !is_plain_verb(word) && !LEAD_WORDS.iter().any(|plain| key(plain) == *word))
}

/// `text` asks for something, in any of its parts: "It can take a while, so show a spinner."
pub(super) fn asks(text: &str) -> bool {
    wishes(text) || clauses(text).iter().any(|clause| is_order(clause))
}

/// "Don't touch the login", "no icons": it says what not to do.
pub(super) fn rules_out(text: &str) -> bool {
    let words = lower_words(text);
    words.iter().take(2).any(|word| {
        matches!(
            word.as_str(),
            "no" | "not" | "never" | "ignore" | "forget" | "leave" | "keep"
        ) || word.ends_with("n't")
    })
}

/// "It is odd", "that's bad": the line before says what is meant.
pub(super) fn opens_with_a_pronoun(text: &str) -> bool {
    lower_words(text).first().is_some_and(|word| {
        matches!(
            word.as_str(),
            "it" | "its"
                | "it's"
                | "that"
                | "that's"
                | "this"
                | "they"
                | "they're"
                | "them"
                | "these"
                | "those"
                | "he"
                | "she"
        )
    })
}

/// Every word of `one` stands in `other`, in the same order: the speaker said it twice.
pub(super) fn is_said_again(one: &str, other: &str) -> bool {
    stands_in(&words_said(one), &words_said(other))
}

fn stands_in(one: &[String], other: &[String]) -> bool {
    let mut rest = other.iter();
    !one.is_empty() && one.iter().all(|word| rest.any(|next| next == word))
}

fn words_said(text: &str) -> Vec<String> {
    lower_words(text)
        .into_iter()
        .filter(|word| !matches!(word.as_str(), "a" | "an" | "the" | "also" | "people" | "me"))
        .map(|word| match word.as_str() {
            "tell" | "tells" | "says" => "say".to_owned(),
            _ => key(&word),
        })
        .collect()
}

/// The lines without one that another line says again word for word. The last one of them stays.
pub(super) fn said_once(lines: &[&str]) -> Vec<bool> {
    let words: Vec<Vec<String>> = lines.iter().map(|line| words_said(line)).collect();
    let all_parts: Vec<Vec<Vec<String>>> = lines
        .iter()
        .map(|line| parts(line).into_iter().map(words_said).collect())
        .collect();
    let twice = |one: usize, other: usize| {
        all_parts[other]
            .iter()
            .any(|part| stands_in(&words[one], part))
    };
    let mut kept = vec![true; lines.len()];
    for at in 0..lines.len() {
        kept[at] = !(at + 1..lines.len()).any(|other| twice(at, other))
            && !(0..at).any(|other| kept[other] && twice(at, other));
    }
    kept
}

/// "Does that make sense?", "What do you think about that?": a question about everything before it.
pub(super) fn is_all_of_it(text: &str) -> bool {
    let words = lower_words(text);
    text.ends_with('?')
        && (3..=8).contains(&words.len())
        && !words
            .iter()
            .any(|word| matches!(word.as_str(), "i" | "it" | "happened" | "else"))
        && words
            .iter()
            .any(|word| matches!(word.as_str(), "that" | "this" | "think"))
        && says(text).iter().all(|word| {
            matches!(
                word.as_str(),
                "sense" | "sens" | "work" | "possibl" | "clear"
            )
        })
}

/// "It should stop then." under "Stop the timer when I close the lid."
pub(super) fn only_points_back(item: &str, lead: &str) -> bool {
    let words = lower_words(item);
    let points = words
        .first()
        .is_some_and(|word| matches!(word.as_str(), "it" | "that" | "they" | "this"));
    let (says_item, says_lead) = (says(item), says(lead));
    points
        && words.len() <= 8
        && !says_item.is_empty()
        && says_item.is_subset(&says_lead)
        && negations(item).is_empty()
        && !guesses(item)
        && !item.ends_with('?')
        // "They can delete it" allows something.
        && !words.iter().any(|word| matches!(word.as_str(), "can" | "could" | "may" | "might"))
        && !words.iter().any(|word| {
            BOUNDS
                .iter()
                .any(|(bounds, _)| bounds.contains(&word.as_str()))
        })
}

/// A line and what it says in each part: "Make it blue, and make it wide".
pub(super) fn parts(text: &str) -> Vec<&str> {
    std::iter::once(text)
        .chain(text.split(", and ").flat_map(|part| part.split(". ")))
        .collect()
}

/// Everything `one` says is in `other`, in whatever verb: "Make a script" and "Write a script".
pub(super) fn is_all_in(one: &str, other: &str) -> bool {
    let (says_one, says_other) = (says(one), says(other));
    let bounds = |text: &str| -> BTreeSet<String> {
        lower_words(text)
            .into_iter()
            .filter(|word| {
                BOUNDS
                    .iter()
                    .any(|(words, _)| words.contains(&word.as_str()))
                    || matches!(
                        word.as_str(),
                        "just"
                            | "because"
                            | "one"
                            | "same"
                            | "also"
                            | "up"
                            | "down"
                            | "on"
                            | "off"
                            | "in"
                            | "out"
                            | "into"
                            | "from"
                    )
            })
            .collect()
    };
    // Which verb asks for it may differ. "Show an example, they can delete it" also says that they
    // can delete it.
    let asks_with = order_of(one).map(|verb| key(&verb));
    let mut content = says_one
        .iter()
        .filter(|word| !is_plain_verb(word))
        .peekable();
    content.peek().is_some()
        && says_one.iter().all(|word| {
            says_other.contains(word) || (is_plain_verb(word) && asks_with.as_ref() == Some(word))
        })
        && (wishes(other) || !wishes(one))
        && !asks_for_another_action(one, other)
        && exact(one).is_subset(&exact(other))
        && hard(one).is_subset(&hard(other).union(&says_other).cloned().collect())
        && bounds(one).is_subset(&bounds(other))
        && negations(one).len() <= negations(other).len()
        && !(guesses(one) && !guesses(other))
        && (one.ends_with('?') == other.ends_with('?'))
}

/// "Use the cache" and "Clear the cache" are two orders. "Make a script" and "Write a script" are
/// one.
fn asks_for_another_action(one: &str, other: &str) -> bool {
    let makes = |verb: &str| matches!(verb, "make" | "write" | "create" | "build" | "add");
    order_of(one)
        .zip(order_of(other))
        .is_some_and(|(one, other)| key(&one) != key(&other) && !(makes(&one) && makes(&other)))
}

/// Verbs a line may use for what the speaker said another way.
fn is_plain_verb(key_of: &str) -> bool {
    const PLAIN: &[&str] = &[
        "fix", "make", "change", "add", "remove", "keep", "move", "use", "put", "set", "update",
        "include", "show", "stop", "prevent", "ensure", "let", "write", "create", "give", "take",
        "turn", "get", "allow", "limit", "handle", "leave", "reduce", "avoid", "accept",
    ];
    PLAIN.iter().any(|verb| key(verb) == key_of)
}

/// Words a first line may use to sum up.
const LEAD_WORDS: &[&str] = &[
    "issue",
    "problem",
    "problems",
    "issues",
    "bug",
    "correct",
    "correctly",
    "properly",
    "adjust",
    "set",
    "clean",
    "simplify",
    "implement",
    "optimize",
    "rewrite",
    "refactor",
    "configure",
    "speed",
    "improve",
    "check",
    "find",
    "correct",
    "redesign",
    "rework",
    "polish",
    "behavior",
    "setup",
    "resolve",
    "investigate",
    "support",
    "page",
    "work",
    "especially",
    "appearance",
    "layout",
    "usage",
    "delay",
    "performance",
    "size",
    "functionality",
];
