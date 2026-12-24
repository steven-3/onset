//! A dictation that is one command, written as it is typed: "Git checkout dash b feature slash
//! dark mode." is "git checkout -b feature/dark-mode", with no capital and no full stop. Every
//! word must have its place in the command, so "git status shows nothing" stays a sentence.

use super::tables::*;
use super::{Chain, Line, command_of, lowered, program};
use inflect_core::CodePlace as Place;

/// The most words a command has.
const LONGEST: usize = 40;

pub(super) fn read(text: &str, place: Place) -> Option<String> {
    let text = text.trim();
    if text.contains('\n') {
        return None;
    }
    let line = Line::of_a_command(text, place);
    let words = &line.words;
    let last = words.last()?;
    if words.len() > LONGEST
        || !last.trail.chars().all(|c| "./\"'".contains(c))
        || words[..words.len() - 1]
            .iter()
            .any(|w| !w.trail.chars().all(|c| ",/\"'".contains(c)))
    {
        return None;
    }
    if place == Place::Terminal && words.len() == 1 && last.is_any(ALONE) {
        return Some(last.core.to_ascii_lowercase());
    }
    line.assistant_command().or_else(|| {
        let mut command = Command {
            line: &line,
            out: Vec::new(),
            plain: 0,
            sure: false,
            path: false,
            may_be_a_word: false,
        };
        command.program(0)?;
        let asked = line.is_any(0, ONLY_WITH_AN_OPTION);
        (command.sure || command.path && !asked).then(|| command.out.join(" "))
    })
}

impl Line<'_> {
    /// "Slash compact", with what a few of them take after it.
    fn assistant_command(&self) -> Option<String> {
        if !self.is(0, "slash") || !self.joined(0) {
            return None;
        }
        let command = self.words.get(1)?.core.to_ascii_lowercase();
        if self.words.len() == 2 {
            // "Slash prices" has a plural, which is what one slashes.
            let one = !command.ends_with('s') && command.bytes().all(|b| b.is_ascii_lowercase());
            return (SLASH_COMMANDS.contains(&command.as_str()) || one && !self.is_any(1, JOINING))
                .then(|| format!("/{command}"));
        }
        if !COMMANDS_WITH_TEXT.contains(&command.as_str()) {
            return None;
        }
        let mut out = format!("/{command}");
        for (k, word) in self.words.iter().enumerate().skip(2) {
            out.push(' ');
            out.push_str(word.lead);
            out.push_str(word.core);
            if k + 1 < self.words.len() {
                out.push_str(word.trail);
            }
        }
        Some(out)
    }
}

struct Command<'l, 'a> {
    line: &'l Line<'a>,
    out: Vec<String>,
    /// How many plain words may still come.
    plain: usize,
    /// Something was said that only a command has.
    sure: bool,
    /// A path or an address was said.
    path: bool,
    /// The program has the name of an English word.
    may_be_a_word: bool,
}

impl Command<'_, '_> {
    /// Reads a program and all that follows it. Nothing when a word has no place there.
    fn program(&mut self, i: usize) -> Option<()> {
        let line = self.line;
        let first = line.words.get(i)?;
        if first.is("sudo") {
            self.out.push("sudo".to_owned());
            return self.program(i + 1);
        }
        let next = line.words.get(i + 1);
        // "Node dot js" is the product.
        if line.is(i + 1, "dot") && line.is(i + 2, "js") {
            return None;
        }
        // The recognizer knows "get" better than "git", and "get pull requests" is a request.
        let git = first.is_any(&["get", "kit"])
            && line.place == Place::Terminal
            && next.is_some_and(|w| {
                w.is_any(&[
                    "checkout", "commit", "diff", "fetch", "merge", "pull", "push", "rebase",
                    "stash", "status",
                ])
            })
            && (i + 2 == line.words.len()
                || line.sign(i + 2).is_some()
                || line.is_any(i + 2, GIT_NAMES));
        let program = program(if git { "git" } else { first.core })?;
        self.plain = program.words;
        self.sure |= !program.word;
        self.may_be_a_word = program.word;
        let mut k = i + 1;
        if ["pip", "python"].contains(&program.name) && line.is_any(k, &["3", "three"]) {
            self.out.push(format!("{}3", program.name));
            k += 1;
        } else {
            self.out.push(program.name.to_owned());
        }
        if let Some((name, end)) = self.command_word(program, k) {
            self.plain = command_of(program, &name)?;
            self.sure = true;
            self.out.push(name);
            k = end;
        } else if !program.commands.is_empty()
            && line.sign(k) != Some('-')
            && (program.word || k < line.words.len())
        {
            return None;
        }
        self.arguments(program.name, k)
    }

    /// The command of the program at word `k`: "status", "cherry dash pick".
    fn command_word(&self, program: &Program, k: usize) -> Option<(String, usize)> {
        let line = self.line;
        let word = line.words.get(k)?;
        let joined = line
            .chains(k, "-")
            .into_iter()
            .find(|c| command_of(program, &c.text).is_some())
            .map(|c| (c.text.to_ascii_lowercase(), c.end));
        joined.or_else(|| {
            command_of(program, word.core).map(|_| (word.core.to_ascii_lowercase(), k + 1))
        })
    }

    fn arguments(&mut self, program: &str, mut k: usize) -> Option<()> {
        let line = self.line;
        let git = program == "git";
        let node = NODE_PROGRAMS.contains(&program);
        while let Some(word) = line.words.get(k) {
            // An option as the recognizer wrote it: "-m", "--force".
            let option = if word.lead.starts_with('-') {
                Some((format!("{}{}", word.lead, word.core), k + 1))
            } else if line.sign(k) == Some('-') {
                Some(line.option_name(k, true)?)
            } else {
                None
            };
            if let Some((option, end)) = option {
                k = end;
                self.sure = true;
                self.plain += 1;
                let capital = CAPITAL_OPTIONS
                    .iter()
                    .any(|(programs, letter)| programs.contains(&program) && option == *letter);
                let takes_text = git && ["-m", "-am", "--message"].contains(&option.as_str())
                    || program == "gh" && ["--title", "--body"].contains(&option.as_str());
                self.out.push(if capital {
                    option.to_uppercase()
                } else {
                    option
                });
                if program == "curl" && line.is_any(k, &["delete", "get", "patch", "post", "put"]) {
                    self.out.push(line.words[k].core.to_uppercase());
                    k += 1;
                }
                if takes_text {
                    k = self.text_argument(k)?;
                }
                continue;
            }
            if let Some((name, end)) = self.sign_alone(program, k)? {
                self.out.push(name);
                k = end;
                continue;
            }
            // "Chmod plus x".
            if word.is("plus")
                && let Some(letter) = line.words.get(k + 1).filter(|w| w.core.len() == 1)
            {
                self.out
                    .push(format!("+{}", letter.core.to_ascii_lowercase()));
                k += 2;
                continue;
            }
            if word.is("pipe") {
                self.out.push("|".to_owned());
                self.sure = true;
                return self.program(k + 1);
            }
            let both = word.is_any(&["and", "ampersand"]) && line.is(k + 1, word.core);
            if both || word.core == "&&" {
                self.out.push("&&".to_owned());
                self.sure = true;
                return self.program(k + if both { 2 } else { 1 });
            }
            if node
                && word.is("at")
                && let Some((package, end)) = line.package(k)
            {
                self.out.push(package);
                self.path = true;
                k = end;
                continue;
            }
            if let Some((mut host, end)) = line.found_address(k) {
                k = end;
                // "Deploy at example dot com colon slash var".
                if line.is(k, "colon")
                    && let Some(path) = line.chains(k + 1, "./_-~").into_iter().next()
                {
                    host = format!("{host}:{}", line.written(&path.text));
                    k = path.end;
                }
                self.out.push(host);
                self.path = true;
                continue;
            }
            if let Some(chain) = line.chains(k, "./_-:~").into_iter().next()
                && chain.end > k + 1
            {
                // "Code dot matrix printers", "Java slash Kotlin", "Source slash main dot rs".
                let one_name = chain
                    .text
                    .strip_prefix(['.', '/'])
                    .is_some_and(is_plain_word);
                let apart = one_name || program == "source" && chain.text.starts_with('/');
                if self.may_be_a_word && self.out.len() == 1 && apart {
                    return None;
                }
                k = self.name_with_signs(chain, git)?;
                continue;
            }
            if let Some((digits, end)) = line.digits(k) {
                self.out.push(digits);
                k = end;
                continue;
            }
            // "Up-D" is "up" with an option of one letter.
            if let Some((name, letter)) = word.core.split_once('-')
                && letter.len() == 1
            {
                self.plain_word(name)?;
                self.out.push(format!("-{}", letter.to_ascii_lowercase()));
                self.sure = true;
                k += 1;
                continue;
            }
            // "~/projects", "src/" and "'*.ts'" as the recognizer wrote them.
            let trail = word.trail.trim_end_matches(['.', ',']);
            if !word.lead.is_empty() || !trail.is_empty() {
                self.out.push(format!("{}{}{trail}", word.lead, word.core));
                self.path = true;
                k += 1;
                continue;
            }
            if word.is("equals")
                && let Some((value, end)) = line.found_address(k + 1).or_else(|| line.name(k + 1))
                && self.out.len() > 1
            {
                let name = self.out.pop()?;
                self.out.push(format!("{}={value}", name.to_uppercase()));
                self.sure = true;
                k = end;
                continue;
            }
            if word.is_any(JOINING) && !word.is("up")
                || word.is_any(TELLING)
                || word.is_any(TAKING_BACK)
            {
                return None;
            }
            let (name, end) = line.name(k)?;
            if git && name.eq_ignore_ascii_case("head") {
                self.out.push("HEAD".to_owned());
                k = end;
                continue;
            }
            // "Create at latest".
            if let Some((version, after)) = line.version(end) {
                self.out.push(format!("{}@{version}", lowered(&name)));
                self.sure = true;
                k = after;
                continue;
            }
            self.plain_word(&name)?;
            k = end;
        }
        Some(())
    }

    /// A sign that is an argument of its own at word `k`: the "dot" of "git add dot". `None` when
    /// the words cannot be a command: "rm star" may be a slip, and deletes everything.
    fn sign_alone(&mut self, program: &str, k: usize) -> Option<Option<(String, usize)>> {
        let line = self.line;
        let last = k + 1 == line.words.len();
        let sign = if last && line.is(k, "dot") {
            self.sure = true;
            "."
        } else if line.is(k, "star") && line.sign(k + 1) != Some('.') {
            // "Grep star wars".
            let more = line
                .words
                .get(k + 1)
                .is_some_and(|w| !w.is_any(&["and", "pipe"]));
            if more && line.sign(k + 1) != Some('-') && !["cp", "mv"].contains(&program)
                || line.sign(k + 1) == Some('/')
            {
                return None;
            }
            "*"
        } else if line.is(k, "tilde") && line.sign(k + 1) != Some('/') {
            "~"
        } else if last && line.sign(k) == Some('/') {
            // After a name it belongs to that: "chmod dash r build slash".
            if !["cd", "ls"].contains(&program) || self.out.len() > 1 {
                return None;
            }
            "/"
        } else {
            return Some(None);
        };
        (!line.deletes).then(|| Some((sign.to_owned(), k + 1)))
    }

    fn plain_word(&mut self, name: &str) -> Option<()> {
        self.plain = self.plain.checked_sub(1)?;
        let known = program(name).is_some();
        self.out.push(if known {
            name.to_ascii_lowercase()
        } else {
            lowered(name).into_owned()
        });
        Some(())
    }

    fn name_with_signs(&mut self, chain: Chain, git: bool) -> Option<usize> {
        let line = self.line;
        let mut text = line.written(&chain.text);
        let mut end = chain.end;
        // "Rm dash rf tilde slash star".
        if line.deletes && text.chars().all(|c| "./~*".contains(c)) {
            return None;
        }
        self.path = true;
        if git && text.starts_with("head~") {
            text.replace_range(..4, "HEAD");
        }
        if text
            .split_once('/')
            .is_some_and(|(first, _)| BRANCHES.contains(&first))
        {
            end = line.more_words(end, &mut text);
        }
        if let Some((version, after)) = line.version(end) {
            text = format!("{text}@{version}");
            end = after;
        }
        self.out.push(text);
        Some(end)
    }

    /// The rest of the command as one text in quotes: the message of a commit.
    fn text_argument(&mut self, k: usize) -> Option<usize> {
        let line = self.line;
        let words = &line.words;
        let ends_at = |at: usize| {
            let option = line.sign(at) == Some('-') && line.sign(at + 1) == Some('-');
            // "Fix the dash dash verbose flag" speaks of an option.
            option && !words[at - 1].is_any(JOINING)
                || line.is(at, "and")
                    && line.is(at + 1, "and")
                    && words.get(at + 2).is_some_and(|w| program(w.core).is_some())
        };
        let end = (k..words.len())
            .find(|at| ends_at(*at))
            .unwrap_or(words.len());
        let quoted = usize::from(line.is(k, "quote"));
        let unquoted = usize::from(end > k + quoted && line.is_any(end - 1, &["unquote", "quote"]));
        let mut text = String::new();
        for word in &words[k + quoted..end - unquoted] {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(word.lead);
            text.push_str(word.core);
            text.push_str(word.trail);
        }
        let text = text.trim_matches(['"', '.', ',', ' ', '\u{201c}', '\u{201d}']);
        if text.is_empty() {
            return None;
        }
        self.out.push(in_quotes(text));
        Some(end)
    }
}

/// A name that no file or folder with a dot in front is known by.
fn is_plain_word(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphabetic())
        && !DOTFILES.contains(&name)
        && !DOT_FOLDERS.contains(&name)
}

/// A text as one argument, with nothing in it that the terminal would read: "$40" stays "$40".
fn in_quotes(text: &str) -> String {
    let read_by_the_shell = ['"', '$', '`', '\\'];
    if !text.contains(read_by_the_shell) {
        return format!("\"{text}\"");
    }
    if !text.contains('\'') {
        return format!("'{text}'");
    }
    let mut quoted = String::from('"');
    for c in text.chars() {
        if read_by_the_shell.contains(&c) {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

impl Line<'_> {
    /// "Local host three thousand" and "deploy at example dot com".
    fn found_address(&self, k: usize) -> Option<(String, usize)> {
        if let Some(found) = self.local_host(k).or_else(|| self.web_address(k)) {
            return Some(found);
        }
        if let Some(found) = self.at_path(k) {
            return found.0.starts_with('@').then_some(found);
        }
        let (user, at) = self.name(k)?;
        let joined = self.is(at, "at") && self.joined(at - 1) && self.joined(at);
        let host = self
            .chains(at + 1, ".-")
            .into_iter()
            .next()
            .filter(|c| joined && c.text.contains('.'))?;
        Some((
            format!("{}@{}", user.to_lowercase(), host.text.to_lowercase()),
            host.end,
        ))
    }

    /// The "latest" of "at latest", when the "at" is word `end`.
    fn version(&self, end: usize) -> Option<(String, usize)> {
        if !self.is(end, "at") || !self.joined(end - 1) || !self.joined(end) {
            return None;
        }
        if self.is_any(end + 1, &["beta", "canary", "latest", "next"]) {
            return Some((self.words[end + 1].core.to_ascii_lowercase(), end + 2));
        }
        self.digits(end + 1)
    }
}
