//! What a car's springs and dampers look like (`visuals` poses them where
//! `geometry::suspension::stand` has them): meshes a metre high about their middles, as wide as they
//! are, stretched to each length, so a spring gets shorter without a mesh of its own.

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::body::Builder;
use crate::geometry::suspension::{Fitted, Stand};
use crate::maths;
use crate::physics::springs::{Damper, Spring, Sprung};

/// A factory spring's paint, and a coilover's spring's.
const GREY: [f32; 3] = [0.34, 0.36, 0.4];
const RED: [f32; 3] = [0.68, 0.09, 0.07];
/// How many pieces a turn of a coil is made of, and how many sides its wire has.
const PIECES: usize = 14;
const WIRE: usize = 5;

/// The spring `spring` in the size `size`: a coil, wound as far as it reaches with nothing on it, or
/// half of a leaf spring's pack, a metre each way, from the axle (-z) to the eye, the main leaf on
/// top and each under it shorter.
pub fn spring_mesh(spring: &Spring, size: &Sprung, coilover: bool) -> Mesh {
    let (inner, wire) = match *spring {
        Spring::Coil { inner, wire } => (inner, wire),
        Spring::Leaf { leaves, .. } => {
            let mut b = Builder::default();
            let thick = 1.0 / f32::from(leaves);
            for leaf in 0..leaves {
                let long = 1.0 - 0.75 * f32::from(leaf) * thick;
                let at = Vec3::new(
                    0.0,
                    0.5 - (f32::from(leaf) + 0.5) * thick,
                    (long - 1.0) / 2.0,
                );
                b.cuboid(at, Vec3::new(1.0, 0.94 * thick, long), GREY);
            }
            return b.build();
        }
    };
    let (radius, thick) = ((inner + wire) / 2000.0, wire / 2000.0);
    let turns = spring.turns(size.rate).clamp(2.0, 14.0);
    let color = if coilover { RED } else { GREY };
    // (Its wire as thick up as across at the free length; from the middle of the lowest turn to that
    // of the highest.)
    let up = thick / size.free;
    let rise = 1.0 - 2.0 * up;
    let count = (turns * PIECES as f32).ceil() as usize;
    let ring = |n: usize| -> [Vec3; WIRE] {
        let share = n as f32 / count as f32;
        let turn = share * turns * TAU;
        let out = Vec3::new(maths::cos(turn), 0.0, maths::sin(turn));
        std::array::from_fn(|side| {
            let round = side as f32 / WIRE as f32 * TAU;
            out * (radius + thick * maths::cos(round))
                + Vec3::Y * (share * rise + up + up * maths::sin(round) - 0.5)
        })
    };
    let mut b = Builder::with_capacity(2 * WIRE * count);
    let mut last = ring(0);
    for n in 1..=count {
        let next = ring(n);
        for side in 0..WIRE {
            let other = (side + 1) % WIRE;
            b.quad(last[side], last[other], next[other], next[side], color);
        }
        last = next;
    }
    b.build()
}

/// A damper's body: its tube, with a thread's ridges on a coilover's.
pub fn body_mesh(damper: &Damper) -> Mesh {
    let radius = damper.body[1] / 2000.0;
    let mut b = Builder::default();
    let mut tube = |low: f32, high: f32, radius: f32| {
        b.cylinder(
            Vec3::Y * (low - 0.5),
            Vec3::Y * (high - 0.5),
            radius,
            12,
            damper.color,
        );
    };
    match damper.thread {
        None => tube(0.0, 1.0, radius),
        Some(_) => {
            const RIDGES: usize = 12;
            tube(0.0, 0.4, radius);
            tube(0.4, 1.0, 0.94 * radius);
            for ridge in 0..RIDGES {
                let at = 0.42 + 0.58 * ridge as f32 / RIDGES as f32;
                tube(at, at + 0.02, radius);
            }
        }
    }
    b.build()
}

/// How wide the seat `fitted`'s spring stands on is (m).
pub fn seat(fitted: Option<&Fitted>) -> f32 {
    match fitted.and_then(|fitted| fitted.spring) {
        Some((Spring::Coil { inner, wire }, _)) => (inner + 2.0 * wire + 4.0) / 1000.0,
        _ => 0.0,
    }
}

/// Where the mesh of half a leaf spring goes to be `fitted`'s half ahead of the axle, or behind it
/// (`rear`).
pub fn leaf(stand: &Stand, fitted: Option<&Fitted>, rear: bool) -> Transform {
    let Some((
        Spring::Leaf {
            leaves,
            width,
            thick,
            ..
        },
        _,
    )) = fitted.and_then(|fitted| fitted.spring)
    else {
        return Transform::IDENTITY;
    };
    let (middle, eye) = (stand.leaf[0], stand.leaf[1 + usize::from(rear)]);
    let deep = thick * f32::from(leaves);
    let out = (eye - middle).normalize_or(Vec3::Z);
    let across = Vec3::Y.cross(out).normalize_or(Vec3::X);
    Transform {
        translation: (middle + eye) / 2.0,
        rotation: Quat::from_mat3(&Mat3::from_cols(across, out.cross(across), out)),
        scale: Vec3::new(width / 1000.0, deep / 1000.0, middle.distance(eye)),
    }
}

/// The spring or the damper `def` in its size `variant` on its own, standing: a spring with nothing
/// on it, a damper pulled halfway out (for the catalogue viewer).
#[cfg(editors)]
pub fn alone(def: &crate::items::PartDef, variant: usize) -> Option<Mesh> {
    use crate::items::{Does, Size};
    const STEEL: [f32; 3] = [0.62, 0.64, 0.67];
    match (&def.does, def.variants.get(variant)?.size) {
        (Does::Spring { made, coilover }, Size::Spring(size)) => {
            let mesh = spring_mesh(made, &size, *coilover);
            let Spring::Leaf { eyes, .. } = *made else {
                return Some(mesh.scaled_by(Vec3::new(1.0, size.free, 1.0)));
            };
            let up = Vec3::Y * size.free;
            let stand = Stand {
                foot: Vec3::ZERO,
                body: Vec3::ZERO,
                head: up,
                coil: [Vec3::ZERO; 2],
                leaf: [
                    Vec3::ZERO,
                    up - Vec3::Z * eyes[0] / 1000.0,
                    up + Vec3::Z * eyes[1] / 1000.0,
                ],
            };
            let fitted = Fitted {
                spring: Some((*made, size)),
                ..default()
            };
            let [mut front, rear] = [false, true].map(|rear| {
                mesh.clone()
                    .transformed_by(leaf(&stand, Some(&fitted), rear))
            });
            front.merge(&rear).ok()?;
            Some(front)
        }
        (Does::Damper(damper), _) => {
            let [closed, open] = damper.long.map(|mm| mm / 1000.0);
            let foot = -crate::geometry::suspension::tail(damper);
            let (body, head) = (damper.body[0] / 1000.0, (closed + open) / 2.0);
            let mut b = Builder::default();
            let rod = damper.rod / 2000.0;
            b.cylinder(Vec3::Y * body, Vec3::Y * head, rod, 12, STEEL);
            let mut mesh = body_mesh(damper)
                .scaled_by(Vec3::new(1.0, body - foot, 1.0))
                .translated_by(Vec3::Y * (body + foot) / 2.0);
            mesh.merge(&b.build()).ok()?;
            Some(mesh)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A coil is as wide as it is and as long as it's stretched, whatever its rate; half a leaf spring
    /// a metre each way.
    #[test]
    fn a_coil_is_drawn_as_big_as_it_is() {
        use bevy::camera::primitives::MeshAabb;
        use bevy::math::Vec3A;
        let spring = Spring::Coil {
            inner: 86.0,
            wire: 13.0,
        };
        for rate in [30_000.0, 120_000.0] {
            let size = Sprung { rate, free: 0.38 };
            let mesh = spring_mesh(&spring, &size, false);
            let bounds = mesh.get_aabb().unwrap();
            let (low, high) = (bounds.min(), bounds.max());
            for across in [high.x, high.z, -low.x, -low.z] {
                assert!((across - 0.056).abs() < 0.003, "{across}");
            }
            assert!((high.y - low.y - 1.0).abs() < 0.01, "{low} {high}");
            // Its faces look out of the wire: those furthest out, away from the axis.
            let of = |what| mesh.attribute(what).unwrap().as_float3().unwrap();
            let faces = (of(Mesh::ATTRIBUTE_POSITION).iter()).zip(of(Mesh::ATTRIBUTE_NORMAL));
            for (at, way) in faces {
                let (out, way) = (Vec3::from(*at).with_y(0.0), Vec3::from(*way));
                if out.length() > 0.0555 {
                    assert!(way.dot(out) > 0.0, "{at:?} {way}");
                }
            }
        }
        let leaf = Spring::Leaf {
            leaves: 4,
            width: 60.0,
            thick: 6.0,
            eyes: [650.0; 2],
        };
        let size = Sprung {
            rate: 15_000.0,
            free: 0.18,
        };
        let bounds = spring_mesh(&leaf, &size, false).get_aabb().unwrap();
        assert!((bounds.max() - bounds.min()).abs_diff_eq(Vec3A::ONE, 0.05));
    }
}
