//! Product names the speech models write as ordinary words: "post hog", "clawed code". A pair is
//! changed only where the words that were written make no sense, or where the words around them
//! rule out the ordinary meaning.

use super::words::{Out, Word, split};

/// What must hold for a written pair to be the product.
#[derive(Clone, Copy)]
enum When {
    /// The words mean nothing else.
    Always,
    /// Two words of a command or of a place where code is ("type script into the box").
    Language,
    /// "Cloud code" may be code in a cloud.
    CodingTool,
    /// "Get hub" after a word that a place follows: "push it to get hub".
    Place,
}

const NAMES: &[(&str, &str, &str, When)] = &[
    ("chat", "gpt", "ChatGPT", When::Always),
    ("claud", "code", "Claude Code", When::Always),
    ("clawed", "code", "Claude Code", When::Always),
    ("cloud", "code", "Claude Code", When::CodingTool),
    ("get", "hub", "GitHub", When::Place),
    ("git", "hub", "GitHub", When::Always),
    ("java", "script", "JavaScript", When::Language),
    ("post", "hog", "PostHog", When::Always),
    ("type", "script", "TypeScript", When::Language),
];

pub(super) fn fix_names(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        let Some(name) = name_at(&words, i) else {
            out.word(&words[i]);
            i += 1;
            continue;
        };
        out.gap(words[i].gap);
        out.push(words[i].lead);
        out.push(name);
        out.push(words[i + 1].trail);
        changed = true;
        i += 2;
    }
    changed.then(|| out.finish())
}

fn name_at(words: &[Word<'_>], i: usize) -> Option<&'static str> {
    let (first, second) = (&words[i], words.get(i + 1)?);
    if !first.trail.is_empty() || !second.lead.is_empty() || second.starts_line() {
        return None;
    }
    let (_, _, name, when) = NAMES
        .iter()
        .find(|(a, b, ..)| first.is(a) && second.is(b))?;
    let before = i
        .checked_sub(1)
        .map(|p| &words[p])
        .filter(|w| !w.ends_clause() && !first.starts_line());
    let after = words.get(i + 2).filter(|_| !second.ends_clause());
    let fits = match when {
        When::Always => true,
        When::Language => {
            before.is_some_and(|w| w.is_any(BEFORE_A_LANGUAGE))
                || (before.is_some_and(|w| w.is("to"))
                    && words[..i - 1]
                        .iter()
                        .rev()
                        .take_while(|w| !w.ends_clause())
                        .any(|w| w.is_any(TURNS_INTO)))
                || after.is_some_and(|w| w.is_any(AFTER_A_LANGUAGE))
        }
        When::Place => before.is_some_and(|w| {
            w.is_any(&["on", "from", "in", "my", "our"])
                || (w.is("to") && i > 1 && !words[i - 2].is_any(BEFORE_AN_INFINITIVE))
        }),
        When::CodingTool => {
            before.is_some_and(|w| w.is_any(BEFORE_A_TOOL))
                && !after.is_some_and(|w| w.is_any(&["that", "which", "base", "review", "reviews"]))
                && words.iter().any(|w| w.is_any(CODING_WORDS))
                && !words.iter().any(|w| w.is_any(CLOUD_WORDS))
        }
    };
    fits.then_some(*name)
}

const BEFORE_A_LANGUAGE: &[&str] = &[
    "and", "in", "into", "of", "or", "our", "strict", "use", "uses", "using", "with",
];

/// Verbs that change what something is written in, so "to" after them leads to a language.
const TURNS_INTO: &[&str] = &[
    "change",
    "convert",
    "converted",
    "converting",
    "migrate",
    "migrated",
    "migrating",
    "move",
    "moved",
    "moving",
    "port",
    "ported",
    "porting",
    "rewrite",
    "switch",
    "switched",
    "switching",
];

/// Words before "to" and a verb: "I need to get hub caps", "I want you to type script tags".
const BEFORE_AN_INFINITIVE: &[&str] = &[
    "need", "needs", "want", "wants", "have", "has", "had", "going", "trying", "try", "like",
    "used", "you", "me", "us", "him", "her", "them", "how", "able", "about", "time",
];

const AFTER_A_LANGUAGE: &[&str] = &[
    "code", "compiler", "config", "error", "errors", "file", "files", "module", "modules",
    "project", "projects", "types", "version",
];

/// Words before a program one works in.
const BEFORE_A_TOOL: &[&str] = &[
    "and", "ask", "asked", "from", "in", "inside", "into", "launch", "like", "open", "or", "run",
    "tell", "through", "to", "told", "use", "using", "via", "with",
];

/// Words of someone who works with a coding agent.
const CODING_WORDS: &[&str] = &[
    "agent",
    "agents",
    "anthropic",
    "claude",
    "codex",
    "cursor",
    "haiku",
    "mcp",
    "opus",
    "prompt",
    "prompts",
    "repo",
    "session",
    "sessions",
    "skill",
    "skills",
    "sonnet",
    "subagent",
    "subagents",
    "terminal",
];

/// Words of someone who means a cloud.
const CLOUD_WORDS: &[&str] = &[
    "aws",
    "azure",
    "cluster",
    "deploy",
    "deployed",
    "gcp",
    "google",
    "infrastructure",
    "lambda",
    "server",
    "servers",
    "serverless",
];

#[cfg(test)]
mod tests {
    use super::fix_names;

    #[test]
    fn names_the_words_cannot_mean_anything_else() {
        for (said, wrote) in [
            (
                "Open the repo in clawed code.",
                "Open the repo in Claude Code.",
            ),
            (
                "Ask cloud code to start an agent.",
                "Ask Claude Code to start an agent.",
            ),
            (
                "Check post hog, then git hub.",
                "Check PostHog, then GitHub.",
            ),
            ("Paste it into chat GPT.", "Paste it into ChatGPT."),
            ("Rewrite it in type script.", "Rewrite it in TypeScript."),
            ("Push it to get hub.", "Push it to GitHub."),
        ] {
            assert_eq!(fix_names(said).as_deref(), Some(wrote));
        }
    }

    #[test]
    fn ordinary_words_stay() {
        for said in [
            "Type script tags into the box.",
            "Move the cloud code to another region.",
            "Our agent runs in cloud code on the server.",
            "Get hub caps for the car.",
            "The cat clawed the sofa.",
            "I read the post. Hog farms are loud.",
            "Post hoc tests are fine.",
            "They chat. GPT writes.",
        ] {
            assert_eq!(fix_names(said), None, "{said}");
        }
    }
}
