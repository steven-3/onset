use super::*;
use inflect_core::copy;

// Failure modes covered:
// 1. A fresh PC is not asked, is asked twice in one run, or is asked again after a No.
// 2. A download starts that nobody asked for, or the rewriting model comes by itself.
// 3. An installed model that is not set is downloaded again instead of set.
// 4. A model the person chose is replaced because its file is gone.
// 5. Quit or a lost network in the middle is not taken up at the next start, or after a Cancel is.
// 6. Retries never end, or never come after the network was away at sign-in.
// 7. A cancelled download goes on changing what the menu says.
// 8. A failure says the wrong reason, or nothing, or one nobody waits for interrupts.
// 9. The model comes and is not set, or Onset is not said to be ready.
// 10. The first words come before Onset can dictate, or at each start.
// 11. A model that is there and does not load leaves the person with nothing to do, or is
//     downloaded, asked about or announced without them.
// 12. A Yes while the other model comes does nothing, says nothing, or stops the retries of it.
// 13. Another model of the catalog changes what Onset says about dictation, is taken up by the
//     next start, or is lost when two wait.

const NANO: &str = "nano";
const ZERO: Duration = Duration::ZERO;
const SHORT: SpaceShort = SpaceShort {
    needed: 544_000_000,
    free: 120_000_000,
};

fn setup(memory: Memory) -> Setup {
    Setup::new(NANO.to_owned(), memory, 528)
}

fn found(chosen: Option<&str>, speech: &[(&str, bool)], rewrite: bool) -> Msg {
    Msg::Found(Some(Found {
        chosen: chosen.map(str::to_owned),
        speech: speech
            .iter()
            .map(|(id, r)| ((*id).to_owned(), *r))
            .collect(),
        rewrite,
        broken: false,
    }))
}

/// The recommended model is there and set, and does not load.
fn broken() -> Msg {
    Msg::Found(Some(Found {
        chosen: Some(NANO.to_owned()),
        speech: vec![(NANO.to_owned(), true)],
        rewrite: false,
        broken: true,
    }))
}

fn nothing() -> Msg {
    found(None, &[], false)
}

fn asked() -> Memory {
    Memory {
        speech_asked: true,
        ..Memory::default()
    }
}

/// All but the states, which have their own checks.
fn acts(todo: Vec<Do>) -> Vec<Do> {
    todo.into_iter()
        .filter(|act| !matches!(act, Do::Tell(News::States(_))))
        .collect()
}

fn downloads(todo: &[Do]) -> Vec<(ModelRole, u64)> {
    todo.iter()
        .filter_map(|act| match act {
            Do::Download(role, run) => Some((*role, *run)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_fresh_pc_is_asked_once_and_yes_starts_the_download() {
    let mut s = setup(Memory::default());
    assert_eq!(
        acts(s.handle(nothing(), ZERO)),
        [Do::Tell(News::AskForSpeech)]
    );
    assert_eq!(s.states.speech, ModelState::Missing(None));
    assert_eq!(acts(s.handle(nothing(), ZERO)), [], "asked twice");

    let wanted = Memory {
        speech_asked: true,
        speech_wanted: true,
        ..Memory::default()
    };
    assert_eq!(
        acts(s.handle(Msg::Answered(ModelRole::Speech, true), ZERO)),
        [Do::Remember(wanted), Do::Download(ModelRole::Speech, 1)]
    );
    assert_eq!(s.states.speech, ModelState::Downloading(None));
}

#[test]
fn a_no_is_kept_and_the_menu_starts_it_later() {
    let mut s = setup(Memory::default());
    s.handle(nothing(), ZERO);
    assert_eq!(
        acts(s.handle(Msg::Answered(ModelRole::Speech, false), ZERO)),
        [Do::Remember(asked())]
    );
    assert_eq!(s.states.speech, ModelState::Missing(None));

    let mut next_start = setup(asked());
    assert_eq!(
        acts(next_start.handle(nothing(), ZERO)),
        [Do::Tell(News::StillMissing)]
    );
    let todo = next_start.handle(Msg::Get(ModelRole::Speech), ZERO);
    assert_eq!(downloads(&todo), [(ModelRole::Speech, 1)]);
    assert_eq!(
        downloads(&next_start.handle(Msg::Get(ModelRole::Speech), ZERO)),
        [],
        "one that runs is not started twice"
    );
}

#[test]
fn an_installed_model_is_set_and_never_downloaded() {
    // The engine takes the recommended one by itself when none is set.
    let mut s = setup(Memory::default());
    assert_eq!(
        acts(s.handle(found(None, &[(NANO, true)], false), ZERO)),
        [Do::Tell(News::Welcome)]
    );
    assert_eq!(s.states.speech, ModelState::Installed);

    let mut s = setup(Memory::default());
    assert_eq!(
        acts(s.handle(found(None, &[("whisper", false)], false), ZERO)),
        [Do::Select("whisper".to_owned()), Do::Look]
    );
    assert_eq!(
        acts(s.handle(found(Some("whisper"), &[("whisper", false)], false), ZERO)),
        [Do::Tell(News::Welcome)]
    );

    // A set that did not take is not tried for ever.
    let mut s = setup(Memory::default());
    s.handle(found(None, &[("whisper", false)], false), ZERO);
    assert_eq!(
        acts(s.handle(found(None, &[("whisper", false)], false), ZERO)),
        []
    );
    assert_eq!(s.states.speech, ModelState::NotChosen);
}

#[test]
fn a_chosen_model_that_is_gone_is_not_replaced_by_another() {
    let mut s = setup(Memory::default());
    assert_eq!(
        acts(s.handle(found(Some("gone"), &[(NANO, true)], false), ZERO)),
        []
    );
    assert_eq!(s.states.speech, ModelState::NotChosen);
    // With no model at all there is nothing to choose, so the question is right.
    let mut s = setup(Memory::default());
    assert_eq!(
        acts(s.handle(found(Some("gone"), &[], false), ZERO)),
        [Do::Tell(News::AskForSpeech)]
    );
}

#[test]
fn a_folder_that_cannot_be_read_starts_and_asks_nothing() {
    let mut s = setup(Memory::default());
    assert_eq!(s.handle(Msg::Found(None), ZERO), []);
    assert_eq!(s.states.speech, ModelState::Unknown);
}

#[test]
fn the_next_start_takes_up_what_was_wanted_and_nothing_else() {
    let wanted = Memory {
        speech_wanted: true,
        ..asked()
    };
    assert_eq!(
        acts(setup(wanted).handle(nothing(), ZERO)),
        [Do::Download(ModelRole::Speech, 1)]
    );

    let mut s = setup(asked());
    s.handle(nothing(), ZERO);
    s.handle(Msg::Get(ModelRole::Speech), ZERO);
    let todo = acts(s.handle(Msg::Cancel(ModelRole::Speech), ZERO));
    assert_eq!(todo, [Do::Stop, Do::Remember(asked())]);
    assert_eq!(s.states.speech, ModelState::Missing(None));

    let ready = Memory {
        welcomed: true,
        ..Memory::default()
    };
    let installed = || found(Some(NANO), &[(NANO, true)], false);
    assert_eq!(acts(setup(ready).handle(installed(), ZERO)), []);
    let rewrite = Memory {
        rewrite_wanted: true,
        ..ready
    };
    assert_eq!(
        acts(setup(rewrite).handle(installed(), ZERO)),
        [Do::Download(ModelRole::Rewrite, 1)]
    );
}

#[test]
fn a_model_that_came_is_set_and_said_to_be_ready() {
    let mut s = setup(asked());
    s.handle(nothing(), ZERO);
    s.handle(Msg::Get(ModelRole::Speech), ZERO);
    for (progress, state) in [
        (Progress::Connecting, ModelState::Downloading(None)),
        (Progress::Percent(43), ModelState::Downloading(Some(43))),
        (Progress::Checking, ModelState::Checking),
    ] {
        let todo = s.handle(Msg::Progress(1, progress), ZERO);
        assert_eq!(s.states.speech, state);
        let same = s.handle(Msg::Progress(1, progress), ZERO);
        assert_eq!(same, [], "the same state is said once");
        assert!(todo.len() <= 1);
    }
    assert_eq!(
        acts(s.handle(Msg::Ended(1, Ok(())), ZERO)),
        [Do::Remember(asked()), Do::Select(NANO.to_owned()), Do::Look]
    );
    assert_eq!(
        acts(s.handle(found(Some(NANO), &[(NANO, true)], false), ZERO)),
        [Do::Tell(News::SpeechReady), Do::Tell(News::Welcome)]
    );
    assert_eq!(
        acts(s.handle(found(Some(NANO), &[(NANO, true)], false), ZERO)),
        [],
        "both are said once"
    );
    let read = Memory {
        welcomed: true,
        ..asked()
    };
    assert_eq!(s.handle(Msg::Welcomed, ZERO), [Do::Remember(read)]);
}

#[test]
fn a_cancelled_download_says_nothing_more() {
    let mut s = setup(asked());
    s.handle(nothing(), ZERO);
    s.handle(Msg::Get(ModelRole::Speech), ZERO);
    s.handle(Msg::Cancel(ModelRole::Speech), ZERO);
    assert_eq!(s.handle(Msg::Progress(1, Progress::Percent(50)), ZERO), []);
    assert_eq!(s.handle(Msg::Ended(1, Err(Problem::Other)), ZERO), []);
    assert_eq!(s.states.speech, ModelState::Missing(None));

    // Started again before the first one noticed.
    s.handle(Msg::Get(ModelRole::Speech), ZERO);
    assert_eq!(s.handle(Msg::Ended(1, Err(Problem::Other)), ZERO), []);
    assert_eq!(s.states.speech, ModelState::Downloading(None));
}

#[test]
fn a_lost_network_is_tried_again_three_times_and_then_waits_for_a_click() {
    let mut s = setup(asked());
    s.handle(nothing(), ZERO);
    s.handle(Msg::Get(ModelRole::Speech), ZERO);
    s.handle(Msg::Progress(1, Progress::Percent(10)), ZERO);
    s.handle(Msg::Progress(1, Progress::Percent(11)), ZERO);
    let lost = |run| Msg::Ended(run, Err(Problem::Interrupted));
    assert_eq!(
        acts(s.handle(lost(1), ZERO)),
        [Do::Tell(News::Failed {
            role: ModelRole::Speech,
            problem: Problem::Interrupted,
            answer: false,
        })]
    );
    assert_eq!(
        s.states.speech,
        ModelState::Missing(Some(Problem::Interrupted))
    );
    let mut now = ZERO;
    for (at, delay) in RETRY_DELAYS.into_iter().enumerate() {
        assert_eq!(s.due(), Some(now + delay));
        assert_eq!(s.handle(Msg::Due, now), [], "not before its time");
        now += delay;
        let run = at as u64 + 2;
        assert_eq!(
            downloads(&s.handle(Msg::Due, now)),
            [(ModelRole::Speech, run)]
        );
        // One that gets no further is not said again.
        assert_eq!(
            acts(s.handle(Msg::Ended(run, Err(Problem::Unreachable)), now)),
            []
        );
    }
    assert_eq!(s.due(), None);

    // The next start takes it up, since nobody cancelled it.
    assert!(s.memory.speech_wanted);
    // Bytes that came start the count anew.
    s.handle(Msg::Get(ModelRole::Speech), now);
    s.handle(Msg::Progress(5, Progress::Percent(11)), now);
    s.handle(Msg::Progress(5, Progress::Percent(12)), now);
    s.handle(lost(5), now);
    assert_eq!(s.due(), Some(now + RETRY_DELAYS[0]));
    s.handle(Msg::Cancel(ModelRole::Speech), now);
    assert_eq!(s.due(), None);
}

#[test]
fn a_start_that_fails_at_once_answers_the_person_who_asked() {
    for (problem, retried) in [
        (Problem::Unreachable, true),
        (Problem::Refused, true),
        (Problem::NotTrusted, false),
        (Problem::NoSpace(SHORT), false),
        (Problem::Damaged, false),
        (Problem::Other, false),
    ] {
        let mut s = setup(Memory::default());
        s.handle(nothing(), ZERO);
        s.handle(Msg::Answered(ModelRole::Speech, true), ZERO);
        assert_eq!(
            acts(s.handle(Msg::Ended(1, Err(problem)), ZERO)),
            [Do::Tell(News::Failed {
                role: ModelRole::Speech,
                problem,
                answer: true,
            })]
        );
        assert_eq!(s.states.speech, ModelState::Missing(Some(problem)));
        assert_eq!(s.due().is_some(), retried, "{problem:?}");
    }

    // At sign-in the Wi-Fi is often not there yet. Nobody waits for that.
    let mut s = setup(Memory {
        speech_wanted: true,
        ..asked()
    });
    s.handle(nothing(), ZERO);
    assert_eq!(
        acts(s.handle(Msg::Ended(1, Err(Problem::Unreachable)), ZERO)),
        []
    );
    assert!(s.due().is_some());
}

#[test]
fn a_menu_that_opens_keeps_the_reason_and_the_progress() {
    let mut s = setup(asked());
    s.handle(nothing(), ZERO);
    s.handle(Msg::Get(ModelRole::Speech), ZERO);
    s.handle(Msg::Progress(1, Progress::Percent(43)), ZERO);
    assert_eq!(s.handle(nothing(), ZERO), []);
    assert_eq!(s.states.speech, ModelState::Downloading(Some(43)));
    s.handle(Msg::Ended(1, Err(Problem::Damaged)), ZERO);
    assert_eq!(s.handle(nothing(), ZERO), []);
    assert_eq!(s.states.speech, ModelState::Missing(Some(Problem::Damaged)));
}

#[test]
fn the_rewriting_model_comes_only_after_a_yes_and_beside_no_other_download() {
    let mut s = setup(Memory {
        welcomed: true,
        ..Memory::default()
    });
    s.handle(found(Some(NANO), &[(NANO, true)], false), ZERO);
    assert_eq!(s.states.rewrite, ModelState::Missing(None));
    assert_eq!(
        acts(s.handle(Msg::Answered(ModelRole::Rewrite, false), ZERO)),
        []
    );
    let todo = s.handle(Msg::Answered(ModelRole::Rewrite, true), ZERO);
    assert_eq!(downloads(&todo), [(ModelRole::Rewrite, 1)]);
    assert!(s.memory.rewrite_wanted);
    let todo = acts(s.handle(Msg::Ended(1, Ok(())), ZERO));
    assert_eq!(todo.last(), Some(&Do::Look));
    assert!(!todo.iter().any(|act| matches!(act, Do::Select(_))));
    assert!(!s.memory.rewrite_wanted);
}

#[test]
fn a_model_that_does_not_load_is_offered_again_and_nothing_starts_by_itself() {
    let does_not_load = ModelState::Missing(Some(Problem::DoesNotLoad));
    for memory in [
        Memory::default(),
        Memory {
            speech_wanted: true,
            ..asked()
        },
    ] {
        let mut s = setup(memory);
        assert_eq!(acts(s.handle(broken(), ZERO)), []);
        assert_eq!(s.states.speech, does_not_load);
        let todo = s.handle(Msg::Get(ModelRole::Speech), ZERO);
        assert_eq!(downloads(&todo), [(ModelRole::Speech, 1)]);
        // The menu that opens meanwhile keeps the progress.
        s.handle(Msg::Progress(1, Progress::Percent(4)), ZERO);
        s.handle(broken(), ZERO);
        assert_eq!(s.states.speech, ModelState::Downloading(Some(4)));

        // The new file does not load either.
        let todo = acts(s.handle(Msg::Ended(1, Err(Problem::DoesNotLoad)), ZERO));
        assert_eq!(
            todo,
            [Do::Tell(News::Failed {
                role: ModelRole::Speech,
                problem: Problem::DoesNotLoad,
                answer: true,
            })]
        );
        assert_eq!(s.due(), None);
        assert_eq!(s.states.speech, does_not_load);

        // It loads the next time.
        s.handle(Msg::Get(ModelRole::Speech), ZERO);
        s.handle(Msg::Ended(2, Ok(())), ZERO);
        let todo = acts(s.handle(found(Some(NANO), &[(NANO, true)], false), ZERO));
        assert!(todo.contains(&Do::Tell(News::SpeechReady)), "{todo:?}");
        assert_eq!(s.states.speech, ModelState::Installed);
    }
}

#[test]
fn a_yes_while_the_other_model_comes_waits_for_it() {
    let start = || {
        let mut s = setup(asked());
        s.handle(nothing(), ZERO);
        s.handle(Msg::Get(ModelRole::Speech), ZERO);
        let todo = s.handle(Msg::Answered(ModelRole::Rewrite, true), ZERO);
        assert_eq!(downloads(&todo), [], "two at a time");
        assert!(s.memory.rewrite_wanted);
        assert_eq!(s.states.rewrite, ModelState::Queued);
        s.handle(nothing(), ZERO);
        assert_eq!(s.states.rewrite, ModelState::Queued, "after a look");
        s
    };

    // It starts once the speech model is here.
    let mut s = start();
    assert_eq!(
        downloads(&s.handle(Msg::Ended(1, Ok(())), ZERO)),
        [(ModelRole::Rewrite, 2)]
    );
    assert_eq!(s.states.rewrite, ModelState::Downloading(None));

    // Or once nobody wants that any more.
    let mut s = start();
    let todo = s.handle(Msg::Cancel(ModelRole::Speech), ZERO);
    assert_eq!(downloads(&todo), [(ModelRole::Rewrite, 2)]);
    assert!(
        todo.iter().position(|act| *act == Do::Stop)
            < todo.iter().position(|act| matches!(act, Do::Download(..)))
    );

    // A lost network does not make it jump the queue.
    let mut s = start();
    let todo = s.handle(Msg::Ended(1, Err(Problem::Unreachable)), ZERO);
    assert_eq!(downloads(&todo), []);
    assert_eq!(s.states.rewrite, ModelState::Queued);
    let due = s.due().expect("the speech model is tried again");
    assert_eq!(
        downloads(&s.handle(Msg::Due, due)),
        [(ModelRole::Speech, 2)]
    );
    assert_eq!(
        downloads(&s.handle(Msg::Ended(2, Ok(())), due)),
        [(ModelRole::Rewrite, 3)]
    );

    // It can be taken back, and the speech model still comes.
    let mut s = start();
    assert_eq!(
        acts(s.handle(Msg::Cancel(ModelRole::Rewrite), ZERO)).len(),
        1
    );
    assert!(!s.memory.rewrite_wanted);
    assert_eq!(s.states.rewrite, ModelState::Missing(None));
    assert_eq!(s.states.speech, ModelState::Downloading(None));
    assert_eq!(downloads(&s.handle(Msg::Ended(1, Ok(())), ZERO)), []);
}

// Failure mode: a look at the folder says that the speech model does not load, or that another
// one is there, and the button offers the download that already waits.
#[test]
fn a_speech_model_that_waits_for_its_download_says_so_after_a_look() {
    for look in [broken(), found(Some("gone"), &[("other", false)], false)] {
        let mut s = setup(asked());
        s.handle(look.clone(), ZERO);
        s.handle(Msg::Get(ModelRole::Rewrite), ZERO);
        s.handle(Msg::Get(ModelRole::Speech), ZERO);
        assert_eq!(s.states.speech, ModelState::Queued);
        s.handle(look, ZERO);
        assert_eq!(s.states.speech, ModelState::Queued);
    }
}

#[test]
fn a_failure_names_its_reason() {
    let network = InflectError::Network("x".to_owned());
    let untrusted = InflectError::Network(copy::NET_NOT_TRUSTED.to_owned());
    let refused = InflectError::Network(copy::net_refused(429));
    let io = InflectError::Io("x".to_owned());
    for (err, reached, short, expected) in [
        (&network, Progress::Connecting, None, Problem::Unreachable),
        (&network, Progress::Percent(3), None, Problem::Interrupted),
        (&network, Progress::Checking, None, Problem::Damaged),
        (&untrusted, Progress::Connecting, None, Problem::NotTrusted),
        (&refused, Progress::Connecting, None, Problem::Refused),
        (&refused, Progress::Percent(3), None, Problem::Refused),
        (&io, Progress::Percent(3), None, Problem::Other),
        (
            &io,
            Progress::Percent(3),
            Some(SHORT),
            Problem::NoSpace(SHORT),
        ),
    ] {
        assert_eq!(problem_of(err, reached, short), expected);
    }
}

#[test]
fn the_share_that_is_here_never_says_all_of_it_before_the_check() {
    let progress = |phase, downloaded_bytes, total_bytes| {
        Progress::of(&DownloadProgress {
            model_id: inflect_core::ModelId::new(NANO),
            downloaded_bytes,
            total_bytes,
            phase,
        })
    };
    use DownloadPhase::{Completed, Downloading, Resolving, Verifying};
    assert_eq!(progress(Resolving, 5, None), Some(Progress::Connecting));
    assert_eq!(
        progress(Downloading, 430, Some(1000)),
        Some(Progress::Percent(43))
    );
    assert_eq!(
        progress(Downloading, 1000, Some(1000)),
        Some(Progress::Percent(99))
    );
    assert_eq!(progress(Verifying, 9, Some(9)), Some(Progress::Checking));
    assert_eq!(progress(Completed, 9, Some(9)), None);
}

#[test]
fn what_is_remembered_survives_a_start_and_a_damaged_file_does_not_stop_one() {
    let folder = std::env::temp_dir().join(format!("onset-memory-{}", std::process::id()));
    let path = folder.join("first-run.json");
    assert_eq!(load_memory(&path), Memory::default());
    let memory = Memory {
        speech_wanted: true,
        ..asked()
    };
    save_memory(&path, &memory).unwrap();
    save_memory(&path, &memory).unwrap();
    assert_eq!(load_memory(&path), memory);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing is left");
    fs::write(&path, "{").unwrap();
    assert_eq!(load_memory(&path), Memory::default());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn another_model_comes_beside_the_ones_onset_looks_after() {
    let (whisper, large) = (ModelRole::Other(3), ModelRole::Other(5));
    let mut s = setup(Memory {
        welcomed: true,
        ..asked()
    });
    let here = || found(Some(NANO), &[(NANO, true)], false);
    s.handle(here(), ZERO);
    let todo = s.handle(Msg::Get(whisper), ZERO);
    assert_eq!(downloads(&todo), [(whisper, 1)]);
    s.handle(Msg::Get(large), ZERO);
    s.handle(Msg::Get(large), ZERO);
    s.handle(Msg::Get(ModelRole::Rewrite), ZERO);
    assert_eq!(s.states.state(large), ModelState::Queued);
    assert_eq!(s.states.speech, ModelState::Installed);
    assert!(!s.memory.speech_wanted);

    s.handle(here(), ZERO);
    let before = s.states.clone();
    let todo = s.handle(Msg::Ended(1, Ok(())), ZERO);
    assert_eq!(downloads(&todo), [(large, 2)]);
    assert!(!todo.iter().any(|act| matches!(act, Do::Select(_))));
    assert!(s.states.came_since(&before));
    assert!(!s.states.came_since(&s.states.clone()));

    let todo = s.handle(Msg::Ended(2, Err(Problem::Damaged)), ZERO);
    assert_eq!(
        s.states.state(large),
        ModelState::Missing(Some(Problem::Damaged))
    );
    assert!(todo.contains(&Do::Tell(News::Failed {
        role: large,
        problem: Problem::Damaged,
        answer: false,
    })));
    assert_eq!(downloads(&todo), [(ModelRole::Rewrite, 3)], "none is lost");
}
