use crate::engine_storage::{File, Place, temporary};
use crate::table::Module;
use crate::texts::Random;
use inflect_core::{FailureReason, InputHolder, SecretField, SecretWhy};
use open_engine::log::*;
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::time::Duration;

/// An event as the Blood one is written: its name, and what is in it. The Rust type is never written.
#[derive(Serialize, Deserialize, Clone)]
struct Told {
    at_ms: u64,
    event: Value,
}

const WHY: [SecretWhy; 7] = [SecretWhy::SaysSo, SecretWhy::SystemDialog, SecretWhy::Terminal, SecretWhy::OtherWindow, SecretWhy::NotMarked, SecretWhy::ElementUnknown, SecretWhy::FocusUnknown];
const HOLDERS: [InputHolder; 4] = [InputHolder::NotAsked, InputHolder::Unknown, InputHolder::System, InputHolder::OtherApp];
const ACTIONS: [(&str, HotkeyLogAction); 6] = [("Down", HotkeyLogAction::Down), ("Up", HotkeyLogAction::Up), ("DoubleTap", HotkeyLogAction::DoubleTap), ("Cancel", HotkeyLogAction::Cancel), ("PasteLast", HotkeyLogAction::PasteLast), ("Talk", HotkeyLogAction::Talk)];
const STEPS: [(&str, UpdateStep); 13] = [
    ("Waiting", UpdateStep::Waiting), ("Checking", UpdateStep::Checking), ("UpToDate", UpdateStep::UpToDate), ("CheckFailed", UpdateStep::CheckFailed),
    ("NewerFormat", UpdateStep::NewerFormat), ("Downloading", UpdateStep::Downloading), ("DownloadFailed", UpdateStep::DownloadFailed), ("Ready", UpdateStep::Ready),
    ("Installing", UpdateStep::Installing), ("Refused", UpdateStep::Refused), ("InstallFailed", UpdateStep::InstallFailed), ("Installed", UpdateStep::Installed), ("Done", UpdateStep::Done),
];
/// Words of ours that the engine puts in an event.
const OURS: &[&str] = &["launch", "changed", "key_down", "release", "paste", "transcribe", "polish", "idle", "memory", "too_long"];

struct Fields<'a>(&'a Value);

impl Fields<'_> {
    fn get<T: DeserializeOwned>(&self, name: &str) -> T {
        serde_json::from_value(self.0[name].clone()).unwrap_or_else(|why| panic!("{name}: {why}"))
    }

    fn ours(&self, name: &str) -> &'static str {
        let word: String = self.get(name);
        OURS.iter().find(|ours| **ours == word).unwrap()
    }

    fn kind(&self) -> ModelLoadKind {
        if self.0["kind"] == "Llm" { ModelLoadKind::Llm } else { ModelLoadKind::Speech }
    }

    fn field(&self) -> Option<SecretField> {
        let field = &self.0["field"];
        (!field.is_null()).then(|| SecretField {
            certain: field["certain"] == true,
            why: WHY.into_iter().find(|why| field["why"] == why.as_str()).unwrap(),
            holder: HOLDERS.into_iter().find(|holder| field["holder"] == holder.as_str()).unwrap(),
            role: Fields(field).get("role"),
            blocked_by: Fields(field).get("blocked_by"),
        })
    }
}

fn event(told: &Told) -> LogEvent {
    let at_ms = told.at_ms;
    let Value::Object(map) = &told.event else { return LogEvent::HotkeyTapStopped { at_ms } };
    let (name, fields) = map.iter().next().unwrap();
    let f = Fields(fields);
    let reason = || Box::new(ReasonLogPayload { at_ms, reason: f.get("reason") });
    match name.as_str() {
        "Readiness" => LogEvent::Readiness { at_ms, trigger: f.ours("trigger"), readiness: f.get("readiness") },
        "HotkeyTapCreated" => LogEvent::HotkeyTapCreated(Box::new(TapCreatedLogPayload { at_ms, tap_kind: f.get("tap_kind"), binding: f.get("binding") })),
        "HotkeyTapFailed" => LogEvent::HotkeyTapFailed(reason()),
        "HotkeyFirstEvent" => LogEvent::HotkeyFirstEvent { at_ms, tap_kind: f.get("tap_kind"), timestamp_unit: f.get("timestamp_unit") },
        "HotkeyReenabled" => LogEvent::HotkeyReenabled { at_ms, tap_reenable_count: f.get("count") },
        "HotkeyAction" => LogEvent::HotkeyAction { at_ms, action: ACTIONS.into_iter().find(|one| fields["action"] == one.0).unwrap().1 },
        "HotkeyArmTransition" => LogEvent::HotkeyArmTransition(Box::new(ArmStateLogPayload { at_ms, state: f.get("state"), reason: f.get("reason") })),
        "Update" => LogEvent::Update(Box::new(UpdateLogPayload { at_ms, step: STEPS.into_iter().find(|one| fields["step"] == one.0).unwrap().1, version: f.get("version"), reason: f.get("reason") })),
        "DictationStarted" => LogEvent::DictationStarted { at_ms, session: f.get("session"), trigger: f.get("trigger") },
        "DictationFirstAudio" => LogEvent::DictationFirstAudio { at_ms, session: f.get("session"), key_down_to_first_sample_ms: f.get("key_down_to_first_sample_ms") },
        "DictationReleased" => LogEvent::DictationReleased { at_ms, session: f.get("session") },
        "DictationTranscribed" => LogEvent::DictationTranscribed { at_ms, session: f.get("session"), audio_ms: f.get("audio_ms"), stt_ms: f.get("stt_ms"), char_count: f.get("char_count") },
        "DictationHeard" => {
            let of = Fields(&fields["sound"]);
            let sound = Heard { recorded_ms: of.get("recorded_ms"), end_ms: of.get("end_ms"), end_db: of.get("end_db"), voice_db: of.get("voice_db"), quiet_db: of.get("quiet_db") };
            LogEvent::DictationHeard(Box::new(HeardLogPayload { at_ms, session: f.get("session"), sound, own_voice: f.get("own_voice") }))
        }
        "DictationPolished" => LogEvent::DictationPolished { at_ms, session: f.get("session"), polish_ms: f.get("polish_ms"), char_count: f.get("char_count") },
        "DictationStyle" => LogEvent::DictationStyle(Box::new(StyleLogPayload { at_ms, session: f.get("session"), style: f.get("style"), rule: f.get("rule"), mode: f.get("mode"), bundle_id: f.get("bundle_id") })),
        "DictationSecretField" => LogEvent::DictationSecretField(Box::new(SecretFieldLogPayload { at_ms, session: f.get("session"), moment: f.ours("moment"), field: f.field() })),
        "DictationMade" => LogEvent::DictationMade(Box::new(MadeLogPayload { at_ms, session: f.get("session"), model: f.get("model"), made: f.get("made") })),
        "RewriteFellBack" => LogEvent::RewriteFellBack(Box::new(FallbackLogPayload { at_ms, session: f.get("session"), mode: f.get("mode"), reason: f.get("reason") })),
        "DictationDelivered" => LogEvent::DictationDelivered(Box::new(DeliveredLogPayload {
            at_ms, session: f.get("session"), audio_ms: f.get("audio_ms"), stt_ms: f.get("stt_ms"), polish_ms: f.get("polish_ms"), deliver_ms: f.get("deliver_ms"),
            release_to_insert_ms: f.get("release_to_insert_ms"), char_count: f.get("char_count"), delivery: f.get("delivery"),
        })),
        "DictationCancelled" => LogEvent::DictationCancelled { at_ms, session: f.get("session"), outcome: f.get("outcome"), reason: f.get("reason") },
        "DictationFailed" => LogEvent::DictationFailed(Box::new(FailedDictationLogPayload { at_ms, session: f.get("session"), stage: f.ours("stage"), audio_ms: f.get("audio_ms"), delivery: f.get("delivery"), reason: f.get("reason") })),
        "ModelLoaded" => LogEvent::ModelLoaded(Box::new(ModelLoadedLogPayload { at_ms, kind: f.kind(), model_id: f.get("model_id"), load_ms: f.get("load_ms") })),
        "ModelLoadFailed" => LogEvent::ModelLoadFailed(Box::new(ModelLoadFailedLogPayload { at_ms, kind: f.kind(), model_id: f.get("model_id"), reason: f.get("reason") })),
        "ModelUnloaded" => LogEvent::ModelUnloaded(Box::new(ModelUnloadedLogPayload { at_ms, kind: f.kind(), model_id: f.get("model_id"), reason: f.ours("reason") })),
        "ObserverError" => LogEvent::ObserverError(reason()),
        "HistoryError" => LogEvent::HistoryError(reason()),
        "KeptAudioDropped" => LogEvent::KeptAudioDropped { at_ms, audio_ms: f.get("audio_ms"), reason: f.ours("reason") },
        other => panic!("no event {other}"),
    }
}

fn some_event(texts: &[String], random: &mut Random) -> Told {
    let ours = json!(random.pick(OURS));
    let text = |random: &mut Random| {
        let plain = ["m-1", "a/b_c.d-9", "", "com.apple.mail", "two words", "0.2.0"];
        if random.one_in(2) { json!(random.pick(&plain)) } else { json!(random.pick(texts)) }
    };
    let ms = |random: &mut Random| *random.pick(&[0, 1, 90, 1_200, u32::MAX]);
    let maybe = |value: Value, random: &mut Random| if random.one_in(3) { Value::Null } else { value };
    let reason = |random: &mut Random| {
        let kind = *random.pick(&["permission", "no_model", "audio", "stt", "llm", "delivery", "io", "network", "not_implemented", "other"]);
        let detail = serde_json::from_value::<String>(text(random)).unwrap();
        serde_json::to_value(FailureReason::new_with_homes(serde_json::from_value(json!(kind)).unwrap(), &detail, &[])).unwrap()
    };
    let delivery = |random: &mut Random| match random.below(5) {
        0 => json!({"kind": "pasted"}),
        1 => json!({"kind": "clipboard"}),
        2 => json!({"kind": "clipboard", "reason": reason(random)}),
        3 => json!({"kind": "failed", "reason": reason(random)}),
        _ => json!({"kind": "none"}),
    };
    let session = random.next() >> random.below(64);
    let kind = *random.pick(&["Speech", "Llm"]);
    let event = match random.below(27) {
        0 => json!({"Readiness": {"trigger": ours, "readiness": {"microphone": random.pick(&["granted", "denied", "not_determined"]), "accessibility_trusted": random.one_in(2), "listen_event_access": random.one_in(2), "post_event_access": random.one_in(2), "secure_keyboard_input": random.one_in(2)}}}),
        1 => json!({"HotkeyTapCreated": {"tap_kind": random.pick(&["listen_only", "active"]), "binding": text(random)}}),
        2 => json!({"HotkeyTapFailed": {"reason": reason(random)}}),
        3 => json!("HotkeyTapStopped"),
        4 => json!({"HotkeyFirstEvent": {"tap_kind": random.pick(&["listen_only", "active"]), "timestamp_unit": random.pick(&["nanoseconds", "mach_ticks", "callback_time"])}}),
        5 => json!({"HotkeyReenabled": {"count": session}}),
        6 => json!({"HotkeyAction": {"action": random.pick(&ACTIONS).0}}),
        7 => { let why = reason(random); json!({"HotkeyArmTransition": {"state": random.pick(&["waiting_for_permission", "armed", "paused", "suspended", "failed"]), "reason": maybe(why, random)}}) }
        8 => { let (version, why) = (text(random), reason(random)); json!({"Update": {"step": random.pick(&STEPS).0, "version": maybe(version, random), "reason": maybe(why, random)}}) }
        9 => json!({"DictationStarted": {"session": session, "trigger": random.pick(&["Hold", "HandsFree"])}}),
        10 => { let n = json!(ms(random)); json!({"DictationFirstAudio": {"session": session, "key_down_to_first_sample_ms": maybe(n, random)}}) }
        11 => json!({"DictationReleased": {"session": session}}),
        12 => json!({"DictationTranscribed": {"session": session, "audio_ms": ms(random), "stt_ms": ms(random), "char_count": ms(random)}}),
        13 => json!({"DictationPolished": {"session": session, "polish_ms": ms(random), "char_count": ms(random)}}),
        14 => {
            let (rule, bundle) = (text(random), text(random));
            let style = serde_json::to_value(random.pick(&[inflect_core::Style::Casual, inflect_core::Style::Professional])).unwrap();
            json!({"DictationStyle": {"session": session, "style": maybe(style, random), "rule": maybe(rule, random), "mode": text(random), "bundle_id": maybe(bundle, random)}})
        }
        15 => {
            let role = text(random);
            let field = json!({"certain": random.one_in(2), "why": random.pick(&WHY).as_str(), "holder": random.pick(&HOLDERS).as_str(), "role": maybe(role, random), "blocked_by": null});
            json!({"DictationSecretField": {"session": session, "moment": ours, "field": maybe(field, random)}})
        }
        16 => {
            let mic = json!({"kind": random.pick(&["built_in", "bluetooth", "usb"]), "sample_rate": ms(random)});
            let language = text(random);
            json!({"DictationMade": {"session": session, "model": text(random), "made": {"version": text(random), "microphone": maybe(mic, random), "language": maybe(language, random)}}})
        }
        17 => json!({"RewriteFellBack": {"session": session, "mode": text(random), "reason": ours}}),
        18 | 19 => {
            let [a, b, c] = [0; 3].map(|_| json!(ms(random)));
            json!({"DictationDelivered": {"session": session, "audio_ms": ms(random), "stt_ms": maybe(a, random), "polish_ms": maybe(b, random), "deliver_ms": ms(random), "release_to_insert_ms": maybe(c, random), "char_count": ms(random), "delivery": delivery(random)}})
        }
        20 => json!({"DictationCancelled": {"session": session, "outcome": random.pick(&["completed", "cancelled", "empty", "failed"]), "reason": random.pick(&["UserCancelled", "NoAudio", "EmptyTranscript"])}}),
        21 => json!({"DictationFailed": {"session": session, "stage": ours, "audio_ms": ms(random), "delivery": delivery(random), "reason": reason(random)}}),
        22 => { let (id, n) = (text(random), json!(ms(random))); json!({"ModelLoaded": {"kind": kind, "model_id": maybe(id, random), "load_ms": maybe(n, random)}}) }
        23 => { let id = text(random); json!({"ModelLoadFailed": {"kind": kind, "model_id": maybe(id, random), "reason": reason(random)}}) }
        24 => { let id = text(random); json!({"ModelUnloaded": {"kind": kind, "model_id": maybe(id, random), "reason": ours}}) }
        25 => {
            let [a, b, c] = [0; 3].map(|_| -(random.below(121) as i64));
            json!({"DictationHeard": {"session": session, "sound": {"recorded_ms": ms(random), "end_ms": ms(random), "end_db": a, "voice_db": b, "quiet_db": c}, "own_voice": random.one_in(2)}})
        }
        _ => match random.below(3) {
            0 => json!({"ObserverError": {"reason": reason(random)}}),
            1 => json!({"HistoryError": {"reason": reason(random)}}),
            _ => json!({"KeptAudioDropped": {"audio_ms": ms(random), "reason": ours}}),
        },
    };
    let at_ms = match random.below(6) {
        0 => random.next() >> random.below(64),
        // Around the end of February of any year there may be.
        1 => 951_782_400_000 + random.below(400) as u64 * 31_556_952_000,
        _ => 1_780_000_000_000 + random.below(1 << 40) as u64,
    };
    Told { at_ms, event }
}

/// The log opened, written to and closed, a few times in the same folder.
#[derive(Serialize, Deserialize, Clone)]
struct Runs {
    place: Place,
    path: String,
    max_bytes: u64,
    runs: Vec<Vec<Told>>,
}

pub fn cases(module: &mut Module) {
    for name in ["HOME", "INFLECT_HOME"] {
        // SAFETY: only the thread that runs the cases reads or writes a variable.
        unsafe { std::env::remove_var(name) };
    }
    let mut random = module.random();
    let texts = module.some_texts(3_000);
    let events: Vec<Told> = (0..60_000).map(|_| some_event(&texts, &mut random)).collect();
    module.case("line", events, |told| {
        let mut line = String::new();
        format_log_event(&event(told), &mut line);
        line
    });

    let folder = temporary("log");
    let runs: Vec<Runs> = (0..1_500)
        .map(|_| {
            let mut files = Vec::new();
            if random.one_in(2) { files.push(File { mode: Some(*random.pick(&[0o600, 0o644, 0o200, 0o400])), ..File::new("inflect.log", "an old line\n".repeat(random.below(40))) }) }
            match random.below(6) {
                0 => files.push(File::new("inflect.log.1", "an older line\n")),
                1 => files.push(File { mode: None, ..File::new("inflect.log.1", "") }),
                _ => {}
            }
            Runs {
                place: Place { folder: folder.clone(), files, mode: *random.pick(&[0o700, 0o755, 0o700, 0o500]) },
                path: (*random.pick(&["inflect.log", "inflect.log", "inflect.log", "logs/inflect.log"])).to_owned(),
                max_bytes: *random.pick(&[0, 1, 150, 300, 600, 2_000, 100_000]),
                runs: (0..=random.below(3)).map(|_| (0..random.below(20)).map(|_| some_event(&texts[..50], &mut random)).collect()).collect(),
            }
        })
        .collect();
    module.case("file", runs, |all| {
        let path = all.place.make().join(&all.path);
        let in_time: Vec<bool> = all
            .runs
            .iter()
            .map(|events| {
                let mut log = spawn_log_writer_with_options(path.clone(), all.max_bytes, 64).unwrap();
                for told in events { log.sender.emit(event(told)) }
                log.finish(Duration::from_secs(5))
            })
            .collect();
        // The rights of the folder are part of it.
        let modes: Vec<u32> = [all.place.root(), all.place.root().join("logs")].iter().filter_map(|one| fs::metadata(one).ok()).map(|about| std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o777).collect();
        let logs = Place { folder: all.place.root(), files: Vec::new(), mode: 0 };
        let inner: Vec<String> = ["inflect.log", "inflect.log.1"].iter().filter_map(|name| fs::read_to_string(logs.folder.join("logs").join(name)).ok()).collect();
        json!({"in_time": in_time, "modes": modes, "left": all.place.left(), "inner": inner})
    });
    fs::remove_dir_all(&folder).unwrap();
}
