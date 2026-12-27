use crate::table::Module;

pub fn cases(module: &mut Module) {
    let texts = module.texts();
    let mut random = module.random();
    let mut words = Vec::new();
    for text in &texts {
        // A part of the text itself, a word of it, and a word of another one.
        let parts: Vec<&str> = text.split(' ').collect();
        let chars: Vec<char> = text.chars().take(60).collect();
        let from = random.below(chars.len() + 1);
        let to = from + random.below(chars.len() + 1 - from).min(4);
        for heard in [
            chars[from..to].iter().collect(),
            format!(" {} ", random.pick(&parts)),
            random.pick(&texts).split(' ').next().unwrap().to_owned(),
        ] {
            let meant = random.pick(&texts).chars().take(12).collect();
            words.push([text.clone(), heard, meant]);
        }
    }
    module.case("fix_word", words, |[text, heard, meant]| {
        inflect_core::fix_word(text, heard, meant)
    });
}
