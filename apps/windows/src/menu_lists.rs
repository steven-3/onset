//! The microphones and the models that the window lists. Neither goes through the engine: its
//! thread takes the key press, and an audio driver or a slow disk must not hold that up.

use crate::settings_menu::{ListChoice, ListRead, MenuLists};
use inflect_audio::MicAudioSource;
use inflect_core::{AudioSource, DataPaths, ModelKind, ModelSpec};
use inflect_models::ModelStore;

/// The microphones Windows has now. Listing them opens none.
fn microphones() -> ListRead {
    let devices = MicAudioSource::new().list_devices().ok()?;
    Some(
        devices
            .into_iter()
            .map(|device| ListChoice {
                id: device.id,
                name: device.name,
            })
            .collect(),
    )
}

/// The models in the models folder. `None` when it cannot be read.
fn installed_models(paths: DataPaths) -> Option<Vec<ModelSpec>> {
    let installed = ModelStore::new(paths).list_installed().ok()?;
    Some(installed.into_iter().map(|model| model.spec).collect())
}

/// What the settings choose from, and every installed model.
pub fn read_lists(paths: Option<DataPaths>) -> (MenuLists, Option<Vec<ModelSpec>>) {
    let installed = paths.and_then(installed_models);
    let speech_models = installed.as_ref().map(|models| {
        models
            .iter()
            .filter(|model| model.kind == ModelKind::Speech)
            .map(|model| ListChoice {
                id: model.id.0.clone(),
                name: model.name.clone(),
            })
            .collect()
    });
    let lists = MenuLists {
        microphones: Some(microphones()),
        speech_models: Some(speech_models),
    };
    (lists, installed)
}
