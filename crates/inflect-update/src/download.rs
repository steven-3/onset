use crate::check::{
    AvailableUpdate, UpdatePolicy, build_asset_agent, file_url_to_path,
    get_following_allowed_redirects,
};
use crate::{Result, UpdateError};
use inflect_core::{BuildInfo, UpdateChannel, remove_file_retrying, rename_replacing};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const CHUNK_SIZE: usize = 64 * 1024;
const MAX_ASSET_BYTES: u64 = 2 * 1024 * 1024 * 1024;
static PART_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdate {
    pub channel: UpdateChannel,
    pub version: String,
    pub build: u64,
    pub commit: String,
    pub notes_url: String,
    pub asset_path: PathBuf,
    pub size: u64,
    pub sha256: String,
}

pub fn download_update(
    update: &AvailableUpdate,
    staging_dir: &Path,
    current: BuildInfo,
) -> Result<StagedUpdate> {
    let policy = UpdatePolicy::production()?;
    download_update_with_policy(update, staging_dir, current, &policy)
}

pub fn download_update_with_policy(
    update: &AvailableUpdate,
    staging_dir: &Path,
    current: BuildInfo,
    policy: &UpdatePolicy,
) -> Result<StagedUpdate> {
    if update.asset.size == 0 || update.asset.size > MAX_ASSET_BYTES {
        return Err(UpdateError::SizeMismatch {
            expected: update.asset.size,
            actual: 0,
        });
    }

    let fetch_url = policy.resolved_asset_fetch_url(update)?;
    fs::create_dir_all(staging_dir).map_err(|err| {
        UpdateError::Io(format!(
            "create staging dir '{}': {err}",
            staging_dir.display()
        ))
    })?;

    let dest_name = format!("{}-{}", update.build, update.asset_filename);
    let dest_path = staging_dir.join(&dest_name);

    // Reuse an already verified staged artifact so retries are idempotent.
    if dest_path.is_file()
        && let Ok((len, sha)) = compute_file_sha256(&dest_path)
        && len == update.asset.size
        && sha.eq_ignore_ascii_case(&update.asset.sha256)
    {
        return Ok(staged_from(update, dest_path, len, sha));
    }

    let part_path = part_path_for(&dest_path);
    let _ = remove_file_retrying(&part_path);

    let (downloaded, actual_sha) = if let Some(src_path) = file_url_to_path(&fetch_url) {
        copy_and_hash_file(&src_path, &part_path, update.asset.size)?
    } else {
        let agent = build_asset_agent(current.version, policy.timeouts());
        download_http_to_part(&agent, &fetch_url, &part_path, update.asset.size)?
    };

    if downloaded != update.asset.size {
        let _ = remove_file_retrying(&part_path);
        return Err(UpdateError::SizeMismatch {
            expected: update.asset.size,
            actual: downloaded,
        });
    }

    if !actual_sha.eq_ignore_ascii_case(&update.asset.sha256) {
        let _ = remove_file_retrying(&part_path);
        return Err(UpdateError::Sha256Mismatch {
            expected: update.asset.sha256.clone(),
            actual: actual_sha,
        });
    }

    rename_replacing(&part_path, &dest_path).map_err(|err| {
        let _ = remove_file_retrying(&part_path);
        UpdateError::Io(format!(
            "move staged asset into '{}': {err}",
            dest_path.display()
        ))
    })?;

    prune_older_staged_files(staging_dir, &dest_name);

    Ok(staged_from(update, dest_path, downloaded, actual_sha))
}

/// Re-reads the staged file from disk and checks that it is a regular file whose exact size and
/// SHA-256 still match the values recorded from the signed manifest inside `StagedUpdate`.
/// Call this right before applying a staged update (Mac unpack or Windows installer launch) so a
/// file swapped in the user-writable staging folder after download is caught without re-fetching.
pub fn verify_staged(staged: &StagedUpdate) -> Result<()> {
    if staged.size == 0 || staged.size > MAX_ASSET_BYTES {
        return Err(UpdateError::SizeMismatch {
            expected: staged.size,
            actual: 0,
        });
    }
    let expected_sha = crate::manifest::validate_sha256_hex(&staged.sha256)?;
    let meta = fs::symlink_metadata(&staged.asset_path).map_err(|err| {
        UpdateError::Io(format!(
            "stat staged asset '{}': {err}",
            staged.asset_path.display()
        ))
    })?;
    if !meta.file_type().is_file() {
        return Err(UpdateError::Io(format!(
            "staged asset '{}' is not a regular file",
            staged.asset_path.display()
        )));
    }
    if meta.len() != staged.size {
        return Err(UpdateError::SizeMismatch {
            expected: staged.size,
            actual: meta.len(),
        });
    }
    let (actual_len, actual_sha) = compute_file_sha256(&staged.asset_path).map_err(|err| {
        UpdateError::Io(format!(
            "read staged asset '{}': {err}",
            staged.asset_path.display()
        ))
    })?;
    if actual_len != staged.size {
        return Err(UpdateError::SizeMismatch {
            expected: staged.size,
            actual: actual_len,
        });
    }
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        return Err(UpdateError::Sha256Mismatch {
            expected: expected_sha,
            actual: actual_sha,
        });
    }
    Ok(())
}

/// Removes the staged files `current` has no use for: updates it already is or is newer than,
/// and downloads that stopped half way. A newer update stays, so the next check need not fetch it
/// again. Call it before the first check, never while a download runs.
pub fn remove_stale_staged_files(staging_dir: &Path, current: BuildInfo) {
    let Ok(entries) = fs::read_dir(staging_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        // Staged files are named `<build>-<asset>`, and downloads `<build>-<asset>.part.<n>.<n>`.
        let Some((build, asset)) = name.to_str().and_then(|name| name.split_once('-')) else {
            continue;
        };
        let Ok(build) = build.parse::<u64>() else {
            continue;
        };
        let path = entry.path();
        if (build <= current.build || asset.contains(".part.")) && path.is_file() {
            let _ = remove_file_retrying(&path);
        }
    }
}

fn staged_from(
    update: &AvailableUpdate,
    asset_path: PathBuf,
    size: u64,
    sha256: String,
) -> StagedUpdate {
    StagedUpdate {
        channel: update.channel,
        version: update.version.clone(),
        build: update.build,
        commit: update.commit.clone(),
        notes_url: update.notes_url.clone(),
        asset_path,
        size,
        sha256,
    }
}

fn copy_and_hash_file(src: &Path, part: &Path, expected_size: u64) -> Result<(u64, String)> {
    let meta = fs::metadata(src)
        .map_err(|err| UpdateError::Io(format!("stat '{}': {err}", src.display())))?;
    if meta.len() != expected_size {
        return Err(UpdateError::SizeMismatch {
            expected: expected_size,
            actual: meta.len(),
        });
    }

    let mut input = File::open(src)
        .map_err(|err| UpdateError::Io(format!("open '{}': {err}", src.display())))?;
    stream_to_part(&mut input, part, expected_size, None)
}

fn download_http_to_part(
    agent: &ureq::Agent,
    url: &str,
    part: &Path,
    expected_size: u64,
) -> Result<(u64, String)> {
    let mut response = get_following_allowed_redirects(agent, url)?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(UpdateError::Network(format!(
            "HTTP {status} downloading '{url}'"
        )));
    }

    let content_length = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());

    if let Some(cl) = content_length
        && cl != expected_size
    {
        return Err(UpdateError::SizeMismatch {
            expected: expected_size,
            actual: cl,
        });
    }

    let mut reader = response.body_mut().as_reader();
    stream_to_part(&mut reader, part, expected_size, content_length)
}

fn stream_to_part<R: Read>(
    reader: &mut R,
    part: &Path,
    expected_size: u64,
    content_length: Option<u64>,
) -> Result<(u64, String)> {
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part)
        .map_err(|err| UpdateError::Io(format!("create '{}': {err}", part.display())))?;

    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut received = 0u64;

    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                drop(out);
                let _ = remove_file_retrying(part);
                let is_timeout = matches!(
                    err.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) || err
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<ureq::Error>())
                    .is_some_and(|e| matches!(e, ureq::Error::Timeout(_)));
                if is_timeout {
                    return Err(UpdateError::Network(format!(
                        "download stalled after {received} of {expected_size} bytes: {err}"
                    )));
                }
                if received < expected_size {
                    return Err(UpdateError::TruncatedDownload {
                        expected: expected_size,
                        actual: received,
                    });
                }
                return Err(UpdateError::Network(format!("stream read error: {err}")));
            }
        };

        received = received.saturating_add(n as u64);
        if received > expected_size {
            drop(out);
            let _ = remove_file_retrying(part);
            return Err(UpdateError::SizeMismatch {
                expected: expected_size,
                actual: received,
            });
        }

        if let Err(err) = out.write_all(&buf[..n]) {
            drop(out);
            let _ = remove_file_retrying(part);
            return Err(UpdateError::Io(format!(
                "write '{}': {err}",
                part.display()
            )));
        }
        hasher.update(&buf[..n]);
    }

    if let Err(err) = out.flush().and_then(|()| out.sync_all()) {
        drop(out);
        let _ = remove_file_retrying(part);
        return Err(UpdateError::Io(format!("sync '{}': {err}", part.display())));
    }
    drop(out);

    if received < expected_size {
        let _ = remove_file_retrying(part);
        let expected = content_length.unwrap_or(expected_size);
        return Err(UpdateError::TruncatedDownload {
            expected,
            actual: received,
        });
    }

    Ok((received, format_sha256(&hasher.finalize())))
}

fn compute_file_sha256(path: &Path) -> io::Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, format_sha256(&hasher.finalize())))
}

fn format_sha256(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn part_path_for(dest: &Path) -> PathBuf {
    let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut os = OsString::from(dest.as_os_str());
    os.push(format!(".part.{}.{seq}", std::process::id()));
    PathBuf::from(os)
}

fn prune_older_staged_files(staging_dir: &Path, keep_name: &str) {
    let Ok(entries) = fs::read_dir(staging_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_str() == Some(keep_name) {
            continue;
        }
        let path = entry.path();
        if path.is_file() {
            let _ = remove_file_retrying(&path);
        }
    }
}
