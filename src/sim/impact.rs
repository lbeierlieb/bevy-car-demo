//! A hard crash switches the engine off (user's decision): the driver starts it again by
//! the ignition. Part of the car's step wherever it's driven, so the player's game
//! predicts it and the server decides it.
//!
//! What counts is how much the crash changes the car's velocity (its centre of mass's),
//! by its body against houses, trees, barriers, the ground and other cars, never by its
//! wheels: added up over `SPAN` or so, so a crash that takes several steps is one, and
//! scraping along a wall or lying on the roof doesn't add up to one.
//!
//! Against something else that moves (a car, traffic, a train), only the share that comes
//! of the car's own driving into it counts (`own_share`): a car that is rammed keeps its
//! engine (user's decision).

use bevy::prelude::*;

use super::STEP;
use crate::car::Car;
use crate::physics::collision::Contact;
use crate::physics::rigid_body::RigidBody;

/// What a crash takes off the car's velocity (m/s) for its engine to go off.
pub const LOST: f32 = 7.0;
/// How long what a contact changed counts on (s, the time constant).
const SPAN: f32 = 0.1;
/// Less than this left (m/s) is nothing.
const LEAST: f32 = 1e-3;

/// What the car's contacts have done to it lately.
#[derive(Debug, Clone, Copy, Default)]
pub struct Impact {
    /// The change of its velocity by contacts, fading over `SPAN` (m/s).
    gathered: Vec3,
    /// A crash switched the engine off, and it hasn't run since.
    pub cut: bool,
    /// Nobody's at the wheel in this step (a shop's scene, carried by a helicopter or a
    /// rocket): nothing counts. Each step's input says so (`Car::drive`): not in the
    /// snapshot.
    pub away: bool,
}

crate::snapshot::snapshot!(Impact { gathered, cut });

impl Impact {
    /// What's kept through the car being put elsewhere or rebuilt round the same engine:
    /// why that's off.
    pub fn kept(&self) -> Self {
        Self {
            cut: self.cut,
            ..default()
        }
    }

    /// A step's end: what was gathered fades, and an engine running again has no crash to
    /// answer for.
    fn fade(&mut self, running: bool) {
        self.gathered *= 1.0 - STEP / SPAN;
        if self.gathered.length_squared() < LEAST * LEAST {
            self.gathered = Vec3::ZERO;
        }
        self.cut &= !running;
    }
}

/// The share of a contact between `body` and `other` (its normal out of `other` into
/// `body`) that comes of `body` driving into `other`: of the speed they close at where they
/// touch, along the normal, as both moved before the contact pushed them, what `body`
/// brings. 1 into something standing or driving off (hitting it from behind), 0 for the
/// one hit (standing, driving off, or crossing in front), and head-on each its own part.
/// The other's the rest, whoever works it out: `own_share(other, body, …)` with the normal
/// turned round.
pub fn own_share(body: &RigidBody, other: &RigidBody, contact: &Contact) -> f32 {
    let own = (-body.velocity_at(contact.point).dot(contact.normal)).max(0.0);
    let others = (other.velocity_at(contact.point).dot(contact.normal)).max(0.0);
    if own > 0.0 { own / (own + others) } else { 0.0 }
}

/// How fast `body` moves, as contacts change it.
pub fn motion(body: &RigidBody) -> Vec3 {
    body.velocity_at(body.center_of_mass())
}

impl Car {
    /// Its step's end, contacts having changed its velocity by `change`.
    pub(super) fn step_impact(&mut self, change: Vec3) {
        self.impact.fade(self.drivetrain.running);
        self.struck(change);
    }

    /// Contacts changed its velocity by `change`: once they make a hard crash, a running
    /// engine goes off as by the ignition button (still held, it doesn't crank until let
    /// go). Not while the car is held at a start or nobody's at the wheel.
    pub(crate) fn struck(&mut self, change: Vec3) {
        if self.impact.away || self.hold > 0.0 {
            self.impact.gathered = Vec3::ZERO;
            return;
        }
        self.impact.gathered += change;
        if self.drivetrain.running && self.impact.gathered.length_squared() > LOST * LOST {
            self.drivetrain.switch_off();
            self.switching_off = true;
            self.impact.cut = true;
        }
    }
}

#[cfg(test)]
mod tests;
