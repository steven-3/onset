//! Casual writes a dictation the way people text: the speaker's own words with the fillers out,
//! no full stops, commas, semicolons or colons between them, and each sentence starting in
//! lower case unless its first word keeps a capital for its own sake.

use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, polish_with_rules};

/// Each pair is what the recognizer wrote and what Casual writes, with the vocabulary below.
const TABLE: &[(&str, &str)] = &[
    // The owner's two examples.
    (
        "Hey, are you coming tonight? I think we should leave at 7.",
        "hey are you coming tonight? I think we should leave at 7",
    ),
    (
        "Um, yeah. That works for me, see you then.",
        "yeah that works for me see you then",
    ),
    // Fillers go exactly as Clean removes them.
    (
        "Uh, I'm running, like, ten minutes late.",
        "I'm running ten minutes late",
    ),
    (
        "So, um, I talked to Mom and she's fine with it.",
        "so I talked to Mom and she's fine with it",
    ),
    (
        "Hmm, I'm not sure. Let me check with Alex.",
        "I'm not sure let me check with Alex",
    ),
    ("You know, I think it's fine.", "I think it's fine"),
    ("I mean, it's whatever.", "it's whatever"),
    (
        "Like, I literally just got here.",
        "I literally just got here",
    ),
    // Filler-only dictations never come out empty in Clean, so Casual keeps them too; empty stays empty.
    ("Um, uh.", "um uh"),
    ("Um...", "um..."),
    ("", ""),
    ("   ", ""),
    // Full stops, commas, semicolons and colons between words go. Sentences join with a space.
    ("Sounds good.", "sounds good"),
    (
        "Okay, sounds good. Let me know when you land.",
        "okay sounds good let me know when you land",
    ),
    (
        "I bought eggs, milk, and bread.",
        "I bought eggs milk and bread",
    ),
    (
        "Here's the plan: we leave early; we come back late.",
        "here's the plan we leave early we come back late",
    ),
    ("Note to self: buy milk.", "note to self buy milk"),
    (
        "Just landed. Getting my bag now, I'll call you in 20.",
        "just landed getting my bag now I'll call you in 20",
    ),
    (
        "Can't talk right now, in a meeting. Call you after 3.",
        "can't talk right now in a meeting call you after 3",
    ),
    (
        "Thanks so much for the flowers, they're beautiful.",
        "thanks so much for the flowers they're beautiful",
    ),
    // Question marks and exclamation marks stay.
    (
        "Did you see the game last night? That last play was insane!",
        "did you see the game last night? that last play was insane!",
    ),
    (
        "Wait, which restaurant? The one on Main Street or the new one?",
        "wait which restaurant? the one on Main Street or the new one?",
    ),
    (
        "Happy birthday! Hope you have the best day.",
        "happy birthday! hope you have the best day",
    ),
    (
        "Running late, be there soon!",
        "running late be there soon!",
    ),
    ("Really?!", "really?!"),
    (
        "No, I don't think I can make it Saturday. Maybe Sunday?",
        "no I don't think I can make it Saturday maybe Sunday?",
    ),
    // Apostrophes stay, and "I" keeps its capital in every form.
    (
        "Don't worry, it's fine. We'll figure it out.",
        "don't worry it's fine we'll figure it out",
    ),
    (
        "I'm here. I've got the keys and I'll wait.",
        "I'm here I've got the keys and I'll wait",
    ),
    (
        "I'd love to, but I can't tonight.",
        "I'd love to but I can't tonight",
    ),
    (
        "I\u{2019}m on my way, don\u{2019}t wait.",
        "I\u{2019}m on my way don\u{2019}t wait",
    ),
    ("That's Sam's car.", "that's Sam's car"),
    // Punctuation that belongs to a token stays: money, decimals, times, thousands, percents.
    (
        "The total is $12.50, can you Venmo me?",
        "the total is $12.50 can you Venmo me?",
    ),
    ("Meet me at 7:30.", "meet me at 7:30"),
    ("It's 3.5 miles from here.", "it's 3.5 miles from here"),
    ("We sold 1,200 tickets.", "we sold 1,200 tickets"),
    ("Prices went up 15%.", "prices went up 15%"),
    ("The score was 3-2.", "the score was 3-2"),
    // URLs, email addresses, file names and hyphenated words.
    ("Check out example.com/menu.", "check out example.com/menu"),
    (
        "The link is https://onset.app/download.",
        "the link is https://onset.app/download",
    ),
    (
        "Email me at kim@example.com, thanks.",
        "email me at kim@example.com, thanks",
    ),
    ("I sent you notes.txt.", "I sent you notes.txt"),
    (
        "The Wi-Fi password is on the fridge.",
        "the Wi-Fi password is on the fridge",
    ),
    // Abbreviations keep their dots. Clean capitalises the word after one; Casual does not.
    ("Meet at 5 p.m. tomorrow.", "meet at 5 p.m. tomorrow"),
    (
        "I moved to the U.S. last year.",
        "I moved to the U.S. last year",
    ),
    ("Bring snacks, drinks, etc.", "bring snacks drinks etc."),
    (
        "Bring a jacket, e.g. the blue one.",
        "bring a jacket e.g. the blue one",
    ),
    // A title keeps its capital, and the name after it is inside the sentence.
    ("Dr. Patel said it's fine.", "Dr. Patel said it's fine"),
    ("I saw Dr. Patel today.", "I saw Dr. Patel today"),
    ("We drove to St. Louis.", "we drove to St. Louis"),
    ("Ask Prof. Lee about it.", "ask Prof. Lee about it"),
    // A word the recognizer capitalised inside a sentence keeps its capital at a sentence start.
    (
        "Sarah said hi. Tell Sarah I said hi back.",
        "Sarah said hi tell Sarah I said hi back",
    ),
    (
        "Friday works. See you Friday!",
        "Friday works see you Friday!",
    ),
    ("Sarah said hi.", "sarah said hi"),
    (
        "Can you ask Alex about Friday?",
        "can you ask Alex about Friday?",
    ),
    // Acronyms and words with a capital inside.
    (
        "NASA just posted the photos.",
        "NASA just posted the photos",
    ),
    (
        "OK, I'll send the PDF tonight.",
        "OK I'll send the PDF tonight",
    ),
    ("FYI, the meeting moved.", "FYI the meeting moved"),
    ("McDonald's for lunch?", "McDonald's for lunch?"),
    ("iPhone died, call me later.", "iPhone died call me later"),
    // Vocabulary terms keep their spelling.
    ("Note sector is down again.", "NoteSector is down again"),
    ("Onset is working now.", "Onset is working now"),
    ("Hugging Face is slow today.", "Hugging Face is slow today"),
    // Quotes, brackets and ellipses.
    ("She texted \"on my way.\"", "she texted \"on my way\""),
    ("I'll be there (probably).", "I'll be there (probably)"),
    (
        "I don't know... maybe tomorrow.",
        "I don't know... maybe tomorrow",
    ),
    ("Wait for it...", "wait for it..."),
    // English with a word from another language is English.
    (
        "I love the caf\u{e9}, see you there.",
        "I love the caf\u{e9} see you there",
    ),
    ("Hey, Jos\u{e9}!", "hey Jos\u{e9}!"),
    // Short replies.
    ("Cool.", "cool"),
    ("Yes.", "yes"),
    (
        "Lol, that's exactly what I was going to say.",
        "lol that's exactly what I was going to say",
    ),
    // A recognizer that wrote no punctuation.
    ("yeah sounds good", "yeah sounds good"),
    ("i think so", "I think so"),
    // A word with no letter loses its full stop too, and text that is only punctuation is
    // not emptied.
    ("That's hilarious \u{1f602}.", "that's hilarious \u{1f602}"),
    (".", "."),
    ("...", "..."),
    // A word that carries other symbols stays as Clean wrote it, case included: an emoticon, a
    // `:name:` code, a URL, a path, a file name, code. Only the full stop that ends its sentence
    // goes. Clean itself joins ":)" and ":wave:" to the word before.
    (
        "Visit https://r.co/go/:) for the surprise.",
        "visit https://r.co/go/:) for the surprise",
    ),
    (
        "Try https://example.org/wiki/Category: for me.",
        "try https://example.org/wiki/Category: for me",
    ),
    (
        "Can you just type C: and press enter?",
        "can you just type C: and press enter?",
    ),
    (
        "Can you paste foo(x, y); into the console?",
        "can you paste foo(x, y); into the console?",
    ),
    (
        "Use the smiley :) when you get home.",
        "use the smiley:) when you get home",
    ),
    ("Oops ;) I already told her!", "Oops;) I already told her!"),
    ("Add :wave: after my name.", "Add:wave: after my name"),
    ("Send :heart: to the group!", "Send:heart: to the group!"),
    (
        "Please use the token abc.def:ghi;xyz.",
        "please use the token abc.def:ghi; xyz",
    ),
    (
        "Report.pdf is different from report.pdf.",
        "Report.pdf is different from report.pdf",
    ),
    ("Run ls -l. Then call foo(x).", "run ls -l then call foo(x)"),
    // Initials and common abbreviations keep their dots, and the word after them is inside the
    // sentence.
    (
        "Ask J. R. Miller to hold the seats.",
        "ask J. R. Miller to hold the seats",
    ),
    (
        "I live at 42 Oak Ave. near the park.",
        "I live at 42 Oak Ave. near the park",
    ),
    ("Add 6 oz. of flour.", "add 6 oz. of flour"),
    ("Meet me at apt. 3B tonight.", "meet me at apt. 3B tonight"),
    ("Let's go with plan B.", "let's go with plan B"),
    // A list line and a sentence that opens with an emoji start in lower case too.
    (
        "Here's the list:\n- Shoes.\n- Hat.",
        "here's the list\n- shoes\n- hat",
    ),
    ("\u{1f6b2} Ride at six?", "\u{1f6b2} ride at six?"),
    // Text in another language comes out as Clean writes it: a German noun keeps its capital.
    ("Ich komme morgen. Bis dann!", "Ich komme morgen. Bis dann!"),
    ("Kuchen ist fertig.", "Kuchen ist fertig."),
    // A short message of greetings and thanks in another language.
    ("Hola, buenos amigos.", "Hola, buenos amigos."),
    (
        "Buenos dias, nos vemos pronto.",
        "Buenos dias, nos vemos pronto.",
    ),
    ("Merci beaucoup, bonne nuit.", "Merci beaucoup, bonne nuit."),
    ("Ciao, buona notte.", "Ciao, buona notte."),
    ("Gute Nacht, schlaf gut.", "Gute Nacht, schlaf gut."),
    // English that opens with one of those words is English.
    (
        "Hola, see you at the cafe at noon.",
        "hola see you at the cafe at noon",
    ),
    (
        "\u{bf}Vienes esta noche? Creo que s\u{ed}.",
        "\u{bf}Vienes esta noche? Creo que s\u{ed}.",
    ),
    (
        "Je suis en retard, d\u{e9}sol\u{e9}.",
        "Je suis en retard, d\u{e9}sol\u{e9}.",
    ),
    (
        "\u{4e86}\u{89e3}\u{3067}\u{3059}\u{3002}\u{307e}\u{305f}\u{660e}\u{65e5}\u{3002}",
        "\u{4e86}\u{89e3}\u{3067}\u{3059}\u{3002}\u{307e}\u{305f}\u{660e}\u{65e5}\u{3002}",
    ),
    (
        "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}. \u{41a}\u{430}\u{43a} \u{434}\u{435}\u{43b}\u{430}?",
        "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}. \u{41a}\u{430}\u{43a} \u{434}\u{435}\u{43b}\u{430}?",
    ),
];

/// With smart formatting on, a spoken list stays a list and a spoken number stays a number.
const SMART_TABLE: &[(&str, &str)] = &[
    (
        "Here's three things you should do. One, book the room. Two, send the invite. Three, order lunch.",
        "here's three things you should do\n1. book the room\n2. send the invite\n3. order lunch",
    ),
    ("It cost twenty five dollars.", "it cost $25"),
];

/// Phrases that people type as letters.
const SHORTHAND_TABLE: &[(&str, &str)] = &[
    ("What the fuck?", "wtf?"),
    ("What the fuck.", "wtf"),
    ("WHAT THE FUCK!", "wtf!"),
    (
        "Dude, what the fuck is he doing? I'm leaving.",
        "dude wtf is he doing? I'm leaving",
    ),
    (
        "I have no idea what the hell that was.",
        "I have no idea wth that was",
    ),
    ("Oh, my God, that's so good.", "omg that's so good"),
    ("Oh my god! What the fuck?", "omg! wtf?"),
    ("Shut the fuck up, no way.", "stfu no way"),
    (
        "She said \"what the fuck\" to him.",
        "she said \"wtf\" to him",
    ),
    // Not the phrase, or not all of it.
    ("What the fuck's going on?", "what the fuck's going on?"),
    ("Who the fuck is that?", "who the fuck is that?"),
    ("My god, that's late.", "my god that's late"),
    (
        "That's what. The hell with it.",
        "that's what the hell with it",
    ),
];

fn vocabulary() -> Vec<VocabEntry> {
    [
        ("NoteSector", "note sector"),
        ("Onset", "on set"),
        ("Hugging Face", "hugging phase"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (term, heard))| VocabEntry {
        id: VocabId::new(format!("v{i}")),
        term: (*term).to_owned(),
        heard_as: vec![(*heard).to_owned()],
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    })
    .collect()
}

fn casual(text: &str, formatting: Formatting) -> String {
    polish_with_rules(text, &Mode::casual(), &vocabulary(), formatting).unwrap()
}

fn clean(text: &str, formatting: Formatting) -> String {
    polish_with_rules(text, &Mode::clean(), &vocabulary(), formatting).unwrap()
}

/// Whether `casual` changes nothing in `clean` but what Casual may change: the whitespace and
/// the words stay, a word may lower the case of its first letter, and a word of letters,
/// digits, apostrophes and hyphens, a number or a dotted abbreviation may lose the full stops,
/// commas, semicolons and colons after it. Any other word may lose only a full stop that ends
/// its sentence: the last word of a line, or one before a capital. A colon or semicolon of an
/// emoticon such as ":)" never goes.
fn changes_only_what_casual_may(clean: &str, casual: &str) -> Result<(), String> {
    let gaps = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_whitespace())
            .filter(|gap| !gap.is_empty())
            .map(str::to_owned)
            .collect()
    };
    if gaps(clean) != gaps(casual) {
        return Err("the whitespace changed".to_owned());
    }
    let words: Vec<(&str, &str)> = clean
        .split_whitespace()
        .zip(casual.split_whitespace())
        .collect();
    let last_on_line: Vec<bool> = clean
        .lines()
        .flat_map(|line| {
            let n = line.split_whitespace().count();
            (1..=n).map(move |i| i == n)
        })
        .collect();
    if words.len() != clean.split_whitespace().count()
        || words.len() != casual.split_whitespace().count()
    {
        return Err("the number of words changed".to_owned());
    }
    for (i, &(from, to)) in words.iter().enumerate() {
        if from.to_lowercase() == to.to_lowercase() {
            continue;
        }
        let stop_ends_sentence = last_on_line[i]
            || words[i + 1]
                .0
                .chars()
                .find(|c| c.is_alphanumeric())
                .is_some_and(char::is_uppercase);
        if stop_ends_sentence
            && from.ends_with('.')
            && !from.ends_with("..")
            && from[..from.len() - 1].to_lowercase() == to.to_lowercase()
        {
            continue;
        }
        let end = from
            .char_indices()
            .rfind(|(_, c)| c.is_alphanumeric())
            .map_or(0, |(at, c)| at + c.len_utf8());
        let (head, tail) = from.split_at(end);
        let Some(rest) = to
            .get(..head.len())
            .filter(|start| start.to_lowercase() == head.to_lowercase())
            .map(|_| &to[head.len()..])
        else {
            return Err(format!("{from:?} became {to:?}"));
        };
        let mut kept = rest.chars().peekable();
        let mut dropped = Vec::new();
        let tail: Vec<char> = tail.chars().collect();
        for (i, c) in tail.iter().enumerate() {
            if kept.peek() == Some(c) {
                kept.next();
            } else if matches!(c, '.' | ',' | ';' | ':') {
                if matches!(c, ':' | ';') && matches!(tail.get(i + 1), Some('(' | ')')) {
                    return Err(format!("{from:?} lost its emoticon in {to:?}"));
                }
                dropped.push(*c);
            } else {
                return Err(format!("{from:?} became {to:?}"));
            }
        }
        if kept.next().is_some() {
            return Err(format!("{from:?} became {to:?}"));
        }
        let core = head.trim_start_matches([
            '"', '\u{201c}', '\'', '\u{2018}', '(', '[', '\u{bf}', '\u{a1}',
        ]);
        let ordinary = core
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}' | '-'))
            || core
                .trim_start_matches(['$', '\u{20ac}', '\u{a3}'])
                .trim_end_matches('%')
                .split(['.', ',', ':'])
                .all(|group| !group.is_empty() && group.chars().all(|c| c.is_ascii_digit()))
            || core.contains('.')
                && core.split('.').all(|group| {
                    (1..=2).contains(&group.chars().count())
                        && group.chars().all(char::is_alphabetic)
                });
        if !ordinary {
            return Err(format!("{from:?} lost {dropped:?} in {to:?}"));
        }
    }
    Ok(())
}

#[test]
fn casual_writes_the_way_people_text() {
    let mut wrong = Vec::new();
    for (input, expected) in TABLE {
        let got = casual(input, Formatting::Plain);
        if got != *expected {
            wrong.push(format!("{input:?}\n  want {expected:?}\n  got  {got:?}"));
        }
    }
    for (input, expected) in SHORTHAND_TABLE {
        assert_eq!(casual(input, Formatting::Plain), *expected, "{input:?}");
        assert_eq!(casual(input, Formatting::Smart), *expected, "{input:?}");
    }
    for (input, expected) in SMART_TABLE {
        let got = casual(input, Formatting::Smart);
        if got != *expected {
            wrong.push(format!(
                "smart {input:?}\n  want {expected:?}\n  got  {got:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `text` with its small number words as figures.
fn with_figures(text: &str) -> String {
    const NUMBERS: [&str; 10] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    text.split_inclusive(char::is_whitespace)
        .map(|word| {
            let end = word.find(|c: char| !c.is_alphabetic());
            let (core, rest) = word.split_at(end.unwrap_or(word.len()));
            match NUMBERS.iter().position(|n| core.eq_ignore_ascii_case(n)) {
                Some(value) => format!("{value}{rest}"),
                None => word.to_owned(),
            }
        })
        .collect()
}

/// The letters Casual writes for a phrase, as the phrase again.
fn in_full(text: &str) -> String {
    [
        ("wtf", "what the fuck"),
        ("wth", "what the hell"),
        ("stfu", "shut the fuck up"),
        ("omg", "oh my god"),
    ]
    .iter()
    .fold(text.to_owned(), |text, (letters, phrase)| {
        text.replace(letters, phrase)
    })
}

/// Words of tone, which Clean may cut and Casual keeps.
fn holds_tone(input: &str) -> bool {
    let input = input.to_lowercase();
    [
        "basically",
        "honestly",
        "right?",
        "yeah",
        "kind of",
        "sort of",
        "what i mean",
    ]
    .iter()
    .any(|word| input.contains(word))
}

/// The words of `clean` stand in `casual` in the same order.
fn holds_the_words_of(casual: &str, clean: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut said = words(casual).into_iter();
    words(clean)
        .iter()
        .all(|word| said.any(|other| other == *word))
}

/// No word is lost: Casual changes nothing in the Clean text but what it may, keeps the words of
/// tone Clean cuts, and is empty only when Clean is, on the table and on every input of the
/// fixture sets.
#[test]
fn casual_keeps_every_word_clean_keeps() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    let mut inputs: Vec<String> = TABLE.iter().map(|(input, _)| (*input).to_owned()).collect();
    for set in [
        "styles/casual.tsv",
        "styles/professional.tsv",
        "styles/prompt.tsv",
        "styles/review/casual.tsv",
        "styles/review/professional.tsv",
        "styles/review/prompt.tsv",
        "formatting/cases.tsv",
        "formatting/everyday.tsv",
        "formatting/probes.tsv",
    ] {
        let text = std::fs::read_to_string(format!("{root}/{set}")).unwrap();
        let mut lines = text.lines().filter(|line| !line.starts_with('#'));
        let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
        let column = header.iter().position(|name| *name == "input").unwrap();
        inputs.extend(lines.filter_map(|line| {
            line.split('\t')
                .nth(column)
                .map(|cell| cell.replace("\\n", "\n"))
        }));
    }
    assert!(inputs.len() > 400, "{} inputs", inputs.len());
    for input in &inputs {
        for formatting in [Formatting::Plain, Formatting::Smart] {
            // Casual writes more figures than Clean: "3 changes" for "three changes".
            let clean = in_full(&with_figures(&clean(input, formatting)));
            let casual = in_full(&with_figures(&casual(input, formatting)));
            if let Err(change) = changes_only_what_casual_may(&clean, &casual)
                && !(holds_tone(input) && holds_the_words_of(&casual, &clean))
            {
                panic!("{input:?}\n{clean:?}\n{casual:?}\n{change}");
            }
            assert_eq!(casual.is_empty(), clean.is_empty(), "{input:?}");
        }
    }
}
