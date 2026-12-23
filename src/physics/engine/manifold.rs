//! The exhaust's way from the ports to the end of the manifold (the turbine's inlet, or a
//! header's collector): the gas gives heat to the manifold's walls, and they to the
//! engine bay.
//!
//! A heat exchanger of the gas against the bay's air, two conductances in series: the gas
//! to the walls, by forced convection in the primaries (Dittus–Boelter, the coefficient
//! going as the mass flux to the 0.8, raised for the flow's pulses), and the walls to the
//! bay, by radiation and convection at a coefficient of its own. The gas leaves at
//! `air + (port − air)·exp(−UA/(ṁ·c))`: at full load the walls lose little against all
//! that flow, idling and at light load the trickle of gas loses most of its heat. That is
//! the steady state: `collector_temperature`.
//!
//! The metal (the manifold and the turbine's housing, one lump: `metal_heat`) holds heat:
//! it follows the gas through the gas's own conductance to it, so the more flows the
//! quicker (`step_metal`), steady at the gas's temperature. A step's spike (a gear
//! change's) barely reaches it, and on the fuel cut it cools over seconds as the air
//! pumped through carries its heat away. The gas itself is taken as steady: what the
//! metal gives back to it or takes off a burst is left out (Claude's choice: with the
//! metal lagging up to a minute behind a pull, that cut the turbine's drive and its spool
//! far more than a warm engine shows).
//!
//! The manifold's size is its hardware's: as many primaries as cylinders, of
//! `PRIMARY_BORE` times the bore, gathered into `Manifold::branches` collectors that
//! share the flow alike. Tubes are as long as `Manifold::primary_length`; a cast
//! manifold's runners are short stubs into its log (`CAST_RUNNER`: its primary length is
//! acoustic, to where its waves turn), and its rough walls take the heat a little more
//! readily (`CAST_ROUGHNESS`).

use super::hardware::{EngineHardware, Made};
use crate::maths;

/// Specific heat of the exhaust gas (J/(kg·K)).
const GAS_HEAT: f32 = 1150.0;
/// A primary's inner diameter as a share of the bore (a 86 mm bore's 36 mm primaries).
const PRIMARY_BORE: f32 = 0.42;
/// A cast manifold's runners' length to its log (m), and its wall area over theirs (the
/// ports' flanges, the log, the turbine housing's inlet); a tubular one's walls are its
/// tubes'.
const CAST_RUNNER: f32 = 0.2;
const CAST_WALL: f32 = 2.0;
/// Gas to wall: Dittus–Boelter for exhaust gas at about 900 K (thermal conductivity
/// 0.06 W/(m·K), viscosity 4e-5 Pa·s, Prandtl number 0.7), `h = 3.95·G^0.8·D^-0.2`
/// (W/(m²·K), G the mass flux in kg/(m²·s), D in m), times `PULSES` for the
/// blowdown's pulses scouring the walls.
const DITTUS_BOELTER: f32 = 3.95;
const PULSES: f32 = 2.5;
/// How much more readily a cast manifold's rough walls take heat than a tube's.
const CAST_ROUGHNESS: f32 = 1.2;
/// Wall to the bay, radiation and convection together (W/(m²·K)).
const OUTSIDE: f32 = 160.0;
/// Below this flow (kg/s) the gas is as good as still: it leaves at the bay's air.
const STILL: f32 = 1e-6;
/// The metal's heat per square metre of the primaries' walls (J/(m²·K)): a cast
/// manifold's 5 mm of iron, a tubular one's 1.5 mm of steel (at 500 J/(kg·K)).
const CAST_METAL: f32 = 0.005 * 7200.0 * 500.0;
const TUBE_METAL: f32 = 0.0015 * 8000.0 * 500.0;
/// A turbine housing's heat (J/K: about 4 kg of cast iron).
const HOUSING_HEAT: f32 = 4.0 * 500.0;
/// The metal's own loss to the bay by natural convection and radiation, flowing or not
/// (W/(m²·K)): what cools it once the engine is off.
const STILL_LOSS: f32 = 15.0;
/// The metal's temperature a car comes with (K): warm, as after idling a while.
pub const WARM_METAL: f32 = 673.0;

/// The manifold's walls: their area (m², all its primaries', or their stand-in for a cast
/// manifold), a primary's bore (m) and section (m²), primaries per branch, branches and
/// how readily the walls take heat.
struct Walls {
    area: f32,
    bore: f32,
    section: f32,
    primaries: f32,
    branches: f32,
    rough: f32,
    made: Made,
}

fn walls(hardware: &EngineHardware) -> Walls {
    let manifold = &hardware.exhaust.manifold;
    let branches = manifold.branches.max(1) as f32;
    let primaries = hardware.cylinders as f32 / branches;
    let bore = PRIMARY_BORE * hardware.bore;
    let section = std::f32::consts::PI / 4.0 * bore * bore;
    let (length, rough) = match manifold.made {
        Made::Tubes => (manifold.primary_length, 1.0),
        Made::Cast | Made::CastPaired => (CAST_WALL * CAST_RUNNER, CAST_ROUGHNESS),
    };
    Walls {
        area: branches * primaries * std::f32::consts::PI * bore * length,
        bore,
        section,
        primaries,
        branches,
        rough,
        made: manifold.made,
    }
}

/// The gas's conductance to the walls (W/K, all the branches') with `flow` (kg/s).
fn inside(walls: &Walls, flow: f32) -> f32 {
    // The mean mass flux through a primary (only one cylinder blows down into a branch
    // at a time, so the flow goes by turns through each).
    let flux = flow / walls.branches / walls.primaries / walls.section;
    walls.rough * PULSES * DITTUS_BOELTER * maths::powf(flux, 0.8) / maths::powf(walls.bore, 0.2)
        * walls.area
}

/// How much of its difference from the metal `flow` (kg/s) of gas gives up to it.
fn taken(walls: &Walls, flow: f32) -> f32 {
    if flow < STILL {
        return 0.0;
    }
    1.0 - maths::exp(-inside(walls, flow) / (flow * GAS_HEAT))
}

/// The temperature (K) of `flow` (kg/s, all the cylinders') of gas leaving the ports at
/// `port` (K) when it reaches the end of `hardware`'s manifold, the bay at `air` (K).
pub fn collector_temperature(hardware: &EngineHardware, flow: f32, port: f32, air: f32) -> f32 {
    if flow < STILL {
        return air;
    }
    if hardware.exhaust.manifold.open() {
        return port;
    }
    let walls = walls(hardware);
    let outside = OUTSIDE * walls.area;
    let conductance = 1.0 / (1.0 / inside(&walls, flow) + 1.0 / outside);
    let transfer = conductance / (flow * GAS_HEAT);
    air + (port - air) * maths::exp(-transfer)
}

/// The metal's heat (J/K): the manifold's walls and the turbines' housings.
pub fn metal_heat(hardware: &EngineHardware) -> f32 {
    let walls = walls(hardware);
    let per_area = match walls.made {
        Made::Tubes => TUBE_METAL,
        Made::Cast | Made::CastPaired => CAST_METAL,
    };
    let housings = if hardware.turbo.is_some() {
        hardware.turbo_count()
    } else {
        0.0
    };
    walls.area * per_area + housings * HOUSING_HEAT
}

/// The metal at `metal` (K) after `dt` (s) of `flow` (kg/s) of gas whose steady
/// temperature is `collector` (K; the bay's air without flow): it follows that through
/// what the gas gives it and its own small loss, the quicker the more flows.
pub fn step_metal(
    hardware: &EngineHardware,
    flow: f32,
    collector: f32,
    metal: f32,
    dt: f32,
) -> f32 {
    // (Without a manifold there's no metal.)
    if hardware.exhaust.manifold.open() {
        return metal;
    }
    let walls = walls(hardware);
    let conductance = flow.max(0.0) * GAS_HEAT * taken(&walls, flow) + STILL_LOSS * walls.area;
    let rate = conductance / metal_heat(hardware);
    collector + (metal - collector) * maths::exp(-rate * dt)
}

/// How much of the heat blown into the bay out of open ports stays there, what the bay takes to warm
/// up (J/K), how much air goes through it standing (its fan's) and more for every m/s driven (kg/s),
/// and the most it warms (K).
const BAY_KEEPS: f32 = 0.2;
const BAY_HEAT: f32 = 10e3;
const BAY_AIR: f32 = 0.3;
const BAY_DRIVEN: f32 = 0.07;
const BAY_MOST: f32 = 150.0;
/// Heat capacity of air (J/(kg·K)).
const AIR_HEAT: f32 = 1005.0;

/// How much warmer than usual (K) the engine bay is after `dt` (s) from `bay`, with `flow` (kg/s) of
/// gas at `gas` (K) blown into it out of ports without a manifold, the car at `airspeed` (m/s) in air
/// at `air` (K). None with a manifold.
pub fn step_bay(
    hardware: &EngineHardware,
    (flow, gas): (f32, f32),
    (air, airspeed): (f32, f32),
    bay: f32,
    dt: f32,
) -> f32 {
    if !hardware.exhaust.manifold.open() {
        return 0.0;
    }
    let heat = BAY_KEEPS * flow.max(0.0) * GAS_HEAT * (gas - air).max(0.0);
    let through = (BAY_AIR + BAY_DRIVEN * airspeed.abs()) * AIR_HEAT;
    let warmed = (bay + dt / BAY_HEAT * heat) / (1.0 + dt / BAY_HEAT * through);
    warmed.clamp(0.0, BAY_MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gas_loses_more_of_its_heat_the_less_of_it_flows() {
        let hardware = EngineHardware::turbo();
        let (port, air) = (1300.0, 300.0);
        let kept = |flow| (collector_temperature(&hardware, flow, port, air) - air) / (port - air);
        let (idle, light, full) = (kept(0.003), kept(0.02), kept(0.15));
        assert!(
            idle < light && light < full && full < 1.0,
            "{idle} {light} {full}"
        );
        assert!(full > 0.85, "{full}");
        assert_eq!(collector_temperature(&hardware, 0.0, port, air), air);
    }

    /// The metal follows the gas within a minute at full flow, over many minutes idling or
    /// stopped; a step's spike barely reaches it.
    #[test]
    fn the_metal_follows_the_gas_the_quicker_the_more_flows() {
        let hardware = EngineHardware::turbo();
        let time = |flow: f32| {
            let mut metal = 500.0;
            let mut t = 0.0;
            while metal < 500.0 + (1200.0 - 500.0) * (1.0 - maths::exp(-1.0)) {
                metal = step_metal(&hardware, flow, 1200.0, metal, 0.1);
                t += 0.1;
            }
            t
        };
        let (full, idle) = (time(0.15), time(0.005));
        assert!(
            (10.0..120.0).contains(&full) && idle > 3.0 * full,
            "{full} s, {idle} s"
        );
        let spiked = step_metal(&hardware, 0.15, 1700.0, 1200.0, 1.0 / 120.0);
        assert!(spiked < 1201.0, "{spiked}");
    }
}
