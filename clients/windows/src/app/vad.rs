//! Voice detection for the live session: finds each utterance in the
//! microphone's PCM16 24 kHz mono stream, so there is no push to talk.
//!
//! An utterance starts after 60 ms above the speech threshold and counts once
//! it holds 250 ms of speech; it ends after 700 ms of quiet (or at
//! `MAX_UTTERANCE_MS`). Shorter sounds (a click, a cough, a door) are dropped
//! here and never leave the PC. The threshold follows the room's noise floor:
//! the first half second only listens to the room, and a sound that runs to
//! `MAX_UTTERANCE_MS` (a fan switched on) raises the floor above it.
//! Each utterance is sent with the 300 ms before its start, so the first
//! syllable is not cut.
//!
//! `Resample` turns a microphone's own format (any rate, f32 or i16, any
//! channels) into the 24 kHz mono the brain takes, when Windows cannot
//! convert it itself.

use std::collections::VecDeque;

/// The brain's audio rate (media frames of kind 2).
pub const RATE: u32 = 24_000;
/// 20 ms.
pub const FRAME: usize = (RATE as usize) / 50;
const FRAME_MS: u32 = 20;
const ONSET_MS: u32 = 60;
const MIN_SPEECH_MS: u32 = 250;
/// The quiet that ends an utterance: part of the time from the end of
/// speech to the first action.
pub const END_SILENCE_MS: u32 = 700;
const PREROLL_FRAMES: usize = 15; // 300 ms
/// Well under the brain's MAX_TALK_S (120 s): a long ramble is cut into parts.
pub const MAX_UTTERANCE_MS: u32 = 30_000;
/// The quietest speech counted, as RMS of samples in -1..1 (about -42 dBFS).
const MIN_RMS: f32 = 0.008;
const CALIBRATE_FRAMES: u32 = 25; // 500 ms

#[derive(Debug, Clone, PartialEq)]
pub enum VadEvent {
    /// Someone is speaking: the status turns to "hearing".
    Start,
    /// PCM16 of the utterance, in order (the pre-roll first).
    Audio(Vec<i16>),
    /// The utterance ended: input.audio.end.
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    /// Loud, not yet long enough to count: kept here, nothing sent.
    Pending,
    Talking,
}

pub struct Vad {
    partial: Vec<i16>,
    preroll: VecDeque<Vec<i16>>,
    pending: Vec<Vec<i16>>,
    phase: Phase,
    floor: f32,
    onset_ms: u32,
    speech_ms: u32,
    quiet_ms: u32,
    talk_ms: u32,
    level: f32,
    calibrated: u32,
    loud_sum: f32,
    loud_n: u32,
}

impl Default for Vad {
    fn default() -> Self {
        Vad::new()
    }
}

fn rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame.iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum();
    (sum / frame.len() as f64).sqrt() as f32
}

impl Vad {
    pub fn new() -> Vad {
        Vad {
            partial: Vec::with_capacity(FRAME),
            preroll: VecDeque::with_capacity(PREROLL_FRAMES + 1),
            pending: Vec::new(),
            phase: Phase::Idle,
            floor: 0.003,
            onset_ms: 0,
            speech_ms: 0,
            quiet_ms: 0,
            talk_ms: 0,
            level: 0.0,
            calibrated: 0,
            loud_sum: 0.0,
            loud_n: 0,
        }
    }

    /// The microphone level of the last 20 ms, 0..1, for the drop's meter.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Whether an utterance is being sent.
    pub fn talking(&self) -> bool {
        self.phase == Phase::Talking
    }

    fn threshold(&self) -> f32 {
        (self.floor * 3.0).max(MIN_RMS)
    }

    /// Feed samples (any length); returns what happened, in order.
    pub fn push(&mut self, samples: &[i16]) -> Vec<VadEvent> {
        let mut out = Vec::new();
        let mut rest = samples;
        while !rest.is_empty() {
            let take = (FRAME - self.partial.len()).min(rest.len());
            self.partial.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.partial.len() == FRAME {
                let frame = std::mem::replace(&mut self.partial, Vec::with_capacity(FRAME));
                self.frame(frame, &mut out);
            }
        }
        out
    }

    /// The utterance in progress ends now (the session ends, or mute).
    /// Returns End if one was being sent; a pending one is dropped.
    pub fn flush(&mut self) -> Vec<VadEvent> {
        let was = self.phase;
        self.reset();
        if was == Phase::Talking {
            vec![VadEvent::End]
        } else {
            vec![]
        }
    }

    fn reset(&mut self) {
        self.phase = Phase::Idle;
        self.pending.clear();
        self.preroll.clear();
        self.partial.clear();
        self.onset_ms = 0;
        self.speech_ms = 0;
        self.quiet_ms = 0;
        self.talk_ms = 0;
        self.loud_sum = 0.0;
        self.loud_n = 0;
    }

    fn frame(&mut self, frame: Vec<i16>, out: &mut Vec<VadEvent>) {
        let r = rms(&frame);
        self.level = (r / 0.1).sqrt().min(1.0);
        let threshold = self.threshold();
        if self.calibrated < CALIBRATE_FRAMES {
            // The room alone: the mean level of the first half second.
            self.calibrated += 1;
            self.floor = if self.calibrated == 1 {
                r
            } else {
                self.floor + (r - self.floor) / self.calibrated as f32
            };
            self.preroll.push_back(frame);
            if self.preroll.len() > PREROLL_FRAMES {
                self.preroll.pop_front();
            }
            return;
        }
        if self.phase != Phase::Idle {
            self.loud_sum += r;
            self.loud_n += 1;
        }
        match self.phase {
            Phase::Idle => {
                // The floor follows quiet quickly and noise slowly.
                let k = if r < self.floor { 0.1 } else { 0.005 };
                self.floor += (r - self.floor) * k;
                if r > threshold {
                    self.onset_ms += FRAME_MS;
                } else {
                    self.onset_ms = 0;
                }
                self.preroll.push_back(frame);
                if self.onset_ms >= ONSET_MS {
                    self.phase = Phase::Pending;
                    self.pending = self.preroll.drain(..).collect();
                    self.speech_ms = self.onset_ms;
                    self.quiet_ms = 0;
                } else if self.preroll.len() > PREROLL_FRAMES {
                    self.preroll.pop_front();
                }
            }
            Phase::Pending | Phase::Talking => {
                // A little lower to stay in than to start: words trail off.
                if r > threshold * 0.7 {
                    self.speech_ms += FRAME_MS;
                    self.quiet_ms = 0;
                } else {
                    self.quiet_ms += FRAME_MS;
                }
                if self.phase == Phase::Pending {
                    self.pending.push(frame);
                    if self.quiet_ms >= END_SILENCE_MS {
                        self.reset(); // too short to be a request
                    } else if self.speech_ms >= MIN_SPEECH_MS {
                        self.phase = Phase::Talking;
                        let audio: Vec<i16> = self.pending.drain(..).flatten().collect();
                        self.talk_ms = (audio.len() / FRAME) as u32 * FRAME_MS;
                        out.push(VadEvent::Start);
                        out.push(VadEvent::Audio(audio));
                    }
                } else {
                    self.talk_ms += FRAME_MS;
                    out.push(VadEvent::Audio(frame));
                    if self.quiet_ms >= END_SILENCE_MS || self.talk_ms >= MAX_UTTERANCE_MS {
                        if self.quiet_ms < END_SILENCE_MS {
                            // Nobody talks for 30 s without a pause: a noise.
                            // It no longer counts as speech.
                            self.floor = self.floor.max(self.loud_sum / self.loud_n.max(1) as f32 * 0.5);
                        }
                        out.push(VadEvent::End);
                        self.reset();
                    }
                }
            }
        }
    }
}

/// Any microphone format to 24 kHz mono PCM16, by averaging the channels and
/// linear interpolation. Kept across calls, so packets join without clicks.
pub struct Resample {
    from: u32,
    channels: usize,
    /// Position of the next output sample: 0 is `last` (the previous call's
    /// final sample), 1 is this call's first.
    pos: f64,
    last: f32,
}

impl Resample {
    pub fn new(from: u32, channels: usize) -> Resample {
        Resample {
            from: from.max(1),
            channels: channels.max(1),
            pos: 1.0,
            last: 0.0,
        }
    }

    /// Interleaved f32 samples (-1..1) in; PCM16 at 24 kHz out.
    pub fn f32(&mut self, input: &[f32]) -> Vec<i16> {
        let mono: Vec<f32> = input
            .chunks(self.channels)
            .map(|c| c.iter().sum::<f32>() / c.len() as f32)
            .collect();
        self.mono(&mono)
    }

    /// Interleaved i16 samples in; PCM16 at 24 kHz out.
    pub fn i16(&mut self, input: &[i16]) -> Vec<i16> {
        let f: Vec<f32> = input.iter().map(|&s| s as f32 / 32768.0).collect();
        self.f32(&f)
    }

    fn mono(&mut self, mono: &[f32]) -> Vec<i16> {
        let step = self.from as f64 / RATE as f64;
        let mut out = Vec::with_capacity((mono.len() as f64 / step) as usize + 1);
        // Sample i of this call is at position i + 1 (position 0 is `last`).
        while self.pos <= mono.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            let a = if i == 0 { self.last } else { mono[i - 1] };
            let b = if i < mono.len() { mono[i] } else { a };
            let v = a + (b - a) * frac;
            out.push((v.clamp(-1.0, 1.0) * 32767.0) as i16);
            self.pos += step;
        }
        self.pos -= mono.len() as f64;
        if let Some(&l) = mono.last() {
            self.last = l;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u32, amp: f32) -> Vec<i16> {
        let n = (RATE * ms / 1000) as usize;
        (0..n)
            .map(|i| ((i as f32 * 2.0 * std::f32::consts::PI * 220.0 / RATE as f32).sin() * amp * 32767.0) as i16)
            .collect()
    }

    fn quiet(ms: u32) -> Vec<i16> {
        // A faint hiss, like a real room.
        (0..(RATE * ms / 1000) as usize)
            .map(|i| if i % 2 == 0 { 40 } else { -40 })
            .collect()
    }

    fn run(v: &mut Vad, parts: &[Vec<i16>]) -> Vec<VadEvent> {
        // In odd-sized packets, as a microphone delivers them.
        let all: Vec<i16> = parts.concat();
        all.chunks(337).flat_map(|c| v.push(c)).collect()
    }

    fn audio_ms(events: &[VadEvent]) -> u32 {
        let n: usize = events
            .iter()
            .map(|e| if let VadEvent::Audio(a) = e { a.len() } else { 0 })
            .sum();
        (n as u32) * 1000 / RATE
    }

    #[test]
    fn silence_and_hiss_send_nothing() {
        let mut v = Vad::new();
        assert!(run(&mut v, &[quiet(3000)]).is_empty());
        assert!(v.level() < 0.2);
    }

    #[test]
    fn an_utterance_starts_streams_and_ends_after_the_pause() {
        let mut v = Vad::new();
        let ev = run(&mut v, &[quiet(1000), tone(1200, 0.3), quiet(1500)]);
        assert_eq!(ev.first(), Some(&VadEvent::Start));
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::Start).count(), 1);
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::End).count(), 1);
        assert_eq!(ev.last(), Some(&VadEvent::End));
        // The speech, the 300 ms before it and the 700 ms pause after it.
        let ms = audio_ms(&ev);
        assert!((1200 + 700..=1200 + 300 + 700 + 40).contains(&ms), "{ms} ms");
        assert!(!v.talking());
    }

    #[test]
    fn a_click_or_a_cough_is_dropped() {
        let mut v = Vad::new();
        let ev = run(
            &mut v,
            &[quiet(500), tone(40, 0.5), quiet(500), tone(160, 0.5), quiet(1500)],
        );
        assert!(ev.is_empty(), "{ev:?}");
    }

    #[test]
    fn two_requests_are_two_utterances() {
        let mut v = Vad::new();
        let ev = run(
            &mut v,
            &[quiet(500), tone(600, 0.3), quiet(1000), tone(600, 0.3), quiet(1000)],
        );
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::Start).count(), 2);
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::End).count(), 2);
    }

    #[test]
    fn a_short_pause_inside_a_sentence_does_not_end_it() {
        let mut v = Vad::new();
        let ev = run(
            &mut v,
            &[quiet(500), tone(500, 0.3), quiet(300), tone(500, 0.3), quiet(1000)],
        );
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::End).count(), 1);
    }

    #[test]
    fn a_long_ramble_is_cut_before_the_brain_limit() {
        let mut v = Vad::new();
        let ev = run(&mut v, &[quiet(600), tone(MAX_UTTERANCE_MS + 2000, 0.3)]);
        assert!(ev.iter().filter(|e| **e == VadEvent::End).count() >= 1);
        assert!(audio_ms(&ev) >= MAX_UTTERANCE_MS - 100);
    }

    #[test]
    fn flush_ends_what_is_being_sent() {
        let mut v = Vad::new();
        let ev = run(&mut v, &[quiet(600), tone(800, 0.3)]);
        assert_eq!(ev.first(), Some(&VadEvent::Start));
        assert!(v.talking());
        assert_eq!(v.flush(), vec![VadEvent::End]);
        assert!(v.flush().is_empty());
    }

    fn fan(ms: u32) -> Vec<i16> {
        // About -30 dBFS, steady.
        (0..(RATE * ms / 1000) as usize)
            .map(|i| if i % 2 == 0 { 1000 } else { -1000 })
            .collect()
    }

    #[test]
    fn a_fan_running_from_the_start_is_learned_and_speech_still_counts() {
        let mut v = Vad::new();
        assert!(run(&mut v, &[fan(10_000)]).is_empty());
        let loud: Vec<i16> = tone(800, 0.4)
            .iter()
            .zip(fan(800))
            .map(|(a, b)| a.saturating_add(b))
            .collect();
        let ev = run(&mut v, &[loud, fan(1000)]);
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::End).count(), 1, "{}", ev.len());
    }

    #[test]
    fn a_fan_switched_on_later_is_one_long_sound_then_ignored() {
        let mut v = Vad::new();
        let ev = run(&mut v, &[quiet(1000), fan(MAX_UTTERANCE_MS + 20_000)]);
        assert_eq!(ev.iter().filter(|e| **e == VadEvent::Start).count(), 1);
        assert_eq!(ev.last(), Some(&VadEvent::End));
    }

    #[test]
    fn resample_48k_stereo_to_24k_mono() {
        let mut r = Resample::new(48_000, 2);
        let input: Vec<f32> = (0..4800).flat_map(|i| [i as f32 / 4800.0, i as f32 / 4800.0]).collect();
        // In two packets: the join does not drop or repeat samples.
        let mut out = r.f32(&input[..4000]);
        out.extend(r.f32(&input[4000..]));
        assert!((2399..=2401).contains(&out.len()), "{}", out.len());
        assert!(out.windows(2).all(|w| w[1] >= w[0]), "rising ramp stays rising");
    }

    #[test]
    fn resample_44k1_and_i16() {
        let mut r = Resample::new(44_100, 1);
        let out = r.i16(&vec![16384i16; 44_100]);
        assert!((23_999..=24_001).contains(&out.len()), "{}", out.len());
        assert!(out[100..].iter().all(|&s| (16_300..=16_400).contains(&s)));
        let mut same = Resample::new(24_000, 1);
        assert_eq!(same.i16(&[0, 1000, 2000]).len(), 3);
    }
}
