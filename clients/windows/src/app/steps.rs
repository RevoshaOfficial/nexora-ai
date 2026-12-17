//! A typed task's progress for the page: the runner's events
//! ([`RunEvent`]) become `step`, `say` and `taskEnded` messages.
//!
//! Each command the brain sends is one step: shown "pending" when it arrives
//! (the first one "active"), then "done" or "failed" with its time. A step's
//! time runs from the end of the one before (or the task's start), so the
//! model's planning time counts toward the step it planned.

use freefall_client_core::runner::RunEvent;

use super::bridge::HostMsg;

struct Step {
    cmd_id: String,
    label: String,
    done: bool,
}

pub struct Steps {
    id: u64,
    steps: Vec<Step>,
    last_end_ms: u64,
    stopped: bool,
    errors: Vec<String>,
}

impl Steps {
    pub fn new(id: u64) -> Steps {
        Steps {
            id,
            steps: Vec::new(),
            last_end_ms: 0,
            stopped: false,
            errors: Vec::new(),
        }
    }

    fn step(&self, index: usize, status: &str, ms: Option<u64>) -> HostMsg {
        HostMsg::Step {
            id: self.id,
            index,
            label: self.steps[index].label.clone(),
            status: status.into(),
            ms,
        }
    }

    /// The next step not done yet, which is the one running.
    fn running(&self) -> Option<usize> {
        self.steps.iter().position(|s| !s.done)
    }

    /// The messages for one event; `now_ms` is the time since the task started.
    pub fn on(&mut self, event: &RunEvent, now_ms: u64) -> Vec<HostMsg> {
        let mut out = Vec::new();
        match event {
            RunEvent::Commands(cmds) => {
                let had_running = self.running().is_some();
                for (i, (cmd_id, line)) in cmds.iter().enumerate() {
                    self.steps.push(Step {
                        cmd_id: cmd_id.clone(),
                        label: describe(line),
                        done: false,
                    });
                    let index = self.steps.len() - 1;
                    let status = if i == 0 && !had_running { "active" } else { "pending" };
                    out.push(self.step(index, status, None));
                }
            }
            RunEvent::Result { cmd_id, ok, error } => {
                if let Some(index) = self.steps.iter().position(|s| !s.done && s.cmd_id == *cmd_id) {
                    self.steps[index].done = true;
                    let ms = now_ms.saturating_sub(self.last_end_ms);
                    self.last_end_ms = now_ms;
                    out.push(self.step(index, if *ok { "done" } else { "failed" }, Some(ms)));
                    if !ok && let Some(e) = error {
                        self.errors.push(e.clone());
                    }
                    if let Some(next) = self.running() {
                        out.push(self.step(next, "active", None));
                    }
                }
            }
            RunEvent::Say(text) => out.push(HostMsg::Say {
                id: Some(self.id),
                text: text.clone(),
            }),
            RunEvent::BrainError { message, .. } => self.errors.push(message.clone()),
            RunEvent::Stopped => self.stopped = true,
            _ => {}
        }
        out
    }

    /// The end of the task: steps still open fail (or stop) with it.
    pub fn finish(&mut self, result: &Result<(), String>, now_ms: u64) -> Vec<HostMsg> {
        let (outcome, detail) = match result {
            _ if self.stopped => ("stopped", None),
            Ok(()) => ("done", None),
            Err(e) if e == "task stopped" => ("stopped", self.errors.last().cloned()),
            Err(e) => ("failed", Some(plain_error(e, &self.errors))),
        };
        let mut out = Vec::new();
        let ms = now_ms.saturating_sub(self.last_end_ms);
        let mut first = true;
        for index in 0..self.steps.len() {
            if self.steps[index].done {
                continue;
            }
            self.steps[index].done = true;
            if first && outcome != "done" {
                out.push(self.step(index, "failed", Some(ms)));
                first = false;
            }
        }
        out.push(HostMsg::TaskEnded {
            id: self.id,
            outcome: outcome.into(),
            detail,
        });
        out
    }
}

/// A command line as a step label: its first word capitalised, at most 80
/// characters.
pub fn describe(line: &str) -> String {
    let line = line.trim();
    let mut chars = line.chars();
    let mut out: String = match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    if out.chars().count() > 80 {
        out = out.chars().take(79).collect::<String>() + "…";
    }
    out
}

/// A failed run in words for the page.
fn plain_error(e: &str, brain_errors: &[String]) -> String {
    if e.contains("timed out") {
        return "Freefall ran out of time before the task ended.".into();
    }
    if e.contains("connect") || e.contains("closed the session") {
        return "Freefall lost its connection to the brain.".into();
    }
    match brain_errors.last() {
        Some(b) => b.clone(),
        None => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(msgs: &[HostMsg]) -> Vec<String> {
        msgs.iter()
            .map(|m| match m {
                HostMsg::Step { index, status, ms, .. } => format!("{index}:{status}:{}", ms.unwrap_or(9999)),
                HostMsg::Say { text, .. } => format!("say:{text}"),
                HostMsg::TaskEnded { outcome, detail, .. } => {
                    format!("end:{outcome}:{}", detail.clone().unwrap_or_default())
                }
                _ => "?".into(),
            })
            .collect()
    }

    fn cmds(v: &[(&str, &str)]) -> RunEvent {
        RunEvent::Commands(v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())
    }

    fn result(id: &str, ok: bool) -> RunEvent {
        RunEvent::Result {
            cmd_id: id.into(),
            ok,
            error: (!ok).then(|| "bad_command: nope".into()),
        }
    }

    #[test]
    fn commands_become_steps_with_their_times() {
        let mut s = Steps::new(7);
        assert_eq!(
            kinds(&s.on(&cmds(&[("c1", "click \"Save\""), ("c2", "type \"hi\"")]), 1000)),
            ["0:active:9999", "1:pending:9999"]
        );
        assert_eq!(
            kinds(&s.on(&result("c1", true), 1500)),
            ["0:done:1500", "1:active:9999"]
        );
        assert_eq!(kinds(&s.on(&result("c2", false), 1800)), ["1:failed:300"]);
        assert_eq!(
            kinds(&s.on(&result("c2", true), 1900)),
            Vec::<String>::new(),
            "reported once"
        );
        assert_eq!(kinds(&s.on(&RunEvent::Say("Saved.".into()), 2000)), ["say:Saved."]);
        assert_eq!(kinds(&s.finish(&Ok(()), 2100)), ["end:done:"]);
        assert!(matches!(&s.on(&cmds(&[("c3", "x")]), 0)[0], HostMsg::Step { id: 7, label, .. } if label == "X"));
    }

    #[test]
    fn a_stop_ends_the_task_as_stopped_and_closes_the_running_step() {
        let mut s = Steps::new(1);
        s.on(&cmds(&[("c1", "wait 5000"), ("c2", "click")]), 10);
        s.on(&RunEvent::Stopped, 20);
        assert_eq!(kinds(&s.finish(&Ok(()), 30)), ["0:failed:30", "end:stopped:"]);
    }

    #[test]
    fn a_failure_says_why_in_words() {
        let mut s = Steps::new(1);
        assert_eq!(
            kinds(&s.finish(&Err("timed out before the task ended".into()), 5)),
            ["end:failed:Freefall ran out of time before the task ended."]
        );
        let mut s = Steps::new(2);
        s.on(
            &RunEvent::BrainError {
                code: "provider".into(),
                message: "Your Console credits are used up.".into(),
            },
            1,
        );
        assert_eq!(
            kinds(&s.finish(&Err("task stopped".into()), 2)),
            ["end:stopped:Your Console credits are used up."]
        );
        let mut s = Steps::new(3);
        assert_eq!(
            kinds(&s.finish(&Err("brain closed the session".into()), 2)),
            ["end:failed:Freefall lost its connection to the brain."]
        );
    }

    #[test]
    fn labels_are_short_and_capitalised() {
        assert_eq!(describe("  open \"Notepad\" "), "Open \"Notepad\"");
        assert_eq!(describe(""), "");
        let long = describe(&"a".repeat(200));
        assert_eq!(long.chars().count(), 80);
        assert!(long.ends_with('…'));
    }
}
