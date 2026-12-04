//! Birds singing by day: a few in the woods and gardens, each with a song of its own from
//! a small repertoire (chirps, trills, whistles), and larks high over the fields.
//!
//! A bird keeps its song for a while (`CALLS`), from where it sits (panned, quieter and
//! duller the further away), so it sounds like a few birds rather than noise; then another
//! takes its place. How many sing at once follows how much forest or field is around; a
//! call under way is always finished.

use super::{Rng, Smooth, share, sine};

/// At most this many forest birds and larks at once.
pub(super) const FOREST_BIRDS: usize = 6;
pub(super) const LARKS: usize = 2;
/// A note's level at its loudest, from `NEAR` (m) away.
const BIRD: f32 = 0.035;
const LARK: f32 = 0.05;
const NEAR: f32 = 10.0;
/// Where a forest bird sits (m away) and a lark sings (m up and away).
const PERCH: (f32, f32) = (12.0, 60.0);
const SKY: (f32, f32) = (35.0, 90.0);
/// The low-pass's cutoff (Hz) at `NEAR`, falling with the distance's square root.
const NEAR_CUTOFF: f32 = 14_000.0;
/// Calls a bird sings before another takes its place, and the pause between its calls
/// (s); a lark's songs are long and far apart.
const CALLS: (f32, f32) = (6.0, 20.0);
const PAUSE: (f32, f32) = (1.5, 7.0);
const LARK_PAUSE: (f32, f32) = (6.0, 25.0);
/// A slot without a bird (too little forest) looks again after this (s).
const IDLE: f32 = 1.0;
/// The second harmonic's share in a note.
const HARMONIC: f32 = 0.12;
/// A whistle's notes are picked from these steps over its pitch.
const STEPS: [f32; 7] = [1.0, 1.122, 1.26, 1.335, 1.5, 0.891, 0.75];

/// The kinds of song.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// One to four quick sweeps, up or down.
    Chirp,
    /// A short note repeated 10–20 times a second.
    Trill,
    /// Two or three steady notes at steps of a scale.
    Whistle,
    /// A lark's long, high warble: quick notes at random pitches with hardly a gap.
    Lark,
}

/// A bird's song: what each of its calls is made of.
#[derive(Clone, Copy, Debug)]
struct Song {
    kind: Kind,
    /// Its pitch (Hz), what a note sweeps to (times where it starts), how long a note
    /// lasts and the gap after it (s).
    pitch: f32,
    sweep: f32,
    length: f32,
    gap: f32,
    /// Notes in a call: the least and the most.
    notes: (u32, u32),
    /// A whistle's notes (steps over the pitch).
    steps: [f32; 3],
    /// A buzz on each note: frequency modulation's rate (Hz) and depth (share).
    buzz: (f32, f32),
}

impl Song {
    fn new(kind: Kind, rng: &mut Rng) -> Self {
        let mut song = Song {
            kind,
            pitch: 3000.0,
            sweep: 1.0,
            length: 0.1,
            gap: 0.08,
            notes: (1, 1),
            steps: [1.0; 3],
            buzz: (0.0, 0.0),
        };
        match kind {
            Kind::Chirp => {
                song.pitch = rng.between(2500.0, 5000.0);
                song.sweep = if rng.uniform() < 0.5 {
                    rng.between(0.5, 0.8)
                } else {
                    rng.between(1.2, 1.6)
                };
                song.length = rng.between(0.05, 0.2);
                song.gap = rng.between(0.04, 0.12);
                song.notes = (1, 4);
                song.buzz = (rng.between(30.0, 80.0), rng.between(0.0, 0.05));
            }
            Kind::Trill => {
                song.pitch = rng.between(3000.0, 6000.0);
                song.sweep = rng.between(0.8, 0.95);
                let rate = rng.between(10.0, 20.0);
                song.length = rng.between(0.4, 0.7) / rate;
                song.gap = 1.0 / rate - song.length;
                song.notes = (10, 20);
                song.buzz = (rng.between(60.0, 120.0), 0.02);
            }
            Kind::Whistle => {
                song.pitch = rng.between(1800.0, 3500.0);
                song.sweep = rng.between(0.97, 1.04);
                song.length = rng.between(0.15, 0.3);
                song.gap = rng.between(0.06, 0.12);
                song.notes = (2, 3);
                for step in &mut song.steps {
                    *step = STEPS[(rng.uniform() * STEPS.len() as f32) as usize % STEPS.len()];
                }
                song.buzz = (rng.between(5.0, 7.0), 0.01);
            }
            Kind::Lark => {
                song.pitch = rng.between(2500.0, 4500.0);
                song.length = 0.08;
                song.gap = 0.015;
                song.notes = (60, 250);
                song.buzz = (rng.between(40.0, 90.0), 0.03);
            }
        }
        song
    }

    /// Note `index` of a call.
    fn note(&self, index: u32, rng: &mut Rng) -> Note {
        let jitter = 1.0 + 0.02 * rng.noise();
        let (from, to, length, gap) = match self.kind {
            Kind::Chirp | Kind::Trill => {
                // A trill's notes fall a little as it goes.
                let fall = if self.kind == Kind::Trill {
                    1.0 - 0.008 * index as f32
                } else {
                    1.0
                };
                let from = self.pitch * fall * jitter;
                (from, from * self.sweep, self.length, self.gap)
            }
            Kind::Whistle => {
                let from = self.pitch * self.steps[index as usize % 3] * jitter;
                (from, from * self.sweep, self.length, self.gap)
            }
            Kind::Lark => {
                let from = self.pitch * rng.between(0.8, 1.4);
                let to = from * rng.between(0.7, 1.4);
                (
                    from,
                    to,
                    rng.between(0.04, 0.12),
                    rng.between(0.0, 2.0 * self.gap),
                )
            }
        };
        Note {
            from,
            to,
            length,
            gap: gap * (1.0 + 0.1 * rng.noise()),
            level: 0.7 + 0.3 * rng.uniform(),
        }
    }
}

/// A note being sung.
#[derive(Clone, Copy, Debug, Default)]
struct Note {
    /// Its pitch at the start and the end (Hz), how long it lasts and the gap after it
    /// (s), its level (of the bird's).
    from: f32,
    to: f32,
    length: f32,
    gap: f32,
    level: f32,
}

/// One bird (or the slot for one).
#[derive(Clone, Copy)]
pub(super) struct Bird {
    lark: bool,
    song: Option<Song>,
    /// Where it is: pan, gain, and its low-pass's share.
    pan: f32,
    gain: f32,
    dull: f32,
    /// Calls left before another takes its place.
    calls: u32,
    /// Seconds until the next note (or call).
    wait: f32,
    /// Notes left in the call under way (after the one sounding) and the next's number.
    notes: u32,
    index: u32,
    note: Note,
    /// The note's age (s) while one sounds.
    age: f32,
    sounding: bool,
    phase: f32,
    buzz: f32,
    low: Smooth,
}

impl Bird {
    pub(super) fn new(lark: bool, rng: &mut Rng) -> Self {
        Bird {
            lark,
            song: None,
            pan: 0.0,
            gain: 0.0,
            dull: 1.0,
            calls: 0,
            wait: rng.between(0.0, if lark { 4.0 } else { 2.0 }),
            notes: 0,
            index: 0,
            note: Note::default(),
            age: 0.0,
            sounding: false,
            phase: 0.0,
            buzz: 0.0,
            low: Smooth::default(),
        }
    }

    /// Another bird in this slot: a song and a place of its own.
    fn arrive(&mut self, rng: &mut Rng) {
        let (kind, distance, pan) = if self.lark {
            let distance = rng.between(SKY.0, SKY.1);
            (Kind::Lark, distance, 0.4 * rng.noise())
        } else {
            let kind =
                [Kind::Chirp, Kind::Trill, Kind::Whistle][(rng.uniform() * 3.0) as usize % 3];
            (kind, rng.between(PERCH.0, PERCH.1), 0.9 * rng.noise())
        };
        self.song = Some(Song::new(kind, rng));
        self.pan = pan;
        self.gain = NEAR / distance;
        self.dull = share(NEAR_CUTOFF * (NEAR / distance).sqrt());
        self.calls = rng.between(CALLS.0, CALLS.1) as u32;
        if self.lark {
            self.calls = self.calls.min(3);
        }
    }

    /// Advances by `dt`: the mono sample. Between calls it only sings another while
    /// `singing`.
    pub(super) fn next(&mut self, rng: &mut Rng, dt: f32, singing: bool) -> f32 {
        if !self.sounding {
            self.wait -= dt;
            if self.wait > 0.0 {
                return 0.0;
            }
            if self.notes == 0 {
                // Between calls: sing another if there's room for this bird.
                if !singing {
                    self.wait = IDLE;
                    return 0.0;
                }
                if self.calls == 0 || self.song.is_none() {
                    self.arrive(rng);
                }
                let Some(song) = self.song else {
                    return 0.0;
                };
                self.calls -= 1;
                self.notes = rng.between(song.notes.0 as f32, song.notes.1 as f32 + 1.0) as u32;
                self.notes = self.notes.clamp(song.notes.0, song.notes.1);
                self.index = 0;
            }
            let Some(song) = self.song else {
                return 0.0;
            };
            self.note = song.note(self.index, rng);
            self.index += 1;
            self.notes -= 1;
            self.age = 0.0;
            self.sounding = true;
        }
        let Some(song) = self.song else {
            return 0.0;
        };
        let note = self.note;
        self.age += dt;
        let t = (self.age / note.length).min(1.0);
        self.buzz = (self.buzz + song.buzz.0 * dt).fract();
        let pitch = (note.from + (note.to - note.from) * t) * (1.0 + song.buzz.1 * sine(self.buzz));
        self.phase = (self.phase + pitch * dt).fract();
        let envelope = sine(0.5 * t);
        let tone = sine(self.phase) + HARMONIC * sine((2.0 * self.phase).fract());
        let level = if self.lark { LARK } else { BIRD };
        let out = level * self.gain * note.level * envelope * envelope * tone;
        if self.age >= note.length {
            self.sounding = false;
            self.wait = if self.notes > 0 {
                note.gap
            } else {
                let pause = if self.lark { LARK_PAUSE } else { PAUSE };
                rng.between(pause.0, pause.1)
            };
        }
        self.low.process(out, self.dull)
    }

    /// Lets `step` (s) go by if it would be silent all that while (between notes, or
    /// waiting longer): whether it did.
    pub(super) fn idle(&mut self, step: f32) -> bool {
        let idle = !self.sounding && self.wait > step;
        if idle {
            self.wait -= step;
        }
        idle
    }

    pub(super) fn pan(&self) -> f32 {
        self.pan
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SAMPLE_RATE;

    /// Each kind of song stays in its band and a bird repeats its own.
    #[test]
    fn songs_stay_in_their_bands() {
        let mut rng = Rng(0x1234_5678);
        for kind in [Kind::Chirp, Kind::Trill, Kind::Whistle, Kind::Lark] {
            for _ in 0..50 {
                let song = Song::new(kind, &mut rng);
                for index in 0..song.notes.1 {
                    let note = song.note(index, &mut rng);
                    for pitch in [note.from, note.to] {
                        assert!((1000.0..9000.0).contains(&pitch), "{kind:?} {pitch}");
                    }
                    assert!(note.length > 0.01 && note.length < 0.35 && note.gap >= 0.0);
                }
            }
        }
    }

    #[test]
    fn a_bird_sings_calls_with_pauses_and_stops_when_not_singing() {
        let mut rng = Rng(0x9e37_79b9);
        let mut bird = Bird::new(false, &mut rng);
        let dt = 1.0 / SAMPLE_RATE as f32;
        let seconds = |bird: &mut Bird, rng: &mut Rng, singing: bool, s: f32| {
            let (mut sounding, mut peak) = (0, 0.0f32);
            for _ in 0..(s * SAMPLE_RATE as f32) as usize {
                let out = bird.next(rng, dt, singing);
                peak = peak.max(out.abs());
                sounding += usize::from(out.abs() > 1e-4);
            }
            (sounding as f32 / SAMPLE_RATE as f32, peak)
        };
        let (sung, peak) = seconds(&mut bird, &mut rng, true, 30.0);
        assert!(
            sung > 0.5 && sung < 20.0 && peak < BIRD * 1.2,
            "{sung} {peak}"
        );
        // Told to stop, it finishes its call and is silent.
        seconds(&mut bird, &mut rng, false, 3.0);
        assert_eq!(seconds(&mut bird, &mut rng, false, 10.0).0, 0.0);
    }
}
