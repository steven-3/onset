use crate::table::Module;
use inflect_core::{
    ForeignScript, is_language_choice, language_menu, language_name, model_language,
    wanted_language,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Asked {
    choice: Option<String>,
    computer: Option<String>,
    model: Vec<String>,
}

pub fn cases(module: &mut Module) {
    let texts = module.some_texts(3_000);
    let codes: Vec<String> = module
        .literals()
        .iter()
        .filter(|text| text.len() < 8)
        .flat_map(|code| {
            [code.clone(), code.to_uppercase(), format!("{code}-NL"), format!("{code}_Hant.UTF-8"), format!(" {code}")]
        })
        .collect();
    let tags = || codes.iter().chain(&texts).cloned();
    module.case("name", tags(), |tag| language_name(tag).to_owned());
    module.case("is_choice", tags(), |tag| is_language_choice(tag));
    let mut random = module.random();
    let mut one = || random.mostly(&codes, &texts).clone();
    let mut asked: Vec<Asked> = (0..30_000)
        .map(|n| Asked {
            choice: (n % 4 > 0).then(&mut one),
            computer: (n % 5 > 0).then(&mut one),
            model: (0..n % 7).map(|_| one()).collect(),
        })
        .collect();
    asked.extend(codes.iter().map(|code| Asked {
        choice: Some("any".to_owned()),
        computer: Some(code.clone()),
        model: vec![],
    }));
    let again = |asked: &[Asked]| -> Vec<Asked> {
        serde_json::from_value(serde_json::to_value(asked).unwrap()).unwrap()
    };
    module.case("wanted", again(&asked), |a| {
        wanted_language(a.choice.as_deref(), a.computer.as_deref())
    });
    module.case("of_model", again(&asked), |a| {
        model_language(a.choice.as_deref().unwrap_or(""), &a.model).map(str::to_owned)
    });
    module.case("menu", asked, |a| {
        let menu = language_menu(a.choice.as_deref(), a.computer.as_deref(), &a.model);
        let choices = menu.choices.iter().map(|(code, name)| json!({"code": code, "name": name}));
        json!({"choices": choices.collect::<Vec<_>>(), "current": menu.current, "note": menu.note})
    });
    // Every letter by itself, but for those that only one side knows (`core.chars`).
    let letters = ('\0'..=char::MAX)
        .filter(|c| c.is_alphabetic() && u32::from(*c) < 0x3_0000)
        .step_by(7)
        .map(|c| [c.to_string(), "aб".to_owned(), "ja".to_owned()]);
    let all = module.texts();
    let mut random = module.random();
    let pairs: Vec<[String; 3]> = all
        .iter()
        .map(|text| [text.clone(), random.pick(&all).clone(), random.pick(&codes).clone()])
        .chain(letters)
        .collect();
    module.case("in_text", pairs, |[text, other, language]| {
        let one = ForeignScript::in_text(text, language);
        // Its counts are private, and shown by `Debug`.
        let shown = format!("{one:?}");
        let count = |name: &str| -> u64 {
            let from = shown.find(name).unwrap() + name.len() + 2;
            shown[from..].split([',', ' ']).next().unwrap().parse().unwrap()
        };
        json!({"foreign": {"foreign": count("foreign"), "own": count("own")},
            "is_any": one.is_any(), "is_most": one.is_most(),
            "is_less": one.is_less_than(ForeignScript::in_text(other, language))})
    });
}
