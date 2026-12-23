//! The web page that has the cursor, for the style of a dictation: which apps are browsers, by the
//! system's own list, and the page's address, of which only the host is kept.
//!
//! The address comes from the browser's window (`AXDocument`) and from the web areas around the
//! cursor (`AXURL`), which name a frame inside the page too. By its source, Chromium knows the first without the
//! accessibility tree of its pages. Nothing here asks it to build one or switches anything on.

use crate::macos::ax;
use crate::macos::front_app::{self, FrontAppInfo};
use inflect_core::page::is_browser;
use inflect_core::{AppContext, WebPage};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{CFRetained, CFString, CFURL, Type};
use objc2_foundation::{NSBundle, NSString, NSURL};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The most a look at the app spends on its page. The paste waits for that look.
pub const LOOK_BUDGET: Duration = Duration::from_millis(30);
/// The most one of the later tries takes, on a thread nothing waits for.
const LATER_BUDGET: Duration = Duration::from_millis(120);
/// The waits before the later tries.
const LATER_TRIES: [Duration; 3] = [
    Duration::from_millis(80),
    Duration::from_millis(120),
    Duration::from_millis(200),
];
/// The most elements a walk to the web area passes. Pages nest deep.
const MAX_STEPS: usize = 200;

/// Asks the system for its browsers ahead of the first dictation: the first answer in a process
/// takes about 0.1 s, and later ones less than 1 ms.
pub fn warm() {
    let _ = std::thread::Builder::new()
        .name("inflect-browsers".to_owned())
        .spawn(|| opens_web_links("com.apple.Safari"));
}

/// Whether the system lists the app for opening https links. It is asked once for every app seen
/// in front, so a browser installed later is found too.
pub fn opens_web_links(bundle_id: &str) -> bool {
    static SEEN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|err| err.into_inner());
    let seen = seen.get_or_insert_default();
    if let Some(&opens) = seen.get(bundle_id) {
        return opens;
    }
    seen.extend(web_link_apps().into_iter().map(|id| (id, true)));
    *seen.entry(bundle_id.to_owned()).or_insert(false)
}

/// The bundle ids of every app the system would open an https link with.
fn web_link_apps() -> Vec<String> {
    autoreleasepool(|_| {
        let Some(link) = NSURL::URLWithString(&NSString::from_str("https://example.com/")) else {
            return Vec::new();
        };
        NSWorkspace::sharedWorkspace()
            .URLsForApplicationsToOpenURL(&link)
            .iter()
            .filter_map(|app| NSBundle::bundleWithURL(&app)?.bundleIdentifier())
            .map(|id| id.to_string())
            .collect()
    })
}

/// The page in `window` with `focused` in it. `None` when the app is no browser and its field is
/// in no web page. The caller has made sure that the field takes no secret text.
pub fn read(
    bundle_id: Option<&str>,
    focused: Option<&AXUIElement>,
    window: Option<&AXUIElement>,
    budget: Duration,
) -> Option<WebPage> {
    let deadline = Instant::now() + budget;
    let in_browser = bundle_id.is_some_and(|id| is_browser(id) || opens_web_links(id));
    // The window first: one question, and it names the page even while the cursor is elsewhere.
    let of_window = window
        .filter(|_| in_browser)
        .and_then(|window| address(window, "AXDocument", deadline));
    let areas = focused.map(|field| web_areas_around(field, deadline));
    let in_page = areas.as_ref().is_some_and(|areas| areas.found);
    if !in_browser && !in_page {
        return None;
    }
    let of_areas = areas.map(|areas| areas.addresses).unwrap_or_default();
    Some(WebPage::from_addresses(
        in_browser,
        of_areas.into_iter().chain(of_window),
    ))
}

/// Asks the browser in front for its page again, a few times over less than a second.
pub fn read_later(app: &AppContext) -> Option<WebPage> {
    LATER_TRIES.iter().find_map(|&wait| {
        std::thread::sleep(wait);
        let info = front_app::frontmost_app_info()?;
        if info.bundle_id != app.bundle_id {
            return None;
        }
        of_app(&info, LATER_BUDGET).filter(|page| page.hosts.is_some())
    })
}

fn of_app(info: &FrontAppInfo, budget: Duration) -> Option<WebPage> {
    if ax::is_secure_event_input_enabled() {
        return None;
    }
    let focused = ax::focused_element_for_app(info.pid, info.is_electron);
    if focused.as_deref().is_some_and(ax::is_element_secure) {
        return None;
    }
    let window = ax::focused_window(info.pid, focused.as_deref()).map(|(window, _)| window);
    read(
        info.bundle_id.as_deref(),
        focused.as_deref(),
        window.as_deref(),
        budget,
    )
}

#[derive(Default)]
struct WebAreas {
    found: bool,
    /// Innermost first.
    addresses: Vec<String>,
}

/// The web areas from `field` up to its window: the page, and the frames in it that hold the
/// cursor.
fn web_areas_around(field: &AXUIElement, deadline: Instant) -> WebAreas {
    let mut areas = WebAreas::default();
    let mut element: CFRetained<AXUIElement> = field.retain();
    for _ in 0..MAX_STEPS {
        if !may_ask(&element, deadline) {
            break;
        }
        match ax::copy_string_attribute(&element, "AXRole").as_deref() {
            Some("AXWebArea") => {
                areas.found = true;
                areas.addresses.extend(address(&element, "AXURL", deadline));
            }
            None | Some("AXWindow" | "AXSheet" | "AXApplication") => break,
            Some(_) => {}
        }
        if !may_ask(&element, deadline) {
            break;
        }
        let Some(parent) = ax::copy_element_attribute(&element, "AXParent") else {
            break;
        };
        element = parent;
    }
    areas
}

/// An address the system gives as text or as a URL.
fn address(element: &AXUIElement, attribute: &str, deadline: Instant) -> Option<String> {
    if !may_ask(element, deadline) {
        return None;
    }
    let value = ax::copy_attribute_value(element, attribute)?;
    let text = match value.downcast::<CFURL>() {
        Ok(url) => url.string().to_string(),
        Err(value) => value.downcast::<CFString>().ok()?.to_string(),
    };
    (!text.is_empty()).then_some(text)
}

/// Gives the next question to `element` what is left of the time.
fn may_ask(element: &AXUIElement, deadline: Instant) -> bool {
    let left = deadline.saturating_duration_since(Instant::now());
    // Zero would mean the system's own wait, which is seconds.
    if left.is_zero() {
        return false;
    }
    ax::set_messaging_timeout(element, left.as_secs_f32());
    true
}
