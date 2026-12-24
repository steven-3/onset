//! A dictated mail comes out as a mail. `fixtures/letters/cases.tsv` holds whole mails: the W
//! ones shaped the rules, the H ones were held out until they were done.

use inflect_core::Mode;
use inflect_text::{Formatting, OwnName, lay_out_letter, polish_with_rules};

/// The mail the rules make of `said`.
fn written(said: &str, to_mail: bool, formatting: Formatting) -> String {
    let rules = polish_with_rules(said, &Mode::professional(), &[], formatting).unwrap();
    lay_out_letter(&rules, to_mail, None)
}

fn mail(said: &str) -> String {
    written(said, true, Formatting::Plain)
}

/// `wrote` is `wanted`, with or without a paragraph at each "¦".
fn matches(wanted: &str, wrote: &str) -> bool {
    let mut rest = wrote;
    wanted.split('¦').enumerate().all(|(at, part)| {
        if at > 0 {
            rest = rest.trim_start();
        }
        let Some(tail) = rest.strip_prefix(part) else {
            return false;
        };
        rest = tail;
        true
    }) && rest.is_empty()
}

#[test]
fn dictated_mails_get_their_lines() {
    let mut wrong = String::new();
    let mut count = 0;
    let table = include_str!("../../../fixtures/letters/cases.tsv");
    for line in table
        .lines()
        .filter(|line| line.starts_with(['W', 'R', 'H']))
    {
        let cells: Vec<&str> = line.split('\t').collect();
        let [id, to, account, said, wanted] = cells[..] else {
            panic!("not five columns: {line}");
        };
        let named =
            OwnName::from_account(account).and_then(|name| name.put_right(said, to == "mail"));
        let said = named.as_deref().unwrap_or(said);
        let wrote = written(said, to == "mail", Formatting::Smart);
        let wanted = wanted.replace("\\n", "\n");
        count += 1;
        if !matches(&wanted, &wrote) {
            wrong.push_str(&format!("== {id}\n{wrote}\n-- wanted\n{wanted}\n\n"));
        }
        assert_eq!(
            lay_out_letter(&wrote, to == "mail", None),
            wrote,
            "{id} again"
        );
    }
    assert_eq!(count, 44);
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn a_greeting_is_read_as_people_say_it() {
    let body =
        "The van is back. It has new tires. You can take it on Friday. I left the keys inside.";
    for (greeting, line) in [
        ("Hi Dana, the", "Hi Dana,"),
        ("Hi Dana. The", "Hi Dana,"),
        ("Hi, Dana, the", "Hi Dana,"),
        ("Hey Will, the", "Hey Will,"),
        ("Hi Dana the", "Hi Dana,"),
        ("Hey there, the", "Hey there,"),
        ("Hello, the", "Hello,"),
        ("Hi again, Dana, the", "Hi again, Dana,"),
        ("Good morning, the", "Good morning,"),
        (
            "Good evening Mr. and Mrs. Lund, the",
            "Good evening Mr. and Mrs. Lund,",
        ),
        ("Hi Dana, Marcus, and Lee, the", "Hi Dana, Marcus, and Lee,"),
        ("Hi Dana and Marcus, the", "Hi Dana and Marcus,"),
        ("Hi team, the", "Hi team,"),
        ("Dear customer service, the", "Dear customer service,"),
        ("To whom it may concern, the", "To whom it may concern,"),
        ("Hi Mary Anne O'Neill, the", "Hi Mary Anne O'Neill,"),
        ("hey zorina, the", "Hey zorina,"),
    ] {
        let said = format!("{greeting}{}", &body[3..]);
        let wrote = mail(&said);
        assert_eq!(wrote.lines().next(), Some(line), "{said}");
    }
}

/// Nothing is taken for a greeting or a sign-off that is part of what is said.
#[test]
fn sentences_stay_sentences() {
    for said in [
        // The middle of a mail.
        "The van is back. It has new tires. You can take it on Friday. I left the keys inside.",
        "Hi Dana, the van is back. You can take it.",
        "That works for me. Thanks.",
        "Sounds good. Thanks, Dana.",
        "Which of the three is best?",
        "You are the best, Dana.",
        "Good morning is what they say here. It means hello. It is polite. Try it.",
        "Hello Dana wrote to me. She is late. She missed the bus. We should wait.",
    ] {
        let wrote = mail(said);
        assert!(!wrote.contains(",\n"), "{wrote}");
    }
    for said in [
        // Another app: only what is plainly a letter.
        "Hey Dana, can you look at this? It broke again. I tried it twice. It is still red.",
        "The van is back. Best, Robin.",
        "Hi Dana, the van is back. It has new tires. Thanks.",
    ] {
        let wrote = written(said, false, Formatting::Smart);
        assert!(!wrote.contains('\n'), "{wrote}");
    }
}

#[test]
fn a_sign_off_is_read_as_people_say_it() {
    for (said, lines) in [
        ("Best, Robin.", "Best,\nRobin"),
        ("Best Robin", "Best,\nRobin"),
        ("Best. Robin.", "Best,\nRobin"),
        ("best, Robin", "Best,\nRobin"),
        ("Best, Will.", "Best,\nWill"),
        ("Best regards, Robin Hale.", "Best regards,\nRobin Hale"),
        ("Thank you so much. Robin.", "Thank you so much,\nRobin"),
        (
            "All the best, Robin J. Hale.",
            "All the best,\nRobin J. Hale",
        ),
        (
            "Cheers, Robin Hale, Blue Harbor Bakery.",
            "Cheers,\nRobin Hale\nBlue Harbor Bakery",
        ),
        ("Love, Dana and Lee.", "Love,\nDana and Lee"),
        ("Best regards.", "Best regards,"),
        ("Many thanks, Mr. Keller.", "Many thanks,\nMr. Keller"),
        (
            "Best regards, Dr. Anna Berg.",
            "Best regards,\nDr. Anna Berg",
        ),
    ] {
        let wrote = mail(&format!(
            "Hi Marcus, the van is back. It has new tires. {said}"
        ));
        assert_eq!(
            wrote,
            format!("Hi Marcus,\n\nThe van is back. It has new tires.\n\n{lines}"),
            "{said}"
        );
    }
    // Said in one breath with the last sentence.
    assert_eq!(
        mail("Hi Marcus, the van is back, best, Robin."),
        "Hi Marcus,\n\nThe van is back.\n\nBest,\nRobin"
    );
}

/// "Best" and "Love" open names too. Only a pause or a comma tells the end of a mail from them.
#[test]
fn a_name_that_starts_like_a_sign_off_stays_whole() {
    for said in [
        "I picked up the new laptop yesterday at Best Buy.",
        "We booked two rooms at the Best Western.",
        "She wants to watch Love Actually.",
        "My favorite place to eat is Best Pizza.",
        "I went to the only store that had it, Best Buy.",
        "The new one is from Best Buy, Boston.",
        "We bought it at, uh, Best Buy.",
        "The bar is called Cheers, Boston.",
        "I just wanted to say Thank you, Lena.",
        "Where did we get the lamp? Best Buy.",
    ] {
        let wrote = mail(&format!("Hi Dana, {said}"));
        assert!(
            !wrote.contains(['\n']) || !wrote.contains(",\nB"),
            "{wrote}"
        );
        let end = said.rsplit_once(' ').unwrap().1;
        assert!(wrote.ends_with(&format!(" {end}")), "{wrote}");
        assert!(!mail(said).contains('\n'), "{said}");
    }
    for said in ["We start on Monday Best, Robin.", "It is dry. Best Mark."] {
        let wrote = mail(&format!("Hi Dana, {said}"));
        assert!(wrote.contains(".\n\nBest,\n"), "{wrote}");
    }
}

#[test]
fn a_sign_off_said_on_its_own_starts_with_its_first_line() {
    assert_eq!(mail("Best, Robin."), "Best,\nRobin");
    assert_eq!(
        mail("Hi Dana, thanks, Robin."),
        "Hi Dana,\n\nThanks,\nRobin"
    );
}

/// Without a pause after it, a name before a verb is who the sentence is about.
#[test]
fn a_greeting_leaves_the_subject_of_a_sentence_alone() {
    for said in [
        "Hi Dana and Marcus are coming on Friday. I will be there. The van is ready.",
        "Hi there are three things I need. The first is a van. The second is a driver.",
        "Hi there is a problem with the van. It is loud. We should call them.",
        "Hi Dana will be late today. She missed the bus. We should wait.",
        "Hi there isn't a key here. I looked twice. Can you call me?",
    ] {
        assert!(!mail(said).contains('\n'), "{}", mail(said));
    }
    for (said, line) in [
        ("Hi Dana are you coming on Friday?", "Hi Dana,"),
        ("Hi Dana can we meet on Friday?", "Hi Dana,"),
        ("Hi Dana is the van ready?", "Hi Dana,"),
        ("Hi there can you help me?", "Hi there,"),
        ("Hi all have a look at the plan.", "Hi all,"),
    ] {
        let wrote = mail(&format!("{said} I will be there. The van is loud."));
        assert_eq!(wrote.lines().next(), Some(line), "{wrote}");
    }
}

/// "Thanks, Dana" at the end of an answer thanks Dana, unless Dana writes it.
#[test]
fn thanks_with_the_name_of_who_writes_is_a_sign_off() {
    let said = "That works for me. Thanks, Dana.";
    let me = OwnName::from_account("Dana Hale");
    assert_eq!(lay_out_letter(said, true, None), said);
    assert_eq!(
        lay_out_letter(said, true, me.as_ref()),
        "That works for me.\n\nThanks,\nDana"
    );
}

#[test]
fn a_paragraph_that_was_asked_for_stays() {
    let said = "Hi Dana, new paragraph, the van is back. New paragraph. It has new tires.";
    let wrote = written(said, false, Formatting::Smart);
    assert_eq!(wrote, "Hi Dana,\n\nThe van is back.\n\nIt has new tires.");
}

/// A name under a mail needs no sign-off phrase, when it is not the name of who gets the mail.
#[test]
fn a_name_alone_at_the_end_is_who_writes() {
    let me = OwnName::from_account("Robin Hale");
    let signed = |end: &str| {
        let said = format!("Hi Marcus, the tiles are here. Two of them are broken. {end}");
        let rules = polish_with_rules(&said, &Mode::professional(), &[], Formatting::Smart);
        let mail = lay_out_letter(&rules.unwrap(), true, me.as_ref());
        mail.split_once("\n\n").unwrap().1.to_owned()
    };
    let body = "The tiles are here. Two of them are broken.";
    for (end, lines) in [
        ("See you then. Robin.", " See you then.\n\nRobin"),
        ("Thanks. Best, Robin.", " Thanks.\n\nBest,\nRobin"),
        (
            "Thanks so much for your help, Robin.",
            "\n\nThanks so much for your help,\nRobin",
        ),
        (
            "Best, Robin. P.S. The blue ones are nicer.",
            "\n\nBest,\nRobin\n\nP.S. The blue ones are nicer.",
        ),
        ("See you then, Marcus.", " See you then, Marcus."),
    ] {
        assert_eq!(signed(end), format!("{body}{lines}"), "{end}");
    }
}

/// A title is no end of a sentence, and closing marks belong to the sentence before them.
#[test]
fn a_paragraph_starts_only_where_a_sentence_does() {
    let wrote = mail(
        "Hi Dana, the roof is done. The bill is paid. The keys are at the desk. As for Mr. \
         Whitlock, he is happy. Dr. Sato wants to see it too. Let me know. Best, Robin.",
    );
    assert_eq!(
        wrote,
        "Hi Dana,\n\nThe roof is done. The bill is paid. The keys are at the desk.\n\nAs for \
         Mr. Whitlock, he is happy. Dr. Sato wants to see it too.\n\nLet me know.\n\nBest,\nRobin"
    );
}

#[test]
fn a_paragraph_does_not_start_after_an_abbreviation() {
    for named in [
        "The bus stops at St. James on Friday.",
        "The room is No. 12 on the left.",
        "The van leaves at 10 a.m. Eastern time.",
        "The order went to Hale Inc. Boston.",
        "It takes approx. Two hours.",
    ] {
        let wrote = mail(&format!(
            "Hi Dana, the plumber was here. The kitchen floor is dry. The garden looks good. \
             {named} Tell everyone."
        ));
        assert!(wrote.contains(named), "{wrote}");
    }
}

#[test]
fn a_mail_in_another_language_stays_as_it_was_said() {
    let said =
        "Hi Dana, der Wagen ist wieder da. Er hat neue Reifen. Du kannst ihn nehmen. Best, Robin.";
    assert!(!mail(said).contains('\n'));
}
