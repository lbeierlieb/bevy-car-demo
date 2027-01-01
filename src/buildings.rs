//! Houses from the OSM building outlines (visual; collisions are a box per outline,
//! `obstacles.rs`). Each outline is fitted with a rectangle aligned to its longest edge.
//! What a house looks like follows from its tags (`building`, `roof:shape`, colours,
//! `building:levels`), its age as the bake tells it (`Age`: `style.rs` has what each looks
//! like) and, where they say nothing, from rules hashed from its OSM id, so it looks the
//! same every time and on every machine. What's on the walls is `facade.rs`'s. A barn or a hall has
//! a gate and few windows or none, a garage its doors, a carport stands open on posts
//! (solid as its posts and its roof). A roof's colour and what it's covered with follow the
//! tone the bake measured in the aerial photo (`RoofTone`, `Look::cover`).
//!
//! Two levels of detail (`Buildings` in the graphics settings): simple (the walls, the
//! roof's shape, the kinds' shapes: a church's tower, a barn's height) and detailed
//! (adds window frames and sills, doors, shutters, window boxes, chimneys, most of the
//! timber framing and gutters). The glass is the same in both (shared, so the lit
//! windows at night don't depend on it), and so are the solar panels on the roofs the map
//! lists (`Building::solar`, `House::solar`: laid on the roof's sun side as `House::roof`
//! builds it; rows tilted south on a flat roof).

use crate::maths;
use std::f32::consts::PI;

use bevy::prelude::*;

use crate::terrain::{Building, FlatMesh, Terrain, hash};

mod facade;
mod premises;
mod shaped;
mod style;
mod surface;
mod village;
mod works;
pub mod yard;
use facade::{Facades, Part, Site, Wall};
pub use premises::{Premises, PremisesKind};
pub use shaped::{COVER, cover, solids};
pub use style::Age;
use style::Look;
use surface::{Eaves, FAR, place_wall};
pub use surface::{HouseLook, HouseMaterial, HouseMesh};
pub(crate) use surface::{PACKED_UV_0, PACKED_UV_1};

const STOREY: f32 = 2.8;
/// Footprints smaller than this (m²) get a flat roof (sheds, garages).
const SHED_AREA: f32 = 20.0;
/// Glass, unlit by day.
const GLASS: [f32; 4] = [0.05, 0.06, 0.08, 1.0];
/// Windows' sills above the storey's floor (m), and how many in a hundred are lit at night.
const SILL: f32 = 0.9;
/// The share of barns without a window.
const BARE_BARNS: f32 = 0.5;
const LIT: u32 = 40;
/// A door: width and height (m).
const DOOR: Vec2 = Vec2::new(1.0, 2.1);
/// Glass and frames stand this far off the wall (m).
const PROUD: f32 = 0.03;

/// What a building is, by its `building` tag (`amenity=place_of_worship` makes a church).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingKind {
    House,
    /// Garages: low, wide doors.
    Garage,
    /// Barns, stables and farm buildings: tall, boarded, big doors.
    Barn,
    /// Sheds and huts: small and wooden.
    Shed,
    /// Churches and chapels: a nave and a tower.
    Church,
    /// Schools, shops, offices, industry: plainer and bigger.
    Plain,
    /// An old transformer tower ("Turmstation", `building=transformer_tower`): tall and
    /// narrow, brick or rendered, a pyramid or hipped roof, no windows, a steel door.
    TransformerTower,
    /// A transformer station's or substation's building (`power=substation`): low, plain,
    /// no windows, steel doors.
    Station,
    /// Workshops', works' and farms' halls: sheet metal walls, roller doors.
    Hall,
    /// A roof on posts: carports, wood stores.
    Carport,
    /// A fire station (`amenity=fire_station`): plain, its bays' red doors to the road,
    /// "FEUERWEHR" over them.
    FireStation,
}

impl BuildingKind {
    /// The kind a baked file's byte stands for, if any.
    pub fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::House,
            Self::Garage,
            Self::Barn,
            Self::Shed,
            Self::Church,
            Self::Plain,
            Self::TransformerTower,
            Self::Station,
            Self::Hall,
            Self::Carport,
            Self::FireStation,
        ]
        .get(usize::from(byte))
        .copied()
    }
}

/// A roof's shape (OSM's `roof:shape`, or picked by the rules).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofShape {
    Flat,
    Gabled,
    Hipped,
    HalfHipped,
    Mansard,
    /// One slope, high along one long side.
    Skillion,
    Pyramidal,
}

impl RoofShape {
    /// The shape a baked file's byte stands for (0: none tagged).
    pub fn from_byte(byte: u8) -> Option<Option<Self>> {
        [
            None,
            Some(Self::Flat),
            Some(Self::Gabled),
            Some(Self::Hipped),
            Some(Self::HalfHipped),
            Some(Self::Mansard),
            Some(Self::Skillion),
            Some(Self::Pyramidal),
        ]
        .get(usize::from(byte))
        .copied()
    }
}

/// The roof the survey tells of a building drawn as its outline's fitted box (the bake's
/// `boxes.rs`).
#[derive(Clone, Debug, PartialEq)]
pub struct SurveyRoof {
    /// Flat, gabled, hipped, half-hipped or a skillion.
    pub shape: RoofShape,
    /// The way its ridge runs; the way a skillion falls.
    pub way: Vec2,
    /// Its eaves over the mean ground at the outline's points, its ridge over the eaves (m).
    pub eave: f32,
    pub rise: f32,
    /// How far up the gable walls reach at the ridge's far end and its near one (1: to the
    /// ridge, 0: hipped from the eaves up).
    pub knees: [f32; 2],
}

/// A roof's tone, as the bake measured it in the aerial photo (`format::looks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofTone {
    /// Clay tiles: red, weathered to a dull red, brown.
    Red,
    Weathered,
    Brown,
    /// Grey concrete tiles or fibre cement.
    Grey,
    /// Slate, anthracite.
    Dark,
    /// Bare or light sheet metal.
    Metal,
}

impl RoofTone {
    /// The tone a baked file's byte stands for (0: not told).
    pub fn from_byte(byte: u8) -> Option<Option<Self>> {
        use crate::terrain::format::looks;
        Some(match byte {
            looks::NO_TONE => None,
            looks::RED => Some(Self::Red),
            looks::WEATHERED => Some(Self::Weathered),
            looks::BROWN => Some(Self::Brown),
            looks::GREY => Some(Self::Grey),
            looks::DARK => Some(Self::Dark),
            looks::METAL => Some(Self::Metal),
            _ => return None,
        })
    }
}

/// A house's own random number for `salt`, 0 to 1 (from its OSM id: the same everywhere).
fn roll(building: &Building, salt: u32) -> f32 {
    let id = building.id;
    hash((id as u32 ^ (id >> 32) as u32).wrapping_mul(0x9e37_79b1) ^ salt.wrapping_mul(0x85eb_ca6b))
}

fn pick<T: Copy>(items: &[T], r: f32) -> T {
    items[((r * items.len() as f32) as usize).min(items.len() - 1)]
}

/// Darker (or lighter, above 1) by `f`.
fn shade(c: [f32; 4], f: f32) -> [f32; 4] {
    [
        (c[0] * f).min(1.0),
        (c[1] * f).min(1.0),
        (c[2] * f).min(1.0),
        1.0,
    ]
}

/// Churches' and transformer towers' render: whites and a cream (linear; homes': `style.rs`).
const RENDER: [[f32; 4]; 3] = [
    [0.92, 0.89, 0.82, 1.0],
    [0.96, 0.95, 0.92, 1.0],
    [0.90, 0.84, 0.68, 1.0],
];
/// Old transformer towers' bricks.
const BRICK: [[f32; 4]; 3] = [
    [0.45, 0.17, 0.11, 1.0],
    [0.52, 0.24, 0.15, 1.0],
    [0.38, 0.16, 0.12, 1.0],
];
/// The power's buildings' steel doors.
const STEEL_DOOR: [f32; 4] = [0.36, 0.38, 0.38, 1.0];
/// Plain buildings: greys, white, beige.
const PLAIN: [[f32; 4]; 4] = [
    [0.78, 0.78, 0.76, 1.0],
    [0.90, 0.90, 0.88, 1.0],
    [0.82, 0.78, 0.70, 1.0],
    [0.62, 0.63, 0.64, 1.0],
];
/// Boards: weathered browns and greys.
const BOARDS: [[f32; 4]; 5] = [
    [0.20, 0.125, 0.075, 1.0],
    [0.30, 0.27, 0.235, 1.0],
    [0.27, 0.17, 0.10, 1.0],
    [0.14, 0.085, 0.055, 1.0],
    [0.34, 0.23, 0.14, 1.0],
];
/// A barn's old plaster, and its sandstone.
const BARN_PLASTER: [[f32; 4]; 4] = [
    [0.62, 0.57, 0.47, 1.0],
    [0.70, 0.66, 0.58, 1.0],
    [0.55, 0.51, 0.45, 1.0],
    [0.64, 0.53, 0.38, 1.0],
];
const SANDSTONE: [[f32; 4]; 3] = [
    [0.47, 0.36, 0.24, 1.0],
    [0.52, 0.42, 0.30, 1.0],
    [0.43, 0.31, 0.21, 1.0],
];
/// Halls' sheet metal: light greys, beige, a dull green, a dull blue.
const SIDING: [[f32; 4]; 6] = [
    [0.55, 0.56, 0.56, 1.0],
    [0.66, 0.66, 0.63, 1.0],
    [0.40, 0.42, 0.43, 1.0],
    [0.55, 0.50, 0.40, 1.0],
    [0.26, 0.32, 0.25, 1.0],
    [0.27, 0.33, 0.40, 1.0],
];
/// A barn's gates; garages' and halls' doors.
const GATES: [[f32; 4]; 4] = [
    [0.17, 0.095, 0.05, 1.0],
    [0.24, 0.14, 0.075, 1.0],
    [0.13, 0.10, 0.08, 1.0],
    [0.10, 0.15, 0.09, 1.0],
];
const GARAGE_DOORS: [[f32; 4]; 5] = [
    [0.78, 0.78, 0.76, 1.0],
    [0.62, 0.62, 0.61, 1.0],
    [0.28, 0.17, 0.10, 1.0],
    [0.34, 0.35, 0.36, 1.0],
    [0.70, 0.66, 0.57, 1.0],
];
const ROLLER_DOORS: [[f32; 4]; 3] = [
    [0.44, 0.46, 0.47, 1.0],
    [0.30, 0.32, 0.34, 1.0],
    [0.62, 0.62, 0.60, 1.0],
];
/// Carports' posts and boards.
const TIMBER: [f32; 4] = [0.24, 0.15, 0.09, 1.0];
/// The roofs' colours by their tone (`RoofTone`), and a flat roof's felt and gravel.
const ROOFS: [[f32; 4]; 6] = [
    [0.46, 0.145, 0.065, 1.0],
    [0.33, 0.145, 0.095, 1.0],
    [0.175, 0.09, 0.06, 1.0],
    [0.21, 0.207, 0.2, 1.0],
    [0.082, 0.084, 0.092, 1.0],
    [0.42, 0.435, 0.44, 1.0],
];
/// What a roof the map tells no tone of has (as often as listed).
const TONES: [RoofTone; 7] = [
    RoofTone::Red,
    RoofTone::Red,
    RoofTone::Weathered,
    RoofTone::Weathered,
    RoofTone::Brown,
    RoofTone::Grey,
    RoofTone::Dark,
];
/// And a new home's.
const NEW_TONES: [RoofTone; 3] = [RoofTone::Dark, RoofTone::Dark, RoofTone::Grey];
const FLAT_ROOF: [f32; 4] = [0.33, 0.33, 0.335, 1.0];
/// A spire's slate and an onion dome's copper.
const SLATE: [f32; 4] = [0.20, 0.21, 0.24, 1.0];
const COPPER: [f32; 4] = [0.25, 0.48, 0.40, 1.0];
const BEAM: [f32; 4] = [0.18, 0.10, 0.06, 1.0];
const FRAME: [f32; 4] = [0.93, 0.93, 0.90, 1.0];
const SILL_STONE: [f32; 4] = [0.70, 0.67, 0.62, 1.0];
const GUTTER: [f32; 4] = [0.45, 0.45, 0.46, 1.0];
const CHIMNEY: [f32; 4] = [0.48, 0.24, 0.18, 1.0];
const DOORS: [[f32; 4]; 4] = [
    [0.28, 0.16, 0.08, 1.0],
    [0.40, 0.24, 0.12, 1.0],
    [0.18, 0.22, 0.20, 1.0],
    [0.50, 0.50, 0.50, 1.0],
];
const FLOWERS: [[f32; 4]; 3] = [
    [0.80, 0.10, 0.12, 1.0],
    [0.85, 0.40, 0.60, 1.0],
    [0.90, 0.75, 0.20, 1.0],
];
const BOX: [f32; 4] = [0.30, 0.18, 0.10, 1.0];
/// The boards along a roof's edges and the soffits: white, brown, grey.
const TRIM: [[f32; 4]; 4] = [
    [0.72, 0.71, 0.67, 1.0],
    [0.33, 0.21, 0.13, 1.0],
    [0.24, 0.16, 0.11, 1.0],
    [0.48, 0.48, 0.46, 1.0],
];

/// The OSM buildings, indexed by the chunk their outline starts in.
pub struct Buildings {
    by_chunk: Vec<Vec<usize>>,
    /// The footprints near each place (a shaped house's walls against another building
    /// get no details).
    neighbours: shaped::Neighbours,
}

/// Where a chunk's houses go: the glass (both levels; lit windows on their own), the
/// simple houses, the detailed ones (none on the simple setting), what casts the
/// detailed houses' shadows (`House::caster`, if wanted), and the solar panels on roofs
/// (both levels; the modules' frames go with the detailed houses).
pub struct HouseMeshes<'a> {
    pub glass: &'a mut FlatMesh,
    pub lit: &'a mut FlatMesh,
    pub simple: &'a mut HouseMesh,
    pub detailed: Option<&'a mut HouseMesh>,
    pub caster: Option<&'a mut HouseMesh>,
    pub panels: &'a mut FlatMesh,
}

impl Buildings {
    pub fn new(terrain: &Terrain) -> Self {
        let mut by_chunk = vec![Vec::new(); terrain.chunk_count()];
        for (i, building) in terrain.buildings.iter().enumerate() {
            by_chunk[terrain.chunk_at(building.outline[0])].push(i);
        }
        Self {
            by_chunk,
            neighbours: shaped::Neighbours::new(terrain),
        }
    }

    /// How many houses stand in a chunk.
    #[cfg(test)]
    pub fn houses_in(&self, index: usize) -> usize {
        self.by_chunk[index].len()
    }

    /// The buildings whose outlines may reach into chunk `index` (their places in
    /// `Terrain::buildings`): its own and those of the chunks round it.
    pub fn near<'a>(
        &'a self,
        terrain: &'a Terrain,
        index: usize,
    ) -> impl Iterator<Item = usize> + 'a {
        let (lo, hi) = terrain.chunk_bounds(index);
        (terrain.chunks_near((lo + hi) / 2.0, terrain.chunk_side()))
            .flat_map(|chunk| self.by_chunk[chunk].iter().copied())
    }

    /// The houses of one chunk.
    pub fn mesh(&self, terrain: &Terrain, index: usize, out: &mut HouseMeshes) {
        for &i in &self.by_chunk[index] {
            let building = &terrain.buildings[i];
            if let Some(s) = building.shape {
                // Drawn once, by the building whose looks it takes.
                let shape = &terrain.shapes[s as usize];
                if shape.building != i {
                    continue;
                }
                let house = shaped::Shaped::of(terrain, building, shape, &self.neighbours);
                house.glass(out.glass, out.lit);
                house.shell(out.simple, false);
                if let Some(detailed) = out.detailed.as_deref_mut() {
                    house.shell(detailed, true);
                    house.details(detailed);
                }
                if let Some(caster) = out.caster.as_deref_mut() {
                    house.shell(caster, false);
                    house.roof_details(caster);
                }
                if building.solar > 0.0 {
                    let south = crate::things::solar::south(terrain, house.centre());
                    let flat = house.flat_roof();
                    House::lay_panels(
                        building.solar,
                        house.sun_face(south),
                        flat.as_ref().map(|(f, top)| (f, *top)),
                        south,
                        out.panels,
                        out.detailed.as_deref_mut().map(|mesh| &mut **mesh),
                    );
                }
                continue;
            }
            let near = |p| self.neighbours.height(terrain, p);
            if let Some(house) = House::of(terrain, building, &near) {
                house.glass(out.glass, out.lit);
                house.shell(out.simple, false);
                if let Some(detailed) = out.detailed.as_deref_mut() {
                    house.shell(detailed, true);
                    house.details(detailed);
                }
                if let Some(caster) = out.caster.as_deref_mut() {
                    house.shell(caster, false);
                    house.roof_details(caster);
                }
                if building.solar > 0.0 {
                    let south = crate::things::solar::south(terrain, house.shell.footprint.center);
                    let lines = out.detailed.as_deref_mut().map(|mesh| &mut **mesh);
                    house.solar(south, out.panels, lines);
                }
            }
        }
    }
}

/// The rectangle a house is built on: aligned with the outline's longest edge, with `axis`
/// along its length.
pub struct Footprint {
    pub center: Vec2,
    pub axis: Vec2,
    pub length: f32,
    pub width: f32,
}

impl Footprint {
    /// The fitted rectangle, or `None` for outlines too small to become a house.
    pub fn fit(outline: &[Vec2]) -> Option<Self> {
        let longest = (0..outline.len())
            .map(|i| outline[(i + 1) % outline.len()] - outline[i])
            .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .unwrap_or(Vec2::X);
        let mut axis = longest.normalize_or(Vec2::X);
        let extent = |dir: Vec2| {
            let dots = outline.iter().map(|p| p.dot(dir));
            let (lo, hi) = dots.fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)));
            (lo, hi)
        };
        let ((a0, a1), (p0, p1)) = (extent(axis), extent(axis.perp()));
        let (mut length, mut width) = (a1 - a0, p1 - p0);
        let center = axis * (a0 + a1) / 2.0 + axis.perp() * (p0 + p1) / 2.0;
        if width > length {
            (length, width, axis) = (width, length, axis.perp());
        }
        (length * width >= 6.0).then_some(Self {
            center,
            axis,
            length,
            width,
        })
    }

    pub fn area(&self) -> f32 {
        self.length * self.width
    }

    /// The same rectangle with its `axis` as near `way` as its sides go.
    fn turned(mut self, way: Vec2) -> Self {
        for _ in 0..3 {
            if self.axis.dot(way) >= self.axis.perp().dot(way).abs() {
                break;
            }
            self.axis = self.axis.perp();
            (self.length, self.width) = (self.width, self.length);
        }
        self
    }

    /// The four corners, going round.
    pub fn corners(&self) -> [Vec2; 4] {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, p)| {
            self.center
                + self.axis * a * self.length / 2.0
                + self.axis.perp() * p * self.width / 2.0
        })
    }
}

/// A house's walls: the footprint, from the bottom to the top of the walls (y).
pub struct Shell {
    pub footprint: Footprint,
    pub bottom: f32,
    pub top: f32,
    /// The ground floor's level (y), and a storey's height.
    pub floor: f32,
    pub storey: f32,
    pub kind: BuildingKind,
    pub roof: RoofShape,
    /// Rise of the ridge over the half width (tan of the pitch).
    pub pitch: f32,
    /// How far up the roof the gable walls reach at the axis' far end and its near one (1:
    /// to the ridge, 0: the roof hipped from the eaves up).
    pub knees: [f32; 2],
}

impl Shell {
    /// The walls built on a building's outline, or `None` for outlines too small to
    /// become a house.
    pub fn of(terrain: &Terrain, building: &Building) -> Option<Self> {
        let footprint = Footprint::fit(&building.outline)?;
        let area = footprint.area();
        let kind = building.kind;
        let storeys = match kind {
            _ if building.levels > 0.0 => building.levels,
            BuildingKind::Garage | BuildingKind::Shed => 0.9,
            // Barns are tall, a church's nave taller: in storeys' height.
            BuildingKind::Barn => 2.0 + roll(building, 1),
            BuildingKind::Church => 3.0 + roll(building, 1),
            BuildingKind::TransformerTower => 2.9 + 0.6 * roll(building, 1),
            BuildingKind::Station => 0.95,
            BuildingKind::Hall => 1.6 + 0.4 * roll(building, 1),
            BuildingKind::Carport => 0.85,
            BuildingKind::FireStation => 1.7,
            BuildingKind::Plain if area > 400.0 => 3.0,
            BuildingKind::Plain => 2.0,
            // Town blocks (pieces of split outlines) have three.
            BuildingKind::House if building.flat && area > 120.0 => 3.0,
            BuildingKind::House if area > 60.0 => 2.0,
            BuildingKind::House => 1.0,
        };
        let grounds = footprint.corners().map(|c| terrain.sample(c.x, c.y).0);
        // Sink into the lowest corner; full wall height above the highest one.
        let bottom = grounds.iter().copied().fold(f32::MAX, f32::min) - 0.3;
        let highest = grounds.iter().copied().fold(f32::MIN, f32::max);
        if let Some(survey) = &building.survey {
            let grounds = (bottom, highest);
            return Some(Self::told(terrain, building, survey, footprint, grounds));
        }
        let top = highest + storeys * STOREY + 0.3;
        let r = roll(building, 2);
        let age = building.age;
        let squarish = footprint.length < footprint.width * 1.4;
        let roof = match building.roof {
            // A split outline's pieces stay flat whatever the whole is tagged.
            _ if building.flat => RoofShape::Flat,
            Some(shape) => shape,
            None => match kind {
                BuildingKind::Garage | BuildingKind::Carport => RoofShape::Flat,
                BuildingKind::Hall => RoofShape::Gabled,
                BuildingKind::TransformerTower if r < 0.6 => RoofShape::Pyramidal,
                BuildingKind::TransformerTower => RoofShape::Hipped,
                BuildingKind::Station if r < 0.6 => RoofShape::Flat,
                BuildingKind::Station => RoofShape::Gabled,
                BuildingKind::Shed if area < 12.0 || r < 0.5 => RoofShape::Flat,
                BuildingKind::Shed => RoofShape::Gabled,
                BuildingKind::FireStation => RoofShape::Gabled,
                BuildingKind::Plain if r < 0.7 => RoofShape::Flat,
                BuildingKind::Plain => RoofShape::Hipped,
                BuildingKind::Church => RoofShape::Gabled,
                BuildingKind::Barn if r < 0.2 => RoofShape::HalfHipped,
                BuildingKind::Barn => RoofShape::Gabled,
                BuildingKind::House if area < SHED_AREA => RoofShape::Flat,
                // (Homes' roofs in the shares the survey has them at that age.)
                BuildingKind::House if let Some(age) = age => {
                    let (hipped, half_hipped) = match age {
                        Age::Old | Age::Timbered => (0.03, 0.09),
                        Age::Postwar => (0.07, 0.02),
                        Age::Eighties => (0.03, 0.08),
                        Age::Recent => (0.25, 0.0),
                        Age::Block => (0.05, 0.05),
                    };
                    match r {
                        r if r < hipped => RoofShape::Hipped,
                        r if r < hipped + half_hipped => RoofShape::HalfHipped,
                        _ => RoofShape::Gabled,
                    }
                }
                BuildingKind::House if area > 180.0 && r < 0.08 => RoofShape::Mansard,
                BuildingKind::House if squarish && r < 0.65 => RoofShape::Hipped,
                BuildingKind::House if roll(building, 3) < 0.15 => RoofShape::HalfHipped,
                BuildingKind::House => RoofShape::Gabled,
            },
        };
        let degrees = match kind {
            BuildingKind::Church => 52.0 + 4.0 * roll(building, 4),
            BuildingKind::Barn => 40.0 + 10.0 * roll(building, 4),
            BuildingKind::Hall => 12.0 + 6.0 * roll(building, 4),
            BuildingKind::Shed
            | BuildingKind::Plain
            | BuildingKind::FireStation
            | BuildingKind::Station => 25.0 + 10.0 * roll(building, 4),
            _ => match age {
                Some(Age::Old | Age::Timbered) => 45.0 + 7.0 * roll(building, 4),
                Some(Age::Postwar) => 28.0 + 8.0 * roll(building, 4),
                Some(Age::Eighties) => 38.0 + 7.0 * roll(building, 4),
                Some(Age::Recent) if roof == RoofShape::Hipped => 24.0,
                Some(Age::Recent) => 35.0 + 8.0 * roll(building, 4),
                Some(Age::Block) => 25.0,
                None => 35.0 + 15.0 * roll(building, 4),
            },
        };
        let pitch = match roof {
            RoofShape::Skillion => 0.25,
            _ => maths::tan(degrees * PI / 180.0),
        };
        let knees = match roof {
            RoofShape::HalfHipped => [0.6; 2],
            RoofShape::Hipped | RoofShape::Pyramidal => [0.0; 2],
            _ => [1.0; 2],
        };
        Some(Self {
            footprint,
            bottom,
            top,
            floor: top - 0.3 - storeys * STOREY,
            storey: STOREY,
            kind,
            roof,
            pitch,
            knees,
        })
    }

    /// The walls with the roof the survey tells: its eaves over the mean ground, as the
    /// survey's shapes stand; as many storeys (tagged, else of about `STOREY`) as fit under
    /// them, the lowest over the highest corner's ground (as the guessed walls'; else a slope
    /// buries its windows) as far as that leaves each `LOW_STOREY`. `grounds`: the walls'
    /// feet and the highest corner's ground (y).
    fn told(
        terrain: &Terrain,
        building: &Building,
        survey: &SurveyRoof,
        footprint: Footprint,
        (bottom, highest): (f32, f32),
    ) -> Self {
        const LOW_STOREY: f32 = 2.4;
        let ground = |p: &Vec2| terrain.sample(p.x, p.y).0;
        let mean = building.outline.iter().map(ground).sum::<f32>() / building.outline.len() as f32;
        let height = (survey.eave - 0.3).max(STOREY);
        let storeys = if building.levels > 0.0 {
            building.levels.round().max(1.0)
        } else {
            (height / STOREY).round().max(1.0)
        };
        // (A skillion is high towards its `axis.perp()`, against the way it falls.)
        let (footprint, run) = match survey.shape {
            RoofShape::Skillion => {
                let footprint = footprint.turned(survey.way.perp());
                let run = footprint.width;
                (footprint, run)
            }
            _ => {
                let footprint = footprint.turned(survey.way);
                let run = footprint.width / 2.0;
                (footprint, run)
            }
        };
        let floor = highest.min(mean + height - storeys * LOW_STOREY).max(mean);
        Self {
            footprint,
            bottom,
            top: (mean + survey.eave).max(bottom + 1.0),
            floor,
            storey: ((mean + height - floor) / storeys).clamp(2.0, 4.0),
            kind: building.kind,
            roof: survey.shape,
            // (No steeper than about 63°, on a box much narrower than the house.)
            pitch: (survey.rise / run).min(2.0),
            knees: survey.knees,
        }
    }

    /// Where the ridge ends towards the axis' far end and its near one (along the axis from
    /// the middle): each hip reaches in as far as its knee is wide, less where the two would
    /// meet (they share what there is).
    fn ridge(&self) -> [f32; 2] {
        let half = self.footprint.length / 2.0;
        ridge(
            half,
            self.knees.map(|f| self.footprint.width / 2.0 * (1.0 - f)),
        )
    }

    /// Height of the roof's top above the walls (none on a flat roof).
    pub fn roof_rise(&self) -> f32 {
        let half = self.footprint.width / 2.0;
        match self.roof {
            RoofShape::Flat => 0.0,
            RoofShape::Skillion => self.footprint.width * self.pitch,
            RoofShape::Mansard => half * 0.3 * 2.5 + (half * 0.7) * 0.35,
            _ => half * self.pitch,
        }
    }
}

impl Shell {
    /// A wall side's start, direction along it, and outward normal (in the xz plane).
    fn side(&self, k: usize) -> (Vec2, Vec2, Vec2) {
        let corners = self.footprint.corners();
        let (c0, c1) = (corners[k], corners[(k + 1) % 4]);
        let along = (c1 - c0).normalize_or_zero();
        let out = ((c0 + c1) / 2.0 - self.footprint.center).normalize_or_zero();
        (c0, along, out)
    }

    /// The roof's faces (each one's points round) and the walls it needs over the four
    /// sides' tops, each with its side.
    #[allow(clippy::type_complexity)]
    fn roof_faces(&self) -> (Vec<Vec<Vec3>>, Vec<(usize, Vec<Vec3>)>) {
        let shell = self;
        let f = &shell.footprint;
        let half_w = f.width / 2.0;
        let half_l = f.length / 2.0;
        // A point in the house's frame: `a` along its length, `p` across, `y` up from the
        // top of the walls.
        let pt =
            |a: f32, p: f32, y: f32| at(f.center + f.axis * a + f.axis.perp() * p, shell.top + y);
        let ring =
            |a: f32, p: f32, y: f32| [pt(-a, -p, y), pt(a, -p, y), pt(a, p, y), pt(-a, p, y)];
        let mut faces = Vec::new();
        let mut gables = Vec::new();
        let rise = half_w * shell.pitch;
        match shell.roof {
            RoofShape::Flat => faces.push(ring(half_l, half_w, 0.0).to_vec()),
            RoofShape::Skillion => {
                let rise = shell.roof_rise();
                faces.push(vec![
                    pt(-half_l, -half_w, 0.0),
                    pt(half_l, -half_w, 0.0),
                    pt(half_l, half_w, rise),
                    pt(-half_l, half_w, rise),
                ]);
                // The high side's wall and the two wedges.
                gables.push((
                    2,
                    vec![
                        pt(-half_l, half_w, 0.0),
                        pt(half_l, half_w, 0.0),
                        pt(half_l, half_w, rise),
                        pt(-half_l, half_w, rise),
                    ],
                ));
                for (k, a) in [(1, half_l), (3, -half_l)] {
                    gables.push((
                        k,
                        vec![pt(a, -half_w, 0.0), pt(a, half_w, 0.0), pt(a, half_w, rise)],
                    ));
                }
            }
            RoofShape::Mansard => {
                // A steep lower roof round all four sides, a low hipped one on top.
                let (inset, lower) = (half_w * 0.3, half_w * 0.3 * 2.5);
                let base = ring(half_l, half_w, 0.0);
                let upper = ring(half_l - inset, half_w - inset, lower);
                for k in 0..4 {
                    let j = (k + 1) % 4;
                    faces.push(vec![base[k], base[j], upper[j], upper[k]]);
                }
                let w = half_w - inset;
                hip(
                    &mut faces,
                    &mut gables,
                    &pt,
                    half_l - inset,
                    w,
                    lower,
                    w * 0.35,
                    [0.0; 2],
                );
            }
            RoofShape::Gabled
            | RoofShape::HalfHipped
            | RoofShape::Hipped
            | RoofShape::Pyramidal => {
                let knees = shell.knees;
                hip(
                    &mut faces,
                    &mut gables,
                    &pt,
                    half_l,
                    half_w,
                    0.0,
                    rise,
                    knees,
                );
            }
        }
        (faces, gables)
    }
}

/// A building on its outline's fitted box.
struct House<'a> {
    building: &'a Building,
    shell: Shell,
    /// The four sides (0 to 3, `Footprint::corners` k to k + 1), each with the gable over
    /// it, and what's on them.
    facades: Facades<'a>,
    /// The ground at each corner (y).
    grounds: [f32; 4],
    /// Whether another building stands against each side.
    close: [bool; 4],
    /// The roof's faces as drawn (over the walls' edges), and their normals.
    faces: Vec<(Eaves, Vec3)>,
    /// The walls over the four sides' tops (gables): each one's side and points.
    gables: Vec<(usize, Vec<Vec3>)>,
}

impl<'a> House<'a> {
    /// The house on a building's outline; `near` says where other buildings stand and how
    /// high their roofs are there.
    fn of(
        terrain: &Terrain,
        building: &'a Building,
        near: &dyn Fn(Vec2) -> Option<f32>,
    ) -> Option<Self> {
        let shell = Shell::of(terrain, building)?;
        let premises = building.premises.and_then(Premises::looks);
        let kind = premises.map(|p| p.kind);
        let drawn = premises.map_or(building.kind, |p| p.drawn_as(building.kind));
        let look = Look::of(building, drawn, kind, building.tone, 0);
        let corners = shell.footprint.corners();
        let sides: [(Vec2, Vec2, Vec2); 4] = std::array::from_fn(|k| shell.side(k));
        let close = std::array::from_fn(|k| {
            let (c0, along, out) = sides[k];
            let length = corners[k].distance(corners[(k + 1) % 4]);
            near(c0 + along * length / 2.0 + out * 0.45).is_some()
        });
        let (faces, gables) = shell.roof_faces();
        let f = &shell.footprint;
        let built = |p: Vec2| {
            let d = p - f.center;
            let own =
                d.dot(f.axis).abs() < f.length / 2.0 && d.dot(f.axis.perp()).abs() < f.width / 2.0;
            if own { Some(f32::INFINITY) } else { near(p) }
        };
        let faces = (faces.iter())
            .map(|points| {
                let normal = shaped::newell(points).normalize_or_zero();
                let normal = if normal.y < 0.0 { -normal } else { normal };
                let eaves = Eaves::of(points, normal, look.style.reach, &built);
                (eaves, normal)
            })
            .collect();
        // The sides with their gables, but those against another building.
        let open = shell.kind == BuildingKind::Carport;
        let walls = (0..4)
            .filter(|&k| !close[k] && !open)
            .map(|k| {
                let (start, along, out) = sides[k];
                let length = start.distance(corners[(k + 1) % 4]);
                let (low, top) = (shell.bottom, shell.top);
                let mut poly = vec![Vec2::new(0.0, low), Vec2::new(length, low)];
                poly.push(Vec2::new(length, top));
                let mut over: Vec<Vec2> = (gables.iter().filter(|g| g.0 == k))
                    .flat_map(|g| &g.1)
                    .map(|p| Vec2::new((p.xz() - start).dot(along), p.y))
                    .filter(|p| p.y > top + 0.01)
                    .collect();
                over.sort_by(|a, b| b.x.total_cmp(&a.x));
                poly.extend(over);
                poly.push(Vec2::new(0.0, top));
                Wall {
                    part: 0,
                    start,
                    along,
                    out,
                    length,
                    poly,
                    footed: true,
                }
            })
            .collect();
        // A barn's gate, a garage's, a hall's or a fire station's doors are on the side facing the road.
        let gated = matches!(
            shell.kind,
            BuildingKind::Barn
                | BuildingKind::Garage
                | BuildingKind::Hall
                | BuildingKind::FireStation
        );
        let way = building.front.filter(|_| gated).and_then(|dir| {
            let out = |k: usize| sides[k].2.dot(dir);
            let k = (0..4).max_by(|&a, &b| out(a).total_cmp(&out(b)))?;
            Some(sides[k].2)
        });
        let part = Part {
            look,
            kind: drawn,
            floor: shell.floor + 0.1,
            storey: shell.storey,
            low: shell.bottom,
            eave: shell.top,
            area: shell.footprint.area(),
            // (A shop's or workshop's: where the map says.)
            way: premises.map_or(way, |p| p.door),
            premises,
            street: building.premises.and_then(|p| p.street(building)),
        };
        let site = Site {
            terrain,
            built: &|p| near(p).is_some(),
        };
        let facades = Facades::new(building, vec![part], walls, &site);
        Some(Self {
            building,
            grounds: corners.map(|c| terrain.sample(c.x, c.y).0),
            shell,
            facades,
            close,
            faces,
            gables,
        })
    }

    fn look(&self) -> &Look {
        &self.facades.parts[0].look
    }

    fn corners(&self) -> [Vec2; 4] {
        self.shell.footprint.corners()
    }

    /// The glass of every window, some lit at night.
    fn glass(&self, glass: &mut FlatMesh, lit: &mut FlatMesh) {
        self.facades.glass(glass, lit);
    }

    /// Walls, roof and the kinds' shapes: the simple level, or (`detailed`) the base of the
    /// detailed one.
    fn shell(&self, mesh: &mut HouseMesh, detailed: bool) {
        let shell = &self.shell;
        let corners = self.corners();
        let (bottom, top) = (shell.bottom, shell.top);
        let open = shell.kind == BuildingKind::Carport;
        if open {
            let ring: Vec<Vec2> = corners.to_vec();
            let posts = posts(&[ring], |_, p| !self.close_at(p));
            carport(
                mesh,
                &posts.iter().map(|&p| (p, bottom, top)).collect::<Vec<_>>(),
                self.faces.iter().map(|(f, _)| {
                    let fan = (1..f.points.len() - 1).map(|i| [0, i, i + 1]).collect();
                    (f.points.as_slice(), fan)
                }),
            );
        }
        for k in (0..4).filter(|_| !open) {
            let (c0, c1) = (corners[k], corners[(k + 1) % 4]);
            let q = [at(c0, bottom), at(c1, bottom), at(c1, top), at(c0, top)];
            self.wall_face(mesh, k, &q, detailed);
        }
        for (k, points) in &self.gables {
            self.wall_face(mesh, *k, points, detailed);
        }
        for (face, normal) in &self.faces {
            let (color, skin) = self.look().cover(normal.y);
            for i in 1..face.points.len() - 1 {
                let tri = [0, i, i + 1];
                mesh.surface(
                    tri.map(|i| face.points[i]),
                    tri.map(|i| face.places[i]),
                    color,
                    skin,
                    *normal,
                );
            }
        }
        if shell.kind == BuildingKind::Church {
            self.tower(mesh, detailed);
        }
        if self.pitched_house() {
            self.dormers(mesh);
        }
        self.facades.shell(mesh, detailed);
    }

    /// Whether a point of the outline is on a side another building stands against.
    fn close_at(&self, p: Vec2) -> bool {
        (0..4).any(|k| {
            let (c0, _, out) = self.shell.side(k);
            self.close[k] && (p - c0).dot(out).abs() < 0.3
        })
    }

    /// A wall's face on side `k` (convex, its points round).
    fn wall_face(&self, mesh: &mut HouseMesh, k: usize, points: &[Vec3], detailed: bool) {
        let (c0, along, out) = self.shell.side(k);
        let length = c0.distance(self.corners()[(k + 1) % 4]).max(1e-3);
        let floor = self.shell.floor + 0.3;
        let places: Vec<Vec4> = (points.iter())
            .map(|&p| {
                let t = (p.xz() - c0).dot(along) / length;
                let ground = self.grounds[k].lerp(self.grounds[(k + 1) % 4], t);
                place_wall(p.y, floor, ground, self.under(k, p))
            })
            .collect();
        for i in 1..points.len() - 1 {
            let tri = [0, i, i + 1];
            self.facades.parts[0].wall(
                mesh,
                tri.map(|i| points[i]),
                tri.map(|i| places[i]),
                out.extend(0.0).xzy(),
                detailed,
            );
        }
    }

    /// How far a point of side `k`'s wall is under the roof's edges over it (`FAR` where
    /// none hangs over).
    fn under(&self, k: usize, p: Vec3) -> [f32; 2] {
        let shell = &self.shell;
        let f = &shell.footprint;
        let across = (p.xz() - f.center).dot(f.axis.perp());
        let (half, y) = (f.width / 2.0, p.y - shell.top);
        // To a slope rising from the walls' top `s` along `across`.
        let slope =
            |s: f32| ((half + s) * shell.pitch - y) / (shell.pitch * shell.pitch + 1.0).sqrt();
        // (Side 1 is at the axis' far end, 3 at its near one.)
        let gable = k % 2 == 1 && shell.knees[k / 2] > 0.0;
        match shell.roof {
            _ if self.close[k] => [FAR; 2],
            RoofShape::Flat => [FAR; 2],
            RoofShape::Gabled | RoofShape::HalfHipped if gable => [slope(across), slope(-across)],
            RoofShape::Skillion if gable => [slope(across); 2],
            RoofShape::Skillion if k == 2 => [shell.roof_rise() - y; 2],
            _ => [-y; 2],
        }
    }

    /// A church's tower at one end of the nave, with a spire or an onion dome; `detail`
    /// adds louvres and a clock.
    fn tower(&self, mesh: &mut FlatMesh, detail: bool) {
        let shell = &self.shell;
        let f = &shell.footprint;
        let b = self.building;
        let side = (f.width * 0.55).clamp(3.0, 7.0).min(f.length * 0.4);
        let end = if roll(b, 9) < 0.5 { -1.0 } else { 1.0 };
        let c = f.center + f.axis * end * (f.length / 2.0 - side / 2.0);
        let height =
            (shell.top - shell.bottom + shell.roof_rise() + 6.0).max(18.0 + 8.0 * roll(b, 10));
        let top = shell.bottom + height;
        let corner = |k: usize, y: f32| {
            let (a, p) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][k % 4];
            at(
                c + f.axis * a * side / 2.0 + f.axis.perp() * p * side / 2.0,
                y,
            )
        };
        let middle = at(c, (shell.bottom + top) / 2.0);
        let tower_wall = shade(self.look().wall, 0.97);
        for k in 0..4 {
            let q = [
                corner(k, shell.bottom),
                corner(k + 1, shell.bottom),
                corner(k + 1, top),
                corner(k, top),
            ];
            quad(mesh, q, tower_wall, centroid(&q) - middle);
            if detail {
                // Louvred openings near the top and a clock face below them.
                let (a, bq) = (corner(k, top), corner(k + 1, top));
                let out = (centroid(&q) - middle).with_y(0.0).normalize_or_zero();
                let mid = (a + bq) / 2.0 + out * PROUD;
                let along = (bq - a).normalize_or_zero();
                let (w, h) = (side * 0.22, 2.2);
                quad(
                    mesh,
                    [
                        mid - along * w + Vec3::Y * -3.2,
                        mid + along * w + Vec3::Y * -3.2,
                        mid + along * w + Vec3::Y * (-3.2 + h),
                        mid - along * w + Vec3::Y * (-3.2 + h),
                    ],
                    GLASS,
                    out,
                );
                let clock = mid + Vec3::Y * -5.0;
                disc(mesh, clock, along, 0.7, 8, FRAME, out);
            }
        }
        // Spire or onion dome on top.
        let apex = top + side * (2.0 + roll(b, 11));
        if roll(b, 12) < 0.3 {
            let rings = [
                (0.55, 0.0),
                (0.72, 0.18),
                (0.6, 0.4),
                (0.3, 0.6),
                (0.08, 0.8),
                (0.05, 1.0),
            ];
            let sides = if detail { 10 } else { 6 };
            let ring = |r: f32, y: f32, k: usize| {
                let t = k as f32 / sides as f32 * std::f32::consts::TAU;
                at(
                    c + (f.axis * maths::cos(t) + f.axis.perp() * maths::sin(t)) * r * side,
                    top + y * (apex - top) * 0.6,
                )
            };
            let axis_mid = at(c, top);
            for w in rings.windows(2) {
                for k in 0..sides {
                    let q = [
                        ring(w[0].0, w[0].1, k),
                        ring(w[0].0, w[0].1, k + 1),
                        ring(w[1].0, w[1].1, k + 1),
                        ring(w[1].0, w[1].1, k),
                    ];
                    quad(mesh, q, COPPER, centroid(&q) - axis_mid);
                }
            }
            let tip = at(c, top + (apex - top) * 0.6);
            let spike = at(c, apex - (apex - top) * 0.25);
            for k in 0..4 {
                let t = k as f32 / 4.0 * std::f32::consts::TAU;
                let off = (f.axis * maths::cos(t) + f.axis.perp() * maths::sin(t)) * 0.05;
                mesh.facing(
                    [
                        tip + off.extend(0.0).xzy(),
                        spike,
                        tip - off.extend(0.0).xzy(),
                    ],
                    COPPER,
                    off.extend(0.0).xzy(),
                );
            }
        } else {
            let peak = at(c, apex);
            for k in 0..4 {
                let (a, bq) = (corner(k, top), corner(k + 1, top));
                mesh.facing([a, bq, peak], SLATE, (a + bq) / 2.0 - at(c, top));
            }
        }
    }

    /// The roof face the solar panels lie on, facing `south` best: a long side of a
    /// pitched roof (a mansard's upper roof), a skillion's one slope; `None` for a flat
    /// roof.
    fn sun_face(&self, south: Vec2) -> Option<RoofFace> {
        let shell = &self.shell;
        let f = &shell.footprint;
        let (half_l, half_w) = (f.length / 2.0, f.width / 2.0);
        let s = if f.axis.perp().dot(south) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let (out, eave, top, y0, rise, hip) = match shell.roof {
            RoofShape::Flat => return None,
            // (High along +perp: its slope faces −perp.)
            RoofShape::Skillion => (-1.0, -half_w, half_w, 0.0, shell.roof_rise(), 0.0),
            RoofShape::Mansard => {
                let (inset, lower) = (half_w * 0.3, half_w * 0.3 * 2.5);
                let w = half_w - inset;
                (s, s * w, 0.0, lower, w * 0.35, w)
            }
            // (The hips take this much of the length at the top, none at the eave: a
            // half-hipped roof's from its knee up, taken over the whole slope.)
            RoofShape::Gabled
            | RoofShape::HalfHipped
            | RoofShape::Hipped
            | RoofShape::Pyramidal => {
                let hip = half_w * (1.0 - shell.knees[0].min(shell.knees[1]));
                (s, s * half_w, 0.0, 0.0, half_w * shell.pitch, hip)
            }
        };
        let half_l = match shell.roof {
            RoofShape::Mansard => half_l - half_w * 0.3,
            _ => half_l,
        };
        Some(RoofFace {
            centre: f.center,
            axis: f.axis,
            across: f.axis.perp(),
            out,
            eave,
            top,
            y0: shell.top + y0,
            rise,
            half_l,
            hip,
        })
    }

    /// The solar panels on the roof (`Building::solar` of its face towards `south`), a
    /// little over it: modules in a block on a pitched face, rows tilted south on a flat
    /// roof. `detailed` takes the modules' frames.
    fn solar(&self, south: Vec2, panels: &mut FlatMesh, detailed: Option<&mut FlatMesh>) {
        Self::lay_panels(
            self.building.solar,
            self.sun_face(south),
            Some((&self.shell.footprint, self.shell.top)),
            south,
            panels,
            detailed,
        );
    }

    /// Solar panels covering `share` of a pitched roof's `face` (from its eave up), or in
    /// rows tilted south on a `flat` roof (its rectangle and level).
    pub(super) fn lay_panels(
        share: f32,
        face: Option<RoofFace>,
        flat: Option<(&Footprint, f32)>,
        south: Vec2,
        panels: &mut FlatMesh,
        detailed: Option<&mut FlatMesh>,
    ) {
        use crate::things::solar::{CELLS, FRAME, RIM, RIMS, THICK};
        const MODULE: Vec2 = Vec2::new(1.13, 1.72);
        const LIFT: f32 = 0.12;
        let mut lines = detailed;
        // One block of `n` × `m` modules: its corners (a, t) to (a, t) on `face`.
        let mut block = |corners: [Vec3; 4], up: Vec3, n: usize, m: usize| {
            let under = corners.map(|p| p - up * THICK);
            panels.facing([corners[0], corners[1], corners[2]], CELLS, up);
            panels.facing([corners[0], corners[2], corners[3]], CELLS, up);
            let middle = (corners[0] + corners[2]) / 2.0 - up * THICK / 2.0;
            for k in 0..4 {
                let (a, b) = (k, (k + 1) % 4);
                let q = [corners[a], corners[b], under[b], under[a]];
                let out = (q[0] + q[1]) / 2.0 - middle;
                panels.facing([q[0], q[1], q[2]], FRAME, out);
                panels.facing([q[0], q[2], q[3]], FRAME, out);
            }
            if let Some(lines) = lines.as_deref_mut() {
                let lift = up * 0.006;
                let (along, upward) = (corners[1] - corners[0], corners[3] - corners[0]);
                for k in 1..n {
                    let c = corners[0] + along * k as f32 / n as f32 + lift;
                    let w = along.normalize() * RIM;
                    let q = [c - w, c + w, c + w + upward, c - w + upward];
                    lines.facing([q[0], q[1], q[2]], RIMS, up);
                    lines.facing([q[0], q[2], q[3]], RIMS, up);
                }
                for k in 1..m {
                    let c = corners[0] + upward * k as f32 / m as f32 + lift;
                    let w = upward.normalize() * RIM;
                    let q = [c - w, c - w + along, c + w + along, c + w];
                    lines.facing([q[0], q[1], q[2]], RIMS, up);
                    lines.facing([q[0], q[2], q[3]], RIMS, up);
                }
            }
        };
        let Some(face) = face else {
            // A flat roof: rows of landscape modules tilted south across it.
            let Some((f, roof_top)) = flat else {
                return;
            };
            let tilt = 12f32.to_radians();
            let (depth, rise) = (MODULE.x * maths::cos(tilt), MODULE.x * maths::sin(tilt));
            let pitch = depth + 2.5 * rise + 0.3;
            let east = Vec2::new(-south.y, south.x);
            // The roof less a margin, in (east, south) terms.
            let corners = f.corners();
            let span = |dir: Vec2| {
                let d = corners.map(|c| (c - f.center).dot(dir));
                (d.iter().copied().fold(f32::MAX, f32::min) + 0.8)
                    ..(d.iter().copied().fold(f32::MIN, f32::max) - 0.8)
            };
            let (u, v) = (span(east), span(south));
            let inside = |p: Vec2| {
                let d = p - f.center;
                d.dot(f.axis).abs() < f.length / 2.0 - 0.8
                    && d.dot(f.axis.perp()).abs() < f.width / 2.0 - 0.8
            };
            let rows = ((v.end - v.start - depth) / pitch).floor().max(-1.0) as i32 + 1;
            let used = (rows as f32 * share).ceil() as i32;
            let top = roof_top + LIFT;
            for r in 0..used.min(rows) {
                // From the south edge northwards; each row's modules where both its ends
                // lie on the roof.
                let front = v.end - r as f32 * pitch;
                let n = ((u.end - u.start) / MODULE.y).floor() as usize;
                let (mut first, mut count) = (None, 0);
                for k in 0..=n {
                    let a = u.start + (k as f32 + 0.5) * MODULE.y;
                    let ok = k < n
                        && [front, front - depth].iter().all(|&w| {
                            inside(f.center + east * (a - 0.5 * MODULE.y) + south * w)
                                && inside(f.center + east * (a + 0.5 * MODULE.y) + south * w)
                        });
                    if ok {
                        first.get_or_insert(k);
                        count += 1;
                    } else if let Some(k0) = first.take() {
                        let a0 = u.start + k0 as f32 * MODULE.y;
                        let a1 = a0 + count as f32 * MODULE.y;
                        let p = |a: f32, w: f32, y: f32| {
                            let q = f.center + east * a + south * w;
                            Vec3::new(q.x, top + y, q.y)
                        };
                        let up = Vec3::new(south.x * rise, depth, south.y * rise).normalize();
                        block(
                            [
                                p(a0, front, 0.0),
                                p(a1, front, 0.0),
                                p(a1, front - depth, rise),
                                p(a0, front - depth, rise),
                            ],
                            up,
                            count,
                            1,
                        );
                        count = 0;
                    }
                }
            }
            return;
        };
        // A block on the face: from `T0` up, as many modules up as fit to `T1`, along as
        // many as the share asks (centred).
        const T0: f32 = 0.12;
        const T1: f32 = 0.88;
        let slope = Vec2::new(face.eave - face.top, face.rise).length();
        let m = ((T1 - T0) * slope / MODULE.y).floor() as usize;
        if m == 0 {
            return;
        }
        let t1 = T0 + m as f32 * MODULE.y / slope;
        let room = face.half_l - face.hip * t1 - 0.4;
        let wanted = share * face.half_l / (T1 - T0);
        let n = ((2.0 * wanted.min(room)) / MODULE.x).floor() as usize;
        if n == 0 {
            return;
        }
        let a = n as f32 * MODULE.x / 2.0;
        let up = face.normal();
        let corners = [
            face.at(-a, T0) + up * LIFT,
            face.at(a, T0) + up * LIFT,
            face.at(a, t1) + up * LIFT,
            face.at(-a, t1) + up * LIFT,
        ];
        block(corners, up, n, m);
    }

    /// What the detailed level adds.
    fn details(&self, mesh: &mut HouseMesh) {
        self.facades.details(mesh);
        let trim = self.look().trim(roll(self.building, 25));
        for (face, normal) in &self.faces {
            face.edges(mesh, *normal, trim);
            if self.pitched_house() {
                gutters(mesh, face);
            }
        }
        self.roof_details(mesh);
    }

    /// Whether the roof is pitched on a house or a plain building: those have gutters, a
    /// chimney and dormers.
    fn pitched_house(&self) -> bool {
        let pitched = !matches!(self.shell.roof, RoofShape::Flat | RoofShape::Skillion);
        pitched && self.look().lived_in()
    }

    /// The chimney: with the shell, what casts a detailed house's shadow (the frames,
    /// sills, beams and the rest are too small to; see "Shadows" in the `visuals` skill).
    fn roof_details(&self, mesh: &mut HouseMesh) {
        if !self.pitched_house() {
            return;
        }
        if let Some(colour) = self.look().style.chimney {
            self.chimney(mesh, colour);
        }
    }

    /// A chimney through the roof, off the ridge (never out on a hip, where it would stand
    /// tall over it).
    fn chimney(&self, mesh: &mut FlatMesh, colour: [f32; 4]) {
        let f = &self.shell.footprint;
        let b = self.building;
        let [far, near] = self.shell.ridge();
        let a = ((roll(b, 20) - 0.5) * f.length * 0.6).clamp(near, far.max(near));
        let p = f.width * 0.15 * if roll(b, 21) < 0.5 { -1.0 } else { 1.0 };
        let c = f.center + f.axis * a + f.axis.perp() * p;
        let rise = self.shell.roof_rise();
        let y0 = self.shell.top + rise * 0.4;
        let y1 = self.shell.top + rise + 0.8;
        cuboid(mesh, c, f.axis, Vec2::splat(0.25), y0, y1, colour);
    }

    /// Dormers on one long side of the roof (none beside solar panels).
    fn dormers(&self, mesh: &mut HouseMesh) {
        let Some(shape) = self.look().style.dormers else {
            return;
        };
        let gabled = matches!(self.shell.roof, RoofShape::Gabled | RoofShape::Hipped);
        if !gabled || self.building.solar > 0.0 {
            return;
        }
        let s = if roll(self.building, 22) < 0.5 {
            -1.0
        } else {
            1.0
        };
        if let Some(face) = self.sun_face(self.shell.footprint.axis.perp() * s) {
            dormers(mesh, &face, self.look(), shape);
        }
    }
}

/// Dormers in a row on a roof's face, each `width` wide with a little gable, or (`flat`) a
/// roof running back level: as many as fit, up to three, a metre in from the eave.
fn dormers(mesh: &mut HouseMesh, face: &RoofFace, look: &Look, (width, flat): (f32, bool)) {
    let run = (face.eave - face.top).abs();
    let slope = face.rise / run.max(1e-3);
    let (high, over) = (1.25, if flat { 0.12 } else { width * 0.36 });
    let front = 0.95;
    // How far in the walls' tops and the ridge meet the roof.
    let (back, ridge_back) = (front + high / slope, front + (high + over) / slope);
    // (The hips narrow the face going up.)
    let half_l = face.half_l - face.hip * (ridge_back / run).min(1.0);
    let count = ((2.0 * half_l - 1.2) / (width + 1.7)).floor().min(3.0);
    if !(0.4..1.5).contains(&slope) || ridge_back > run - 0.5 || count < 1.0 {
        return;
    }
    let way = (face.eave - face.top).signum();
    let out = face.across * way;
    let n3 = out.extend(0.0).xzy();
    let y0 = face.y0 + front * slope;
    let y1 = y0 + high;
    let (roof, skin) = look.cover(0.8);
    for i in 0..count as usize {
        let a = 2.0 * half_l * ((i as f32 + 0.5) / count - 0.5);
        let p = |along: f32, inwards: f32, y: f32| {
            let across = face.eave - way * inwards;
            at(
                face.centre + face.axis * (a + along) + face.across * across,
                y,
            )
        };
        let h = width / 2.0;
        let front_wall = |mesh: &mut FlatMesh, u: f32, y: [f32; 2], lift: f32, colour| {
            let q = [
                p(-u, front - lift, y[0]),
                p(u, front - lift, y[0]),
                p(u, front - lift, y[1]),
                p(-u, front - lift, y[1]),
            ];
            quad(mesh, q, colour, n3);
        };
        front_wall(mesh, h, [y0, y1], 0.0, look.wall);
        let wide = h - 0.24;
        let frame = look.style.frame;
        front_wall(mesh, wide + 0.06, [y0 + 0.19, y1 - 0.1], 0.015, frame);
        front_wall(mesh, wide, [y0 + 0.25, y1 - 0.16], PROUD, GLASS);
        for e in [-1.0, 1.0] {
            let side = (face.axis * e).extend(0.0).xzy();
            mesh.facing(
                [p(e * h, front, y0), p(e * h, front, y1), p(e * h, back, y1)],
                look.wall,
                side,
            );
        }
        let (rim, top) = (h + 0.12, y1 + over);
        let mut cover = |q: [Vec3; 4], way: Vec3| {
            let (run, up) = (q[0].distance(q[3]), q[0].distance(q[1]));
            let places = [(0.0, 0.0), (0.0, up), (run, up), (run, 0.0)]
                .map(|(a, t)| Vec4::new(a, t, up - t, 0.0));
            for tri in [[0, 1, 2], [0, 2, 3]] {
                mesh.surface(tri.map(|i| q[i]), tri.map(|i| places[i]), roof, skin, way);
            }
        };
        if flat {
            cover(
                [
                    p(-rim, front - 0.15, y1),
                    p(-rim, ridge_back, top),
                    p(rim, ridge_back, top),
                    p(rim, front - 0.15, y1),
                ],
                Vec3::Y,
            );
            continue;
        }
        for e in [-1.0, 1.0] {
            cover(
                [
                    p(e * rim, front - 0.12, y1 - 0.05),
                    p(0.0, front - 0.12, top),
                    p(0.0, ridge_back, top),
                    p(e * rim, back, y1 - 0.05),
                ],
                Vec3::Y + (face.axis * e).extend(0.0).xzy(),
            );
        }
        mesh.facing(
            [p(-h, front, y1), p(h, front, y1), p(0.0, front, top - 0.05)],
            look.wall,
            n3,
        );
    }
}

fn at(p: Vec2, y: f32) -> Vec3 {
    Vec3::new(p.x, y, p.y)
}

/// A roof's plane face: across the house from `eave` (`y0`) to `top` (`rise` higher),
/// both measured along `across` from the middle; `out` the side it faces (±`across`);
/// `half_l` along the axis at the eave, less `hip` at the top.
struct RoofFace {
    centre: Vec2,
    axis: Vec2,
    across: Vec2,
    out: f32,
    eave: f32,
    top: f32,
    y0: f32,
    rise: f32,
    half_l: f32,
    hip: f32,
}

impl RoofFace {
    /// The point `a` along the axis, `t` of the way from the eave to the top.
    fn at(&self, a: f32, t: f32) -> Vec3 {
        let p =
            self.centre + self.axis * a + self.across * (self.eave + (self.top - self.eave) * t);
        Vec3::new(p.x, self.y0 + self.rise * t, p.y)
    }

    /// Its outward normal.
    fn normal(&self) -> Vec3 {
        let run = (self.top - self.eave).abs();
        let o = self.across * self.out;
        Vec3::new(o.x * self.rise, run, o.y * self.rise).normalize()
    }
}

fn centroid(q: &[Vec3; 4]) -> Vec3 {
    (q[0] + q[1] + q[2] + q[3]) / 4.0
}

fn quad(mesh: &mut FlatMesh, q: [Vec3; 4], color: [f32; 4], outward: Vec3) {
    mesh.facing([q[0], q[1], q[2]], color, outward);
    mesh.facing([q[0], q[2], q[3]], color, outward);
}

/// A roof between gabled (`knees` 1), half-hipped and hipped (0) on a rectangle `half_l`
/// by `half_w` at `y0` over the walls' top, rising `rise`: the long sides' faces up to
/// the ridge, each end's hip from its knee's share of the way up (the far end's, side 1's,
/// then the near one's, side 3's), gable walls under them.
#[allow(clippy::too_many_arguments)]
fn hip(
    faces: &mut Vec<Vec<Vec3>>,
    gables: &mut Vec<(usize, Vec<Vec3>)>,
    pt: &impl Fn(f32, f32, f32) -> Vec3,
    half_l: f32,
    half_w: f32,
    y0: f32,
    rise: f32,
    knees: [f32; 2],
) {
    // How wide half a knee is and how high.
    let knee = knees.map(|f| (half_w * (1.0 - f), y0 + rise * f));
    let ridge = ridge(half_l, knee.map(|k| k.0));
    let top = y0 + rise;
    // (Without the points that fall together, for a gable or a full hip.)
    let distinct = |points: &[Vec3]| {
        let mut points = points.to_vec();
        points.dedup_by(|a, b| a.distance_squared(*b) < 1e-6);
        while points.len() > 1 && points[0].distance_squared(points[points.len() - 1]) < 1e-6 {
            points.pop();
        }
        points
    };
    for s in [-1.0, 1.0] {
        // The long side: eave, knee at each end, ridge.
        faces.push(distinct(&[
            pt(-half_l, s * half_w, y0),
            pt(half_l, s * half_w, y0),
            pt(half_l, s * knee[0].0, knee[0].1),
            pt(ridge[0], 0.0, top),
            pt(ridge[1], 0.0, top),
            pt(-half_l, s * knee[1].0, knee[1].1),
        ]));
    }
    for (side, end) in [(3, 1), (1, 0)] {
        let a = [half_l, -half_l][end];
        let (f, (kp, ky)) = (knees[end], knee[end]);
        // The gable wall up to the knee (a triangle for a gable roof).
        if f > 0.0 {
            gables.push((
                side,
                distinct(&[
                    pt(a, -half_w, y0),
                    pt(a, half_w, y0),
                    pt(a, kp, ky),
                    pt(a, -kp, ky),
                ]),
            ));
        }
        // The hip from the knee to the ridge's end.
        if f < 1.0 {
            faces.push(vec![
                pt(a, -kp, ky),
                pt(a, kp, ky),
                pt(ridge[end], 0.0, top),
            ]);
        }
    }
}

/// See `Shell::ridge`: of a roof `half` as long as that, its hips reaching in by `hips`.
fn ridge(half: f32, hips: [f32; 2]) -> [f32; 2] {
    let share = (2.0 * half / (hips[0] + hips[1]).max(1e-3)).min(1.0);
    [half - hips[0] * share, hips[1] * share - half]
}

/// Gutters along a roof face's eaves.
fn gutters(mesh: &mut FlatMesh, face: &Eaves) {
    for (a, b) in face.eaves() {
        let length = a.xz().distance(b.xz());
        let along = (b.xz() - a.xz()) / length.max(1e-3);
        // (Away from the face.)
        let inwards = (face.points.iter().map(|p| p.xz()).sum::<Vec2>() / face.points.len() as f32
            - a.xz())
        .dot(along.perp());
        let out = -along.perp() * inwards.signum();
        let c = (a.xz() + b.xz()) / 2.0;
        slab(
            mesh,
            c,
            along,
            out,
            a.y - 0.13,
            length / 2.0,
            0.13,
            0.11,
            GUTTER,
        );
    }
}

/// A frame round an opening on a wall (in the frame's colour): four bars 8 cm wide, and
/// one down its middle if `cross`.
#[allow(clippy::too_many_arguments)]
fn frame(
    mesh: &mut FlatMesh,
    c: Vec2,
    along: Vec2,
    out: Vec2,
    sill: f32,
    size: Vec2,
    color: [f32; 4],
    cross: bool,
) {
    let n = out.extend(0.0).xzy();
    let p = c + out * (PROUD + 0.01);
    let (h, b) = (size.x / 2.0, 0.08);
    let rect = |mesh: &mut FlatMesh, a0: f32, a1: f32, y0: f32, y1: f32| {
        quad(
            mesh,
            [
                at(p + along * a0, y0),
                at(p + along * a1, y0),
                at(p + along * a1, y1),
                at(p + along * a0, y1),
            ],
            color,
            n,
        );
    };
    rect(mesh, -h - b, h + b, sill + size.y, sill + size.y + b);
    rect(mesh, -h - b, -h, sill, sill + size.y);
    rect(mesh, h, h + b, sill, sill + size.y);
    rect(mesh, -h - b, h + b, sill - b, sill);
    if cross {
        rect(mesh, -b / 4.0, b / 4.0, sill, sill + size.y);
    }
}

/// The doors in a wall `length` long with `room` over the ground (m): a barn's one gate,
/// garage doors side by side, a hall's roller doors: where along it each is, its size.
fn gates(
    kind: BuildingKind,
    premises: Option<PremisesKind>,
    length: f32,
    room: f32,
) -> Vec<(f32, Vec2)> {
    // (The most of them, how far apart, their widths' least and most, their height.)
    let (most, apart, least, widest, height) = match kind {
        // (A shop's for its deliveries.)
        _ if premises == Some(PremisesKind::BigShop) => (1, 9.0, 2.0, 3.2, 3.2),
        _ if premises.is_some() => (3, 5.2, 2.4, 3.6, 3.4),
        BuildingKind::Barn => (1, 9.0, 2.2, 3.8, 3.6),
        BuildingKind::Garage => (4, 2.9, 2.0, 2.5, 2.1),
        BuildingKind::Hall => (3, 6.5, 2.6, 4.0, 3.8),
        BuildingKind::FireStation => (4, 4.6, 2.4, 3.5, 3.4),
        _ => return Vec::new(),
    };
    let height = f32::min(height, room);
    let count = (length / apart).floor().clamp(1.0, most as f32);
    let width = (length / count - 0.5).min(widest);
    if width < least || height < 1.8 {
        return Vec::new();
    }
    let step = f32::min(length / count, widest + 1.2);
    (0..count as usize)
        .map(|k| {
            let along = length / 2.0 + (k as f32 - (count - 1.0) / 2.0) * step;
            (along, Vec2::new(width, height))
        })
        .collect()
}

/// What the detailed level adds to a gate: its frame; a barn's two leaves with a brace
/// each, a garage's or roller door's lines across.
#[allow(clippy::too_many_arguments)]
fn gate_lines(
    mesh: &mut FlatMesh,
    (kind, premises): (BuildingKind, Option<Premises>),
    c: Vec2,
    along: Vec2,
    out: Vec2,
    sill: f32,
    size: Vec2,
    color: [f32; 4],
) {
    let barn = kind == BuildingKind::Barn;
    let rim = if barn { BEAM } else { shade(color, 0.6) };
    frame(mesh, c, along, out, sill, size, rim, barn);
    let n = out.extend(0.0).xzy();
    let p = c + out * (PROUD + 0.008);
    let mut bar = |a: Vec2, b: Vec2, t: f32| {
        let (a, b) = (
            at(p + along * a.x, sill + a.y),
            at(p + along * b.x, sill + b.y),
        );
        let across = n.cross((b - a).normalize_or_zero()) * t / 2.0;
        quad(
            mesh,
            [a - across, b - across, b + across, a + across],
            shade(color, 0.62),
            n,
        );
    };
    let half = size.x / 2.0;
    if barn {
        for s in [-1.0, 1.0] {
            bar(
                Vec2::new(s * (half - 0.1), 0.25),
                Vec2::new(s * 0.1, size.y - 0.25),
                0.14,
            );
        }
        return;
    }
    let roller = matches!(kind, BuildingKind::Hall | BuildingKind::FireStation);
    let lines = if roller || premises.is_some() { 5 } else { 3 };
    for k in 1..=lines {
        let y = size.y * k as f32 / (lines + 1) as f32;
        bar(Vec2::new(-half, y), Vec2::new(half, y), 0.035);
    }
}

/// Where a carport's posts stand: at its corners (a little in) and every few metres
/// between, where `free` says so (the ring, the point on it).
fn posts(rings: &[Vec<Vec2>], free: impl Fn(usize, Vec2) -> bool) -> Vec<Vec2> {
    const APART: f32 = 4.5;
    let mut out: Vec<Vec2> = Vec::new();
    for (r, ring) in rings.iter().enumerate() {
        let middle = ring.iter().copied().sum::<Vec2>() / ring.len() as f32;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let n = (a.distance(b) / APART).round().max(1.0) as usize;
            for k in 0..n {
                let p = a.lerp(b, k as f32 / n as f32);
                let q = p + (middle - p).clamp_length_max(0.2);
                if free(r, p) && out.iter().all(|o| o.distance(q) > 1.2) {
                    out.push(q);
                }
            }
        }
    }
    out
}

/// Half a carport's post's side, and how thick its roof is (m).
const POST: f32 = 0.07;
const ROOF_BOARD: f32 = 0.2;

/// A carport under its roof `faces`: its `posts` (each its place, foot and head), the
/// boards round each face and its underside (its points and triangles).
fn carport<'p>(
    mesh: &mut FlatMesh,
    posts: &[(Vec2, f32, f32)],
    faces: impl Iterator<Item = (&'p [Vec3], Vec<[usize; 3]>)>,
) {
    for &(p, foot, head) in posts {
        cuboid(mesh, p, Vec2::X, Vec2::splat(POST), foot, head, TIMBER);
    }
    let down = Vec3::Y * -ROOF_BOARD;
    for (face, triangles) in faces {
        let n = face.len();
        let middle = face.iter().copied().sum::<Vec3>() / n as f32;
        for i in 0..n {
            let (a, b) = (face[i], face[(i + 1) % n]);
            quad(
                mesh,
                [a, b, b + down, a + down],
                TIMBER,
                ((a + b) / 2.0 - middle).with_y(0.0),
            );
        }
        for t in triangles {
            mesh.facing(t.map(|i| face[i] + down), shade(TIMBER, 1.3), Vec3::NEG_Y);
        }
    }
}

/// A box against a wall: `half` along it, `depth` out from it, `height` up from `y`.
#[allow(clippy::too_many_arguments)]
fn slab(
    mesh: &mut FlatMesh,
    c: Vec2,
    along: Vec2,
    out: Vec2,
    y: f32,
    half: f32,
    depth: f32,
    height: f32,
    color: [f32; 4],
) {
    let centre = c + out * depth / 2.0;
    cuboid(
        mesh,
        centre,
        along,
        Vec2::new(half, depth / 2.0),
        y,
        y + height,
        color,
    );
}

/// A box: `half` along `axis` and across it, from `y0` to `y1` (top and four sides).
fn cuboid(mesh: &mut FlatMesh, c: Vec2, axis: Vec2, half: Vec2, y0: f32, y1: f32, color: [f32; 4]) {
    let corner = |k: usize| {
        let (a, p) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][k % 4];
        c + axis * a * half.x + axis.perp() * p * half.y
    };
    let middle = at(c, (y0 + y1) / 2.0);
    for k in 0..4 {
        let q = [
            at(corner(k), y0),
            at(corner(k + 1), y0),
            at(corner(k + 1), y1),
            at(corner(k), y1),
        ];
        quad(mesh, q, color, centroid(&q) - middle);
    }
    let q = [
        at(corner(0), y1),
        at(corner(1), y1),
        at(corner(2), y1),
        at(corner(3), y1),
    ];
    quad(mesh, q, color, Vec3::Y);
}

/// A flat disc of `n` sides facing `out`, in the plane of `along` and up.
fn disc(mesh: &mut FlatMesh, c: Vec3, along: Vec3, r: f32, n: usize, color: [f32; 4], out: Vec3) {
    for k in 0..n {
        let t = |k: usize| k as f32 / n as f32 * std::f32::consts::TAU;
        let p = |k: usize| c + (along * maths::cos(t(k)) + Vec3::Y * maths::sin(t(k))) * r;
        mesh.facing([c, p(k), p(k + 1)], color, out);
    }
}

#[cfg(test)]
mod tests {
    use super::surface::Skin;
    use super::*;

    pub(super) fn building(kind: BuildingKind, outline: &[Vec2], id: u64) -> Building {
        Building {
            levels: 0.0,
            outline: outline.to_vec(),
            flat: false,
            id,
            kind,
            roof: None,
            roof_colour: None,
            wall_colour: None,
            front: Some(Vec2::Y),
            core: true,
            age: None,
            tone: None,
            survey: None,
            solar: 0.0,
            shape: None,
            premises: None,
        }
    }

    fn rect(length: f32, width: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(length, 0.0),
            Vec2::new(length, width),
            Vec2::new(0.0, width),
        ]
    }

    /// Triangles per house on each level, over many houses of a village's mix.
    #[test]
    fn houses_stay_within_their_triangle_budgets() {
        let terrain = Terrain::flat();
        let (mut simple, mut detailed, mut count) = (0, 0, 0);
        for id in 0..400u64 {
            let r = hash(id as u32 * 7 + 1);
            let (kind, outline) = match id % 10 {
                0 => (BuildingKind::Garage, rect(6.0, 3.5)),
                1 => (BuildingKind::Barn, rect(20.0, 11.0)),
                2 => (BuildingKind::Shed, rect(4.0, 3.0)),
                _ => (BuildingKind::House, rect(9.0 + 6.0 * r, 8.0 + 3.0 * r)),
            };
            let b = building(kind, &outline, id);
            let house = House::of(&terrain, &b, &|_| None).unwrap();
            let (mut glass, mut lit, mut s, mut d) = Default::default();
            house.glass(&mut glass, &mut lit);
            house.shell(&mut s, false);
            house.shell(&mut d, true);
            house.details(&mut d);
            let windows = FlatMesh::triangles(&glass) + FlatMesh::triangles(&lit);
            simple += s.triangles() + windows;
            detailed += d.triangles() + windows;
            count += 1;
        }
        let (simple, detailed) = (simple / count, detailed / count);
        println!("triangles a house: simple {simple}, detailed {detailed}");
        assert!((20..=80).contains(&simple), "simple {simple}");
        assert!((250..=900).contains(&detailed), "detailed {detailed}");
    }

    /// Homes of each age by a box the map has no shape for: what each costs, so that one
    /// age's features don't grow past the others' unseen.
    #[test]
    fn homes_of_every_age_stay_within_their_triangle_budgets() {
        let terrain = Terrain::flat();
        let mut costs = Vec::new();
        for (age, most_simple, most) in [
            (Age::Old, 110, 900),
            (Age::Timbered, 190, 1100),
            (Age::Postwar, 80, 400),
            (Age::Eighties, 110, 600),
            (Age::Recent, 85, 400),
            (Age::Block, 290, 1350),
        ] {
            let (mut simple, mut detailed) = (0, 0);
            for id in 0..100u64 {
                let r = hash(id as u32 * 7 + 1);
                let block = age == Age::Block;
                let outline = match block {
                    true => rect(26.0, 11.0),
                    false => rect(10.0 + 4.0 * r, 8.0 + 3.0 * r),
                };
                let mut b = building(BuildingKind::House, &outline, id);
                b.age = Some(age);
                if block {
                    b.levels = 4.0;
                }
                let house = House::of(&terrain, &b, &|_| None).unwrap();
                let (mut glass, mut lit, mut s, mut d) = Default::default();
                house.glass(&mut glass, &mut lit);
                house.shell(&mut s, false);
                house.shell(&mut d, true);
                house.details(&mut d);
                let windows = FlatMesh::triangles(&glass) + FlatMesh::triangles(&lit);
                simple += s.triangles() + windows;
                detailed += d.triangles() + windows;
            }
            let cost = [simple / 100, detailed / 100];
            println!("{age:?}: {cost:?} triangles (simple, detailed)");
            costs.push((age, cost, [most_simple, most]));
        }
        for (age, cost, most) in costs {
            assert!(
                cost[0] <= most[0] && cost[1] <= most[1],
                "{age:?}: {cost:?}"
            );
        }
    }

    /// The densest chunk of Gerach, the one with the most survey faces and the one with the
    /// most detailed triangles: how long their houses take to build and how many triangles
    /// they are, simple and detailed. `cargo test --profile release-dev densest_chunk --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn densest_chunk() {
        let terrain = Terrain::baked();
        let buildings = Buildings::new(&terrain);
        let densest = (0..terrain.chunk_count())
            .max_by_key(|&c| buildings.by_chunk[c].len())
            .unwrap();
        // The one with the most of the survey's faces (the old town's).
        let faces = |c: usize| -> usize {
            (buildings.by_chunk[c].iter())
                .filter_map(|&i| {
                    terrain.buildings[i]
                        .shape
                        .filter(|&s| terrain.shapes[s as usize].building == i)
                })
                .map(|s| {
                    (terrain.shapes[s as usize].parts.iter())
                        .map(|p| p.faces.len())
                        .sum::<usize>()
                })
                .sum()
        };
        let busiest = (0..terrain.chunk_count())
            .max_by_key(|&c| faces(c))
            .unwrap();
        let heaviest = (0..terrain.chunk_count())
            .max_by_key(|&c| chunk_meshes(&terrain, &buildings, c).3.triangles())
            .unwrap();
        for chunk in [densest, busiest, heaviest] {
            let build = |detailed: bool| {
                let start = std::time::Instant::now();
                let (mut glass, mut lit, mut simple, mut detail) = Default::default();
                let mut panels = FlatMesh::default();
                for _ in 0..10 {
                    (glass, lit, simple, detail) = Default::default();
                    buildings.mesh(
                        &terrain,
                        chunk,
                        &mut HouseMeshes {
                            glass: &mut glass,
                            lit: &mut lit,
                            simple: &mut simple,
                            detailed: detailed.then_some(&mut detail),
                            caster: None,
                            panels: &mut panels,
                        },
                    );
                }
                let ms = start.elapsed().as_secs_f32() * 100.0;
                let windows = FlatMesh::triangles(&glass) + FlatMesh::triangles(&lit);
                (
                    ms,
                    simple.triangles() + windows,
                    detail.triangles() + windows,
                )
            };
            let (simple_ms, simple, _) = build(false);
            let (detailed_ms, _, detailed) = build(true);
            println!(
                "chunk {chunk}, {} houses ({} survey faces): simple {simple} triangles in \
             {simple_ms:.2} ms, detailed {detailed} more in {detailed_ms:.2} ms (both levels)",
                buildings.by_chunk[chunk].len(),
                faces(chunk)
            );
        }
    }

    /// Solar panels on every roof shape: on the roof's sun side (south here, a pitched
    /// roof turned either way), over the roof, within the walls; the detailed level adds
    /// the modules' frames.
    #[test]
    fn solar_panels_lie_on_every_roof_shape() {
        let terrain = Terrain::flat();
        let shapes = [
            RoofShape::Flat,
            RoofShape::Gabled,
            RoofShape::Hipped,
            RoofShape::HalfHipped,
            RoofShape::Mansard,
            RoofShape::Skillion,
            RoofShape::Pyramidal,
        ];
        for shape in shapes {
            for (length, width) in [(14.0, 9.0), (9.0, 14.0)] {
                let mut b = building(BuildingKind::House, &rect(length, width), 7);
                (b.roof, b.solar) = (Some(shape), 0.5);
                let house = House::of(&terrain, &b, &|_| None).unwrap();
                let south = Vec2::Y;
                let (mut panels, mut lines) = Default::default();
                house.solar(south, &mut panels, Some(&mut lines));
                let what = format!("{shape:?} {length}x{width}");
                assert!(panels.triangles() >= 10, "{what}: {}", panels.triangles());
                assert!(lines.triangles() >= 2, "{what}");
                let f = &house.shell.footprint;
                for p in &panels.positions {
                    let d = Vec2::new(p[0], p[2]) - f.center;
                    assert!(p[1] > house.shell.top, "{what}: {p:?} under the eaves");
                    assert!(d.dot(f.axis).abs() < f.length / 2.0, "{what}: {p:?}");
                    assert!(d.dot(f.axis.perp()).abs() < f.width / 2.0, "{what}: {p:?}");
                }
                // A pitched roof's panels on its southern side, facing south (a house
                // along the meridian: on one of its sides, east or west).
                if length < width && !matches!(shape, RoofShape::Flat | RoofShape::Skillion) {
                    let n = Vec3::from(panels.normals[0]);
                    assert!(n.x.abs() > 0.1 && n.z.abs() < 0.01, "{what}: {n:?}");
                } else if !matches!(shape, RoofShape::Flat | RoofShape::Skillion) {
                    let n = Vec3::from(panels.normals[0]);
                    assert!(n.z > 0.1 && n.y > 0.3, "{what}: {n:?}");
                    assert!(panels.positions.iter().all(|p| p[2] > f.center.y), "{what}");
                }
            }
        }
    }

    /// A box takes the survey's roof: its ridge along the side the survey says (a long house's
    /// across it too), its eaves and ridge as high, each end hipped or gabled, a skillion
    /// falling the right way, the storeys filling the walls and no window through the eaves.
    #[test]
    fn a_box_takes_the_surveys_roof() {
        let terrain = Terrain::flat();
        let shapes = [
            (RoofShape::Flat, [1.0, 1.0]),
            (RoofShape::Gabled, [1.0, 1.0]),
            (RoofShape::HalfHipped, [0.5, 0.7]),
            (RoofShape::Hipped, [0.0, 0.0]),
            (RoofShape::Hipped, [1.0, 0.0]),
            (RoofShape::Skillion, [1.0, 1.0]),
        ];
        for (shape, knees) in shapes {
            for way in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
                let mut b = building(BuildingKind::House, &rect(12.0, 8.0), 7);
                let rise = if shape == RoofShape::Flat { 0.0 } else { 3.0 };
                b.survey = Some(SurveyRoof {
                    shape,
                    way,
                    eave: 5.6,
                    rise,
                    knees,
                });
                let what = format!("{shape:?} {knees:?} {way}");
                let house = House::of(&terrain, &b, &|_| None).unwrap();
                let shell = &house.shell;
                let ground = terrain.sample(0.0, 0.0).0;
                assert!((shell.top - ground - 5.6).abs() < 1e-3, "{what}");
                assert!((shell.roof_rise() - rise).abs() < 1e-3, "{what}");
                assert!((shell.floor + 0.3 + 2.0 * shell.storey - shell.top).abs() < 1e-3);
                let f = &shell.footprint;
                assert!((f.length * f.width - 96.0).abs() < 1e-3, "{what}");
                let (faces, gables) = shell.roof_faces();
                let highest = faces.iter().flatten().map(|p| p.y).fold(f32::MIN, f32::max);
                assert!((highest - ground - 5.6 - rise).abs() < 1e-3, "{what}");
                let middle = |points: &[Vec3]| {
                    points.iter().map(|p| p.xz()).sum::<Vec2>() / points.len() as f32 - f.center
                };
                match shape {
                    RoofShape::Flat => {}
                    RoofShape::Skillion => {
                        let mut normal = shaped::newell(&faces[0]);
                        normal *= normal.y.signum();
                        assert!(normal.xz().normalize().dot(way) > 0.999, "{what}");
                    }
                    _ => {
                        assert!(f.axis.dot(way) > 0.999, "{what}");
                        // The gables' walls stand at the ends that have any, as high.
                        for (end, knee) in [way, -way].into_iter().zip(knees) {
                            let top = (gables.iter().filter(|g| middle(&g.1).dot(end) > 1.0))
                                .flat_map(|g| &g.1)
                                .map(|p| p.y - shell.top)
                                .fold(0.0, f32::max);
                            assert!((top - 3.0 * knee).abs() < 1e-3, "{what}: {top}");
                        }
                    }
                }
                let (mut glass, mut lit) = Default::default();
                house.glass(&mut glass, &mut lit);
                assert!(glass.triangles() + lit.triangles() > 8, "{what}");
                for p in glass.positions.iter().chain(&lit.positions) {
                    let d = (Vec2::new(p[0], p[2]) - f.center).dot(f.axis.perp()).abs();
                    let roof = match shape {
                        RoofShape::Flat => shell.top,
                        RoofShape::Skillion => shell.top + rise,
                        _ => shell.top + (f.width / 2.0 - d).max(0.0) * shell.pitch,
                    };
                    assert!(
                        p[1] < roof,
                        "{what}: glass at {p:?} over the roof at {roof}"
                    );
                }
            }
        }
    }

    /// A chunk's houses on both levels: (glass, lit, simple, detailed, panels).
    fn chunk_meshes(
        terrain: &Terrain,
        buildings: &Buildings,
        chunk: usize,
    ) -> (FlatMesh, FlatMesh, HouseMesh, HouseMesh, FlatMesh) {
        let (mut glass, mut lit, mut simple, mut detail, mut panels) = Default::default();
        buildings.mesh(
            terrain,
            chunk,
            &mut HouseMeshes {
                glass: &mut glass,
                lit: &mut lit,
                simple: &mut simple,
                detailed: Some(&mut detail),
                caster: None,
                panels: &mut panels,
            },
        );
        (glass, lit, simple, detail, panels)
    }

    /// Gerach's roofs with solar panels mapped on them: each draws them (on the survey's
    /// roof faces where it has its shape), over its footprint.
    #[test]
    fn gerachs_solar_roofs_have_panels() {
        let terrain = Terrain::baked();
        let buildings = Buildings::new(&terrain);
        let roofs: Vec<&Building> = terrain.buildings.iter().filter(|b| b.solar > 0.0).collect();
        assert!(roofs.len() >= 5, "{} roofs", roofs.len());
        for b in roofs {
            let chunk = terrain.chunk_at(b.outline[0]);
            let (.., panels) = chunk_meshes(&terrain, &buildings, chunk);
            let (lo, hi) = (b.outline.iter()).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), &p| {
                (lo.min(p), hi.max(p))
            });
            let near = (panels.positions.iter())
                .filter(|p| {
                    let q = Vec2::new(p[0], p[2]);
                    q.cmpge(lo - 3.0).all() && q.cmple(hi + 3.0).all()
                })
                .count();
            assert!(near >= 30, "{} {:?}: {near}", b.id, b.shape);
        }
    }

    /// Most of Gerach's buildings have the survey's shape; a village's chunk of them has
    /// windows, some lit at night.
    #[test]
    fn gerachs_houses_take_the_survey_shapes_with_lit_windows() {
        let terrain = Terrain::baked();
        let shaped = terrain
            .buildings
            .iter()
            .filter(|b| b.shape.is_some())
            .count();
        let share = shaped as f32 / terrain.buildings.len() as f32;
        println!(
            "{shaped} of {} buildings shaped ({:.0} %), {} shapes",
            terrain.buildings.len(),
            share * 100.0,
            terrain.shapes.len()
        );
        assert!(share > 0.75, "{share}");
        for (s, shape) in terrain.shapes.iter().enumerate() {
            assert_eq!(terrain.buildings[shape.building].shape, Some(s as u32));
        }
        let buildings = Buildings::new(&terrain);
        let chunk = (0..terrain.chunk_count())
            .max_by_key(|&c| buildings.by_chunk[c].len())
            .unwrap();
        let (glass, lit, simple, detail, _) = chunk_meshes(&terrain, &buildings, chunk);
        let windows = (glass.triangles() + lit.triangles()) / 2;
        println!(
            "chunk {chunk}: {windows} windows, {} lit",
            lit.triangles() / 2
        );
        assert!(lit.triangles() * 5 > windows * 2 / 2 && lit.triangles() > 50);
        assert!(detail.triangles() > simple.triangles() * 3);
    }

    /// The same id always looks the same; different ids differ.
    #[test]
    fn a_house_looks_the_same_every_time() {
        let terrain = Terrain::flat();
        let mesh = |id| {
            let b = building(BuildingKind::House, &rect(12.0, 9.0), id);
            let house = House::of(&terrain, &b, &|_| None).unwrap();
            let mut m = HouseMesh::default();
            house.shell(&mut m, true);
            house.details(&mut m);
            m.positions.clone()
        };
        assert_eq!(mesh(42), mesh(42));
        let looks: std::collections::HashSet<usize> = (0..50).map(|id| mesh(id).len()).collect();
        assert!(looks.len() > 5, "{looks:?}");
    }

    /// A barn has its gate and no door; a hall its
    /// roller doors; a carport stands on posts, open under its roof.
    #[test]
    fn farm_buildings_look_like_farm_buildings() {
        let terrain = Terrain::flat();
        let build = |kind| {
            let b = building(kind, &rect(16.0, 9.0), 11);
            let house = House::of(&terrain, &b, &|_| None).unwrap();
            let mut m = HouseMesh::default();
            house.shell(&mut m, true);
            (
                house.facades.gates.len(),
                house.look().skin,
                m,
                house.shell.top,
            )
        };
        let (gates, skin, ..) = build(BuildingKind::Barn);
        assert_eq!(gates, 1);
        assert!(matches!(skin, Skin::Boards | Skin::Stone | Skin::Ashlar));
        assert!(build(BuildingKind::Hall).0 >= 2);
        assert_eq!(build(BuildingKind::House).0, 0);
        // Between its posts nothing of a carport reaches down.
        let (gates, _, carport, top) = build(BuildingKind::Carport);
        assert_eq!(gates, 0);
        let low = |m: &HouseMesh| {
            (m.positions.chunks(3))
                .filter(|t| t.iter().map(|p| p[1]).fold(f32::MAX, f32::min) < top - 1.0)
                .map(|t| {
                    let (a, b, c) = (Vec3::from(t[0]), Vec3::from(t[1]), Vec3::from(t[2]));
                    (b - a).cross(c - a).length() / 2.0
                })
                .sum::<f32>()
        };
        let barn = build(BuildingKind::Barn).2;
        assert!(
            low(&carport) < 0.1 * low(&barn),
            "{} {}",
            low(&carport),
            low(&barn)
        );
    }

    /// No roof the game picks or the map tells of is green, and no red one is pink: clay
    /// is much redder than blue.
    #[test]
    fn roofs_are_clay_grey_or_metal() {
        for c in ROOFS {
            assert!(c[1] <= c[0] * 1.05, "{c:?}");
        }
        for tone in [RoofTone::Red, RoofTone::Weathered, RoofTone::Brown] {
            let c = ROOFS[tone as usize];
            assert!(c[0] > 1.8 * c[1] && c[0] > 2.5 * c[2], "{c:?}");
        }
    }

    /// A church has a tower well above its nave's roof.
    #[test]
    fn a_church_has_a_tower() {
        let terrain = Terrain::flat();
        let b = building(BuildingKind::Church, &rect(30.0, 12.0), 7);
        let house = House::of(&terrain, &b, &|_| None).unwrap();
        let mut m = HouseMesh::default();
        house.shell(&mut m, true);
        let highest = m.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        let ridge = house.shell.top + house.shell.roof_rise();
        assert!(highest > ridge + 8.0, "tower top {highest}, ridge {ridge}");
        // Drawn once: no face of the detailed mesh lies on another, and its dome isn't
        // inside the plain one (some churches have a spire, some a dome).
        for id in 0..12 {
            let b = building(BuildingKind::Church, &rect(30.0, 12.0), id);
            let house = House::of(&terrain, &b, &|_| None).unwrap();
            let count = |detailed| {
                let mut m = HouseMesh::default();
                house.tower(&mut m, detailed);
                m.triangles()
            };
            let mut m = HouseMesh::default();
            house.shell(&mut m, true);
            house.details(&mut m);
            let above = |m: &HouseMesh| {
                (m.positions.chunks(3))
                    .filter(|t| t.iter().all(|p| p[1] > ridge + 1.0))
                    .count()
            };
            let mut tower = HouseMesh::default();
            house.tower(&mut tower, true);
            assert!(count(true) > count(false));
            assert_eq!(above(&m), above(&tower), "church {id}");
        }
    }
}
