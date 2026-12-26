use super::history::HistoryCmd;
use super::lost_downloads::Download;
use super::{EngineActor, EngineMsg, ObserverEvent, Reply, next_unique_id};
use crate::engine::{HelperPids, ModelList};
use crate::log::ModelLoadKind;
use crate::vocab_store::VocabStore;
use inflect_audio::{MicAudioSource, WavAudioSource};
use inflect_core::{
    DownloadPhase, DownloadProgress, HotkeyState, HotkeyTapKind, InflectError, InstalledModel,
    LlmProvider, Mode, ModeId, ModelCapabilities, ModelId, ModelKind, ModelSpec, PolishBackend,
    ProviderConfig, ProviderId, ProviderKind, Result, SPEAKER_MODEL, SessionState, Settings,
    VocabEntry, VocabId, is_made_for_dictation, language_model,
};
use inflect_llm::ConnectionVerdict;
use inflect_models::{
    DownloadCancel, GgufInspection, HuggingFaceCandidate, HuggingFaceRepo, HuggingFaceSearchResult,
};
use inflect_text::{VocabMatcher, extract_correction, is_guard_of, teach_asked};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

impl EngineActor {
    pub(super) fn unload_cached_llm(&mut self, reason: &'static str) {
        if let Some((cfg, provider)) = self.cached_local_llm.take() {
            provider.unload();
            self.log_model_unloaded(ModelLoadKind::Llm, Some(cfg.id.to_string()), reason);
        }
        if let Some(apple) = self.apple.take() {
            apple.unload();
        }
        self.writer_loaded = false;
        self.writer_ms_per_word = None;
        self.cached_remote_llm = None;
    }

    pub(super) fn track_llm_thread(&mut self, handle: JoinHandle<()>) {
        self.llm_threads.retain(|h| !h.is_finished());
        self.llm_threads.push(handle);
    }

    pub(super) fn update_settings(&mut self, settings: Settings) -> Result<()> {
        let hotkey_changed = settings.hotkey != self.settings.hotkey;
        let model_changed = settings.speech_model != self.settings.speech_model;
        let history_policy_changed = settings.history != self.settings.history;
        let warm_changed = settings.warm != self.settings.warm;
        let own_voice_changed = settings.own_voice != self.settings.own_voice;
        let providers_changed = settings.providers != self.settings.providers;
        let next_needs_another_model = warm_changed
            || providers_changed
            || model_changed
            || settings.mode != self.settings.mode
            || settings.app_styles != self.settings.app_styles;

        if hotkey_changed {
            if self.hotkey_started {
                self.hotkey.update_binding(&settings.hotkey)?;
            } else {
                self.hotkey.validate_binding(&settings.hotkey)?;
            }
        }
        if let Err(err) = self.settings_store.save(&settings) {
            if hotkey_changed && self.hotkey_started {
                let _ = self.hotkey.update_binding(&self.settings.hotkey);
            }
            return Err(err);
        }
        if hotkey_changed && self.hotkey_started {
            let tap_kind = self
                .hotkey
                .tap_stats()
                .tap_kind
                .unwrap_or(HotkeyTapKind::ListenOnly);
            self.hotkey_state = HotkeyState::Active { tap_kind };
            self.log_hotkey_tap_created(tap_kind, &settings.hotkey);
        }
        if warm_changed && let Some(audio) = self.audio.as_mut() {
            let _ = audio.set_warm_policy(settings.warm);
        }
        if providers_changed
            || settings.warm.unload_after_idle_secs != self.settings.warm.unload_after_idle_secs
        {
            self.unload_cached_llm("settings_changed");
        }
        self.settings = settings;
        if !self.settings.learn_from_edits || !self.settings.history.enabled {
            self.learning.stop();
        }

        if model_changed
            && self.session == SessionState::Idle
            && self.loaded_model != self.settings.speech_model
        {
            // A pass on cancelled audio gives the recognizer back, and its audio waits for the
            // new model. When the pass still holds the recognizer, the next load replaces the
            // old model instead.
            self.kept.set_model(None);
            self.kept.yield_recognizer();
            if let Ok(mut stt) = self.stt.try_lock() {
                stt.unload();
                if let Some(id) = &self.loaded_model {
                    self.log_model_unloaded(
                        ModelLoadKind::Speech,
                        Some(id.to_string()),
                        "model_changed",
                    );
                }
            }
            self.loaded_model = None;
            self.loaded_capabilities = None;
            self.ensure_model_for_kept();
        }

        if model_changed
            && let Some(selected_id) = &self.settings.speech_model
            && let Ok(Some(installed)) = self.models.find_installed(selected_id)
        {
            self.schedule_speech_warm_up(&installed);
        }

        if own_voice_changed || model_changed {
            self.refresh_own_voice();
            self.own_voice_wanted();
        }

        if history_policy_changed {
            if !self.settings.history.enabled {
                self.forget_kept_dictations("history_off");
            }
            self.history.send(HistoryCmd::Policy(self.settings.history));
        }

        self.rearm_idle_unload();
        if next_needs_another_model {
            self.load_ahead();
        }
        self.emit_status_if_changed();
        Ok(())
    }

    /// A mode from the list, else a built-in mode by its id, else Clean.
    pub(super) fn resolve_mode(&self, id: &ModeId) -> Mode {
        self.settings.find_mode(id).unwrap_or_else(Mode::clean)
    }

    pub(super) fn create_mode(&mut self, mode: Mode) -> Result<Mode> {
        if mode.id.as_str().trim().is_empty() || mode.name.trim().is_empty() {
            return Err(InflectError::Io(
                "mode id and name cannot be empty".to_owned(),
            ));
        }
        if self.settings.modes.iter().any(|m| m.id == mode.id) {
            return Err(InflectError::Io(format!(
                "mode already exists: {}",
                mode.id
            )));
        }
        let mut next = self.settings.clone();
        next.modes.push(mode.clone());
        self.update_settings(next)?;
        Ok(mode)
    }

    pub(super) fn update_mode(&mut self, mode: Mode) -> Result<Mode> {
        if mode.name.trim().is_empty() {
            return Err(InflectError::Io("mode name cannot be empty".to_owned()));
        }
        let mut next = self.settings.clone();
        let Some(existing) = next.modes.iter_mut().find(|m| m.id == mode.id) else {
            return Err(InflectError::Io(format!("mode not found: {}", mode.id)));
        };
        *existing = mode.clone();
        self.update_settings(next)?;
        Ok(mode)
    }

    pub(super) fn delete_mode(&mut self, id: &ModeId) -> Result<()> {
        if self.settings.modes.len() <= 1 {
            return Err(InflectError::Io(
                "cannot delete the last remaining mode".to_owned(),
            ));
        }
        let mut next = self.settings.clone();
        let before = next.modes.len();
        next.modes.retain(|m| &m.id != id);
        if next.modes.len() == before {
            return Err(InflectError::Io(format!("mode not found: {id}")));
        }
        if &next.mode == id {
            next.mode = next.modes[0].id.clone();
        }
        if next.mode_for_other_apps.as_ref() == Some(id) {
            next.mode_for_other_apps = None;
        }
        self.update_settings(next)
    }

    pub(super) fn set_vocab_cache(&mut self, entries: Vec<VocabEntry>) {
        self.vocab_matcher = Arc::new(matcher(&entries, &self.vocab_store));
        self.vocab_entries = entries;
    }

    pub(super) fn create_vocab(&mut self, mut entry: VocabEntry) -> Result<VocabEntry> {
        if entry.term.trim().is_empty() {
            return Err(InflectError::Io(
                "vocabulary term cannot be empty".to_owned(),
            ));
        }
        if entry.id.as_str().trim().is_empty() {
            entry.id = VocabId::new(next_unique_id("vocab"));
        }
        let mut entries = self.vocab_store.list()?;
        if entries.iter().any(|existing| existing.id == entry.id) {
            return Err(InflectError::Io(format!(
                "vocabulary entry already exists: {}",
                entry.id
            )));
        }
        entries.push(entry.clone());
        self.vocab_store.save(&entries)?;
        self.set_vocab_cache(entries);
        Ok(entry)
    }

    pub(super) fn update_vocab(&mut self, mut entry: VocabEntry) -> Result<VocabEntry> {
        if entry.term.trim().is_empty() {
            return Err(InflectError::Io(
                "vocabulary term cannot be empty".to_owned(),
            ));
        }
        let mut entries = self.vocab_store.list()?;
        let Some(existing) = entries.iter_mut().find(|v| v.id == entry.id) else {
            return Err(InflectError::Io(format!(
                "vocabulary entry not found: {}",
                entry.id
            )));
        };
        // The apps do not know which words are replaced only in names.
        entry.in_names = std::mem::take(&mut existing.in_names);
        let guarded = entry.clone();
        entry.in_names.retain(|word| is_guard_of(word, &guarded));
        *existing = entry.clone();
        self.vocab_store.save(&entries)?;
        self.set_vocab_cache(entries);
        Ok(entry)
    }

    pub(super) fn delete_vocab(&mut self, id: &VocabId) -> Result<bool> {
        let mut entries = self.vocab_store.list()?;
        let before = entries.len();
        entries.retain(|v| &v.id != id);
        if entries.len() == before {
            return Ok(false);
        }
        self.vocab_store.save(&entries)?;
        self.set_vocab_cache(entries);
        Ok(true)
    }

    /// Hit counts are bookkeeping. Queue the write so it happens once the text is on its way
    /// to the app instead of in front of it.
    pub(super) fn record_vocab_hits_later(&self, ids: Vec<VocabId>) {
        if !ids.is_empty() {
            let _ = self.self_tx.send(EngineMsg::RecordVocabHits { ids });
        }
    }

    pub(super) fn record_vocab_hits(&mut self, ids: &[VocabId]) {
        if ids.is_empty() {
            return;
        }
        let Ok(mut entries) = self.vocab_store.list() else {
            return;
        };
        let mut changed = false;
        for id in ids {
            if let Some(entry) = entries.iter_mut().find(|e| &e.id == id) {
                entry.hits = entry.hits.saturating_add(1);
                changed = true;
            }
        }
        if changed && self.vocab_store.save(&entries).is_ok() {
            self.set_vocab_cache(entries);
        }
    }

    pub(super) fn learn_from_correction(
        &mut self,
        final_text: &str,
        edited_text: &str,
    ) -> Result<Option<VocabEntry>> {
        let Some(candidate) = extract_correction(final_text, edited_text)? else {
            return Ok(None);
        };

        let mut entries = self.vocab_store.list()?;
        let learned = teach_asked(&mut entries, &candidate, final_text);
        let is_it = |e: &VocabEntry| match &learned {
            Some(word) => e.id == word.entry_id,
            None => e.term.eq_ignore_ascii_case(&candidate.replacement),
        };
        if learned.is_some() {
            self.vocab_store.save(&entries)?;
            self.set_vocab_cache(entries.clone());
        }
        Ok(entries.into_iter().find(is_it))
    }

    pub(super) fn resolve_speech_model(&self) -> Result<Option<InstalledModel>> {
        if let Some(id) = &self.settings.speech_model {
            return self.models.find_installed(id);
        }
        let installed = self.models.list_installed()?;
        Ok(installed
            .into_iter()
            .find(|m| m.spec.kind == ModelKind::Speech && m.spec.recommended))
    }

    pub(super) fn apply_observed_capabilities(&self, spec: &mut ModelSpec) {
        if let Some(&caps) = self.observed_capabilities.get(&spec.id) {
            spec.capabilities = caps;
        }
    }

    pub(super) fn compute_speech_capabilities(&self) -> ModelCapabilities {
        if let Some(caps) = self.loaded_capabilities {
            return caps;
        }
        if let Ok(Some(installed)) = self.resolve_speech_model() {
            return self
                .observed_capabilities
                .get(&installed.spec.id)
                .copied()
                .unwrap_or(installed.spec.capabilities);
        }
        ModelCapabilities::default()
    }

    pub(super) fn compute_helper_pids(&self) -> HelperPids {
        let stt_worker = self.stt.lock().ok().and_then(|s| s.worker_pid());
        let llm_worker = self
            .cached_local_llm
            .as_ref()
            .and_then(|(_, p)| p.worker_pid())
            .or_else(|| self.apple.worker_pid());
        HelperPids {
            stt_worker,
            llm_worker,
        }
    }

    pub(super) fn unload_models(&mut self) -> Result<()> {
        if self.session != SessionState::Idle || self.model_load_in_flight.is_some() {
            return Err(InflectError::Stt(
                "cannot unload models while dictation is active".to_owned(),
            ));
        }
        // A pass on cancelled audio gives the recognizer back first. The audio waits.
        self.kept.set_model(None);
        self.kept.yield_recognizer();
        if let Ok(mut stt) = self.stt.lock() {
            stt.unload();
        }
        if let Some(id) = self.loaded_model.take() {
            self.log_model_unloaded(ModelLoadKind::Speech, Some(id.to_string()), "manual");
        }
        self.loaded_capabilities = None;
        if let Some(audio) = self.audio.as_mut() {
            audio.disarm();
        }
        self.unload_cached_llm("manual");
        self.idle_unload_at = None;
        self.emit_status_if_changed();
        Ok(())
    }

    pub(super) fn set_audio_wav(&mut self, path: Option<PathBuf>) -> Result<()> {
        if self.session != SessionState::Idle {
            return Err(InflectError::Audio(
                "cannot switch audio source while dictation is active".to_owned(),
            ));
        }
        if let Some(audio) = self.audio.as_mut() {
            audio.disarm();
        }
        match path {
            Some(wav) => {
                self.audio = Some(Box::new(WavAudioSource::realtime(wav)));
                self.audio_requires_mic_permission = false;
            }
            None => {
                self.audio = Some(Box::new(MicAudioSource::with_warm_policy(
                    self.settings.warm,
                )));
                self.audio_requires_mic_permission = true;
            }
        }
        self.emit_status_if_changed();
        Ok(())
    }

    pub(super) fn schedule_speech_warm_up(&mut self, installed: &InstalledModel) {
        if installed.spec.kind != ModelKind::Speech {
            return;
        }
        let path = installed.path.clone();
        if self.warmed_model_paths.contains(&path) || self.warm_up_in_flight.contains(&path) {
            return;
        }
        self.warm_up_in_flight.insert(path.clone());
        self.warm_up_threads.retain(|h| !h.is_finished());

        let stt = self.stt.clone();
        let tx = self.self_tx.clone();
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-stt-warm-up".to_owned())
            .spawn(move || {
                let ok = stt
                    .lock()
                    .map(|mut engine| engine.warm_up(&path).is_ok())
                    .unwrap_or(false);
                let _ = tx.send(EngineMsg::WarmUpFinished { path, ok });
            })
        {
            self.warm_up_threads.push(handle);
        } else {
            self.warm_up_in_flight.remove(&installed.path);
        }
    }

    pub(super) fn catalog_models(&self) -> Result<Vec<ModelSpec>> {
        let mut catalog = self.models.catalog()?;
        for spec in &mut catalog {
            self.apply_observed_capabilities(spec);
        }
        Ok(catalog)
    }

    pub(super) fn installed_models(&self) -> Result<Vec<InstalledModel>> {
        let mut installed = self.models.list_installed()?;
        for item in &mut installed {
            self.apply_observed_capabilities(&mut item.spec);
        }
        Ok(installed)
    }

    pub(super) fn list_models(&self) -> Result<ModelList> {
        let catalog = self.catalog_models()?;
        let installed = self.installed_models()?;
        Ok(ModelList { catalog, installed })
    }

    pub(super) fn start_model_download(&mut self, id: ModelId) -> Result<()> {
        if self.active_downloads.contains_key(&id) {
            return Ok(());
        }
        let catalog = self.models.catalog()?;
        if !catalog.iter().any(|s| s.id == id) {
            return Err(InflectError::NoModel);
        }
        self.lost_downloads.remove(&id);
        self.begin_download(id, None);
        Ok(())
    }

    pub(super) fn start_model_spec_download(&mut self, spec: ModelSpec) -> Result<()> {
        if self.active_downloads.contains_key(&spec.id) {
            return Ok(());
        }
        self.lost_downloads.remove(&spec.id);
        self.begin_download(spec.id.clone(), Some(spec));
        Ok(())
    }

    /// Fetches `spec`, or without one the model the catalog has under `id`.
    pub(super) fn begin_download(&mut self, id: ModelId, spec: Option<ModelSpec>) {
        let cancel = DownloadCancel::new();
        self.active_downloads
            .insert(id.clone(), Download::new(cancel.clone(), spec.clone()));

        let models = self.models.clone();
        let tx = self.self_tx.clone();
        let _ = thread::Builder::new()
            .name("inflect-download".to_owned())
            .spawn(move || {
                let mut progress_cb = |progress: DownloadProgress| {
                    if !cancel.is_cancelled() {
                        let _ = tx.send(EngineMsg::DownloadProgressUpdate { progress });
                    }
                };
                let result = match &spec {
                    Some(spec) => models.pull_spec(spec, &cancel, &mut progress_cb),
                    None => models.pull_cancellable(&id, &cancel, &mut progress_cb),
                };
                let cancelled = cancel.is_cancelled();
                let _ = tx.send(EngineMsg::DownloadFinished {
                    model_id: id,
                    cancelled,
                    result,
                });
            });
    }

    pub(super) fn cancel_model_download(&mut self, id: &ModelId) -> Result<bool> {
        let waited = self.lost_downloads.remove(id).is_some();
        if let Some(download) = self.active_downloads.get(id) {
            download.cancel.cancel();
            return Ok(true);
        }
        if waited {
            self.tell_download_failed(id.clone(), "cancelled".to_owned());
        }
        Ok(waited)
    }

    pub(super) fn handle_download_finished(
        &mut self,
        model_id: ModelId,
        cancelled: bool,
        result: Result<InstalledModel>,
    ) {
        let download = self.active_downloads.remove(&model_id);
        // One that goes on by itself says once why it stopped.
        let told = self.lost_downloads.contains_key(&model_id);
        let asked_for = !(model_id.as_str() == SPEAKER_MODEL && self.own_voice.ends_quietly());
        if cancelled {
            self.lost_downloads.remove(&model_id);
            self.tell_download_failed(model_id, "cancelled".to_owned());
        } else if let Err(err) = result {
            let message = self.failure_reason_from_error(&err).detail().to_owned();
            if let Some(download) = download {
                self.plan_lost_download(model_id.clone(), download, &err);
            }
            self.tell_download_failed(model_id, message);
            if asked_for && !told {
                self.emit_observer(ObserverEvent::Error(err));
            } else {
                self.log_observer_error(&err);
            }
        } else if let Ok(installed) = result {
            self.lost_downloads.remove(&model_id);
            self.schedule_speech_warm_up(&installed);
            self.refresh_own_voice();
        }
        self.emit_status_if_changed();
    }

    fn tell_download_failed(&self, model_id: ModelId, message: String) {
        self.emit_observer(ObserverEvent::DownloadProgress(DownloadProgress {
            model_id,
            downloaded_bytes: 0,
            total_bytes: None,
            phase: DownloadPhase::Failed { message },
        }));
    }

    pub(super) fn delete_model(&mut self, id: &ModelId) -> Result<()> {
        if self.session != SessionState::Idle && self.loaded_model.as_ref() == Some(id) {
            return Err(InflectError::Stt(
                "cannot delete speech model while dictation is active".to_owned(),
            ));
        }
        if self.loaded_model.as_ref() == Some(id)
            && let Ok(mut stt) = self.stt.lock()
        {
            stt.unload();
            self.log_model_unloaded(ModelLoadKind::Speech, Some(id.to_string()), "deleted");
            self.loaded_model = None;
            self.kept.set_model(None);
            self.loaded_capabilities = None;
            self.idle_unload_at = None;
        }
        self.observed_capabilities.remove(id);
        // The setting goes with the model it needs, and the helper lets go of the file.
        if id.as_str() == SPEAKER_MODEL && self.settings.own_voice {
            let mut next = self.settings.clone();
            next.own_voice = false;
            self.update_settings(next)?;
        }
        self.unload_cached_llm("deleted");
        // The selection changes only after a remove that succeeded. A remove that failed says
        // nothing reliable about the store: a models folder on a drive that is offline reads as
        // empty, and must not cost the user their chosen model.
        let removed = self.models.remove(id)?;
        if !removed {
            return Err(InflectError::NoModel);
        }
        if self.settings.speech_model.as_ref() == Some(id) {
            let mut next = self.settings.clone();
            next.speech_model = None;
            self.update_settings(next)?;
        } else {
            self.emit_status_if_changed();
        }
        Ok(())
    }

    pub(super) fn spawn_lookup_huggingface(
        &self,
        url_or_ref: String,
        reply: Reply<Result<HuggingFaceRepo>>,
    ) {
        let models = self.models.clone();
        let _ = thread::Builder::new()
            .name("inflect-hf-lookup".to_owned())
            .spawn(move || {
                let _ = reply.send(models.lookup_huggingface(&url_or_ref));
            });
    }

    pub(super) fn spawn_search_huggingface(
        &self,
        query: String,
        limit: usize,
        reply: Reply<Result<Vec<HuggingFaceSearchResult>>>,
    ) {
        let models = self.models.clone();
        let _ = thread::Builder::new()
            .name("inflect-hf-search".to_owned())
            .spawn(move || {
                let _ = reply.send(models.search_huggingface(&query, limit));
            });
    }

    pub(super) fn spawn_inspect_huggingface(
        &self,
        candidate: HuggingFaceCandidate,
        reply: Reply<Result<GgufInspection>>,
    ) {
        let models = self.models.clone();
        let _ = thread::Builder::new()
            .name("inflect-hf-inspect".to_owned())
            .spawn(move || {
                let _ = reply.send(models.inspect_huggingface(&candidate));
            });
    }

    pub(super) fn spawn_add_huggingface_model(
        &self,
        url_or_ref: String,
        kind: Option<ModelKind>,
        reply: Reply<Result<InstalledModel>>,
    ) {
        let models = self.models.clone();
        let tx = self.self_tx.clone();
        let _ = thread::Builder::new()
            .name("inflect-hf-add".to_owned())
            .spawn(move || {
                let res = (|| -> Result<InstalledModel> {
                    let repo = models.lookup_huggingface(&url_or_ref)?;
                    let candidate = if let Some(selected) = repo.selected {
                        selected
                    } else if repo.candidates.len() == 1 {
                        repo.candidates[0].clone()
                    } else if repo.candidates.is_empty() {
                        return Err(InflectError::Io(format!(
                            "no .gguf files found in Hugging Face repository '{}'",
                            repo.repo
                        )));
                    } else {
                        let files: Vec<&str> = repo
                            .candidates
                            .iter()
                            .take(5)
                            .map(|c| c.filename.as_str())
                            .collect();
                        return Err(InflectError::Io(format!(
                            "multiple .gguf files in '{}'; specify one file (e.g. {}:{}): {}",
                            repo.repo,
                            repo.repo,
                            files[0],
                            files.join(", ")
                        )));
                    };

                    let spec = match kind {
                        Some(explicit) => match models.inspect_huggingface(&candidate) {
                            Ok(inspection) => {
                                let mut s = candidate.to_model_spec(explicit);
                                if let Some(name) = inspection.name.filter(|n| !n.trim().is_empty())
                                {
                                    s.name = name;
                                }
                                if !inspection.languages.is_empty() {
                                    s.languages = inspection.languages;
                                }
                                if let Some(license) =
                                    inspection.license.filter(|l| !l.trim().is_empty())
                                    && s.license == "unknown"
                                {
                                    s.license = license;
                                }
                                s
                            }
                            Err(_) => candidate.to_model_spec(explicit),
                        },
                        None => {
                            let inspection = models.inspect_huggingface(&candidate)?;
                            candidate.to_model_spec_with_inspection(&inspection)?
                        }
                    };

                    let cancel = DownloadCancel::new();
                    let installed = models.pull_spec(&spec, &cancel, &mut |progress| {
                        let _ = tx.send(EngineMsg::DownloadProgressUpdate { progress });
                    })?;
                    let _ = tx.send(EngineMsg::SpeechModelInstalled {
                        installed: installed.clone(),
                    });
                    Ok(installed)
                })();
                let _ = reply.send(res);
            });
    }

    pub(super) fn select_model(&mut self, id: &ModelId) -> Result<()> {
        let Some(_installed) = self.models.find_installed(id)? else {
            return Err(InflectError::NoModel);
        };
        let mut next = self.settings.clone();
        next.speech_model = Some(id.clone());
        self.update_settings(next)
    }

    pub(super) fn create_provider(&mut self, config: ProviderConfig) -> Result<ProviderConfig> {
        if config.id.as_str().trim().is_empty() || config.name.trim().is_empty() {
            return Err(InflectError::Llm(
                "provider id and name cannot be empty".to_owned(),
            ));
        }
        if self.settings.providers.iter().any(|p| p.id == config.id) {
            return Err(InflectError::Llm(format!(
                "provider already exists: {}",
                config.id
            )));
        }
        let mut next = self.settings.clone();
        next.providers.push(config.clone());
        self.update_settings(next)?;
        Ok(config)
    }

    pub(super) fn update_provider(&mut self, config: ProviderConfig) -> Result<ProviderConfig> {
        if config.name.trim().is_empty() {
            return Err(InflectError::Llm(
                "provider name cannot be empty".to_owned(),
            ));
        }
        let mut next = self.settings.clone();
        let Some(existing) = next.providers.iter_mut().find(|p| p.id == config.id) else {
            return Err(InflectError::Llm(format!(
                "provider not found: {}",
                config.id
            )));
        };
        *existing = config.clone();
        self.update_settings(next)?;
        Ok(config)
    }

    pub(super) fn delete_provider(&mut self, id: &ProviderId) -> Result<()> {
        let mut next = self.settings.clone();
        let before = next.providers.len();
        next.providers.retain(|p| &p.id != id);
        if next.providers.len() == before {
            return Err(InflectError::Llm(format!("provider not found: {id}")));
        }
        for mode in &mut next.modes {
            if matches!(&mode.polish, PolishBackend::Llm(pid) if pid == id) {
                mode.polish = PolishBackend::Rules;
            }
        }
        self.update_settings(next)
    }

    /// The provider `id` names, with the file of its model when it runs here. `None` when there
    /// is no such provider, or no model to run it with that can follow `instructions`, when it has
    /// to.
    pub(super) fn resolve_provider_config(
        &self,
        id: &ProviderId,
        instructions: bool,
    ) -> Option<ProviderConfig> {
        let mut config = match self.settings.providers.iter().find(|p| &p.id == id) {
            Some(config) => config.clone(),
            None if id == &ProviderId::local() => ProviderConfig {
                id: ProviderId::local(),
                name: "Local Model".to_owned(),
                kind: ProviderKind::LocalLlama {
                    model: ModelId::new(""),
                },
            },
            None => return None,
        };
        if let ProviderKind::LocalLlama { model } = &mut config.kind {
            *model = self.local_model_file(model, instructions)?;
        }
        Some(config)
    }

    /// The file of the local model `named` in the settings: an installed one, or a file given by
    /// its path. When it is gone, cannot do the work, or none is named, another installed one.
    fn local_model_file(&self, named: &ModelId, instructions: bool) -> Option<ModelId> {
        let installed = self.models.list_installed().unwrap_or_default();
        let file = Path::new(named.as_str());
        if installed.iter().all(|model| model.spec.id != *named)
            && file.is_file()
            && !(instructions && is_made_for_dictation(file))
        {
            return Some(named.clone());
        }
        let model = language_model(&installed, Some(named), instructions)?;
        Some(ModelId::new(model.path.to_string_lossy().into_owned()))
    }

    pub(super) fn get_or_build_llm(
        &mut self,
        config: &ProviderConfig,
    ) -> Result<Arc<dyn LlmProvider>> {
        let is_local = matches!(config.kind, ProviderKind::LocalLlama { .. });
        let slot = if is_local {
            &self.cached_local_llm
        } else {
            &self.cached_remote_llm
        };
        if let Some((cached_cfg, provider)) = slot
            && cached_cfg == config
        {
            return Ok(Arc::clone(provider));
        }
        if is_local && let Some((old_cfg, old_provider)) = self.cached_local_llm.take() {
            old_provider.unload();
            self.writer_loaded = false;
            self.writer_ms_per_word = None;
            self.log_model_unloaded(
                ModelLoadKind::Llm,
                Some(old_cfg.id.to_string()),
                "settings_changed",
            );
        }
        let provider = self
            .llm_factory
            .build(config, self.secrets.as_ref(), self.settings.warm)?;
        if is_local {
            self.log_model_loaded(ModelLoadKind::Llm, Some(config.id.to_string()), None);
            self.cached_local_llm = Some((config.clone(), Arc::clone(&provider)));
        } else {
            self.cached_remote_llm = Some((config.clone(), Arc::clone(&provider)));
        }
        Ok(provider)
    }

    pub(super) fn spawn_test_provider(
        &self,
        id: &ProviderId,
        reply: Reply<Result<ConnectionVerdict>>,
    ) {
        // The one in use on the page Models, whatever it can do.
        let Some(config) = self.resolve_provider_config(id, false) else {
            let _ = reply.send(Err(InflectError::Llm(format!("provider not found: {id}"))));
            return;
        };
        let llm_factory = self.llm_factory.clone();
        let secrets = self.secrets.clone();
        let timeout = Duration::from_millis(u64::from(self.settings.llm_timeout_ms.max(500)));
        let _ = thread::Builder::new()
            .name("inflect-llm-test".to_owned())
            .spawn(move || {
                let verdict = llm_factory.test_connection(&config, secrets.as_ref(), timeout);
                let _ = reply.send(Ok(verdict));
            });
    }
}

/// The matcher for `entries`, which leaves the words alone that the user has put back.
pub(super) fn matcher(entries: &[VocabEntry], store: &VocabStore) -> VocabMatcher {
    VocabMatcher::compile(entries).leaving(store.put_back())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{EngineAdapters, ModelRepository};
    use crate::engine::Engine;
    use inflect_core::{DataPaths, HotkeyBinding, HotkeyEvent, HotkeyListener, ModelSource};
    use inflect_models::DiskUsage;
    use std::path::Path;
    use std::sync::Mutex;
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

    #[derive(Clone, Copy)]
    enum FakeRemoveMode {
        OkRemoved,
        ErrAfterFileGone,
        ErrWhileFilePresent,
        NotFoundFileGone,
    }

    struct FakeModelRepo {
        installed: Mutex<Option<InstalledModel>>,
        mode: Mutex<FakeRemoveMode>,
    }

    impl FakeModelRepo {
        fn new(model: InstalledModel, mode: FakeRemoveMode) -> Self {
            Self {
                installed: Mutex::new(Some(model)),
                mode: Mutex::new(mode),
            }
        }
    }

    impl ModelRepository for FakeModelRepo {
        fn catalog(&self) -> Result<Vec<ModelSpec>> {
            Ok(Vec::new())
        }
        fn list_installed(&self) -> Result<Vec<InstalledModel>> {
            Ok(self.installed.lock().unwrap().iter().cloned().collect())
        }
        fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
            Ok(self
                .installed
                .lock()
                .unwrap()
                .as_ref()
                .filter(|m| &m.spec.id == id)
                .cloned())
        }
        fn pull_cancellable(
            &self,
            _id: &ModelId,
            _cancel: &DownloadCancel,
            _on_progress: &mut dyn FnMut(DownloadProgress),
        ) -> Result<InstalledModel> {
            Err(InflectError::NotImplemented("pull".to_owned()))
        }
        fn pull_spec(
            &self,
            _spec: &ModelSpec,
            _cancel: &DownloadCancel,
            _on_progress: &mut dyn FnMut(DownloadProgress),
        ) -> Result<InstalledModel> {
            Err(InflectError::NotImplemented("pull_spec".to_owned()))
        }
        fn import_local(&self, _path: &Path, _kind: Option<ModelKind>) -> Result<InstalledModel> {
            Err(InflectError::NotImplemented("import".to_owned()))
        }
        fn remove(&self, _id: &ModelId) -> Result<bool> {
            match *self.mode.lock().unwrap() {
                FakeRemoveMode::OkRemoved => {
                    *self.installed.lock().unwrap() = None;
                    Ok(true)
                }
                FakeRemoveMode::ErrAfterFileGone => {
                    *self.installed.lock().unwrap() = None;
                    Err(InflectError::Io("manifest save failed".to_owned()))
                }
                FakeRemoveMode::ErrWhileFilePresent => {
                    Err(InflectError::Io("file locked".to_owned()))
                }
                FakeRemoveMode::NotFoundFileGone => {
                    *self.installed.lock().unwrap() = None;
                    Ok(false)
                }
            }
        }
        fn disk_usage(&self) -> Result<DiskUsage> {
            Ok(DiskUsage::default())
        }
        fn lookup_huggingface(&self, _url_or_ref: &str) -> Result<HuggingFaceRepo> {
            Err(InflectError::NotImplemented("hf".to_owned()))
        }
        fn search_huggingface(
            &self,
            _query: &str,
            _limit: usize,
        ) -> Result<Vec<HuggingFaceSearchResult>> {
            Err(InflectError::NotImplemented("hf".to_owned()))
        }
        fn inspect_huggingface(&self, _candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
            Err(InflectError::NotImplemented("hf".to_owned()))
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

    // Failure modes covered:
    // 1. Engine clears speech_model after a remove that failed, whatever the store looks like.
    // 2. Engine keeps speech_model selected after a remove that succeeded.
    #[test]
    fn delete_model_clears_the_selection_only_after_a_remove_that_succeeded() {
        let target = ModelId::new("selected-speech");

        for (label, mode, expect_ok, expect_cleared) in [
            ("ok-removed", FakeRemoveMode::OkRemoved, true, true),
            (
                "err-file-gone",
                FakeRemoveMode::ErrAfterFileGone,
                false,
                false,
            ),
            (
                "err-file-present",
                FakeRemoveMode::ErrWhileFilePresent,
                false,
                false,
            ),
            (
                "not-found-file-gone",
                FakeRemoveMode::NotFoundFileGone,
                false,
                false,
            ),
        ] {
            let root = temp_home(label);
            let paths = DataPaths::from_root(&root);
            let model = sample_installed(&root, target.as_str());
            let mut adapters = EngineAdapters::default_for_paths(&paths);
            adapters.hotkey = Box::new(NoopHotkey);
            adapters.models = Arc::new(FakeModelRepo::new(model, mode));

            let engine = Engine::with_adapters(paths, adapters).expect("engine");
            engine.select_model(&target).expect("select");
            assert_eq!(engine.settings().speech_model.as_ref(), Some(&target));

            let res = engine.delete_model(&target);
            assert_eq!(res.is_ok(), expect_ok, "case {label}: {res:?}");
            assert_eq!(
                engine.settings().speech_model.is_none(),
                expect_cleared,
                "case {label}: speech_model={:?}",
                engine.settings().speech_model
            );

            engine.shutdown().expect("shutdown");
            let _ = std::fs::remove_dir_all(&root);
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
    // 2. A models folder that cannot be read does the same.
    // 3. A models folder that can be listed but not searched (mode 0400) lists its names while
    //    every lookup inside it fails, and reads as holding no manifest and no model.
    // 4. A model file in a folder that cannot be searched reads as missing.
    // 5. A manifest that is a link into an offline volume reads as no manifest at all.
    // 6. A readable folder that no longer holds the model: the remove still failed, so the
    //    selection stays, as it does on every failed remove. The app then reports that there is
    //    no speech model and the user picks one.
    // 7. A remove that succeeds on the real store clears the selection.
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

        #[cfg(unix)]
        for (case, mode, subdir) in [
            ("2. the models folder cannot be read", 0o000, None),
            (
                "3. the models folder can be listed but not searched",
                0o400,
                None,
            ),
            (
                "4. the model's own folder cannot be searched",
                0o000,
                Some("sub"),
            ),
        ] {
            let (root, models_dir, engine) = engine_with_selected_model("denied", &target, subdir);
            let folder = subdir.map_or_else(|| models_dir.clone(), |sub| models_dir.join(sub));
            if let Some((res, kept)) =
                delete_with_folder_mode(&engine, &target, &folder, mode, &folder.join(&file_name))
            {
                assert!(
                    std::fs::metadata(folder.join(&file_name)).is_ok(),
                    "{case}: the model file must still be there"
                );
                assert!(res.is_err(), "{case}: {res:?}");
                assert_eq!(
                    kept.as_ref(),
                    Some(&target),
                    "{case}: the selection must stay while the model file is still there"
                );
            }
            engine.shutdown().expect("shutdown");
            let _ = std::fs::remove_dir_all(&root);
        }

        // 5. The manifest is a link into a volume that is offline: the link is there, its target
        // is not, and the model file sits in the models folder all along.
        #[cfg(unix)]
        {
            let (root, models_dir, engine) = engine_with_selected_model("linked", &target, None);
            let manifest = models_dir.join("manifest.json");
            let volume = root.join("volume");
            std::fs::create_dir_all(&volume).expect("volume");
            std::fs::rename(&manifest, volume.join("manifest.json")).expect("move the manifest");
            std::os::unix::fs::symlink(volume.join("manifest.json"), &manifest)
                .expect("link the manifest");
            std::fs::rename(&volume, root.join("volume.offline")).expect("take the volume offline");
            let res = engine.delete_model(&target);
            assert!(
                models_dir.join(&file_name).is_file(),
                "linked manifest: the model file must still be there"
            );
            assert!(res.is_err(), "linked manifest: {res:?}");
            assert_eq!(
                engine.settings().speech_model.as_ref(),
                Some(&target),
                "a manifest that cannot be reached must not clear the selection"
            );
            engine.shutdown().expect("shutdown");
            let _ = std::fs::remove_dir_all(&root);
        }

        // 6. The folder can be read, and the model is gone from it.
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

        // 7. Nothing is wrong: the model is removed and the selection goes with it.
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
}
