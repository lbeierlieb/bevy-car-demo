//! The survey's parcel map (Parzellarkarte): property lines, where the street ends and each
//! yard begins. It's free only as a picture (a map service's), so its lines are traced, for
//! the places `map/<name>.parcels` lists (tiles of `TILE` m by their south-west corner's UTM
//! metres, one `<east> <north>` a line). Everywhere else the plots' own rules hold.
//!
//! **Boiled down** once per tile into `tools/bake/cache/parcels/` (`boil`; kept while
//! `VERSION` is the same), from the picture at `PIXEL` m with `MARGIN` round the tile. Its
//! lines are black, a pixel wide and not smoothed, so:
//! - Every pixel is a line's or a fill's: buildings, street (white), water, other ground
//!   (`fills`; the fills' dots, coloured usage lines and lettering take the fill round them).
//! - Faces are what the lines and the fills' edges close off. Lettering, symbols and dashed
//!   lines close nothing off, so they're gone. Slits and specks (hatched banks, a letter's
//!   eye: `SPECK`, `SLIT`) go to the face they share most with.
//! - A building goes to the face it touches longest (`owners`): its parcel. A thin one
//!   (`WALL`) is a mapped wall: its middle line is kept, its ground the yard's.
//! - Then every pixel has a parcel, and the lines are the edges between two, joined where
//!   three meet, made straight within `STRAIGHT` (`trace`).
//!
//! **Put together** (`Parcels::load`): tiles' parcels joined over their edges; a parcel
//! reaching past the listed tiles isn't known (`None`, as anywhere outside). The street's
//! are the white ones a road for cars runs through, and white strips beside those
//! (`Parcels::streets`); a white building plot isn't one, nor is the railway's land.
//!
//! `bake parcels <east>_<north> <out.png>` draws a tile's lines over the aerial photo and
//! says how well they lie on the picture's (`check`); `bake parcels <map.parcels>` says it of
//! every listed tile.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::{Error, Point};

/// Bumped with every change to the boil-down or its file: tiles are boiled again.
const VERSION: u32 = 1;

/// A tile's side, and how far the picture reaches past it (m).
pub const TILE: i64 = 500;
const MARGIN: i64 = 50;
/// The picture's pixel (m), and its pixels a side (the service's most).
const PIXEL: f64 = 0.1;
const SIDE: usize = 6000;
/// The boiled raster's cell (m), its cells a side: the tile's and one more all round.
const CELL: f64 = 0.25;
const CELLS: usize = 2002;

/// Faces smaller than this (m²) are no parcels, nor are those narrower than `SLIT` (m)
/// under `SLIT_AREA` (m²).
const SPECK: f64 = 8.0;
const SLIT: f64 = 0.9;
const SLIT_AREA: f64 = 40.0;
/// A building face narrower than this (m) and longer than `WALL_LEAST` (m) is a wall.
const WALL: f64 = 0.9;
const WALL_LEAST: f64 = 3.0;
/// A traced line keeps this near the picture's (m).
const STRAIGHT: f64 = 0.12;
/// A white strip beside the street is the street's up to this wide (m).
const STRIP: f64 = 7.0;
/// A road for cars runs through a street's parcel this far at least (m).
const THROUGH: f64 = 6.0;

/// What a face is filled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Fill {
    Line = 0,
    Building = 1,
    /// White: traffic areas, and land with no use yet.
    White = 2,
    Water = 3,
    Ground = 4,
}
const UNKNOWN: u8 = 9;

/// The picture's fills.
const FILLS: [([u8; 3], Fill); 11] = [
    ([0xff, 0xff, 0xff], Fill::White),
    ([0xe5, 0xe5, 0xe5], Fill::Building),
    ([0xb2, 0xb2, 0xb2], Fill::Building),
    ([0xf4, 0x84, 0x7f], Fill::Building),
    ([0xbf, 0xe8, 0xf9], Fill::Water),
    ([0xfc, 0xe0, 0xe0], Fill::Ground),
    ([0xf2, 0xf4, 0xcb], Fill::Ground),
    ([0xff, 0xf7, 0xdb], Fill::Ground),
    ([0xce, 0xe8, 0xd8], Fill::Ground),
    ([0xdb, 0xe5, 0xc1], Fill::Ground),
    ([0xf4, 0xf4, 0xf4], Fill::Ground),
];
/// Public buildings' red, which the settlement's border is drawn in too, as a band this
/// wide or less (pixels).
const RED: [u8; 3] = [0xf4, 0x84, 0x7f];
const BAND: usize = 4;

/// A line between two parcels (of the tile, or of the map once put together).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub points: Vec<Point>,
    pub sides: [u32; 2],
}

/// A tile boiled down. Points are metres from its south-west corner (east, north).
#[derive(Clone, Debug, Default, PartialEq)]
struct Tile {
    /// Per parcel its fill (`Fill`).
    parcels: Vec<u8>,
    /// `CELLS`² parcels, rows from north to south, from one cell north-west of the tile; a
    /// building's with `BUILT`.
    cells: Vec<u16>,
    lines: Vec<Line>,
    walls: Vec<Vec<Point>>,
}

/// How a trace compares with the picture (`bake parcels`).
struct Check {
    /// Metres of traced lines, their distances from the nearest black pixel (sorted, m), and
    /// how far traced lines have none within 0.3 m though both sides' fills are alike (m):
    /// false ones. (Between a street and a field, or along water, the picture may have only
    /// a coloured line.)
    length: f64,
    off: Vec<f64>,
    wrong: f64,
    /// Metres of the picture's lines between two parcels, and those with no traced line
    /// within 0.3 m.
    drawn: f64,
    missed: f64,
}

// ---------------------------------------------------------------------------------------
// The picture.

/// The tile's picture (PNG) from the map service.
fn picture((e, n): (i64, i64)) -> Result<Vec<u8>, Error> {
    let (w, s) = (e - MARGIN, n - MARGIN);
    let size = TILE + 2 * MARGIN;
    let url = format!(
        "https://geoservices.bayern.de/od/wms/alkis/v1/parzellarkarte?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS=by_alkis_parzellarkarte_farbe&STYLES=&CRS=EPSG:25832&BBOX={w},{s},{},{}&WIDTH={SIDE}&HEIGHT={SIDE}&FORMAT=image/png",
        w + size,
        s + size
    );
    crate::cached(&format!("parcels/map_{e}_{n}.png"), || {
        // (One at a time, and not in a hurry.)
        std::thread::sleep(std::time::Duration::from_secs(1));
        let bytes = crate::get_as(&url, "map-bake/1.0")?;
        if !bytes.starts_with(b"\x89PNG") {
            return Err(format!("{url}: the answer isn't a picture").into());
        }
        Ok(bytes)
    })
}

/// An 8-bit PNG's pixels as RGB (not interlaced; what the service sends): its size, them.
fn read_png(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), Error> {
    let bad = || -> Error { "not a PNG as the parcel map's service sends".into() };
    let word = |at: usize| -> Option<usize> {
        let b = bytes.get(at..at + 4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let (mut at, mut data, mut palette) = (8, Vec::new(), Vec::new());
    let (mut width, mut height, mut channels) = (0, 0, 0);
    while let (Some(length), Some(name)) = (word(at), bytes.get(at + 4..at + 8)) {
        let body = bytes.get(at + 8..at + 8 + length).ok_or_else(bad)?;
        match name {
            b"IHDR" => {
                width = word(at + 8).ok_or_else(bad)?;
                height = word(at + 12).ok_or_else(bad)?;
                channels = match (body.get(8), body.get(9), body.get(12)) {
                    (Some(8), Some(2), Some(0)) => 3,
                    (Some(8), Some(3), Some(0)) => 1,
                    (Some(8), Some(6), Some(0)) => 4,
                    _ => return Err(bad()),
                };
            }
            b"PLTE" => palette = body.to_vec(),
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += length + 12;
    }
    if channels == 0 || width > 2 * SIDE || height > 2 * SIDE {
        return Err(bad());
    }
    let row = width * channels;
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, (row + 1) * height)
        .map_err(|e| format!("the parcel map's picture: {e}"))?;
    if raw.len() != (row + 1) * height {
        return Err(bad());
    }
    let mut rgb = Vec::with_capacity(width * height * 3);
    let mut above = vec![0u8; row];
    let mut line = vec![0u8; row];
    for packed in raw.chunks_exact(row + 1) {
        let filter = packed[0];
        for i in 0..row {
            let a = if i >= channels { line[i - channels] } else { 0 };
            let c = if i >= channels {
                above[i - channels]
            } else {
                0
            };
            let b = above[i];
            let guess = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let (pa, pb, pc) = (i16::from(a), i16::from(b), i16::from(c));
                    let p = pa + pb - pc;
                    let (da, db, dc) = ((p - pa).abs(), (p - pb).abs(), (p - pc).abs());
                    if da <= db && da <= dc {
                        a
                    } else if db <= dc {
                        b
                    } else {
                        c
                    }
                }
                _ => return Err(bad()),
            };
            line[i] = packed[i + 1].wrapping_add(guess);
        }
        for p in line.chunks_exact(channels) {
            if channels == 1 {
                let k = usize::from(p[0]) * 3;
                rgb.extend_from_slice(palette.get(k..k + 3).ok_or_else(bad)?);
            } else {
                rgb.extend_from_slice(&p[..3]);
            }
        }
        std::mem::swap(&mut above, &mut line);
    }
    Ok((width, height, rgb))
}

// ---------------------------------------------------------------------------------------
// Boiling down.

/// The four neighbours of pixel `k` of a square picture `side` wide.
fn around(k: usize, side: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (k % side, k / side);
    [
        (x > 0).then(|| k - 1),
        (x + 1 < side).then(|| k + 1),
        (y > 0).then(|| k - side),
        (y + 1 < side).then(|| k + side),
    ]
    .into_iter()
    .flatten()
}

/// Per pixel its fill (`Fill`): black is a line; a pixel in a fill's exact colour among
/// others of it is that; the rest (dots, coloured lines, lettering's smoothed edges) take
/// the nearest such.
fn fills(rgb: &[u8], side: usize) -> Vec<u8> {
    let pixel = |k: usize| [rgb[k * 3], rgb[k * 3 + 1], rgb[k * 3 + 2]];
    let mut out = vec![UNKNOWN; side * side];
    let mut queue = VecDeque::new();
    for k in 0..side * side {
        let c = pixel(k);
        if c.iter().all(|&v| v <= 0x18) {
            out[k] = Fill::Line as u8;
            continue;
        }
        let Some(&(_, fill)) = FILLS.iter().find(|f| f.0 == c) else {
            continue;
        };
        let (x, y) = (k % side, k / side);
        let same = |reach: usize| -> (usize, usize) {
            let (mut same, mut all) = (0, 0);
            for v in y.saturating_sub(reach)..(y + reach + 1).min(side) {
                for u in x.saturating_sub(reach)..(x + reach + 1).min(side) {
                    all += 1;
                    same += usize::from(pixel(v * side + u) == c);
                }
            }
            (same, all)
        };
        let known = if c == RED {
            let (s, all) = same(BAND);
            s * 10 > all * 6
        } else {
            let (s, all) = same(1);
            s * 9 >= all * 5
        };
        if known {
            out[k] = fill as u8;
            queue.push_back(k);
        }
    }
    while let Some(k) = queue.pop_front() {
        for d in around(k, side) {
            if out[d] == UNKNOWN {
                out[d] = out[k];
                queue.push_back(d);
            }
        }
    }
    // (Closed off with nothing known in it: a letter's eye, a slit.)
    for v in &mut out {
        if *v == UNKNOWN {
            *v = Fill::Ground as u8;
        }
    }
    out
}

/// A face: its fill, pixels, and the pixels' sides on other faces or lines.
#[derive(Clone, Debug)]
struct Face {
    fill: u8,
    area: usize,
    rim: usize,
    edge: bool,
}

impl Face {
    /// About how wide it is where it's long and thin (m).
    fn width(&self) -> f64 {
        2.0 * self.area as f64 / (self.rim as f64 * 0.85).max(1.0) * PIXEL
    }

    fn square(&self) -> f64 {
        self.area as f64 * PIXEL * PIXEL
    }

    fn is_wall(&self) -> bool {
        self.fill == Fill::Building as u8
            && self.width() < WALL
            && self.rim as f64 * PIXEL / 2.0 > WALL_LEAST
    }
}

const NONE: u32 = u32::MAX;
/// A cell under a building (its parcel is a guess: `owners`).
const BUILT: u16 = 0x8000;

/// The faces: per pixel its face (`NONE` on lines), and them.
fn faces(fills: &[u8], side: usize) -> (Vec<u32>, Vec<Face>) {
    let mut label = vec![NONE; side * side];
    let mut faces = Vec::new();
    let mut stack = Vec::new();
    for start in 0..side * side {
        if label[start] != NONE || fills[start] == Fill::Line as u8 {
            continue;
        }
        let id = faces.len() as u32;
        let mut face = Face {
            fill: fills[start],
            area: 0,
            rim: 0,
            edge: false,
        };
        label[start] = id;
        stack.push(start);
        while let Some(k) = stack.pop() {
            face.area += 1;
            let (x, y) = (k % side, k / side);
            face.edge |= x == 0 || y == 0 || x + 1 == side || y + 1 == side;
            for d in around(k, side) {
                if fills[d] != face.fill {
                    face.rim += 1;
                } else if label[d] == NONE {
                    label[d] = id;
                    stack.push(d);
                }
            }
        }
        faces.push(face);
    }
    (label, faces)
}

/// Grows the faces over the lines between them: every pixel has one.
fn grow(label: &mut [u32], side: usize) {
    let mut queue: VecDeque<usize> = (0..label.len())
        .filter(|&k| label[k] != NONE && around(k, side).any(|d| label[d] == NONE))
        .collect();
    while let Some(k) = queue.pop_front() {
        for d in around(k, side) {
            if label[d] == NONE {
                label[d] = label[k];
                queue.push_back(d);
            }
        }
    }
}

/// How long every two faces beside each other touch (pixels' sides).
fn contacts(label: &[u32], side: usize) -> BTreeMap<u32, BTreeMap<u32, usize>> {
    let mut out: BTreeMap<u32, BTreeMap<u32, usize>> = BTreeMap::new();
    let mut pair = |a: u32, b: u32| {
        if a != b {
            *out.entry(a).or_default().entry(b).or_default() += 1;
            *out.entry(b).or_default().entry(a).or_default() += 1;
        }
    };
    for y in 0..side {
        for x in 0..side {
            let k = y * side + x;
            if x + 1 < side {
                pair(label[k], label[k + 1]);
            }
            if y + 1 < side {
                pair(label[k], label[k + side]);
            }
        }
    }
    out
}

fn root(of: &mut [u32], mut k: u32) -> u32 {
    while of[k as usize] != k {
        of[k as usize] = of[of[k as usize] as usize];
        k = of[k as usize];
    }
    k
}

/// Which parcel's face each face goes to: buildings to the one they touch longest (through
/// one another; the street's only if there's no other), walls, slits and specks too.
fn owners(faces: &[Face], contacts: &BTreeMap<u32, BTreeMap<u32, usize>>) -> Vec<u32> {
    let building = |k: u32| faces[k as usize].fill == Fill::Building as u8;
    let small = |k: u32| {
        let f = &faces[k as usize];
        f.square() < SPECK || (f.width() < SLIT && f.square() < SLIT_AREA)
    };
    let solid = |k: u32| !building(k) && (!small(k) || faces[k as usize].edge);
    let mut of: Vec<u32> = (0..faces.len() as u32).collect();
    let mut settled: Vec<bool> = (0..faces.len() as u32).map(solid).collect();
    // From the ones touching a parcel inwards, those first that touch one longest.
    loop {
        let mut found: Vec<(usize, u32, u32)> = Vec::new();
        for k in (0..faces.len() as u32).filter(|&k| !settled[k as usize]) {
            let Some(near) = contacts.get(&k) else {
                continue;
            };
            let mut to: BTreeMap<u32, usize> = BTreeMap::new();
            for (&n, &length) in near {
                if settled[n as usize] {
                    *to.entry(root(&mut of, n)).or_default() += length;
                }
            }
            // (A speck in the street or at its edge is the street's; a building isn't.)
            let white = |n: u32| faces[n as usize].fill == Fill::White as u8;
            let best =
                (to.iter()).max_by_key(|&(&n, &length)| (!(building(k) && white(n)), length, n));
            if let Some((&n, &length)) = best {
                found.push((length, k, n));
            }
        }
        if found.is_empty() {
            break;
        }
        for (_, k, n) in found {
            of[k as usize] = n;
            settled[k as usize] = true;
        }
    }
    (0..faces.len() as u32).map(|k| root(&mut of, k)).collect()
}

/// The middle line of a thin face: the way from one of its far ends to the other.
fn middle_line(label: &[u32], side: usize, face: u32, any: usize) -> Vec<(f64, f64)> {
    let far = |from: usize| -> (usize, HashMap<usize, usize>) {
        let mut came = HashMap::from([(from, from)]);
        let mut queue = VecDeque::from([from]);
        let mut last = from;
        while let Some(k) = queue.pop_front() {
            last = k;
            let (x, y) = (k % side, k / side);
            for (dx, dy) in [
                (1i64, 0i64),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
            ] {
                let (u, v) = (x as i64 + dx, y as i64 + dy);
                if u < 0 || v < 0 || u >= side as i64 || v >= side as i64 {
                    continue;
                }
                let d = v as usize * side + u as usize;
                if label[d] == face && !came.contains_key(&d) {
                    came.insert(d, k);
                    queue.push_back(d);
                }
            }
        }
        (last, came)
    };
    let (a, _) = far(any);
    let (b, came) = far(a);
    let mut way = vec![b];
    let mut k = b;
    while came[&k] != k {
        k = came[&k];
        way.push(k);
    }
    // (In the middle of the face's pixels round each point.)
    let reach = (WALL / PIXEL) as i64;
    let points: Vec<(f64, f64)> = way
        .iter()
        .step_by(5)
        .chain(way.last())
        .map(|&k| {
            let (x, y) = ((k % side) as i64, (k / side) as i64);
            let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
            for v in (y - reach).max(0)..(y + reach + 1).min(side as i64) {
                for u in (x - reach).max(0)..(x + reach + 1).min(side as i64) {
                    if label[v as usize * side + u as usize] == face {
                        sx += u as f64 + 0.5;
                        sy += v as f64 + 0.5;
                        n += 1.0;
                    }
                }
            }
            (sx / n, sy / n)
        })
        .collect();
    straighten(&points, 1.5)
}

/// Leaves out points of a line within `reach` of the straight between those kept (Douglas
/// and Peucker; the ends stay).
pub fn straighten(points: &[(f64, f64)], reach: f64) -> Vec<(f64, f64)> {
    let mut keep = vec![false; points.len()];
    let Some(last) = points.len().checked_sub(1) else {
        return Vec::new();
    };
    keep[0] = true;
    keep[last] = true;
    let mut stack = vec![(0, last)];
    while let Some((a, b)) = stack.pop() {
        let far = (a + 1..b)
            .map(|i| {
                (
                    crate::gardens::to_segment(points[i], points[a], points[b]),
                    i,
                )
            })
            .max_by(|x, y| x.0.total_cmp(&y.0).then(y.1.cmp(&x.1)));
        if let Some((d, i)) = far
            && d > reach
        {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    (points.iter().zip(keep))
        .filter_map(|(&p, k)| k.then_some(p))
        .collect()
}

/// The lines between two parcels (pixel corners): each from where three meet to the next
/// such place, or round.
fn trace(label: &[u32], side: usize) -> Vec<Line> {
    // Per corner of the pixels (`w` a row) the edges from it right and down that part two
    // parcels.
    let w = side + 1;
    let at = |x: usize, y: usize| label[y * side + x];
    let right = |k: usize| {
        let (x, y) = (k % w, k / w);
        x < side && y > 0 && y < side && at(x, y - 1) != at(x, y)
    };
    let down = |k: usize| {
        let (x, y) = (k % w, k / w);
        y < side && x > 0 && x < side && at(x - 1, y) != at(x, y)
    };
    let ways = |k: usize| -> [Option<usize>; 4] {
        [
            right(k).then_some(k + 1),
            (!k.is_multiple_of(w) && right(k - 1)).then(|| k - 1),
            down(k).then_some(k + w),
            (k >= w && down(k - w)).then(|| k - w),
        ]
    };
    let sides_of = |a: usize, b: usize| -> [u32; 2] {
        let (a, b) = (a.min(b), a.max(b));
        let (x, y) = (a % w, a / w);
        let (p, q) = if b == a + 1 {
            (at(x, y - 1), at(x, y))
        } else {
            (at(x - 1, y), at(x, y))
        };
        [p.min(q), p.max(q)]
    };
    let mut done: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut lines = Vec::new();
    let mut follow = |start: usize, first: usize, done: &mut std::collections::HashSet<_>| {
        let key = |a: usize, b: usize| (a.min(b), a.max(b));
        if !done.insert(key(start, first)) {
            return;
        }
        let sides = sides_of(start, first);
        let mut line = vec![start, first];
        loop {
            let (before, here) = (line[line.len() - 2], line[line.len() - 1]);
            let next: Vec<usize> = ways(here).into_iter().flatten().collect();
            if next.len() != 2 || here == start {
                break;
            }
            let on = if next[0] == before { next[1] } else { next[0] };
            if !done.insert(key(here, on)) {
                break;
            }
            line.push(on);
        }
        // The middles of its steps, which lie along it, between its ends.
        let corner = |k: usize| ((k % w) as f64, (k / w) as f64);
        let mut points = vec![corner(line[0])];
        points.extend(line.windows(2).map(|s| {
            let (a, b) = (corner(s[0]), corner(s[1]));
            ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
        }));
        points.push(corner(line[line.len() - 1]));
        let closed = line[0] == line[line.len() - 1];
        let points = if closed {
            // (Round: from its point farthest from the first, both ways.)
            let far = (0..points.len())
                .max_by(|&i, &j| {
                    let d = |i: usize| (points[i].0 - points[0].0).hypot(points[i].1 - points[0].1);
                    d(i).total_cmp(&d(j))
                })
                .unwrap();
            let mut a = straighten(&points[..=far], STRAIGHT / PIXEL);
            a.extend_from_slice(&straighten(&points[far..], STRAIGHT / PIXEL)[1..]);
            a
        } else {
            straighten(&points, STRAIGHT / PIXEL)
        };
        lines.push(Line { points, sides });
    };
    let corners =
        || (0..w * w).filter(|&k| right(k) || down(k) || ways(k).iter().any(Option::is_some));
    for k in corners() {
        let out = ways(k);
        if out.iter().flatten().count() != 2 {
            for n in out.into_iter().flatten() {
                follow(k, n, &mut done);
            }
        }
    }
    for k in corners() {
        for n in ways(k).into_iter().flatten() {
            follow(k, n, &mut done);
        }
    }
    lines
}

/// The piece of a line inside the box `0..size` (both ways), cut at its edges.
fn within(points: &[Point], size: f64) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for s in points.windows(2) {
        let (a, b) = (s[0], s[1]);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, d) in [(a.0, b.0 - a.0), (a.1, b.1 - a.1)] {
            if d.abs() < 1e-12 {
                if !(0.0..=size).contains(&p) {
                    t1 = -1.0;
                }
            } else {
                let (u, v) = ((0.0 - p) / d, (size - p) / d);
                t0 = t0.max(u.min(v));
                t1 = t1.min(u.max(v));
            }
        }
        if t0 >= t1 {
            if run.len() > 1 {
                out.push(std::mem::take(&mut run));
            }
            run.clear();
            continue;
        }
        let on = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        if t0 > 0.0 || run.is_empty() {
            if run.len() > 1 {
                out.push(std::mem::take(&mut run));
            }
            run = vec![on(t0)];
        }
        run.push(on(t1));
        if t1 < 1.0 {
            out.push(std::mem::take(&mut run));
        }
    }
    if run.len() > 1 {
        out.push(run);
    }
    out
}

/// A picture boiled down, and its pixels' faces before and after (for `check`).
fn boil(rgb: &[u8]) -> (Tile, Vec<u8>, Vec<u32>) {
    let side = SIDE;
    let fills = fills(rgb, side);
    let (mut label, faces) = faces(&fills, side);
    // The walls' middles.
    let margin = MARGIN as f64;
    let size = TILE as f64;
    let metres = |(x, y): (f64, f64)| (x * PIXEL - margin, (side as f64 - y) * PIXEL - margin);
    let mut walls = Vec::new();
    let mut seen = BTreeSet::new();
    for k in 0..label.len() {
        let f = label[k];
        if f != NONE && faces[f as usize].is_wall() && seen.insert(f) {
            let line: Vec<Point> = (middle_line(&label, side, f, k).into_iter())
                .map(metres)
                .collect();
            walls.extend(within(&line, size));
        }
    }
    grow(&mut label, side);
    let owners = owners(&faces, &contacts(&label, side));
    // The parcels numbered anew.
    let mut number: BTreeMap<u32, u32> = BTreeMap::new();
    let mut parcels = Vec::new();
    for l in &mut label {
        let o = owners[*l as usize];
        *l = *number.entry(o).or_insert_with(|| {
            let f = &faces[o as usize];
            parcels.push(f.fill);
            parcels.len() as u32 - 1
        });
    }
    let lines = trace(&label, side);
    let lines = (lines.into_iter())
        .flat_map(|l| {
            let points: Vec<Point> = l.points.iter().map(|&p| metres(p)).collect();
            within(&points, size).into_iter().map(move |points| Line {
                points,
                sides: l.sides,
            })
        })
        .collect();
    let mut cells = Vec::with_capacity(CELLS * CELLS);
    for j in 0..CELLS {
        for i in 0..CELLS {
            let at = |k: usize| ((margin + (k as f64 - 0.5) * CELL) / PIXEL) as usize;
            let k = at(j) * side + at(i);
            let built = if fills[k] == Fill::Building as u8 {
                BUILT
            } else {
                0
            };
            cells.push(label[k].min(u32::from(BUILT - 1)) as u16 | built);
        }
    }
    let tile = Tile {
        parcels,
        cells,
        lines,
        walls,
    };
    (tile, fills, label)
}

// ---------------------------------------------------------------------------------------
// The cached file.

fn write(tile: &Tile) -> Vec<u8> {
    let mut out = b"PARC".to_vec();
    out.extend(VERSION.to_le_bytes());
    let count = |out: &mut Vec<u8>, n: usize| out.extend((n as u32).to_le_bytes());
    let points = |out: &mut Vec<u8>, points: &[Point]| {
        out.extend((points.len() as u32).to_le_bytes());
        for p in points {
            out.extend(((p.0 * 1000.0).round() as i32).to_le_bytes());
            out.extend(((p.1 * 1000.0).round() as i32).to_le_bytes());
        }
    };
    count(&mut out, tile.parcels.len());
    out.extend(&tile.parcels);
    for c in &tile.cells {
        out.extend(c.to_le_bytes());
    }
    count(&mut out, tile.lines.len());
    for l in &tile.lines {
        out.extend(l.sides[0].to_le_bytes());
        out.extend(l.sides[1].to_le_bytes());
        points(&mut out, &l.points);
    }
    count(&mut out, tile.walls.len());
    for w in &tile.walls {
        points(&mut out, w);
    }
    miniz_oxide::deflate::compress_to_vec(&out, 6)
}

fn read(file: &[u8]) -> Option<Tile> {
    let raw = miniz_oxide::inflate::decompress_to_vec(file).ok()?;
    let mut at = 0;
    let mut take = |n: usize| -> Option<&[u8]> {
        let piece = raw.get(at..at + n)?;
        at += n;
        Some(piece)
    };
    if take(4)? != b"PARC" {
        return None;
    }
    let mut word = || -> Option<u32> { Some(u32::from_le_bytes(take(4)?.try_into().ok()?)) };
    if word()? != VERSION {
        return None;
    }
    let parcels = word()? as usize;
    let parcels = take(parcels)?.to_vec();
    let cells = (take(CELLS * CELLS * 2)?.chunks_exact(2))
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let mut word = || -> Option<u32> { Some(u32::from_le_bytes(take(4)?.try_into().ok()?)) };
    let points = |word: &mut dyn FnMut() -> Option<u32>| -> Option<Vec<Point>> {
        let n = word()?;
        (0..n)
            .map(|_| {
                let (x, y) = (word()? as i32, word()? as i32);
                Some((f64::from(x) / 1000.0, f64::from(y) / 1000.0))
            })
            .collect()
    };
    let lines = word()?;
    let lines = (0..lines)
        .map(|_| {
            let sides = [word()?, word()?];
            Some(Line {
                sides,
                points: points(&mut word)?,
            })
        })
        .collect::<Option<_>>()?;
    let walls = word()?;
    let walls = (0..walls)
        .map(|_| points(&mut word))
        .collect::<Option<_>>()?;
    Some(Tile {
        parcels,
        cells,
        lines,
        walls,
    })
}

/// A tile: from the cache, else boiled down from its picture (fetched once).
fn tile(at: (i64, i64)) -> Result<Tile, Error> {
    if let Some(tile) = std::fs::read(cache(at)).ok().and_then(|b| read(&b)) {
        return Ok(tile);
    }
    let (tile, ..) = boil(&pixels(at)?);
    keep(at, &tile)?;
    Ok(tile)
}

fn cache(at: (i64, i64)) -> std::path::PathBuf {
    std::path::Path::new(crate::CACHE).join(format!("parcels/parcels_{}_{}.bin", at.0, at.1))
}

fn keep(at: (i64, i64), tile: &Tile) -> Result<(), Error> {
    let path = cache(at);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, write(tile))?;
    Ok(())
}

fn pixels(at: (i64, i64)) -> Result<Vec<u8>, Error> {
    let (w, h, rgb) = read_png(&picture(at)?)?;
    if (w, h) != (SIDE, SIDE) {
        return Err(format!("the parcel map's tile {at:?}: expected {SIDE}² pixels").into());
    }
    Ok(rgb)
}

// ---------------------------------------------------------------------------------------
// Put together.

/// The tiles a place list names (`map/<name>.parcels`): `<east> <north>` a line (UTM m, a
/// tile's south-west corner), `#` comments.
pub fn places(text: &str) -> Result<Vec<(i64, i64)>, Error> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let at = (line.split_once(' '))
            .and_then(|(e, n)| Some((e.trim().parse().ok()?, n.trim().parse().ok()?)))
            .filter(|&(e, n): &(i64, i64)| e % TILE == 0 && n % TILE == 0)
            .ok_or_else(|| format!("the parcels' places: {line}: a tile is `<east> <north>`"))?;
        out.insert(at);
    }
    Ok(out.into_iter().collect())
}

/// A parcel of the map.
#[derive(Clone, Copy, Debug)]
pub struct Parcel {
    pub white: bool,
    /// Whether all of it is on the listed tiles.
    pub whole: bool,
    /// Its area on them, and about how wide it is where it's long and thin (m², m).
    pub area: f64,
    width: f64,
}

/// Rows of cells kept as runs of one value: a tile's parcels or a village's ground are the
/// same for metres on end, and all the listed tiles' cells together would be gigabytes.
pub struct Runs<T> {
    width: usize,
    /// Per row where its runs begin in `runs`, and at last their number.
    rows: Vec<u32>,
    /// Per run its first column and its value.
    runs: Vec<(u32, T)>,
}

impl<T: Copy + PartialEq> Runs<T> {
    pub fn of(cells: &[T], width: usize) -> Self {
        let mut out = Self {
            width,
            rows: vec![0],
            runs: Vec::new(),
        };
        for row in cells.chunks_exact(width) {
            let mut before = None;
            for (x, &c) in row.iter().enumerate() {
                if before != Some(c) {
                    out.runs.push((x as u32, c));
                    before = Some(c);
                }
            }
            out.rows.push(out.runs.len() as u32);
        }
        out.runs.shrink_to_fit();
        out
    }

    pub fn at(&self, x: usize, y: usize) -> T {
        let row = &self.runs[self.rows[y] as usize..self.rows[y + 1] as usize];
        row[row.partition_point(|r| r.0 as usize <= x) - 1].1
    }

    /// The cells again, row by row.
    pub fn cells(&self) -> Vec<T> {
        let mut out = Vec::with_capacity(self.width * (self.rows.len() - 1));
        for r in self.rows.windows(2) {
            let row = &self.runs[r[0] as usize..r[1] as usize];
            for (i, &(x, c)) in row.iter().enumerate() {
                let end = row.get(i + 1).map_or(self.width, |n| n.0 as usize);
                out.extend(std::iter::repeat_n(c, end - x as usize));
            }
        }
        out
    }
}

/// The parcels of the listed places, in the map's metres.
pub struct Parcels {
    /// The frame's centre (UTM).
    centre: Point,
    /// Per tile its cells and its parcels' places in `list`.
    tiles: BTreeMap<(i64, i64), (Runs<u16>, Vec<u32>)>,
    pub list: Vec<Parcel>,
    /// Which are the street's.
    pub street: Vec<bool>,
    pub lines: Vec<Line>,
    pub walls: Vec<Vec<Point>>,
}

impl Parcels {
    /// The listed tiles' (fetched and boiled down once each), their parcels joined.
    pub fn load(places: &[(i64, i64)], centre: Point) -> Result<Self, Error> {
        let mut tiles: BTreeMap<(i64, i64), (Tile, Runs<u16>)> = BTreeMap::new();
        for &at in places {
            let mut tile = tile(at)?;
            let cells = Runs::of(&std::mem::take(&mut tile.cells), CELLS);
            tiles.insert(at, (tile, cells));
        }
        let mut first: BTreeMap<(i64, i64), u32> = BTreeMap::new();
        let mut count = 0;
        for (&at, (t, _)) in &tiles {
            first.insert(at, count);
            count += t.parcels.len() as u32;
        }
        let mut of: Vec<u32> = (0..count).collect();
        let mut whole = vec![true; count as usize];
        let fills: Vec<u8> = tiles.values().flat_map(|t| t.0.parcels.clone()).collect();
        // Over the tiles' edges: the cells both pictures have.
        let last = CELLS - 1;
        for (&(e, n), (_, cells)) in &tiles {
            let own = first[&(e, n)];
            let id = |c: u16| own + u32::from(c & !BUILT);
            for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let there = (e + dx * TILE, n + dy * TILE);
                // The row of cells just beyond the edge, and the same in the tile there.
                let beyond = |k: usize| match (dx, dy) {
                    (1, _) => (last, k),
                    (-1, _) => (0, k),
                    (_, 1) => (k, 0),
                    _ => (k, last),
                };
                let theirs = |k: usize| match (dx, dy) {
                    (1, _) => (1, k),
                    (-1, _) => (last - 1, k),
                    (_, 1) => (k, last - 1),
                    _ => (k, 1),
                };
                let of_cell = |cells: &Runs<u16>, (i, j): (usize, usize)| cells.at(i, j);
                let mut shared: BTreeMap<(u32, u32), usize> = BTreeMap::new();
                for k in 1..last {
                    let mine = of_cell(cells, beyond(k));
                    match tiles.get(&there) {
                        None => whole[id(mine) as usize] = false,
                        Some((_, other)) => {
                            let theirs = of_cell(other, theirs(k));
                            if (mine | theirs) & BUILT == 0 {
                                let other = first[&there] + u32::from(theirs);
                                *shared.entry((id(mine), other)).or_default() += 1;
                            }
                        }
                    }
                }
                for (a, b) in same(&shared, &fills) {
                    let (a, b) = (root(&mut of, a), root(&mut of, b));
                    of[a.max(b) as usize] = a.min(b);
                }
            }
        }
        // Numbered anew.
        let mut number: BTreeMap<u32, u32> = BTreeMap::new();
        let mut list: Vec<Parcel> = Vec::new();
        let mut of_tile = vec![0u32; count as usize];
        for k in 0..count {
            let r = root(&mut of, k);
            let new = *number.entry(r).or_insert_with(|| {
                list.push(Parcel {
                    white: fills[r as usize] == Fill::White as u8,
                    whole: true,
                    area: 0.0,
                    width: 0.0,
                });
                list.len() as u32 - 1
            });
            of_tile[k as usize] = new;
            list[new as usize].whole &= whole[k as usize];
        }
        let mut rim = vec![0usize; list.len()];
        let mut lines: Vec<Line> = Vec::new();
        let mut walls = Vec::new();
        let mut joined = BTreeMap::new();
        for ((e, n), (t, runs)) in tiles {
            let cells = runs.cells();
            let own = first[&(e, n)] as usize;
            let ids = of_tile[own..own + t.parcels.len()].to_vec();
            let id = |c: u16| ids[usize::from(c & !BUILT)];
            for j in 1..last {
                for i in 1..last {
                    let here = id(cells[j * CELLS + i]);
                    list[here as usize].area += CELL * CELL;
                    for d in [j * CELLS + i + 1, (j + 1) * CELLS + i] {
                        let there = id(cells[d]);
                        if there != here {
                            rim[here as usize] += 1;
                            rim[there as usize] += 1;
                        }
                    }
                }
            }
            let local = |p: &Point| (e as f64 + p.0 - centre.0, centre.1 - (n as f64 + p.1));
            for l in &t.lines {
                let sides = l.sides.map(|s| ids[s as usize]);
                if sides[0] != sides[1] {
                    lines.push(Line {
                        points: l.points.iter().map(local).collect(),
                        sides: [sides[0].min(sides[1]), sides[0].max(sides[1])],
                    });
                }
            }
            walls.extend((t.walls.iter()).map(|w| w.iter().map(local).collect::<Vec<_>>()));
            joined.insert((e, n), (runs, ids));
        }
        for (p, rim) in list.iter_mut().zip(rim) {
            p.width = 2.0 * p.area / (rim as f64 * 0.85 * CELL).max(0.1);
        }
        let street = vec![false; list.len()];
        Ok(Self {
            centre,
            tiles: joined,
            list,
            street,
            lines: join(lines),
            walls,
        })
    }

    /// The parcel at a point (its place in `list`), on the listed tiles.
    pub fn at(&self, p: Point) -> Option<u32> {
        let (e, n) = (self.centre.0 + p.0, self.centre.1 - p.1);
        let size = TILE as f64;
        let tile = self.tile(p);
        let (cells, ids) = self.tiles.get(&tile)?;
        let i = ((e - tile.0 as f64) / CELL) as usize + 1;
        let j = ((tile.1 as f64 + size - n) / CELL) as usize + 1;
        Some(ids[usize::from(cells.at(i.min(CELLS - 1), j.min(CELLS - 1)) & !BUILT)])
    }

    /// The tile a point is on, listed or not.
    pub fn tile(&self, p: Point) -> (i64, i64) {
        let of = |v: f64| (v / TILE as f64).floor() as i64 * TILE;
        (of(self.centre.0 + p.0), of(self.centre.1 - p.1))
    }

    /// The listed tiles in groups lying side by side: a village each, or a few grown together.
    pub fn groups(&self) -> Vec<BTreeSet<(i64, i64)>> {
        let mut left: BTreeSet<(i64, i64)> = self.tiles.keys().copied().collect();
        let mut out = Vec::new();
        while let Some(start) = left.pop_first() {
            let mut group = BTreeSet::from([start]);
            let mut next = vec![start];
            while let Some((e, n)) = next.pop() {
                for t in [(e + TILE, n), (e - TILE, n), (e, n + TILE), (e, n - TILE)] {
                    if left.remove(&t) {
                        group.insert(t);
                        next.push(t);
                    }
                }
            }
            out.push(group);
        }
        out
    }

    /// The corners of some tiles' rectangle.
    pub fn bounds(&self, tiles: &BTreeSet<(i64, i64)>) -> (Point, Point) {
        let e = |f: fn(i64, i64) -> i64| tiles.iter().map(|t| t.0).reduce(f).unwrap_or(0);
        let n = |f: fn(i64, i64) -> i64| tiles.iter().map(|t| t.1).reduce(f).unwrap_or(0);
        let (e0, e1) = (e(i64::min), e(i64::max) + TILE);
        let (n0, n1) = (n(i64::min), n(i64::max) + TILE);
        (
            (e0 as f64 - self.centre.0, self.centre.1 - n1 as f64),
            (e1 as f64 - self.centre.0, self.centre.1 - n0 as f64),
        )
    }

    /// How far each parcel is run through by some lines (m).
    fn run_through<'a>(&self, lines: impl Iterator<Item = &'a [Point]>) -> Vec<f64> {
        let mut inside = vec![0.0; self.list.len()];
        for points in lines {
            for s in points.windows(2) {
                let len = (s[1].0 - s[0].0).hypot(s[1].1 - s[0].1);
                let steps = (len / 0.5).ceil().max(1.0) as usize;
                for i in 0..steps {
                    let t = (i as f64 + 0.5) / steps as f64;
                    let p = (
                        s[0].0 + (s[1].0 - s[0].0) * t,
                        s[0].1 + (s[1].1 - s[0].1) * t,
                    );
                    if let Some(k) = self.at(p) {
                        inside[k as usize] += len / steps as f64;
                    }
                }
            }
        }
        inside
    }

    /// Tells the street's parcels: the white ones with `THROUGH` m of these roads' middles
    /// in them, and the white strips beside those. A railway's land is white too: a parcel
    /// with more of these `rails` in it than of roads (it's crossed, or has the station's
    /// forecourt on it) is none.
    pub fn streets<'a>(
        &mut self,
        roads: impl Iterator<Item = &'a [Point]>,
        rails: impl Iterator<Item = &'a [Point]>,
    ) {
        let (road, rail) = (self.run_through(roads), self.run_through(rails));
        let railway = |k: usize| rail[k] >= THROUGH && rail[k] > road[k];
        for (k, p) in self.list.iter().enumerate() {
            self.street[k] = p.white && road[k] >= THROUGH && !railway(k);
        }
        loop {
            let mut found = Vec::new();
            for l in &self.lines {
                let [a, b] = l.sides.map(|s| s as usize);
                for (a, b) in [(a, b), (b, a)] {
                    let p = &self.list[b];
                    let strip = p.white && p.width < STRIP && !railway(b);
                    if self.street[a] && !self.street[b] && strip {
                        found.push(b);
                    }
                }
            }
            if found.is_empty() {
                break;
            }
            for b in found {
                self.street[b] = true;
            }
        }
    }
}

#[cfg(test)]
impl Parcels {
    /// For tests: one tile, its north-west corner at the map's middle, `of` the parcel of a
    /// point, the lines between them given; `street` those of the street; the first parcel
    /// reaches past the tile.
    pub(crate) fn drawn(
        count: usize,
        of: impl Fn(Point) -> u16,
        lines: Vec<Line>,
        street: &[usize],
    ) -> Self {
        let at = |k: usize| (k as f64 - 0.5) * CELL;
        let cells: Vec<u16> = (0..CELLS * CELLS)
            .map(|k| of((at(k % CELLS), at(k / CELLS))))
            .collect();
        let mut area = vec![0.0; count];
        for &c in &cells {
            area[usize::from(c)] += CELL * CELL;
        }
        Self {
            centre: (0.0, TILE as f64),
            tiles: [(
                (0, 0),
                (Runs::of(&cells, CELLS), (0..count as u32).collect()),
            )]
            .into(),
            list: (0..count)
                .map(|k| Parcel {
                    white: street.contains(&k),
                    whole: k > 0,
                    area: area[k],
                    width: 0.0,
                })
                .collect(),
            street: (0..count).map(|k| street.contains(&k)).collect(),
            lines,
            walls: Vec::new(),
        }
    }
}

/// Which parcels of two tiles are the same, by how many cells beside the tiles' edge they
/// `shared`: those filled alike, one of which has most of its cells there with the other.
/// (Where a line meets the edge the two pictures may put a cell on either side of it: that
/// joins nothing. A parcel that's one here may be several there.)
fn same(shared: &BTreeMap<(u32, u32), usize>, fills: &[u8]) -> Vec<(u32, u32)> {
    let mut most: HashMap<u32, usize> = HashMap::new();
    for (&(a, b), &n) in shared {
        for k in [a, b] {
            let m = most.entry(k).or_default();
            *m = n.max(*m);
        }
    }
    (shared.iter())
        .filter(|&(&(a, b), n)| {
            fills[a as usize] == fills[b as usize] && (most[&a] == *n || most[&b] == *n)
        })
        .map(|(&pair, _)| pair)
        .collect()
}

/// Joins the lines cut at the tiles' edges: two ends at one place between the same parcels.
fn join(lines: Vec<Line>) -> Vec<Line> {
    // The lines still there between the same two parcels, in order.
    let mut alike: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
    for (k, l) in lines.iter().enumerate() {
        alike.entry(l.sides).or_default().push(k);
    }
    let mut lines: Vec<Option<Line>> = lines.into_iter().map(Some).collect();
    let near = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1) < 0.25;
    for k in 0..lines.len() {
        let Some(mut line) = lines[k].take() else {
            continue;
        };
        let others = alike.get_mut(&line.sides).unwrap();
        others.retain(|&o| o != k);
        loop {
            let ends_at = |p: Point| {
                others.iter().position(|&o| {
                    let l = lines[o].as_ref().unwrap();
                    near(l.points[0], p) || near(*l.points.last().unwrap(), p)
                })
            };
            let end = *line.points.last().unwrap();
            if let Some(place) = ends_at(end) {
                let mut other = lines[others.remove(place)].take().unwrap();
                if !near(other.points[0], end) {
                    other.points.reverse();
                }
                line.points.extend_from_slice(&other.points[1..]);
            } else if ends_at(line.points[0]).is_some() {
                line.points.reverse();
            } else {
                break;
            }
        }
        lines[k] = Some(line);
    }
    lines.into_iter().flatten().collect()
}

// ---------------------------------------------------------------------------------------
// How good a trace is.

fn check(fills: &[u8], label: &[u32], tile: &Tile) -> Check {
    let side = SIDE;
    // The picture's lines between two parcels: black, with two parcels' fills within two
    // pixels, no building's (a wall's line is a building's outline).
    let mut drawn = vec![false; side * side];
    let mut black = vec![u8::MAX; side * side];
    let core = (MARGIN as f64 / PIXEL) as usize;
    let inside = |v: usize| (core + 5..side - core - 5).contains(&v);
    for k in 0..side * side {
        let (x, y) = (k % side, k / side);
        if fills[k] != Fill::Line as u8 {
            continue;
        }
        black[k] = 0;
        if !inside(x) || !inside(y) {
            continue;
        }
        let (mut first, mut two, mut built) = (None, false, false);
        for v in y - 2..=y + 2 {
            for u in x - 2..=x + 2 {
                let d = v * side + u;
                built |= fills[d] == Fill::Building as u8;
                if fills[d] != Fill::Line as u8 {
                    two |= *first.get_or_insert(label[d]) != label[d];
                }
            }
        }
        drawn[k] = two && !built;
    }
    // Distances to the nearest black pixel, up to a metre (rings of 4 neighbours).
    let mut queue: VecDeque<usize> = (0..side * side).filter(|&k| black[k] == 0).collect();
    while let Some(k) = queue.pop_front() {
        if black[k] < 12 {
            for d in around(k, side) {
                if black[d] == u8::MAX {
                    black[d] = black[k] + 1;
                    queue.push_back(d);
                }
            }
        }
    }
    let mut traced = vec![false; side * side];
    let (mut length, mut off, mut wrong) = (0.0, Vec::new(), 0.0);
    for l in &tile.lines {
        let alike = tile.parcels[l.sides[0] as usize] == tile.parcels[l.sides[1] as usize];
        for s in l.points.windows(2) {
            let (a, b) = (s[0], s[1]);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            length += len;
            let steps = (len / 0.1).ceil() as usize;
            for i in 0..steps {
                let t = (i as f64 + 0.5) / steps as f64;
                let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                let x = (p.0 + MARGIN as f64) / PIXEL;
                let y = side as f64 - (p.1 + MARGIN as f64) / PIXEL;
                let (x, y) = (x as usize, y as usize);
                // (To the nearest black pixel's middle, exactly where it's near.)
                let near = black[y * side + x];
                let reach = usize::from(near.min(12)) + 1;
                let mut best = f64::MAX;
                let (px, py) = (
                    (p.0 + MARGIN as f64) / PIXEL,
                    side as f64 - (p.1 + MARGIN as f64) / PIXEL,
                );
                for v in y.saturating_sub(reach)..(y + reach + 1).min(side) {
                    for u in x.saturating_sub(reach)..(x + reach + 1).min(side) {
                        if fills[v * side + u] == Fill::Line as u8 {
                            best = best.min((u as f64 + 0.5 - px).hypot(v as f64 + 0.5 - py));
                        }
                    }
                }
                if best.min(12.0) * PIXEL <= 0.3 {
                    off.push(best * PIXEL);
                } else if alike {
                    wrong += len / steps as f64;
                }
                for v in y.saturating_sub(3)..(y + 4).min(side) {
                    for u in x.saturating_sub(3)..(x + 4).min(side) {
                        traced[v * side + u] = true;
                    }
                }
            }
        }
    }
    off.sort_by(f64::total_cmp);
    let count = |f: &dyn Fn(usize) -> bool| (0..side * side).filter(|&k| f(k)).count() as f64;
    Check {
        length,
        off,
        wrong,
        drawn: count(&|k| drawn[k]) * PIXEL,
        missed: count(&|k| drawn[k] && !traced[k]) * PIXEL,
    }
}

/// How good a tile's trace is, in words.
fn quality(c: &Check, tile: &Tile) -> String {
    let share = |s: f64| {
        let last = c.off.len().saturating_sub(1) as f64;
        c.off.get((last * s) as usize).copied().unwrap_or(0.0)
    };
    format!(
        "{} parcels, {} lines, {:.0} m, {} walls; off the picture's lines: median {:.3} m, 95 % {:.3} m, 99 % {:.3} m, false lines {:.1} m; of {:.0} m drawn between parcels {:.0} m missed ({:.2} %)",
        tile.parcels.len(),
        tile.lines.len(),
        c.length,
        tile.walls.len(),
        share(0.5),
        share(0.95),
        share(0.99),
        c.wrong,
        c.drawn,
        c.missed,
        c.missed / c.drawn.max(1.0) * 100.0
    )
}

/// `bake parcels <map.parcels>`: fetches and boils down every tile of the list and says how
/// good each trace is.
pub fn check_all(list: &str) -> Result<(), Error> {
    for at in places(&std::fs::read_to_string(list)?)? {
        let (tile, fills, label) = boil(&pixels(at)?);
        println!(
            "{} {}: {}",
            at.0,
            at.1,
            quality(&check(&fills, &label, &tile), &tile)
        );
        keep(at, &tile)?;
    }
    Ok(())
}

/// `bake parcels <east>_<north> <out.png>`: a tile's lines over the aerial photo, 10 cm a
/// pixel (white parcels brightened, traced lines yellow, walls red, the picture's other
/// lines magenta), and how well they lie.
pub fn draw(name: &str, out: &str) -> Result<(), Error> {
    let at = (name.split_once('_'))
        .and_then(|(e, n)| Some((e.parse().ok()?, n.parse().ok()?)))
        .ok_or("a tile is <east>_<north> (m)")?;
    let (tile, fills, label) = boil(&pixels(at)?);
    println!("{}", quality(&check(&fills, &label, &tile), &tile));
    let mut photo = crate::surfaces::Photo::default();
    let mut tiles = BTreeSet::new();
    let (e, n) = (at.0 as f64, at.1 as f64);
    crate::surfaces::tiles_of(
        (e + 1.0, n + 1.0),
        (e + TILE as f64 - 1.0, n + TILE as f64 - 1.0),
        &mut tiles,
    );
    photo.hold(&tiles)?;
    let side = (TILE as f64 / PIXEL) as usize;
    let mut rgb = vec![0u8; side * side * 3];
    let margin = (MARGIN as f64 / PIXEL) as usize;
    for y in 0..side {
        for x in 0..side {
            let p = (
                e + (x as f64 + 0.5) * PIXEL,
                n + TILE as f64 - (y as f64 + 0.5) * PIXEL,
            );
            let c = photo.nearest(p).unwrap_or([0.0; 4]);
            let parcel = label[(y + margin) * SIDE + x + margin] as usize;
            let white = tile.parcels[parcel] == Fill::White as u8;
            // (The picture's lines there; those traced are drawn over them.)
            let black = fills[(y + margin) * SIDE + x + margin] == Fill::Line as u8;
            let c = if black { [255.0, 0.0, 255.0, 0.0] } else { c };
            for k in 0..3 {
                let v = if white && !black {
                    c[k] * 0.6 + 100.0
                } else {
                    c[k]
                };
                rgb[(y * side + x) * 3 + k] = v.min(255.0) as u8;
            }
        }
    }
    let mut stroke = |points: &[Point], colour: [u8; 3]| {
        for s in points.windows(2) {
            let steps = ((s[1].0 - s[0].0).hypot(s[1].1 - s[0].1) / PIXEL).ceil() as usize * 2;
            for i in 0..=steps {
                let t = i as f64 / steps.max(1) as f64;
                let x = (s[0].0 + (s[1].0 - s[0].0) * t) / PIXEL;
                let y = side as f64 - (s[0].1 + (s[1].1 - s[0].1) * t) / PIXEL;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (x, y) = (x as usize + dx, y as usize + dy);
                    if x < side && y < side {
                        rgb[(y * side + x) * 3..][..3].copy_from_slice(&colour);
                    }
                }
            }
        }
    };
    for l in &tile.lines {
        stroke(&l.points, [255, 230, 0]);
        for &p in &l.points {
            stroke(&[(p.0 - 0.15, p.1), (p.0 + 0.15, p.1)], [0, 255, 255]);
        }
    }
    for w in &tile.walls {
        stroke(w, [255, 0, 0]);
    }
    crate::canopy::png(out, side, side, &rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture `SIDE` pixels a side: white with two pink parcels beside each other below a
    /// line across it at row 3000, the line between them at column 2000 + a slant; a house
    /// against the border, a letter and a dashed line in the right one.
    fn picture() -> Vec<u8> {
        let side = SIDE;
        let mut rgb = vec![0xffu8; side * side * 3];
        let mut set = |x: usize, y: usize, c: [u8; 3]| {
            rgb[(y * side + x) * 3..][..3].copy_from_slice(&c);
        };
        let border = |y: usize| 2000 + (y - 3000) / 10;
        for y in 3000..side {
            for x in 0..side {
                let line = y == 3000 || x == border(y);
                set(x, y, if line { [0; 3] } else { [0xfc, 0xe0, 0xe0] });
            }
        }
        // The dots of the fills.
        for y in (7..side).step_by(32) {
            for x in (5..side).step_by(32) {
                if y != 3000 && (y < 3000 || x != border(y)) {
                    set(x, y, [0xd4, 0xc3, 0xc3]);
                }
            }
        }
        // A house 10 × 8 m in the right parcel, a letter, a dashed line.
        for y in 3300..=3380 {
            for x in 2300..=2400 {
                let rim = y == 3300 || y == 3380 || x == 2300 || x == 2400;
                set(x, y, if rim { [0; 3] } else { [0xb2; 3] });
            }
        }
        for y in 3330..3345 {
            set(2350, y, [0; 3]);
        }
        for x in (2600..3000).filter(|x| x % 8 < 5) {
            set(x, 3500, [0; 3]);
        }
        rgb
    }

    #[test]
    fn parcels_are_traced_from_the_picture() {
        let (tile, fills, label) = boil(&picture());
        // The street and two parcels; the house, the letter and the dashes are no parcels.
        assert_eq!(tile.parcels.len(), 3, "{:?}", tile.parcels);
        assert_eq!(tile.parcels[0], Fill::White as u8);
        assert_eq!(tile.lines.len(), 3);
        let slanted = tile.lines.iter().find(|l| !l.sides.contains(&0)).unwrap();
        assert_eq!(slanted.points.len(), 2, "{:?}", slanted.points);
        // From the street's line (250 m from the south) on, at the picture's place.
        let top = slanted
            .points
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        assert!(
            (top.0 - 150.0).abs() < 0.15 && (top.1 - 250.0).abs() < 0.15,
            "{top:?}"
        );
        let c = check(&fills, &label, &tile);
        assert!(c.off[c.off.len() - 1] < 0.25 && c.wrong == 0.0 && c.missed == 0.0);
        // The house's ground is the right parcel's.
        let cell = |x: usize, y: usize| {
            let at = |v: usize| (v - 500) * 2 / 5 + 1;
            tile.cells[at(y) * CELLS + at(x)]
        };
        assert_eq!(cell(2350, 3320), cell(2500, 3700) | BUILT);
        assert_ne!(cell(2500, 3700), cell(1500, 3700));
        assert_eq!(read(&write(&tile)).unwrap().cells, tile.cells);
    }

    /// A street and a garden beside each other over a tile's edge stay two, though the
    /// pictures have a cell of the line between them on different sides; a yard in two
    /// pieces there is one.
    #[test]
    fn parcels_are_the_same_over_a_tiles_edge_by_most_of_it() {
        let (white, ground) = (Fill::White as u8, Fill::Ground as u8);
        let fills = [white, ground, ground, white, ground, ground, ground];
        let shared = BTreeMap::from([
            ((0, 3), 30),
            ((1, 3), 1),
            ((1, 4), 40),
            ((2, 4), 1),
            ((2, 5), 25),
            ((2, 6), 5),
        ]);
        assert_eq!(same(&shared, &fills), [(0, 3), (1, 4), (2, 5), (2, 6)]);
    }

    /// The railway's land isn't the street's, though a road crosses it, nor is a strip of it;
    /// a street a track crosses stays one.
    #[test]
    fn railway_land_is_no_street() {
        let of = |p: Point| match p.0 {
            x if x < 50.0 => 1,
            x if x < 70.0 => 2,
            x if x < 74.0 => 3,
            _ => 4,
        };
        let line = |x: f64, sides| Line {
            points: vec![(x, 0.0), (x, 200.0)],
            sides,
        };
        let lines = vec![line(50.0, [1, 2]), line(70.0, [2, 3]), line(74.0, [3, 4])];
        let mut parcels = Parcels::drawn(5, of, lines, &[]);
        for (k, p) in parcels.list.iter_mut().enumerate() {
            (p.white, p.width) = (k > 0, if k == 3 { 4.0 } else { 50.0 });
        }
        let road = [(5.0, 100.0), (100.0, 100.0)];
        let tracks = [[(60.0, 10.0), (60.0, 190.0)], [(72.0, 10.0), (72.0, 190.0)]];
        parcels.streets([&road[..]].into_iter(), tracks.iter().map(|t| &t[..]));
        assert_eq!(parcels.street, [false, true, false, false, true]);
        parcels.streets([&road[..]].into_iter(), std::iter::empty());
        assert_eq!(parcels.street, [false, true, true, true, true]);
    }

    #[test]
    fn runs_hold_the_cells() {
        let cells = [1u8, 1, 2, 2, 2, 2, 3, 1, 1, 1, 1, 1];
        let runs = Runs::of(&cells, 4);
        assert_eq!(runs.cells(), cells);
        assert!((0..12).all(|k| runs.at(k % 4, k / 4) == cells[k]));
        assert_eq!(runs.runs.len(), 6);
    }

    #[test]
    fn lines_cut_at_a_tiles_edge_are_joined() {
        let line = |points: &[Point], sides| Line {
            points: points.to_vec(),
            sides,
        };
        let out = join(vec![
            line(&[(5.0, 0.0), (10.0, 0.0)], [0, 1]),
            line(&[(10.0, 0.1), (20.0, 0.0)], [0, 2]),
            line(&[(30.0, 0.0), (10.0, 0.1)], [0, 1]),
        ]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].points, [(5.0, 0.0), (10.0, 0.0), (30.0, 0.0)]);
        assert_eq!(
            places("# a place\n629000 5543500\n").unwrap(),
            [(629_000, 5_543_500)]
        );
        assert!(places("629100 5543500").is_err());
    }
}
