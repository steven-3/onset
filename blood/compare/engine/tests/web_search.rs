//! The key of the web search that the user connects: where it goes, and which question may use it. Only the Blood engine
//! has the search. `blood/search/parallel_tests.blood` asks a made-up Parallel.

#[path = "../src/bin/sequences/stage.rs"]
#[allow(dead_code, unused_must_use)]
mod stage;

use inflect_core::{DataPaths, ProviderConfig, ProviderId, ProviderKind, SecretRef, SecretStore};
use inflect_engine::Engine;
use inflect_llm::ConnectionVerdict;
use rust_engine::LogMode;
use serde_json::json;
use stage::Stage;
use std::path::Path;

const KEY: &str = "made-up-key-of-parallel";

/// Whether any file below `folder` holds the key.
fn holds_the_key(folder: &Path) -> bool {
    std::fs::read_dir(folder).unwrap().flatten().any(|it| {
        let path = it.path();
        if path.is_dir() { holds_the_key(&path) } else { String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains(KEY) }
    })
}

#[test]
fn the_key_stays_in_the_keychain_and_only_a_question_that_may_be_looked_up_uses_it() {
    let folder = std::env::temp_dir().join(format!("onset-web-search-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let stage = Stage::new();
    let engine = Engine::with_adapters_and_log_mode(DataPaths::from_root(&folder), stage.adapters(), LogMode::File).unwrap();
    engine.start().unwrap();
    engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("made-up"),
            name: "Made-up".to_owned(),
            kind: ProviderKind::OpenAiCompatible { base_url: "http://127.0.0.1:9/v1".to_owned(), model: "m".to_owned(), key: None },
        })
        .unwrap();
    let mut settings = engine.settings();
    settings.helper.talk = true;
    settings.helper.answers = Some(ProviderId::new("made-up"));
    engine.update_settings(settings).unwrap();

    let secret = SecretRef::new("search.parallel");
    let ask = |search: bool| {
        let from = stage.state().seen.get("writer is asked").map_or(0, Vec::len);
        let mut question = json!({ "system": "plain", "user": "Perhaps. SEARCH: foxes" });
        if search {
            question["search"] = json!({ "itself": "itself", "asks": "asks", "reads": "reads", "message": "{\"question\":\"Who won?\",\"earlier\":[]}" });
        }
        let said = engine.answer_or_look_up(&question).unwrap();
        let asked = stage.state().seen["writer is asked"][from..].to_vec();
        assert!(asked.iter().all(|it| !it.contains(KEY)), "the service saw the key");
        let with: Vec<_> = ["plain", "itself", "asks", "reads"].into_iter().flat_map(|it| asked.iter().filter(move |line| line.contains(&format!("\"{it}\" |")) || line.contains(&format!("\"{it}\\n"))).map(move |_| it)).collect();
        (said, with)
    };

    // Without a key this service cannot search at all.
    assert!(engine.test_search().is_err());
    assert_eq!(ask(true).1, ["plain"]);

    for bad in ["", "  ", "two words", "a\r\nb: c", "schlüssel"] {
        let why = engine.connect_search(bad).unwrap_err().to_string();
        assert!(bad.trim().is_empty() || !why.contains(bad), "{why}");
        assert_eq!((engine.settings().helper.web_search, stage.get(&secret).unwrap()), (None, None));
    }
    engine.connect_search(&format!(" {KEY}\n")).unwrap();
    assert_eq!(stage.get(&secret).unwrap().as_deref(), Some(KEY));
    assert_eq!(engine.settings().helper.web_search.as_deref(), Some("parallel"));
    assert!(matches!(engine.test_search().unwrap(), ConnectionVerdict::Unreachable { .. }));

    // It asks for a search, which finds nothing here, and answers from what it knows. Its line is told to nobody.
    let (said, with) = ask(true);
    assert_eq!((said.as_str(), with), ("Perhaps.", vec!["plain", "asks"]));
    // A question with something of the user's day comes without `search`, and the key changes nothing for it.
    assert_eq!(ask(false).1, ["plain"]);

    let written = std::fs::read_to_string(folder.join("settings.json")).unwrap();
    assert!(written.contains("web_search") && written.contains("parallel"));
    engine.disconnect_search().unwrap();
    assert_eq!((engine.settings().helper.web_search, stage.get(&secret).unwrap()), (None, None));
    assert_eq!(ask(true).1, ["plain"]);
    stage.end();
    engine.shutdown().unwrap();
    assert!(!holds_the_key(&folder), "a file holds the key");
    let _ = std::fs::remove_dir_all(&folder);
}
