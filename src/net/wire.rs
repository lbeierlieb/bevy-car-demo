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
    fn get(r: &mut Reader) -> Option<Self> {
        let items: Option<Vec<T>> = (0..N).map(|_| r.get()).collect();
        items?.try_into().ok()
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
    fn bad_values_are_rejected() {
        assert_eq!(decode::<f32>(&f32::NAN.to_le_bytes()), None);
        assert_eq!(decode::<bool>(&[2]), None);
        assert_eq!(decode::<u32>(&[1, 2, 3]), None);
        assert_eq!(decode::<u8>(&[1, 2]), None, "bytes left over");
        assert_eq!(decode::<String>(&[5, b'a']), None);
    }
}
