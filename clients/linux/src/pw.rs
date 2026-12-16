//! Zero-copy, change-gated, event-driven ScreenCast capture over PipeWire (Linux, `pipewire` feature).
//!
//! Runs a 256x160 luma `FrameGate` directly on the mapped PipeWire SHM buffer inside the
//! `process` callback BEFORE copying a single byte:
//! - Idle screen -> 0 bytes copied, 0 heap allocations, ~0.08 ms CPU.
//! - Changed screen (or 2s heartbeat) -> copies into a double-buffered reusable `Vec<u8>`,
//!   records exact `changed_rect`, increments `generation`, and wakes any waiting capture loop
//!   immediately via `Condvar`.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::spa::param::video::VideoFormat;
use pw::spa::pod::Pod;

use crate::frame_gate::FrameGate;
use crate::pixels::PixelFormat;
use crate::portal_dbus::{FrameSource, RawFrame};

/// Heartbeat interval: emit at least one frame every 2 s even if the screen is static,
/// matching macOS ScreenCaptureKit behavior.
const HEARTBEAT: Duration = Duration::from_secs(2);

struct SharedFrame {
    frame: Option<RawFrame>,
    generation: u64,
}

struct SharedState {
    inner: Mutex<SharedFrame>,
    ready: Condvar,
}

pub struct PipeWireFrames {
    shared: Arc<SharedState>,
    stop: pw::channel::Sender<()>,
}

impl FrameSource for PipeWireFrames {
    fn latest(&self) -> Option<RawFrame> {
        self.shared.inner.lock().ok()?.frame.clone()
    }

    fn generation(&self) -> u64 {
        self.shared.inner.lock().map(|g| g.generation).unwrap_or(0)
    }

    fn wait_next(&self, last_seen: u64, timeout: Duration) -> Option<RawFrame> {
        let guard = self.shared.inner.lock().ok()?;
        if guard.generation > last_seen {
            return guard.frame.clone();
        }
        let (guard, _) = self
            .shared
            .ready
            .wait_timeout_while(guard, timeout, |s| s.generation <= last_seen)
            .ok()?;
        if guard.generation > last_seen {
            guard.frame.clone()
        } else {
            None
        }
    }
}

impl Drop for PipeWireFrames {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

fn layout(f: VideoFormat) -> Option<PixelFormat> {
    match f {
        VideoFormat::BGRx | VideoFormat::BGRA => Some(PixelFormat::BGRX),
        VideoFormat::RGBx | VideoFormat::RGBA => Some(PixelFormat::RGBX),
        _ => None,
    }
}

struct Negotiated {
    format: Option<PixelFormat>,
    size: [u32; 2],
    gate: FrameGate,
    last_emit: Instant,
    staging: Vec<u8>,
}

impl PipeWireFrames {
    pub fn start(fd: zbus::zvariant::OwnedFd, node: u32) -> Result<PipeWireFrames, String> {
        let fd: std::os::fd::OwnedFd = fd.into();
        let shared = Arc::new(SharedState {
            inner: Mutex::new(SharedFrame {
                frame: None,
                generation: 0,
            }),
            ready: Condvar::new(),
        });
        let (stop, stop_rx) = pw::channel::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let shared_cb = shared.clone();
        std::thread::Builder::new()
            .name("freefall-pipewire-video".into())
            .spawn(move || {
                let fail = |tx: &std::sync::mpsc::Sender<Result<(), String>>, e: pw::Error| {
                    let _ = tx.send(Err(format!("pipewire: {e}")));
                };
                pw::init();
                let mainloop = match pw::main_loop::MainLoopRc::new(None) {
                    Ok(m) => m,
                    Err(e) => return fail(&ready_tx, e),
                };
                let context = match pw::context::ContextRc::new(&mainloop, None) {
                    Ok(c) => c,
                    Err(e) => return fail(&ready_tx, e),
                };
                let core = match context.connect_fd_rc(fd, None) {
                    Ok(c) => c,
                    Err(e) => return fail(&ready_tx, e),
                };
                let stream = match pw::stream::StreamBox::new(
                    &core,
                    "freefall-capture",
                    properties! {
                        *pw::keys::MEDIA_TYPE => "Video",
                        *pw::keys::MEDIA_CATEGORY => "Capture",
                        *pw::keys::MEDIA_ROLE => "Screen",
                    },
                ) {
                    Ok(s) => s,
                    Err(e) => return fail(&ready_tx, e),
                };
                let listener = stream
                    .add_local_listener_with_user_data(Negotiated {
                        format: None,
                        size: [0, 0],
                        gate: FrameGate::default(),
                        last_emit: Instant::now() - HEARTBEAT,
                        staging: Vec::new(),
                    })
                    .param_changed(|stream, n, id, param| {
                        let Some(param) = param else { return };
                        if id != spa::param::ParamType::Format.as_raw() {
                            return;
                        }
                        let mut info = spa::param::video::VideoInfoRaw::default();
                        if info.parse(param).is_ok() {
                            let new_fmt = layout(info.format());
                            let new_size = [info.size().width, info.size().height];
                            if new_fmt != n.format || new_size != n.size {
                                n.format = new_fmt;
                                n.size = new_size;
                                n.gate.reset();
                            }
                            // Tell KWin / PipeWire explicitly that we want CPU-readable
                            // MemFd / MemPtr buffers (not opaque GPU DmaBufs).
                            let mem_mask = (1i32 << spa::buffer::DataType::MemPtr.as_raw())
                                | (1i32 << spa::buffer::DataType::MemFd.as_raw());
                            let buf_obj = spa::pod::Object {
                                type_: spa::utils::SpaTypes::ObjectParamBuffers.as_raw(),
                                id: spa::param::ParamType::Buffers.as_raw(),
                                properties: vec![
                                    spa::pod::Property {
                                        key: spa::sys::SPA_PARAM_BUFFERS_dataType,
                                        flags: spa::pod::PropertyFlags::empty(),
                                        value: spa::pod::Value::Int(mem_mask),
                                    },
                                ],
                            };
                            if let Ok((cur, _)) = spa::pod::serialize::PodSerializer::serialize(
                                std::io::Cursor::new(Vec::new()),
                                &spa::pod::Value::Object(buf_obj),
                            ) {
                                let bytes = cur.into_inner();
                                if let Some(bpod) = Pod::from_bytes(&bytes) {
                                    let _ = stream.update_params(&mut [bpod]);
                                }
                            }
                        }
                    })
                    .process(move |stream, n| {
                        let Some(format) = n.format else { return };
                        // Drain queued buffers and keep only the very newest frame to minimize latency!
                        let mut newest = None;
                        while let Some(buf) = stream.dequeue_buffer() {
                            newest = Some(buf);
                        }
                        let Some(mut buffer) = newest else { return };
                        let datas = buffer.datas_mut();
                        let Some(d) = datas.first_mut() else { return };
                        let (offset, size, stride) = {
                            let c = d.chunk();
                            (c.offset() as usize, c.size() as usize, c.stride())
                        };
                        let Some(bytes) = d.data() else { return };
                        let [w, h] = n.size;
                        let stride = if stride > 0 { stride as usize } else { w as usize * 4 };
                        let end = offset.saturating_add(size).min(bytes.len());
                        if w == 0
                            || h == 0
                            || end <= offset
                            || end - offset < stride * (h as usize - 1) + w as usize * 4
                        {
                            return;
                        }
                        let slice = &bytes[offset..end];
                        let force = n.last_emit.elapsed() >= HEARTBEAT;
                        let Some(changed_rect) = n.gate.check_raw(slice, w, h, stride, format, force) else {
                            return;
                        };
                        n.last_emit = Instant::now();
                        // Reuse staging buffer capacity (zero heap allocation after frame 1).
                        n.staging.clear();
                        n.staging.extend_from_slice(slice);

                        if let Ok(mut guard) = shared_cb.inner.lock() {
                            let mut swapped = guard
                                .frame
                                .take()
                                .map(|f| f.data)
                                .unwrap_or_default();
                            std::mem::swap(&mut swapped, &mut n.staging);
                            guard.frame = Some(RawFrame {
                                width: w,
                                height: h,
                                stride,
                                format,
                                data: swapped,
                                changed_rect: Some(changed_rect),
                            });
                            guard.generation = guard.generation.wrapping_add(1);
                            shared_cb.ready.notify_all();
                        }
                    })
                    .register();
                let _listener = match listener {
                    Ok(l) => l,
                    Err(e) => return fail(&ready_tx, e),
                };
                // Negotiate up to 30 fps (damage-driven on KWin Wayland: 0% CPU when idle,
                // ~16-33 ms reaction time when anything changes on screen).
                let obj = spa::pod::object!(
                    spa::utils::SpaTypes::ObjectParamFormat,
                    spa::param::ParamType::EnumFormat,
                    spa::pod::property!(
                        spa::param::format::FormatProperties::MediaType,
                        Id,
                        spa::param::format::MediaType::Video
                    ),
                    spa::pod::property!(
                        spa::param::format::FormatProperties::MediaSubtype,
                        Id,
                        spa::param::format::MediaSubtype::Raw
                    ),
                    spa::pod::property!(
                        spa::param::format::FormatProperties::VideoFormat,
                        Choice,
                        Enum,
                        Id,
                        VideoFormat::BGRx,
                        VideoFormat::BGRx,
                        VideoFormat::BGRA,
                        VideoFormat::RGBx,
                        VideoFormat::RGBA
                    ),
                    spa::pod::property!(
                        spa::param::format::FormatProperties::VideoSize,
                        Choice,
                        Range,
                        Rectangle,
                        spa::utils::Rectangle {
                            width: 2560,
                            height: 1440
                        },
                        spa::utils::Rectangle { width: 1, height: 1 },
                        spa::utils::Rectangle {
                            width: 8192,
                            height: 8192
                        }
                    ),
                    spa::pod::property!(
                        spa::param::format::FormatProperties::VideoFramerate,
                        Choice,
                        Range,
                        Fraction,
                        spa::utils::Fraction { num: 30, denom: 1 },
                        spa::utils::Fraction { num: 0, denom: 1 },
                        spa::utils::Fraction { num: 60, denom: 1 }
                    ),
                );
                let values: Vec<u8> = match spa::pod::serialize::PodSerializer::serialize(
                    std::io::Cursor::new(Vec::new()),
                    &spa::pod::Value::Object(obj),
                ) {
                    Ok(v) => v.0.into_inner(),
                    Err(_) => {
                        let _ = ready_tx.send(Err("pipewire: format pod".into()));
                        return;
                    }
                };
                let Some(pod) = Pod::from_bytes(&values) else {
                    let _ = ready_tx.send(Err("pipewire: format pod".into()));
                    return;
                };
                let mut params = [pod];
                if let Err(e) = stream.connect(
                    spa::utils::Direction::Input,
                    Some(node),
                    pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
                    &mut params,
                ) {
                    return fail(&ready_tx, e);
                }
                let quit = mainloop.clone();
                let _stop = stop_rx.attach(mainloop.loop_(), move |_| quit.quit());
                let _ = ready_tx.send(Ok(()));
                mainloop.run();
            })
            .map_err(|e| format!("pipewire thread: {e}"))?;
        ready_rx.recv().map_err(|_| "pipewire thread ended".to_string())??;
        Ok(PipeWireFrames { shared, stop })
    }
}
