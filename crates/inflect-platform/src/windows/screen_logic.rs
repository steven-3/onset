//! What of a window is read for the names a dictation may be about: the walk and its limits,
//! without the Windows calls. The Mac's `macos/screen_text.rs` follows the same rules.
//!
//! The walk starts at the focused field and goes outwards, so the text nearest to the cursor comes
//! first, and a limit on time or size costs only what is far away. It asks for one element at a
//! time: a list with thousands of rows would otherwise answer with all of them at once.

use crate::windows::front_app_logic::executable_stem;
use inflect_core::AppContext;
use inflect_core::page::is_browser;
use std::time::Instant;

/// The most characters taken from the window, and from one piece of it.
pub const MAX_CHARS: usize = 12_000;
pub const MAX_PIECE: usize = 2_000;
/// The most elements asked. A page of mail has a few hundred.
const MAX_ELEMENTS: usize = 1_500;
/// So many hidden ones in a row after a visible one, and the rest is out of view as well.
const HIDDEN_IN_A_ROW: usize = 6;
const MAX_DEPTH: usize = 60;
/// A longer name of a button or a group is a text that is read somewhere else.
const MAX_NAME: usize = 200;

/// Words in the names of apps that show passwords.
const PASSWORD_MANAGERS: &[&str] = &[
    "1password",
    "authy",
    "bitwarden",
    "dashlane",
    "enpass",
    "keepass",
    "keeper password",
    "keeperpassword",
    "keychain",
    "lastpass",
    "nordpass",
    "password",
    "passwort",
    "proton pass",
    "protonpass",
    "roboform",
    "strongbox",
    "vaultwarden",
];

/// Whether the window of `app` may be read at all.
///
/// Not in a password manager, and not in a browser: Chrome does not say in a window's title on
/// Windows that it is a private one.
pub fn may_read(app: &AppContext) -> bool {
    // An app without an id may be anything, a password manager too.
    let Some(id) = app.bundle_id.as_deref().filter(|id| !id.trim().is_empty()) else {
        return false;
    };
    let in_browser = app.page.as_ref().is_some_and(|page| page.in_browser) || is_browser(id);
    !app.is_secure_field && !in_browser && !is_password_manager(id, &app.app_name)
}

fn is_password_manager(id: &str, name: &str) -> bool {
    let (id, name) = (id.to_lowercase(), name.to_lowercase());
    executable_stem(&id) == Some("keeper")
        || PASSWORD_MANAGERS
            .iter()
            .any(|word| id.contains(word) || name.contains(word))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A text that is its own name.
    Text,
    /// A field somebody types into.
    Field,
    /// A whole page or file. Some hold their text in elements, others only as a whole.
    Document,
    /// Menus, scroll bars and the like.
    Never,
    Other,
}

/// What one question tells about an element.
#[derive(Debug, Clone)]
pub struct About {
    pub kind: Kind,
    pub name: String,
    /// It takes a password, or does not say that it does not.
    pub is_secret: bool,
    pub is_hidden: bool,
}

/// An element of a window. `None` also stands for an app that did not answer.
pub trait Node: Sized {
    fn about(&self) -> Option<About>;
    /// `None` for the window itself.
    fn parent(&self) -> Option<Self>;
    fn first_child(&self) -> Option<Self>;
    fn last_child(&self) -> Option<Self>;
    fn next(&self) -> Option<Self>;
    fn previous(&self) -> Option<Self>;
    /// The part of a field's or a document's text that is on the screen, at most `MAX_PIECE`.
    fn visible_text(&self) -> Option<String>;
}

/// The visible text of the window around `focused`, what is nearest to it first.
pub fn read_outwards<N: Node>(focused: N, deadline: Instant) -> Vec<String> {
    let mut walk = Walk {
        deadline,
        asked: 0,
        chars: 0,
        secrets: 0,
        pieces: Vec::new(),
    };
    walk.visit(&focused, Order::Down, 0);
    let mut inner = focused;
    for _ in 0..MAX_DEPTH {
        if walk.is_over() {
            break;
        }
        let Some(outer) = inner.parent() else {
            break;
        };
        let mut before = Side::new(Order::Up);
        let mut after = Side::new(Order::Down);
        (before.next, after.next) = (inner.previous(), inner.next());
        while !walk.is_over() && (before.next.is_some() || after.next.is_some()) {
            before.step(&mut walk, 0);
            after.step(&mut walk, 0);
        }
        inner = outer;
    }
    walk.pieces
}

/// Which end of an element is nearest to the cursor.
#[derive(Clone, Copy)]
enum Order {
    Down,
    /// It stands before the field, so its last child is the nearest: the newest message of a chat.
    Up,
}

/// Elements beside each other, visited one after the other in one direction.
struct Side<N> {
    order: Order,
    next: Option<N>,
    seen: bool,
    hidden: usize,
}

impl<N: Node> Side<N> {
    fn new(order: Order) -> Self {
        Self {
            order,
            next: None,
            seen: false,
            hidden: 0,
        }
    }

    fn step(&mut self, walk: &mut Walk, depth: usize) {
        let Some(node) = self.next.take() else {
            return;
        };
        if walk.is_over() {
            return;
        }
        if walk.visit(&node, self.order, depth) {
            (self.seen, self.hidden) = (true, 0);
        } else {
            self.hidden += 1;
        }
        if !(self.seen && self.hidden >= HIDDEN_IN_A_ROW) {
            self.next = match self.order {
                Order::Down => node.next(),
                Order::Up => node.previous(),
            };
        }
    }
}

struct Walk {
    deadline: Instant,
    asked: usize,
    chars: usize,
    /// How many password fields were met.
    secrets: usize,
    pieces: Vec<String>,
}

impl Walk {
    fn is_over(&self) -> bool {
        self.asked >= MAX_ELEMENTS || self.chars >= MAX_CHARS || Instant::now() >= self.deadline
    }

    fn take(&mut self, text: &str) {
        let text = text.trim();
        // One letter or an icon says nothing.
        if text.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
            return;
        }
        // Links and buttons repeat the text inside them.
        if self.pieces.last().is_some_and(|last| last == text) {
            return;
        }
        let room = MAX_PIECE.min(MAX_CHARS.saturating_sub(self.chars));
        let text: String = text.chars().take(room).collect();
        self.chars += text.chars().count();
        self.pieces.push(text);
    }

    /// Reads `node` and what is in it. `false` when it is out of view.
    fn visit<N: Node>(&mut self, node: &N, order: Order, depth: usize) -> bool {
        if depth > MAX_DEPTH || self.is_over() {
            return true;
        }
        self.asked += 1;
        let Some(about) = node.about() else {
            return true;
        };
        if about.is_secret {
            self.secrets += 1;
            return true;
        }
        if about.is_hidden {
            return false;
        }
        match about.kind {
            Kind::Never => return true,
            Kind::Text => {
                self.take(&about.name);
                return true;
            }
            Kind::Field => {
                if let Some(text) = node.visible_text() {
                    self.take(&text);
                }
                return true;
            }
            Kind::Document | Kind::Other => {}
        }
        let (pieces, secrets) = (self.pieces.len(), self.secrets);
        let mut children = Side::new(order);
        children.next = match order {
            Order::Down => node.first_child(),
            Order::Up => node.last_child(),
        };
        while children.next.is_some() {
            children.step(self, depth + 1);
        }
        if self.pieces.len() > pieces || self.is_over() {
            return true;
        }
        // The text of a whole page would have that of a password field in it too.
        if about.kind == Kind::Document
            && self.secrets == secrets
            && let Some(text) = node.visible_text()
        {
            self.take(&text);
        } else if about.name.chars().count() < MAX_NAME {
            // Buttons and tabs without text in them have it as their name.
            self.take(&about.name);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::WebPage;
    use std::rc::Rc;
    use std::time::Duration;

    struct Part {
        about: About,
        text: Option<&'static str>,
        children: Vec<Part>,
    }

    fn part(kind: Kind, name: &str, children: Vec<Part>) -> Part {
        Part {
            about: About {
                kind,
                name: name.to_owned(),
                is_secret: false,
                is_hidden: false,
            },
            text: None,
            children,
        }
    }

    fn text(name: &str) -> Part {
        part(Kind::Text, name, Vec::new())
    }

    fn group(children: Vec<Part>) -> Part {
        part(Kind::Other, "", children)
    }

    fn field(text: &'static str) -> Part {
        Part {
            text: Some(text),
            ..part(Kind::Field, "Message", Vec::new())
        }
    }

    fn secret(mut part: Part) -> Part {
        part.about.is_secret = true;
        part
    }

    fn hidden(mut part: Part) -> Part {
        part.about.is_hidden = true;
        part
    }

    /// An element by the way to it from the window.
    #[derive(Clone)]
    struct At {
        window: Rc<Part>,
        way: Vec<usize>,
    }

    impl At {
        fn part(&self) -> &Part {
            let mut part = &*self.window;
            for &at in &self.way {
                part = &part.children[at];
            }
            part
        }

        fn child(&self, at: usize) -> Option<Self> {
            let mut way = self.way.clone();
            way.push(at);
            (at < self.part().children.len()).then(|| Self {
                window: self.window.clone(),
                way,
            })
        }

        fn beside(&self, by: isize) -> Option<Self> {
            let at = self.way.last()?.checked_add_signed(by)?;
            self.parent()?.child(at)
        }
    }

    impl Node for At {
        fn about(&self) -> Option<About> {
            Some(self.part().about.clone())
        }
        fn parent(&self) -> Option<Self> {
            let (_, way) = self.way.split_last()?;
            Some(Self {
                window: self.window.clone(),
                way: way.to_vec(),
            })
        }
        fn first_child(&self) -> Option<Self> {
            self.child(0)
        }
        fn last_child(&self) -> Option<Self> {
            self.child(self.part().children.len().checked_sub(1)?)
        }
        fn next(&self) -> Option<Self> {
            self.beside(1)
        }
        fn previous(&self) -> Option<Self> {
            self.beside(-1)
        }
        fn visible_text(&self) -> Option<String> {
            self.part().text.map(str::to_owned)
        }
    }

    fn read_from(window: Part, way: &[usize]) -> Vec<String> {
        let at = At {
            window: Rc::new(window),
            way: way.to_vec(),
        };
        read_outwards(at, Instant::now() + Duration::from_secs(60))
    }

    #[test]
    fn what_is_nearest_to_the_field_comes_first() {
        let chat = group(vec![text("An old message"), text("The newest message")]);
        let window = part(
            Kind::Other,
            "Chat",
            vec![
                part(Kind::Never, "Menu", vec![text("File")]),
                text("Katelyn Ng"),
                group(vec![
                    chat,
                    field("My answer"),
                    part(Kind::Other, "Send", vec![]),
                ]),
                text("Online"),
            ],
        );
        assert_eq!(
            read_from(window, &[2, 1]),
            [
                "My answer",
                "The newest message",
                "An old message",
                "Send",
                "Katelyn Ng",
                "Online"
            ]
        );
    }

    #[test]
    fn a_password_is_never_read() {
        let mut page = part(
            Kind::Document,
            "Sign in",
            vec![secret(field("hunter2")), group(vec![])],
        );
        page.text = Some("hunter2");
        let window = group(vec![field("Me"), secret(text("hunter2")), page]);
        assert_eq!(read_from(window, &[0]), ["Me", "Sign in"]);

        assert!(read_from(group(vec![secret(field("hunter2"))]), &[0]).is_empty());
    }

    #[test]
    fn a_document_without_elements_gives_its_visible_text() {
        let mut file = part(Kind::Document, "Letter", Vec::new());
        file.text = Some("Dear Katelyn");
        assert_eq!(read_from(group(vec![file]), &[0]), ["Dear Katelyn"]);

        let mut page = part(Kind::Document, "Page", vec![text("In an element")]);
        page.text = Some("As a whole");
        assert_eq!(read_from(group(vec![page]), &[0]), ["In an element"]);
    }

    #[test]
    fn what_is_out_of_view_is_left_out_and_ends_a_long_list() {
        let mut rows = vec![field("Here"), hidden(text("Scrolled away")), text("Shown")];
        rows.extend((0..HIDDEN_IN_A_ROW).map(|_| hidden(text("Below"))));
        rows.push(text("Not reached"));
        assert_eq!(read_from(group(rows), &[0]), ["Here", "Shown"]);
    }

    #[test]
    fn the_walk_ends_at_its_limits() {
        let long: &'static str = "word ".repeat(MAX_PIECE).leak();
        let rows = (0..20).map(|_| group(vec![field(long)])).collect();
        let pieces = read_from(group(rows), &[0, 0]);
        let chars: usize = pieces.iter().map(|piece| piece.chars().count()).sum();
        assert!(chars <= MAX_CHARS, "{chars}");
        assert!(pieces.iter().all(|p| p.chars().count() <= MAX_PIECE));

        let at = At {
            window: Rc::new(group(vec![field("Here")])),
            way: vec![0],
        };
        assert!(read_outwards(at, Instant::now()).is_empty(), "no time left");
    }

    fn app(id: Option<&str>, name: &str) -> AppContext {
        AppContext {
            bundle_id: id.map(str::to_owned),
            app_name: name.to_owned(),
            ..AppContext::default()
        }
    }

    #[test]
    fn password_managers_and_browsers_are_not_read() {
        for (id, name) in [
            ("1password.exe", "1Password"),
            ("keepassxc.exe", "KeePassXC"),
            ("keeper.exe", "Vault"),
            ("bitwarden.exe", "Bitwarden"),
            ("safe.exe", "Password Safe"),
            ("chrome.exe", "Google Chrome"),
            ("msedge.exe", "Microsoft Edge"),
            ("firefox.exe", "Firefox"),
        ] {
            assert!(!may_read(&app(Some(id), name)), "{id}");
        }
        assert!(!may_read(&app(None, "Something")));
        for (id, name) in [
            ("slack.exe", "Slack"),
            ("winword.exe", "Microsoft Word"),
            ("bookkeeper.exe", "Bookkeeper"),
        ] {
            assert!(may_read(&app(Some(id), name)), "{id}");
        }

        let mut other_browser = app(Some("surf.exe"), "Surf");
        other_browser.page = Some(WebPage {
            in_browser: true,
            hosts: None,
        });
        assert!(!may_read(&other_browser));
        let mut secret = app(Some("slack.exe"), "Slack");
        secret.is_secure_field = true;
        assert!(!may_read(&secret));
    }
}
