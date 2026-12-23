//! Reads the character before the cursor in real AppKit fields. A process may read its own fields
//! without the Accessibility permission, so this needs none. AppKit wants the main thread, which
//! the test harness does not give, so the checks run from `main`.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use inflect_platform::macos::ax;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSTextField, NSTextView,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_application_services::AXUIElement;
    use objc2_core_foundation::CFRetained;
    use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};
    use std::time::Duration;

    const BUDGET: Duration = Duration::from_millis(500);

    pub fn main() {
        let mtm = MainThreadMarker::new().expect("runs on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let frame = NSRect::new(NSPoint::new(-4000.0, 0.0), NSSize::new(300.0, 100.0));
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
            println!(
                "char_before_cursor: SKIPPED, macOS shows no window while the display is asleep"
            );
            return;
        }
        reads_what_stands_before_the_cursor(&view, "text view");

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame);
        window.setContentView(Some(&field));
        window.makeFirstResponder(Some(&field));
        // SAFETY: `field` belongs to this window.
        let editor: Retained<NSTextView> =
            unsafe { window.fieldEditor_forObject(true, Some(&field)) }
                .and_then(|editor| editor.downcast::<NSTextView>().ok())
                .expect("the text field is being edited");
        reads_what_stands_before_the_cursor(&editor, "text field");
        println!("char_before_cursor: ok");
    }

    fn reads_what_stands_before_the_cursor(view: &NSTextView, kind: &str) {
        for (text, cursor, selected, expected) in [
            ("", 0, 0, None),
            ("The lamp is on.", 15, 0, Some('.')),
            ("The lamp is on.", 0, 0, None),
            ("The lamp is on.", 3, 0, Some('e')),
            ("The lamp is on.", 4, 0, Some(' ')),
            ("The lamp is on.", 3, 5, None),
            ("Lamp 💡", 7, 0, Some('💡')),
            ("💡.", 3, 0, Some('.')),
            ("One.\nTwo.", 4, 0, Some('.')),
            ("One.\nTwo.", 5, 0, Some('\n')),
            ("One.\n", 5, 0, Some('\n')),
            ("One.\n\n", 6, 0, Some('\n')),
        ] {
            if kind == "text field" && text.contains('\n') {
                continue;
            }
            view.setString(&NSString::from_str(text));
            view.setSelectedRange(NSRange::new(cursor, selected));
            let field = the_field().expect("the window has a field");
            assert_eq!(
                ax::char_before_cursor(&field, BUDGET),
                expected,
                "{kind}: {text:?} at {cursor}, {selected} selected"
            );
            assert_eq!(
                ax::char_before_cursor(&field, Duration::ZERO),
                None,
                "{kind}: no time left means not known"
            );
        }
    }

    /// The one field in the window. `AXFocusedUIElement` answers only for the app in front, and a
    /// test does not come to the front.
    fn the_field() -> Option<CFRetained<AXUIElement>> {
        // SAFETY: Valid pid and standard AX constructor.
        let app = unsafe { AXUIElement::new_application(std::process::id() as i32) };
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
