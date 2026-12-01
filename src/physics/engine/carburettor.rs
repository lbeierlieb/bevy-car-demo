//! A carburettor and distributor: what fed and fired engines before injection and engine
//! computers. The fuel follows the air through the venturis (jets set how much), richer
//! where the power valve opens at full load and on the idle circuit; the spark is the
//! distributor's: an initial advance, a mechanical curve its weights swing out with the
//! revs, and vacuum advance at part load. No maps, no closed loop, no knock control: the
//! jets and the advance are set by hand at a dyno (they're the part's knobs).

use std::f32::consts::PI;

/// The main jets' size the factory fits (a jet number), and how much more fuel each
/// number up passes (a share of the factory's).
pub const FACTORY_JETS: f32 = 54.0;
const PER_JET: f32 = 0.025;
/// Mixture (λ) on the main circuit cruising, with the power valve open at full load, and
/// on the idle circuit (with the factory's jets).
const CRUISE: f32 = 0.95;
const POWER: f32 = 0.86;
const IDLE: f32 = 0.92;
/// The power valve opens as the manifold's vacuum falls: from this pressure to the next
/// (Pa).
const POWER_VALVE: (f32, f32) = (65e3, 78e3);
/// The idle circuit feeds with the throttle nearly shut below this opening, and fades out
/// up to `IDLE_RPM`.
const IDLE_THROTTLE: f32 = 0.05;
const IDLE_RPM: f32 = 1500.0;
/// Opening off idle, the idle circuit fades before the main one draws: a lean spot this
/// much leaner, at about `OFF_IDLE` throttle (the coarseness of a carburettor).
const LEAN_SPOT: f32 = 0.03;
const OFF_IDLE: f32 = 0.1;
/// The venturis' signal rises faster than the air at high flow: this much richer at full
/// load from `RICH_FROM` to `RICH_TO` rpm.
const HIGH_FLOW: f32 = 0.02;
const RICH_FROM: f32 = 4000.0;
const RICH_TO: f32 = 6000.0;
/// The distributor's weights start to swing out at this speed (rpm).
const WEIGHTS_FROM: f32 = 1000.0;
/// Vacuum advance at part load (crank degrees, ported: none with the throttle shut), all
/// in below the first pressure, none above the second (Pa).
const VACUUM_ADVANCE: f32 = 12.0;
const VACUUM: (f32, f32) = (50e3, 80e3);
const PORTED: f32 = 0.03;
/// The four-barrel's flow at full load, as an effective orifice (m²): about 480 cfm at a
/// 1.5 inHg drop, which the F47 at 4800 rpm pulls through it with about 2.5 kPa.
const FLOW_AREA: f32 = 2.46e-3;

/// How a carburettor and distributor are set: the main jets (a jet number), and the spark
/// (crank degrees before top dead centre) at idle, what the weights add, and the speed
/// they're all in by (rpm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carburettor {
    pub jets: f32,
    pub initial: f32,
    pub mechanical: f32,
    pub all_in: f32,
}

impl Carburettor {
    /// As the factory sets it.
    pub const FACTORY: Self = Self {
        jets: FACTORY_JETS,
        initial: 8.0,
        mechanical: 20.0,
        all_in: 4000.0,
    };
    /// The ranges of the settings (the part's knobs): jets, initial advance, mechanical
    /// advance, all in by.
    pub const RANGES: [(f32, f32); 4] = [(46.0, 62.0), (0.0, 16.0), (10.0, 30.0), (2000.0, 4500.0)];

    /// The settings as the part's knob values, in `RANGES`' order.
    pub fn knobs(self) -> [f32; 4] {
        [self.jets, self.initial, self.mechanical, self.all_in]
    }

    pub fn from_knobs(knobs: [f32; 4]) -> Self {
        let [jets, initial, mechanical, all_in] = knobs;
        Self {
            jets,
            initial,
            mechanical,
            all_in,
        }
    }

    /// Every setting is within its range.
    pub fn fine(&self) -> bool {
        (self.knobs().iter().zip(Self::RANGES))
            .all(|(&value, (low, high))| value.is_finite() && (low..=high).contains(&value))
    }

    /// The mixture (λ) it gives at `rpm` with the manifold at `map` (Pa) and the throttle
    /// at `throttle` (0..1).
    pub fn mixture(&self, rpm: f32, map: f32, throttle: f32) -> f32 {
        let open = ((map - POWER_VALVE.0) / (POWER_VALVE.1 - POWER_VALVE.0)).clamp(0.0, 1.0);
        let main = CRUISE + (POWER - CRUISE) * open;
        let idling = (1.0 - throttle / IDLE_THROTTLE).clamp(0.0, 1.0)
            * (1.0 - rpm / IDLE_RPM).clamp(0.0, 1.0);
        let lean = LEAN_SPOT * (1.0 - ((throttle - OFF_IDLE) / OFF_IDLE).abs()).max(0.0);
        let high = HIGH_FLOW * open * ((rpm - RICH_FROM) / (RICH_TO - RICH_FROM)).clamp(0.0, 1.0);
        let lambda = main + (IDLE - main) * idling + lean - high;
        lambda / (1.0 + PER_JET * (self.jets - FACTORY_JETS))
    }

    /// The spark advance (crank degrees before top dead centre) at `rpm` with the manifold
    /// at `map` (Pa) and the throttle at `throttle`.
    pub fn advance(&self, rpm: f32, map: f32, throttle: f32) -> f32 {
        let swing = (rpm - WEIGHTS_FROM) / (self.all_in - WEIGHTS_FROM).max(1.0);
        let mechanical = self.mechanical * swing.clamp(0.0, 1.0);
        let vacuum = if throttle > PORTED {
            VACUUM_ADVANCE * ((VACUUM.1 - map) / (VACUUM.1 - VACUUM.0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.initial + mechanical + vacuum
    }

    /// The throttle diameter (m) that flows as the venturis do (an engine's intake with a
    /// carburettor on it).
    pub fn throttle_diameter() -> f32 {
        (4.0 * FLOW_AREA / (PI * super::THROTTLE_DISCHARGE)).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rich at full load and at idle, near λ 0.95 cruising, a little lean off idle; bigger
    /// jets richer, 2.5 % more fuel a number.
    #[test]
    fn the_mixture_follows_the_circuits() {
        let carb = Carburettor::FACTORY;
        let full = carb.mixture(3000.0, 97e3, 1.0);
        let cruise = carb.mixture(2500.0, 50e3, 0.25);
        let idle = carb.mixture(800.0, 35e3, 0.0);
        let off_idle = carb.mixture(1800.0, 45e3, 0.1);
        assert!((0.84..0.88).contains(&full), "{full}");
        assert!((0.93..0.97).contains(&cruise), "{cruise}");
        assert!((0.9..0.94).contains(&idle), "{idle}");
        assert!(off_idle > cruise, "{off_idle} {cruise}");
        assert!(carb.mixture(5500.0, 97e3, 1.0) < full);
        let bigger = Carburettor { jets: 58.0, ..carb };
        let ratio = full / bigger.mixture(3000.0, 97e3, 1.0);
        assert!((ratio - 1.1).abs() < 1e-4, "{ratio}");
    }

    /// The initial advance at idle, the weights' curve up to its all-in speed, vacuum
    /// advance only at part load with the throttle open.
    #[test]
    fn the_distributor_advances_with_revs_and_vacuum() {
        let carb = Carburettor::FACTORY;
        assert_eq!(carb.advance(800.0, 35e3, 0.0), 8.0);
        assert_eq!(carb.advance(4000.0, 97e3, 1.0), 28.0);
        assert_eq!(carb.advance(5000.0, 97e3, 1.0), 28.0);
        let half = carb.advance(2500.0, 97e3, 1.0);
        assert!((half - 18.0).abs() < 1e-3, "{half}");
        assert_eq!(carb.advance(4000.0, 40e3, 0.2), 40.0);
        assert!(Carburettor::FACTORY.fine());
        assert!(!Carburettor { jets: 70.0, ..carb }.fine());
    }
}
