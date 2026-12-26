//! Signs said inside sentences: files, folders, web and mail addresses, options, names said in
//! camel case. Each is written only when what it joins can be nothing else where the words go.

use super::super::words::{Out, push_capitalized};
use super::tables::*;
use super::{Chain, HYPHEN, Line, command_of, is_letter, program};
use inflect_core::CodePlace as Place;

/// What is written from a word on, and the index after the last word it takes.
type Found = Option<(String, usize)>;

pub(super) fn write(text: &str, place: Place) -> Option<String> {
    let line = Line::new(text, place);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    // The word after the last one that was written as it was heard.
    let mut untouched = 0;
    while i < line.words.len() {
        let word = &line.words[i];
        let found = if word.lead.is_empty() || word.lead.ends_with(['"', '(', '\'', '`']) {
            line.found_at(i)
        } else {
            None
        };
        if let Some((text, end)) = found {
            out.gap(word.gap);
            out.push(word.lead);
            out.push(&text);
            out.push(line.words[end - 1].trail);
            changed = true;
            i = end;
        } else {
            if word.gap == HYPHEN && untouched == i {
                out.push(HYPHEN);
                out.push(word.core);
                out.push(word.trail);
            } else {
                out.word(word);
            }
            i += 1;
            untouched = i;
        }
    }
    changed.then(|| out.finish())
}

impl Line<'_> {
    fn found_at(&self, i: usize) -> Found {
        self.web_address(i)
            .or_else(|| self.local_host(i))
            .or_else(|| self.mail_address(i))
            .or_else(|| self.numbers_with_dots(i))
            .or_else(|| {
                let and_or = self.is(i, "and") && self.is(i + 1, "slash") && self.is(i + 2, "or");
                (and_or && self.joined(i) && self.joined(i + 1)).then(|| {
                    let and = self.words[i].core;
                    (format!("{and}/or"), i + 3)
                })
            })
            .or_else(|| {
                self.in_code()
                    .then(|| {
                        self.at_path(i)
                            .or_else(|| self.option(i))
                            .or_else(|| self.cased(i))
                            .or_else(|| self.program_name(i))
                            .or_else(|| self.hook(i))
                            .or_else(|| self.called(i))
                            .or_else(|| self.port(i))
                    })
                    .flatten()
            })
            .or_else(|| self.chain(i))
    }

    /// "https colon slash slash example dot com".
    pub(super) fn web_address(&self, i: usize) -> Found {
        let scheme = self.words.get(i)?;
        let named = scheme.is_any(&["http", "https"])
            && self.joined(i)
            && self.is(i + 1, "colon")
            && self.is(i + 2, "slash")
            && self.is(i + 3, "slash")
            && (i + 1..i + 4).all(|k| self.joined(k));
        if !named {
            return None;
        }
        let (rest, end) = self.local_host(i + 4).or_else(|| {
            self.chains(i + 4, "./-_")
                .into_iter()
                .find(|c| domain(&c.text).is_some())
                .map(|c| (self.written(&c.text), c.end))
        })?;
        Some((
            format!("{}://{rest}", scheme.core.to_ascii_lowercase()),
            end,
        ))
    }

    /// "Local host three thousand slash health". Without a port it may be a person, so only
    /// code gets it, and not after "a" or "our".
    pub(super) fn local_host(&self, i: usize) -> Found {
        let mut end = if self.is(i, "localhost") {
            i + 1
        } else if self.is(i, "local") && self.joined(i) && self.is(i + 1, "host") {
            i + 2
        } else {
            return None;
        };
        let one_word = end == i + 1;
        let mut text = String::from("localhost");
        let mut port = end;
        if self.joined(end - 1) {
            if self.is(port, "colon") && self.joined(port) {
                port += 1;
            }
            if let Some((digits, after)) = self.digits(port).filter(|(d, _)| {
                d.parse().is_ok_and(|n: u32| (80..=65_535).contains(&n))
                    && (self.in_code() || d.len() > 3)
            }) {
                text = format!("localhost:{digits}");
                end = after;
            }
        }
        let has_port = text.len() > "localhost".len();
        if self.joined(end - 1)
            && self.is(end, "slash")
            && let Some(path) = self.chains(end, "./-_").into_iter().next()
        {
            text.push_str(&self.written(&path.text));
            end = path.end;
        } else if !has_port && !one_word {
            let person = self.before(i).is_none_or(|w| {
                w.is_any(&[
                    "a", "an", "the", "our", "my", "your", "their", "each", "every",
                ])
            });
            if person || !self.in_code() {
                return None;
            }
        } else if !has_port {
            return None;
        }
        Some((text, end))
    }

    /// "Robin dot hollow at example dot com". One plain word before "at" is a mailbox only in a
    /// sentence about mail: "look at example dot com".
    fn mail_address(&self, i: usize) -> Found {
        if !self.sign_near(i, "@") || self.is_any(i, JOINING) || self.is_any(i, NO_MAILBOX) {
            return None;
        }
        let mailbox = self
            .chains(i, "._-")
            .into_iter()
            .find(|c| self.is(c.end, "at") && self.joined(c.end - 1) && self.joined(c.end))?;
        let at = mailbox.end;
        let (host, end) = self
            .chains(at + 1, "._-")
            .into_iter()
            .find(|c| domain(&c.text).is_some())
            .map(|c| (c.text.to_lowercase(), c.end))?;
        let first = host.split('.').next().unwrap_or_default();
        let one_word = at == i + 1 && !mailbox.text.contains(['.', '_', '-']);
        if one_word && !MAIL_HOSTS.contains(&first) {
            let led = self.before(i).is_none_or(|w| {
                w.is_any(&[
                    "address", "and", "at", "bcc", "cc", "contact", "copy", "email", "for", "from",
                    "invite", "is", "it's", "mail", "or", "reach", "to", "write",
                ])
            });
            if !led || !self.near(i, MAIL_WORDS) {
                return None;
            }
        }
        // "John Smith at gmail dot com": where the mailbox starts is not said.
        if one_word
            && self
                .before(i)
                .is_some_and(|w| w.starts_upper() && !w.is_any(JOINING) && !w.is_any(MAIL_WORDS))
            && self.words[i].starts_upper()
        {
            return None;
        }
        Some((format!("{}@{host}", mailbox.text.to_lowercase()), end))
    }

    /// "One two seven dot zero dot zero dot one" and "version two dot one".
    fn numbers_with_dots(&self, i: usize) -> Found {
        if !self.sign_near(i, ".") {
            return None;
        }
        if i > 0 && self.joined(i - 1) && super::super::numbers::is_number(&self.words[i - 1]) {
            return None;
        }
        let (mut text, mut end) = self.digits(i)?;
        let mut dots = 0;
        while self.joined(end - 1)
            && self.is(end, "dot")
            && self.joined(end)
            && let Some((digits, after)) = self.digits(end + 1).or_else(|| {
                self.is_any(end + 1, &["o", "oh"])
                    .then(|| ("0".to_owned(), end + 2))
            })
        {
            text.push('.');
            text.push_str(&digits);
            end = after;
            dots += 1;
        }
        let ends = self.after(end).is_none_or(|w| w.is_any(JOINING));
        (dots > 1 || dots == 1 && ends).then_some((text, end))
    }

    /// "At slash components slash button" is "@/components/button" and "install at types slash
    /// node" is "@types/node". After a word that finds something, "at" is the word: "it lives at
    /// slash login".
    pub(super) fn at_path(&self, i: usize) -> Found {
        if !self.is(i, "at") || !self.joined(i) {
            return None;
        }
        let path = self.path_after(i)?;
        let before = self.before(i);
        let finds = before.is_some_and(|w| {
            w.is_any(&[
                "are",
                "available",
                "endpoint",
                "found",
                "hosted",
                "is",
                "it",
                "listening",
                "live",
                "lives",
                "located",
                "look",
                "looking",
                "mounted",
                "page",
                "registered",
                "route",
                "running",
                "served",
                "sits",
                "starts",
                "that",
                "them",
                "was",
            ])
        });
        let alias = self.near(i, &["alias", "import", "imports"]);
        if path.text.starts_with('/') {
            return Some(if finds && !alias {
                (format!("at {}", self.written(&path.text)), path.end)
            } else {
                (format!("@{}", self.written(&path.text)), path.end)
            });
        }
        let package = before.is_some_and(|w| {
            w.is_any(&[
                "add",
                "and",
                "from",
                "import",
                "install",
                "package",
                "remove",
                "uninstall",
                "update",
                "upgrade",
                "use",
                "using",
            ])
        });
        package.then(|| self.package(i)).flatten()
    }

    fn path_after(&self, i: usize) -> Option<Chain> {
        self.chains(i + 1, "./-_")
            .into_iter()
            .find(|c| c.text.contains('/') && !c.text.ends_with('/'))
    }

    /// The package whose name starts with the "at" at word `i`: "at types slash node".
    pub(super) fn package(&self, i: usize) -> Found {
        let path = self
            .path_after(i)
            .filter(|path| self.joined(i) && path.text.matches('/').count() == 1)?;
        let mut name = format!("@{}", path.text.to_lowercase());
        let end = self.more_words(path.end, &mut name);
        Some((name, end))
    }

    /// "Dash dash verbose" and "dash v", beside a program or after a word such as "with".
    pub(super) fn option(&self, i: usize) -> Found {
        if self.sign(i) != Some('-') || !self.joined(i) {
            return None;
        }
        let after_a_program = self.program_before(i);
        let led = after_a_program
            || self.before(i).is_some_and(|w| w.is_any(BEFORE_AN_OPTION))
            || self.near(i, &["flag", "flags", "option", "options"]);
        if !led {
            return None;
        }
        self.option_name(i, after_a_program)
    }

    /// The option at word `i`, whatever stands before it.
    pub(super) fn option_name(&self, i: usize, after_a_program: bool) -> Found {
        let two = self.sign(i + 1) == Some('-') && self.joined(i + 1);
        if !two {
            if after_a_program
                && self.is_any(i + 1, &["capital", "uppercase"])
                && let Some(letter) = self.words.get(i + 2).filter(|w| is_letter(w))
            {
                return Some((format!("-{}", letter.core.to_ascii_uppercase()), i + 3));
            }
            if after_a_program && let Some(found) = self.option_letters(i + 1) {
                return Some(found);
            }
            let letter = self.words.get(i + 1)?;
            let end = i + 2;
            if after_a_program
                && let Some(number) =
                    super::super::numbers::parse_phrase(&self.words, i + 1).filter(|p| !p.ordinal)
            {
                return Some((format!("-{}", number.value), number.end));
            }
            let short = is_letter(letter)
                // "A dash a day" has no program before it.
                && (after_a_program || !letter.is_any(&["a", "i"]))
                || letter.is_any(OPTION_GROUPS) && after_a_program && !letter.is("it")
                || letter.is("it") && self.near(i, &["docker", "kubectl"]);
            let option = format!("-{}", letter.core.to_ascii_lowercase());
            // "Make dash j eight", but "dash p eighty colon eighty".
            let value = self.digits(end).filter(|(_, after)| {
                after_a_program
                    && !self.whole
                    && self.joined(i + 1)
                    && self.chain_sign(*after).is_none()
            });
            return short.then(|| match value {
                Some((value, after)) => (format!("{option} {value}"), after),
                None => (option, end),
            });
        }
        // "Cargo run dash dash dash dash help" and "git checkout dash dash dot": the first two
        // stand alone.
        if self.joined(i + 1) && self.sign(i + 2).is_some() {
            return after_a_program.then(|| ("--".to_owned(), i + 2));
        }
        // "Git checkout dash dash source slash app dot ts" ends the options before a file.
        if after_a_program && self.names_files_after_git(i) {
            return Some(("--".to_owned(), i + 2));
        }
        let first = self.words.get(i + 2)?;
        let known = first.is_any(&[
            "all", "no", "in", "with", "from", "after", "before", "since",
        ]);
        if first.is_any(JOINING) && !(known && self.joined(i + 2)) && !first.is("all") {
            return None;
        }
        let name = |at: usize| {
            self.words.get(at).filter(|w| {
                !w.core.is_empty()
                    && w.core
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        };
        let mut text = format!("--{}", name(i + 2)?.core.to_ascii_lowercase());
        let mut end = i + 3;
        while self.joined(end - 1) {
            if self.sign(end) == Some('-')
                && self.joined(end)
                && self.sign(end + 1).is_none()
                && !(self.words[end + 1].core.len() == 1)
                && !super::super::numbers::is_number(&self.words[end + 1])
                && let Some(more) = name(end + 1)
            {
                text.push('-');
                text.push_str(&more.core.to_ascii_lowercase());
                end += 2;
            } else if end == i + 3
                && let Some(long) = LONG_OPTIONS.iter().find(|long| {
                    long.iter().enumerate().all(|(k, part)| {
                        self.is(i + 2 + k, part) && (k + 1 == long.len() || self.joined(i + 2 + k))
                    })
                })
            {
                text = format!("--{}", long.join("-"));
                end = i + 2 + long.len();
            } else if end == i + 3
                && after_a_program
                && first.is("no")
                && !self.is_any(end, JOINING)
                && let Some(more) = name(end)
            {
                text.push('-');
                text.push_str(&more.core.to_ascii_lowercase());
                end += 1;
            } else {
                break;
            }
        }
        if self.joined(end - 1)
            && self.is_any(end, &["equals", "equal"])
            && self.joined(end)
            && let Some((value, after)) = self.name(end + 1)
        {
            text.push('=');
            text.push_str(&value);
            end = after;
        } else if self.joined(end - 1)
            && let Some((value, after)) = self.digits(end)
        {
            text.push(' ');
            text.push_str(&value);
            end = after;
        }
        Some((text, end))
    }

    /// The two dashes at word `i` stand between a git command and a path: no option of git is
    /// followed by a slash or a dot right after its name.
    fn names_files_after_git(&self, i: usize) -> bool {
        const TAKE_FILES: &[&str] = &[
            "add", "blame", "checkout", "diff", "log", "reset", "restore", "rm", "show",
        ];
        let start = (0..i)
            .rev()
            .take_while(|&k| !self.words[k].ends_sentence())
            .find(|&k| self.is(k, "git"));
        let takes_files = start.is_some_and(|git| (git + 1..i).any(|k| self.is_any(k, TAKE_FILES)));
        takes_files
            && self.joined(i + 1)
            && self.joined(i + 2)
            && matches!(self.sign(i + 3), Some('/' | '.'))
            && self
                .chains(i + 2, "./-_")
                .first()
                .is_some_and(|path| path.end > i + 4)
    }

    /// Options of one letter said one by one, or as a word no language has: "r f", "fd".
    fn option_letters(&self, i: usize) -> Found {
        let mut letters = String::new();
        let mut end = i;
        while self.words.get(end).is_some_and(is_letter) && (end == i || self.joined(end - 1)) {
            letters.push_str(&self.words[end].core.to_ascii_lowercase());
            end += 1;
        }
        if letters.len() > 1 && OPTION_GROUPS.contains(&letters.as_str()) {
            return Some((format!("-{letters}"), end));
        }
        let word = self.words.get(i).filter(|_| self.whole)?;
        let group = (2..5).contains(&word.core.len())
            && word.core.bytes().all(|b| b.is_ascii_alphabetic())
            && !word
                .core
                .to_ascii_lowercase()
                .contains(['a', 'e', 'i', 'o', 'u', 'y']);
        group.then(|| (format!("-{}", word.core.to_ascii_lowercase()), i + 1))
    }

    /// A program stands shortly before word `i` in its sentence.
    fn program_before(&self, i: usize) -> bool {
        const REACH: usize = 10;
        (i.saturating_sub(REACH)..i)
            .rev()
            .take_while(|k| !self.words[*k].ends_sentence())
            .any(|k| {
                program(self.words[k].core).is_some_and(|p| {
                    !p.word
                        || self
                            .words
                            .get(k + 1)
                            .is_some_and(|next| command_of(p, next.core).is_some())
                        || k + 1 == i
                })
            })
    }

    /// "NPM run dev" inside a sentence is "npm run dev", with "test colon watch" as one script.
    fn program_name(&self, i: usize) -> Found {
        let word = &self.words[i];
        let program = program(word.core).filter(|p| !p.commands.is_empty())?;
        let next = self.words.get(i + 1).filter(|_| self.joined(i))?;
        command_of(program, next.core)?;
        let shouted = word.core.len() > 1 && word.core.bytes().all(|b| b.is_ascii_uppercase());
        let script = next.is("run")
            && self.joined(i + 1)
            && self.is(i + 3, "colon")
            && self.joined(i + 2)
            && self.joined(i + 3);
        if script {
            let name = self.words.get(i + 4)?;
            return Some((
                format!(
                    "{} run {}:{}",
                    program.name,
                    self.words[i + 2].core.to_ascii_lowercase(),
                    name.core.to_ascii_lowercase()
                ),
                i + 5,
            ));
        }
        shouted.then(|| {
            (
                format!("{} {}", program.name, next.core.to_ascii_lowercase()),
                i + 2,
            )
        })
    }

    /// "Camel case user id" is "userId". "We use camel case for variables" speaks of the case.
    fn cased(&self, i: usize) -> Found {
        let written_as = self.words[i]
            .core
            .chars()
            .filter(char::is_ascii_alphabetic)
            .collect::<String>()
            .to_ascii_lowercase();
        let (style, start) = ["camel", "snake", "kebab", "pascal"]
            .iter()
            .find_map(|style| {
                if written_as == *style && self.joined(i) && self.is(i + 1, "case") {
                    Some((*style, i + 2))
                } else {
                    (written_as.strip_suffix("case") == Some(style)).then_some((*style, i + 1))
                }
            })?;
        if !self.joined(start - 1) || self.before(i).is_some_and(|w| w.is_any(&["in", "the"])) {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut end = start;
        while parts.len() < 5 && (end == start || self.joined(end - 1)) {
            let Some(word) = self.words.get(end) else {
                break;
            };
            // "Created at" and "get user by id".
            let goes_on = parts.last().is_some_and(|last: &String| {
                word.is("at") && last.ends_with("ed")
                    || word.is_any(&["by", "to"])
                        && self.joined(end)
                        && !self.is_any(end + 1, JOINING)
            });
            if word.is_any(JOINING) && !goes_on
                || self.chain_sign(end).is_some()
                || !word.core.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                break;
            }
            if word.is_any(NAMING) && !(style == "kebab" && word.is("file")) {
                return None;
            }
            parts.push(word.core.to_ascii_lowercase());
            end += 1;
        }
        // One word looks the same in every case but Pascal.
        if parts.is_empty() || parts.len() == 1 && (style != "pascal" || start == i + 1) {
            return None;
        }
        let mut text = match style {
            "snake" => parts.join("_"),
            "kebab" => parts.join("-"),
            _ => humped(&parts, style == "pascal"),
        };
        if self.joined(end - 1)
            && self.is(end, "dot")
            && self.joined(end)
            && let Some((ending, after)) = self.ending(end + 1)
        {
            text.push('.');
            text.push_str(&ending);
            end = after;
        }
        Some((text, end))
    }

    /// "The use effect hook" is "the useEffect hook".
    fn hook(&self, i: usize) -> Found {
        // "Can you use two hooks" has the verb.
        let named = self.before(i).is_some_and(|w| {
            w.is_any(&[
                "a", "and", "custom", "from", "in", "my", "of", "our", "react", "the", "this",
                "with", "your",
            ])
        });
        if !named || !self.is(i, "use") || !self.joined(i) {
            return None;
        }
        let mut parts = vec!["use".to_owned()];
        for at in i + 1..(i + 4).min(self.words.len()) {
            if parts.len() > 1 && self.is(at, "hook") {
                return Some((humped(&parts, false), at));
            }
            if !self.joined(at) || self.is_any(at, JOINING) || self.sign(at).is_some() {
                return None;
            }
            parts.push(self.words[at].core.to_ascii_lowercase());
        }
        None
    }

    /// "The function is called get user by id" and "a component called Date Range Picker". The
    /// name of a function starts with what it does, and a component's has capitals, so "the
    /// function is called every minute" stays.
    fn called(&self, i: usize) -> Found {
        let named = self
            .before(i)
            .is_some_and(|w| w.is_any(&["called", "named"]) || w.is("it") && self.is_call(i));
        if !named {
            return None;
        }
        let back = &self.words[i.saturating_sub(12)..i];
        let thing = back
            .iter()
            .rev()
            .take_while(|w| !w.ends_sentence())
            .find_map(|w| {
                if w.is_any(&["function", "helper", "hook", "method"]) {
                    Some(false)
                } else {
                    w.is_any(&["class", "component", "interface"])
                        .then_some(true)
                }
            })?;
        let mut parts = Vec::new();
        let mut end = i;
        while let Some(word) = self.words.get(end) {
            let inside = end == i || self.joined(end - 1);
            let fits = if thing {
                word.starts_upper()
            } else if end == i {
                word.is_any(FUNCTION_STARTS)
            } else {
                !word.is_any(JOINING)
                    || word.is_any(&["by", "from", "to"])
                        && self.joined(end)
                        && !self.is_any(end + 1, JOINING)
            };
            if !inside || !fits || parts.len() == 5 || self.sign(end).is_some() {
                break;
            }
            if !word.core.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            parts.push(word.core.to_ascii_lowercase());
            end += 1;
        }
        (parts.len() > 1).then(|| (humped(&parts, thing), end))
    }

    /// Word `i` follows "call it".
    fn is_call(&self, i: usize) -> bool {
        i > 1 && self.words[i - 2].is_any(&["call", "name"])
    }

    /// "Something runs on port three thousand, start ours on three thousand and one."
    fn port(&self, i: usize) -> Found {
        if !self
            .before(i)
            .is_some_and(|w| w.is_any(&["and", "at", "from", "on", "or", "ports", "to"]))
            || self.words[i].core.starts_with(|c: char| c.is_ascii_digit())
            || !self.near(i, &["port", "ports"])
        {
            return None;
        }
        self.digits(i).filter(|(digits, end)| {
            digits.len() > 3
                && digits.parse().is_ok_and(|n: u32| n <= 65_535)
                && self.after(*end).is_none_or(|w| w.is_any(JOINING))
        })
    }

    /// The longest name with signs at word `i` that can be nothing else.
    fn chain(&self, i: usize) -> Found {
        if !self.sign_near(i, "./_") {
            return None;
        }
        // "Open to do dot md", but "I have to do dot ts first".
        if self.is(i, "to")
            && self.before(i).is_none_or(|w| {
                w.is_any(&[
                    "a", "and", "at", "check", "edit", "from", "in", "inside", "into", "my", "of",
                    "open", "our", "read", "see", "the", "their", "this", "to", "update", "your",
                ])
            })
            && self.is(i + 1, "do")
            && (i..i + 3).all(|k| self.joined(k))
            && self.sign(i + 2) == Some('.')
            && let Some((ending, end)) = self.ending(i + 3)
            && ENDINGS.contains(&ending.as_str())
            && !self.goes_on_about_endings(end)
        {
            return Some((format!("todo.{ending}"), end));
        }
        let leads = matches!(self.sign(i), Some('.' | '/' | '_'));
        // The word before a sign may only say what comes: "open dot env".
        let part_of_it = !self.is_any(i, JOINING)
            && (!self.is_any(i, LEADING)
                || self.is(i + 1, "underscore")
                || self.pair(i).is_some()
                || self.names_a_file(i))
            && self.sign(i).is_none();
        if !leads && !part_of_it {
            return None;
        }
        self.chains(i, "./_-")
            .into_iter()
            .filter(|c| c.text.contains(['.', '/', '_']) && c.end > i + 1)
            .find_map(|c| self.judged(i, c))
    }

    /// "Dot pdf files", "dot png and dot jpg": the ending before `end` is one kind of file.
    fn goes_on_about_endings(&self, end: usize) -> bool {
        self.after(end).is_some_and(|w| {
            w.is_any(&[
                "and",
                "ending",
                "extension",
                "file",
                "files",
                "format",
                "or",
            ])
        })
    }

    /// Word `i` is the last one of a file's name, though it may also say what comes: "in order
    /// list dot tsx" and "the page dot tsx", but "the page takes dot pdf files".
    fn names_a_file(&self, i: usize) -> bool {
        let of_a_file = self.sign(i + 1) == Some('.')
            && self.joined(i)
            && self.joined(i + 1)
            && self.ending(i + 2).is_some_and(|(ending, end)| {
                ENDINGS.contains(&ending.as_str()) && !self.goes_on_about_endings(end)
            });
        let noun = self.is_any(
            i,
            &[
                "endpoint", "file", "folder", "list", "page", "path", "route",
            ],
        );
        // "People upload dot png": only after "the" and the like is it surely no verb.
        let or_verb = self.is_any(
            i,
            &[
                "call", "download", "export", "find", "import", "post", "print", "type", "upload",
                "url",
            ],
        );
        of_a_file
            && (noun || or_verb)
            && self.before(i).is_some_and(|w| {
                w.is_any(&[
                    "at", "from", "his", "in", "inside", "into", "my", "of", "our", "the", "their",
                    "this", "your",
                ]) || noun && !w.is_any(JOINING) && !w.is_any(LEADING)
            })
    }

    /// "They end in dot part": whatever the ending is, it is one.
    fn spoken_ending(&self, i: usize, lower: &str, end: usize) -> Found {
        let ending = lower.strip_prefix('.')?;
        let about_endings = self.in_code()
            && ending.len() > 1
            && ending.bytes().all(|b| b.is_ascii_alphanumeric())
            && self.near(
                i,
                &[
                    "end",
                    "ending",
                    "endings",
                    "ends",
                    "extension",
                    "extensions",
                ],
            )
            && self.before(i).is_some_and(|w| {
                w.is_any(&["and", "ending", "extension", "in", "is", "on", "or", "with"])
            });
        about_endings.then(|| (lower.to_owned(), end))
    }

    fn judged(&self, i: usize, chain: Chain) -> Found {
        let Chain { text, end } = chain;
        let lower = text.to_ascii_lowercase();
        let before = self.before(i);
        let after = self.after(end);
        let ends = after.is_none_or(|w| w.is_any(JOINING));
        let slashes = lower.matches('/').count();
        let last = lower.rsplit('/').next().unwrap_or_default();
        let determined = before.is_some_and(|w| {
            w.is_any(&[
                "a", "an", "each", "every", "the", "this", "that", "his", "her",
            ])
        });

        if let Some(strength) = domain(&lower) {
            let labels = lower.split('/').next().unwrap_or_default();
            let thing = slashes == 0 && after.is_some_and(|w| w.is_any(DOT_COM_THINGS));
            let led = before.is_some_and(|w| {
                w.is_any(&[
                    "at", "called", "from", "is", "on", "open", "to", "via", "visit",
                ])
            });
            let known = strength == Strength::Sure || slashes > 0 || led && ends;
            // "The New York Times dot com": where the name starts is not said.
            let several = self.words[i].starts_upper()
                && before.is_some_and(|w| w.starts_upper() && !w.is_any(JOINING))
                && i > 1;
            if known && !thing && !several && labels.len() > 3 {
                return Some((self.written(&text), end));
            }
        }
        if let Some(name) = self.dot_file(&lower, end) {
            return Some((name, end));
        }
        if let Some(found) = self.spoken_ending(i, &lower, end) {
            return Some(found);
        }
        // "All dot ts files".
        if slashes == 0
            && let Some(ending) = lower.strip_prefix('.')
            && ENDINGS.contains(&ending)
        {
            let spoken_of = after.is_some_and(|w| {
                w.is_any(&[
                    "ending",
                    "extension",
                    "extensions",
                    "file",
                    "files",
                    "format",
                ])
            }) || before
                .is_some_and(|w| w.is_any(&["a", "all", "an", "any", "every", "no", "the"]));
            return spoken_of.then(|| (lower.clone(), end));
        }
        if let Some((stem, ending)) = last.rsplit_once('.')
            && !stem.is_empty()
            && !lower.starts_with('/')
        {
            // "It saves dot doc files", but "all config dot json files".
            let of_a_kind =
                slashes == 0 && !stem.contains('.') && after.is_some_and(|w| w.is("files"));
            let counted = determined
                || before.is_some_and(|w| w.is_any(&["all", "any", "both", "many", "two"]));
            if of_a_kind && !counted {
                return None;
            }
            if ENDINGS.contains(&ending) {
                if ending == "js"
                    && slashes == 0
                    && let Some((_, product)) = JS_PRODUCTS.iter().find(|(name, _)| *name == stem)
                {
                    return Some(((*product).to_owned(), end));
                }
                return Some((self.written(&text), end));
            }
            let sure = slashes > 0
                || stem.contains('.')
                || after.is_some_and(|w| w.is("file"))
                || ends
                    && !determined
                    && ending.len() > 1
                    && before.is_some_and(|w| {
                        w.is_any(LEADING)
                            || w.is_any(&["from", "in", "into", "to", "check", "look"])
                    });
            if self.in_code() && WORD_ENDINGS.contains(&ending) && sure {
                return Some((self.written(&text), end));
            }
        }
        if !self.in_code() {
            return None;
        }
        if slashes == 0
            && let Some((object, rest)) = lower.split_once('.')
            && let Some((_, object)) = OBJECTS.iter().find(|(name, _)| *name == object)
            && !determined
            && (*object != "this" || rest.contains(['.', '_']))
        {
            let rest = &text[text.find('.').map_or(0, |at| at + 1)..];
            let rest = match rest.strip_prefix("env.") {
                Some(name) => format!("env.{}", name.to_uppercase()),
                None => rest.to_owned(),
            };
            return Some((format!("{object}.{rest}"), end));
        }
        if slashes > 0 {
            return self.path(i, &text, end);
        }
        // "The database underscore url column". "The numbers underscore the need" has "the".
        let (left, right) = lower.split_once('_')?;
        let joins = !left.is_empty()
            && !right.is_empty()
            && !lower.contains(['.', '-'])
            && !OF_THE_SIGN.contains(&right)
            && !OF_THE_SIGN.contains(&left);
        joins.then(|| {
            let variable = self.near(i, &["env", "envs", "environment"]);
            (
                if variable {
                    text.to_uppercase()
                } else {
                    super::lowered(&text).into_owned()
                },
                end,
            )
        })
    }

    /// A folder, an address on a site, a branch or a command of an assistant.
    fn path(&self, i: usize, text: &str, end: usize) -> Found {
        let lower = text.to_ascii_lowercase();
        let parts: Vec<&str> = lower.split('/').collect();
        let slashes = parts.len() - 1;
        let (first, last) = (parts[0], parts[slashes]);
        let before = self.before(i);
        let after = self.after(end);
        if last.is_empty() || OF_THE_SIGN.contains(&last) {
            return None;
        }
        if first.is_empty() && slashes == 1 {
            let verb = before.is_some_and(|w| {
                w.is_any(BEFORE_A_VERB)
                    // "Feature slash login" is no "feature" and "/login".
                    || ![JOINING, LEADING, VISITS, PATH_WORDS, TELLING, &["then"]]
                        .iter()
                        .any(|words| w.is_any(words))
            });
            let command = SLASH_COMMANDS.contains(&last)
                && after.is_none_or(|w| w.is_any(JOINING) || w.is_any(TELLING) || w.is("command"));
            let place = after.is_some_and(|w| w.is_any(PLACES)) && before.is_some()
                || before.is_some_and(|w| w.is_any(VISITS))
                    && (self.near(i, PATH_WORDS)
                        || before.is_some_and(|w| !w.is("to"))
                        || i > 1 && self.is_any(i - 2, GOES))
                // "A slash command called slash ship" and "the slash ship command".
                || before.is_some_and(|w| w.is_any(&["called", "named"]))
                || before.is_some_and(|w| w.is_any(&["my", "our", "the", "your"]))
                    && after.is_some_and(|w| w.is("command"));
            return (!verb && (command || place)).then(|| (self.written(text), end));
        }
        let on_it = before.is_some_and(|w| w.is_any(&["from", "into", "on", "onto", "to"]));
        if BRANCHES.contains(&first) && slashes == 1 && (on_it || self.near(i, BRANCH_WORDS)) {
            let mut name = lower;
            let end = self.more_words(end, &mut name);
            return Some((name, end));
        }
        let rooted = first.starts_with('.')
            || first.starts_with("localhost")
            || slashes > 1
            || FOLDERS.contains(&first)
            || self.near(i, PATH_WORDS);
        rooted.then(|| (self.written(text), end))
    }

    /// ".env.local" and ".github/workflows".
    fn dot_file(&self, lower: &str, end: usize) -> Option<String> {
        let start = lower
            .rsplit_once('/')
            .map_or(0, |(folder, _)| folder.len() + 1);
        if let Some(name) = lower[start..].strip_prefix('.') {
            let (stem, rest) = name.split_once('.').unwrap_or((name, ""));
            if DOTFILES.contains(&stem)
                && (rest.is_empty() || rest.split('.').all(|part| ENVS.contains(&part)))
            {
                return Some(lower.to_owned());
            }
        }
        let folder = lower.strip_prefix('.')?.split('/').next()?;
        let beside = lower.contains('/')
            || self
                .after(end)
                .is_some_and(|w| w.is_any(&["directory", "folder"]));
        (self.in_code() && DOT_FOLDERS.contains(&folder) && beside).then(|| self.written(lower))
    }
}

/// Words as one name with a capital at each word, and at the first if `capital`.
fn humped(parts: &[String], capital: bool) -> String {
    let mut name = String::new();
    for (k, part) in parts.iter().enumerate() {
        if k == 0 && !capital {
            name.push_str(part);
        } else {
            push_capitalized(&mut name, part);
        }
    }
    name
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Strength {
    Sure,
    /// The last part is a word or could be: "the red dot app".
    Maybe,
}

/// Whether the part before the first slash is a web address.
fn domain(text: &str) -> Option<Strength> {
    let host = text.split('/').next()?.to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let whole = labels.len() > 1
        && labels.iter().all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    let last = labels.last().filter(|_| whole)?;
    if DOMAINS.contains(last) || host.ends_with(".co.uk") {
        Some(Strength::Sure)
    } else {
        WORD_DOMAINS.contains(last).then_some(Strength::Maybe)
    }
}
