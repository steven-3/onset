//! Filler "like" goes, "like" that means something stays, and a hesitation sound the speaker
//! talks about stays.

use inflect_text::remove_fillers;

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(input, expected)| {
            let got = remove_fillers(input).unwrap();
            (got != *expected).then(|| format!("{input:?}\n  want {expected:?}\n  got  {got:?}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn check_kept(texts: &[&str]) {
    check(&texts.iter().map(|text| (*text, *text)).collect::<Vec<_>>());
}

#[test]
fn filler_like_is_removed() {
    check(&[
        // Before the verb, alone or with another filler between.
        (
            "We're gonna like basically leave it open.",
            "We're gonna leave it open.",
        ),
        (
            "I'm gonna like, um, move the tests.",
            "I'm gonna move the tests.",
        ),
        (
            "We wanna like keep the old layout.",
            "We wanna keep the old layout.",
        ),
        (
            "You need to like figure out the port.",
            "You need to figure out the port.",
        ),
        (
            "Try to like open the page twice.",
            "Try to open the page twice.",
        ),
        (
            "You can like just delete those.",
            "You can just delete those.",
        ),
        ("I just like have to wait.", "I just have to wait."),
        (
            "It could like make the build slower.",
            "It could make the build slower.",
        ),
        // Between "as" and what it introduces.
        (
            "Treat that as like the main goal.",
            "Treat that as the main goal.",
        ),
        ("Save it as like a draft.", "Save it as a draft."),
        ("As like what does it return?", "As what does it return?"),
        // Before a verb form that "like" cannot take.
        (
            "For some users that's like could be hundreds of rows.",
            "For some users that's could be hundreds of rows.",
        ),
        (
            "A script that like can't fail.",
            "A script that can't fail.",
        ),
        ("It like doesn't load.", "It doesn't load."),
        (
            "I tried it, but it like keeps crashing.",
            "I tried it, but it keeps crashing.",
        ),
        // Before a stretch of time or a word of degree.
        ("It takes like, forever.", "It takes forever."),
        ("The sync took like forever.", "The sync took forever."),
        (
            "The job is taking like way too long.",
            "The job is taking way too long.",
        ),
        (
            "The new one should be like really small.",
            "The new one should be really small.",
        ),
        (
            "They're like super confused about it.",
            "They're super confused about it.",
        ),
        // Before a noun that something else already introduces.
        (
            "There's like a big function in the middle.",
            "There's a big function in the middle.",
        ),
        (
            "Is there like a setting for that?",
            "Is there a setting for that?",
        ),
        (
            "It failed with like a linker error.",
            "It failed with a linker error.",
        ),
        ("We have like a problem here.", "We have a problem here."),
        // After a joining word.
        (
            "It broke because like we never set it.",
            "It broke because we never set it.",
        ),
        ("Then like we can merge both.", "Then we can merge both."),
        (
            "I'm like trying to read the log.",
            "I'm trying to read the log.",
        ),
    ]);
}

#[test]
fn like_that_carries_meaning_is_kept() {
    check_kept(&[
        // The verb.
        "I like the second option.",
        "I would like basically the same layout.",
        "I'd like just the first page.",
        "We like really short names.",
        "An editor can like posts and comment.",
        "Users will like seeing their own photos.",
        "Allow people to like open issues.",
        "I want users to like the page.",
        "You're gonna like the new menu.",
        "You're gonna like really fast builds.",
        "I came to like push notifications.",
        "What you like can change over time.",
        "The ones I like won't fit.",
        "Do you like it?",
        "I like have-it-all plans.",
        "They can like photo albums too.",
        "We just like really simple tools.",
        "I want to like get requests as an idea.",
        // A comparison.
        "It looks like a bug.",
        "It looks like really old code.",
        "The spacing feels like the old one.",
        "It sounds like they moved it.",
        "Make it blue like the other page.",
        "It should work just like the other page.",
        "Do it like that one.",
        "It's like a map of the project.",
        "It was like the first version.",
        "It's like trying to read in the dark.",
        "This is nothing like the draft.",
        "Log in like a normal user.",
        "Turn it on like the lamp.",
        "Use it like a database.",
        "It's like so many other tools.",
        "Make it like it was before.",
        "Just like get requests, post requests need a token.",
        "But like this page, it should scroll.",
        "And like that, it was fixed.",
        "The page it came from like a ghost.",
        // Examples.
        "Add something like that.",
        "Tools like ripgrep are fast.",
        "Handle errors like timeouts.",
        "People like you can test it.",
        "Stuff like, the header and the footer.",
        // As someone said or did.
        "So like I said, keep the tests.",
        "And like you mentioned, it's slow.",
        "Then like we did last time, tag it.",
        // A number stays approximate.
        "It takes like 20 seconds.",
        "There's like three of them.",
        "It's like 900 lines.",
        // The word itself.
        "We should drop the word like, and the rest is fine.",
        "Remove like from the title.",
        "People say like too much.",
        "I keep saying like in every message.",
        "Replace the word like with such as.",
    ]);
}

#[test]
fn a_hesitation_that_is_talked_about_is_kept() {
    check(&[
        (
            "We should drop the word like, and by the same logic, um.",
            "We should drop the word like, and by the same logic um.",
        ),
        (
            "The filler list needs work. It misses the same idea as, um. Can you add it?",
            "The filler list needs work. It misses the same idea as um. Can you add it?",
        ),
        (
            "The filler list catches uh and hmm.",
            "The filler list catches uh and hmm.",
        ),
        (
            "I keep saying like and um in these messages.",
            "I keep saying like and um in these messages.",
        ),
        (
            "When people say like, it drops it, and it does the same for, uh.",
            "When people say like, it drops it, and it does the same for uh.",
        ),
        (
            "Cut filler words like, um, and uh.",
            "Cut filler words like um, and uh.",
        ),
    ]);
}

#[test]
fn a_hesitation_without_such_talk_still_goes() {
    check(&[
        (
            "I'm not sure about the header, um.",
            "I'm not sure about the header.",
        ),
        (
            "The left one works the same as, um.",
            "The left one works the same as.",
        ),
        (
            "I wanted to say thanks for, um.",
            "I wanted to say thanks for.",
        ),
        (
            "The word document is in the, um, shared folder.",
            "The word document is in the shared folder.",
        ),
        (
            "Change the word Submit to Send, um. Then ship it.",
            "Change the word Submit to Send. Then ship it.",
        ),
        (
            "Drop the word like, and then, um, fix the header.",
            "Drop the word like, and then fix the header.",
        ),
    ]);
}

#[test]
fn like_goes_when_what_stands_before_it_waits_for_what_follows() {
    check(&[
        (
            "I want you to make like some drawings.",
            "I want you to make some drawings.",
        ),
        (
            "She lost access to like the whole garage.",
            "She lost access to the whole garage.",
        ),
        (
            "It means that like if you leave, the lamp goes off.",
            "It means that if you leave, the lamp goes off.",
        ),
        (
            "You could like simplify the form.",
            "You could simplify the form.",
        ),
    ]);
    check_kept(&[
        "Tools I use like the saw are in the shed.",
        "It is a tool for you to use like a hammer.",
        "You can use it like a brush.",
        "We make changes like renaming files.",
        "I think like the customer does.",
        "He went on like nothing happened.",
        "I want them to like the design.",
        "I do like the photo.",
    ]);
}
