//! The files, the network and the engine behind `model_thread.rs`.

use crate::model_setup::{
    Found, Memory, ModelRole, News, Problem, Progress, problem_of, save_memory,
};
use crate::model_thread::ModelWork;
use crate::observer::{QueuedEvent, UiMailbox};
use crate::presenter::AppEvent;
use crate::process::append_shell_log;
use crate::update_work::BackgroundPriority;
use inflect_audio::MicAudioSource;
use inflect_core::{
    AudioSource, FailureKind, FailureReason, InflectError, LanguageModels, ModelId, ModelKind,
    ModelSpec,
};
use inflect_engine::Engine;
use inflect_models::{DownloadCancel, ModelStore};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone)]
pub(crate) struct WindowsModelWork {
    pub(crate) engine: Engine,
    pub(crate) store: ModelStore,
    pub(crate) speech: ModelSpec,
    pub(crate) rewrite: ModelSpec,
    pub(crate) catalog: Vec<ModelSpec>,
    pub(crate) memory_path: PathBuf,
    pub(crate) mailbox: Arc<UiMailbox>,
    pub(crate) origin: Instant,
}

impl WindowsModelWork {
    fn log(&self, message: &str) {
        let paths = self.engine.paths();
        // Takes home folders and signed addresses out.
        let reason = FailureReason::new_with_homes(
            FailureKind::Other,
            message,
            &[paths.root(), paths.local_root()],
        );
        append_shell_log(Some(&paths.logs_dir()), "models", reason.detail());
    }
}

impl ModelWork for WindowsModelWork {
    fn remember(&self, memory: &Memory) {
        if let Err(err) = save_memory(&self.memory_path, memory) {
            self.log(&format!("could not save what was answered: {err}"));
        }
    }

    fn look(&self) -> Option<Found> {
        let installed = match self.store.list_installed() {
            Ok(installed) => installed,
            Err(err) => {
                self.log(&format!("could not read the models folder: {err}"));
                return None;
            }
        };
        let of = |kind| {
            installed
                .iter()
                .filter(move |model| model.spec.kind == kind)
        };
        Some(Found {
            chosen: self.engine.settings().speech_model.map(|id| id.0),
            speech: of(ModelKind::Speech)
                .map(|model| (model.spec.id.0.clone(), model.spec.recommended))
                .collect(),
            rewrite: LanguageModels::of(&installed) == LanguageModels::FollowInstructions,
            broken: self.engine.speech_model_failed_to_load(),
        })
    }

    fn select(&self, id: &str) {
        if let Err(err) = self.engine.select_model(&ModelId::new(id)) {
            self.log(&format!("could not set the speech model: {err}"));
        }
    }

    fn download(
        &self,
        role: ModelRole,
        cancel: &DownloadCancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), Problem> {
        let (spec, _background) = match role {
            // The person waits for this one, and there is no dictation it could slow down.
            ModelRole::Speech => (&self.speech, None),
            ModelRole::Rewrite => (&self.rewrite, Some(BackgroundPriority::begin())),
            ModelRole::Other(at) => (
                self.catalog.get(usize::from(at)).ok_or(Problem::Other)?,
                Some(BackgroundPriority::begin()),
            ),
        };
        let space_short = || self.store.space_short(spec).ok().flatten();
        // The store reads the file that is there, and gets another one only if this one is not
        // what the catalog says.
        let broken = role == ModelRole::Speech && self.engine.speech_model_failed_to_load();
        if !broken && let Some(short) = space_short() {
            self.log(&format!("no space for {}: {short:?}", spec.id));
            return Err(Problem::NoSpace(short));
        }
        self.log(&format!("downloading {}", spec.id));
        let mut reached = Progress::Connecting;
        let pulled = self.store.pull_spec(spec, cancel, &mut |now| {
            if let Some(now) = Progress::of(&now) {
                reached = now;
                progress(now);
            }
        });
        match pulled {
            Ok(_) => {
                self.log(&format!("downloaded {}", spec.id));
                if broken {
                    self.select(&spec.id.0);
                    if let Err(err) = self.engine.load_speech_model() {
                        self.log(&format!("{} still does not load: {err}", spec.id));
                        return Err(Problem::DoesNotLoad);
                    }
                }
                Ok(())
            }
            Err(err) => {
                self.log(&format!("download of {} ended: {err}", spec.id));
                // Another program can fill the disk while this runs.
                let full = matches!(err, InflectError::Io(_)) && !cancel.is_cancelled();
                Err(problem_of(&err, reached, full.then(space_short).flatten()))
            }
        }
    }

    fn tell(&self, news: News) {
        // Listing them opens none. A list that cannot be read says nothing.
        let no_microphone = news == News::Welcome
            && MicAudioSource::new()
                .list_devices()
                .is_ok_and(|devices| devices.is_empty());
        self.mailbox.push(QueuedEvent {
            event: AppEvent::Models {
                news,
                no_microphone,
            },
            at: self.origin.elapsed(),
        });
    }
}
