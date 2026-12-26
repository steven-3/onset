use inflect_core::{
    HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyListener, HotkeyParseError, Modifier,
};
use inflect_platform::{
    DispatchDecision, HotkeyConfig, HotkeyStateMachine, KeyEventKind, KeyInput, ModifierState,
    PhysicalKey, PlatformHotkeyListener,
};

fn mod_event_at(
    key: PhysicalKey,
    pressed: bool,
    modifiers: ModifierState,
    monotonic_ms: u64,
    epoch_ms: u64,
) -> KeyInput {
    KeyInput {
        kind: KeyEventKind::ModifierChanged { pressed },
        key,
        modifiers,
        is_repeat: false,
        monotonic_ms,
        epoch_ms,
    }
}

fn mod_event(key: PhysicalKey, pressed: bool, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    mod_event_at(key, pressed, modifiers, at_ms, at_ms)
}

fn key_down_at(
    key: PhysicalKey,
    modifiers: ModifierState,
    monotonic_ms: u64,
    epoch_ms: u64,
) -> KeyInput {
    KeyInput {
        kind: KeyEventKind::KeyDown,
        key,
        modifiers,
        is_repeat: false,
        monotonic_ms,
        epoch_ms,
    }
}

fn key_down(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    key_down_at(key, modifiers, at_ms, at_ms)
}

fn key_repeat(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    KeyInput {
        kind: KeyEventKind::KeyDown,
        key,
        modifiers,
        is_repeat: true,
        monotonic_ms: at_ms,
        epoch_ms: at_ms,
    }
}

fn key_up_at(
    key: PhysicalKey,
    modifiers: ModifierState,
    monotonic_ms: u64,
    epoch_ms: u64,
) -> KeyInput {
    KeyInput {
        kind: KeyEventKind::KeyUp,
        key,
        modifiers,
        is_repeat: false,
        monotonic_ms,
        epoch_ms,
    }
}

fn key_up(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    key_up_at(key, modifiers, at_ms, at_ms)
}

fn feed(sm: &mut HotkeyStateMachine, inputs: &[KeyInput]) -> Vec<HotkeyEvent> {
    inputs
        .iter()
        .filter_map(|&input| sm.handle(input).event)
        .collect()
}

#[test]
fn modifier_only_hold_and_release_preserves_event_timestamps() {
    let mut sm =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let d1 = sm.handle(mod_event(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        1_000,
    ));
    assert_eq!(
        d1,
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            }),
            swallow: false,
        }
    );

    let d2 = sm.handle(mod_event(
        PhysicalKey::RightOption,
        false,
        ModifierState::EMPTY,
        2_450,
    ));
    assert_eq!(
        d2,
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 2_450,
            }),
            swallow: false,
        }
    );
}

#[test]
fn modifier_only_distinguishes_left_and_right_sides_and_supports_fn() {
    let mut right_opt =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let left_only = feed(
        &mut right_opt,
        &[
            mod_event(
                PhysicalKey::LeftOption,
                true,
                ModifierState::LEFT_OPTION,
                100,
            ),
            mod_event(PhysicalKey::LeftOption, false, ModifierState::EMPTY, 600),
        ],
    );
    assert!(left_only.is_empty());

    let left_then_right = feed(
        &mut right_opt,
        &[
            mod_event(
                PhysicalKey::LeftOption,
                true,
                ModifierState::LEFT_OPTION,
                700,
            ),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::LEFT_OPTION.union(ModifierState::RIGHT_OPTION),
                750,
            ),
            mod_event(
                PhysicalKey::RightOption,
                false,
                ModifierState::LEFT_OPTION,
                900,
            ),
            mod_event(PhysicalKey::LeftOption, false, ModifierState::EMPTY, 950),
        ],
    );
    assert!(left_then_right.is_empty());

    let mut fn_sm =
        HotkeyStateMachine::new(&HotkeyBinding::fn_key(), HotkeyConfig::default()).unwrap();
    let fn_events = feed(
        &mut fn_sm,
        &[
            mod_event(PhysicalKey::Fn, true, ModifierState::FN, 1_000),
            mod_event(PhysicalKey::Fn, false, ModifierState::EMPTY, 1_800),
        ],
    );
    assert_eq!(
        fn_events,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_800,
            },
        ]
    );
}

#[test]
fn modifier_only_chord_with_letter_cancels_and_suppresses_release() {
    let mut sm =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let events = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_000,
            ),
            key_down(PhysicalKey::Letter('E'), ModifierState::RIGHT_OPTION, 1_060),
            key_up(PhysicalKey::Letter('E'), ModifierState::RIGHT_OPTION, 1_120),
            key_down(PhysicalKey::Letter('A'), ModifierState::RIGHT_OPTION, 1_140),
            key_up(PhysicalKey::Letter('A'), ModifierState::RIGHT_OPTION, 1_180),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_220),
        ],
    );

    assert_eq!(
        events,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 1_060,
            },
        ]
    );

    let next = sm.handle(mod_event(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        1_300,
    ));
    assert_eq!(
        next.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: 1_300,
        })
    );
}

#[test]
fn modifier_only_chord_with_prior_or_second_modifier_does_not_dictate() {
    let mut sm =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let prior_mod = feed(
        &mut sm,
        &[
            mod_event(PhysicalKey::LeftShift, true, ModifierState::LEFT_SHIFT, 100),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::LEFT_SHIFT.union(ModifierState::RIGHT_OPTION),
                150,
            ),
            mod_event(
                PhysicalKey::RightOption,
                false,
                ModifierState::LEFT_SHIFT,
                250,
            ),
            mod_event(PhysicalKey::LeftShift, false, ModifierState::EMPTY, 300),
        ],
    );
    assert!(prior_mod.is_empty());

    let added_mod = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                500,
            ),
            mod_event(
                PhysicalKey::LeftShift,
                true,
                ModifierState::RIGHT_OPTION.union(ModifierState::LEFT_SHIFT),
                560,
            ),
            mod_event(
                PhysicalKey::LeftShift,
                false,
                ModifierState::RIGHT_OPTION,
                620,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 680),
        ],
    );
    assert_eq!(
        added_mod,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 500,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 560,
            },
        ]
    );
}

#[test]
fn modifier_only_pressed_while_letter_is_held_is_ignored() {
    let mut sm =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let events = feed(
        &mut sm,
        &[
            key_down(PhysicalKey::Letter('E'), ModifierState::EMPTY, 100),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                140,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 200),
            key_up(PhysicalKey::Letter('E'), ModifierState::EMPTY, 240),
        ],
    );
    assert!(events.is_empty());
}

#[test]
fn a_letter_whose_release_was_never_heard_does_not_block_the_shortcut() {
    let shortcut = mod_event(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        9_000,
    );
    // Command+V is pressed. While the listener is shut out, V may be let go.
    for (v_is_down, expected) in [(false, Some(HotkeyEventKind::Down)), (true, None)] {
        let mut sm =
            HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default())
                .unwrap();
        sm.handle(key_down(
            PhysicalKey::Letter('V'),
            ModifierState::LEFT_COMMAND,
            1_000,
        ));
        let decision =
            sm.handle_checked(shortcut, |key| key == PhysicalKey::Letter('V') && v_is_down);
        assert_eq!(decision.event.map(|event| event.kind), expected);
    }
}

#[test]
fn double_tap_fires_within_window_and_does_not_chain_on_triple_tap() {
    let config = HotkeyConfig {
        max_tap_duration_ms: 300,
        double_tap_window_ms: 350,
    };
    let mut sm = HotkeyStateMachine::new(&HotkeyBinding::right_option(), config).unwrap();

    let events = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_000,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_120),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_280,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_360),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_440,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_520),
        ],
    );

    assert_eq!(
        events,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_120,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::DoubleTap,
                at_ms: 1_280,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_360,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_440,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_520,
            },
        ]
    );
}

#[test]
fn double_tap_is_not_triggered_after_long_hold_long_gap_or_intervening_key() {
    let config = HotkeyConfig {
        max_tap_duration_ms: 300,
        double_tap_window_ms: 350,
    };
    let mut sm = HotkeyStateMachine::new(&HotkeyBinding::right_option(), config).unwrap();

    let long_hold = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_000,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_301),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_400,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_900),
        ],
    );
    assert_eq!(long_hold[2].kind, HotkeyEventKind::Down);

    let slow_gap = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                3_000,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 3_100),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                3_451,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 3_900),
        ],
    );
    assert_eq!(slow_gap[2].kind, HotkeyEventKind::Down);

    let intervening = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                5_000,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 5_100),
            key_down(PhysicalKey::Letter('X'), ModifierState::EMPTY, 5_150),
            key_up(PhysicalKey::Letter('X'), ModifierState::EMPTY, 5_180),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                5_250,
            ),
        ],
    );
    assert_eq!(intervening[2].kind, HotkeyEventKind::Down);
}

#[test]
fn combo_binding_handles_hold_release_repeat_extra_modifiers_and_swallow() {
    let combo = HotkeyBinding::parse("Control+Option+Space").unwrap();
    let mut sm = HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();
    let ctrl_opt = ModifierState::LEFT_CONTROL.union(ModifierState::RIGHT_OPTION);

    let extra = sm.handle(key_down(
        PhysicalKey::Space,
        ctrl_opt.union(ModifierState::LEFT_SHIFT),
        900,
    ));
    assert_eq!(
        extra,
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );

    let down = sm.handle(key_down(PhysicalKey::Space, ctrl_opt, 1_000));
    assert_eq!(
        down,
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            }),
            swallow: true,
        }
    );

    let rep = sm.handle(key_repeat(PhysicalKey::Space, ctrl_opt, 1_300));
    assert_eq!(
        rep,
        DispatchDecision {
            event: None,
            swallow: true,
        }
    );

    let up = sm.handle(key_up(PhysicalKey::Space, ctrl_opt, 1_500));
    assert_eq!(
        up,
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_500,
            }),
            swallow: true,
        }
    );

    let mod_early = feed(
        &mut sm,
        &[
            key_down(PhysicalKey::Space, ctrl_opt, 2_000),
            mod_event(
                PhysicalKey::LeftControl,
                false,
                ModifierState::RIGHT_OPTION,
                2_500,
            ),
            key_up(PhysicalKey::Space, ModifierState::RIGHT_OPTION, 2_520),
        ],
    );
    assert_eq!(
        mod_early,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 2_000,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 2_500,
            },
        ]
    );
}

#[test]
fn combo_binding_double_tap_and_side_specific_modifier_combo() {
    let binding = HotkeyBinding::parse("Right Option + Space").unwrap();
    let mut sm = HotkeyStateMachine::new(&binding, HotkeyConfig::default()).unwrap();

    let wrong_side = feed(
        &mut sm,
        &[
            key_down(PhysicalKey::Space, ModifierState::LEFT_OPTION, 100),
            key_up(PhysicalKey::Space, ModifierState::LEFT_OPTION, 200),
        ],
    );
    assert!(wrong_side.is_empty());

    let events = feed(
        &mut sm,
        &[
            key_down(PhysicalKey::Space, ModifierState::RIGHT_OPTION, 1_000),
            key_up(PhysicalKey::Space, ModifierState::RIGHT_OPTION, 1_090),
            key_down(PhysicalKey::Space, ModifierState::RIGHT_OPTION, 1_240),
            key_up(PhysicalKey::Space, ModifierState::RIGHT_OPTION, 1_310),
        ],
    );
    assert_eq!(
        events,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_090,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::DoubleTap,
                at_ms: 1_240,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_310,
            },
        ]
    );
}

#[test]
fn escape_cancels_when_idle_or_held_never_swallows_and_ignores_repeat() {
    let mut sm =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let idle_esc = sm.handle(key_down(PhysicalKey::Escape, ModifierState::EMPTY, 500));
    assert_eq!(
        idle_esc,
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 500,
            }),
            swallow: false,
        }
    );

    let esc_rep = sm.handle(key_repeat(PhysicalKey::Escape, ModifierState::EMPTY, 700));
    assert_eq!(
        esc_rep,
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );

    let held_esc = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                1_000,
            ),
            key_down(PhysicalKey::Escape, ModifierState::RIGHT_OPTION, 1_200),
            key_up(PhysicalKey::Escape, ModifierState::RIGHT_OPTION, 1_250),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 1_400),
        ],
    );
    assert_eq!(
        held_esc,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 1_200,
            },
        ]
    );
}

#[test]
fn update_binding_switches_target_and_rejects_invalid_bindings() {
    let mut sm =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let bad = HotkeyBinding {
        modifiers: Vec::new(),
        key: Some("Space".to_owned()),
    };
    assert_eq!(
        sm.update_binding(&bad),
        Err(HotkeyParseError::MissingModifier("Space".to_owned()))
    );

    let still_works = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                100,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 500),
        ],
    );
    assert_eq!(still_works.len(), 2);

    sm.update_binding(&HotkeyBinding::fn_key()).unwrap();
    let old_ignored = feed(
        &mut sm,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                700,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 900),
        ],
    );
    assert!(old_ignored.is_empty());

    let new_works = feed(
        &mut sm,
        &[
            mod_event(PhysicalKey::Fn, true, ModifierState::FN, 1_000),
            mod_event(PhysicalKey::Fn, false, ModifierState::EMPTY, 1_500),
        ],
    );
    assert_eq!(new_works.len(), 2);
}

#[test]
fn duplicate_modifier_press_is_ignored_and_side_agnostic_handles_both_sides() {
    let mut right_opt =
        HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default()).unwrap();

    let dup = feed(
        &mut right_opt,
        &[
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                100,
            ),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::RIGHT_OPTION,
                200,
            ),
            mod_event(PhysicalKey::RightOption, false, ModifierState::EMPTY, 600),
        ],
    );
    assert_eq!(
        dup,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 100,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 600,
            },
        ]
    );

    let mut either_opt = HotkeyStateMachine::new(
        &HotkeyBinding::modifier_only(Modifier::Option),
        HotkeyConfig::default(),
    )
    .unwrap();
    let both_sides = feed(
        &mut either_opt,
        &[
            mod_event(
                PhysicalKey::LeftOption,
                true,
                ModifierState::LEFT_OPTION,
                100,
            ),
            mod_event(
                PhysicalKey::RightOption,
                true,
                ModifierState::LEFT_OPTION.union(ModifierState::RIGHT_OPTION),
                150,
            ),
            mod_event(
                PhysicalKey::RightOption,
                false,
                ModifierState::LEFT_OPTION,
                200,
            ),
            mod_event(PhysicalKey::LeftOption, false, ModifierState::EMPTY, 250),
        ],
    );
    assert_eq!(
        both_sides,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 100,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 150,
            },
        ]
    );
}

#[test]
fn combo_ignores_implicit_fn_flag_and_escape_cancels_held_combo() {
    let f_combo = HotkeyBinding::parse("Control+Option+F1").unwrap();
    let mut sm = HotkeyStateMachine::new(&f_combo, HotkeyConfig::default()).unwrap();
    let mods_with_fn = ModifierState::LEFT_CONTROL
        .union(ModifierState::LEFT_OPTION)
        .union(ModifierState::FN);

    let events = feed(
        &mut sm,
        &[
            key_down(PhysicalKey::Function(1), mods_with_fn, 100),
            key_down(PhysicalKey::Escape, mods_with_fn, 200),
            key_up(PhysicalKey::Escape, mods_with_fn, 220),
            key_up(PhysicalKey::Function(1), mods_with_fn, 300),
        ],
    );
    assert_eq!(
        events,
        vec![
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 100,
            },
            HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 200,
            },
        ]
    );
}

#[test]
fn combo_swallows_held_key_until_release_after_modifier_lifts_first() {
    let combo = HotkeyBinding::parse("Control+Space").unwrap();
    let mut sm = HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();

    assert_eq!(
        sm.handle(mod_event(
            PhysicalKey::LeftControl,
            true,
            ModifierState::LEFT_CONTROL,
            950,
        )),
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );
    assert_eq!(
        sm.handle(key_down(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            1_000,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 1_000,
            }),
            swallow: true,
        }
    );

    assert_eq!(
        sm.handle(mod_event(
            PhysicalKey::LeftControl,
            false,
            ModifierState::EMPTY,
            1_500,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_500,
            }),
            swallow: false,
        }
    );

    assert_eq!(
        sm.handle(key_repeat(PhysicalKey::Space, ModifierState::EMPTY, 1_550)),
        DispatchDecision {
            event: None,
            swallow: true,
        },
        "Space repeat after Control lifted must stay swallowed"
    );
    assert_eq!(
        sm.handle(mod_event(
            PhysicalKey::LeftControl,
            true,
            ModifierState::LEFT_CONTROL,
            1_575,
        )),
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );
    assert_eq!(
        sm.handle(key_repeat(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            1_600,
        )),
        DispatchDecision {
            event: None,
            swallow: true,
        },
        "Space repeat with Control pressed back down must not emit a second Down"
    );
    assert_eq!(
        sm.handle(mod_event(
            PhysicalKey::LeftControl,
            false,
            ModifierState::EMPTY,
            1_620,
        )),
        DispatchDecision {
            event: None,
            swallow: false,
        },
        "second Control release while Space stays held must not emit a second Up"
    );
    assert_eq!(
        sm.handle(key_repeat(PhysicalKey::Space, ModifierState::EMPTY, 1_650)),
        DispatchDecision {
            event: None,
            swallow: true,
        }
    );
    assert_eq!(
        sm.handle(key_up(PhysicalKey::Space, ModifierState::EMPTY, 1_700)),
        DispatchDecision {
            event: None,
            swallow: true,
        },
        "Space release must stay swallowed and emit no second Up"
    );

    assert_eq!(
        sm.handle(key_down(PhysicalKey::Space, ModifierState::EMPTY, 2_000)),
        DispatchDecision {
            event: None,
            swallow: false,
        },
        "plain Space after release must pass through normally"
    );
    assert_eq!(
        sm.handle(key_up(PhysicalKey::Space, ModifierState::EMPTY, 2_050)),
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );

    assert_eq!(
        sm.handle(key_down(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            2_500,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 2_500,
            }),
            swallow: true,
        }
    );
    assert_eq!(
        sm.handle(key_up(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            2_900,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 2_900,
            }),
            swallow: true,
        }
    );

    let multi = HotkeyBinding::parse("Control+Option+Space").unwrap();
    let mut multi_sm = HotkeyStateMachine::new(&multi, HotkeyConfig::default()).unwrap();
    let ctrl_opt = ModifierState::LEFT_CONTROL.union(ModifierState::LEFT_OPTION);
    assert_eq!(
        multi_sm.handle(key_down(PhysicalKey::Space, ctrl_opt, 3_000)),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 3_000,
            }),
            swallow: true,
        }
    );
    assert_eq!(
        multi_sm.handle(mod_event(
            PhysicalKey::LeftControl,
            false,
            ModifierState::LEFT_OPTION,
            3_400,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 3_400,
            }),
            swallow: false,
        }
    );
    assert_eq!(
        multi_sm.handle(mod_event(
            PhysicalKey::LeftOption,
            false,
            ModifierState::EMPTY,
            3_450,
        )),
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );
    assert_eq!(
        multi_sm.handle(key_repeat(PhysicalKey::Space, ModifierState::EMPTY, 3_500)),
        DispatchDecision {
            event: None,
            swallow: true,
        }
    );
    assert_eq!(
        multi_sm.handle(key_up(PhysicalKey::Space, ModifierState::EMPTY, 3_550)),
        DispatchDecision {
            event: None,
            swallow: true,
        }
    );

    let mut esc_sm = HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();
    assert_eq!(
        esc_sm.handle(key_down(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            4_000,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 4_000,
            }),
            swallow: true,
        }
    );
    assert_eq!(
        esc_sm.handle(key_down(
            PhysicalKey::Escape,
            ModifierState::LEFT_CONTROL,
            4_100,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Cancel,
                at_ms: 4_100,
            }),
            swallow: false,
        }
    );
    assert_eq!(
        esc_sm.handle(mod_event(
            PhysicalKey::LeftControl,
            false,
            ModifierState::EMPTY,
            4_150,
        )),
        DispatchDecision {
            event: None,
            swallow: false,
        }
    );
    assert_eq!(
        esc_sm.handle(key_repeat(PhysicalKey::Space, ModifierState::EMPTY, 4_200)),
        DispatchDecision {
            event: None,
            swallow: true,
        }
    );
    assert_eq!(
        esc_sm.handle(key_up(PhysicalKey::Space, ModifierState::EMPTY, 4_250)),
        DispatchDecision {
            event: None,
            swallow: true,
        }
    );
}

#[test]
fn gesture_timing_uses_monotonic_clock_while_events_keep_epoch_timestamps() {
    let config = HotkeyConfig {
        max_tap_duration_ms: 300,
        double_tap_window_ms: 350,
    };

    let mut sm = HotkeyStateMachine::new(&HotkeyBinding::right_option(), config).unwrap();
    let down = sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        10_000,
        1_700_000_010_000,
    ));
    assert_eq!(
        down.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: 1_700_000_010_000,
        })
    );
    let up = sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        false,
        ModifierState::EMPTY,
        12_000,
        1_700_000_007_000,
    ));
    assert_eq!(
        up.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: 1_700_000_007_000,
        })
    );
    let next = sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        12_150,
        1_700_000_007_150,
    ));
    assert_eq!(
        next.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: 1_700_000_007_150,
        }),
        "wall-clock backward step during a 2s hold must not turn the next press into DoubleTap"
    );
    let _ = sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        false,
        ModifierState::EMPTY,
        13_000,
        1_700_000_008_000,
    ));

    let combo = HotkeyBinding::parse("Control+Space").unwrap();
    let mut combo_sm = HotkeyStateMachine::new(&combo, config).unwrap();
    let c_down = combo_sm.handle(key_down_at(
        PhysicalKey::Space,
        ModifierState::LEFT_CONTROL,
        20_000,
        1_700_000_020_000,
    ));
    assert_eq!(
        c_down.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: 1_700_000_020_000,
        })
    );
    let c_up = combo_sm.handle(key_up_at(
        PhysicalKey::Space,
        ModifierState::LEFT_CONTROL,
        21_500,
        1_700_000_020_100,
    ));
    assert_eq!(
        c_up.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: 1_700_000_020_100,
        })
    );
    let c_next = combo_sm.handle(key_down_at(
        PhysicalKey::Space,
        ModifierState::LEFT_CONTROL,
        21_650,
        1_700_000_020_250,
    ));
    assert_eq!(
        c_next.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: 1_700_000_020_250,
        })
    );

    let mut fwd_sm = HotkeyStateMachine::new(&HotkeyBinding::right_option(), config).unwrap();
    let _ = fwd_sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        30_000,
        1_700_000_030_000,
    ));
    let fwd_up = fwd_sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        false,
        ModifierState::EMPTY,
        30_100,
        1_700_000_035_100,
    ));
    assert_eq!(
        fwd_up.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: 1_700_000_035_100,
        })
    );
    let fwd_second = fwd_sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        30_250,
        1_700_000_035_250,
    ));
    assert_eq!(
        fwd_second.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::DoubleTap,
            at_ms: 1_700_000_035_250,
        })
    );

    let mut gap_sm = HotkeyStateMachine::new(&HotkeyBinding::right_option(), config).unwrap();
    let _ = gap_sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        40_000,
        1_700_000_040_000,
    ));
    let _ = gap_sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        false,
        ModifierState::EMPTY,
        40_100,
        1_700_000_040_100,
    ));
    let gap_second = gap_sm.handle(mod_event_at(
        PhysicalKey::RightOption,
        true,
        ModifierState::RIGHT_OPTION,
        40_600,
        1_700_000_040_200,
    ));
    assert_eq!(
        gap_second.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: 1_700_000_040_200,
        })
    );
}

#[test]
fn combo_fresh_press_after_a_missed_key_up_starts_a_new_hold() {
    let combo = HotkeyBinding::parse("Control+Space").unwrap();

    let mut after_modifier_first =
        HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();
    let events = feed(
        &mut after_modifier_first,
        &[
            mod_event(
                PhysicalKey::LeftControl,
                true,
                ModifierState::LEFT_CONTROL,
                1_000,
            ),
            key_down(PhysicalKey::Space, ModifierState::LEFT_CONTROL, 1_050),
            mod_event(PhysicalKey::LeftControl, false, ModifierState::EMPTY, 3_000),
        ],
    );
    assert_eq!(
        events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![HotkeyEventKind::Down, HotkeyEventKind::Up]
    );
    after_modifier_first.handle(mod_event(
        PhysicalKey::LeftControl,
        true,
        ModifierState::LEFT_CONTROL,
        9_000,
    ));
    assert_eq!(
        after_modifier_first.handle(key_down(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            9_050,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: 9_050,
            }),
            swallow: true,
        },
        "a fresh Control+Space after Space's key-up was missed must start a hold"
    );
    assert_eq!(
        after_modifier_first.handle(key_up(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            11_000,
        )),
        DispatchDecision {
            event: Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 11_000,
            }),
            swallow: true,
        }
    );

    let mut after_escape = HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();
    let events = feed(
        &mut after_escape,
        &[
            mod_event(
                PhysicalKey::LeftControl,
                true,
                ModifierState::LEFT_CONTROL,
                1_000,
            ),
            key_down(PhysicalKey::Space, ModifierState::LEFT_CONTROL, 1_050),
            key_down(PhysicalKey::Escape, ModifierState::LEFT_CONTROL, 2_000),
            mod_event(PhysicalKey::LeftControl, false, ModifierState::EMPTY, 2_500),
        ],
    );
    assert_eq!(
        events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![HotkeyEventKind::Down, HotkeyEventKind::Cancel]
    );
    after_escape.handle(mod_event(
        PhysicalKey::LeftControl,
        true,
        ModifierState::LEFT_CONTROL,
        9_000,
    ));
    assert_eq!(
        after_escape
            .handle(key_down(
                PhysicalKey::Space,
                ModifierState::LEFT_CONTROL,
                9_050,
            ))
            .event
            .map(|e| e.kind),
        Some(HotkeyEventKind::Down),
        "a fresh Control+Space after an Escape cancel and a missed key-up must start a hold"
    );

    let mut still_held = HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();
    feed(
        &mut still_held,
        &[
            mod_event(
                PhysicalKey::LeftControl,
                true,
                ModifierState::LEFT_CONTROL,
                1_000,
            ),
            key_down(PhysicalKey::Space, ModifierState::LEFT_CONTROL, 1_050),
            mod_event(PhysicalKey::LeftControl, false, ModifierState::EMPTY, 3_000),
            mod_event(
                PhysicalKey::LeftControl,
                true,
                ModifierState::LEFT_CONTROL,
                3_200,
            ),
        ],
    );
    assert_eq!(
        still_held.handle(key_repeat(
            PhysicalKey::Space,
            ModifierState::LEFT_CONTROL,
            3_250,
        )),
        DispatchDecision {
            event: None,
            swallow: true,
        },
        "a repeat of the still-held key must stay swallowed and must not start a hold"
    );
}

#[test]
fn platform_listener_rejects_a_binding_it_could_not_listen_for() {
    let unusable = HotkeyBinding {
        modifiers: vec![Modifier::Control],
        key: Some("pgup".to_owned()),
    };
    assert!(
        unusable.validate().is_ok(),
        "precondition: the settings type alone accepts this key name"
    );

    let listener = PlatformHotkeyListener::new();
    assert!(
        listener.validate_binding(&unusable).is_err(),
        "the listener must reject a key it has no physical key for"
    );
    assert!(
        listener
            .validate_binding(&HotkeyBinding::parse("Control+Space").unwrap())
            .is_ok()
    );
    assert!(
        listener
            .validate_binding(&HotkeyBinding::right_option())
            .is_ok()
    );
}
