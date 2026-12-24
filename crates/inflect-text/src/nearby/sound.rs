//! How a word or a run of words sounds, and how far apart two sounds are.
//!
//! The spelling rules are the common ones of English. They do not have to be right about every
//! word: both sides of a comparison go through them, and vowels, which spelling says least about,
//! count for little.

use crate::learn::said_as;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[rustfmt::skip]
pub(crate) enum Phone {
    Iy, Ih, Ey, Eh, Ae, Aa, Ao, Ow, Uh, Uw, Ah, Ay, Aw, Oy, Er,
    P, B, T, D, K, G, F, V, Th, S, Z, Sh, Ch, Jh, M, N, Ng, L, R, W, Y, H,
}
use Phone::*;

#[rustfmt::skip]
const ALL: [Phone; 37] = [
    Iy, Ih, Ey, Eh, Ae, Aa, Ao, Ow, Uh, Uw, Ah, Ay, Aw, Oy, Er,
    P, B, T, D, K, G, F, V, Th, S, Z, Sh, Ch, Jh, M, N, Ng, L, R, W, Y, H,
];

/// How far every sound is from every other one.
pub(crate) type Distances = [[f32; ALL.len()]; ALL.len()];
pub(crate) static DISTANCES: LazyLock<Distances> =
    LazyLock::new(|| ALL.map(|a| ALL.map(|b| a.away_from(b))));

impl Phone {
    /// Where a vowel is said: how open the mouth is, and how far back.
    fn vowel(self) -> Option<(f32, f32)> {
        Some(match self {
            Iy => (0.0, 0.0),
            Ih => (0.2, 0.1),
            Ey => (0.35, 0.05),
            Eh => (0.5, 0.15),
            Ae => (0.8, 0.1),
            Aa => (1.0, 0.6),
            Ao => (0.75, 0.9),
            Ow => (0.45, 0.95),
            Uh => (0.25, 0.8),
            Uw => (0.0, 1.0),
            Ah => (0.6, 0.5),
            Ay => (0.75, 0.35),
            Aw => (0.85, 0.65),
            Oy => (0.5, 0.7),
            Er => (0.5, 0.5),
            _ => return None,
        })
    }

    /// What it costs to miss this sound, or to have it too much.
    pub(crate) fn weight(self) -> f32 {
        match self {
            Ah | Ih => 0.25,
            // Dropped and added all the time in fast speech.
            H => 0.3,
            T | D => 0.5,
            _ if self.vowel().is_some() => 0.4,
            R | Y | W => 0.5,
            _ => 0.8,
        }
    }

    /// The kind of consonant it is, one bit for each kind. Those that are taken for each other
    /// share a bit.
    fn kind(self) -> u8 {
        match self {
            P | B | F | V => 1,
            T | D => 2,
            K | G => 4,
            S | Z | Sh | Ch => 8,
            M | N | Ng => 16,
            L | R | W | Y | Er => 32,
            Th => 1 | 2 | 8,
            Jh => 4 | 8,
            _ => 0,
        }
    }

    fn away_from(self, other: Self) -> f32 {
        if self == other {
            return 0.0;
        }
        if let (Some(a), Some(b)) = (self.vowel(), other.vowel()) {
            let far = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            return (0.08 + 0.45 * far).min(0.5);
        }
        let pair = |a: Self, b: Self| (self == a && other == b) || (self == b && other == a);
        const NEAR: &[(Phone, Phone, f32)] = &[
            (P, B, 0.2),
            (T, D, 0.15),
            (K, G, 0.2),
            (F, V, 0.2),
            (S, Z, 0.1),
            (Ch, Jh, 0.25),
            (Sh, Ch, 0.35),
            (Sh, S, 0.4),
            (Jh, G, 0.5),
            (Jh, Z, 0.45),
            (Th, T, 0.35),
            (Th, D, 0.35),
            (Th, F, 0.3),
            (Th, S, 0.45),
            (M, N, 0.3),
            (N, Ng, 0.15),
            (L, R, 0.5),
            (W, V, 0.4),
            (R, W, 0.5),
            (B, V, 0.45),
            (P, F, 0.5),
            (T, K, 0.6),
            (P, T, 0.6),
            (P, K, 0.6),
            (B, D, 0.6),
            (D, G, 0.6),
            (F, S, 0.5),
        ];
        if let Some((_, _, cost)) = NEAR.iter().find(|(a, b, _)| pair(*a, *b)) {
            return *cost;
        }
        // "er" is a vowel and an r at once, and a y is a short "ee".
        if pair(Er, R) || pair(Y, Iy) || pair(Y, Ih) || pair(W, Uw) {
            return 0.2;
        }
        1.0
    }
}

/// The kinds of the first two consonants. Runs that share none with a word do not sound like it,
/// and need no closer look.
pub(crate) fn opening(phones: impl Iterator<Item = Phone>) -> u8 {
    phones
        .map(Phone::kind)
        .filter(|kind| *kind != 0)
        .take(2)
        .fold(0, |all, kind| all | kind)
}

pub(crate) const ONES: [&str; 20] = [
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
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

/// Common words that do not sound as they are spelled, sorted.
const AS_SAID: &[(&str, &[Phone])] = &[
    ("a", &[Ah]),
    ("again", &[Ah, G, Eh, N]),
    ("any", &[Eh, N, Iy]),
    ("api", &[Ey, P, Iy, Ay]),
    ("are", &[Aa, R]),
    ("been", &[B, Ih, N]),
    ("build", &[B, Ih, L, D]),
    ("busy", &[B, Ih, Z, Iy]),
    ("by", &[B, Ay]),
    ("cloud", &[K, L, Aw, D]),
    ("come", &[K, Ah, M]),
    ("could", &[K, Uh, D]),
    ("do", &[D, Uw]),
    ("does", &[D, Ah, Z]),
    ("done", &[D, Ah, N]),
    ("eight", &[Ey, T]),
    ("eye", &[Ay]),
    ("give", &[G, Ih, V]),
    ("go", &[G, Ow]),
    ("great", &[G, R, Ey, T]),
    ("has", &[H, Ae, Z]),
    ("have", &[H, Ae, V]),
    ("he", &[H, Iy]),
    ("heart", &[H, Aa, R, T]),
    ("his", &[H, Ih, Z]),
    ("how", &[H, Aw]),
    ("i", &[Ay]),
    ("id", &[Ay, D, Iy]),
    ("is", &[Ih, Z]),
    ("know", &[N, Ow]),
    ("live", &[L, Ih, V]),
    ("love", &[L, Ah, V]),
    ("many", &[M, Eh, N, Iy]),
    ("me", &[M, Iy]),
    ("my", &[M, Ay]),
    ("now", &[N, Aw]),
    ("of", &[Ah, V]),
    ("on", &[Aa, N]),
    ("one", &[W, Ah, N]),
    ("pretty", &[P, R, Ih, T, Iy]),
    ("put", &[P, Uh, T]),
    ("said", &[S, Eh, D]),
    ("says", &[S, Eh, Z]),
    ("she", &[Sh, Iy]),
    ("should", &[Sh, Uh, D]),
    ("so", &[S, Ow]),
    ("some", &[S, Ah, M]),
    ("sure", &[Sh, Uh, R]),
    ("the", &[Th, Ah]),
    ("their", &[Th, Eh, R]),
    ("there", &[Th, Eh, R]),
    ("they", &[Th, Ey]),
    ("to", &[T, Uw]),
    ("two", &[T, Uw]),
    ("use", &[Y, Uw, Z]),
    ("used", &[Y, Uw, Z, D]),
    ("user", &[Y, Uw, Z, Er]),
    ("was", &[W, Aa, Z]),
    ("we", &[W, Iy]),
    ("were", &[W, Er]),
    ("what", &[W, Ah, T]),
    ("where", &[W, Eh, R]),
    ("who", &[H, Uw]),
    ("why", &[W, Ay]),
    ("woman", &[W, Uh, M, Ah, N]),
    ("word", &[W, Er, D]),
    ("work", &[W, Er, K]),
    ("world", &[W, Er, L, D]),
    ("would", &[W, Uh, D]),
    ("you", &[Y, Uw]),
    ("your", &[Y, Ao, R]),
];

/// The names of the letters a to z.
#[rustfmt::skip]
const LETTERS: [&[Phone]; 26] = [
    &[Ey], &[B, Iy], &[S, Iy], &[D, Iy], &[Iy], &[Eh, F], &[Jh, Iy], &[Ey, Ch], &[Ay], &[Jh, Ey],
    &[K, Ey], &[Eh, L], &[Eh, M], &[Eh, N], &[Ow], &[P, Iy], &[K, Y, Uw], &[Aa, R], &[Eh, S],
    &[T, Iy], &[Y, Uw], &[V, Iy], &[D, Ah, B, Ah, L, Y, Uw], &[Eh, K, S], &[W, Ay], &[Z, Iy],
];

/// The sounds of one word in lower case. Letters of other scripts have none.
pub(crate) fn of_word(word: &str) -> Vec<Phone> {
    let word: String = crate::learn::plain_letters(word);
    if word.is_empty() {
        return Vec::new();
    }
    if let Ok(at) = AS_SAID.binary_search_by_key(&word.as_str(), |(w, _)| w) {
        return AS_SAID[at].1.to_vec();
    }
    if !word.bytes().any(|b| b"aeiouy".contains(&b)) {
        return spelled_out(&word);
    }
    let said = said_as(&word).unwrap_or(&word);
    by_the_letters(said)
}

/// The sounds of `letters` read one by one: "PDF".
pub(crate) fn spelled_out(letters: &str) -> Vec<Phone> {
    letters
        .bytes()
        .map(|b| b.to_ascii_lowercase())
        .filter(u8::is_ascii_lowercase)
        .flat_map(|b| LETTERS[usize::from(b - b'a')].iter().copied())
        .collect()
}

/// Letters that make one sound together. The first that fits is taken, so longer ones come first.
#[rustfmt::skip]
const TOGETHER: &[(&str, &[Phone])] = &[
    ("eigh", &[Ey]), ("ough", &[Ow]), ("augh", &[Ao]), ("tion", &[Sh, Ah, N]),
    ("sion", &[Zh_, Ah, N]), ("ture", &[Ch, Er]), ("igh", &[Ay]), ("tch", &[Ch]), ("dge", &[Jh]),
    ("sch", &[Sh]), ("cia", &[Sh, Ah]), ("air", &[Eh, R]), ("ear", &[Iy, R]), ("eer", &[Iy, R]),
    ("our", &[Aw, R]), ("oor", &[Ao, R]), ("que", &[K]),
    ("ch", &[Ch]), ("sh", &[Sh]), ("th", &[Th]), ("ph", &[F]), ("wh", &[W]), ("ck", &[K]),
    ("cz", &[Ch]), ("sz", &[Sh]), ("qu", &[K, W]), ("ng", &[Ng]), ("gh", &[G]),
    ("ce", &[S, E_]), ("ci", &[S, I_]), ("cy", &[S, I_]), ("ge", &[Jh, E_]), ("gi", &[Jh, I_]),
    ("gy", &[Jh, I_]),
    ("ee", &[Iy]), ("ea", &[Iy]), ("ai", &[Ey]), ("ay", &[Ey]), ("ei", &[Ey]), ("ey", &[Iy]),
    ("ie", &[Iy]), ("oa", &[Ow]), ("oo", &[Uw]), ("ou", &[Aw]), ("ow", &[Ow]), ("oi", &[Oy]),
    ("oy", &[Oy]), ("au", &[Ao]), ("aw", &[Ao]), ("eu", &[Uw]), ("ew", &[Uw]), ("ue", &[Uw]),
    ("ui", &[Uw]), ("ar", &[Aa, R]), ("er", &[Er]), ("ir", &[Er]), ("ur", &[Er]), ("or", &[Ao, R]),
];

// Placeholders in the table above: a sound that is as good as another, and vowels whose own sound
// the rules for single letters find.
#[allow(non_upper_case_globals)]
const Zh_: Phone = Sh;
#[allow(non_upper_case_globals)]
const E_: Phone = Eh;
#[allow(non_upper_case_globals)]
const I_: Phone = Ih;

fn by_the_letters(word: &str) -> Vec<Phone> {
    let b = word.as_bytes();
    let n = b.len();
    let vowel = |at: usize| b.get(at).is_some_and(|c| b"aeiouy".contains(c));
    let mut out: Vec<Phone> = Vec::with_capacity(n);
    let mut push = |phone: Phone| {
        if out.last() != Some(&phone) {
            out.push(phone);
        }
    };
    let mut i = match b {
        [b'k' | b'g' | b'p', b'n', ..] | [b'w', b'r', ..] | [b'p', b's', ..] => 1,
        _ => 0,
    };
    while i < n {
        let rest = &word[i..];
        if let Some((letters, phones)) = TOGETHER
            .iter()
            .find(|(letters, _)| rest.starts_with(letters))
        {
            let soft = matches!(b[i], b'c' | b'g') && letters.len() == 2 && phones.len() == 2;
            let vowels = matches!(b[i], b'a' | b'e' | b'i' | b'o' | b'u');
            // "chaos", "Michael": good enough as they are. "ea" before a third vowel is rare.
            if soft {
                push(phones[0]);
                i += 1;
                continue;
            }
            // "her" but "hero", "car" but "care".
            let before_vowel = letters.ends_with('r') && vowels && vowel(i + letters.len());
            if !before_vowel {
                phones.iter().copied().for_each(&mut push);
                i += letters.len();
                continue;
            }
        }
        let last = i + 1 == n;
        // One consonant and a vowel after it make the vowel long: "make", "Nova".
        let long = !last && !vowel(i + 1) && vowel(i + 2) && b[i + 1] != b'x';
        let magic = long && i + 3 == n && b[i + 2] == b'e';
        match b[i] {
            b'a' if magic => push(Ey),
            b'a' if last => push(Ah),
            b'a' => push(Ae),
            b'e' if last && i > 0 && (0..i).any(vowel) => {}
            b'e' if last || magic => push(Iy),
            b'e' => push(Eh),
            b'i' if magic => push(Ay),
            b'i' if last => push(Iy),
            b'i' => push(Ih),
            b'o' if last || long => push(Ow),
            b'o' => push(Aa),
            b'u' if last || long => push(Uw),
            b'u' => push(Ah),
            b'y' if i == 0 && vowel(1) => push(Y),
            b'y' if last && !(0..i).any(vowel) => push(Ay),
            b'y' if last => push(Iy),
            b'y' => push(Ih),
            b'b' if last && i > 0 && b[i - 1] == b'm' => {}
            b'b' => push(B),
            b'c' | b'k' | b'q' => push(K),
            b'd' => push(D),
            b'f' => push(F),
            b'g' => push(G),
            b'h' if i == 0 || (vowel(i - 1) && vowel(i + 1)) => push(H),
            b'h' => {}
            b'j' => push(Jh),
            b'l' => push(L),
            b'm' => push(M),
            b'n' => push(N),
            b'p' => push(P),
            b'r' => push(R),
            b's' if last && i > 0 && !b"ptkfsu".contains(&b[i - 1]) => push(Z),
            b's' => push(S),
            b't' => push(T),
            b'v' => push(V),
            b'w' => push(W),
            b'x' if i == 0 => push(Z),
            b'x' => {
                push(K);
                push(S);
            }
            b'z' => push(Z),
            _ => {}
        }
        i += 1;
    }
    out
}

pub(crate) fn is_number_word(word: &str) -> bool {
    ONES.contains(&word) || TENS.contains(&word)
}

/// A number of up to three digits as people say it: "five", "forty two".
pub(crate) fn number_words(number: &str) -> Vec<&'static str> {
    let digits = || {
        number
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(|b| ONES[usize::from(b - b'0')])
            .collect::<Vec<_>>()
    };
    if number.len() > 2 || (number.len() == 2 && number.starts_with('0')) {
        return digits();
    }
    match number.parse::<usize>() {
        Ok(n) if n < 20 => vec![ONES[n]],
        Ok(n) if n < 100 && n % 10 == 0 => vec![TENS[n / 10 - 2]],
        Ok(n) if n < 100 => vec![TENS[n / 10 - 2], ONES[n % 10]],
        _ => digits(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exceptions_are_sorted_for_binary_search() {
        assert!(AS_SAID.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn words_sound_as_they_are_said() {
        assert_eq!(of_word("opus"), [Ow, P, Ah, S]);
        assert_eq!(of_word("five"), [F, Ay, V]);
        assert_eq!(of_word("point"), [P, Oy, N, T]);
        assert_eq!(of_word("knight"), [N, Ay, T]);
        assert_eq!(of_word("pdf"), [P, Iy, D, Iy, Eh, F]);
        assert_eq!(of_word("siobhan"), of_word("shivawn"));
        assert!(of_word("李").is_empty());
    }
}
