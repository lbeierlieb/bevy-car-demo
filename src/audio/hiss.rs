//! Our tyres hissing on a wet road: part of the effects' synth (`effects`), mixed in
//! before the cabin, so from the driver's seat it's quieter and duller like the car's
//! other sounds. Our car's only (nothing sent), from its speed and the road's wetness as
//! its own step meets it (`Car::climate`), on paved ground (asphalt, cobbles).
//!
//! The water thrown off the treads hisses (a broad band of noise rising with the speed)
//! over a low swish of the water sheet, both growing with the speed and the wetness.

use std::f32::consts::{PI, TAU};
use std::sync::atomic::AtomicU32;

use bevy::prelude::*;

use super::{Resonator, SAMPLE_RATE, read, store};
use crate::car::{Car, Spectating};
use crate::physics::surface::Surface;

/// The hiss's level at `HISS_SPEED` (m/s) on a soaked road, growing with the speed up to
/// `HISS_MOST` of it; from `HISS_FROM` (m/s) up.
const HISS: f32 = 0.02;
const HISS_SPEED: f32 = 25.0;
const HISS_FROM: f32 = 1.0;
const HISS_MOST: f32 = 2.0;
/// The hiss's band's middle at `HISS_SPEED` (Hz, going with the speed's root, within the
/// range) and Q.
const PITCH: f32 = 2600.0;
const RANGE: (f32, f32) = (900.0, 6000.0);
const Q: f32 = 0.7;
/// The swish: its low-pass (Hz) and level against the hiss.
const SWISH: (f32, f32) = (500.0, 0.7);
/// How quickly the level and the speed follow (s).
const GLIDE: f32 = 0.15;
/// Samples between the band's retunings.
const BLOCK: u32 = 64;

/// Targets the game sets and the voice reads (f32 bits in atomics; see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// The hiss's level (0..`HISS_MOST`) and the speed (m/s).
    hiss: [AtomicU32; 2],
}

super::mixer::words!(Cues: hiss);

impl Cues {
    fn set(&self, level: f32, speed: f32) {
        store(&self.hiss[0], level);
        store(&self.hiss[1], speed);
    }
}

/// The hiss's level (1 at `HISS_SPEED` on a soaked road) for a car going at `speed` (m/s)
/// on a road `wet` (0..1) of `surface`.
pub(super) fn hiss(speed: f32, wet: f32, surface: Surface) -> f32 {
    let paved = matches!(surface, Surface::Asphalt | Surface::Cobbles);
    let speed = speed.abs();
    if !paved || wet <= 0.0 || speed <= HISS_FROM {
        return 0.0;
    }
    let grown = (speed - HISS_FROM) / (HISS_SPEED - HISS_FROM);
    wet.min(1.0) * grown.min(HISS_MOST)
}

/// Our car's hiss, from its speed, its climate's wetness and the ground under it.
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    (engine, sound, spectating): (
        Res<super::EngineAudio>,
        Res<super::SoundSettings>,
        Res<Spectating>,
    ),
    terrain: Option<Res<crate::terrain::Terrain>>,
    cars: Query<&Car>,
) {
    let quiet = sound.master() == 0.0 || engine.hushed || spectating.0.is_some();
    let (level, speed) = match (cars.single(), terrain, quiet) {
        (Ok(car), Some(terrain), false) => {
            let wet = car.climate.map_or(0.0, |climate| climate.now().1);
            let at = car.body.position;
            let surface = terrain.ground(at.x, at.z, at.y).surface;
            let speed = car.body.velocity.length();
            (hiss(speed, wet, surface), speed)
        }
        _ => (0.0, 0.0),
    };
    effects.hiss().set(level, speed);
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1.
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

/// The hiss's synth, in stereo (each side its own noise: four tyres).
pub(super) struct HissVoice {
    seed: u32,
    level: f32,
    speed: f32,
    tuned: f32,
    /// The band's gain as tuned, and the swish's low-pass share and gain (worked out
    /// once a block and once, not per sample).
    gain: f32,
    swish_share: f32,
    swish_gain: f32,
    tick: u32,
    band: [Resonator; 2],
    swish: [f32; 2],
}

impl HissVoice {
    pub(super) fn new() -> Self {
        let swish_share = 1.0 - (-TAU * SWISH.0 / SAMPLE_RATE as f32).exp();
        Self {
            seed: 0x6a09_e667,
            level: 0.0,
            speed: 0.0,
            tuned: 0.0,
            gain: 0.0,
            swish_share,
            swish_gain: 3f32.sqrt() / (swish_share / 2.0).sqrt(),
            tick: 0,
            band: [Resonator::default(); 2],
            swish: [0.0; 2],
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
        let [level, speed] = cues.hiss.each_ref().map(read);
        let share = 1.0 / (GLIDE * rate);
        self.level += (level.clamp(0.0, HISS_MOST) - self.level) * share;
        self.speed += (speed.clamp(0.0, 150.0) - self.speed) * share;
        if self.level < 1e-4 {
            self.tick = 0;
            return (0.0, 0.0);
        }
        // The band follows the speed once a block.
        if self.tick == 0 {
            let pitch = (PITCH * (self.speed / HISS_SPEED).sqrt()).clamp(RANGE.0, RANGE.1);
            if (pitch / self.tuned.max(1.0) - 1.0).abs() > 0.01 {
                for band in &mut self.band {
                    band.tune(pitch, Q);
                }
                self.tuned = pitch;
                self.gain = band_gain(pitch, Q);
            }
        }
        self.tick = (self.tick + 1) % BLOCK;
        let mut out = [0.0; 2];
        for (side, out) in out.iter_mut().enumerate() {
            let (a, b) = (self.noise(), self.noise());
            let hiss = self.gain * self.band[side].process(a);
            self.swish[side] += self.swish_share * (b - self.swish[side]);
            *out = HISS * self.level * (hiss + SWISH.1 * self.swish_gain * self.swish[side]);
        }
        (out[0], out[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tyres_hiss_on_wet_paved_roads_louder_with_speed() {
        assert_eq!(hiss(30.0, 0.0, Surface::Asphalt), 0.0);
        assert_eq!(hiss(30.0, 1.0, Surface::Grass), 0.0);
        assert_eq!(hiss(0.5, 1.0, Surface::Asphalt), 0.0);
        let (town, motorway) = (
            hiss(50.0 / 3.6, 1.0, Surface::Asphalt),
            hiss(130.0 / 3.6, 1.0, Surface::Asphalt),
        );
        assert!(
            town < motorway && motorway <= HISS_MOST,
            "{town} {motorway}"
        );
        assert!(hiss(130.0 / 3.6, 0.3, Surface::Asphalt) < motorway);
        // Rendered: about as loud as planned, silent at rest.
        let cues = Cues::default();
        cues.set(1.0, HISS_SPEED);
        let mut voice = HissVoice::new();
        for _ in 0..SAMPLE_RATE {
            voice.frame(&cues);
        }
        let n = SAMPLE_RATE as usize;
        let sum: f32 = (0..n)
            .map(|_| {
                let (l, r) = voice.frame(&cues);
                l * l + r * r
            })
            .sum();
        let rms = (sum / (2 * n) as f32).sqrt();
        assert!((0.01..0.06).contains(&rms), "{rms}");
        cues.set(0.0, 0.0);
        for _ in 0..2 * SAMPLE_RATE {
            voice.frame(&cues);
        }
        assert_eq!(voice.frame(&cues), (0.0, 0.0));
    }
}
