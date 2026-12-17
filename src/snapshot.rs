//! A car's state between simulation steps as bytes: everything that changes as it drives
//! (the body's motion, the wheels, tires, engine, gearbox, fuel), not what its setup
//! decides. Loaded into a car built from the same setup, it carries on exactly as the
//! saved one would (`a_loaded_car_drives_on_as_the_saved_one`), so the server can hand a
//! player its car's state and the player's game can take it up. Values are written as
//! they are, to the bit, and checked when read (finite floats, sane rotations, catalogue
//! indices).

use bevy::prelude::*;

use crate::net::wire::{Reader, Wire};

/// State that can be saved and loaded into an existing value (one built from the same
/// setup, which keeps what the setup decides).
pub trait Snapshot {
    fn save(&self, out: &mut Vec<u8>);
    /// Nothing, if the bytes are malformed (the value may then be half loaded).
    fn load(&mut self, r: &mut Reader) -> Option<()>;
}

/// Snapshots of plain values, by their wire encoding.
macro_rules! leaf {
    ($($t:ty),*) => {$(
        impl Snapshot for $t {
            fn save(&self, out: &mut Vec<u8>) {
                self.put(out);
            }
            fn load(&mut self, r: &mut Reader) -> Option<()> {
                *self = r.get()?;
                Some(())
            }
        }
    )*};
}
leaf!(u8, i8, u16, u32, f32, f64, bool, Vec2, Vec3);

/// A catalogue index or count (one byte).
impl Snapshot for usize {
    fn save(&self, out: &mut Vec<u8>) {
        self.put(out);
    }
    fn load(&mut self, r: &mut Reader) -> Option<()> {
        *self = r.get()?;
        Some(())
    }
}

/// A rotation exactly as it is (the wire's `Quat` normalises it).
impl Snapshot for Quat {
    fn save(&self, out: &mut Vec<u8>) {
        self.to_array().put(out);
    }
    fn load(&mut self, r: &mut Reader) -> Option<()> {
        let q = Quat::from_array(r.get()?);
        (0.5..2.0).contains(&q.length_squared()).then(|| *self = q)
    }
}

impl<T: Snapshot, const N: usize> Snapshot for [T; N] {
    fn save(&self, out: &mut Vec<u8>) {
        for x in self {
            x.save(out);
        }
    }
    fn load(&mut self, r: &mut Reader) -> Option<()> {
        for x in self {
            x.load(r)?;
        }
        Some(())
    }
}

impl<T: Snapshot + Default> Snapshot for Option<T> {
    fn save(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(x) = self {
            x.save(out);
        }
    }
    fn load(&mut self, r: &mut Reader) -> Option<()> {
        *self = if r.get::<bool>()? {
            let mut x = T::default();
            x.load(r)?;
            Some(x)
        } else {
            None
        };
        Some(())
    }
}

impl<A: Snapshot, B: Snapshot> Snapshot for (A, B) {
    fn save(&self, out: &mut Vec<u8>) {
        self.0.save(out);
        self.1.save(out);
    }
    fn load(&mut self, r: &mut Reader) -> Option<()> {
        self.0.load(r)?;
        self.1.load(r)
    }
}

/// A snapshot of a struct made of the fields listed (the others are its setup's): used in
/// the struct's own module, so private fields can be listed. Fields listed after
/// `unbounded` are `f32`s that may be infinite (λ without fuel), saved after the others.
macro_rules! snapshot {
    ($t:ty { $($field:ident),* $(,)? } $(unbounded { $($wide:ident),* $(,)? })?) => {
        impl $crate::snapshot::Snapshot for $t {
            fn save(&self, out: &mut Vec<u8>) {
                $($crate::snapshot::Snapshot::save(&self.$field, out);)*
                $($($crate::snapshot::save_unbounded(self.$wide, out);)*)?
            }
            fn load(&mut self, r: &mut $crate::net::wire::Reader) -> Option<()> {
                $($crate::snapshot::Snapshot::load(&mut self.$field, r)?;)*
                $($($crate::snapshot::load_unbounded(&mut self.$wide, r)?;)*)?
                Some(())
            }
        }
    };
}
pub(crate) use snapshot;

/// Saves `value` into new bytes.
pub fn save<T: Snapshot>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.save(&mut out);
    out
}

/// Saves `value` into `out`, in place of what was in it (its room kept): `save`'s bytes.
pub fn save_into<T: Snapshot>(value: &T, out: &mut Vec<u8>) {
    out.clear();
    value.save(out);
}

/// An `f32` that may be infinite, exactly as it is.
pub fn save_unbounded(x: f32, out: &mut Vec<u8>) {
    out.extend_from_slice(&x.to_le_bytes());
}

/// The same read back: anything but NaN.
pub fn load_unbounded(x: &mut f32, r: &mut Reader) -> Option<()> {
    let read = f32::from_le_bytes(r.take(4)?.try_into().ok()?);
    (!read.is_nan()).then(|| *x = read)
}

/// `value`'s state saved into `out` (what was in it is dropped); whether it loads again
/// (into `value` itself, which changes nothing): no number in it has blown up, so a game
/// it's sent to can take it up.
pub fn sound<T: Snapshot>(value: &mut T, out: &mut Vec<u8>) -> bool {
    out.clear();
    value.save(out);
    let mut r = Reader::new(out);
    value.load(&mut r).is_some() && r.done()
}

/// Loads all of `bytes` into `value`; false (and `value` as it was) if they're malformed
/// or there are bytes left over.
pub fn load<T: Snapshot>(value: &mut T, bytes: &[u8]) -> bool {
    thread_local! {
        /// The value as it was, kept for the next load (its room reused).
        static BEFORE: std::cell::Cell<Vec<u8>> = std::cell::Cell::default();
    }
    let mut before = BEFORE.take();
    save_into(value, &mut before);
    let mut r = Reader::new(bytes);
    let loaded = value.load(&mut r).is_some() && r.done();
    if !loaded {
        // (A value's own state always loads.)
        let mut r = Reader::new(&before);
        let restored = value.load(&mut r).is_some() && r.done();
        debug_assert!(restored, "a state saved couldn't be loaded back");
    }
    BEFORE.set(before);
    loaded
}

/// `car` saved and loaded into a car of its build elsewhere drives on as it does, to the
/// bit, for 240 steps on `terrain` (both holding its controls).
#[cfg(test)]
pub fn assert_drives_on(car: &crate::car::Car, terrain: &crate::terrain::Terrain) {
    use crate::sim::{STEP, step_car};
    let mut car = car.clone();
    let mut loaded = crate::car::Car::spawn_at(car.setup.clone(), terrain, 30.0, 0.0, 0.0);
    assert!(load(&mut loaded, &save(&car)));
    loaded.controls = car.controls;
    for _ in 0..240 {
        step_car(&mut car, terrain, STEP);
        step_car(&mut loaded, terrain, STEP);
    }
    assert_eq!(save(&loaded), save(&car));
}
