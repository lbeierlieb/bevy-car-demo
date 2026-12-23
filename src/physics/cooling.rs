//! What a car's radiator, its fans and an intercooler do, of their size and of the air that gets to
//! them.
//!
//! The openings in the bodywork let the air in, the cores hold it back (`through`): their figure
//! is the share of the outside air's speed that comes through each square metre. A core in front of
//! another shares its air: what it covers, the air goes through both. (How much the front one warms
//! the air for the one behind isn't counted.)
//!
//! `InCar` is what the engine model gets of it (`hardware::Cooling`, `hardware::Intercooler`): an
//! engine on a test bench has its block's own cooling, and an intercooler in the air it usually
//! gets (`USUAL_AIR`).

use super::engine::hardware::{Cooling, EngineHardware, Intercooler};
use super::engine::parts::round_to;
use super::engine::thermal;
use crate::maths;

/// What a core holds the air back with, against the pressure of its speed: an empty one's ends and
/// the way out of the car, and more per mm it's thick.
const HOLDS_BACK: [f32; 2] = [10.0, 0.3];
/// The engine model's radiator area (m²) for the air a radiator gets (m³/s for each m/s the car
/// drives): the engines give the coolant several times as much heat as real ones for their power, so
/// the air is counted for as much more.
const AIR_COUNTS: f32 = 4.5 / 0.4;
/// How much a radiator's core gives off per mm it's thick (its number of transfer units), of
/// aluminium and of copper-brass, and how much more each row of tubes over two makes that.
const GIVES_OFF: f32 = 0.0339;
const COPPER_GIVES: f32 = 0.85;
const MORE_ROWS: f32 = 0.05;
/// Kilograms of a core with its tanks per litre of its size, of each material, and litres of
/// coolant in it.
const ALUMINIUM: f32 = 0.9;
const COPPER_BRASS: f32 = 1.6;
const COOLANT: f32 = 0.35;
/// The air fans blow for each m³/s they're good for, in the engine model's (see `AIR_COUNTS`).
const FANS_COUNT: f32 = 1.25;

/// An intercooler that takes `USUAL_COOLER.0` of the charge's heat out in its usual air is as big
/// as this (litres); what it gives off goes up with the root of its size, and slower still with the
/// air.
const USUAL_COOLER: (f32, f32) = (0.8, 5.4);
const COOLER_AIR: f32 = 0.4;
/// The share of a cooler's cross section that's free for the charge, and the length of core that
/// holds it back as much as getting in and out does (mm).
const COOLER_FREE: f32 = 5.0 / 6.0;
const COOLER_LONG: f32 = 1200.0;
/// The air that comes through one behind a good opening, and that a test bench blows at it, and
/// through one behind none (shares of the car's speed).
const USUAL_AIR: f32 = 0.185;
const NO_AIR: f32 = 0.01;

/// The coolant's temperature over the air's a radiator's power is stated at (K): a hot engine on a
/// warm day.
pub const HOT: f32 = 70.0;
/// How much heat goes into the coolant for the power an engine makes at full throttle near the top of
/// its revs, as our engines are (`sim::intakes` shows it: 0.6 to 0.9, the old V8 1.05): a radiator is
/// told by the engine it's enough for.
const COOLANT_HEAT: f32 = 0.75;
/// The openings a radiator's power is stated behind, out of a car (m²).
pub const STATED_OPENING: f32 = 0.1;

/// How much more drag a square metre of opening makes than the bodywork in its place (m²).
pub const OPENING_DRAG: f32 = 0.5;
/// What a nose without its bumper lets in, to the radiator and to the corners, and an engine bay
/// without its bonnet on top (m²).
pub const BARE_NOSE: [f32; 2] = [0.2, 0.05];

/// What a core is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Material {
    Aluminium,
    CopperBrass,
}

impl Material {
    pub fn name(self) -> &'static str {
        match self {
            Material::Aluminium => "aluminium",
            Material::CopperBrass => "copper-brass",
        }
    }
}

/// A core, or a pair of them: tubes with fins between, and the air through them (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Core {
    pub width: f32,
    pub height: f32,
    pub thickness: f32,
    /// A pair of them, their middles this far apart (0: one).
    #[cfg_attr(any(test, server), serde(default))]
    pub apart: f32,
    /// How far each is turned out of facing ahead, its back outwards, to go into a narrow space
    /// (degrees).
    #[cfg_attr(any(test, server), serde(default))]
    pub turned: f32,
}

impl Core {
    pub fn fine(&self) -> bool {
        (50.0..=2000.0).contains(&self.width)
            && (50.0..=1000.0).contains(&self.height)
            && (5.0..=200.0).contains(&self.thickness)
            && (self.apart == 0.0 || (self.width / 2.0..=3000.0).contains(&self.apart))
            && (0.0..=90.0).contains(&self.turned)
    }

    pub fn count(&self) -> f32 {
        if self.apart > 0.0 { 2.0 } else { 1.0 }
    }

    /// Its front (m²), of both of a pair.
    pub fn front(&self) -> f32 {
        self.width * self.height * self.count() / 1e6
    }

    /// How big it is (litres).
    pub fn litres(&self) -> f32 {
        self.front() * self.thickness
    }

    fn holds_back(&self) -> f32 {
        HOLDS_BACK[0] + HOLDS_BACK[1] * self.thickness
    }

    /// "500 × 305 × 27 mm", a pair's "2 × …".
    pub fn label(&self) -> String {
        let pair = if self.apart > 0.0 { "2 × " } else { "" };
        format!(
            "{pair}{:.0} × {:.0} × {:.0} mm",
            self.width, self.height, self.thickness
        )
    }
}

/// A radiator.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Radiator {
    pub core: Core,
    pub material: Material,
    /// Rows of tubes, one behind the other.
    pub rows: u8,
}

impl Radiator {
    pub fn fine(&self) -> bool {
        self.core.fine() && (1..=6).contains(&self.rows)
    }

    /// The coolant in it (litres).
    pub fn coolant(&self) -> f32 {
        round_to(COOLANT * self.core.litres(), 0.1)
    }

    /// What one of its size weighs with its coolant (kg).
    pub fn weighs(&self) -> f32 {
        let core = match self.material {
            Material::Aluminium => ALUMINIUM,
            Material::CopperBrass => COPPER_BRASS,
        };
        round_to((core + COOLANT) * self.core.litres(), 0.1)
    }

    /// The share of the difference between the coolant's temperature and the air's it uses.
    pub fn effectiveness(&self) -> f32 {
        let material = match self.material {
            Material::Aluminium => 1.0,
            Material::CopperBrass => COPPER_GIVES,
        };
        let rows = 1.0 + MORE_ROWS * (f32::from(self.rows) - 2.0);
        let gives = GIVES_OFF * self.core.thickness * material * rows;
        round_to(1.0 - maths::exp(-gives), 0.01)
    }

    /// The engine model's area of it (m²) behind an `opening` (m²) and what's ahead of it.
    pub fn area(&self, opening: f32, ahead: Option<&Cooler>) -> f32 {
        round_to(AIR_COUNTS * through(&self.core, opening, ahead), 0.005)
    }

    /// What it does alone behind an `opening` (m²).
    pub fn behind(&self, opening: f32) -> InCar {
        let openings = Openings {
            front: opening,
            ..Openings::default()
        };
        InCar::of(&openings, Some(self), None, None)
    }
}

/// The air that comes through a `core` behind an `opening` (m²; m³/s for each m/s the car drives),
/// with the intercooler `ahead` in front of it.
fn through(core: &Core, opening: f32, ahead: Option<&Cooler>) -> f32 {
    let front = core.front();
    if opening <= 0.0 || front <= 0.0 {
        return 0.0;
    }
    let holds = core.holds_back();
    let holds = ahead.map_or(holds, |ahead| {
        let covered = (ahead.core.front() / front).min(1.0);
        let both = holds + ahead.core.holds_back();
        let passes = covered / both.sqrt() + (1.0 - covered) / holds.sqrt();
        1.0 / (passes * passes)
    });
    1.0 / (1.0 / (opening * opening) + holds / (front * front)).sqrt()
}

/// Where an intercooler goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Layout {
    /// In the nose ahead of the radiator.
    Front,
    /// On top of the engine, under a scoop in the bonnet.
    Top,
    /// In a corner of the bodywork behind an opening of its own.
    Side,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Front, Layout::Top, Layout::Side];

    pub fn name(self) -> &'static str {
        match self {
            Layout::Front => "front-mount",
            Layout::Top => "top-mount",
            Layout::Side => "side-mount",
        }
    }

    /// The interface a shell has where one of these goes.
    pub fn interface(self) -> &'static str {
        match self {
            Layout::Front => "intercooler.front",
            Layout::Top => "intercooler.top",
            Layout::Side => "intercooler.side",
        }
    }
}

/// An intercooler.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Cooler {
    pub core: Core,
    pub layout: Layout,
    /// How many times the charge crosses it: once from the tank at one side to the other's, or
    /// twice, with both pipes at one side.
    pub passes: u8,
}

impl Cooler {
    pub fn fine(&self) -> bool {
        self.core.fine() && (1..=4).contains(&self.passes)
    }

    /// What it does in air coming through it at `air` of the car's speed.
    fn at(&self, air: f32) -> Intercooler {
        let core = &self.core;
        let (usual, litres) = USUAL_COOLER;
        let size = (core.litres() / litres).sqrt();
        let moved = maths::powf(air.max(NO_AIR) / USUAL_AIR, COOLER_AIR);
        let gives = -maths::ln(1.0 - usual) * size * moved;
        let passes = f32::from(self.passes);
        let across = core.height * core.thickness * core.count() / passes;
        let flows = COOLER_FREE * across / (1.0 + passes * core.width / COOLER_LONG);
        Intercooler {
            effectiveness: round_to(1.0 - maths::exp(-gives), 0.01),
            // (Hundredths of a cm², as a file would say it in mm².)
            area: (f64::from((flows / 100.0).round()) * 1e-4) as f32,
        }
    }

    /// What it does on a test bench.
    pub fn on_the_bench(&self) -> Intercooler {
        self.at(USUAL_AIR)
    }

    /// The pressure (Pa) `flow` (kg/s) of charge at a bar of boost loses in it.
    pub fn loses(&self, flow: f32) -> f32 {
        const DENSITY: f32 = 2.1; // kg/m³, at 60 °C
        let through = flow / self.on_the_bench().area;
        through * through / (2.0 * DENSITY)
    }

    /// What it does behind an `opening` (m²).
    pub fn behind(&self, opening: f32) -> Intercooler {
        self.at(through(&self.core, opening, None) / self.core.front())
    }
}

/// Electric fans on a radiator's back.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Fans {
    /// mm; `deep` with the motor.
    pub diameter: f32,
    pub deep: f32,
    /// Two of them, their middles this far apart (mm; 0: one).
    #[cfg_attr(any(test, server), serde(default))]
    pub apart: f32,
    /// Turned as the cores they're on (degrees, `Core::turned`).
    #[cfg_attr(any(test, server), serde(default))]
    pub turned: f32,
    /// The air they draw (m³/s), all of them.
    pub flow: f32,
    /// The coolant's temperatures their thermostat switches them on and off at (°C).
    pub on: f32,
    pub off: f32,
}

impl Fans {
    pub fn fine(&self) -> bool {
        (50.0..=1000.0).contains(&self.diameter)
            && (10.0..=300.0).contains(&self.deep)
            && (self.apart == 0.0 || (self.diameter..=3000.0).contains(&self.apart))
            && (0.0..=90.0).contains(&self.turned)
            && (0.0..=20.0).contains(&self.flow)
            && (0.0..=150.0).contains(&self.off)
            && (self.off..=150.0).contains(&self.on)
    }

    /// "2 × 220 mm, 0.60 m³/s".
    pub fn label(&self) -> String {
        let pair = if self.apart > 0.0 { "2 × " } else { "" };
        format!("{pair}{:.0} mm, {:.2} m³/s", self.diameter, self.flow)
    }

    /// Why they don't go on `radiator`'s back, if they don't.
    pub fn misfit(&self, radiator: &Radiator) -> Option<String> {
        let core = &radiator.core;
        let across = if core.apart > 0.0 {
            // (One on each of a pair.)
            if self.apart == 0.0 {
                return Some("The fan is one, and the radiator is a pair".into());
            }
            self.diameter + (self.apart - core.apart).abs()
        } else {
            self.diameter + self.apart
        };
        let over = |has: f32, room: f32| (has - room).max(0.0);
        let (wide, high) = (over(across, core.width), over(self.diameter, core.height));
        (wide > 0.0 || high > 0.0).then(|| {
            let (over, way) = match wide > high {
                true => (wide, "wide"),
                false => (high, "high"),
            };
            format!("The radiator's fans are {over:.0} mm too {way} for its core")
        })
    }
}

/// The openings a car's cooling breathes through (free areas, m²).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Openings {
    /// To the radiator and what's ahead of it.
    pub front: f32,
    /// The bonnet's scoop.
    pub top: f32,
    /// To the corners.
    pub side: f32,
}

impl Openings {
    pub fn of(&self, layout: Layout) -> f32 {
        match layout {
            Layout::Front => self.front,
            Layout::Top => self.top,
            Layout::Side => self.side,
        }
    }
}

/// The cooling a car has, as the engine model takes it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InCar {
    /// The radiator's area (m²) and effectiveness; none of either without one.
    pub area: f32,
    pub effectiveness: f32,
    /// The air its fans draw through it (m/s) and when (K).
    pub fan_speed: f32,
    pub fan_on: f32,
    pub fan_off: f32,
    pub intercooler: Option<Intercooler>,
}

impl InCar {
    pub fn of(
        openings: &Openings,
        radiator: Option<&Radiator>,
        fans: Option<&Fans>,
        cooler: Option<&Cooler>,
    ) -> Self {
        let mut made = Self {
            intercooler: cooler.map(|cooler| cooler.behind(openings.of(cooler.layout))),
            ..Self::default()
        };
        let Some(radiator) = radiator else {
            return made;
        };
        let ahead = cooler.filter(|cooler| cooler.layout == Layout::Front);
        made.area = radiator.area(openings.front, ahead);
        made.effectiveness = radiator.effectiveness();
        if let Some(fans) = fans.filter(|_| made.area > 0.0) {
            made.fan_speed = round_to(fans.flow * FANS_COUNT / made.area, 0.01);
            (made.fan_on, made.fan_off) = (fans.on + 273.0, fans.off + 273.0);
        }
        made
    }

    /// The heat (W) it gets rid of driving at `speed` (m/s) with the coolant `HOT` over the air
    /// around, its fans running.
    pub fn rejects(&self, speed: f32) -> f32 {
        let air = thermal::RAM_SHARE * speed + self.fan_speed;
        HOT * thermal::radiator_heat(self.area, self.effectiveness, air)
    }

    /// The power (W) of the engine it keeps cool at full throttle, driving at `speed` (m/s).
    pub fn keeps_cool(&self, speed: f32) -> f32 {
        self.rejects(speed) / COOLANT_HEAT
    }

    /// The engine has this cooling.
    pub fn fit(&self, hardware: &mut EngineHardware) {
        hardware.cooling = Cooling {
            radiator_area: self.area,
            radiator_effectiveness: self.effectiveness,
            fan_speed: self.fan_speed,
            fan_on: self.fan_on,
            fan_off: self.fan_off,
            ..hardware.cooling
        };
        if let (Some(cooler), Some(there)) = (self.intercooler, &mut hardware.intercooler) {
            *there = cooler;
        }
    }
}
