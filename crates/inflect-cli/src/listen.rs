use crate::dictate::{SessionObserver, with_choices};
use inflect_core::{
    DeliveryOutcome, ModeId, ModelId, PasteBehavior, RecordingTrigger, Result, TextInjector,
};
use inflect_engine::Engine;
use std::io::{self, BufRead};
use std::time::Duration;

/// From Enter to the text. A long recording on a slow computer takes a while.
const END_TIMEOUT: Duration = Duration::from_secs(3600);

pub struct TerminalOnlyInjector;

impl TextInjector for TerminalOnlyInjector {
    fn deliver(&self, _text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        Ok(DeliveryOutcome::CopiedToClipboard)
    }
}

pub fn run_listen(
    engine: &Engine,
    paste: bool,
    model: Option<&ModelId>,
    mode: Option<&ModeId>,
) -> Result<()> {
    let mut settings = with_choices(engine.settings(), mode, model)?;
    settings.paste.paste_at_cursor = paste;
    engine.use_settings(settings)?;

    let observer = SessionObserver::new(true);
    engine.set_observer(Some(observer.clone()));

    engine.begin_dictation(RecordingTrigger::HandsFree)?;
    eprintln!("Listening from microphone... press Enter to finish.");

    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    engine.end_dictation()?;

    let mut end = observer.wait_done(END_TIMEOUT)?;
    let fallback = end.fallback.take();
    println!("{}", end.into_entry()?.final_text);
    if let Some(reason) = fallback {
        eprintln!("copied to the clipboard, not pasted: {reason}");
    }
    Ok(())
}
