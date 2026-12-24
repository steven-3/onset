//! How a word sounds when an English speaker reads it, and how far apart two of them are. A name a
//! recognizer does not know comes out as words that sound like it ("kay delay" for "Kdele", "clawed"
//! for "Claude"), so what was heard and what was meant are compared by sound and not by letters.
//!
//! The rules read spelling well enough for comparing two readings by the same rules, and no better.
//! A vowel counts little, because English spelling says little about it.

/// The longest phrase that is compared, in sounds.
const LONGEST: usize = 48;

/// The sounds of a phrase. Consonants are capitals (`X` sh, `C` ch, `J` j, `0` th, `Q` ng), vowels
/// are the other marks: `i` see, `I` sit, `e` bed, `E` day, `a` cat, `A` law and lot, `o` go,
/// `u` too, `U` cup, `1` my, `2` now, `3` boy, `@` the vowel nobody hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sounds {
    marks: [u8; LONGEST],
    len: u8,
}

impl Sounds {
    pub(crate) fn new() -> Self {
        Self {
            marks: [0; LONGEST],
            len: 0,
        }
    }

    pub(crate) fn of(phrase: &str) -> Self {
        let mut out = Self::new();
        for word in phrase.split(|c: char| !c.is_alphanumeric() && c != '\'') {
            out.say(word);
        }
        out
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.marks[..usize::from(self.len)]
    }

    pub(crate) fn extend(&mut self, other: &Self) {
        for &mark in other.as_bytes() {
            self.push(mark);
        }
    }

    fn push(&mut self, mark: u8) {
        let at = usize::from(self.len);
        // Two of the same are said as one, across words too: "note taker".
        if at < LONGEST && (at == 0 || self.marks[at - 1] != mark) {
            self.marks[at] = mark;
            self.len += 1;
        }
    }

    fn push_all(&mut self, marks: &str) {
        marks.bytes().for_each(|mark| self.push(mark));
    }

    /// How much there is to hear, in hundredths of a consonant.
    pub(crate) fn weight(&self) -> u32 {
        self.as_bytes().iter().map(|&m| weight(m)).sum()
    }

    pub(crate) fn consonants(&self) -> usize {
        self.as_bytes().iter().filter(|&&m| !is_vowel(m)).count()
    }

    /// Adds how `word` is read. Digits are read one by one, and so are the letters of a word
    /// written in capitals that nobody could say ("GHL").
    pub(crate) fn say(&mut self, word: &str) {
        let letters: Vec<u8> = crate::learn::plain_letters(word).into_bytes();
        let has_digit = word.bytes().any(|b| b.is_ascii_digit());
        let is_spelled = !letters.is_empty()
            && (letters.len() == 1
                || (letters.len() <= 4
                    && word.chars().all(|c| !c.is_lowercase())
                    && !letters.iter().any(|b| b"aeiouy".contains(b))));
        if is_spelled || has_digit {
            for c in word.chars() {
                match c.to_ascii_lowercase() {
                    c @ '0'..='9' => self.push_all(DIGITS[usize::from(c as u8 - b'0')]),
                    c @ 'a'..='z' if is_spelled || letters.len() <= 2 => {
                        self.push_all(LETTERS[usize::from(c as u8 - b'a')]);
                    }
                    _ => {}
                }
            }
            if !is_spelled && letters.len() > 2 {
                self.read(&letters);
            }
            return;
        }
        let word = std::str::from_utf8(&letters).unwrap_or_default();
        match IRREGULAR.binary_search_by_key(&word, |(word, _)| word) {
            Ok(at) => self.push_all(IRREGULAR[at].1),
            Err(_) => self.read(&letters),
        }
    }

    fn read(&mut self, w: &[u8]) {
        let mut i = 0;
        while i < w.len() {
            i += self.read_at(w, i);
        }
    }

    /// Reads the sound that starts at letter `i`, and says how many letters it took.
    fn read_at(&mut self, w: &[u8], i: usize) -> usize {
        let rest = &w[i..];
        let next = rest.get(1).copied().unwrap_or(0);
        let last = i + 1 == w.len();
        let vowel = |b: u8| b"aeiouy".contains(&b);
        let soft = |b: u8| b"eiy".contains(&b);
        let after_vowel = i > 0 && vowel(w[i - 1]);
        let starts = |s: &str| rest.starts_with(s.as_bytes());
        let is_end = |s: &str| rest == s.as_bytes();
        if vowel(rest[0]) {
            return self.read_vowel(w, i);
        }
        let mut take = |marks: &str, letters: usize| {
            self.push_all(marks);
            letters
        };
        if i == 0 {
            for (silent, marks) in [
                ("kn", "N"),
                ("gn", "N"),
                ("pn", "N"),
                ("ps", "S"),
                ("wr", "R"),
                ("pt", "T"),
                ("x", "Z"),
                ("cz", "C"),
                ("sch", "X"),
            ] {
                if starts(silent) {
                    return take(marks, silent.len());
                }
            }
        }
        match rest[0] {
            b'b' if last && i > 0 && w[i - 1] == b'm' => 1,
            b'b' => take("B", 1),
            b'c' if starts("chr") || starts("chl") => take("K", 2),
            b'c' if next == b'h' => take("C", 2),
            b'c' if next == b'k' => take("K", 2),
            b'c' if starts("cia") || starts("cio") => take("X", 2),
            b'c' if soft(next) => take("S", 1),
            b'c' => take("K", 1),
            b'd' if next == b'g' && rest.get(2).is_some_and(|&b| soft(b)) => take("J", 2),
            b'd' => take("D", 1),
            b'f' => take("F", 1),
            b'g' if next == b'h' => {
                if after_vowel {
                    2
                } else {
                    take("G", 2)
                }
            }
            b'g' if next == b'u' && rest.get(2).is_some_and(|&b| vowel(b)) => take("G", 2),
            b'g' if is_end("gn") || is_end("gne") => take("N", rest.len()),
            b'g' if soft(next) && next != b'i' => take("J", 1),
            b'g' => take("G", 1),
            b'h' if (i == 0 || after_vowel) && vowel(next) => take("H", 1),
            b'h' => 1,
            b'j' => take("J", 1),
            b'k' => take("K", 1),
            b'l' if next == b'k' && after_vowel && is_end("lk") => take("K", 2),
            b'l' => take("L", 1),
            b'm' => take("M", 1),
            b'n' if next == b'g' && !rest.get(2).is_some_and(|&b| soft(b)) => take("Q", 2),
            b'n' if matches!(next, b'k' | b'x')
                || starts("nc") && !soft(w[i + 1..][1..].first().copied().unwrap_or(b'a')) =>
            {
                take("Q", 1)
            }
            b'n' => take("N", 1),
            b'p' if next == b'h' => take("F", 2),
            b'p' => take("P", 1),
            b'q' if is_end("que") => take("K", 3),
            b'q' if next == b'u' => take("KW", 2),
            b'q' if next == b'w' => take("KW", 2),
            b'q' => take("K", 1),
            b'r' => take("R", 1),
            b's' if next == b'h' => take("X", 2),
            b's' if starts("sch") => take("SK", 3),
            b's' if starts("sc") && rest.get(2).is_some_and(|&b| soft(b)) => take("S", 2),
            b's' if starts("ssion") => take("X", 3),
            b's' if starts("sion") || starts("sure") => take("J", 2),
            b's' if last && i > 0 && !b"ptkfcs".contains(&w[i - 1]) && w[i - 1] != b'u' => {
                take("Z", 1)
            }
            b's' if after_vowel && vowel(next) => take("Z", 1),
            b's' => take("S", 1),
            b't' if starts("tch") => take("C", 3),
            b't' if next == b'h' => take("0", 2),
            b't' if starts("tion") || starts("tia") || starts("tio") => take("X", 2),
            b't' if starts("ture") => take("C@R", 4),
            b't' => take("T", 1),
            b'v' => take("V", 1),
            b'w' if after_vowel => 1,
            b'w' if next == b'h' => take("W", 2),
            b'w' => take("W", 1),
            b'x' => take("KS", 1),
            b'z' => take("Z", 1),
            _ => 1,
        }
    }

    fn read_vowel(&mut self, w: &[u8], i: usize) -> usize {
        let rest = &w[i..];
        let next = rest.get(1).copied().unwrap_or(0);
        let vowel = |b: u8| b"aeiouy".contains(&b);
        let earlier = w[..i].iter().any(|&b| vowel(b));
        let mut take = |marks: &str, letters: usize| {
            self.push_all(marks);
            letters
        };
        if i == 0 && rest[0] == b'y' && vowel(next) {
            return take("Y", 1);
        }
        for (letters, marks) in LONG_VOWELS {
            if rest.starts_with(letters.as_bytes()) {
                return take(marks, letters.len());
            }
        }
        for (letters, marks) in LAST_VOWELS {
            if rest == letters.as_bytes() && (earlier || i > 0) {
                return take(marks, letters.len());
            }
        }
        // "ow" is said both ways, and goes as in "snow" at the end of a longer word.
        if rest.starts_with(b"ow") {
            let mark = if rest.len() == 2 && w.len() > 3 {
                "o"
            } else {
                "2"
            };
            return take(mark, 2);
        }
        if rest.len() == 1 {
            return match rest[0] {
                b'e' if earlier => 1,
                b'e' | b'i' => take("i", 1),
                b'a' if earlier => take("@", 1),
                b'a' => take("A", 1),
                b'o' => take("o", 1),
                b'u' => take("u", 1),
                _ if earlier => take("i", 1),
                _ => take("1", 1),
            };
        }
        // An e at the end makes the vowel before it long: "note", "prime".
        let long = rest.len() >= 3
            && !vowel(next)
            && (rest[2..] == *b"e" || rest[2..] == *b"es" || rest[2..] == *b"ed")
            && !matches!(next, b'x' | b'w');
        let before_r = next == b'r';
        let mark = match rest[0] {
            b'e' if rest == b"ed" && i > 1 => {
                // "clawed", but "wanted".
                return if matches!(w[i - 1], b't' | b'd') {
                    take("I", 1)
                } else {
                    1
                };
            }
            b'e' if rest == b"es" && i > 1 && !b"sxzc".contains(&w[i - 1]) => return 1,
            b'a' if long && !before_r => "E",
            b'e' if long => "i",
            b'i' | b'y' if long => "1",
            b'o' if long => "o",
            b'u' if long => "u",
            b'a' if before_r || rest.starts_with(b"al") && rest.len() < 5 => "A",
            b'e' | b'i' | b'u' | b'y' if before_r => "@",
            b'o' if before_r => "o",
            b'a' => "a",
            b'e' => "e",
            b'i' | b'y' => "I",
            b'o' => "A",
            _ => "U",
        };
        take(mark, 1)
    }
}

/// Vowels written with several letters, longer ones first.
const LONG_VOWELS: &[(&str, &str)] = &[
    ("eigh", "E"),
    ("augh", "A"),
    ("ough", "A"),
    ("ious", "i@S"),
    ("eau", "o"),
    ("igh", "1"),
    ("ous", "@S"),
    ("air", "eR"),
    ("ear", "iR"),
    ("oor", "oR"),
    ("our", "oR"),
    ("aw", "A"),
    ("au", "A"),
    ("ai", "E"),
    ("ay", "E"),
    ("ee", "i"),
    ("ea", "i"),
    ("ei", "E"),
    ("eu", "u"),
    ("ew", "u"),
    ("ie", "i"),
    ("oa", "o"),
    ("oe", "o"),
    ("oi", "3"),
    ("oo", "u"),
    ("ou", "2"),
    ("oy", "3"),
    ("ue", "u"),
    ("ui", "u"),
];

/// Vowels at the end of a longer word.
const LAST_VOWELS: &[(&str, &str)] = &[
    ("ey", "i"),
    ("ye", "1"),
    ("ah", "@"),
    ("er", "@R"),
    ("or", "@R"),
];

const DIGITS: [&str; 10] = [
    "ZIRo", "WUN", "Tu", "0Ri", "FoR", "F1V", "SIKS", "SeVN", "ET", "N1N",
];

const LETTERS: [&str; 26] = [
    "E", "Bi", "Si", "Di", "i", "eF", "Ji", "EC", "1", "JE", "KE", "eL", "eM", "eN", "o", "Pi",
    "KYu", "AR", "eS", "Ti", "Yu", "Vi", "DUBLYu", "eKS", "W1", "Zi",
];

/// Words that are not said as they are written, sorted.
const IRREGULAR: &[(&str, &str)] = &[
    ("above", "@BUV"),
    ("again", "@GeN"),
    ("and", "aND"),
    ("answer", "aNS@R"),
    ("are", "AR"),
    ("as", "aZ"),
    ("been", "BIN"),
    ("blood", "BLUD"),
    ("build", "BILD"),
    ("busy", "BIZi"),
    ("come", "KUM"),
    ("cough", "KAF"),
    ("could", "KUD"),
    ("do", "Du"),
    ("does", "DUZ"),
    ("done", "DUN"),
    ("door", "DoR"),
    ("enough", "INUF"),
    ("eye", "1"),
    ("eyes", "1Z"),
    ("floor", "FLoR"),
    ("friend", "FReND"),
    ("get", "GeT"),
    ("gets", "GeTS"),
    ("give", "GIV"),
    ("gone", "GAN"),
    ("great", "GRET"),
    ("guard", "GARD"),
    ("has", "HaZ"),
    ("have", "HaV"),
    ("he", "Hi"),
    ("heart", "HART"),
    ("his", "HIZ"),
    ("hour", "2@R"),
    ("into", "INTu"),
    ("iron", "1@RN"),
    ("is", "IZ"),
    ("knew", "Nu"),
    ("know", "No"),
    ("laugh", "LaF"),
    ("live", "LIV"),
    ("love", "LUV"),
    ("me", "Mi"),
    ("more", "MoR"),
    ("move", "MuV"),
    ("new", "Nu"),
    ("none", "NUN"),
    ("ocean", "oX@N"),
    ("of", "UV"),
    ("once", "WUNS"),
    ("one", "WUN"),
    ("our", "2@R"),
    ("people", "PiP@L"),
    ("rough", "RUF"),
    ("said", "SeD"),
    ("says", "SeZ"),
    ("science", "S1@NS"),
    ("sew", "So"),
    ("she", "Xi"),
    ("should", "XUD"),
    ("some", "SUM"),
    ("sugar", "XUG@R"),
    ("sure", "XuR"),
    ("the", "0@"),
    ("their", "0eR"),
    ("there", "0eR"),
    ("they", "0E"),
    ("though", "0o"),
    ("through", "0Ru"),
    ("to", "Tu"),
    ("tough", "TUF"),
    ("two", "Tu"),
    ("was", "WUZ"),
    ("we", "Wi"),
    ("were", "W@R"),
    ("who", "Hu"),
    ("word", "W@RD"),
    ("work", "W@RK"),
    ("world", "W@RLD"),
    ("would", "WUD"),
    ("you", "Yu"),
    ("your", "YoR"),
];

fn is_vowel(mark: u8) -> bool {
    mark.is_ascii_lowercase()
        || matches!(mark, b'1' | b'2' | b'3' | b'@' | b'I' | b'E' | b'A' | b'U')
}

fn weight(mark: u8) -> u32 {
    if is_vowel(mark) { 40 } else { 100 }
}

/// What it costs to hear `mark` where nothing was said, or the other way round.
fn lone(mark: u8) -> u32 {
    match mark {
        b'@' => 15,
        b'I' | b'U' => 25,
        b'Y' | b'H' => 30,
        b'W' | b'R' => 40,
        b'T' | b'D' | b'Q' => 60,
        _ if is_vowel(mark) => 32,
        b'N' | b'S' | b'Z' | b'K' | b'G' | b'L' => 75,
        _ => 90,
    }
}

/// What it costs to hear `a` for `b`.
fn swapped(a: u8, b: u8) -> u32 {
    if a == b {
        return 0;
    }
    match (is_vowel(a), is_vowel(b)) {
        (true, true) => {
            const CLOSE: &[&[u8; 2]] = &[
                b"iI", b"Ie", b"eE", b"ea", b"aA", b"Ao", b"AU", b"ou", b"uU", b"Ua", b"iE", b"1A",
                b"2A", b"2o", b"2a", b"3o", b"UI", b"iu", b"1I", b"Aa", b"Ea",
            ];
            if a == b'@' || b == b'@' {
                12
            } else if has(CLOSE, a, b) {
                18
            } else {
                36
            }
        }
        (false, false) => {
            const VOICE: &[&[u8; 2]] = &[b"PB", b"TD", b"KG", b"FV", b"SZ", b"CJ", b"NQ"];
            const NEAR: &[&[u8; 2]] = &[
                b"0T", b"0F", b"0S", b"0D", b"0V", b"SX", b"ZJ", b"XC", b"XJ", b"ZX", b"MN", b"WV",
                b"BV", b"JG", b"YJ", b"0Z",
            ];
            const FAR: &[&[u8; 2]] = &[
                b"CT", b"JD", b"LR", b"LW", b"RW", b"PF", b"KT", b"PT", b"PK", b"BD", b"DG", b"BG",
                b"MB", b"ND", b"SC", b"MQ", b"HF", b"CK", b"KX",
            ];
            if has(VOICE, a, b) {
                22
            } else if has(NEAR, a, b) {
                40
            } else if has(FAR, a, b) {
                65
            } else {
                100
            }
        }
        // "w" and "oo", "y" and "ee"
        _ => {
            let (v, c) = if is_vowel(a) { (a, b) } else { (b, a) };
            match (v, c) {
                (b'u' | b'o' | b'2', b'W') | (b'i' | b'I' | b'1' | b'E', b'Y') => 20,
                (b'@' | b'A', b'R') => 30,
                _ => 120,
            }
        }
    }
}

fn has(pairs: &[&[u8; 2]], a: u8, b: u8) -> bool {
    pairs
        .iter()
        .any(|&&[x, y]| (x, y) == (a, b) || (y, x) == (a, b))
}

/// How often each consonant is in a phrase, the ones that are easily heard for each other together,
/// for seeing at once that two phrases cannot sound alike.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tally([u8; 16]);

impl Tally {
    pub(crate) fn of(sounds: &Sounds) -> Self {
        const GROUPS: [&[u8]; 10] = [
            b"PB", b"TD", b"KG", b"FV", b"SZ", b"CJ", b"NQ", b"M", b"L", b"X0",
        ];
        let mut counts = [0; 16];
        for mark in sounds.as_bytes() {
            if let Some(at) = GROUPS.iter().position(|group| group.contains(mark)) {
                counts[at] += 1;
            }
        }
        Self(counts)
    }

    /// The least that `apart` can find for phrases with these, in hundredths of a consonant.
    pub(crate) fn least(&self, other: &Self) -> u32 {
        let (mut more, mut less) = (0, 0);
        for (a, b) in self.0.iter().zip(&other.0) {
            more += u32::from(a.saturating_sub(*b));
            less += u32::from(b.saturating_sub(*a));
        }
        // Each one that is left over is swapped for one of another group, or stands alone.
        more.max(less) * 40
    }
}

/// How far apart `a` and `b` sound, in thousandths of the longer one: 0 for "Claude" and "clawed",
/// about 1000 for two that share nothing. Stops counting once it is over `limit`.
pub(crate) fn apart(a: &Sounds, b: &Sounds, limit: u32) -> u32 {
    let whole = a.weight().max(b.weight());
    if whole == 0 {
        return 1000;
    }
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let most = limit.saturating_mul(whole) / 1000;
    let mut row = [0u32; LONGEST + 1];
    for (j, &y) in b.iter().enumerate() {
        row[j + 1] = row[j] + lone(y);
    }
    for &x in a {
        let mut corner = row[0];
        row[0] += lone(x);
        let mut least = row[0];
        for (j, &y) in b.iter().enumerate() {
            let swap = corner + swapped(x, y);
            corner = row[j + 1];
            let best = swap.min(row[j + 1] + lone(x)).min(row[j] + lone(y));
            row[j + 1] = best;
            least = least.min(best);
        }
        if least > most {
            return 1000;
        }
    }
    row[b.len()] * 1000 / whole
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(a: &str, b: &str) -> u32 {
        apart(&Sounds::of(a), &Sounds::of(b), 1000)
    }

    #[test]
    fn the_irregular_words_are_sorted() {
        assert!(IRREGULAR.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn the_tally_never_says_more_than_there_is() {
        let words = [
            "Claude",
            "clawed",
            "Kubernetes",
            "cube netties",
            "Vercel",
            "versatile",
            "note",
            "sector",
            "thing",
            "sink",
            "judge",
            "church",
            "measure",
            "yellow",
            "whale",
        ];
        for a in words.map(Sounds::of) {
            for b in words.map(Sounds::of) {
                let whole = a.weight().max(b.weight());
                let least = Tally::of(&a).least(&Tally::of(&b)) * 1000 / whole;
                assert!(least <= apart(&a, &b, 5_000), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn what_a_recognizer_makes_of_a_name_sounds_like_it() {
        for (heard, meant) in [
            ("clawed", "Claude"),
            ("quen", "Qwen"),
            ("grock", "Grok"),
            ("cube netties", "Kubernetes"),
            ("note sektor", "NoteSector"),
            ("versel", "Vercel"),
            ("caitlin", "Kaitlyn"),
            ("tea three code", "T3 Code"),
            ("g h l", "GHL"),
        ] {
            assert!(
                of(heard, meant) <= 200,
                "{heard} {meant} {}",
                of(heard, meant)
            );
        }
        for (a, b) in [("table", "Claude"), ("monday", "Vercel"), ("Dana", "Priya")] {
            assert!(of(a, b) > 400, "{a} {b} {}", of(a, b));
        }
    }
}
