//! The name of who is dictating, spelled as their account on this computer spells it. Speech
//! cannot tell "Sofia" from "Sophia", and the owner of the account should never have to put
//! their own name right. It is written only where someone names themselves: under a sign-off,
//! and after "my name is", "this is" and "I'm".

use crate::learn::is_ordinary;
use crate::letter::signed_name;
use crate::phonetic::{ascii_letters_lower, phonetic_code};
use std::fmt;
use std::ops::Range;

/// The first and last name on the account. It never leaves this computer, is never logged, and
/// is no word of the vocabulary.
#[derive(Clone, PartialEq, Eq)]
pub struct OwnName {
    first: String,
    last: Option<String>,
}

/// Says that there is one and nothing of it, so that no log or test output can hold it.
impl fmt::Debug for OwnName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnName(..)")
    }
}

/// Account names that name nobody.
const NOBODY: &[&str] = &[
    "admin",
    "administrator",
    "guest",
    "owner",
    "root",
    "test",
    "user",
];

impl OwnName {
    /// Reads the full name of an account, "Robin Hale" or "Robin J. Hale". `None` for one that
    /// is not written like a name, such as "admin" or "front-desk 2".
    pub fn from_account(full_name: &str) -> Option<Self> {
        let parts: Vec<&str> = full_name.split_whitespace().collect();
        let is_name = |part: &&str| {
            part.chars().count() > 1
                && part.starts_with(char::is_uppercase)
                && part
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’'))
                && !NOBODY.contains(&part.to_lowercase().as_str())
        };
        let first = parts.first().filter(|part| is_name(part))?;
        Some(Self {
            first: (*first).to_owned(),
            last: parts[1..]
                .last()
                .filter(|part| is_name(part))
                .map(|part| (*part).to_owned()),
        })
    }

    /// `word` is the first or the last name.
    pub(crate) fn is(&self, word: &str) -> bool {
        word == self.first || self.last.as_deref() == Some(word)
    }

    /// `text` with the name put right wherever its owner gives it, or `None` when nothing
    /// changes. `text` is what the recognizer heard, and `to_mail` says that it goes to a mail.
    pub fn put_right(&self, text: &str, to_mail: bool) -> Option<String> {
        let mut found: Vec<(Range<usize>, &str)> = Vec::new();
        let words: Vec<Range<usize>> = words(text);
        for at in given_at(text, &words) {
            self.look(text, &words[at..], false, &mut found);
        }
        if let Some(signed) = signed_name(text, to_mail) {
            let from = words.partition_point(|word| word.start < signed.start);
            self.look(text, &words[from..], true, &mut found);
        }
        found.retain(|(at, right)| text[at.clone()] != **right);
        found.sort_by_key(|(at, _)| at.start);
        found.dedup();
        if found.is_empty() {
            return None;
        }
        let mut out = text.to_owned();
        for (at, right) in found.into_iter().rev() {
            out.replace_range(at, right);
        }
        Some(out)
    }

    /// Adds the words of `words`, which start with a name, that are this one's.
    fn look<'a>(
        &'a self,
        text: &str,
        words: &[Range<usize>],
        signed: bool,
        found: &mut Vec<(Range<usize>, &'a str)>,
    ) {
        let Some(first) = words.first().map(|word| core(text, word)) else {
            return;
        };
        // "This is Sophia King": another word of a name follows, and it is not this last name.
        let second = words
            .get(1)
            .filter(|_| text[first.end..words[0].end].is_empty())
            .map(|word| core(text, word))
            .filter(|word| text[word.clone()].starts_with(char::is_uppercase));
        let last = self.last.as_deref();
        if !text[first.clone()].starts_with(char::is_uppercase) && !signed {
            return;
        }
        let is_last =
            |word: &Range<usize>| last.filter(|last| sounds_like(&text[word.clone()], last));
        if sounds_like(&text[first.clone()], &self.first) {
            match &second {
                Some(second) => {
                    let Some(last) = is_last(second) else {
                        return;
                    };
                    found.push((second.clone(), last));
                }
                None if !signed && tells_of_another(text, words) => return,
                None => {}
            }
            found.push((first, &self.first));
        } else if second.is_none()
            && let Some(last) = is_last(&first)
            && !tells_of_another(text, words)
            // "This is March" gives no last name, and "Read." alone answers something.
            && (signed && words[0].start > 0 || !is_ordinary(&text[first.clone()].to_lowercase()))
        {
            found.push((first, last));
        }
    }
}

/// "This is Sophia, she runs the shop."
fn tells_of_another(text: &str, words: &[Range<usize>]) -> bool {
    words.get(1).is_some_and(|next| {
        matches!(
            text[core(text, next)].to_lowercase().as_str(),
            "he" | "he's" | "she" | "she's" | "they" | "who" | "whom" | "my" | "our" | "your"
        )
    })
}

fn words(text: &str) -> Vec<Range<usize>> {
    let mut from = 0;
    text.split_inclusive(char::is_whitespace)
        .filter_map(|chunk| {
            let at = from..from + chunk.trim_end().len();
            from += chunk.len();
            (!at.is_empty()).then_some(at)
        })
        .collect()
}

/// The letters of a word, without the marks around it.
fn core(text: &str, word: &Range<usize>) -> Range<usize> {
    let raw = &text[word.clone()];
    let start = raw.find(char::is_alphanumeric).unwrap_or(0);
    let end = raw
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_alphanumeric())
        .map_or(raw.len(), |(at, c)| at + c.len_utf8());
    word.start + start..word.start + end.max(start)
}

/// The words after which someone gives their name.
fn given_at<'a>(text: &'a str, words: &'a [Range<usize>]) -> impl Iterator<Item = usize> + 'a {
    let word = |at: usize| -> &str { words.get(at).map_or("", |word| &text[word.clone()]) };
    let is = move |at: usize, said: &str| word(at).replace('’', "'").eq_ignore_ascii_case(said);
    (0..words.len()).filter_map(move |at| {
        let len = if is(at, "I'm") {
            1
        } else if (is(at, "this") && is(at + 1, "is"))
            || (is(at, "I") && is(at + 1, "am"))
            || (is(at, "my") && is(at + 1, "name's"))
        {
            2
        } else if is(at, "my") && is(at + 1, "name") && is(at + 2, "is") {
            3
        } else {
            return None;
        };
        (at + len < words.len()).then_some(at + len)
    })
}

/// Names that sound the same and share too few letters to tell.
const SAME: &[&[&str]] = &[
    &["sean", "shaun", "shawn"],
    &["geoff", "jeff"],
    &["ian", "iain", "eian"],
    &["zoe", "zoey", "zooey"],
    &["hugh", "hew"],
    &["leigh", "lee"],
    &["caitlin", "kaitlin", "kaitlyn", "katelyn", "caitlyn"],
    &["gail", "gayle", "gale"],
    &["neil", "neal", "niall"],
];

/// `heard` is another spelling of `name`: the same consonants, the same first vowel, and a vowel
/// at the end in both or in neither. "Sophia" is "Sofia"; "Donna" is not "Dana".
fn sounds_like(heard: &str, name: &str) -> bool {
    if heard.to_lowercase() == name.to_lowercase() {
        return true;
    }
    let (heard, name) = (ascii_letters_lower(heard), ascii_letters_lower(name));
    let (heard, name) = (heard.as_bytes(), name.as_bytes());
    // "Дмитрий" has no letter that could be compared.
    if heard.len() < 3 || name.len() < 3 {
        return heard == name && !name.is_empty();
    }
    if heard == name {
        return true;
    }
    let same = SAME.iter().any(|group| {
        let holds = |word: &[u8]| group.iter().any(|name| name.as_bytes() == word);
        holds(heard) && holds(name)
    });
    same || (consonants(heard) == consonants(name)
        && first_vowel(heard) == first_vowel(name)
        && ends_in_a_vowel(heard) == ends_in_a_vowel(name))
}

/// The consonants of a word as they sound. A vowel the code keeps at the end is left out.
fn consonants(word: &[u8]) -> Vec<u8> {
    let code = phonetic_code(word, true);
    let sounds = code.as_bytes();
    let vowel = |b: &u8| matches!(b, b'A' | b'I' | b'O' | b'U' | b'Y');
    sounds.iter().copied().filter(|b| !vowel(b)).collect()
}

fn is_vowel(b: u8) -> bool {
    matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

/// The sound of the first vowels: "ph-e", "t-ea".
fn first_vowel(word: &[u8]) -> u8 {
    let Some(start) = word.iter().position(|&b| is_vowel(b)) else {
        return 0;
    };
    let vowels: Vec<u8> = word[start..]
        .iter()
        .copied()
        .take_while(|&b| is_vowel(b) || b == b'w')
        .collect();
    match vowels.as_slice() {
        [b'o', b'a', ..] | [b'o', b'w', ..] => b'O',
        [b'o', b'o', ..] | [b'o', b'u', ..] => b'u',
        [b'a', b'u', ..] | [b'a', b'w', ..] => b'W',
        [b'y', ..] | [b'i', ..] => b'i',
        [first, ..] => *first,
        [] => 0,
    }
}

/// "Marie" and "Mary" do, "Jane" does not.
fn ends_in_a_vowel(word: &[u8]) -> bool {
    let last = word[word.len() - 1];
    let before = word[word.len() - 2];
    match last {
        b'e' => is_vowel(before),
        b'h' => is_vowel(before),
        _ => is_vowel(last),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right(account: &str, heard: &str) -> String {
        OwnName::from_account(account)
            .and_then(|name| name.put_right(heard, false))
            .unwrap_or_else(|| heard.to_owned())
    }

    #[test]
    fn a_name_is_spelled_as_the_account_spells_it_where_its_owner_gives_it() {
        for (account, heard, written) in [
            (
                "Sofia Marsh",
                "It is done. Best, Sophia.",
                "It is done. Best, Sofia.",
            ),
            (
                "Sofia Marsh",
                "It is done. Best, uh, Sophia",
                "It is done. Best, uh, Sofia",
            ),
            (
                "Sophia Marsh",
                "It is done. Best, Sofia.",
                "It is done. Best, Sophia.",
            ),
            ("Robin Hale", "Thanks, Robyn Hail.", "Thanks, Robin Hale."),
            (
                "Catherine Moss",
                "Hi, my name is Katherine and I bake.",
                "Hi, my name is Catherine and I bake.",
            ),
            ("Kathryn Moss", "Hi, I'm Catherine.", "Hi, I'm Kathryn."),
            (
                "Sean Duffy",
                "Hi Bea, this is Shawn from Duffy Roofing.",
                "Hi Bea, this is Sean from Duffy Roofing.",
            ),
            ("Jon A. Reid", "This is John Reed.", "This is Jon Reid."),
            ("Sara Holm", "Kind regards, Sarah", "Kind regards, Sara"),
            (
                "Sofia Marsh",
                "It is done. See you on Monday. Sophia.",
                "It is done. See you on Monday. Sofia.",
            ),
            (
                "Tomas Lindqvist",
                "See you there. Cheers, Thomas",
                "See you there. Cheers, Tomas",
            ),
        ] {
            assert_eq!(right(account, heard), written);
        }
    }

    #[test]
    fn a_mail_is_signed_with_thanks_too() {
        let name = OwnName::from_account("Sofia Hale").unwrap();
        for (heard, written) in [
            ("It is done. Thanks, Sophia.", "It is done. Thanks, Sofia."),
            (
                "Hi Bea, it is done. Thanks for all your help, Sophia.",
                "Hi Bea, it is done. Thanks for all your help, Sofia.",
            ),
        ] {
            assert_eq!(name.put_right(heard, true).as_deref(), Some(written));
        }
        assert_eq!(name.put_right("That works for me, Sophia.", true), None);
    }

    #[test]
    fn nobody_else_gets_the_name() {
        for (account, heard) in [
            ("Sofia Marsh", "Hi Sophia, that works. Thanks, Sophia."),
            ("Sofia Marsh", "Hi Sophia, thanks for the file. Best, Dana."),
            ("Sofia Marsh", "Ask Sophia about the van."),
            ("Sofia Marsh", "This is Sophia King's best book."),
            ("Sofia Marsh", "This is Sophia, she runs the shop."),
            ("Sofia Marsh", "This is Sophia Boyd."),
            ("Dana Hale", "It is done. Best, Donna."),
            ("Dana Hale", "It is done. Best, Dan."),
            ("Joan Hale", "It is done. Best, John."),
            ("Will Shore", "I'm sure we will."),
            ("Robert Hale", "It is done. Best, Rob."),
            ("admin", "It is done. Best, Adam."),
            ("Mark Hale", "This is Mark's desk."),
            // A colleague with a name that sounds the same.
            ("Sofia Hale", "That works for me, Sophia."),
            ("Sofia Hale", "Can you send me the file, Sophia?"),
            ("Sofia Hale", "It is done. sophia"),
            ("Sofia Hale", "That works. Thanks, Sophia."),
            ("Bill Hale", "You still have to pay the gas, bill."),
            // An ordinary word that sounds like the last name.
            ("Sofia Marsh", "This is March."),
            ("Dana Reid", "This is Read only."),
            ("June Hale", "I'm Hail."),
        ] {
            assert_eq!(right(account, heard), heard, "{account}");
        }
    }

    #[test]
    fn an_account_that_names_nobody_gives_no_name() {
        for account in ["", "admin", "Administrator", "front-desk 2", "J"] {
            let named = OwnName::from_account(account);
            assert!(named.is_none(), "{account}");
        }
        assert_eq!(
            format!("{:?}", OwnName::from_account("Robin Hale").unwrap()),
            "OwnName(..)"
        );
    }
}
