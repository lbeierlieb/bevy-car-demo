//! The synths' white noise and random draws, and the gain a band of that noise needs.

use std::f32::consts::PI;

use super::SAMPLE_RATE;

/// Random numbers (xorshift), from a seed that isn't 0.
#[derive(Clone, Copy)]
pub(super) struct Rng(pub(super) u32);

impl Rng {
    /// The next draw, 0 to 1.
    pub(super) fn draw(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }

    /// White noise: uniform from -1 to 1.
    pub(super) fn noise(&mut self) -> f32 {
        self.draw() * 2.0 - 1.0
    }

    /// Uniform from 0 to 1 (`noise`'s, so coarser than `draw` near 0).
    pub(super) fn uniform(&mut self) -> f32 {
        0.5 + 0.5 * self.noise()
    }

    /// Uniform from `from` to `to`.
    pub(super) fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.uniform()
    }
}

/// A band-pass's gain (a `Resonator` tuned to `frequency` and `q`) that brings white noise
/// (-1..1) through it back to an RMS of 1.
pub(super) fn band_gain(frequency: f32, q: f32) -> f32 {
    3f32.sqrt() / (PI * frequency / (q * SAMPLE_RATE as f32)).sqrt()
}
