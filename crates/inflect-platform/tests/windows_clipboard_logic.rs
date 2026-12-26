// Failure modes covered:
// 1. UTF-16LE clipboard codec drops surrogate pairs, keeps trailing GlobalSize padding past NUL, or panics on odd byte lengths or unpaired surrogates.
// 2. Format planner retains non-HGLOBAL GDI/display/private formats (UB on GlobalLock), saves transient clipboard history markers, triggers heavy OLE formats, or duplicates formats Windows auto-synthesizes.
// 3. Snapshot capture budget allows a single huge format or runaway delayed-render format to blow memory or block dictation past the time budget, instead of preserving high-priority text and setting `truncated`.
// 4. OpenClipboard retry backoff sleeps before the first attempt or loops past the bounded total wait.
// 5. Restore state machine clobbers newer user clipboard content when `GetClipboardSequenceNumber` changed, loses the original snapshot across rapid back-to-back dictations, or lets a superseded paste failure clobber a newer delivery.
// 6. `INFLECT_PASTEBOARD` allows path traversal, collides on NTFS reserved names or case differences, or leaks clipboard-only writes onto the system clipboard.
// 7. Clipboard history exclusion markers are missing for paste-at-cursor or mistakenly attached to `CopiedToClipboard`.

use inflect_core::{DeliveryOutcome, InflectError, PasteBehavior};
use inflect_platform::windows::clipboard_logic::{
    BusyRestoreAction, CAN_INCLUDE_IN_HISTORY_FORMAT, CAN_UPLOAD_TO_CLOUD_FORMAT, CF_BITMAP,
    CF_DIB, CF_DIBV5, CF_DSPBITMAP, CF_DSPTEXT, CF_ENHMETAFILE, CF_GDIOBJFIRST, CF_HDROP,
    CF_LOCALE, CF_METAFILEPICT, CF_OEMTEXT, CF_OWNERDISPLAY, CF_PALETTE, CF_PRIVATEFIRST, CF_TEXT,
    CF_UNICODETEXT, CaptureBudget, CapturedFormat, ClipboardContent, ClipboardOpenOutcome,
    ClipboardRetryPolicy, ClipboardSnapshot, EXCLUDE_FROM_MONITOR_FORMAT, EnumeratedFormat,
    FormatRead, MAX_FORMAT_BYTES, MAX_SNAPSHOT_BYTES, PASTE_GENERATION_FORMAT, PasteboardTarget,
    RestoreCoordinator, RestoreDecision, RestoreRetryConfig, RestoreStateMachine, RestoreWorkerOps,
    SnapshotAction, SnapshotCompleteness, WorkerStep, WriteOptions, capture_snapshot_with,
    capture_snapshot_with_elapsed, decode_paste_generation, decode_utf16_clipboard,
    encode_paste_generation, encode_utf16_clipboard, is_hglobal_clipboard_format,
    outcome_for_behavior, plan_snapshot_formats, private_pasteboard_path, read_private_pasteboard,
    resolve_cached_format_id, resolve_pasteboard_target, trim_captured_format_bytes,
    write_options_for_delivery, write_private_pasteboard,
};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[test]
fn utf16_clipboard_codec_normalizes_lone_lf_without_doubling_crlf_and_rejects_nul() {
    let encoded = encode_utf16_clipboard("line1\nline2\r\nline3\n\n").unwrap();
    assert_eq!(
        decode_utf16_clipboard(&encoded),
        "line1\r\nline2\r\nline3\r\n\r\n"
    );
    assert_eq!(
        decode_utf16_clipboard(&encode_utf16_clipboard("\n").unwrap()),
        "\r\n"
    );
    assert_eq!(
        decode_utf16_clipboard(&encode_utf16_clipboard("\r\n\n").unwrap()),
        "\r\n\r\n"
    );
    assert_eq!(
        decode_utf16_clipboard(&encode_utf16_clipboard("a\r\nb").unwrap()),
        "a\r\nb"
    );
    assert!(matches!(
        encode_utf16_clipboard("hello\0world"),
        Err(InflectError::Deliver(_))
    ));
    assert!(matches!(
        encode_utf16_clipboard("\0"),
        Err(InflectError::Deliver(_))
    ));
}

#[test]
fn utf16_clipboard_codec_handles_unicode_padding_odd_bytes_and_unpaired_surrogates() {
    let samples = [
        ("", ""),
        ("hello world", "hello world"),
        ("café naïve résumé", "café naïve résumé"),
        ("日本語テキスト", "日本語テキスト"),
        ("line1\nline2\r\n🦀🚀", "line1\r\nline2\r\n🦀🚀"),
    ];
    for (sample, expected) in samples {
        let encoded = encode_utf16_clipboard(sample).unwrap();
        assert!(encoded.len() >= 2);
        assert_eq!(&encoded[encoded.len() - 2..], &[0, 0]);
        assert_eq!(decode_utf16_clipboard(&encoded), expected);
    }

    // Trailing alignment padding after the NUL terminator (from GlobalSize rounding) must be ignored.
    let mut padded = encode_utf16_clipboard("ok").unwrap();
    padded.extend_from_slice(&[0xCC, 0xCC, 0x41, 0x00]);
    assert_eq!(decode_utf16_clipboard(&padded), "ok");

    // Odd trailing byte and missing NUL must not panic.
    assert_eq!(
        decode_utf16_clipboard(&[b'A', 0x00, b'B', 0x00, 0xFF]),
        "AB"
    );

    // Unpaired UTF-16 surrogate decodes lossily instead of panicking.
    let unpaired = [0x00, 0xD8, 0x00, 0x00];
    assert_eq!(decode_utf16_clipboard(&unpaired), "\u{FFFD}");
}

#[test]
fn plan_snapshot_formats_filters_unsafe_ole_transient_and_redundant_formats_in_priority_order() {
    let enumerated = vec![
        EnumeratedFormat {
            id: CF_BITMAP,
            name: None,
        },
        EnumeratedFormat {
            id: CF_METAFILEPICT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_PALETTE,
            name: None,
        },
        EnumeratedFormat {
            id: CF_ENHMETAFILE,
            name: None,
        },
        EnumeratedFormat {
            id: CF_OWNERDISPLAY,
            name: None,
        },
        EnumeratedFormat {
            id: CF_DSPTEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_DSPBITMAP,
            name: None,
        },
        EnumeratedFormat {
            id: CF_PRIVATEFIRST + 1,
            name: None,
        },
        EnumeratedFormat {
            id: CF_GDIOBJFIRST + 2,
            name: None,
        },
        EnumeratedFormat {
            id: CF_DIB,
            name: None,
        },
        EnumeratedFormat {
            id: CF_DIBV5,
            name: None,
        },
        EnumeratedFormat {
            id: 0xC100,
            name: Some(EXCLUDE_FROM_MONITOR_FORMAT.to_owned()),
        },
        EnumeratedFormat {
            id: 0xC101,
            name: Some(CAN_INCLUDE_IN_HISTORY_FORMAT.to_ascii_lowercase()),
        },
        EnumeratedFormat {
            id: 0xC102,
            name: Some(CAN_UPLOAD_TO_CLOUD_FORMAT.to_owned()),
        },
        EnumeratedFormat {
            id: 0xC10B,
            name: Some(PASTE_GENERATION_FORMAT.to_owned()),
        },
        EnumeratedFormat {
            id: 0xC103,
            name: Some("DataObject".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC104,
            name: Some("Ole Private Data".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC105,
            name: Some("Biff12".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC106,
            name: Some("HTML Format".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC107,
            name: Some("PNG".to_owned()),
        },
        EnumeratedFormat {
            id: CF_TEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_OEMTEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_UNICODETEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_UNICODETEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_HDROP,
            name: None,
        },
        EnumeratedFormat {
            id: CF_LOCALE,
            name: None,
        },
        EnumeratedFormat {
            id: 0xC108,
            name: Some("Rich Text Format".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC109,
            name: Some("Preferred DropEffect".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC10A,
            name: Some("app.onset.mac.test.custom-bin".to_owned()),
        },
    ];

    let planned = plan_snapshot_formats(&enumerated);
    let ids: Vec<u32> = planned.iter().map(|f| f.id).collect();

    // Unsafe GDI, display, private, OLE plumbing, transient/generation markers, and redundant CF_TEXT/CF_OEMTEXT/CF_DIB must be dropped.
    for forbidden in [
        CF_BITMAP,
        CF_METAFILEPICT,
        CF_PALETTE,
        CF_ENHMETAFILE,
        CF_OWNERDISPLAY,
        CF_DSPTEXT,
        CF_DSPBITMAP,
        CF_PRIVATEFIRST + 1,
        CF_GDIOBJFIRST + 2,
        CF_TEXT,
        CF_OEMTEXT,
        CF_DIB,
        0xC100,
        0xC101,
        0xC102,
        0xC10B,
        0xC103,
        0xC104,
    ] {
        assert!(
            !ids.contains(&forbidden),
            "forbidden format {forbidden:#x} leaked into plan: {planned:?}"
        );
    }

    // Deduplicated and prioritized: text/files before rich text before images before other registered formats (like Excel Biff12).
    assert_eq!(ids.iter().filter(|&&id| id == CF_UNICODETEXT).count(), 1);
    let pos = |target: u32| ids.iter().position(|&id| id == target).unwrap();
    assert!(pos(CF_UNICODETEXT) < pos(0xC106));
    assert!(pos(CF_HDROP) < pos(0xC108));
    assert!(pos(0xC10A) < pos(0xC107));
    assert!(pos(0xC106) < pos(0xC107));
    assert!(pos(0xC107) < pos(CF_DIBV5));
    assert!(pos(CF_DIBV5) < pos(0xC105));
}

#[test]
fn plan_snapshot_formats_keeps_ansi_text_and_dib_when_modern_equivalents_absent() {
    let legacy_only = vec![
        EnumeratedFormat {
            id: CF_TEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_OEMTEXT,
            name: None,
        },
        EnumeratedFormat {
            id: CF_DIB,
            name: None,
        },
    ];
    let ids: Vec<u32> = plan_snapshot_formats(&legacy_only)
        .into_iter()
        .map(|f| f.id)
        .collect();
    assert_eq!(ids, vec![CF_TEXT, CF_OEMTEXT, CF_DIB]);
}

#[test]
fn capture_snapshot_enforces_format_size_total_size_and_delayed_render_time_budget() {
    let enumerated = vec![
        EnumeratedFormat {
            id: CF_UNICODETEXT,
            name: None,
        },
        EnumeratedFormat {
            id: 0xC200,
            name: Some("HTML Format".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC201,
            name: Some("Rich Text Format".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC202,
            name: Some("PNG".to_owned()),
        },
    ];

    // Oversized single format and total cap skip heavy formats while keeping smaller ones.
    let budget = CaptureBudget {
        max_format_bytes: 100,
        max_total_bytes: 150,
        max_elapsed: Duration::from_millis(30),
    };
    let snap = capture_snapshot_with(&enumerated, budget, |fmt| match fmt.id {
        CF_UNICODETEXT => FormatRead::Data {
            data: vec![1; 60],
            elapsed: Duration::from_millis(1),
        },
        0xC200 => FormatRead::TooLarge {
            elapsed: Duration::from_millis(1),
        },
        0xC201 => FormatRead::Data {
            data: vec![3; 70],
            elapsed: Duration::from_millis(1),
        },
        0xC202 => FormatRead::Data {
            data: vec![4; 40],
            elapsed: Duration::from_millis(1),
        },
        _ => FormatRead::Unavailable {
            elapsed: Duration::ZERO,
        },
    });
    assert!(snap.truncated);
    assert_eq!(
        snap.formats.iter().map(|f| f.id).collect::<Vec<_>>(),
        vec![CF_UNICODETEXT, 0xC201]
    );

    // Slow delayed-rendered format exhausts time budget and stops further reads after keeping text.
    let mut read_ids = Vec::new();
    let timed = capture_snapshot_with(&enumerated, budget, |fmt| {
        read_ids.push(fmt.id);
        match fmt.id {
            CF_UNICODETEXT => FormatRead::Data {
                data: vec![1; 20],
                elapsed: Duration::from_millis(35),
            },
            _ => FormatRead::Data {
                data: vec![2; 20],
                elapsed: Duration::from_millis(1),
            },
        }
    });
    assert!(timed.truncated);
    assert_eq!(read_ids, vec![CF_UNICODETEXT]);
    assert_eq!(timed.formats.len(), 1);
    assert_eq!(timed.formats[0].id, CF_UNICODETEXT);

    // Missing / failed delayed-render (`Unavailable`) or zero-byte handle is skipped cleanly.
    let partial = capture_snapshot_with(&enumerated, budget, |fmt| match fmt.id {
        CF_UNICODETEXT => FormatRead::Data {
            data: vec![],
            elapsed: Duration::from_millis(1),
        },
        0xC200 => FormatRead::Unavailable {
            elapsed: Duration::from_millis(1),
        },
        0xC201 => FormatRead::Data {
            data: vec![9; 10],
            elapsed: Duration::from_millis(1),
        },
        _ => FormatRead::Unavailable {
            elapsed: Duration::ZERO,
        },
    });
    assert_eq!(
        partial.formats.iter().map(|f| f.id).collect::<Vec<_>>(),
        vec![0xC201]
    );
}

#[test]
fn open_clipboard_retry_policy_has_zero_initial_wait_and_bounded_backoff() {
    let policy = ClipboardRetryPolicy::default();
    assert_eq!(policy.next_delay(0, Duration::ZERO), Some(Duration::ZERO));

    let mut elapsed = Duration::ZERO;
    let mut retries = 0u32;
    for attempt in 1..=50 {
        let Some(delay) = policy.next_delay(attempt, elapsed) else {
            break;
        };
        assert!(delay > Duration::ZERO);
        assert!(elapsed + delay <= policy.max_total_wait);
        elapsed += delay;
        retries += 1;
    }
    assert!(retries >= 5, "expected multiple retries before exhaustion");
    assert_eq!(elapsed, policy.max_total_wait);
    assert_eq!(policy.next_delay(retries + 1, elapsed), None);
}

#[test]
fn restore_state_machine_protects_user_copies_and_reuses_snapshot_across_rapid_dictations() {
    let mut sm = RestoreStateMachine::default();
    let t0 = Instant::now();
    let delay = Duration::from_millis(250);
    let orig = ClipboardSnapshot {
        formats: vec![CapturedFormat {
            id: CF_UNICODETEXT,
            name: None,
            data: encode_utf16_clipboard("original").unwrap(),
        }],
        truncated: false,
        completeness: SnapshotCompleteness::Complete,
    };

    // First dictation: capture fresh, record write at seq u32::MAX (even if Windows later bumps seq).
    assert_eq!(
        sm.decide_snapshot(ClipboardContent::Other, true),
        SnapshotAction::CaptureFresh
    );
    let gen1 = sm.record_write(Some(orig.clone()), u32::MAX, true, t0, delay);

    // Not due yet.
    assert_eq!(
        sm.take_due_restore(
            t0 + Duration::from_millis(100),
            ClipboardContent::Paste(gen1)
        ),
        None
    );

    // Rapid second dictation while clipboard STILL carries gen1 marker must REUSE original snapshot!
    assert_eq!(
        sm.decide_snapshot(ClipboardContent::Paste(gen1), true),
        SnapshotAction::ReusePreserved
    );
    let gen2 = sm.record_write(None, 0, true, t0 + Duration::from_millis(50), delay);
    assert_ne!(gen1, gen2);

    // Stale generation-1 failure must NOT cancel or restore generation-2.
    assert!(!sm.cancel_if_generation(gen1));
    assert_eq!(
        sm.take_restore_if_generation(gen1, ClipboardContent::Paste(gen2)),
        RestoreDecision::NothingPending
    );

    // When gen2 is due and clipboard carries gen2, restores ORIGINAL snapshot.
    assert_eq!(
        sm.take_due_restore(
            t0 + Duration::from_millis(310),
            ClipboardContent::Paste(gen2)
        ),
        Some(RestoreDecision::Restore(orig.clone()))
    );
    assert_eq!(
        sm.take_due_restore(
            t0 + Duration::from_millis(400),
            ClipboardContent::Paste(gen2)
        ),
        None
    );

    // User copies something in between -> generation format absent -> restore MUST be skipped!
    assert_eq!(
        sm.decide_snapshot(ClipboardContent::Other, true),
        SnapshotAction::CaptureFresh
    );
    let _gen3 = sm.record_write(Some(orig.clone()), 11, true, t0, delay);
    assert_eq!(
        sm.take_due_restore(t0 + delay, ClipboardContent::Other),
        Some(RestoreDecision::SkipUserChanged)
    );
    assert!(sm.preserved_snapshot.is_none());

    // User copied between rapid dictation #1 and #2 -> must capture FRESH, not reuse stale snapshot!
    let _gen4 = sm.record_write(Some(orig.clone()), 20, true, t0, delay);
    assert_eq!(
        sm.decide_snapshot(ClipboardContent::Other, true),
        SnapshotAction::CaptureFresh
    );

    // Clipboard-only or restore=false delivery drops pending restore.
    assert_eq!(
        sm.decide_snapshot(ClipboardContent::Paste(_gen4), false),
        SnapshotAction::DropPreserved
    );
    let _gen5 = sm.record_write(None, 22, false, t0, delay);
    assert!(sm.pending.is_none());
    assert!(sm.preserved_snapshot.is_none());

    // Immediate restore on SendInput failure honors generation guard.
    let gen6 = sm.record_write(Some(orig.clone()), 30, true, t0, delay);
    assert_eq!(
        sm.take_restore_if_generation(gen6, ClipboardContent::Other),
        RestoreDecision::SkipUserChanged
    );

    let gen7 = sm.record_write(Some(orig.clone()), 40, true, t0, delay);
    assert_eq!(
        sm.take_restore_if_generation(gen7, ClipboardContent::Paste(gen7)),
        RestoreDecision::Restore(orig)
    );

    // Uncaptured non-empty clipboard skips restore rather than wiping dictated text.
    let gen8 = sm.record_write(Some(ClipboardSnapshot::uncaptured()), 50, true, t0, delay);
    assert_eq!(
        sm.take_due_restore(t0 + delay, ClipboardContent::Paste(gen8)),
        Some(RestoreDecision::SkipUncaptured)
    );

    // Truly empty clipboard still restores to empty.
    let gen9 = sm.record_write(Some(ClipboardSnapshot::empty()), 60, true, t0, delay);
    assert_eq!(
        sm.take_due_restore(t0 + delay, ClipboardContent::Paste(gen9)),
        Some(RestoreDecision::Restore(ClipboardSnapshot::empty()))
    );
}

#[test]
fn private_pasteboard_paths_prevent_traversal_reserved_names_and_case_collisions() {
    let base = Path::new("/tmp/onset-test-base");
    assert_eq!(private_pasteboard_path(base, ""), None);
    assert_eq!(private_pasteboard_path(base, "   "), None);

    let dir = base.join("onset-pasteboards");
    for nasty in [
        "../../etc/passwd",
        "..\\..\\Windows\\System32",
        "CON",
        "NUL",
        "COM1",
        "a/b/c:d*e?f",
        &"x".repeat(400),
    ] {
        let p = private_pasteboard_path(base, nasty).expect("non-empty name produces path");
        assert_eq!(p.parent(), Some(dir.as_path()), "escaped dir for {nasty:?}");
        let file = p.file_name().unwrap().to_str().unwrap();
        assert!(file.len() <= 96, "filename too long: {file}");
        assert!(!file.contains(".."));
        assert!(!file.eq_ignore_ascii_case("con"));
        assert!(!file.eq_ignore_ascii_case("nul"));
        assert!(!file.eq_ignore_ascii_case("com1"));
    }

    // Deterministic & case-sensitive hash prevents NTFS/APFS collisions.
    let p_upper = private_pasteboard_path(base, "BoardA").unwrap();
    let p_lower = private_pasteboard_path(base, "boarda").unwrap();
    assert_ne!(p_upper, p_lower);
    assert_eq!(p_upper, private_pasteboard_path(base, "BoardA").unwrap());

    // paste_at_cursor always uses the system clipboard even when INFLECT_PASTEBOARD is set.
    assert_eq!(
        resolve_pasteboard_target(base, Some("app.onset.check.1"), true),
        PasteboardTarget::SystemClipboard
    );
    assert_eq!(
        resolve_pasteboard_target(base, Some("app.onset.check.1"), false),
        PasteboardTarget::PrivateFile(private_pasteboard_path(base, "app.onset.check.1").unwrap())
    );
    assert_eq!(
        resolve_pasteboard_target(base, None, false),
        PasteboardTarget::SystemClipboard
    );
    assert_eq!(
        resolve_pasteboard_target(base, Some("   "), false),
        PasteboardTarget::SystemClipboard
    );
}

#[test]
fn private_pasteboard_file_round_trips_and_overwrites_cleanly() {
    let temp = std::env::temp_dir().join(format!(
        "onset-pb-unit-{}-{}",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    let path = private_pasteboard_path(&temp, "app.onset.check.roundtrip").unwrap();

    assert_eq!(read_private_pasteboard(&path).unwrap(), None);
    write_private_pasteboard(&path, "first dictation 🦀").unwrap();
    assert_eq!(
        read_private_pasteboard(&path).unwrap().as_deref(),
        Some("first dictation 🦀")
    );
    write_private_pasteboard(&path, "second dictation").unwrap();
    assert_eq!(
        read_private_pasteboard(&path).unwrap().as_deref(),
        Some("second dictation")
    );

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn delivery_write_options_exclude_paste_from_history_and_keep_copied_in_history() {
    let paste_restore = PasteBehavior {
        paste_at_cursor: true,
        restore_clipboard: true,
    };
    let paste_no_restore = PasteBehavior {
        paste_at_cursor: true,
        restore_clipboard: false,
    };
    let copy_only = PasteBehavior {
        paste_at_cursor: false,
        restore_clipboard: false,
    };

    assert_eq!(
        write_options_for_delivery(&paste_restore),
        WriteOptions {
            exclude_from_history: true,
            paste_generation: None,
        }
    );
    assert_eq!(
        write_options_for_delivery(&paste_no_restore),
        WriteOptions {
            exclude_from_history: true,
            paste_generation: None,
        }
    );
    assert_eq!(
        write_options_for_delivery(&copy_only),
        WriteOptions {
            exclude_from_history: false,
            paste_generation: None,
        }
    );
    assert_eq!(
        outcome_for_behavior(&paste_restore),
        DeliveryOutcome::Pasted
    );
    assert_eq!(
        outcome_for_behavior(&copy_only),
        DeliveryOutcome::CopiedToClipboard
    );
}

#[test]
fn paste_generation_marker_round_trips_ignores_padding_and_isolates_pids() {
    let encoded = encode_paste_generation(4242, 7);
    assert_eq!(decode_paste_generation(&encoded, 4242), Some(7));
    assert_eq!(decode_paste_generation(&encoded, 9999), None);

    // GlobalSize may pad past 16 bytes.
    let mut padded = encoded.to_vec();
    padded.extend_from_slice(&[0xCC; 16]);
    assert_eq!(decode_paste_generation(&padded, 4242), Some(7));

    // Zero generation, truncated buffer, or corrupted magic rejected.
    assert_eq!(
        decode_paste_generation(&encode_paste_generation(4242, 0), 4242),
        None
    );
    assert_eq!(decode_paste_generation(&encoded[..15], 4242), None);
    let mut bad_magic = encoded;
    bad_magic[0] = b'X';
    assert_eq!(decode_paste_generation(&bad_magic, 4242), None);
}

#[test]
fn snapshot_caps_allow_4k_screenshot_captures_other_registered_formats_and_preserves_original_order()
 {
    assert_eq!(MAX_FORMAT_BYTES, 64 * 1024 * 1024);
    assert_eq!(MAX_SNAPSHOT_BYTES, 64 * 1024 * 1024);

    // Source app wrote HTML first, then third-party Excel Biff12, then plain Unicode text.
    let enumerated = vec![
        EnumeratedFormat {
            id: 0xC300,
            name: Some("HTML Format".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC301,
            name: Some("Biff12".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC302,
            name: Some("ThirdParty.Custom.Bin".to_owned()),
        },
        EnumeratedFormat {
            id: CF_UNICODETEXT,
            name: None,
        },
        EnumeratedFormat {
            id: 0xC303,
            name: Some("DataObject".to_owned()),
        },
        EnumeratedFormat {
            id: 0xC304,
            name: Some("Ole Private Data".to_owned()),
        },
    ];

    // Capture order prioritizes text before HTML before other registered formats.
    let planned_ids: Vec<u32> = plan_snapshot_formats(&enumerated)
        .into_iter()
        .map(|f| f.id)
        .collect();
    assert_eq!(planned_ids, vec![CF_UNICODETEXT, 0xC300, 0xC301, 0xC302]);

    // Captured snapshot restores formats in the source app's original write order.
    let snap = capture_snapshot_with(&enumerated, CaptureBudget::default(), |fmt| {
        FormatRead::Data {
            data: vec![fmt.id as u8; 8],
            elapsed: Duration::from_millis(1),
        }
    });
    assert_eq!(snap.completeness, SnapshotCompleteness::Complete);
    assert!(snap.should_restore());
    let restored_ids: Vec<u32> = snap.formats.iter().map(|f| f.id).collect();
    assert_eq!(restored_ids, vec![0xC300, 0xC301, 0xC302, CF_UNICODETEXT]);
}

#[test]
fn snapshot_distinguishes_empty_clipboard_from_uncaptured_content() {
    // Truly empty clipboard -> EmptyClipboard -> should_restore is true.
    let empty_snap = capture_snapshot_with(&[], CaptureBudget::default(), |_| {
        panic!("must not read any format on empty clipboard")
    });
    assert_eq!(
        empty_snap.completeness,
        SnapshotCompleteness::EmptyClipboard
    );
    assert!(!empty_snap.truncated);
    assert!(empty_snap.should_restore());

    // Non-empty clipboard with only non-HGLOBAL CF_BITMAP -> Uncaptured -> should_restore is false.
    let bitmap_only = capture_snapshot_with(
        &[EnumeratedFormat {
            id: CF_BITMAP,
            name: None,
        }],
        CaptureBudget::default(),
        |_| panic!("must not read CF_BITMAP"),
    );
    assert_eq!(bitmap_only.completeness, SnapshotCompleteness::Uncaptured);
    assert!(bitmap_only.truncated);
    assert!(!bitmap_only.should_restore());

    // Non-empty clipboard whose only format exceeds cap -> Uncaptured -> should_restore is false.
    let oversized_only = capture_snapshot_with(
        &[EnumeratedFormat {
            id: CF_DIBV5,
            name: None,
        }],
        CaptureBudget::default(),
        |_| FormatRead::TooLarge {
            elapsed: Duration::from_millis(1),
        },
    );
    assert_eq!(
        oversized_only.completeness,
        SnapshotCompleteness::Uncaptured
    );
    assert!(oversized_only.truncated);
    assert!(!oversized_only.should_restore());

    // Enumeration failure helper -> Uncaptured -> should_restore is false.
    let failed_enum = ClipboardSnapshot::uncaptured();
    assert_eq!(failed_enum.completeness, SnapshotCompleteness::Uncaptured);
    assert!(!failed_enum.should_restore());
}

#[test]
fn capture_budget_zero_reads_nothing_and_stops_immediately_after_slow_read() {
    let enumerated = vec![
        EnumeratedFormat {
            id: CF_UNICODETEXT,
            name: None,
        },
        EnumeratedFormat {
            id: 0xC400,
            name: Some("HTML Format".to_owned()),
        },
    ];

    let mut read_count = 0usize;
    let zero_budget = CaptureBudget {
        max_format_bytes: 1024,
        max_total_bytes: 1024,
        max_elapsed: Duration::ZERO,
    };
    let snap = capture_snapshot_with(&enumerated, zero_budget, |_| {
        read_count += 1;
        FormatRead::Data {
            data: vec![1; 4],
            elapsed: Duration::from_millis(1),
        }
    });
    assert_eq!(read_count, 0);
    assert!(snap.truncated);
    assert_eq!(snap.completeness, SnapshotCompleteness::Uncaptured);

    // Already over budget after enumeration -> reads nothing.
    let mut after_enum_reads = 0usize;
    let after_enum = capture_snapshot_with_elapsed(
        &enumerated,
        Duration::from_millis(35),
        CaptureBudget::default(),
        |_| {
            after_enum_reads += 1;
            FormatRead::Data {
                data: vec![1; 4],
                elapsed: Duration::from_millis(1),
            }
        },
    );
    assert_eq!(after_enum_reads, 0);
    assert_eq!(after_enum.completeness, SnapshotCompleteness::Uncaptured);

    // Slow Unavailable read on first format stops immediately without reading second format.
    let mut visited = Vec::new();
    let slow_unavailable = capture_snapshot_with(&enumerated, CaptureBudget::default(), |fmt| {
        visited.push(fmt.id);
        FormatRead::Unavailable {
            elapsed: Duration::from_millis(40),
        }
    });
    assert_eq!(visited, vec![CF_UNICODETEXT]);
    assert!(slow_unavailable.truncated);
    assert_eq!(
        slow_unavailable.completeness,
        SnapshotCompleteness::Uncaptured
    );
}

#[test]
fn restore_state_machine_backoff_and_give_up_decisions() {
    let mut sm = RestoreStateMachine::default();
    let t0 = Instant::now();
    let retry_cfg = RestoreRetryConfig {
        initial_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(50),
        give_up_window: Duration::from_millis(100),
    };
    let snap = ClipboardSnapshot {
        formats: vec![CapturedFormat {
            id: CF_UNICODETEXT,
            name: None,
            data: encode_utf16_clipboard("keep").unwrap(),
        }],
        truncated: false,
        completeness: SnapshotCompleteness::Complete,
    };

    let gen1 = sm.next_generation();
    sm.record_in_flight(gen1, Some(snap.clone()), 1, true);
    assert_eq!(sm.next_worker_step(t0), WorkerStep::WaitIndefinite);

    assert!(sm.schedule_restore(
        gen1,
        t0,
        Duration::from_millis(250),
        retry_cfg.give_up_window
    ));
    assert_eq!(
        sm.next_worker_step(t0 + Duration::from_millis(100)),
        WorkerStep::Wait(Duration::from_millis(150))
    );
    assert_eq!(
        sm.next_worker_step(t0 + Duration::from_millis(250)),
        WorkerStep::AttemptRestore { generation: gen1 }
    );

    // Busy at due_at (t0+250ms) -> retry after 20ms, snapshot preserved.
    assert_eq!(
        sm.on_restore_busy(gen1, t0 + Duration::from_millis(250), retry_cfg),
        BusyRestoreAction::RetryAfter(Duration::from_millis(20))
    );
    assert!(sm.preserved_snapshot.is_some());

    // Busy again at t0+270ms -> retry after 40ms.
    assert_eq!(
        sm.on_restore_busy(gen1, t0 + Duration::from_millis(270), retry_cfg),
        BusyRestoreAction::RetryAfter(Duration::from_millis(40))
    );

    // Busy again at t0+310ms -> capped to remaining 40ms until give_up_at (t0+350ms).
    assert_eq!(
        sm.on_restore_busy(gen1, t0 + Duration::from_millis(310), retry_cfg),
        BusyRestoreAction::RetryAfter(Duration::from_millis(40))
    );

    // Busy at t0+350ms (>= give_up_at) -> gives up and clears pending + snapshot.
    assert_eq!(
        sm.on_restore_busy(gen1, t0 + Duration::from_millis(350), retry_cfg),
        BusyRestoreAction::GaveUp
    );
    assert!(sm.pending.is_none());
    assert!(sm.preserved_snapshot.is_none());
    assert_eq!(
        sm.next_worker_step(t0 + Duration::from_millis(350)),
        WorkerStep::Exit
    );
}

#[derive(Default)]
struct FakeWorkerClipboard {
    busy_opens_remaining: AtomicUsize,
    always_busy: AtomicBool,
    fail_spawn: AtomicBool,
    fail_restore_attempts: AtomicUsize,
    open_attempts: AtomicUsize,
    clipboard_generation: Mutex<Option<u64>>,
    emptied: AtomicBool,
    restored: Mutex<Vec<ClipboardSnapshot>>,
}

impl FakeWorkerClipboard {
    fn content(&self) -> ClipboardContent {
        match *self.clipboard_generation.lock().unwrap() {
            Some(generation) => ClipboardContent::Paste(generation),
            None if self.emptied.load(Ordering::Acquire) => ClipboardContent::Empty,
            None => ClipboardContent::Other,
        }
    }
}

#[derive(Clone)]
struct FakeWorkerOps(Arc<FakeWorkerClipboard>);

impl RestoreWorkerOps for FakeWorkerOps {
    fn try_with_clipboard(
        &self,
        f: impl FnOnce(ClipboardContent, &mut dyn FnMut(&ClipboardSnapshot) -> inflect_core::Result<()>),
    ) -> ClipboardOpenOutcome {
        self.0.open_attempts.fetch_add(1, Ordering::AcqRel);
        if self.0.always_busy.load(Ordering::Acquire) {
            return ClipboardOpenOutcome::Busy;
        }
        let prev = self.0.busy_opens_remaining.load(Ordering::Acquire);
        if prev > 0
            && self
                .0
                .busy_opens_remaining
                .compare_exchange(prev, prev - 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return ClipboardOpenOutcome::Busy;
        }
        let content = self.0.content();
        let mut apply = |snap: &ClipboardSnapshot| {
            let rem = self.0.fail_restore_attempts.load(Ordering::Acquire);
            if rem > 0
                && self
                    .0
                    .fail_restore_attempts
                    .compare_exchange(rem, rem - 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                // As Windows does: emptied, and then nothing could be put on it.
                *self.0.clipboard_generation.lock().unwrap() = None;
                self.0.emptied.store(true, Ordering::Release);
                return Err(InflectError::Deliver(
                    "simulated restore failure".to_owned(),
                ));
            }
            *self.0.clipboard_generation.lock().unwrap() = None;
            self.0.restored.lock().unwrap().push(snap.clone());
            Ok(())
        };
        f(content, &mut apply);
        ClipboardOpenOutcome::Opened
    }

    fn spawn_worker(&self, task: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if self.0.fail_spawn.load(Ordering::Acquire) {
            return Err(std::io::Error::other("simulated thread spawn failure"));
        }
        std::thread::Builder::new()
            .name("test-cb-restore".to_owned())
            .spawn(task)
            .map(|_| ())
    }
}

fn sample_snapshot(text: &str) -> ClipboardSnapshot {
    ClipboardSnapshot {
        formats: vec![CapturedFormat {
            id: CF_UNICODETEXT,
            name: None,
            data: encode_utf16_clipboard(text).unwrap(),
        }],
        truncated: false,
        completeness: SnapshotCompleteness::Complete,
    }
}

#[test]
fn restore_worker_retries_busy_clipboard_gives_up_handles_spawn_failure_two_dictations_and_user_copy()
 {
    let fast_retry = RestoreRetryConfig {
        initial_backoff: Duration::from_millis(5),
        max_backoff: Duration::from_millis(10),
        // Longer than a busy machine may pause this test. Case 2 has a short one of its own.
        give_up_window: Duration::from_secs(10),
    };

    // 1. Busy at the deadline (3 busy opens) -> retries and restores original snapshot on 4th open.
    let shared = Arc::new(FakeWorkerClipboard::default());
    shared.busy_opens_remaining.store(3, Ordering::Release);
    let coord = Arc::new(RestoreCoordinator::with_retry_config(
        FakeWorkerOps(Arc::clone(&shared)),
        fast_retry,
    ));
    let orig = sample_snapshot("original-busy");
    {
        let mut st = coord.state.lock().unwrap();
        let gen1 = st.next_generation();
        *shared.clipboard_generation.lock().unwrap() = Some(gen1);
        st.record_in_flight(gen1, Some(orig.clone()), 10, true);
        st.schedule_restore(
            gen1,
            Instant::now(),
            Duration::from_millis(10),
            fast_retry.give_up_window,
        );
    }
    coord.arm_worker();
    coord.wait_idle();
    assert!(shared.open_attempts.load(Ordering::Acquire) >= 4);
    assert_eq!(*shared.restored.lock().unwrap(), vec![orig]);

    // 2. Always busy past give-up deadline -> gives up cleanly and wakes wait_idle.
    let always_busy = Arc::new(FakeWorkerClipboard::default());
    always_busy.always_busy.store(true, Ordering::Release);
    let busy_coord = Arc::new(RestoreCoordinator::with_retry_config(
        FakeWorkerOps(Arc::clone(&always_busy)),
        RestoreRetryConfig {
            initial_backoff: Duration::from_millis(5),
            max_backoff: Duration::from_millis(10),
            give_up_window: Duration::from_millis(300),
        },
    ));
    {
        let mut st = busy_coord.state.lock().unwrap();
        let gen1 = st.next_generation();
        *always_busy.clipboard_generation.lock().unwrap() = Some(gen1);
        st.record_in_flight(gen1, Some(sample_snapshot("lost-to-busy")), 10, true);
        st.schedule_restore(
            gen1,
            Instant::now(),
            Duration::from_millis(5),
            Duration::from_millis(300),
        );
    }
    busy_coord.arm_worker();
    busy_coord.wait_idle();
    assert!(always_busy.open_attempts.load(Ordering::Acquire) >= 2);
    assert!(always_busy.restored.lock().unwrap().is_empty());
    assert!(busy_coord.state.lock().unwrap().pending.is_none());

    // 3. Thread start failure -> clears pending restore and wakes wait_idle without hanging.
    let spawn_fail = Arc::new(FakeWorkerClipboard::default());
    spawn_fail.fail_spawn.store(true, Ordering::Release);
    let fail_coord = Arc::new(RestoreCoordinator::with_retry_config(
        FakeWorkerOps(Arc::clone(&spawn_fail)),
        fast_retry,
    ));
    {
        let mut st = fail_coord.state.lock().unwrap();
        let gen1 = st.next_generation();
        *spawn_fail.clipboard_generation.lock().unwrap() = Some(gen1);
        st.record_in_flight(gen1, Some(sample_snapshot("spawn-fail")), 10, true);
        st.schedule_restore(
            gen1,
            Instant::now(),
            Duration::from_millis(10),
            fast_retry.give_up_window,
        );
    }
    fail_coord.arm_worker();
    fail_coord.wait_idle();
    assert!(fail_coord.state.lock().unwrap().pending.is_none());
    assert!(
        fail_coord
            .state
            .lock()
            .unwrap()
            .preserved_snapshot
            .is_none()
    );

    // 4. Two dictations in a row -> second reuses original snapshot and pushes deadline out.
    let rapid = Arc::new(FakeWorkerClipboard::default());
    let rapid_coord = Arc::new(RestoreCoordinator::with_retry_config(
        FakeWorkerOps(Arc::clone(&rapid)),
        fast_retry,
    ));
    let rapid_orig = sample_snapshot("rapid-original");
    {
        let mut st = rapid_coord.state.lock().unwrap();
        let gen1 = st.next_generation();
        *rapid.clipboard_generation.lock().unwrap() = Some(gen1);
        st.record_in_flight(gen1, Some(rapid_orig.clone()), 10, true);
        st.schedule_restore(
            gen1,
            Instant::now(),
            // Not due before the second one takes its place, however slow this machine is.
            Duration::from_secs(60),
            fast_retry.give_up_window,
        );
    }
    rapid_coord.arm_worker();
    {
        let mut st = rapid_coord.state.lock().unwrap();
        assert_eq!(
            st.decide_snapshot(rapid.content(), true),
            SnapshotAction::ReusePreserved
        );
        let gen2 = st.next_generation();
        *rapid.clipboard_generation.lock().unwrap() = Some(gen2);
        st.record_in_flight(gen2, None, 11, true);
        st.schedule_restore(
            gen2,
            Instant::now(),
            Duration::from_millis(20),
            fast_retry.give_up_window,
        );
    }
    rapid_coord.arm_worker();
    rapid_coord.wait_idle();
    assert_eq!(*rapid.restored.lock().unwrap(), vec![rapid_orig]);

    // 5. User copy during delay -> generation marker cleared -> worker skips restore.
    let user_copy = Arc::new(FakeWorkerClipboard::default());
    let user_coord = Arc::new(RestoreCoordinator::with_retry_config(
        FakeWorkerOps(Arc::clone(&user_copy)),
        fast_retry,
    ));
    {
        let mut st = user_coord.state.lock().unwrap();
        let gen1 = st.next_generation();
        *user_copy.clipboard_generation.lock().unwrap() = Some(gen1);
        st.record_in_flight(gen1, Some(sample_snapshot("old-before-user")), 10, true);
        st.schedule_restore(
            gen1,
            Instant::now(),
            Duration::from_millis(25),
            fast_retry.give_up_window,
        );
    }
    // The copy is made before the worker starts, so that it cannot come too late.
    *user_copy.clipboard_generation.lock().unwrap() = None;
    user_coord.arm_worker();
    user_coord.wait_idle();
    assert!(user_copy.restored.lock().unwrap().is_empty());

    // 6. Transient restore write failure -> retries on backoff and succeeds.
    let retry_write = Arc::new(FakeWorkerClipboard::default());
    retry_write
        .fail_restore_attempts
        .store(1, Ordering::Release);
    let rw_coord = Arc::new(RestoreCoordinator::with_retry_config(
        FakeWorkerOps(Arc::clone(&retry_write)),
        fast_retry,
    ));
    let rw_orig = sample_snapshot("retry-write-orig");
    {
        let mut st = rw_coord.state.lock().unwrap();
        let gen1 = st.next_generation();
        *retry_write.clipboard_generation.lock().unwrap() = Some(gen1);
        st.record_in_flight(gen1, Some(rw_orig.clone()), 10, true);
        st.schedule_restore(
            gen1,
            Instant::now(),
            Duration::from_millis(5),
            fast_retry.give_up_window,
        );
    }
    rw_coord.arm_worker();
    rw_coord.wait_idle();
    assert_eq!(*retry_write.restored.lock().unwrap(), vec![rw_orig]);

    // 7. A restore that failed does not go over what the user copied since.
    let mut st = RestoreStateMachine::default();
    let now = Instant::now();
    let gen1 = st.next_generation();
    st.record_in_flight(gen1, Some(sample_snapshot("old")), 10, true);
    st.schedule_restore(gen1, now, Duration::ZERO, fast_retry.give_up_window);
    let (pending, old) = st
        .take_due_for_worker(gen1, now, ClipboardContent::Paste(gen1))
        .unwrap();
    st.requeue_failed_restore(pending, old, now, fast_retry);
    let later = now + Duration::from_secs(1);
    assert_eq!(
        st.take_due_for_worker(gen1, later, ClipboardContent::Other),
        None
    );
}

#[test]
fn soundness_helpers_do_not_cache_zero_format_id_vet_hglobal_formats_and_trim_padding() {
    // Zero format ID must never be cached; first non-zero ID is cached.
    let slot = AtomicU32::new(0);
    let mut calls = 0u32;
    assert_eq!(
        resolve_cached_format_id(&slot, || {
            calls += 1;
            0
        }),
        0
    );
    assert_eq!(slot.load(Ordering::Relaxed), 0);
    assert_eq!(
        resolve_cached_format_id(&slot, || {
            calls += 1;
            0xC123
        }),
        0xC123
    );
    assert_eq!(
        resolve_cached_format_id(&slot, || {
            calls += 1;
            0xC999
        }),
        0xC123
    );
    assert_eq!(calls, 2);

    // HGLOBAL format allowlist accepts standard HGLOBAL + registered formats, rejects GDI/private/0.
    for allowed in [
        CF_TEXT,
        CF_OEMTEXT,
        CF_UNICODETEXT,
        CF_LOCALE,
        CF_HDROP,
        CF_DIB,
        CF_DIBV5,
        0xC000,
        0xC456,
        0xFFFF,
    ] {
        assert!(
            is_hglobal_clipboard_format(allowed),
            "expected {allowed:#x} to be HGLOBAL-backed"
        );
    }
    for rejected in [
        0,
        CF_BITMAP,
        CF_METAFILEPICT,
        CF_PALETTE,
        CF_ENHMETAFILE,
        CF_OWNERDISPLAY,
        CF_DSPTEXT,
        CF_DSPBITMAP,
        CF_PRIVATEFIRST,
        CF_GDIOBJFIRST,
        0x1_0000,
    ] {
        assert!(
            !is_hglobal_clipboard_format(rejected),
            "expected {rejected:#x} to be rejected as non-HGLOBAL"
        );
    }

    // Trailing GlobalSize padding past NUL / LCID is trimmed for text/locale, preserved for binary.
    let mut utf16 = encode_utf16_clipboard("hi").unwrap();
    let expected_utf16 = utf16.clone();
    utf16.extend_from_slice(&[0xCC, 0xCC, 0xDD, 0xEE]);
    assert_eq!(
        trim_captured_format_bytes(CF_UNICODETEXT, utf16),
        expected_utf16
    );
    assert_eq!(
        trim_captured_format_bytes(CF_TEXT, vec![b'a', b'b', 0, 0xCC, 0xDD]),
        vec![b'a', b'b', 0]
    );
    assert_eq!(
        trim_captured_format_bytes(CF_LOCALE, vec![0x09, 0x04, 0x00, 0x00, 0xAA, 0xBB]),
        vec![0x09, 0x04, 0x00, 0x00]
    );
    assert_eq!(
        trim_captured_format_bytes(0xC500, vec![0, 1, 2, 0, 3]),
        vec![0, 1, 2, 0, 3]
    );
}
