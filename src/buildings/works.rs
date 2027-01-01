//! What makes an industrial or commercial hall look like one where people work
//! (`PremisesKind::Works`): a low band of panes high under the eaves of its long walls, roller
//! doors on the side the map says (as many as its length has room for), and at one end of its
//! front an office corner in its own colour, a few ordinary windows in one or two storeys and
//! a plain door under a small canopy.
//!
//! The order matters: the office takes its end of the wall first, the doors what's left of it,
//! the panes what nothing else is in. All of it stands on the walls as what's on a house does
//! (`facade.rs`). The simple level has the colours, the panes and the doors' leaves.

use super::facade::{Facades, MARGIN, Opening, Site, Wall, Window, fits, lift, seed, sides};
use super::premises::{CANOPY, FRAMES, PLASTER};
use super::shaped::spans;
use super::style::Rgba;
use super::surface::Skin;
use super::*;

/// Halls' walls: sheet metal, light and grey; where the roof isn't metal plaster or brick.
const CLADDING: [Rgba; 6] = [
    [0.66, 0.67, 0.67, 1.0],
    [0.74, 0.74, 0.71, 1.0],
    [0.55, 0.57, 0.59, 1.0],
    [0.43, 0.45, 0.47, 1.0],
    [0.68, 0.66, 0.60, 1.0],
    [0.33, 0.36, 0.39, 1.0],
];
/// An office's corner: white, light grey, anthracite, a dull blue.
const OFFICES: [Rgba; 4] = [
    [0.86, 0.86, 0.84, 1.0],
    [0.62, 0.63, 0.63, 1.0],
    [0.17, 0.18, 0.19, 1.0],
    [0.20, 0.27, 0.34, 1.0],
];
/// The share of halls without a metal roof that are brick, and of halls with a coloured band
/// along the top of their walls.
const BRICKS: f32 = 0.2;
const BANDED: f32 = 0.4;

/// How many halls (two thirds of their panes) and offices in a hundred are lit at night: few
/// work then.
const AT_NIGHT: u32 = 14;
const LATE: u32 = 30;

/// An office corner's width (m, at least and most), and the share of its wall at most.
const OFFICE: Vec2 = Vec2::new(5.4, 9.5);
const SHARE: f32 = 0.45;
/// Its door, its windows, how far apart those are, its storeys' height (m).
const DOOR: Vec2 = Vec2::new(1.15, 2.15);
const WINDOW: Vec2 = Vec2::new(1.45, 1.25);
const APART: f32 = 2.25;
const LEVEL: f32 = 3.0;
/// What its door takes of it with the wall beside (m).
const DOORWAY: f32 = 2.1;

/// A wall shorter than this has no row of panes (m); the panes' foot is at least this far over
/// the ground, they are no lower than this, and a stretch of them no shorter.
const LONG: f32 = 7.0;
const SILL: f32 = 1.75;
const LOW: f32 = 0.6;
const STRETCH: f32 = 2.2;
/// The coloured band's height (m).
const BAND: f32 = 0.45;

/// A hall's office corner: its wall, from and to along it, up to (y), its door.
pub(super) struct Office {
    pub wall: usize,
    pub u: [f32; 2],
    pub top: f32,
    pub door: Opening,
}

/// A stretch of a hall's high windows.
pub(super) struct Panes {
    pub wall: usize,
    pub u: [f32; 2],
    pub y: [f32; 2],
    pub lit: bool,
}

/// The walls' colour and make.
pub(super) fn walls(metal: bool, r: &dyn Fn(u32) -> f32) -> (Rgba, Skin) {
    if metal {
        (pick(&CLADDING, r(6)), Skin::Siding)
    } else if r(23) < BRICKS {
        (pick(&BRICK, r(6)), Skin::Brick)
    } else {
        (pick(&PLASTER, r(6)), Skin::Rendered)
    }
}

/// The colour of the band along the top of the walls, if the hall has one.
pub(super) fn band(r: &dyn Fn(u32) -> f32) -> Option<Rgba> {
    (r(47) < BANDED).then(|| super::premises::band(r))
}

/// The roller doors in a stretch of wall `length` long with `room` over the ground (m): where
/// along it each is, its size. High where the eaves leave room over them for the panes.
pub(super) fn gates(length: f32, room: f32, r: f32) -> Vec<(f32, Vec2)> {
    let height = (room - 1.5).max(room.min(3.4)).min(4.4);
    let wide = if height > 3.7 { 4.0 } else { 3.4 };
    let most = (length / 8.0).floor().clamp(1.0, 5.0);
    let count = (most - (r * 2.0).floor()).max(1.0);
    let wide = f32::min(length / count - 0.8, wide);
    if wide < 2.4 || height < 2.2 {
        return Vec::new();
    }
    let step = (length / count).min(wide + 2.6);
    (0..count as usize)
        .map(|k| {
            let along = length / 2.0 + (k as f32 - (count - 1.0) / 2.0) * step;
            (along, Vec2::new(wide, height))
        })
        .collect()
}

impl Wall {
    /// How high it is (y) all along from `u[0]` to `u[1]`: its lowest top there.
    pub(super) fn top_over(&self, u: [f32; 2]) -> Option<f32> {
        let n = ((u[1] - u[0]) / 1.5).ceil().max(1.0) as usize;
        (0..=n)
            .map(|i| {
                let at = u[0].lerp(u[1], i as f32 / n as f32);
                let at = at.clamp(u[0] + 0.01, u[1] - 0.01);
                (spans(&self.poly, at, true).last()).map(|s| s.1)
            })
            .reduce(|a, b| a.zip(b).map(|(a, b)| a.min(b)))
            .flatten()
    }

    /// The ground before it at `u` along it (y).
    pub(super) fn ground(&self, site: &Site, u: f32) -> f32 {
        let p = self.start + self.along * u + self.out * 0.3;
        site.terrain.sample(p.x, p.y).0
    }
}

impl Facades<'_> {
    fn is_works(&self, part: usize) -> bool {
        (self.parts[part].premises).is_some_and(|p| p.kind == PremisesKind::Works)
    }

    /// The office corner of a hall: in its biggest part with a front, at the end of the longest
    /// wall that way that stands free, else its other end.
    pub(super) fn place_office(&mut self, site: &Site) {
        let Some((p, way)) = (0..self.parts.len())
            .filter(|&p| self.is_works(p))
            .filter_map(|p| Some((p, self.parts[p].premises?.front?)))
            .max_by(|a, b| self.parts[a.0].area.total_cmp(&self.parts[b.0].area))
        else {
            return;
        };
        let mut walls: Vec<usize> = (0..self.walls.len())
            .filter(|&k| {
                let w = &self.walls[k];
                w.part == p && w.footed && w.out.dot(way) > 0.97
            })
            .collect();
        walls.sort_by(|&a, &b| self.walls[b].length.total_cmp(&self.walls[a].length));
        let first = roll(self.building, 48) < 0.5;
        let found = walls.iter().find_map(|&k| {
            let mut ends = [first, !first];
            ends.sort_by_key(|&far| !self.corner_open(site, k, far));
            ends.iter().find_map(|&far| self.office(site, k, far))
        });
        if let Some((office, windows)) = found {
            self.side_doors.push(office.door);
            self.offices.push(office);
            self.windows.extend(windows);
        }
    }

    /// An office corner at wall `k`'s near end (`far`: its far one), as wide as it has room for.
    fn office(&self, site: &Site, k: usize, far: bool) -> Option<(Office, Vec<Window>)> {
        let w = &self.walls[k];
        let id = self.building.id as u32;
        // (The doors on the same wall take the rest: leave them some.)
        let shared = (self.part(w).way).is_some_and(|way| w.out.dot(way) > 0.8);
        let most = if shared {
            (w.length * SHARE).max(OFFICE.x).min(w.length - 4.6)
        } else {
            w.length - 1.0
        };
        let wide = (OFFICE.x + (OFFICE.y - OFFICE.x) * roll(self.building, 49)).min(most);
        if wide < OFFICE.x {
            return None;
        }
        let u = if far {
            [w.length - wide, w.length]
        } else {
            [0.0, wide]
        };
        // (The window's and the door's places from the building's corner in.)
        let along = |d: f32| if far { w.length - d } else { d };
        let door = self.opening(site, k, along(wide - DOORWAY / 2.0), DOOR)?;
        let ground = [u[0] + 0.3, (u[0] + u[1]) / 2.0, u[1] - 0.3]
            .map(|u| w.ground(site, u))
            .into_iter()
            .fold(f32::MIN, f32::max);
        let under = w.top_over([u[0] + 0.1, u[1] - 0.1])?;
        let room = wide - DOORWAY - 0.5;
        let count = (room / APART).floor().max(1.0) as u32;
        let two = under - ground > 2.0 * LEVEL + 0.4;
        let mut windows = Vec::new();
        for storey in 0..if two { 2 } else { 1 } {
            let sill = ground + 0.95 + LEVEL * storey as f32;
            // (Over the door too, upstairs.)
            let over = (storey > 0).then(|| along(wide - DOORWAY / 2.0));
            let row = (0..count).map(|i| along(0.5 + room * (i as f32 + 0.5) / count as f32));
            for (i, at) in row.chain(over).enumerate() {
                let half = Vec2::new(WINDOW.x / 2.0, 0.0);
                let lo = Vec2::new(at, sill) - half;
                let hi = Vec2::new(at, sill + WINDOW.y) + half;
                let c = w.start + w.along * at;
                let near = door.near(k, at, sill, WINDOW, 0.25);
                if near || !fits(&w.poly, lo, hi) || (site.built)(c + w.out * 0.4) {
                    continue;
                }
                windows.push(Window {
                    place: Opening {
                        wall: k,
                        along: at,
                        sill,
                        size: WINDOW,
                    },
                    seed: seed(id, k, 60 + storey, i as u32),
                    storey,
                    door: false,
                    cellar: false,
                });
            }
        }
        if windows.is_empty() {
            return None;
        }
        let top = ground + if two { 2.0 * LEVEL + 0.2 } else { LEVEL + 0.3 };
        let office = Office {
            wall: k,
            u: [u[0].max(0.02), u[1].min(w.length - 0.02)],
            top: top.min(under - 0.06),
            door,
        };
        Some((office, windows))
    }

    /// From and to along wall `k` what an office corner leaves of it.
    pub(super) fn beside_office(&self, k: usize) -> [f32; 2] {
        let length = self.walls[k].length;
        match self.offices.iter().find(|o| o.wall == k) {
            Some(o) if o.u[0] < 0.5 => [o.u[1], length],
            Some(o) => [0.0, o.u[0]],
            None => [0.0, length],
        }
    }

    /// The high windows along a hall's two longest walls of each of its parts, and along the one
    /// with the doors: under the eaves, where no door, office or neighbour is.
    pub(super) fn place_panes(&mut self, site: &Site) {
        let late = self.night(51, AT_NIGHT);
        let high = [0.8, 1.0, 1.3][(roll(self.building, 52) * 3.0) as usize % 3];
        // All along, or in bays.
        let bays = roll(self.building, 53) < 0.5;
        let mut found = Vec::new();
        for p in (0..self.parts.len()).filter(|&p| self.is_works(p)) {
            let mut walls: Vec<usize> = (0..self.walls.len())
                .filter(|&k| {
                    let w = &self.walls[k];
                    w.part == p && w.footed && w.length >= LONG
                })
                .collect();
            walls.sort_by(|&a, &b| self.walls[b].length.total_cmp(&self.walls[a].length));
            let gated = |k: usize| self.gates.iter().any(|g| g.wall == k);
            let mut rank = 0..;
            walls.retain(|&k| rank.next().is_some_and(|i: u32| i < 2) || gated(k));
            for k in walls {
                let y = self.panes_level(site, k, high);
                let Some(y) = y else { continue };
                for u in self.stretches(site, k, y, bays) {
                    found.extend(self.working(u, late).map(|(u, lit)| Panes {
                        wall: k,
                        u,
                        y,
                        lit,
                    }));
                }
            }
        }
        self.panes = found;
    }

    /// A stretch of panes as at night: where the hall is worked in `late`, pieces of it lit and
    /// others not, else all of it dark.
    fn working(&self, u: [f32; 2], late: bool) -> impl Iterator<Item = ([f32; 2], bool)> + use<> {
        const PIECE: f32 = 7.0;
        let n = if late {
            ((u[1] - u[0]) / PIECE).ceil().max(1.0) as usize
        } else {
            1
        };
        let first = (roll(self.building, 58) * 3.0) as usize;
        let at = move |i: usize| u[0].lerp(u[1], i as f32 / n as f32);
        (0..n).map(move |i| ([at(i), at(i + 1)], late && (i + first) % 3 != 2))
    }

    /// The foot and head (y) of a row of panes `high` along wall `k`, under its eaves (and the
    /// coloured band there), lower where it has less room over the ground.
    fn panes_level(&self, site: &Site, k: usize, high: f32) -> Option<[f32; 2]> {
        let w = &self.walls[k];
        let ends = [0.6, w.length - 0.6];
        let ground = (0..=4)
            .map(|i| w.ground(site, ends[0].lerp(ends[1], i as f32 / 4.0)))
            .fold(f32::MIN, f32::max);
        let band = self.band_of(w.part).map_or(0.0, |_| BAND);
        let head = w.top_over(ends)? - MARGIN - 0.15 - band;
        let high = high.min(head - ground - SILL);
        (high >= LOW).then_some([head - high, head])
    }

    /// Where along wall `k` between `y` nothing else is: each from and to, in bays if so asked.
    fn stretches(&self, site: &Site, k: usize, y: [f32; 2], bays: bool) -> Vec<[f32; 2]> {
        const STEP: f32 = 1.2;
        const BAY: usize = 5;
        let w = &self.walls[k];
        let (from, to) = (0.7, w.length - 0.7);
        let n = ((to - from) / STEP).floor().max(1.0) as usize;
        let at = |i: usize| from + (to - from) * i as f32 / n as f32;
        let size = Vec2::new((to - from) / n as f32, y[1] - y[0]);
        let free = |i: usize| {
            let (a, b) = (at(i), at(i + 1));
            let mid = (a + b) / 2.0;
            let taken = (self.gates.iter().chain(&self.side_doors))
                .chain(self.windows.iter().map(|w| &w.place))
                .any(|o| o.near(k, mid, y[0], size, 0.3));
            let office = (self.offices.iter())
                .any(|o| o.wall == k && a < o.u[1] + 0.3 && b > o.u[0] - 0.3 && y[0] < o.top + 0.2);
            let built = [a, mid, b]
                .iter()
                .any(|u| (site.built)(w.start + w.along * *u + w.out * 0.5));
            !(taken || office || built || self.on_front(k, mid, y[0], size, 0.3))
                && fits(&w.poly, Vec2::new(a, y[0]), Vec2::new(b, y[1]))
        };
        // (The bays from the wall's middle out, so both its ends look alike.)
        let gap = |i: usize| bays && n > BAY + 2 && (i + BAY - (n % BAY) / 2).is_multiple_of(BAY);
        let mut out: Vec<[f32; 2]> = Vec::new();
        let mut open = false;
        for i in 0..n {
            let on = !gap(i) && free(i);
            match out.last_mut().filter(|_| open && on) {
                Some(last) => last[1] = at(i + 1),
                None if on => out.push([at(i), at(i + 1)]),
                None => {}
            }
            open = on;
        }
        out.retain(|u| u[1] - u[0] >= STRETCH);
        out
    }

    /// Whether this building is among the `of` in a hundred that are (by its id).
    fn night(&self, salt: u32, of: u32) -> bool {
        roll(self.building, salt) * 100.0 < of as f32
    }

    /// Whether a window of an office is lit: in some offices most of them, in the others none.
    pub(super) fn office_lit(&self, seed: u32) -> bool {
        self.night(50, LATE) && (seed >> 7) % 100 < 65
    }

    /// The coloured band of a hall's part, if it has one and its walls are high enough.
    fn band_of(&self, part: usize) -> Option<Rgba> {
        let of = &self.parts[part];
        (of.look.band).filter(|_| self.is_works(part) && of.eave - of.floor > 4.0)
    }

    pub(super) fn works_glass(&self, glass: &mut FlatMesh, lit: &mut FlatMesh) {
        for p in &self.panes {
            let target = if p.lit { &mut *lit } else { &mut *glass };
            self.walls[p.wall].rect(target, p.u, p.y, PROUD, GLASS);
        }
    }

    /// The bands and the offices' corners: on both levels.
    pub(super) fn works_shell(&self, mesh: &mut FlatMesh) {
        for w in &self.walls {
            let Some(colour) = self.band_of(w.part) else {
                continue;
            };
            let top = self.part(w).eave - 0.05;
            let u = [0.0, w.length];
            if w.top_over(u).is_some_and(|t| t > top) {
                w.rect(mesh, u, [top - BAND, top], lift::BAY, colour);
            }
        }
        for o in &self.offices {
            let w = &self.walls[o.wall];
            let colour = pick(&OFFICES, roll(self.building, 54));
            w.rect(mesh, o.u, [self.part(w).low, o.top], lift::BEAM, colour);
        }
    }

    /// The panes' frames and the bars between them, the office door's canopy.
    pub(super) fn works_details(&self, mesh: &mut FlatMesh) {
        for p in &self.panes {
            let w = &self.walls[p.wall];
            let ([u0, u1], [y0, y1]) = (p.u, p.y);
            let rim = ([u0 - 0.07, u1 + 0.07], [y0 - 0.07, y1 + 0.07]);
            w.rect(mesh, rim.0, rim.1, lift::FRAME, FRAMES);
            let n = ((u1 - u0) / 2.0).round().max(1.0) as usize;
            // (One too where it goes on from the stretch before.)
            let goes_on = (self.panes.iter()).any(|o| o.wall == p.wall && o.u[1] == u0);
            for i in usize::from(!goes_on)..n {
                let u = u0.lerp(u1, i as f32 / n as f32);
                w.rect(mesh, [u - 0.04, u + 0.04], p.y, lift::OVER, FRAMES);
            }
        }
        for o in &self.offices {
            let w = &self.walls[o.wall];
            let (_, y) = sides(&o.door);
            let c = w.start + w.along * o.door.along;
            let half = o.door.size.x / 2.0 + 0.35;
            slab(
                mesh,
                c,
                w.along,
                w.out,
                y[1] + 0.15,
                half,
                1.0,
                0.12,
                CANOPY,
            );
            let under = [(-half, 0.0), (half, 0.0), (half, 1.0), (-half, 1.0)]
                .map(|(u, l)| w.at(o.door.along + u, y[1] + 0.15, l));
            quad(mesh, under, shade(CANOPY, 1.6), Vec3::NEG_Y);
        }
    }
}
