//! Houses from the OSM building outlines (visual; collisions are a box per outline,
//! `obstacles.rs`). Each outline is fitted with a rectangle aligned to its longest edge.
//! What a house looks like follows from its tags (`building`, `roof:shape`, colours,
//! `building:levels`) and, where they say nothing, from rules hashed from its OSM id, so
//! it looks the same every time and on every machine: roof shape and pitch, colours,
//! half-timbering in a village's old core, shutters and window boxes.
//!
//! Two levels of detail (`Buildings` in the graphics settings): simple (the walls, the
//! roof's shape, the kinds' shapes: a church's tower, a barn's height) and detailed
//! (adds window frames and sills, doors, shutters, window boxes, chimneys, dormers,
//! half-timbering beams and gutters). The glass is the same in both (shared, so the lit
//! windows at night don't depend on it), and so are the solar panels on the roofs the map
//! lists (`Building::solar`, `House::solar`: laid on the roof's sun side as `House::roof`
//! builds it; rows tilted south on a flat roof).

use crate::maths;
use std::f32::consts::PI;

use bevy::prelude::*;

use crate::terrain::{Building, FlatMesh, Terrain, hash};

mod shaped;
mod surface;
pub use shaped::{COVER, cover, solids};
use surface::{Eaves, FAR, Skin, place_wall};
pub use surface::{HouseLook, HouseMaterial, HouseMesh};
pub(crate) use surface::{PACKED_UV_0, PACKED_UV_1};

const STOREY: f32 = 2.8;
/// Footprints smaller than this (m²) get a flat roof (sheds, garages).
const SHED_AREA: f32 = 20.0;
/// Glass, unlit by day.
const GLASS: [f32; 4] = [0.05, 0.06, 0.08, 1.0];
/// Windows: width and height, sill above the storey's floor, spacing along a wall (m),
/// and how many in a hundred are lit at night.
const WINDOW: Vec2 = Vec2::new(1.0, 1.2);
const SILL: f32 = 0.9;
const WINDOW_SPACING: f32 = 3.2;
const LIT: u32 = 40;
/// A door: width and height (m).
const DOOR: Vec2 = Vec2::new(1.0, 2.1);
/// Glass and frames stand this far off the wall (m).
const PROUD: f32 = 0.03;

/// What a building is, by its `building` tag (`amenity=place_of_worship` makes a church).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingKind {
    House,
    /// Garages and carports: low, flat, wide doors.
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

/// Render: whites, creams, pastels (ochre, pale yellow, light green, salmon), sandstone
/// and grey (linear).
const RENDER: [[f32; 4]; 10] = [
    [0.92, 0.89, 0.82, 1.0],
    [0.96, 0.95, 0.92, 1.0],
    [0.90, 0.84, 0.68, 1.0],
    [0.82, 0.62, 0.32, 1.0],
    [0.93, 0.85, 0.55, 1.0],
    [0.70, 0.80, 0.62, 1.0],
    [0.92, 0.66, 0.55, 1.0],
    [0.80, 0.68, 0.50, 1.0],
    [0.75, 0.75, 0.72, 1.0],
    [0.88, 0.86, 0.80, 1.0],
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
/// Boards: barn red, weathered grey, brown.
const BOARDS: [[f32; 4]; 4] = [
    [0.42, 0.10, 0.07, 1.0],
    [0.40, 0.38, 0.35, 1.0],
    [0.32, 0.20, 0.12, 1.0],
    [0.45, 0.30, 0.18, 1.0],
];
/// Roofs: clay reds, browns, anthracite (the dark green is rarer, below).
const TILES: [[f32; 4]; 7] = [
    [0.62, 0.22, 0.16, 1.0],
    [0.50, 0.17, 0.13, 1.0],
    [0.55, 0.26, 0.17, 1.0],
    [0.45, 0.30, 0.22, 1.0],
    [0.36, 0.22, 0.16, 1.0],
    [0.22, 0.22, 0.24, 1.0],
    [0.16, 0.16, 0.18, 1.0],
];
const GREEN_ROOF: [f32; 4] = [0.14, 0.26, 0.18, 1.0];
const FLAT_ROOF: [f32; 4] = [0.42, 0.42, 0.44, 1.0];
/// A spire's slate and an onion dome's copper.
const SLATE: [f32; 4] = [0.20, 0.21, 0.24, 1.0];
const COPPER: [f32; 4] = [0.25, 0.48, 0.40, 1.0];
const BEAM: [f32; 4] = [0.18, 0.10, 0.06, 1.0];
const FRAME: [f32; 4] = [0.93, 0.93, 0.90, 1.0];
const SILL_STONE: [f32; 4] = [0.70, 0.67, 0.62, 1.0];
const GUTTER: [f32; 4] = [0.45, 0.45, 0.46, 1.0];
const CHIMNEY: [f32; 4] = [0.48, 0.24, 0.18, 1.0];
const SHUTTERS: [[f32; 4]; 4] = [
    [0.10, 0.25, 0.14, 1.0],
    [0.35, 0.12, 0.08, 1.0],
    [0.55, 0.55, 0.55, 1.0],
    [0.12, 0.18, 0.30, 1.0],
];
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
                house.shell(out.simple);
                if let Some(detailed) = out.detailed.as_deref_mut() {
                    house.shell(detailed);
                    house.details(detailed);
                }
                if let Some(caster) = out.caster.as_deref_mut() {
                    house.shell(caster);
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
            let near = |p| self.neighbours.built(terrain, p);
            if let Some(house) = House::of(terrain, building, &near) {
                house.glass(out.glass, out.lit);
                house.shell(out.simple);
                if let Some(detailed) = out.detailed.as_deref_mut() {
                    house.shell(detailed);
                    house.details(detailed);
                }
                if let Some(caster) = out.caster.as_deref_mut() {
                    house.shell(caster);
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
    pub storeys: f32,
    pub kind: BuildingKind,
    pub roof: RoofShape,
    /// Rise of the ridge over the half width (tan of the pitch).
    pub pitch: f32,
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
        let top = grounds.iter().copied().fold(f32::MIN, f32::max) + storeys * STOREY + 0.3;
        let r = roll(building, 2);
        let squarish = footprint.length < footprint.width * 1.4;
        let roof = match building.roof {
            // A split outline's pieces stay flat whatever the whole is tagged.
            _ if building.flat => RoofShape::Flat,
            Some(shape) => shape,
            None => match kind {
                BuildingKind::Garage => RoofShape::Flat,
                BuildingKind::TransformerTower if r < 0.6 => RoofShape::Pyramidal,
                BuildingKind::TransformerTower => RoofShape::Hipped,
                BuildingKind::Station if r < 0.6 => RoofShape::Flat,
                BuildingKind::Station => RoofShape::Gabled,
                BuildingKind::Shed if area < 12.0 || r < 0.5 => RoofShape::Flat,
                BuildingKind::Shed => RoofShape::Gabled,
                BuildingKind::Plain if r < 0.7 => RoofShape::Flat,
                BuildingKind::Plain => RoofShape::Hipped,
                BuildingKind::Church => RoofShape::Gabled,
                BuildingKind::Barn if r < 0.2 => RoofShape::HalfHipped,
                BuildingKind::Barn => RoofShape::Gabled,
                BuildingKind::House if area < SHED_AREA => RoofShape::Flat,
                BuildingKind::House if area > 180.0 && r < 0.08 => RoofShape::Mansard,
                BuildingKind::House if squarish && r < 0.65 => RoofShape::Hipped,
                BuildingKind::House if roll(building, 3) < 0.15 => RoofShape::HalfHipped,
                BuildingKind::House => RoofShape::Gabled,
            },
        };
        let degrees = match kind {
            BuildingKind::Church => 52.0 + 4.0 * roll(building, 4),
            BuildingKind::Barn => 40.0 + 10.0 * roll(building, 4),
            BuildingKind::Shed | BuildingKind::Plain | BuildingKind::Station => {
                25.0 + 10.0 * roll(building, 4)
            }
            _ => 35.0 + 15.0 * roll(building, 4),
        };
        let pitch = match roof {
            RoofShape::Skillion => 0.25,
            _ => maths::tan(degrees * PI / 180.0),
        };
        Some(Self {
            footprint,
            bottom,
            top,
            storeys,
            kind,
            roof,
            pitch,
        })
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

/// A building's wall and roof colours (tagged, else from palettes by its kind) and
/// whether it is half-timbered (some houses in an old core).
fn looks(building: &Building) -> ([f32; 4], [f32; 4], bool) {
    let kind = building.kind;
    let timbered = kind == BuildingKind::House && building.core && roll(building, 5) < 0.15;
    let wall = match (building.wall_colour, kind) {
        (Some(c), _) => c,
        (None, BuildingKind::Barn | BuildingKind::Shed) => pick(&BOARDS, roll(building, 6)),
        (None, BuildingKind::Plain | BuildingKind::Garage | BuildingKind::Station) => {
            pick(&PLAIN, roll(building, 6))
        }
        (None, BuildingKind::TransformerTower) if roll(building, 9) < 0.6 => {
            pick(&BRICK, roll(building, 6))
        }
        (None, BuildingKind::TransformerTower) => pick(&RENDER[..3], roll(building, 6)),
        (None, BuildingKind::Church) => pick(&RENDER[..3], roll(building, 6)),
        // A light infill between the beams.
        (None, _) if timbered => pick(&RENDER[..3], roll(building, 6)),
        (None, _) => pick(&RENDER, roll(building, 6)),
    };
    let roof = match building.roof_colour {
        Some(c) => c,
        None if roll(building, 7) < 0.04 => GREEN_ROOF,
        None => pick(&TILES, roll(building, 8)),
    };
    (wall, roof, timbered)
}

/// What a building's walls are made of (`looks` gives their colour).
fn wall_skin(building: &Building) -> Skin {
    let r = roll(building, 23);
    match building.kind {
        BuildingKind::Barn | BuildingKind::Shed if building.wall_colour.is_none() => Skin::Boards,
        BuildingKind::TransformerTower
            if building.wall_colour.is_none() && roll(building, 9) < 0.6 =>
        {
            Skin::Brick
        }
        BuildingKind::Church => Skin::Stone,
        BuildingKind::House => match (building.core, r) {
            (true, ..0.6) | (false, 0.85..) => Skin::Stone,
            (true, ..0.8) | (false, ..0.45) => Skin::Painted,
            _ => Skin::Rendered,
        },
        _ => Skin::Rendered,
    }
}

/// What a building's roof face with this normal's `y` is covered with: too flat for tiles
/// (sheds' and halls' under some 25°, any under 20°) sheet metal; an old core's houses and
/// churches mostly small flat tiles.
fn roof_skin(building: &Building, y: f32) -> Skin {
    let least = match building.kind {
        BuildingKind::House | BuildingKind::Church => 0.94,
        _ => 0.9,
    };
    let old = match building.kind {
        BuildingKind::Church => true,
        BuildingKind::Garage | BuildingKind::Plain | BuildingKind::Station => false,
        _ => roll(building, 24) < if building.core { 0.7 } else { 0.15 },
    };
    match y {
        0.97.. => Skin::Flat,
        y if y > least => Skin::Sheet,
        _ if old => Skin::PlainTiles,
        _ => Skin::Pantiles,
    }
}

/// Everything about one house that's drawn.
struct House<'a> {
    building: &'a Building,
    shell: Shell,
    wall: [f32; 4],
    roof: [f32; 4],
    /// Half-timbered (dark beams over a light infill, in the detailed level).
    timbered: bool,
    /// The side (0 to 3, `Footprint::corners` k to k + 1) facing the road, if any.
    front: Option<usize>,
    /// The windows: per wall side, their centres along the side (m from its start) and
    /// sills (y), each with its seed.
    windows: Vec<Window>,
    /// The ground at the door (y).
    door_ground: f32,
    /// The ground at each corner (y).
    grounds: [f32; 4],
    /// Whether another building stands against each side.
    close: [bool; 4],
    /// The roof's faces as drawn (over the walls' edges), and their normals.
    faces: Vec<(Eaves, Vec3)>,
    /// The walls over the four sides' tops (gables): each one's side and points.
    gables: Vec<(usize, Vec<Vec3>)>,
}

struct Window {
    side: usize,
    along: f32,
    sill: f32,
    size: Vec2,
    seed: u32,
}

impl<'a> House<'a> {
    /// The house on a building's outline; `near` says where other buildings stand.
    fn of(terrain: &Terrain, building: &'a Building, near: &dyn Fn(Vec2) -> bool) -> Option<Self> {
        let shell = Shell::of(terrain, building)?;
        let (wall, roof, timbered) = looks(building);
        let corners = shell.footprint.corners();
        let front = building.front.map(|dir| {
            (0..4)
                .max_by(|&a, &b| {
                    let out = |k: usize| {
                        ((corners[k] + corners[(k + 1) % 4]) / 2.0 - shell.footprint.center)
                            .normalize_or_zero()
                            .dot(dir)
                    };
                    out(a).total_cmp(&out(b))
                })
                .unwrap()
        });
        let mut house = Self {
            building,
            shell,
            wall,
            roof,
            timbered,
            front,
            windows: Vec::new(),
            door_ground: 0.0,
            grounds: corners.map(|c| terrain.sample(c.x, c.y).0),
            close: [false; 4],
            faces: Vec::new(),
            gables: Vec::new(),
        };
        house.close = std::array::from_fn(|k| {
            let (c0, along, out) = house.side(k);
            let length = corners[k].distance(corners[(k + 1) % 4]);
            near(c0 + along * length / 2.0 + out * 0.45)
        });
        let (faces, gables) = house.roof();
        house.gables = gables;
        let f = &house.shell.footprint;
        let built = |p: Vec2| {
            let d = p - f.center;
            let own =
                d.dot(f.axis).abs() < f.length / 2.0 && d.dot(f.axis.perp()).abs() < f.width / 2.0;
            own || near(p)
        };
        house.faces = (faces.iter())
            .map(|points| {
                let normal = shaped::newell(points).normalize_or_zero();
                let normal = if normal.y < 0.0 { -normal } else { normal };
                (Eaves::of(points, normal, &built), normal)
            })
            .collect();
        let (c0, along, _) = house.side(front.unwrap_or(0));
        let k = front.unwrap_or(0);
        let length = corners[k].distance(corners[(k + 1) % 4]);
        let door = c0 + along * length / 2.0;
        house.door_ground = terrain
            .sample(door.x, door.y)
            .0
            .max(house.shell.bottom + 0.3);
        house.place_windows();
        Some(house)
    }

    fn corners(&self) -> [Vec2; 4] {
        self.shell.footprint.corners()
    }

    /// The floor of the ground storey (y).
    fn floor(&self) -> f32 {
        self.shell.top - 0.3 - self.shell.storeys * STOREY
    }

    /// Windows in rows per storey along every wall long enough (barns and garages few or
    /// none), leaving room for the door; attic windows in the gables.
    fn place_windows(&mut self) {
        let kind = self.shell.kind;
        if self.shell.footprint.area() < SHED_AREA
            || matches!(
                kind,
                BuildingKind::Garage
                    | BuildingKind::Shed
                    | BuildingKind::TransformerTower
                    | BuildingKind::Station
            )
        {
            return;
        }
        let corners = self.corners();
        let (spacing, size, storeys) = match kind {
            BuildingKind::Barn => (8.0, Vec2::new(0.8, 0.6), 1),
            BuildingKind::Church => (4.5, Vec2::new(1.4, 3.2), 1),
            BuildingKind::Plain => (2.6, Vec2::new(1.4, 1.4), self.shell.storeys as u32),
            _ => (WINDOW_SPACING, WINDOW, self.shell.storeys as u32),
        };
        let floor = self.floor();
        let id = self.building.id as u32;
        for k in 0..4 {
            let length = corners[k].distance(corners[(k + 1) % 4]);
            let count = ((length - 1.0) / spacing).floor().max(0.0) as u32;
            for storey in 0..storeys {
                let sill = match kind {
                    BuildingKind::Church => floor + 2.5,
                    BuildingKind::Barn => floor + STOREY * 1.4,
                    _ => floor + storey as f32 * STOREY + SILL,
                };
                for i in 0..count {
                    let along = length * (i as f32 + 0.5) / count as f32;
                    // The door's place stays free.
                    if storey == 0
                        && self.front == Some(k)
                        && (along - length / 2.0).abs() < (DOOR.x + size.x) / 2.0 + 0.3
                    {
                        continue;
                    }
                    let seed = id
                        .wrapping_mul(2_654_435_761)
                        .wrapping_add(k as u32 * 97 + storey * 31 + i)
                        .wrapping_mul(2_246_822_519);
                    self.windows.push(Window {
                        side: k,
                        along,
                        sill,
                        size,
                        seed,
                    });
                }
            }
        }
    }

    /// A wall side's start, direction along it, and outward normal (in the xz plane).
    fn side(&self, k: usize) -> (Vec2, Vec2, Vec2) {
        let corners = self.corners();
        let (c0, c1) = (corners[k], corners[(k + 1) % 4]);
        let along = (c1 - c0).normalize_or_zero();
        let out = ((c0 + c1) / 2.0 - self.shell.footprint.center).normalize_or_zero();
        (c0, along, out)
    }

    /// The glass of every window (and the attic windows in gables), some lit at night (by
    /// a hash, so the same ones every time).
    fn glass(&self, glass: &mut FlatMesh, lit: &mut FlatMesh) {
        for w in &self.windows {
            let (c0, along, out) = self.side(w.side);
            let c = c0 + along * w.along + out * PROUD;
            let half = along * w.size.x / 2.0;
            let target = if (w.seed >> 7) % 100 < LIT {
                &mut *lit
            } else {
                &mut *glass
            };
            quad(
                target,
                [
                    at(c - half, w.sill),
                    at(c + half, w.sill),
                    at(c + half, w.sill + w.size.y),
                    at(c - half, w.sill + w.size.y),
                ],
                GLASS,
                out.extend(0.0).xzy(),
            );
        }
        // Attic windows in the gable ends, where there's room under the ridge.
        let shell = &self.shell;
        let gabled = matches!(shell.roof, RoofShape::Gabled | RoofShape::HalfHipped);
        if gabled && shell.kind == BuildingKind::House && shell.roof_rise() > 2.4 {
            let f = &shell.footprint;
            for end in [-1.0, 1.0] {
                let c = f.center + f.axis * end * (f.length / 2.0 + PROUD);
                let half = f.axis.perp() * 0.4;
                let y = shell.top + 0.5;
                quad(
                    glass,
                    [
                        at(c - half, y),
                        at(c + half, y),
                        at(c + half, y + 0.9),
                        at(c - half, y + 0.9),
                    ],
                    GLASS,
                    (f.axis * end).extend(0.0).xzy(),
                );
            }
        }
    }

    /// Walls, roof and the kinds' shapes: the simple level (and the base of the detailed).
    fn shell(&self, mesh: &mut HouseMesh) {
        let shell = &self.shell;
        let corners = self.corners();
        let (bottom, top) = (shell.bottom, shell.top);
        for k in 0..4 {
            let (c0, c1) = (corners[k], corners[(k + 1) % 4]);
            let q = [at(c0, bottom), at(c1, bottom), at(c1, top), at(c0, top)];
            self.wall_face(mesh, k, &q);
        }
        for (k, points) in &self.gables {
            self.wall_face(mesh, *k, points);
        }
        for (face, normal) in &self.faces {
            let skin = roof_skin(self.building, normal.y);
            let color = if self.shell.roof == RoofShape::Flat {
                FLAT_ROOF
            } else {
                self.roof
            };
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
            self.tower(mesh, false);
        }
    }

    /// A wall's face on side `k` (convex, its points round).
    fn wall_face(&self, mesh: &mut HouseMesh, k: usize, points: &[Vec3]) {
        let (c0, along, out) = self.side(k);
        let length = c0.distance(self.corners()[(k + 1) % 4]).max(1e-3);
        let floor = self.floor() + 0.3;
        let places: Vec<Vec4> = (points.iter())
            .map(|&p| {
                let t = (p.xz() - c0).dot(along) / length;
                let ground = self.grounds[k].lerp(self.grounds[(k + 1) % 4], t);
                place_wall(p.y, floor, ground, self.under(k, p))
            })
            .collect();
        let skin = wall_skin(self.building);
        for i in 1..points.len() - 1 {
            let tri = [0, i, i + 1];
            mesh.surface(
                tri.map(|i| points[i]),
                tri.map(|i| places[i]),
                self.wall,
                skin,
                out.extend(0.0).xzy(),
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
        let gable = k % 2 == 1;
        match shell.roof {
            _ if self.close[k] => [FAR; 2],
            RoofShape::Flat => [FAR; 2],
            RoofShape::Gabled | RoofShape::HalfHipped if gable => [slope(across), slope(-across)],
            RoofShape::Skillion if gable => [slope(across); 2],
            RoofShape::Skillion if k == 2 => [shell.roof_rise() - y; 2],
            _ => [-y; 2],
        }
    }

    /// The roof's faces (each one's points round) and the walls it needs over the four
    /// sides' tops, each with its side.
    #[allow(clippy::type_complexity)]
    fn roof(&self) -> (Vec<Vec<Vec3>>, Vec<(usize, Vec<Vec3>)>) {
        let shell = &self.shell;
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
                    0.0,
                );
            }
            RoofShape::Gabled => hip(&mut faces, &mut gables, &pt, half_l, half_w, 0.0, rise, 1.0),
            RoofShape::HalfHipped => {
                hip(&mut faces, &mut gables, &pt, half_l, half_w, 0.0, rise, 0.6)
            }
            RoofShape::Hipped | RoofShape::Pyramidal => {
                hip(&mut faces, &mut gables, &pt, half_l, half_w, 0.0, rise, 0.0)
            }
        }
        (faces, gables)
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
        let tower_wall = shade(self.wall, 0.97);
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
            RoofShape::Gabled => (s, s * half_w, 0.0, 0.0, half_w * shell.pitch, 0.0),
            RoofShape::HalfHipped => (s, s * half_w, 0.0, 0.0, half_w * shell.pitch, 0.4),
            RoofShape::Hipped | RoofShape::Pyramidal => {
                (s, s * half_w, 0.0, 0.0, half_w * shell.pitch, half_w)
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
            // The hips take this much of the length at the top, none at the eave (for a
            // half-hipped roof from its knee up: approximated over the whole slope).
            hip: hip
                * if shell.roof == RoofShape::HalfHipped {
                    0.4
                } else {
                    1.0
                },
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
        let b = self.building;
        let kind = self.shell.kind;
        let shutters = kind == BuildingKind::House && roll(b, 13) < 0.3;
        let boxes = kind == BuildingKind::House && roll(b, 14) < 0.25;
        let shutter = pick(&SHUTTERS, roll(b, 15));
        let flowers = pick(&FLOWERS, roll(b, 16));
        // Frames, sills, shutters and window boxes round each window.
        for w in &self.windows {
            let (c0, along, out) = self.side(w.side);
            let c = c0 + along * w.along;
            let (half, size) = (w.size.x / 2.0, w.size);
            frame(
                mesh,
                c,
                along,
                out,
                w.sill,
                size,
                if kind == BuildingKind::Barn {
                    BEAM
                } else {
                    FRAME
                },
            );
            if kind != BuildingKind::Barn {
                slab(
                    mesh,
                    c,
                    along,
                    out,
                    w.sill - 0.06,
                    half + 0.08,
                    0.12,
                    0.06,
                    SILL_STONE,
                );
            }
            if shutters && kind == BuildingKind::House {
                for s in [-1.0, 1.0] {
                    let m = c + along * s * (half + 0.1 + size.x / 4.0) + out * 0.05;
                    let h = along * size.x / 4.0;
                    quad(
                        mesh,
                        [
                            at(m - h, w.sill),
                            at(m + h, w.sill),
                            at(m + h, w.sill + size.y),
                            at(m - h, w.sill + size.y),
                        ],
                        shutter,
                        out.extend(0.0).xzy(),
                    );
                }
            }
            if boxes && w.sill < self.floor() + STOREY + SILL + 0.1 && w.seed % 3 != 0 {
                slab(mesh, c, along, out, w.sill - 0.25, half, 0.22, 0.2, BOX);
                slab(
                    mesh,
                    c,
                    along,
                    out,
                    w.sill - 0.03,
                    half - 0.05,
                    0.18,
                    0.12,
                    flowers,
                );
            }
        }
        // The door, on the side facing the road (else the first long side).
        let corners = self.corners();
        let power = matches!(kind, BuildingKind::TransformerTower | BuildingKind::Station);
        if !matches!(kind, BuildingKind::Shed) && (self.shell.footprint.area() >= 12.0 || power) {
            let k = self.front.unwrap_or(0);
            let (c0, along, out) = self.side(k);
            let length = corners[k].distance(corners[(k + 1) % 4]);
            let c = c0 + along * length / 2.0;
            let (size, color) = match kind {
                BuildingKind::Garage => (
                    Vec2::new((length - 1.0).clamp(2.4, 5.0), 2.1),
                    shade(PLAIN[1], 0.9),
                ),
                BuildingKind::Barn => (
                    Vec2::new((length * 0.35).clamp(3.0, 4.5), 3.8),
                    shade(self.wall, 0.7),
                ),
                BuildingKind::Church => (Vec2::new(1.8, 3.2), DOORS[0]),
                BuildingKind::TransformerTower => (Vec2::new(1.0, 2.0), STEEL_DOOR),
                BuildingKind::Station => {
                    (Vec2::new((length - 0.8).clamp(0.9, 1.8), 2.0), STEEL_DOOR)
                }
                _ => (DOOR, pick(&DOORS, roll(b, 17))),
            };
            let sill = self.door_ground;
            let h = along * size.x / 2.0;
            let p = c + out * PROUD;
            quad(
                mesh,
                [
                    at(p - h, sill),
                    at(p + h, sill),
                    at(p + h, sill + size.y),
                    at(p - h, sill + size.y),
                ],
                color,
                out.extend(0.0).xzy(),
            );
            frame(
                mesh,
                c,
                along,
                out,
                sill,
                size,
                if kind == BuildingKind::House {
                    FRAME
                } else {
                    BEAM
                },
            );
            if kind == BuildingKind::House {
                // A step before it.
                slab(
                    mesh,
                    c,
                    along,
                    out,
                    sill - 0.2,
                    size.x / 2.0 + 0.2,
                    0.5,
                    0.2,
                    SILL_STONE,
                );
            }
        }
        if self.timbered {
            self.beams(mesh);
        }
        if kind == BuildingKind::Church {
            self.tower(mesh, true);
        }
        let trim = pick(&TRIM, roll(b, 25));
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
        pitched && matches!(self.shell.kind, BuildingKind::House | BuildingKind::Plain)
    }

    /// The chimney and dormers, the details whose shadows show (on the roof): with the
    /// shell, what casts a detailed house's shadow (the frames, sills, beams and the rest
    /// are too small to; see "Shadows" in the `visuals` skill).
    fn roof_details(&self, mesh: &mut HouseMesh) {
        if !self.pitched_house() {
            return;
        }
        let b = self.building;
        if roll(b, 18) < 0.8 {
            self.chimney(mesh);
        }
        if self.shell.footprint.length > 10.0
            && matches!(self.shell.roof, RoofShape::Gabled | RoofShape::Hipped)
            && roll(b, 19) < 0.4
        {
            self.dormers(mesh);
        }
    }

    /// Dark beams over the walls: sills and plates at each floor, posts about a metre
    /// apart (between the windows), braces at the corners.
    fn beams(&self, mesh: &mut FlatMesh) {
        let corners = self.corners();
        let floor = self.floor();
        let storeys = self.shell.storeys.max(1.0) as u32;
        const T: f32 = 0.18;
        for k in 0..4 {
            let (c0, along, out) = self.side(k);
            let length = corners[k].distance(corners[(k + 1) % 4]);
            let o = out * 0.04;
            let n3 = out.extend(0.0).xzy();
            let bar = |mesh: &mut FlatMesh, a: Vec3, b: Vec3| {
                let d = (b - a).normalize_or_zero();
                let across = n3.cross(d).normalize_or_zero() * T / 2.0;
                quad(
                    mesh,
                    [a - across, b - across, b + across, a + across],
                    BEAM,
                    n3,
                );
            };
            for s in 0..=storeys {
                let y = floor + s as f32 * STOREY + if s == 0 { 0.2 } else { 0.0 };
                bar(mesh, at(c0 + o, y), at(c0 + along * length + o, y));
            }
            let posts = (length / 1.3).round().max(2.0) as usize;
            for s in 0..storeys {
                let (y0, y1) = (floor + s as f32 * STOREY, floor + (s + 1) as f32 * STOREY);
                for i in 0..=posts {
                    let a = length * i as f32 / posts as f32;
                    // Not across a window.
                    let blocked = self.windows.iter().any(|w| {
                        w.side == k
                            && (w.along - a).abs() < w.size.x / 2.0 + T
                            && w.sill < y1
                            && w.sill + w.size.y > y0
                    });
                    if !blocked {
                        let p = c0 + along * a + o;
                        bar(mesh, at(p, y0), at(p, y1));
                    }
                }
                // Braces from the corners' posts.
                for (a, dir) in [(0.0, 1.0), (length, -1.0)] {
                    let p = c0 + along * a + o;
                    let q = p + along * dir * 1.0;
                    bar(mesh, at(p, y0 + 0.2), at(q, y1 - 0.2));
                }
            }
        }
    }

    /// A brick chimney through the roof, off the ridge.
    fn chimney(&self, mesh: &mut FlatMesh) {
        let f = &self.shell.footprint;
        let b = self.building;
        let a = (roll(b, 20) - 0.5) * f.length * 0.6;
        let p = f.width * 0.15 * if roll(b, 21) < 0.5 { -1.0 } else { 1.0 };
        let c = f.center + f.axis * a + f.axis.perp() * p;
        let rise = self.shell.roof_rise();
        let y0 = self.shell.top + rise * 0.4;
        let y1 = self.shell.top + rise + 0.8;
        cuboid(mesh, c, f.axis, Vec2::splat(0.25), y0, y1, CHIMNEY);
    }

    /// Two or three dormers on one long side of the roof.
    fn dormers(&self, mesh: &mut HouseMesh) {
        let f = &self.shell.footprint;
        let b = self.building;
        let s = if roll(b, 22) < 0.5 { -1.0 } else { 1.0 };
        let count = if f.length > 16.0 { 3 } else { 2 };
        let half_w = f.width / 2.0;
        let rise = half_w * self.shell.pitch;
        let base = self.shell.top;
        let out = f.axis.perp() * s;
        let n3 = out.extend(0.0).xzy();
        for i in 0..count {
            let a = f.length * ((i as f32 + 0.5) / count as f32 - 0.5) * 0.7;
            // The dormer's front stands a third of the way up the roof.
            let p_front = half_w * 0.62;
            let y0 = base + (1.0 - p_front / half_w) * rise;
            let (w, h) = (1.4, 1.3);
            let y1 = y0 + h;
            // Back where the roof reaches its top.
            let p_back = half_w * (1.0 - (y1 + 0.5 - base) / rise).max(0.05);
            let c = |along: f32, p: f32, y: f32| at(f.center + f.axis * (a + along) + out * p, y);
            // Front wall with its window, cheeks, a little gable roof.
            quad(
                mesh,
                [
                    c(-w / 2.0, p_front, y0),
                    c(w / 2.0, p_front, y0),
                    c(w / 2.0, p_front, y1),
                    c(-w / 2.0, p_front, y1),
                ],
                self.wall,
                n3,
            );
            let glass = [
                c(-0.4, p_front + PROUD, y0 + 0.3),
                c(0.4, p_front + PROUD, y0 + 0.3),
                c(0.4, p_front + PROUD, y1 - 0.15),
                c(-0.4, p_front + PROUD, y1 - 0.15),
            ];
            quad(mesh, glass, GLASS, n3);
            for e in [-1.0, 1.0] {
                mesh.facing(
                    [
                        c(e * w / 2.0, p_front, y0),
                        c(e * w / 2.0, p_front, y1),
                        c(e * w / 2.0, p_back, y1 + 0.5),
                    ],
                    self.wall,
                    (f.axis * e).extend(0.0).xzy(),
                );
            }
            let ridge_y = y1 + 0.5;
            for e in [-1.0, 1.0] {
                let q = [
                    c(e * (w / 2.0 + 0.1), p_front + 0.1, y1 - 0.05),
                    c(0.0, p_front + 0.1, ridge_y),
                    c(0.0, p_back, ridge_y),
                    c(e * (w / 2.0 + 0.1), p_back, y1 - 0.05),
                ];
                let (run, up) = (q[0].distance(q[3]), q[0].distance(q[1]));
                let places = [(0.0, 0.0), (0.0, up), (run, up), (run, 0.0)]
                    .map(|(a, t)| Vec4::new(a, t, up - t, 0.0));
                for tri in [[0, 1, 2], [0, 2, 3]] {
                    mesh.surface(
                        tri.map(|i| q[i]),
                        tri.map(|i| places[i]),
                        self.roof,
                        roof_skin(b, 0.8),
                        Vec3::Y + (f.axis * e).extend(0.0).xzy(),
                    );
                }
            }
            mesh.facing(
                [
                    c(-w / 2.0, p_front, y1),
                    c(w / 2.0, p_front, y1),
                    c(0.0, p_front, ridge_y),
                ],
                self.wall,
                n3,
            );
        }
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

/// A roof between gabled (`f` 1), half-hipped and hipped (`f` 0) on a rectangle `half_l`
/// by `half_w` at `y0` over the walls' top, rising `rise`: the long sides' faces up to
/// the ridge, the ends' hips from `f` of the way up, gable walls under them (their sides 1
/// and 3).
#[allow(clippy::too_many_arguments)]
fn hip(
    faces: &mut Vec<Vec<Vec3>>,
    gables: &mut Vec<(usize, Vec<Vec3>)>,
    pt: &impl Fn(f32, f32, f32) -> Vec3,
    half_l: f32,
    half_w: f32,
    y0: f32,
    rise: f32,
    f: f32,
) {
    // The hip reaches in `d` along the ridge; the knee is `f` of the way up the end.
    let d = (half_w * (1.0 - f)).min(half_l);
    let (kp, ky) = (half_w * (1.0 - f), y0 + rise * f);
    let ridge = half_l - d;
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
            pt(half_l, s * kp, ky),
            pt(ridge, 0.0, top),
            pt(-ridge, 0.0, top),
            pt(-half_l, s * kp, ky),
        ]));
    }
    for (side, e) in [(3, -1.0), (1, 1.0)] {
        let a = e * half_l;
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
            faces.push(vec![pt(a, -kp, ky), pt(a, kp, ky), pt(e * ridge, 0.0, top)]);
        }
    }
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

/// A frame round an opening on a wall (in the frame's colour): four bars 8 cm wide.
fn frame(
    mesh: &mut FlatMesh,
    c: Vec2,
    along: Vec2,
    out: Vec2,
    sill: f32,
    size: Vec2,
    color: [f32; 4],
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
    // A cross bar.
    rect(mesh, -b / 4.0, b / 4.0, sill, sill + size.y);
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
    use super::*;

    fn building(kind: BuildingKind, outline: &[Vec2], id: u64) -> Building {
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
            solar: 0.0,
            shape: None,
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
            let house = House::of(&terrain, &b, &|_| false).unwrap();
            let (mut glass, mut lit, mut s, mut d) = Default::default();
            house.glass(&mut glass, &mut lit);
            house.shell(&mut s);
            house.shell(&mut d);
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

    /// The densest chunk of Gerach and the one with the most survey faces: how long their
    /// houses take to build and how many triangles they are, simple and detailed. `cargo test --profile release-dev
    /// densest_chunk -- --ignored --nocapture`.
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
        for chunk in [densest, busiest] {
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
                let house = House::of(&terrain, &b, &|_| false).unwrap();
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
            let house = House::of(&terrain, &b, &|_| false).unwrap();
            let mut m = HouseMesh::default();
            house.shell(&mut m);
            house.details(&mut m);
            m.positions.clone()
        };
        assert_eq!(mesh(42), mesh(42));
        let looks: std::collections::HashSet<usize> = (0..50).map(|id| mesh(id).len()).collect();
        assert!(looks.len() > 5, "{looks:?}");
    }

    /// A church has a tower well above its nave's roof.
    #[test]
    fn a_church_has_a_tower() {
        let terrain = Terrain::flat();
        let b = building(BuildingKind::Church, &rect(30.0, 12.0), 7);
        let house = House::of(&terrain, &b, &|_| false).unwrap();
        let mut m = HouseMesh::default();
        house.shell(&mut m);
        let highest = m.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        let ridge = house.shell.top + house.shell.roof_rise();
        assert!(highest > ridge + 8.0, "tower top {highest}, ridge {ridge}");
    }
}
