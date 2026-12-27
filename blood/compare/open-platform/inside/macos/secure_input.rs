use serde::{Deserialize, Serialize};
use std::cell::Cell;

#[derive(Clone, Serialize, Deserialize)]
pub struct AnElement {
    pub role: Option<String>,
    pub takes_passwords: bool,
    pub is_editable: bool,
    pub in_chromium: bool,
    pub in_web_page: bool,
}

impl AnElement {
    fn real(&self) -> Element {
        Element {
            role: self.role.clone(),
            takes_passwords: self.takes_passwords,
            is_editable: self.is_editable,
            in_chromium: self.in_chromium,
            in_web_page: self.in_web_page,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AFocus {
    pub pid: Option<i32>,
    pub element: Option<AnElement>,
}

/// A made-up Mac. Each look takes the next of `elements` and of `focuses`, and the last one stays.
#[derive(Serialize, Deserialize)]
pub struct Made {
    pub front: Option<String>,
    pub front_pid: i32,
    pub is_electron: bool,
    pub settled: bool,
    pub secure_input: bool,
    pub locked: bool,
    pub password_window: bool,
    pub other_id: Option<String>,
    pub other_name: Option<String>,
    pub other_in_front: bool,
    pub focuses: Vec<AFocus>,
    pub elements: Vec<Option<AnElement>>,
}

#[derive(Serialize)]
pub struct Why {
    pub certain: bool,
    pub why: &'static str,
    pub holder: &'static str,
    pub role: Option<String>,
    pub blocked_by: Option<String>,
}

#[derive(Serialize)]
pub struct Seen {
    pub secret: Option<Why>,
    /// Which of `elements` it ended with.
    pub element: Option<u64>,
    pub waited_ms: u64,
    pub asked: u64,
}

struct Pretend<'a> {
    made: &'a Made,
    looks: Cell<usize>,
    focused: Cell<usize>,
    asked: Cell<u64>,
    waited: Cell<Duration>,
}

fn next(count: &Cell<usize>, of: usize) -> usize {
    let at = count.get();
    count.set(at + 1);
    at.min(of - 1)
}

impl Screen for Pretend<'_> {
    type Handle = usize;

    fn is_secure_input_on(&self) -> bool {
        self.made.secure_input
    }
    fn is_locked(&self) -> bool {
        self.asked.set(self.asked.get() + 1);
        self.made.locked
    }
    fn focus(&self, _at_most: Duration) -> Focus {
        self.asked.set(self.asked.get() + 100);
        let focus = &self.made.focuses[next(&self.focused, self.made.focuses.len())];
        Focus { pid: focus.pid, element: focus.element.as_ref().map(AnElement::real) }
    }
    fn other_app(&self, _pid: libc::pid_t) -> OtherApp {
        self.asked.set(self.asked.get() + 10_000);
        OtherApp {
            bundle_id: self.made.other_id.clone(),
            name: self.made.other_name.clone(),
            is_in_front: self.made.other_in_front,
        }
    }
    fn is_password_window_open(&self) -> bool {
        self.asked.set(self.asked.get() + 1_000_000);
        self.made.password_window
    }
    fn focused_in_front(&self) -> Option<usize> {
        let at = next(&self.looks, self.made.elements.len());
        self.made.elements[at].as_ref().map(|_| at)
    }
    fn takes_passwords(&self, element: &usize) -> bool {
        self.made.elements[*element].as_ref().unwrap().takes_passwords
    }
    fn describe(&self, element: &usize) -> Element {
        self.made.elements[*element].as_ref().unwrap().real()
    }
    fn wait(&self, time: Duration) {
        self.waited.set(self.waited.get() + time);
    }
}

pub fn seen(made: &Made) -> Seen {
    let mac = Pretend {
        made,
        looks: Cell::new(0),
        focused: Cell::new(0),
        asked: Cell::new(0),
        waited: Cell::new(Duration::ZERO),
    };
    let front = FrontAppInfo {
        pid: made.front_pid,
        bundle_id: made.front.clone(),
        app_name: String::new(),
        is_electron: made.is_electron,
    };
    let (secret, element) = look(&mac, &front, made.settled);
    Seen {
        secret: secret.map(|field| Why {
            certain: field.certain,
            why: field.why.as_str(),
            holder: field.holder.as_str(),
            role: field.role,
            blocked_by: field.blocked_by,
        }),
        element: element.map(|at| at as u64),
        waited_ms: mac.waited.get().as_millis() as u64,
        asked: mac.asked.get(),
    }
}

pub fn locked() -> bool {
    is_screen_locked()
}

pub fn window() -> bool {
    is_password_window_open()
}
