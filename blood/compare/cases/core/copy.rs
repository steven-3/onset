use crate::table::Module;
use inflect_core::copy;
use inflect_core::{
    Activation, HistoryStatus, LanguageModels, ModeKind, ModelCapabilities, NotPastedReason,
    OwnSearch, Rewrite, Style,
};
use serde::{Deserialize, Serialize};

/// Every constant, under its name. The case fails when `copy.rs` gets one that is not here, and here
/// it has to be in the Blood table too.
macro_rules! words {
    ($($name:ident)*) => { &[$((stringify!($name), copy::$name)),*] };
}
#[rustfmt::skip]
const WORDS: &[(&str, &str)] = words![
    STATUS_READY
    STATUS_PAUSED
    STATUS_LISTENING
    STATUS_LISTENING_ELLIPSIS
    STATUS_TRANSCRIBING
    STATUS_REWRITING
    STATUS_INSERTING
    STATUS_COPYING
    STATUS_NO_SPEECH_MODEL
    STATUS_NO_SPEECH_MODEL_SELECTED
    MICROPHONE_ACCESS_OFF
    OPEN_SETTINGS
    DOWNLOAD
    CONFIRM_TEXT_INSERTED
    CONFIRM_COPIED_TO_CLIPBOARD
    HISTORY_STATUS_NOT_PASTED
    BLOCKED_BY_SYSTEM
    BLOCKED_BY_UNKNOWN
    HISTORY_STATUS_CANCELLED
    HISTORY_OFF
    HISTORY_EMPTY_PASTE
    HISTORY_EMPTY_COPY
    HISTORY_UNREADABLE
    HISTORY_NO_MATCH
    HISTORY_SEARCH
    HISTORY_OLDER
    HISTORY_FIX
    HISTORY_FIX_HEARD
    HISTORY_FIX_MEANT
    HISTORY_FIX_ABOUT
    HISTORY_FIX_NOT_FOUND
    HISTORY_FIX_TOO_LONG
    UNDO
    OWN_VOICE_ABOUT
    OWN_VOICE_ABOUT_IPHONE
    OWN_VOICE_MODEL
    FIX_SLIPS_ABOUT
    FIX_SLIPS_OFF
    FIX_SLIPS_ON
    FIX_SLIPS_PAUSED
    FIX_SLIPS_CONNECT
    FIX_SLIPS_SAY
    FIX_SLIPS_TYPE
    FIX_SLIPS_SPOKEN
    FIX_SLIPS_WRITTEN
    FIX_SLIPS_ACTIVE
    FIX_SLIPS_INACTIVE
    LEARN_NEEDS_HISTORY
    ANY_LANGUAGE_LABEL
    HISTORY_RAW
    HISTORY_HIDDEN
    PAGE_HISTORY
    PAGE_MODES
    PAGE_VOCABULARY
    PAGE_MODELS
    PAGE_SETTINGS
    SETTINGS_GENERAL
    SETTINGS_PRIVACY
    SETTINGS_ABOUT
    DAY_TODAY
    DAY_YESTERDAY
    SEARCH
    COPY
    COPIED
    DELETE
    CANCEL
    REMEMBER
    MORE
    SAVE
    DONE
    EDIT
    TRY_AGAIN
    WAIT_FOR_DICTATION
    MODE_NEW
    MODE_EDIT
    MODE_CREATE
    MODE_DELETE
    MODE_DELETE_ABOUT
    MODE_NAME
    MODE_INSTRUCTIONS
    MODE_REWRITE_WITH
    MODE_WORD_RULES
    MODE_BUILT_IN_MODEL
    MODE_TRY
    MODE_TRYING
    MODE_TRY_FIELD
    MODE_TRY_SAMPLE
    MODE_TRY_RULES_ONLY
    MODE_AUTO
    MODE_AUTO_ABOUT
    AUTO_APPS
    AUTO_APPS_SHOW
    AUTO_APPS_HIDE
    AUTO_OTHER_APPS
    AUTO_AS_OTHER_APPS
    AUTO_ADD_APP_ABOUT
    STYLE_SELECTED_MODE
    STYLE_ADD_APP
    STYLE_ADD_APP_ABOUT
    STYLE_CHOOSE_APP
    STYLE_NO_APPS
    WORD_ADD
    WORD_EDIT
    WORD_DELETE
    WORD_FIND
    WORD_NONE_FOUND
    WORD_UNREADABLE
    WORD_FIRST
    WORD_FIRST_ABOUT
    WORD_SPELLING
    WORD_HEARD_AS
    WORD_HEARD_AS_ABOUT
    WORD_LEARNED
    MODELS_SPEECH
    MODELS_REWRITING
    MODELS_SERVICES
    MODEL_DOWNLOAD
    MODEL_USE
    MODEL_IN_USE
    MODEL_NEXT
    MODEL_CONNECTING
    MODEL_CHECKING
    MODEL_DELETE
    MODEL_DELETE_ABOUT
    REWRITING_TIMES
    MODEL_CHANGE
    MODEL_SHOW_LESS
    SERVICE_CONNECTED
    SERVICE_SETTINGS
    SERVICE_MANAGE
    SERVICE_SETUP
    SERVICE_KEY_ABOUT
    SERVICE_ADVANCED
    SERVICE_CONNECT_ONE
    SERVICE_CONNECT_ANOTHER
    SERVICE_CHOOSE
    SERVICE_CONNECT
    SERVICE_DISCONNECT
    SERVICE_DISCONNECT_ABOUT
    SERVICE_NOT_USED
    SERVICE_URL
    SERVICE_KEY
    SERVICE_KEEP_KEY
    SERVICE_MODEL
    SERVICE_NEEDS_URL
    SERVICE_NEEDS_KEY
    SERVICE_NEEDS_MODEL
    SERVICE_TEST
    SERVICE_TESTING
    SERVICE_TEST_NAME
    SERVICE_TEST_ABOUT
    SERVICE_TEST_SAVE_FIRST
    SERVICE_TEST_PASSED
    SERVICE_BAD_KEY
    SERVICE_WRONG_MODEL
    SERVICE_UNREACHABLE
    SERVICE_NOT_AVAILABLE
    CHATGPT_CONTINUE
    CHATGPT_ABOUT
    CHATGPT_SIGNED_OUT
    BROWSER_AGAIN
    CHATGPT_WAITING
    CHATGPT_WAITING_ABOUT
    CHATGPT_PLAN_OFF
    CHATGPT_PLAN_OFF_ABOUT
    CHATGPT_ALLOW_PLAN
    CHATGPT_SIGN_IN_AGAIN
    CHATGPT_SIGN_IN_AGAIN_ABOUT
    CHATGPT_OTHER_ACCOUNT
    CHATGPT_MANAGE_USAGE
    CHATGPT_USAGE_PAGE
    CHATGPT_LIMIT
    CHATGPT_LIMIT_ABOUT
    CHATGPT_NOT_ELIGIBLE
    CHATGPT_PLAN_LIMITS
    CHATGPT_SLIPS_COST
    CHATGPT_TEST_ABOUT
    CHATGPT_NOT_REVOKED
    CHATGPT_DECLINED
    CHATGPT_TIMED_OUT
    CHATGPT_WRONG_ACCOUNT
    CHATGPT_SIGN_IN_FAILED
    CHATGPT_SIGN_IN_OFFLINE
    CHATGPT_NOT_KEPT
    CHATGPT_PAGE_DONE
    CHATGPT_PAGE_FAILED
    CHATGPT_PAGE_OLD
    MODEL_CANCEL_DOWNLOAD
    MODEL_SPEECH_CONNECTING
    MODEL_SPEECH_CHECKING
    MODEL_REWRITE_CONNECTING
    MODEL_REWRITE_CHECKING
    MODEL_SPEECH_QUEUED
    MODEL_REWRITE_QUEUED
    MODEL_NOT_CHOSEN
    LANGUAGE_MODEL_OFFER
    LANGUAGE_MODEL_WITHOUT
    MIC_NONE
    MIC_NOT_CONNECTED
    MIC_CHOSEN_GONE
    MIC_DISCONNECTED
    MIC_CHANGED
    MIC_BUSY
    MIC_FAILED
    DICTATION_KEPT
    DICTATION_LOST
    DICTATION_LOST_HISTORY_OFF
    SPEECH_MODEL_NOT_LOADED
    SPEECH_MODEL_NOT_LOADED_KEPT
    MIC_WORDS_KEPT
    NET_NOT_TRUSTED
    NET_REFUSED
    UPDATE_CHECK
    UPDATE_CHECKING
    UPDATE_UP_TO_DATE
    UPDATE_READY
    UPDATE_NOW
    UPDATE_RESTART
    UPDATE_NEWER_FORMAT
    UPDATE_OPEN_RELEASES
    UPDATE_CURRENT
    UPDATE_STUCK
    UPDATE_GOES_ON
    UPDATE_RESTARTS
    UPDATE_LATER
    UPDATE_CLOSE
    PASTE_LAST_ABOUT
    PASTE_LAST_RECORD
    PASTE_LAST_NEEDS_KEY
    PASTE_LAST_SAME_KEYS
    PASTE_LAST_NOTHING
    HELPER_WAITS
    HELPER_FINISHED
    HELPER_FAILED
    HELPER_UNTITLED
    HELPER_OPEN
    HELPER_SHOW
    HELPER_LATER
    HELPER_WAITING
    HELPER_ABOUT
    HELPER_CONNECT
    HELPER_CONNECT_TITLE
    HELPER_CONNECT_ANOTHER
    HELPER_OPEN_APP
    HELPER_ADDRESS
    HELPER_ADDRESS_EXAMPLE
    HELPER_ADDRESS_ABOUT
    HELPER_ASKING
    HELPER_IN_BROWSER
    HELPER_IN_BROWSER_ABOUT
    HELPER_SIGN_IN_AGAIN
    HELPER_DISCONNECT_ABOUT
    HELPER_NOT_REVOKED
    HELPER_OLD_SYSTEM
    HELPER_NOT_BUILT
    HELPER_CONNECTING
    HELPER_SIGN_IN_NEEDED
    HELPER_UNREACHABLE
    HELPER_TOO_OLD
    HELPER_LOCKED
    HELPER_BAD_ADDRESS
    HELPER_NOT_FOUND
    HELPER_DENIED
    HELPER_TIMED_OUT
    HELPER_NO_TOKEN
    HELPER_TOO_MANY
    HELPER_KEYCHAIN
    HELPER_BAD_COMMAND
    HELPER_ALERTS
    HELPER_ALERTS_ABOUT
    CONNECTION_T3_CODE
    CONNECTION_T3_CODE_ABOUT
    CONNECTION_CALENDAR
    CONNECTION_CALENDAR_ABOUT
    CONNECTION_REMINDERS
    CONNECTION_REMINDERS_ABOUT
    CONNECTION_CLAUDE_CODE
    CONNECTION_CODEX
    CONNECTION_AGENT_ABOUT
    CONNECTION_AGENT_NOT_ALLOWED
    CONNECTION_AGENT_PARTLY
    CONNECTION_AGENT_HOOKS_OFF
    CONNECTION_AGENT_UNREADABLE
    CONNECTION_AGENT_NOT_WRITTEN
    CONNECTION_GROK
    CONNECTION_GROK_ABOUT
    CONNECTION_GROK_ANSWERS
    CONNECTION_GROK_NOT_ASKED
    CONNECTION_GROK_BOT
    CONNECTION_GROK_BOT_ABOUT
    CONNECTION_SEARCH
    CONNECTION_SEARCH_ABOUT
    CONNECTION_SEARCH_ON
    CONNECTION_SEARCH_REFUSED
    CONNECTION_SEARCH_NO_CREDIT
    SEARCH_KEY_ABOUT
    SEARCH_GET_KEY
    SEARCH_KEY_PAGE
    SEARCH_TEST_ABOUT
    SEARCH_DISCONNECT_ABOUT
    ASK_AGENT_NONE
    ASK_NO_AGENTS
    HAND_OVER_COPIED
    ASK_GROK_BOT_EMPTY
    ASK_GROK_BOT_EMPTY_ABOUT
    AGENDA_JOIN
    AGENDA_DONE
    AGENDA_STOP
    AGENDA_MORE
    AGENDA_EVENT
    AGENDA_REMINDER
    AGENDA_TODAY
    AGENDA_BED
    AGENDA_BREAK
    AGENDA_COMING
    AGENDA_DAY
    AGENDA_TOMORROW
    AGENDA_OFF
    AGENDA_ABOUT
    AGENDA_ALLOW
    AGENDA_SYSTEM_SETTINGS
    AGENDA_ASKING
    AGENDA_CALENDAR_UNASKED
    AGENDA_CALENDAR_REFUSED
    AGENDA_CALENDAR_LIMITED
    AGENDA_REMINDERS_UNASKED
    AGENDA_REMINDERS_REFUSED
    AGENDA_NOT_DONE
    PASTE_LAST_ABOUT
    PASTE_LAST_RECORD
    PASTE_LAST_NEEDS_KEY
    PASTE_LAST_SAME_KEYS
    PASTE_LAST_NOTHING
    SETTINGS_HELPER
    BUDDY_NAME
    BUDDY_KEEP_OPEN
    BUDDY_UNPIN
    BUDDY_FOLLOW_UP
    CHAT_OPEN
    CHAT_FIELD
    BUDDY_SEND
    BUDDY_ANSWERING
    TALK_TO_ONSET
    TALK_ABOUT
    TALK_RECORD
    TALK_SAME_AS_HOLD
    TALK_SAME_AS_PASTE_LAST
    ANSWERS_ABOUT
    ANSWERS_CONNECT
    ANSWERS_OTHER
    ANSWERS_ON
    ASK_REMINDER_PLACE
    ASK_REMINDER_PLACE_ABOUT
    ASK_WINDOW
    ASK_WINDOW_ALLOW
    TOOL_ALLOW
    TOOL_ASKS
    SERVES_QUESTION
    SERVES_DECLINE
    SERVES_ON
    SERVES_WAITS
    SERVES_TAKEN
    ASK_THINKING
    ASK_SEARCHING
    ASK_SEARCH_FAILED
    ASK_NOT_HEARD
    ASK_NOTHING_WAITS
    ASK_NOTHING_NEXT
    ASK_NOTHING_TODAY
    ASK_NOTHING_TOMORROW
    ASK_NOTHING_OPEN
    ASK_NOTHING_FORGOTTEN
    ASK_NEXT
    ASK_TODAY
    ASK_TOMORROW
    ASK_THIS_WEEK
    ASK_NEXT_WEEK
    ASK_THIS_WEEKEND
    ASK_NEXT_WEEKEND
    ASK_ALL_DAY
    ASK_FREE
    ASK_NO_REMINDERS
    BOARD_YES
    BOARD_NO
    BOARD_PICK
    BOARD_DONE
    BOARD_NOW
    ASK_OPEN
    ASK_FORGOTTEN
    ASK_WAITS
    ASK_YESTERDAY
    ASK_NO_SOURCES
    ASK_NO_SOURCES_ABOUT
    ASK_SETTINGS
    ASK_REMINDER_UNTITLED
    ASK_REMINDER_ADDED
    ASK_REMINDER_NO_TIME
    ASK_REMINDER_EMPTY
    ASK_REMINDER_EMPTY_ABOUT
    ASK_REMINDER_REPEATS
    ASK_REMINDER_REPEATS_ABOUT
    ASK_REMINDER_REFUSED
    ASK_REMINDER_REFUSED_ABOUT
    ASK_REMINDER_FAILED
    ASK_REMINDER_REMOVED
    ASK_REMINDER_NOT_REMOVED
    ASK_EVENT_ADDED
    ASK_EVENT_ADDED_ALL_DAY
    ASK_EVENT_WHEN
    ASK_EVENT_CLOCK
    ASK_EVENT_DAY
    ASK_EVENT_OVER
    ASK_EVENT_SAY_WHEN
    ASK_EVENT_SAY_CLOCK
    ASK_EVENT_SAY_DAY
    ASK_EVENT_EMPTY
    ASK_EVENT_EMPTY_ABOUT
    ASK_EVENT_REPEATS
    ASK_EVENT_REPEATS_ABOUT
    ASK_EVENT_OFF
    ASK_EVENT_OFF_ABOUT
    ASK_EVENT_REFUSED
    ASK_EVENT_REFUSED_ABOUT
    ASK_EVENT_FAILED
    ASK_EVENT_REMOVED
    ASK_EVENT_NOT_REMOVED
    ASK_APP_NONE_ABOUT
    ASK_APP_FAILED
    ASK_NOTHING_TO_UNDO
    ASK_SHOT_SAVED
    ASK_SHOT_COPIED
    ASK_SHOT_FAILED
    ASK_SHOT_REFUSED
    ASK_SHOT_REFUSED_ABOUT
    LOOK_FAILED
    WEATHER_CREDIT
    WEATHER_WHERE
    WEATHER_WHERE_ABOUT
    WEATHER_TOO_FAR
    WEATHER_TOO_FAR_ABOUT
    PICTURE_SOURCE
    PICTURE_UNKNOWN_ABOUT
    SHOT_LAST
    SHOT_NONE
    SHOT_NONE_ABOUT
    SHOT_GONE
    SHOT_GONE_ABOUT
    RECALL_LAST
    RECALL_COPIED
    RECALL_COPY_FAILED
    RECALL_COPY_ONE
    RECALL_COPY_SOME
    RECALL_NEWEST
    RECALL_NONE_ABOUT
    RECALL_OFF_ABOUT
    RECALL_HIDDEN
    RECALL_HIDDEN_ABOUT
    MAC_NAME
    MAC_BATTERY
    SPEND
    SPEND_TODAY
    SPEND_WEEK
    SPEND_ALL
    SPEND_MONEY
    SPEND_TOKENS
    SPEND_REQUESTS
    SPEND_SEARCHES
    SPEND_MODEL
    SPEND_IN_PLAN
    SPEND_FREE
    SPEND_UNKNOWN
    SPEND_NOTHING
    SPEND_NOTHING_ABOUT
    SPEND_LISTED
    MAC_STORAGE
    MAC_VOLUME
    MAC_MUTED
    MAC_NO_BATTERY
    MAC_PLUGGED_IN
    MAC_FULL
    MAC_CHARGING
    MAC_ON_BATTERY
    MAC_NO_VOLUME
    MAC_NO_VOLUME_ABOUT
    MAC_WIFI
    MAC_WIFI_ABOUT
    MUSIC_PLAYING
    MUSIC_PAUSED
    MUSIC_NEXT
    MUSIC_PREVIOUS
    MUSIC_NOT_OPEN
    MUSIC_NOT_OPEN_ABOUT
    MUSIC_SILENT
    MUSIC_SILENT_ABOUT
    MUSIC_REFUSED_ABOUT
    MUSIC_SEARCHED_ABOUT
    WINDOW_CENTER
    WINDOW_LEFT
    WINDOW_RIGHT
    WINDOW_TOP
    WINDOW_BOTTOM
    WINDOW_FULL
    WINDOW_CORNER
    WINDOW_NEXT_SCREEN
    WINDOW_ONE_SCREEN
    WINDOW_RESIZED
    WINDOW_BIGGER
    WINDOW_SMALLER
    WINDOW_BACK
    WINDOW_NONE
    WINDOW_NONE_ABOUT
    ASKED_NOTHING
    ASKED_ALL
    MAP_WHERE_ABOUT
    ASK_NO_SERVICE
    ASK_NO_SERVICE_ABOUT
    ASK_OFFLINE
    ASK_TRY_AGAIN
    ASK_TIMER
    ASK_TIMER_WAKE
    ASK_TIMER_UP
    ASK_TIMER_STOP
    ASK_TIMER_STOPPED
    ASK_TIMERS_STOPPED
    ASK_TIMER_NONE
    ASK_TIMER_WHICH
    ASK_TIMER_EMPTY
    ASK_TIMER_EMPTY_ABOUT
    ASK_TIMER_TOO_LONG
    ASK_TIMER_TOO_LONG_ABOUT
    ASK_TIMER_TOO_MANY
    ASK_TIMER_TOO_MANY_ABOUT
    ASK_TIMER_SILENT
    THREADS_LOOKING
    THREADS_NOT_CONNECTED
    THREADS_NOT_CONNECTED_ABOUT
    THREADS_NO_REPLY
    THREADS_NO_REPLY_ABOUT
    THREADS_ALL
    THREADS_NONE
    THREADS_WORKING
    THREADS_NONE_WORKING
    THREADS_FINISHED
    THREADS_NONE_FINISHED
    THREADS_FAILED
    THREADS_NONE_FAILED
    THREADS_TODAY
    THREADS_NONE_TODAY
    THREADS_IS_WORKING
    THREADS_IS_APPROVAL
    THREADS_IS_FINISHED
    THREADS_IS_FAILED
    THREADS_IS_STOPPED
    THREADS_IS_IDLE
    THREADS_STILL_WORKS
    THREADS_NEEDS_APPROVAL
    THREADS_WAS_STOPPED
    THREADS_NOT_STARTED
    THREADS_WHICH
    THREADS_NO_WORDS
    THREADS_NO_WRITING
    THREADS_NO_WRITING_ABOUT
    THREADS_WRITING_OFF
    THREADS_WRITING_OFF_ABOUT
    THREADS_NOT_ALLOWED
    THREADS_NOT_ALLOWED_ABOUT
    THREADS_ALLOW
    THREADS_MAY_WRITE
    THREADS_MAY_WRITE_LITTLE
    THREADS_IN_BROWSER
    THREADS_MAY_READ
    THREADS_READ_ONLY
    THREADS_ASKS_SEVERAL
    THREADS_ASKS_SEVERAL_ABOUT
    THREADS_SEND
    THREADS_SEND_AGAIN
    THREADS_CANCEL
    THREADS_ANSWER
    THREADS_PICK_ONE
    THREADS_EMPTY
    THREADS_TOO_LONG
    THREADS_SENDING
    THREADS_STARTED
    THREADS_STEERED
    THREADS_QUEUED
    THREADS_ANSWERED
    THREADS_SIGN_IN_ENDED
    THREADS_TOO_LITTLE
    THREADS_GONE
    THREADS_ANSWERED_ALREADY
    THREADS_ANSWERED_LIKELY
    THREADS_ANSWERED_SAME
    THREADS_CLOSED
    THREADS_REFUSED
    THREADS_TOO_LATE
    THREADS_UNSURE_ABOUT
    UPDATE_REPLACE_BY_HAND
    UPDATE_REOPEN
    UPDATE_CHECK_WAITS
    UPDATE_DICTATION_UNSAVED
    REWRITE_REPLACE
    REWRITE_ALLOW
    REWRITE_NOTHING
    REWRITE_TOO_LONG
    REWRITE_TOO_LONG_ABOUT
    REWRITE_PRIVATE
    REWRITE_PRIVATE_ABOUT
    REWRITE_CLICK
    REWRITE_SAME
    REWRITE_SAME_ABOUT
    REWRITE_DONE
    REWRITE_DONE_ABOUT
    REWRITE_UNDO
    REWRITE_MOVED
    REWRITE_MOVED_ABOUT
    REWRITE_FAILED
    REWRITE_COPY_ABOUT
    ASK_REPEAT_UNCLEAR
    ASK_REPEAT_UNCLEAR_ABOUT
    CHANGE_NONE_ABOUT
    FILE_OPENED
    FILE_SHOWN
    FILE_SHOWN_ABOUT
    FILE_IN_FINDER
    FILE_NONE
    FILE_NONE_ABOUT
    FOLDER_HOME
    FOLDER_ICLOUD
    FOLDER_FAILED
    APPS_NONE_OPEN
    APP_IN_FRONT
    APP_IS_HIDDEN
    APP_ASKED_ABOUT
    APP_KEPT
    OTHERS_HIDDEN
    OTHERS_NONE
    WINDOW_MINIMIZED
    PANE_FAILED
    PANE_SWITCH
    PANE_SWITCH_ABOUT
    DISPLAY_FAILED
    STEPS_WORKING
    STEPS_DONE
    STEPS_NONE
    STEP_OPENED
    STEP_LEFT
    STEP_RIGHT
    STEP_DONE
    STEP_NOT_DONE
    STEP_TWO
    STEP_ALONE
    CHANGE_WHICH
    CHANGE_NO_DAY
    CHANGE_WHEN
    CHANGE_DONE
    CHANGE_DONE_REPEATS
    CHANGE_MOVED
    CHANGE_UNDONE
    CHANGE_FAILED
    CHANGE_WHICH_ABOUT
    BRIEF_NO_CALENDAR
    BRIEF_COMING
    BRIEF_NO_WEATHER
    BRIEF_NO_REMINDERS
];
const SOURCE: &str = include_str!("../../../../crates/inflect-core/src/copy.rs");

#[derive(Serialize, Deserialize, Clone, Copy)]
enum Models {
    None,
    ForDictation,
    FollowInstructions,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
enum Speech {
    None,
    Installed,
    InUse,
}

/// What any of the lines can hold.
#[derive(Serialize, Deserialize)]
struct Say {
    line: String,
    text: String,
    other: Option<String>,
    list: Vec<String>,
    number: u64,
    small: u32,
    on: bool,
    also: bool,
    activation: Activation,
    reason: NotPastedReason,
    status: HistoryStatus,
    rewrite: Rewrite,
    style: Option<Style>,
    kind: ModeKind,
    models: Models,
    speech: Speech,
    abilities: ModelCapabilities,
}

fn say(s: &Say) -> Option<String> {
    let (text, other) = (s.text.as_str(), s.other.as_deref());
    let percent = s.small.min(100) as u8;
    let models = match s.models {
        Models::None => LanguageModels::None,
        Models::ForDictation => LanguageModels::ForDictation,
        Models::FollowInstructions => LanguageModels::FollowInstructions,
    };
    Some(match s.line.as_str() {
        "learned_word" => copy::learned_word(text),
        "only_language" => copy::only_language(text),
        "mode_try_title" => copy::mode_try_title(text),
        "mode_sends_text" => copy::mode_sends_text(text),
        "mode_try_sends_text" => copy::mode_try_sends_text(text),
        "auto_mode_in" => copy::auto_mode_in(text),
        "auto_apps_not_in_use" => copy::auto_apps_not_in_use(text),
        "style_rule_name" => copy::style_rule_name(text),
        "style_remove_app" => copy::style_remove_app(text),
        "delete_question" => copy::delete_question(text),
        "service_disconnect_question" => copy::service_disconnect_question(text),
        "service_used_for" => copy::service_used_for(text),
        "update_downloading" => copy::update_downloading(text),
        "update_ready" => copy::update_ready(text),
        "update_installing" => copy::update_installing(text),
        "update_install_waits" => copy::update_install_waits(text),
        "update_check_failed" => copy::update_check_failed(text),
        "update_download_failed" => copy::update_download_failed(text),
        "update_install_failed" => copy::update_install_failed(text),
        "update_done" => copy::update_done(text),
        "model_speech_download" => copy::model_speech_download(s.number),
        "model_speech_download_again" => copy::model_speech_download_again(s.number),
        "model_speech_question" => copy::model_speech_question(s.number),
        "size_label" => copy::size_label(s.number),
        "model_speech_downloading" => copy::model_speech_downloading(percent),
        "model_rewrite_downloading" => copy::model_rewrite_downloading(percent),
        "net_refused" => copy::net_refused(u16::try_from(s.small).unwrap_or(0)),
        "language_model_keeps_text" => copy::language_model_keeps_text(),
        "shortcut_hint" => copy::shortcut_hint(text, s.activation),
        "talk_hint" => copy::talk_hint(text, s.activation),
        "not_pasted_reason" => copy::not_pasted_reason(s.reason, other),
        "not_pasted_line" => copy::not_pasted_line(s.reason, other, s.on),
        "own_voice_about" => {
            let model = other.map(|name| (name, s.abilities));
            let (about, works) = copy::own_voice_about(s.on, model, s.also);
            format!("{about} {works}")
        }
        "mode_in_use" => copy::mode_in_use(s.on, text, other),
        "style_origin" => copy::style_origin(s.style.unwrap_or(Style::Casual), text, s.on),
        "style_examples_on_windows" => copy::style_examples_on_windows(text)?.to_owned(),
        "word_heard_as" => copy::word_heard_as(&s.list),
        "word_delete_about" => copy::word_delete_about(text, &s.list),
        "models_speech_about" => match s.speech {
            Speech::None => copy::models_speech_about(false, false),
            Speech::Installed => copy::models_speech_about(true, false),
            Speech::InUse => copy::models_speech_about(s.on, true),
        }
        .to_owned(),
        "models_rewriting_about" => copy::models_rewriting_about(models).to_owned(),
        "model_license" => {
            let it = copy::model_license(text)?;
            format!("{} {} {}", it.about, it.read, it.page)
        }
        "models_services_about" => copy::models_services_about(s.on).to_owned(),
        "model_about" => copy::model_about(text, s.small as usize, s.number),
        "service_rewrites" => copy::service_rewrites(&s.list),
        "model_best_for" => copy::model_best_for(text)?.to_owned(),
        "rewriting_model_about" => copy::rewriting_model_about(text, other.unwrap_or("528 MB"))?,
        "service_usage" => copy::service_usage(&s.list, s.on),
        "fix_slips_consent" => copy::fix_slips_consent(text, other),
        "language_model_needed" => copy::language_model_needed(models)?.to_owned(),
        "rewrite_label" => copy::rewrite_label(&s.rewrite),
        "helper_count" => copy::helper_count(s.number % 4, (s.number >> 2) % 4, (s.number >> 4) % 4, (s.number >> 6) % 4),
        "helper_more" => copy::helper_more(s.number),
        "spend_title" => copy::spend_title(text),
        "spend_since" => copy::spend_since(text),
        "spend_in_out" => copy::spend_in_out(text, other.unwrap_or("")),
        "spend_by" => copy::spend_by(s.number),
        "spend_not_priced" => copy::spend_not_priced(s.number),
        "spend_planned" => copy::spend_planned(s.number),
        "helper_waiting_count" => copy::helper_waiting_count(s.number),
        "helper_connected" => copy::helper_connected(&s.text),
        "threads_span" => copy::threads_span(s.number % 200_000_000),
        "threads_silent" => copy::threads_silent(&s.text),
        "threads_no_name" => copy::threads_no_name(&s.text),
        "threads_send_to" => copy::threads_send_to(&s.text),
        "threads_answer_to" => copy::threads_answer_to(&s.text),
        "threads_sent_to" => copy::threads_sent_to(&s.text),
        "threads_not_sent_to" => copy::threads_not_sent_to(&s.text),
        "threads_unsure_to" => copy::threads_unsure_to(&s.text),
        "connection_machines" => copy::connection_machines(s.number % 4, (s.number >> 2) % 4),
        "connection_missing" => copy::connection_missing(&s.text),
        "connections_missing" => copy::connections_missing(&s.list),
        "ask_not_connected" => copy::ask_not_connected(&s.text),
        "agenda_off_about" => copy::agenda_off_about(&s.text),
        "clock_time" => copy::clock_time((s.number % 1440) as u32, s.number % 7 < 3),
        "agenda_in" => copy::agenda_in(s.number % 1500),
        "agenda_started" => copy::agenda_started(s.number % 1500),
        "agenda_at" => copy::agenda_at(&s.text, s.number % 2 == 0),
        "agenda_flight" => copy::agenda_flight(&s.text, s.number % 1500),
        "agenda_due_today" => copy::agenda_due_today(s.number),
        "agenda_several" => copy::agenda_several(s.number % 4, (s.number >> 2) % 4),
        "answers_with" => copy::answers_with(text),
        "answers_consent" => {
            let own = [OwnSearch::No, OwnSearch::Included, OwnSearch::Paid][s.number as usize % 3];
            copy::answers_consent(text, own, s.other.as_deref())
        }
        "answers_use" => copy::answers_use(text),
        "ask_hint" => copy::ask_hint(text),
        "chat_hint" => copy::chat_hint(text),
        "chat_open_about" => copy::chat_open_about(text),
        "ask_service" => copy::ask_service(text),
        "ask_nothing_on" => copy::ask_nothing_on(text),
        "ask_open_source" => copy::ask_open_source(text),
        "ask_open_through_google" => copy::ask_open_through_google(text),
        "ask_window_about" => copy::ask_window_about(text),
        "tool_ask" => copy::tool_ask(text),
        "tool_ask_about" => copy::tool_ask_about(text, s.on),
        "tool_click" => copy::tool_click(text),
        "tool_working" => copy::tool_working(text),
        "serves_from" => copy::serves_from(text),
        "serves_open" => copy::serves_open(text),
        "serves_told" => copy::serves_told(text),
        "serves_late" => copy::serves_late(text),
        "serves_agent_about" => copy::serves_agent_about(text),
        "hand_over_paste" => copy::hand_over_paste(text),
        "ask_too_slow" => copy::ask_too_slow(text),
        "weather_sky" => copy::weather_sky(s.number % 101).to_owned(),
        "weather_chance" => copy::weather_chance(s.number % 101, s.on),
        "weather_range" => copy::weather_range(text, other.unwrap_or("17°")),
        "weather_on" => copy::weather_on(text, other.unwrap_or("Friday")),
        "weather_unknown" => copy::weather_unknown(text),
        "map_title" => copy::map_title(text, other.unwrap_or("Lisbon")),
        "map_found" => copy::map_found(s.number % 6),
        "map_open" => copy::map_open(text),
        "map_unknown" => copy::map_unknown(other.unwrap_or(""), text),
        "shot_label" => copy::shot_label(text),
        "recall_title" => copy::recall_title(s.number % 4, text),
        "recall_label" => copy::recall_label(other.unwrap_or("14:05"), text),
        "battery_title" => copy::battery_title(s.number % 101),
        "battery_time" => copy::battery_time(s.number % 700, s.on),
        "storage_size" => copy::storage_size(s.number % 9_000_000_000_000),
        "storage_free" => copy::storage_free(text),
        "storage_of" => copy::storage_of(text),
        "volume_title" => copy::volume_title(s.number % 101),
        "music_song" => copy::music_song(text, other.unwrap_or("")),
        "music_refused" => copy::music_refused(text),
        "music_failed" => copy::music_failed(text),
        "music_searched" => copy::music_searched(text),
        "window_failed" => copy::window_failed(text),
        "window_not_open" => copy::window_not_open(text),
        "window_size" => copy::window_size(text, s.number % 5000, s.number % 3000),
        "asked_at" => copy::asked_at(text, s.number % 9, s.number % 60),
        "asked_only" => copy::asked_only(s.number % 6),
        "ask_latest" => copy::ask_latest(text),
        "ask_about" => copy::ask_about(text),
        "ask_can_you_tell" => copy::ask_can_you_tell(text),
        "ask_named_bot" => copy::ask_named_bot(other.unwrap_or("Travel"), text),
        "picture_unknown" => copy::picture_unknown(text),
        "picture_credit" => copy::picture_credit(other.unwrap_or(""), text),
        "picture_label" => copy::picture_label(text, other.unwrap_or("Ada")),
        "ask_failed" => copy::ask_failed(text),
        "ask_offline_about" => copy::ask_offline_about(text),
        "timer_span" => copy::timer_span(s.number % 100_000),
        "timer_for" => copy::timer_for(s.number % 100_000),
        "timer_of" => copy::timer_of(s.number % 100_000),
        "timer_left" => copy::timer_left(s.number % 100_000),
        "timer_left_short" => copy::timer_left_short(s.number % 100_000),
        "timer_ends" => copy::timer_ends(&s.text),
        "timer_ended" => copy::timer_ended(s.number % 1500),
        "timers_running" => copy::timers_running(s.number % 9),
        "event_until" => copy::event_until(&s.text),
        "event_say" => copy::event_say("at 1", &s.text),
        "rewrite_allow_about" => copy::rewrite_allow_about(&s.text),
        "rewrite_nothing_about" => copy::rewrite_nothing_about(&s.text),
        "rewrite_more" => copy::rewrite_more(s.number % 9),
        "ask_every" => copy::ask_every(s.number % 9, &s.text),
        "ask_repeat_added" => copy::ask_repeat_added(&s.text),
        "change_none" => copy::change_none(&s.text),
        "change_when_about" => copy::change_when_about(&s.text),
        "brief_first" => copy::brief_first(&s.text, &s.text),
        "brief_leave_by" => copy::brief_leave_by(&s.text, &s.text),
        "brief_leave_now" => copy::brief_leave_now(&s.text),
        "file_failed" => copy::file_failed(text),
        "file_none" => copy::file_none(text),
        "app_quit" => copy::app_quit(text),
        "app_asked" => copy::app_asked(text),
        "app_hidden" => copy::app_hidden(text),
        "app_failed" => copy::app_failed(text),
        "apps_open" => copy::apps_open(s.number),
        "steps_some" => copy::steps_some(s.number, s.number),
        "app_none" => copy::app_none(&s.text),
        "apps_several" => copy::apps_several(&s.text),
        "ask_reminder_when" => {
            let day = match s.number % 3 {
                0 => copy::AskDay::Today,
                1 => copy::AskDay::Tomorrow,
                _ => copy::AskDay::Other(s.text.clone()),
            };
            copy::ask_reminder_when(&day, other)
        }
        "mode_summary" => copy::mode_summary(&s.kind).to_owned(),
        "mode_example" => copy::mode_example(&s.kind)?.to_owned(),
        "history_status_label" => copy::history_status_label(s.status)?.to_owned(),
        "format_delivery_confirmation" => copy::format_delivery_confirmation(s.on, other, s.style),
        _ => "missing in cases/core/copy.rs".to_owned(),
    })
}

/// The name of everything public in `copy.rs` that starts with `kind`.
fn named(kind: &str) -> Vec<String> {
    let lines = SOURCE.lines().filter_map(|line| line.strip_prefix(kind));
    lines
        .map(|rest| rest.split([':', '(', '<']).next().unwrap().to_owned())
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut names = named("pub const ");
    names.retain(|name| !name.starts_with("fn "));
    module.case("word", names, |name| {
        let word = WORDS.iter().find(|word| word.0 == name);
        word.map_or("missing in cases/core/copy.rs", |word| word.1)
    });
    let mut lines = named("pub fn ");
    lines.extend(named("pub const fn "));
    let mut texts = module.some_texts(1_000);
    texts.retain(|text| text.len() < 300);
    let words = ["mail", "messages", "chat", "terminals", "code", "assistants", "AGPL-3.0", "agpl", "MIT", " ", "",
        "cohere-transcribe-2.0-nano", "cohere-transcribe-2.0", "parakeet-unified-en-0.6b", "whisper-large-v3-turbo",
        "openwhispr-text-edit-0.8b-v1-q4_k_m", "qwen3.5-4b-q4_k_m", "qwen2.5-1.5b-instruct-q4_k_m"];
    let words = words.map(str::to_owned);
    let mut random = module.random();
    let asked: Vec<Say> = (0..60_000)
        .map(|n| {
            let mut text = || random.mostly(&texts, &words).clone();
            let (one, other, few) = (text(), text(), [text(), text(), text(), text()]);
            let outcome = random.pick(&[
                "\"used\"", "\"partly_used\"", "\"no_model\"", "{\"refused\":\"password_field\"}",
                "{\"refused\":\"too_long\"}", "\"too_slow\"", "\"model_error\"", "\"still_loading\"",
            ]);
            let rewrite = format!("{{\"outcome\":{outcome},\"service\":{}}}", random.one_in(2));
            let kind = match random.below(6) {
                0 => ModeKind::Raw,
                1 => ModeKind::Clean,
                2 => ModeKind::Professional,
                3 => ModeKind::Casual,
                4 => ModeKind::Prompt,
                _ => ModeKind::Custom { instructions: other.clone() },
            };
            Say {
                line: lines[n % lines.len()].clone(),
                text: if random.one_in(5) { random.pick(&words).clone() } else { one },
                other: (!random.one_in(3)).then_some(other),
                list: few[random.below(5)..].to_vec(),
                number: random.next() >> random.below(64),
                small: (random.next() >> (32 + random.below(32))) as u32,
                on: random.one_in(2),
                also: random.one_in(2),
                activation: *random.pick(&[Activation::Hold, Activation::Toggle, Activation::HoldAndDoubleTap]),
                reason: *random.pick(&[NotPastedReason::DeliveryFailed, NotPastedReason::SecureField]),
                status: *random.pick(&[
                    HistoryStatus::Delivered,
                    HistoryStatus::NotPasted(NotPastedReason::SecureField),
                    HistoryStatus::Cancelled,
                ]),
                rewrite: serde_json::from_str(&rewrite).unwrap(),
                style: random.one_in(2).then(|| *random.pick(&Style::ALL)),
                kind,
                models: *random.pick(&[Models::None, Models::ForDictation, Models::FollowInstructions]),
                speech: *random.pick(&[Speech::None, Speech::Installed, Speech::InUse]),
                abilities: ModelCapabilities {
                    vocabulary_hints: random.one_in(2),
                    word_timings: random.one_in(2),
                    streaming: random.one_in(2),
                },
            }
        })
        .collect();
    module.case("say", asked, say);
}
