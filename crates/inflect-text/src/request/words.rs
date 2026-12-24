//! What the words of a line say, for the prompt's rules and for the check of a model's lines.

use crate::smart::{is_code, keeps_its_case};
use std::collections::BTreeSet;

/// A word of a text, without the marks around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Word<'a> {
    pub text: &'a str,
    /// Lower case, with a straight apostrophe.
    pub lower: String,
    pub start: usize,
    pub end: usize,
    /// First of a sentence, where a capital says nothing.
    pub opens: bool,
}

impl Word<'_> {
    pub fn is_number(&self) -> bool {
        self.text.starts_with(|c: char| c.is_ascii_digit())
    }

    /// A number, a name or a piece of code: a line without it says something else.
    pub fn is_hard(&self) -> bool {
        let inside = |c: char| self.text.chars().skip(1).any(|other| other == c);
        let capital = self.text.starts_with(char::is_uppercase)
            && !self.opens
            && !matches!(
                self.lower.as_str(),
                "i" | "i'm" | "i'd" | "i've" | "i'll" | "ok" | "okay"
            );
        let camel = self.text.chars().skip(1).any(char::is_uppercase);
        self.text
            .contains(|c: char| c.is_ascii_digit() || matches!(c, '_' | '/' | '@' | '\\'))
            || inside('.')
            || capital
            || camel
            || number_word(&self.lower).is_some()
    }
}

pub(super) fn words_of(text: &str) -> Vec<Word<'_>> {
    let mut out: Vec<Word<'_>> = Vec::new();
    let mut opens = true;
    let mut at = 0;
    for piece in text.split_inclusive(char::is_whitespace) {
        let start = at;
        at += piece.len();
        let body = piece.trim_end();
        let lead = body.len()
            - body
                .trim_start_matches(|c: char| {
                    !c.is_alphanumeric() && !matches!(c, '/' | '_' | '.' | '@')
                })
                .len();
        let word = body[lead..].trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_');
        if word.contains(char::is_alphanumeric) {
            out.push(Word {
                text: word,
                lower: word.replace('’', "'").to_lowercase(),
                start: start + lead,
                end: start + lead + word.len(),
                opens,
            });
            opens = false;
        }
        opens |= body
            .trim_end_matches(['"', '”', ')'])
            .ends_with(['.', '!', '?', ':'])
            || piece.ends_with('\n');
    }
    out
}

pub(super) fn number_word(word: &str) -> Option<&'static str> {
    Some(match word {
        "zero" => "0",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        "ten" => "10",
        "eleven" => "11",
        "twelve" => "12",
        "fifteen" => "15",
        "twenty" => "20",
        "thirty" => "30",
        "fifty" => "50",
        "hundred" => "100",
        "thousand" => "1000",
        _ => return None,
    })
}

/// Words that mean the same in a request, by their stems.
const SAME: &[&[&str]] = &[
    &["remove", "delete", "drop", "rid"],
    &["picture", "image", "photo"],
    &["megabyte", "mb"],
    &["gigabyte", "gb"],
    &["big", "bigger", "large", "larger", "biggest", "largest"],
    &["small", "smaller"],
    &["right-away", "immediately", "instantly"],
    &["twice", "duplicate"],
    &["fix", "repair"],
    &["wrong", "incorrect"],
    &["change", "edit", "modify", "alter"],
    &["show", "display", "appear"],
    &["whole", "full", "entire"],
    &["bright", "brighter", "brightness"],
    &["filename", "file"],
    &["login", "log"],
    &["begin", "start"],
    &["percent", "%"],
    &["reminder", "remind"],
    &["annoying", "annoy"],
    &["period", "full-stop"],
];

/// The part of a word its forms share.
pub(super) fn stem(word: &str) -> String {
    let word = word.strip_suffix("'s").unwrap_or(word);
    if !word.is_ascii() || word.contains(|c: char| c.is_ascii_digit()) {
        return word.to_owned();
    }
    for ending in ["ing", "ed", "es", "ly", "s", "e"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.len() >= 3
        {
            let bytes = stem.as_bytes();
            let doubled = stem.len() > 3 && bytes[bytes.len() - 1] == bytes[bytes.len() - 2];
            return stem[..stem.len() - usize::from(doubled)].to_owned();
        }
    }
    word.to_owned()
}

/// What a word counts as when two lines are compared.
pub(super) fn key(word: &str) -> String {
    if let Some(number) = number_word(word) {
        return number.to_owned();
    }
    let stemmed = stem(word);
    SAME.iter()
        .find(|group| group.iter().any(|other| stem(other) == stemmed))
        .map_or(stemmed, |group| stem(group[0]))
}

/// What a line says: its words without grammar and without words that name nothing.
pub(super) fn says(text: &str) -> BTreeSet<String> {
    words_of(text)
        .iter()
        .filter(|word| word.is_hard() || !is_empty_word(&word.lower))
        .map(|word| key(&word.lower))
        .collect()
}

/// The numbers, names and code of a line.
pub(super) fn hard(text: &str) -> BTreeSet<String> {
    words_of(text)
        .iter()
        .filter(|word| word.is_hard())
        .map(|word| key(&word.lower))
        .collect()
}

pub(super) fn is_empty_word(word: &str) -> bool {
    GRAMMAR.contains(&word) || VAGUE.contains(&word) || word.ends_with("n't")
}

/// Grammar, which a line can change without saying something else. What of it bounds a request
/// ("only", "not", "if") is checked by itself.
const GRAMMAR: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "so", "to", "of", "in", "on", "at", "by", "for", "with",
    "from", "as", "is", "are", "was", "were", "be", "been", "being", "it", "its", "it's", "this",
    "that", "that's", "these", "those", "there", "there's", "here", "here's", "i", "i'm", "i'd",
    "i've", "i'll", "me", "my", "mine", "we", "we're", "we've", "we'll", "our", "us", "you",
    "your", "you're", "they", "they're", "them", "their", "he", "he's", "she", "she's", "his",
    "her", "do", "does", "did", "not", "no", "can", "cannot", "could", "should", "would", "will",
    "may", "might", "must", "have", "has", "had", "if", "then", "than", "when", "while", "where",
    "which", "who", "whose", "what", "what's", "how", "why", "whether", "just", "also", "too",
    "very", "only", "once", "one", "all", "any", "each", "every", "some", "more", "most", "other",
    "others", "another", "up", "down", "out", "off", "over", "into", "onto", "about", "after",
    "before", "because", "since", "until", "unless", "still", "again", "now", "yet", "let's",
    "let", "ought", "both", "same", "own", "such", "through", "per", "e.g", "i.e",
];

/// Words of talk that name nothing: "the thing is", "I really want it to look like".
const VAGUE: &[&str] = &[
    "thing",
    "things",
    "stuff",
    "really",
    "look",
    "looks",
    "looked",
    "looking",
    "get",
    "gets",
    "got",
    "getting",
    "give",
    "gives",
    "like",
    "lot",
    "lots",
    "much",
    "many",
    "know",
    "want",
    "wants",
    "need",
    "needs",
    "say",
    "says",
    "said",
    "go",
    "goes",
    "going",
    "come",
    "comes",
    "coming",
    "kind",
    "sort",
    "bit",
    "little",
    "actually",
    "basically",
    "honestly",
    "pretty",
    "quite",
    "totally",
    "well",
    "okay",
    "ok",
    "yeah",
    "right",
    "make",
    "makes",
    "making",
    "made",
    "take",
    "takes",
    "taking",
    "think",
    "thinking",
    "guess",
    "maybe",
    "sure",
    "probably",
    "perhaps",
    "possibly",
    "even",
    "already",
    "way",
    "instead",
    "rather",
    "anyway",
    "whatever",
    "something",
    "somebody",
    "someone",
    "anything",
    "everything",
    "everybody",
    "everyone",
    "nothing",
    "never",
    "none",
    "own",
    "done",
    "put",
    "puts",
    "happen",
    "happens",
    "happened",
    "order",
    "couple",
    "few",
    "please",
    "try",
    "tries",
    "trying",
    "keep",
    "keeps",
    "keeping",
    "use",
    "uses",
    "using",
    "used",
    "be",
    "seem",
    "seems",
    "feel",
    "feels",
    "certain",
    "supposed",
    "able",
    "without",
    "either",
    "neither",
    "next",
    "enough",
    "nor",
    "sit",
    "lie",
    "lying",
    "wait",
    "sorry",
    "yes",
    "currently",
    "existing",
    "don",
    "back",
    "always",
    "obviously",
    "clearly",
    "literally",
    "definitely",
    "somehow",
    "anyways",
    "gonna",
    "gotta",
    "wanna",
];

/// The word after these opens an order, whatever follows it.
const ORDERS: &[&str] = &[
    "add",
    "adjust",
    "align",
    "allow",
    "apply",
    "ask",
    "avoid",
    "bring",
    "build",
    "bump",
    "call",
    "cancel",
    "change",
    "check",
    "choose",
    "clean",
    "clear",
    "close",
    "collect",
    "combine",
    "commit",
    "compare",
    "compress",
    "confirm",
    "connect",
    "convert",
    "copy",
    "count",
    "cover",
    "create",
    "cut",
    "debug",
    "decide",
    "define",
    "delete",
    "deploy",
    "describe",
    "design",
    "disable",
    "display",
    "document",
    "download",
    "draft",
    "drop",
    "duplicate",
    "edit",
    "enable",
    "ensure",
    "explain",
    "export",
    "extend",
    "extract",
    "figure",
    "fill",
    "filter",
    "find",
    "finish",
    "fix",
    "follow",
    "force",
    "forget",
    "format",
    "generate",
    "get",
    "give",
    "go",
    "group",
    "handle",
    "invalidate",
    "rotate",
    "sketch",
    "hold",
    "have",
    "hide",
    "ignore",
    "implement",
    "import",
    "improve",
    "include",
    "increase",
    "insert",
    "install",
    "investigate",
    "join",
    "keep",
    "leave",
    "let",
    "limit",
    "link",
    "list",
    "load",
    "log",
    "look",
    "lower",
    "make",
    "mark",
    "match",
    "measure",
    "mention",
    "merge",
    "migrate",
    "mock",
    "modify",
    "move",
    "name",
    "note",
    "open",
    "optimize",
    "organize",
    "paint",
    "pass",
    "pause",
    "pick",
    "pin",
    "place",
    "plan",
    "point",
    "post",
    "prepare",
    "preserve",
    "prevent",
    "print",
    "profile",
    "publish",
    "pull",
    "push",
    "put",
    "raise",
    "read",
    "rebase",
    "record",
    "redirect",
    "redo",
    "reduce",
    "refactor",
    "release",
    "reload",
    "remember",
    "remove",
    "rename",
    "render",
    "reopen",
    "reorder",
    "replace",
    "report",
    "reproduce",
    "reset",
    "resize",
    "respect",
    "restart",
    "restore",
    "return",
    "reuse",
    "revert",
    "review",
    "rewrite",
    "round",
    "run",
    "save",
    "scan",
    "scroll",
    "search",
    "select",
    "send",
    "separate",
    "set",
    "share",
    "shorten",
    "show",
    "shrink",
    "simplify",
    "skip",
    "sort",
    "speed",
    "split",
    "start",
    "stop",
    "store",
    "stick",
    "summarize",
    "support",
    "swap",
    "switch",
    "take",
    "tell",
    "test",
    "throw",
    "tighten",
    "toggle",
    "track",
    "translate",
    "trim",
    "try",
    "turn",
    "undo",
    "uninstall",
    "update",
    "upgrade",
    "upload",
    "use",
    "validate",
    "verify",
    "wait",
    "warn",
    "work",
    "wrap",
    "write",
];

/// What may stand before an order: "and then", "only", "maybe".
fn leads_to_an_order(word: &str) -> bool {
    matches!(
        word,
        "also"
            | "then"
            | "just"
            | "please"
            | "only"
            | "and"
            | "but"
            | "now"
            | "first"
            | "instead"
            | "maybe"
            | "always"
            | "after"
            | "that"
            | "so"
            | "obviously"
    )
}

/// The verb of an order, when `text` is one.
pub(super) fn order_of(text: &str) -> Option<String> {
    is_order(text).then(|| {
        words_of(text)
            .into_iter()
            .map(|word| word.lower)
            .find(|word| !leads_to_an_order(word))
    })?
}

/// `word` is a program and `next` belongs to its command: "npm install", "git push".
fn is_a_program(word: &str, next: &str) -> bool {
    const PROGRAMS: &[&str] = &[
        "npm", "npx", "pnpm", "kubectl", "git", "cargo", "docker", "gh", "yarn",
    ];
    PROGRAMS.contains(&word)
        && next.starts_with(|c: char| c.is_ascii_lowercase())
        && !is_a_finite_verb(next)
        && !is_empty_word(next)
        && keeps_its_case(word, next)
}

/// The pieces of a text that nobody may write another way: what is in quotation marks, code,
/// paths, options, addresses, names with a capital inside, amounts with their sign, and a program
/// with its command.
pub(super) fn exact(text: &str) -> BTreeSet<String> {
    let text = text.replace(['“', '”'], "\"");
    let mut out: BTreeSet<String> = text
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|quoted| format!("\"{}\"", quoted.trim_end_matches(['.', ','])))
        .collect();
    let tokens: Vec<&str> = text
        .split_whitespace()
        .map(|token| {
            token
                .trim_start_matches(['(', '"', '`'])
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '`'])
        })
        .filter(|token| !token.is_empty())
        .collect();
    for (at, token) in tokens.iter().enumerate() {
        let camel = token
            .chars()
            .zip(token.chars().skip(1))
            .any(|(one, two)| one.is_lowercase() && two.is_uppercase());
        let amount = token.contains(['$', '€', '£', '%']);
        let next = tokens.get(at + 1).copied().unwrap_or_default();
        if is_a_program(&token.to_lowercase(), next) {
            out.insert(format!("{} {next}", token.to_lowercase()));
        } else if is_code(token) || camel || amount {
            out.insert((*token).to_owned());
        }
    }
    out
}

/// Orders that say more than the action: "Don't", "Never", "No icons", "Only the first one".
fn opens_an_order(first: &str) -> bool {
    matches!(first, "don't" | "never" | "let's" | "double")
}

/// `text` tells someone to do something.
pub(super) fn is_order(text: &str) -> bool {
    let words = words_of(text);
    let words: Vec<&str> = words
        .iter()
        .take_while(|word| !word.opens || word.start == words[0].start)
        .map(|word| word.lower.as_str())
        .skip_while(|word| leads_to_an_order(word))
        .collect();
    let Some(&first) = words.first() else {
        return false;
    };
    let next = words.get(1).copied().unwrap_or_default();
    ((ORDERS.contains(&first) || is_a_program(first, next))
        // "The search" lost its "the": "Search is broken", "Test results are in the log".
        && !words.iter().skip(1).take(2).any(|word| is_a_finite_verb(word)))
        || opens_an_order(first)
        // "No icons.", but "No error, nothing."
        || (first == "no" && words.len() <= 4 && !text.contains(','))
        // "No backend, no error handling."
        || (first == "no" && text.split(',').filter(|part| part.trim().to_lowercase().starts_with("no ")).count() > 1)
        || (first == "do" && !matches!(next, "i" | "we" | "you" | "they" | "the" | "our" | "any"))
}

/// A verb that has its subject before it.
pub(super) fn is_a_finite_verb(word: &str) -> bool {
    matches!(
        word,
        "is" | "are"
            | "was"
            | "were"
            | "has"
            | "had"
            | "does"
            | "did"
            | "should"
            | "must"
            | "would"
            | "could"
            | "can"
            | "will"
            | "might"
            | "may"
            | "isn't"
            | "aren't"
            | "wasn't"
            | "doesn't"
            | "didn't"
            | "shouldn't"
            | "can't"
            | "won't"
            | "wouldn't"
            | "couldn't"
            | "hasn't"
            | "needs"
            | "looks"
            | "works"
            | "seems"
            | "feels"
            | "takes"
            | "gets"
            | "goes"
            | "keeps"
            | "says"
            | "shows"
            | "comes"
            | "makes"
            | "have"
            | "need"
            | "want"
            | "don't"
            | "it's"
            | "that's"
            | "they're"
            | "forgets"
            | "fails"
            | "crashes"
            | "opens"
            | "closes"
            | "runs"
            | "starts"
            | "stops"
            | "jumps"
            | "loads"
            | "drops"
    )
}

/// The line asks for something, as an order or a wish: "it should", "I want", "has to".
pub(super) fn wishes(text: &str) -> bool {
    let lower = format!(" {} ", text.replace('’', "'").to_lowercase());
    is_order(text)
        || [
            " should",
            " must",
            " want",
            " need",
            "'d like",
            " would like",
            "'d rather",
            " has to ",
            " have to ",
            " had to ",
            " prefer",
            " supposed to ",
            " ought ",
            " let's ",
            " would be great",
            " would be nice",
            " make sure",
            " please",
            " can you ",
            " could you ",
            " can we ",
            " could we ",
            " wish",
            " would love",
            " better ",
            " can't ",
            " cannot ",
            " may not ",
            " what if ",
            " so that ",
            " to be ",
            " for later",
        ]
        .iter()
        .any(|wish| lower.contains(wish))
}
