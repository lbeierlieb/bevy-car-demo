//! Body parts that aren't pieces of a body's model: wings, splitters, canards, diffusers and
//! bolt-on flares (`Addon`), drawn of their own figures where the body's model has the place for
//! them (its edges and mounts, measured by `tools/models/space.py`), into the body's own mesh, so
//! they cost triangles but no draw call. What each weighs (`Addon::mass`) and does to the air
//! (`Addon::air`) follows from the same figures. Also what panels are made of (`Sheet`).
//!
//! Everything is in the body's design frame, the right side's; the left one's is its mirror
//! image.

use std::f32::consts::PI;

use bevy::prelude::*;

use super::{Builder, DARK, Side};
use crate::items::{Aero, Panel};
use crate::maths;

/// What a panel is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Sheet {
    Steel,
    Aluminium,
    Plastic,
    Fibreglass,
    Carbon,
}

impl Sheet {
    pub const ALL: [Sheet; 5] = [
        Sheet::Steel,
        Sheet::Aluminium,
        Sheet::Plastic,
        Sheet::Fibreglass,
        Sheet::Carbon,
    ];

    /// What a square metre of a panel made of it weighs with its frame and brackets (kg): as
    /// makers of bonnets give theirs (a steel one some 12 kg, the same in carbon 4).
    pub fn weighs(self) -> f32 {
        match self {
            Sheet::Steel => 9.0,
            Sheet::Aluminium => 5.0,
            Sheet::Plastic => 4.5,
            Sheet::Fibreglass => 5.2,
            Sheet::Carbon => 3.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Sheet::Steel => "Steel",
            Sheet::Aluminium => "Aluminium",
            Sheet::Plastic => "Plastic",
            Sheet::Fibreglass => "Fibreglass",
            Sheet::Carbon => "Carbon",
        }
    }
}

/// A body part by its figures (m), where it goes on its body.
#[derive(Clone, Debug, PartialEq)]
pub enum Addon {
    /// A wing on two stands from the feet at `foot`, its middle `over` them and `back` behind
    /// them; `swan`: the stands come round from above, so the side that sucks is clear.
    Wing {
        span: f32,
        chord: f32,
        foot: Vec3,
        over: f32,
        back: f32,
        swan: bool,
    },
    /// A plate under the front bumper, `reach` out of its lower `edge` (from the middle out).
    Splitter { edge: Vec<Vec3>, reach: f32 },
    /// Plates standing `out` from the front bumper's corners, a pair along each of `edges`.
    Canards { edges: Vec<Vec<Vec3>>, out: f32 },
    /// A floor rising to the rear bumper's edge at `end` (its right corner: half its width), `long`
    /// ahead of it, from the height `floor`.
    Diffuser { end: Vec3, floor: f32, long: f32 },
    /// A strip `out` from the edge of a wheel arch (from its front foot over the top).
    Flare { edge: Vec<Vec3>, out: f32 },
}

/// One on a car: with a wing's angle (degrees; none: 0), its side of the car and its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    pub panel: Panel,
    pub addon: Addon,
    pub angle: f32,
    pub side: Side,
    pub color: [f32; 3],
}

/// The most points an edge has, and the most edges.
const POINTS: usize = 24;
const EDGES: usize = 4;

/// How far under or behind the bumper's edge a splitter's and a canard's plate is held (m).
const HELD: f32 = 0.06;
/// How thick the plates are drawn.
const THICK: f32 = 0.012;
/// How far the air is slowed and turned down by the car ahead of a wing on stands: the share of
/// its lift in clear air left. A swan neck leaves its lower side clear.
const BEHIND_THE_ROOF: f32 = 0.72;
const SWAN_NECK: f32 = 0.82;
/// End plates make a wing work as if it were this much longer.
const END_PLATES: f32 = 1.2;
/// How far a canard's front edge is under its rear one (a share of its length).
const CANARD_RISE: f32 = 0.35;

impl Addon {
    /// Whether its figures are a part's: what a message brings is drawn of them.
    pub fn fine(&self) -> bool {
        let near = |at: &Vec3| at.is_finite() && at.abs().max_element() < 10.0;
        let edge = |edge: &Vec<Vec3>| (2..=POINTS).contains(&edge.len()) && edge.iter().all(near);
        match self {
            Addon::Wing {
                span,
                chord,
                foot,
                over,
                back,
                ..
            } => {
                near(foot)
                    && (0.5..=2.0).contains(span)
                    && (0.1..=0.6).contains(chord)
                    && (0.05..=1.0).contains(over)
                    && (-0.5..=0.6).contains(back)
            }
            Addon::Splitter { edge: at, reach } => edge(at) && (0.02..=0.25).contains(reach),
            Addon::Canards { edges, out } => {
                (1..=EDGES).contains(&edges.len())
                    && edges.iter().all(edge)
                    && (0.03..=0.25).contains(out)
            }
            Addon::Diffuser { end, floor, long } => {
                near(end) && (0.05..=1.0).contains(floor) && (0.1..=1.2).contains(long)
            }
            Addon::Flare { edge: at, out } => edge(at) && (0.005..=0.1).contains(out),
        }
    }

    /// The area of sheet it's made of (m²), its folds and doubled places counted.
    fn sheet(&self) -> f32 {
        let along =
            |edge: &[Vec3]| -> f32 { edge.windows(2).map(|pair| pair[0].distance(pair[1])).sum() };
        match self {
            // (Two skins, thinner each than a panel's, the end plates and the stands.)
            Addon::Wing {
                span, chord, over, ..
            } => 1.5 * span * chord + 0.4 * chord + 0.3 * over,
            // (Twice as thick: it carries its own downforce at its edge.)
            Addon::Splitter { edge, reach } => 2.0 * 2.0 * along(edge) * (reach + HELD),
            Addon::Canards { edges, out } => {
                2.0 * 1.5 * edges.iter().map(|edge| along(edge) * out).sum::<f32>()
            }
            Addon::Diffuser { end, long, .. } => 1.6 * 2.0 * end.x * long,
            Addon::Flare { edge, out } => 1.3 * along(edge) * (2.0 * out + 0.04),
        }
    }

    /// What it weighs made of `sheet`, with its bolts and brackets (kg, to a tenth).
    pub fn mass(&self, sheet: Sheet) -> f32 {
        let bolts = match self {
            Addon::Wing { .. } => 1.0,
            Addon::Splitter { .. } | Addon::Diffuser { .. } => 0.5,
            Addon::Canards { .. } | Addon::Flare { .. } => 0.1,
        };
        ((self.sheet() * sheet.weighs() + bolts) * 10.0).round() / 10.0
    }

    /// What it does to the air on a car of `wheelbase` (m), a wing at `items::WING_REFERENCE`.
    ///
    /// Its downforce pushes where it is: what's behind the rear axle presses that one by more
    /// than its own and lifts the front by the rest, and the other way round; its drag, over the
    /// road, does the same.
    pub fn air(&self, wheelbase: f32) -> Aero {
        // The downforce area, the drag area, where they are along the car and how high, and the ground
        // effect's share.
        let (lift, drag, at, high, ground) = match self {
            Addon::Wing {
                span,
                chord,
                foot,
                over,
                back,
                swan,
            } => {
                let area = span * chord;
                let slender = END_PLATES * span / chord;
                // A finite wing's: 2π a radian, less what flows round its ends.
                let turn =
                    (crate::items::WING_REFERENCE - crate::items::WING_ZERO_LIFT).to_radians();
                let lift = 2.0 * PI * slender / (slender + 2.0) * turn;
                let clear = if *swan { SWAN_NECK } else { BEHIND_THE_ROOF };
                let induced = lift * lift / (0.9 * PI * slender);
                let stands = 0.006;
                (
                    lift * area * clear,
                    (0.02 + induced) * area * clear + stands,
                    foot.z + back,
                    foot.y + over,
                    0.0,
                )
            }
            // The air stood up over the plate, and drawn faster under it.
            Addon::Splitter { edge, reach } => {
                let area = 2.0 * edge.last().map_or(0.0, |end| end.x) * reach;
                (1.2 * area, 0.06 * area, edge[0].z, edge[0].y, 0.04)
            }
            Addon::Canards { edges, out } => {
                let long: f32 = (edges.iter())
                    .map(|edge| (edge[edge.len() - 1].z - edge[0].z).abs())
                    .sum();
                // (Triangles, a pair on either side.)
                let area = 2.0 * 0.6 * long * out;
                let middle = edges[0][edges[0].len() / 2];
                (0.55 * area, 0.25 * area, middle.z, middle.y, 0.0)
            }
            // The floor's air slowed down again behind: the steeper, up to where it comes off.
            Addon::Diffuser { end, floor, long } => {
                let area = 2.0 * end.x * long;
                let slope = ((end.y - floor) / long).clamp(0.0, 0.21) / 0.21;
                let lift = 0.45 * area * slope;
                (lift, -0.02 * lift, end.z - long, *floor, 0.04)
            }
            Addon::Flare { edge, out } => {
                let high = edge.iter().map(|at| at.y).fold(0.0, f32::max) - edge[0].y;
                (0.0, 0.35 * high * out, edge[0].z, high, 0.0)
            }
        };
        let behind = 0.5 + at / wheelbase;
        let lever = drag * high / wheelbase;
        Aero {
            drag,
            downforce: [lift * (1.0 - behind) - lever, lift * behind + lever],
            ground,
            wing: matches!(self, Addon::Wing { .. }),
            openings: [0.0; 2],
        }
    }

    /// Its left counterpart, or itself where it's across the car.
    fn mirror(at: Vec3) -> Vec3 {
        at * Vec3::new(-1.0, 1.0, 1.0)
    }

    /// The room it takes, a wing at `angle` (degrees), each with its name. (Only the tire
    /// minds a flare: `arch`.)
    #[cfg(any(test, server))]
    pub fn room(&self, angle: f32) -> Vec<(&'static str, crate::geometry::Solid)> {
        use crate::geometry::{Pose, Solid};
        let plate = |a: Vec3, b: Vec3, reach: Vec3, name| {
            // (A box along `a` to `b`, out to `reach` from their middle.)
            let middle = (a + b) / 2.0 + reach / 2.0;
            let up = (b - a).cross(reach).normalize_or(Vec3::Y);
            let pose = Pose::new(middle, b - a, up)?;
            let size = Vec3::new(a.distance(b), THICK, reach.length());
            (size.min_element() > 0.0).then_some((name, Solid::Box { pose, size }))
        };
        let both = |a: Vec3, b: Vec3, reach: Vec3, name| {
            let left = plate(Self::mirror(a), Self::mirror(b), Self::mirror(reach), name);
            plate(a, b, reach, name).into_iter().chain(left)
        };
        match self {
            Addon::Wing { span, chord, .. } => {
                let (at, along) = self.blade(angle);
                let lead = at - along * 0.25 * chord;
                let half = Vec3::X * span / 2.0;
                plate(lead - half, lead + half, along * chord, "wing")
                    .into_iter()
                    .collect()
            }
            Addon::Splitter { edge, reach } => (edge.windows(2))
                .flat_map(|pair| {
                    let back = Vec3::Z * HELD;
                    both(
                        pair[0] + back,
                        pair[1] + back,
                        Vec3::NEG_Z * (reach + HELD),
                        "splitter",
                    )
                })
                .collect(),
            Addon::Canards { edges, out } => (edges.iter())
                .flat_map(|edge| both(edge[0], edge[edge.len() - 1], Vec3::X * *out, "canard"))
                .collect(),
            Addon::Diffuser { end, floor, long } => {
                let front = Vec3::new(end.x, *floor, end.z - long);
                plate(Self::mirror(front), front, *end - front, "diffuser")
                    .into_iter()
                    .collect()
            }
            Addon::Flare { .. } => Vec::new(),
        }
    }

    /// How far out a flare puts its arch's lip, over the wheel's middle.
    #[cfg(any(test, server))]
    pub fn arch(&self) -> Option<crate::geometry::wheels::Arch> {
        let Addon::Flare { edge, out } = self else {
            return None;
        };
        let top = edge.iter().max_by(|a, b| a.y.total_cmp(&b.y))?;
        Some(crate::geometry::wheels::Arch {
            front: top.z < 0.0,
            lip: top.x + out,
        })
    }

    /// A wing's middle at a quarter of its chord, and the way from its front edge back, turned by
    /// `angle` (degrees; its rear edge up).
    fn blade(&self, angle: f32) -> (Vec3, Vec3) {
        let Addon::Wing {
            foot, over, back, ..
        } = self
        else {
            return (Vec3::ZERO, Vec3::Z);
        };
        let turn = angle.to_radians();
        let at = Vec3::new(0.0, foot.y + over, foot.z + back);
        (at, Vec3::new(0.0, maths::sin(turn), maths::cos(turn)))
    }
}

impl Fitted {
    /// Into a key for meshes of a dress with it (`Dress::key`).
    pub(super) fn hash(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        // (Its bytes on the wire are all it says.)
        crate::net::wire::encode(&self.addon).hash(hasher);
        let look = [self.angle, self.color[0], self.color[1], self.color[2]];
        (self.panel as u8, self.side, look.map(f32::to_bits)).hash(hasher);
    }

    /// It alone (for the catalogue viewer).
    #[cfg(editors)]
    pub(crate) fn mesh(&self) -> Mesh {
        let mut builder = Builder::default();
        self.fill(&mut builder);
        builder.build()
    }

    /// Draws it, all but its paint marked matt.
    pub(crate) fn fill(&self, builder: &mut Builder) {
        let from = builder.triangles();
        self.draw(builder);
        builder.matt(from, Some(self.color));
    }

    fn draw(&self, builder: &mut Builder) {
        let color = self.color;
        // A plate of four corners, seen from both sides, its edge between the first two dark.
        let mut sheet = |corners: [Vec3; 4], color: [f32; 3]| {
            let [a, b, c, d] = corners;
            let Some(up) = super::face_normal(a, b, c).or_else(|| super::face_normal(a, c, d))
            else {
                return;
            };
            let under = corners.map(|corner| corner - up * THICK);
            builder.quad(a, b, c, d, color);
            builder.quad(under[3], under[2], under[1], under[0], DARK);
            for n in 0..4 {
                let m = (n + 1) % 4;
                builder.quad(corners[n], under[n], under[m], corners[m], color);
            }
        };
        let left = Addon::mirror;
        match &self.addon {
            Addon::Wing {
                span,
                chord,
                foot,
                swan,
                ..
            } => {
                let (at, along) = self.addon.blade(self.angle);
                let up = Vec3::X.cross(along) * -1.0;
                let lead = at - along * 0.25 * chord;
                // Its section: flat on top, full below, where it sucks.
                let section = [
                    lead,
                    lead + along * 0.35 * chord + up * 0.01 * chord,
                    lead + along * *chord,
                    lead + along * 0.35 * chord - up * 0.11 * chord,
                ];
                let half = Vec3::X * span / 2.0;
                for n in 0..4 {
                    let (a, b) = (section[n], section[(n + 1) % 4]);
                    builder.quad(a - half, b - half, b + half, a + half, color);
                }
                let across = [along, up, along.cross(up)];
                for side in [-1.0, 1.0] {
                    let plate = lead + half * side + along * 0.5 * chord - up * 0.02;
                    let size = Vec3::new(1.1 * chord, 0.55 * chord, THICK / 2.0);
                    builder.oriented_box(plate, across, size, DARK);
                    let foot = Vec3::new(foot.x * side, foot.y, foot.z);
                    let thin = 0.014;
                    let mut post = |a: Vec3, b: Vec3, wide: f32| {
                        let way = (b - a).normalize_or_zero();
                        let flat = Vec3::X.cross(way).normalize_or(Vec3::Z);
                        let size = Vec3::new(thin, a.distance(b), wide);
                        let axes = [Vec3::X, way, Vec3::X.cross(way).normalize_or(flat)];
                        builder.oriented_box((a + b) / 2.0, axes, size, DARK);
                    };
                    let on = Vec3::X * foot.x;
                    if *swan {
                        // Up in front of the blade, over it and down onto its top.
                        let front = lead + on - along * 0.12 * chord + up * 0.35 * chord;
                        let top = lead + on + along * 0.35 * chord + up * 0.35 * chord;
                        post(foot, front, 0.05);
                        post(front, top, 0.04);
                        post(top, section[1] + on, 0.05);
                    } else {
                        post(foot, section[3] + on, 0.06);
                    }
                }
            }
            Addon::Splitter { edge, reach } => {
                for pair in edge.windows(2) {
                    let [a, b] = [pair[0], pair[1]];
                    let fore = Vec3::NEG_Z * *reach;
                    let back = Vec3::Z * HELD;
                    sheet([b + fore, a + fore, a + back, b + back], color);
                    let [a, b] = [left(a), left(b)];
                    sheet([a + fore, b + fore, b + back, a + back], color);
                }
            }
            Addon::Canards { edges, out } => {
                for edge in edges {
                    let long = edge[0].distance(edge[edge.len() - 1]);
                    let count = (edge.len() - 1) as f32;
                    // (Rising backwards, and wider.)
                    let at = |n: usize, out: f32| {
                        let along = n as f32 / count;
                        let rise = Vec3::Y * CANARD_RISE * long * along * along;
                        edge[n] + rise + Vec3::X * out * (0.35 + 0.65 * along)
                    };
                    for n in 0..edge.len() - 1 {
                        let [a, b, c, d] =
                            [at(n, *out), at(n, -0.03), at(n + 1, -0.03), at(n + 1, *out)];
                        sheet([a, b, c, d], color);
                        sheet([left(b), left(a), left(d), left(c)], color);
                    }
                }
            }
            Addon::Diffuser { end, floor, long } => {
                let front = Vec3::new(end.x, *floor, end.z - long);
                sheet(
                    [left(front), front, *end, left(*end)].map(|at| at - Vec3::Y * 0.004),
                    DARK,
                );
                // Its fences, down to the floor's height.
                for n in 0..5 {
                    let x = end.x * (n as f32 / 2.0 - 1.0);
                    let at = |from: Vec3| Vec3::new(x, from.y, from.z);
                    let [a, b] = [at(front), at(*end)];
                    let down = b.with_y(b.y - 0.7 * (end.y - floor).max(0.03));
                    builder.triangle(a, down, b, color);
                    builder.triangle(a, b, down, color);
                }
            }
            Addon::Flare { edge, out } => {
                let middle = edge.iter().sum::<Vec3>() / edge.len() as f32;
                let foot = edge[0].y;
                // From the arch's edge out to its lip, over it and back onto the wing further up;
                // fading into the body at its feet.
                let ring = |n: usize| {
                    let at = edge[n];
                    let from = (at - middle).with_x(0.0).normalize_or(Vec3::Y);
                    let feet = ((at.y - foot) / 0.12).clamp(0.25, 1.0);
                    let side = Vec3::X * *out * feet;
                    [
                        at - Vec3::X * 0.02 - from * 0.002,
                        at + side - from * 0.002,
                        at + side * 0.92 + from * 0.018,
                        at - Vec3::X * 0.012 + from * (0.035 + 1.2 * out),
                    ]
                };
                for n in 0..edge.len() - 1 {
                    let (a, b) = (ring(n), ring(n + 1));
                    for k in 0..3 {
                        let face = [a[k], b[k], b[k + 1], a[k + 1]];
                        let tone = if k == 0 { DARK } else { color };
                        match self.side {
                            Side::Left => {
                                let [a, b, c, d] = face.map(left);
                                builder.quad(a, b, c, d, tone);
                            }
                            _ => {
                                let [a, b, c, d] = face;
                                builder.quad(d, c, b, a, tone);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wing(swan: bool) -> Addon {
        Addon::Wing {
            span: 1.4,
            chord: 0.25,
            foot: Vec3::new(0.35, 0.9, 1.85),
            over: 0.3,
            back: 0.1,
            swan,
        }
    }

    /// A wing behind the rear axle presses that one by more than it lifts and takes the front's
    /// share; what it lifts altogether is its own.
    #[test]
    fn what_hangs_out_behind_lifts_the_other_end() {
        let air = wing(false).air(2.57);
        let sum = air.downforce[0] + air.downforce[1];
        assert!((0.15..0.45).contains(&sum), "{air:?}");
        assert!(air.downforce[0] < 0.0 && air.downforce[1] > sum, "{air:?}");
        assert!((0.02..0.08).contains(&air.drag), "{air:?}");
        let swan = wing(true).air(2.57);
        assert!(swan.downforce[1] > air.downforce[1]);
        let edge: Vec<Vec3> = [0.0, 0.4, 0.8].map(|x| Vec3::new(x, 0.18, -2.0)).into();
        let splitter = Addon::Splitter { edge, reach: 0.08 }.air(2.57);
        assert!(splitter.downforce[0] > 0.1 && splitter.downforce[1] < 0.0);
        assert!(splitter.ground > 0.0);
    }

    /// Lighter stuff makes a lighter part of the same shape.
    #[test]
    fn what_its_made_of_sets_what_it_weighs() {
        let masses = [Sheet::Aluminium, Sheet::Carbon].map(|sheet| wing(false).mass(sheet));
        assert!(masses[1] < masses[0], "{masses:?}");
        assert!((2.0..6.0).contains(&masses[1]), "{masses:?}");
    }

    /// What's drawn is closed enough to be seen from every side: its faces point out.
    #[test]
    fn a_wings_faces_point_out() {
        for angle in [0.0, 16.0] {
            let mut builder = Builder::default();
            let fitted = Fitted {
                panel: Panel::RearSpoiler,
                addon: wing(false),
                angle,
                side: Side::Middle,
                color: [1.0; 3],
            };
            fitted.fill(&mut builder);
            let (at, along) = fitted.addon.blade(angle);
            let middle = at + along * 0.05;
            // (The blade's own eight triangles come first.)
            for [a, b, c] in builder.corners().take(8) {
                let normal = super::super::face_normal(a, b, c).unwrap();
                let out = ((a + b + c) / 3.0 - middle).with_x(0.0);
                assert!(normal.dot(out) > -0.004, "{angle}: {normal} {out}");
            }
        }
    }

    /// A flare is seen from beside the car, on either side, and dark from under the arch.
    #[test]
    fn a_flares_faces_point_out() {
        let edge: Vec<Vec3> = (0..=12)
            .map(|n| std::f32::consts::PI * n as f32 / 12.0)
            .map(|t| {
                Vec3::new(
                    0.83,
                    0.31 + 0.32 * crate::maths::sin(t),
                    -1.3 - 0.33 * crate::maths::cos(t),
                )
            })
            .collect();
        for (side, out) in [(Side::Left, -1.0), (Side::Right, 1.0)] {
            let mut builder = Builder::default();
            let fitted = Fitted {
                panel: Panel::Flare,
                addon: Addon::Flare {
                    edge: edge.clone(),
                    out: 0.06,
                },
                angle: 0.0,
                side,
                color: [1.0; 3],
            };
            fitted.fill(&mut builder);
            // (Three bands of two triangles each, the first under the lip.)
            let faces: Vec<[Vec3; 3]> = builder.corners().collect();
            assert_eq!(faces.len(), 12 * 6);
            for (n, &[a, b, c]) in faces.iter().enumerate() {
                let normal = super::super::face_normal(a, b, c).unwrap();
                match n % 6 {
                    0 | 1 => {
                        let middle = Vec3::new(0.0, 0.31, -1.3);
                        assert!(normal.dot((a - middle).with_x(0.0)) < 0.0, "{n}: {normal}");
                    }
                    _ => assert!(normal.x * out > -0.05, "{side:?} {n}: {normal}"),
                }
            }
        }
    }
}
