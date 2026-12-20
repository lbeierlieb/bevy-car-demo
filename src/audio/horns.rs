//! Horns: part of the effects' synth (`effects`), heard through the cabin from the driver's
//! seat as the car's other sounds.
//!
//! Every car honking around, ours too (`Motion`'s lamps say it honks, `Horn::of` its
//! `Looks`' tree which horn; a car without one is silent), and traffic's lorries (a rig
//! honking sounds the lorry's air horn, `Kind::Lorry`: only lorries honk of the rigs): the
//! nearest few, each in a slot of its own while it honks, placed as the other effects
//! (panned from the camera, quieter and duller with distance).
//!
//! A horn is a diaphragm driven against a stop: a tone rich in harmonics at its pitch
//! (a sine driven into a soft clip, harder for the raspier ones) through the horn's own
//! resonance (the disc's, or a trumpet's bell). Each kind's tones (`Voice`) sound
//! together, each drifting a little in pitch, with a little roughness in its level; a
//! quick attack and release. The classic horn's vibrator rises to its pitch as it starts
//! and buzzes (its tone pulses at a subharmonic).

use std::f32::consts::{PI, TAU};
use std::sync::atomic::AtomicU32;

use bevy::prelude::*;

use super::placing::{self, Reach};
use super::{Resonator, SAMPLE_RATE, read, store};
use crate::items::Horn;
use crate::looks::{Looks, Motion, Rig};

/// Horns heard at once (the nearest), and how far (m) one is heard; as loud as our own
/// car's within `NEAR` (m), falling with the distance beyond (faded out over the last
/// fifth), duller with distance (a low-pass from `NEAR_CUTOFF` Hz at `NEAR`, falling with
/// the square root of the distance).
pub(super) const SLOTS: usize = 4;
pub(super) const HEARD: f32 = 200.0;
const NEAR: f32 = 6.0;
const NEAR_CUTOFF: f32 = 12_000.0;
const REACH: Reach = Reach {
    near: NEAR,
    range: HEARD,
};
/// How loud a horn is at `NEAR` (before its kind's own `Voice::level`).
const LEVEL: f32 = 0.6;
/// Attack and release (s): how long a horn takes to sound and to die.
const ATTACK: f32 = 0.012;
const RELEASE: f32 = 0.04;
/// How quickly gain and pan follow their cues (s).
const GLIDE: f32 = 0.02;
/// Pitch drift: depth (share) and how quickly it wanders (Hz); level roughness: depth and
/// its band (Hz).
const DRIFT: (f32, f32) = (0.004, 3.0);
const ROUGH: (f32, f32) = (0.12, 60.0);

/// How a kind of horn sounds.
pub(super) struct Voice {
    /// Its tones (Hz), sounding together.
    pub(super) tones: &'static [f32],
    /// How hard each tone's sine is driven into the clip (more: more harmonics, raspier).
    drive: f32,
    /// The horn's resonance (Hz, Q) and how much of the tone goes through it (the rest
    /// straight).
    resonance: (f32, f32, f32),
    /// Its loudness against the others.
    level: f32,
    /// The classic horn's vibrator: it starts at this share of its pitch and rises over
    /// the time (s); it buzzes at its pitch over this (a subharmonic pulse of this depth).
    rise: (f32, f32),
    buzz: (f32, f32),
}

/// What a horn sounding is: a car's (the kind fitted) or a lorry's air horn (no part in
/// the catalogue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Car(Horn),
    Lorry,
}

impl Kind {
    /// Every kind: the cars' in `Horn::ALL`'s order, then the lorry's.
    pub(super) fn all() -> impl Iterator<Item = Kind> {
        (Horn::ALL.into_iter().map(Kind::Car)).chain([Kind::Lorry])
    }

    /// A short name, for files and logs.
    #[cfg(test)]
    pub(super) fn slug(self) -> &'static str {
        match self {
            Kind::Car(horn) => horn.slug(),
            Kind::Lorry => "lorry",
        }
    }

    /// The horn of a car with these `looks`, or of a rig (traffic's lorry; none for a car
    /// without one).
    fn of(looks: Option<&Looks>, rig: Option<&Rig>) -> Option<Kind> {
        match (looks, rig) {
            (Some(looks), _) => Horn::of(&looks.build.catalogue, &looks.car).map(Kind::Car),
            (None, Some(_)) => Some(Kind::Lorry),
            (None, None) => None,
        }
    }
}

/// Each kind's voice.
pub(super) fn voice(kind: Kind) -> &'static Voice {
    let horn = match kind {
        Kind::Car(horn) => horn,
        // A lorry's air horn: two long trumpets a major third apart, deep and brassy,
        // sliding up to pitch as the air gets the diaphragms going; the loudest.
        Kind::Lorry => {
            return &Voice {
                tones: &[175.0, 220.0],
                drive: 4.0,
                resonance: (700.0, 1.4, 0.7),
                level: 1.6,
                rise: (0.88, 0.15),
                buzz: (1.0, 0.0),
            };
        }
    };
    match horn {
        // One disc, bright.
        Horn::Single => &Voice {
            tones: &[500.0],
            drive: 4.0,
            resonance: (2400.0, 2.5, 0.7),
            level: 1.0,
            rise: (1.0, 0.0),
            buzz: (1.0, 0.0),
        },
        // Two discs a major third apart: the usual car horn.
        Horn::Dual => &Voice {
            tones: &[410.0, 510.0],
            drive: 3.5,
            resonance: (2100.0, 2.0, 0.6),
            level: 0.8,
            rise: (1.0, 0.0),
            buzz: (1.0, 0.0),
        },
        // Two trumpets, lower and fuller: the bells ring lower, less of the bright edge.
        Horn::LowDual => &Voice {
            tones: &[350.0, 440.0],
            drive: 2.5,
            resonance: (1300.0, 1.6, 0.75),
            level: 0.9,
            rise: (1.0, 0.0),
            buzz: (1.0, 0.0),
        },
        // An electro-mechanical vibrator: rises to its pitch, raspy, buzzing.
        Horn::Classic => &Voice {
            tones: &[330.0],
            drive: 7.0,
            resonance: (1100.0, 3.0, 0.8),
            level: 0.9,
            rise: (0.55, 0.3),
            buzz: (2.0, 0.5),
        },
        // Three trumpets on a compressor: a major chord, loud.
        Horn::Air => &Voice {
            tones: &[330.0, 415.3, 493.9],
            drive: 3.0,
            resonance: (1500.0, 1.8, 0.7),
            level: 1.5,
            rise: (0.92, 0.08),
            buzz: (1.0, 0.0),
        },
    }
}

/// What each slot plays: the horn (its place in `Kind::all` + 1; 0 silent), its gain (the
/// distance's volume) and pan, and its low-pass (Hz). Set by the game, read by the voice
/// (see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    slots: [[AtomicU32; 4]; SLOTS],
}

super::mixer::words!(Cues: slots);

impl Cues {
    /// Slot `slot` honking with `horn` (none: silent) at `gain` from `pan` (-1..1), dulled
    /// to `cutoff` (Hz).
    pub(super) fn set(&self, slot: usize, horn: Option<Kind>, gain: f32, pan: f32, cutoff: f32) {
        let kind = horn.map_or(0.0, |horn| {
            (Kind::all().position(|k| k == horn).unwrap_or(0) + 1) as f32
        });
        for (atomic, value) in self.slots[slot].iter().zip([kind, gain, pan, cutoff]) {
            store(atomic, value);
        }
    }
}

/// How loud a horn is from `distance` (m) away, and how dull (the low-pass, Hz).
pub(super) fn heard(distance: f32) -> (f32, f32) {
    (REACH.volume(distance), REACH.cutoff(NEAR_CUTOFF, distance))
}

/// Every car honking within `HEARD` of the camera, the nearest `SLOTS`: each keeps its
/// slot while it honks.
#[allow(clippy::type_complexity)]
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    (engine, sound): (Res<super::EngineAudio>, Res<super::SoundSettings>),
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    cars: Query<(Entity, AnyOf<(&Looks, &Rig)>, &Motion, &GlobalTransform)>,
    mut playing: Local<[Option<Entity>; SLOTS]>,
) {
    let cues = effects.horns();
    let camera = cameras.single().ok();
    let quiet = sound.master() == 0.0 || engine.hushed;
    let mut honking: Vec<(Entity, Kind, f32, Vec3)> = Vec::new();
    if let (Some(camera), false) = (camera, quiet) {
        for (entity, (looks, rig), motion, transform) in &cars {
            if !motion.lamps.horn {
                continue;
            }
            let Some(horn) = Kind::of(looks, rig) else {
                continue;
            };
            let at = transform.translation();
            let distance = at.distance(camera.translation());
            if distance < HEARD {
                honking.push((entity, horn, distance, at));
            }
        }
    }
    honking.sort_by(|a, b| a.2.total_cmp(&b.2));
    honking.truncate(SLOTS);
    // Those still honking keep their slots; the rest take the free ones.
    placing::keep_slots(&mut *playing, honking.iter().map(|h| h.0));
    for (s, slot) in playing.iter().enumerate() {
        let found = slot.and_then(|entity| honking.iter().find(|h| h.0 == entity));
        match (found, camera) {
            (Some(&(_, horn, distance, at)), Some(camera)) => {
                let (gain, cutoff) = heard(distance);
                let pan = 0.6 * super::pan(at - camera.translation(), camera.right());
                cues.set(s, Some(horn), gain, pan, cutoff);
            }
            _ => {
                // Silent, keeping where it was (its release dies there).
                let [_, gain, pan, cutoff] = cues.slots[s].each_ref().map(read);
                cues.set(s, None, gain, pan, cutoff);
            }
        }
    }
}

/// One slot's horn sounding.
#[derive(Clone, Copy, Default)]
struct Sounding {
    /// The kind playing (or dying), and its envelope (0..1).
    horn: Option<Kind>,
    envelope: f32,
    /// How long since it started (s).
    age: f32,
    /// Each tone's phase (turns) and drift (a walk, -1..1); the buzz's phase.
    phases: [f32; 3],
    drift: [f32; 3],
    buzz: f32,
    /// The roughness's low-passed noise.
    rough: f32,
    gain: f32,
    pan: f32,
    resonance: Resonator,
    /// The distance's low-pass.
    dull: f32,
}

/// The horns' synth, in stereo.
pub(super) struct HornsVoice {
    slots: [Sounding; SLOTS],
    seed: u32,
}

impl HornsVoice {
    pub(super) fn new() -> Self {
        Self {
            slots: [Sounding::default(); SLOTS],
            seed: 0x2f6b_4e1d,
        }
    }

    /// Uniform noise from -1 to 1 (xorshift).
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// Advances by one sample, returning the left and right outputs.
    pub(super) fn frame(&mut self, cues: &Cues) -> (f32, f32) {
        let dt = 1.0 / SAMPLE_RATE as f32;
        let (mut left, mut right) = (0.0, 0.0);
        for s in 0..SLOTS {
            let [kind, gain, pan, cutoff] = cues.slots[s].each_ref().map(read);
            let asked = (kind >= 1.0)
                .then(|| Kind::all().nth(kind as usize - 1))
                .flatten();
            let slot = &mut self.slots[s];
            if asked.is_none() && slot.envelope <= 0.0 {
                slot.horn = None;
                continue;
            }
            // A new horn (or another kind) starts afresh.
            if let Some(horn) = asked
                && (slot.horn != Some(horn) || slot.envelope <= 0.0)
            {
                let voice = voice(horn);
                let mut resonance = Resonator::default();
                resonance.tune(voice.resonance.0, voice.resonance.1);
                *slot = Sounding {
                    horn: Some(horn),
                    gain: gain.clamp(0.0, 1.0),
                    pan: pan.clamp(-1.0, 1.0),
                    resonance,
                    ..default()
                };
            }
            let Some(horn) = slot.horn else { continue };
            let voice = voice(horn);
            let share = dt / GLIDE;
            slot.gain += (gain.clamp(0.0, 1.0) - slot.gain) * share;
            slot.pan += (pan.clamp(-1.0, 1.0) - slot.pan) * share;
            slot.envelope = if asked.is_some() {
                (slot.envelope + dt / ATTACK).min(1.0)
            } else {
                (slot.envelope - dt / RELEASE).max(0.0)
            };
            slot.age += dt;
            let rise = voice.rise.0
                + (1.0 - voice.rise.0) * (slot.age / voice.rise.1.max(1e-6)).min(1.0).powf(0.7);
            let mut tone = 0.0;
            let noises = [self.noise(), self.noise(), self.noise(), self.noise()];
            let slot = &mut self.slots[s];
            for (i, &pitch) in voice.tones.iter().enumerate() {
                // A walk in pitch, held within its depth.
                let walk = &mut slot.drift[i];
                *walk += (noises[i] * 0.5 - *walk) * TAU * DRIFT.1 * dt * 4.0;
                let frequency = pitch * rise * (1.0 + DRIFT.0 * *walk + 0.0006 * i as f32);
                slot.phases[i] = (slot.phases[i] + frequency * dt).fract();
                let x = (TAU * slot.phases[i]).sin();
                tone += (voice.drive * x).tanh() / voice.drive.tanh();
            }
            // Tones apart add up in power.
            tone /= (voice.tones.len() as f32).sqrt();
            // The classic horn's buzz: its tone pulsing at a subharmonic.
            if voice.buzz.1 > 0.0 {
                let frequency = voice.tones[0] * rise / voice.buzz.0;
                slot.buzz = (slot.buzz + frequency * dt).fract();
                let pulse = 0.5 + 0.5 * (TAU * slot.buzz).cos();
                tone *= 1.0 - voice.buzz.1 + voice.buzz.1 * pulse * 2.0;
            }
            slot.rough += (noises[3] - slot.rough) * TAU * ROUGH.1 * dt;
            tone *= 1.0 + ROUGH.0 * slot.rough * 3.0;
            let (_, q, through) = voice.resonance;
            let rung = slot.resonance.process(tone) * q.sqrt();
            let shaped = through * rung + (1.0 - through) * tone;
            let k = (TAU * cutoff.clamp(200.0, 20_000.0) * dt).min(1.0);
            slot.dull += (shaped - slot.dull) * k;
            let out = LEVEL * voice.level * slot.envelope * slot.gain * slot.dull;
            let angle = (slot.pan + 1.0) * PI / 4.0;
            left += out * angle.cos() * 2f32.sqrt();
            right += out * angle.sin() * 2f32.sqrt();
        }
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice playing `horn` for `on` seconds then silent for `off`, near: the frames.
    fn render(horn: Kind, on: f32, off: f32) -> Vec<(f32, f32)> {
        let cues = Cues::default();
        let mut voice = HornsVoice::new();
        let mut frames = Vec::new();
        cues.set(0, Some(horn), 1.0, 0.0, NEAR_CUTOFF);
        for _ in 0..(on * SAMPLE_RATE as f32) as usize {
            frames.push(voice.frame(&cues));
        }
        cues.set(0, None, 1.0, 0.0, NEAR_CUTOFF);
        for _ in 0..(off * SAMPLE_RATE as f32) as usize {
            frames.push(voice.frame(&cues));
        }
        frames
    }

    /// The level of `frequency` (Hz) in `samples` (Goertzel, normalised to an amplitude).
    fn level_at(samples: &[f32], frequency: f32) -> f32 {
        let w = TAU * frequency / SAMPLE_RATE as f32;
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        let c = 2.0 * (w as f64).cos();
        for &x in samples {
            let s = x as f64 + c * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        let power = s1 * s1 + s2 * s2 - c * s1 * s2;
        (2.0 * power.sqrt() / samples.len() as f64) as f32
    }

    fn rms(frames: &[(f32, f32)]) -> f32 {
        let sum: f32 = frames.iter().map(|(l, r)| l * l + r * r).sum();
        (sum / (2 * frames.len()).max(1) as f32).sqrt()
    }

    #[test]
    fn each_horn_sounds_its_tones_only_while_it_honks() {
        let rate = SAMPLE_RATE as f32;
        for horn in Kind::all() {
            let frames = render(horn, 1.0, 0.5);
            // Settled (the classic's rise done): its tones stand out of the spectrum, below
            // them (away from the classic's buzz an octave down) hardly anything.
            let mono: Vec<f32> = frames[(0.5 * rate) as usize..(1.0 * rate) as usize]
                .iter()
                .map(|(l, r)| l + r)
                .collect();
            let tones = voice(horn).tones;
            let lowest = tones.iter().copied().fold(f32::MAX, f32::min);
            let floor = level_at(&mono, lowest * 0.62).max(level_at(&mono, lowest * 0.77));
            for &tone in tones {
                let peak = level_at(&mono, tone);
                println!(
                    "{}: {tone} Hz {peak:.4}, floor {floor:.5}, RMS {:.3}",
                    horn.slug(),
                    rms(&frames[..rate as usize])
                );
                assert!(
                    peak > 8.0 * floor,
                    "{horn:?} at {tone} Hz: {peak} vs {floor}"
                );
                // Off by 4 %, much less.
                let off = level_at(&mono, tone * 1.04).max(level_at(&mono, tone * 0.96));
                assert!(peak > 3.0 * off, "{horn:?} at {tone} Hz: {peak} vs {off}");
            }
            // Loud while held, silent within the release after.
            let held = rms(&frames[(0.2 * rate) as usize..rate as usize]);
            assert!(held > 0.05, "{horn:?}: {held}");
            let after = &frames[(1.0 * rate + 6.0 * RELEASE * rate) as usize..];
            assert!(after.iter().all(|&(l, r)| l == 0.0 && r == 0.0), "{horn:?}");
        }
    }

    /// Writes a WAV of each kind (`horn-<kind>.wav`, into `HORN_WAVS` or the current
    /// folder), for listening: a short toot, a long honk, then the long honk from 15 m on
    /// the left and 60 m on the right.
    #[test]
    #[ignore]
    fn write_horn_wavs() {
        let dir = std::env::var("HORN_WAVS").unwrap_or(".".into());
        let rate = SAMPLE_RATE as f32;
        for horn in Kind::all() {
            let cues = Cues::default();
            let mut voice = HornsVoice::new();
            let mut frames = Vec::new();
            for (on, off, distance, pan) in [
                (0.3, 0.7, NEAR, 0.0),
                (1.2, 0.8, NEAR, 0.0),
                (1.2, 0.8, 15.0, -0.6),
                (1.2, 1.0, 60.0, 0.6),
            ] {
                let (gain, cutoff) = heard(distance);
                cues.set(0, Some(horn), gain, pan, cutoff);
                frames.extend((0..(on * rate) as usize).map(|_| voice.frame(&cues)));
                cues.set(0, None, gain, pan, cutoff);
                frames.extend((0..(off * rate) as usize).map(|_| voice.frame(&cues)));
            }
            let frames: Vec<(f32, f32)> = (frames.into_iter())
                .map(|(l, r)| (l.tanh(), r.tanh()))
                .collect();
            let path = format!("{dir}/horn-{}.wav", horn.slug());
            super::super::write_wav(&path, &frames);
            println!("{path}");
        }
    }

    /// The lorry's air horn is deeper than any car's, and the loudest.
    #[test]
    fn a_lorrys_air_horn_is_deep_and_loud() {
        let rate = SAMPLE_RATE as f32;
        let held = |horn: Kind| rms(&render(horn, 1.0, 0.0)[(0.3 * rate) as usize..]);
        let lorry = held(Kind::Lorry);
        let lowest = |horn: Kind| voice(horn).tones.iter().copied().fold(f32::MAX, f32::min);
        for horn in Horn::ALL.map(Kind::Car) {
            let car = held(horn);
            println!("{}: RMS {car:.3}, lorry {lorry:.3}", horn.slug());
            assert!(lorry > car, "{horn:?}: {car} vs {lorry}");
            assert!(lowest(Kind::Lorry) < 0.6 * lowest(horn), "{horn:?}");
        }
        // A chord: two tones.
        assert_eq!(voice(Kind::Lorry).tones.len(), 2);
    }

    #[test]
    fn a_horn_far_off_is_quieter_and_duller() {
        let (near, near_cutoff) = heard(NEAR);
        let (far, far_cutoff) = heard(100.0);
        assert_eq!(near, 1.0);
        assert!(far < 0.1 && far_cutoff < 0.3 * near_cutoff);
        assert_eq!(heard(HEARD).0, 0.0);
    }
}
