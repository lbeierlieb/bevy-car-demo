//! The maths beyond `+ - * /` and `sqrt` that a car's step does (sines, exponentials,
//! powers, logarithms), the same to the bit on every platform: through the `libm` crate,
//! the same Rust code everywhere. The standard library's (`f32::sin` and the rest) is the
//! platform's C library natively and a port of musl's on the web, a last bit apart now
//! and then, and the web's prediction would never agree with the native server (see
//! "Server authority" in `src/net/CLAUDE.md`). Glam's and bevy's own such maths go
//! through `libm` too (bevy's `libm` feature), and glam runs without SIMD everywhere
//! (`scalar-math`, `Cargo.toml`).
//!
//! `clippy.toml` disallows the standard library's everywhere but in the modules that only
//! draw, sound, edit or take input (allowed where `lib.rs` declares them);
//! `sim::same_bits` checks the result. `sqrt`, `abs`, `mul_add`, `floor` and the like are
//! exact everywhere and stay as they are.
//!
//! Each function takes `f32` or `f64`, as the method of the same name does.

/// `f32` and `f64`, each function as `libm` has it.
pub trait Float: Copy {
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn tan(self) -> Self;
    fn asin(self) -> Self;
    fn acos(self) -> Self;
    fn atan(self) -> Self;
    fn sinh(self) -> Self;
    fn cosh(self) -> Self;
    fn tanh(self) -> Self;
    fn asinh(self) -> Self;
    fn acosh(self) -> Self;
    fn atanh(self) -> Self;
    fn exp(self) -> Self;
    fn exp2(self) -> Self;
    fn exp_m1(self) -> Self;
    fn ln(self) -> Self;
    fn ln_1p(self) -> Self;
    fn log2(self) -> Self;
    fn log10(self) -> Self;
    fn cbrt(self) -> Self;
    fn atan2(self, x: Self) -> Self;
    fn powf(self, n: Self) -> Self;
    fn hypot(self, other: Self) -> Self;
    fn sin_cos(self) -> (Self, Self);
    /// `self` to the power `n`, by squaring (as the compiler's builtin for `powi` does).
    fn powi(self, n: i32) -> Self;
}

macro_rules! float {
    ($t:ty; $($name:ident = $libm:ident),*; $($name2:ident = $libm2:ident),*; $sincos:ident) => {
        impl Float for $t {
            $(
                #[inline]
                fn $name(self) -> Self {
                    libm::$libm(self)
                }
            )*
            $(
                #[inline]
                fn $name2(self, other: Self) -> Self {
                    libm::$libm2(self, other)
                }
            )*
            #[inline]
            fn sin_cos(self) -> (Self, Self) {
                libm::$sincos(self)
            }
            #[inline]
            fn powi(self, n: i32) -> Self {
                let (mut x, mut m, mut r) = (self, n.unsigned_abs(), 1.0);
                loop {
                    if m & 1 == 1 {
                        r *= x;
                    }
                    m >>= 1;
                    if m == 0 {
                        break;
                    }
                    x *= x;
                }
                if n < 0 { 1.0 / r } else { r }
            }
        }
    };
}

float!(f32;
    sin = sinf, cos = cosf, tan = tanf, asin = asinf, acos = acosf, atan = atanf,
    sinh = sinhf, cosh = coshf, tanh = tanhf, asinh = asinhf, acosh = acoshf,
    atanh = atanhf, exp = expf, exp2 = exp2f, exp_m1 = expm1f, ln = logf, ln_1p = log1pf,
    log2 = log2f, log10 = log10f, cbrt = cbrtf;
    atan2 = atan2f, powf = powf, hypot = hypotf;
    sincosf);
float!(f64;
    sin = sin, cos = cos, tan = tan, asin = asin, acos = acos, atan = atan,
    sinh = sinh, cosh = cosh, tanh = tanh, asinh = asinh, acosh = acosh,
    atanh = atanh, exp = exp, exp2 = exp2, exp_m1 = expm1, ln = log, ln_1p = log1p,
    log2 = log2, log10 = log10, cbrt = cbrt;
    atan2 = atan2, powf = pow, hypot = hypot;
    sincos);

macro_rules! unary {
    ($($name:ident),*) => {$(
        #[inline]
        pub fn $name<T: Float>(x: T) -> T {
            Float::$name(x)
        }
    )*};
}
unary!(
    sin, cos, tan, asin, acos, atan, sinh, cosh, tanh, asinh, acosh, atanh, exp, exp2, exp_m1, ln,
    ln_1p, log2, log10, cbrt
);

/// The angle of the point (`x`, `y`) from the x axis, as `y.atan2(x)`.
#[inline]
pub fn atan2<T: Float>(y: T, x: T) -> T {
    y.atan2(x)
}

#[inline]
pub fn powf<T: Float>(x: T, n: T) -> T {
    x.powf(n)
}

#[inline]
pub fn powi<T: Float>(x: T, n: i32) -> T {
    x.powi(n)
}

#[inline]
pub fn hypot<T: Float>(x: T, y: T) -> T {
    x.hypot(y)
}

#[inline]
pub fn sin_cos<T: Float>(x: T) -> (T, T) {
    x.sin_cos()
}

/// Hermite's smooth step: 0 at `from`, 1 at `to`, eased between (plain arithmetic, the
/// same everywhere).
pub fn smoothstep((from, to): (f32, f32), x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Perlin's smoother step: 0 below 0, 1 above 1, starting and ending with no
/// acceleration either.
pub fn smootherstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (6.0 * x - 15.0) + 10.0)
}

/// A step of a splitmix64 generator's state.
pub const SPLITMIX: u64 = 0x9e37_79b9_7f4a_7c15;

/// A hash of `n`: what splitmix64 draws from the state `n`. (`terrain::format::parked` has
/// its own: the bake tool builds that file by itself.)
pub fn splitmix(n: u64) -> u64 {
    scramble(n.wrapping_add(SPLITMIX))
}

/// Splitmix64's finish: `z`'s bits mixed.
pub fn scramble(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
