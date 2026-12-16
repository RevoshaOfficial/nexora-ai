//! Low-latency native PipeWire audio capture (microphone -> 24 kHz mono PCM16 chunks)
//! and playback (24 kHz mono PCM16 voice out / streamed cloud TTS -> PipeWire speaker).
//!
//! Uses `libpipewire-0.3` directly when the `pipewire` feature is enabled (zero PulseAudio
//! bridge overhead, 20-40 ms latency, exact parity with macOS `Audio.swift`), with a
//! `pw-record` / `pw-play` fallback otherwise.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

/// One PipeWire audio input source (microphone).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevice {
    /// PipeWire `node.name` passed to `TARGET_OBJECT`.
    pub name: String,
    /// Human-readable label shown in the UI.
    pub label: String,
}

/// Enumerate real PipeWire microphones (`Audio/Source`) via `pw-dump`.
/// Excludes speaker `.monitor` streams so only real microphones appear.
pub fn list_microphones() -> Vec<AudioDevice> {
    let Ok(out) = std::process::Command::new("pw-dump")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(items) = serde_json::from_slice::<Vec<serde_json::Value>>(&out.stdout) else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for obj in items {
        let Some(props) = obj.get("info").and_then(|i| i.get("props")) else {
            continue;
        };
        let Some(class) = props.get("media.class").and_then(|v| v.as_str()) else {
            continue;
        };
        if !matches!(class, "Audio/Source" | "Audio/Source/Virtual") {
            continue;
        }
        let Some(name) = props.get("node.name").and_then(|v| v.as_str()) else {
            continue;
        };
        if name.is_empty() || name.ends_with(".monitor") {
            continue;
        }
        let label = props
            .get("node.description")
            .or_else(|| props.get("node.nick"))
            .or_else(|| props.get("device.description"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(name)
            .to_string();
        if !devices.iter().any(|d: &AudioDevice| d.name == name) {
            devices.push(AudioDevice {
                name: name.to_string(),
                label,
            });
        }
    }
    devices.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    devices
}

/// Sample rate matching Freefall wire protocol (`x-media`: PCM16 24 kHz mono).
pub const SAMPLE_RATE: u32 = 24_000;
/// 40 ms chunks = 960 samples = 1920 bytes little-endian PCM16 (exact macOS `PCMChunker` parity).
pub const CHUNK_SAMPLES: usize = 960;
pub const CHUNK_BYTES: usize = CHUNK_SAMPLES * 2;

#[derive(Debug, Clone)]
pub enum MicEvent {
    /// 20-40 ms of 24 kHz mono PCM16 little-endian audio.
    Chunk(Vec<u8>),
    /// Normalized RMS level 0.0..=1.0 (dBFS -50..0 mapped linearly) for overlay rings.
    Level(f64),
    /// Microphone closed or errored.
    Stopped(Option<String>),
}

/// RMS audio level in 0.0..=1.0 (matches macOS `AudioLevel.level`).
pub fn rms_level(pcm16_le: &[u8]) -> f64 {
    let n = pcm16_le.len() / 2;
    if n == 0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for pair in pcm16_le.chunks_exact(2) {
        let s = i16::from_le_bytes([pair[0], pair[1]]) as f64 / 32768.0;
        sum += s * s;
    }
    let r = (sum / n as f64).sqrt();
    if r <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * r.log10();
    ((db + 50.0) / 50.0).clamp(0.0, 1.0)
}

#[cfg(all(target_os = "linux", feature = "pipewire"))]
mod pw_impl {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use pipewire as pw;
    use pw::properties::properties;
    use pw::spa;
    use pw::spa::param::audio::{AudioFormat, AudioInfoRaw};
    use pw::spa::pod::Pod;

    fn audio_format_pod() -> Result<Vec<u8>, String> {
        let mut info = AudioInfoRaw::new();
        info.set_format(AudioFormat::S16LE);
        info.set_rate(SAMPLE_RATE);
        info.set_channels(1);
        let obj = spa::pod::Object {
            type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
            id: spa::param::ParamType::EnumFormat.as_raw(),
            properties: info.into(),
        };
        spa::pod::serialize::PodSerializer::serialize(
            std::io::Cursor::new(Vec::new()),
            &spa::pod::Value::Object(obj),
        )
        .map(|v| v.0.into_inner())
        .map_err(|_| "pipewire: audio format pod".into())
    }

    pub struct MicStreamer {
        running: Arc<AtomicBool>,
        stop_tx: Option<pw::channel::Sender<()>>,
        events: Receiver<MicEvent>,
        worker: Option<JoinHandle<()>>,
    }

    impl MicStreamer {
        pub fn start(target_device: Option<&str>) -> Result<Self, String> {
            let (tx, events) = channel();
            let running = Arc::new(AtomicBool::new(true));
            let running_bg = running.clone();
            let target = target_device
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let (stop_tx, stop_rx) = pw::channel::channel::<()>();
            let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();

            let worker = std::thread::Builder::new()
                .name("freefall-pw-mic".into())
                .spawn(move || {
                    let fail = |msg: String| {
                        running_bg.store(false, Ordering::SeqCst);
                        let _ = ready_tx.send(Err(msg));
                    };
                    pw::init();
                    let mainloop = match pw::main_loop::MainLoopRc::new(None) {
                        Ok(m) => m,
                        Err(e) => return fail(format!("pipewire mic mainloop: {e}")),
                    };
                    let context = match pw::context::ContextRc::new(&mainloop, None) {
                        Ok(c) => c,
                        Err(e) => return fail(format!("pipewire mic context: {e}")),
                    };
                    let core = match context.connect_rc(None) {
                        Ok(c) => c,
                        Err(e) => return fail(format!("pipewire mic connect: {e}")),
                    };
                    let mut props = properties! {
                        *pw::keys::MEDIA_TYPE => "Audio",
                        *pw::keys::MEDIA_CATEGORY => "Capture",
                        *pw::keys::MEDIA_ROLE => "Communication",
                        *pw::keys::NODE_LATENCY => "480/24000",
                    };
                    if let Some(ref dev) = target {
                        props.insert("target.object", dev.as_str());
                    }
                    let stream = match pw::stream::StreamBox::new(&core, "freefall-mic", props) {
                        Ok(s) => s,
                        Err(e) => return fail(format!("pipewire mic stream: {e}")),
                    };

                    let pending: Vec<u8> = Vec::with_capacity(CHUNK_BYTES * 2);
                    let tx_cb = tx.clone();
                    let run_cb = running_bg.clone();
                    let listener = stream
                        .add_local_listener_with_user_data(pending)
                        .process(move |stream, pending| {
                            if !run_cb.load(Ordering::Relaxed) {
                                return;
                            }
                            let Some(mut buffer) = stream.dequeue_buffer() else {
                                return;
                            };
                            let datas = buffer.datas_mut();
                            let Some(d) = datas.first_mut() else { return };
                            let (offset, size) = {
                                let c = d.chunk();
                                (c.offset() as usize, c.size() as usize)
                            };
                            let Some(bytes) = d.data() else { return };
                            let end = offset.saturating_add(size).min(bytes.len());
                            if end <= offset {
                                return;
                            }
                            pending.extend_from_slice(&bytes[offset..end]);
                            while pending.len() >= CHUNK_BYTES {
                                let chunk: Vec<u8> = pending.drain(..CHUNK_BYTES).collect();
                                let lvl = rms_level(&chunk);
                                let _ = tx_cb.send(MicEvent::Level(lvl));
                                if tx_cb.send(MicEvent::Chunk(chunk)).is_err() {
                                    run_cb.store(false, Ordering::SeqCst);
                                    return;
                                }
                            }
                        })
                        .register();
                    let _listener = match listener {
                        Ok(l) => l,
                        Err(e) => return fail(format!("pipewire mic listener: {e}")),
                    };

                    let pod_bytes = match audio_format_pod() {
                        Ok(b) => b,
                        Err(e) => return fail(e),
                    };
                    let Some(pod) = Pod::from_bytes(&pod_bytes) else {
                        return fail("pipewire mic pod".into());
                    };
                    let mut params = [pod];
                    if let Err(e) = stream.connect(
                        spa::utils::Direction::Input,
                        None,
                        pw::stream::StreamFlags::AUTOCONNECT
                            | pw::stream::StreamFlags::MAP_BUFFERS
                            | pw::stream::StreamFlags::RT_PROCESS,
                        &mut params,
                    ) {
                        return fail(format!("pipewire mic connect stream: {e}"));
                    }
                    let quit = mainloop.clone();
                    let _stop = stop_rx.attach(mainloop.loop_(), move |_| quit.quit());
                    let _ = ready_tx.send(Ok(()));
                    mainloop.run();
                    running_bg.store(false, Ordering::SeqCst);
                    let _ = tx.send(MicEvent::Stopped(None));
                })
                .map_err(|e| format!("mic thread: {e}"))?;

            ready_rx.recv().map_err(|_| "pipewire mic thread ended".to_string())??;
            Ok(Self {
                running,
                stop_tx: Some(stop_tx),
                events,
                worker: Some(worker),
            })
        }

        pub fn is_running(&self) -> bool {
            self.running.load(Ordering::Relaxed)
        }

        pub fn next_event(&self) -> Option<MicEvent> {
            self.events.try_recv().ok()
        }

        pub fn finish(&mut self) {
            self.stop();
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }

        pub fn stop(&mut self) {
            self.running.store(false, Ordering::SeqCst);
            if let Some(tx) = self.stop_tx.take() {
                let _ = tx.send(());
            }
        }
    }

    impl Drop for MicStreamer {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// Low-latency 24 kHz mono PCM16 PipeWire audio output sink for Live voice & cloud TTS.
    pub struct VoicePlayer {
        ring: Arc<Mutex<VecDeque<u8>>>,
        stop_tx: Option<pw::channel::Sender<()>>,
    }

    impl VoicePlayer {
        pub fn new() -> Result<Self, String> {
            let ring = Arc::new(Mutex::new(VecDeque::<u8>::with_capacity(SAMPLE_RATE as usize * 4)));
            let ring_cb = ring.clone();
            let (stop_tx, stop_rx) = pw::channel::channel::<()>();
            let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();

            std::thread::Builder::new()
                .name("freefall-pw-voice".into())
                .spawn(move || {
                    let fail = |msg: String| {
                        let _ = ready_tx.send(Err(msg));
                    };
                    pw::init();
                    let mainloop = match pw::main_loop::MainLoopRc::new(None) {
                        Ok(m) => m,
                        Err(e) => return fail(format!("pipewire voice mainloop: {e}")),
                    };
                    let context = match pw::context::ContextRc::new(&mainloop, None) {
                        Ok(c) => c,
                        Err(e) => return fail(format!("pipewire voice context: {e}")),
                    };
                    let core = match context.connect_rc(None) {
                        Ok(c) => c,
                        Err(e) => return fail(format!("pipewire voice connect: {e}")),
                    };
                    let stream = match pw::stream::StreamBox::new(
                        &core,
                        "freefall-voice",
                        properties! {
                            *pw::keys::MEDIA_TYPE => "Audio",
                            *pw::keys::MEDIA_CATEGORY => "Playback",
                            *pw::keys::MEDIA_ROLE => "Communication",
                            *pw::keys::NODE_LATENCY => "480/24000",
                        },
                    ) {
                        Ok(s) => s,
                        Err(e) => return fail(format!("pipewire voice stream: {e}")),
                    };

                    let listener = stream
                        .add_local_listener::<()>()
                        .process(move |stream, _: &mut ()| {
                            let Some(mut buffer) = stream.dequeue_buffer() else {
                                return;
                            };
                            let datas = buffer.datas_mut();
                            let Some(d) = datas.first_mut() else { return };
                            let stride = 2usize; // S16LE mono
                            let Some(slice) = d.data() else { return };
                            let max_bytes = slice.len().min(CHUNK_BYTES * 2);
                            let n_bytes = (max_bytes / stride) * stride;
                            let written = if let Ok(mut q) = ring_cb.try_lock() {
                                let avail = q.len().min(n_bytes);
                                let avail = (avail / stride) * stride;
                                for slot in &mut slice[..avail] {
                                    *slot = q.pop_front().unwrap_or(0);
                                }
                                if avail < n_bytes {
                                    slice[avail..n_bytes].fill(0);
                                }
                                n_bytes
                            } else {
                                slice[..n_bytes].fill(0);
                                n_bytes
                            };
                            let chunk = d.chunk_mut();
                            *chunk.offset_mut() = 0;
                            *chunk.stride_mut() = stride as i32;
                            *chunk.size_mut() = written as u32;
                        })
                        .register();
                    let _listener = match listener {
                        Ok(l) => l,
                        Err(e) => return fail(format!("pipewire voice listener: {e}")),
                    };

                    let pod_bytes = match audio_format_pod() {
                        Ok(b) => b,
                        Err(e) => return fail(e),
                    };
                    let Some(pod) = Pod::from_bytes(&pod_bytes) else {
                        return fail("pipewire voice pod".into());
                    };
                    let mut params = [pod];
                    if let Err(e) = stream.connect(
                        spa::utils::Direction::Output,
                        None,
                        pw::stream::StreamFlags::AUTOCONNECT
                            | pw::stream::StreamFlags::MAP_BUFFERS
                            | pw::stream::StreamFlags::RT_PROCESS,
                        &mut params,
                    ) {
                        return fail(format!("pipewire voice connect stream: {e}"));
                    }
                    let quit = mainloop.clone();
                    let _stop = stop_rx.attach(mainloop.loop_(), move |_| quit.quit());
                    let _ = ready_tx.send(Ok(()));
                    mainloop.run();
                })
                .map_err(|e| format!("voice thread: {e}"))?;

            ready_rx.recv().map_err(|_| "pipewire voice thread ended".to_string())??;
            Ok(Self {
                ring,
                stop_tx: Some(stop_tx),
            })
        }

        pub fn play(&self, pcm24k: &[u8]) {
            if let Ok(mut q) = self.ring.lock() {
                // Cap ring buffer to 10 seconds to prevent unbounded growth.
                const MAX_BUF: usize = SAMPLE_RATE as usize * 2 * 10;
                if q.len() + pcm24k.len() > MAX_BUF {
                    let drop_n = (q.len() + pcm24k.len()).saturating_sub(MAX_BUF).min(q.len());
                    q.drain(..drop_n);
                }
                q.extend(pcm24k);
            }
        }

        /// Instant <1 ms audio flush (when user starts talking or hits Esc).
        pub fn flush(&self) {
            if let Ok(mut q) = self.ring.lock() {
                q.clear();
            }
        }
    }

    impl Drop for VoicePlayer {
        fn drop(&mut self) {
            self.flush();
            if let Some(tx) = self.stop_tx.take() {
                let _ = tx.send(());
            }
        }
    }
}

#[cfg(not(all(target_os = "linux", feature = "pipewire")))]
mod fallback_impl {
    use super::*;
    use std::io::{Read, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::Mutex;

    pub struct MicStreamer {
        running: Arc<AtomicBool>,
        child: Arc<Mutex<Option<Child>>>,
        events: Receiver<MicEvent>,
        worker: Option<JoinHandle<()>>,
    }

    impl MicStreamer {
        pub fn start(target_device: Option<&str>) -> Result<Self, String> {
            let (tx, events) = channel();
            let mut cmd = Command::new("pw-record");
            cmd.args(["--format=s16", "--rate=24000", "--channels=1"]);
            if let Some(dev) = target_device.map(str::trim).filter(|s| !s.is_empty()) {
                cmd.args(["--target", dev]);
            }
            let mut child = cmd
                .arg("-")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("pw-record failed: {e}"))?;
            let mut stdout = child.stdout.take().ok_or("no stdout")?;
            let running = Arc::new(AtomicBool::new(true));
            let running_bg = running.clone();
            let child_box = Arc::new(Mutex::new(Some(child)));
            let child_bg = child_box.clone();
            let worker = std::thread::Builder::new()
                .name("freefall-pw-record".into())
                .spawn(move || {
                    let mut buf = vec![0u8; CHUNK_BYTES];
                    while running_bg.load(Ordering::Relaxed) {
                        match stdout.read_exact(&mut buf) {
                            Ok(()) => {
                                let lvl = rms_level(&buf);
                                let _ = tx.send(MicEvent::Level(lvl));
                                if tx.send(MicEvent::Chunk(buf.clone())).is_err() {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    if let Ok(mut g) = child_bg.lock()
                        && let Some(mut c) = g.take()
                    {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    running_bg.store(false, Ordering::SeqCst);
                    let _ = tx.send(MicEvent::Stopped(None));
                })
                .map_err(|e| format!("mic thread: {e}"))?;
            Ok(Self {
                running,
                child: child_box,
                events,
                worker: Some(worker),
            })
        }

        pub fn is_running(&self) -> bool {
            self.running.load(Ordering::Relaxed)
        }

        pub fn next_event(&self) -> Option<MicEvent> {
            self.events.try_recv().ok()
        }

        pub fn finish(&mut self) {
            self.stop();
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }

        pub fn stop(&mut self) {
            self.running.store(false, Ordering::SeqCst);
            if let Ok(mut g) = self.child.lock()
                && let Some(mut c) = g.take()
            {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    impl Drop for MicStreamer {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub struct VoicePlayer {
        child: Mutex<Option<Child>>,
    }

    impl VoicePlayer {
        pub fn new() -> Result<Self, String> {
            Ok(Self {
                child: Mutex::new(None),
            })
        }

        pub fn play(&self, pcm24k: &[u8]) {
            let Ok(mut g) = self.child.lock() else { return };
            if g.is_none() {
                *g = Command::new("pw-play")
                    .args(["--format=s16", "--rate=24000", "--channels=1", "-"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok();
            }
            if let Some(c) = g.as_mut()
                && let Some(stdin) = c.stdin.as_mut()
                && stdin.write_all(pcm24k).is_err()
            {
                let _ = c.kill();
                *g = None;
            }
        }

        pub fn flush(&self) {
            if let Ok(mut g) = self.child.lock()
                && let Some(mut c) = g.take()
            {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    impl Drop for VoicePlayer {
        fn drop(&mut self) {
            self.flush();
        }
    }
}

#[cfg(all(target_os = "linux", feature = "pipewire"))]
pub use pw_impl::{MicStreamer, VoicePlayer};

#[cfg(not(all(target_os = "linux", feature = "pipewire")))]
pub use fallback_impl::{MicStreamer, VoicePlayer};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rms_level_maps_silence_and_full_scale() {
        let silence = vec![0u8; 1920];
        assert_eq!(rms_level(&silence), 0.0);
        let mut loud = Vec::with_capacity(1920);
        for _ in 0..960 {
            loud.extend_from_slice(&16384i16.to_le_bytes());
        }
        let lvl = rms_level(&loud);
        assert!(lvl > 0.7 && lvl <= 1.0, "expected loud level, got {lvl}");
    }
}
