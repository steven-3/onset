use inflect_windows::{BarState, Levels, RecordingTrigger, Stage, Theme, draw, draw_pitch_icon};

fn listening(seconds: u32, levels: Levels) -> BarState {
    BarState::Recording {
        trigger: RecordingTrigger::Hold,
        seconds,
        levels,
    }
}

#[test]
fn only_recording_exposes_the_stop_target_at_display_scale() {
    for (scale, size) in [(1.0, 32), (1.25, 40), (1.5, 48), (2.0, 64)] {
        let frame = draw(&listening(0, Levels::default()), Theme::Dark, scale).unwrap();
        let stop = frame.stop.unwrap();
        assert_eq!((stop.width(), stop.height()), (size, size));
        let pixels = frame.pixels;
        assert_eq!(pixels.pixel(0, 0).unwrap().alpha(), 0);
        let lavender = pixels
            .pixel(stop.x() as u32 + size / 4, stop.y() as u32 + size / 2)
            .unwrap();
        assert!(lavender.blue() > lavender.red() && lavender.red() > lavender.green());
        let center = pixels
            .pixel(stop.x() as u32 + size / 2, stop.y() as u32 + size / 2)
            .unwrap();
        assert!(center.red() < lavender.red());
        assert!(
            draw(
                &BarState::NoModel("No speech model".to_owned()),
                Theme::Dark,
                scale
            )
            .unwrap()
            .stop
            .is_none()
        );
    }
}

#[test]
fn timer_and_audio_are_visible_and_independent() {
    let render = |seconds, levels| {
        draw(&listening(seconds, levels), Theme::Light, 1.0)
            .unwrap()
            .pixels
    };
    let mut levels = Levels::default();
    levels.push(0.0);
    let quiet = render(0, levels.clone());
    let ticking = render(1, levels.clone());
    assert_ne!(quiet.data(), ticking.data());
    levels.push(1.0);
    let loud = render(0, levels);
    assert_ne!(quiet.data(), loud.data());
}

#[test]
fn error_shows_just_the_first_sentence_and_processing_has_visible_text() {
    let render = |state| draw(&state, Theme::Light, 1.0).unwrap().pixels;
    let a = render(BarState::Error("Disconnected. Check audio.".into()));
    let b = render(BarState::Error("Disconnected".into()));
    assert_eq!(a.data(), b.data());
    let stage = render(BarState::Working(Stage::Transcribing));
    // The center of the line contains text, away from the icon and the frame.
    assert!((28..52).any(|y| (160..200).any(|x| stage.pixel(x, y).unwrap().red() < 120)));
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
