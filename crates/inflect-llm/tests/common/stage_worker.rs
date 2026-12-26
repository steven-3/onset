use std::fs;
use std::path::{Path, PathBuf};

/// The fake worker reads its mode from the name it was launched under.
pub(super) fn stage(dir: &Path, name: &str) -> PathBuf {
    let bin = format!("fake_llm_worker{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().expect("test executable");
    let deps = exe.parent().expect("test executable folder");
    let src = [
        deps.join(&bin),
        deps.join("examples").join(&bin),
        deps.parent().unwrap_or(deps).join("examples").join(&bin),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .unwrap_or_else(|| panic!("cannot find {bin}. Build it with cargo test -p inflect-llm"));
    let dst = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));

    // On macOS, creating and removing hard links to the same executable in
    // parallel can kill a new worker before it reports Ready.
    #[cfg(target_os = "macos")]
    let linked = std::os::unix::fs::symlink(&src, &dst);
    #[cfg(not(target_os = "macos"))]
    let linked = fs::hard_link(&src, &dst);
    if linked.is_err() {
        fs::copy(&src, &dst).expect("copy fake_llm_worker");
    }
    dst
}
