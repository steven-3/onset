//! Which app is a browser, and which of its windows are private. Those are never read.
//!
//! Safari makes the text of a page readable by itself. A Chromium browser does it only when some
//! app turns on `AXEnhancedUserInterface` in it, as VoiceOver does. Onset does not: that changes
//! how the whole browser works, so there it finds the text only when it is readable already.

use crate::macos::page;
use inflect_core::page::is_browser;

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
