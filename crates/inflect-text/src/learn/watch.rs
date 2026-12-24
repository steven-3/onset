//! Follows the text Onset inserted while the user goes on in the field, and says when they have
//! corrected a name in it. The platform reads the text around the insertion and tells when the
//! field is gone (`inflect_core::PastedField`); everything that has to be decided is here, and
//! none of it needs a real field.
//!
//! People type before and after the insertion, change other words, and send the message. So the
//! insertion is found again by its own words and by the ones around it, each change is looked at
//! by itself, and one that could be read in two ways teaches nothing.

use super::CorrectionCandidate;
use super::judge::{Word, judge, words};
use inflect_core::FieldText;
use std::ops::Range;
use std::time::{Duration, Instant};

/// How much is read on each side of the insertion, in UTF-16 units.
const REACH: usize = 48;
/// The longest insertion that is followed, in UTF-16 units.
const LONGEST: usize = 4_000;
/// How much of the paragraph next to the insertion finds the place again where the two meet, in
/// characters.
const EDGE: usize = 24;
/// How long a changed word stays the same, with the cursor still in it, before it counts as
/// finished. People stop in the middle of a name to think how it goes on.
const SETTLED: Duration = Duration::from_secs(3);
/// How long ago the last change must be when the field is lost, as by sending the message, in an
/// app that tells about every change. A shorter time could mean that the last letters of the word
/// were never seen. Nobody types two letters and sends in this time.
const SEEN_WHOLE: Duration = Duration::from_millis(80);
/// How long a word must have been seen the same when the app does not tell, and letters could have
/// been typed since the last look.
const SEEN_TWICE: Duration = Duration::from_millis(900);

/// A correction somebody made in the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noticed {
    pub correction: CorrectionCandidate,
    /// It can only be another spelling. Otherwise the user put other words in the place of a term
    /// that was named in `Watched::knows`, and nothing is known about them.
    pub is_spelling: bool,
    /// The user went on changing the word that taught something last. This is what it should have
    /// taught.
    pub replaces_last: bool,
}

/// What a look at the field found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// The insertion is still there. Corrections that are finished, if any.
    There(Vec<Noticed>),
    /// The insertion is not there any more, or cannot be told from other text. Corrections that
    /// were finished when it went. Nothing more will come.
    Gone(Vec<Noticed>),
}

/// The insertion, and what has been seen of it.
pub struct Watched {
    inserted: String,
    /// The words of the insertion and around it, as they were when it was new.
    old: Vec<Word>,
    /// `old` as it reads now that some words were corrected, for finding it again.
    current: Vec<String>,
    /// Which of `old` are the insertion's, and where each starts in it, in UTF-16 units.
    ours: Range<usize>,
    offsets: Vec<usize>,
    /// Where the insertion starts and how long it was, in UTF-16 units.
    start: usize,
    length: usize,
    changes: Vec<Change>,
    taught: Vec<(Range<usize>, CorrectionCandidate)>,
    /// The terms the vocabulary may have written into the insertion.
    terms: Vec<String>,
    is_told: bool,
    edges: Edges,
}

/// The ends of the paragraphs right before and behind the insertion and of the ones in it, when the
/// app reads them without a space between: Chromium leaves paragraph breaks out of its text.
#[derive(Default)]
struct Edges {
    before: Option<String>,
    behind: Option<String>,
    /// The end of each paragraph of the insertion and the start of the next one.
    inside: Vec<(String, String)>,
}

/// A change that will teach something once it is finished.
struct Change {
    /// The words of `old` that were changed.
    at: Range<usize>,
    correction: CorrectionCandidate,
    is_spelling: bool,
    since: Instant,
    last_seen: Instant,
    /// The cursor is not at the word any more.
    left: bool,
}

/// A change in one look, with the bytes of the field's text that hold it now.
struct Judged {
    at: Range<usize>,
    correction: CorrectionCandidate,
    is_spelling: bool,
    bytes: Range<usize>,
}

impl Watched {
    /// Where to look for `inserted` just after the paste, when the cursor stands behind it.
    /// `None` when it is too long to follow.
    pub fn first_range(inserted: &str, cursor: usize) -> Option<Range<usize>> {
        let length = utf16(inserted);
        (length <= LONGEST).then(|| cursor.saturating_sub(length + REACH)..cursor + REACH)
    }

    /// Finds `inserted` in what the field holds. `None` while it is not there.
    pub fn find(inserted: &str, field: &FieldText) -> Option<Self> {
        let wanted = words(inserted);
        let edges = Edges::of(inserted.trim(), field);
        let old = whole_words(field, &edges);
        if wanted.is_empty() || wanted.len() > old.len() {
            return None;
        }
        let cursor = cursor_byte(field);
        let is_here = |at: &usize| {
            wanted
                .iter()
                .zip(&old[*at..])
                .all(|(wanted, word)| wanted.text == word.text)
        };
        // The same words can stand there twice. The new ones end at the cursor.
        let from = (0..=old.len() - wanted.len())
            .filter(is_here)
            .min_by_key(|at| {
                let end = old[at + wanted.len() - 1].end;
                cursor.map_or(0, |cursor| end.abs_diff(cursor))
            })?;
        let ours = from..from + wanted.len();
        let (first, last) = (&old[ours.start], &old[ours.end - 1]);
        let offset = |byte: usize| utf16(&field.text[first.start..byte]);
        Some(Self {
            inserted: inserted.trim().to_owned(),
            offsets: old[ours.clone()].iter().map(|w| offset(w.start)).collect(),
            start: field.start + utf16(&field.text[..first.start]),
            length: offset(last.end),
            current: old.iter().map(|w| w.text.clone()).collect(),
            old,
            ours,
            changes: Vec::new(),
            taught: Vec::new(),
            terms: Vec::new(),
            is_told: false,
            edges,
        })
    }

    /// The terms of the vocabulary, to notice when one was written that was not meant.
    pub fn knows(&mut self, terms: impl IntoIterator<Item = String>) {
        self.terms = terms
            .into_iter()
            .filter(|term| self.inserted.contains(term.as_str()))
            .collect();
    }

    /// The app tells about changes as they happen, and each is followed by a look at once.
    pub fn app_tells(&mut self) {
        self.is_told = true;
    }

    /// What to read of the field next: the insertion, and a little on each side.
    pub fn range(&self) -> Range<usize> {
        self.start.saturating_sub(REACH)..self.start + self.length + 2 * REACH
    }

    /// What to read to find `earlier`, a text that went into the field before this one.
    pub fn range_before(&self, earlier: &str) -> Option<Range<usize>> {
        let length = utf16(earlier);
        (length <= LONGEST)
            .then(|| self.start.saturating_sub(length + LONGEST)..self.start + self.length + REACH)
    }

    /// Whether a change waits to be finished, so the next look should come soon.
    pub fn is_waiting(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn look(&mut self, field: &FieldText, now: Instant) -> Look {
        let new = whole_words(field, &self.edges);
        let same = same_words(&self.current, &new);
        let ours_kept = same
            .iter()
            .filter(|(old, _)| self.ours.contains(old))
            .count();
        // A word or two alone in a field have nothing around them to be found by.
        let alone = self.ours.len() <= 2 && self.old.len() == self.ours.len();
        if new.is_empty() || (ours_kept * 3 < self.ours.len() && ours_kept == same.len() && !alone)
        {
            return Look::Gone(self.lost(now));
        }
        self.follow(&same, &new, field);

        let hunks = hunks(&same, self.old.len(), new.len());
        let ours_changed: usize = hunks
            .iter()
            .filter(|(old, _)| self.is_ours(old))
            .map(|(old, _)| old.len())
            .sum();
        // Somebody writes it anew.
        if self.ours.len() >= 6 && ours_changed * 2 > self.ours.len() {
            self.changes.clear();
            return Look::There(Vec::new());
        }

        let cursor = cursor_byte(field);
        let mut changes = Vec::new();
        for (old, now_at) in hunks {
            if old.is_empty() || !self.is_ours(&old) {
                continue;
            }
            for judged in self.judged(old, &new[now_at]) {
                let Judged {
                    at,
                    correction,
                    is_spelling,
                    bytes,
                } = judged;
                if self
                    .taught
                    .iter()
                    .any(|(was, taught)| *was == at && *taught == correction)
                {
                    continue;
                }
                let since = self
                    .changes
                    .iter()
                    .find(|c| c.at == at && c.correction == correction)
                    .map_or(now, |c| c.since);
                changes.push(Change {
                    at,
                    correction,
                    is_spelling,
                    since,
                    last_seen: now,
                    // At either end of the word somebody may still be typing it.
                    left: cursor.is_some_and(|at| at < bytes.start || at > bytes.end),
                });
            }
        }
        self.changes = changes;
        Look::There(self.finished(|change| {
            change.left || now.saturating_duration_since(change.since) >= SETTLED
        }))
    }

    /// The user left the field, and the last look saw it as they left it.
    pub fn left(&mut self) -> Vec<Noticed> {
        self.finished(|_| true)
    }

    /// The field is lost, and could not be read as it went. A word counts unless its last letters
    /// may have been typed after the last look.
    pub fn lost(&mut self, now: Instant) -> Vec<Noticed> {
        let told = self.is_told;
        self.finished(|change| {
            change.left
                || change.last_seen.saturating_duration_since(change.since) >= SEEN_TWICE
                || (told && now.saturating_duration_since(change.since) >= SEEN_WHOLE)
        })
    }

    fn is_ours(&self, old: &Range<usize>) -> bool {
        old.start >= self.ours.start && old.end <= self.ours.end
    }

    /// What the words `new` in place of `old` teach.
    fn judged(&self, old: Range<usize>, new: &[Word]) -> Vec<Judged> {
        let judge = |old: Range<usize>, new: &[Word]| -> Option<Judged> {
            let words = &self.old[old.clone()];
            let correction = judge(words, new, &self.inserted);
            let is_spelling = correction.is_some();
            Some(Judged {
                at: old,
                correction: correction.or_else(|| self.not_the_term(words, new))?,
                is_spelling,
                bytes: new.first()?.start..new.last()?.end,
            })
        };
        if let Some(found) = judge(old.clone(), new) {
            return vec![found];
        }
        // Two words next to each other were changed, and one of them is a name.
        if old.len() == new.len() {
            return old
                .zip(new)
                .filter_map(|(at, word)| judge(at..at + 1, std::slice::from_ref(word)))
                .collect();
        }
        // Text typed right behind the insertion, or right before it, is not a part of it.
        if new.len() > 1 {
            let counts = [old.len(), 1, 2, 3].into_iter().filter(|&n| n < new.len());
            for count in counts {
                let behind = (old.end == self.ours.end).then(|| &new[..count]);
                let before = (old.start == self.ours.start).then(|| &new[new.len() - count..]);
                if let Some(found) = [behind, before]
                    .into_iter()
                    .flatten()
                    .find_map(|new| judge(old.clone(), new))
                {
                    return vec![found];
                }
            }
        }
        Vec::new()
    }

    /// `new` in the place of a term the vocabulary may have written.
    fn not_the_term(&self, old: &[Word], new: &[Word]) -> Option<CorrectionCandidate> {
        let joined = |words: &[Word]| -> String {
            let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            let phrase = words.join(" ");
            phrase.strip_suffix("'s").unwrap_or(&phrase).to_owned()
        };
        let heard = joined(old);
        (new.len() <= 4 && self.terms.contains(&heard)).then(|| CorrectionCandidate {
            heard,
            replacement: joined(new),
        })
    }

    /// Keeps up with text typed before the insertion, which moves it.
    fn follow(&mut self, same: &[(usize, usize)], new: &[Word], field: &FieldText) {
        if let Some((old, now)) = same.iter().find(|(old, _)| self.ours.contains(old)) {
            let at = field.start + utf16(&field.text[..new[*now].start]);
            self.start = at.saturating_sub(self.offsets[old - self.ours.start]);
        }
    }

    fn finished(&mut self, is_finished: impl Fn(&Change) -> bool) -> Vec<Noticed> {
        let mut out = Vec::new();
        for change in std::mem::take(&mut self.changes) {
            if !is_finished(&change) {
                self.changes.push(change);
                continue;
            }
            let Change {
                at,
                correction,
                is_spelling,
                ..
            } = change;
            let replaces_last = self.taught.last().is_some_and(|(last, _)| *last == at);
            if replaces_last {
                self.taught.pop();
            }
            // Later looks find the word by its new spelling.
            if at.len() == 1 && !correction.replacement.contains(' ') {
                self.current[at.start] = with_new_spelling(&self.old[at.start].text, &correction);
            }
            self.taught.push((at, correction.clone()));
            out.push(Noticed {
                correction,
                is_spelling,
                replaces_last,
            });
        }
        out
    }
}

/// The word as it stands in the field after `correction`: "Katelyn's" is "Kaitlyn's" now.
fn with_new_spelling(old: &str, correction: &CorrectionCandidate) -> String {
    match old.strip_prefix(correction.heard.as_str()) {
        Some("s") => format!("{}'s", correction.replacement),
        Some(rest) => format!("{}{rest}", correction.replacement),
        None => correction.replacement.clone(),
    }
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Where the cursor is in the text that was read.
fn cursor_byte(field: &FieldText) -> Option<usize> {
    let mut left = field.cursor?.checked_sub(field.start)?;
    for (byte, c) in field.text.char_indices() {
        if left == 0 {
            return Some(byte);
        }
        left = left.saturating_sub(c.len_utf16());
    }
    (left == 0).then_some(field.text.len())
}

impl Edges {
    /// `inserted` ends at the cursor. A letter or a mark right against it is another paragraph's.
    fn of(inserted: &str, field: &FieldText) -> Self {
        let mut inside = Vec::new();
        let mut whole = String::with_capacity(inserted.len());
        for line in inserted.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if !whole.is_empty() {
                inside.push((last_of(&whole).to_owned(), first_of(line).to_owned()));
            }
            whole.push_str(line);
        }
        // Either the app reads the breaks, or it leaves out every one.
        let (inserted, inside) = if !inside.is_empty() && field.text.contains(&whole) {
            (whole.as_str(), inside)
        } else {
            (inserted, Vec::new())
        };
        let around = || {
            let (until, behind) = field.text.split_at(cursor_byte(field)?);
            let before = until.trim_end().strip_suffix(inserted)?;
            Some((until, before, behind))
        };
        let Some((until, before, behind)) = around() else {
            return Self {
                inside,
                ..Self::default()
            };
        };
        Self {
            before: before
                .ends_with(|c: char| !c.is_whitespace())
                .then(|| last_of(before).to_owned()),
            behind: (until.trim_end() == until && behind.starts_with(char::is_alphanumeric))
                .then(|| first_of(behind).to_owned()),
            inside,
        }
    }

    /// Where the paragraphs meet in `text`, in bytes.
    fn places(&self, text: &str) -> Vec<usize> {
        let before = self.before.as_deref();
        let before = before.and_then(|edge| Some(text.find(edge)? + edge.len()));
        let behind = self.behind.as_deref().and_then(|edge| text.rfind(edge));
        let mut places: Vec<usize> = before.into_iter().chain(behind).collect();
        // A name at either side may have been corrected, so one of the two is enough.
        let mut from = 0;
        for (end, start) in &self.inside {
            let rest = &text[from..];
            let place = rest
                .find(&format!("{end}{start}"))
                .map(|at| at + end.len())
                .or_else(|| rest.find(start.as_str()).filter(|_| start.len() > 3))
                .or_else(|| Some(rest.find(end.as_str()).filter(|_| end.len() > 3)? + end.len()));
            if let Some(place) = place {
                from += place;
                places.push(from);
            }
        }
        places.sort_unstable();
        places
    }
}

fn first_of(text: &str) -> &str {
    let end = text.char_indices().nth(EDGE);
    &text[..end.map_or(text.len(), |(at, _)| at)]
}

fn last_of(text: &str) -> &str {
    let first = text.char_indices().rev().take(EDGE).last();
    &text[first.map_or(0, |(at, _)| at)..]
}

/// The words of what was read, without the ones cut at its ends.
fn whole_words(field: &FieldText, edges: &Edges) -> Vec<Word> {
    let mut found = Vec::new();
    let mut from = 0;
    for to in edges
        .places(&field.text)
        .into_iter()
        .chain([field.text.len()])
    {
        found.extend(words(&field.text[from..to]).into_iter().map(|word| Word {
            start: from + word.start,
            end: from + word.end,
            ..word
        }));
        from = to;
    }
    if field.start > 0 {
        if field.text.starts_with(|c: char| !c.is_whitespace()) && !found.is_empty() {
            found.remove(0);
        } else if let Some(first) = found.first_mut() {
            first.starts_sentence = field.text.starts_with('\n');
        }
    }
    if !field.at_end && field.text.ends_with(|c: char| !c.is_whitespace()) {
        found.pop();
    }
    found
}

/// The longest run of words both have in the same order, as pairs of places.
pub(super) fn same_words(old: &[String], new: &[Word]) -> Vec<(usize, usize)> {
    let is_same = |(old, new): &(&String, &Word)| **old == new.text;
    let head = old.iter().zip(new).take_while(is_same).count();
    let (old_rest, new_rest) = (&old[head..], &new[head..]);
    let tail = old_rest
        .iter()
        .rev()
        .zip(new_rest.iter().rev())
        .take_while(is_same)
        .count();
    let old_mid = &old_rest[..old_rest.len() - tail];
    let new_mid = &new_rest[..new_rest.len() - tail];

    let mut pairs: Vec<(usize, usize)> = (0..head).map(|i| (i, i)).collect();
    let width = new_mid.len() + 1;
    let mut best = vec![0u16; (old_mid.len() + 1) * width];
    for i in (0..old_mid.len()).rev() {
        for j in (0..new_mid.len()).rev() {
            best[i * width + j] = if old_mid[i] == new_mid[j].text {
                best[(i + 1) * width + j + 1] + 1
            } else {
                best[(i + 1) * width + j].max(best[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old_mid.len() && j < new_mid.len() {
        if old_mid[i] == new_mid[j].text {
            pairs.push((head + i, head + j));
            i += 1;
            j += 1;
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs.extend((0..tail).map(|k| (old.len() - tail + k, new.len() - tail + k)));
    pairs
}

/// The stretches between the words that stayed.
pub(super) fn hunks(
    same: &[(usize, usize)],
    old_len: usize,
    new_len: usize,
) -> Vec<(Range<usize>, Range<usize>)> {
    let mut out = Vec::new();
    let (mut old_at, mut new_at) = (0, 0);
    for &(old, new) in same.iter().chain([&(old_len, new_len)]) {
        if old > old_at || new > new_at {
            out.push((old_at..old, new_at..new));
        }
        (old_at, new_at) = (old + 1, new + 1);
    }
    out
}
