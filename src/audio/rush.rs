//! The wind's rush past our car: part of the effects' synth (`effects`), mixed in before
//! the cabin, so from the driver's seat it's quieter and duller like the car's other
//! sounds. Our car's only (nothing sent); the ambience's wind (`ambience`) is the world's,
//! around the camera.
//!
//! The air past the body roars low (a band of low noise) and hisses higher up (a broad
//! band whose middle rises with the airspeed), with a slow flutter. It grows steeply with
//! the airspeed: nothing in town, clear at motorway speeds, levelling off before it buries
//! the engine. In another car's wake (`sim::slipstream`) the air meets the car slower: the
//! airspeed heard is the speed times the drag's factor, so the rush drops and dulls in a
//! tow. (The air the drag meets is slower by only the root of the factor, drag going with
//! its square; the full factor makes a tow plain to hear.)

use std::f32::consts::{PI, TAU};
use std::sync::atomic::AtomicU32;

use bevy::prelude::*;

use super::{Resonator, SAMPLE_RATE, read, store};
use crate::car::{Car, Spectating};
use crate::sim::{Air, AirMet};

/// The rush's level at `RUSH_SPEED` (m/s) of airspeed, growing with this power of it, and
/// the most it grows to (times its level at `RUSH_SPEED`), approached smoothly.
const RUSH: f32 = 0.024;
const RUSH_SPEED: f32 = 36.0;
const RUSH_POWER: i32 = 3;
const RUSH_MOST: f32 = 3.0;
/// The hiss: its band's middle at `RUSH_SPEED` (Hz, going with the airspeed, within the
/// range) and Q.
const HISS_PITCH: f32 = 1400.0;
const HISS_RANGE: (f32, f32) = (250.0, 4000.0);
const HISS_Q: f32 = 0.6;
/// The roar: its low-pass (Hz) and level against the hiss.
const ROAR: (f32, f32) = (170.0, 0.8);
/// The flutter: depth (share) and how quickly it wanders (Hz).
const FLUTTER: (f32, f32) = (0.2, 0.8);
/// How quickly the level and the airspeed follow (s).
const GLIDE: f32 = 0.12;

/// Targets the game sets and the voice reads (f32 bits in atomics; see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// The rush's level (0..`RUSH_MOST`) and the airspeed (m/s).
    rush: [AtomicU32; 2],
}

super::mixer::words!(Cues: rush);

impl Cues {
    fn set(&self, level: f32, airspeed: f32) {
        store(&self.rush[0], level);
        store(&self.rush[1], airspeed);
    }
}

/// The rush's level (1 at `RUSH_SPEED` in clear air, up to `RUSH_MOST`) and the airspeed
/// it's heard at (m/s), for a car going at `speed` (m/s) meeting `air`.
pub(super) fn rush(speed: f32, air: Air) -> (f32, f32) {
    let airspeed = speed.abs() * air.drag.max(0.0);
    let grown = (airspeed / RUSH_SPEED).powi(RUSH_POWER);
    (RUSH_MOST * (grown / RUSH_MOST).tanh(), airspeed)
}

/// Our car's rush, from its speed and the air it met in its last step.
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    (engine, sound, spectating, met): (
        Res<super::EngineAudio>,
        Res<super::SoundSettings>,
        Res<Spectating>,
        Res<AirMet>,
    ),
    cars: Query<&Car>,
) {
    let quiet = sound.master() == 0.0 || engine.hushed || spectating.0.is_some();
    let (level, airspeed) = match (cars.single(), quiet) {
        (Ok(car), false) => rush(car.body.velocity.length(), met.0),
        _ => (0.0, 0.0),
    };
    effects.rush().set(level, airspeed);
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1.
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

/// The rush's synth, in stereo (each side its own noise: the air goes by all round).
pub(super) struct RushVoice {
    seed: u32,
    /// The level and the airspeed as they glide, the band the hiss is tuned to (Hz).
    level: f32,
    airspeed: f32,
    tuned: f32,
    hiss: [Resonator; 2],
    /// The roar's low-passes, and the flutter's random walk.
    roar: [f32; 2],
    flutter: f32,
}

impl RushVoice {
    pub(super) fn new() -> Self {
        Self {
            seed: 0x2545_f491,
            level: 0.0,
            airspeed: 0.0,
            tuned: 0.0,
            hiss: [Resonator::default(); 2],
            roar: [0.0; 2],
            flutter: 0.0,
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
        let [level, airspeed] = cues.rush.each_ref().map(read);
        let share = 1.0 / (GLIDE * rate);
        self.level += (level.clamp(0.0, RUSH_MOST) - self.level) * share;
        self.airspeed += (airspeed.clamp(0.0, 200.0) - self.airspeed) * share;
        if self.level < 1e-4 {
            return (0.0, 0.0);
        }
        let pitch = (HISS_PITCH * self.airspeed / RUSH_SPEED).clamp(HISS_RANGE.0, HISS_RANGE.1);
        if (pitch / self.tuned.max(1.0) - 1.0).abs() > 0.01 {
            for hiss in &mut self.hiss {
                hiss.tune(pitch, HISS_Q);
            }
            self.tuned = pitch;
        }
        let walk = self.noise();
        self.flutter += (walk * 3.0 - self.flutter) * TAU * FLUTTER.1 / rate;
        let flutter = 1.0 + FLUTTER.0 * self.flutter.clamp(-1.0, 1.0);
        let gain = band_gain(pitch, HISS_Q);
        let roar_share = 1.0 - (-TAU * ROAR.0 / rate).exp();
        // A one-pole low-pass of white noise keeps about the root of twice its share of
        // the noise's power: back to an RMS of 1.
        let roar_gain = 3f32.sqrt() / (roar_share / 2.0).sqrt();
        let mut out = [0.0; 2];
        for (side, out) in out.iter_mut().enumerate() {
            let (hiss_noise, roar_noise) = (self.noise(), self.noise());
            let hiss = gain * self.hiss[side].process(hiss_noise);
            self.roar[side] += roar_share * (roar_noise - self.roar[side]);
            let roar = roar_gain * self.roar[side];
            *out = RUSH * self.level * flutter * (hiss + ROAR.1 * roar);
        }
        (out[0], out[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The RMS of `seconds` of the voice at `level` and `airspeed`, after a second to
    /// settle, outside and from the default cabin.
    fn render(level: f32, airspeed: f32, seconds: f32) -> (f32, f32) {
        let cues = Cues::default();
        cues.set(level, airspeed);
        let mut voice = RushVoice::new();
        let mut cabin = super::super::paths::Cabin::new();
        let shape = super::super::paths::CabinShape::DEFAULT;
        for _ in 0..SAMPLE_RATE {
            cabin.process(voice.frame(&cues), 1.0, &shape);
        }
        let n = (seconds * SAMPLE_RATE as f32) as usize;
        let (mut outside, mut inside) = (0.0, 0.0);
        for _ in 0..n {
            let (left, right) = voice.frame(&cues);
            outside += left * left + right * right;
            let (left, right) = cabin.process((left, right), 1.0, &shape);
            inside += left * left + right * right;
        }
        let rms = |sum: f32| (sum / (2 * n) as f32).sqrt();
        (rms(outside), rms(inside))
    }

    #[test]
    fn the_rush_grows_with_speed_and_drops_in_a_tow() {
        let level = |kmh: f32, air: Air| rush(kmh / 3.6, air).0;
        let db = |a: f32, b: f32| 20.0 * (a / b).log10();
        // Nothing standing, next to nothing in town, clear on the motorway, levelling off.
        assert_eq!(level(0.0, Air::CLEAR), 0.0);
        let (town, motorway) = (level(50.0, Air::CLEAR), level(130.0, Air::CLEAR));
        let (fast, flat_out) = (level(200.0, Air::CLEAR), level(300.0, Air::CLEAR));
        println!("50 km/h {town:.3}, 130 {motorway:.3}, 200 {fast:.3}, 300 {flat_out:.3}");
        assert!(db(town, motorway) < -20.0, "{town} {motorway}");
        assert!((0.9..1.1).contains(&motorway), "{motorway}");
        assert!(
            fast > 2.0 * motorway && flat_out <= RUSH_MOST,
            "{fast} {flat_out}"
        );
        // In a tow: quieter by the drag saved, and duller (heard at a lower airspeed).
        let tow = Air {
            drag: 0.85,
            ..Air::CLEAR
        };
        let (towed, airspeed) = rush(150.0 / 3.6, tow);
        let (alone, clear) = rush(150.0 / 3.6, Air::CLEAR);
        println!(
            "150 km/h, 15 % of the drag saved: {:.1} dB",
            db(towed, alone)
        );
        assert!(db(towed, alone) < -2.0, "{towed} {alone}");
        assert!(airspeed < clear);

        // Rendered: about as loud as planned outside; the cabin takes it down.
        let (outside, inside) = render(motorway, 130.0 / 3.6, 2.0);
        println!("130 km/h: RMS {outside:.4} outside, {inside:.4} inside");
        assert!((0.015..0.05).contains(&outside), "{outside}");
        assert!(inside < 0.7 * outside, "{inside} {outside}");
        let (slow, _) = render(town, 50.0 / 3.6, 1.0);
        assert!(slow < 0.1 * outside, "{slow}");
        assert_eq!(render(0.0, 0.0, 0.5).0, 0.0);
    }

    /// Writes the rush to `RUSH_WAV` (a 16-bit stereo WAV), for listening: speeding up from
    /// 30 to 250 km/h, then at 150 km/h in and out of a tow, outside and then from the
    /// driver's seat of the default cabin.
    #[test]
    #[ignore]
    fn write_rush_wav() {
        let path = std::env::var("RUSH_WAV").unwrap_or("rush.wav".into());
        let cues = Cues::default();
        let mut voice = RushVoice::new();
        let mut cabin = super::super::paths::Cabin::new();
        let shape = super::super::paths::CabinShape::DEFAULT;
        let mut frames = Vec::new();
        for inside in [0.0, 1.0] {
            let mut play = |seconds: f32, kmh: (f32, f32), drag: (f32, f32)| {
                let n = (seconds * SAMPLE_RATE as f32) as usize;
                for i in 0..n {
                    let t = i as f32 / n as f32;
                    let air = Air {
                        drag: drag.0 + (drag.1 - drag.0) * t,
                        ..Air::CLEAR
                    };
                    let (level, airspeed) = rush((kmh.0 + (kmh.1 - kmh.0) * t) / 3.6, air);
                    cues.set(level, airspeed);
                    frames.push(cabin.process(voice.frame(&cues), inside, &shape));
                }
            };
            play(8.0, (30.0, 250.0), (1.0, 1.0));
            play(1.0, (250.0, 150.0), (1.0, 1.0));
            play(2.0, (150.0, 150.0), (1.0, 1.0));
            // Closing up behind a car, a few seconds in its tow, pulling out.
            play(2.0, (150.0, 150.0), (1.0, 0.75));
            play(3.0, (150.0, 150.0), (0.75, 0.75));
            play(1.0, (150.0, 150.0), (0.75, 1.0));
            play(2.0, (150.0, 150.0), (1.0, 1.0));
        }
        crate::audio::write_wav(path, &frames);
    }
}
