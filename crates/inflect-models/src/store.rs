use crate::catalog::{builtin_catalog, find_catalog_model};
use crate::download::{
    DownloadCancel, ModelDownloader, SpaceShort, TargetLock, part_path_for, try_acquire_target_lock,
};
use crate::gguf::{GgufInspection, inspect_gguf_file};
use inflect_core::{
    DataPaths, DownloadProgress, InflectError, InstalledModel, ModelCapabilities, ModelId,
    ModelKind, ModelSource, ModelSpec, Result, remove_file_retrying, rename_replacing,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MANIFEST_VERSION: u32 = 1;
const MANIFEST_FILENAME: &str = "manifest.json";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskUsage {
    pub managed_bytes: u64,
    pub partial_bytes: u64,
    pub external_bytes: u64,
    pub models_dir_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManifestDocument {
    version: u32,
    #[serde(default)]
    entries: Vec<ManifestEntry>,
}

impl Default for ManifestDocument {
    fn default() -> Self {
        Self {
            version: MANIFEST_VERSION,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManifestEntry {
    model: InstalledModel,
    managed_file: bool,
}

#[derive(Debug, Clone)]
pub struct ModelStore {
    paths: DataPaths,
    downloader: ModelDownloader,
}

impl ModelStore {
    pub fn new(paths: DataPaths) -> Self {
        Self::with_downloader(paths, ModelDownloader::new())
    }

    pub fn with_downloader(paths: DataPaths, downloader: ModelDownloader) -> Self {
        Self { paths, downloader }
    }

    pub fn models_dir(&self) -> PathBuf {
        self.paths.models_dir()
    }

    pub fn catalog(&self) -> Result<Vec<ModelSpec>> {
        builtin_catalog()
    }

    pub fn list_installed(&self) -> Result<Vec<InstalledModel>> {
        let manifest = self.read_manifest_unlocked()?;
        let mut installed = Vec::new();
        let mut seen_ids = HashSet::new();

        for entry in manifest.entries {
            if entry.model.path.is_file() {
                seen_ids.insert(entry.model.spec.id.clone());
                installed.push(entry.model);
            }
        }

        let dir = self.models_dir();
        if dir.is_dir() {
            for spec in builtin_catalog()? {
                if seen_ids.contains(&spec.id) {
                    continue;
                }
                if let Some(candidate_path) = self.catalog_file_path(&spec)
                    && let Ok(meta) = fs::metadata(&candidate_path)
                    && meta.is_file()
                    && (spec.size_bytes == 0 || meta.len() == spec.size_bytes)
                {
                    let installed_at = file_modified_epoch(&meta);
                    let size_bytes = meta.len();
                    let sha256 = spec.sha256.clone();
                    seen_ids.insert(spec.id.clone());
                    installed.push(InstalledModel {
                        spec,
                        path: candidate_path,
                        size_bytes,
                        sha256,
                        installed_at,
                    });
                }
            }
        }

        installed.sort_by(|a, b| a.spec.id.cmp(&b.spec.id));
        Ok(installed)
    }

    pub fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
        Ok(self
            .list_installed()?
            .into_iter()
            .find(|model| &model.spec.id == id))
    }

    pub fn resolve_path(&self, id: &ModelId) -> Result<Option<PathBuf>> {
        Ok(self.find_installed(id)?.map(|model| model.path))
    }

    /// Whether the models folder's disk has too little space for the rest of `spec`.
    pub fn space_short(&self, spec: &ModelSpec) -> Result<Option<SpaceShort>> {
        fs::create_dir_all(self.models_dir())?;
        self.downloader
            .space_short(spec, &self.destination_for_spec(spec))
    }

    pub fn pull(
        &self,
        id: &ModelId,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.pull_cancellable(id, &DownloadCancel::new(), on_progress)
    }

    pub fn pull_cancellable(
        &self,
        id: &ModelId,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let spec = find_catalog_model(id)?
            .ok_or_else(|| InflectError::Io(format!("model '{id}' not found in catalog")))?;
        self.pull_spec(&spec, cancel, on_progress)
    }

    pub fn pull_spec(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.pull_spec_with_hook(spec, cancel, on_progress, || {})
    }

    fn pull_spec_with_hook(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
        after_download: impl FnOnce(),
    ) -> Result<InstalledModel> {
        if let ModelSource::LocalFile { path } = &spec.source {
            return self.import_local_as(path, spec.kind);
        }

        let dir = self.models_dir();
        fs::create_dir_all(&dir)?;
        let destination = self.destination_for_spec(spec);

        // Keep the target locked until the manifest names the model. `remove` refuses while the
        // lock is held, so it can neither delete the file under the download nor delete a file
        // this pull is about to record.
        let (outcome, _target_lock) =
            self.downloader
                .download_cancellable_locked(spec, &destination, cancel, on_progress)?;
        after_download();

        let installed = InstalledModel {
            spec: spec.clone(),
            path: outcome.path,
            size_bytes: outcome.size_bytes,
            sha256: Some(outcome.sha256),
            installed_at: now_epoch_secs(),
        };
        // An older Onset that reads the same folder does not know this kind, and could not read a
        // manifest that names it. The checked file under its own name says enough.
        if spec.kind == ModelKind::Speaker {
            return Ok(installed);
        }

        self.with_manifest_lock(|manifest| {
            let previously_managed = manifest
                .entries
                .iter()
                .find(|e| e.model.spec.id == spec.id)
                .is_some_and(|e| e.managed_file);
            let managed_file = !outcome.already_installed || previously_managed;
            manifest.entries.retain(|e| e.model.spec.id != spec.id);
            manifest.entries.push(ManifestEntry {
                model: installed.clone(),
                managed_file,
            });
            Ok(())
        })?;

        Ok(installed)
    }

    pub fn import_local(&self, path: &Path) -> Result<InstalledModel> {
        let canonical = canonical_regular_file(path)?;
        let inspection = inspect_gguf_file(&canonical)?;
        let kind = inspection.kind.as_model_kind().ok_or_else(|| {
            InflectError::Io(format!(
                "cannot import '{}': {}",
                canonical.display(),
                inspection.reason
            ))
        })?;
        self.register_local_reference(canonical, kind, Some(&inspection))
    }

    pub fn import_local_as(&self, path: &Path, kind: ModelKind) -> Result<InstalledModel> {
        let canonical = canonical_regular_file(path)?;
        let inspection = inspect_gguf_file(&canonical)?;
        self.register_local_reference(canonical, kind, Some(&inspection))
    }

    pub fn remove(&self, id: &ModelId) -> Result<bool> {
        self.remove_with_hooks(id, remove_file_if_exists, write_manifest_atomic)
    }

    fn remove_with_hooks(
        &self,
        id: &ModelId,
        delete_file: impl Fn(&Path) -> Result<bool>,
        save_manifest: impl Fn(&Path, &Path, &ManifestDocument) -> Result<()>,
    ) -> Result<bool> {
        let dir = self.models_dir();
        if let Some(speaker) = find_catalog_model(id)?.filter(|m| m.kind == ModelKind::Speaker) {
            let path = self.destination_for_spec(&speaker);
            let _lock = lock_for_removal(id, &path)?;
            delete_file(&part_path_for(&path))?;
            return delete_file(&path);
        }
        if !self.manifest_path().is_file() {
            return Ok(false);
        }

        // A pull of this model holds the lock on its file. Removing now would delete the
        // download from under it, and waiting would freeze the caller for the length of the
        // download, so refuse at once. The order, target lock then manifest lock, matches the
        // pull.
        let managed_path = self
            .read_manifest_unlocked()?
            .entries
            .iter()
            .find(|e| &e.model.spec.id == id)
            .filter(|e| e.managed_file && path_is_inside_dir(&e.model.path, &dir))
            .map(|e| e.model.path.clone());
        let _target_lock = match &managed_path {
            Some(path) => Some(lock_for_removal(id, path)?),
            None => None,
        };

        let _lock = self.acquire_manifest_lock()?;
        let mut manifest = self.read_manifest_unlocked()?;
        let Some(pos) = manifest.entries.iter().position(|e| &e.model.spec.id == id) else {
            return Ok(false);
        };

        let entry = &manifest.entries[pos];
        let mut deleted_managed_file = false;
        if entry.managed_file && path_is_inside_dir(&entry.model.path, &dir) {
            // Delete managed files before forgetting the manifest entry so a Windows sharing
            // error never leaves an untracked multi-GB file behind. Once the managed model
            // file is deleted, that delete is the commit point: a failed manifest save must
            // not turn the removal into an error because `list_installed` already hides
            // entries whose file is absent and a later `remove` prunes the stale entry.
            let _ = delete_file(&part_path_for(&entry.model.path))?;
            deleted_managed_file = delete_file(&entry.model.path)?;
        }

        manifest.entries.remove(pos);
        let save_result = save_manifest(&dir, &self.manifest_path(), &manifest);
        resolve_remove_commit(deleted_managed_file, save_result)
    }

    pub fn disk_usage(&self) -> Result<DiskUsage> {
        let dir = self.models_dir();
        let manifest = self.read_manifest_unlocked()?;
        let mut usage = DiskUsage::default();

        if dir.is_dir() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if name_str == ".locks"
                    || name_str == MANIFEST_FILENAME
                    || (name_str.starts_with(".manifest.") && name_str.ends_with(".tmp"))
                {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                let len = meta.len();
                usage.models_dir_bytes = usage.models_dir_bytes.saturating_add(len);
                if name_str.ends_with(".part") {
                    usage.partial_bytes = usage.partial_bytes.saturating_add(len);
                }
            }
        }

        for entry in manifest.entries {
            let Ok(meta) = fs::metadata(&entry.model.path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let len = meta.len();
            if entry.managed_file && path_is_inside_dir(&entry.model.path, &dir) {
                usage.managed_bytes = usage.managed_bytes.saturating_add(len);
            } else if !path_is_inside_dir(&entry.model.path, &dir) {
                usage.external_bytes = usage.external_bytes.saturating_add(len);
            }
        }

        usage.total_bytes = usage.models_dir_bytes.saturating_add(usage.external_bytes);
        Ok(usage)
    }

    fn register_local_reference(
        &self,
        canonical: PathBuf,
        kind: ModelKind,
        inspection: Option<&GgufInspection>,
    ) -> Result<InstalledModel> {
        let meta = fs::metadata(&canonical)?;
        let size_bytes = meta.len();
        let stem = canonical
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("local-model");
        let name = inspection
            .and_then(|i| i.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| stem.to_owned());
        let license = inspection
            .and_then(|i| i.license.clone())
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| "local".to_owned());
        let languages = inspection.map(|i| i.languages.clone()).unwrap_or_default();
        let capabilities = if kind == ModelKind::Speech {
            ModelCapabilities {
                vocabulary_hints: false,
                word_timings: inspection.and_then(|i| i.word_timestamps).unwrap_or(false),
                streaming: inspection.and_then(|i| i.streaming).unwrap_or(false),
            }
        } else {
            ModelCapabilities::default()
        };

        fs::create_dir_all(self.models_dir())?;
        let base_id = format!("local-{}", sanitize_component(stem));

        self.with_manifest_lock(|manifest| {
            let id = if let Some(existing) = manifest
                .entries
                .iter()
                .find(|e| !e.managed_file && e.model.path == canonical)
            {
                existing.model.spec.id.clone()
            } else {
                allocate_unique_id(&base_id, &manifest.entries)
            };

            let spec = ModelSpec {
                id: id.clone(),
                kind,
                name: name.clone(),
                source: ModelSource::LocalFile {
                    path: canonical.clone(),
                },
                sha256: None,
                size_bytes,
                license: license.clone(),
                languages: languages.clone(),
                capabilities,
                description: Some(format!("Imported from {}", canonical.display())),
                recommended: false,
                benchmarks: None,
            };

            let installed = InstalledModel {
                spec,
                path: canonical.clone(),
                size_bytes,
                sha256: None,
                installed_at: now_epoch_secs(),
            };

            manifest.entries.retain(|e| e.model.spec.id != id);
            manifest.entries.push(ManifestEntry {
                model: installed.clone(),
                managed_file: false,
            });
            Ok(installed)
        })
    }

    fn manifest_path(&self) -> PathBuf {
        self.models_dir().join(MANIFEST_FILENAME)
    }

    fn read_manifest_unlocked(&self) -> Result<ManifestDocument> {
        let path = self.manifest_path();
        if !path.is_file() {
            return Ok(ManifestDocument::default());
        }
        let raw = fs::read_to_string(&path)?;
        serde_json::from_str(&raw).map_err(|err| {
            InflectError::Io(format!(
                "corrupt model manifest '{}': {err}",
                path.display()
            ))
        })
    }

    fn acquire_manifest_lock(&self) -> Result<File> {
        let dir = self.models_dir();
        let locks_dir = dir.join(".locks");
        fs::create_dir_all(&locks_dir)?;
        let lock_path = locks_dir.join("manifest.lock");
        let lock_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)?;
        lock_file.lock().map_err(|err| {
            InflectError::Io(format!(
                "failed acquiring manifest lock '{}': {err}",
                lock_path.display()
            ))
        })?;
        Ok(lock_file)
    }

    fn with_manifest_lock<T>(
        &self,
        mutate: impl FnOnce(&mut ManifestDocument) -> Result<T>,
    ) -> Result<T> {
        self.with_manifest_lock_if_modified(|doc| Ok((mutate(doc)?, true)))
    }

    fn with_manifest_lock_if_modified<T>(
        &self,
        mutate: impl FnOnce(&mut ManifestDocument) -> Result<(T, bool)>,
    ) -> Result<T> {
        let _lock = self.acquire_manifest_lock()?;
        let mut doc = self.read_manifest_unlocked()?;
        let (result, modified) = mutate(&mut doc)?;
        if modified {
            write_manifest_atomic(&self.models_dir(), &self.manifest_path(), &doc)?;
        }
        Ok(result)
    }

    fn catalog_file_path(&self, spec: &ModelSpec) -> Option<PathBuf> {
        let ModelSource::HuggingFace { filename, .. } = &spec.source else {
            return None;
        };
        let basename = filename.rsplit('/').next().unwrap_or(filename);
        Some(self.models_dir().join(sanitize_filename(basename)))
    }

    fn destination_for_spec(&self, spec: &ModelSpec) -> PathBuf {
        let dir = self.models_dir();
        let is_builtin = find_catalog_model(&spec.id).ok().flatten().is_some();

        match &spec.source {
            ModelSource::HuggingFace { repo, filename, .. } => {
                let basename = filename.rsplit('/').next().unwrap_or(filename);
                if is_builtin {
                    dir.join(sanitize_filename(basename))
                } else {
                    dir.join(format!(
                        "{}__{}",
                        sanitize_component(repo),
                        sanitize_filename(basename)
                    ))
                }
            }
            ModelSource::Url { .. } => {
                let base = sanitize_component(spec.id.as_str());
                if base.ends_with(".gguf") {
                    dir.join(base)
                } else {
                    dir.join(format!("{base}.gguf"))
                }
            }
            ModelSource::LocalFile { path } => path.clone(),
        }
    }
}

fn write_manifest_atomic(dir: &Path, target: &Path, doc: &ManifestDocument) -> Result<()> {
    let serialized = serde_json::to_vec_pretty(doc)
        .map_err(|err| InflectError::Io(format!("failed serializing manifest: {err}")))?;
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!(".manifest.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&serialized)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = remove_file_retrying(&tmp_path);
        return Err(err.into());
    }
    if let Err(err) = rename_replacing(&tmp_path, target) {
        let _ = remove_file_retrying(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

fn canonical_regular_file(path: &Path) -> Result<PathBuf> {
    let canonical = fs::canonicalize(path)
        .map_err(|err| InflectError::Io(format!("cannot access '{}': {err}", path.display())))?;
    let meta = fs::metadata(&canonical)?;
    if !meta.is_file() {
        return Err(InflectError::Io(format!(
            "'{}' is not a regular file",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn allocate_unique_id(base: &str, entries: &[ManifestEntry]) -> ModelId {
    let candidate = ModelId::new(base);
    if entries.iter().all(|e| e.model.spec.id != candidate) {
        return candidate;
    }
    let mut n = 2u32;
    loop {
        let next = ModelId::new(format!("{base}-{n}"));
        if entries.iter().all(|e| e.model.spec.id != next) {
            return next;
        }
        n += 1;
    }
}

fn path_is_inside_dir(path: &Path, dir: &Path) -> bool {
    let canon_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let canon_path = fs::canonicalize(path).unwrap_or_else(|_| {
        path.parent()
            .and_then(|p| fs::canonicalize(p).ok())
            .and_then(|p| path.file_name().map(|f| p.join(f)))
            .unwrap_or_else(|| path.to_path_buf())
    });
    canon_path.starts_with(&canon_dir)
}

fn resolve_remove_commit(deleted_managed_file: bool, save_result: Result<()>) -> Result<bool> {
    match save_result {
        Ok(()) => Ok(true),
        Err(_) if deleted_managed_file => Ok(true),
        Err(err) => Err(err),
    }
}

fn lock_for_removal(id: &ModelId, path: &Path) -> Result<TargetLock> {
    try_acquire_target_lock(path)?.ok_or_else(|| {
        InflectError::Io(format!(
            "model '{id}' is being downloaded; cancel the download before removing it"
        ))
    })
}

fn remove_file_if_exists(path: &Path) -> Result<bool> {
    match remove_file_retrying(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn sanitize_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches(['-', '.']);
    if trimmed.is_empty() {
        "model".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn sanitize_filename(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_start_matches('.');
    if trimmed.is_empty() {
        "model.gguf".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file_modified_epoch(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{ModelCapabilities, ModelSource};
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn sha256_hex(data: &[u8]) -> String {
        let mut out = String::with_capacity(64);
        for b in Sha256::digest(data) {
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    }

    fn build_gguf(arch: &str, name: &str, extra_stt: bool, extra_llm: bool) -> Vec<u8> {
        let mut kvs: Vec<Vec<u8>> = Vec::new();
        let push_s = |buf: &mut Vec<u8>, s: &str| {
            buf.extend_from_slice(&(s.len() as u64).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
        };
        let add_str = |kvs: &mut Vec<Vec<u8>>, k: &str, v: &str| {
            let mut e = Vec::new();
            push_s(&mut e, k);
            e.extend_from_slice(&8u32.to_le_bytes());
            push_s(&mut e, v);
            kvs.push(e);
        };
        let add_u32 = |kvs: &mut Vec<Vec<u8>>, k: &str, v: u32| {
            let mut e = Vec::new();
            push_s(&mut e, k);
            e.extend_from_slice(&4u32.to_le_bytes());
            e.extend_from_slice(&v.to_le_bytes());
            kvs.push(e);
        };
        add_str(&mut kvs, "general.architecture", arch);
        add_str(&mut kvs, "general.name", name);
        add_str(&mut kvs, "general.license", "apache-2.0");
        if extra_stt {
            add_u32(&mut kvs, "stt.frontend.sample_rate", 16_000);
        }
        if extra_llm {
            add_u32(&mut kvs, &format!("{arch}.block_count"), 16);
            add_u32(&mut kvs, &format!("{arch}.context_length"), 8192);
            add_u32(&mut kvs, &format!("{arch}.embedding_length"), 1024);
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&4u64.to_le_bytes());
        out.extend_from_slice(&(kvs.len() as u64).to_le_bytes());
        for kv in kvs {
            out.extend_from_slice(&kv);
        }
        out
    }

    fn serve_files(files: Vec<(&'static str, Vec<u8>)>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let count = files.len();
        let handle = thread::spawn(move || {
            for _ in 0..count {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if let Some((_, data)) = files.iter().find(|(p, _)| *p == path) {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(data);
                } else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn empty_store_exposes_catalog_and_zero_disk_usage() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));

        assert_eq!(store.catalog().expect("catalog").len(), 8);
        assert!(store.list_installed().expect("installed").is_empty());
        assert_eq!(
            store
                .find_installed(&ModelId::new("cohere-transcribe-2.0-nano"))
                .expect("find"),
            None
        );
        assert_eq!(
            store
                .resolve_path(&ModelId::new("cohere-transcribe-2.0-nano"))
                .expect("resolve"),
            None
        );
        assert_eq!(
            store.disk_usage().expect("disk usage"),
            DiskUsage::default()
        );
    }

    #[test]
    fn pull_spec_records_manifest_resolves_path_and_remove_deletes_only_managed_file() {
        let payload = build_gguf("cohere_v2", "Demo Speech", true, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/demo.gguf", payload.clone())]);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        let spec = ModelSpec {
            id: ModelId::new("demo-speech"),
            kind: ModelKind::Speech,
            name: "Demo Speech".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/demo.gguf"),
            },
            sha256: Some(sha.clone()),
            size_bytes: payload.len() as u64,
            license: "Apache 2.0".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };

        let installed = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("pull_spec");
        server.join().expect("server");

        assert_eq!(installed.spec.id, spec.id);
        assert_eq!(installed.size_bytes, payload.len() as u64);
        assert_eq!(installed.sha256.as_deref(), Some(sha.as_str()));
        assert!(installed.path.is_file());

        assert_eq!(
            store.resolve_path(&spec.id).expect("resolve"),
            Some(installed.path.clone())
        );
        let found = store
            .find_installed(&spec.id)
            .expect("find")
            .expect("present");
        assert_eq!(found.path, installed.path);
        assert_eq!(store.list_installed().expect("list").len(), 1);

        let usage = store.disk_usage().expect("usage");
        assert_eq!(usage.managed_bytes, payload.len() as u64);
        assert_eq!(usage.external_bytes, 0);
        assert!(usage.models_dir_bytes >= payload.len() as u64);

        assert!(store.remove(&spec.id).expect("remove"));
        assert!(!installed.path.exists(), "managed file must be removed");
        assert_eq!(store.find_installed(&spec.id).expect("find"), None);
        assert!(!store.remove(&spec.id).expect("second remove returns false"));
    }

    #[test]
    fn import_local_references_file_classifies_kind_and_remove_preserves_original() {
        let home_dir = tempfile::tempdir().expect("home");
        let external_dir = tempfile::tempdir().expect("external");
        let store = ModelStore::new(DataPaths::from_root(home_dir.path()));

        let llm_path = external_dir.path().join("my-qwen.gguf");
        let llm_bytes = build_gguf("qwen3", "My Local Qwen", false, true);
        std::fs::write(&llm_path, &llm_bytes).expect("write llm");

        let speech_path = external_dir.path().join("my-parakeet.gguf");
        let speech_bytes = build_gguf("parakeet", "My Parakeet", true, false);
        std::fs::write(&speech_path, &speech_bytes).expect("write speech");

        let vad_path = external_dir.path().join("silero-vad.gguf");
        let vad_bytes = build_gguf("silero_vad", "Silero VAD", true, false);
        std::fs::write(&vad_path, &vad_bytes).expect("write vad");

        let bad_path = external_dir.path().join("not-a-model.bin");
        std::fs::write(&bad_path, b"hello world").expect("write non-gguf");

        let imported_llm = store.import_local(&llm_path).expect("import llm");
        assert_eq!(imported_llm.spec.kind, ModelKind::Llm);
        assert_eq!(imported_llm.spec.name, "My Local Qwen");
        assert_eq!(
            imported_llm.path,
            std::fs::canonicalize(&llm_path).expect("canon")
        );

        let imported_speech = store.import_local(&speech_path).expect("import speech");
        assert_eq!(imported_speech.spec.kind, ModelKind::Speech);

        assert!(matches!(
            store.import_local(&vad_path),
            Err(InflectError::Io(_))
        ));
        assert!(matches!(
            store.import_local(&bad_path),
            Err(InflectError::Io(_))
        ));

        let usage = store.disk_usage().expect("usage");
        assert_eq!(usage.managed_bytes, 0);
        assert_eq!(
            usage.external_bytes,
            (llm_bytes.len() + speech_bytes.len()) as u64
        );

        assert!(
            store
                .remove(&imported_llm.spec.id)
                .expect("remove imported")
        );
        assert!(
            llm_path.exists(),
            "removing an imported reference must never delete user file"
        );
        assert_eq!(
            store.find_installed(&imported_llm.spec.id).expect("find"),
            None
        );
    }

    #[test]
    fn store_tolerates_unknown_files_and_never_deletes_untracked_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        std::fs::create_dir_all(store.models_dir()).expect("mkdir");

        let unknown_txt = store.models_dir().join("notes.txt");
        let unknown_gguf = store.models_dir().join("mystery.gguf");
        let stale_part = store.models_dir().join("interrupted.gguf.part");
        std::fs::write(&unknown_txt, b"keep me").expect("txt");
        std::fs::write(&unknown_gguf, b"not managed").expect("gguf");
        std::fs::write(&stale_part, b"1234567890").expect("part");

        assert!(store.list_installed().expect("list").is_empty());
        assert!(
            !store
                .remove(&ModelId::new("mystery"))
                .expect("remove unknown")
        );
        assert!(unknown_txt.exists());
        assert!(unknown_gguf.exists());

        let usage = store.disk_usage().expect("usage");
        assert_eq!(usage.partial_bytes, 10);
        assert_eq!(usage.managed_bytes, 0);
        assert_eq!(usage.models_dir_bytes, 7 + 11 + 10);
    }

    #[test]
    fn shared_models_dir_across_separate_homes_and_concurrent_manifest_writes() {
        let payload_a = build_gguf("cohere_v2", "Model A", true, false);
        let payload_b = build_gguf("qwen2", "Model B", false, true);
        let sha_a = sha256_hex(&payload_a);
        let sha_b = sha256_hex(&payload_b);
        let (base, server) = serve_files(vec![
            ("/a.gguf", payload_a.clone()),
            ("/b.gguf", payload_b.clone()),
        ]);

        let home_a = tempfile::tempdir().expect("home a");
        let home_b = tempfile::tempdir().expect("home b");
        let shared = tempfile::tempdir().expect("shared models");

        let store_a =
            ModelStore::new(DataPaths::from_root(home_a.path()).with_models_dir(shared.path()));
        let store_b =
            ModelStore::new(DataPaths::from_root(home_b.path()).with_models_dir(shared.path()));

        let spec_a = ModelSpec {
            id: ModelId::new("model-a"),
            kind: ModelKind::Speech,
            name: "Model A".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/a.gguf"),
            },
            sha256: Some(sha_a),
            size_bytes: payload_a.len() as u64,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };
        let spec_b = ModelSpec {
            id: ModelId::new("model-b"),
            kind: ModelKind::Llm,
            name: "Model B".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/b.gguf"),
            },
            sha256: Some(sha_b),
            size_bytes: payload_b.len() as u64,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };

        let sa = store_a.clone();
        let sb = store_b.clone();
        let ta = thread::spawn(move || sa.pull_spec(&spec_a, &DownloadCancel::new(), &mut |_| {}));
        let tb = thread::spawn(move || sb.pull_spec(&spec_b, &DownloadCancel::new(), &mut |_| {}));
        ta.join().expect("ta").expect("pull a");
        tb.join().expect("tb").expect("pull b");
        server.join().expect("server");

        assert_eq!(store_a.list_installed().expect("list a").len(), 2);
        assert_eq!(store_b.list_installed().expect("list b").len(), 2);
        assert!(
            store_b
                .resolve_path(&ModelId::new("model-a"))
                .expect("resolve")
                .is_some()
        );
    }

    #[test]
    fn remove_never_deletes_preexisting_file_not_created_by_store_and_import_local_as_overrides() {
        let dir = tempfile::tempdir().expect("home");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        std::fs::create_dir_all(store.models_dir()).expect("mkdir");

        let payload = build_gguf("cohere_v2", "Preexisting", true, false);
        let sha = sha256_hex(&payload);
        let preexisting = store.models_dir().join("preexisting.gguf");
        std::fs::write(&preexisting, &payload).expect("write preexisting");

        let spec = ModelSpec {
            id: ModelId::new("preexisting"),
            kind: ModelKind::Speech,
            name: "Preexisting".to_owned(),
            source: ModelSource::Url {
                url: "http://127.0.0.1:9/never-used.gguf".to_owned(),
            },
            sha256: Some(sha),
            size_bytes: payload.len() as u64,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };

        let installed = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("verify preexisting without network");
        assert_eq!(installed.path, preexisting);

        assert!(store.remove(&spec.id).expect("unregister preexisting"));
        assert!(
            preexisting.exists(),
            "store must not delete a file it did not create"
        );

        let unknown_gguf = dir.path().join("custom.gguf");
        std::fs::write(
            &unknown_gguf,
            build_gguf("exotic_arch", "Exotic", false, false),
        )
        .expect("write exotic");
        assert!(store.import_local(&unknown_gguf).is_err());
        let forced = store
            .import_local_as(&unknown_gguf, ModelKind::Llm)
            .expect("import_local_as");
        assert_eq!(forced.spec.kind, ModelKind::Llm);
    }

    // Failure modes covered:
    // 1. Delete fails while file is locked -> manifest forgets the model and leaves an orphan file.
    // 2. Partial `.part` delete fails -> main file or manifest is removed prematurely.
    // 3. Process crashes after deleting the file and before rewriting the manifest -> list_installed
    //    or a retryable remove() fails to converge cleanly.
    #[test]
    fn remove_keeps_manifest_entry_when_file_delete_fails_and_recovers_on_retry() {
        let payload = build_gguf("cohere_v2", "Locked Speech", true, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/locked.gguf", payload.clone())]);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        let spec = ModelSpec {
            id: ModelId::new("locked-speech"),
            kind: ModelKind::Speech,
            name: "Locked Speech".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/locked.gguf"),
            },
            sha256: Some(sha),
            size_bytes: payload.len() as u64,
            license: "Apache 2.0".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };

        let installed = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("pull_spec");
        server.join().expect("server");

        let part_path = part_path_for(&installed.path);
        std::fs::write(&part_path, b"stale partial").expect("write stale part");

        // 1. Failure deleting `.part` keeps both the main file and the manifest entry intact.
        let part_err = store
            .remove_with_hooks(
                &spec.id,
                |path| {
                    if path == part_path {
                        Err(InflectError::Io(
                            "simulated sharing violation on .part".to_owned(),
                        ))
                    } else {
                        remove_file_if_exists(path)
                    }
                },
                write_manifest_atomic,
            )
            .expect_err("part delete failure must abort remove");
        assert!(matches!(part_err, InflectError::Io(_)));
        assert!(installed.path.is_file());
        assert!(part_path.is_file());
        assert!(store.find_installed(&spec.id).expect("find").is_some());

        // 2. Failure deleting the main file keeps the manifest entry so retrying can clean it up.
        let main_err = store
            .remove_with_hooks(
                &spec.id,
                |path| {
                    if path == installed.path {
                        Err(InflectError::Io(
                            "simulated sharing violation on model".to_owned(),
                        ))
                    } else {
                        remove_file_if_exists(path)
                    }
                },
                write_manifest_atomic,
            )
            .expect_err("main file delete failure must preserve manifest entry");
        assert!(matches!(main_err, InflectError::Io(_)));
        assert!(installed.path.is_file());
        assert!(!part_path.exists());
        assert!(store.find_installed(&spec.id).expect("find").is_some());

        // 3. Once the lock clears, retrying `remove` deletes the file and updates the manifest.
        assert!(store.remove(&spec.id).expect("retry remove succeeds"));
        assert!(!installed.path.exists());
        assert!(store.find_installed(&spec.id).expect("find").is_none());
        assert!(!store.remove(&spec.id).expect("idempotent second remove"));
    }

    #[test]
    fn remove_cleans_stale_manifest_entry_when_file_was_already_deleted() {
        let payload = build_gguf("cohere_v2", "Crash Recovery", true, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/crash.gguf", payload.clone())]);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        let spec = ModelSpec {
            id: ModelId::new("crash-recovery"),
            kind: ModelKind::Speech,
            name: "Crash Recovery".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/crash.gguf"),
            },
            sha256: Some(sha),
            size_bytes: payload.len() as u64,
            license: "Apache 2.0".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };

        let installed = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("pull_spec");
        server.join().expect("server");

        // Simulate a crash after deleting the managed file and before rewriting manifest.json.
        std::fs::remove_file(&installed.path).expect("simulate file deletion");
        assert!(
            store.list_installed().expect("list").is_empty(),
            "stale manifest entry must not report a missing file as installed"
        );
        assert!(
            store
                .remove(&spec.id)
                .expect("cleanup stale manifest entry"),
            "remove must succeed and prune the stale manifest entry"
        );
        assert!(
            !store.remove(&spec.id).expect("already pruned"),
            "subsequent remove returns false once pruned"
        );
    }

    // Failure modes covered:
    // 1. Managed file is deleted then manifest save fails -> remove reports Err after deleting the file.
    // 2. Imported external model (nothing deleted) fails manifest save -> error is swallowed instead of returned.
    // 3. Stale manifest entry whose file is already missing (nothing deleted) fails manifest save -> error is swallowed.
    // 4. Unknown model id calls manifest save or returns Ok(true).
    #[test]
    fn remove_treats_managed_file_delete_as_commit_point_on_manifest_save_failure() {
        use std::sync::atomic::AtomicBool;

        assert!(
            resolve_remove_commit(true, Err(InflectError::Io("disk full".to_owned()))).unwrap()
        );
        assert!(
            resolve_remove_commit(false, Err(InflectError::Io("disk full".to_owned()))).is_err()
        );
        assert!(resolve_remove_commit(false, Ok(())).unwrap());

        let payload = build_gguf("cohere_v2", "Commit Point", true, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/commit.gguf", payload.clone())]);

        let home_dir = tempfile::tempdir().expect("home");
        let external_dir = tempfile::tempdir().expect("external");
        let store = ModelStore::new(DataPaths::from_root(home_dir.path()));
        let spec = ModelSpec {
            id: ModelId::new("commit-point"),
            kind: ModelKind::Speech,
            name: "Commit Point".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/commit.gguf"),
            },
            sha256: Some(sha),
            size_bytes: payload.len() as u64,
            license: "Apache 2.0".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };

        let managed = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("pull_spec");
        server.join().expect("server");

        let external_file = external_dir.path().join("external.gguf");
        std::fs::write(&external_file, &payload).expect("write external");
        let imported = store.import_local(&external_file).expect("import external");

        // 1. Managed file deleted + manifest save fails -> succeeds because file delete committed.
        let removed = store
            .remove_with_hooks(&spec.id, remove_file_if_exists, |_, _, _| {
                Err(InflectError::Io(
                    "simulated manifest save failure".to_owned(),
                ))
            })
            .expect("deleting managed file must commit even if manifest save fails");
        assert!(removed);
        assert!(!managed.path.exists(), "managed file must be gone");
        assert!(
            store.find_installed(&spec.id).expect("find").is_none(),
            "stale manifest entry must stay hidden from find_installed"
        );

        // 2. Retry pruning that stale entry (nothing deleted) when manifest save still fails -> errors.
        let stale_err = store
            .remove_with_hooks(&spec.id, remove_file_if_exists, |_, _, _| {
                Err(InflectError::Io("manifest still locked".to_owned()))
            })
            .expect_err("pruning without deleting a file must surface save failure");
        assert!(matches!(stale_err, InflectError::Io(_)));

        // Once manifest save works again, a subsequent remove prunes the stale entry cleanly.
        assert!(store.remove(&spec.id).expect("prune stale entry"));
        assert!(!store.remove(&spec.id).expect("already pruned"));

        // 3. Imported external file (nothing deleted) + manifest save fails -> returns error.
        let imported_err = store
            .remove_with_hooks(&imported.spec.id, remove_file_if_exists, |_, _, _| {
                Err(InflectError::Io("manifest locked".to_owned()))
            })
            .expect_err("imported removal with failed manifest save must error");
        assert!(matches!(imported_err, InflectError::Io(_)));
        assert!(external_file.exists());
        assert!(
            store
                .find_installed(&imported.spec.id)
                .expect("find imported")
                .is_some()
        );

        // 4. Unknown id does not attempt a save and returns Ok(false).
        let save_called = AtomicBool::new(false);
        let unknown = store
            .remove_with_hooks(
                &ModelId::new("unknown-model"),
                remove_file_if_exists,
                |_, _, _| {
                    save_called.store(true, Ordering::SeqCst);
                    Err(InflectError::Io("should not be called".to_owned()))
                },
            )
            .expect("unknown id returns Ok(false)");
        assert!(!unknown);
        assert!(!save_called.load(Ordering::SeqCst));
    }

    // Ways removing a model can go wrong while the same model is being pulled:
    // 1. remove deletes the partial download or the file under a running pull, and the pull then
    //    fails after downloading gigabytes, or records a file that is gone.
    // 2. remove waits for the pull. It runs on the engine thread, so the app freezes for the
    //    length of the download.
    // 3. remove lands between the end of the download and the pull's manifest write, deletes the
    //    fresh file, and the pull still reports the model as installed.
    #[test]
    fn remove_refuses_at_once_while_the_same_model_is_being_pulled() {
        let payload = build_gguf("whisper", "Demo Speech", true, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/demo.gguf", payload.clone())]);
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        let spec = demo_speech_spec(&base, &sha, payload.len() as u64);
        let installed = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("pull_spec");
        server.join().expect("server");
        let part = part_path_for(&installed.path);
        fs::write(&part, b"partial").expect("write part");

        // A pull of this model holds its target lock for as long as it runs.
        let pull_lock = crate::download::acquire_target_lock(&installed.path).expect("lock");

        let started = std::time::Instant::now();
        let err = store
            .remove(&spec.id)
            .expect_err("remove must refuse while the model is being pulled");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(500),
            "remove must not wait for the pull, took {:?}",
            started.elapsed()
        );
        assert!(
            err.to_string().contains("being downloaded"),
            "error should say why: {err}"
        );
        assert!(installed.path.is_file(), "model file must be untouched");
        assert!(part.is_file(), "partial download must be untouched");
        assert!(
            store.find_installed(&spec.id).expect("find").is_some(),
            "manifest entry must be untouched"
        );

        drop(pull_lock);
        assert!(store.remove(&spec.id).expect("remove after the pull ended"));
        assert!(!installed.path.exists());
        assert!(!part.exists());
    }

    #[test]
    fn remove_cannot_land_between_a_finished_download_and_its_manifest_entry() {
        let payload = build_gguf("whisper", "Demo Speech", true, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/demo.gguf", payload.clone())]);
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        let spec = demo_speech_spec(&base, &sha, payload.len() as u64);
        store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("first pull");
        server.join().expect("server");

        // The second pull finds the verified file and needs no network. The hook runs where the
        // download has ended and the manifest entry is not yet written.
        let mut removal = None;
        let installed = store
            .pull_spec_with_hook(&spec, &DownloadCancel::new(), &mut |_| {}, || {
                removal = Some(store.remove(&spec.id));
            })
            .expect("second pull");

        let err = removal
            .expect("hook ran")
            .expect_err("remove must refuse until the pull has recorded the model");
        assert!(
            err.to_string().contains("being downloaded"),
            "error should say why: {err}"
        );
        assert!(
            installed.path.is_file(),
            "a pull that reports success must leave the file in place"
        );
        assert!(store.find_installed(&spec.id).expect("find").is_some());

        assert!(
            store
                .remove(&spec.id)
                .expect("remove after the pull returned")
        );
        assert!(!installed.path.exists());
    }

    fn demo_speech_spec(base: &str, sha: &str, size_bytes: u64) -> ModelSpec {
        ModelSpec {
            id: ModelId::new("demo-speech"),
            kind: ModelKind::Speech,
            name: "Demo Speech".to_owned(),
            source: ModelSource::Url {
                url: format!("{base}/demo.gguf"),
            },
            sha256: Some(sha.to_owned()),
            size_bytes,
            license: "Apache 2.0".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        }
    }

    // Failure mode: an Onset from before the speaker model reads the same folder, finds a kind it
    // does not know in the manifest, and loses sight of every model.
    #[test]
    fn the_speaker_model_is_found_and_removed_without_an_entry_in_the_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(DataPaths::from_root(dir.path()));
        let id = ModelId::new(inflect_core::SPEAKER_MODEL);
        assert!(!store.remove(&id).expect("nothing there"));

        let payload = build_gguf("nemotron3_diar", "Voices", false, false);
        let sha = sha256_hex(&payload);
        let (base, server) = serve_files(vec![("/voices.gguf", payload.clone())]);
        let mut spec = demo_speech_spec(&base, &sha, payload.len() as u64);
        spec.id = ModelId::new("demo-voices");
        spec.kind = ModelKind::Speaker;
        spec.source = ModelSource::Url {
            url: format!("{base}/voices.gguf"),
        };
        let pulled = store
            .pull_spec(&spec, &DownloadCancel::new(), &mut |_| {})
            .expect("pull");
        server.join().expect("server");
        assert!(pulled.path.is_file() && !store.manifest_path().exists());

        // The one in the catalog, as a finished download leaves it.
        let speaker = find_catalog_model(&id).unwrap().expect("in the catalog");
        let path = store.destination_for_spec(&speaker);
        let file = File::create(&path).expect("model file");
        file.set_len(speaker.size_bytes).expect("its size");
        drop(file);
        let found = store.find_installed(&id).unwrap().expect("found");
        assert_eq!(
            (found.path, found.spec.kind),
            (path.clone(), ModelKind::Speaker)
        );
        assert!(store.remove(&id).expect("remove") && !path.exists());
        assert_eq!(store.find_installed(&id).unwrap(), None);
    }

    // Failure mode: a download that is nearly done is refused for the space of the whole file,
    // or one that cannot fit starts.
    #[test]
    fn the_space_a_download_needs_leaves_out_what_is_already_there() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::with_downloader(
            DataPaths::from_root(dir.path()),
            ModelDownloader::new().with_min_free_margin(0),
        );
        let mut spec = crate::recommended_speech_model().expect("catalog");
        assert_eq!(store.space_short(&spec).expect("read"), None);

        spec.size_bytes = u64::MAX / 2;
        let short = store.space_short(&spec).expect("read").expect("too big");
        assert_eq!(short.needed, spec.size_bytes);
        assert!(short.free > 0 && short.free < short.needed);

        fs::write(part_path_for(&store.destination_for_spec(&spec)), [0; 100]).expect("part");
        let short = store.space_short(&spec).expect("read").expect("too big");
        assert_eq!(short.needed, spec.size_bytes - 100);
    }

    #[cfg(feature = "test-origin")]
    #[test]
    fn a_test_origin_replaces_the_scheme_and_host_only() {
        let payload = b"not the model".to_vec();
        let (origin, server) = serve_files(vec![("/", payload)]);
        let origin = origin.trim_end_matches('/').to_owned();
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::with_downloader(
            DataPaths::from_root(dir.path()),
            ModelDownloader::new().with_test_origin(origin),
        );
        let id = crate::recommended_speech_model().expect("catalog").id;
        assert!(store.pull(&id, &mut |_| {}).is_err(), "the size is checked");
        server.join().expect("the test origin was asked");
    }
}
