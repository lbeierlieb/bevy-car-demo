//! Bakes real-world terrain, land use, roads and buildings (the chunks of a list, or a
//! rectangle round a centre) into the binary format that car-sim reads (see
//! `src/terrain/file.rs` in the game for the reader).
//!
//! Usage (see `USAGE`): `bake import …` adds what OpenStreetMap has for a map's chunks or
//! rectangle to the map file (`osm.rs`), which is then ours and edited in JOSM;
//! `bake detail …` adds the world's detail (power lines, crosses, bus stops …) to areas
//! imported before import fetched it (`detail.rs`); `bake route …` adds a train route and
//! its tracks (`rails.rs`); `bake tiles …` and `bake fetch …` list and download the
//! survey's tiles (`survey.rs`); `bake parcels …` draws the parcel map's traced lines
//! (`parcels.rs`); `bake <map.osm> …` bakes from the map file.
//!
//! Elevation is the 1 m lidar terrain model (DGM1) of the Bavarian or the Saxon surveying
//! administration (`Region`, picked from the map's centre), so this only works inside
//! Bavaria or Saxony. OpenStreetMap is read via the Overpass API. Downloads are cached in
//! `tools/bake/cache`; delete it to fetch fresh data. The map frame is aligned with the
//! region's UTM zone (x east, z south), the grid its DGM1 tiles use.

mod ages;
mod boxes;
mod canopy;
mod cemetery;
mod chunks;
mod clearance;
mod closed_yards;
mod corners;
mod country;
mod detail;
mod fences;
// Shared with the game: what both must agree on.
#[allow(dead_code)]
#[path = "../../../src/terrain/format.rs"]
mod format;
mod gardens;
mod geometry;
mod ground;
mod houses;
mod junctions;
mod lanterns;
mod lod2;
mod lots;
mod motorway;
// Shared with the game, which uses some parts the bake doesn't.
#[allow(dead_code)]
#[path = "../../../src/osm.rs"]
mod osm;
mod outlines;
mod parcels;
mod photo;
mod places;
mod plots;
mod power;
mod premises;
mod profile;
mod purpose;
mod rails;
mod roads;
mod roofs;
mod shapes;
mod sidewalks;
mod signs;
mod smooth;
mod solar;
mod sparse;
mod split;
mod sport;
mod strips;
mod surfaces;
mod survey;
mod tall;
mod terrain;
mod things;
mod underpass;
mod water;
mod wayside;
mod yards;

use std::collections::HashMap;
use std::io::Cursor;

use osm::{Frame, Osm, Tags};
use roads::{Feature, Grid, Road, RoadKind};

/// Terrain grid spacing in metres, at full detail.
const CELL: f64 = 2.0;
/// Chunk side in cells (96 m). Each chunk is stored at one of the steps below, which all
/// divide it. The map is a whole number of chunks along each axis.
const CHUNK_CELLS: usize = 48;
/// Chunk resolutions as steps in cells: 2 m and 8 m.
const STEP_DETAIL: usize = 1;
const STEP_EMPTY: usize = 4;
/// What the bake places itself (the open country's trees and hedges, the plots, things and
/// signs) keeps this far off the map's edge (m).
const EDGE_OPEN: f64 = 35.0;
/// Roads and fences are clipped this far in from the map's edge (m): a road's end is
/// square to it, so a road crossing the edge at a slant would reach past it.
const EDGE_CLIP: f64 = 4.0;
/// A path's bridge or tunnel longer than this (m) is left out, unless it's a foot bridge
/// over a road; shorter ones lie on the ground.
const PATH_BRIDGE: f64 = 30.0;
/// A foot bridge's deck is at least this wide (m).
const FOOT_BRIDGE_WIDTH: f64 = 2.5;
/// A house faces the nearest road for cars this near its middle (m).
const HOUSE_FRONT_REACH: f64 = 40.0;
/// Houses this near a church are in the village's old core (m).
const OLD_CORE: f64 = 150.0;
/// How far past the chunks near the map the lidar is read (m): the 3×3 box filter and
/// the bilinear sampling.
const LIDAR_MARGIN: f64 = 3.0;
const USER_AGENT: &str = "map-bake/0.4";
const CACHE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/cache");
/// Public Overpass servers, tried in turn (one is often at capacity).
const OVERPASS: &[&str] = &[
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
];

type Error = Box<dyn std::error::Error>;
type Point = (f64, f64);

/// Land use classes (the game's too); where polygons overlap, the higher priority wins.
mod class {
    pub use crate::format::class::*;

    /// All field colours rank the same.
    pub fn priority(class: u8) -> u8 {
        if (FARMLAND..MEADOW).contains(&class) {
            FARMLAND
        } else {
            class
        }
    }
}

fn land_class(tags: &Tags) -> Option<u8> {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    if tag("amenity") == Some("parking") || tags.contains_key("area:highway") {
        return Some(class::PAVED);
    }
    if tags.contains_key("highway") && tag("area") == Some("yes") {
        return Some(class::PAVED);
    }
    if tag("landuse") == Some("cemetery") || tag("amenity") == Some("grave_yard") {
        return Some(class::CEMETERY);
    }
    Some(match (tag("landuse"), tag("natural"), tag("leisure")) {
        (Some("forest"), _, _) | (_, Some("wood"), _) => class::FOREST,
        (Some("basin" | "reservoir"), _, _) | (_, Some("water"), _) => class::WATER,
        (_, Some("scrub" | "heath"), _) => class::SCRUB,
        // Orchards are meadows under their fruit trees (`country.rs`).
        (Some("meadow" | "grass" | "village_green" | "orchard"), _, _)
        | (_, Some("grassland"), _)
        | (_, _, Some("pitch" | "park" | "garden" | "playground")) => class::MEADOW,
        (Some("farmland" | "vineyard"), _, _) => class::FARMLAND,
        (
            Some(
                "residential" | "farmyard" | "allotments" | "industrial" | "commercial"
                | "construction" | "retail",
            ),
            _,
            _,
        ) => class::RESIDENTIAL,
        _ => return None,
    })
}

/// Something in the map to fix: where, a short label and what it is.
struct Marker {
    at: Point,
    name: String,
    desc: String,
}

impl Marker {
    /// A road still running into a building.
    fn road_in_building(
        c: &clearance::Conflict,
        roads: &[Road],
        road_ways: &[i64],
        buildings: &[Building],
    ) -> Self {
        let road = &roads[c.road];
        let mut desc = format!(
            "way {} ({:.1} m wide) {:.1} m into {}",
            road_ways[c.road], road.width, c.overlap, buildings[c.building].source
        );
        if let Some(gap) = c.gap {
            desc += &format!(", {gap:.1} m between the houses");
        }
        if c.junction {
            desc += ", near a junction";
        }
        Self {
            at: c.at,
            name: format!("{:.1} m", c.overlap),
            desc,
        }
    }
}

/// Writes the markers as GPX waypoints (JOSM opens them as a marker layer).
fn write_markers(path: &str, markers: &[Marker], frame: &Frame) -> Result<(), Error> {
    let mut gpx = String::from(
        "<?xml version='1.0' encoding='UTF-8'?>\n<gpx version='1.1' creator='bake' xmlns='http://www.topografix.com/GPX/1/1'>\n",
    );
    for m in markers {
        let (lat, lon) = frame.to_geo(m.at);
        gpx += &format!(
            "  <wpt lat='{lat:.7}' lon='{lon:.7}'><name>{}</name><desc>{}</desc></wpt>\n",
            m.name, m.desc
        );
    }
    gpx += "</gpx>\n";
    std::fs::write(path, gpx)?;
    Ok(())
}

/// A hash that's the same everywhere (FNV-1a): a query's hash names its cached answer,
/// so asking for more fetches again.
fn fnv(bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// The cached file `name`, or else the result of `fetch`, which is then cached.
fn cached(name: &str, fetch: impl FnOnce() -> Result<Vec<u8>, Error>) -> Result<Vec<u8>, Error> {
    let path = std::path::Path::new(CACHE).join(name);
    if let Ok(bytes) = std::fs::read(&path) {
        eprintln!("cached {name}");
        return Ok(bytes);
    }
    let bytes = fetch()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, &bytes)?;
    Ok(bytes)
}

fn read_body(mut response: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, Error> {
    Ok(response
        .body_mut()
        .with_config()
        .limit(1 << 30)
        .read_to_vec()?)
}

fn get(url: &str) -> Result<Vec<u8>, Error> {
    get_as(url, USER_AGENT)
}

fn get_as(url: &str, agent: &str) -> Result<Vec<u8>, Error> {
    eprintln!("GET {url}");
    read_body(ureq::get(url).header("User-Agent", agent).call()?)
}

/// Where the lidar terrain model (DGM1: one-metre pixels of ground height, float32
/// GeoTIFF tiles in the region's UTM zone, named by their south-west corner in UTM
/// kilometres) comes from.
#[derive(Clone, Copy, Debug)]
enum Region {
    /// The Bavarian surveying administration (Bayerische Vermessungsverwaltung): 1 km
    /// tiles in zone 32, plain GeoTIFF.
    Bavaria,
    /// Saxony's (Landesamt für Geobasisinformation Sachsen, GeoSN): 2 km tiles in zone
    /// 33, each zipped.
    Saxony,
}

impl Region {
    /// The region a map centred there takes its terrain from. The boxes are rough: near
    /// the Bavarian–Saxon border (Hof, the Vogtland), check which one it picks.
    fn at((lat, lon): Point) -> Result<Self, Error> {
        if (50.35..51.70).contains(&lat) && (11.87..15.05).contains(&lon) {
            Ok(Self::Saxony)
        } else if (47.25..50.60).contains(&lat) && (8.95..13.85).contains(&lon) {
            Ok(Self::Bavaria)
        } else {
            Err(format!("no lidar terrain for {lat}, {lon}: only Bavaria and Saxony").into())
        }
    }

    /// The UTM zone of its tiles, which the map frame is aligned with.
    fn zone(self) -> u8 {
        match self {
            Self::Bavaria => 32,
            Self::Saxony => 33,
        }
    }

    /// Tile side in metres (= pixels).
    fn tile_size(self) -> i64 {
        match self {
            Self::Bavaria => 1000,
            Self::Saxony => 2000,
        }
    }

    /// The heights of the tile whose south-west corner is at (e, n) km, rows from north
    /// to south; downloaded once, then from the cache.
    fn tile(self, e: i64, n: i64) -> Result<Vec<f32>, Error> {
        let (name, tiff) = match self {
            Self::Bavaria => (
                format!("bavaria_dgm1_{e}_{n}.tif"),
                survey::Product::Dgm1.tile((e, n))?,
            ),
            Self::Saxony => {
                let file = format!("dgm1_33{e}_{n}_2_sn_tiff.zip");
                let url = format!(
                    "https://geocloud.landesvermessung.sachsen.de/public.php/dav/files/JCcXyifaNdLDnxZ/{file}"
                );
                let name = format!("saxony_dgm1_{e}_{n}.zip");
                let zip = cached(&name, || get(&url))?;
                (name, unzip(&zip, ".tif")?)
            }
        };
        let mut decoder = tiff::decoder::Decoder::new(Cursor::new(tiff))?;
        let tiff::decoder::DecodingResult::F32(heights) = decoder.read_image()? else {
            return Err(format!("{name}: expected float32 heights").into());
        };
        let size = self.tile_size() as usize;
        if heights.len() != size * size {
            return Err(format!("{name}: expected {size}×{size} pixels").into());
        }
        Ok(heights)
    }
}

/// The first file in a zip archive whose name ends with `suffix` (stored or deflated).
fn unzip(zip: &[u8], suffix: &str) -> Result<Vec<u8>, Error> {
    let u16_at = |i: usize| -> Result<usize, Error> {
        let b = zip.get(i..i + 2).ok_or("zip: truncated")?;
        Ok(u16::from_le_bytes([b[0], b[1]]) as usize)
    };
    let u32_at = |i: usize| -> Result<usize, Error> {
        let b = zip.get(i..i + 4).ok_or("zip: truncated")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    // The end of the central directory, then its entries.
    let end = (0..zip.len().saturating_sub(21))
        .rev()
        .find(|&i| zip[i..].starts_with(b"PK\x05\x06"))
        .ok_or("zip: no central directory")?;
    let mut at = u32_at(end + 16)?;
    for _ in 0..u16_at(end + 10)? {
        if !zip[at..].starts_with(b"PK\x01\x02") {
            return Err("zip: broken central directory".into());
        }
        let (method, size) = (u16_at(at + 10)?, u32_at(at + 20)?);
        let (name_len, extra_len, comment_len) =
            (u16_at(at + 28)?, u16_at(at + 30)?, u16_at(at + 32)?);
        let name = zip
            .get(at + 46..at + 46 + name_len)
            .ok_or("zip: truncated")?;
        if name.ends_with(suffix.as_bytes()) {
            let local = u32_at(at + 42)?;
            let data = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
            let data = zip.get(data..data + size).ok_or("zip: truncated")?;
            return match method {
                0 => Ok(data.to_vec()),
                8 => miniz_oxide::inflate::decompress_to_vec(data)
                    .map_err(|e| format!("zip: {e:?}").into()),
                _ => Err(format!("zip: unknown compression {method}").into()),
            };
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    Err(format!("zip: no *{suffix} in it").into())
}

/// The lidar terrain around the map: the region's tiles covering it.
struct Dgm1 {
    size: i64,
    /// The south-west tile's index (UTM metres / tile size), and the tiles along east and
    /// north from it.
    first: (i64, i64),
    columns: i64,
    rows: i64,
    /// Column-major: east, then north; only the tiles asked for.
    tiles: Vec<Option<Vec<f32>>>,
}

impl Dgm1 {
    /// The tiles covering these boxes (UTM east and north ranges, m), each with what needs
    /// it (for the message when there's no lidar there).
    fn fetch(region: Region, boxes: &[survey::Area]) -> Result<Self, Error> {
        let size = region.tile_size();
        let km = |i: i64| i * size / 1000;
        let wanted = survey::covering(size, boxes);
        let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
        for &(e, n) in wanted.keys() {
            lo = (lo.0.min(e), lo.1.min(n));
            hi = (hi.0.max(e), hi.1.max(n));
        }
        let (columns, rows) = (hi.0 - lo.0 + 1, hi.1 - lo.1 + 1);
        let mut tiles = vec![None; (columns * rows) as usize];
        eprintln!("lidar: {} tiles", wanted.len());
        for (&(e, n), what) in &wanted {
            let tile = region.tile(km(e), km(n)).map_err(|err| {
                format!(
                    "no lidar for {what}: {region:?}'s tile {}_{}: {err}",
                    km(e),
                    km(n)
                )
            })?;
            tiles[((e - lo.0) * rows + n - lo.1) as usize] = Some(tile);
        }
        Ok(Self {
            size,
            first: lo,
            columns,
            rows,
            tiles,
        })
    }

    /// Height of the one-metre pixel whose south-west corner is (east, north); NaN in a
    /// tile not fetched.
    fn pixel(&self, east: i64, north: i64) -> f64 {
        let size = self.size;
        let (e, n) = (
            east.div_euclid(size) - self.first.0,
            north.div_euclid(size) - self.first.1,
        );
        if e < 0 || n < 0 || e >= self.columns || n >= self.rows {
            return f64::NAN;
        }
        let Some(tile) = &self.tiles[(e * self.rows + n) as usize] else {
            return f64::NAN;
        };
        // Rows run from north to south.
        let (col, row) = (east.rem_euclid(size), size - 1 - north.rem_euclid(size));
        tile[(row * size + col) as usize] as f64
    }

    /// The heights of the tile whose south-west corner is at `(e, n)` km (rows from north
    /// to south), if fetched.
    fn tile_at(&self, (e, n): (i64, i64)) -> Option<&[f32]> {
        let km = self.size / 1000;
        if e.rem_euclid(km) != 0 || n.rem_euclid(km) != 0 {
            return None;
        }
        let (e, n) = (e / km - self.first.0, n / km - self.first.1);
        if e < 0 || n < 0 || e >= self.columns || n >= self.rows {
            return None;
        }
        self.tiles[(e * self.rows + n) as usize].as_deref()
    }

    /// Bilinear between pixel centres.
    fn sample(&self, east: f64, north: f64) -> f64 {
        let (x, y) = (east - 0.5, north - 0.5);
        let (ix, iy) = (x.floor() as i64, y.floor() as i64);
        let (fx, fy) = (x - ix as f64, y - iy as f64);
        let row = |iy| self.pixel(ix, iy) * (1.0 - fx) + self.pixel(ix + 1, iy) * fx;
        row(iy) * (1.0 - fy) + row(iy + 1) * fy
    }
}

/// Kind, width and whether it's a path (not a road for cars: footways, cycleways, paths,
/// bridleways, pedestrian streets) of a road, a path or a waterway; `None` for anything
/// else (steps too).
fn road_style(tags: &Tags) -> Option<(RoadKind, f64, bool)> {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    // Rails are paths of their own kind (`rails.rs`).
    if rails::is_rail(tags) {
        return Some((RoadKind::Ballast, rails::BED, true));
    }
    if let Some(waterway) = tag("waterway") {
        let width = match waterway {
            "river" => 6.0,
            "stream" | "canal" => 1.5,
            "drain" | "ditch" => 0.8,
            _ => return None,
        };
        return Some((RoadKind::Water, width, false));
    }
    let number = |k: &str| tag(k).and_then(|v| v.trim_end_matches('m').trim().parse::<f64>().ok());
    let path_width = match tag("highway")? {
        "cycleway" => Some(2.5),
        "footway" => Some(2.0),
        "path" | "bridleway" => Some(1.5),
        // Pedestrian streets, not their areas (paved land, `land_class`).
        "pedestrian" if tag("area") != Some("yes") => Some(6.0),
        _ => None,
    };
    if let Some(default_width) = path_width {
        let width = number("width").unwrap_or(default_width).clamp(1.0, 15.0);
        let kind = match surface_kind(tag("surface")) {
            Some(kind) => kind,
            // Untagged: forest trails are earth, the rest asphalt.
            None if tag("highway") == Some("path") || tag("highway") == Some("bridleway") => {
                RoadKind::Dirt
            }
            None => RoadKind::Asphalt,
        };
        return Some((kind, width, true));
    }
    let default_width = match (tag("highway")?, tag("service")) {
        ("motorway" | "trunk" | "primary", _) => 7.0,
        ("secondary", _) => 6.5,
        ("tertiary" | "motorway_link" | "trunk_link" | "primary_link" | "secondary_link", _) => 6.0,
        ("residential" | "tertiary_link", _) => 5.0,
        ("unclassified" | "living_street", _) => 4.5,
        ("service", Some("parking_aisle")) => 5.5,
        ("service", Some("driveway")) => 3.0,
        ("service", _) => 3.5,
        ("track", _) => 2.8,
        _ => return None,
    };
    // Prefer explicit tags: `width` in metres (possibly with a unit), else lanes of 3 m;
    // the motorway's carriageways by their cross-section (`motorway.rs`).
    let width = number("width")
        .or_else(|| number("lanes").map(|lanes| lanes * 3.0 + 0.5))
        .unwrap_or(default_width);
    let width = motorway::carriageway(tags)
        .map_or(width, |(width, _)| width)
        .clamp(2.0, 15.0);
    let kind = match surface_kind(tag("surface")) {
        Some(kind) => kind,
        // Untagged (or unknown): tracks by their grade, other roads asphalt.
        None if tag("highway") == Some("track") => match tag("tracktype") {
            Some("grade1") => RoadKind::Asphalt,
            Some("grade4" | "grade5") => RoadKind::Dirt,
            _ => RoadKind::Gravel,
        },
        None => RoadKind::Asphalt,
    };
    Some((kind, width, false))
}

/// The road kind OSM's `surface` stands for, if it's one we know.
fn surface_kind(surface: Option<&str>) -> Option<RoadKind> {
    Some(match surface.map(|s| s.split(':').next().unwrap_or(s))? {
        "asphalt" | "concrete" | "paved" | "chipseal" | "metal" => RoadKind::Asphalt,
        "paving_stones" | "sett" | "cobblestone" | "unhewn_cobblestone" | "grass_paver"
        | "bricks" => RoadKind::Cobbles,
        "gravel" | "fine_gravel" | "compacted" | "pebblestone" | "unpaved" | "shells" => {
            RoadKind::Gravel
        }
        "ground" | "dirt" | "earth" | "grass" | "mud" | "sand" | "wood" | "woodchips" => {
            RoadKind::Dirt
        }
        _ => return None,
    })
}

/// The OSM element a building comes from: a closed way, or a multipolygon relation.
#[derive(Clone, Copy)]
enum Source {
    Way(i64),
    Relation(i64),
}

impl std::fmt::Display for Source {
    /// As the conflict markers name it (the map editor reads "building <way id>").
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Way(id) => write!(f, "building {id}"),
            Self::Relation(id) => write!(f, "building relation {id}"),
        }
    }
}

struct Building {
    source: Source,
    /// `building:levels` from OSM, or 0 if not tagged.
    levels: f64,
    /// Outline in local metres, not closed.
    points: Vec<Point>,
    /// A piece of a split outline: the game gives it a flat roof.
    piece: bool,
    /// What it is as its tags say (`houses::kind`; `tagged`: they do; `purpose.rs` has the
    /// last word); its tagged roof shape and colours (sRGB).
    kind: u8,
    tagged: Option<u8>,
    roof: u8,
    roof_colour: Option<[u8; 3]>,
    wall_colour: Option<[u8; 3]>,
    /// May have a front garden (not tagged `garden=no`).
    garden: bool,
}

/// Per building, what the survey says its biggest building with its middle in the outline is
/// for. `origin`: UTM of the local metres' origin.
fn under_outlines(
    survey: &[lod2::Lod2],
    buildings: &[Building],
    origin: Point,
) -> Vec<Option<lod2::Purpose>> {
    let cell = |p: Point| ((p.0 / 32.0).floor() as i64, (p.1 / 32.0).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<(Point, f64, lod2::Purpose)>> = HashMap::new();
    for b in survey {
        let Some(ring) = b.grounds.iter().filter_map(|g| g.rings.first()).next() else {
            continue;
        };
        let ring: Vec<Point> = (ring.iter())
            .map(|p| (p[0] - origin.0, origin.1 - p[1]))
            .collect();
        let c = geometry::middle(&ring);
        let found = (c, geometry::area(&ring), b.purpose);
        grid.entry(cell(c)).or_default().push(found);
    }
    (buildings.iter())
        .map(|b| {
            let (lo, hi) = geometry::bounds(&b.points);
            let (a, z) = (cell(lo), cell(hi));
            (a.0..=z.0)
                .flat_map(|x| (a.1..=z.1).map(move |y| (x, y)))
                .flat_map(|c| grid.get(&c).into_iter().flatten())
                .filter(|(c, ..)| geometry::inside(&b.points, *c))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|&(_, _, purpose)| purpose)
        })
        .collect()
}

/// What tells the shops and workshops (`premises::tell`), per building: of all the pieces
/// of its outline together. `kinds`, `purposes`: each one's kind and what the survey says of it
/// (told where it has no shape). `works`: whether a building is on industry's or trade's land.
fn premises_told<'a>(
    buildings: &[Building],
    (kinds, purposes): (&[u8], &[Option<lod2::Purpose>]),
    (shapes, owners): (&[shapes::Shape], &[Vec<usize>]),
    osm: &'a Osm,
    works: &dyn Fn(usize) -> bool,
) -> Vec<premises::Told<'a>> {
    static NO_TAGS: Tags = Tags::new();
    // Per outline: its area, its survey parts' (all, homes', businesses'), its biggest part
    // and that one's eaves.
    #[derive(Default)]
    struct Sum {
        area: f64,
        parts: [f64; 3],
        biggest: (f64, f64),
    }
    let mut sums: HashMap<u64, Sum> = HashMap::new();
    for b in buildings {
        sums.entry(building_id(b.source)).or_default().area += geometry::area(&b.points);
    }
    for (part, &owner) in (shapes.iter().zip(owners)).flat_map(|(s, o)| s.parts.iter().zip(o)) {
        let sum = sums
            .entry(building_id(buildings[owner].source))
            .or_default();
        let area = part.area();
        sum.parts[0] += area;
        sum.parts[1] += area * f64::from(u8::from(part.purpose == lod2::Purpose::Home));
        sum.parts[2] += area * f64::from(u8::from(part.purpose == lod2::Purpose::Business));
        if area > sum.biggest.0 {
            sum.biggest = (area, part.eave());
        }
    }
    (buildings.iter().enumerate())
        .map(|(k, b)| {
            let sum = &sums[&building_id(b.source)];
            let [all, homes, business] = sum.parts;
            let mostly = |share: f64, purpose| match all > 0.0 {
                true => share > 0.5 * all,
                false => purposes[k] == Some(purpose),
            };
            let tags = match b.source {
                Source::Way(id) => osm.ways.get(&id).map(|w| &w.meta.tags),
                Source::Relation(id) => osm.relations.get(&id).map(|r| &r.meta.tags),
            };
            premises::Told {
                tags: tags.unwrap_or(&NO_TAGS),
                kind: kinds[k],
                area: sum.area,
                home: mostly(homes, lod2::Purpose::Home),
                eave: sum.biggest.1,
                business: mostly(business, lod2::Purpose::Business),
                works: works(k),
            }
        })
        .collect()
}

/// Every roof's tone (`roofs.rs`): sets the parts', gives the buildings' (their biggest
/// part's; a fitted box's by its outline).
fn roof_tones(
    shapes: &mut [shapes::Shape],
    owners: &[Vec<usize>],
    (buildings, kinds): (&[Building], &[u8]),
    roads: &[Road],
    frame: &Frame,
    seen: &surfaces::Seen,
) -> Result<Vec<u8>, Error> {
    let mut list: Vec<roofs::Roof> = Vec::new();
    let mut told: Vec<roofs::Told> = Vec::new();
    // Homes, farm buildings and halls, the small ones: roofs alike.
    let sort = |kind: u8| match kind {
        houses::BARN | houses::SHED => 1,
        houses::HALL | houses::PLAIN | houses::FIRE_STATION => 2,
        houses::GARAGE | houses::CARPORT => 3,
        _ => 0,
    };
    let middle = |ring: &[Point]| {
        let n = ring.len().max(1) as f64;
        ring.iter()
            .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n))
    };
    let mut shaped = vec![false; buildings.len()];
    for (shape, owners) in shapes.iter().zip(owners) {
        for &b in &shape.covers {
            shaped[b] = true;
        }
        for (part, &building) in shape.parts.iter().zip(owners) {
            list.push(roofs::Roof {
                faces: (part.faces.iter().filter(|f| f.roof))
                    .map(|f| {
                        (f.points.iter())
                            .map(|p| [p[0], p[1], p[2] - part.ground])
                            .collect()
                    })
                    .collect(),
            });
            told.push(roofs::Told {
                at: middle(&part.footprint[0]),
                building,
                sort: sort(part.kind),
                tone: None,
            });
        }
    }
    let parts = list.len();
    // (A box's roof some 5 m up.)
    let boxes: Vec<usize> = (0..buildings.len()).filter(|&b| !shaped[b]).collect();
    for &b in &boxes {
        let points = &buildings[b].points;
        list.push(roofs::Roof {
            faces: vec![points.iter().map(|p| [p.0, p.1, 5.0]).collect()],
        });
        told.push(roofs::Told {
            at: middle(points),
            building: b,
            sort: sort(kinds[b]),
            tone: None,
        });
    }
    if !matches!(seen.blocks, (0, 0)) {
        let samples: Vec<Point> = (roads.iter())
            .filter(|r| r.kind == RoadKind::Asphalt && r.drivable() && !r.path && !r.bridge)
            .flat_map(|r| r.points.iter().step_by(2).copied())
            .collect();
        let measured = roofs::tones(&list, &samples, (frame.east, frame.north), &|p| {
            seen.lean(p)
        })?;
        for (t, tone) in told.iter_mut().zip(measured) {
            t.tone = tone;
        }
    }
    let unsure = told.iter().filter(|t| t.tone.is_none()).count();
    let settled = roofs::settle(&told);
    let mut of_tone = [0; format::looks::TONES];
    for &t in &settled {
        of_tone[usize::from(t)] += 1;
    }
    let mut of_kind = [0; houses::KINDS];
    let mut tones = vec![format::looks::NO_TONE; buildings.len()];
    let mut biggest = vec![0.0; buildings.len()];
    let mut k = 0;
    for (shape, owners) in shapes.iter_mut().zip(owners) {
        for (part, &owner) in shape.parts.iter_mut().zip(owners) {
            part.tone = settled[k];
            of_kind[usize::from(part.kind)] += 1;
            if part.area() > biggest[owner] {
                biggest[owner] = part.area();
                tones[owner] = part.tone;
            }
            k += 1;
        }
    }
    for (&b, &tone) in boxes.iter().zip(&settled[parts..]) {
        tones[b] = tone;
        of_kind[usize::from(kinds[b])] += 1;
    }
    eprintln!(
        "buildings and parts by kind (`houses`' numbers): {of_kind:?}; roofs by tone (untold, red, weathered, brown, grey, dark, metal): {of_tone:?}, {unsure} of them unsure, taken from beside"
    );
    Ok(tones)
}

/// The plots, their front gardens and the generated borders and front fences (one per
/// shared edge, none standing alone), among the mapped `barriers`.
fn plots_and_borders(
    map: &plots::Map,
    barriers: &[fences::Fence],
) -> (plots::Plots, gardens::Gardens, Vec<fences::Fence>) {
    let plots = plots::plots(map);
    let mut gardens = gardens::gardens(map, &plots);
    // A front fence and a border of the plot beside along the same street: one; then
    // no border left standing alone.
    let fronts = std::mem::take(&mut gardens.fences)
        .into_iter()
        .map(|f| (f, false))
        .chain(plots.lines.iter().cloned());
    let borders = plots.fences.iter().map(|f| (f.clone(), true));
    let (borders, fronts): (Vec<_>, Vec<_>) = plots::one_border(fronts.chain(borders).collect())
        .into_iter()
        .partition(|(_, border)| *border);
    let mut generated: Vec<fences::Fence> = fronts.into_iter().map(|(f, _)| f).collect();
    let others: Vec<fences::Fence> = barriers.iter().chain(&generated).cloned().collect();
    let all: Vec<plots::Drive> = plots.drives.iter().chain(&plots.paths).copied().collect();
    let index = plots::DriveIndex::new(&all);
    let borders: Vec<fences::Fence> = borders.into_iter().map(|(f, _)| f).collect();
    generated.extend(plots::attached(borders, &others, map, &index, &all));
    (plots, gardens, generated)
}

/// The fences, drives and paths as `BAKE_SURFACES`' pictures draw them (none without it):
/// hedges green, mesh and wire white, panels orange, walls red, rails yellow, guard rails
/// grey, the survey's walls and panels (a width of their own) magenta; drives blue, paths
/// cyan; farmyards' cells pink.
fn lines_after(
    fences: &[fences::Fence],
    drives: &[plots::Drive],
    yards: &[Point],
) -> Vec<surfaces::Line> {
    if std::env::var("BAKE_SURFACES").is_err() {
        return Vec::new();
    }
    let fences = fences.iter().map(|f| {
        let colour = match f.kind {
            k if f.width > 0.0 && k != fences::FenceKind::Hedge => [255, 0, 255],
            fences::FenceKind::Hedge => [120, 255, 0],
            fences::FenceKind::Metal => [255, 255, 255],
            fences::FenceKind::Panel => [255, 140, 0],
            fences::FenceKind::Wall | fences::FenceKind::LowWall => [255, 0, 0],
            fences::FenceKind::YardWall | fences::FenceKind::Post => [255, 0, 255],
            fences::FenceKind::Leaf => [0, 255, 120],
            fences::FenceKind::Rails => [255, 230, 0],
            fences::FenceKind::GuardRail => [150, 150, 150],
        };
        surfaces::Line {
            points: f.points.clone(),
            colour,
        }
    });
    let drives = drives.iter().map(|d| {
        let mut points = d.corners();
        points.push(points[0]);
        let colour = if d.kind == plots::DriveKind::Path {
            [0, 230, 230]
        } else {
            [30, 80, 255]
        };
        surfaces::Line { points, colour }
    });
    let yards = yards.iter().map(|&p| surfaces::Line {
        points: vec![(p.0 - 0.25, p.1), (p.0 + 0.25, p.1)],
        colour: [255, 80, 160],
    });
    yards.chain(fences).chain(drives).collect()
}

/// A building's id as the game hashes it: a way's, or a relation's with bit 62 set.
fn building_id(source: Source) -> u64 {
    match source {
        Source::Way(id) => id as u64,
        Source::Relation(id) => id as u64 | 1 << 62,
    }
}

/// Adds a building outline (not closed) around its courtyards, in pieces that each fill
/// the rectangle the game builds (`split.rs`). The pieces of a split outline all get its
/// storeys (when untagged, as the game guesses them for the whole outline).
fn add_building(
    buildings: &mut Vec<Building>,
    source: Source,
    tags: &Tags,
    outline: &[Point],
    courtyards: &[Vec<Point>],
) -> usize {
    let levels = tags
        .get("building:levels")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0.0);
    let pieces = split::split(outline, courtyards);
    let count = pieces.len();
    let levels = if pieces.len() > 1 && levels <= 0.0 {
        if split::fit(outline).0 > 60.0 {
            2.0
        } else {
            1.0
        }
    } else {
        levels
    };
    for points in pieces {
        buildings.push(Building {
            source,
            levels,
            points,
            piece: count > 1,
            kind: houses::kind(tags),
            tagged: houses::tagged(tags),
            roof: houses::roof_shape(tags),
            roof_colour: houses::colour(tags.get("roof:colour")),
            wall_colour: houses::colour(tags.get("building:colour")),
            garden: tags.get("garden").is_none_or(|g| g != "no"),
        });
    }
    count
}

/// Whether an area is industry's or trade's land.
fn works_land(tags: &Tags) -> bool {
    (tags.get("landuse"))
        .is_some_and(|l| matches!(l.as_str(), "industrial" | "commercial" | "retail"))
}

struct Area {
    class: u8,
    /// Its way's or relation's id.
    id: i64,
    /// An orchard (its trees are fruit trees).
    orchard: bool,
    /// A farmyard (`landuse=farmyard`: the plots read its yard from the photo more readily).
    farmyard: bool,
    /// Industry or trade (`purpose.rs`: no barns there).
    works: bool,
    /// Closed rings (outer and inner alike; filled with the even-odd rule).
    rings: Vec<Vec<Point>>,
    /// It reaches into the box the map file was first imported for (`Osm::bounds`' first):
    /// such fields take their colours in turn as they always did, the others by their id
    /// (so importing more never changes the colours of the fields already there).
    first: bool,
    /// A parking lot (`lots.rs`): paved land for the bake's own uses, but the file has the
    /// class beneath it (the game draws the lot on its own outline).
    lot: bool,
}

/// The ids of the nodes made where a way is clipped at the map's edge count up from here
/// (far from OSM's ids and the editor's negative new ones).
const CLIPPED: i64 = i64::MIN / 2;

/// The runs of a way's points (`at` gives each one's place) more than `margin` in from the
/// map's edge (the outline of its chunks), each clipped where it comes within `margin` of
/// it with a point `make` makes there (from the place and the point outside). A stretch
/// passing through between two points outside is left out.
fn clip<T: Clone>(
    points: &[T],
    map: &chunks::Chunks,
    margin: f64,
    at: impl Fn(&T) -> Point,
    mut make: impl FnMut(Point, &T) -> T,
) -> Vec<Vec<T>> {
    let inside = |p: Point| map.inside(p, margin);
    // Where the segment from a (inside) to b (outside) comes within `margin` of the edge.
    let exit = |a: Point, b: Point| map.exit(a, b, margin);
    let mut runs = Vec::new();
    let mut run: Vec<T> = Vec::new();
    for (i, point) in points.iter().enumerate() {
        let p = at(point);
        let before = i.checked_sub(1).map(|j| &points[j]);
        match (before, inside(p)) {
            (Some(b), true) if !inside(at(b)) => run.push(make(exit(p, at(b)), b)),
            (Some(_), false) if !run.is_empty() => {
                run.push(make(exit(at(run.last().unwrap()), p), point));
                runs.push(std::mem::take(&mut run));
            }
            _ => {}
        }
        if inside(p) {
            run.push(point.clone());
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

/// Whether the line through `points` crosses any of `lines`.
fn crosses(points: &[Point], lines: &[Vec<Point>]) -> bool {
    let side = |o: Point, a: Point, b: Point| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let cross = |a: Point, b: Point, c: Point, d: Point| {
        side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
    };
    points.windows(2).any(|s| {
        lines
            .iter()
            .flat_map(|line| line.windows(2))
            .any(|t| cross(s[0], s[1], t[0], t[1]))
    })
}

/// A way's points in local metres (missing or deleted nodes are skipped).
fn points(osm: &Osm, refs: &[i64], frame: &Frame) -> Vec<Point> {
    (nodes(osm, refs, frame).into_iter().map(|(_, p)| p)).collect()
}

/// The same, each with its node.
fn nodes(osm: &Osm, refs: &[i64], frame: &Frame) -> Vec<(i64, Point)> {
    refs.iter()
        .filter_map(|r| {
            let node = osm.nodes.get(r).filter(|n| !n.meta.deleted())?;
            Some((*r, frame.to_local(node.lat, node.lon)))
        })
        .collect()
}

/// The chunks (columns or rows of `count`) the grid's vertices `v` cells along are on: two at
/// a side they share, else the same one twice.
fn chunks_at(v: usize, count: usize) -> [usize; 2] {
    let c = (v / CHUNK_CELLS).min(count - 1);
    if v.is_multiple_of(CHUNK_CELLS) && v > 0 {
        [c - 1, c]
    } else {
        [c, c]
    }
}

/// Joins the member ways of a multipolygon that `take` takes into closed rings (closed:
/// the first point again at the end); unclosable pieces are dropped.
fn rings(
    osm: &Osm,
    members: &[osm::Member],
    frame: &Frame,
    take: impl Fn(&osm::Member) -> bool,
) -> Vec<Vec<Point>> {
    let mut pieces: Vec<Vec<i64>> = members
        .iter()
        .filter(|m| m.kind == "way" && take(m))
        .filter_map(|m| osm.ways.get(&m.id))
        .filter(|w| !w.meta.deleted())
        .map(|w| w.refs.clone())
        .collect();
    let mut rings = Vec::new();
    while let Some(mut ring) = pieces.pop() {
        while ring.first() != ring.last() {
            let end = *ring.last().unwrap();
            let Some(i) = pieces
                .iter()
                .position(|p| p.first() == Some(&end) || p.last() == Some(&end))
            else {
                break;
            };
            let mut next = pieces.swap_remove(i);
            if next.first() != Some(&end) {
                next.reverse();
            }
            ring.extend(&next[1..]);
        }
        if ring.len() >= 4 && ring.first() == ring.last() {
            rings.push(points(osm, &ring, frame));
        }
    }
    rings
}

/// Everything the map uses in a lat/lon box around the map, with one Overpass query: the
/// ways with tags that roads, buildings or land use read, the world's detail
/// (`detail::clauses`), the multipolygon relations, and
/// (recursively) all their member ways and nodes, also those outside the box (the bake
/// clips to the map in local metres). Tags the bake doesn't need are dropped.
fn fetch_osm(center: Point, (half_x, half_z): Point) -> Result<Osm, Error> {
    let degrees = |m: f64| (m * 1.1 / 6_371_000.0).to_degrees();
    let (dlat, dlon) = (
        degrees(half_z),
        degrees(half_x) / center.0.to_radians().cos(),
    );
    let (lat, lon) = center;
    fetch_osm_box([lat - dlat, lon - dlon, lat + dlat, lon + dlon])
}

/// What `fetch_osm` fetches, in a lat/lon box (south, west, north, east); the box goes
/// into the bounds.
fn fetch_osm_box(geo: [f64; 4]) -> Result<Osm, Error> {
    let bbox = format!("{:.6},{:.6},{:.6},{:.6}", geo[0], geo[1], geo[2], geo[3]);
    let ways: String = [
        "highway",
        "building",
        "waterway",
        "landuse",
        "natural",
        "leisure",
        "amenity",
        "area:highway",
        "barrier",
    ]
    .iter()
    .map(|key| format!("way[\"{key}\"]({bbox});"))
    .collect();
    let detail = detail::clauses(&bbox);
    let query = format!(
        "[out:xml][timeout:600];\
         ({ways}{detail}relation[\"type\"=\"multipolygon\"]({bbox}););(._;>;);out body;"
    );
    // Named by the query too.
    let hash = fnv(query.as_bytes());
    let xml = cached(&format!("osm_{bbox}_{:08x}.xml", hash as u32), || {
        overpass(&query, &bbox)
    })?;
    let mut osm = Osm::parse(&String::from_utf8(xml)?)?;
    osm.strip_tags();
    osm.bounds.push(geo);
    Ok(osm)
}

/// Posts an Overpass query (about `what`, for the log) and returns the answer. The public
/// servers answer 429, 502 or 504 when they're busy (or a page without data when broken):
/// each is tried in turn, then again after a minute, five rounds at most.
fn overpass(query: &str, what: &str) -> Result<Vec<u8>, Error> {
    for attempt in 1.. {
        for server in OVERPASS {
            eprintln!("POST {server} ({what})");
            match ureq::post(*server)
                .header("User-Agent", USER_AGENT)
                .send_form([("data", query)])
            {
                Ok(response) => {
                    let body = read_body(response)?;
                    // A broken server answers 200 with an error page instead of data.
                    if !body.windows(4).any(|w| w == b"<osm") {
                        let text = String::from_utf8_lossy(&body);
                        let error = text.split("Error</strong>:").nth(1).unwrap_or(&text);
                        eprintln!("  no data: {}", error.chars().take(120).collect::<String>());
                        continue;
                    }
                    return Ok(body);
                }
                Err(ureq::Error::StatusCode(code @ (429 | 502 | 504))) => {
                    eprintln!("  busy ({code})");
                }
                Err(e) => eprintln!("  {e}"),
            }
        }
        if attempt == 5 {
            break;
        }
        eprintln!("  retrying in a minute");
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
    Err("no Overpass server answered".into())
}

/// The keys `retag` brings back: those added to `osm::KEEP` after the maps were imported
/// (sidewalks, cycle lanes and their kinds, paths' use, roofs and colours, lanes per direction with their
/// turns and changes, crossings: retag reads nodes too; parking lots' kinds).
const RETAG: &[&str] = &[
    "bicycle",
    "building:colour",
    "change:lanes",
    "change:lanes:backward",
    "change:lanes:forward",
    "crossing",
    "crossing:markings",
    "crossing_ref",
    "cycleway",
    "cycleway:both",
    "cycleway:both:lane",
    "cycleway:lane",
    "cycleway:left",
    "cycleway:left:lane",
    "cycleway:right",
    "cycleway:right:lane",
    "foot",
    "footway",
    "junction",
    "lanes:backward",
    "lanes:forward",
    "parking",
    "roof:colour",
    "roof:levels",
    "roof:shape",
    "segregated",
    "sidewalk",
    "sidewalk:both",
    "sidewalk:left",
    "sidewalk:right",
    "sidewalk:width",
    "turn:lanes",
    "turn:lanes:backward",
    "turn:lanes:forward",
];

/// Adds the tags in `RETAG` that the map file's roads, paths and buildings lack, from
/// a fresh extract (Overpass, or the OSM file `extract`): of the map's bounds, or with a
/// chunk list (`list`: centre and list file) of its chunks, in boxes as `import` fetches
/// them. It only adds, never changes a value or touches a deleted element, and never adds
/// elements (`import` does). Prints how many tags it added per key.
fn retag(map: &str, extract: Option<&str>, list: Option<(&str, &str, &str)>) -> Result<(), Error> {
    let mut osm = Osm::parse(&std::fs::read_to_string(map)?)?;
    let boxes: Vec<[f64; 4]> = if let Some((lat, lon, list)) = list {
        let (center, chunks) = extent(lat, lon, list)?;
        let frame = Frame::in_zone(center.0, center.1, Region::at(center)?.zone());
        (chunks.boxes(|_| false).iter())
            .map(|b| geo_box(&chunks, &frame, *b))
            .collect()
    } else if extract.is_none() {
        if osm.bounds.is_empty() {
            return Err(format!("{map} has no bounds").into());
        }
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for [minlat, minlon, maxlat, maxlon] in &osm.bounds {
            lo = (lo.0.min(*minlat), lo.1.min(*minlon));
            hi = (hi.0.max(*maxlat), hi.1.max(*maxlon));
        }
        vec![[lo.0, lo.1, hi.0, hi.1]]
    } else {
        Vec::new()
    };
    let mut added: std::collections::BTreeMap<String, usize> = Default::default();
    let mut take = |fresh: &Osm| {
        for (key, count) in osm.retag(fresh, RETAG) {
            *added.entry(key.to_string()).or_default() += count;
        }
    };
    if let Some(path) = extract {
        take(&Osm::parse(&std::fs::read_to_string(path)?)?);
    }
    for b in boxes {
        let bbox = format!("{:.6},{:.6},{:.6},{:.6}", b[0], b[1], b[2], b[3]);
        // Ways and relations by their tags, crossing nodes whole (a node needs its
        // place to be read).
        let query = format!(
            "[out:xml][timeout:600];(way[\"highway\"]({bbox});way[\"building\"]({bbox});\
             relation[\"building\"]({bbox}););out tags;\
             (node[\"crossing\"]({bbox});node[\"crossing_ref\"]({bbox});\
             node[\"crossing:markings\"]({bbox}););out;"
        );
        // (Cached by the query: a changed query fetches afresh.)
        let hash = fnv(query.as_bytes());
        let name = format!("retag_{hash:016x}_{bbox}.xml");
        let xml = cached(&name, || overpass(&query, &bbox))?;
        take(&Osm::parse(&String::from_utf8(xml)?)?);
    }
    std::fs::write(map, osm.write())?;
    eprintln!("{map}: added {} tags", added.values().sum::<usize>());
    for (key, count) in &added {
        eprintln!("  {key}: {count}");
    }
    Ok(())
}

const USAGE: &str = "usage:
  bake import <lat> <lon> <width_m>[x<height_m>]|<map.chunks> <map.osm>
  bake retag <map.osm> [<extract.osm>]
  bake retag <map.osm> <lat> <lon> <map.chunks>
  bake detail <map.osm> <lat> <lon> <map.chunks>
  bake shops <map.osm> <extract.osm>
  bake shops <map.osm> <lat> <lon> <map.chunks>
  bake tiles <lat> <lon> <map.chunks>
  bake fetch dgm1|lod2|dop40|dom20|cir40 <lat> <lon> <map.chunks> [<east_km>_<north_km> …]
  bake route <map.osm> <lat> <lon> <map.chunks> <relation id>
  bake canopy <east_km>_<north_km> <x> <y> <cells> <out.png>
  bake photo <east_km>_<north_km> <out.png>
  bake parcels <east>_<north> <out.png>
  bake parcels <map.parcels>
  bake <map.osm> <lat> <lon> <width_m>[x<height_m>]|<map.chunks> <out_file>";

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command, lat, lon, size, map] if command == "import" => import(lat, lon, size, map),
        [command, map] if command == "retag" => retag(map, None, None),
        [command, map, extract] if command == "retag" => retag(map, Some(extract), None),
        [command, map, lat, lon, list] if command == "retag" => {
            retag(map, None, Some((lat, lon, list)))
        }
        [command, map, lat, lon, list] if command == "detail" => {
            detail::detail(map, lat, lon, list)
        }
        [command, map, extract] if command == "shops" => premises::shops(map, Some(extract), None),
        [command, map, lat, lon, list] if command == "shops" => {
            premises::shops(map, None, Some((lat, lon, list)))
        }
        [command, lat, lon, list] if command == "tiles" => survey::list(lat, lon, list),
        [command, product, lat, lon, list, tiles @ ..] if command == "fetch" => {
            survey::fetch(product, lat, lon, list, tiles)
        }
        [command, map, lat, lon, list, id] if command == "route" => {
            let (center, chunks) = extent(lat, lon, list)?;
            let frame = Frame::in_zone(center.0, center.1, Region::at(center)?.zone());
            rails::route(map, id.parse()?, |lat, lon| {
                chunks.has(frame.to_local(lat, lon))
            })
        }
        [command, tile, out] if command == "photo" => photo::picture(tile, out),
        [command, tile, out] if command == "parcels" => parcels::draw(tile, out),
        [command, list] if command == "parcels" => parcels::check_all(list),
        [command, tile, x, y, size, dir] if command == "canopy" => {
            canopy::picture(tile, x.parse()?, y.parse()?, size.parse()?, dir)
        }
        [map, lat, lon, size, out] => bake(map, lat, lon, size, out),
        _ => Err(USAGE.into()),
    }
}

/// The traced parcels of the places listed beside the chunk list `size`
/// (`map/<name>.parcels`), if any: which are the street's told by the roads.
fn traced_parcels(
    size: &str,
    frame: &osm::Frame,
    roads: &[Road],
    driveways: &[bool],
) -> Result<Option<parcels::Parcels>, Error> {
    let list = std::path::Path::new(size).with_extension("parcels");
    if !size.ends_with(".chunks") || !list.exists() {
        return Ok(None);
    }
    let places = parcels::places(&std::fs::read_to_string(list)?)?;
    let mut parcels = parcels::Parcels::load(&places, (frame.east, frame.north))?;
    parcels.streets(
        (roads.iter().enumerate())
            .filter(|(r, road)| road.drivable() && !road.path && !road.bridge && !driveways[*r])
            .map(|(_, road)| road.points.as_slice()),
        (roads.iter())
            .filter(|road| road.kind == RoadKind::Ballast)
            .map(|road| road.points.as_slice()),
    );
    eprintln!(
        "{} parcels traced on {} tiles, {} of them the street's",
        parcels.list.len(),
        places.len(),
        parcels.street.iter().filter(|&&s| s).count()
    );
    Ok(Some(parcels))
}

/// The map's centre, and its chunks: those of the chunk list `size` names (a `.chunks`
/// file), else a rectangle of that size (`<width>[x<height>]` m, in whole chunks) round
/// the centre.
fn extent(lat: &str, lon: &str, size: &str) -> Result<(Point, chunks::Chunks), Error> {
    let center = (lat.parse()?, lon.parse()?);
    if size.ends_with(".chunks") {
        let text = std::fs::read_to_string(size).map_err(|e| format!("chunk list {size}: {e}"))?;
        return Ok((center, chunks::Chunks::parse(&text)?));
    }
    let (width, height) = match size.split_once('x') {
        Some((w, h)) => (w.parse::<f64>()?, h.parse::<f64>()?),
        None => (size.parse()?, size.parse()?),
    };
    let chunk_count = |m: f64| (m / chunks::SIDE).round().max(1.0) as usize;
    let rectangle = chunks::Chunks::rectangle(chunk_count(width), chunk_count(height));
    Ok((center, rectangle))
}

/// The lat/lon box (south, west, north, east) round a box of chunks (`[x0, z0, x1, z1]`
/// on the grid, inclusive), 50 m wider all round.
fn geo_box(chunks: &chunks::Chunks, frame: &Frame, [x0, z0, x1, z1]: [i64; 4]) -> [f64; 4] {
    let (lo, _) = chunks.square((x0, z0));
    let (_, hi) = chunks.square((x1, z1));
    let (lo, hi) = ((lo.0 - 50.0, lo.1 - 50.0), (hi.0 + 50.0, hi.1 + 50.0));
    let mut geo = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in [(lo.0, lo.1), (hi.0, lo.1), (lo.0, hi.1), (hi.0, hi.1)] {
        let (lat, lon) = frame.to_geo(p);
        geo = [
            geo[0].min(lat),
            geo[1].min(lon),
            geo[2].max(lat),
            geo[3].max(lon),
        ];
    }
    geo
}

/// Whether the map file has OSM data for a chunk: it lies wholly within one of the boxes
/// imported (`Osm::bounds`).
fn imported(osm: &Osm, chunks: &chunks::Chunks, frame: &Frame, c: (i64, i64)) -> bool {
    let (lo, hi) = chunks.square(c);
    let corners = [(lo.0, lo.1), (hi.0, lo.1), (lo.0, hi.1), (hi.0, hi.1)].map(|p| frame.to_geo(p));
    osm.bounds.iter().any(|[s, w, n, e]| {
        corners
            .iter()
            .all(|&(lat, lon)| lat >= *s && lat <= *n && lon >= *w && lon <= *e)
    })
}

/// Adds what OpenStreetMap has to the map file (made if it doesn't exist), leaving
/// everything already in it as it is: in and around a rectangle of that size, or with a
/// chunk list, for the listed chunks the map file has nothing for yet (`imported`), in
/// boxes (`Chunks::boxes`), each box then in the file's bounds.
fn import(lat: &str, lon: &str, size: &str, map: &str) -> Result<(), Error> {
    let (center, chunks) = extent(lat, lon, size)?;
    let mut osm = match std::fs::read_to_string(map) {
        Ok(text) => Osm::parse(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Osm::default(),
        Err(e) => return Err(e.into()),
    };
    let mut added = 0;
    if size.ends_with(".chunks") {
        let frame = Frame::in_zone(center.0, center.1, Region::at(center)?.zone());
        let boxes = chunks.boxes(|c| imported(&osm, &chunks, &frame, c));
        let new = chunks
            .iter()
            .filter(|&c| !imported(&osm, &chunks, &frame, c))
            .count();
        eprintln!(
            "{new} of the {} chunks on the list have no OSM data yet: {} boxes to fetch",
            chunks.count(),
            boxes.len()
        );
        for (k, b) in boxes.iter().enumerate() {
            eprintln!("box {} of {}: chunks {b:?}", k + 1, boxes.len());
            added += osm.merge(fetch_osm_box(geo_box(&chunks, &frame, *b))?);
        }
    } else {
        let (cells_x, cells_z) = chunks.cells();
        let half = |cells: usize| cells as f64 * CELL / 2.0;
        added = osm.merge(fetch_osm(center, (half(cells_x), half(cells_z)))?);
    }
    std::fs::write(map, osm.write())?;
    eprintln!(
        "{map}: added {added} elements, now {} nodes, {} ways, {} relations",
        osm.nodes.len(),
        osm.ways.len(),
        osm.relations.len()
    );
    Ok(())
}

/// Bakes the map's chunks (`extent`: a chunk list, or a rectangle of that size round
/// (lat, lon)) from the map file and the lidar terrain.
fn bake(map: &str, lat: &str, lon: &str, size: &str, out: &str) -> Result<(), Error> {
    let (center, chunks) = extent(lat, lon, size)?;
    let region = Region::at(center)?;
    let frame = Frame::in_zone(center.0, center.1, region.zone());
    eprintln!(
        "terrain from {region:?}, UTM zone {} ({:.0} E, {:.0} N)",
        frame.zone, frame.east, frame.north
    );
    let (chunks_x, chunks_z) = (chunks.chunks_x, chunks.chunks_z);
    let (cells_x, cells_z) = chunks.cells();
    // The rectangle round the map's chunks (all of the grid below), its lower corner.
    let lo = chunks.lo();
    eprintln!(
        "{} chunks on the map, in the rectangle {chunks_x} × {chunks_z} from ({}, {}) m",
        chunks.count(),
        lo.0,
        lo.1
    );
    // Grid vertices per row, and conversions between vertex indices and local metres.
    let n = cells_x + 1;
    let grid_x = |i: usize| i as f64 * CELL + lo.0;
    let grid_z = |i: usize| i as f64 * CELL + lo.1;
    let index_x = |v: f64| ((v - lo.0) / CELL).clamp(0.0, cells_x as f64) as usize;
    let index_z = |v: f64| ((v - lo.1) / CELL).clamp(0.0, cells_z as f64) as usize;
    // The chunks the work reaches into: those on the map and the ring round them (the
    // lidar's filters, the roads' shoulders and the coarse vertices' averages read a little
    // past the edge). The rest of the rectangle is left at a level, never written.
    let near_chunks: Vec<bool> = (0..chunks_x * chunks_z)
        .map(|c| chunks.near(chunks.grid_chunk(c)))
        .collect();

    // Terrain: lidar heights, box-filtered over 3×3 metres to smooth out tiny bumps (near
    // roads more softly, `smooth.rs`, once the roads are known). Tiles only where chunks
    // near the map are.
    let boxes = survey::reach(&chunks, &frame, LIDAR_MARGIN);
    let dgm = Dgm1::fetch(region, &boxes)?;
    let height_at = |x: f64, z: f64| {
        let (e, n) = (frame.east + x, frame.north - z);
        let mut sum = 0.0;
        for dx in [-1.0, 0.0, 1.0] {
            for dz in [-1.0, 0.0, 1.0] {
                sum += dgm.sample(e + dx, n + dz);
            }
        }
        sum / 9.0
    };
    let vertex_near = |i: usize, j: usize| {
        let (xs, zs) = (chunks_at(i, chunks_x), chunks_at(j, chunks_z));
        zs.iter()
            .any(|&cz| xs.iter().any(|&cx| near_chunks[cz * chunks_x + cx]))
    };
    let mut heights: Vec<f64> = (0..n * (cells_z + 1))
        .map(|i| {
            if vertex_near(i % n, i / n) {
                height_at(grid_x(i % n), grid_z(i / n))
            } else {
                f64::NAN
            }
        })
        .collect();
    // The rest at the mean level (nothing there is written).
    let (sum, count) =
        (heights.iter().filter(|h| h.is_finite())).fold((0.0, 0.0), |(s, c), h| (s + h, c + 1.0));
    let level = sum / count;
    for h in heights.iter_mut().filter(|h| !h.is_finite()) {
        *h = level;
    }

    let osm = Osm::parse(&std::fs::read_to_string(map)?)?;

    // Road heights pinned in the map editor.
    let pins: HashMap<i64, f64> = osm
        .nodes
        .iter()
        .filter(|(_, n)| !n.meta.deleted())
        .filter_map(|(&id, n)| Some((id, n.meta.tags.get("ele")?.parse().ok()?)))
        .collect();
    if size.ends_with(".chunks") {
        let missing: Vec<(i64, i64)> = (chunks.iter())
            .filter(|&c| !imported(&osm, &chunks, &frame, c))
            .collect();
        if let Some(c) = missing.first() {
            eprintln!(
                "warning: {} chunks on the list have no OSM data in {map} (chunk {} {} the first): run `bake import` with the list",
                missing.len(),
                c.0,
                c.1
            );
        }
    }
    // Buildings wholly on the map's chunks are on the map.
    let on_map = |&p: &Point| chunks.has(p);
    // Roads and fences run to the map's edge, clipped `EDGE_CLIP` in (the clipped ends are
    // nodes of their own, ids counting up from `CLIPPED`).
    let mut clipped_ends = CLIPPED;
    // Whether a way came with the map file's first import: it reaches into that box, or
    // it's a member of a multipolygon that does (fetched whole with it).
    let first_box = osm.bounds.first().copied();
    let in_first = |refs: &[i64]| {
        first_box.is_none_or(|[s, w, n, e]| {
            (refs.iter().filter_map(|r| osm.nodes.get(r)))
                .any(|node| node.lat >= s && node.lat <= n && node.lon >= w && node.lon <= e)
        })
    };
    let relation_in_first = |r: &osm::Relation| {
        (r.members.iter())
            .filter(|m| m.kind == "way")
            .filter_map(|m| osm.ways.get(&m.id))
            .any(|w| in_first(&w.refs))
    };
    let members_in_first: std::collections::HashSet<i64> = (osm.relations.values())
        .filter(|r| r.meta.tags.get("type").is_some_and(|t| t == "multipolygon"))
        .filter(|r| relation_in_first(r))
        .flat_map(|r| r.members.iter().filter(|m| m.kind == "way").map(|m| m.id))
        .collect();

    // Building ways that are the outer ring of a building relation with courtyards.
    let with_courtyards: std::collections::HashSet<i64> = osm
        .relations
        .values()
        .filter(|r| !r.meta.deleted() && r.meta.tags.contains_key("building"))
        .filter(|r| r.meta.tags.get("type").is_some_and(|t| t == "multipolygon"))
        .filter(|r| r.members.iter().any(|m| m.role == "inner"))
        .flat_map(|r| {
            r.members
                .iter()
                .filter(|m| m.kind == "way" && m.role != "inner")
        })
        .map(|m| m.id)
        .collect();

    // Roads, waterways, buildings and land use areas. Elements are visited in ID order, so
    // the same data always bakes to the same file.
    let mut roads = Vec::new();
    // Per road: its way, and whether it's off the ground (a bridge or a tunnel).
    let mut road_ways = Vec::new();
    // Per road: its sidewalks and cycle tracks (left, right).
    let mut road_sides = Vec::new();
    let mut off_ground = Vec::new();
    let mut buildings = Vec::new();
    let (mut outlines, mut split_outlines) = (0, 0);
    let mut fence_list = Vec::new();
    // The roads a path's bridge makes a foot bridge over: for cars, on the ground, not
    // tracks.
    let under_foot_bridges: Vec<Vec<Point>> = (osm.ways.values())
        .filter(|w| !w.meta.deleted())
        .filter(|w| {
            let tags = &w.meta.tags;
            let tag = |k: &str| tags.get(k).map(String::as_str);
            road_style(tags).is_some_and(|(kind, _, path)| kind != RoadKind::Water && !path)
                && tag("highway") != Some("track")
                && tag("bridge").is_none_or(|b| b == "no")
                && !tags.contains_key("tunnel")
        })
        .map(|w| points(&osm, &w.refs, &frame))
        .collect();
    let mut foot_bridges = Vec::new();
    // The ways laid on the ground that others may pass over without a bridge mapped: in a
    // short tunnel or on a layer (`underpass.rs`); and the stretches of roads made bridges
    // over them (way, where).
    let lowers: Vec<underpass::Lower> = (osm.ways.iter())
        .filter(|(_, w)| !w.meta.deleted())
        .filter_map(|(&id, w)| {
            let tags = &w.meta.tags;
            let (kind, width, path) = road_style(tags)?;
            let mapped = nodes(&osm, &w.refs, &frame);
            underpass::Lower::of(id, kind, path, tags, width, &mapped)
        })
        .collect();
    // Which roads, paths and rails meet at each node (a deck never reaches a junction).
    let mut junctions = underpass::Junctions::default();
    for (&id, w) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
        if road_style(&w.meta.tags).is_some_and(|(kind, _, _)| kind != RoadKind::Water) {
            junctions.add(id, &w.refs);
        }
    }
    // Paths' tunnels under a road for cars that gets no deck over them there (a junction
    // near) are left out (`underpass.rs`): found before anything is laid, so nothing is
    // decked over them elsewhere either.
    let unbridged: std::collections::BTreeSet<i64> = {
        let mut found = std::collections::BTreeSet::new();
        for (&id, w) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
            let tags = &w.meta.tags;
            let Some((kind, width, path)) = road_style(tags) else {
                continue;
            };
            if path
                || kind == RoadKind::Water
                || tags.get("bridge").is_some_and(|b| b != "no")
                || underpass::tunnel(tags)
            {
                continue;
            }
            let mapped = nodes(&osm, &w.refs, &frame);
            if mapped.len() < 2 {
                continue;
            }
            let road = Road::new(kind, width, false, &mapped);
            let facts = roads::Facts::of(tags);
            let right = match facts.oneway {
                _ if motorway::carriageway(tags).is_none() => 0.0,
                oneway => motorway::moved(width, oneway),
            };
            let nodes = w.refs.iter().copied().collect();
            let at = junctions.of(id, &w.refs);
            let layer = underpass::layer(tags);
            let (_, apart) = underpass::spans(&road, id, layer, &nodes, &at, right, &lowers);
            for lower in apart {
                if (lowers.iter()).any(|l| l.way() == lower && l.path_in_tunnel()) {
                    found.insert(lower);
                }
            }
        }
        found
    };
    let lowers: Vec<underpass::Lower> = (lowers.into_iter())
        .filter(|l| !unbridged.contains(&l.way()))
        .collect();
    if !unbridged.is_empty() {
        println!("Paths' tunnels left out (no deck over them): {unbridged:?}");
    }
    let mut overpasses: Vec<(i64, Point)> = Vec::new();
    // The (upper, lower) ways not tied where one crosses the other with no deck between
    // (a junction near, or a path over a path: `underpass.rs`).
    let mut untied: Vec<(i64, i64)> = Vec::new();
    let mut split_nodes = underpass::NODES;
    // Barrier ways tagged off the ground level, and every way mapped as a bridge or a
    // tunnel (paths' too, also those left out or laid on the ground): `drop_on_bridges`.
    let mut layered_fences = std::collections::HashSet::new();
    let mut mapped_off_ground = Vec::new();
    let mut areas = Vec::new();
    let mut lot_list = Vec::new();
    for (&id, way) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
        let (refs, tags) = (&way.refs, &way.meta.tags);
        if let Some((kind, height)) = fences::style(tags) {
            if fences::layered(tags) {
                layered_fences.insert(id);
            }
            let mapped: Vec<(Point, Option<f64>)> = refs
                .iter()
                .filter_map(|r| {
                    let node = osm.nodes.get(r).filter(|n| !n.meta.deleted())?;
                    let p = frame.to_local(node.lat, node.lon);
                    Some((p, fences::opening(&node.meta.tags)))
                })
                .collect();
            for run in clip(&mapped, &chunks, EDGE_CLIP, |&(p, _)| p, |p, _| (p, None)) {
                for points in fences::cut(&run) {
                    fence_list.push(fences::Fence {
                        way: id,
                        home: None,
                        kind,
                        height,
                        width: 0.0,
                        points,
                    });
                }
            }
        }
        let mut points = points(&osm, refs, &frame);
        if tags.contains_key("building") {
            points.pop();
            // An outline with courtyards is built from its relation.
            if points.len() >= 3 && points.iter().all(on_map) && !with_courtyards.contains(&id) {
                let count = add_building(&mut buildings, Source::Way(id), tags, &points, &[]);
                outlines += 1;
                split_outlines += usize::from(count > 1);
            }
        } else if let Some(class) = land_class(tags).filter(|_| refs.first() == refs.last()) {
            let lot = lots::kind(tags).filter(|_| points.len() >= 4 && points.iter().all(on_map));
            if let Some(kind) = lot {
                lot_list.push(lots::Lot {
                    kind,
                    rings: vec![points.clone()],
                });
            }
            areas.push(Area {
                class,
                id,
                orchard: tags.get("landuse").is_some_and(|l| l == "orchard"),
                farmyard: tags.get("landuse").is_some_and(|l| l == "farmyard"),
                works: works_land(tags),
                rings: vec![points],
                first: in_first(refs) || members_in_first.contains(&id),
                lot: lot.is_some(),
            });
        } else if let Some((kind, width, path)) = road_style(tags) {
            // Culverts run under the roads; rails in tunnels aren't laid.
            if matches!(kind, RoadKind::Water | RoadKind::Ballast) && tags.contains_key("tunnel") {
                continue;
            }
            let bridge = tags.get("bridge").is_some_and(|b| b != "no");
            let tunnel = tags.contains_key("tunnel");
            if (bridge || tunnel) && kind != RoadKind::Water {
                let mapped = nodes(&osm, refs, &frame);
                if mapped.len() >= 2 {
                    mapped_off_ground.push(Road::new(RoadKind::Asphalt, width, true, &mapped));
                }
            }
            // Paths' bridges over a road for cars on the ground (not a track) are foot
            // bridges (decks at least `FOOT_BRIDGE_WIDTH` wide). Their other short bridges
            // lie on the ground (footbridges over brooks, mostly; their ends often meet
            // steps), longer ones are left out (over rivers, beside tracks on the banks
            // their decks couldn't clear). Their tunnels lie on the ground, what's over
            // them a bridge (`underpass.rs`), but for real tunnels (longer than
            // `UNDERPASS`) and those no deck can go over (`unbridged`), left out. A rail's
            // bridge is a bridge.
            let over = kind != RoadKind::Water && !bridge && !underpass::tunnel(tags);
            let (bridge, tunnel, width) = if path && kind != RoadKind::Ballast {
                let length: f64 = (refs.windows(2))
                    .filter_map(|w| Some((osm.nodes.get(&w[0])?, osm.nodes.get(&w[1])?)))
                    .map(|(a, b)| {
                        let (a, b) = (frame.to_local(a.lat, a.lon), frame.to_local(b.lat, b.lon));
                        (a.0 - b.0).hypot(a.1 - b.1)
                    })
                    .sum();
                if bridge && crosses(&points, &under_foot_bridges) {
                    foot_bridges.push(id);
                    (true, false, width.max(FOOT_BRIDGE_WIDTH))
                } else if bridge && length > PATH_BRIDGE
                    || tunnel && length > underpass::UNDERPASS
                    || unbridged.contains(&id)
                {
                    continue;
                } else {
                    (false, false, width)
                }
            } else {
                (bridge, tunnel, width)
            };
            let mapped = nodes(&osm, refs, &frame);
            // Split the way wherever it leaves the map, clipped at the edge.
            let runs = clip(
                &mapped,
                &chunks,
                EDGE_CLIP,
                |&(_, p)| p,
                |p, _| {
                    clipped_ends += 1;
                    (clipped_ends, p)
                },
            );
            for mut run in runs {
                run.dedup_by(|b, a| a.1 == b.1);
                if run.len() >= 2 {
                    let mut road = Road::new(kind, width, bridge, &run);
                    road.path = path;
                    road.facts = roads::Facts::of(tags);
                    road.aisle = !path
                        && tags.get("highway").is_some_and(|h| h == "service")
                        && tags.get("service").is_some_and(|s| s == "parking_aisle");
                    if let Some((_, in_shoulder)) = motorway::carriageway(tags) {
                        road.shoulder = true;
                        road.in_shoulder = in_shoulder;
                    }
                    road.roughness =
                        roads::roughness(kind, tags.get("smoothness").map(String::as_str));
                    // Over a way in a tunnel (or on a lower layer), a bridge.
                    let spans = if over {
                        let nodes = refs.iter().copied().collect();
                        // Where `motorway::widen` will move a carriageway (to the right).
                        let right = match road.facts.oneway {
                            _ if !road.shoulder => 0.0,
                            oneway => motorway::moved(width, oneway),
                        };
                        let layer = underpass::layer(tags);
                        let at = junctions.of(id, refs);
                        let (spans, apart) =
                            underpass::spans(&road, id, layer, &nodes, &at, right, &lowers);
                        untied.extend(apart.into_iter().map(|lower| (id, lower)));
                        spans
                    } else {
                        Vec::new()
                    };
                    let deck = if path {
                        width.max(FOOT_BRIDGE_WIDTH)
                    } else {
                        width
                    };
                    for piece in underpass::split(road, &spans, deck, &mut split_nodes) {
                        if piece.bridge && !bridge {
                            overpasses.push((id, piece.points[piece.points.len() / 2]));
                        }
                        off_ground.push(bridge || tunnel || piece.bridge);
                        roads.push(piece);
                        road_ways.push(id);
                        road_sides.push(if path {
                            [sidewalks::Side::default(); 2]
                        } else {
                            sidewalks::sides(tags)
                        });
                    }
                }
            }
        }
    }
    for (&id, relation) in osm.relations.iter().filter(|(_, r)| !r.meta.deleted()) {
        let tags = &relation.meta.tags;
        if !tags.get("type").is_some_and(|t| t == "multipolygon") {
            continue;
        }
        if tags.contains_key("building") {
            // Outer rings are buildings, except ways that are one themselves (unless the
            // relation has courtyards: then the way is left out above), around their
            // courtyards (inner rings).
            let outer = |m: &osm::Member| {
                m.role != "inner"
                    && (with_courtyards.contains(&m.id)
                        || !osm
                            .ways
                            .get(&m.id)
                            .is_some_and(|w| w.meta.tags.contains_key("building")))
            };
            let mut inners = rings(&osm, &relation.members, &frame, |m| m.role == "inner");
            for ring in &mut inners {
                ring.pop();
            }
            for mut points in rings(&osm, &relation.members, &frame, outer) {
                points.pop();
                if points.len() >= 3 && points.iter().all(on_map) {
                    let source = Source::Relation(id);
                    let count = add_building(&mut buildings, source, tags, &points, &inners);
                    outlines += 1;
                    split_outlines += usize::from(count > 1);
                }
            }
        } else if let Some(class) = land_class(tags) {
            let rings = rings(&osm, &relation.members, &frame, |_| true);
            let lot = lots::kind(tags)
                .filter(|_| !rings.is_empty() && rings.iter().flatten().all(on_map));
            if let Some(kind) = lot {
                lot_list.push(lots::Lot {
                    kind,
                    rings: rings.clone(),
                });
            }
            areas.push(Area {
                class,
                id,
                orchard: tags.get("landuse").is_some_and(|l| l == "orchard"),
                farmyard: tags.get("landuse").is_some_and(|l| l == "farmyard"),
                works: works_land(tags),
                rings,
                first: relation_in_first(relation),
                lot: lot.is_some(),
            });
        }
    }

    eprintln!(
        "{outlines} building outlines, {split_outlines} of them split: {} houses",
        buildings.len()
    );
    // Solar parks and rooftop panels (`solar.rs`): the parks' ground is meadow, an
    // untagged fence round one a mesh fence.
    let solar = {
        let outlines: Vec<&[Point]> = buildings.iter().map(|b| b.points.as_slice()).collect();
        solar::find(&osm, &frame, &outlines, &|p| chunks.has(p))
    };
    for (id, ring) in solar.grounds() {
        areas.push(Area {
            class: class::MEADOW,
            id,
            orchard: false,
            farmyard: false,
            works: false,
            rings: vec![ring.clone()],
            first: false,
            lot: false,
        });
    }
    for f in &mut fence_list {
        if solar.park_fences.binary_search(&f.way).is_ok()
            && f.kind == fences::FenceKind::Rails
            && f.height == fences::UNTAGGED
        {
            (f.kind, f.height) = (fences::FenceKind::Metal, solar::FENCE);
        }
    }
    eprintln!(
        "{} solar parks, {} roofs with panels",
        solar.parks.len(),
        solar.roofs.len()
    );
    let paths: Vec<&Road> = roads.iter().filter(|r| r.path).collect();
    let path_length: f64 = (paths.iter().flat_map(|r| r.points.windows(2)))
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum();
    eprintln!(
        "{} paths, {:.1} km (footways, cycleways, paths, pedestrian streets)",
        paths.len(),
        path_length / 1000.0
    );

    // Rasterise land use per grid cell (tested at the cell centre).
    let mut classes = vec![0u8; cells_x * cells_z];
    // The same without the parking lots, and which cells a lot set (`Area::lot`).
    let mut beneath = classes.clone();
    let mut lot_cells = vec![false; classes.len()];
    let mut in_turn = 0;
    // Per farmland and meadow area, the cells it took (the photo splits the fields into
    // strips below, and tells meadows that look ploughed).
    let mut field_cells: Vec<(usize, Vec<u32>)> = Vec::new();
    let later = areas.iter().filter(|a| !a.first).count();
    eprintln!("{later} land use areas from later imports (field colours by id)");
    for (a, area) in areas.iter().enumerate() {
        // Alternate field colours so neighbouring fields read as a patchwork: in turn for
        // the areas of the first import, by id for the rest (`Area::first`).
        let turn = if area.first {
            in_turn += 1;
            in_turn - 1
        } else {
            (area.id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) as usize >> 40
        };
        let class = if area.class == class::FARMLAND {
            class::FARMLAND + (turn % 4) as u8
        } else {
            area.class
        };
        let all = area.rings.iter().flatten();
        let (x0, x1) = all.clone().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p.0), hi.max(p.0))
        });
        let (z0, z1) = all.fold((f64::MAX, f64::MIN), |(lo, hi), p| {
            (lo.min(p.1), hi.max(p.1))
        });
        // Scanlines through the cell centres: a centre is inside if an odd number of
        // edges cross its row to its right.
        let (rows, cols) = (
            index_z(z0)..index_z(z1).min(cells_z),
            index_x(x0)..index_x(x1).min(cells_x),
        );
        let mut crossings = vec![Vec::new(); rows.len()];
        let mut took = Vec::new();
        for ring in &area.rings {
            for (i, &(xa, za)) in ring.iter().enumerate() {
                let (xb, zb) = ring[(i + 1) % ring.len()];
                // The rows with za.min(zb) <= centre < za.max(zb), give or take one.
                let row = |z: f64| ((z - lo.1) / CELL - 0.5).floor() as isize;
                let first = (row(za.min(zb))).max(rows.start as isize) as usize;
                let last = (row(za.max(zb)) + 1).clamp(0, rows.end as isize) as usize;
                for gz in first..last {
                    let pz = grid_z(gz) + CELL / 2.0;
                    if (za > pz) != (zb > pz) {
                        crossings[gz - rows.start].push(xa + (pz - za) / (zb - za) * (xb - xa));
                    }
                }
            }
        }
        for (gz, xs) in rows.zip(&mut crossings) {
            xs.sort_by(f64::total_cmp);
            let mut passed = 0;
            for gx in cols.clone() {
                let px = grid_x(gx) + CELL / 2.0;
                while passed < xs.len() && xs[passed] <= px {
                    passed += 1;
                }
                let k = gz * cells_x + gx;
                if (xs.len() - passed) % 2 == 1 {
                    let mut taken = false;
                    if class::priority(class) > class::priority(classes[k]) {
                        classes[k] = class;
                        lot_cells[k] = area.lot;
                        taken = true;
                    }
                    if !area.lot && class::priority(class) > class::priority(beneath[k]) {
                        beneath[k] = class;
                        taken = true;
                    }
                    if taken && matches!(area.class, class::FARMLAND | class::MEADOW) {
                        took.push(k as u32);
                    }
                }
            }
        }
        if !took.is_empty() {
            field_cells.push((a, took));
        }
    }

    // Nothing off the map's chunks (lakes there would take their level from land that
    // isn't baked).
    for c in (0..chunks_x * chunks_z).filter(|&c| !chunks.on_index(c)) {
        let (i0, j0) = (c % chunks_x * CHUNK_CELLS, c / chunks_x * CHUNK_CELLS);
        for j in j0..j0 + CHUNK_CELLS {
            classes[j * cells_x + i0..j * cells_x + i0 + CHUNK_CELLS].fill(0);
        }
    }

    eprintln!("foot bridges over roads: ways {foot_bridges:?}");
    eprintln!(
        "{} stretches of roads made bridges over underpasses (way at x, z): {}",
        overpasses.len(),
        (overpasses.iter())
            .map(|(way, p)| format!("{way} at {:.0}, {:.0}", p.0, p.1))
            .collect::<Vec<_>>()
            .join("; ")
    );

    // Roads off the houses, and a list of where they still run into one, as waypoints
    // for JOSM next to the map file.
    let outlines: Vec<&[Point]> = buildings.iter().map(|b| b.points.as_slice()).collect();
    // The survey's buildings (`lod2.rs`, boiled down once per tile and cached) give the
    // map's buildings their real shapes (`shapes.rs`); Bavaria's only.
    let (mut shapes, unmatched, survey_houses, purposes, survey) = if matches!(
        region,
        Region::Bavaria
    ) {
        let survey = lod2::buildings(&lod2::tiles(&survey::reach(&chunks, &frame, 0.0)))?;
        let pieces: Vec<(u64, &[Point])> = (buildings.iter())
            .map(|b| (building_id(b.source), b.points.as_slice()))
            .collect();
        let (shapes, unmatched, counts) = shapes::shapes(
            &survey,
            &pieces,
            &|e, n| (e - frame.east, frame.north - n),
            &|p| chunks.has(p),
            &|p| height_at(p.0, p.1),
        );
        eprintln!(
            "survey buildings: {} read, {} wholly on the map, {} left out (no OSM building); of {} OSM buildings {} shaped, {} merged into another's shape, {} too thinly covered",
            counts.survey,
            counts.on_map,
            counts.left_out,
            counts.osm,
            counts.shaped,
            counts.merged,
            counts.thin
        );
        // Every survey building's footprints with its eaves' and ridge's heights, for the
        // villages' ground (`surfaces.rs`: what hides it in the photo).
        let (east, north) = (frame.east, frame.north);
        let survey_houses: Vec<surfaces::House> = (survey.iter())
            .flat_map(|b| {
                let ground = b.ground();
                let (low, high) = (b.roofs.iter().flat_map(|s| &s.rings).flatten())
                    .fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                        (lo.min(p[2]), hi.max(p[2]))
                    });
                (b.grounds.iter())
                    .filter_map(|g| g.rings.first())
                    .filter(move |r| r.len() >= 3 && low <= high)
                    .map(move |r| surfaces::House {
                        ring: r.iter().map(|p| (p[0] - east, north - p[1])).collect(),
                        eaves: (low - ground).max(0.0),
                        ridge: (high - ground).max(0.0),
                        survey: true,
                    })
            })
            .collect();
        // What the survey has under every outline (its biggest building there), for those
        // that get no shape.
        let purposes = under_outlines(&survey, &buildings, (east, north));
        (shapes, unmatched, survey_houses, purposes, survey)
    } else {
        eprintln!("no 3D buildings for {region:?}: every house is its fitted box");
        (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![None; buildings.len()],
            Vec::new(),
        )
    };
    // The survey's trees, bushes and hedges (`canopy.rs`, boiled down once per tile and
    // cached; the map's houses masked), on the map's chunks, in local metres; Bavaria's
    // only.
    let (crowns, hedges) = if matches!(region, Region::Bavaria) {
        let tiles: Vec<(i64, i64)> = survey::covering(1000, &survey::reach(&chunks, &frame, 0.0))
            .into_keys()
            .collect();
        // (The survey's footprints mask too: the sheds and halls the map lacks.)
        let footprints: Vec<&[Point]> = (shapes.iter())
            .flat_map(|s| &s.parts)
            .flat_map(|p| p.footprint.iter().take(1))
            .chain(unmatched.iter())
            .map(Vec::as_slice)
            .collect();
        let utm: Vec<Vec<Point>> = (outlines.iter().chain(&footprints))
            .map(|o| {
                o.iter()
                    .map(|p| (frame.east + p.0, frame.north - p.1))
                    .collect()
            })
            .collect();
        let local = |p: Point| (p.0 - frame.east, frame.north - p.1);
        let (mut crowns, mut hedges, mut planes, mut rows) = (Vec::new(), Vec::new(), 0, 0);
        for tile in canopy::canopy(&tiles, &utm, &|t| dgm.tile_at(t))? {
            planes += tile.planes;
            rows += tile.rows;
            crowns.extend(
                (tile.crowns.into_iter())
                    .map(|c| canopy::Crown {
                        at: local(c.at),
                        ..c
                    })
                    .filter(|c| chunks.has(c.at)),
            );
            hedges.extend(tile.hedges.into_iter().map(|h| canopy::Hedge {
                points: h.points.into_iter().map(local).collect(),
                ..h
            }));
        }
        eprintln!(
            "survey: {} crowns and {} hedges on the map; {planes} planes and {rows} hedges in rows left out",
            crowns.len(),
            hedges.len()
        );
        (crowns, hedges)
    } else {
        eprintln!("no surface model for {region:?}: no trees or hedges outside the forests");
        (Vec::new(), Vec::new())
    };
    // The aerial photo (`photo.rs`, boiled down once per tile and cached) on the grid,
    // what stands up and its shadows masked (`ground.rs`); Bavaria's only. It splits the
    // farmland into the strips it shows and gives each its field class from its colour
    // (`strips.rs`), and tints the ground (written below).
    let mut ploughed_meadows = Vec::new();
    let ground = if matches!(region, Region::Bavaria) {
        let started = std::time::Instant::now();
        let mut ground =
            ground::Ground::read((frame.east, frame.north), lo, (cells_x, cells_z), &|c| {
                chunks.on_index(c)
            })?;
        let tall = ground::Tall {
            outlines: (outlines.iter().copied())
                .chain(
                    (shapes.iter().flat_map(|s| &s.parts))
                        .flat_map(|p| p.footprint.iter().take(1))
                        .chain(unmatched.iter())
                        .map(Vec::as_slice),
                )
                .collect(),
            discs: (crowns.iter())
                .map(|c| (c.at, f64::from(c.radius)))
                .collect(),
            hedges: (hedges.iter())
                .map(|h| (h.points.as_slice(), f64::from(h.width) / 2.0))
                .collect(),
            roads: (roads.iter())
                .map(|r| (r.points.as_slice(), r.width / 2.0))
                .collect(),
        };
        let masked = ground.mask(&tall, &|k| classes[k]);
        let left = ground.fill(&|k| class::priority(classes[k]));
        // Each farmland polygon split into its strips, each strip its class.
        let field = |c: u8| (class::FARMLAND..class::MEADOW).contains(&c);
        let (mut split, mut strips, mut unseen, mut farmland) = (0, 0, 0, 0);
        for (a, took) in &field_cells {
            if areas[*a].class == class::MEADOW {
                // A meadow the photo shows as ploughed soil stays a meadow (OSM is in
                // charge of what drives as what), but is marked for the map's editing.
                let cells: Vec<usize> = (took.iter())
                    .map(|&k| k as usize)
                    .filter(|&k| classes[k] == class::MEADOW)
                    .collect();
                if let Some((middle, colour)) = ground.mean(&cells, ground::LOOKS_PLOUGHED) {
                    ploughed_meadows.push((middle, areas[*a].id, colour));
                }
                continue;
            }
            farmland += 1;
            let cells: Vec<usize> = (took.iter())
                .map(|&k| k as usize)
                .filter(|&k| field(classes[k]) || (lot_cells[k] && field(beneath[k])))
                .collect();
            let Some((by_photo, count)) = ground.strips(&cells) else {
                unseen += 1;
                continue;
            };
            split += usize::from(count > 1);
            strips += count;
            for (&k, &c) in cells.iter().zip(&by_photo) {
                if field(classes[k]) {
                    classes[k] = c;
                }
                if field(beneath[k]) {
                    beneath[k] = c;
                }
            }
        }
        let mut per_class = [0usize; 4];
        for &c in classes.iter().filter(|&&c| field(c)) {
            per_class[usize::from(c - class::FARMLAND)] += 1;
        }
        eprintln!(
            "photo: {masked} cells masked, {left} left without; {} farmland polygons, {split} split into strips, {strips} strips, {unseen} without the photo; cells ripe grain {}, stubble {}, ploughed {}, green crop {} ({:.1} s)",
            farmland,
            per_class[0],
            per_class[1],
            per_class[2],
            per_class[3],
            started.elapsed().as_secs_f64()
        );
        if let Ok(spec) = std::env::var("BAKE_FIELDS") {
            for spec in spec.split(';') {
                ground::picture(&ground, &classes, spec)?;
            }
        }
        Some(ground)
    } else {
        eprintln!("no aerial photo for {region:?}: fields by their polygons, no tint");
        None
    };
    drop(field_cells);
    // Roads off the OSM outlines and the shapes' footprints alike; a shape a road still
    // runs into is dropped (its building keeps the fitted box).
    let shape_rings: Vec<(usize, &[Point])> = (shapes.iter().enumerate())
        .flat_map(|(s, shape)| {
            shape
                .parts
                .iter()
                .map(move |p| (s, p.footprint[0].as_slice()))
        })
        .collect();
    let clear: Vec<&[Point]> = (outlines.iter().copied())
        .chain(shape_rings.iter().map(|r| r.1))
        .collect();
    let (mut conflicts, moved, farthest) = clearance::nudge(&mut roads, &off_ground, &clear);
    // Per shape the farthest a road runs into its footprint, and into its OSM outline.
    let mut into: std::collections::BTreeMap<usize, (f64, f64)> = Default::default();
    let owner: HashMap<usize, usize> = (shapes.iter().enumerate())
        .flat_map(|(s, shape)| shape.covers.iter().map(move |&b| (b, s)))
        .collect();
    for c in &mut conflicts {
        if let Some(&(s, _)) =
            (c.building.checked_sub(outlines.len())).and_then(|k| shape_rings.get(k))
        {
            let e = into.entry(s).or_default();
            e.0 = e.0.max(c.overlap);
            c.building = shapes[s].building;
        } else if let Some(&s) = owner.get(&c.building) {
            let e = into.entry(s).or_default();
            e.1 = e.1.max(c.overlap);
        }
    }
    let dropped_shapes: Vec<usize> = (into.iter())
        .filter(|(_, (shape, osm))| *shape > osm + shapes::ROAD_SLACK)
        .map(|(&s, _)| s)
        .collect();
    eprintln!(
        "{} shapes with roads running into them, {} of them dropped (farther than into the OSM outline: their buildings keep the fitted box)",
        into.values().filter(|v| v.0 > 0.0).count(),
        dropped_shapes.len()
    );
    // And those reaching past their OSM outline near a road.
    let road_lines: Vec<(&[Point], f64)> = (roads.iter())
        .filter(|r| r.drivable() && !r.path)
        .map(|r| (r.points.as_slice(), r.width))
        .collect();
    let past = shapes::past_the_outline_by_roads(&shapes, &outlines, &road_lines);
    eprintln!(
        "{} shapes dropped for reaching past their OSM outline near a road",
        past.iter().filter(|s| !dropped_shapes.contains(s)).count()
    );
    let mut dropped_shapes = dropped_shapes;
    dropped_shapes.extend(past);
    dropped_shapes.sort_unstable();
    dropped_shapes.dedup();
    for &s in dropped_shapes.iter().rev() {
        shapes.remove(s);
    }
    // The roofs of those that keep the fitted box, as the survey has them.
    let survey_roofs = {
        let mut shaped = vec![false; buildings.len()];
        for &b in shapes.iter().flat_map(|s| &s.covers) {
            shaped[b] = true;
        }
        let boxes: Vec<(usize, &[Point])> = (0..buildings.len())
            .filter(|&b| !shaped[b])
            .map(|b| (b, outlines[b]))
            .collect();
        let (roofs, counts) = boxes::roofs(
            &survey,
            &boxes,
            &(shapes.iter().flat_map(|s| &s.parts).map(|p| p.id)).collect(),
            &|e, n| (e - frame.east, frame.north - n),
            &|p| height_at(p.0, p.1),
        );
        eprintln!(
            "{} buildings drawn as their outline's box: {} have the survey's roof (flat, gabled, hipped at one end, hipped, half-hipped, falling one way: {:?}); {} without a survey building, {} matching none well, {} with no roof to read keep a guess",
            counts.boxes,
            roofs.len(),
            counts.forms,
            counts.nothing_there,
            counts.poor_match,
            counts.no_roof
        );
        roofs
    };
    drop(survey);
    conflicts.sort_by(|a, b| b.overlap.total_cmp(&a.overlap));
    let mut markers: Vec<Marker> = conflicts
        .iter()
        .map(|c| Marker::road_in_building(c, &roads, &road_ways, &buildings))
        .collect();
    for &(at, id, [r, g, b]) in &ploughed_meadows {
        markers.push(Marker {
            at,
            name: "ploughed meadow".into(),
            desc: format!(
                "meadow (area {id}) looks ploughed in the aerial photo (mean colour {r:.0}, {g:.0}, {b:.0}): farmland?"
            ),
        });
    }
    // Roads mapped round a corner another goes straight on from: two roads there.
    let before = junctions::cut(&mut roads);
    eprintln!(
        "cut {} roads at corners another goes straight on from",
        before.windows(2).filter(|w| w[0] == w[1]).count()
    );
    let mut road_ways: Vec<i64> = before.iter().map(|&r| road_ways[r]).collect();
    let road_sides: Vec<_> = before.iter().map(|&r| road_sides[r]).collect();
    let mut off_ground: Vec<bool> = before.iter().map(|&r| off_ground[r]).collect();
    // Narrow roads widen where they run on into wider ones.
    roads::taper(&mut roads);
    let tapered = roads
        .iter()
        .flat_map(|r| r.ends)
        .filter(|e| e.1 > 0.0)
        .count();
    eprintln!("tapered {tapered} road ends into wider roads");
    // The motorway's carriageways: tapered into merge and exit lanes, moved off their OSM
    // line (the line between their left two lanes) to the right.
    let carriageways = motorway::widen(&mut roads);
    eprintln!("moved {carriageways} roads with the motorway's carriageways");
    // Where a two-way road splits into one-way ones, those start on its lanes.
    let splits = junctions::split(&mut roads);
    eprintln!(
        "{} two-way roads split into one-way ones, laid onto their lanes (x, z): {}",
        splits.len(),
        (splits.iter())
            .filter_map(|s| roads[s.ways[0].0].joints[s.ways[0].1])
            .map(|(x, z)| format!("{x:.0} {z:.0}"))
            .collect::<Vec<_>>()
            .join("; ")
    );

    // Near roads for cars the lidar is filtered more softly (`smooth.rs`), before terrain
    // areas and before anything is fitted to it.
    let grid = Grid {
        cells_x,
        cells_z,
        cell: CELL,
        lo,
    };
    let weights = smooth::weights(&roads, &grid);
    // Past the map's chunks the lidar is taken as it is `LIDAR_MARGIN` beyond them.
    smooth::soften(&mut heights, &grid, &weights, |x, z| {
        let (x, z) = chunks.clamp_onto((x, z), LIDAR_MARGIN);
        dgm.sample(frame.east + x, frame.north - z)
    });
    drop(weights);

    // Terrain areas (map editor) change the terrain before anything is fitted to it; the
    // road profiles see the change too (as `delta`, added to the lidar).
    let mut terrain_areas = Vec::new();
    let live_ways = osm.ways.iter().filter(|(_, w)| !w.meta.deleted());
    for (&id, way) in live_ways.filter(|(_, w)| w.meta.tags.contains_key("carsim:terrain")) {
        let corners: Vec<(Point, Option<f64>)> = way
            .refs
            .iter()
            .filter_map(|r| {
                let node = osm.nodes.get(r).filter(|n| !n.meta.deleted())?;
                let ele = node.meta.tags.get("ele").and_then(|e| e.parse().ok());
                Some((frame.to_local(node.lat, node.lon), ele))
            })
            .collect();
        match terrain::Area::new(&way.meta.tags, &corners) {
            Ok(area) => terrain_areas.push(area),
            Err(e) => eprintln!("terrain area way {id} skipped: {e}"),
        }
    }
    // So do the parking lots, levelled after them (`lots.rs`), but only inside them: a
    // road passing a lot keeps its own profile (the terrain between is fitted to both).
    let delta: Option<Vec<f32>> = (!terrain_areas.is_empty() || !lot_list.is_empty()).then(|| {
        // The heights before of the vertices the areas can change (none beyond).
        let mut before: HashMap<usize, f64> = HashMap::new();
        for area in &terrain_areas {
            let (i0, i1, j0, j1) = area.vertices(n, cells_z + 1, lo, CELL);
            for j in j0..=j1 {
                for i in i0..=i1 {
                    before.entry(j * n + i).or_insert(heights[j * n + i]);
                }
            }
        }
        for area in &terrain_areas {
            area.apply(&mut heights, n, lo, CELL);
        }
        eprintln!("{} terrain areas applied", terrain_areas.len());
        let mut delta = vec![0.0f32; heights.len()];
        for (&v, &b) in &before {
            delta[v] = (heights[v] - b) as f32;
        }
        drop(before);
        let inside = lots::level(&lot_list, &mut heights, &grid);
        eprintln!("{} parking lots levelled", lot_list.len());
        for (v, area) in inside {
            delta[v] += (heights[v] - area) as f32;
        }
        delta
    });
    // The change at a point, between grid vertices.
    let delta_at = |x: f64, z: f64| -> f64 {
        let Some(delta) = &delta else {
            return 0.0;
        };
        let fx = ((x - lo.0) / CELL).clamp(0.0, cells_x as f64 - 1e-9);
        let fz = ((z - lo.1) / CELL).clamp(0.0, cells_z as f64 - 1e-9);
        let (i, j) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - i as f64, fz - j as f64);
        let d = |i: usize, j: usize| delta[j * n + i] as f64;
        (d(i, j) * (1.0 - tx) + d(i + 1, j) * tx) * (1.0 - tz)
            + (d(i, j + 1) * (1.0 - tx) + d(i + 1, j + 1) * tx) * tz
    };

    // Road heights: smooth profiles along the lidar; the terrain cut and filled to them
    // (not under bridges: lidar shows the ground there, and the decks span over it).
    let apart: std::collections::HashSet<(usize, usize)> = {
        untied.sort();
        untied.dedup();
        eprintln!(
            "{} roads over underpasses left with no deck (a junction near, a path over a \
             path), untied (way over way): {}",
            untied.len(),
            (untied.iter())
                .map(|(upper, lower)| format!("{upper} over {lower}"))
                .collect::<Vec<_>>()
                .join("; ")
        );
        assert_eq!(road_ways.len(), roads.len());
        let mut of_way: HashMap<i64, Vec<usize>> = HashMap::new();
        for (r, &way) in road_ways.iter().enumerate() {
            of_way.entry(way).or_default().push(r);
        }
        let pieces = |way| of_way.get(&way).into_iter().flatten().copied();
        (untied.iter())
            .flat_map(|&(upper, lower)| {
                pieces(upper).flat_map(move |a| pieces(lower).map(move |b| (a, b)))
            })
            .collect()
    };
    lots::lay_flat(&mut roads, &lot_list);
    let through = roads::profiles(&mut roads, &pins, &apart, &splits, |(x, z)| {
        dgm.sample(frame.east + x, frame.north - z) + delta_at(x, z)
    });
    drop(delta);
    let corners = corners::corners(&roads, &outlines);
    eprintln!("{} curbed corners at junctions", corners.len());
    // Sidewalks and cycle tracks beside the roads tagged so, on the roads' edges as they
    // now lie (a road of their own each, with no node and no profile).
    let (mut strips, stopped) =
        sidewalks::strips(&roads, &road_sides, &corners, &outlines, &through);
    let is_driveway = |way: &i64| {
        (osm.ways.get(way)).is_some_and(|way| {
            (way.meta.tags.get("service")).is_some_and(|service| service == "driveway")
        })
    };
    // (Where the parcels are traced the street space is paved: no short bits of sidewalk
    // between houses there.)
    let parcels = {
        let driveways: Vec<bool> = road_ways.iter().map(is_driveway).collect();
        traced_parcels(size, &frame, &roads, &driveways)?
    };
    if let Some(parcels) = &parcels {
        let stops: Vec<Point> = stopped.iter().map(|s| s.at).collect();
        strips.retain(|strip| !yards::sidewalk_bit(parcels, &strip.points, &stops));
    }
    let strip_length: f64 = (strips.iter().flat_map(|s| s.points.windows(2)))
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum();
    eprintln!(
        "{} sidewalks and cycle tracks, {:.1} km; {} stopped by houses",
        strips.len(),
        strip_length / 1000.0,
        stopped.len()
    );
    markers.extend(stopped.iter().map(|s| Marker {
        at: s.at,
        name: "sidewalk".into(),
        desc: format!(
            "the sidewalk of road way {} stops at a house (tag sidewalk, or move the way)",
            road_ways[s.road]
        ),
    }));
    for strip in strips {
        let mapped: Vec<(i64, Point)> = strip.points.iter().map(|&p| (0, p)).collect();
        let mut road = Road::new(strip.kind, strip.width, false, &mapped);
        // Exactly its own points (`new` would smooth them as a spline).
        road.points = strip.points;
        road.nodes = vec![None; road.points.len()];
        road.widths = vec![strip.width; road.points.len()];
        road.heights = strip.heights;
        road.path = true;
        road.raised = true;
        road.kerbed = strip.kerbed;
        road.roughness = roads::roughness(strip.kind, None);
        roads.push(road);
        road_ways.push(0);
        off_ground.push(false);
    }

    // Which way each house faces (its nearest road for cars), and which are in a village's
    // old core (near its church).
    let kinds: Vec<u8> = buildings.iter().map(|b| b.kind).collect();
    let fronts = houses::fronts(&outlines, &roads, HOUSE_FRONT_REACH);
    let cores = houses::cores(&outlines, &kinds, OLD_CORE);
    eprintln!(
        "{} houses facing a road, {} in old cores",
        fronts.iter().flatten().count(),
        cores.iter().filter(|c| **c).count()
    );

    // Barriers along roads moved off them; those still on one (crossing it without a
    // gate) are listed.
    let (mut fence_list, dropped) =
        fences::drop_on_bridges(fence_list, &roads, &layered_fences, &mapped_off_ground);
    drop(mapped_off_ground);
    let layered_left: std::collections::BTreeSet<i64> = (fence_list.iter())
        .map(|f| f.way)
        .filter(|w| layered_fences.contains(w))
        .collect();
    eprintln!(
        "dropped {dropped} stretches of barriers along bridges or tagged off the ground near one; {} barrier ways so tagged stay: {layered_left:?}",
        layered_left.len()
    );
    let fences_moved = fences::clear_roads(&mut fence_list, &roads, &off_ground);
    // (Paths are often crossed by barriers without a mapped gate: not listed.)
    let not_listed: Vec<bool> = (off_ground.iter().zip(&roads))
        .map(|(o, r)| *o || r.path)
        .collect();
    let mut on_roads = fences::on_roads(&fence_list, &roads, &not_listed);
    on_roads.sort_by(|a, b| b.length.total_cmp(&a.length));
    markers.extend(on_roads.iter().map(|o| Marker {
        at: o.at,
        name: format!("barrier {:.0} m", o.length),
        desc: format!(
            "barrier way {} stands {:.1} m on road way {} ({:.1} m wide)",
            fence_list[o.fence].way, o.length, road_ways[o.road], roads[o.road].width
        ),
    }));
    let report = format!("{}.conflicts.gpx", map.trim_end_matches(".osm"));
    eprintln!(
        "moved {moved} roads off buildings (up to {farthest:.1} m) and {fences_moved} barriers off roads; {} roads still in buildings and {} barriers on roads, see {report}",
        conflicts.len(),
        on_roads.len()
    );

    // What the aerial photo shows round the villages (`surfaces.rs`): the plots, their
    // borders, front gardens and drives follow it; the villages' ground is made of it
    // (below). Bavaria's only.
    let seen = if ground.is_some() {
        let on_map = |c: usize| chunks.on_index(c);
        let osm_houses = buildings.iter().map(|b| {
            let p = &b.points;
            let area = ((0..p.len())
                .map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1))
            .sum::<f64>()
            .abs()
                / 2.0;
            let eaves = if b.levels > 0.0 {
                b.levels * 2.8 + 0.5
            } else if area < 30.0 {
                2.5
            } else {
                6.0
            };
            surfaces::House {
                ring: b.points.clone(),
                eaves,
                ridge: eaves + if area < 30.0 { 1.0 } else { 3.0 },
                survey: false,
            }
        });
        surfaces::seen(&surfaces::Sight {
            centre: (frame.east, frame.north),
            lo,
            cells: (cells_x, cells_z),
            chunks: (chunks_x, chunks_z),
            on_map: &on_map,
            classes: &classes,
            lots: &lot_cells,
            houses: survey_houses.into_iter().chain(osm_houses).collect(),
            crowns: (crowns.iter())
                .map(|c| (c.at, f64::from(c.radius), f64::from(c.height)))
                .collect(),
            hedges: (hedges.iter())
                .map(|h| {
                    (
                        h.points.as_slice(),
                        f64::from(h.width) / 2.0,
                        f64::from(h.height),
                    )
                })
                .collect(),
            roads: &roads,
            traced: &|p| parcels.as_ref().is_some_and(|m| m.at(p).is_some()),
        })?
    } else {
        surfaces::Seen::none()
    };
    // What every building and part of a shape is, and its roof's tone.
    let outlines_told: Vec<purpose::Outline> = (buildings.iter().zip(&purposes))
        .map(|(b, &survey)| purpose::Outline {
            points: &b.points,
            tag: b.tagged,
            survey,
        })
        .collect();
    let owners = purpose::owners(&shapes, &outlines_told);
    let mut house_kinds = {
        let works: Vec<&Vec<Vec<Point>>> =
            areas.iter().filter(|a| a.works).map(|a| &a.rings).collect();
        purpose::kinds(&mut shapes, &owners, &outlines_told, &cores, &|p| {
            (works.iter()).any(|rings| geometry::inside_rings(rings, p))
        })
    };
    drop(outlines_told);
    let tones = roof_tones(
        &mut shapes,
        &owners,
        (&buildings, &house_kinds),
        &roads,
        &frame,
        &seen,
    )?;
    // When each home was built, as well as can be told.
    let mut home_ages = {
        let all: Vec<ages::Building> = (buildings.iter().zip(&house_kinds))
            .map(|(b, &kind)| {
                let tag = match b.source {
                    Source::Way(id) => osm.ways.get(&id).map(|w| &w.meta.tags),
                    Source::Relation(id) => osm.relations.get(&id).map(|w| &w.meta.tags),
                };
                ages::Building {
                    id: building_id(b.source),
                    outline: &b.points,
                    kind,
                    levels: b.levels,
                    tag: tag
                        .and_then(|t| t.get("building"))
                        .map_or("", String::as_str),
                }
            })
            .collect();
        let streets: Vec<(&Road, &str)> = (roads.iter().zip(&road_ways))
            .filter(|(r, _)| r.drivable() && !r.path)
            .map(|(r, id)| {
                let name = osm.ways.get(id).and_then(|w| w.meta.tags.get("name"));
                (r, name.map_or("", String::as_str))
            })
            .collect();
        let homes = ages::homes(&shapes, &owners, &all, &tones, &streets);
        let classes = ages::classes(&homes);
        eprintln!("{}", ages::counts(&classes));
        if let Ok(path) = std::env::var("BAKE_AGES") {
            std::fs::write(path, ages::dump(&homes, &classes, &all))?;
        }
        let mut told = vec![format::looks::NO_AGE; buildings.len()];
        for (home, class) in homes.iter().zip(classes) {
            told[home.building] = class;
        }
        told
    };
    // Which are shops, workshops or works' halls. (After the roofs' tones and the ages, which
    // go by the survey's kinds.)
    let premises_told = {
        let works = |b: usize| {
            let c = geometry::middle(&buildings[b].points);
            (areas.iter().filter(|a| a.works)).any(|a| geometry::inside_rings(&a.rings, c))
        };
        let kinds = (house_kinds.as_slice(), purposes.as_slice());
        premises_told(&buildings, kinds, (&shapes, &owners), &osm, &works)
    };
    let survey_kinds = house_kinds.clone();
    let (mut premises_of, mut premises_parts) = {
        let told: Vec<u8> = premises_told.iter().map(premises::tell).collect();
        let outlines: Vec<&[Point]> = buildings.iter().map(|b| b.points.as_slice()).collect();
        premises::kinds(&told, &outlines, &mut house_kinds, &mut shapes, &owners)
    };
    for (age, (kind, before)) in (home_ages.iter_mut()).zip(house_kinds.iter().zip(&survey_kinds)) {
        if kind != before {
            *age = format::looks::NO_AGE;
        }
    }
    // (`BAKE_SURFACES`' pictures: the fences by rule alone.)
    let mut lines_before: Vec<surfaces::Line> = Vec::new();
    // Where the parcels are traced: the ground and the edgings (`yards.rs`).
    let mut traced: Option<yards::Ground> = None;
    let mut edgings: Vec<yards::Edging> = Vec::new();

    // Plots, their borders and drives, and their front gardens (after the mapped barriers
    // are settled: they keep off them); lawns and farms' yards on the land use grid.
    // (By the survey's rules' kinds: where a shop now is the ground stays as it was.)
    let garden_houses: Vec<gardens::House> = (buildings.iter().zip(&fronts))
        .zip(survey_kinds.iter().zip(&house_kinds).zip(&home_ages))
        .map(|((b, front), ((&before, &kind), &age))| gardens::House {
            shop: kind != before,
            age,
            id: building_id(b.source),
            outline: &b.points,
            kind: houses::for_plots(b.tagged, before, geometry::area(&b.points)),
            may: b.garden && !b.piece,
            front: *front,
        })
        .collect();
    let corner_outlines: Vec<Vec<Point>> = (corners.iter())
        .map(|c| c.points.iter().map(|p| (p.0, p.1)).collect())
        .collect();
    let driveways: Vec<bool> = road_ways.iter().map(is_driveway).collect();
    // The races' grid spots, checkpoints and drag strips' starts of the `events.cfg` beside
    // the output (the lanterns and the open country keep off them).
    let events = std::path::Path::new(out).with_file_name("events.cfg");
    let races = std::fs::read_to_string(&events)
        .map(|e| country::race_points(&e))
        .unwrap_or_else(|e| {
            eprintln!("no races kept clear of ({}: {e})", events.display());
            Vec::new()
        });
    let orchards: Vec<Vec<Vec<Point>>> = (areas.iter())
        .filter(|a| a.orchard)
        .map(|a| a.rings.clone())
        .collect();
    // Stop and give-way lines and traffic signals, on the roads whose ways have the
    // tagged nodes.
    let tagged: Vec<(i64, u8)> = osm
        .nodes
        .iter()
        .filter(|(_, n)| !n.meta.deleted())
        .filter_map(|(&id, n)| {
            let tag = |k: &str| n.meta.tags.get(k).map(String::as_str);
            match tag("highway") {
                Some("stop") => Some((id, roads::STOP)),
                Some("give_way") => Some((id, roads::GIVE_WAY)),
                Some("traffic_signals") => Some((id, roads::SIGNALS)),
                _ if tag("crossing") == Some("traffic_signals") => Some((id, roads::SIGNALS)),
                _ => None,
            }
        })
        .collect();
    let junction_lines = roads::junction_lines(&roads, &tagged);
    eprintln!(
        "{} stop and give-way lines and traffic signals from {} tagged nodes",
        junction_lines.len(),
        tagged.len()
    );
    // The shops' and events' markers.
    let mut marked = races.clone();
    for name in ["events.cfg", "shops.cfg"] {
        match std::fs::read_to_string(std::path::Path::new(out).with_file_name(name)) {
            Ok(text) => marked.extend(closed_yards::markers(&text)),
            Err(e) => eprintln!("no markers kept clear of ({name}: {e})"),
        }
    }
    let edge = |p: Point| chunks.inside(p, EDGE_OPEN);
    let (
        plots,
        gardens,
        generated,
        things,
        lanterns,
        wayside,
        mut power_lines,
        patches,
        keep_off,
        survey_trees,
        boards,
    ) = {
        let land = |(x, z): Point| {
            classes[index_z(z).min(cells_z - 1) * cells_x + index_x(x).min(cells_x - 1)]
        };
        // The mapped farmyards (`landuse=farmyard`), by box first.
        let farmyards: Vec<(Point, Point, &Vec<Vec<Point>>)> = (areas.iter())
            .filter(|a| a.farmyard)
            .map(|a| {
                let (lo, hi) = geometry::bounds(a.rings.iter().flatten());
                (lo, hi, &a.rings)
            })
            .collect();
        let in_farmyard = |p: Point| {
            farmyards.iter().any(|(lo, hi, rings)| {
                (lo.0..=hi.0).contains(&p.0)
                    && (lo.1..=hi.1).contains(&p.1)
                    && geometry::inside_rings(rings, p)
            })
        };
        let ground_at = |p: Point| seen.class(p);
        let banks = |p: Point| yards::bank(p, |(x, z)| dgm.sample(frame.east + x, frame.north - z));
        let map = plots::Map::new(
            &garden_houses,
            &roads,
            &driveways,
            &corner_outlines,
            &fence_list,
            &land,
        )
        .with_ground(&ground_at)
        .with_farmyards(&in_farmyard)
        .with_banks(&banks);
        let standing = places::standing(
            &osm,
            &frame,
            &mut wayside::Placer::new(&map, &[], &[], &races, &edge),
        );
        let map = map.with_standing(standing);
        let yards = parcels.map(|p| std::sync::Arc::new(plots::yards(&map, p).lay(&map, lo)));
        let map = map.with_yards(yards.clone());
        let (mut plots, mut gardens, mut generated) = plots_and_borders(&map, &fence_list);
        if let Some(yards) = &yards {
            yards::over_paving(&plots.plots, &mut plots.drives, yards);
            let in_lot = |p: Point| lot_list.iter().any(|lot| lot.contains(p));
            if let Some((ground, lines)) = yards::outlined(&map, yards, &plots.drives, &in_lot) {
                (traced, edgings) = (Some(ground), lines);
            }
        }
        // The outbuildings the drives lead to are garages; then every gate's wall.
        for (shape, owners) in shapes.iter_mut().zip(&owners) {
            for (part, owner) in shape.parts.iter_mut().zip(owners) {
                if part.kind == houses::SHED && plots.garages.contains(owner) {
                    part.kind = houses::GARAGE;
                }
            }
        }
        let before_gates = {
            let fences: Vec<fences::Fence> = fence_list.iter().chain(&generated).cloned().collect();
            let (before, without) = purpose::gates(
                &mut shapes,
                &owners,
                &house_kinds,
                &map,
                &plots.drives,
                &fences,
            );
            eprintln!(
                "{} barns, halls and garages with a place for their gate, {without} with none",
                before.len() / 2
            );
            before
        };
        premises::place(
            (&mut premises_of, &mut premises_parts),
            &shapes,
            &owners,
            &map,
            &|p| lot_list.iter().any(|lot| lot.contains(p)),
        );
        let all: Vec<plots::Drive> = plots.drives.iter().chain(&plots.paths).copied().collect();
        if std::env::var("BAKE_SURFACES").is_ok() {
            // (For the pictures: the same by rule alone.)
            let rules = plots::Map::new(
                &garden_houses,
                &roads,
                &driveways,
                &corner_outlines,
                &fence_list,
                &land,
            );
            let (plots, _, fences) = plots_and_borders(&rules, &fence_list);
            let fences: Vec<fences::Fence> = fence_list.iter().cloned().chain(fences).collect();
            let drives: Vec<plots::Drive> =
                plots.drives.iter().chain(&plots.paths).copied().collect();
            lines_before = lines_after(&fences, &drives, &plots.yard_cells);
        }
        // The objects mapped by the way and in the country (crosses, shrines, bus stops
        // …), as mapped or moved off roads, drives and houses; the gardens' plants make
        // room for them.
        let inside = |p: Point| chunks.has(p);
        let mut placer = wayside::Placer::new(&map, &all, &plots.gates, &races, &inside);
        let mut wayside = wayside::wayside(&osm, &frame, &mut placer);
        // The tall things (masts, towers, turbines) and transformer stations, the
        // substations' yards fenced.
        let tall = tall::tall(&osm, &frame, &mut placer);
        wayside.extend(tall.placed);
        generated.extend(tall.fences);
        // The power lines' supports, turned to their lines.
        let hi = (lo.0 + cells_x as f64 * CELL, lo.1 + cells_z as f64 * CELL);
        let (power_lines, supports) = power::power(&osm, &frame, &mut placer, (lo, hi));
        wayside.extend(supports);
        // The sport pitches' things and ground, the cemeteries' graves, paths and trees.
        let sport = sport::sport(&osm, &frame, &mut placer);
        wayside.extend(sport.wayside);
        let cemeteries = cemetery::cemeteries(&osm, &frame, &mut placer);
        wayside.extend(cemeteries.wayside);
        // The solar parks' kiosks, tables and fences.
        let parks = solar::place(&solar, &frame, &mut placer);
        eprintln!(
            "{} solar parks with {} tables; tables that couldn't stand: {:?}",
            parks.parks, parks.tables, parks.dropped
        );
        wayside.extend(parks.wayside);
        generated.extend(parks.fences);
        // The signs, then what stands about the villages.
        let way_tags = |r: usize| osm.ways.get(&road_ways[r]).map(|w| &w.meta.tags);
        // (Signs stand a little inside the traffic's end.)
        let driven =
            |p: Point| chunks.inside(p, format::edge::BARRICADES + format::edge::NETWORK_IN + 5.0);
        let signs = signs::signs(
            &osm,
            &frame,
            &mut placer,
            &junction_lines,
            &way_tags,
            &driven,
        );
        let lots: Vec<&Vec<Vec<Point>>> =
            (areas.iter().filter(|a| a.lot)).map(|a| &a.rings).collect();
        let on_lot = |p: Point| lots.iter().any(|r| geometry::inside_rings(r, p));
        let around = places::Around {
            plots: &plots.plots,
            lot: &on_lot,
            signs: &signs,
            before: &wayside.things,
        };
        let towns = signs::places(&osm, &frame);
        let places = places::places(&osm, &frame, &mut placer, &towns, &around);
        wayside.extend(signs.wayside);
        wayside.extend(places.wayside);
        let mut planted = cemeteries.plants;
        planted.extend(places.plants);
        let mut patches = sport.patches;
        // (The open country keeps off the pitches, cemeteries and solar parks.)
        let keep_off: Vec<Vec<Point>> = (patches.iter().map(|p| p.rings[0].clone()))
            .chain(cemeteries.outlines)
            .collect();
        patches.extend(cemeteries.paths);
        let views = signs.views.clone();
        // The survey's hedges where they may stand (the map's barriers win, the bake's own
        // fences yield to them), and its trees (the gardens' bushes too near one go; its
        // bushes are placed once the lawns are known, below).
        let taken: Vec<Vec<Point>> = (all.iter().map(plots::Drive::corners))
            .chain(wayside.things.iter().map(things::Thing::corners))
            .chain(keep_off.iter().cloned())
            .chain(solar.grounds().map(|(_, ring)| ring.clone()))
            .chain(signs.views.iter().cloned())
            .collect();
        let taken: Vec<&[Point]> = taken.iter().map(Vec::as_slice).collect();
        // (Those whose tops aren't green in the photo are walls and panel fences where
        // they stand as one; the rest stay hedges.)
        let mut green: Vec<canopy::Hedge> = Vec::new();
        let mut not_green: Vec<(fences::FenceKind, &canopy::Hedge)> = Vec::new();
        for (k, h) in hedges.iter().enumerate() {
            match seen
                .hedges
                .get(k)
                .copied()
                .flatten()
                .and_then(|l| country::wall(&l))
            {
                Some(kind) => not_green.push((kind, h)),
                None => green.push(h.clone()),
            }
        }
        // (Walls keep off the survey's footprints too: a roof's edge the surface model
        // blurs stands up beside one.)
        let wall_houses: Vec<&[Point]> = (outlines.iter().copied())
            .chain(
                (shapes.iter())
                    .flat_map(|s| &s.parts)
                    .flat_map(|p| p.footprint.first())
                    .chain(unmatched.iter())
                    .map(Vec::as_slice),
            )
            .collect();
        let wall_land = country::Land {
            roads: &roads,
            houses: &wall_houses,
            drives: &taken,
            fences: &fence_list,
            class: &land,
            lake: &|_| false,
            inside: &edge,
            races: &races,
            plants: &[],
            orchards: &orchards,
        };
        let lines: Vec<canopy::Hedge> = not_green.iter().map(|(_, h)| (*h).clone()).collect();
        let mut real_walls: Vec<fences::Fence> = Vec::new();
        let (mut walls_found, mut panels_found) = (0, 0);
        for ((kind, line), pieces) in not_green
            .iter()
            .zip(country::hedges_each(&wall_land, &lines).0)
        {
            let placed = country::walls(pieces, *kind);
            if placed.is_empty() {
                green.push((*line).clone());
            } else {
                walls_found += usize::from(*kind == fences::FenceKind::Wall);
                panels_found += usize::from(*kind == fences::FenceKind::Panel);
                real_walls.extend(placed);
            }
        }
        let survey_land = country::Land {
            roads: &roads,
            houses: &outlines,
            drives: &taken,
            fences: &fence_list,
            class: &land,
            lake: &|_| false,
            inside: &edge,
            races: &races,
            plants: &[],
            orchards: &orchards,
        };
        let (real_hedges, hedges_dropped) = country::hedges(&survey_land, &green);
        let wall_length: f64 = (real_walls.iter().flat_map(|h| h.points.windows(2)))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        eprintln!(
            "survey: {} of {} narrow raised lines not green; {walls_found} of them walls and {panels_found} panel fences ({} pieces, {:.1} km), the rest hedges",
            not_green.len(),
            hedges.len(),
            real_walls.len(),
            wall_length / 1000.0
        );
        let hedge_length: f64 = (real_hedges.iter().flat_map(|h| h.points.windows(2)))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        let longest = (real_hedges.iter())
            .map(|h| {
                let length: f64 = geometry::length(&h.points);
                (length, h.points[h.points.len() / 2])
            })
            .fold((0.0, (0.0, 0.0)), |a, b| if b.0 > a.0 { b } else { a });
        eprintln!(
            "survey: {} hedges placed, {:.1} km (the longest {:.0} m, its middle at ({:.0}, {:.0})); their points dropped: {hedges_dropped:?}",
            real_hedges.len(),
            hedge_length / 1000.0,
            longest.0,
            longest.1.0,
            longest.1.1
        );
        generated = country::yield_to(generated, &real_hedges);
        generated = country::yield_to(generated, &real_walls);
        // The old farmyards' walls and gates towards the street.
        let shaped: std::collections::HashSet<usize> =
            (shapes.iter().flat_map(|s| &s.covers).copied())
                .chain(shapes.iter().map(|s| s.building))
                .collect();
        let footprint = |ring, kind, building: usize| closed_yards::Built {
            ring,
            kind,
            id: building_id(buildings[building].source),
            age: home_ages[building],
            core: cores[building],
        };
        let built: Vec<closed_yards::Built> = (shapes.iter().zip(&owners))
            .flat_map(|(s, owners)| s.parts.iter().zip(owners))
            .map(|(p, &owner)| footprint(p.footprint[0].as_slice(), p.kind, owner))
            .chain(
                (0..buildings.len())
                    .filter(|b| !shaped.contains(b))
                    .map(|b| footprint(buildings[b].points.as_slice(), house_kinds[b], b)),
            )
            .collect();
        let mut standing: Vec<(Point, f64)> = (wayside.things.iter())
            .map(|t| {
                let [l, w, _] = format::thing::BOX[t.kind as usize];
                (t.at, l.hypot(w))
            })
            .collect();
        standing.extend(crowns.iter().map(|c| (c.at, 0.4)));
        standing.extend(planted.iter().map(|p| (p.at, 0.4)));
        let real: Vec<fences::Fence> = (real_walls.iter().chain(&real_hedges)).cloned().collect();
        let closed = yards.as_deref().map(|yards| {
            closed_yards::closed(
                &map,
                yards,
                &built,
                &closed_yards::Around {
                    drives: &all,
                    standing: &standing,
                    real: &real,
                    views: &views,
                    places: &marked,
                    lot: &on_lot,
                },
            )
        });
        let (closed, told) = closed.unwrap_or_default();
        eprintln!("{}", closed_yards::summary(&closed, &told));
        let yard_walls: Vec<fences::Fence> =
            closed.iter().flat_map(|c| &c.fences).cloned().collect();
        generated = country::yield_to(generated, &yard_walls);
        let ways: Vec<fences::Fence> = (closed.iter())
            .map(closed_yards::Closed::way_line)
            .collect();
        generated = country::yield_to(generated, &ways);
        generated.extend(real_walls);
        generated.extend(real_hedges);
        generated.extend(yard_walls);
        // (What's placed after keeps off the ways in.)
        let ways_in: Vec<Vec<Point>> = closed.iter().map(closed_yards::Closed::way_in).collect();
        gardens
            .plants
            .retain(|p| !ways_in.iter().any(|w| geometry::inside(w, p.at)));
        // (No front garden's bush on paving.)
        if let Some(ground) = &traced {
            gardens
                .plants
                .retain(|p| !(ground.at(p.at)).is_some_and(|(c, _)| plots::hard(c)));
        }
        let taken: Vec<&[Point]> = (taken.iter().copied())
            .chain(ways_in.iter().map(Vec::as_slice))
            .collect();
        let mut before_gates = before_gates;
        before_gates.extend(closed.iter().flat_map(|c| c.approach()));
        let gates_kept: Vec<Point> = (plots.gates.iter().copied())
            .chain(closed.iter().flat_map(|c| c.approach()))
            .collect();
        let all_fences: Vec<fences::Fence> = fence_list.iter().chain(&generated).cloned().collect();
        let tall: Vec<canopy::Crown> = (crowns.iter())
            .filter(|c| c.height >= country::BUSH_TALLEST)
            .copied()
            .collect();
        let survey = country::trees(
            &country::Land {
                roads: &roads,
                houses: &outlines,
                drives: &taken,
                fences: &all_fences,
                class: &land,
                lake: &|_| false,
                inside: &edge,
                races: &races,
                plants: &planted,
                orchards: &orchards,
            },
            &tall,
        );
        eprintln!(
            "survey: {} of {} trees placed ({:?}); crowns dropped: {:?}",
            survey.plants.len(),
            tall.len(),
            survey.kinds,
            survey.dropped
        );
        {
            let mut near: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
            let cell = |p: Point| ((p.0 / 16.0).floor() as i64, (p.1 / 16.0).floor() as i64);
            for t in &survey.plants {
                near.entry(cell(t.at)).or_default().push(t.at);
            }
            gardens.plants.retain(|p| {
                let (cx, cz) = cell(p.at);
                (cx - 1..=cx + 1).all(|x| {
                    (cz - 1..=cz + 1).all(|z| {
                        (near.get(&(x, z)).into_iter().flatten())
                            .all(|&q| (p.at.0 - q.0).hypot(p.at.1 - q.1) >= country::SPACING)
                    })
                })
            });
        }
        {
            // (The gardens' plants near an object go: looked up by cell.)
            let mut near: HashMap<(i64, i64), Vec<(Point, f64)>> = HashMap::new();
            for t in &wayside.things {
                let room = format::thing::REACH[t.kind as usize] + 1.0;
                let cell = (
                    (t.at.0 / 16.0).floor() as i64,
                    (t.at.1 / 16.0).floor() as i64,
                );
                near.entry(cell).or_default().push((t.at, room));
            }
            gardens.plants.retain(|p| {
                let (cx, cz) = (
                    (p.at.0 / 16.0).floor() as i64,
                    (p.at.1 / 16.0).floor() as i64,
                );
                (cx - 1..=cx + 1).all(|x| {
                    (cz - 1..=cz + 1).all(|z| {
                        (near.get(&(x, z)).into_iter().flatten())
                            .all(|&(q, room)| (p.at.0 - q.0).hypot(p.at.1 - q.1) >= room)
                    })
                })
            });
        }
        eprintln!(
            "{} cemeteries: {} trees (the squares' too), {} paths",
            keep_off.len()
                - patches
                    .iter()
                    .filter(|p| p.sport != format::pitch::sport::PATH)
                    .count(),
            planted.len(),
            patches
                .iter()
                .filter(|p| p.sport == format::pitch::sport::PATH)
                .count()
        );
        gardens.plants.extend(planted);
        // The things in the gardens, among every fence there now is.
        let fences: Vec<fences::Fence> = fence_list.iter().chain(&generated).cloned().collect();
        let plants: Vec<gardens::Plant> = (gardens.plants.iter().chain(&survey.plants))
            .map(|p| gardens::Plant { ..*p })
            .collect();
        let things = things::things(
            &map,
            &plots,
            &fences,
            &plants,
            &wayside.things,
            &before_gates,
        );
        // The street lanterns, clear of all that.
        let placed: Vec<things::Thing> = (things.things.iter().chain(&wayside.things))
            .copied()
            .collect();
        let lanterns =
            lanterns::lanterns(&map, &all, &gates_kept, &fences, &placed, &plants, &races);
        // (The lanterns and objects standing in a fence's line: a gap in it.)
        let mut standing = lanterns::poles(&lanterns);
        // (Not the solar tables: they keep off their park's fence.)
        standing.extend(
            (wayside.things.iter())
                .filter(|t| {
                    !(format::thing::SOLAR..format::thing::VILLAGE).contains(&usize::from(t.kind))
                })
                .map(|t| {
                    // (A sign's pole wants no more of a gap than it is.)
                    let [l, w, _] = format::thing::BOX[t.kind as usize];
                    let reach = if usize::from(t.kind) >= format::thing::VILLAGE {
                        l.max(w)
                    } else {
                        format::thing::REACH[t.kind as usize]
                    };
                    (t.at, reach)
                }),
        );
        let generated = lanterns::cut_gaps(generated, &standing);
        let keep_off: Vec<Vec<Point>> = (keep_off.into_iter())
            .chain(solar.grounds().map(|(_, ring)| ring.clone()))
            .collect();
        (
            plots,
            gardens,
            generated,
            things,
            lanterns,
            wayside,
            power_lines,
            patches,
            keep_off,
            survey.plants,
            signs.boards,
        )
    };
    for (what, [mapped, kept, moved, dropped]) in &wayside.counts {
        eprintln!(
            "{what}: {mapped} mapped, {kept} placed as mapped, {moved} moved, {dropped} dropped"
        );
    }
    eprintln!(
        "objects left out on purpose: {:?}; moved off: {:?}, up to {:.1} m",
        wayside.skipped, wayside.moved, wayside.farthest
    );
    markers.extend(wayside.dropped.iter().map(|d| Marker {
        at: d.at,
        name: format!("{} dropped", d.what),
        desc: format!(
            "{} {} ({}): no room for it by {}",
            if d.id < 0 { "way" } else { "node" },
            d.id.abs(),
            d.what,
            d.why
        ),
    }));
    eprintln!(
        "signs and village things by kind and look (`format::thing`): {:?}; {} boards, {} without a next place",
        places::counts(&wayside.things),
        boards.len(),
        boards.iter().filter(|b| b.next.is_empty()).count()
    );
    let mut by_sport = [0usize; format::pitch::sport::COUNT as usize];
    for p in &patches {
        by_sport[p.sport as usize] += 1;
    }
    eprintln!(
        "{} patches by sport (`format::pitch::sport`): {by_sport:?}",
        patches.len()
    );
    let lanterns: Vec<lanterns::Lantern> =
        lanterns.into_iter().filter(|l| chunks.has(l.at)).collect();
    eprintln!("{} street lanterns", lanterns.len());
    let mut kinds = [0usize; format::thing::KINDS];
    for t in &things.things {
        kinds[t.kind as usize] += 1;
    }
    eprintln!(
        "{} things in the gardens (by kind {kinds:?})",
        things.things.len()
    );
    // The gardens' things first (their places in the list hash their colours), then the
    // objects.
    let mut things: Vec<things::Thing> = (things.things.iter())
        .filter(|t| chunks.has(t.at))
        .chain(&wayside.things)
        .copied()
        .collect();
    for (points, class) in [(&gardens.lawn, class::LAWN), (&gardens.yard, class::YARD)] {
        for &(x, z) in points {
            if !chunks.has((x, z)) {
                continue;
            }
            let cell =
                &mut classes[index_z(z).min(cells_z - 1) * cells_x + index_x(x).min(cells_x - 1)];
            // (Only over built-up land: a wood, a field or a green in a plot stays.)
            if matches!(*cell, 0 | class::RESIDENTIAL | class::LAWN | class::YARD) {
                *cell = class;
            }
        }
    }
    eprintln!(
        "{} plots ({} farms), {} borders, {} drives ({} plots keep a mapped driveway), {} small buildings made garages; {} front gardens, {} plants, {} paths to doors; {} fences and hedges in all",
        plots.plots.len(),
        plots.plots.iter().filter(|p| p.farm).count(),
        plots.fences.len(),
        plots.drives.len(),
        plots.mapped_drives,
        plots.garages.len(),
        gardens.count,
        gardens.plants.len(),
        plots.paths.len(),
        generated.len()
    );
    let f = plots.followed;
    eprintln!(
        "borders along the photo, in pieces of about 3 m: {} dropped (the same hard ground both sides), {} moved onto the edge of lawn and hard ground, {} kept ({} of them a side unseen)",
        f.dropped, f.moved, f.kept, f.unseen
    );
    eprintln!(
        "farmyards the photo shows: {} (their buildings' plots: {} more farms); drives: {} where the photo shows them, {} by rule; front fences: {} gone and {} cut short where the photo shows the front paved ({:.0} m)",
        plots.farmyards,
        plots.yard_farms,
        plots.photo_drives,
        plots.drives.len() - plots.photo_drives,
        gardens.fronts_dropped,
        gardens.fronts_cut,
        gardens.front_metres_dropped
    );
    fence_list.extend(generated);
    let garages: std::collections::HashSet<usize> = plots.garages.iter().copied().collect();
    // The drives and paths on the map, and the gates.
    let drives: Vec<plots::Drive> = (plots.drives.iter().chain(&plots.paths))
        .filter(|d| chunks.has(d.mouth) && chunks.has(d.end))
        .copied()
        .collect();
    let gates: Vec<Point> = (plots.gates.iter())
        .filter(|&&g| chunks.has(g))
        .copied()
        .collect();

    // Water: lakes levelled with a bed under them, waterways' surfaces and their beds
    // (before the roads are cut and filled: where they cross a stream they stay on top).
    let water_outlines: Vec<Vec<Vec<Point>>> = (areas.iter())
        .filter(|a| a.class == class::WATER)
        .map(|a| a.rings.clone())
        .collect();
    let lakes = water::lakes(&classes, class::WATER, &water_outlines, &mut heights, &grid);
    let biggest = lakes
        .lakes
        .iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .copied();
    eprintln!(
        "{} lakes{}",
        lakes.lakes.len(),
        biggest.map_or(String::new(), |(area, (x, z), low, high)| format!(
            ", the biggest {:.0} m² at ({x:.0}, {z:.0}), level {:.2}..{:.2} m above sea level",
            area, low, high
        ))
    );
    water::waterways(
        &mut roads,
        &lakes,
        &classes,
        class::WATER,
        &outlines,
        &mut heights,
        &grid,
    );

    roads::conform(&roads, &corners, &mut heights, &grid);
    roads::carve_under_bridges(&roads, &mut heights, &grid);
    // Bumps and potholes, on the roads their nodes are on (or next to).
    let features: Vec<Feature> = osm
        .nodes
        .values()
        .filter(|n| !n.meta.deleted())
        .filter_map(|n| {
            let kind = Feature::kind_of(&n.meta.tags)?;
            Feature::place(&roads, kind, frame.to_local(n.lat, n.lon))
        })
        .collect();
    // Zebra crossings, the same way (a line across the road, `kind` unused).
    let zebra_nodes: Vec<(i64, u8)> = (osm.nodes.iter())
        .filter(|(_, n)| !n.meta.deleted() && roads::zebra(&n.meta.tags))
        .map(|(&id, _)| (id, roads::GIVE_WAY))
        .collect();
    let zebras = roads::junction_lines(&roads, &zebra_nodes);
    eprintln!(
        "{} zebra crossings from {} tagged nodes",
        zebras.len(),
        zebra_nodes.len()
    );

    // Resolution per chunk, as a step in grid cells: full detail around buildings, roads
    // and paved areas, coarse everywhere else.
    let mut steps = vec![STEP_EMPTY; chunks_x * chunks_z];
    let chunk_size = CHUNK_CELLS as f64 * CELL;
    let mut refine = |(x, z): Point, margin: f64, step: usize| {
        let range = |v: f64, first: f64, count: usize| {
            let index = |v: f64| (((v - first) / chunk_size).max(0.0) as usize).min(count - 1);
            index(v - margin)..=index(v + margin)
        };
        for cz in range(z, lo.1, chunks_z) {
            for cx in range(x, lo.0, chunks_x) {
                let slot = &mut steps[cz * chunks_x + cx];
                *slot = (*slot).min(step);
            }
        }
    };
    for area in &terrain_areas {
        let (mut lo, mut hi) = (area.outline[0], area.outline[0]);
        for &(x, z) in &area.outline {
            lo = (lo.0.min(x), lo.1.min(z));
            hi = (hi.0.max(x), hi.1.max(z));
        }
        let mut z = lo.1;
        while z <= hi.1 + chunk_size {
            let mut x = lo.0;
            while x <= hi.0 + chunk_size {
                refine((x.min(hi.0), z.min(hi.1)), 4.0, STEP_DETAIL);
                x += chunk_size / 2.0;
            }
            z += chunk_size / 2.0;
        }
    }
    for point in buildings.iter().flat_map(|b| &b.points) {
        refine(*point, 20.0, STEP_DETAIL);
    }
    // Wide enough for the embankments (paths have small ones).
    for road in roads.iter().filter(|r| r.kind != RoadKind::Water) {
        for &point in &road.points {
            refine(point, if road.path { 6.0 } else { 14.0 }, STEP_DETAIL);
        }
    }
    for (i, _) in classes
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == class::PAVED)
    {
        refine(
            (
                grid_x(i % cells_x) + CELL / 2.0,
                grid_z(i / cells_x) + CELL / 2.0,
            ),
            10.0,
            STEP_DETAIL,
        );
    }
    // Pitches, tracks, cemeteries' paths and graves (their lines and graves lie on the
    // ground's triangles).
    for point in patches.iter().flat_map(|p| p.rings.iter().flatten()) {
        refine(*point, 10.0, STEP_DETAIL);
    }
    for t in things
        .iter()
        .filter(|t| (format::thing::GRAVES..format::thing::SOLAR).contains(&(t.kind as usize)))
    {
        refine(t.at, 4.0, STEP_DETAIL);
    }
    // Lakes and waterways' beds (the game draws a lake's surface per cell).
    lakes.levels.each_held(|i, j, level| {
        if !level.is_nan() {
            refine((grid_x(i), grid_z(j)), 4.0, STEP_DETAIL);
        }
    });
    for road in roads.iter().filter(|r| r.kind == RoadKind::Water) {
        for &point in &road.points {
            refine(point, water::reach(road.width) + 4.0, STEP_DETAIL);
        }
    }

    // The villages' ground at half a metre: what the photo shows (read before the plots)
    // on the full-detail chunks' village land, the rest by rule (`surfaces.rs`; written
    // below).
    let village_layers = if ground.is_some() {
        let detail = |c: usize| chunks.on_index(c) && steps[c] == STEP_DETAIL;
        let map = surfaces::Map {
            lo,
            cells: (cells_x, cells_z),
            chunks: (chunks_x, chunks_z),
            detail: &detail,
            classes: &classes,
            lots: &lot_cells,
            drives: (drives.iter())
                .map(|d| {
                    let class = match d.kind {
                        plots::DriveKind::Concrete => format::village::ASPHALT,
                        _ => format::village::PAVERS,
                    };
                    (d.corners(), class)
                })
                .collect(),
            plots: &plots.plots,
            yards: traced.as_ref(),
            before: std::mem::take(&mut lines_before),
            after: lines_after(&fence_list, &drives, &plots.yard_cells),
        };
        let layers = surfaces::layers(&map, &seen)?;
        let names = ["", "asphalt", "pavers", "gravel", "lawn", "soil"];
        eprintln!(
            "villages' ground (half-metre cells, seen + ruled): {}; the roofs' lean measured in {} of {} blocks, median ({:.3}, {:.3}) m per m",
            (1..names.len())
                .map(|c| format!("{} {} + {}", names[c], layers.seen[c], layers.ruled[c]))
                .collect::<Vec<_>>()
                .join(", "),
            seen.blocks.0,
            seen.blocks.1,
            seen.median_lean.0,
            seen.median_lean.1
        );
        layers
    } else {
        Default::default()
    };

    // The survey's trees checked again now the land is as the game reads it (and the
    // lakes are known), and its bushes in the open country (after the lawns and yards).
    // As the game reads it: a coarse chunk keeps the class at the middle of each block.
    let class_at = |(x, z): Point| {
        let (gx, gz) = (index_x(x).min(cells_x - 1), index_z(z).min(cells_z - 1));
        let s = steps[gz / CHUNK_CELLS * chunks_x + gx / CHUNK_CELLS];
        classes[(gz - gz % s + s / 2) * cells_x + gx - gx % s + s / 2]
    };
    // A lake's vertex within a cell of the point: the game draws the water to there.
    let lake_at = |(x, z): Point| {
        let (gx, gz) = (index_x(x), index_z(z));
        (gz.saturating_sub(1)..=(gz + 2).min(cells_z)).any(|j| {
            (gx.saturating_sub(1)..=(gx + 2).min(cells_x)).any(|i| !lakes.levels.get(i, j).is_nan())
        })
    };
    // (The drives, things and lanterns keep the bushes off as houses do.)
    let drive_corners: Vec<Vec<Point>> = (drives.iter().map(plots::Drive::corners))
        .chain(things.iter().map(things::Thing::corners))
        .chain(
            lanterns
                .iter()
                .filter(|l| !l.wall)
                .map(lanterns::Lantern::corners),
        )
        .chain(keep_off.iter().cloned())
        .collect();
    let drive_outlines: Vec<&[Point]> = drive_corners.iter().map(Vec::as_slice).collect();
    let (trees, again) = country::keep(
        &country::Land {
            roads: &roads,
            houses: &[],
            drives: &[],
            fences: &[],
            class: &class_at,
            lake: &lake_at,
            inside: &edge,
            races: &races,
            plants: &[],
            orchards: &orchards,
        },
        survey_trees,
    );
    let mut plants = gardens.plants;
    plants.extend(trees);
    let low: Vec<canopy::Crown> = (crowns.iter())
        .filter(|c| c.height < country::BUSH_TALLEST)
        .copied()
        .collect();
    let bushes = country::trees(
        &country::Land {
            roads: &roads,
            houses: &outlines,
            drives: &drive_outlines,
            fences: &fence_list,
            class: &class_at,
            lake: &lake_at,
            inside: &edge,
            races: &races,
            plants: &plants,
            orchards: &orchards,
        },
        &low,
    );
    eprintln!(
        "survey: trees dropped again: {again:?}; {} of {} bushes placed, crowns dropped: {:?}; {} plants in all",
        bushes.plants.len(),
        low.len(),
        bushes.dropped,
        plants.len() + bushes.plants.len()
    );
    plants.extend(bushes.plants);

    // Vertices of coarse chunks average the terrain around them (instead of point-sampling
    // it). A vertex shared by several chunks uses the coarsest of their steps.
    let vertex_step = |i: usize, j: usize| {
        let (xs, zs) = (chunks_at(i, chunks_x), chunks_at(j, chunks_z));
        let mut step = 0;
        for cz in zs {
            for cx in xs {
                // Chunks off the map have no say.
                if chunks.on_index(cz * chunks_x + cx) {
                    step = step.max(steps[cz * chunks_x + cx]);
                }
            }
        }
        step
    };
    // Each coarse vertex the mean of the heights as they were (all found before any is
    // written).
    let mut coarse = Vec::new();
    for j in 0..=cells_z {
        for i in 0..=cells_x {
            let s = vertex_step(i, j);
            if s > 1 && i.is_multiple_of(s) && j.is_multiple_of(s) {
                let window = |v: usize, max: usize| v.saturating_sub(s / 2)..=(v + s / 2).min(max);
                let (mut sum, mut count) = (0.0, 0.0);
                for wj in window(j, cells_z) {
                    for wi in window(i, cells_x) {
                        // Only land on the map's chunks (at its edge, one-sided).
                        if chunks.vertex_on(wi, wj) {
                            sum += heights[wj * n + wi];
                            count += 1.0;
                        }
                    }
                }
                coarse.push((j * n + i, sum / count));
            }
        }
    }
    for (v, h) in coarse {
        heights[v] = h;
    }
    // Seams: along an edge between chunks of different steps, put the finer side's edge
    // vertices on the coarser side's straight edges, so the surface has no cracks.
    // `a` is the chunk index across the seam (the seam is on its low side), `b` the chunk
    // index along it.
    let seams = (1..chunks_x)
        .flat_map(|a| (0..chunks_z).map(move |b| (false, a, b)))
        .chain((1..chunks_z).flat_map(|a| (0..chunks_x).map(move |b| (true, a, b))));
    for (along_x, a, b) in seams {
        let (chunk_a, chunk_b) = if along_x {
            ((a - 1) * chunks_x + b, a * chunks_x + b)
        } else {
            (b * chunks_x + a - 1, b * chunks_x + a)
        };
        if !chunks.on_index(chunk_a) || !chunks.on_index(chunk_b) {
            continue;
        }
        let s = steps[chunk_a].max(steps[chunk_b]);
        let index = |k: usize| {
            if along_x {
                (a * CHUNK_CELLS) * n + k
            } else {
                k * n + a * CHUNK_CELLS
            }
        };
        for k in b * CHUNK_CELLS..=(b + 1) * CHUNK_CELLS {
            let k0 = k - k % s;
            if !k.is_multiple_of(s) {
                let t = (k - k0) as f64 / s as f64;
                heights[index(k)] = heights[index(k0)] * (1.0 - t) + heights[index(k0 + s)] * t;
            }
        }
    }

    // The power lines' supports' ground, and their heights for the wires' clearance (over
    // the ground as written).
    let on_map = |p: Point| chunks.has(p).then(|| grid.at(&heights, p));
    let lidar = |p: Point| Some(height_at(p.0, p.1)).filter(|h| h.is_finite());
    let short = power::settle(&mut power_lines, &on_map, &lidar);
    let raised: std::collections::BTreeMap<(u8, u64, u64), f64> = (power_lines.supports.iter())
        .filter(|s| s.placed)
        .map(|s| ((s.kind, s.at.0.to_bits(), s.at.1.to_bits()), s.height))
        .collect();
    for t in things.iter_mut() {
        if let Some(&h) = raised.get(&(t.kind, t.at.0.to_bits(), t.at.1.to_bits())) {
            t.height = h;
        }
    }
    let hv = power_lines.spans.iter().filter(|s| s.hv).count();
    eprintln!(
        "power lines: {} supports ({} beyond the map's chunks, {} raised for the clearance, by up to {:.1} m), {} spans ({hv} high voltage), {} short of the clearance{}",
        power_lines.supports.len(),
        power_lines.supports.iter().filter(|s| !s.placed).count(),
        power_lines
            .supports
            .iter()
            .filter(|s| s.height > s.hashed + 0.01)
            .count(),
        power_lines
            .supports
            .iter()
            .map(|s| s.height - s.hashed)
            .fold(0.0, f64::max),
        power_lines.spans.len(),
        short.len(),
        short
            .iter()
            .map(|(m, i)| {
                let s = &power_lines.spans[*i];
                let (a, b) = (&power_lines.supports[s.a], &power_lines.supports[s.b]);
                format!(" (nodes {} to {}: {m:.1} m)", a.id, b.id)
            })
            .collect::<String>()
    );
    for (m, i) in &short {
        let s = &power_lines.spans[*i];
        let (a, b) = (&power_lines.supports[s.a], &power_lines.supports[s.b]);
        markers.push(Marker {
            at: ((a.at.0 + b.at.0) / 2.0, (a.at.1 + b.at.1) / 2.0),
            name: "wires low".into(),
            desc: format!(
                "power line from node {} to {}: {m:.1} m short of the clearance",
                a.id, b.id
            ),
        });
    }
    write_markers(&report, &markers, &frame)?;

    // Write (all little-endian, and the whole file compressed with zlib): b"CSTR", version
    // u32 (`format::VERSION`), cell size f32, chunk cells u32, the lowest point's height above sea level f32
    // (heights are above it), the frame (`osm::Frame`): the centre's latitude and longitude
    // f64 as given and the UTM zone u8 (x east, z south, from the centre rounded to whole
    // metres in that zone), the chunk grid's origin (the corner of its chunk (0, 0)) x, z
    // i32 in cells from the centre, the rectangle round the map's chunks: its first chunk
    // on that grid x, z i32 and its chunks along x and z u32, then which of the
    // rectangle's chunks are on the map, a bit each (row-major, rows along z; bit k % 8 of
    // byte k / 8, 1: on the map; the rest of the last byte 0),
    // then per chunk on the map (row-major, rows along z): step u8 (in cells), the chunk's
    // (chunk cells / step + 1)² vertex heights u16 in centimetres above the lowest point
    // (row-major, each as the wrapping difference from left + above - above-left, or the
    // one neighbour at the edges, or 0; all low bytes, then all high bytes) and
    // (chunk cells / step)² land use classes u8 (row-major; `class`, 11 a lawn, 12 a yard,
    // 13 a cemetery; under a parking lot the class beneath it),
    // road count u32, then per road: kind u8 (0 asphalt, 1 gravel, 2 water, 3 cobbles,
    // 4 dirt, 5 slabs, 6 red asphalt, 7 a railway's track bed), flags u8 (1 a bridge, 2 a path: not a road for
    // cars, 4 raised: a sidewalk or cycle track with its road on its left, 8 its left edge
    // is a kerb, 16 a motorway carriageway with a hard shoulder on its right as driven, 32
    // its rightmost lane is a merge or exit lane in the shoulder's place, 64 a
    // roundabout: `junction=roundabout` or `circular`, 128 a parking aisle), class u8 (`roads::Facts`: 0 motorway, 1 trunk, 2 primary, 3 secondary,
    // 4 tertiary, 5 unclassified, 6 residential, 7 living street, 8 service, 9 track,
    // 10 other), lanes u8 (0: untagged), oneway u8 (0 no, 1 along its points, 2 against),
    // cycle lanes u8 (`Facts::cycle`: bits 0–1 the left side's as seen along the points,
    // 2–3 the right's; 0 none, 1 a lane cars may use, 2 an exclusive one),
    // width f32, crown f32 (fall per metre to the edges),
    // roughness f32 (ISO 8608's displacement spectrum at 0.1 cycles/m, in 10⁻⁶ m³),
    // per end (first point, last point) the width there and the length it tapers to the
    // road's width over (0: none) f32,
    // the lanes going along its points, then against them (`roads::Lanes`): count u8
    // (0: untagged, at most 8), then per lane from left to right as seen driving that way
    // its turns u8 (`roads::turn` bits: 1 left, 2 through, 4 right, 8 reverse, 16 merge to
    // the left, 32 merge to the right, 64 none; 0 untagged) and its change u8
    // (`roads::change`: 0 untagged, 1 yes, 2 not left, 3 not right, 4 no),
    // per end (first point, last point) the road it runs on into u32 (`Road::runs_into`;
    // u32::MAX: none) and which of that road's ends u8 (0 its first point, 1 its last),
    // point count u32, points (x, z in cm, height above the lowest point in mm; a
    // waterway's its water's surface): the first as i32, the others as i16 steps from the one before,
    // then per point how it lies (`junctions::Lie`): cross slope i16 (rising to the right as
    // seen along the points, in `format::BANK` per metre), crown u8 (its share, 255: all of
    // it), share in the blend where roads overlap u8; then per end (first point, last point)
    // the node it starts beside (`Road::joints`) x, z i16 in cm from that point (0, 0: at it),
    // feature count u32, then per feature: road u32, kind u8 (0 bump, 1 hump, 2 table,
    // 3 pothole), along the road, right of its centreline, length (potholes: diameter) and
    // height (potholes: negative) f32 in metres,
    // junction line count u32, then per stop or give-way line or traffic signals: road
    // u32, kind u8 (0 give way, 1 stop, 2 traffic signals), along the road f32 in metres,
    // zebra crossing count u32, then per zebra: road u32, along the road f32 in metres,
    // building count u32, then per building: levels f32 (0: unknown), point count u32,
    // outline points (x, z) f32, roof u8 (0 as the game picks it, 1 flat: a piece of a
    // split outline), OSM id u64 (a relation's with bit 62 set), kind u8
    // (the constants of `houses.rs`), `roof:shape` u8 (0 untagged, 1 flat,
    // 2 gabled, 3 hipped, 4 half-hipped, 5 mansard, 6 skillion, 7 pyramidal), `roof:colour`
    // and `building:colour` each as tagged u8 (0 or 1) and sRGB u8 × 3, the way to the
    // nearest road for cars from its middle (x, z) f32 (0, 0: none near), in an old core
    // u8 (0 or 1),
    // fence count u32, then per fence (barriers: walls, hedges, guard rails too): kind u8
    // (0 rails, 1 metal, 2 panel, 3 wall, 4 hedge, 5 guard rail, a closed farmyard's 6 wall,
    // 7 gate post and 8 gate leaf or door, 9 a low wall with a fence on it; plus 128: made by
    // the bake, a plot's border or a field's hedge, not mapped), height f32, point count u32, points (x, z) f32,
    // corner count u32, then per corner (the inside of a turn between two roads leaving a
    // junction, a fan around its first point): kind u8 (as roads'), point count u32,
    // points (x, z, height above the lowest point) f32,
    // plant count u32, then per plant (front gardens', the open country's, cemeteries'):
    // kind u8 (`gardens::PlantKind`; 1 a garden's small tree, which the bake writes none
    // of), x, z, height f32,
    // lake chunk count u32, then per chunk with a lake's vertex in it (always at full
    // detail, on the map): its index u32 (in the rectangle, row-major), its (chunk cells + 1)² vertices' lake levels
    // u16 in centimetres above the lowest point (u16::MAX: no lake; all low bytes, then
    // all high bytes) and their distances from the shore u8 in half metres (at most 255),
    // lot count u32, then per parking lot (`lots.rs`): kind u8 (as roads'), ring count u32,
    // per ring (closed: its first point again at its end; filled even-odd) point count
    // u32, points (x, z) f32,
    // railway line count u32, then per line a train runs on (`rails.rs`): point count
    // u32, points (x, z, the bed's height above the lowest point) f32, stop count u32,
    // stops' distances along it f32 (m, from its first point, in order),
    // drive count u32, then per drive (`plots.rs`) or path from a gate to a door
    // (`gardens.rs`): kind u8 (`plots::DriveKind`), the house it
    // belongs to u32 (by its place among the buildings), its mouth (at the road, or the
    // gate) and its end (x, z) f32 each, its width f32,
    // gate count u32, then per gate in a front fence (before a door) x, z f32,
    // thing count u32, then per placed thing (the gardens' `things.rs` first, then
    // `wayside.rs`' objects): kind u8 and variant u8 (`format::thing`), x, z, the way its
    // length runs (radians from x towards z) and its height (m) f32,
    // lantern count u32, then per street lantern (`lanterns.rs`): its pole's (or its
    // bracket's on a wall) x, z and the way its arm reaches over the road f32 (radians from
    // x towards z), on a house's wall u8 (0 or 1),
    // power line support count u32, then per support (`power.rs`): kind u8 and variant u8
    // (`format::thing`), placed u8 (1: also in the things list, solid and drawn with its
    // chunk; 0: beyond the map's chunks, only drawn), x, z, its ground's height (above the
    // lowest point), the way its axis runs (radians from x towards z) and its height f32,
    // span count u32, then per span its supports' places in that list u32 each, its
    // conductor count u8 and high voltage u8 (0 or 1: earth wires over it too),
    // patch count u32, then per patch (`sport.rs`' pitches and tracks, `cemetery.rs`'
    // paths): what for u8 (`format::pitch::sport`), its surface u8
    // (`format::pitch::surface`), a running track's lanes u8, its fitted rectangle's
    // middle x, z, the way its length runs (radians from x towards z), its length and
    // width f32, a running track's inner edge (closed; its lanes on its left) point count
    // u32 and points (x, z) f32, ring count u32, then per ring (closed; filled even-odd)
    // point count u32, points (x, z) f32,
    // roof count u32, then per roof with solar panels (`solar.rs`): its building u32 (by
    // its place among the buildings), the share of its sun side's roof they cover u8 (of
    // 255),
    // plant count u32 and per plant its crown's radius f32 (0: its kind's; the survey's
    // trees' their own), fence count u32 and per fence its thickness f32 (0: its kind's;
    // the survey's hedges' their own),
    // shape count u32, then per building given the survey's shape (`shapes.rs`): the
    // building whose looks it takes u32 (by its place among the buildings), count u32 and
    // the buildings it stands for u32 each (its own pieces and those merged into it), part
    // count u32, then per part (a survey building): ring count u32, per ring of its
    // footprint (filled even-odd) point count u32, points (x, z) f32, the survey's ground
    // over the reference f32 (heights are over the mean of the ground at the first ring's
    // points), face count u32, then per face: roof u8 (0 a wall, 1 a roof), point count
    // u32, points (x, z, height over the reference) f32, triangle count u32, triangles
    // (three points' places) u16 each,
    // then per chunk on the map (row-major, rows along z) its ground's tint (`ground.rs`)
    // at its step: (chunk cells / step)² brightness i8 (sixteenths of a stop over its
    // class's mean in the aerial photo), then as many greenness i8 (128ths over its
    // class's mean); a coarse cell's the mean of its block's cells of its class; 0 where
    // the photo has nothing or the class isn't tinted,
    // then per chunk on the map (as the tint) whether it has a layer of the villages'
    // ground u8 (0 or 1; `surfaces.rs`, `format::village`) and if so its (chunk cells ·
    // `SUB`)² cells, two a byte (the even x in the low nibble), rows along x,
    // then per building its roof's tone u8 (`format::looks`, `roofs.rs`), and per shape per
    // part its kind u8 (as the buildings'), its roof's tone u8, and the way its gate or
    // garage doors face u8 (`format::looks::byte_of_way`; 0: none; `purpose.rs`),
    // then the edgings, the borders' lines, the homes' ages and the place-name signs' texts
    // (below),
    // roof count u32, then per building drawn as its outline's box whose roof the survey
    // tells (`boxes.rs`): its place among the buildings u32, its form u8 (as `roof:shape`),
    // the way its ridge runs or a skillion falls u8 (`format::looks::byte_of_way`), its
    // eaves over the mean ground at the outline's points and its ridge over them u16 in
    // centimetres, how far up the gables reach at the ridge's far end and its near one
    // u8 × 2 (of 255),
    // the buildings that are shops, workshops or the like (`premises.rs`): count u32, per one its
    // place u32, kind u8 (`format::premises`), the ways its front and its delivery or roller
    // doors face u8 each (`format::looks::byte_of_way`); then the same of the shapes' parts:
    // count u32, per one its shape's place u32, its own place there u16, the same three bytes,
    // then per fence of the kinds 6 to 9, in the fences' order, whose colours it takes: its
    // house's and its barn's id u64 each, the house's age (`format::looks`) u8, plus 128 in
    // an old core.
    // Over the map's chunks only (the rest of the rectangle isn't written).
    // The lines trains run on, along the rails as they now lie.
    let lines = rails::lines(&osm, &roads, &road_ways);
    for line in &lines {
        let length: f64 = (line.points.windows(2))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        eprintln!(
            "a railway line {:.1} km long with {} stops",
            length / 1000.0,
            line.stops.len()
        );
    }
    let on_heights = || {
        (0..heights.len())
            .filter(|&v| chunks.vertex_on(v % n, v / n))
            .map(|v| heights[v])
    };
    let base = on_heights().fold(f64::INFINITY, f64::min);
    let top = on_heights().fold(f64::NEG_INFINITY, f64::max);
    if top - base > u16::MAX as f64 / 100.0 {
        return Err(format!(
            "relief {:.0} m doesn't fit in centimetres as u16",
            top - base
        )
        .into());
    }
    let mut bytes = Vec::new();
    let mut put = |v: &[u8]| bytes.extend_from_slice(v);
    put(b"CSTR");
    put(&format::VERSION.to_le_bytes());
    put(&(CELL as f32).to_le_bytes());
    put(&(CHUNK_CELLS as u32).to_le_bytes());
    put(&(base as f32).to_le_bytes());
    put(&frame.center.0.to_le_bytes());
    put(&frame.center.1.to_le_bytes());
    put(&[frame.zone]);
    // The chunk grid's origin, the rectangle round the map's chunks and which are on it.
    put(&(chunks.origin.0 as i32).to_le_bytes());
    put(&(chunks.origin.1 as i32).to_le_bytes());
    put(&(chunks.first.0 as i32).to_le_bytes());
    put(&(chunks.first.1 as i32).to_le_bytes());
    put(&(chunks_x as u32).to_le_bytes());
    put(&(chunks_z as u32).to_le_bytes());
    let count = chunks_x * chunks_z;
    put(&(0..count.div_ceil(8))
        .map(|byte| {
            (0..8)
                .filter(|bit| byte * 8 + bit < count && chunks.on_index(byte * 8 + bit))
                .fold(0u8, |b, bit| b | 1 << bit)
        })
        .collect::<Vec<_>>());
    for cz in 0..chunks_z {
        for cx in 0..chunks_x {
            if !chunks.on_index(cz * chunks_x + cx) {
                continue;
            }
            let s = steps[cz * chunks_x + cx];
            let m = CHUNK_CELLS / s;
            let (i0, j0) = (cx * CHUNK_CELLS, cz * CHUNK_CELLS);
            put(&[s as u8]);
            // Each height as what's left after predicting it from its neighbours before
            // it (left plus above minus above-left; at the edges, the one neighbour),
            // wrapping; low bytes first, then high bytes.
            let cm = |i: usize, j: usize| {
                ((heights[(j0 + j * s) * n + i0 + i * s] - base) * 100.0).round() as u16
            };
            let mut left = Vec::new();
            for j in 0..=m {
                for i in 0..=m {
                    let guess = match (i, j) {
                        (0, 0) => 0,
                        (0, _) => cm(0, j - 1),
                        (_, 0) => cm(i - 1, 0),
                        _ => cm(i - 1, j)
                            .wrapping_add(cm(i, j - 1))
                            .wrapping_sub(cm(i - 1, j - 1)),
                    };
                    left.push(cm(i, j).wrapping_sub(guess));
                }
            }
            put(&left.iter().map(|v| *v as u8).collect::<Vec<_>>());
            put(&left.iter().map(|v| (*v >> 8) as u8).collect::<Vec<_>>());
            for j in 0..m {
                for i in 0..m {
                    let k = (j0 + j * s + s / 2) * cells_x + i0 + i * s + s / 2;
                    put(&[if lot_cells[k] { beneath[k] } else { classes[k] }]);
                }
            }
        }
    }
    let polyline = |put: &mut dyn FnMut(&[u8]), points: &[Point]| {
        put(&(points.len() as u32).to_le_bytes());
        for &(x, z) in points {
            put(&(x as f32).to_le_bytes());
            put(&(z as f32).to_le_bytes());
        }
    };
    put(&(roads.len() as u32).to_le_bytes());
    for road in &roads {
        let flags = road.bridge as u8
            | (road.path as u8) << 1
            | (road.raised as u8) << 2
            | (road.kerbed as u8) << 3
            | (road.shoulder as u8) << 4
            | (road.in_shoulder as u8) << 5
            | (road.facts.roundabout as u8) << 6
            | (road.aisle as u8) << 7;
        put(&[road.kind as u8, flags]);
        put(&[road.facts.class, road.facts.lanes, road.facts.oneway]);
        put(&[road.facts.cycle[0] | road.facts.cycle[1] << 2]);
        put(&(road.width as f32).to_le_bytes());
        put(&(road.crown() as f32).to_le_bytes());
        put(&(road.roughness as f32).to_le_bytes());
        for (width, length) in road.ends {
            put(&(width as f32).to_le_bytes());
            put(&(length as f32).to_le_bytes());
        }
        for way in [&road.facts.forward, &road.facts.backward] {
            put(&[way.count]);
            for i in 0..way.count as usize {
                put(&[way.turns[i], way.change[i]]);
            }
        }
        for into in road.runs_into {
            let (other, end) = into.map_or((u32::MAX, 0), |(r, e)| (r as u32, e as u8));
            put(&other.to_le_bytes());
            put(&[end]);
        }
        put(&(road.points.len() as u32).to_le_bytes());
        // Centimetres along, millimetres up: the first point as is, then the steps.
        let mut last = [0i32; 3];
        for (i, &(x, z)) in road.points.iter().enumerate() {
            let height = road.heights.get(i).map_or(0.0, |h| h - base);
            let at = [
                (x * 100.0).round() as i32,
                (z * 100.0).round() as i32,
                (height * 1000.0).round() as i32,
            ];
            for k in 0..3 {
                if i == 0 {
                    put(&at[k].to_le_bytes());
                } else {
                    let step = i16::try_from(at[k] - last[k]).map_err(|_| "road step too long")?;
                    put(&step.to_le_bytes());
                }
            }
            last = at;
        }
        for i in 0..road.points.len() {
            let lie = road.lie(i);
            put(&((lie.bank / format::BANK).round() as i16).to_le_bytes());
            put(&[lie.crown, lie.share].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
        // The nodes its ends lie beside, from the first and the last point (cm).
        let cm = |v: f64| (v * 100.0).round() as i32;
        for (joint, end) in road.joints.iter().zip([0, road.points.len() - 1]) {
            let p = road.points[end];
            let (x, z) = joint.unwrap_or(p);
            for off in [cm(x) - cm(p.0), cm(z) - cm(p.1)] {
                put(&i16::try_from(off)
                    .map_err(|_| "a node too far off")?
                    .to_le_bytes());
            }
        }
    }
    put(&(features.len() as u32).to_le_bytes());
    for f in &features {
        put(&(f.road as u32).to_le_bytes());
        put(&[f.kind as u8]);
        for v in [f.along, f.right, f.size, f.height] {
            put(&(v as f32).to_le_bytes());
        }
    }
    put(&(junction_lines.len() as u32).to_le_bytes());
    for line in &junction_lines {
        put(&(line.road as u32).to_le_bytes());
        put(&[line.kind]);
        put(&(line.along as f32).to_le_bytes());
    }
    put(&(zebras.len() as u32).to_le_bytes());
    for zebra in &zebras {
        put(&(zebra.road as u32).to_le_bytes());
        put(&(zebra.along as f32).to_le_bytes());
    }
    put(&(buildings.len() as u32).to_le_bytes());
    for (k, building) in buildings.iter().enumerate() {
        put(&(building.levels as f32).to_le_bytes());
        polyline(&mut put, &building.points);
        put(&[building.piece as u8]);
        put(&building_id(building.source).to_le_bytes());
        let kind = if garages.contains(&k) {
            houses::GARAGE
        } else {
            house_kinds[k]
        };
        put(&[kind, building.roof]);
        for colour in [building.roof_colour, building.wall_colour] {
            let [r, g, b] = colour.unwrap_or_default();
            put(&[colour.is_some() as u8, r, g, b]);
        }
        let (x, z) = fronts[k].unwrap_or_default();
        put(&(x as f32).to_le_bytes());
        put(&(z as f32).to_le_bytes());
        put(&[cores[k] as u8]);
    }
    put(&(fence_list.len() as u32).to_le_bytes());
    for fence in &fence_list {
        put(&[fence.kind as u8 | u8::from(fence.way == 0) << 7]);
        put(&(fence.height as f32).to_le_bytes());
        polyline(&mut put, &fence.points);
    }
    put(&(corners.len() as u32).to_le_bytes());
    for corner in &corners {
        put(&[corner.kind as u8]);
        put(&(corner.points.len() as u32).to_le_bytes());
        for &(x, z, h) in &corner.points {
            for v in [x, z, h - base] {
                put(&(v as f32).to_le_bytes());
            }
        }
    }
    put(&(plants.len() as u32).to_le_bytes());
    for plant in &plants {
        put(&[plant.kind as u8]);
        for v in [plant.at.0, plant.at.1, plant.size] {
            put(&(v as f32).to_le_bytes());
        }
    }
    let lake_chunks: Vec<usize> = (0..chunks_x * chunks_z)
        .filter(|&c| chunks.on_index(c))
        .filter(|&c| {
            let (i0, j0) = (c % chunks_x * CHUNK_CELLS, c / chunks_x * CHUNK_CELLS);
            (j0..=j0 + CHUNK_CELLS)
                .any(|j| (i0..=i0 + CHUNK_CELLS).any(|i| !lakes.levels.get(i, j).is_nan()))
        })
        .collect();
    put(&(lake_chunks.len() as u32).to_le_bytes());
    for &c in &lake_chunks {
        assert_eq!(steps[c], STEP_DETAIL, "a lake in a coarse chunk");
        put(&(c as u32).to_le_bytes());
        let (i0, j0) = (c % chunks_x * CHUNK_CELLS, c / chunks_x * CHUNK_CELLS);
        let vertices = || {
            (j0..=j0 + CHUNK_CELLS)
                .flat_map(move |j| (i0..=i0 + CHUNK_CELLS).map(move |i| j * n + i))
        };
        let cm: Vec<u16> = vertices()
            .map(|v| {
                let level = lakes.levels.at(v);
                if level.is_nan() {
                    u16::MAX
                } else {
                    (((level - base) * 100.0).round() as u16).min(u16::MAX - 1)
                }
            })
            .collect();
        put(&cm.iter().map(|v| *v as u8).collect::<Vec<_>>());
        put(&cm.iter().map(|v| (*v >> 8) as u8).collect::<Vec<_>>());
        put(&vertices()
            .map(|v| (lakes.shore.at(v) * 2.0).round().min(255.0) as u8)
            .collect::<Vec<_>>());
    }
    put(&(lot_list.len() as u32).to_le_bytes());
    for lot in &lot_list {
        put(&[lot.kind as u8]);
        put(&(lot.rings.len() as u32).to_le_bytes());
        for ring in &lot.rings {
            polyline(&mut put, ring);
        }
    }
    put(&(lines.len() as u32).to_le_bytes());
    for line in &lines {
        put(&(line.points.len() as u32).to_le_bytes());
        for &(x, z, h) in &line.points {
            for v in [x, z, h - base] {
                put(&(v as f32).to_le_bytes());
            }
        }
        put(&(line.stops.len() as u32).to_le_bytes());
        for &s in &line.stops {
            put(&(s as f32).to_le_bytes());
        }
    }
    put(&(drives.len() as u32).to_le_bytes());
    for drive in &drives {
        put(&[drive.kind as u8]);
        put(&(drive.house as u32).to_le_bytes());
        for v in [
            drive.mouth.0,
            drive.mouth.1,
            drive.end.0,
            drive.end.1,
            drive.width,
        ] {
            put(&(v as f32).to_le_bytes());
        }
    }
    put(&(gates.len() as u32).to_le_bytes());
    for gate in &gates {
        put(&(gate.0 as f32).to_le_bytes());
        put(&(gate.1 as f32).to_le_bytes());
    }
    put(&(things.len() as u32).to_le_bytes());
    for thing in &things {
        put(&[thing.kind, thing.variant]);
        for v in [thing.at.0, thing.at.1, thing.angle, thing.height] {
            put(&(v as f32).to_le_bytes());
        }
    }
    put(&(lanterns.len() as u32).to_le_bytes());
    for lantern in &lanterns {
        for v in [lantern.at.0, lantern.at.1, lantern.angle] {
            put(&(v as f32).to_le_bytes());
        }
        put(&[lantern.wall as u8]);
    }
    put(&(power_lines.supports.len() as u32).to_le_bytes());
    for s in &power_lines.supports {
        put(&[s.kind, s.variant, s.placed as u8]);
        for v in [s.at.0, s.at.1, s.ground - base, s.angle, s.height] {
            put(&(v as f32).to_le_bytes());
        }
    }
    put(&(power_lines.spans.len() as u32).to_le_bytes());
    for s in &power_lines.spans {
        put(&(s.a as u32).to_le_bytes());
        put(&(s.b as u32).to_le_bytes());
        put(&[s.wires, s.hv as u8]);
    }
    put(&(patches.len() as u32).to_le_bytes());
    for patch in &patches {
        put(&[patch.sport, patch.surface, patch.lanes]);
        for v in [
            patch.centre.0,
            patch.centre.1,
            patch.angle,
            patch.length,
            patch.width,
        ] {
            put(&(v as f32).to_le_bytes());
        }
        polyline(&mut put, &patch.line);
        put(&(patch.rings.len() as u32).to_le_bytes());
        for ring in &patch.rings {
            polyline(&mut put, ring);
        }
    }
    put(&(solar.roofs.len() as u32).to_le_bytes());
    for &(building, share) in &solar.roofs {
        put(&(building as u32).to_le_bytes());
        put(&[(share * 255.0).round().clamp(1.0, 255.0) as u8]);
    }
    put(&(plants.len() as u32).to_le_bytes());
    for plant in &plants {
        put(&(plant.crown as f32).to_le_bytes());
    }
    put(&(fence_list.len() as u32).to_le_bytes());
    for fence in &fence_list {
        put(&(fence.width as f32).to_le_bytes());
    }
    let mut shape_bytes = Vec::new();
    let mut put_shape = |v: &[u8]| shape_bytes.extend_from_slice(v);
    {
        let put = &mut put_shape;
        put(&(shapes.len() as u32).to_le_bytes());
        for shape in &shapes {
            put(&(shape.building as u32).to_le_bytes());
            put(&(shape.covers.len() as u32).to_le_bytes());
            for &b in &shape.covers {
                put(&(b as u32).to_le_bytes());
            }
            put(&(shape.parts.len() as u32).to_le_bytes());
            for part in &shape.parts {
                put(&(part.footprint.len() as u32).to_le_bytes());
                for ring in &part.footprint {
                    polyline(put, ring);
                }
                put(&(part.ground as f32).to_le_bytes());
                put(&(part.faces.len() as u32).to_le_bytes());
                for face in &part.faces {
                    put(&[u8::from(face.roof)]);
                    put(&(face.points.len() as u32).to_le_bytes());
                    for p in &face.points {
                        for v in p {
                            put(&(*v as f32).to_le_bytes());
                        }
                    }
                    put(&(face.triangles.len() as u32).to_le_bytes());
                    for t in &face.triangles {
                        for k in t {
                            put(&k.to_le_bytes());
                        }
                    }
                }
            }
        }
    }
    put(&shape_bytes);
    // The ground's tint, of the classes as the file has them (under a lot the class
    // beneath it).
    let written = |k: usize| if lot_cells[k] { beneath[k] } else { classes[k] };
    let references = ground.as_ref().map(|g| g.references(&written));
    let tint_at = |k: usize, class: u8| -> Option<[i8; 2]> {
        ground
            .as_ref()?
            .tint(k, class, &written, references.as_ref()?)
    };
    let mut tint_bytes = Vec::new();
    for cz in 0..chunks_z {
        for cx in 0..chunks_x {
            if !chunks.on_index(cz * chunks_x + cx) {
                continue;
            }
            let s = steps[cz * chunks_x + cx];
            let m = CHUNK_CELLS / s;
            let (i0, j0) = (cx * CHUNK_CELLS, cz * CHUNK_CELLS);
            let mut tints = Vec::with_capacity(m * m);
            for j in 0..m {
                for i in 0..m {
                    let class = written((j0 + j * s + s / 2) * cells_x + i0 + i * s + s / 2);
                    let (mut sum, mut count) = ([0i32; 2], 0);
                    for v in j0 + j * s..j0 + (j + 1) * s {
                        for u in i0 + i * s..i0 + (i + 1) * s {
                            let k = v * cells_x + u;
                            if written(k) != class {
                                continue;
                            }
                            if let Some(t) = tint_at(k, class) {
                                sum = [sum[0] + i32::from(t[0]), sum[1] + i32::from(t[1])];
                                count += 1;
                            }
                        }
                    }
                    tints.push(if count > 0 {
                        sum.map(|v| (v as f64 / f64::from(count)).round() as i8)
                    } else {
                        [0, 0]
                    });
                }
            }
            tint_bytes.extend(tints.iter().map(|t| t[0] as u8));
            tint_bytes.extend(tints.iter().map(|t| t[1] as u8));
        }
    }
    put(&tint_bytes);
    eprintln!("the ground's tint: {} KiB raw", tint_bytes.len() / 1024);
    // The villages' ground's layers.
    let mut layer_bytes = Vec::new();
    for c in (0..chunks_x * chunks_z).filter(|&c| chunks.on_index(c)) {
        match village_layers.chunks.get(&c) {
            Some(layer) => {
                layer_bytes.push(1);
                layer_bytes.extend_from_slice(layer);
            }
            None => layer_bytes.push(0),
        }
    }
    put(&layer_bytes);
    // What every roof and part looks like.
    put(&tones);
    for part in shapes.iter().flat_map(|s| &s.parts) {
        let way = (part.way).map_or(0, |w| format::looks::byte_of_way(w.1.atan2(w.0)));
        put(&[part.kind, part.tone, way]);
    }
    // The edgings, by the chunk (its place in the file).
    let mut edging_bytes = Vec::new();
    let place: HashMap<usize, u32> = (0..chunks_x * chunks_z)
        .filter(|&c| chunks.on_index(c))
        .zip(0..)
        .collect();
    let size_of_chunk = CHUNK_CELLS as f64 * CELL;
    let edging_pieces = yards::by_chunk(&edgings, lo, size_of_chunk, |p| {
        let at = |v: f64, lo: f64| ((v - lo) / size_of_chunk).floor() as usize;
        place
            .get(&(at(p.1, lo.1) * chunks_x + at(p.0, lo.0)))
            .copied()
    });
    edging_bytes.extend((edging_pieces.len() as u32).to_le_bytes());
    for (chunk, edging) in &edging_pieces {
        edging_bytes.extend(chunk.to_le_bytes());
        edging_bytes.push(edging.kind);
        polyline(
            &mut |b: &[u8]| edging_bytes.extend_from_slice(b),
            &edging.points,
        );
    }
    put(&edging_bytes);
    // The lines of the layers' borders where the parcels are traced, by the chunk.
    let mut border_bytes = Vec::new();
    let bordered: Vec<(u32, &Vec<_>)> = (village_layers.borders.iter())
        .filter_map(|(c, b)| Some((*place.get(c)?, b)))
        .collect();
    border_bytes.extend((bordered.len() as u32).to_le_bytes());
    for (chunk, borders) in &bordered {
        border_bytes.extend(chunk.to_le_bytes());
        border_bytes.extend((borders.len() as u32).to_le_bytes());
        border_bytes.extend(format::village::packed(borders));
    }
    put(&border_bytes);
    // When each home was built, a byte a building.
    put(&home_ages);
    // What stands on the place-name signs, by their places (as the things have them).
    put(&(boards.len() as u32).to_le_bytes());
    for b in &boards {
        put(&(b.at.0 as f32).to_le_bytes());
        put(&(b.at.1 as f32).to_le_bytes());
        for text in [&b.name, &b.municipality, &b.district, &b.next] {
            put(&[u8::try_from(text.len())?]);
            put(text.as_bytes());
        }
        put(&[b.km]);
    }
    // The boxes' roofs by the survey.
    put(&(survey_roofs.len() as u32).to_le_bytes());
    for (building, roof) in &survey_roofs {
        put(&(*building as u32).to_le_bytes());
        put(&roof.bytes());
    }
    // The shops, workshops and works: the buildings, then the shapes' parts.
    let premises_bytes = premises::bytes(&premises_of, &premises_parts);
    put(&premises_bytes);
    {
        let list: Vec<(u64, &[Point])> = (buildings.iter())
            .map(|b| (building_id(b.source), b.points.as_slice()))
            .collect();
        if let Ok(path) = std::env::var("BAKE_PREMISES") {
            let dump = premises::dump(&premises_of, &list, &house_kinds, &premises_told);
            std::fs::write(path, dump)?;
        }
        eprintln!("{}", premises::counts(&premises_of, &premises_parts));
    }
    // Whose each fence is that takes its house's and barn's colours.
    for fence in fence_list.iter().filter(|f| f.kind.owned()) {
        // (A front garden's wall: the old home's nearest.)
        let home = fence.home.unwrap_or_else(|| {
            let at = fence.points[fence.points.len() / 2];
            let far = |b: usize| {
                let r = &buildings[b].points;
                (0..r.len())
                    .map(|i| geometry::to_segment(at, r[i], r[(i + 1) % r.len()]))
                    .fold(f64::MAX, f64::min)
            };
            let old = |a: u8| matches!(a, format::looks::OLD | format::looks::TIMBERED);
            let nearest = (0..buildings.len())
                .filter(|&b| old(home_ages[b]))
                .map(|b| (far(b), b))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            nearest.map_or_else(fences::Home::default, |(_, b)| fences::Home {
                house: building_id(buildings[b].source),
                barn: building_id(buildings[b].source),
                age: home_ages[b],
                core: cores[b],
            })
        });
        put(&home.house.to_le_bytes());
        put(&home.barn.to_le_bytes());
        put(&[home.age | u8::from(home.core) << 7]);
    }
    eprintln!(
        "borders of the traced ground: {} KiB raw",
        border_bytes.len() / 1024
    );
    eprintln!(
        "{} edgings, {} KiB raw",
        edging_pieces.len(),
        edging_bytes.len() / 1024
    );
    eprintln!(
        "the villages' ground: {} layers, {} KiB raw, {} KiB deflated alone",
        village_layers.chunks.len(),
        layer_bytes.len() / 1024,
        miniz_oxide::deflate::compress_to_vec_zlib(&layer_bytes, 8).len() / 1024
    );
    eprintln!(
        "{} building shapes ({} parts, {} faces): {} KiB raw",
        shapes.len(),
        shapes.iter().map(|s| s.parts.len()).sum::<usize>(),
        (shapes.iter().flat_map(|s| &s.parts))
            .map(|p| p.faces.len())
            .sum::<usize>(),
        shape_bytes.len() / 1024
    );
    let raw = bytes.len();
    let bytes = miniz_oxide::deflate::compress_to_vec_zlib(&bytes, 8);
    std::fs::write(out, &bytes)?;
    eprintln!(
        "compressed {} KiB to {} KiB",
        raw / 1024,
        bytes.len() / 1024
    );
    let count = |s: usize| {
        (0..steps.len())
            .filter(|&c| chunks.on_index(c) && steps[c] == s)
            .count()
    };
    eprintln!(
        "chunks: {} at {CELL} m, {} at {} m",
        count(STEP_DETAIL),
        count(STEP_EMPTY),
        CELL * STEP_EMPTY as f64
    );
    eprintln!(
        "wrote {out}: {} chunks of {cells_x}x{cells_z} cells of {CELL} m, {} roads, {} buildings, {} fences, {} areas, relief {:.1} m, {} KiB",
        chunks.count(),
        roads.len(),
        buildings.len(),
        fence_list.len(),
        areas.len(),
        top - base,
        bytes.len() / 1024
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A way leaving the map and coming back is two runs, each ending `EDGE_CLIP` in from
    /// the edge (a map of one chunk, ±48 m).
    #[test]
    fn ways_are_clipped_at_the_edge() {
        let map = chunks::Chunks::rectangle(1, 1);
        let way = [
            (0.0, 0.0),
            (42.0, 0.0),
            (46.0, 4.0),
            (42.0, 8.0),
            (-60.0, 8.0),
        ];
        let runs = clip(&way, &map, EDGE_CLIP, |&p| p, |p, _| p);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0], vec![(0.0, 0.0), (42.0, 0.0), (44.0, 2.0)]);
        assert_eq!(runs[1], vec![(44.0, 6.0), (42.0, 8.0), (-44.0, 8.0)]);
        // Wholly inside, one run as it is; wholly outside, none.
        assert_eq!(
            clip(&way[..2], &map, EDGE_CLIP, |&p| p, |p, _| p),
            vec![way[..2].to_vec()]
        );
        assert!(
            clip(
                &[(60.0, 0.0), (70.0, 0.0)],
                &map,
                EDGE_CLIP,
                |&p| p,
                |p, _| p
            )
            .is_empty()
        );
    }

    /// On an L-shaped map (two chunks along x, one down from the left) a way along the
    /// arm is cut short of its end, and one through the inner corner rounds it.
    #[test]
    fn ways_are_clipped_at_an_ls_outline() {
        let map = chunks::Chunks::from_rects((0, 0), &[[0, 0, 1, 0], [0, 1, 0, 1]]).unwrap();
        let runs = clip(
            &[(10.0, 50.0), (250.0, 50.0)],
            &map,
            EDGE_CLIP,
            |&p| p,
            |p, _| p,
        );
        assert_eq!(runs, vec![vec![(10.0, 50.0), (188.0, 50.0)]]);
        // Down the arm along z and out at its foot.
        let runs = clip(
            &[(50.0, 10.0), (50.0, 300.0)],
            &map,
            EDGE_CLIP,
            |&p| p,
            |p, _| p,
        );
        assert_eq!(runs, vec![vec![(50.0, 10.0), (50.0, 188.0)]]);
        // From the arm along x into the gap below it: stops 4 m short of its side.
        let runs = clip(
            &[(150.0, 50.0), (150.0, 150.0)],
            &map,
            EDGE_CLIP,
            |&p| p,
            |p, _| p,
        );
        assert_eq!(runs, vec![vec![(150.0, 50.0), (150.0, 92.0)]]);
        // Buildings and the open country see the same outline.
        assert!(map.has((150.0, 50.0)) && !map.has((150.0, 150.0)));
        assert!(!map.inside((70.0, 150.0), EDGE_OPEN));
        assert!(map.inside((50.0, 50.0), EDGE_OPEN));
    }
}
