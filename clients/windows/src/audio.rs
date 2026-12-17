//! Continuous Windows microphone capture and streamed PCM playback for Gemini Live.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

pub const LIVE_RATE: u32 = 24_000;
const INPUT_CHUNK_SAMPLES: usize = 480; // 20 ms at 24 kHz.
const INPUT_QUEUE_CHUNKS: usize = 32;
const OUTPUT_QUEUE_SECONDS: usize = 5;

pub struct AudioInput {
    _stream: cpal::Stream,
    receiver: Receiver<Vec<u8>>,
}

impl AudioInput {
    pub fn open() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or("no Windows microphone input device is available")?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("cannot open microphone configuration: {e}"))?;
        let config = supported.config();
        let (sender, receiver) = mpsc::sync_channel(INPUT_QUEUE_CHUNKS);
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => input_stream::<f32>(&device, &config, sender)?,
            cpal::SampleFormat::F64 => input_stream::<f64>(&device, &config, sender)?,
            cpal::SampleFormat::I8 => input_stream::<i8>(&device, &config, sender)?,
            cpal::SampleFormat::I16 => input_stream::<i16>(&device, &config, sender)?,
            cpal::SampleFormat::I32 => input_stream::<i32>(&device, &config, sender)?,
            cpal::SampleFormat::U8 => input_stream::<u8>(&device, &config, sender)?,
            cpal::SampleFormat::U16 => input_stream::<u16>(&device, &config, sender)?,
            other => return Err(format!("unsupported microphone sample format: {other}")),
        };
        stream.play().map_err(|e| format!("cannot start microphone: {e}"))?;
        Ok(Self {
            _stream: stream,
            receiver,
        })
    }

    pub fn try_chunk(&self) -> Result<Option<Vec<u8>>, String> {
        match self.receiver.try_recv() {
            Ok(chunk) => Ok(Some(chunk)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("microphone stream stopped".into()),
        }
    }
}

fn input_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    sender: SyncSender<Vec<u8>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Copy,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    let source_rate = config.sample_rate.0;
    let pending = Arc::new(Mutex::new(Vec::<i16>::new()));
    let callback_pending = Arc::clone(&pending);
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let mono: Vec<f32> = data
                    .chunks(channels)
                    .map(|frame| {
                        let sum: f32 = frame.iter().map(|sample| f32::from_sample(*sample)).sum();
                        sum / frame.len().max(1) as f32
                    })
                    .collect();
                let converted = resample_pcm16(&mono, source_rate, LIVE_RATE);
                if let Ok(mut buffer) = callback_pending.try_lock() {
                    buffer.extend(converted);
                    while buffer.len() >= INPUT_CHUNK_SAMPLES {
                        let samples: Vec<i16> = buffer.drain(..INPUT_CHUNK_SAMPLES).collect();
                        let _ = sender.try_send(pcm16le(&samples));
                    }
                }
            },
            |err| eprintln!("Freefall microphone stream error: {err}"),
            None,
        )
        .map_err(|e| format!("cannot create microphone stream: {e}"))
}

pub struct AudioOutput {
    _stream: cpal::Stream,
    queue: Arc<Mutex<VecDeque<f32>>>,
    output_rate: u32,
}

impl AudioOutput {
    pub fn open() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("no Windows speaker output device is available")?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("cannot open speaker configuration: {e}"))?;
        let config = supported.config();
        let output_rate = config.sample_rate.0;
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => output_stream::<f32>(&device, &config, Arc::clone(&queue))?,
            cpal::SampleFormat::F64 => output_stream::<f64>(&device, &config, Arc::clone(&queue))?,
            cpal::SampleFormat::I8 => output_stream::<i8>(&device, &config, Arc::clone(&queue))?,
            cpal::SampleFormat::I16 => output_stream::<i16>(&device, &config, Arc::clone(&queue))?,
            cpal::SampleFormat::I32 => output_stream::<i32>(&device, &config, Arc::clone(&queue))?,
            cpal::SampleFormat::U8 => output_stream::<u8>(&device, &config, Arc::clone(&queue))?,
            cpal::SampleFormat::U16 => output_stream::<u16>(&device, &config, Arc::clone(&queue))?,
            other => return Err(format!("unsupported speaker sample format: {other}")),
        };
        stream.play().map_err(|e| format!("cannot start speakers: {e}"))?;
        Ok(Self {
            _stream: stream,
            queue,
            output_rate,
        })
    }

    /// Queue one little-endian mono PCM16 chunk at 24 kHz for streamed playback.
    pub fn push_pcm24k(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() % 2 != 0 {
            return Err("brain voice chunk is not complete PCM16 samples".into());
        }
        let samples: Vec<f32> = bytes
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0)
            .collect();
        let converted = resample_f32(&samples, LIVE_RATE, self.output_rate);
        let mut queue = self.queue.lock().map_err(|_| "speaker queue is unavailable")?;
        queue.extend(converted);
        let limit = self.output_rate as usize * OUTPUT_QUEUE_SECONDS;
        while queue.len() > limit {
            queue.pop_front();
        }
        Ok(())
    }

    /// Shared read-only monitor used to keep speaker playback out of the mic uplink.
    pub fn playback_monitor(&self) -> Arc<Mutex<VecDeque<f32>>> {
        Arc::clone(&self.queue)
    }

    pub fn flush(&self) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.clear();
        }
    }
}

fn output_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    queue: Arc<Mutex<VecDeque<f32>>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels.max(1) as usize;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                if let Ok(mut queue) = queue.try_lock() {
                    for frame in data.chunks_mut(channels) {
                        let value = queue.pop_front().unwrap_or(0.0);
                        let sample = T::from_sample(value);
                        for channel in frame {
                            *channel = sample;
                        }
                    }
                } else {
                    data.fill(T::from_sample(0.0));
                }
            },
            |err| eprintln!("Freefall speaker stream error: {err}"),
            None,
        )
        .map_err(|e| format!("cannot create speaker stream: {e}"))
}

fn resample_pcm16(input: &[f32], source_rate: u32, target_rate: u32) -> Vec<i16> {
    resample_f32(input, source_rate, target_rate)
        .into_iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect()
}

fn resample_f32(input: &[f32], source_rate: u32, target_rate: u32) -> Vec<f32> {
    if input.is_empty() || source_rate == 0 || target_rate == 0 {
        return Vec::new();
    }
    if source_rate == target_rate {
        return input.to_vec();
    }
    let count = (input.len() as u64 * target_rate as u64 / source_rate as u64) as usize;
    (0..count)
        .map(|index| {
            let position = index as f64 * source_rate as f64 / target_rate as f64;
            let left = (position.floor() as usize).min(input.len() - 1);
            let right = (left + 1).min(input.len() - 1);
            let fraction = (position - left as f64) as f32;
            input[left] * (1.0 - fraction) + input[right] * fraction
        })
        .collect()
}

fn pcm16le(samples: &[i16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_converts_duration_and_keeps_constant_signal() {
        let input = vec![0.25_f32; 48_000];
        let output = resample_f32(&input, 48_000, LIVE_RATE);
        assert_eq!(output.len(), 24_000);
        assert!(output.iter().all(|sample| (*sample - 0.25).abs() < 0.0001));
    }

    #[test]
    fn pcm16_audio_is_encoded_little_endian() {
        assert_eq!(pcm16le(&[0x1234, -2]), vec![0x34, 0x12, 0xFE, 0xFF]);
    }

    #[test]
    fn resampler_handles_empty_and_invalid_rates() {
        assert!(resample_f32(&[], 48_000, LIVE_RATE).is_empty());
        assert!(resample_f32(&[0.1], 0, LIVE_RATE).is_empty());
        assert_eq!(resample_f32(&[0.1, 0.2], LIVE_RATE, LIVE_RATE), [0.1, 0.2]);
    }
}
