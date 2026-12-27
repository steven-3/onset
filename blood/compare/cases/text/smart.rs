use crate::table::Module;
use crate::text_smart_code::{Dictation, PLACES};
use crate::text_smart_numbers::asked;
use crate::texts::Random;
use crate::text_vocab::vocabulary_for;

use inflect_core::{CodePlace, VocabEntry};
use open_text::Formatting;
use open_text::smart::counts::Figures;
use open_text::smart::{command_line, for_text, repair, respell, shape, shape_for_model, write_code};
use open_text::vocab::VocabMatcher;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Tag {
    smart: bool,
    language: Option<String>,
}

fn name(formatting: Formatting) -> &'static str {
    match formatting {
        Formatting::Foreign => "foreign",
        Formatting::Plain => "plain",
        Formatting::Smart => "smart",
    }
}

fn formatting(name: &str) -> Formatting {
    match name {
        "Foreign" => Formatting::Foreign,
        "Plain" => Formatting::Plain,
        _ => Formatting::Smart,
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Asked {
    text: String,
    formatting: String,
    /// Which of the ways to write a number.
    figures: usize,
    end_items: bool,
    place: String,
}

impl Asked {
    fn place(&self) -> CodePlace {
        Dictation { text: String::new(), place: self.place.clone() }.place()
    }

    fn figures(&self) -> Figures {
        [Figures::Formal, Figures::Plain, Figures::Terse][self.figures]
    }
}

/// A text as the rules left it, and the names of those that changed it.
#[derive(Serialize)]
struct Shaped {
    text: String,
    spelled: Vec<String>,
    fired: Vec<&'static str>,
}

#[derive(Serialize, Deserialize)]
struct Own {
    text: String,
    place: String,
    entries: Vec<VocabEntry>,
}

/// Parts of dictations beside each other, each with something for another rule.
fn dictation(asked: &[String], random: &mut Random) -> String {
    const PARTS: &[&str] = &[
        "new line", ", new paragraph,", "quote it works unquote", "open paren it does close paren", "S E E K",
        "twenty twenty four", "one two three four five", "first milk second eggs third bread",
        "one, fix the page, two, send it, three, call Ann.", "bullet point milk bullet point eggs", "twenty five",
        "$14 50 cents", "two fifty five", "20 five", "3 hundred", "post hog", "clawed code", "push it to get hub",
        "config dot py", "git status", "dash dash force", "source slash main dot rs", "robin at example dot com",
        "push the comet to main", "we should cell the old laptops", "until it paces", "Step one, no wait, step one,",
        "Kubernetes, K U B E R N E T E S,", "the drizzle migration", "und wir gehen dann nach Hause", "der Punkt",
        "I think it is the best one of all", "please check it", "nineteen ninety", "point five percent", "npm run dev",
        "in the terminal", "um, like, you know", "two hundred and five users", "it's 3 30 pm", "five five five one two one two",
    ];
    let mut text = String::new();
    for _ in 0..1 + random.below(5) {
        let part = if random.one_in(5) { random.pick(asked).as_str() } else { random.pick(PARTS) };
        if !text.is_empty() {
            text.push_str(random.pick(&[" ", " ", " ", ", ", ". ", "\n"]));
        }
        text.push_str(part);
    }
    text
}

pub fn cases(module: &mut Module) {
    let tags = ["", "e", "en", "EN-us", "eng", "de", "é", "xé", "zh-Hans"];
    let tags = tags.iter().map(|tag| Some((*tag).to_owned()));
    let tags = tags.chain([None]).flat_map(|language| {
        [true, false].map(|smart| Tag {
            smart,
            language: language.clone(),
        })
    });
    module.case("for_language", tags, |tag| {
        name(Formatting::for_language(tag.smart, tag.language.as_deref()))
    });
    module.case("for_text", module.some_texts(2_000), |text| {
        [Formatting::Foreign, Formatting::Plain, Formatting::Smart]
            .map(|formatting| name(for_text(text, formatting)))
    });

    let words = asked(module);
    let mut random = module.random();
    let mut texts = module.texts();
    texts.extend((0..40_000).map(|_| dictation(&words, &mut random)));
    let asked: Vec<Asked> = texts
        .iter()
        .map(|text| Asked {
            text: text.clone(),
            formatting: (*random.mostly(&["Smart"], &["Plain", "Foreign"])).to_owned(),
            figures: random.below(3),
            end_items: random.one_in(2),
            place: (*random.pick(&PLACES)).to_owned(),
        })
        .collect();
    module.case("write_code", asked.iter().cloned(), |said| {
        write_code(&said.text, formatting(&said.formatting), said.place())
    });
    module.case("command_line", asked.iter().cloned(), |said| {
        command_line(&said.text, formatting(&said.formatting), said.place())
    });
    module.case("respell", asked.iter().cloned(), |said| {
        let mut fired = Vec::new();
        let found = respell(&said.text, formatting(&said.formatting), &mut fired);
        Shaped {
            text: found.text.into_owned(),
            spelled: found.spelled,
            fired,
        }
    });
    module.case("shape", asked.iter().cloned(), |said| {
        let mut fired = Vec::new();
        let text = shape(&said.text, formatting(&said.formatting), said.figures(), &mut fired).into_owned();
        Shaped { text, spelled: Vec::new(), fired }
    });
    module.case("shape_for_model", asked, |said| {
        shape_for_model(&said.text, formatting(&said.formatting), said.figures(), said.end_items).into_owned()
    });
    let own = |random: &mut Random, text: String| Own {
        entries: if random.one_in(3) { vocabulary_for(&text, random) } else { Vec::new() },
        text,
        place: (*random.pick(&PLACES)).to_owned(),
    };
    let said: Vec<Own> = texts.into_iter().map(|text| own(&mut random, text)).collect();
    module.case("repair", said, |said| {
        let place = Dictation { text: String::new(), place: said.place.clone() }.place();
        let mut fired = Vec::new();
        let text = repair(&said.text, &VocabMatcher::compile(&said.entries), place, &mut fired).into_owned();
        Shaped { text, spelled: Vec::new(), fired }
    });
}
