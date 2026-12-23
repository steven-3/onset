// The Windows app reads its front app with `build_app_context`, and the engine chooses a style
// from it with the one rule table both apps share. Failure modes covered:
// 1. A Windows app id (an AppUserModelID or a lowercased exe name) misses its rule, or a
//    look-alike exe is caught by one.
// 2. A browser page on Windows (Chrome, Edge, Firefox titles) misses the rule for its site.
// 3. A password field's context, which carries no title, picks a site's style.

use inflect_core::{AppContext, AppStyles, ModeKind, Style, WebPage};
use inflect_platform::windows::front_app_logic::{build_app_context, command_exe_name};

/// The style a rule chose, and the rule's id.
type Chosen = Option<(Style, String)>;

/// An exe path, its file description, its AppUserModelID, and the style expected.
type AppCase<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Chosen);

fn style_for(
    exe_path: &str,
    description: Option<&str>,
    aumid: Option<&str>,
    title: Option<&str>,
) -> Chosen {
    let ctx =
        build_app_context(exe_path, description, aumid, title, false).expect("an app context");
    AppStyles::default()
        .style_for(&ModeKind::Clean, Some(&ctx))
        .map(|applied| (applied.style, applied.rule))
}

fn rule(style: Style, id: &str) -> Chosen {
    Some((style, id.to_owned()))
}

#[test]
fn windows_apps_pick_the_style_of_their_rule() {
    let cases: &[AppCase] = &[
        (
            r"C:\Program Files\Microsoft Office\root\Office16\OUTLOOK.EXE",
            Some("Microsoft Outlook"),
            None,
            rule(Style::Professional, "mail"),
        ),
        (
            r"C:\Program Files\WindowsApps\Microsoft.OutlookForWindows_1.2024.1.0_x64__8wekyb3d8bbwe\olk.exe",
            Some("Outlook"),
            Some("Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows"),
            rule(Style::Professional, "mail"),
        ),
        (
            r"C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.2450.6.0_x64__cv1g1gvanyjgm\WhatsApp.exe",
            Some("WhatsApp"),
            Some("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"),
            rule(Style::Casual, "messages"),
        ),
        (
            r"C:\Users\someone\AppData\Roaming\Telegram Desktop\Telegram.exe",
            Some("Telegram Desktop"),
            None,
            rule(Style::Casual, "messages"),
        ),
        (
            r"C:\Users\someone\AppData\Local\slack\app-4.41.105\slack.exe",
            Some("Slack"),
            None,
            rule(Style::Casual, "chat"),
        ),
        (
            r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21.3231.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe",
            Some("Windows Terminal"),
            Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            rule(Style::Prompt, "terminals"),
        ),
        (
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            Some("PowerShell 7"),
            None,
            rule(Style::Prompt, "terminals"),
        ),
        (
            r"C:\Users\someone\AppData\Local\Programs\Microsoft VS Code\Code.exe",
            Some("Visual Studio Code"),
            None,
            rule(Style::Prompt, "code"),
        ),
        (
            r"C:\Windows\System32\notepad.exe",
            Some("Notepad"),
            None,
            None,
        ),
        (
            r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
            Some("Microsoft Word"),
            None,
            None,
        ),
        (
            r"C:\Tools\outlook-backup.exe",
            Some("Outlook Backup"),
            None,
            None,
        ),
    ];
    for (exe, description, aumid, want) in cases {
        assert_eq!(&style_for(exe, *description, *aumid, None), want, "{exe}");
    }
}

#[test]
fn windows_browser_pages_pick_the_style_of_their_site() {
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let edge = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
    let firefox = r"C:\Program Files\Mozilla Firefox\firefox.exe";
    let cases: &[(&str, &str, Chosen)] = &[
        (
            chrome,
            "Inbox (3) - someone@example.com - Gmail - Google Chrome",
            rule(Style::Professional, "mail"),
        ),
        (
            edge,
            "Mail - Someone - Outlook and 3 more pages - Work - Microsoft\u{200b} Edge",
            rule(Style::Professional, "mail"),
        ),
        (
            firefox,
            "(2) WhatsApp — Mozilla Firefox",
            rule(Style::Casual, "messages"),
        ),
        (
            chrome,
            "Claude - Google Chrome",
            rule(Style::Prompt, "assistants"),
        ),
        (
            edge,
            "How to write a cover letter - Search - Microsoft\u{200b} Edge",
            None,
        ),
    ];
    for (exe, title, want) in cases {
        assert_eq!(&style_for(exe, None, None, Some(title)), want, "{title}");
    }
}

/// A browser no list knows, which Windows has in its own list of browsers. Its title ends with the
/// name its exe carries, and with a profile's in some.
#[test]
fn a_browser_only_windows_knows_picks_the_style_of_its_page() {
    let surf = r"C:\Users\someone\AppData\Local\Surf\Application\surf.exe";
    let chosen = |title: &str, registered: bool| {
        let app = build_app_context(surf, Some("Surf"), None, Some(title), false).unwrap();
        let app = AppContext {
            page: registered.then(|| WebPage::from_addresses(true, [""; 0])),
            ..app
        };
        let applied = AppStyles::default().style_for(&ModeKind::Clean, Some(&app));
        applied.map(|applied| applied.rule)
    };
    let mail = Some("mail".to_owned());
    assert_eq!(chosen("Inbox - kim@example.com - Gmail - Surf", true), mail);
    assert_eq!(
        chosen("Inbox - kim@example.com - Gmail - Surf - Work", true),
        mail
    );
    assert_eq!(chosen("Notes on Gmail - Google Docs - Surf", true), None);
    assert_eq!(
        chosen("Inbox - kim@example.com - Gmail - Surf", false),
        None
    );
}

#[test]
fn the_exe_of_a_registered_browser_comes_from_its_command() {
    for (command, exe) in [
        (
            r#""C:\Program Files\Surf\Application\Surf.exe""#,
            Some("surf.exe"),
        ),
        (r#""C:\Surf\surf.exe" --new-window"#, Some("surf.exe")),
        (r"C:\Program Files\Surf\surf.exe -url %1", Some("surf.exe")),
        ("surf.exe\0", Some("surf.exe")),
        ("", None),
        ("rundll32", None),
    ] {
        assert_eq!(command_exe_name(command).as_deref(), exe, "{command}");
    }
}

#[test]
fn a_password_field_in_a_browser_carries_no_title_to_match_a_site() {
    let ctx = build_app_context(
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        Some("Google Chrome"),
        None,
        Some("Sign in - Gmail - Google Chrome"),
        true,
    )
    .expect("an app context");
    assert_eq!(ctx.window_title, None);
    assert_eq!(
        AppStyles::default().style_for(&ModeKind::Clean, Some(&ctx)),
        None
    );
}

/// Packaged apps in the shape `GetApplicationUserModelId` gives: the package family name, `!`,
/// and the application id. The names are the ones the Microsoft Store catalog, winget and the
/// MSIX manifests publish; none was read on a Windows machine.
#[test]
fn packaged_windows_apps_pick_the_style_of_their_rule() {
    let mail = || rule(Style::Professional, "mail");
    let messages = || rule(Style::Casual, "messages");
    let chat = || rule(Style::Casual, "chat");
    let terminals = || rule(Style::Prompt, "terminals");
    let assistants = || rule(Style::Prompt, "assistants");
    let cases: &[(&str, &str, Chosen)] = &[
        // The Mail app and Calendar share one package; only Mail is mail.
        (
            "HxOutlook.exe",
            "microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.mail",
            mail(),
        ),
        (
            "HxCalendarAppImm.exe",
            "microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.calendar",
            None,
        ),
        // The Store and the vendor sign eM Client differently, so the family names differ.
        (
            "eMClientStore.exe",
            "eMClient.20054CA46072C_rq410mg92b554!App",
            mail(),
        ),
        (
            "MailClient.exe",
            "eMClient.20054CA46072C_veq4nz3ze5v72!App",
            mail(),
        ),
        (
            "Canary Mail.exe",
            "CartasecPte.Ltd.CanaryMailApp_1h5es61sgwc0a!App",
            mail(),
        ),
        (
            "thunderbird.exe",
            "MozillaThunderbird.MozillaThunderbirdRelease_h5892qc0xkpca!App",
            mail(),
        ),
        (
            "thunderbird.exe",
            "MozillaThunderbird.MZLA_h5892qc0xkpca!App",
            mail(),
        ),
        (
            "thunderbird.exe",
            "MozillaThunderbird.ThunderbirdBeta_h5892qc0xkpca!App",
            mail(),
        ),
        (
            "thunderbird.exe",
            "MozillaThunderbird.MozillaThunderbird_jag0gd4e3s9p2!App",
            mail(),
        ),
        (
            "thunderbird.exe",
            "MozillaThunderbird.MozillaThunderbirdBeta_jag0gd4e3s9p2!App",
            mail(),
        ),
        (
            "thunderbird.exe",
            "MozillaThunderbird.SomethingElse_h5892qc0xkpca!App",
            None,
        ),
        (
            "WhatsApp.exe",
            "5319275A.51895FA4EA97F_cv1g1gvanyjgm!App",
            messages(),
        ),
        ("LINE.exe", "NAVER.LINEwin8_8ptj331gd3tyt!LINE", messages()),
        ("LINE.exe", "NAVER.LINEwin80_8ptj331gd3tyt!LINE", None),
        (
            "Viber.exe",
            "2414FC7A.Viber_p61zvh252yqyr!Viber.Universal",
            messages(),
        ),
        (
            "WeChat.exe",
            "TencentWeChatLimited.forWindows10_sdtnhv12zgd7a!TencentWeChatLimited.forWindows10",
            messages(),
        ),
        ("Slack.exe", "91750D7E.Slack_8she8kybcnzg4!Slack", chat()),
        (
            "Slack.exe",
            "com.tinyspeck.slackdesktop_8yrtsj140pw4g!Slack",
            chat(),
        ),
        ("Slack.exe", "91750D7E.SlackTools_8she8kybcnzg4!Slack", None),
        (
            "msteams.exe",
            "MicrosoftTeams_8wekyb3d8bbwe!MicrosoftTeams",
            chat(),
        ),
        (
            "pwsh.exe",
            "Microsoft.PowerShell_8wekyb3d8bbwe!App",
            terminals(),
        ),
        (
            "pwsh.exe",
            "Microsoft.PowerShellPreview_8wekyb3d8bbwe!App",
            terminals(),
        ),
        (
            "WindowsTerminal.exe",
            "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe!App",
            terminals(),
        ),
        (
            "WindowsTerminal.exe",
            "Microsoft.WindowsTerminalCanary_8wekyb3d8bbwe!App",
            terminals(),
        ),
        (
            "Notepad.exe",
            "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
            None,
        ),
        // The package named Codex is the one the Store now lists as ChatGPT.
        (
            "ChatGPT.exe",
            "OpenAI.Codex_2p2nqsd0c76g0!App",
            assistants(),
        ),
        ("ChatGPT.exe", "OpenAI.CodexTools_2p2nqsd0c76g0!App", None),
        ("claude.exe", "Claude_pzs8sxrjxfjjc!Claude", assistants()),
        (
            "claude.exe",
            "AnthropicPBC.Claude_fnn82j28hfe8t!Claude",
            assistants(),
        ),
        (
            "Perplexity.exe",
            "PerplexityAI.PerplexityApp_3jh4kjrg4dzr2!ai.perplexity.PerplexityPersonalComputer.Electron",
            assistants(),
        ),
        (
            "Perplexity.exe",
            "PerplexityAI.PerplexityAppHelper_3jh4kjrg4dzr2!App",
            None,
        ),
    ];
    let mut wrong = Vec::new();
    for (exe, aumid, want) in cases {
        let path = format!(r"C:\Program Files\WindowsApps\package\{exe}");
        let got = style_for(&path, None, Some(aumid), None);
        if got != *want {
            wrong.push(format!("{aumid}: got {got:?}, want {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn unpackaged_windows_apps_match_by_their_real_exe_name() {
    let mail = || rule(Style::Professional, "mail");
    let cases: &[(&str, Chosen)] = &[
        (r"C:\Program Files (x86)\eM Client\MailClient.exe", mail()),
        (r"C:\Tools\MailClientBackup.exe", None),
        (
            r"C:\Users\someone\AppData\Local\Programs\SparkDesktop\Spark Desktop.exe",
            mail(),
        ),
        (r"C:\Tools\Spark.exe", None),
        (
            r"C:\Users\someone\AppData\Local\Programs\SparkDesktop\Uninstall Spark Desktop.exe",
            None,
        ),
        (r"C:\Program Files\Canary Mail\Canary Mail.exe", mail()),
        (r"C:\Tools\canary.exe", None),
        (r"C:\Program Files (x86)\Postbox\postbox.exe", mail()),
        (r"C:\Tools\postbox-7.0.65-win32.exe", None),
        (
            r"C:\Users\someone\AppData\Local\Programs\Fleet\Fleet.exe",
            rule(Style::Prompt, "code"),
        ),
        (r"C:\Tools\fleetctl.exe", None),
        // The Codex command line tool, not the app: the terminal it runs in is in front.
        (r"C:\Tools\codex.exe", None),
    ];
    let mut wrong = Vec::new();
    for (exe, want) in cases {
        let got = style_for(exe, None, None, None);
        if got != *want {
            wrong.push(format!("{exe}: got {got:?}, want {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_page_in_a_packaged_firefox_picks_the_style_of_its_site() {
    let gmail = "Inbox (1) - someone@example.com - Gmail — Mozilla Firefox";
    let developer = "(2) WhatsApp — Firefox Developer Edition";
    let mail = || rule(Style::Professional, "mail");
    let cases: &[(&str, &str, Chosen)] = &[
        ("Mozilla.Firefox_n80bbvh6b1yt2!App", gmail, mail()),
        ("Mozilla.MozillaFirefox_jag0gd4e3s9p2!App", gmail, mail()),
        (
            "Mozilla.MozillaFirefoxBeta_jag0gd4e3s9p2!App",
            gmail,
            mail(),
        ),
        (
            "Mozilla.MozillaFirefoxDevedition_jag0gd4e3s9p2!App",
            developer,
            rule(Style::Casual, "messages"),
        ),
        ("Mozilla.FirefoxNotes_n80bbvh6b1yt2!App", gmail, None),
    ];
    let mut wrong = Vec::new();
    for (aumid, title, want) in cases {
        let path = r"C:\Program Files\WindowsApps\package\firefox.exe";
        let got = style_for(path, None, Some(aumid), Some(title));
        if got != *want {
            wrong.push(format!("{aumid}: got {got:?}, want {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
