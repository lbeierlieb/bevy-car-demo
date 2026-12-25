//! What stands about a village (the bake's `places.rs` places it): notice boards, fountains,
//! stone troughs with running water, old hand pumps, bottle banks, post boxes, cable
//! cabinets and hydrants' signs. Drawn in their kind's shape on both building detail
//! levels, the detailed level with their small pieces; each faces its front to the road.

use bevy::prelude::*;

use super::wayside::Frame;
use super::{BLACK, DARK_WOOD, METAL, Thing, WOOD, beam, disc, frustum, gable, ring};
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Terrain};

const SANDSTONE: [f32; 4] = [0.66, 0.54, 0.40, 1.0];
const DARK_SANDSTONE: [f32; 4] = [0.52, 0.42, 0.31, 1.0];
const WATER: [f32; 4] = [0.16, 0.27, 0.30, 1.0];
const JET: [f32; 4] = [0.62, 0.72, 0.76, 1.0];
const IRON: [f32; 4] = [0.07, 0.13, 0.10, 1.0];
const TILES: [f32; 4] = [0.42, 0.19, 0.13, 1.0];
const PAPER: [f32; 4] = [0.90, 0.90, 0.86, 1.0];
const CORK: [f32; 4] = [0.50, 0.38, 0.24, 1.0];
const GREY: [f32; 4] = [0.40, 0.42, 0.42, 1.0];
const YELLOW: [f32; 4] = [0.93, 0.66, 0.04, 1.0];
const RED: [f32; 4] = [0.62, 0.02, 0.03, 1.0];
/// The bottle banks: glass by colour, old clothes.
const BANKS: [[f32; 4]; 3] = [
    [0.08, 0.26, 0.13, 1.0],
    [0.62, 0.63, 0.60, 1.0],
    [0.10, 0.20, 0.42, 1.0],
];

/// Whether a kind is one of these.
pub fn is_village(kind: u8) -> bool {
    (thing::NOTICE_BOARD..=thing::POST_BOX).contains(&kind)
}

/// Whether one casts a shadow: the bulky ones.
pub fn casts(kind: u8) -> bool {
    matches!(
        kind,
        thing::NOTICE_BOARD | thing::FOUNTAIN | thing::TROUGH | thing::PUMP | thing::BOTTLE_BANKS
    )
}

/// Draws one of them.
pub fn draw(terrain: &Terrain, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let axis = Vec2::from_angle(t.angle);
    let f = Frame {
        base: Vec3::new(t.at.x, terrain.sample(t.at.x, t.at.y).0, t.at.y),
        axis,
        side: axis.perp(),
    };
    let (half, h) = t.size();
    match t.kind {
        thing::NOTICE_BOARD => {
            // A case on two posts under a little roof, papers behind its glass (or a map).
            let (post, map) = (if t.variant == 0 { WOOD } else { METAL }, t.variant == 1);
            for l in [-half.x + 0.06, half.x - 0.06] {
                f.cuboid(mesh, l, 0.0, 0.045, 0.045, -0.3, h - 0.2, post);
            }
            let (low, top) = (0.85, h - 0.22);
            let frame = if map { METAL } else { DARK_WOOD };
            f.cuboid(mesh, 0.0, 0.0, half.x - 0.1, 0.06, low, top, frame);
            let (middle, tall) = ((low + top) / 2.0, (top - low) / 2.0 - 0.06);
            let color = if map { [0.45, 0.58, 0.36, 1.0] } else { CORK };
            f.plate(mesh, 0.0, 0.064, middle, half.x - 0.17, tall, color);
            let base = f.at(0.0, 0.0, 0.0);
            let roof = Vec2::new(half.x + 0.08, half.y);
            let tiles = if map { METAL } else { TILES };
            gable(mesh, base, axis, roof, h - 0.2, h, tiles, frame);
            if detailed && !map {
                for (l, up, hl, hu) in [
                    (-0.38, 0.20, 0.10, 0.14),
                    (-0.12, 0.16, 0.11, 0.16),
                    (0.16, 0.22, 0.12, 0.09),
                    (0.40, 0.14, 0.10, 0.14),
                    (-0.30, -0.18, 0.14, 0.10),
                    (0.05, -0.20, 0.10, 0.14),
                    (0.34, -0.22, 0.11, 0.12),
                ] {
                    f.plate(mesh, l, 0.068, middle + up, hl, hu, PAPER);
                }
            } else if detailed {
                // The map's woods, a river and a road.
                f.plate(
                    mesh,
                    -0.3,
                    0.068,
                    middle + 0.1,
                    0.2,
                    0.16,
                    [0.2, 0.36, 0.18, 1.0],
                );
                f.plate(
                    mesh,
                    0.32,
                    0.068,
                    middle - 0.15,
                    0.16,
                    0.2,
                    [0.2, 0.36, 0.18, 1.0],
                );
                f.plate(mesh, 0.05, 0.070, middle, 0.02, tall, [0.3, 0.5, 0.7, 1.0]);
                f.plate(mesh, 0.0, 0.072, middle - 0.05, half.x - 0.17, 0.012, PAPER);
            }
        }
        thing::FOUNTAIN => {
            // A stone basin on a step, water in it, a column in the middle with its spouts.
            let r = half.x;
            let sides = if t.variant == 0 { 16 } else { 8 };
            let at = |up: f32| f.at(0.0, 0.0, up);
            ring(mesh, at(0.0), r, -0.4, 0.12, sides, DARK_SANDSTONE);
            disc(mesh, at(0.12), r, sides, DARK_SANDSTONE);
            ring(mesh, at(0.0), r - 0.22, 0.12, 0.68, sides, SANDSTONE);
            // The rim: a flat ring round the water.
            rim(mesh, at(0.68), r - 0.22, r - 0.42, sides, SANDSTONE);
            disc(mesh, at(0.58), r - 0.42, sides, WATER);
            f.cuboid(mesh, 0.0, 0.0, 0.17, 0.17, 0.3, 1.35, SANDSTONE);
            f.cuboid(mesh, 0.0, 0.0, 0.24, 0.24, 1.35, 1.47, DARK_SANDSTONE);
            if t.variant == 0 {
                // A stone ball.
                let ball = at(1.47);
                let r = (h - 1.47) / 2.0;
                ring(mesh, ball, r * 0.75, 0.0, r, 8, SANDSTONE);
                frustum(
                    mesh,
                    ball + Vec3::Y * r,
                    axis,
                    Vec2::splat(r * 0.72),
                    Vec2::splat(r * 0.2),
                    r,
                    SANDSTONE,
                );
            } else {
                f.figure(mesh, 0.0, 1.47, h - 1.47, DARK_SANDSTONE, false);
            }
            if detailed {
                for d in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                    let out = |r: f32, up: f32| f.at(d.x * r, d.y * r, up);
                    beam(mesh, out(0.15, 1.12), out(0.36, 1.08), 0.018, IRON);
                    beam(mesh, out(0.36, 1.08), out(0.46, 0.88), 0.012, JET);
                    beam(mesh, out(0.46, 0.88), out(0.50, 0.58), 0.012, JET);
                }
                ring(mesh, at(0.0), r - 0.19, 0.60, 0.68, sides, DARK_SANDSTONE);
            }
        }
        thing::TROUGH => {
            // A long stone trough before a pillar with its spout.
            let (l, w) = (half.x, half.y - 0.08);
            let front = 0.08;
            for (at, hl, hw) in [
                ((0.0, front + w - 0.07), l, 0.07),
                ((0.0, front - w + 0.07), l, 0.07),
                ((-l + 0.07, front), 0.07, w - 0.14),
                ((l - 0.07, front), 0.07, w - 0.14),
            ] {
                f.cuboid(mesh, at.0, at.1, hl, hw, -0.3, 0.62, SANDSTONE);
            }
            f.cuboid(mesh, 0.0, front, l - 0.14, w - 0.14, 0.1, 0.52, WATER);
            let back = -half.y + 0.08;
            f.cuboid(mesh, 0.0, back, 0.18, 0.15, -0.3, h - 0.12, SANDSTONE);
            f.cuboid(mesh, 0.0, back, 0.23, 0.19, h - 0.12, h, DARK_SANDSTONE);
            if detailed {
                let spout = |w: f32, up: f32| f.at(0.0, back + w, up);
                beam(mesh, spout(0.12, 1.0), spout(0.42, 0.97), 0.02, IRON);
                beam(mesh, spout(0.42, 0.97), spout(0.48, 0.52), 0.012, JET);
                f.cuboid(
                    mesh,
                    0.0,
                    front,
                    l + 0.12,
                    w + 0.12,
                    -0.3,
                    0.04,
                    DARK_SANDSTONE,
                );
            }
        }
        thing::PUMP => {
            // An iron hand pump on its stone slab.
            f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.14, DARK_SANDSTONE);
            f.cuboid(mesh, 0.0, 0.0, 0.09, 0.09, 0.14, h - 0.12, IRON);
            f.cuboid(mesh, 0.0, 0.0, 0.12, 0.12, h - 0.12, h, IRON);
            let at = |w: f32, up: f32| f.at(0.0, w, up);
            beam(mesh, at(0.06, 0.92), at(0.34, 0.84), 0.03, IRON);
            if detailed {
                beam(mesh, at(-0.05, h - 0.2), at(-0.42, 0.75), 0.018, IRON);
                f.cuboid(mesh, 0.0, 0.3, 0.2, 0.16, 0.14, 0.4, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.3, 0.14, 0.10, 0.2, 0.41, WATER);
            }
        }
        thing::BOTTLE_BANKS => {
            for (k, color) in BANKS.into_iter().enumerate() {
                let l = (k as f32 - 1.0) * 1.65;
                if k < 2 {
                    // A round-shouldered bank with its two holes.
                    let base = f.at(l, 0.0, 0.05);
                    frustum(
                        mesh,
                        base,
                        axis,
                        Vec2::new(0.72, 0.62),
                        Vec2::new(0.76, 0.68),
                        h - 0.55,
                        color,
                    );
                    frustum(
                        mesh,
                        base + Vec3::Y * (h - 0.55),
                        axis,
                        Vec2::new(0.76, 0.68),
                        Vec2::new(0.42, 0.34),
                        0.5,
                        color,
                    );
                    if detailed {
                        f.plate(mesh, l, 0.70, h - 0.62, 0.16, 0.10, BLACK);
                        f.plate(mesh, l, 0.70, 0.75, 0.30, 0.22, PAPER);
                    }
                } else {
                    f.cuboid(mesh, l, 0.0, 0.62, 0.58, 0.0, h, color);
                    f.plate(mesh, l, 0.585, h - 0.35, 0.36, 0.14, METAL);
                    if detailed {
                        f.plate(mesh, l, 0.585, 0.8, 0.34, 0.22, PAPER);
                    }
                }
            }
        }
        thing::HYDRANT_SIGN => {
            // A small white plate with a red edge on a short pole.
            f.cuboid(mesh, 0.0, 0.0, 0.025, 0.025, -0.3, h, METAL);
            f.cuboid(mesh, 0.0, 0.035, 0.125, 0.008, h - 0.22, h, RED);
            if detailed {
                f.plate(mesh, 0.0, 0.046, h - 0.11, 0.105, 0.09, PAPER);
                f.plate(mesh, 0.0, 0.049, h - 0.075, 0.06, 0.014, BLACK);
                f.plate(mesh, 0.0, 0.049, h - 0.135, 0.012, 0.045, BLACK);
                f.plate(mesh, 0.0, 0.049, h - 0.13, 0.06, 0.01, BLACK);
            }
        }
        thing::CABINET => {
            // A grey cable cabinet on its foot.
            f.cuboid(
                mesh,
                0.0,
                0.0,
                half.x - 0.03,
                half.y - 0.03,
                -0.3,
                0.15,
                BLACK,
            );
            f.cuboid(mesh, 0.0, 0.0, half.x, half.y, 0.15, h - 0.05, GREY);
            f.cuboid(
                mesh,
                0.0,
                0.0,
                half.x + 0.03,
                half.y + 0.03,
                h - 0.05,
                h,
                METAL,
            );
            if detailed {
                f.plate(mesh, 0.0, half.y + 0.003, 0.62, 0.006, 0.44, BLACK);
                f.plate(mesh, 0.1, half.y + 0.004, 0.65, 0.012, 0.05, METAL);
                f.plate(
                    mesh,
                    -half.x / 2.0,
                    half.y + 0.003,
                    h - 0.2,
                    0.12,
                    0.03,
                    BLACK,
                );
            }
        }
        _ => {
            // A yellow post box on its pole.
            f.cuboid(mesh, 0.0, -0.05, 0.035, 0.035, -0.3, h - 0.4, METAL);
            f.cuboid(mesh, 0.0, 0.0, half.x, half.y, h - 0.62, h - 0.04, YELLOW);
            f.cuboid(
                mesh,
                0.0,
                0.0,
                half.x + 0.015,
                half.y + 0.015,
                h - 0.04,
                h,
                YELLOW,
            );
            if detailed {
                f.plate(
                    mesh,
                    0.0,
                    half.y + 0.003,
                    h - 0.13,
                    half.x - 0.05,
                    0.018,
                    BLACK,
                );
                f.plate(mesh, 0.0, half.y + 0.003, h - 0.40, 0.10, 0.08, PAPER);
            }
        }
    }
}

/// A flat ring at `center` between two radii, facing up.
fn rim(mesh: &mut FlatMesh, center: Vec3, outer: f32, inner: f32, sides: usize, color: [f32; 4]) {
    let at = |k: usize, r: f32| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * r;
        center + Vec3::new(a.x, 0.0, a.y)
    };
    for k in 0..sides {
        mesh.triangle([at(k, outer), at(k + 1, outer), at(k, inner)], color);
        mesh.triangle([at(k + 1, outer), at(k + 1, inner), at(k, inner)], color);
    }
}
