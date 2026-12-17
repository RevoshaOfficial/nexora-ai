//! Python, run hidden: the brain in a job object that dies with the app, and
//! the short key and update helpers. No console window ever appears
//! (CREATE_NO_WINDOW). A key reaches a helper on stdin only, never on its
//! command line.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};

use crate::app::brain::PyCommand;

fn command(cmd: &PyCommand, extra_flags: u32) -> Command {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args)
        .envs(cmd.env.iter().map(|(k, v)| (k, v)))
        // The helpers print ASCII JSON; keep Python's own output UTF-8 anyway.
        .env("PYTHONIOENCODING", "utf-8")
        .creation_flags(CREATE_NO_WINDOW.0 | extra_flags)
        .stdin(Stdio::null());
    if let Some(dir) = cmd.program.parent() {
        c.current_dir(dir);
    }
    c
}

/// A job object that kills every process in it when its last handle closes:
/// when the app exits, however it exits, the brain goes with it.
pub struct Job(HANDLE);

// SAFETY: a job handle may be used and closed from any thread.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn new() -> Result<Job, String> {
        // SAFETY: plain Win32 calls on a handle we own.
        unsafe {
            let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).map_err(|e| format!("job object: {e}"))?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(|e| format!("job object limits: {e}"))?;
            Ok(Job(job))
        }
    }

    fn assign(&self, child: &Child) -> Result<(), String> {
        let process = HANDLE(child.as_raw_handle());
        // SAFETY: both handles are open and ours.
        unsafe { AssignProcessToJobObject(self.0, process) }.map_err(|e| format!("job object: {e}"))
    }

    pub fn kill(&self) {
        // SAFETY: our own job handle.
        let _ = unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: closed once; KILL_ON_JOB_CLOSE ends what is still in it.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Resume a process created suspended: every thread of it (there is one).
fn resume(pid: u32) -> Result<(), String> {
    // SAFETY: a snapshot we close, threads opened and closed one by one.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).map_err(|e| format!("snapshot: {e}"))?;
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut resumed = 0;
        let mut more = Thread32First(snap, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == pid
                && let Ok(t) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
            {
                if ResumeThread(t) != u32::MAX {
                    resumed += 1;
                }
                let _ = CloseHandle(t);
            }
            more = Thread32Next(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
        if resumed == 0 {
            return Err("could not start the brain's process".into());
        }
    }
    Ok(())
}

/// The brain: started suspended, put in its job, then resumed, so nothing it
/// starts can escape the job. stdout and stderr go to `log` (started fresh;
/// the last run's log is kept as brain.log.1).
pub struct Brain {
    pub child: Child,
    pub job: Job,
}

impl Brain {
    pub fn start(cmd: &PyCommand, log: &Path) -> Result<Brain, String> {
        if let Some(dir) = log.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("log folder: {e}"))?;
        }
        if log.exists() {
            let _ = std::fs::rename(log, log.with_extension("log.1"));
        }
        let out = File::create(log).map_err(|e| format!("brain log: {e}"))?;
        let err = out.try_clone().map_err(|e| format!("brain log: {e}"))?;
        if !cmd.program.is_file() {
            return Err(format!("the brain's Python is missing: {}", cmd.program.display()));
        }
        let job = Job::new()?;
        let child = command(cmd, CREATE_SUSPENDED.0)
            .env("PYTHONUNBUFFERED", "1")
            .stdout(out)
            .stderr(err)
            .spawn()
            .map_err(|e| format!("could not start the brain: {e}"))?;
        let mut brain = Brain { child, job };
        if let Err(e) = brain.job.assign(&brain.child).and_then(|_| resume(brain.child.id())) {
            let _ = brain.child.kill();
            return Err(e);
        }
        Ok(brain)
    }

    /// Exited already? Its exit code then.
    pub fn exited(&mut self) -> Option<i32> {
        self.child.try_wait().ok().flatten().map(|s| s.code().unwrap_or(-1))
    }

    pub fn stop(mut self) {
        self.job.kill();
        let _ = self.child.wait();
    }
}

/// What a helper printed and its exit code.
pub struct Output {
    pub code: i32,
    pub stdout: String,
}

/// Run a helper hidden, with `stdin` written to it (then closed), for at
/// most `timeout`. stderr is dropped: it could hold a traceback, never shown.
pub fn run(cmd: &PyCommand, stdin: Option<&str>, timeout: Duration) -> Result<Output, String> {
    let mut c = command(cmd, 0);
    c.stdout(Stdio::piped()).stderr(Stdio::null());
    if stdin.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = c
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", cmd.program.display()))?;
    if let Some(text) = stdin
        && let Some(mut pipe) = child.stdin.take()
    {
        let _ = pipe.write_all(text.as_bytes());
        let _ = pipe.write_all(b"\n");
        // Dropped here: the helper sees the end of its input.
    }
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let stdout = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return Ok(Output {
                code: status.code().unwrap_or(-1),
                stdout,
            });
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err("it took too long and was stopped".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Run a helper hidden in its own job (it ends with the app), handing each
/// line it prints to `on_line` as it comes: for a download's progress. Ends
/// with its exit code, or an error once `cancel` is set or after `timeout`.
pub fn stream(
    cmd: &PyCommand,
    cancel: &AtomicBool,
    timeout: Duration,
    mut on_line: impl FnMut(&str),
) -> Result<i32, String> {
    if !cmd.program.is_file() {
        return Err(format!("Python is missing: {}", cmd.program.display()));
    }
    let job = Job::new()?;
    let mut child = command(cmd, CREATE_SUSPENDED.0)
        .env("PYTHONUNBUFFERED", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", cmd.program.display()))?;
    if let Err(e) = job.assign(&child).and_then(|_| resume(child.id())) {
        let _ = child.kill();
        return Err(e);
    }
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => on_line(&line),
            // Its output closed: it ended.
            Err(RecvTimeoutError::Disconnected) => {
                let status = child.wait().map_err(|e| e.to_string())?;
                return Ok(status.code().unwrap_or(-1));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let why = if cancel.load(Ordering::SeqCst) {
            "stopped"
        } else if start.elapsed() > timeout {
            "it took too long and was stopped"
        } else {
            continue;
        };
        job.kill();
        let _ = child.wait();
        return Err(why.into());
    }
}
