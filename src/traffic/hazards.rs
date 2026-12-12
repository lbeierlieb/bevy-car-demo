//! Hazard lights at the tail of a slowdown on the motorway (German drivers warn those
//! behind so; an assumption, as the numbers): a driver on a carriageway going faster
//! than `FROM` that has to brake harder than its temperament's comfortable braking for
//! a car ahead in its lane going slower than `SLOW` (a queue, a crawling car; not one
//! merging or moving over in front of it) switches them on, and off once it's no longer
//! braking nor closing on the car ahead (`CLOSING`) for `HOLD`, but not before `LEAST`.
//! Off a carriageway they go off at once. Lorries never go fast enough. Each game
//! blinks them itself, as any indicator (`Lamps::indicators`: both are the hazards).
//! Test: `a_driver_braking_hard_on_the_motorway_warns_with_its_hazards`; the busy
//! motorway runs (`MotorwayRun::check`) hold them to motorway speed and short.

use super::*;

/// Faster than this a driver warns those behind when it must brake hard (m/s).
const FROM: f32 = 100.0 / 3.6;
/// For a car ahead going slower than this (m/s): cars that just merged come in faster.
const SLOW: f32 = 60.0 / 3.6;
/// Braking less than this (m/s²) for this long, and no more than this faster than the
/// car ahead (m/s), it's settled, and the hazards go off; they stay on at least this long
/// (s). (Seeing the slowdown far off, a driver came up to it braking gently and switched
/// them off still going 15 km/h faster.)
const SETTLED: f32 = 1.0;
const CLOSING: f32 = 2.0;
const HOLD: f32 = 2.0;
const LEAST: f32 = 3.0;

/// A driver's hazard lights.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hazards {
    /// On, for how long (s), and how long it's been settled (s).
    on: Option<(f32, f32)>,
}

impl Hazards {
    pub(super) fn on(&self) -> bool {
        self.on.is_some()
    }

    /// A step of `dt`: on a carriageway (`carriageway`), going `v` with `temper`, wanting
    /// `wanted` (m/s², the intelligent driver model's, less than 0 braking) behind a car
    /// going `ahead` (m/s), if any.
    pub(super) fn step(
        &mut self,
        carriageway: bool,
        (v, wanted): (f32, f32),
        ahead: Option<f32>,
        temper: &Temperament,
        dt: f32,
    ) {
        if !carriageway {
            self.on = None;
            return;
        }
        match self.on.as_mut() {
            None => {
                let hard = -wanted > temper.braking;
                if v > FROM && hard && ahead.is_some_and(|speed| speed < SLOW) {
                    self.on = Some((0.0, 0.0));
                }
            }
            Some((lit, settled)) => {
                *lit += dt;
                *settled = if wanted > -SETTLED && ahead.is_none_or(|speed| v < speed + CLOSING) {
                    *settled + dt
                } else {
                    0.0
                };
                if *lit > LEAST && *settled > HOLD {
                    self.on = None;
                }
            }
        }
    }
}
