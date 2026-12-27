//! What both sides are asked about: the strings in the Rust source, the texts in `fixtures/`, and
//! changed copies of them. The same in every run.

use proc_macro2::{TokenStream, TokenTree};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Numbers that look random and are the same in every run.
pub struct Random(u64);

impl Random {
    pub fn new(name: &str) -> Self {
        // FNV-1a, so that each module has numbers of its own.
        Self(name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        }))
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Less than `end`, which is not 0.
    pub fn below(&mut self, end: usize) -> usize {
        ((self.next() >> 16) % end as u64) as usize
    }

    /// Once in `n` times.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    /// One of `often`, and now and then one of `seldom`.
    pub fn mostly<'a, T>(&mut self, often: &'a [T], seldom: &'a [T]) -> &'a T {
        let from = if self.one_in(7) { seldom } else { often };
        self.pick(from)
    }

    /// Between 0 and 1.
    pub fn fraction(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files_under(path: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    let mut paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            files_under(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Every string literal in the source of `core.settings`, once each: `inflect-core/src/settings.rs`
/// and all in `settings/`. None for a module that Rust has in its standard library.
pub fn literals(module: &str) -> Vec<String> {
    let mut parts = module.split('.');
    let package = parts.next().unwrap();
    let mut path = root().join(format!("crates/inflect-{package}/src"));
    path.extend(parts);
    let mut files = Vec::new();
    files_under(&path, &mut files);
    files.push(path.with_extension("rs"));
    let mut found = Vec::new();
    for file in files {
        if file.extension().is_some_and(|end| end == "rs")
            && let Ok(source) = std::fs::read_to_string(&file)
        {
            let tokens = source.parse::<TokenStream>().expect("Rust source");
            strings(tokens, &mut found);
        }
    }
    once_each(found)
}

fn strings(tokens: TokenStream, found: &mut Vec<String>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => strings(group.stream(), found),
            TokenTree::Literal(literal) => match syn::Lit::new(literal) {
                syn::Lit::Str(text) => found.push(text.value()),
                syn::Lit::ByteStr(bytes) => {
                    found.extend(String::from_utf8(bytes.value()));
                }
                syn::Lit::Char(one) => found.push(one.value().to_string()),
                _ => {}
            },
            _ => {}
        }
    }
}

/// Every line of the texts in `fixtures/`, and every cell of the tables.
pub fn fixtures() -> Vec<String> {
    let mut files = Vec::new();
    files_under(&root().join("fixtures"), &mut files);
    let mut found = Vec::new();
    for file in files {
        if file
            .extension()
            .is_some_and(|end| end == "txt" || end == "tsv")
        {
            for line in std::fs::read_to_string(file).unwrap().lines() {
                // A cell writes a line break as `\n`.
                found.extend(line.split('\t').map(|cell| cell.replace("\\n", "\n")));
            }
        }
    }
    once_each(found)
}

fn once_each(mut texts: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    texts.retain(|text| seen.insert(text.clone()));
    texts
}

const ODD: &[&str] = &[
    "你好",
    "東京で",
    "한국어",
    "Привет",
    "ΟΔΟΣ",
    "שלום",
    "مرحبا",
    "नमस्ते",
    "ไทย",
    "İstanbul",
    "ß",
    "ẞ",
    "ŉ",
    "ǆ",
    "ﬁ",
    "é",
    "e\u{301}",
    "Å",
    "🙂",
    "👩‍👩‍👧",
    "🇳🇱",
    "👍🏽",
    "½",
    "٣",
    "Ⅷ",
    "²",
    "–",
    "—",
    "“",
    "”",
    "’",
    "‘",
    "…",
    "«",
    "\u{a0}",
    "\u{200b}",
    "\u{feff}",
    "\u{2028}",
    "\u{202e}",
    "\u{3000}",
    "\u{85}",
    "\t",
    "\n",
    "\r\n",
    "\n\n",
    "\0",
    "\u{1b}",
    "\u{7f}",
    "\u{fffd}",
    "\u{10ffff}",
    "$",
    "\\",
    "\"",
    "'",
    "`",
    "%",
    "/",
    "@",
    "#",
    "_",
    "-",
    "*",
    "&",
    "<",
    ">",
    "{",
    "}",
    "[",
    "]",
    "(",
    ")",
    "|",
    "~",
    "^",
    "+",
    "=",
    ":",
    ";",
    ",",
    ".",
    "!",
    "?",
    "0",
    "7",
    "12",
    "1.5",
    "1,000",
    "-3",
];

/// `texts`, `n` changed copies, and a few very long ones.
pub fn with_changed_copies(mut texts: Vec<String>, n: usize, random: &mut Random) -> Vec<String> {
    let found = texts.len();
    texts.push(String::new());
    texts.extend(ODD.iter().map(|&odd| odd.to_owned()));
    for _ in 0..n {
        let mut text = random.pick(&texts[..found]).clone();
        for _ in 0..=random.below(3) {
            text = changed(&text, &texts[..found], random);
        }
        texts.push(text);
    }
    for _ in 0..8 {
        let mut long = String::new();
        while long.len() < 20_000 {
            long += random.pick(&texts[..found]);
            long += random.pick(&["", " ", ", ", "\n"]);
        }
        texts.push(long);
    }
    texts.push("a".repeat(5_000));
    texts.push("🙂 ".repeat(1_000));
    texts
}

fn changed(text: &str, others: &[String], random: &mut Random) -> String {
    let mut words: Vec<&str> = text.split(' ').collect();
    let at = random.below(words.len());
    match random.below(14) {
        0 => {
            words.remove(at);
        }
        1 => words.insert(at, words[at]),
        2 => {
            let other = random.below(words.len());
            words.swap(at, other);
        }
        3 => return text.to_uppercase(),
        4 => return text.to_lowercase(),
        5 => {
            let word = match random.below(3) {
                0 => words[at].to_uppercase(),
                1 => words[at].to_lowercase(),
                _ => {
                    let mut chars = words[at].chars();
                    chars.next().map_or_else(String::new, |first| {
                        first.to_uppercase().chain(chars).collect()
                    })
                }
            };
            words[at] = &word;
            return words.join(" ");
        }
        6 => return text.replace(|c: char| c.is_ascii_punctuation(), ""),
        7 => words.insert(at, random.pick(ODD)),
        8 => {
            let word = format!("{}{}", words[at], random.pick(ODD));
            words[at] = &word;
            return words.join(" ");
        }
        9 => {
            let word = format!("{}{}", random.pick(ODD), words[at]);
            words[at] = &word;
            return words.join(" ");
        }
        10 => return text.chars().take(random.below(text.len() + 1)).collect(),
        11 => return text.chars().skip(random.below(text.len() + 1)).collect(),
        12 => {
            let mut chars: Vec<char> = text.chars().collect();
            if !chars.is_empty() {
                let at = random.below(chars.len());
                match random.below(3) {
                    0 => {
                        chars.remove(at);
                    }
                    1 => chars.insert(at, chars[at]),
                    _ => chars[at] = random.pick(ODD).chars().next().unwrap(),
                }
            }
            return chars.into_iter().collect();
        }
        _ => {
            let other = random.pick(others).clone();
            words.insert(at, &other);
            return words.join(random.pick(&[" ", " ", "", ", ", "\n"]));
        }
    }
    words.join(" ")
}

/// Saved files as they are, then `n` copies with keys lost, unknown and doubled, and values that
/// are missing, of another kind, or one of `words`.
pub fn changed_json(
    files: &[String],
    words: &[String],
    n: usize,
    random: &mut Random,
) -> Vec<String> {
    let mut all = files.to_vec();
    let parsed: Vec<Value> = files
        .iter()
        .map(|file| serde_json::from_str(file).unwrap())
        .collect();
    for _ in 0..n {
        let mut file = random.pick(&parsed).clone();
        for _ in 0..=random.below(3) {
            change(&mut file, words, random);
        }
        let mut text = if random.one_in(2) {
            serde_json::to_string(&file).unwrap()
        } else {
            serde_json::to_string_pretty(&file).unwrap()
        };
        if random.one_in(12)
            && let Value::Object(map) = &file
            && !map.is_empty()
        {
            let (key, value) = map.iter().nth(random.below(map.len())).unwrap();
            text.insert_str(1, &format!("{}:{value},", Value::from(key.as_str())));
        }
        if random.one_in(40) {
            text.truncate(text.floor_char_boundary(random.below(text.len() + 1)));
        }
        all.push(text);
    }
    all
}

fn change(value: &mut Value, words: &[String], random: &mut Random) {
    let deeper = !random.one_in(4);
    match value {
        Value::Object(map) if !map.is_empty() => {
            let key = map.keys().nth(random.below(map.len())).unwrap().clone();
            if deeper {
                change(&mut map[&key], words, random);
            } else if random.one_in(4) {
                let unknown = words.get(random.below(words.len() + 1));
                map.insert(
                    unknown.map_or("later", String::as_str).to_owned(),
                    json_value(words, random),
                );
            } else {
                map.remove(&key);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            let at = random.below(items.len());
            if deeper {
                change(&mut items[at], words, random);
            } else if random.one_in(6) {
                items.clear();
            } else if random.one_in(2) {
                items.remove(at);
            } else {
                items.insert(at, items[at].clone());
            }
        }
        _ => *value = json_value(words, random),
    }
}

fn json_value(words: &[String], random: &mut Random) -> Value {
    match random.below(16) {
        0 => Value::Null,
        1 => Value::Bool(random.one_in(2)),
        2 => Value::from(random.below(5)),
        3 => Value::from(random.next()),
        4 => Value::from(-(random.below(300) as i64)),
        5 => Value::from(random.fraction()),
        6 => Value::from(random.fraction() * 1e12),
        7 => Value::from(random.below(1 << 33)),
        // No list: serde reads one as an object without keys, which Onset never wrote and the ports
        // do not do.
        8 | 9 => serde_json::json!({}),
        10 => Value::from(*random.pick(ODD)),
        _ if words.is_empty() => Value::from(*random.pick(ODD)),
        _ => Value::from(random.pick(words).as_str()),
    }
}
