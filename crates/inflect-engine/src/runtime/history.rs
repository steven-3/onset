//! History's own thread. Saving, reading, deleting and tidying History touch the disk, and can
//! wait on another process that holds the file, so none of it runs on the engine thread. The
//! engine hands each request over and goes back to the hotkey.
//!
//! Requests run in the order they were sent, so a read sent after a save sees it.
//!
//! Words a policy hides leave the disk promptly: after every save under a cap, when the oldest
//! entry kept passes the retention window, when History starts, and before a delete. When the
//! policy changes, what the old one hid goes first, so loosening it never brings words back.
//!
//! A tidy reads all of History. A delete without a cap or a window has nothing hidden to wait
//! for, so it answers first, and the tidy follows once the deletes are over.

use super::{EngineMsg, Reply, epoch_ms};
use crate::history_store::{HistoryQuery, HistoryStore};
use crate::log::{LogEvent, LogSender, ReasonLogPayload};
use inflect_core::{
    FailureReason, HistoryEntry, HistoryId, HistoryPolicy, HistoryStatus, InflectError, Result,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MS_PER_DAY: u64 = 86_400_000;
/// Saves that failed and are tried again, oldest first: before the next save, once
/// `RETRY_AFTER` later, and when History stops at quit. Past this many, the oldest is given up;
/// its failure was reported when it happened.
const MAX_UNSAVED: usize = 32;
/// How long quitting waits for saves already handed over.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);
/// When a save that failed is tried again on its own.
const RETRY_AFTER: Duration = Duration::from_secs(10);
/// How long after the last delete the tidy it did not wait for runs.
const TIDY_AFTER_DELETE: Duration = Duration::from_secs(5);

pub(super) enum HistoryCmd {
    Save(Box<HistoryEntry>),
    Query {
        query: HistoryQuery,
        reply: Reply<Result<Vec<HistoryEntry>>>,
    },
    Get {
        id: HistoryId,
        reply: Reply<Result<Option<HistoryEntry>>>,
    },
    Delete {
        id: HistoryId,
        reply: Reply<Result<bool>>,
    },
    Clear {
        reply: Reply<Result<()>>,
    },
    Policy(HistoryPolicy),
}

pub(super) struct HistoryWorker {
    tx: Option<mpsc::Sender<HistoryCmd>>,
    handle: Option<JoinHandle<()>>,
    done: mpsc::Receiver<()>,
    not_saved: Arc<AtomicUsize>,
}

impl HistoryWorker {
    pub(super) fn spawn(
        store: HistoryStore,
        policy: HistoryPolicy,
        engine_tx: mpsc::Sender<EngineMsg>,
        log: LogSender,
        homes: [PathBuf; 2],
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        let not_saved = Arc::new(AtomicUsize::new(0));
        let keeper_not_saved = not_saved.clone();
        let handle = thread::Builder::new()
            .name("inflect-history".to_owned())
            .spawn(move || {
                Keeper {
                    store,
                    policy,
                    unsaved: VecDeque::new(),
                    not_saved: keeper_not_saved,
                    next_expiry: None,
                    engine_tx,
                    log,
                    homes,
                    retry_after: RETRY_AFTER,
                    retry_at: None,
                    tidy_at: None,
                }
                .run(&rx);
                let _ = done_tx.send(());
            })
            .map_err(|err| InflectError::Io(format!("spawn history thread: {err}")))?;
        Ok(Self {
            tx: Some(tx),
            handle: Some(handle),
            done,
            not_saved,
        })
    }

    pub(super) fn send(&self, cmd: HistoryCmd) {
        if let Some(tx) = &self.tx {
            if matches!(cmd, HistoryCmd::Save(_)) {
                self.not_saved.fetch_add(1, Ordering::SeqCst);
            }
            let _ = tx.send(cmd);
        }
    }

    /// Whether a dictation handed over is not on the disk yet: its save has not run, or failed
    /// and is tried again.
    pub(super) fn has_unsaved(&self) -> bool {
        self.not_saved.load(Ordering::SeqCst) > 0
    }

    /// Lets the thread finish what it was handed, for a bounded time.
    pub(super) fn shut_down(&mut self) {
        self.tx = None;
        if self.done.recv_timeout(SHUTDOWN_WAIT).is_ok()
            && let Some(handle) = self.handle.take()
        {
            let _ = handle.join();
        }
    }
}

struct Keeper {
    store: HistoryStore,
    policy: HistoryPolicy,
    unsaved: VecDeque<HistoryEntry>,
    /// Saves handed over that have not landed and were not given up, `unsaved` included.
    not_saved: Arc<AtomicUsize>,
    /// When the oldest entry kept passes the retention window.
    next_expiry: Option<u64>,
    engine_tx: mpsc::Sender<EngineMsg>,
    log: LogSender,
    /// The data folders, kept out of what the log says about a failure.
    homes: [PathBuf; 2],
    retry_after: Duration,
    /// When the saves that failed are tried again on their own.
    retry_at: Option<Instant>,
    /// When the tidy that a delete did not wait for runs.
    tidy_at: Option<Instant>,
}

impl Keeper {
    fn run(mut self, rx: &mpsc::Receiver<HistoryCmd>) {
        self.tidy(self.policy);
        loop {
            let cmd = match self.next_wake() {
                None => match rx.recv() {
                    Ok(cmd) => cmd,
                    Err(_) => break,
                },
                Some(wait) => match rx.recv_timeout(wait) {
                    Ok(cmd) => cmd,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.wake();
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                },
            };
            self.handle(cmd);
        }
        // The engine is quitting. Saves that failed get one last try.
        self.retry_unsaved();
        if self.tidy_at.is_some() {
            self.tidy(self.policy);
        }
    }

    /// How long until an entry expires, the saves that failed are tried again, or the tidy
    /// after a delete is due.
    fn next_wake(&self) -> Option<Duration> {
        let expiry = self
            .next_expiry
            .map(|at| Duration::from_millis(at.saturating_sub(epoch_ms())));
        let now = Instant::now();
        let retry = self.retry_at.map(|at| at.saturating_duration_since(now));
        let tidy = self.tidy_at.map(|at| at.saturating_duration_since(now));
        [expiry, retry, tidy].into_iter().flatten().min()
    }

    fn wake(&mut self) {
        if self.retry_at.is_some_and(|at| at <= Instant::now()) {
            self.retry_at = None;
            self.retry_unsaved();
        }
        if self.next_expiry.is_some_and(|at| at <= epoch_ms())
            || self.tidy_at.is_some_and(|at| at <= Instant::now())
        {
            self.tidy(self.policy);
        }
    }

    fn handle(&mut self, cmd: HistoryCmd) {
        match cmd {
            HistoryCmd::Save(entry) => self.save(*entry),
            HistoryCmd::Query { query, reply } => {
                let _ = reply.send(self.store.query(&query, &self.policy));
            }
            HistoryCmd::Get { id, reply } => {
                let _ = reply.send(self.store.get(&id, &self.policy));
            }
            HistoryCmd::Delete { id, reply } => {
                // What the policy hides goes first, so the delete cannot bring it into view.
                // `next_expiry` does not know what other processes saved, so any window counts.
                let hides =
                    self.policy.max_entries.is_some() || self.policy.retention_days.is_some();
                if hides {
                    self.tidy(self.policy);
                }
                let _ = reply.send(self.store.delete(&id));
                if !hides {
                    // Another process may have died and left half a line since the last tidy.
                    self.tidy_at = Some(Instant::now() + TIDY_AFTER_DELETE);
                }
            }
            HistoryCmd::Clear { reply } => {
                self.give_up_unsaved();
                let _ = reply.send(self.store.clear());
            }
            HistoryCmd::Policy(policy) => {
                let old = std::mem::replace(&mut self.policy, policy);
                if !self.policy.enabled {
                    self.give_up_unsaved();
                }
                self.tidy(old);
                self.tidy(self.policy);
            }
        }
    }

    /// Saves `entry`, after any earlier save that failed, and reports each one that lands. An
    /// entry that cannot be saved is reported once, and tried again before the next save, once
    /// `retry_after` later, and when History stops.
    fn save(&mut self, entry: HistoryEntry) {
        self.retry_unsaved();
        match self.store.append(&entry, &self.policy) {
            Ok(saved) => {
                self.not_saved.fetch_sub(1, Ordering::SeqCst);
                self.arm_expiry(&entry, saved);
                self.report(entry, Ok(saved));
                let expired = self.next_expiry.is_some_and(|at| at <= epoch_ms());
                if saved && (self.policy.max_entries.is_some() || expired) {
                    self.tidy(self.policy);
                }
            }
            Err(err) => {
                if self.unsaved.len() == MAX_UNSAVED {
                    self.unsaved.pop_front();
                    self.not_saved.fetch_sub(1, Ordering::SeqCst);
                }
                self.unsaved.push_back(entry.clone());
                self.report(entry, Err(err));
                if self.retry_at.is_none() {
                    self.retry_at = Some(Instant::now() + self.retry_after);
                }
            }
        }
    }

    /// Forgets the saves that failed, as History was cleared or turned off.
    fn give_up_unsaved(&mut self) {
        self.not_saved
            .fetch_sub(self.unsaved.len(), Ordering::SeqCst);
        self.unsaved.clear();
        self.retry_at = None;
    }

    /// Saves again what failed before, oldest first, until one fails.
    fn retry_unsaved(&mut self) {
        while let Some(earlier) = self.unsaved.front() {
            let Ok(saved) = self.store.append(earlier, &self.policy) else {
                return;
            };
            let earlier = self.unsaved.pop_front().expect("unsaved entry");
            self.not_saved.fetch_sub(1, Ordering::SeqCst);
            self.arm_expiry(&earlier, saved);
            self.report(earlier, Ok(saved));
        }
        self.retry_at = None;
    }

    /// Wakes the thread when the entry just saved leaves the retention window, if that comes
    /// before the next expiry already known.
    fn arm_expiry(&mut self, entry: &HistoryEntry, saved: bool) {
        let Some(days) = self.policy.retention_days.filter(|_| saved) else {
            return;
        };
        let at = entry
            .created_at
            .saturating_add(u64::from(days) * MS_PER_DAY);
        self.next_expiry = Some(self.next_expiry.map_or(at, |known| known.min(at)));
    }

    fn report(&self, entry: HistoryEntry, result: Result<bool>) {
        let _ = self.engine_tx.send(EngineMsg::HistorySaved {
            entry: Box::new(entry),
            result,
        });
    }

    /// Takes off the disk the words `policy` hides, and works out when the next ones expire.
    fn tidy(&mut self, policy: HistoryPolicy) {
        self.tidy_at = None;
        match self.store.apply_policy(&policy, epoch_ms()) {
            Ok(purged) => {
                self.next_expiry = match (self.policy.retention_days, purged.oldest_kept) {
                    (Some(days), Some(oldest)) => {
                        Some(oldest.saturating_add(u64::from(days) * MS_PER_DAY))
                    }
                    _ => None,
                };
            }
            Err(err) => {
                // An expiry already due is tried again later, not at once.
                let now = epoch_ms();
                if self.next_expiry.is_some_and(|at| at <= now) {
                    self.next_expiry =
                        Some(now.saturating_add(self.retry_after.as_millis() as u64));
                }
                self.log
                    .emit(LogEvent::HistoryError(Box::new(ReasonLogPayload {
                        at_ms: epoch_ms(),
                        reason: FailureReason::from_error_with_homes(
                            &err,
                            &[self.homes[0].as_path(), self.homes[1].as_path()],
                        ),
                    })));
            }
        }
    }
}

/// A dictation is reported to the app when it lands in History, unless the app already heard
/// of it as delivered.
pub(super) fn saved_event(entry: &HistoryEntry, result: &Result<bool>) -> bool {
    entry.status != HistoryStatus::Delivered && matches!(result, Ok(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{ModeId, ModelId, Timings};
    use std::fs;
    use std::io::Write;
    use std::path::Path;
    use std::time::Instant;

    fn entry(id: &str) -> HistoryEntry {
        HistoryEntry {
            id: HistoryId::new(id),
            created_at: epoch_ms(),
            raw_text: format!("words of {id}"),
            final_text: format!("Words of {id}."),
            mode: ModeId::clean(),
            model: ModelId::new("cohere-nano"),
            app: None,
            audio_ms: 1_000,
            timings: Timings::default(),
            status: HistoryStatus::Delivered,
            sensitive: false,
            blocked_by: None,
            style: None,
            rewrite: None,
            made: None,
        }
    }

    fn unlimited() -> HistoryPolicy {
        HistoryPolicy {
            enabled: true,
            max_entries: None,
            retention_days: None,
        }
    }

    fn temp_folder(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "inflect-history-thread-{label}-{}-{}",
            std::process::id(),
            epoch_ms()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Makes the History file in `dir` read-only, or writable again.
    #[cfg(unix)]
    fn set_writable(dir: &Path, writable: bool) {
        use std::os::unix::fs::PermissionsExt;
        let mode = if writable { 0o600 } else { 0o400 };
        fs::set_permissions(dir.join("history.jsonl"), fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(unix)]
    fn ids_on_disk(dir: &Path) -> Vec<String> {
        HistoryStore::new(dir.join("history.jsonl"))
            .list(&unlimited())
            .unwrap()
            .into_iter()
            .map(|e| e.id.0)
            .collect()
    }

    fn keeper(store: HistoryStore, policy: HistoryPolicy, dir: &Path) -> Keeper {
        let (engine_tx, _) = mpsc::channel();
        Keeper {
            store,
            policy,
            unsaved: VecDeque::new(),
            not_saved: Arc::new(AtomicUsize::new(0)),
            next_expiry: None,
            engine_tx,
            log: LogSender::noop(),
            homes: [dir.to_path_buf(), dir.to_path_buf()],
            retry_after: RETRY_AFTER,
            retry_at: None,
            tidy_at: None,
        }
    }

    fn file_text(dir: &Path) -> String {
        fs::read_to_string(dir.join("history.jsonl")).unwrap_or_default()
    }

    #[test]
    fn with_a_window_of_zero_days_the_first_save_leaves_the_disk() {
        let dir = temp_folder("zero-days");
        let policy = HistoryPolicy {
            enabled: true,
            max_entries: None,
            retention_days: Some(0),
        };
        let keeper = keeper(HistoryStore::new(dir.join("history.jsonl")), policy, &dir);
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || keeper.run(&rx));
        tx.send(HistoryCmd::Save(Box::new(entry("first")))).unwrap();
        // Requests run in order: once this read is answered, the save is done.
        let (reply, answer) = mpsc::channel();
        tx.send(HistoryCmd::Query {
            query: HistoryQuery::default(),
            reply,
        })
        .unwrap();
        answer.recv().unwrap().unwrap();
        let header = "{\"schema_version\":2}\n";
        assert!(
            file_text(&dir).len() > header.len(),
            "the save never reached the disk"
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while file_text(&dir).contains("words of first") {
            assert!(
                Instant::now() < deadline,
                "an entry the window hides stayed on the disk"
            );
            thread::sleep(Duration::from_millis(10));
        }
        drop(tx);
        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    /// A line another process left when it died in the middle of a save.
    const HALF_A_LINE: &str = "{\"id\":\"half\",\"raw_text\":\"half a sen";

    /// A History without limits: half a line older than its two entries, `keep` and `drop`.
    fn history_with_half_a_line(dir: &Path) -> HistoryStore {
        let path = dir.join("history.jsonl");
        fs::write(&path, format!("{{\"schema_version\":2}}\n{HALF_A_LINE}\n")).unwrap();
        let mut store = HistoryStore::new(path);
        store.append(&entry("keep"), &unlimited()).unwrap();
        store.append(&entry("drop"), &unlimited()).unwrap();
        store
    }

    fn delete(id: &str) -> (HistoryCmd, mpsc::Receiver<Result<bool>>) {
        let (reply, answer) = mpsc::channel();
        let id = HistoryId::new(id);
        (HistoryCmd::Delete { id, reply }, answer)
    }

    #[test]
    fn without_a_policy_a_delete_answers_before_all_of_history_is_read() {
        let dir = temp_folder("delete-first");
        let mut keeper = keeper(history_with_half_a_line(&dir), unlimited(), &dir);
        let (cmd, answer) = delete("drop");
        keeper.handle(cmd);
        assert!(answer.try_recv().unwrap().unwrap());
        let text = file_text(&dir);
        assert!(!text.contains("words of drop"), "deleted words stayed");
        assert!(
            text.contains(HALF_A_LINE),
            "the delete waited for a tidy of the whole file"
        );

        assert!(keeper.next_wake().unwrap() <= TIDY_AFTER_DELETE);
        keeper.tidy_at = Some(Instant::now());
        keeper.wake();
        let text = file_text(&dir);
        assert!(!text.contains("half a sen"), "the tidy never came");
        assert!(text.contains("words of keep"));
        assert!(keeper.next_wake().is_none(), "one tidy is enough");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quitting_right_after_a_delete_still_tidies() {
        let dir = temp_folder("delete-quit");
        let keeper = keeper(history_with_half_a_line(&dir), unlimited(), &dir);
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || keeper.run(&rx));
        // The first answer comes after the tidy at the start. Then another process dies.
        let (cmd, answer) = delete("missing");
        tx.send(cmd).unwrap();
        assert!(!answer.recv().unwrap().unwrap());
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(dir.join("history.jsonl"))
            .unwrap();
        writeln!(file, "{HALF_A_LINE}").unwrap();
        let (cmd, answer) = delete("drop");
        tx.send(cmd).unwrap();
        assert!(answer.recv().unwrap().unwrap());
        drop(tx);
        handle.join().unwrap();
        let text = file_text(&dir);
        assert!(!text.contains("half a sen"), "half a line outlived Onset");
        assert!(text.contains("words of keep"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_a_window_what_another_process_left_expired_goes_before_the_delete_answers() {
        let dir = temp_folder("delete-window");
        let policy = HistoryPolicy {
            retention_days: Some(1),
            ..unlimited()
        };
        let mut store = HistoryStore::new(dir.join("history.jsonl"));
        let mut old = entry("old");
        old.created_at = epoch_ms() - 2 * MS_PER_DAY;
        store.append(&old, &unlimited()).unwrap();
        store.append(&entry("drop"), &unlimited()).unwrap();
        let mut keeper = keeper(store, policy, &dir);
        // As far as this process knows, nothing expires for a day.
        keeper.next_expiry = Some(epoch_ms() + MS_PER_DAY);
        let (cmd, answer) = delete("drop");
        keeper.handle(cmd);
        assert!(answer.try_recv().unwrap().unwrap());
        assert!(!file_text(&dir).contains("words of"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_tidy_that_fails_is_not_tried_again_at_once() {
        let dir = temp_folder("tidy-fails");
        let policy = HistoryPolicy {
            enabled: true,
            max_entries: None,
            retention_days: Some(1),
        };
        let mut store = HistoryStore::new(dir.join("history.jsonl"));
        let mut old = entry("old");
        old.created_at = epoch_ms() - 2 * MS_PER_DAY;
        store.append(&old, &unlimited()).unwrap();
        set_writable(&dir, false);
        let mut keeper = keeper(store, policy, &dir);
        keeper.next_expiry = Some(epoch_ms() - 1);
        keeper.wake();
        set_writable(&dir, true);
        assert!(
            keeper.next_expiry.is_some_and(|at| at > epoch_ms()),
            "History's thread would wake again at once and spin"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Starts History's thread on `dir`, whose file it cannot write, and hands it one save.
    #[cfg(unix)]
    fn a_failed_save(
        dir: &Path,
        retry_after: Duration,
    ) -> (mpsc::Sender<HistoryCmd>, JoinHandle<()>) {
        let mut store = HistoryStore::new(dir.join("history.jsonl"));
        store.append(&entry("first"), &unlimited()).unwrap();
        set_writable(dir, false);
        let mut keeper = keeper(store, unlimited(), dir);
        keeper.retry_after = retry_after;
        let (tx, rx) = mpsc::channel();
        let handle = thread::spawn(move || keeper.run(&rx));
        tx.send(HistoryCmd::Save(Box::new(entry("unsaved"))))
            .unwrap();
        // Requests run in order: once this read is answered, the save was tried.
        let (reply, answer) = mpsc::channel();
        tx.send(HistoryCmd::Query {
            query: HistoryQuery::default(),
            reply,
        })
        .unwrap();
        assert_eq!(
            answer.recv().unwrap().unwrap().len(),
            1,
            "the save did not fail"
        );
        set_writable(dir, true);
        (tx, handle)
    }

    #[cfg(unix)]
    #[test]
    fn a_save_that_failed_lands_when_history_quits() {
        let dir = temp_folder("quit");
        let (tx, handle) = a_failed_save(&dir, Duration::from_secs(3_600));
        drop(tx);
        handle.join().unwrap();
        assert!(
            ids_on_disk(&dir).contains(&"unsaved".to_owned()),
            "a save that failed never reached the disk"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_save_that_failed_is_tried_again_on_a_timer() {
        let dir = temp_folder("timer");
        let (tx, handle) = a_failed_save(&dir, Duration::from_millis(100));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !ids_on_disk(&dir).contains(&"unsaved".to_owned()) {
            assert!(
                Instant::now() < deadline,
                "a save that failed waited for the next save"
            );
            thread::sleep(Duration::from_millis(10));
        }
        drop(tx);
        handle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
