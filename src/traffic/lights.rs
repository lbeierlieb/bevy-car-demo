//! Traffic lights at the network's junctions (a pure function of the map and the server's
//! clock, so the server's traffic and every game's drawing agree without sending anything).
//!
//! A junction is signalled where the map has traffic signals (`Terrain::signals`:
//! `highway=traffic_signals` or `crossing=traffic_signals` nodes) on one of its legs in,
//! within `REACH` of its end (or at its node), and its legs in make two phases or more.
//! The legs in are grouped into phases: each with the one most nearly opposite it (within
//! `OPPOSITE`), the rest one each, taking turns in a fixed cycle: green (`GREEN_MAIN` for
//! a phase with a leg of the junction's best class, else `GREEN_SIDE`), amber (`AMBER`),
//! then all red (`ALL_RED`) before the next phase's green, which shows red and amber for
//! the last `RED_AMBER` of it (German lights). Where in its cycle a junction is comes from
//! the clock and a hash of the junction (`Lights::offset`): the server's clock on the
//! server (`net::stamp`), `Connection::server_time` in a game.
//!
//! Drivers stop at the line on red and red and amber, and on amber where they can stop
//! with `AMBER_BRAKING` (`traffic/mod.rs`' `may_go`); on green the junction's conflicts
//! count only between legs of the same phase (turning left gives way to oncoming), and
//! anyone still going through from another phase is let through first. Signals the
//! junctions don't use (a crossing's for people on foot: there are none, user's decision)
//! always show green.

use bevy::prelude::*;

use super::junctions::Entrance;
use super::network::{Leg, Network};
use crate::terrain::{Signals, Terrain};

/// Signals on a leg in this near its end make the junction signalled (m, along the road).
pub const REACH: f32 = 30.0;
/// Legs in coming from within this of opposite ways share a phase (rad).
const OPPOSITE: f32 = 35.0 * std::f32::consts::PI / 180.0;
/// Green for a phase with a leg of the junction's best class, and for the others (s).
pub const GREEN_MAIN: f32 = 20.0;
pub const GREEN_SIDE: f32 = 15.0;
/// Amber after green, all red before the next phase's green, red and amber before green
/// (the end of the all red) (s).
pub const AMBER: f32 = 3.0;
pub const ALL_RED: f32 = 2.0;
pub const RED_AMBER: f32 = 1.0;
/// On amber a driver stops if it can with this (m/s²; the comfortable braking if harder):
/// one that can't is past the line before red at its speed up to 2 × `AMBER` × this
/// (75 km/h).
pub const AMBER_BRAKING: f32 = 3.5;

/// What a leg's light shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Red,
    RedAmber,
    Green,
    Amber,
}

impl Light {
    /// Whether its red, amber and green lamps are lit.
    pub fn lamps(self) -> [bool; 3] {
        match self {
            Light::Red => [true, false, false],
            Light::RedAmber => [true, true, false],
            Light::Green => [false, false, true],
            Light::Amber => [false, true, false],
        }
    }
}

/// A signalled junction's lights.
#[derive(Clone, Debug)]
pub struct Lights {
    /// Each leg in's phase (by `Junction::entrances`).
    pub phase: Vec<usize>,
    /// Each phase's green (s).
    pub greens: Vec<f32>,
    /// Where in its cycle the junction is at the clock's 0 (s).
    pub offset: f32,
}

impl Lights {
    /// The lights of junction `j` with legs in `entrances`, if it's signalled.
    pub fn of(
        network: &Network,
        terrain: &Terrain,
        j: u32,
        entrances: &[Entrance],
    ) -> Option<Self> {
        if entrances.len() < 2 || !entrances.iter().any(|e| signalled(network, terrain, e.leg)) {
            return None;
        }
        let mut phase = vec![usize::MAX; entrances.len()];
        let mut phases = 0;
        for k in 0..entrances.len() {
            if phase[k] != usize::MAX {
                continue;
            }
            phase[k] = phases;
            let heading = entrances[k].heading;
            let opposite = (k + 1..entrances.len())
                .filter(|&m| phase[m] == usize::MAX)
                .map(|m| (m, heading.angle_to(entrances[m].heading).abs()))
                .filter(|&(_, angle)| angle > std::f32::consts::PI - OPPOSITE)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((m, _)) = opposite {
                phase[m] = phases;
            }
            phases += 1;
        }
        if phases < 2 {
            return None;
        }
        let best = entrances.iter().map(|e| e.class).min()?;
        let greens: Vec<f32> = (0..phases)
            .map(|p| {
                let main =
                    (0..entrances.len()).any(|k| phase[k] == p && entrances[k].class == best);
                if main { GREEN_MAIN } else { GREEN_SIDE }
            })
            .collect();
        let mut lights = Lights {
            phase,
            greens,
            offset: 0.0,
        };
        // A junction's own place in its cycle (the same everywhere: a hash of its index).
        let hash = (u64::from(j) + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
        lights.offset = (hash as f32 / (1u64 << 24) as f32) * lights.cycle();
        Some(lights)
    }

    /// How long the whole cycle takes (s).
    pub fn cycle(&self) -> f32 {
        self.greens.iter().map(|g| g + AMBER + ALL_RED).sum()
    }

    /// What leg in `entrance`'s light shows at `time` (s on the server's clock).
    pub fn light(&self, entrance: usize, time: f64) -> Light {
        let cycle = self.cycle();
        let t = (time + f64::from(self.offset)).rem_euclid(f64::from(cycle)) as f32;
        let mine = self.phase[entrance];
        let start: f32 = self.greens[..mine]
            .iter()
            .map(|g| g + AMBER + ALL_RED)
            .sum();
        let into = (t - start).rem_euclid(cycle);
        let green = self.greens[mine];
        if into < green {
            Light::Green
        } else if into < green + AMBER {
            Light::Amber
        } else if into >= cycle - RED_AMBER {
            Light::RedAmber
        } else {
            Light::Red
        }
    }
}

/// Whether traffic signals are on `leg` within `REACH` of its end.
fn signalled(network: &Network, terrain: &Terrain, leg: Leg) -> bool {
    (terrain.signals.iter()).any(|s| near_end(network, s, leg))
}

/// Whether signals `s` are on `leg` within `REACH` of its end.
fn near_end(network: &Network, s: &Signals, leg: Leg) -> bool {
    let edge = &network.edges[leg.edge as usize];
    let end = edge.along[usize::from(leg.forward)];
    let (low, high) = (
        edge.along[0].min(edge.along[1]),
        edge.along[0].max(edge.along[1]),
    );
    s.road == edge.road as usize
        && s.along >= low - 0.5
        && s.along <= high + 0.5
        && (s.along - end).abs() <= REACH
}

/// Which of the map's traffic signals (`Terrain::signals`) are a signalled junction's (on
/// one of its legs in, `near_end`).
pub fn used(network: &Network, terrain: &Terrain) -> Vec<bool> {
    (terrain.signals.iter())
        .map(|s| {
            (network.junctions.list.iter())
                .filter(|j| j.lights.is_some())
                .any(|j| j.entrances.iter().any(|e| near_end(network, s, e.leg)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerach's signalled junctions: two phases or more each, taking turns: at any time at
    /// most one phase shows green or amber, every leg is green its phase's share of the
    /// cycle, red and amber comes only just before green.
    #[test]
    fn traffic_lights_take_turns() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let signalled: Vec<_> = (network.junctions.list.iter())
            .filter_map(|j| Some((j, j.lights.as_ref()?)))
            .collect();
        let used = used(&network, &terrain).iter().filter(|&&u| u).count();
        println!(
            "{} signalled junctions ({} legs in); {used} of {} signals used",
            signalled.len(),
            signalled
                .iter()
                .map(|(j, _)| j.entrances.len())
                .sum::<usize>(),
            terrain.signals.len()
        );
        assert!(signalled.len() >= 5);
        for (junction, lights) in &signalled {
            let phases = lights.greens.len();
            assert!(phases >= 2 && lights.phase.iter().all(|&p| p < phases));
            let entrances = junction.entrances.len();
            let mut green = vec![0usize; entrances];
            let step = 0.1;
            let steps = (lights.cycle() / step).round() as usize;
            for n in 0..steps {
                let t = 1000.0 + n as f64 * f64::from(step);
                let shown: Vec<Light> = (0..entrances).map(|k| lights.light(k, t)).collect();
                let going: std::collections::BTreeSet<usize> = (0..entrances)
                    .filter(|&k| matches!(shown[k], Light::Green | Light::Amber))
                    .map(|k| lights.phase[k])
                    .collect();
                assert!(going.len() <= 1, "{shown:?}");
                for k in 0..entrances {
                    green[k] += usize::from(shown[k] == Light::Green);
                    if shown[k] == Light::RedAmber {
                        let soon = lights.light(k, t + f64::from(RED_AMBER));
                        assert_eq!(soon, Light::Green, "red and amber before green");
                    }
                }
            }
            for k in 0..entrances {
                let share = green[k] as f32 * step;
                assert!(
                    (share - lights.greens[lights.phase[k]]).abs() < 0.3,
                    "{share}"
                );
            }
        }
    }
}
