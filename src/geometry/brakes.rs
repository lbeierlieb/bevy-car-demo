//! The room the brakes' parts take, of their figures: what's checked (`fit`) and what's drawn
//! (`rims`, `mechanicals`) is the same.
//!
//! A caliper is about the point its knuckle has for it (`MOUNT`), behind the axle, a disc about
//! the hub's face, both with x out of the car. A booster and a master cylinder have x pointing out
//! of the wall they're bolted to.

use bevy::prelude::*;

use super::{Pose, Shape, Solid};
use crate::physics::brakes::{Booster, Caliper, Cast, Disc, Master};

/// Where a knuckle holds the caliper, from the middle of its bearing (m).
pub const MOUNT: Vec3 = Vec3::new(-0.02, 0.0, 0.09);
/// How many flat pieces a caliper's bow along the disc is made of.
const PIECES: usize = 3;
/// What's left between a caliper and its disc, and a drum and its plate (m).
const GAP: f32 = 0.001;
/// How far a hat stands out round the hub's studs (m), and round a centre lock's middle.
const ROUND_STUDS: f32 = 0.014;
/// How thick a backing plate is, and how far it stands out past its drum's inside (m).
const PLATE: f32 = 0.005;
const PLATE_OVER: f32 = 0.008;
/// How big the hole in a backing plate is, against its drum.
const PLATE_HOLE: f32 = 0.8;
/// How long a master cylinder is, and its wall round the bore (m).
const MASTER: f32 = 0.13;
const MASTER_WALL: f32 = 0.007;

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

/// Which piece of a caliper a solid is: its half to the car's middle, its half by the wheel, what
/// joins them over the disc's edge; a drum's plate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Inside,
    Outside,
    Bridge,
    Plate,
}

/// A caliper's pieces, or a drum's backing plate, about the knuckle's bearing.
pub fn caliper_pieces(made: &Caliper) -> Vec<(Piece, Solid)> {
    let (radius, at) = (m(made.takes[0]) / 2.0, m(made.at));
    if made.drum() {
        // (The hub turns in a hole in its middle.)
        let plate = Solid::Ring {
            from: Vec3::X * (at - GAP - PLATE),
            to: Vec3::X * (at - GAP),
            inner: PLATE_HOLE * radius,
            outer: radius + PLATE_OVER,
        };
        return vec![(Piece::Plate, plate)];
    }
    let half = m(made.takes[1]) / 2.0;
    let (inner, outer) = (radius - m(made.pad) - 0.004, radius + m(made.body.over));
    let turn = m(made.body.long) / radius / PIECES as f32;
    let mut pieces = Vec::new();
    for n in 0..PIECES {
        let angle = (n as f32 - (PIECES - 1) as f32 / 2.0) * turn;
        // Out from the axle, back at the middle one.
        let out = Vec3::new(0.0, crate::maths::sin(angle), crate::maths::cos(angle));
        let axes = Mat3::from_cols(Vec3::X, out.cross(Vec3::X), out);
        let wide = 2.0 * outer * crate::maths::tan(turn / 2.0);
        let mut add = |piece, x: [f32; 2], r: [f32; 2]| {
            let at = Vec3::X * (at + (x[0] + x[1]) / 2.0) + out * ((r[0] + r[1]) / 2.0);
            let pose = Pose { at, axes };
            let size = Vec3::new(x[1] - x[0], wide, r[1] - r[0]);
            pieces.push((piece, Solid::Box { pose, size }));
        };
        let (inside, outside) = (m(made.body.inside), m(made.body.outside));
        add(Piece::Inside, [-half - inside, -half - GAP], [inner, outer]);
        add(Piece::Outside, [half + GAP, half + outside], [inner, outer]);
        add(Piece::Bridge, [-half, half], [radius + 0.003, outer]);
    }
    pieces
}

/// The room a caliper takes, about the point its knuckle has for it.
pub fn caliper(made: &Caliper) -> Vec<Shape> {
    let name = match made.drum() {
        true => "brake's backing plate",
        false => "brake caliper",
    };
    let here = Pose::shifted(-MOUNT);
    (caliper_pieces(made).into_iter())
        .map(|(_, solid)| shape(name, solid.placed(&here)))
        .collect()
}

/// How wide round the hub's middle a disc's hat is (m, the radius).
pub fn hat(made: &Disc) -> f32 {
    let studs = f32::from(made.bolts.circle) / 10_000.0;
    studs.max(m(made.bore)) / 2.0 + ROUND_STUDS
}

/// How far a drum's outside is from the axle (m): its wall, and its ribs.
pub fn drum_outside(made: &Disc) -> f32 {
    match made.cast {
        Cast::Drum { wall } => m(made.diameter / 2.0 + wall),
        _ => m(made.diameter) / 2.0,
    }
}

/// The room a disc or a drum takes, about the middle of the hub's face.
pub fn disc(made: &Disc) -> Vec<Shape> {
    let cylinder = |from: f32, radius: f32| Solid::Cylinder {
        from: Vec3::X * from,
        to: Vec3::ZERO,
        radius,
    };
    if made.drum() {
        let deep = -m(made.thickness);
        return vec![shape("brake drum", cylinder(deep, drum_outside(made)))];
    }
    let (middle, half) = (-m(made.depth), m(made.thickness) / 2.0);
    vec![
        shape(
            "brake disc",
            Solid::Ring {
                from: Vec3::X * (middle - half),
                to: Vec3::X * (middle + half),
                inner: hat(made),
                outer: m(made.diameter) / 2.0,
            },
        ),
        shape("brake disc", cylinder(middle, hat(made))),
    ]
}

/// The room a booster takes, out of the wall it's on.
pub fn booster(made: &Booster) -> Vec<Shape> {
    let solid = Solid::Cylinder {
        from: Vec3::ZERO,
        to: Vec3::X * m(made.depth),
        radius: m(made.diameter) / 2.0,
    };
    vec![shape("brake booster", solid)]
}

/// The room a master cylinder takes, out of what it's bolted to: it, and the fluid's reservoir on
/// it (y is up).
pub fn master_cylinder(made: &Master) -> Vec<Shape> {
    let radius = m(made.bore) / 2.0 + MASTER_WALL;
    let tank = Vec3::new(0.09, 0.05, 0.06);
    vec![
        shape(
            "brake master cylinder",
            Solid::Cylinder {
                from: Vec3::ZERO,
                to: Vec3::X * MASTER,
                radius,
            },
        ),
        shape(
            "brake fluid reservoir",
            Solid::cuboid(Vec3::new(MASTER / 2.0, radius + tank.y / 2.0, 0.0), tank),
        ),
    ]
}

/// Where a shell has the point `at` (`Chassis::brakes_at`), in its body's design frame.
pub fn on_the_shell(at: [f32; 3], wheelbase: f32) -> Pose {
    let [along, up, left] = at;
    let at = Vec3::new(-left, up, along - wheelbase / 2.0);
    Pose::new(at, Vec3::NEG_Z, Vec3::Y).unwrap_or(Pose::shifted(at))
}
