//! Which rules have anything to read. One scan over the words finds the cue words of every
//! rule, and a rule with no cue in the text does not run: most dictations hold no spoken
//! command, letter run or list marker, and those rules then cost nothing.

/// A set of rules, one bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cues(u16);

impl Cues {
    pub const SPELLING: Cues = Cues(1);
    pub const YEARS: Cues = Cues(1 << 1);
    pub const BREAKS: Cues = Cues(1 << 2);
    pub const QUOTES: Cues = Cues(1 << 3);
    pub const NUMBERS: Cues = Cues(1 << 4);
    pub const LISTS: Cues = Cues(1 << 5);
    pub const NAMES: Cues = Cues(1 << 6);
    pub const UNITS: Cues = Cues(1 << 7);
    pub const RUNS: Cues = Cues(1 << 8);
    pub const CODE: Cues = Cues(1 << 9);
    /// A number in digits.
    pub const DIGITS: Cues = Cues(1 << 10);

    const fn with(self, other: Cues) -> Cues {
        Cues(self.0 | other.0)
    }

    pub fn has(self, rule: Cues) -> bool {
        self.0 & rule.0 != 0
    }
}

const COUNT: Cues = Cues::NUMBERS
    .with(Cues::YEARS)
    .with(Cues::LISTS)
    .with(Cues::RUNS);
/// The second word of "two fifty five" and "three oh two".
const TENS: Cues = COUNT.with(Cues::UNITS);
const ORDINAL: Cues = Cues::NUMBERS.with(Cues::LISTS);
const DATE: Cues = Cues::NUMBERS.with(Cues::YEARS);
const MONEY: Cues = Cues::NUMBERS.with(Cues::UNITS);

/// Cue words in lower case, sorted for a binary search, and the rules that read them.
const WORDS: &[(&str, Cues)] = &[
    ("aitch", Cues::SPELLING),
    ("am", Cues::NUMBERS),
    ("april", DATE),
    ("ar", Cues::SPELLING),
    ("august", DATE),
    ("ay", Cues::SPELLING),
    ("billion", Cues::NUMBERS),
    ("bullet", Cues::LISTS),
    ("call", Cues::CODE),
    ("called", Cues::CODE),
    ("camel", Cues::CODE),
    ("cee", Cues::SPELLING),
    ("cent", MONEY),
    ("cents", MONEY),
    ("claud", Cues::NAMES),
    ("clawed", Cues::NAMES),
    ("cloud", Cues::NAMES),
    ("dash", Cues::CODE),
    ("december", DATE),
    ("dee", Cues::SPELLING),
    ("dollar", Cues::NUMBERS),
    ("dollars", Cues::NUMBERS),
    ("dot", Cues::CODE),
    ("ee", Cues::SPELLING),
    ("ef", Cues::SPELLING),
    ("eff", Cues::SPELLING),
    ("eight", COUNT),
    ("eighteen", COUNT),
    ("eighteenth", Cues::NUMBERS),
    ("eighth", ORDINAL),
    ("eighthly", Cues::LISTS),
    ("eightieth", Cues::NUMBERS),
    ("eighty", TENS),
    ("el", Cues::SPELLING),
    ("eleven", COUNT),
    ("eleventh", Cues::NUMBERS),
    ("ell", Cues::SPELLING),
    ("em", Cues::SPELLING),
    ("en", Cues::SPELLING),
    ("ess", Cues::SPELLING),
    ("february", DATE),
    ("fifteen", COUNT),
    ("fifteenth", Cues::NUMBERS),
    ("fifth", ORDINAL),
    ("fifthly", Cues::LISTS),
    ("fiftieth", Cues::NUMBERS),
    ("fifty", TENS),
    ("finally", Cues::LISTS),
    ("first", ORDINAL),
    ("firstly", Cues::LISTS),
    ("five", COUNT),
    ("fortieth", Cues::NUMBERS),
    ("forty", TENS),
    ("four", COUNT),
    ("fourteen", COUNT),
    ("fourteenth", Cues::NUMBERS),
    ("fourth", ORDINAL),
    ("fourthly", Cues::LISTS),
    ("gpt", Cues::NAMES),
    ("hog", Cues::NAMES),
    ("hook", Cues::CODE),
    ("hooks", Cues::CODE),
    ("host", Cues::CODE),
    ("hub", Cues::NAMES),
    ("hundred", Cues::NUMBERS),
    ("hyphen", Cues::CODE),
    ("january", DATE),
    ("july", DATE),
    ("june", DATE),
    ("k", Cues::UNITS),
    ("kebab", Cues::CODE),
    ("lastly", Cues::LISTS),
    ("line", Cues::BREAKS),
    ("localhost", Cues::CODE),
    ("march", DATE),
    ("may", DATE),
    ("million", Cues::NUMBERS),
    ("named", Cues::CODE),
    ("nine", COUNT),
    ("nineteen", COUNT),
    ("nineteenth", Cues::NUMBERS),
    ("ninetieth", Cues::NUMBERS),
    ("ninety", TENS),
    ("ninth", ORDINAL),
    ("ninthly", Cues::LISTS),
    ("november", DATE),
    ("npm", Cues::CODE),
    ("npx", Cues::CODE),
    ("number", Cues::LISTS),
    ("o", Cues::UNITS),
    ("october", DATE),
    ("oh", Cues::UNITS),
    ("one", COUNT),
    ("paragraph", Cues::BREAKS),
    ("paren", Cues::QUOTES),
    ("parentheses", Cues::QUOTES),
    ("parenthesis", Cues::QUOTES),
    ("pascal", Cues::CODE),
    ("percent", Cues::NUMBERS),
    ("pm", Cues::NUMBERS),
    ("pnpm", Cues::CODE),
    ("point", Cues::NUMBERS),
    ("port", Cues::CODE),
    ("ports", Cues::CODE),
    ("quotation", Cues::QUOTES),
    ("quotations", Cues::QUOTES),
    ("quote", Cues::QUOTES),
    ("quotes", Cues::QUOTES),
    ("script", Cues::NAMES),
    ("second", ORDINAL),
    ("secondly", Cues::LISTS),
    ("september", DATE),
    ("seven", COUNT),
    ("seventeen", COUNT),
    ("seventeenth", Cues::NUMBERS),
    ("seventh", ORDINAL),
    ("seventhly", Cues::LISTS),
    ("seventieth", Cues::NUMBERS),
    ("seventy", TENS),
    ("six", COUNT),
    ("sixteen", COUNT),
    ("sixteenth", Cues::NUMBERS),
    ("sixth", ORDINAL),
    ("sixthly", Cues::LISTS),
    ("sixtieth", Cues::NUMBERS),
    ("sixty", TENS),
    ("slash", Cues::CODE),
    ("snake", Cues::CODE),
    ("ten", COUNT),
    ("tenth", ORDINAL),
    ("tenthly", Cues::LISTS),
    ("third", ORDINAL),
    ("thirdly", Cues::LISTS),
    ("thirteen", COUNT),
    ("thirteenth", Cues::NUMBERS),
    ("thirtieth", Cues::NUMBERS),
    ("thirty", TENS),
    ("thousand", Cues::NUMBERS),
    ("three", COUNT),
    ("twelfth", Cues::NUMBERS),
    ("twelve", COUNT),
    ("twentieth", Cues::NUMBERS),
    ("twenty", TENS),
    ("two", COUNT),
    ("underscore", Cues::CODE),
    ("unquote", Cues::QUOTES),
    ("vee", Cues::SPELLING),
    ("wye", Cues::SPELLING),
    ("x", Cues::UNITS),
    ("zed", Cues::SPELLING),
    ("zee", Cues::SPELLING),
    ("zero", TENS),
];

/// The rules that have a cue in `text`.
pub(super) fn cues(text: &str) -> Cues {
    let mut found = Cues(0);
    let mut lower = [0u8; 16];
    let mut single_letter_before = false;
    for chunk in text.split_whitespace() {
        let word = chunk.trim_matches(|c: char| !c.is_alphanumeric());
        let single_letter = word.len() == 1 && word.as_bytes()[0].is_ascii_alphabetic();
        // "A, fix the header."
        if single_letter && chunk.len() > 1 {
            found = found.with(Cues::LISTS);
        }
        // Two letters in a row may start a spelling.
        if single_letter && single_letter_before {
            found = found.with(Cues::SPELLING);
        }
        single_letter_before = single_letter;
        if word.bytes().any(|b| b.is_ascii_digit()) {
            found = found.with(ORDINAL).with(Cues::RUNS).with(Cues::DIGITS);
            continue;
        }
        // "Billing at example.com" and "camelCase user id".
        if word.len() > 4 && word.contains(['.', 'C', 'c']) {
            let lower = word.to_ascii_lowercase();
            if lower.contains('.') || ["camelcase", "pascalcase"].contains(&lower.as_str()) {
                found = found.with(Cues::CODE);
            }
        }
        // "C-O-M-A"
        if word.len() >= 3 && word.as_bytes()[1] == b'-' {
            found = found.with(Cues::SPELLING);
        }
        // "twenty-four" holds two cue words.
        for part in word.split('-') {
            let Some(lower) = lower.get_mut(..part.len()) else {
                continue;
            };
            if !part.is_ascii() {
                continue;
            }
            lower.copy_from_slice(part.as_bytes());
            lower.make_ascii_lowercase();
            // Every cue word is ASCII, so the lowered bytes are a str.
            let key = std::str::from_utf8(lower).unwrap_or_default();
            if let Ok(at) = WORDS.binary_search_by(|(w, _)| (*w).cmp(key)) {
                found = found.with(WORDS[at].1);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_words_are_sorted_for_binary_search() {
        assert!(WORDS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn finds_the_rules_a_dictation_needs() {
        let plain = cues("I think we should wait until the numbers come in.");
        assert_eq!(plain, Cues(0));
        let busy = cues("Here's three things. One, quote hi unquote. New paragraph. Caitlin K A I");
        for rule in [
            Cues::LISTS,
            Cues::NUMBERS,
            Cues::QUOTES,
            Cues::BREAKS,
            Cues::SPELLING,
        ] {
            assert!(busy.has(rule));
        }
        assert!(cues("comma C-O-M-A").has(Cues::SPELLING));
        assert!(cues("at 3.30pm").has(Cues::NUMBERS));
        assert!(cues("in twenty twenty four").has(Cues::YEARS));
        assert!(cues("twenty-four hours").has(Cues::NUMBERS));
        assert!(cues("ask chat GPT").has(Cues::NAMES));
    }
}
