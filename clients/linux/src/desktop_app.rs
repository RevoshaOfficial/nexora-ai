//! Unified Fedora KDE Plasma 6 native desktop application (`freefall-kde` / `freefall-linux --app`).
//!
//! Combines every macOS Freefall.app capability into a single blazing-fast Linux/KDE runtime:
//! - Auto-supervised local Python brain (`BrainSupervisor`) with KDE Wallet (`ksecretd`) key injection
//! - Native KDE Plasma system tray (`StatusNotifierItem`) + GTK3/WebKit2GTK Control Center
//! - Native Wayland `zwlr_layer_shell_v1` transparent click-through Companion & Draw Overlay
//! - Zero-copy change-gated PipeWire ScreenCast + persistent `restore_token` + fused SIMD JPEG
//! - Sub-millisecond `libei` EIS input (Drive mode with explicit consent) + pipelined AT-SPI (Background)
//! - Native 24 kHz PipeWire microphone Push-to-Talk (`Ctrl+Space`), Stop (`Meta+Esc`),
//!   Live mode realtime voice playback, and on-device / streamed OpenAI TTS!

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use freefall_client_core::privacy::CaptureScope;
use freefall_client_core::protocol::brain::LiveState;
use freefall_client_core::protocol::{BrainEvent, Mode, ev};
use freefall_client_core::safety::ConfirmPolicy;
use freefall_client_core::transport::WsTransport;
use freefall_client_core::{Client, ClientConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::audio_pw::{AudioDevice, MicEvent, MicStreamer, VoicePlayer, list_microphones};
use crate::brain_proc::{BrainLaunchConfig, BrainSupervisor};
use crate::control_window::ControlWindow;
use crate::draw::{DrawAction, DrawShape, DrawStore, parse_draw_line};
use crate::monitor::{ChannelMonitor, Signal};
use crate::overlay::{Overlay, OverlayAction};
use crate::portal_tokens;
use crate::secrets;
use crate::speech::{Speaker, SpeechEngineKind, SpeechSettings};
use crate::tray::{KdeTray, TrayAction, TrayState};
use crate::ui_html::CONTROL_HTML;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub mode: String,
    pub drive_consent: bool,
    pub private_app: String,
    pub provider: String,
    pub decider: String,
    pub stt: String,
    pub stt_language: String,
    pub speech_enabled: bool,
    pub tts_engine: String,
    pub tts_rate: f64,
    pub show_overlay: bool,
    pub brain_port: u16,
    /// PipeWire `node.name` of the selected microphone (empty = system default).
    #[serde(default)]
    pub mic_device: String,
    /// False is "Permissão total": the brain acts without asking first. Deny
    /// rules (sudo, rm -rf, curl | sh in a terminal) and quit/close still apply.
    #[serde(default = "confirmations_default")]
    pub confirmations: bool,
}

fn confirmations_default() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_provider = if detect_codex_ready() {
            "chatgpt:default"
        } else {
            "fake:demo"
        };
        Self {
            mode: "dry-run".into(),
            drive_consent: false,
            private_app: String::new(),
            provider: default_provider.into(),
            decider: "local".into(),
            stt: "whisper:small".into(),
            stt_language: "pt-BR".into(),
            speech_enabled: false,
            tts_engine: "system".into(),
            tts_rate: 0.5,
            show_overlay: true,
            brain_port: 8765,
            mic_device: String::new(),
            confirmations: true,
        }
    }
}

fn detect_codex_ready() -> bool {
    let Ok(out) = std::process::Command::new("codex")
        .args(["login", "status"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .to_lowercase();
    text.contains("logged in") || text.contains("chatgpt")
}

fn default_spec_for_vendor(vendor: &str) -> Option<&'static str> {
    match vendor {
        "chatgpt" => Some("chatgpt:default"),
        "openai" => Some("openai:gpt-6-luna"),
        "gemini" => Some("gemini:gemini-3.1-flash-lite"),
        "anthropic" => Some("anthropic:claude-haiku-5-5"),
        "deepseek" => Some("deepseek:deepseek-flash"),
        "openrouter" => Some("openrouter:google/gemini-3.1-flash-lite"),
        "ollama" => Some("ollama:qwen2.5vl:7b"),
        "fake" => Some("fake:demo"),
        _ => None,
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("freefall").join("kde-app.json"))
}

impl AppSettings {
    pub fn load() -> Self {
        let mut s: Self = config_path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Auto-heal empty or invalid legacy specs so the brain never silently falls back to unconfigured defaults.
        if s.provider.trim().is_empty() {
            s.provider = if detect_codex_ready() {
                "chatgpt:default".into()
            } else {
                "fake:demo".into()
            };
        }
        if s.decider.trim().is_empty() {
            s.decider = "local".into();
        }
        if s.stt.trim().is_empty() || s.stt.trim() == "parakeet" {
            s.stt = "whisper:small".into();
        }
        if s.stt_language.trim().is_empty() {
            s.stt_language = "pt-BR".into();
        }
        s.save();
        s
    }

    pub fn save(&self) {
        let Some(p) = config_path() else { return };
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(p, json);
        }
    }

    fn mode_enum(&self) -> Mode {
        Mode::parse(&self.mode).unwrap_or(Mode::DryRun)
    }

    fn speech_settings(&self) -> SpeechSettings {
        SpeechSettings {
            enabled: self.speech_enabled,
            engine: match self.tts_engine.as_str() {
                "piper" => SpeechEngineKind::Piper,
                "openai" => SpeechEngineKind::Openai,
                _ => SpeechEngineKind::System,
            },
            voice: None,
            language: (self.stt_language != "auto" && !self.stt_language.is_empty())
                .then(|| self.stt_language.clone()),
            rate: self.tts_rate,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct StepView {
    id: String,
    line: String,
    ok: bool,
    via: String,
    clocks: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
struct HistoryItem {
    id: String,
    title: String,
    state: String,
    mode: String,
}

#[derive(Debug, Clone)]
struct PendingConfirm {
    id: String,
    summary: String,
    started: Instant,
    countdown_s: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LiveMode {
    Off,
    Starting,
    On,
    Stopping,
}

impl LiveMode {
    fn stop(&mut self, client: &mut Client<WsTransport>) -> Result<(), String> {
        let result = client.send_live_stop();
        *self = if result.is_ok() { Self::Stopping } else { Self::Off };
        result
    }
}

fn pid_file_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    let dir = base.join("freefall");
    let _ = fs::create_dir_all(&dir);
    Some(dir.join("freefall-kde.pid"))
}

fn replace_previous_instance() {
    let Some(path) = pid_file_path() else { return };
    if let Ok(raw) = fs::read_to_string(&path)
        && let Ok(old_pid) = raw.trim().parse::<u32>()
        && old_pid != std::process::id()
        && PathBuf::from(format!("/proc/{old_pid}")).exists()
    {
        let _ = std::process::Command::new("kill")
            .arg(old_pid.to_string())
            .status();
        std::thread::sleep(Duration::from_millis(180));
    }
    let _ = fs::write(&path, std::process::id().to_string());
}

fn remove_pid_file() {
    if let Some(path) = pid_file_path() {
        let _ = fs::remove_file(path);
    }
}

fn app_log(msg: &str) {
    eprintln!("[freefall-kde] {msg}");
    if let Some(base) = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    {
        let dir = base.join("freefall");
        let _ = fs::create_dir_all(&dir);
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("app.log"))
        {
            use std::io::Write;
            let _ = writeln!(f, "{msg}");
        }
    }
}

pub fn run_kde_app(fake_backends: bool) -> Result<(), String> {
    replace_previous_instance();
    let mut settings = AppSettings::load();
    let codex_ready = detect_codex_ready();
    let mut microphones: Vec<AudioDevice> = list_microphones();
    app_log(&format!(
        "starting freefall-kde mode={} confirmations={} provider={} decider={} stt={} lang={} codex_ready={} mics={}",
        settings.mode,
        settings.confirmations,
        settings.provider,
        settings.decider,
        settings.stt,
        settings.stt_language,
        codex_ready,
        microphones.len()
    ));

    // 1. Start native KDE Tray + Control Center Window + Wayland Layer-Shell Overlay
    let tray = KdeTray::start().ok();
    let window = ControlWindow::start(CONTROL_HTML).ok();
    let overlay = Overlay::start().ok();

    // 2. Start PipeWire audio playback + Speaker (local & streamed OpenAI TTS)
    let voice_player = VoicePlayer::new().ok().map(Arc::new);
    let vp_play = voice_player.clone();
    let vp_flush = voice_player.clone();
    let speaker = Speaker::new(
        settings.speech_settings(),
        secrets::get_key("openai"),
        Arc::new(move |pcm| {
            if let Some(ref vp) = vp_play {
                vp.play(pcm);
            }
        }),
        Arc::new(move || {
            if let Some(ref vp) = vp_flush {
                vp.flush();
            }
        }),
    );

    // 3. Auto-start local Python brain on loopback (injecting KDE Wallet keys)
    let mut brain = start_brain(&settings)?;

    // 4. Shared runtime channels for shortcuts, mic, raw brain events & drawings
    let (shortcut_tx, shortcut_rx) = channel::<Signal>();
    let (raw_ev_tx, raw_ev_rx) = channel::<(String, Value)>();
    let (draw_cmd_tx, draw_cmd_rx) = channel::<(String, Option<freefall_client_core::plan::Mapping>)>();

    let mut mic: Option<MicStreamer> = None;
    let mut listening = false;
    let mut audio_level = 0.0f64;
    let mut live_mode = LiveMode::Off;
    let mut wants_drive = false;

    let mut status_kind = String::new();
    let mut active_task = String::new();
    let mut last_say = String::new();
    let mut backend_info = String::from("PipeWire + Wayland");
    let mut pending_confirm: Option<PendingConfirm> = None;
    let mut steps: Vec<StepView> = Vec::new();
    let mut history: Vec<HistoryItem> = Vec::new();
    let mut draw_store = DrawStore::default();

    let mut client = open_session(
        &brain.ws_url,
        &settings,
        fake_backends,
        shortcut_tx.clone(),
        voice_player.clone(),
        raw_ev_tx.clone(),
        draw_cmd_tx.clone(),
        &mut backend_info,
    );
    let mut frames_sent: u64 = 0;
    let (mut status_text, mut last_error) = match &client {
        Ok(_) => {
            frames_sent = 1;
            app_log(&format!("session connected: {backend_info}"));
            ("Ready".to_string(), None)
        }
        Err(err) => {
            app_log(&format!("session failed: {err}"));
            ("Disconnected".to_string(), Some(err.clone()))
        }
    };

    let mut last_ui_push = Instant::now() - Duration::from_secs(1);
    let mut last_frame_check = Instant::now();
    let mut ui_dirty = true;

    loop {
        let mut should_reconnect = false;
        let mut should_restart_brain = false;

        // A. Handle KDE System Tray clicks
        if let Some(ref t) = tray {
            for act in t.poll_actions() {
                match act {
                    TrayAction::ToggleWindow => {
                        if let Some(ref w) = window {
                            w.toggle();
                        }
                    }
                    TrayAction::ToggleTalk if live_mode == LiveMode::Off => {
                        if let Err(err) = toggle_talk(
                            &mut listening,
                            &mut mic,
                            &settings.mic_device,
                            client.as_mut().ok(),
                            &speaker,
                            &mut audio_level,
                        ) {
                            app_log(&format!("tray mic error: {err}"));
                            last_error = Some(err);
                        } else {
                            last_error = None;
                        }
                        ui_dirty = true;
                    }
                    TrayAction::ToggleTalk => {}
                    TrayAction::Quit => {
                        shutdown_clean(mic, speaker, voice_player, client, brain, overlay, tray);
                    }
                }
            }
        }

        // B. Handle Wayland Overlay clicks (Confirm Allow/Deny, Dismiss Answer)
        if let Some(ref ov) = overlay {
            for act in ov.poll_actions() {
                match act {
                    OverlayAction::Confirm { id, approved } => {
                        if let Ok(c) = client.as_mut() {
                            let _ = c.reply_confirm(&id, approved);
                        }
                        pending_confirm = None;
                        ui_dirty = true;
                    }
                    OverlayAction::DismissAnswer => {
                        last_say.clear();
                        ui_dirty = true;
                    }
                }
            }
        }

        // C. Handle GlobalShortcuts (Meta+Esc Stop, Ctrl+Space Push-to-Talk, Clear Drawings)
        while let Ok(sig) = shortcut_rx.try_recv() {
            match sig {
                Signal::Stop => {
                    speaker.stop();
                    if let Some(ref vp) = voice_player {
                        vp.flush();
                    }
                    stop_mic(&mut mic, &mut listening, &mut audio_level);
                    if live_mode != LiveMode::Off {
                        live_mode = LiveMode::Stopping;
                    }
                    draw_store.items.clear();
                    if let Some(ref ov) = overlay {
                        ov.set_drawings(&[]);
                        ov.set_confirm(false, "", "", 0.0);
                    }
                    if let Ok(c) = client.as_mut() {
                        let _ = c.on_user_event(freefall_client_core::safety::UserEvent {
                            kind: freefall_client_core::safety::UserEventKind::KeyDown { escape: true },
                            tag: 0,
                            t: c.now(),
                        });
                        let _ = c.on_user_event(freefall_client_core::safety::UserEvent {
                            kind: freefall_client_core::safety::UserEventKind::KeyDown { escape: true },
                            tag: 0,
                            t: c.now(),
                        });
                    }
                    status_text = "Stopped".into();
                    status_kind = "stopped".into();
                    ui_dirty = true;
                }
                Signal::TalkStart => {
                    if !listening && live_mode == LiveMode::Off {
                        if let Err(err) = toggle_talk(
                            &mut listening,
                            &mut mic,
                            &settings.mic_device,
                            client.as_mut().ok(),
                            &speaker,
                            &mut audio_level,
                        ) {
                            app_log(&format!("shortcut mic start error: {err}"));
                            last_error = Some(err);
                        } else {
                            last_error = None;
                        }
                        ui_dirty = true;
                    }
                }
                Signal::TalkEnd => {
                    if listening && live_mode == LiveMode::Off {
                        if let Err(err) = toggle_talk(
                            &mut listening,
                            &mut mic,
                            &settings.mic_device,
                            client.as_mut().ok(),
                            &speaker,
                            &mut audio_level,
                        ) {
                            app_log(&format!("shortcut mic stop error: {err}"));
                            last_error = Some(err);
                        }
                        ui_dirty = true;
                    }
                }
                Signal::ClearDrawings => {
                    draw_store.items.clear();
                    if let Some(ref ov) = overlay {
                        ov.set_drawings(&[]);
                    }
                    if let Ok(c) = client.as_mut() {
                        let _ = c.send_draw_event("cleared", None, "user");
                    }
                    ui_dirty = true;
                }
                Signal::User(ue) => {
                    if let Ok(c) = client.as_mut() {
                        let _ = c.on_user_event(ue);
                    }
                }
            }
        }

        // D. Stream PipeWire microphone audio chunks straight to the brain
        while let Some(mev) = mic.as_ref().and_then(MicStreamer::next_event) {
            match mev {
                MicEvent::Chunk(pcm) if listening => {
                    if let Ok(c) = client.as_mut() {
                        let _ = c.send_audio_chunk(&pcm);
                    }
                }
                MicEvent::Level(lvl) if listening => {
                    audio_level = lvl;
                    if let Some(ref ov) = overlay {
                        ov.set_companion(settings.show_overlay, None, listening, audio_level, &status_text, "");
                    }
                    ui_dirty = true;
                }
                MicEvent::Stopped(_) if mic.as_ref().is_some_and(|m| !m.is_running()) => {
                    stop_mic(&mut mic, &mut listening, &mut audio_level);
                    if live_mode == LiveMode::On && let Ok(c) = client.as_mut() {
                        last_error = Some(live_mode.stop(c).err().unwrap_or_else(|| "Microfone desconectado".into()));
                    }
                    ui_dirty = true;
                }
                _ => {}
            }
        }

        // E. Handle Control Center UI messages
        let mut quit_requested = false;
        if let Some(ref w) = window {
            for raw in w.poll_messages() {
                let Ok(msg) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                match msg.get("cmd").and_then(Value::as_str).unwrap_or("") {
                    "ready" => {
                        ui_dirty = true;
                        last_ui_push = Instant::now() - Duration::from_secs(1);
                    }
                    "quit" => {
                        quit_requested = true;
                        break;
                    }
                    "enable_drive" => {
                        settings.drive_consent = true;
                        settings.mode = "drive".into();
                        wants_drive = false;
                        settings.save();
                        should_reconnect = true;
                        ui_dirty = true;
                    }
                    "minimize_to_tray" => {
                        w.hide();
                    }
                    "set_mic" => {
                        let dev = msg.get("device").and_then(Value::as_str).unwrap_or("").trim().to_string();
                        settings.mic_device = dev;
                        settings.save();
                        // Hot-swap active microphone stream immediately if currently open
                        if listening {
                            if let Some(mut old) = mic.take() {
                                old.stop();
                            }
                            let dev_opt = (!settings.mic_device.is_empty()).then_some(settings.mic_device.as_str());
                            mic = match MicStreamer::start(dev_opt) {
                                Ok(stream) => Some(stream),
                                Err(err) => {
                                    last_error = Some(err);
                                    None
                                }
                            };
                            listening = mic.is_some();
                        }
                        ui_dirty = true;
                    }
                    "refresh_mics" => {
                        microphones = list_microphones();
                        ui_dirty = true;
                    }
                    "stop" => {
                        let _ = shortcut_tx.send(Signal::Stop);
                    }
                    "toggle_talk" if live_mode == LiveMode::Off => {
                        if let Err(err) = toggle_talk(
                            &mut listening,
                            &mut mic,
                            &settings.mic_device,
                            client.as_mut().ok(),
                            &speaker,
                            &mut audio_level,
                        ) {
                            app_log(&format!("mic error: {err}"));
                            last_error = Some(err);
                        } else {
                            last_error = None;
                        }
                        ui_dirty = true;
                    }
                    "text" => {
                        if let Some(text) = msg.get("text").and_then(Value::as_str) {
                            app_log(&format!("user text: {text:?}"));
                            if client.is_err() {
                                client = open_session(
                                    &brain.ws_url,
                                    &settings,
                                    fake_backends,
                                    shortcut_tx.clone(),
                                    voice_player.clone(),
                                    raw_ev_tx.clone(),
                                    draw_cmd_tx.clone(),
                                    &mut backend_info,
                                );
                            }
                            match client.as_mut() {
                                Ok(c) => {
                                    match c.capture_once() {
                                        Ok(true) => frames_sent += 1,
                                        Ok(false) => {}
                                        Err(e) => {
                                            app_log(&format!("capture_once before text failed: {e}"));
                                            last_error = Some(format!("Captura de tela: {e}"));
                                        }
                                    }
                                    if let Err(e) = c.send_text(text) {
                                        app_log(&format!("send_text failed: {e}"));
                                        last_error = Some(format!("Erro ao enviar comando: {e}"));
                                    } else {
                                        active_task = text.to_string();
                                        status_text = "Thinking".into();
                                        status_kind = "thinking".into();
                                    }
                                }
                                Err(e) => {
                                    app_log(&format!("text rejected (no session): {e}"));
                                    last_error = Some(format!("Sessão desconectada: {e}"));
                                }
                            }
                            ui_dirty = true;
                        }
                    }
                    "replay" => {
                        if let Some(text) = msg.get("text").and_then(Value::as_str)
                            && let Ok(c) = client.as_mut()
                        {
                            if let Ok(true) = c.capture_once() {
                                frames_sent += 1;
                            }
                            if let Err(e) = c.send_text_with_options(text, true, false) {
                                last_error = Some(e);
                            } else {
                                active_task = text.to_string();
                            }
                            ui_dirty = true;
                        }
                    }
                    "run_demo" => {
                        if let Ok(c) = client.as_mut() {
                            if let Ok(true) = c.capture_once() {
                                frames_sent += 1;
                            }
                            if let Err(e) = c.send_text("show me a dry run") {
                                last_error = Some(e);
                            } else {
                                active_task = "show me a dry run".into();
                            }
                            ui_dirty = true;
                        } else if let Err(ref e) = client {
                            last_error = Some(format!("Sessão desconectada: {e}"));
                            ui_dirty = true;
                        }
                    }
                    "set_mode" => {
                        if let Some(m) = msg.get("mode").and_then(Value::as_str) {
                            if m == "drive" && !settings.drive_consent {
                                wants_drive = true;
                                ui_dirty = true;
                            } else if Mode::parse(m).is_some() {
                                settings.mode = m.to_string();
                                wants_drive = false;
                                settings.save();
                                should_reconnect = true;
                            }
                        }
                    }
                    "toggle_drive_consent" => {
                        settings.drive_consent = !settings.drive_consent;
                        if settings.drive_consent && wants_drive {
                            settings.mode = "drive".into();
                            wants_drive = false;
                        } else if !settings.drive_consent && settings.mode == "drive" {
                            settings.mode = "dry-run".into();
                        }
                        settings.save();
                        should_reconnect = true;
                    }
                    "set_scope" => {
                        let scope = msg.get("scope").and_then(Value::as_str).unwrap_or("screen");
                        let app = msg.get("app").and_then(Value::as_str).unwrap_or("").trim();
                        settings.private_app = if scope == "private" {
                            app.to_string()
                        } else {
                            String::new()
                        };
                        settings.save();
                        should_reconnect = true;
                    }
                    "toggle_live" => {
                        match (live_mode, client.as_mut()) {
                            (LiveMode::Off, Ok(_)) if listening => {
                                last_error = Some("Encerre a gravação antes de ativar o modo Live".into());
                            }
                            (LiveMode::Off, Ok(c)) => match c.send_live_start(Some(settings.speech_enabled)) {
                                Ok(()) => {
                                    live_mode = LiveMode::Starting;
                                    last_error = None;
                                }
                                Err(err) => last_error = Some(err),
                            },
                            (LiveMode::On, Ok(c)) => {
                                stop_mic(&mut mic, &mut listening, &mut audio_level);
                                last_error = live_mode.stop(c).err();
                            }
                            (_, Err(_)) => last_error = Some("Sessão não conectada ao brain".into()),
                            _ => {}
                        }
                        ui_dirty = true;
                    }
                    "toggle_speech" => {
                        settings.speech_enabled = !settings.speech_enabled;
                        settings.save();
                        speaker.update_settings(settings.speech_settings(), secrets::get_key("openai"));
                        ui_dirty = true;
                    }
                    "toggle_confirmations" => {
                        settings.confirmations = !settings.confirmations;
                        settings.save();
                        app_log(&format!(
                            "full access {}",
                            if settings.confirmations {
                                "off: confirmations on"
                            } else {
                                "on: confirmations off"
                            }
                        ));
                        should_reconnect = true;
                        ui_dirty = true;
                    }
                    "toggle_overlay" => {
                        settings.show_overlay = !settings.show_overlay;
                        settings.save();
                        if let Some(ref ov) = overlay {
                            ov.set_companion(settings.show_overlay, None, listening, audio_level, &status_text, "");
                        }
                        ui_dirty = true;
                    }
                    "clear_drawings" => {
                        let _ = shortcut_tx.send(Signal::ClearDrawings);
                    }
                    "confirm_reply" => {
                        let id = msg.get("id").and_then(Value::as_str).unwrap_or("");
                        let approved = msg.get("approved").and_then(Value::as_bool).unwrap_or(false);
                        if !id.is_empty()
                            && let Ok(c) = client.as_mut()
                        {
                            let _ = c.reply_confirm(id, approved);
                        }
                        pending_confirm = None;
                        if let Some(ref ov) = overlay {
                            ov.set_confirm(false, "", "", 0.0);
                        }
                        ui_dirty = true;
                    }
                    "insert_last_answer" => {
                        if !last_say.is_empty()
                            && let Ok(c) = client.as_mut()
                        {
                            let _ = c.send_answer_insert(&last_say);
                        }
                    }
                    "set_provider" => {
                        if let Some(p) = msg.get("provider").and_then(Value::as_str)
                            && !p.trim().is_empty()
                        {
                            settings.provider = p.trim().to_string();
                            settings.save();
                            should_restart_brain = true;
                            ui_dirty = true;
                        }
                    }
                    "save_settings" => {
                        if let Some(v) = msg.get("provider").and_then(Value::as_str)
                            && !v.trim().is_empty()
                        {
                            settings.provider = v.trim().to_string();
                        }
                        if let Some(v) = msg.get("decider").and_then(Value::as_str)
                            && !v.trim().is_empty()
                        {
                            settings.decider = v.trim().to_string();
                        }
                        if let Some(v) = msg.get("stt").and_then(Value::as_str)
                            && !v.trim().is_empty()
                        {
                            settings.stt = v.trim().to_string();
                        }
                        if let Some(v) = msg.get("stt_language").and_then(Value::as_str)
                            && !v.trim().is_empty()
                        {
                            settings.stt_language = v.trim().to_string();
                        }
                        if let Some(v) = msg.get("tts_engine").and_then(Value::as_str)
                            && !v.trim().is_empty()
                        {
                            settings.tts_engine = v.trim().to_string();
                        }
                        settings.save();
                        speaker.update_settings(settings.speech_settings(), secrets::get_key("openai"));
                        should_restart_brain = true;
                    }
                    "save_key" => {
                        if let (Some(vendor), Some(val)) = (
                            msg.get("vendor").and_then(Value::as_str),
                            msg.get("value").and_then(Value::as_str),
                        ) {
                            if let Err(err) = secrets::set_key(vendor, val) {
                                last_error = Some(err);
                            } else {
                                last_error = None;
                                if !val.trim().is_empty()
                                    && settings.provider.starts_with("fake:")
                                    && let Some(spec) = default_spec_for_vendor(vendor)
                                {
                                    settings.provider = spec.to_string();
                                    settings.save();
                                }
                                should_restart_brain = true;
                            }
                            ui_dirty = true;
                        }
                    }
                    "reset_portal_tokens" => {
                        for private in [false, true] {
                            for remote in [false, true] {
                                portal_tokens::clear_token(portal_tokens::token_key(private, remote));
                            }
                        }
                        should_reconnect = true;
                    }
                    "reconnect" => {
                        should_reconnect = true;
                    }
                    _ => {}
                }
            }
        }

        if quit_requested {
            shutdown_clean(mic, speaker, voice_player, client, brain, overlay, tray);
        }

        if should_restart_brain || should_reconnect {
            stop_mic(&mut mic, &mut listening, &mut audio_level);
            live_mode = LiveMode::Off;
        }
        if should_restart_brain {
            app_log(&format!(
                "restarting brain provider={} decider={} stt={} lang={}",
                settings.provider, settings.decider, settings.stt, settings.stt_language
            ));
            drop(client);
            brain.stop();
            match BrainSupervisor::spawn(&BrainLaunchConfig {
                host: "127.0.0.1".into(),
                port: settings.brain_port,
                provider: settings.provider.clone(),
                decider: settings.decider.clone(),
                stt: settings.stt.clone(),
                stt_language: settings.stt_language.clone(),
            }) {
                Ok(b) => {
                    brain = b;
                    last_error = None;
                }
                Err(e) => {
                    app_log(&format!("brain restart failed: {e}"));
                    last_error = Some(e);
                }
            }
            client = open_session(
                &brain.ws_url,
                &settings,
                fake_backends,
                shortcut_tx.clone(),
                voice_player.clone(),
                raw_ev_tx.clone(),
                draw_cmd_tx.clone(),
                &mut backend_info,
            );
            match &client {
                Ok(_) => {
                    status_text = "Ready".into();
                    status_kind.clear();
                    frames_sent = 1;
                    if last_error.as_deref().is_some_and(|e| e.contains("disconnect") || e.contains("portal")) {
                        last_error = None;
                    }
                    app_log(&format!("reconnected after brain restart: {backend_info}"));
                }
                Err(e) => {
                    status_text = "Disconnected".into();
                    last_error = Some(e.clone());
                    app_log(&format!("reconnect failed: {e}"));
                }
            }
            ui_dirty = true;
        } else if should_reconnect {
            app_log(&format!("reconnecting session mode={} private={:?}", settings.mode, settings.private_app));
            drop(client);
            client = open_session(
                &brain.ws_url,
                &settings,
                fake_backends,
                shortcut_tx.clone(),
                voice_player.clone(),
                raw_ev_tx.clone(),
                draw_cmd_tx.clone(),
                &mut backend_info,
            );
            match &client {
                Ok(_) => {
                    status_text = "Ready".into();
                    status_kind.clear();
                    last_error = None;
                    frames_sent = 1;
                    app_log(&format!("session reconnected: {backend_info}"));
                }
                Err(e) => {
                    status_text = "Disconnected".into();
                    last_error = Some(e.clone());
                    app_log(&format!("session reconnect failed: {e}"));
                }
            }
            ui_dirty = true;
        }

        // F. Pump the active brain session (5 ms ultra-responsive event loop!)
        if let Ok(c) = client.as_mut() {
            let _ = c.poll_user();
            // Send changed frames immediately whenever PipeWire delivers screen damage
            if last_frame_check.elapsed() >= Duration::from_millis(16) {
                last_frame_check = Instant::now();
                if let Ok(true) = c.capture_if_changed() {
                    frames_sent += 1;
                }
            }
            match c.pump(Duration::from_millis(8)) {
                Ok(Some(BrainEvent::Say(s))) => {
                    last_say = s.text.clone();
                    speaker.speak(&s.text);
                    if let Some(ref ov) = overlay {
                        ov.set_answer(true, &s.text);
                    }
                    ui_dirty = true;
                }
                Ok(Some(BrainEvent::Label(l))) => {
                    status_text = l.label.clone();
                    status_kind = match l.label.as_str() {
                        "Thinking" => "thinking",
                        "Working" => "working",
                        "Listening" => "listening",
                        "Paused" => "stopped",
                        _ => "",
                    }
                    .to_string();
                    if let Some(ref ov) = overlay {
                        ov.set_companion(
                            settings.show_overlay,
                            None,
                            listening,
                            audio_level,
                            &status_text,
                            l.detail.as_deref().unwrap_or(""),
                        );
                    }
                    if let Some(ref t) = tray {
                        let ts = match status_text.as_str() {
                            "Thinking" => TrayState::Thinking,
                            "Working" => TrayState::Working,
                            "Waiting" => TrayState::Waiting,
                            "Paused" => TrayState::Stopped,
                            _ if listening => TrayState::Listening,
                            _ => TrayState::Idle,
                        };
                        t.set_state(ts, &format!("Mode: {} · {}", settings.mode, backend_info));
                    }
                    ui_dirty = true;
                }
                Ok(Some(BrainEvent::Commands(batch))) => {
                    for cmd in &batch.cmds {
                        if let Some(t) = cmd.target
                            && let Some(ref ov) = overlay
                        {
                            ov.set_companion(
                                settings.show_overlay,
                                Some([t.x, t.y]),
                                listening,
                                audio_level,
                                &status_text,
                                &cmd.line,
                            );
                        }
                    }
                    for r in c.results.iter().skip(steps.len()) {
                        let line = batch
                            .cmds
                            .iter()
                            .find(|x| x.cmd_id == r.cmd_id)
                            .map(|x| x.line.clone())
                            .unwrap_or_else(|| r.cmd_id.clone());
                        let via = r
                            .observed
                            .as_ref()
                            .and_then(|v| v.get("via"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        steps.push(StepView {
                            id: r.cmd_id.clone(),
                            line,
                            ok: r.ok,
                            via,
                            clocks: None,
                        });
                    }
                    ui_dirty = true;
                }
                Ok(Some(BrainEvent::ConfirmRequest(req))) => {
                    let pc = PendingConfirm {
                        id: req.confirm_id.clone(),
                        summary: req.summary.clone(),
                        started: Instant::now(),
                        countdown_s: req.countdown_s.clamp(1.0, 15.0),
                    };
                    if let Some(ref ov) = overlay {
                        ov.set_confirm(true, &pc.id, &pc.summary, 1.0);
                    }
                    pending_confirm = Some(pc);
                    ui_dirty = true;
                }
                Ok(Some(BrainEvent::TaskUpdated(t))) => {
                    active_task = format!("{} ({})", t.title, t.state);
                    let id_str = t.task_id.to_string();
                    if let Some(existing) = history.iter_mut().find(|h| h.id == id_str) {
                        existing.state = t.state.clone();
                        existing.title = t.title.clone();
                    } else {
                        history.insert(
                            0,
                            HistoryItem {
                                id: id_str,
                                title: t.title.clone(),
                                state: t.state.clone(),
                                mode: settings.mode.clone(),
                            },
                        );
                        history.truncate(50);
                    }
                    ui_dirty = true;
                }
                Ok(Some(BrainEvent::Error(e))) => {
                    last_error = Some(format!("{}: {}", e.code, e.message));
                    ui_dirty = true;
                }
                Ok(_) => {}
                Err(err) => {
                    stop_mic(&mut mic, &mut listening, &mut audio_level);
                    live_mode = LiveMode::Off;
                    last_error = Some(err);
                    status_text = "Disconnected".into();
                    client = Err("disconnected".into());
                    ui_dirty = true;
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(25));
        }

        // G. Process raw brain events (Live status and transcripts, Six Clocks reports)
        while let Ok((kind, data)) = raw_ev_rx.try_recv() {
            if kind == ev::LIVE_STATE {
                let Ok(state) = serde_json::from_value::<LiveState>(data) else {
                    continue;
                };
                if state.on && live_mode == LiveMode::Starting {
                    let device = (!settings.mic_device.is_empty()).then_some(settings.mic_device.as_str());
                    match MicStreamer::start(device) {
                        Ok(stream) => {
                            mic = Some(stream);
                            listening = true;
                            live_mode = LiveMode::On;
                        }
                        Err(err) => {
                            last_error = Some(err);
                            if let Ok(c) = client.as_mut() {
                                let _ = live_mode.stop(c);
                            }
                        }
                    }
                } else if !state.on && live_mode != LiveMode::Off {
                    stop_mic(&mut mic, &mut listening, &mut audio_level);
                    live_mode = LiveMode::Off;
                    if let Some(err) = state.error {
                        app_log(&format!("live mode ended: {err}"));
                        last_error = Some(err);
                    }
                }
                ui_dirty = true;
            } else if kind == ev::CLOCK_REPORT
                && let Some(cmd_id) = data.get("cmd_id").and_then(Value::as_str)
            {
                if let Some(st) = steps.iter_mut().rev().find(|s| s.id == cmd_id) {
                    st.clocks = Some(data);
                    ui_dirty = true;
                }
            } else if kind == ev::LIVE_TRANSCRIPT
                && let Some(txt) = data.get("text").and_then(Value::as_str)
            {
                active_task = txt.to_string();
                ui_dirty = true;
            }
        }

        // H. Process draw commands from session -> Wayland Overlay
        let mut draw_changed = false;
        while let Ok((line, mapping)) = draw_cmd_rx.try_recv() {
            if let Ok(act) = parse_draw_line(&line, mapping) {
                if let DrawAction::Add(ref item) = act
                    && item.shape == DrawShape::Answer
                    && let Some(ref txt) = item.text
                {
                    last_say = txt.clone();
                    if let Some(ref ov) = overlay {
                        ov.set_answer(true, txt);
                    }
                    ui_dirty = true;
                    continue;
                }
                if draw_store.apply(act).is_ok() {
                    draw_changed = true;
                }
            }
        }
        if draw_store.tick(Instant::now()) || draw_changed {
            if let Some(ref ov) = overlay {
                ov.set_drawings(&draw_store.items);
            }
        }

        // I. Tick confirmation pill countdown
        if let Some(ref pc) = pending_confirm {
            let elapsed = pc.started.elapsed().as_secs_f64();
            let frac = (1.0 - elapsed / pc.countdown_s).clamp(0.0, 1.0);
            if let Some(ref ov) = overlay {
                ov.set_confirm(true, &pc.id, &pc.summary, frac);
            }
            if elapsed >= pc.countdown_s {
                let id = pc.id.clone();
                if let Ok(c) = client.as_mut() {
                    let _ = c.reply_confirm(&id, false);
                }
                if let Some(ref ov) = overlay {
                    ov.set_confirm(false, "", "", 0.0);
                }
                pending_confirm = None;
                ui_dirty = true;
            }
        }

        // J. Push UI state snapshot (throttled to <= 20 Hz so WebKit stays ultra-snappy)
        if ui_dirty && last_ui_push.elapsed() >= Duration::from_millis(50) {
            ui_dirty = false;
            last_ui_push = Instant::now();
            if let Some(ref w) = window {
                let saved_keys: Vec<&str> = secrets::KEY_VENDORS
                    .iter()
                    .filter(|(v, _)| secrets::get_key(v).is_some())
                    .map(|(v, _)| *v)
                    .collect();
                let state = json!({
                    "connected": client.is_ok(),
                    "status_text": status_text,
                    "status_kind": status_kind,
                    "listening": listening,
                    "audio_level": audio_level,
                    "mode": settings.mode,
                    "drive_consent": settings.drive_consent,
                    "wants_drive": wants_drive,
                    "private_app": settings.private_app,
                    "live": live_mode == LiveMode::On,
                    "live_pending": matches!(live_mode, LiveMode::Starting | LiveMode::Stopping),
                    "speech_enabled": settings.speech_enabled,
                    "show_overlay": settings.show_overlay,
                    "confirmations": settings.confirmations,
                    "backend_info": format!("{backend_info} · frames: {frames_sent}"),
                    "active_task": active_task,
                    "last_say": last_say,
                    "error": last_error,
                    "pending_confirm": pending_confirm.as_ref().map(|p| json!({"id": p.id, "summary": p.summary})),
                    "steps": steps,
                    "history": history,
                    "saved_keys": saved_keys,
                    "codex_ready": codex_ready,
                    "microphones": microphones,
                    "settings": settings,
                });
                w.push_state_json(&state.to_string());
            }
        }
    }
}

fn start_brain(settings: &AppSettings) -> Result<BrainSupervisor, String> {
    BrainSupervisor::ensure_running(&BrainLaunchConfig {
        host: "127.0.0.1".into(),
        port: settings.brain_port,
        provider: settings.provider.clone(),
        decider: settings.decider.clone(),
        stt: settings.stt.clone(),
        stt_language: settings.stt_language.clone(),
    })
}

#[allow(clippy::too_many_arguments)]
fn shutdown_clean(
    mut mic: Option<MicStreamer>,
    speaker: Speaker,
    voice_player: Option<Arc<VoicePlayer>>,
    mut client: Result<Client<WsTransport>, String>,
    mut brain: BrainSupervisor,
    overlay: Option<Overlay>,
    tray: Option<KdeTray>,
) -> ! {
    speaker.stop();
    if let Some(ref vp) = voice_player {
        vp.flush();
    }
    if let Some(mut m) = mic.take() {
        m.stop();
    }
    if let Ok(ref mut c) = client {
        let _ = c.release_input();
    }
    drop(client);
    brain.stop();
    drop(overlay);
    drop(tray);
    remove_pid_file();
    // Guaranteed instant process exit so no GTK/WebKit/portal thread can hang shutdown.
    std::process::exit(0);
}

fn stop_mic(mic: &mut Option<MicStreamer>, listening: &mut bool, audio_level: &mut f64) {
    drop(mic.take());
    *listening = false;
    *audio_level = 0.0;
}

fn toggle_talk(
    listening: &mut bool,
    mic: &mut Option<MicStreamer>,
    mic_device: &str,
    client: Option<&mut Client<WsTransport>>,
    speaker: &Speaker,
    audio_level: &mut f64,
) -> Result<(), String> {
    speaker.stop();
    if *listening {
        *listening = false;
        *audio_level = 0.0;
        if let Some(mut recording) = mic.take() {
            recording.finish();
            let c = client.ok_or("Sessão não conectada ao brain")?;
            // The shortcut can arrive while captured audio is still queued.
            // Send it before the end marker, so it belongs to this utterance.
            while let Some(event) = recording.next_event() {
                if let MicEvent::Chunk(pcm) = event {
                    c.send_audio_chunk(&pcm)?;
                }
            }
            c.send_audio_end()?;
        }
    } else {
        let Some(c) = client else {
            return Err("Sessão não conectada ao brain".into());
        };
        let _ = c.capture_once();
        let dev_opt = (!mic_device.trim().is_empty()).then_some(mic_device.trim());
        let m = MicStreamer::start(dev_opt)?;
        *mic = Some(m);
        *listening = true;
    }
    Ok(())
}

/// `open` in session.create: the brain then plans `open "App"` instead of the
/// Super key app search. Drive launches through `launcher` (Wayland and X11)
/// and Dry-run only plans it. Background and Guide input cannot launch apps,
/// so they leave it out and the model never writes it there.
fn open_capability(mode: Mode) -> Option<&'static str> {
    matches!(mode, Mode::Drive | Mode::DryRun).then_some("open")
}

#[allow(clippy::too_many_arguments)]
fn open_session(
    ws_url: &str,
    settings: &AppSettings,
    fake_backends: bool,
    shortcut_tx: Sender<Signal>,
    voice_player: Option<Arc<VoicePlayer>>,
    raw_ev_tx: Sender<(String, Value)>,
    draw_cmd_tx: Sender<(String, Option<freefall_client_core::plan::Mapping>)>,
    backend_info: &mut String,
) -> Result<Client<WsTransport>, String> {
    let mode = settings.mode_enum();
    let private = (!settings.private_app.trim().is_empty()).then(|| settings.private_app.trim());

    let (backends, target, user_mon) = if fake_backends {
        *backend_info = "Fake Backends (Demo)".into();
        let b = freefall_client_core::fakes::backends(private.map(|_| freefall_client_core::runner::FAKE_TARGET)).0;
        (
            b,
            private.map(|_| freefall_client_core::runner::FAKE_TARGET),
            crate::user_monitor(ChannelMonitor::idle()),
        )
    } else {
        let real = crate::real_backends_with_signals(mode, private, Some(shortcut_tx))?;
        *backend_info = format!("PipeWire + {}", real.backends.input.name());
        // The desktop app always has its own Stop button in the UI & KDE tray, so
        // if GlobalShortcuts wasn't bound by the compositor, keep running with idle monitor.
        let mon = real.monitor.unwrap_or_else(ChannelMonitor::idle);
        (real.backends, real.target, crate::user_monitor(mon))
    };

    let mut cfg = ClientConfig::new(crate::CLIENT_NAME);
    cfg.mode = mode;
    cfg.drive_consent = settings.drive_consent;
    cfg.confirmations = settings.confirmations;
    cfg.confirm = ConfirmPolicy::Deny;
    cfg.defer_confirm = true;
    cfg.extra_capabilities = vec![
        "live".into(),
        "voice.out".into(),
        "draw".into(),
        "routines".into(),
    ];
    cfg.extra_capabilities.extend(open_capability(mode).map(String::from));
    if let (Some(name), Some(binding)) = (private, target) {
        cfg.scope = CaptureScope::Private {
            display: 1,
            binding,
            name: name.to_string(),
        };
    }

    let transport = WsTransport::connect(ws_url, Duration::from_secs(5))?;
    let mut c = Client::new(cfg, transport, backends);
    c.set_user_monitor(user_mon);
    if let Some(vp) = voice_player {
        c.set_voice_handler(Box::new(move |pcm| vp.play(pcm)));
    }
    c.set_raw_event_handler(Box::new(move |kind, data| {
        let _ = raw_ev_tx.send((kind.to_string(), data.clone()));
    }));
    c.set_draw_handler(Box::new(move |cmd, mapping| {
        match parse_draw_line(&cmd.line, mapping)? {
            DrawAction::NotDraw => Ok(false),
            _ => {
                let _ = draw_cmd_tx.send((cmd.line.clone(), mapping));
                Ok(true)
            }
        }
    }));

    c.start(Duration::from_secs(5))?;
    match c.capture_once() {
        Ok(true) => app_log("initial frame captured and sent to brain"),
        Ok(false) => app_log("initial capture skipped (no frame ready yet)"),
        Err(e) => app_log(&format!("initial capture warning: {e}")),
    }
    let _: HashMap<(), ()> = HashMap::new();
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_is_declared_only_where_the_client_can_launch() {
        assert_eq!(open_capability(Mode::Drive), Some("open"));
        assert_eq!(open_capability(Mode::DryRun), Some("open"));
        assert_eq!(open_capability(Mode::Background), None);
        assert_eq!(open_capability(Mode::Guide), None);
    }
}
