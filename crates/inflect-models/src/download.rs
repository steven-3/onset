use crate::huggingface::resolve_download_url;
use inflect_core::copy::net_refused;
use inflect_core::{
    DownloadPhase, DownloadProgress, InflectError, ModelSpec, Result, remove_file_retrying,
    rename_replacing, web_request_failure,
};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

const CHUNK_SIZE: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 10;

/// When a download that lost its network is taken up again, counted from the last bytes that came.
/// After these it waits for a click.
pub const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

#[derive(Debug, Clone, Default)]
pub struct DownloadCancel {
    cancelled: Arc<AtomicBool>,
}

impl DownloadCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub sha256: String,
    pub already_installed: bool,
}

/// The bytes a download still needs on its disk, and the fewer bytes that are free there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpaceShort {
    pub needed: u64,
    pub free: u64,
}

#[derive(Debug, Clone)]
pub struct ModelDownloader {
    progress_interval: Duration,
    min_free_margin_bytes: u64,
    read_timeout: Duration,
    /// Where the catalog's downloads come from instead of the catalog's address.
    #[cfg(feature = "test-origin")]
    origin: Option<String>,
}

impl Default for ModelDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelDownloader {
    pub fn new() -> Self {
        Self {
            progress_interval: Duration::from_millis(100),
            min_free_margin_bytes: 16 * 1024 * 1024,
            read_timeout: Duration::from_secs(30),
            #[cfg(feature = "test-origin")]
            origin: None,
        }
    }

    /// For checks only: `origin`, such as `http://127.0.0.1:8080`, stands in for the scheme and
    /// host of every download. Sizes and hashes are checked as always.
    #[cfg(feature = "test-origin")]
    pub fn with_test_origin(mut self, origin: String) -> Self {
        self.origin = Some(origin);
        self
    }

    fn url_of(&self, spec: &ModelSpec) -> Result<String> {
        let url = resolve_download_url(&spec.source)?;
        #[cfg(feature = "test-origin")]
        if let Some(origin) = &self.origin
            && let Some((_, rest)) = url.split_once("://")
            && let Some((_, path)) = rest.split_once('/')
        {
            return Ok(format!("{origin}/{path}"));
        }
        Ok(url)
    }

    /// Whether the disk has too little space for what is left to download of `spec`.
    pub(crate) fn space_short(
        &self,
        spec: &ModelSpec,
        destination: &Path,
    ) -> Result<Option<SpaceShort>> {
        let have = fs::metadata(part_path_for(destination)).map_or(0, |part| part.len());
        let needed = spec
            .size_bytes
            .saturating_sub(have)
            .saturating_add(self.min_free_margin_bytes);
        let free = fs4::available_space(target_parent(destination))?;
        Ok((free < needed).then_some(SpaceShort { needed, free }))
    }

    pub fn with_progress_interval(mut self, interval: Duration) -> Self {
        self.progress_interval = interval;
        self
    }

    pub fn with_min_free_margin(mut self, bytes: u64) -> Self {
        self.min_free_margin_bytes = bytes;
        self
    }

    pub fn with_read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }

    pub fn download(
        &self,
        spec: &ModelSpec,
        destination: &Path,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf> {
        let cancel = DownloadCancel::new();
        Ok(self
            .download_cancellable(spec, destination, &cancel, on_progress)?
            .path)
    }

    pub fn download_cancellable(
        &self,
        spec: &ModelSpec,
        destination: &Path,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<DownloadOutcome> {
        self.download_cancellable_locked(spec, destination, cancel, on_progress)
            .map(|(outcome, _lock)| outcome)
    }

    /// Downloads like [`Self::download_cancellable`] and hands back the lock on the target. The
    /// store keeps it until the model is in its manifest, so a removal cannot slip in between
    /// the end of the download and that write.
    pub(crate) fn download_cancellable_locked(
        &self,
        spec: &ModelSpec,
        destination: &Path,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<(DownloadOutcome, TargetLock)> {
        let lock = acquire_target_lock(destination)?;
        self.download_holding_lock(spec, destination, cancel, on_progress)
            .map(|outcome| (outcome, lock))
    }

    fn download_holding_lock(
        &self,
        spec: &ModelSpec,
        destination: &Path,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<DownloadOutcome> {
        let parent = target_parent(destination);

        if destination.is_file()
            && let Some(outcome) = try_verify_existing(spec, destination, true, on_progress)?
        {
            return Ok(outcome);
        }

        if cancel.is_cancelled() {
            return Err(fail_download(
                spec,
                0,
                expected_total_hint(spec),
                on_progress,
                InflectError::Io("download cancelled".to_owned()),
            ));
        }

        let part_path = part_path_for(destination);
        let mut existing_len = prepare_existing_part(spec, &part_path)?;
        if spec.size_bytes > 0 && existing_len == spec.size_bytes {
            emit_progress(
                on_progress,
                spec,
                existing_len,
                Some(spec.size_bytes),
                DownloadPhase::Verifying,
            );
            let (len, actual_sha) = compute_file_sha256(&part_path)?;
            if len == spec.size_bytes && sha_matches(spec.sha256.as_deref(), &actual_sha) {
                give_name(&part_path, destination)?;
                emit_progress(on_progress, spec, len, Some(len), DownloadPhase::Completed);
                return Ok(DownloadOutcome {
                    path: destination.to_path_buf(),
                    size_bytes: len,
                    sha256: actual_sha,
                    already_installed: false,
                });
            }
            let _ = fs::remove_file(&part_path);
            existing_len = 0;
        }

        if spec.size_bytes > 0 {
            let remaining = spec.size_bytes.saturating_sub(existing_len);
            if let Err(err) = ensure_disk_space(parent, remaining, self.min_free_margin_bytes) {
                return Err(fail_download(
                    spec,
                    existing_len,
                    Some(spec.size_bytes),
                    on_progress,
                    err,
                ));
            }
        }

        let url = self.url_of(spec)?;
        emit_progress(
            on_progress,
            spec,
            existing_len,
            expected_total_hint(spec),
            DownloadPhase::Resolving,
        );

        let agent = self.build_agent();
        let range_header = (existing_len > 0).then(|| format!("bytes={existing_len}-"));
        let mut response = match request_following_redirects(
            &agent,
            &url,
            range_header.as_deref(),
            Some(cancel),
        ) {
            Ok(resp) => resp,
            Err(err) => {
                return Err(fail_download(
                    spec,
                    existing_len,
                    expected_total_hint(spec),
                    on_progress,
                    err,
                ));
            }
        };

        let mut status = response.status().as_u16();
        if status == 416 && existing_len > 0 {
            if let Some(total) = parse_content_range_total_only(&response)
                && total == existing_len
            {
                emit_progress(
                    on_progress,
                    spec,
                    existing_len,
                    Some(total),
                    DownloadPhase::Verifying,
                );
                let (len, actual_sha) = compute_file_sha256(&part_path)?;
                if (spec.size_bytes == 0 || len == spec.size_bytes)
                    && sha_matches(spec.sha256.as_deref(), &actual_sha)
                {
                    give_name(&part_path, destination)?;
                    emit_progress(on_progress, spec, len, Some(len), DownloadPhase::Completed);
                    return Ok(DownloadOutcome {
                        path: destination.to_path_buf(),
                        size_bytes: len,
                        sha256: actual_sha,
                        already_installed: false,
                    });
                }
            }
            let _ = fs::remove_file(&part_path);
            existing_len = 0;
            response = match request_following_redirects(&agent, &url, None, Some(cancel)) {
                Ok(resp) => resp,
                Err(err) => {
                    return Err(fail_download(
                        spec,
                        0,
                        expected_total_hint(spec),
                        on_progress,
                        err,
                    ));
                }
            };
            status = response.status().as_u16();
        }

        let content_length = parse_content_length(&response);
        let (resuming, expected_total) = match status {
            206 if existing_len > 0 => {
                let range = parse_content_range(&response);
                match range {
                    Some((start, total_opt)) if start == existing_len => {
                        let total = total_opt
                            .or_else(|| content_length.and_then(|cl| existing_len.checked_add(cl)))
                            .or_else(|| expected_total_hint(spec));
                        (true, total)
                    }
                    _ => {
                        let _ = fs::remove_file(&part_path);
                        existing_len = 0;
                        response =
                            match request_following_redirects(&agent, &url, None, Some(cancel)) {
                                Ok(resp) => resp,
                                Err(err) => {
                                    return Err(fail_download(
                                        spec,
                                        0,
                                        expected_total_hint(spec),
                                        on_progress,
                                        err,
                                    ));
                                }
                            };
                        let retry_status = response.status().as_u16();
                        if retry_status != 200 {
                            return Err(fail_download(
                                spec,
                                0,
                                expected_total_hint(spec),
                                on_progress,
                                InflectError::Network(net_refused(retry_status)),
                            ));
                        }
                        let total =
                            parse_content_length(&response).or_else(|| expected_total_hint(spec));
                        (false, total)
                    }
                }
            }
            200 => {
                if existing_len > 0 {
                    existing_len = 0;
                }
                let total = content_length.or_else(|| expected_total_hint(spec));
                (false, total)
            }
            other => {
                return Err(fail_download(
                    spec,
                    existing_len,
                    expected_total_hint(spec),
                    on_progress,
                    InflectError::Network(net_refused(other)),
                ));
            }
        };

        if let Some(total) = expected_total {
            if spec.size_bytes > 0 && total != spec.size_bytes {
                let _ = fs::remove_file(&part_path);
                return Err(fail_download(
                    spec,
                    0,
                    Some(spec.size_bytes),
                    on_progress,
                    InflectError::Network(format!(
                        "size mismatch for '{}': expected {} bytes, server reported {} bytes",
                        spec.id, spec.size_bytes, total
                    )),
                ));
            }
            if spec.size_bytes == 0 {
                let remaining = total.saturating_sub(existing_len);
                if let Err(err) = ensure_disk_space(parent, remaining, self.min_free_margin_bytes) {
                    return Err(fail_download(
                        spec,
                        existing_len,
                        Some(total),
                        on_progress,
                        err,
                    ));
                }
            }
        }

        let (mut part_file, mut hasher) = if resuming {
            let mut file = OpenOptions::new().read(true).write(true).open(&part_path)?;
            let hasher = hash_prefix(&mut file, existing_len, cancel).map_err(|err| {
                fail_download(spec, existing_len, expected_total, on_progress, err)
            })?;
            file.seek(SeekFrom::Start(existing_len))?;
            (file, hasher)
        } else {
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part_path)?;
            (file, Sha256::new())
        };

        let mut downloaded = existing_len;
        emit_progress(
            on_progress,
            spec,
            downloaded,
            expected_total,
            DownloadPhase::Downloading,
        );
        let mut last_emit = Instant::now();

        let mut reader = response.body_mut().as_reader();
        let mut buf = vec![0u8; CHUNK_SIZE];

        loop {
            if cancel.is_cancelled() {
                let _ = part_file.flush();
                return Err(fail_download(
                    spec,
                    downloaded,
                    expected_total,
                    on_progress,
                    InflectError::Io("download cancelled".to_owned()),
                ));
            }

            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    let _ = part_file.flush();
                    return Err(fail_download(
                        spec,
                        downloaded,
                        expected_total,
                        on_progress,
                        InflectError::Network(format!("stream read error for '{url}': {err}")),
                    ));
                }
            };

            part_file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            downloaded = downloaded.saturating_add(n as u64);
            // Nothing that comes now can make it right, and it could fill the disk.
            if spec.size_bytes > 0 && downloaded > spec.size_bytes {
                break;
            }

            if last_emit.elapsed() >= self.progress_interval {
                emit_progress(
                    on_progress,
                    spec,
                    downloaded,
                    expected_total,
                    DownloadPhase::Downloading,
                );
                last_emit = Instant::now();
            }

            if cancel.is_cancelled() {
                let _ = part_file.flush();
                return Err(fail_download(
                    spec,
                    downloaded,
                    expected_total,
                    on_progress,
                    InflectError::Io("download cancelled".to_owned()),
                ));
            }
        }

        part_file.flush()?;
        drop(part_file);

        if let Some(total) = expected_total
            && downloaded < total
        {
            return Err(fail_download(
                spec,
                downloaded,
                Some(total),
                on_progress,
                InflectError::Network(format!(
                    "incomplete download for '{}': received {downloaded} of {total} bytes",
                    spec.id
                )),
            ));
        }

        if spec.size_bytes > 0 && downloaded != spec.size_bytes {
            let _ = remove_file_retrying(&part_path);
            return Err(fail_download(
                spec,
                downloaded,
                Some(spec.size_bytes),
                on_progress,
                InflectError::Network(format!(
                    "size mismatch for '{}': expected {} bytes, got more",
                    spec.id, spec.size_bytes
                )),
            ));
        }

        emit_progress(
            on_progress,
            spec,
            downloaded,
            Some(downloaded),
            DownloadPhase::Verifying,
        );

        let actual_sha = format_sha256(&hasher.finalize());
        if let Some(expected_sha) = spec.sha256.as_deref()
            && !actual_sha.eq_ignore_ascii_case(expected_sha.trim())
        {
            let _ = remove_file_retrying(&part_path);
            return Err(fail_download(
                spec,
                downloaded,
                Some(downloaded),
                on_progress,
                InflectError::Network(format!(
                    "SHA-256 mismatch for '{}': expected {}, got {actual_sha}",
                    spec.id,
                    expected_sha.trim()
                )),
            ));
        }

        give_name(&part_path, destination)?;
        emit_progress(
            on_progress,
            spec,
            downloaded,
            Some(downloaded),
            DownloadPhase::Completed,
        );

        Ok(DownloadOutcome {
            path: destination.to_path_buf(),
            size_bytes: downloaded,
            sha256: actual_sha,
            already_installed: false,
        })
    }

    fn build_agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .tls_config(system_tls())
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(self.read_timeout))
            // Of one read, not of the whole file, which takes minutes on a home connection.
            .timeout_per_read(Some(self.read_timeout))
            .user_agent(concat!("inflect-models/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    }
}

/// Trusts what the system trusts, so a security program that inspects HTTPS does not stop every
/// download. What arrives is still checked against the catalog's size and SHA-256.
pub(crate) fn system_tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

pub fn compute_file_sha256(path: &Path) -> Result<(u64, String)> {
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

pub(crate) fn part_path_for(destination: &Path) -> PathBuf {
    let mut os = OsString::from(destination.as_os_str());
    os.push(".part");
    PathBuf::from(os)
}

/// Held while one model file is being downloaded or removed. Dropping it releases the lock.
#[must_use = "the target is only locked while this value is alive"]
#[derive(Debug)]
pub(crate) struct TargetLock(#[allow(dead_code)] File);

fn target_parent(destination: &Path) -> &Path {
    destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn open_target_lock_file(destination: &Path) -> Result<(File, PathBuf)> {
    let parent = target_parent(destination);
    fs::create_dir_all(parent)?;
    let locks_dir = parent.join(".locks");
    fs::create_dir_all(&locks_dir)?;
    let file_name = destination
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("model");
    let lock_path = locks_dir.join(format!("{file_name}.lock"));
    let lock_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)?;
    Ok((lock_file, lock_path))
}

/// Waits for the lock on `destination`. A download holds it for as long as it runs.
pub(crate) fn acquire_target_lock(destination: &Path) -> Result<TargetLock> {
    let (lock_file, lock_path) = open_target_lock_file(destination)?;
    lock_file.lock().map_err(|err| {
        InflectError::Io(format!(
            "failed acquiring download lock '{}': {err}",
            lock_path.display()
        ))
    })?;
    Ok(TargetLock(lock_file))
}

/// Takes the lock on `destination` only if nobody holds it. `Ok(None)` means a download of that
/// file is running.
pub(crate) fn try_acquire_target_lock(destination: &Path) -> Result<Option<TargetLock>> {
    let (lock_file, lock_path) = open_target_lock_file(destination)?;
    match lock_file.try_lock() {
        Ok(()) => Ok(Some(TargetLock(lock_file))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => Err(InflectError::Io(format!(
            "failed checking download lock '{}': {err}",
            lock_path.display()
        ))),
    }
}

/// Gives a complete, checked download its name. It is on the disk first: a PC that loses power
/// right after would otherwise have a model under that name with holes in it.
fn give_name(part_path: &Path, destination: &Path) -> Result<()> {
    OpenOptions::new().write(true).open(part_path)?.sync_all()?;
    rename_replacing(part_path, destination)?;
    Ok(())
}

fn try_verify_existing(
    spec: &ModelSpec,
    destination: &Path,
    already_installed: bool,
    on_progress: &mut dyn FnMut(DownloadProgress),
) -> Result<Option<DownloadOutcome>> {
    let meta = fs::metadata(destination)?;
    if spec.size_bytes > 0 && meta.len() != spec.size_bytes {
        return Ok(None);
    }
    let (len, actual_sha) = compute_file_sha256(destination)?;
    if spec.size_bytes > 0 && len != spec.size_bytes {
        return Ok(None);
    }
    if !sha_matches(spec.sha256.as_deref(), &actual_sha) {
        return Ok(None);
    }
    emit_progress(on_progress, spec, len, Some(len), DownloadPhase::Completed);
    Ok(Some(DownloadOutcome {
        path: destination.to_path_buf(),
        size_bytes: len,
        sha256: actual_sha,
        already_installed,
    }))
}

fn prepare_existing_part(spec: &ModelSpec, part_path: &Path) -> Result<u64> {
    if !part_path.is_file() {
        return Ok(0);
    }
    let len = fs::metadata(part_path)?.len();
    if spec.size_bytes > 0 && len > spec.size_bytes {
        let _ = fs::remove_file(part_path);
        return Ok(0);
    }
    Ok(len)
}

fn ensure_disk_space(dir: &Path, needed_bytes: u64, margin_bytes: u64) -> Result<()> {
    let available = fs4::available_space(dir).map_err(|err| {
        InflectError::Io(format!(
            "failed checking free disk space for '{}': {err}",
            dir.display()
        ))
    })?;
    let required = needed_bytes.saturating_add(margin_bytes);
    if available < required {
        return Err(InflectError::Io(format!(
            "insufficient disk space in '{}': need {} bytes ({} plus {} margin), only {} bytes available",
            dir.display(),
            required,
            needed_bytes,
            margin_bytes,
            available
        )));
    }
    Ok(())
}

pub(crate) fn request_following_redirects(
    agent: &ureq::Agent,
    initial_url: &str,
    range_header: Option<&str>,
    cancel: Option<&DownloadCancel>,
) -> Result<ureq::http::Response<ureq::Body>> {
    let mut current_url = initial_url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        if cancel.is_some_and(DownloadCancel::is_cancelled) {
            return Err(InflectError::Io("download cancelled".to_owned()));
        }
        let mut req = agent.get(&current_url);
        if let Some(range) = range_header {
            req = req.header("Range", range);
        }
        let response = req
            .call()
            .map_err(|err| InflectError::Network(web_request_failure(&current_url, &err)))?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    InflectError::Network(format!(
                        "redirect HTTP {status} missing Location header for '{current_url}'"
                    ))
                })?;
            current_url = resolve_redirect_url(&current_url, location)?;
            continue;
        }
        return Ok(response);
    }
    Err(InflectError::Network(format!(
        "too many redirects downloading '{initial_url}'"
    )))
}

fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String> {
    let trimmed = location.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Ok(trimmed.to_owned());
    }
    let Some(scheme_end) = base_url.find("://") else {
        return Err(InflectError::Network(format!(
            "cannot resolve relative redirect '{trimmed}' against '{base_url}'"
        )));
    };
    let after_scheme = &base_url[scheme_end + 3..];
    let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    let origin = &base_url[..scheme_end + 3 + host_end];
    if trimmed.starts_with('/') {
        Ok(format!("{origin}{trimmed}"))
    } else {
        Ok(format!("{origin}/{trimmed}"))
    }
}

fn hash_prefix(file: &mut File, len: u64, cancel: &DownloadCancel) -> Result<Sha256> {
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let mut remaining = len;
    while remaining > 0 {
        if cancel.is_cancelled() {
            return Err(InflectError::Io("download cancelled".to_owned()));
        }
        let to_read = (remaining as usize).min(buf.len());
        let n = file.read(&mut buf[..to_read])?;
        if n == 0 {
            return Err(InflectError::Io(
                "partial file shrank while hashing prefix".to_owned(),
            ));
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Ok(hasher)
}

fn parse_content_length(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

fn parse_content_range(response: &ureq::http::Response<ureq::Body>) -> Option<(u64, Option<u64>)> {
    let raw = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())?;
    let rest = raw.trim().strip_prefix("bytes ")?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_str, _end_str) = range_part.split_once('-')?;
    let start = start_str.trim().parse::<u64>().ok()?;
    let total = if total_part.trim() == "*" {
        None
    } else {
        total_part.trim().parse::<u64>().ok()
    };
    Some((start, total))
}

fn parse_content_range_total_only(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    let raw = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())?;
    let rest = raw.trim().strip_prefix("bytes */")?;
    rest.trim().parse::<u64>().ok()
}

fn expected_total_hint(spec: &ModelSpec) -> Option<u64> {
    (spec.size_bytes > 0).then_some(spec.size_bytes)
}

fn sha_matches(expected: Option<&str>, actual: &str) -> bool {
    match expected {
        Some(exp) => actual.eq_ignore_ascii_case(exp.trim()),
        None => true,
    }
}

fn format_sha256(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn emit_progress(
    on_progress: &mut dyn FnMut(DownloadProgress),
    spec: &ModelSpec,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    phase: DownloadPhase,
) {
    on_progress(DownloadProgress {
        model_id: spec.id.clone(),
        downloaded_bytes,
        total_bytes,
        phase,
    });
}

fn fail_download(
    spec: &ModelSpec,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    on_progress: &mut dyn FnMut(DownloadProgress),
    err: InflectError,
) -> InflectError {
    let message = inflect_core::FailureReason::from_error(&err).into_detail();
    emit_progress(
        on_progress,
        spec,
        downloaded_bytes,
        total_bytes,
        DownloadPhase::Failed { message },
    );
    err
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{DownloadPhase, ModelCapabilities, ModelId, ModelKind, ModelSource};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };
    use std::thread;

    fn sha256_hex(data: &[u8]) -> String {
        let digest = Sha256::digest(data);
        let mut out = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    }

    fn make_payload(len: usize) -> Vec<u8> {
        (0..len).map(|i| ((i * 31 + 17) & 0xff) as u8).collect()
    }

    fn url_spec(id: &str, url: String, size_bytes: u64, sha256: Option<String>) -> ModelSpec {
        ModelSpec {
            id: ModelId::new(id),
            kind: ModelKind::Speech,
            name: id.to_owned(),
            source: ModelSource::Url { url },
            sha256,
            size_bytes,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        }
    }

    fn parse_range_start(req_text: &str) -> Option<usize> {
        for line in req_text.lines() {
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("range: bytes=") {
                let start = rest.trim().split('-').next()?;
                return start.parse().ok();
            }
        }
        None
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        let mut buf = [0u8; 4096];
        let mut collected = Vec::new();
        while let Ok(n) = stream.read(&mut buf) {
            if n == 0 {
                break;
            }
            collected.extend_from_slice(&buf[..n]);
            if collected.windows(4).any(|w| w == b"\r\n\r\n") || collected.len() >= 8192 {
                break;
            }
        }
        String::from_utf8_lossy(&collected).into_owned()
    }

    /// Answers HTTPS on this computer with a certificate that nothing on it trusts.
    fn untrusted_https_server() -> String {
        let made = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
        let key = rustls::pki_types::PrivatePkcs8KeyDer::from(made.signing_key.serialize_der());
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key.into())
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = Arc::new(config);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut tls = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
                while tls.is_handshaking() && tls.complete_io(&mut stream).is_ok() {}
            }
        });
        format!("https://localhost:{port}/file")
    }

    fn trusts_what_the_system_trusts(agent: &ureq::Agent) -> bool {
        matches!(
            agent.config().tls_config().root_certs(),
            ureq::tls::RootCerts::PlatformVerifier
        )
    }

    #[test]
    fn every_request_trusts_what_the_system_trusts() {
        assert!(trusts_what_the_system_trusts(
            &ModelDownloader::new().build_agent()
        ));
        assert!(trusts_what_the_system_trusts(
            &crate::gguf::remote_http_agent()
        ));
        assert!(trusts_what_the_system_trusts(
            &crate::HuggingFaceClient::new().agent
        ));
    }

    #[test]
    fn a_certificate_nothing_trusts_is_not_called_a_missing_network() {
        let url = untrusted_https_server();
        let agent = ModelDownloader::new().build_agent();

        let err = request_following_redirects(&agent, &url, None, None).unwrap_err();

        assert_eq!(
            err,
            InflectError::Network(inflect_core::copy::NET_NOT_TRUSTED.to_owned())
        );
    }

    #[test]
    fn no_answer_is_not_called_a_certificate_problem() {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "https://localhost:{}/file",
            closed.local_addr().unwrap().port()
        );
        drop(closed);
        let agent = ModelDownloader::new().build_agent();

        let err = request_following_redirects(&agent, &url, None, None).unwrap_err();

        assert!(
            matches!(&err, InflectError::Network(text) if text.contains("HTTP request failed")),
            "{err:?}"
        );
    }

    #[test]
    fn clean_download_verifies_hash_renames_into_place_and_throttles_progress() {
        let payload = make_payload(256 * 1024);
        let expected_sha = sha256_hex(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let body = payload.clone();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_http_request(&mut stream);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).expect("header");
            for chunk in body.chunks(8 * 1024) {
                stream.write_all(chunk).expect("chunk");
            }
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("clean.gguf");
        let spec = url_spec(
            "clean",
            format!("http://{addr}/clean.gguf"),
            payload.len() as u64,
            Some(expected_sha.clone()),
        );

        let downloader = ModelDownloader::new().with_progress_interval(Duration::from_secs(60));
        let mut events = Vec::new();
        let outcome = downloader
            .download_cancellable(&spec, &dest, &DownloadCancel::new(), &mut |p| {
                events.push(p);
            })
            .expect("clean download");

        server.join().expect("server");
        assert_eq!(outcome.path, dest);
        assert_eq!(outcome.size_bytes, payload.len() as u64);
        assert_eq!(outcome.sha256, expected_sha);
        assert!(!outcome.already_installed);
        assert_eq!(std::fs::read(&dest).expect("read dest"), payload);
        assert!(!dest.with_extension("gguf.part").exists());

        assert!(events.iter().any(|e| e.phase == DownloadPhase::Resolving));
        assert!(events.iter().any(|e| e.phase == DownloadPhase::Verifying));
        assert_eq!(
            events.last().map(|e| &e.phase),
            Some(&DownloadPhase::Completed)
        );
        let downloading_events = events
            .iter()
            .filter(|e| e.phase == DownloadPhase::Downloading)
            .count();
        assert!(
            downloading_events <= 3,
            "expected throttled Downloading callbacks, got {downloading_events}"
        );
    }

    #[test]
    fn interrupted_download_resumes_with_range_and_verifies_full_sha256() {
        let payload = make_payload(192 * 1024);
        let expected_sha = sha256_hex(&payload);
        let cut_at = 64 * 1024;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let body = payload.clone();
        let saw_range = Arc::new(AtomicUsize::new(0));
        let saw_range_clone = Arc::clone(&saw_range);

        let server = thread::spawn(move || {
            let (mut s1, _) = listener.accept().expect("accept 1");
            let _ = read_http_request(&mut s1);
            let h1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s1.write_all(h1.as_bytes());
            let _ = s1.write_all(&body[..cut_at]);
            drop(s1);

            let (mut s2, _) = listener.accept().expect("accept 2");
            let req2 = read_http_request(&mut s2);
            let start = parse_range_start(&req2).expect("second request must send Range");
            saw_range_clone.store(start, Ordering::SeqCst);
            let rest = &body[start..];
            let h2 = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len() - 1,
                body.len(),
                rest.len()
            );
            s2.write_all(h2.as_bytes()).expect("h2");
            s2.write_all(rest).expect("rest");
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("resumed.gguf");
        let spec = url_spec(
            "resumed",
            format!("http://{addr}/resumed.gguf"),
            payload.len() as u64,
            Some(expected_sha.clone()),
        );
        let downloader = ModelDownloader::new();

        let first_err = downloader
            .download(&spec, &dest, &mut |_| {})
            .expect_err("truncated stream must fail");
        assert!(matches!(first_err, InflectError::Network(_)));
        assert!(
            !dest.exists(),
            "destination must not exist after truncation"
        );

        let outcome = downloader
            .download_cancellable(&spec, &dest, &DownloadCancel::new(), &mut |_| {})
            .expect("resume must succeed");
        server.join().expect("server");

        assert_eq!(saw_range.load(Ordering::SeqCst), cut_at);
        assert_eq!(outcome.sha256, expected_sha);
        assert_eq!(std::fs::read(&dest).expect("read"), payload);
    }

    #[test]
    fn hash_mismatch_deletes_part_and_leaves_nothing_installed() {
        let payload = make_payload(32 * 1024);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let body = payload.clone();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_http_request(&mut stream);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).expect("header");
            stream.write_all(&body).expect("body");
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("corrupt.gguf");
        let spec = url_spec(
            "corrupt",
            format!("http://{addr}/corrupt.gguf"),
            payload.len() as u64,
            Some("0".repeat(64)),
        );

        let err = ModelDownloader::new()
            .download(&spec, &dest, &mut |_| {})
            .expect_err("hash mismatch must fail");
        server.join().expect("server");

        assert!(matches!(err, InflectError::Network(_)));
        assert!(!dest.exists(), "corrupt file must not be installed");
        let part = PathBuf::from(format!("{}.part", dest.display()));
        assert!(!part.exists(), "corrupt .part must be removed");
    }

    #[test]
    fn not_found_404_returns_network_error_and_installs_nothing() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_http_request(&mut stream);
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found",
            );
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("missing.gguf");
        let spec = url_spec("missing", format!("http://{addr}/missing.gguf"), 1024, None);

        let err = ModelDownloader::new()
            .download(&spec, &dest, &mut |_| {})
            .expect_err("404 must fail");
        server.join().expect("server");

        assert_eq!(
            err,
            InflectError::Network(inflect_core::copy::net_refused(404))
        );
        assert!(!dest.exists());
    }

    #[test]
    fn follows_cross_origin_redirect_including_range_resume() {
        let payload = make_payload(64 * 1024);
        let expected_sha = sha256_hex(&payload);
        let pre_len = 16 * 1024;

        let cdn_listener = TcpListener::bind("127.0.0.1:0").expect("bind cdn");
        let cdn_addr = cdn_listener.local_addr().expect("cdn addr");
        let hub_listener = TcpListener::bind("127.0.0.1:0").expect("bind hub");
        let hub_addr = hub_listener.local_addr().expect("hub addr");

        let saw_cdn_range = Arc::new(AtomicUsize::new(0));
        let saw_cdn_range_clone = Arc::clone(&saw_cdn_range);
        let body = payload.clone();

        let hub = thread::spawn(move || {
            let (mut stream, _) = hub_listener.accept().expect("accept hub");
            let _ = read_http_request(&mut stream);
            let resp = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{cdn_addr}/cas/blob.gguf\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).expect("redirect");
        });

        let cdn = thread::spawn(move || {
            let (mut stream, _) = cdn_listener.accept().expect("accept cdn");
            let req = read_http_request(&mut stream);
            let start = parse_range_start(&req).unwrap_or(0);
            saw_cdn_range_clone.store(start, Ordering::SeqCst);
            let slice = &body[start..];
            let header = if start > 0 {
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len() - 1,
                    body.len(),
                    slice.len()
                )
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    slice.len()
                )
            };
            stream.write_all(header.as_bytes()).expect("cdn header");
            stream.write_all(slice).expect("cdn body");
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("redirected.gguf");
        let part = PathBuf::from(format!("{}.part", dest.display()));
        std::fs::write(&part, &payload[..pre_len]).expect("seed partial");

        let spec = url_spec(
            "redirected",
            format!("http://{hub_addr}/owner/repo/resolve/abc/model.gguf"),
            payload.len() as u64,
            Some(expected_sha.clone()),
        );

        let outcome = ModelDownloader::new()
            .download_cancellable(&spec, &dest, &DownloadCancel::new(), &mut |_| {})
            .expect("redirected download");

        hub.join().expect("hub");
        cdn.join().expect("cdn");

        assert_eq!(saw_cdn_range.load(Ordering::SeqCst), pre_len);
        assert_eq!(outcome.sha256, expected_sha);
        assert_eq!(std::fs::read(&dest).expect("read"), payload);
    }

    #[test]
    fn falls_back_to_full_download_when_server_ignores_range_header() {
        let payload = make_payload(48 * 1024);
        let expected_sha = sha256_hex(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let body = payload.clone();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let req = read_http_request(&mut stream);
            assert!(parse_range_start(&req).is_some(), "should attempt range");
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).expect("header");
            stream.write_all(&body).expect("body");
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("no-range.gguf");
        let part = PathBuf::from(format!("{}.part", dest.display()));
        std::fs::write(&part, &payload[..12_345]).expect("seed part");

        let spec = url_spec(
            "no-range",
            format!("http://{addr}/no-range.gguf"),
            payload.len() as u64,
            Some(expected_sha.clone()),
        );

        let outcome = ModelDownloader::new()
            .download_cancellable(&spec, &dest, &DownloadCancel::new(), &mut |_| {})
            .expect("fallback download");
        server.join().expect("server");

        assert_eq!(outcome.sha256, expected_sha);
        assert_eq!(std::fs::read(&dest).expect("read"), payload);
    }

    #[test]
    fn cancellation_mid_stream_stops_download_and_preserves_resumable_part() {
        let payload = make_payload(256 * 1024);
        let expected_sha = sha256_hex(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (first_chunk_tx, first_chunk_rx) = mpsc::channel::<()>();
        let (cancelled_tx, cancelled_rx) = mpsc::channel::<()>();
        let body = payload.clone();

        let server = thread::spawn(move || {
            let (mut s1, _) = listener.accept().expect("accept 1");
            let _ = read_http_request(&mut s1);
            let h1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s1.write_all(h1.as_bytes());
            let _ = s1.write_all(&body[..32 * 1024]);
            let _ = s1.flush();
            let _ = cancelled_rx.recv_timeout(Duration::from_secs(5));
            let _ = s1.write_all(&body[32 * 1024..64 * 1024]);
            drop(s1);
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("cancellable.gguf");
        let spec = url_spec(
            "cancellable",
            format!("http://{addr}/cancellable.gguf"),
            payload.len() as u64,
            Some(expected_sha),
        );

        let cancel = DownloadCancel::new();
        let cancel_trigger = cancel.clone();
        let canceller = thread::spawn(move || {
            first_chunk_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("wait chunk");
            cancel_trigger.cancel();
            let _ = cancelled_tx.send(());
        });

        let downloader = ModelDownloader::new().with_progress_interval(Duration::ZERO);
        let mut notified_chunk = false;
        let err = downloader
            .download_cancellable(&spec, &dest, &cancel, &mut |p| {
                if p.phase == DownloadPhase::Downloading
                    && p.downloaded_bytes > 0
                    && !notified_chunk
                {
                    notified_chunk = true;
                    let _ = first_chunk_tx.send(());
                }
            })
            .expect_err("cancelled download must fail");

        canceller.join().expect("canceller");
        assert!(
            err.to_string().to_ascii_lowercase().contains("cancel"),
            "got {err}"
        );
        assert!(!dest.exists());
        let part = PathBuf::from(format!("{}.part", dest.display()));
        let kept = std::fs::read(&part).expect("part stays");
        assert!(!kept.is_empty() && payload.starts_with(&kept));
        server.join().expect("server");
    }

    #[test]
    fn two_concurrent_pulls_of_same_file_download_once_and_both_succeed() {
        let payload = make_payload(128 * 1024);
        let expected_sha = sha256_hex(&payload);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let requests = Arc::new(AtomicUsize::new(0));
        let req_clone = Arc::clone(&requests);
        let body = payload.clone();

        let server = thread::spawn(move || {
            listener.set_nonblocking(false).expect("blocking");
            let (mut stream, _) = listener.accept().expect("accept");
            req_clone.fetch_add(1, Ordering::SeqCst);
            let _ = read_http_request(&mut stream);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).expect("header");
            for chunk in body.chunks(16 * 1024) {
                stream.write_all(chunk).expect("chunk");
                thread::sleep(Duration::from_millis(10));
            }
        });

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("shared.gguf");
        let spec = url_spec(
            "shared",
            format!("http://{addr}/shared.gguf"),
            payload.len() as u64,
            Some(expected_sha.clone()),
        );

        let d1 = dest.clone();
        let s1 = spec.clone();
        let t1 = thread::spawn(move || {
            ModelDownloader::new().download_cancellable(
                &s1,
                &d1,
                &DownloadCancel::new(),
                &mut |_| {},
            )
        });

        let d2 = dest.clone();
        let s2 = spec.clone();
        let t2 = thread::spawn(move || {
            ModelDownloader::new().download_cancellable(
                &s2,
                &d2,
                &DownloadCancel::new(),
                &mut |_| {},
            )
        });

        let r1 = t1.join().expect("t1").expect("pull 1");
        let r2 = t2.join().expect("t2").expect("pull 2");
        server.join().expect("server");

        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(r1.sha256, expected_sha);
        assert_eq!(r2.sha256, expected_sha);
        assert!(r1.already_installed || r2.already_installed);
        assert_eq!(std::fs::read(&dest).expect("read"), payload);
    }

    // Failure mode: the limit on a server that stops answering counts the whole file, so a home
    // connection never gets a 500 MB model.
    #[test]
    fn a_slow_download_may_take_longer_than_the_limit_on_one_read() {
        let payload = make_payload(64 * 1024);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let body = payload.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_http_request(&mut stream);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            for chunk in body.chunks(4 * 1024) {
                if stream.write_all(chunk).is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("slow.gguf");
        let spec = url_spec(
            "slow",
            format!("http://{addr}/slow.gguf"),
            payload.len() as u64,
            Some(sha256_hex(&payload)),
        );

        ModelDownloader::new()
            .with_read_timeout(Duration::from_millis(500))
            .download(&spec, &dest, &mut |_| {})
            .expect("each read is quick, the whole takes 1.6 s");
        server.join().expect("server");
        assert_eq!(std::fs::read(&dest).expect("read"), payload);
    }

    #[test]
    fn a_server_that_stops_in_the_middle_ends_the_download() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (done, wait) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_http_request(&mut stream);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 4096\r\nConnection: close\r\n\r\nabc",
            );
            let _ = wait.recv_timeout(Duration::from_secs(20));
        });
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = url_spec("stalled", format!("http://{addr}/stalled.gguf"), 4096, None);

        let started = Instant::now();
        let err = ModelDownloader::new()
            .with_read_timeout(Duration::from_millis(300))
            .download(&spec, &dir.path().join("stalled.gguf"), &mut |_| {})
            .expect_err("a silent server");
        assert!(matches!(err, InflectError::Network(_)), "got {err}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let _ = done.send(());
        server.join().expect("server");
    }

    #[test]
    fn a_server_that_sends_more_than_the_model_holds_does_not_fill_the_disk() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_http_request(&mut stream);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            // Ends early when the download hangs up.
            for _ in 0..1_000 {
                if stream.write_all(&[7; 64 * 1024]).is_err() {
                    return true;
                }
            }
            false
        });
        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("endless.gguf");
        let spec = url_spec("endless", format!("http://{addr}/endless.gguf"), 4096, None);

        let err = ModelDownloader::new()
            .download(&spec, &dest, &mut |_| {})
            .expect_err("more than the model holds");
        assert!(err.to_string().contains("size mismatch"), "got {err}");
        assert!(!dest.exists() && !part_path_for(&dest).exists());
        assert!(server.join().expect("server"), "all 64 MB were taken");
    }

    #[test]
    fn insufficient_disk_space_fails_before_starting_download() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("huge.gguf");
        let spec = url_spec(
            "huge",
            "http://127.0.0.1:9/never-contacted.gguf".to_owned(),
            u64::MAX / 2,
            None,
        );

        let err = ModelDownloader::new()
            .download(&spec, &dest, &mut |_| {})
            .expect_err("must reject insufficient space before network");
        assert!(
            err.to_string().to_ascii_lowercase().contains("space"),
            "got {err}"
        );
        assert!(!dest.exists());
    }
}
