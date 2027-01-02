//! A window with invented words in it, for pictures.

use inflect_core::{
    AppContext, HistoryEntry, HistoryId, HistoryStatus, HotkeyBinding, InstalledModel, Mode,
    ModeId, ModeKind, ModelId, ModelSpec, Modifier, NotPastedReason, PolishBackend, Rewrite,
    RewriteOutcome, Settings, Timings, VocabEntry, VocabId, VocabSource,
};
use inflect_windows::model_setup::{ModelState, ModelStates};
use inflect_windows::settings_menu::{ListChoice, MenuLists};
use inflect_windows::ui::Clock;
use inflect_windows::ui::canvas::Picture;
use inflect_windows::ui::host::{HostState, Tone};
use inflect_windows::ui::model::{Model, Past};
use inflect_windows::update_model::UpdateState;

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;
const TODAY: u64 = 20_000 * DAY;

/// Counts in UTC and writes times as `10:42 AM`.
pub struct SampleClock;

impl Clock for SampleClock {
    fn day(&self, epoch_ms: u64) -> i64 {
        (epoch_ms / DAY) as i64
    }

    fn today(&self) -> i64 {
        self.day(TODAY)
    }

    fn time(&self, epoch_ms: u64) -> String {
        let minutes = epoch_ms % DAY / MINUTE;
        let (hour, minute) = (minutes / 60, minutes % 60);
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
    }

    fn date(&self, _: u64) -> String {
        "Friday, 3 October".to_owned()
    }
}

fn entry(at: u64, app: (&str, &str), mode: ModeId, words: &str) -> HistoryEntry {
    HistoryEntry {
        id: HistoryId::new(format!("sample-{at}")),
        created_at: at,
        raw_text: words.to_lowercase().replace([',', '.'], ""),
        final_text: words.to_owned(),
        mode,
        model: ModelId::new("sample"),
        app: Some(AppContext {
            bundle_id: Some(app.0.to_owned()),
            app_name: app.1.to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }),
        audio_ms: 4000,
        timings: Timings::default(),
        status: HistoryStatus::Delivered,
        sensitive: false,
        blocked_by: None,
        style: None,
        rewrite: None,
        made: None,
    }
}

pub fn sample_model() -> Model {
    let mut settings = Settings {
        // The one Windows starts with. The default is that of the system these are drawn on.
        hotkey: HotkeyBinding::modifier_only(Modifier::RightControl),
        ..Settings::default()
    };
    settings.modes.push(Mode {
        id: ModeId::new("meeting"),
        name: "Meeting notes".to_owned(),
        kind: ModeKind::Custom {
            instructions: "List the decisions and owners.".to_owned(),
        },
        polish: PolishBackend::Rules,
    });
    let host = HostState {
        status: "Ready".to_owned(),
        tone: Tone::Ready,
        hint: Some("Hold Right Ctrl to dictate".to_owned()),
        notice: None,
        settings,
        editable: true,
        dictating: false,
        start_at_sign_in: true,
        update: UpdateState::UpToDate,
        models: ModelStates {
            speech: ModelState::Installed,
            rewrite: ModelState::Installed,
            ..ModelStates::default()
        },
        speaker: inflect_windows::model_setup::SpeakerDownload::None,
    };
    let mut model = Model::new(host);
    let at = |days_ago: u64, hour: u64, minute: u64| {
        TODAY - days_ago * DAY + (hour * 60 + minute) * MINUTE
    };
    let (notes, chat) = (("notepad.exe", "Notepad"), ("chat.exe", "Chat"));
    let (terminal, mail) = (
        ("windowsterminal.exe", "Windows Terminal"),
        ("mail.exe", "Mail"),
    );
    let mut first = entry(
        at(0, 10, 42),
        notes,
        ModeId::clean(),
        "Move the launch checklist into the shared folder, and ask Dana to review the last two \
         items before Thursday.",
    );
    first.raw_text = "um move the launch checklist into the shared folder and uh ask dana to \
                      review the last two items before wednesday no thursday"
        .to_owned();
    first.rewrite = Some(Rewrite::here(RewriteOutcome::Used));
    let mut lost = entry(
        at(1, 17, 24),
        mail,
        ModeId::professional(),
        "Thanks for the proposal. I will send my edits by Friday afternoon.",
    );
    lost.status = HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed);
    let mut hidden = entry(at(1, 16, 10), notes, ModeId::clean(), "Not shown");
    hidden.sensitive = true;
    model.entries = vec![
        first,
        entry(
            at(0, 10, 18),
            chat,
            ModeId::new("casual"),
            "could we meet at two instead?",
        ),
        entry(
            at(0, 9, 53),
            terminal,
            ModeId::prompt(),
            "Find why the export takes 40 seconds. Fix the slowest step first, then add a test.",
        ),
        lost,
        hidden,
        entry(
            at(3, 8, 5),
            notes,
            ModeId::clean(),
            "Pick up coffee on the way home.",
        ),
    ];
    model.past = Past::Read;
    model.lists = MenuLists {
        microphones: Some(Some(vec![ListChoice {
            id: "mic".to_owned(),
            name: "Desk microphone".to_owned(),
        }])),
        speech_models: Some(Some(Vec::new())),
    };
    for (app, color) in [
        (notes, [0xE8, 0xC4, 0x4A]),
        (chat, [0x4F, 0xB8, 0x6B]),
        (terminal, [0x5A, 0x5E, 0x66]),
        (mail, [0x3E, 0x82, 0xE0]),
    ] {
        model
            .app_icons
            .insert(app.0.to_owned(), Some(plain_icon(color)));
    }
    model.words = [
        ("NoteSector", &["note secret", "note sektor"][..], true),
        ("Hugging Face", &["hugging phase"], false),
        ("Dayna", &["Dana", "Donna"], true),
        ("Kubernetes", &[], false),
    ]
    .into_iter()
    .map(|(term, heard, learned)| VocabEntry {
        id: VocabId::new(term),
        term: term.to_owned(),
        heard_as: heard.iter().map(|it| (*it).to_owned()).collect(),
        source: if learned {
            VocabSource::Learned
        } else {
            VocabSource::Manual
        },
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    })
    .collect();
    model.words_read = Past::Read;
    model.installed = Some(
        model
            .catalog
            .iter()
            .filter(|it| it.recommended)
            .map(installed)
            .collect(),
    );
    model
}

/// `spec`, downloaded.
pub fn installed(spec: &ModelSpec) -> InstalledModel {
    InstalledModel {
        spec: spec.clone(),
        path: format!("{}.gguf", spec.id).into(),
        size_bytes: spec.size_bytes,
        sha256: None,
        installed_at: 0,
    }
}

/// A round-cornered square in one colour, in place of an app's icon.
fn plain_icon(color: [u8; 3]) -> Picture {
    const SIDE: u32 = 64;
    const MARGIN: f32 = 5.0;
    const CORNER: f32 = 13.0;
    let (middle, half) = (SIDE as f32 / 2.0, SIDE as f32 / 2.0 - MARGIN - CORNER);
    let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let past = |v: u32| ((v as f32 + 0.5 - middle).abs() - half).max(0.0);
            let cover = (CORNER + 0.5 - past(x).hypot(past(y))).clamp(0.0, 1.0);
            rgba.extend(color.map(|part| (f32::from(part) * cover).round() as u8));
            rgba.push((cover * 255.0).round() as u8);
        }
    }
    Picture {
        key: u64::from(u32::from_be_bytes([0, color[0], color[1], color[2]])),
        width: SIDE,
        height: SIDE,
        rgba: rgba.into(),
    }
}
