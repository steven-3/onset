//! The languages people dictate in: their names, which one a dictation is in, and whether a text
//! can be in it.
//!
//! A speech model that is not told the language guesses it from the sound, and a short or fast
//! phrase is too little to guess from: "Merge it." came out in Chinese. So the recognizer is
//! always told, unless the user chose [`ANY_LANGUAGE`].

use crate::copy;

/// The value of `Settings::spoken_language` for people who mix languages.
pub const ANY_LANGUAGE: &str = "any";

const ENGLISH: &str = "en";

/// Every language a speech model of ours may list, by its code, sorted by name.
const LANGUAGES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("sq", "Albanian"),
    ("am", "Amharic"),
    ("ar", "Arabic"),
    ("hy", "Armenian"),
    ("as", "Assamese"),
    ("az", "Azerbaijani"),
    ("ba", "Bashkir"),
    ("eu", "Basque"),
    ("be", "Belarusian"),
    ("bn", "Bengali"),
    ("bs", "Bosnian"),
    ("br", "Breton"),
    ("bg", "Bulgarian"),
    ("my", "Burmese"),
    ("yue", "Cantonese"),
    ("ca", "Catalan"),
    ("zh", "Chinese"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("et", "Estonian"),
    ("fo", "Faroese"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("gl", "Galician"),
    ("ka", "Georgian"),
    ("de", "German"),
    ("el", "Greek"),
    ("gu", "Gujarati"),
    ("ht", "Haitian Creole"),
    ("ha", "Hausa"),
    ("haw", "Hawaiian"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("is", "Icelandic"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("jw", "Javanese"),
    ("kn", "Kannada"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("ko", "Korean"),
    ("lo", "Lao"),
    ("la", "Latin"),
    ("lv", "Latvian"),
    ("ln", "Lingala"),
    ("lt", "Lithuanian"),
    ("lb", "Luxembourgish"),
    ("mk", "Macedonian"),
    ("mg", "Malagasy"),
    ("ms", "Malay"),
    ("ml", "Malayalam"),
    ("mt", "Maltese"),
    ("mi", "Maori"),
    ("mr", "Marathi"),
    ("mn", "Mongolian"),
    ("ne", "Nepali"),
    ("no", "Norwegian"),
    ("nn", "Norwegian Nynorsk"),
    ("oc", "Occitan"),
    ("ps", "Pashto"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("pa", "Punjabi"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sa", "Sanskrit"),
    ("sr", "Serbian"),
    ("sn", "Shona"),
    ("sd", "Sindhi"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("so", "Somali"),
    ("es", "Spanish"),
    ("su", "Sundanese"),
    ("sw", "Swahili"),
    ("sv", "Swedish"),
    ("tl", "Tagalog"),
    ("tg", "Tajik"),
    ("ta", "Tamil"),
    ("tt", "Tatar"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("bo", "Tibetan"),
    ("tr", "Turkish"),
    ("tk", "Turkmen"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("vi", "Vietnamese"),
    ("cy", "Welsh"),
    ("yi", "Yiddish"),
    ("yo", "Yoruba"),
];

/// Codes a system uses for a language that a speech model knows by another one.
const OTHER_CODES: &[(&str, &str)] = &[
    ("nb", "no"),
    ("iw", "he"),
    ("in", "id"),
    ("fil", "tl"),
    ("jv", "jw"),
];

/// The code of the language a tag such as `en-US`, `zh_Hans_CN` or `de_DE.UTF-8` names.
fn code_of(tag: &str) -> String {
    let code = tag
        .trim()
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    OTHER_CODES
        .iter()
        .find(|(other, _)| *other == code)
        .map_or(code, |(_, ours)| (*ours).to_owned())
}

/// The name of the language of `tag`, or the tag itself when we have no name for it.
pub fn language_name(tag: &str) -> &str {
    let code = code_of(tag);
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or(tag, |(_, name)| name)
}

/// Whether `Settings::spoken_language` may hold `value`.
pub fn is_language_choice(value: &str) -> bool {
    value == ANY_LANGUAGE || LANGUAGES.iter().any(|(code, _)| *code == value)
}

/// The language a dictation is in: the user's choice, or this computer's first language when the
/// user chose none. `None` when any language may be spoken.
pub fn wanted_language(choice: Option<&str>, computer: Option<&str>) -> Option<String> {
    match choice {
        Some(ANY_LANGUAGE) => None,
        Some(chosen) => Some(chosen.to_owned()),
        None => Some(
            computer
                .map(code_of)
                .filter(|code| is_language_choice(code))
                .unwrap_or_else(|| ENGLISH.to_owned()),
        ),
    }
}

/// `wanted` as a model that lists `model_languages` names it. English when the model does not
/// know the language, and `None` when it does not know English either or lists nothing.
pub fn model_language<'a>(wanted: &str, model_languages: &'a [String]) -> Option<&'a str> {
    let find = |code: &str| {
        let same = |listed: &&String| listed.as_str() == code;
        let region = |listed: &&String| code_of(listed) == code;
        model_languages
            .iter()
            .find(same)
            .or_else(|| model_languages.iter().find(region))
            .map(String::as_str)
    };
    find(&code_of(wanted)).or_else(|| find(ENGLISH))
}

/// What a menu of languages shows for one speech model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageMenu {
    /// The value of `Settings::spoken_language` and the words for each choice.
    pub choices: Vec<(&'static str, &'static str)>,
    /// The choice in use, whether or not the user made it. It is what the model is told, so it
    /// is English for a language the model does not know.
    pub current: String,
    /// In place of the help line, when there is nothing to choose.
    pub note: Option<String>,
}

/// The menu for a model that lists `model_languages`. A list that is empty, as without a model,
/// offers every language.
pub fn language_menu(
    choice: Option<&str>,
    computer: Option<&str>,
    model_languages: &[String],
) -> LanguageMenu {
    let known: Vec<_> = LANGUAGES
        .iter()
        .filter(|(code, _)| {
            model_languages.is_empty() || model_languages.iter().any(|tag| code_of(tag) == *code)
        })
        .copied()
        .collect();
    if let ([only], [_]) = (known.as_slice(), model_languages) {
        return LanguageMenu {
            current: only.0.to_owned(),
            note: Some(copy::only_language(only.1)),
            choices: known,
        };
    }
    let current = wanted_language(choice, computer).map_or(ANY_LANGUAGE.to_owned(), |wanted| {
        model_language(&wanted, model_languages).map_or(wanted.clone(), code_of)
    });
    let any = (ANY_LANGUAGE, copy::ANY_LANGUAGE_LABEL);
    LanguageMenu {
        choices: known.into_iter().chain([any]).collect(),
        current,
        note: None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
    Armenian,
    Hebrew,
    Arabic,
    Devanagari,
    Bengali,
    Gurmukhi,
    Gujarati,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Sinhala,
    Thai,
    Lao,
    Tibetan,
    Myanmar,
    Georgian,
    Ethiopic,
    Khmer,
    Hangul,
    Kana,
    Han,
    /// A letter of a script none of our languages is written in.
    Other,
}

fn script_of(c: char) -> Script {
    match c {
        '\0'..='\u{24F}'
        | '\u{250}'..='\u{36F}'
        | '\u{1D00}'..='\u{1EFF}'
        | '\u{2C60}'..='\u{2C7F}'
        | '\u{A720}'..='\u{A7FF}'
        | '\u{FB00}'..='\u{FB06}'
        | '\u{FF21}'..='\u{FF5A}' => Script::Latin,
        '\u{370}'..='\u{3FF}' | '\u{1F00}'..='\u{1FFF}' => Script::Greek,
        '\u{400}'..='\u{52F}' | '\u{1C80}'..='\u{1C8F}' | '\u{2DE0}'..='\u{2DFF}' => {
            Script::Cyrillic
        }
        '\u{530}'..='\u{58F}' => Script::Armenian,
        '\u{590}'..='\u{5FF}' | '\u{FB1D}'..='\u{FB4F}' => Script::Hebrew,
        '\u{600}'..='\u{6FF}'
        | '\u{750}'..='\u{77F}'
        | '\u{8A0}'..='\u{8FF}'
        | '\u{FB50}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}' => Script::Arabic,
        '\u{900}'..='\u{97F}' => Script::Devanagari,
        '\u{980}'..='\u{9FF}' => Script::Bengali,
        '\u{A00}'..='\u{A7F}' => Script::Gurmukhi,
        '\u{A80}'..='\u{AFF}' => Script::Gujarati,
        '\u{B80}'..='\u{BFF}' => Script::Tamil,
        '\u{C00}'..='\u{C7F}' => Script::Telugu,
        '\u{C80}'..='\u{CFF}' => Script::Kannada,
        '\u{D00}'..='\u{D7F}' => Script::Malayalam,
        '\u{D80}'..='\u{DFF}' => Script::Sinhala,
        '\u{E00}'..='\u{E7F}' => Script::Thai,
        '\u{E80}'..='\u{EFF}' => Script::Lao,
        '\u{F00}'..='\u{FFF}' => Script::Tibetan,
        '\u{1000}'..='\u{109F}' => Script::Myanmar,
        '\u{10A0}'..='\u{10FF}' | '\u{1C90}'..='\u{1CBF}' => Script::Georgian,
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7FF}' => {
            Script::Hangul
        }
        '\u{1200}'..='\u{139F}' => Script::Ethiopic,
        '\u{1780}'..='\u{17FF}' => Script::Khmer,
        '\u{3005}'
        | '\u{3007}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{20000}'..='\u{3FFFF}' => Script::Han,
        '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9F}' => Script::Kana,
        _ => Script::Other,
    }
}

/// The scripts a language is written in besides the Latin one, which names and technical words
/// have in every language.
fn scripts_of(code: &str) -> &'static [Script] {
    match code {
        "el" => &[Script::Greek],
        "ru" | "uk" | "be" | "bg" | "mk" | "sr" | "bs" | "kk" | "mn" | "tg" | "tt" | "ba"
        | "uz" | "az" | "tk" => &[Script::Cyrillic],
        "hy" => &[Script::Armenian],
        "he" | "yi" => &[Script::Hebrew],
        "ar" | "fa" | "ur" | "ps" | "sd" => &[Script::Arabic],
        "hi" | "mr" | "ne" | "sa" => &[Script::Devanagari],
        "bn" | "as" => &[Script::Bengali],
        "pa" => &[Script::Gurmukhi, Script::Arabic],
        "gu" => &[Script::Gujarati],
        "ta" => &[Script::Tamil],
        "te" => &[Script::Telugu],
        "kn" => &[Script::Kannada],
        "ml" => &[Script::Malayalam],
        "si" => &[Script::Sinhala],
        "th" => &[Script::Thai],
        "lo" => &[Script::Lao],
        "bo" => &[Script::Tibetan],
        "my" => &[Script::Myanmar],
        "ka" => &[Script::Georgian],
        "am" => &[Script::Ethiopic],
        "km" => &[Script::Khmer],
        "ko" => &[Script::Hangul, Script::Han],
        "ja" => &[Script::Kana, Script::Han],
        "zh" | "yue" => &[Script::Han],
        _ => &[],
    }
}

/// How much of a text is written in a script its language does not use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForeignScript {
    foreign: usize,
    own: usize,
}

impl ForeignScript {
    /// Counts the letters of `text`, a dictation in `language`. A Chinese character or a kana
    /// says as much as two letters.
    pub fn in_text(text: &str, language: &str) -> Self {
        let scripts = scripts_of(&code_of(language));
        let mut count = Self { foreign: 0, own: 0 };
        for c in text.chars().filter(|c| c.is_alphabetic()) {
            let script = script_of(c);
            let weight = match script {
                Script::Han | Script::Kana | Script::Hangul => 2,
                _ => 1,
            };
            if script == Script::Latin || scripts.contains(&script) {
                count.own += weight;
            } else {
                count.foreign += weight;
            }
        }
        count
    }

    pub fn is_any(self) -> bool {
        self.foreign > 0
    }

    /// Whether the text as a whole is in another language. A name in its own script inside a
    /// sentence is not.
    pub fn is_most(self) -> bool {
        self.foreign > 0 && self.foreign >= self.own
    }

    /// Whether this text has less of another script than `other`.
    pub fn is_less_than(self, other: Self) -> bool {
        self.foreign * (other.foreign + other.own) < other.foreign * (self.foreign + self.own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_owned()).collect()
    }

    #[test]
    fn without_a_choice_the_computers_first_language_is_spoken() {
        let wanted = |choice, computer| wanted_language(choice, computer);
        assert_eq!(wanted(None, Some("en-US")).as_deref(), Some("en"));
        assert_eq!(wanted(None, Some("de_DE.UTF-8")).as_deref(), Some("de"));
        assert_eq!(wanted(None, Some("nb-NO")).as_deref(), Some("no"));
        assert_eq!(wanted(None, Some("tlh")).as_deref(), Some("en"));
        assert_eq!(wanted(None, None).as_deref(), Some("en"));
        assert_eq!(wanted(Some("es"), Some("en-US")).as_deref(), Some("es"));
        assert_eq!(wanted(Some(ANY_LANGUAGE), Some("en-US")), None);
    }

    #[test]
    fn a_model_is_told_only_a_language_it_lists() {
        let known = list(&["en", "fr", "zh"]);
        assert_eq!(model_language("fr", &known), Some("fr"));
        assert_eq!(model_language("zh-Hans-CN", &known), Some("zh"));
        assert_eq!(model_language("fi", &known), Some("en"));
        assert_eq!(model_language("fi", &list(&["fr", "de"])), None);
        assert_eq!(model_language("en", &[]), None);
        // A model that lists regions is told the one it lists.
        assert_eq!(
            model_language("en", &list(&["de-DE", "en-US"])),
            Some("en-US")
        );
    }

    #[test]
    fn the_menu_shows_the_languages_of_the_model_and_marks_the_one_in_use() {
        let nano = list(&["en", "fr", "de"]);
        let menu = language_menu(None, Some("fr-FR"), &nano);
        let codes: Vec<_> = menu.choices.iter().map(|(code, _)| *code).collect();
        assert_eq!(codes, ["en", "fr", "de", ANY_LANGUAGE]);
        assert_eq!(menu.current, "fr");
        assert_eq!(menu.note, None);
        assert_eq!(language_menu(Some("fi"), None, &nano).current, "en");
        assert_eq!(
            language_menu(Some(ANY_LANGUAGE), None, &nano).current,
            ANY_LANGUAGE
        );

        let english_only = language_menu(Some("fr"), None, &list(&["en"]));
        assert_eq!(english_only.choices, [("en", "English")]);
        assert_eq!(english_only.current, "en");
        assert!(english_only.note.is_some());

        let unknown = language_menu(Some("fi"), None, &[]);
        assert_eq!(unknown.choices.len(), LANGUAGES.len() + 1);
        assert_eq!(unknown.current, "fi");
    }

    #[test]
    fn languages_are_named_once_and_sorted_by_name() {
        assert!(LANGUAGES.windows(2).all(|pair| pair[0].1 < pair[1].1));
        let codes: std::collections::BTreeSet<_> = LANGUAGES.iter().map(|(code, _)| code).collect();
        assert_eq!(codes.len(), LANGUAGES.len());
        assert_eq!(language_name("de-AT"), "German");
        assert_eq!(language_name("tlh"), "tlh");
    }

    #[test]
    fn a_text_in_another_script_is_told_from_one_that_holds_a_name() {
        let whole = |text: &str, language: &str| ForeignScript::in_text(text, language).is_most();
        for (text, language) in [
            ("\u{5408}\u{5e76}\u{3002}", "en"),
            ("\u{421}\u{43f}\u{430}\u{441}\u{438}\u{431}\u{43e}.", "de"),
            ("OK \u{5408}\u{5e76}\u{3002}", "fr"),
            ("\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}", "ko"),
        ] {
            assert!(whole(text, language), "{text}");
        }
        for (text, language) in [
            ("Please ask \u{674e} about the invoice.", "en"),
            ("The Greek letter \u{3c0} is close to three.", "en"),
            ("That is such a d\u{e9}j\u{e0} vu.", "en"),
            ("Meet me at Stra\u{df}e des 17. Juni 135, Berlin.", "en"),
            (
                "Za\u{17c}\u{f3}\u{142}\u{107} g\u{119}\u{15b}l\u{105} ja\u{17a}\u{144}",
                "en",
            ),
            ("Merge it.", "zh"),
            ("GitHub\u{306e}PR\u{3092}\u{958b}\u{3044}\u{3066}", "ja"),
            ("5.6, 12:30!", "en"),
        ] {
            assert!(!whole(text, language), "{text}");
        }
        let mixed = ForeignScript::in_text("Merge it. \u{5408}\u{5e76}", "en");
        assert!(mixed.is_any() && !mixed.is_most());
        assert!(ForeignScript::in_text("Merge it.", "en").is_less_than(mixed));
        assert!(!mixed.is_less_than(mixed));
    }
}
