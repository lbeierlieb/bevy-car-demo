//! Quick travel rockets' sound (every `travel::show::Rocket` drawn: ours and others'),
//! part of the effects' synth (`effects`), placed from the camera as the helicopters are:
//!
//! - **The roar**: the engine burning (`thrust`, as the flame's): a deep rumble of
//!   low-passed noise, crackle (noise struck in bursts ringing a mid band) and a hiss on
//!   top. It lifts off with the flame and dies with it.
//! - **The retro rockets**: a harsher, higher band of noise while they fire.
//! - **The whirr**: the petals' motors as the shell grows round the car and opens again (a
//!   narrow band of noise, a motor's hum).
//! - **The chute's pop**: a thump each time the parachute opens (a counter in the cues).
//!
//! The game publishes targets (`Cues`); the synth glides to them. A slot with nothing to
//! play does no work.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::placing::{self, Reach};
use super::{Resonator, SAMPLE_RATE, read, store};
use crate::travel::flight::{ARCING, CATCH, CAUGHT, GROW, LANDED, LAUNCHED, OPEN, RETROS};
use crate::travel::show::Rocket;

/// This many rockets heard at once (the nearest).
pub(super) const SLOTS: usize = 2;
/// As loud as at this distance (m) within it, falling beyond, out at `HEARD` (m).
const NEAR: f32 = 30.0;
const HEARD: f32 = 4000.0;
const REACH: Reach = Reach {
    near: NEAR,
    range: HEARD,
};
const NEAR_CUTOFF: f32 = 12_000.0;
const MOST_CLOSING: f32 = 120.0;
/// When the engine burns (s on the trip's clock), as the flame (`show`'s).
const BURN: (f32, f32) = (LAUNCHED - 0.15, ARCING + 2.6);
/// The roar: the rumble's low-pass (Hz) and level, the crackle's band (Hz, Q), how often
/// it's struck at full thrust (a second) and its level, the hiss's band and level.
const RUMBLE: (f32, f32) = (160.0, 0.55);
const CRACKLE: (f32, f32, f32, f32) = (900.0, 3.0, 90.0, 0.5);
const HISS: (f32, f32, f32) = (2600.0, 0.9, 0.06);
/// The retros' band (Hz, Q) and level.
const RETRO: (f32, f32, f32) = (1400.0, 1.4, 0.12);
/// The whirr's band (Hz, Q) and level.
const WHIRR: (f32, f32, f32) = (330.0, 12.0, 0.05);
/// The pop: its low-pass (Hz), level and how fast it dies (s to a tenth).
const POP: (f32, f32, f32) = (500.0, 1.2, 0.25);
/// Everything at `NEAR`.
const ROCKET: f32 = 0.7;
const GLIDE: f32 = 0.06;

/// Targets the game sets and the voice reads (f32 bits in atomics; see `mixer`).
#[derive(Default)]
pub(super) struct Cues {
    /// Per slot: volume (0 silent), pan, Doppler, thrust (0..1), retros (0..1), whirr
    /// (0..1), the low-pass (Hz), the chute's pops so far.
    slots: [[std::sync::atomic::AtomicU32; 8]; SLOTS],
}

super::mixer::words!(Cues: slots);

impl Cues {
    fn set(&self, slot: usize, values: [f32; 8]) {
        for (atomic, value) in self.slots[slot].iter().zip(values) {
            store(atomic, value);
        }
    }
}

/// What a rocket does at `clock` (s): its thrust, its retros, its petals' motors (0..1).
fn sounding(clock: f32) -> [f32; 3] {
    let ramp = |x: f32| x.clamp(0.0, 1.0);
    let thrust = if (BURN.0..BURN.1).contains(&clock) {
        ramp((clock - BURN.0) / 0.25) * ramp((BURN.1 - clock) / 0.6)
    } else {
        0.0
    };
    let retro = if (RETROS..LANDED).contains(&clock) {
        1.0
    } else {
        0.0
    };
    let moving = (0.2 * GROW..GROW).contains(&clock) || (LANDED..LANDED + OPEN).contains(&clock);
    [thrust, retro, if moving { 1.0 } else { 0.0 }]
}

#[derive(Clone, Copy)]
pub(super) struct Track {
    distance: f32,
    closing: f32,
    clock: f32,
    pops: u32,
}

/// The rockets heard from the camera, each kept in its slot while it's heard.
pub(super) fn cue(
    effects: Res<super::effects::Effects>,
    time: Res<Time>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    rockets: Query<(Entity, &Rocket, &GlobalTransform)>,
    mut tracks: Local<HashMap<Entity, Track>>,
    mut slots: Local<[Option<Entity>; SLOTS]>,
) {
    let cues = effects.rocket();
    let silent = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, NEAR_CUTOFF, 0.0];
    let Ok(camera) = cameras.single() else {
        for slot in 0..SLOTS {
            cues.set(slot, silent);
        }
        return;
    };
    let dt = time.delta_secs();
    let (ear, right) = (camera.translation(), camera.right());
    let mut heard = Vec::new();
    for (entity, rocket, transform) in &rockets {
        let at = transform.translation();
        let distance = at.distance(ear);
        if distance > HEARD {
            continue;
        }
        let track = tracks.entry(entity).or_insert(Track {
            distance,
            closing: 0.0,
            clock: rocket.clock,
            pops: 0,
        });
        if dt > 0.0 {
            let closing = (track.distance - distance) / dt;
            track.closing += (closing - track.closing) * (dt / 0.1).min(1.0);
        }
        // The chute opening: a pop.
        if track.clock < CAUGHT && rocket.clock >= CAUGHT && rocket.clock < CAUGHT + CATCH {
            track.pops += 1;
        }
        track.clock = rocket.clock;
        track.distance = distance;
        heard.push((entity, *track, at, rocket.clock));
    }
    tracks.retain(|entity, _| heard.iter().any(|h| h.0 == *entity));
    heard.sort_by(|a, b| a.1.distance.total_cmp(&b.1.distance));
    heard.truncate(SLOTS);
    placing::keep_slots(&mut *slots, heard.iter().map(|h| h.0));
    for (i, slot) in slots.iter().enumerate() {
        let Some(&(_, track, at, clock)) = slot.and_then(|e| heard.iter().find(|h| h.0 == e))
        else {
            cues.set(i, silent);
            continue;
        };
        let volume = REACH.volume(track.distance);
        let cutoff = REACH.cutoff(NEAR_CUTOFF, track.distance);
        let doppler = placing::doppler(track.closing, MOST_CLOSING);
        let pan = 0.7 * super::pan(at - ear, right);
        let [thrust, retro, whirr] = sounding(clock);
        cues.set(
            i,
            [
                volume,
                pan,
                doppler,
                thrust,
                retro,
                whirr,
                cutoff,
                track.pops as f32,
            ],
        );
    }
}

/// A band-pass's gain that brings white noise (-1..1) through it back to an RMS of 1.
fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}

#[derive(Clone, Copy, Default)]
struct Engine {
    level: f32,
    pan: f32,
    thrust: f32,
    retro: f32,
    whirr: f32,
    cutoff: f32,
    pops: f32,
    pop: f32,
    rumble: f32,
    pop_low: f32,
    crackle: Resonator,
    hiss: Resonator,
    retros: Resonator,
    motor: Resonator,
    low: [f32; 2],
}

/// The rockets' synth, in stereo.
pub(super) struct RocketVoice {
    engines: [Engine; SLOTS],
    gains: [f32; 4],
    /// Per sample: the pop's decay, the rumble's and the pop's low-pass shares.
    steps: [f32; 3],
    seed: u32,
}

impl RocketVoice {
    pub(super) fn new() -> Self {
        let mut engine = Engine::default();
        engine.crackle.tune(CRACKLE.0, CRACKLE.1);
        engine.hiss.tune(HISS.0, HISS.1);
        engine.retros.tune(RETRO.0, RETRO.1);
        engine.motor.tune(WHIRR.0, WHIRR.1);
        Self {
            engines: [engine; SLOTS],
            gains: [
                band_gain(CRACKLE.0, CRACKLE.1),
                band_gain(HISS.0, HISS.1),
                band_gain(RETRO.0, RETRO.1),
                band_gain(WHIRR.0, WHIRR.1),
            ],
            steps: {
                let dt = 1.0 / SAMPLE_RATE as f32;
                [
                    0.1f32.powf(dt / POP.2),
                    1.0 - (-TAU * RUMBLE.0 * dt).exp(),
                    1.0 - (-TAU * POP.0 * dt).exp(),
                ]
            },
            seed: 0x2c91_7f35,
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
        let [pop_decay, rumble_share, pop_share] = self.steps;
        let (mut left, mut right) = (0.0, 0.0);
        for slot in 0..SLOTS {
            let [volume, pan, doppler, thrust, retro, whirr, cutoff, pops] =
                cues.slots[slot].each_ref().map(read);
            let _ = doppler;
            let engine = &self.engines[slot];
            let busy = thrust + retro + whirr > 0.0 || engine.pop > 1e-4;
            if (engine.level < 1e-4 && volume < 1e-4)
                || (!busy && engine.thrust + engine.retro + engine.whirr < 1e-4)
            {
                let engine = &mut self.engines[slot];
                engine.level = volume;
                engine.pops = pops;
                continue;
            }
            let noise = [
                self.noise(),
                self.noise(),
                self.noise(),
                self.noise(),
                self.noise(),
            ];
            let strike = self.noise() * 0.5 + 0.5;
            let gains = self.gains;
            let engine = &mut self.engines[slot];
            engine.level += (volume.clamp(0.0, 1.0) - engine.level) * glide;
            engine.pan += (pan.clamp(-1.0, 1.0) - engine.pan) * glide;
            engine.thrust += (thrust - engine.thrust) * glide;
            engine.retro += (retro - engine.retro) * glide;
            engine.whirr += (whirr - engine.whirr) * glide;
            engine.cutoff += (cutoff.clamp(200.0, 0.45 * rate) - engine.cutoff) * glide;
            if pops != engine.pops {
                engine.pops = pops;
                engine.pop = 1.0;
            }
            // The roar.
            engine.rumble += rumble_share * (noise[0] - engine.rumble);
            let rumble =
                RUMBLE.1 * engine.rumble * (3.0 * rate / (PI * RUMBLE.0)).sqrt() / 3f32.sqrt();
            let struck = if strike < CRACKLE.2 * engine.thrust * dt {
                noise[1] * 8.0
            } else {
                0.0
            };
            let crackle = CRACKLE.3 * gains[0] * 0.05 * engine.crackle.process(struck);
            let hiss = HISS.2 * gains[1] * engine.hiss.process(noise[2]);
            let roar = engine.thrust * (rumble + crackle + hiss);
            let retros = RETRO.2 * gains[2] * engine.retros.process(noise[3]) * engine.retro;
            let motor = WHIRR.2 * gains[3] * engine.motor.process(noise[4]) * engine.whirr;
            engine.pop_low += pop_share * (noise[0] * engine.pop - engine.pop_low);
            let pop = POP.1 * engine.pop_low * 6.0;
            engine.pop *= pop_decay;
            let sound = roar + retros + motor + pop;
            let share = 1.0 - (-TAU * engine.cutoff * dt).exp();
            engine.low[0] += share * (sound - engine.low[0]);
            engine.low[1] += share * (engine.low[0] - engine.low[1]);
            let out = ROCKET * engine.level * engine.low[1];
            let angle = (engine.pan + 1.0) * PI / 4.0;
            left += out * angle.cos() * 2f32.sqrt();
            right += out * angle.sin() * 2f32.sqrt();
        }
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(voice: &mut RocketVoice, cues: &Cues, seconds: f32) -> (f32, f32) {
        let samples = (seconds * SAMPLE_RATE as f32) as usize;
        let (mut sum, mut peak) = (0.0, 0.0f32);
        for _ in 0..samples {
            let (left, right) = voice.frame(cues);
            assert!(left.is_finite() && right.is_finite());
            sum += left * left + right * right;
            peak = peak.max(left.abs()).max(right.abs());
        }
        ((sum / (2 * samples) as f32).sqrt(), peak)
    }

    /// A launch roars, the retros and petals are softer, the chute pops; silent between.
    #[test]
    fn a_rocket_roars_at_the_launch_and_is_silent_between() {
        let cues = Cues::default();
        let mut voice = RocketVoice::new();
        let at = |clock: f32, pops: f32| {
            let [thrust, retro, whirr] = sounding(clock);
            cues.set(0, [1.0, 0.0, 1.0, thrust, retro, whirr, NEAR_CUTOFF, pops]);
        };
        at(LAUNCHED + 0.5, 0.0);
        run(&mut voice, &cues, 0.5);
        let (roar, peak) = run(&mut voice, &cues, 1.0);
        assert!(roar > 0.1 && peak < 1.5, "{roar} {peak}");
        at(RETROS + 0.1, 0.0);
        run(&mut voice, &cues, 0.3);
        let (retro, _) = run(&mut voice, &cues, 0.2);
        assert!(retro > 0.01 && retro < roar, "{retro} {roar}");
        at(GROW * 0.5, 0.0);
        run(&mut voice, &cues, 0.3);
        let (whirr, _) = run(&mut voice, &cues, 0.5);
        assert!(whirr > 0.001 && whirr < retro, "{whirr} {retro}");
        at(CAUGHT + 0.1, 1.0);
        let (_, pop) = run(&mut voice, &cues, 0.1);
        assert!(pop > 0.05 && pop < 1.5, "{pop}");
        at(CAUGHT + 1.0, 1.0);
        run(&mut voice, &cues, 1.0);
        assert!(run(&mut voice, &cues, 0.3).1 < 1e-3);
    }
}
