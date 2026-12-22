//! Looks after the models on a thread of its own, and downloads on another. The window thread
//! only leaves messages, so a slow disk or a dead network never holds up the menu, a dictation or
//! quitting.

use crate::model_setup::{Do, Found, Memory, ModelRole, Msg, News, Problem, Progress, Setup};
use inflect_models::DownloadCancel;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Instant;

/// What looking after the models does outside its own state. `download` is called on a thread of
/// its own, the rest on the thread of `ModelThread`.
pub trait ModelWork: Clone + Send + 'static {
    fn remember(&self, memory: &Memory);
    fn look(&self) -> Option<Found>;
    fn select(&self, id: &str);
    /// Returns soon after `cancel` is set. What came by then is kept.
    fn download(
        &self,
        role: ModelRole,
        cancel: &DownloadCancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), Problem>;
    fn tell(&self, news: News);
}

enum Command {
    Handle(Msg),
    Look,
    Quit,
}

/// Owns the thread. Dropping it stops a download and waits for nothing.
pub struct ModelThread {
    commands: Sender<Command>,
}

impl ModelThread {
    pub fn spawn(work: impl ModelWork, setup: Setup) -> io::Result<Self> {
        let (commands, received) = channel();
        let own = commands.clone();
        thread::Builder::new()
            .name("inflect-setup".to_owned())
            .spawn(move || run(&work, setup, &own, &received))?;
        let this = Self { commands };
        this.look();
        Ok(this)
    }

    pub fn send(&self, msg: Msg) {
        let _ = self.commands.send(Command::Handle(msg));
    }

    /// Reads the models folder and the setting again: another program may have changed them.
    pub fn look(&self) {
        let _ = self.commands.send(Command::Look);
    }
}

impl Drop for ModelThread {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Quit);
    }
}

fn run(
    work: &impl ModelWork,
    mut setup: Setup,
    commands: &Sender<Command>,
    received: &Receiver<Command>,
) {
    let started = Instant::now();
    let mut running = DownloadCancel::new();
    loop {
        let command = match setup.due() {
            None => received.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => received.recv_timeout(at.saturating_sub(started.elapsed())),
        };
        let msg = match command {
            Ok(Command::Handle(msg)) => msg,
            Ok(Command::Look) => Msg::Found(work.look()),
            Err(RecvTimeoutError::Timeout) => Msg::Due,
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => {
                running.cancel();
                return;
            }
        };
        for act in setup.handle(msg, started.elapsed()) {
            match act {
                Do::Remember(memory) => work.remember(&memory),
                Do::Look => {
                    let _ = commands.send(Command::Look);
                }
                Do::Select(id) => work.select(&id),
                Do::Tell(news) => work.tell(news),
                Do::Stop => running.cancel(),
                Do::Download(role, number) => {
                    running = DownloadCancel::new();
                    download(
                        work.clone(),
                        role,
                        number,
                        running.clone(),
                        commands.clone(),
                    );
                }
            }
        }
    }
}

fn download(
    work: impl ModelWork,
    role: ModelRole,
    number: u64,
    cancel: DownloadCancel,
    commands: Sender<Command>,
) {
    let failed = commands.clone();
    let spawned = thread::Builder::new()
        .name("inflect-download".to_owned())
        .spawn(move || {
            let mut last = None;
            let result = work.download(role, &cancel, &mut |progress| {
                if last.replace(progress) != Some(progress) {
                    let _ = commands.send(Command::Handle(Msg::Progress(number, progress)));
                }
            });
            let _ = commands.send(Command::Handle(Msg::Ended(number, result)));
        });
    if spawned.is_err() {
        let _ = failed.send(Command::Handle(Msg::Ended(number, Err(Problem::Other))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    // Failure modes covered:
    // 1. A Cancel or a quit waits for a server that does not answer, or does not reach the
    //    download.
    // 2. The answers of a download, its progress and its end, get lost between the threads.
    // 3. What the person chose is not on disk before the download starts, so a quit in the
    //    middle forgets it.
    // 4. A look the window thread asks for waits for a download that runs.

    const PATIENCE: Duration = Duration::from_secs(5);

    #[derive(Clone)]
    struct Fake {
        said: Sender<String>,
        installed: Arc<Mutex<Vec<(String, bool)>>>,
        /// The download waits for this, or for its cancel.
        server: Arc<Mutex<Receiver<Result<(), Problem>>>>,
    }

    impl Fake {
        fn say(&self, line: impl Into<String>) {
            let _ = self.said.send(line.into());
        }
    }

    impl ModelWork for Fake {
        fn remember(&self, memory: &Memory) {
            self.say(format!("remember wanted={}", memory.speech_wanted));
        }

        fn look(&self) -> Option<Found> {
            let speech = self.installed.lock().unwrap().clone();
            self.say("look");
            Some(Found {
                chosen: speech.first().map(|(id, _)| id.clone()),
                speech,
                rewrite: true,
                broken: false,
            })
        }

        fn select(&self, id: &str) {
            self.say(format!("select {id}"));
        }

        fn download(
            &self,
            _role: ModelRole,
            cancel: &DownloadCancel,
            progress: &mut dyn FnMut(Progress),
        ) -> Result<(), Problem> {
            self.say("download");
            progress(Progress::Percent(43));
            progress(Progress::Percent(43));
            let server = self.server.lock().unwrap();
            loop {
                if cancel.is_cancelled() {
                    self.say("cancelled");
                    return Err(Problem::Other);
                }
                if let Ok(end) = server.recv_timeout(Duration::from_millis(5)) {
                    if end.is_ok() {
                        self.installed
                            .lock()
                            .unwrap()
                            .push(("nano".to_owned(), true));
                    }
                    return end;
                }
            }
        }

        fn tell(&self, news: News) {
            self.say(match news {
                News::States(states) => format!("{:?}", states.speech),
                other => format!("{other:?}"),
            });
        }
    }

    struct Test {
        models: ModelThread,
        heard: Receiver<String>,
        server: Sender<Result<(), Problem>>,
    }

    impl Test {
        fn start() -> Self {
            let (said, heard) = channel();
            let (server, answers) = channel();
            let work = Fake {
                said,
                installed: Arc::default(),
                server: Arc::new(Mutex::new(answers)),
            };
            let setup = Setup::new("nano".to_owned(), Memory::default(), 528, 1117);
            let models = ModelThread::spawn(work, setup).unwrap();
            Self {
                models,
                heard,
                server,
            }
        }

        fn hears(&self, lines: &[&str]) {
            for line in lines {
                assert_eq!(self.heard.recv_timeout(PATIENCE).as_deref(), Ok(*line));
            }
        }

        fn downloading() -> Self {
            let test = Self::start();
            test.hears(&["look", "Missing(None)", "AskForSpeech"]);
            test.models.send(Msg::Answered(ModelRole::Speech, true));
            // The two threads speak at the same time, so only the order that matters is checked.
            let mut lines: Vec<String> = (0..4)
                .map(|_| test.heard.recv_timeout(PATIENCE).unwrap())
                .collect();
            assert_eq!(lines.remove(0), "remember wanted=true");
            lines.sort();
            assert_eq!(
                lines,
                ["Downloading(None)", "Downloading(Some(43))", "download"]
            );
            test
        }
    }

    #[test]
    fn a_download_that_ends_well_sets_the_model_and_says_so() {
        let test = Test::downloading();
        test.server.send(Ok(())).unwrap();
        test.hears(&[
            "remember wanted=false",
            "select nano",
            "look",
            "Installed",
            "SpeechReady",
            "Welcome",
        ]);
    }

    #[test]
    fn a_cancel_and_a_quit_reach_a_download_whose_server_is_silent() {
        let test = Test::downloading();
        test.models.look();
        test.hears(&["look"]);
        test.models.send(Msg::Cancel(ModelRole::Speech));
        let mut lines: Vec<String> = (0..3)
            .map(|_| test.heard.recv_timeout(PATIENCE).unwrap())
            .collect();
        lines.sort();
        assert_eq!(
            lines,
            ["Missing(None)", "cancelled", "remember wanted=false"]
        );

        let Test {
            models,
            heard,
            server: _server,
        } = Test::downloading();
        let started = Instant::now();
        drop(models);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(heard.recv_timeout(PATIENCE).as_deref(), Ok("cancelled"));
    }
}
