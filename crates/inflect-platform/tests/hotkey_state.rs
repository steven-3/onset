use HotkeyEventKind::{Cancel, DoubleTap, Down, PasteLast, TalkDown, Up};
use PhysicalKey::{
    Escape, Fn, Function, LeftControl, LeftOption, LeftShift, Letter, RightOption, Space,
};
use inflect_core::{HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyListener, Modifier};
use inflect_platform::hotkey::{CompiledBinding, CompiledShortcuts};
use inflect_platform::{
    DispatchDecision, HotkeyConfig, HotkeyStateMachine, KeyEventKind, KeyInput, ModifierState,
    PhysicalKey, PlatformHotkeyListener,
};

const NONE: ModifierState = ModifierState::EMPTY;
const FN: ModifierState = ModifierState::FN;
const LEFT_COMMAND: ModifierState = ModifierState::LEFT_COMMAND;
const LEFT_CONTROL: ModifierState = ModifierState::LEFT_CONTROL;
const LEFT_OPTION: ModifierState = ModifierState::LEFT_OPTION;
const LEFT_SHIFT: ModifierState = ModifierState::LEFT_SHIFT;
const RIGHT_OPTION: ModifierState = ModifierState::RIGHT_OPTION;

fn input(kind: KeyEventKind, key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    KeyInput {
        kind,
        key,
        modifiers,
        is_repeat: false,
        monotonic_ms: at_ms,
        epoch_ms: at_ms,
    }
}

/// A modifier goes down. `modifiers` is what is held after it.
fn press(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    let kind = KeyEventKind::ModifierChanged { pressed: true };
    input(kind, key, modifiers, at_ms)
}

/// A modifier comes up. `modifiers` is what is held after it.
fn lift(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    let kind = KeyEventKind::ModifierChanged { pressed: false };
    input(kind, key, modifiers, at_ms)
}

fn key_down(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    input(KeyEventKind::KeyDown, key, modifiers, at_ms)
}

fn key_repeat(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    KeyInput {
        is_repeat: true,
        ..key_down(key, modifiers, at_ms)
    }
}

fn key_up(key: PhysicalKey, modifiers: ModifierState, at_ms: u64) -> KeyInput {
    input(KeyEventKind::KeyUp, key, modifiers, at_ms)
}

fn event(kind: HotkeyEventKind, at_ms: u64) -> HotkeyEvent {
    HotkeyEvent { kind, at_ms }
}

fn swallowed(event: Option<HotkeyEvent>) -> DispatchDecision {
    DispatchDecision {
        event,
        swallow: true,
    }
}

/// The key also reaches the app in front.
fn passed_on(event: Option<HotkeyEvent>) -> DispatchDecision {
    DispatchDecision {
        event,
        swallow: false,
    }
}

fn machine(binding: &HotkeyBinding) -> HotkeyStateMachine {
    HotkeyStateMachine::new(binding, HotkeyConfig::default()).unwrap()
}

fn feed(sm: &mut HotkeyStateMachine, inputs: &[KeyInput]) -> Vec<HotkeyEvent> {
    inputs
        .iter()
        .filter_map(|&input| sm.handle(input).event)
        .collect()
}

#[test]
fn modifier_only_distinguishes_left_and_right_sides_and_supports_fn() {
    let mut right_opt = machine(&HotkeyBinding::right_option());

    let left_only = feed(
        &mut right_opt,
        &[
            press(LeftOption, LEFT_OPTION, 100),
            lift(LeftOption, NONE, 600),
        ],
    );
    assert!(left_only.is_empty());

    let left_then_right = feed(
        &mut right_opt,
        &[
            press(LeftOption, LEFT_OPTION, 700),
            press(RightOption, LEFT_OPTION.union(RIGHT_OPTION), 750),
            lift(RightOption, LEFT_OPTION, 900),
            lift(LeftOption, NONE, 950),
        ],
    );
    assert!(left_then_right.is_empty());

    let mut fn_sm = machine(&HotkeyBinding::fn_key());
    let fn_events = feed(&mut fn_sm, &[press(Fn, FN, 1_000), lift(Fn, NONE, 1_800)]);
    assert_eq!(fn_events, [event(Down, 1_000), event(Up, 1_800)]);
}

#[test]
fn modifier_only_chord_with_letter_cancels_and_suppresses_release() {
    let mut sm = machine(&HotkeyBinding::right_option());

    let events = feed(
        &mut sm,
        &[
            press(RightOption, RIGHT_OPTION, 1_000),
            key_down(Letter('E'), RIGHT_OPTION, 1_060),
            key_up(Letter('E'), RIGHT_OPTION, 1_120),
            key_down(Letter('A'), RIGHT_OPTION, 1_140),
            key_up(Letter('A'), RIGHT_OPTION, 1_180),
            lift(RightOption, NONE, 1_220),
        ],
    );

    assert_eq!(events, [event(Down, 1_000), event(Cancel, 1_060)]);

    let next = sm.handle(press(RightOption, RIGHT_OPTION, 1_300));
    assert_eq!(next.event, Some(event(Down, 1_300)));
}

#[test]
fn modifier_only_chord_with_prior_or_second_modifier_does_not_dictate() {
    let mut sm = machine(&HotkeyBinding::right_option());

    let prior_mod = feed(
        &mut sm,
        &[
            press(LeftShift, LEFT_SHIFT, 100),
            press(RightOption, LEFT_SHIFT.union(RIGHT_OPTION), 150),
            lift(RightOption, LEFT_SHIFT, 250),
            lift(LeftShift, NONE, 300),
        ],
    );
    assert!(prior_mod.is_empty());

    let added_mod = feed(
        &mut sm,
        &[
            press(RightOption, RIGHT_OPTION, 500),
            press(LeftShift, RIGHT_OPTION.union(LEFT_SHIFT), 560),
            lift(LeftShift, RIGHT_OPTION, 620),
            lift(RightOption, NONE, 680),
        ],
    );
    assert_eq!(added_mod, [event(Down, 500), event(Cancel, 560)]);
}

#[test]
fn modifier_only_pressed_while_letter_is_held_is_ignored() {
    let mut sm = machine(&HotkeyBinding::right_option());

    let events = feed(
        &mut sm,
        &[
            key_down(Letter('E'), NONE, 100),
            press(RightOption, RIGHT_OPTION, 140),
            lift(RightOption, NONE, 200),
            key_up(Letter('E'), NONE, 240),
        ],
    );
    assert!(events.is_empty());
}

#[test]
fn a_letter_whose_release_was_never_heard_does_not_block_the_shortcut() {
    let shortcut = press(RightOption, RIGHT_OPTION, 9_000);
    // Command+V is pressed. While the listener is shut out, V may be let go.
    for (v_is_down, expected) in [(false, Some(Down)), (true, None)] {
        let mut sm = machine(&HotkeyBinding::right_option());
        sm.handle(key_down(Letter('V'), LEFT_COMMAND, 1_000));
        let decision = sm.handle_checked(shortcut, |key| key == Letter('V') && v_is_down);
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
            press(RightOption, RIGHT_OPTION, 1_000),
            lift(RightOption, NONE, 1_120),
            press(RightOption, RIGHT_OPTION, 1_280),
            lift(RightOption, NONE, 1_360),
            press(RightOption, RIGHT_OPTION, 1_440),
            lift(RightOption, NONE, 1_520),
        ],
    );

    assert_eq!(
        events,
        [
            event(Down, 1_000),
            event(Up, 1_120),
            event(DoubleTap, 1_280),
            event(Up, 1_360),
            event(Down, 1_440),
            event(Up, 1_520),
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
            press(RightOption, RIGHT_OPTION, 1_000),
            lift(RightOption, NONE, 1_301),
            press(RightOption, RIGHT_OPTION, 1_400),
            lift(RightOption, NONE, 1_900),
        ],
    );
    assert_eq!(long_hold[2].kind, Down);

    let slow_gap = feed(
        &mut sm,
        &[
            press(RightOption, RIGHT_OPTION, 3_000),
            lift(RightOption, NONE, 3_100),
            press(RightOption, RIGHT_OPTION, 3_451),
            lift(RightOption, NONE, 3_900),
        ],
    );
    assert_eq!(slow_gap[2].kind, Down);

    let intervening = feed(
        &mut sm,
        &[
            press(RightOption, RIGHT_OPTION, 5_000),
            lift(RightOption, NONE, 5_100),
            key_down(Letter('X'), NONE, 5_150),
            key_up(Letter('X'), NONE, 5_180),
            press(RightOption, RIGHT_OPTION, 5_250),
        ],
    );
    assert_eq!(intervening[2].kind, Down);
}

#[test]
fn combo_binding_handles_hold_release_repeat_extra_modifiers_and_swallow() {
    let combo = HotkeyBinding::parse("Control+Option+Space").unwrap();
    let mut sm = machine(&combo);
    let ctrl_opt = LEFT_CONTROL.union(RIGHT_OPTION);

    let extra = sm.handle(key_down(Space, ctrl_opt.union(LEFT_SHIFT), 900));
    assert_eq!(extra, passed_on(None));

    let down = sm.handle(key_down(Space, ctrl_opt, 1_000));
    assert_eq!(down, swallowed(Some(event(Down, 1_000))));

    let rep = sm.handle(key_repeat(Space, ctrl_opt, 1_300));
    assert_eq!(rep, swallowed(None));

    let up = sm.handle(key_up(Space, ctrl_opt, 1_500));
    assert_eq!(up, swallowed(Some(event(Up, 1_500))));
}

#[test]
fn combo_binding_double_tap_and_side_specific_modifier_combo() {
    let binding = HotkeyBinding::parse("Right Option + Space").unwrap();
    let mut sm = machine(&binding);

    let wrong_side = feed(
        &mut sm,
        &[
            key_down(Space, LEFT_OPTION, 100),
            key_up(Space, LEFT_OPTION, 200),
        ],
    );
    assert!(wrong_side.is_empty());

    let events = feed(
        &mut sm,
        &[
            key_down(Space, RIGHT_OPTION, 1_000),
            key_up(Space, RIGHT_OPTION, 1_090),
            key_down(Space, RIGHT_OPTION, 1_240),
            key_up(Space, RIGHT_OPTION, 1_310),
        ],
    );
    assert_eq!(
        events,
        [
            event(Down, 1_000),
            event(Up, 1_090),
            event(DoubleTap, 1_240),
            event(Up, 1_310),
        ]
    );
}

#[test]
fn escape_cancels_when_idle_or_held_never_swallows_and_ignores_repeat() {
    let mut sm = machine(&HotkeyBinding::right_option());

    let idle_esc = sm.handle(key_down(Escape, NONE, 500));
    assert_eq!(idle_esc, passed_on(Some(event(Cancel, 500))));

    let esc_rep = sm.handle(key_repeat(Escape, NONE, 700));
    assert_eq!(esc_rep, passed_on(None));

    let held_esc = feed(
        &mut sm,
        &[
            press(RightOption, RIGHT_OPTION, 1_000),
            key_down(Escape, RIGHT_OPTION, 1_200),
            key_up(Escape, RIGHT_OPTION, 1_250),
            lift(RightOption, NONE, 1_400),
        ],
    );
    assert_eq!(held_esc, [event(Down, 1_000), event(Cancel, 1_200)]);
}

#[test]
fn duplicate_modifier_press_is_ignored_and_side_agnostic_handles_both_sides() {
    let mut right_opt = machine(&HotkeyBinding::right_option());

    let dup = feed(
        &mut right_opt,
        &[
            press(RightOption, RIGHT_OPTION, 100),
            press(RightOption, RIGHT_OPTION, 200),
            lift(RightOption, NONE, 600),
        ],
    );
    assert_eq!(dup, [event(Down, 100), event(Up, 600)]);

    let mut either_opt = machine(&HotkeyBinding::modifier_only(Modifier::Option));
    let both_sides = feed(
        &mut either_opt,
        &[
            press(LeftOption, LEFT_OPTION, 100),
            press(RightOption, LEFT_OPTION.union(RIGHT_OPTION), 150),
            lift(RightOption, LEFT_OPTION, 200),
            lift(LeftOption, NONE, 250),
        ],
    );
    assert_eq!(both_sides, [event(Down, 100), event(Cancel, 150)]);
}

#[test]
fn combo_ignores_implicit_fn_flag_and_escape_cancels_held_combo() {
    let f_combo = HotkeyBinding::parse("Control+Option+F1").unwrap();
    let mut sm = machine(&f_combo);
    let mods_with_fn = LEFT_CONTROL.union(LEFT_OPTION).union(FN);

    let events = feed(
        &mut sm,
        &[
            key_down(Function(1), mods_with_fn, 100),
            key_down(Escape, mods_with_fn, 200),
            key_up(Escape, mods_with_fn, 220),
            key_up(Function(1), mods_with_fn, 300),
        ],
    );
    assert_eq!(events, [event(Down, 100), event(Cancel, 200)]);
}

#[test]
fn combo_swallows_held_key_until_release_after_modifier_lifts_first() {
    let combo = HotkeyBinding::parse("Control+Space").unwrap();
    let mut sm = machine(&combo);

    assert_eq!(
        sm.handle(press(LeftControl, LEFT_CONTROL, 950)),
        passed_on(None)
    );
    assert_eq!(
        sm.handle(key_down(Space, LEFT_CONTROL, 1_000)),
        swallowed(Some(event(Down, 1_000)))
    );

    assert_eq!(
        sm.handle(lift(LeftControl, NONE, 1_500)),
        passed_on(Some(event(Up, 1_500)))
    );

    assert_eq!(
        sm.handle(key_repeat(Space, NONE, 1_550)),
        swallowed(None),
        "Space repeat after Control lifted must stay swallowed"
    );
    assert_eq!(
        sm.handle(press(LeftControl, LEFT_CONTROL, 1_575)),
        passed_on(None)
    );
    assert_eq!(
        sm.handle(key_repeat(Space, LEFT_CONTROL, 1_600)),
        swallowed(None),
        "Space repeat with Control pressed back down must not emit a second Down"
    );
    assert_eq!(
        sm.handle(lift(LeftControl, NONE, 1_620)),
        passed_on(None),
        "second Control release while Space stays held must not emit a second Up"
    );
    assert_eq!(sm.handle(key_repeat(Space, NONE, 1_650)), swallowed(None));
    assert_eq!(
        sm.handle(key_up(Space, NONE, 1_700)),
        swallowed(None),
        "Space release must stay swallowed and emit no second Up"
    );

    assert_eq!(
        sm.handle(key_down(Space, NONE, 2_000)),
        passed_on(None),
        "plain Space after release must pass through normally"
    );
    assert_eq!(sm.handle(key_up(Space, NONE, 2_050)), passed_on(None));

    let multi = HotkeyBinding::parse("Control+Option+Space").unwrap();
    let mut multi_sm = machine(&multi);
    let ctrl_opt = LEFT_CONTROL.union(LEFT_OPTION);
    assert_eq!(
        multi_sm.handle(key_down(Space, ctrl_opt, 3_000)),
        swallowed(Some(event(Down, 3_000)))
    );
    assert_eq!(
        multi_sm.handle(lift(LeftControl, LEFT_OPTION, 3_400)),
        passed_on(Some(event(Up, 3_400)))
    );
    assert_eq!(
        multi_sm.handle(lift(LeftOption, NONE, 3_450)),
        passed_on(None)
    );
    assert_eq!(
        multi_sm.handle(key_repeat(Space, NONE, 3_500)),
        swallowed(None)
    );
    assert_eq!(multi_sm.handle(key_up(Space, NONE, 3_550)), swallowed(None));

    let mut esc_sm = machine(&combo);
    assert_eq!(
        esc_sm.handle(key_down(Space, LEFT_CONTROL, 4_000)),
        swallowed(Some(event(Down, 4_000)))
    );
    assert_eq!(
        esc_sm.handle(key_down(Escape, LEFT_CONTROL, 4_100)),
        passed_on(Some(event(Cancel, 4_100)))
    );
    assert_eq!(
        esc_sm.handle(lift(LeftControl, NONE, 4_150)),
        passed_on(None)
    );
    assert_eq!(
        esc_sm.handle(key_repeat(Space, NONE, 4_200)),
        swallowed(None)
    );
    assert_eq!(esc_sm.handle(key_up(Space, NONE, 4_250)), swallowed(None));
}

#[test]
fn combo_fresh_press_after_a_missed_key_up_starts_a_new_hold() {
    let combo = HotkeyBinding::parse("Control+Space").unwrap();

    let mut after_modifier_first = machine(&combo);
    let events = feed(
        &mut after_modifier_first,
        &[
            press(LeftControl, LEFT_CONTROL, 1_000),
            key_down(Space, LEFT_CONTROL, 1_050),
            lift(LeftControl, NONE, 3_000),
        ],
    );
    assert_eq!(
        events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![Down, Up]
    );
    after_modifier_first.handle(press(LeftControl, LEFT_CONTROL, 9_000));
    assert_eq!(
        after_modifier_first.handle(key_down(Space, LEFT_CONTROL, 9_050)),
        swallowed(Some(event(Down, 9_050))),
        "a fresh Control+Space after Space's key-up was missed must start a hold"
    );
    assert_eq!(
        after_modifier_first.handle(key_up(Space, LEFT_CONTROL, 11_000)),
        swallowed(Some(event(Up, 11_000)))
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

fn with_paste_last(hold: &str, paste: &str) -> HotkeyStateMachine {
    let compile = |keys: &str| CompiledBinding::compile(&HotkeyBinding::parse(keys).unwrap());
    let shortcuts = CompiledShortcuts {
        hold: compile(hold).unwrap(),
        paste_last: Some(compile(paste).unwrap()),
        talk: None,
    };
    assert!(shortcuts.may_swallow());
    HotkeyStateMachine::from_compiled(shortcuts, HotkeyConfig::default())
}

#[test]
fn the_paste_shortcut_pastes_once_a_press_and_the_app_gets_none_of_it() {
    let both = LEFT_CONTROL.union(LEFT_COMMAND);
    let v = Letter('V');
    let mut sm = with_paste_last("Right Option", "Control+Command+V");
    assert_eq!(
        sm.handle(press(LeftControl, LEFT_CONTROL, 0)),
        passed_on(None)
    );
    sm.handle(press(PhysicalKey::LeftCommand, both, 10));
    for at in [20, 500] {
        let pasted = swallowed(Some(event(PasteLast, at)));
        assert_eq!(sm.handle(key_down(v, both, at)), pasted);
        assert_eq!(sm.handle(key_repeat(v, both, at + 100)), swallowed(None));
        assert_eq!(
            sm.handle(key_repeat(v, LEFT_COMMAND, at + 150)),
            swallowed(None)
        );
        assert_eq!(sm.handle(key_up(v, both, at + 200)), swallowed(None));
        assert!(!sm.is_active());
    }
    // Other keys and other modifiers are the app's.
    for modifiers in [NONE, LEFT_COMMAND, both.union(LEFT_SHIFT)] {
        assert_eq!(sm.handle(key_down(v, modifiers, 900)), passed_on(None));
        assert_eq!(sm.handle(key_up(v, modifiers, 910)), passed_on(None));
    }
    assert_eq!(sm.handle(key_down(Letter('C'), both, 950)), passed_on(None));
}

#[test]
fn the_paste_shortcut_and_hold_to_talk_stay_out_of_each_others_way() {
    let both = LEFT_CONTROL.union(LEFT_COMMAND);
    let v = Letter('V');
    let mut sm = with_paste_last("Option+Space", "Control+Command+V");
    // A hold goes on, whatever comes with the other shortcut.
    let held = sm.handle(key_down(Space, LEFT_OPTION, 0));
    assert_eq!(held, swallowed(Some(event(Down, 0))));
    let during = sm.handle(key_down(v, both, 100));
    assert_eq!(during, passed_on(None));
    assert!(sm.is_active());
    assert_eq!(sm.handle(key_up(v, both, 150)), passed_on(None));
    let done = sm.handle(key_up(Space, LEFT_OPTION, 900));
    assert_eq!(done.event, Some(event(Up, 900)));

    // The release came while the listener was off: the next letter is the app's again.
    let mut sm = with_paste_last("Right Option", "Control+Command+V");
    sm.handle(key_down(v, both, 1_000));
    assert_eq!(sm.reconcile_keyboard_state(1_100, |_| false), None);
    assert_eq!(sm.handle(key_up(v, NONE, 1_200)), passed_on(None));
    // The key of the paste does not count as held, so the next dictation starts.
    let next = sm.handle(press(RightOption, RIGHT_OPTION, 1_300));
    assert_eq!(next.event, Some(event(Down, 1_300)));
}

fn with_talk(hold: &str, talk: &str) -> HotkeyStateMachine {
    let compile = |keys: &str| CompiledBinding::compile(&HotkeyBinding::parse(keys).unwrap());
    let shortcuts = CompiledShortcuts {
        talk: Some(compile(talk).unwrap()),
        ..compile(hold).unwrap().into()
    };
    assert_eq!(shortcuts.may_swallow(), talk.contains('+'));
    HotkeyStateMachine::from_compiled(shortcuts, HotkeyConfig::default())
}

#[test]
fn the_talk_shortcut_is_held_like_hold_to_talk_and_beside_it() {
    const RIGHT_COMMAND: ModifierState = ModifierState::RIGHT_COMMAND;
    let command = PhysicalKey::RightCommand;
    let mut sm = with_talk("Right Option", "Right Command");
    // Twice in a row it is no double tap: it has no hands-free mode.
    for at in [0, 100] {
        let down = sm.handle(press(command, RIGHT_COMMAND, at));
        assert_eq!(down, passed_on(Some(event(TalkDown, at))));
        assert!(sm.is_active());
        let up = sm.handle(lift(command, NONE, at + 50));
        assert_eq!(up, passed_on(Some(event(Up, at + 50))));
        assert!(!sm.is_active());
    }
    // Right Command and C is a copy.
    sm.handle(press(command, RIGHT_COMMAND, 1_000));
    let copy = sm.handle(key_down(Letter('C'), RIGHT_COMMAND, 1_050));
    assert_eq!(copy, passed_on(Some(event(Cancel, 1_050))));
    sm.handle(key_up(Letter('C'), RIGHT_COMMAND, 1_100));
    let let_go = sm.handle(lift(command, NONE, 1_150));
    assert_eq!(let_go, passed_on(None));

    // Hold to talk works as ever, and the other key ends it without starting anything.
    let down = sm.handle(press(RightOption, RIGHT_OPTION, 2_000));
    assert_eq!(down.event, Some(event(Down, 2_000)));
    let both = RIGHT_OPTION.union(RIGHT_COMMAND);
    let other = sm.handle(press(command, both, 2_100));
    assert_eq!(other.event, Some(event(Cancel, 2_100)));
    assert_eq!(sm.handle(lift(command, RIGHT_OPTION, 2_200)).event, None);
    assert_eq!(sm.handle(lift(RightOption, NONE, 2_300)).event, None);
    // And the other way round.
    sm.handle(press(command, RIGHT_COMMAND, 3_000));
    let other = sm.handle(press(RightOption, both, 3_100));
    assert_eq!(other.event, Some(event(Cancel, 3_100)));
    sm.handle(lift(RightOption, RIGHT_COMMAND, 3_200));
    sm.handle(lift(command, NONE, 3_300));

    // The release was missed while the listener was off.
    sm.handle(press(command, RIGHT_COMMAND, 4_000));
    let missed = sm.reconcile_keyboard_state(4_500, |_| false);
    assert_eq!(missed, Some(event(Up, 4_500)));
    assert!(!sm.is_active());
}

#[test]
fn of_two_shortcuts_with_a_key_only_the_first_is_held() {
    let mut sm = with_talk("F9", "Control+Space");
    let (f9, space) = (Function(9), Space);
    let talk = sm.handle(key_down(space, LEFT_CONTROL, 0));
    assert_eq!(talk, swallowed(Some(event(TalkDown, 0))));
    assert_eq!(sm.handle(key_down(f9, NONE, 100)), swallowed(None));
    assert_eq!(sm.handle(key_up(f9, NONE, 200)), swallowed(None));
    let up = sm.handle(key_up(space, LEFT_CONTROL, 300));
    assert_eq!(up, swallowed(Some(event(Up, 300))));

    let down = sm.handle(key_down(f9, NONE, 1_000));
    assert_eq!(down.event, Some(event(Down, 1_000)));
    let talk = sm.handle(key_down(space, LEFT_CONTROL, 1_100));
    assert_eq!(talk, swallowed(None));
    assert_eq!(
        sm.handle(key_up(space, LEFT_CONTROL, 1_200)),
        swallowed(None)
    );
    assert_eq!(
        sm.handle(key_up(f9, NONE, 1_300)).event,
        Some(event(Up, 1_300))
    );
    let again = sm.handle(key_down(space, LEFT_CONTROL, 2_000));
    assert_eq!(again.event, Some(event(TalkDown, 2_000)));
}
