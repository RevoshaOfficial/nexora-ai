//! Spoken replies:
//! - On-device local TTS via `spd-say` (Speech Dispatcher) / `espeak-ng` (no key, no network)
//! - On-device Piper TTS with the Brazilian Portuguese Faber voice
//! - Optional streamed OpenAI Cloud TTS (`gpt-4o-mini-tts`, PCM16 24 kHz mono) that starts
//!   playing on the first 100 ms chunk over PipeWire and falls back to on-device voice on error
//! - Instant `stop()` kills active audio immediately when the user presses Push-to-Talk or Esc.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use serde::{Deserialize, Serialize};

pub type PcmCallback = Arc<dyn Fn(&[u8]) + Send + Sync>;
pub type FlushCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SpeechEngineKind {
    #[default]
    System,
    Piper,
    Openai,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechSettings {
    pub enabled: bool,
    pub engine: SpeechEngineKind,
    pub voice: Option<String>,
    pub language: Option<String>,
    /// 0.0..=1.0, 0.5 is normal speed.
    pub rate: f64,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            engine: SpeechEngineKind::System,
            voice: None,
            language: None,
            rate: 0.5,
        }
    }
}

struct SpeechState {
    queue: VecDeque<String>,
    active_children: Vec<Child>,
    settings: SpeechSettings,
    openai_key: Option<String>,
    shutdown: bool,
}

/// Non-blocking queued speech player with sub-millisecond `stop()`.
pub struct Speaker {
    state: Arc<(Mutex<SpeechState>, Condvar)>,
    generation: Arc<AtomicU64>,
    flush_sink: FlushCallback,
}

impl Speaker {
    pub fn new(
        settings: SpeechSettings,
        openai_key: Option<String>,
        play_pcm: PcmCallback,
        flush_sink: FlushCallback,
    ) -> Self {
        let state = Arc::new((
            Mutex::new(SpeechState {
                queue: VecDeque::new(),
                active_children: Vec::new(),
                settings,
                openai_key,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let generation = Arc::new(AtomicU64::new(0));
        let state_bg = state.clone();
        let gen_bg = generation.clone();
        let _ = std::thread::Builder::new()
            .name("freefall-speech".into())
            .spawn(move || worker_loop(state_bg, gen_bg, play_pcm));
        Self {
            state,
            generation,
            flush_sink,
        }
    }

    pub fn update_settings(&self, settings: SpeechSettings, openai_key: Option<String>) {
        self.stop();
        if let Ok(mut guard) = self.state.0.lock() {
            guard.settings = settings;
            guard.openai_key = openai_key;
        }
    }

    pub fn speak(&self, text: &str) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.state.0.lock() {
            if !guard.settings.enabled {
                return;
            }
            guard.queue.push_back(t.chars().take(4000).collect());
            self.state.1.notify_one();
        }
    }

    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.state.0.lock() {
            guard.queue.clear();
            stop_children(&mut guard.active_children);
        }
        (self.flush_sink)();
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.stop();
        if let Ok(mut guard) = self.state.0.lock() {
            guard.shutdown = true;
            self.state.1.notify_all();
        }
    }
}

fn worker_loop(state: Arc<(Mutex<SpeechState>, Condvar)>, generation: Arc<AtomicU64>, play_pcm: PcmCallback) {
    loop {
        let (text, settings, key, epoch) = {
            let Ok(mut guard) = state.0.lock() else { return };
            while guard.queue.is_empty() && !guard.shutdown {
                guard = match state.1.wait(guard) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if guard.shutdown {
                return;
            }
            let Some(line) = guard.queue.pop_front() else {
                continue;
            };
            (
                line,
                guard.settings.clone(),
                guard.openai_key.clone(),
                generation.load(Ordering::SeqCst),
            )
        };

        if !settings.enabled || generation.load(Ordering::SeqCst) != epoch {
            continue;
        }

        if settings.engine == SpeechEngineKind::Piper {
            if let Err(err) = speak_piper(&text, &settings, &state, &generation, epoch)
                && generation.load(Ordering::SeqCst) == epoch
            {
                eprintln!("freefall: Faber: {err}");
            }
            continue;
        }
        if settings.engine == SpeechEngineKind::Openai
            && let Some(ref k) = key
            && !k.trim().is_empty()
            && stream_openai_tts(&text, &settings, k, &state, &generation, epoch, &play_pcm)
        {
            continue;
        }
        speak_local(&text, &settings, &state, &generation, epoch);
    }
}

fn stop_children(children: &mut Vec<Child>) {
    for child in children.iter_mut() {
        let _ = child.kill();
    }
    for mut child in children.drain(..) {
        let _ = child.wait();
    }
}

fn track_children(
    state: &Arc<(Mutex<SpeechState>, Condvar)>,
    generation: &AtomicU64,
    epoch: u64,
    mut children: Vec<Child>,
) -> bool {
    if let Ok(mut guard) = state.0.lock()
        && generation.load(Ordering::SeqCst) == epoch
    {
        guard.active_children.append(&mut children);
        return true;
    }
    stop_children(&mut children);
    false
}

fn wait_for_children(state: &Arc<(Mutex<SpeechState>, Condvar)>, generation: &AtomicU64, epoch: u64) -> bool {
    let mut succeeded = true;
    while generation.load(Ordering::SeqCst) == epoch {
        let Ok(mut guard) = state.0.lock() else { return false };
        guard.active_children.retain_mut(|child| match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                succeeded &= status.success();
                false
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                succeeded = false;
                false
            }
        });
        if guard.active_children.is_empty() {
            return succeeded;
        }
        drop(guard);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

fn speak_piper(
    text: &str,
    settings: &SpeechSettings,
    state: &Arc<(Mutex<SpeechState>, Condvar)>,
    generation: &AtomicU64,
    epoch: u64,
) -> Result<(), String> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .ok_or("data directory unavailable")?;
    let tts_dir = data_home.join("freefall/tts");
    let model = tts_dir.join("pt_BR-faber-medium.onnx");
    if !model.is_file() || !model.with_extension("onnx.json").is_file() {
        return Err(format!("Faber model or configuration missing in {}", tts_dir.display()));
    }
    let local_piper = tts_dir.join("piper");
    let executable = if local_piper.is_file() { local_piper } else { PathBuf::from("piper") };
    let length_scale = 2.0_f64.powf(1.0 - 2.0 * settings.rate.clamp(0.0, 1.0));
    let mut synthesis = Command::new(&executable)
        .arg("--model")
        .arg(&model)
        .args(["--output-raw", "--length-scale", &format!("{length_scale:.2}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| format!("could not start Piper: {err}"))?;
    let mut input = synthesis.stdin.take().expect("Piper stdin is piped");
    let audio = synthesis.stdout.take().expect("Piper stdout is piped");
    let playback = Command::new("pw-play")
        .args(["--raw", "--rate", "22050", "--channels", "1", "--format", "s16", "--media-role", "Communication", "-"])
        .stdin(audio)
        .stdout(Stdio::null())
        .spawn();
    let playback = match playback {
        Ok(playback) => playback,
        Err(err) => {
            let _ = synthesis.kill();
            let _ = synthesis.wait();
            return Err(format!("could not start PipeWire playback: {err}"));
        }
    };
    if !track_children(state, generation, epoch, vec![synthesis, playback]) {
        return Ok(());
    }

    let sent = writeln!(input, "{text}");
    drop(input);
    let completed = wait_for_children(state, generation, epoch);
    sent.map_err(|err| format!("could not send text to Piper: {err}"))?;
    completed.then_some(()).ok_or_else(|| "Piper or PipeWire playback stopped before finishing".into())
}

fn stream_openai_tts(
    text: &str,
    settings: &SpeechSettings,
    key: &str,
    state: &Arc<(Mutex<SpeechState>, Condvar)>,
    generation: &Arc<AtomicU64>,
    epoch: u64,
    play_pcm: &PcmCallback,
) -> bool {
    let voice = settings.voice.as_deref().unwrap_or("alloy");
    let speed = 2.0f64.powf((settings.rate.clamp(0.0, 1.0) - 0.5) * 2.0);
    let body = serde_json::json!({
        "model": "gpt-4o-mini-tts",
        "input": text,
        "voice": voice,
        "response_format": "pcm",
        "speed": (speed * 100.0).round() / 100.0,
    })
    .to_string();

    let Ok(mut child) = Command::new("curl")
        .args([
            "-sS",
            "-N",
            "--fail",
            "--max-time",
            "20",
            "-H",
            &format!("Authorization: Bearer {}", key.trim()),
            "-H",
            "Content-Type: application/json",
            "-d",
            &body,
            "https://api.openai.com/v1/audio/speech",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return false;
    };
    if !track_children(state, generation, epoch, vec![child]) {
        return false;
    }

    let mut played = false;
    let mut buf = [0u8; 4800]; // 100 ms of 24 kHz PCM16
    let mut pending = Vec::with_capacity(9600);
    while generation.load(Ordering::SeqCst) == epoch {
        match stdout.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                pending.extend_from_slice(&buf[..n]);
                let even = pending.len() - (pending.len() % 2);
                if even >= 2400 {
                    play_pcm(&pending[..even]);
                    pending.drain(..even);
                    played = true;
                }
            }
            Err(_) => break,
        }
    }
    if generation.load(Ordering::SeqCst) == epoch && pending.len() >= 2 {
        let even = pending.len() - (pending.len() % 2);
        play_pcm(&pending[..even]);
        played = true;
    }

    if let Ok(mut guard) = state.0.lock()
        && let Some(mut c) = guard.active_children.pop()
    {
        let _ = c.wait();
    }
    played
}

fn speak_local(
    text: &str,
    settings: &SpeechSettings,
    state: &Arc<(Mutex<SpeechState>, Condvar)>,
    generation: &Arc<AtomicU64>,
    epoch: u64,
) {
    if generation.load(Ordering::SeqCst) != epoch {
        return;
    }
    // Map rate 0.0..1.0 -> espeak-ng words-per-minute (110..260, 175 normal)
    let wpm = (110.0 + settings.rate.clamp(0.0, 1.0) * 150.0).round() as i32;
    let spd_rate = ((settings.rate.clamp(0.0, 1.0) - 0.5) * 160.0).round() as i32;

    let child = {
        let mut cmd = Command::new("espeak-ng");
        cmd.arg("-s").arg(wpm.to_string());
        if let Some(ref lang) = settings.language
            && !lang.trim().is_empty()
        {
            cmd.arg("-v").arg(lang.to_lowercase());
        } else if let Some(ref voice) = settings.voice
            && !voice.trim().is_empty()
        {
            cmd.arg("-v").arg(voice);
        }
        cmd.arg("--").arg(text);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    }
    .or_else(|_| {
        let mut cmd = Command::new("spd-say");
        cmd.arg("-w").arg("-r").arg(spd_rate.to_string());
        if let Some(ref lang) = settings.language
            && !lang.trim().is_empty()
        {
            cmd.arg("-l").arg(lang);
        }
        cmd.arg("--").arg(text);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    });

    let Ok(child) = child else { return };
    if track_children(state, generation, epoch, vec![child]) {
        wait_for_children(state, generation, epoch);
    }
}
