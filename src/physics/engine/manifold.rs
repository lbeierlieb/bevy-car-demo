//! The exhaust's way from the ports to the end of the manifold (the turbine's inlet, or a
//! header's collector): the gas gives heat to the manifold's walls, and they to the
//! engine bay.
//!
//! A heat exchanger of the gas against the bay's air, two conductances in series: the gas
//! to the walls, by forced convection in the primaries (Dittus–Boelter, the coefficient
//! going as the mass flux to the 0.8, raised for the flow's pulses), and the walls to the
//! bay, by radiation and convection at a coefficient of its own. The gas leaves at
//! `air + (port − air)·exp(−UA/(ṁ·c))`: at full load the walls lose little against all
//! that flow, idling and at light load the trickle of gas loses most of its heat. The
//! walls' metal holds no heat of its own here (steady state).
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

/// The temperature (K) of `flow` (kg/s, all the cylinders') of gas leaving the ports at
/// `port` (K) when it reaches the end of `hardware`'s manifold, the bay at `air` (K).
pub fn collector_temperature(hardware: &EngineHardware, flow: f32, port: f32, air: f32) -> f32 {
    let manifold = &hardware.exhaust.manifold;
    let branches = manifold.branches.max(1) as f32;
    let per_branch = flow / branches;
    if per_branch < STILL {
        return air;
    }
    let primaries = hardware.cylinders as f32 / branches;
    let bore = PRIMARY_BORE * hardware.bore;
    let section = std::f32::consts::PI / 4.0 * bore * bore;
    let (length, rough) = match manifold.made {
        Made::Tubes => (manifold.primary_length, 1.0),
        Made::Cast | Made::CastPaired => (CAST_WALL * CAST_RUNNER, CAST_ROUGHNESS),
    };
    let area = primaries * std::f32::consts::PI * bore * length;
    // The mean mass flux through a primary (only one cylinder blows down into a branch
    // at a time, so the flow goes by turns through each).
    let flux = per_branch / primaries / section;
    let inside =
        rough * PULSES * DITTUS_BOELTER * maths::powf(flux, 0.8) / maths::powf(bore, 0.2) * area;
    let outside = OUTSIDE * area;
    let conductance = 1.0 / (1.0 / inside + 1.0 / outside);
    let transfer = conductance / (per_branch * GAS_HEAT);
    air + (port - air) * maths::exp(-transfer)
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
}
