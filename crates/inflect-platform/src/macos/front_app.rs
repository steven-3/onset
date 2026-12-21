use crate::macos::ax;
use inflect_core::{AppContext, Result};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use std::path::Path;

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
    let Some(info) = frontmost_app_info() else {
        return Ok(None);
    };

    if ax::is_secure_event_input_enabled() {
        return Ok(Some(AppContext {
            bundle_id: info.bundle_id,
            app_name: info.app_name,
            window_title: None,
            is_secure_field: true,
        }));
    }

    let focused = ax::focused_element_for_app(info.pid, info.is_electron);
    let is_secure_field = focused.as_deref().is_some_and(ax::is_element_secure);
    let window_title = if is_secure_field {
        None
    } else {
        ax::focused_window_title(info.pid, focused.as_deref())
    };

    Ok(Some(AppContext {
        bundle_id: info.bundle_id,
        app_name: info.app_name,
        window_title,
        is_secure_field,
    }))
}
