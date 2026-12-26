//! A model download that lost its network goes on by itself, where it stopped.

use super::EngineActor;
use inflect_core::{
    DownloadPhase, DownloadProgress, InflectError, ModelId, ModelSpec, SPEAKER_MODEL, WebFault,
};
use inflect_models::DownloadCancel;
use std::time::Instant;

pub(super) struct Download {
    pub(super) cancel: DownloadCancel,
    /// Asked for again after the cancel: what to fetch once this one has ended.
    pub(super) then: Option<Option<ModelSpec>>,
    /// What to fetch, for a model the catalog does not have.
    spec: Option<ModelSpec>,
    first_bytes: Option<u64>,
    /// Bytes came.
    moved: bool,
    /// All of it came. What is wrong after that is wrong with the file.
    complete: bool,
}

impl Download {
    pub(super) fn new(cancel: DownloadCancel, spec: Option<ModelSpec>) -> Self {
        Self {
            cancel,
            then: None,
            spec,
            first_bytes: None,
            moved: false,
            complete: false,
        }
    }
}

pub(super) struct LostDownload {
    spec: Option<ModelSpec>,
    /// How often in a row it was lost without a byte in between.
    times: usize,
    /// When it goes on. Empty while it does.
    again: Option<Instant>,
}

impl EngineActor {
    /// Whether `id` is on its way. One that was cancelled and has not ended yet is fetched again
    /// after it, as `spec` says.
    pub(super) fn is_downloading(&mut self, id: &ModelId, spec: Option<&ModelSpec>) -> bool {
        let Some(download) = self.active_downloads.get_mut(id) else {
            return false;
        };
        if download.cancel.is_cancelled() {
            download.then = Some(spec.cloned());
        }
        true
    }

    pub(super) fn download_progressed(&mut self, progress: &DownloadProgress) {
        let Some(download) = self.active_downloads.get_mut(&progress.model_id) else {
            return;
        };
        match progress.phase {
            DownloadPhase::Downloading => {
                let first = *download
                    .first_bytes
                    .get_or_insert(progress.downloaded_bytes);
                download.moved |= progress.downloaded_bytes > first;
            }
            DownloadPhase::Verifying => download.complete = true,
            _ => {}
        }
    }

    /// Plans the next try after `error`, unless the network was not the reason. The speaker model
    /// is tried once at each start, see `own_voice.rs`.
    pub(super) fn plan_lost_download(
        &mut self,
        id: ModelId,
        download: Download,
        error: &InflectError,
    ) {
        let lost = self.lost_downloads.remove(&id);
        let network = matches!(error, InflectError::Network(text)
            if WebFault::of(text) != WebFault::NotTrusted);
        if !network || download.complete || id.as_str() == SPEAKER_MODEL {
            return;
        }
        let times = match lost {
            Some(lost) if !download.moved => lost.times,
            _ => 0,
        };
        if let Some(delay) = self.models.retry_delays().get(times) {
            let planned = LostDownload {
                spec: download.spec,
                times: times + 1,
                again: Some(Instant::now() + *delay),
            };
            self.lost_downloads.insert(id, planned);
        }
    }

    pub(super) fn next_lost_download(&self) -> Option<Instant> {
        self.lost_downloads.values().filter_map(|l| l.again).min()
    }

    pub(super) fn take_up_lost_downloads(&mut self, now: Instant) {
        let due: Vec<_> = self
            .lost_downloads
            .iter_mut()
            .filter_map(|(id, lost)| {
                lost.again.take_if(|at| now >= *at)?;
                Some((id.clone(), lost.spec.clone()))
            })
            .collect();
        for (id, spec) in due {
            self.begin_download(id, spec);
        }
    }
}
