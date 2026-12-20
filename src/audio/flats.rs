//! Tires that pop (`Tread::popped`): part of the effects' synth (`effects`), heard through
//! the cabin from the driver's seat as the car's other sounds.
//!
//! - **Bang**: any car's tire bursting, ours and the cars around (from `Motion`'s wheels'
//!   `flat`, so other players' and AI racers' too; nothing new sent). A crack (a
//!   millisecond of broadband noise), a boom under it (a sine gliding down, dying fast),
//!   and the air rushing out (a hiss through a band, dying over a few tenths). Placed as
//!   the water's splashes: panned from the camera, quieter with distance.
//! - **Flapping**: our car driven on a flat. The flattened carcass slaps the road once a
//!   turn of the wheel: a thump (a low resonance rung by a click of noise) and a rubbery
//!   slap above it, with a rumble of low noise, louder the faster it rolls.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, Ordering};

use bevy::prelude::*;

use super::placing::Reach;
use super::{Resonator, SAMPLE_RATE, read, store};
use crate::car::{Car, Spectating};
use crate::looks::Motion;

/// Bangs sounding at once, and how far (m) one is heard; as loud as our own car's within
/// `NEAR` (m), falling with the distance beyond.
const BANGS: usize = 3;
const HEARD: f32 = 200.0;
const NEAR: f32 = 6.0;
const REACH: Reach = Reach {
    near: NEAR,
    range: HEARD,
};
/// The bang's levels: the crack, the boom, the hiss.
const CRACK: f32 = 0.6;
const BOOM: f32 = 0.5;
const HISS: f32 = 0.12;
/// How long the crack lasts (s); the boom glides from the first to the second pitch (Hz)
/// and dies over the third (s); the hiss's band (Hz, Q) and how long it dies over (s).
const CRACK_LENGTH: f32 = 0.0015;
const BOOM_PITCH: (f32, f32, f32) = (110.0, 45.0, 0.09);
const HISS_BAND: (f32, f32) = (3000.0, 0.7);
const HISS_DIE: f32 = 0.35;

/// The flapping's level at `FLAP_SPEED` (m/s) and over, its thump's and slap's
/// resonances (Hz, Q) and gains, how long a slap's click lasts (s), the rumble's low-pass
/// (Hz) and level (of the thumps'), and how quickly it follows (s).
const FLAP: f32 = 0.25;
const FLAP_SPEED: f32 = 15.0;
const THUMP: (f32, f32, f32) = (85.0, 2.5, 1.0);
const SLAP: (f32, f32, f32) = (420.0, 4.0, 0.35);
const CLICK: f32 = 0.004;
const RUMBLE: (f32, f32) = (160.0, 0.25);
const FLAP_GLIDE: f32 = 0.08;

/// Targets the game sets and the voice reads (f32 bits in atomics; see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// Bangs asked for, round the slots: a counter (above the lowest 16 bits), the
    /// strength (8 bits) and the pan (8 bits).
    bang: [AtomicU32; BANGS],
    next: AtomicU32,
    /// Our car's flapping: level (0..1), the wheel's turns a second and pan.
    flap: [AtomicU32; 3],
}

super::mixer::words!(Cues: bang, next, flap);

impl Cues {
    /// A bang of `strength` (0..1, the distance's volume in it) from `pan` (-1..1).
    fn bang(&self, strength: f32, pan: f32) {
        let slot = self.next.fetch_add(1, Ordering::Relaxed) as usize % BANGS;
        let atomic = &self.bang[slot];
        let strength = (strength.clamp(0.0, 1.0) * 255.0).round() as u32;
        let pan = ((pan.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u32;
        let count = (atomic.load(Ordering::Relaxed) >> 16).wrapping_add(1);
        atomic.store(count << 16 | strength << 8 | pan, Ordering::Relaxed);
    }

    fn set_flap(&self, level: f32, turns: f32, pan: f32) {
        for (atomic, value) in self.flap.iter().zip([level, turns, pan]) {
            store(atomic, value);
        }
    }
}

/// How loud a sound is from `distance` (m) away.
fn volume(distance: f32) -> f32 {
    REACH.volume(distance)
}

/// How loud a flat flaps (0..1) rolling at `speed` (m/s).
fn flapping(speed: f32) -> f32 {
    (speed.abs() / FLAP_SPEED).min(1.0)
}

/// Every car's tires bursting (a car first seen with a flat doesn't bang: it popped before
/// we saw it), and our car's flats flapping, heard from the camera.
#[allow(clippy::too_many_arguments)]
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    (engine, sound, spectating): (
        Res<super::EngineAudio>,
        Res<super::SoundSettings>,
        Res<Spectating>,
    ),
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    cars: Query<(Entity, &Motion, &GlobalTransform)>,
    ours: Query<(&Car, &GlobalTransform)>,
    mut seen: Local<[HashMap<Entity, [bool; 4]>; 2]>,
) {
    let cues = effects.flats();
    let quiet = sound.master() == 0.0 || engine.hushed;
    let camera = cameras.single().ok();
    // This frame's into the other map (both kept: their room reused).
    let [seen, still] = &mut *seen;
    still.clear();
    for (entity, motion, transform) in &cars {
        let flat = motion.wheels.each_ref().map(|wheel| wheel.flat);
        let before = seen.get(&entity).copied().unwrap_or(flat);
        still.insert(entity, flat);
        let (Some(camera), false) = (camera, quiet) else {
            continue;
        };
        let at = transform.translation();
        let distance = at.distance(camera.translation());
        let burst = flat.iter().zip(before).any(|(&now, was)| now && !was);
        if burst && distance < HEARD {
            let pan = 0.6 * super::pan(at - camera.translation(), camera.right());
            cues.bang(volume(distance), pan);
        }
    }
    std::mem::swap(seen, still);

    // Our car on a flat: the loudest of its flats, as fast as that wheel turns.
    let mut flap = (0.0f32, 0.0f32, 0.0f32);
    if let (Ok((car, transform)), false, None) = (ours.single(), quiet, &spectating.0) {
        let (ear, right) = camera.map_or((transform.translation(), Dir3::X), |camera| {
            (camera.translation(), camera.right())
        });
        for (corner, axle) in car.corners.iter().zip(&car.setup.corners) {
            if !corner.tread.popped() || corner.contact.is_none() {
                continue;
            }
            let (tire, _) = corner.rolls_on(&axle.tire);
            let speed = corner.omega * tire.radius;
            let level = flapping(speed);
            if level > flap.0 {
                let at = transform.transform_point(corner.pose.wheel_center);
                flap = (
                    level,
                    corner.omega.abs() / TAU,
                    0.6 * super::pan(at - ear, right),
                );
            }
        }
    }
    cues.set_flap(flap.0, flap.1, flap.2);
}

/// One bang sounding.
#[derive(Clone, Copy, Default)]
struct Bang {
    playing: bool,
    age: f32,
    strength: f32,
    pan: f32,
    boom: f32,
    hiss: Resonator,
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1.
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

/// The flats' synth: the bangs and our car's flapping, in stereo.
pub(super) struct FlatsVoice {
    bangs: [Bang; BANGS],
    /// The last bang counters seen.
    seen: [u32; BANGS],
    seed: u32,
    /// The flapping: its level and pan as they glide, how far round the wheel is
    /// (turns), how long since the last slap (s), its resonances and the rumble's
    /// low-pass.
    level: f32,
    pan: f32,
    turn: f32,
    since: f32,
    thump: Resonator,
    slap: Resonator,
    rumble: f32,
}

impl FlatsVoice {
    pub(super) fn new(cues: &Cues) -> Self {
        let mut thump = Resonator::default();
        thump.tune(THUMP.0, THUMP.1);
        let mut slap = Resonator::default();
        slap.tune(SLAP.0, SLAP.1);
        Self {
            bangs: [Bang::default(); BANGS],
            seen: cues.bang.each_ref().map(|a| a.load(Ordering::Relaxed)),
            seed: 0x1b87_3593,
            level: 0.0,
            pan: 0.0,
            turn: 0.0,
            since: 1.0,
            thump,
            slap,
            rumble: 0.0,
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
        let rate = SAMPLE_RATE as f32;
        let dt = 1.0 / rate;
        for slot in 0..BANGS {
            let value = cues.bang[slot].load(Ordering::Relaxed);
            if value != self.seen[slot] {
                self.seen[slot] = value;
                let mut hiss = Resonator::default();
                hiss.tune(HISS_BAND.0, HISS_BAND.1);
                self.bangs[slot] = Bang {
                    playing: true,
                    age: 0.0,
                    strength: ((value >> 8) & 0xff) as f32 / 255.0,
                    pan: (value & 0xff) as f32 / 127.5 - 1.0,
                    boom: 0.0,
                    hiss,
                };
            }
        }
        let (mut left, mut right) = (0.0, 0.0);
        for slot in 0..BANGS {
            if !self.bangs[slot].playing {
                continue;
            }
            let (crack_noise, hiss_noise) = (self.noise(), self.noise());
            let bang = &mut self.bangs[slot];
            let t = bang.age;
            bang.age += dt;
            let crack = if t < CRACK_LENGTH {
                CRACK * crack_noise
            } else {
                0.0
            };
            let (high, low, die) = BOOM_PITCH;
            let pitch = low + (high - low) * (-t / die).exp();
            bang.boom = (bang.boom + pitch * dt).fract();
            let boom = BOOM * (TAU * bang.boom).sin() * (-t / die).exp();
            let hiss = HISS
                * band_gain(HISS_BAND.0, HISS_BAND.1)
                * bang.hiss.process(hiss_noise)
                * (-t / HISS_DIE).exp();
            let out = bang.strength * (crack + boom + hiss);
            let angle = (bang.pan + 1.0) * PI / 4.0;
            left += out * angle.cos() * 2f32.sqrt();
            right += out * angle.sin() * 2f32.sqrt();
            if t > 6.0 * HISS_DIE {
                bang.playing = false;
            }
        }

        // The flapping: a slap each turn of the wheel.
        let [level, turns, pan] = cues.flap.each_ref().map(read);
        let share = dt / FLAP_GLIDE;
        self.level += (level.clamp(0.0, 1.0) - self.level) * share;
        self.pan += (pan.clamp(-1.0, 1.0) - self.pan) * share;
        if self.level < 1e-4 {
            return (left, right);
        }
        self.turn += turns.clamp(0.0, 60.0) * dt;
        if self.turn >= 1.0 {
            self.turn -= 1.0;
            self.since = 0.0;
        }
        self.since += dt;
        let noise = self.noise();
        let click = if self.since < CLICK { noise } else { 0.0 };
        // Each band back to an RMS of 1 for the click's noise, ringing on after it.
        let thump = THUMP.2 * band_gain(THUMP.0, THUMP.1) * self.thump.process(click);
        let slap = SLAP.2 * band_gain(SLAP.0, SLAP.1) * self.slap.process(click);
        self.rumble += (self.noise() - self.rumble) * TAU * RUMBLE.0 / rate;
        let out = FLAP * self.level * (thump + slap + RUMBLE.1 * self.rumble);
        let angle = (self.pan + 1.0) * PI / 4.0;
        (
            left + out * angle.cos() * 2f32.sqrt(),
            right + out * angle.sin() * 2f32.sqrt(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `seconds` of the voice after `cue` (RMS, peak).
    fn render(cue: impl FnOnce(&Cues), seconds: f32) -> (f32, f32) {
        let cues = Cues::default();
        let mut voice = FlatsVoice::new(&cues);
        cue(&cues);
        let n = (seconds * SAMPLE_RATE as f32) as usize;
        let (mut sum, mut peak) = (0.0, 0.0f32);
        for _ in 0..n {
            let (l, r) = voice.frame(&cues);
            sum += l * l + r * r;
            peak = peak.max(l.abs()).max(r.abs());
        }
        ((sum / (2 * n) as f32).sqrt(), peak)
    }

    #[test]
    fn a_tire_bursts_with_a_bang_and_a_flat_flaps_with_speed() {
        let (rms, peak) = render(|cues| cues.bang(1.0, 0.0), 0.5);
        println!("bang: RMS {rms:.3}, peak {peak:.2}");
        assert!(peak > 0.5 && rms > 0.02, "{rms} {peak}");
        // Far off, quieter; it dies away.
        let (far, _) = render(|cues| cues.bang(volume(60.0), 0.0), 0.5);
        assert!(far < 0.2 * rms, "{far}");
        let cues = Cues::default();
        let mut voice = FlatsVoice::new(&cues);
        cues.bang(1.0, 0.0);
        for _ in 0..SAMPLE_RATE * 3 {
            voice.frame(&cues);
        }
        assert_eq!(voice.frame(&cues), (0.0, 0.0));
        // Flapping: louder rolling faster.
        let flap = |speed: f32| {
            render(
                |cues| cues.set_flap(flapping(speed), speed / (TAU * 0.27), 0.0),
                1.0,
            )
            .0
        };
        let (slow, fast) = (flap(3.0), flap(20.0));
        println!("flapping: RMS {slow:.3} at 3 m/s, {fast:.3} at 20");
        assert!(fast > 2.0 * slow && slow > 0.001, "{slow} {fast}");
        assert_eq!(flap(0.0), 0.0);
    }
}
