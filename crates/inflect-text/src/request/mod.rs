//! A dictation as a prompt for an AI assistant. A short request is one paragraph, a few things to do
//! are one plain line and a list, and what tells more is paragraphs, one for each point
//! (`points.rs`). The rules write it by themselves (`lines.rs`). A language
//! model says the lines the way people type (`ask.rs`), and each line it writes is used only
//! when it says what was said, no more and no less (`check.rs`).

mod ask;
mod check;
mod lines;
mod points;
mod words;

use crate::accept::{RejectReason, capitalized};
use crate::smart::Formatting;
use check::{Checked, Out};
use lines::{Line, ended, lines};
use points::Shape;
use std::ops::Range;
use words::{is_a_finite_verb, is_empty_word, is_order, wishes, words_of};

pub use ask::prompt_instructions;

/// A request of one or two sentences up to this many words stays one line.
const ONE_LINE: usize = 30;
/// A group of lines a model writes at once ends at the first line end past this many words,
const ENOUGH: usize = 15;
/// and before a line that would take it past this many.
const MOST: usize = 30;
/// A first line longer than this says more than what to do.
const LONGEST_LEAD: usize = 20;

/// A dictation as the rules turn it into a prompt, and what a model is asked about it.
#[derive(Debug, Clone)]
pub struct PromptDraft {
    lines: Vec<Line>,
    /// The words themselves, for a dictation with no line that says something, and for one the
    /// speaker laid out as a list.
    words: String,
    /// The words end without a mark, as a command does.
    open: bool,
    /// Another language than English: only the layout is made.
    foreign: bool,
}

/// What a model made of a prompt, as far as it is used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptRewrite {
    pub text: String,
    /// Some of it is the model's.
    pub used: bool,
    /// Why some of the model's text was left out.
    pub refused: Option<RejectReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The whole prompt.
    Whole,
    /// The lines of a group.
    Lines,
    /// The line that says what to do.
    Lead,
}

impl PromptDraft {
    /// `words` is the dictation after the word rules, in the speaker's sentences.
    pub fn new(words: &str, formatting: Formatting) -> Self {
        let foreign = formatting == Formatting::Foreign || crate::smart::looks_foreign(words);
        let listed = (!foreign).then(|| lines::spoken_list(words)).flatten();
        Self {
            lines: if foreign || listed.is_some() {
                Vec::new()
            } else {
                lines(words)
            },
            words: listed.unwrap_or_else(|| words.to_owned()),
            open: words.ends_with(char::is_alphanumeric),
            foreign,
        }
    }

    /// A text that is finished as it is, such as a command for a terminal.
    pub fn as_typed(text: String) -> Self {
        Self {
            lines: Vec::new(),
            words: text,
            open: true,
            foreign: false,
        }
    }

    /// Whether the text is in a language the check of a model's lines cannot read.
    pub fn is_foreign(&self) -> bool {
        self.foreign
    }

    /// The words before they are laid out.
    pub fn words(&self) -> &str {
        &self.words
    }

    /// The prompt as the rules write it.
    pub fn text(&self) -> String {
        if self.foreign {
            return laid_out(&self.words);
        }
        if self.lines.is_empty() {
            return self.words.clone();
        }
        if self.is_one_line() {
            return self.one_line();
        }
        let points = points::points(&self.lines);
        match points::shape(&self.lines, &points) {
            Shape::Paragraph => self.told(vec![points.concat()]),
            Shape::Paragraphs => self.told(points::paragraphs(&self.lines, points)),
            Shape::List => {
                let items = points
                    .into_iter()
                    .map(|point| Out {
                        text: self.said_together(&point),
                        step: self.lines[point[0]].step,
                        from: point,
                        by_model: false,
                    })
                    .collect();
                self.assemble(None, items)
            }
        }
    }

    /// The lines of a point as the speaker said them.
    fn said_together(&self, point: &[usize]) -> String {
        let mut out = self.lines[point[0]].text.clone();
        for &at in &point[1..] {
            let line = &self.lines[at];
            // "The search: it's better, but not great."
            if self.lines[point[0]].topic && at == point[1] {
                let name = out.trim_end_matches(['.', ':']);
                out = format!("{name}: {}", lines::decapitalized(&line.text));
                continue;
            }
            out = format!("{out} {}", line.joined);
        }
        out
    }

    /// The prompt as paragraphs, without a line said twice.
    fn told(&self, points: Vec<Vec<usize>>) -> String {
        let all = self.rule_items(0..self.lines.len());
        let (_, once) = without_doubles(String::new(), all, false);
        let mut kept: Vec<usize> = once.iter().flat_map(|item| item.from.clone()).collect();
        kept.extend((0..self.lines.len()).filter(|&at| self.lines[at].topic));
        points
            .into_iter()
            .map(|point| {
                point
                    .into_iter()
                    .filter(|at| kept.contains(at))
                    .collect::<Vec<_>>()
            })
            .filter(|point| !point.is_empty())
            .fold(String::new(), |out, point| self.with_paragraph(out, &point))
    }

    /// Steps stand under the line that leads to them.
    fn with_paragraph(&self, mut out: String, point: &[usize]) -> String {
        let text = self.said_together(point);
        if !self.lines[point[0]].step {
            let gap = if out.is_empty() { "" } else { "\n\n" };
            return format!("{out}{gap}{text}");
        }
        let first = point[0] == 0 || !self.lines[point[0] - 1].step;
        let number = 1 + self.lines[..point[0]]
            .iter()
            .rev()
            .take_while(|line| line.step)
            .count();
        if first && out.ends_with('.') {
            out.pop();
            out.push(':');
        }
        let gap = if out.is_empty() { "" } else { "\n" };
        format!("{out}{gap}{number}. {text}")
    }

    /// What to ask a model, each text to be sent beside `prompt_instructions`, the most useful
    /// last ones first. `leads` is for a model whose first line can be trusted, and `whole` for
    /// one that writes all of it at once.
    pub fn asks(&self, leads: bool, whole: bool) -> Vec<String> {
        if self.lines.is_empty() || self.lines.iter().all(|line| line.text.ends_with('?')) {
            return Vec::new();
        }
        // Little is left to say better in a few words, and nobody waits for it.
        if self.is_one_line() {
            return Vec::new();
        }
        if whole {
            return vec![self.ask(Part::Whole, 0..self.lines.len())];
        }
        let mut asks: Vec<String> = self
            .groups()
            .into_iter()
            .map(|group| self.ask(Part::Lines, group))
            .collect();
        if leads
            // Steps say what to do by themselves.
            && !self.lines.iter().take(2).any(|line| line.step)
            && !lines::announces_with_words(&self.lines[0].text)
        {
            // The last lines are still good in the speaker's words when time runs out.
            asks.insert(asks.len().saturating_sub(1), self.asks_for_lead());
        }
        asks
    }

    /// The first line a model wrote before the speaker was done, when what came after leaves it
    /// right. The model need not be asked for another one.
    pub fn early_lead<'a>(&self, answer: impl Fn(&str) -> Option<&'a str>) -> Option<String> {
        let turns = |line: &Line| {
            takes_back(&line.text)
                || words_of(&line.text).iter().any(|word| {
                    matches!(
                        word.lower.as_str(),
                        "actually" | "instead" | "rather" | "wait" | "forget"
                    )
                })
        };
        let count = self.lines.len();
        (count.div_ceil(2)..count)
            .rev()
            .take_while(|&end| !turns(&self.lines[end]))
            .filter_map(|end| answer(&self.ask(Part::Lead, 0..end)))
            .find_map(|wrote| Checked::new(&self.lines).lead(wrote))
    }

    /// The request for the first line alone.
    pub fn asks_for_lead(&self) -> String {
        self.ask(Part::Lead, 0..self.lines.len())
    }

    /// Whether it is a request of a few words, which nobody should wait for.
    pub fn is_short(&self) -> bool {
        !self.lines.is_empty() && self.count() <= ONE_LINE
    }

    fn count(&self) -> usize {
        self.lines.iter().map(Line::words).sum()
    }

    /// The prompt with what a model answered. `answer` gives the answer to a text from `asks`.
    pub fn with_answers<'a>(
        &self,
        leads: bool,
        whole: bool,
        answer: impl Fn(&str) -> Option<&'a str>,
    ) -> PromptRewrite {
        let mut checked = Checked::new(&self.lines);
        let asks = self.asks(leads, whole);
        if asks.len() == 1 && asks[0] == self.ask(Part::Whole, 0..self.lines.len()) {
            let Some(wrote) = answer(&asks[0]) else {
                return self.by_rules(None);
            };
            return self.with_whole(wrote, checked);
        }
        let mut items = Vec::new();
        let mut at = 0;
        for group in self.groups() {
            items.extend(self.rule_items(at..group.start));
            at = group.end;
            match answer(&self.ask(Part::Lines, group.clone())) {
                Some(wrote) => items.extend(checked.lines(wrote, group)),
                None => items.extend(self.rule_items(group)),
            }
        }
        items.extend(self.rule_items(at..self.lines.len()));
        let ask = self.asks_for_lead();
        let lead = if asks.contains(&ask) {
            match answer(&ask) {
                Some(wrote) => checked.lead(wrote),
                None => self.early_lead(&answer),
            }
        } else {
            None
        };
        self.finished(lead, items, &checked)
    }

    fn with_whole(&self, wrote: &str, mut checked: Checked<'_>) -> PromptRewrite {
        let all = 0..self.lines.len();
        let (first, rest) = wrote.trim().split_once('\n').unwrap_or((wrote.trim(), ""));
        if rest.trim().is_empty() || ask::is_item(first) {
            let items = checked.lines(wrote, all);
            return self.finished(None, items, &checked);
        }
        let (lead, items) = checked.whole(first, rest, all);
        self.finished(lead, items, &checked)
    }

    fn by_rules(&self, refused: Option<RejectReason>) -> PromptRewrite {
        PromptRewrite {
            text: self.text(),
            used: false,
            refused,
        }
    }

    fn finished(
        &self,
        lead: Option<String>,
        items: Vec<Out>,
        checked: &Checked<'_>,
    ) -> PromptRewrite {
        // With every line as the speaker said it, the rules know best what belongs together.
        let as_said = items.len() == self.lines.len()
            && items
                .iter()
                .zip(&self.lines)
                .all(|(item, line)| item.text == line.text);
        let used = items.iter().any(|item| item.by_model);
        if lead.is_none() && (!used || as_said) {
            return PromptRewrite {
                used,
                ..self.by_rules(checked.refused)
            };
        }
        PromptRewrite {
            text: self.assemble(lead, items),
            used: true,
            refused: checked.refused,
        }
    }

    fn is_one_line(&self) -> bool {
        let apart = match &self.lines[..] {
            [_] => return true,
            // "My order. One large pizza and two salads." says nothing of its topic.
            [topic, line] if topic.topic => {
                wishes(&line.text)
                    || words_of(&line.text)
                        .iter()
                        .any(|word| is_a_finite_verb(&word.lower))
            }
            [one, two] => one.step || two.step,
            _ => true,
        };
        !apart && self.count() <= ONE_LINE
    }

    fn one_line(&self) -> String {
        let mut text = self.lines[0].text.clone();
        for line in &self.lines[1..] {
            text = format!("{text} {}", line.joined);
        }
        if self.open && text.ends_with('.') {
            text.pop();
        }
        text
    }

    fn ask(&self, part: Part, range: Range<usize>) -> String {
        let lines: Vec<&str> = self.lines[range]
            .iter()
            .map(|line| line.text.as_str())
            .collect();
        ask::about(part, &lines.join("\n"))
    }

    /// The lines a model writes together. Where a group ends depends only on what is before it
    /// and on the line after it, so the first groups stay the same while the speaker goes on.
    fn groups(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        let mut words = 0;
        for (at, line) in self.lines.iter().enumerate() {
            if line.step || (line.topic && at == 0) || self.introduces_steps(at) {
                words = MOST;
                continue;
            }
            let count = line.words();
            let full = words >= ENOUGH || words + count > MOST;
            match out.last_mut() {
                Some(group) if group.end == at && (!full || takes_back(&line.text)) => {
                    group.end = at + 1;
                    words += count;
                }
                _ => {
                    out.push(at..at + 1);
                    words = count;
                }
            }
        }
        out
    }

    /// "Do this in this order:" before the steps.
    fn introduces_steps(&self, at: usize) -> bool {
        self.lines.get(at + 1).is_some_and(|next| next.step)
            && !self.lines[at].step
            && (self.lines[at].text.ends_with(':') || points_at_steps(&self.lines[at].text))
    }

    fn rule_items(&self, range: Range<usize>) -> Vec<Out> {
        range
            .map(|at| Out {
                text: self.lines[at].text.clone(),
                from: vec![at],
                step: self.lines[at].step,
                by_model: false,
            })
            .collect()
    }

    /// The first line and the lines under it. Steps with nothing before them need none. Without a
    /// model's first line the speaker's own words say what to do.
    fn assemble(&self, lead: Option<String>, mut items: Vec<Out>) -> String {
        items.retain(|item| {
            !item.from.iter().all(|&at| self.lines[at].topic && at == 0) || item.from.is_empty()
        });
        let summed_up = lead.is_some();
        let lead = lead.unwrap_or_else(|| self.lead_of(&mut items));
        let (lead, items) = without_doubles(lead, items, summed_up);
        let mut out = lead;
        if items.first().is_some_and(|item| item.step) && out.ends_with('.') {
            out.pop();
            out.push(':');
        }
        let mut number = 0;
        for item in &items {
            if !out.is_empty() {
                out.push('\n');
            }
            if item.step {
                number += 1;
                out.push_str(&format!("{number}. "));
            } else {
                number = 0;
                out.push_str("- ");
            }
            out.push_str(&item.text);
        }
        out
    }

    fn lead_of(&self, items: &mut Vec<Out>) -> String {
        if self.lines[0].topic {
            // What to do about it stands below. "Work on the search" would be an order nobody gave.
            let name = self.lines[0].text.trim_end_matches(['.', ':']);
            return format!("{}:", capitalized(name));
        }
        let fits = |item: &Out| !item.step && item.text.split_whitespace().count() <= LONGEST_LEAD;
        // Steps with nothing before them: "Write that into the readme" says what they are for.
        if items.first().is_some_and(|item| item.step) {
            let points = items
                .iter()
                .position(|item| fits(item) && is_order(&item.text) && points_at_steps(&item.text));
            return match points {
                Some(at) => items.remove(at).text.replacen(" that ", " this ", 1),
                None => String::new(),
            };
        }
        let asks = |item: &Out| {
            fits(item)
                && !item.text.ends_with('?')
                && is_order(&item.text)
                && !check::rules_out(&item.text)
                && stands_alone(&item.text)
                && check::names_something(&item.text)
        };
        // "I really like the new settings. One thing though, ..."
        // "I'm on the train, so just quickly. The build is red."
        let beside = |text: &str| check::only_praises(text) || check::only_excuses(text);
        if items.len() > 1
            && beside(&items[0].text)
            && fits(&items[1])
            && !check::opens_with_a_pronoun(&items[1].text)
        {
            return items.remove(1).text;
        }
        let aside = |item: &Out| item.from.iter().any(|&at| self.lines[at].aside);
        let first = &items[0];
        let at = if wishes(&first.text) || first.text.ends_with('?') || fits(first) {
            0
        } else {
            // Only the first thing asked for is surely the main one.
            items
                .iter()
                .position(|item| check::asks(&item.text) || item.text.ends_with('?'))
                .filter(|&at| asks(&items[at]) && !aside(&items[at]))
                .unwrap_or(0)
        };
        items.remove(at).text
    }
}

/// The words of a line in another language, each sentence on its own line.
fn laid_out(words: &str) -> String {
    let sentences: Vec<&str> = words
        .split('\n')
        .flat_map(crate::accept::split_sentences)
        .map(|sentence| sentence.text)
        .filter(|text| text.contains(char::is_alphanumeric))
        .collect();
    let count: usize = words.split_whitespace().count();
    if words.contains('\n') || sentences.len() < 2 || (sentences.len() == 2 && count <= ONE_LINE) {
        return words.to_owned();
    }
    let mut out = ended(sentences[0]);
    for sentence in &sentences[1..] {
        out.push_str("\n- ");
        out.push_str(&ended(sentence));
    }
    out
}

/// "Do that in this order", "Write that into the readme".
fn points_at_steps(text: &str) -> bool {
    let words = words_of(text);
    words.iter().take(4).any(|word| {
        matches!(
            word.lower.as_str(),
            "this" | "that" | "these" | "it" | "following"
        )
    }) && (is_order(text) || text.to_lowercase().contains("order"))
}

/// The line names what it is about, so it can stand before the others. "Stop the deploy if it's
/// still running" has named it before the "it".
fn stands_alone(text: &str) -> bool {
    let words = words_of(text);
    let named = words
        .windows(2)
        .position(|two| {
            matches!(two[0].lower.as_str(), "the" | "a" | "an" | "my" | "our")
                && !is_empty_word(&two[1].lower)
        })
        .unwrap_or(words.len());
    !words[..named].iter().any(|word| {
        matches!(
            word.lower.as_str(),
            "it" | "its"
                | "it's"
                | "that"
                | "that's"
                | "this"
                | "them"
                | "they"
                | "those"
                | "these"
                | "there"
                | "then"
                | "both"
                | "one"
                | "ones"
                | "instead"
                | "also"
        )
    })
}

/// "No, at 9", "Or not two, more like four": it belongs to the line before it.
fn takes_back(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    let comma = |at: usize| {
        words
            .get(at)
            .is_some_and(|word| text[word.end..].starts_with(','))
    };
    match (word(0), word(1)) {
        // "Wait, one more thing."
        ("wait", "one" | "another") => false,
        ("no" | "wait" | "sorry", _) => comma(0) || matches!(word(1), "wait" | "sorry" | "no"),
        ("or", "no" | "not" | "rather" | "actually") => true,
        ("actually", "no" | "wait") => true,
        // "Actually, keep it." "Actually, the header is wrong too" goes on.
        ("actually", _)
            if words::is_order(text)
                && !words
                    .iter()
                    .any(|w| matches!(w.lower.as_str(), "also" | "too")) =>
        {
            true
        }
        ("actually", _) => {
            words.iter().skip(1).take(3).any(|word| {
                matches!(
                    word.lower.as_str(),
                    "it" | "that" | "them" | "not" | "don't"
                )
            }) && !words[1..]
                .iter()
                .any(|word| is_a_finite_verb(&word.lower) && word.lower != "don't")
        }
        ("hold" | "hang", "on") | ("scratch", "that") | ("never", "mind") => true,
        ("on", "second") => matches!(word(2), "thought" | "thoughts"),
        // "Not five, more like three." "Not delete, pause." adds to what was said.
        ("not", _) => comma(1) && matches!(word(2), "but" | "more" | "like" | "rather"),
        _ => false,
    }
}

/// The first line and the others without a line that only says again what another one says. Two
/// lines about the same things may still say two things ("Between the header and the first card
/// there is too much space", "Between the cards it's okay"), so of the speaker's own lines only one
/// said again word for word goes. `summed_up`: a model wrote the first line from the others.
fn without_doubles(mut lead: String, items: Vec<Out>, summed_up: bool) -> (String, Vec<Out>) {
    let twice = |one: &Out, other: &str| {
        check::parts(other)
            .iter()
            .any(|part| check::is_said_again(&one.text, part))
    };
    let mut out: Vec<Out> = Vec::with_capacity(items.len());
    for (at, item) in items.iter().enumerate() {
        if item.step {
            out.push(item.clone());
            continue;
        }
        let later = items[at + 1..]
            .iter()
            .any(|other| !other.step && twice(item, &other.text));
        if later || twice(item, &lead) || out.iter().any(|other| twice(item, &other.text)) {
            continue;
        }
        if summed_up && check::asks(&item.text) {
            if check::is_all_in(&item.text, &lead) || check::only_points_back(&item.text, &lead) {
                continue;
            }
            // "I need a script that finds doubles" and "Write a script that finds doubles in
            // downloads": the fuller one says what to do.
            if out.is_empty()
                && check::is_all_in(&lead.replace(" also ", " "), &item.text)
                && item.text.split_whitespace().count() <= LONGEST_LEAD + 4
                && (is_order(&item.text) || !is_order(&lead))
            {
                lead.clone_from(&item.text);
                continue;
            }
        }
        out.push(item.clone());
    }
    (lead, out)
}
