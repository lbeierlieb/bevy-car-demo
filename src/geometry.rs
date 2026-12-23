//! The geometry of parts: where they connect (`Point`), the room they take as simple solids
//! (`Solid`: boxes, cylinders, hollow ones, tubes along a path, and walls), and how far two of
//! them are apart or into each other (`apart`).
//!
//! A part's geometry (`Geometry`) is in its own frame (m; x right, y up, z back) and stands in
//! its file (`catalogue::files`) or is made of its figures: an engine's and a gearbox's
//! (`engine`, which `mechanicals` draws them by too). The server alone has it
//! (`Catalogue::geometry`, never in the catalogue's message): it puts a car's parts where they
//! connect and says what hits what (`fit`). The game is only told the solids that hit
//! (`Fit`), and draws them (`view`).

use bevy::prelude::*;

use crate::net::wire::{LongText, Reader, Wire, fields, tagged};

pub mod brakes;
pub mod cooling;
pub mod engine;
pub mod exhaust;
#[cfg(any(test, server))]
pub mod fit;
pub mod intake;
pub mod shafts;
pub mod suspension;
pub mod view;
#[cfg(any(test, server))]
pub mod wheels;

/// How deep a wall is behind its face (m): what's come through it is still in it.
const BEHIND: f32 = 0.4;
/// How many staves a ring is made of.
pub(crate) const STAVES: usize = 20;

/// Where something is and which way it lies: its frame's origin and axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: Vec3,
    pub axes: Mat3,
}

impl Pose {
    pub const HERE: Pose = Pose {
        at: Vec3::ZERO,
        axes: Mat3::IDENTITY,
    };

    /// At `at`, x along `to` and y as near `up` as it can be (none: they're along each other).
    pub fn new(at: Vec3, to: Vec3, up: Vec3) -> Option<Self> {
        let x = to.try_normalize()?;
        let y = (up - x * up.dot(x)).try_normalize()?;
        Some(Self {
            at,
            axes: Mat3::from_cols(x, y, x.cross(y)),
        })
    }

    pub fn shifted(at: Vec3) -> Self {
        Self { at, ..Self::HERE }
    }

    /// At `at`, for the left one of a pair: x the other way, y and z as they are, so what's in
    /// it is the right one's mirror image.
    #[cfg(any(test, server))]
    pub fn mirrored(at: Vec3) -> Self {
        Self {
            at,
            axes: Mat3::from_cols(Vec3::NEG_X, Vec3::Y, Vec3::Z),
        }
    }

    /// `inner`, given in this frame, in the frame this one is given in.
    pub fn then(&self, inner: &Pose) -> Pose {
        Pose {
            at: self.point(inner.at),
            axes: self.axes * inner.axes,
        }
    }

    /// The frame that, `then` this one, is where it started.
    pub fn back(&self) -> Pose {
        let axes = self.axes.transpose();
        Pose {
            at: axes * -self.at,
            axes,
        }
    }

    pub fn point(&self, p: Vec3) -> Vec3 {
        self.at + self.axes * p
    }
}

/// A connection point: where something joins the part, and which way: x (`pose`) points from
/// the part it's on into what joins it there. Both parts' points are the same one place once
/// joined, their axes alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub name: String,
    /// What meets there: the mount of the slot whose part joins there (`SlotDef::mount`), or
    /// one another part of the car is held by. None: only a place (an exhaust hanger).
    pub interface: Option<String>,
    pub pose: Pose,
    /// An opening in a panel there: how wide and how high (m), x pointing out through it.
    pub opening: Option<[f32; 2]>,
}

/// A simple solid.
#[derive(Clone, Debug, PartialEq)]
pub enum Solid {
    /// As long as `size` along each of `pose`'s axes, about its middle.
    Box {
        pose: Pose,
        size: Vec3,
    },
    Cylinder {
        from: Vec3,
        to: Vec3,
        radius: f32,
    },
    /// A cylinder hollow inside `inner`, open at both ends (a rim, a tire).
    Ring {
        from: Vec3,
        to: Vec3,
        inner: f32,
        outer: f32,
    },
    /// Round, along a path, its corners and ends round too.
    Tube {
        path: Vec<Vec3>,
        radius: f32,
    },
    /// A wall's face about `pose`'s origin, x pointing out of the wall into the free room, as
    /// wide (z) and high (y) as `size`. Whatever is behind it is in the wall.
    Wall {
        pose: Pose,
        size: [f32; 2],
    },
}

impl Solid {
    pub fn cuboid(at: Vec3, size: Vec3) -> Self {
        Solid::Box {
            pose: Pose::shifted(at),
            size,
        }
    }

    /// The same solid, given in `pose`'s frame, in the frame that one is given in.
    pub fn placed(&self, pose: &Pose) -> Solid {
        match self {
            Solid::Box { pose: at, size } => Solid::Box {
                pose: righted(pose.then(at)),
                size: *size,
            },
            Solid::Ring {
                from,
                to,
                inner,
                outer,
            } => Solid::Ring {
                from: pose.point(*from),
                to: pose.point(*to),
                inner: *inner,
                outer: *outer,
            },
            Solid::Cylinder { from, to, radius } => Solid::Cylinder {
                from: pose.point(*from),
                to: pose.point(*to),
                radius: *radius,
            },
            Solid::Tube { path, radius } => Solid::Tube {
                path: path.iter().map(|&p| pose.point(p)).collect(),
                radius: *radius,
            },
            Solid::Wall { pose: at, size } => Solid::Wall {
                pose: righted(pose.then(at)),
                size: *size,
            },
        }
    }

    /// Its middle.
    pub fn middle(&self) -> Vec3 {
        match self {
            Solid::Box { pose, .. } | Solid::Wall { pose, .. } => pose.at,
            Solid::Cylinder { from, to, .. } | Solid::Ring { from, to, .. } => (from + to) / 2.0,
            Solid::Tube { path, .. } => path.iter().sum::<Vec3>() / path.len().max(1) as f32,
        }
    }

    /// The convex pieces it's made of.
    fn pieces(&self) -> Vec<Convex> {
        let rod = |from: Vec3, to: Vec3| {
            let along = to - from;
            let axis = along.try_normalize().unwrap_or(Vec3::Y);
            let side = axis.any_orthonormal_vector();
            Convex {
                centre: (from + to) / 2.0,
                axes: [axis, side, axis.cross(side)],
                half: Vec3::new(along.length() / 2.0, 0.0, 0.0),
                disc: 0.0,
                ball: 0.0,
            }
        };
        match self {
            Solid::Box { pose, size } => vec![Convex {
                centre: pose.at,
                axes: columns(&pose.axes),
                half: *size / 2.0,
                disc: 0.0,
                ball: 0.0,
            }],
            Solid::Cylinder { from, to, radius } => vec![Convex {
                disc: *radius,
                ..rod(*from, *to)
            }],
            // (A stave each, a box, its outside flat over the ring's: they stand past it by a
            // hair.)
            Solid::Ring {
                from,
                to,
                inner,
                outer,
            } => {
                let along = *to - *from;
                let axis = along.try_normalize().unwrap_or(Vec3::Y);
                let (u, v) = {
                    let u = axis.any_orthonormal_vector();
                    (u, axis.cross(u))
                };
                let half = std::f32::consts::PI / STAVES as f32;
                let (thick, wide) = ((outer - inner) / 2.0, outer * crate::maths::tan(half));
                (0..STAVES)
                    .map(|n| {
                        let turn = 2.0 * half * n as f32;
                        let out = u * crate::maths::cos(turn) + v * crate::maths::sin(turn);
                        Convex {
                            centre: (*from + *to) / 2.0 + out * (inner + outer) / 2.0,
                            axes: [axis, out, axis.cross(out)],
                            half: Vec3::new(along.length() / 2.0, thick, wide),
                            disc: 0.0,
                            ball: 0.0,
                        }
                    })
                    .collect()
            }
            Solid::Tube { path, radius } => (path.windows(2))
                .map(|pair| Convex {
                    ball: *radius,
                    ..rod(pair[0], pair[1])
                })
                .collect(),
            Solid::Wall { pose, size } => vec![Convex {
                centre: pose.at - pose.axes.x_axis * (BEHIND / 2.0),
                axes: columns(&pose.axes),
                half: Vec3::new(BEHIND, size[1], size[0]) / 2.0,
                disc: 0.0,
                ball: 0.0,
            }],
        }
    }

    /// The box round it, along the axes: its lowest and highest corner (a wall's with what's
    /// behind its face).
    pub fn bounds(&self) -> [Vec3; 2] {
        round_all(self.pieces().iter().map(Convex::bounds))
    }
}

/// The box round all of `boxes`.
fn round_all(boxes: impl Iterator<Item = [Vec3; 2]>) -> [Vec3; 2] {
    boxes.fold([Vec3::MAX, Vec3::MIN], |[low, high], [a, b]| {
        [low.min(a), high.max(b)]
    })
}

/// A solid taken apart into its convex pieces, for many looks at what's near it (`fit::check`).
#[cfg(any(test, server))]
#[derive(Clone)]
pub(crate) struct Pieces {
    all: Vec<(Convex, [Vec3; 2])>,
    /// The box round them.
    pub bounds: [Vec3; 2],
}

#[cfg(any(test, server))]
impl Pieces {
    pub fn of(solid: &Solid) -> Self {
        let all: Vec<_> = (solid.pieces().into_iter())
            .map(|piece| {
                let bounds = piece.bounds();
                (piece, bounds)
            })
            .collect();
        let bounds = round_all(all.iter().map(|(_, bounds)| *bounds));
        Self { all, bounds }
    }

    /// How far `self` and `other` are apart, as `apart` has it, if that's `room` (m) at most: of the
    /// pieces only those whose boxes are that near each other are measured.
    pub fn apart_within(&self, other: &Pieces, room: f32) -> Option<f32> {
        if !near(&self.bounds, &other.bounds, room) {
            return None;
        }
        (self.all.iter())
            .filter(|(_, bounds)| near(bounds, &other.bounds, room))
            .flat_map(|(a, bounds)| {
                (other.all.iter())
                    .filter(move |(_, others)| near(bounds, others, room))
                    .map(move |(b, _)| between(a, b))
            })
            .reduce(f32::min)
    }
}

/// Whether two boxes are no more than `room` (m) apart along any axis.
#[cfg(any(test, server))]
fn near([low, high]: &[Vec3; 2], [others_low, others_high]: &[Vec3; 2], room: f32) -> bool {
    let room = Vec3::splat(room);
    (*low - room).cmple(*others_high).all() && (*others_low - room).cmple(*high).all()
}

/// `pose` turned the right way round where it's a mirror image (`Pose::mirrored`), for what's
/// alike on both sides of its z axis.
fn righted(pose: Pose) -> Pose {
    let mut pose = pose;
    if pose.axes.determinant() < 0.0 {
        pose.axes.z_axis = -pose.axes.z_axis;
    }
    pose
}

pub(crate) fn columns(axes: &Mat3) -> [Vec3; 3] {
    [axes.x_axis, axes.y_axis, axes.z_axis]
}

/// A box of `half` its size along `axes`, with a disc across the first axis (`disc`, its
/// radius: then it's a cylinder) or a ball (`ball`: then a rod round all over) rolled round it.
#[derive(Clone)]
pub(crate) struct Convex {
    centre: Vec3,
    axes: [Vec3; 3],
    half: Vec3,
    disc: f32,
    ball: f32,
}

impl Convex {
    /// How far it reaches from its middle along `way` (of length 1).
    fn reach(&self, way: Vec3) -> f32 {
        let across = self.axes.map(|axis| axis.dot(way));
        let square = (1.0 - across[0] * across[0]).max(0.0);
        across[0].abs() * self.half.x
            + across[1].abs() * self.half.y
            + across[2].abs() * self.half.z
            + self.disc * square.sqrt()
            + self.ball
    }

    /// The box round it, along the axes.
    fn bounds(&self) -> [Vec3; 2] {
        let reach = Vec3::new(
            self.reach(Vec3::X),
            self.reach(Vec3::Y),
            self.reach(Vec3::Z),
        );
        [self.centre - reach, self.centre + reach]
    }

    fn round(&self) -> bool {
        self.disc > 0.0 || self.ball > 0.0
    }

    /// Its corners (a rod's or a cylinder's: the ends of its middle line).
    fn corners(&self) -> impl Iterator<Item = Vec3> + '_ {
        let signs: &[Vec3] = if self.round() {
            &[Vec3::X, Vec3::NEG_X]
        } else {
            &CORNERS
        };
        signs.iter().map(|sign| {
            let out = *sign * self.half;
            self.centre + self.axes[0] * out.x + self.axes[1] * out.y + self.axes[2] * out.z
        })
    }
}

const CORNERS: [Vec3; 8] = [
    Vec3::new(1.0, 1.0, 1.0),
    Vec3::new(1.0, 1.0, -1.0),
    Vec3::new(1.0, -1.0, 1.0),
    Vec3::new(1.0, -1.0, -1.0),
    Vec3::new(-1.0, 1.0, 1.0),
    Vec3::new(-1.0, 1.0, -1.0),
    Vec3::new(-1.0, -1.0, 1.0),
    Vec3::new(-1.0, -1.0, -1.0),
];

/// How far apart `a` and `b` are (m); less than nothing: how far into each other, the least
/// that parts them again. Apart, it's never more than it really is, and less only past two
/// corners or edges that aren't side by side.
pub fn apart(a: &Solid, b: &Solid) -> f32 {
    let others = b.pieces();
    (a.pieces().iter())
        .flat_map(|a| others.iter().map(|b| between(a, b)))
        .fold(f32::MAX, f32::min)
}

/// `apart` for two convex pieces, by the ways that can part them (the separating axis theorem):
/// the faces' normals, across every two edges, and from a round one's middle line to the
/// other's corners.
fn between(a: &Convex, b: &Convex) -> f32 {
    let line = b.centre - a.centre;
    let mut most = f32::MIN;
    let mut way = |way: Vec3| {
        if let Some(way) = way.try_normalize() {
            most = most.max(way.dot(line).abs() - a.reach(way) - b.reach(way));
        }
    };
    let edges = |c: &Convex| if c.round() { 1 } else { 3 };
    for c in [a, b] {
        c.axes[..edges(c)].iter().for_each(|&axis| way(axis));
    }
    for &p in &a.axes[..edges(a)] {
        for &q in &b.axes[..edges(b)] {
            way(p.cross(q));
        }
    }
    for (round, other) in [(a, b), (b, a)] {
        if !round.round() {
            continue;
        }
        let axis = round.axes[0];
        for corner in other.corners() {
            let out = corner - round.centre;
            let along = out.dot(axis);
            way(out - axis * along);
            if round.ball > 0.0 {
                way(out - axis * along.clamp(-round.half.x, round.half.x));
            }
        }
    }
    most
}

/// Room a part takes, or that's taken in a shell: what it's called, for people ("the left strut
/// tower" without its article), and how near it anything may come.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub name: String,
    pub solid: Solid,
    /// How much room must stay round it (m): the engine rocks on its mounts, things get hot.
    pub margin: f32,
}

/// A part's geometry, in its own frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry {
    /// Where it's held, and by which interface: wherever on the car that's offered. None: by the
    /// slot it's in, its own frame's origin at the slot's point (or where the part with the slot
    /// is, where that has no point for it: a panel in its body's frame).
    pub held: Option<Point>,
    pub points: Vec<Point>,
    pub shapes: Vec<Shape>,
    /// The room its wheel wells give a shell's wheels, and how far out its wings' lips are (a
    /// shell's rear ones, a fender's, a flare's).
    #[cfg(any(test, server))]
    pub wells: Vec<wheels::Well>,
    #[cfg(any(test, server))]
    pub arches: Vec<wheels::Arch>,
    /// How far from where a car has the bolts for it the gearbox's mount can be that comes with
    /// these engine mounts (m).
    #[cfg(any(test, server))]
    pub reach: f32,
}

/// Two parts of a car in each other's way, for people and for drawing it (in the body's design
/// frame).
#[derive(Clone, Debug, PartialEq)]
pub struct Collision {
    /// "The compressor housing hits the left strut tower by 2 cm".
    pub says: String,
    pub solids: Vec<Solid>,
}

/// What the server tells a player at a shop of how their car's parts fit: what hits what, and
/// what would have, had the works just refused been done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub hits: Vec<Collision>,
    pub refused: Vec<Collision>,
}

/// A length for people: whole centimetres, millimetres under one.
#[cfg(any(test, server))]
fn length(m: f32) -> String {
    let mm = (m * 1000.0).round().max(1.0);
    if mm < 10.0 {
        format!("{mm:.0} mm")
    } else {
        format!("{:.0} cm", mm / 10.0)
    }
}

// How the server tells it (`ToClient::Fit`).
impl Wire for Pose {
    fn put(&self, out: &mut Vec<u8>) {
        self.at.put(out);
        columns(&self.axes).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let at = r.get()?;
        let [x, y, z] = r.get()?;
        Some(Self {
            at,
            axes: Mat3::from_cols(x, y, z),
        })
    }
}
tagged!(Solid {
    0 => Box { pose, size },
    1 => Cylinder { from, to, radius },
    2 => Tube { path, radius },
    3 => Wall { pose, size },
    4 => Ring { from, to, inner, outer },
});
fields!(Collision { says as LongText, solids });
fields!(Fit { hits, refused });

/// Where the exhaust and the intake of `car`, which comes to `parts`, are open: the slot (of the car's)
/// that's empty or holds the part that doesn't go on, and what to say there.
pub fn open_places(
    catalogue: &crate::catalogue::Catalogue,
    car: &crate::items::Item,
    parts: &crate::physics::engine::parts::Parts,
) -> Vec<(Option<usize>, String)> {
    let line = parts.exhaust.as_ref();
    let breath = parts.intake.as_ref();
    let mut open = line.map_or(Vec::new(), |line| exhaust::gaps(catalogue, car, line));
    open.extend(breath.map_or(Vec::new(), |breath| intake::gaps(catalogue, car, breath)));
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-4, "{a} is not {b}");
    }

    fn rod(from: Vec3, to: Vec3, radius: f32) -> Solid {
        Solid::Cylinder { from, to, radius }
    }

    /// How far boxes, cylinders and tubes are apart, or into each other, the way round it's asked
    /// doesn't matter.
    #[test]
    fn solids_are_as_far_apart_as_they_are() {
        let cube = Solid::cuboid(Vec3::ZERO, Vec3::splat(2.0));
        let ball = |at: Vec3| Solid::Tube {
            path: vec![at, at + Vec3::Y * 1e-3],
            radius: 0.5,
        };
        // Turned 45 degrees about the middle: its edge points along x.
        let edge = Solid::Box {
            pose: Pose::new(Vec3::X * 3.0, Vec3::new(1.0, 1.0, 0.0), Vec3::Y).unwrap(),
            size: Vec3::splat(2.0),
        };
        for (other, distance) in [
            (Solid::cuboid(Vec3::X * 2.5, Vec3::splat(1.0)), 1.0),
            (Solid::cuboid(Vec3::X * 1.4, Vec3::splat(1.0)), -0.1),
            (edge, 2.0 - f32::sqrt(2.0)),
            // Beside, on its round side and on its flat end, and across.
            (
                rod(Vec3::new(2.0, -1.0, 0.0), Vec3::new(2.0, 1.0, 0.0), 0.4),
                0.6,
            ),
            (rod(Vec3::X * 1.2, Vec3::X * 3.0, 0.4), 0.2),
            (
                rod(Vec3::new(1.3, -5.0, -5.0), Vec3::new(1.3, 5.0, 5.0), 0.4),
                -0.1,
            ),
            // Off a corner: as far as the corner.
            (ball(Vec3::splat(2.0)), f32::sqrt(3.0) - 0.5),
            (ball(Vec3::splat(1.2)), 0.2 * f32::sqrt(3.0) - 0.5),
            // A ring round it, with room inside, and one its corner is in.
            (
                Solid::Ring {
                    from: Vec3::NEG_X,
                    to: Vec3::X,
                    inner: 1.6,
                    outer: 1.7,
                },
                1.6 - crate::maths::sin(std::f32::consts::PI / 5.0)
                    - crate::maths::cos(std::f32::consts::PI / 5.0),
            ),
        ] {
            near(apart(&cube, &other), distance);
            near(apart(&other, &cube), distance);
        }
        // Two rods across each other.
        let a = rod(Vec3::NEG_X, Vec3::X, 0.1);
        let b = rod(Vec3::new(0.0, 0.5, -1.0), Vec3::new(0.0, 0.5, 1.0), 0.2);
        near(apart(&a, &b), 0.2);
    }

    /// Taken apart, solids near each other are as far apart as they are whole, a ring's staves too;
    /// what's further away than was asked isn't measured.
    #[test]
    fn pieces_are_as_far_apart_as_their_solids() {
        let ring = Solid::Ring {
            from: Vec3::NEG_X * 0.1,
            to: Vec3::X * 0.1,
            inner: 0.25,
            outer: 0.3,
        };
        for x in 0..12 {
            let at = Vec3::new(0.05, 0.05 * x as f32, 0.1);
            let other = Solid::cuboid(at, Vec3::splat(0.08));
            let [a, b] = [&ring, &other].map(Pieces::of);
            let whole = apart(&ring, &other);
            match a.apart_within(&b, 0.02) {
                Some(there) => near(there, whole),
                None => assert!(whole > 0.02, "{x}: {whole}"),
            }
        }
    }

    /// Whatever's come through a wall is as far in it as it's past its face; beside the wall it
    /// isn't.
    #[test]
    fn a_wall_is_hit_from_its_front() {
        let wall = Solid::Wall {
            pose: Pose::new(Vec3::Y, Vec3::NEG_Z, Vec3::Y).unwrap(),
            size: [2.0, 1.0],
        };
        let cube = |at: Vec3| Solid::cuboid(at, Vec3::splat(0.2));
        near(apart(&wall, &cube(Vec3::new(0.0, 1.0, -0.3))), 0.2);
        near(apart(&wall, &cube(Vec3::new(0.0, 1.0, -0.05))), -0.05);
        near(apart(&wall, &cube(Vec3::new(1.4, 1.0, 0.1))), 0.3);
    }

    /// A solid moved and turned with its frame is as far from another moved with it; a frame's
    /// `back` undoes it.
    #[test]
    fn frames_carry_solids_with_them() {
        let pose = Pose::new(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.3, 0.2, -0.8),
            Vec3::new(0.1, 1.0, 0.2),
        )
        .unwrap();
        near(pose.axes.determinant(), 1.0);
        let a = Solid::cuboid(Vec3::ZERO, Vec3::new(0.4, 0.2, 0.6));
        let b = rod(Vec3::new(0.5, -0.3, 0.1), Vec3::new(0.6, 0.4, 0.3), 0.1);
        near(apart(&a.placed(&pose), &b.placed(&pose)), apart(&a, &b));
        let there = pose.then(&pose.back());
        assert!(there.at.length() < 1e-5 && there.axes.abs_diff_eq(Mat3::IDENTITY, 1e-5));
        assert_eq!(Pose::new(Vec3::ZERO, Vec3::Y, Vec3::Y), None);
    }

    /// The bounds reach as far as the solid does, turned or round.
    #[test]
    fn bounds_go_round_a_solid() {
        let [low, high] = rod(Vec3::ZERO, Vec3::Y * 2.0, 0.5).bounds();
        assert!(low.abs_diff_eq(Vec3::new(-0.5, 0.0, -0.5), 1e-5), "{low}");
        assert!(high.abs_diff_eq(Vec3::new(0.5, 2.0, 0.5), 1e-5), "{high}");
    }

    #[test]
    fn lengths_are_for_people() {
        let said = [0.0004, 0.004, 0.0099, 0.024, 0.31].map(length);
        assert_eq!(said, ["1 mm", "4 mm", "1 cm", "2 cm", "31 cm"]);
    }
}
