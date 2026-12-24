//! Reads a real window of this process: labels, a list that scrolls, a long text, a password
//! field. The window stays off the screen, behind all others, and never takes the focus. A process
//! may read its own windows without the Accessibility permission. AppKit wants the main thread,
//! which the test harness does not give, so the checks run from `main`.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use inflect_platform::macos::{ax, screen_text};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSScrollView,
        NSSecureTextField, NSTextField, NSTextView, NSView, NSWindow, NSWindowStyleMask,
    };
    use objc2_application_services::AXUIElement;
    use objc2_core_foundation::CFRetained;
    use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};
    use std::time::{Duration, Instant};

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    fn label(text: &str, y: f64, mtm: MainThreadMarker) -> Retained<NSTextField> {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        label.setFrame(rect(10.0, y, 380.0, 20.0));
        label
    }

    fn scrolling(text: &str, y: f64, mtm: MainThreadMarker) -> Retained<NSTextView> {
        let scroll =
            NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, y, 380.0, 90.0));
        let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), rect(0.0, 0.0, 380.0, 90.0));
        view.setString(&NSString::from_str(text));
        scroll.setDocumentView(Some(&view));
        view
    }

    pub fn main() {
        let mtm = MainThreadMarker::new().expect("runs on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        // SAFETY: Valid rect, style mask, and backing store on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(-4000.0, 0.0, 400.0, 400.0),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setTitle(&NSString::from_str("Lease renewal"));
        window.orderBack(None);
        app.finishLaunching();

        let content = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, 400.0, 400.0));
        window.setContentView(Some(&content));
        content.addSubview(&label("From: Aoife Delacroix-Hume", 370.0, mtm));
        content.addSubview(&label("The far corner", 340.0, mtm));
        // Not on the screen: below the window.
        content.addSubview(&label("Hidden Hollow", -300.0, mtm));
        let secret = NSSecureTextField::initWithFrame(
            NSSecureTextField::alloc(mtm),
            rect(10.0, 310.0, 380.0, 20.0),
        );
        secret.setStringValue(&NSString::from_str("hunter2hunter2"));
        content.addSubview(&secret);
        // A long text, of which some lines are visible.
        let long: String = (0..60_000)
            .map(|i| format!("line {i} of the log\n"))
            .collect();
        let log = scrolling(&long, 200.0, mtm);
        content.addSubview(&log.enclosingScrollView().unwrap());
        content.addSubview(&label("Kind regards, Ignatius", 120.0, mtm));
        let reply = scrolling("Hi Aoife, thanks for  and the keys", 10.0, mtm);
        content.addSubview(&reply.enclosingScrollView().unwrap());
        window.makeFirstResponder(Some(&reply));
        reply.setSelectedRange(NSRange::new(21, 0));

        let Some((ax_window, field)) = the_window() else {
            println!("screen_text: SKIPPED, macOS shows no window while the display is asleep");
            return;
        };
        // The text views know what is visible once they are drawn.
        window.display();
        let started = Instant::now();
        let text = screen_text::read_window(
            &ax_window,
            Some(&field),
            Instant::now() + Duration::from_secs(5),
        );
        let took = started.elapsed();
        assert_eq!(text.before_cursor, "Hi Aoife, thanks for ");
        assert_eq!(text.after_cursor, " and the keys");
        let all = text.pieces.join("\n");
        for shown in [
            "Aoife Delacroix-Hume",
            "Kind regards, Ignatius",
            "The far corner",
        ] {
            assert!(all.contains(shown), "{shown} is on the screen");
        }
        for hidden in ["hunter2", "Hidden Hollow", "line 59999 "] {
            assert!(!all.contains(hidden), "{hidden} must not be read");
        }
        assert!(
            all.contains("line 0 of the log"),
            "the visible part of a long text"
        );
        assert!(
            all.len() < 4_000,
            "only the visible part: {} bytes",
            all.len()
        );
        let at = |what: &str| all.find(what).unwrap();
        assert!(
            at("Ignatius") < at("far corner"),
            "what is nearest comes first"
        );
        assert!(
            !format!("{text:?}").contains("Aoife"),
            "nothing of it in a log"
        );

        // Out of time, it gives what it has.
        let none = screen_text::read_window(&ax_window, Some(&field), Instant::now());
        assert!(none.pieces.is_empty());

        println!("screen_text: ok, {} pieces in {took:?}", text.pieces.len());
        window.close();
    }

    /// This process's own window and the field in it that the user would type in.
    fn the_window() -> Option<(CFRetained<AXUIElement>, CFRetained<AXUIElement>)> {
        // SAFETY: The id of this process.
        let app = unsafe { AXUIElement::new_application(libc::getpid()) };
        // While the display is asleep, an app has no window.
        let window = ax::copy_children(&app).into_iter().find(|child| {
            ax::copy_string_attribute(child, "AXRole").as_deref() == Some("AXWindow")
        })?;
        let field = reply_field(&window)?;
        Some((window, field))
    }

    fn reply_field(element: &AXUIElement) -> Option<CFRetained<AXUIElement>> {
        ax::copy_children(element).into_iter().find_map(|child| {
            let reply = ax::copy_i32_attribute(&child, "AXNumberOfCharacters") == Some(34);
            if reply {
                Some(child)
            } else {
                reply_field(&child)
            }
        })
    }
}
