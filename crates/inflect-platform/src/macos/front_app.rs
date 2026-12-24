use crate::macos::ax;
use inflect_core::{AppContext, Result};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use std::path::Path;
use std::time::Duration;

/// The most a paste waits to learn what stands before the cursor. An app that takes longer gets
/// the text as it is.
const CURSOR_BUDGET: Duration = Duration::from_millis(30);

#[derive(Debug, Clone)]
pub struct FrontAppInfo {
    pub pid: libc::pid_t,
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub is_electron: bool,
}

pub fn frontmost_app_info() -> Option<FrontAppInfo> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid = app.processIdentifier();
        let bundle_id = app.bundleIdentifier().map(|s| s.to_string());
        let app_name = app
            .localizedName()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let is_electron = app
            .bundleURL()
            .and_then(|url| url.path())
            .is_some_and(|bundle_path| {
                Path::new(&bundle_path.to_string())
                    .join("Contents/Frameworks/Electron Framework.framework")
                    .exists()
            });
        Some(FrontAppInfo {
            pid,
            bundle_id,
            app_name,
            is_electron,
        })
    })
}

/// The names of the apps in the Dock that run, the one in front first, without this one.
pub fn app_names() -> Vec<String> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let own = std::process::id() as libc::pid_t;
        let mut apps = workspace.runningApplications().to_vec();
        apps.retain(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular);
        let mut names: Vec<String> = Vec::new();
        for app in workspace.frontmostApplication().into_iter().chain(apps) {
            if app.processIdentifier() == own {
                continue;
            }
            if let Some(name) = app.localizedName().map(|name| name.to_string())
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        names
    })
}

/// Whether the focused field takes secret text: what `current` decides, without the window title.
pub fn is_secure_field() -> bool {
    if ax::is_secure_event_input_enabled() {
        return true;
    }
    frontmost_app_info()
        .and_then(|info| ax::focused_element_for_app(info.pid, info.is_electron))
        .as_deref()
        .is_some_and(ax::is_element_secure)
}

pub fn current() -> Result<Option<AppContext>> {
    Ok(look(false).0)
}

/// `current`, and the character right before the cursor, both from one lookup of the field.
pub fn current_and_char_before_cursor() -> Result<(Option<AppContext>, Option<char>)> {
    Ok(look(true))
}

fn look(at_cursor: bool) -> (Option<AppContext>, Option<char>) {
    let Some(info) = frontmost_app_info() else {
        return (None, None);
    };

    if ax::is_secure_event_input_enabled() {
        let app = AppContext {
            bundle_id: info.bundle_id,
            app_name: info.app_name,
            window_title: None,
            is_secure_field: true,
        };
        return (Some(app), None);
    }

    let focused = ax::focused_element_for_app(info.pid, info.is_electron);
    let is_secure_field = focused.as_deref().is_some_and(ax::is_element_secure);
    let window_title = if is_secure_field {
        None
    } else {
        ax::focused_window_title(info.pid, focused.as_deref())
    };

    let before_cursor = focused
        .as_deref()
        .filter(|_| at_cursor && !is_secure_field)
        .and_then(|field| ax::char_before_cursor(field, CURSOR_BUDGET));

    let app = AppContext {
        bundle_id: info.bundle_id,
        app_name: info.app_name,
        window_title,
        is_secure_field,
    };
    (Some(app), before_cursor)
}
