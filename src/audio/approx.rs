//! Cheaper stand-ins for the maths the synths do every sample, as plain arithmetic (the
//! same cost on every platform, the web's included, and for every input): each within a
//! few ten-millionths of the real thing, far below anything heard (about −130 dB).

/// `sin(π/2 · u)` for `u` from 0 to 1 (a quarter of a sine wave): within 2·10⁻⁷.
/// `quarter_sine(1 − u)` is the cosine.
pub(super) fn quarter_sine(u: f32) -> f32 {
    // Fitted to the least largest error over -1..1 (odd, so it's that over 0..1).
    // (Its first is near π/2 but isn't it.)
    #[allow(clippy::approx_constant)]
    const C: [f32; 5] = [
        1.570_796_3,
        -0.645_963_4,
        0.079_688_48,
        -0.004_672_228,
        0.000_150_820_62,
    ];
    let u2 = u * u;
    u * (C[0] + u2 * (C[1] + u2 * (C[2] + u2 * (C[3] + u2 * C[4]))))
}

/// The hyperbolic tangent, within 4·10⁻⁷ everywhere (Eigen's rational fit, ±1 beyond
/// ±7.9).
pub(super) fn tanh(x: f32) -> f32 {
    const ALPHA: [f32; 7] = [
        4.893_524_6e-3,
        6.372_619_3e-4,
        1.485_722_4e-5,
        5.122_297e-8,
        -8.604_672e-11,
        2.000_188e-13,
        -2.760_768_5e-16,
    ];
    const BETA: [f32; 4] = [4.893_525e-3, 2.268_434_6e-3, 1.185_347_1e-4, 1.198_258_4e-6];
    let x = x.clamp(-7.905_311, 7.905_311);
    let x2 = x * x;
    let p = ALPHA[0]
        + x2 * (ALPHA[1]
            + x2 * (ALPHA[2]
                + x2 * (ALPHA[3] + x2 * (ALPHA[4] + x2 * (ALPHA[5] + x2 * ALPHA[6])))));
    let q = BETA[0] + x2 * (BETA[1] + x2 * (BETA[2] + x2 * BETA[3]));
    x * p / q
}

/// `exp(-x)` for `x` from 0 to 0.02 (a decay's step in a sample): within an ulp.
pub(super) fn decay_step(x: f32) -> f32 {
    // Its series to the fourth power: the next term is under 3·10⁻¹².
    1.0 - x * (1.0 - x * (0.5 - x * (1.0 / 6.0 - x * (1.0 / 24.0))))
}

/// `x`, or 0 once it's under 10⁻³⁰: something dying away by steps, or ringing out in a
/// filter, gets there instead of lingering in the subnormal numbers, which are many times
/// slower to work with on most processors.
pub(super) fn flush(x: f32) -> f32 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_ins_are_as_good_as_the_real_ones() {
        let mut worst = [0.0f64; 3];
        for i in 0..=200_000 {
            let u = i as f32 / 200_000.0;
            let sine = (0.5 * std::f64::consts::PI * f64::from(u)).sin();
            worst[0] = worst[0].max((f64::from(quarter_sine(u)) - sine).abs());
            let x = 20.0 * u - 10.0;
            worst[1] = worst[1].max((f64::from(tanh(x)) - f64::from(x).tanh()).abs());
            let x = 0.02 * u;
            let exp = (-f64::from(x)).exp();
            worst[2] = worst[2].max((f64::from(decay_step(x)) - exp).abs() / exp);
        }
        assert!(worst[0] < 3e-7, "{worst:?}");
        assert!(worst[1] < 5e-7, "{worst:?}");
        assert!(worst[2] < 1.5e-7, "{worst:?}");
        assert_eq!(tanh(0.0), 0.0);
        assert_eq!(quarter_sine(0.0), 0.0);
        assert!(tanh(100.0) <= 1.0 && tanh(-100.0) >= -1.0);
    }
}
