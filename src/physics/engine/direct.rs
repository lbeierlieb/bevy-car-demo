//! Direct injection: injectors in the combustion chambers, fed by a high-pressure pump the
//! camshaft drives. It runs out of fuel in three ways: the high-pressure pump moves only so much a
//! turn (`HighPressurePump::delivers`; short of fuel, its rail's pressure falls), the injectors have
//! only the intake stroke and part of the compression stroke to inject in (`window`), and the pump
//! in the tank feeds it (`Engine::fed`).
//!
//! What's injected directly evaporates in the cylinder and takes its heat from the charge there
//! (`cooling`), not from the ports' walls: the cylinder breathes a little more (`breathing`) and
//! knocks later (`knock_shift`). Nothing of it is in the baked maps, which are a port-injected
//! engine's; sources in `NOTES-reference.md`, "Direct injection".

use super::hardware::Injectors;
use crate::physics::fuel::Blend;

/// The rail's pressure direct injectors' flows are rated at (bar): they flow with its root.
pub const RATED_AT: f32 = 100.0;
/// The rail pressures a tune can ask for (bar), and what one asks for that knows of no pump.
pub const RAIL_PRESSURES: std::ops::RangeInclusive<f32> = 50.0..=350.0;
pub const UNTOLD_RAIL: f32 = 200.0;
/// The direct injectors an ECU takes to be there that never saw any.
pub const UNTOLD_INJECTORS: Injectors = Injectors {
    flow: 900.0,
    dead: 0.3e-3,
};
/// How long an injector may inject a cycle (degrees of the crank): from the exhaust valves' closing
/// until there's just time left to evaporate and mix before the spark.
pub const WINDOW: f32 = 230.0;
/// What a high-pressure pump loses with the pressure: the share of its stroke a bar takes (the fuel
/// in it and its rail's valves give way), and what leaks past its plunger (l/h a bar).
const GIVES: f32 = 5e-4;
const LEAKS: f32 = 0.02;
/// What the tank's pump holds before the high-pressure pump (bar), and the least that one still draws
/// its fuel at without it boiling.
pub const FEED: f32 = 3.0;
pub const FEED_LEAST: f32 = 2.5;

/// The part of the cooling a charge would get if it alone evaporated the fuel that it really gets
/// (the walls the spray hits give the rest); heat capacities of air and of the fuel's vapour
/// (J/(kg·K)).
const REALISED: f32 = 0.7;
/// The same of what's injected into the ports: the air draws it off the walls and the valves.
const PORT_REALISED: f32 = 0.25;
const CP_AIR: f32 = 1005.0;
const CP_VAPOUR: f32 = 2200.0;
/// How much of the cooling comes in time to draw more air: the rest is once the intake valves are
/// shutting.
const IN_TIME: f32 = 0.6;
/// How far the knock limit moves (degrees of spark) for each kelvin the charge is cooled in the
/// cylinder: what the cooling was measured to be worth in octane numbers, at the degrees one is
/// worth here (`maps::knock_limit_shift`).
const OCTANE_PER_KELVIN: f32 = 0.36;
const DEGREES_PER_OCTANE: f32 = 1.5;

/// What of a fuel matters to a charge it's injected into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evaporating {
    /// The heat it takes to evaporate (J/kg).
    pub heat: f32,
    /// The air a kilogram of it burns with (kg).
    pub stoichiometric: f32,
}

/// Pump petrol, of any octane.
pub const PETROL: Evaporating = Evaporating {
    heat: 350e3,
    stoichiometric: super::STOICHIOMETRIC,
};

/// How much `injected` (kg of fuel straight into the cylinder for each kg of air) cools the charge
/// there (K).
pub fn cooling(fuel: &Evaporating, injected: f32) -> f32 {
    REALISED * fuel.heat * injected / (CP_AIR + injected * CP_VAPOUR)
}

/// How much more `injected` (kg into the ports for each kg of air) of a `fuel` cools the charge than
/// petrol for the same mixture would (K): the maps have petrol's in them already.
pub fn port_cooling(fuel: &Evaporating, injected: f32) -> f32 {
    let petrol = injected * fuel.stoichiometric / PETROL.stoichiometric;
    PORT_REALISED / REALISED * (cooling(fuel, injected) - cooling(&PETROL, petrol))
}

/// How far that moves the knock limit (`knock_shift`).
pub fn port_knock_shift(fuel: &Evaporating, injected: f32) -> f32 {
    let burning = injected.min(1.0 / fuel.stoichiometric);
    OCTANE_PER_KELVIN * DEGREES_PER_OCTANE * port_cooling(fuel, burning)
}

/// How many times as much air a cylinder draws whose charge, at `charge` (K) in the manifold, is
/// cooled by `cooled` (K).
pub fn breathing(cooled: f32, charge: f32) -> f32 {
    1.0 + IN_TIME * cooled / charge
}

/// How many times as much air a cylinder draws on a `fuel` as on petrol, both burning at `lambda` with
/// the share `direct` of them injected straight in, its charge at `charge` (K).
pub fn more_air(fuel: &Evaporating, lambda: f32, direct: f32, charge: f32) -> f32 {
    let [fuel_in, petrol_in] = [fuel, &PETROL].map(|f| 1.0 / (f.stoichiometric * lambda));
    let cooled = cooling(fuel, direct * fuel_in) + port_cooling(fuel, (1.0 - direct) * fuel_in);
    breathing(cooled, charge) / breathing(cooling(&PETROL, direct * petrol_in), charge)
}

/// How far the cooling moves the knock limit (degrees of spark, more advance before it knocks) with
/// `injected` as in `cooling`. Only of what burns at λ = 1: that a richer mixture knocks later still
/// is `mixture_knock_shift`'s, whichever way it's injected.
pub fn knock_shift(fuel: &Evaporating, injected: f32) -> f32 {
    let burning = injected.min(1.0 / fuel.stoichiometric);
    OCTANE_PER_KELVIN * DEGREES_PER_OCTANE * cooling(fuel, burning)
}

/// What a head with bores for injectors into its chambers has in them and on its cam.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Direct {
    /// Their flow is at `RATED_AT`.
    pub injectors: Option<Injectors>,
    pub pump: Option<HighPressurePump>,
}

/// A piston pump a lobe on a camshaft works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighPressurePump {
    /// What its strokes sweep in a turn of the camshaft (cm³).
    pub sweeps: f32,
    /// The most its valve holds in the rail (bar).
    pub pressure: f32,
}

impl HighPressurePump {
    pub fn fine(&self) -> bool {
        (0.05..=20.0).contains(&self.sweeps) && RAIL_PRESSURES.contains(&self.pressure)
    }

    /// What it delivers against no pressure with the engine at `rpm` (l/h), and what it loses of
    /// that a bar.
    fn line(&self, rpm: f32) -> [f32; 2] {
        let open = self.sweeps * rpm / 2.0 * 60.0 / 1000.0;
        [open, open * GIVES + LEAKS]
    }

    /// What it delivers into a rail at `pressure` (bar) with the engine at `rpm` (l/h).
    pub fn delivers(&self, rpm: f32, pressure: f32) -> f32 {
        let [open, loses] = self.line(rpm);
        (open - loses * pressure).max(0.0)
    }

    /// What's on its box: "0.8 cm³ a turn of the cam, up to 200 bar".
    pub fn label(&self) -> String {
        format!(
            "{} cm³ a turn of the cam, up to {:.0} bar",
            (self.sweeps * 100.0).round() / 100.0,
            self.pressure
        )
    }
}

/// How much of a fuel that `passes` as much more than petrol `injectors` flow (`Blend::passes`).
pub fn passing(injectors: &Injectors, passes: f32) -> Injectors {
    Injectors {
        flow: injectors.flow * passes,
        ..*injectors
    }
}

/// How much more `injectors` flow with the rail at `rail` (bar) than rated.
fn flowing(injectors: &Injectors, rail: f32) -> Injectors {
    Injectors {
        flow: injectors.flow * (rail.max(0.0) / RATED_AT).sqrt(),
        ..*injectors
    }
}

/// The time there is to inject in each cycle at `rpm` (s).
pub fn window(rpm: f32) -> f32 {
    WINDOW / 6.0 / rpm.abs().max(1.0)
}

/// A pulse (s) that injects `fuel` (kg) straight into a cylinder with the rail at `rail` (bar).
pub fn pulse(injectors: &Injectors, rail: f32, fuel: f32) -> f32 {
    match rail > 0.0 {
        true => flowing(injectors, rail).pulse(fuel),
        false => 0.0,
    }
}

/// The most fuel (kg) an injector gets into its cylinder in a cycle at `rpm`, the rail at `rail`.
pub fn most_in_window(injectors: &Injectors, rail: f32, rpm: f32) -> f32 {
    flowing(injectors, rail).delivers(window(rpm))
}

/// Litres an hour of `fuel` (kg a cylinder and cycle, of `density` kg/L) into `cylinders` at `rpm`.
pub fn litres_an_hour(fuel: f32, density: f32, cylinders: u32, rpm: f32) -> f32 {
    fuel * cylinders as f32 * rpm / 120.0 / density * 3600.0
}

/// What the high-pressure side gives of what the ECU wants injected directly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectFeed {
    /// What the ECU wants of it, and the most the pump delivers at the rail's pressure asked for (l/h).
    pub wants: f32,
    pub limit: f32,
    /// The rail's pressure (bar) and the one asked for.
    pub rail: f32,
    pub target: f32,
    /// How long each injector is open (s), and of the time it has.
    pub pulse: f32,
    pub of_window: f32,
    /// Fuel into each cylinder a cycle (kg), and of what the ECU wants.
    pub fuel: f32,
    pub share: f32,
}

impl DirectFeed {
    /// What's wanted as a share of the most the pump gives (over 1: its rail's pressure falls).
    pub fn of_limit(&self) -> f32 {
        match self.limit > 0.0 {
            true => (self.wants / self.limit).min(99.0),
            false if self.wants > 0.0 => 99.0,
            false => 0.0,
        }
    }

    /// "61 of 90 l/h at 200 bar".
    pub fn label(&self) -> String {
        format!(
            "{:.0} of {:.0} l/h at {:.0} bar",
            self.wants, self.limit, self.rail
        )
    }
}

impl Direct {
    /// The rail's pressure (bar) with a tune asking for `asked`.
    pub fn rail(&self, asked: f32) -> f32 {
        self.pump.map_or(0.0, |pump| asked.min(pump.pressure))
    }

    /// The most of `blend` (kg a cylinder and cycle) there is at `rpm` with the rail held at what a tune
    /// `asked` for: the pump's or what the injectors have time for.
    pub fn most(&self, blend: &Blend, asked: f32, cylinders: u32, rpm: f32) -> f32 {
        let (Some(injectors), Some(pump)) = (self.injectors, self.pump) else {
            return 0.0;
        };
        let rail = self.rail(asked);
        let one = litres_an_hour(1.0, blend.density, cylinders, rpm.max(1.0));
        let injectors = passing(&injectors, blend.passes);
        (pump.delivers(rpm, rail) / one).min(most_in_window(&injectors, rail, rpm))
    }

    /// It feeding `cylinders` at `rpm` with `fuel` (kg) wanted in each a cycle and the rail at
    /// `asked` (bar), by an ECU that takes its injectors for `told`. The ECU sees the rail's
    /// pressure and holds the injectors open for longer where it falls, as far as there's time. The
    /// fuel is `blend`, which the ECU takes for one that passes its injectors as `taken` does.
    pub fn feeds(
        &self,
        (blend, taken): (&Blend, f32),
        fuel: f32,
        asked: f32,
        told: &Injectors,
        cylinders: u32,
        rpm: f32,
    ) -> DirectFeed {
        let rpm = rpm.abs();
        let target = self.rail(asked);
        let one = litres_an_hour(1.0, blend.density, cylinders, rpm);
        let nothing = DirectFeed {
            wants: fuel * one,
            limit: self.pump.map_or(0.0, |pump| pump.delivers(rpm, target)),
            rail: target,
            target,
            pulse: 0.0,
            of_window: 0.0,
            fuel: 0.0,
            share: 0.0,
        };
        let (Some(injectors), Some(pump)) = (self.injectors, self.pump) else {
            return nothing;
        };
        if fuel <= 0.0 || rpm < 1.0 {
            return nothing;
        }
        let injectors = passing(&injectors, blend.passes);
        let told = &passing(told, taken);
        // What the pulse worked out for the injectors the ECU knows of lets through these.
        let meant = match injectors == *told {
            true => fuel,
            false => flowing(&injectors, target).delivers(pulse(told, target, fuel)),
        };
        // (Through the injectors goes `open` times the pressure's root, held open all the window.)
        let open = most_in_window(&injectors, RATED_AT, rpm) / RATED_AT.sqrt();
        let [most, loses] = pump.line(rpm);
        let (most, loses) = (most / one, loses / one);
        let held = meant.min(open * target.sqrt());
        let (rail, given) = if most - loses * target >= held {
            (target, held)
        } else {
            // The pressure falls to where the pump delivers what's asked; if the injectors haven't
            // the time for it there, on to where they let through what it delivers.
            let falls = ((most - held) / loses).max(0.0);
            if open * falls.sqrt() >= held {
                (falls, held)
            } else {
                let root = ((open * open + 4.0 * loses * most).sqrt() - open) / (2.0 * loses);
                (root * root, open * root)
            }
        };
        let pulse = pulse(&injectors, rail, given);
        DirectFeed {
            rail,
            pulse,
            of_window: pulse / window(rpm),
            fuel: given,
            share: given / fuel,
            ..nothing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRECT: Direct = Direct {
        injectors: Some(Injectors {
            flow: 1400.0,
            dead: 0.3e-3,
        }),
        pump: Some(HighPressurePump {
            sweeps: 0.9,
            pressure: 200.0,
        }),
    };

    /// Petrol, for an ECU that takes it for petrol.
    fn plain() -> Blend {
        Blend::of(0.0)
    }

    /// What was measured: petrol cools the charge by about 14 K at λ = 1 and is worth about 5 octane
    /// numbers; E85 by about 49 K and 18.
    #[test]
    fn the_cooling_is_what_was_measured() {
        let e85 = Blend::of(0.85).evaporating;
        for (fuel, kelvins, octane) in [(PETROL, 14.0, 5.0), (e85, 49.0, 18.0)] {
            let injected = 1.0 / fuel.stoichiometric;
            let cooled = cooling(&fuel, injected);
            assert!((cooled / kelvins - 1.0).abs() < 0.08, "{cooled} K");
            let worth = knock_shift(&fuel, injected) / DEGREES_PER_OCTANE;
            assert!((worth / octane - 1.0).abs() < 0.08, "{worth} RON");
        }
        // Rich cools and fills more, but gains no knock margin here (`mixture_knock_shift` has it).
        let [one, rich] = [1.0, 1.3].map(|k| k / PETROL.stoichiometric);
        assert!(cooling(&PETROL, rich) > cooling(&PETROL, one) + 3.0);
        assert_eq!(knock_shift(&PETROL, rich), knock_shift(&PETROL, one));
        assert_eq!(
            (cooling(&PETROL, 0.0), knock_shift(&PETROL, 0.0)),
            (0.0, 0.0)
        );
        assert_eq!(breathing(0.0, 300.0), 1.0);
        // Into the ports ethanol cools a little of that more than petrol, petrol nothing more.
        let e85_in = 1.0 / e85.stoichiometric;
        assert!((8.0..15.0).contains(&port_cooling(&e85, e85_in)));
        assert!(port_cooling(&PETROL, one).abs() < 1e-5);
    }

    /// Within its limits it gives just what's wanted at the pressure asked for; past the pump's the
    /// pressure falls and the pulses lengthen, until there's no time left.
    #[test]
    fn the_rail_falls_before_the_fuel_runs_out() {
        let told = DIRECT.injectors.unwrap();
        let feeds = |fuel: f32, rpm: f32| DIRECT.feeds((&plain(), 1.0), fuel, 200.0, &told, 4, rpm);
        let few = feeds(40e-6, 5000.0);
        assert_eq!((few.fuel, few.share, few.rail), (40e-6, 1.0, 200.0));
        assert!(few.of_limit() < 1.0 && few.of_window < 1.0);
        let limit = DIRECT.pump.unwrap().delivers(5000.0, 200.0);
        let at_limit = limit / litres_an_hour(1.0, plain().density, 4, 5000.0);
        let over = feeds(1.03 * at_limit, 5000.0);
        assert!(over.rail < 190.0 && over.share > 0.999, "{over:?}");
        assert!(over.of_window > feeds(at_limit, 5000.0).of_window);
        let far = feeds(2.0 * at_limit, 5000.0);
        assert!(far.share < 0.9 && far.of_window > 0.99, "{far:?}");
        assert!(far.rail > 0.0 && far.rail < over.rail);
        // Never more than the pump delivers at the pressure it's at.
        let given = far.fuel * litres_an_hour(1.0, plain().density, 4, 5000.0);
        let can = DIRECT.pump.unwrap().delivers(5000.0, far.rail);
        assert!((given / can - 1.0).abs() < 1e-3, "{given} of {can}");
    }

    /// The time to inject in halves with twice the revs, the pump's flow doubles.
    #[test]
    fn the_window_closes_as_the_revs_rise() {
        let told = Injectors {
            flow: 900.0,
            ..DIRECT.injectors.unwrap()
        };
        let direct = Direct {
            injectors: Some(told),
            ..DIRECT
        };
        let fuel = 75e-6;
        let slow = direct.feeds((&plain(), 1.0), fuel, 200.0, &told, 4, 3000.0);
        let fast = direct.feeds((&plain(), 1.0), fuel, 200.0, &told, 4, 9500.0);
        assert!(slow.share == 1.0 && slow.of_window < 0.6, "{slow:?}");
        assert!(fast.share < 1.0, "{fast:?}");
    }

    #[test]
    fn without_a_pump_or_injectors_nothing_comes() {
        let told = DIRECT.injectors.unwrap();
        for lacking in [
            Direct {
                pump: None,
                ..DIRECT
            },
            Direct {
                injectors: None,
                ..DIRECT
            },
        ] {
            let feed = lacking.feeds((&plain(), 1.0), 40e-6, 200.0, &told, 4, 3000.0);
            assert_eq!(feed.fuel, 0.0);
            assert_eq!(lacking.most(&plain(), 200.0, 4, 3000.0), 0.0);
        }
    }

    /// Injectors the ECU isn't told of give their own share more or less.
    #[test]
    fn injectors_the_ecu_does_not_know_give_too_much() {
        let there = DIRECT.injectors.unwrap();
        let told = Injectors {
            flow: there.flow / 1.5,
            ..there
        };
        let feed = DIRECT.feeds((&plain(), 1.0), 30e-6, 200.0, &told, 4, 3000.0);
        assert!((feed.share - 1.5).abs() < 1e-3, "{feed:?}");
    }
}
