// The Windows app reads its front app with `build_app_context`, and the engine chooses a style
// from it with the one rule table both apps share. The app ids and exe names, with the titles of
// known browsers, are rows of `fixtures/styles/routing.tsv`. Failure modes covered here:
// 1. A page in a browser that only Windows knows misses the rule for its site.
// 2. The exe name of a registered browser is read wrongly from its command.
// 3. A password field's context, which carries no title, picks a site's style.

use inflect_core::{AppContext, AppStyles, ModeKind, WebPage};
use inflect_platform::windows::front_app_logic::{build_app_context, command_exe_name};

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
