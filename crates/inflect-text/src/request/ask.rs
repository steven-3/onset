//! What a model is asked about a prompt. The instructions are the same for every request, so a
//! model that keeps what it has read reads them once.

use super::Part;
use std::sync::LazyLock;

const RULES: &str = "\
You turn notes from a dictation into the prompt that the speaker would have typed to a coding \
assistant after thinking for a moment. A prompt has a first line and lines with the details. \
Write only the part that is asked for.\n\
The first line is one plain sentence of at most 12 words. It starts with a verb and names the \
main thing to do, to fix or to find out. It has no details, no reasons and no list.\n\
The lines each start with \"- \": one short line for every note, in the same order, as an \
instruction or a plain fact. Go through the notes one by one and leave none out. Keep every \
reason, condition, name, file, path, command and number, every \"not\", \"don't\", \"only\" and \
\"if\", and every \"I think\" and \"maybe\". Keep \"should\" and \"I want\", or write an \
instruction. Use the speaker's own words, but write them the way people type, not the way they \
talk. When the speaker corrects something, write only the corrected version.\n\
Never add a requirement, a heading or an answer.";

const CHAT: &str = "\
The chat window.\n\
It jumps to the top every time a new message comes in.\n\
That's really annoying when you're reading.\n\
It should stay where it is, and only if I'm already at the bottom it should scroll down.";

const REPORT: &str = "\
I've been looking at the report page and there's a couple of things.\n\
The table is too wide, on my 13 inch screen I have to scroll sideways, and nobody needs the ID column, so take that out.\n\
The totals should be at the top, not at the bottom, because people don't scroll.\n\
The filter, it forgets what I picked when I reload.\n\
It should remember that.\n\
We had that before in version 3, so maybe it's still in there somewhere.\n\
Don't bring back the old filter design.";

/// Which models get an example: those that write first lines too, the others, or both. Apple's
/// model does well with few, and reads the instructions again for every request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Leads,
    Others,
    Both,
}
use For::{Both, Leads, Others};

const EXAMPLES: &[(For, Part, &str, &str)] = &[
    (
        Others,
        Part::Whole,
        "Rename the helper file to dates.ts, and don't touch the imports in the old folder, because the old folder goes away next week anyway.",
        "Rename the helper file to dates.ts, but don't touch the imports in the old folder, because it goes away next week anyway.",
    ),
    (
        Both,
        Part::Whole,
        "I want the reminder mail to go out at 8.\n\
         No, at 9 in the morning.\n\
         It should have the name of the project in the subject.\n\
         I get like two of them, or not two, more like four of them every day, so there should only be one a day.\n\
         The text, I don't really have a problem with the text, leave that alone.",
        "Send the reminder mail at 9 in the morning.\n\
         - Put the name of the project in the subject.\n\
         - I get about four of them every day. Send only one a day.\n\
         - Leave the text alone.",
    ),
    (
        Leads,
        Part::Lines,
        "It jumps to the top every time a new message comes in.\n\
         That's really annoying when you're reading.\n\
         It should stay where it is, and only if I'm already at the bottom it should scroll down.",
        "- It jumps to the top every time a new message comes in. That's annoying when you're reading.\n\
         - Keep it where it is, and only scroll down if I'm already at the bottom.",
    ),
    (
        Leads,
        Part::Lead,
        CHAT,
        "Stop the chat window from jumping to the top when a new message comes in.",
    ),
    (
        Both,
        Part::Lines,
        "The table is too wide, on my 13 inch screen I have to scroll sideways, and nobody needs the ID column, so take that out.\n\
         The totals should be at the top, not at the bottom, because people don't scroll.",
        "- The table is too wide: on my 13 inch screen I have to scroll sideways. Take out the ID column, nobody needs it.\n\
         - Put the totals at the top, not at the bottom, because people don't scroll.",
    ),
    (
        Leads,
        Part::Lead,
        REPORT,
        "Fix the table, the totals and the filter on the report page.",
    ),
    (
        Others,
        Part::Lines,
        "We had that before in version 3, so maybe it's still in there somewhere.\n\
         Don't bring back the old filter design.",
        "- We had that before in version 3, so maybe it's still in there somewhere.\n\
         - Don't bring back the old filter design.",
    ),
    (
        Leads,
        Part::Lead,
        "The upload fails for one out of five people.\n\
         I don't want you to just raise the timeout.\n\
         Find out why it fails.\n\
         My guess is the proxy, but I'm not sure.",
        "Find out why the upload fails for one out of five people.",
    ),
    (
        Others,
        Part::Lines,
        "What I want is that it asks me before it overwrites a file.\n\
         It keeps opening the old folder, like the one from last week.",
        "- It should ask me before it overwrites a file.\n\
         - Don't keep opening the old folder, like the one from last week.",
    ),
    (
        Others,
        Part::Whole,
        "The chat window.\n\
         It jumps to the top every time a new message comes in.\n\
         That's really annoying when you're reading.\n\
         It should stay where it is, and only if I'm already at the bottom it should scroll down.\n\
         I think it's only since we changed the list, but I'm not sure.",
        "Stop the chat window from jumping to the top when a new message comes in.\n\
         - That's annoying when you're reading.\n\
         - Keep it where it is, and only scroll down if I'm already at the bottom.\n\
         - I think it started when we changed the list, but I'm not sure.",
    ),
];

static INSTRUCTIONS: LazyLock<[String; 2]> =
    LazyLock::new(|| [instructions(false), instructions(true)]);

fn instructions(leads: bool) -> String {
    let mut out = format!("{RULES}\n\nExamples:");
    for (who, part, notes, wrote) in EXAMPLES {
        if *who != Both && (*who == Leads) != leads {
            continue;
        }
        out.push('\n');
        out.push_str(&about(*part, notes));
        out.push('\n');
        out.push_str(wrote);
        out.push('\n');
    }
    out
}

/// The instructions for every request about a prompt, to a model that also writes first lines or
/// to one that does not.
pub fn prompt_instructions(leads: bool) -> &'static str {
    &INSTRUCTIONS[usize::from(leads)]
}

/// The request for one part of a prompt. No two parts of a dictation have the same.
pub(super) fn about(part: Part, notes: &str) -> String {
    let ask = match part {
        Part::Whole => "Write the whole prompt.",
        Part::Lines => "Write only the lines.",
        Part::Lead => "Write only the first line.",
    };
    format!("<transcript>\n{notes}\n</transcript>\n{ask}")
}

pub(super) fn is_item(line: &str) -> bool {
    item_text(line).len() < line.trim().len()
}

/// A line without its "- " or "2. ".
/// "A. We wait for legal", as a list by letters is written.
pub(super) fn is_lettered(line: &str) -> bool {
    let mut marks = line.chars();
    marks.next().is_some_and(|c| c.is_ascii_uppercase()) && marks.as_str().starts_with(". ")
}

pub(super) fn item_text(line: &str) -> &str {
    let line = line.trim();
    if let Some(rest) = ["- ", "* ", "• "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
    {
        return rest.trim();
    }
    if is_lettered(line) {
        return line[3..].trim();
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    match line[digits..].strip_prefix(['.', ')']) {
        Some(rest) if digits > 0 && rest.starts_with(' ') => rest.trim(),
        _ => line,
    }
}
