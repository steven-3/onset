use crate::table::Module;
use inflect_core::{RecordingCue, RecordingSoundEvent, RecordingSounds};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, Copy)]
enum Event {
    Recording,
    AudioLevel,
    NotRecording,
}

#[derive(Serialize, Deserialize)]
struct Heard {
    event: Event,
    at_ms: u64,
    enabled: bool,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let runs: Vec<Vec<Heard>> = (0..20_000)
        .map(|_| {
            let mut at_ms = random.below(1_000) as u64;
            (0..random.below(40))
                .map(|_| {
                    // Now and then a clock that goes back.
                    at_ms = if random.one_in(20) {
                        at_ms.saturating_sub(400)
                    } else {
                        at_ms + *random.pick(&[0, 1, 120, 349, 350, 351, 599, 600, 601, 5_000])
                    };
                    Heard {
                        event: *random
                            .pick(&[Event::Recording, Event::AudioLevel, Event::NotRecording]),
                        at_ms,
                        enabled: !random.one_in(6),
                    }
                })
                .collect()
        })
        .collect();
    module.case("receive", runs, |events| {
        let mut sounds = RecordingSounds::default();
        let cues = events.iter().map(|heard| {
            let event = match heard.event {
                Event::Recording => RecordingSoundEvent::Recording,
                Event::AudioLevel => RecordingSoundEvent::AudioLevel,
                Event::NotRecording => RecordingSoundEvent::NotRecording,
            };
            let cue = sounds.receive(event, Duration::from_millis(heard.at_ms), heard.enabled);
            cue.map(|cue| match cue {
                RecordingCue::Start => "Start",
                RecordingCue::Stop => "Stop",
            })
        });
        cues.collect::<Vec<_>>()
    });
}
