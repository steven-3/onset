//! Names of the tools, models and apps that people who work with software say, written right
//! without anybody teaching them: "T three code" is "T3 Code" and "a pen 2.5 model" is "Qwen
//! 2.5". The built-in names are in [`list`]. The names of the apps that run on this computer come
//! with each dictation and are matched the same way.
//!
//! Many of them are ordinary words too, or are heard as one. Such a word becomes the name only
//! where the words beside it say so (see [`signs`]). In doubt it stays as heard. The user's own
//! words come first: what their vocabulary reads or writes is left to it.

mod list;
mod signs;

use crate::learn::{is_function_word, is_ordinary};
use crate::phonetic::{FastMap, normalize_spelling};
use crate::smart::words::{Out, Word, split};
use crate::vocab::VocabMatcher;
use list::{Kind, NAMES, Sense};
use signs::Around;
use std::sync::LazyLock;

/// The most words one name is heard as: "graph Q L", "P N P M", "you eye are L".
const MOST_WORDS: usize = 5;
/// More letters than any name has.
const LONGEST: usize = 24;

/// One way a name is heard.
#[derive(Clone, Copy)]
struct Heard {
    write: &'static str,
    kind: Kind,
    sense: Sense,
    /// The name's own letters, which two ordinary words may spell too: "air table".
    own: bool,
    /// It is heard as more than one word.
    spaced: bool,
}

/// Every way a built-in name is heard, by its letters and digits: "nextjs" for "Next.js",
/// "next JS" and "Next J S".
static HEARD: LazyLock<FastMap<String, Heard>> = LazyLock::new(|| {
    let mut heard = FastMap::default();
    for (write, kind, own, ways) in NAMES {
        let name = |sense, own, spaced| Heard {
            write,
            kind: *kind,
            sense,
            own,
            spaced,
        };
        heard.insert(key(write), name(*own, true, write.contains(' ')));
        for (way, sense) in *ways {
            heard.insert(key(way), name(*sense, false, way.contains(' ')));
        }
    }
    heard
});

/// The apps a dictation may name: the one its words go to and the others that run.
#[derive(Debug, Clone, Default)]
pub(crate) struct AppNames {
    /// How each name that is no ordinary word is heard, and how it is written.
    heard: Vec<(Vec<u8>, String)>,
    /// The letters of every app, as [`key`] gives them, the one the words go to first.
    running: Vec<String>,
}

impl AppNames {
    /// `names` as the system gives them, the app the words go to first.
    pub(crate) fn new<S: AsRef<str>>(names: &[S]) -> Self {
        let mut apps = Self::default();
        for name in names {
            let Some(name) = plain_name(name.as_ref()) else {
                continue;
            };
            apps.running.push(key(name));
            // A built-in name knows better how it is heard.
            if is_ordinary_name(name) || key(name).len() < 4 || HEARD.contains_key(&key(name)) {
                continue;
            }
            for way in spoken(name) {
                if !apps.heard.iter().any(|(known, _)| *known == way) {
                    apps.heard.push((way, name.to_owned()));
                }
            }
        }
        apps
    }

    fn named(&self, key: &str) -> Option<&str> {
        if self.heard.is_empty() || key.len() < 4 {
            return None;
        }
        let folded = normalize_spelling(key.as_bytes());
        self.heard
            .iter()
            .find(|(way, _)| way == folded.as_bytes())
            .map(|(_, name)| name.as_str())
    }
}

/// The names a dictation is likely to have whatever its window shows: the built-in ones that mean
/// nothing else, and `apps`, the running apps as the system names them.
pub fn names_to_know<S: AsRef<str>>(apps: &[S]) -> Vec<String> {
    let built_in = NAMES
        .iter()
        .filter(|(_, kind, sense, _)| *sense == Sense::Always && *kind != Kind::Letters)
        .map(|(write, ..)| (*write).to_owned());
    let apps = apps
        .iter()
        .filter_map(|name| plain_name(name.as_ref()))
        .filter(|name| !is_ordinary_name(name))
        .map(str::to_owned);
    built_in.chain(apps).collect()
}

/// "Notes" and "System Settings" are words first.
fn is_ordinary_name(name: &str) -> bool {
    name.split(|c: char| !c.is_alphanumeric())
        .all(|word| word.is_empty() || is_ordinary(&word.to_lowercase()))
}

/// An app's name without what a build adds to it: "T3 Code" of "T3 Code (Nightly)".
fn plain_name(name: &str) -> Option<&str> {
    const BUILDS: &[&str] = &[
        "alpha", "beta", "canary", "dev", "insiders", "nightly", "preview",
    ];
    let mut name = name.split(['(', '[']).next()?.trim();
    while let Some((rest, last)) = name.rsplit_once(' ') {
        if !BUILDS.iter().any(|b| last.eq_ignore_ascii_case(b)) && last != "-" {
            break;
        }
        name = rest.trim_end();
    }
    let written = !name.is_empty() && name.len() <= 40 && name.is_ascii();
    written.then_some(name)
}

/// The ways a name is heard, spelled as [`AppNames::named`] looks it up. A digit may be written as
/// its word and the letter before it as its name: "T3" is "tea three".
fn spoken(name: &str) -> Vec<Vec<u8>> {
    const DIGITS: [&[&str]; 10] = [
        &["zero", "oh"],
        &["one"],
        &["two", "to", "too"],
        &["three"],
        &["four", "for"],
        &["five"],
        &["six"],
        &["seven"],
        &["eight"],
        &["nine"],
    ];
    let letters = key(name);
    let mut ways = vec![String::new()];
    let bytes = letters.as_bytes();
    for (at, &byte) in bytes.iter().enumerate() {
        let one = [byte];
        let mut says = vec![std::str::from_utf8(&one).unwrap_or_default()];
        if byte.is_ascii_digit() {
            says.extend(DIGITS[usize::from(byte - b'0')]);
        } else if at == 0 && bytes.get(1).is_some_and(u8::is_ascii_digit) {
            says.extend(letter_names(byte));
        }
        ways = ways
            .iter()
            .flat_map(|way| says.iter().map(move |say| format!("{way}{say}")))
            .collect();
        ways.truncate(32);
    }
    ways.iter()
        .map(|way| normalize_spelling(way.as_bytes()).as_bytes().to_vec())
        .collect()
}

fn letter_names(letter: u8) -> &'static [&'static str] {
    match letter {
        b'b' => &["be", "bee"],
        b'c' => &["see", "sea"],
        b'g' => &["gee"],
        b'k' => &["kay"],
        b'p' => &["pea", "pee"],
        b'q' => &["cue", "queue"],
        b'r' => &["are"],
        b't' => &["tea", "tee"],
        b'x' => &["ex"],
        _ => &[],
    }
}

/// The letters and digits of `text`, in lower case.
fn key(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `text` with the names in it written right, or nothing when there is none to write.
pub(crate) fn write_names(text: &str, own: &VocabMatcher) -> Option<String> {
    let words = split(text);
    let mut out: Option<Out> = None;
    let mut i = 0;
    while i < words.len() {
        let Some((end, name)) = name_at(&words, i, own) else {
            if let Some(out) = &mut out {
                out.word(&words[i]);
            }
            i += 1;
            continue;
        };
        let out = out.get_or_insert_with(|| {
            let mut out = Out::with_capacity(text.len());
            words[..i].iter().for_each(|word| out.word(word));
            out
        });
        out.gap(words[i].gap);
        out.push(words[i].lead);
        out.push(&name);
        out.push(words[end - 1].trail);
        i = end;
    }
    out.map(Out::finish)
}

/// The name that starts at `i` and the word after it, unless it is written right already.
fn name_at(words: &[Word<'_>], i: usize, own: &VocabMatcher) -> Option<(usize, String)> {
    if !words[i].lead.chars().all(|c| "\"'“‘([".contains(c)) {
        return None;
    }
    let mut letters = String::new();
    let mut best = None;
    for end in i + 1..=words.len().min(i + MOST_WORDS) {
        let word = &words[end - 1];
        if end > i + 1 && (!joins(&words[end - 2]) || !word.lead.is_empty() || word.starts_line()) {
            break;
        }
        // "vercel.json", "api_key" and "docker/build" are code.
        if word.trail.starts_with(['/', '_', '\\', '(', '=', '@'])
            || word
                .core
                .contains(|c: char| !c.is_alphanumeric() && !".-'\u{2019}".contains(c))
        {
            break;
        }
        let part = key(word.core);
        // "Z-A-P-I-E-R" is a spelling, which has a rule of its own.
        if part.len() > 4 && word.core.split('-').all(|letter| letter.len() == 1) {
            break;
        }
        if part.is_empty() || letters.len() + part.len() > LONGEST {
            break;
        }
        letters.push_str(&part);
        let around = Around {
            words,
            start: i,
            end,
        };
        if let Some(name) = read(&letters, &around, own.apps()) {
            best = Some((end, name.to_owned()));
        } else if let Some((stem, ending)) = split_ending(word.core) {
            let one = &letters[..letters.len() - part.len() + key(stem).len()];
            if let Some(name) = read(one, &around, own.apps()) {
                best = Some((end, format!("{name}{ending}")));
            }
        } else if end == i + 1
            && let Some(one) = letters.strip_suffix('s')
            && let Some(heard) = HEARD.get(one).filter(|h| h.kind == Kind::Letters)
            && letters != "cis"
            && !around.is_being_spelled()
        {
            best = Some((end, format!("{}s", heard.write)));
        }
    }
    let (end, mut name) = best?;
    let around = Around {
        words,
        start: i,
        end,
    };
    // "npm install react": a package has small letters.
    if around.is_typed_as_a_package() {
        if name.contains([' ', '.']) {
            return None;
        }
        name = name.to_lowercase();
    }
    let said = said(words, i, end);
    (said != name && !is_own(&said, &name, own)).then_some((end, name))
}

/// Whether the word after `word` may be of the same name: "E.S. lint" goes on, "Next. JS" does not.
fn joins(word: &Word<'_>) -> bool {
    let initials = || word.core.contains('.') && word.core.split('.').all(|part| part.len() == 1);
    word.trail.is_empty() || (word.trail == "." && initials())
}

/// The name that `letters` are heard for, when the words around them allow it.
fn read<'a>(letters: &str, around: &Around<'_>, apps: &'a AppNames) -> Option<&'a str> {
    let Some(heard) = HEARD.get(letters) else {
        return apps.named(letters);
    };
    let sense = sense_of(heard, letters, around)?;
    let runs = apps.running.iter().any(|app| *app == key(heard.write));
    around.shows(heard.kind, sense, runs).then_some(heard.write)
}

/// How sure these very words are the name, or nothing when they cannot be: `letters` alone do not
/// tell "superbase" from "super base".
fn sense_of(heard: &Heard, letters: &str, around: &Around<'_>) -> Option<Sense> {
    if around.is_being_spelled() {
        return None;
    }
    let parts = &around.words[around.start..around.end];
    if let [word] = parts {
        // Two words mean something else, "superbase" does not.
        let joined = heard.spaced && !heard.own && !word.core.contains('-');
        return Some(match heard.sense {
            Sense::Thing(_) if joined => Sense::Always,
            sense => sense,
        });
    }
    if !heard.own {
        return Some(heard.sense);
    }
    let letter = |w: &Word<'_>| w.core.len() == 1;
    let spelled = parts.iter().all(letter);
    let holds_on = |w: &Word<'_>| !letter(w) && is_function_word(&w.core.to_ascii_lowercase());
    let ordinary = |w: &Word<'_>| !letter(w) && is_ordinary(&w.core.to_ascii_lowercase());
    let another = if spelled {
        // A whole word spelled out has a rule of its own.
        letters.len() > 4
    } else {
        // "When I phone her", "export it from my SQL file".
        heard.kind == Kind::Letters
            || (parts[0].is("i") && !around.has_an_article())
            || parts.iter().any(holds_on)
    };
    if another {
        None
    } else if parts.iter().all(ordinary) {
        Some(Sense::Thing(&[]))
    } else {
        Some(heard.sense)
    }
}

/// Whether `word` is a built-in name in some sentences and none in others: [`write_names`] knows
/// from the words around it when "quinn" is "Qwen" and when it is somebody.
pub(crate) fn may_be_a_name(word: &str) -> bool {
    HEARD
        .get(&key(word))
        .is_some_and(|heard| heard.sense != Sense::Always)
}

/// Whether `word` is one of somebody who works with software, or always a built-in name.
pub(crate) fn is_about_software(word: &str) -> bool {
    signs::SOFTWARE.iter().any(|w| w.eq_ignore_ascii_case(word)) || is_a_name(word)
}

/// Whether `word` is a verb that a "to" and a place follow: "push it to GitHub".
pub(crate) fn leads_to_a_place(word: &str) -> bool {
    signs::LEADS_TO.iter().any(|w| w.eq_ignore_ascii_case(word))
}

/// Whether `word` alone is always a built-in name: "npm".
fn is_a_name(word: &str) -> bool {
    HEARD
        .get(&key(word))
        .is_some_and(|heard| heard.sense == Sense::Always)
}

fn said(words: &[Word<'_>], start: usize, end: usize) -> String {
    let mut said = String::new();
    for word in &words[start..end] {
        if !said.is_empty() {
            said.push(' ');
        }
        said.push_str(word.core);
    }
    said
}

/// "Vercel" and "'s".
fn split_ending(core: &str) -> Option<(&str, &str)> {
    ["'s", "\u{2019}s"]
        .into_iter()
        .find_map(|ending| Some((core.strip_suffix(ending)?, ending)))
}

/// The user's vocabulary writes these words itself, or reads them as they are, or the window in
/// front shows them so.
fn is_own(said: &str, name: &str, own: &VocabMatcher) -> bool {
    let of_the_name = |word: &str| name.split(' ').any(|n| n.eq_ignore_ascii_case(word));
    if said
        .split(' ')
        .any(|word| own.is_shown(word) && !of_the_name(word))
    {
        return true;
    }
    if own.is_empty() {
        return false;
    }
    let writes_name = name.split(' ').all(|word| own.has_own_word(word));
    own.apply(said) != said || (!writes_name && said.split(' ').all(|word| own.reads(word)))
}

/// Whether `word` is a word of a built-in name and no ordinary word, spelled as the name is.
pub(crate) fn is_word_of_a_name(word: &str) -> bool {
    static WORDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
        let mut words: Vec<_> = NAMES
            .iter()
            .flat_map(|(write, ..)| write.split(' '))
            .filter(|word| !is_ordinary(&word.to_lowercase()))
            .collect();
        words.sort_unstable();
        words
    });
    WORDS.binary_search(&word).is_ok()
}

#[cfg(test)]
mod tests {
    use super::write_names;
    use crate::vocab::VocabMatcher;
    use inflect_core::{VocabEntry, VocabId, VocabSource};

    fn written(said: &str, apps: &[&str]) -> String {
        let vocabulary = VocabMatcher::default().with_apps(apps);
        write_names(said, &vocabulary).unwrap_or_else(|| said.to_owned())
    }

    fn entry(term: &str, heard_as: &[&str]) -> VocabEntry {
        VocabEntry {
            id: VocabId::new(term),
            term: term.to_owned(),
            heard_as: heard_as.iter().map(|&h| h.to_owned()).collect(),
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        }
    }

    #[test]
    fn names_nobody_taught() {
        for (said, wrote) in [
            ("Open the T three code window.", "Open the T3 Code window."),
            ("I closed T3 code.", "I closed T3 Code."),
            ("Quen is loading.", "Qwen is loading."),
            ("Pull the Quinn model.", "Pull the Qwen model."),
            (
                "The Penn model needs an update.",
                "The Qwen model needs an update.",
            ),
            ("Try pen 2.5 on this.", "Try Qwen 2.5 on this."),
            (
                "I have pen installed on the server.",
                "I have Qwen installed on the server.",
            ),
            (
                "Ask cloud to rename the file.",
                "Ask Claude to rename the file.",
            ),
            ("Start clawed code and wait.", "Start Claude Code and wait."),
            (
                "Open it in cursor and run it.",
                "Open it in Cursor and run it.",
            ),
            (
                "Install the cursor extension.",
                "Install the Cursor extension.",
            ),
            (
                "Add a linear ticket for Ana.",
                "Add a Linear ticket for Ana.",
            ),
            (
                "Move the issue to done in linear.",
                "Move the issue to done in Linear.",
            ),
            (
                "Post it in slack when the build is done.",
                "Post it in Slack when the build is done.",
            ),
            (
                "Write it as a react component.",
                "Write it as a React component.",
            ),
            ("Build the docker image.", "Build the Docker image."),
            (
                "The Superbase logs are empty.",
                "The Supabase logs are empty.",
            ),
            ("It breaks on versal's side.", "It breaks on Vercel's side."),
            (
                "Two A P I calls and three prs.",
                "Two API calls and three PRs.",
            ),
            (
                "We get a cause error in the browser.",
                "We get a CORS error in the browser.",
            ),
            ("Fix the E.S. Lint warnings.", "Fix the ESLint warnings."),
            ("Run NPM install.", "Run npm install."),
            (
                "Run npm install react and superbase.",
                "Run npm install react and Supabase.",
            ),
            ("npm install Superbase vite", "npm install supabase vite"),
            ("Sudo brew install docker.", "Sudo brew install docker."),
            (
                "Use npm install for superbase.",
                "Use npm install for Supabase.",
            ),
            ("Call me on my I phone.", "Call me on my iPhone."),
            (
                "Generate the drizzle migration.",
                "Generate the Drizzle migration.",
            ),
        ] {
            assert_eq!(written(said, &[]), wrote);
        }
    }

    #[test]
    fn ordinary_words_stay() {
        for said in [
            "My pen ran out of ink.",
            "Use pen and paper for the first prototype.",
            "Tell me when the model is ready.",
            "Penn Station was packed.",
            "Tell Quinn I said hello.",
            "Ask Gwen about the login test.",
            "Move the cursor to the end of the line.",
            "The cursor keeps blinking in the editor.",
            "It is a linear model of the growth.",
            "The search runs in linear time.",
            "Give the server team some slack.",
            "How did they react to the update?",
            "I had no notion of what the app does.",
            "The shirt has a red stripe on the sleeve.",
            "Please whisper in the library.",
            "The docker waved from the pier.",
            "His grandfather was a docker.",
            "She read a haiku about the snow.",
            "The llama spat at my brother.",
            "See you next week.",
            "There is rust on the car door.",
            "We serve granola with milk.",
            "There is not a cloud in the sky.",
            "The cloud app is down.",
            "The cat clawed the sofa.",
            "When I phone her, she never answers.",
            "The apple cores go in the compost.",
            "Of course the policy is new.",
            "A super base for the lamp.",
            "We drank home brew at his place.",
            "I listen to N P R in the car.",
            "Run docker/build.sh and read vercel.json.",
            "The street is D U N S M U I R.",
            "Send the prompt to Gwen and ask her to try it.",
            "The root cause errors are listed in the ticket.",
            "Test flight tickets are in the app.",
            "Let codecs of old files stay in the library.",
            "The copilot of the plane tested the app.",
        ] {
            assert_eq!(written(said, &[]), said);
        }
    }

    #[test]
    fn a_running_app_is_written_as_the_system_names_it() {
        let apps = [
            "Ghostfox Nightly",
            "K9 Mailer (Beta)",
            "T3 Code (Nightly)",
            "Notes",
            "Zed",
        ];
        for (said, wrote) in [
            (
                "Close ghost fox and open it again.",
                "Close Ghostfox and open it again.",
            ),
            ("Open K nine mailer.", "Open K9 Mailer."),
            ("Restart E3 code now.", "Restart T3 Code now."),
            ("Take notes on this.", "Take notes on this."),
            ("I opened it in zed.", "I opened it in Zed."),
        ] {
            assert_eq!(written(said, &apps), wrote);
        }
        assert_eq!(written("Restart E3 code now.", &[]), "Restart E3 code now.");
        assert_eq!(written("From a to zed.", &[]), "From a to zed.");
    }

    #[test]
    fn the_users_own_words_come_first() {
        let own = VocabMatcher::compile(&[
            entry("Penn", &[]),
            entry("Versal Labs", &["versal"]),
            entry("T3 Code", &[]),
        ]);
        assert_eq!(write_names("Pull the Penn model.", &own), None);
        assert_eq!(write_names("Mail versal today.", &own), None);
        // The vocabulary knows how its own words sound.
        assert_eq!(write_names("Open T three code.", &own), None);
        assert_eq!(own.apply("Open T three code."), "Open T3 Code.");
    }

    #[test]
    fn ways_of_hearing_are_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for (write, _, _, ways) in super::NAMES {
            assert!(seen.insert(super::key(write)), "{write} is listed twice");
            for (way, _) in *ways {
                let way_key = super::key(way);
                assert!(way_key.len() <= super::LONGEST);
                assert!(
                    way_key == super::key(write) || seen.insert(way_key),
                    "{way} is listed twice"
                );
            }
        }
    }
}
