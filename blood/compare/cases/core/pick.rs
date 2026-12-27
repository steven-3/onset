use crate::core_style::App;
use crate::table::Module;
use inflect_core::settings::Settings;
use inflect_core::{ModeId, ModePick};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize, Clone)]
enum Pick {
    Auto,
    Mode { id: ModeId },
}

#[derive(Serialize, Deserialize)]
enum Step {
    Pick { pick: Pick },
    Other { id: ModeId },
}

#[derive(Serialize, Deserialize)]
struct Picked {
    settings: Settings,
    steps: Vec<Step>,
    app: Option<App>,
}

fn tell(settings: &Settings, app: Option<&App>) -> Value {
    let picked = match settings.picked() {
        ModePick::Auto => Pick::Auto,
        ModePick::Mode(id) => Pick::Mode { id },
    };
    let app = app.map(App::context);
    let choice = settings.auto_choice(app.as_ref());
    json!({"picked": picked, "other": settings.other_apps_mode(), "settings": settings,
        "choice": {"app_name": choice.app_name, "style": choice.style, "mode": choice.mode}})
}

pub fn cases(module: &mut Module) {
    let files = crate::core_settings::files();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let settings = module.values::<Settings>(&files, 2_000);
    let ids = ["raw", "clean", "professional", "casual", "prompt", "mode-1", "mode-2", "gone"].map(ModeId::new);
    let mut random = module.random();
    let apps = crate::core_style::known_ids(&mut random);
    let texts = module.some_texts(1_000);
    let runs: Vec<Picked> = (0..15_000)
        .map(|_| {
            let mut settings = random.pick(&settings).clone();
            settings.mode = random.pick(&ids).clone();
            settings.app_styles.enabled = random.one_in(2);
            settings.mode_for_other_apps = random.one_in(2).then(|| random.pick(&ids).clone());
            Picked {
                settings,
                steps: (0..random.below(4))
                    .map(|_| match random.below(3) {
                        0 => Step::Pick { pick: Pick::Auto },
                        1 => Step::Pick { pick: Pick::Mode { id: random.pick(&ids).clone() } },
                        _ => Step::Other { id: random.pick(&ids).clone() },
                    })
                    .collect(),
                app: (!random.one_in(5)).then(|| App::some(&mut random, &apps, &texts)),
            }
        })
        .collect();
    module.case("steps", runs, |p| {
        let mut settings = p.settings.clone();
        let mut told = vec![tell(&settings, p.app.as_ref())];
        for step in &p.steps {
            match step {
                Step::Pick { pick: Pick::Auto } => settings.pick(ModePick::Auto),
                Step::Pick { pick: Pick::Mode { id } } => settings.pick(ModePick::Mode(id.clone())),
                Step::Other { id } => settings.set_other_apps_mode(id.clone()),
            }
            told.push(tell(&settings, p.app.as_ref()));
        }
        told
    });
}
