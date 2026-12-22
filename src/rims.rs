//! How a wheel is drawn: a rim of its design (`RimLook`) with its real width and offset, and a
//! tire of its real size, each a mesh of its own (one for each design and size, shared by every
//! car on them: `visuals`).
//!
//! A mesh is about the wheel's middle, x out of the car. The spokes start on the hub's face, as far
//! out of the middle as the rim's offset, and end inside its lip: a wide rim with little offset is
//! deep by itself. They're kept to a few hundred triangles, as every parked car has four.

use bevy::prelude::*;

use crate::body::Builder;
use crate::maths;
use crate::wheels::{Rim, TireSize};

/// A round's sides.
const SIDES: usize = 20;
/// How far a rim's flange stands out past its bead seat and its width, and how thick its lip is
/// (m).
const FLANGE: f32 = 0.012;
const LIP: f32 = 0.018;
/// How thick a wheel is where it's bolted on, and its spokes (m).
const PAD: f32 = 0.034;
const SPOKE: f32 = 0.03;
/// What's behind the spokes: the inside of the barrel, and the brake's shadow.
const BARREL: f32 = 0.2;
const BEHIND: [f32; 3] = [0.025, 0.025, 0.028];
/// (A tire's colour is its material's.)
const RUBBER: [f32; 3] = [1.0; 3];

/// What a rim's design looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct RimLook {
    pub style: Style,
    /// How many spokes (or pairs of them), or slots round a pressed one.
    pub count: u8,
    /// How much of the circle they take at the rim (a share), and how wide they are at the hub
    /// against that.
    pub cover: f32,
    pub waist: f32,
    /// How far inside of the rim's lip they end (mm).
    pub inset: f32,
    /// sRGB.
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Style {
    /// A pressed disc with slots round it.
    Pressed,
    Spokes,
    /// Spokes in twos.
    Pairs,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::Pressed, Style::Spokes, Style::Pairs];
}

impl RimLook {
    /// Whether it's a look a rim can have.
    pub fn fine(&self) -> bool {
        (3..=24).contains(&self.count)
            && (0.05..=0.95).contains(&self.cover)
            && (0.2..=2.0).contains(&self.waist)
            && (0.0..=80.0).contains(&self.inset)
            && self.color.iter().all(|part| (0.0..=1.0).contains(part))
    }
}

/// The direction at `turn` (radians) round the axle, from up towards the back.
fn round(turn: f32) -> Vec3 {
    Vec3::new(0.0, maths::cos(turn), maths::sin(turn))
}

/// The surface `profile` (points of x and the radius) makes turned round the axle: on the left
/// going along it, seen with x to the right and the radius up.
fn lathe(b: &mut Builder, profile: &[[f32; 2]], sides: usize, colors: impl Fn(usize) -> [f32; 3]) {
    let step = std::f32::consts::TAU / sides as f32;
    for (n, pair) in profile.windows(2).enumerate() {
        let [[x0, r0], [x1, r1]] = [pair[0], pair[1]];
        let Some(slope) = Vec2::new(r0 - r1, x1 - x0).try_normalize() else {
            continue;
        };
        let color = colors(n);
        for k in 0..sides {
            let ways = [k, k + 1].map(|k| round(k as f32 * step));
            let at = |x: f32, r: f32, way: Vec3| Vec3::X * x + way * r;
            let normal = |way: Vec3| Vec3::X * slope.x + way * slope.y;
            let [p, q] = ways;
            let corners = [at(x0, r0, p), at(x0, r0, q), at(x1, r1, q), at(x1, r1, p)];
            let normals = [normal(p), normal(q), normal(q), normal(p)];
            for [i, j, l] in [[0, 1, 2], [0, 2, 3]] {
                b.shaded(
                    [corners[i], corners[j], corners[l]],
                    [normals[i], normals[j], normals[l]],
                    color,
                );
            }
        }
    }
}

fn shade(color: [f32; 3], by: f32) -> [f32; 3] {
    color.map(|part| part * by)
}

/// A rim of the design `look`; `bare`: with its outside, which a tire hides.
pub fn rim_mesh(rim: &Rim, look: &RimLook, bare: bool) -> Mesh {
    let mut b = Builder::default();
    let (half, bead) = (rim.width_inches() * 0.0254 / 2.0, rim.radius());
    let (lip, color) = (half + 0.006, look.color);
    let inside = bead - LIP;
    // The lip and the barrel's inside, from the lip in.
    lathe(
        &mut b,
        &[[lip, bead + FLANGE], [lip, inside], [-lip, inside]],
        SIDES,
        |n| if n == 0 { color } else { shade(color, BARREL) },
    );
    if bare {
        let well = bead - 0.5 * LIP;
        let outside = [
            [-lip, inside],
            [-lip, bead + FLANGE],
            [-lip + 0.012, bead],
            [-0.3 * lip, well],
            [0.3 * lip, well],
            [lip - 0.012, bead],
            [lip, bead + FLANGE],
        ];
        lathe(&mut b, &outside, SIDES, |_| shade(color, 0.8));
    }
    // Where it's bolted on, and what stands out of there (never past the lip).
    let hub = f32::from(rim.et) / 1000.0;
    let front = (hub + PAD).min(lip - 0.004);
    let outer = (lip - 0.004 - look.inset / 1000.0).max(hub.min(lip - 0.03));
    // The brake's shadow behind it, seen from outside and from under the car.
    let back = (hub - 0.05).max(-half);
    let shadow = |_| BEHIND;
    lathe(&mut b, &[[back, inside], [back, 0.0]], SIDES / 2, shadow);
    lathe(&mut b, &[[back, 0.0], [back, inside]], SIDES / 2, shadow);
    let bolts = (f32::from(rim.bolts.circle.max(rim.bore)) / 20_000.0 + 0.014).min(0.4 * inside);
    match look.style {
        Style::Pressed => {
            let disc = [
                [outer, inside],
                [outer - 0.022, 0.8 * inside],
                [front - 0.004, 0.62 * inside],
                [front - 0.004, bolts],
                [front - 0.016, 0.8 * bolts],
                [front - 0.016, 0.0],
            ];
            lathe(&mut b, &disc, SIDES, |n| {
                shade(color, [1.0, 0.92, 1.0, 0.8, 0.9][n])
            });
            // Its slots, dark, a hair proud of the slope they're in.
            let slot = std::f32::consts::TAU / f32::from(look.count);
            for k in 0..look.count {
                let turn = f32::from(k) * slot;
                let wide = look.cover * slot / 2.0;
                let at = |r: f32, turn: f32| {
                    let share = (r - 0.62) / (0.8 - 0.62);
                    let x = front - 0.004 + share * (outer - 0.022 - (front - 0.004)) + 0.002;
                    Vec3::X * x + round(turn) * r * inside
                };
                b.quad(
                    at(0.66, turn - wide),
                    at(0.77, turn - 0.9 * wide),
                    at(0.77, turn + 0.9 * wide),
                    at(0.66, turn + wide),
                    BEHIND,
                );
            }
        }
        Style::Spokes | Style::Pairs => {
            lathe(
                &mut b,
                &[[front - SPOKE, bolts], [front, bolts], [front, 0.0]],
                SIDES / 2,
                |n| shade(color, if n == 0 { 0.6 } else { 0.88 }),
            );
            let step = std::f32::consts::TAU / f32::from(look.count);
            let pairs = look.style == Style::Pairs;
            // (How wide one is at the rim, m.)
            let wide = look.cover * step * inside / if pairs { 2.0 } else { 1.0 };
            for k in 0..look.count {
                let turn = f32::from(k) * step;
                let apart: &[f32] = if pairs { &[-0.21, 0.21] } else { &[0.0] };
                for off in apart {
                    let way = round(turn + off * step);
                    // (A pair's meet at the hub nearer than at the rim.)
                    let foot = round(turn + 0.6 * off * step);
                    let from = Vec3::X * front + foot * 0.7 * bolts;
                    let to = Vec3::X * outer + way * (inside + 0.002);
                    spoke(&mut b, from, to, [look.waist * wide, wide], color);
                }
            }
        }
    }
    b.build()
}

/// A spoke from the hub to the rim, the middle of its front `from` and `to`, `wide` at each: its
/// front and its two sides.
fn spoke(b: &mut Builder, from: Vec3, to: Vec3, wide: [f32; 2], color: [f32; 3]) {
    let across = Vec3::X.cross(to - from).normalize_or_zero();
    let edge = |at: Vec3, wide: f32, side: f32| at + across * (side * wide / 2.0);
    let deep = Vec3::X * SPOKE;
    let [a, d] = [-1.0, 1.0].map(|side| edge(from, wide[0], side));
    let [p, q] = [-1.0, 1.0].map(|side| edge(to, wide[1], side));
    // (Its front stands up a little in the middle: two faces catch the light apart.)
    let ridge = |at: Vec3| at + Vec3::X * 0.005;
    let (m, n) = (ridge(from), ridge(to));
    b.quad(a, p, n, m, shade(color, 0.96));
    b.quad(m, n, q, d, color);
    b.quad(a, a - deep, p - deep, p, shade(color, 0.5));
    b.quad(d - deep, d, q, q - deep, shade(color, 0.5));
}

/// A tire's outline from its inner bead over its tread to the outer one: points of x and the
/// radius, about its middle.
fn outline(tire: &TireSize) -> [[f32; 2]; 6] {
    let (half, bead) = (tire.width_m() / 2.0, tire.rim_radius());
    let (radius, side) = (tire.radius(), tire.sidewall());
    let mut right = [
        [0.88 * half, radius],
        [half, bead + 0.55 * side],
        [0.86 * half, bead + 0.002],
    ];
    right.reverse();
    let [a, b, c] = right;
    let left = |[x, r]: [f32; 2]| [-x, r];
    [left(a), left(b), left(c), c, b, a]
}

/// `mesh` without colours of its own.
fn plain(mut mesh: Mesh) -> Mesh {
    mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
    mesh
}

/// A tire of its size.
pub fn tire_mesh(tire: &TireSize) -> Mesh {
    let mut b = Builder::default();
    lathe(&mut b, &outline(tire), SIDES, |_| RUBBER);
    plain(b.build())
}

/// How much wider than the tire a flat's squashed bottom bulges.
const FLAT_BULGE: f32 = 0.25;

/// A tire popped, down to `bottom` (m) under the axle: cut flat there and bulging out. It's posed
/// as the tire is but doesn't turn, so the flat stays on the road.
pub fn flat_tire_mesh(tire: &TireSize, bottom: f32) -> Mesh {
    use bevy::mesh::VertexAttributeValues;
    let mut b = Builder::default();
    lathe(&mut b, &outline(tire), 2 * SIDES, |_| RUBBER);
    let mut mesh = plain(b.build());
    let radius = tire.radius();
    if let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for p in positions.iter_mut() {
            // Down from a little over the bottom to the tire's: 0 to 1.
            let over = 0.15 * radius;
            let squashed = ((-p[1] - (bottom - over)) / (radius - bottom + over)).clamp(0.0, 1.0);
            p[0] *= 1.0 + FLAT_BULGE * squashed;
            p[1] = p[1].max(-bottom);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::primitives::MeshAabb;

    /// Every factory rim and tire is drawn as big as it is, its spokes from its hub's face, in few
    /// triangles.
    #[test]
    fn wheels_are_drawn_as_big_as_they_are() {
        let catalogue = crate::catalogue::builtin();
        let bounds = |mesh: &Mesh| {
            let aabb = mesh.get_aabb().expect("a mesh");
            (Vec3::from(aabb.min()), Vec3::from(aabb.max()))
        };
        for def in &catalogue.defs {
            let crate::items::Does::Rim(design) = def.does else {
                continue;
            };
            for (_, rim) in def.rims() {
                let mesh = rim_mesh(&rim, &catalogue.designs[design].look, false);
                let (low, high) = bounds(&mesh);
                let half = rim.width_inches() * 0.0254 / 2.0;
                assert!((high.y - rim.radius() - FLANGE).abs() < 0.005, "{}", def.id);
                assert!((-low.x - half).abs() < 0.01, "{}: {low}", def.id);
                // (No spoke stands out of the car.)
                assert!((high.x - half).abs() < 0.013, "{}: {high}", def.id);
                let triangles = mesh.count_vertices() / 3;
                println!("{} {}: {triangles} triangles", def.id, rim.fitment());
                assert!(triangles < 420, "{}: {triangles}", def.id);
            }
        }
        let tire = TireSize {
            width: 205,
            aspect: 55,
            rim: 16,
        };
        let mesh = tire_mesh(&tire);
        let (low, high) = bounds(&mesh);
        assert!((high.x - low.x - 0.205).abs() < 0.001);
        assert!((high.y - tire.radius()).abs() < 1e-4 && mesh.count_vertices() / 3 <= 200);
        // Popped, it reaches down only so far, and bulges there.
        let (low, high) = bounds(&flat_tire_mesh(&tire, 0.25));
        assert!((low.y + 0.25).abs() < 1e-4 && (high.y - tire.radius()).abs() < 1e-4);
        assert!(high.x - low.x > 0.21);
    }
}
