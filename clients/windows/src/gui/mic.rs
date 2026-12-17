//! The microphone, through WASAPI (shared mode, the default capture device):
//! PCM16 24 kHz mono for the voice detector. Opened when a live session
//! starts with voice, closed when it ends or is muted; nothing is recorded to
//! disk. With no microphone, `open` says so and the session is typed.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eConsole,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};

use crate::app::vad::{RATE, Resample};

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 2;
/// 0x80070490: Windows has no capture device.
const E_NOTFOUND: i32 = 0x8007_0490_u32 as i32;
/// 100 ns units.
const BUFFER_HNS: i64 = 2_000_000; // 200 ms

#[derive(Debug, Clone, PartialEq)]
pub enum MicError {
    /// No microphone is connected or enabled.
    NoDevice,
    /// There is one, but it could not be opened (in use, blocked in Privacy).
    Failed(String),
}

impl MicError {
    /// For the user.
    pub fn text(&self) -> String {
        match self {
            MicError::NoDevice => "No microphone found. Type your request: click the drop.".into(),
            MicError::Failed(e) => format!(
                "The microphone could not be opened ({e}). Check Settings > Privacy > Microphone, or type: click the drop."
            ),
        }
    }
}

/// An open microphone. Dropping it stops the capture.
pub struct Mic {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// How the capture's samples become 24 kHz mono PCM16.
enum Convert {
    /// Windows converts (AUTOCONVERTPCM): already what the brain takes.
    Native,
    F32(Resample),
    I16(Resample),
}

/// Open the default microphone; `on_pcm` gets 24 kHz mono PCM16 on the
/// capture thread, about every 10 ms.
pub fn open(mut on_pcm: impl FnMut(&[i16]) + Send + 'static) -> Result<Mic, MicError> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel();
    let stop2 = stop.clone();
    let thread = std::thread::Builder::new()
        .name("freefall-mic".into())
        .spawn(move || {
            // SAFETY: COM on this thread, released before it ends.
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            match start() {
                Ok((client, capture, convert, block)) => {
                    let _ = ready_tx.send(Ok(()));
                    run(&client, &capture, convert, block, &stop2, &mut on_pcm);
                    // SAFETY: the client we started.
                    let _ = unsafe { client.Stop() };
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
            if com {
                // SAFETY: pairs with CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
        })
        .map_err(|e| MicError::Failed(e.to_string()))?;
    match ready_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => Ok(Mic {
            stop,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            Err(MicError::Failed("it did not answer".into()))
        }
    }
}

fn failed(what: &str) -> impl Fn(windows::core::Error) -> MicError + '_ {
    move |e| {
        if e.code().0 == E_NOTFOUND {
            MicError::NoDevice
        } else {
            MicError::Failed(format!("{what}: {}", e.message()))
        }
    }
}

/// The started client, its capture service, the conversion, and the bytes
/// per frame (all channels) of the capture format.
type Started = (IAudioClient, IAudioCaptureClient, Convert, usize);

fn start() -> Result<Started, MicError> {
    // SAFETY: COM calls with valid arguments; the mix format is freed below.
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(failed("audio devices"))?;
        let device = devices
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .map_err(failed("default microphone"))?;
        // First choice: Windows hands us 24 kHz mono PCM16 itself.
        let want = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(failed("microphone"))?;
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let (client, convert, block) =
            match client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER_HNS, 0, &want, None) {
                Ok(()) => (client, Convert::Native, 2usize),
                Err(_) => {
                    // Then: the device's own format, converted here.
                    let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(failed("microphone"))?;
                    let mix = client.GetMixFormat().map_err(failed("microphone format"))?;
                    // WAVEFORMATEX is packed: its fields are copied out, never borrowed.
                    let f = *mix;
                    let (format_tag, extra) = (f.wFormatTag, f.cbSize);
                    let (channels, rate, bits, align) =
                        (f.nChannels, f.nSamplesPerSec, f.wBitsPerSample, f.nBlockAlign);
                    let tag = if format_tag == WAVE_FORMAT_EXTENSIBLE && extra >= 22 {
                        // WAVEFORMATEXTENSIBLE: SubFormat's first field is the format tag.
                        (mix as *const u8).add(24).cast::<u32>().read_unaligned() as u16
                    } else {
                        format_tag
                    };
                    let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, BUFFER_HNS, 0, mix, None);
                    CoTaskMemFree(Some(mix as *const _));
                    init.map_err(failed("microphone"))?;
                    let channels = channels.max(1) as usize;
                    let convert = match (tag, bits) {
                        (WAVE_FORMAT_IEEE_FLOAT, 32) => Convert::F32(Resample::new(rate, channels)),
                        (WAVE_FORMAT_PCM, 16) => Convert::I16(Resample::new(rate, channels)),
                        _ => {
                            return Err(MicError::Failed(format!(
                                "format {tag} with {bits} bits is not supported"
                            )));
                        }
                    };
                    (client, convert, align.max(1) as usize)
                }
            };
        let capture: IAudioCaptureClient = client.GetService().map_err(failed("microphone"))?;
        client.Start().map_err(failed("microphone"))?;
        Ok((client, capture, convert, block))
    }
}

fn run(
    _client: &IAudioClient,
    capture: &IAudioCaptureClient,
    mut convert: Convert,
    block: usize,
    stop: &AtomicBool,
    on_pcm: &mut dyn FnMut(&[i16]),
) {
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(10));
        loop {
            // SAFETY: the capture client we started; each buffer is
            // released before the next is read.
            let packet = unsafe { capture.GetNextPacketSize() }.unwrap_or(0);
            if packet == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            // SAFETY: as above; `data` is valid for frames * block bytes.
            if unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) }.is_err() {
                return; // the device went away: the session goes on typed
            }
            let bytes = frames as usize * block;
            // Silence (or a muted device): zeros of the same length.
            let zeros = vec![0u8; bytes];
            let raw: &[u8] = if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT != 0 {
                &zeros
            } else {
                // SAFETY: WASAPI's buffer of `bytes` bytes, until ReleaseBuffer.
                unsafe { std::slice::from_raw_parts(data, bytes) }
            };
            let pcm: Vec<i16> = match &mut convert {
                Convert::Native => raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect(),
                Convert::F32(r) => {
                    let f: Vec<f32> = raw
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect();
                    r.f32(&f)
                }
                Convert::I16(r) => {
                    let s: Vec<i16> = raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                    r.i16(&s)
                }
            };
            // SAFETY: releases the buffer read above.
            let _ = unsafe { capture.ReleaseBuffer(frames) };
            if !pcm.is_empty() {
                on_pcm(&pcm);
            }
        }
    }
}
