//! The live session's voice: microphone samples go through the voice
//! detector, and only the utterances it finds go to the brain (audio frames,
//! then input.audio.end). The brain turns them into text on this PC with the
//! local speech model. Nothing is written to disk.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use freefall_client_core::runner::SessionInput;

use crate::app::vad::{RATE, Vad, VadEvent};
use crate::gui::host::{Event, Wake};
use crate::gui::mic::{self, Mic, MicError};

/// The drop's meter: about 15 levels a second.
const LEVEL_EVERY: usize = (RATE as usize) / 15;

/// The detector and where its utterances go.
pub struct Feed {
    vad: Vad,
    inbox: Sender<SessionInput>,
    wake: Wake,
    since_level: usize,
}

impl Feed {
    pub fn new(inbox: Sender<SessionInput>, wake: Wake) -> Feed {
        Feed {
            vad: Vad::new(),
            inbox,
            wake,
            since_level: 0,
        }
    }

    /// 24 kHz mono PCM16, any length.
    pub fn push(&mut self, pcm: &[i16]) {
        for e in self.vad.push(pcm) {
            self.send(e);
        }
        self.since_level += pcm.len();
        if self.since_level >= LEVEL_EVERY {
            self.since_level = 0;
            self.wake.send(Event::Level(f64::from(self.vad.level())));
        }
    }

    /// The utterance in progress, if any, ends now (mute, or the session ends).
    pub fn flush(&mut self) {
        for e in self.vad.flush() {
            self.send(e);
        }
    }

    fn send(&mut self, e: VadEvent) {
        match e {
            VadEvent::Start => self.wake.send(Event::Hearing),
            VadEvent::Audio(pcm) => {
                let _ = self.inbox.send(SessionInput::Audio(pcm));
            }
            VadEvent::End => {
                let _ = self.inbox.send(SessionInput::AudioEnd);
            }
        }
    }
}

/// Voice in a live session: the shared detector and, while listening, the
/// open microphone.
pub struct Voice {
    feed: Arc<Mutex<Feed>>,
    mic: Option<Mic>,
}

impl Voice {
    pub fn new(inbox: Sender<SessionInput>, wake: Wake) -> Voice {
        Voice {
            feed: Arc::new(Mutex::new(Feed::new(inbox, wake))),
            mic: None,
        }
    }

    /// Open the microphone (again); nothing to do when it is open.
    pub fn listen(&mut self) -> Result<(), MicError> {
        if self.mic.is_some() {
            return Ok(());
        }
        let feed = self.feed.clone();
        self.mic = Some(mic::open(move |pcm| {
            if let Ok(mut f) = feed.lock() {
                f.push(pcm);
            }
        })?);
        Ok(())
    }

    /// Close the microphone (mute, or the session ends): what was being said
    /// is sent as it is, so a request cut by the mute is still heard.
    pub fn stop(&mut self) {
        // Dropping the microphone joins its thread: no samples come after this.
        self.mic = None;
        if let Ok(mut f) = self.feed.lock() {
            f.flush();
        }
    }

    /// Debug builds: a WAV file instead of the microphone, at its real pace,
    /// after 1 s of quiet (the detector learns the room first) and before
    /// 1.5 s more (so it ends the utterance). For the on-screen tests, which
    /// never record a real microphone.
    #[cfg(debug_assertions)]
    pub fn play_wav(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut pcm = vec![0i16; RATE as usize];
        pcm.extend(crate::app::wav::pcm16_24k_mono(&bytes)?);
        pcm.extend(std::iter::repeat_n(0i16, RATE as usize * 3 / 2));
        self.mic = None;
        let feed = self.feed.clone();
        std::thread::spawn(move || {
            let chunk = RATE as usize / 100; // 10 ms, as the microphone
            for part in pcm.chunks(chunk) {
                if let Ok(mut f) = feed.lock() {
                    f.push(part);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        Ok(())
    }
}
