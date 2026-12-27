//! Ordinary words a recognizer writes for a word of software that sounds nearly the same: "push the
//! comet", "until it paces". The network in `network.rs` learned from text that holds few such
//! sentences, so here patterns of the words beside the word decide.
//!
//! `paces`, `comet`, `bill`, `many bar` and `lock file` were reported from use. Every other line was
//! seen on sentences read out by the voices of macOS to Cohere Transcribe and Parakeet. Left out is
//! what fits a sentence about software both ways: "pass the JSON" (parse), "link errors" (lint).
//!
//! A pattern is the words around the word, which stands as `_`. `a|b` is either, `?` after a word
//! means it may be missing, `*` is any word, "," a pause, and `@name` one of [`SETS`].

use super::Token;
use crate::known_names::is_about_software;
use inflect_core::CodePlace;

struct Pair {
    heard: &'static str,
    meant: &'static str,
    /// Patterns that decide alone.
    sure: &'static [&'static str],
    /// Patterns that decide when another word of the sentence is about software, or when the words
    /// go to a code editor, a coding assistant or a terminal.
    likely: &'static [&'static str],
    /// A sentence with one of these is about the ordinary word.
    unless: &'static str,
}

const SETS: &[(&str, &str)] = &[
    (
        "@the",
        "a|an|the|this|that|these|those|my|our|your|their|his|her|its|every|each|another",
    ),
    // What stands after a word that nothing else belongs to.
    (
        "@end",
        ".|,|again|and|but|then|because|when|if|before|after|now|please|first|yet|twice|instead|correctly|properly|once",
    ),
    ("@it", "it|this|that|them|these|those|everything"),
    (
        "@text",
        "text|texts|transcript|dictation|link|links|url|code|error|errors|screenshot|snippet|image|json|clipboard|output|stacktrace",
    ),
    (
        "@field",
        "app|chat|terminal|editor|field|box|input|prompt|window|document|doc|file|browser|slack|cursor|codex|claude|console|form|textbox|search",
    ),
    (
        "@main",
        "main|master|develop|origin|staging|production|github",
    ),
    ("@place", "branch|repo|repository|remote"),
    (
        "@work",
        "change|changes|file|files|fix|fixes|code|work|branch|feature|refactor|update|updates|tests",
    ),
    (
        "@verb",
        "to|and|then|please|just|also|now|i|you|we|can|could|should|let's|don't|.|,",
    ),
];

/// Who paces, and where.
const WALKS: &str = "around|room|floor|hall|hallway|corridor|cage|forth|himself|herself|myself|yourself|themselves|tiger|lion|horse|dog|cat|bear|wolf|animal|runner|runners|race|marathon|lap|laps|walk|walks|coach|nervous|nervously|track|gym|breath|breathing|reader|readers|video|film|story";
const SKY: &str = "sky|telescope|telescopes|orbit|orbits|astronomer|astronomers|nasa|space|asteroid|asteroids|planet|planets|earth|sun|moon|star|stars|meteor|meteors|tail|halley's|visible|spacecraft|probe|bright|brighter|night|map|century";
const MONEY: &str = "pay|pays|paid|paying|payment|due|owe|owed|money|dollars|dollar|euros|euro|cost|costs|price|invoice|invoices|billing|subscription|client|clients|customer|customers|hour|hours|hourly|charge|charged|electricity|electric|gas|water|phone|restaurant|waiter|dinner|lunch|table|bank|insurance|tax|utility|hosting|amount|expensive|cheaper|monthly|month|order|orders|senate|senator|senators|congress|house|parliament|vote|votes|voted|law|lawmakers|republicans|democrats|president|veto|committee|amendment|mail|mailbox|letter|lawyer|lawyers";

const PAIRS: &[Pair] = &[
    Pair {
        heard: "bill",
        meant: "build",
        sure: &[
            "@the nightly|release|debug|app|failed|broken|last|latest|new|xcode? _ script|scripts|pipeline|artifact|artifacts|step|cache @end|is|was|are|were|for|fails|failed|does|doesn't|takes",
            "to|in|from|with|by @the _ script|scripts|pipeline|artifacts @end",
            "@the _ compiles|compiled",
            "ship|install|publish @the? new|latest|last? nightly|debug|release _",
            "xcode|cargo|gradle|incremental _ @end|failed|fails|is|takes|for|with|on",
            "to|and|then|please _ @the binary|installer|dmg|executable|frontend|backend|codebase",
        ],
        likely: &[
            "run|rerun|restart|trigger|break|breaks|broke @the nightly|release|debug|new|latest|last? _ @end|on|locally",
            "@the nightly|release|debug|new|latest|last? _ failed|fails|failing|broke|breaks|finishes|finished|crashed|crashes|succeeds|succeeded",
            "@the nightly|release|debug|new|latest|last? _ is|was broken|failing|green|red|passing|slow|running|stuck @end|on|for|in|since",
            "@the nightly|debug _ @end|has|for|with|from",
            "to|and|then|please|can|let's _ @the app|binary|extension|helper|component|package|plugin|library|prototype",
        ],
        unless: MONEY,
    },
    Pair {
        heard: "bills",
        meant: "builds",
        sure: &[
            "nightly|debug|xcode|cargo|gradle|incremental _ @end|fail|failed|are|take|for|on|with",
        ],
        likely: &[
            "@the? new|latest|last|old|release|both? _ fail|failed|broke|break|crash|crashed|pass|passed",
            "@the? new|latest|last|old|release? _ are|were broken|failing|green|red|passing|slow|slower|faster|stuck @end|on|for|in|since|than",
            "@the? new|latest|last|old|release? _ are|were too|very|really|so slow",
        ],
        unless: MONEY,
    },
    Pair {
        heard: "bush",
        meant: "push",
        sure: &[
            "git|get _ .|,|origin|again|and|to|force",
            "@verb _ @it to @the? @main|@place @end|branch",
            "@verb _ @the? @work|commit|commits to @the? @main|@place @end|branch",
            "@verb _ to @main @end",
        ],
        likely: &[],
        unless: "garden|tree|trees|berries|president|rose|plant|plants",
    },
    Pair {
        heard: "colonel",
        meant: "kernel",
        sure: &[
            "linux|unix|mach|jupyter _",
            "@the? _ panic|modules|extension|extensions|driver|drivers",
        ],
        likely: &["@the _ panics|panicked on|at|during|after|when boot|startup|wake|launch|login"],
        unless: "army|general|major|captain|soldiers|troops|military|regiment|officer|officers|war|game|movie",
    },
    Pair {
        heard: "comet",
        meant: "commit",
        sure: &[
            "git _",
            "push|pushed|pushing|revert|reverted|reverting|amend|amended|squash|squashed|rebase|rebased|cherry-pick|cherry-picked @the|last|latest last|latest|new|previous|first? _ @end|on|onto|from|that|i|we|you",
            "cherry pick|picked @the|last|latest last|latest|new|previous|first? _ @end|on|onto|from|that|i|we|you",
            "_ message|messages|hash|hashes|history",
            "_ ,? and|then then? push|merge|deploy|open",
            "@verb _ @it ,? @end|to|on|with",
            "@verb _ @the|all @the? @work",
            "@verb _ and|or push|merge",
            "_ to|on|onto @the? @main @end|branch",
            "_ to|on|onto @the @place @end|that|which|is|are",
        ],
        likely: &[
            "make|create|do a|one|another|separate separate|small|new|single? _ @end",
            "make|create|do a|one|another|separate separate|small|new|single? _ for each|every",
            "in|since|from|after|before|undo @the last|latest|previous _ @end|that|where|on",
            "@the last|latest|previous _ broke|breaks|fixed|fixes|added|adds|removed|removes",
        ],
        unless: SKY,
    },
    Pair {
        heard: "comets",
        meant: "commits",
        sure: &[
            "push|pushed|revert|reverted|squash|squashed|rebase|rebased|cherry-pick|cherry-picked @the? last|latest|new|#|two|three|four|five? #|two|three|four|five|few? _",
            "git|unpushed|unsigned|unmerged _",
            "_ ahead|behind",
            "_ to|on|onto|into @the? @main @end|branch",
            "_ to|on|onto|in|into @the @place @end|that|which|is|are",
        ],
        likely: &["@the last|latest|previous|new #|two|three|four|five|few? _"],
        unless: SKY,
    },
    Pair {
        heard: "depths",
        meant: "deps",
        sure: &[
            "install|reinstall|bump|bumped|pin @the? dev|outdated|missing? _ @end|to|with|for",
            "dev|npm|cargo|pnpm|outdated _",
        ],
        likely: &[
            "update|upgrade|updated|upgraded @the? _ @end",
            "update|upgrade|updated|upgraded @the _ in @the repo|project|package|app",
        ],
        unless: "ocean|sea|water|lake|pool|river|despair|winter|hell|deep|metres|meters|feet|scene|map|chart",
    },
    Pair {
        heard: "jit",
        meant: "git",
        sure: &[
            "run|do|then|and|type|a _ status",
            "_ push|pull|commit|rebase|stash|checkout|clone|fetch|diff|merge|blame|bisect|worktree",
        ],
        likely: &[],
        unless: "",
    },
    Pair {
        heard: "lock",
        meant: "log",
        sure: &[
            "_ file|files for @the? errors|error|crash|crashes|warning|warnings",
            "crash|debug|error|access _ file|files",
            "tail|grep @the _ file|files",
            "print|prints|printed|logged to|in|into @the _ file|files",
        ],
        likely: &[
            "look|looked|looking at|in|into|through @the _ file|files @end",
            "check|read|send|show|attach me? @the _ files @end",
        ],
        unless: "npm|yarn|pnpm|bun|cargo|poetry|gem|package|packages|dependency|dependencies|deps|install|reinstall|merge|conflict|conflicts|version|versions|regenerate|delete|deleted|remove|commit|committed|stale|process|pid|unlock|locked|mutex|door|key",
    },
    Pair {
        heard: "many",
        meant: "menu",
        sure: &[
            "the|a|my|your|our|this|mac|macos|top _ bar .|,|again|now|icon|icons|app|item|items|is|shows|looks|on|at|does|doesn't|should|disappears|disappeared",
            "the|a|this|that|first|last|each|every|new _ item .|,|is|does|doesn't|for|that|to|should",
        ],
        likely: &[],
        unless: "owner|owners|drinks|beer|town|pub",
    },
    Pair {
        heard: "pace",
        meant: "paste",
        sure: &[
            "copy|cut ,? and|then|or then? _ @it|@the|into|in|from|here|again|.|,",
            "copy|cut @it ,? and|then|or then? _",
            "copy|cut @the * *? ,? and|then|or then? _ it|them|into",
            "copy _ it|this|that|them|from|into|the",
            "@verb _ @it into|in|to @the? @field",
            "@verb _ @the? @text into|here",
            "@verb _ @the? @text in|to @the? @field",
            "@verb _ from @the? clipboard",
        ],
        likely: &[
            "to|and|then|please|just|can|can't|cannot|i|you _ @the @text .|,|again|and|here",
            "to|and|then|please|just|can|i|you _ @it here .|,|and|instead",
        ],
        unless: WALKS,
    },
    Pair {
        heard: "paced",
        meant: "pasted",
        sure: &[
            "copy|cut|copied ,? and|then then? i|it|he|she|they|we? _",
            "copy|cut|copied @it ,? and|then then? i|it|he|she|they|we? _",
            "copy|copied|cut @the * *? ,? and|then then? i|it|he|she|they|we? _ it|them|into",
            "_ @it into|in @the? @field",
            "_ @the? @text into|here",
            "_ @the? @text in|to @the? @field",
            "@text is|was|gets|got|were|are|be|been|being not|only|always|never? _ into|twice|here",
            "@text is|was|gets|got|were|are|be|been|being not|only|always|never? _ in @the? @field",
            "nothing|it|text gets|got|is|was|be _ into",
            "nothing gets|got _",
        ],
        likely: &[
            "@text is|was|gets|got|were|are|be|been not|only|always|never? _ @end",
            "i|you|just|already _ @the @text .|,|again|and",
        ],
        unless: WALKS,
    },
    Pair {
        heard: "paces",
        meant: "pastes",
        sure: &[
            "until|till|til it|onset _ @end|the|into|in",
            "until|till|til the app _ @end|the|into|in",
            "it|app|onset|shortcut|button _ @the? @text",
            "it|app|onset|shortcut|button _ it|them|that .|,|into|twice|again|in|to",
            "it|app|onset|shortcut|button just|only|always|never? _ into|in @the? @field",
            "copies|transcribes|records|cuts it|them|that? ,? and|then then? it? _",
            "copies|transcribes|records|cuts @the @text ,? and|then then? it? _ it|them|into",
            "seconds|milliseconds|long|time|while|second before|when it _ @end",
        ],
        likely: &[
            "it|app|onset just|only|always|never|still|finally _ @end",
            "it|app|onset just|only|always|never|still|finally? _ again|twice|correctly|properly|nothing|slowly|late",
        ],
        unless: WALKS,
    },
    Pair {
        heard: "pacing",
        meant: "pasting",
        sure: &[
            "copying|copy|cutting ,? and|or then? _",
            "copy _ .|,|it|this|that|them|from|into|the",
            "_ @it into|in @the? @field",
            "_ @the? @text into|here",
            "_ @the? @text in|to @the? @field",
            "_ from @the? clipboard",
        ],
        likely: &[],
        unless: WALKS,
    },
    Pair {
        heard: "passer",
        meant: "parser",
        sure: &["json|xml|yaml|toml|markdown|csv|html|css|date|command|argument _"],
        likely: &["@the _ @end|fails|failed|breaks|broke|crashes|crashed|returns|for|is|can't"],
        unless: "by|ball|football|soccer|quarterback|yards|touchdown|team|game|season|league|player|receiver|street",
    },
    Pair {
        heard: "rejects",
        meant: "regex",
        sure: &["a|this|that new|simple|single|better? _ .|,|for|to|that|which|pattern"],
        likely: &[],
        unless: "she|he|they|who|it",
    },
    Pair {
        heard: "root",
        meant: "route",
        sure: &[
            "a|another|new new|separate|second|api? _ for @the *? *? page|endpoint|screen|dashboard|webhook",
        ],
        likely: &[],
        unless: "",
    },
    Pair {
        heard: "roots",
        meant: "routes",
        sure: &["api|backend|express _"],
        likely: &["add|define|register|protect|test @the? new|missing|protected? _ @end|for|to|in"],
        unless: "tree|trees|plant|plants|family|teeth|tooth|hair|soil|garden",
    },
    Pair {
        heard: "toddle",
        meant: "toggle",
        sure: &[
            "_ button|buttons|switch",
            "to|and|then|please|.|you|we|i|can _ @the setting|switch|option|button|sidebar|panel|flag|mode|feature|menu",
            "setting|settings|switch|button|dark-mode|mode _",
        ],
        likely: &["@the _ @end|for|in|on|is|does|doesn't|should|button|switch"],
        unless: "child|children|baby|toddler|kid|kids",
    },
];

/// Whether `word` is written for a word of software now and then.
pub(super) fn may_be(word: &str) -> bool {
    pair(|heard| heard.len() == word.len() && heard.eq_ignore_ascii_case(word)).is_some()
}

/// The word of software meant at `at`, when the words beside it say so.
pub(super) fn meant(tokens: &[Token], at: usize, place: CodePlace) -> Option<&'static str> {
    let pair = pair(|heard| heard == tokens[at].text)?;
    let any = |patterns: &[&str]| patterns.iter().any(|pattern| fits(pattern, tokens, at));
    let (from, to) = super::sentence(tokens, at);
    let others = || {
        (from..to)
            .filter(|&other| other != at)
            .map(|other| tokens[other].text.as_str())
    };
    let about_software = || place != CodePlace::Prose || others().any(is_about_software);
    let says = any(pair.sure) || any(pair.likely) && about_software();
    (says && !others().any(|word| is(pair.unless, word))).then_some(pair.meant)
}

fn pair(is_heard: impl Fn(&str) -> bool) -> Option<&'static Pair> {
    PAIRS.iter().find(|pair| is_heard(pair.heard))
}

/// Whether the words around `at` are those of `pattern`.
fn fits(pattern: &str, tokens: &[Token], at: usize) -> bool {
    let Some((before, after)) = pattern.split_once('_') else {
        return false;
    };
    // A text starts and ends like a sentence.
    let word = |at: Option<usize>| {
        at.and_then(|at| tokens.get(at))
            .map_or(".", |token| token.text.as_str())
    };
    reads(before.split_whitespace().rev(), 1, &|away| {
        word(at.checked_sub(away))
    }) && reads(after.split_whitespace(), 1, &|away| word(Some(at + away)))
}

/// Whether the words from `away` on, going away from the word in question, are `slots`.
fn reads<'a>(
    mut slots: impl Iterator<Item = &'a str> + Clone,
    away: usize,
    word: &dyn Fn(usize) -> &'a str,
) -> bool {
    let Some(slot) = slots.next() else {
        return true;
    };
    let (slot, may_miss) = slot
        .strip_suffix('?')
        .map_or((slot, false), |slot| (slot, true));
    is(slot, word(away)) && reads(slots.clone(), away + 1, word)
        || may_miss && reads(slots, away, word)
}

fn is(slot: &str, word: &str) -> bool {
    slot.split('|').any(|one| match one {
        "*" => !matches!(word, "." | ","),
        _ if one.starts_with('@') => SETS
            .iter()
            .any(|(name, words)| *name == one && is(words, word)),
        _ => one == word,
    })
}
