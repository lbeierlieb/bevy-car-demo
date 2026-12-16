//! Wasm has builtins for simple float operations, significantly faster than soft float
//! operations.
//!
//! car-sim's patch: upstream reaches them through the unstable `core::arch::wasm32`
//! intrinsics (nightly only, `unstable-intrinsics`), so on stable Rust every `sqrtf` was
//! the soft routine. Here they go through std's methods, which compile to the same
//! instructions (`f32.sqrt`, `f32.floor`, `f32.nearest`, ...) on stable. All of them are
//! exact (IEEE 754's correctly rounded square root, the roundings), so their results are
//! the soft routines' to the bit.

extern crate std;

pub fn ceil(x: f64) -> f64 {
    x.ceil()
}

pub fn ceilf(x: f32) -> f32 {
    x.ceil()
}

pub fn fabs(x: f64) -> f64 {
    x.abs()
}

pub fn fabsf(x: f32) -> f32 {
    x.abs()
}

pub fn floor(x: f64) -> f64 {
    x.floor()
}

pub fn floorf(x: f32) -> f32 {
    x.floor()
}

pub fn rint(x: f64) -> f64 {
    x.round_ties_even()
}

pub fn rintf(x: f32) -> f32 {
    x.round_ties_even()
}

pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

pub fn sqrtf(x: f32) -> f32 {
    x.sqrt()
}

pub fn trunc(x: f64) -> f64 {
    x.trunc()
}

pub fn truncf(x: f32) -> f32 {
    x.trunc()
}
