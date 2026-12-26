//! The roofs' tones, measured in the aerial photo: what a roof's faces show, sorted into a
//! handful of tones (`format::looks`) the game draws in its own colours.
//!
//! - A face is sampled every `STEP`, `RIM` in from its edges, where the photo shows it: a
//!   roof stands off its place by its height times the photo's lean there
//!   (`surfaces::Seen::lean`).
//! - The flights differ in haze and light (some lie bluish): the darkest shadows of the
//!   photo's tile are taken off (the haze's own light), then a colour is measured against
//!   the paved roads round the roof. A face's own light (its slope against the flight's
//!   sun) is taken out too.
//! - Pixels in deep shadow, plants (the infrared) and solar panels (dark and bluish) don't
//!   count; the rest's median decides (`tone_of`). A roof with too few pixels left, or
//!   whose pixels don't agree, is unsure.
//! - An unsure roof takes a sure one's tone (`settle`): of another part under the same
//!   outline, else what most of the nearest `NEIGHBOURS` roofs of its sort have.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::format::looks;
use crate::geometry::{bounds, inside, ring_distance};
use crate::shapes::newell;
use crate::surfaces::{Photo, threads, tiles_of};
use crate::{Error, Point};

/// A face is sampled this far apart, this far in from its edges (m).
const STEP: f64 = 0.4;
const RIM: f64 = 0.7;
/// Where the flights' sun stood (towards it: east, south, up), and the share of the light
/// that comes from all the sky: fitted over the map's opposing roof faces.
const SUN: [f64; 3] = [0.25, 0.433, 0.866];
const SKY: f64 = 0.2;
/// The least of a face's light taken out (against a level face's).
const LEAST_LIGHT: f64 = 0.3;
/// Shadow: darker than this share of the roads; a plant's index (near infrared against red).
const SHADOW: f64 = 0.13;
const PLANTS: f64 = 0.25;
/// Solar panels: bluer than red by this share of their brightness, and darker than this.
const PANEL_BLUE: f64 = 0.12;
const PANEL_DARK: f64 = 0.75;
/// This many pixels at least tell a roof's tone, this share of them agreeing with it on red
/// or not.
const PIXELS: usize = 12;
const AGREE: f64 = 0.6;
/// The roads round a roof its colours are measured against: this many samples at least,
/// from cells this big (m) out to this many cells away.
const ROAD_SAMPLES: usize = 150;
const ROAD_CELL: f64 = 250.0;
const ROAD_CELLS: i64 = 6;
/// Without a road near (as the photo's roads mostly are).
const ROAD: [f64; 3] = [193.0, 190.0, 179.0];
/// Redder than this against green is clay (`tone_of`'s limits).
const CLAY: f64 = 0.08;
/// An unsure roof looks at this many of the nearest sure ones, this near at most (m).
const NEIGHBOURS: usize = 7;
const NEIGHBOUR_REACH: f64 = 250.0;

/// A roof to look at: its faces' points (x, z, height over the ground).
pub struct Roof {
    pub faces: Vec<Vec<[f64; 3]>>,
}

impl Roof {
    fn middle(&self) -> Point {
        let (mut sum, mut n) = ((0.0, 0.0), 0.0f64);
        for p in self.faces.iter().flatten() {
            sum = (sum.0 + p[0], sum.1 + p[1]);
            n += 1.0;
        }
        (sum.0 / n.max(1.0), sum.1 / n.max(1.0))
    }

    /// Its mean pitch by the faces' areas (degrees).
    fn pitch(&self) -> f64 {
        let (mut sum, mut all) = (0.0, 0.0);
        for f in &self.faces {
            let n = newell(f);
            let size = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            sum += (n[2].abs() / size).acos().to_degrees() * size;
            all += size;
        }
        sum / f64::max(all, 1e-9)
    }
}

/// What the photo measures against at a place: the haze's own light, the roads' colour.
#[derive(Clone, Copy)]
struct Reference {
    haze: [f64; 3],
    road: [f64; 3],
}

/// The tone of a colour measured against the roads' (1: as bright as they are), on a roof
/// of this mean `pitch` (degrees).
fn tone_of(c: [f64; 3], pitch: f64) -> u8 {
    let light = (c[0] + c[1] + c[2]) / 3.0;
    let red = (c[0] - c[1]) / light.max(1e-3);
    match (red, light) {
        (0.5.., _) | (0.3.., 0.62..) => looks::RED,
        (0.3.., _) => looks::WEATHERED,
        (0.17.., 0.72..) => looks::WEATHERED,
        (0.17.., _) => looks::BROWN,
        (CLAY.., 0.8..) => looks::WEATHERED,
        (CLAY.., _) => looks::BROWN,
        (_, 1.05..) if pitch < 27.0 => looks::METAL,
        (_, 0.82..) => looks::GREY,
        _ => looks::DARK,
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    values[values.len() / 2]
}

fn middle_colour(pixels: &[[f64; 3]]) -> [f64; 3] {
    std::array::from_fn(|k| median(&mut pixels.iter().map(|c| c[k]).collect::<Vec<_>>()))
}

/// A roof's tone, if the photo tells it.
fn look(
    roof: &Roof,
    photo: &Photo,
    utm: &dyn Fn(Point) -> Point,
    lean: Point,
    by: Reference,
) -> Option<u8> {
    let mut pixels: Vec<[f64; 3]> = Vec::new();
    for face in &roof.faces {
        let n = newell(face);
        let size = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
        let n = n.map(|v| v / size * if n[2] < 0.0 { -1.0 } else { 1.0 });
        if n[2] < 0.15 {
            continue;
        }
        let sun = (n[0] * SUN[0] + n[1] * SUN[1] + n[2] * SUN[2]).max(0.0);
        let light = ((SKY + sun) / (SKY + SUN[2])).max(LEAST_LIGHT);
        let ring: Vec<Point> = face.iter().map(|p| (p[0], p[1])).collect();
        let (lo, hi) = bounds(&ring);
        let cells = |a: f64, b: f64| ((b - a) / STEP).ceil() as usize;
        for i in 0..cells(lo.0, hi.0) {
            for j in 0..cells(lo.1, hi.1) {
                let p = (
                    lo.0 + (i as f64 + 0.5) * STEP,
                    lo.1 + (j as f64 + 0.5) * STEP,
                );
                if !inside(&ring, p) || ring_distance(&ring, p) < RIM {
                    continue;
                }
                let q = face[0];
                let h = q[2] - ((p.0 - q[0]) * n[0] + (p.1 - q[1]) * n[1]) / n[2];
                let Some(c) = photo.nearest(utm((p.0 + lean.0 * h, p.1 + lean.1 * h))) else {
                    continue;
                };
                let c = c.map(f64::from);
                let clear: [f64; 3] = std::array::from_fn(|k| {
                    (c[k] - by.haze[k]) / (by.road[k] - by.haze[k]).max(20.0)
                });
                let mean = (clear[0] + clear[1] + clear[2]) / 3.0;
                if mean > SHADOW && (c[3] - c[0]) / (c[3] + c[0] + 1.0) < PLANTS {
                    pixels.push(clear.map(|v| v / light));
                }
            }
        }
    }
    let bare: Vec<[f64; 3]> = (pixels.iter())
        .filter(|c| {
            let mean = (c[0] + c[1] + c[2]) / 3.0;
            !(c[2] - c[0] > PANEL_BLUE * mean && mean < PANEL_DARK)
        })
        .copied()
        .collect();
    if bare.len() >= PIXELS.max(pixels.len() / 5) {
        pixels = bare;
    }
    if pixels.len() < PIXELS {
        return None;
    }
    let clay = |c: &[f64; 3]| c[0] - c[1] > CLAY * (c[0] + c[1] + c[2]) / 3.0;
    let colour = middle_colour(&pixels);
    let agree = pixels.iter().filter(|c| clay(c) == clay(&colour)).count();
    (agree as f64 >= AGREE * pixels.len() as f64).then(|| tone_of(colour, roof.pitch()))
}

/// The haze over a tile: the median of its darkest pixels (the half to one and a half
/// percent darkest of one every 2 m), a little less.
fn haze(photo: &Photo, (e, n): (i64, i64)) -> [f64; 3] {
    let mut all: Vec<[f64; 3]> = Vec::with_capacity(250_000);
    for i in 0..500 {
        for j in 0..500 {
            let p = (
                e as f64 * 1000.0 + f64::from(i) * 2.0 + 1.0,
                n as f64 * 1000.0 + f64::from(j) * 2.0 + 1.0,
            );
            all.extend(photo.nearest(p).map(|c| [c[0], c[1], c[2]].map(f64::from)));
        }
    }
    if all.len() < 1000 {
        return [32.0, 36.0, 27.0];
    }
    all.sort_by(|a, b| {
        (a[0] + a[1] + a[2])
            .total_cmp(&(b[0] + b[1] + b[2]))
            .then(a[0].total_cmp(&b[0]))
            .then(a[1].total_cmp(&b[1]))
    });
    let n = all.len() as f64;
    middle_colour(&all[(n * 0.005) as usize..(n * 0.015) as usize]).map(|v| v * 0.9)
}

/// Every roof's tone where the photo tells it, tile by tile. `roads`: points down the
/// middle of paved roads.
pub fn tones(
    roofs: &[Roof],
    roads: &[Point],
    centre: Point,
    lean: &(dyn Fn(Point) -> Point + Sync),
) -> Result<Vec<Option<u8>>, Error> {
    let utm = |p: Point| (centre.0 + p.0, centre.1 - p.1);
    let km = |v: f64| (v / 1000.0).floor() as i64;
    let mut by_tile: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (k, r) in roofs
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.faces.is_empty())
    {
        let u = utm(r.middle());
        // (Row by row: the tiles beside stay in memory.)
        by_tile.entry((km(u.1), km(u.0))).or_default().push(k);
    }
    let cell = |u: Point| {
        (
            (u.0 / ROAD_CELL).floor() as i64,
            (u.1 / ROAD_CELL).floor() as i64,
        )
    };
    let mut road_cells: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
    for &p in roads {
        let u = utm(p);
        road_cells.entry(cell(u)).or_default().push(u);
    }
    let mut out: Vec<Option<u8>> = vec![None; roofs.len()];
    let mut photo = Photo::default();
    for (&(n, e), list) in &by_tile {
        let mut tiles = BTreeSet::from([(e, n)]);
        for &k in list {
            for p in roofs[k].faces.iter().flatten() {
                let u = utm((p[0], p[1]));
                tiles_of((u.0 - 5.0, u.1 - 5.0), (u.0 + 5.0, u.1 + 5.0), &mut tiles);
            }
        }
        photo.hold(&tiles)?;
        let haze = haze(&photo, (e, n));
        // The roads' colour round a cell of this tile, from the tile's own roads.
        let mut references: HashMap<(i64, i64), Reference> = HashMap::new();
        for &k in list {
            let (cx, cz) = cell(utm(roofs[k].middle()));
            references.entry((cx, cz)).or_insert_with(|| {
                let mut found: Vec<[f64; 3]> = Vec::new();
                for reach in 1..=ROAD_CELLS {
                    found.clear();
                    for x in cx - reach..=cx + reach {
                        for z in cz - reach..=cz + reach {
                            let points = road_cells.get(&(x, z)).map_or(&[][..], Vec::as_slice);
                            found.extend(
                                (points.iter())
                                    .filter(|u| (km(u.0), km(u.1)) == (e, n))
                                    .filter_map(|&u| photo.nearest(u))
                                    .map(|c| [c[0], c[1], c[2]].map(f64::from))
                                    // (Not in a shadow.)
                                    .filter(|c| c[0] + c[1] + c[2] > 270.0),
                            );
                        }
                    }
                    if found.len() >= ROAD_SAMPLES {
                        break;
                    }
                }
                Reference {
                    haze,
                    road: if found.len() >= ROAD_SAMPLES / 3 {
                        middle_colour(&found)
                    } else {
                        ROAD
                    },
                }
            });
        }
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<(usize, Option<u8>)>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..threads() {
                scope.spawn(|| {
                    while let Some(&k) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let at = roofs[k].middle();
                        let tone = look(
                            &roofs[k],
                            &photo,
                            &utm,
                            lean(at),
                            references[&cell(utm(at))],
                        );
                        results.lock().unwrap().push((k, tone));
                    }
                });
            }
        });
        for (k, tone) in results.into_inner().unwrap() {
            out[k] = tone;
        }
    }
    Ok(out)
}

/// A roof for `settle`: where it is, the building it's part of, its sort (homes, farm
/// buildings, …: alike within one), its tone if the photo told it.
#[derive(Clone, Copy)]
pub struct Told {
    pub at: Point,
    pub building: usize,
    pub sort: u8,
    pub tone: Option<u8>,
}

/// Every roof's tone: its own, else its building's (of the same sort first), else what most
/// of the nearest sure ones of its sort have, else 0 (none near: the game picks).
pub fn settle(roofs: &[Told]) -> Vec<u8> {
    let cell = |p: Point| ((p.0 / 50.0).floor() as i64, (p.1 / 50.0).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut same: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, r) in roofs.iter().enumerate().filter(|(_, r)| r.tone.is_some()) {
        grid.entry(cell(r.at)).or_default().push(k);
        same.entry(r.building).or_default().push(k);
    }
    let far = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1);
    (roofs.iter())
        .map(|r| {
            if let Some(tone) = r.tone {
                return tone;
            }
            let of_building = (same.get(&r.building).into_iter().flatten()).min_by(|&&a, &&b| {
                let key = |k: usize| (roofs[k].sort != r.sort, far(roofs[k].at, r.at));
                key(a).0.cmp(&key(b).0).then(key(a).1.total_cmp(&key(b).1))
            });
            if let Some(&k) = of_building {
                return roofs[k].tone.unwrap_or_default();
            }
            let (cx, cz) = cell(r.at);
            let reach = (NEIGHBOUR_REACH / 50.0) as i64;
            let mut near: Vec<(f64, usize)> = (cx - reach..=cx + reach)
                .flat_map(|x| (cz - reach..=cz + reach).map(move |z| (x, z)))
                .flat_map(|c| grid.get(&c).into_iter().flatten().copied())
                .filter(|&k| roofs[k].sort == r.sort)
                .map(|k| (far(roofs[k].at, r.at), k))
                .filter(|&(d, _)| d <= NEIGHBOUR_REACH)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            near.truncate(NEIGHBOURS);
            let mut votes = [0usize; looks::TONES];
            for &(_, k) in &near {
                votes[usize::from(roofs[k].tone.unwrap_or_default())] += 1;
            }
            // (The nearest one's of two as common.)
            let most = votes.iter().copied().max().unwrap_or_default();
            (near.iter())
                .filter_map(|&(_, k)| roofs[k].tone)
                .find(|&t| votes[usize::from(t)] == most)
                .unwrap_or_default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_sort_into_tones() {
        assert_eq!(tone_of([1.1, 0.7, 0.55], 40.0), looks::RED);
        assert_eq!(tone_of([0.95, 0.75, 0.7], 40.0), looks::WEATHERED);
        assert_eq!(tone_of([0.6, 0.5, 0.45], 40.0), looks::BROWN);
        assert_eq!(tone_of([0.9, 0.9, 0.92], 40.0), looks::GREY);
        assert_eq!(tone_of([0.6, 0.6, 0.65], 40.0), looks::DARK);
        assert_eq!(tone_of([1.2, 1.2, 1.2], 8.0), looks::METAL);
    }

    #[test]
    fn an_unsure_roof_follows_its_building_then_its_neighbours() {
        let told = |x: f64, building, sort, tone| Told {
            at: (x, 0.0),
            building,
            sort,
            tone,
        };
        let roofs = [
            told(0.0, 0, 0, Some(looks::RED)),
            told(5.0, 0, 1, None),
            told(10.0, 1, 0, Some(looks::DARK)),
            told(20.0, 2, 0, Some(looks::DARK)),
            told(12.0, 3, 0, None),
            told(14.0, 4, 1, None),
        ];
        let tones = settle(&roofs);
        assert_eq!(tones[1], looks::RED);
        assert_eq!(tones[4], looks::DARK);
        assert_eq!(tones[5], looks::NO_TONE);
    }
}
