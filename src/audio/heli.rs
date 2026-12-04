//! Helicopters' sound (any `Heli` on screen: a rescue, the hunt's, the police's): part of
//! the effects' synth (`effects`), heard through the cabin from the driver's seat as the
//! car's other sounds.
//!
//! - **Main rotor**: each blade passing (four a turn of `heli::ROTOR_RATE`, ~26 Hz) is a
//!   soft pressure pulse (the "wop", its harmonics carrying it on small speakers) with a
//!   swish of noise on it; the blades differ a little, so the turn is heard too. Blade
//!   slap, a sharp crack on each pass from a blade meeting the vortex of the one before,
//!   comes in as the helicopter descends, pushes hard, flies fast or carries a car.
//! - **Tail rotor**: a buzz at its blade rate (two blades of `heli::TAIL_ROTOR_RATE`,
//!   ~60 Hz) and its harmonics.
//! - **Turbine**: a whine of two tones and a hiss over the exhaust's low roar; it's the
//!   first thing the distance takes away.
//!
//! Rotors keep their speed in flight; only Doppler moves the pitch. Placed as the other
//! cars' engines: panned from the camera, falling with the distance (from `NEAR`, out to
//! `HEARD`), duller the farther (more so than a car: they carry farther). The game publishes targets (`Cues`); the synth glides to
//! them.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::{Resonator, SAMPLE_RATE, read, store};
use crate::heli::{Heli, ROTOR_RATE, TAIL_ROTOR_RATE};

/// This many helicopters heard at once (the nearest).
pub(super) const SLOTS: usize = 3;
/// As loud as at this distance (m) within it, falling with the distance beyond, faded out
/// over the last fifth of `HEARD` (m).
const NEAR: f32 = 20.0;
const HEARD: f32 = 1500.0;
/// The low-pass at `NEAR` (Hz), falling with distance^0.7 beyond (the air and the ground
/// take the highs).
const NEAR_CUTOFF: f32 = 12_000.0;
/// The speed of sound and the most closing speed Doppler takes (m/s).
const SOUND_SPEED: f32 = 343.0;
const MOST_CLOSING: f32 = 100.0;

/// Main rotor blades, and each one's strength (they're never quite alike).
const BLADES: [f32; 4] = [1.0, 0.92, 1.06, 0.96];
/// Tail rotor blades.
const TAIL_BLADES: f32 = 2.0;
/// The wop: a raised cosine this wide (share of a blade passing).
const WOP_WIDTH: f32 = 0.35;
/// The slap: a derivative of a Gaussian this long (s, its sigma).
const SLAP_LENGTH: f32 = 0.0004;
/// The swish: a noise band (Hz, Q), as loud against the wop as this, all through and
/// more on each pass.
const SWISH_BAND: (f32, f32) = (550.0, 0.8);
const SWISH: f32 = 0.18;
/// The tail rotor's harmonics' levels (the first is its blade rate).
const TAIL_HARMONICS: [f32; 6] = [1.0, 0.7, 0.5, 0.35, 0.25, 0.15];
const TAIL: f32 = 0.12;
/// The turbine's whine (Hz, level) and hiss (Hz, Q, level), the exhaust's roar (low-pass
/// Hz, level).
const WHINE: [(f32, f32); 2] = [(5800.0, 0.025), (3870.0, 0.015)];
const HISS: (f32, f32, f32) = (2300.0, 1.2, 0.03);
const ROAR: (f32, f32) = (140.0, 0.25);
/// The slap's levels: against the wop at full slap.
const SLAP: f32 = 1.6;
/// Everything at `NEAR`: a pull of a car's engine is 0.23–0.34 RMS from the chase camera.
const HELI: f32 = 0.45;
/// How quickly the synth follows its targets (s), and fades in a newly heard one.
const GLIDE: f32 = 0.08;
const FADE_IN: f32 = 0.4;

/// The slap: how much of it there always is, and how much each of these brings at full:
/// descending (at `SLAP_DESCENT` m/s), pushing (at `SLAP_PUSH` m/s²), speed (at
/// `SLAP_SPEED` m/s), and carrying a car.
const SLAP_LEAST: f32 = 0.15;
const SLAP_DESCENT: (f32, f32) = (3.0, 0.7);
const SLAP_PUSH: (f32, f32) = (6.0, 0.35);
const SLAP_SPEED: (f32, f32) = (50.0, 0.3);
const SLAP_HOOKED: f32 = 0.15;
/// How long velocity and acceleration are smoothed over (s): a flown helicopter's pose
/// comes 15 times a second.
const SMOOTH_VELOCITY: f32 = 0.2;
const SMOOTH_PUSH: f32 = 0.4;
const SMOOTH_CLOSING: f32 = 0.1;

/// Targets shared between the game and the audio thread (f32 bits in atomics).
#[derive(Default)]
pub(super) struct Cues {
    /// Per slot: volume (0 silent), pan (-1..1), Doppler (times the pitch), slap (0..1.2)
    /// and the low-pass (Hz).
    slots: [[std::sync::atomic::AtomicU32; 5]; SLOTS],
}

impl Cues {
    fn set(&self, slot: usize, values: [f32; 5]) {
        for (atomic, value) in self.slots[slot].iter().zip(values) {
            store(atomic, value);
        }
    }
}

/// How a helicopter `distance` (m) away closing at `closing` (m/s) is heard: its volume,
/// low-pass (Hz) and Doppler.
fn placed(distance: f32, closing: f32) -> (f32, f32, f32) {
    let near = distance.max(NEAR);
    let fade = ((HEARD - distance) / (0.2 * HEARD)).clamp(0.0, 1.0);
    let volume = NEAR / near * fade;
    let cutoff = NEAR_CUTOFF * (NEAR / near).powf(0.7);
    let doppler = SOUND_SPEED / (SOUND_SPEED - closing.clamp(-MOST_CLOSING, MOST_CLOSING));
    (volume, cutoff, doppler)
}

/// How hard the blades slap (0..1.2): flying at `velocity`, pushing with `push` (m/s²),
/// hooked to a car or not.
fn slap(velocity: Vec3, push: f32, hooked: bool) -> f32 {
    let descent = (-velocity.y / SLAP_DESCENT.0).clamp(0.0, 1.0);
    let push = (push / SLAP_PUSH.0).clamp(0.0, 1.0);
    let speed = (velocity.xz().length() / SLAP_SPEED.0).clamp(0.0, 1.0);
    let hooked = if hooked { SLAP_HOOKED } else { 0.0 };
    (SLAP_LEAST + SLAP_DESCENT.1 * descent + SLAP_PUSH.1 * push + SLAP_SPEED.1 * speed + hooked)
        .min(1.2)
}

/// What's kept of a heard helicopter between frames.
#[derive(Clone, Copy)]
pub(super) struct Track {
    at: Vec3,
    distance: f32,
    velocity: Vec3,
    push: Vec3,
    closing: f32,
}

/// The helicopters heard from the camera, each kept in its slot while it's heard.
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    time: Res<Time>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    helis: Query<(Entity, &Heli, &GlobalTransform)>,
    mut tracks: Local<HashMap<Entity, Track>>,
    mut slots: Local<[Option<Entity>; SLOTS]>,
) {
    let cues = effects.heli();
    let Ok(camera) = cameras.single() else {
        for slot in 0..SLOTS {
            cues.set(slot, [0.0, 0.0, 1.0, 0.0, NEAR_CUTOFF]);
        }
        return;
    };
    let dt = time.delta_secs();
    let (ear, right) = (camera.translation(), camera.right());
    let mut heard = Vec::new();
    for (entity, heli, transform) in &helis {
        // One farther than it's drawn is shrunk onto a nearer point on the same line
        // (`keep_in_view`): put it back.
        let shrunk = transform.compute_transform();
        let at = ear + (shrunk.translation - ear) / shrunk.scale.x.max(1e-3);
        let distance = at.distance(ear);
        if distance > HEARD {
            tracks.remove(&entity);
            continue;
        }
        let track = tracks.entry(entity).or_insert(Track {
            at,
            distance,
            velocity: Vec3::ZERO,
            push: Vec3::ZERO,
            closing: 0.0,
        });
        if dt > 0.0 {
            let velocity = (at - track.at) / dt;
            let before = track.velocity;
            track.velocity += (velocity - before) * (dt / SMOOTH_VELOCITY).min(1.0);
            let push = (track.velocity - before) / dt;
            track.push += (push - track.push) * (dt / SMOOTH_PUSH).min(1.0);
            let closing = (track.distance - distance) / dt;
            track.closing += (closing - track.closing) * (dt / SMOOTH_CLOSING).min(1.0);
        }
        track.at = at;
        track.distance = distance;
        heard.push((entity, *track, heli.load.is_some()));
    }
    tracks.retain(|entity, _| heard.iter().any(|h| h.0 == *entity));
    heard.sort_by(|a, b| a.1.distance.total_cmp(&b.1.distance));
    heard.truncate(SLOTS);
    // Those still heard keep their slots; the rest take the free ones.
    for slot in slots.iter_mut() {
        if slot.is_some_and(|e| !heard.iter().any(|h| h.0 == e)) {
            *slot = None;
        }
    }
    for &(entity, ..) in &heard {
        if !slots.contains(&Some(entity))
            && let Some(free) = slots.iter_mut().find(|s| s.is_none())
        {
            *free = Some(entity);
        }
    }
    for (i, slot) in slots.iter().enumerate() {
        let Some(&(_, track, hooked)) = slot.and_then(|e| heard.iter().find(|h| h.0 == e)) else {
            cues.set(i, [0.0, 0.0, 1.0, 0.0, NEAR_CUTOFF]);
            continue;
        };
        let (volume, cutoff, doppler) = placed(track.distance, track.closing);
        let pan = 0.7 * super::pan(track.at - ear, right);
        let slap = slap(track.velocity, track.push.length(), hooked);
        cues.set(i, [volume, pan, doppler, slap, cutoff]);
    }
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1.
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

/// One helicopter sounding.
#[derive(Clone, Copy, Default)]
struct Rotor {
    level: f32,
    pan: f32,
    doppler: f32,
    slap: f32,
    cutoff: f32,
    /// The main rotor's turn and the tail rotor's (0..1).
    turn: f32,
    tail: f32,
    whine: [f32; 2],
    swish: Resonator,
    hiss: Resonator,
    roar: f32,
    /// The distance's two-pole low-pass.
    low: [f32; 2],
}

/// The helicopters' synth, in stereo.
pub(super) struct HeliVoice {
    rotors: [Rotor; SLOTS],
    gains: [f32; 2],
    seed: u32,
}

impl HeliVoice {
    pub(super) fn new() -> Self {
        let mut rotor = Rotor::default();
        rotor.swish.tune(SWISH_BAND.0, SWISH_BAND.1);
        rotor.hiss.tune(HISS.0, HISS.1);
        Self {
            rotors: [rotor; SLOTS],
            gains: [
                band_gain(SWISH_BAND.0, SWISH_BAND.1),
                band_gain(HISS.0, HISS.1),
            ],
            seed: 0x68e3_1da4,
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
        let glide = (dt / GLIDE).min(1.0);
        let (mut left, mut right) = (0.0, 0.0);
        for slot in 0..SLOTS {
            let [volume, pan, doppler, slap, cutoff] = cues.slots[slot].each_ref().map(read);
            let volume = volume.clamp(0.0, 1.0);
            let rotor = &self.rotors[slot];
            if rotor.level < 1e-4 && volume < 1e-4 {
                self.rotors[slot].level = 0.0;
                continue;
            }
            let (swish_noise, hiss_noise, roar_noise) = (self.noise(), self.noise(), self.noise());
            let gains = self.gains;
            let rotor = &mut self.rotors[slot];
            if rotor.level < 1e-4 {
                // Newly heard: it starts where it is, fading in.
                rotor.pan = pan;
                rotor.doppler = doppler;
                rotor.slap = slap;
                rotor.cutoff = cutoff;
            }
            let fade = if volume > rotor.level {
                (dt / FADE_IN).min(1.0)
            } else {
                glide
            };
            rotor.level += (volume - rotor.level) * fade;
            rotor.pan += (pan.clamp(-1.0, 1.0) - rotor.pan) * glide;
            rotor.doppler += (doppler.clamp(0.5, 2.0) - rotor.doppler) * glide;
            rotor.slap += (slap.clamp(0.0, 1.2) - rotor.slap) * glide;
            rotor.cutoff += (cutoff.clamp(200.0, 0.45 * rate) - rotor.cutoff) * glide;

            // The main rotor: where in the turn, which blade, where in its pass.
            let turns = ROTOR_RATE / TAU * rotor.doppler;
            rotor.turn = (rotor.turn + turns * dt).fract();
            let blades = rotor.turn * BLADES.len() as f32;
            let strength = BLADES[(blades as usize).min(BLADES.len() - 1)];
            let from_middle = blades.fract() - 0.5;
            let wop = if from_middle.abs() < WOP_WIDTH / 2.0 {
                0.5 + 0.5 * (TAU * from_middle / WOP_WIDTH).cos()
            } else {
                0.0
            };
            let seconds = from_middle / (turns * BLADES.len() as f32);
            let x = seconds / SLAP_LENGTH;
            let crack = if x.abs() < 6.0 {
                -1.65 * x * (-0.5 * x * x).exp()
            } else {
                0.0
            };
            let swish = gains[0] * rotor.swish.process(swish_noise) * (0.3 + wop);
            let main =
                strength * (wop - WOP_WIDTH / 2.0 + SLAP * rotor.slap * crack + SWISH * swish);

            // The tail rotor's buzz.
            let tail_rate = TAIL_ROTOR_RATE / TAU * TAIL_BLADES * rotor.doppler;
            rotor.tail = (rotor.tail + tail_rate * dt).fract();
            let mut buzz = 0.0;
            for (n, gain) in TAIL_HARMONICS.iter().enumerate() {
                buzz += gain * (TAU * (n + 1) as f32 * rotor.tail).sin();
            }

            // The turbine and its exhaust.
            let mut whine = 0.0;
            for (phase, &(pitch, level)) in rotor.whine.iter_mut().zip(&WHINE) {
                *phase = (*phase + pitch * rotor.doppler * dt).fract();
                whine += level * (TAU * *phase).sin();
            }
            let hiss = HISS.2 * gains[1] * rotor.hiss.process(hiss_noise);
            rotor.roar += (roar_noise - rotor.roar) * (1.0 - (-TAU * ROAR.0 * dt).exp());
            // A one-pole low-pass of white noise keeps √(πf/rate) of its RMS; back to 1.
            let roar = ROAR.1 * rotor.roar * (3.0 * rate / (PI * ROAR.0)).sqrt() / 3f32.sqrt();

            let sound = main + TAIL * buzz + whine + hiss + roar;
            let share = 1.0 - (-TAU * rotor.cutoff * dt).exp();
            rotor.low[0] += share * (sound - rotor.low[0]);
            rotor.low[1] += share * (rotor.low[0] - rotor.low[1]);
            let out = HELI * rotor.level * rotor.low[1];
            let angle = (rotor.pan + 1.0) * PI / 4.0;
            left += out * angle.cos() * 2f32.sqrt();
            right += out * angle.sin() * 2f32.sqrt();
        }
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `seconds`, returning both channels' RMS and peak, and the RMS of what's above
    /// 1.5 kHz (a crude high-pass: the difference from a one-pole low-pass).
    fn run(voice: &mut HeliVoice, cues: &Cues, seconds: f32) -> (f32, f32, f32) {
        let samples = (seconds * SAMPLE_RATE as f32) as usize;
        let (mut sum, mut peak, mut high, mut low) = (0.0, 0.0f32, 0.0, 0.0);
        let share = 1.0 - (-TAU * 1500.0 / SAMPLE_RATE as f32).exp();
        for _ in 0..samples {
            let (left, right) = voice.frame(cues);
            assert!(left.is_finite() && right.is_finite());
            sum += left * left + right * right;
            peak = peak.max(left.abs()).max(right.abs());
            low += share * (left - low);
            high += (left - low) * (left - low);
        }
        let rms = |s: f32, n: usize| (s / n as f32).sqrt();
        (rms(sum, 2 * samples), peak, rms(high, samples))
    }

    fn at(cues: &Cues, distance: f32, closing: f32, slap: f32) {
        let (volume, cutoff, doppler) = placed(distance, closing);
        cues.set(0, [volume, 0.0, doppler, slap, cutoff]);
    }

    #[test]
    fn a_helicopter_is_heard_louder_near_and_duller_far() {
        let cues = Cues::default();
        let mut voice = HeliVoice::new();
        assert_eq!(run(&mut voice, &cues, 0.3).1, 0.0);
        at(&cues, NEAR, 0.0, SLAP_LEAST);
        run(&mut voice, &cues, 1.0);
        let (near, peak, near_high) = run(&mut voice, &cues, 2.0);
        assert!(near > 0.12 && near < 0.4 && peak < 1.2, "{near} {peak}");
        at(&cues, 50.0, 0.0, SLAP_LEAST);
        run(&mut voice, &cues, 1.0);
        let (hunt, ..) = run(&mut voice, &cues, 2.0);
        at(&cues, 800.0, 0.0, SLAP_LEAST);
        run(&mut voice, &cues, 1.0);
        let (far, _, far_high) = run(&mut voice, &cues, 2.0);
        assert!(
            hunt < 0.5 * near && far < 0.05 * near && far > 1e-3,
            "{near} {hunt} {far}"
        );
        // The distance takes the highs first.
        assert!(
            far_high / far < 0.5 * near_high / near,
            "{near} {near_high} {far} {far_high}"
        );
        // Gone, it fades out.
        cues.set(0, [0.0, 0.0, 1.0, 0.0, NEAR_CUTOFF]);
        run(&mut voice, &cues, 1.0);
        assert!(run(&mut voice, &cues, 0.2).1 < 1e-4);
    }

    #[test]
    fn its_blades_beat_at_their_rate_and_slap_when_it_descends() {
        let cues = Cues::default();
        let mut voice = HeliVoice::new();
        at(&cues, NEAR, 0.0, SLAP_LEAST);
        run(&mut voice, &cues, 1.0);
        // The wop repeats every blade passing: the low-passed signal correlates with
        // itself a passing later, not half a passing later.
        let samples: Vec<f32> = (0..SAMPLE_RATE).map(|_| voice.frame(&cues).0).collect();
        let mut low = 0.0;
        let share = 1.0 - (-TAU * 200.0 / SAMPLE_RATE as f32).exp();
        let lows: Vec<f32> = samples
            .iter()
            .map(|s| {
                low += share * (s - low);
                low
            })
            .collect();
        let passing = SAMPLE_RATE as f32 / (ROTOR_RATE / TAU * BLADES.len() as f32);
        let correlation = |lag: usize| -> f32 {
            let pairs = lows.len() - lag;
            let sum: f32 = (0..pairs).map(|i| lows[i] * lows[i + lag]).sum();
            let energy: f32 = lows[..pairs].iter().map(|x| x * x).sum();
            sum / energy
        };
        let whole = correlation(passing.round() as usize);
        let half = correlation((passing / 2.0).round() as usize);
        assert!(whole > 0.7 && half < 0.0, "{whole} {half}");

        let (_, _, calm) = run(&mut voice, &cues, 1.0);
        let descending = slap(Vec3::new(0.0, -4.0, 0.0), 0.0, true);
        assert!(descending > 0.9, "{descending}");
        at(&cues, NEAR, 0.0, descending);
        run(&mut voice, &cues, 0.5);
        let (_, peak, slapping) = run(&mut voice, &cues, 1.0);
        assert!(
            slapping > 1.3 * calm && peak < 1.5,
            "{calm} {slapping} {peak}"
        );
        assert!(slap(Vec3::new(10.0, 0.0, 0.0), 0.5, false) < 0.3);
    }

    /// Writes helicopters to `HELI_WAV` (a 16-bit stereo WAV), for listening: hovering
    /// at 20 m, coming in descending with a car, the hunt's 50 m overhead, a pass at
    /// 40 m/s 30 m off, one 800 m away.
    #[test]
    #[ignore]
    fn write_heli_wav() {
        let path = std::env::var("HELI_WAV").unwrap_or("heli.wav".into());
        let cues = Cues::default();
        let mut voice = HeliVoice::new();
        let mut frames = Vec::new();
        let rate = SAMPLE_RATE as f32;
        let mut play = |voice: &mut HeliVoice, seconds: f32, set: &dyn Fn(f32)| {
            for i in 0..(seconds * rate) as usize {
                if i % 64 == 0 {
                    set(i as f32 / rate);
                }
                frames.push(voice.frame(&cues));
            }
        };
        let place = |distance: f32, closing: f32, pan: f32, slap: f32| {
            let (volume, cutoff, doppler) = placed(distance, closing);
            cues.set(0, [volume, pan, doppler, slap, cutoff]);
        };
        play(&mut voice, 4.0, &|_| place(20.0, 0.0, 0.0, SLAP_LEAST));
        // Coming in from 140 m, slowing and descending, a car on the cable.
        play(&mut voice, 6.0, &|t| {
            let distance = 140.0 - 120.0 * (t / 6.0);
            place(
                distance,
                20.0,
                -0.3,
                slap(Vec3::new(10.0, -3.0, 0.0), 2.0, true),
            );
        });
        play(&mut voice, 4.0, &|_| {
            place(50.0, 0.0, 0.1, SLAP_LEAST + 0.1)
        });
        // A pass: 40 m/s along a line 30 m off.
        play(&mut voice, 8.0, &|t| {
            let along = 40.0 * (t - 4.0);
            let distance = (along * along + 900.0).sqrt();
            let closing = -40.0 * along / distance;
            let pan = (along / distance).clamp(-1.0, 1.0) * 0.7;
            place(
                distance,
                closing,
                pan,
                slap(Vec3::new(40.0, 0.0, 0.0), 0.0, false),
            );
        });
        play(&mut voice, 4.0, &|_| place(800.0, 0.0, 0.0, SLAP_LEAST));
        play(&mut voice, 1.0, &|_| {
            cues.set(0, [0.0, 0.0, 1.0, 0.0, NEAR_CUTOFF])
        });
        crate::audio::write_wav(path, &frames);
    }
}
