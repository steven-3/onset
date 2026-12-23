use inflect_core::AppContext;
use std::collections::{HashMap, HashSet};

pub const APPLICATION_FRAME_HOST_EXE: &str = "applicationframehost.exe";
pub const CORE_WINDOW_CLASS: &str = "Windows.UI.Core.CoreWindow";
pub const ES_PASSWORD_STYLE: u32 = 0x0020;
pub const DEFAULT_FILE_DESCRIPTION_CACHE_CAPACITY: usize = 256;

const PREFERRED_TRANSLATIONS: [(u16, u16); 3] =
    [(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildWindowCandidate {
    pub pid: u32,
    pub class_name: String,
}

pub fn executable_filename(exe_path: &str) -> Option<&str> {
    let trimmed = exe_path.trim().trim_end_matches('\0');
    if trimmed.is_empty() {
        return None;
    }
    let name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    (!name.is_empty()).then_some(name)
}

/// The exe a command line starts, in lower case: of `"C:\Program Files\Surf\Surf.exe" --new` that
/// is "surf.exe".
pub fn command_exe_name(command: &str) -> Option<String> {
    let command = command.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let path = match command.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        // Without quotes a path may hold spaces: it ends with its ".exe".
        None => {
            let end = command.to_ascii_lowercase().find(".exe")? + 4;
            &command[..end]
        }
    };
    executable_filename(path).map(str::to_ascii_lowercase)
}

pub fn executable_stem(exe_path: &str) -> Option<&str> {
    let filename = executable_filename(exe_path)?;
    if let Some(split) = filename.len().checked_sub(4)
        && split > 0
        && filename
            .get(split..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".exe"))
    {
        Some(&filename[..split])
    } else {
        Some(filename)
    }
}

pub fn is_application_frame_host(exe_path: &str) -> bool {
    executable_filename(exe_path)
        .is_some_and(|name| name.eq_ignore_ascii_case(APPLICATION_FRAME_HOST_EXE))
}

pub fn select_hosted_child_pid(host_pid: u32, children: &[ChildWindowCandidate]) -> Option<u32> {
    let mut fallback = None;
    for child in children {
        if child.pid == 0 || child.pid == host_pid {
            continue;
        }
        if child.class_name.eq_ignore_ascii_case(CORE_WINDOW_CLASS) {
            return Some(child.pid);
        }
        if fallback.is_none() {
            fallback = Some(child.pid);
        }
    }
    fallback
}

pub fn parse_translation_table(bytes: &[u8]) -> Vec<(u16, u16)> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[b0, b1, b2, b3]| {
            let lang = u16::from_le_bytes([b0, b1]);
            let codepage = u16::from_le_bytes([b2, b3]);
            (lang, codepage)
        })
        .collect()
}

pub fn file_description_subblocks(translations: &[(u16, u16)]) -> Vec<String> {
    let mut ordered = Vec::with_capacity(translations.len() + PREFERRED_TRANSLATIONS.len());
    let mut seen = HashSet::with_capacity(translations.len() + PREFERRED_TRANSLATIONS.len());

    let mut push_pair = |pair: (u16, u16)| {
        if seen.insert(pair) {
            ordered.push(format!(
                r"\StringFileInfo\{:04x}{:04x}\FileDescription",
                pair.0, pair.1
            ));
        }
    };

    if translations.contains(&PREFERRED_TRANSLATIONS[0]) {
        push_pair(PREFERRED_TRANSLATIONS[0]);
    }
    for &pair in translations {
        push_pair(pair);
    }
    for pair in PREFERRED_TRANSLATIONS {
        push_pair(pair);
    }
    ordered
}

fn clean_text(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub fn resolve_app_name(file_description: Option<&str>, exe_path: &str) -> Option<String> {
    if let Some(desc) = clean_text(file_description) {
        return Some(desc);
    }
    executable_stem(exe_path).map(str::to_owned)
}

pub fn resolve_bundle_id(aumid: Option<&str>, exe_path: &str) -> Option<String> {
    if let Some(id) = clean_text(aumid) {
        return Some(id);
    }
    executable_filename(exe_path).map(str::to_ascii_lowercase)
}

pub fn normalize_window_title(raw: Option<&str>) -> Option<String> {
    clean_text(raw)
}

/// Returns true only when it is safe to call `GetWindowTextLengthW`/`GetWindowTextW`.
/// For windows belonging to the current process, those calls synchronously send `WM_GETTEXT`
/// to the owning thread, which can deadlock if the UI thread is waiting on shutdown.
pub const fn should_read_window_title(
    is_secure_field: bool,
    window_pid: u32,
    current_pid: u32,
) -> bool {
    !is_secure_field && window_pid != 0 && window_pid != current_pid
}

pub fn is_win32_password_edit(class_name: &str, style: u32) -> bool {
    if (style & ES_PASSWORD_STYLE) == 0 {
        return false;
    }
    let trimmed = class_name.trim();
    trimmed.eq_ignore_ascii_case("Edit")
        || trimmed
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("RichEdit"))
        || trimmed
            .get(..19)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("WindowsForms10.EDIT"))
}

#[derive(Debug)]
pub struct FileDescriptionCache {
    entries: HashMap<String, Option<String>>,
    max_entries: usize,
}

impl Default for FileDescriptionCache {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_FILE_DESCRIPTION_CACHE_CAPACITY)
    }
}

impl FileDescriptionCache {
    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: max_entries.max(1),
        }
    }

    pub fn get(&self, exe_path: &str) -> Option<Option<String>> {
        let key = exe_path.to_ascii_lowercase();
        self.entries.get(&key).cloned()
    }

    pub fn insert(&mut self, exe_path: &str, description: Option<String>) {
        let key = exe_path.to_ascii_lowercase();
        if self.entries.len() >= self.max_entries && !self.entries.contains_key(&key) {
            self.entries.clear();
        }
        self.entries.insert(key, description);
    }

    pub fn get_or_load(
        &mut self,
        exe_path: &str,
        load: impl FnOnce(&str) -> Option<String>,
    ) -> Option<String> {
        if let Some(cached) = self.get(exe_path) {
            return cached;
        }
        let loaded = load(exe_path);
        self.insert(exe_path, loaded.clone());
        loaded
    }
}

pub fn build_app_context(
    exe_path: &str,
    file_description: Option<&str>,
    aumid: Option<&str>,
    window_title: Option<&str>,
    is_secure_field: bool,
) -> Option<AppContext> {
    let app_name = resolve_app_name(file_description, exe_path)?;
    let window_title = if is_secure_field {
        None
    } else {
        normalize_window_title(window_title)
    };
    Some(AppContext {
        bundle_id: resolve_bundle_id(aumid, exe_path),
        app_name,
        window_title,
        is_secure_field,
        secret: None,
        page: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. Reading the window title for a window owned by our own process calls
    //    GetWindowTextLengthW/GetWindowTextW, which synchronously sends WM_GETTEXT
    //    to our own GUI thread and can deadlock during shutdown.
    // 2. Reading the title for a password field leaks secret context.
    // 3. Skipping title reads for normal third-party windows or when current_pid is 0
    //    drops real window titles.

    #[test]
    fn skips_window_title_for_self_process_and_secure_fields_only() {
        assert!(!should_read_window_title(false, 4242, 4242));
        assert!(!should_read_window_title(true, 9999, 4242));
        assert!(!should_read_window_title(true, 4242, 4242));
        assert!(should_read_window_title(false, 9999, 4242));
        assert!(!should_read_window_title(false, 0, 4242));
    }
}
