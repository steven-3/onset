//! History as an append-only file of JSON lines, `history.jsonl`, shared by every process that
//! keeps History in the same folder: the app's engine, the `inflect` CLI, a second launch.
//!
//! The first line is `{"schema_version":2}`. Every other line is one `HistoryEntry`, in the
//! order the entries were saved, so the newest is last. Appending writes one line, and reading
//! the newest entries reads the file from its end, so neither depends on how long History is.
//!
//! Every change happens under an exclusive lock on `history.lock` beside the file, and every
//! read under a shared one, so a process never changes the file under another's feet and a
//! reader never sees a line still being written. The lock is the operating system's file lock,
//! which it drops when a process dies.
//!
//! Deleting an entry, and removing one the retention policy hides, overwrite its line with
//! spaces, which takes the words out of the file in place. Readers skip blank lines. Once blank
//! lines outweigh the entries, the file is written again without them.
//!
//! Builds up to settings schema 2 kept History in one JSON document, `history.json`. Its entries
//! move into the new file the first time the store changes anything, and the old file goes. A
//! move cut short leaves the old file, and the next one finishes it without doubling any entry.
//! An old file that cannot be parsed is renamed aside for the user, and Clear removes it.

use crate::history_search::LineSearch;
use crate::storage::{ensure_parent_dir, private_file_options};
use inflect_core::{
    HistoryEntry, HistoryId, HistoryPolicy, InflectError, ModeId, Result, remove_file_retrying,
    rename_replacing,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MS_PER_DAY: u64 = 86_400_000;
const HEADER: &[u8] = br#"{"schema_version":2}"#;
const READ_CHUNK: usize = 64 * 1024;
/// Blank lines are written out of the file once they reach this size and outweigh the entries.
const COMPACT_AFTER_BLANK_BYTES: u64 = 64 * 1024;
const UNREADABLE_SUFFIX: &str = ".unreadable-";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryQuery {
    pub search: Option<String>,
    pub mode: Option<ModeId>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    /// Only entries saved before this one: the next page after a page that ended with it.
    #[serde(default)]
    pub before: Option<HistoryId>,
}

/// What `apply_policy` did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Purged {
    /// Entries, and fragments of lines a crash cut short, whose words left the file.
    pub removed: usize,
    /// When the oldest entry still kept was made, so the caller knows when it will expire.
    pub oldest_kept: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    path: PathBuf,
    legacy_path: Option<PathBuf>,
}

#[derive(Deserialize)]
struct LegacyDocument {
    #[serde(default)]
    entries: Vec<HistoryEntry>,
}

/// The fields of a line the store needs to find, count and expire it, read without the words.
#[derive(Deserialize)]
struct LineMeta<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    created_at: u64,
}

/// Which entries the policy shows: those inside the retention window, newest first, up to the
/// cap.
struct Visible {
    cutoff: Option<u64>,
    cap: Option<usize>,
    seen: usize,
}

impl Visible {
    fn new(policy: &HistoryPolicy, now_epoch_ms: u64) -> Self {
        Self {
            cutoff: retention_cutoff(policy, now_epoch_ms),
            cap: policy.max_entries.map(|max| max as usize),
            seen: 0,
        }
    }

    /// `None` once the cap is reached: every older entry is hidden too.
    fn admits(&mut self, created_at: u64) -> Option<bool> {
        if self.cutoff.is_some_and(|cutoff| created_at < cutoff) {
            return Some(false);
        }
        if self.cap.is_some_and(|cap| self.seen >= cap) {
            return None;
        }
        self.seen += 1;
        Some(true)
    }
}

enum Line<'a> {
    Header,
    Blank,
    Entry(LineMeta<'a>),
    /// Not an entry: a line a crash cut short.
    Fragment,
}

fn classify(offset: u64, line: &[u8]) -> Line<'_> {
    if line.iter().all(|b| *b == b' ' || *b == b'\r') {
        return Line::Blank;
    }
    if offset == 0 && line.starts_with(br#"{"schema_version""#) {
        return Line::Header;
    }
    match serde_json::from_slice::<LineMeta>(line) {
        Ok(meta) => Line::Entry(meta),
        Err(_) => Line::Fragment,
    }
}

impl HistoryStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            legacy_path: None,
        }
    }

    /// Moves the entries of a `history.json` written by an older build into this store.
    pub fn migrating_from(mut self, legacy_path: impl Into<PathBuf>) -> Self {
        self.legacy_path = Some(legacy_path.into());
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Every entry the policy shows, newest first.
    pub fn list(&self, policy: &HistoryPolicy) -> Result<Vec<HistoryEntry>> {
        self.query(&HistoryQuery::default(), policy)
    }

    pub fn get(&self, id: &HistoryId, policy: &HistoryPolicy) -> Result<Option<HistoryEntry>> {
        if self.nothing_on_disk() {
            return Ok(None);
        }
        let _lock = self.lock_to_read()?;
        let mut visible = Visible::new(policy, now_epoch_ms());
        let mut found = None;
        self.scan_newest_first(|offset, line| {
            let Line::Entry(meta) = classify(offset, line) else {
                return true;
            };
            match visible.admits(meta.created_at) {
                None => false,
                Some(false) => true,
                Some(true) if meta.id != id.as_str() => true,
                Some(true) => {
                    found = parse_entry(line);
                    false
                }
            }
        })?;
        Ok(found)
    }

    /// Entries the policy shows that match `query`, newest first.
    pub fn query(&self, query: &HistoryQuery, policy: &HistoryPolicy) -> Result<Vec<HistoryEntry>> {
        let needle = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let limit = query.limit.map(|limit| limit as usize);
        let mut skip = query.offset.unwrap_or(0) as usize;
        let mut out = Vec::new();
        if limit == Some(0) {
            return Ok(out);
        }
        if self.nothing_on_disk() {
            return Ok(out);
        }
        let mut past_cursor = query.before.is_none();
        // The words are on the line as they are in the entry, unless JSON escaped some of them.
        let line_needle = needle.as_deref().filter(|needle| {
            !needle
                .chars()
                .any(|c| c == '"' || c == '\\' || c.is_control())
        });
        let in_place = line_needle.and_then(LineSearch::new);
        let _lock = self.lock_to_read()?;
        let mut visible = Visible::new(policy, now_epoch_ms());
        let counts_every_entry = visible.cutoff.is_some() || visible.cap.is_some();
        self.scan_newest_first(|offset, line| {
            if !past_cursor {
                if let Line::Entry(meta) = classify(offset, line) {
                    match visible.admits(meta.created_at) {
                        None => return false,
                        Some(false) => {}
                        Some(true) => {
                            past_cursor = query
                                .before
                                .as_ref()
                                .is_some_and(|id| id.as_str() == meta.id);
                        }
                    }
                }
                return true;
            }
            let cannot_match = line_needle.is_some_and(|needle| {
                !in_place
                    .as_ref()
                    .and_then(|search| search.holds(line))
                    .unwrap_or_else(|| {
                        String::from_utf8_lossy(line)
                            .to_lowercase()
                            .contains(needle)
                    })
            });
            if cannot_match && !counts_every_entry {
                return true;
            }
            // One parse for the entries that may be shown. A line this build cannot read whole
            // still counts against the policy when its time can be read.
            let entry = if cannot_match {
                None
            } else {
                parse_entry(line)
            };
            let created_at = match &entry {
                Some(entry) => entry.created_at,
                None => match classify(offset, line) {
                    Line::Entry(meta) => meta.created_at,
                    _ => return true,
                },
            };
            match visible.admits(created_at) {
                None => return false,
                Some(false) => return true,
                Some(true) => {}
            }
            let Some(entry) = entry else {
                return true;
            };
            if !matches_query(&entry, query.mode.as_ref(), needle.as_deref()) {
                return true;
            }
            if skip > 0 {
                skip -= 1;
                return true;
            }
            out.push(entry);
            limit.is_none_or(|limit| out.len() < limit)
        })?;
        Ok(out)
    }

    /// Appends `entry` unless History is off, and waits until it is on disk. Returns whether it
    /// was saved. A save that fails leaves the file as it was.
    pub fn append(&mut self, entry: &HistoryEntry, policy: &HistoryPolicy) -> Result<bool> {
        if !policy.enabled {
            return Ok(false);
        }
        let line = serde_json::to_vec(entry)
            .map_err(|err| InflectError::Io(format!("serialize history entry: {err}")))?;
        let _lock = self.lock(Lock::Exclusive)?;
        // An old file that cannot be moved now is left for the next change. The new entry
        // does not wait on it.
        let _ = self.finish_move();
        append_line(&self.path, &line)?;
        Ok(true)
    }

    /// Takes out of the file the words of every entry `policy` hides, and of lines a crash cut
    /// short.
    pub fn apply_policy(&mut self, policy: &HistoryPolicy, now_epoch_ms: u64) -> Result<Purged> {
        if self.nothing_on_disk() {
            return Ok(Purged::default());
        }
        let _lock = self.lock(Lock::Exclusive)?;
        self.finish_move()?;
        self.remove_temp_files()?;
        let Some(mut file) = open_existing(&self.path, true)? else {
            return Ok(Purged::default());
        };
        let mut visible = Visible::new(policy, now_epoch_ms);
        let mut hidden = Vec::new();
        let mut blank_bytes = 0u64;
        let mut oldest_kept: Option<u64> = None;
        scan_file_newest_first(&file, &self.path, |offset, line| {
            match classify(offset, line) {
                Line::Header => {}
                Line::Blank => blank_bytes += line.len() as u64 + 1,
                Line::Fragment => hidden.push((offset, line.len())),
                Line::Entry(meta) => {
                    if visible.admits(meta.created_at) == Some(true) {
                        oldest_kept =
                            Some(oldest_kept.map_or(meta.created_at, |t| t.min(meta.created_at)));
                    } else {
                        hidden.push((offset, line.len()));
                    }
                }
            }
            true
        })?;
        blank_lines(&mut file, &hidden).map_err(|err| io_error("write", &self.path, err))?;
        blank_bytes += hidden.iter().map(|(_, len)| *len as u64 + 1).sum::<u64>();
        let len = file
            .metadata()
            .map_err(|err| io_error("read", &self.path, err))?
            .len();
        if blank_bytes >= COMPACT_AFTER_BLANK_BYTES && blank_bytes * 2 > len {
            drop(file);
            self.compact()?;
        }
        Ok(Purged {
            removed: hidden.len(),
            oldest_kept,
        })
    }

    /// Takes the entry's words out of the file. Returns whether it was there. Builds before
    /// ids were unique could give two dictations one id, so it removes only the newest of them.
    pub fn delete(&mut self, id: &HistoryId) -> Result<bool> {
        if self.nothing_on_disk() {
            return Ok(false);
        }
        let _lock = self.lock(Lock::Exclusive)?;
        self.finish_move()?;
        self.remove_temp_files()?;
        let Some(mut file) = open_existing(&self.path, true)? else {
            return Ok(false);
        };
        let mut spans = Vec::new();
        scan_file_newest_first(&file, &self.path, |offset, line| {
            if let Line::Entry(meta) = classify(offset, line)
                && meta.id == id.as_str()
            {
                spans.push((offset, line.len()));
                return false;
            }
            true
        })?;
        blank_lines(&mut file, &spans).map_err(|err| io_error("write", &self.path, err))?;
        Ok(!spans.is_empty())
    }

    /// Removes every word History holds on disk: the file, an old `history.json` and one set
    /// aside, and copies a crash left behind.
    pub fn clear(&mut self) -> Result<()> {
        let _lock = self.lock(Lock::Exclusive)?;
        if let Some(mut file) = open_existing(&self.path, true)? {
            let emptied = (|| -> std::io::Result<()> {
                file.set_len(0)?;
                file.seek(SeekFrom::Start(0))?;
                file.write_all(&with_header(Vec::new()))?;
                file.sync_all()
            })();
            emptied.map_err(|err| io_error("clear", &self.path, err))?;
        }
        if let Some(legacy) = &self.legacy_path {
            remove_if_exists(legacy)?;
            for set_aside in
                self.files_named(&format!("{}{UNREADABLE_SUFFIX}", file_name(legacy)))?
            {
                remove_if_exists(&set_aside)?;
            }
        }
        self.remove_temp_files()
    }

    /// Calls `visit` with each line from the newest, and the offset it starts at, until it
    /// returns `false`.
    fn scan_newest_first(&self, visit: impl FnMut(u64, &[u8]) -> bool) -> Result<()> {
        let Some(file) = open_existing(&self.path, false)? else {
            return Ok(());
        };
        scan_file_newest_first(&file, &self.path, visit)
    }

    fn lock(&self, kind: Lock) -> Result<LockGuard> {
        ensure_parent_dir(&self.path)?;
        let path = self.path.with_extension("lock");
        let file = private_file_options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|err| io_error("open", &path, err))?;
        let locked = match kind {
            Lock::Shared => file.lock_shared(),
            Lock::Exclusive => file.lock(),
        };
        locked.map_err(|err| io_error("lock", &path, err))?;
        Ok(LockGuard(file))
    }

    /// Neither History's file nor an old one to move is there. A read, a tidy or a delete then
    /// takes no lock and creates nothing, not even the folder: commands that never save, such
    /// as `inflect doctor`, leave the data folder as they found it. A save that starts at the
    /// same moment is missed only as a save made a moment later would be.
    fn nothing_on_disk(&self) -> bool {
        !self.path.exists() && self.legacy_path.as_deref().is_none_or(|p| !p.exists())
    }

    /// A shared lock, or an exclusive one while an old file still has to move. Where the lock
    /// file cannot even be created, nothing can write either, so the read goes ahead.
    fn lock_to_read(&self) -> Result<Option<LockGuard>> {
        if self.legacy_path.as_deref().is_some_and(Path::exists) {
            let lock = self.lock(Lock::Exclusive)?;
            let _ = self.finish_move();
            return Ok(Some(lock));
        }
        match self.lock(Lock::Shared) {
            Ok(lock) => Ok(Some(lock)),
            Err(_) if !self.path.exists() => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Moves the entries of the old `history.json` into the new file, unless they are there
    /// already, then removes the old file. Call it with the exclusive lock held.
    fn finish_move(&self) -> Result<()> {
        let Some(legacy) = &self.legacy_path else {
            return Ok(());
        };
        let bytes = match fs::read(legacy) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(io_error("read", legacy, err)),
        };
        let mut doc: LegacyDocument = match serde_json::from_slice(&bytes) {
            Ok(doc) => doc,
            Err(_) => return set_aside(legacy),
        };
        let mut moved = HashSet::new();
        let mut existing = Vec::new();
        if let Some(file) = open_existing(&self.path, false)? {
            let mut lines = Vec::new();
            scan_file_newest_first(&file, &self.path, |offset, line| {
                if let Line::Entry(meta) = classify(offset, line) {
                    moved.insert(meta.id.into_owned());
                    lines.push(line.to_vec());
                }
                true
            })?;
            for line in lines.iter().rev() {
                existing.extend_from_slice(line);
                existing.push(b'\n');
            }
        }
        doc.entries
            .retain(|entry| !moved.contains(entry.id.as_str()));
        if !doc.entries.is_empty() {
            doc.entries.sort_by_key(|entry| entry.created_at);
            let mut bytes = Vec::new();
            for entry in &doc.entries {
                let line = serde_json::to_vec(entry).map_err(|err| {
                    InflectError::Io(format!("serialize {}: {err}", legacy.display()))
                })?;
                bytes.extend_from_slice(&line);
                bytes.push(b'\n');
            }
            bytes.extend_from_slice(&existing);
            self.write_replacing(&with_header(bytes))?;
        }
        remove_if_exists(legacy)
    }

    /// Writes the file again with only its entries.
    fn compact(&self) -> Result<()> {
        let mut lines = Vec::new();
        {
            let Some(file) = open_existing(&self.path, false)? else {
                return Ok(());
            };
            scan_file_newest_first(&file, &self.path, |offset, line| {
                if let Line::Entry(_) = classify(offset, line) {
                    lines.push(line.to_vec());
                }
                true
            })?;
            // Closed here, before the file is replaced. Windows can refuse to replace a file
            // that is still open, even by this process.
        }
        let mut bytes = Vec::new();
        for line in lines.iter().rev() {
            bytes.extend_from_slice(line);
            bytes.push(b'\n');
        }
        self.write_replacing(&with_header(bytes))
    }

    fn write_replacing(&self, bytes: &[u8]) -> Result<()> {
        let parent = ensure_parent_dir(&self.path)?;
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(
            "{}{}.{seq}",
            temp_prefix(&self.path),
            std::process::id()
        ));
        let written = (|| -> std::io::Result<()> {
            let mut file = private_file_options()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()
        })();
        if let Err(err) = written {
            let _ = remove_file(&tmp);
            return Err(io_error("write", &tmp, err));
        }
        if let Err(err) = replace_file(&tmp, &self.path) {
            let _ = remove_file(&tmp);
            return Err(io_error("replace", &self.path, err));
        }
        Ok(())
    }

    /// Temporary copies a crash left behind, from this build or from older ones that wrote
    /// `history.json` the same way. With the exclusive lock held, no other process is writing
    /// one.
    fn remove_temp_files(&self) -> Result<()> {
        let mut prefixes = vec![temp_prefix(&self.path)];
        prefixes.extend(self.legacy_path.as_deref().map(temp_prefix));
        for prefix in prefixes {
            for path in self.files_named(&prefix)? {
                remove_if_exists(&path)?;
            }
        }
        Ok(())
    }

    /// Files beside the store whose names start with `prefix`.
    fn files_named(&self, prefix: &str) -> Result<Vec<PathBuf>> {
        let dir = ensure_parent_dir(&self.path)?;
        let entries = fs::read_dir(dir).map_err(|err| io_error("list", dir, err))?;
        Ok(entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .map(|entry| entry.path())
            .collect())
    }
}

#[derive(Clone, Copy)]
enum Lock {
    Shared,
    Exclusive,
}

struct LockGuard(File);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn matches_query(entry: &HistoryEntry, mode: Option<&ModeId>, needle: Option<&str>) -> bool {
    if mode.is_some_and(|mode| &entry.mode != mode) {
        return false;
    }
    let Some(needle) = needle else {
        return true;
    };
    entry.raw_text.to_lowercase().contains(needle)
        || entry.final_text.to_lowercase().contains(needle)
        || entry.app.as_ref().is_some_and(|app| {
            app.app_name.to_lowercase().contains(needle)
                || app
                    .window_title
                    .as_deref()
                    .is_some_and(|title| title.to_lowercase().contains(needle))
        })
}

fn parse_entry(line: &[u8]) -> Option<HistoryEntry> {
    serde_json::from_slice(line).ok()
}

fn with_header(lines: Vec<u8>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER.len() + 1 + lines.len());
    bytes.extend_from_slice(HEADER);
    bytes.push(b'\n');
    bytes.extend_from_slice(&lines);
    bytes
}

/// Appends `line` and waits until it is on disk. A save that fails part way is cut back off, so
/// no fragment of it stays. A line a crash left unfinished is closed first, so the new one
/// starts on its own line.
fn append_line(path: &Path, line: &[u8]) -> Result<()> {
    ensure_parent_dir(path)?;
    let mut file = private_file_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|err| io_error("open", path, err))?;
    make_private(&file).map_err(|err| io_error("protect", path, err))?;
    let len = file
        .metadata()
        .map_err(|err| io_error("read", path, err))?
        .len();
    let written = (|| -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(HEADER.len() + line.len() + 3);
        if len == 0 {
            bytes.extend_from_slice(HEADER);
            bytes.push(b'\n');
        } else {
            let mut last = [0u8];
            file.seek(SeekFrom::Start(len - 1))?;
            file.read_exact(&mut last)?;
            if last[0] != b'\n' {
                bytes.push(b'\n');
            }
        }
        bytes.extend_from_slice(line);
        bytes.push(b'\n');
        file.seek(SeekFrom::Start(len))?;
        file.write_all(&bytes)?;
        file.sync_all()
    })();
    if let Err(err) = written {
        let _ = file.set_len(len).and_then(|()| file.sync_all());
        return Err(io_error("append to", path, err));
    }
    Ok(())
}

/// Overwrites each `(offset, len)` line with spaces and waits until that is on disk.
fn blank_lines(file: &mut File, spans: &[(u64, usize)]) -> std::io::Result<()> {
    if spans.is_empty() {
        return Ok(());
    }
    for (offset, len) in spans {
        file.seek(SeekFrom::Start(*offset))?;
        file.write_all(&vec![b' '; *len])?;
    }
    file.sync_all()
}

fn open_existing(path: &Path, write: bool) -> Result<Option<File>> {
    match fs::OpenOptions::new().read(true).write(write).open(path) {
        Ok(file) => Ok(Some(file)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(io_error("open", path, err)),
    }
}

fn scan_file_newest_first(
    file: &File,
    path: &Path,
    mut visit: impl FnMut(u64, &[u8]) -> bool,
) -> Result<()> {
    let mut lines = LinesBackward::new(file).map_err(|err| io_error("read", path, err))?;
    while let Some((offset, line)) = lines
        .next_line()
        .map_err(|err| io_error("read", path, err))?
    {
        if !visit(offset, line) {
            break;
        }
    }
    Ok(())
}

/// Renames an unreadable `history.json` out of the way, keeping it for the user.
fn set_aside(legacy: &Path) -> Result<()> {
    let aside = legacy.with_file_name(format!(
        "{}{UNREADABLE_SUFFIX}{}",
        file_name(legacy),
        now_epoch_ms()
    ));
    replace_file(legacy, &aside).map_err(|err| io_error("set aside", legacy, err))?;
    if let Ok(file) = File::open(&aside) {
        let _ = make_private(&file);
    }
    Ok(())
}

/// History holds what the user said, so its file stays private even if it was not before.
#[cfg(unix)]
fn make_private(file: &File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = file.metadata()?.permissions().mode();
    if mode & 0o077 != 0 {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn make_private(_file: &File) -> std::io::Result<()> {
    Ok(())
}

/// Every rename the store makes. On Windows a file another program holds open can refuse it
/// for a moment, so the rename waits up to about half a second for it. The store runs on its
/// own thread, so the wait holds up no dictation.
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    rename_replacing(from, to)
}

/// Every removal the store makes, waiting the same way as `replace_file`.
fn remove_file(path: &Path) -> std::io::Result<()> {
    remove_file_retrying(path)
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(io_error("remove", path, err)),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The start of the name of a temporary copy of `path`, as `write_replacing` and older builds
/// name them.
fn temp_prefix(path: &Path) -> String {
    format!(".{}.tmp.", file_name(path))
}

fn retention_cutoff(policy: &HistoryPolicy, now_epoch_ms: u64) -> Option<u64> {
    policy
        .retention_days
        .map(|days| now_epoch_ms.saturating_sub(u64::from(days).saturating_mul(MS_PER_DAY)))
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn io_error(action: &str, path: &Path, err: std::io::Error) -> InflectError {
    InflectError::Io(format!("{action} {}: {err}", path.display()))
}

/// The lines of a file from the last to the first, each with the offset it starts at. A line
/// does not include its newline.
struct LinesBackward<'a> {
    file: &'a File,
    /// Bytes before this offset are still to be read.
    unread: u64,
    /// Bytes read from offset `unread` on. Those from `end` on were already returned.
    buf: Vec<u8>,
    end: usize,
}

impl<'a> LinesBackward<'a> {
    fn new(file: &'a File) -> std::io::Result<Self> {
        Ok(Self {
            file,
            unread: file.metadata()?.len(),
            buf: Vec::new(),
            end: 0,
        })
    }

    fn next_line(&mut self) -> std::io::Result<Option<(u64, &[u8])>> {
        loop {
            // The newline that ends the last line belongs to no line.
            let end = match self.buf[..self.end].last() {
                Some(b'\n') => self.end - 1,
                _ => self.end,
            };
            if let Some(newline) = memchr::memrchr(b'\n', &self.buf[..end]) {
                self.end = newline + 1;
                let offset = self.unread + self.end as u64;
                return Ok(Some((offset, &self.buf[newline + 1..end])));
            }
            if self.unread == 0 {
                if self.end == 0 {
                    return Ok(None);
                }
                self.end = 0;
                return Ok(Some((0, &self.buf[..end])));
            }
            let take = (self.unread as usize).min(READ_CHUNK);
            self.unread -= take as u64;
            let mut chunk = vec![0; take + self.end];
            let mut file = self.file;
            file.seek(SeekFrom::Start(self.unread))?;
            file.read_exact(&mut chunk[..take])?;
            chunk[take..].copy_from_slice(&self.buf[..self.end]);
            self.end = chunk.len();
            self.buf = chunk;
        }
    }
}
