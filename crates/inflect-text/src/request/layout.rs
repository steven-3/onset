//! How the points of a prompt stand on the page. What somebody tells is paragraphs, and only
//! things that stand beside each other are a list: things to do, things the speaker counted
//! ("two bugs", "the first one ..., the second one ...") and steps in their order. In doubt it is
//! a paragraph, which reads as it was said. Nothing is moved.

use super::check::{asks, is_all_of_it, rules_out};
use super::lines::{Line, announced_count};
use super::points::{
    LONG_POINT, in_a_row, opens_a_point, opens_with_a_thing, points, points_back,
    wants_something_made,
};
use super::words::{is_order, wishes, words_of};

/// Up to this many words, one, two or three points need no list.
const SHORT: usize = 45;
/// A point of this many words tells something, and is no item of a list.
const TOLD: usize = 25;
/// Counted points longer than this on average are read as paragraphs.
const LONG_ITEM: usize = 32;
/// A paragraph ends at the next point after this many words.
const PARAGRAPH: usize = 66;
/// A paragraph of fewer words is none.
const FEW: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Block {
    Paragraph(Vec<usize>),
    /// The lines before a list and its items.
    List(Vec<usize>, Vec<Vec<usize>>),
}

pub(super) fn blocks(lines: &[Line]) -> Vec<Block> {
    let points = points(lines);
    let page = Page { lines };
    if let Some(blocks) = page.with_steps(&points).or_else(|| page.counted(&points)) {
        return blocks;
    }
    page.free(&points)
}

struct Page<'a> {
    lines: &'a [Line],
}

type Points = [Vec<usize>];

impl Page<'_> {
    fn words(&self, point: &[usize]) -> usize {
        point.iter().map(|&k| self.lines[k].words()).sum()
    }

    /// The words in points long enough to tell something.
    fn told(&self, points: &Points) -> usize {
        points
            .iter()
            .map(|point| self.words(point))
            .filter(|&words| words >= TOLD)
            .sum()
    }

    fn mostly_told(&self, points: &Points) -> bool {
        self.told(points) * 2 >= points.iter().map(|point| self.words(point)).sum()
    }

    fn first(&self, point: &[usize]) -> &Line {
        &self.lines[point[0]]
    }

    fn with_steps(&self, points: &Points) -> Option<Vec<Block>> {
        let is_step = |point: &Vec<usize>| self.first(point).step;
        let from = points.iter().position(is_step)?;
        let count = points[from..].iter().take_while(|p| is_step(p)).count();
        Some(self.around(points, from, from + count))
    }

    /// The points before a list, the list under its last line, and the points after it.
    fn around(&self, points: &Points, from: usize, to: usize) -> Vec<Block> {
        let mut out = self.paragraphs(&points[..from]);
        let lead = match out.pop() {
            Some(Block::Paragraph(lead)) => lead,
            _ => Vec::new(),
        };
        // "I need two things:" stands alone below a longer paragraph.
        let mut lead = lead;
        if let Some(&last) = lead.last()
            && lead.len() > 1
            && announced_count(&self.lines[last].text).is_some()
            && self.words(&lead) > TOLD
        {
            lead.pop();
            out.push(Block::Paragraph(std::mem::replace(&mut lead, vec![last])));
        }
        out.push(Block::List(lead, points[from..to].to_vec()));
        if to < points.len() {
            out.extend(self.paragraphs(&points[to..]));
        }
        out
    }

    /// "I have two bugs. ... ...", "There are four comments. The first one ... The second one ..."
    fn counted(&self, points: &Points) -> Option<Vec<Block>> {
        let row = in_a_row(self.lines);
        let nth = |point: &Vec<usize>| row[point[0]];
        let average = |items: &Points| {
            items.iter().map(|item| self.words(item)).sum::<usize>() / items.len().max(1)
        };
        if let Some(from) = points.iter().position(|point| nth(point) == Some(0)) {
            let count = (0..)
                .take_while(|&k| points.get(from + k).is_some_and(|p| nth(p) == Some(k)))
                .count();
            let items = &points[from..from + count];
            // "The first one is right. The second one is wrong." needs no list.
            let says_enough = items.iter().filter(|item| self.words(item) > 6).count() * 2 > count;
            if from > 0 && count > 1 && says_enough && average(items) <= LONG_ITEM {
                return Some(self.around(points, from, from + count));
            }
        }
        for (at, point) in points.iter().enumerate() {
            let Some(count) = announced_count(&self.lines[*point.last()?].text) else {
                continue;
            };
            let after = points.len() - at - 1;
            // "A few notes." does not say how many. Long ones after it are told, not listed.
            if count.is_none() && self.mostly_told(&points[at + 1..]) {
                continue;
            }
            let count = count.unwrap_or(after);
            if after < 2 || after < count || (at > 0 && count == after && after > 5) {
                continue;
            }
            let to = at + 1 + count;
            let items = &points[at + 1..to];
            // What comes after the counted points must be something else for certain. Otherwise
            // the last of them would lose its end.
            let is_else = |point: &Vec<usize>| {
                let first = self.first(point);
                opens_a_point(&first.text)
                    || super::points::ordinal(&first.text).is_some()
                    || (asks_now(&first.text)
                        && !items.iter().any(|item| is_order(&self.first(item).text)))
                    || self.closes(point[0])
            };
            let to = match points.get(to) {
                Some(next) if !is_else(next) => points.len(),
                _ => to,
            };
            if average(&points[at + 1..to]) <= LONG_ITEM {
                return Some(self.around(points, at + 1, to));
            }
        }
        None
    }

    /// Whether the line at `at` asks about everything before it: "Does that make sense?"
    fn closes(&self, at: usize) -> bool {
        let line = &self.lines[at];
        // "When you're done with that, compare the two."
        let when_done = ["When ", "Once "]
            .iter()
            .any(|word| line.text.starts_with(word))
            && opens_a_point(&line.text);
        at > 0 && (when_done || (self.lines.len() - at <= 3 && is_all_of_it(&line.text)))
    }

    fn free(&self, points: &Points) -> Vec<Block> {
        let whole = self.joined(points);
        let count: usize = self.lines.iter().map(Line::words).sum();
        let topic = self.lines[0].topic;
        let said = whole.len() - usize::from(topic);
        if (said <= 1 && count <= LONG_POINT) || (said <= 3 && count <= SHORT && !topic) {
            return vec![Block::Paragraph((0..self.lines.len()).collect())];
        }
        // "First topic, the letter. ... Second topic, the shop. ..."
        let in_topics = in_a_row(self.lines).iter().any(Option::is_some);
        (!in_topics)
            .then(|| self.listed(points))
            .flatten()
            .unwrap_or_else(|| self.paragraphs(points))
    }

    /// A list, when the points stand beside each other.
    fn listed(&self, points: &Points) -> Option<Vec<Block>> {
        let first = self.lines.first()?;
        // "Let me tell you what happened yesterday."
        if opens_talk(&first.text) && !first.text.ends_with('?') {
            return None;
        }
        // "Write an ad for a baker." What comes next says how, also when it is a fact.
        let one_order = first.topic
            || (!opens_talk(&first.text) && is_order(&first.text))
            || wants_something_made(first);
        let says_what_to_do = one_order || (!opens_talk(&first.text) && wishes(&first.text));
        // "The room is booked until six. Can you find another one?" stands beside nothing.
        let asks_in = |point: &Vec<usize>| {
            point.iter().any(|&k| {
                let text = &self.lines[k].text;
                asks(text) && !(text.ends_with('?') && point[0] != k)
            })
        };
        // What is said about all of it stands below the list.
        let end = (1..self.lines.len()).find(|&at| self.closes(at));
        let mut below = Vec::new();
        let mut points: Vec<Vec<usize>> = points.to_vec();
        if let Some(end) = end {
            below = (end..self.lines.len()).collect();
            for point in &mut points {
                point.retain(|&at| at < end);
            }
            points.retain(|point| !point.is_empty());
        }
        let mut from = if says_what_to_do {
            1
        } else {
            1 + points[1..]
                .iter()
                .take_while(|point| !asks_in(point))
                .count()
        };
        // "Make this bigger. One more thing, ... One more thing, ...": the first is one of them.
        let beside = points[1..].iter().filter(|p| self.first(p).aside).count();
        if is_order(&first.text) && beside * 2 > points.len() - 1 {
            from = 0;
        }
        let items = points.get(from..)?;
        let words = |points: &Points| points.iter().map(|p| self.words(p)).sum::<usize>();
        let told = self.told(items);
        let all = if says_what_to_do {
            words(&points)
        } else {
            words(items)
        };
        let tells_first = !says_what_to_do && words(&points[..from]) > words(items);
        // Without an order at the start, most of the items have to ask for something.
        let to_do = items.iter().filter(|item| asks_in(item)).count();
        let stand_beside = if one_order {
            items.len() >= 2
        } else {
            items.len() >= 3 && to_do * 2 > items.len()
        };
        if !stand_beside || told * 2 >= all || tells_first {
            return None;
        }
        // "... and that you can draw it. Find me ten names that have that. No made up words. ..."
        if !says_what_to_do
            && items.len() > 3
            && words(&points[..from]) > TOLD
            && wants_something_made(self.first(&items[0]))
        {
            let mut out = self.paragraphs(&points[..from]);
            out.push(Block::List(items[0].clone(), items[1..].to_vec()));
            if !below.is_empty() {
                out.push(Block::Paragraph(below));
            }
            return Some(out);
        }
        let mut out = if from == 0 {
            vec![Block::List(Vec::new(), items.to_vec())]
        } else {
            self.around(&points, from, points.len())
        };
        if !below.is_empty() {
            out.push(Block::Paragraph(below));
        }
        Some(out)
    }

    /// The points with the halves of a long sentence in one.
    fn joined(&self, points: &Points) -> Vec<Vec<usize>> {
        let mut out: Vec<Vec<usize>> = Vec::new();
        for point in points {
            match out.last_mut() {
                Some(before) if self.first(point).goes_on.is_some() => before.extend(point),
                _ => out.push(point.clone()),
            }
        }
        out
    }

    /// Points as paragraphs. One ends where the speaker goes on to something else, where what
    /// was told turns into what to do about it, and where it gets too long to read.
    fn paragraphs(&self, points: &Points) -> Vec<Block> {
        // "Does that make sense?" may begin a paragraph.
        let points: Vec<Vec<usize>> = self
            .joined(points)
            .into_iter()
            .flat_map(|mut point| {
                let end = (1..point.len()).find(|&k| self.closes(point[k]));
                let rest = end.map(|k| point.split_off(k));
                std::iter::once(point).chain(rest)
            })
            .collect();
        let row = in_a_row(self.lines);
        let thoughts = points
            .first()
            .is_some_and(|point| point.iter().any(|&k| has_thoughts(&self.lines[k].text)));
        let mut out: Vec<Vec<usize>> = Vec::new();
        for (at, point) in points.iter().enumerate() {
            let words = self.words(point);
            let left: usize = points[at..].iter().map(|p| self.words(p)).sum();
            let Some(last) = out.last_mut() else {
                out.push(point.clone());
                continue;
            };
            let so_far = self.words(last);
            let before = &points[at - 1];
            let first = self.first(point);
            let only_a_topic = last.len() == 1 && self.first(last).topic;
            // "The offline part is nice. ... The search is a mess. ..."
            let next_thing = opens_with_a_thing(&first.text)
                && words >= FEW
                && (thoughts
                    || (opens_with_a_thing(&self.first(before).text)
                        && point.len() > 1
                        && before.len() > 1));
            // "Don't fix that yet" still speaks of what was told.
            let begins = |k: usize| {
                let text = &self.lines[k].text;
                asks_now(text) && !(rules_out(text) && points_back(text))
            };
            let asks_at = point.iter().position(|&k| begins(k));
            let told: usize = point[..asks_at.unwrap_or(0)]
                .iter()
                .map(|&k| self.lines[k].words())
                .sum();
            let told_before = !last
                .iter()
                .rev()
                .take(1)
                .any(|&k| asks_now(&self.lines[k].text));
            let turns = asks_at.is_some() && told <= FEW && told_before && so_far >= TOLD;
            let goes_elsewhere = first.aside
                || first.follows && so_far >= FEW
                || opens_a_point(&first.text)
                || row[point[0]].is_some_and(|nth| nth > 0) && so_far >= FEW && words >= FEW
                || next_thing;
            let too_long = so_far + words > PARAGRAPH
                && so_far >= FEW
                && (words >= FEW || so_far >= LONG_POINT);
            if !only_a_topic && (goes_elsewhere || (turns && left >= 8) || too_long) {
                out.push(point.clone());
            } else {
                last.extend(point);
            }
            // "... wrong everywhere else. Fix that. Don't make it slower.": the order begins a
            // paragraph, also when it points back.
            let Some(last) = out.last_mut() else {
                continue;
            };
            let from = last.len() - point.len();
            let turn = (from.max(1)..last.len()).find(|&at| {
                let k = last[at];
                begins(k)
                    && !self.lines[k].text.ends_with('?')
                    && !begins(last[at - 1])
                    && self.lines[k].goes_on.is_none()
                    && self.words(&last[..at]) >= SHORT
                    && self.words(&last[at..]) + left - words >= 8
            });
            if let Some(at) = turn {
                let rest = last.split_off(at);
                out.push(rest);
            }
        }
        out.into_iter().map(Block::Paragraph).collect()
    }
}

/// "I have some thoughts", "a few notes on the draft": each is a paragraph of its own.
fn has_thoughts(text: &str) -> bool {
    let words = words_of(text);
    words.windows(2).any(|two| {
        matches!(two[0].lower.as_str(), "some" | "few" | "couple" | "of")
            && matches!(
                two[1].lower.as_str(),
                "thoughts" | "things" | "notes" | "remarks" | "comments" | "points" | "issues"
            )
    })
}

/// "Let me tell you what happened", "let me think out loud": nobody is asked for anything yet.
fn opens_talk(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    (word(0) == "let" && word(1) == "me")
        || (text.ends_with('?') && !(matches!(word(0), "can" | "could") && word(1) == "you"))
}

/// The line asks for something now: an order, a question, a wish.
fn asks_now(text: &str) -> bool {
    let lower = text.replace('’', "'").to_lowercase();
    !opens_talk(text) && is_order(text)
        || text.ends_with('?')
        || [
            "i want ",
            "i'd like ",
            "i need ",
            "what i want ",
            "what i need ",
        ]
        .iter()
        .any(|wish| lower.starts_with(wish))
}
