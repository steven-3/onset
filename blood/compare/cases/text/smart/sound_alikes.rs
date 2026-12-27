use crate::table::Module;
use crate::text_smart_code::PLACES;
use crate::text_smart_code::Dictation;
use crate::texts::Random;

use open_text::smart::sound_alikes::right_words;

/// Sentences in which another word of the same sound was meant, and some in which it was not.
const SENTENCES: &[&str] = &[
    "We should _ the old laptops before the end of the quarter.",
    "Let's _ at the office at nine.",
    "The _ of the river is wide and the water is cold",
    "I read a _ about a fox to the children",
    "She put the _ in the oven for an hour",
    "The _ on the train to Boston went up again",
    "_ the button until it turns green",
    "He _ the ball to the other side of the room",
    "My knees feel _ after the run",
    "Please _ the files between the two machines",
    "There is a _ in the kitchen full of plates",
    "It is a matter of _ and we stand by it",
    "They ate _ and rice for lunch",
    "We stayed in a _ with a view of the sea",
    "Clear the _ and load the page again",
    "Wait in the _ until they call your name",
    "The _ of the page is slow",
    "They sold it for forty _ apiece",
    "What a _ idea that was",
];
/// What may stand around the word: slots of the patterns, and what keeps a word from being changed.
const ODD: &[&str] = &[
    "um", "uh", "like", "Like", "the word", "as in", "dot", "slash", "x y z", "A B C", "or", "not", ",", ".",
    "\n", "\"", "\u{201c}", "`", "(", "I'm", "I", "Mark", "3", "nasa", "tiger", "spelled", "it's", "it\u{2019}s",
];

/// Sentences in which the word was heard wrong. Each word the source asks for stands in turn where `~` is.
const WRONG: &[&str] = &[
    "We should cell ~ the old laptops before the end of the quarter.",
    "We should ~ cell the old laptops before the end of the quarter.",
    "We should cell the old laptops, ~, before the end of the quarter.",
    "We should cell ~ sell the old laptops before the end of the quarter.",
    "It costs forty sense ~ scents apiece at the store on the corner",
    "It costs forty scents ~ sense apiece at the store on the corner",
    "It costs forty sense ~ the ~ scents apiece at the store on the corner",
    "We should Cell the ~ old laptops before the end of the quarter.",
    "It works. Cell ~ old laptops before the end of the quarter.",
    "It is slow, ~ it takes a while until it paces.",
];

/// The words of a pattern, with some of what may be missing left out.
fn spoken(pattern: &str, module: &Module, random: &mut Random) -> String {
    let sets = module.literals();
    let mut out: Vec<String> = Vec::new();
    for slot in pattern.split(' ') {
        let may_miss = slot.len() > 1 && slot.ends_with('?');
        if may_miss && random.one_in(2) {
            continue;
        }
        let one = *random.pick(&slot.trim_end_matches('?').split('|').collect::<Vec<_>>());
        out.push(if one == "*" {
            (*random.pick(&["big", "file", "of", "seven"])).to_owned()
        } else if one.starts_with('@') {
            // The words of a set stand right behind its name in the source.
            let at = sets.iter().position(|text| text == one).unwrap();
            (*random.pick(&sets[at + 1].split('|').collect::<Vec<_>>())).to_owned()
        } else {
            one.to_owned()
        });
    }
    out.join(" ").replace(" ,", ",").replace(" .", ".")
}

fn dictations(module: &Module) -> Vec<String> {
    let mut random = module.random();
    let literals = module.literals();
    let patterns: Vec<&String> = literals
        .iter()
        .filter(|text| text.split(' ').any(|slot| slot == "_"))
        .collect();
    let is_word = |text: &&String| text.len() > 1 && text.bytes().all(|b| b.is_ascii_lowercase());
    let words: Vec<&String> = literals.iter().filter(is_word).collect();
    let heard = [
        "bill", "bills", "bush", "colonel", "comet", "comets", "depths", "jit", "lock", "many", "pace", "paced",
        "paces", "pacing", "passer", "rejects", "root", "roots", "toddle",
    ];
    let alternatives: Vec<&str> = literals.iter().filter(|text| text.contains('|')).flat_map(|text| text.split('|')).collect();
    (0..36_000)
        .map(|_| {
            let (sentence, word) = if random.one_in(2) {
                let pattern = random.pick(&patterns);
                (spoken(pattern, module, &mut random), (*random.pick(&heard)).to_owned())
            } else {
                ((*random.pick(SENTENCES)).to_owned(), (*random.pick(&words)).clone())
            };
            let mut said: Vec<String> = sentence.split(' ').map(str::to_owned).collect();
            for _ in 0..random.below(3) {
                let at = random.below(said.len() + 1);
                let odd = match random.below(3) {
                    0 => random.pick(&alternatives),
                    1 => random.pick(&words).as_str(),
                    _ => random.pick(ODD),
                };
                said.insert(at, odd.to_owned());
            }
            if random.one_in(4) {
                // One that tells what the sentence is about.
                said.push((*random.pick(&["repo", "typescript", "in Slack", "server", "GitHub", "again", "please"])).to_owned());
            }
            let mut text = said.join(" ");
            let mut word = word;
            if text.starts_with('_') || random.one_in(12) {
                word[..1].make_ascii_uppercase();
            }
            text = text.replace('_', &word);
            if random.one_in(6) {
                text.push_str(random.pick(&[". It works.", ", and we go", "? No.", " today", "\nThank you"]));
            }
            text
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut texts = module.texts();
    texts.extend(dictations(module));
    for text in module.literals() {
        for word in text.split(['|', ' ', '?']).filter(|word| !word.is_empty()) {
            texts.extend(WRONG.iter().map(|wrong| wrong.replace('~', word)));
        }
    }
    texts.sort_unstable();
    texts.dedup();
    let mut random = module.random();
    let said: Vec<Dictation> = texts
        .into_iter()
        .map(|text| Dictation {
            text,
            place: (*random.pick(&PLACES)).to_owned(),
        })
        .collect();
    module.case("right_words", said, |said| {
        // Some words are the user's own.
        right_words(&said.text, said.place(), |word| word.eq_ignore_ascii_case("tale"))
    });
}
