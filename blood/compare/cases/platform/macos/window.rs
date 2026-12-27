//! Both sides read the same window of this process, on the main thread. It stays off the screen,
//! behind all others, and never takes the focus. A process may read its own windows without the
//! Accessibility permission. While the display is asleep macOS shows no window, and then nothing of
//! this is compared.

use crate::table::Module;
use inflect_core::{FieldRead, FieldText, PastedField};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSScrollView, NSSecureTextField,
    NSTextField, NSTextView, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{CFRetained, Type};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString, NSURL};
use open_platform::macos::{ax, page, pasted_field::AxPastedField, screen_text, secure_input};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Elements by their address. They live as long as this process.
#[derive(Clone, Serialize, Deserialize)]
struct Asked {
    field: u64,
    window: u64,
    budget_ms: u64,
    in_browser: bool,
    start: u64,
    end: u64,
}

fn at(address: u64) -> &'static AXUIElement {
    // SAFETY: `kept` made the address, and nothing gives those elements back.
    unsafe { &*(address as *const AXUIElement) }
}

fn kept(element: CFRetained<AXUIElement>) -> u64 {
    CFRetained::into_raw(element).as_ptr() as u64
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn text(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// The memory of this process as Activity Monitor counts it, in bytes.
fn footprint() -> u64 {
    // SAFETY: a struct of numbers, which the system fills in for this process.
    unsafe {
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        assert_eq!(libc::proc_pid_rusage(own_pid(), libc::RUSAGE_INFO_V4, (&raw mut usage).cast()), 0);
        usage.ri_phys_footprint
    }
}

fn own_pid() -> i32 {
    std::process::id() as i32
}

/// The first element below `element` that `is_it`.
fn find(element: &AXUIElement, is_it: &dyn Fn(&AXUIElement) -> bool) -> Option<CFRetained<AXUIElement>> {
    ax::copy_children(element).into_iter().find_map(|child| {
        if is_it(&child) {
            return Some(child);
        }
        // While the display is asleep, an app has no window and is its own child.
        let is_app = ax::copy_string_attribute(&child, "AXRole").as_deref() == Some("AXApplication");
        if is_app { None } else { find(&child, is_it) }
    })
}

fn is_field(element: &AXUIElement) -> bool {
    matches!(ax::copy_string_attribute(element, "AXRole").as_deref(), Some("AXTextArea" | "AXTextField"))
}

/// The only field, or the one with so many characters.
fn the_field(length: Option<i32>) -> Option<Asked> {
    // SAFETY: The id of this process.
    let app = unsafe { AXUIElement::new_application(own_pid()) };
    let field = find(&app, &|one| is_field(one) && length.is_none_or(|n| ax::copy_i32_attribute(one, "AXNumberOfCharacters") == Some(n)))?;
    let window = ax::copy_element_attribute(&field, "AXWindow")?;
    Some(Asked { field: kept(field), window: kept(window), budget_ms: 500, in_browser: false, start: 0, end: 200 })
}

fn told(text: FieldText) -> Value {
    json!({"text": text.text, "start": text.start, "at_end": text.at_end, "cursor": text.cursor})
}

fn pasted(asked: &Asked) -> Value {
    let mut field = AxPastedField::of(at(asked.field).retain(), own_pid());
    let range = asked.start as usize..asked.end as usize;
    let read = match field.read(range.clone()) {
        FieldRead::Text(text) => json!({"state": "text", "text": told(text)}),
        FieldRead::Unreadable => json!({"state": "unreadable", "text": null}),
        FieldRead::Left => json!({"state": "left", "text": null}),
    };
    json!({"read": read, "after_leaving": field.read_after_leaving(range).map(told), "cursor": field.cursor(), "is_told": field.is_told()})
}

struct Stage {
    mtm: MainThreadMarker,
    app: Retained<NSApplication>,
    window: Retained<NSWindow>,
}

impl Stage {
    fn new() -> Self {
        let mtm = MainThreadMarker::new().expect("runs on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        // SAFETY: Valid rect, style mask, and backing store on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm), rect(-4000.0, 0.0, 400.0, 400.0), NSWindowStyleMask::Titled, NSBackingStoreType::Buffered, false,
            )
        };
        window.setTitle(&text("Lease renewal"));
        window.orderBack(None);
        app.finishLaunching();
        Self { mtm, app, window }
    }

    fn view(&self, parent: &NSView) -> Retained<NSView> {
        let view = NSView::initWithFrame(NSView::alloc(self.mtm), rect(0.0, 0.0, 300.0, 100.0));
        view.setAccessibilityElement(true);
        view.setAccessibilityRole(Some(&text("AXGroup")));
        parent.addSubview(&view);
        view
    }

    fn content(&self) -> Retained<NSView> {
        let content = NSView::initWithFrame(NSView::alloc(self.mtm), rect(0.0, 0.0, 400.0, 400.0));
        self.window.setContentView(Some(&content));
        content
    }

    fn label(&self, words: &str, y: f64) -> Retained<NSTextField> {
        let label = NSTextField::labelWithString(&text(words), self.mtm);
        label.setFrame(rect(10.0, y, 380.0, 20.0));
        label
    }

    fn scrolling(&self, words: &str, y: f64) -> Retained<NSTextView> {
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(self.mtm), rect(0.0, y, 380.0, 90.0));
        let view = NSTextView::initWithFrame(NSTextView::alloc(self.mtm), rect(0.0, 0.0, 380.0, 90.0));
        view.setString(&text(words));
        scroll.setDocumentView(Some(&view));
        view
    }

    /// A text view, or the editor of a text field, as the only thing in the window.
    fn editor(&self, one_line: bool) -> Retained<NSTextView> {
        let frame = rect(0.0, 0.0, 400.0, 200.0);
        if !one_line {
            let view = NSTextView::initWithFrame(NSTextView::alloc(self.mtm), frame);
            self.window.setContentView(Some(&view));
            self.window.makeFirstResponder(Some(&view));
            return view;
        }
        let field = NSTextField::initWithFrame(NSTextField::alloc(self.mtm), frame);
        self.window.setContentView(Some(&field));
        self.window.makeFirstResponder(Some(&field));
        // SAFETY: `field` belongs to this window.
        unsafe { self.window.fieldEditor_forObject(true, Some(&field)) }
            .and_then(|editor| editor.downcast::<NSTextView>().ok())
            .expect("the text field is being edited")
    }
}

pub fn cases(module: &mut Module) {
    let stage = Stage::new();
    let first = stage.editor(false);
    if the_field(None).is_none() {
        println!("platform.macos.window: SKIPPED, macOS shows no window while the display is asleep");
        return;
    }
    drop(first);
    for (name, one_line) in [("text view", false), ("text field", true)] {
        fields(module, &stage, name, one_line);
    }
    follows(module, &stage);
    passwords(module, &stage);
    pages(module, &stage);
    window(module, &stage);
    assert!(!stage.app.isActive(), "the check must not come to the front");
}

fn fields(module: &mut Module, stage: &Stage, name: &str, one_line: bool) {
    let editor = stage.editor(one_line);
    let texts = [
        "", "The lamp is on.", "Lamp 💡", "💡.", "Hello. Please ask Katelyn 💡 about the keys.", "e\u{301} é ß", "One.\nTwo.", "One.\n", "One.\n\n",
    ];
    let mut states = Vec::new();
    for words in texts.iter().filter(|words| !one_line || !words.contains('\n')) {
        let length = words.encode_utf16().count();
        for cursor in 0..=length {
            states.push((*words, cursor, 0));
        }
        states.extend([(*words, 0, length), (*words, length / 2, length - length / 2)]);
    }
    let show = |&(words, cursor, selected): &(&str, usize, usize)| {
        editor.setString(&text(words));
        editor.setSelectedRange(NSRange::new(cursor, selected));
        the_field(None).expect("the window has a field")
    };
    module.case(&format!("before_cursor, {name}"), states.iter().map(show), |asked| {
        ax::char_before_cursor(at(asked.field), Duration::from_millis(asked.budget_ms))
    });
    let late = states.iter().take(5).map(show).map(|asked| Asked { budget_ms: 0, ..asked });
    module.case(&format!("before_cursor without time, {name}"), late, |asked| {
        ax::char_before_cursor(at(asked.field), Duration::from_millis(asked.budget_ms))
    });
    module.case(&format!("describe, {name}"), states.iter().take(4).map(show), |asked| described(asked));
    let ranges = states.iter().flat_map(|state| {
        let length = state.0.encode_utf16().count() as u64;
        [(0, 200), (1, 3), (length.saturating_sub(5), length + 90), (length + 3, length + 9), (4, 4)].map(|(start, end)| Asked { start, end, ..show(state) })
    });
    module.case(&format!("pasted, {name}"), ranges, pasted);
}

fn described(asked: &Asked) -> Value {
    let it = secure_input::describe(at(asked.field));
    let titled = ax::focused_window(own_pid(), Some(at(asked.field))).and_then(|(_, title)| title);
    json!({"element": {"role": it.role, "takes_passwords": it.takes_passwords, "is_editable": it.is_editable, "in_chromium": it.in_chromium, "in_web_page": it.in_web_page}, "title": titled})
}

/// Blood hears of an edit, sees the correction, and reads nothing once the app says that it was left.
/// `tests/macos_pasted_field.rs` asks the Rust the same.
fn follows(module: &mut Module, stage: &Stage) {
    let editor = stage.editor(false);
    editor.setString(&text("Please ask Katelyn."));
    let asked = the_field(None).expect("the window has a field");
    let id = module.answer("open", &serde_json::to_string(&asked).unwrap());
    let news = |module: &mut Module, wanted: &str| {
        let until = Instant::now() + Duration::from_secs(3);
        while module.answer("wait", &id) != wanted {
            assert!(Instant::now() < until, "Blood never heard {wanted}");
        }
    };
    news(module, "\"Nothing\"");
    let started = Instant::now();
    // SAFETY: A method of every text view, with the types it takes.
    let _: () = unsafe { msg_send![&*editor, insertText: &*text("Kaitlyn"), replacementRange: NSRange::new(11, 7)] };
    news(module, "\"Changed\"");
    let took = started.elapsed();
    assert!(module.answer("read", &id).contains("Please ask Kaitlyn."), "the correction is seen");
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        fn NSAccessibilityPostNotification(element: &NSApplication, name: &NSString);
    }
    // SAFETY: AppKit's function, with the types it takes, on the main thread.
    unsafe { NSAccessibilityPostNotification(&stage.app, &text("AXApplicationDeactivated")) };
    news(module, "\"Left\"");
    assert_eq!(module.answer("after_leaving", &id), "null", "read after the user left the app");
    assert_eq!(module.answer("forget", &id), "true");
    assert_eq!(module.answer("wait", &id), "\"Left\"", "a field that was given back");
    println!("platform.macos.window: Blood heard of an edit after {took:?}");
}

fn passwords(module: &mut Module, stage: &Stage) {
    let secret = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(stage.mtm), rect(0.0, 0.0, 400.0, 200.0));
    stage.window.setContentView(Some(&secret));
    secret.setStringValue(&text("hunter2"));
    stage.window.makeFirstResponder(Some(&secret));
    let asked = the_field(None).expect("the password field is there");
    module.case("describe, password field", [asked.clone()], described);
    module.case("pasted, password field", [asked.clone()], |asked| {
        let found = pasted(asked);
        assert_eq!(found["read"]["state"], "left");
        found
    });
    let said = module.answer("pasted, password field", &serde_json::to_string(&asked).unwrap());
    assert!(!said.contains("hunter"));
}

fn pages(module: &mut Module, stage: &Stage) {
    const MAIL: &str = "https://mail.google.com/mail/u/0/#inbox?compose=new";
    // The page, a few groups, a frame in it, a group, and the field.
    let area = stage.view(&stage.content());
    let frame = stage.view(&stage.view(&stage.view(&area)));
    let field = NSTextView::initWithFrame(NSTextView::alloc(stage.mtm), rect(0.0, 0.0, 300.0, 100.0));
    stage.view(&frame).addSubview(&field);
    let becomes = |view: &NSView, address: &str| {
        view.setAccessibilityRole(Some(&text("AXWebArea")));
        view.setAccessibilityURL(NSURL::URLWithString(&text(address)).as_deref());
    };
    let steps = (0..5).flat_map(|step| {
        match step {
            1 => stage.window.setAccessibilityDocument(Some(&text(MAIL))),
            2 => becomes(&area, MAIL),
            3 => becomes(&frame, "https://chat.google.com/frame"),
            4 => stage.window.setAccessibilityDocument(None),
            _ => {}
        }
        let asked = the_field(None).expect("the window has a field");
        [(true, 500), (false, 500), (true, 0)].map(|(in_browser, budget_ms)| Asked { in_browser, budget_ms, ..asked.clone() })
    });
    module.case("page", steps, |asked| {
        // This one is a browser to everybody, and no app has the other id.
        let app = if asked.in_browser { "com.apple.Safari" } else { "org.unknown.Workspace" };
        page::read(Some(app), Some(at(asked.field)), Some(at(asked.window)), Duration::from_millis(asked.budget_ms))
            .map(|page| json!({"in_browser": page.in_browser, "hosts": page.hosts}))
    });
}

fn window(module: &mut Module, stage: &Stage) {
    let content = stage.content();
    content.addSubview(&stage.label("From: Aoife Delacroix-Hume", 370.0));
    content.addSubview(&stage.label("The far corner", 340.0));
    // Not on the screen: below the window.
    content.addSubview(&stage.label("Hidden Hollow", -300.0));
    let secret = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(stage.mtm), rect(10.0, 310.0, 380.0, 20.0));
    secret.setStringValue(&text("hunter2hunter2"));
    content.addSubview(&secret);
    // A long text, of which some lines are visible.
    let long: String = (0..60_000).map(|i| format!("line {i} of the log\n")).collect();
    let log = stage.scrolling(&long, 200.0);
    content.addSubview(&log.enclosingScrollView().unwrap());
    content.addSubview(&stage.label("Kind regards, Ignatius", 120.0));
    let reply = stage.scrolling("Hi Aoife, thanks for  and the keys", 10.0);
    content.addSubview(&reply.enclosingScrollView().unwrap());
    stage.window.makeFirstResponder(Some(&reply));
    // The text views know what is visible once they are drawn.
    stage.window.display();
    let cursors = [(21, 0), (0, 0), (34, 0), (3, 5)].iter().map(|&(cursor, selected)| {
        reply.setSelectedRange(NSRange::new(cursor, selected));
        Asked { budget_ms: 5_000, ..the_field(Some(34)).expect("the reply is there") }
    });
    let read = |asked: &Asked, focused: Option<&AXUIElement>| {
        let text = screen_text::read_window(at(asked.window), focused, Instant::now() + Duration::from_millis(asked.budget_ms));
        json!({"before": text.before_cursor, "after": text.after_cursor, "pieces": text.pieces})
    };
    module.case("read_window", cursors, |asked| {
        let found = read(asked, Some(at(asked.field)));
        let all = found["pieces"].to_string();
        for shown in ["Aoife Delacroix-Hume", "Kind regards, Ignatius", "The far corner", "line 0 of the log"] {
            assert!(all.contains(shown), "{shown} is on the screen");
        }
        for hidden in ["hunter2", "Hidden Hollow", "line 59999 "] {
            assert!(!all.contains(hidden), "{hidden} must not be read");
        }
        found
    });
    let asked = Asked { budget_ms: 5_000, ..the_field(Some(34)).expect("the reply is there") };
    // More text on both sides of the cursor than is taken.
    let sentence = "Aoife keeps the keys 💡 in the drawer. ".repeat(40);
    reply.setString(&text(&sentence));
    reply.setSelectedRange(NSRange::new(900, 3));
    let long = the_field(Some(sentence.encode_utf16().count() as i32)).expect("the reply is there");
    module.case("read_window, long reply", [Asked { budget_ms: 5_000, ..long }], |asked| read(asked, Some(at(asked.field))));
    let once = serde_json::to_string(&asked).unwrap();
    let kept = |mut look: Box<dyn FnMut() + '_>| {
        (0..300).for_each(|_| look());
        let before = footprint();
        (0..3_000).for_each(|_| look());
        footprint().saturating_sub(before) / 1_024
    };
    let ours = kept(Box::new(|| drop(read(&asked, Some(at(asked.field))))));
    let theirs = kept(Box::new(|| drop(module.answer("read_window", &once))));
    println!("platform.macos.window: 3,000 looks keep {ours} KB in Rust, {theirs} KB in Blood");
    assert!(theirs < 3_000, "a look must not keep memory");
    module.case("read_window without a field", [asked.clone()], |asked| read(asked, None));
    module.case("read_window without time", [Asked { budget_ms: 0, ..asked }], |asked| read(asked, Some(at(asked.field))));
}

