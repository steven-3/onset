use crate::table::Module;
use open_platform::macos::screen_text::inside::{both, order, password_manager, taken};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct App {
    bundle: String,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct Children {
    count: u64,
    from: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Two {
    a: Vec<f64>,
    b: Vec<f64>,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let texts = module.some_texts(20_000);
    let literals = module.literals().to_vec();
    let apps: Vec<App> = (0..40_000)
        .map(|_| {
            let mut one = || match random.below(4) {
                0 => random.pick(&literals).to_uppercase(),
                1 => format!("{}x", random.pick(&literals)),
                2 => format!("My {}", random.pick(&literals)),
                _ => random.pick(&texts).clone(),
            };
            App { bundle: one(), name: one() }
        })
        .collect();
    module.case("password_manager", apps, |app| password_manager(&app.bundle, &app.name));
    let mut children = Vec::new();
    for count in 0..40 {
        children.push(Children { count, from: None });
        children.extend((0..count).map(|from| Children { count, from: Some(from) }));
    }
    module.case("order", children, |c| {
        let order = order(c.count as usize, c.from.map(|at| at as usize));
        order.into_iter().map(|(child, from_end)| json!({"child": child, "from_end": from_end})).collect::<Vec<_>>()
    });
    let rects: Vec<Two> = (0..40_000)
        .map(|_| {
            let mut one = || (0..4).map(|_| random.below(60) as f64 * 12.5 - 100.0).collect();
            Two { a: one(), b: one() }
        })
        .collect();
    module.case("overlap", rects, |two| {
        let four = |of: &[f64]| [of[0], of[1], of[2], of[3]];
        both(four(&two.a), four(&two.b)).map(|r| r.to_vec())
    });
    let long: Vec<String> = [1_999, 2_000, 2_001, 5_000].iter().map(|n| "é1 ".repeat(*n)).collect();
    let found: Vec<Vec<String>> = (0..12_000)
        .map(|n| {
            let mut all: Vec<String> = Vec::new();
            for _ in 0..random.below(12) {
                let text = match random.below(8) {
                    0 if !all.is_empty() => all[all.len() - 1].clone(),
                    1 => format!(" {} ", random.pick(&["a", "1", "é", "ab", "a b", "🎙", "½²", "١٢", ""])),
                    2 if n % 20 == 0 => random.pick(&long).clone(),
                    _ => random.pick(&texts).clone(),
                };
                all.push(text);
            }
            all
        })
        .collect();
    module.case("taken", found, |texts| {
        let (pieces, chars) = taken(texts);
        json!({"pieces": pieces, "chars": chars})
    });
}
