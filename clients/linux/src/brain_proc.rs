//! Auto-supervisor for the local Python Freefall brain (`freefall serve`).
//!
//! Parity with macOS `BrainProcess.swift`: finds the Python brain runtime, injects
//! API keys stored in KDE Wallet (`ksecretd`) strictly via process environment
//! (never written to disk), starts `freefall serve` on loopback, waits until the
//! WebSocket port is accepting connections, and stops cleanly on drop.

use std::fs::{self, OpenOptions};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::secrets;

#[derive(Debug, Clone)]
pub struct BrainLaunchConfig {
    pub host: String,
    pub port: u16,
    pub provider: String,
    pub decider: String,
    pub stt: String,
    pub stt_language: String,
}

impl Default for BrainLaunchConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8765,
            provider: "chatgpt:default".into(),
            decider: "local".into(),
            stt: "whisper:small".into(),
            stt_language: "pt-BR".into(),
        }
    }
}

pub struct BrainSupervisor {
    child: Option<Child>,
    _stdin_guard: Option<std::process::ChildStdin>,
    pub ws_url: String,
}

fn find_python() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FREEFALL_PYTHON") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        let native_venv = h.join(".local/share/freefall/venv/bin/python");
        if native_venv.is_file() {
            return Some(native_venv);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            let candidate = ancestor.join(".venv/bin/python");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let cwd_venv = PathBuf::from(".venv/bin/python");
    if cwd_venv.is_file() {
        return Some(cwd_venv);
    }
    Some(PathBuf::from("python3"))
}

/// `$XDG_DATA_HOME/freefall` (`~/.local/share/freefall`).
fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("freefall"))
}

fn log_file_path() -> Option<PathBuf> {
    let dir = data_dir()?;
    let _ = fs::create_dir_all(&dir);
    Some(dir.join("brain.log"))
}

/// `serve --runs-dir`: one JSONL log per session (each line the brain ran or
/// refused, and why), so a task that stopped can be read back. Local only;
/// typed text is in it, so the brain creates the dir 0700 and each file 0600.
fn runs_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("runs"))
}

pub fn port_open(host: &str, port: u16) -> bool {
    let addr: SocketAddr = format!("{host}:{port}").parse().unwrap_or_else(|_| {
        SocketAddr::from(([127, 0, 0, 1], port))
    });
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

/// Kill any stale `freefall.cli serve` process holding `port` and wait up to 2 s
/// for the loopback port to close so a fresh brain starts cleanly with the new flags.
fn clear_stale_brain_on_port(host: &str, port: u16) {
    if !port_open(host, port) {
        return;
    }
    let pattern = format!("[f]reefall\\.cli serve.*--port {port}");
    let _ = Command::new("pkill")
        .args(["-f", &pattern])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // Also catch a manually started `freefall serve` on the default port 8765.
    if port == 8765 {
        let _ = Command::new("pkill")
            .args(["-f", "[f]reefall\\.cli serve"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && port_open(host, port) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl BrainSupervisor {
    /// Always start a fresh local Freefall brain with the exact requested settings
    /// (clearing any stale brain still holding the port).
    pub fn ensure_running(cfg: &BrainLaunchConfig) -> Result<Self, String> {
        Self::spawn(cfg)
    }

    pub fn spawn(cfg: &BrainLaunchConfig) -> Result<Self, String> {
        clear_stale_brain_on_port(&cfg.host, cfg.port);
        let ws_url = format!("ws://{}:{}/v1/session", cfg.host, cfg.port);
        let python = find_python().ok_or("no Python environment found for Freefall brain")?;

        let provider = if cfg.provider.trim().is_empty() {
            "chatgpt:default"
        } else {
            cfg.provider.trim()
        };
        let decider = if cfg.decider.trim().is_empty() {
            "local"
        } else {
            cfg.decider.trim()
        };
        let stt = match cfg.stt.trim() {
            "" | "parakeet" => "whisper:small",
            other => other,
        };

        let mut cmd = Command::new(&python);
        cmd.args([
            "-m",
            "freefall.cli",
            "serve",
            "--host",
            &cfg.host,
            "--port",
            &cfg.port.to_string(),
            "--provider",
            provider,
            "--decider",
            decider,
            "--stt",
            stt,
        ]);
        if !cfg.stt_language.trim().is_empty() && cfg.stt_language != "auto" {
            cmd.args(["--stt-language", cfg.stt_language.trim()]);
        }
        if let Some(dir) = runs_dir() {
            cmd.arg("--runs-dir").arg(dir);
        }

        // Inject API keys from KDE Wallet strictly via environment (never touches disk).
        for (env_name, val) in secrets::env_pairs() {
            cmd.env(env_name, val);
        }
        cmd.env("PYTHONUNBUFFERED", "1");
        cmd.env("FREEFALL_EXIT_WITH_APP", "1");

        // Keep stdin open as a pipe so FREEFALL_EXIT_WITH_APP=1 guarantees the brain
        // exits immediately if freefall-kde closes or crashes (zero orphan processes).
        cmd.stdin(Stdio::piped()).stdout(Stdio::null());
        if let Some(log_path) = log_file_path()
            && let Ok(f) = OpenOptions::new().create(true).append(true).open(log_path)
        {
            cmd.stderr(Stdio::from(f));
        } else {
            cmd.stderr(Stdio::inherit());
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to launch brain ({}): {e}", python.display()))?;

        let stdin_guard = child.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if port_open(&cfg.host, cfg.port) {
                return Ok(Self {
                    child: Some(child),
                    _stdin_guard: stdin_guard,
                    ws_url,
                });
            }
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!(
                    "brain exited early with {status} (check ~/.local/share/freefall/brain.log)"
                ));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let _ = child.kill();
        let _ = child.wait();
        Err("brain did not listen on loopback within 12 s".into())
    }

    pub fn stop(&mut self) {
        // Dropping stdin signals FREEFALL_EXIT_WITH_APP=1 first, then kill ensures instant exit.
        self._stdin_guard = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for BrainSupervisor {
    fn drop(&mut self) {
        self.stop();
    }
}
