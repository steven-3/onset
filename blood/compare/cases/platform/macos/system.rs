//! What both sides find out about this Mac without asking anybody anything. Names of its user are
//! compared as a number, so that no report shows them.

use crate::table::Module;
use inflect_core::{ComputerMemory, PermissionKind};
use open_platform::macos::{ax, browser::Browser, front_app, layout, page, permissions, secure_input};
use open_platform::{account, language, memory::PlatformMemory};
use serde_json::json;

fn number_for(text: &str) -> u64 {
    text.bytes().fold(7, |number, byte| (number * 31 + u64::from(byte)) % 1_000_003)
}

pub fn cases(module: &mut Module) {
    module.case("front", [true], |_| {
        front_app::frontmost_app_info().map(|app| json!({"pid": app.pid, "id": app.bundle_id, "name": app.app_name, "is_electron": app.is_electron}))
    });
    module.case("names", [true], |_| front_app::app_names().iter().map(|name| number_for(name)).collect::<Vec<_>>());
    module.case("person", [true], |_| {
        json!({"name": account::full_name().map(|name| number_for(&name)), "language": language::first_language()})
    });
    module.case("memory", [true], |_| PlatformMemory::new().total_bytes());
    module.case("private", [true], |_| {
        json!({"secure_input": ax::is_secure_event_input_enabled(), "locked": secure_input::inside::locked(), "password_window": secure_input::inside::window()})
    });
    let kinds = [("microphone", PermissionKind::Microphone), ("accessibility", PermissionKind::Accessibility), ("input_monitoring", PermissionKind::InputMonitoring)];
    module.case("permission", kinds.iter().map(|kind| kind.0.to_owned()), |name| {
        let kind = kinds.iter().find(|kind| kind.0 == name).unwrap().1;
        json!({"state": permissions::check(kind).as_str(), "settings": permissions::settings_url(kind)})
    });
    module.case("may_post", [true], |_| permissions::can_post_events());
    let layout_keys = (0..0x80_u16).filter_map(layout::key_name);
    module.case("label", layout_keys.chain(["nothing".to_owned(), String::new()]), |name| layout::label(name));
    module.case("paste_key", [true], |_| layout::paste_key());
    let ids = [
        "com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "company.thebrowser.Browser", "com.apple.mail", "com.apple.TextEdit",
        "com.apple.finder", "com.google.Chrome.app.fmgjjmmmlfnkbppncabfkddbjimcfncm", "com.apple.Safari.WebApp.1", "com.microsoft.VSCode", "",
    ];
    module.case("browser", ids.map(str::to_owned), |id| {
        json!({"opens": page::opens_web_links(id), "is_one": Browser::of_app(id, false).is_some(), "of_electron": Browser::of_app(id, true).is_some()})
    });
}
