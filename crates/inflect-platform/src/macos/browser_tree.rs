//! Browsers build the accessibility tree of a page only when something asks for it, and their
//! private windows must never be read.
//!
//! A Chromium browser takes about two seconds to build the tree after the first request. Nothing
//! waits for that: the first dictation in a browser goes without the page, the next one has it.
//! Onset takes its request back after some minutes without a dictation there and when it quits, and
//! leaves the switch alone when it was on before, for VoiceOver.

use crate::macos::{ax, page};
use inflect_core::page::is_browser;
use objc2_application_services::{AXError, AXUIElement};
use objc2_core_foundation::{CFBoolean, CFString};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

/// How long a page stays readable after the last dictation in that browser.
const KEEP_TREE: Duration = Duration::from_secs(5 * 60);
/// How long a browser that is busy may keep Onset from quitting.
const ANSWER_SECS: f32 = 0.5;
const SWITCH: &str = "AXEnhancedUserInterface";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browser {
    /// Chrome and the browsers built like it. The name is what they put into window titles.
    Chromium(&'static str),
    Safari,
    /// A browser whose private windows cannot be told from the others.
    Unknown,
}

const BROWSERS: &[(&str, Browser)] = &[
    ("com.apple.Safari", Browser::Safari),
    ("com.apple.SafariTechnologyPreview", Browser::Safari),
    ("com.google.Chrome", Browser::Chromium("Google Chrome")),
    ("com.google.Chrome.beta", Browser::Chromium("Google Chrome")),
    (
        "com.google.Chrome.canary",
        Browser::Chromium("Google Chrome"),
    ),
    ("com.google.Chrome.dev", Browser::Chromium("Google Chrome")),
    ("org.chromium.Chromium", Browser::Chromium("Chromium")),
    ("com.brave.Browser", Browser::Chromium("Brave")),
    ("com.microsoft.edgemac", Browser::Chromium("Edge")),
];

impl Browser {
    pub fn of(bundle: &str) -> Option<Self> {
        BROWSERS
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(bundle))
            .map(|(_, browser)| *browser)
    }

    /// The browser an app is. Any other that the style's list or the system knows for one (`page`)
    /// is not told apart from its private windows. An Electron app that offers to open web pages has
    /// none, and neither has a web app a browser made of one page.
    pub fn of_app(bundle: &str, is_electron: bool) -> Option<Self> {
        let is_web_app = [".app.", ".WebApp."]
            .iter()
            .any(|mark| bundle.contains(mark));
        let is_other = || {
            (is_browser(bundle) && !is_web_app) || (!is_electron && page::opens_web_links(bundle))
        };
        Self::of(bundle).or_else(|| is_other().then_some(Self::Unknown))
    }

    /// Whether the window with this title is certainly not a private one.
    ///
    /// Chromium ends the title of a private or guest window with the word for it in brackets,
    /// after its own name and in the language of the browser: "Mail - Google Chrome (Incognito)".
    /// Without its name in the title there is no telling.
    pub fn is_public(self, title: Option<&str>) -> bool {
        let Some(title) = title else {
            return false;
        };
        let lower = title.to_lowercase();
        let private_word = ["incognito", "inprivate", "private brows"]
            .iter()
            .any(|word| lower.contains(word));
        match self {
            Self::Chromium(name) => {
                !private_word
                    && title
                        .rfind(name)
                        .is_some_and(|at| !title[at..].contains(['(', '（', '[']))
            }
            // Safari says it only in words of its own language.
            Self::Safari => !private_word && !SAFARI_PRIVATE.iter().any(|w| lower.contains(w)),
            Self::Unknown => false,
        }
    }

    /// Asks a browser for the tree of its page, if it is one that waits to be asked.
    pub fn ask_for_tree(self, app: &AXUIElement, pid: libc::pid_t) {
        if !matches!(self, Self::Chromium(_)) {
            return;
        }
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kept) = kept.iter_mut().find(|k| k.pid == pid) {
            kept.used = Instant::now();
            return;
        }
        // On already, and not by Onset.
        if ax::copy_bool_attribute(app, SWITCH) == Some(true) || !switch(app, true) {
            return;
        }
        let first = kept.is_empty();
        kept.push(Kept {
            pid,
            used: Instant::now(),
        });
        if first {
            let _ = thread::Builder::new()
                .name("inflect-browser-tree".to_owned())
                .spawn(give_back_unused);
        }
    }
}

struct Kept {
    pid: libc::pid_t,
    used: Instant,
}

impl Kept {
    fn give_back(&self) {
        // SAFETY: A pid and the standard constructor. For an app that is gone the switch fails.
        let app = unsafe { AXUIElement::new_application(self.pid) };
        ax::set_messaging_timeout(&app, ANSWER_SECS);
        switch(&app, false);
    }
}

/// Takes the request back from every browser, because Onset quits. Left on, the next start would
/// find it on and take it for somebody else's.
pub fn give_all_back() {
    for browser in KEPT.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        browser.give_back();
    }
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// Takes the request back from every browser without a dictation for `KEEP_TREE`. Ends with the
/// last one.
fn give_back_unused() {
    loop {
        thread::sleep(Duration::from_secs(30));
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|browser| {
            let unused = browser.used.elapsed() >= KEEP_TREE;
            if unused {
                browser.give_back();
            }
            !unused
        });
        if kept.is_empty() {
            return;
        }
    }
}

fn switch(app: &AXUIElement, on: bool) -> bool {
    let key = CFString::from_static_str(SWITCH);
    // SAFETY: A valid element, a string and a boolean.
    let err = unsafe { app.set_attribute_value(&key, CFBoolean::new(on).as_ref()) };
    // Chrome does it and answers that it cannot.
    err == AXError::Success || ax::copy_bool_attribute(app, SWITCH) == Some(on)
}

/// Safari's words for a private window in the languages it has, in lower case.
const SAFARI_PRIVATE: &[&str] = &include!("safari_private.in");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_windows_are_never_public() {
        let chrome = Browser::of("com.google.Chrome").unwrap();
        for title in [
            "Mail - Google Chrome (Incognito)",
            "Correo - Google Chrome (Incógnito)",
            "メール - Google Chrome（シークレット）",
            "Mail - Google Chrome (Guest)",
            "Mail - Google Chrome - Work (Incognito)",
            "A page that is still loading",
        ] {
            assert!(!chrome.is_public(Some(title)), "{title}");
        }
        assert!(!chrome.is_public(None));
        for title in [
            "Mail - Google Chrome",
            "Mail (3) - Google Chrome",
            "Mail - Google Chrome - Work",
        ] {
            assert!(chrome.is_public(Some(title)), "{title}");
        }
        let safari = Browser::of("com.apple.Safari").unwrap();
        assert!(safari.is_public(Some("Mail")));
        assert!(!safari.is_public(Some("Mail, Private Browsing")));
        assert!(!safari.is_public(Some("Mail, Privates Surfen")));
        let firefox = Browser::of_app("org.mozilla.firefox", false).unwrap();
        assert!(!firefox.is_public(Some("Mail")));
        assert_eq!(Browser::of("com.apple.mail"), None);
    }

    #[test]
    fn every_other_browser_is_known_for_one_and_a_web_app_is_none() {
        for bundle in ["org.mozilla.firefox", "company.thebrowser.Browser"] {
            assert_eq!(Browser::of_app(bundle, false), Some(Browser::Unknown));
        }
        for bundle in [
            "com.google.Chrome.app.fmgjjmmmlfnkbppncabfkddbjimcfncm",
            "com.apple.TextEdit",
        ] {
            assert_eq!(Browser::of_app(bundle, false), None, "{bundle}");
        }
    }
}
