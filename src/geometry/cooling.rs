//! The room a radiator, its fans and an intercooler take, of their figures, and where a shell has
//! them (`chassis::CoolingPlaces`): what's checked (`fit`) and what's drawn (`mechanicals`) is the
//! same.
//!
//! A core's frame has its origin under the middle of its foot, x right, y up, z back (a pair's is
//! between them); fans' is the middle of the radiator's back.

use bevy::prelude::*;

use super::{Point, Pose, Shape, Solid};
use crate::chassis::{Chassis, CoolingPlaces};
use crate::physics::cooling::{Cooler, Core, Fans, Layout, Radiator};

/// The interface a shell has for its radiator.
pub const RADIATOR: &str = "radiator";
/// How wide the tanks at a core's ends are (m).
const TANK: f32 = 0.03;
/// How far ahead of the radiator's middle a front-mount intercooler's is (m).
const AHEAD: f32 = 0.08;
/// How thick the radiator support and the crash bar are (m).
const FRAME: f32 = 0.03;
const CRASH_BAR: f32 = 0.05;
/// How deep the shroud a fan turns in is, against all of it.
const SHROUD: f32 = 0.45;

fn m(mm: f32) -> f32 {
    mm / 1000.0
}

fn shape(name: &str, solid: Solid) -> Shape {
    Shape {
        name: name.into(),
        solid,
        margin: 0.0,
    }
}

/// Where the middles of one or a pair `apart` mm are (their foot's), each turned `turned` degrees
/// with its back outwards.
fn each(apart: f32, turned: f32) -> impl Iterator<Item = Pose> {
    let sides: &[f32] = if apart > 0.0 { &[-1.0, 1.0] } else { &[0.0] };
    sides.iter().map(move |side| {
        let at = Vec3::X * *side * m(apart) / 2.0;
        // (One alone turns to the right.)
        let out = if *side < 0.0 { -1.0 } else { 1.0 };
        let turned = turned.to_radians();
        let right = Vec3::new(
            crate::maths::cos(turned),
            0.0,
            -out * crate::maths::sin(turned),
        );
        Pose::new(at, right, Vec3::Y).unwrap_or(Pose::shifted(at))
    })
}

/// Each core, and the tanks at its two ends.
pub fn core(made: &Core) -> Vec<[Solid; 3]> {
    let size = Vec3::new(m(made.width), m(made.height), m(made.thickness));
    let tank = Vec3::new(TANK, size.y, size.z);
    let end = Vec3::X * (size.x + TANK) / 2.0;
    let middle = Vec3::Y * size.y / 2.0;
    each(made.apart, made.turned)
        .map(|there| {
            [
                Solid::cuboid(middle, size),
                Solid::cuboid(middle - end, tank),
                Solid::cuboid(middle + end, tank),
            ]
            .map(|solid| solid.placed(&there))
        })
        .collect()
}

/// The room of cores with their tanks, called `name`.
fn room(name: &str, made: &Core) -> Vec<Shape> {
    let size = Vec3::new(
        m(made.width) + 2.0 * TANK,
        m(made.height),
        m(made.thickness),
    );
    let core = Solid::cuboid(Vec3::Y * size.y / 2.0, size);
    each(made.apart, made.turned)
        .map(|there| shape(name, core.placed(&there)))
        .collect()
}

pub fn radiator(made: &Radiator) -> Vec<Shape> {
    room("radiator", &made.core)
}

pub fn intercooler(made: &Cooler) -> Vec<Shape> {
    room("intercooler", &made.core)
}

/// Where a radiator's fans go, on its back.
pub fn back(made: &Radiator) -> Pose {
    Pose::shifted(Vec3::new(
        0.0,
        m(made.core.height) / 2.0,
        m(made.core.thickness) / 2.0,
    ))
}

/// Each fan: its shroud, and the motor behind it.
pub fn fan(made: &Fans) -> Vec<[Solid; 2]> {
    let (radius, deep) = (m(made.diameter) / 2.0, m(made.deep));
    let along = |from: f32, to: f32, radius: f32| Solid::Cylinder {
        from: Vec3::Z * from,
        to: Vec3::Z * to,
        radius,
    };
    let shroud = SHROUD * deep;
    each(made.apart, made.turned)
        .map(|there| {
            [
                along(0.0, shroud, radius).placed(&there),
                along(shroud, deep, 0.35 * radius).placed(&there),
            ]
        })
        .collect()
}

pub fn fans(made: &Fans) -> Vec<Shape> {
    (fan(made).into_iter().flatten())
        .map(|solid| shape("radiator fan", solid))
        .collect()
}

/// `place` (`CoolingPlaces`) in the body's design frame.
fn at(place: [f32; 3], wheelbase: f32) -> Vec3 {
    let [along, up, left] = place;
    Vec3::new(-left, up, along - wheelbase / 2.0)
}

/// The radiator's place, leaning as it does there.
pub fn radiator_at(made: &CoolingPlaces, wheelbase: f32) -> Pose {
    let lean = made.leans.to_radians();
    let up = Vec3::new(0.0, crate::maths::cos(lean), -crate::maths::sin(lean));
    let at = at(made.radiator, wheelbase);
    Pose::new(at, Vec3::X, up).unwrap_or(Pose::shifted(at))
}

/// An intercooler of `layout`'s, if the shell has one: ahead of the radiator, lying over the
/// engine, or in a corner.
pub fn cooler_at(made: &CoolingPlaces, wheelbase: f32, layout: Layout) -> Option<Pose> {
    match layout {
        Layout::Front => {
            made.support?;
            let radiator = radiator_at(made, wheelbase);
            Some(radiator.then(&Pose::shifted(Vec3::NEG_Z * AHEAD)))
        }
        Layout::Top => Pose::new(at(made.top?, wheelbase), Vec3::X, Vec3::NEG_Z),
        Layout::Side => {
            let at = at(made.side?, wheelbase);
            let lean = made.side_leans.to_radians();
            let (sin, cos) = (crate::maths::sin(lean), crate::maths::cos(lean));
            let inwards = -at.x.signum() * sin;
            let (right, up) = (Vec3::new(cos, -inwards, 0.0), Vec3::new(inwards, cos, 0.0));
            Pose::new(at, right, up)
        }
    }
}

/// The radiator support round the radiator, and the crash bar ahead of it.
pub fn support(made: &CoolingPlaces, wheelbase: f32) -> Vec<Shape> {
    let Some([wide, high, ahead]) = made.support else {
        return Vec::new();
    };
    let foot = radiator_at(made, wheelbase);
    let bar = |at: Vec3, size: Vec3| Solid::cuboid(at, size).placed(&foot);
    let side = Vec3::new(FRAME, high, FRAME);
    let across = Vec3::new(wide + 2.0 * FRAME, FRAME, FRAME);
    let mut out = Vec::new();
    for x in [-1.0, 1.0] {
        let at = Vec3::new(x * (wide + FRAME) / 2.0, high / 2.0, 0.0);
        out.push(shape("radiator support", bar(at, side)));
    }
    for y in [-FRAME / 2.0, high + FRAME / 2.0] {
        out.push(shape("radiator support", bar(Vec3::Y * y, across)));
    }
    let front = Vec3::new(0.0, high / 2.0, -ahead - CRASH_BAR / 2.0);
    out.push(shape(
        "crash bar",
        bar(front, Vec3::new(wide, high / 2.0, CRASH_BAR)),
    ));
    out
}

/// The points a shell has for its cooling.
pub fn points(chassis: &Chassis) -> Vec<Point> {
    let (made, wheelbase) = (&chassis.cooling, chassis.wheelbase);
    let point = |interface: &str, pose: Pose| Point {
        name: interface.into(),
        interface: Some(interface.into()),
        pose,
        opening: None,
    };
    let coolers = (Layout::ALL.into_iter()).filter_map(|layout| {
        Some(point(
            layout.interface(),
            cooler_at(made, wheelbase, layout)?,
        ))
    });
    std::iter::once(point(RADIATOR, radiator_at(made, wheelbase)))
        .chain(coolers)
        .collect()
}
