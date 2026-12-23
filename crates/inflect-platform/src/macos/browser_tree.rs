//! Browsers build the accessibility tree of a page only when something asks for it, and their
//! private windows must never be read.
//!
//! A Chromium browser takes about two seconds to build the tree after the first request. Nothing
//! waits for that: the first dictation in a browser goes without the page, the next one has it.
//! Onset takes its request back after some minutes without a dictation there, and leaves the switch
//! alone when it was on before, for VoiceOver.

use crate::macos::ax;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXError, AXUIElement};
use objc2_core_foundation::{CFBoolean, CFString};
use objc2_foundation::{NSURL, ns_string};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

/// How long a page stays readable after the last dictation in that browser.
const KEEP_TREE: Duration = Duration::from_secs(5 * 60);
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
    ("company.thebrowser.Browser", Browser::Unknown),
    ("company.thebrowser.dia", Browser::Unknown),
    ("com.vivaldi.Vivaldi", Browser::Unknown),
    ("com.operasoftware.Opera", Browser::Unknown),
    ("com.openai.atlas", Browser::Unknown),
    ("ai.perplexity.comet", Browser::Unknown),
    ("com.duckduckgo.macos.browser", Browser::Unknown),
    ("com.kagi.kagimacOS", Browser::Unknown),
    ("org.mozilla.firefox", Browser::Unknown),
    ("org.mozilla.nightly", Browser::Unknown),
    ("org.torproject.torbrowser", Browser::Unknown),
    ("app.zen-browser.zen", Browser::Unknown),
];

impl Browser {
    pub fn of(bundle: &str) -> Option<Self> {
        BROWSERS
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(bundle))
            .map(|(_, browser)| *browser)
    }

    /// The browser an app is. One that is not in the list is known by its offer to the Mac to open
    /// web pages. An Electron app that makes the same offer has no private windows.
    pub fn of_app(bundle: &str, path: Option<&str>, is_electron: bool) -> Option<Self> {
        Self::of(bundle)
            .or_else(|| (!is_electron && path.is_none_or(opens_web_pages)).then_some(Self::Unknown))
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

/// Whether the app at `path` is one the Mac would let the user pick for web pages.
fn opens_web_pages(path: &str) -> bool {
    autoreleasepool(|_| {
        let Some(page) = NSURL::URLWithString(ns_string!("https://example.com")) else {
            return true;
        };
        NSWorkspace::sharedWorkspace()
            .URLsForApplicationsToOpenURL(&page)
            .to_vec()
            .iter()
            .filter_map(|app| app.path())
            .any(|app| app.to_string().trim_end_matches('/') == path.trim_end_matches('/'))
    })
}

struct Kept {
    pid: libc::pid_t,
    used: Instant,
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
                // SAFETY: A pid and the standard constructor. For an app that is gone the switch
                // fails.
                let app = unsafe { AXUIElement::new_application(browser.pid) };
                switch(&app, false);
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
        let firefox = Browser::of("org.mozilla.firefox").unwrap();
        assert!(!firefox.is_public(Some("Mail")));
        assert_eq!(Browser::of("com.apple.mail"), None);
    }

    #[test]
    fn a_browser_nobody_listed_is_known_by_what_it_opens() {
        let safari = "/System/Volumes/Preboot/Cryptexes/App/System/Applications/Safari.app";
        let started = Instant::now();
        assert_eq!(
            Browser::of_app("a.new.browser", Some(safari), false),
            Some(Browser::Unknown)
        );
        println!("asked in {:?}", started.elapsed());
        assert_eq!(Browser::of_app("an.electron.app", Some(safari), true), None);
        let editor = "/System/Applications/TextEdit.app";
        assert_eq!(
            Browser::of_app("com.apple.TextEdit", Some(editor), false),
            None
        );
    }
}
