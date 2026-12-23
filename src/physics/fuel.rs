//! The fuel tank: what's in it, where it sits, and whether the pump's pickup draws fuel
//! or air when the fuel sloshes away from it; and the pump in it, which delivers only so much
//! against the rail's pressure and the boost over it.

use bevy::prelude::*;

use crate::geometry::Solid;
use crate::physics::engine::direct::{FEED, FEED_LEAST};

/// Density of petrol (kg/L).
pub const DENSITY: f32 = 0.745;
/// Fuel the pump can't reach even standing level, as a share of the tank.
const UNUSABLE: f32 = 0.01;
/// Over how much of the tank the pickup goes from covered to drawing only air.
const UNCOVERING: f32 = 0.015;
/// How quickly the fuel sloshes over to a new acceleration (s).
const SLOSH_TIME: f32 = 0.4;
/// How long the fuel in the lines and the rail keeps the injectors fed once the pickup
/// draws air, and how quickly the pressure comes back (s).
const LINES_TIME: f32 = 0.25;
/// What a car comes with (RON).
pub const PUMP_OCTANE: f32 = 95.0;

/// What the rail holds over the manifold, the injectors' figures' pressure (bar), and what a pressure
/// regulator before a carburettor's float bowl leaves of the pump's.
pub const RAIL: f32 = 3.0;
const FLOAT_BOWL: f32 = 0.3;

/// A fuel tank: made for a chassis.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Tank {
    /// Capacity (L).
    pub litres: f32,
    /// Its centre: behind the front axle, and above the ground (m).
    pub at: f32,
    pub height: f32,
    /// How much of it the fuel needs to keep the pickup covered per g of sideways or lengthwise
    /// acceleration (its baffles, a swirl pot round the pickup).
    pub slosh: f32,
    /// Its shape, a box: its middle (right, up and back from the ground between the axles) and its
    /// size across, high and along (m).
    pub middle: [f32; 3],
    pub size: [f32; 3],
}

impl Tank {
    /// No tank: `self`'s place without anything there.
    pub fn none(&self) -> Self {
        Self {
            litres: 0.0,
            ..*self
        }
    }

    pub fn fine(&self) -> bool {
        (1.0..=500.0).contains(&self.litres)
            && [self.at, self.height]
                .iter()
                .chain(&self.middle)
                .all(|x| (-10.0..=10.0).contains(x))
            && (0.0..=1.0).contains(&self.slosh)
            && self.size.iter().all(|x| (0.02..=3.0).contains(x))
    }

    /// Its shape, in the body's design frame.
    pub fn solid(&self) -> Solid {
        Solid::cuboid(self.middle.into(), self.size.into())
    }

    /// How full it is with `litres` in it (a share; none: there's no tank).
    pub fn share(&self, litres: f32) -> f32 {
        match self.litres > 0.0 {
            true => (litres / self.litres).clamp(0.0, 1.0),
            false => 0.0,
        }
    }
}

/// An electric fuel pump, in the tank: what it delivers falls straight with the pressure it works
/// against.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Pump {
    /// What it delivers (l/h) at the pressure `at` (bar).
    pub flow: f32,
    pub at: f32,
    /// The pressure nothing comes through at any more (bar).
    pub most: f32,
}

/// What the pump gives an engine that wants more or less of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feed {
    /// What the injectors would let through at the rail's pressure, and the most the pump holds that
    /// pressure with (l/h).
    pub wants: f32,
    pub limit: f32,
    /// The rail's pressure over the manifold (bar), and the share of what's asked for that comes.
    pub rail: f32,
    pub share: f32,
}

impl Feed {
    /// What's asked for as a share of the most there is (over 1: too much).
    pub fn of_limit(&self) -> f32 {
        match self.limit > 0.0 {
            true => self.wants / self.limit,
            false if self.wants > 0.0 => f32::MAX,
            false => 0.0,
        }
    }

    /// "61 of 170 l/h at 3.0 bar".
    pub fn label(&self) -> String {
        format!(
            "{:.0} of {:.0} l/h at {:.1} bar",
            self.wants, self.limit, self.rail
        )
    }
}

impl Pump {
    pub fn fine(&self) -> bool {
        (1.0..=5000.0).contains(&self.flow)
            && (0.0..=20.0).contains(&self.at)
            && self.most <= 100.0
            && self.at + 0.1 <= self.most
    }

    /// What it delivers at `pressure` (bar; l/h).
    pub fn delivers(&self, pressure: f32) -> f32 {
        let open = self.flow / (1.0 - self.at / self.most);
        (open * (1.0 - pressure / self.most)).max(0.0)
    }

    /// It feeding injectors that want `wants` (l/h) at the rail's pressure over a manifold at
    /// `boost` (bar over the air; under it: less than 0). Where it can't hold that pressure, the
    /// pressure falls until what goes through the injectors (with its root) is what comes.
    pub fn feeds(&self, wants: f32, boost: f32, carburettor: bool) -> Feed {
        let rail = if carburettor { FLOAT_BOWL } else { RAIL };
        let limit = self.delivers(rail + boost);
        let share = if wants <= limit {
            1.0
        } else {
            // (At the share s the rail has s² of its pressure:
            // s wants = open (1 - (boost + s² rail) / most).)
            let open = self.delivers(0.0);
            let (a, c) = (open * rail / self.most, self.delivers(boost));
            ((wants * wants + 4.0 * a * c).sqrt() - wants) / (2.0 * a)
        };
        Feed {
            wants,
            limit,
            rail: rail * share * share,
            share,
        }
    }

    /// It feeding a high-pressure pump that wants `wants` (l/h, `engine::direct`): whatever the boost
    /// is it works against `direct::FEED`; short of that much the pressure falls, and once it's down
    /// to where the other pump draws vapour no more comes.
    pub fn feeds_pump(&self, wants: f32) -> Feed {
        let limit = self.delivers(FEED);
        let (rail, share) = if wants <= limit {
            (FEED, 1.0)
        } else {
            let falls = self.most * (1.0 - wants / self.delivers(0.0).max(1e-6));
            let share = self.delivers(FEED_LEAST) / wants;
            (falls.max(FEED_LEAST), share.min(1.0))
        };
        Feed {
            wants,
            limit,
            rail,
            share,
        }
    }

    /// The most power (W) of a petrol engine it's good for at `boost` (bar), burning rich as at full
    /// throttle: at `GRAMS_A_KWH`.
    pub fn good_for(&self, boost: f32) -> f32 {
        power_of(self.delivers(RAIL + boost))
    }
}

/// What a petrol engine burns at full throttle for its power (g/kWh): naturally aspirated about 280,
/// a turbo's richer.
const GRAMS_A_KWH: f32 = 300.0;

/// The power (W) `flow` (l/h) of petrol makes at full throttle.
pub fn power_of(flow: f32) -> f32 {
    flow * DENSITY * 1000.0 / GRAMS_A_KWH * 1000.0
}

/// The fuel in a car's tank.
#[derive(Clone, Copy, Debug)]
pub struct Fuel {
    /// What's left, and what's been burnt since filling up (L; a step's worth is too
    /// little to take off a full tank in single precision).
    litres: f64,
    pub burnt: f64,
    /// Its research octane number: fuels of different grades in the tank mix by volume.
    octane: f32,
    /// Distance driven since filling up (m).
    pub distance: f64,
    /// The acceleration the fuel has settled to, sideways and lengthwise, as a share of
    /// the acceleration pressing it into the tank's floor (a slope counts too).
    slosh: f32,
    /// Share of what the injectors ask for that reaches them.
    pub supply: f32,
}

impl Fuel {
    pub fn new(litres: f32) -> Self {
        Self {
            litres: litres.into(),
            burnt: 0.0,
            octane: PUMP_OCTANE,
            distance: 0.0,
            slosh: 0.0,
            supply: 1.0,
        }
    }

    /// `litres` of fuel of `octane` (RON), as a tank was left.
    pub fn with(litres: f32, octane: f32) -> Self {
        Self {
            octane,
            ..Self::new(litres)
        }
    }

    /// What's left (L).
    pub fn litres(&self) -> f32 {
        self.litres as f32
    }

    /// Its research octane number.
    pub fn octane(&self) -> f32 {
        self.octane
    }

    /// Fills in `litres` of fuel of `octane` (RON), up to what fits into `tank`: the
    /// octane numbers mix by volume (near enough for pump grades). Filling up starts the
    /// consumption over.
    pub fn fill(&mut self, tank: &Tank, litres: f32, octane: f32) {
        let before = self.litres;
        let added = f64::from(litres.max(0.0)).min(f64::from(tank.litres) - before);
        if added <= 0.0 {
            return;
        }
        self.litres = before + added;
        let mixed = (before * f64::from(self.octane) + added * f64::from(octane)) / self.litres;
        self.octane = mixed as f32;
        (self.burnt, self.distance) = (0.0, 0.0);
    }

    /// Mass of the fuel (kg).
    pub fn mass(&self) -> f32 {
        self.litres() * DENSITY
    }

    /// Average consumption since filling up (L/100 km), once there's a kilometre to go by.
    pub fn average(&self) -> Option<f32> {
        (self.distance > 1000.0).then(|| (self.burnt / self.distance * 100e3) as f32)
    }

    /// Keeps no more than fits into `tank`.
    pub fn fit(&mut self, tank: &Tank) {
        self.litres = self.litres.min(tank.litres.into());
    }

    /// Advances by `dt` with the engine burning `flow` (kg/s) and the car feeling
    /// `specific_force` (its acceleration less gravity, in the car's frame: y up, m/s²).
    pub fn step(&mut self, tank: &Tank, flow: f32, specific_force: Vec3, dt: f32) {
        let burnt = (f64::from(flow / DENSITY) * f64::from(dt)).min(self.litres);
        self.litres -= burnt;
        self.burnt += burnt;
        let f = specific_force;
        let tilt = f.xz().length() / f.y.max(1.0);
        self.slosh += (tilt - self.slosh) * (dt / SLOSH_TIME).min(1.0);
        let covered = self.covered(tank);
        self.supply += (covered - self.supply) * (dt / LINES_TIME).min(1.0);
    }

    /// Whether the pickup draws only air even standing level: an engine started on it
    /// would die at once, so it isn't started (`Car::start_engine`).
    pub fn dry(&self, tank: &Tank) -> bool {
        self.litres() <= tank.litres * UNUSABLE
    }

    /// How well the pickup is covered (0 draws only air, 1 only fuel).
    fn covered(&self, tank: &Tank) -> f32 {
        if tank.litres <= 0.0 {
            return 0.0;
        }
        let needed = tank.litres * (UNUSABLE + tank.slosh * self.slosh.min(2.0));
        ((self.litres() - needed) / (tank.litres * UNCOVERING)).clamp(0.0, 1.0)
    }
}

crate::snapshot::snapshot!(Fuel {
    litres,
    burnt,
    octane,
    distance,
    slosh,
    supply
});

#[cfg(test)]
mod tests {
    use super::*;

    const TANK: Tank = Tank {
        litres: 50.0,
        at: 2.3,
        height: 0.35,
        slosh: 0.12,
        middle: [0.0, 0.2, 1.0],
        size: [0.6, 0.18, 0.5],
    };
    const LEVEL: Vec3 = Vec3::new(0.0, 9.81, 0.0);

    #[test]
    fn grades_mix_by_volume() {
        let mut fuel = Fuel::new(20.0);
        fuel.fill(&TANK, 20.0, 102.0);
        assert_eq!(fuel.litres(), 40.0);
        assert!((fuel.octane() - 98.5).abs() < 1e-4, "{}", fuel.octane());
        // Only what fits goes in.
        fuel.fill(&TANK, 30.0, 95.0);
        assert_eq!(fuel.litres(), 50.0);
        assert!((fuel.octane() - 97.8).abs() < 1e-4, "{}", fuel.octane());
        // An empty tank takes the grade put in.
        let mut fuel = Fuel::new(0.0);
        fuel.fill(&TANK, 5.0, 98.0);
        assert_eq!(fuel.octane(), 98.0);
    }

    fn settle(fuel: &mut Fuel, force: Vec3) {
        for _ in 0..240 {
            fuel.step(&TANK, 0.0, force, 1.0 / 120.0);
        }
    }

    #[test]
    fn burning_empties_the_tank() {
        let mut fuel = Fuel::new(10.0);
        // 3 g/s for a minute is about a quarter of a litre.
        for _ in 0..60 * 120 {
            fuel.step(&TANK, 0.003, LEVEL, 1.0 / 120.0);
        }
        assert!(
            (fuel.litres() - (10.0 - 0.18 / DENSITY)).abs() < 1e-4,
            "{}",
            fuel.litres
        );
        assert!((fuel.burnt - 0.18 / f64::from(DENSITY)).abs() < 1e-6);
        assert_eq!(fuel.supply, 1.0);
    }

    #[test]
    fn a_nearly_empty_tank_starves_in_corners() {
        let cornering = Vec3::new(9.0, 9.81, 0.0);
        let mut fuel = Fuel::new(15.0);
        settle(&mut fuel, cornering);
        assert!(fuel.supply > 0.99, "plenty left: {}", fuel.supply);
        let mut fuel = Fuel::new(4.0);
        settle(&mut fuel, LEVEL);
        assert!(fuel.supply > 0.99, "level: {}", fuel.supply);
        settle(&mut fuel, cornering);
        assert!(fuel.supply < 0.05, "in a long corner: {}", fuel.supply);
        // A short jolt is bridged by the fuel in the lines and the slow slosh.
        let mut fuel = Fuel::new(4.0);
        for _ in 0..12 {
            fuel.step(&TANK, 0.0, cornering, 1.0 / 120.0);
        }
        assert!(fuel.supply > 0.9, "short jolt: {}", fuel.supply);
        let mut fuel = Fuel::new(0.2);
        settle(&mut fuel, LEVEL);
        assert!(fuel.supply < 0.01, "empty: {}", fuel.supply);
    }

    /// Up to what it delivers at the rail's pressure and the boost over it a pump gives exactly what's
    /// asked; past that the rail's pressure falls, and what comes is what it delivers there.
    #[test]
    fn a_pump_delivers_less_the_more_it_works_against() {
        let pump = Pump {
            flow: 60.0,
            at: 3.0,
            most: 7.0,
        };
        assert!((pump.delivers(3.0) - 60.0).abs() < 1e-4);
        assert!((pump.delivers(5.0) - 30.0).abs() < 1e-4);
        assert_eq!(pump.delivers(8.0), 0.0);
        let easy = pump.feeds(59.0, 0.0, false);
        assert_eq!((easy.share, easy.rail), (1.0, 3.0));
        for (wants, boost) in [(70.0, 0.0), (120.0, 0.0), (70.0, 1.0), (60.0, 6.0)] {
            let feed = pump.feeds(wants, boost, false);
            assert!((0.0..1.0).contains(&feed.share), "{feed:?}");
            let comes = pump.delivers(boost + feed.rail);
            assert!(
                (comes - feed.share * wants).abs() < 0.01,
                "{feed:?} {comes}"
            );
        }
        // It meets the limit without a step, and gives nothing past what it can push against.
        let edge = pump.feeds(60.01, 0.0, false);
        assert!(edge.share > 0.999, "{edge:?}");
        assert_eq!(pump.feeds(60.0, 8.0, false).share, 0.0);
        // A float bowl asks for hardly any pressure.
        assert_eq!(pump.feeds(95.0, 0.0, true).share, 1.0);
    }

    /// Without a tank there's nothing to draw, and nothing goes in.
    #[test]
    fn no_tank_holds_no_fuel() {
        let mut fuel = Fuel::new(20.0);
        fuel.fit(&TANK.none());
        fuel.fill(&TANK.none(), 10.0, 95.0);
        assert_eq!(fuel.litres(), 0.0);
        assert!(fuel.dry(&TANK.none()));
        for _ in 0..240 {
            fuel.step(&TANK.none(), 0.0, LEVEL, 1.0 / 120.0);
        }
        assert!(fuel.supply < 0.01 && TANK.none().share(1.0) == 0.0);
    }
}
