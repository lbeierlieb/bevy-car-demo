//! An experiment, off by default: the villages' ground (built-up land, front gardens and
//! farms' yards) read from the aerial photo as paved, gravel or lawn, drawn over the
//! photo for judging. Set `BAKE_SURFACES` to `<out>,<x>,<z>,<metres>` (map metres, the
//! window's north-west corner and side; several `;` apart) to have the bake draw, per
//! window, `<out>-photo.png` (the photo, 40 cm a pixel), `<out>-surfaces.png` (the
//! classes over it: paved red, gravel yellow, lawn green; hatched where the photo can't
//! see and a rule decided) and `<out>-today.png` (the classes as baked now, flat).
//! `BAKE_SURFACES_APPLY=1` also writes the classes into the map inside the windows
//! (paved as `PAVED`, gravel as `YARD`; lawn keeps its class).
//!
//! - **Seen**: a village cell (`RESIDENTIAL`, `LAWN`, `YARD`, or unmapped in a plot) not
//!   under a house, a crown or hedge (`ROOM` round them) or a road is classed by its 5 × 5
//!   pixels of 40 cm (`look`): green ones are plants, grey ones and the blue of a
//!   shadow on paving are paving, light beige ones gravel; black ones don't count, and a
//!   cell mostly of none of these (soil, roofs' lean) is unseen.
//! - **Cleaned**: a majority over 3 × 3 cells (`SMOOTH` passes), then any patch smaller
//!   than `LEAST` cells takes the class most round it.
//! - **Ruled**: drives and paths to doors (the plots') are paved; the cells the photo
//!   can't see take their seen neighbours' class (most of them, `FILL` steps), in a
//!   farm's plot the plot's seen class other than lawn (gravel if none); what's left is
//!   lawn.

use std::collections::HashMap;

use crate::class;
use crate::plots::{Drive, Plot};
use crate::roads::{Road, RoadKind};
use crate::{CELL, Point};

/// A seen class's patch smaller than this (cells, 4 m² each) goes.
const LEAST: usize = 3;
/// Majority passes.
const SMOOTH: usize = 2;
/// An unseen cell takes its neighbours' class from this far at most (cells).
const FILL: usize = 6;
/// The photo's pixel (m) and a tile's pixels along it.
const PIXEL: f64 = 0.4;
const TILE_PIXELS: usize = 2500;
/// Houses, crowns and hedges hide this far round them (m): eaves, the photo's lean.
const ROOM: f64 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Not the villages' ground (fields, woods, lots…).
    Other,
    House,
    Road,
    Paved,
    Gravel,
    Lawn,
    /// The photo can't see it (yet).
    Unseen,
}

/// What the map round the windows holds.
pub struct Map<'a> {
    /// The frame's centre in UTM.
    pub centre: Point,
    pub lo: Point,
    pub cells: (usize, usize),
    pub houses: Vec<&'a [Point]>,
    /// Crowns (middle, radius) and hedges (line, half width).
    pub crowns: Vec<(Point, f64)>,
    pub hedges: Vec<(&'a [Point], f64)>,
    pub roads: &'a [Road],
    pub drives: Vec<&'a Drive>,
    pub plots: &'a [Plot],
}

fn village(c: u8) -> bool {
    matches!(c, class::RESIDENTIAL | class::LAWN | class::YARD)
}

/// A pixel's kind: 0 dark, 1 plant, 2 grey (paving), 3 beige (gravel), 4 else.
fn pixel(p: [u8; 3]) -> u8 {
    let [r, g, b] = p.map(i32::from);
    let lum = (r + g + b) / 3;
    let spread = r.max(g).max(b) - r.min(g).min(b);
    if lum < 55 {
        0
    } else if (g > r + 2 && 2 * g - r - b > 14) || (g - b >= 30 && g + 12 >= r && lum < 190) {
        // Green, or the yellow of dry grass.
        1
    } else if spread < 18 || (spread < 26 && lum > 150 && b >= g - 6) || (b > r + 5 && b + 3 >= g) {
        // Grey, or the blue of a shadow on paving.
        2
    } else if r + 3 >= g && g >= b && r - b < 42 && g - b < 30 && lum > 140 {
        3
    } else {
        4
    }
}

/// A cell's class from its pixels (`None`: too few lit ones).
fn look(pixels: &[[u8; 3]]) -> Option<Kind> {
    let mut n = [0usize; 5];
    for &p in pixels {
        n[usize::from(pixel(p))] += 1;
    }
    let lit = pixels.len() - n[0];
    if lit * 2 < pixels.len() {
        return None;
    }
    let share = |i: usize| n[i] as f64 / lit as f64;
    Some(if share(1) >= 0.4 {
        Kind::Lawn
    } else if share(2) >= 0.45 && share(2) >= share(3) {
        Kind::Paved
    } else if share(3) >= 0.4 {
        Kind::Gravel
    } else if share(2) + share(3) >= 0.6 {
        if share(2) >= share(3) {
            Kind::Paved
        } else {
            Kind::Gravel
        }
    } else {
        // Soil, beds, the lean of a roof: unseen.
        return None;
    })
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dz * dz;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dz)
}

fn bbox(points: &[Point]) -> (Point, Point) {
    points.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

/// The photo's pixels round a window, by tile.
struct Pixels {
    tiles: HashMap<(i64, i64), Vec<u8>>,
}

impl Pixels {
    fn read(centre: Point, lo: Point, hi: Point) -> Result<Self, crate::Error> {
        let km = |v: f64| (v / 1000.0).floor() as i64;
        let mut tiles = HashMap::new();
        for e in km(centre.0 + lo.0)..=km(centre.0 + hi.0) {
            for n in km(centre.1 - hi.1)..=km(centre.1 - lo.1) {
                tiles.insert((e, n), crate::photo::pixels((e, n))?);
            }
        }
        Ok(Self { tiles })
    }

    /// The pixel at UTM (e, n).
    fn at(&self, (e, n): Point) -> [u8; 3] {
        let tile = ((e / 1000.0).floor() as i64, (n / 1000.0).floor() as i64);
        let Some(rgb) = self.tiles.get(&tile) else {
            return [0, 0, 0];
        };
        let x = ((e - tile.0 as f64 * 1000.0) / PIXEL) as usize;
        let y = (((tile.1 + 1) as f64 * 1000.0 - n) / PIXEL) as usize;
        let i = (y.min(TILE_PIXELS - 1) * TILE_PIXELS + x.min(TILE_PIXELS - 1)) * 3;
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    }
}

/// Runs the experiment for each window `BAKE_SURFACES` names (see the module's head).
pub fn experiment(map: &Map, classes: &mut [u8], spec: &str) -> Result<(), crate::Error> {
    let apply = std::env::var("BAKE_SURFACES_APPLY").is_ok_and(|v| v == "1");
    for spec in spec.split(';') {
        let parts: Vec<&str> = spec.split(',').collect();
        let [out, x, z, side] = parts[..] else {
            return Err("BAKE_SURFACES is <out>,<x>,<z>,<metres>".into());
        };
        let (x, z, side): (f64, f64, f64) = (x.parse()?, z.parse()?, side.parse()?);
        window(map, classes, out, (x, z), side, apply)?;
    }
    Ok(())
}

fn window(
    map: &Map,
    classes: &mut [u8],
    out: &str,
    (x0, z0): Point,
    side: f64,
    apply: bool,
) -> Result<(), crate::Error> {
    let (cells_x, cells_z) = map.cells;
    let gx0 = ((x0 - map.lo.0) / CELL).floor().max(0.0) as usize;
    let gz0 = ((z0 - map.lo.1) / CELL).floor().max(0.0) as usize;
    let n = (side / CELL).round() as usize;
    let (w, h) = (n.min(cells_x - gx0), n.min(cells_z - gz0));
    let middle = |i: usize, j: usize| {
        (
            map.lo.0 + ((gx0 + i) as f64 + 0.5) * CELL,
            map.lo.1 + ((gz0 + j) as f64 + 0.5) * CELL,
        )
    };
    let (lo, hi) = (
        (map.lo.0 + gx0 as f64 * CELL, map.lo.1 + gz0 as f64 * CELL),
        (
            map.lo.0 + (gx0 + w) as f64 * CELL,
            map.lo.1 + (gz0 + h) as f64 * CELL,
        ),
    );
    let pixels = Pixels::read(map.centre, lo, hi)?;
    let utm = |p: Point| (map.centre.0 + p.0, map.centre.1 - p.1);
    let near = |(a, b): (Point, Point), room: f64| {
        a.0 - room < hi.0 && b.0 + room > lo.0 && a.1 - room < hi.1 && b.1 + room > lo.1
    };
    let houses: Vec<(&[Point], (Point, Point))> = (map.houses.iter())
        .map(|o| (*o, bbox(o)))
        .filter(|&(_, b)| near(b, 0.0))
        .collect();
    let roads: Vec<&Road> = (map.roads.iter())
        .filter(|r| r.kind != RoadKind::Water && near(bbox(&r.points), r.width))
        .collect();
    let drives: Vec<Vec<Point>> = (map.drives.iter())
        .map(|d| d.corners())
        .filter(|c| near(bbox(c), 0.0))
        .collect();
    let plots: Vec<&Plot> = (map.plots.iter())
        .filter(|p| near(bbox(&p.ring.iter().map(|r| r.0).collect::<Vec<_>>()), 0.0))
        .collect();
    let farms: Vec<&Plot> = plots.iter().copied().filter(|p| p.farm).collect();
    let crowns: Vec<(Point, f64)> = (map.crowns.iter().copied())
        .filter(|&(c, r)| near((c, c), r + ROOM))
        .collect();
    let hedges: Vec<(&[Point], f64)> = (map.hedges.iter().copied())
        .filter(|&(l, half)| near(bbox(l), half + ROOM))
        .collect();
    let edge = |o: &[Point], p: Point| {
        (0..o.len()).any(|i| to_segment(p, o[i], o[(i + 1) % o.len()]) <= ROOM)
    };

    // What each cell is: seen, or what hides it.
    let mut kinds = vec![Kind::Other; w * h];
    let mut ruled = vec![false; w * h];
    let mut farm_of = vec![None; w * h];
    for j in 0..h {
        for i in 0..w {
            let k = (gz0 + j) * cells_x + gx0 + i;
            let p = middle(i, j);
            let cell = &mut kinds[j * w + i];
            if houses.iter().any(|(o, b)| {
                p.0 >= b.0.0
                    && p.0 <= b.1.0
                    && p.1 >= b.0.1
                    && p.1 <= b.1.1
                    && crate::terrain::inside(o, p)
            }) {
                *cell = Kind::House;
                continue;
            }
            if roads.iter().any(|r| {
                r.points
                    .windows(2)
                    .any(|s| to_segment(p, s[0], s[1]) <= r.width / 2.0)
            }) {
                *cell = Kind::Road;
                continue;
            }
            if !village(classes[k]) && !(classes[k] == 0 && plots.iter().any(|f| f.holds(p, 0.0))) {
                continue;
            }
            farm_of[j * w + i] = farms.iter().position(|f| f.holds(p, 0.0));
            if drives.iter().any(|d| crate::terrain::inside(d, p)) {
                *cell = Kind::Paved;
                ruled[j * w + i] = true;
                continue;
            }
            let hidden = houses.iter().any(|(o, b)| {
                p.0 >= b.0.0 - ROOM
                    && p.0 <= b.1.0 + ROOM
                    && p.1 >= b.0.1 - ROOM
                    && p.1 <= b.1.1 + ROOM
                    && edge(o, p)
            }) || crowns
                .iter()
                .any(|&(c, r)| (p.0 - c.0).hypot(p.1 - c.1) <= r + ROOM)
                || hedges.iter().any(|&(l, half)| {
                    l.windows(2)
                        .any(|s| to_segment(p, s[0], s[1]) <= half + ROOM)
                });
            if hidden {
                *cell = Kind::Unseen;
                continue;
            }
            let mut px = Vec::with_capacity(25);
            for v in 0..5 {
                for u in 0..5 {
                    let q = (
                        p.0 - CELL / 2.0 + (f64::from(u) + 0.5) * PIXEL,
                        p.1 - CELL / 2.0 + (f64::from(v) + 0.5) * PIXEL,
                    );
                    px.push(pixels.at(utm(q)));
                }
            }
            *cell = look(&px).unwrap_or(Kind::Unseen);
        }
    }
    let seen_class = |k: Kind| matches!(k, Kind::Paved | Kind::Gravel | Kind::Lawn);
    let index = |k: Kind| match k {
        Kind::Paved => 0,
        Kind::Gravel => 1,
        _ => 2,
    };
    let of = [Kind::Paved, Kind::Gravel, Kind::Lawn];
    // The majority over 3 × 3 (the ruled cells stay).
    for _ in 0..SMOOTH {
        let before = kinds.clone();
        for j in 0..h {
            for i in 0..w {
                let own = before[j * w + i];
                if !seen_class(own) || ruled[j * w + i] {
                    continue;
                }
                let mut votes = [0usize; 3];
                for v in j.saturating_sub(1)..(j + 2).min(h) {
                    for u in i.saturating_sub(1)..(i + 2).min(w) {
                        let c = before[v * w + u];
                        if seen_class(c) {
                            votes[index(c)] += 1;
                        }
                    }
                }
                let best = (0..3).max_by_key(|&c| (votes[c], c == index(own))).unwrap();
                if votes[best] > votes[index(own)] {
                    kinds[j * w + i] = of[best];
                }
            }
        }
    }
    // Small patches take the class most round them.
    let mut label = vec![usize::MAX; w * h];
    let mut patches: Vec<(Vec<usize>, [usize; 3])> = Vec::new();
    for start in 0..w * h {
        if label[start] != usize::MAX || !seen_class(kinds[start]) || ruled[start] {
            continue;
        }
        let kind = kinds[start];
        let (mut stack, mut cells, mut round) = (vec![start], Vec::new(), [0usize; 3]);
        label[start] = patches.len();
        while let Some(c) = stack.pop() {
            cells.push(c);
            let (i, j) = (c % w, c / w);
            let around = [
                (i > 0).then(|| c - 1),
                (i + 1 < w).then(|| c + 1),
                (j > 0).then(|| c - w),
                (j + 1 < h).then(|| c + w),
            ];
            for d in around.into_iter().flatten() {
                if kinds[d] == kind && !ruled[d] {
                    if label[d] == usize::MAX {
                        label[d] = patches.len();
                        stack.push(d);
                    }
                } else if seen_class(kinds[d]) {
                    round[index(kinds[d])] += 1;
                }
            }
        }
        patches.push((cells, round));
    }
    for (cells, round) in &patches {
        if cells.len() < LEAST && round.iter().any(|&r| r > 0) {
            let best = (0..3).max_by_key(|&c| round[c]).unwrap();
            for &c in cells {
                kinds[c] = of[best];
            }
        }
    }
    // A farm's unseen cells: its seen class other than lawn, gravel if none.
    let mut farm_votes = vec![[0usize; 3]; farms.len()];
    for c in 0..w * h {
        if let Some(f) = farm_of[c]
            && seen_class(kinds[c])
            && !ruled[c]
        {
            farm_votes[f][index(kinds[c])] += 1;
        }
    }
    for c in 0..w * h {
        if kinds[c] == Kind::Unseen
            && let Some(f) = farm_of[c]
        {
            let v = farm_votes[f];
            kinds[c] = if v[0] > v[1] {
                Kind::Paved
            } else {
                Kind::Gravel
            };
            ruled[c] = true;
        }
    }
    // The other unseen cells from their neighbours, else lawn.
    for _ in 0..FILL {
        let before = kinds.clone();
        for c in (0..w * h).filter(|&c| before[c] == Kind::Unseen) {
            let (i, j) = (c % w, c / w);
            let mut votes = [0usize; 3];
            let around = [
                (i > 0).then(|| c - 1),
                (i + 1 < w).then(|| c + 1),
                (j > 0).then(|| c - w),
                (j + 1 < h).then(|| c + w),
            ];
            for d in around.into_iter().flatten() {
                if seen_class(before[d]) {
                    votes[index(before[d])] += 1;
                }
            }
            if votes.iter().any(|&v| v > 0) {
                kinds[c] = of[(0..3).max_by_key(|&v| (votes[v], v == 2)).unwrap()];
                ruled[c] = true;
            }
        }
    }
    for c in 0..w * h {
        if kinds[c] == Kind::Unseen {
            kinds[c] = Kind::Lawn;
            ruled[c] = true;
        }
    }

    // The pictures.
    let per = (CELL / PIXEL).round() as usize;
    let (pw, ph) = (w * per, h * per);
    let mut photo = vec![0u8; pw * ph * 3];
    for y in 0..ph {
        for x in 0..pw {
            let p = (
                lo.0 + (x as f64 + 0.5) * PIXEL,
                lo.1 + (y as f64 + 0.5) * PIXEL,
            );
            photo[(y * pw + x) * 3..][..3].copy_from_slice(&pixels.at(utm(p)));
        }
    }
    crate::canopy::png(&format!("{out}-photo.png"), pw, ph, &photo)?;
    let mut over = photo.clone();
    for y in 0..ph {
        for x in 0..pw {
            let c = (y / per) * w + x / per;
            let colour: [u8; 3] = match kinds[c] {
                Kind::Paved => [235, 30, 30],
                Kind::Gravel => [255, 215, 0],
                Kind::Lawn => [20, 200, 40],
                _ => continue,
            };
            // Ruled cells hatched: every other diagonal stripe left clear.
            if ruled[c] && (x + y) % 6 < 3 {
                continue;
            }
            let at = &mut over[(y * pw + x) * 3..][..3];
            for i in 0..3 {
                at[i] = ((u16::from(at[i]) * 45 + u16::from(colour[i]) * 55) / 100) as u8;
            }
        }
    }
    crate::canopy::png(&format!("{out}-surfaces.png"), pw, ph, &over)?;
    let mut today = vec![0u8; w * h * 3];
    for j in 0..h {
        for i in 0..w {
            let k = (gz0 + j) * cells_x + gx0 + i;
            let colour = match kinds[j * w + i] {
                Kind::House => [60, 60, 60],
                Kind::Road => [200, 200, 200],
                _ => match classes[k] {
                    class::PAVED => [235, 30, 30],
                    class::YARD => [255, 215, 0],
                    class::LAWN => [20, 200, 40],
                    class::RESIDENTIAL => [120, 170, 90],
                    0 => [150, 175, 130],
                    class::FARMLAND..=class::GREEN_CROP => [200, 180, 120],
                    class::MEADOW => [90, 150, 70],
                    class::FOREST | class::SCRUB => [30, 80, 30],
                    _ => [140, 140, 160],
                },
            };
            today[(j * w + i) * 3..][..3].copy_from_slice(&colour);
        }
    }
    crate::canopy::png(&format!("{out}-today.png"), w, h, &today)?;

    let mut counts = [[0usize; 3]; 2];
    for c in 0..w * h {
        if seen_class(kinds[c]) {
            counts[usize::from(ruled[c])][index(kinds[c])] += 1;
        }
    }
    eprintln!(
        "surfaces {out}: seen paved {}, gravel {}, lawn {}; ruled paved {}, gravel {}, lawn {} (cells){}",
        counts[0][0],
        counts[0][1],
        counts[0][2],
        counts[1][0],
        counts[1][1],
        counts[1][2],
        if apply { "; applied to the map" } else { "" }
    );
    if apply {
        for j in 0..h {
            for i in 0..w {
                let k = (gz0 + j) * cells_x + gx0 + i;
                if !village(classes[k]) && classes[k] != 0 {
                    continue;
                }
                classes[k] = match kinds[j * w + i] {
                    Kind::Paved => class::PAVED,
                    Kind::Gravel => class::YARD,
                    _ => classes[k],
                };
            }
        }
    }
    Ok(())
}
