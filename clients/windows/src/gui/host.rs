//! The app's controller, on the UI thread: it owns the page's [`State`],
//! answers the page's messages and starts the work that takes time on worker
//! threads (the brain, keys, updates, tasks). Workers send [`Event`]s back and
//! wake the UI thread with a window message; nothing here blocks the window.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use freefall_client_core::fakes;
use freefall_client_core::protocol::{DEFAULT_BRAIN_URL, Mode};
use freefall_client_core::runner::{self, Args, FAKE_TARGET, RunEvent, RunHooks};

use crate::app::brain::{self, KeyInfo, PythonSource, UpdateCheck};
use crate::app::bridge::{self, HostMsg, State, UiMsg, Update};
use crate::app::settings::Settings;
use crate::app::steps::Steps;
use crate::gui::proc;

/// What a worker reports to the UI thread.
pub enum Event {
    /// The brain's state; `generation` drops reports from a brain since replaced.
    Brain {
        generation: u64,
        brain: &'static str,
        detail: String,
        provider: Option<String>,
    },
    Keys(Option<KeyInfo>),
    /// A key action finished: restart the brain when it changed something.
    KeyDone {
        result: Result<(), String>,
        done: &'static str,
    },
    Update(Option<UpdateCheck>),
    /// The update installer runs: the app must close now.
    UpdateApplying,
    UpdateFailed(String),
    /// Messages for the page from a task.
    Task(Vec<HostMsg>),
    TaskDone(u64),
}

/// How a worker reaches the UI thread: the channel, then a window message.
#[derive(Clone)]
pub struct Wake {
    pub tx: Sender<Event>,
    pub post: Arc<dyn Fn() + Send + Sync>,
}

impl Wake {
    pub fn send(&self, e: Event) {
        if self.tx.send(e).is_ok() {
            (self.post)();
        }
    }
}

/// What the controller asks of the window (done by the caller, with no
/// borrow of the controller held).
pub enum Action {
    Post(String),
    Show { focus: Option<Option<String>> },
    Hide,
    OpenLog(PathBuf),
    Quit,
}

struct Task {
    id: u64,
    stop: Arc<AtomicBool>,
}

/// The app that was in front before Freefall: Background mode works in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// Its program, e.g. "notepad" (what `find_target` looks for).
    pub exe: String,
    /// What the page shows, e.g. "Notepad (Untitled - Notepad)".
    pub shown: String,
}

pub struct Host {
    pub state: State,
    settings: Settings,
    settings_path: PathBuf,
    py: PythonSource,
    log_path: PathBuf,
    wake: Wake,
    brain: Arc<Mutex<Option<proc::Brain>>>,
    generation: u64,
    /// We started the brain (else one was already running: not ours to stop).
    ours: bool,
    keys: Option<KeyInfo>,
    task: Option<Task>,
    next_task: u64,
    target: Option<Target>,
    out: Vec<Action>,
    quitting: bool,
}

impl Host {
    pub fn new(install_dir: PathBuf, data_dir: PathBuf, wake: Wake) -> Host {
        let py = PythonSource::from_env(&install_dir, |k| std::env::var(k).ok());
        let settings_path = data_dir.join("app.json");
        let settings = Settings::load(&settings_path);
        let version = brain::version(std::fs::read_to_string(install_dir.join("version.txt")).ok().as_deref());
        let state = State {
            mode: settings.mode.clone(),
            consented: settings.consented,
            version,
            ..State::default()
        };
        let mut host = Host {
            state,
            settings,
            settings_path,
            py,
            log_path: data_dir.join("logs").join("brain.log"),
            wake,
            brain: Arc::new(Mutex::new(None)),
            generation: 0,
            ours: false,
            keys: None,
            task: None,
            next_task: 1,
            target: None,
            out: Vec::new(),
            quitting: false,
        };
        host.refresh_keys(true);
        host.check_update();
        host
    }

    /// What the window must do, in order; empties the list.
    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.out)
    }

    fn post(&mut self, m: HostMsg) {
        self.out.push(Action::Post(m.to_json()));
    }

    fn notice(&mut self, level: &str, text: impl Into<String>) {
        self.post(HostMsg::notice(level, text));
    }

    fn send_state(&mut self) {
        self.post(HostMsg::State(Box::new(self.state.clone())));
    }

    pub fn set_target(&mut self, target: Option<Target>) {
        if target.is_some() && self.target != target {
            self.target = target;
            self.state.target = self.target.as_ref().map(|t| t.shown.clone());
            self.send_state();
        }
    }

    // ------------------------------------------------------------- the page
    pub fn on_ui(&mut self, msg: UiMsg) {
        if self.quitting {
            return;
        }
        match msg {
            UiMsg::Ready => self.send_state(),
            UiMsg::Run { text, mode } => self.run(text, mode),
            UiMsg::Stop => {
                if let Some(t) = &self.task {
                    t.stop.store(true, Ordering::SeqCst);
                }
            }
            UiMsg::SetMode { mode } => {
                if bridge::valid_mode(&mode) && mode != self.settings.mode {
                    self.settings.mode = mode.clone();
                    self.state.mode = mode;
                    self.save_settings();
                }
            }
            UiMsg::SaveKey { vendor, key } => {
                self.key_action(
                    &["save", &vendor],
                    Some(key.0),
                    "Key saved. Freefall restarts its brain to use it.",
                );
            }
            UiMsg::RemoveKey { vendor } => self.key_action(&["remove", &vendor], None, "Key removed."),
            UiMsg::SignInClaude => {
                self.notice(
                    "info",
                    "Your browser opens: sign in to your Claude Console account and approve.",
                );
                self.key_action(&["sign-in"], None, "Signed in with Claude.");
            }
            UiMsg::SignOutClaude => self.key_action(&["sign-out"], None, "Signed out of Claude."),
            UiMsg::UseDemo => {
                self.settings.demo = true;
                self.save_settings();
                self.state.needs_setup = false;
                self.restart_brain();
            }
            UiMsg::Retry => self.restart_brain(),
            UiMsg::OpenLog => self.out.push(Action::OpenLog(self.log_path.clone())),
            UiMsg::CheckUpdate => self.check_update(),
            UiMsg::ApplyUpdate => self.apply_update(),
            UiMsg::Hide => self.out.push(Action::Hide),
            UiMsg::Quit => self.quit(),
            UiMsg::GiveConsent => {
                // Accepted from the panel page only (the window checks the source).
                self.settings.consented = true;
                self.state.consented = true;
                self.save_settings();
                self.send_state();
            }
            UiMsg::StartSession => {
                if !self.settings.consented {
                    self.post(HostMsg::Focus {
                        reason: Some("session".into()),
                    });
                } else {
                    self.notice("info", "Live sessions are not in this build yet; type a task instead.");
                }
            }
            UiMsg::EndSession => {}
            _ => {}
        }
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.notice("error", format!("Could not save your settings: {e}"));
        }
    }

    // ------------------------------------------------------------- keys
    fn refresh_keys(&mut self, then_brain: bool) {
        let py = self.py.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let out = proc::run(&py.module("freefall.winkeys", &["info"]), None, Duration::from_secs(90));
            let info = out.ok().and_then(|o| KeyInfo::parse(&o.stdout));
            wake.send(Event::Keys(info));
        });
        if then_brain {
            // The brain starts once the keys are known (Event::Keys).
            self.state.brain = "starting".into();
        }
    }

    fn key_action(&mut self, args: &[&str], stdin: Option<String>, done: &'static str) {
        let cmd = self.py.module("freefall.winkeys", args);
        let wake = self.wake.clone();
        let timeout = if args[0] == "sign-in" {
            Duration::from_secs(16 * 60)
        } else {
            Duration::from_secs(120)
        };
        std::thread::spawn(move || {
            let result = proc::run(&cmd, stdin.as_deref(), timeout).and_then(|o| brain::helper_outcome(&o.stdout));
            wake.send(Event::KeyDone { result, done });
        });
    }

    fn apply_keys(&mut self, info: Option<KeyInfo>) {
        let first = self.keys.is_none();
        match info {
            Some(info) => {
                self.state.providers = info.providers();
                self.state.claude_signed_in = info.claude_signed_in;
                self.state.needs_setup = !info.has_key && !self.settings.demo;
                self.keys = Some(info);
            }
            None => {
                // The key store did not answer: start anyway; tasks say why they fail.
                self.state.needs_setup = false;
                self.keys = Some(KeyInfo::default());
            }
        }
        if first || self.brain_idle() {
            if self.state.needs_setup {
                // The setup screen shows once the page sees a ready brain.
                self.state.brain = "ready".into();
                self.send_state();
            } else {
                self.start_brain();
            }
        } else {
            self.send_state();
        }
    }

    fn brain_idle(&self) -> bool {
        self.brain.lock().map(|b| b.is_none()).unwrap_or(true) && !self.ours && self.state.provider.is_empty()
    }

    // ------------------------------------------------------------- the brain
    fn restart_brain(&mut self) {
        self.stop_brain();
        self.start_brain();
    }

    fn stop_brain(&mut self) {
        self.generation += 1;
        if let Some(b) = self.brain.lock().ok().and_then(|mut b| b.take()) {
            b.stop();
        }
        self.ours = false;
        self.state.provider.clear();
    }

    fn start_brain(&mut self) {
        self.generation += 1;
        let generation = self.generation;
        self.state.brain = "starting".into();
        self.state.detail.clear();
        self.send_state();
        let cmd = self.py.brain(self.settings.demo);
        let log = self.log_path.clone();
        let slot = self.brain.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let report = |brain: &'static str, detail: String, provider: Option<String>| {
                wake.send(Event::Brain {
                    generation,
                    brain,
                    detail,
                    provider,
                })
            };
            if let Some(provider) = answering() {
                report("ready", "reused".into(), provider);
                return;
            }
            let started = match proc::Brain::start(&cmd, &log) {
                Ok(b) => b,
                Err(e) => return report("error", e, None),
            };
            if let Ok(mut s) = slot.lock()
                && let Some(old) = s.replace(started)
            {
                old.stop();
            }
            let begin = Instant::now();
            while begin.elapsed() < Duration::from_secs(90) {
                std::thread::sleep(Duration::from_millis(400));
                let exited = slot.lock().ok().and_then(|mut s| s.as_mut().and_then(|b| b.exited()));
                if let Some(code) = exited {
                    let tail = brain::log_tail(&std::fs::read_to_string(&log).unwrap_or_default(), 8);
                    return report("error", format!("The brain stopped (exit code {code}).\n{tail}"), None);
                }
                if let Some(provider) = answering() {
                    return report("ready", String::new(), provider);
                }
            }
            let tail = brain::log_tail(&std::fs::read_to_string(&log).unwrap_or_default(), 8);
            report(
                "error",
                format!("The brain did not answer within 90 seconds.\n{tail}"),
                None,
            )
        });
    }

    fn on_brain(&mut self, generation: u64, state: &str, detail: String, provider: Option<String>) {
        if generation != self.generation {
            return; // from a brain since stopped
        }
        self.state.brain = state.into();
        if state == "ready" {
            self.ours = detail != "reused";
            let provider = provider.unwrap_or_default();
            self.state.provider = bridge::provider_label(&provider);
            self.state.shares_with = bridge::shares_with(&provider);
            self.state.detail.clear();
        } else {
            self.state.detail = detail;
        }
        self.send_state();
    }

    // ------------------------------------------------------------- updates
    fn check_update(&mut self) {
        let cmd = self.py.module("freefall.winupdate", &["--check-json"]);
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let out = proc::run(&cmd, None, Duration::from_secs(30));
            wake.send(Event::Update(out.ok().and_then(|o| UpdateCheck::parse(&o.stdout))));
        });
    }

    fn apply_update(&mut self) {
        if self.task.is_some() {
            return self.notice("info", "Freefall updates when the task has finished.");
        }
        self.notice("info", "Downloading the update...");
        let cmd = self.py.module("freefall.winupdate", &["--hidden"]);
        let wake = self.wake.clone();
        std::thread::spawn(move || match proc::run(&cmd, None, Duration::from_secs(600)) {
            Ok(o) if o.code == brain::UPDATE_APPLYING => wake.send(Event::UpdateApplying),
            Ok(o) => wake.send(Event::UpdateFailed(
                o.stdout
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("No update was installed.")
                    .trim()
                    .into(),
            )),
            Err(e) => wake.send(Event::UpdateFailed(e)),
        });
    }

    // ------------------------------------------------------------- tasks
    fn run(&mut self, text: String, mode: String) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.task.is_some() {
            return self.notice("info", "Freefall is still working on a task. Stop it first, or wait.");
        }
        if self.state.brain != "ready" || self.state.needs_setup {
            return self.notice("error", "Freefall is not ready yet.");
        }
        let mode = match Mode::parse(&mode) {
            Some(Mode::DryRun) => Mode::DryRun,
            Some(Mode::Background) => Mode::Background,
            Some(Mode::Drive) => {
                return self.notice(
                    "error",
                    "Drive moves your pointer and types: it needs your consent first (start a live session).",
                );
            }
            _ => return self.notice("error", "Unknown mode."),
        };
        let private = match (mode, &self.target) {
            (Mode::Background, Some(t)) => Some(t.exe.clone()),
            (Mode::Background, None) => {
                return self.notice(
                    "error",
                    "Background works inside one app: click that app, then open Freefall again (Ctrl+Space).",
                );
            }
            _ => None,
        };
        let id = self.next_task;
        self.next_task += 1;
        let stop = Arc::new(AtomicBool::new(false));
        self.task = Some(Task { id, stop: stop.clone() });
        self.post(HostMsg::TaskStarted {
            id,
            text: text.clone(),
            mode: mode.as_str().into(),
        });
        let args = Args {
            brain: DEFAULT_BRAIN_URL.into(),
            text: Some(text),
            mode,
            private,
            fake: false,
            seconds: 15 * 60,
        };
        let wake = self.wake.clone();
        std::thread::spawn(move || run_task(id, args, stop, wake));
    }

    // ------------------------------------------------------------- events
    pub fn on_event(&mut self, e: Event) {
        if self.quitting {
            return;
        }
        match e {
            Event::Brain {
                generation,
                brain,
                detail,
                provider,
            } => self.on_brain(generation, brain, detail, provider),
            Event::Keys(info) => self.apply_keys(info),
            Event::KeyDone { result, done } => match result {
                Ok(()) => {
                    self.notice("info", done);
                    if done.starts_with("Key saved") || done.starts_with("Signed in") {
                        self.settings.demo = false;
                        self.save_settings();
                    }
                    // New keys: the brain loads them when it starts.
                    self.stop_brain();
                    self.refresh_keys(true);
                    self.send_state();
                }
                Err(e) => self.notice("error", e),
            },
            Event::Update(check) => {
                let new = check
                    .as_ref()
                    .and_then(|c| c.available())
                    .map(|v| Update { version: v.into() });
                if new != self.state.update {
                    self.state.update = new;
                    self.send_state();
                }
            }
            Event::UpdateApplying => self.quit(),
            Event::UpdateFailed(why) => self.notice("error", why),
            Event::Task(msgs) => {
                for m in msgs {
                    self.post(m);
                }
            }
            Event::TaskDone(id) => {
                if self.task.as_ref().is_some_and(|t| t.id == id) {
                    self.task = None;
                }
            }
        }
    }

    pub fn quit(&mut self) {
        if self.quitting {
            return;
        }
        if let Some(t) = &self.task {
            t.stop.store(true, Ordering::SeqCst);
        }
        self.stop_brain();
        self.quitting = true;
        self.out.push(Action::Quit);
    }

    /// The window was shown by the user (tray, second launch, hotkey).
    pub fn shown(&mut self, reason: Option<String>) {
        self.out.push(Action::Show { focus: Some(reason) });
    }
}

/// A brain answers on the default address: its planner, or None.
fn answering() -> Option<Option<String>> {
    let a = Args {
        brain: DEFAULT_BRAIN_URL.into(),
        text: None,
        mode: Mode::DryRun,
        private: None,
        fake: true,
        seconds: 5,
    };
    let mut provider = None;
    let backends = fakes::backends(None).0;
    runner::run_with_events(
        crate::CLIENT_NAME,
        &a,
        backends,
        RunHooks::fake(),
        |_| {},
        |e| {
            if let RunEvent::Session { provider: p, .. } = e {
                provider = Some(p);
            }
        },
    )
    .ok()?;
    provider
}

/// One typed task on its own thread, with the real Windows backends (as the
/// command-line client's `real`). The app's Stop is Esc twice, fed to the
/// session through the same input monitor the keyboard hook feeds.
fn run_task(id: u64, args: Args, stop: Arc<AtomicBool>, wake: Wake) {
    let start = Instant::now();
    let ms = move || start.elapsed().as_millis() as u64;
    let mut steps = Steps::new(id);
    let result = (|| -> Result<(), String> {
        crate::win::init()?;
        let target = args.private.as_deref().map(crate::win::find_target).transpose()?;
        let backends = crate::win::backends(target, args.mode == Mode::Background)?;
        if stop.load(Ordering::SeqCst) {
            return Err("task stopped".into());
        }
        let monitor = crate::win::monitor::Monitor::start()?;
        let stop_asked = stop.clone();
        let hooks = RunHooks {
            target: target.unwrap_or(FAKE_TARGET),
            user_events: Box::new(move || {
                let mut events = monitor.drain();
                if stop_asked.swap(false, Ordering::SeqCst) {
                    events.extend(crate::hooks::esc_twice(crate::win::monitor::now()));
                }
                events
            }),
        };
        let wake = wake.clone();
        let steps = &mut steps;
        runner::run_with_events(
            crate::CLIENT_NAME,
            &args,
            backends,
            hooks,
            |_| {},
            |e| {
                let msgs = steps.on(&e, ms());
                if !msgs.is_empty() {
                    wake.send(Event::Task(msgs));
                }
            },
        )
    })();
    let end = steps.finish(&result, ms());
    wake.send(Event::Task(end));
    wake.send(Event::TaskDone(id));
}
