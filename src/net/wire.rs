//! The bytes on the network: a compact little-endian encoding, by hand. Reading checks
//! everything (lengths, float values, catalogue indices where it matters), so a bad or
//! hostile message is rejected rather than trusted.

use bevy::prelude::*;

use crate::catalogue::Shared;

/// Something that goes over the network.
pub trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(r: &mut Reader) -> Option<Self>;
}

/// Reads values off the front of a message: cars by their places in a catalogue, which
/// the reader needs then.
pub struct Reader<'a> {
    bytes: &'a [u8],
    catalogue: Option<&'a Shared>,
    /// How many values of their own kind the one being read is in (`nested`).
    depth: u8,
}

/// The most levels of values in values of their own kind (`Reader::nested`).
pub const MOST_NESTED: u8 = 4;

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self::with(bytes, None)
    }

    /// Reads cars as built from `catalogue`.
    pub fn with(bytes: &'a [u8], catalogue: Option<&'a Shared>) -> Self {
        Self {
            bytes,
            catalogue,
            depth: 0,
        }
    }

    /// The catalogue cars are read with, if there's one (a car without one is malformed).
    pub fn catalogue(&self) -> Option<&'a Shared> {
        self.catalogue
    }

    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.bytes.len() < n {
            return None;
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Some(head)
    }

    pub fn get<T: Wire>(&mut self) -> Option<T> {
        T::get(self)
    }

    /// A value inside one of its own kind (a submenu's rows in a menu's), at most
    /// `MOST_NESTED` levels deep: a message nesting deeper is malformed (reading it
    /// mustn't overflow the stack).
    pub fn nested<T: Wire>(&mut self) -> Option<T> {
        (self.depth < MOST_NESTED).then_some(())?;
        self.depth += 1;
        let value = self.get();
        self.depth -= 1;
        value
    }

    /// Whether everything was read (a message with bytes left over is malformed).
    pub fn done(&self) -> bool {
        self.bytes.is_empty()
    }
}

macro_rules! number {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn get(r: &mut Reader) -> Option<Self> {
                Some(<$t>::from_le_bytes(r.take(size_of::<$t>())?.try_into().ok()?))
            }
        }
    )*};
}
number!(u8, u16, u32, u64, i8, i16, i32, i64);

/// Writes a field (`fields!`, `tagged!`): as itself, or wrapped (`as Wrapper`: a newtype
/// of its own encoding). A field's reader (`: read`) doesn't change how it's written.
macro_rules! put_field {
    ($x:expr, $out:ident) => {
        $crate::net::wire::Wire::put($x, $out)
    };
    ($x:expr, $out:ident as $w:path) => {
        $crate::net::wire::Wire::put(&$w(::std::clone::Clone::clone($x)), $out)
    };
    ($x:expr, $out:ident : $read:path) => {
        $crate::net::wire::Wire::put($x, $out)
    };
}
pub(crate) use put_field;

/// Reads a field (`fields!`, `tagged!`): as itself, wrapped (`as Wrapper`), or with a
/// function of its own (`: read`, taking the `Reader`, for checks a type alone can't make).
macro_rules! get_field {
    ($r:ident) => {
        $r.get()?
    };
    ($r:ident as $w:path) => {
        $r.get::<$w>()?.0
    };
    ($r:ident : $read:path) => {
        $read($r)?
    };
}
pub(crate) use get_field;

/// A struct as its fields one after another, in the order listed; each as in
/// `put_field!` (`name as LongText`, `lanes: get_lanes`). `check |value| …` (or
/// `|value, reader|`, for the catalogue) refuses a value read that fails it.
macro_rules! fields {
    ($t:ty {
        $($f:ident $(as $w:path)? $(: $read:path)?),* $(,)?
    } $(check |$v:ident $(, $rr:ident)?| $check:expr)?) => {
        impl $crate::net::wire::Wire for $t {
            fn put(&self, out: &mut Vec<u8>) {
                $($crate::net::wire::put_field!(&self.$f, out $(as $w)? $(: $read)?);)*
            }
            fn get(r: &mut $crate::net::wire::Reader) -> Option<Self> {
                let value = Self {
                    $($f: $crate::net::wire::get_field!(r $(as $w)? $(: $read)?),)*
                };
                $(
                    let $v = &value;
                    $(let $rr: &$crate::net::wire::Reader = r;)?
                    if !($check) {
                        return None;
                    }
                )?
                Some(value)
            }
        }
    };
}
pub(crate) use fields;

/// An enum without data, by its place in `all` (a byte).
macro_rules! listed {
    ($t:ty, $all:expr) => {
        impl $crate::net::wire::Wire for $t {
            fn put(&self, out: &mut Vec<u8>) {
                let at = $all.iter().position(|x| x == self).unwrap_or(0);
                $crate::net::wire::Wire::put(&at, out);
            }
            fn get(r: &mut $crate::net::wire::Reader) -> Option<Self> {
                $all.get(r.get::<usize>()?).copied()
            }
        }
    };
}
pub(crate) use listed;

/// An enum as a byte, its variant's tag, then the variant's fields in order, each as in
/// `fields!`: `tagged!(E { 0 => Unit, 1 => Tuple(a), 2 => Struct { b, c: read } })`.
macro_rules! tagged {
    ($t:ty { $(
        $tag:literal => $v:ident
        $({ $($f:ident $(as $fw:path)? $(: $fr:path)?),* $(,)? })?
        $(( $($p:ident $(as $pw:path)? $(: $pr:path)?),* $(,)? ))?
    ),* $(,)? }) => {
        impl $crate::net::wire::Wire for $t {
            fn put(&self, out: &mut Vec<u8>) {
                match self {
                    $(Self::$v $({ $($f),* })? $(( $($p),* ))? => {
                        <u8 as $crate::net::wire::Wire>::put(&$tag, out);
                        $($($crate::net::wire::put_field!($f, out $(as $fw)? $(: $fr)?);)*)?
                        $($($crate::net::wire::put_field!($p, out $(as $pw)? $(: $pr)?);)*)?
                    })*
                }
            }
            fn get(r: &mut $crate::net::wire::Reader) -> Option<Self> {
                Some(match r.get::<u8>()? {
                    $($tag => Self::$v
                        $({ $($f: $crate::net::wire::get_field!(r $(as $fw)? $(: $fr)?)),* })?
                        $(( $({
                            let $p = $crate::net::wire::get_field!(r $(as $pw)? $(: $pr)?);
                            $p
                        }),* ))?,
                    )*
                    _ => return None,
                })
            }
        }
    };
}
pub(crate) use tagged;

/// Text longer than a chat line (a catalogue's names and descriptions): up to
/// `MAX_LONG_TEXT` bytes.
pub struct LongText(pub String);

/// The longest `LongText` (bytes).
pub const MAX_LONG_TEXT: usize = 2000;

impl Wire for LongText {
    fn put(&self, out: &mut Vec<u8>) {
        let mut end = self.0.len().min(MAX_LONG_TEXT);
        while !self.0.is_char_boundary(end) {
            end -= 1;
        }
        (end as u16).put(out);
        out.extend_from_slice(&self.0.as_bytes()[..end]);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = usize::from(r.get::<u16>()?);
        (n <= MAX_LONG_TEXT).then_some(())?;
        Some(Self(String::from_utf8(r.take(n)?.to_vec()).ok()?))
    }
}

impl<T: Wire> Wire for Box<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Box::new(r.get()?))
    }
}

impl<T: Wire> Wire for std::sync::Arc<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (**self).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(std::sync::Arc::new(r.get()?))
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some((r.get()?, r.get()?))
    }
}

impl Wire for f32 {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
    /// Only finite values.
    fn get(r: &mut Reader) -> Option<Self> {
        let x = f32::from_le_bytes(r.take(4)?.try_into().ok()?);
        x.is_finite().then_some(x)
    }
}

impl Wire for f64 {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let x = f64::from_le_bytes(r.take(8)?.try_into().ok()?);
        x.is_finite().then_some(x)
    }
}

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn get(r: &mut Reader) -> Option<Self> {
        match r.get::<u8>()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

/// Indices into catalogues, as one byte.
impl Wire for usize {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::try_from(*self).expect("an index over 255"));
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(usize::from(r.get::<u8>()?))
    }
}

/// Bytes of a big message (engine maps), up to `MAX_BLOB`.
#[derive(Clone, Debug, PartialEq)]
pub struct Blob(pub Vec<u8>);

/// The most bytes in a `Blob`.
pub const MAX_BLOB: usize = 8 << 20;

impl Wire for Blob {
    fn put(&self, out: &mut Vec<u8>) {
        u32::try_from(self.0.len()).expect("too long").put(out);
        out.extend_from_slice(&self.0);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.get::<u32>()? as usize;
        (n <= MAX_BLOB).then_some(())?;
        Some(Self(r.take(n)?.to_vec()))
    }
}

/// Text up to `MAX_TEXT` bytes.
pub const MAX_TEXT: usize = 200;

impl Wire for String {
    fn put(&self, out: &mut Vec<u8>) {
        let mut end = self.len().min(MAX_TEXT);
        while !self.is_char_boundary(end) {
            end -= 1;
        }
        (end as u8).put(out);
        out.extend_from_slice(&self.as_bytes()[..end]);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = usize::from(r.get::<u8>()?);
        String::from_utf8(r.take(n)?.to_vec()).ok()
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(x) = self {
            x.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(if r.get::<bool>()? {
            Some(r.get()?)
        } else {
            None
        })
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        u16::try_from(self.len()).expect("too long").put(out);
        for x in self {
            x.put(out);
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let n = r.get::<u16>()?;
        (0..n).map(|_| r.get()).collect()
    }
}

impl<T: Wire, const N: usize> Wire for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        for x in self {
            x.put(out);
        }
    }
    /// (Read in place, none after the first that fails, as a list collected would.)
    fn get(r: &mut Reader) -> Option<Self> {
        let mut read = true;
        let items: [Option<T>; N] = std::array::from_fn(|_| {
            let item = if read { r.get() } else { None };
            read = item.is_some();
            item
        });
        read.then(|| items.map(|item| item.expect("all read")))
    }
}

impl Wire for Vec2 {
    fn put(&self, out: &mut Vec<u8>) {
        self.to_array().put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Vec2::from_array(r.get()?))
    }
}

fields!(crate::terrain::Spawn { at, heading });

impl Wire for Vec3 {
    fn put(&self, out: &mut Vec<u8>) {
        self.to_array().put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Vec3::from_array(r.get()?))
    }
}

/// A rotation, normalised when read (a zero one is rejected).
impl Wire for Quat {
    fn put(&self, out: &mut Vec<u8>) {
        self.to_array().put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let q = Quat::from_array(r.get()?);
        (q.length_squared() > 0.5).then(|| q.normalize())
    }
}

/// `x` in whole steps of `step`, rounded and held to ±`most` of them (a NaN: none).
pub fn steps(x: f32, step: f32, most: i32) -> i32 {
    ((x / step).round() as i32).clamp(-most, most)
}

/// `x` in whole steps of `step` as a `u16`, rounded and held to 0..=`u16::MAX` of them.
pub fn put_unsigned(x: f32, step: f32, out: &mut Vec<u8>) {
    ((x / step).round().clamp(0.0, f32::from(u16::MAX)) as u16).put(out);
}

/// What `put_unsigned` wrote.
pub fn get_unsigned(r: &mut Reader, step: f32) -> Option<f32> {
    Some(f32::from(r.get::<u16>()?) * step)
}

/// `x` in whole steps of `step` as an `i16`, rounded and held to its range.
pub fn put_signed(x: f32, step: f32, out: &mut Vec<u8>) {
    (steps(x, step, i16::MAX.into()) as i16).put(out);
}

/// What `put_signed` wrote.
pub fn get_signed(r: &mut Reader, step: f32) -> Option<f32> {
    Some(f32::from(r.get::<i16>()?) * step)
}

/// The bits of each of `put_vector`'s three numbers.
const VECTOR_BITS: u32 = 21;
const VECTOR_MOST: i32 = (1 << (VECTOR_BITS - 1)) - 1;

/// A vector in 8 bytes: each component in whole steps of `step` (rounded, held to
/// ±(2²⁰ − 1) of them), 21 bits each (offset to be positive) in a `u64`, the top bit clear.
pub fn put_vector(v: Vec3, step: f32, out: &mut Vec<u8>) {
    let bits = v.to_array().iter().enumerate().fold(0u64, |bits, (i, &x)| {
        let stored = (steps(x, step, VECTOR_MOST) + VECTOR_MOST + 1) as u64;
        bits | stored << (VECTOR_BITS * i as u32)
    });
    bits.put(out);
}

/// What `put_vector` wrote (a top bit set is malformed).
pub fn get_vector(r: &mut Reader, step: f32) -> Option<Vec3> {
    let bits: u64 = r.get()?;
    (bits >> (3 * VECTOR_BITS) == 0).then_some(())?;
    let component = |i: u32| {
        let stored = (bits >> (VECTOR_BITS * i)) & ((1 << VECTOR_BITS) - 1);
        (stored as i32 - VECTOR_MOST - 1) as f32 * step
    };
    Some(Vec3::new(component(0), component(1), component(2)))
}

/// The bits of each of `put_rotation`'s three components.
const ROTATION_BITS: u32 = 20;
const ROTATION_MOST: i32 = (1 << (ROTATION_BITS - 1)) - 1;
/// The step of `put_rotation`'s components: the smaller three of a unit quaternion are
/// within ±1/√2.
const ROTATION_STEP: f32 = std::f32::consts::FRAC_1_SQRT_2 / ROTATION_MOST as f32;

/// A rotation in 8 bytes, "smallest three": which of the unit quaternion's components is
/// largest (2 bits; the quaternion turned to make it positive, the same rotation), then
/// the other three in their order, each in steps of `ROTATION_STEP` (1/√2 over 2¹⁹ − 1:
/// 1.35e-6, so the rotation is within about 2.5e-6 rad, 0.00015°, of the one sent), 20
/// bits each (offset to be positive); the top two bits clear. The largest is worked out
/// from the others when read.
pub fn put_rotation(q: Quat, out: &mut Vec<u8>) {
    let q = q.normalize().to_array();
    let largest = (0..4)
        .max_by(|&a, &b| q[a].abs().total_cmp(&q[b].abs()))
        .unwrap_or(3);
    let sign = if q[largest] < 0.0 { -1.0 } else { 1.0 };
    let others = (0..4).filter(|&i| i != largest);
    let bits = others.enumerate().fold(largest as u64, |bits, (n, i)| {
        let stored = (steps(sign * q[i], ROTATION_STEP, ROTATION_MOST) + ROTATION_MOST + 1) as u64;
        bits | stored << (2 + ROTATION_BITS * n as u32)
    });
    bits.put(out);
}

/// What `put_rotation` wrote (top bits set are malformed): a unit quaternion.
pub fn get_rotation(r: &mut Reader) -> Option<Quat> {
    let bits: u64 = r.get()?;
    (bits >> (2 + 3 * ROTATION_BITS) == 0).then_some(())?;
    let largest = (bits & 3) as usize;
    let mut q = [0.0f32; 4];
    let mut squares = 0.0;
    for (n, i) in (0..4).filter(|&i| i != largest).enumerate() {
        let stored = (bits >> (2 + ROTATION_BITS * n as u32)) & ((1 << ROTATION_BITS) - 1);
        q[i] = (stored as i32 - ROTATION_MOST - 1) as f32 * ROTATION_STEP;
        squares += q[i] * q[i];
    }
    q[largest] = (1.0 - squares).max(0.0).sqrt();
    // (Out of what a unit quaternion's smaller three can be, the largest comes out 0: the
    // others are then still a rotation, normalised.)
    Some(Quat::from_array(q).normalize())
}

/// Writes `value` into a new message.
pub fn encode<T: Wire>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.put(&mut out);
    out
}

/// Reads a whole message, or nothing if it's malformed.
pub fn decode<T: Wire>(bytes: &[u8]) -> Option<T> {
    decode_with(bytes, None)
}

/// Reads a whole message with cars built from `catalogue`, or nothing if it's malformed.
pub fn decode_with<T: Wire>(bytes: &[u8], catalogue: Option<&Shared>) -> Option<T> {
    let mut r = Reader::with(bytes, catalogue);
    let value = r.get()?;
    r.done().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_back() {
        let v = (
            7u8,
            -0.5f32,
            Vec3::new(1.0, 2.0, 3.0),
            "Grüße".to_string(),
            vec![1u16, 2, 3],
        );
        let mut out = Vec::new();
        v.0.put(&mut out);
        v.1.put(&mut out);
        v.2.put(&mut out);
        v.3.put(&mut out);
        v.4.put(&mut out);
        let mut r = Reader::new(&out);
        assert_eq!(r.get::<u8>(), Some(v.0));
        assert_eq!(r.get::<f32>(), Some(v.1));
        assert_eq!(r.get::<Vec3>(), Some(v.2));
        assert_eq!(r.get::<String>(), Some(v.3));
        assert_eq!(r.get::<Vec<u16>>(), Some(v.4));
        assert!(r.done());
    }

    #[test]
    fn packed_rotations_and_vectors_read_back_near() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let rotations = [
            Quat::IDENTITY,
            -Quat::IDENTITY,
            Quat::from_rotation_y(0.3),
            Quat::from_rotation_x(std::f32::consts::PI),
            // Two components as large: either may be taken.
            Quat::from_xyzw(half, 0.0, 0.0, half),
            Quat::from_xyzw(0.5, -0.5, 0.5, -0.5),
            Quat::from_euler(EulerRot::YXZ, 2.0, -1.0, 0.4),
        ];
        for q in rotations {
            let mut out = Vec::new();
            put_rotation(q, &mut out);
            assert_eq!(out.len(), 8);
            let read = get_rotation(&mut Reader::new(&out)).unwrap();
            assert!(read.is_normalized());
            // The same rotation, whichever sign.
            let off = (read - q).length().min((read + q).length());
            assert!(off < 3e-6, "{q}: {read}");
            // Written again, the same bytes, but where two components tie (either may come
            // out the larger when read).
            let mut again = Vec::new();
            put_rotation(read, &mut again);
            let tie = q.to_array().iter().filter(|x| x.abs() > 0.49).count() > 1;
            assert!(tie || again == out, "{q}");
        }
        let v = Vec3::new(-12.345, 0.0, 1e9);
        let mut out = Vec::new();
        put_vector(v, 1.0 / 2048.0, &mut out);
        let read = get_vector(&mut Reader::new(&out), 1.0 / 2048.0).unwrap();
        assert!((read.x - v.x).abs() <= 0.5 / 2048.0);
        assert_eq!(read.y, 0.0);
        assert_eq!(read.z, VECTOR_MOST as f32 / 2048.0, "held to its range");
        // A NaN is sent as nothing; what's read is always finite.
        let mut out = Vec::new();
        put_vector(Vec3::NAN, 1.0, &mut out);
        assert_eq!(get_vector(&mut Reader::new(&out), 1.0), Some(Vec3::ZERO));
        // Bits that mean nothing set: malformed.
        let top = (1u64 << 63).to_le_bytes();
        assert_eq!(get_vector(&mut Reader::new(&top), 1.0), None);
        assert_eq!(get_rotation(&mut Reader::new(&top)), None);
        // Smaller three out of a unit quaternion's: still a rotation.
        let all = ((1u64 << 62) - 1).to_le_bytes();
        assert!(
            get_rotation(&mut Reader::new(&all))
                .unwrap()
                .is_normalized()
        );
    }

    #[test]
    fn bad_values_are_rejected() {
        assert_eq!(decode::<f32>(&f32::NAN.to_le_bytes()), None);
        assert_eq!(decode::<bool>(&[2]), None);
        assert_eq!(decode::<u32>(&[1, 2, 3]), None);
        assert_eq!(decode::<u8>(&[1, 2]), None, "bytes left over");
        assert_eq!(decode::<String>(&[5, b'a']), None);
    }
}
