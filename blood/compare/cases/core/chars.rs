use crate::table::Module;

/// Rust knows the characters of Unicode 17 and Blood 0.0.25 those of 18, so the ones that are new
/// are left out: Rust writes a character it does not know as its number.
fn is_known(c: char) -> bool {
    c.is_ascii() || c.is_whitespace() || c.escape_debug().len() == 1
}

/// Known before, and with a capital since Unicode 18.
const NEW_PAIRS: &[char] = &['ɷ', 'ɼ', 'ꭋ', 'ꭌ'];

fn first(text: &str) -> char {
    text.chars().next().unwrap()
}

pub fn cases(module: &mut Module) {
    let known = || {
        ('\0'..=char::MAX)
            .filter(|c| is_known(*c) && !NEW_PAIRS.contains(c))
            .map(String::from)
    };
    module.case("is_alphanumeric", known(), |c| first(c).is_alphanumeric());
    module.case("is_alphabetic", known(), |c| first(c).is_alphabetic());
    module.case("is_whitespace", known(), |c| first(c).is_whitespace());
    let every = || ('\0'..=char::MAX).map(String::from);
    module.case("is_lowercase", every(), |c| first(c).is_lowercase());
    module.case("is_uppercase", every(), |c| first(c).is_uppercase());
    module.case("is_numeric", every(), |c| first(c).is_numeric());
    module.case("is_control", every(), |c| first(c).is_control());

    let mut texts = module.texts();
    texts.extend(known());
    // Every character beside a sigma, which looks at its neighbours.
    texts.extend(known().flat_map(|c| [format!("AΣ{c}"), format!("AΣ{c}A"), format!("{c}Σ")]));
    module.case("lowercase", texts.iter().cloned(), |s| s.to_lowercase());
    module.case("uppercase", texts.iter().cloned(), |s| s.to_uppercase());
    module.case("trim", texts.iter().cloned(), |s| s.trim().to_owned());
    module.case("first", texts.iter().cloned(), |s| {
        s.chars().next().map(u32::from)
    });
    module.case("last", texts, |s| s.chars().next_back().map(u32::from));
}
