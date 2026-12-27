use crate::table::Module;
use crate::text_smart_numbers::asked;
use crate::texts::Random;

use inflect_core::CodePlace;
use open_text::smart::code::{command_line, is_code, keeps_its_case, write};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Word {
    word: String,
    rest: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Dictation {
    pub text: String,
    pub place: String,
}

impl Dictation {
    pub fn place(&self) -> CodePlace {
        match self.place.as_str() {
            "Prose" => CodePlace::Prose,
            "Code" => CodePlace::Code,
            _ => CodePlace::Terminal,
        }
    }
}

pub const PLACES: [&str; 3] = ["Prose", "Code", "Terminal"];
const PROGRAMS: &[&str] = &[
    "git", "Git", "get", "kit", "npm", "NPM", "npx", "pnpm", "yarn", "bun", "bunx", "cargo", "docker",
    "gh", "kubectl", "pip", "python", "python three", "node", "curl", "chmod", "rm", "cp", "mv", "cd",
    "ls", "grep", "make", "go", "ssh", "sudo", "open", "echo", "claude", "code", "source", "java",
    "cat", "kill", "brew", "touch", "tar", "export", "slash", "terraform",
];
const COMMANDS: &[&str] = &[
    "status", "checkout", "add", "commit", "push", "pull", "rebase", "merge", "log", "diff", "reset",
    "restore", "switch", "run", "run dev", "install", "test", "build", "exec", "compose", "up", "pr",
    "create", "get", "apply", "cherry dash pick", "stash", "show", "clone", "remote", "compact",
    "loop", "goal", "Checkout", "PR", "list", "remove", "branch", "publish", "x", "logs",
];
const SIGNS: &[&str] = &[
    "dot", "dot", "dot", "slash", "slash", "slash", "dash", "dash", "underscore", "at", "colon",
    "tilde", "Dot", "Slash", "hyphen", "dash dash", "dot dot", "star", "tilde slash", "dot slash",
    "colon slash slash", "equals", "pipe", "and and", "plus", "colon slash",
];
/// What stands between two signs.
const PARTS: &[&str] = &[
    "app", "main", "config", "source", "components", "button", "User", "read me", "readme", "index",
    "a", "b", "v", "x", "r f", "rf", "env", "git ignore", "bash rc", "local", "example", "com", "io",
    "dev", "github", "gmail", "ts", "t s", "tsx", "J S", "js", "py", "pie", "md", "jason", "json",
    "test", "home", "user", "users", "api", "v one", "three", "two", "zero", "three thousand",
    "eighty eighty", "12", "3000", "feature", "fix", "login", "dark mode", "main", "origin", "head",
    "HEAD", "latest", "types", "node", "next", "react", "userId", "created", "by", "order", "id",
    "url", "the", "and", "to", "of", "e two e", "i eighteen n", "docs", "log", "database", "verbose",
    "force", "force with lease", "dry run", "all features", "no cache", "no color", "message", "m",
    "am", "log level", "help", "capital B", "it", "one", "example dot com", "localhost", "local host",
    "todo", "to do", "process", "this", "console", "app dot co dot uk", "robin", "Robin Hollow",
    "Ünal", "caf\u{e9}", "claude", "license", "make file", "docker file", "package", "ts config",
];
const LEADS: &[&str] = &[
    "", "", "", "", "Open", "open", "see", "in", "the", "check the", "it is in", "run", "with", "with the",
    "go to", "the route", "email me at", "write to", "on branch", "the file", "a", "all", "we use",
    "Please look at", "the flag", "add", "import", "install", "is called", "the function is called",
    "a component named", "the port is", "call it", "in the", "from", "They end in", "type", "then",
    "John", "New York", "camel case", "snake case", "kebabcase", "Pascal case", "PascalCase", "the use",
    "our custom use", "on port", "https colon slash slash", "HTTP colon slash slash", "local host",
    "ending in", "the environment variable", "my mail", "delete", "slash", "the slash", "at slash",
];
const TAILS: &[&str] = &[
    "", "", "", "", "", ".", ".", ",", "file", "files", "folder", "and it works", "hook", "today", "app",
    "please.", "works", "command", "page", "branch", "and dot png", "shows nothing", "again", "endpoint",
    "in the terminal", "quote fix the bug unquote", "fix the login page", "flag", "directory", "or", "?",
    "it's $40", "say \"hi\"", "it's `done`", "no wait", "column", "for the team", "ending",
];

/// Words that signs may join, most often in the order that names and commands have.
fn dictation(asked: &[String], random: &mut Random) -> String {
    let mut text = String::new();
    let mut add = |word: &str, random: &mut Random| {
        if word.is_empty() {
            return;
        }
        let mark = random.mostly(&[""], &[",", ".", "\"", "/", "\n", ":"]);
        let joined = if random.one_in(60) { "-" } else { " " };
        if !text.is_empty() && !word.starts_with(['.', ',', '?']) {
            text.push_str(joined);
        }
        if random.one_in(120) {
            text.push_str(random.pick(&["-", "--", "\"", "(", "~/", "'", "$"]));
        }
        text.push_str(word);
        if random.one_in(12) {
            text.push_str(mark);
        }
    };
    match random.below(5) {
        0 | 1 => {
            if random.one_in(8) {
                add(random.pick(LEADS), random);
            }
            add(random.pick(PROGRAMS), random);
            if !random.one_in(5) {
                add(random.pick(COMMANDS), random);
            }
        }
        2 => add(random.pick(asked), random),
        _ => add(random.pick(LEADS), random),
    }
    for _ in 0..1 + random.below(5) {
        if !random.one_in(4) {
            add(random.pick(SIGNS), random);
        }
        if random.one_in(6) {
            add(random.pick(asked), random);
        } else if !random.one_in(10) {
            add(random.pick(PARTS), random);
        }
    }
    add(random.pick(TAILS), random);
    if random.one_in(8) {
        add(random.pick(asked), random);
    }
    text
}

/// Sentences in which one word decides, with the signs around it: `W` is each word the source asks for in
/// turn, `P` a part of a name, `G` a program, `C` a command.
const PATTERNS: &[&str] = &[
    "W dot P", "W dot P W", "the P dot W W", "W P dot W", "W P dot W files", "W dot W W",
    "W slash P", "W slash P W", "W P slash P W", "P slash W W", "W slash W", "look at slash W W",
    "W slash P and slash W", "W P underscore W", "W underscore P", "the environment P underscore W",
    "W dash dash P", "run it W dash dash W P", "G C dash dash W", "G C dash dash W W", "G dash dash no W",
    "G C dash dash show W", "G C dash dash save W", "G C dash dash set W", "G C dash dash name W", "G C dash dash dry W",
    "G C dash dash legacy W deps", "G C dash dash force W lease", "G C dash dash W level", "G C dash dash all W",
    "G C dash dash frozen W", "G C dash dash remove W", "G C dash dash ignore W", "G C dash dash log W",
    "G C dash W", "G C dash W W", "G W dash P three", "G C dash capital W", "G C dash capital",
    "G dash dash W equals P", "G C dash dash W three", "the flag W dash v", "G W dash dash W slash P dot ts",
    "W use P effect hook", "W use W effect hook", "the function W called W P", "a class W named Date Picker W",
    "the method is called W by P", "camel case W P", "W camel case P at", "snake case P W P", "kebab case W P dot ts",
    "Pascal case W W", "port three thousand W three thousand and one", "W ports three thousand W four thousand",
    "local host W", "W local host", "on W local host", "local host three thousand slash W", "local host colon eighty W",
    "W at example dot com", "write to W at P dot W", "W robin at W dot com", "email W dot P at gmail dot com",
    "import at slash P slash P W", "W at slash P slash P", "W at types slash node", "install W at P slash W",
    "one dot W dot three", "version one dot oh", "version two dot three W", "W one dot o dot one W", "W and slash or W",
    "W to do dot md W", "W dot P dot W", "W dot env dot W", "dot W", "W dot W folder", "W dot P file", "W dot pdf W",
    "ends in dot W", "the ending dot P W dot W", "W star dot P", "G star W", "G C star", "G P star slash P",
    "G W", "G W P", "G C W", "G C W W", "G C P W", "git W head", "get W", "get C W", "get C", "kit C W", "G three W",
    "G at W slash P", "G P at W", "G P at latest", "G P at one dot two", "G W equals P", "G P equals P dot com",
    "G P slash W pipe G W", "G P and and G W", "G P ampersand ampersand G C", "G C dash m W P",
    "git commit dash m W P and and G W", "git commit dash m W P and and", "git commit dash m W dash dash P",
    "git commit dash m quote W P unquote dash dash P", "git commit dash m quote", "gh pr create dash dash title W P dash dash body P",
    "curl dash x W https colon slash slash P dot com", "chmod plus W P", "G tilde slash P", "G tilde", "G tilde W",
    "G P dot", "G C slash", "cd W slash", "ls slash", "G P slash W", "slash W", "slash W P", "slash W P. W", "W", "W.",
    "G C W slash dark mode W", "W branch W slash P P P", "scp P at example dot com colon slash P", "sudo W P", "G dot W",
    "https colon slash slash W dot P slash W", "W colon slash slash P dot com", "npm run W colon W", "NPM W", "W npm W dash dash W",
    "the page dot tsx W", "pip W install app", "python W main dot py", "mail W robin at example dot com",
    "ls star W and git status", "curl dash x W example dot com slash app", "W example dot app", "to W notes dot app and", "the W dot tsx", "in W dot tsx", "main W dot tsx", "W W dot tsx",
    "say W dot W dot com", "get W pop", "git W dash dash source slash app dot ts", "kit W", "get W origin main",
    "P P P P P P P P P P W dot P", "W P P P P P P P P P P dash dash P", "W W dot P", "W W slash P", "W W underscore P",
];

/// `pattern` with `word` where its `W` number `turn` is.
fn in_a_pattern(pattern: &str, turn: usize, decides: &str, asked: &[String], random: &mut Random) -> String {
    let mut text = String::new();
    let mut asks = 0;
    for word in pattern.split(' ') {
        if !text.is_empty() {
            text.push(' ');
        }
        let (slot, end) = word.split_at(word.len() - usize::from(word.len() > 1 && word.ends_with('.')));
        text.push_str(match slot {
            "W" => {
                asks += 1;
                if asks == turn + 1 { decides } else { random.pick(asked) }
            }
            "P" => random.pick(PARTS),
            "G" => random.pick(PROGRAMS),
            "C" => random.pick(COMMANDS),
            said => said,
        });
        text.push_str(end);
        if random.one_in(40) {
            text.push_str(random.pick(&[",", ".", "\n", "!", ":", "\"", "/"]));
        }
    }
    if random.one_in(8) {
        text.push('.');
    }
    if random.one_in(300) {
        // About as long as a command may be.
        for _ in text.split(' ').count()..39 + random.below(4) {
            text.push_str(" x");
        }
    }
    text
}

pub fn cases(module: &mut Module) {
    let texts = module.texts();
    let mut words: Vec<String> = texts
        .iter()
        .flat_map(|text| text.split_whitespace().map(str::to_owned))
        .collect();
    let mut random = module.random();
    let parts = module.some_texts(200);
    for _ in 0..60_000 {
        let mut word = String::new();
        for _ in 0..1 + random.below(4) {
            word.push_str(random.pick(&["", "", ".", "-", "/", "@", "_", "~", "$", "..", "localhost:", "é"]));
            let part = random.pick(&parts).split(' ').next().unwrap_or_default();
            word.push_str(part);
        }
        words.push(word);
    }
    words.sort_unstable();
    words.dedup();
    module.case("is_code", words.iter().cloned(), |word| is_code(word));
    let literals = module.literals().to_vec();
    let programs = ["cargo", "docker", "gh", "git", "yarn", "npm", "Git"];
    let said = programs.iter().flat_map(|program| {
        literals.iter().flat_map(move |word| {
            [word.clone(), format!(" {}., x", word.to_uppercase())].map(|rest| Word {
                word: (*program).to_owned(),
                rest,
            })
        })
    });
    let alone = words.iter().map(|word| Word {
        word: word.clone(),
        rest: String::new(),
    });
    module.case("keeps_its_case", alone.chain(said), |input| {
        keeps_its_case(&input.word, &input.rest)
    });
    let asked = asked(module);
    let mut said = module.texts();
    said.extend((0..60_000).map(|_| dictation(&asked, &mut random)));
    let mut patterns = Vec::new();
    let short = ["a", "i", "o", "k"].map(str::to_owned);
    for pattern in PATTERNS {
        for turn in 0..pattern.split([' ', '.']).filter(|slot| *slot == "W").count() {
            for word in asked.iter().chain(&short).filter(|word| !word.contains(' ')) {
                patterns.push(Dictation {
                    text: in_a_pattern(pattern, turn, word, &asked, &mut random),
                    place: (*random.mostly(&["Code", "Terminal"], &["Prose"])).to_owned(),
                });
            }
        }
    }
    let everywhere = |text: &String| {
        PLACES.map(|place| Dictation {
            text: text.clone(),
            place: place.to_owned(),
        })
    };
    // The place changes what most sentences with a sign become, so each is written for all three.
    let dictations = || said.iter().flat_map(everywhere).chain(patterns.iter().cloned());
    module.case("write", dictations(), |said| write(&said.text, said.place()));
    module.case("command_line", dictations(), |said| {
        command_line(&said.text, said.place())
    });
}
