//! How a source some way off is heard, for everything placed from the camera (other
//! cars' engines, horns, bursting tires, wading cars, helicopters, bells): its volume by
//! the distance (`Reach`), the Doppler shift (`doppler`), and which of a few slots each of
//! the nearest sources sounds in (`keep_slots`).

use bevy::prelude::Entity;

/// The speed of sound (m/s).
pub(super) const SOUND_SPEED: f32 = 343.0;

/// How far a kind of source carries: full within `near` (m), falling with the distance
/// beyond, faded out over the last fifth of `range` (m).
#[derive(Clone, Copy)]
pub(super) struct Reach {
    pub near: f32,
    pub range: f32,
}

impl Reach {
    /// 1 within `near`, falling with the distance beyond.
    pub fn nearness(self, distance: f32) -> f32 {
        self.near / distance.max(self.near)
    }

    /// How loud a source is from `distance` (m) away (0..1).
    pub fn volume(self, distance: f32) -> f32 {
        let fade = ((self.range - distance) / (0.2 * self.range)).clamp(0.0, 1.0);
        self.nearness(distance) * fade
    }

    /// How dull it is: a low-pass's cutoff, `top` (Hz) within `near`, falling with the
    /// square root of the distance.
    pub fn cutoff(self, top: f32, distance: f32) -> f32 {
        top * self.nearness(distance).sqrt()
    }
}

/// The Doppler factor (times the pitch) for a source closing in at `closing` (m/s), which
/// counts up to `most` either way (positions jump).
pub(super) fn doppler(closing: f32, most: f32) -> f32 {
    SOUND_SPEED / (SOUND_SPEED - closing.clamp(-most, most))
}

/// Gives the sources `heard` now (the nearest first, at most as many as there are slots)
/// their slots: those still heard keep theirs, the rest take the free ones.
pub(super) fn keep_slots(
    slots: &mut [Option<Entity>],
    heard: impl Iterator<Item = Entity> + Clone,
) {
    for slot in slots.iter_mut() {
        if slot.is_some_and(|entity| !heard.clone().any(|h| h == entity)) {
            *slot = None;
        }
    }
    for entity in heard {
        if !slots.contains(&Some(entity))
            && let Some(free) = slots.iter_mut().find(|slot| slot.is_none())
        {
            *free = Some(entity);
        }
    }
}
