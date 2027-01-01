//! A shop in a village house (`PremisesKind::VillageShop`): the house stays what it is, but its
//! ground floor towards the street has one or two shop windows with a low sill and a glazed
//! door between or beside them, under a narrow plain band or an awning.
//!
//! It's a glass front as the big shops' (`premises::Front`), placed before all else on the
//! walls: the house's own door, windows, boxes and shutters keep off it
//! (`Facades::place_door`, `on_front`). Under the first floor's beams and windows; where the
//! ground floor has no room for it the house has none.

use super::facade::{Facades, MARGIN, Opening, Site, lift, sides};
use super::premises::{Front, SHOP_DOOR, band};
use super::*;

/// The walls beside a front at the house's corners, what the house's own door needs beside it,
/// and the walls between the windows and the shop's door (m).
const CORNER: f32 = 0.5;
const OWN_DOOR: f32 = 2.3;
pub(super) const PIER: f32 = 0.28;
/// One shop window: how wide at least and most, how high at least and most, its sill over the
/// ground (m).
pub(super) const WINDOW: Vec2 = Vec2::new(1.35, 2.3);
pub(super) const HIGH: Vec2 = Vec2::new(1.2, 1.95);
const SILL: f32 = 0.5;
/// The ground falls no more than this along it (m).
pub(super) const FALL: f32 = 0.6;
/// The band's height with the wall under it, and how far it stays under the next floor (m).
const BAND: f32 = 0.5;
const UNDER: f32 = 0.16;
/// An awning's depth and its fall (m), the share of shops with one.
const AWNING: Vec2 = Vec2::new(0.9, 0.4);
const AWNINGS: f32 = 0.45;

impl Facades<'_> {
    /// The village shops' fronts, each on the longest wall of its part facing its street that
    /// has room.
    pub(super) fn place_village_shops(&mut self, site: &Site) {
        for p in 0..self.parts.len() {
            let Some(way) = self.parts[p].street else {
                continue;
            };
            let mut walls: Vec<usize> = (0..self.walls.len())
                .filter(|&k| {
                    let w = &self.walls[k];
                    w.part == p && w.footed && w.out.dot(way) > 0.9
                })
                .collect();
            walls.sort_by(|&a, &b| self.walls[b].length.total_cmp(&self.walls[a].length));
            let found = walls.iter().find_map(|&k| self.village_shop(site, k));
            self.fronts.extend(found);
        }
    }

    /// A shop's front in wall `k`: two windows with room beside for the house's door, else
    /// two, else one.
    fn village_shop(&self, site: &Site, k: usize) -> Option<Front> {
        let room = self.walls[k].length - 2.0 * CORNER;
        let one = |w: f32| w + PIER + SHOP_DOOR.x;
        let two = |w: f32| 2.0 * (w + PIER) + SHOP_DOOR.x;
        let first = roll(self.building, 55) < 0.5;
        let (near, middle) = (if first { 0.0 } else { 1.0 }, 0.5);
        // (How many windows, how wide the whole may be, where along the wall first.)
        let plans = [
            (2, room - OWN_DOOR, near),
            (2, room, middle),
            (1, room - OWN_DOOR, near),
            (1, room, middle),
        ];
        plans.iter().find_map(|&(windows, room_for, at)| {
            let (least, most) = match windows {
                1 => (one(WINDOW.x), one(WINDOW.y)),
                _ => (two(WINDOW.x), two(WINDOW.y)),
            };
            let wide = room_for.min(most);
            if wide < least {
                return None;
            }
            // From the place wanted to the other ones there are.
            let slack = room - wide;
            [at, 1.0 - at, 0.5, 0.25, 0.75].iter().find_map(|t| {
                let from = CORNER + slack * t;
                // (One window's door towards the wall's middle.)
                let door = match windows {
                    1 if *t > 0.5 || *t == 0.5 && first => from + SHOP_DOOR.x / 2.0,
                    1 => from + wide - SHOP_DOOR.x / 2.0,
                    _ => from + wide / 2.0,
                };
                self.village_front(site, k, [from, from + wide], door)
            })
        })
    }

    /// The front from and to `u` along wall `k` with its door's middle at `door`, if the wall
    /// and the ground are right for it.
    fn village_front(&self, site: &Site, k: usize, u: [f32; 2], door: f32) -> Option<Front> {
        let w = &self.walls[k];
        let part = self.part(w);
        let n = ((u[1] - u[0]) / 0.8).ceil() as usize;
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for i in 0..=n {
            let at = u[0].lerp(u[1], i as f32 / n as f32);
            let before = w.start + w.along * at;
            if [0.5, 1.2]
                .iter()
                .any(|out| (site.built)(before + w.out * *out))
            {
                return None;
            }
            let ground = w.ground(site, at);
            (low, high) = (low.min(ground), high.max(ground));
        }
        if high - low > FALL {
            return None;
        }
        let under = w.top_over(u)? - MARGIN - 0.05;
        let most = (part.floor + part.storey - UNDER).min(under);
        let foot = high.max(part.low + 0.3) + SILL;
        let head = (most - BAND).min(foot + HIGH.y);
        let sill = w.ground(site, door).max(part.low + 0.3);
        let tall = SHOP_DOOR.y.min(head - 0.05 - sill);
        if head - foot < HIGH.x || tall < 1.95 {
            return None;
        }
        let over = [u[0], (u[0] + u[1]) / 2.0, u[1]]
            .map(|at| w.start + w.along * at + w.out * (AWNING.x + 0.3))
            .iter()
            .all(|&p| !site.terrain.on_road_for_cars(p) && !(site.built)(p));
        Some(Front {
            wall: k,
            u,
            y: [foot, head],
            band: Some(head + BAND),
            entrance: Some(Opening {
                wall: k,
                along: door,
                sill,
                size: Vec2::new(SHOP_DOOR.x, tall),
            }),
            lit: self.open_late(),
            pane: 1.6,
            bay: 0,
            village: true,
            awning: over && roll(self.building, 56) < AWNINGS,
        })
    }

    /// The band or the awning over a village shop's front, and its door's leaf.
    pub(super) fn village_shell(&self, mesh: &mut FlatMesh, f: &Front) {
        let wall = &self.walls[f.wall];
        let style = &self.part(wall).look.style;
        if let Some(e) = &f.entrance {
            let (u, y) = sides(e);
            wall.rect(mesh, u, y, lift::FRAME, style.frame);
        }
        let Some(top) = f.band else {
            return;
        };
        let colour = band(&|salt| roll(self.building, salt));
        let u = [f.u[0] - 0.1, f.u[1] + 0.1];
        if !f.awning {
            wall.rect(mesh, u, [f.y[1] + 0.12, top], lift::SHUTTER, colour);
            return;
        }
        // The cloth from the wall down and out, its edge hanging, its two ends, its underside.
        let (out, low) = (AWNING.x, top - AWNING.y);
        let side = wall.along.extend(0.0).xzy();
        let cloth = [
            (u[0], top, 0.0),
            (u[1], top, 0.0),
            (u[1], low, out),
            (u[0], low, out),
        ]
        .map(|(u, y, l)| wall.at(u, y, l));
        quad(mesh, cloth, colour, Vec3::Y);
        quad(mesh, cloth, shade(colour, 0.6), Vec3::NEG_Y);
        wall.rect(mesh, u, [low - 0.16, low], out, shade(colour, 1.25));
        for (u, way) in [(u[0], -side), (u[1], side)] {
            let end = [(top, 0.0), (low, out), (low, 0.0)].map(|(y, l)| wall.at(u, y, l));
            mesh.facing(end, colour, way);
        }
    }

    /// The frames of a village shop's windows and door.
    pub(super) fn village_details(&self, mesh: &mut FlatMesh, f: &Front) {
        let wall = &self.walls[f.wall];
        let style = &self.part(wall).look.style;
        for [u0, u1] in f.bays() {
            let rim = ([u0 - 0.09, u1 + 0.09], [f.y[0] - 0.09, f.y[1] + 0.09]);
            wall.rect(mesh, rim.0, rim.1, lift::FRAME, style.frame);
            if u1 - u0 > 1.9 {
                let m = (u0 + u1) / 2.0;
                wall.rect(mesh, [m - 0.035, m + 0.035], f.y, lift::OVER, style.frame);
            }
            let sill = [f.y[0] - 0.17, f.y[0] - 0.09];
            wall.rect(mesh, rim.0, sill, 0.08, style.sill_stone);
        }
    }
}
