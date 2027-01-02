use inflect_core::copy::MODEL_NOT_CHOSEN;
use inflect_core::tokens::{ColorPair, bar, colors};
use inflect_windows::{
    BarButton, BarState, Levels, PermissionKind, RecordingTrigger, Stage, Theme, draw,
    draw_pitch_icon,
};
use tiny_skia::Pixmap;

fn recording(trigger: RecordingTrigger, seconds: u32, levels: Levels) -> BarState {
    BarState::Recording {
        trigger,
        seconds,
        levels,
        mode: "Clean".to_owned(),
    }
}

fn held(seconds: u32, levels: Levels) -> BarState {
    recording(RecordingTrigger::Hold, seconds, levels)
}

fn pixels(state: &BarState) -> Pixmap {
    draw(state, 1.0).unwrap().pixels
}

/// The rows, from top to bottom, that have a pixel of exactly this colour.
fn rows(pixels: &Pixmap, ink: ColorPair) -> Vec<u32> {
    let (r, g, b) = ink.rgb(true);
    (0..pixels.height())
        .filter(|&y| {
            (0..pixels.width()).any(|x| {
                let p = pixels.pixel(x, y).unwrap();
                (p.red(), p.green(), p.blue(), p.alpha()) == (r, g, b, 255)
            })
        })
        .collect()
}

// Failure mode: a click on the bar does nothing, or one meant for the app behind it is caught.
#[test]
fn only_a_state_with_something_to_do_has_a_button_at_display_scale() {
    for (scale, size) in [(1.0, 32), (1.25, 40), (1.5, 48), (2.0, 64)] {
        let free = recording(RecordingTrigger::HandsFree, 0, Levels::default());
        assert_eq!(free.button(), Some(BarButton::Stop));
        let frame = draw(&free, scale).unwrap();
        let stop = frame.button.unwrap();
        assert_eq!((stop.width(), stop.height()), (size, size));
        assert_eq!(frame.pixels.pixel(0, 0).unwrap().alpha(), 0);
        let at = |x: u32, y: u32| {
            let p = frame.pixels.pixel(stop.x() as u32 + x, stop.y() as u32 + y);
            let p = p.unwrap();
            (p.red(), p.green(), p.blue())
        };
        assert_eq!(at(size / 2, size / 2), colors::BAR_TEXT.rgb(true));
        assert_eq!(at(size / 8, size / 2), colors::BAR_CONTROL.rgb(true));

        for state in [
            BarState::Permission(PermissionKind::Microphone),
            BarState::ModelMissing,
            BarState::NotPasted("Not pasted".to_owned()),
            BarState::Learned(inflect_core::LearnedWord {
                entry_id: inflect_core::VocabId::new("1"),
                term: "Kaitlyn".to_owned(),
                heard: "Katelyn".to_owned(),
                created: true,
            }),
        ] {
            assert!(state.button().is_some());
            let button = draw(&state, scale).unwrap().button.unwrap();
            assert!(button.width() > size && button.height() == size);
        }
        for state in [
            held(3, Levels::default()),
            BarState::NoModel(MODEL_NOT_CHOSEN.to_owned()),
            BarState::Working(Stage::Rewriting),
            BarState::Copied,
        ] {
            assert_eq!(state.button(), None);
            assert!(draw(&state, scale).unwrap().button.is_none());
        }
    }
}

// Failure mode: the bar is not the 48 high capsule, or a long name makes it wider than it may be.
#[test]
fn the_bar_is_as_wide_as_what_it_shows_and_never_wider_than_it_may_be() {
    let long = "a very long name ".repeat(20);
    let pad = 2 * bar::WINDOWS_PAD as u32;
    let mut widths = Vec::new();
    for state in [
        BarState::Copied,
        BarState::Inserted(Some(long.clone())),
        BarState::Error(long.clone()),
        BarState::NotPasted(long.clone()),
        BarState::Learned(inflect_core::LearnedWord {
            entry_id: inflect_core::VocabId::new("1"),
            term: long.clone(),
            heard: "Katelyn".to_owned(),
            created: true,
        }),
        BarState::Notice(long.clone()),
        BarState::Hint(long.clone()),
        BarState::Recording {
            trigger: RecordingTrigger::HandsFree,
            seconds: 359_999,
            levels: Levels::default(),
            mode: long,
        },
    ] {
        let pixels = pixels(&state);
        assert_eq!(pixels.height() - pad, bar::WINDOWS_HEIGHT as u32);
        assert!(
            pixels.width() - pad <= bar::WINDOWS_WIDTH as u32,
            "{state:?}"
        );
        widths.push(pixels.width());
    }
    assert!(widths[0] < widths[1]);
}

// Failure mode: the red dot stays when the microphone is closed.
#[test]
fn only_an_open_microphone_shows_the_red_dot() {
    let red = |state: &BarState| !rows(&pixels(state), colors::BAR_RECORDING).is_empty();
    assert!(red(&held(0, Levels::default())));
    for state in [
        BarState::Working(Stage::Transcribing),
        BarState::Copied,
        BarState::Error("Disconnected".into()),
        BarState::Hint("Right Ctrl".into()),
    ] {
        assert!(!red(&state), "{state:?}");
    }
}

// Failure mode: the waveform does not follow the voice, or silence looks like a voice.
#[test]
fn the_waveform_is_4_high_in_silence_and_30_at_the_loudest() {
    let height = |level: Option<f32>| {
        let mut levels = Levels::default();
        for level in level.into_iter().cycle().take(40) {
            levels.push(level);
        }
        let pixels = pixels(&held(0, levels));
        // Between the dot and the time there is only the waveform.
        let left = (bar::WINDOWS_PAD + bar::INSET + bar::DOT + bar::GAP) as u32;
        let ink = (0..pixels.height())
            .filter(|&y| (left..left + 100).any(|x| pixels.pixel(x, y).unwrap().red() > 120));
        ink.count() as f32
    };
    assert_eq!(height(None), bar::WAVEFORM_MIN);
    assert_eq!(height(Some(0.0)), bar::WAVEFORM_MIN);
    assert_eq!(height(Some(1.0)), bar::WAVEFORM_MAX);
    let speaking = height(Some(0.25));
    assert!(speaking > bar::WAVEFORM_MIN && speaking < bar::WAVEFORM_MAX);
}

#[test]
fn the_time_is_visible_and_the_bar_keeps_its_width_as_it_ticks() {
    let first = pixels(&held(0, Levels::default()));
    for seconds in 1..60 {
        let next = pixels(&held(seconds, Levels::default()));
        assert_eq!(first.width(), next.width());
        assert_ne!(first.data(), next.data());
    }
}

#[test]
fn error_shows_just_the_first_sentence() {
    let a = pixels(&BarState::Error("Disconnected. Check audio.".into()));
    let b = pixels(&BarState::Error("Disconnected".into()));
    assert_eq!(a.data(), b.data());
}

// Failure modes covered:
// 1. Out-of-range icon size panics or produces a zero-dimension surface instead of InvalidInput.
// 2. Pitch tray icon fills the background opaquely instead of leaving corners transparent.
// 3. Light and dark tray icons render identical colors or draw zero visible blade pixels.
#[test]
fn pitch_tray_icon_renders_transparent_blades_in_both_themes_and_rejects_bad_sizes() {
    for bad in [0, 15, 257] {
        assert!(draw_pitch_icon(bad, Theme::Light).is_err());
    }
    for size in [16, 20, 24, 32] {
        let light = draw_pitch_icon(size, Theme::Light).unwrap();
        let dark = draw_pitch_icon(size, Theme::Dark).unwrap();
        assert_eq!((light.width(), light.height()), (size, size));
        assert_eq!(light.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(dark.pixel(0, 0).unwrap().alpha(), 0);
        let center_x = size / 2;
        let center_y = size / 2;
        let light_px = light.pixel(center_x, center_y).unwrap();
        let dark_px = dark.pixel(center_x, center_y).unwrap();
        assert!(light_px.alpha() > 200, "center blade should be opaque");
        assert!(dark_px.alpha() > 200, "center blade should be opaque");
        assert!(light_px.red() < 80, "light taskbar needs dark ink");
        assert!(dark_px.red() > 200, "dark taskbar needs light ink");
    }
}
