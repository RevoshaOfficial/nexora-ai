//! Persistent voice-first Windows session. The OS shell owns audio and input;
//! the shared client core owns protocol, safety, capture, and command execution.

use std::collections::VecDeque;
use std::io::{self, BufRead};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use freefall_client_core::privacy::{CaptureScope, private_display};
use freefall_client_core::protocol::Mode;
use freefall_client_core::session::{Client, ClientConfig};
use freefall_client_core::transport::WsTransport;

use crate::audio::{AudioInput, AudioOutput};
use crate::win;
use freefall_client_core::runner::Args;

const FRAME_INTERVAL: Duration = Duration::from_secs(1);
const PUMP_INTERVAL: Duration = Duration::from_millis(20);
const VOICE_SILENCE_END: Duration = Duration::from_millis(650);
const VOICE_PREROLL_CHUNKS: usize = 10;

fn pcm_rms(pcm: &[u8]) -> f32 {
    let mut sum = 0.0_f64;
    let mut count = 0_u64;
    for sample in pcm.chunks_exact(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]) as f64;
        sum += value * value;
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        (sum / count as f64).sqrt() as f32
    }
}
const ECHO_GUARD_TAIL: Duration = Duration::from_millis(350);

/// Prevent Gemini's speaker output from being re-captured as user speech.
/// This is a half-duplex fallback until a device-level AEC path is available.
#[derive(Default)]
struct EchoGuard {
    last_speaker_audio: Option<Instant>,
}

impl EchoGuard {
    fn should_forward(&mut self, speaker_active: bool) -> bool {
        if speaker_active {
            self.last_speaker_audio = Some(Instant::now());
            return false;
        }
        !self
            .last_speaker_audio
            .is_some_and(|last| last.elapsed() < ECHO_GUARD_TAIL)
    }
}

pub fn run(a: &Args, mut output: impl FnMut(String)) -> Result<(), String> {
    win::init()?;
    let target = a.private.as_deref().map(win::find_target).transpose()?;
    let backends = win::backends(target, a.mode == Mode::Background)?;
    let monitor = win::monitor::Monitor::start()?;

    let mut cfg = ClientConfig::new(super::CLIENT_NAME);
    cfg.mode = a.mode;
    cfg.drive_consent = a.drive_consent;
    if let Some(name) = &a.private {
        let binding = target.ok_or("Private mode could not bind the selected application")?;
        let display = match backends.capture.displays().as_slice() {
            [] => return Err("no display is available for Private mode".into()),
            [only] => only.id,
            displays => private_display(binding, displays, &backends.capture.windows())
                .ok_or_else(|| format!("no visible window of {name:?} on any display"))?,
        };
        cfg.scope = CaptureScope::Private {
            display,
            binding,
            name: name.clone(),
        };
    }

    let transport = WsTransport::connect(&a.brain, Duration::from_secs(5))?;
    let mut client = Client::new(cfg, transport, backends);
    client.set_user_monitor(Box::new(move || monitor.drain()));
    let created = client.start(Duration::from_secs(5))?;
    output(format!("SESSION {} {}", created.session, created.brain));

    let microphone = AudioInput::open()?;
    let audio_sender = client
        .audio_sender()
        .ok_or("the brain transport cannot send microphone audio concurrently")?;
    let speaker = if a.speak && !a.voice_text {
        Some(AudioOutput::open()?)
    } else {
        None
    };
    client.capture_once()?;
    if !a.voice_text {
        client.start_live(None, a.speak)?;
    }

    // Microphone sends run independently of command execution so a spoken
    // interruption is not lost while the UI thread is clicking or typing.
    let mic_muted = Arc::new(AtomicBool::new(false));
    let mic_paused = Arc::new(AtomicBool::new(false));
    let stop_audio = Arc::new(AtomicBool::new(false));
    let (audio_error_tx, audio_error_rx) = mpsc::channel::<String>();
    let thread_muted = Arc::clone(&mic_muted);
    let thread_paused = Arc::clone(&mic_paused);
    let thread_stop = Arc::clone(&stop_audio);
    let playback_monitor = speaker.as_ref().map(AudioOutput::playback_monitor);
    let (voice_events_tx, voice_events_rx) = mpsc::channel::<&'static str>();
    let text_mode = a.voice_text;
    let audio_thread = thread::spawn(move || {
        let mut echo_guard = EchoGuard::default();
        let mut speaking = false;
        let mut last_voice = Instant::now();
        let mut noise_floor = 180.0_f32;
        let mut preroll = VecDeque::<Vec<u8>>::with_capacity(VOICE_PREROLL_CHUNKS);
        while !thread_stop.load(Ordering::Relaxed) {
            match microphone.try_chunk() {
                Ok(Some(chunk)) => {
                    let muted = thread_muted.load(Ordering::Relaxed) || thread_paused.load(Ordering::Relaxed);
                    let speaker_active = playback_monitor
                        .as_ref()
                        .is_some_and(|queue| queue.lock().map(|samples| !samples.is_empty()).unwrap_or(true));
                    let echo_safe = echo_guard.should_forward(speaker_active);
                    if text_mode {
                        if muted {
                            speaking = false;
                            preroll.clear();
                            continue;
                        }
                        let level = pcm_rms(&chunk);
                        let threshold = (noise_floor * 3.0).max(520.0);
                        if level >= threshold {
                            if !speaking {
                                speaking = true;
                                let _ = voice_events_tx.send("started");
                                while let Some(previous) = preroll.pop_front() {
                                    if let Err(error) = audio_sender(previous) {
                                        let _ = audio_error_tx.send(error);
                                        return;
                                    }
                                }
                            }
                            last_voice = Instant::now();
                            if let Err(error) = audio_sender(chunk) {
                                let _ = audio_error_tx.send(error);
                                break;
                            }
                        } else if speaking {
                            if let Err(error) = audio_sender(chunk) {
                                let _ = audio_error_tx.send(error);
                                break;
                            }
                            if last_voice.elapsed() >= VOICE_SILENCE_END {
                                speaking = false;
                                let _ = voice_events_tx.send("ended");
                            }
                        } else {
                            noise_floor = noise_floor * 0.98 + level * 0.02;
                            if preroll.len() == VOICE_PREROLL_CHUNKS {
                                preroll.pop_front();
                            }
                            preroll.push_back(chunk);
                        }
                    } else if echo_safe && !muted {
                        if let Err(error) = audio_sender(chunk) {
                            let _ = audio_error_tx.send(error);
                            break;
                        }
                    }
                }
                Ok(None) => thread::sleep(Duration::from_millis(3)),
                Err(error) => {
                    let _ = audio_error_tx.send(error);
                    break;
                }
            }
        }
    });
    if let Some(text) = &a.text {
        client.send_text(text)?;
    }
    output(format!(
        "LIVE_READY mic=on speaker={} mode={} input={}",
        if a.speak && !a.voice_text { "on" } else { "off" },
        a.mode.as_str(),
        if a.voice_text { "speech-to-text" } else { "gemini-live" }
    ));

    // The floating UI writes control words to stdin; voice itself remains
    // continuously streamed and never depends on a push-to-talk key.
    let (commands_tx, commands_rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if commands_tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut muted = false;
    let mut paused = false;
    let mut last_frame = Instant::now() - FRAME_INTERVAL;
    let mut state_index = 0;
    let mut transcript_index = 0;
    let mut activity_index = 0;
    let mut said_index = 0;
    let mut label_index = 0;
    let mut log_index = 0;
    let mut stopping = false;

    while !stopping {
        while let Ok(command) = commands_rx.try_recv() {
            let raw_command = command.trim();
            let normalized = raw_command.to_ascii_lowercase();
            match normalized.as_str() {
                "mute" | "mic mute" => {
                    muted = true;
                    mic_muted.store(true, Ordering::Relaxed);
                    output("MIC_MUTED".into());
                }
                "unmute" | "mic unmute" => {
                    muted = false;
                    mic_muted.store(false, Ordering::Relaxed);
                    output("MIC_UNMUTED".into());
                }
                "pause" => {
                    if !paused {
                        paused = true;
                        mic_paused.store(true, Ordering::Relaxed);
                        let released = client.cancel_pending();
                        if !a.voice_text {
                            let _ = client.stop_live();
                        }
                        if !released.is_empty() {
                            output(format!("RELEASED {}", released.join(", ")));
                        }
                        if let Some(speaker) = &speaker {
                            speaker.flush();
                        }
                        output("AGENT_PAUSED".into());
                    }
                }
                "resume" => {
                    if paused {
                        paused = false;
                        mic_paused.store(false, Ordering::Relaxed);
                        let context = client
                            .live_transcripts
                            .iter()
                            .rev()
                            .take(12)
                            .rev()
                            .map(|t| {
                                let who = match t.role {
                                    freefall_client_core::protocol::brain::Speaker::User => "User",
                                    freefall_client_core::protocol::brain::Speaker::Agent => "Freefall",
                                };
                                format!("{who}: {}", t.text.replace("\r", " ").replace("\n", " "))
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        if !a.voice_text {
                            client.start_live(None, a.speak)?;
                        }
                        if !context.is_empty() {
                            client.send_text(&format!("Resume from the last verified step. Recent context:\n{context}\nSummarize what remains, then continue."))?;
                        } else {
                            client.send_text("Resume from the last verified step and tell me what remains.")?;
                        }
                        output("AGENT_RESUMED".into());
                    }
                }
                "stop-task" | "cancel-task" => {
                    let released = client.cancel_pending();
                    client.send_text(
                        "Stop the current task immediately. Report completed work and wait for a new instruction.",
                    )?;
                    if !released.is_empty() {
                        output(format!("RELEASED {}", released.join(", ")));
                    }
                    output("TASK_STOP_REQUESTED".into());
                }
                "stop" | "stop-all" | "quit" | "exit" => {
                    stopping = true;
                    break;
                }
                "status" => output(format!(
                    "STATUS mic={} paused={}",
                    if muted { "muted" } else { "on" },
                    paused
                )),
                _ if normalized.starts_with("text:") => {
                    let text = raw_command.get(5..).unwrap_or("").trim();
                    if !text.is_empty() {
                        client.send_text(text)?;
                        output("TEXT_SENT".into());
                    }
                }
                _ => output("CONTROL_ERROR unknown command".into()),
            }
        }
        if stopping {
            break;
        }

        if let Ok(error) = audio_error_rx.try_recv() {
            output(format!("AUDIO_ERROR {error}"));
            break;
        }
        while let Ok(event) = voice_events_rx.try_recv() {
            match event {
                "started" => output("VOICE_CAPTURE_STARTED".into()),
                "ended" => {
                    client.send_audio_end()?;
                    output("VOICE_UTTERANCE_SUBMITTED".into());
                }
                _ => {}
            }
        }
        client.poll_user()?;
        if client.stopped() {
            output("EMERGENCY_STOP escape_twice".into());
            break;
        }

        if !paused && last_frame.elapsed() >= FRAME_INTERVAL {
            client.capture_once()?;
            last_frame = Instant::now();
        }

        if !paused {
            client.pump(PUMP_INTERVAL)?;
        } else {
            thread::sleep(PUMP_INTERVAL);
        }
        if let Some(speaker) = &speaker {
            while let Some(chunk) = client.take_voice_out() {
                speaker.push_pcm24k(&chunk)?;
            }
        } else {
            while client.take_voice_out().is_some() {}
        }

        while state_index < client.live_states.len() {
            let state = &client.live_states[state_index];
            output(format!(
                "LIVE_STATE on={} provider={} error={}",
                state.on,
                state.provider.as_deref().unwrap_or("unknown"),
                state.error.as_deref().unwrap_or("")
            ));
            state_index += 1;
        }
        while transcript_index < client.live_transcripts.len() {
            let transcript = &client.live_transcripts[transcript_index];
            let who = match transcript.role {
                freefall_client_core::protocol::brain::Speaker::User => "USER",
                freefall_client_core::protocol::brain::Speaker::Agent => "ASSISTANT",
            };
            output(format!("{who}: {}", transcript.text.replace(['\r', '\n'], " ")));
            transcript_index += 1;
        }
        while activity_index < client.live_activity.len() {
            let activity = &client.live_activity[activity_index];
            if activity.interrupted == Some(true) {
                if let Some(speaker) = &speaker {
                    speaker.flush();
                }
                output("SPEECH_INTERRUPTED".into());
            }
            activity_index += 1;
        }
        while said_index < client.said.len() {
            output(format!("SAY: {}", client.said[said_index].replace(['\r', '\n'], " ")));
            said_index += 1;
        }
        while label_index < client.labels.len() {
            output(format!("STATE: {}", client.labels[label_index]));
            label_index += 1;
        }
        while log_index < client.log.len() {
            let entry = &client.log[log_index];
            if entry.starts_with("ACTION:") {
                output(entry.clone());
            }
            log_index += 1;
        }
    }

    stop_audio.store(true, Ordering::Relaxed);
    let _ = audio_thread.join();
    if !a.voice_text {
        let _ = client.stop_live();
    }
    if let Some(speaker) = &speaker {
        speaker.flush();
    }
    let released = client.release_input();
    if !released.is_empty() {
        output(format!("RELEASED {}", released.join(", ")));
    }
    output("LIVE_STOPPED".into());
    Ok(())
}

#[cfg(test)]
mod echo_guard_tests {
    use super::*;

    #[test]
    fn speaker_audio_is_never_forwarded_to_the_live_mic_uplink() {
        let mut guard = EchoGuard::default();
        assert!(!guard.should_forward(true));
        assert!(!guard.should_forward(false));
    }

    #[test]
    fn mic_uplink_resumes_after_the_echo_tail() {
        let mut guard = EchoGuard {
            last_speaker_audio: Some(Instant::now() - ECHO_GUARD_TAIL - Duration::from_millis(20)),
        };
        assert!(guard.should_forward(false));
    }
}

#[cfg(test)]
mod voice_text_tests {
    use super::*;

    #[test]
    fn pcm_rms_distinguishes_silence_from_speech() {
        let silence = vec![0_u8; 960];
        let loud: Vec<u8> = (0..480).flat_map(|_| 6000_i16.to_le_bytes()).collect();
        assert_eq!(pcm_rms(&silence), 0.0);
        assert!(pcm_rms(&loud) > 520.0);
    }
}
