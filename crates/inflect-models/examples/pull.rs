use inflect_core::{DataPaths, DownloadPhase, ModelId, Result};
use inflect_models::{
    DownloadCancel, HuggingFaceClient, ModelStore, builtin_catalog, find_catalog_model,
    inspect_remote_gguf, resolve_download_url,
};
use std::env;
use std::process::ExitCode;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.is_empty() {
        print_usage();
        return Ok(());
    }

    let mut cancel_after_bytes: Option<u64> = None;
    let mut args = Vec::new();
    let mut i = 0;
    while i < raw_args.len() {
        if raw_args[i] == "--cancel-after-bytes" && i + 1 < raw_args.len() {
            cancel_after_bytes = raw_args[i + 1].parse::<u64>().ok();
            i += 2;
        } else {
            args.push(raw_args[i].clone());
            i += 1;
        }
    }

    match args[0].as_str() {
        "inspect-catalog" => inspect_catalog(),
        "inspect" if args.len() >= 2 => inspect_target(&args[1]),
        "search" if args.len() >= 2 => search_models(&args[1..].join(" ")),
        "list" => list_store(),
        target => pull_or_lookup(target, cancel_after_bytes),
    }
}

fn print_usage() {
    println!("Usage:");
    println!(
        "  pull <catalog-id | owner/repo | https://huggingface.co/...> [--cancel-after-bytes N]"
    );
    println!("  pull inspect-catalog");
    println!("  pull inspect <catalog-id | hf-file-link | url>");
    println!("  pull search <query>");
    println!("  pull list");
}

fn inspect_catalog() -> Result<()> {
    for spec in builtin_catalog()? {
        let url = resolve_download_url(&spec.source)?;
        let info = inspect_remote_gguf(&url)?;
        println!(
            "{} | kind={:?} confidence={:?} arch={} langs={} streaming={:?} word_ts={:?} kv={}/{} truncated={} | {}",
            spec.id,
            info.kind,
            info.confidence,
            info.architecture.as_deref().unwrap_or("-"),
            info.languages.len(),
            info.streaming,
            info.word_timestamps,
            info.kv_read,
            info.kv_count,
            info.truncated,
            info.reason
        );
    }
    Ok(())
}

fn inspect_target(target: &str) -> Result<()> {
    let url = if let Some(spec) = find_catalog_model(&ModelId::new(target))? {
        resolve_download_url(&spec.source)?
    } else if target.starts_with("http://") || target.starts_with("https://") {
        let client = HuggingFaceClient::new();
        if let Ok(repo) = client.lookup(target)
            && let Some(selected) = repo.selected
        {
            selected.download_url
        } else {
            target.to_owned()
        }
    } else {
        let client = HuggingFaceClient::new();
        let repo = client.lookup(target)?;
        let first = repo.selected.or_else(|| repo.candidates.into_iter().next());
        match first {
            Some(c) => c.download_url,
            None => {
                println!("no GGUF files found in {target}");
                return Ok(());
            }
        }
    };

    let info = inspect_remote_gguf(&url)?;
    println!("url: {url}");
    println!(
        "kind={:?} confidence={:?} arch={} name={} type={} langs={} kv={}/{} truncated={}",
        info.kind,
        info.confidence,
        info.architecture.as_deref().unwrap_or("-"),
        info.name.as_deref().unwrap_or("-"),
        info.general_type.as_deref().unwrap_or("-"),
        info.languages.len(),
        info.kv_read,
        info.kv_count,
        info.truncated,
    );
    println!("reason: {}", info.reason);
    Ok(())
}

fn search_models(query: &str) -> Result<()> {
    let client = HuggingFaceClient::new();
    let results = client.search(query, 8)?;
    for hit in results {
        println!(
            "{} | downloads={} likes={} pipeline={} license={} gated={}",
            hit.repo,
            hit.downloads,
            hit.likes,
            hit.pipeline_tag.as_deref().unwrap_or("-"),
            hit.license.as_deref().unwrap_or("-"),
            hit.gated
        );
    }
    Ok(())
}

fn list_store() -> Result<()> {
    let paths = DataPaths::resolve()?;
    let store = ModelStore::new(paths);
    let catalog = store.catalog()?;
    let installed = store.list_installed()?;
    let usage = store.disk_usage()?;
    println!("models_dir: {}", store.models_dir().display());
    println!("catalog ({}):", catalog.len());
    for spec in &catalog {
        println!(
            "  {} ({:?}, {} bytes, langs={}, recommended={})",
            spec.id,
            spec.kind,
            spec.size_bytes,
            spec.language_count(),
            spec.recommended
        );
    }
    println!("installed ({}):", installed.len());
    for model in &installed {
        println!(
            "  {} -> {} ({} bytes)",
            model.spec.id,
            model.path.display(),
            model.size_bytes
        );
    }
    println!(
        "disk_usage: managed={} partial={} external={} models_dir={} total={}",
        usage.managed_bytes,
        usage.partial_bytes,
        usage.external_bytes,
        usage.models_dir_bytes,
        usage.total_bytes
    );
    Ok(())
}

fn pull_or_lookup(target: &str, cancel_after_bytes: Option<u64>) -> Result<()> {
    let paths = DataPaths::resolve()?;
    let downloader = inflect_models::ModelDownloader::new().with_progress_interval(
        Duration::from_millis(if cancel_after_bytes.is_some() { 0 } else { 250 }),
    );
    let store = ModelStore::with_downloader(paths, downloader);

    if let Some(spec) = find_catalog_model(&ModelId::new(target))? {
        return run_pull(&store, &spec, cancel_after_bytes);
    }

    let client = HuggingFaceClient::new();
    let repo = client.lookup(target)?;

    if let Some(selected) = repo.selected {
        let inspection = client.inspect_candidate(&selected)?;
        println!(
            "classified {}: kind={:?} confidence={:?} arch={} ({})",
            selected.filename,
            inspection.kind,
            inspection.confidence,
            inspection.architecture.as_deref().unwrap_or("-"),
            inspection.reason
        );
        let spec = selected.to_model_spec_with_inspection(&inspection)?;
        return run_pull(&store, &spec, cancel_after_bytes);
    }

    println!("repo: {}", repo.repo);
    println!("pinned_revision: {}", repo.pinned_revision);
    println!("license: {}", repo.license);
    println!("languages: {}", repo.languages.len());
    println!("gguf_files ({}):", repo.candidates.len());
    for c in &repo.candidates {
        println!(
            "  {} | {} bytes | sha256={}",
            c.filename,
            c.size_bytes,
            c.sha256.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}

fn run_pull(
    store: &ModelStore,
    spec: &inflect_core::ModelSpec,
    cancel_after_bytes: Option<u64>,
) -> Result<()> {
    let cancel = DownloadCancel::new();
    let cancel_handle = cancel.clone();
    let triggered = Arc::new(AtomicBool::new(false));
    let triggered_cb = Arc::clone(&triggered);

    let installed = store.pull_spec(spec, &cancel, &mut |progress| match &progress.phase {
        DownloadPhase::Resolving => {
            println!(
                "phase=Resolving downloaded={} total={:?}",
                progress.downloaded_bytes, progress.total_bytes
            );
        }
        DownloadPhase::Downloading => {
            println!(
                "phase=Downloading downloaded={} total={:?}",
                progress.downloaded_bytes, progress.total_bytes
            );
            if let Some(limit) = cancel_after_bytes
                && progress.downloaded_bytes >= limit
                && !triggered_cb.swap(true, Ordering::SeqCst)
            {
                println!(
                    "cancelling download from another thread at {} bytes...",
                    progress.downloaded_bytes
                );
                let h = cancel_handle.clone();
                std::thread::spawn(move || h.cancel())
                    .join()
                    .expect("cancel thread");
            }
        }
        DownloadPhase::Verifying => {
            println!("phase=Verifying bytes={}", progress.downloaded_bytes);
        }
        DownloadPhase::Completed => {
            println!("phase=Completed bytes={}", progress.downloaded_bytes);
        }
        DownloadPhase::Failed { message } => {
            println!(
                "phase=Failed bytes={} message={message}",
                progress.downloaded_bytes
            );
        }
    })?;

    println!(
        "installed {} ({:?}) -> {} ({} bytes, sha256={})",
        installed.spec.id,
        installed.spec.kind,
        installed.path.display(),
        installed.size_bytes,
        installed.sha256.as_deref().unwrap_or("-")
    );
    Ok(())
}
