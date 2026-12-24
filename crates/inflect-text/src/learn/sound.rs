//! Whether two spellings are one spoken name: "Katelyn" and "Kaitlyn", "Marc" and "Mark". A name
//! put in on purpose for another one ("Dana" to "Priya", "Tim" to "Tom", "Mike" to "Michael")
//! sounds different, and must not be taken for a spelling.

use crate::phonetic::phonetic_code;

/// Names whose spelling says little about how English speakers say them, sorted.
const SAID_AS: &[(&str, &str)] = &[
    ("aoife", "eefa"),
    ("chloe", "kloey"),
    ("cian", "keean"),
    ("ciara", "keera"),
    ("eoin", "owen"),
    ("geoff", "jeff"),
    ("joaquin", "wakeen"),
    ("jorge", "horhay"),
    ("jose", "hosay"),
    ("juan", "wan"),
    ("khloe", "kloey"),
    ("lewis", "louis"),
    ("mohamad", "muhammad"),
    ("mohamed", "muhammad"),
    ("mohammad", "muhammad"),
    ("mohammed", "muhammad"),
    ("nguyen", "win"),
    ("niamh", "neev"),
    ("reese", "reece"),
    ("rhys", "reece"),
    ("saoirse", "seersha"),
    ("sean", "shawn"),
    ("siobhan", "shivawn"),
    ("wynn", "win"),
    ("xavier", "zavier"),
    ("yvonne", "evonne"),
    ("zoe", "zoey"),
];

/// How `name`, in lower case, would be spelled if it were spelled as it is said.
pub(crate) fn said_as(name: &str) -> Option<&'static str> {
    let at = SAID_AS.binary_search_by_key(&name, |(name, _)| name).ok()?;
    Some(SAID_AS[at].1)
}

/// Whether `a` and `b`, one name each in any case, sound alike.
pub(crate) fn names_sound_alike(a: &str, b: &str) -> bool {
    let (a, b) = (plain_letters(a), plain_letters(b));
    if a.is_empty() || b.is_empty() || other_form(&a, &b) || other_form(&b, &a) || turned(&a, &b) {
        return false;
    }
    let ways_b = ways_to_say(&b);
    ways_to_say(&a)
        .iter()
        .any(|a| ways_b.iter().any(|b| Sound::of(a).matches(&Sound::of(b))))
}

/// The letters of `word` in lower case without accents. Letters of other scripts are left out.
pub(crate) fn plain_letters(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' => out.push(c),
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'æ' => out.push_str("ae"),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ď' | 'đ' | 'ð' => out.push('d'),
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ğ' | 'ģ' => out.push('g'),
            'ì'..='ï' | 'ī' | 'į' | 'ı' => out.push('i'),
            'ķ' => out.push('k'),
            'ł' | 'ļ' | 'ľ' => out.push('l'),
            'ñ' | 'ń' | 'ņ' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'œ' => out.push_str("oe"),
            'ř' => out.push('r'),
            'ś' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ß' => out.push_str("ss"),
            'ţ' | 'ť' | 'ț' => out.push('t'),
            'þ' => out.push_str("th"),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            _ => {}
        }
    }
    out
}

/// `b` is the other form of the name `a`, for another person: "Daniel" and "Danielle".
fn other_form(a: &str, b: &str) -> bool {
    ["elle", "enne", "ette"]
        .iter()
        .any(|end| b.ends_with(end) && !a.ends_with(end))
        || (a.ends_with("ian") && b.ends_with("ine"))
        // "Louis" and "Louise"
        || (a.ends_with("is") && b.strip_suffix('e') == Some(a))
}

/// A vowel and the consonant beside it changed places: "Kristen" and "Kirsten".
fn turned(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let other: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    matches!(other[..], [i, j] if j == i + 1 && a[i] == b[j] && a[j] == b[i]
        && is_vowel(a[i]) != is_vowel(a[j]))
}

/// `name` as spelled, and as it may be said: "ch" like k, a soft g like j.
fn ways_to_say(name: &str) -> Vec<String> {
    let mut ways = vec![name.to_owned()];
    ways.extend(said_as(name).map(str::to_owned));
    if name.contains("sch") {
        ways.push(name.replace("sch", "sh"));
    } else if name.contains("ch") {
        ways.push(name.replace("ch", "k"));
    }
    if let Some(rest) = name.strip_prefix("rh") {
        ways.push(format!("r{rest}"));
    }
    if ["ge", "gi", "gy"].iter().any(|g| name.contains(g)) {
        ways.push(
            name.replace("ge", "je")
                .replace("gi", "ji")
                .replace("gy", "jy"),
        );
    }
    ways
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Vowel {
    /// "a", "ai", "ay"
    A,
    /// "e", "i", "ee", "y"
    E,
    /// "o", "u", "au", "ou"
    O,
    /// "oi", "oy"
    Oi,
}

struct Sound {
    /// The consonants, voiced and unvoiced apart, and folded together.
    exact: Vec<u8>,
    folded: Vec<u8>,
    starts_with_h: bool,
    first_vowel: Option<Vowel>,
    /// The first vowel when it is written as one letter, with y as i: "Kelly" is not "Kylie", and
    /// "Robbie" is not "Ruby".
    first_letter: Option<u8>,
    /// How many vowels between the first and the last are an i: "Elsa" is not "Elisa".
    inner_i: usize,
    /// The last vowel of a name that ends in a consonant: "Jake" is long, "Jack" is not, and
    /// neither is "Dennis" when "Denise" is. `None` when the spelling does not tell.
    long: Option<bool>,
    ending: Option<Vowel>,
}

impl Sound {
    fn of(name: &str) -> Self {
        // An h at the end is silent, "eigh" and "igh" are a vowel, and so is a lone e.
        let mut said = match name.strip_suffix("igh") {
            Some(rest) => format!("{rest}i"),
            None => name.to_owned(),
        };
        if said.len() > 2 && said.ends_with('h') && is_vowel(said.as_bytes()[said.len() - 2]) {
            said.pop();
        }
        let magic_e = ends_in_magic_e(said.as_bytes());
        if said.len() > 2 && said.ends_with('e') {
            let before = said.as_bytes()[said.len() - 2];
            if !is_vowel(before) {
                said.pop();
            }
        }
        let bytes = said.as_bytes();
        let core = said.trim_end_matches(|c: char| c.is_ascii() && is_vowel(c as u8));
        let core = if said.ends_with("ow") || said.ends_with("ew") || said.ends_with("aw") {
            said[..said.len() - 1].trim_end_matches(|c: char| c.is_ascii() && is_vowel(c as u8))
        } else {
            core
        };
        let mut core = core.to_owned();
        // The e that is gone keeps the c of "Grace" and the g of "Sage" soft.
        if matches!(name.as_bytes().get(core.len()), Some(b'e' | b'i' | b'y')) {
            match core.pop() {
                Some('c') => core.push('s'),
                Some('g') => core.push('j'),
                Some(other) => core.push(other),
                None => {}
            }
        }
        let groups = vowel_groups(bytes);
        let ending = (core.len() < said.len()).then(|| match said.as_bytes().last() {
            Some(b'a') => Vowel::A,
            Some(b'o' | b'u' | b'w') => Vowel::O,
            _ if said.ends_with("oe") || said.ends_with("ue") => Vowel::O,
            _ => Vowel::E,
        });
        let long = match (&groups[..], ending) {
            ([only], None) => Some(magic_e || only.len() > 1 || only == "u"),
            // "Madeline" and "Catherine" are said both ways.
            ([.., _], None) if name.ends_with("line") || name.ends_with("rine") => None,
            ([.., last], None) => match last.as_str() {
                "ee" | "ea" | "ai" | "ay" | "ei" | "ey" | "ie" | "oo" => Some(true),
                one if one.len() == 1 => Some(magic_e),
                _ => None,
            },
            _ => None,
        };
        let inner_i = groups[..groups.len().saturating_sub(1)]
            .iter()
            .skip(1)
            .filter(|group| group.starts_with(['i', 'y']))
            .count();
        Self {
            exact: phonetic_code(core.as_bytes(), false).as_bytes().to_vec(),
            folded: phonetic_code(core.as_bytes(), true).as_bytes().to_vec(),
            starts_with_h: said.starts_with('h'),
            first_vowel: groups.first().map(|group| class(group)),
            first_letter: groups.first().and_then(|group| match group.as_bytes() {
                [b'y'] => Some(b'i'),
                [one] => Some(*one),
                _ => None,
            }),
            inner_i,
            long,
            ending,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        // "Steven" and "Stephen" are one name, "Dina" and "Tina" are two.
        let consonants = self.exact == other.exact
            || (self.folded == other.folded && self.exact.first() == other.exact.first());
        consonants
            && !(self.exact.is_empty() && self.first_vowel.is_none())
            && self.starts_with_h == other.starts_with_h
            && self.first_vowel == other.first_vowel
            && self.ending == other.ending
            && self.inner_i == other.inner_i
            && no_difference(self.first_letter, other.first_letter)
            && no_difference(self.long, other.long)
    }
}

/// Whether two things are the same, as far as both are known.
fn no_difference<T: PartialEq>(a: Option<T>, b: Option<T>) -> bool {
    a.is_none() || b.is_none() || a == b
}

fn is_vowel(b: u8) -> bool {
    matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

/// One vowel, one consonant and an e, as in "Jake".
fn ends_in_magic_e(name: &[u8]) -> bool {
    match name {
        [.., before, vowel, consonant, b'e'] => {
            is_vowel(*vowel) && !is_vowel(*consonant) && !is_vowel(*before)
        }
        [vowel, consonant, b'e'] => is_vowel(*vowel) && !is_vowel(*consonant),
        _ => false,
    }
}

fn vowel_groups(name: &[u8]) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    let mut inside = false;
    for (i, &b) in name.iter().enumerate() {
        // The y of "Yara" and the w of "Wendy" are consonants, those of "Shawn" and "Kay" are not.
        let consonant_y = b == b'y' && i == 0 && name.get(1).is_some_and(|&n| is_vowel(n));
        let part = (is_vowel(b) && !consonant_y) || (b == b'w' && inside);
        match (part, inside) {
            (true, true) => groups.last_mut().expect("inside a group").push(b as char),
            (true, false) => groups.push((b as char).to_string()),
            _ => {}
        }
        inside = part;
    }
    groups
}

fn class(group: &str) -> Vowel {
    match group.as_bytes() {
        [b'a', b'u' | b'w', ..] | [b'e', b'a', b'u', ..] | [b'e', b'u' | b'w', ..] => Vowel::O,
        [b'a', ..] | [b'e', b'i' | b'y', ..] => Vowel::A,
        [b'o', b'i' | b'y', ..] => Vowel::Oi,
        [b'o' | b'u', ..] => Vowel::O,
        _ => Vowel::E,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respellings_are_sorted_for_binary_search() {
        assert!(SAID_AS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn one_name_in_two_spellings_sounds_alike() {
        for (a, b) in [
            ("Katelyn", "Kaitlyn"),
            ("Mark", "Marc"),
            ("Jon", "John"),
            ("Steven", "Stephen"),
            ("Catherine", "Kathryn"),
            ("Shawn", "Sean"),
            ("Sara", "Sarah"),
            ("Sofia", "Sophia"),
            ("Pria", "Priya"),
            ("Bryan", "Brian"),
            ("Jeff", "Geoff"),
            ("Reese", "Rhys"),
            ("Marlow", "Marlowe"),
            ("Ann", "Anne"),
            ("Ashley", "Ashleigh"),
            ("Michaela", "Mikayla"),
            ("Lucas", "Lukas"),
            ("Jose", "José"),
            ("Muller", "Müller"),
            ("Hana", "Hannah"),
            ("Shivon", "Siobhan"),
            ("Dillon", "Dylan"),
            ("Mohamed", "Muhammad"),
            ("Caroline", "Carolyn"),
            ("Madeline", "Madelyn"),
            ("Yousef", "Yusuf"),
            ("cloud", "Claude"),
            ("name", "Naim"),
            ("Zoe", "Zoey"),
            ("Chloe", "Khloe"),
            ("Rhea", "Ria"),
        ] {
            assert!(names_sound_alike(a, b), "{a} and {b}");
            assert!(names_sound_alike(b, a), "{b} and {a}");
        }
    }

    #[test]
    fn two_names_do_not() {
        for (a, b) in [
            ("Dana", "Priya"),
            ("Tim", "Tom"),
            ("Dan", "Dana"),
            ("Dan", "Don"),
            ("Mike", "Michael"),
            ("Kate", "Katie"),
            ("Sam", "Samuel"),
            ("Rob", "Robert"),
            ("Paul", "Paula"),
            ("Mary", "Maria"),
            ("Marie", "Maria"),
            ("Jake", "Jack"),
            ("Dina", "Tina"),
            ("Daniel", "Danielle"),
            ("Michael", "Michelle"),
            ("Christian", "Christine"),
            ("Anna", "Hannah"),
            ("GitHub", "GitLab"),
            ("Ross", "Rose"),
            ("Jess", "Jessie"),
            ("Kristen", "Kirsten"),
            ("Kristin", "Kristine"),
            ("Dennis", "Denise"),
            ("Louis", "Louise"),
            ("Louis", "Lois"),
            ("Kelly", "Kylie"),
            ("Robbie", "Ruby"),
            ("Elsa", "Elisa"),
            ("Ben", "Bob"),
            ("", "Ann"),
            ("李", "Lee"),
        ] {
            assert!(!names_sound_alike(a, b), "{a} and {b}");
            assert!(!names_sound_alike(b, a), "{b} and {a}");
        }
    }
}
