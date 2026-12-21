//! Reads what the tray menu lists away from the window thread: the recent dictations, the
//! microphones and the installed models. Each read can wait on History's file lock, an audio
//! driver or the disk for as long as they take. The window thread asks for reads and waits for
//! one only when the menu opens, and then no longer than the deadline it gives.

use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

/// Where one of the menu's lists comes from.
pub trait MenuSource: Send + 'static {
    type List: Clone + Send + 'static;

    /// The list as it is now, or why there is none.
    fn read(&self) -> Self::List;
}

struct State<L> {
    /// Reads asked for and reads finished, counted the same way: the list is as fresh as any
    /// ask up to `done`.
    asked: u64,
    done: u64,
    list: Option<L>,
    quit: bool,
}

struct Shared<L> {
    state: Mutex<State<L>>,
    changed: Condvar,
}

impl<L> Shared<L> {
    fn lock(&self) -> MutexGuard<'_, State<L>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One read asked for, to wait for with [`MenuReader::wait_for`].
#[derive(Debug, Clone, Copy)]
pub struct Ask(u64);

/// Owns the thread that reads. Dropping it tells the thread to stop and does not wait for it,
/// since it may be stuck in a read until another process or a driver lets go.
pub struct MenuReader<L> {
    shared: Arc<Shared<L>>,
}

impl<L: Clone + Send + 'static> MenuReader<L> {
    pub fn spawn(thread_name: &str, source: impl MenuSource<List = L>) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                asked: 0,
                done: 0,
                list: None,
                quit: false,
            }),
            changed: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name(thread_name.to_owned())
            .spawn(move || run(&worker, &source))?;
        Ok(Self { shared })
    }

    /// Asks for a read without waiting for it. Asks made while a read runs make one more read.
    pub fn ask(&self) -> Ask {
        let mut state = self.shared.lock();
        state.asked += 1;
        let ask = Ask(state.asked);
        drop(state);
        self.shared.changed.notify_all();
        ask
    }

    /// Waits for `ask` until `deadline`. Returns the newest list read, which is older than the
    /// ask when the read did not finish in time, and `None` before any read has.
    pub fn wait_for(&self, ask: Ask, deadline: Instant) -> Option<L> {
        let mut state = self.shared.lock();
        while state.done < ask.0 {
            let Some(left) = deadline
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
            else {
                break;
            };
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        state.list.clone()
    }

    /// The newest list read. Asks for nothing and waits for nothing.
    pub fn last(&self) -> Option<L> {
        self.shared.lock().list.clone()
    }
}

impl<L> Drop for MenuReader<L> {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.changed.notify_all();
    }
}

fn run<S: MenuSource>(shared: &Shared<S::List>, source: &S) {
    loop {
        let ask = {
            let mut state = shared.lock();
            loop {
                if state.quit {
                    return;
                }
                if state.asked > state.done {
                    break state.asked;
                }
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|e| e.into_inner());
            }
        };
        let list = source.read();
        let mut state = shared.lock();
        state.list = Some(list);
        state.done = ask;
        drop(state);
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recent::RecentList;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    // Failure modes covered:
    // 1. A menu opening while a read cannot finish (another process holds History's lock, or
    //    History's thread is busy) waits past its bound, so the window thread freezes.
    // 2. A menu opening after a change, with reads that finish at once, shows the list from
    //    before it: a dictation saved or deleted a moment ago is missing or still there.
    // 3. A read that finishes after the menu stopped waiting is thrown away, so the next menu is
    //    as stale as this one.
    // 4. Asking for reads while one runs queues one read per ask instead of one more read.
    // 5. A menu opening during a dictation starts a read or waits for one.
    // 6. Quitting waits for a read that cannot finish, or the thread keeps running after it.

    const PATIENCE: Duration = Duration::from_secs(2);

    #[derive(Clone)]
    struct Fake {
        list: Arc<Mutex<RecentList>>,
        /// Reads wait while this is false.
        open: Arc<(Mutex<bool>, Condvar)>,
        reads_started: Arc<AtomicUsize>,
        reads_done: Arc<AtomicUsize>,
    }

    impl Fake {
        fn new(list: RecentList, open: bool) -> Self {
            Self {
                list: Arc::new(Mutex::new(list)),
                open: Arc::new((Mutex::new(open), Condvar::new())),
                reads_started: Arc::default(),
                reads_done: Arc::default(),
            }
        }

        fn set_open(&self, open: bool) {
            *self.open.0.lock().unwrap() = open;
            self.open.1.notify_all();
        }

        fn set_list(&self, list: RecentList) {
            *self.list.lock().unwrap() = list;
        }

        fn started(&self) -> usize {
            self.reads_started.load(Ordering::SeqCst)
        }

        fn done(&self) -> usize {
            self.reads_done.load(Ordering::SeqCst)
        }
    }

    impl MenuSource for Fake {
        type List = RecentList;

        fn read(&self) -> RecentList {
            self.reads_started.fetch_add(1, Ordering::SeqCst);
            let mut open = self.open.0.lock().unwrap();
            while !*open {
                open = self.open.1.wait(open).unwrap();
            }
            drop(open);
            let list = self.list.lock().unwrap().clone();
            self.reads_done.fetch_add(1, Ordering::SeqCst);
            list
        }
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting until {what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn spawn(fake: &Fake) -> MenuReader<RecentList> {
        MenuReader::spawn("menu-reader-test", fake.clone()).unwrap()
    }

    fn read_within(reader: &MenuReader<RecentList>, wait: Duration) -> Option<RecentList> {
        reader.wait_for(reader.ask(), Instant::now() + wait)
    }

    fn empty() -> RecentList {
        RecentList::Entries {
            entries: Vec::new(),
            paste_at_cursor: true,
        }
    }

    #[test]
    fn a_menu_opening_after_a_change_shows_it() {
        let fake = Fake::new(RecentList::Off, true);
        let reader = spawn(&fake);
        assert_eq!(read_within(&reader, PATIENCE), Some(RecentList::Off));

        fake.set_list(empty());
        assert_eq!(read_within(&reader, PATIENCE), Some(empty()));
    }

    #[test]
    fn a_menu_opening_during_a_stuck_read_waits_no_longer_than_its_bound() {
        let bound = Duration::from_millis(100);
        let fake = Fake::new(RecentList::Off, false);
        let reader = spawn(&fake);

        let opened = Instant::now();
        assert_eq!(read_within(&reader, bound), None, "no read has finished");
        let waited = opened.elapsed();
        assert!(
            waited >= bound && waited < bound + Duration::from_secs(1),
            "waited {waited:?} for a {bound:?} bound"
        );

        fake.set_open(true);
        assert_eq!(read_within(&reader, PATIENCE), Some(RecentList::Off));

        fake.set_open(false);
        fake.set_list(empty());
        let opened = Instant::now();
        assert_eq!(
            read_within(&reader, bound),
            Some(RecentList::Off),
            "the last list read is shown"
        );
        assert!(opened.elapsed() < bound + Duration::from_secs(1));
        fake.set_open(true);
    }

    #[test]
    fn a_read_that_finishes_after_the_bound_is_kept_for_the_next_menu() {
        let fake = Fake::new(RecentList::Unreadable, false);
        let reader = spawn(&fake);
        assert_eq!(read_within(&reader, Duration::from_millis(20)), None);

        fake.set_open(true);
        wait_until("the late read finishes", || fake.done() >= 1);
        assert_eq!(
            read_within(&reader, Duration::ZERO),
            Some(RecentList::Unreadable)
        );
    }

    #[test]
    fn asks_made_during_a_read_make_one_more_read() {
        let fake = Fake::new(RecentList::Off, false);
        let reader = spawn(&fake);
        reader.ask();
        wait_until("the first read starts", || fake.started() == 1);
        for _ in 0..5 {
            reader.ask();
        }

        fake.set_open(true);
        wait_until("the second read finishes", || fake.done() == 2);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.started(), 2, "five asks during one read make one read");
    }

    #[test]
    fn the_last_list_is_there_without_a_read() {
        let fake = Fake::new(RecentList::Off, true);
        let reader = spawn(&fake);
        assert_eq!(reader.last(), None, "nothing was read yet");
        assert_eq!(read_within(&reader, PATIENCE), Some(RecentList::Off));

        fake.set_list(empty());
        assert_eq!(reader.last(), Some(RecentList::Off));
        thread::sleep(Duration::from_millis(50));
        assert_eq!(fake.started(), 1, "looking at the last list reads nothing");
    }

    #[test]
    fn quitting_does_not_wait_for_a_stuck_read() {
        let fake = Fake::new(RecentList::Off, false);
        let reader = spawn(&fake);
        reader.ask();
        wait_until("the read starts", || fake.started() == 1);

        let quitting = Instant::now();
        drop(reader);
        assert!(quitting.elapsed() < Duration::from_millis(500));

        fake.set_open(true);
        wait_until("the thread ends and lets go of its source", || {
            Arc::strong_count(&fake.list) == 1
        });
        assert_eq!(fake.started(), 1);
    }
}
