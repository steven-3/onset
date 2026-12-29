//! The servers with tools that the user connects: where a key goes, and what is left when one is removed. Only the Blood
//! engine has them. `blood/mcp` tests the protocol, with made-up servers.

#[path = "../src/bin/sequences/stage.rs"]
#[allow(dead_code, unused_must_use)]
mod stage;

use inflect_core::{DataPaths, SecretRef, SecretStore};
use inflect_engine::Engine;
use rust_engine::LogMode;
use serde_json::json;
use stage::Stage;
use std::path::Path;

const KEY: &str = "made-up-key-of-a-tool";

/// Whether any file below `folder` holds the key.
fn holds_the_key(folder: &Path) -> bool {
    std::fs::read_dir(folder).unwrap().flatten().any(|it| {
        let path = it.path();
        if path.is_dir() { holds_the_key(&path) } else { String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains(KEY) }
    })
}

#[test]
fn a_tool_is_connected_used_and_forgotten_and_its_key_is_in_no_file() {
    // The services of Blood itself, as the tools are one. This is the only test of this program, so no thread reads it.
    unsafe { std::env::set_var("ONSET_BLOOD_SERVICES", "1") };
    let folder = std::env::temp_dir().join(format!("onset-tools-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let stage = Stage::new();
    let engine = Engine::with_adapters_and_log_mode(DataPaths::from_root(&folder), stage.adapters(), LogMode::File).unwrap();
    engine.start().unwrap();
    let program = concat!(env!("CARGO_MANIFEST_DIR"), "/../../workers/fake_mcp.py");
    let new = |reach: &str| json!({ "name": "Google Flights", "reach": reach, "key_name": "FLIGHTS_KEY", "key": KEY });
    let works = new(&format!("python3 '{program}' new"));
    let secret = SecretRef::new("tool.google-flights");

    // Looking keeps nothing, and what does not answer says why.
    for (reach, why) in [("no-such-program-of-anybody", "is not on this Mac"), ("http://flights.example.com/mcp", "https://"), ("", "Enter the address")] {
        let look = engine.about_tools("look_at_tool", &new(reach)).unwrap();
        assert!(look["trouble"].as_str().unwrap().contains(why), "{look}");
    }
    let look = engine.about_tools("look_at_tool", &works).unwrap();
    assert_eq!(look["trouble"], json!(null), "{look}");
    let names = |asks: bool| -> Vec<String> {
        look["tools"].as_array().unwrap().iter().filter(|it| it["can_use"] == json!(true) && it["asks"] == json!(asks)).map(|it| it["name"].as_str().unwrap().to_owned()).collect()
    };
    assert!(!names(true).is_empty() && !names(false).is_empty(), "{look}");
    assert_eq!((engine.about_tools("tools", &json!(true)).unwrap(), stage.get(&secret).unwrap()), (json!([]), None));

    assert!(engine.about_tools("add_tool", &json!({ "new": new("http://flights.example.com/mcp"), "allowed": [] })).is_err());

    let id = engine.about_tools("add_tool", &json!({ "new": works, "allowed": names(false) })).unwrap();
    assert_eq!(id, json!("google-flights"));
    assert_eq!(stage.get(&secret).unwrap().as_deref(), Some(KEY));
    let saved = std::fs::read_to_string(folder.join("settings.json")).unwrap();
    assert!(saved.contains("google-flights") && saved.contains("FLIGHTS_KEY"), "{saved}");
    assert_eq!(engine.about_tools("test_tool", &id).unwrap(), look);

    engine.about_tools("change_tool", &json!({ "id": id, "is_on": false, "allowed": [] })).unwrap();
    let tool = engine.settings().helper.tools.remove(0);
    assert_eq!((tool.is_on, tool.allowed), (false, vec![]));

    engine.about_tools("remove_tool", &id).unwrap();
    assert_eq!((engine.settings().helper.tools.len(), stage.get(&secret).unwrap()), (0, None));
    assert!(engine.about_tools("change_tool", &json!({ "id": id, "is_on": true, "allowed": [] })).is_err());
    stage.end();
    engine.shutdown().unwrap();
    assert!(!holds_the_key(&folder), "a file holds the key");
    let _ = std::fs::remove_dir_all(&folder);
}
