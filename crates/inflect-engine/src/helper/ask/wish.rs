//! What somebody wants who talks to Onset, by rules alone. A command has to be a whole sentence of
//! nothing else. Whatever has a word too many is a question.

use super::when::{When, read};
use super::words::Words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotOf {
    Window,
    /// The user picks a part of the screen.
    Part,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum List {
    Next,
    Today,
    Tomorrow,
    Open,
    Forgotten,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    Nothing,
    NeverMind,
    Undo,
    Shot {
        of: ShotOf,
        copies: bool,
    },
    Remind {
        /// Empty when only a time was said.
        title: String,
        when: When,
    },
    /// "Remind me", and neither what nor when.
    RemindOfNothing,
    /// "Every day at 9", which Onset does not do.
    RemindAgainAndAgain,
    OpenThread,
    List(List),
    Question,
}

/// Before and after what is meant.
const BEFORE: &[&str] = &[
    "hey|hi|hello there?",
    "ok|okay|so|well|now|alright|right|yeah|yes|and|also|then|oh|actually|just|maybe|quick|quickly|sorry",
    "onset|on_set",
    "please|kindly",
    "can|could|would|will you",
    "i want|need|would_like|d_like you to",
    "id_like you to",
    "go_ahead and",
    "lets|let_us",
    "do me a favor|favour and?",
];
const AFTER: &[&str] = &[
    "please|thanks|cheers",
    "thank_you|thank_you_very_much|thanks_a_lot",
    "for me",
    "ok|okay|onset",
    "real_quick|really_quick|quickly|right_now|right_away|now",
    "if_you_can|will_you|would_you|can_you|could_you",
    "or_something|or_something_like_that",
];
/// The end of a reminder may be a part of it.
const AFTER_TITLE: &[&str] = &["please|thanks|thank_you|onset"];

const NEVER_MIND: &[&str] = &[
    "never_mind|nevermind",
    "never_mind|nevermind that|this|it",
    "forget it|that|this|about_it|about_that",
    "forget i|that_i asked|said anything|that|it?",
    "cancel that|this|it?",
    "stop that|it?",
    "nothing",
    "no|nope nothing|never_mind|nevermind|thanks|thank_you?",
    "ignore that|it|me",
    "scratch|drop that|it",
    "oops never_mind|nevermind?",
    "its fine|nothing|okay|ok",
    "it doesnt matter",
    "dont worry about_it?",
    "leave it",
    "close this|that|it?",
    "go away",
];

const UNDO: &[&str] = &[
    "undo that|this|it|the_reminder|that_reminder|the_last_one?",
    "take that|it|the_reminder back",
    "remove|delete that|this|the_last reminder",
];

const THREAD: &[&str] = &[
    "open|show|answer|see? me? the|that|my? waiting|open|t3|t3_code? thread|chat|conversation|session|agent WAITS?",
    "open|show|go_to|take_me_to|bring_me_to|jump_to|bring_up|pull_up|switch_to the|that|my|whichever|which? waiting|next|t3|t3_code? thread|chat|conversation|session|agent|one|question WAITS?",
    "open|show|go_to|take_me_to|bring_up me? what|whatever|who|whoever|the_one|whats|whos waiting|is_waiting|waits|needs_me|is_waiting_for_me|waits_for_me|waiting_for_me|thats_waiting|that_is_waiting|that_waits|that_needs_me",
];
/// Stands for what comes after a thread.
const WAITS: &str = "that_waits|thats_waiting|that_is_waiting|which_waits|which_is_waiting|waiting|that_needs_me|that_needs_an_answer|that_waits_for_me|thats_waiting_for_me|that_is_waiting_for_me|waiting_for_me|which_is_waiting_for_me|that_needs_my_answer|that_asked_me_something|with_the_question|that_has_a_question|that_is_open|in_t3|in_t3_code";

const NEXT: &[&str] = &[
    "whats|what_is|whats_up next|coming|coming_up|coming_up_next FOR? DAY?",
    "whats|what_is up next|for_me FOR?",
    "next|upcoming thing|event|meeting|appointment|call|events|meetings|appointments",
    "whats|what_is|whens|when_is|what_time_is|wheres my|the next|upcoming thing|event|meeting|appointment|call|reminder|one FOR?",
    "what|when are my next|upcoming? things|events|meetings|appointments|calls",
    "what do|have i have|got next|coming_up|up_next|up FOR? DAY?",
    "what have i got next|coming_up|up_next|up FOR? DAY?",
    "what comes next FOR?",
    "do i have anything|something|any_meetings|any_events|any_appointments|a_meeting coming_up|next|soon|planned FOR?",
    "have i got anything|something|any_meetings|any_events coming_up|next|soon|planned FOR?",
    "is there anything|something coming_up|next|soon|planned FOR?",
    "anything|something coming_up|next|soon|planned FOR?",
    "what should i do next",
    "whats|what_is after_this|after_that",
];
/// Of one day. `DAY` stands for `DAYS`, and `FOR` for the words of that name.
const DAY: &[&str] = &[
    "whats|what_is on|planned|happening|scheduled|up|left|going_on|coming_up FOR? DAY",
    "whats|what_is on|in my|the calendar|agenda|schedule|plate|day DAY?",
    "whats|what_is my|the day|agenda|schedule|plan|calendar|program|programme like|look_like|looking_like? DAY?",
    "whats|what_is my|the plan|agenda|schedule for DAY",
    "what do i have|have_going_on|have_planned|have_scheduled|have_on|have_left|got|got_on|need_to_do|have_to_do FOR? DAY",
    "what have i got|planned|got_on|got_planned FOR? DAY",
    "what do i have on|in my calendar|agenda|schedule|plate DAY?",
    "what does|do my? day|calendar|schedule|agenda|today|tomorrow look_like DAY?",
    "how does|is my? day|calendar|schedule|agenda|today|tomorrow look|looking? DAY?",
    "hows my day|calendar|schedule|agenda looking|look? DAY?",
    "do i have anything|something|any_meetings|any_events|any_appointments|any_plans|any_calls|meetings on|planned|scheduled|left? DAY",
    "have i got anything|something|any_meetings|any_events|any_plans on|planned|left? DAY",
    "is there anything|something on|planned|scheduled|left? FOR? DAY",
    "anything|something|any_meetings|any_events|any_plans on|planned|scheduled|left|else? FOR? DAY",
    "what meetings|events|appointments|reminders|calls do_i_have|are_there|have_i_got DAY",
    "what are my meetings|events|appointments|plans|calls|reminders FOR? DAY",
    "my|the? day|agenda|schedule|calendar|plan|meetings|events for? DAY?",
    "whats today|tomorrow look_like|looking_like",
    "what am i doing DAY",
];
const OPEN: &[&str] = &[
    "whats|what_is still? open|left|outstanding|pending|undone|unfinished|not_done|to_do FOR? DAY?",
    "whats|what_is still left_to_do|to_do|there",
    "whats|what_is on my? list|todo_list|to_do_list|to-do_list|todos|to-dos|reminders",
    "what do i still have_to_do|need_to_do|have_open|have_left|owe DAY?",
    "what do i have|have_left|still_have open|outstanding|pending|to_do|left|left_to_do DAY?",
    "what have i got left|open|left_to_do|to_do DAY?",
    "what else is|do there|i_have_to_do|i_need_to_do|i_have? open|left|to_do?",
    "what|which things|reminders|threads|tasks|todos|to-dos are|do_i_have still? open|left|pending|due|waiting? FOR?",
    "what are my open? reminders|tasks|todos|to-dos|threads",
    "whats|what_is|whos|who_is|which_thread_is|is_anything|is_anyone|is_anybody|is_something|is_a_thread|are_any_threads|which_threads_are waiting FOR? DAY?",
    "any|my? open|waiting|pending|my threads|reminders|tasks|todos|to-dos|things",
    "any reminders|tasks|todos|to-dos|threads left|open|waiting|due? DAY?",
    "do i have any|anything open|waiting|pending|outstanding? threads|reminders|tasks|todos|to-dos? open|left|waiting? DAY?",
    "is there? anything|something still? open|left|outstanding|pending|to_do|left_to_do|waiting FOR? DAY?",
    "anything|something still? open|left_to_do|outstanding|pending|waiting FOR?",
    "still open",
    "my? reminders|tasks|todos|to-dos",
];
const FORGOTTEN: &[&str] = &[
    "did|have|am|do i forget|forgotten|forgetting|forgot|miss|missed|missing|overlook|overlooked anything|something|anything_important|something_important|anything_else|any_reminders|a_reminder|a_meeting DAY?",
    "what did|have|am|do i forget|forgotten|forgetting|forgot|miss|missed|missing DAY?",
    "is there anything|something|anything_important|anything_else i|that_i|im|that_im|i_am|that_i_am forgot|forgetting|missed|missing|have_forgotten|ive_forgotten|should_know|need_to_know|should_remember|should_not_forget|shouldnt_forget|might_have_forgotten|may_have_forgotten",
    "is there anything|something ive|that_ive forgotten|missed",
    "anything|something i|that_i|im|ive|that_im|that_ive forgot|forgetting|missed|missing|forgotten|should_know|should_remember",
    "i forgot|forget something|what_i_had_to_do|what_i_have_to_do|what_i_was_supposed_to_do|what_i_need_to_do",
    "i think|feel_like|guess|believe i|im|ive|i_have forgot|forgotten|forgetting|missed|missing something",
    "have i forgotten|missed",
    "what was|did i supposed_to|have_to|need_to|want_to do|remember DAY?",
    "what was i supposed_to|going_to|meant_to do|remember|forget DAY?",
];
const FOR: &str = "for_me|for_today|for_the_day|for|on_my_calendar|on_the_calendar|in_my_calendar|on_my_agenda|on_my_schedule|in_t3|in_t3_code|for_me_to_do|on_me";
const DAYS: &str = "today|tomorrow|tonight|for_today|for_tomorrow|for_tonight|this_morning|this_afternoon|this_evening|tomorrow_morning|tomorrow_afternoon|tomorrow_evening|still_today|later_today|right_now|now|at_the_moment|the_rest_of_the_day|for_the_rest_of_the_day";

/// "Remind me", in its many forms.
const REMIND: &[&str] = &[
    "remind me again|also|please?",
    "set|make|create|add|put|give|schedule|get|do me|up|in? a|another|one|the? new|quick? reminder for_me?",
    "i need|want|would_like|d_like a|another new|quick? reminder",
    "id_like a reminder",
    "a|new|another? reminder",
    "dont|do_not let me forget",
    "make sure i|that_i dont|do_not forget",
];

pub(super) fn understand(text: &str) -> Wish {
    let words = Words::new(text);
    let end = words.len();
    if end == 0 {
        return Wish::Nothing;
    }
    if let Some(wish) = remind(&words, end) {
        return wish;
    }
    // Never mind goes first: "no thanks" is all of what stands before something else.
    for (from, to) in [(0, end), trimmed(&words, 0, end, AFTER)] {
        if words.part(from, to).are(NEVER_MIND) {
            return Wish::NeverMind;
        }
    }
    let (from, to) = trimmed(&words, 0, end, AFTER);
    if from >= to {
        return Wish::Nothing;
    }
    if let Some(wish) = shot(&words, from, to) {
        return wish;
    }
    let lists: &[(&[&str], Wish)] = &[
        (UNDO, Wish::Undo),
        (THREAD, Wish::OpenThread),
        (FORGOTTEN, Wish::List(List::Forgotten)),
        (NEXT, Wish::List(List::Next)),
        (DAY, Wish::List(List::Today)),
        (OPEN, Wish::List(List::Open)),
    ];
    // "Tell me what's next" is "what's next". "Now" and "today" can also be a part of a pattern.
    for (from, to) in [(from, to), (from, end)] {
        let told = words
            .follows(from, "tell|show|give|read me|us")
            .unwrap_or(from);
        for from in [from, told] {
            let part = words.part(from, to);
            for (patterns, wish) in lists {
                if is_one_of(&part, patterns) {
                    let tomorrow = part.has("tomorrow");
                    return match wish {
                        Wish::List(List::Today | List::Next) if tomorrow => {
                            Wish::List(List::Tomorrow)
                        }
                        wish => wish.clone(),
                    };
                }
            }
        }
    }
    Wish::Question
}

fn is_one_of(words: &Words, patterns: &[&str]) -> bool {
    patterns.iter().any(|pattern| {
        let pattern = pattern
            .split(' ')
            .map(|part| match part {
                "FOR?" => format!("{FOR}?"),
                "WAITS?" => format!("{WAITS}?"),
                "DAY" => DAYS.to_owned(),
                "DAY?" => format!("{DAYS}?"),
                part => part.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ");
        words.are(&[&pattern])
    })
}

/// Without the polite words around what is meant.
fn trimmed(words: &Words, mut from: usize, mut to: usize, after: &[&str]) -> (usize, usize) {
    while let Some(next) = BEFORE
        .iter()
        .filter_map(|it| words.follows(from, it))
        .max()
        .filter(|next| *next <= to)
    {
        from = next;
    }
    while to > from {
        let Some(shorter) =
            (from..to).find(|start| after.iter().any(|it| words.follows(*start, it) == Some(to)))
        else {
            break;
        };
        to = shorter;
    }
    (from, to)
}

// MARK: Screenshots

fn shot(words: &Words, from: usize, to: usize) -> Option<Wish> {
    const NOUN: &str = "screenshot|screen_shot|screen-shot|screengrab|screen_grab|screencap|screen_cap|screen_capture|screenshots";
    const MAKE: &[&str] = &["take", "make", "do", "grab", "snap", "get", "shoot"];
    const PLAIN: &[&str] = &[
        "take",
        "make",
        "grab",
        "get",
        "do",
        "capture",
        "snap",
        "shoot",
        "i",
        "want",
        "need",
        "to",
        "a",
        "an",
        "the",
        "this",
        "that",
        "my",
        "of",
        "whole",
        "entire",
        "full",
        "complete",
        "everything",
        "all",
        "screen",
        "window",
        "front",
        "current",
        "active",
        "app",
        "part",
        "area",
        "section",
        "region",
        "piece",
        "bit",
        "selection",
        "portion",
        "corner",
        "just",
        "only",
        "clipboard",
        "desktop",
        "on",
        "onto",
        "put",
        "it",
        "save",
        "copy",
        "and",
        "in",
        "into",
        "me",
        "for",
        "let",
        "pick",
        "select",
        "choose",
        "here",
        "display",
        "monitor",
        "new",
        "quick",
        "what",
        "im",
        "looking",
        "at",
        "page",
        "one",
        "picture",
        "photo",
        "image",
        "shot",
        "so",
        "can",
        "paste",
        "with",
        "as",
        "file",
        "another",
        "please",
        "be",
        "id",
        "like",
        "now",
        "right",
        "small",
        "open",
        "from",
        "see",
        "lets",
    ];
    let mut at = from;
    let mut noun = None;
    while at < to {
        if let Some(end) = words.follows(at, NOUN).filter(|end| *end <= to) {
            noun.get_or_insert((at, end));
            at = end;
        } else if PLAIN.contains(&words.at(at)) {
            at += 1;
        } else {
            return None;
        }
    }
    let first = words.at(from);
    match noun {
        Some((start, _)) => {
            // "The screenshot" and "copy that screenshot" are about one that is there already.
            let before = |at: usize| if at > from { words.at(at - 1) } else { "" };
            let one_that_is_there = matches!(before(start), "the" | "this" | "that" | "my")
                && !(from..start).any(|at| MAKE[..4].contains(&words.at(at)));
            if one_that_is_there
                || matches!(first, "what" | "here" | "see" | "open" | "save" | "put")
            {
                return None;
            }
        }
        None => {
            // "Capture this window", "take a picture of the screen"
            let captures = words.at(from) == "capture"
                || MAKE.contains(&first)
                    && (from..to).any(|at| {
                        matches!(
                            words.at(at),
                            "picture" | "photo" | "image" | "shot" | "snap"
                        )
                    });
            let of_screen = (from..to).any(|at| {
                matches!(
                    words.at(at),
                    "screen" | "window" | "display" | "monitor" | "desktop"
                )
            });
            if !captures || !of_screen {
                return None;
            }
        }
    }
    // What it is of, without the noun itself.
    let of: Vec<&str> = (from..to)
        .filter(|at| noun.is_none_or(|(start, end)| !(start..end).contains(at)))
        .map(|at| words.at(at))
        .collect();
    let any = |some: &[&str]| of.iter().any(|word| some.contains(word));
    let target = if any(&[
        "part",
        "area",
        "section",
        "region",
        "piece",
        "bit",
        "selection",
        "portion",
        "corner",
        "pick",
        "select",
        "choose",
    ]) {
        ShotOf::Part
    } else if any(&["window", "app", "page"]) {
        ShotOf::Window
    } else if any(&[
        "screen",
        "whole",
        "entire",
        "full",
        "everything",
        "all",
        "display",
        "monitor",
        "complete",
    ]) || (from..to).any(|at| words.follows(at, "of my|the|this desktop").is_some())
    {
        ShotOf::Screen
    } else if any(&["this", "that", "what", "here"])
        // "Screenshot it", and not "take a screenshot and save it".
        || noun.is_some_and(|(_, end)| end < to && words.at(end) == "it")
    {
        ShotOf::Window
    } else {
        ShotOf::Screen
    };
    Some(Wish::Shot {
        of: target,
        copies: any(&["clipboard", "copy", "paste"]),
    })
}

// MARK: Reminders

fn remind(words: &Words, end: usize) -> Option<Wish> {
    let (mut from, end) = trimmed(words, 0, end, AFTER_TITLE);
    let mut when = None;
    // "Tomorrow at 5, remind me to …"
    if let Some((said, next)) = read(words, from)
        && (said.is_clear())
    {
        let (after, _) = trimmed(words, next, end, &[]);
        if trigger(words, after).is_some() {
            (when, from) = (Some(said), after);
        }
    }
    // "Add milk to my reminders"
    if let Some(title) = words.follows(from, "add|put")
        && let Some(tail) = (title + 1..end).find(|at| {
            words.follows(*at, "to|on|in|into my|the reminders|reminder_list|reminders_list|list|to-do_list|todo_list|to_do_list")
                == Some(end)
        })
        && trigger(words, from).is_none()
    {
        return Some(of_title(words, title, tail, when));
    }
    let start = trigger(words, from)?;
    if start >= end {
        return Some(match when {
            Some(when) => Wish::Remind {
                title: String::new(),
                when,
            },
            None => Wish::RemindOfNothing,
        });
    }
    if (start..end).any(|at| repeats(words, at)) {
        return Some(Wish::RemindAgainAndAgain);
    }
    let reminds = words.at(from) == "remind";
    // "Remind me how this works" wants an answer.
    if reminds
        && when.is_none()
        && matches!(
            words.at(start),
            "what"
                | "whats"
                | "who"
                | "whos"
                | "whose"
                | "how"
                | "hows"
                | "why"
                | "where"
                | "wheres"
                | "which"
                | "whether"
                | "if"
                | "of"
                | "when"
                | "whens"
        )
    {
        if words.at(start) == "when"
            && matches!(words.at(start + 1), "i" | "im" | "ive")
            && let Some(to) = (start + 2..end).find(|at| words.at(*at) == "to")
            && to + 1 < end
        {
            // "Remind me when I get home to feed the cat"
            let title = format!(
                "{} {}",
                words.written(to + 1, end),
                words
                    .written(start, to)
                    .to_lowercase()
                    .replace(" i ", " I ")
            );
            return Some(Wish::Remind {
                title: capital(&title),
                when: When::default(),
            });
        }
        let clear = |at: usize| {
            read(words, at).is_some_and(|(said, to)| {
                to == end && said.has_clock() && (said.is_strong() || words.at(start) == "of")
            })
        };
        if !(start + 1..end).any(clear) {
            return None;
        }
    }
    if !reminds && !starts_a_reminder(words, start, end) {
        return None;
    }
    Some(of_title(words, start, end, when))
}

fn trigger(words: &Words, at: usize) -> Option<usize> {
    REMIND.iter().filter_map(|it| words.follows(at, it)).max()
}

/// "Reminder emails are spam" is no reminder.
fn starts_a_reminder(words: &Words, at: usize, end: usize) -> bool {
    at >= end
        || words.pauses_before(at)
        || matches!(
            words.at(at),
            "to" | "for" | "about" | "that" | "saying" | "called" | "at" | "in" | "on"
        )
        || read(words, at).is_some()
}

fn repeats(words: &Words, at: usize) -> bool {
    match words.at(at) {
        "every" | "each" => {
            matches!(
                words.at(at + 1),
                "day"
                    | "morning"
                    | "evening"
                    | "night"
                    | "afternoon"
                    | "week"
                    | "weekday"
                    | "month"
                    | "year"
                    | "hour"
                    | "other"
                    | "few"
                    | "single"
                    | "couple"
                    | "weekend"
            ) || super::words::number(words, at + 1).is_some()
                || super::when::WEEKDAYS
                    .iter()
                    .any(|day| words.at(at + 1).starts_with(&day.to_lowercase()))
        }
        "everyday" => at + 1 == words.len() || words.at(at + 1) == "at",
        "daily" | "weekly" | "monthly" | "hourly" => {
            at + 1 == words.len() || matches!(words.at(at + 1), "at" | "to")
        }
        _ => false,
    }
}

/// Takes the time out of the words from `from` to before `end`, and makes a title of the rest.
fn of_title(words: &Words, mut from: usize, mut end: usize, when: Option<When>) -> Wish {
    let mut when = when.unwrap_or_default();
    let mut out = None;
    // At the start: "at 5 to call the bank".
    if let Some((said, next)) = read(words, from)
        && next <= end
        && let Some(both) = when.and(said)
    {
        (when, from) = (both, next);
    }
    let first = when.is_clear();
    // At the end, as long as possible: "call the bank tomorrow at 5".
    let last = (from..end).find_map(|at| {
        let (said, to) = read(words, at)?;
        // "Book the table for tomorrow" says when the table is.
        let after_for = at > from && words.at(at - 1) == "for";
        let of_the_thing = (words.at(at) == "for" || after_for) && !said.has_clock();
        (to == end && !of_the_thing)
            .then(|| when.and(said))
            .flatten()
            .map(|both| (both, at))
    });
    if let Some((both, at)) = last {
        (when, end) = (both, at);
    } else if !first {
        // In the middle, only what can be nothing but a time.
        out = (from..end).find_map(|at| {
            let (said, to) = read(words, at)?;
            (said.is_strong() && words.at(at) != "for").then_some((said, at, to))
        });
        if let Some((said, ..)) = out {
            when = said;
        }
    }
    // Between its two ends stand words that only lead to the title.
    const LEADS: &[&str] = &[
        "to|that|about|of|for|saying|called|and",
        "i have|need|ought|want|got to",
        "ive got to",
        "i must|should|gotta",
        "im supposed to",
        "its time to",
        "me to",
    ];
    while let Some(next) = LEADS
        .iter()
        .filter_map(|it| words.follows(from, it))
        .max()
        .filter(|next| *next <= end)
    {
        from = next;
    }
    let title = match out {
        Some((_, at, to)) if at >= from => {
            format!("{} {}", words.written(from, at), words.written(to, end))
        }
        _ => words.written(from, end),
    };
    Wish::Remind {
        title: capital(title.trim()),
        when,
    }
}

fn capital(title: &str) -> String {
    let mut letters = title.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
