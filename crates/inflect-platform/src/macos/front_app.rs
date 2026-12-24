use crate::macos::{ax, page, secure_input};
use inflect_core::{AppContext, Result, SecretField};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use objc2_application_services::AXUIElement;
use objc2_core_foundation::CFRetained;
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

pub(super) fn frontmost_pid() -> Option<libc::pid_t> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(app.processIdentifier())
    })
}

/// Why the focused field counts as one for secret text: what `current` decides, without the
/// window title.
pub fn secret_field() -> Option<SecretField> {
    match frontmost_app_info() {
        Some(info) => focused_field(&info, false).0,
        None => secure_input::without_an_app_in_front(),
    }
}

/// The focused element of the app in front, and why the words may not go there, if they may not.
/// `settled` when another look has just ended.
pub(super) fn focused_field(
    info: &FrontAppInfo,
    settled: bool,
) -> (Option<SecretField>, Option<CFRetained<AXUIElement>>) {
    secure_input::look(&secure_input::Mac { front: info }, info, settled)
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

    let (secret, focused) = focused_field(&info, false);
    let is_secure_field = secret.is_some();
    let window = if is_secure_field {
        None
    } else {
        ax::focused_window(info.pid, focused.as_deref())
    };
    let web_page = if is_secure_field {
        None
    } else {
        page::read(
            info.bundle_id.as_deref(),
            focused.as_deref(),
            window.as_ref().map(|(window, _)| &**window),
            page::LOOK_BUDGET,
        )
    };

    let before_cursor = focused
        .as_deref()
        .filter(|_| at_cursor && !is_secure_field)
        .and_then(|field| ax::char_before_cursor(field, CURSOR_BUDGET));

    let app = AppContext {
        bundle_id: info.bundle_id,
        app_name: info.app_name,
        window_title: window.and_then(|(_, title)| title),
        is_secure_field,
        secret,
        page: web_page,
    };
    (Some(app), before_cursor)
}
