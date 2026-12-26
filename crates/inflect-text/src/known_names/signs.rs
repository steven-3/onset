//! Whether the words around an ordinary word say that a name was said: "open cursor" and "the
//! cursor app", not "the cursor blinks". A word counts only in the same clause, and a name with a
//! small letter is a smaller mistake than a name in place of a word, so in doubt the answer is no.

use super::is_a_name;
use super::list::{Kind, Sense};
use crate::learn::is_function_word;
use crate::smart::words::Word;

/// A place in a dictation where a name may have been said.
pub(super) struct Around<'a> {
    pub words: &'a [Word<'a>],
    pub start: usize,
    pub end: usize,
}

impl Around<'_> {
    /// The word `back` places before the name, in its clause.
    fn before(&self, back: usize) -> Option<&Word<'_>> {
        let at = self.start.checked_sub(back)?;
        let joined = (at..self.start)
            .all(|i| !self.words[i].ends_clause() && !self.words[i + 1].starts_line());
        joined.then(|| &self.words[at])
    }

    /// The word `on` places after the name, in its clause.
    fn after(&self, on: usize) -> Option<&Word<'_>> {
        let at = self.end + on - 1;
        let word = self.words.get(at)?;
        let joined = (self.end..=at)
            .all(|i| !self.words[i - 1].ends_clause() && !self.words[i].starts_line());
        joined.then_some(word)
    }

    /// Whether the name fits here. `runs` is true when it is an app that runs on this computer.
    pub fn shows(&self, kind: Kind, sense: Sense, runs: bool) -> bool {
        let next = self.after(1);
        let next_is = |list: &[&str]| next.is_some_and(|w| w.is_any(list));
        let about = || runs || self.is_about_software();
        match sense {
            Sense::Always => true,
            Sense::Running => runs,
            Sense::Thing(not) | Sense::Loose(not) | Sense::Misheard(not) if next_is(not) => false,
            Sense::Thing(_) => {
                self.is_all_there_is()
                    || self.is_named(kind)
                    || self.is_led_to(kind.before(), LEADS_TO)
                    || self.is_installed()
                    || (self.end == self.start + 1 && self.opens_sentence() && about())
            }
            Sense::Loose(_) => {
                self.is_named(kind)
                    || self.is_installed()
                    || (self.is_led_to(kind.before(), LEADS_TO) && about())
            }
            Sense::Person => {
                self.is_named(kind)
                    || self.is_installed()
                    || (self.is_led_to(GETS, SWITCHES) && about())
            }
            Sense::Misheard(_) => {
                self.is_version()
                    || self.is_installed()
                    || ((next_is(kind.after()) || self.is_led_to(GETS, SWITCHES)) && about())
            }
            Sense::Asked(only) => next_is(only) || self.is_led_to(TALKS_TO, &[]),
            Sense::Only(before) => {
                next_is(before)
                    && (self.has_an_article() || self.before(1).is_some_and(|w| w.is_any(GETS_ONE)))
                    && about()
            }
        }
    }

    /// The word after the name says what it is: "the Linear ticket", "Opus 4.5".
    fn is_named(&self, kind: Kind) -> bool {
        self.after(1).is_some_and(|w| w.is_any(kind.after()))
            || (kind == Kind::Model && self.is_version())
    }

    /// "I have Qwen installed", "I have Codex running".
    fn is_installed(&self) -> bool {
        self.after(1)
            .is_some_and(|w| w.is_any(&["installed", "running"]))
            && self
                .before(1)
                .is_some_and(|w| w.is_any(&["get", "got", "had", "has", "have"]))
    }

    /// The name is what a command installs or starts: "brew install docker", "npx supabase".
    pub fn is_typed_as_a_package(&self) -> bool {
        const VERBS: &[&str] = &[
            "add",
            "create",
            "exec",
            "i",
            "install",
            "remove",
            "uninstall",
            "update",
            "upgrade",
        ];
        for back in 1..=6 {
            let Some(word) = self.before(back) else {
                return false;
            };
            if word.is_any(&["bunx", "npx"]) {
                return back == 1;
            }
            if word.is_any(VERBS) {
                return self.before(back + 1).is_some_and(|w| {
                    w.is_any(&[
                        "apt", "brew", "bun", "cargo", "cask", "npm", "pip", "pnpm", "yarn",
                    ])
                });
            }
            // Other packages may stand between, but no words of a sentence.
            if is_function_word(&word.core.to_ascii_lowercase()) {
                return false;
            }
        }
        false
    }

    /// Nothing was said but the name, and it is heard as two words: "Type script."
    fn is_all_there_is(&self) -> bool {
        self.start == 0 && self.end == self.words.len() && self.end > 1
    }

    fn opens_sentence(&self) -> bool {
        self.start == 0
            || self.words[self.start].starts_line()
            || self.words[self.start - 1].ends_sentence()
    }

    /// One of `leads`, or one of `to` and a "to", stands before the name with no article between,
    /// and the sentence goes on after it as it does after a name. In "in linear time", "ask opus
    /// questions" and "with notion of" it does not.
    fn is_led_to(&self, leads: &[&str], to: &[&str]) -> bool {
        let Some(prev) = self.before(1) else {
            return false;
        };
        let leads = prev.is_any(leads)
            || (prev.is("to")
                && (2..=6).any(|back| self.before(back).is_some_and(|w| w.is_any(to))));
        leads
            && !self.after(1).is_some_and(|w| w.is("of"))
            && self
                .after(1)
                .is_none_or(|w| is_function_word(&w.core.to_ascii_lowercase()) || w.is_any(GO_ON))
    }

    /// "my", "an" or "the" stands before the name.
    pub fn has_an_article(&self) -> bool {
        self.before(1).is_some_and(|w| w.is_any(ARTICLES))
    }

    /// The letters belong to a longer spelling: "N P R", "D U N S M U I R".
    pub fn is_being_spelled(&self) -> bool {
        let letter = |w: Option<&Word<'_>>| {
            w.is_some_and(|w| {
                w.core.len() == 1
                    && w.core.starts_with(|c: char| c.is_ascii_alphabetic())
                    && !w.is_any(&["a", "i"])
            })
        };
        letter(self.before(1)) || letter(self.after(1))
    }

    /// "2.5", "4", "two point five" after the name.
    fn is_version(&self) -> bool {
        let Some(next) = self.after(1) else {
            return false;
        };
        let digits = |n: &str| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit());
        next.core
            .split_once('.')
            .is_some_and(|(a, b)| digits(a) && digits(b))
            || (is_number(next) && self.after(2).is_some_and(|w| w.is("point")))
    }

    /// Another word in the sentence is one of somebody who works with software, or a name that is
    /// no ordinary word.
    fn is_about_software(&self) -> bool {
        let from = self.words[..self.start]
            .iter()
            .rposition(Word::ends_sentence)
            .map_or(0, |at| at + 1);
        let to = self.words[self.end - 1..]
            .iter()
            .position(Word::ends_sentence)
            .map_or(self.words.len(), |at| self.end + at);
        self.words[from..self.start]
            .iter()
            .chain(self.words.get(self.end..to).unwrap_or_default())
            .any(|w| w.is_any(SOFTWARE) || is_a_name(w.core))
    }
}

fn is_number(word: &Word<'_>) -> bool {
    const NUMBERS: &[&str] = &[
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    word.is_any(NUMBERS) || word.core.bytes().all(|b| b.is_ascii_digit())
}

const ARTICLES: &[&str] = &[
    "a", "an", "her", "his", "my", "new", "old", "our", "the", "their", "this", "your",
];

/// Words after a name in a sentence that goes on: "open cursor first".
const GO_ON: &[&str] = &[
    "again",
    "also",
    "first",
    "instead",
    "last",
    "next",
    "now",
    "please",
    "right",
    "today",
    "tomorrow",
    "tonight",
    "yesterday",
];

/// Words before a program somebody gets or starts.
const GETS: &[&str] = &[
    "download",
    "downloaded",
    "downloading",
    "install",
    "installed",
    "installing",
    "run",
    "running",
    "tried",
    "try",
    "use",
    "using",
];

/// Verbs before one of a thing: "we get CORS errors", "set CORS headers".
const GETS_ONE: &[&str] = &[
    "add", "fix", "get", "getting", "got", "see", "seeing", "set",
];

/// Verbs that go over from one program to another with "to".
const SWITCHES: &[&str] = &["move", "moved", "switch", "switched", "switching"];

/// Words before somebody who is asked for something.
const TALKS_TO: &[&str] = &["ask", "asked", "asking", "let", "tell", "telling", "told"];

/// Verbs that lead to a place with "to": "switch to", "send it to".
pub(super) const LEADS_TO: &[&str] = &[
    "add",
    "added",
    "back",
    "connect",
    "deploy",
    "export",
    "forward",
    "import",
    "log",
    "migrate",
    "migrated",
    "move",
    "moved",
    "moving",
    "port",
    "ported",
    "post",
    "posted",
    "publish",
    "push",
    "pushed",
    "send",
    "sent",
    "set",
    "ship",
    "switch",
    "switched",
    "switching",
    "sync",
    "upload",
    "uploaded",
];

/// Words that say a sentence is about software.
pub(super) const SOFTWARE: &[&str] = &[
    "agent",
    "agents",
    "app",
    "backend",
    "branch",
    "browser",
    "bug",
    "build",
    "code",
    "codebase",
    "commit",
    "component",
    "config",
    "database",
    "deploy",
    "deployed",
    "docs",
    "editor",
    "endpoint",
    "frontend",
    "import",
    "imports",
    "install",
    "installed",
    "issue",
    "issues",
    "laptop",
    "library",
    "locally",
    "login",
    "migrate",
    "migrated",
    "migration",
    "model",
    "models",
    "package",
    "plugin",
    "prompt",
    "prompts",
    "prototype",
    "provider",
    "release",
    "repo",
    "repository",
    "request",
    "script",
    "server",
    "terminal",
    "test",
    "tests",
    "thread",
    "ticket",
    "tickets",
    "token",
    "tokens",
    "update",
    "upgrade",
    "version",
    "webhook",
    "website",
];
