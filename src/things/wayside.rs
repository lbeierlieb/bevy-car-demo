//! The objects from OSM by the way and in the country (the bake's `wayside.rs` places
//! them): Franconian wayside crosses, Bildstock and Marterl shrines, small chapels,
//! memorials, bus stops (the "H" sign on its pole, shelters, benches) and hunting stands.
//! Drawn in their kind's shape on both building detail levels; the detailed level adds
//! the small pieces (a cross's Corpus, a shrine's niche, a timetable box, a ladder's
//! rungs …). Each faces its front (the axis's `perp`, +w here) to the road.

use crate::maths;
use bevy::prelude::*;

use super::{BLACK, DARK_WOOD, METAL, Thing, WOOD, beam, cuboid, gable};
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Terrain};

const SANDSTONE: [f32; 4] = [0.70, 0.58, 0.44, 1.0];
const DARK_SANDSTONE: [f32; 4] = [0.55, 0.45, 0.34, 1.0];
const GRANITE: [f32; 4] = [0.47, 0.47, 0.49, 1.0];
const BRONZE: [f32; 4] = [0.32, 0.26, 0.16, 1.0];
const CORPUS: [f32; 4] = [0.86, 0.83, 0.76, 1.0];
const GILT: [f32; 4] = [0.78, 0.62, 0.26, 1.0];
const NICHE: [f32; 4] = [0.16, 0.13, 0.11, 1.0];
const PICTURE: [f32; 4] = [0.30, 0.38, 0.62, 1.0];
const LOG: [f32; 4] = [0.52, 0.40, 0.27, 1.0];
const PLASTER: [f32; 4] = [0.88, 0.86, 0.80, 1.0];
const TILES: [f32; 4] = [0.55, 0.22, 0.15, 1.0];
const SHINGLES: [f32; 4] = [0.27, 0.22, 0.19, 1.0];
const GLASS: [f32; 4] = [0.68, 0.78, 0.82, 1.0];
const STEEL: [f32; 4] = [0.33, 0.35, 0.38, 1.0];
const SIGN_YELLOW: [f32; 4] = [0.95, 0.80, 0.12, 1.0];
const SIGN_GREEN: [f32; 4] = [0.05, 0.45, 0.25, 1.0];
const PAPER: [f32; 4] = [0.92, 0.92, 0.90, 1.0];

/// Whether a kind is one of these.
pub fn is_wayside(kind: u8) -> bool {
    (thing::GARDEN..thing::TALL).contains(&usize::from(kind))
}

/// The thing's frame: a point along its axis (`l`), towards its front (`w`) and up from
/// the ground at its middle.
pub(super) struct Frame {
    pub(super) base: Vec3,
    pub(super) axis: Vec2,
    pub(super) side: Vec2,
}

impl Frame {
    pub(super) fn at(&self, l: f32, w: f32, up: f32) -> Vec3 {
        let p = self.axis * l + self.side * w;
        self.base + Vec3::new(p.x, up, p.y)
    }

    /// A box round (l, w) of half sides `hl`, `hw`, from `y0` to `y1`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn cuboid(
        &self,
        mesh: &mut FlatMesh,
        l: f32,
        w: f32,
        hl: f32,
        hw: f32,
        y0: f32,
        y1: f32,
        color: [f32; 4],
    ) {
        cuboid(
            mesh,
            self.at(l, w, 0.0),
            self.axis,
            Vec2::new(hl, hw),
            y0,
            y1,
            color,
        );
    }

    /// A flat plate facing `+w` (and `-w` behind), centred at (l, w, up), `hl` by `hu`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn plate(
        &self,
        mesh: &mut FlatMesh,
        l: f32,
        w: f32,
        up: f32,
        hl: f32,
        hu: f32,
        color: [f32; 4],
    ) {
        let c = self.at(l, w, up);
        let a = Vec3::new(self.axis.x, 0.0, self.axis.y) * hl;
        let u = Vec3::Y * hu;
        let out = Vec3::new(self.side.x, 0.0, self.side.y) * w.signum();
        let q = [c - a - u, c + a - u, c + a + u, c - a + u];
        mesh.facing([q[0], q[1], q[2]], color, out);
        mesh.facing([q[0], q[2], q[3]], color, out);
    }

    /// A Latin cross: its post from `y0` to `top` (`t` thick), its bar `half` each way
    /// along the axis at `bar`, at `w`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn cross(
        &self,
        mesh: &mut FlatMesh,
        w: f32,
        y0: f32,
        top: f32,
        bar: f32,
        half: f32,
        t: f32,
        color: [f32; 4],
    ) {
        self.cuboid(mesh, 0.0, w, t, t * 0.8, y0, top, color);
        self.cuboid(mesh, 0.0, w, half, t * 0.8, bar - t, bar + t, color);
    }

    /// A small figure (a Corpus, a statue) at (0, w), its feet at `y0`, `tall`.
    pub(super) fn figure(
        &self,
        mesh: &mut FlatMesh,
        w: f32,
        y0: f32,
        tall: f32,
        color: [f32; 4],
        arms: bool,
    ) {
        let s = tall / 1.7;
        self.cuboid(mesh, 0.0, w, 0.12 * s, 0.07 * s, y0, y0 + 0.85 * s, color);
        self.cuboid(
            mesh,
            0.0,
            w,
            0.18 * s,
            0.09 * s,
            y0 + 0.85 * s,
            y0 + 1.45 * s,
            color,
        );
        self.cuboid(
            mesh,
            0.0,
            w,
            0.09 * s,
            0.09 * s,
            y0 + 1.45 * s,
            y0 + 1.7 * s,
            color,
        );
        if arms {
            self.cuboid(
                mesh,
                0.0,
                w,
                0.5 * s,
                0.05 * s,
                y0 + 1.3 * s,
                y0 + 1.4 * s,
                color,
            );
        }
    }
}

/// Draws one of the objects.
pub fn draw(terrain: &Terrain, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let ground = terrain.sample(t.at.x, t.at.y).0;
    let axis = Vec2::from_angle(t.angle);
    let f = Frame {
        base: Vec3::new(t.at.x, ground, t.at.y),
        axis,
        side: axis.perp(),
    };
    let h = t.height;
    let (half, _) = t.size();
    match t.kind {
        thing::CROSS => match t.variant {
            // Sandstone: a stepped pedestal, the shaft and the cross; the Corpus on it.
            0 => {
                f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.25, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.0, 0.2, 0.16, 0.25, 1.1, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.0, 0.24, 0.2, 1.1, 1.22, DARK_SANDSTONE);
                f.cross(mesh, 0.0, 1.22, h, h - 0.45, 0.32, 0.07, SANDSTONE);
                if detailed {
                    f.cuboid(
                        mesh,
                        0.0,
                        0.0,
                        half.x + 0.05,
                        half.y + 0.05,
                        -0.3,
                        0.08,
                        DARK_SANDSTONE,
                    );
                    f.plate(mesh, 0.0, 0.161, 0.7, 0.13, 0.18, DARK_SANDSTONE);
                    f.figure(mesh, 0.08, h - 1.05, 0.62, CORPUS, true);
                }
            }
            // Wood: a tall cross under a small gabled roof.
            1 => {
                f.cross(mesh, 0.0, -0.3, h - 0.1, h - 0.75, 0.5, 0.07, DARK_WOOD);
                gable(
                    mesh,
                    f.at(0.0, 0.0, 0.0),
                    axis,
                    Vec2::new(0.62, 0.22),
                    h - 0.3,
                    h,
                    SHINGLES,
                    DARK_WOOD,
                );
                if detailed {
                    f.figure(mesh, 0.08, h - 1.45, 0.75, CORPUS, true);
                    f.plate(mesh, 0.0, 0.08, h - 0.5, 0.1, 0.05, PAPER);
                }
            }
            // An iron cross on a sandstone pedestal.
            _ => {
                f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.3, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.0, 0.18, 0.15, 0.3, 1.35, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.0, 0.22, 0.19, 1.35, 1.45, DARK_SANDSTONE);
                f.cross(mesh, 0.0, 1.45, h, h - 0.4, 0.3, 0.03, BLACK);
                if detailed {
                    f.figure(mesh, 0.04, h - 0.95, 0.5, GILT, true);
                    f.plate(mesh, 0.0, 0.151, 0.85, 0.12, 0.15, DARK_SANDSTONE);
                }
            }
        },
        thing::SHRINE => match t.variant {
            // A Bildstock: a column, the niche's house, its cap and a small cross.
            0 => {
                f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.2, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.0, 0.12, 0.12, 0.2, h - 0.95, SANDSTONE);
                f.cuboid(mesh, 0.0, 0.0, 0.27, 0.22, h - 0.95, h - 0.3, SANDSTONE);
                f.cuboid(
                    mesh,
                    0.0,
                    0.0,
                    0.31,
                    0.26,
                    h - 0.3,
                    h - 0.22,
                    DARK_SANDSTONE,
                );
                f.cross(mesh, 0.0, h - 0.22, h, h - 0.1, 0.07, 0.02, DARK_SANDSTONE);
                if detailed {
                    f.plate(mesh, 0.0, 0.222, h - 0.62, 0.16, 0.24, NICHE);
                    f.figure(mesh, 0.23, h - 0.82, 0.4, CORPUS, false);
                    f.cuboid(
                        mesh,
                        0.0,
                        0.0,
                        0.16,
                        0.16,
                        h - 1.05,
                        h - 0.95,
                        DARK_SANDSTONE,
                    );
                }
            }
            // A Marterl: a post with a roofed box and its picture.
            _ => {
                f.cuboid(mesh, 0.0, 0.0, 0.07, 0.07, -0.3, h - 0.8, DARK_WOOD);
                f.cuboid(mesh, 0.0, 0.0, 0.22, 0.12, h - 0.8, h - 0.3, WOOD);
                gable(
                    mesh,
                    f.at(0.0, 0.0, 0.0),
                    axis,
                    Vec2::new(0.3, 0.2),
                    h - 0.3,
                    h,
                    SHINGLES,
                    WOOD,
                );
                if detailed {
                    f.plate(mesh, 0.0, 0.122, h - 0.55, 0.15, 0.18, PICTURE);
                    f.cross(
                        mesh,
                        0.3,
                        h - 1.6,
                        h - 1.05,
                        h - 1.2,
                        0.12,
                        0.015,
                        DARK_WOOD,
                    );
                }
            }
        },
        thing::CHAPEL => {
            // A small white chapel, its door and gable to the front.
            let (hl, hw) = (half.x - 0.15, half.y - 0.15);
            let eaves = h - 1.2;
            f.cuboid(mesh, 0.0, 0.0, hl, hw, -0.3, eaves, PLASTER);
            gable(
                mesh,
                f.at(0.0, 0.0, 0.0),
                f.side,
                Vec2::new(hw + 0.15, hl + 0.15),
                eaves,
                h - 0.15,
                TILES,
                PLASTER,
            );
            f.plate(mesh, 0.0, hw + 0.01, 0.95, 0.4, 0.95, NICHE);
            if detailed {
                f.cross(
                    mesh,
                    hw + 0.15,
                    h - 0.3,
                    h + 0.25,
                    h + 0.05,
                    0.1,
                    0.02,
                    BLACK,
                );
                f.cuboid(mesh, 0.0, hw + 0.25, 0.6, 0.25, -0.3, 0.12, GRANITE);
                for l in [-hl - 0.01, hl + 0.01] {
                    f.cuboid(mesh, l, 0.0, 0.02, 0.2, 1.4, 2.0, GLASS);
                }
            }
        }
        thing::MEMORIAL => match t.variant {
            // A stone: a rough block.
            0 => {
                super::frustum(
                    mesh,
                    f.at(0.0, 0.0, -0.2),
                    axis,
                    half,
                    half * Vec2::new(0.7, 0.6),
                    h + 0.2,
                    GRANITE,
                );
                if detailed {
                    f.plate(mesh, 0.0, half.y * 0.86, h * 0.55, 0.18, 0.13, BRONZE);
                }
            }
            // A stele on a low plinth.
            1 => {
                f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.3, GRANITE);
                f.cuboid(mesh, 0.0, 0.0, half.x - 0.12, 0.1, 0.3, h, SANDSTONE);
                if detailed {
                    f.plate(mesh, 0.0, 0.102, h * 0.6, 0.18, 0.25, BRONZE);
                    f.cuboid(
                        mesh,
                        0.0,
                        0.0,
                        half.x - 0.08,
                        0.13,
                        h - 0.08,
                        h + 0.04,
                        DARK_SANDSTONE,
                    );
                }
            }
            // An obelisk.
            2 => {
                f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.5, GRANITE);
                super::frustum(
                    mesh,
                    f.at(0.0, 0.0, 0.5),
                    axis,
                    Vec2::splat(0.2),
                    Vec2::splat(0.1),
                    h - 0.75,
                    SANDSTONE,
                );
                super::frustum(
                    mesh,
                    f.at(0.0, 0.0, h - 0.25),
                    axis,
                    Vec2::splat(0.1),
                    Vec2::splat(0.005),
                    0.25,
                    SANDSTONE,
                );
                if detailed {
                    f.plate(mesh, 0.0, half.y + 0.001, 0.25, 0.25, 0.15, BRONZE);
                }
            }
            // A statue on a plinth.
            _ => {
                let plinth = (h - 1.5).max(0.6);
                f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, plinth, SANDSTONE);
                f.figure(mesh, 0.0, plinth, h - plinth, BRONZE, detailed);
                if detailed {
                    f.cuboid(
                        mesh,
                        0.0,
                        0.0,
                        half.x + 0.04,
                        half.y + 0.04,
                        plinth - 0.08,
                        plinth,
                        DARK_SANDSTONE,
                    );
                    f.plate(mesh, 0.0, half.y + 0.001, plinth * 0.55, 0.2, 0.12, BRONZE);
                }
            }
        },
        thing::WAR_MEMORIAL => {
            // Two steps, a block with the names, a stele and a cross or a statue on it.
            f.cuboid(mesh, 0.0, 0.0, half.x, half.y, -0.3, 0.2, GRANITE);
            f.cuboid(
                mesh,
                0.0,
                0.0,
                half.x - 0.2,
                half.y - 0.2,
                0.2,
                0.4,
                GRANITE,
            );
            f.cuboid(mesh, 0.0, 0.0, 0.5, 0.35, 0.4, 1.6, SANDSTONE);
            let top = if t.variant == 0 { h - 0.9 } else { h - 1.3 };
            f.cuboid(mesh, 0.0, 0.0, 0.3, 0.15, 1.6, top, SANDSTONE);
            if t.variant == 0 {
                f.cross(mesh, 0.0, top, h, h - 0.3, 0.25, 0.05, DARK_SANDSTONE);
            } else {
                f.figure(mesh, 0.0, top, h - top, BRONZE, detailed);
            }
            if detailed {
                f.plate(mesh, 0.0, 0.351, 1.0, 0.4, 0.45, BRONZE);
                f.cuboid(mesh, 0.0, 0.0, 0.55, 0.4, 1.5, 1.6, DARK_SANDSTONE);
            }
        }
        thing::BUS_SIGN => {
            // The "H" (Zeichen 224: a yellow disc in a green ring, a green H) across the
            // road on its pole; a timetable box below.
            f.cuboid(mesh, 0.0, 0.0, 0.035, 0.035, -0.3, h - 0.1, METAL);
            let (c, r) = (h - 0.32, 0.22);
            let disc = |mesh: &mut FlatMesh, radius: f32, out: f32, color| {
                // Round, in the plane across the axis, both faces.
                let centre = f.at(0.0, 0.0, c);
                let sides = 10;
                let at = |k: usize| {
                    let a = k as f32 * std::f32::consts::TAU / sides as f32;
                    let p = f.side * maths::cos(a) * radius;
                    centre + Vec3::new(p.x, maths::sin(a) * radius, p.y)
                };
                for s in [-1.0f32, 1.0] {
                    let o = Vec3::new(f.axis.x, 0.0, f.axis.y) * s * out;
                    for k in 1..sides - 1 {
                        mesh.facing([at(0) + o, at(k) + o, at(k + 1) + o], color, o);
                    }
                }
            };
            disc(mesh, r, 0.04, SIGN_GREEN);
            disc(mesh, r - 0.035, 0.045, SIGN_YELLOW);
            // The H's two strokes and its bar, on both faces.
            for s in [-1.0f32, 1.0] {
                let o = Vec3::new(f.axis.x, 0.0, f.axis.y) * s * 0.05;
                let quad = |mesh: &mut FlatMesh, w: f32, up: f32, hw: f32, hu: f32| {
                    let m = f.at(0.0, w, c + up) + o;
                    let a = Vec3::new(f.side.x, 0.0, f.side.y) * hw;
                    let u = Vec3::Y * hu;
                    mesh.facing([m - a - u, m + a - u, m + a + u], SIGN_GREEN, o);
                    mesh.facing([m - a - u, m + a + u, m - a + u], SIGN_GREEN, o);
                };
                quad(mesh, -0.07, 0.0, 0.025, 0.11);
                quad(mesh, 0.07, 0.0, 0.025, 0.11);
                quad(mesh, 0.0, 0.0, 0.05, 0.022);
            }
            if detailed {
                // The stop's name plate over the sign, the timetable box below it, facing
                // away from the road (where people wait).
                f.cuboid(mesh, 0.0, 0.0, 0.03, 0.2, h - 0.08, h + 0.06, SIGN_YELLOW);
                f.cuboid(mesh, 0.0, -0.07, 0.17, 0.03, 1.25, 1.65, STEEL);
                f.plate(mesh, 0.0, -0.101, 1.45, 0.14, 0.17, PAPER);
            }
        }
        thing::BUS_SHELTER => shelter(&f, t, mesh, detailed),
        thing::BENCH => {
            f.cuboid(mesh, 0.0, 0.0, half.x, 0.2, 0.42, 0.47, WOOD);
            f.cuboid(mesh, 0.0, -0.22, half.x, 0.03, 0.55, 0.85, WOOD);
            for l in [-half.x + 0.1, half.x - 0.1] {
                f.cuboid(mesh, l, 0.0, 0.03, 0.2, -0.2, 0.42, STEEL);
                if detailed {
                    f.cuboid(mesh, l, -0.2, 0.03, 0.03, 0.42, 0.85, STEEL);
                }
            }
        }
        thing::HUNTING_STAND => stand(&f, t, mesh, detailed),
        _ => {}
    }
}

/// A bus shelter: its back to the land, open to the road; glass and steel or wood.
fn shelter(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let (half, h) = t.size();
    let wooden = t.variant & 1 != 0;
    let bench = t.variant & 2 != 0;
    let (hl, hw) = (half.x - 0.05, half.y - 0.05);
    if wooden {
        // Plank walls behind and at the sides, a pent roof falling to the back.
        f.cuboid(mesh, 0.0, -hw, hl, 0.05, -0.3, h - 0.35, DARK_WOOD);
        for l in [-hl, hl] {
            f.cuboid(mesh, l, -0.1, 0.05, hw - 0.1, -0.3, h - 0.3, DARK_WOOD);
        }
        for l in [-hl, hl] {
            f.cuboid(mesh, l, hw, 0.06, 0.06, -0.3, h - 0.2, WOOD);
        }
        super::frustum_between(
            mesh,
            f.at(0.0, 0.0, 0.0),
            f.axis,
            Vec2::new(hl + 0.2, hw + 0.25),
            Vec2::new(hl + 0.2, hw + 0.25),
            h - 0.2,
            h,
            TILES,
        );
        if detailed {
            for k in 1..6 {
                let up = k as f32 * (h - 0.4) / 6.0;
                f.cuboid(mesh, 0.0, -hw + 0.055, hl, 0.005, up - 0.02, up, WOOD);
            }
            f.cuboid(mesh, 0.0, hw, hl, 0.06, h - 0.35, h - 0.2, WOOD);
        }
    } else {
        // Steel posts, glass behind and at the sides, a flat roof.
        for l in [-hl, hl] {
            for w in [-hw, hw] {
                f.cuboid(mesh, l, w, 0.04, 0.04, -0.3, h - 0.1, STEEL);
            }
        }
        f.cuboid(mesh, 0.0, -hw, hl, 0.015, 0.15, h - 0.2, GLASS);
        for l in [-hl, hl] {
            f.cuboid(mesh, l, -hw * 0.3, 0.015, hw * 0.7, 0.15, h - 0.2, GLASS);
        }
        f.cuboid(mesh, 0.0, 0.0, hl + 0.1, hw + 0.15, h - 0.12, h, STEEL);
        if detailed {
            f.cuboid(mesh, 0.0, -hw, hl, 0.03, h - 0.24, h - 0.12, STEEL);
            f.cuboid(mesh, 0.0, -hw, hl, 0.03, 0.1, 0.18, STEEL);
            // A timetable on the back pane.
            f.plate(mesh, -hl + 0.45, -hw + 0.02, 1.5, 0.25, 0.3, PAPER);
        }
    }
    if bench {
        f.cuboid(
            mesh,
            0.0,
            -hw + 0.3,
            hl - 0.4,
            0.18,
            0.42,
            0.47,
            if wooden { WOOD } else { STEEL },
        );
        if detailed {
            for l in [-hl + 0.5, hl - 0.5] {
                f.cuboid(mesh, l, -hw + 0.3, 0.03, 0.15, -0.2, 0.42, STEEL);
            }
        }
    }
}

/// A hunting stand: four splayed legs, a platform, a rail (open) or a cabin (covered),
/// the ladder up its back.
fn stand(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let (half, h) = t.size();
    let covered = t.variant == 1;
    let seat = h - if covered { 2.0 } else { 1.1 };
    let top = 0.55;
    for (i, j) in [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)] {
        beam(
            mesh,
            f.at(i * half.x, j * half.y, -0.3),
            f.at(i * top, j * top, if covered { seat } else { seat + 1.0 }),
            0.06,
            LOG,
        );
    }
    f.cuboid(mesh, 0.0, 0.0, top + 0.1, top + 0.1, seat - 0.1, seat, WOOD);
    if covered {
        f.cuboid(mesh, 0.0, 0.0, top, top, seat, seat + 1.55, DARK_WOOD);
        super::frustum_between(
            mesh,
            f.at(0.0, 0.0, 0.0),
            f.axis,
            Vec2::splat(top + 0.15),
            Vec2::splat(top + 0.15),
            h - 0.4,
            h - 0.3,
            SHINGLES,
        );
        gable(
            mesh,
            f.at(0.0, 0.0, 0.0),
            f.axis,
            Vec2::splat(top + 0.15),
            h - 0.3,
            h,
            SHINGLES,
            DARK_WOOD,
        );
        // The window slit to the front.
        f.plate(mesh, 0.0, top + 0.005, seat + 1.15, top - 0.12, 0.16, NICHE);
    } else {
        // The rail round the seat, open to the front but for the gun rest.
        for (w, up) in [(-top, 0.55), (-top, 1.0), (top, 0.9)] {
            f.cuboid(mesh, 0.0, w, top, 0.03, seat + up - 0.04, seat + up, LOG);
        }
        for l in [-top, top] {
            f.cuboid(mesh, l, 0.0, 0.03, top, seat + 0.96, seat + 1.0, LOG);
        }
        // A bench.
        f.cuboid(
            mesh,
            0.0,
            -top + 0.15,
            top - 0.1,
            0.12,
            seat + 0.4,
            seat + 0.45,
            WOOD,
        );
    }
    // The ladder: two rails from the ground behind up to the platform's back.
    let (foot, head) = (-top - 0.85, -top - 0.02);
    for l in [-0.22, 0.22] {
        beam(
            mesh,
            f.at(l, foot, -0.2),
            f.at(l, head, seat + 0.3),
            0.035,
            LOG,
        );
    }
    if detailed {
        let rungs = (seat / 0.4) as usize;
        for k in 1..rungs {
            let s = k as f32 / rungs as f32;
            let w = foot + (head - foot) * s;
            let up = -0.2 + (seat + 0.5) * s;
            beam(mesh, f.at(-0.22, w, up), f.at(0.22, w, up), 0.02, LOG);
        }
        // Cross braces between the legs at the sides.
        for i in [-1.0f32, 1.0] {
            beam(
                mesh,
                f.at(i * half.x * 0.9, -half.y * 0.9, 0.3),
                f.at(i * (top + 0.05), top + 0.05, seat - 0.3),
                0.03,
                LOG,
            );
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Asserts that `t`'s box is clear of drives, paths and the roads for cars by the AI
    /// drivers' room (`OFF_ROAD` in the bake).
    pub(in crate::things) fn stands_clear(terrain: &Terrain, t: &Thing) {
        // Its box's corners, sides' middles and middle.
        let (half, _) = t.size();
        let (a, s) = (Vec2::from_angle(t.angle), Vec2::from_angle(t.angle).perp());
        for i in [-1.0, 0.0, 1.0] {
            for j in [-1.0, 0.0, 1.0] {
                let p = t.at + a * half.x * i + s * half.y * j;
                assert!(terrain.drive_at(p).is_none(), "{t:?} on a drive");
                assert!(terrain.road_clearance(p, 1.0) > 0.5, "{t:?} on a path");
                for road in terrain.roads.iter().filter(|r| r.for_cars() && !r.bridge) {
                    for (i, w) in road.points.windows(2).enumerate() {
                        let length = w[0].distance(w[1]).max(1e-6);
                        let along =
                            ((p - w[0]).dot(w[1] - w[0]) / (length * length)).clamp(0.0, 1.0);
                        let off = w[0].lerp(w[1], along).distance(p)
                            - road.width_at(road.along[i] + along * length) / 2.0;
                        assert!(off > 1.7, "{t:?} {off:.2} m off a road's edge");
                    }
                }
            }
        }
    }

    /// Gerach's objects: about as many of each as mapped on its chunks, every one clear of
    /// the roads for cars by the AI drivers' room (`OFF_ROAD` in the bake), of paths and
    /// of drives, and solid.
    #[test]
    fn gerachs_objects_stand_off_the_roads_as_mapped() {
        let terrain = Terrain::baked();
        let objects: Vec<&Thing> = (terrain.things.iter())
            .filter(|t| is_wayside(t.kind))
            .collect();
        let count = |kinds: &[u8]| objects.iter().filter(|t| kinds.contains(&t.kind)).count();
        let counts = [
            ("crosses", count(&[thing::CROSS]), 70),
            ("shrines", count(&[thing::SHRINE, thing::CHAPEL]), 18),
            (
                "memorials",
                count(&[thing::MEMORIAL, thing::WAR_MEMORIAL]),
                30,
            ),
            ("bus stops", count(&[thing::BUS_SIGN]), 60),
            ("bus shelters", count(&[thing::BUS_SHELTER]), 30),
            ("hunting stands", count(&[thing::HUNTING_STAND]), 80),
        ];
        println!("{counts:?}");
        for (what, n, least) in counts {
            assert!(n >= least, "{n} {what}");
        }
        for t in &objects {
            stands_clear(&terrain, t);
            let solid = super::super::solid(&terrain, t);
            assert!(solid.top - solid.bottom > t.height, "{t:?}");
        }
    }
}
