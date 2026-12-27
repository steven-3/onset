use crate::table::Module;
use open_text::sounds::{Sounds, Tally, apart};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct Heard {
    text: String,
    weight: u32,
    consonants: usize,
}

fn heard(sounds: &Sounds) -> Heard {
    Heard {
        text: String::from_utf8(sounds.as_bytes().to_vec()).unwrap(),
        weight: sounds.weight(),
        consonants: sounds.consonants(),
    }
}

#[derive(Serialize, Deserialize)]
struct Apart {
    a: String,
    b: String,
    limit: u32,
}

pub fn cases(module: &mut Module) {
    let words = crate::text_learn_ordinary::words(module);
    let mut random = module.random();
    // Words of the letters the rules look at, which no list has.
    let made = (0..300_000).map(|_| {
        (0..1 + random.below(8))
            .map(|_| char::from(*random.pick(b"aeiouyhkngpswrctdqxzbmvfjlaeiou")))
            .collect::<String>()
    });
    let made: Vec<String> = made.collect();
    let all = words.iter().chain(&made).cloned().chain(module.texts());
    module.case("of", all, |phrase| heard(&Sounds::of(phrase)));
    let mut random = module.random();
    let pairs = crate::text_learn_sound::pairs(module, &words);
    let pairs: Vec<Apart> = pairs
        .into_iter()
        .map(|pair| Apart {
            a: pair.a,
            b: pair.b,
            limit: *random.pick(&[60, 150, 230, 340, 1000, 5000]),
        })
        .collect();
    module.case("extend", pairs.iter().map(copy), |pair| {
        let mut one = Sounds::of(&pair.a);
        one.extend(&Sounds::of(&pair.b));
        heard(&one)
    });
    module.case("least", pairs.iter().map(copy), |pair| {
        Tally::of(&Sounds::of(&pair.a)).least(&Tally::of(&Sounds::of(&pair.b)))
    });
    module.case("apart", pairs, |pair| {
        apart(&Sounds::of(&pair.a), &Sounds::of(&pair.b), pair.limit)
    });
}

fn copy(pair: &Apart) -> Apart {
    Apart {
        a: pair.a.clone(),
        b: pair.b.clone(),
        limit: pair.limit,
    }
}
