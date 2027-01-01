//! What stands on a building's walls (`Facades`), the same way on the survey's shapes
//! (`shaped.rs`) and on the fitted boxes: windows in rows per storey where they fit
//! (gables get theirs under the roof), over each other in columns; the door on the wall
//! facing the road; gates; a home's balconies on a wall towards the sun and the garden,
//! never over a road; and by its `Style` frames, stone surrounds, shutters, rolling
//! shutters' boxes, corner stones, a strip of glass blocks up the stairs, timber framing.
//! The ground floor is level all round; where a slope leaves the foot of the wall well under
//! it, that is the cellar's wall: the base strip up to the floor (`shaders/house.wesl`), with
//! the cellar's windows in it.
//! Where nothing may be: near a wall polygon's edges (`MARGIN`: corners, roof lines, the
//! ground), against another building.
//!
//! Both levels have what makes a house of its age from afar (`Facades::shell`: the glass,
//! the balconies' railings, a coloured bay, the timbers' main lines over a wall as dark as
//! all of them make it); the detailed one the rest (`Facades::details`).
//!
//! Things flat on a wall are single quads one over the other (`LIFT`), a window's frame
//! under its glass, so an ordinary window takes a dozen triangles with its frame and sill.

use super::premises::{self, Front};
use super::shaped::spans;
use super::style::{Look, Railing, Rgba, Timber};
use super::surface::Skin;
use super::works::{Office, Panes};
use super::*;
use crate::things::{letters, signs::Face};

/// A wall's details keep this far (m) off its polygon's edges (corners, roof lines).
pub(super) const MARGIN: f32 = 0.25;
/// Walls shorter than this (m) get no details.
pub(super) const SHORT: f32 = 1.6;

/// How far off the wall what's flat on it is (m), from below: a bay's colour, timbers and
/// corner stones, surrounds, frames, (the glass, `PROUD`), what's seen behind a lit front's
/// foot, what's over the glass.
pub(super) mod lift {
    pub const BAY: f32 = 0.008;
    pub const BEAM: f32 = 0.014;
    pub const SURROUND: f32 = 0.018;
    pub const FRAME: f32 = 0.024;
    pub const GOODS: f32 = 0.033;
    pub const OVER: f32 = 0.037;
    pub const SHUTTER: f32 = 0.05;
}

/// A timber's width (m), and the share of a framed wall that's timber (what a far one is
/// darkened by, over the main lines it still draws).
const BEAM_WIDTH: f32 = 0.17;
const FRAMED: f32 = 0.2;
/// Timbers stand this far apart at most (m).
const BAY: f32 = 1.45;

/// A wall's plane and polygon: `start` on the ground plan, `along` it, `out` from it;
/// its polygon in (metres along, y).
pub(super) struct Wall {
    pub part: usize,
    pub start: Vec2,
    pub along: Vec2,
    pub out: Vec2,
    pub length: f32,
    pub poly: Vec<Vec2>,
    /// Its foot is the ground (it can take a door).
    pub footed: bool,
}

impl Wall {
    /// The point `u` along it, `lift` off it (m).
    pub(super) fn at(&self, u: f32, y: f32, lift: f32) -> Vec3 {
        at(self.start + self.along * u + self.out * lift, y)
    }

    fn normal(&self) -> Vec3 {
        self.out.extend(0.0).xzy()
    }

    /// A rectangle on it, `lift` off it.
    pub(super) fn rect(
        &self,
        mesh: &mut FlatMesh,
        u: [f32; 2],
        y: [f32; 2],
        lift: f32,
        colour: Rgba,
    ) {
        let q = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| self.at(u[i], y[j], lift));
        quad(mesh, q, colour, self.normal());
    }

    /// A bar from (u, y) `a` to `b`, `t` wide, where it's on the wall: its two sides each
    /// end at the wall's edges, a little short of them (what's off the wall there would
    /// come through the roof).
    fn bar(&self, mesh: &mut FlatMesh, a: Vec2, b: Vec2, t: f32, colour: Rgba) {
        const SHORT_OF: f32 = 0.03;
        let along = (b - a).normalize_or_zero();
        // (Within its width: an end post stands on the very corner.)
        let across = along.perp() * t * 0.48;
        for (p, q) in clip(&self.poly, a, b) {
            if p.distance(q) < 0.15 {
                continue;
            }
            let side = |s: f32| {
                let (lo, hi) = ((p - a).dot(along), (q - a).dot(along));
                (clip(&self.poly, a + across * s, b + across * s).into_iter())
                    .map(|(p, q)| {
                        (
                            (p - a).dot(along).max(lo - t),
                            (q - a).dot(along).min(hi + t),
                        )
                    })
                    .find(|(from, to)| to - from > 0.1)
                    .map(|(from, to)| {
                        let at = |d: f32| a + across * s + along * d;
                        (at(from + SHORT_OF), at(to - SHORT_OF))
                    })
            };
            if let (Some((a0, b0)), Some((a1, b1))) = (side(-1.0), side(1.0)) {
                let q = [a0, b0, b1, a1].map(|p| self.at(p.x, p.y, lift::BEAM));
                quad(mesh, q, colour, self.normal());
            }
        }
    }

    /// The polygon's edges along the roof: each from and to, and the way down off it.
    fn top_edges(&self) -> impl Iterator<Item = (Vec2, Vec2, Vec2)> + '_ {
        let n = self.poly.len();
        let turn: f32 = (0..n)
            .map(|i| self.poly[i].perp_dot(self.poly[(i + 1) % n]))
            .sum();
        (0..n).filter_map(move |i| {
            let (a, b) = (self.poly[i], self.poly[(i + 1) % n]);
            let inwards = (b - a).perp().normalize_or_zero() * turn.signum();
            (a.distance(b) > 0.4 && inwards.y < -0.3).then_some((a, b, inwards))
        })
    }
}

/// The parts of a segment inside a polygon.
fn clip(poly: &[Vec2], a: Vec2, b: Vec2) -> Vec<(Vec2, Vec2)> {
    let n = poly.len();
    let mut cuts = Vec::with_capacity(8);
    cuts.extend([0.0, 1.0]);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (d, e) = (b - a, q - p);
        let across = d.perp_dot(e);
        if across.abs() < 1e-6 {
            continue;
        }
        let t = (p - a).perp_dot(e) / across;
        let s = (p - a).perp_dot(d) / across;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) {
            cuts.push(t);
        }
    }
    cuts.sort_by(f32::total_cmp);
    (cuts.windows(2))
        .filter(|w| w[1] - w[0] > 1e-4 && shaped::inside_ring(poly, a.lerp(b, (w[0] + w[1]) / 2.0)))
        .map(|w| (a.lerp(b, w[0]), a.lerp(b, w[1])))
        .collect()
}

/// Whether a rectangle (`lo` to `hi`) lies in the polygon with `MARGIN` to spare.
pub(super) fn fits(poly: &[Vec2], lo: Vec2, hi: Vec2) -> bool {
    let (lo, hi) = (lo - Vec2::splat(MARGIN), hi + Vec2::splat(MARGIN));
    let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
    corners.iter().all(|&c| shaped::inside_ring(poly, c))
        && !poly
            .iter()
            .any(|p| p.x > lo.x && p.x < hi.x && p.y > lo.y && p.y < hi.y)
}

/// A door, a gate or a garage door: its wall, where along it its middle is, its sill (y),
/// its size.
#[derive(Clone, Copy)]
pub(super) struct Opening {
    pub wall: usize,
    pub along: f32,
    pub sill: f32,
    pub size: Vec2,
}

impl Opening {
    /// Whether something `size` big with its middle `along` and its foot at `sill` comes
    /// nearer to it than `room` (m).
    pub(super) fn near(&self, wall: usize, along: f32, sill: f32, size: Vec2, room: f32) -> bool {
        self.wall == wall
            && (along - self.along).abs() < (self.size.x + size.x) / 2.0 + room
            && sill < self.sill + self.size.y + room
            && self.sill < sill + size.y + room
    }
}

pub(super) struct Window {
    pub place: Opening,
    pub seed: u32,
    /// Its storey (0 the ground's).
    pub storey: u32,
    /// A balcony's or terrace's door: no sill, shutters or flowers.
    pub door: bool,
    /// In the cellar's wall: a sill, nothing else round it, never lit.
    pub cellar: bool,
}

/// A cellar's windows: how wide, how tall (the taller where the slope leaves it `LOW_CELLAR`
/// of wall), how far their heads are under the floor over them and their sills over the ground
/// at least (m).
const CELLAR: Vec2 = Vec2::new(0.9, 0.45);
const TALL_CELLAR: f32 = 1.05;
const LOW_CELLAR: f32 = 1.75;
const UNDER_FLOOR: f32 = 0.4;
const OVER_GROUND: f32 = 0.3;
/// A terrace's door stands no higher over the ground than this (m).
const STEP: f32 = 0.35;

/// What's under the walls of one part of a building.
pub(super) struct Part {
    pub look: Look,
    pub kind: BuildingKind,
    /// The ground floor (y) and a storey's height (m).
    pub floor: f32,
    pub storey: f32,
    /// The walls' feet and the lowest eave (y).
    pub low: f32,
    pub eave: f32,
    /// Its footprint (m²).
    pub area: f32,
    /// Which way its gate faces, if it has one.
    pub way: Option<Vec2>,
    /// A shop, a dealer's, a workshop or a works' hall, with looks of its own.
    pub premises: Option<Premises>,
    /// Which way the shop in its ground floor faces, if it's a home with one.
    pub street: Option<Vec2>,
}

impl Part {
    /// A triangle of one of its walls, framed over the ground floor if it's half-timbered.
    pub(super) fn wall(
        &self,
        mesh: &mut HouseMesh,
        tri: [Vec3; 3],
        places: [Vec4; 3],
        outward: Vec3,
        detailed: bool,
    ) {
        let own = (self.look.wall, self.look.skin);
        match self.framed() {
            None => mesh.surface(tri, places, own.0, own.1, outward),
            Some((from, timber)) => {
                let infill = (Facades::infill(&timber, detailed), Skin::Painted);
                mesh.surface_in_two(tri, places, from, [own, infill], outward);
            }
        }
    }

    /// Where its timber framing starts (y), if it has one.
    pub(super) fn framed(&self) -> Option<(f32, Timber)> {
        (self.look.style.timber).map(|t| (self.floor + self.storey, t))
    }
}

/// A building's walls and what's on them.
pub(super) struct Facades<'a> {
    pub building: &'a Building,
    pub parts: Vec<Part>,
    pub walls: Vec<Wall>,
    pub windows: Vec<Window>,
    pub door: Option<Opening>,
    /// The barns', garages' and halls' (drawn on both levels).
    pub gates: Vec<Opening>,
    /// Each balcony's slab: its sill the slab's top, its size how wide and deep.
    balconies: Vec<Opening>,
    /// The glass blocks up the stairs.
    stairs: Option<Opening>,
    /// The corners with stones: wall, from and to along it, up to (y).
    corners: Vec<(usize, [f32; 2], f32)>,
    /// The shops' glass fronts (`premises.rs`), their and the workshops' side doors.
    pub fronts: Vec<Front>,
    pub side_doors: Vec<Opening>,
    /// A works' hall's office corner and its high windows (`works.rs`).
    pub offices: Vec<Office>,
    pub panes: Vec<Panes>,
}

/// What the walls' surroundings are: the ground, what's built there, the roads.
pub(super) struct Site<'s> {
    pub terrain: &'s Terrain,
    pub built: &'s dyn Fn(Vec2) -> bool,
}

impl<'a> Facades<'a> {
    pub(super) fn new(
        building: &'a Building,
        parts: Vec<Part>,
        walls: Vec<Wall>,
        site: &Site,
    ) -> Self {
        let mut out = Self {
            building,
            parts,
            walls,
            windows: Vec::new(),
            door: None,
            gates: Vec::new(),
            balconies: Vec::new(),
            stairs: None,
            corners: Vec::new(),
            fronts: Vec::new(),
            side_doors: Vec::new(),
            offices: Vec::new(),
            panes: Vec::new(),
        };
        out.place_village_shops(site);
        // (A fire station's bays take the wall to the road: no door there.)
        let fire = out
            .parts
            .iter()
            .any(|p| p.kind == BuildingKind::FireStation);
        if !fire {
            out.place_door(site);
        }
        out.place_fronts(site);
        out.place_office(site);
        out.place_gates(site);
        out.place_side_doors(site);
        out.place_balconies(site);
        out.place_windows(site);
        out.place_panes(site);
        out.place_corners(site);
        out
    }

    pub(super) fn part(&self, wall: &Wall) -> &Part {
        &self.parts[wall.part]
    }

    /// Where along wall `k` the house's own door may be, the best first: in the middle, or
    /// beside a shop's front.
    fn beside_shop(&self, k: usize) -> Vec<f32> {
        let length = self.walls[k].length;
        match self.fronts.iter().find(|f| f.wall == k) {
            None => [0.5, 0.3, 0.7].map(|t| length * t).to_vec(),
            Some(f) => {
                let mut ends = [[0.0, f.u[0]], [f.u[1], length]];
                ends.sort_by(|a, b| (b[1] - b[0]).total_cmp(&(a[1] - a[0])));
                ends.map(|[a, b]| (a + b) / 2.0).to_vec()
            }
        }
    }

    /// The building's door on the footed wall facing the road best (else the longest), in
    /// its middle: a home's, a shop's, a church's or the power's buildings' walls only.
    fn place_door(&mut self, site: &Site) {
        let power = |k| matches!(k, BuildingKind::TransformerTower | BuildingKind::Station);
        let lived = |k| {
            matches!(
                k,
                BuildingKind::House
                    | BuildingKind::Plain
                    | BuildingKind::FireStation
                    | BuildingKind::Church
            )
        };
        let score = |w: &Wall| match self.building.front {
            Some(front) => w.out.dot(front) * 100.0 + w.length.min(20.0),
            None => w.length,
        };
        let mut walls: Vec<(usize, &Wall)> = (self.walls.iter().enumerate())
            .filter(|(_, w)| {
                let part = self.part(w);
                w.footed
                    && w.length >= 2.5
                    && part.premises.is_none()
                    && (power(part.kind) || (lived(part.kind) && part.area >= 12.0))
            })
            .collect();
        // (The best last.)
        walls.sort_by(|a, b| score(a.1).total_cmp(&score(b.1)));
        let Some(&(best, _)) = walls.last() else {
            return;
        };
        let size = |wall: &Wall| match self.part(wall).kind {
            BuildingKind::Church => Vec2::new(1.8, 3.2),
            BuildingKind::TransformerTower => Vec2::new(1.0, 2.0),
            BuildingKind::Station => Vec2::new((wall.length - 0.8).clamp(0.9, 1.8), 2.0),
            _ => self.part(wall).look.style.door_size,
        };
        let middle = self.walls[best].length / 2.0;
        // A house with a shop: beside that on the same wall where there's room, else in
        // another wall.
        let clear = |&(k, w): &(usize, &Wall)| {
            self.beside_shop(k).into_iter().find_map(|along| {
                let door = self.opening(site, k, along, size(w))?;
                let taken = self.on_front(k, along, door.sill, door.size, 0.15);
                (!taken).then_some((k, along))
            })
        };
        let (k, along) = if self.fronts.is_empty() {
            (best, middle)
        } else {
            let Some(found) = walls.iter().rev().find_map(clear) else {
                return;
            };
            found
        };
        let wall = &self.walls[k];
        let size = size(wall);
        let part = self.part(wall);
        // The stairs' strip of glass blocks from over it to under the eave.
        let head = part.floor + part.storey + 0.5;
        let strip = Opening {
            wall: k,
            along,
            sill: head,
            size: Vec2::new(1.1, (part.eave - head - 0.7).min(2.0 * part.storey)),
        };
        let stairs = part.look.style.stairs;
        self.door = self.opening(site, k, along, size);
        let wall = &self.walls[k];
        if stairs && self.door.is_some() && strip.size.y > 1.2 {
            let half = Vec2::new(strip.size.x / 2.0, 0.0);
            let lo = Vec2::new(along, head) - half;
            let hi = Vec2::new(along, head + strip.size.y) + half;
            self.stairs = fits(&wall.poly, lo, hi).then_some(strip);
        }
    }

    /// An opening of `size` in wall `wall` with its middle `along` it, if it fits and
    /// nothing stands before it.
    pub(super) fn opening(
        &self,
        site: &Site,
        wall: usize,
        along: f32,
        size: Vec2,
    ) -> Option<Opening> {
        let w = &self.walls[wall];
        let half = size.x / 2.0;
        let blocked = [-0.9, 0.0, 0.9]
            .iter()
            .any(|t| (site.built)(w.start + w.along * (along + t * half) + w.out * 0.4));
        let c = w.start + w.along * along;
        let sill = (site.terrain.sample(c.x, c.y).0).max(self.part(w).low + 0.3);
        let fits = fits(
            &w.poly,
            Vec2::new(along - half, sill + MARGIN),
            Vec2::new(along + half, sill + size.y),
        );
        (fits && !blocked).then_some(Opening {
            wall,
            along,
            sill,
            size,
        })
    }

    /// The barns', garages' and halls' gates: on each such part's wall that faces the way
    /// the map says (its yard, the drive: `ShapePart::way`), as many as fit, a barn's lower
    /// or beside the middle where it has to; none where it says none.
    fn place_gates(&mut self, site: &Site) {
        for p in 0..self.parts.len() {
            let (Some(way), kind) = (self.parts[p].way, self.parts[p].kind) else {
                continue;
            };
            let mut walls: Vec<usize> = (0..self.walls.len())
                .filter(|&k| {
                    let w = &self.walls[k];
                    w.part == p && w.footed && w.out.dot(way) > 0.8
                })
                .collect();
            let premises = self.parts[p].premises.map(|p| p.kind);
            let works = premises == Some(PremisesKind::Works);
            walls.sort_by(|&a, &b| self.walls[b].length.total_cmp(&self.walls[a].length));
            for k in walls {
                let w = &self.walls[k];
                // How tall the wall is over its foot, at its middle.
                let c = w.start + w.along * w.length / 2.0;
                let ground = site.terrain.sample(c.x, c.y).0;
                let top = (spans(&w.poly, w.length / 2.0, true).last()).map_or(ground, |s| s.1);
                let room = top - ground - MARGIN - 0.05;
                // (A hall's beside its office.)
                let [from, to] = self.beside_office(k);
                let length = to - from;
                let mut wanted = if works {
                    works::gates(length, room, roll(self.building, 57))
                } else {
                    gates(kind, premises, length, room)
                };
                wanted.iter_mut().for_each(|g| g.0 += from);
                let mut found: Vec<Opening> = (wanted.iter())
                    .filter_map(|&(along, size)| self.opening(site, k, along, size))
                    .collect();
                if let (true, Some(&(_, size))) = (found.is_empty(), wanted.first()) {
                    // Beside the middle, or a smaller one.
                    let tries = [
                        (0.5, 0.8),
                        (0.3, 1.0),
                        (0.7, 1.0),
                        (0.25, 0.75),
                        (0.75, 0.75),
                    ];
                    found.extend(tries.iter().find_map(|&(t, by)| {
                        let size = Vec2::new((size.x * by).max(2.0), (size.y * by).max(2.0));
                        self.opening(site, k, from + length * t, size)
                    }));
                }
                found.retain(|g| !self.on_front(k, g.along, g.sill, g.size, 0.3));
                let half = |g: &Opening| g.size.x / 2.0 + if works { 0.25 } else { 0.0 };
                found.retain(|g| g.along - half(g) >= from && g.along + half(g) <= to);
                if !found.is_empty() {
                    self.gates.extend(found);
                    break;
                }
            }
        }
    }

    /// A home's balconies, one over the other from the first floor up, and the terrace's
    /// door under them: on the wall of its biggest part towards the sun and the garden, not
    /// facing the road, free before it (flats: a stack every few windows).
    fn place_balconies(&mut self, site: &Site) {
        let home = |p: &Part| p.kind == BuildingKind::House && p.look.style.balcony.is_some();
        let Some(p) = (0..self.parts.len())
            .filter(|&p| home(&self.parts[p]))
            .max_by(|&a, &b| self.parts[a].area.total_cmp(&self.parts[b].area))
        else {
            return;
        };
        let part = &self.parts[p];
        let Some(railing) = part.look.style.balcony else {
            return;
        };
        let block = part.look.style.age == Some(Age::Block);
        let floors: Vec<f32> = (1..8)
            .map(|s| part.floor + s as f32 * part.storey)
            .take(if block { 8 } else { 1 })
            .collect();
        const DOOR: Vec2 = Vec2::new(1.7, 2.1);
        let away = |w: &Wall| self.building.front.map_or(0.0, |f| w.out.dot(f));
        // Room for a slab `half` either way of `u`: the door in the wall, nothing built and
        // no road before and under it.
        let free = |w: &Wall, u: f32, half: f32, y: f32| {
            let door = Vec2::new(DOOR.x / 2.0, 0.0);
            fits(
                &w.poly,
                Vec2::new(u, y + 0.1) - door,
                Vec2::new(u, y + 0.1 + DOOR.y) + door,
            ) && [-1.0, 0.0, 1.0].iter().all(|t| {
                [0.4, 1.0, 1.7].iter().all(|out| {
                    let q = w.start + w.along * (u + t * half) + w.out * railing.depth * out;
                    !(site.built)(q) && !site.terrain.on_road_for_cars(q)
                })
            })
        };
        let score = |w: &Wall| w.out.y - 0.7 * away(w) + 0.04 * w.length.min(12.0);
        let mut walls: Vec<(usize, &Wall)> = (self.walls.iter().enumerate())
            .filter(|(_, w)| w.part == p && w.length >= 4.0 && away(w) < 0.5 && w.footed)
            // (Nor over its shop.)
            .filter(|(k, _)| self.fronts.iter().all(|f| f.wall != *k))
            .filter(|(_, w)| {
                let half = (railing.width / 2.0).min(w.length / 2.0 - 0.4);
                block || free(w, w.length / 2.0, half, floors[0])
            })
            .collect();
        // (A block's stepped back: a stack on every wall of its good side.)
        walls.sort_by(|(_, a), (_, b)| score(b).total_cmp(&score(a)));
        let good = walls.iter().filter(|(_, w)| score(w) > 0.7).count();
        walls.truncate(if block { good.max(1) } else { 1 });
        let id = self.building.id as u32;
        let (mut slabs, mut doors) = (Vec::new(), Vec::new());
        for (k, wall) in walls {
            let width = railing.width.min(wall.length - 0.8);
            let stacks = if block {
                (wall.length / 7.5).round().max(1.0) as usize
            } else {
                1
            };
            for i in 0..stacks {
                let along = wall.length * (i as f32 + 0.5) / stacks as f32;
                for (s, &y) in floors.iter().enumerate() {
                    if !free(wall, along, width / 2.0, y) {
                        break;
                    }
                    let place = |sill: f32, size: Vec2| Opening {
                        wall: k,
                        along,
                        sill,
                        size,
                    };
                    slabs.push(place(y, Vec2::new(width, railing.depth)));
                    let door = |sill: f32, size: Vec2, storey: u32| Window {
                        place: place(sill, size),
                        seed: seed(id, k, 20 + storey, i as u32),
                        storey,
                        door: true,
                        cellar: false,
                    };
                    if s == 0 {
                        // The terrace's door, or the ground floor's window under it.
                        let wide = Vec2::new(2.5, 2.05);
                        let sill = part.floor + 0.05;
                        let u = Vec2::new(along, sill);
                        let half = Vec2::new(wide.x / 2.0, 0.0);
                        let c = wall.start + wall.along * along;
                        let level = site.terrain.sample(c.x, c.y).0 > sill - STEP;
                        if level && fits(&wall.poly, u - half, u + half + Vec2::Y * wide.y) {
                            doors.push(door(sill, wide, 0));
                        }
                    }
                    doors.push(door(y + 0.1, DOOR, s as u32 + 1));
                }
            }
        }
        self.balconies = slabs;
        self.windows.extend(doors);
    }

    /// Windows in rows per storey along every wall where they fit (gables up under the
    /// roof), the doors' and balconies' places left free; churches one row, barns one of
    /// small ones or none, garages, sheds, halls and the power's buildings none.
    fn place_windows(&mut self, site: &Site) {
        let id = self.building.id as u32;
        let mut found: Vec<Window> = Vec::new();
        for (k, wall) in self.walls.iter().enumerate() {
            let part = self.part(wall);
            let kind = part.kind;
            let bare = match kind {
                _ if part.premises.is_some() => !premises::windowed(part, wall),
                BuildingKind::House
                | BuildingKind::Church
                | BuildingKind::Plain
                | BuildingKind::FireStation => false,
                BuildingKind::Barn => roll(self.building, 26 + 64 * wall.part as u32) < BARE_BARNS,
                _ => true,
            };
            if bare || part.area < SHED_AREA {
                continue;
            }
            let style = &part.look.style;
            let (floor, storey) = (part.floor, part.storey);
            let top = wall.poly.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            // (Each row's floor.)
            let rows: Vec<f32> = match kind {
                // (A dealer's over its showroom.)
                _ if let Some(shop) = part.premises => {
                    let first = usize::from(shop.kind == PremisesKind::CarDealer);
                    (first..first + 1)
                        .map(|s| floor + s as f32 * storey.max(4.2))
                        .filter(|&y| y + style.sill + style.window.y + 0.5 < part.eave)
                        .collect()
                }
                BuildingKind::Church | BuildingKind::Barn => vec![floor],
                _ => (0..40)
                    .map(|s| floor + s as f32 * storey)
                    .take_while(|&y| y + style.attic.y < top)
                    .collect(),
            };
            for (s, &row) in rows.iter().enumerate() {
                let attic = row > part.eave - 0.6 * storey;
                let usual = if attic { style.attic } else { style.window };
                let sill = row
                    + match kind {
                        BuildingKind::Church => 2.5,
                        BuildingKind::Barn => STOREY * 1.4,
                        _ => style.sill.min(storey - usual.y - 0.4).max(0.3),
                    };
                let spacing = if attic {
                    style.spacing * 0.85
                } else {
                    style.spacing
                };
                // Where the wall is whole over the row (a gable narrows it), windows spread
                // evenly (`spacing` apart, one at least where there's room).
                let (y0, y1) = (sill - 0.1 - MARGIN, sill + usual.y + 0.1 + MARGIN);
                let mut room: Vec<(f32, f32)> = Vec::new();
                for a in spans(&wall.poly, y0 + 1e-3, false) {
                    for b in spans(&wall.poly, y1 - 1e-3, false) {
                        let (u0, u1) = (a.0.max(b.0) + MARGIN, a.1.min(b.1) - MARGIN);
                        if u1 - u0 >= usual.x + 0.2 {
                            room.push((u0, u1));
                        }
                    }
                }
                let places: Vec<f32> = (room.iter())
                    .flat_map(|&(u0, u1)| {
                        let count = ((u1 - u0 + 0.2) / spacing).floor().max(1.0) as u32;
                        (0..count).map(move |i| u0 + (u1 - u0) * (i as f32 + 0.5) / count as f32)
                    })
                    .collect();
                for (i, &along) in places.iter().enumerate() {
                    let i = i as u32;
                    // Every so many columns down to the floor, the same up all storeys.
                    let (every, tall) = style.tall;
                    let deep = tall.y.min(storey - 0.5);
                    let column = every > 0
                        && !attic
                        && deep > usual.y + 0.3
                        && (i + k as u32 + id % 7).is_multiple_of(every);
                    let (sill, size) = if column {
                        (row + 0.12, Vec2::new(tall.x, deep))
                    } else {
                        (sill, usual)
                    };
                    let taken = |o: &Opening| o.near(k, along, sill, size, 0.3);
                    if (self.door.iter().chain(&self.gates))
                        .chain(self.stairs.iter().chain(&self.side_doors))
                        .any(taken)
                        || self.windows.iter().any(|w| taken(&w.place))
                        || self.on_front(k, along, sill, size, 0.3)
                    {
                        continue;
                    }
                    let lo = Vec2::new(along - size.x / 2.0, sill - 0.1);
                    let hi = Vec2::new(along + size.x / 2.0, sill + size.y + 0.1);
                    // (Not in the ground of a slope.)
                    let c = wall.start + wall.along * along;
                    let buried = s == 0 && site.terrain.sample(c.x, c.y).0 > sill - 0.05;
                    if buried || !fits(&wall.poly, lo, hi) || (site.built)(c + wall.out * 0.4) {
                        continue;
                    }
                    found.push(Window {
                        place: Opening {
                            wall: k,
                            along,
                            sill,
                            size,
                        },
                        seed: seed(id, k, s as u32, i),
                        storey: s as u32,
                        door: false,
                        cellar: false,
                    });
                }
            }
            let cellar = matches!(kind, BuildingKind::House | BuildingKind::Plain);
            if cellar && part.premises.is_none() {
                self.place_cellar_windows(site, k, &mut found);
            }
        }
        self.windows.extend(found);
    }

    /// The windows of the cellar's wall `k` where the slope leaves room for them under the
    /// ground floor, in the columns of the ground floor's.
    fn place_cellar_windows(&self, site: &Site, k: usize, found: &mut Vec<Window>) {
        let wall = &self.walls[k];
        let part = self.part(wall);
        let id = self.building.id as u32;
        for down in 0..3 {
            let head = part.floor - UNDER_FLOOR - down as f32 * STOREY;
            for (u0, u1) in spans(&wall.poly, head, false) {
                let room = u1 - u0 - 2.0 * MARGIN;
                if room < CELLAR.x + 0.2 {
                    continue;
                }
                let count = ((room + 0.2) / part.look.style.spacing).floor().max(1.0) as u32;
                for i in 0..count {
                    let along = u0 + MARGIN + room * (i as f32 + 0.5) / count as f32;
                    let half = CELLAR.x / 2.0;
                    let ground = [-half, 0.0, half]
                        .map(|t| wall.start + wall.along * (along + t))
                        .map(|p| site.terrain.sample(p.x, p.y).0)
                        .into_iter()
                        .fold(f32::MIN, f32::max);
                    let tall = match head - ground {
                        h if h < CELLAR.y + OVER_GROUND => continue,
                        h if h < LOW_CELLAR => CELLAR.y,
                        _ => TALL_CELLAR,
                    };
                    let size = Vec2::new(CELLAR.x, tall);
                    let sill = head - tall;
                    let taken = |o: &Opening| o.near(k, along, sill, size, 0.2);
                    let c = wall.start + wall.along * along;
                    let grown = Vec2::new(half, 0.1);
                    if (self.door.iter().chain(&self.gates)).any(taken)
                        || (self.windows.iter().chain(&*found)).any(|w| taken(&w.place))
                        || self.on_front(k, along, sill, size, 0.2)
                        || !fits(
                            &wall.poly,
                            Vec2::new(along, sill) - grown,
                            Vec2::new(along, head) + grown,
                        )
                        || (site.built)(c + wall.out * 0.4)
                    {
                        continue;
                    }
                    found.push(Window {
                        place: Opening {
                            wall: k,
                            along,
                            sill,
                            size,
                        },
                        seed: seed(id, k, 40 + down, i),
                        storey: 0,
                        door: false,
                        cellar: true,
                    });
                }
            }
        }
    }

    /// Where the walls' ends are corners of the house standing free, for the stones there.
    fn place_corners(&mut self, site: &Site) {
        const WIDE: f32 = 0.34;
        let mut found = Vec::new();
        for (k, w) in self.walls.iter().enumerate() {
            if self.part(w).look.style.quoins.is_none() || !w.footed || w.length < 3.0 {
                continue;
            }
            for (u, away) in [(0.0, -1.0), (w.length, 1.0)] {
                let end = w.start + w.along * u;
                let beyond = |out: f32| (site.built)(end + w.along * away * 0.35 + w.out * out);
                if beyond(0.35) || beyond(-0.35) {
                    continue;
                }
                let inner = u - away * WIDE;
                let up = |u: f32| spans(&w.poly, u, true).last().map(|s| s.1);
                if let Some(top) = up(u - away * 0.05) {
                    let top = up(inner).map_or(top, |t| t.min(top));
                    found.push((k, [u.min(inner), u.max(inner)], top));
                }
            }
        }
        self.corners = found;
    }

    /// The glass of every window, some lit at night (by a hash, the same every time).
    pub(super) fn glass(&self, glass: &mut FlatMesh, lit: &mut FlatMesh) {
        for w in &self.windows {
            let wall = &self.walls[w.place.wall];
            let part = self.part(wall);
            let on = match part.premises.map(|p| p.kind) {
                Some(PremisesKind::Works) => self.office_lit(w.seed),
                _ => (w.seed >> 7) % 100 < LIT && part.kind != BuildingKind::Barn,
            };
            let target = if on && !w.cellar {
                &mut *lit
            } else {
                &mut *glass
            };
            let (u, y) = sides(&w.place);
            wall.rect(target, u, y, PROUD, GLASS);
        }
        self.fronts_glass(glass, lit);
        self.works_glass(glass, lit);
        self.fire_station(glass);
    }

    /// What's written over a fire station's doors, the widest wall of them, where the wall
    /// has room.
    fn fire_station(&self, mesh: &mut FlatMesh) {
        let Some(first) = (self.gates.iter())
            .find(|g| self.part(&self.walls[g.wall]).kind == BuildingKind::FireStation)
        else {
            return;
        };
        let wall = &self.walls[first.wall];
        let over = (self.gates.iter().filter(|g| g.wall == first.wall))
            .map(|g| g.sill + g.size.y)
            .fold(f32::MIN, f32::max);
        const TEXT: &str = "FEUERWEHR";
        const SIZE: f32 = 0.42;
        let half = Vec2::new(letters::width(TEXT) * SIZE / 2.0, SIZE / 2.0);
        let middle = Vec2::new(wall.length / 2.0, over + 0.22 + half.y);
        if !fits(&wall.poly, middle - half, middle + half) {
            return;
        }
        // (Read from outside, whichever way the wall runs.)
        let out = Vec3::new(wall.out.x, 0.0, wall.out.y);
        let face = Face {
            middle: wall.at(middle.x, middle.y, PROUD),
            right: Vec3::Y.cross(out),
            out,
        };
        letters::text(mesh, &face, TEXT, Vec2::ZERO, SIZE, 100.0, 45.0, |_| {
            style::FIRE_RED
        });
    }

    /// That no shop has a house door, a balcony, a strip of glass blocks or a cellar's window.
    #[cfg(test)]
    pub(super) fn no_homes_on_shops(&self, id: u64) {
        let shop = |o: &Opening| self.part(&self.walls[o.wall]).premises.is_some();
        let homely = (self.door.iter().chain(&self.stairs).chain(&self.balconies)).any(shop)
            || self
                .windows
                .iter()
                .any(|w| (w.cellar || w.door) && shop(&w.place));
        assert!(!homely, "{id}: a home's door or windows on a shop");
    }

    /// What both levels have on the walls (`detailed`: this is the detailed one's).
    pub(super) fn shell(&self, mesh: &mut HouseMesh, detailed: bool) {
        for g in &self.gates {
            let wall = &self.walls[g.wall];
            let (u, y) = sides(g);
            wall.rect(mesh, u, y, PROUD, self.part(wall).look.gate);
        }
        if let Some(d) = &self.door {
            let wall = &self.walls[d.wall];
            let part = self.part(wall);
            if let Some(accent) = part.look.style.accent {
                // From the ground up to the eave, a little wider than the door, short of the
                // windows beside it.
                let beside = (self.windows.iter())
                    .filter(|w| w.place.wall == d.wall)
                    .map(|w| ((w.place.along - d.along).abs(), w.place.size.x / 2.0))
                    .filter(|(off, half)| off > half)
                    .map(|(off, half)| off - half - 0.14)
                    .chain(
                        (self.fronts.iter().filter(|f| f.wall == d.wall))
                            .map(|f| (f.u[0] - d.along).max(d.along - f.u[1]) - 0.2),
                    )
                    .fold(1.25, f32::min);
                let half = beside.min(wall.length / 2.0 - 0.3);
                let top = [-half, half]
                    .map(|u| (spans(&wall.poly, d.along + u, true).last()).map_or(d.sill, |s| s.1));
                let top = top[0].min(top[1]).min(part.eave) - 0.06;
                if top > d.sill + d.size.y + 0.3 {
                    let u = [d.along - half, d.along + half];
                    wall.rect(mesh, u, [part.low, top], lift::BAY, accent);
                }
            }
        }
        if let Some(s) = &self.stairs {
            let wall = &self.walls[s.wall];
            let (u, y) = sides(s);
            wall.rect(mesh, u, y, lift::FRAME, GLASS_BLOCKS);
        }
        for b in &self.balconies {
            let wall = &self.walls[b.wall];
            if let Some(railing) = self.part(wall).look.style.balcony {
                balcony(mesh, wall, b, &railing, detailed);
            }
        }
        self.works_shell(mesh);
        self.fronts_shell(mesh);
        self.framing(mesh, detailed);
    }

    /// What the detailed level adds.
    pub(super) fn details(&self, mesh: &mut FlatMesh) {
        for w in &self.windows {
            self.window(mesh, w);
        }
        for g in &self.gates {
            let wall = &self.walls[g.wall];
            let c = wall.start + wall.along * g.along;
            let part = self.part(wall);
            gate_lines(
                mesh,
                (part.kind, part.premises),
                c,
                wall.along,
                wall.out,
                g.sill,
                g.size,
                part.look.gate,
            );
        }
        self.works_details(mesh);
        self.fronts_details(mesh);
        if let Some(d) = &self.door {
            self.draw_door(mesh, d);
        }
        if let Some(s) = &self.stairs {
            // Its concrete frame, and lines between the blocks.
            let wall = &self.walls[s.wall];
            let (u, y) = sides(s);
            let line = [0.30, 0.32, 0.32, 1.0];
            for t in [1.0 / 3.0, 2.0 / 3.0] {
                let m = u[0] + (u[1] - u[0]) * t;
                wall.rect(mesh, [m - 0.02, m + 0.02], y, PROUD, line);
            }
            let rows = (s.size.y / 0.45).round().max(1.0) as usize;
            for k in 1..rows {
                let m = y[0] + s.size.y * k as f32 / rows as f32;
                wall.rect(mesh, u, [m - 0.02, m + 0.02], PROUD, line);
            }
            let [u, y] = grown(u, y, 0.09);
            wall.rect(mesh, u, y, lift::SURROUND, [0.55, 0.54, 0.51, 1.0]);
        }
        for &(k, u, top) in &self.corners {
            let wall = &self.walls[k];
            let part = self.part(wall);
            if let Some(stone) = part.look.style.quoins {
                wall.rect(mesh, u, [part.low, top - 0.02], lift::BEAM, stone);
            }
        }
    }

    /// A window's frame, surround, sill and what hangs beside, over and under it.
    fn window(&self, mesh: &mut FlatMesh, w: &Window) {
        let wall = &self.walls[w.place.wall];
        let part = self.part(wall);
        let style = &part.look.style;
        let (u, y) = sides(&w.place);
        let [fu, fy] = grown(u, y, 0.07);
        wall.rect(mesh, fu, fy, lift::FRAME, style.frame);
        let framed = part.framed().is_some_and(|(from, _)| w.place.sill > from);
        if let Some((stone, wide)) = style.surround.filter(|_| !w.door && !w.cellar) {
            let [u, y] = grown(u, y, wide + 0.07);
            wall.rect(mesh, u, y, lift::SURROUND, stone);
        }
        // Its sashes: a bar down the middle (none in a narrow one, two in a wide one), one across near the top.
        let bar = 0.035;
        let sashes = if w.place.size.x > 2.0 { 3 } else { 2 };
        let cross = style.cross && !w.door && !w.cellar;
        if cross || w.place.size.x > 0.96 {
            for k in 1..sashes {
                let m = u[0] + w.place.size.x * k as f32 / sashes as f32;
                wall.rect(mesh, [m - bar, m + bar], y, lift::OVER, style.frame);
            }
        }
        if cross && w.place.size.y > 1.0 {
            let m = y[0] + w.place.size.y * 0.68;
            wall.rect(mesh, u, [m - bar, m + bar], lift::OVER, style.frame);
        }
        if w.door || part.kind == BuildingKind::Barn {
            return;
        }
        // The sill: its top and front.
        let deep = 0.13;
        let (s0, s1) = (fu[0] - 0.05, fu[1] + 0.05);
        let (y0, y1) = (fy[0] - 0.06, fy[0]);
        wall.rect(mesh, [s0, s1], [y0, y1], deep, style.sill_stone);
        let top = [(s0, 0.0), (s1, 0.0), (s1, deep), (s0, deep)].map(|(u, l)| wall.at(u, y1, l));
        quad(mesh, top, style.sill_stone, Vec3::Y);
        if w.cellar {
            return;
        }
        if let Some(colour) = style.boxes {
            let y = [fy[1], fy[1] + 0.2];
            wall.rect(mesh, fu, y, lift::SHUTTER, colour);
        }
        if let Some(colour) = style.shutters.filter(|_| w.place.size.x < 1.2 && !framed) {
            let wide = w.place.size.x * 0.52;
            for s in [
                [fu[0] - 0.02 - wide, fu[0] - 0.02],
                [fu[1] + 0.02, fu[1] + 0.02 + wide],
            ] {
                // (Only where it stays on the wall.)
                let on = |u: f32| {
                    (spans(&wall.poly, u, true).iter()).any(|a| a.0 < y[0] && a.1 > y[1] + 0.05)
                };
                if on(s[0] - 0.05) && on(s[1] + 0.05) {
                    wall.rect(mesh, s, y, lift::SHUTTER, colour);
                }
            }
        }
        if let Some(colour) = style
            .flowers
            .filter(|_| w.storey <= 1 && !w.seed.is_multiple_of(3))
        {
            let c = wall.start + wall.along * w.place.along + wall.out * deep;
            let half = w.place.size.x / 2.0;
            let (along, out) = (wall.along, wall.out);
            trough(mesh, c, along, out, y1 - 0.1, half, [0.2, 0.17], BOX);
            trough(
                mesh,
                c,
                along,
                out,
                y1 + 0.07,
                half - 0.04,
                [0.18, 0.14],
                colour,
            );
        }
    }

    /// The door: its leaf in its frame, its surround, a step before it, a slab over it.
    fn draw_door(&self, mesh: &mut FlatMesh, d: &Opening) {
        let wall = &self.walls[d.wall];
        let part = self.part(wall);
        let style = &part.look.style;
        let home = part.kind == BuildingKind::House;
        let colour = match part.kind {
            BuildingKind::Church => DOORS[0],
            BuildingKind::TransformerTower | BuildingKind::Station => STEEL_DOOR,
            _ => style.door,
        };
        let (u, y) = sides(d);
        wall.rect(mesh, u, y, PROUD, colour);
        let rim = if home { style.frame } else { BEAM };
        let grown = |by: f32| ([u[0] - by, u[1] + by], [y[0], y[1] + by]);
        let (fu, fy) = grown(0.08);
        wall.rect(mesh, fu, fy, lift::FRAME, rim);
        if let Some((stone, wide)) = style.surround {
            let (u, y) = grown(wide + 0.1);
            wall.rect(mesh, u, y, lift::SURROUND, stone);
        }
        let dark = shade(colour, 0.55);
        let mid = d.along;
        match style.age {
            Some(Age::Old | Age::Timbered) => {
                // Two leaves under a light.
                wall.rect(mesh, [mid - 0.02, mid + 0.02], y, lift::OVER, dark);
                let top = [y[1] - 0.38, y[1] - 0.06];
                wall.rect(mesh, [u[0] + 0.06, u[1] - 0.06], top, lift::OVER, GLASS);
            }
            Some(_) => {
                // A strip of glass beside its handle.
                let glass = [y[0] + 0.35, y[1] - 0.2];
                wall.rect(mesh, [mid + 0.12, mid + 0.34], glass, lift::OVER, GLASS);
            }
            None => wall.rect(mesh, [mid - 0.02, mid + 0.02], y, lift::OVER, dark),
        }
        if !home {
            return;
        }
        let c = wall.start + wall.along * mid;
        let half = d.size.x / 2.0 + 0.2;
        slab(
            mesh,
            c,
            wall.along,
            wall.out,
            d.sill - 0.2,
            half,
            0.5,
            0.2,
            SILL_STONE,
        );
        if let Some(colour) = style.canopy {
            let y = y[1] + 0.22;
            let half = half + 0.15;
            slab(mesh, c, wall.along, wall.out, y, half, 0.95, 0.1, colour);
            let under = [(-half, 0.0), (half, 0.0), (half, 0.95), (-half, 0.95)]
                .map(|(u, l)| wall.at(mid + u, y, l));
            quad(mesh, under, colour, Vec3::NEG_Y);
        }
    }

    /// Timber framing over the ground floor, on the wall: a sill beam and a plate at each
    /// floor, beams along the roof's edges, posts at the ends and beside each window and
    /// between where there's much wall, rails at the windows' sills and heads, braces at
    /// the ends, and in some crosses under the windows. All follow the storeys and end at
    /// the wall's edges. The simple level's: the floors', the roof's and the ends' only.
    fn framing(&self, mesh: &mut FlatMesh, detailed: bool) {
        const T: f32 = BEAM_WIDTH;
        for (k, wall) in self.walls.iter().enumerate() {
            let part = self.part(wall);
            let Some((from, timber)) = part.framed() else {
                continue;
            };
            let colour = timber.beam;
            let top = wall.poly.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            if top < from + 0.6 {
                continue;
            }
            for (a, b, down) in wall.top_edges() {
                let off = down * T * 0.5;
                // (Over the framed storeys only.)
                if a.y.max(b.y) > from + 0.3 {
                    // (A little under the roof, or it comes through it.)
                    let q = [
                        a + down * 0.03,
                        b + down * 0.03,
                        b + off * 2.0,
                        a + off * 2.0,
                    ];
                    if q.iter().all(|p| p.y > from - 0.3) {
                        quad(
                            mesh,
                            q.map(|p| wall.at(p.x, p.y, lift::BEAM)),
                            colour,
                            wall.normal(),
                        );
                    }
                }
            }
            let bands: Vec<f32> = (0..20)
                .map(|s| from + s as f32 * part.storey)
                .take_while(|y| *y < top - 0.7)
                .collect();
            for (s, &y0) in bands.iter().enumerate() {
                let y1 = y0 + part.storey;
                // The floor's beams, wide as two.
                for (u0, u1) in spans(&wall.poly, y0, false) {
                    wall.bar(mesh, Vec2::new(u0, y0), Vec2::new(u1, y0), 1.7 * T, colour);
                }
                let ends = [T / 2.0, wall.length - T / 2.0];
                let post = |mesh: &mut FlatMesh, u: f32, a: f32, b: f32| {
                    wall.bar(mesh, Vec2::new(u, a), Vec2::new(u, b), T, colour);
                };
                if !detailed {
                    for u in ends {
                        post(mesh, u, y0, y1);
                    }
                    continue;
                }
                // The windows of this storey on this wall, left to right.
                let mut windows: Vec<&Opening> = (self.windows.iter())
                    .map(|w| &w.place)
                    .filter(|w| w.wall == k && w.sill > y0 && w.sill < y1)
                    .collect();
                windows.sort_by(|a, b| a.along.total_cmp(&b.along));
                // Where the framing is: the row's stretch halfway up.
                let mid = windows
                    .first()
                    .map_or(y0 + 0.42 * part.storey, |w| w.sill + 0.5 * w.size.y);
                let Some((lo, hi)) = spans(&wall.poly, mid.min(top - 0.3), false)
                    .into_iter()
                    .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
                else {
                    continue;
                };
                let mut posts: Vec<f32> = vec![lo + T / 2.0];
                for w in &windows {
                    let half = w.size.x / 2.0 + 0.07 + T / 2.0;
                    posts.extend([w.along - half, w.along + half]);
                }
                posts.push(hi - T / 2.0);
                posts.retain(|u| (lo..=hi).contains(u));
                posts.dedup_by(|a, b| (*a - *b).abs() < T);
                // Between them, but not across a window.
                let mut all = Vec::with_capacity(2 * posts.len());
                for pair in posts.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    all.push(a);
                    let window =
                        (windows.iter()).any(|w| (w.along - (a + b) / 2.0).abs() < w.size.x / 2.0);
                    let n = ((b - a) / BAY).ceil() as usize;
                    if !window {
                        all.extend((1..n).map(|i| a + (b - a) * i as f32 / n as f32));
                    }
                }
                all.extend(posts.last());
                for &u in &all {
                    post(mesh, u, y0, y1);
                }
                // The rails: under and over the windows, else one in the middle.
                let rails = match windows.first() {
                    Some(w) => vec![w.sill - 0.07 - T / 2.0, w.sill + w.size.y + 0.07 + T / 2.0],
                    None => vec![mid],
                };
                for &y in &rails {
                    for (u0, u1) in spans(&wall.poly, y, false) {
                        wall.bar(mesh, Vec2::new(u0, y), Vec2::new(u1, y), T * 0.85, colour);
                    }
                }
                // Braces in the outermost bays, leaning to the corners.
                let whole = |u: f32| shaped::inside_ring(&wall.poly, Vec2::new(u, y1 - 0.25));
                for (a, b) in [
                    (all.first(), all.get(1)),
                    (
                        all.last(),
                        all.len().checked_sub(2).and_then(|i| all.get(i)),
                    ),
                ] {
                    if let (Some(&a), Some(&b)) = (a, b)
                        && (b - a).abs() > 0.5
                        && whole(a)
                    {
                        let b = a + (b - a).clamp(-1.2, 1.2);
                        wall.bar(
                            mesh,
                            Vec2::new(b, y0),
                            Vec2::new(a, y1 - 0.35),
                            T * 0.85,
                            colour,
                        );
                    }
                }
                if timber.crosses && s == 0 {
                    for w in &windows {
                        let (half, y1) = (w.size.x / 2.0, w.sill - 0.1);
                        for e in [-half, half] {
                            wall.bar(
                                mesh,
                                Vec2::new(w.along - e, y0),
                                Vec2::new(w.along + e, y1),
                                T * 0.7,
                                colour,
                            );
                        }
                    }
                }
            }
        }
    }

    /// The infill's colour over the ground floor: far off (`detailed` false) darkened by
    /// the timbers it doesn't draw.
    pub(super) fn infill(timber: &Timber, detailed: bool) -> Rgba {
        if detailed {
            return timber.infill;
        }
        std::array::from_fn(|k| timber.infill[k] + (timber.beam[k] - timber.infill[k]) * FRAMED)
    }
}

const GLASS_BLOCKS: Rgba = [0.42, 0.47, 0.47, 1.0];

/// A window's own number.
pub(super) fn seed(id: u32, wall: usize, storey: u32, i: u32) -> u32 {
    id.wrapping_mul(2_654_435_761)
        .wrapping_add(wall as u32 * 97 + storey * 31 + i)
        .wrapping_mul(2_246_822_519)
}

/// An opening's sides along its wall and up.
pub(super) fn sides(o: &Opening) -> ([f32; 2], [f32; 2]) {
    let half = o.size.x / 2.0;
    (
        [o.along - half, o.along + half],
        [o.sill, o.sill + o.size.y],
    )
}

fn grown(u: [f32; 2], y: [f32; 2], by: f32) -> [[f32; 2]; 2] {
    [[u[0] - by, u[1] + by], [y[0] - by, y[1] + by]]
}

/// A box hung on a wall, seen from before and above: `half` along it, `size` out and up.
#[allow(clippy::too_many_arguments)]
fn trough(
    mesh: &mut FlatMesh,
    c: Vec2,
    along: Vec2,
    out: Vec2,
    y: f32,
    half: f32,
    size: [f32; 2],
    colour: Rgba,
) {
    let p =
        |a: f32, o: f32, up: f32| at(c + along * a * half + out * o * size[0], y + up * size[1]);
    let n = out.extend(0.0).xzy();
    let side = along.extend(0.0).xzy();
    quad(
        mesh,
        [
            p(-1.0, 1.0, 0.0),
            p(1.0, 1.0, 0.0),
            p(1.0, 1.0, 1.0),
            p(-1.0, 1.0, 1.0),
        ],
        colour,
        n,
    );
    quad(
        mesh,
        [
            p(-1.0, 0.0, 1.0),
            p(1.0, 0.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(-1.0, 1.0, 1.0),
        ],
        colour,
        Vec3::Y,
    );
    for s in [-1.0, 1.0] {
        quad(
            mesh,
            [
                p(s, 0.0, 0.0),
                p(s, 1.0, 0.0),
                p(s, 1.0, 1.0),
                p(s, 0.0, 1.0),
            ],
            colour,
            side * s,
        );
    }
}

/// A balcony: its slab and its railing's three sides (the detailed level: their insides, a
/// handrail, the lines on it).
fn balcony(mesh: &mut FlatMesh, wall: &Wall, b: &Opening, railing: &Railing, detailed: bool) {
    const SLAB: f32 = 0.17;
    const CONCRETE: Rgba = [0.55, 0.54, 0.52, 1.0];
    let (half, depth) = (b.size.x / 2.0, b.size.y);
    let (u0, u1) = (b.along - half, b.along + half);
    let (under, over) = (b.sill - SLAB, b.sill);
    let n = wall.normal();
    let side = wall.along.extend(0.0).xzy();
    let flat = |mesh: &mut FlatMesh, y: f32, way: Vec3| {
        let q = [(u0, 0.0), (u1, 0.0), (u1, depth), (u0, depth)].map(|(u, l)| wall.at(u, y, l));
        quad(mesh, q, CONCRETE, way);
    };
    flat(mesh, under, Vec3::NEG_Y);
    // The sides from the slab's foot to the rail: `low` to `high`.
    let mut round = |low: f32, high: f32, colour: Rgba, inside: bool| {
        let q = |a: (f32, f32), b: (f32, f32)| {
            [
                wall.at(a.0, low, a.1),
                wall.at(b.0, low, b.1),
                wall.at(b.0, high, b.1),
                wall.at(a.0, high, a.1),
            ]
        };
        for (q, way) in [
            (q((u0, depth), (u1, depth)), n),
            (q((u0, 0.0), (u0, depth)), -side),
            (q((u1, 0.0), (u1, depth)), side),
        ] {
            quad(mesh, q, colour, way);
            if inside {
                quad(mesh, q, shade(colour, 0.8), -way);
            }
        }
    };
    round(under, over + 0.02, CONCRETE, false);
    round(over + 0.1, over + 0.9, railing.colour, detailed);
    if !detailed {
        return;
    }
    round(
        over + 0.94,
        over + 1.0,
        railing.lines.unwrap_or(CONCRETE),
        true,
    );
    flat(mesh, over, Vec3::Y);
    if let Some(colour) = railing.lines {
        let count = (b.size.x / 0.42).round().max(2.0) as usize;
        for k in 0..=count {
            let u = (u0 + b.size.x * k as f32 / count as f32).clamp(u0 + 0.03, u1 - 0.03);
            let y = [over, over + 0.95];
            wall.rect(mesh, [u - 0.022, u + 0.022], y, depth + 0.008, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_wall(poly: &[[f32; 2]]) -> Wall {
        Wall {
            part: 0,
            start: Vec2::ZERO,
            along: Vec2::X,
            out: Vec2::Y,
            length: poly.iter().map(|p| p[0]).fold(0.0, f32::max),
            poly: poly.iter().map(|&p| p.into()).collect(),
            footed: true,
        }
    }

    /// A beam run past a gable's slopes ends at them, and the beams along its roof are the
    /// two slopes'.
    #[test]
    fn timbers_end_at_the_walls_edges() {
        let gable = flat_wall(&[[0.0, 0.0], [8.0, 0.0], [8.0, 5.0], [4.0, 9.0], [0.0, 5.0]]);
        let cut = clip(&gable.poly, Vec2::new(-1.0, 7.0), Vec2::new(9.0, 7.0));
        assert_eq!(cut.len(), 1);
        assert!((cut[0].0.x - 2.0).abs() < 1e-3 && (cut[0].1.x - 6.0).abs() < 1e-3);
        let slopes: Vec<_> = gable.top_edges().collect();
        assert_eq!(slopes.len(), 2);
        assert!(slopes.iter().all(|(.., down)| down.y < 0.0));
    }

    /// Everywhere in Gerach's old core, a post-war and a new street: no window, door or gate
    /// over another or over its wall's edges, a home's in rows by its storeys, and no
    /// balcony over a road or inside a building.
    #[test]
    fn everything_on_gerachs_walls_has_its_place() {
        let terrain = Terrain::baked();
        let buildings = Buildings::new(&terrain);
        let (mut windows, mut balconies) = (0, 0);
        for (i, building) in terrain.buildings.iter().enumerate() {
            let near_gerach = building.outline[0].distance(Vec2::new(-2850.0, -2050.0)) < 700.0;
            let Some(shape) = building.shape.filter(|_| near_gerach) else {
                continue;
            };
            let shape = &terrain.shapes[shape as usize];
            if shape.building != i {
                continue;
            }
            let house = shaped::Shaped::of(&terrain, building, shape, &buildings.neighbours);
            let f = &house.facades;
            let all: Vec<Opening> = (f.windows.iter().map(|w| w.place))
                .chain(f.door)
                .chain(f.gates.iter().copied())
                .collect();
            for (k, a) in all.iter().enumerate() {
                let (u, y) = sides(a);
                let wall = &f.walls[a.wall];
                for (u, y) in [(u[0], y[0]), (u[1], y[0]), (u[0], y[1]), (u[1], y[1])] {
                    // (A door's sill is the ground's.)
                    let inside = shaped::inside_ring(&wall.poly, Vec2::new(u, y + 0.05));
                    assert!(inside, "{}: over its wall's edge", building.id);
                }
                for b in &all[k + 1..] {
                    let over = a.near(b.wall, b.along, b.sill, b.size, 0.0);
                    assert!(!over, "{}: one over another", building.id);
                }
            }
            windows += f.windows.len();
            for b in &f.balconies {
                let wall = &f.walls[b.wall];
                let edge = wall.start + wall.along * b.along + wall.out * b.size.y;
                assert!(
                    !terrain.on_road_for_cars(edge),
                    "{}: over the road",
                    building.id
                );
                balconies += 1;
            }
        }
        println!("{windows} windows, {balconies} balconies");
        assert!(windows > 3000 && balconies > 40, "{windows} {balconies}");
    }

    /// On a slope a house's ground floor is level, and the wall under it isn't blank: the wall
    /// down the slope has the cellar's windows, over the ground and under the floor, the one up
    /// the slope none; on the flat no wall has.
    #[test]
    fn a_house_on_a_slope_has_a_cellar() {
        let outline = [[-6.0, -4.0], [6.0, -4.0], [6.0, 4.0], [-6.0, 4.0]].map(Vec2::from);
        for (slope, count) in [(0.0, 0), (0.15, 1), (0.3, 1), (0.5, 1)] {
            let mut terrain = Terrain::flat();
            terrain.set_heights(|_, z| -slope * z);
            for id in 0..40 {
                let b = crate::buildings::tests::building(BuildingKind::House, &outline, id);
                let house = House::of(&terrain, &b, &|_| None).unwrap();
                let f = &house.facades;
                let floor = f.parts[0].floor;
                let mut cellars = 0;
                for w in &f.windows {
                    let wall = &f.walls[w.place.wall];
                    let at = wall.start + wall.along * w.place.along;
                    let over = w.place.sill - terrain.sample(at.x, at.y).0;
                    assert!(over > 0.0, "{id}: in the ground");
                    if w.cellar {
                        assert!(over >= OVER_GROUND - 1e-3 && w.place.sill < floor);
                        assert!(wall.out.y > -0.5, "{id}: up the slope");
                        cellars += usize::from(wall.out.y > 0.5);
                    } else {
                        assert!(w.place.sill > floor);
                        // (The ground floor's own: at one height all round.)
                        assert!(!w.door || w.storey > 0 || over < STEP + 0.1, "{id}: a step");
                    }
                }
                assert!(
                    cellars >= count && (count > 0 || cellars == 0),
                    "{id}: {cellars}"
                );
            }
        }
    }
}
