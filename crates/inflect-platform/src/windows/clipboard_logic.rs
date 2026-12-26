use inflect_core::{APP_BUNDLE_ID, DeliveryOutcome, InflectError, PasteBehavior, Result};
use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const PASTEBOARD_ENV: &str = "INFLECT_PASTEBOARD";
pub const DEFAULT_RESTORE_DELAY: Duration = Duration::from_millis(250);
pub const RESTORE_RETRY_GIVE_UP: Duration = Duration::from_secs(2);
pub const RESTORE_RETRY_INITIAL_BACKOFF: Duration = Duration::from_millis(20);
pub const RESTORE_RETRY_MAX_BACKOFF: Duration = Duration::from_millis(50);
pub const MAX_FORMAT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_CAPTURE_BUDGET: Duration = Duration::from_millis(30);
pub const OPEN_CLIPBOARD_MAX_WAIT: Duration = Duration::from_millis(100);

pub const CF_TEXT: u32 = 1;
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_OEMTEXT: u32 = 7;
pub const CF_DIB: u32 = 8;
pub const CF_PALETTE: u32 = 9;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_HDROP: u32 = 15;
pub const CF_LOCALE: u32 = 16;
pub const CF_DIBV5: u32 = 17;
pub const CF_OWNERDISPLAY: u32 = 0x0080;
pub const CF_DSPTEXT: u32 = 0x0081;
pub const CF_DSPBITMAP: u32 = 0x0082;
pub const CF_DSPMETAFILEPICT: u32 = 0x0083;
pub const CF_DSPENHMETAFILE: u32 = 0x008E;
pub const CF_PRIVATEFIRST: u32 = 0x0200;
pub const CF_PRIVATELAST: u32 = 0x02FF;
pub const CF_GDIOBJFIRST: u32 = 0x0300;
pub const CF_GDIOBJLAST: u32 = 0x03FF;
pub const REGISTERED_FORMAT_MIN: u32 = 0xC000;
pub const REGISTERED_FORMAT_MAX: u32 = 0xFFFF;

pub const EXCLUDE_FROM_MONITOR_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const CAN_INCLUDE_IN_HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";
pub const CAN_UPLOAD_TO_CLOUD_FORMAT: &str = "CanUploadToCloudClipboard";
pub const PASTE_GENERATION_FORMAT: &str = "app.onset.paste-generation";

const PASTE_GENERATION_MAGIC: &[u8; 4] = b"ONSG";
const PRIVATE_PASTEBOARDS_DIR: &str = "onset-pasteboards";
static TMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumeratedFormat {
    pub id: u32,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedFormat {
    pub id: u32,
    pub name: Option<String>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnapshotCompleteness {
    /// Clipboard enumeration succeeded and found no user formats.
    #[default]
    EmptyClipboard,
    /// All non-internal formats were captured within byte and time budgets.
    Complete,
    /// At least one usable format was captured, while others were skipped, oversized, or timed out.
    Partial,
    /// Clipboard was non-empty (or enumeration failed) and no usable format was captured.
    Uncaptured,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub formats: Vec<CapturedFormat>,
    pub truncated: bool,
    pub completeness: SnapshotCompleteness,
}

impl ClipboardSnapshot {
    pub fn empty() -> Self {
        Self {
            formats: Vec::new(),
            truncated: false,
            completeness: SnapshotCompleteness::EmptyClipboard,
        }
    }

    pub fn uncaptured() -> Self {
        Self {
            formats: Vec::new(),
            truncated: true,
            completeness: SnapshotCompleteness::Uncaptured,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.formats.is_empty()
    }

    pub fn should_restore(&self) -> bool {
        !self.formats.is_empty() || self.completeness == SnapshotCompleteness::EmptyClipboard
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardRetryPolicy {
    pub max_total_wait: Duration,
}

impl Default for ClipboardRetryPolicy {
    fn default() -> Self {
        Self {
            max_total_wait: OPEN_CLIPBOARD_MAX_WAIT,
        }
    }
}

impl ClipboardRetryPolicy {
    pub fn next_delay(&self, failed_attempts: u32, elapsed: Duration) -> Option<Duration> {
        if failed_attempts == 0 {
            return Some(Duration::ZERO);
        }
        if elapsed >= self.max_total_wait {
            return None;
        }
        let shift = (failed_attempts - 1).min(4);
        let backoff_ms = (1u64 << shift).min(10);
        let remaining = self.max_total_wait.saturating_sub(elapsed);
        let delay = Duration::from_millis(backoff_ms).min(remaining);
        (!delay.is_zero()).then_some(delay)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteboardTarget {
    SystemClipboard,
    PrivateFile(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOptions {
    pub exclude_from_history: bool,
    pub paste_generation: Option<u64>,
}

impl WriteOptions {
    pub const fn with_generation(mut self, generation: u64) -> Self {
        self.paste_generation = Some(generation);
        self
    }
}

pub fn encode_paste_generation(pid: u32, generation: u64) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(PASTE_GENERATION_MAGIC);
    out[4..8].copy_from_slice(&pid.to_le_bytes());
    out[8..16].copy_from_slice(&generation.to_le_bytes());
    out
}

pub fn decode_paste_generation(bytes: &[u8], expected_pid: u32) -> Option<u64> {
    if bytes.len() < 16 || &bytes[..4] != PASTE_GENERATION_MAGIC {
        return None;
    }
    let pid = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if pid != expected_pid {
        return None;
    }
    let generation = u64::from_le_bytes([
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
    ]);
    (generation != 0).then_some(generation)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreRetryConfig {
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub give_up_window: Duration,
}

impl Default for RestoreRetryConfig {
    fn default() -> Self {
        Self {
            initial_backoff: RESTORE_RETRY_INITIAL_BACKOFF,
            max_backoff: RESTORE_RETRY_MAX_BACKOFF,
            give_up_window: RESTORE_RETRY_GIVE_UP,
        }
    }
}

impl RestoreRetryConfig {
    pub fn backoff_for_attempt(&self, attempt: u32) -> Duration {
        let shift = attempt.saturating_sub(1).min(4);
        let factor = 1u32 << shift;
        self.initial_backoff
            .saturating_mul(factor)
            .min(self.max_backoff)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreSchedule {
    InFlight,
    Scheduled {
        due_at: Instant,
        give_up_at: Instant,
        retry_attempts: u32,
    },
}

/// Whose content the clipboard holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardContent {
    /// The words of this paste.
    Paste(u64),
    Empty,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRestore {
    pub generation: u64,
    pub written_seq: u32,
    pub schedule: RestoreSchedule,
    /// A restore failed. It may have emptied the clipboard first, which also took the mark of
    /// the paste away.
    pub failed_before: bool,
}

impl PendingRestore {
    /// Whether putting the old content back takes nothing of the user's away.
    fn may_replace(&self, content: ClipboardContent) -> bool {
        match content {
            ClipboardContent::Paste(generation) => generation == self.generation,
            ClipboardContent::Empty => self.failed_before,
            ClipboardContent::Other => false,
        }
    }
}

#[derive(Debug, Default)]
pub struct RestoreStateMachine {
    pub generation: u64,
    pub preserved_snapshot: Option<ClipboardSnapshot>,
    pub pending: Option<PendingRestore>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotAction {
    ReusePreserved,
    CaptureFresh,
    DropPreserved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreDecision {
    Restore(ClipboardSnapshot),
    SkipUserChanged,
    SkipUncaptured,
    NothingPending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerStep {
    Exit,
    WaitIndefinite,
    Wait(Duration),
    AttemptRestore { generation: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusyRestoreAction {
    RetryAfter(Duration),
    GaveUp,
    StaleGeneration,
}

impl RestoreStateMachine {
    pub fn next_generation(&mut self) -> u64 {
        let next = self.generation.wrapping_add(1);
        self.generation = if next == 0 { 1 } else { next };
        self.generation
    }

    pub fn decide_snapshot(
        &self,
        content: ClipboardContent,
        restore_clipboard: bool,
    ) -> SnapshotAction {
        if !restore_clipboard {
            return SnapshotAction::DropPreserved;
        }
        let can_reuse = self
            .preserved_snapshot
            .as_ref()
            .is_some_and(ClipboardSnapshot::should_restore)
            && self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.may_replace(content));
        if can_reuse {
            SnapshotAction::ReusePreserved
        } else {
            SnapshotAction::CaptureFresh
        }
    }

    pub fn record_in_flight(
        &mut self,
        generation: u64,
        captured: Option<ClipboardSnapshot>,
        written_seq: u32,
        restore_clipboard: bool,
    ) {
        if restore_clipboard {
            if let Some(snapshot) = captured {
                self.preserved_snapshot = Some(snapshot);
            }
            self.pending = Some(PendingRestore {
                generation,
                written_seq,
                schedule: RestoreSchedule::InFlight,
                failed_before: false,
            });
        } else {
            self.preserved_snapshot = None;
            self.pending = None;
        }
    }

    pub fn schedule_restore(
        &mut self,
        generation: u64,
        now: Instant,
        restore_delay: Duration,
        give_up_window: Duration,
    ) -> bool {
        let Some(pending) = self.pending.as_mut() else {
            return false;
        };
        if pending.generation != generation {
            return false;
        }
        let due_at = now + restore_delay;
        pending.schedule = RestoreSchedule::Scheduled {
            due_at,
            give_up_at: due_at + give_up_window,
            retry_attempts: 0,
        };
        true
    }

    pub fn record_write(
        &mut self,
        captured: Option<ClipboardSnapshot>,
        written_seq: u32,
        restore_clipboard: bool,
        now: Instant,
        restore_delay: Duration,
    ) -> u64 {
        let generation = self.next_generation();
        self.record_in_flight(generation, captured, written_seq, restore_clipboard);
        if restore_clipboard {
            self.schedule_restore(generation, now, restore_delay, RESTORE_RETRY_GIVE_UP);
        }
        generation
    }

    pub fn cancel_if_generation(&mut self, generation: u64) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.generation == generation)
        {
            self.pending = None;
            self.preserved_snapshot = None;
            true
        } else {
            false
        }
    }

    pub fn clear_on_spawn_failure(&mut self) {
        self.pending = None;
        self.preserved_snapshot = None;
    }

    pub fn next_worker_step(&self, now: Instant) -> WorkerStep {
        let Some(pending) = self.pending.as_ref() else {
            return WorkerStep::Exit;
        };
        match pending.schedule {
            RestoreSchedule::InFlight => WorkerStep::WaitIndefinite,
            RestoreSchedule::Scheduled { due_at, .. } => {
                if now < due_at {
                    WorkerStep::Wait(due_at - now)
                } else {
                    WorkerStep::AttemptRestore {
                        generation: pending.generation,
                    }
                }
            }
        }
    }

    pub fn on_restore_busy(
        &mut self,
        generation: u64,
        now: Instant,
        retry_cfg: RestoreRetryConfig,
    ) -> BusyRestoreAction {
        let Some(pending) = self.pending.as_mut() else {
            return BusyRestoreAction::StaleGeneration;
        };
        if pending.generation != generation {
            return BusyRestoreAction::StaleGeneration;
        }
        let RestoreSchedule::Scheduled {
            give_up_at,
            retry_attempts,
            ..
        } = pending.schedule
        else {
            return BusyRestoreAction::StaleGeneration;
        };
        if now >= give_up_at {
            self.pending = None;
            self.preserved_snapshot = None;
            return BusyRestoreAction::GaveUp;
        }
        let next_attempt = retry_attempts.saturating_add(1);
        let backoff = retry_cfg.backoff_for_attempt(next_attempt);
        let remaining = give_up_at.saturating_duration_since(now);
        let wait = backoff.min(remaining);
        pending.schedule = RestoreSchedule::Scheduled {
            due_at: now + wait,
            give_up_at,
            retry_attempts: next_attempt,
        };
        BusyRestoreAction::RetryAfter(wait)
    }

    pub fn requeue_failed_restore(
        &mut self,
        mut pending: PendingRestore,
        snapshot: ClipboardSnapshot,
        now: Instant,
        retry_cfg: RestoreRetryConfig,
    ) -> BusyRestoreAction {
        if self.pending.is_some() {
            return BusyRestoreAction::StaleGeneration;
        }
        let RestoreSchedule::Scheduled {
            give_up_at,
            retry_attempts,
            ..
        } = pending.schedule
        else {
            return BusyRestoreAction::StaleGeneration;
        };
        if now >= give_up_at {
            return BusyRestoreAction::GaveUp;
        }
        let next_attempt = retry_attempts.saturating_add(1);
        let backoff = retry_cfg.backoff_for_attempt(next_attempt);
        let remaining = give_up_at.saturating_duration_since(now);
        let wait = backoff.min(remaining);
        pending.schedule = RestoreSchedule::Scheduled {
            due_at: now + wait,
            give_up_at,
            retry_attempts: next_attempt,
        };
        pending.failed_before = true;
        self.pending = Some(pending);
        self.preserved_snapshot = Some(snapshot);
        BusyRestoreAction::RetryAfter(wait)
    }

    pub fn take_restore_if_generation(
        &mut self,
        generation: u64,
        content: ClipboardContent,
    ) -> RestoreDecision {
        if !self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.generation == generation)
        {
            return RestoreDecision::NothingPending;
        }
        let pending = self.pending.take().expect("checked pending above");
        let snapshot = self
            .preserved_snapshot
            .take()
            .unwrap_or_else(ClipboardSnapshot::empty);
        if !pending.may_replace(content) {
            return RestoreDecision::SkipUserChanged;
        }
        if !snapshot.should_restore() {
            return RestoreDecision::SkipUncaptured;
        }
        RestoreDecision::Restore(snapshot)
    }

    pub fn take_restore_entry_if_generation(
        &mut self,
        generation: u64,
        content: ClipboardContent,
    ) -> Option<(PendingRestore, ClipboardSnapshot)> {
        if !self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.generation == generation)
        {
            return None;
        }
        let pending = self.pending.take().expect("checked pending above");
        let snapshot = self
            .preserved_snapshot
            .take()
            .unwrap_or_else(ClipboardSnapshot::empty);
        if !pending.may_replace(content) || !snapshot.should_restore() {
            return None;
        }
        Some((pending, snapshot))
    }

    pub fn take_due_restore(
        &mut self,
        now: Instant,
        content: ClipboardContent,
    ) -> Option<RestoreDecision> {
        let generation = match self.pending.as_ref()?.schedule {
            RestoreSchedule::Scheduled { due_at, .. } if now >= due_at => {
                self.pending.as_ref()?.generation
            }
            _ => return None,
        };
        Some(self.take_restore_if_generation(generation, content))
    }

    pub fn take_due_for_worker(
        &mut self,
        generation: u64,
        now: Instant,
        content: ClipboardContent,
    ) -> Option<(PendingRestore, ClipboardSnapshot)> {
        let is_due = self.pending.as_ref().is_some_and(|pending| {
            pending.generation == generation
                && matches!(
                    pending.schedule,
                    RestoreSchedule::Scheduled { due_at, .. } if now >= due_at
                )
        });
        if !is_due {
            return None;
        }
        let pending = self.pending.take().expect("checked pending above");
        let snapshot = self
            .preserved_snapshot
            .take()
            .unwrap_or_else(ClipboardSnapshot::empty);
        if !pending.may_replace(content) || !snapshot.should_restore() {
            return None;
        }
        Some((pending, snapshot))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardOpenOutcome {
    Opened,
    Busy,
}

pub trait RestoreWorkerOps: Send + Sync + 'static {
    fn try_with_clipboard(
        &self,
        f: impl FnOnce(ClipboardContent, &mut dyn FnMut(&ClipboardSnapshot) -> Result<()>),
    ) -> ClipboardOpenOutcome;

    fn spawn_worker(&self, task: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        thread::Builder::new()
            .name("inflect-cb-restore".to_owned())
            .spawn(task)
            .map(|_| ())
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug)]
pub struct RestoreCoordinator<Ops: RestoreWorkerOps> {
    pub state: Mutex<RestoreStateMachine>,
    cvar: Condvar,
    worker_running: AtomicBool,
    retry_config: RestoreRetryConfig,
    ops: Ops,
}

impl<Ops: RestoreWorkerOps> RestoreCoordinator<Ops> {
    pub fn new(ops: Ops) -> Self {
        Self::with_retry_config(ops, RestoreRetryConfig::default())
    }

    pub fn with_retry_config(ops: Ops, retry_config: RestoreRetryConfig) -> Self {
        Self {
            state: Mutex::new(RestoreStateMachine::default()),
            cvar: Condvar::new(),
            worker_running: AtomicBool::new(false),
            retry_config,
            ops,
        }
    }

    pub fn retry_config(&self) -> RestoreRetryConfig {
        self.retry_config
    }

    pub fn arm_worker(self: &Arc<Self>) {
        {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.pending.is_none() {
                return;
            }
            if self.worker_running.swap(true, Ordering::AcqRel) {
                self.cvar.notify_all();
                return;
            }
        }

        let coordinator = Arc::clone(self);
        let spawn = self
            .ops
            .spawn_worker(Box::new(move || coordinator.worker_loop()));
        if spawn.is_err() {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.clear_on_spawn_failure();
            self.worker_running.store(false, Ordering::Release);
            self.cvar.notify_all();
        }
    }

    pub fn notify_state_changed(&self) {
        let _guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.cvar.notify_all();
    }

    pub fn wait_idle(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while self.worker_running.load(Ordering::Acquire) || guard.pending.is_some() {
            guard = self.cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn worker_loop(self: Arc<Self>) {
        loop {
            let generation = {
                let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                match guard.next_worker_step(self.ops.now()) {
                    WorkerStep::Exit => {
                        self.worker_running.store(false, Ordering::Release);
                        self.cvar.notify_all();
                        return;
                    }
                    WorkerStep::WaitIndefinite => {
                        drop(self.cvar.wait(guard).unwrap_or_else(|e| e.into_inner()));
                        continue;
                    }
                    WorkerStep::Wait(wait) => {
                        drop(
                            self.cvar
                                .wait_timeout(guard, wait)
                                .unwrap_or_else(|e| e.into_inner()),
                        );
                        continue;
                    }
                    WorkerStep::AttemptRestore { generation } => generation,
                }
            };

            let mut failed_restore: Option<(PendingRestore, ClipboardSnapshot)> = None;
            let open_res = self.ops.try_with_clipboard(|content, apply_restore| {
                let now = self.ops.now();
                let taken = {
                    let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.take_due_for_worker(generation, now, content)
                };
                if let Some((pending, snapshot)) = taken
                    && apply_restore(&snapshot).is_err()
                {
                    failed_restore = Some((pending, snapshot));
                }
            });

            if open_res == ClipboardOpenOutcome::Busy {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let _ = guard.on_restore_busy(generation, self.ops.now(), self.retry_config);
            } else if let Some((pending, snapshot)) = failed_restore {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let _ = guard.requeue_failed_restore(
                    pending,
                    snapshot,
                    self.ops.now(),
                    self.retry_config,
                );
            }
        }
    }
}

pub fn encode_utf16_clipboard(text: &str) -> Result<Vec<u8>> {
    if text.contains('\0') {
        return Err(InflectError::Deliver(
            "clipboard text cannot contain embedded NUL characters".to_owned(),
        ));
    }
    let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
    let mut prev_cr = false;
    for unit in text.encode_utf16() {
        if unit == u16::from(b'\n') && !prev_cr {
            bytes.extend_from_slice(&u16::from(b'\r').to_le_bytes());
        }
        bytes.extend_from_slice(&unit.to_le_bytes());
        prev_cr = unit == u16::from(b'\r');
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    Ok(bytes)
}

pub fn resolve_cached_format_id(slot: &AtomicU32, register: impl FnOnce() -> u32) -> u32 {
    let cached = slot.load(Ordering::Relaxed);
    if cached != 0 {
        return cached;
    }
    let id = register();
    if id != 0 {
        slot.store(id, Ordering::Relaxed);
    }
    id
}

pub fn is_hglobal_clipboard_format(format_id: u32) -> bool {
    matches!(
        format_id,
        CF_TEXT
            | CF_OEMTEXT
            | CF_UNICODETEXT
            | CF_LOCALE
            | CF_HDROP
            | CF_DIB
            | CF_DIBV5
            | REGISTERED_FORMAT_MIN..=REGISTERED_FORMAT_MAX
    )
}

pub fn trim_captured_format_bytes(format_id: u32, mut bytes: Vec<u8>) -> Vec<u8> {
    match format_id {
        CF_UNICODETEXT => {
            if let Some(nul_idx) = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .position(|&[lo, hi]| lo == 0 && hi == 0)
            {
                bytes.truncate((nul_idx + 1) * 2);
            }
        }
        CF_TEXT | CF_OEMTEXT => {
            if let Some(nul_idx) = bytes.iter().position(|&b| b == 0) {
                bytes.truncate(nul_idx + 1);
            }
        }
        CF_LOCALE if bytes.len() > 4 => {
            bytes.truncate(4);
        }
        _ => {}
    }
    bytes
}

pub fn decode_utf16_clipboard(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for &[lo, hi] in bytes.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([lo, hi]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
}

fn is_onset_internal_format(fmt: &EnumeratedFormat) -> bool {
    if !(REGISTERED_FORMAT_MIN..=REGISTERED_FORMAT_MAX).contains(&fmt.id) {
        return false;
    }
    let Some(name) = fmt.name.as_deref().map(str::trim) else {
        return false;
    };
    name.eq_ignore_ascii_case(EXCLUDE_FROM_MONITOR_FORMAT)
        || name.eq_ignore_ascii_case(CAN_INCLUDE_IN_HISTORY_FORMAT)
        || name.eq_ignore_ascii_case(CAN_UPLOAD_TO_CLOUD_FORMAT)
        || name.eq_ignore_ascii_case(PASTE_GENERATION_FORMAT)
}

fn is_ole_internal_format_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("DataObject") || name.eq_ignore_ascii_case("Ole Private Data")
}

fn format_priority(fmt: &EnumeratedFormat, has_unicode_text: bool, has_dibv5: bool) -> Option<u8> {
    match fmt.id {
        CF_UNICODETEXT | CF_LOCALE => Some(0),
        CF_TEXT | CF_OEMTEXT if !has_unicode_text => Some(0),
        CF_HDROP => Some(1),
        CF_DIBV5 => Some(4),
        CF_DIB if !has_dibv5 => Some(4),
        CF_BITMAP
        | CF_METAFILEPICT
        | CF_PALETTE
        | CF_ENHMETAFILE
        | CF_OWNERDISPLAY
        | CF_DSPTEXT
        | CF_DSPBITMAP
        | CF_DSPMETAFILEPICT
        | CF_DSPENHMETAFILE
        | CF_PRIVATEFIRST..=CF_PRIVATELAST
        | CF_GDIOBJFIRST..=CF_GDIOBJLAST => None,
        REGISTERED_FORMAT_MIN..=REGISTERED_FORMAT_MAX => {
            let name = fmt.name.as_deref()?.trim();
            if name.is_empty() || is_onset_internal_format(fmt) || is_ole_internal_format_name(name)
            {
                return None;
            }
            if name.eq_ignore_ascii_case("UniformResourceLocatorW")
                || name.eq_ignore_ascii_case("UniformResourceLocator")
            {
                Some(0)
            } else if name.eq_ignore_ascii_case("Preferred DropEffect")
                || name.to_ascii_lowercase().starts_with("app.onset.")
                || name
                    .to_ascii_lowercase()
                    .starts_with(&APP_BUNDLE_ID.to_ascii_lowercase())
            {
                Some(1)
            } else if name.eq_ignore_ascii_case("HTML Format")
                || name.eq_ignore_ascii_case("Rich Text Format")
                || name.eq_ignore_ascii_case("Rich Text Format Without Objects")
                || name.eq_ignore_ascii_case("Chromium Web Custom MIME Data Format")
            {
                Some(2)
            } else if name.eq_ignore_ascii_case("PNG") {
                Some(3)
            } else {
                Some(5)
            }
        }
        _ => None,
    }
}

fn plan_snapshot_formats_indexed(
    enumerated: &[EnumeratedFormat],
) -> Vec<(usize, EnumeratedFormat)> {
    let has_unicode_text = enumerated.iter().any(|f| f.id == CF_UNICODETEXT);
    let has_dibv5 = enumerated.iter().any(|f| f.id == CF_DIBV5);

    let mut seen = HashSet::with_capacity(enumerated.len());
    let mut ranked: Vec<(u8, usize, EnumeratedFormat)> = Vec::new();

    for (idx, fmt) in enumerated.iter().enumerate() {
        if !seen.insert(fmt.id) {
            continue;
        }
        if let Some(priority) = format_priority(fmt, has_unicode_text, has_dibv5) {
            ranked.push((priority, idx, fmt.clone()));
        }
    }

    ranked.sort_by_key(|(priority, idx, _)| (*priority, *idx));
    ranked.into_iter().map(|(_, idx, fmt)| (idx, fmt)).collect()
}

pub fn plan_snapshot_formats(enumerated: &[EnumeratedFormat]) -> Vec<EnumeratedFormat> {
    plan_snapshot_formats_indexed(enumerated)
        .into_iter()
        .map(|(_, fmt)| fmt)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureBudget {
    pub max_format_bytes: usize,
    pub max_total_bytes: usize,
    pub max_elapsed: Duration,
}

impl Default for CaptureBudget {
    fn default() -> Self {
        Self {
            max_format_bytes: MAX_FORMAT_BYTES,
            max_total_bytes: MAX_SNAPSHOT_BYTES,
            max_elapsed: MAX_CAPTURE_BUDGET,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatRead {
    Data { data: Vec<u8>, elapsed: Duration },
    TooLarge { elapsed: Duration },
    Unavailable { elapsed: Duration },
}

pub fn capture_snapshot_with<F>(
    enumerated: &[EnumeratedFormat],
    budget: CaptureBudget,
    read_format: F,
) -> ClipboardSnapshot
where
    F: FnMut(&EnumeratedFormat) -> FormatRead,
{
    capture_snapshot_with_elapsed(enumerated, Duration::ZERO, budget, read_format)
}

pub fn capture_snapshot_with_elapsed<F>(
    enumerated: &[EnumeratedFormat],
    initial_elapsed: Duration,
    budget: CaptureBudget,
    mut read_format: F,
) -> ClipboardSnapshot
where
    F: FnMut(&EnumeratedFormat) -> FormatRead,
{
    let clipboard_had_content = enumerated.iter().any(|f| !is_onset_internal_format(f));
    let planned = plan_snapshot_formats_indexed(enumerated);
    let planned_len = planned.len();
    let mut captured: Vec<(usize, CapturedFormat)> = Vec::with_capacity(planned_len);
    let mut total_bytes = 0usize;
    let mut elapsed = initial_elapsed;
    let mut truncated = false;
    let mut had_unavailable = false;

    for (idx, (orig_idx, fmt)) in planned.into_iter().enumerate() {
        if elapsed >= budget.max_elapsed {
            truncated = true;
            break;
        }
        match read_format(&fmt) {
            FormatRead::Unavailable { elapsed: cost } => {
                elapsed = elapsed.saturating_add(cost);
                had_unavailable = true;
            }
            FormatRead::TooLarge { elapsed: cost } => {
                elapsed = elapsed.saturating_add(cost);
                truncated = true;
            }
            FormatRead::Data {
                data,
                elapsed: cost,
            } => {
                elapsed = elapsed.saturating_add(cost);
                if data.is_empty() {
                    had_unavailable = true;
                } else if data.len() > budget.max_format_bytes
                    || total_bytes.saturating_add(data.len()) > budget.max_total_bytes
                {
                    truncated = true;
                } else {
                    total_bytes += data.len();
                    captured.push((
                        orig_idx,
                        CapturedFormat {
                            id: fmt.id,
                            name: fmt.name,
                            data,
                        },
                    ));
                }
            }
        }
        if elapsed >= budget.max_elapsed {
            if idx + 1 < planned_len {
                truncated = true;
            }
            break;
        }
    }

    captured.sort_by_key(|(orig_idx, _)| *orig_idx);
    let formats: Vec<CapturedFormat> = captured.into_iter().map(|(_, fmt)| fmt).collect();

    let completeness = if !clipboard_had_content {
        SnapshotCompleteness::EmptyClipboard
    } else if formats.is_empty() {
        truncated = true;
        SnapshotCompleteness::Uncaptured
    } else if truncated || had_unavailable {
        SnapshotCompleteness::Partial
    } else {
        SnapshotCompleteness::Complete
    };

    ClipboardSnapshot {
        formats,
        truncated,
        completeness,
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn private_pasteboard_path(base_dir: &Path, board_name: &str) -> Option<PathBuf> {
    let trimmed = board_name.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut prefix = String::with_capacity(trimmed.len().min(40));
    let mut prev_underscore = false;
    for ch in trimmed.chars() {
        if prefix.len() >= 40 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            prefix.push(ch.to_ascii_lowercase());
            prev_underscore = ch == '_';
        } else if !prev_underscore && !prefix.is_empty() {
            prefix.push('_');
            prev_underscore = true;
        }
    }
    let clean_prefix = prefix.trim_matches('_');
    let label = if clean_prefix.is_empty() {
        "board"
    } else {
        clean_prefix
    };
    let hash = fnv1a_64(trimmed.as_bytes());
    let filename = format!("{label}-{hash:016x}.pasteboard");
    Some(base_dir.join(PRIVATE_PASTEBOARDS_DIR).join(filename))
}

pub fn resolve_pasteboard_target(
    base_dir: &Path,
    env_value: Option<&str>,
    paste_at_cursor: bool,
) -> PasteboardTarget {
    if paste_at_cursor {
        return PasteboardTarget::SystemClipboard;
    }
    match env_value.and_then(|value| private_pasteboard_path(base_dir, value)) {
        Some(path) => PasteboardTarget::PrivateFile(path),
        None => PasteboardTarget::SystemClipboard,
    }
}

pub fn write_private_pasteboard(path: &Path, text: &str) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        InflectError::Deliver("private pasteboard path has no parent directory".to_owned())
    })?;
    fs::create_dir_all(parent).map_err(|err| {
        InflectError::Deliver(format!("failed to create private pasteboard dir: {err}"))
    })?;

    let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.tmp.{}.{seq}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("pasteboard"),
        std::process::id()
    );
    let tmp_path = parent.join(tmp_name);

    fs::write(&tmp_path, text.as_bytes()).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        InflectError::Deliver(format!("failed to write private pasteboard: {err}"))
    })?;

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(InflectError::Deliver(format!(
            "failed to replace private pasteboard: {err}"
        )));
    }
    Ok(())
}

pub fn read_private_pasteboard(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(InflectError::Deliver(format!(
            "failed to read private pasteboard: {err}"
        ))),
    }
}

pub fn write_options_for_delivery(behavior: &PasteBehavior) -> WriteOptions {
    WriteOptions {
        exclude_from_history: behavior.paste_at_cursor,
        paste_generation: None,
    }
}

pub fn outcome_for_behavior(behavior: &PasteBehavior) -> DeliveryOutcome {
    if behavior.paste_at_cursor {
        DeliveryOutcome::Pasted
    } else {
        DeliveryOutcome::CopiedToClipboard
    }
}
