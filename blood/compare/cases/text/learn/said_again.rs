use crate::table::Module;
use crate::text_learn::{Edit, correction, edits};

use open_text::learn::said_again::{said_again, spelled_out};

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut pairs = edits(50_000, &mut random);
    let tests = crate::text_vocab::tests();
    pairs.extend(tests.windows(2).map(|pair| Edit {
        inserted: pair[0].clone(),
        edited: pair[1].clone(),
        heard: String::new(),
        meant: String::new(),
    }));
    for pair in &mut pairs {
        if random.one_in(5) {
            pair.edited = pair.edited.to_lowercase();
        }
    }
    let mut said: Vec<String> = pairs
        .iter()
        .take(15_000)
        .map(|edit| {
            // "Kaitlyn, K A I T L Y N"
            let letters: Vec<String> = edit
                .meant
                .chars()
                .map(|c| c.to_uppercase().to_string())
                .collect();
            let spelled = letters.join(random.pick(&[" ", "-", ". ", " "]));
            edit.inserted.replace(
                &edit.heard,
                &format!(
                    "{}{}{spelled}",
                    edit.heard,
                    random.pick(&[", ", " ", " spelled "])
                ),
            )
        })
        .collect();
    said.extend(module.texts());
    said.extend(tests);
    module.case("said_again", pairs, |edit| {
        said_again(&edit.inserted, &edit.edited).map(correction)
    });
    module.case("spelled_out", said, |text| {
        spelled_out(text)
            .into_iter()
            .map(correction)
            .collect::<Vec<_>>()
    });
}
