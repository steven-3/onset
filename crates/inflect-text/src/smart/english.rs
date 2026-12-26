//! The rules read English cues, so they run only on a dictation that shows it is English: it
//! holds at least one common English word, and no fewer of them than other words. Names do not
//! count either way, so "Conozco New Line Cinema desde niño" is not English and "Please ask 李
//! about the twenty five dollars" is: a word capitalized inside a sentence, a word in another
//! script and a single letter are left out of the count.

use crate::common_words::is_common_english_word;

/// Function words of Spanish, French, German, Italian, Portuguese and Dutch that are not also
/// English words, sorted for a binary search.
const FOREIGN_WORDS: &[&str] = &[
    "aber",
    "anche",
    "auch",
    "auf",
    "aux",
    "avec",
    "ce",
    "cette",
    "che",
    "como",
    "dans",
    "das",
    "della",
    "der",
    "des",
    "dos",
    "du",
    "een",
    "ein",
    "eine",
    "el",
    "elle",
    "es",
    "est",
    "est\u{e1}",
    "et",
    "f\u{fc}r",
    "het",
    "ich",
    "ik",
    "il",
    "ils",
    "ist",
    "je",
    "las",
    "le",
    "les",
    "los",
    "maar",
    "mais",
    "mi",
    "mis",
    "mit",
    "muy",
    "nicht",
    "niet",
    "nous",
    "n\u{e3}o",
    "oder",
    "ou",
    "para",
    "pas",
    "pero",
    "porque",
    "pour",
    "que",
    "qui",
    "se",
    "sie",
    "sind",
    "sono",
    "su",
    "sus",
    "tr\u{e8}s",
    "tu",
    "uma",
    "un",
    "una",
    "und",
    "une",
    "voc\u{ea}",
    "vous",
    "wij",
    "wir",
    "y",
    "zijn",
    "zu",
    "\u{e8}",
];

/// Function words that no other language in [`FOREIGN_WORDS`] has. One of them, and no word of
/// another language, is enough for a short sentence of rarer words: "The box weighs six pounds."
const ONLY_ENGLISH: &[&str] = &[
    "are", "from", "have", "that", "the", "they", "this", "with", "you", "your",
];

/// English words the rules read that the common word list leaves out: numbers, units and
/// months, sorted for a binary search.
const SPOKEN_ENGLISH: &[&str] = &[
    "am",
    "april",
    "august",
    "billion",
    "bullet",
    "cents",
    "december",
    "dollar",
    "dollars",
    "eight",
    "eighteen",
    "eighth",
    "eighty",
    "eleven",
    "february",
    "fifteen",
    "fifth",
    "fifty",
    "finally",
    "firstly",
    "five",
    "forty",
    "four",
    "fourteen",
    "fourth",
    "hundred",
    "january",
    "july",
    "june",
    "lastly",
    "march",
    "may",
    "million",
    "nine",
    "nineteen",
    "ninety",
    "ninth",
    "november",
    "october",
    "one",
    "paragraph",
    "percent",
    "pm",
    "quote",
    "secondly",
    "september",
    "seven",
    "seventeen",
    "seventh",
    "seventy",
    "six",
    "sixteen",
    "sixth",
    "sixty",
    "spelled",
    "ten",
    "tenth",
    "third",
    "thirdly",
    "thirteen",
    "thirty",
    "thousand",
    "three",
    "twelve",
    "twenty",
    "two",
    "unquote",
    "zero",
];

/// Words of greetings, thanks and goodnights in Spanish, French, Italian, German and Portuguese
/// that are not English words, sorted for a binary search. A short message in another language
/// may hold one of these and none of [`FOREIGN_WORDS`]: "Merci beaucoup, bonne nuit."
const MESSAGE_WORDS: &[&str] = &[
    "adios",
    "amigo",
    "amigos",
    "beaucoup",
    "bitte",
    "bonjour",
    "bonne",
    "bonsoir",
    "buena",
    "buenas",
    "buenos",
    "buona",
    "buongiorno",
    "ciao",
    "danke",
    "dias",
    "gracias",
    "grazie",
    "gute",
    "guten",
    "hola",
    "merci",
    "nacht",
    "noche",
    "notte",
    "nuit",
    "obrigada",
    "obrigado",
    "salut",
    "schlaf",
    "tchau",
    "vemos",
];

pub(crate) fn is_foreign_word(word: &str) -> bool {
    FOREIGN_WORDS.binary_search(&word).is_ok()
}

pub(crate) fn is_spoken_english_word(word: &str) -> bool {
    SPOKEN_ENGLISH.binary_search(&word).is_ok()
}

pub(crate) fn looks_english(text: &str) -> bool {
    let mut english = 0;
    let mut other = 0;
    let (mut only_english, mut foreign) = (false, false);
    let mut sentence_start = true;
    let mut lower = String::new();
    for chunk in text.split_whitespace() {
        let starts_sentence = sentence_start;
        sentence_start = chunk.ends_with(['.', '!', '?']);
        let word = chunk.trim_matches(|c: char| !c.is_alphanumeric());
        only_english |= word.eq_ignore_ascii_case("it's") || word.eq_ignore_ascii_case("it’s");
        let word = word
            .strip_suffix("'s")
            .or_else(|| word.strip_suffix("\u{2019}s"))
            .unwrap_or(word);
        if word.len() < 2 || !word.chars().all(char::is_alphabetic) {
            continue;
        }
        let name = !starts_sentence && word.chars().next().is_some_and(char::is_uppercase);
        if name || word.chars().any(|c| !is_latin(c)) {
            continue;
        }
        let base = if word
            .bytes()
            .any(|b| b.is_ascii_uppercase() || !b.is_ascii())
        {
            lower.clear();
            lower.extend(word.chars().flat_map(char::to_lowercase));
            lower.as_str()
        } else {
            word
        };
        let known_foreign = FOREIGN_WORDS.binary_search(&base).is_ok() || !base.is_ascii();
        foreign |= known_foreign;
        only_english |= ONLY_ENGLISH.contains(&base);
        if !known_foreign
            && (is_common_english_word(base) || SPOKEN_ENGLISH.binary_search(&base).is_ok())
        {
            english += 1;
        } else {
            other += 1;
        }
    }
    english > 0 && english >= other || only_english && !foreign
}

/// Whether a dictation shows another language: it does not read as English, and it holds a
/// function word or a message word of another language, or a letter outside ASCII. A short
/// message of words the common word list leaves out ("Cool.", "Lol.") shows none of them, and
/// neither do letters: "ES Lint complains".
pub(super) fn looks_foreign(text: &str) -> bool {
    !looks_english(text)
        && text.split_whitespace().any(|chunk| {
            let word = chunk.trim_matches(|c: char| !c.is_alphanumeric());
            let lower = word.to_ascii_lowercase();
            word.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
                || (FOREIGN_WORDS.binary_search(&lower.as_str()).is_ok()
                    && !word.bytes().all(|b| b.is_ascii_uppercase()))
                || MESSAGE_WORDS.binary_search(&lower.as_str()).is_ok()
        })
}

fn is_latin(c: char) -> bool {
    c.is_ascii() || ('\u{00C0}'..='\u{024F}').contains(&c)
}

#[cfg(test)]
mod tests {
    #[test]
    fn word_lists_are_sorted_for_binary_search() {
        for list in [
            super::FOREIGN_WORDS,
            super::SPOKEN_ENGLISH,
            super::MESSAGE_WORDS,
        ] {
            assert!(list.windows(2).all(|pair| pair[0] < pair[1]), "{list:?}");
        }
    }

    #[test]
    fn no_message_word_is_english() {
        for word in super::MESSAGE_WORDS {
            assert!(
                !crate::common_words::is_common_english_word(word)
                    && super::SPOKEN_ENGLISH.binary_search(word).is_err(),
                "{word}"
            );
        }
    }
}
