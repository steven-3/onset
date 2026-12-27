use inflect_core::{HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyParseError, Modifier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhysicalKey {
    LeftControl,
    RightControl,
    LeftOption,
    RightOption,
    LeftShift,
    RightShift,
    LeftCommand,
    RightCommand,
    Fn,
    Escape,
    Space,
    Return,
    Tab,
    Delete,
    ForwardDelete,
    Letter(char),
    Digit(char),
    Function(u8),
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
    Minus,
    Equal,
    LeftBracket,
    RightBracket,
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    Grave,
    Other(u16),
}

impl PhysicalKey {
    pub fn from_binding_key(name: &str) -> Option<Self> {
        let trimmed = name.trim();
        if trimmed.len() == 1 {
            let ch = trimmed.chars().next()?;
            if ch.is_ascii_alphabetic() {
                return Some(Self::Letter(ch.to_ascii_uppercase()));
            }
            if ch.is_ascii_digit() {
                return Some(Self::Digit(ch));
            }
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(num) = lower.strip_prefix('f')
            && let Ok(n) = num.parse::<u8>()
            && (1..=20).contains(&n)
        {
            return Some(Self::Function(n));
        }
        match lower.as_str() {
            "space" => Some(Self::Space),
            "return" | "enter" => Some(Self::Return),
            "tab" => Some(Self::Tab),
            "delete" | "backspace" => Some(Self::Delete),
            "forwarddelete" => Some(Self::ForwardDelete),
            "left" => Some(Self::ArrowLeft),
            "right" => Some(Self::ArrowRight),
            "up" => Some(Self::ArrowUp),
            "down" => Some(Self::ArrowDown),
            "home" => Some(Self::Home),
            "end" => Some(Self::End),
            "pageup" => Some(Self::PageUp),
            "pagedown" => Some(Self::PageDown),
            "minus" => Some(Self::Minus),
            "equal" => Some(Self::Equal),
            "leftbracket" => Some(Self::LeftBracket),
            "rightbracket" => Some(Self::RightBracket),
            "backslash" => Some(Self::Backslash),
            "semicolon" => Some(Self::Semicolon),
            "quote" => Some(Self::Quote),
            "comma" => Some(Self::Comma),
            "period" => Some(Self::Period),
            "slash" => Some(Self::Slash),
            "grave" => Some(Self::Grave),
            _ => None,
        }
    }

    /// The other way round: the name a binding has for this key, if it can have it.
    pub fn binding_key(self) -> Option<String> {
        let name = match self {
            Self::Letter(letter) | Self::Digit(letter) => return Some(letter.to_string()),
            Self::Function(number) => return Some(format!("F{number}")),
            Self::Space => "Space",
            Self::Return => "Return",
            Self::Tab => "Tab",
            Self::Delete => "Delete",
            Self::ForwardDelete => "ForwardDelete",
            Self::ArrowLeft => "Left",
            Self::ArrowRight => "Right",
            Self::ArrowUp => "Up",
            Self::ArrowDown => "Down",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
            Self::Minus => "Minus",
            Self::Equal => "Equal",
            Self::LeftBracket => "LeftBracket",
            Self::RightBracket => "RightBracket",
            Self::Backslash => "Backslash",
            Self::Semicolon => "Semicolon",
            Self::Quote => "Quote",
            Self::Comma => "Comma",
            Self::Period => "Period",
            Self::Slash => "Slash",
            Self::Grave => "Grave",
            _ => return None,
        };
        Some(name.to_owned())
    }

    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            Self::LeftControl
                | Self::RightControl
                | Self::LeftOption
                | Self::RightOption
                | Self::LeftShift
                | Self::RightShift
                | Self::LeftCommand
                | Self::RightCommand
                | Self::Fn
        )
    }

    pub fn matches_modifier(self, modifier: Modifier) -> bool {
        match modifier {
            Modifier::Control => matches!(self, Self::LeftControl | Self::RightControl),
            Modifier::LeftControl => self == Self::LeftControl,
            Modifier::RightControl => self == Self::RightControl,
            Modifier::Option => matches!(self, Self::LeftOption | Self::RightOption),
            Modifier::LeftOption => self == Self::LeftOption,
            Modifier::RightOption => self == Self::RightOption,
            Modifier::Shift => matches!(self, Self::LeftShift | Self::RightShift),
            Modifier::LeftShift => self == Self::LeftShift,
            Modifier::RightShift => self == Self::RightShift,
            Modifier::Command => matches!(self, Self::LeftCommand | Self::RightCommand),
            Modifier::LeftCommand => self == Self::LeftCommand,
            Modifier::RightCommand => self == Self::RightCommand,
            Modifier::Fn => self == Self::Fn,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModifierState(u16);

impl ModifierState {
    pub const EMPTY: Self = Self(0);
    pub const LEFT_CONTROL: Self = Self(1 << 0);
    pub const RIGHT_CONTROL: Self = Self(1 << 1);
    pub const LEFT_OPTION: Self = Self(1 << 2);
    pub const RIGHT_OPTION: Self = Self(1 << 3);
    pub const LEFT_SHIFT: Self = Self(1 << 4);
    pub const RIGHT_SHIFT: Self = Self(1 << 5);
    pub const LEFT_COMMAND: Self = Self(1 << 6);
    pub const RIGHT_COMMAND: Self = Self(1 << 7);
    pub const FN: Self = Self(1 << 8);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn from_physical_key(key: PhysicalKey) -> Self {
        match key {
            PhysicalKey::LeftControl => Self::LEFT_CONTROL,
            PhysicalKey::RightControl => Self::RIGHT_CONTROL,
            PhysicalKey::LeftOption => Self::LEFT_OPTION,
            PhysicalKey::RightOption => Self::RIGHT_OPTION,
            PhysicalKey::LeftShift => Self::LEFT_SHIFT,
            PhysicalKey::RightShift => Self::RIGHT_SHIFT,
            PhysicalKey::LeftCommand => Self::LEFT_COMMAND,
            PhysicalKey::RightCommand => Self::RIGHT_COMMAND,
            PhysicalKey::Fn => Self::FN,
            _ => Self::EMPTY,
        }
    }

    pub const fn mask_for(modifier: Modifier) -> Self {
        match modifier {
            Modifier::Control => Self::LEFT_CONTROL.union(Self::RIGHT_CONTROL),
            Modifier::LeftControl => Self::LEFT_CONTROL,
            Modifier::RightControl => Self::RIGHT_CONTROL,
            Modifier::Option => Self::LEFT_OPTION.union(Self::RIGHT_OPTION),
            Modifier::LeftOption => Self::LEFT_OPTION,
            Modifier::RightOption => Self::RIGHT_OPTION,
            Modifier::Shift => Self::LEFT_SHIFT.union(Self::RIGHT_SHIFT),
            Modifier::LeftShift => Self::LEFT_SHIFT,
            Modifier::RightShift => Self::RIGHT_SHIFT,
            Modifier::Command => Self::LEFT_COMMAND.union(Self::RIGHT_COMMAND),
            Modifier::LeftCommand => Self::LEFT_COMMAND,
            Modifier::RightCommand => Self::RIGHT_COMMAND,
            Modifier::Fn => Self::FN,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEventKind {
    KeyDown,
    KeyUp,
    ModifierChanged { pressed: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInput {
    pub kind: KeyEventKind,
    pub key: PhysicalKey,
    pub modifiers: ModifierState,
    pub is_repeat: bool,
    pub monotonic_ms: u64,
    pub epoch_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyConfig {
    pub max_tap_duration_ms: u64,
    pub double_tap_window_ms: u64,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            max_tap_duration_ms: 300,
            double_tap_window_ms: 350,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchDecision {
    pub event: Option<HotkeyEvent>,
    pub swallow: bool,
}

const MAX_COMBO_MODIFIERS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompiledBinding {
    ModifierOnly(Modifier),
    Combo {
        modifiers: [Modifier; MAX_COMBO_MODIFIERS],
        modifier_len: u8,
        key: PhysicalKey,
        requires_fn: bool,
    },
}

impl CompiledBinding {
    pub fn compile(binding: &HotkeyBinding) -> std::result::Result<Self, HotkeyParseError> {
        binding.validate()?;
        match &binding.key {
            None => Ok(Self::ModifierOnly(binding.modifiers[0])),
            Some(raw_key) => {
                let key = PhysicalKey::from_binding_key(raw_key)
                    .ok_or_else(|| HotkeyParseError::UnknownToken(raw_key.clone()))?;
                if binding.modifiers.len() > MAX_COMBO_MODIFIERS {
                    return Err(HotkeyParseError::UnknownToken(raw_key.clone()));
                }
                let mut modifiers = [Modifier::Fn; MAX_COMBO_MODIFIERS];
                for (slot, &m) in modifiers.iter_mut().zip(binding.modifiers.iter()) {
                    *slot = m;
                }
                let requires_fn = binding.modifiers.contains(&Modifier::Fn);
                Ok(Self::Combo {
                    modifiers,
                    modifier_len: binding.modifiers.len() as u8,
                    key,
                    requires_fn,
                })
            }
        }
    }

    pub fn is_modifier_only(&self) -> bool {
        matches!(self, Self::ModifierOnly(_))
    }

    fn combo_modifiers_match(&self, state: ModifierState) -> bool {
        let Self::Combo {
            modifiers,
            modifier_len,
            requires_fn,
            ..
        } = self
        else {
            return false;
        };

        let effective = if *requires_fn {
            state
        } else {
            state.without(ModifierState::FN)
        };

        let mut allowed = ModifierState::EMPTY;
        for &required in &modifiers[..usize::from(*modifier_len)] {
            let mask = ModifierState::mask_for(required);
            if !effective.intersects(mask) {
                return false;
            }
            allowed = allowed.union(mask);
        }

        effective.without(allowed).is_empty()
    }

    fn is_physically_down(&self, is_key_down: &mut impl FnMut(PhysicalKey) -> bool) -> bool {
        match self {
            Self::ModifierOnly(target) => modifier_is_physically_down(*target, is_key_down),
            Self::Combo {
                modifiers,
                modifier_len,
                key,
                ..
            } => {
                is_key_down(*key)
                    && modifiers[..usize::from(*modifier_len)]
                        .iter()
                        .all(|&m| modifier_is_physically_down(m, is_key_down))
            }
        }
    }
}

/// The shortcuts a listener hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompiledShortcuts {
    pub hold: CompiledBinding,
    /// Pastes the last dictation, while that is on.
    pub paste_last: Option<CompiledBinding>,
    /// Held to talk to Onset, while that is on.
    pub talk: Option<CompiledBinding>,
}

impl From<CompiledBinding> for CompiledShortcuts {
    fn from(hold: CompiledBinding) -> Self {
        Self {
            hold,
            paste_last: None,
            talk: None,
        }
    }
}

impl CompiledShortcuts {
    /// Whether one of them has a key that the app in front must not get.
    pub fn may_swallow(&self) -> bool {
        !self.hold.is_modifier_only()
            || self.paste_last.is_some()
            || self.talk.is_some_and(|talk| !talk.is_modifier_only())
    }
}

fn modifier_is_physically_down(
    modifier: Modifier,
    is_key_down: &mut impl FnMut(PhysicalKey) -> bool,
) -> bool {
    match modifier {
        Modifier::Control => {
            is_key_down(PhysicalKey::LeftControl) || is_key_down(PhysicalKey::RightControl)
        }
        Modifier::LeftControl => is_key_down(PhysicalKey::LeftControl),
        Modifier::RightControl => is_key_down(PhysicalKey::RightControl),
        Modifier::Option => {
            is_key_down(PhysicalKey::LeftOption) || is_key_down(PhysicalKey::RightOption)
        }
        Modifier::LeftOption => is_key_down(PhysicalKey::LeftOption),
        Modifier::RightOption => is_key_down(PhysicalKey::RightOption),
        Modifier::Shift => {
            is_key_down(PhysicalKey::LeftShift) || is_key_down(PhysicalKey::RightShift)
        }
        Modifier::LeftShift => is_key_down(PhysicalKey::LeftShift),
        Modifier::RightShift => is_key_down(PhysicalKey::RightShift),
        Modifier::Command => {
            is_key_down(PhysicalKey::LeftCommand) || is_key_down(PhysicalKey::RightCommand)
        }
        Modifier::LeftCommand => is_key_down(PhysicalKey::LeftCommand),
        Modifier::RightCommand => is_key_down(PhysicalKey::RightCommand),
        Modifier::Fn => is_key_down(PhysicalKey::Fn),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoldState {
    Idle,
    Active {
        down_monotonic_ms: u64,
        is_double_tap: bool,
    },
    Suppressed,
}

#[derive(Debug, Clone, Default)]
struct HeldKeys {
    slots: [Option<PhysicalKey>; 16],
}

impl HeldKeys {
    fn insert(&mut self, key: PhysicalKey) {
        if self.slots.contains(&Some(key)) {
            return;
        }
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(key);
        }
    }

    fn remove(&mut self, key: PhysicalKey) {
        for slot in &mut self.slots {
            if *slot == Some(key) {
                *slot = None;
            }
        }
    }

    fn forget_released(&mut self, mut is_key_down: impl FnMut(PhysicalKey) -> bool) {
        for slot in &mut self.slots {
            if slot.is_some_and(|key| !is_key_down(key)) {
                *slot = None;
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    fn clear(&mut self) {
        self.slots = [None; 16];
    }
}

#[derive(Debug, Clone)]
pub struct HotkeyStateMachine {
    binding: CompiledBinding,
    paste_last: Option<CompiledBinding>,
    /// The key of `paste_last` has pasted and is still down. Its repeats and its release are kept
    /// from the app as well.
    paste_last_key_down: bool,
    config: HotkeyConfig,
    state: HoldState,
    last_tap_up_monotonic_ms: Option<u64>,
    held_keys: HeldKeys,
    /// The same for the shortcut that talks to Onset. Only one of the two is held at a time.
    talk: Option<Box<Self>>,
}

impl HotkeyStateMachine {
    pub fn new(
        binding: &HotkeyBinding,
        config: HotkeyConfig,
    ) -> std::result::Result<Self, HotkeyParseError> {
        let compiled = CompiledBinding::compile(binding)?;
        Ok(Self {
            binding: compiled,
            paste_last: None,
            paste_last_key_down: false,
            config,
            state: HoldState::Idle,
            last_tap_up_monotonic_ms: None,
            held_keys: HeldKeys::default(),
            talk: None,
        })
    }

    pub fn from_compiled(shortcuts: impl Into<CompiledShortcuts>, config: HotkeyConfig) -> Self {
        let shortcuts = shortcuts.into();
        Self {
            binding: shortcuts.hold,
            paste_last: shortcuts.paste_last,
            paste_last_key_down: false,
            config,
            state: HoldState::Idle,
            last_tap_up_monotonic_ms: None,
            held_keys: HeldKeys::default(),
            talk: Self::for_talk(shortcuts.talk, config),
        }
    }

    fn for_talk(binding: Option<CompiledBinding>, config: HotkeyConfig) -> Option<Box<Self>> {
        binding.map(|binding| Box::new(Self::from_compiled(binding, config)))
    }

    pub fn is_modifier_only(&self) -> bool {
        self.binding.is_modifier_only()
    }

    /// Hold to talk is held, or the shortcut that talks to Onset.
    pub fn is_active(&self) -> bool {
        self.is_held() || self.talk.as_ref().is_some_and(|talk| talk.is_held())
    }

    fn is_held(&self) -> bool {
        matches!(self.state, HoldState::Active { .. })
    }

    /// Another shortcut is held already, so this one waits for its release.
    fn suppress(&mut self) {
        self.state = HoldState::Suppressed;
        self.last_tap_up_monotonic_ms = None;
    }

    pub fn apply_compiled(&mut self, shortcuts: impl Into<CompiledShortcuts>) {
        let shortcuts = shortcuts.into();
        self.binding = shortcuts.hold;
        self.paste_last = shortcuts.paste_last;
        self.paste_last_key_down = false;
        self.state = HoldState::Idle;
        self.last_tap_up_monotonic_ms = None;
        self.held_keys.clear();
        self.talk = Self::for_talk(shortcuts.talk, self.config);
    }

    pub fn update_binding(
        &mut self,
        binding: &HotkeyBinding,
    ) -> std::result::Result<(), HotkeyParseError> {
        let compiled = CompiledBinding::compile(binding)?;
        self.apply_compiled(compiled);
        Ok(())
    }

    /// Reconciles internal held state against the real physical keyboard state
    /// after events may have been missed (for example, while the event tap was
    /// disabled or the system slept). Emits `Up` if the shortcut was active and
    /// is no longer physically held.
    pub fn reconcile_keyboard_state(
        &mut self,
        at_ms: u64,
        mut is_key_down: impl FnMut(PhysicalKey) -> bool,
    ) -> Option<HotkeyEvent> {
        let talk_released = self.talk.as_mut().and_then(|talk| {
            talk.reconcile_keyboard_state(at_ms, &mut is_key_down as &mut dyn FnMut(_) -> _)
        });
        self.held_keys.forget_released(&mut is_key_down);
        if let Some(CompiledBinding::Combo { key, .. }) = self.paste_last {
            self.paste_last_key_down &= is_key_down(key);
        }

        let shortcut_down = self.binding.is_physically_down(&mut is_key_down);
        let key_still_down = match self.binding {
            CompiledBinding::Combo { key, .. } => is_key_down(key),
            CompiledBinding::ModifierOnly(_) => shortcut_down,
        };
        match self.state {
            HoldState::Active { .. } if !shortcut_down => {
                self.state = if key_still_down {
                    HoldState::Suppressed
                } else {
                    HoldState::Idle
                };
                self.last_tap_up_monotonic_ms = None;
                Some(HotkeyEvent {
                    kind: HotkeyEventKind::Up,
                    at_ms,
                })
            }
            HoldState::Suppressed if !key_still_down => {
                self.state = HoldState::Idle;
                talk_released
            }
            _ => talk_released,
        }
    }

    /// Like [`Self::handle`], for a listener that can miss a release. A key it
    /// still counts as held blocks a modifier shortcut, so before the shortcut
    /// is turned down for one, the keyboard is asked whether it is really down.
    pub fn handle_checked(
        &mut self,
        input: KeyInput,
        mut is_key_down: impl FnMut(PhysicalKey) -> bool,
    ) -> DispatchDecision {
        if matches!(input.kind, KeyEventKind::ModifierChanged { pressed: true }) {
            self.held_keys.forget_released(&mut is_key_down);
            if let Some(talk) = &mut self.talk {
                talk.held_keys.forget_released(is_key_down);
            }
        }
        self.handle(input)
    }

    pub fn handle(&mut self, input: KeyInput) -> DispatchDecision {
        let Some(mut talk) = self.talk.take() else {
            return self.handle_own(input);
        };
        let (held, talked) = (self.is_held(), talk.is_held());
        let mut hold = self.handle_own(input);
        let mut other = talk.handle_own(input);
        if talk.is_held() && !talked && self.is_held() {
            talk.suppress();
            other.event = None;
        } else if self.is_held() && !held && talk.is_held() {
            self.suppress();
            hold.event = None;
        }
        self.talk = Some(talk);
        let of_talk = |event: HotkeyEvent| HotkeyEvent {
            kind: match event.kind {
                HotkeyEventKind::Down | HotkeyEventKind::DoubleTap => HotkeyEventKind::TalkDown,
                other => other,
            },
            ..event
        };
        DispatchDecision {
            event: hold.event.or(other.event.map(of_talk)),
            swallow: hold.swallow || other.swallow,
        }
    }

    fn handle_own(&mut self, input: KeyInput) -> DispatchDecision {
        match input.kind {
            KeyEventKind::KeyDown => self.handle_key_down(input),
            KeyEventKind::KeyUp => self.handle_key_up(input),
            KeyEventKind::ModifierChanged { pressed } => self.handle_modifier(input, pressed),
        }
    }

    fn handle_key_down(&mut self, input: KeyInput) -> DispatchDecision {
        if input.key == PhysicalKey::Escape {
            if input.is_repeat {
                return DispatchDecision {
                    event: None,
                    swallow: false,
                };
            }
            self.last_tap_up_monotonic_ms = None;
            if matches!(self.state, HoldState::Active { .. }) {
                self.state = HoldState::Suppressed;
            }
            return DispatchDecision {
                event: Some(HotkeyEvent {
                    kind: HotkeyEventKind::Cancel,
                    at_ms: input.epoch_ms,
                }),
                swallow: false,
            };
        }

        if !input.is_repeat {
            self.held_keys.insert(input.key);
        }
        if let Some(decision) = self.paste_last_key(input) {
            return decision;
        }

        match &self.binding {
            CompiledBinding::ModifierOnly(_) => {
                self.last_tap_up_monotonic_ms = None;
                if matches!(self.state, HoldState::Active { .. }) {
                    self.state = HoldState::Suppressed;
                    return DispatchDecision {
                        event: Some(HotkeyEvent {
                            kind: HotkeyEventKind::Cancel,
                            at_ms: input.epoch_ms,
                        }),
                        swallow: false,
                    };
                }
                DispatchDecision {
                    event: None,
                    swallow: false,
                }
            }
            CompiledBinding::Combo { key, .. } => {
                let target_key = *key;
                if input.key != target_key {
                    self.last_tap_up_monotonic_ms = None;
                    return DispatchDecision {
                        event: None,
                        swallow: false,
                    };
                }

                let modifiers_match = self.binding.combo_modifiers_match(input.modifiers);
                if input.is_repeat {
                    let swallow = modifiers_match
                        || matches!(self.state, HoldState::Active { .. } | HoldState::Suppressed);
                    return DispatchDecision {
                        event: None,
                        swallow,
                    };
                }

                if !modifiers_match {
                    self.last_tap_up_monotonic_ms = None;
                    if self.state == HoldState::Suppressed {
                        self.state = HoldState::Idle;
                    }
                    return DispatchDecision {
                        event: None,
                        swallow: false,
                    };
                }

                if matches!(self.state, HoldState::Active { .. }) {
                    return DispatchDecision {
                        event: None,
                        swallow: true,
                    };
                }

                let event = self.enter_active(input);
                DispatchDecision {
                    event: Some(event),
                    swallow: true,
                }
            }
        }
    }

    fn handle_key_up(&mut self, input: KeyInput) -> DispatchDecision {
        self.held_keys.remove(input.key);
        if let Some(decision) = self.paste_last_key(input) {
            return decision;
        }

        if input.key == PhysicalKey::Escape {
            return DispatchDecision {
                event: None,
                swallow: false,
            };
        }

        if let CompiledBinding::Combo { key, .. } = self.binding
            && input.key == key
        {
            return match self.state {
                HoldState::Active {
                    down_monotonic_ms,
                    is_double_tap,
                } => {
                    let event = self.leave_active(down_monotonic_ms, is_double_tap, input);
                    DispatchDecision {
                        event: Some(event),
                        swallow: true,
                    }
                }
                HoldState::Suppressed => {
                    self.state = HoldState::Idle;
                    DispatchDecision {
                        event: None,
                        swallow: true,
                    }
                }
                HoldState::Idle => DispatchDecision {
                    event: None,
                    swallow: false,
                },
            };
        }

        DispatchDecision {
            event: None,
            swallow: false,
        }
    }

    /// What the key of the paste shortcut does. `None` when this is another key, or that key
    /// without its modifiers. While hold to talk is held, every key stays what it is without the
    /// paste shortcut.
    fn paste_last_key(&mut self, input: KeyInput) -> Option<DispatchDecision> {
        let shortcut = self.paste_last?;
        let CompiledBinding::Combo { key, .. } = shortcut else {
            return None;
        };
        if input.key != key {
            return None;
        }
        let swallow = |event| {
            Some(DispatchDecision {
                event,
                swallow: true,
            })
        };
        match input.kind {
            KeyEventKind::KeyUp if self.paste_last_key_down => {
                self.paste_last_key_down = false;
                swallow(None)
            }
            KeyEventKind::KeyDown if input.is_repeat && self.paste_last_key_down => swallow(None),
            KeyEventKind::KeyDown
                if !input.is_repeat
                    && !self.is_held()
                    && shortcut.combo_modifiers_match(input.modifiers) =>
            {
                self.paste_last_key_down = true;
                self.last_tap_up_monotonic_ms = None;
                swallow(Some(HotkeyEvent {
                    kind: HotkeyEventKind::PasteLast,
                    at_ms: input.epoch_ms,
                }))
            }
            _ => None,
        }
    }

    fn handle_modifier(&mut self, input: KeyInput, pressed: bool) -> DispatchDecision {
        match self.binding {
            CompiledBinding::ModifierOnly(target) => {
                let is_target = input.key.matches_modifier(target);
                let key_bit = ModifierState::from_physical_key(input.key);

                if pressed {
                    if is_target {
                        let other_modifiers = input.modifiers.without(key_bit);
                        if self.state == HoldState::Idle
                            && other_modifiers.is_empty()
                            && self.held_keys.is_empty()
                        {
                            let event = self.enter_active(input);
                            return DispatchDecision {
                                event: Some(event),
                                swallow: false,
                            };
                        }
                        if matches!(self.state, HoldState::Active { .. })
                            && !other_modifiers.is_empty()
                        {
                            self.state = HoldState::Suppressed;
                            self.last_tap_up_monotonic_ms = None;
                            return DispatchDecision {
                                event: Some(HotkeyEvent {
                                    kind: HotkeyEventKind::Cancel,
                                    at_ms: input.epoch_ms,
                                }),
                                swallow: false,
                            };
                        }
                        if !other_modifiers.is_empty() {
                            self.last_tap_up_monotonic_ms = None;
                        }
                    } else {
                        self.last_tap_up_monotonic_ms = None;
                        if matches!(self.state, HoldState::Active { .. }) {
                            self.state = HoldState::Suppressed;
                            return DispatchDecision {
                                event: Some(HotkeyEvent {
                                    kind: HotkeyEventKind::Cancel,
                                    at_ms: input.epoch_ms,
                                }),
                                swallow: false,
                            };
                        }
                    }
                } else if is_target {
                    match self.state {
                        HoldState::Active {
                            down_monotonic_ms,
                            is_double_tap,
                        } => {
                            let event = self.leave_active(down_monotonic_ms, is_double_tap, input);
                            return DispatchDecision {
                                event: Some(event),
                                swallow: false,
                            };
                        }
                        HoldState::Suppressed => {
                            if !input.modifiers.intersects(ModifierState::mask_for(target)) {
                                self.state = HoldState::Idle;
                            }
                        }
                        HoldState::Idle => {}
                    }
                }
            }
            CompiledBinding::Combo { .. } => {
                if !pressed
                    && !self.binding.combo_modifiers_match(input.modifiers)
                    && let HoldState::Active {
                        down_monotonic_ms,
                        is_double_tap,
                    } = self.state
                {
                    let event = self.leave_active(down_monotonic_ms, is_double_tap, input);
                    self.state = HoldState::Suppressed;
                    return DispatchDecision {
                        event: Some(event),
                        swallow: false,
                    };
                }
            }
        }

        DispatchDecision {
            event: None,
            swallow: false,
        }
    }

    fn enter_active(&mut self, input: KeyInput) -> HotkeyEvent {
        let is_double_tap = self.last_tap_up_monotonic_ms.is_some_and(|prev_up| {
            input.monotonic_ms >= prev_up
                && input.monotonic_ms - prev_up <= self.config.double_tap_window_ms
        });
        self.last_tap_up_monotonic_ms = None;
        self.state = HoldState::Active {
            down_monotonic_ms: input.monotonic_ms,
            is_double_tap,
        };
        HotkeyEvent {
            kind: if is_double_tap {
                HotkeyEventKind::DoubleTap
            } else {
                HotkeyEventKind::Down
            },
            at_ms: input.epoch_ms,
        }
    }

    fn leave_active(
        &mut self,
        down_monotonic_ms: u64,
        is_double_tap: bool,
        input: KeyInput,
    ) -> HotkeyEvent {
        self.state = HoldState::Idle;
        let duration_ms = input.monotonic_ms.saturating_sub(down_monotonic_ms);
        if !is_double_tap && duration_ms <= self.config.max_tap_duration_ms {
            self.last_tap_up_monotonic_ms = Some(input.monotonic_ms);
        } else {
            self.last_tap_up_monotonic_ms = None;
        }
        HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: input.epoch_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. Shortcut released while tap was disabled leaves state machine stuck in Active (app keeps recording).
    // 2. Shortcut still physically held during tap re-enable spuriously emits Up and cuts off recording.
    // 3. Combo binding fails to detect release when either the trigger key or a required modifier is up.
    // 4. Suppressed shortcut whose release was missed stays permanently stuck in Suppressed.
    // 5. Unrelated non-shortcut key released while tap was off stays stuck in held_keys, blocking future modifier-only presses.
    // 6. Reconciled release accidentally arms double-tap window for the next press.

    fn mod_input(
        key: PhysicalKey,
        pressed: bool,
        modifiers: ModifierState,
        at_ms: u64,
    ) -> KeyInput {
        KeyInput {
            kind: KeyEventKind::ModifierChanged { pressed },
            key,
            modifiers,
            is_repeat: false,
            monotonic_ms: at_ms,
            epoch_ms: at_ms,
        }
    }

    #[test]
    fn reconcile_emits_release_when_modifier_shortcut_released_while_tap_disabled() {
        let mut sm =
            HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default())
                .unwrap();

        let down = sm.handle(mod_input(
            PhysicalKey::RightOption,
            true,
            ModifierState::RIGHT_OPTION,
            1_000,
        ));
        assert_eq!(down.event.map(|e| e.kind), Some(HotkeyEventKind::Down));
        assert!(sm.is_active());

        // Still held on re-enable -> no spurious release.
        let still_held = sm.reconcile_keyboard_state(1_100, |k| k == PhysicalKey::RightOption);
        assert_eq!(still_held, None);
        assert!(sm.is_active());

        // Released while tap disabled -> synthetic Up emitted.
        let released = sm.reconcile_keyboard_state(1_200, |_| false);
        assert_eq!(
            released,
            Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 1_200,
            })
        );
        assert!(!sm.is_active());

        // Next press shortly after must start a normal Hold (not DoubleTap).
        let next = sm.handle(mod_input(
            PhysicalKey::RightOption,
            true,
            ModifierState::RIGHT_OPTION,
            1_250,
        ));
        assert_eq!(next.event.map(|e| e.kind), Some(HotkeyEventKind::Down));
    }

    #[test]
    fn reconcile_handles_combo_suppressed_and_stuck_held_keys() {
        let combo = HotkeyBinding::parse("Option+Space").unwrap();
        let mut sm = HotkeyStateMachine::new(&combo, HotkeyConfig::default()).unwrap();

        let down = sm.handle(KeyInput {
            kind: KeyEventKind::KeyDown,
            key: PhysicalKey::Space,
            modifiers: ModifierState::LEFT_OPTION,
            is_repeat: false,
            monotonic_ms: 100,
            epoch_ms: 100,
        });
        assert_eq!(down.event.map(|e| e.kind), Some(HotkeyEventKind::Down));

        // Space still down, Option still down -> stays Active.
        assert_eq!(
            sm.reconcile_keyboard_state(150, |k| matches!(
                k,
                PhysicalKey::Space | PhysicalKey::LeftOption
            )),
            None
        );

        // Option released while Space still down -> emits Up.
        assert_eq!(
            sm.reconcile_keyboard_state(200, |k| k == PhysicalKey::Space),
            Some(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: 200,
            })
        );

        // Modifier-only suppressed by unrelated key whose release was missed.
        let mut mod_sm =
            HotkeyStateMachine::new(&HotkeyBinding::right_option(), HotkeyConfig::default())
                .unwrap();
        let _ = mod_sm.handle(mod_input(
            PhysicalKey::RightOption,
            true,
            ModifierState::RIGHT_OPTION,
            1_000,
        ));
        let _ = mod_sm.handle(KeyInput {
            kind: KeyEventKind::KeyDown,
            key: PhysicalKey::Letter('A'),
            modifiers: ModifierState::RIGHT_OPTION,
            is_repeat: false,
            monotonic_ms: 1_050,
            epoch_ms: 1_050,
        });
        // Both RightOption and 'A' were released while tap was disabled.
        assert_eq!(mod_sm.reconcile_keyboard_state(1_200, |_| false), None);

        // Next RightOption press must now succeed cleanly.
        let next = mod_sm.handle(mod_input(
            PhysicalKey::RightOption,
            true,
            ModifierState::RIGHT_OPTION,
            1_500,
        ));
        assert_eq!(next.event.map(|e| e.kind), Some(HotkeyEventKind::Down));
    }
}
