use crate::table::Module;

pub fn cases(module: &mut Module) {
    let every = || ('\0'..=char::MAX).step_by(3).chain('\0'..='\u{ffff}');
    let mut pairs: Vec<[String; 2]> = every()
        .map(|c| [format!("a{c}"), "word".to_owned()])
        .chain(every().map(|c| ["a".to_owned(), c.to_string()]))
        .collect();
    let texts = module.some_texts(20_000);
    let mut random = module.random();
    pairs.extend((0..20_000).map(|_| [(); 2].map(|()| random.pick(&texts).clone())));
    module.case("needs_space_before", pairs, |[before, text]| {
        inflect_core::needs_space_before(before.chars().next_back(), text)
    });
}
