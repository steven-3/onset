// Failure modes covered:
// 1. Executable path parser breaks on Windows backslashes, UNC/extended paths, uppercase `.EXE`, or names containing extra dots (`notepad++.exe`), or leaks user directories into `bundle_id`.
// 2. Missing or whitespace-only `FileDescription` fails to fall back to the executable filename stem.
// 3. `ApplicationFrameHost.exe` detection is case-sensitive or misses Store apps when a non-CoreWindow child appears before `Windows.UI.Core.CoreWindow`.
// 4. Version-info `\VarFileInfo\Translation` parser panics on truncated/odd byte slices or omits fallback language/codepage subblocks when the translation table is missing.
// 5. Window title normalization leaves empty/whitespace/NUL-only titles as `Some("")`.

use inflect_core::AppContext;
use inflect_platform::windows::front_app_logic::{
    CORE_WINDOW_CLASS, ChildWindowCandidate, ES_PASSWORD_STYLE, FileDescriptionCache,
    build_app_context, executable_filename, executable_stem, file_description_subblocks,
    is_application_frame_host, is_win32_password_edit, normalize_window_title,
    parse_translation_table, resolve_app_name, resolve_bundle_id, select_hosted_child_pid,
};

#[test]
fn parses_windows_paths_filenames_stems_and_bundle_ids_without_leaking_user_dirs() {
    assert_eq!(
        executable_filename(r"C:\Program Files\Microsoft VS Code\Code.exe"),
        Some("Code.exe")
    );
    assert_eq!(
        executable_stem(r"C:\Program Files\Microsoft VS Code\Code.exe"),
        Some("Code")
    );
    assert_eq!(
        executable_stem(r"\\?\C:\Users\alice\AppData\Local\Discord\app-1.0.9\DISCORD.EXE"),
        Some("DISCORD")
    );
    assert_eq!(
        executable_stem(r"\\server\share\tools\notepad++.exe"),
        Some("notepad++")
    );
    assert_eq!(
        executable_stem("C:/Apps/my.tool.v2.Exe"),
        Some("my.tool.v2")
    );
    assert_eq!(executable_stem("notepad"), Some("notepad"));
    assert_eq!(executable_stem("日本"), Some("日本"));
    assert_eq!(executable_stem(r"C:\Apps\日本"), Some("日本"));
    assert_eq!(executable_stem(r"C:\Apps\日本.exe"), Some("日本"));
    assert_eq!(executable_filename(""), None);
    assert_eq!(executable_filename(r"C:\"), None);

    // Unpackaged Win32 app gets lowercased exe filename; no user folder leaks.
    assert_eq!(
        resolve_bundle_id(
            None,
            r"C:\Users\alice\AppData\Local\Discord\app-1.0.9\Discord.exe"
        ),
        Some("discord.exe".to_owned())
    );
    // Packaged Store/MSIX app prefers its official AUMID.
    assert_eq!(
        resolve_bundle_id(
            Some("  Microsoft.WindowsNotepad_8wekyb3d8bbwe!App  "),
            r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad\Notepad\Notepad.exe"
        ),
        Some("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".to_owned())
    );
    // Blank AUMID falls back to exe filename.
    assert_eq!(
        resolve_bundle_id(Some("   "), r"C:\Windows\System32\notepad.exe"),
        Some("notepad.exe".to_owned())
    );
}

#[test]
fn resolves_app_name_preferring_file_description_with_filename_stem_fallback() {
    assert_eq!(
        resolve_app_name(
            Some("  Visual Studio Code \0"),
            r"C:\Program Files\Microsoft VS Code\Code.exe"
        ),
        Some("Visual Studio Code".to_owned())
    );
    assert_eq!(
        resolve_app_name(Some("   \t "), r"C:\Tools\my-editor.EXE"),
        Some("my-editor".to_owned())
    );
    assert_eq!(
        resolve_app_name(None, r"C:\Tools\notepad++.exe"),
        Some("notepad++".to_owned())
    );
    assert_eq!(resolve_app_name(None, ""), None);
    assert_eq!(
        resolve_app_name(None, r"C:\Apps\日本"),
        Some("日本".to_owned())
    );
    let unicode_ctx =
        build_app_context(r"C:\Apps\日本", None, None, Some("doc"), false).expect("unicode app");
    assert_eq!(unicode_ctx.app_name, "日本");
    assert_eq!(unicode_ctx.bundle_id.as_deref(), Some("日本"));
}

#[test]
fn detects_application_frame_host_and_selects_core_window_child_pid() {
    assert!(is_application_frame_host(
        r"C:\Windows\System32\ApplicationFrameHost.exe"
    ));
    assert!(is_application_frame_host("applicationframehost.EXE"));
    assert!(!is_application_frame_host(
        r"C:\Windows\System32\notepad.exe"
    ));

    let children = vec![
        ChildWindowCandidate {
            pid: 500,
            class_name: "ApplicationFrameInputSinkWindow".to_owned(),
        },
        ChildWindowCandidate {
            pid: 700,
            class_name: "SomeHelperClass".to_owned(),
        },
        ChildWindowCandidate {
            pid: 900,
            class_name: CORE_WINDOW_CLASS.to_owned(),
        },
    ];
    // Prefers CoreWindow even when another non-host child came first.
    assert_eq!(select_hosted_child_pid(500, &children), Some(900));

    // Falls back to first non-host child if no CoreWindow class is present.
    let no_core = vec![
        ChildWindowCandidate {
            pid: 0,
            class_name: CORE_WINDOW_CLASS.to_owned(),
        },
        ChildWindowCandidate {
            pid: 500,
            class_name: "ApplicationFrameTitleBarWindow".to_owned(),
        },
        ChildWindowCandidate {
            pid: 700,
            class_name: "Windows.UI.Composition.DesktopWindowContentBridge".to_owned(),
        },
    ];
    assert_eq!(select_hosted_child_pid(500, &no_core), Some(700));

    // Returns None when every child belongs to the frame host itself.
    let host_only = vec![ChildWindowCandidate {
        pid: 500,
        class_name: "ApplicationFrameInputSinkWindow".to_owned(),
    }];
    assert_eq!(select_hosted_child_pid(500, &host_only), None);
}

#[test]
fn version_info_translation_parser_and_subblock_builder_handle_edge_cases() {
    // 2 pairs: (0x040C, 0x04B0) French Unicode + (0x0409, 0x04B0) US English Unicode + 3 trailing garbage bytes.
    let raw = [
        0x0C, 0x04, 0xB0, 0x04, 0x09, 0x04, 0xB0, 0x04, 0xAA, 0xBB, 0xCC,
    ];
    let pairs = parse_translation_table(&raw);
    assert_eq!(pairs, vec![(0x040C, 0x04B0), (0x0409, 0x04B0)]);
    assert!(parse_translation_table(&[0x01, 0x02]).is_empty());

    let subblocks = file_description_subblocks(&pairs);
    assert_eq!(subblocks[0], r"\StringFileInfo\040904b0\FileDescription");
    assert!(subblocks.contains(&r"\StringFileInfo\040c04b0\FileDescription".to_owned()));
    // No duplicates.
    let unique: std::collections::HashSet<&String> = subblocks.iter().collect();
    assert_eq!(unique.len(), subblocks.len());

    // Empty translation table still emits standard fallbacks.
    let fallbacks = file_description_subblocks(&[]);
    assert_eq!(
        fallbacks,
        vec![
            r"\StringFileInfo\040904b0\FileDescription",
            r"\StringFileInfo\040904e4\FileDescription",
            r"\StringFileInfo\000004b0\FileDescription",
        ]
    );
}

#[test]
fn builds_complete_app_context_and_normalizes_window_titles() {
    assert_eq!(normalize_window_title(None), None);
    assert_eq!(normalize_window_title(Some("  \0\t ")), None);
    assert_eq!(
        normalize_window_title(Some("  Notes - Notepad\0")),
        Some("Notes - Notepad".to_owned())
    );

    let ctx = build_app_context(
        r"C:\Program Files\Microsoft VS Code\Code.exe",
        Some("Visual Studio Code"),
        None,
        Some("main.rs - inflect"),
        false,
    )
    .expect("valid app context");
    assert_eq!(
        ctx,
        AppContext {
            bundle_id: Some("code.exe".to_owned()),
            app_name: "Visual Studio Code".to_owned(),
            window_title: Some("main.rs - inflect".to_owned()),
            is_secure_field: false,
            secret: None,
            page: None,
        }
    );

    // When a secure password control has focus, is_secure_field is true and window_title is dropped.
    let secure_ctx = build_app_context(
        r"C:\Windows\System32\CredentialUIBroker.exe",
        Some("Windows Security"),
        None,
        Some("Sign in - alice@example.com"),
        true,
    )
    .expect("valid secure app context");
    assert_eq!(
        secure_ctx,
        AppContext {
            bundle_id: Some("credentialuibroker.exe".to_owned()),
            app_name: "Windows Security".to_owned(),
            window_title: None,
            is_secure_field: true,
            secret: None,
            page: None,
        }
    );
}

#[test]
fn detects_classic_win32_password_edit_without_false_positives_on_other_controls() {
    for edit_class in [
        "Edit",
        "EDIT",
        "RichEdit20W",
        "RICHEDIT50W",
        "WindowsForms10.EDIT.app.0.141b42a_r7_ad1",
    ] {
        assert!(
            is_win32_password_edit(edit_class, 0x5001_0000 | ES_PASSWORD_STYLE),
            "expected password detection for {edit_class}"
        );
        assert!(
            !is_win32_password_edit(edit_class, 0x5001_0000),
            "expected non-password for {edit_class} without ES_PASSWORD"
        );
    }

    // Non-edit controls reuse bit 0x0020 (e.g. BS_RIGHTBUTTON, LVS_SHOWSELALWAYS) and must not match.
    for other_class in [
        "Button",
        "SysListView32",
        "ListBox",
        "Chrome_WidgetWin_1",
        "Scintilla",
        "",
    ] {
        assert!(
            !is_win32_password_edit(other_class, 0x5001_0000 | ES_PASSWORD_STYLE),
            "false positive password detection on {other_class}"
        );
    }
}

#[test]
fn caches_file_description_by_executable_path_case_insensitively() {
    let mut cache = FileDescriptionCache::with_capacity(2);
    let mut loads = 0usize;

    let first = cache.get_or_load(r"C:\Program Files\VS Code\Code.exe", |_| {
        loads += 1;
        Some("Visual Studio Code".to_owned())
    });
    assert_eq!(first.as_deref(), Some("Visual Studio Code"));
    assert_eq!(loads, 1);

    // Different casing of the same Windows path hits cache without re-reading version info.
    let second = cache.get_or_load(r"c:\program files\vs code\code.exe", |_| {
        loads += 1;
        Some("Should Not Reload".to_owned())
    });
    assert_eq!(second.as_deref(), Some("Visual Studio Code"));
    assert_eq!(loads, 1);

    // Negative results (`None`) are also cached so extensionless/unsigned exes aren't re-parsed.
    let missing = cache.get_or_load(r"C:\Tools\raw.exe", |_| {
        loads += 1;
        None
    });
    assert_eq!(missing, None);
    let missing_again = cache.get_or_load(r"C:\Tools\RAW.EXE", |_| {
        loads += 1;
        Some("unexpected".to_owned())
    });
    assert_eq!(missing_again, None);
    assert_eq!(loads, 2);

    // Inserting past capacity evicts cleanly without panicking.
    let third = cache.get_or_load(r"C:\Tools\third.exe", |_| {
        loads += 1;
        Some("Third".to_owned())
    });
    assert_eq!(third.as_deref(), Some("Third"));
    assert_eq!(loads, 3);
}
