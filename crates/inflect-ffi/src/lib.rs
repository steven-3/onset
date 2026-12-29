pub mod diagnostics;
#[macro_use]
pub mod types;
pub mod helper;
pub mod helper_threads;

pub use diagnostics::*;
pub use helper::*;
pub use helper_threads::*;
pub use types::*;

use inflect_core::{
    APP_BUNDLE_ID, AppContext, AppStyles, AudioLevel, BuildInfo, DataPaths, DownloadProgress,
    EngineObserver, EngineStatus, HistoryEntry, HistoryId, HotkeyBinding, InflectError,
    InstalledModel, LanguageModels, LearnedWord, ModeId, ModeKind, ModelId, PROVIDER_PRESETS,
    ProviderConfig, ProviderId, SecretRef, Settings, StyleChoice, UpdateSettings, VocabId, copy,
    get_setting as core_get_setting, language_model, set_setting as core_set_setting,
    setting_descriptors as core_setting_descriptors,
};
use inflect_engine::{Engine, LogMode, TalkDone};
use std::path::Path;
use std::sync::Arc;

uniffi::setup_scaffolding!();

/// Gets the answer to a question while it comes, for `FfiHelperDesk::talk_part`.
#[uniffi::export(callback_interface)]
pub trait FfiAnswerParts: Send + Sync {
    /// All of it so far, at most 20 times a second.
    fn on_part(&self, text: String);
}

#[uniffi::export(callback_interface)]
pub trait FfiEngineObserver: Send + Sync {
    fn on_status_changed(&self, status: FfiEngineStatus);
    fn on_audio_level(&self, level: FfiAudioLevel);
    fn on_partial_text(&self, text: String);
    fn on_dictation_finished(&self, entry: FfiHistoryEntry);
    /// A dictation that was not pasted (see `entry.status`) was saved to History.
    fn on_dictation_saved(&self, entry: FfiHistoryEntry);
    /// A dictation was not pasted and is not in History: `entry` has the last copy of its words.
    fn on_dictation_unsaved(&self, entry: FfiHistoryEntry);
    /// See `EngineObserver`: what is said now is for Onset, what was said, and Escape at rest.
    fn on_talk_started(&self);
    fn on_talk(&self, words: String);
    /// Only the engine in Blood has the live chat and tells of it.
    fn on_chat_started(&self);
    fn on_chat_ended(&self, answers_the_rest: bool);
    fn on_escape(&self);
    /// The style of the dictation under way is known. Once per dictation while app styles are
    /// on, shortly after the key goes down.
    fn on_style_chosen(&self, choice: FfiStyleChoice);
    /// Somebody corrected a name in the text Onset had just pasted, and Onset spells it that way
    /// from now on. Never sent while a dictation runs.
    fn on_word_learned(&self, word: FfiLearnedWord);
    fn on_download_progress(&self, progress: FfiDownloadProgress);
    fn on_error(&self, error: FfiError);
}

struct ObserverBridge(Box<dyn FfiEngineObserver>);

impl EngineObserver for ObserverBridge {
    fn on_status_changed(&self, status: EngineStatus) {
        self.0.on_status_changed(status.into());
    }

    fn on_audio_level(&self, level: AudioLevel) {
        self.0.on_audio_level(level.into());
    }

    fn on_partial_text(&self, text: String) {
        self.0.on_partial_text(text);
    }

    // The Mac recording bar shows the words while the key is held.
    fn shows_live_text(&self) -> bool {
        true
    }

    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.0.on_dictation_finished(entry.into());
    }

    fn on_dictation_saved(&self, entry: HistoryEntry) {
        self.0.on_dictation_saved(entry.into());
    }

    fn on_dictation_unsaved(&self, entry: HistoryEntry) {
        self.0.on_dictation_unsaved(entry.into());
    }

    fn on_talk_started(&self) {
        self.0.on_talk_started();
    }

    fn on_talk(&self, words: String) {
        self.0.on_talk(words);
    }

    fn on_escape(&self) {
        self.0.on_escape();
    }

    fn on_style_chosen(&self, choice: StyleChoice) {
        self.0.on_style_chosen(choice.into());
    }

    fn on_word_learned(&self, word: LearnedWord) {
        self.0.on_word_learned(word.into());
    }

    fn on_download_progress(&self, progress: DownloadProgress) {
        self.0.on_download_progress(progress.into());
    }

    fn on_error(&self, error: InflectError) {
        self.0.on_error(error.into());
    }
}

#[derive(uniffi::Object)]
pub struct InflectHandle {
    engine: Engine,
}

#[uniffi::export]
impl InflectHandle {
    #[uniffi::constructor]
    pub fn new(data_dir: Option<String>) -> Result<Arc<Self>, FfiError> {
        let paths = match data_dir {
            Some(dir) if !dir.trim().is_empty() => DataPaths::from_root(dir),
            _ => DataPaths::resolve()?,
        };
        let engine = Engine::new_with_log_mode(paths, LogMode::File)?;
        Ok(Arc::new(Self { engine }))
    }

    pub fn start(&self) -> Result<(), FfiError> {
        self.engine.start()?;
        Ok(())
    }

    pub fn stop(&self) -> Result<(), FfiError> {
        self.engine.stop()?;
        Ok(())
    }

    /// Turns the shortcut off, as `stop` does, but only when no dictation is in progress and none
    /// still waits to be transcribed or saved. Returns whether it did. After `true` the app can be
    /// closed without losing words.
    pub fn stop_if_nothing_waits(&self) -> Result<bool, FfiError> {
        Ok(self.engine.stop_if_nothing_waits()?)
    }

    pub fn ensure_hotkey_active(&self) -> Result<(), FfiError> {
        self.engine.ensure_hotkey_active()?;
        Ok(())
    }

    pub fn shutdown(&self) -> Result<(), FfiError> {
        self.engine.shutdown()?;
        Ok(())
    }

    pub fn status(&self) -> FfiEngineStatus {
        self.engine.status().into()
    }

    pub fn diagnostics(&self) -> FfiDiagnosticsSnapshot {
        self.engine.diagnostics().into()
    }

    pub fn diagnostics_json(&self) -> Result<String, FfiError> {
        Ok(self.engine.diagnostics_json()?)
    }

    /// Another app came to the front: the next words go there, and so do the ones being spoken.
    /// Returns at once. The engine reads the app itself when a dictation needs it.
    pub fn app_in_front(&self, bundle_id: Option<String>, name: String) {
        self.engine.app_in_front(bundle_id, name);
    }

    /// Only the engine in Blood knows of the fields on Buddy's card.
    pub fn own_field(&self, _before_cursor: Option<String>) {}

    /// Only the engine in Blood has the live chat.
    pub fn chat_goes_on(&self) {}

    pub fn log_hotkey_arm_state(&self, state: FfiHotkeyArmState, reason: Option<String>) {
        self.engine.log_hotkey_arm_state(state.into(), reason);
    }

    pub fn log_update(&self, step: FfiUpdateStep, version: Option<String>, reason: Option<String>) {
        self.engine.log_update(step.into(), version, reason);
    }

    pub fn set_observer(&self, observer: Option<Box<dyn FfiEngineObserver>>) {
        let bridged = observer.map(|obs| Arc::new(ObserverBridge(obs)) as Arc<dyn EngineObserver>);
        self.engine.set_observer(bridged);
    }

    pub fn settings(&self) -> FfiSettings {
        self.engine.settings().into()
    }

    pub fn update_settings(&self, settings: FfiSettings) -> Result<(), FfiError> {
        self.engine.update_settings(settings.into())?;
        Ok(())
    }

    pub fn get_setting(&self, id: String) -> Result<FfiSettingValue, FfiError> {
        let settings = self.engine.settings();
        Ok(core_get_setting(&settings, &id)?.into())
    }

    pub fn set_setting(&self, id: String, value: FfiSettingValue) -> Result<(), FfiError> {
        let mut settings = self.engine.settings();
        core_set_setting(&mut settings, &id, value.into())?;
        self.engine.update_settings(settings)?;
        Ok(())
    }

    /// Asks the service that may answer questions, and answers for `FfiHelperDesk::talk_done`.
    /// Takes seconds. Only the Blood engine ends it when `_desk` does not wait for it any more.
    pub fn answer(
        &self,
        id: u64,
        system: String,
        user: String,
        _desk: Arc<helper::FfiHelperDesk>,
        parts: Box<dyn FfiAnswerParts>,
    ) -> FfiTalkDone {
        let mut on_part = |text: &str| parts.on_part(text.to_owned());
        match self.engine.answer(&system, &user, &mut on_part) {
            Ok(answer) => TalkDone::Answered { id, answer },
            Err(why) => TalkDone::NotAnswered { id, why },
        }
        .into()
    }

    pub fn list_modes(&self) -> Vec<FfiMode> {
        self.engine
            .list_modes()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    pub fn create_mode(&self, mode: FfiMode) -> Result<FfiMode, FfiError> {
        Ok(self.engine.create_mode(mode.into())?.into())
    }

    pub fn update_mode(&self, mode: FfiMode) -> Result<FfiMode, FfiError> {
        Ok(self.engine.update_mode(mode.into())?.into())
    }

    pub fn delete_mode(&self, id: String) -> Result<(), FfiError> {
        self.engine.delete_mode(&ModeId::new(id))?;
        Ok(())
    }

    pub fn list_vocab(&self) -> Result<Vec<FfiVocabEntry>, FfiError> {
        Ok(self
            .engine
            .list_vocab()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The mode Auto uses, or would use, in the app in front. Can take half a second in a browser.
    pub fn auto_here(&self) -> Result<FfiStyleChoice, FfiError> {
        Ok(self.engine.auto_here()?.into())
    }

    pub fn create_vocab(&self, entry: FfiVocabEntry) -> Result<FfiVocabEntry, FfiError> {
        Ok(self.engine.create_vocab(entry.into())?.into())
    }

    pub fn update_vocab(&self, entry: FfiVocabEntry) -> Result<FfiVocabEntry, FfiError> {
        Ok(self.engine.update_vocab(entry.into())?.into())
    }

    pub fn delete_vocab(&self, id: String) -> Result<bool, FfiError> {
        Ok(self.engine.delete_vocab(&VocabId::new(id))?)
    }

    pub fn learn_from_correction(
        &self,
        history_id: String,
        edited_text: String,
    ) -> Result<Option<FfiVocabEntry>, FfiError> {
        Ok(self
            .engine
            .learn_from_correction(&HistoryId::new(history_id), &edited_text)?
            .map(Into::into))
    }

    /// Takes back exactly what `on_word_learned` told. Returns whether it was still there.
    pub fn undo_learned(&self, word: FfiLearnedWord) -> Result<bool, FfiError> {
        Ok(self.engine.undo_learned(&word.into())?)
    }

    pub fn query_history(&self, query: FfiHistoryQuery) -> Result<Vec<FfiHistoryEntry>, FfiError> {
        Ok(self
            .engine
            .query_history(&query.into())?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn history_entry(&self, id: String) -> Result<Option<FfiHistoryEntry>, FfiError> {
        Ok(self
            .engine
            .history_entry(&HistoryId::new(id))?
            .map(Into::into))
    }

    pub fn delete_history_entry(&self, id: String) -> Result<bool, FfiError> {
        Ok(self.engine.delete_history_entry(&HistoryId::new(id))?)
    }

    pub fn clear_history(&self) -> Result<(), FfiError> {
        self.engine.clear_history()?;
        Ok(())
    }

    pub fn list_models(&self) -> Result<FfiModelList, FfiError> {
        Ok(self.engine.list_models()?.into())
    }

    pub fn catalog_models(&self) -> Result<Vec<FfiModelSpec>, FfiError> {
        Ok(self
            .engine
            .catalog_models()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn installed_models(&self) -> Result<Vec<FfiInstalledModel>, FfiError> {
        Ok(self
            .engine
            .installed_models()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn start_model_spec_download(&self, spec: FfiModelSpec) -> Result<(), FfiError> {
        self.engine.start_model_spec_download(spec.into())?;
        Ok(())
    }

    pub fn cancel_model_download(&self, id: String) -> Result<bool, FfiError> {
        Ok(self.engine.cancel_model_download(&ModelId::new(id))?)
    }

    pub fn delete_model(&self, id: String) -> Result<(), FfiError> {
        self.engine.delete_model(&ModelId::new(id))?;
        Ok(())
    }

    pub fn import_local_model(
        &self,
        path: String,
        kind: Option<FfiModelKind>,
    ) -> Result<FfiInstalledModel, FfiError> {
        Ok(self
            .engine
            .import_local_model(Path::new(&path), kind.map(Into::into))?
            .into())
    }

    pub fn model_disk_usage(&self) -> Result<FfiDiskUsage, FfiError> {
        Ok(self.engine.model_disk_usage()?.into())
    }

    pub fn lookup_huggingface_model(
        &self,
        url_or_ref: String,
    ) -> Result<FfiHuggingFaceRepo, FfiError> {
        Ok(self.engine.lookup_huggingface_model(&url_or_ref)?.into())
    }

    pub fn search_huggingface_models(
        &self,
        query: String,
        limit: u32,
    ) -> Result<Vec<FfiHuggingFaceSearchResult>, FfiError> {
        Ok(self
            .engine
            .search_huggingface_models(&query, limit as usize)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The model as it would be installed. `kind` counts when the file does not say what it is.
    pub fn describe_huggingface_candidate(
        &self,
        candidate: FfiHuggingFaceCandidate,
        kind: FfiModelKind,
    ) -> Result<FfiModelSpec, FfiError> {
        let candidate = inflect_engine::HuggingFaceCandidate::from(candidate);
        let found = self
            .engine
            .inspect_huggingface_candidate(candidate.clone())?;
        let kind = found.kind.as_model_kind().unwrap_or(kind.into());
        Ok(candidate.to_model_spec_of(kind, &found).into())
    }

    pub fn select_model(&self, id: String) -> Result<(), FfiError> {
        self.engine.select_model(&ModelId::new(id))?;
        Ok(())
    }

    pub fn create_provider(
        &self,
        config: FfiProviderConfig,
    ) -> Result<FfiProviderConfig, FfiError> {
        Ok(self.engine.create_provider(config.into())?.into())
    }

    pub fn update_provider(
        &self,
        config: FfiProviderConfig,
    ) -> Result<FfiProviderConfig, FfiError> {
        Ok(self.engine.update_provider(config.into())?.into())
    }

    pub fn delete_provider(&self, id: String) -> Result<(), FfiError> {
        self.engine.delete_provider(&ProviderId::new(id))?;
        Ok(())
    }

    pub fn test_provider(&self, id: String) -> Result<FfiConnectionVerdict, FfiError> {
        Ok(self.engine.test_provider(&ProviderId::new(id))?.into())
    }

    /// The first call reads the Keychain. Call these four away from the main thread.
    pub fn chatgpt_status(&self) -> Result<FfiChatGptStatus, FfiError> {
        Ok(self.engine.chatgpt_status()?.into())
    }

    /// The page to open in the browser. It can hold a token that names the account: open it, and
    /// neither show nor log it.
    pub fn start_chatgpt_sign_in(&self, another_account: bool) -> Result<String, FfiError> {
        Ok(self.engine.start_chatgpt_sign_in(another_account)?)
    }

    pub fn cancel_chatgpt_sign_in(&self) -> Result<(), FfiError> {
        Ok(self.engine.cancel_chatgpt_sign_in()?)
    }

    /// `false` when OpenAI did not confirm that the sign-in has ended there.
    pub fn disconnect_chatgpt(&self) -> Result<bool, FfiError> {
        Ok(self.engine.disconnect_chatgpt()?)
    }

    pub fn set_provider_api_key(&self, key_ref: String, secret: String) -> Result<(), FfiError> {
        self.engine
            .set_provider_api_key(&SecretRef::new(key_ref), &secret)?;
        Ok(())
    }

    pub fn check_permission(&self, kind: FfiPermissionKind) -> FfiPermissionState {
        self.engine.check_permission(kind.into()).into()
    }

    /// Every permission and the status from one read. The system is asked once for each
    /// permission, which `check_permission` for each and then `status` does many times over.
    /// `None` when the engine has shut down.
    pub fn access(&self) -> Option<FfiAccess> {
        let (states, status) = self.engine.access()?;
        Some(FfiAccess {
            microphone: states.microphone.into(),
            accessibility: states.accessibility.into(),
            input_monitoring: states.input_monitoring.into(),
            status: status.into(),
        })
    }

    pub fn request_permission(
        &self,
        kind: FfiPermissionKind,
    ) -> Result<FfiPermissionState, FfiError> {
        Ok(self.engine.request_permission(kind.into())?.into())
    }

    pub fn open_permission_settings(&self, kind: FfiPermissionKind) -> Result<(), FfiError> {
        self.engine.open_permission_settings(kind.into())?;
        Ok(())
    }

    pub fn list_microphones(&self) -> Result<Vec<FfiAudioDevice>, FfiError> {
        Ok(self
            .engine
            .list_microphones()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn begin_dictation(&self, trigger: FfiRecordingTrigger) -> Result<(), FfiError> {
        self.engine.begin_dictation(trigger.into())?;
        Ok(())
    }

    pub fn end_dictation(&self) -> Result<(), FfiError> {
        self.engine.end_dictation()?;
        Ok(())
    }

    pub fn cancel_dictation(&self) -> Result<(), FfiError> {
        self.engine.cancel_dictation()?;
        Ok(())
    }

    pub fn polish_text(
        &self,
        text: String,
        mode_id: Option<String>,
    ) -> Result<FfiPolishRun, FfiError> {
        let mode = mode_id.map(ModeId::new);
        Ok(self.engine.polish_text(&text, mode.as_ref(), None)?.into())
    }
}

#[uniffi::export]
pub fn core_version() -> String {
    BuildInfo::current().version.to_owned()
}

#[uniffi::export]
pub fn build_info() -> FfiBuildInfo {
    BuildInfo::current().into()
}

#[uniffi::export]
pub fn default_update_settings() -> FfiUpdateSettings {
    UpdateSettings::default().into()
}

#[uniffi::export]
pub fn releases_page_url() -> String {
    inflect_update::REPO_RELEASES_URL.to_owned()
}

#[uniffi::export]
pub fn updates_dir(data_dir: Option<String>) -> Result<String, FfiError> {
    let paths = match data_dir {
        Some(dir) if !dir.trim().is_empty() => DataPaths::from_root(dir),
        _ => DataPaths::resolve()?,
    };
    Ok(paths.updates_dir().to_string_lossy().into_owned())
}

#[uniffi::export]
pub fn check_for_update(channel: FfiUpdateChannel) -> Result<FfiUpdateCheckOutcome, FfiError> {
    let outcome = inflect_update::check_for_update(channel.into(), BuildInfo::current())?;
    Ok(outcome.into())
}

/// When the next automatic check starts after one that got its answer.
#[uniffi::export]
pub fn update_check_interval_secs(channel: FfiUpdateChannel) -> u64 {
    inflect_update::check_interval(channel.into()).as_secs()
}

/// When the next automatic check starts after `failures` in a row that got no answer.
#[uniffi::export]
pub fn update_retry_delay_secs(failures: u32) -> u64 {
    inflect_update::retry_delay(failures).as_secs()
}

#[uniffi::export]
pub fn download_update(
    update: FfiAvailableUpdate,
    staging_dir: String,
) -> Result<FfiStagedUpdate, FfiError> {
    let staged = inflect_update::download_update(
        &update.into(),
        Path::new(&staging_dir),
        BuildInfo::current(),
    )?;
    Ok(staged.into())
}

#[uniffi::export]
pub fn verify_staged_update(staged: FfiStagedUpdate) -> Result<(), FfiError> {
    inflect_update::verify_staged(&staged.into())?;
    Ok(())
}

/// The value of `warm.unload_after_idle_secs` that says "automatic".
#[uniffi::export]
pub fn automatic_idle_secs() -> u32 {
    inflect_core::WarmPolicy::AUTOMATIC
}

#[uniffi::export]
pub fn app_bundle_id() -> String {
    APP_BUNDLE_ID.to_owned()
}

/// The built-in app style rules and switch setting for a fresh install.
#[uniffi::export]
pub fn default_app_styles() -> FfiAppStyles {
    AppStyles::default().into()
}

/// The settings of a fresh install, for a shell that keeps its own copy of them.
#[uniffi::export]
pub fn default_settings() -> FfiSettings {
    Settings::default().into()
}

/// What every list of modes marks as picked: Auto, or one mode.
#[uniffi::export]
pub fn picked_mode(settings: FfiSettings) -> FfiModePick {
    Settings::from(settings).picked().into()
}

/// The settings after the user picks Auto, or one mode for every app.
#[uniffi::export]
pub fn pick_mode(settings: FfiSettings, pick: FfiModePick) -> FfiSettings {
    let mut settings = Settings::from(settings);
    settings.pick(pick.into());
    settings.into()
}

/// The mode Auto uses, or would use, in the apps no rule names.
#[uniffi::export]
pub fn other_apps_mode(settings: FfiSettings) -> String {
    Settings::from(settings).other_apps_mode().0
}

/// The settings with another mode for the apps no rule names. What is picked stays.
#[uniffi::export]
pub fn set_other_apps_mode(settings: FfiSettings, id: String) -> FfiSettings {
    let mut settings = Settings::from(settings);
    settings.set_other_apps_mode(ModeId::new(id));
    settings.into()
}

/// The mode Auto uses, or would use, in `app`.
#[uniffi::export]
pub fn auto_choice(settings: FfiSettings, app: Option<FfiAppContext>) -> FfiStyleChoice {
    let app = app.map(AppContext::from);
    Settings::from(settings).auto_choice(app.as_ref()).into()
}

/// Whether the mode cannot do what it says without the built-in language model.
#[uniffi::export]
pub fn needs_local_model(mode: FfiMode) -> bool {
    inflect_core::Mode::from(mode).needs_local_model()
}

/// Whether the selected mode, or a style a rule may choose, needs the built-in language model.
#[uniffi::export]
pub fn wants_local_model(selected: FfiMode, styles: FfiAppStyles) -> bool {
    AppStyles::from(styles).want_local_model(&selected.into())
}

#[uniffi::export]
pub fn provider_presets() -> Vec<FfiProviderPreset> {
    PROVIDER_PRESETS.iter().map(Into::into).collect()
}

#[uniffi::export]
pub fn parse_hotkey_binding(input: String) -> Result<FfiHotkeyBinding, FfiError> {
    HotkeyBinding::parse(&input)
        .map(Into::into)
        .map_err(|err| FfiError::Io {
            message: err.to_string(),
        })
}

#[uniffi::export]
pub fn format_hotkey_binding(binding: FfiHotkeyBinding) -> String {
    HotkeyBinding::from(binding).to_string()
}

#[uniffi::export]
pub fn format_hotkey_symbols(binding: FfiHotkeyBinding) -> String {
    let binding = HotkeyBinding::from(binding);
    #[cfg(target_os = "macos")]
    let binding = HotkeyBinding {
        key: binding
            .key
            .map(|key| inflect_platform::macos::layout::label(&key).unwrap_or(key)),
        ..binding
    };
    binding.display_symbols()
}

/// What is wrong with the shortcuts in `settings` together, in words for the user.
#[uniffi::export]
pub fn shortcut_problem(settings: FfiSettings) -> Option<String> {
    let checked = inflect_core::Settings::from(settings).check_shortcuts();
    checked.err().map(str::to_owned)
}

/// The name a shortcut has for a key, from the number macOS gives its place on the keyboard.
#[cfg(target_os = "macos")]
#[uniffi::export]
pub fn hotkey_key_name(key_code: u16) -> Option<String> {
    inflect_platform::macos::layout::key_name(key_code)
}

#[uniffi::export]
pub fn setting_descriptors() -> Vec<FfiSettingDescriptor> {
    core_setting_descriptors()
        .into_iter()
        .map(Into::into)
        .collect()
}

/// The languages to choose from with a speech model that lists `model_languages`, and the one in
/// use when `choice` is what the settings hold.
#[uniffi::export]
pub fn language_menu(choice: Option<String>, model_languages: Vec<String>) -> FfiLanguageMenu {
    inflect_engine::language_menu(choice.as_deref(), &model_languages).into()
}

/// What the row of "Write only my voice" says.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiOwnVoiceAbout {
    pub help: String,
    /// Whether the setting can do anything with the speech model in use.
    pub available: bool,
    /// The model it needs, in the catalog and among the installed ones.
    pub model_id: String,
}

/// `model` is the speech model in use, and `installed` the ids of the models that are there.
#[uniffi::export]
pub fn own_voice_about(
    on: bool,
    model: Option<FfiModelSpec>,
    installed: Vec<String>,
) -> FfiOwnVoiceAbout {
    let model = model.map(|model| (model.name, model.capabilities.into()));
    let model = model.as_ref().map(|(name, can)| (name.as_str(), *can));
    let model_id = inflect_core::SPEAKER_MODEL.to_owned();
    let (help, available) = copy::own_voice_about(on, model, installed.contains(&model_id));
    FfiOwnVoiceAbout {
        help,
        available,
        model_id,
    }
}

#[uniffi::export]
pub fn shared_copy() -> FfiSharedCopy {
    FfiSharedCopy {
        status_ready: copy::STATUS_READY.to_owned(),
        status_paused: copy::STATUS_PAUSED.to_owned(),
        status_listening: copy::STATUS_LISTENING.to_owned(),
        status_listening_ellipsis: copy::STATUS_LISTENING_ELLIPSIS.to_owned(),
        status_transcribing: copy::STATUS_TRANSCRIBING.to_owned(),
        status_rewriting: copy::STATUS_REWRITING.to_owned(),
        status_inserting: copy::STATUS_INSERTING.to_owned(),
        status_copying: copy::STATUS_COPYING.to_owned(),
        status_no_speech_model: copy::STATUS_NO_SPEECH_MODEL.to_owned(),
        status_no_speech_model_selected: copy::STATUS_NO_SPEECH_MODEL_SELECTED.to_owned(),
        confirm_text_inserted: copy::CONFIRM_TEXT_INSERTED.to_owned(),
        confirm_copied_to_clipboard: copy::CONFIRM_COPIED_TO_CLIPBOARD.to_owned(),
        copy: copy::COPY.to_owned(),
        history_status_not_pasted: copy::HISTORY_STATUS_NOT_PASTED.to_owned(),
        mode_auto: copy::MODE_AUTO.to_owned(),
        mode_auto_about: copy::MODE_AUTO_ABOUT.to_owned(),
        auto_apps: copy::AUTO_APPS.to_owned(),
        auto_apps_show: copy::AUTO_APPS_SHOW.to_owned(),
        auto_apps_hide: copy::AUTO_APPS_HIDE.to_owned(),
        auto_other_apps: copy::AUTO_OTHER_APPS.to_owned(),
        auto_as_other_apps: copy::AUTO_AS_OTHER_APPS.to_owned(),
        auto_add_app: copy::STYLE_ADD_APP.to_owned(),
        auto_add_app_about: copy::AUTO_ADD_APP_ABOUT.to_owned(),
        auto_choose_app: copy::STYLE_CHOOSE_APP.to_owned(),
        auto_no_apps: copy::STYLE_NO_APPS.to_owned(),
        history_status_cancelled: copy::HISTORY_STATUS_CANCELLED.to_owned(),
        history_off: copy::HISTORY_OFF.to_owned(),
        history_empty_paste: copy::HISTORY_EMPTY_PASTE.to_owned(),
        history_empty_copy: copy::HISTORY_EMPTY_COPY.to_owned(),
        undo: copy::UNDO.to_owned(),
        learn_needs_history: copy::LEARN_NEEDS_HISTORY.to_owned(),
        fix_slips_off: copy::FIX_SLIPS_OFF.to_owned(),
        paste_last_record: copy::PASTE_LAST_RECORD.to_owned(),
        fix_slips_connect: copy::FIX_SLIPS_CONNECT.to_owned(),
        language_model_offer: copy::LANGUAGE_MODEL_OFFER.to_owned(),
        language_model_without: copy::LANGUAGE_MODEL_WITHOUT.to_owned(),
        language_model_keeps_text: copy::language_model_keeps_text(),
        models_speech: copy::MODELS_SPEECH.to_owned(),
        models_rewriting: copy::MODELS_REWRITING.to_owned(),
        models_services: copy::MODELS_SERVICES.to_owned(),
        fix_slips_on: copy::FIX_SLIPS_ON.to_owned(),
        fix_slips_paused: copy::FIX_SLIPS_PAUSED.to_owned(),
        fix_slips_say: copy::FIX_SLIPS_SAY.to_owned(),
        fix_slips_type: copy::FIX_SLIPS_TYPE.to_owned(),
        fix_slips_spoken: copy::FIX_SLIPS_SPOKEN.to_owned(),
        fix_slips_written: copy::FIX_SLIPS_WRITTEN.to_owned(),
        model_change: copy::MODEL_CHANGE.to_owned(),
        model_show_less: copy::MODEL_SHOW_LESS.to_owned(),
        model_use: copy::MODEL_USE.to_owned(),
        model_download: copy::MODEL_DOWNLOAD.to_owned(),
        rewriting_times: copy::REWRITING_TIMES.to_owned(),
        model_in_use: copy::MODEL_IN_USE.to_owned(),
        model_delete: copy::MODEL_DELETE.to_owned(),
        model_delete_about: copy::MODEL_DELETE_ABOUT.to_owned(),
        service_settings: copy::SERVICE_SETTINGS.to_owned(),
        service_manage: copy::SERVICE_MANAGE.to_owned(),
        service_setup: copy::SERVICE_SETUP.to_owned(),
        service_key_about: copy::SERVICE_KEY_ABOUT.to_owned(),
        service_advanced: copy::SERVICE_ADVANCED.to_owned(),
        service_connect_one: copy::SERVICE_CONNECT_ONE.to_owned(),
        service_connect_another: copy::SERVICE_CONNECT_ANOTHER.to_owned(),
        service_choose: copy::SERVICE_CHOOSE.to_owned(),
        service_connect: copy::SERVICE_CONNECT.to_owned(),
        service_disconnect: copy::SERVICE_DISCONNECT.to_owned(),
        service_disconnect_about: copy::SERVICE_DISCONNECT_ABOUT.to_owned(),
        service_url: copy::SERVICE_URL.to_owned(),
        service_key: copy::SERVICE_KEY.to_owned(),
        service_keep_key: copy::SERVICE_KEEP_KEY.to_owned(),
        service_model: copy::SERVICE_MODEL.to_owned(),
        service_needs_url: copy::SERVICE_NEEDS_URL.to_owned(),
        service_needs_key: copy::SERVICE_NEEDS_KEY.to_owned(),
        service_needs_model: copy::SERVICE_NEEDS_MODEL.to_owned(),
        service_test: copy::SERVICE_TEST.to_owned(),
        service_testing: copy::SERVICE_TESTING.to_owned(),
        service_test_name: copy::SERVICE_TEST_NAME.to_owned(),
        service_test_about: copy::SERVICE_TEST_ABOUT.to_owned(),
        service_test_save_first: copy::SERVICE_TEST_SAVE_FIRST.to_owned(),
        service_test_passed: copy::SERVICE_TEST_PASSED.to_owned(),
        service_bad_key: copy::SERVICE_BAD_KEY.to_owned(),
        service_wrong_model: copy::SERVICE_WRONG_MODEL.to_owned(),
        service_unreachable: copy::SERVICE_UNREACHABLE.to_owned(),
        service_connected: copy::SERVICE_CONNECTED.to_owned(),
        chatgpt_plan_limits: copy::CHATGPT_PLAN_LIMITS.to_owned(),
        service_not_available: copy::SERVICE_NOT_AVAILABLE.to_owned(),
        chatgpt_continue: copy::CHATGPT_CONTINUE.to_owned(),
        chatgpt_about: copy::CHATGPT_ABOUT.to_owned(),
        chatgpt_signed_out: copy::CHATGPT_SIGNED_OUT.to_owned(),
        browser_again: copy::BROWSER_AGAIN.to_owned(),
        chatgpt_waiting: copy::CHATGPT_WAITING.to_owned(),
        chatgpt_waiting_about: copy::CHATGPT_WAITING_ABOUT.to_owned(),
        chatgpt_plan_off: copy::CHATGPT_PLAN_OFF.to_owned(),
        chatgpt_plan_off_about: copy::CHATGPT_PLAN_OFF_ABOUT.to_owned(),
        chatgpt_allow_plan: copy::CHATGPT_ALLOW_PLAN.to_owned(),
        chatgpt_sign_in_again: copy::CHATGPT_SIGN_IN_AGAIN.to_owned(),
        chatgpt_sign_in_again_about: copy::CHATGPT_SIGN_IN_AGAIN_ABOUT.to_owned(),
        chatgpt_other_account: copy::CHATGPT_OTHER_ACCOUNT.to_owned(),
        chatgpt_manage_usage: copy::CHATGPT_MANAGE_USAGE.to_owned(),
        chatgpt_usage_page: copy::CHATGPT_USAGE_PAGE.to_owned(),
        chatgpt_limit: copy::CHATGPT_LIMIT.to_owned(),
        chatgpt_limit_about: copy::CHATGPT_LIMIT_ABOUT.to_owned(),
        chatgpt_slips_cost: copy::CHATGPT_SLIPS_COST.to_owned(),
        chatgpt_test_about: copy::CHATGPT_TEST_ABOUT.to_owned(),
        chatgpt_not_revoked: copy::CHATGPT_NOT_REVOKED.to_owned(),
        mic_not_connected: copy::MIC_NOT_CONNECTED.to_owned(),
        update_ready: copy::UPDATE_READY.to_owned(),
        update_now: copy::UPDATE_NOW.to_owned(),
        update_restart: copy::UPDATE_RESTART.to_owned(),
        update_open_releases: copy::UPDATE_OPEN_RELEASES.to_owned(),
        update_dictation_unsaved: copy::UPDATE_DICTATION_UNSAVED.to_owned(),
        update_current: copy::UPDATE_CURRENT.to_owned(),
        update_stuck: copy::UPDATE_STUCK.to_owned(),
        update_goes_on: copy::UPDATE_GOES_ON.to_owned(),
        update_restarts: copy::UPDATE_RESTARTS.to_owned(),
        update_later: copy::UPDATE_LATER.to_owned(),
        update_close: copy::UPDATE_CLOSE.to_owned(),
        helper_waits: copy::HELPER_WAITS.to_owned(),
        helper_open: copy::HELPER_OPEN.to_owned(),
        helper_show: copy::HELPER_SHOW.to_owned(),
        helper_later: copy::HELPER_LATER.to_owned(),
        helper_waiting: copy::HELPER_WAITING.to_owned(),
        helper_about: copy::HELPER_ABOUT.to_owned(),
        helper_connect: copy::HELPER_CONNECT.to_owned(),
        helper_connect_title: copy::HELPER_CONNECT_TITLE.to_owned(),
        helper_connect_another: copy::HELPER_CONNECT_ANOTHER.to_owned(),
        helper_open_app: copy::HELPER_OPEN_APP.to_owned(),
        helper_address: copy::HELPER_ADDRESS.to_owned(),
        helper_address_example: copy::HELPER_ADDRESS_EXAMPLE.to_owned(),
        tool_asks: copy::TOOL_ASKS.to_owned(),
        search_key_about: copy::SEARCH_KEY_ABOUT.to_owned(),
        search_get_key: copy::SEARCH_GET_KEY.to_owned(),
        search_key_page: copy::SEARCH_KEY_PAGE.to_owned(),
        search_test_about: copy::SEARCH_TEST_ABOUT.to_owned(),
        search_disconnect_about: copy::SEARCH_DISCONNECT_ABOUT.to_owned(),
        connection_search: copy::CONNECTION_SEARCH.to_owned(),
        helper_address_about: copy::HELPER_ADDRESS_ABOUT.to_owned(),
        helper_asking: copy::HELPER_ASKING.to_owned(),
        helper_in_browser: copy::HELPER_IN_BROWSER.to_owned(),
        helper_in_browser_about: copy::HELPER_IN_BROWSER_ABOUT.to_owned(),
        helper_sign_in_again: copy::HELPER_SIGN_IN_AGAIN.to_owned(),
        helper_alerts: copy::HELPER_ALERTS.to_owned(),
        helper_alerts_about: copy::HELPER_ALERTS_ABOUT.to_owned(),
        connection_claude_code: copy::CONNECTION_CLAUDE_CODE.to_owned(),
        connection_codex: copy::CONNECTION_CODEX.to_owned(),
        helper_disconnect_about: copy::HELPER_DISCONNECT_ABOUT.to_owned(),
        helper_not_revoked: copy::HELPER_NOT_REVOKED.to_owned(),
        helper_old_system: copy::HELPER_OLD_SYSTEM.to_owned(),
        helper_not_built: copy::HELPER_NOT_BUILT.to_owned(),
        agenda_join: copy::AGENDA_JOIN.to_owned(),
        agenda_done: copy::AGENDA_DONE.to_owned(),
        agenda_stop: copy::AGENDA_STOP.to_owned(),
        agenda_more: copy::AGENDA_MORE.to_owned(),
        agenda_coming: copy::AGENDA_COMING.to_owned(),
        agenda_about: copy::AGENDA_ABOUT.to_owned(),
        agenda_allow: copy::AGENDA_ALLOW.to_owned(),
        agenda_system_settings: copy::AGENDA_SYSTEM_SETTINGS.to_owned(),
        agenda_asking: copy::AGENDA_ASKING.to_owned(),
        agenda_calendar_unasked: copy::AGENDA_CALENDAR_UNASKED.to_owned(),
        agenda_calendar_refused: copy::AGENDA_CALENDAR_REFUSED.to_owned(),
        agenda_calendar_limited: copy::AGENDA_CALENDAR_LIMITED.to_owned(),
        agenda_reminders_unasked: copy::AGENDA_REMINDERS_UNASKED.to_owned(),
        agenda_reminders_refused: copy::AGENDA_REMINDERS_REFUSED.to_owned(),
        agenda_not_done: copy::AGENDA_NOT_DONE.to_owned(),
        ask_thinking: copy::ASK_THINKING.to_owned(),
        buddy_name: copy::BUDDY_NAME.to_owned(),
        buddy_keep_open: copy::BUDDY_KEEP_OPEN.to_owned(),
        buddy_unpin: copy::BUDDY_UNPIN.to_owned(),
        buddy_follow_up: copy::BUDDY_FOLLOW_UP.to_owned(),
        chat_field: copy::CHAT_FIELD.to_owned(),
        buddy_send: copy::BUDDY_SEND.to_owned(),
        buddy_answering: copy::BUDDY_ANSWERING.to_owned(),
        talk_to_onset: copy::TALK_TO_ONSET.to_owned(),
        talk_record: copy::TALK_RECORD.to_owned(),
        answers_about: copy::ANSWERS_ABOUT.to_owned(),
        answers_connect: copy::ANSWERS_CONNECT.to_owned(),
        answers_other: copy::ANSWERS_OTHER.to_owned(),
        answers_on: copy::ANSWERS_ON.to_owned(),
    }
}

/// The label of the switch that lets this service answer questions, and what it then gets.
#[uniffi::export]
pub fn answers_with(service: String) -> String {
    copy::answers_with(&service)
}

#[uniffi::export]
pub fn answers_consent(service: FfiProviderConfig, search: Option<String>) -> String {
    let service = ProviderConfig::from(service);
    // There is one search so far, whatever its id.
    copy::answers_consent(
        &service.name,
        service.kind.own_search(),
        search.map(|_| "Parallel"),
    )
}

#[uniffi::export]
pub fn answers_use(service: String) -> String {
    copy::answers_use(&service)
}

#[uniffi::export]
pub fn connections_missing(names: Vec<String>) -> String {
    copy::connections_missing(&names)
}

#[uniffi::export]
pub fn chat_hint(shortcut: String) -> String {
    copy::chat_hint(&shortcut)
}

#[uniffi::export]
pub fn ask_hint(shortcut: String) -> String {
    copy::ask_hint(&shortcut)
}

/// The id of the connected service to suggest for answering questions.
#[uniffi::export]
pub fn suggested_answers(settings: FfiSettings) -> Option<String> {
    let settings = inflect_core::Settings::from(settings);
    settings.suggested_answers().map(|id| id.0.clone())
}

/// The words for one step of an update.
#[uniffi::export]
pub fn update_line(line: FfiUpdateLine) -> String {
    match line {
        FfiUpdateLine::CheckWaits => copy::UPDATE_CHECK_WAITS.to_owned(),
        FfiUpdateLine::Checking => copy::UPDATE_CHECKING.to_owned(),
        FfiUpdateLine::UpToDate => copy::UPDATE_UP_TO_DATE.to_owned(),
        FfiUpdateLine::Downloading { version } => copy::update_downloading(&version),
        FfiUpdateLine::Ready { version } => copy::update_ready(&version),
        FfiUpdateLine::InstallWaits { version } => copy::update_install_waits(&version),
        FfiUpdateLine::Installing { version } => copy::update_installing(&version),
        FfiUpdateLine::NewerFormat => copy::UPDATE_NEWER_FORMAT.to_owned(),
        FfiUpdateLine::CheckFailed { reason } => copy::update_check_failed(&reason),
        FfiUpdateLine::DownloadFailed { reason } => copy::update_download_failed(&reason),
        FfiUpdateLine::InstallFailed { reason } => copy::update_install_failed(&reason),
        FfiUpdateLine::ReplaceByHand => copy::UPDATE_REPLACE_BY_HAND.to_owned(),
        FfiUpdateLine::Reopen => copy::UPDATE_REOPEN.to_owned(),
        FfiUpdateLine::Done { version } => copy::update_done(&version),
    }
}

#[uniffi::export]
pub fn mode_summary(kind: FfiModeKind) -> String {
    let core: ModeKind = kind.into();
    copy::mode_summary(&core).to_owned()
}

/// The name of the control that sets the mode in `app`.
#[uniffi::export]
pub fn auto_mode_in(app: String) -> String {
    copy::auto_mode_in(&app)
}

/// Above the apps of Auto while another mode is picked.
#[uniffi::export]
pub fn auto_apps_not_in_use(mode: String) -> String {
    copy::auto_apps_not_in_use(&mode)
}

/// What Onset does in the app in front, under the modes of the menu.
#[uniffi::export]
pub fn mode_in_use(on_auto: bool, mode: String, app: Option<String>) -> String {
    copy::mode_in_use(on_auto, &mode, app.as_deref())
}

/// How a dictation in History got its mode from Auto.
#[uniffi::export]
pub fn style_origin(style: FfiStyle, rule: String, app_changed: bool) -> String {
    copy::style_origin(style.into(), &rule, app_changed)
}

/// What became of words that were not pasted, for the bar.
#[uniffi::export]
pub fn not_pasted_line(
    reason: FfiNotPastedReason,
    blocked_by: Option<String>,
    saved: bool,
) -> String {
    copy::not_pasted_line(reason.into(), blocked_by.as_deref(), saved)
}

/// Why words were not pasted, for History.
#[uniffi::export]
pub fn not_pasted_reason(reason: FfiNotPastedReason, blocked_by: Option<String>) -> String {
    copy::not_pasted_reason(reason.into(), blocked_by.as_deref())
}

#[uniffi::export]
pub fn learned_word(term: String) -> String {
    copy::learned_word(&term)
}

#[uniffi::export]
pub fn fix_word(text: String, heard: String, meant: String) -> Option<String> {
    inflect_core::fix_word(&text, &heard, &meant)
}

#[uniffi::export]
pub fn shortcut_hint(shortcut: String, activation: FfiActivation) -> String {
    copy::shortcut_hint(&shortcut, activation.into())
}

#[uniffi::export]
pub fn models_speech_about(installed: bool, in_use: bool) -> String {
    copy::models_speech_about(installed, in_use).to_owned()
}

/// What the language models on this computer can do.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLanguageModels {
    /// The one that edits in Clean and Professional. One made for dictation leaves the modes the
    /// user wrote to another that is installed.
    pub in_use: Option<String>,
    /// What the page Models says about them.
    pub about: String,
    /// What a mode says that needs one, while none follows its instructions.
    pub needed: Option<String>,
}

/// `chosen` is the model that the settings name for this computer.
#[uniffi::export]
pub fn language_models(
    installed: Vec<FfiInstalledModel>,
    chosen: Option<String>,
) -> FfiLanguageModels {
    let installed: Vec<InstalledModel> = installed.into_iter().map(Into::into).collect();
    let chosen = chosen.map(ModelId::new);
    let can = LanguageModels::of(&installed);
    FfiLanguageModels {
        in_use: language_model(&installed, chosen.as_ref(), false)
            .map(|model| model.spec.id.to_string()),
        about: copy::models_rewriting_about(can).to_owned(),
        needed: copy::language_model_needed(can).map(str::to_owned),
    }
}

/// What to show before a model with this license is downloaded, when its license asks for it.
#[uniffi::export]
pub fn model_license(license: String) -> Option<FfiModelLicense> {
    copy::model_license(&license).map(Into::into)
}

#[uniffi::export]
pub fn models_services_about(connected: bool) -> String {
    copy::models_services_about(connected).to_owned()
}

#[uniffi::export]
pub fn model_best_for(id: String) -> Option<String> {
    copy::model_best_for(&id).map(str::to_owned)
}

#[uniffi::export]
pub fn rewriting_model_about(id: String, size: String) -> Option<String> {
    copy::rewriting_model_about(&id, &size)
}

#[uniffi::export]
pub fn fix_slips_consent(name: String, replaces: Option<String>) -> String {
    copy::fix_slips_consent(&name, replaces.as_deref())
}

#[uniffi::export]
pub fn service_usage(modes: Vec<String>, fixes_slips: bool) -> String {
    copy::service_usage(&modes, fixes_slips)
}

#[uniffi::export]
pub fn helper_connected(name: String) -> String {
    copy::helper_connected(&name)
}

#[uniffi::export]
pub fn helper_more(count: u64) -> String {
    copy::helper_more(count)
}

#[uniffi::export]
pub fn helper_waiting_count(count: u64) -> String {
    copy::helper_waiting_count(count)
}

#[uniffi::export]
pub fn service_disconnect_question(name: String) -> String {
    copy::service_disconnect_question(&name)
}

/// Under a connected service: when Onset uses it.
#[uniffi::export]
pub fn service_used_for(name: String) -> String {
    copy::service_used_for(&name)
}

#[uniffi::export]
pub fn format_delivery_confirmation(
    pasted: bool,
    app_name: Option<String>,
    style: Option<FfiStyle>,
) -> String {
    copy::format_delivery_confirmation(pasted, app_name.as_deref(), style.map(Into::into))
}
