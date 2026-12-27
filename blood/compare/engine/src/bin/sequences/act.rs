//! What happens to the engine, one thing after another, made from a number.

use crate::stage::{Outcome, State, app, page, password_field};
use inflect_core::{
    CHATGPT_ID, DeliveryOutcome, HotkeyBinding, HotkeyEventKind, HotkeyTapCheck, InflectError,
    MemoryPressure, ModeId, ModelId, PermissionKind, PermissionState, PolishBackend,
    ProviderConfig, ProviderId, ProviderKind, ScreenText, SecretRef, Settings, find_provider_preset,
};

#[derive(Debug, Clone)]
pub enum Act {
    Key(HotkeyEventKind),
    /// The shortcut of Onset itself, as part of another one: it opens no microphone.
    TouchTalk(HotkeyEventKind),
    /// A question for the service that may answer.
    Ask(usize),
    /// Talks, for so many samples.
    Say { text: &'static str, samples: usize },
    Silence { samples: usize },
    /// The recognizer shows words before the key is up. `is_settled` after a pause.
    Show { is_settled: bool },
    MicLost,
    MicRefuses(bool),
    Loads(Outcome),
    Hears(Outcome),
    HearingIsSlow(bool),
    Writes(Outcome),
    WritingIsSlow(bool),
    WriterIsReady(bool),
    Pastes(usize),
    PastingIsSlow(bool),
    /// Another app comes to the front. `is_told`: the shell says so.
    App { which: usize, is_told: bool },
    Password { is_certain: bool },
    LookingIsSlow(bool),
    Cursor(Option<char>),
    Screen(bool),
    Right(PermissionKind, PermissionState),
    /// The computer slept: the shell looks after the shortcut.
    Wakes(usize),
    Memory(MemoryPressure),
    Setting(usize),
    Begin,
    End,
    Cancel,
    LoadModel,
    UnloadModels,
    SelectModel(usize),
    DeleteModel(usize),
    Learn(usize),
    Forget,
    DeleteEntry(usize),
    ClearHistory,
    Correct,
    Download(usize),
    CancelDownload(usize),
    PullingIsSlow(bool),
    Offline(bool),
    /// Nothing can be written to the disk, or it can again.
    DiskIsFull(bool),
    Polish(usize),
    StopIfNothingWaits,
    /// Long enough for the time limit of a rewrite.
    Wait,
}

pub const MODES: [&str; 5] = ["clean", "prompt", "professional", "casual", "verbatim"];
pub const MODELS: [&str; 3] = ["cohere-nano", "whisper-small", "nobody-has-it"];

const TEXTS: [&str; 16] = [
    "um send the report to the team on friday",
    "um hi sam thanks for the notes you know I read them all best regards robin",
    "we need three things first milk second bread and third um eggs",
    "the meeting is at nine no wait it is at ten",
    "open the file main dot rs and um rename the function to load settings",
    "I think that we should wait until the build is green and then you know ship it",
    "yes",
    "um",
    "call me back when you can um it is about the invoice from last week and the one before that",
    "scratch that let us start again with the second paragraph of the letter",
    "does this work question mark",
    "git commit dash m fix the test",
    "um you know what I mean",
    "write a function that takes a list of numbers and returns the largest um without a loop",
    "the notesector build is broken again and I do not know why",
    "new line then a second line",
];

/// The same numbers for the same seed.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % end as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

fn outcome(r: &mut Random) -> Outcome {
    match r.below(6) {
        0 => Outcome::Wrong,
        1 => Outcome::Fails,
        2 => Outcome::Dies,
        _ => Outcome::Good,
    }
}

fn speech(r: &mut Random, acts: &mut Vec<Act>) {
    acts.push(Act::Say { text: TEXTS[r.below(TEXTS.len())], samples: 3_200 + 1_600 * r.below(12) });
}

/// One dictation as people make it, now and then with something in between.
fn dictation(r: &mut Random, acts: &mut Vec<Act>) {
    let is_double = r.one_in(5);
    acts.push(Act::Key(HotkeyEventKind::Down));
    if is_double {
        acts.push(Act::Key(HotkeyEventKind::Up));
        acts.push(Act::Key(HotkeyEventKind::DoubleTap));
    }
    if !r.one_in(12) {
        speech(r, acts);
    }
    for _ in 0..r.below(4) {
        match r.below(8) {
            0..=2 => acts.push(Act::Show { is_settled: r.one_in(2) }),
            3 => speech(r, acts),
            4 => acts.push(Act::Silence { samples: 1_600 * (1 + r.below(6)) }),
            _ => acts.push(anything(r)),
        }
    }
    acts.push(match r.below(12) {
        0 => Act::Key(HotkeyEventKind::Cancel),
        1 => Act::MicLost,
        2 => Act::Cancel,
        3 => Act::End,
        _ if is_double => Act::Key(HotkeyEventKind::Down),
        _ => Act::Key(HotkeyEventKind::Up),
    });
    if is_double {
        acts.push(Act::Key(HotkeyEventKind::Up));
    }
}

/// Something said to Onset itself.
fn talk(r: &mut Random, acts: &mut Vec<Act>) {
    if r.one_in(5) {
        acts.push(Act::TouchTalk([HotkeyEventKind::Up, HotkeyEventKind::Cancel, HotkeyEventKind::Down][r.below(3)]));
        return;
    }
    acts.push(Act::Key(HotkeyEventKind::TalkDown));
    if !r.one_in(10) {
        speech(r, acts);
    }
    if r.one_in(3) {
        acts.push(if r.one_in(3) { Act::Show { is_settled: r.one_in(2) } } else { anything(r) });
    }
    acts.push(match r.below(10) {
        0 => Act::Key(HotkeyEventKind::Cancel),
        1 => Act::MicLost,
        2 => Act::Cancel,
        3 => Act::Key(HotkeyEventKind::Down),
        _ => Act::Key(HotkeyEventKind::Up),
    });
}

fn anything(r: &mut Random) -> Act {
    match r.below(68) {
        64 => Act::Key(HotkeyEventKind::TalkDown),
        65 => Act::Setting(26 + r.below(3)),
        66 | 67 => Act::Ask(r.below(TEXTS.len())),
        0..=2 => Act::Setting(r.below(SETTINGS)),
        3 | 4 => Act::Hears(outcome(r)),
        5 | 6 => Act::Writes(outcome(r)),
        7 => Act::Loads(outcome(r)),
        8..=10 => Act::HearingIsSlow(r.one_in(3)),
        11..=13 => Act::WritingIsSlow(r.one_in(2)),
        14 => Act::WriterIsReady(!r.one_in(3)),
        15 | 16 => Act::Pastes(r.below(8)),
        17 | 18 => Act::PastingIsSlow(r.one_in(3)),
        19..=23 => Act::App { which: r.below(6), is_told: !r.one_in(3) },
        24 => Act::Password { is_certain: r.one_in(2) },
        25 | 26 => Act::LookingIsSlow(r.one_in(3)),
        27 => Act::Cursor([None, Some('a'), Some('.'), Some(' ')][r.below(4)]),
        28 => Act::Screen(r.one_in(2)),
        29 => Act::Right(PermissionKind::Microphone, if r.one_in(3) { PermissionState::Denied } else { PermissionState::Granted }),
        30 | 31 => Act::Wakes(r.below(5)),
        32 => Act::Memory([MemoryPressure::Normal, MemoryPressure::Short, MemoryPressure::Critical][r.below(3)]),
        33 => Act::Begin,
        34 => Act::End,
        35 => Act::Cancel,
        36 => Act::LoadModel,
        37 => Act::UnloadModels,
        38 => Act::SelectModel(r.below(3)),
        39 => Act::DeleteModel(r.below(3)),
        40 | 41 => Act::Learn(r.below(3)),
        42 => Act::Forget,
        43 => Act::DeleteEntry(r.below(3)),
        44 => Act::ClearHistory,
        45 => Act::Correct,
        46 | 47 => Act::Download(r.below(3)),
        48 => Act::CancelDownload(r.below(3)),
        49 => Act::PullingIsSlow(r.one_in(2)),
        50 => Act::Offline(r.one_in(3)),
        51 | 52 => Act::DiskIsFull(r.one_in(2)),
        53 => Act::Polish(r.below(TEXTS.len())),
        54 => Act::StopIfNothingWaits,
        55 => Act::Wait,
        56 => Act::MicRefuses(r.one_in(3)),
        57 | 58 => Act::Key(HotkeyEventKind::PasteLast),
        59 => Act::Key([HotkeyEventKind::Down, HotkeyEventKind::Up, HotkeyEventKind::DoubleTap][r.below(3)]),
        60 => Act::Key(HotkeyEventKind::Cancel),
        61 => Act::Silence { samples: 1_600 },
        62 => Act::MicLost,
        _ => Act::Show { is_settled: true },
    }
}

pub fn script(seed: u64, steps: usize) -> Vec<Act> {
    let mut r = Random::new(seed);
    let mut acts = Vec::new();
    // A few things are set before the first dictation, so that each run is about something else.
    for _ in 0..r.below(6) {
        acts.push(Act::Setting(r.below(SETTINGS)));
    }
    // Half of them have a language model write, one in three with a service.
    if r.one_in(2) {
        acts.push(Act::Setting(2));
    }
    if r.one_in(3) {
        acts.extend([Act::Setting(18), Act::Setting(19), Act::Setting(20)]);
    }
    let talks = r.one_in(2);
    if talks {
        acts.extend([Act::Setting(26), Act::Setting(18), Act::Setting(28)]);
    }
    while acts.len() < steps {
        match r.below(6) {
            0 | 1 => acts.push(anything(&mut r)),
            2 | 3 if talks => talk(&mut r, &mut acts),
            _ => dictation(&mut r, &mut acts),
        }
    }
    acts
}

pub fn polished(which: usize) -> &'static str {
    TEXTS[which]
}

const SETTINGS: usize = 29;

/// Changes one setting.
pub fn change(settings: &mut Settings, which: usize) {
    let service = || ProviderId::new("service");
    match which {
        0..=4 => settings.mode = ModeId::new(MODES[which]),
        5 => settings.paste.paste_at_cursor = !settings.paste.paste_at_cursor,
        6 => settings.history.enabled = !settings.history.enabled,
        7 => settings.history.max_entries = if settings.history.max_entries.is_some() { None } else { Some(3) },
        8 => settings.history.retention_days = if settings.history.retention_days == Some(0) { Some(30) } else { Some(0) },
        9 => settings.hotkey = HotkeyBinding::parse(if settings.hotkey.key.is_some() { "RightOption" } else { "Option+Space" }).unwrap(),
        10 => settings.paste_last.enabled = !settings.paste_last.enabled,
        11 => settings.smart_formatting = !settings.smart_formatting,
        12 => settings.app_styles.enabled = !settings.app_styles.enabled,
        13 => settings.live_words = !settings.live_words,
        14 => settings.read_screen = !settings.read_screen,
        15 => settings.warm.unload_after_idle_secs = Some(0),
        16 => settings.warm.unload_after_idle_secs = None,
        17 => settings.llm_timeout_ms = if settings.llm_timeout_ms == 400 { 250 } else { 400 },
        18 => {
            // A service writes, and mends slips.
            let preset = find_provider_preset("openai").or_else(|| find_provider_preset(CHATGPT_ID)).unwrap();
            let mut config = preset.to_config(None, None);
            config.id = service();
            config.kind = ProviderKind::OpenAiCompatible {
                base_url: "https://service.example/v1".to_owned(),
                model: "a-model".to_owned(),
                key: Some(SecretRef::new("service")),
            };
            settings.providers.retain(|it: &ProviderConfig| it.id != service());
            settings.providers.push(config);
        }
        19 => {
            let there = settings.providers.iter().any(|it| it.id == service());
            settings.fix_slips = (there && settings.fix_slips.is_none()).then(service);
        }
        20 => {
            if settings.providers.iter().any(|it| it.id == service()) {
                for mode in &mut settings.modes {
                    if mode.id == ModeId::professional() {
                        mode.polish = PolishBackend::Llm(service());
                    }
                }
            }
        }
        21 => settings.sounds = !settings.sounds,
        22 => settings.spoken_language = if settings.spoken_language.is_some() { None } else { Some("nl".to_owned()) },
        23 => settings.mode_for_other_apps = if settings.mode_for_other_apps.is_some() { None } else { Some(ModeId::professional()) },
        24 => settings.speech_model = if settings.speech_model.is_some() { None } else { Some(ModelId::new("cohere-nano")) },
        26 => settings.helper.talk = !settings.helper.talk,
        27 => settings.helper.talk_shortcut = HotkeyBinding::parse(if settings.helper.talk_shortcut.key.is_some() { "RightCommand" } else { "F18" }).unwrap(),
        28 => {
            let there = settings.providers.iter().any(|it| it.id == service());
            settings.helper.answers = (there && settings.helper.answers.is_none()).then(service);
        }
        _ => settings.learn_from_edits = !settings.learn_from_edits,
    }
}

/// What an act changes on the stage.
pub fn stage_change(act: &Act, s: &mut State) {
    match act {
        Act::MicLost => s.mic_lost = true,
        Act::MicRefuses(is_so) => s.mic_refuses = *is_so,
        Act::Loads(how) => s.load = *how,
        Act::Hears(how) => s.hears = *how,
        Act::HearingIsSlow(is_so) => s.is_hearing_slow = *is_so,
        Act::Writes(how) => s.writes = *how,
        Act::WritingIsSlow(is_so) => s.is_writing_slow = *is_so,
        Act::WriterIsReady(is_so) => s.writer_ready = *is_so,
        Act::Pastes(which) => {
            s.paste = match which {
                0 => Ok(DeliveryOutcome::RefusedSecureInput),
                1 => Ok(DeliveryOutcome::CopiedToClipboard),
                2 => Err(InflectError::Deliver("paste rejected".to_owned())),
                _ => Ok(DeliveryOutcome::Pasted),
            }
        }
        Act::PastingIsSlow(is_so) => s.is_pasting_slow = *is_so,
        Act::App { which, .. } => s.app = Some(app_of(*which)),
        Act::Password { is_certain } => s.app = s.app.take().map(|it| password_field(it, *is_certain)),
        Act::LookingIsSlow(is_so) => s.is_looking_slow = *is_so,
        Act::Cursor(before) => s.before_cursor = *before,
        Act::Screen(is_there) => {
            s.screen = is_there.then(|| ScreenText {
                app_name: "Notes".to_owned(),
                window_title: Some("Draft".to_owned()),
                before_cursor: "Dear Notesector team,".to_owned(),
                after_cursor: String::new(),
                pieces: vec!["The Notesector build".to_owned(), "Sam Rivers".to_owned()],
            });
        }
        Act::Right(kind, state) => {
            s.rights.insert(*kind, *state);
        }
        Act::Wakes(which) => {
            s.tap = match which {
                0 => Ok(HotkeyTapCheck::NotRunning),
                1 => Ok(HotkeyTapCheck::Reenabled { count: 1 }),
                2 => Ok(crate::stage::RECREATED),
                3 => Err(InflectError::Deliver("the tap cannot be made".to_owned())),
                _ => Ok(HotkeyTapCheck::AlreadyEnabled),
            }
        }
        Act::PullingIsSlow(is_so) => s.is_pull_slow = *is_so,
        Act::Offline(is_so) => s.is_offline = *is_so,
        _ => {}
    }
}

pub fn app_of(which: usize) -> inflect_core::AppContext {
    match which {
        0 => app("com.apple.Notes", "Notes", Some("Draft")),
        1 => app("com.apple.mail", "Mail", Some("New Message")),
        2 => app("com.apple.Terminal", "Terminal", Some("zsh")),
        3 => page(app("com.google.Chrome", "Google Chrome", Some("Inbox")), Some("https://mail.google.com/mail/u/0/")),
        4 => page(app("org.unknown.Surf", "Surf", Some("A page")), None),
        _ => app("com.tinyspeck.slackmacgap", "Slack", Some("general")),
    }
}
