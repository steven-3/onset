//! Learns the spelling of a name when the user corrects it in the text field after a paste.
//!
//! After a paste, a thread of its own (`inflect-learn`) looks at that field again for about a
//! minute, while the user stays in it. The next dictation only tells it to finish, and waits for
//! nothing: an app that hangs holds up that thread and no other. What the thread reads stays in
//! its memory. It hands over only the pair of words, with the dictated text they stand in, and
//! only the pair is stored. No text goes into the log.
//!
//! What counts as a correction is decided in `inflect_text::Watched`, and what the vocabulary
//! makes of it in `inflect_text::teach`.

use super::{EngineActor, EngineMsg, ObserverEvent};
use inflect_core::{
    AppContext, FieldNews, FieldRead, FrontApp, LearnedWord, PastedField, Result, SessionId,
    SessionState,
};
use inflect_text::{CorrectionCandidate, Look, Noticed, VocabMatcher, Watched, forget, teach};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How long the field is looked at after a paste.
const WATCH_FOR: Duration = Duration::from_secs(60);
/// More time for a word that is being changed when that is over.
const WATCH_LONGER: Duration = Duration::from_secs(4);
/// How long the pasted text may take to show up in the field.
const PASTE_SHOWS_WITHIN: Duration = Duration::from_secs(3);
const PASTE_LOOK_EVERY: Duration = Duration::from_millis(150);
/// How often to look without being told of a change, for apps that do not tell.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The same in an app that has told of a change before.
const LOOK_EVERY_WHEN_TOLD: Duration = Duration::from_secs(3);
/// The longest wait for news in one go, so that a new dictation is noticed soon.
const WAIT: Duration = Duration::from_millis(250);
/// The least time between two looks while somebody types.
const LOOK_GAP: Duration = Duration::from_millis(30);
/// So many reads in a row without an answer, and the field is given up.
const UNREADABLE: u32 = 4;
/// So often is a word the user has undone learned again. Then never.
const LEARNED_AGAIN: u32 = 1;

/// What the watching thread is asked to do.
#[derive(Default)]
struct Ask(AtomicU8);

impl Ask {
    /// Look once more, then stop.
    const FINISH: u8 = 1;
    /// Stop at once.
    const DROP: u8 = 2;

    fn to(&self, what: u8) {
        self.0.fetch_max(what, Ordering::SeqCst);
    }

    fn is(&self, what: u8) -> bool {
        self.0.load(Ordering::SeqCst) == what
    }
}

/// A correction made in the field, on its way from the watching thread.
pub(crate) struct Correction {
    watch: u64,
    noticed: Noticed,
    /// The dictated text it was made in.
    inserted: Arc<str>,
}

#[derive(Default)]
pub(super) struct Learning {
    watches: u64,
    /// Watches up to this one teach nothing any more.
    stopped: u64,
    watched: Option<Arc<Ask>>,
    /// Corrections that wait for the end of a dictation to be stored and told.
    waiting: Vec<Correction>,
    /// What was learned last, and in which watch.
    last: Option<(u64, LearnedWord)>,
}

impl Learning {
    /// The next dictation starts, so the field is looked at one last time.
    pub(super) fn finish(&mut self) {
        if let Some(ask) = self.watched.take() {
            ask.to(Ask::FINISH);
        }
    }

    /// Nothing is looked at from now on, and nothing seen so far is learned.
    pub(super) fn stop(&mut self) {
        if let Some(ask) = self.watched.take() {
            ask.to(Ask::DROP);
        }
        self.stopped = self.watches;
        self.waiting.clear();
        self.last = None;
    }
}

impl EngineActor {
    /// Whether the field `session` was pasted into may be looked at again. Not when the setting
    /// is off, and not when the dictation is kept private: a password field was part of it, or
    /// History saves nothing.
    pub(super) fn may_learn_from(&self, session: SessionId) -> bool {
        self.settings.learn_from_edits
            && self.settings.history.enabled
            && self.words_go_into_the_field()
            && !self.dictation_met_a_secret_field(session)
    }

    /// Starts to look at the field in `app` that has just taken `pasted`.
    pub(super) fn watch_pasted(&mut self, app: AppContext, pasted: String) {
        self.learning.finish();
        self.learning.watches += 1;
        let watch = self.learning.watches;
        let ask = Arc::new(Ask::default());
        let front_app = self.front_app.clone();
        let tx = self.self_tx.clone();
        let spawned = thread::Builder::new()
            .name("inflect-learn".to_owned())
            .spawn({
                let ask = ask.clone();
                move || {
                    let inserted: Arc<str> = pasted.trim().into();
                    look_after(front_app.as_ref(), &app, &inserted, &ask, &mut |noticed| {
                        for noticed in noticed {
                            let _ = tx.send(EngineMsg::CorrectionNoticed(Correction {
                                watch,
                                noticed,
                                inserted: inserted.clone(),
                            }));
                        }
                    });
                }
            });
        self.learning.watched = spawned.is_ok().then_some(ask);
    }

    pub(super) fn correction_noticed(&mut self, correction: Correction) {
        if correction.watch <= self.learning.stopped {
            return;
        }
        let idle = self.session == SessionState::Idle;
        if !idle {
            // The dictation under way may say the name. Its words are matched against the
            // vocabulary in memory; the file and the notice wait until it is over.
            let mut entries = self.vocab_entries.clone();
            let made = &correction.noticed.correction;
            if !self.is_undone(made) && teach(&mut entries, made, &correction.inserted).is_some() {
                self.vocab_matcher = Arc::new(VocabMatcher::compile(&entries));
                self.vocab_entries = entries;
            }
        }
        self.learning.waiting.push(correction);
        if idle {
            self.learn_what_waits();
        }
    }

    /// Stores what was noticed and tells the user. Called when no dictation runs.
    pub(super) fn learn_what_waits(&mut self) {
        for correction in std::mem::take(&mut self.learning.waiting) {
            let last = self.learning.last.take();
            let learned = match self.learn(&correction, last.as_ref()) {
                Ok(learned) => learned,
                Err(err) => {
                    self.log_observer_error(&err);
                    None
                }
            };
            if let Some(word) = learned {
                self.learning.last = Some((correction.watch, word.clone()));
                self.emit_observer(ObserverEvent::WordLearned(word));
            }
        }
    }

    fn learn(
        &mut self,
        correction: &Correction,
        last: Option<&(u64, LearnedWord)>,
    ) -> Result<Option<LearnedWord>> {
        let mut entries = self.vocab_store.list()?;
        let mut changed = false;
        // The user went on with the word after a pause. Only what it became counts.
        if correction.noticed.replaces_last
            && let Some((watch, word)) = last
            && *watch == correction.watch
        {
            changed = forget(&mut entries, word);
        }
        let made = &correction.noticed.correction;
        let learned = if self.is_undone(made) {
            None
        } else {
            teach(&mut entries, made, &correction.inserted)
        };
        if changed || learned.is_some() {
            self.vocab_store.save(&entries)?;
        }
        // Also without a change: the words in memory may be ahead of the file.
        self.set_vocab_cache(entries);
        Ok(learned)
    }

    /// Whether the user has undone this pair so often that it is not learned again.
    fn is_undone(&self, made: &CorrectionCandidate) -> bool {
        self.vocab_store.undone(&made.heard, &made.replacement) > LEARNED_AGAIN
    }

    /// Takes a learned word out again. `false` when it is not there any more.
    pub(super) fn undo_learned(&mut self, word: &LearnedWord) -> Result<bool> {
        let mut entries = self.vocab_store.list()?;
        if !forget(&mut entries, word) {
            return Ok(false);
        }
        self.vocab_store
            .save_undone(&entries, &word.heard, &word.term)?;
        self.set_vocab_cache(entries);
        Ok(true)
    }
}

/// Looks at the field `inserted` was pasted into until the user leaves it, a new dictation
/// starts or the time is up, and tells what they corrected.
fn look_after(
    front_app: &dyn FrontApp,
    app: &AppContext,
    inserted: &str,
    ask: &Ask,
    tell: &mut dyn FnMut(Vec<Noticed>),
) {
    let Some(mut field) = front_app.pasted_field(app) else {
        return;
    };
    let field = field.as_mut();
    let Some(mut watched) = find(field, inserted, ask) else {
        return;
    };
    let until = Instant::now() + WATCH_FOR;
    let mut every = LOOK_EVERY;
    let mut last_look = Instant::now();
    let mut unreadable = 0;
    loop {
        let news = field.wait(WAIT);
        if ask.is(Ask::DROP) {
            return;
        }
        let finish = ask.is(Ask::FINISH);
        let now = Instant::now();
        if now >= until && (!watched.is_waiting() || now >= until + WATCH_LONGER) {
            return;
        }
        match news {
            FieldNews::Left => {
                let last = field.read_after_leaving(watched.range());
                return tell(match last.map(|text| watched.look(&text, Instant::now())) {
                    Some(Look::There(mut noticed)) => {
                        noticed.extend(watched.left());
                        noticed
                    }
                    Some(Look::Gone(noticed)) => noticed,
                    None => watched.lost(Instant::now()),
                });
            }
            FieldNews::Changed => {
                watched.app_tells();
                every = LOOK_EVERY_WHEN_TOLD;
                if let Some(rest) = LOOK_GAP.checked_sub(last_look.elapsed()) {
                    thread::sleep(rest);
                }
            }
            FieldNews::Nothing if !finish && last_look.elapsed() < every => {
                // A word that was changed counts after some seconds without news.
                if !watched.is_waiting() || last_look.elapsed() < LOOK_EVERY {
                    continue;
                }
            }
            FieldNews::Nothing => {}
        }
        last_look = Instant::now();
        match field.read(watched.range()) {
            FieldRead::Text(text) => {
                unreadable = 0;
                match watched.look(&text, Instant::now()) {
                    Look::There(noticed) => tell(noticed),
                    Look::Gone(noticed) => return tell(noticed),
                }
                if finish {
                    return tell(watched.left());
                }
            }
            FieldRead::Unreadable => {
                unreadable += 1;
                if finish || unreadable >= UNREADABLE {
                    return tell(watched.lost(Instant::now()));
                }
            }
            FieldRead::Left => return tell(watched.lost(Instant::now())),
        }
    }
}

/// Waits for the pasted text to show up at the cursor.
fn find(field: &mut dyn PastedField, inserted: &str, ask: &Ask) -> Option<Watched> {
    let until = Instant::now() + PASTE_SHOWS_WITHIN;
    while ask.is(0) && Instant::now() < until {
        if let Some(cursor) = field.cursor() {
            match field.read(Watched::first_range(inserted, cursor)?) {
                FieldRead::Text(text) => {
                    if let Some(watched) = Watched::find(inserted, &text) {
                        return Some(watched);
                    }
                }
                FieldRead::Unreadable => {}
                FieldRead::Left => return None,
            }
        }
        if field.wait(PASTE_LOOK_EVERY) == FieldNews::Left {
            return None;
        }
    }
    None
}
