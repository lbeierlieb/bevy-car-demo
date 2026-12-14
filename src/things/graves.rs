//! Cemeteries' graves (the bake's `cemetery.rs` lays them out in rows): German village
//! graves, a stone kerb round a bed (planted, gravel, ivy or a slab), a headstone at its
//! head (an upright stone, a rounded one, a cross, or a wide low one) in grey or black
//! granite, sandstone or red granite, some with a grave lantern. Thousands of them, so few
//! triangles: the simple level is the kerb, the bed and the stone; the detailed level adds
//! the flowers, the lantern and the stone's base.

use bevy::prelude::*;

use super::wayside::Frame;
use super::{Thing, blob};
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Terrain};

/// The stones, by the variant's bits 4–5.
const STONES: [[f32; 4]; 4] = [
    [0.52, 0.52, 0.54, 1.0],
    [0.13, 0.13, 0.14, 1.0],
    [0.72, 0.62, 0.48, 1.0],
    [0.50, 0.30, 0.27, 1.0],
];
/// The kerbs: lighter stone.
const KERB: [[f32; 4]; 4] = [
    [0.62, 0.62, 0.62, 1.0],
    [0.30, 0.30, 0.31, 1.0],
    [0.74, 0.66, 0.54, 1.0],
    [0.60, 0.44, 0.40, 1.0],
];
const SOIL: [f32; 4] = [0.24, 0.19, 0.14, 1.0];
const GRAVEL: [f32; 4] = [0.80, 0.79, 0.75, 1.0];
const IVY: [f32; 4] = [0.12, 0.28, 0.12, 1.0];
const LEAVES: [f32; 4] = [0.20, 0.40, 0.17, 1.0];
/// Flowers on a planted bed, by hash.
const FLOWERS: [[f32; 4]; 4] = [
    [0.80, 0.15, 0.15, 1.0],
    [0.92, 0.85, 0.30, 1.0],
    [0.85, 0.85, 0.88, 1.0],
    [0.55, 0.25, 0.60, 1.0],
];
const LANTERN: [f32; 4] = [0.65, 0.10, 0.10, 1.0];

/// Whether a kind is one of these.
pub fn is_grave(kind: u8) -> bool {
    (thing::GRAVES..thing::SOLAR).contains(&usize::from(kind))
}

/// Draws one grave (`n` its place in the list, for its flowers' colours).
pub fn draw(terrain: &Terrain, t: &Thing, n: u32, mesh: &mut FlatMesh, detailed: bool) {
    let ground = terrain.sample(t.at.x, t.at.y).0;
    let axis = Vec2::from_angle(t.angle);
    let f = Frame {
        base: Vec3::new(t.at.x, ground, t.at.y),
        axis,
        side: axis.perp(),
    };
    let (half, h) = t.size();
    let v = t.variant;
    let (bed, shape, stone) = (v & 3, (v >> 2) & 3, usize::from((v >> 4) & 3));
    let lantern = v & 64 != 0;
    let urn = t.kind == thing::URN_GRAVE;
    let (color, kerb) = (STONES[stone], KERB[stone]);
    // The kerb all round, the bed inside it (a slab, or the bed's top a hair over the kerb's
    // floor).
    let top = 0.12;
    f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.1, top, kerb);
    let inset = 0.07;
    let (bl, bw) = (half.x - inset, half.y - inset);
    let bed_color = match bed {
        0 => SOIL,
        1 => GRAVEL,
        2 => IVY,
        _ => color,
    };
    let corners =
        [(-bl, -bw), (bl, -bw), (bl, bw), (-bl, bw)].map(|(l, w)| f.at(l, w, top + 0.005));
    mesh.facing([corners[0], corners[1], corners[2]], bed_color, Vec3::Y);
    mesh.facing([corners[0], corners[2], corners[3]], bed_color, Vec3::Y);
    // The headstone at the head (−l), across the grave.
    let head = -half.x + if urn { 0.12 } else { 0.15 };
    let wide = if urn {
        half.y - 0.08
    } else {
        (half.y * 0.75).min(0.7)
    };
    match shape {
        // Upright.
        0 => f.cuboid(mesh, head, 0.0, 0.07, wide, top, h, color),
        // Rounded: a slab with a narrower top.
        1 => {
            f.cuboid(mesh, head, 0.0, 0.07, wide, top, h - 0.12, color);
            f.cuboid(mesh, head, 0.0, 0.07, wide * 0.7, h - 0.12, h, color);
        }
        // A cross.
        2 => {
            f.cuboid(mesh, head, 0.0, 0.06, 0.06, top, h, color);
            let arm = (wide * 0.6).min(0.3);
            f.cuboid(mesh, head, 0.0, 0.06, arm, h - 0.3, h - 0.18, color);
        }
        // Wide and low, lying back a little: a block.
        _ => f.cuboid(
            mesh,
            head + 0.05,
            0.0,
            0.12,
            wide,
            top,
            top + (h - top) * 0.55,
            color,
        ),
    }
    if !detailed {
        return;
    }
    // The stone's base, the flowers or plants, the lantern.
    f.cuboid(mesh, head, 0.0, 0.12, wide + 0.04, top, top + 0.08, kerb);
    if bed == 0 || bed == 2 {
        let pick = |salt: u32| crate::terrain::hash(n ^ salt);
        let flowers = FLOWERS[(pick(0x51) * 4.0) as usize % 4];
        let along = [-0.2, 0.25];
        for (k, &l) in along.iter().enumerate().take(if urn { 1 } else { 2 }) {
            let at = f.at(l * half.x, (pick(k as u32) - 0.5) * half.y, top);
            let shade = if bed == 0 && k == 0 { flowers } else { LEAVES };
            blob(mesh, at, 0.16, 0.25, 5, shade);
        }
    }
    if lantern {
        let side = wide + 0.12;
        let w = if side < half.y - 0.1 {
            side
        } else {
            half.y - 0.15
        };
        f.cuboid(mesh, head + 0.15, w, 0.06, 0.06, top, top + 0.22, LANTERN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::format::class;

    /// Gerach's graves: thousands, every one in a cemetery, clear of roads, paths, drives,
    /// buildings and trees, solid (a box each in the obstacles). `--nocapture` lists where.
    #[test]
    fn gerachs_graves_stand_in_their_cemeteries_and_are_solid() {
        let terrain = Terrain::baked();
        let graves: Vec<&Thing> = (terrain.things.iter())
            .filter(|t| is_grave(t.kind))
            .collect();
        let mut kinds = [0usize; 3];
        for t in &graves {
            kinds[usize::from(t.kind) - thing::GRAVES] += 1;
        }
        println!("{} graves (single, double, urn): {kinds:?}", graves.len());
        assert!(graves.len() > 5000);
        assert!(kinds.iter().all(|&k| k > 300), "{kinds:?}");
        // The buildings by chunk, to find those near.
        let mut houses: std::collections::HashMap<usize, Vec<usize>> = Default::default();
        for (k, b) in terrain.buildings.iter().enumerate() {
            for p in &b.outline {
                let list = houses.entry(terrain.chunk_at(*p)).or_default();
                if list.last() != Some(&k) {
                    list.push(k);
                }
            }
        }
        let inside = |ring: &[Vec2], p: Vec2| {
            let mut inside = false;
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
                {
                    inside = !inside;
                }
            }
            inside
        };
        let mut plants: std::collections::HashMap<usize, Vec<Vec2>> = Default::default();
        for p in &terrain.plants {
            plants.entry(terrain.chunk_at(p.at)).or_default().push(p.at);
        }
        let mut cemeteries = std::collections::BTreeMap::new();
        for t in &graves {
            // No tree stands in it.
            let (half, _) = t.size();
            for &p in plants.get(&terrain.chunk_at(t.at)).into_iter().flatten() {
                let local = Vec2::from_angle(-t.angle).rotate(p - t.at).abs();
                assert!(
                    local.x > half.x || local.y > half.y,
                    "{t:?} on a tree at {p}"
                );
            }
            assert_eq!(terrain.land_class(t.at.x, t.at.y), class::CEMETERY, "{t:?}");
            let (half, _) = t.size();
            let (a, s) = (Vec2::from_angle(t.angle), Vec2::from_angle(t.angle).perp());
            for i in [-1.0, 0.0, 1.0] {
                for j in [-1.0, 0.0, 1.0] {
                    let p = t.at + a * half.x * i + s * half.y * j;
                    assert!(terrain.drive_at(p).is_none(), "{t:?} on a drive");
                    assert!(terrain.road_clearance(p, 1.0) > 0.5, "{t:?} on a path");
                    for &b in houses.get(&terrain.chunk_at(p)).into_iter().flatten() {
                        assert!(
                            !inside(&terrain.buildings[b].outline, p),
                            "{t:?} in a house"
                        );
                    }
                }
            }
            let (n, sum) = cemeteries
                .entry(terrain.chunk_at(t.at))
                .or_insert((0, Vec2::ZERO));
            (*n, *sum) = (*n + 1, *sum + t.at);
        }
        for (chunk, (n, sum)) in &cemeteries {
            println!("chunk {chunk}: {n} graves round {}", *sum / *n as f32);
        }
        // Solid: every grave is a box among the obstacles.
        let obstacles = crate::obstacles::build(&terrain);
        for t in graves.iter().step_by(97) {
            let found = obstacles.near(t.at, 0.5).any(|b| b.center == t.at);
            assert!(found, "{t:?} isn't solid");
        }
    }
}
