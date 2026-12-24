//! What an edit in the text field after a dictation teaches. Every sentence and name is made up.

use inflect_core::{FieldText, VocabEntry, VocabId, VocabSource};
use inflect_text::{
    CorrectionCandidate, Look, Noticed, VocabMatcher, Watched, forget, raise_capitals, said_again,
    spelled_out, take_back, teach, teach_asked,
};
use std::time::{Duration, Instant};

/// A field that holds `text`, with the cursor where `|` stands, or nowhere.
fn field(text: &str) -> FieldText {
    let at = text.find('|');
    let text = text.replacen('|', "", 1);
    FieldText {
        cursor: at.map(|at| text[..at].encode_utf16().count()),
        text,
        start: 0,
        at_end: true,
    }
}

/// The part of `whole` that a platform would read for `range`.
fn cut(whole: &FieldText, range: std::ops::Range<usize>) -> FieldText {
    let units: Vec<u16> = whole.text.encode_utf16().collect();
    let (start, end) = (range.start.min(units.len()), range.end.min(units.len()));
    FieldText {
        text: String::from_utf16_lossy(&units[start..end]),
        start,
        at_end: end == units.len(),
        cursor: whole.cursor,
    }
}

fn watch(inserted: &str, whole: &str) -> Watched {
    let whole = field(whole);
    let cursor = whole.cursor.unwrap_or(whole.text.encode_utf16().count());
    let range = Watched::first_range(inserted, cursor).expect("short enough");
    Watched::find(inserted, &cut(&whole, range)).expect("the insertion is there")
}

fn there(look: Look) -> Vec<(String, String)> {
    match look {
        Look::There(noticed) => pairs(noticed),
        Look::Gone(_) => panic!("the insertion was not found again"),
    }
}

fn gone(look: Look) -> Vec<(String, String)> {
    match look {
        Look::Gone(noticed) => pairs(noticed),
        Look::There(_) => panic!("the insertion is still there"),
    }
}

fn pairs(noticed: Vec<Noticed>) -> Vec<(String, String)> {
    noticed
        .into_iter()
        .map(|n| (n.correction.heard, n.correction.replacement))
        .collect()
}

fn pair(heard: &str, meant: &str) -> Vec<(String, String)> {
    vec![(heard.to_owned(), meant.to_owned())]
}

/// Everything from the paste to the vocabulary: the words that were learned, if any.
fn learned(inserted: &str, edited: &str) -> Option<(String, String)> {
    let mut watched = watch(inserted, inserted);
    let now = Instant::now();
    let after = field(edited);
    let mut found = Vec::new();
    for wait in [0, 4] {
        let after = cut(&after, watched.range());
        match watched.look(&after, now + Duration::from_secs(wait)) {
            Look::There(noticed) | Look::Gone(noticed) => found.extend(pairs(noticed)),
        }
    }
    assert!(found.len() <= 1, "{edited}: {found:?}");
    let (heard, meant) = found.pop()?;
    let mut entries = Vec::new();
    let correction = inflect_text::CorrectionCandidate {
        heard,
        replacement: meant,
    };
    let word = teach(&mut entries, &correction, inserted)?;
    Some((word.heard, word.term))
}

/// (what Onset wrote, what the user made of it, the pair that is learned)
const TAUGHT: &[(&str, &str, &str, &str)] = &[
    (
        "Please ask Katelyn about the invoice.",
        "Please ask Kaitlyn about the invoice.",
        "Katelyn",
        "Kaitlyn",
    ),
    (
        "Katelyn will bring the keys.",
        "Kaitlyn will bring the keys.",
        "Katelyn",
        "Kaitlyn",
    ),
    (
        "Send it to Katelyn.",
        "Send it to Kaitlyn.",
        "Katelyn",
        "Kaitlyn",
    ),
    (
        "Katelyn's report is late.",
        "Kaitlyn's report is late.",
        "Katelyn",
        "Kaitlyn",
    ),
    (
        "I read Katelyns report twice.",
        "I read Kaitlyn's report twice.",
        "Katelyn",
        "Kaitlyn",
    ),
    ("Katelyn", "Kaitlyn", "Katelyn", "Kaitlyn"),
    ("Thanks Katelyn", "Thanks Kaitlyn", "Katelyn", "Kaitlyn"),
    (
        "Can you tell Mark that lunch is ready?",
        "Can you tell Marc that lunch is ready?",
        "Mark",
        "Marc",
    ),
    (
        "I had coffee with Mark in the garden.",
        "I had coffee with Marc in the garden.",
        "Mark",
        "Marc",
    ),
    (
        "Mark said the paint is dry.",
        "Marc said the paint is dry.",
        "Mark",
        "Marc",
    ),
    (
        "We hired Steven for the kitchen.",
        "We hired Stephen for the kitchen.",
        "Steven",
        "Stephen",
    ),
    (
        "Then Shawn closed the door.",
        "Then Sean closed the door.",
        "Shawn",
        "Sean",
    ),
    (
        "Dinner with Pria is on Friday.",
        "Dinner with Priya is on Friday.",
        "Pria",
        "Priya",
    ),
    (
        "Dinner with prima is on Friday, ask prima.",
        "Dinner with prima is on Friday, ask Priya.",
        "prima",
        "Priya",
    ),
    (
        "Give the ladder to Jon after work.",
        "Give the ladder to John after work.",
        "Jon",
        "John",
    ),
    (
        "Did Muller send the drawings?",
        "Did Müller send the drawings?",
        "Muller",
        "Müller",
    ),
    (
        "The boat belongs to Ada Smyth now.",
        "The boat belongs to Ada Smith now.",
        "Smyth",
        "Smith",
    ),
    (
        "Ask cloud to refactor the parser.",
        "Ask Claude to refactor the parser.",
        "cloud",
        "Claude",
    ),
    (
        "Open note secret and check the errors.",
        "Open NoteSector and check the errors.",
        "note secret",
        "NoteSector",
    ),
    (
        "Deploy it on cube netties today.",
        "Deploy it on Kubernetes today.",
        "cube netties",
        "Kubernetes",
    ),
    (
        "Use rip grip to search the repo.",
        "Use ripgrep to search the repo.",
        "rip grip",
        "ripgrep",
    ),
    (
        "The logs are in notesector again.",
        "The logs are in NoteSector again.",
        "notesector",
        "NoteSector",
    ),
    (
        "Run kubectel on the server.",
        "Run kubectl on the server.",
        "kubectel",
        "kubectl",
    ),
    (
        "The code is on github already.",
        "The code is on GitHub already.",
        "github",
        "GitHub",
    ),
    (
        "Tell priya the room is free.",
        "Tell Priya the room is free.",
        "priya",
        "Priya",
    ),
];

/// (what Onset wrote, what the user made of it, why it teaches nothing)
const NOT_TAUGHT: &[(&str, &str, &str)] = &[
    (
        "Ask Dana about the keys.",
        "Ask Priya about the keys.",
        "another person",
    ),
    (
        "Lunch with Tim on Monday.",
        "Lunch with Tom on Monday.",
        "another person, one letter apart",
    ),
    (
        "Send it to Dan tonight.",
        "Send it to Dana tonight.",
        "another person, one letter more",
    ),
    (
        "Paul has the tickets.",
        "Paula has the tickets.",
        "another person",
    ),
    (
        "We asked Daniel to come.",
        "We asked Danielle to come.",
        "another person",
    ),
    (
        "Mike fixed the fence.",
        "Michael fixed the fence.",
        "a nickname written out",
    ),
    (
        "I saw Samuel at the lake.",
        "I saw Sam at the lake.",
        "a nickname",
    ),
    ("Kate made the soup.", "Katie made the soup.", "a nickname"),
    (
        "Call Robert before noon.",
        "Call Rob before noon.",
        "a nickname",
    ),
    (
        "We drove to the store.",
        "We drove to the shop.",
        "a synonym",
    ),
    (
        "That is a big garden.",
        "That is a large garden.",
        "a synonym",
    ),
    (
        "The cat is sleeping.",
        "The dog is sleeping.",
        "another word",
    ),
    (
        "We should ship it today.",
        "We should send it today.",
        "another word that sounds close",
    ),
    ("I walk to work.", "I walked to work.", "tense"),
    ("She writes a letter.", "She wrote a letter.", "tense"),
    (
        "They are painting the wall.",
        "They were painting the wall.",
        "tense",
    ),
    (
        "Bring the chair inside.",
        "Bring the chairs inside.",
        "plural",
    ),
    (
        "The Kestrels are parked outside.",
        "The Kestrel are parked outside.",
        "plural of a name",
    ),
    (
        "Put it over their desk.",
        "Put it over there desk.",
        "a word that sounds the same",
    ),
    (
        "It is better then before.",
        "It is better than before.",
        "grammar",
    ),
    (
        "Your going to love it.",
        "You're going to love it.",
        "grammar",
    ),
    (
        "The dog wagged it's tail.",
        "The dog wagged its tail.",
        "an apostrophe",
    ),
    (
        "I will meat you at noon.",
        "I will meet you at noon.",
        "a word that sounds the same",
    ),
    (
        "Did you recieve the parcel?",
        "Did you receive the parcel?",
        "a fixed typo",
    ),
    (
        "We definately need paint.",
        "We definitely need paint.",
        "a fixed typo",
    ),
    ("Take the red bucket.", "Take the bucket.", "a deleted word"),
    ("Take the bucket.", "Take the red bucket.", "an added word"),
    (
        "The soup is hot. Bring a spoon.",
        "The soup is hot.",
        "a deleted sentence",
    ),
    (
        "The soup is hot.",
        "The soup is hot. Bring a spoon.",
        "an added sentence",
    ),
    ("We need 5 ladders.", "We need 6 ladders.", "a number"),
    (
        "The train leaves at 6pm sharp.",
        "The train leaves at 7pm sharp.",
        "a number stuck to a word",
    ),
    (
        "Room B12 is free.",
        "Room B14 is free.",
        "a number in a code",
    ),
    (
        "It costs five dollars.",
        "It costs 5 dollars.",
        "a number in digits",
    ),
    ("See you on Monday.", "See you on Tuesday.", "another day"),
    (
        "The party is in June.",
        "The party is in July.",
        "another month",
    ),
    (
        "the build passed.",
        "The build passed.",
        "a capital at the start",
    ),
    (
        "The build passed.",
        "the build passed.",
        "a capital taken away",
    ),
    (
        "Thanks Kestrel team.",
        "thanks kestrel team.",
        "capitals taken away",
    ),
    (
        "We meet the president today.",
        "We meet the President today.",
        "a capital on an ordinary word",
    ),
    ("Do it now please.", "Do it NOW please.", "shouting"),
    (
        "Tell Kestrel to wait.",
        "Tell KESTREL to wait.",
        "shouting a name",
    ),
    ("Buy milk and eggs", "Buy milk and eggs.", "a full stop"),
    (
        "Buy milk, eggs, and bread.",
        "Buy milk, eggs and bread.",
        "a comma",
    ),
    ("She said it works.", "She said \"it works\".", "quotes"),
    (
        "I walk every day.",
        "I walk everyday.",
        "two words written as one",
    ),
    ("Send me an email.", "Send me an e-mail.", "a hyphen"),
    (
        "What a nice color.",
        "What a nice colour.",
        "British spelling",
    ),
    (
        "I am gonna paint it.",
        "I am going to paint it.",
        "written out",
    ),
    (
        "Ask them about the keys.",
        "Ask Tim about the keys.",
        "a name for a pronoun",
    ),
    (
        "Give it to her tomorrow.",
        "Give it to Harriet tomorrow.",
        "a name for a pronoun",
    ),
    (
        "Call dad before lunch.",
        "Call Dana before lunch.",
        "a name for another word",
    ),
    (
        "Ask my boss about it.",
        "Ask Denise about it.",
        "a name for a description",
    ),
    (
        "Ask Denise about it.",
        "Ask my boss about it.",
        "a description for a name",
    ),
    (
        "The code is on GitHub.",
        "The code is on GitLab.",
        "another product, one letter apart",
    ),
    (
        "We store it in Postgres.",
        "We store it in PostgreSQL.",
        "a longer name",
    ),
    (
        "Write it in Java first.",
        "Write it in JavaScript first.",
        "another product",
    ),
    (
        "Send my resume today.",
        "Send my résumé today.",
        "accents on an ordinary word",
    ),
    (
        "Please mark the date.",
        "Please Marc the date.",
        "an ordinary word where no name can be",
    ),
    (
        "What is your name?",
        "What is your Naim?",
        "an ordinary word where no name can be",
    ),
    (
        "We were on set until ten.",
        "We were Onset until ten.",
        "words people say anyway",
    ),
    (
        "Will is here.",
        "Wil is here.",
        "a word that holds sentences together",
    ),
    (
        "Der Termin ist am Montag und nicht heute.",
        "Der Termine ist am Montag und nicht heute.",
        "German writes all nouns with a capital",
    ),
    (
        "We went to the lake and swam until dark.",
        "Yesterday the kids built a raft from old doors.",
        "written anew",
    ),
    (
        "The meeting went well today.",
        "The meetign went well today.",
        "a new typo",
    ),
    (
        "Lets start with the roof.",
        "Let's start with the roof.",
        "an apostrophe",
    ),
    (
        "The bill came from Rose.",
        "The bill came from Ross.",
        "another person, one letter apart",
    ),
    ("Mary has the map.", "Maria has the map.", "another person"),
    (
        "Meet Jake at the gate.",
        "Meet Jack at the gate.",
        "another person",
    ),
];

#[test]
fn a_new_spelling_of_a_name_or_term_is_learned() {
    let mut missed = Vec::new();
    for (inserted, edited, heard, meant) in TAUGHT {
        let got = learned(inserted, edited);
        if got != Some(((*heard).to_owned(), (*meant).to_owned())) {
            missed.push(format!("{edited} -> {got:?}"));
        }
    }
    assert!(
        missed.is_empty(),
        "{} of {}:\n{}",
        missed.len(),
        TAUGHT.len(),
        missed.join("\n")
    );
}

#[test]
fn every_other_edit_teaches_nothing() {
    let mut wrong = Vec::new();
    for (inserted, edited, why) in NOT_TAUGHT {
        if let Some(got) = learned(inserted, edited) {
            wrong.push(format!("{why}: {edited} -> {got:?}"));
        }
    }
    assert!(NOT_TAUGHT.len() >= 60);
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        NOT_TAUGHT.len(),
        wrong.join("\n")
    );
}

const SAID: &str = "Please ask Katelyn about the keys.";

#[test]
fn text_typed_around_the_insertion_does_not_matter() {
    for (whole, edited) in [
        (
            "Hi there. Please ask Katelyn about the keys.|",
            "Hi there. Please ask Kaitlyn| about the keys. She has two.",
        ),
        (
            "Please ask Katelyn about the keys.| Bye.",
            "Good morning! Please ask Kaitlyn| about the keys. Bye.",
        ),
        (
            "One\nPlease ask Katelyn about the keys.|\nTwo",
            "One more line\nPlease ask Kaitlyn| about the keys.\nTwo and three",
        ),
        (
            "Please ask Katelyn about the keys.|",
            "Please ask Kaitlyn| about the keys. Please ask Dana about the car.",
        ),
    ] {
        let mut watched = watch(SAID, whole);
        let now = Instant::now();
        let after = field(edited);
        assert!(
            there(watched.look(&cut(&after, watched.range()), now)).is_empty(),
            "still typing"
        );
        assert!(watched.is_waiting());
        let later = now + Duration::from_secs(3);
        assert_eq!(
            there(watched.look(&cut(&after, watched.range()), later)),
            pair("Katelyn", "Kaitlyn"),
            "{edited}"
        );
        assert!(
            there(watched.look(&cut(&after, watched.range()), later)).is_empty(),
            "only once"
        );
        assert!(!watched.is_waiting());
    }
}

#[test]
fn an_insertion_far_down_a_long_field_is_followed_when_text_before_it_grows() {
    let before = "Many words stand before it here. ".repeat(40);
    let mut watched = watch(SAID, &format!("{before}{SAID}|"));
    let mut now = Instant::now();
    let mut typed = String::new();
    for letter in "Forty more letters come in at the very top. "
        .repeat(3)
        .chars()
    {
        typed.push(letter);
        let whole = field(&format!("{typed}|{before}{SAID}"));
        assert!(there(watched.look(&cut(&whole, watched.range()), now)).is_empty());
        now += Duration::from_millis(100);
    }
    let whole = field(&format!(
        "{typed}{before}{}|",
        SAID.replace("Katelyn", "Kaitlyn")
    ));
    assert_eq!(
        there(watched.look(&cut(&whole, watched.range()), now)),
        pair("Katelyn", "Kaitlyn")
    );
}

#[test]
fn a_word_counts_once_the_cursor_has_left_it() {
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    let now = Instant::now();
    let mut look = |text: &str| there(watched.look(&field(text), now));
    for typing in [
        "Please ask Katelyn| about the keys.",
        "Please ask Ka|telyn about the keys.",
        "Please ask Kai|telyn about the keys.",
        "Please ask Kait|elyn about the keys.",
        "Please ask Kait|lyn about the keys.",
        "Please ask Kaitlyn| about the keys.",
    ] {
        assert!(look(typing).is_empty(), "{typing}");
    }
    assert_eq!(
        look("Please ask Kaitlyn about the keys.|"),
        pair("Katelyn", "Kaitlyn")
    );
}

#[test]
fn a_word_somebody_goes_on_with_is_learned_as_it_ends_up() {
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    let now = Instant::now();
    let half = field("Please ask Kaitelyn| about the keys.");
    assert!(there(watched.look(&half, now)).is_empty());
    let Look::There(first) = watched.look(&half, now + Duration::from_secs(5)) else {
        panic!("still there");
    };
    assert!(!first[0].replaces_last);
    let whole = field("Please ask Kaitlyn about the keys.|");
    let Look::There(second) = watched.look(&whole, now + Duration::from_secs(6)) else {
        panic!("still there");
    };
    assert_eq!(second[0].correction.heard, "Katelyn");
    assert_eq!(second[0].correction.replacement, "Kaitlyn");
    assert!(second[0].replaces_last);
}

#[test]
fn a_message_that_is_sent_counts_as_it_was_last_seen() {
    let now = Instant::now();
    let empty = field("|");
    let fixed = field("Please ask Kaitlyn| about the keys.");

    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    watched.app_tells();
    assert!(there(watched.look(&fixed, now)).is_empty());
    let sent = watched.look(&empty, now + Duration::from_millis(400));
    assert_eq!(gone(sent), pair("Katelyn", "Kaitlyn"));

    // In an app that does not tell, letters may have come after the only look at it.
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    assert!(there(watched.look(&fixed, now)).is_empty());
    assert!(gone(watched.look(&empty, now + Duration::from_millis(400))).is_empty());
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    assert!(there(watched.look(&fixed, now)).is_empty());
    assert!(there(watched.look(&fixed, now + Duration::from_secs(1))).is_empty());
    let sent = watched.look(&empty, now + Duration::from_secs(2));
    assert_eq!(
        gone(sent),
        pair("Katelyn", "Kaitlyn"),
        "the same in two looks"
    );

    // Sent in the same moment: letters may be missing.
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    watched.app_tells();
    assert!(there(watched.look(&fixed, now)).is_empty());
    assert!(gone(watched.look(&empty, now + Duration::from_millis(40))).is_empty());

    // Another message in the same field is not the one that was dictated.
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    let other = field("Lunch at noon with Kaitlyn and the others?|");
    assert!(gone(watched.look(&other, now)).is_empty());
}

#[test]
fn a_field_the_user_leaves_counts_as_it_was_last_seen() {
    let now = Instant::now();
    let fixed = field("Please ask Kaitlyn| about the keys.");
    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    assert!(there(watched.look(&fixed, now)).is_empty());
    assert_eq!(pairs(watched.left()), pair("Katelyn", "Kaitlyn"));
    assert!(watched.left().is_empty(), "only once");

    let mut watched = watch(SAID, "Please ask Katelyn about the keys.|");
    assert!(there(watched.look(&fixed, now)).is_empty());
    assert!(
        watched.lost(now).is_empty(),
        "more may have been typed since"
    );
}

#[test]
fn a_single_name_alone_in_its_field_is_followed() {
    let now = Instant::now();
    let mut watched = watch("Katelyn", "Katelyn|");
    assert_eq!(
        there(watched.look(&field("Kaitlyn is late|"), now)),
        pair("Katelyn", "Kaitlyn")
    );
}

#[test]
fn two_corrections_in_one_text_are_both_learned() {
    let said = "Tell Katelyn that Steven has the ladder.";
    let mut watched = watch(said, said);
    let now = Instant::now();
    assert_eq!(
        there(watched.look(&field("Tell Kaitlyn that |Steven has the ladder."), now)),
        pair("Katelyn", "Kaitlyn")
    );
    assert_eq!(
        there(watched.look(&field("Tell Kaitlyn that Stephen has the ladder.|"), now)),
        pair("Steven", "Stephen")
    );
    assert_eq!(
        there(watched.look(&field("Tell Kaitlyn that Stephen has a big ladder.|"), now)),
        Vec::new()
    );
}

#[test]
fn an_insertion_is_found_only_where_it_is() {
    assert!(Watched::find(SAID, &field("Something else is here.|")).is_none());
    assert!(Watched::find(SAID, &field("|")).is_none());
    assert!(Watched::find("...", &field("...|")).is_none());
    assert!(
        Watched::first_range(&"word ".repeat(2_000), 10_000).is_none(),
        "too long to follow"
    );
    // Twice in the field: the one at the cursor is the new one.
    let mut watched = watch("Hi Katelyn", "Hi Katelyn and Hi Katelyn|");
    let first = field("Hi Kaitlyn and Hi Katelyn|");
    assert!(
        there(watched.look(&first, Instant::now())).is_empty(),
        "the older one is not ours"
    );
}

#[test]
fn what_was_read_never_shows_in_debug_output() {
    assert_eq!(
        format!("{:?}", field("Please ask Katelyn")),
        "FieldText(18 bytes)"
    );
}

fn taught(heard: &str, meant: &str, inserted: &str) -> Vec<VocabEntry> {
    let mut entries = Vec::new();
    let correction = inflect_text::CorrectionCandidate {
        heard: heard.to_owned(),
        replacement: meant.to_owned(),
    };
    teach(&mut entries, &correction, inserted).expect("learned");
    entries
}

#[test]
fn an_ordinary_word_becomes_the_name_only_where_a_name_stands() {
    let marc = taught("Mark", "Marc", "Can you tell Mark that lunch is ready?");
    assert_eq!(marc[0].in_names, ["Mark"]);
    let matcher = VocabMatcher::compile(&marc);
    for (said, written) in [
        ("I gave Mark the ladder.", "I gave Marc the ladder."),
        ("Please ask mark about it.", "Please ask Marc about it."),
        ("Hi Mark, the paint is dry.", "Hi Marc, the paint is dry."),
        ("Mark said it works.", "Marc said it works."),
        ("Mark is coming at five.", "Marc is coming at five."),
        (
            "Mark, can you bring the keys?",
            "Marc, can you bring the keys?",
        ),
        ("Mark's car is blue.", "Marc's car is blue."),
        ("Mark Olsen has the map.", "Marc Olsen has the map."),
        (
            "It rained. Then Priya and Mark left.",
            "It rained. Then Priya and Marc left.",
        ),
    ] {
        assert_eq!(matcher.apply(said), written);
    }
    for said in [
        "Please mark the date.",
        "Mark the date in your calendar.",
        "Mark my words.",
        "Hey mark my words, it will rain.",
        "The mark on the wall is gone.",
        "It left a mark. Mark it down.",
        "Put a question mark there.",
        "The marks are hard to see.",
        "We hit the mark, and then some.",
        "MARK ALL AS READ",
        "1. Mark the box",
    ] {
        assert_eq!(matcher.apply(said), said);
    }

    let reese = taught("rice", "Reese", "Ask rice for the recipe.");
    let matcher = VocabMatcher::compile(&reese);
    assert_eq!(matcher.apply("Did you ask rice?"), "Did you ask Reese?");
    for said in [
        "Rice is still cooking.",
        "Rice was never my favorite.",
        "We met rice farmers there.",
    ] {
        assert_eq!(matcher.apply(said), said);
    }

    let naim = taught("name", "Naim", "Please ask name about the keys.");
    let matcher = VocabMatcher::compile(&naim);
    for said in [
        "What is your name?",
        "Name and address, please.",
        "The name is wrong.",
        "Name is required.",
    ] {
        assert_eq!(matcher.apply(said), said);
    }
}

#[test]
fn a_name_that_is_a_word_itself_does_not_put_capitals_on_the_word() {
    let grace = taught("Greyce", "Grace", "We met Greyce at the lake.");
    assert_eq!(grace[0].in_names, ["Grace"]);
    let matcher = VocabMatcher::compile(&grace);
    assert_eq!(matcher.apply("Is Greyce here?"), "Is Grace here?");
    assert_eq!(
        matcher.apply("She moved with grace."),
        "She moved with grace."
    );
}

#[test]
fn a_learned_name_never_swallows_small_words() {
    let isa = taught("Issa", "Isa", "We met Issa at the lake.");
    let matcher = VocabMatcher::compile(&isa);
    assert_eq!(matcher.apply("This is a boat."), "This is a boat.");
    let dana = taught("Dayna", "Dana", "We met Dayna at the lake.");
    let matcher = VocabMatcher::compile(&dana);
    assert_eq!(matcher.apply("Tell Dan a story."), "Tell Dan a story.");
}

#[test]
fn a_word_the_user_typed_in_is_replaced_everywhere_as_before() {
    let mut entries = vec![entry("Marc", &["mark"])];
    let matcher = VocabMatcher::compile(&entries);
    assert_eq!(matcher.apply("Please mark it."), "Please Marc it.");
    // Learning adds to the entry the user made, with the same care as to a new one.
    entries[0].heard_as.clear();
    let correction = inflect_text::CorrectionCandidate {
        heard: "Mark".to_owned(),
        replacement: "Marc".to_owned(),
    };
    let word = teach(&mut entries, &correction, "Lunch with Mark is at noon.").expect("learned");
    assert!(!word.created);
    let matcher = VocabMatcher::compile(&entries);
    assert_eq!(matcher.apply("Please mark it."), "Please mark it.");
    assert_eq!(matcher.apply("I met Mark."), "I met Marc.");
    assert!(forget(&mut entries, &word));
    assert_eq!(
        entries,
        [entry("Marc", &[])],
        "the user's own entry stays as it was"
    );
}

fn entry(term: &str, heard_as: &[&str]) -> VocabEntry {
    VocabEntry {
        id: VocabId::new("mine"),
        term: term.to_owned(),
        heard_as: heard_as.iter().map(|s| (*s).to_owned()).collect(),
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }
}

#[test]
fn what_the_user_decided_in_vocabulary_stands() {
    let correction = inflect_text::CorrectionCandidate {
        heard: "Katelyn".to_owned(),
        replacement: "Kaitlyn".to_owned(),
    };
    let mut off = entry("Kaitlyn", &[]);
    off.enabled = false;
    for before in [
        vec![off],
        // Both spellings are people they know.
        vec![entry("Katelyn", &[])],
        // The other way round is learned already.
        vec![entry("Katelyn", &["Kaitlyn"])],
        vec![entry("Katelin", &["Katelyn"])],
        vec![entry("Kaitlyn", &["Katelyn"])],
    ] {
        let mut entries = before.clone();
        assert_eq!(teach(&mut entries, &correction, SAID), None);
        assert_eq!(entries, before);
    }
}

#[test]
fn undo_takes_out_what_was_added_and_nothing_else() {
    let correction = inflect_text::CorrectionCandidate {
        heard: "Katelyn".to_owned(),
        replacement: "Kaitlyn".to_owned(),
    };
    let mut entries = vec![entry("Onset", &["on set"])];
    let before = entries.clone();
    let word = teach(&mut entries, &correction, SAID).expect("learned");
    assert!(word.created);
    assert_eq!(entries.len(), 2);
    entries[1].hits = 3;
    assert!(forget(&mut entries, &word));
    assert_eq!(entries, before);
    assert!(!forget(&mut entries, &word), "only once");

    let word = teach(&mut entries, &correction, SAID).expect("learned");
    entries[1].heard_as.push("Kate Lynn".to_owned());
    assert!(forget(&mut entries, &word));
    assert_eq!(
        entries[1].heard_as,
        ["Kate Lynn"],
        "what the user added since stays"
    );
}

#[test]
fn the_table_of_edits_teaches_what_it_says() {
    let mut wrong = Vec::new();
    let rows = include_str!("data/edits.txt").lines();
    for row in rows.filter(|row| !row.is_empty() && !row.starts_with('#')) {
        let [before, after, expected] = row.split('|').collect::<Vec<_>>()[..] else {
            panic!("not a row: {row}");
        };
        let got = learned(before, after).map_or("-".to_owned(), |(h, m)| format!("{h}>{m}"));
        if got != expected {
            wrong.push(format!("{row}: {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Chromium leaves the breaks between paragraphs out of what it reads, so in Slack or Gmail the
/// insertion stands right against the line above and the one below.
#[test]
fn an_insertion_glued_to_the_paragraphs_around_it_is_followed() {
    let said = "Please ask Katelyn about the keys.";
    let first = "Katelyn will bring the keys.";
    let last = "I will ask Katelyn";
    for (before, inserted, behind, edited) in [
        ("Hi team,", said, "", "Please ask Kaitlyn about the keys."),
        (
            "First line",
            said,
            "Best wishes",
            "Please ask Kaitlyn about the keys.",
        ),
        (
            "",
            said,
            "Best wishes",
            "Please ask Kaitlyn about the keys.",
        ),
        ("Hi team,", first, "", "Kaitlyn will bring the keys."),
        (
            "First line",
            first,
            "Best wishes",
            "Kaitlyn will bring the keys.",
        ),
        ("Hi team,", last, "Best wishes", "I will ask Kaitlyn"),
    ] {
        let mut watched = watch(inserted, &format!("{before}{inserted}|{behind}"));
        let after = field(&format!("{before}{edited}{behind}"));
        let now = Instant::now();
        let mut found = there(watched.look(&cut(&after, watched.range()), now));
        let later = now + Duration::from_secs(4);
        found.extend(there(watched.look(&cut(&after, watched.range()), later)));
        assert_eq!(found, pair("Katelyn", "Kaitlyn"), "{before} {behind}");
    }
}

#[test]
fn text_typed_against_a_glued_insertion_teaches_nothing() {
    let inserted = "Please ask Katelyn about the keys.";
    let mut watched = watch(inserted, &format!("Hi team,{inserted}|Best wishes"));
    let now = Instant::now();
    for (wait, text) in [
        (0, "Hi teams,Please ask Katelyn about the keys.Best wishes"),
        (4, "Hi teams,Please ask Katelyn about the keys.Kind wishes"),
        (8, "Hi teams,Please ask Katelyn about the keys.Marta"),
    ] {
        let after = field(text);
        let look = watched.look(
            &cut(&after, watched.range()),
            now + Duration::from_secs(wait),
        );
        assert_eq!(there(look), [], "{text}");
    }
}

fn taught_from(first: &str, again: &str) -> Option<(String, String)> {
    said_again(first, again).map(|c| (c.heard, c.replacement))
}

#[test]
fn the_same_said_again_with_one_name_right_teaches_it() {
    for (first, again, heard, meant) in [
        (
            "Move the files to versel before lunch.",
            "Move the files to Vercel before lunch.",
            "versel",
            "Vercel",
        ),
        (
            "So can you run it with clawed code for me?",
            "Can you run it with Claude code for me",
            "clawed",
            "Claude",
        ),
        (
            "We render the video with hicks field today.",
            "We render the video with Higgsfield today.",
            "hicks field",
            "Higgsfield",
        ),
    ] {
        assert_eq!(
            taught_from(first, again),
            Some((heard.to_owned(), meant.to_owned())),
            "{again}"
        );
    }
    for (first, again, why) in [
        (
            "Please ask Katelyn about the keys.",
            "Please ask Kaitlyn about the keys.",
            "either may be right",
        ),
        (
            "Move the files to Vercel before lunch.",
            "Move the files to versel before lunch.",
            "worse",
        ),
        (
            "Please ask Dana about the keys.",
            "Please ask Priya about the keys.",
            "another person",
        ),
        (
            "Move the files to versel before lunch.",
            "Move the boxes to Vercel after lunch.",
            "another sentence",
        ),
        (
            "Take it to the garden.",
            "Take it to the garden.",
            "the same",
        ),
        ("The clawed thing", "Claude", "too short"),
        (
            "Is it the rock?",
            "Is it the Grok?",
            "nothing around it but small words",
        ),
        (
            "Please mark the date for lunch.",
            "Please Marc the date for lunch.",
            "a word that fits",
        ),
    ] {
        // The last one is refused when it is put into the vocabulary.
        let made =
            said_again(first, again).filter(|made| teach(&mut Vec::new(), made, first).is_some());
        assert!(
            made.is_none() || why == "a word that fits",
            "{why}: {made:?}"
        );
    }
}

#[test]
fn a_name_spelled_out_loud_is_a_correction_and_an_ordinary_word_is_none() {
    let pairs = |said: &str| -> Vec<(String, String)> {
        spelled_out(said)
            .into_iter()
            .map(|c| (c.heard, c.replacement))
            .collect()
    };
    assert_eq!(
        pairs("Ask Caitlin, K-A-I-T-L-Y-N, about it."),
        pair("Caitlin", "Kaitlyn")
    );
    assert!(pairs("Clear the cash, spelled C-A-C-H-E, first.").is_empty());
    assert!(pairs("Give me the keys.").is_empty());
}

fn learned_entry(term: &str, heard: &[&str]) -> VocabEntry {
    VocabEntry {
        id: VocabId::new(term),
        term: term.to_owned(),
        heard_as: heard.iter().map(|&w| w.to_owned()).collect(),
        source: VocabSource::Learned,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }
}

fn change(heard: &str, meant: &str) -> CorrectionCandidate {
    CorrectionCandidate {
        heard: heard.to_owned(),
        replacement: meant.to_owned(),
    }
}

#[test]
fn an_entry_in_small_letters_never_lowers_a_capital() {
    let mut entries = vec![learned_entry("claude", &["clawed"])];
    let apply = |entries: &[VocabEntry], text: &str| VocabMatcher::compile(entries).apply(text);
    for right in [
        "I asked Claude about it.",
        "Claude's plan is fine.",
        "CLAUDE is a file.",
    ] {
        assert_eq!(apply(&entries, right), right);
    }
    assert!(!raise_capitals(
        &mut entries,
        "Claude starts this one. ASK CLAUDE"
    ));
    assert!(raise_capitals(&mut entries, "I asked Claude about it."));
    assert_eq!(
        apply(&entries, "Ask clawed about it."),
        "Ask Claude about it."
    );

    // The same letters with other capitals change the entry that is there.
    let mut entries = vec![learned_entry("claude", &["clawed"])];
    let word = teach(
        &mut entries,
        &change("claude", "Claude"),
        "Ask claude about it.",
    )
    .unwrap();
    assert_eq!(
        (entries.len(), entries[0].term.as_str(), word.created),
        (1, "Claude", false)
    );
    // Somebody typed "npm" in, and means it.
    let mut npm = learned_entry("npm", &[]);
    npm.source = VocabSource::Manual;
    assert_eq!(apply(&[npm], "Run NPM again."), "Run npm again.");
}

#[test]
fn a_word_written_back_takes_the_entry_with_it() {
    let said = "Please ask Katelyn about the keys.";
    let mut entries = vec![learned_entry("Kaitlyn", &["Katelyn"])];
    let back = change("Kaitlyn", "Katelyn");
    assert_eq!(
        take_back(&mut entries, &back, said).as_deref(),
        Some("Kaitlyn")
    );
    assert!(entries.is_empty());

    // It loses only that one when it knows more.
    let mut entries = vec![learned_entry("Kaitlyn", &["Katelyn", "Caitlin"])];
    take_back(&mut entries, &back, said).unwrap();
    assert_eq!(entries[0].heard_as, ["Caitlin"]);

    // Another person is not what was said, and what the user typed in stays.
    let mut entries = vec![learned_entry("Kaitlyn", &["Katelyn"])];
    assert!(take_back(&mut entries, &change("Kaitlyn", "Priya"), said).is_none());
    entries[0].source = VocabSource::Manual;
    assert!(take_back(&mut entries, &back, said).is_none());
    assert_eq!(entries[0].heard_as, ["Katelyn"]);

    // One that was only written because it sounds alike is left alone from now on.
    let entries = vec![learned_entry("Kristofferson", &[])];
    let text = "I met Christopherson there.";
    assert_ne!(VocabMatcher::compile(&entries).apply(text), text);
    let left = [("Christopherson".to_owned(), "Kristofferson".to_owned())];
    assert_eq!(
        VocabMatcher::compile(&entries).leaving(left).apply(text),
        text
    );
}

#[test]
fn an_ordinary_word_is_the_name_again_where_it_was_one_and_nowhere_else() {
    let mut entries = Vec::new();
    let said = "Switch the model to rock four and try again.";
    teach(&mut entries, &change("rock", "Grok"), said).expect("learned");
    let apply = |entries: &[VocabEntry], text: &str| VocabMatcher::compile(entries).apply(text);
    assert_eq!(
        apply(&entries, "Is rock four faster?"),
        "Is Grok four faster?"
    );
    for text in [
        "The rock fell down.",
        "I like rock and jazz.",
        "We sat on a rock.",
    ] {
        assert_eq!(apply(&entries, text), text);
    }
    // Another place is learned in its turn.
    let said = "Open rock in the browser.";
    let word = teach(&mut entries, &change("rock", "Grok"), said).expect("another place");
    assert!(!word.created && entries.len() == 1);
    assert_eq!(
        apply(&entries, "Please open rock again."),
        "Please open Grok again."
    );

    // A word nobody says is the name nearly everywhere.
    let mut entries = Vec::new();
    let said = "Let's use clawed code to review this.";
    teach(&mut entries, &change("clawed", "Claude"), said).expect("learned");
    for (text, written) in [
        ("The clawed planner is new.", "The Claude planner is new."),
        (
            "I asked clawed and it worked.",
            "I asked Claude and it worked.",
        ),
        ("Open clawed's settings.", "Open Claude's settings."),
        ("The cat clawed the sofa.", "The cat clawed the sofa."),
        ("He clawed his way out.", "He clawed his way out."),
        (
            "They have clawed back the money.",
            "They have clawed back the money.",
        ),
    ] {
        assert_eq!(apply(&entries, text), written);
    }
}

/// "Fix a word" in History is kept also when its text does not show how it will help.
#[test]
fn a_word_somebody_fixes_on_purpose_is_kept_and_spoils_nothing() {
    let mut entries = Vec::new();
    let said = "The mark is on the wall.";
    let fix = change("mark", "Marc");
    assert!(teach_asked(&mut entries, &fix, said).is_some());
    let matcher = VocabMatcher::compile(&entries);
    assert_eq!(
        matcher.apply("Please mark the date."),
        "Please mark the date."
    );
    assert_eq!(
        matcher.apply("Can you ask mark about it?"),
        "Can you ask Marc about it?"
    );
}

/// Chromium reads a dictation of several paragraphs without the breaks between them.
#[test]
fn paragraphs_read_without_their_breaks_are_followed() {
    let said = "Hello there my friend.\n\nPlease ask Katelyn about the keys.\n\nSee you.";
    let glued = said.replace('\n', "");
    let mut watched = watch(said, &format!("{glued}|"));
    let now = Instant::now();
    let look = watched.look(&field(&glued.replace("Katelyn", "Kaitlyn|")), now);
    assert!(there(look).is_empty());
    let look = watched.look(&field("|"), now + Duration::from_secs(1));
    assert!(gone(look).is_empty(), "seen once, and not told");

    // The last word of a paragraph.
    let said = "Please ask Katelyn\nShe has the keys.";
    let mut watched = watch(said, "Please ask KatelynShe has the keys.|");
    let look = watched.look(&field("Please ask KaitlynShe has the keys.|"), now);
    assert_eq!(there(look), pair("Katelyn", "Kaitlyn"));
}
