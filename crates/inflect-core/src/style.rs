//! App styles: the app a dictation goes to picks how it is written. A table of rules names apps
//! (a Mac bundle id, a Windows AppUserModelID or exe name) and pages open in a browser, and gives
//! each a style. A dictation into an app no rule names keeps the mode the user selected. In the list
//! of modes this is Auto (`pick.rs`).

use crate::history::AppContext;
use crate::ids::ModeId;
use crate::mode::{Mode, ModeKind};
use crate::page::{PageTitle, host_matches, is_browser};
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

/// How much of the code said out loud is written as code where a dictation goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CodePlace {
    /// Mail, chat, notes: only what can be nothing else, such as a file ending or a web address.
    #[default]
    Prose,
    /// A code editor or a coding assistant: paths, options and names in code too.
    Code,
    /// A terminal, where a whole command is written as it is typed.
    Terminal,
}

impl CodePlace {
    /// The place `app` is, whatever the user made of its rule, or else what the mode writes for.
    pub fn of(app: Option<&AppContext>, mode: &ModeKind) -> Self {
        let rule = AppStyles::default().style_for(&ModeKind::Clean, app);
        match rule.as_ref().map(|applied| applied.rule.as_str()) {
            Some("terminals") => Self::Terminal,
            Some("code" | "assistants") => Self::Code,
            _ if matches!(mode, ModeKind::Prompt) => Self::Code,
            _ => Self::Prose,
        }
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

/// Whether `app` is a mail app or shows a mail page, whatever style the user gave those.
pub fn is_mail(app: &AppContext) -> bool {
    AppStyles::default()
        .style_for(&ModeKind::Clean, Some(app))
        .is_some_and(|applied| applied.rule == "mail")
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
    /// ("Inbox - me@x.com - Gmail"), or for a few sites at the start ("Discord | #general"). The
    /// built-in rules also know each site by its address, which counts first (`BuiltInRule`).
    pub sites: Vec<String>,
    pub built_in: bool,
}

/// The rules part of Settings. Only what the user changed is saved: the built-in table lives in
/// code, so a later version can add apps to a rule the user never touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppStyles {
    /// Auto. When off, every dictation keeps the selected mode.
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

/// Whether the app `id` is a terminal this list knows.
pub fn is_terminal(id: &str) -> bool {
    BUILT_IN_RULES
        .iter()
        .filter(|rule| rule.id == "terminals")
        .any(|rule| rule.apps.iter().any(|pattern| app_matches(pattern, id)))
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

    /// Whether the selected mode, or the style of a rule that is on, needs the language model on
    /// this computer. Without one it is written by rules.
    pub fn want_local_model(&self, selected: &Mode) -> bool {
        // As in `style_for`: Raw keeps every word, whatever the app.
        selected.needs_local_model()
            || (self.enabled
                && !matches!(selected.kind, ModeKind::Raw)
                && self
                    .rules()
                    .iter()
                    .any(|rule| rule.enabled && rule.style.mode().needs_local_model()))
    }

    /// Whether `app` was read well enough to choose by. An app without an id says nothing, and
    /// a browser that tells neither its page's address nor its title does not say which page the
    /// words go to.
    pub fn can_choose_for(&self, app: &AppContext) -> bool {
        let id = app.bundle_id.as_deref().map_or("", str::trim);
        let titled = app
            .window_title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty());
        let addressed = app
            .page
            .as_ref()
            .is_some_and(|page| page.deciding_hosts().is_some());
        !id.is_empty() && (titled || addressed || !page_comes_first(app, id))
    }

    /// The style for a dictation into `app`, or `None` when the selected mode applies: no rule
    /// names the app, or the selected mode is Raw, which keeps every word as it was heard.
    /// In a browser a page rule beats an app rule, so Gmail in Chrome is mail even if a rule names
    /// Chrome. The page's address decides where the system tells it, and its title otherwise. In
    /// any other app the app comes first, and a web page inside it counts when no rule names it.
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
        let rules = self.rules();
        let in_order = || {
            let added = rules.iter().filter(|rule| !rule.built_in);
            added
                .chain(rules.iter().filter(|rule| rule.built_in))
                .filter(|rule| rule.enabled)
        };
        // The table knows a browser by its page alone, so a maker's prefix does not reach it. A
        // rule of the user's own may name one.
        let by_app = || {
            in_order()
                .filter(|rule| !rule.built_in || !is_browser(id))
                .find(|rule| rule.apps.iter().any(|p| app_matches(p, id)))
        };
        let by_page = || match app.page.as_ref().and_then(|page| page.deciding_hosts()) {
            Some(hosts) => hosts
                .iter()
                .find_map(|host| in_order().find(|rule| rule.has_host(host))),
            None => {
                let title = PageTitle::read(app.window_title.as_deref()?, &app.app_name);
                in_order().find(|rule| rule.sites.iter().any(|site| title.names(site)))
            }
        };
        let rule = if page_comes_first(app, id) {
            by_page().or_else(by_app)
        } else {
            by_app().or_else(|| app.page.as_ref().and_then(|_| by_page()))
        };
        rule.map(StyleRule::applied)
    }
}

/// Whether the page `app` shows says more than the app: in a browser. T3 Code says that it opens
/// web links too. What the table names stays what it is, and so does any other app that shows its
/// own words in a web page (Slack).
fn page_comes_first(app: &AppContext, id: &str) -> bool {
    is_browser(id)
        || (app.page.as_ref().is_some_and(|page| page.in_browser)
            && !BUILT_IN_RULES
                .iter()
                .any(|rule| rule.apps.iter().any(|p| app_matches(p, id))))
}

impl StyleRule {
    /// Whether the table lists `host` for this rule. The user's own rules name apps only.
    fn has_host(&self, host: &str) -> bool {
        self.built_in
            && BUILT_IN_RULES
                .iter()
                .filter(|rule| rule.id == self.id)
                .any(|rule| rule.hosts.iter().any(|p| host_matches(p, host)))
    }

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
pub(crate) fn app_matches(pattern: &str, id: &str) -> bool {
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

struct BuiltInRule {
    id: &'static str,
    name: &'static str,
    style: Style,
    apps: &'static [&'static str],
    /// Web addresses, by host and without "www.". `*.slack.com` is slack.com and every host
    /// under it, and `mail.*` every host whose first part is "mail".
    hosts: &'static [&'static str],
    /// Page titles, for a browser that does not tell the address.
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
            "com.superhuman.mail",
            "ch.protonmail.desktop",
            "com.fastmail.mac.Fastmail",
            "com.hey.app.desktop",
            "com.frontapp.Front",
            "com.missiveapp.osx",
            "com.electron.shortwave",
            "notion.mail.id",
            "de.tutao.tutanota",
            "com.mailspring.mailspring",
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
        hosts: &[
            "mail.*",
            "webmail.*",
            "owa.*",
            "outlook.*",
            "app.fastmail.com",
            "beta.fastmail.com",
            "app.hey.com",
            "app.tuta.com",
            "app.shortwave.com",
            // Shared inboxes and help desks: every answer goes to a customer by mail.
            "app.frontapp.com",
            "secure.helpscout.net",
            "app.missiveapp.com",
            "*.zendesk.com",
            "app.intercom.com",
            // Messages and posts there are read by people from work.
            "linkedin.com",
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
            "org.whispersystems.signal-desktop-beta",
            "com.automattic.beeper.desktop",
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
        hosts: &[
            "web.whatsapp.com",
            "messenger.com",
            "messages.google.com",
            "web.telegram.org",
            // The address names the whole site: a post is as casual as a message there.
            "instagram.com",
            "x.com",
            "twitter.com",
            "facebook.com",
        ],
        sites: &[
            "WhatsApp",
            "Messenger",
            "Telegram",
            "Telegram Web",
            "Google Messages for web",
        ],
    },
    BuiltInRule {
        id: "chat",
        name: "Team chat",
        style: Style::Casual,
        apps: &[
            "com.tinyspeck.slackmacgap",
            "com.hnc.Discord",
            "com.hnc.DiscordPTB",
            "com.hnc.DiscordCanary",
            "com.microsoft.teams2",
            "com.microsoft.teams",
            "im.riot.app",
            "Mattermost.Desktop",
            "org.zulip.zulip-electron",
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
        hosts: &[
            "*.slack.com",
            "discord.com",
            "ptb.discord.com",
            "canary.discord.com",
            "chat.google.com",
            "teams.microsoft.com",
            "teams.live.com",
            "teams.cloud.microsoft",
            "app.element.io",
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
            "com.raphaelamorim.rio",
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
        hosts: &[],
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
        hosts: &["vscode.dev", "github.dev", "*.github.dev"],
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
            "com.electron.replit",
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
        hosts: &[
            "claude.ai",
            "chatgpt.com",
            "chat.openai.com",
            "gemini.google.com",
            "aistudio.google.com",
            "notebooklm.google.com",
            "jules.google.com",
            "perplexity.ai",
            "copilot.microsoft.com",
            "m365.cloud.microsoft",
            "grok.com",
            "chat.deepseek.com",
            "chat.mistral.ai",
            "chat.qwen.ai",
            "poe.com",
            "t3.chat",
            // Places that build an app from a request.
            "lovable.dev",
            "v0.app",
            "v0.dev",
            "replit.com",
            "bolt.new",
            "cursor.com",
            "app.devin.ai",
        ],
        sites: &[
            "Claude",
            "ChatGPT",
            "Gemini",
            "Google Gemini",
            "Perplexity",
            "Google AI Studio",
            "Lovable",
            "v0 by Vercel",
            "Replit",
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ProviderId;
    use crate::mode::PolishBackend;
    use crate::page::WebPage;

    fn app(id: &str, title: Option<&str>) -> AppContext {
        AppContext {
            bundle_id: Some(id.to_owned()),
            app_name: id.to_owned(),
            window_title: title.map(str::to_owned),
            is_secure_field: false,
            secret: None,
            page: None,
        }
    }

    #[test]
    fn the_app_or_else_the_mode_says_how_much_code_is_written() {
        for (id, place) in [
            ("com.apple.Terminal", CodePlace::Terminal),
            ("dev.zed.Zed", CodePlace::Code),
            ("com.t3tools.t3code", CodePlace::Code),
            ("com.apple.mail", CodePlace::Prose),
        ] {
            assert_eq!(CodePlace::of(Some(&app(id, None)), &ModeKind::Clean), place);
        }
        assert_eq!(CodePlace::of(None, &ModeKind::Prompt), CodePlace::Code);
        assert_eq!(CodePlace::of(None, &ModeKind::Clean), CodePlace::Prose);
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
        let own_mode = Mode {
            kind: ModeKind::Custom {
                instructions: "Write it as a haiku.".to_owned(),
            },
            polish: PolishBackend::Llm(ProviderId::local()),
            ..Mode::professional()
        };
        for (what, styles, mode, wanted) in [
            ("Professional selected", &off, Mode::professional(), false),
            ("Prompt selected", &off, Mode::prompt(), false),
            ("rules on beside Clean", &on, Mode::clean(), false),
            ("a mode of their own", &off, own_mode.clone(), true),
            ("a mode of their own, rules on", &on, own_mode, true),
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
                    ..Mode::professional()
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

    /// The web page the words go to, by its address or its title, in browsers a list knows and in
    /// ones only the system knows. `fixtures/styles/pages.tsv` says what the columns are.
    #[test]
    fn every_page_reaches_its_rule_in_every_browser() {
        let styles = AppStyles::default();
        let mut rows = 0;
        let mut wrong = Vec::new();
        for line in include_str!("../../../fixtures/styles/pages.tsv")
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        {
            let cols: Vec<&str> = line.split('\t').collect();
            let [id, name, told, title, addresses, want] = cols[..] else {
                panic!("malformed row: {line}");
            };
            let addresses: Vec<&str> = match addresses {
                "-" => Vec::new(),
                addresses => addresses.split(' ').collect(),
            };
            let app = AppContext {
                app_name: name.to_owned(),
                page: (told != "-").then(|| WebPage::from_addresses(told == "browser", addresses)),
                ..app(id, (title != "-").then_some(title))
            };
            let got = styles.style_for(&ModeKind::Clean, Some(&app));
            let got = got.map_or("-".to_owned(), |applied| applied.rule);
            if got != want {
                wrong.push(format!("{line}: got {got}"));
            }
            rows += 1;
        }
        assert!(rows >= 80, "the set holds {rows} pages");
        assert!(wrong.is_empty(), "wrong:\n{}", wrong.join("\n"));
    }

    #[test]
    fn a_page_in_a_browser_the_user_gave_a_mode_still_comes_first() {
        let mut styles = AppStyles::default();
        styles.added.push(AddedRule {
            id: "app:surf".to_owned(),
            name: "Surf".to_owned(),
            style: Style::Prompt,
            enabled: true,
            apps: vec!["org.unknown.Surf".to_owned()],
        });
        let at = |in_browser, address| {
            let app = AppContext {
                page: Some(WebPage::from_addresses(in_browser, [address])),
                ..app("org.unknown.Surf", None)
            };
            styles.style_for(&ModeKind::Clean, Some(&app)).unwrap().rule
        };
        assert_eq!(at(true, "https://mail.google.com/"), "mail");
        assert_eq!(at(true, "https://docs.google.com/"), "app:surf");
        // An app that only shows a page is what the user says it is.
        assert_eq!(at(false, "https://mail.google.com/"), "app:surf");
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
            for app in rule.apps.iter().chain(crate::page::BROWSERS) {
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
        // The address says it without a title, in a browser no list knows too. One host with mail
        // and notes on it leaves it to the title, and a new tab is no page.
        for (what, addresses, read) in [
            ("an address", &["https://mail.google.com/"][..], true),
            ("no address yet", &[], false),
            ("iCloud", &["https://www.icloud.com/"], false),
            ("a new tab", &["chrome://newtab/"], true),
        ] {
            let app = AppContext {
                page: Some(WebPage::from_addresses(true, addresses)),
                ..app("org.unknown.Surf", None)
            };
            assert_eq!(styles.can_choose_for(&app), read, "{what}");
        }
    }

    /// The next app of a maker of assistants is one, and the maker's browser is what it shows.
    #[test]
    fn a_maker_s_browser_is_known_by_its_page_alone() {
        let styles = AppStyles::default();
        let on = |id: &str, address: &str| {
            let app = AppContext {
                page: Some(WebPage::from_addresses(true, [address])),
                ..app(id, Some("Inbox - ChatGPT"))
            };
            styles
                .style_for(&ModeKind::Clean, Some(&app))
                .map(|applied| applied.rule)
        };
        assert_eq!(
            rule_for(&styles, "com.openai.next", None).unwrap(),
            "assistants"
        );
        for browser in ["com.openai.atlas", "ai.perplexity.comet"] {
            assert_eq!(rule_for(&styles, browser, None), None);
            assert_eq!(on(browser, "https://mail.google.com/").unwrap(), "mail");
            assert_eq!(on(browser, "https://docs.example.com/"), None);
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
