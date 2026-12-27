use crate::table::Module;
use open_platform::macos::browser::Browser;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Window {
    bundle: String,
    title: Option<String>,
}

fn named(browser: Option<Browser>) -> String {
    match browser {
        None => "none".to_owned(),
        Some(Browser::Chromium(name)) => format!("chromium {name}"),
        Some(Browser::Safari) => "safari".to_owned(),
        Some(Browser::Unknown) => "unknown".to_owned(),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let texts = module.some_texts(20_000);
    let ids = [
        "com.apple.Safari", "com.google.Chrome", "com.google.chrome.BETA", "com.google.Chrome.canary", "com.google.Chrome.dev",
        "org.chromium.Chromium", "com.brave.Browser", "com.microsoft.edgemac", "com.apple.SafariTechnologyPreview",
        "org.mozilla.firefox", "company.thebrowser.Browser", "com.apple.mail", "com.apple.TextEdit", "com.apple.finder",
        "com.google.Chrome.app.fmgjjmmmlfnkbppncabfkddbjimcfncm", "com.apple.Safari.WebApp.1", "com.microsoft.VSCode", "",
    ].map(str::to_owned);
    module.case("of", texts.iter().chain(&ids).cloned(), |id| named(Browser::of(id)));
    let private = include_str!("../../../../../crates/inflect-platform/src/macos/safari_private.in");
    let private: Vec<String> = private.lines().filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\",").map(str::to_owned)).collect();
    let names = ["Google Chrome", "Chromium", "Brave", "Edge", "Safari"];
    let windows: Vec<Window> = (0..80_000)
        .map(|_| {
            let text = random.mostly(&texts, &private).clone();
            let name = random.pick(&names);
            let title = match random.below(8) {
                0 => text,
                1 => format!("{text} - {name}"),
                2 => format!("{text} - {name} ({})", random.pick(&private)),
                3 => format!("{name}（{text}）{name}"),
                4 => format!("{text} [{name}] - {name} - Work"),
                5 => format!("{}, {}", text, random.pick(&private).to_uppercase()),
                6 => format!("Mail - {name} (Incognito)"),
                _ => format!("{name}{name} {text}"),
            };
            Window { bundle: random.pick(&ids).clone(), title: (!random.one_in(20)).then_some(title) }
        })
        .collect();
    module.case("is_public", windows, |window| Browser::of(&window.bundle).map(|browser| browser.is_public(window.title.as_deref())));
}
