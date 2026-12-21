use crate::error::{InflectError, Result};
use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const APP_BUNDLE_ID: &str = "app.onset.mac";
pub const INFLECT_HOME_ENV: &str = "INFLECT_HOME";
pub const INFLECT_MODELS_DIR_ENV: &str = "INFLECT_MODELS_DIR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPaths {
    root: PathBuf,
    local_root: PathBuf,
    models_dir_override: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathLayoutOs {
    #[cfg(any(test, target_os = "macos"))]
    MacOs,
    #[cfg(any(test, target_os = "windows"))]
    Windows,
    #[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
    Other,
}

impl PathLayoutOs {
    const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Other
        }
    }
}

impl DataPaths {
    pub fn resolve() -> Result<Self> {
        resolve_with_env(PathLayoutOs::current(), |name| env::var_os(name))
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            local_root: root.clone(),
            root,
            models_dir_override: None,
        }
    }

    pub fn from_roots(root: impl Into<PathBuf>, local_root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            local_root: local_root.into(),
            models_dir_override: None,
        }
    }

    pub fn with_models_dir(mut self, models_dir: impl Into<PathBuf>) -> Self {
        self.models_dir_override = Some(models_dir.into());
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn local_root(&self) -> &Path {
        &self.local_root
    }

    pub fn models_dir(&self) -> PathBuf {
        self.models_dir_override
            .clone()
            .unwrap_or_else(|| self.local_root.join("models"))
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn history_path(&self) -> PathBuf {
        self.local_root.join("history.jsonl")
    }

    /// Where builds up to settings schema 2 kept History, as one JSON document.
    pub fn legacy_history_path(&self) -> PathBuf {
        self.local_root.join("history.json")
    }

    pub fn vocab_path(&self) -> PathBuf {
        self.root.join("vocab.json")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.local_root.join("logs")
    }

    pub fn log_path(&self) -> PathBuf {
        self.logs_dir().join("inflect.log")
    }

    pub fn updates_dir(&self) -> PathBuf {
        self.local_root.join("updates")
    }
}

fn trimmed_non_empty_path(value: Option<OsString>) -> Option<PathBuf> {
    let raw = value?;
    if let Some(text) = raw.to_str() {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    } else {
        (!raw.is_empty()).then(|| PathBuf::from(raw))
    }
}

fn os_non_empty_path(value: Option<OsString>) -> Option<PathBuf> {
    let raw = value?;
    let is_blank = match raw.to_str() {
        Some(text) => text.trim().is_empty(),
        None => raw.is_empty(),
    };
    (!is_blank).then(|| PathBuf::from(raw))
}

fn resolve_with_env(
    os: PathLayoutOs,
    env_var: impl Fn(&str) -> Option<OsString>,
) -> Result<DataPaths> {
    let models_dir_override = trimmed_non_empty_path(env_var(INFLECT_MODELS_DIR_ENV));
    if let Some(home_override) = trimmed_non_empty_path(env_var(INFLECT_HOME_ENV)) {
        return Ok(DataPaths {
            local_root: home_override.clone(),
            root: home_override,
            models_dir_override,
        });
    }

    let (root, local_root) = match os {
        #[cfg(any(test, target_os = "macos"))]
        PathLayoutOs::MacOs => {
            let home = os_non_empty_path(env_var("HOME")).ok_or_else(|| {
                InflectError::Io("HOME environment variable is not set".to_owned())
            })?;
            let dir = home
                .join("Library")
                .join("Application Support")
                .join("Onset");
            (dir.clone(), dir)
        }
        #[cfg(any(test, target_os = "windows"))]
        PathLayoutOs::Windows => {
            let app_data = os_non_empty_path(env_var("APPDATA")).ok_or_else(|| {
                InflectError::Io("APPDATA environment variable is not set".to_owned())
            })?;
            let local_app_data = os_non_empty_path(env_var("LOCALAPPDATA")).ok_or_else(|| {
                InflectError::Io("LOCALAPPDATA environment variable is not set".to_owned())
            })?;
            (app_data.join("Onset"), local_app_data.join("Onset"))
        }
        #[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
        PathLayoutOs::Other => {
            let dir = if let Some(xdg) = os_non_empty_path(env_var("XDG_CONFIG_HOME")) {
                xdg.join("Onset")
            } else {
                let home = os_non_empty_path(env_var("HOME")).ok_or_else(|| {
                    InflectError::Io("HOME environment variable is not set".to_owned())
                })?;
                home.join(".config").join("Onset")
            };
            (dir.clone(), dir)
        }
    };

    Ok(DataPaths {
        root,
        local_root,
        models_dir_override,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn fake_env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| OsString::from(v))
        }
    }

    // Failure modes covered:
    // 1. Windows puts models, logs, or History in roaming APPDATA instead of LOCALAPPDATA.
    // 2. Windows puts settings.json or vocab.json in LOCALAPPDATA instead of roaming APPDATA.
    // 3. INFLECT_HOME fails to unify both roots on Windows, or breaks when APPDATA/LOCALAPPDATA are unset.
    // 4. Whitespace-only INFLECT_HOME or INFLECT_MODELS_DIR overrides the real defaults.
    // 5. Missing or blank APPDATA or LOCALAPPDATA silently falls back to roaming or a relative path.
    // 6. INFLECT_MODELS_DIR fails to override models_dir independently of root and local_root.
    // 7. macOS or Linux splits root and local_root instead of keeping them identical.

    #[test]
    fn from_root_defaults_models_dir_and_allows_override() {
        let base = DataPaths::from_root("/tmp/inflect-home");
        assert_eq!(base.root(), Path::new("/tmp/inflect-home"));
        assert_eq!(base.local_root(), Path::new("/tmp/inflect-home"));
        assert_eq!(base.models_dir(), PathBuf::from("/tmp/inflect-home/models"));
        assert_eq!(
            base.settings_path(),
            PathBuf::from("/tmp/inflect-home/settings.json")
        );

        let shared = base.with_models_dir("/tmp/shared-models");
        assert_eq!(shared.root(), Path::new("/tmp/inflect-home"));
        assert_eq!(shared.local_root(), Path::new("/tmp/inflect-home"));
        assert_eq!(shared.models_dir(), PathBuf::from("/tmp/shared-models"));
        assert_eq!(
            shared.settings_path(),
            PathBuf::from("/tmp/inflect-home/settings.json")
        );
        assert_eq!(
            shared.history_path(),
            PathBuf::from("/tmp/inflect-home/history.jsonl")
        );
        assert_eq!(
            shared.vocab_path(),
            PathBuf::from("/tmp/inflect-home/vocab.json")
        );
        assert_eq!(shared.logs_dir(), PathBuf::from("/tmp/inflect-home/logs"));
    }

    #[test]
    fn windows_layout_splits_roaming_config_from_local_models_logs_and_history() {
        let paths = resolve_with_env(
            PathLayoutOs::Windows,
            fake_env(&[
                ("APPDATA", "C:\\Users\\Alice\\AppData\\Roaming"),
                ("LOCALAPPDATA", "C:\\Users\\Alice\\AppData\\Local"),
            ]),
        )
        .expect("resolve windows layout");

        let expected_roaming = PathBuf::from("C:\\Users\\Alice\\AppData\\Roaming").join("Onset");
        let expected_local = PathBuf::from("C:\\Users\\Alice\\AppData\\Local").join("Onset");
        assert_eq!(paths.root(), expected_roaming.as_path());
        assert_eq!(paths.local_root(), expected_local.as_path());
        assert_eq!(
            paths.settings_path(),
            expected_roaming.join("settings.json")
        );
        assert_eq!(paths.vocab_path(), expected_roaming.join("vocab.json"));
        assert_eq!(paths.history_path(), expected_local.join("history.jsonl"));
        assert_eq!(
            paths.legacy_history_path(),
            expected_local.join("history.json")
        );
        assert_eq!(paths.logs_dir(), expected_local.join("logs"));
        assert_eq!(
            paths.log_path(),
            expected_local.join("logs").join("inflect.log")
        );
        assert_eq!(paths.updates_dir(), expected_local.join("updates"));
        assert_eq!(paths.models_dir(), expected_local.join("models"));
    }

    #[test]
    fn windows_inflect_home_unifies_both_roots_and_models_override_stays_independent() {
        let unified = resolve_with_env(
            PathLayoutOs::Windows,
            fake_env(&[
                (INFLECT_HOME_ENV, "  D:\\worktree\\onset  "),
                (INFLECT_MODELS_DIR_ENV, "  D:\\shared-models  "),
            ]),
        )
        .expect("INFLECT_HOME works even when APPDATA and LOCALAPPDATA are unset");

        let expected = PathBuf::from("D:\\worktree\\onset");
        assert_eq!(unified.root(), expected.as_path());
        assert_eq!(unified.local_root(), expected.as_path());
        assert_eq!(unified.settings_path(), expected.join("settings.json"));
        assert_eq!(unified.vocab_path(), expected.join("vocab.json"));
        assert_eq!(unified.history_path(), expected.join("history.jsonl"));
        assert_eq!(unified.legacy_history_path(), expected.join("history.json"));
        assert_eq!(unified.logs_dir(), expected.join("logs"));
        assert_eq!(unified.models_dir(), PathBuf::from("D:\\shared-models"));

        let blank_overrides = resolve_with_env(
            PathLayoutOs::Windows,
            fake_env(&[
                (INFLECT_HOME_ENV, "   "),
                (INFLECT_MODELS_DIR_ENV, "  "),
                ("APPDATA", "C:\\Roaming"),
                ("LOCALAPPDATA", "C:\\Local"),
            ]),
        )
        .expect("blank overrides fall back to Windows AppData");
        assert_eq!(
            blank_overrides.root(),
            PathBuf::from("C:\\Roaming").join("Onset")
        );
        assert_eq!(
            blank_overrides.local_root(),
            PathBuf::from("C:\\Local").join("Onset")
        );
        assert_eq!(
            blank_overrides.models_dir(),
            PathBuf::from("C:\\Local").join("Onset").join("models")
        );
    }

    #[test]
    fn windows_layout_errors_when_appdata_or_local_appdata_is_missing_or_blank() {
        for (pairs, expected_var) in [
            (&[("LOCALAPPDATA", "C:\\Local")][..], "APPDATA"),
            (
                &[("APPDATA", "   "), ("LOCALAPPDATA", "C:\\Local")][..],
                "APPDATA",
            ),
            (&[("APPDATA", "C:\\Roaming")][..], "LOCALAPPDATA"),
            (
                &[("APPDATA", "C:\\Roaming"), ("LOCALAPPDATA", "   ")][..],
                "LOCALAPPDATA",
            ),
        ] {
            let err = resolve_with_env(PathLayoutOs::Windows, fake_env(pairs))
                .expect_err("missing Windows AppData variable must error");
            assert!(
                matches!(err, InflectError::Io(ref msg) if msg.contains(expected_var)),
                "expected error mentioning {expected_var}, got {err:?}"
            );
        }
    }

    #[test]
    fn macos_and_linux_keep_local_root_equal_to_root() {
        let mac = resolve_with_env(PathLayoutOs::MacOs, fake_env(&[("HOME", "/Users/alice")]))
            .expect("resolve macos");
        let expected_mac = PathBuf::from("/Users/alice")
            .join("Library")
            .join("Application Support")
            .join("Onset");
        assert_eq!(mac.root(), expected_mac.as_path());
        assert_eq!(mac.local_root(), expected_mac.as_path());
        assert_eq!(mac.history_path(), expected_mac.join("history.jsonl"));
        assert_eq!(mac.legacy_history_path(), expected_mac.join("history.json"));
        assert_eq!(mac.models_dir(), expected_mac.join("models"));
        assert_eq!(mac.logs_dir(), expected_mac.join("logs"));

        let linux_xdg = resolve_with_env(
            PathLayoutOs::Other,
            fake_env(&[
                ("HOME", "/home/alice"),
                ("XDG_CONFIG_HOME", "/home/alice/.cfg"),
            ]),
        )
        .expect("resolve linux xdg");
        assert_eq!(
            linux_xdg.root(),
            PathBuf::from("/home/alice/.cfg").join("Onset").as_path()
        );
        assert_eq!(linux_xdg.local_root(), linux_xdg.root());

        let linux_home = resolve_with_env(
            PathLayoutOs::Other,
            fake_env(&[("HOME", "/home/alice"), ("XDG_CONFIG_HOME", "")]),
        )
        .expect("resolve linux home");
        assert_eq!(
            linux_home.root(),
            PathBuf::from("/home/alice")
                .join(".config")
                .join("Onset")
                .as_path()
        );
        assert_eq!(linux_home.local_root(), linux_home.root());

        assert!(resolve_with_env(PathLayoutOs::MacOs, fake_env(&[])).is_err());
        assert!(resolve_with_env(PathLayoutOs::Other, fake_env(&[])).is_err());
    }

    #[test]
    fn from_roots_routes_config_to_root_and_local_data_to_local_root() {
        let roaming = PathBuf::from("/tmp/roaming");
        let local = PathBuf::from("/tmp/local");
        let split = DataPaths::from_roots(&roaming, &local);
        assert_eq!(split.root(), roaming.as_path());
        assert_eq!(split.local_root(), local.as_path());
        assert_eq!(split.settings_path(), roaming.join("settings.json"));
        assert_eq!(split.vocab_path(), roaming.join("vocab.json"));
        assert_eq!(split.history_path(), local.join("history.jsonl"));
        assert_eq!(split.legacy_history_path(), local.join("history.json"));
        assert_eq!(split.logs_dir(), local.join("logs"));
        assert_eq!(split.log_path(), local.join("logs").join("inflect.log"));
        assert_eq!(split.models_dir(), local.join("models"));

        let overridden = split.with_models_dir("/tmp/shared-models");
        assert_eq!(overridden.models_dir(), PathBuf::from("/tmp/shared-models"));
        assert_eq!(overridden.history_path(), local.join("history.jsonl"));
        assert_eq!(overridden.legacy_history_path(), local.join("history.json"));
        assert_eq!(overridden.settings_path(), roaming.join("settings.json"));
    }

    #[test]
    fn resolve_honors_models_dir_env_separately_from_home() {
        let _guard = ENV_LOCK.lock().expect("env lock");
        let prev_home = env::var_os(INFLECT_HOME_ENV);
        let prev_models = env::var_os(INFLECT_MODELS_DIR_ENV);

        unsafe {
            env::set_var(INFLECT_HOME_ENV, "/tmp/worktree-home");
            env::set_var(INFLECT_MODELS_DIR_ENV, "  /tmp/shared-models  ");
        }
        let paths = DataPaths::resolve().expect("resolve with both overrides");
        assert_eq!(paths.root(), Path::new("/tmp/worktree-home"));
        assert_eq!(paths.local_root(), Path::new("/tmp/worktree-home"));
        assert_eq!(paths.models_dir(), PathBuf::from("/tmp/shared-models"));
        assert_eq!(
            paths.settings_path(),
            PathBuf::from("/tmp/worktree-home/settings.json")
        );

        unsafe {
            env::set_var(INFLECT_MODELS_DIR_ENV, "   ");
        }
        let fallback = DataPaths::resolve().expect("blank models override falls back");
        assert_eq!(
            fallback.models_dir(),
            PathBuf::from("/tmp/worktree-home/models")
        );

        unsafe {
            match prev_home {
                Some(v) => env::set_var(INFLECT_HOME_ENV, v),
                None => env::remove_var(INFLECT_HOME_ENV),
            }
            match prev_models {
                Some(v) => env::set_var(INFLECT_MODELS_DIR_ENV, v),
                None => env::remove_var(INFLECT_MODELS_DIR_ENV),
            }
        }
    }

    // Failure modes covered:
    // 1. macOS HOME ending or starting in whitespace is trimmed to a sibling directory.
    // 2. XDG_CONFIG_HOME or Other HOME with surrounding whitespace is trimmed, or blank XDG fails to fall back.
    // 3. Windows APPDATA or LOCALAPPDATA with trailing whitespace is trimmed.
    // 4. Blank OS-supplied HOME / APPDATA / LOCALAPPDATA succeeds instead of failing.
    // 5. Explicit INFLECT_HOME or INFLECT_MODELS_DIR stops trimming surrounding whitespace.
    #[test]
    fn os_supplied_paths_preserve_whitespace_while_overrides_keep_trimming() {
        let mac = resolve_with_env(
            PathLayoutOs::MacOs,
            fake_env(&[("HOME", "/Volumes/Users/Alex ")]),
        )
        .expect("macOS HOME ending in space");
        assert_eq!(
            mac.root(),
            PathBuf::from("/Volumes/Users/Alex ")
                .join("Library")
                .join("Application Support")
                .join("Onset")
                .as_path()
        );
        assert!(resolve_with_env(PathLayoutOs::MacOs, fake_env(&[("HOME", "   \t ")])).is_err());

        let linux_xdg = resolve_with_env(
            PathLayoutOs::Other,
            fake_env(&[
                ("HOME", "/home/alex "),
                ("XDG_CONFIG_HOME", "/home/alex /cfg "),
            ]),
        )
        .expect("XDG path with trailing space");
        assert_eq!(
            linux_xdg.root(),
            PathBuf::from("/home/alex /cfg ").join("Onset").as_path()
        );

        let linux_blank_xdg = resolve_with_env(
            PathLayoutOs::Other,
            fake_env(&[("HOME", "/home/alex "), ("XDG_CONFIG_HOME", "  \t ")]),
        )
        .expect("blank XDG falls back to HOME preserving whitespace");
        assert_eq!(
            linux_blank_xdg.root(),
            PathBuf::from("/home/alex ")
                .join(".config")
                .join("Onset")
                .as_path()
        );

        let win = resolve_with_env(
            PathLayoutOs::Windows,
            fake_env(&[
                ("APPDATA", "C:\\Users\\Alex \\AppData\\Roaming "),
                ("LOCALAPPDATA", "C:\\Users\\Alex \\AppData\\Local "),
            ]),
        )
        .expect("Windows AppData paths with trailing spaces");
        assert_eq!(
            win.root(),
            PathBuf::from("C:\\Users\\Alex \\AppData\\Roaming ")
                .join("Onset")
                .as_path()
        );
        assert_eq!(
            win.local_root(),
            PathBuf::from("C:\\Users\\Alex \\AppData\\Local ")
                .join("Onset")
                .as_path()
        );

        let overrides = resolve_with_env(
            PathLayoutOs::MacOs,
            fake_env(&[
                ("HOME", "/Volumes/Users/Alex "),
                (INFLECT_HOME_ENV, "  /tmp/custom-home  "),
                (INFLECT_MODELS_DIR_ENV, "  /tmp/custom-models  "),
            ]),
        )
        .expect("overrides still trim");
        assert_eq!(overrides.root(), Path::new("/tmp/custom-home"));
        assert_eq!(overrides.models_dir(), PathBuf::from("/tmp/custom-models"));
    }
}
