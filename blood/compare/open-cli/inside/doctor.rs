#[derive(serde::Serialize)]
pub struct Line {
    verdict: String,
    detail: String,
}

#[derive(serde::Serialize)]
pub struct Seen {
    is_there: bool,
    readiness: Option<String>,
    dictation: Option<String>,
}

fn line(verdict: Verdict, detail: String) -> Line {
    Line { verdict: verdict.label().to_owned(), detail }
}

pub fn model(active: Option<&ModelId>, installed: &[InstalledModel]) -> Line {
    let it = check_model(active, installed);
    line(it.verdict, it.detail)
}

pub fn permission(kind: PermissionKind, state: PermissionState, required: bool) -> Line {
    let (verdict, detail) = format_permission_check(kind, state, required, false);
    line(verdict, detail)
}

pub fn folders(paths: &inflect_core::DataPaths) -> String {
    format_data_paths_detail(paths)
}

pub fn is_folder(path: &str) -> bool {
    dir_is_accessible(Path::new(path))
}

pub fn last_lines(log: &str) -> Seen {
    let it = read_app_log_summary(Path::new(log));
    Seen { is_there: it.log_exists, readiness: it.latest_readiness, dictation: it.latest_dictation }
}
