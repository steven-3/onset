// The Windows app reads its front app with `build_app_context`, and the engine chooses a style
// from it with the one rule table both apps share. Failure modes covered:
// 1. A Windows app id (an AppUserModelID or a lowercased exe name) misses its rule, or a
//    look-alike exe is caught by one.
// 2. A browser page on Windows (Chrome, Edge, Firefox titles) misses the rule for its site.
// 3. A password field's context, which carries no title, picks a site's style.

use inflect_core::{AppStyles, ModeKind, Style};
use inflect_platform::windows::front_app_logic::build_app_context;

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
