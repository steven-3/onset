//! A dictation as a prompt for an AI assistant. A short request is one paragraph, a few things to do
//! are one plain line and a list, and what tells more is paragraphs, one for each point
//! (`points.rs`). The rules write it by themselves (`lines.rs`). A language
//! model says the lines the way people type (`ask.rs`), and each line it writes is used only
//! when it says what was said, no more and no less (`check.rs`).

mod ask;
mod check;
mod layout;
mod lines;
mod points;
mod words;

use crate::accept::{RejectReason, capitalized};
use crate::smart::Formatting;
use check::{Checked, Out};
use layout::Block;
use lines::{Line, ended, lines};
use std::ops::Range;
use words::{is_a_finite_verb, is_order, wishes, words_of};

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
        self.laid_out()
    }

    /// The speaker's lines, each once, as `layout.rs` puts them on the page.
    fn laid_out(&self) -> String {
        // A step is done as often as it was said.
        let plain: Vec<usize> = (0..self.lines.len())
            .filter(|&at| !self.lines[at].step && !self.lines[at].topic)
            .collect();
        let texts: Vec<&str> = plain
            .iter()
            .map(|&at| self.lines[at].text.as_str())
            .collect();
        let once = check::said_once(&texts);
        let kept = |at: &usize| plain.binary_search(at).map_or(true, |at| once[at]);
        let said = |lines: &[usize]| {
            let lines: Vec<usize> = lines.iter().copied().filter(kept).collect();
            (!lines.is_empty()).then(|| self.said_together(&lines))
        };
        let mut out = String::new();
        for block in layout::blocks(&self.lines) {
            let gap = if out.is_empty() { "" } else { "\n\n" };
            match block {
                Block::Paragraph(lines) => {
                    if let Some(text) = said(&lines) {
                        out = format!("{out}{gap}{text}");
                    }
                }
                Block::List(lead, items) => {
                    let mut lines: Vec<String> = Vec::new();
                    if let Some(mut text) = said(&lead) {
                        let steps = items.first().is_some_and(|item| self.lines[item[0]].step);
                        let last = lead.last().map_or("", |&at| self.lines[at].text.as_str());
                        let named = lead == [0] && self.lines[0].topic;
                        let few = text.split_whitespace().count() <= LONGEST_LEAD;
                        if (named || (steps && few) || lines::announced_count(last).is_some())
                            && text.ends_with('.')
                        {
                            text.pop();
                            text.push(':');
                        }
                        // A paragraph that does not lead to the steps stands apart from them.
                        if steps && !text.ends_with(':') {
                            text.push('\n');
                        }
                        lines.push(if named { capitalized(&text) } else { text });
                    }
                    let mut number = 0;
                    for item in &items {
                        let Some(text) = said(item) else { continue };
                        if self.lines[item[0]].step {
                            number += 1;
                            lines.push(format!("{number}. {text}"));
                        } else {
                            lines.push(format!("- {}", self.without_but(item[0], text)));
                        }
                    }
                    out = format!("{out}{gap}{}", lines.join("\n"));
                }
            }
        }
        out
    }

    /// Below another item, a "but" at the start of one has nothing to turn against.
    fn without_but(&self, at: usize, text: String) -> String {
        let line = &self.lines[at];
        match text.strip_prefix(&line.joined) {
            Some(rest) => format!("{}{rest}", line.text),
            None => text,
        }
    }

    /// The lines of a point as the speaker said them. A "but" at its start stays: without it,
    /// what is said against something reads as the next thing to do.
    fn said_together(&self, point: &[usize]) -> String {
        let first = &self.lines[point[0]];
        let mut out = if first.joined.starts_with("But ") && point[0] > 0 {
            first.joined.clone()
        } else {
            first.text.clone()
        };
        for (&before, &at) in point.iter().zip(&point[1..]) {
            let line = &self.lines[at];
            // "The search: it's better, but not great."
            if first.topic && at == point[1] {
                let name = out.trim_end_matches(['.', ':']);
                out = format!("{name}: {}", lines::decapitalized(&line.text));
                continue;
            }
            if before + 1 == at {
                line.add_to(&mut out);
            } else {
                out = format!("{out} {}", line.joined);
            }
        }
        out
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
            text: match lead {
                Some(lead) => self.assemble(lead, items),
                None => self.with_lines(&items).laid_out(),
            },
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

    /// The draft with a model's words in place of the speaker's lines.
    fn with_lines(&self, items: &[Out]) -> Self {
        let lines = items
            .iter()
            .filter_map(|item| {
                let line = self.lines.get(*item.from.first()?)?;
                let own = item.text == line.text;
                Some(Line {
                    text: item.text.clone(),
                    joined: if own { &line.joined } else { &item.text }.clone(),
                    goes_on: line.goes_on.clone().filter(|_| own),
                    ..line.clone()
                })
            })
            .collect();
        Self {
            lines,
            ..self.clone()
        }
    }

    /// The first line a model wrote and the lines under it.
    fn assemble(&self, lead: String, mut items: Vec<Out>) -> String {
        items.retain(|item| {
            !item.from.iter().all(|&at| self.lines[at].topic && at == 0) || item.from.is_empty()
        });
        let (lead, items) = without_doubles(lead, items, true);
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
