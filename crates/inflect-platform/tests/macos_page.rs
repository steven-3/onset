//! Reads the page behind real AppKit views that say they are web areas, as a browser's do. A
//! process may read its own views without the Accessibility permission, so this needs none. AppKit
//! wants the main thread, which the test harness does not give, so the checks run from `main`.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    macos::main();
}

#[cfg(target_os = "macos")]
mod macos {
    use inflect_platform::macos::{ax, page};
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSAccessibility, NSApplication, NSApplicationActivationPolicy, NSBackingStoreType,
        NSTextView, NSView, NSWindow, NSWindowStyleMask,
    };
    use objc2_application_services::AXUIElement;
    use objc2_core_foundation::CFRetained;
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
    use std::time::{Duration, Instant};

    const BUDGET: Duration = Duration::from_millis(500);
    const BROWSER: Option<&str> = Some("com.apple.Safari");
    const OTHER: Option<&str> = Some("org.unknown.Workspace");
    const MAIL: &str = "https://mail.google.com/mail/u/0/#inbox?compose=new";

    pub fn main() {
        the_system_lists_its_browsers();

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

        // The page, a few groups, a frame in it, a group, and the field.
        let view = |parent: &NSView| {
            let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
            view.setAccessibilityElement(true);
            view.setAccessibilityRole(Some(&NSString::from_str("AXGroup")));
            parent.addSubview(&view);
            view
        };
        let root = NSView::initWithFrame(NSView::alloc(mtm), frame);
        window.setContentView(Some(&root));
        let area = view(&root);
        let frame_in_it = view(&view(&view(&area)));
        let field = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
        view(&frame_in_it).addSubview(&field);
        let become_page = |view: &NSView, address: &str| {
            view.setAccessibilityRole(Some(&NSString::from_str("AXWebArea")));
            view.setAccessibilityURL(NSURL::URLWithString(&NSString::from_str(address)).as_deref());
        };

        let Some(element) = the_field() else {
            println!("page: SKIPPED, macOS shows no window while the display is asleep");
            return;
        };
        let around = ax::copy_element_attribute(&element, "AXWindow").expect("the field's window");
        let read = |app, budget| page::read(app, Some(&element), Some(&around), budget);
        let hosts =
            |app| read(app, BUDGET).map(|page| (page.in_browser, page.hosts.unwrap_or_default()));
        let told = |in_browser, hosts: &[&str]| {
            Some((
                in_browser,
                hosts.iter().map(|&host| host.to_owned()).collect(),
            ))
        };

        assert_eq!(hosts(OTHER), None, "a field of an app is in no page");
        assert_eq!(
            read(BROWSER, BUDGET).unwrap().hosts,
            None,
            "nothing was told"
        );

        // Only the window knows, as in Chromium before it has a tree of the page.
        window.setAccessibilityDocument(Some(&NSString::from_str(MAIL)));
        assert_eq!(hosts(BROWSER), told(true, &["mail.google.com"]));
        assert_eq!(hosts(OTHER), None, "a document of an app is no page");

        // A frame in the page, then the page. The window does not say the page twice.
        become_page(&area, MAIL);
        assert_eq!(hosts(BROWSER), told(true, &["mail.google.com"]));
        become_page(&frame_in_it, "https://chat.google.com/frame");
        assert_eq!(
            hosts(BROWSER),
            told(true, &["chat.google.com", "mail.google.com"])
        );
        window.setAccessibilityDocument(None);
        assert_eq!(
            hosts(OTHER),
            told(false, &["chat.google.com", "mail.google.com"])
        );

        assert_eq!(
            read(BROWSER, Duration::ZERO).unwrap().hosts,
            None,
            "no time left means not told"
        );
        let start = Instant::now();
        for _ in 0..100 {
            read(BROWSER, page::LOOK_BUDGET);
        }
        println!(
            "page: ok, {:?} for one read of 9 levels",
            start.elapsed() / 100
        );
    }

    fn the_system_lists_its_browsers() {
        let start = Instant::now();
        assert!(page::opens_web_links("com.apple.Safari"));
        let first = start.elapsed();
        let start = Instant::now();
        assert!(!page::opens_web_links("com.apple.finder"));
        println!("page: asked again for a new app in {:?}", start.elapsed());
        let start = Instant::now();
        assert!(!page::opens_web_links("com.apple.finder"));
        println!(
            "page: the system named its browsers in {first:?}, and from memory in {:?}",
            start.elapsed()
        );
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
