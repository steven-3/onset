//! Learns the spelling of a name from what the user does after a dictation: they correct it in the
//! text field, say the same again and it comes out right, or spell it out loud. It also takes a
//! learned word out again when the user writes what they had said in its place.
//!
//! After a paste, a thread of its own (`inflect-learn`) looks at that field again for some
//! minutes, while the user is in it, and at the dictations before that are still there. The next dictation only tells it to finish, and waits for
//! nothing: an app that hangs holds up that thread and no other. What the thread reads stays in
//! its memory. It hands over only the pair of words, with the dictated text they stand in, and
//! only the pair is stored. No text goes into the log.
//!
//! What counts as a correction is decided in `inflect_text::Watched`, and what the vocabulary
//! makes of it in `inflect_text::teach`.

use super::management::matcher;
use super::{EngineActor, EngineMsg, ObserverEvent};
use inflect_core::{
    AppContext, FieldNews, FieldRead, FrontApp, LearnedWord, PastedField, Result, SessionId,
    SessionState, VocabEntry,
};
use inflect_text::{
    CorrectionCandidate, Look, Noticed, Watched, forget, raise_capitals, said_again, spelled_out,
    take_back, teach,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How long the field is looked at after a paste. People read a long message before they send it,
/// and an app that tells of changes is asked nothing meanwhile.
const WATCH_FOR: Duration = Duration::from_secs(180);
/// More time for a word that is being changed when that is over.
const WATCH_LONGER: Duration = Duration::from_secs(4);
/// How often to see whether the user has come back to the field, as after looking a name up.
const BACK_LOOK_EVERY: Duration = Duration::from_millis(500);
/// So many dictations before the last one are looked at with it, while they are in the field.
const EARLIER: usize = 3;
/// How long after a dictation the same words count as saying it again.
const AGAIN_WITHIN: Duration = Duration::from_secs(90);
/// Longer texts are not compared with the one before. Nobody says that much again.
const AGAIN_LONGEST: usize = 1_500;
/// How long an app may take to tell of the field at all.
const FIELD_SHOWS_WITHIN: Duration = Duration::from_secs(2);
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

/// A correction on its way from where it was noticed.
pub(crate) struct Correction {
    watch: u64,
    noticed: Noticed,
    dictation: Arc<Dictation>,
}

/// What a dictation put into a field, and the transcript it was made of.
#[derive(Debug, Clone)]
struct Dictation {
    pasted: String,
    said: String,
}

struct Earlier {
    dictation: Arc<Dictation>,
    app: Option<String>,
    at: Instant,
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
    /// The dictations before, the newest last.
    earlier: Vec<Earlier>,
    /// A word that came out differently when the same was said again. It counts once the user is
    /// done with that text and has left the word as it is.
    again: Option<Correction>,
    /// Each word that was told, and the entry it changed as it was before, for Undo.
    told: Vec<(LearnedWord, Option<VocabEntry>)>,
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
        self.earlier.clear();
        self.again = None;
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

    /// The transcript of the dictation that is being delivered.
    pub(super) fn said_in_this_dictation(&self) -> String {
        match &self.session {
            SessionState::Delivering { raw_text, .. } => raw_text.clone(),
            _ => String::new(),
        }
    }

    /// Starts to look at the field in `app` that has just taken `pasted`, and learns what the
    /// dictation says by itself.
    pub(super) fn watch_pasted(&mut self, app: AppContext, pasted: String, said: String) {
        self.learning.finish();
        self.learning.watches += 1;
        let watch = self.learning.watches;
        let dictation = Arc::new(Dictation {
            pasted: pasted.trim().to_owned(),
            said,
        });
        self.learn_from_the_words(watch, &app, &dictation);
        self.watch_the_field(watch, app, &dictation);
    }

    fn learn_from_the_words(&mut self, watch: u64, app: &AppContext, dictation: &Arc<Dictation>) {
        let now = Instant::now();
        let same_place = |e: &&Earlier| {
            e.app == app.bundle_id && now.saturating_duration_since(e.at) < AGAIN_WITHIN
        };
        let short = |d: &Dictation| d.pasted.len() <= AGAIN_LONGEST;
        let before = self.learning.earlier.last().filter(same_place);
        let again = before
            .filter(|before| short(&before.dictation) && short(dictation))
            .and_then(|before| {
                let made = said_again(&before.dictation.pasted, &dictation.pasted)?;
                Some(Correction {
                    watch,
                    noticed: noticed(made),
                    dictation: before.dictation.clone(),
                })
            });
        // Said a third time: the second try was not right either.
        let went_on =
            again.is_some() || before.is_some_and(|b| b.dictation.pasted == dictation.pasted);
        match self.learning.again.take() {
            Some(last) if !went_on => self.learning.waiting.push(last),
            _ => {}
        }
        self.learning.again = again;

        for made in spelled_out(&dictation.said) {
            // With smart formatting the text has the word as it was spelled. What it would have
            // been says where it stands.
            let pasted = dictation.pasted.replacen(&made.replacement, &made.heard, 1);
            if pasted.contains(&made.heard) {
                self.learning.waiting.push(Correction {
                    watch,
                    noticed: noticed(made),
                    dictation: Arc::new(Dictation {
                        pasted,
                        said: dictation.said.clone(),
                    }),
                });
            }
        }
        if let Err(err) = self.raise_learned_capitals(&dictation.said) {
            self.log_observer_error(&err);
        }
        if self.session == SessionState::Idle {
            self.learn_what_waits();
        }
    }

    fn raise_learned_capitals(&mut self, said: &str) -> Result<()> {
        if !raise_capitals(&mut self.vocab_entries.clone(), said) {
            return Ok(());
        }
        let mut entries = self.vocab_store.list()?;
        if raise_capitals(&mut entries, said) {
            self.vocab_store.save(&entries)?;
            self.set_vocab_cache(entries);
        }
        Ok(())
    }

    fn watch_the_field(&mut self, watch: u64, app: AppContext, dictation: &Arc<Dictation>) {
        let ask = Arc::new(Ask::default());
        let mut dictations = vec![dictation.clone()];
        let earlier = self.learning.earlier.iter().rev();
        dictations.extend(
            earlier
                .filter(|e| e.app == app.bundle_id && e.at.elapsed() < WATCH_FOR)
                .map(|e| e.dictation.clone()),
        );
        self.learning.earlier.push(Earlier {
            dictation: dictation.clone(),
            app: app.bundle_id.clone(),
            at: Instant::now(),
        });
        let count = self.learning.earlier.len();
        self.learning.earlier.drain(..count.saturating_sub(EARLIER));

        let terms: Vec<String> = self
            .vocab_entries
            .iter()
            .filter(|e| e.enabled)
            .map(|e| e.term.trim().to_owned())
            .collect();
        let front_app = self.front_app.clone();
        let tx = self.self_tx.clone();
        let spawned = thread::Builder::new()
            .name("inflect-learn".to_owned())
            .spawn({
                let ask = ask.clone();
                move || {
                    let texts: Vec<&str> = dictations.iter().map(|d| d.pasted.as_str()).collect();
                    let mut tell = |of: usize, noticed: Vec<Noticed>| {
                        for noticed in noticed {
                            let _ = tx.send(EngineMsg::CorrectionNoticed(Correction {
                                watch,
                                noticed,
                                dictation: dictations[of].clone(),
                            }));
                        }
                    };
                    let left = || {
                        let _ = tx.send(EngineMsg::FieldLeft { watch });
                    };
                    look_after(
                        front_app.as_ref(),
                        &app,
                        &texts,
                        &terms,
                        &ask,
                        &mut tell,
                        &left,
                    );
                    if ask.is(0) {
                        left();
                    }
                }
            });
        self.learning.watched = spawned.is_ok().then_some(ask);
    }

    /// The user has sent the text of `watch` or is done with it, and has not said it again.
    pub(super) fn field_left(&mut self, watch: u64) {
        if watch <= self.learning.stopped || watch != self.learning.watches {
            return;
        }
        if let Some(again) = self.learning.again.take() {
            self.correction_noticed(again);
        }
    }

    pub(super) fn correction_noticed(&mut self, correction: Correction) {
        if correction.watch <= self.learning.stopped {
            return;
        }
        // The second try was no better, and the user has written the word themselves.
        let made = &correction.noticed.correction;
        if let Some(again) = &mut self.learning.again
            && again.noticed.correction.replacement == made.heard
        {
            let again_heard = &mut again.noticed.correction;
            again_heard.replacement.clone_from(&made.replacement);
        }
        let idle = self.session == SessionState::Idle;
        if !idle {
            // The dictation under way may say the name. Its words are matched against the
            // vocabulary in memory; the file and the notice wait until it is over.
            let mut entries = self.vocab_entries.clone();
            let pasted = &correction.dictation.pasted;
            if correction.noticed.is_spelling
                && !self.is_undone(made)
                && teach(&mut entries, made, pasted).is_some()
            {
                self.vocab_matcher = Arc::new(matcher(&entries, &self.vocab_store));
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
            changed = self.take_out(&mut entries, word);
        }
        let made = &correction.noticed.correction;
        let dictation = &correction.dictation;
        if let Some(term) = take_back(&mut entries, made, &dictation.said) {
            self.vocab_store
                .save_undone(&entries, &made.replacement, &term)?;
            self.set_vocab_cache(entries);
            return Ok(None);
        }
        let before = entries.clone();
        let learned = if !correction.noticed.is_spelling || self.is_undone(made) {
            None
        } else {
            teach(&mut entries, made, &dictation.pasted)
        };
        if changed || learned.is_some() {
            self.vocab_store.save(&entries)?;
        }
        if let Some(word) = &learned {
            let before = before.into_iter().find(|e| e.id == word.entry_id);
            self.learning.told.push((word.clone(), before));
            let count = self.learning.told.len();
            self.learning.told.drain(..count.saturating_sub(8));
        }
        // Also without a change: the words in memory may be ahead of the file.
        self.set_vocab_cache(entries);
        Ok(learned)
    }

    /// Takes `word` out of `entries` again. An entry that is still as learning it left it goes
    /// back to what it was. One the user has changed since loses only that word.
    fn take_out(&mut self, entries: &mut Vec<VocabEntry>, word: &LearnedWord) -> bool {
        let told = &mut self.learning.told;
        let before = told.iter().position(|(told, _)| told == word);
        let before = before.and_then(|at| told.remove(at).1);
        if let Some(mut before) = before
            && let Some(now) = entries.iter_mut().find(|e| e.id == before.id)
        {
            let mut heard_as = before.heard_as.clone();
            heard_as.push(word.heard.clone());
            if now.term == word.term && now.heard_as.iter().all(|w| heard_as.contains(w)) {
                before.hits = now.hits;
                before.enabled = now.enabled;
                *now = before;
                return true;
            }
        }
        forget(entries, word)
    }

    /// Whether the user has undone this pair so often that it is not learned again.
    fn is_undone(&self, made: &CorrectionCandidate) -> bool {
        self.vocab_store.undone(&made.heard, &made.replacement) > LEARNED_AGAIN
    }

    /// Takes a learned word out again. `false` when it is not there any more.
    pub(super) fn undo_learned(&mut self, word: &LearnedWord) -> Result<bool> {
        let mut entries = self.vocab_store.list()?;
        if !self.take_out(&mut entries, word) {
            return Ok(false);
        }
        self.vocab_store
            .save_undone(&entries, &word.heard, &word.term)?;
        self.set_vocab_cache(entries);
        Ok(true)
    }
}

/// A correction nobody made in the field.
fn noticed(correction: CorrectionCandidate) -> Noticed {
    Noticed {
        correction,
        is_spelling: true,
        replaces_last: false,
    }
}

/// `look_after` for a measurement in a field of its own, with nothing that stops it early.
#[doc(hidden)]
pub fn follow_pasted_field(
    front_app: &dyn FrontApp,
    app: &AppContext,
    texts: &[&str],
    tell: &mut dyn FnMut(usize, Vec<Noticed>),
) {
    look_after(front_app, app, texts, &[], &Ask::default(), tell, &|| {});
}

/// Looks at the field `texts[0]` was pasted into until the user is done with it, a new dictation
/// starts or the time is up, and tells what they corrected in which of `texts`. The others went in
/// before, and are looked at while they are there. Calls `left` when the user goes somewhere else,
/// though they may come back.
fn look_after(
    front_app: &dyn FrontApp,
    app: &AppContext,
    texts: &[&str],
    terms: &[String],
    ask: &Ask,
    tell: &mut dyn FnMut(usize, Vec<Noticed>),
    left: &dyn Fn(),
) {
    // An app on Chromium makes its fields known only after somebody has asked for them.
    let asked = Instant::now();
    let mut field = loop {
        if let Some(field) = front_app.pasted_field(app) {
            break field;
        }
        if !ask.is(0) || asked.elapsed() >= FIELD_SHOWS_WITHIN {
            return;
        }
        thread::sleep(PASTE_LOOK_EVERY);
    };
    let field = field.as_mut();
    let Some(newest) = find(field, texts[0], ask) else {
        return;
    };
    let mut watched = vec![(0, newest)];
    for (of, text) in texts.iter().enumerate().skip(1) {
        // One that reads the same is the newest one.
        if let Some(range) = watched[0]
            .1
            .range_before(text)
            .filter(|_| *text != texts[0])
            && let FieldRead::Text(read) = field.read(range)
            && let Some(earlier) = Watched::find(text, &read)
        {
            watched.push((of, earlier));
        }
    }
    for (_, watched) in &mut watched {
        watched.knows(terms.iter().cloned());
    }

    let until = Instant::now() + WATCH_FOR;
    let mut every = LOOK_EVERY;
    let mut last_look = Instant::now();
    let mut unreadable = 0;
    while !watched.is_empty() {
        let news = field.wait(WAIT);
        if ask.is(Ask::DROP) {
            return;
        }
        let finish = ask.is(Ask::FINISH);
        let now = Instant::now();
        let is_waiting = watched.iter().any(|(_, w)| w.is_waiting());
        if now >= until && (!is_waiting || now >= until + WATCH_LONGER) {
            return;
        }
        match news {
            FieldNews::Left => {
                for (of, watched) in &mut watched {
                    let last = field.read_after_leaving(watched.range());
                    tell(
                        *of,
                        match last.map(|text| watched.look(&text, Instant::now())) {
                            Some(Look::There(mut noticed)) => {
                                noticed.extend(watched.left());
                                noticed
                            }
                            Some(Look::Gone(noticed)) => noticed,
                            None => watched.lost(Instant::now()),
                        },
                    );
                }
                left();
                while !field.is_back() {
                    if !ask.is(0) || Instant::now() >= until {
                        return;
                    }
                    thread::sleep(BACK_LOOK_EVERY);
                }
                continue;
            }
            FieldNews::Changed => {
                watched.iter_mut().for_each(|(_, w)| w.app_tells());
                every = LOOK_EVERY_WHEN_TOLD;
                if let Some(rest) = LOOK_GAP.checked_sub(last_look.elapsed()) {
                    thread::sleep(rest);
                }
            }
            FieldNews::Nothing if !finish && last_look.elapsed() < every => {
                // A word that was changed counts after some seconds without news.
                if !is_waiting || last_look.elapsed() < LOOK_EVERY {
                    continue;
                }
            }
            FieldNews::Nothing => {}
        }
        last_look = Instant::now();
        let mut read_all = true;
        let mut has_left = false;
        watched.retain_mut(|(of, watched)| match field.read(watched.range()) {
            FieldRead::Text(text) => match watched.look(&text, Instant::now()) {
                Look::There(noticed) => {
                    tell(*of, noticed);
                    true
                }
                Look::Gone(noticed) => {
                    tell(*of, noticed);
                    false
                }
            },
            FieldRead::Unreadable => {
                read_all = false;
                true
            }
            FieldRead::Left => {
                has_left = true;
                true
            }
        });
        unreadable = if read_all { 0 } else { unreadable + 1 };
        let is_lost = has_left || unreadable >= UNREADABLE || (finish && !read_all);
        if finish || is_lost {
            for (of, watched) in &mut watched {
                tell(
                    *of,
                    if is_lost {
                        watched.lost(Instant::now())
                    } else {
                        watched.left()
                    },
                );
            }
            // `wait` says so as well when the user has only gone somewhere else for a moment.
            if finish || !has_left {
                return;
            }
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
