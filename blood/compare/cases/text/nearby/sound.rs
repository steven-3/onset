use crate::table::Module;

use open_text::nearby::sound::number_words;

pub fn cases(module: &mut Module) {
    let numbers = (0..1_100).flat_map(|n| [format!("{n}"), format!("{n:02}"), format!("0{n}")]);
    let others = ["", "a", "1a", "4.5", "é1", "00", "-1"].map(str::to_owned);
    module.case("number_words", numbers.chain(others), |number| {
        number_words(number)
    });
}
