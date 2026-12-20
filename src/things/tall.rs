//! Tall things and the power's small buildings (the bake's `tall.rs` places them): lattice
//! and tubular masts, an advertising pylon, concrete telecommunication towers, observation
//! and bell towers, flagpoles, transformer kiosks and old transformer towers, a
//! substation yard's transformers and gantries, and wind turbines. Drawn in the chunks'
//! objects mesh on both building detail levels (the detailed one adds braces, antennas,
//! doors …) and cast shadows.
//!
//! What's from `FAR` tall is seen from afar too (`TallPlugin`): a far copy of its simple
//! mesh, an entity of its own, drawn from the fog's end on (where its chunk may be
//! unloaded) and fading out towards the sky dome, so it never pops (in the fog's colour
//! there, as the land before it). A turbine's rotor is an entity of its own, turning
//! slowly (look only: not synced), opaque near and fading as the far copies beyond. Red
//! aviation lights on turbines' nacelles (and their towers from `ES_HEIGHT`) and on masts
//! and towers from `LIT` up: one mesh for the map, not fogged, lit at night and blinking
//! all in step as the German "BNK" synchronises them ("Feuer W, rot", `BLINK`).

use crate::maths;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::wayside::Frame;
use super::{METAL, Thing, beam, disc, ring};
use crate::graphics::{Graphics, ViewDistance};
use crate::scenery::Reload;
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Terrain, hash};

/// A thing this tall or taller (m) is seen from afar (`TallPlugin`'s far copies).
pub const FAR: f32 = 25.0;
/// Masts and towers this tall or taller (m) carry aviation lights (turbines always).
pub const LIT: f32 = 100.0;
/// A turbine whose rotor's tip reaches this high (m) has lights on its tower too, some
/// way below the nacelle (`ES_BELOW`).
const ES_HEIGHT: f32 = 150.0;
const ES_BELOW: f32 = 45.0;
/// The far copies fade out from the fog's end to this far (m), inside the sky dome
/// (`sky::RADIUS`), which hides what's beyond.
const FADE_END: f32 = 860.0;
/// The aviation lights' blink ("Feuer W, rot": on, off, on, off, s) and glow (linear).
const BLINK: [f32; 4] = [1.0, 0.5, 1.0, 1.5];
const LIGHT_GLOW: LinearRgba = LinearRgba::rgb(30.0, 0.5, 0.15);
/// The lights are lit from this darkness on (`grade::Darkness`).
const LIGHTS_ON: f32 = 0.3;
/// A lit light's half size (m), bigger than its housing (`HOUSING`) round it.
const LAMP: f32 = 0.6;
const HOUSING: f32 = 0.3;
/// A turbine's rotor: its turns a minute (at least, and more by hash).
const RPM: (f32, f32) = (7.0, 4.0);
/// The hub's centre ahead of the tower's axis (m).
const HUB_AHEAD: f32 = 6.0;

const GALVANISED: [f32; 4] = [0.60, 0.62, 0.63, 1.0];
const CONCRETE: [f32; 4] = [0.70, 0.70, 0.67, 1.0];
const DARK_CONCRETE: [f32; 4] = [0.52, 0.52, 0.50, 1.0];
const ANTENNA: [f32; 4] = [0.88, 0.88, 0.86, 1.0];
const TIMBER: [f32; 4] = [0.48, 0.36, 0.24, 1.0];
const SHINGLES: [f32; 4] = [0.30, 0.25, 0.22, 1.0];
const PLASTER: [f32; 4] = [0.88, 0.86, 0.80, 1.0];
const TILES: [f32; 4] = [0.55, 0.22, 0.15, 1.0];
const SLATE: [f32; 4] = [0.24, 0.25, 0.28, 1.0];
const BRICK: [f32; 4] = [0.47, 0.19, 0.12, 1.0];
const BRONZE: [f32; 4] = [0.32, 0.26, 0.16, 1.0];
const STEEL_DOOR: [f32; 4] = [0.36, 0.38, 0.38, 1.0];
const VENT: [f32; 4] = [0.20, 0.21, 0.22, 1.0];
const WARNING: [f32; 4] = [0.95, 0.80, 0.12, 1.0];
const INSULATOR: [f32; 4] = [0.82, 0.80, 0.74, 1.0];
const TRANSFORMER_GREEN: [f32; 4] = [0.36, 0.42, 0.38, 1.0];
const WHITE: [f32; 4] = [0.90, 0.90, 0.88, 1.0];
const TURBINE_WHITE: [f32; 4] = [0.86, 0.87, 0.86, 1.0];
const MARK_RED: [f32; 4] = [0.72, 0.10, 0.07, 1.0];
const LIGHT_RED: [f32; 4] = [0.35, 0.05, 0.04, 1.0];
const GILT: [f32; 4] = [0.78, 0.62, 0.26, 1.0];
/// Flags (by variant, top to bottom): Bavaria's white and blue, Germany's, Franconia's
/// red and white.
const FLAGS: [&[[f32; 4]]; 3] = [
    &[[0.92, 0.92, 0.90, 1.0], [0.20, 0.50, 0.80, 1.0]],
    &[
        [0.05, 0.05, 0.05, 1.0],
        [0.78, 0.05, 0.05, 1.0],
        [0.95, 0.75, 0.05, 1.0],
    ],
    &[[0.80, 0.08, 0.08, 1.0], [0.92, 0.92, 0.90, 1.0]],
];
/// Advertising panels' colours (plain, no names).
const PANELS: [[f32; 4]; 3] = [
    [0.10, 0.30, 0.65, 1.0],
    [0.75, 0.12, 0.10, 1.0],
    [0.15, 0.50, 0.25, 1.0],
];

/// Whether a kind is one of these.
pub fn is_tall(kind: u8) -> bool {
    (thing::TALL..thing::SPORT).contains(&usize::from(kind))
}

/// Whether a thing is seen from afar (its far copy).
pub fn seen_far(t: &Thing) -> bool {
    is_tall(t.kind) && t.height >= FAR
}

/// A turbine's rotor's radius (m).
fn rotor_radius(t: &Thing) -> f32 {
    f32::from(t.variant) * thing::ROTOR_STEP as f32 / 2.0
}

/// A tall thing as its far copy, rotor and lights need it anywhere on the map (a streamed
/// map's layer carries all of them, `Overview::tall`): its place in the map's things
/// (`Terrain::id`), what it is, and the ground at its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tall {
    pub id: u32,
    pub thing: Thing,
    pub ground: f32,
}

/// The map's tall things, all of them (a streamed map's too: its layer's).
pub fn list(terrain: &Terrain) -> Vec<Tall> {
    if let Some(overview) = terrain.overview() {
        return overview.tall.clone();
    }
    (terrain.things.iter().enumerate())
        .filter(|(_, t)| is_tall(t.kind))
        .map(|(i, t)| Tall {
            id: terrain.id(crate::terrain::List::Things, i) as u32,
            thing: *t,
            ground: terrain.sample(t.at.x, t.at.y).0,
        })
        .collect()
}

/// The thing's frame on the ground at its middle.
fn frame_of(terrain: &Terrain, t: &Thing) -> Frame {
    frame_on(t, terrain.sample(t.at.x, t.at.y).0)
}

/// The thing's frame on `ground` at its middle.
fn frame_on(t: &Thing, ground: f32) -> Frame {
    let axis = Vec2::from_angle(t.angle);
    Frame {
        base: Vec3::new(t.at.x, ground, t.at.y),
        axis,
        side: axis.perp(),
    }
}

/// Where a thing's aviation lights are, in its frame (along, towards its front, up).
fn lights_of(t: &Thing) -> Vec<Vec3> {
    let h = t.height;
    let mut out = Vec::new();
    let around = |out: &mut Vec<Vec3>, r: f32, y: f32| {
        for (l, w) in [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
            out.push(Vec3::new(l, w, y));
        }
    };
    match t.kind {
        thing::TURBINE => {
            for l in [-1.6, 1.6] {
                out.push(Vec3::new(l, -8.5, h + 2.9));
            }
            if h + rotor_radius(t) >= ES_HEIGHT {
                let y = h - ES_BELOW;
                around(&mut out, turbine_radius(y / h) + HOUSING, y);
            }
        }
        thing::LATTICE_MAST | thing::MAST | thing::TELECOM_TOWER if h >= LIT => {
            out.push(Vec3::new(0.0, 0.0, h + 0.5));
            if h >= ES_HEIGHT {
                let y = h / 2.0;
                let r = match t.kind {
                    thing::LATTICE_MAST => lattice_half(t, y) * 1.4,
                    thing::MAST => 0.5,
                    _ => 2.2,
                };
                around(&mut out, r + HOUSING, y);
            }
        }
        _ => {}
    }
    out
}

/// The aviation lights of a thing, in the world.
pub fn lights(terrain: &Terrain, t: &Thing) -> Vec<Vec3> {
    lights_on(&frame_of(terrain, t), t)
}

/// Its aviation lights in frame `f`.
fn lights_on(f: &Frame, t: &Thing) -> Vec<Vec3> {
    lights_of(t)
        .into_iter()
        .map(|p| f.at(p.x, p.y, p.z))
        .collect()
}

/// Draws one of these.
pub fn draw(terrain: &Terrain, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    draw_in(&frame_of(terrain, t), t, mesh, detailed);
}

/// A tube narrowing from `r0` to `r1` round `base`, from `y0` to `y1` above it.
#[allow(clippy::too_many_arguments)]
fn taper(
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
        let mid = (at(k, r0, 0.0) + at(k + 1, r0, 0.0)) / 2.0 - base;
        let out = mid + Vec3::Y * (r0 - r1) / (y1 - y0).max(0.01) * mid.length();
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

/// A square pyramid roof of half side `half` at `y0`, its apex at `apex`.
fn pyramid(mesh: &mut FlatMesh, f: &Frame, half: f32, y0: f32, apex: f32, color: [f32; 4]) {
    let top = f.at(0.0, 0.0, apex);
    let c = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    for k in 0..4 {
        let (a, b) = (c[k], c[(k + 1) % 4]);
        let (p, q) = (
            f.at(a.0 * half, a.1 * half, y0),
            f.at(b.0 * half, b.1 * half, y0),
        );
        let out = (p + q) / 2.0 - f.at(0.0, 0.0, y0) + Vec3::Y * half;
        mesh.facing([p, q, top], color, out);
    }
}

/// A lattice mast's half width at height `y` (m): from its base's to its top's.
fn lattice_half(t: &Thing, y: f32) -> f32 {
    let base = thing::BOX[thing::LATTICE_MAST as usize][0] as f32 - 0.1;
    let top = 0.45;
    let s = (y / t.height).clamp(0.0, 1.0);
    // Narrowing over the lower two thirds, straight above.
    base + (top - base) * (s / 0.67).min(1.0)
}

/// A turbine's tower's radius at a share `s` of its height.
fn turbine_radius(s: f32) -> f32 {
    3.0 + (1.7 - 3.0) * s.clamp(0.0, 1.0)
}

fn draw_in(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let h = t.height;
    let (half, _) = t.size();
    let o = f.at(0.0, 0.0, 0.0);
    match t.kind {
        thing::LATTICE_MAST => lattice(f, t, mesh, detailed),
        thing::MAST => {
            let advert = t.variant == 1;
            let top = if advert { h - 5.0 } else { h };
            disc(mesh, o + Vec3::Y * 0.3, 1.0, 8, CONCRETE);
            ring(mesh, o, 1.0, -0.3, 0.3, 8, CONCRETE);
            taper(mesh, o, 0.55, 0.3, 0.3, top, 10, GALVANISED);
            if advert {
                // A panel on top, both faces coloured.
                let color = PANELS[(hash(t.at.x.to_bits() ^ t.at.y.to_bits()) * PANELS.len() as f32)
                    as usize
                    % PANELS.len()];
                f.cuboid(mesh, 0.0, 0.0, 2.4, 0.35, h - 5.2, h, WHITE);
                for w in [-0.36, 0.36] {
                    f.plate(mesh, 0.0, w, h - 2.6, 2.2, 2.4, color);
                }
                if detailed {
                    for w in [-0.37, 0.37] {
                        f.plate(mesh, 0.0, w, h - 1.2, 1.6, 0.35, WHITE);
                    }
                }
            } else {
                // Three sectors' antennas round the top, a platform under them.
                taper(mesh, o, 0.3, 0.12, h, h + 3.0, 6, GALVANISED);
                ring(mesh, o, 1.1, h - 4.1, h - 3.9, 10, GALVANISED);
                for k in 0..3 {
                    let d = Vec2::from_angle(k as f32 * 2.094 + t.angle) * 0.9;
                    let p = o + Vec3::new(d.x, 0.0, d.y);
                    cuboid_at(
                        mesh,
                        p,
                        d.normalize(),
                        0.12,
                        0.22,
                        h - 3.6,
                        h - 0.8,
                        ANTENNA,
                    );
                }
                if detailed {
                    disc(mesh, o + Vec3::Y * (h - 3.9), 1.1, 10, GALVANISED);
                    // A dish halfway up, the ladder's rail, a cabinet at the foot.
                    dish(mesh, f, 0.0, 0.55, h * 0.6, 0.45);
                    beam(
                        mesh,
                        f.at(0.0, -0.5, 0.3),
                        f.at(0.0, -0.35, h - 4.0),
                        0.03,
                        GALVANISED,
                    );
                    f.cuboid(mesh, 0.0, -1.6, 0.6, 0.35, -0.2, 1.6, ANTENNA);
                }
            }
        }
        thing::TELECOM_TOWER => {
            // A concrete shaft with two antenna platforms and a steel mast on top.
            let (p1, p2, cap) = (h * 0.55, h * 0.68, h * 0.78);
            ring(mesh, o, 3.0, -0.5, 0.4, 12, DARK_CONCRETE);
            disc(mesh, o + Vec3::Y * 0.4, 3.0, 12, DARK_CONCRETE);
            taper(mesh, o, 2.4, 1.6, 0.4, cap, 12, CONCRETE);
            for (y, r) in [(p1, 3.6), (p2, 3.2)] {
                ring(mesh, o, r, y - 0.7, y, 12, CONCRETE);
                disc(mesh, o + Vec3::Y * y, r, 12, CONCRETE);
                disc_below(mesh, o + Vec3::Y * (y - 0.7), r, 12, DARK_CONCRETE);
            }
            ring(mesh, o, 2.0, cap, cap + 2.5, 12, CONCRETE);
            disc(mesh, o + Vec3::Y * (cap + 2.5), 2.0, 12, DARK_CONCRETE);
            taper(mesh, o, 0.5, 0.25, cap + 2.5, h, 8, GALVANISED);
            if detailed {
                // Panel antennas round the platforms and the top mast, dishes.
                for (y, r) in [(p1, 3.3), (p2, 2.9), (cap + 6.0, 0.55)] {
                    for k in 0..6 {
                        let d = Vec2::from_angle(k as f32 * 1.047 + t.angle);
                        let p = o + Vec3::new(d.x * r, 0.0, d.y * r);
                        cuboid_at(mesh, p, d, 0.12, 0.25, y + 0.2, y + 2.6, ANTENNA);
                    }
                }
                for k in 0..3 {
                    let d = Vec2::from_angle(k as f32 * 2.3 + t.angle + 0.5);
                    dish(mesh, f, d.x * 2.6, d.y * 2.6, p2 - 1.6, 0.6);
                }
                // The door at the foot.
                f.plate(mesh, 0.0, 2.41, 1.4, 0.55, 1.05, STEEL_DOOR);
            }
        }
        thing::OBSERVATION_TOWER => observation(f, t, mesh, detailed),
        thing::BELL_TOWER => {
            // A rendered shaft, an open belfry with its bell, a pyramid roof and cross.
            let s = half.x - 0.15;
            let (belfry, eaves) = (h - 3.4, h - 1.9);
            f.cuboid(mesh, 0.0, 0.0, s, s, -0.3, belfry, PLASTER);
            f.cuboid(
                mesh,
                0.0,
                0.0,
                s + 0.08,
                s + 0.08,
                belfry,
                belfry + 0.2,
                SLATE,
            );
            for (i, j) in [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)] {
                f.cuboid(
                    mesh,
                    i * (s - 0.2),
                    j * (s - 0.2),
                    0.2,
                    0.2,
                    belfry + 0.2,
                    eaves,
                    PLASTER,
                );
            }
            f.cuboid(
                mesh,
                0.0,
                0.0,
                s + 0.1,
                s + 0.1,
                eaves,
                eaves + 0.15,
                PLASTER,
            );
            pyramid(mesh, f, s + 0.3, eaves + 0.15, h - 0.6, TILES);
            f.cross(mesh, 0.0, h - 0.65, h, h - 0.3, 0.2, 0.03, GILT);
            // The bell.
            let bell = f.at(0.0, 0.0, belfry + 0.5);
            taper(mesh, bell, 0.45, 0.2, 0.0, 0.8, 8, BRONZE);
            if detailed {
                f.plate(mesh, 0.0, s + 0.005, 1.0, 0.45, 1.0, STEEL_DOOR);
                // A clock face on the front.
                clock(mesh, f, s + 0.01, belfry - 1.0);
            }
        }
        thing::FLAGPOLE => {
            ring(mesh, o, 0.07, -0.3, h, 6, WHITE);
            let ball = f.at(0.0, 0.0, h);
            taper(mesh, ball, 0.1, 0.01, 0.0, 0.15, 6, GILT);
            let colors = FLAGS[usize::from(t.variant).min(FLAGS.len() - 1)];
            let (top, tall, long) = (h - 0.2, 1.2, 1.9);
            let n = colors.len() as f32;
            for (k, &color) in colors.iter().enumerate() {
                let hu = tall / n / 2.0;
                let up = top - hu * (2.0 * k as f32 + 1.0);
                f.plate(mesh, long / 2.0 + 0.08, 0.01, up, long / 2.0, hu, color);
            }
            if detailed {
                f.cuboid(mesh, 0.0, 0.0, 0.3, 0.3, -0.3, 0.1, DARK_CONCRETE);
            }
        }
        thing::KIOSK => {
            let rendered = t.variant == 1;
            let (hl, hw) = (half.x, half.y);
            if rendered {
                let eaves = h - 0.9;
                f.cuboid(mesh, 0.0, 0.0, hl, hw, -0.3, eaves, PLASTER);
                super::gable(
                    mesh,
                    o,
                    f.axis,
                    Vec2::new(hl + 0.15, hw + 0.2),
                    eaves,
                    h,
                    TILES,
                    PLASTER,
                );
            } else {
                f.cuboid(mesh, 0.0, 0.0, hl, hw, -0.3, h - 0.15, CONCRETE);
                f.cuboid(
                    mesh,
                    0.0,
                    0.0,
                    hl + 0.1,
                    hw + 0.1,
                    h - 0.15,
                    h,
                    DARK_CONCRETE,
                );
            }
            if detailed {
                // Two steel doors and a vent to the front, the warning sign.
                for l in [-0.6, 0.6] {
                    f.plate(mesh, l, hw + 0.01, 0.95, 0.45, 0.95, STEEL_DOOR);
                }
                f.plate(mesh, 0.0, -hw - 0.01, 0.6, hl * 0.6, 0.25, VENT);
                warning(mesh, f, -0.6, hw + 0.02, 1.5);
            }
        }
        thing::TRANSFORMER_TOWER => {
            let wall = if t.variant == 0 { BRICK } else { PLASTER };
            let s = half.x - 0.1;
            let eaves = h - 2.2;
            f.cuboid(mesh, 0.0, 0.0, s, s, -0.3, eaves, wall);
            f.cuboid(
                mesh,
                0.0,
                0.0,
                s + 0.25,
                s + 0.25,
                eaves,
                eaves + 0.12,
                wall,
            );
            pyramid(mesh, f, s + 0.35, eaves + 0.12, h, SLATE);
            // The lines' entry high up on the back: a bracket with three insulators.
            f.cuboid(
                mesh,
                0.0,
                -s - 0.4,
                0.9,
                0.06,
                eaves - 1.0,
                eaves - 0.9,
                METAL,
            );
            if detailed {
                for l in [-0.7, 0.0, 0.7] {
                    f.cuboid(
                        mesh,
                        l,
                        -s - 0.4,
                        0.06,
                        0.06,
                        eaves - 0.9,
                        eaves - 0.5,
                        INSULATOR,
                    );
                }
                f.plate(mesh, 0.0, s + 0.01, 1.05, 0.5, 1.0, STEEL_DOOR);
                f.plate(mesh, 0.0, s + 0.01, eaves - 1.6, 0.35, 0.45, VENT);
                warning(mesh, f, 0.0, s + 0.02, 2.4);
                // Brick bands under the eaves.
                f.cuboid(
                    mesh,
                    0.0,
                    0.0,
                    s + 0.05,
                    s + 0.05,
                    eaves - 0.5,
                    eaves - 0.35,
                    wall,
                );
            }
        }
        thing::TRANSFORMER => {
            f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.3, DARK_CONCRETE);
            f.cuboid(mesh, 0.0, 0.0, 1.5, 0.9, 0.3, 2.8, TRANSFORMER_GREEN);
            // Radiators on both sides, the conservator on top, three bushings.
            for w in [-1.2, 1.2] {
                f.cuboid(mesh, 0.0, w, 1.2, 0.25, 0.6, 2.5, TRANSFORMER_GREEN);
            }
            f.cuboid(mesh, 0.3, 0.0, 0.9, 0.3, 3.0, 3.5, TRANSFORMER_GREEN);
            for l in [-0.9, -0.3, 0.3] {
                taper(
                    mesh,
                    f.at(l, 0.3, 2.8),
                    0.14,
                    0.08,
                    0.0,
                    h - 2.8,
                    6,
                    INSULATOR,
                );
            }
            if detailed {
                for w in [-1.2f32, 1.2] {
                    for k in 0..6 {
                        let l = -1.0 + k as f32 * 0.4;
                        f.cuboid(mesh, l, w + w.signum() * 0.3, 0.04, 0.12, 0.6, 2.5, METAL);
                    }
                }
                warning(mesh, f, 0.0, 0.91, 1.8);
            }
        }
        thing::GANTRY => {
            // Two lattice legs and a beam across them, insulator strings hanging.
            let leg = half.x - 0.4;
            for l in [-leg, leg] {
                f.cuboid(mesh, l, 0.0, 0.4, 0.4, -0.3, 0.2, DARK_CONCRETE);
                for (i, j) in [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)] {
                    beam(
                        mesh,
                        f.at(l + i * 0.3, j * 0.3, 0.0),
                        f.at(l + i * 0.18, j * 0.18, h),
                        0.04,
                        GALVANISED,
                    );
                }
            }
            for j in [-0.25, 0.25] {
                for y in [h - 0.9, h - 0.1] {
                    beam(mesh, f.at(-leg, j, y), f.at(leg, j, y), 0.05, GALVANISED);
                }
            }
            if detailed {
                for k in 0..3 {
                    let l = (k as f32 - 1.0) * leg * 0.6;
                    beam(
                        mesh,
                        f.at(l, 0.0, h - 0.9),
                        f.at(l, 0.0, h - 2.7),
                        0.08,
                        INSULATOR,
                    );
                }
                // The legs' braces.
                for l in [-leg, leg] {
                    let mut y = 0.0;
                    while y < h - 1.5 {
                        beam(
                            mesh,
                            f.at(l - 0.25, 0.25, y),
                            f.at(l + 0.25, 0.25, y + 1.2),
                            0.02,
                            GALVANISED,
                        );
                        y += 1.2;
                    }
                }
            }
        }
        thing::TURBINE => turbine(f, t, mesh, detailed),
        _ if super::power::is_power(t.kind) => super::power::draw(f, t, mesh, detailed),
        _ => {}
    }
    // The aviation lights' housings (the lamps that light are `TallPlugin`'s).
    for p in lights_of(t) {
        let c = f.at(p.x, p.y, 0.0);
        cuboid_at(
            mesh,
            c,
            f.axis,
            HOUSING,
            HOUSING,
            p.z - HOUSING,
            p.z + HOUSING,
            LIGHT_RED,
        );
    }
}

/// A box round `c` turned to `axis`, from `y0` to `y1` above it.
#[allow(clippy::too_many_arguments)]
fn cuboid_at(
    mesh: &mut FlatMesh,
    c: Vec3,
    axis: Vec2,
    hl: f32,
    hw: f32,
    y0: f32,
    y1: f32,
    color: [f32; 4],
) {
    super::cuboid(mesh, c, axis, Vec2::new(hl, hw), y0, y1, color);
}

/// A flat round underside at `center`.
fn disc_below(mesh: &mut FlatMesh, center: Vec3, radius: f32, sides: usize, color: [f32; 4]) {
    let at = |k: usize| {
        let a = Vec2::from_angle(k as f32 * std::f32::consts::TAU / sides as f32) * radius;
        center + Vec3::new(a.x, 0.0, a.y)
    };
    for k in 1..sides - 1 {
        mesh.facing([at(0), at(k), at(k + 1)], color, -Vec3::Y);
    }
}

/// A microwave dish at (l, w) in `f`, `y` up, facing away from the middle.
fn dish(mesh: &mut FlatMesh, f: &Frame, l: f32, w: f32, y: f32, r: f32) {
    let c = f.at(l, w, y);
    let out = (c - f.at(0.0, 0.0, y)).normalize_or(Vec3::X);
    let u = out.cross(Vec3::Y).normalize_or(Vec3::Z);
    let v = Vec3::Y;
    let sides = 8;
    let at = |k: usize| {
        let a = k as f32 * std::f32::consts::TAU / sides as f32;
        c + (u * maths::cos(a) + v * maths::sin(a)) * r
    };
    let back = c - out * r * 0.5;
    for k in 0..sides {
        mesh.facing([c + out * 0.02, at(k), at(k + 1)], WHITE, out);
        mesh.facing([back, at(k), at(k + 1)], ANTENNA, -out);
    }
}

/// The yellow high-voltage warning triangle facing +w at (l, w), its middle at `up`.
fn warning(mesh: &mut FlatMesh, f: &Frame, l: f32, w: f32, up: f32) {
    let (a, b, c) = (
        f.at(l - 0.15, w, up - 0.12),
        f.at(l + 0.15, w, up - 0.12),
        f.at(l, w, up + 0.14),
    );
    let out = Vec3::new(f.side.x, 0.0, f.side.y) * w.signum();
    mesh.facing([a, b, c], WARNING, out);
}

/// A clock's face facing +w at `w`, its middle at `up`.
fn clock(mesh: &mut FlatMesh, f: &Frame, w: f32, up: f32) {
    let c = f.at(0.0, w, up);
    let out = Vec3::new(f.side.x, 0.0, f.side.y);
    let along = Vec3::new(f.axis.x, 0.0, f.axis.y);
    let sides = 10;
    let at = |k: usize, r: f32| {
        let a = k as f32 * std::f32::consts::TAU / sides as f32;
        c + (along * maths::cos(a) + Vec3::Y * maths::sin(a)) * r
    };
    for k in 0..sides {
        mesh.facing([c, at(k, 0.5), at(k + 1, 0.5)], WHITE, out);
    }
    mesh.facing(
        [
            c + out * 0.01,
            c + out * 0.01 + Vec3::Y * 0.35,
            c + out * 0.01 + along * 0.04,
        ],
        SLATE,
        out,
    );
}

/// A square lattice mast: four legs narrowing up, braced in panels; antennas, a platform
/// and a dish or two at the top.
fn lattice(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let h = t.height;
    let c = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    let corner = |k: usize, y: f32| {
        let s = lattice_half(t, y);
        f.at(c[k % 4].0 * s, c[k % 4].1 * s, y)
    };
    // The legs, in two pieces (the bend at two thirds), on their footings.
    for k in 0..4 {
        let bend = h * 0.67;
        beam(mesh, corner(k, -0.3), corner(k, bend), 0.09, GALVANISED);
        beam(mesh, corner(k, bend), corner(k, h), 0.07, GALVANISED);
        let p = corner(k, 0.0);
        cuboid_at(mesh, p, f.axis, 0.35, 0.35, -0.3, 0.25, CONCRETE);
    }
    // Panels about as tall as the mast is wide there: zigzags on the simple level, crossed
    // braces and struts on the detailed one.
    let mut y = 0.0;
    let mut n = 0;
    while y < h - 0.5 {
        let next = (y + (2.0 * lattice_half(t, y)).max(1.2).max(h / 60.0) * 1.1).min(h);
        for k in 0..4 {
            let (a0, b0, a1, b1) = (
                corner(k, y),
                corner(k + 1, y),
                corner(k, next),
                corner(k + 1, next),
            );
            if n % 2 == 0 {
                beam(mesh, a0, b1, 0.035, GALVANISED);
            } else {
                beam(mesh, b0, a1, 0.035, GALVANISED);
            }
            if detailed {
                if n % 2 == 0 {
                    beam(mesh, b0, a1, 0.03, GALVANISED);
                } else {
                    beam(mesh, a0, b1, 0.03, GALVANISED);
                }
                beam(mesh, a1, b1, 0.03, GALVANISED);
            }
        }
        y = next;
        n += 1;
    }
    // At the top: a platform, panel antennas round it, a lightning rod.
    let s = lattice_half(t, h);
    f.cuboid(
        mesh,
        0.0,
        0.0,
        s + 0.5,
        s + 0.5,
        h - 3.2,
        h - 3.05,
        GALVANISED,
    );
    for k in 0..4 {
        let d = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_2 + t.angle);
        let p = f.at(0.0, 0.0, 0.0) + Vec3::new(d.x, 0.0, d.y) * (s + 0.35);
        cuboid_at(mesh, p, d, 0.12, 0.22, h - 2.9, h - 0.4, ANTENNA);
    }
    beam(
        mesh,
        f.at(0.0, 0.0, h - 0.5),
        f.at(0.0, 0.0, h + 3.0),
        0.04,
        GALVANISED,
    );
    if detailed {
        for (k, y) in [(0.6, h * 0.8), (2.4, h * 0.62)] {
            let d = Vec2::from_angle(t.angle + k);
            let r = lattice_half(t, y) + 0.6;
            dish(mesh, f, d.x * r, d.y * r, y, 0.6);
        }
        // An equipment cabinet by the foot.
        let s = lattice_half(t, 0.0);
        f.cuboid(mesh, 0.0, -s - 1.4, 0.8, 0.4, -0.2, 1.8, ANTENNA);
    }
}

/// An observation tower: four timber posts narrowing up, floors of stairs every few
/// metres, the platform with its rail and a pyramid roof.
fn observation(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let h = t.height;
    let (half, _) = t.size();
    let (base, top) = (half.x - 0.2, 1.6);
    let deck = h - 3.2;
    let at_y = |y: f32| base + (top - base) * (y / deck).clamp(0.0, 1.0);
    let c = [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)];
    for (i, j) in c {
        beam(
            mesh,
            f.at(i * base, j * base, -0.3),
            f.at(i * top, j * top, deck + 2.4),
            0.12,
            TIMBER,
        );
    }
    let floors = ((deck / 3.0) as usize).max(1);
    for k in 1..=floors {
        let y = deck * k as f32 / floors as f32;
        let s = at_y(y);
        f.cuboid(mesh, 0.0, 0.0, s, s, y - 0.12, y, TIMBER);
        if detailed && k < floors {
            // The stairs' flight below each floor, and the braces.
            let below = deck * (k - 1) as f32 / floors as f32;
            beam(
                mesh,
                f.at(-at_y(below) * 0.6, 0.0, below),
                f.at(at_y(y) * 0.6, 0.0, y),
                0.25,
                TIMBER,
            );
        }
        if detailed {
            let prev = deck * (k - 1) as f32 / floors as f32;
            for k2 in 0..4 {
                let (a, b) = (c[k2], c[(k2 + 1) % 4]);
                beam(
                    mesh,
                    f.at(a.0 * at_y(prev), a.1 * at_y(prev), prev),
                    f.at(b.0 * s, b.1 * s, y),
                    0.05,
                    TIMBER,
                );
            }
        }
    }
    // The platform's rail and the roof.
    let s = top + 0.3;
    f.cuboid(mesh, 0.0, 0.0, s, s, deck - 0.15, deck, TIMBER);
    for (i, j) in c {
        f.cuboid(mesh, i * s, j * s, 0.06, 0.06, deck, deck + 2.4, TIMBER);
    }
    for w in [-s, s] {
        f.cuboid(mesh, 0.0, w, s, 0.04, deck + 0.95, deck + 1.05, TIMBER);
    }
    for l in [-s, s] {
        f.cuboid(mesh, l, 0.0, 0.04, s, deck + 0.95, deck + 1.05, TIMBER);
    }
    pyramid(mesh, f, s + 0.4, deck + 2.4, h, SHINGLES);
}

/// A wind turbine: its tower, the nacelle facing into the wind (its front, +w), the red
/// marks of a tall one (`TallPlugin` draws the rotor).
fn turbine(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let h = t.height;
    let o = f.at(0.0, 0.0, 0.0);
    let top = h - 2.6;
    // The foundation, the tower in sections.
    ring(mesh, o, 3.6, -0.5, 0.4, 16, DARK_CONCRETE);
    disc(mesh, o + Vec3::Y * 0.4, 3.6, 16, DARK_CONCRETE);
    let sections = 4;
    for k in 0..sections {
        let (s0, s1) = (k as f32 / sections as f32, (k + 1) as f32 / sections as f32);
        taper(
            mesh,
            o,
            turbine_radius(s0),
            turbine_radius(s1),
            0.4 + (top - 0.4) * s0,
            0.4 + (top - 0.4) * s1,
            16,
            TURBINE_WHITE,
        );
    }
    // The red band round the tower of a tall one (40 m up).
    if h + rotor_radius(t) >= ES_HEIGHT {
        let s = 40.0 / h;
        let r = turbine_radius(s) + 0.03;
        ring(mesh, o, r, 38.5, 41.5, 16, MARK_RED);
    }
    // The nacelle: a long box behind the hub, its front rounded to it.
    f.cuboid(mesh, 0.0, -3.0, 2.3, 6.5, top, h + 2.4, TURBINE_WHITE);
    super::frustum_between(
        mesh,
        f.at(0.0, 4.1, 0.0),
        f.axis,
        Vec2::new(2.3, 0.6),
        Vec2::new(1.8, 0.6),
        top + 0.3,
        h + 2.1,
        TURBINE_WHITE,
    );
    // Its red stripes (a tall one's).
    if h + rotor_radius(t) >= ES_HEIGHT {
        for l in [-2.31, 2.31] {
            f.plate_across(mesh, l, -3.0, h - 0.1, 6.5, 0.9, MARK_RED);
        }
    }
    if detailed {
        // The door at the foot, the cooler and the anemometer mast on the back.
        f.plate(
            mesh,
            0.0,
            turbine_radius(0.0) + 0.01,
            1.7,
            0.5,
            1.1,
            STEEL_DOOR,
        );
        f.cuboid(mesh, 0.0, -9.6, 1.4, 0.2, h - 1.0, h + 2.0, METAL);
        beam(
            mesh,
            f.at(0.0, -7.5, h + 2.4),
            f.at(0.0, -7.5, h + 4.2),
            0.04,
            METAL,
        );
        // A transformer kiosk by the foot.
        f.cuboid(mesh, 0.0, -6.5, 1.4, 1.1, -0.3, 2.5, CONCRETE);
    }
}

impl Frame {
    /// A flat plate facing along the axis (`l`'s sign), centred at (l, w, up), `hw` by
    /// `hu`.
    #[allow(clippy::too_many_arguments)]
    fn plate_across(
        &self,
        mesh: &mut FlatMesh,
        l: f32,
        w: f32,
        up: f32,
        hw: f32,
        hu: f32,
        color: [f32; 4],
    ) {
        let c = self.at(l, w, up);
        let a = Vec3::new(self.side.x, 0.0, self.side.y) * hw;
        let u = Vec3::Y * hu;
        let out = Vec3::new(self.axis.x, 0.0, self.axis.y) * l.signum();
        let q = [c - a - u, c + a - u, c + a + u, c - a + u];
        mesh.facing([q[0], q[1], q[2]], color, out);
        mesh.facing([q[0], q[2], q[3]], color, out);
    }
}

/// A turbine's rotor round its hub (the hub's middle at the origin, its front +z, the
/// blades in the x-y plane): the spinner and three blades with red tips (a tall one's).
pub fn rotor_mesh(radius: f32, marked: bool) -> FlatMesh {
    let mut mesh = FlatMesh::default();
    // The spinner: a cone ahead, a short drum behind.
    let sides = 10;
    let at = |k: usize, r: f32, z: f32| {
        let a = k as f32 * std::f32::consts::TAU / sides as f32;
        Vec3::new(maths::cos(a) * r, maths::sin(a) * r, z)
    };
    let apex = Vec3::Z * 3.2;
    for k in 0..sides {
        let out = (at(k, 1.0, 0.0) + at(k + 1, 1.0, 0.0)) / 2.0 + Vec3::Z * 0.6;
        mesh.facing(
            [apex, at(k, 2.3, 0.0), at(k + 1, 2.3, 0.0)],
            TURBINE_WHITE,
            out,
        );
        let out = (at(k, 1.0, 0.0) + at(k + 1, 1.0, 0.0)) / 2.0;
        mesh.facing(
            [at(k, 2.3, 0.0), at(k + 1, 2.3, 0.0), at(k, 2.3, -1.6)],
            TURBINE_WHITE,
            out,
        );
        mesh.facing(
            [at(k + 1, 2.3, 0.0), at(k + 1, 2.3, -1.6), at(k, 2.3, -1.6)],
            TURBINE_WHITE,
            out,
        );
    }
    // The blades: a thin diamond section, the chord narrowing to the tip, in pieces so
    // the tip's marks (red, white, red, 6 m each) are their own.
    let root = 2.0;
    let mut stops = vec![root, root + (radius - root) * 0.2, radius - 18.0];
    let mut colors = vec![TURBINE_WHITE, TURBINE_WHITE];
    if marked && radius > 30.0 {
        stops.extend([radius - 12.0, radius - 6.0, radius]);
        colors.extend([MARK_RED, TURBINE_WHITE, MARK_RED]);
    } else {
        stops.pop();
        stops.push(radius);
    }
    let chord = |r: f32| {
        let s = ((r - root) / (radius - root)).clamp(0.0, 1.0);
        if s < 0.2 {
            2.2 + (4.2 - 2.2) * s / 0.2
        } else {
            4.2 + (0.6 - 4.2) * (s - 0.2) / 0.8
        }
    };
    for b in 0..3 {
        let a = b as f32 * std::f32::consts::TAU / 3.0;
        let (d, p) = (
            Vec3::new(maths::cos(a), maths::sin(a), 0.0),
            Vec3::new(-maths::sin(a), maths::cos(a), 0.0),
        );
        let section = |r: f32| {
            let c = chord(r);
            let mid = d * r;
            [
                mid - p * 0.3 * c,
                mid + Vec3::Z * 0.14 * c,
                mid + p * 0.7 * c,
                mid - Vec3::Z * 0.14 * c,
            ]
        };
        for (k, color) in colors.iter().enumerate() {
            let (s0, s1) = (section(stops[k]), section(stops[k + 1]));
            for e in 0..4 {
                let (i, j) = (e, (e + 1) % 4);
                let out = (s0[i] + s0[j]) / 2.0 - d * stops[k];
                mesh.facing([s0[i], s0[j], s1[i]], *color, out);
                mesh.facing([s0[j], s1[j], s1[i]], *color, out);
            }
        }
    }
    mesh
}

/// What's from `FAR` tall seen from afar, turbines' rotors and the aviation lights
/// (see the module's head). In every app with the scenery.
pub struct TallPlugin;

impl Plugin for TallPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (respawn, (fade, spin, blink)).chain());
    }
}

/// A far copy of a thing (`at` its base); `near`: also seen near (a power line's
/// support beyond the map's chunks, which no chunk draws).
#[derive(Component)]
struct FarCopy {
    at: Vec3,
    material: Handle<StandardMaterial>,
    near: bool,
}

/// A turbine's rotor: its hub's middle, the way its front faces (radians about +y from
/// +z), its turns a second and its own material (it fades far off).
#[derive(Component)]
struct Rotor {
    hub: Vec3,
    yaw: f32,
    speed: f32,
    phase: f32,
    material: Handle<StandardMaterial>,
}

/// The map's aviation lights, one mesh.
#[derive(Component)]
struct AviationLights;

/// Everything `spawn` made (despawned on a `Reload`).
#[derive(Component)]
struct TallEntity;

/// Whether the far copies are left out (`CAR_SIM_NO_FAR`, for comparing frame times).
fn far_copies() -> bool {
    std::env::var("CAR_SIM_NO_FAR").is_err()
}

fn spawn(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut lamps = FlatMesh::default();
    let far = far_copies();
    for tall in list(&terrain) {
        let (t, i) = (&tall.thing, tall.id);
        let f = frame_on(t, tall.ground);
        if far && seen_far(t) {
            let mut mesh = FlatMesh::default();
            draw_in(&f, t, &mut mesh, false);
            let material = materials.add(StandardMaterial {
                perceptual_roughness: 0.85,
                alpha_mode: AlphaMode::Blend,
                ..default()
            });
            commands.spawn((
                TallEntity,
                FarCopy {
                    at: f.base,
                    material: material.clone(),
                    near: false,
                },
                Mesh3d(meshes.add(mesh.build_around(f.base))),
                MeshMaterial3d(material),
                Transform::from_translation(f.base),
                VisibilityRange::abrupt(ViewDistance::Far.fog().1, f32::MAX),
                NotShadowCaster,
            ));
        }
        if t.kind == thing::TURBINE {
            let radius = rotor_radius(t);
            let hub = f.at(0.0, HUB_AHEAD, t.height);
            let front = f.side;
            let material = materials.add(StandardMaterial {
                perceptual_roughness: 0.85,
                ..default()
            });
            let r = hash(i ^ 0x5eed);
            let mesh = rotor_mesh(radius, t.height + radius >= ES_HEIGHT);
            commands.spawn((
                TallEntity,
                Rotor {
                    hub,
                    yaw: maths::atan2(front.x, front.y),
                    speed: (RPM.0 + RPM.1 * r) / 60.0 * std::f32::consts::TAU,
                    phase: r * 10.0,
                    material: material.clone(),
                },
                Mesh3d(meshes.add(mesh.build())),
                MeshMaterial3d(material),
                Transform::from_translation(hub),
            ));
        }
        for p in lights_on(&f, t) {
            super::cuboid(
                &mut lamps,
                p - Vec3::Y * LAMP,
                f.axis,
                Vec2::splat(LAMP),
                0.0,
                2.0 * LAMP,
                [0.6, 0.05, 0.03, 1.0],
            );
        }
    }
    // Power lines' supports beyond the map's chunks: seen near too, not solid.
    for s in terrain.power.supports.iter().filter(|s| !s.placed) {
        let f = super::power::frame(s);
        let mut mesh = FlatMesh::default();
        draw_in(&f, &s.thing, &mut mesh, false);
        let material = materials.add(StandardMaterial {
            perceptual_roughness: 0.85,
            ..default()
        });
        commands.spawn((
            TallEntity,
            FarCopy {
                at: f.base,
                material: material.clone(),
                near: true,
            },
            Mesh3d(meshes.add(mesh.build_around(f.base))),
            MeshMaterial3d(material),
            Transform::from_translation(f.base),
            NotShadowCaster,
        ));
    }
    if !lamps.is_empty() {
        let material = materials.add(StandardMaterial {
            emissive: LIGHT_GLOW,
            fog_enabled: false,
            ..default()
        });
        commands.spawn((
            TallEntity,
            AviationLights,
            Mesh3d(meshes.add(lamps.build())),
            MeshMaterial3d(material),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
}

/// On a `Reload` (another map), everything again.
fn respawn(
    mut commands: Commands,
    mut reloads: MessageReader<Reload>,
    old: Query<Entity, With<TallEntity>>,
    terrain: Res<Terrain>,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<StandardMaterial>>,
) {
    if reloads.read().count() == 0 {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    spawn(commands, terrain, meshes, materials);
}

/// How opaque a far copy is at `distance`: whole to the fog's end, nothing at `FADE_END`.
fn fade_at(distance: f32, fog_end: f32) -> f32 {
    1.0 - ((distance - fog_end) / (FADE_END - fog_end)).clamp(0.0, 1.0)
}

/// The far copies' and rotors' fade, and the far copies' range, by the view distance.
fn fade(
    camera: Query<&GlobalTransform, crate::mirrors::MainView>,
    graphics: Option<Res<Graphics>>,
    mut copies: Query<(&FarCopy, Option<&mut VisibilityRange>)>,
    rotors: Query<&Rotor>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(eye) = camera.iter().next().map(|c| c.translation()) else {
        return;
    };
    let end = graphics.map_or(ViewDistance::Far, |g| g.view).fog().1;
    for (copy, range) in &mut copies {
        let d = copy.at.distance(eye);
        if copy.near {
            set_alpha(&mut materials, &copy.material, fade_at(d, end), d < end);
            continue;
        }
        if let Some(mut range) = range
            && range.start_margin.start != end
        {
            *range = VisibilityRange::abrupt(end, f32::MAX);
        }
        set_alpha(&mut materials, &copy.material, fade_at(d, end), false);
    }
    for rotor in &rotors {
        let d = rotor.hub.distance(eye);
        set_alpha(&mut materials, &rotor.material, fade_at(d, end), d < end);
    }
}

/// Sets a material's alpha (opaque where `opaque`), touching it only on a change.
fn set_alpha(
    materials: &mut Assets<StandardMaterial>,
    handle: &Handle<StandardMaterial>,
    alpha: f32,
    opaque: bool,
) {
    let Some(m) = materials.get(handle) else {
        return;
    };
    let mode = if opaque {
        AlphaMode::Opaque
    } else {
        AlphaMode::Blend
    };
    let alpha = (alpha * 50.0).round() / 50.0;
    if m.alpha_mode != mode || (m.base_color.alpha() - alpha).abs() > 1e-3 {
        let mut m = materials.get_mut(handle).unwrap();
        m.alpha_mode = mode;
        m.base_color.set_alpha(alpha);
    }
}

/// Turns the rotors.
fn spin(time: Res<Time>, mut rotors: Query<(&Rotor, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (rotor, mut transform) in &mut rotors {
        transform.rotation =
            Quat::from_rotation_y(rotor.yaw) * Quat::from_rotation_z(rotor.phase + rotor.speed * t);
    }
}

/// Whether the aviation lights are on `t` s into their blink.
fn blink_lit(t: f32) -> bool {
    let period: f32 = BLINK.iter().sum();
    let mut s = t.rem_euclid(period);
    for (k, d) in BLINK.iter().enumerate() {
        if s < *d {
            return k % 2 == 0;
        }
        s -= d;
    }
    false
}

/// Lights the aviation lights at night, in their blink.
fn blink(
    time: Res<Time>,
    darkness: Option<Res<crate::grade::Darkness>>,
    mut lights: Query<&mut Visibility, With<AviationLights>>,
) {
    let dark = darkness.map_or(0.0, |d| d.0);
    let on = dark >= LIGHTS_ON && blink_lit(time.elapsed_secs());
    for mut v in &mut lights {
        let want = if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turbine_thing(hub: f32, rotor: f32) -> Thing {
        Thing {
            kind: thing::TURBINE,
            variant: (rotor / thing::ROTOR_STEP as f32).round() as u8,
            at: Vec2::new(10.0, -20.0),
            angle: 0.4,
            height: hub,
        }
    }

    /// A turbine: its tower, nacelle and marks drawn, its rotor's blades reach as far as
    /// its diameter says and never the ground or the tower, it's seen from afar with its
    /// lights on the nacelle (and the tower, for a tall one), and solid by its tower.
    #[test]
    fn a_turbine_is_drawn_whole() {
        let terrain = Terrain::flat();
        let t = turbine_thing(166.0, 175.0);
        assert!(seen_far(&t));
        let mut mesh = FlatMesh::default();
        draw(&terrain, &t, &mut mesh, true);
        let top = mesh.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        let ground = terrain.sample(t.at.x, t.at.y).0;
        assert!((top - ground - 166.0).abs() < 5.0, "{top}");
        let rotor = rotor_mesh(rotor_radius(&t), true);
        let reach = (rotor.positions.iter())
            .map(|p| Vec2::new(p[0], p[1]).length())
            .fold(0.0, f32::max);
        assert!((reach - 88.0).abs() < 1.0, "{reach}");
        assert!(t.height - reach > 30.0);
        // The blades turn ahead of the tower's top.
        assert!(HUB_AHEAD - 2.0 > turbine_radius(1.0));
        let lights = lights(&terrain, &t);
        assert_eq!(lights.len(), 6, "two on the nacelle, four on the tower");
        assert!(lights[..2].iter().all(|p| p.y > ground + 166.0));
        // A small one: no lights on its tower, no marks.
        let small = turbine_thing(80.0, 60.0);
        assert_eq!(lights_of(&small).len(), 2);
        let solid = super::super::solid(&terrain, &t);
        assert!(solid.half.x >= turbine_radius(0.0) && solid.top > ground + 160.0);
        // The blink: on, off, on, off over four seconds.
        let lit: Vec<bool> = [0.5, 1.2, 2.0, 3.0, 4.5].map(blink_lit).to_vec();
        assert_eq!(lit, [true, false, true, false, true]);
        // Fading from the fog's end to `FADE_END`.
        assert_eq!(fade_at(400.0, 480.0), 1.0);
        assert_eq!(fade_at(FADE_END + 1.0, 480.0), 0.0);
    }

    /// Gerach's tall things and transformer stations: about as many of each as mapped on
    /// its chunks, clear of the roads as the objects by the way, solid to their top, the
    /// tall ones seen from afar; the power's mapped buildings are drawn as theirs.
    #[test]
    fn gerachs_tall_things_stand_clear() {
        use crate::buildings::BuildingKind;
        let terrain = Terrain::baked();
        let tall: Vec<&Thing> = terrain.things.iter().filter(|t| is_tall(t.kind)).collect();
        let count = |kinds: &[u8]| tall.iter().filter(|t| kinds.contains(&t.kind)).count();
        let houses =
            |kind: BuildingKind| terrain.buildings.iter().filter(|b| b.kind == kind).count();
        let counts = [
            ("masts", count(&[thing::LATTICE_MAST, thing::MAST]), 7),
            ("telecom towers", count(&[thing::TELECOM_TOWER]), 3),
            ("observation towers", count(&[thing::OBSERVATION_TOWER]), 1),
            ("flagpoles", count(&[thing::FLAGPOLE]), 9),
            (
                "transformer stations",
                count(&[thing::KIOSK, thing::TRANSFORMER_TOWER]),
                4,
            ),
            (
                "seen from afar",
                tall.iter().filter(|t| seen_far(t)).count(),
                9,
            ),
            (
                "transformer towers' buildings",
                houses(BuildingKind::TransformerTower),
                18,
            ),
            ("stations' buildings", houses(BuildingKind::Station), 20),
        ];
        println!("{counts:?}");
        for (what, n, least) in counts {
            assert!(n >= least, "{n} {what}");
        }
        for t in &tall {
            super::super::wayside::tests::stands_clear(&terrain, t);
            let solid = super::super::solid(&terrain, t);
            assert!(solid.top - solid.bottom > t.height, "{t:?}");
        }
    }

    /// Masts and towers from `LIT` up carry lights, lower ones none.
    #[test]
    fn tall_masts_are_lit() {
        let mut t = Thing {
            kind: thing::LATTICE_MAST,
            variant: 0,
            at: Vec2::ZERO,
            angle: 0.0,
            height: 60.0,
        };
        assert!(lights_of(&t).is_empty());
        t.height = 120.0;
        assert_eq!(lights_of(&t).len(), 1);
        t.height = 200.0;
        assert_eq!(lights_of(&t).len(), 5);
    }
}
