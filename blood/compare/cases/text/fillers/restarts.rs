use crate::table::Module;

use open_text::fillers::restarts::{collide, two_subjects};

pub fn cases(module: &mut Module) {
    let mut inputs = crate::text_fillers::beside(module, 100_000);
    let subjects = [
        "i", "i'm", "you", "you're", "we", "we'll", "they", "he", "she's", "it", "it'd", "there",
        "to", "the", "my", "every", "in", "that's", "because", "were", "dog",
    ];
    for word in subjects {
        inputs.extend(subjects.map(|next| crate::text_fillers::Beside {
            word: word.to_owned(),
            next: next.to_owned(),
            after: String::new(),
        }));
    }
    module.case("collide", inputs.clone(), |i| collide(&i.word, &i.next));
    module.case("two_subjects", inputs, |i| two_subjects(&i.word, &i.next));
}
