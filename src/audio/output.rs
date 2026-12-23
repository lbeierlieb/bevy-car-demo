//! The game's side of the sound: what it sends the audio side (`mixer`), and where that
//! plays. The game only sets its synths' cues; once a frame (`send`, in `Last`) each
//! synth whose words changed is sent, new ones added, gone ones dropped.
//!
//! - Natively: rodio's output (it resamples to the device), one player playing the mixer
//!   (`Stream`), the messages over a channel taken up between its blocks.
//! - On the web: an AudioWorklet (`web/audio.js`) running the game's own module, its
//!   mixer in `audio::web`; the page holds it (`carSimAudio` in `web/index.html`) and
//!   hands it the messages.
//!
//! Sound off costs nothing (`pause_when_off`): once the voices have faded out the output
//! pauses (the player, the page's AudioContext) and nothing is sent while it is.

use std::collections::HashMap;

use bevy::prelude::*;

use super::mixer::{self, Kind, Words};

/// What the audio side has, and where it plays.
#[derive(Resource)]
pub(super) struct Output {
    backend: Option<Backend>,
    /// Paused: nothing plays and nothing is sent.
    paused: bool,
    /// Each synth on the audio side: the words it was sent last, and the frame the game
    /// last had it (`frame`).
    sent: HashMap<u32, (Vec<u32>, u32)>,
    frame: u32,
    words: Vec<u32>,
    /// Room for the next message (what the backend gave back).
    spare: Vec<u32>,
}

impl Output {
    pub(super) fn open() -> Self {
        Self::with(Backend::open())
    }

    pub(super) fn with(backend: Option<Backend>) -> Self {
        Self {
            backend,
            paused: false,
            sent: HashMap::new(),
            frame: 0,
            words: Vec::new(),
            spare: Vec::new(),
        }
    }

    /// Pauses the output, or plays it again.
    pub(super) fn pause(&mut self, pause: bool) {
        if pause == self.paused {
            return;
        }
        self.paused = pause;
        if let Some(backend) = &self.backend {
            backend.pause(pause);
        }
    }

    /// Puts what the synth `id` (`kind`, `None` for the listener) has into `message`, if
    /// it changed since it was last sent.
    fn put(&mut self, message: &mut Vec<u32>, id: u32, kind: Option<Kind>, cues: &impl Words) {
        self.words.clear();
        mixer::save(cues, &mut self.words);
        let frame = self.frame;
        let added = !self.sent.contains_key(&id);
        let (sent, seen) = self.sent.entry(id).or_insert_with(|| (Vec::new(), frame));
        *seen = frame;
        if added && let Some(kind) = kind {
            message.extend([mixer::ADD, id, kind as u32]);
        } else if !added && *sent == self.words {
            return;
        }
        message.extend([mixer::CUES, id, self.words.len() as u32]);
        message.extend(&self.words);
        sent.clone_from(&self.words);
    }
}

/// The ids of other cars' engines (`mixer::FIRST_VOICE` on), never one used twice in a run.
pub(super) fn voice_id() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(mixer::FIRST_VOICE);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Sends the audio side what changed this frame.
pub(super) fn send(
    mut output: ResMut<Output>,
    listening: Res<super::Listening>,
    engine: Res<super::EngineAudio>,
    effects: Res<super::effects::Effects>,
    ambience: Res<super::ambience::Ambience>,
    voices: Query<&super::Voice>,
) {
    let output = output.bypass_change_detection();
    if output.paused || output.backend.is_none() {
        return;
    }
    output.frame = output.frame.wrapping_add(1);
    let mut message = std::mem::take(&mut output.spare);
    message.clear();
    output.put(&mut message, mixer::LISTENER, None, &*listening.0);
    output.put(
        &mut message,
        mixer::ENGINE,
        Some(Kind::Engine),
        &*engine.targets,
    );
    output.put(
        &mut message,
        mixer::EFFECTS,
        Some(Kind::Effects),
        effects.cues(),
    );
    output.put(
        &mut message,
        mixer::AMBIENCE,
        Some(Kind::Ambience),
        &*ambience.cues,
    );
    for voice in &voices {
        output.put(&mut message, voice.id, Some(Kind::Engine), &*voice.targets);
    }
    let frame = output.frame;
    output.sent.retain(|&id, (_, seen)| {
        let kept = *seen == frame;
        if !kept {
            message.extend([mixer::DROP, id]);
        }
        kept
    });
    output.spare = match &output.backend {
        Some(backend) if !message.is_empty() => backend.post(message),
        _ => message,
    };
}

/// How long after the sound is switched off the output pauses: every voice's volume has
/// glided to nothing by then (`GLIDE` and the others' 0.05 s: e⁻¹⁰ of it is left).
pub(super) const PAUSE_AFTER: f32 = 0.5;

/// Sound off costs nothing: once the voices have faded out (`PAUSE_AFTER`), the output
/// pauses, and the mixer isn't run at all. Switched on, it plays again from where it was,
/// the voices fading in by their volume glides as they take up the cues as they are now.
pub(super) fn pause_when_off(
    time: Res<Time<Real>>,
    sound: Res<super::SoundSettings>,
    mut output: ResMut<Output>,
    mut off: Local<f32>,
) {
    if sound.on {
        *off = 0.0;
    } else {
        *off += time.delta_secs();
    }
    let pause = *off >= PAUSE_AFTER;
    if pause != output.paused {
        output.pause(pause);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use native::Backend;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) use native::Stream;

/// Natively: rodio's output, one player playing the mixer.
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::num::NonZero;
    use std::sync::mpsc;
    use std::time::Duration;

    use rodio::{ChannelCount, Player, SampleRate, Source};

    use super::super::SAMPLE_RATE;
    use super::super::mixer::Mixer;

    /// The output: the device, the player playing the mixer, the way to it.
    pub(in crate::audio) struct Backend {
        player: Player,
        outbox: mpsc::Sender<Vec<u32>>,
        /// The messages taken, given back to be filled again (a lock only to share it).
        taken: std::sync::Mutex<mpsc::Receiver<Vec<u32>>>,
        _device: Option<rodio::MixerDeviceSink>,
    }

    impl Backend {
        /// The default output device's, if there is one.
        pub(in crate::audio) fn open() -> Option<Self> {
            let mut device = match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(device) => device,
                Err(e) => {
                    bevy::log::warn!("No sound: no audio device ({e})");
                    return None;
                }
            };
            device.log_on_drop(false);
            let backend = Self::on(Player::connect_new(device.mixer()), |stream| stream);
            Some(Self {
                _device: Some(device),
                ..backend
            })
        }

        /// Sending to a mixer that `player` plays, as `play` makes a source of its
        /// `Stream`.
        pub(in crate::audio) fn on<S: Source + Send + 'static>(
            player: Player,
            play: impl FnOnce(Stream) -> S,
        ) -> Self {
            let (outbox, inbox) = mpsc::channel();
            let (back, taken) = mpsc::channel();
            player.append(play(Stream {
                mixer: Mixer::default(),
                inbox,
                back,
                at: 0,
                frames: 0,
            }));
            Self {
                player,
                outbox,
                taken: taken.into(),
                _device: None,
            }
        }

        /// Sends `message`; gives back room for the next (one the mixer took, if any).
        pub(in crate::audio) fn post(&self, message: Vec<u32>) -> Vec<u32> {
            let _ = self.outbox.send(message);
            let taken = self
                .taken
                .lock()
                .ok()
                .and_then(|taken| taken.try_recv().ok());
            taken.unwrap_or_default()
        }

        pub(in crate::audio) fn pause(&self, pause: bool) {
            if pause {
                self.player.pause();
            } else {
                self.player.play();
            }
        }
    }

    /// The mixer as rodio plays it: an endless stereo stream (left and right samples
    /// interleaved), taking the game's messages between its blocks.
    pub(in crate::audio) struct Stream {
        mixer: Mixer,
        inbox: mpsc::Receiver<Vec<u32>>,
        /// Where the messages taken go back to the game.
        back: mpsc::Sender<Vec<u32>>,
        /// The next sample of the block, and the block's frames.
        at: usize,
        frames: usize,
    }

    impl Iterator for Stream {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            if self.at >= 2 * self.frames {
                while let Ok(message) = self.inbox.try_recv() {
                    self.mixer.take(&message);
                    let _ = self.back.send(message);
                }
                self.frames = self.mixer.render(super::super::mixer::QUANTUM);
                self.at = 0;
            }
            let frame = self.at / 2;
            let sample = if self.at.is_multiple_of(2) {
                self.mixer.left()[frame]
            } else {
                self.mixer.right()[frame]
            };
            self.at += 1;
            Some(sample)
        }
    }

    impl Source for Stream {
        fn current_span_len(&self) -> Option<usize> {
            None
        }

        fn channels(&self) -> ChannelCount {
            NonZero::new(2).unwrap()
        }

        fn sample_rate(&self) -> SampleRate {
            NonZero::new(SAMPLE_RATE).unwrap()
        }

        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) use web::Backend;

/// On the web: the page's AudioWorklet (`carSimAudio`, `web/index.html`).
#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::{JsCast, JsValue};

    /// The page's sound, looked up as it's used.
    pub(in crate::audio) struct Backend;

    impl Backend {
        /// The page's, if it has one (none in tests under node).
        pub(in crate::audio) fn open() -> Option<Self> {
            let page = page();
            if page.is_none() {
                bevy::log::warn!("No sound: the page has no carSimAudio");
            }
            page.map(|_| Self)
        }

        /// Sends `message`; gives it back as room for the next.
        pub(in crate::audio) fn post(&self, message: Vec<u32>) -> Vec<u32> {
            let words = js_sys::Uint32Array::from(&message[..]);
            call("post", &words);
            message
        }

        pub(in crate::audio) fn pause(&self, pause: bool) {
            call(if pause { "pause" } else { "play" }, &JsValue::UNDEFINED);
        }
    }

    fn page() -> Option<js_sys::Object> {
        let audio = js_sys::Reflect::get(&js_sys::global(), &"carSimAudio".into()).ok()?;
        audio.dyn_into().ok()
    }

    /// Calls the page's sound's `method` with `argument`.
    fn call(method: &str, argument: &JsValue) {
        let Some(audio) = page() else {
            return;
        };
        if let Ok(function) = js_sys::Reflect::get(&audio, &method.into())
            && let Ok(function) = function.dyn_into::<js_sys::Function>()
        {
            let _ = function.call1(&audio, argument);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::sync::Arc;

    use super::super::mixer::{Mixer, QUANTUM};
    use super::super::{EngineCharacter, EngineRun, ExhaustSound, SAMPLE_RATE, Targets};
    use super::super::{ambience, effects, paths};
    use super::*;
    use crate::physics::engine::families::Layout;

    /// The web's check (see "Web audio, checked headless" in the reference): writes
    /// `<WEB_AUDIO_REF>/message.bin`, one message as the game sends it (our engine, another
    /// car's, the effects, the ambience; `u32`s, little-endian), and `reference.f32`, the
    /// mixer's first seconds of it natively (all the left samples, then all the right).
    #[test]
    #[ignore]
    fn write_web_reference() {
        const SECONDS: usize = 3;
        let dir = std::env::var("WEB_AUDIO_REF").unwrap_or("web-audio-ref".into());
        std::fs::create_dir_all(&dir).unwrap();
        let character = EngineCharacter {
            layout: Layout::Inline4,
            exhaust: ExhaustSound::default(),
            turbo_limit: 0.0,
            displacement: 0.0016,
            whine: 0.0,
            leaves: Vec3::ZERO,
        };
        let run = |rpm: f32, fill: f32| EngineRun {
            running: true,
            rpm,
            fill,
            ..default()
        };
        let listener = Arc::new(paths::Listener::default());
        let ours = Targets::heard_by(listener.clone());
        ours.hear(&character, &run(2500.0, 0.5), 1.0);
        ours.set_ground(paths::ground_delay(Vec3::ZERO, Vec3::new(0.0, 2.5, 9.0)));
        let other = Targets::heard_by(listener.clone());
        other.hear(&character, &run(1800.0, 0.3), 0.5);
        other.set_place(0.4, 3000.0, 1.0);
        let mut output = Output::with(None);
        let mut message = Vec::new();
        output.put(&mut message, mixer::LISTENER, None, &*listener);
        output.put(&mut message, mixer::ENGINE, Some(Kind::Engine), &ours);
        let effects = effects::Cues::heard_by(&listener);
        output.put(&mut message, mixer::EFFECTS, Some(Kind::Effects), &effects);
        let ambience = ambience::Cues::heard_by(&listener);
        output.put(
            &mut message,
            mixer::AMBIENCE,
            Some(Kind::Ambience),
            &ambience,
        );
        output.put(&mut message, mixer::FIRST_VOICE, Some(Kind::Engine), &other);

        let mut mixer = Mixer::default();
        mixer.take(&message);
        let (mut left, mut right) = (Vec::<f32>::new(), Vec::<f32>::new());
        while left.len() < SECONDS * SAMPLE_RATE as usize {
            let frames = mixer.render(QUANTUM);
            left.extend(&mixer.left()[..frames]);
            right.extend(&mixer.right()[..frames]);
        }
        assert!(left.iter().any(|&x| x.abs() > 0.05), "silent");
        let bytes: Vec<u8> = message.iter().flat_map(|w| w.to_le_bytes()).collect();
        std::fs::write(format!("{dir}/message.bin"), bytes).unwrap();
        let samples: Vec<u8> = left
            .iter()
            .chain(&right)
            .flat_map(|x| x.to_le_bytes())
            .collect();
        std::fs::write(format!("{dir}/reference.f32"), samples).unwrap();
    }
}
