use crate::table::Module;
use crate::texts::Random;
use inflect_core::{
    Activation, InflectError, NotPastedReason, SessionEvent, SessionId, SessionState, Transcript,
    transition,
};
use serde_json::json;

/// An event, mostly one that fits `state`, so that a run gets to its end often.
fn event(state: &SessionState, at_ms: u64, next: SessionId, texts: &[String], random: &mut Random) -> SessionEvent {
    let session = match state.session_id() {
        Some(session) if !random.one_in(12) => session,
        _ => next,
    };
    let text = if random.one_in(12) { " \n\u{3000}".to_owned() } else { random.pick(texts).clone() };
    let activation = *random.pick(&[Activation::Hold, Activation::Toggle, Activation::HoldAndDoubleTap]);
    let transcript = |random: &mut Random| Transcript {
        text: text.clone(),
        segments: vec![],
        language: random.one_in(2).then(|| "en".to_owned()),
        audio_ms: random.below(90_000) as u32,
        infer_ms: random.below(900) as u32,
    };
    let any = random.one_in(4);
    let which = match state {
        _ if any => random.below(12),
        SessionState::Idle => random.below(2),
        SessionState::Recording { .. } => *random.pick(&[0, 1, 2, 2, 3, 3, 3, 4]),
        SessionState::Transcribing { .. } => 5,
        SessionState::Polishing { .. } => *random.pick(&[6, 6, 6, 8]),
        SessionState::Delivering { .. } => *random.pick(&[7, 8, 9, 9, 11]),
    };
    let ms = random.below(5_000) as u32;
    match which {
        0 => SessionEvent::HotkeyDown { session, at_ms, activation },
        1 => SessionEvent::HotkeyDoubleTap { session, at_ms, activation },
        2 => SessionEvent::HotkeyUp { at_ms },
        3 => SessionEvent::FirstAudioSample { session, at_ms },
        4 => SessionEvent::Cancel { keep: random.one_in(2) },
        5 => SessionEvent::TranscriptReady { session, transcript: transcript(random) },
        6 => SessionEvent::Polished { session, text, polish_ms: ms },
        7 => SessionEvent::Restyled { session, text },
        8 => SessionEvent::WriteAgain { session, transcript: transcript(random) },
        9 => SessionEvent::Delivered { session, at_ms, deliver_ms: ms },
        10 => SessionEvent::Failed { session, error: InflectError::Stt(text) },
        _ => SessionEvent::NotDelivered {
            session,
            reason: *random.pick(&[NotPastedReason::DeliveryFailed, NotPastedReason::SecureField]),
            error: InflectError::Deliver(text),
        },
    }
}

pub fn cases(module: &mut Module) {
    let texts = module.some_texts(500);
    let texts: Vec<String> = texts.into_iter().filter(|text| text.len() < 200).collect();
    let mut random = module.random();
    let mut ends = [0; 5];
    let runs: Vec<Vec<SessionEvent>> = (0..30_000)
        .map(|_| {
            let mut state = SessionState::Idle;
            let mut at_ms = random.next() >> (20 + random.below(40));
            (0..1 + random.below(24))
                .map(|n| {
                    // Now and then a clock that goes back, or a wait that is too long to be true.
                    at_ms = match random.below(20) {
                        0 => at_ms.saturating_sub(100),
                        1 => at_ms + 700_000,
                        _ => at_ms + random.below(3_000) as u64,
                    };
                    let event = event(&state, at_ms, SessionId(n as u64), &texts, &mut random);
                    state = transition(&state, event.clone()).0;
                    ends[match state {
                        SessionState::Idle => 0,
                        SessionState::Recording { .. } => 1,
                        SessionState::Transcribing { .. } => 2,
                        SessionState::Polishing { .. } => 3,
                        SessionState::Delivering { .. } => 4,
                    }] += 1;
                    event
                })
                .collect()
        })
        .collect();
    assert!(ends.iter().all(|&n| n > 10_000), "a state is hardly met: {ends:?}");
    module.case("runs", runs, |events| {
        let mut state = SessionState::Idle;
        let after = events.iter().map(|event| {
            let (next, effects) = transition(&state, event.clone());
            state = next;
            json!({"state": state, "phase": state.phase(), "session": state.session_id(), "effects": effects})
        });
        after.collect::<Vec<_>>()
    });
}
