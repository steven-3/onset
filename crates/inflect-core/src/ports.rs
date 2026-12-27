use crate::audio::{AudioDevice, AudioLevel, Microphone};
use crate::diagnostics::{HotkeyTapCheck, HotkeyTapHooks, HotkeyTapStats};
use crate::error::{InflectError, PermissionKind, Result};
use crate::history::{AppContext, HistoryEntry};
use crate::ids::ProviderId;
use crate::ids::SecretRef;
use crate::model::{DownloadProgress, ModelCapabilities};
use crate::page::WebPage;
use crate::secret_field::SecretField;
use crate::session::EngineStatus;
use crate::settings::{HotkeyBinding, PasteBehavior, WarmPolicy};
use crate::style::StyleChoice;
use crate::transcript::Transcript;
use crate::vocab::LearnedWord;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub trait AudioSource: Send {
    fn start(&mut self, device: Option<&str>) -> Result<()>;
    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize>;
    fn stop(&mut self) -> Result<Vec<f32>>;
    fn level(&self) -> AudioLevel;
    fn list_devices(&self) -> Result<Vec<AudioDevice>> {
        Ok(Vec::new())
    }
    fn set_warm_policy(&mut self, _policy: WarmPolicy) -> Result<()> {
        Ok(())
    }
    fn disarm(&mut self) {}
    fn is_exhausted(&self) -> bool {
        false
    }
    fn requires_microphone_permission(&self) -> bool {
        true
    }
    /// The microphone the last `start` opened.
    fn microphone(&self) -> Option<Microphone> {
        None
    }
}

/// How much memory the computer has left for everybody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPressure {
    Normal,
    /// The system asks programs to give back what they can do without.
    Short,
    /// The system is about to end programs.
    Critical,
}

/// The computer's memory, so that models stay loaded only where there is room for them.
pub trait ComputerMemory: Send {
    /// All of it, in bytes. `None` when it cannot be read; models then leave memory when idle.
    fn total_bytes(&self) -> Option<u64> {
        None
    }
    /// Calls `changed` from any thread whenever the pressure changes, until the value returned
    /// is dropped.
    fn watch(&self, _changed: Box<dyn Fn(MemoryPressure) + Send + Sync>) -> Option<Box<dyn Send>> {
        None
    }
}

/// A computer whose memory nobody knows.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnknownMemory;

impl ComputerMemory for UnknownMemory {}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SttOptions {
    pub language: Option<String>,
    /// The words the user taught Onset, for a recognizer with a vocabulary of its own.
    pub hints: Vec<String>,
    /// The names among those words and in the window in front, for a recognizer that takes them
    /// in place of `hints`: one that they make neither slower nor worse at other words.
    #[serde(default)]
    pub names: Vec<String>,
    pub word_timings: bool,
    /// Leave out fillers, repeated words and false starts, where the recognizer can. It hears the
    /// voice, so it tells a slip from a word that was meant better than rules that read the text.
    #[serde(default)]
    pub without_slips: bool,
    /// Decode display-only previews of continuing speech for `LiveText::shown`. They take
    /// recognizer time, and a release waits for one in flight, so the engine asks only when
    /// the user turned live words on and its observer shows them. Pause decodes and
    /// `LiveText::settled` do not depend on it.
    #[serde(default)]
    pub live_preview: bool,
}

/// What a stream can show while the key is held. Never delivered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveText {
    /// Increases whenever `shown` or `settled` changes.
    pub revision: u64,
    /// The newest transcript of everything heard so far, for the recording bar.
    pub shown: Option<String>,
    /// The transcript a release now would deliver, decoded once the speaker went quiet.
    /// Cleared when speech resumes.
    pub settled: Option<String>,
}

pub trait SttStream: Send {
    fn feed(&mut self, audio: &[f32]) -> Result<()>;
    /// `SttOptions::names`, for a stream that was opened before they were read.
    fn listen_for(&mut self, _names: &[String]) -> Result<()> {
        Ok(())
    }
    /// Returns at once: never waits for the recognizer or a helper process.
    fn live(&self) -> LiveText {
        LiveText::default()
    }
    fn finish(self: Box<Self>) -> Result<Transcript>;
}

/// Lets work that can wait, such as transcribing a cancelled dictation for History, hand the
/// recognizer back the moment a dictation needs it.
pub trait SttInterrupt: Send + Sync {
    /// The current turn. A pass that `SttEngine::transcribe_unless_interrupted` started in it
    /// ends early once `interrupt` is called.
    fn turn(&self) -> u64;
    /// Ends the current turn. A pass started in it returns `Ok(None)` as soon as it can, and
    /// one not yet started does not start.
    fn interrupt(&self);
    /// Stops whatever runs the recognizer, for quitting when a pass will not end. The next
    /// `load` starts it again.
    fn stop(&self) {}
}

pub trait SttEngine: Send {
    fn load(&mut self, model_path: &Path) -> Result<()>;
    fn unload(&mut self);
    /// The speaker model with which dictations leave out what others say, for speech models that
    /// [can](ModelCapabilities::can_leave_out_others). It is loaded and unloaded together with
    /// the speech model, and at once when that is loaded already. `None` writes down every voice.
    /// Recorded files always do.
    fn set_own_voice(&mut self, _model: Option<&Path>) {}
    fn is_loaded(&self) -> bool;
    fn capabilities(&self) -> ModelCapabilities;
    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript>;
    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>>;
    fn warm_up(&mut self, model_path: &Path) -> Result<()> {
        let was_loaded = self.is_loaded();
        self.load(model_path)?;
        if !was_loaded {
            self.unload();
        }
        Ok(())
    }
    fn worker_pid(&self) -> Option<u32> {
        None
    }
    /// The handle that ends passes started with `transcribe_unless_interrupted`, or `None` when
    /// this engine cannot end a pass early.
    fn interrupter(&self) -> Option<Arc<dyn SttInterrupt>> {
        None
    }
    /// Like `transcribe`, but returns `Ok(None)` once the interrupter has ended `turn`.
    fn transcribe_unless_interrupted(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        _turn: u64,
    ) -> Result<Option<Transcript>> {
        self.transcribe(audio, opts).map(Some)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LlmRequest {
    pub system_prompt: String,
    pub user_prompt: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub deadline: Instant,
}

impl LlmRequest {
    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    pub fn is_expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmResponse {
    pub text: String,
    pub infer_ms: u32,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct LlmCancel(Arc<AtomicBool>);

impl LlmCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub trait LlmProvider: Send + Sync {
    fn id(&self) -> &ProviderId;
    /// Gets ready for a request that may come: a model on this computer loads, and a service gets
    /// a connection. Nothing of the request is known yet, and nothing of the user's is sent.
    fn warm(&self, _deadline: Instant) -> Result<()> {
        Ok(())
    }
    fn unload(&self) {}
    fn worker_pid(&self) -> Option<u32> {
        None
    }
    /// Whether this provider is already loaded and idle right now, so a latency-sensitive pass
    /// can consult it without waiting on cold start or a busy worker. Remote/stateless providers
    /// and test fakes default to `true`; local workers override this from live slot state.
    fn is_ready_now(&self) -> bool {
        true
    }
    /// Whether the model only edits dictations: see [`crate::is_made_for_dictation`].
    fn is_made_for_dictation(&self) -> bool {
        false
    }
    /// Reads the start of a request that is about to come, so the request itself has less to
    /// read. `req` holds the instructions and no transcript. A provider that keeps nothing
    /// between requests has nothing to do here.
    fn prime(&self, _req: &LlmRequest) -> Result<()> {
        Ok(())
    }
    /// Best-effort cooperative cancellation of the currently active or queued
    /// `complete_cancellable` request whose `LlmCancel` is already set, without unloading the
    /// worker. Does nothing for plain `complete` calls or requests whose `LlmCancel` has not
    /// been cancelled.
    fn cancel_in_flight(&self) {}
    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse>;
    /// Runs a completion that can be cancelled cooperatively via `cancel`. Callers signal
    /// cancellation by calling `cancel.cancel()` and then `cancel_in_flight()` to interrupt a
    /// waiting or active request promptly. Plain `complete` calls cannot be cancelled this way.
    /// Providers that do not override this method ignore `cancel` and delegate to `complete`.
    fn complete_cancellable(
        &self,
        req: &LlmRequest,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        let _ = cancel;
        self.complete(req, on_token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HotkeyEventKind {
    Down,
    Up,
    DoubleTap,
    Cancel,
    /// The shortcut that pastes the last dictation, once for each press.
    PasteLast,
    /// The shortcut that talks to Onset went down. Its release is `Up`, as for hold to talk, and
    /// another key while it is held is `Cancel`.
    TalkDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyEvent {
    pub kind: HotkeyEventKind,
    pub at_ms: u64,
}

pub trait HotkeyListener: Send {
    fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()>;
    fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()>;
    /// The shortcut that sends `HotkeyEventKind::PasteLast`, or none. It holds for a listener that
    /// runs and for each later start.
    fn set_paste_last(&mut self, _binding: Option<&HotkeyBinding>) -> Result<()> {
        Ok(())
    }
    /// The same for the shortcut that sends `HotkeyEventKind::TalkDown`.
    fn set_talk(&mut self, _binding: Option<&HotkeyBinding>) -> Result<()> {
        Ok(())
    }
    fn validate_binding(&self, binding: &HotkeyBinding) -> Result<()> {
        binding
            .validate()
            .map_err(|err| InflectError::Deliver(format!("invalid hotkey binding: {err}")))
    }
    fn stop(&mut self) -> Result<()>;
    fn tap_stats(&self) -> HotkeyTapStats {
        HotkeyTapStats::default()
    }
    fn set_tap_hooks(&mut self, _hooks: HotkeyTapHooks) {}
    fn ensure_active(&mut self) -> Result<HotkeyTapCheck> {
        Ok(HotkeyTapCheck::AlreadyEnabled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryOutcome {
    Pasted,
    CopiedToClipboard,
    /// The focused field takes secret text, or may take it. Nothing was pasted or copied, and
    /// nothing may be: the words stay out of the clipboard.
    RefusedSecureInput,
}

pub trait TextInjector: Send + Sync {
    fn deliver(&self, text: &str, behavior: &PasteBehavior) -> Result<DeliveryOutcome>;

    /// Pastes `text` for a shortcut whose keys may still be down, and then puts the clipboard back
    /// as it was. The words never stay on it, also when they cannot be pasted.
    fn paste_and_put_back(&self, text: &str) -> Result<DeliveryOutcome> {
        let behavior = PasteBehavior {
            paste_at_cursor: true,
            restore_clipboard: true,
        };
        self.deliver(text, &behavior)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    Granted,
    Denied,
    NotDetermined,
}

impl PermissionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::NotDetermined => "not_determined",
        }
    }
}

/// What the system allows, from asking it once for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionStates {
    pub microphone: PermissionState,
    pub accessibility: PermissionState,
    pub input_monitoring: PermissionState,
}

impl PermissionStates {
    pub const fn get(self, kind: PermissionKind) -> PermissionState {
        match kind {
            PermissionKind::Microphone => self.microphone,
            PermissionKind::Accessibility => self.accessibility,
            PermissionKind::InputMonitoring => self.input_monitoring,
        }
    }
}

pub trait Permissions: Send + Sync {
    fn check(&self, kind: PermissionKind) -> PermissionState;
    fn request(&self, kind: PermissionKind) -> Result<PermissionState>;
    fn open_settings(&self, _kind: PermissionKind) -> Result<()> {
        Err(InflectError::not_implemented("Permissions::open_settings"))
    }
    fn can_post_events(&self) -> bool {
        self.check(PermissionKind::Accessibility) == PermissionState::Granted
    }
    fn is_secure_keyboard_input_enabled(&self) -> bool {
        false
    }
}

pub trait FrontApp: Send + Sync {
    fn current(&self) -> Result<Option<AppContext>>;

    /// Why the focused field counts as one for secret text, or `None` for an ordinary one.
    /// Cheaper than `current` where the platform can skip what it does not need.
    fn secret_field(&self) -> Result<Option<SecretField>> {
        Ok(self.current()?.and_then(|app| app.secret_field()))
    }

    /// `current`, and the character right before the cursor in the focused field, for the space
    /// between that text and a dictation. No character when there is none, when text is selected,
    /// in a field that takes secret text, or when the app does not tell in time. Read while a
    /// dictation waits to be pasted, so a platform answers fast or not at all. The character
    /// belongs to the user's text: never log it or keep it.
    fn current_and_char_before_cursor(&self) -> Result<(Option<AppContext>, Option<char>)> {
        Ok((self.current()?, None))
    }

    /// The web page in `app`, asked again for a short while. For a browser that did not tell its
    /// address to `current`: some build what they tell only once they are asked. `None` when it
    /// still does not tell, or when another app or a secret field has the focus by then. Called on
    /// a thread of its own that no dictation waits for.
    fn web_page(&self, _app: &AppContext) -> Option<WebPage> {
        None
    }

    /// The full name on the account of the person at this computer, to spell it right where they
    /// sign a mail. It is theirs: never log it, keep it or show it.
    fn account_name(&self) -> Option<String> {
        None
    }

    /// The names of the apps that run, the one in front first, so that a dictation can spell
    /// them. No window titles, and none where the platform cannot tell. Read at key down on a
    /// thread of its own, held for that dictation and never logged.
    fn app_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// The text of the window in front, what is nearest to the cursor first, for the names a
    /// dictation may be about. Takes up to `budget`, and is never called on the way of a
    /// dictation. `None` when nothing may be read there (a password field, a private browser
    /// window, a password manager, secure input) and where the platform cannot read windows.
    fn screen_text(&self, _budget: Duration) -> Option<ScreenText> {
        None
    }

    /// The text field that has just taken a paste in `app`, to see whether the user corrects a
    /// name in it. `None` when another app is in front by now, when the field takes secret text,
    /// and where the platform cannot read fields. Called after the paste, on a thread of its own
    /// that also uses and drops what it gets.
    fn pasted_field(&self, _app: &AppContext) -> Option<Box<dyn PastedField>> {
        None
    }
}

/// What the window in front shows. It lives as long as one dictation: it cannot be serialized, so
/// that it gets into no file, log or message, and its `Debug` says only how much there is.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ScreenText {
    pub app_name: String,
    pub window_title: Option<String>,
    /// The text of the focused field right before the cursor, and right after it.
    pub before_cursor: String,
    pub after_cursor: String,
    /// The visible text in pieces, those nearest to the cursor first.
    pub pieces: Vec<String>,
}

impl ScreenText {
    pub fn is_empty(&self) -> bool {
        self.window_title.is_none()
            && self.before_cursor.is_empty()
            && self.after_cursor.is_empty()
            && self.pieces.is_empty()
    }
}

impl std::fmt::Debug for ScreenText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bytes = self.pieces.iter().map(String::len).sum::<usize>()
            + self.before_cursor.len()
            + self.after_cursor.len();
        write!(f, "ScreenText({} pieces, {bytes} bytes)", self.pieces.len())
    }
}

/// A part of the text in a field. It is the user's: never log it or keep it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FieldText {
    pub text: String,
    /// Where `text` starts in the field, in UTF-16 units.
    pub start: usize,
    /// `text` goes on to the end of the field.
    pub at_end: bool,
    /// Where the cursor is in the field, in UTF-16 units. `None` when text is selected.
    pub cursor: Option<usize>,
}

/// Says how much there is, and none of it, so that no log or test output can hold it.
impl std::fmt::Debug for FieldText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FieldText({} bytes)", self.text.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldRead {
    Text(FieldText),
    /// The app did not answer in time, or not with text.
    Unreadable,
    /// The user is in another field or app now, or the field takes secret text by now.
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldNews {
    /// The time is up.
    Nothing,
    /// The app says that the text or the cursor changed.
    Changed,
    /// The user went to another field or app.
    Left,
}

/// The text field a dictation went into. Every call has a time budget of its own, so an app that
/// hangs holds up only the thread that asks.
pub trait PastedField {
    /// Where the cursor is, in UTF-16 units. `None` when that is not known.
    fn cursor(&mut self) -> Option<usize>;
    /// The text in `range`, in UTF-16 units, as far as the field goes. Reads nothing outside it,
    /// and nothing at all once the user has left the field.
    fn read(&mut self, range: Range<usize>) -> FieldRead;
    /// One last read after `FieldNews::Left`, for a user who went to another field of the same
    /// app. `None` when they left the app.
    fn read_after_leaving(&mut self, _range: Range<usize>) -> Option<FieldText> {
        None
    }
    /// After `FieldNews::Left`: whether the user has come back to the very same field, so that it
    /// may be read again. Reads no text.
    fn is_back(&mut self) -> bool {
        false
    }
    /// Waits for news, at most `at_most`. A platform whose apps do not tell only waits.
    fn wait(&mut self, at_most: Duration) -> FieldNews {
        std::thread::sleep(at_most);
        FieldNews::Nothing
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &SecretRef) -> Result<Option<String>>;
    fn set(&self, key: &SecretRef, secret: &str) -> Result<()>;
    fn delete(&self, key: &SecretRef) -> Result<()>;
}

pub trait EngineObserver: Send + Sync {
    fn on_status_changed(&self, status: EngineStatus);
    fn on_audio_level(&self, level: AudioLevel);
    fn on_partial_text(&self, text: String);
    /// A dictation was delivered. `entry` is what History holds for it.
    fn on_dictation_finished(&self, entry: HistoryEntry);
    /// History kept a dictation that was not delivered: its text was not pasted, or the user
    /// cancelled it. `entry.status` says which. When the text could not be pasted, this follows
    /// the `on_error` for the same dictation. A cancelled dictation can arrive after the next one
    /// has started, because its text is worked out in the background.
    fn on_dictation_saved(&self, _entry: HistoryEntry) {}
    /// A dictation was not pasted and History does not hold it either, because it is off or
    /// could not be written. The app has the only copy of the words. Follows the `on_error` for
    /// the same dictation.
    fn on_dictation_unsaved(&self, _entry: HistoryEntry) {}
    /// The style of the dictation under way is known: once per dictation while app styles are
    /// on, shortly after the key goes down.
    fn on_style_chosen(&self, _choice: StyleChoice) {}
    /// The user corrected a name in the text field, and Onset added it to the vocabulary. Never
    /// sent while a dictation runs. `Engine::undo_learned` takes it out again.
    fn on_word_learned(&self, _word: LearnedWord) {}
    /// The user holds the shortcut that talks to Onset. The statuses that follow are of that, and
    /// not of a dictation.
    fn on_talk_started(&self) {}
    /// What the user said to Onset. It was not typed, and nobody keeps it.
    fn on_talk(&self, _words: String) {}
    /// Escape, while no dictation runs and the user may talk to Onset.
    fn on_escape(&self) {}
    fn on_download_progress(&self, progress: DownloadProgress);
    fn on_error(&self, error: InflectError);
    /// Whether this observer shows `on_partial_text` while the speaker is still talking.
    /// Streams decode display-only previews only for one that does, and only when the user
    /// turned `Settings::live_words` on.
    fn shows_live_text(&self) -> bool {
        false
    }
}
