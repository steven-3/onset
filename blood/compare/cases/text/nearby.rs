use crate::table::Module;
use crate::text_nearby_pick::screens;
use crate::text_vocab::other_spelling;
use crate::texts::{self, Random};

use inflect_core::ScreenText;
use open_text::known_names::names_to_know;
use open_text::nearby::{Nearby, names_to_hear};
use serde::{Deserialize, Serialize};

/// A window, names that are likely without it, and what was said into it.
#[derive(Serialize, Deserialize)]
struct Said {
    title: Option<String>,
    before: String,
    after: String,
    pieces: Vec<String>,
    names: Vec<String>,
    taught: Vec<String>,
    texts: Vec<String>,
}

impl Said {
    fn nearby(&self) -> Nearby {
        let screen = ScreenText {
            window_title: self.title.clone(),
            before_cursor: self.before.clone(),
            after_cursor: self.after.clone(),
            pieces: self.pieces.clone(),
            ..ScreenText::default()
        };
        Nearby::new(Some(&screen), &self.names)
    }

    fn put_right(&self) -> Vec<Option<String>> {
        let nearby = self.nearby();
        let taught = |word: &str| self.taught.iter().any(|t| t == word);
        self.texts
            .iter()
            .map(|text| nearby.put_right(text, taught))
            .collect()
    }
}

#[derive(Serialize)]
struct Shown {
    empty: bool,
    hints: Vec<String>,
    shown: Vec<String>,
    heard: Vec<String>,
}

const NAMES: &[&str] = &[
    "Vercel",
    "Kubernetes",
    "Opus 5.6",
    "opus 5.6",
    "Supabase",
    "GPT-6.3",
    "Quinn",
    "",
    "é",
    "T3 Code",
];

/// Windows with names and files made of ordinary words, which are said as those words.
fn joined(n: usize, random: &mut Random) -> Vec<Said> {
    let words: Vec<&str> = include_str!("../../../../crates/inflect-text/data/everyday_words.txt")
        .lines()
        .filter(|word| word.len() > 2 && word.bytes().all(|b| b.is_ascii_lowercase()))
        .collect();
    (0..n)
        .map(|_| {
            let mut pieces = Vec::new();
            let mut texts = Vec::new();
            for _ in 0..3 {
                let own: Vec<&str> = (0..2 + random.below(4))
                    .map(|_| *random.pick(&words))
                    .collect();
                let version = random.one_in(4).then(|| random.below(10));
                let (term, mut heard) = if random.one_in(3) {
                    // Each dot may be said.
                    let mut heard = own[0].to_owned();
                    for word in &own[1..] {
                        heard.push_str(if random.one_in(2) { " dot " } else { " " });
                        heard.push_str(word);
                    }
                    (own.join("."), heard)
                } else {
                    let own = &own[..own.len().min(3)];
                    let term = other_spelling(&own.concat(), random);
                    let first = term.chars().next().map(|c| c.to_ascii_uppercase());
                    let rest: String = term.chars().skip(1).collect();
                    let term: String = first.into_iter().chain(rest.chars()).collect();
                    (term, own.join(" "))
                };
                pieces.push(match version {
                    Some(n) => {
                        heard = format!("{heard} {n} point 5");
                        format!("{term} {n}.5")
                    }
                    None => term,
                });
                texts.push(format!("We saw {heard} at noon."));
            }
            Said {
                title: None,
                before: String::new(),
                after: String::new(),
                pieces,
                names: Vec::new(),
                taught: Vec::new(),
                texts,
            }
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut sentences = texts::literals("text.nearby.place");
    sentences.extend(texts::literals("text.nearby"));
    sentences.extend(texts::fixtures());
    let sentences = texts::with_changed_copies(sentences, 6_000, &mut random);
    let mut windows = screens(module, 9_060).into_iter();
    let mut said = |n: usize, many: usize| -> Vec<Said> {
        windows
            .by_ref()
            .take(n)
            .map(|pieces| {
                let nearby = Nearby::new(
                    Some(&ScreenText {
                        pieces: pieces.clone(),
                        ..ScreenText::default()
                    }),
                    &[],
                );
                let terms = nearby.hints();
                let texts = (0..many)
                    .map(|_| {
                        let text = random.pick(&sentences).clone();
                        if terms.is_empty() || random.one_in(4) {
                            return text;
                        }
                        // A word of the window as a recognizer hears it, somewhere in the text.
                        let term = random.pick(&terms).clone();
                        let term = match random.below(4) {
                            0 => term.to_lowercase(),
                            1 => term,
                            _ => other_spelling(&term, &mut random),
                        };
                        let words: Vec<&str> = text.split(' ').take(12).collect();
                        let at = random.below(words.len() + 1);
                        let (first, rest) = words.split_at(at);
                        format!("{} {term} {}", first.join(" "), rest.join(" "))
                    })
                    .collect();
                let mut names = |from: &[&str], n: usize| -> Vec<String> {
                    (0..random.below(n))
                        .map(|_| (*random.pick(from)).to_owned())
                        .collect()
                };
                let taught = names(NAMES, 4);
                let names = if names(NAMES, 3).is_empty() {
                    names_to_know::<&str>(&[])
                } else {
                    names(NAMES, 6)
                };
                Said {
                    title: random.one_in(2).then(|| random.pick(&sentences).clone()),
                    before: random.pick(&sentences).clone(),
                    after: String::new(),
                    pieces,
                    names,
                    taught,
                    texts,
                }
            })
            .collect()
    };
    module.case("put_right", said(6_000, 4), Said::put_right);
    module.case("new", said(3_000, 0), |said| {
        let nearby = said.nearby();
        Shown {
            empty: nearby.is_empty(),
            hints: nearby.hints(),
            shown: nearby.shown_words(),
            heard: names_to_hear(&said.taught, Some(&nearby)),
        }
    });
    // The time of these is that of 100 texts, with little of it for reading the window.
    module.case("texts_100", said(60, 100), Said::put_right);

    let every: Vec<String> = module.texts();
    let every: Vec<Vec<String>> = every.chunks(200).map(<[String]>::to_vec).collect();
    module.case("without_a_window", every, |texts| {
        let nearby = Nearby::without_a_window();
        texts
            .iter()
            .map(|text| nearby.put_right(text, |_| false))
            .collect::<Vec<_>>()
    });
    module.case(
        "ordinary_words",
        joined(4_000, &mut random),
        Said::put_right,
    );
    let taught: Vec<Vec<String>> = (0..2_000)
        .map(|_| {
            (0..random.below(90))
                .map(|_| random.pick(&sentences).chars().take(14).collect())
                .collect()
        })
        .collect();
    module.case("names_to_hear", taught, |taught| {
        names_to_hear(taught, None)
    });
}
