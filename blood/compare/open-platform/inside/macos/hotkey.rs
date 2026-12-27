/// The callback of the tap with everything around it but a tap, which would hear the keys of
/// whoever sits here.
pub struct Pretend {
    slot: Box<Option<TapContext>>,
    told: Arc<Mutex<Vec<HotkeyEventKind>>>,
}

pub fn pretend(hold: &HotkeyBinding, paste: Option<&HotkeyBinding>, talk: Option<&HotkeyBinding>) -> Pretend {
    let shortcuts = CompiledShortcuts {
        hold: compile(hold).unwrap(),
        paste_last: paste.map(|keys| compile(keys).unwrap()),
        talk: talk.map(|keys| compile(keys).unwrap()),
    };
    let mut source = CFRunLoopSourceContext {
        version: 0,
        info: ptr::null_mut(),
        retain: None,
        release: None,
        copyDescription: None,
        equal: None,
        hash: None,
        schedule: None,
        cancel: None,
        perform: None,
    };
    let told = Arc::new(Mutex::new(Vec::new()));
    let news = Arc::clone(&told);
    let slot = Box::new(Some(TapContext {
        // SAFETY: a port that nothing is sent to, and a source that no loop runs.
        tap: unsafe { CFMachPort::new(None, None, ptr::null_mut(), ptr::null_mut()) }.unwrap(),
        hook_source: unsafe { CFRunLoopSource::new(None, 0, &mut source) }.unwrap(),
        tap_kind: HotkeyTapKind::Active,
        swallow_enabled: true,
        state_machine: HotkeyStateMachine::from_compiled(shortcuts, HotkeyConfig::default()),
        shared_binding: Arc::new(SharedBinding {
            compiled: Mutex::new(shortcuts),
            generation: AtomicU64::new(0),
        }),
        local_generation: 0,
        callback: Arc::new(move |event, _| news.lock().unwrap().push(event.kind)),
        signals: Arc::new(TapSignals::new()),
        hooks: HotkeyTapHooks::default(),
        startup_ready: None,
        exit_state: Arc::new(LoopExitState::new()),
    }));
    Pretend { slot, told }
}

impl Pretend {
    pub fn passes(&mut self, event: &CGEvent, kind: u32) -> bool {
        let info = (&mut *self.slot as *mut Option<TapContext>).cast::<c_void>();
        // SAFETY: `info` is the context that `tap_callback` expects, and nobody else uses it.
        !unsafe { tap_callback(ptr::null_mut(), CGEventType(kind), NonNull::from(event), info) }.is_null()
    }

    pub fn told(&self) -> Vec<HotkeyEventKind> {
        std::mem::take(&mut self.told.lock().unwrap())
    }
}
