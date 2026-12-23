//! Where a car's intake runs: the throttle's mouth, the compressors' inlets and outlets and the
//! intercooler's ports, of the engine's and the cooler's figures, and the parts between them as they're
//! laid in the body (made as the exhaust's: `physics::exhaust`). What the engine runs with
//! (`items::Item::resolve`), what's drawn and what's checked all go by these.

use bevy::prelude::*;

#[cfg(test)]
mod laying;

use super::engine::Measured;
#[cfg(any(test, server))]
use super::exhaust::solid;
use super::exhaust::{Side, at, side};
use super::{Pose, Solid, cooling};
use crate::catalogue::Catalogue;
#[cfg(any(test, server))]
use crate::catalogue::Shared;
use crate::chassis::Chassis;
use crate::items::{Item, Kind};
use crate::physics::cooling::{Cooler, Layout as CoolerLayout};
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::exhaust::{End, Inside, Opening, Pipe, Piping, Shell, Stage};
use crate::physics::intake::{Breath, charged, drawn};

/// How long a throttle body is (m).
const THROTTLE: f32 = 0.07;
/// A compressor's housing: how thick its wheel's part is against the turbine's snail's radius, how far
/// its scroll reaches against that, how far it is from the turbine, how long its spigots are (m), and
/// how wide its inlet and its outlet are against its wheel.
const HOUSING: f32 = 0.4;
const SCROLL: f32 = 0.75;
const APART: f32 = 0.034;
const SPIGOT: f32 = 0.03;
/// How far a lengthways engine's stands out from its turbine's line (m).
const ASIDE: f32 = 0.012;
/// How far an elbow on an inlet reaches (m).
const ELBOW: f32 = 0.05;
const INLET: f32 = 1.2;
const OUTLET: f32 = 0.95;
/// A belt-driven centrifugal supercharger's scroll and half its width (m).
const SNAIL: [f32; 2] = [0.09, 0.045];
/// How wide an intercooler's ports are (mm), by how thick it is.
const PORT: [f32; 2] = [40.0, 60.0];
/// How much of a core is the charge's side, and of its two tanks (they taper).
const CHARGE_SIDE: f32 = 0.15;
const TANKS: f32 = 0.5;

/// Which end of an inline engine's or a V's intake the throttle is at, along the crank: over a
/// transverse engine's gearbox, else at its front.
pub fn throttle_end(measured: &Measured, transverse: bool) -> f32 {
    match transverse && measured.banks().len() == 1 {
        true => -1.0,
        false => 1.0,
    }
}

/// Its cylinders lie flat, either side.
fn flat(measured: &Measured) -> bool {
    (measured.banks().iter()).all(|bank| bank.axes.y_axis.y < 0.3)
}

/// The plenum's end the throttle body is on, and the throttle body's mouth, in the body's design frame,
/// of an engine at `placed` with `runners` (m).
pub fn throttle_at(measured: &Measured, runners: f32, placed: &Pose) -> [Vec3; 2] {
    let transverse = placed.axes.x_axis.x.abs() > 0.5;
    let along = placed.axes.x_axis * throttle_end(measured, transverse);
    let plenum = measured.intake(runners).solid.placed(&measured.head_at());
    let [low, high] = plenum.bounds();
    let throat = if measured.banks().len() > 1 {
        let mut middle = (low + high) / 2.0;
        // (On a flat engine's low plenum it stands on top, over the belts' cover.)
        if flat(measured) {
            middle.y = high.y + FLAT;
        } else {
            middle.y -= LOWER;
        }
        placed.point(middle) + along * (0.36 * measured.length)
    } else {
        // (An inline engine's plenum is a box at its runners' ends.)
        let middle = Vec3::new(0.0, (low.y + high.y) / 2.0, low.z + PLENUM / 2.0);
        placed.point(middle) + along * ((high.x - low.x) / 2.0)
    };
    [throat, throat + along * THROTTLE]
}

/// How far over a flat engine's plenum the middle of its throttle is (m).
const FLAT: f32 = 0.06;

/// How far under the middle of an upright V's plenum its throttle is (m): the bonnet comes down to it.
const LOWER: f32 = 0.015;

/// How thick an inline engine's plenum is (m).
pub const PLENUM: f32 = 0.07;

/// What squeezes the air: a turbo's compressor or a centrifugal supercharger.
#[derive(Clone, Debug, PartialEq)]
pub struct Compressor {
    /// Its housing, and where it draws and gives its air.
    pub housing: Solid,
    pub inlet: Opening,
    pub outlet: Opening,
}

impl Compressor {
    /// One with its wheel `wheel` (m) across in a scroll of `radius` and `half` its width at `middle`,
    /// drawing its air along `along` and giving it out towards `out`. `elbow`: it has one on its inlet,
    /// that way too.
    fn new(
        middle: Vec3,
        along: Vec3,
        [radius, half]: [f32; 2],
        wheel: f32,
        (out, elbow): (Vec3, Option<Vec3>),
    ) -> Self {
        let mm = |at: Vec3| (at * 1000.0).to_array();
        let bore = |share: f32| (share * wheel * 1000.0).round();
        let front = middle + along * half;
        let (inlet, to) = match elbow {
            Some(to) => (front + along * ELBOW + to * ELBOW, to),
            None => (front + along * SPIGOT, along),
        };
        Self {
            housing: Solid::Cylinder {
                from: middle - along * half,
                to: front,
                radius,
            },
            inlet: Opening {
                at: mm(inlet),
                to: to.to_array(),
                bore: bore(INLET),
                end: End::Coupler,
            },
            outlet: Opening {
                at: mm(middle + out * (radius + SPIGOT)),
                to: out.to_array(),
                bore: bore(OUTLET),
                end: End::Coupler,
            },
        }
    }
}

/// A turbo's compressor beside its turbine (its snail's middle at `turbine`, `radius` round), towards
/// `along`, with its wheel `wheel` (m) across. `under`: the side of a flat engine it's under, from which
/// its pipes go outwards; `lean`: where to its outlet leans.
pub fn beside_turbine(
    turbine: Vec3,
    radius: f32,
    along: Vec3,
    wheel: f32,
    (under, lean): (Option<Vec3>, Vec3),
) -> Compressor {
    let middle = turbine + along * ((0.55 + HOUSING) * radius + APART);
    let out = under.map(|side| (side + Vec3::Y / 2.0).normalize_or(Vec3::Y));
    let up = (Vec3::Y + 0.6 * lean).normalize_or(Vec3::Y);
    let size = [SCROLL * radius, HOUSING * radius];
    Compressor::new(middle, along, size, wheel, (out.unwrap_or(up), out))
}

/// Where a centrifugal supercharger is on an engine at `placed`: at the belts' end, low on the intake's
/// side.
pub fn belt_driven(measured: &Measured, placed: &Pose, wheel: f32) -> Compressor {
    let out = measured.sizes.head[0] / 2.0 + 0.115;
    let middle = placed.point(Vec3::new(0.42 * measured.length, 0.1, -out));
    Compressor::new(middle, -placed.axes.x_axis, SNAIL, wheel, (Vec3::Y, None))
}

/// What an engine takes its air by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mouths {
    /// The throttle body's, if it has one.
    pub throttle: Option<Opening>,
    /// Its compressors, a bank's each.
    pub compressors: Vec<Compressor>,
}

/// The mouths of the engine of `car`, which comes to `hardware`.
pub fn mouths(
    catalogue: &Catalogue,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
) -> Mouths {
    let Some(side) = side(catalogue, chassis, car, hardware) else {
        return Mouths::default();
    };
    let Side {
        placed,
        banks,
        measured,
        ..
    } = &side;
    let there = |slot: usize| {
        car.find(catalogue, Kind::EnginePart(slot))
            .is_some_and(|item| !item.def(catalogue).absent)
    };
    let transverse = placed.axes.x_axis.x.abs() > 0.5;
    let along = placed.axes.x_axis * throttle_end(measured, transverse);
    let throttle = there(crate::catalogue::THROTTLE_BODY).then(|| {
        let [_, mouth] = throttle_at(measured, hardware.intake.runner_length, placed);
        Opening {
            at: (mouth * 1000.0).to_array(),
            to: along.to_array(),
            bore: (hardware.intake.throttle_diameter * 1000.0).round(),
            end: End::Coupler,
        }
    });
    let compressors = match (&hardware.turbo, &hardware.supercharger) {
        (Some(turbo), _) => (banks.iter())
            .filter_map(|bank| Some((bank.end, bank.turbine?)))
            .map(|(at, radius)| {
                let side = flat(measured).then(|| Vec3::X * (at.x - placed.at.x).signum());
                // (A transverse one at the end its turbine is nearer: there its pipes are clear of the
                // manifold.)
                let crank = placed.axes.x_axis;
                let along = match transverse {
                    true => crank * crank.dot(at - placed.at).signum(),
                    false => along,
                };
                // (By a lengthways one it stands a little further out, its outlet leaning away, for its
                // pipes to pass the manifold.)
                let by = match !transverse && side.is_none() {
                    true => Vec3::X * (at.x - placed.at.x).signum(),
                    false => Vec3::ZERO,
                };
                let wheel = turbo.compressor.diameter;
                beside_turbine(at + ASIDE * by, radius, along, wheel, (side, by))
            })
            .collect(),
        (_, Some(charger)) if !charger.roots => {
            vec![belt_driven(measured, placed, charger.compressor.diameter)]
        }
        _ => Vec::new(),
    };
    Mouths {
        throttle,
        compressors,
    }
}

/// The room the throttle body and the compressors' housings take, each of which part and what it's
/// called.
#[cfg(any(test, server))]
pub fn housings<'a>(
    catalogue: &'a Catalogue,
    chassis: &Chassis,
    car: &'a Item,
    hardware: &EngineHardware,
) -> Vec<(&'a Item, &'static str, Solid)> {
    let mouths = mouths(catalogue, chassis, car, hardware);
    let part = |kind: Kind| car.find(catalogue, kind);
    let throttle = mouths.throttle.and_then(|mouth| {
        let (at, to) = (at(mouth.at), Vec3::from(mouth.to));
        let solid = Solid::Cylinder {
            from: at - to * THROTTLE,
            to: at,
            radius: mouth.bore / 2000.0 + 0.012,
        };
        Some((
            part(Kind::EnginePart(crate::catalogue::THROTTLE_BODY))?,
            "throttle body",
            solid,
        ))
    });
    let slot = crate::catalogue::SUPERCHARGER;
    let charger = part(Kind::Turbo).or(part(Kind::EnginePart(slot)));
    (mouths.compressors.into_iter())
        .filter_map(|made| Some((charger?, COMPRESSOR, made.housing)))
        .chain(throttle)
        .collect()
}

/// What a compressor's housing is called.
pub const COMPRESSOR: &str = "compressor housing";

/// The intercooler on `car` as what the charge goes through: each core of a pair with its tanks, its
/// ends the tanks' ports. None without one, or without a place for it.
pub fn cores(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Vec<Pipe> {
    let Some(made) = crate::items::cooling_parts(catalogue, car).2 else {
        return Vec::new();
    };
    let Some(pose) = cooling::cooler_at(&chassis.cooling, chassis.wheelbase, made.layout) else {
        return Vec::new();
    };
    let pod = chassis.body.open_wheels;
    ports(&made, &pose, pod)
        .into_iter()
        .map(|ends| {
            let [a, b] = ends.map(|end| (pose.point(end) * 1000.0).to_array());
            // (A pipe's ways at its ends are its path's: out of a tank's top it turns down into it.)
            let path = match made.layout {
                CoolerLayout::Side if pod => {
                    let into = |[x, y, z]: [f32; 3]| [x + 50.0 * x.signum(), y, z];
                    vec![a, into(a), into(b), b]
                }
                CoolerLayout::Side => {
                    let down = |[x, y, z]: [f32; 3]| [x, y - 50.0, z];
                    vec![a, down(a), down(b), b]
                }
                _ => vec![a, b],
            };
            let core = &made.core;
            // (Litres, of one of a pair.)
            let tank = 2.0 * 0.03 * core.height * core.thickness / 1e3;
            let holds = CHARGE_SIDE * core.litres() / core.count() + TANKS * tank;
            let bore = core.thickness.clamp(PORT[0], PORT[1]);
            Pipe {
                path,
                bore: [bore; 2],
                ends: [End::Coupler; 2],
                shell: Some(Shell {
                    is: Inside::Cooler,
                    size: [core.thickness, core.height],
                    // (What it loses is the cooler's own figure.)
                    flow: 1e8,
                    holds: Some(holds),
                }),
                bosses: Vec::new(),
            }
        })
        .collect()
}

/// The outsides of `made`'s two tanks, of each core, in its own frame: where its pipes go on. (In a
/// corner, on top of them; in a formula car's `pod`, where there's no room over them, towards the
/// engine.)
fn ports(made: &Cooler, pose: &Pose, pod: bool) -> Vec<[Vec3; 2]> {
    (cooling::core(&made.core).into_iter())
        .map(|[core, one, other]| {
            let middle = |solid: &Solid| {
                let [low, high] = solid.bounds();
                (low + high) / 2.0
            };
            let (at, [one, other]) = (middle(&core), [&one, &other].map(middle));
            let up = made.core.height / 2000.0;
            let deep = made.core.thickness / 2000.0;
            let out = |tank: Vec3| match made.layout {
                CoolerLayout::Side if pod => {
                    let engine = -pose.point(at).x.signum();
                    tank + pose.axes.transpose() * (Vec3::X * engine * (deep + SPIGOT / 2.0))
                }
                CoolerLayout::Side => tank + Vec3::Y * (up + SPIGOT / 2.0),
                _ => tank + (tank - at).normalize_or(Vec3::X) * (0.015 + SPIGOT / 2.0),
            };
            [out(one), out(other)]
        })
        .collect()
}

/// A solid called `name` as a pipe of the intake has to be clear of it: a little less of what it goes
/// onto, whose ends are round in the check. None: the pipe's own end is on it.
#[cfg(any(test, server))]
pub(super) fn round(name: &str, solid: Solid) -> Option<Solid> {
    let by = match name {
        _ if name.ends_with("intercooler") => 0.045,
        "intake manifold" => 0.03,
        COMPRESSOR => 0.02,
        "throttle body" => return None,
        _ => return Some(solid),
    };
    Some(match solid {
        Solid::Box { pose, size } => Solid::Box {
            pose,
            size: (size - Vec3::splat(2.0 * by)).max(Vec3::splat(0.005)),
        },
        Solid::Cylinder { from, to, radius } => {
            let along = (to - from).normalize_or_zero() * by.min(0.4 * from.distance(to));
            Solid::Cylinder {
                from: from + along,
                to: to - along,
                radius: radius - by,
            }
        }
        other => other,
    })
}

/// What a pipe laid into `stage`'s place of `car` has to be clear of besides what's bolted in the car:
/// the pipes that aren't its own system's, and of its own those it doesn't go onto; and for an intake
/// the hot side and the compressors.
#[cfg(any(test, server))]
pub(super) fn beside(
    catalogue: &Shared,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
    stage: Stage,
) -> Vec<(super::Pieces, f32)> {
    let air = stage.takes_air();
    let pipes = [true, false].map(|air| super::exhaust::piping(catalogue, car, air));
    let mut solids: Vec<(Solid, f32)> = (pipes.iter().flatten())
        .filter(|(other, ..)| match other.takes_air() == air {
            // (The exhaust's follow each other; a filter and a pipe past the compressor don't.)
            true => air && *other != stage && other.charged() != stage.charged(),
            false => true,
        })
        .flat_map(|(.., part)| part.pipes.iter().map(|pipe| (solid(pipe), 0.004)))
        .collect();
    if air {
        let hot = super::exhaust::collectors(catalogue, chassis, car, hardware);
        solids.extend(hot.into_iter().map(|(_, _, solid)| (solid, 0.01)));
        solids.extend(super::fit::manifold(catalogue, car));
        let housings = housings(catalogue, chassis, car, hardware);
        let housings = housings
            .into_iter()
            .filter_map(|(_, name, solid)| round(name, solid));
        solids.extend(housings.map(|solid| (solid, 0.0)));
    }
    (solids.into_iter())
        .map(|(solid, margin)| (super::Pieces::of(&solid), margin))
        .collect()
}

/// What a pipe of tube in `stage`'s place of `car` goes from and to: what's there, or why there's
/// nothing for it.
pub fn ends(
    catalogue: &Catalogue,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
    stage: Stage,
) -> Result<(Vec<Opening>, Vec<Opening>), String> {
    let mouths = mouths(catalogue, chassis, car, hardware);
    let throttle = (mouths.throttle).ok_or("The engine needs a throttle body first")?;
    let parts = parts(catalogue, car);
    let of = |stage: Stage, n: usize| -> Vec<Opening> {
        (parts.iter().filter(|(at, ..)| *at == stage))
            .flat_map(|(.., part)| part.pipes.iter().map(|pipe| pipe.end(n)))
            .filter(|end| end.end != End::Weld && !end.end.open())
            .collect()
    };
    let compressors = &mouths.compressors;
    if stage == Stage::Inlet {
        let from = of(Stage::Filter, 1);
        let to = match compressors.is_empty() {
            true => vec![throttle],
            false => compressors.iter().map(|made| made.inlet).collect(),
        };
        return match from.is_empty() {
            true => Err("It starts at an air filter, and there's none".into()),
            false => Ok((from, to)),
        };
    }
    if compressors.is_empty() {
        return Err(
            "Without a turbo or a supercharger there's nothing to charge the engine".into(),
        );
    }
    let outlets: Vec<Opening> = compressors.iter().map(|made| made.outlet).collect();
    let cores = cores(catalogue, chassis, car);
    if cores.is_empty() {
        // One pipe, all the way; or two that meet.
        return Ok(match stage {
            Stage::Hot => match of(Stage::Cold, 0) {
                next if next.is_empty() => (outlets, vec![throttle]),
                next => (outlets, next),
            },
            _ => match of(Stage::Hot, 1) {
                before if before.is_empty() => (outlets, vec![throttle]),
                before => (before, vec![throttle]),
            },
        });
    }
    // Of a core's two ports the one by the compressor is the hot pipe's, unless the other pipe has it.
    let near = |ends: &[Opening], port: &Opening| {
        (ends.iter())
            .map(|end| at(end.at).distance(at(port.at)))
            .fold(f32::INFINITY, f32::min)
    };
    let taken = [of(Stage::Hot, 1), of(Stage::Cold, 0)];
    let mut hot = Vec::new();
    let mut cold = Vec::new();
    for core in &cores {
        let [a, b] = [0, 1].map(|n| core.end(n));
        let by_the_other = |ends: &[Opening], port: &Opening| near(ends, port) < 0.05;
        let throttle = std::slice::from_ref(&throttle);
        let a_is_hot = match stage {
            Stage::Hot if by_the_other(&taken[1], &a) => false,
            Stage::Hot if by_the_other(&taken[1], &b) => true,
            Stage::Cold if by_the_other(&taken[0], &a) => true,
            Stage::Cold if by_the_other(&taken[0], &b) => false,
            _ => near(&outlets, &a) + near(throttle, &b) <= near(&outlets, &b) + near(throttle, &a),
        };
        let (one, other) = if a_is_hot { (a, b) } else { (b, a) };
        hot.push(one);
        cold.push(other);
    }
    Ok(match stage {
        Stage::Hot => (outlets, hot),
        _ => (cold, vec![throttle]),
    })
}

/// The intake's parts on `car`, filter first: each one's place, the slot it's in, the part.
pub fn parts<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
) -> Vec<(Stage, usize, &'a Item, &'a Piping)> {
    super::exhaust::piping(catalogue, car, true)
}

/// What the intake of `car` comes to, its parts by their places in `parts`. None without a throttle to
/// draw the air: the engine can't run.
pub fn breath(
    catalogue: &Catalogue,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
) -> Option<Breath> {
    let mouths = mouths(catalogue, chassis, car, hardware);
    let throttle = mouths.throttle?;
    let laid: Vec<(Stage, &Piping)> = (parts(catalogue, car).iter())
        .map(|(stage, _, _, part)| (*stage, *part))
        .collect();
    let inlets: Vec<Opening> = match mouths.compressors.is_empty() {
        true => vec![throttle],
        false => mouths.compressors.iter().map(|made| made.inlet).collect(),
    };
    let mut breath = drawn(&inlets, &laid, &chassis.fresh)?;
    if !mouths.compressors.is_empty() {
        let outlets: Vec<Opening> = mouths.compressors.iter().map(|made| made.outlet).collect();
        let cores = cores(catalogue, chassis, car);
        breath.charge = Some(charged(&outlets, &laid, &cores, &throttle));
    }
    Some(breath)
}

/// Where the intake of `car`, which comes to `breath`, is open: the slot (of the car's) that's empty or
/// holds the part that doesn't go on, and what to say there.
pub fn gaps(catalogue: &Catalogue, car: &Item, breath: &Breath) -> Vec<(Option<usize>, String)> {
    let laid = parts(catalogue, car);
    let slots = &car.def(catalogue).slots;
    let slot_of = |stage: Stage| (slots.iter()).position(|slot| slot.kind == Kind::Piping(stage));
    let empty = |stage: Stage| slot_of(stage).filter(|slot| car.slots[*slot].is_none());
    let mut said: Vec<(Option<usize>, String)> = Vec::new();
    let mut say = |slot: Option<usize>, says: String| {
        if !said.iter().any(|(_, other)| *other == says) {
            said.push((slot, says));
        }
    };
    let charge = breath.charge.as_ref();
    let to = if charge.is_some() {
        "compressor"
    } else {
        "throttle"
    };
    for gap in &breath.gaps {
        let this = gap
            .after
            .and_then(|n| laid.get(n))
            .map(|(stage, ..)| *stage);
        let next = (gap.next).and_then(|(n, why)| Some((laid.get(n)?, why)));
        match (this, next) {
            // (Back from the engine: the pipe comes first.)
            (None, _) if empty(Stage::Inlet).is_some() => say(
                empty(Stage::Inlet),
                format!("No inlet pipe: the {to} draws the bay's hot air, unfiltered"),
            ),
            (Some(Stage::Inlet), _) if empty(Stage::Filter).is_some() => say(
                empty(Stage::Filter),
                "No air filter: the engine draws unfiltered air".into(),
            ),
            (this, Some(((stage, slot, ..), why))) => {
                let this = this.map_or(to, Stage::name);
                let says = why.says(this, stage.name());
                say(
                    Some(*slot),
                    format!("{says}. The engine draws the bay's hot air there"),
                );
            }
            (this, None) => {
                let slot = this.and_then(slot_of);
                let this = this.map_or(to, Stage::name);
                say(
                    slot,
                    format!("Nothing goes on the {this}: the engine draws the bay's hot air there"),
                );
            }
        }
    }
    const LOST: &str = "no boost gets to the engine";
    if let Some(charge) = charge.filter(|charge| !charge.whole) {
        let cooler = "intercooler";
        for gap in &charge.gaps {
            let named = |n: usize| laid.get(n).map_or(cooler, |(stage, ..)| stage.name());
            let this = gap.after.map(named);
            let missing = match this {
                None => empty(Stage::Hot),
                Some(name) if name == cooler => empty(Stage::Cold).or(empty(Stage::Hot)),
                _ => None,
            };
            let named_slot = |n: usize| laid.get(n).map(|(_, slot, ..)| *slot);
            match (missing, gap.next) {
                (Some(slot), _) => {
                    let Kind::Piping(stage) = slots[slot].kind else {
                        continue;
                    };
                    say(Some(slot), format!("No {}: {LOST}", stage.name()));
                }
                (None, Some((n, why))) => {
                    let says = why.says(this.unwrap_or("compressor"), named(n));
                    let slot = named_slot(n).or(gap.after.and_then(named_slot));
                    say(slot, format!("{says}: {LOST}"));
                }
                (None, None) => {
                    let slot = gap.after.and_then(named_slot);
                    let this = this.unwrap_or("compressor");
                    say(slot, format!("Nothing goes on after the {this}: {LOST}"));
                }
            }
        }
        if charge.gaps.is_empty() {
            say(empty(Stage::Hot), format!("No hot charge pipe: {LOST}"));
        }
    }
    said
}

/// Whether the mouth of the intake at `mm` gets outside air in a car of `chassis`: near which of its
/// places for it.
pub fn outside(chassis: &Chassis, mm: [f32; 3]) -> bool {
    (chassis.fresh.iter()).any(|spot| at(mm).distance(Vec3::from(spot.at)) <= spot.reach)
}
