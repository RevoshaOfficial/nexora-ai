//! Test builds only: a WAV file as 24 kHz mono PCM16, for the test voice
//! source that stands in for the microphone on a machine without one. Not
//! compiled into release builds (app/mod.rs).

use crate::app::vad::{RATE, Resample};

/// PCM16 WAV (any rate, any channels) to 24 kHz mono PCM16.
pub fn pcm16_24k_mono(bytes: &[u8]) -> Result<Vec<i16>, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let mut at = 12;
    let mut format: Option<(u16, u16, u32, u16)> = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = bytes
            .get(at + 8..(at + 8).saturating_add(size).min(bytes.len()))
            .unwrap_or_default();
        if id == b"fmt " && body.len() >= 16 {
            let u16_at = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
            let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            format = Some((u16_at(0), u16_at(2), rate, u16_at(14)));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = format.ok_or("WAV data before its format")?;
            if tag != 1 || bits != 16 || channels == 0 {
                return Err(format!("WAV format {tag} with {bits} bits: PCM16 only"));
            }
            let samples: Vec<i16> = body.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            if channels == 1 && rate == RATE {
                return Ok(samples);
            }
            return Ok(Resample::new(rate, channels as usize).i16(&samples));
        }
        at += 8 + size + (size & 1);
    }
    Err("WAV file without data".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = b"RIFF".to_vec();
        out.extend((36 + data.len() as u32 + 10).to_le_bytes());
        out.extend(b"WAVE");
        // A chunk the reader skips (odd size, padded).
        out.extend(b"LIST");
        out.extend(1u32.to_le_bytes());
        out.extend([0, 0]);
        out.extend(b"fmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(channels.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2 * channels as u32).to_le_bytes());
        out.extend((2 * channels).to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn reads_24k_mono_as_is_and_converts_the_rest() {
        assert_eq!(pcm16_24k_mono(&wav(24_000, 1, &[1, -2, 3])), Ok(vec![1, -2, 3]));
        let stereo_48k: Vec<i16> = (0..9600).map(|_| 1000).collect();
        let out = pcm16_24k_mono(&wav(48_000, 2, &stereo_48k)).unwrap();
        assert!((2399..=2401).contains(&out.len()), "{}", out.len());
        assert!(pcm16_24k_mono(b"RIFF....WAVE").is_err());
        assert!(pcm16_24k_mono(b"not a wav at all").is_err());
    }
}
