//! The sting: a short sound when a car is tinted by an event's round (`looks::Tint`, an
//! Infected round's infected car), from that car: full in our own car, placed as the
//! bursting tires from the camera for the others around. Part of the effects' synth
//! (`effects`), mixed before the cabin as the car's other sounds.
//!
//! A car first seen tinted doesn't sting (it was tinted before we saw it); a tint going
//! (the round over) is silent. Nothing is sent for it but the tint.
//!
//! The sound: a stab of two tones a tritone apart (each with a few harmonics) sliding down
//! and wobbling as it dies, over a low thump, with a fizz of noise at its start.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

use super::placing::Reach;
use super::{Resonator, SAMPLE_RATE};
use crate::car::Car;
use crate::looks::{Looks, Tint};

/// Stings sounding at once, and how far (m) one is heard; full within `NEAR` (m).
const STINGS: usize = 3;
const HEARD: f32 = 150.0;
const NEAR: f32 = 8.0;
const REACH: Reach = Reach {
    near: NEAR,
    range: HEARD,
};
/// The stab: its level, its two tones (Hz), the share of each harmonic (the 1st, 2nd and
/// 3rd), how far down it slides (a share of the pitch) and how quickly (s), the wobble's
/// rate (Hz) and depth (a share of the pitch), its attack and how long it dies over (s).
const STAB: f32 = 0.15;
const TONES: [f32; 2] = [440.0, 622.25];
const HARMONICS: [f32; 3] = [1.0, 0.45, 0.25];
const SLIDE: (f32, f32) = (0.16, 0.35);
const WOBBLE: (f32, f32) = (9.0, 0.025);
const ATTACK: f32 = 0.008;
const DIE: f32 = 0.3;
/// The thump: its level, its pitch gliding from the first to the second (Hz), dying over
/// the third (s).
const THUMP: f32 = 0.3;
const THUMP_PITCH: (f32, f32, f32) = (80.0, 40.0, 0.12);
/// The fizz: its level, its band (Hz, Q) and how long it dies over (s).
const FIZZ: f32 = 0.05;
const FIZZ_BAND: (f32, f32) = (2500.0, 1.2);
const FIZZ_DIE: f32 = 0.12;
/// A sting is over after this long (s).
const LENGTH: f32 = 1.5;

/// Stings asked for, as the game sets them and the voice reads them (see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// Round the slots: a counter (above the lowest 16 bits), the strength (8 bits) and
    /// the pan (8 bits).
    sting: [AtomicU32; STINGS],
    next: AtomicU32,
}

super::mixer::words!(Cues: sting, next);

impl Cues {
    /// A sting of `strength` (0..1, the distance's volume in it) from `pan` (-1..1).
    fn sting(&self, strength: f32, pan: f32) {
        let slot = self.next.fetch_add(1, Ordering::Relaxed) as usize % STINGS;
        let atomic = &self.sting[slot];
        let strength = (strength.clamp(0.0, 1.0) * 255.0).round() as u32;
        let pan = ((pan.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u32;
        let count = (atomic.load(Ordering::Relaxed) >> 16).wrapping_add(1);
        atomic.store(count << 16 | strength << 8 | pan, Ordering::Relaxed);
    }

    /// How many stings were asked for so far.
    #[cfg(test)]
    pub(super) fn count(&self) -> u32 {
        self.next.load(Ordering::Relaxed)
    }
}

/// Every car tinted since the last frame stings, heard from the camera (ours as loud
/// wherever the camera is).
#[allow(clippy::type_complexity)]
pub(crate) fn cue(
    effects: Res<super::effects::Effects>,
    (engine, sound): (Option<Res<super::EngineAudio>>, Res<super::SoundSettings>),
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    cars: Query<(Entity, Has<Tint>, Has<Car>, &GlobalTransform), With<Looks>>,
    mut seen: Local<[HashMap<Entity, bool>; 2]>,
) {
    let quiet = sound.master() == 0.0 || engine.is_some_and(|engine| engine.hushed);
    let camera = cameras.single().ok();
    // This frame's into the other map (both kept: their room reused).
    let [seen, still] = &mut *seen;
    still.clear();
    for (entity, tinted, ours, transform) in &cars {
        let before = seen.get(&entity).copied().unwrap_or(tinted);
        still.insert(entity, tinted);
        let (Some(camera), false, true) = (camera, quiet, tinted && !before) else {
            continue;
        };
        let at = transform.translation();
        let (strength, pan) = if ours {
            (1.0, 0.0)
        } else {
            let pan = 0.6 * super::pan(at - camera.translation(), camera.right());
            (REACH.volume(at.distance(camera.translation())), pan)
        };
        if strength > 0.0 {
            effects.stings().sting(strength, pan);
        }
    }
    std::mem::swap(seen, still);
}

/// One sting sounding.
#[derive(Clone, Copy, Default)]
struct Sting {
    playing: bool,
    age: f32,
    strength: f32,
    pan: f32,
    /// The tones' phases (turns), the thump's.
    tones: [f32; 2],
    thump: f32,
    fizz: Resonator,
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1.
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

/// The stings' synth, in stereo.
pub(super) struct StingVoice {
    stings: [Sting; STINGS],
    /// The last counters seen.
    seen: [u32; STINGS],
    seed: u32,
}

impl StingVoice {
    pub(super) fn new(cues: &Cues) -> Self {
        Self {
            stings: [Sting::default(); STINGS],
            seen: cues.sting.each_ref().map(|a| a.load(Ordering::Relaxed)),
            seed: 0x2f6b_4c1d,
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
        for slot in 0..STINGS {
            let value = cues.sting[slot].load(Ordering::Relaxed);
            if value != self.seen[slot] {
                self.seen[slot] = value;
                let mut fizz = Resonator::default();
                fizz.tune(FIZZ_BAND.0, FIZZ_BAND.1);
                self.stings[slot] = Sting {
                    playing: true,
                    strength: ((value >> 8) & 0xff) as f32 / 255.0,
                    pan: (value & 0xff) as f32 / 127.5 - 1.0,
                    fizz,
                    ..default()
                };
            }
        }
        let (mut left, mut right) = (0.0, 0.0);
        for slot in 0..STINGS {
            if !self.stings[slot].playing {
                continue;
            }
            let noise = self.noise();
            let sting = &mut self.stings[slot];
            let t = sting.age;
            sting.age += dt;
            // The stab: sliding down, wobbling more as it dies.
            let slide = 1.0 - SLIDE.0 * (1.0 - (-t / SLIDE.1).exp());
            let wobble = 1.0 + WOBBLE.1 * (1.0 - (-t / DIE).exp()) * (TAU * WOBBLE.0 * t).sin();
            let envelope = (t / ATTACK).min(1.0) * (-t / DIE).exp();
            let mut stab = 0.0;
            for (phase, tone) in sting.tones.iter_mut().zip(TONES) {
                *phase = (*phase + tone * slide * wobble * dt).fract();
                stab += (HARMONICS.iter().enumerate())
                    .map(|(k, share)| share * (TAU * (k + 1) as f32 * *phase).sin())
                    .sum::<f32>();
            }
            let stab = STAB * envelope * stab;
            let (high, low, die) = THUMP_PITCH;
            let pitch = low + (high - low) * (-t / die).exp();
            sting.thump = (sting.thump + pitch * dt).fract();
            let thump =
                THUMP * (TAU * sting.thump).sin() * (t / ATTACK).min(1.0) * (-t / die).exp();
            let fizz = FIZZ
                * band_gain(FIZZ_BAND.0, FIZZ_BAND.1)
                * sting.fizz.process(noise)
                * (-t / FIZZ_DIE).exp();
            let out = sting.strength * (stab + thump + fizz);
            let angle = (sting.pan + 1.0) * PI / 4.0;
            left += out * angle.cos() * 2f32.sqrt();
            right += out * angle.sin() * 2f32.sqrt();
            if t > LENGTH {
                sting.playing = false;
            }
        }
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice's output after `cue`, for `seconds`.
    fn render(cue: impl FnOnce(&Cues), seconds: f32) -> Vec<(f32, f32)> {
        let cues = Cues::default();
        let mut voice = StingVoice::new(&cues);
        cue(&cues);
        let n = (seconds * SAMPLE_RATE as f32) as usize;
        (0..n).map(|_| voice.frame(&cues)).collect()
    }

    /// RMS and peak.
    fn level(frames: &[(f32, f32)]) -> (f32, f32) {
        let sum: f32 = frames.iter().map(|(l, r)| l * l + r * r).sum();
        let peak = (frames.iter()).fold(0.0f32, |p, (l, r)| p.max(l.abs()).max(r.abs()));
        ((sum / (2 * frames.len()) as f32).sqrt(), peak)
    }

    /// A sting is short and clear of clipping, quieter far off, and over in `LENGTH`.
    #[test]
    fn a_sting_is_short_and_dies_away() {
        let near = render(|cues| cues.sting(1.0, 0.0), 2.0);
        let rate = SAMPLE_RATE as usize;
        let (rms, peak) = level(&near[..rate / 2]);
        println!("sting: RMS {rms:.3}, peak {peak:.2} in its first half second");
        assert!(rms > 0.05 && peak < 0.8, "{rms} {peak}");
        // Mostly over within its first second.
        let (tail, _) = level(&near[rate..rate * 3 / 2]);
        assert!(tail < 0.05 * rms, "{tail}");
        assert_eq!(near[near.len() - 1], (0.0, 0.0));
        let far = render(|cues| cues.sting(REACH.volume(100.0), 0.0), 0.5);
        assert!(level(&far).0 < 0.2 * rms);
    }

    /// The sting to `STING_WAV` (default `sting.wav`): from our car, then from a car 40 m
    /// off to the left.
    #[test]
    #[ignore]
    fn write_sting_wav() {
        let path = std::env::var("STING_WAV").unwrap_or("sting.wav".into());
        let cues = Cues::default();
        let mut voice = StingVoice::new(&cues);
        let mut frames = Vec::new();
        for (strength, pan) in [(1.0, 0.0), (REACH.volume(40.0), -0.6)] {
            cues.sting(strength, pan);
            frames.extend((0..2 * SAMPLE_RATE).map(|_| voice.frame(&cues)));
        }
        crate::audio::write_wav(path, &frames);
    }
}
