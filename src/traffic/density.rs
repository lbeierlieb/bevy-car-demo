//! How busy each road is: the cars per km a road wants by its kind (`Busy`, from its
//! class; user's decision: the bigger the road, the busier, the motorway most, village
//! streets least) and the lanes driven its way, times the day's level by the server's
//! clock (`level`: the night quiet, rush hours in the morning and the evening, the main
//! roads' the most; user's decision). `populate` keeps the cars round each player near
//! what the roads round them want, so a lone country road gets its own share and a
//! village's many streets few.

use super::*;
use crate::maths;
use crate::terrain::RoadClass;

/// How busy a kind of road is (`Edge::class`, and whether it's a carriageway).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Busy {
    /// The motorway's carriageways.
    Motorway,
    /// Its slip roads (and a trunk road's: links are their road's class).
    Ramp,
    /// Trunk and primary roads.
    Primary,
    Secondary,
    Tertiary,
    Unclassified,
    Residential,
    /// Living streets, service roads, tracks: no car appears on them (they're for getting
    /// to a house or a car park, not through).
    Quiet,
}

impl Busy {
    pub(super) const ALL: [Busy; 8] = [
        Busy::Motorway,
        Busy::Ramp,
        Busy::Primary,
        Busy::Secondary,
        Busy::Tertiary,
        Busy::Unclassified,
        Busy::Residential,
        Busy::Quiet,
    ];

    pub(super) fn of(edge: &network::Edge) -> Self {
        match edge.class {
            _ if edge.carriageway => Busy::Motorway,
            RoadClass::Motorway => Busy::Ramp,
            RoadClass::Trunk | RoadClass::Primary => Busy::Primary,
            RoadClass::Secondary => Busy::Secondary,
            RoadClass::Tertiary => Busy::Tertiary,
            RoadClass::Unclassified => Busy::Unclassified,
            RoadClass::Residential => Busy::Residential,
            _ => Busy::Quiet,
        }
    }

    /// Cars per km and lane driven, at the day's level (`level` 1).
    pub(super) fn per_km(self) -> f32 {
        DENSITY[self as usize]
    }

    /// How much of the rush hours' extra this kind of road gets (the commute is on the
    /// main roads).
    fn rush(self) -> f32 {
        RUSH_SHARE[self as usize]
    }
}

/// The day's level of traffic at `hour` (0 up to 24) on `busy` roads: `DAY_LEVELS`
/// between its points, plus the rush hours' (`RUSH`) by the road's share of them.
pub(super) fn level(hour: f64, busy: Busy) -> f32 {
    let hour = hour.rem_euclid(24.0) as f32;
    let i = DAY_LEVELS
        .partition_point(|&(h, _)| h <= hour)
        .clamp(1, DAY_LEVELS.len() - 1);
    let ((h0, l0), (h1, l1)) = (DAY_LEVELS[i - 1], DAY_LEVELS[i]);
    let day = l0 + (l1 - l0) * (hour - h0) / (h1 - h0);
    let rush: f32 = (RUSH.iter())
        .map(|&(peak, width, height)| {
            // Round the clock: the nearest way to the peak.
            let d = (hour - peak + 12.0).rem_euclid(24.0) - 12.0;
            height * maths::exp(-0.5 * maths::powi(d / width, 2))
        })
        .sum();
    day + rush * busy.rush()
}
