//! The villages' ground at half a metre (`format::village`): per full-detail chunk with
//! village land on it a layer of classes (asphalt, pavers, gravel, lawn, soil) read from
//! the aerial photo (`photo.rs`: the DOP40's colours and the CIR40's near infrared, the
//! same flight); the game drives on it (`Terrain::village_surface`).
//!
//! Two steps: what the photo shows (`seen`) is worked out before the plots, which follow
//! it (`plots.rs`, `gardens.rs`: borders, front gardens, drives, farmyards); the layers
//! (`layers`) take it on the village land at the end and fill in the rest by rule.
//!
//! - **Seen** (`seen`), on every chunk of the map with built-up land or a house within
//!   `PLOT_REACH`:
//!   - **The roofs' lean**: the photo isn't true ortho, a roof lies off its footprint
//!     away from the camera, by its height times a lean (m per m) that changes slowly
//!     over the photo. Per `BLOCK` square of it the lean that best lays the survey's
//!     footprints (true places, their eaves' heights) on the photo's edges (`lean`); a
//!     block with too few houses takes the map's median. Each house's footprint swept
//!     along its lean up to its ridge (and `ROOM` round) hides the ground; so do crowns
//!     and hedges swept up to their tops, and roads (not the ground's) and parking lots
//!     aren't looked at.
//!   - **Classed** per cell from the photo there (`classify`): plants by the NDVI (dry
//!     lawn too); the rest against the asphalt of the roads over the photo's tile
//!     (`Reference`: the photo's light differs over the map; a reference per chunk made
//!     chunk-sized steps): in a shadow (darker than `SHADE` of it) unseen; as light, as
//!     warm and no rougher, asphalt; warmer and not darker, gravel; brown with a little
//!     green, soil; else pavers. Asphalt and pavers look much alike from above: the split
//!     is a guess.
//!   - **Cleaned**: a majority over 3 × 3 (`SMOOTH` passes), then a patch smaller than
//!     `LEAST` takes the class most round it.
//!
//!   `Seen::class` answers a point's class, `None` where unseen, hidden, a road or a house.
//! - **Village land** (`layers`): built-up land (`RESIDENTIAL`: residential, farmyards,
//!   commercial, industrial, retail; the gardens' `LAWN` and `YARD`), and unmapped land
//!   or meadow in a plot or within `NEAR` of a building; never a parking lot (it has its
//!   own surface). Its cells take the class seen.
//! - **Ruled**: hidden and unseen cells take the class of the nearest seen one within
//!   `FILL`, else gravel in a farm's plot, else lawn; drives and paths to doors are their
//!   kind's (`drives`).
//!
//! Each chunk is worked out in a window `MARGIN` wider all round, so a chunk's border
//! sees what's beyond it, against its tile's asphalt (chunks go tile by tile, `look`
//! then `see`). Deterministic: per chunk from the inputs alone.
//!
//! `BAKE_SURFACES=<out>,<x>,<z>,<metres>` (map metres, the window's north-west corner and
//! side; several `;` apart) draws, per window, `<out>-photo.png` (the photo, 25 cm a
//! pixel, the survey's footprints in cyan and laid along their lean in magenta),
//! `<out>-surfaces.png` (the classes over it: asphalt red, pavers blue, gravel yellow,
//! lawn green, soil magenta; hatched where a rule decided; houses and roads left out),
//! `<out>-ndvi.png`, and `<out>-before.png` and `<out>-after.png` (the bake's own fences
//! by rule alone and as baked, and the drives, over the photo: `Map::before`,
//! `Map::after`); `BAKE_SURFACES_ONLY=1` works out only their chunks (seconds, for
//! tuning; the map written is then no good).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::format::{class, village};
use crate::plots::Plot;
use crate::roads::{Road, RoadKind};
use crate::{CELL, CHUNK_CELLS, Error, Point};

const SUB: usize = village::SUB;
/// A layer cell's side (m).
const HALF: f64 = CELL / SUB as f64;
/// A chunk's layer cells along a side.
const N: usize = CHUNK_CELLS * SUB;
/// The window round a chunk (cells).
const MARGIN: usize = 16;
const W: usize = N + 2 * MARGIN;
/// Unmapped land or meadow this near a building is the village's (m; at most the
/// window's margin).
const NEAR: f64 = 8.0;
/// The photo is read where a house is this near (m): as far as a plot reaches from it
/// (`plots.rs`: its outbuildings, `REAR` and `REAR_MORE`, `SIDE`).
const PLOT_REACH: f64 = 24.0;
/// Round what hides the ground (m): eaves, blur.
const ROOM: f64 = 0.5;
/// The photo's pixel (m) and a tile's pixels along a side.
const PIXEL: f64 = 0.4;
const TILE_PIXELS: usize = 2500;
/// The squares of the photo with a lean each (m).
const BLOCK: f64 = 250.0;
/// The leans tried (m per m of height): up to `LEAN_MOST` each way in `LEAN_STEP`s, then
/// round the best in `LEAN_FINE`s.
const LEAN_MOST: i32 = 15;
const LEAN_STEP: f64 = 0.02;
const LEAN_FINE: f64 = 0.004;
/// A block needs this many survey houses for a lean of its own; it uses its tallest
/// `LEAN_HOUSES_MOST`.
const LEAN_HOUSES: usize = 4;
const LEAN_HOUSES_MOST: usize = 80;
/// Eaves lower than this (m) show too little lean to measure it by.
const LEAN_EAVES: f64 = 3.0;
/// Edges are read this far either side of a footprint's line (m).
const EDGE_SIDE: f64 = 0.6;
/// Majority passes, and the least patch (cells, a quarter m² each) kept.
const SMOOTH: usize = 2;
const LEAST: usize = 8;
/// An unseen cell takes the nearest seen class within this many cells.
const FILL: u32 = 24;

/// Plants: an NDVI from here (dry lawn is about 0.3, the driest 0.2; gravel, paving and
/// roofs under 0.1).
const PLANTS: f32 = 0.17;
/// Soil: a little green (NDVI from here), browner and darker than the roads' asphalt.
const SOIL_NDVI: f32 = 0.09;
/// Dried-up grass, where the parcel map is traced (`Sight::traced`): a trace of green left in
/// the NDVI from here (the roads and paving stay under 0.04) and yellowish: greener than red
/// and blue are together by this share of the brightness.
const DRY_NDVI: f32 = 0.05;
const DRY_GREEN: f32 = 0.025;
/// Too dark to tell (the sum of red, green and blue, and the near infrared).
const DARK_SUM: f32 = 120.0;
const DARK_NIR: f32 = 45.0;
/// Not a plant and darker than this share of the roads' asphalt: in a shadow.
const SHADE: f32 = 0.7;

/// A house as it hides the ground: its footprint (local metres), its eaves' and its
/// ridge's height over the ground (m), whether it's the survey's (its place and heights
/// are true: those measure the lean).
pub struct House {
    pub ring: Vec<Point>,
    pub eaves: f64,
    pub ridge: f64,
    pub survey: bool,
}

/// What the photo is read with (`seen`).
pub struct Sight<'a> {
    /// The frame's centre in UTM.
    pub centre: Point,
    /// The rectangle round the chunks: its lower corner, cells, chunks.
    pub lo: Point,
    pub cells: (usize, usize),
    pub chunks: (usize, usize),
    /// Whether a chunk (of the rectangle) is on the map.
    pub on_map: &'a (dyn Fn(usize) -> bool + Sync),
    /// The land use (before the gardens) and the cells under parking lots.
    pub classes: &'a [u8],
    pub lots: &'a [bool],
    pub houses: Vec<House>,
    /// Crowns: middle, radius, height (m).
    pub crowns: Vec<(Point, f64, f64)>,
    /// Hedges: line, half width, height (m).
    pub hedges: Vec<(&'a [Point], f64, f64)>,
    pub roads: &'a [Road],
    /// Whether the parcel map is traced at a point: its gardens' and greens' dry grass is
    /// told from soil and paving there.
    pub traced: &'a (dyn Fn(Point) -> bool + Sync),
}

/// What the layers are made with (`layers`), beside what's seen.
pub struct Map<'a> {
    /// The rectangle round the chunks: its lower corner, cells, chunks.
    pub lo: Point,
    pub cells: (usize, usize),
    pub chunks: (usize, usize),
    /// Whether a chunk (of the rectangle) is on the map at full detail.
    pub detail: &'a (dyn Fn(usize) -> bool + Sync),
    pub classes: &'a [u8],
    /// The cells under parking lots.
    pub lots: &'a [bool],
    /// Drives and paths to doors: outline and class (`village`).
    pub drives: Vec<(Vec<Point>, u8)>,
    pub plots: &'a [Plot],
    /// The ground where the parcels are traced: it goes before what's seen here.
    pub yards: Option<&'a crate::yards::Ground>,
    /// For the pictures (`BAKE_SURFACES`): lines drawn over the photo, by rule alone and
    /// as baked.
    pub before: Vec<Line>,
    pub after: Vec<Line>,
}

/// A line for the pictures, and its colour.
pub struct Line {
    pub points: Vec<Point>,
    pub colour: [u8; 3],
}

/// A border's bytes (`Layers::borders`).
pub const BORDER: usize = 5;

/// The layers: per chunk with one its cells packed (`format::village`), and what's worth
/// logging.
#[derive(Default)]
pub struct Layers {
    pub chunks: BTreeMap<usize, Vec<u8>>,
    /// The lines of its borders (`BORDER` bytes each: the cell in the layer (u16), the class
    /// beyond, the two ends) of a chunk with any.
    pub borders: BTreeMap<usize, Vec<u8>>,
    /// Cells per class (`village`), seen and ruled.
    pub seen: [usize; village::COUNT as usize],
    pub ruled: [usize; village::COUNT as usize],
}

// ---------------------------------------------------------------------------------------
// The photo.

/// A tile's pixels: RGB and near infrared, rows from north to south.
struct Tile {
    rgb: Vec<u8>,
    nir: Vec<u8>,
}

/// The photo's tiles at hand, by (e, n) km.
#[derive(Default)]
pub(crate) struct Photo {
    tiles: HashMap<(i64, i64), Arc<Tile>>,
}

impl Photo {
    /// Holds just these tiles (those not here yet read, on several threads).
    pub(crate) fn hold(&mut self, wanted: &BTreeSet<(i64, i64)>) -> Result<(), Error> {
        self.tiles.retain(|t, _| wanted.contains(t));
        let missing: Vec<(i64, i64)> = (wanted.iter())
            .filter(|t| !self.tiles.contains_key(t))
            .copied()
            .collect();
        let read: Mutex<Vec<((i64, i64), Result<Tile, String>)>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for &t in &missing {
                let read = &read;
                scope.spawn(move || {
                    let tile = (|| -> Result<Tile, Error> {
                        Ok(Tile {
                            rgb: crate::photo::pixels(t)?,
                            nir: crate::photo::infrared(t)?,
                        })
                    })()
                    .map_err(|e| e.to_string());
                    read.lock().unwrap().push((t, tile));
                });
            }
        });
        for (t, tile) in read.into_inner().unwrap() {
            self.tiles.insert(t, Arc::new(tile?));
        }
        Ok(())
    }

    /// The pixel in column `col` (east, from UTM 0) and row `row` (south, from UTM 0
    /// northwards negative): red, green, blue, near infrared.
    #[inline]
    fn pixel(&self, col: i64, row: i64) -> Option<[f32; 4]> {
        let per = TILE_PIXELS as i64;
        let (te, tn) = (col.div_euclid(per), -row.div_euclid(per) - 1);
        let tile = self.tiles.get(&(te, tn))?;
        let (x, y) = ((col - te * per) as usize, (row + (tn + 1) * per) as usize);
        let i = y * TILE_PIXELS + x;
        let rgb = &tile.rgb[i * 3..i * 3 + 3];
        Some([
            f32::from(rgb[0]),
            f32::from(rgb[1]),
            f32::from(rgb[2]),
            f32::from(tile.nir[i]),
        ])
    }

    /// The pixel UTM (e, n) is in.
    pub(crate) fn nearest(&self, (e, n): Point) -> Option<[f32; 4]> {
        self.pixel((e / PIXEL).floor() as i64, (-n / PIXEL).floor() as i64)
    }

    /// Its brightness (the sum of red, green and blue).
    fn light(&self, p: Point) -> Option<f32> {
        self.nearest(p).map(|c| c[0] + c[1] + c[2])
    }

    /// The photo at UTM (e, n), between its pixels.
    fn at(&self, (e, n): Point) -> Option<[f32; 4]> {
        let (u, v) = (e / PIXEL - 0.5, -n / PIXEL - 0.5);
        let (c, r) = (u.floor(), v.floor());
        let (fu, fv) = ((u - c) as f32, (v - r) as f32);
        let (c, r) = (c as i64, r as i64);
        let (a, b) = (self.pixel(c, r)?, self.pixel(c + 1, r)?);
        let (d, e) = (self.pixel(c, r + 1)?, self.pixel(c + 1, r + 1)?);
        Some(std::array::from_fn(|k| {
            (a[k] * (1.0 - fu) + b[k] * fu) * (1.0 - fv) + (d[k] * (1.0 - fu) + e[k] * fu) * fv
        }))
    }

    /// How rough the photo is round UTM (e, n): the spread of the brightness over the 3 × 3
    /// pixels round it.
    fn rough(&self, (e, n): Point) -> f32 {
        let (c, r) = ((e / PIXEL).floor() as i64, (-n / PIXEL).floor() as i64);
        let (mut sum, mut sq, mut count) = (0.0f32, 0.0f32, 0.0f32);
        for dr in -1..=1 {
            for dc in -1..=1 {
                if let Some(p) = self.pixel(c + dc, r + dr) {
                    let l = (p[0] + p[1] + p[2]) / 3.0;
                    sum += l;
                    sq += l * l;
                    count += 1.0;
                }
            }
        }
        if count < 2.0 {
            return 0.0;
        }
        let mean = sum / count;
        (sq / count - mean * mean).max(0.0).sqrt()
    }
}

/// The tiles (km) a UTM box reaches into.
pub(crate) fn tiles_of(lo: Point, hi: Point, into: &mut BTreeSet<(i64, i64)>) {
    let km = |v: f64| (v / 1000.0).floor() as i64;
    for e in km(lo.0)..=km(hi.0) {
        for n in km(lo.1)..=km(hi.1) {
            into.insert((e, n));
        }
    }
}

// ---------------------------------------------------------------------------------------
// Geometry.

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

fn bbox(points: impl IntoIterator<Item = Point>) -> (Point, Point) {
    points.into_iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

/// Whether segments a–b and c–d cross.
fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

/// Whether the segment a–b touches the ring (inside at an end, or crossing it).
fn segment_hits(ring: &[Point], a: Point, b: Point) -> bool {
    crate::terrain::inside(ring, a)
        || crate::terrain::inside(ring, b)
        || (0..ring.len()).any(|i| crosses(a, b, ring[i], ring[(i + 1) % ring.len()]))
}

// ---------------------------------------------------------------------------------------
// The lean.

/// Points along a survey house's footprint with their outward normals (UTM), its eaves.
struct Edges {
    points: Vec<(Point, Point)>,
    eaves: f64,
}

fn edges(house: &House, utm: &dyn Fn(Point) -> Point) -> Edges {
    let ring: Vec<Point> = house.ring.iter().map(|&p| utm(p)).collect();
    let n = ring.len();
    let area: f64 = (0..n)
        .map(|i| ring[i].0 * ring[(i + 1) % n].1 - ring[(i + 1) % n].0 * ring[i].1)
        .sum();
    let out = if area > 0.0 { 1.0 } else { -1.0 };
    let mut points = Vec::new();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len < 1.5 {
            continue;
        }
        // Counter-clockwise: the outside is on the right.
        let normal = ((b.1 - a.1) / len * out, -(b.0 - a.0) / len * out);
        let steps = (len / 0.5) as usize;
        for k in 1..steps {
            let t = k as f64 / steps as f64;
            points.push(((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), normal));
        }
    }
    Edges {
        points,
        eaves: house.eaves,
    }
}

/// How well the footprints, each moved by its eaves' height times `lean` (UTM), lie on
/// the photo's edges: the mean step in brightness across them.
fn fit(photo: &Photo, houses: &[Edges], lean: Point) -> f64 {
    let mut total = 0.0;
    for h in houses {
        let shift = (lean.0 * h.eaves, lean.1 * h.eaves);
        let (mut sum, mut count) = (0.0f64, 0usize);
        for &(p, n) in &h.points {
            let q = (p.0 + shift.0, p.1 + shift.1);
            let inner = photo.light((q.0 - n.0 * EDGE_SIDE, q.1 - n.1 * EDGE_SIDE));
            let outer = photo.light((q.0 + n.0 * EDGE_SIDE, q.1 + n.1 * EDGE_SIDE));
            if let (Some(a), Some(b)) = (inner, outer) {
                sum += f64::from((a - b).abs());
                count += 1;
            }
        }
        if count > 0 {
            total += sum / count as f64;
        }
    }
    total
}

/// The lean (UTM, m per m) that fits these houses best.
fn lean(photo: &Photo, houses: &[Edges]) -> Point {
    let mut best = (f64::MIN, (0.0, 0.0));
    for a in -LEAN_MOST..=LEAN_MOST {
        for b in -LEAN_MOST..=LEAN_MOST {
            let l = (f64::from(a) * LEAN_STEP, f64::from(b) * LEAN_STEP);
            let score = fit(photo, houses, l);
            if score > best.0 {
                best = (score, l);
            }
        }
    }
    let around = best.1;
    let k = (LEAN_STEP / LEAN_FINE).round() as i32;
    for a in -k..=k {
        for b in -k..=k {
            let l = (
                around.0 + f64::from(a) * LEAN_FINE,
                around.1 + f64::from(b) * LEAN_FINE,
            );
            let score = fit(photo, houses, l);
            if score > best.0 {
                best = (score, l);
            }
        }
    }
    best.1
}

// ---------------------------------------------------------------------------------------
// Classing.

/// What the asphalt of the roads looks like over a tile of the photo: its brightness (the
/// sum of red, green and blue) from the darkest tenth to the lightest, its median
/// warmth (red less blue) and roughness (`Photo::rough`) its three quarters keep under.
#[derive(Clone, Copy, Debug)]
struct Reference {
    dark: f32,
    light: f32,
    middle: f32,
    warm: f32,
    rough: f32,
}

/// Gerach's photo's roads, for a tile with too little asphalt seen.
const ASPHALT: Reference = Reference {
    dark: 470.0,
    light: 600.0,
    middle: 540.0,
    warm: 5.0,
    rough: 8.0,
};

/// A cell's class from the photo there (`None`: it can't be told); `dry` grass is told too.
fn classify(c: [f32; 4], rough: f32, asphalt: Reference, dry: bool) -> Option<u8> {
    let [r, g, b, nir] = c;
    let light = r + g + b;
    if light < DARK_SUM && nir < DARK_NIR {
        return None;
    }
    let ndvi = (nir - r) / (nir + r).max(1.0);
    if ndvi >= PLANTS {
        return Some(village::LAWN);
    }
    // In a shadow the colours lie (blue from the sky): unseen.
    if light < asphalt.middle * SHADE {
        return None;
    }
    if dry && ndvi >= DRY_NDVI && 2.0 * g - r - b >= DRY_GREEN * light {
        return Some(village::LAWN);
    }
    let warmer = r - b - asphalt.warm;
    if ndvi >= SOIL_NDVI && warmer > 12.0 && light < asphalt.middle - 20.0 {
        return Some(village::SOIL);
    }
    if warmer > 16.0 && light > asphalt.dark {
        return Some(village::GRAVEL);
    }
    let like = (asphalt.dark - 30.0..asphalt.light + 30.0).contains(&light);
    if like && warmer.abs() < 14.0 && rough < asphalt.rough * 1.4 {
        return Some(village::ASPHALT);
    }
    Some(village::PAVERS)
}

/// What a window cell is while it's worked out.
const OTHER: u8 = 0xff;
const UNSEEN: u8 = 0xfe;

/// What `Seen` holds per cell (a nibble): nothing worked out (`NONE`), a class
/// (`village`), or why none: hidden, in a shadow or too dark, on a road (or a parking
/// lot), under a house.
mod code {
    pub const NONE: u8 = 0;
    pub const UNSEEN: u8 = 6;
    pub const ROAD: u8 = 7;
    pub const HOUSE: u8 = 8;
}

fn is_class(k: u8) -> bool {
    (1..village::COUNT).contains(&k)
}

/// A chunk's north-west corner (local metres).
fn origin(lo: Point, chunks: (usize, usize), chunk: usize) -> Point {
    let size = CHUNK_CELLS as f64 * CELL;
    (
        lo.0 + (chunk % chunks.0) as f64 * size,
        lo.1 + (chunk / chunks.0) as f64 * size,
    )
}

/// A window cell's middle (local metres), the chunk's corner `x0`.
fn middle(x0: Point, i: usize, j: usize) -> Point {
    (
        x0.0 + (i as f64 - MARGIN as f64 + 0.5) * HALF,
        x0.1 + (j as f64 - MARGIN as f64 + 0.5) * HALF,
    )
}

/// Items near each chunk (by their box), for the chunks wanted.
fn by_chunk(
    lo: Point,
    chunks: (usize, usize),
    wanted: &BTreeSet<usize>,
    boxes: impl Iterator<Item = (Point, Point)>,
    reach: f64,
) -> HashMap<usize, Vec<u32>> {
    let size = CHUNK_CELLS as f64 * CELL;
    let (cx, cz) = chunks;
    let mut out: HashMap<usize, Vec<u32>> = HashMap::new();
    for (k, (a, b)) in boxes.enumerate() {
        let index = |v: f64, o: f64, count: usize| {
            ((v - o) / size).floor().clamp(0.0, count as f64 - 1.0) as usize
        };
        for z in index(a.1 - reach, lo.1, cz)..=index(b.1 + reach, lo.1, cz) {
            for x in index(a.0 - reach, lo.0, cx)..=index(b.0 + reach, lo.0, cx) {
                let c = z * cx + x;
                if wanted.contains(&c) {
                    out.entry(c).or_default().push(k as u32);
                }
            }
        }
    }
    out
}

/// Per chunk the items near it, by kind.
struct Near {
    houses: HashMap<usize, Vec<u32>>,
    crowns: HashMap<usize, Vec<u32>>,
    hedges: HashMap<usize, Vec<u32>>,
    roads: HashMap<usize, Vec<u32>>,
}

/// The window's cells (`W` × `W`) for each cell of which `f` is called with the
/// index range of the box `lo`..`hi` (local metres) clipped to it.
fn cells_in(x0: Point, lo: Point, hi: Point) -> Option<(usize, usize, usize, usize)> {
    let index = |v: f64, o: f64| ((v - o) / HALF + MARGIN as f64 - 0.5).floor();
    let (i0, i1) = (
        index(lo.0, x0.0).max(0.0),
        (index(hi.0, x0.0) + 1.0).min(W as f64 - 1.0),
    );
    let (j0, j1) = (
        index(lo.1, x0.1).max(0.0),
        (index(hi.1, x0.1) + 1.0).min(W as f64 - 1.0),
    );
    (i0 <= i1 && j0 <= j1).then_some((i0 as usize, i1 as usize, j0 as usize, j1 as usize))
}

/// A chunk's window made ready for the photo's classes: what's hidden, the houses, the
/// roads, and the photo on the roads' asphalt.
struct Looked {
    chunk: usize,
    kinds: Vec<u8>,
    hidden: Vec<bool>,
    road: Vec<bool>,
    house: Vec<bool>,
    /// The photo on its roads' asphalt (brightness, warmth, roughness).
    asphalt: Vec<[f32; 3]>,
}

fn look(
    sight: &Sight,
    photo: &Photo,
    leans: &dyn Fn(Point) -> Point,
    near: &Near,
    chunk: usize,
) -> Looked {
    let x0 = origin(sight.lo, sight.chunks, chunk);
    let utm = |p: Point| (sight.centre.0 + p.0, sight.centre.1 - p.1);
    let empty = Vec::new();
    let list = |m: &'_ HashMap<usize, Vec<u32>>| -> Vec<usize> {
        m.get(&chunk)
            .unwrap_or(&empty)
            .iter()
            .map(|&k| k as usize)
            .collect()
    };
    let (houses, crowns, hedges) = (list(&near.houses), list(&near.crowns), list(&near.hedges));
    let roads = list(&near.roads);

    // Houses (their footprints, and swept along their lean).
    let mut house = vec![false; W * W];
    let mut hidden = vec![false; W * W];
    for &h in &houses {
        let h = &sight.houses[h];
        let centre = bbox(h.ring.iter().copied());
        let middle_of = (
            (centre.0.0 + centre.1.0) / 2.0,
            (centre.0.1 + centre.1.1) / 2.0,
        );
        let l = leans(middle_of);
        let d = (l.0 * h.ridge, l.1 * h.ridge);
        let (lo, hi) = bbox(h.ring.iter().flat_map(|&p| [p, (p.0 + d.0, p.1 + d.1)]));
        let Some((i0, i1, j0, j1)) = cells_in(x0, lo, hi) else {
            continue;
        };
        for j in j0..=j1 {
            for i in i0..=i1 {
                let p = middle(x0, i, j);
                let k = j * W + i;
                if crate::terrain::inside(&h.ring, p) {
                    house[k] = true;
                    hidden[k] = true;
                } else if !hidden[k] && segment_hits(&h.ring, (p.0 - d.0, p.1 - d.1), p) {
                    hidden[k] = true;
                }
            }
        }
    }
    // `ROOM` round them.
    let room = (ROOM / HALF).round() as usize;
    let before = hidden.clone();
    for j in 0..W {
        for i in 0..W {
            if before[j * W + i] {
                continue;
            }
            let hit = (j.saturating_sub(room)..(j + room + 1).min(W)).any(|v| {
                (i.saturating_sub(room)..(i + room + 1).min(W)).any(|u| before[v * W + u])
            });
            hidden[j * W + i] = hit;
        }
    }

    // Crowns and hedges, swept up to their tops.
    for &c in &crowns {
        let (at, r, height) = sight.crowns[c];
        let l = leans(at);
        let top = (at.0 + l.0 * height, at.1 + l.1 * height);
        let reach = r + ROOM;
        let (lo, hi) = bbox([at, top]);
        let Some((i0, i1, j0, j1)) = cells_in(
            x0,
            (lo.0 - reach, lo.1 - reach),
            (hi.0 + reach, hi.1 + reach),
        ) else {
            continue;
        };
        for j in j0..=j1 {
            for i in i0..=i1 {
                if to_segment(middle(x0, i, j), at, top) <= reach {
                    hidden[j * W + i] = true;
                }
            }
        }
    }
    for &h in &hedges {
        let (line, half, height) = sight.hedges[h];
        let l = leans(line[0]);
        let shift = (l.0 * height / 2.0, l.1 * height / 2.0);
        let reach = half + ROOM + shift.0.hypot(shift.1);
        for s in line.windows(2) {
            let (a, b) = (
                (s[0].0 + shift.0, s[0].1 + shift.1),
                (s[1].0 + shift.0, s[1].1 + shift.1),
            );
            let (lo, hi) = bbox([a, b]);
            let Some((i0, i1, j0, j1)) = cells_in(
                x0,
                (lo.0 - reach, lo.1 - reach),
                (hi.0 + reach, hi.1 + reach),
            ) else {
                continue;
            };
            for j in j0..=j1 {
                for i in i0..=i1 {
                    if to_segment(middle(x0, i, j), a, b) <= reach {
                        hidden[j * W + i] = true;
                    }
                }
            }
        }
    }
    // Roads (not the ground), and their asphalt's middle (the reference).
    let mut road = vec![false; W * W];
    let mut asphalt = vec![false; W * W];
    for &r in &roads {
        let r = &sight.roads[r];
        if r.bridge || r.kind == RoadKind::Water {
            continue;
        }
        let core = r.kind == RoadKind::Asphalt && !r.path && !r.raised;
        for (s, w) in r.points.windows(2).zip(r.widths.windows(2)) {
            let half = w[0].max(w[1]) / 2.0;
            let (lo, hi) = bbox([s[0], s[1]]);
            let Some((i0, i1, j0, j1)) =
                cells_in(x0, (lo.0 - half, lo.1 - half), (hi.0 + half, hi.1 + half))
            else {
                continue;
            };
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let off = to_segment(middle(x0, i, j), s[0], s[1]);
                    if off <= half {
                        road[j * W + i] = true;
                        if core && off <= half - 1.0 {
                            asphalt[j * W + i] = true;
                        }
                    }
                }
            }
        }
    }

    // On the grid (parking lots are roads here: their own surface).
    let mut kinds = vec![OTHER; W * W];
    for j in 0..W {
        for i in 0..W {
            let p = middle(x0, i, j);
            let gx = ((p.0 - sight.lo.0) / CELL).floor();
            let gz = ((p.1 - sight.lo.1) / CELL).floor();
            if gx < 0.0 || gz < 0.0 || gx >= sight.cells.0 as f64 || gz >= sight.cells.1 as f64 {
                continue;
            }
            kinds[j * W + i] = UNSEEN;
            if sight.lots[gz as usize * sight.cells.0 + gx as usize] {
                road[j * W + i] = true;
            }
        }
    }

    // The asphalt's middles seen.
    let mut asphalt_seen = Vec::new();
    for k in (0..W * W).filter(|&k| asphalt[k] && !hidden[k]) {
        let at = utm(middle(x0, k % W, k / W));
        if let Some(c) = photo.at(at) {
            asphalt_seen.push([c[0] + c[1] + c[2], c[0] - c[2], photo.rough(at)]);
        }
    }
    Looked {
        chunk,
        kinds,
        hidden,
        road,
        house,
        asphalt: asphalt_seen,
    }
}

/// The asphalt over these chunks (`ASPHALT` with too little of it).
fn reference(looked: &[Looked]) -> Reference {
    let field = |k: usize| {
        let mut v: Vec<f32> = looked
            .iter()
            .flat_map(|p| &p.asphalt)
            .map(|a| a[k])
            .collect();
        v.sort_by(f32::total_cmp);
        v
    };
    let (lights, warms, roughs) = (field(0), field(1), field(2));
    if lights.len() < 1000 {
        return ASPHALT;
    }
    let at = |v: &[f32], share: usize| v[v.len() * share / 100];
    Reference {
        dark: at(&lights, 10),
        light: at(&lights, 90),
        middle: at(&lights, 50),
        warm: at(&warms, 50),
        rough: at(&roughs, 75),
    }
}

/// A looked-at chunk classed from the photo against `reference` and cleaned: its own
/// cells' codes, packed.
fn see(sight: &Sight, photo: &Photo, looked: Looked, reference: Reference) -> Vec<u8> {
    let Looked {
        chunk,
        mut kinds,
        hidden,
        road,
        house,
        ..
    } = looked;
    let x0 = origin(sight.lo, sight.chunks, chunk);
    let utm = |p: Point| (sight.centre.0 + p.0, sight.centre.1 - p.1);
    for k in 0..W * W {
        if kinds[k] != UNSEEN || hidden[k] || road[k] {
            continue;
        }
        let here = middle(x0, k % W, k / W);
        let p = utm(here);
        if let Some(c) = photo.at(p)
            && let Some(class) = classify(c, photo.rough(p), reference, (sight.traced)(here))
        {
            kinds[k] = class;
        }
    }
    // The majority over 3 × 3.
    for _ in 0..SMOOTH {
        let before = kinds.clone();
        for j in 0..W {
            for i in 0..W {
                let own = before[j * W + i];
                if !is_class(own) {
                    continue;
                }
                let mut votes = [0usize; village::COUNT as usize];
                for v in j.saturating_sub(1)..(j + 2).min(W) {
                    for u in i.saturating_sub(1)..(i + 2).min(W) {
                        let c = before[v * W + u];
                        if is_class(c) {
                            votes[usize::from(c)] += 1;
                        }
                    }
                }
                let best = (1..village::COUNT as usize)
                    .max_by_key(|&c| (votes[c], c == usize::from(own)))
                    .unwrap();
                if votes[best] > votes[usize::from(own)] {
                    kinds[j * W + i] = best as u8;
                }
            }
        }
    }
    // Small patches take the class most round them.
    let mut label = vec![u32::MAX; W * W];
    let mut stack = Vec::new();
    let mut cells = Vec::new();
    for start in 0..W * W {
        if label[start] != u32::MAX || !is_class(kinds[start]) {
            continue;
        }
        let kind = kinds[start];
        let mut round = [0usize; village::COUNT as usize];
        stack.clear();
        cells.clear();
        stack.push(start);
        label[start] = start as u32;
        while let Some(c) = stack.pop() {
            cells.push(c);
            let (i, j) = (c % W, c / W);
            let around = [
                (i > 0).then(|| c - 1),
                (i + 1 < W).then(|| c + 1),
                (j > 0).then(|| c - W),
                (j + 1 < W).then(|| c + W),
            ];
            for d in around.into_iter().flatten() {
                if kinds[d] == kind {
                    if label[d] == u32::MAX {
                        label[d] = start as u32;
                        stack.push(d);
                    }
                } else if is_class(kinds[d]) {
                    round[usize::from(kinds[d])] += 1;
                }
            }
        }
        if cells.len() < LEAST && round.iter().any(|&r| r > 0) {
            let best = (1..village::COUNT as usize)
                .max_by_key(|&c| round[c])
                .unwrap();
            for &c in &cells {
                kinds[c] = best as u8;
            }
        }
    }
    let mut out = vec![0u8; N * N / 2];
    for j in 0..N {
        for i in 0..N {
            let k = (j + MARGIN) * W + i + MARGIN;
            let c = if house[k] {
                code::HOUSE
            } else if road[k] {
                code::ROAD
            } else if is_class(kinds[k]) {
                kinds[k]
            } else if kinds[k] == UNSEEN {
                code::UNSEEN
            } else {
                code::NONE
            };
            out[(j * N + i) / 2] |= c << (4 * (i % 2));
        }
    }
    out
}

/// The class of a packed chunk's cell (a layer's, or `Seen`'s code).
fn unpack(layer: &[u8], i: usize, j: usize) -> u8 {
    layer[(j * N + i) / 2] >> (4 * (i % 2)) & 15
}

/// How the top of a narrow raised line of the survey's (`canopy.rs`' hedges) looks in
/// the photo, read along it every half metre where its top lies in the photo (laid along
/// the roofs' lean by its height): the medians of its NDVI, brightness (the sum of red,
/// green and blue) and warmth (red less blue). `country::wall` tells a hedge from a wall
/// by it.
#[derive(Clone, Copy, Debug)]
pub struct LineLook {
    pub ndvi: f32,
    pub light: f32,
    pub warm: f32,
}

fn line_look(
    photo: &Photo,
    utm: &dyn Fn(Point) -> Point,
    lean: Point,
    line: &[Point],
    height: f64,
) -> Option<LineLook> {
    let shift = (lean.0 * height, lean.1 * height);
    let (mut ndvi, mut light, mut warm) = (Vec::new(), Vec::new(), Vec::new());
    for w in line.windows(2) {
        let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        let steps = (len / 0.5).ceil() as usize;
        for k in 0..steps {
            let t = (k as f64 + 0.5) / steps as f64;
            let p = (
                w[0].0 + (w[1].0 - w[0].0) * t + shift.0,
                w[0].1 + (w[1].1 - w[0].1) * t + shift.1,
            );
            let Some(c) = photo.at(utm(p)) else {
                continue;
            };
            ndvi.push((c[3] - c[0]) / (c[3] + c[0]).max(1.0));
            light.push(c[0] + c[1] + c[2]);
            warm.push(c[0] - c[2]);
        }
    }
    if ndvi.len() < 4 {
        return None;
    }
    let median = |v: &mut Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    Some(LineLook {
        ndvi: median(&mut ndvi),
        light: median(&mut light),
        warm: median(&mut warm),
    })
}

/// What the photo shows round the villages (`seen`).
pub struct Seen {
    centre: Point,
    lo: Point,
    chunks: (usize, usize),
    /// Per chunk worked out its cells' codes (`code`), packed.
    cells: BTreeMap<usize, Vec<u8>>,
    /// The roofs' lean per block, and the median.
    leans: BTreeMap<(i64, i64), Point>,
    pub median_lean: Point,
    /// Blocks with a lean of their own, and blocks in all.
    pub blocks: (usize, usize),
    /// How the survey's hedges' tops look (`Sight::hedges`, by their place there).
    pub hedges: Vec<Option<LineLook>>,
    /// The survey's footprints and their eaves (for the pictures only).
    survey: Vec<(Vec<Point>, f64)>,
}

impl Seen {
    /// Nothing seen anywhere (no photo).
    pub fn none() -> Self {
        Self {
            centre: (0.0, 0.0),
            lo: (0.0, 0.0),
            chunks: (0, 0),
            cells: BTreeMap::new(),
            leans: BTreeMap::new(),
            median_lean: (0.0, 0.0),
            blocks: (0, 0),
            survey: Vec::new(),
            hedges: Vec::new(),
        }
    }

    /// The code (`code`) at a point.
    fn code(&self, p: Point) -> u8 {
        let size = CHUNK_CELLS as f64 * CELL;
        let (gx, gz) = (
            ((p.0 - self.lo.0) / size).floor(),
            ((p.1 - self.lo.1) / size).floor(),
        );
        if gx < 0.0 || gz < 0.0 || gx >= self.chunks.0 as f64 || gz >= self.chunks.1 as f64 {
            return code::NONE;
        }
        let chunk = gz as usize * self.chunks.0 + gx as usize;
        let Some(cells) = self.cells.get(&chunk) else {
            return code::NONE;
        };
        let x0 = origin(self.lo, self.chunks, chunk);
        let i = (((p.0 - x0.0) / HALF) as usize).min(N - 1);
        let j = (((p.1 - x0.1) / HALF) as usize).min(N - 1);
        unpack(cells, i, j)
    }

    /// The class the photo shows at a point (`village`), if it's seen there (not hidden,
    /// in a shadow, on a road or under a house).
    pub fn class(&self, p: Point) -> Option<u8> {
        let c = self.code(p);
        is_class(c).then_some(c)
    }

    /// The roofs' lean at a point (local metres of shift per metre of height).
    pub fn lean(&self, p: Point) -> Point {
        let u = (self.centre.0 + p.0, self.centre.1 - p.1);
        let block = ((u.0 / BLOCK).floor() as i64, (u.1 / BLOCK).floor() as i64);
        self.leans.get(&block).copied().unwrap_or(self.median_lean)
    }
}

pub(crate) fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// The pictures' windows (`BAKE_SURFACES`): their north-west corner and their far one.
fn windows() -> Vec<(Point, Point)> {
    let Ok(spec) = std::env::var("BAKE_SURFACES") else {
        return Vec::new();
    };
    (spec.split(';'))
        .filter_map(|s| {
            let v: Vec<f64> = s
                .split(',')
                .skip(1)
                .filter_map(|v| v.parse().ok())
                .collect();
            (v.len() == 3).then(|| ((v[0], v[1]), (v[0] + v[2], v[1] + v[2])))
        })
        .collect()
}

/// Keeps only the chunks the pictures' windows reach (`BAKE_SURFACES_ONLY=1`).
fn only_windows(lo: Point, chunks: (usize, usize), wanted: &mut BTreeSet<usize>) {
    if !std::env::var("BAKE_SURFACES_ONLY").is_ok_and(|v| v == "1") {
        return;
    }
    let size = CHUNK_CELLS as f64 * CELL;
    let windows = windows();
    wanted.retain(|&c| {
        let o = origin(lo, chunks, c);
        windows
            .iter()
            .any(|(a, b)| o.0 < b.0 && o.0 + size > a.0 && o.1 < b.1 && o.1 + size > a.1)
    });
}

/// What the photo shows on every chunk of the map with built-up land or a house near.
pub fn seen(sight: &Sight) -> Result<Seen, Error> {
    let started = std::time::Instant::now();
    let size = CHUNK_CELLS as f64 * CELL;
    let (cx, cz) = sight.chunks;
    let utm = |p: Point| (sight.centre.0 + p.0, sight.centre.1 - p.1);
    let house_boxes: Vec<(Point, Point)> = sight
        .houses
        .iter()
        .map(|h| bbox(h.ring.iter().copied()))
        .collect();
    let all: BTreeSet<usize> = (0..cx * cz).filter(|&c| (sight.on_map)(c)).collect();
    let mut wanted = BTreeSet::new();
    for &c in &all {
        let (x, z) = (c % cx * CHUNK_CELLS, c / cx * CHUNK_CELLS);
        let built = (z..z + CHUNK_CELLS).any(|gz| {
            (x..x + CHUNK_CELLS)
                .any(|gx| sight.classes[gz * sight.cells.0 + gx] == class::RESIDENTIAL)
        });
        if built {
            wanted.insert(c);
        }
    }
    let lo = sight.lo;
    let chunks = sight.chunks;
    for c in by_chunk(lo, chunks, &all, house_boxes.iter().copied(), PLOT_REACH).into_keys() {
        wanted.insert(c);
    }
    only_windows(lo, chunks, &mut wanted);
    let near = Near {
        houses: by_chunk(lo, chunks, &wanted, house_boxes.iter().copied(), 12.0),
        crowns: by_chunk(
            lo,
            chunks,
            &wanted,
            (sight.crowns.iter()).map(|&(c, r, h)| {
                let reach = r + ROOM + 0.4 * h;
                ((c.0 - reach, c.1 - reach), (c.0 + reach, c.1 + reach))
            }),
            0.0,
        ),
        hedges: by_chunk(
            lo,
            chunks,
            &wanted,
            sight.hedges.iter().map(|&(l, half, h)| {
                let (a, b) = bbox(l.iter().copied());
                let reach = half + ROOM + 0.4 * h;
                ((a.0 - reach, a.1 - reach), (b.0 + reach, b.1 + reach))
            }),
            0.0,
        ),
        roads: by_chunk(
            lo,
            chunks,
            &wanted,
            sight.roads.iter().map(|r| {
                let (a, b) = bbox(r.points.iter().copied());
                let half = r.widths.iter().fold(r.width, |a, &b| a.max(b)) / 2.0;
                ((a.0 - half, a.1 - half), (b.0 + half, b.1 + half))
            }),
            0.0,
        ),
    };
    let margin = MARGIN as f64 * HALF;
    let window = |c: usize| {
        let x0 = origin(lo, chunks, c);
        (
            utm((x0.0 - margin, x0.1 + size + margin)),
            utm((x0.0 + size + margin, x0.1 - margin)),
        )
    };

    // The leans, block by block, tile by tile.
    let block_of = |p: Point| {
        let u = utm(p);
        ((u.0 / BLOCK).floor() as i64, (u.1 / BLOCK).floor() as i64)
    };
    let mut blocks: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for c in &wanted {
        for &h in near.houses.get(c).into_iter().flatten() {
            let h = h as usize;
            let (a, b) = house_boxes[h];
            let block = block_of(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
            blocks.entry(block).or_default().push(h);
        }
    }
    let per_tile = (1000.0 / BLOCK) as i64;
    let mut by_tile: BTreeMap<(i64, i64), Vec<(i64, i64)>> = BTreeMap::new();
    for b in blocks.keys() {
        by_tile
            .entry((b.0.div_euclid(per_tile), b.1.div_euclid(per_tile)))
            .or_default()
            .push(*b);
    }
    let mut photo = Photo::default();
    let mut found: BTreeMap<(i64, i64), Point> = BTreeMap::new();
    for (tile, bs) in &by_tile {
        photo.hold(&BTreeSet::from([*tile]))?;
        let results: Mutex<Vec<((i64, i64), Point)>> = Mutex::new(Vec::new());
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..threads() {
                scope.spawn(|| {
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(b) = bs.get(k) else { break };
                        let mut houses: Vec<usize> = blocks[b].clone();
                        houses.sort_unstable();
                        houses.dedup();
                        houses.retain(|&h| {
                            sight.houses[h].survey && sight.houses[h].eaves >= LEAN_EAVES
                        });
                        if houses.len() < LEAN_HOUSES {
                            continue;
                        }
                        houses.sort_by(|&a, &b| {
                            sight.houses[b]
                                .eaves
                                .total_cmp(&sight.houses[a].eaves)
                                .then(a.cmp(&b))
                        });
                        houses.truncate(LEAN_HOUSES_MOST);
                        let edges: Vec<Edges> = houses
                            .iter()
                            .map(|&h| edges(&sight.houses[h], &utm))
                            .collect();
                        let l = lean(&photo, &edges);
                        // (UTM's north is the map's −z.)
                        results.lock().unwrap().push((*b, (l.0, -l.1)));
                    }
                });
            }
        });
        found.extend(results.into_inner().unwrap());
    }
    let median_lean = {
        let mut xs: Vec<f64> = found.values().map(|l| l.0).collect();
        let mut zs: Vec<f64> = found.values().map(|l| l.1).collect();
        xs.sort_by(f64::total_cmp);
        zs.sort_by(f64::total_cmp);
        if xs.is_empty() {
            (0.0, 0.0)
        } else {
            (xs[xs.len() / 2], zs[zs.len() / 2])
        }
    };
    let leans = |p: Point| found.get(&block_of(p)).copied().unwrap_or(median_lean);

    // The chunks, tile by tile (by their middle).
    let mut groups: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for &c in &wanted {
        let (a, b) = window(c);
        let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        groups
            .entry(((m.1 / 1000.0).floor() as i64, (m.0 / 1000.0).floor() as i64))
            .or_default()
            .push(c);
    }
    let debug = std::env::var("BAKE_SURFACES").is_ok();
    let mut cells = BTreeMap::new();
    let mut hedge_looks: Vec<Option<LineLook>> = vec![None; sight.hedges.len()];
    for (group_key, group) in &groups {
        let group_key = Some(group_key);
        let mut tiles = BTreeSet::new();
        for &c in group {
            let (a, b) = window(c);
            tiles_of(a, b, &mut tiles);
        }
        photo.hold(&tiles)?;
        let looked: Mutex<Vec<Looked>> = Mutex::new(Vec::new());
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..threads() {
                scope.spawn(|| {
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&c) = group.get(k) else { break };
                        let l = look(sight, &photo, &leans, &near, c);
                        looked.lock().unwrap().push(l);
                    }
                });
            }
        });
        let mut looked = looked.into_inner().unwrap();
        looked.sort_by_key(|l| l.chunk);
        // The asphalt of the roads over the tile: the photo's light there.
        let reference = reference(&looked);
        if debug {
            eprintln!(
                "villages' ground: {} chunks against {reference:?}",
                looked.len()
            );
        }
        let looked: Mutex<Vec<Looked>> = Mutex::new(looked);
        let results: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..threads() {
                scope.spawn(|| {
                    loop {
                        let Some(l) = looked.lock().unwrap().pop() else {
                            break;
                        };
                        let c = l.chunk;
                        let codes = see(sight, &photo, l, reference);
                        results.lock().unwrap().push((c, codes));
                    }
                });
            }
        });
        cells.extend(results.into_inner().unwrap());
        // The survey's hedges whose first point is on the tile: how their tops look.
        for (h, &(line, _, height)) in sight.hedges.iter().enumerate() {
            let u = utm(line[0]);
            let key = ((u.1 / 1000.0).floor() as i64, (u.0 / 1000.0).floor() as i64);
            if Some(&key) == group_key {
                hedge_looks[h] = line_look(&photo, &utm, leans(line[0]), line, height);
            }
        }
    }
    drop(photo);
    eprintln!(
        "villages' ground: the photo read on {} chunks ({:.1} s)",
        cells.len(),
        started.elapsed().as_secs_f64()
    );
    let survey = if debug {
        (sight.houses.iter().filter(|h| h.survey))
            .map(|h| (h.ring.clone(), h.eaves))
            .collect()
    } else {
        Vec::new()
    };
    Ok(Seen {
        centre: sight.centre,
        lo,
        chunks,
        cells,
        blocks: (found.len(), blocks.len()),
        leans: found,
        median_lean,
        survey,
        hedges: hedge_looks,
    })
}

/// A chunk's layer as worked out: the window's classes and whether a rule decided.
struct Worked {
    kinds: Vec<u8>,
    ruled: Vec<bool>,
    /// Under a house's footprint, on a road (for the pictures).
    house: Vec<bool>,
    road: Vec<bool>,
}

/// A chunk's layer: what's seen on its village land, the rest by rule; `None` if it
/// has no village land.
fn work(map: &Map, seen: &Seen, drives: &[usize], plots: &[usize], chunk: usize) -> Option<Worked> {
    let x0 = origin(map.lo, map.chunks, chunk);
    let codes: Vec<u8> = (0..W * W)
        .map(|k| seen.code(middle(x0, k % W, k / W)))
        .collect();
    let house: Vec<bool> = codes.iter().map(|&c| c == code::HOUSE).collect();
    let road: Vec<bool> = codes.iter().map(|&c| c == code::ROAD).collect();
    // Land near a house: any house cell within `NEAR` (a square), by sums.
    let reach = (NEAR / HALF).round() as usize;
    let mut sums = vec![0u32; (W + 1) * (W + 1)];
    for j in 0..W {
        for i in 0..W {
            sums[(j + 1) * (W + 1) + i + 1] = u32::from(house[j * W + i])
                + sums[j * (W + 1) + i + 1]
                + sums[(j + 1) * (W + 1) + i]
                - sums[j * (W + 1) + i];
        }
    }
    let near_house = |i: usize, j: usize| {
        let (a, b) = (i.saturating_sub(reach), (i + reach + 1).min(W));
        let (c, d) = (j.saturating_sub(reach), (j + reach + 1).min(W));
        sums[d * (W + 1) + b] + sums[c * (W + 1) + a]
            > sums[c * (W + 1) + b] + sums[d * (W + 1) + a]
    };
    // Village land.
    let class_at = |p: Point| -> Option<(u8, bool)> {
        let gx = ((p.0 - map.lo.0) / CELL).floor();
        let gz = ((p.1 - map.lo.1) / CELL).floor();
        if gx < 0.0 || gz < 0.0 || gx >= map.cells.0 as f64 || gz >= map.cells.1 as f64 {
            return None;
        }
        let k = gz as usize * map.cells.0 + gx as usize;
        Some((map.classes[k], map.lots[k]))
    };
    let mut kinds = vec![OTHER; W * W];
    let mut any = false;
    for j in 0..W {
        for i in 0..W {
            let p = middle(x0, i, j);
            let Some((c, lot)) = class_at(p) else {
                continue;
            };
            if lot {
                continue;
            }
            let ours = match c {
                class::RESIDENTIAL | class::LAWN | class::YARD => true,
                0 | class::MEADOW => {
                    near_house(i, j) || plots.iter().any(|&f| map.plots[f].holds(p, 0.0))
                }
                _ => false,
            };
            if ours {
                let k = j * W + i;
                kinds[k] = if is_class(codes[k]) { codes[k] } else { UNSEEN };
                let inner = (MARGIN..MARGIN + N).contains(&i) && (MARGIN..MARGIN + N).contains(&j);
                any |= inner;
            }
        }
    }
    if !any {
        return None;
    }
    // The unseen from the nearest seen.
    let mut ruled = vec![false; W * W];
    let mut distance = vec![u32::MAX; W * W];
    let mut queue = VecDeque::new();
    for k in 0..W * W {
        if is_class(kinds[k]) {
            distance[k] = 0;
            queue.push_back(k);
        }
    }
    while let Some(c) = queue.pop_front() {
        if distance[c] >= FILL {
            continue;
        }
        let (i, j) = (c % W, c / W);
        let around = [
            (i > 0).then(|| c - 1),
            (i + 1 < W).then(|| c + 1),
            (j > 0).then(|| c - W),
            (j + 1 < W).then(|| c + W),
        ];
        for d in around.into_iter().flatten() {
            if kinds[d] == UNSEEN && distance[d] == u32::MAX {
                distance[d] = distance[c] + 1;
                kinds[d] = kinds[c];
                ruled[d] = true;
                queue.push_back(d);
            }
        }
    }
    let farms: Vec<&Plot> = (plots.iter())
        .map(|&f| &map.plots[f])
        .filter(|f| f.farm)
        .collect();
    for k in 0..W * W {
        if kinds[k] == UNSEEN {
            let p = middle(x0, k % W, k / W);
            kinds[k] = if farms.iter().any(|f| f.holds(p, 0.0)) {
                village::GRAVEL
            } else {
                village::LAWN
            };
            ruled[k] = true;
        }
    }
    // Where the parcels are traced.
    let mut settled = vec![false; W * W];
    if let Some(yards) = map.yards {
        for k in 0..W * W {
            if !is_class(kinds[k]) {
                continue;
            }
            if let Some((class, _)) = yards.at(middle(x0, k % W, k / W)) {
                ruled[k] = kinds[k] != class;
                kinds[k] = class;
                // (The drives' slabs are drawn, and driven on, by their outlines.)
                settled[k] = true;
            }
        }
    }
    // Drives and paths.
    for &d in drives {
        let (outline, class) = &map.drives[d];
        let (lo, hi) = bbox(outline.iter().copied());
        let Some((i0, i1, j0, j1)) = cells_in(x0, lo, hi) else {
            continue;
        };
        for j in j0..=j1 {
            for i in i0..=i1 {
                let k = j * W + i;
                if is_class(kinds[k])
                    && !settled[k]
                    && crate::terrain::inside(outline, middle(x0, i, j))
                {
                    kinds[k] = *class;
                    ruled[k] = true;
                }
            }
        }
    }
    Some(Worked {
        kinds,
        ruled,
        house,
        road,
    })
}

/// A worked chunk's own cells packed (`format::village`); `None` if none is the village's.
fn pack(worked: &Worked) -> Option<Vec<u8>> {
    let mut out = vec![0u8; N * N / 2];
    let mut any = false;
    for j in 0..N {
        for i in 0..N {
            let k = worked.kinds[(j + MARGIN) * W + i + MARGIN];
            let class = if is_class(k) { k } else { village::NONE };
            any |= class != village::NONE;
            out[(j * N + i) / 2] |= class << (4 * (i % 2));
        }
    }
    any.then_some(out)
}

// ---------------------------------------------------------------------------------------

/// The villages' layers of every full-detail chunk with village land (of those `seen`
/// worked out).
pub fn layers(map: &Map, seen: &Seen) -> Result<Layers, Error> {
    let started = std::time::Instant::now();
    let wanted: BTreeSet<usize> = (seen.cells.keys())
        .copied()
        .filter(|&c| (map.detail)(c))
        .collect();
    let drives = by_chunk(
        map.lo,
        map.chunks,
        &wanted,
        map.drives.iter().map(|(o, _)| bbox(o.iter().copied())),
        0.0,
    );
    let plots = by_chunk(
        map.lo,
        map.chunks,
        &wanted,
        map.plots.iter().map(|p| bbox(p.ring.iter().map(|r| r.0))),
        0.0,
    );
    let debug = std::env::var("BAKE_SURFACES").ok();
    let list: Vec<usize> = wanted.iter().copied().collect();
    let results: Mutex<Vec<(usize, Worked)>> = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    let empty = Vec::new();
    std::thread::scope(|scope| {
        for _ in 0..threads() {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&c) = list.get(k) else { break };
                    let ids = |m: &HashMap<usize, Vec<u32>>| -> Vec<usize> {
                        (m.get(&c).unwrap_or(&empty).iter())
                            .map(|&k| k as usize)
                            .collect()
                    };
                    if let Some(w) = work(map, seen, &ids(&drives), &ids(&plots), c) {
                        results.lock().unwrap().push((c, w));
                    }
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut layers = Layers {
        chunks: BTreeMap::new(),
        borders: BTreeMap::new(),
        seen: [0; village::COUNT as usize],
        ruled: [0; village::COUNT as usize],
    };
    let mut worked_kept: HashMap<usize, Worked> = HashMap::new();
    for (c, worked) in results {
        let Some(packed) = pack(&worked) else {
            continue;
        };
        for j in 0..N {
            for i in 0..N {
                let k = (j + MARGIN) * W + i + MARGIN;
                let class = usize::from(unpack(&packed, i, j));
                if class != 0 {
                    if worked.ruled[k] {
                        layers.ruled[class] += 1;
                    } else {
                        layers.seen[class] += 1;
                    }
                }
            }
        }
        if let Some(yards) = map.yards {
            let x0 = origin(map.lo, map.chunks, c);
            let mut bytes = Vec::new();
            for j in 0..N {
                for i in 0..N {
                    let line = yards.border(middle(x0, i + MARGIN, j + MARGIN));
                    if unpack(&packed, i, j) != village::NONE
                        && let Some(b) = line
                    {
                        bytes.extend(((j * N + i) as u16).to_le_bytes());
                        bytes.extend([b.other, b.from, b.to]);
                    }
                }
            }
            if !bytes.is_empty() {
                layers.borders.insert(c, bytes);
            }
        }
        layers.chunks.insert(c, packed);
        if debug.is_some() {
            worked_kept.insert(c, worked);
        }
    }
    eprintln!(
        "villages' ground: {} chunks with a layer of {} looked at ({:.1} s)",
        layers.chunks.len(),
        wanted.len(),
        started.elapsed().as_secs_f64()
    );
    if let Some(spec) = debug {
        for spec in spec.split(';') {
            picture(map, seen, &layers, &worked_kept, spec)?;
        }
    }
    Ok(layers)
}

/// Draws a window (see the module's head).
fn picture(
    map: &Map,
    seen: &Seen,
    layers: &Layers,
    worked: &HashMap<usize, Worked>,
    spec: &str,
) -> Result<(), Error> {
    let parts: Vec<&str> = spec.split(',').collect();
    let [out, x, z, side] = parts[..] else {
        return Err("BAKE_SURFACES is <out>,<x>,<z>,<metres>".into());
    };
    let (x, z, side): (f64, f64, f64) = (x.parse()?, z.parse()?, side.parse()?);
    const PX: f64 = 0.25;
    let n = (side / PX).round() as usize;
    let utm = |p: Point| (seen.centre.0 + p.0, seen.centre.1 - p.1);
    let mut photo = Photo::default();
    let mut tiles = BTreeSet::new();
    tiles_of(utm((x, z + side)), utm((x + side, z)), &mut tiles);
    photo.hold(&tiles)?;
    let size = CHUNK_CELLS as f64 * CELL;
    let at = |px: usize, py: usize| (x + (px as f64 + 0.5) * PX, z + (py as f64 + 0.5) * PX);
    let mut rgb = vec![0u8; n * n * 3];
    let mut ndvi = vec![0u8; n * n * 3];
    let mut over = vec![0u8; n * n * 3];
    for py in 0..n {
        for px in 0..n {
            let p = at(px, py);
            let c = photo.nearest(utm(p)).unwrap_or([0.0; 4]);
            let o = (py * n + px) * 3;
            for k in 0..3 {
                rgb[o + k] = c[k] as u8;
            }
            let v = (c[3] - c[0]) / (c[3] + c[0]).max(1.0);
            let g = ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            ndvi[o..o + 3].copy_from_slice(&[g, g, g]);
            over[o..o + 3].copy_from_slice(&rgb[o..o + 3]);
            let gx = ((p.0 - map.lo.0) / size).floor();
            let gz = ((p.1 - map.lo.1) / size).floor();
            if gx < 0.0 || gz < 0.0 {
                continue;
            }
            let chunk = gz as usize * map.chunks.0 + gx as usize;
            let Some(layer) = layers.chunks.get(&chunk) else {
                continue;
            };
            let x0 = (map.lo.0 + gx * size, map.lo.1 + gz * size);
            let i = (((p.0 - x0.0) / HALF) as usize).min(N - 1);
            let j = (((p.1 - x0.1) / HALF) as usize).min(N - 1);
            let colour: [u8; 3] = match unpack(layer, i, j) {
                village::ASPHALT => [235, 30, 30],
                village::PAVERS => [40, 90, 255],
                village::GRAVEL => [255, 215, 0],
                village::LAWN => [20, 200, 40],
                village::SOIL => [200, 0, 200],
                _ => continue,
            };
            let w = worked.get(&chunk);
            let k = (j + MARGIN) * W + i + MARGIN;
            if w.is_some_and(|w| w.house[k] || w.road[k]) {
                continue;
            }
            let ruled = w.is_some_and(|w| w.ruled[k]);
            if ruled && (px + py) % 8 < 4 {
                continue;
            }
            for k in 0..3 {
                over[o + k] =
                    ((u16::from(over[o + k]) * 45 + u16::from(colour[k]) * 55) / 100) as u8;
            }
        }
    }
    // A line, `thick` pixels wide.
    let line = |a: Point, b: Point, colour: [u8; 3], thick: i64, image: &mut [u8]| {
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / (PX / 2.0)).ceil() as usize + 1;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let (cx, cy) = (
                ((a.0 + (b.0 - a.0) * t - x) / PX).floor() as i64,
                ((a.1 + (b.1 - a.1) * t - z) / PX).floor() as i64,
            );
            for dy in -(thick / 2)..=(thick - 1) / 2 {
                for dx in -(thick / 2)..=(thick - 1) / 2 {
                    let (px, py) = (cx + dx, cy + dy);
                    if px >= 0 && py >= 0 && (px as usize) < n && (py as usize) < n {
                        image[(py as usize * n + px as usize) * 3..][..3].copy_from_slice(&colour);
                    }
                }
            }
        }
    };
    // The bake's fences before and after, over the photo.
    for (name, lines) in [("before", &map.before), ("after", &map.after)] {
        let mut image = rgb.clone();
        for l in lines.iter() {
            for w in l.points.windows(2) {
                line(w[0], w[1], l.colour, 3, &mut image);
            }
        }
        crate::canopy::png(&format!("{out}-{name}.png"), n, n, &image)?;
    }
    // The survey's footprints, and laid along their lean at their eaves.
    for (ring, eaves) in &seen.survey {
        let (lo, hi) = bbox(ring.iter().copied());
        if hi.0 < x || lo.0 > x + side || hi.1 < z || lo.1 > z + side {
            continue;
        }
        let l = seen.lean(((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0));
        let d = (l.0 * eaves, l.1 * eaves);
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            line(a, b, [0, 230, 230], 1, &mut rgb);
            line(
                (a.0 + d.0, a.1 + d.1),
                (b.0 + d.0, b.1 + d.1),
                [255, 0, 255],
                1,
                &mut rgb,
            );
        }
    }
    crate::canopy::png(&format!("{out}-photo.png"), n, n, &rgb)?;
    crate::canopy::png(&format!("{out}-surfaces.png"), n, n, &over)?;
    crate::canopy::png(&format!("{out}-ndvi.png"), n, n, &ndvi)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A colour with the near infrared for an NDVI.
    fn seen(r: f32, g: f32, b: f32, ndvi: f32) -> [f32; 4] {
        [r, g, b, r * (1.0 + ndvi) / (1.0 - ndvi)]
    }

    /// Grass dried up in high summer is lawn where the parcels are traced: a little park's,
    /// a big garden's; its gravel paths, sand and the roads are not.
    #[test]
    fn dry_grass_is_lawn_where_the_parcels_are_traced() {
        let class = |c: [f32; 4], dry| classify(c, 5.0, ASPHALT, dry);
        for grass in [
            seen(178.0, 173.0, 152.0, 0.061),
            seen(178.0, 171.0, 144.0, 0.082),
            seen(165.0, 157.0, 119.0, 0.127),
        ] {
            assert_eq!(class(grass, true), Some(village::LAWN), "{grass:?}");
            assert_ne!(class(grass, false), Some(village::LAWN), "{grass:?}");
        }
        for other in [
            seen(181.0, 170.0, 152.0, 0.019),
            seen(228.0, 214.0, 192.0, -0.029),
            seen(185.0, 182.0, 171.0, 0.033),
            seen(201.0, 189.0, 169.0, 0.019),
        ] {
            assert_eq!(class(other, true), class(other, false), "{other:?}");
            assert_ne!(class(other, true), Some(village::LAWN), "{other:?}");
        }
    }
}
