//! The audio side: every voice, played as the game's messages say, mixed a block at a
//! time. Natively on rodio's audio thread (`output::Stream`), on the web in an
//! AudioWorklet running the game's own module (`audio::web`, `web/audio.js`): nothing of
//! it runs on the game's thread.
//!
//! The game keeps each synth's cues as words (f32 bits and counters, `Words`) and sends
//! a synth's words whenever any changed (`output::send`); here they're written into the
//! synth's own copy, which its voice reads as it always did. Events are counters in their
//! words (a crash, a splash, a strike), so the latest words say all that happened.
//!
//! A message is a run of `u32`s, a few operations one after another:
//!
//! - `ADD id kind`: a synth of `Kind` (its voice starts once the message is all taken,
//!   with the words the message gave it);
//! - `CUES id n` and `n` words: the synth's words, all of them, in `Words`' order (id
//!   `LISTENER` is the listener every synth hears from, there from the start);
//! - `DROP id`: the synth stops.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::ambience::{self, AmbienceVoice};
use super::effects::{self, EffectsVoice};
use super::{EngineVoice, Targets, paths};

/// Frames mixed at a time: the web's render quantum (the voices' `BLOCK`s fit in it).
pub const QUANTUM: usize = 128;

/// The operations of a message.
pub(super) const ADD: u32 = 1;
pub(super) const CUES: u32 = 2;
pub(super) const DROP: u32 = 3;

/// The listener's id; the game's own synths', and the first of the other cars' engines.
pub(super) const LISTENER: u32 = 0;
pub(super) const ENGINE: u32 = 1;
pub(super) const EFFECTS: u32 = 2;
pub(super) const AMBIENCE: u32 = 3;
pub(super) const FIRST_VOICE: u32 = 4;

/// The kinds of synth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// An engine: ours or another car's (`EngineVoice`).
    Engine = 0,
    Effects = 1,
    Ambience = 2,
}

impl Kind {
    fn of(word: u32) -> Option<Self> {
        [Self::Engine, Self::Effects, Self::Ambience]
            .into_iter()
            .find(|&kind| kind as u32 == word)
    }
}

/// A synth's cues as words, in a fixed order: what the game sends of them.
pub(super) trait Words {
    fn each(&self, f: &mut impl FnMut(&AtomicU32));
}

impl Words for AtomicU32 {
    fn each(&self, f: &mut impl FnMut(&AtomicU32)) {
        f(self);
    }
}

impl<T: Words, const N: usize> Words for [T; N] {
    fn each(&self, f: &mut impl FnMut(&AtomicU32)) {
        for item in self {
            item.each(f);
        }
    }
}

/// `Words` for a struct: its fields that are words (or hold them), in order.
macro_rules! words {
    ($type:ty: $($field:ident),* $(,)?) => {
        impl $crate::audio::mixer::Words for $type {
            fn each(&self, f: &mut impl FnMut(&std::sync::atomic::AtomicU32)) {
                $($crate::audio::mixer::Words::each(&self.$field, f);)*
            }
        }
    };
}
pub(super) use words;

/// Appends `cues`' words to `out`.
pub(super) fn save(cues: &impl Words, out: &mut Vec<u32>) {
    cues.each(&mut |word| out.push(word.load(Ordering::Relaxed)));
}

/// Sets `cues`' words to `words` (as many as both have).
fn load(cues: &impl Words, words: &[u32]) {
    let mut words = words.iter();
    cues.each(&mut |word| {
        if let Some(&value) = words.next() {
            word.store(value, Ordering::Relaxed);
        }
    });
}

/// A synth: its cues, and its voice once it has started.
enum Synth {
    Engine(Arc<Targets>, Option<Box<EngineVoice>>),
    Effects(Arc<effects::Cues>, Option<Box<EffectsVoice>>),
    Ambience(Arc<ambience::Cues>, Option<Box<AmbienceVoice>>),
}

impl Synth {
    fn new(kind: Kind, listener: &Arc<paths::Listener>) -> Self {
        match kind {
            Kind::Engine => Self::Engine(Arc::new(Targets::heard_by(listener.clone())), None),
            Kind::Effects => Self::Effects(Arc::new(effects::Cues::heard_by(listener)), None),
            Kind::Ambience => Self::Ambience(Arc::new(ambience::Cues::heard_by(listener)), None),
        }
    }

    fn load(&self, words: &[u32]) {
        match self {
            Self::Engine(cues, _) => load(&**cues, words),
            Self::Effects(cues, _) => load(&**cues, words),
            Self::Ambience(cues, _) => load(&**cues, words),
        }
    }

    /// Starts the voice, if it hasn't yet.
    fn start(&mut self) {
        match self {
            Self::Engine(cues, voice @ None) => {
                *voice = Some(Box::new(EngineVoice::new(cues.clone())));
            }
            Self::Effects(cues, voice @ None) => {
                *voice = Some(Box::new(EffectsVoice::new(cues.clone())));
            }
            Self::Ambience(cues, voice @ None) => {
                *voice = Some(Box::new(AmbienceVoice::new(cues.clone())));
            }
            _ => {}
        }
    }

    /// Adds `frames` of the voice to `out`.
    fn mix(&mut self, out: &mut [[f32; QUANTUM]; 2], frames: usize) {
        match self {
            Self::Engine(_, Some(voice)) => add(out, frames, || voice.frame()),
            Self::Effects(_, Some(voice)) => add(out, frames, || voice.frame()),
            Self::Ambience(_, Some(voice)) => add(out, frames, || voice.frame()),
            _ => {}
        }
    }
}

fn add(out: &mut [[f32; QUANTUM]; 2], frames: usize, mut frame: impl FnMut() -> (f32, f32)) {
    let [left, right] = out;
    for (left, right) in left.iter_mut().zip(right.iter_mut()).take(frames) {
        let (l, r) = frame();
        *left += l;
        *right += r;
    }
}

/// Every voice, as the game's messages have them.
pub struct Mixer {
    listener: Arc<paths::Listener>,
    synths: Vec<(u32, Synth)>,
    /// The last block mixed, left and right.
    out: [[f32; QUANTUM]; 2],
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            listener: Arc::new(paths::Listener::default()),
            synths: Vec::new(),
            out: [[0.0; QUANTUM]; 2],
        }
    }
}

impl Mixer {
    /// Takes a message from the game (see the module's head). A message that doesn't
    /// parse is taken up to there.
    pub fn take(&mut self, message: &[u32]) {
        let mut at = 0;
        while let Some(&op) = message.get(at) {
            match (op, message.get(at + 1).copied()) {
                (ADD, Some(id)) => {
                    let Some(kind) = message.get(at + 2).and_then(|&k| Kind::of(k)) else {
                        break;
                    };
                    self.synths.retain(|(of, _)| *of != id);
                    self.synths.push((id, Synth::new(kind, &self.listener)));
                    at += 3;
                }
                (CUES, Some(id)) => {
                    let Some(&n) = message.get(at + 2) else {
                        break;
                    };
                    let Some(words) = message.get(at + 3..at + 3 + n as usize) else {
                        break;
                    };
                    if id == LISTENER {
                        load(&*self.listener, words);
                    } else if let Some((_, synth)) = self.synths.iter().find(|(of, _)| *of == id) {
                        synth.load(words);
                    }
                    at += 3 + n as usize;
                }
                (DROP, Some(id)) => {
                    self.synths.retain(|(of, _)| *of != id);
                    at += 2;
                }
                _ => break,
            }
        }
        for (_, synth) in &mut self.synths {
            synth.start();
        }
    }

    /// Mixes the next `frames` (at most `QUANTUM`) into `left` and `right`, returning how
    /// many.
    pub fn render(&mut self, frames: usize) -> usize {
        let frames = frames.min(QUANTUM);
        self.out = [[0.0; QUANTUM]; 2];
        for (_, synth) in &mut self.synths {
            synth.mix(&mut self.out, frames);
        }
        frames
    }

    /// The last block mixed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn left(&self) -> &[f32; QUANTUM] {
        &self.out[0]
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn right(&self) -> &[f32; QUANTUM] {
        &self.out[1]
    }

    /// The last block mixed, left then right, for the web's worklet to copy out.
    #[cfg(target_arch = "wasm32")]
    pub fn out(&self) -> *const f32 {
        self.out.as_ptr().cast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_adds_sets_and_drops_synths() {
        let mut mixer = Mixer::default();
        let targets = Targets::new();
        targets.set(2000.0, 0.5, 1.0);
        let mut message = vec![ADD, 7, Kind::Engine as u32, CUES, 7];
        let mut words = Vec::new();
        save(&targets, &mut words);
        message.push(words.len() as u32);
        message.extend(&words);
        mixer.take(&message);
        let Some((7, Synth::Engine(cues, Some(_)))) = mixer.synths.first() else {
            panic!("no engine started");
        };
        assert_eq!(cues.get(), (2000.0, 0.5, 1.0));
        mixer.take(&[DROP, 7]);
        assert!(mixer.synths.is_empty());
        // Cut short: taken up to there.
        mixer.take(&[ADD, 8, Kind::Effects as u32, CUES, 8, 1000, 1]);
        assert_eq!(mixer.synths.len(), 1);
    }
}
