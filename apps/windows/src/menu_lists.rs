//! The microphones and speech models the Settings submenu lists, each read on a menu reader's
//! thread. Neither goes through the engine: its thread takes the key press, and an audio driver
//! or a slow disk must not hold that up.

use crate::menu_reader::MenuSource;
use crate::settings_menu::{ListChoice, ListRead};
use inflect_audio::MicAudioSource;
use inflect_core::{AudioSource, DataPaths, ModelKind};
use inflect_models::ModelStore;

/// The microphones Windows has now. Listing them opens none.
pub struct Microphones;

impl MenuSource for Microphones {
    type List = ListRead;

    fn read(&self) -> ListRead {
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
}

/// The speech models in the models folder.
pub struct SpeechModels(ModelStore);

impl SpeechModels {
    pub fn new(paths: DataPaths) -> Self {
        Self(ModelStore::new(paths))
    }
}

impl MenuSource for SpeechModels {
    type List = ListRead;

    fn read(&self) -> ListRead {
        let installed = self.0.list_installed().ok()?;
        Some(
            installed
                .into_iter()
                .filter(|model| model.spec.kind == ModelKind::Speech)
                .map(|model| ListChoice {
                    id: model.spec.id.0,
                    name: model.spec.name,
                })
                .collect(),
        )
    }
}
