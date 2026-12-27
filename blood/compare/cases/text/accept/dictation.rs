use crate::table::Module;
use crate::text_accept::{Edit, edited, edits, test_texts};
use crate::text_accept_cuts::{seen, talked};
use crate::texts::Random;

use open_text::{dictation_model_may_help, edit_from_dictation_model};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Dictated {
    rules: String,
    wrote: String,
    names: Vec<String>,
}

/// What somebody said and how a model writes it.
const WAYS: &[(&str, &str)] = &[
    ("at 7 30", "at 7:30"), ("at seven thirty", "at 7:30"), ("7 30 pm", "7:30 pm"), ("four oh five tomorrow", "4:05 tomorrow"),
    ("the bill came to 7 30", "the bill came to 7:30"), ("9 15 to 10 45 am", "9:15 to 10:45 am"), ("a hundred", "100"), ("forty two", "42"),
    ("twenty", "20"), ("5", "five"), ("the third", "the 3rd"), ("3rd", "third"), ("20 dollars", "$20"), ("ten percent", "10%"), ("€5", "5 euros"),
    ("two thousand", "2,000"), ("gonna", "going to"), ("it's", "it is"), ("cannot", "can not"), ("cause", "because"), ("make file", "Makefile"),
    ("docker file", "Dockerfile"), ("hard coded", "hard-coded"), ("some times", "sometimes"), ("may be", "maybe"), ("a part", "apart"),
    ("orders at lindenbake dot io", "orders@lindenbake.io"), ("orders at lindenbake.io", "orders@lindenbake.io"), ("well known", "well-known"),
    ("on Monday, no wait, on Tuesday", "on Tuesday"), ("15 seconds, actually make it 20", "20 seconds"), ("Rosa, sorry, Karl", "Karl"),
    ("the red one, no, the blue one", "the blue one"), ("at 9, sorry, starting at 10", "starting at 10"), ("Monday, or rather Friday", "Friday"),
    ("two cups, I mean three cups", "three cups"), ("in May, no, in June", "in June"), ("Anna, no, Bob and Carla", "Bob and Carla"),
    ("Monday, no, I mean it was to be the a Tuesday.", "Tuesday."), ("the tent, no. The cabin, yes", "the cabin, yes"), ("no, wait at the mill", "wait at the mill"), ("not five, actually six", "six"),
    ("I keep, I keep", "I keep"), ("could you, could someone", "could someone"), ("the baker just, they just", "the baker just"),
    ("like an hour", "an hour"), ("and he goes well I never", "and he goes well. I never"), ("I don't know, Leo", "I don't know Leo"),
    ("actually read it", "actually, read it"), ("no dogs", "no, dogs"), ("&& ", "and"), ("  ", " "), ("—", ","), ("\"stay here\"", "stay here"),
    ("Joe Nah", "Jonah"), ("Jonas", "Jonah"), ("cooper netties", "Kubernetes"), ("Lee Ah", "Lia"), ("useTheme", "Usetheme"), ("The", "the"),
];

/// Texts with things in them that a model for dictation writes another way.
fn dictated(module: &Module, n: usize) -> Vec<Edit> {
    let mut random = module.random();
    let long: Vec<String> = test_texts().into_iter().filter(|text| text.contains(' ') && text.len() < 1_200).collect();
    let mut all = Vec::new();
    for _ in 0..n {
        let from = random.pick(&long).clone();
        let words: Vec<&str> = from.split(' ').collect();
        let (mut raw, mut wrote): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
        let every = words.len().clamp(3, 15);
        for word in &words {
            if random.one_in(every) {
                let (said, written) = random.pick(WAYS);
                raw.push(said);
                wrote.push(if random.one_in(10) { said } else { written });
            }
            raw.push(word);
            if !random.one_in(60) {
                wrote.push(word);
            }
        }
        let mut wrote = wrote.join(" ");
        if random.one_in(4) {
            wrote = edited(&wrote, 1, &mut random);
        }
        all.push(Edit { raw: raw.join(" "), wrote });
    }
    all
}

fn names(wrote: &str, random: &mut Random) -> Vec<String> {
    let words: Vec<&str> = wrote.split(' ').collect();
    let mut names = vec!["Jonah".to_owned(), " Kubernetes ".to_owned(), "Lia".to_owned()];
    for _ in 0..random.below(4) {
        let at = random.below(words.len());
        let to = (at + 1 + random.below(2)).min(words.len());
        names.push(words[at..to].join(" ").trim_matches(['.', ',', '?', '!']).to_owned());
    }
    names
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut all = edits(module, 6_000);
    all.extend(talked(module, 15_000));
    all.extend(dictated(module, 40_000));
    // As in `cuts`: a few thousand words that are all gone take both sides seconds.
    all.retain(|edit| edit.raw.len() < 6_000);
    module.case("may_help", all.iter().map(|edit| edit.raw.clone()), |text| dictation_model_may_help(text));
    let all = all.into_iter().map(|edit| Dictated {
        names: if random.one_in(3) { Vec::new() } else { names(&edit.wrote, &mut random) },
        rules: edit.raw,
        wrote: edit.wrote,
    });
    module.case("edit", all.collect::<Vec<_>>(), |it| seen(edit_from_dictation_model(&it.rules, &it.wrote, &it.names)));
}
