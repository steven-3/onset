use crate::table::Module;

use open_text::known_names::{
    is_about_software, is_word_of_a_name, leads_to_a_place, may_be_a_name, names_to_know,
    write_names,
};
use open_text::vocab::VocabMatcher;
use serde::{Deserialize, Serialize};

const APPS: &[&str] = &[
    "Ghostfox Nightly",
    "K9 Mailer (Beta)",
    "T3 Code (Nightly)",
    "Grok Bot",
    "Notes",
    "System Settings",
    "Zed",
    "Notion",
    "Slack",
    "Cursor",
    "Linear",
    "Q4 0202 0202",
    "Tuta 2 To 4",
    "Wrenbox - Dev [canary]",
    "Zoë",
    "",
    " - ",
    "Preview",
    "Phlox-Knit",
];

#[derive(Serialize, Deserialize)]
struct Said {
    text: String,
    apps: Vec<String>,
}

pub fn cases(module: &mut Module) {
    let words = |texts: Vec<String>| {
        texts.into_iter().flat_map(|text| {
            text.split(' ')
                .flat_map(|word| [word.to_uppercase(), word.to_owned()])
                .collect::<Vec<_>>()
        })
    };
    let some = module.some_texts(5_000);
    module.case("leads_to_a_place", words(some.clone()), |w| {
        leads_to_a_place(w)
    });
    module.case("is_word_of_a_name", words(some.clone()), |w| {
        is_word_of_a_name(w)
    });
    module.case("may_be_a_name", words(some.clone()), |w| may_be_a_name(w));
    module.case("is_about_software", words(some), |w| is_about_software(w));

    let mut random = module.random();
    let names: Vec<String> = module.some_texts(3_000);
    let mut apps = |n: usize| -> Vec<String> {
        (0..random.below(n))
            .map(|_| {
                if random.one_in(4) {
                    random.pick(&names).clone()
                } else {
                    (*random.pick(APPS)).to_owned()
                }
            })
            .collect()
    };
    let several: Vec<Vec<String>> = (0..5_000).map(|_| apps(8)).collect();
    // A few words of the lists beside each other: every way a name is heard, with what speaks for it.
    let short: Vec<String> = module
        .literals()
        .iter()
        .filter(|w| w.len() < 16)
        .cloned()
        .collect();
    let mut texts = module.texts();
    let mut random = module.random();
    texts.extend((0..60_000).map(|_| {
        let words: Vec<&str> = (0..2 + random.below(6))
            .map(|_| random.pick(&short).as_str())
            .collect();
        words.join(random.pick(&[" ", " ", " ", ". ", "\n"]))
    }));
    let mut said: Vec<Said> = Vec::new();
    for text in texts {
        let apps = if random.one_in(3) {
            random.pick(&several).clone()
        } else {
            Vec::new()
        };
        said.push(Said { text, apps });
    }
    module.case("names_to_know", several, |apps| names_to_know(apps));
    // With a vocabulary, see `text.vocab`.
    module.case("write_names", said, |said| {
        write_names(&said.text, &VocabMatcher::default().with_apps(&said.apps))
    });
}
