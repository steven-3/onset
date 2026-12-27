use crate::table::Module;
use crate::texts::Random;
use open_platform::macos::secure_input::inside::{AFocus, AnElement, Made, seen};

const IDS: [&str; 14] = [
    "com.example.chat", "com.apple.Notes", "com.apple.Safari", "com.google.Chrome", "com.apple.Terminal",
    "com.googlecode.iterm2", "com.mitchellh.ghostty", "co.zeit.hyper", "com.1password.1password",
    "com.apple.SecurityAgent", "com.apple.LocalAuthentication.UIAgent", "com.apple.loginwindow", "com.microsoft.VSCode", "",
];
const ROLES: [&str; 7] = ["AXTextArea", "AXTextArea", "AXTextField", "AXComboBox", "AXScrollArea", "AXGroup", "AXWebArea"];

fn element(random: &mut Random) -> AnElement {
    let role = (!random.one_in(10)).then(|| (*random.pick(&ROLES)).to_owned());
    let in_chromium = random.one_in(4);
    AnElement {
        is_editable: role.as_ref().is_some_and(|role| role.starts_with("AXText")) || random.one_in(5),
        role,
        takes_passwords: random.one_in(8),
        in_chromium,
        in_web_page: in_chromium || random.one_in(4),
    }
}

fn some(random: &mut Random) -> Option<AnElement> {
    (!random.one_in(6)).then(|| element(random))
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let made: Vec<Made> = (0..200_000)
        .map(|_| {
            let r = &mut random;
            let id = |r: &mut Random| (!r.one_in(8)).then(|| (*r.pick(&IDS)).to_owned());
            Made {
                front: id(r),
                front_pid: 100,
                is_electron: r.one_in(3),
                settled: r.one_in(4),
                secure_input: !r.one_in(5),
                locked: r.one_in(15),
                password_window: r.one_in(3),
                other_id: id(r),
                other_name: (!r.one_in(4)).then(|| "1Password".to_owned()),
                other_in_front: r.one_in(3),
                focuses: (0..=r.below(4))
                    .map(|_| AFocus { pid: (!r.one_in(6)).then(|| if r.one_in(3) { 300 } else { 100 }), element: some(r) })
                    .collect(),
                elements: (0..=r.below(5)).map(|_| some(r)).collect(),
            }
        })
        .collect();
    module.case("look", made, seen);
}
