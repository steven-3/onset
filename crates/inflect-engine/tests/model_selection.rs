//! Which speech model stays selected when deleting one fails.

use inflect_core::{
    DataPaths, HotkeyBinding, HotkeyEvent, HotkeyListener, InflectError, InstalledModel,
    ModelCapabilities, ModelId, ModelKind, ModelSource, ModelSpec, Result,
};
use inflect_engine::{Engine, EngineAdapters};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_home(label: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "inflect-mgmt-test-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

struct NoopHotkey;
impl HotkeyListener for NoopHotkey {
    fn start(
        &mut self,
        _binding: &HotkeyBinding,
        _callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        Ok(())
    }
    fn update_binding(&mut self, _binding: &HotkeyBinding) -> Result<()> {
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        Ok(())
    }
}

fn sample_installed(dir: &Path, id: &str) -> InstalledModel {
    let model_id = ModelId::new(id);
    let path = dir.join(format!("{id}.gguf"));
    InstalledModel {
        spec: ModelSpec {
            id: model_id,
            kind: ModelKind::Speech,
            name: id.to_owned(),
            source: ModelSource::LocalFile { path: path.clone() },
            sha256: None,
            size_bytes: 128,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        },
        path,
        size_bytes: 128,
        sha256: None,
        installed_at: 0,
    }
}

/// An engine on the real model store, with `id` installed as a managed file and selected.
/// The file goes in `subdir` of the models folder when one is given.
fn engine_with_selected_model(
    label: &str,
    id: &ModelId,
    subdir: Option<&str>,
) -> (PathBuf, PathBuf, Engine) {
    let root = temp_home(label);
    let paths = DataPaths::from_root(&root);
    let models_dir = paths.models_dir();
    let file_dir = subdir.map_or_else(|| models_dir.clone(), |sub| models_dir.join(sub));
    std::fs::create_dir_all(&file_dir).expect("models dir");
    let model = sample_installed(&file_dir, id.as_str());
    std::fs::write(&model.path, b"GGUF").expect("model file");
    let manifest = serde_json::json!({
        "version": 1,
        "entries": [{ "model": model, "managed_file": true }],
    });
    std::fs::write(models_dir.join("manifest.json"), manifest.to_string()).expect("manifest");

    let mut adapters = EngineAdapters::default_for_paths(&paths);
    adapters.hotkey = Box::new(NoopHotkey);
    let engine = Engine::with_adapters(paths, adapters).expect("engine");
    engine.select_model(id).expect("select");
    assert_eq!(engine.settings().speech_model.as_ref(), Some(id));
    (root, models_dir, engine)
}

/// Deletes `id` while `folder` has `mode`, then restores the folder. Returns the result and
/// the selection after it, or None with a printed note when the mode does not deny access
/// to `probe`, as for a user who can read anything.
#[cfg(unix)]
fn delete_with_folder_mode(
    engine: &Engine,
    id: &ModelId,
    folder: &Path,
    mode: u32,
    probe: &Path,
) -> Option<(Result<()>, Option<ModelId>)> {
    use std::os::unix::fs::PermissionsExt;
    let original = std::fs::metadata(folder).expect("folder").permissions();
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode))
        .expect("change the folder's mode");
    let denied = std::fs::metadata(probe).is_err();
    let outcome = denied.then(|| {
        (
            engine.delete_model(id),
            engine.settings().speech_model.clone(),
        )
    });
    std::fs::set_permissions(folder, original).expect("restore the folder's mode");
    if !denied {
        eprintln!(
            "SKIP mode {mode:o} on {}: access to {} was not denied, so this case cannot run",
            folder.display(),
            probe.display()
        );
    }
    outcome
}

// Failure modes covered:
// 1. A models folder that is offline reads as an empty store, and Delete clears the selection.
// 2. A model file in a folder that cannot be searched reads as missing.
// 3. A readable folder that no longer holds the model: the remove still failed, so the
//    selection stays, as it does on every failed remove. The app then reports that there is
//    no speech model and the user picks one.
// 4. A remove that succeeds on the real store clears the selection.
#[test]
fn delete_keeps_the_selection_after_every_remove_that_failed() {
    let target = ModelId::new("selected-speech");
    let file_name = format!("{}.gguf", target.as_str());

    // 1. The drive with the models folder is offline.
    let (root, models_dir, engine) = engine_with_selected_model("offline", &target, None);
    let offline = models_dir.with_extension("offline");
    std::fs::rename(&models_dir, &offline).expect("take the models folder offline");
    let res = engine.delete_model(&target);
    assert!(
        matches!(res, Err(InflectError::NoModel)),
        "offline: {res:?}"
    );
    assert_eq!(
        engine.settings().speech_model.as_ref(),
        Some(&target),
        "an offline models folder must not clear the selection"
    );
    engine.shutdown().expect("shutdown");
    let _ = std::fs::remove_dir_all(&root);

    // 2. The model's own folder cannot be searched.
    #[cfg(unix)]
    {
        let (root, models_dir, engine) =
            engine_with_selected_model("denied", &target, Some("sub"));
        let folder = models_dir.join("sub");
        if let Some((res, kept)) =
            delete_with_folder_mode(&engine, &target, &folder, 0o000, &folder.join(&file_name))
        {
            assert!(
                std::fs::metadata(folder.join(&file_name)).is_ok(),
                "denied: the model file must still be there"
            );
            assert!(res.is_err(), "denied: {res:?}");
            assert_eq!(
                kept.as_ref(),
                Some(&target),
                "denied: the selection must stay while the model file is still there"
            );
        }
        engine.shutdown().expect("shutdown");
        let _ = std::fs::remove_dir_all(&root);
    }

    // 3. The folder can be read, and the model is gone from it.
    let (root, models_dir, engine) = engine_with_selected_model("gone", &target, None);
    std::fs::remove_file(models_dir.join("manifest.json")).expect("remove manifest");
    std::fs::remove_file(models_dir.join(&file_name)).expect("remove model file");
    let res = engine.delete_model(&target);
    assert!(matches!(res, Err(InflectError::NoModel)), "gone: {res:?}");
    assert_eq!(
        engine.settings().speech_model.as_ref(),
        Some(&target),
        "a remove that found nothing to remove must not change the selection"
    );
    engine.shutdown().expect("shutdown");
    let _ = std::fs::remove_dir_all(&root);

    // 4. Nothing is wrong: the model is removed and the selection goes with it.
    let (root, models_dir, engine) = engine_with_selected_model("removed", &target, None);
    engine.delete_model(&target).expect("delete");
    assert!(
        !models_dir.join(&file_name).exists(),
        "removed: the model file must be gone"
    );
    assert!(
        engine.settings().speech_model.is_none(),
        "a remove that succeeded clears the selection"
    );
    engine.shutdown().expect("shutdown");
    let _ = std::fs::remove_dir_all(&root);
}
