//! The words of a sentence without their punctuation, and small patterns to hold them against.

pub(super) struct Words<'a> {
    /// In lower case, without apostrophes, and as it was written, with its punctuation.
    all: Vec<(String, &'a str)>,
}

const HESITATIONS: &[&str] = &["um", "uh", "uhm", "umm", "er", "erm", "hmm", "hm", "ah"];

impl<'a> Words<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let outer = |c: char| !c.is_alphanumeric() && !matches!(c, '@' | '%' | '$' | '€' | '#');
        let all = text
            .split(|c: char| c.is_whitespace() || matches!(c, '—' | '–' | '…'))
            .map(|written| (written.trim_matches(outer), written))
            .filter(|(word, _)| !word.is_empty())
            .map(|(word, written)| {
                let low: String = word
                    .chars()
                    .filter(|c| !matches!(c, '\'' | '’' | '‘' | '`'))
                    .flat_map(char::to_lowercase)
                    .collect();
                // "p.m" of "p.m."
                let low = match &*low {
                    "a.m" => "am".to_owned(),
                    "p.m" => "pm".to_owned(),
                    _ => low.replace(".m", "m"),
                };
                (low, written)
            })
            .filter(|(low, _)| !HESITATIONS.contains(&&**low))
            .collect();
        Self { all }
    }

    pub(super) fn len(&self) -> usize {
        self.all.len()
    }

    /// "" after the end.
    pub(super) fn at(&self, at: usize) -> &str {
        self.all.get(at).map_or("", |(low, _)| low)
    }

    /// "Reminder: call the bank."
    pub(super) fn pauses_before(&self, at: usize) -> bool {
        at > 0
            && self
                .all
                .get(at - 1)
                .is_some_and(|(_, written)| written.ends_with([':', ',', '.', ';']))
    }

    /// Whether these words stand at `at`, and where they end.
    pub(super) fn reads(&self, at: usize, words: &str) -> Option<usize> {
        let mut end = at;
        for word in words.split(' ') {
            if self.at(end) != word {
                return None;
            }
            end += 1;
        }
        Some(end)
    }

    /// The words from `from` to before `to`, as they were written.
    pub(super) fn written(&self, from: usize, to: usize) -> String {
        let words: Vec<_> = self.all[from.min(to)..to]
            .iter()
            .map(|(_, word)| *word)
            .collect();
        let words = words.join(" ");
        let around =
            |c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '-') || c.is_control();
        words.trim_matches(around).to_owned()
    }

    pub(super) fn has(&self, word: &str) -> bool {
        self.all.iter().any(|(low, _)| low == word)
    }

    /// Where `pattern` ends when it starts at `at`, the furthest. In a pattern `|` separates words
    /// of which one stands there, `_` joins several, and `?` after them says that they may be missing.
    pub(super) fn follows(&self, at: usize, pattern: &str) -> Option<usize> {
        let parts: Vec<&str> = pattern.split(' ').collect();
        self.follow(at, &parts)
    }

    fn follow(&self, at: usize, parts: &[&str]) -> Option<usize> {
        let Some((part, rest)) = parts.split_first() else {
            return Some(at);
        };
        let optional = part.strip_suffix('?');
        let without = optional.and_then(|_| self.follow(at, rest));
        optional
            .unwrap_or(part)
            .split('|')
            .filter_map(|words| self.reads(at, &words.replace('_', " ")))
            .filter_map(|end| self.follow(end, rest))
            .chain(without)
            .max()
    }

    /// Those from `from` to before `to`, for `are`.
    pub(super) fn part(&self, from: usize, to: usize) -> Words<'static> {
        let all = &self.all[from.min(to)..to];
        Words {
            all: all.iter().map(|(low, _)| (low.clone(), "")).collect(),
        }
    }

    /// All of them together are one of the patterns.
    pub(super) fn are(&self, patterns: &[&str]) -> bool {
        patterns
            .iter()
            .any(|pattern| self.follows(0, pattern) == Some(self.len()))
    }
}

/// A count in digits or in words, up to 9999.
pub(super) fn number(words: &Words, at: usize) -> Option<(i64, usize)> {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 4] = ["twenty", "thirty", "forty", "fifty"];
    let small = |word: &str| SMALL.iter().position(|it| *it == word);
    let tens = |word: &str| {
        TENS.iter()
            .position(|it| *it == word)
            .map(|at| at * 10 + 20)
    };
    let word = words.at(at);
    if word.len() <= 4
        && !word.is_empty()
        && word.bytes().all(|b| b.is_ascii_digit())
        && let Ok(number) = word.parse()
    {
        return Some((number, at + 1));
    }
    if let Some(number) = small(word) {
        return Some((number as i64, at + 1));
    }
    if let Some((ten, one)) = word.split_once('-') {
        let one = small(one).filter(|one| (1..10).contains(one))?;
        return Some(((tens(ten)? + one) as i64, at + 1));
    }
    if word == "sixty" {
        return Some((60, at + 1));
    }
    let ten = tens(word)?;
    match small(words.at(at + 1)).filter(|one| (1..10).contains(one)) {
        Some(one) => Some(((ten + one) as i64, at + 2)),
        None => Some((ten as i64, at + 1)),
    }
}
