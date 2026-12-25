//! Solar parks' tables (the bake's `solar.rs` lays them out in rows facing south): panels
//! on a steel frame, their low edge `format::solar::LOW` over the ground, tilted by their
//! height. Thousands of them, so few triangles: the panels' slab goes into the chunk's
//! panels mesh (dark blue with a sheen, its own material; it casts shadows), the posts
//! into its fine layer (drawn only near); the detailed level adds a post pair every two
//! columns, the rails under the panels and the modules' frames on top.

use crate::maths;
use bevy::prelude::*;

use super::Thing;
use super::wayside::Frame;
use crate::terrain::format::{solar, thing};
use crate::terrain::{FlatMesh, Terrain};

/// The cells' dark blue, the panels' back sheet and frames, the modules' frames seen on
/// top, the steel.
pub const CELLS: [f32; 4] = [0.02, 0.04, 0.12, 1.0];
pub const BACK: [f32; 4] = [0.75, 0.76, 0.78, 1.0];
pub const FRAME: [f32; 4] = [0.62, 0.64, 0.66, 1.0];
pub const RIMS: [f32; 4] = [0.42, 0.44, 0.47, 1.0];
const STEEL: [f32; 4] = [0.50, 0.52, 0.53, 1.0];
/// The panels' thickness and how wide the modules' frames show on top (m).
pub const THICK: f32 = 0.04;
pub const RIM: f32 = 0.025;

/// Whether a kind is a solar table.
pub fn is_solar(kind: u8) -> bool {
    (thing::SOLAR..thing::VILLAGE).contains(&usize::from(kind))
}

/// Draws one table: the panels into `panels`, the frame under them into `fine`.
pub fn draw(
    terrain: &Terrain,
    t: &Thing,
    panels: &mut FlatMesh,
    fine: &mut FlatMesh,
    detailed: bool,
) {
    let axis = Vec2::from_angle(t.angle);
    let side = axis.perp();
    let (half, _) = t.size();
    let hl = half.x;
    let slope = solar::slope(t.kind) as f32;
    let tilt = solar::tilt(t.kind, f64::from(t.height)) as f32;
    let (hd, rise) = (slope * maths::cos(tilt) / 2.0, slope * maths::sin(tilt));
    let ground = |l: f32, w: f32| {
        let p = t.at + axis * l + side * w;
        terrain.sample(p.x, p.y).0
    };
    // The low edge follows the ground along the row (front, ends); the high edge is
    // `rise` over it. A point on the panels: along, up the slope (0 low, 1 high).
    let low = [ground(-hl, hd), ground(hl, hd)];
    let base = |l: f32| low[0] + (low[1] - low[0]) * (l / hl + 1.0) / 2.0 + solar::LOW as f32;
    let on = |l: f32, s: f32, lift: f32| {
        let p = t.at + axis * l + side * (hd - 2.0 * hd * s);
        Vec3::new(p.x, base(l) + rise * s + lift, p.y)
    };
    let up = (Vec3::Y * 2.0 * hd + Vec3::new(side.x, 0.0, side.y) * rise).normalize();
    // The slab: the cells on top, the back sheet under, the frame round.
    let top = [
        on(-hl, 0.0, 0.0),
        on(hl, 0.0, 0.0),
        on(hl, 1.0, 0.0),
        on(-hl, 1.0, 0.0),
    ];
    let under = top.map(|p| p - up * THICK);
    panels.facing([top[0], top[1], top[2]], CELLS, up);
    panels.facing([top[0], top[2], top[3]], CELLS, up);
    panels.facing([under[0], under[2], under[1]], BACK, -up);
    panels.facing([under[0], under[3], under[2]], BACK, -up);
    let middle = (top[0] + top[2]) / 2.0 - up * THICK / 2.0;
    for k in 0..4 {
        let (a, b) = (k, (k + 1) % 4);
        let q = [top[a], top[b], under[b], under[a]];
        let out = (q[0] + q[1]) / 2.0 - middle;
        panels.facing([q[0], q[1], q[2]], FRAME, out);
        panels.facing([q[0], q[2], q[3]], FRAME, out);
    }
    // The posts: at both ends, or a pair every two columns.
    let columns = usize::from(t.variant) + 1;
    let col = solar::COLUMN as f32;
    let posts: Vec<f32> = if detailed {
        let pairs = (columns / 2 + 1).max(2);
        (0..pairs)
            .map(|k| -hl + 0.3 + (2.0 * hl - 0.6) * k as f32 / (pairs - 1).max(1) as f32)
            .collect()
    } else {
        vec![-hl + 0.3, hl - 0.3]
    };
    let f = Frame {
        base: Vec3::new(t.at.x, 0.0, t.at.y),
        axis,
        side,
    };
    for &l in &posts {
        for s in [0.15, 0.85] {
            let p = on(l, s, -THICK);
            let w = hd - 2.0 * hd * s;
            let foot = ground(l, w) - 0.3;
            f.cuboid(fine, l, w, 0.05, 0.05, foot, p.y, STEEL);
        }
    }
    if !detailed {
        return;
    }
    // The rails along under the panels.
    for s in [0.15, 0.85] {
        let (a, b) = (on(-hl, s, -THICK - 0.04), on(hl, s, -THICK - 0.04));
        super::beam(fine, a, b, 0.04, STEEL);
    }
    // The modules' frames on top: across between columns, along between modules.
    let lift = 0.006;
    for k in 1..columns {
        let l = -hl + k as f32 * col;
        let q = [
            on(l - RIM, 0.0, lift),
            on(l + RIM, 0.0, lift),
            on(l + RIM, 1.0, lift),
            on(l - RIM, 1.0, lift),
        ];
        fine.facing([q[0], q[1], q[2]], RIMS, up);
        fine.facing([q[0], q[2], q[3]], RIMS, up);
    }
    let modules = solar::modules(t.kind);
    for k in 1..modules {
        let s = f32::from(k) / f32::from(modules);
        let r = RIM / slope;
        let q = [
            on(-hl, s - r, lift),
            on(hl, s - r, lift),
            on(hl, s + r, lift),
            on(-hl, s + r, lift),
        ];
        fine.facing([q[0], q[1], q[2]], RIMS, up);
        fine.facing([q[0], q[2], q[3]], RIMS, up);
    }
}

/// The way to true south at `at` (unit; +z on a map without a frame): the map's frame
/// is UTM's grid, whose north is off true north by the meridians' convergence (the
/// bake's `solar::south`).
pub fn south(terrain: &Terrain, at: Vec2) -> Vec2 {
    let Some(frame) = terrain.frame else {
        return Vec2::Y;
    };
    let p = (f64::from(at.x), f64::from(at.y));
    let (lat, lon) = frame.to_geo(p);
    let s = frame.to_local(lat - 0.001, lon);
    Vec2::new((s.0 - p.0) as f32, (s.1 - p.1) as f32).normalize_or(Vec2::Y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::format::class;

    /// Gerach's solar parks: thousands of tables in rows on their parks' meadow, facing
    /// south, clear of roads, paths and fences (`gerachs_things_stand_clear_and_solid_alike`
    /// checks every thing), each one solid box too high to drive under; a kiosk by each
    /// park's gate. `--nocapture` lists the parks' tables by chunk.
    #[test]
    fn gerachs_solar_tables_stand_in_rows_facing_south_and_are_solid() {
        let terrain = Terrain::baked();
        let tables: Vec<&Thing> = (terrain.things.iter())
            .filter(|t| is_solar(t.kind))
            .collect();
        let large = tables
            .iter()
            .filter(|t| t.kind == thing::LARGE_TABLE)
            .count();
        let columns: usize = tables.iter().map(|t| usize::from(t.variant) + 1).sum();
        println!(
            "{} solar tables ({large} three modules high), {columns} module columns",
            tables.len()
        );
        assert!(tables.len() > 3000 && large > 300, "{}", tables.len());
        let obstacles = crate::obstacles::build(&terrain);
        let mut facing_south = 0;
        for t in &tables {
            // On their park's meadow.
            assert_eq!(terrain.land_class(t.at.x, t.at.y), class::MEADOW, "{t:?}");
            // Tilted within the parks' range, the low edge too low to drive under.
            let tilt = solar::tilt(t.kind, f64::from(t.height)).to_degrees();
            assert!(
                (solar::TILT.0 - 0.01..=solar::TILT.1 + 0.01).contains(&tilt),
                "{t:?}"
            );
            // Facing south: filled in rows true south, mapped rows as mapped.
            let front = Vec2::from_angle(t.angle).perp();
            let towards = front.dot(south(&terrain, t.at));
            assert!(towards > 0.7, "{t:?} faces {towards}");
            facing_south += usize::from(towards > 0.999);
            // One solid box over its whole length.
            let ground = terrain.sample(t.at.x, t.at.y).0;
            let (half, _) = t.size();
            let solid = (obstacles.near(t.at, 0.5)).find(|b| {
                b.center == t.at && b.half == half && b.top > ground + solar::LOW as f32 + 1.0
            });
            assert!(solid.is_some_and(|b| b.bottom < ground - 0.4), "{t:?}");
        }
        assert!(facing_south * 2 > tables.len(), "{facing_south}");
        // Rows: most tables have one beside them along their row.
        let beside = (tables.iter())
            .filter(|t| {
                let axis = Vec2::from_angle(t.angle);
                tables.iter().any(|u| {
                    let d = u.at - t.at;
                    d.length() > 1.0 && d.dot(axis.perp()).abs() < 0.3 && d.length() < 20.0
                })
            })
            .count();
        assert!(
            beside * 10 > tables.len() * 8,
            "{beside} of {}",
            tables.len()
        );
        // A kiosk near most parks' tables.
        let kiosks = (terrain.things.iter())
            .filter(|t| t.kind == thing::KIOSK)
            .filter(|k| tables.iter().any(|t| t.at.distance(k.at) < 40.0))
            .count();
        assert!(kiosks >= 10, "{kiosks} kiosks by solar parks");
    }

    /// Every table draws its panels' slab, the detailed level more of its frame; a long
    /// one in a few hundred triangles.
    #[test]
    fn a_table_draws_its_panels_and_frame() {
        let terrain = Terrain::flat();
        for kind in [thing::TABLE, thing::LARGE_TABLE] {
            let t = Thing {
                kind,
                variant: solar::COLUMNS - 1,
                at: Vec2::ZERO,
                angle: 0.2,
                height: (solar::LOW + solar::slope(kind) * maths::sin(22f64.to_radians())) as f32,
            };
            let mut counts = [(0, 0); 2];
            for (k, detailed) in [false, true].into_iter().enumerate() {
                let (mut panels, mut fine) = Default::default();
                draw(&terrain, &t, &mut panels, &mut fine, detailed);
                counts[k] = (FlatMesh::triangles(&panels), FlatMesh::triangles(&fine));
            }
            assert_eq!(counts[0].0, 12, "{counts:?}");
            assert_eq!(counts[1].0, 12, "{counts:?}");
            assert!(counts[0].1 < counts[1].1 && counts[1].1 < 400, "{counts:?}");
            // The panels' top: its low edge at `LOW`, tilted 22°, facing the front.
            let mut panels = FlatMesh::default();
            draw(&terrain, &t, &mut panels, &mut FlatMesh::default(), false);
            let ys = panels.positions.iter().map(|p| p[1]);
            let lowest = ys.clone().fold(f32::MAX, f32::min);
            assert!(
                (lowest - (solar::LOW as f32 - THICK)).abs() < 0.02,
                "{lowest}"
            );
            let front = Vec2::from_angle(t.angle).perp();
            let n = panels.normals[0];
            assert!(
                Vec2::new(n[0], n[2]).dot(front) > 0.3 && n[1] > 0.9,
                "{n:?}"
            );
        }
    }
}
