//! The map's placed things: the things in the gardens (the bake's `things.rs` places
//! them; see "Plots" in `src/editor/CLAUDE.md`): patios, sheds, trampolines and swings,
//! vegetable beds, washing lines, firewood, bushes along hedges, bins, letterboxes, and on
//! farms hay bales, trailers and manure heaps; and the objects from OSM by the way and in
//! the country (`wayside`: crosses, shrines, memorials, bus stops, hunting stands); and the
//! tall things and the power's (`tall`: masts, towers, flagpoles, transformer stations,
//! substations' yards, wind turbines; seen from afar, see its head), and power lines'
//! supports (`power`: lattice towers, poles; their wires are `wires`'), the pitches'
//! goals, nets, hoops and floodlights (`sport`, which paints their lines too), the
//! cemeteries' graves (`graves`), the solar parks' tables (`solar`), signs (`signs`) and
//! what stands about a village (`village`: fountains, notice boards …). Simple
//! meshes built here, drawn with the other objects of their chunk (`Things::mesh`), and
//! solid: a box each in the obstacle grid (`solid`, `format::thing::BOX` with the thing's
//! height), the same on the server and in the game, as the map is.

pub mod graves;
pub mod letters;
pub mod power;
pub mod signs;
pub mod solar;
pub mod sport;
pub mod tall;
mod village;
mod wayside;
pub mod wires;

use bevy::prelude::*;

use crate::physics::collision::Upright;
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Terrain};

/// A placed thing: its kind (`format::thing`), its look (`format::thing::VARIANTS`), its
/// middle, the way its length runs (radians from +x towards +z, as the bake writes it)
/// and its height (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thing {
    pub kind: u8,
    pub variant: u8,
    pub at: Vec2,
    pub angle: f32,
    pub height: f32,
}

impl Thing {
    /// Its solid box's half length and half width, and its height.
    pub fn size(&self) -> (Vec2, f32) {
        let [l, w, _] = thing::half(self.kind, self.variant);
        (Vec2::new(l as f32, w as f32), self.height)
    }

    fn axis(&self) -> Vec2 {
        Vec2::from_angle(self.angle)
    }
}

/// A thing's box for collisions: from below the ground to its top (a solar table's from
/// below its lowest corner: it's long, on sloping ground too).
pub fn solid(terrain: &Terrain, thing: &Thing) -> Upright {
    let (half, height) = thing.size();
    let ground = terrain.sample(thing.at.x, thing.at.y).0;
    let lowest = if solar::is_solar(thing.kind) {
        let (a, s) = (thing.axis(), thing.axis().perp());
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(i, j)| thing.at + a * half.x * i + s * half.y * j)
            .iter()
            .map(|p| terrain.sample(p.x, p.y).0)
            .fold(ground, f32::min)
    } else {
        ground
    };
    Upright {
        center: thing.at,
        half,
        bottom: lowest - 0.5,
        top: ground + height,
        angle: thing.angle,
    }
}

/// Where a chunk's things go: the bulky ones, which cast shadows (`casts`), the graves
/// (the scenery's `Small` layer: no shadows, seen from afar), the others (the `Fine`
/// layer: drawn only near), the solar tables' panels (the `Panels` layer) and the
/// place-name signs' letters (the `Letters` layer).
pub struct ThingMeshes<'a> {
    pub casting: &'a mut FlatMesh,
    pub low: &'a mut FlatMesh,
    pub fine: &'a mut FlatMesh,
    pub panels: &'a mut FlatMesh,
    pub letters: &'a mut FlatMesh,
}

/// The things, by the chunk each one's middle is in.
pub struct Things {
    by_chunk: Vec<Vec<usize>>,
}

impl Things {
    pub fn new(terrain: &Terrain) -> Self {
        let mut by_chunk = vec![Vec::new(); terrain.chunk_count()];
        for (i, thing) in terrain.things.iter().enumerate() {
            by_chunk[terrain.chunk_at(thing.at)].push(i);
        }
        Self { by_chunk }
    }

    /// The things of one chunk into `out`; `detailed` as the houses (the objects' small
    /// pieces).
    pub fn mesh(&self, terrain: &Terrain, index: usize, out: &mut ThingMeshes, detailed: bool) {
        self.mesh_but(terrain, index, out, detailed, None);
    }

    /// `mesh`, but for the things of the kind `without`.
    pub fn mesh_but(
        &self,
        terrain: &Terrain,
        index: usize,
        out: &mut ThingMeshes,
        detailed: bool,
        without: Option<u8>,
    ) {
        for &i in &self.by_chunk[index] {
            let thing = &terrain.things[i];
            if Some(thing.kind) == without {
                continue;
            }
            if solar::is_solar(thing.kind) {
                solar::draw(terrain, thing, out.panels, out.fine, detailed);
                continue;
            }
            if signs::is_sign(thing.kind) {
                signs::draw(terrain, thing, out.fine, out.letters, detailed);
                continue;
            }
            let mesh = if casts(thing.kind) {
                &mut *out.casting
            } else if graves::is_grave(thing.kind) {
                &mut *out.low
            } else {
                &mut *out.fine
            };
            let id = terrain.id(crate::terrain::List::Things, i);
            draw(terrain, thing, id as u32, mesh, detailed);
        }
    }

    /// The outlines of the things in and round chunk `index` that low plants would show
    /// through: low ones and those with a floor of their own.
    pub fn floors(&self, terrain: &Terrain, index: usize) -> impl Iterator<Item = Vec<Vec2>> {
        let (lo, hi) = terrain.chunk_bounds(index);
        (terrain.chunks_near((lo + hi) / 2.0, terrain.chunk_side() / 2.0 + 5.0))
            .flat_map(|chunk| self.by_chunk[chunk].iter())
            .map(|&i| &terrain.things[i])
            .filter(|thing| {
                matches!(
                    thing.kind,
                    thing::PATIO
                        | thing::BED
                        | thing::FIREWOOD
                        | thing::BINS
                        | thing::MANURE
                        | thing::CHAPEL
                        | thing::WAR_MEMORIAL
                        | thing::BUS_SHELTER
                        | thing::TRANSFORMER
                )
            })
            .map(|thing| {
                let (along, half) = (thing.axis(), thing.size().0 + 0.1);
                [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .map(|(a, b)| thing.at + along * (a * half.x) + along.perp() * (b * half.y))
                    .to_vec()
            })
    }

    /// The gardens' bushes of one chunk as `trees::placed` draws them.
    pub fn bushes<'a>(
        &'a self,
        terrain: &'a Terrain,
        index: usize,
    ) -> impl Iterator<Item = crate::trees::Tree> + 'a {
        (self.by_chunk[index].iter()).filter_map(|&i| {
            let thing = &terrain.things[i];
            (thing.kind == thing::BUSH).then(|| {
                let ground = terrain.sample(thing.at.x, thing.at.y).0;
                let seed = terrain.id(crate::terrain::List::Things, i) as u32;
                let foot = Vec3::new(thing.at.x, ground, thing.at.y);
                let (half, height) = thing.size();
                crate::trees::Tree::bush(foot, half.x, height, seed)
            })
        })
    }
}

/// Whether a kind casts a shadow: the bulky ones (sheds, trampolines, bushes, hay bales,
/// trailers, manure heaps) and the objects seen from afar (crosses, shrines, chapels,
/// memorials, bus shelters, hunting stands) and the tall things and the power's (`tall`:
/// masts, towers, transformer stations, turbines …), the pitches' goals, hoops and
/// floodlights. The rest (patio sets, swings, beds, washing
/// lines, firewood, bins, letterboxes, bus stops' signs and benches) are too small or
/// open for their shadow to show and stay out of the shadow pass (and are drawn only
/// near).
pub fn casts(kind: u8) -> bool {
    matches!(
        kind,
        thing::SHED
            | thing::TRAMPOLINE
            | thing::BUSH
            | thing::HAY
            | thing::TRAILER
            | thing::MANURE
            | thing::CROSS
            | thing::SHRINE
            | thing::CHAPEL
            | thing::MEMORIAL
            | thing::WAR_MEMORIAL
            | thing::BUS_SHELTER
            | thing::HUNTING_STAND
            | thing::GOAL
            | thing::SMALL_GOAL
            | thing::HOOP
            | thing::FLOODLIGHT
    ) || tall::is_tall(kind)
        || village::casts(kind)
}

const WOOD: [f32; 4] = [0.45, 0.32, 0.20, 1.0];
const DARK_WOOD: [f32; 4] = [0.30, 0.21, 0.14, 1.0];
const WHITE: [f32; 4] = [0.85, 0.85, 0.82, 1.0];
const METAL: [f32; 4] = [0.55, 0.57, 0.58, 1.0];
const BLACK: [f32; 4] = [0.08, 0.08, 0.09, 1.0];
const SLABS: [f32; 4] = [0.70, 0.66, 0.60, 1.0];
const SOIL: [f32; 4] = [0.26, 0.18, 0.12, 1.0];
const GREENS: [f32; 4] = [0.25, 0.45, 0.18, 1.0];
const LEAVES: [f32; 4] = [0.20, 0.38, 0.16, 1.0];
const ROOF: [f32; 4] = [0.25, 0.26, 0.28, 1.0];
const STRAW: [f32; 4] = [0.80, 0.68, 0.38, 1.0];
const MANURE: [f32; 4] = [0.24, 0.17, 0.11, 1.0];
const TRAILER: [f32; 4] = [0.20, 0.45, 0.25, 1.0];
/// Parasols' and bin lids' colours, picked by hash.
const CLOTHS: [[f32; 4]; 4] = [
    [0.85, 0.80, 0.65, 1.0],
    [0.70, 0.20, 0.15, 1.0],
    [0.20, 0.40, 0.25, 1.0],
    [0.20, 0.30, 0.55, 1.0],
];
const LIDS: [[f32; 4]; 4] = [
    [0.15, 0.15, 0.15, 1.0],
    [0.15, 0.30, 0.60, 1.0],
    [0.80, 0.65, 0.10, 1.0],
    [0.40, 0.25, 0.15, 1.0],
];

/// One thing, `n` its place (for its hashed colours).
fn draw(terrain: &Terrain, thing: &Thing, n: u32, mesh: &mut FlatMesh, detailed: bool) {
    if wayside::is_wayside(thing.kind) {
        wayside::draw(terrain, thing, mesh, detailed);
        return;
    }
    if village::is_village(thing.kind) {
        village::draw(terrain, thing, mesh, detailed);
        return;
    }
    if signs::is_sign(thing.kind) {
        let mut letters = FlatMesh::default();
        signs::draw(terrain, thing, mesh, &mut letters, detailed);
        mesh.append(letters);
        return;
    }
    if tall::is_tall(thing.kind) {
        tall::draw(terrain, thing, mesh, detailed);
        return;
    }
    if sport::is_sport(thing.kind) {
        sport::draw(terrain, thing, mesh, detailed);
        return;
    }
    if graves::is_grave(thing.kind) {
        graves::draw(terrain, thing, n, mesh, detailed);
        return;
    }
    if solar::is_solar(thing.kind) {
        let mut fine = FlatMesh::default();
        solar::draw(terrain, thing, mesh, &mut fine, detailed);
        mesh.append(fine);
        return;
    }
    let ground = terrain.sample(thing.at.x, thing.at.y).0;
    let axis = thing.axis();
    let side = axis.perp();
    // A point in the thing's frame: along its axis, across it, up from the ground.
    let at = |l: f32, w: f32, up: f32| {
        let p = thing.at + axis * l + side * w;
        Vec3::new(p.x, ground + up, p.y)
    };
    let pick = |colors: &[[f32; 4]]| {
        colors[(crate::terrain::hash(n) * colors.len() as f32) as usize % colors.len()]
    };
    let (half, height) = thing.size();
    let cuboid =
        |mesh: &mut FlatMesh, l: f32, w: f32, hl: f32, hw: f32, y0: f32, y1: f32, color| {
            cuboid(mesh, at(l, w, 0.0), axis, Vec2::new(hl, hw), y0, y1, color);
        };
    match thing.kind {
        thing::PATIO => {
            // Slabs a little wider than the set, the table, two chairs, the parasol.
            let r = half.x + 0.4;
            let corners = [(-r, -r), (r, -r), (r, r), (-r, r)].map(|(l, w)| {
                let p = thing.at + axis * l + side * w;
                Vec3::new(p.x, terrain.sample(p.x, p.y).0 + 0.03, p.y)
            });
            mesh.triangle([corners[0], corners[1], corners[2]], SLABS);
            mesh.triangle([corners[0], corners[2], corners[3]], SLABS);
            cuboid(mesh, 0.0, 0.0, 0.5, 0.5, 0.70, 0.75, WHITE);
            cuboid(mesh, 0.0, 0.0, 0.05, 0.05, -0.1, 0.70, WHITE);
            for w in [-0.85, 0.85] {
                cuboid(mesh, 0.0, w, 0.22, 0.22, 0.0, 0.45, WHITE);
                cuboid(mesh, 0.0, w * 1.2, 0.22, 0.03, 0.45, 0.9, WHITE);
            }
            cuboid(mesh, 0.0, 0.0, 0.025, 0.025, 0.75, height - 0.2, METAL);
            cone(
                mesh,
                at(0.0, 0.0, height),
                at(0.0, 0.0, height - 0.35),
                half.x + 0.2,
                8,
                pick(&CLOTHS),
            );
        }
        thing::SHED => {
            let wall = height - 0.6;
            cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.2, wall, WOOD);
            gable(
                mesh,
                at(0.0, 0.0, 0.0),
                axis,
                half + 0.15,
                wall,
                height,
                ROOF,
                WOOD,
            );
            cuboid(
                mesh,
                half.x - 0.5,
                -half.y - 0.01,
                0.4,
                0.02,
                0.0,
                1.8,
                DARK_WOOD,
            );
        }
        thing::TRAMPOLINE => {
            let r = half.x;
            ring(mesh, at(0.0, 0.0, 0.0), r, 0.8, 0.9, 12, METAL);
            disc(mesh, at(0.0, 0.0, 0.86), r - 0.1, 12, BLACK);
            for k in 0..3 {
                let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 3.0) * (r - 0.05);
                cuboid(mesh, a.dot(axis), a.dot(side), 0.03, 0.03, -0.1, 0.8, METAL);
            }
        }
        thing::SWING => {
            let (l, w) = (half.x - 0.1, half.y);
            for end in [-l, l] {
                for out in [-w, w] {
                    beam(mesh, at(end, out, -0.1), at(end, 0.0, height), 0.05, WOOD);
                }
            }
            beam(
                mesh,
                at(-l, 0.0, height - 0.05),
                at(l, 0.0, height - 0.05),
                0.06,
                WOOD,
            );
            for seat in [-0.5 * l, 0.5 * l] {
                for rope in [-0.2, 0.2] {
                    beam(
                        mesh,
                        at(seat + rope, 0.0, height - 0.1),
                        at(seat + rope, 0.0, 0.45),
                        0.01,
                        BLACK,
                    );
                }
                cuboid(mesh, seat, 0.0, 0.25, 0.12, 0.40, 0.45, pick(&CLOTHS));
            }
        }
        thing::BED => {
            cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.2, height, WOOD);
            cuboid(
                mesh,
                0.0,
                0.0,
                half.x - 0.05,
                half.y - 0.05,
                height - 0.05,
                height + 0.01,
                SOIL,
            );
            for k in [-0.6, 0.0, 0.6] {
                cuboid(
                    mesh,
                    k * half.x,
                    0.0,
                    0.18,
                    0.25,
                    height,
                    height + 0.25,
                    GREENS,
                );
            }
        }
        thing::WASHING_LINE => {
            cuboid(mesh, 0.0, 0.0, 0.03, 0.03, -0.2, height, METAL);
            let tips: Vec<Vec3> = (0..4)
                .map(|k| {
                    let a = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_2 + 0.4) * 1.4;
                    at(a.dot(axis), a.dot(side), height - 0.2)
                })
                .collect();
            for k in 0..4 {
                beam(mesh, at(0.0, 0.0, height), tips[k], 0.02, METAL);
                beam(mesh, tips[k], tips[(k + 1) % 4], 0.006, WHITE);
            }
        }
        thing::FIREWOOD => {
            cuboid(
                mesh,
                0.0,
                0.0,
                half.x,
                half.y,
                -0.1,
                height - 0.15,
                DARK_WOOD,
            );
            cuboid(
                mesh,
                0.0,
                0.0,
                half.x + 0.1,
                half.y + 0.1,
                height - 0.15,
                height,
                ROOF,
            );
        }
        thing::BUSH => {
            let shade = if crate::terrain::hash(n) < 0.5 {
                LEAVES
            } else {
                GREENS
            };
            blob(mesh, at(0.0, 0.0, 0.0), half.x, height, 6, shade);
        }
        thing::BINS => {
            // Each 0.6 wide, 0.75 deep, 1.05 high, a little apart.
            for (k, l) in [-0.32f32, 0.32].iter().enumerate() {
                cuboid(mesh, *l, 0.0, 0.29, 0.36, -0.1, height - 0.06, ROOF);
                let lid = LIDS[(crate::terrain::hash(n + k as u32) * 4.0) as usize % 4];
                cuboid(mesh, *l, 0.0, 0.3, 0.375, height - 0.06, height, lid);
            }
        }
        thing::LETTERBOX => {
            cuboid(mesh, 0.0, 0.0, 0.04, 0.04, -0.2, height - 0.3, METAL);
            cuboid(mesh, 0.0, 0.0, 0.2, 0.15, height - 0.3, height, pick(&LIDS));
        }
        thing::HAY => {
            ring(mesh, at(0.0, 0.0, 0.0), half.x, -0.1, height, 10, STRAW);
            disc(mesh, at(0.0, 0.0, height), half.x, 10, STRAW);
        }
        thing::TRAILER => {
            cuboid(mesh, 0.0, 0.0, half.x, half.y, 0.6, 0.75, TRAILER);
            for w in [-half.y, half.y] {
                cuboid(mesh, 0.0, w * 0.97, half.x, 0.04, 0.75, height, TRAILER);
            }
            for l in [-half.x, half.x] {
                cuboid(mesh, l * 0.98, 0.0, 0.04, half.y, 0.75, height, TRAILER);
            }
            for w in [-half.y + 0.15, half.y - 0.15] {
                cuboid(mesh, 0.0, w, 0.35, 0.12, 0.0, 0.7, BLACK);
            }
            beam(
                mesh,
                at(half.x, 0.0, 0.6),
                at(half.x + 1.2, 0.0, 0.45),
                0.05,
                METAL,
            );
        }
        thing::MANURE => {
            let top = Vec2::new(half.x * 0.55, half.y * 0.5);
            frustum(
                mesh,
                at(0.0, 0.0, -0.1),
                axis,
                half,
                top,
                height + 0.1,
                MANURE,
            );
        }
        _ => {}
    }
}

/// A box on the ground at `base`, its length along `axis`, `half` its half sides, from
/// `y0` to `y1` above `base`; no bottom.
pub(crate) fn cuboid(
    mesh: &mut FlatMesh,
    base: Vec3,
    axis: Vec2,
    half: Vec2,
    y0: f32,
    y1: f32,
    color: [f32; 4],
) {
    frustum_between(mesh, base, axis, half, half, y0, y1, color);
}

/// A box narrowing from `bottom` half sides to `top` ones over `height`.
fn frustum(
    mesh: &mut FlatMesh,
    base: Vec3,
    axis: Vec2,
    bottom: Vec2,
    top: Vec2,
    height: f32,
    color: [f32; 4],
) {
    frustum_between(mesh, base, axis, bottom, top, 0.0, height, color);
}

#[allow(clippy::too_many_arguments)]
fn frustum_between(
    mesh: &mut FlatMesh,
    base: Vec3,
    axis: Vec2,
    bottom: Vec2,
    top: Vec2,
    y0: f32,
    y1: f32,
    color: [f32; 4],
) {
    let side = axis.perp();
    let corner = |half: Vec2, y: f32, i: f32, j: f32| {
        let p = axis * half.x * i + side * half.y * j;
        base + Vec3::new(p.x, y, p.y)
    };
    let around = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    let middle = base + Vec3::Y * (y0 + y1) / 2.0;
    for k in 0..4 {
        let (a, b) = (around[k], around[(k + 1) % 4]);
        let q = [
            corner(bottom, y0, a.0, a.1),
            corner(bottom, y0, b.0, b.1),
            corner(top, y1, a.0, a.1),
            corner(top, y1, b.0, b.1),
        ];
        let out = (q[0] + q[1] + q[2] + q[3]) / 4.0 - middle;
        mesh.facing([q[0], q[1], q[2]], color, out);
        mesh.facing([q[1], q[3], q[2]], color, out);
    }
    let t = around.map(|(i, j)| corner(top, y1, i, j));
    mesh.facing([t[0], t[1], t[2]], color, Vec3::Y);
    mesh.facing([t[0], t[2], t[3]], color, Vec3::Y);
}

/// A tube narrowing from `r0` to `r1` round `base`, from `y0` to `y1` above it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn taper(
    mesh: &mut FlatMesh,
    base: Vec3,
    r0: f32,
    r1: f32,
    y0: f32,
    y1: f32,
    sides: usize,
    color: [f32; 4],
) {
    let at = |k: usize, r: f32, y: f32| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * r;
        base + Vec3::new(a.x, y, a.y)
    };
    for k in 0..sides {
        let out = (at(k, r0, 0.0) + at(k + 1, r0, 0.0)) / 2.0 - base;
        mesh.facing(
            [at(k, r0, y0), at(k + 1, r0, y0), at(k, r1, y1)],
            color,
            out,
        );
        mesh.facing(
            [at(k + 1, r0, y0), at(k + 1, r1, y1), at(k, r1, y1)],
            color,
            out,
        );
    }
}

/// A square beam `half` thick from `a` to `b`, any way; no ends.
pub(crate) fn beam(mesh: &mut FlatMesh, a: Vec3, b: Vec3, half: f32, color: [f32; 4]) {
    let along = (b - a).normalize_or(Vec3::Y);
    let u = along.any_orthonormal_vector() * half;
    let v = along.cross(u);
    let around = [u + v, u - v, -u - v, -u + v];
    for k in 0..4 {
        let (p, q) = (around[k], around[(k + 1) % 4]);
        let out = p + q;
        mesh.facing([a + p, a + q, b + p], color, out);
        mesh.facing([a + q, b + q, b + p], color, out);
    }
}

/// An upright tube's outside of `radius` round `base`, from `y0` to `y1` above it.
pub(crate) fn ring(
    mesh: &mut FlatMesh,
    base: Vec3,
    radius: f32,
    y0: f32,
    y1: f32,
    sides: usize,
    color: [f32; 4],
) {
    let at = |k: usize, y: f32| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * radius;
        base + Vec3::new(a.x, y, a.y)
    };
    for k in 0..sides {
        let out = (at(k, 0.0) + at(k + 1, 0.0)) / 2.0 - base;
        mesh.facing([at(k, y0), at(k + 1, y0), at(k, y1)], color, out);
        mesh.facing([at(k + 1, y0), at(k + 1, y1), at(k, y1)], color, out);
    }
}

/// A flat round top at `center`.
fn disc(mesh: &mut FlatMesh, center: Vec3, radius: f32, sides: usize, color: [f32; 4]) {
    let at = |k: usize| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * radius;
        center + Vec3::new(a.x, 0.0, a.y)
    };
    for k in 1..sides - 1 {
        mesh.facing([at(0), at(k), at(k + 1)], color, Vec3::Y);
    }
}

/// A cone from its `apex` down to a ring of `radius` round `rim` (a parasol), both sides.
fn cone(mesh: &mut FlatMesh, apex: Vec3, rim: Vec3, radius: f32, sides: usize, color: [f32; 4]) {
    let at = |k: usize| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * radius;
        rim + Vec3::new(a.x, 0.0, a.y)
    };
    for k in 0..sides {
        let tri = [apex, at(k), at(k + 1)];
        mesh.facing(tri, color, Vec3::Y);
        mesh.facing(tri, color, -Vec3::Y);
    }
}

/// A rounded bush: a ring of `sides` points at half its height, pointed top and base.
fn blob(mesh: &mut FlatMesh, base: Vec3, radius: f32, height: f32, sides: usize, color: [f32; 4]) {
    let (top, bottom) = (base + Vec3::Y * height, base - Vec3::Y * 0.1);
    let at = |k: usize| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * radius;
        base + Vec3::new(a.x, height * 0.45, a.y)
    };
    for k in 0..sides {
        let (p, q) = (at(k), at(k + 1));
        let out = (p + q) / 2.0 - (base + Vec3::Y * height * 0.45);
        mesh.facing([top, p, q], color, out + Vec3::Y * 0.5);
        mesh.facing([bottom, p, q], color, out - Vec3::Y * 0.5);
    }
}

/// A gabled roof over a box of `half` sides on `base`: its eaves at `eaves`, its ridge
/// along `axis` at `ridge`, with gable ends of `wall` colour.
#[allow(clippy::too_many_arguments)]
fn gable(
    mesh: &mut FlatMesh,
    base: Vec3,
    axis: Vec2,
    half: Vec2,
    eaves: f32,
    ridge: f32,
    roof: [f32; 4],
    wall: [f32; 4],
) {
    let side = axis.perp();
    let p = |l: f32, w: f32, y: f32| {
        let q = axis * l + side * w;
        base + Vec3::new(q.x, y, q.y)
    };
    for w in [-half.y, half.y] {
        let out = Vec3::new(side.x * w, half.y, side.y * w);
        let q = [
            p(-half.x, w, eaves),
            p(half.x, w, eaves),
            p(-half.x, 0.0, ridge),
            p(half.x, 0.0, ridge),
        ];
        mesh.facing([q[0], q[1], q[2]], roof, out);
        mesh.facing([q[1], q[3], q[2]], roof, out);
    }
    for l in [-half.x, half.x] {
        let out = Vec3::new(axis.x * l, 0.0, axis.y * l);
        mesh.facing(
            [
                p(l, -half.y + 0.15, eaves),
                p(l, half.y - 0.15, eaves),
                p(l, 0.0, ridge),
            ],
            wall,
            out,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::format::class;

    /// Gerach's things stand clear of every drive, path, road and fence, none on another;
    /// and they're solid alike on the server (the map read anew) and in the game.
    #[test]
    fn gerachs_things_stand_clear_and_solid_alike() {
        let terrain = Terrain::baked();
        assert!(
            terrain.things.len() > 5000,
            "{} things",
            terrain.things.len()
        );
        let mut kinds = [0usize; thing::KINDS];
        for t in &terrain.things {
            kinds[t.kind as usize] += 1;
        }
        println!("{} things by kind: {kinds:?}", terrain.things.len());
        // (Farms are few: hay, trailers and manure heaps together.)
        let farms = thing::HAY as usize..thing::GARDEN;
        assert!(kinds[..farms.start].iter().all(|&k| k > 100), "{kinds:?}");
        assert!(kinds[farms].iter().sum::<usize>() > 0, "{kinds:?}");
        // The box's corners, sides' middles and middle.
        let samples = |t: &Thing| {
            let (half, _) = t.size();
            let (a, s) = (t.axis(), t.axis().perp());
            let mut out = Vec::new();
            for i in [-1.0, 0.0, 1.0] {
                for j in [-1.0, 0.0, 1.0] {
                    out.push(t.at + a * half.x * i + s * half.y * j);
                }
            }
            out
        };
        // The fences in cells, to find those near.
        // A fence's piece: its ends and half its thickness.
        type Piece = (Vec2, Vec2, f32);
        let mut cells: std::collections::HashMap<(i32, i32), Vec<Piece>> = Default::default();
        let cell = |p: Vec2| ((p.x / 8.0).floor() as i32, (p.y / 8.0).floor() as i32);
        for fence in &terrain.fences {
            let half = if fence.kind == crate::fences::FenceKind::Hedge {
                0.45
            } else {
                0.15
            };
            for w in fence.points.windows(2) {
                let (lo, hi) = (cell(w[0].min(w[1])), cell(w[0].max(w[1])));
                for x in lo.0..=hi.0 {
                    for z in lo.1..=hi.1 {
                        cells.entry((x, z)).or_default().push((w[0], w[1], half));
                    }
                }
            }
        }
        for t in &terrain.things {
            for p in samples(t) {
                assert!(terrain.drive_at(p).is_none(), "{t:?} on a drive or path");
                assert!(terrain.road_clearance(p, 1.0) > 0.5, "{t:?} on a road");
                assert_ne!(terrain.land_class(p.x, p.y), class::WATER, "{t:?} in water");
                let c = cell(p);
                for &(a, b, half) in cells.get(&c).into_iter().flatten() {
                    let along = (p - a).dot(b - a) / a.distance_squared(b).max(1e-9);
                    let off = a.lerp(b, along.clamp(0.0, 1.0)).distance(p);
                    assert!(off > half, "{t:?} on a fence");
                }
            }
        }
        // None overlaps another: each keeps its reach from the others' (a solar table its
        // box).
        let reach = |t: &Thing| thing::REACH[t.kind as usize] as f32;
        let apart = |t: &Thing, u: &Thing| {
            if solar::is_solar(t.kind) {
                let (half, _) = t.size();
                let d = u.at - t.at;
                let along = Vec2::new(d.dot(t.axis()).abs(), d.dot(t.axis().perp()).abs());
                (along - half).max(Vec2::ZERO).length() >= reach(u) - 0.01
            } else {
                t.at.distance(u.at) >= reach(t) + reach(u) - 0.01
            }
        };
        let mut near: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
        for (i, t) in terrain.things.iter().enumerate() {
            near.entry(cell(t.at)).or_default().push(i);
        }
        for (i, t) in terrain.things.iter().enumerate() {
            let c = cell(t.at);
            for x in c.0 - 1..=c.0 + 1 {
                for z in c.1 - 1..=c.1 + 1 {
                    for &j in near.get(&(x, z)).into_iter().flatten() {
                        let u = &terrain.things[j];
                        // (Graves stand in rows, side by side, and so do solar tables.)
                        let rows = (graves::is_grave(t.kind) && graves::is_grave(u.kind))
                            || (solar::is_solar(t.kind) && solar::is_solar(u.kind));
                        let apart = if solar::is_solar(u.kind) {
                            apart(u, t)
                        } else {
                            apart(t, u)
                        };
                        assert!(i == j || rows || apart, "{t:?} on {u:?}");
                    }
                }
            }
        }
        // The same boxes from the map read anew (as a server's is).
        #[cfg(not(target_arch = "wasm32"))]
        {
            let solids: Vec<Upright> = terrain.things.iter().map(|t| solid(&terrain, t)).collect();
            let again = Terrain::parse(Terrain::baked_file()).unwrap();
            let theirs: Vec<Upright> = again.things.iter().map(|t| solid(&again, t)).collect();
            assert_eq!(theirs.len(), solids.len());
            assert!(
                theirs
                    .iter()
                    .zip(&solids)
                    .all(|(a, b)| a.center == b.center && a.top == b.top)
            );
            let (ours, theirs) = (
                crate::obstacles::build(&terrain),
                crate::obstacles::build(&again),
            );
            assert_eq!(ours.len(), theirs.len());
        }
    }

    /// What the things cost: triangles and build time of the densest chunk's (by
    /// things, and by solar tables' module columns), the average over chunks with any.
    /// `cargo test --profile release-dev things_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn things_cost() {
        let terrain = Terrain::baked();
        let things = Things::new(&terrain);
        // A chunk's meshes' triangles (all, and the panels'), simple or detailed.
        let build = |c: usize, detailed: bool| {
            let (mut casting, mut low, mut fine, mut panels, mut letters) = Default::default();
            things.mesh(
                &terrain,
                c,
                &mut ThingMeshes {
                    casting: &mut casting,
                    low: &mut low,
                    fine: &mut fine,
                    panels: &mut panels,
                    letters: &mut letters,
                },
                detailed,
            );
            let all = [&casting, &low, &fine, &panels, &letters].map(FlatMesh::triangles);
            (all.iter().sum::<usize>(), panels.triangles())
        };
        let columns = |c: usize| -> usize {
            (things.by_chunk[c].iter())
                .map(|&i| &terrain.things[i])
                .filter(|t| solar::is_solar(t.kind))
                .map(|t| usize::from(t.variant) + 1)
                .sum()
        };
        let densest = (0..terrain.chunk_count())
            .max_by_key(|&c| things.by_chunk[c].len())
            .unwrap();
        let sunniest = (0..terrain.chunk_count())
            .max_by_key(|&c| columns(c))
            .unwrap();
        for (what, chunk) in [("densest", densest), ("most solar", sunniest)] {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                build(chunk, true);
            }
            let ms = start.elapsed().as_secs_f32() * 100.0;
            let (detailed, panels) = build(chunk, true);
            let (simple, _) = build(chunk, false);
            println!(
                "{what} chunk {chunk}: {} things ({} solar module columns), {detailed} \
                 triangles detailed ({panels} of them panels), {simple} simple, built in \
                 {ms:.2} ms",
                things.by_chunk[chunk].len(),
                columns(chunk),
            );
        }
        let with: Vec<usize> = (0..terrain.chunk_count())
            .filter(|&c| !things.by_chunk[c].is_empty())
            .map(|c| build(c, true).0)
            .collect();
        println!(
            "{} chunks with things, {:.0} triangles on average, {} in all",
            with.len(),
            with.iter().sum::<usize>() as f32 / with.len() as f32,
            with.iter().sum::<usize>()
        );
    }

    /// Every kind and look draws something, within a sane budget of triangles (the
    /// gardens' small, the objects' a little more), and more on the detailed level but
    /// for the gardens'.
    #[test]
    fn every_thing_draws_in_a_few_triangles() {
        let terrain = Terrain::flat();
        for kind in 0..thing::KINDS as u8 {
            for variant in 0..thing::VARIANTS[kind as usize] {
                let t = Thing {
                    kind,
                    variant,
                    at: Vec2::ZERO,
                    angle: 0.3,
                    height: thing::BOX[kind as usize][2] as f32,
                };
                let mut counts = [0; 2];
                for (k, detailed) in [false, true].into_iter().enumerate() {
                    let mut mesh = FlatMesh::default();
                    draw(&terrain, &t, 1, &mut mesh, detailed);
                    counts[k] = mesh.triangles();
                }
                let most = if usize::from(kind) < thing::GARDEN {
                    160
                } else if tall::is_tall(kind) {
                    // (A lattice mast's braces; a turbine's rotor is drawn apart.)
                    4000
                } else {
                    400
                };
                assert!(
                    (8..=most).contains(&counts[1]),
                    "kind {kind} ({variant}): {counts:?} triangles"
                );
                assert!(
                    counts[0] >= 8 && (counts[0] < counts[1] || usize::from(kind) < thing::GARDEN),
                    "kind {kind} ({variant}): {counts:?} triangles"
                );
            }
        }
    }
}
