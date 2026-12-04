//! Crickets chirping in the grass at night: each a few pulses of a high tone (a chirp),
//! again and again at its own pace. Several at once, a little detuned and out of step,
//! more the more meadow there is.

use super::{Rng, sine};

/// At most this many crickets at once.
pub(super) const CRICKETS: usize = 8;
/// A pulse's level at its loudest, from `NEAR` (m) away; where crickets sit (m away).
const CRICKET: f32 = 0.012;
const NEAR: f32 = 3.0;
const SPOT: (f32, f32) = (3.0, 20.0);
/// The tone (Hz), each cricket's somewhere in this range.
const CARRIER: (f32, f32) = (4000.0, 5200.0);
/// A pulse's length and the time from one pulse to the next (s); pulses in a chirp.
const PULSE: f32 = 0.016;
const PULSE_EVERY: f32 = 0.034;
const PULSES: (f32, f32) = (3.0, 5.0);
/// The time from one chirp to the next (s), each cricket's own, and how much each chirp
/// wanders from it (share).
const PERIOD: (f32, f32) = (0.35, 0.8);
const WANDER: f32 = 0.06;
/// The second harmonic's share.
const HARMONIC: f32 = 0.1;

/// One cricket (or the place for one).
#[derive(Clone, Copy)]
pub(super) struct Cricket {
    carrier: f32,
    period: f32,
    /// This chirp's length (its period, wandered).
    this: f32,
    pulses: u32,
    gain: f32,
    pan: f32,
    /// Seconds into its chirp, and whether it chirps this time.
    clock: f32,
    chirping: bool,
    phase: f32,
}

impl Cricket {
    pub(super) fn new(rng: &mut Rng) -> Self {
        let period = rng.between(PERIOD.0, PERIOD.1);
        Cricket {
            carrier: rng.between(CARRIER.0, CARRIER.1),
            period,
            this: period,
            pulses: rng.between(PULSES.0, PULSES.1 + 1.0).min(PULSES.1) as u32,
            gain: NEAR / rng.between(SPOT.0, SPOT.1),
            pan: 0.9 * rng.noise(),
            clock: rng.between(0.0, period),
            chirping: false,
            phase: 0.0,
        }
    }

    /// Advances by `dt`: the mono sample. It starts a chirp only while `chirping`.
    pub(super) fn next(&mut self, rng: &mut Rng, dt: f32, chirping: bool) -> f32 {
        self.clock += dt;
        if self.clock >= self.this {
            self.clock -= self.this;
            self.this = self.period * (1.0 + WANDER * rng.noise());
            self.chirping = chirping;
        }
        if !self.chirping {
            return 0.0;
        }
        let pulse = (self.clock / PULSE_EVERY) as u32;
        let t = (self.clock - pulse as f32 * PULSE_EVERY) / PULSE;
        if pulse >= self.pulses || t >= 1.0 {
            return 0.0;
        }
        self.phase = (self.phase + self.carrier * dt).fract();
        let envelope = sine(0.5 * t);
        let tone = sine(self.phase) + HARMONIC * sine((2.0 * self.phase).fract());
        CRICKET * self.gain * envelope * envelope * tone
    }

    /// Lets `step` (s) go by if it would be silent all that while (past its chirp's
    /// pulses, or not chirping, till the next chirp): whether it did.
    pub(super) fn idle(&mut self, step: f32) -> bool {
        let quiet = !self.chirping || self.clock > self.pulses as f32 * PULSE_EVERY;
        let idle = quiet && self.clock + step < self.this;
        if idle {
            self.clock += step;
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

    #[test]
    fn a_cricket_chirps_in_pulses_and_stops_after_its_chirp() {
        let mut rng = Rng(0x0bad_cafe);
        let mut cricket = Cricket::new(&mut rng);
        let dt = 1.0 / SAMPLE_RATE as f32;
        // Pulses: count the rises out of silence over 10 s.
        let mut run = |cricket: &mut Cricket, chirping: bool, seconds: f32| {
            let (mut pulses, mut was) = (0, false);
            for _ in 0..(seconds * SAMPLE_RATE as f32) as usize {
                let on = cricket.next(&mut rng, dt, chirping) != 0.0;
                pulses += usize::from(on && !was);
                was = on;
            }
            pulses
        };
        let pulses = run(&mut cricket, true, 10.0) as f32;
        let chirps = 10.0 / cricket.period;
        let per_chirp = pulses / chirps;
        assert!((2.5..5.5).contains(&per_chirp), "{pulses} {chirps}");
        run(&mut cricket, false, 1.0);
        assert_eq!(run(&mut cricket, false, 5.0), 0);
    }
}
