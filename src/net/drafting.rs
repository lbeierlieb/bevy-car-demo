//! Drafting over the net (see "Drafting" in the notes): the wakes a player's car meets
//! come from the other cars' states the server sent that player, as they were `DELAY`
//! steps before, so the server (which keeps what it sent, `Peer::wakes`) and the
//! player's game (which keeps what came, `Connection::wakes`) step the car in the same
//! wakes to the bit, and the prediction agrees with the server behind another car.
//!
//! Each `Cars` message says which step of the player's it's as of (the step the server
//! had driven their car through when it sent it). For the player's step `step`, each car's
//! state is the one last kept with a step `DELAY` to `DELAY + STALE` before it (none: no
//! wake from that car), carried on straight at its velocity to where the step starts
//! (`Wakes::at`). Both sides keep the states as they are on the wire (`CarState::as_sent`),
//! with the box the car was last told to have.

use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;

use super::protocol::{CarId, CarState};
use super::steps_after;
use crate::physics::collision::Obb;
use crate::physics::rigid_body::RigidBody;
use crate::sim::STEP;

/// How many steps before the player's step the cars' states its wakes come from are at
/// the latest (0.4 s): long enough for them to have come by the time the game drives that
/// step (the way there and back, the inputs' margin and a frame or two: a way of up to
/// about 300 ms there and back); a state that comes later costs one correction. The car
/// in front is carried on straight from it, so the lag only shows where it brakes, turns
/// or speeds up meanwhile (half a metre braking hard).
pub const DELAY: u32 = 48;
/// How many steps more a car's state may be old and still give a wake (a lost datagram
/// or two; near cars' states come every 4 steps).
pub const STALE: u32 = 30;
/// States are kept this many steps after the newest kept (a correction drives steps up to
/// `predict::MOST_REPLAYED` back again), at most `MOST` a car.
const MEMORY: u32 = 360;
const MOST: usize = 128;

/// A car as its wake goes, from one of its states as sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wake {
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub hull: Obb,
}

/// The cars' states kept for one player's wakes, by the player's step they're as of: a
/// state of a car that leaves no wake (`CarState::wake`) kept as none.
#[derive(Default, Debug)]
pub struct Wakes {
    /// By car (in order of their numbers, so both sides meet them in the same order:
    /// several wakes multiply), the states in the order they were sent.
    cars: BTreeMap<CarId, VecDeque<(u32, Option<Wake>)>>,
}

impl Wakes {
    /// Keeps `car`'s state `state` (as sent) as of the player's step `step`, with its box
    /// `hull` (none known: no wake).
    pub fn keep(&mut self, step: u32, car: CarId, state: &CarState, hull: Option<Obb>) {
        let wake = hull.filter(|_| state.wake).map(|hull| Wake {
            position: state.position,
            rotation: state.rotation,
            velocity: state.velocity,
            hull,
        });
        let kept = self.cars.entry(car).or_default();
        kept.push_back((step, wake));
        while kept.len() > MOST
            || (kept.front()).is_some_and(|&(old, _)| steps_after(step, old) > MEMORY as i32)
        {
            kept.pop_front();
        }
    }

    /// Forgets the cars none of whose states is within `MEMORY` of step `step` (once a
    /// message is kept).
    pub fn forget(&mut self, step: u32) {
        self.cars.retain(|_, kept| {
            (kept.back()).is_some_and(|&(last, _)| steps_after(step, last).abs() <= MEMORY as i32)
        });
    }

    /// The wakes the player's car meets in its step `step` (not `own`'s): each car's
    /// state last kept `DELAY` to `DELAY + STALE` steps before, carried on straight to the
    /// step's start (the end of the step before).
    pub fn at(&self, step: u32, own: Option<CarId>) -> Vec<(RigidBody, Obb)> {
        let mut out = Vec::new();
        self.at_into(step, own, &mut out);
        out
    }

    /// `at` into `out`, in place of what was in it (its room kept).
    pub fn at_into(&self, step: u32, own: Option<CarId>, out: &mut Vec<(RigidBody, Obb)>) {
        out.clear();
        let window = DELAY as i32..(DELAY + STALE) as i32;
        let wakes = (self.cars.iter())
            .filter(|&(&car, _)| Some(car) != own)
            .filter_map(|(_, kept)| {
                let (back, wake) = (kept.iter().rev())
                    .map(|&(at, wake)| (steps_after(step, at), wake))
                    .find(|(back, _)| window.contains(back))?;
                let wake = wake?;
                let ahead = (back - 1) as f32 * STEP;
                let mut body = RigidBody::new(
                    wake.position + wake.velocity * ahead,
                    wake.rotation,
                    1.0,
                    Vec3::ONE,
                );
                body.velocity = wake.velocity;
                Some((body, wake.hull))
            });
        out.extend(wakes);
    }

    pub fn clear(&mut self) {
        self.cars.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(x: f32, wake: bool) -> CarState {
        CarState {
            time: 0.0,
            position: Vec3::new(x, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            velocity: Vec3::new(0.0, 0.0, -40.0),
            angular_velocity: Vec3::ZERO,
            motion: default(),
            ghost: false,
            scripted: false,
            wake,
            heli: None,
            rocket: None,
        }
    }

    #[test]
    fn a_wake_comes_from_the_state_delay_steps_before_carried_on() {
        let hull = crate::car::CarSetup::default().hull;
        let mut wakes = Wakes::default();
        for step in (0..200).step_by(4) {
            wakes.keep(step, 7, &state(step as f32, true), Some(hull));
        }
        // Step 100: the state of step 52 (the last at least `DELAY` before), carried on
        // to the end of step 99.
        let at = wakes.at(100, None);
        assert_eq!(at.len(), 1);
        let ahead = 47.0 * STEP;
        assert_eq!(at[0].0.position, Vec3::new(52.0, 0.0, -40.0 * ahead));
        // Not our own; none once the states are too old; none from a car with no wake.
        assert!(wakes.at(100, Some(7)).is_empty());
        assert!(wakes.at(200 + DELAY + STALE + 4, None).is_empty());
        wakes.keep(204, 8, &state(0.0, false), Some(hull));
        assert_eq!(wakes.at(204 + DELAY, None).len(), 1);
    }
}
