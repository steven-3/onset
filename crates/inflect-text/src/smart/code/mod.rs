//! Code said out loud, written as one would type it: "config dot py" is "config.py", "dash dash
//! verbose" is "--verbose" and "git checkout dash b" is "git checkout -b". "Dot", "dash", "slash"
//! and "at" are ordinary words too, so a sign is written only where what it joins shows what is
//! meant: a file ending, a web address, a program, a folder.
//!
//! Where the words go decides how much of that is enough ([`Place`]). In mail, chat and notes
//! only what can be nothing else changes. A terminal gets a whole command as it is typed there
//! (`command.rs`), and everything else is read sign by sign (`signs.rs`).
//!
//! Runs on the transcript, before filler removal takes "dash dash" for a stutter.

mod command;
mod signs;
mod tables;

use super::words::{Word, split};
use inflect_core::{CodePlace as Place, ModeKind};
use std::borrow::Cow;
use tables::{ENDINGS, PROGRAMS, Program};

/// The place a mode writes for, when the app the words go to is not known.
pub(crate) fn place_of(mode: &ModeKind) -> Place {
    if matches!(mode, ModeKind::Prompt) {
        Place::Code
    } else {
        Place::Prose
    }
}

/// `text` with the code in it written as code, or nothing when there is none.
pub(crate) fn write(text: &str, place: Place) -> Option<String> {
    signs::write(text, place)
}

/// The command `text` is, when it is one from its first word to its last.
pub(crate) fn command_line(text: &str, place: Place) -> Option<String> {
    (place != Place::Prose)
        .then(|| command::read(text, place))
        .flatten()
}

/// A word that is written as it stands, at the start of a sentence too: "config.py", ".env",
/// "npm", "--force", and "git" before one of its commands.
pub(crate) fn keeps_its_case(word: &str, rest: &str) -> bool {
    let word = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"']);
    if let Some(sign) = word.chars().next().filter(|c| ".-@~$".contains(*c)) {
        let name = word.trim_start_matches(sign);
        return name.starts_with(|c: char| c.is_ascii_alphabetic()) && sign != '$';
    }
    if ["npm", "npx", "pnpm", "localhost", "kubectl"].contains(&word)
        || word.starts_with("localhost:")
    {
        return true;
    }
    if let Some((name, ending)) = word.rsplit_once('.') {
        return !name.is_empty() && (ENDINGS.contains(&ending) || is_domain(word));
    }
    ["cargo", "docker", "gh", "git", "yarn"].contains(&word)
        && rest
            .split_whitespace()
            .next()
            .is_some_and(|next| program(word).is_some_and(|p| command_of(p, next).is_some()))
}

/// A word that only code, a path or an address is: "src/main.rs", "--force", "robin@example.com".
/// Nobody may write it another way.
pub(crate) fn is_code(word: &str) -> bool {
    let inside = |sign: char| {
        word.split_once(sign).is_some_and(|(before, after)| {
            before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '@')
                && after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.')
        })
    };
    let date = word
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'/' || b == b'.');
    !date && (keeps_its_case(word, "") || inside('/') || inside('@') || inside('_'))
}

fn is_domain(text: &str) -> bool {
    let labels: Vec<&str> = text.split('.').collect();
    labels.len() > 1
        && labels.iter().all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && labels
            .last()
            .is_some_and(|last| tables::DOMAINS.contains(last))
}

fn is_letter(word: &Word<'_>) -> bool {
    word.core.len() == 1 && word.core.bytes().all(|b| b.is_ascii_alphabetic())
}

fn program(name: &str) -> Option<&'static Program> {
    PROGRAMS.iter().find(|p| name.eq_ignore_ascii_case(p.name))
}

/// How many plain words may follow the command `word` of `program`.
fn command_of(program: &Program, word: &str) -> Option<usize> {
    let word = word.trim_end_matches(['.', ',']);
    program
        .commands
        .iter()
        .find(|(name, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, words)| *words)
}

/// The words of a dictation, and what the signs among them stand for.
struct Line<'a> {
    words: Vec<Word<'a>>,
    /// What each word is a sign for, "at" included.
    signs: Vec<Option<char>>,
    place: Place,
    /// All of it is one command, where "my dash app" can only be a name.
    whole: bool,
    /// It names a program that deletes, so nothing in it is guessed: "source" stays "source".
    deletes: bool,
}

fn sign_of(word: &Word<'_>) -> Option<char> {
    [
        ("at", '@'),
        ("dot", '.'),
        ("slash", '/'),
        ("dash", '-'),
        ("hyphen", '-'),
        ("underscore", '_'),
    ]
    .iter()
    .find(|(name, _)| word.is(name))
    .map(|(_, sign)| *sign)
}

/// The gap between two words the recognizer joined with a hyphen.
const HYPHEN: &str = "-";

/// "Dash-dash verbose" and "slash-compact": the recognizer joined words with the sign they name.
fn sign_words(word: Word<'_>) -> Vec<Word<'_>> {
    let parts: Vec<&str> = word.core.split('-').collect();
    let named = parts.len() > 1
        && ["dash", "dot", "slash"]
            .iter()
            .any(|sign| parts[0].eq_ignore_ascii_case(sign))
        && parts.iter().all(|part| !part.is_empty());
    if !named {
        return vec![word];
    }
    let last = parts.len() - 1;
    parts
        .into_iter()
        .enumerate()
        .map(|(k, core)| Word {
            // Written as it was heard when the sign turns out to be a word: "dash-cam".
            gap: if k == 0 { word.gap } else { HYPHEN },
            lead: if k == 0 { word.lead } else { "" },
            core,
            trail: if k == last { word.trail } else { "" },
        })
        .collect()
}

/// A name with the signs in it: "src/main.rs".
struct Chain {
    text: String,
    /// The index after its last word.
    end: usize,
}

impl<'a> Line<'a> {
    fn new(text: &'a str, place: Place) -> Self {
        let words: Vec<Word<'a>> = split(text).into_iter().flat_map(sign_words).collect();
        Self {
            signs: words.iter().map(sign_of).collect(),
            deletes: words.iter().any(|w| w.is_any(&["rm", "rmdir"])),
            words,
            place,
            whole: false,
        }
    }

    /// `text` with only the words of a command in it.
    fn of_a_command(text: &'a str, place: Place) -> Self {
        let mut line = Self::new(text, place);
        line.words.retain(|w| !w.is_any(&["um", "uh", "er"]));
        line.signs = line.words.iter().map(sign_of).collect();
        line.whole = true;
        line
    }

    /// A chain as it is written where the line goes.
    fn written(&self, chain: &str) -> String {
        written(chain, !self.deletes)
    }

    fn in_code(&self) -> bool {
        self.place != Place::Prose
    }

    fn is(&self, i: usize, word: &str) -> bool {
        self.words.get(i).is_some_and(|w| w.is(word))
    }

    fn is_any(&self, i: usize, words: &[&str]) -> bool {
        self.words.get(i).is_some_and(|w| w.is_any(words))
    }

    /// No pause stands between word `i` and the next one.
    fn joined(&self, i: usize) -> bool {
        self.words[i].trail.is_empty()
            && self
                .words
                .get(i + 1)
                .is_some_and(|next| next.lead.is_empty() && !next.starts_line())
    }

    /// The word before word `i` in its clause.
    fn before(&self, i: usize) -> Option<&Word<'a>> {
        let word = &self.words[i.checked_sub(1)?];
        (!word.ends_clause() && !self.words[i].starts_line()).then_some(word)
    }

    /// The word at `end`, when no pause comes before it.
    fn after(&self, end: usize) -> Option<&Word<'a>> {
        self.words
            .get(end)
            .filter(|word| !self.words[end - 1].ends_clause() && !word.starts_line())
    }

    /// One of `words` stands in the same sentence, at most ten words away.
    fn near(&self, i: usize, words: &[&str]) -> bool {
        const REACH: usize = 10;
        let back = self.words[i.saturating_sub(REACH)..i]
            .iter()
            .rev()
            .take_while(|w| !w.ends_sentence());
        let on = self.words[i..]
            .iter()
            .take(REACH + 1)
            .scan(false, |ended, w| {
                let more = !*ended;
                *ended = w.ends_sentence();
                more.then_some(w)
            });
        back.chain(on).any(|w| w.is_any(words))
    }

    fn sign(&self, i: usize) -> Option<char> {
        self.signs
            .get(i)
            .copied()
            .flatten()
            .filter(|sign| *sign != '@')
    }

    /// One of `signs` is said at word `i` or soon after, or there is no name with it to read.
    fn sign_near(&self, i: usize, signs: &str) -> bool {
        const REACH: usize = 8;
        let end = self.signs.len().min(i + REACH);
        self.signs[i..end]
            .iter()
            .flatten()
            .any(|sign| signs.contains(*sign))
    }

    /// Digits said one by one, in groups or as one number: "three thousand", "seven five five",
    /// "fifty four thirty two".
    fn digits(&self, i: usize) -> Option<(String, usize)> {
        let mut out = String::new();
        let mut end = i;
        while let Some(word) = self.words.get(end) {
            if end > i && !self.joined(end - 1) {
                break;
            }
            if !word.core.is_empty() && word.core.bytes().all(|b| b.is_ascii_digit()) {
                out.push_str(word.core);
                end += 1;
                continue;
            }
            if end > i && (word.is("oh") || word.is("o")) {
                out.push('0');
                end += 1;
                continue;
            }
            let Some(number) = super::numbers::parse_phrase(&self.words, end)
                .filter(|p| !p.ordinal && (out.is_empty() || p.value < 100))
            else {
                break;
            };
            out.push_str(&number.value.to_string());
            end = number.end;
            if number.value >= 100 {
                break;
            }
        }
        (end > i).then_some((out, end))
    }

    /// Word `i` and the next are one name: "ts config".
    fn pair(&self, i: usize) -> Option<&'static str> {
        let word = self.words.get(i)?;
        let next = self.words.get(i + 1).filter(|_| self.joined(i))?;
        tables::JOINED
            .iter()
            .find(|(a, b, _)| word.is(a) && next.is(b))
            .map(|(.., name)| *name)
    }

    /// A name at word `i`, in one word or in two that are one ("ts config").
    fn name(&self, i: usize) -> Option<(String, usize)> {
        let word = self.words.get(i)?;
        if let Some(name) = self.pair(i) {
            return Some((name.to_owned(), i + 2));
        }
        if self.sign(i).is_some() || word.is("at") {
            return None;
        }
        if super::numbers::is_number(word) {
            return self.digits(i);
        }
        // "Slash v one".
        if word.is("v")
            && self.joined(i)
            && let Some((digits, end)) = self.digits(i + 1)
        {
            return Some((format!("v{digits}"), end));
        }
        if let Some(found) = self.numeronym(i) {
            return Some(found);
        }
        let fits = |c: char| c.is_alphanumeric() || "._-/~@:".contains(c);
        (!word.core.is_empty() && word.core.chars().all(fits))
            .then(|| (word.core.to_owned(), i + 1))
    }

    /// "E two e" and "i eighteen n".
    fn numeronym(&self, i: usize) -> Option<(String, usize)> {
        let letter = |at: usize| self.words.get(at).filter(|w| is_letter(w));
        let first = letter(i).filter(|_| self.joined(i))?;
        let (digits, end) = self.digits(i + 1)?;
        let last = letter(end).filter(|_| self.joined(end - 1))?;
        let name = format!("{}{digits}{}", first.core, last.core);
        Some((name.to_ascii_lowercase(), end + 1))
    }

    /// The file ending at word `i`, also said in letters ("T S").
    fn ending(&self, i: usize) -> Option<(String, usize)> {
        let word = self.words.get(i)?;
        let lower = word.core.to_ascii_lowercase();
        if let Some((_, ending)) = tables::MISHEARD_ENDINGS.iter().find(|(w, _)| *w == lower) {
            return Some(((*ending).to_owned(), i + 1));
        }
        let letter = |at: usize| {
            self.words
                .get(at)
                .filter(|w| w.core.len() == 1)
                .map(|w| w.core.to_ascii_lowercase())
        };
        let mut spelled = letter(i).unwrap_or_default();
        let mut found = None;
        let mut end = i + 1;
        while !spelled.is_empty() && spelled.len() < 5 && self.joined(end - 1) {
            let Some(next) = letter(end) else { break };
            spelled.push_str(&next);
            end += 1;
            if ENDINGS.contains(&spelled.as_str()) || spelled == "env" {
                found = Some((spelled.clone(), end));
            }
        }
        found.or_else(|| {
            let known =
                ENDINGS.contains(&lower.as_str()) || tables::WORD_ENDINGS.contains(&lower.as_str());
            known.then_some((lower, i + 1))
        })
    }

    /// The names from word `start` that signs join, the longest first. `signs` are those that
    /// may.
    fn chains(&self, start: usize, signs: &str) -> Vec<Chain> {
        let mut found: Vec<Chain> = Vec::new();
        let mut text = String::new();
        let mut after_sign = true;
        let mut k = start;
        while k < self.words.len() && (k == start || self.joined(k - 1)) {
            if let Some(sign) = self.chain_sign(k).filter(|sign| signs.contains(*sign)) {
                // "Dash dash" and "dash b" are options.
                if sign == '-'
                    && (text.is_empty()
                        || self.sign(k + 1) == Some('-')
                        || self
                            .words
                            .get(k + 1)
                            .is_some_and(|w| w.core.len() == 1 || w.is_any(tables::OPTION_GROUPS)))
                {
                    break;
                }
                let opened = program(&text).is_some() && self.dotfile(k + 1).is_some();
                if self.whole
                    && sign == '.'
                    && !after_sign
                    && (opened || self.is_next_dotfile(&text, k + 1))
                {
                    break;
                }
                text.push(sign);
                after_sign = true;
                k += 1;
                let folder = self.whole && sign == '/' && k == self.words.len() && k > start + 1;
                if text.ends_with("..") || folder {
                    found.push(Chain {
                        text: text.clone(),
                        end: k,
                    });
                }
                continue;
            }
            if !after_sign {
                break;
            }
            // "Star dot log" and "build slash star".
            let glob = self.whole
                && self.is(k, "star")
                && if text.is_empty() {
                    self.sign(k + 1) == Some('.')
                } else {
                    text.ends_with(['.', '/'])
                };
            if glob {
                text.push('*');
                after_sign = false;
                k += 1;
                found.push(Chain {
                    text: text.clone(),
                    end: k,
                });
                continue;
            }
            let deep = text.matches('/').count() > 1;
            let named = self.whole && k == start && self.sign(k + 1).is_some();
            // "Example dot com slash a slash b".
            let between = text.contains(char::is_alphanumeric) && self.sign(k + 1) == Some('/');
            let column = self.ends_a_column(&text, k);
            let inside = deep || named || between || column;
            if self.is_any(k, tables::JOINING) && !inside && self.numeronym(k).is_none() {
                break;
            }
            // "Dot bash rc" is one name, and "dot bash" an ending.
            let ending = (text.ends_with('.') && self.dotfile(k).is_none())
                .then(|| self.ending(k))
                .flatten();
            let last = || column.then(|| (self.words[k].core.to_owned(), k + 1));
            let Some((name, end)) = ending.or_else(|| self.name(k)).or_else(last) else {
                break;
            };
            text.push_str(&name);
            after_sign = false;
            k = end;
            found.push(Chain {
                text: text.clone(),
                end: k,
            });
        }
        found.reverse();
        found
    }

    /// "Created underscore at" and "order underscore by" name a column. "The numbers underscore
    /// the need" has the verb.
    fn ends_a_column(&self, before: &str, i: usize) -> bool {
        let stem = before.strip_suffix('_').unwrap_or_default();
        stem.ends_with("ed") && self.is_any(i, &["at", "by", "to"])
            || ["group", "order", "sort"].contains(&stem) && self.is(i, "by")
    }

    /// "Bash rc", "git ignore": a file whose name starts with a dot, said in two words.
    fn dotfile(&self, i: usize) -> Option<&'static str> {
        self.pair(i).filter(|name| tables::DOTFILES.contains(name))
    }

    /// "Dot env" after a name that is whole starts the next one: "copy dot env dot example dot
    /// env" has two.
    fn is_next_dotfile(&self, before: &str, name: usize) -> bool {
        self.is(name, "venv") || before.contains('.') && (self.is_any(name, tables::DOTFILES))
    }

    fn chain_sign(&self, i: usize) -> Option<char> {
        self.sign(i).or_else(|| {
            let word = self.words.get(i)?;
            if word.is("colon") {
                Some(':')
            } else {
                word.is("tilde").then_some('~')
            }
        })
    }

    /// Plain words from `i` that go on a name, joined with a dash: the "mode" of "dark mode".
    fn more_words(&self, i: usize, name: &mut String) -> usize {
        const MOST: usize = 4;
        let mut end = i;
        while end < i + MOST
            && self.joined(end - 1)
            && self.words[end]
                .core
                .bytes()
                .all(|b| b.is_ascii_alphanumeric())
            && !self.is_any(end, tables::JOINING)
            && !self.is_any(end, tables::TELLING)
            && !self.is_any(end, tables::BRANCH_WORDS)
            && self.chain_sign(end).is_none()
        {
            name.push('-');
            name.push_str(&self.words[end].core.to_ascii_lowercase());
            end += 1;
        }
        end
    }
}

/// A chain as it is written: names in lower case unless they have a case of their own, "source"
/// as "src" if `short`, and known files by their own name.
fn written(chain: &str, short: bool) -> String {
    let ending = chain
        .rsplit_once('.')
        .map(|(_, ending)| ending.to_ascii_lowercase());
    let has_ending = ending
        .as_deref()
        .is_some_and(|e| ENDINGS.contains(&e) || tables::WORD_ENDINGS.contains(&e));
    let capitals = ending
        .as_deref()
        .is_some_and(|e| tables::CAPITAL_ENDINGS.contains(&e));
    let parts: Vec<&str> = chain.split('/').collect();
    let mut out = String::with_capacity(chain.len());
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        if i > 0 {
            out.push('/');
        }
        if short && !last && part.eq_ignore_ascii_case("source") {
            out.push_str("src");
            continue;
        }
        if last
            && let Some(name) = tables::WRITTEN
                .iter()
                .find(|name| part.eq_ignore_ascii_case(name))
        {
            out.push_str(name);
            continue;
        }
        let (stem, ending) = match part.rsplit_once('.') {
            Some((stem, ending)) if last && has_ending => (stem, Some(ending)),
            _ => (*part, None),
        };
        let folder = stem.to_ascii_lowercase();
        let kept = last && capitals || !last && tables::CAPITAL_FOLDERS.contains(&folder.as_str());
        out.push_str(&if kept {
            Cow::Borrowed(stem)
        } else if tables::FOLDERS.contains(&folder.as_str()) {
            Cow::Owned(folder)
        } else {
            lowered(stem)
        });
        if let Some(ending) = ending {
            out.push('.');
            out.push_str(&ending.to_ascii_lowercase());
        }
    }
    out
}

/// A word in lower case, unless it is written like a name in code ("userId", "HEAD").
fn lowered(word: &str) -> Cow<'_, str> {
    let own = word
        .split(|c: char| !c.is_alphanumeric())
        .any(|part| part.chars().skip(1).any(char::is_uppercase));
    if own || !word.chars().any(char::is_uppercase) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(word.to_lowercase())
    }
}
