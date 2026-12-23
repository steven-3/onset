//! App styles: the app a dictation goes to picks how it is written. A table of rules names apps
//! (a Mac bundle id, a Windows AppUserModelID or exe name) and pages open in a browser, and gives
//! each a style. A dictation into an app no rule names keeps the mode the user selected.

use crate::history::AppContext;
use crate::ids::ModeId;
use crate::ids::ProviderId;
use crate::mode::{Mode, ModeKind, PolishBackend};
use serde::{Deserialize, Serialize};

/// A way of writing that suits a kind of app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// Mail: the Professional mode.
    Professional,
    /// Text messages and chat: the speaker's own words, fillers out, relaxed punctuation.
    Casual,
    /// Coding assistants and terminals: the request stated directly, fluff out.
    Prompt,
}

impl Style {
    pub const ALL: [Self; 3] = [Self::Professional, Self::Casual, Self::Prompt];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Professional => "Professional",
            Self::Casual => "Casual",
            Self::Prompt => "Prompt",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Professional => "professional",
            Self::Casual => "casual",
            Self::Prompt => "prompt",
        }
    }

    /// The mode a dictation in this style is written in. Always the built-in definition, which
    /// runs on rules or on the local model, so a rule never sends words off this computer.
    pub fn mode(self) -> Mode {
        match self {
            Self::Professional => Mode::professional(),
            Self::Casual => Mode::casual(),
            Self::Prompt => Mode::prompt(),
        }
    }

    pub fn mode_id(self) -> ModeId {
        ModeId::new(self.as_str())
    }

    pub fn from_mode_id(id: &ModeId) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|style| style.as_str() == id.as_str())
    }
}

/// The style a rule chose for one dictation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedStyle {
    pub style: Style,
    /// The id of the rule that chose it.
    pub rule: String,
    /// The words went to another app or page than the one the rule named, so the selected mode's
    /// text went out instead of this style's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub app_changed: bool,
}

/// What the app is told once a dictation's style is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleChoice {
    /// The app the words go to, when it could be read.
    pub app_name: Option<String>,
    /// The style a rule chose, or `None` when the selected mode applies.
    pub style: Option<AppliedStyle>,
    /// The mode the dictation is written in: the style's, or the selected one.
    pub mode: ModeId,
}

/// A rule as Settings shows it: a built-in rule with the user's changes, or one the user added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRule {
    pub id: String,
    pub name: String,
    pub style: Style,
    pub enabled: bool,
    /// Mac bundle ids, Windows AppUserModelIDs and exe names, compared whole and without case. A
    /// trailing `*` stands for the rest of an id past a dot or an underscore, as in
    /// `com.google.Chrome.app.*` or `Microsoft.WindowsTerminal_*` for a packaged Windows app; an
    /// id that only starts with the same letters is another app.
    pub apps: Vec<String>,
    /// Pages open in a browser, by the name the site puts in its page title: at the end
    /// ("Inbox - me@x.com - Gmail"), or for a few sites at the start ("Discord | #general").
    pub sites: Vec<String>,
    pub built_in: bool,
}

/// The rules part of Settings. Only what the user changed is saved: the built-in table lives in
/// code, so a later version can add apps to a rule the user never touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppStyles {
    /// When off, every dictation keeps the selected mode.
    pub enabled: bool,
    /// Built-in rules whose style or switch the user changed.
    pub changed: Vec<RuleChange>,
    /// Rules the user added. They are checked before the built-in ones.
    pub added: Vec<AddedRule>,
}

impl Default for AppStyles {
    fn default() -> Self {
        Self {
            enabled: true,
            changed: Vec::new(),
            added: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleChange {
    pub id: String,
    pub style: Style,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedRule {
    pub id: String,
    pub name: String,
    pub style: Style,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub apps: Vec<String>,
}

fn enabled_by_default() -> bool {
    true
}

impl AppStyles {
    /// The rules as Settings lists them: the built-in ones in table order, then the added ones.
    pub fn rules(&self) -> Vec<StyleRule> {
        let built_in = BUILT_IN_RULES.iter().map(|rule| {
            let change = self.changed.iter().find(|c| c.id == rule.id);
            StyleRule {
                id: rule.id.to_owned(),
                name: rule.name.to_owned(),
                style: change.map_or(rule.style, |c| c.style),
                enabled: change.is_none_or(|c| c.enabled),
                apps: rule.apps.iter().map(|&app| app.to_owned()).collect(),
                sites: rule.sites.iter().map(|&site| site.to_owned()).collect(),
                built_in: true,
            }
        });
        let added = self.added.iter().map(|rule| StyleRule {
            id: rule.id.clone(),
            name: rule.name.clone(),
            style: rule.style,
            enabled: rule.enabled,
            apps: rule.apps.clone(),
            sites: Vec::new(),
            built_in: false,
        });
        built_in.chain(added).collect()
    }

    /// Settings as `rules` describe them. A built-in rule keeps only a style or switch that
    /// differs from the table, and its apps come from the table. Any other rule is the user's,
    /// one per id, with its apps and without sites. A built-in rule left out stays as it was.
    pub fn with_rules(enabled: bool, rules: &[StyleRule]) -> Self {
        let mut styles = Self {
            enabled,
            ..Self::default()
        };
        for rule in rules {
            if let Some(table) = BUILT_IN_RULES.iter().find(|b| b.id == rule.id) {
                if (rule.style != table.style || !rule.enabled)
                    && !styles.changed.iter().any(|c| c.id == rule.id)
                {
                    styles.changed.push(RuleChange {
                        id: rule.id.clone(),
                        style: rule.style,
                        enabled: rule.enabled,
                    });
                }
                continue;
            }
            let apps: Vec<String> = rule
                .apps
                .iter()
                .map(|app| app.trim().to_owned())
                .filter(|app| !app.is_empty())
                .collect();
            if rule.id.trim().is_empty()
                || apps.is_empty()
                || styles.added.iter().any(|a| a.id == rule.id)
            {
                continue;
            }
            styles.added.push(AddedRule {
                id: rule.id.clone(),
                name: rule.name.clone(),
                style: rule.style,
                enabled: rule.enabled,
                apps,
            });
        }
        styles
    }

    /// Whether a dictation in the selected mode, or in the style of a rule that is on, asks the
    /// language model on this computer for a rewrite. Without one, both are written by rules.
    pub fn want_local_model(&self, selected: &Mode) -> bool {
        let wants = |mode: &Mode| mode.polish == PolishBackend::Llm(ProviderId::local());
        // As in `style_for`: Raw keeps every word, whatever the app.
        wants(selected)
            || (self.enabled
                && !matches!(selected.kind, ModeKind::Raw)
                && self
                    .rules()
                    .iter()
                    .any(|rule| rule.enabled && wants(&rule.style.mode())))
    }

    /// Whether `app` was read well enough to choose by. An app without an id says nothing, and
    /// a browser without its page's title does not say which page the words go to.
    pub fn can_choose_for(&self, app: &AppContext) -> bool {
        let id = app.bundle_id.as_deref().map_or("", str::trim);
        let titled = app
            .window_title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty());
        !id.is_empty() && (titled || !is_browser(id))
    }

    /// The style for a dictation into `app`, or `None` when the selected mode applies: no rule
    /// names the app, or the selected mode is Raw, which keeps every word as it was heard.
    /// A page rule beats an app rule, so Gmail in Chrome is mail even if a rule names Chrome.
    /// Among rules of one kind the user's own come first, then the table's, in order.
    pub fn style_for(&self, selected: &ModeKind, app: Option<&AppContext>) -> Option<AppliedStyle> {
        if matches!(selected, ModeKind::Raw) {
            return None;
        }
        let app = app?;
        let id = app.bundle_id.as_deref()?.trim();
        if id.is_empty() {
            return None;
        }
        let page = is_browser(id)
            .then(|| app.window_title.as_deref().map(PageTitle::read))
            .flatten();
        let rules = self.rules();
        let in_order = || {
            let added = rules.iter().filter(|rule| !rule.built_in);
            added
                .chain(rules.iter().filter(|rule| rule.built_in))
                .filter(|rule| rule.enabled)
        };
        if let Some(page) = &page
            && let Some(rule) = in_order().find(|rule| rule.sites.iter().any(|s| page.names(s)))
        {
            return Some(rule.applied());
        }
        // The table knows a browser by its page alone, so a maker's prefix does not reach it. A
        // rule of the user's own may name one.
        in_order()
            .filter(|rule| !rule.built_in || !is_browser(id))
            .find(|rule| rule.apps.iter().any(|pattern| app_matches(pattern, id)))
            .map(StyleRule::applied)
    }
}

impl StyleRule {
    fn applied(&self) -> AppliedStyle {
        AppliedStyle {
            style: self.style,
            rule: self.id.clone(),
            app_changed: false,
        }
    }
}

/// Whether `pattern` names the app `id`. Ids are ASCII. A trailing `*` stands for the rest of
/// an id past a dot or an underscore: `Claude_*` names `Claude_pzs8sxrjxfjjc!Claude`, and a
/// prefix written without its separator (`com.example.app*`) still needs one there.
fn app_matches(pattern: &str, id: &str) -> bool {
    let Some(prefix) = pattern.strip_suffix('*') else {
        return id.eq_ignore_ascii_case(pattern);
    };
    let base = prefix.trim_end_matches(['.', '_']);
    id.eq_ignore_ascii_case(base)
        || (id.len() > base.len()
            && id.is_char_boundary(base.len())
            && id[..base.len()].eq_ignore_ascii_case(base)
            && matches!(id.as_bytes()[base.len()], b'.' | b'_'))
}

fn is_browser(id: &str) -> bool {
    BROWSERS.iter().any(|pattern| app_matches(pattern, id))
}

/// A browser window's title, read for the page it shows. Browsers end it with their own name, and
/// Edge on Windows puts a profile and a count of other tabs before that ("Inbox - me@x.com -
/// Gmail and 2 more pages - Personal - Microsoft Edge"); those are cut first. A web app names
/// itself at the end of its page title, after the page and the account; Discord names itself
/// first. A site named anywhere else in a title is part of another page's name ("Gmail notes -
/// Google Docs"), so it does not count.
struct PageTitle {
    whole: String,
    parts: Vec<String>,
    /// Edge on Windows may end the page title with a profile: the site may be the part before.
    profile: bool,
}

impl PageTitle {
    fn read(title: &str) -> Self {
        let mut text: String = title
            .chars()
            .filter(|c| !matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{feff}'))
            .flat_map(char::to_lowercase)
            .collect();
        // The browser's name, only where it ends the title: "Gmail - Brave New World" is a page.
        let ending = BROWSER_TITLE_ENDINGS
            .iter()
            .find(|ending| text.ends_with(*ending));
        let mut profile = ending.is_some_and(|ending| *ending == EDGE_TITLE_ENDING);
        if let Some(ending) = ending {
            text.truncate(text.len() - ending.len());
        }
        // " and 2 more pages" comes before Edge's profile, so the profile goes with it.
        if let Some(cut) = more_pages_at(&text) {
            text.truncate(cut);
            profile = false;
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
        }
    }

    /// The page is `site`: its whole title, its last part (or the part before an Edge profile),
    /// or for a site that names itself first, the part before its first " | ".
    fn names(&self, site: &str) -> bool {
        let site = site.to_lowercase();
        let n = self.parts.len();
        self.whole == site
            || self.parts.last().is_some_and(|last| *last == site)
            || (self.profile && n >= 2 && self.parts[n - 2] == site)
            || (NAME_FIRST.contains(&site.as_str())
                && self.whole.starts_with(&format!("{site} | ")))
    }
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

/// Browsers on the Mac (bundle id) and on Windows (exe name or package).
const BROWSERS: &[&str] = &[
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
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "org.mozilla.firefox",
    "org.mozilla.firefoxdeveloperedition",
    "com.brave.Browser",
    "com.operasoftware.Opera",
    "com.vivaldi.Vivaldi",
    "app.zen-browser.zen",
    "com.kagi.kagimacOS",
    "com.openai.atlas",
    "ai.perplexity.comet",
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

struct BuiltInRule {
    id: &'static str,
    name: &'static str,
    style: Style,
    apps: &'static [&'static str],
    sites: &'static [&'static str],
}

/// The rules every install starts with. Each app is listed by its Mac bundle id and its Windows
/// exe name or package; the Windows adapter reports a packaged app by its AppUserModelID, so an
/// app sold both ways needs both. Only a published id goes in here, never a guess. A maker of
/// nothing but coding tools and assistants is listed by its prefix (`com.anthropic.*`), so its next
/// app is known too; that says nothing about a browser it makes (see `style_for`).
const BUILT_IN_RULES: &[BuiltInRule] = &[
    BuiltInRule {
        id: "mail",
        name: "Mail",
        style: Style::Professional,
        apps: &[
            "com.apple.mail",
            "com.microsoft.Outlook",
            "com.readdle.smartemail-Mac",
            "com.readdle.SparkDesktop",
            "org.mozilla.thunderbird",
            "com.superhuman.electron",
            "com.mimestream.Mimestream",
            "it.bloop.airmail2",
            "com.freron.MailMate",
            "io.canarymail.mac",
            "com.postbox-inc.postbox",
            "outlook.exe",
            "olk.exe",
            "Microsoft.OutlookForWindows_*",
            "thunderbird.exe",
            "MozillaThunderbird.MozillaThunderbirdRelease_*",
            "MozillaThunderbird.MZLA_*",
            "MozillaThunderbird.ThunderbirdBeta_*",
            "MozillaThunderbird.MozillaThunderbird_*",
            "MozillaThunderbird.MozillaThunderbirdBeta_*",
            "superhuman.exe",
            "mailbird.exe",
            "mailclient.exe",
            "eMClient.20054CA46072C_*",
            "spark desktop.exe",
            "canary mail.exe",
            "CartasecPte.Ltd.CanaryMailApp_*",
            "postbox.exe",
            // The Mail app shares its package with Calendar, so it is named by its whole id.
            "microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.mail",
        ],
        sites: &[
            "Gmail",
            "Outlook",
            "Yahoo Mail",
            "Proton Mail",
            "iCloud Mail",
            "Fastmail",
        ],
    },
    BuiltInRule {
        id: "messages",
        name: "Messages",
        style: Style::Casual,
        apps: &[
            "com.apple.MobileSMS",
            "net.whatsapp.WhatsApp",
            "desktop.WhatsApp",
            "ru.keepcoder.Telegram",
            "com.tdesktop.Telegram",
            "org.whispersystems.signal-desktop",
            "com.facebook.archon",
            "jp.naver.line.mac",
            "com.viber.osx",
            "com.tencent.xinWeChat",
            "5319275A.WhatsAppDesktop_*",
            "whatsapp.exe",
            "5319275A.51895FA4EA97F_*", // WhatsApp Beta
            "telegram.exe",
            "TelegramMessengerLLP.TelegramDesktop_*",
            "signal.exe",
            "messenger.exe",
            "FACEBOOK.317180B0BB486_*",
            "line.exe",
            "NAVER.LINEwin8_*",
            "viber.exe",
            "2414FC7A.Viber_*",
            "wechat.exe",
            "weixin.exe",
            "TencentWeChatLimited.forWindows10_*",
        ],
        sites: &["WhatsApp", "Messenger", "Telegram", "Telegram Web"],
    },
    BuiltInRule {
        id: "chat",
        name: "Team chat",
        style: Style::Casual,
        apps: &[
            "com.tinyspeck.slackmacgap",
            "com.hnc.Discord",
            "com.microsoft.teams2",
            "com.microsoft.teams",
            "im.riot.app",
            "com.skype.skype",
            "slack.exe",
            "91750D7E.Slack_*",
            "com.tinyspeck.slackdesktop_*",
            "discord.exe",
            "MSTeams_*",
            "MicrosoftTeams_*",
            "ms-teams.exe",
            "teams.exe",
            "element.exe",
            "skype.exe",
            "Microsoft.SkypeApp_*",
        ],
        sites: &["Slack", "Discord", "Google Chat", "Microsoft Teams"],
    },
    BuiltInRule {
        id: "terminals",
        name: "Terminals",
        style: Style::Prompt,
        apps: &[
            "com.apple.Terminal",
            "com.googlecode.iterm2",
            "com.mitchellh.ghostty",
            "dev.warp.*",
            "org.alacritty",
            "net.kovidgoyal.kitty",
            "com.github.wez.wezterm",
            "co.zeit.hyper",
            "org.tabby",
            "Microsoft.WindowsTerminal_*",
            "Microsoft.WindowsTerminalPreview_*",
            "Microsoft.WindowsTerminalCanary_*",
            "windowsterminal.exe",
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "Microsoft.PowerShell_*",
            "Microsoft.PowerShellPreview_*",
            "conhost.exe",
            "openconsole.exe",
            "wezterm-gui.exe",
            "alacritty.exe",
            "warp.exe",
            "mintty.exe",
            "tabby.exe",
            "hyper.exe",
        ],
        sites: &[],
    },
    BuiltInRule {
        id: "code",
        name: "Code editors",
        style: Style::Prompt,
        apps: &[
            "com.microsoft.VSCode",
            "com.microsoft.VSCodeInsiders",
            "com.vscodium",
            "com.todesktop.230313mzl4w4u92",
            "com.exafunction.*",
            "dev.zed.*",
            "com.google.antigravity-ide",
            "dev.kiro.desktop",
            "com.trae.app",
            "com.qoder.app.*",
            "com.voideditor.Void",
            "com.apple.dt.Xcode",
            "com.jetbrains.intellij",
            "com.jetbrains.intellij.ce",
            "com.jetbrains.pycharm",
            "com.jetbrains.pycharm.ce",
            "com.jetbrains.WebStorm",
            "com.jetbrains.goland",
            "com.jetbrains.rider",
            "com.jetbrains.CLion",
            "com.jetbrains.rustrover",
            "com.jetbrains.PhpStorm",
            "com.jetbrains.rubymine",
            "com.jetbrains.datagrip",
            "com.jetbrains.fleet",
            "com.google.android.studio",
            "com.sublimetext.4",
            "com.panic.Nova",
            "code.exe",
            "code - insiders.exe",
            "vscodium.exe",
            "cursor.exe",
            "windsurf.exe",
            "zed.exe",
            "idea64.exe",
            "pycharm64.exe",
            "webstorm64.exe",
            "goland64.exe",
            "rider64.exe",
            "clion64.exe",
            "rustrover64.exe",
            "phpstorm64.exe",
            "rubymine64.exe",
            "datagrip64.exe",
            "fleet.exe",
            "studio64.exe",
            "devenv.exe",
            "sublime_text.exe",
        ],
        sites: &[],
    },
    BuiltInRule {
        id: "assistants",
        name: "AI assistants",
        style: Style::Prompt,
        apps: &[
            "com.anthropic.*",
            "com.openai.*",
            "com.anysphere.*",
            "com.t3tools.*",
            "ai.perplexity.*",
            "com.google.antigravity",
            "com.google.GeminiMacOS",
            "com.conductor.app",
            "com.emdash.*",
            "ai.factory.desktop",
            "ai.opencode.desktop",
            "ai.elementlabs.lmstudio",
            "claude.exe",
            "Claude_*",
            "AnthropicPBC.Claude_*",
            "chatgpt.exe",
            "OpenAI.ChatGPT-Desktop_*",
            "OpenAI.Codex_*",
            "t3 code.exe",
            "t3code.exe",
            "perplexity.exe",
            "PerplexityAI.PerplexityApp_*",
        ],
        sites: &["Claude", "ChatGPT", "Gemini", "Perplexity"],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, title: Option<&str>) -> AppContext {
        AppContext {
            bundle_id: Some(id.to_owned()),
            app_name: id.to_owned(),
            window_title: title.map(str::to_owned),
            is_secure_field: false,
        }
    }

    fn rule_for(styles: &AppStyles, id: &str, title: Option<&str>) -> Option<String> {
        styles
            .style_for(&ModeKind::Clean, Some(&app(id, title)))
            .map(|applied| applied.rule)
    }

    #[test]
    fn the_language_model_is_wanted_by_the_selected_mode_or_by_a_rule_that_is_on() {
        let on = AppStyles::default();
        let off = AppStyles {
            enabled: false,
            ..AppStyles::default()
        };
        let mut casual_only = on.rules();
        for rule in &mut casual_only {
            if rule.id == "mail" {
                rule.enabled = false;
            } else {
                rule.style = Style::Casual;
            }
        }
        let casual_only = AppStyles::with_rules(true, &casual_only);
        for (what, styles, mode, wanted) in [
            ("Prompt selected", &off, Mode::prompt(), true),
            ("rules on beside Clean", &on, Mode::clean(), true),
            ("rules off beside Clean", &off, Mode::clean(), false),
            (
                "Casual rules beside Clean",
                &casual_only,
                Mode::clean(),
                false,
            ),
            ("rules on beside Raw", &on, Mode::raw(), false),
            (
                "a connected service",
                &off,
                Mode {
                    polish: PolishBackend::Llm(ProviderId::new("service")),
                    ..Mode::prompt()
                },
                false,
            ),
        ] {
            assert_eq!(styles.want_local_model(&mode), wanted, "{what}");
        }
    }

    /// The frozen routing set: Mac and Windows apps, browser pages, and look-alikes that must
    /// not match. Columns: bundle id, window title (`-` for none), the rule that must choose
    /// the style (`-` for none).
    #[test]
    fn every_context_in_the_routing_set_reaches_its_rule() {
        let set = include_str!("../../../fixtures/styles/routing.tsv");
        let styles = AppStyles::default();
        let mut rows = 0;
        let mut wrong = Vec::new();
        for line in set
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        {
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 3, "malformed row: {line}");
            let title = (cols[1] != "-").then_some(cols[1]);
            let want = (cols[2] != "-").then(|| cols[2].to_owned());
            let got = rule_for(&styles, cols[0], title);
            if got != want {
                wrong.push(format!(
                    "{} | {:?}: got {got:?}, want {want:?}",
                    cols[0], title
                ));
            }
            rows += 1;
        }
        assert!(rows >= 60, "the routing set holds {rows} contexts");
        assert!(
            wrong.is_empty(),
            "{} of {rows} wrong:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    /// The independent review's contexts. A site's name counts only where the site puts it in
    /// its own title, not inside a document's title, and an app id matches whole or past a
    /// declared prefix. Columns: bundle id, window title, the style (`clean` for none).
    #[test]
    fn every_context_in_the_review_routing_set_gets_its_style() {
        let set = include_str!("../../../fixtures/styles/review/routing.tsv");
        let styles = AppStyles::default();
        let mut rows = 0;
        let mut wrong = Vec::new();
        for line in set
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        {
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 3, "malformed row: {line}");
            let got = styles
                .style_for(&ModeKind::Clean, Some(&app(cols[0], Some(cols[1]))))
                .map_or("clean", |applied| applied.style.as_str());
            if got != cols[2] {
                wrong.push(format!(
                    "{} | {}: got {got}, want {}",
                    cols[0], cols[1], cols[2]
                ));
            }
            rows += 1;
        }
        assert_eq!(rows, 38);
        assert!(
            wrong.is_empty(),
            "{} of {rows} wrong:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn raw_keeps_every_word_whatever_the_app() {
        let styles = AppStyles::default();
        let mail = app("com.apple.mail", None);
        assert_eq!(styles.style_for(&ModeKind::Raw, Some(&mail)), None);
        assert_eq!(
            styles.style_for(&ModeKind::Clean, Some(&mail)),
            Some(AppliedStyle {
                style: Style::Professional,
                rule: "mail".to_owned(),
                app_changed: false,
            })
        );
        let custom = ModeKind::Custom {
            instructions: "Pirate".to_owned(),
        };
        assert!(styles.style_for(&custom, Some(&mail)).is_some());
    }

    #[test]
    fn a_rule_the_user_turned_off_or_restyled_does_as_told() {
        let mut styles = AppStyles::default();
        styles.changed.push(RuleChange {
            id: "terminals".to_owned(),
            style: Style::Casual,
            enabled: true,
        });
        styles.changed.push(RuleChange {
            id: "mail".to_owned(),
            style: Style::Professional,
            enabled: false,
        });
        assert_eq!(
            styles
                .style_for(&ModeKind::Clean, Some(&app("com.apple.Terminal", None)))
                .map(|a| a.style),
            Some(Style::Casual)
        );
        assert_eq!(rule_for(&styles, "com.apple.mail", None), None);
        assert_eq!(
            rule_for(
                &styles,
                "com.google.Chrome",
                Some("Inbox - a@b.com - Gmail")
            ),
            None
        );
    }

    #[test]
    fn an_added_rule_comes_before_the_table_and_a_page_before_an_app() {
        let mut styles = AppStyles::default();
        styles.added.push(AddedRule {
            id: "app:slack".to_owned(),
            name: "Slack".to_owned(),
            style: Style::Professional,
            enabled: true,
            apps: vec!["com.tinyspeck.slackmacgap".to_owned()],
        });
        styles.added.push(AddedRule {
            id: "app:chrome".to_owned(),
            name: "Chrome".to_owned(),
            style: Style::Prompt,
            enabled: true,
            apps: vec!["com.google.Chrome".to_owned()],
        });
        assert_eq!(
            rule_for(&styles, "com.tinyspeck.slackmacgap", None).as_deref(),
            Some("app:slack")
        );
        assert_eq!(
            rule_for(&styles, "com.google.Chrome", Some("Docs - Google Docs")).as_deref(),
            Some("app:chrome")
        );
        assert_eq!(
            rule_for(
                &styles,
                "com.google.Chrome",
                Some("Inbox - a@b.com - Gmail")
            )
            .as_deref(),
            Some("mail")
        );
    }

    #[test]
    fn rules_round_trip_through_what_settings_shows() {
        let mut rules = AppStyles::default().rules();
        assert!(rules.iter().all(|r| r.built_in && r.enabled));
        rules[0].style = Style::Casual;
        rules[1].enabled = false;
        rules.push(StyleRule {
            id: "app:notes".to_owned(),
            name: "Notes".to_owned(),
            style: Style::Casual,
            enabled: true,
            apps: vec![" com.apple.Notes ".to_owned()],
            sites: vec!["ignored".to_owned()],
            built_in: false,
        });
        let saved = AppStyles::with_rules(true, &rules);
        assert_eq!(saved.changed.len(), 2);
        assert_eq!(saved.added.len(), 1);
        assert_eq!(saved.added[0].apps, vec!["com.apple.Notes".to_owned()]);
        let shown = saved.rules();
        assert_eq!(shown[0].style, Style::Casual);
        assert!(!shown[1].enabled);
        assert_eq!(shown.last().unwrap().sites, Vec::<String>::new());
        assert_eq!(
            rule_for(&saved, "com.apple.notes", None).as_deref(),
            Some("app:notes")
        );
        // Putting a built-in rule back the way the table has it saves nothing for it.
        let back = AppStyles::with_rules(true, &AppStyles::default().rules());
        assert_eq!(back, AppStyles::default());
    }

    #[test]
    fn a_settings_file_without_styles_loads_them_on_and_a_partial_rule_list_is_kept() {
        let styles: AppStyles = serde_json::from_str("{}").unwrap();
        assert_eq!(styles, AppStyles::default());
        assert!(styles.enabled);
        let styles: AppStyles = serde_json::from_str(
            r#"{"enabled":true,"added":[{"id":"x","name":"X","style":"prompt","apps":["x.app"]}]}"#,
        )
        .unwrap();
        assert!(styles.enabled);
        assert!(styles.added[0].enabled);
        assert_eq!(styles.added[0].style, Style::Prompt);
    }

    #[test]
    fn a_prefix_ends_at_a_dot_or_an_underscore() {
        assert!(app_matches(
            "Microsoft.WindowsTerminal_*",
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"
        ));
        assert!(app_matches(
            "com.google.Chrome.app.*",
            "com.google.Chrome.app.abcdef"
        ));
        assert!(app_matches("com.example.app*", "com.example.app.helper"));
        assert!(app_matches("com.example.app*", "COM.EXAMPLE.APP"));
        assert!(!app_matches("com.example.app*", "com.example.appfake"));
        assert!(!app_matches(
            "Microsoft.WindowsTerminal_*",
            "Microsoft.WindowsTerminalPreview_x"
        ));
        assert!(!app_matches("com.t3tools.t3code", "com.t3tools.t3codefake"));
        for rule in BUILT_IN_RULES {
            for app in rule.apps.iter().chain(BROWSERS) {
                if let Some(prefix) = app.strip_suffix('*') {
                    assert!(
                        prefix.ends_with(['.', '_']),
                        "{app}: a built-in prefix must end at its separator"
                    );
                }
            }
        }
    }

    #[test]
    fn an_app_that_cannot_be_read_well_enough_chooses_nothing() {
        let styles = AppStyles::default();
        for (what, id, title, read) in [
            ("an app without a title", "com.apple.Terminal", None, true),
            ("no id", " ", Some("Notes"), false),
            ("a browser's page", "com.google.Chrome", Some("Inbox"), true),
            (
                "a browser without a title",
                "com.google.Chrome",
                None,
                false,
            ),
            ("a blank title", "com.google.Chrome", Some(" "), false),
        ] {
            assert_eq!(styles.can_choose_for(&app(id, title)), read, "{what}");
        }
    }

    #[test]
    fn every_built_in_rule_names_a_style_mode_and_has_a_unique_id() {
        for (i, rule) in BUILT_IN_RULES.iter().enumerate() {
            assert!(
                BUILT_IN_RULES[i + 1..]
                    .iter()
                    .all(|other| other.id != rule.id),
                "{} repeats",
                rule.id
            );
            assert_eq!(Style::from_mode_id(&rule.style.mode_id()), Some(rule.style));
            assert_eq!(rule.style.mode().id, rule.style.mode_id());
        }
    }
}
