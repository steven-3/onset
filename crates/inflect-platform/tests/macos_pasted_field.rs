//! Reads real fields the way Onset does after a paste: AppKit's text view and text field, a
//! password field. The window stays behind all others and never takes the focus. A process may read
//! its own fields without the Accessibility permission. That leaves out web pages: WebKit shows
//! them from a process of its own. AppKit wants the main thread, which the test harness does not
//! give, so the checks run from `main`.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use inflect_core::{FieldNews, FieldRead, FieldText, PastedField};
    use inflect_platform::macos::ax;
    use inflect_platform::macos::pasted_field::AxPastedField;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSSecureTextField,
        NSTextField, NSTextView, NSWindow, NSWindowStyleMask,
    };
    use objc2_application_services::AXUIElement;
    use objc2_core_foundation::{CFRetained, CFRunLoop, kCFRunLoopDefaultMode};
    use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};
    use std::time::{Duration, Instant};

    const BEFORE: &str = "Hello. Please ask Katelyn 💡 about the keys.";
    const AFTER: &str = "Hello. Please ask Kaitlyn 💡 about the keys.";

    pub fn main() {
        let mtm = MainThreadMarker::new().expect("runs on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let frame = NSRect::new(NSPoint::new(-4000.0, 0.0), NSSize::new(400.0, 200.0));
        // SAFETY: Valid rect, style mask, and backing store on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // Behind every other window, and without taking the focus from the app in front.
        window.orderBack(None);
        app.finishLaunching();

        let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
        window.setContentView(Some(&view));
        window.makeFirstResponder(Some(&view));
        if the_field().is_none() {
            println!("pasted_field: SKIPPED, macOS shows no window while the display is asleep");
            return;
        }
        view.setString(&NSString::from_str(BEFORE));
        let told = follows_an_edit("text view", || edit(&view));
        assert!(told, "a text view tells about its changes");
        nothing_is_read_once_the_app_says_it_was_left(&app);

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame);
        window.setContentView(Some(&field));
        field.setStringValue(&NSString::from_str(BEFORE));
        window.makeFirstResponder(Some(&field));
        // SAFETY: `field` belongs to this window.
        let editor: Retained<NSTextView> =
            unsafe { window.fieldEditor_forObject(true, Some(&field)) }
                .and_then(|editor| editor.downcast::<NSTextView>().ok())
                .expect("the text field is being edited");
        follows_an_edit("text field", || edit(&editor));

        let secret = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), frame);
        window.setContentView(Some(&secret));
        secret.setStringValue(&NSString::from_str("hunter2"));
        window.makeFirstResponder(Some(&secret));
        let mut field = open().expect("the password field is there");
        assert_eq!(field.read(0..100), FieldRead::Left, "password field");
        assert!(field.read_after_leaving(0..100).is_none(), "password field");
        println!("password field: nothing read");

        assert!(!app.isActive(), "the test must not come to the front");
        println!("pasted_field: ok");
    }

    /// The system can still name the app as the one in front when the app itself has told that the
    /// user left it.
    fn nothing_is_read_once_the_app_says_it_was_left(app: &NSApplication) {
        #[link(name = "AppKit", kind = "framework")]
        unsafe extern "C" {
            fn NSAccessibilityPostNotification(element: &NSApplication, name: &NSString);
        }
        let mut field = open().expect("the window has a field");
        assert!(field.read_after_leaving(0..200).is_some(), "it can be read");
        // SAFETY: AppKit's function, with the types it takes, on the main thread.
        unsafe {
            NSAccessibilityPostNotification(app, &NSString::from_str("AXApplicationDeactivated"));
        }
        let left = wait_until(Duration::from_secs(3), || {
            field.wait(Duration::from_millis(50)) == FieldNews::Left
        });
        assert!(left, "the app told that it was left");
        assert!(
            field.read_after_leaving(0..200).is_none(),
            "read after the user left the app"
        );
        println!("app left: nothing read");
    }

    /// Reads the field, lets `edit` correct the name in it, and reads it again. Returns whether
    /// the app told about the change.
    fn follows_an_edit(kind: &str, edit: impl Fn()) -> bool {
        let mut field = open().expect("the window has a field");
        let ready = wait_until(Duration::from_secs(5), || {
            read(&mut field, 0..200).is_some()
        });
        assert!(ready, "{kind}: the field can be read");
        let whole = read(&mut field, 0..200).expect("read");
        assert!(whole.text == BEFORE, "{kind}: all of the text");
        assert!(whole.start == 0 && whole.at_end, "{kind}");

        // Only the part that was asked for, counted in UTF-16 units.
        let length = BEFORE.encode_utf16().count();
        let part = read(&mut field, 18..33).expect("read");
        assert!(part.text == "Katelyn 💡 abou", "{kind}: a part of the text");
        assert!(part.start == 18 && !part.at_end, "{kind}");
        let end = read(&mut field, length - 5..length + 90).expect("read");
        assert!(
            end.text == "keys." && end.at_end,
            "{kind}: the end of the text"
        );

        while field.wait(Duration::from_millis(50)) != FieldNews::Nothing {}
        let started = Instant::now();
        edit();
        let mut told = None;
        let seen = wait_until(Duration::from_secs(3), || {
            if field.wait(Duration::from_millis(50)) == FieldNews::Changed {
                told.get_or_insert(started.elapsed());
            }
            read(&mut field, 0..200).is_some_and(|field| field.text == AFTER)
        });
        assert!(seen, "{kind}: the correction is seen");
        let cursor = read(&mut field, 0..200).and_then(|field| field.cursor);
        assert_eq!(cursor, Some(25), "{kind}: the cursor is behind the name");

        let mut times: Vec<Duration> = (0..50)
            .map(|_| {
                let started = Instant::now();
                read(&mut field, 0..200);
                started.elapsed()
            })
            .collect();
        times.sort();
        println!(
            "{kind}: read, told of the change: {}, one read takes {:?} (longest {:?})",
            told.map_or("no".to_owned(), |after| format!("after {after:?}")),
            times[25],
            times[49],
        );
        told.is_some()
    }

    /// Writes the name anew as somebody typing over it does.
    fn edit(view: &NSTextView) {
        let range = NSRange::new(18, 7);
        let name = NSString::from_str("Kaitlyn");
        // SAFETY: A method of every text view, with the types it takes.
        let _: () = unsafe { msg_send![view, insertText: &*name, replacementRange: range] };
        view.setSelectedRange(NSRange::new(25, 0));
    }

    fn read(field: &mut AxPastedField, range: std::ops::Range<usize>) -> Option<FieldText> {
        match field.read(range) {
            FieldRead::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Runs the run loop until `is_so`, for at most `time`.
    fn wait_until(time: Duration, mut is_so: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + time;
        while !is_so() {
            if Instant::now() > until {
                return false;
            }
            // SAFETY: A constant of CoreFoundation.
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.02, false);
        }
        true
    }

    fn open() -> Option<AxPastedField> {
        Some(AxPastedField::of(the_field()?, own_pid()))
    }

    fn own_pid() -> i32 {
        std::process::id() as i32
    }

    /// The one field in the window. `AXFocusedUIElement` answers only for the app in front, and a
    /// test does not come to the front.
    fn the_field() -> Option<CFRetained<AXUIElement>> {
        // SAFETY: Valid pid and standard AX constructor.
        let app = unsafe { AXUIElement::new_application(own_pid()) };
        find_field(&app)
    }

    fn find_field(element: &AXUIElement) -> Option<CFRetained<AXUIElement>> {
        ax::copy_children(element).into_iter().find_map(|child| {
            let role = ax::copy_string_attribute(&child, "AXRole");
            match role.as_deref() {
                Some("AXTextArea" | "AXTextField") => Some(child),
                // While the display is asleep, an app has no window and is its own child.
                Some("AXApplication") => None,
                _ => find_field(&child),
            }
        })
    }
}
