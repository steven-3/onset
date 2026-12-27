use crate::table::Module;
use crate::texts::Random;

use open_text::fillers::taken_back::without_what_was_taken_back;

/// What announces a correction, with the marks a recognizer may put around it.
const CUES: [&str; 44] = [
    ", no,",
    " no",
    ". No,",
    ", no",
    " no,",
    ", no wait,",
    " no wait",
    ". No wait,",
    ", wait,",
    ", oh wait,",
    ", sorry,",
    " sorry",
    ". Sorry,",
    ", I mean,",
    ", I mean",
    " I mean",
    ". I mean,",
    ". I meant",
    ", scratch that,",
    ". Scratch that.",
    ", scratch that.",
    ", delete that,",
    ". Delete that.",
    ". Never mind.",
    ", never mind,",
    ", make that",
    ", actually,",
    " actually",
    ". Actually,",
    ", or rather,",
    " or rather",
    ", or actually,",
    ", or no,",
    ", oops,",
    ", hold on,",
    ", correction,",
    ". Let me rephrase that.",
    ", let me say that again,",
    ", forget what I said,",
    ". Ignore the last part.",
    ", no, not",
    "? No,",
    "? Sorry,",
    ", yeah no,",
];

/// Things to swap: some of one kind, some that only look alike.
const THINGS: &[&str] = &[
    "Monday",
    "next Tuesday",
    "on Friday",
    "on Friday morning",
    "tomorrow",
    "tonight",
    "at three",
    "at 3:30 pm",
    "at half past two",
    "a quarter to five",
    "two",
    "three hundred and five",
    "two point one",
    "twenty dollars",
    "$40",
    "15%",
    "ten percent",
    "2,400 euros",
    "two hours",
    "three",
    "two eggs",
    "three bags of rice",
    "two bags",
    "March 3rd",
    "the 13th",
    "the twelfth",
    "May",
    "April",
    "January to April",
    "nine to five",
    "from ten to thirty seconds",
    "twenty seconds",
    "twice a day",
    "three times",
    "once",
    "Anna",
    "Ben",
    "Maria Lopez",
    "The Long Road",
    "lisbon",
    "porto",
    "blue",
    "green",
    "the red cable",
    "the blue cable",
    "left",
    "right",
    "the top left corner",
    "bottom right",
    "on the web",
    "in the kitchen",
    "in the hallway",
    "next to the shed",
    "in front of the shed",
    "behind the shed",
    "milk",
    "oat milk",
    "milk and butter",
    "a cup",
    "half a cup",
    "a full cup",
    "the search above the list",
    "the filter above the list",
    "config dot py",
    "server slash routes dot ts",
    "index dot ts",
    "src/main.rs",
    "anna at example dot com",
    "ben at example dot com",
    "dash dash hard",
    "dash dash soft",
    "platform two",
    "platform nine",
    "my left ear hurts",
    "my right ear",
    "three of the lamps work",
    "four of the lamps",
    "Friday or Saturday",
    "not Friday, Saturday or Sunday",
    "only on the client",
    "it",
    "free",
    "paid",
    "by default",
    "editors",
    "too long",
    "too boring",
    "for Friday",
    "for Monday",
    "to Hanna",
    "to Felix by Friday",
    "about the keys",
    "about the lamp",
    "until six",
    "until noon",
    "to the shed",
    "in a minute",
];

/// Words to say them with.
const FRAMES: &[&str] = &[
    "We meet {}",
    "Call me {}",
    "I'd say {}",
    "Put the lamp {}",
    "It costs {}",
    "Send it to {}",
    "Send the notes to Hanna {}",
    "The train leaves {}",
    "We painted the wall {}",
    "Buy {}",
    "She lives in {}",
    "Make the first row {}",
    "Move it to {}",
    "Show {}",
    "Is it {}",
    "They don't open {}",
    "I need {}",
    "The left shelf is {}",
    "If it rings {}",
    "Five people came {}",
    "You asked if it's {}",
    "Please ask {}",
    "{}",
    "It is {} on the desk",
    "Tell Jorge that it's {}",
    "Hide {} for now",
];

/// How the new version may start.
const LEADS: &[&str] = &[
    "",
    "",
    "",
    "",
    "it's ",
    "make it ",
    "let's say ",
    "let's make it ",
    "leave it ",
    "only ",
    "we meet ",
    "call me ",
    "send it to ",
    "it leaves ",
    "hide it ",
    "show it ",
    "ask ",
    "the ",
    "put it ",
    "not ",
    "tell him ",
    "better ",
    "buy ",
];

const ENDS: &[&str] = &[
    "",
    ".",
    ".",
    "?",
    " works best.",
    " and that's it.",
    " is out.",
    " too.",
    ", okay.",
    " instead",
    ". Then we go home.",
    " because it rains.",
    ", no wait, Thursday.",
    " and Carla.",
    " people came.",
];

/// Words that make something else of a cue when they stand beside it.
const BESIDE: &[&str] = &[
    "about",
    "for",
    "to",
    "that",
    "if",
    "but",
    "i'm",
    "you",
    "it",
    "one",
    "matter",
    "more",
    "way",
    "rush",
    "problem",
    "thanks",
    "until",
    "a",
    "and",
    "here",
    "while",
    "what",
    "is",
    "why",
    "at the",
    "two minutes",
    "well",
    "better",
    "rather",
    "or",
    "oh",
    "just",
    "yes",
    "said",
    "like",
    "the",
    "should",
    "we",
    "which",
];

/// Two sentences or phrases with a cue between, of the parts above.
fn made(random: &mut Random) -> String {
    let frame = *random.pick(FRAMES);
    let mut text = frame.replace("{}", random.pick(THINGS));
    if random.one_in(4) {
        text = format!("{text} {}", random.pick(THINGS));
    }
    if random.one_in(12) {
        text = format!("{text} {}", random.pick(BESIDE));
    }
    text.push_str(random.pick(&CUES));
    text.push(' ');
    if random.one_in(8) {
        text.push_str(random.pick(BESIDE));
        text.push(' ');
    }
    if random.one_in(5) {
        // All of it once more, with another word.
        text.push_str(&frame.replace("{}", random.pick(THINGS)));
    } else {
        text.push_str(random.pick(LEADS));
        text.push_str(random.pick(THINGS));
    }
    text.push_str(random.pick(ENDS));
    if random.one_in(4) {
        text = text.replace(['.', ',', '?'], "").to_lowercase();
    }
    if random.one_in(6) {
        // The recording ends in the middle of it.
        let spaces: Vec<usize> = text.match_indices(' ').map(|(at, _)| at).collect();
        text.truncate(*random.pick(&spaces));
    }
    text
}

/// A dictation with a cue in it, and some words of it said again after the cue.
fn cued(random: &mut Random, texts: &[String]) -> Option<String> {
    let text = random.pick(texts);
    let words: Vec<&str> = text.split(' ').collect();
    if words.len() > 60 {
        return None;
    }
    let at = random.below(words.len() + 1);
    let from = at.saturating_sub(random.below(6));
    let mut after: Vec<&str> = if random.one_in(2) {
        words[from..at].to_vec()
    } else {
        Vec::new()
    };
    if !after.is_empty() && random.one_in(2) {
        let n = random.below(after.len());
        after[n] = random.pick(THINGS);
    }
    after.extend(&words[at..]);
    Some(format!(
        "{}{} {}",
        words[..at].join(" ").trim_end_matches([',', '.']),
        random.pick(&CUES),
        after.join(" ")
    ))
}

pub fn cases(module: &mut Module) {
    let mut texts = crate::text_fillers::dictations(module, 20_000);
    texts.push("She lives in lisbon i mean porto and".to_owned());
    let mut random = module.random();
    texts.extend((0..200_000).map(|_| made(&mut random)));
    let said = crate::text_fillers::tested();
    texts.extend((0..80_000).filter_map(|_| cued(&mut random, &said)));
    module.case("without_what_was_taken_back", texts, |text| {
        without_what_was_taken_back(text).into_owned()
    });
}
