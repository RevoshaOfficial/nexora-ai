//! The command line both client binaries share.
//!
//! ```text
//! freefall-windows --fake [--brain ws://127.0.0.1:8765/v1/session] [--text "..."]
//!                  [--mode dry-run|background|drive] [--private NAME] [--seconds N]
//! ```
//!
//! Dry-run is the default. `--fake` uses the fake backends (fixture frame,
//! scripted accessibility tree, input recorder): nothing on this machine is
//! captured or touched. Without `--fake` the OS backends are used once they
//! exist. A headless client denies every confirmation.

use std::time::{Duration, Instant};

use crate::backend::Backends;
use crate::fakes;
use crate::privacy::{CaptureScope, TargetBinding, private_display};
use crate::protocol::{BrainEvent, DEFAULT_BRAIN_URL, Mode};
use crate::session::{Client, ClientConfig, ConfirmHook, Launcher, UserMonitor};
use crate::transport::{Transport, WsTransport};

#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    pub brain: String,
    pub text: Option<String>,
    pub mode: Mode,
    pub private: Option<String>,
    pub fake: bool,
    pub seconds: u64,
}

pub fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        brain: DEFAULT_BRAIN_URL.into(),
        text: None,
        mode: Mode::DryRun,
        private: None,
        fake: false,
        seconds: 30,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--brain" => a.brain = value()?,
            "--text" => a.text = Some(value()?),
            "--mode" => a.mode = Mode::parse(&value()?).ok_or("mode is dry-run, background, guide or drive")?,
            "--private" => a.private = Some(value()?),
            "--seconds" => a.seconds = value()?.parse().map_err(|_| "seconds must be a number")?,
            "--fake" => a.fake = true,
            "--help" | "-h" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    // TODO(drive): drive stays refused until (1) a consent flow exists and
    // (2) the drive fixes from the #55 review have run on a real Windows
    // desktop: held keys left out of the modifier guard and released on Esc
    // twice, takeover, a cut-short SendInput and exit (plan::Held,
    // Input::release_all, Client's Drop); takeover firing while a batch runs
    // (Client::poll_user before every command); drive points and keys
    // refused outside the target in Private mode (keys::require_on_target).
    // All are built and tested with fakes; none has run on Windows yet.
    if a.mode == Mode::Drive {
        return Err("drive mode needs the app's consent flow, which this headless client does not have".into());
    }
    if a.text.as_ref().is_some_and(|text| text.trim().is_empty()) {
        return Err("--text needs a non-empty request".into());
    }
    Ok(a)
}

pub const USAGE: &str =
    "usage: --fake [--brain URL] [--text TEXT] [--mode dry-run|background|guide] [--private NAME] [--seconds N]";

/// The fake app instance `--private` binds to in fake runs.
pub const FAKE_TARGET: TargetBinding = TargetBinding {
    pid: 4242,
    start_time: 1,
};
const TASK_TIMEOUT: &str = "timed out before the task ended";

/// The binaries' exit code for a run: 0 when the task finished (or there was
/// no task, only a connection check), 1 with the reason on stderr otherwise.
/// Lines already went to stdout, so a failed task still shows its results.
pub fn exit_code(result: Result<(), String>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn main(client_name: &str, real: fn() -> Result<Backends, String>) -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = match parse_args(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let backends = if a.fake {
        fakes::backends(a.private.as_ref().map(|_| FAKE_TARGET)).0
    } else {
        match real() {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{e}");
                return 2;
            }
        }
    };
    exit_code(run_with_output(client_name, &a, backends, RunHooks::fake(), |line| {
        println!("{line}")
    }))
}

/// What an OS binary adds to [`run`]: the real Private-mode target and the
/// user-input monitor (low-level hooks on Windows).
pub struct RunHooks {
    /// The app instance `--private NAME` binds to.
    pub target: TargetBinding,
    /// User input from the OS monitor. The session owns it and polls it
    /// between brain messages and before every command (Esc twice stops
    /// everything, other input takes over).
    pub user_events: UserMonitor,
}

impl RunHooks {
    /// The hooks of a `--fake` run: the fake target and no user input.
    pub fn fake() -> Self {
        RunHooks {
            target: FAKE_TARGET,
            user_events: Box::new(Vec::new),
        }
    }
}

/// Connect, send one request, answer the brain until the task ends or time is up.
/// A timeout or a task the brain stopped is an error; its lines are dropped
/// (the binaries use [`run_with_output`], which prints them first).
pub fn run(client_name: &str, a: &Args, backends: Backends) -> Result<Vec<String>, String> {
    run_with(client_name, a, backends, RunHooks::fake())
}

/// [`run`] with a real target and a user-input monitor.
pub fn run_with(client_name: &str, a: &Args, backends: Backends, hooks: RunHooks) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    run_with_output(client_name, a, backends, hooks, |line| lines.push(line))?;
    Ok(lines)
}

/// What happens during a run, as it happens, for a client with a window (the
/// Windows app): the same run as [`run_with_output`], whose text lines stay as
/// they are.
#[derive(Debug, Clone, PartialEq)]
pub enum RunEvent {
    /// Connected: the session id, the brain and the planner it uses.
    Session {
        session: String,
        brain: String,
        provider: Option<String>,
    },
    /// The task was sent to the brain.
    Submitted,
    /// The brain's status line ("Thinking", "Paused", ...).
    Label(String),
    /// Commands the brain sent, in order: (cmd_id, line).
    Commands(Vec<(String, String)>),
    /// A command finished (run, refused, or dropped by a stop).
    Result {
        cmd_id: String,
        ok: bool,
        error: Option<String>,
    },
    /// What Freefall says to the user.
    Say(String),
    /// The brain's task: its state ("active", "done", "stopped") and title.
    Task { state: String, title: String },
    /// An error the brain reported.
    BrainError { code: String, message: String },
    /// Esc twice (or the app's Stop, which is the same): everything stopped.
    Stopped,
    /// The user moved the mouse or typed while the agent worked: the task
    /// stopped and the user has control (a live session goes on).
    TakenOver,
}

impl RunEvent {
    /// The run events a brain event makes (none for most).
    pub fn from_brain(event: &BrainEvent) -> Option<RunEvent> {
        Some(match event {
            BrainEvent::Label(l) => RunEvent::Label(l.label.clone()),
            BrainEvent::Commands(c) => {
                RunEvent::Commands(c.cmds.iter().map(|c| (c.cmd_id.clone(), c.line.clone())).collect())
            }
            BrainEvent::Say(s) => RunEvent::Say(s.text.clone()),
            BrainEvent::TaskUpdated(t) => RunEvent::Task {
                state: t.state.clone(),
                title: t.title.clone(),
            },
            BrainEvent::Error(e) => RunEvent::BrainError {
                code: e.code.clone(),
                message: e.message.clone(),
            },
            _ => return None,
        })
    }
}

/// [`run_with`] that hands each line to `output` as it comes, so command
/// results and replies stay visible even when the task fails.
pub fn run_with_output(
    client_name: &str,
    a: &Args,
    backends: Backends,
    hooks: RunHooks,
    output: impl FnMut(String),
) -> Result<(), String> {
    run_with_events(client_name, a, backends, hooks, output, |_| {})
}

/// [`run_with_output`] that also reports each [`RunEvent`] as it happens.
pub fn run_with_events(
    client_name: &str,
    a: &Args,
    backends: Backends,
    hooks: RunHooks,
    output: impl FnMut(String),
    events: impl FnMut(RunEvent),
) -> Result<(), String> {
    run_as_owner(client_name, a, backends, hooks, None, output, events)
}

/// [`run_with_events`] for the app that started the brain: `owner` is the
/// (nonce, proof) of its owner token, which a brain started with a token
/// asks of every session.
pub fn run_as_owner(
    client_name: &str,
    a: &Args,
    backends: Backends,
    hooks: RunHooks,
    owner: Option<(String, String)>,
    mut output: impl FnMut(String),
    mut events: impl FnMut(RunEvent),
) -> Result<(), String> {
    // Don't submit a task the client would abandon at once.
    if a.text.is_some() && a.seconds == 0 {
        return Err(TASK_TIMEOUT.into());
    }
    let mut cfg = ClientConfig::new(client_name);
    cfg.mode = a.mode;
    cfg.owner = owner;
    if let Some(name) = &a.private {
        // Select once. Capture still checks the bound instance on every frame.
        let display = if cfg.platform.as_deref() == Some("windows") {
            match backends.capture.displays().as_slice() {
                [] => return Err("no display".into()),
                [only] => only.id,
                displays => private_display(hooks.target, displays, &backends.capture.windows())
                    .ok_or_else(|| format!("no visible window of {name:?} on any display"))?,
            }
        } else {
            1
        };
        cfg.scope = CaptureScope::Private {
            display,
            binding: hooks.target,
            name: name.clone(),
        };
    }
    let t = WsTransport::connect(&a.brain, Duration::from_secs(5))?;
    let mut c = Client::new(cfg, t, backends);
    c.set_user_monitor(hooks.user_events);
    let created = c.start(Duration::from_secs(5))?;
    output(format!("session {} with {}", created.session, created.brain));
    events(RunEvent::Session {
        session: created.session.clone(),
        brain: created.brain.clone(),
        provider: created.provider.clone(),
    });
    c.capture_once()?;
    let outcome = match &a.text {
        None => Ok(()), // a connection check
        Some(text) => {
            c.send_text(text)?;
            events(RunEvent::Submitted);
            let start = Instant::now();
            wait_for_task(&mut c, Duration::from_secs(a.seconds), || start.elapsed(), &mut events)
        }
    };
    // Exit: let go of anything the agent still holds (the Drop does it too,
    // for error paths; this one reports what was released).
    let released = c.release_input();
    for r in &c.results {
        output(format!(
            "{} ok={} {}",
            r.cmd_id,
            r.ok,
            r.error.as_deref().unwrap_or_default()
        ));
    }
    for s in &c.said {
        output(format!("say: {s}"));
    }
    if c.stopped() {
        output("stopped: Esc pressed twice".into());
    }
    if !released.is_empty() {
        output(format!("released: {}", released.join(", ")));
    }
    outcome
}

/// What the app sends into a live session.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionInput {
    /// A request, typed or transcribed: a new task, a follow-up, or a
    /// redirect of the running one (the brain stops it and starts this).
    Text(String),
    /// Part of a spoken request (PCM16 24 kHz mono), sent as it is heard.
    Audio(Vec<i16>),
    /// The spoken request ended: the brain transcribes it and takes it like
    /// a typed one (a stop word stops the task).
    AudioEnd,
    /// Stop the running task; the session stays open.
    StopTask,
    /// End the session.
    End,
}

/// Checks the brain's owner answer (session.created's owner_proof).
pub type OwnerCheck = Box<dyn Fn(Option<&str>) -> bool>;

/// A live session's settings (the Windows app).
pub struct SessionOptions {
    pub brain: String,
    pub mode: Mode,
    /// The user's recorded consent to Drive.
    pub drive_consent: bool,
    /// (nonce, proof) of the owner token the app started the brain with.
    pub owner: Option<(String, String)>,
    /// Checks the brain's owner answer in session.created. A brain that
    /// cannot prove it is the one the app started gets no session.
    pub verify_owner: Option<OwnerCheck>,
}

/// The app's side of a live session.
pub struct SessionHooks {
    pub user_events: UserMonitor,
    /// The next input from the app, if any (never blocks).
    pub inbox: Box<dyn FnMut() -> Option<SessionInput>>,
    pub confirm: ConfirmHook,
    pub launcher: Launcher,
}

/// A live session: connect once, then take requests until the app ends it or
/// the user presses Esc twice. Frames are captured only while a task runs.
pub fn run_session(
    client_name: &str,
    o: SessionOptions,
    backends: Backends,
    hooks: SessionHooks,
    mut events: impl FnMut(RunEvent),
) -> Result<(), String> {
    let mut cfg = ClientConfig::new(client_name);
    cfg.mode = o.mode;
    cfg.drive_consent = o.drive_consent;
    cfg.confirmations = true;
    cfg.owner = o.owner;
    let t = WsTransport::connect(&o.brain, Duration::from_secs(5))?;
    let mut c = Client::new(cfg, t, backends);
    c.set_user_monitor(hooks.user_events);
    c.set_confirm_hook(hooks.confirm);
    c.set_launcher(hooks.launcher);
    let created = c.start(Duration::from_secs(5))?;
    if let Some(verify) = &o.verify_owner
        && !verify(created.owner_proof.as_deref())
    {
        return Err("the brain on this port is not the one Freefall started".into());
    }
    events(RunEvent::Session {
        session: created.session.clone(),
        brain: created.brain.clone(),
        provider: created.provider.clone(),
    });
    let outcome = session_loop(&mut c, hooks.inbox, &mut events);
    c.release_input();
    outcome
}

/// The body of [`run_session`], over any transport.
fn session_loop<T: Transport>(
    c: &mut Client<T>,
    mut inbox: Box<dyn FnMut() -> Option<SessionInput>>,
    events: &mut dyn FnMut(RunEvent),
) -> Result<(), String> {
    let mut reported = c.results.len();
    let mut active = false;
    // The agent acted for this request: from then on, until the task ends,
    // the user's input takes over (not while the user is still letting go
    // of the mouse after sending the request).
    let mut acted = false;
    let mut last_frame = Instant::now();
    loop {
        c.set_task_active(active && acted);
        c.poll_user()?;
        // A takeover seen here, or before a command of the last batch: the
        // brain stops the task on the nack; the session stays open.
        if c.take_taken_over() {
            active = false;
            events(RunEvent::TakenOver);
        }
        if c.stopped() {
            events(RunEvent::Stopped); // Esc twice ends the session
            return Ok(());
        }
        while let Some(input) = inbox() {
            match input {
                SessionInput::Text(text) => {
                    // The screen as it is now, then the request.
                    c.capture_once()?;
                    last_frame = Instant::now();
                    c.send_text(&text)?;
                    events(RunEvent::Submitted);
                    active = true;
                    acted = false;
                }
                SessionInput::Audio(pcm) => c.send_audio(&pcm)?,
                SessionInput::AudioEnd => {
                    c.capture_once()?;
                    last_frame = Instant::now();
                    c.audio_end()?;
                    events(RunEvent::Submitted);
                    active = true;
                    acted = false;
                }
                SessionInput::StopTask => c.stop_task()?,
                SessionInput::End => return Ok(()),
            }
        }
        let pumped = c.pump(Duration::from_millis(50));
        if let Ok(Some(e)) = &pumped
            && let Some(run_event) = RunEvent::from_brain(e)
        {
            events(run_event);
        }
        acted |= c.results.len() > reported;
        for r in &c.results[reported..] {
            events(RunEvent::Result {
                cmd_id: r.cmd_id.clone(),
                ok: r.ok,
                error: r.error.clone(),
            });
        }
        reported = c.results.len();
        if let Some(BrainEvent::TaskUpdated(t)) = pumped?
            && matches!(t.state.as_str(), "done" | "stopped" | "failed")
        {
            active = false;
        }
        if active && last_frame.elapsed() >= Duration::from_secs(1) {
            c.capture_once()?;
            last_frame = Instant::now();
        }
    }
}

/// Answer the brain until the task ends. `Ok` when it is done or the user
/// pressed Esc twice (their own stop, reported as a line); an error when the
/// brain stopped it or `budget` ran out. Polls take the remaining budget, so a
/// huge `--seconds` never overflows an `Instant`.
fn wait_for_task<T: Transport>(
    c: &mut Client<T>,
    budget: Duration,
    mut elapsed: impl FnMut() -> Duration,
    events: &mut dyn FnMut(RunEvent),
) -> Result<(), String> {
    let mut last_frame = Duration::ZERO;
    let mut reported = c.results.len();
    // Results since the last call, in order; then Stopped once the session is.
    let mut report = |c: &Client<T>, events: &mut dyn FnMut(RunEvent)| {
        for r in &c.results[reported..] {
            events(RunEvent::Result {
                cmd_id: r.cmd_id.clone(),
                ok: r.ok,
                error: r.error.clone(),
            });
        }
        reported = c.results.len();
        if c.stopped() {
            events(RunEvent::Stopped);
        }
    };
    loop {
        let remaining = budget.saturating_sub(elapsed());
        if remaining.is_zero() {
            break;
        }
        c.poll_user()?;
        if c.stopped() {
            report(c, events);
            return Ok(());
        }
        let pumped = c.pump(remaining.min(Duration::from_millis(100)));
        // A batch runs inside pump: say what came before what it did.
        if let Ok(Some(e)) = &pumped
            && let Some(run_event) = RunEvent::from_brain(e)
        {
            events(run_event);
        }
        report(c, events);
        let event = pumped?;
        if c.stopped() {
            return Ok(()); // Esc twice while a batch ran
        }
        if let Some(BrainEvent::TaskUpdated(t)) = event {
            match t.state.as_str() {
                "done" => return Ok(()),
                "stopped" => return Err("task stopped".into()),
                _ => {}
            }
        }
        // A read can cross both the refresh interval and the task timeout.
        let now = elapsed();
        if now >= budget {
            break;
        }
        if now.saturating_sub(last_frame) >= Duration::from_secs(1) {
            c.capture_once()?;
            last_frame = elapsed();
        }
    }
    Err(TASK_TIMEOUT.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn refresh_only_while_the_task_is_pending() {
        use crate::protocol::{encode, ev};
        use crate::transport::mem_pair;
        use serde_json::json;

        let check = |states: &[&str], seconds, expected, frames| {
            let (transport, mut brain) = mem_pair();
            let (backends, h) = fakes::backends(Some(FAKE_TARGET));
            let mut cfg = ClientConfig::new("test");
            cfg.scope = CaptureScope::Private {
                display: 1,
                binding: FAKE_TARGET,
                name: "Fixture".into(),
            };
            let mut c = Client::new(cfg, transport, backends);
            let created = json!({"session": "s_1", "brain": "test"});
            brain
                .send_text(encode(ev::SESSION_CREATED, Some("s_1"), 0.0, 1, &created))
                .unwrap();
            c.start(Duration::from_secs(1)).unwrap();
            c.capture_once().unwrap();
            for (i, state) in states.iter().enumerate() {
                let task = json!({"task_id": 1, "state": state, "title": "test"});
                brain
                    .send_text(encode(ev::TASK_UPDATED, Some("s_1"), 1.0, i as u64 + 2, &task))
                    .unwrap();
            }
            // The first read reaches the one-second refresh boundary.
            let budget = Duration::from_secs(seconds);
            let mut clock = [0, 1, 1, 1].into_iter().map(Duration::from_secs);
            let outcome = wait_for_task(&mut c, budget, || clock.next().unwrap_or(budget), &mut |_| {});
            assert_eq!(outcome, expected);
            assert_eq!(*h.grabs.borrow(), frames);
            assert_eq!(h.ax_reads.borrow().len(), frames as usize);
        };
        check(&["done"], u64::MAX, Ok(()), 1);
        check(&["stopped"], 2, Err("task stopped".into()), 1);
        check(&["active"], 1, Err(TASK_TIMEOUT.into()), 1);
        check(&["active", "done"], 2, Ok(()), 2);
    }

    #[test]
    fn a_run_reports_what_happens_in_order() {
        use crate::protocol::{encode, ev};
        use crate::transport::mem_pair;
        use serde_json::json;

        let (transport, mut brain) = mem_pair();
        let (backends, _h) = fakes::backends(None);
        let mut c = Client::new(ClientConfig::new("test"), transport, backends);
        let mut n = 0;
        let mut send = |kind: &str, data: serde_json::Value| {
            n += 1;
            brain.send_text(encode(kind, Some("s_1"), 0.0, n, &data)).unwrap();
        };
        send(ev::SESSION_CREATED, json!({"session": "s_1", "brain": "test"}));
        c.start(Duration::from_secs(1)).unwrap();
        send(ev::LABEL_UPDATED, json!({"label": "Thinking"}));
        send(
            ev::COMMANDS,
            json!({"cmds": [{"cmd_id": "c1", "line": "wait 0"}, {"cmd_id": "c2", "line": "bogus line"}]}),
        );
        send(ev::SAY, json!({"text": "Done."}));
        send(ev::ERROR, json!({"code": "x", "message": "y"}));
        send(
            ev::TASK_UPDATED,
            json!({"task_id": 1, "state": "done", "title": "Test"}),
        );
        let mut got = Vec::new();
        let outcome = wait_for_task(&mut c, Duration::from_secs(5), Instant::now().elapsed_fn(), &mut |e| {
            got.push(e)
        });
        assert_eq!(outcome, Ok(()));
        let commands = got.iter().position(|e| matches!(e, RunEvent::Commands(_))).unwrap();
        assert_eq!(got[0], RunEvent::Label("Thinking".into()));
        assert_eq!(
            got[commands],
            RunEvent::Commands(vec![("c1".into(), "wait 0".into()), ("c2".into(), "bogus line".into())])
        );
        let results: Vec<_> = got
            .iter()
            .filter_map(|e| match e {
                RunEvent::Result { cmd_id, ok, .. } => Some((cmd_id.as_str(), *ok)),
                _ => None,
            })
            .collect();
        assert_eq!(results, [("c1", true), ("c2", false)]);
        assert!(got.contains(&RunEvent::Say("Done.".into())));
        assert!(got.contains(&RunEvent::BrainError {
            code: "x".into(),
            message: "y".into()
        }));
        assert_eq!(
            got.last(),
            Some(&RunEvent::Task {
                state: "done".into(),
                title: "Test".into()
            })
        );
        assert!(!got.contains(&RunEvent::Stopped));
    }

    #[test]
    fn a_live_session_takes_requests_asks_and_opens() {
        use crate::protocol::{encode, ev};
        use crate::transport::mem_pair;
        use serde_json::{Value, json};
        use std::cell::RefCell;
        use std::rc::Rc;

        let (transport, mut brain) = mem_pair();
        let (backends, _h) = fakes::backends(None);
        let mut cfg = ClientConfig::new("test");
        cfg.mode = Mode::Drive;
        cfg.drive_consent = true;
        cfg.confirmations = true;
        cfg.owner = Some(("n".repeat(32), "p".into()));
        let mut c = Client::new(cfg, transport, backends);
        let asked = Rc::new(RefCell::new(Vec::new()));
        let opened = Rc::new(RefCell::new(Vec::new()));
        let (a, o) = (asked.clone(), opened.clone());
        let closed = Rc::new(RefCell::new(Vec::new()));
        let shut = closed.clone();
        let polls = Rc::new(RefCell::new(0));
        let p = polls.clone();
        c.set_confirm_hook(ConfirmHook {
            ask: Box::new(move |id, summary| a.borrow_mut().push(format!("{id}: {summary}"))),
            // The user thinks for a few polls (the connection is still read),
            // then says no.
            answer: Box::new(move |_| {
                *p.borrow_mut() += 1;
                (*p.borrow() >= 3).then_some(false)
            }),
            closed: Box::new(move |id| shut.borrow_mut().push(id.to_string())),
        });
        c.set_launcher(Box::new(move |name| {
            o.borrow_mut().push(name.to_string());
            Ok("test-launcher".into())
        }));
        let mut n = 0;
        let mut send = |kind: &str, data: Value| {
            n += 1;
            brain.send_text(encode(kind, Some("s_1"), 0.0, n, &data)).unwrap();
        };
        send(
            ev::SESSION_CREATED,
            json!({"session": "s_1", "brain": "test", "owner_proof": "b"}),
        );
        let created = c.start(Duration::from_secs(1)).unwrap();
        assert_eq!(created.owner_proof.as_deref(), Some("b"));
        send(
            ev::CONFIRM_REQUEST,
            json!({"confirm_id": "k1", "summary": "Send the mail", "countdown_s": 10.0}),
        );
        send(
            ev::COMMANDS,
            json!({"cmds": [{"cmd_id": "c1", "line": "open \"Notepad\""}]}),
        );
        send(
            ev::TASK_UPDATED,
            json!({"task_id": 1, "state": "done", "title": "Open Notepad"}),
        );
        let mut inputs = vec![
            SessionInput::End,
            SessionInput::StopTask,
            SessionInput::AudioEnd,
            SessionInput::Audio(vec![1, -2, 3]),
            SessionInput::Text("open notepad".into()),
        ];
        let mut got = Vec::new();
        let mut calls = 0;
        let inbox: Box<dyn FnMut() -> Option<SessionInput>> = Box::new(move || {
            calls += 1;
            // One input per loop turn, after the brain's messages had time.
            if calls % 4 == 0 { inputs.pop() } else { None }
        });
        assert_eq!(session_loop(&mut c, inbox, &mut |e| got.push(e)), Ok(()));
        assert_eq!(*asked.borrow(), ["k1: Send the mail"]);
        assert_eq!(*closed.borrow(), ["k1"]);
        assert!(*polls.borrow() >= 3);
        assert_eq!(*opened.borrow(), ["Notepad"]);
        assert!(got.contains(&RunEvent::Submitted));
        assert!(got.contains(&RunEvent::Result {
            cmd_id: "c1".into(),
            ok: true,
            error: None
        }));
        // Everything the client sent: messages, and the audio among the frames.
        let mut sent: Vec<Value> = Vec::new();
        let mut audio = Vec::new();
        while let Ok(Some(m)) = brain.recv(Duration::from_millis(10)) {
            match m {
                crate::transport::Incoming::Text(t) => sent.push(serde_json::from_str(&t).unwrap()),
                crate::transport::Incoming::Binary(b) => {
                    let (kind, _, seq, payload) = crate::media::decode(&b).unwrap();
                    if kind == crate::media::MediaKind::AudioIn {
                        audio.push((seq, payload.to_vec()));
                    }
                }
                crate::transport::Incoming::Closed => break,
            }
        }
        assert_eq!(
            audio,
            [(1, vec![1, 0, 0xfe, 0xff, 3, 0])],
            "PCM16 little endian, its own sequence"
        );
        let kinds: Vec<&str> = sent.iter().filter_map(|m| m["type"].as_str()).collect();
        let create = &sent[0]["data"];
        assert_eq!(create["confirmations"], json!(true));
        assert_eq!(create["owner_nonce"], json!("n".repeat(32)));
        assert_eq!(create["owner_proof"], json!("p"));
        let reply = sent.iter().find(|m| m["type"] == ev::CONFIRM_REPLY).unwrap();
        assert_eq!(reply["data"]["approved"], json!(false));
        assert!(kinds.contains(&ev::INPUT_TEXT_APPEND));
        assert!(kinds.contains(&ev::INPUT_NACK), "StopTask tells the brain: {kinds:?}");
        assert!(
            kinds.contains(&ev::INPUT_AUDIO_END),
            "the spoken request ends: {kinds:?}"
        );
        assert_eq!(
            got.iter().filter(|e| **e == RunEvent::Submitted).count(),
            2,
            "typed and spoken"
        );
    }

    #[test]
    fn esc_twice_reports_stopped_once() {
        use crate::protocol::{encode, ev};
        use crate::safety::{UserEvent, UserEventKind};
        use crate::transport::mem_pair;
        use serde_json::json;

        let (transport, mut brain) = mem_pair();
        let (backends, _h) = fakes::backends(None);
        let mut c = Client::new(ClientConfig::new("test"), transport, backends);
        brain
            .send_text(encode(
                ev::SESSION_CREATED,
                Some("s_1"),
                0.0,
                1,
                &json!({"session": "s_1", "brain": "t"}),
            ))
            .unwrap();
        c.start(Duration::from_secs(1)).unwrap();
        let esc = |t| UserEvent {
            kind: UserEventKind::KeyDown { escape: true },
            tag: 0,
            t,
        };
        let mut pending = vec![esc(1.0), esc(1.1)];
        c.set_user_monitor(Box::new(move || std::mem::take(&mut pending)));
        let mut got = Vec::new();
        let outcome = wait_for_task(&mut c, Duration::from_secs(5), Instant::now().elapsed_fn(), &mut |e| {
            got.push(e)
        });
        assert_eq!(outcome, Ok(()));
        assert_eq!(got, [RunEvent::Stopped]);
    }

    trait ElapsedFn {
        fn elapsed_fn(self) -> impl FnMut() -> Duration;
    }

    impl ElapsedFn for Instant {
        fn elapsed_fn(self) -> impl FnMut() -> Duration {
            move || self.elapsed()
        }
    }

    #[test]
    fn dry_run_is_the_default_and_drive_is_refused() {
        let a = parse_args(&s(&["--fake", "--text", "hi"])).unwrap();
        assert_eq!(
            (a.mode, a.fake, a.brain.as_str()),
            (Mode::DryRun, true, DEFAULT_BRAIN_URL)
        );
        assert!(parse_args(&s(&["--text", "  "])).is_err());
        assert!(parse_args(&s(&["--mode", "drive"])).is_err());
        assert!(parse_args(&s(&["--mode"])).is_err());
        assert!(parse_args(&s(&["--bogus"])).is_err());
        assert_eq!(
            parse_args(&s(&["--mode", "background", "--private", "FixtureApp"]))
                .unwrap()
                .private
                .as_deref(),
            Some("FixtureApp")
        );
    }
}
