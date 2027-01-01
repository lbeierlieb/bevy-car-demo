//! What makes a big shop, a car dealer and a workshop look like one (`Premises`): a row of
//! tall panes with thin metal frames and an entrance under a plain coloured band, roller
//! doors on another wall, and nothing of a home. A works' hall is `works.rs`'s, a shop in a
//! village house `village.rs`'s (the house keeps its home's looks: `Premises::street`).
//!
//! Placed on the walls as what's on a house is (`facade.rs`): inside the wall's polygon,
//! over the ground all along, never against another building. The glass is the houses' own
//! (`Facades::glass`), a quad between two piers, all of it lit at night or none; the frames are
//! quads over it, in the detailed level only. Before a lit one's foot stand dark quads, higher
//! and lower by turns, as the counters and goods inside would: else it's one flat bright panel
//! (the lit glass' glow is its material's, the same all over).

use super::facade::{Facades, MARGIN, Opening, Part, Site, Wall, fits, lift, sides};
use super::shaped::spans;
use super::style::Rgba;
use super::surface::Skin;
use super::*;

/// What a building that's no home is, if it's one of these (`format::premises`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PremisesKind {
    /// A supermarket or another big low shop (`BuildingKind::Plain`).
    BigShop,
    /// A car dealer (`Plain`).
    CarDealer,
    /// A small hall with roller doors (`Hall`).
    Workshop,
    /// An industrial or commercial hall (`Hall`, `Plain`).
    Works,
    /// A house with a shop in its ground floor (`House`, `Plain`).
    VillageShop,
}

impl PremisesKind {
    /// What a baked file's byte stands for (0: none of these).
    pub fn from_byte(byte: u8) -> Option<Option<Self>> {
        use crate::terrain::format::premises;
        Some(match byte {
            premises::NONE => None,
            premises::BIG_SHOP => Some(Self::BigShop),
            premises::CAR_DEALER => Some(Self::CarDealer),
            premises::WORKSHOP => Some(Self::Workshop),
            premises::WORKS => Some(Self::Works),
            premises::VILLAGE_SHOP => Some(Self::VillageShop),
            _ => return None,
        })
    }
}

/// What a building, or a part of its shape, is if it's no home, and which ways (unit) its
/// front (the glass of a shop, a workshop's side with its windows, a hall's with its
/// office) and its delivery or roller doors face, where the bake found a wall for them
/// (the bake's `premises.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Premises {
    pub kind: PremisesKind,
    pub front: Option<Vec2>,
    pub door: Option<Vec2>,
}

impl Premises {
    /// It, if all of it has looks of its own, nothing of a home.
    pub(super) fn looks(self) -> Option<Self> {
        (self.kind != PremisesKind::VillageShop).then_some(self)
    }

    /// The way a village shop's window faces (else the street: `building`'s front).
    pub(super) fn street(self, building: &Building) -> Option<Vec2> {
        let shop = self.kind == PremisesKind::VillageShop;
        self.front.or(building.front).filter(|_| shop)
    }

    /// What a building or part of `kind` that's one of these is drawn as: a works' barn as a
    /// hall.
    pub(super) fn drawn_as(self, kind: BuildingKind) -> BuildingKind {
        match (self.kind, kind) {
            (PremisesKind::Works, BuildingKind::Barn) => BuildingKind::Hall,
            _ => kind,
        }
    }
}

/// Walls: light plaster, and light sheet metal panels.
pub(super) const PLASTER: [Rgba; 4] = [
    [0.86, 0.86, 0.84, 1.0],
    [0.80, 0.78, 0.73, 1.0],
    [0.70, 0.71, 0.71, 1.0],
    [0.84, 0.81, 0.74, 1.0],
];
const PANELS: [Rgba; 3] = [
    [0.66, 0.67, 0.67, 1.0],
    [0.74, 0.74, 0.72, 1.0],
    [0.56, 0.58, 0.60, 1.0],
];
/// The bands over the glass, where a sign would be: slate blue, moss, wine, grey,
/// petrol, clay.
const BANDS: [Rgba; 6] = [
    [0.10, 0.19, 0.34, 1.0],
    [0.15, 0.27, 0.12, 1.0],
    [0.32, 0.06, 0.07, 1.0],
    [0.27, 0.27, 0.26, 1.0],
    [0.05, 0.22, 0.24, 1.0],
    [0.42, 0.20, 0.09, 1.0],
];
/// The frames of the panes (a metal grey: darker ones don't show on the dark glass), the canopy,
/// the staff's steel door.
pub(super) const FRAMES: Rgba = [0.25, 0.255, 0.26, 1.0];
pub(super) const CANOPY: Rgba = [0.20, 0.205, 0.21, 1.0];

/// The walls' colour and make, and the band's colour.
pub(super) fn walls(
    kind: PremisesKind,
    tone: Option<RoofTone>,
    r: &dyn Fn(u32) -> f32,
) -> (Rgba, Skin) {
    if kind == PremisesKind::Works {
        return works::walls(tone == Some(RoofTone::Metal), r);
    }
    let panels = match kind {
        // (Under a tiled roof a plastered house.)
        _ if tone != Some(RoofTone::Metal) => 0.0,
        PremisesKind::BigShop => 0.3,
        PremisesKind::CarDealer => 0.6,
        _ => 0.45,
    };
    if r(23) < panels {
        (pick(&PANELS, r(6)), Skin::Siding)
    } else {
        (pick(&PLASTER, r(6)), Skin::Smooth)
    }
}

pub(super) fn band(r: &dyn Fn(u32) -> f32) -> Rgba {
    pick(&BANDS, r(44))
}

/// A glass front: its wall, from and to along it, the panes' foot and head (y), the band
/// over them up to (y), the entrance's middle along the wall (if it's in this one).
pub(super) struct Front {
    pub wall: usize,
    pub u: [f32; 2],
    pub y: [f32; 2],
    pub band: Option<f32>,
    pub entrance: Option<Opening>,
    /// Lit at night.
    pub lit: bool,
    /// How wide a pane is about (m), and after how many of them a pier of the wall stands
    /// between (0: none).
    pub pane: f32,
    pub bay: usize,
    /// A village shop's (`village.rs`): its door apart from its windows, and whether an
    /// awning hangs over them.
    pub village: bool,
    pub awning: bool,
}

/// What a front is laid out by: the panes' height and width, the most of the wall it takes
/// (its share, m), the band's height (m).
struct Plan {
    high: f32,
    pane: f32,
    bay: usize,
    share: f32,
    most: f32,
    band: f32,
}

/// The least glass worth it: wide and high (m).
const LEAST: Vec2 = Vec2::new(3.0, 1.7);
/// The panes stand this far over the highest ground before them, which falls by no more than
/// `FALL` along them (m).
const FOOT: f32 = 0.12;
const FALL: f32 = 0.9;
/// The piers between a big shop's bays of glass (m).
const PIER: f32 = 0.5;
/// An entrance's sliding doors (m).
const ENTRANCE: Vec2 = Vec2::new(2.8, 2.45);
/// The canopy over them: how far out, how much wider, how thick (m).
const COVER: Vec3 = Vec3::new(1.5, 1.1, 0.2);
/// How many shops in a hundred are lit at night.
const OPEN: u32 = 65;
/// A dealer's showroom goes round the corner this far (m).
const ROUND: f32 = 7.0;

/// A village shop's door (m).
pub(super) const SHOP_DOOR: Vec2 = Vec2::new(1.1, 2.15);
/// How high (m) what stands behind a lit front's panes is, by turns, and behind how many.
const GOODS: [f32; 4] = [0.35, 0.85, 0.55, 1.05];
const BEHIND: usize = 2;
/// Its colour: by day about the lit glass' own, which is shinier (so it hardly shows then).
const INSIDE: Rgba = [0.068, 0.078, 0.098, 1.0];

/// The staff's or a workshop's side door (m).
const SIDE_DOOR: Vec2 = Vec2::new(1.0, 2.05);

impl Front {
    /// How many panes wide it is.
    fn panes(&self) -> usize {
        ((self.u[1] - self.u[0]) / self.pane).round().max(1.0) as usize
    }

    /// Its stretches of glass between the piers, which keep off the entrance.
    pub(super) fn bays(&self) -> Vec<[f32; 2]> {
        if let Some(e) = self.entrance.filter(|_| self.village) {
            // (The windows beside the door, or the one.)
            let half = e.size.x / 2.0 + village::PIER;
            let mut bays = vec![[self.u[0], e.along - half], [e.along + half, self.u[1]]];
            bays.retain(|b| b[1] - b[0] > 0.5);
            return bays;
        }
        let n = self.panes();
        let mut bays = vec![self.u];
        for i in (self.bay..n.saturating_sub(1)).step_by(self.bay.max(1)) {
            let u = self.u[0].lerp(self.u[1], i as f32 / n as f32);
            let way_in = self
                .entrance
                .is_some_and(|e| (u - e.along).abs() < (e.size.x + PIER) / 2.0 + 0.2);
            if self.bay > 0 && i > 0 && !way_in {
                let last = bays.len() - 1;
                let end = std::mem::replace(&mut bays[last][1], u - PIER / 2.0);
                bays.push([u + PIER / 2.0, end]);
            }
        }
        bays
    }
}

impl Facades<'_> {
    /// The glass fronts of the building's shops, each on its longest free wall facing the way
    /// the map says.
    pub(super) fn place_fronts(&mut self, site: &Site) {
        // (Its entrance in the biggest part's only.)
        let main = (0..self.parts.len())
            .filter(|&p| self.parts[p].premises.is_some_and(|p| p.front.is_some()))
            .max_by(|&a, &b| self.parts[a].area.total_cmp(&self.parts[b].area));
        for p in 0..self.parts.len() {
            let Some(premises) = self.parts[p].premises else {
                continue;
            };
            let (plan, way) = match (premises.kind, premises.front) {
                (PremisesKind::BigShop, Some(way)) => {
                    let share = 0.55 + 0.35 * roll(self.building, 45);
                    let plan = Plan {
                        high: 2.9,
                        pane: 1.75,
                        bay: 3 + (self.building.id / 7 % 2) as usize,
                        share,
                        most: 30.0,
                        band: 1.1,
                    };
                    (plan, way)
                }
                (PremisesKind::CarDealer, Some(way)) => {
                    let share = 0.7 + 0.3 * roll(self.building, 45);
                    let plan = Plan {
                        high: 3.5,
                        pane: 2.6,
                        bay: 0,
                        share,
                        most: 24.0,
                        band: 0.75,
                    };
                    (plan, way)
                }
                _ => continue,
            };
            let mut walls: Vec<usize> = (0..self.walls.len())
                .filter(|&k| {
                    let w = &self.walls[k];
                    w.part == p && w.footed && w.out.dot(way) > 0.97
                })
                .collect();
            walls.sort_by(|&a, &b| self.walls[b].length.total_cmp(&self.walls[a].length));
            let found = (walls.iter()).find_map(|&k| {
                let length = self.walls[k].length;
                let wide = (length * plan.share).clamp(LEAST.x, plan.most);
                // In the middle, or towards one end.
                let room = (length - wide).max(0.0);
                let at = [0.5, 0.25, 0.75][(self.building.id % 3) as usize];
                // (A dealer's from the corner on that lies open.)
                let at = match premises.kind {
                    PremisesKind::CarDealer if self.corner_open(site, k, false) => 0.0,
                    PremisesKind::CarDealer => 1.0,
                    _ => at,
                };
                let from = room * at;
                self.front(site, k, [from, from + wide], &plan, Some(p) == main)
            });
            let Some(front) = found else {
                continue;
            };
            // (A dealer's goes on round the corner, and over its other walls that way.)
            let mut more = Vec::new();
            if premises.kind == PremisesKind::CarDealer {
                more.extend(self.round_the_corner(site, &front, &plan));
                more.extend(
                    (walls.iter())
                        .filter(|&&k| k != front.wall)
                        .filter_map(|&k| {
                            let length = self.walls[k].length;
                            self.front(site, k, [0.0, length.min(plan.most)], &plan, false)
                        }),
                );
            }
            self.fronts.push(front);
            self.fronts.extend(more);
        }
    }

    /// Whether nothing stands by a wall's near end (`far`: its far one), before it and beside.
    pub(super) fn corner_open(&self, site: &Site, k: usize, far: bool) -> bool {
        let w = &self.walls[k];
        let (u, away) = if far { (w.length, 1.0) } else { (0.0, -1.0) };
        let end = w.start + w.along * u;
        [(0.5, 0.5), (1.5, -1.5), (1.5, -4.0)]
            .iter()
            .all(|&(beside, out)| !(site.built)(end + w.along * away * beside + w.out * out))
    }

    /// Glass on wall `k` from and to `u` (m along it), as much of it as the wall has room for:
    /// less high under a low eave, narrower where the ground falls too much or something
    /// stands before it. Its entrance (if `entrance`) in it.
    fn front(
        &self,
        site: &Site,
        k: usize,
        u: [f32; 2],
        plan: &Plan,
        entrance: bool,
    ) -> Option<Front> {
        let w = &self.walls[k];
        let mut u = [u[0].max(MARGIN + 0.1), u[1].min(w.length - MARGIN - 0.1)];
        for _ in 0..6 {
            if u[1] - u[0] < LEAST.x {
                return None;
            }
            let n = ((u[1] - u[0]) / 1.5).ceil().max(2.0) as usize;
            let at = |i: usize| u[0] + (u[1] - u[0]) * i as f32 / n as f32;
            let ground = |u: f32| {
                let p = w.start + w.along * u + w.out * 0.3;
                site.terrain.sample(p.x, p.y).0
            };
            let grounds: Vec<f32> = (0..=n).map(|i| ground(at(i))).collect();
            let (low, high) =
                (grounds.iter()).fold((f32::MAX, f32::MIN), |(l, h), &g| (l.min(g), h.max(g)));
            let free = (0..=n)
                .map(|i| !(site.built)(w.start + w.along * at(i) + w.out * 0.5))
                .collect::<Vec<_>>();
            if high - low > FALL || free.contains(&false) {
                // The half that's better: the less fallen and the freer.
                let m = (u[0] + u[1]) / 2.0;
                let score = |half: std::ops::RangeInclusive<usize>| {
                    let (mut l, mut h, mut shut) = (f32::MAX, f32::MIN, 0.0);
                    for i in half {
                        (l, h) = (l.min(grounds[i]), h.max(grounds[i]));
                        shut += f32::from(u8::from(!free[i]));
                    }
                    h - l + shut
                };
                u = if score(0..=n / 2) <= score(n / 2..=n) {
                    [u[0], m]
                } else {
                    [m, u[1]]
                };
                continue;
            }
            // Over the ground and the walls' foot, under the roof all along.
            let foot = high.max(self.part(w).low + 0.3) + FOOT;
            let top = (0..=n)
                .filter_map(|i| {
                    let at = at(i).clamp(u[0] + 0.01, u[1] - 0.01);
                    (spans(&w.poly, at, true).iter())
                        .find(|s| s.0 < foot + 0.5 && s.1 > foot)
                        .map(|s| s.1)
                })
                .fold(f32::MAX, f32::min);
            let room = top - MARGIN - 0.05 - foot;
            let high = plan.high.min(room - 0.9).max((room * 0.8).min(LEAST.y));
            if top == f32::MAX || high < LEAST.y {
                return None;
            }
            let y = [foot, foot + high];
            let over = (room - high - 0.12).min(plan.band);
            let band = (over > 0.35).then_some(y[1] + 0.12 + over);
            let head = band.unwrap_or(y[1]);
            if !fits(
                &w.poly,
                Vec2::new(u[0], foot + MARGIN),
                Vec2::new(u[1], head),
            ) {
                u = [u[0] + 0.5, u[1] - 0.5];
                continue;
            }
            let wide = ENTRANCE.x.min(u[1] - u[0] - 1.0);
            let entrance = (entrance && wide > 1.4).then(|| {
                // Between two panes, off the middle by the building's id.
                let t = [0.5, 0.3, 0.7][(self.building.id / 3 % 3) as usize];
                let along = (u[0] + (u[1] - u[0]) * t)
                    .clamp(u[0] + wide / 2.0 + 0.4, u[1] - wide / 2.0 - 0.4);
                let sill = ground(along).max(self.part(w).low + 0.3);
                let size = Vec2::new(wide, (ENTRANCE.y + foot - sill).min(y[1] - sill - 0.15));
                Opening {
                    wall: k,
                    along,
                    sill,
                    size,
                }
            });
            return Some(Front {
                wall: k,
                u,
                y,
                band,
                entrance,
                lit: self.open_late(),
                pane: plan.pane,
                bay: plan.bay,
                village: false,
                awning: false,
            });
        }
        None
    }

    /// Whether its shop is lit at night.
    pub(super) fn open_late(&self) -> bool {
        let id = self.building.id as u32;
        (id.wrapping_mul(2_654_435_761) >> 9) % 100 < OPEN
    }

    /// A showroom's glass going on round its open corner, on the next wall of its part.
    fn round_the_corner(&self, site: &Site, front: &Front, plan: &Plan) -> Option<Front> {
        let w = &self.walls[front.wall];
        let near = front.u[0] < 1.0;
        let corner = w.start + w.along * if near { 0.0 } else { w.length };
        if !self.corner_open(site, front.wall, !near) {
            return None;
        }
        (self.walls.iter().enumerate())
            .filter(|(_, o)| o.part == w.part && o.footed && o.out.dot(w.out).abs() < 0.3)
            .filter(|(_, o)| o.length > 5.0)
            .find_map(|(k, o)| {
                let wide = ROUND.min(o.length * 0.6);
                let u = if o.start.distance(corner) < 0.3 {
                    [0.0, wide]
                } else if (o.start + o.along * o.length).distance(corner) < 0.3 {
                    [o.length - wide, o.length]
                } else {
                    return None;
                };
                let beside = self.front(site, k, u, plan, false)?;
                // (At the same height, or it isn't the same showroom.)
                (beside.y[0] - front.y[0] < 0.6).then_some(())?;
                let y = [beside.y[0].max(front.y[0]), beside.y[1].min(front.y[1])];
                let band = beside.band.zip(front.band).map(|(a, b)| a.min(b));
                (y[1] - y[0] > LEAST.y).then_some(Front { y, band, ..beside })
            })
    }

    /// A door for the staff of a shop beside its delivery door, or a workshop's: where a wall
    /// with roller doors has room, else on its front's.
    pub(super) fn place_side_doors(&mut self, site: &Site) {
        for p in 0..self.parts.len() {
            let Some(premises) = self.parts[p].premises else {
                continue;
            };
            // (A hall's office has the way in.)
            if premises.kind == PremisesKind::Works && !self.offices.is_empty() {
                continue;
            }
            let gated = self
                .gates
                .iter()
                .map(|g| g.wall)
                .find(|&k| self.walls[k].part == p);
            let ahead = (0..self.walls.len()).find(|&k| {
                let w = &self.walls[k];
                let faces = premises.front.is_some_and(|f| w.out.dot(f) > 0.97);
                w.part == p && w.footed && w.length > 3.0 && faces
            });
            let found = (gated.into_iter().chain(ahead)).find_map(|k| {
                let length = self.walls[k].length;
                let ends = [length - 1.1, 1.1, length * 0.5, length * 0.3, length * 0.7];
                (ends.iter()).find_map(|&along| {
                    let door = self.opening(site, k, along, SIDE_DOOR)?;
                    let taken =
                        (self.gates.iter()).any(|g| g.near(k, along, door.sill, door.size, 0.35));
                    (!taken && !self.on_front(k, along, door.sill, door.size, 0.4)).then_some(door)
                })
            });
            self.side_doors.extend(found);
        }
    }

    /// Whether something `size` big in wall `wall`, its middle `along` it and its foot at
    /// `sill`, comes nearer than `room` to a glass front or its band.
    pub(super) fn on_front(
        &self,
        wall: usize,
        along: f32,
        sill: f32,
        size: Vec2,
        room: f32,
    ) -> bool {
        self.fronts.iter().any(|f| {
            // (Beside a village shop's the house's shutters too, and its door to the ground.)
            let (beside, foot) = match f.entrance.filter(|_| f.village) {
                Some(e) => (room + 0.35, e.sill.min(f.y[0])),
                None => (room, f.y[0]),
            };
            f.wall == wall
                && along + size.x / 2.0 + beside > f.u[0]
                && along - size.x / 2.0 - beside < f.u[1]
                && sill < f.band.unwrap_or(f.y[1]) + room
                && sill + size.y + room > foot
        })
    }

    /// The fronts' glass: one quad a bay, and the entrance's doors down to the ground.
    pub(super) fn fronts_glass(&self, glass: &mut FlatMesh, lit: &mut FlatMesh) {
        for f in &self.fronts {
            let wall = &self.walls[f.wall];
            let target = if f.lit { &mut *lit } else { &mut *glass };
            for bay in f.bays() {
                wall.rect(target, bay, f.y, PROUD, GLASS);
            }
            if let Some(e) = f.entrance.filter(|_| f.village) {
                let (u, y) = sides(&e);
                let pane = ([u[0] + 0.12, u[1] - 0.12], [y[0] + 0.3, y[1] - 0.12]);
                wall.rect(target, pane.0, pane.1, PROUD, GLASS);
            } else if let Some(e) = f.entrance.filter(|e| e.sill < f.y[0] - 0.02) {
                let (u, _) = sides(&e);
                wall.rect(target, u, [e.sill, f.y[0]], PROUD, GLASS);
            }
        }
    }

    /// What's dark behind a lit front's foot: each stretch of a few panes' from and to, and up
    /// to (y); none before the doors.
    pub(super) fn goods(&self, f: &Front) -> Vec<([f32; 2], f32)> {
        let mut out = Vec::new();
        let first = self.building.id as usize % GOODS.len();
        let doors = f.entrance.map(|e| sides(&e).0);
        for [b0, b1] in f.bays() {
            let n = ((b1 - b0) / (f.pane * BEHIND as f32)).round().max(1.0) as usize;
            for i in 0..n {
                let at = |i: usize| b0.lerp(b1, i as f32 / n as f32);
                let high = GOODS[(first + out.len()) % GOODS.len()].min(0.45 * (f.y[1] - f.y[0]));
                let (u, y) = ([at(i), at(i + 1)], f.y[0] + high);
                match doors.filter(|d| d[0] < u[1] && d[1] > u[0]) {
                    Some(d) => out.extend(
                        [[u[0], d[0]], [d[1], u[1]]]
                            .into_iter()
                            .filter(|u| u[1] - u[0] > 0.2)
                            .map(|u| (u, y)),
                    ),
                    None => out.push((u, y)),
                }
            }
        }
        out
    }

    /// The bands over them, what's behind the lit ones' foot: on both levels.
    pub(super) fn fronts_shell(&self, mesh: &mut FlatMesh) {
        for f in &self.fronts {
            let wall = &self.walls[f.wall];
            if f.lit {
                for (u, top) in self.goods(f) {
                    wall.rect(mesh, u, [f.y[0], top], lift::GOODS, INSIDE);
                }
            }
            if f.village {
                self.village_shell(mesh, f);
                continue;
            }
            if let (Some(top), Some(colour)) = (f.band, self.part(wall).look.band) {
                let u = [
                    (f.u[0] - 0.12).max(0.05),
                    (f.u[1] + 0.12).min(wall.length - 0.05),
                ];
                wall.rect(mesh, u, [f.y[1] + 0.1, top], lift::SHUTTER, colour);
            }
        }
    }

    /// The frames, the entrance with its canopy, the side doors: the detailed level's.
    pub(super) fn fronts_details(&self, mesh: &mut FlatMesh) {
        for f in &self.fronts {
            let wall = &self.walls[f.wall];
            if f.village {
                self.village_details(mesh, f);
                continue;
            }
            let ([u0, u1], [y0, y1]) = (f.u, f.y);
            let mut bar = |u: [f32; 2], y: [f32; 2]| wall.rect(mesh, u, y, lift::OVER, FRAMES);
            let post = 0.04;
            let rail = y0 + ENTRANCE.y;
            let n = f.panes();
            let entrance = f.entrance.map(|e| sides(&e));
            let way_in = |u: f32| entrance.filter(|(e, _)| u > e[0] - 0.15 && u < e[1] + 0.15);
            for [b0, b1] in f.bays() {
                // Round it, and a rail over the doors' height where the panes are high.
                bar([b0 - 0.05, b1 + 0.05], [y1 - 0.06, y1 + 0.1]);
                // (The one at their foot not across the doors.)
                let doors = entrance.map(|(u, _)| u).filter(|u| u[0] > b0 && u[1] < b1);
                let [d0, d1] = doors.unwrap_or([b1 + 0.05; 2]);
                bar([b0 - 0.05, d0], [y0 - 0.06, y0 + 0.1]);
                if doors.is_some() {
                    bar([d1, b1 + 0.05], [y0 - 0.06, y0 + 0.1]);
                }
                if f.pane < 2.0 && y1 - rail > 0.35 {
                    bar([b0, b1], [rail - 0.03, rail + 0.03]);
                }
                let between = (0..=n)
                    .map(|i| u0.lerp(u1, i as f32 / n as f32))
                    .filter(|&u| u > b0 + 0.3 && u < b1 - 0.3);
                for u in [b0, b1].into_iter().chain(between) {
                    let foot = way_in(u).map_or(y0, |(_, y)| y[1]);
                    bar([u - post, u + post], [foot, y1]);
                }
            }
            let (Some((u, y)), Some(e)) = (entrance, &f.entrance) else {
                continue;
            };
            // The sliding doors: two leaves and what they slide behind.
            bar([u[0] - 0.05, u[1] + 0.05], [y[1] - 0.07, y[1] + 0.16]);
            for (t, half) in [
                (0.0, 0.07),
                (0.25, 0.03),
                (0.5, 0.045),
                (0.75, 0.03),
                (1.0, 0.07),
            ] {
                let m = u[0] + (u[1] - u[0]) * t;
                bar([m - half, m + half], y);
            }
            let c = wall.start + wall.along * e.along;
            let half = e.size.x / 2.0 + COVER.y;
            let (over, out) = (y[1] + 0.16, COVER.x);
            slab(
                mesh, c, wall.along, wall.out, over, half, out, COVER.z, CANOPY,
            );
            let under = [(-half, 0.0), (half, 0.0), (half, out), (-half, out)]
                .map(|(u, l)| wall.at(e.along + u, over, l));
            quad(mesh, under, shade(CANOPY, 1.6), Vec3::NEG_Y);
        }
        for d in &self.side_doors {
            let wall = &self.walls[d.wall];
            let (u, y) = sides(d);
            let gate = self.part(wall).look.gate;
            let rim = ([u[0] - 0.07, u[1] + 0.07], [y[0], y[1] + 0.07]);
            wall.rect(mesh, rim.0, rim.1, lift::FRAME, FRAMES);
            wall.rect(mesh, u, y, PROUD, shade(gate, 0.8));
            let pane = [y[1] - 0.75, y[1] - 0.2];
            wall.rect(mesh, [u[0] + 0.25, u[1] - 0.25], pane, lift::OVER, GLASS);
        }
    }
}

/// Whether wall `w` of one has windows: a workshop's front and its roller doors' sides, a
/// dealer's all round (over the showroom).
pub(super) fn windowed(part: &Part, w: &Wall) -> bool {
    part.premises.is_some_and(|p| match p.kind {
        PremisesKind::Workshop => {
            let ways = [p.front, p.door];
            ways.iter().flatten().any(|f| w.out.dot(*f) > 0.97)
        }
        PremisesKind::CarDealer => true,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::tests::building;

    /// What the map has for a few buildings known by their OSM ids.
    #[test]
    fn known_shops_are_what_they_are() {
        use PremisesKind::{BigShop, CarDealer, VillageShop, Works, Workshop};
        let terrain = Terrain::baked();
        for (id, kind) in [
            // Reckendorf's supermarket, its car dealer with the workshop beside, its baker.
            (136083541, Some(BigShop)),
            (221218354, Some(CarDealer)),
            (221218356, Some(Workshop)),
            (136275082, Some(VillageShop)),
            // Ebern's: a supermarket, a metalworker's hall; an inn and a town hall as before.
            (118783660, Some(BigShop)),
            (118807939, Some(Works)),
            (136263741, None),
            (136273011, None),
        ] {
            let b = (terrain.buildings.iter())
                .find(|b| b.id == id)
                .unwrap_or_else(|| panic!("no building {id}"));
            assert_eq!(b.premises.map(|p| p.kind), kind, "{id}");
        }
        // The supermarket's glass looks over its parking lot (one of its two pieces').
        let (b, front) = (terrain.buildings.iter())
            .filter(|b| b.id == 136083541)
            .find_map(|b| Some((b, b.premises?.front?)))
            .unwrap();
        let f = Footprint::fit(&b.outline).unwrap();
        let half =
            (f.length * f.axis.dot(front).abs() + f.width * f.axis.perp().dot(front).abs()) / 2.0;
        let before = f.center + front * (half + 12.0);
        let lots = (terrain.lots.iter()).filter(|l| shaped::inside(&l.rings, before));
        assert_eq!(lots.count(), 1, "no lot at {before}");
    }

    /// What's on a building's walls that's a shop's: its glass and doors in the wall, over
    /// the ground, one not over another, nothing of a home.
    fn check(f: &Facades, site: &Site, id: u64) -> (usize, usize) {
        for front in &f.fronts {
            let wall = &f.walls[front.wall];
            let (u, y) = (front.u, [front.y[0], front.band.unwrap_or(front.y[1])]);
            for (u, y) in [(u[0], y[0]), (u[1], y[0]), (u[0], y[1]), (u[1], y[1])] {
                let on = super::shaped::inside_ring(&wall.poly, Vec2::new(u, y));
                assert!(on, "{id}: glass over its wall's edge");
            }
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let p = wall.start + wall.along * u[0].lerp(u[1], t) + wall.out * 0.3;
                let ground = site.terrain.sample(p.x, p.y).0;
                assert!(y[0] > ground, "{id}: glass in the ground");
                assert!(y[0] < ground + FALL + 1.0, "{id}: glass up in the air");
                assert!(
                    !(site.built)(p + wall.out * 0.2),
                    "{id}: glass against a house"
                );
            }
            let wide = front.u[1] - front.u[0];
            assert!(wide >= LEAST.x - 1e-3 && front.y[1] - front.y[0] >= LEAST.y - 1e-3);
            if let Some(e) = &front.entrance {
                let (u, y) = sides(e);
                assert!(u[0] > front.u[0] && u[1] < front.u[1], "{id}");
                assert!(y[1] < front.y[1] && y[1] - y[0] > 1.5, "{id}");
            }
        }
        let doors: Vec<&Opening> = f.gates.iter().chain(&f.side_doors).collect();
        for (k, d) in doors.iter().enumerate() {
            let wall = &f.walls[d.wall];
            let (u, y) = sides(d);
            for (u, y) in [(u[0], y[0]), (u[1], y[0]), (u[0], y[1]), (u[1], y[1])] {
                let on = super::shaped::inside_ring(&wall.poly, Vec2::new(u, y + 0.05));
                assert!(on, "{id}: a door over its wall's edge");
            }
            if f.part(wall).premises.is_some() {
                let on = f.on_front(d.wall, d.along, d.sill, d.size, 0.0);
                assert!(!on, "{id}: a door in the glass");
            }
            for o in &doors[k + 1..] {
                assert!(
                    !d.near(o.wall, o.along, o.sill, o.size, 0.0),
                    "{id}: two doors"
                );
            }
        }
        for part in f.parts.iter().filter(|p| p.premises.is_some()) {
            let style = &part.look.style;
            assert!(
                style.age.is_none()
                    && style.shutters.is_none()
                    && style.flowers.is_none()
                    && style.boxes.is_none()
                    && style.chimney.is_none()
                    && style.balcony.is_none()
                    && style.dormers.is_none(),
                "{id}: a home's details"
            );
        }
        f.no_homes_on_shops(id);
        (f.fronts.len(), doors.len())
    }

    /// Every shop, dealer and workshop of Gerach's map.
    #[test]
    fn every_shops_glass_and_doors_have_their_place() {
        let terrain = Terrain::baked();
        let buildings = Buildings::new(&terrain);
        let near = |p| buildings.neighbours.height(&terrain, p);
        let built = |p| buildings.neighbours.built(&terrain, p);
        let site = Site {
            terrain: &terrain,
            built: &built,
        };
        let mut counts = std::collections::BTreeMap::<String, [usize; 4]>::new();
        for (i, b) in terrain.buildings.iter().enumerate() {
            let mut count = |kind: PremisesKind, (fronts, doors): (usize, usize)| {
                let c = counts.entry(format!("{kind:?}")).or_default();
                let more = [1, usize::from(fronts > 0), fronts, usize::from(doors > 0)];
                *c = std::array::from_fn(|k| c[k] + more[k]);
            };
            if let Some(s) = b.shape {
                let shape = &terrain.shapes[s as usize];
                let premises =
                    (shape.parts.iter()).find_map(|p| p.premises.and_then(Premises::looks));
                if let Some(p) = premises.filter(|_| shape.building == i) {
                    let house = shaped::Shaped::of(&terrain, b, shape, &buildings.neighbours);
                    count(p.kind, check(&house.facades, &site, b.id));
                }
            } else if let Some(p) = b.premises.and_then(Premises::looks) {
                let house = House::of(&terrain, b, &near).unwrap();
                count(p.kind, check(&house.facades, &site, b.id));
            }
        }
        println!("(shapes and boxes, with glass, fronts, with doors): {counts:?}");
        // They are about as cheap as they are without (simple, detailed).
        let triangles = |plain: bool| -> [usize; 2] {
            let mut terrain = Terrain::baked();
            let looked = |p: Option<Premises>| p.and_then(Premises::looks).is_some();
            let shops: Vec<usize> = (terrain.buildings.iter().enumerate())
                .filter(
                    |(i, b)| match b.shape.map(|s| &terrain.shapes[s as usize]) {
                        Some(s) => s.building == *i && s.parts.iter().any(|p| looked(p.premises)),
                        None => looked(b.premises),
                    },
                )
                .map(|(i, _)| i)
                .collect();
            if plain {
                let mut buildings = terrain.buildings.to_vec();
                buildings.iter_mut().for_each(|b| b.premises = None);
                terrain.buildings = buildings.into();
                let mut shapes = terrain.shapes.to_vec();
                (shapes.iter_mut().flat_map(|s| &mut s.parts)).for_each(|p| p.premises = None);
                terrain.shapes = shapes.into();
            }
            let (mut glass, mut lit, mut simple, mut detailed) = Default::default();
            for i in shops {
                let b = &terrain.buildings[i];
                if let Some(s) = b.shape {
                    let shape = &terrain.shapes[s as usize];
                    let house = shaped::Shaped::of(&terrain, b, shape, &buildings.neighbours);
                    house.glass(&mut glass, &mut lit);
                    house.shell(&mut simple, false);
                    house.shell(&mut detailed, true);
                    house.details(&mut detailed);
                } else {
                    let house = House::of(&terrain, b, &near).unwrap();
                    house.glass(&mut glass, &mut lit);
                    house.shell(&mut simple, false);
                    house.shell(&mut detailed, true);
                    house.details(&mut detailed);
                }
            }
            let windows = glass.triangles() + lit.triangles();
            [simple.triangles() + windows, detailed.triangles() + windows]
        };
        let (with, without) = (triangles(false), triangles(true));
        println!("triangles of all of them (simple, detailed): {with:?}, plain {without:?}");
        assert!(with[0] <= without[0] * 5 / 4 && with[1] <= without[1] * 5 / 4);
        let [shops, glazed, ..] = counts["BigShop"];
        assert!(shops >= 15 && glazed * 10 >= shops * 9, "{counts:?}");
        let [dealers, glazed, ..] = counts["CarDealer"];
        assert!(dealers >= 2 && glazed == dealers, "{counts:?}");
        let [workshops, .., doors] = counts["Workshop"];
        assert!(workshops >= 5 && doors * 10 >= workshops * 8, "{counts:?}");
    }

    /// On a box, flat and on a slope: the glass towards the lot, the delivery door off it, a
    /// workshop's roller doors, in few triangles; on a steep slope the glass keeps to where
    /// the ground is level enough, or there's none.
    #[test]
    fn a_shop_on_a_slope_stands_over_the_ground() {
        let outline = [[-20.0, -12.0], [20.0, -12.0], [20.0, 12.0], [-20.0, 12.0]].map(Vec2::from);
        for slope in [0.0, 0.02, 0.06, 0.15] {
            let mut terrain = Terrain::flat();
            terrain.set_heights(|x, _| slope * x);
            for id in 0..30 {
                for (kind, of) in [
                    (PremisesKind::BigShop, BuildingKind::Plain),
                    (PremisesKind::CarDealer, BuildingKind::Plain),
                    (PremisesKind::Workshop, BuildingKind::Hall),
                ] {
                    let mut b = building(of, &outline, id);
                    b.premises = Some(Premises {
                        kind,
                        front: Some(Vec2::Y),
                        door: Some(Vec2::NEG_Y),
                    });
                    let house = House::of(&terrain, &b, &|_| None).unwrap();
                    let f = &house.facades;
                    let site = Site {
                        terrain: &terrain,
                        built: &|_| false,
                    };
                    let (fronts, doors) = check(f, &site, id);
                    let shop = kind != PremisesKind::Workshop;
                    if slope < 0.05 {
                        assert_eq!(fronts > 0, shop, "{kind:?} {id} at {slope}");
                        assert!(doors >= 2, "{kind:?} {id} at {slope}: {doors}");
                    }
                    for front in f.fronts.iter().take(1) {
                        assert!(f.walls[front.wall].out.y > 0.99, "{kind:?} {id}");
                        assert!(front.entrance.is_some(), "{kind:?} {id}");
                    }
                    for g in &f.gates {
                        assert!(f.walls[g.wall].out.y < -0.99, "{kind:?} {id}");
                    }
                    let (mut glass, mut lit, mut simple, mut detailed) = Default::default();
                    house.glass(&mut glass, &mut lit);
                    house.shell(&mut simple, false);
                    house.shell(&mut detailed, true);
                    house.details(&mut detailed);
                    assert!(simple.triangles() < 60, "{kind:?}: {}", simple.triangles());
                    let all = detailed.triangles();
                    assert!(all < 600, "{kind:?}: {all}");
                    if shop && fronts > 0 {
                        // (All of its glass lit, or none.)
                        (glass, lit) = Default::default();
                        f.fronts_glass(&mut glass, &mut lit);
                        let none = glass.triangles() == 0 || lit.triangles() == 0;
                        assert!(none, "{kind:?} {id}");
                    }
                }
            }
        }
    }

    /// A rectangle on a wall: what it is, its wall, from and to along it, from and to (y).
    type Thing = (&'static str, usize, [f32; 2], [f32; 2]);

    /// Everything that stands on a building's walls, each in its own place.
    fn things(f: &Facades) -> Vec<Thing> {
        let of = |name: &'static str, o: &Opening| -> Thing {
            let (u, y) = sides(o);
            (name, o.wall, u, y)
        };
        let mut out: Vec<Thing> = Vec::new();
        out.extend(f.gates.iter().map(|g| of("gate", g)));
        out.extend(f.side_doors.iter().map(|d| of("side door", d)));
        out.extend(f.windows.iter().map(|w| of("window", &w.place)));
        out.extend(f.door.iter().map(|d| of("own door", d)));
        out.extend((f.panes.iter()).map(|p| ("panes", p.wall, p.u, p.y)));
        out.extend(f.fronts.iter().map(|g| {
            let foot = g.entrance.map_or(g.y[0], |e| e.sill.min(g.y[0]));
            ("front", g.wall, g.u, [foot, g.band.unwrap_or(g.y[1])])
        }));
        out
    }

    /// That each thing on a building's walls is in its wall, over the ground, not before
    /// another or against another building, and an office's own are in its corner.
    fn in_place(f: &Facades, site: &Site, id: u64) {
        let all = things(f);
        for (i, &(what, k, u, y)) in all.iter().enumerate() {
            let w = &f.walls[k];
            for (u, y) in [(u[0], y[0]), (u[1], y[0]), (u[0], y[1]), (u[1], y[1])] {
                let on = super::shaped::inside_ring(&w.poly, Vec2::new(u, y + 0.05));
                assert!(on, "{id}: {what} over its wall's edge");
            }
            let n = ((u[1] - u[0]) / 2.0).ceil() as usize + 1;
            for i in 1..n {
                let u = u[0].lerp(u[1], i as f32 / n as f32);
                let p = w.start + w.along * u;
                assert!(
                    !(site.built)(p + w.out * 0.4),
                    "{id}: {what} against a house"
                );
                let ground = site.terrain.sample(p.x, p.y).0;
                // (A door stands on the ground at its middle.)
                let stands = matches!(what, "gate" | "side door" | "own door" | "front");
                let over = y[0] - ground;
                assert!(
                    over > if stands { -0.8 } else { 0.0 },
                    "{id}: {what} {over}"
                );
            }
            for &(other, l, v, z) in &all[i + 1..] {
                let apart = k != l || u[1] <= v[0] || v[1] <= u[0] || y[1] <= z[0] || z[1] <= y[0];
                assert!(apart, "{id}: {what} over {other}");
            }
            for o in f.offices.iter().filter(|o| o.wall == k) {
                let beside = u[1] <= o.u[0] || u[0] >= o.u[1] || y[0] >= o.top;
                let own = u[0] >= o.u[0] && u[1] <= o.u[1] && y[1] <= o.top;
                let of = matches!(what, "window" | "side door");
                assert!(
                    beside || own && of,
                    "{id}: {what} across an office's corner"
                );
            }
        }
        for o in &f.offices {
            let w = &f.walls[o.wall];
            let windows = (f.windows.iter()).filter(|w| w.place.wall == o.wall);
            assert!(windows.count() >= 1, "{id}: an office without windows");
            assert!(w.top_over(o.u).is_some_and(|t| t > o.top), "{id}");
            assert!(o.door.size.y > 2.0 && o.u[1] - o.u[0] > 5.0, "{id}");
        }
    }

    /// What's on building `i`'s walls and its triangles (simple, detailed, with its glass), if
    /// it's drawn by itself.
    fn drawn<'t>(
        terrain: &'t Terrain,
        buildings: &Buildings,
        i: usize,
    ) -> Option<(Facades<'t>, [usize; 2])> {
        let b = &terrain.buildings[i];
        let (mut glass, mut lit, mut simple, mut detailed) = Default::default();
        let facades = if let Some(s) = b.shape {
            let shape = &terrain.shapes[s as usize];
            let house = (shape.building == i)
                .then(|| shaped::Shaped::of(terrain, b, shape, &buildings.neighbours))?;
            house.glass(&mut glass, &mut lit);
            house.shell(&mut simple, false);
            house.shell(&mut detailed, true);
            house.details(&mut detailed);
            house.facades
        } else {
            let near = |p| buildings.neighbours.height(terrain, p);
            let house = House::of(terrain, b, &near)?;
            house.glass(&mut glass, &mut lit);
            house.shell(&mut simple, false);
            house.shell(&mut detailed, true);
            house.details(&mut detailed);
            house.facades
        };
        let windows = glass.triangles() + lit.triangles();
        let all = [simple.triangles() + windows, detailed.triangles() + windows];
        Some((facades, all))
    }

    /// The buildings that are a `kind` or have a part that is, by their places in the map.
    fn all_of(terrain: &Terrain, kind: PremisesKind) -> Vec<usize> {
        let is = |p: Option<Premises>| p.is_some_and(|p| p.kind == kind);
        (terrain.buildings.iter().enumerate())
            .filter(
                |(i, b)| match b.shape.map(|s| &terrain.shapes[s as usize]) {
                    Some(s) => s.building == *i && s.parts.iter().any(|p| is(p.premises)),
                    None => is(b.premises),
                },
            )
            .map(|(i, _)| i)
            .collect()
    }

    /// The map without what's a `kind`: those look as their `BuildingKind`.
    fn without(kind: PremisesKind) -> Terrain {
        let mut terrain = Terrain::baked();
        let other = |p: Option<Premises>| p.filter(|p| p.kind != kind);
        let mut buildings = terrain.buildings.to_vec();
        for b in &mut buildings {
            b.premises = other(b.premises);
        }
        terrain.buildings = buildings.into();
        let mut shapes = terrain.shapes.to_vec();
        for p in shapes.iter_mut().flat_map(|s| &mut s.parts) {
            p.premises = other(p.premises);
        }
        terrain.shapes = shapes.into();
        terrain
    }

    /// Every works' hall of the map: its panes, doors and office in their places, the doors the
    /// way the map says, no window but an office's, sheet metal under a metal roof, few lit;
    /// as cheap as they are without.
    #[test]
    fn every_works_hall_looks_like_one() {
        let (terrain, plain) = (Terrain::baked(), without(PremisesKind::Works));
        let buildings = Buildings::new(&terrain);
        let built = |p| buildings.neighbours.built(&terrain, p);
        let site = Site {
            terrain: &terrain,
            built: &built,
        };
        let (mut cost, mut before) = ([0; 2], [0; 2]);
        // Halls; with a front, a door the map tells; with an office, roller doors, panes; lit.
        let mut n = [0; 7];
        for i in all_of(&terrain, PremisesKind::Works) {
            let id = terrain.buildings[i].id;
            let (f, all) = drawn(&terrain, &buildings, i).unwrap();
            let (_, other) = drawn(&plain, &buildings, i).unwrap();
            for k in 0..2 {
                cost[k] += all[k];
                before[k] += other[k];
            }
            in_place(&f, &site, id);
            let works = |k: usize| {
                let part = f.part(&f.walls[k]);
                part.premises.filter(|p| p.kind == PremisesKind::Works)
            };
            for w in f.windows.iter().filter(|w| works(w.place.wall).is_some()) {
                let of = f.offices.iter().find(|o| o.wall == w.place.wall);
                let (u, _) = sides(&w.place);
                assert!(of.is_some_and(|o| u[0] > o.u[0] && u[1] < o.u[1]), "{id}");
            }
            for g in &f.gates {
                if let Some(p) = works(g.wall) {
                    let way = p.door.unwrap();
                    assert!(
                        f.walls[g.wall].out.dot(way) > 0.8,
                        "{id}: a door off its way"
                    );
                }
            }
            for o in &f.offices {
                let way = works(o.wall).unwrap().front.unwrap();
                assert!(
                    f.walls[o.wall].out.dot(way) > 0.97,
                    "{id}: an office off its way"
                );
            }
            for p in &f.panes {
                let w = &f.walls[p.wall];
                let ground = w.ground(&site, (p.u[0] + p.u[1]) / 2.0);
                assert!(p.y[0] - ground > 1.5 && p.u[1] - p.u[0] > 2.0, "{id}");
                assert!(w.length >= 7.0 && works(p.wall).is_some(), "{id}");
            }
            let of = |p: &&Part| p.premises.is_some_and(|p| p.kind == PremisesKind::Works);
            for p in f.parts.iter().filter(of) {
                assert!(p.kind != BuildingKind::Barn && p.look.style.age.is_none());
            }
            let has = |way: fn(&Premises) -> Option<Vec2>| {
                f.parts
                    .iter()
                    .filter(of)
                    .any(|p| p.premises.as_ref().and_then(way).is_some())
            };
            let found = [
                true,
                has(|p| p.front),
                has(|p| p.door),
                !f.offices.is_empty(),
                f.gates.iter().any(|g| works(g.wall).is_some()),
                !f.panes.is_empty(),
                f.panes.iter().any(|p| p.lit),
            ];
            n = std::array::from_fn(|k| n[k] + usize::from(found[k]));
        }
        println!("halls, with front, door, office, roller doors, panes, lit: {n:?}");
        println!("triangles (simple, detailed): {cost:?}, plain {before:?}");
        let [halls, front, door, office, gates, panes, lit] = n;
        assert!(halls >= 150, "{n:?}");
        assert!(office * 10 >= front * 9 && office <= front, "{n:?}");
        assert!(gates * 20 >= door * 19 && panes * 20 >= halls * 19, "{n:?}");
        assert!(lit >= 5 && lit * 4 < halls, "{n:?}");
        assert!(cost[0] <= before[0] * 5 / 4 && cost[1] <= before[1] * 5 / 4);
    }

    /// Every village shop of the map: its windows and door in their places to its street, the
    /// house else what it is without: its upper windows, its age, a door of its own.
    #[test]
    fn every_village_shop_is_a_house_with_a_shop_window() {
        let (terrain, plain) = (Terrain::baked(), without(PremisesKind::VillageShop));
        let buildings = Buildings::new(&terrain);
        let built = |p| buildings.neighbours.built(&terrain, p);
        let site = Site {
            terrain: &terrain,
            built: &built,
        };
        let (mut cost, mut before) = ([0; 2], [0; 2]);
        let (mut shops, mut glazed) = (0, 0);
        for i in all_of(&terrain, PremisesKind::VillageShop) {
            let id = terrain.buildings[i].id;
            let (f, all) = drawn(&terrain, &buildings, i).unwrap();
            let (g, other) = drawn(&plain, &buildings, i).unwrap();
            for k in 0..2 {
                cost[k] += all[k];
                before[k] += other[k];
            }
            shops += 1;
            glazed += usize::from(!f.fronts.is_empty());
            in_place(&f, &site, id);
            village(&f, &site, id);
            let upper = |f: &Facades| -> Vec<(usize, [i32; 2])> {
                (f.windows.iter().filter(|w| w.storey > 0))
                    .map(|w| {
                        let mm = [w.place.along, w.place.sill].map(|v| (v * 1e3).round() as i32);
                        (w.place.wall, mm)
                    })
                    .collect()
            };
            assert_eq!(upper(&f), upper(&g), "{id}: other windows upstairs");
            assert_eq!(f.door.is_some(), g.door.is_some(), "{id}: its own door");
            for (p, q) in f.parts.iter().zip(&g.parts) {
                assert!(p.look.wall == q.look.wall && p.look.skin == q.look.skin);
                assert_eq!(p.look.style.age, q.look.style.age, "{id}");
            }
        }
        println!("{glazed} of {shops} village shops; {cost:?}, plain {before:?}");
        assert!(
            shops >= 20 && glazed * 10 >= shops * 9,
            "{glazed} of {shops}"
        );
        assert!(cost[0] <= before[0] * 5 / 4 && cost[1] <= before[1] * 5 / 4);
    }

    /// That each front of a house's is a village shop's as it should be: towards its street,
    /// one or two windows at a low sill, its door on the ground, all under the next floor.
    fn village(f: &Facades, site: &Site, id: u64) {
        for front in &f.fronts {
            let w = &f.walls[front.wall];
            let part = f.part(w);
            assert!(front.village && part.street.is_some_and(|s| w.out.dot(s) > 0.9));
            let bays = front.bays();
            assert!((1..=2).contains(&bays.len()), "{id}: {bays:?}");
            for [u0, u1] in bays {
                let high = front.y[1] - front.y[0];
                assert!((1.3..2.4).contains(&(u1 - u0)) && high > 1.19, "{id}");
                let ground = w.ground(site, (u0 + u1) / 2.0);
                assert!((0.4..1.3).contains(&(front.y[0] - ground)), "{id}");
            }
            let door = front.entrance.unwrap();
            let sill = door.sill - w.ground(site, door.along);
            assert!(sill.abs() < 0.4 && door.size.y > 1.9, "{id}: {sill}");
            assert!(front.band.unwrap() < part.floor + part.storey, "{id}");
        }
    }

    /// On a box, flat and on slopes: a hall has its panes, its doors the way told and its
    /// office towards the front, on one wall with the doors too; a village house its shop
    /// window to the street and its own door; each differs from one that's neither, and
    /// neither is heavy.
    #[test]
    fn halls_and_village_shops_stand_on_slopes_too() {
        let hall = [[-20.0, -9.0], [20.0, -9.0], [20.0, 9.0], [-20.0, 9.0]].map(Vec2::from);
        let home = [[-7.0, -5.0], [7.0, -5.0], [7.0, 5.0], [-7.0, 5.0]].map(Vec2::from);
        for slope in [0.0, 0.02, 0.05, 0.12] {
            let mut terrain = Terrain::flat();
            terrain.set_heights(|x, _| slope * x);
            let site = Site {
                terrain: &terrain,
                built: &|_| false,
            };
            for id in 0..30 {
                for (kind, of, outline, door) in [
                    (PremisesKind::Works, BuildingKind::Hall, &hall, Vec2::X),
                    (PremisesKind::Works, BuildingKind::Plain, &hall, Vec2::Y),
                    (
                        PremisesKind::VillageShop,
                        BuildingKind::House,
                        &home,
                        Vec2::X,
                    ),
                    (
                        PremisesKind::VillageShop,
                        BuildingKind::Plain,
                        &home,
                        Vec2::X,
                    ),
                ] {
                    let what = format!("{kind:?} {of:?} {id} at {slope}");
                    let mut b = building(of, outline, id);
                    let plain = House::of(&terrain, &b, &|_| None).unwrap();
                    let mut other = HouseMesh::default();
                    plain.shell(&mut other, false);
                    b.premises = Some(Premises {
                        kind,
                        front: Some(Vec2::Y),
                        door: Some(door),
                    });
                    let house = House::of(&terrain, &b, &|_| None).unwrap();
                    let f = &house.facades;
                    in_place(f, &site, id);
                    let (mut simple, mut detailed) = <(HouseMesh, HouseMesh)>::default();
                    house.shell(&mut simple, false);
                    house.shell(&mut detailed, true);
                    house.details(&mut detailed);
                    if kind == PremisesKind::VillageShop {
                        village(f, &site, id);
                        // (Where the ground falls little enough.)
                        assert!(slope > 0.05 || f.fronts.len() == 1, "{what}");
                        assert!(f.door.is_some(), "{what}");
                        assert!(f.fronts.iter().all(|s| f.walls[s.wall].out.y > 0.99));
                        assert!(f.offices.is_empty() && f.panes.is_empty(), "{what}");
                        assert!(slope > 0.05 || simple.positions != other.positions);
                        let more = simple.triangles() as i32 - other.triangles() as i32;
                        assert!(more <= 20, "{what}: {more} more");
                        continue;
                    }
                    f.no_homes_on_shops(id);
                    assert!(f.door.is_none() && f.fronts.is_empty(), "{what}");
                    assert_ne!(simple.positions, other.positions, "{what}");
                    assert!(slope > 0.05 || !f.gates.is_empty(), "{what}");
                    assert!(slope > 0.05 || f.offices.len() == 1, "{what}");
                    assert!(slope > 0.05 || !f.panes.is_empty(), "{what}");
                    for g in &f.gates {
                        assert!(f.walls[g.wall].out.dot(door) > 0.99, "{what}");
                    }
                    for o in &f.offices {
                        assert!(f.walls[o.wall].out.y > 0.99, "{what}");
                    }
                    let (simple, all) = (simple.triangles(), detailed.triangles());
                    assert!(simple < 60 && all < 400, "{what}: {simple} {all}");
                }
            }
        }
    }
}
