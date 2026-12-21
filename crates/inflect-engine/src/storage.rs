use inflect_core::{InflectError, Result, remove_file_retrying, rename_replacing};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(crate) const fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

pub(crate) fn read_json_if_exists<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(InflectError::Io(format!("read {}: {err}", path.display())));
        }
    };

    let parsed = serde_json::from_slice(&bytes)
        .map_err(|err| InflectError::Io(format!("parse {}: {err}", path.display())))?;
    Ok(Some(parsed))
}

/// Writes settings and vocabulary. On Windows, where a virus scanner or a reader can hold a
/// file for a moment, the rename waits up to about half a second for it: the user asked for the
/// change, so losing it is worse than the wait. History writes its own files on its own thread.
pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|err| InflectError::Io(format!("serialize {}: {err}", path.display())))?;
    bytes.push(b'\n');
    write_bytes_atomic(path, &bytes)
}

/// History holds what the user said. Keep these files to their owner wherever INFLECT_HOME
/// points.
pub(crate) fn private_file_options() -> OpenOptions {
    #[allow(unused_mut)]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

pub(crate) fn ensure_parent_dir(path: &Path) -> Result<&Path> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|err| InflectError::Io(format!("create directory {}: {err}", parent.display())))?;
    Ok(parent)
}

/// Replaces `path` with `bytes` in one step: a reader sees the old file or the new one.
pub(crate) fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = ensure_parent_dir(path)?;
    let tmp_path = temp_path_for(path, parent);
    let write_result = (|| -> std::io::Result<()> {
        let mut file = private_file_options()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = remove_file_retrying(&tmp_path);
        return Err(InflectError::Io(format!(
            "write temp file {}: {err}",
            tmp_path.display()
        )));
    }

    if let Err(err) = rename_replacing(&tmp_path, path) {
        let _ = remove_file_retrying(&tmp_path);
        return Err(InflectError::Io(format!(
            "rename {} -> {}: {err}",
            tmp_path.display(),
            path.display()
        )));
    }

    Ok(())
}

fn temp_path_for(target: &Path, parent: &Path) -> PathBuf {
    let stem = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("store.json");
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{stem}.tmp.{}.{seq}", std::process::id()))
}
