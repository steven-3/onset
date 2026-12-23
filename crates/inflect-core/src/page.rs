//! Which web page a dictation goes to: which apps are browsers, what site an address belongs to,
//! and what a window title says about the page when the browser does not tell the address.

use crate::style::app_matches;

/// The web page that has the cursor, as far as the system tells. It holds hosts and never a whole
/// address, is kept for one dictation only, and shows no host in a log or a test's output.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct WebPage {
    /// The system lists the app for opening web links. Off for a page inside another app.
    pub in_browser: bool,
    /// The page's host, after those of the frames inside it that hold the cursor, innermost
    /// first. `None` when the address was not told, and empty when it is not one of the web's (a
    /// new tab, a file).
    pub hosts: Option<Vec<String>>,
}

impl std::fmt::Debug for WebPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebPage")
            .field("in_browser", &self.in_browser)
            .field("hosts", &self.hosts.as_ref().map(Vec::len))
            .finish()
    }
}

impl WebPage {
    /// The page behind `addresses`, innermost first, of which only the hosts are kept.
    pub fn from_addresses<S: AsRef<str>>(
        in_browser: bool,
        addresses: impl IntoIterator<Item = S>,
    ) -> Self {
        let mut hosts: Option<Vec<String>> = None;
        for address in addresses {
            let hosts = hosts.get_or_insert_default();
            if let Some(host) = web_host(address.as_ref())
                && hosts.last() != Some(&host)
            {
                hosts.push(host);
            }
        }
        Self { in_browser, hosts }
    }

    /// The hosts, when they say what the page is. A host that serves several apps leaves that to
    /// the title.
    pub(crate) fn deciding_hosts(&self) -> Option<&[String]> {
        self.hosts.as_deref().filter(|hosts| {
            !hosts
                .iter()
                .any(|h| HOSTS_OF_MANY_APPS.contains(&h.as_str()))
        })
    }

    /// Whether `self`, read later, may be `earlier` told in part: with no address, or without the
    /// frames in it.
    pub fn may_be(&self, earlier: &Self) -> bool {
        match (&self.hosts, &earlier.hosts) {
            (None, _) => true,
            (Some(now), Some(then)) => !now.is_empty() && then.ends_with(now),
            (Some(_), None) => false,
        }
    }
}

/// iCloud Mail, Notes and Pages share one host.
const HOSTS_OF_MANY_APPS: &[&str] = &["icloud.com"];

/// The host of a web address, in lower case and without "www.": of
/// "https://www.Example.com:443/a?b" that is "example.com". `None` for an address that is not on
/// the web, such as a file or a new tab.
pub fn web_host(address: &str) -> Option<String> {
    let (scheme, rest) = address.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?.trim_end_matches('.');
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty() && !host.starts_with('[')).then(|| host.to_owned())
}

/// Whether `pattern` names `host`: whole, `*.slack.com` for slack.com and every host under it, or
/// `mail.*` for every host whose first part is "mail".
pub(crate) fn host_matches(pattern: &str, host: &str) -> bool {
    if let Some(base) = pattern.strip_prefix("*.") {
        return host == base
            || host
                .strip_suffix(base)
                .is_some_and(|under| under.ends_with('.'));
    }
    if let Some(first) = pattern.strip_suffix(".*") {
        // "mail.example.com". "mail.com" is a site of its own.
        return host
            .strip_prefix(first)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|rest| rest.contains('.'));
    }
    host == pattern
}

/// Whether the app `id` is a browser this list knows, or a web app one of them made from a page.
/// The system knows more of them (`WebPage::in_browser`).
pub fn is_browser(id: &str) -> bool {
    BROWSERS.iter().any(|pattern| app_matches(pattern, id)) || is_chromium_web_app(id)
}

/// Every Chromium browser names a web app `<its own id>.app.<32 letters from a to p>`.
fn is_chromium_web_app(id: &str) -> bool {
    id.rsplit_once('.').is_some_and(|(before, app)| {
        before.ends_with(".app") && app.len() == 32 && app.bytes().all(|b| matches!(b, b'a'..=b'p'))
    })
}

/// A browser window's title, read for the page it shows. Browsers end it with their own name, and
/// Edge on Windows puts a profile and a count of other tabs before that ("Inbox - me@x.com -
/// Gmail and 2 more pages - Personal - Microsoft Edge"). Chromium on the Mac puts the profile
/// after it and what the tab is doing before it ("Inbox - me@x.com - Gmail - Pinned - Google
/// Chrome - Work"). Those are cut first. A web app names itself at the end of its page title,
/// after the page and the account; Discord names itself first. A site named anywhere else in a
/// title is part of another page's name ("Gmail notes - Google Docs"), so it does not count.
pub(crate) struct PageTitle {
    whole: String,
    parts: Vec<String>,
    /// Edge on Windows may end the page title with a profile: the site may be the part before.
    profile: bool,
    /// The app's own name, when it ended the title. A web app has the name of its site.
    own_name: Option<String>,
}

impl PageTitle {
    /// `app_name` is the browser's own name, for one that no list here knows.
    pub(crate) fn read(title: &str, app_name: &str) -> Self {
        let mut text = plain(title);
        let app_name = plain(app_name);
        // The browser's name, only where it ends the title: "Gmail - Brave New World" is a page.
        let ending = BROWSER_TITLE_ENDINGS
            .iter()
            .find(|ending| text.ends_with(*ending));
        let mut own_name = None;
        let mut profile = ending.is_some_and(|ending| *ending == EDGE_TITLE_ENDING);
        if let Some(ending) = ending {
            text.truncate(text.len() - ending.len());
        } else if let Some(cut) = own_name_at(&text, app_name.trim()) {
            own_name = text
                .ends_with(app_name.trim())
                .then(|| app_name.trim().to_owned());
            text.truncate(cut);
        }
        // " and 2 more pages" comes before Edge's profile, so the profile goes with it.
        if let Some(cut) = more_pages_at(&text) {
            text.truncate(cut);
            profile = false;
        }
        while let Some((page, last)) = text.rsplit_once(" - ")
            && is_tab_state(last)
        {
            text.truncate(page.len());
        }
        let text = strip_unread_count(text.trim());
        let mut joined = text.to_owned();
        for separator in OTHER_TITLE_SEPARATORS {
            joined = joined.replace(separator, " - ");
        }
        let parts = joined
            .split(" - ")
            .map(|part| part.trim().to_owned())
            .filter(|part| !part.is_empty())
            .collect();
        Self {
            whole: text.trim().to_owned(),
            parts,
            profile,
            own_name,
        }
    }

    /// The page is `site`: its whole title, its last part (or the part before an Edge profile),
    /// or for a site that names itself first, the part before its first " | ".
    pub(crate) fn names(&self, site: &str) -> bool {
        let site = site.to_lowercase();
        let n = self.parts.len();
        self.whole == site
            || self.own_name.as_ref() == Some(&site)
            || self.parts.last().is_some_and(|last| *last == site)
            || (self.profile && n >= 2 && self.parts[n - 2] == site)
            || (NAME_FIRST.contains(&site.as_str())
                && self.whole.starts_with(&format!("{site} | ")))
    }
}

/// Lower case, without the characters of no width that Edge and web pages put in titles.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{feff}'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Where the browser's own name starts, separator included, when it ends `title`, or when only
/// one more part comes after it: the name of a profile, or "(Incognito)".
fn own_name_at(title: &str, name: &str) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    [" - ", " — ", " – "].into_iter().find_map(|separator| {
        let ending = format!("{separator}{name}");
        let at = title.rfind(&ending)?;
        let after = &title[at + ending.len()..];
        let one_more = after
            .strip_prefix(" - ")
            .is_some_and(|profile| !profile.contains(" - "));
        (after.is_empty() || one_more || (after.starts_with(" (") && after.ends_with(')')))
            .then_some(at)
    })
}

/// What Chromium adds to a tab's name for screen readers, as the Mac gives it in the title.
fn is_tab_state(part: &str) -> bool {
    part.starts_with("part of group ")
        || matches!(
            part,
            "pinned"
                | "part of unnamed group"
                | "left view"
                | "right view"
                | "top view"
                | "bottom view"
                | "audio playing"
                | "audio muted"
                | "microphone recording"
                | "camera recording"
                | "camera and microphone recording"
                | "tab content shared"
                | "desktop content shared"
                | "video playing in picture-in-picture mode"
        )
}

/// Sites that put their own name first in their page titles: "Discord | #general | Friends".
const NAME_FIRST: &[&str] = &["discord"];

/// Page titles separate their parts with " - " or one of these.
const OTHER_TITLE_SEPARATORS: &[&str] = &[" – ", " — ", " | ", " · "];

/// Where " and 3 more pages" (Edge) or " and 2 more tabs" starts.
fn more_pages_at(text: &str) -> Option<usize> {
    text.match_indices(" and ").find_map(|(at, _)| {
        let rest = &text[at + 5..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let after = &rest[digits..];
        (digits > 0 && (after.starts_with(" more page") || after.starts_with(" more tab")))
            .then_some(at)
    })
}

/// "(3) WhatsApp" and "(12+) Messenger" show unread messages in front of the page title.
fn strip_unread_count(text: &str) -> &str {
    let Some(rest) = text.strip_prefix('(') else {
        return text.trim_start_matches(['●', '•', '*']).trim_start();
    };
    let Some(close) = rest.find(')') else {
        return text;
    };
    let inside = &rest[..close];
    if !inside.is_empty()
        && inside
            .trim_end_matches('+')
            .bytes()
            .all(|b| b.is_ascii_digit())
    {
        rest[close + 1..].trim_start()
    } else {
        text
    }
}

const EDGE_TITLE_ENDING: &str = " - microsoft edge";

/// What browsers append to the page title in the window title. Lowercase.
const BROWSER_TITLE_ENDINGS: &[&str] = &[
    " - google chrome",
    " - chromium",
    " - mozilla firefox",
    " — mozilla firefox",
    " - firefox developer edition",
    " — firefox developer edition",
    EDGE_TITLE_ENDING,
    " - brave",
    " - opera",
    " - vivaldi",
    " - zen browser",
    " — zen browser",
];

/// Browsers on the Mac (bundle id) and on Windows (exe name or package): a quick answer for the
/// known ones, and the only one where the system lists none. Only a published id goes in here.
pub(crate) const BROWSERS: &[&str] = &[
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.google.Chrome.canary",
    // Web apps installed from Chrome or Edge run as their own apps and keep the page title.
    "com.google.Chrome.app.*",
    "com.microsoft.edgemac.app.*",
    "org.chromium.Chromium",
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    "com.microsoft.edgemac",
    "com.microsoft.edgemac.Beta",
    "com.microsoft.edgemac.Dev",
    "com.microsoft.edgemac.Canary",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "at.studio.AsideBrowser",
    "ai.perplexity.comet",
    "com.openai.atlas",
    "net.imput.helium",
    "com.browseros.BrowserOS",
    "com.duckduckgo.macos.browser",
    // Safari names the web apps it adds to the Dock this way.
    "com.apple.Safari.WebApp.*",
    "org.mozilla.firefox",
    "org.mozilla.firefoxdeveloperedition",
    "org.mozilla.nightly",
    "io.gitlab.librewolf-community.librewolf",
    "net.waterfox.waterfox",
    "com.brave.Browser",
    "com.brave.Browser.beta",
    "com.brave.Browser.nightly",
    "com.operasoftware.Opera",
    "com.operasoftware.OperaGX",
    "com.operasoftware.OperaAir",
    "com.vivaldi.Vivaldi",
    "com.vivaldi.Vivaldi.snapshot",
    "app.zen-browser.zen",
    "com.kagi.kagimacOS",
    "chrome.exe",
    "chromium.exe",
    "msedge.exe",
    "firefox.exe",
    "Mozilla.Firefox_*",
    "Mozilla.MozillaFirefox_*",
    "Mozilla.MozillaFirefoxBeta_*",
    "Mozilla.MozillaFirefoxDevedition_*",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "zen.exe",
    "arc.exe",
    "TheBrowserCompany.Arc_*",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_host_of_a_web_address_is_kept() {
        for (address, host) in [
            (
                "https://mail.google.com/mail/u/0/#inbox",
                Some("mail.google.com"),
            ),
            (
                "https://www.Example.com:8443/a?b=https://x.test",
                Some("example.com"),
            ),
            (
                "HTTP://sam:secret@Notes.example.org./x",
                Some("notes.example.org"),
            ),
            ("https://mail.google.com@evil.test/", Some("evil.test")),
            ("https://evil.test\\@mail.google.com/", Some("evil.test")),
            ("https://evil.test?u=@mail.google.com", Some("evil.test")),
            ("file:///Users/sam/mail.google.com", None),
            ("chrome://newtab/", None),
            ("about:blank", None),
            ("https://", None),
            ("mail.google.com", None),
            ("", None),
        ] {
            assert_eq!(web_host(address).as_deref(), host, "{address}");
        }
    }

    #[test]
    fn a_host_pattern_names_whole_parts_only() {
        for (pattern, host, matches) in [
            ("claude.ai", "claude.ai", true),
            ("claude.ai", "docs.claude.ai", false),
            ("claude.ai", "notclaude.ai", false),
            ("*.slack.com", "app.slack.com", true),
            ("*.slack.com", "acme.enterprise.slack.com", true),
            ("*.slack.com", "slack.com", true),
            ("*.slack.com", "notslack.com", false),
            ("*.slack.com", "slack.com.example.org", false),
            ("mail.*", "mail.example.com", true),
            ("mail.*", "mail.com", false),
            ("mail.*", "mailbox.example.com", false),
            ("mail.*", "about-mail.example.com", false),
        ] {
            assert_eq!(host_matches(pattern, host), matches, "{pattern} {host}");
        }
    }

    #[test]
    fn a_page_keeps_the_hosts_of_its_frames_and_shows_none() {
        let page = WebPage::from_addresses(
            true,
            [
                "about:srcdoc",
                "https://chat.google.com/x",
                "https://mail.google.com/y",
            ],
        );
        let hosts = page.hosts.clone().unwrap();
        assert_eq!(hosts, ["chat.google.com", "mail.google.com"]);
        assert!(!format!("{page:?}").contains("google"));
        assert_eq!(WebPage::from_addresses(true, [""; 0]).hosts, None);
        let new_tab = WebPage::from_addresses(true, ["chrome://newtab/"]);
        assert_eq!(new_tab.hosts, Some(Vec::new()));
    }

    #[test]
    fn a_page_told_in_part_may_be_the_one_told_before() {
        let page = |addresses: &[&str]| WebPage::from_addresses(true, addresses);
        let gmail = page(&["https://chat.google.com/", "https://mail.google.com/"]);
        assert!(page(&[]).may_be(&gmail));
        assert!(page(&["https://mail.google.com/"]).may_be(&gmail));
        assert!(!page(&["https://chat.google.com/"]).may_be(&gmail));
        assert!(!page(&["https://docs.google.com/"]).may_be(&gmail));
        assert!(!page(&["chrome://newtab/"]).may_be(&gmail));
        assert!(!page(&["https://mail.google.com/"]).may_be(&page(&[])));
    }

    #[test]
    fn web_apps_of_any_chromium_browser_are_browsers() {
        let app = "abcdefghijklmnopabcdefghijklmnop";
        assert!(is_browser(&format!("at.studio.AsideBrowser.app.{app}")));
        assert!(is_browser(&format!("org.unknown.Surf.app.{app}")));
        assert!(!is_browser(&format!("org.unknown.Surf.{app}")));
        assert!(!is_browser("org.unknown.app.editor"));
        assert!(is_browser("com.apple.Safari.WebApp.0A1B"));
        assert!(!is_browser("com.apple.SafariFake"));
    }
}
