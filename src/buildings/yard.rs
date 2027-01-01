//! The old farmyards' walls towards the street with their gates, and the low walls before old
//! homes (`FenceKind::owned`; the bake's `closed_yards.rs` says where): drawn into the houses'
//! meshes, so the houses' shader draws their plaster, stone and boards. The wall is the
//! barn's sandstone or plaster, else the house's; the posts sandstone; the leaves the barn's
//! gate's colour. The simple level is the bodies, the detailed adds copings, caps and braces.

use bevy::prelude::*;

use super::style::{Look, Rgba};
use super::surface::{FAR, Skin, place_wall};
use super::{BuildingKind, HouseMesh, HouseMeshes, SANDSTONE, SILL_STONE, pick, roll, shade};
use crate::fences::{FOOTING, Fence, FenceKind, Home, LOW_WALL};
use crate::terrain::{Building, FlatMesh};

/// How high a wall's base strip is (m).
const BASE: f32 = 0.45;
/// A coping's thickness and how far it stands over the wall's sides (m).
const COPING: [f32; 2] = [0.09, 0.05];

/// A home as its `Look` wants it: a building of `kind` with its id.
fn building(home: &Home, kind: BuildingKind) -> Building {
    Building {
        levels: 0.0,
        outline: Vec::new(),
        flat: false,
        id: if kind == BuildingKind::Barn {
            home.barn
        } else {
            home.house
        },
        kind,
        roof: None,
        roof_colour: None,
        wall_colour: None,
        front: None,
        core: home.core,
        age: home.age,
        tone: None,
        survey: None,
        solar: 0.0,
        shape: None,
        premises: None,
    }
}

/// What a wall of `home`'s is made of, and its posts.
fn masonry(home: &Home, low: bool) -> [(Rgba, Skin); 2] {
    let of = |kind| {
        let look = Look::of(&building(home, kind), kind, None, None, 0);
        (look.wall, look.skin)
    };
    let house = of(BuildingKind::House);
    let wall = match of(BuildingKind::Barn) {
        barn if !low && barn.1 != Skin::Boards => barn,
        _ => house,
    };
    let stone = pick(&SANDSTONE, roll(&building(home, BuildingKind::House), 72));
    let post = match wall.1 {
        Skin::Painted if roll(&building(home, BuildingKind::House), 73) < 0.5 => {
            (shade(wall.0, 1.08), Skin::Painted)
        }
        _ => (stone, Skin::Ashlar),
    };
    [wall, post]
}

/// One piece of `fence`, from ground point `a` to `b`; `ends`: whether it's the fence's first
/// and last.
pub fn draw(out: &mut HouseMeshes, fence: &Fence, home: Home, a: Vec3, b: Vec3, ends: [bool; 2]) {
    let h = fence.height;
    let thick = fence.thickness();
    let detailed = out.detailed.as_deref_mut();
    match fence.kind {
        FenceKind::Leaf => {
            let barn = building(&home, BuildingKind::Barn);
            let gate = Look::of(&barn, BuildingKind::Barn, None, None, 0).gate;
            let low = 0.08;
            let made = (gate, Skin::Boards);
            // (Hung level but for a little: over the ground at its end where that's not far.)
            let hung = Vec3::new(b.x, a.y + (b.y - a.y).clamp(-0.3, 0.3), b.z);
            for mesh in [Some(&mut *out.simple), out.caster.as_deref_mut()]
                .into_iter()
                .flatten()
            {
                body(mesh, a, hung, [low, h], thick, made, FAR, [true; 2]);
            }
            if let Some(mesh) = detailed {
                body(mesh, a, hung, [low, h], thick, made, FAR, [true; 2]);
                braces(mesh, a, hung, [low, h], thick, shade(gate, 0.7));
            }
        }
        _ => {
            let low = fence.kind == FenceKind::LowWall;
            let [wall, post] = masonry(&home, low);
            let (made, top) = match fence.kind {
                FenceKind::Post => (post, h),
                FenceKind::LowWall => (wall, LOW_WALL),
                _ => (wall, h),
            };
            let base = if low { 0.0 } else { BASE };
            let y = [-FOOTING, top];
            if !low && let Some(mesh) = out.caster.as_deref_mut() {
                body(mesh, a, b, y, thick, made, base, ends);
            }
            body(out.simple, a, b, y, thick, made, base, ends);
            if let Some(mesh) = detailed {
                body(mesh, a, b, y, thick, made, base, ends);
                let stone = match fence.kind {
                    FenceKind::Post => shade(post.0, 1.12),
                    _ => shade(SILL_STONE, 0.72),
                };
                let [t, over] = COPING;
                coping(
                    mesh,
                    a,
                    b,
                    [top, top + t],
                    thick + 2.0 * over,
                    over,
                    stone,
                    ends,
                );
            }
        }
    }
}

/// The corners of a box along `a` to `b`, `thick` across: at an end (0, 1), a side (0, 1) and
/// a height over that end's ground.
fn corners(a: Vec3, b: Vec3, thick: f32) -> (impl Fn(usize, usize, f32) -> Vec3, Vec3, Vec3) {
    let along = (b - a).with_y(0.0).normalize_or(Vec3::X);
    let across = Vec3::new(-along.z, 0.0, along.x);
    let at = move |end: usize, side: usize, y: f32| {
        let p = if end == 0 { a } else { b };
        p + across * (side as f32 - 0.5) * thick + Vec3::Y * y
    };
    (at, along, across)
}

/// A body of `made` from `y[0]` to `y[1]` over the ground, its base strip `base` high (`FAR`:
/// none), its end faces where `ends` says so.
#[allow(clippy::too_many_arguments)]
fn body(
    mesh: &mut HouseMesh,
    a: Vec3,
    b: Vec3,
    y: [f32; 2],
    thick: f32,
    (colour, skin): (Rgba, Skin),
    base: f32,
    ends: [bool; 2],
) {
    let (at, along, across) = corners(a, b, thick);
    // (A place on the wall: over its base strip, over the ground, under no eaves.)
    let place = |y: f32| {
        let floor = if base == FAR { -FAR } else { base };
        place_wall(y, floor, 0.0, [FAR; 2])
    };
    let mut face = |q: [Vec3; 4], y: [f32; 4], outward: Vec3| {
        for t in [[0, 1, 2], [0, 2, 3]] {
            mesh.surface(
                t.map(|i| q[i]),
                t.map(|i| place(y[i])),
                colour,
                skin,
                outward,
            );
        }
    };
    let up = [y[0], y[0], y[1], y[1]];
    for side in [0, 1] {
        let q = [
            at(0, side, y[0]),
            at(1, side, y[0]),
            at(1, side, y[1]),
            at(0, side, y[1]),
        ];
        face(q, up, across * (side as f32 - 0.5));
    }
    for end in [0, 1] {
        if ends[end] {
            let q = [
                at(end, 0, y[0]),
                at(end, 1, y[0]),
                at(end, 1, y[1]),
                at(end, 0, y[1]),
            ];
            face(q, up, along * (end as f32 - 0.5));
        }
    }
    face(
        [
            at(0, 0, y[1]),
            at(1, 0, y[1]),
            at(1, 1, y[1]),
            at(0, 1, y[1]),
        ],
        [y[1]; 4],
        Vec3::Y,
    );
}

/// A coping (or a post's cap) on it, standing over by `over` at its `ends` too.
#[allow(clippy::too_many_arguments)]
fn coping(
    mesh: &mut FlatMesh,
    a: Vec3,
    b: Vec3,
    y: [f32; 2],
    wide: f32,
    over: f32,
    colour: Rgba,
    ends: [bool; 2],
) {
    let along = (b - a).with_y(0.0).normalize_or(Vec3::X) * over;
    let a = if ends[0] { a - along } else { a };
    let b = if ends[1] { b + along } else { b };
    let (at, along, across) = corners(a, b, wide);
    let ridge = |end: usize| (at(end, 0, y[1] + 0.05) + at(end, 1, y[1] + 0.05)) / 2.0;
    for side in [0, 1] {
        let out = across * (side as f32 - 0.5);
        let q = [
            at(0, side, y[0]),
            at(1, side, y[0]),
            at(1, side, y[1]),
            at(0, side, y[1]),
        ];
        super::quad(mesh, q, colour, out);
        let q = [at(0, side, y[1]), at(1, side, y[1]), ridge(1), ridge(0)];
        super::quad(mesh, q, colour, out + Vec3::Y);
        // (Its underside, over the wall's face.)
        let inner = at(0, side, y[0]) - out * 2.0 * over;
        let far = at(1, side, y[0]) - out * 2.0 * over;
        super::quad(
            mesh,
            [at(0, side, y[0]), at(1, side, y[0]), far, inner],
            colour,
            -Vec3::Y,
        );
    }
    for end in [0, 1] {
        if ends[end] {
            let q = [
                at(end, 0, y[0]),
                at(end, 1, y[0]),
                at(end, 1, y[1]),
                at(end, 0, y[1]),
            ];
            let out = along * (end as f32 - 0.5);
            super::quad(mesh, q, colour, out);
            mesh.facing(
                [at(end, 0, y[1]), at(end, 1, y[1]), ridge(end)],
                colour,
                out,
            );
        }
    }
}

/// A leaf's frame and brace, on both sides.
fn braces(mesh: &mut FlatMesh, a: Vec3, b: Vec3, y: [f32; 2], thick: f32, colour: Rgba) {
    let (at, _, across) = corners(a, b, thick + 0.03);
    let along = b - a;
    let (wide, tall) = (along.length(), y[1] - y[0]);
    let dir = along.normalize_or(Vec3::X);
    let bar = 0.12;
    for side in [0, 1] {
        let out = across * (side as f32 - 0.5);
        let from = at(0, side, y[0]);
        let mut strip = |p: Vec2, q: Vec2| {
            let (p, q) = (
                from + dir * p.x + Vec3::Y * p.y,
                from + dir * q.x + Vec3::Y * q.y,
            );
            let wide = out.cross(q - p).normalize_or_zero() * bar / 2.0;
            super::quad(mesh, [p - wide, q - wide, q + wide, p + wide], colour, out);
        };
        for k in [0.12, 0.88] {
            strip(Vec2::new(0.05, k * tall), Vec2::new(wide - 0.05, k * tall));
        }
        if wide > 1.4 {
            strip(
                Vec2::new(0.1, 0.15 * tall),
                Vec2::new(wide - 0.1, 0.85 * tall),
            );
        }
    }
}
