//! Houses with the survey's real shape (`Terrain::shapes`, LoD2): their own walls and roof
//! faces, set on the game's ground (the faces' heights over the mean of the ground at the
//! footprint's first ring; the walls' feet lowered below the lowest ground under the
//! footprint, so no gaps), looks as the boxes' (`Look`), each part its own kind and roof
//! tone (a home's barn or garage under one outline with it). The details
//! go on any wall's polygon: windows in rows per storey where they fit (gables get
//! theirs under the roof), the door on the wall facing the road, frames, sills,
//! shutters, window boxes, half-timbering and a barn's battens clipped to the wall;
//! gutters along the roofs' eaves, a chimney on the biggest roof face. Walls against
//! another building (terraces, a shape's parts) get none where they touch it. The survey's roofs
//! carry their own dormers and towers: none are made here.

use super::*;
use crate::maths;
use crate::physics::collision::Upright;
use crate::terrain::{Shape, ShapePart};

/// A wall's details keep this far (m) off its polygon's edges (corners, roof lines).
const MARGIN: f32 = 0.25;
/// Walls shorter than this (m) get no details.
const SHORT: f32 = 1.6;

/// A part set on the ground.
struct Placed {
    /// The reference: the mean ground at the footprint's first ring (y).
    base: f32,
    /// The walls' feet (y): below the lowest ground under the footprint.
    low: f32,
    /// The survey's ground (y).
    ground: f32,
    /// The lowest eave (y).
    eave: f32,
    /// The highest point (y).
    top: f32,
}

/// A wall's plane and polygon: `start` on the ground plan, `along` it, `out` from it;
/// its polygon in (metres along, y).
struct Wall {
    part: usize,
    start: Vec2,
    along: Vec2,
    out: Vec2,
    length: f32,
    poly: Vec<Vec2>,
    /// Its foot is the ground (it can take a door).
    footed: bool,
}

/// A door, a gate or a garage door: its wall, where along it its middle is, its sill (y),
/// its size.
#[derive(Clone, Copy)]
struct Opening {
    wall: usize,
    along: f32,
    sill: f32,
    size: Vec2,
}

/// A roof face: its points (world) and outward normal.
struct Roof {
    part: usize,
    points: Vec<Vec3>,
    normal: Vec3,
    triangles: Vec<[u16; 3]>,
    /// As drawn: out over the walls (the same points and triangles, some moved).
    drawn: Eaves,
}

/// A part's wall face for the shell: its points (world, feet lowered) and where each is on
/// the wall (`place_wall`), its normal, its part and face.
struct WallFace {
    points: Vec<Vec3>,
    places: Vec<Vec4>,
    normal: Vec3,
    part: usize,
    face: usize,
}

struct Window {
    wall: usize,
    along: f32,
    sill: f32,
    size: Vec2,
    seed: u32,
    /// Its storey (0 the ground's).
    storey: u32,
}

/// A house of the survey's shape, ready to draw.
pub(super) struct Shaped<'a> {
    building: &'a Building,
    /// What each part looks like (a home's barn or garage is a part of its own).
    looks: Vec<Look>,
    parts: Vec<Placed>,
    walls: Vec<Wall>,
    shell_walls: Vec<WallFace>,
    roofs: Vec<Roof>,
    windows: Vec<Window>,
    /// The house's door.
    door: Option<Opening>,
    /// The barns', garages' and halls' (drawn on both levels).
    gates: Vec<Opening>,
    /// Where the carports' posts stand: their part, place, foot and head (y).
    posts: Vec<(Vec2, f32, f32)>,
    /// Per part, its floor (y) and storey height (m).
    floors: Vec<(f32, f32)>,
    shape: &'a Shape,
}

/// A polygon's normal (Newell's method).
pub(super) fn newell(points: &[Vec3]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        n += Vec3::new(
            (a.y - b.y) * (a.z + b.z),
            (a.z - b.z) * (a.x + b.x),
            (a.x - b.x) * (a.y + b.y),
        );
    }
    n
}

/// Where each of a wall face's `points` is on it (`place_wall`): over the base strip's top
/// (`floor`), over the ground under it, and with a sloped roof (`sloped`) how far under
/// the roof's edges: the wall's two longest top edges, of those the whole wall is under
/// (each as a line, so it's true all over the face however it's cut into triangles).
fn wall_places(
    terrain: &Terrain,
    points: &[Vec3],
    out: Vec2,
    floor: f32,
    sloped: bool,
) -> Vec<Vec4> {
    let along = out.perp();
    let poly: Vec<Vec2> = (points.iter())
        .map(|p| Vec2::new((p.xz() - points[0].xz()).dot(along), p.y - floor))
        .collect();
    let mut lines: [Option<(f32, Vec2, f32)>; 2] = [None; 2];
    if sloped {
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let length = a.distance(b);
            // Upwards off the edge.
            let up = (b - a).perp() / length.max(1e-3);
            let up = if up.y < 0.0 { -up } else { up };
            let d = up.dot(a);
            let top = length > 0.5 && up.y > 0.3 && poly.iter().all(|p| up.dot(*p) < d + 0.05);
            if !top {
                continue;
            }
            let line = Some((length, up, d));
            if lines[0].is_none_or(|l| length > l.0) {
                lines = [line, lines[0]];
            } else if lines[1].is_none_or(|l| length > l.0) {
                lines[1] = line;
            }
        }
    }
    (points.iter().zip(&poly))
        .map(|(p, q)| {
            let under = lines.map(|l| l.map_or(FAR, |(_, up, d)| d - up.dot(*q)));
            place_wall(p.y, floor, terrain.sample(p.x, p.z).0, under)
        })
        .collect()
}

/// Whether `p` is inside a ring.
fn inside_ring(ring: &[Vec2], p: Vec2) -> bool {
    let n = ring.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            odd = !odd;
        }
    }
    odd
}

/// Whether `p` is inside rings filled even-odd.
pub(super) fn inside(rings: &[Vec<Vec2>], p: Vec2) -> bool {
    rings.iter().filter(|r| inside_ring(r, p)).count() % 2 == 1
}

/// Where a line at `v` across the polygon crosses it, as spans (along the other axis):
/// `vertical` lines at u = `v` give spans of y, else lines at y = `v` spans of u.
fn spans(poly: &[Vec2], v: f32, vertical: bool) -> Vec<(f32, f32)> {
    let n = poly.len();
    let mut cuts: Vec<f32> = Vec::new();
    for i in 0..n {
        let (mut a, mut b) = (poly[i], poly[(i + 1) % n]);
        if vertical {
            (a, b) = (a.yx(), b.yx());
        }
        // a.y, b.y the coordinate the line is at; a.x, b.x the one along it.
        if (a.y > v) != (b.y > v) {
            cuts.push(a.x + (v - a.y) / (b.y - a.y) * (b.x - a.x));
        }
    }
    cuts.sort_by(f32::total_cmp);
    cuts.as_chunks::<2>()
        .0
        .iter()
        .map(|c| (c[0], c[1]))
        .collect()
}

/// Whether a rectangle (`lo` to `hi`) lies in the polygon with `MARGIN` to spare.
fn fits(poly: &[Vec2], lo: Vec2, hi: Vec2) -> bool {
    let (lo, hi) = (lo - Vec2::splat(MARGIN), hi + Vec2::splat(MARGIN));
    let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
    corners.iter().all(|&c| inside_ring(poly, c))
        && !poly
            .iter()
            .any(|p| p.x > lo.x && p.x < hi.x && p.y > lo.y && p.y < hi.y)
}

/// The footprints a wall's outside may run into: per grid cell, the rings near it.
pub(super) struct Neighbours {
    cells: std::collections::HashMap<(i32, i32), Vec<Ring>>,
}

#[derive(Clone, Copy)]
enum Ring {
    /// A building's outline (one without a shape).
    Outline(usize),
    /// A shape's part's footprint.
    Part(usize, usize),
}

const NEAR_CELL: f32 = 16.0;

impl Neighbours {
    pub(super) fn new(terrain: &Terrain) -> Self {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<Ring>> = Default::default();
        let mut add = |points: &[Vec2], ring: Ring| {
            let (lo, hi) = points.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), &p| {
                (lo.min(p), hi.max(p))
            });
            let cell = |v: f32| (v / NEAR_CELL).floor() as i32;
            for cx in cell(lo.x)..=cell(hi.x) {
                for cz in cell(lo.y)..=cell(hi.y) {
                    cells.entry((cx, cz)).or_default().push(ring);
                }
            }
        };
        for (i, b) in terrain.buildings.iter().enumerate() {
            if b.shape.is_none() {
                add(&b.outline, Ring::Outline(i));
            }
        }
        for (s, shape) in terrain.shapes.iter().enumerate() {
            for (k, part) in shape.parts.iter().enumerate() {
                add(&part.footprint[0], Ring::Part(s, k));
            }
        }
        Self { cells }
    }

    /// The buildings and shapes' parts `p` is inside.
    fn at<'n>(&'n self, terrain: &'n Terrain, p: Vec2) -> impl Iterator<Item = Ring> + 'n {
        let cell = (
            (p.x / NEAR_CELL).floor() as i32,
            (p.y / NEAR_CELL).floor() as i32,
        );
        (self.cells.get(&cell).into_iter().flatten().copied()).filter(move |&r| match r {
            Ring::Outline(i) => inside_ring(&terrain.buildings[i].outline, p),
            Ring::Part(s, k) => inside(&terrain.shapes[s].parts[k].footprint, p),
        })
    }

    /// Whether `p` is inside a building or a shape's part.
    pub(super) fn built(&self, terrain: &Terrain, p: Vec2) -> bool {
        self.at(terrain, p).next().is_some()
    }

    /// How high the roof over `p` is (y), if a building or a shape's part stands there (the
    /// highest; a fitted box's its walls' top).
    pub(super) fn height(&self, terrain: &Terrain, p: Vec2) -> Option<f32> {
        (self.at(terrain, p))
            .map(|r| match r {
                Ring::Outline(i) => {
                    Shell::of(terrain, &terrain.buildings[i]).map_or(f32::INFINITY, |s| s.top)
                }
                Ring::Part(s, k) => roof_height(terrain, &terrain.shapes[s].parts[k], p),
            })
            .reduce(f32::max)
    }
}

/// How high a part's roof is over `p` (y; its highest point where no face lies there).
fn roof_height(terrain: &Terrain, part: &ShapePart, p: Vec2) -> f32 {
    let first = &part.footprint[0];
    let base = first
        .iter()
        .map(|&q| terrain.sample(q.x, q.y).0)
        .sum::<f32>()
        / first.len() as f32;
    let over = |f: &crate::terrain::ShapeFace| -> Option<f32> {
        let ring: Vec<Vec2> = f.points.iter().map(|q| q.xz()).collect();
        let n = newell(&f.points).normalize_or_zero();
        if !f.roof || n.y.abs() < 0.15 || !inside_ring(&ring, p) {
            return None;
        }
        let q = f.points[0];
        Some(q.y - ((p.x - q.x) * n.x + (p.y - q.z) * n.z) / n.y)
    };
    let top = || {
        (part.faces.iter().flat_map(|f| &f.points))
            .map(|q| q.y)
            .fold(0.0, f32::max)
    };
    base + (part.faces.iter().filter_map(over))
        .reduce(f32::max)
        .unwrap_or_else(top)
}

impl<'a> Shaped<'a> {
    pub(super) fn of(
        terrain: &Terrain,
        building: &'a Building,
        shape: &'a Shape,
        neighbours: &Neighbours,
    ) -> Self {
        let looks: Vec<Look> = (shape.parts.iter().enumerate())
            .map(|(k, part)| Look::of(building, part.kind, part.tone, k))
            .collect();
        let mut posts = Vec::new();
        let mut parts = Vec::new();
        let mut walls = Vec::new();
        let mut shell_walls = Vec::new();
        let mut roofs = Vec::new();
        let mut floors = Vec::new();
        // Whether a point is inside another building or another part.
        let built = |p: Vec2| {
            neighbours.built(terrain, p)
                || (shape.parts.iter())
                    .filter(|o| inside(&o.footprint, p))
                    .count()
                    > 0
        };
        // How high what stands there is; a part's own footprint in the way at any height.
        let height = |k: usize, p: Vec2| {
            if inside(&shape.parts[k].footprint, p) {
                Some(f32::INFINITY)
            } else {
                neighbours.height(terrain, p)
            }
        };
        for (k, part) in shape.parts.iter().enumerate() {
            let placed = place(terrain, part);
            // The ground floor at about the mean ground (the survey's ground is its
            // lowest): the base strip's top too.
            let floor = placed.ground.max(placed.base) + 0.3;
            let sloped = placed.top - placed.eave > 0.5;
            let open = part.kind == BuildingKind::Carport;
            if open {
                // (Where nothing stands against it.)
                let at = super::posts(&part.footprint, |_, p| {
                    [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                        .iter()
                        .all(|d| height(k, p + *d * 0.45).is_none_or(f32::is_infinite))
                });
                posts.extend(at.into_iter().map(|p| {
                    let head = roof_height(terrain, part, p) - ROOF_BOARD / 2.0;
                    (p, placed.low, head)
                }));
            }
            for (f, face) in part
                .faces
                .iter()
                .enumerate()
                .filter(|(_, f)| f.roof || !open)
            {
                let points: Vec<Vec3> = (face.points.iter())
                    .map(|p| {
                        let y = if !face.roof && p.y <= part.ground + 0.05 {
                            placed.low
                        } else {
                            placed.base + p.y
                        };
                        Vec3::new(p.x, y, p.z)
                    })
                    .collect();
                let mut normal = newell(&points).normalize_or_zero();
                if face.roof {
                    if normal.y < 0.0 {
                        normal = -normal;
                    }
                    roofs.push(Roof {
                        part: k,
                        drawn: Eaves::of(&points, normal, &|p| height(k, p)),
                        points,
                        normal,
                        triangles: face.triangles.clone(),
                    });
                    continue;
                }
                let out = normal.xz().normalize_or_zero();
                let upright = normal.y.abs() <= 0.3 && out != Vec2::ZERO;
                shell_walls.push(WallFace {
                    places: wall_places(terrain, &points, out, floor, upright && sloped),
                    points: points.clone(),
                    normal,
                    part: k,
                    face: f,
                });
                if !upright {
                    continue;
                }
                let along = out.perp();
                let us: Vec<f32> = points.iter().map(|p| p.xz().dot(along)).collect();
                let (u0, u1) = us
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(a, b), &u| (a.min(u), b.max(u)));
                let length = u1 - u0;
                let d = points[0].xz().dot(out);
                let start = along * u0 + out * d;
                let poly: Vec<Vec2> = (points.iter().zip(&us))
                    .map(|(p, u)| Vec2::new(u - u0, p.y))
                    .collect();
                if length < SHORT {
                    continue;
                }
                // Against another building all along: no details.
                let inner = poly.iter().map(|p| p.y).fold(f32::MAX, f32::min) > placed.low + 0.01;
                let party = [0.15, 0.5, 0.85]
                    .iter()
                    .all(|t| built(start + along * length * t + out * 0.4));
                if party {
                    continue;
                }
                walls.push(Wall {
                    part: k,
                    start,
                    along,
                    out,
                    length,
                    poly,
                    footed: !inner,
                });
            }
            // Storeys: tagged, else as many of about `STOREY` as fit under the eave.
            let height = (placed.eave - floor).max(STOREY);
            let storeys = if building.levels > 0.0 {
                building.levels.round().max(1.0)
            } else {
                (height / STOREY).round().max(1.0)
            };
            floors.push((floor, (height / storeys).clamp(2.0, 4.0)));
            parts.push(placed);
        }
        let mut house = Self {
            building,
            looks,
            parts,
            walls,
            shell_walls,
            roofs,
            windows: Vec::new(),
            door: None,
            gates: Vec::new(),
            posts,
            floors,
            shape,
        };
        house.place_door(terrain, &built);
        house.place_gates(terrain, &built);
        house.place_windows(&built);
        house
    }

    /// The kind of the part a wall belongs to.
    fn kind_of(&self, wall: &Wall) -> BuildingKind {
        self.looks[wall.part].kind
    }

    /// The house's door on the footed wall facing the road best (else the longest), in its
    /// middle: a home's, a shop's, a church's or the power's buildings' walls only.
    fn place_door(&mut self, terrain: &Terrain, built: &dyn Fn(Vec2) -> bool) {
        let power = |k| matches!(k, BuildingKind::TransformerTower | BuildingKind::Station);
        let lived = |k| {
            matches!(
                k,
                BuildingKind::House | BuildingKind::Plain | BuildingKind::Church
            )
        };
        let area = |part: usize| ring_area(&self.shape.parts[part].footprint[0]);
        let score = |w: &Wall| match self.building.front {
            Some(front) => w.out.dot(front) * 100.0 + w.length.min(20.0),
            None => w.length,
        };
        let Some((k, wall)) = (self.walls.iter().enumerate())
            .filter(|(_, w)| {
                let kind = self.kind_of(w);
                w.footed
                    && w.length >= 2.5
                    && (power(kind) || (lived(kind) && area(w.part) >= 12.0))
            })
            .max_by(|a, b| score(a.1).total_cmp(&score(b.1)))
        else {
            return;
        };
        let size = match self.kind_of(wall) {
            BuildingKind::Church => Vec2::new(1.8, 3.2),
            BuildingKind::TransformerTower => Vec2::new(1.0, 2.0),
            BuildingKind::Station => Vec2::new((wall.length - 0.8).clamp(0.9, 1.8), 2.0),
            _ => DOOR,
        };
        self.door = self.opening(terrain, k, wall.length / 2.0, size, built);
    }

    /// An opening of `size` in wall `wall` with its middle `along` it, if it fits and
    /// nothing stands before it.
    fn opening(
        &self,
        terrain: &Terrain,
        wall: usize,
        along: f32,
        size: Vec2,
        built: &dyn Fn(Vec2) -> bool,
    ) -> Option<Opening> {
        let w = &self.walls[wall];
        let half = size.x / 2.0;
        let blocked = [-0.9, 0.0, 0.9]
            .iter()
            .any(|t| built(w.start + w.along * (along + t * half) + w.out * 0.4));
        let c = w.start + w.along * along;
        let sill = (terrain.sample(c.x, c.y).0).max(self.parts[w.part].low + 0.3);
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
    fn place_gates(&mut self, terrain: &Terrain, built: &dyn Fn(Vec2) -> bool) {
        for (p, part) in self.shape.parts.iter().enumerate() {
            let Some(way) = part.way else { continue };
            let mut walls: Vec<usize> = (0..self.walls.len())
                .filter(|&k| {
                    let w = &self.walls[k];
                    w.part == p && w.footed && w.out.dot(way) > 0.8
                })
                .collect();
            walls.sort_by(|&a, &b| self.walls[b].length.total_cmp(&self.walls[a].length));
            for k in walls {
                let w = &self.walls[k];
                // How tall the wall is over its foot, at its middle.
                let c = w.start + w.along * w.length / 2.0;
                let ground = terrain.sample(c.x, c.y).0;
                let top = (spans(&w.poly, w.length / 2.0, true).last()).map_or(ground, |s| s.1);
                let wanted = super::gates(part.kind, w.length, top - ground - MARGIN - 0.05);
                let mut found: Vec<Opening> = (wanted.iter())
                    .filter_map(|&(along, size)| self.opening(terrain, k, along, size, built))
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
                        self.opening(terrain, k, w.length * t, size, built)
                    }));
                }
                if !found.is_empty() {
                    self.gates.extend(found);
                    break;
                }
            }
        }
    }

    /// Windows in rows per storey along every wall where they fit (gables up under the
    /// roof), the doors' places left free; churches one row, barns one of small ones or
    /// none, garages, sheds, halls and the power's buildings none.
    fn place_windows(&mut self, built: &dyn Fn(Vec2) -> bool) {
        let id = self.building.id as u32;
        for (k, wall) in self.walls.iter().enumerate() {
            let kind = self.kind_of(wall);
            let bare = match kind {
                BuildingKind::House | BuildingKind::Church | BuildingKind::Plain => false,
                BuildingKind::Barn => roll(self.building, 26 + 64 * wall.part as u32) < BARE_BARNS,
                _ => true,
            };
            if bare || ring_area(&self.shape.parts[wall.part].footprint[0]) < SHED_AREA {
                continue;
            }
            let (floor, storey) = self.floors[wall.part];
            let (spacing, size) = match kind {
                BuildingKind::Barn => (8.0, Vec2::new(0.8, 0.6)),
                BuildingKind::Church => (4.5, Vec2::new(1.4, 3.2)),
                BuildingKind::Plain => (2.6, Vec2::new(1.4, 1.4)),
                _ => (WINDOW_SPACING, WINDOW),
            };
            let top = wall.poly.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            let rows: Vec<f32> = match kind {
                BuildingKind::Church => vec![floor + 2.5],
                BuildingKind::Barn => vec![floor + STOREY * 1.4],
                _ => (0..)
                    .map(|s| floor + s as f32 * storey + SILL.min(storey - size.y - 0.4).max(0.3))
                    .take_while(|&sill| sill + size.y < top)
                    .take(40)
                    .collect(),
            };
            for (s, &sill) in rows.iter().enumerate() {
                // Where the wall is whole over the row (a gable narrows it), windows spread
                // evenly (`spacing` apart, one at least where there's room).
                let (y0, y1) = (sill - 0.1 - MARGIN, sill + size.y + 0.1 + MARGIN);
                let mut room: Vec<(f32, f32)> = Vec::new();
                for a in spans(&wall.poly, y0 + 1e-3, false) {
                    for b in spans(&wall.poly, y1 - 1e-3, false) {
                        let (u0, u1) = (a.0.max(b.0) + MARGIN, a.1.min(b.1) - MARGIN);
                        if u1 - u0 >= size.x + 0.2 {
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
                    if (self.door.iter().chain(&self.gates)).any(|d| {
                        d.wall == k
                            && (along - d.along).abs() < (d.size.x + size.x) / 2.0 + 0.3
                            && sill < d.sill + d.size.y + 0.3
                    }) {
                        continue;
                    }
                    let lo = Vec2::new(along - size.x / 2.0, sill - 0.1);
                    let hi = Vec2::new(along + size.x / 2.0, sill + size.y + 0.1);
                    let outside = wall.start + wall.along * along + wall.out * 0.4;
                    if !fits(&wall.poly, lo, hi) || built(outside) {
                        continue;
                    }
                    let seed = id
                        .wrapping_mul(2_654_435_761)
                        .wrapping_add(k as u32 * 97 + s as u32 * 31 + i)
                        .wrapping_mul(2_246_822_519);
                    self.windows.push(Window {
                        wall: k,
                        along,
                        sill,
                        size,
                        seed,
                        storey: s as u32,
                    });
                }
            }
        }
    }

    /// The glass of every window, some lit at night (by a hash, the same every time).
    pub(super) fn glass(&self, glass: &mut FlatMesh, lit: &mut FlatMesh) {
        for w in &self.windows {
            let wall = &self.walls[w.wall];
            let c = wall.start + wall.along * w.along + wall.out * PROUD;
            let half = wall.along * w.size.x / 2.0;
            let barn = self.kind_of(wall) == BuildingKind::Barn;
            let target = if (w.seed >> 7) % 100 < LIT && !barn {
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
                wall.out.extend(0.0).xzy(),
            );
        }
    }

    /// The walls and roof faces: the simple level (and the base of the detailed).
    pub(super) fn shell(&self, mesh: &mut HouseMesh) {
        for wall in &self.shell_walls {
            let look = &self.looks[wall.part];
            for t in &self.shape.parts[wall.part].faces[wall.face].triangles {
                mesh.surface(
                    t.map(|i| wall.points[usize::from(i)]),
                    t.map(|i| wall.places[usize::from(i)]),
                    look.wall,
                    look.skin,
                    wall.normal,
                );
            }
        }
        for roof in &self.roofs {
            let (colour, skin) = self.looks[roof.part].cover(roof.normal.y);
            for t in &roof.triangles {
                mesh.surface(
                    t.map(|i| roof.drawn.points[usize::from(i)]),
                    t.map(|i| roof.drawn.places[usize::from(i)]),
                    colour,
                    skin,
                    roof.normal,
                );
            }
        }
        for g in &self.gates {
            let wall = &self.walls[g.wall];
            let c = wall.start + wall.along * g.along;
            let color = self.looks[wall.part].gate;
            leaf(mesh, c, wall.along, wall.out, g.sill, g.size, color);
        }
        let open = |r: &&Roof| self.looks[r.part].kind == BuildingKind::Carport;
        carport(
            mesh,
            &self.posts,
            self.roofs.iter().filter(open).map(|r| {
                let triangles = r.triangles.iter().map(|t| t.map(usize::from)).collect();
                (r.drawn.points.as_slice(), triangles)
            }),
        );
    }

    /// The chimney: what casts a shadow beyond the shell.
    pub(super) fn roof_details(&self, mesh: &mut FlatMesh) {
        if roll(self.building, 18) >= 0.8 {
            return;
        }
        // On the biggest sloped face of a house or a plain building, a metre down from its
        // ridge.
        let Some(face) = (self.roofs.iter())
            .filter(|r| (0.2..0.97).contains(&r.normal.y) && self.looks[r.part].lived_in())
            .max_by(|a, b| face_area(a).total_cmp(&face_area(b)))
        else {
            return;
        };
        let n = face.points.len();
        let ridge = (0..n)
            .max_by(|&a, &b| {
                let y = |i: usize| face.points[i].y + face.points[(i + 1) % n].y;
                y(a).total_cmp(&y(b))
            })
            .unwrap();
        let (a, b) = (face.points[ridge], face.points[(ridge + 1) % n]);
        let downhill = face.normal.xz().normalize_or_zero();
        let p = a.xz().lerp(b.xz(), 0.25 + 0.5 * roll(self.building, 20)) + downhill * 1.0;
        let on = |p: Vec2| {
            face.triangles.iter().any(|t| {
                let [a, b, c] = t.map(|i| face.points[usize::from(i)].xz());
                let s = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
                let (d1, d2, d3) = (s(a, b, p), s(b, c, p), s(c, a, p));
                !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
            })
        };
        if !on(p) {
            return;
        }
        // The face's height at p.
        let q = face.points[0];
        let y = q.y - ((p.x - q.x) * face.normal.x + (p.y - q.z) * face.normal.z) / face.normal.y;
        let top = a.y.max(b.y) + 0.8;
        let axis = (b.xz() - a.xz()).normalize_or(Vec2::X);
        cuboid(mesh, p, axis, Vec2::splat(0.25), y - 0.3, top, CHIMNEY);
    }

    /// What the detailed level adds.
    pub(super) fn details(&self, mesh: &mut FlatMesh) {
        let b = self.building;
        let shuttered = roll(b, 13) < 0.3;
        let boxed = roll(b, 14) < 0.25;
        let shutter = pick(&SHUTTERS, roll(b, 15));
        let flowers = pick(&FLOWERS, roll(b, 16));
        for w in &self.windows {
            let wall = &self.walls[w.wall];
            let (along, out) = (wall.along, wall.out);
            let c = wall.start + along * w.along;
            let (half, size) = (w.size.x / 2.0, w.size);
            let kind = self.kind_of(wall);
            let barn = kind == BuildingKind::Barn;
            let shutters = kind == BuildingKind::House && shuttered;
            let boxes = kind == BuildingKind::House && boxed;
            frame(
                mesh,
                c,
                along,
                out,
                w.sill,
                size,
                if barn { BEAM } else { FRAME },
                true,
            );
            if !barn {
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
            if shutters {
                for s in [-1.0, 1.0] {
                    let m = c + along * s * (half + 0.1 + size.x / 4.0) + out * 0.05;
                    let h = along * size.x / 4.0;
                    // Only where the shutter stays on the wall.
                    let u = w.along + s * (half + 0.1 + size.x / 2.0);
                    if !(0.0..wall.length).contains(&u) {
                        continue;
                    }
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
            if boxes && w.storey <= 1 && w.seed % 3 != 0 {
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
        for g in &self.gates {
            let wall = &self.walls[g.wall];
            let c = wall.start + wall.along * g.along;
            let look = &self.looks[wall.part];
            gate_lines(
                mesh, look.kind, c, wall.along, wall.out, g.sill, g.size, look.gate,
            );
        }
        if let Some(d) = self.door {
            let wall = &self.walls[d.wall];
            let kind = self.kind_of(wall);
            let (along, out) = (wall.along, wall.out);
            let c = wall.start + along * d.along;
            let color = match kind {
                BuildingKind::Church => DOORS[0],
                BuildingKind::TransformerTower | BuildingKind::Station => STEEL_DOOR,
                _ => pick(&DOORS, roll(b, 17)),
            };
            leaf(mesh, c, along, out, d.sill, d.size, color);
            let house = kind == BuildingKind::House;
            frame(
                mesh,
                c,
                along,
                out,
                d.sill,
                d.size,
                if house { FRAME } else { BEAM },
                true,
            );
            if house {
                slab(
                    mesh,
                    c,
                    along,
                    out,
                    d.sill - 0.2,
                    d.size.x / 2.0 + 0.2,
                    0.5,
                    0.2,
                    SILL_STONE,
                );
            }
        }
        self.beams(mesh);
        let trim = pick(&TRIM, roll(b, 25));
        for roof in &self.roofs {
            let look = &self.looks[roof.part];
            if look.kind == BuildingKind::Carport {
                continue;
            }
            roof.drawn.edges(mesh, roof.normal, trim);
            if look.lived_in() && roof.normal.y < 0.97 {
                gutters(mesh, &roof.drawn);
            }
        }
        self.roof_details(mesh);
    }

    /// A bar on a wall from (u, y) `a` to `b`, `t` wide, `lift` off it.
    fn bar(mesh: &mut FlatMesh, wall: &Wall, a: Vec2, b: Vec2, t: f32, color: [f32; 4], lift: f32) {
        let n3 = wall.out.extend(0.0).xzy();
        let p = |q: Vec2| at(wall.start + wall.along * q.x + wall.out * lift, q.y);
        let (pa, pb) = (p(a), p(b));
        let d = (pb - pa).normalize_or_zero();
        let across = n3.cross(d).normalize_or_zero() * t / 2.0;
        quad(
            mesh,
            [pa - across, pb - across, pb + across, pa + across],
            color,
            n3,
        );
    }

    /// Dark beams over the walls, clipped to each wall: sills and plates at each floor,
    /// posts about a metre apart (between the windows), braces at the ends: on the parts
    /// half-timbered.
    fn beams(&self, mesh: &mut FlatMesh) {
        const T: f32 = 0.18;
        for (k, wall) in self.walls.iter().enumerate() {
            if !self.looks[wall.part].timbered {
                continue;
            }
            let (floor, storey) = self.floors[wall.part];
            let top = wall.poly.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            let bands: Vec<(f32, f32)> = (0..20)
                .map(|s| (floor + s as f32 * storey, floor + (s + 1) as f32 * storey))
                .take_while(|b| b.0 < top - 0.3)
                .collect();
            for (s, &(y0, _)) in bands.iter().enumerate() {
                let y = y0 + if s == 0 { 0.2 } else { 0.0 };
                for (u0, u1) in spans(&wall.poly, y, false) {
                    Self::bar(
                        mesh,
                        wall,
                        Vec2::new(u0, y),
                        Vec2::new(u1, y),
                        T,
                        BEAM,
                        0.04,
                    );
                }
            }
            let posts = (wall.length / 1.3).round().max(2.0) as usize;
            for &(y0, y1) in &bands {
                for i in 0..=posts {
                    let u = (wall.length * i as f32 / posts as f32)
                        .clamp(T / 2.0, wall.length - T / 2.0);
                    let blocked = self.windows.iter().any(|w| {
                        w.wall == k
                            && (w.along - u).abs() < w.size.x / 2.0 + T
                            && w.sill < y1
                            && w.sill + w.size.y > y0
                    });
                    if blocked {
                        continue;
                    }
                    for (v0, v1) in spans(&wall.poly, u, true) {
                        let (a, b) = (v0.max(y0), v1.min(y1));
                        if b - a > 0.3 {
                            Self::bar(mesh, wall, Vec2::new(u, a), Vec2::new(u, b), T, BEAM, 0.04);
                        }
                    }
                }
                // Braces from the ends' posts, where the wall is whole over the storey.
                for (u, dir) in [(0.1, 1.0), (wall.length - 0.1, -1.0)] {
                    let (a, b) = (Vec2::new(u, y0 + 0.2), Vec2::new(u + dir * 1.0, y1 - 0.2));
                    if inside_ring(&wall.poly, a) && inside_ring(&wall.poly, b) {
                        Self::bar(mesh, wall, a, b, T, BEAM, 0.04);
                    }
                }
            }
        }
    }

    /// The roof face the solar panels lie on (facing `south` best, of some size), as a
    /// `RoofFace`: its eave level along `across`, the widest stretch along it that the
    /// face holds from `T0` to `T1` of the way up. `None` for flat roofs.
    pub(super) fn sun_face(&self, south: Vec2) -> Option<RoofFace> {
        let face = (self.roofs.iter())
            .filter(|r| (0.2..0.97).contains(&r.normal.y) && face_area(r) > 8.0)
            .max_by(|a, b| {
                let score = |r: &Roof| {
                    r.normal.xz().normalize_or_zero().dot(south) * 10.0 + face_area(r).sqrt()
                };
                score(a).total_cmp(&score(b))
            })?;
        let across = face.normal.xz().normalize_or_zero();
        let axis = across.perp();
        let centre0 = face.points[0].xz();
        let s: Vec<f32> = face
            .points
            .iter()
            .map(|p| (p.xz() - centre0).dot(across))
            .collect();
        let (lo, hi) = s
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        let y0 = face.points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let y1 = face.points.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        // In (along the axis, t of the way up) the face's polygon; its widest stretch held
        // over the panels' rows.
        let poly: Vec<Vec2> = (face.points.iter().zip(&s))
            .map(|(p, s)| Vec2::new((p.xz() - centre0).dot(axis), (hi - s) / (hi - lo).max(1e-3)))
            .collect();
        let widest = |t: f32| {
            spans(&poly, t, false)
                .into_iter()
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        };
        let (mut a0, mut a1) = (f32::MIN, f32::MAX);
        for t in [0.1, 0.3, 0.5, 0.7, 0.9] {
            let (u0, u1) = widest(t)?;
            (a0, a1) = (a0.max(u0), a1.min(u1));
        }
        if a1 - a0 < 1.5 {
            return None;
        }
        let mid = (a0 + a1) / 2.0;
        Some(RoofFace {
            centre: centre0 + axis * mid,
            axis,
            across,
            out: 1.0,
            eave: hi,
            top: lo,
            y0,
            rise: y1 - y0,
            half_l: (a1 - a0) / 2.0,
            hip: 0.0,
        })
    }

    /// A flat roof's rectangle and level, for panels in rows: the biggest flat face's.
    pub(super) fn flat_roof(&self) -> Option<(Footprint, f32)> {
        let face = (self.roofs.iter())
            .filter(|r| r.normal.y >= 0.97)
            .max_by(|a, b| face_area(a).total_cmp(&face_area(b)))?;
        let outline: Vec<Vec2> = face.points.iter().map(|p| p.xz()).collect();
        let y = face.points.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        Footprint::fit(&outline).map(|f| (f, y))
    }

    /// The middle of its footprint (the first part's first ring's points).
    pub(super) fn centre(&self) -> Vec2 {
        let ring = &self.shape.parts[0].footprint[0];
        ring.iter().copied().sum::<Vec2>() / ring.len() as f32
    }
}

/// A shape's collision boxes: each part's footprint covered (`cover`), from below the
/// lowest ground under it to its highest point.
///
/// A carport's: its posts, and its roof over them (a car drives in under it).
pub fn solids(terrain: &Terrain, shape: &Shape) -> Vec<Upright> {
    let mut out = Vec::new();
    for part in &shape.parts {
        let placed = place(terrain, part);
        let open = part.kind == BuildingKind::Carport;
        if open {
            let at = super::posts(&part.footprint, |_, _| true);
            out.extend(at.into_iter().map(|center| Upright {
                center,
                half: Vec2::splat(POST),
                bottom: placed.low,
                top: placed.eave,
                angle: 0.0,
            }));
        }
        let bottom = if open {
            placed.eave - ROOF_BOARD
        } else {
            placed.low
        };
        out.extend(
            cover(&part.footprint)
                .into_iter()
                .map(|(center, half, angle)| Upright {
                    center,
                    half,
                    bottom,
                    top: placed.top,
                    angle,
                }),
        );
    }
    out
}

/// A part's heights on the game's ground.
fn place(terrain: &Terrain, part: &ShapePart) -> Placed {
    let first = &part.footprint[0];
    let ground = |p: Vec2| terrain.sample(p.x, p.y).0;
    let base = first.iter().map(|&p| ground(p)).sum::<f32>() / first.len() as f32;
    // The lowest ground under the walls: at every point and every few metres between.
    let mut lowest = f32::MAX;
    for ring in &part.footprint {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let n = (a.distance(b) / 4.0).ceil().max(1.0) as usize;
            for k in 0..n {
                lowest = lowest.min(ground(a.lerp(b, k as f32 / n as f32)));
            }
        }
    }
    let roof_points = part.faces.iter().filter(|f| f.roof).flat_map(|f| &f.points);
    let eave = roof_points.clone().map(|p| p.y).fold(f32::MAX, f32::min);
    let top = (part.faces.iter().flat_map(|f| &f.points))
        .map(|p| p.y)
        .fold(f32::MIN, f32::max);
    Placed {
        base,
        low: lowest.min(base + part.ground) - 0.3,
        ground: base + part.ground,
        eave: base
            + if eave.is_finite() && eave < f32::MAX {
                eave
            } else {
                top
            },
        top: base + top,
    }
}

fn ring_area(ring: &[Vec2]) -> f32 {
    let n = ring.len();
    ((0..n)
        .map(|i| ring[i].perp_dot(ring[(i + 1) % n]))
        .sum::<f32>()
        / 2.0)
        .abs()
}

fn face_area(r: &Roof) -> f32 {
    newell(&r.points).length() / 2.0
}

/// A footprint covered by boxes, for collisions, all inside it (but at sharp corners): a
/// box along each wall (`WALL` thick), and inside them slabs cut across one of its longest
/// edges' directions at every corner, each slab's stretch held all across it in a box;
/// slabs whose ends differ by more than half `COVER` halved, neighbours alike within that
/// merged. An L's yard stays free. Each box: its middle, half its length and width, its
/// angle (from x towards z).
pub fn cover(rings: &[Vec<Vec2>]) -> Vec<(Vec2, Vec2, f32)> {
    const MOST: usize = 64;
    // Cut across the longest edges' directions (a few that differ) or along them, the
    // one needing the fewest boxes.
    let outer = &rings[0];
    let n = outer.len();
    let mut edges: Vec<Vec2> = (0..n).map(|i| outer[(i + 1) % n] - outer[i]).collect();
    edges.sort_by(|a, b| b.length_squared().total_cmp(&a.length_squared()));
    let mut axes: Vec<Vec2> = Vec::new();
    for e in edges {
        let d = e.normalize_or(Vec2::X);
        let apart = |a: &Vec2| {
            let c = a.dot(d).abs();
            c < 0.996 && c > 0.087
        };
        if axes.iter().all(apart) {
            axes.push(d);
        }
        if axes.len() == 3 {
            break;
        }
    }
    // Each either way: slabs cut along a steep slanted wall make a staircase.
    let axis = (axes.iter().flat_map(|&a| [a, a.perp()]))
        .min_by_key(|&a| cover_within(rings, a, COVER).len())
        .unwrap_or(Vec2::X);
    let mut tolerance = COVER;
    let mut boxes = loop {
        let boxes = cover_within(rings, axis, tolerance);
        if boxes.len() <= MOST || tolerance > 2.0 {
            break boxes;
        }
        tolerance *= 2.0;
    };
    boxes.extend(walls(rings, (tolerance + 0.15).max(WALL)));
    boxes
}

/// The walls' boxes are this thick (m) at least, inside the footprint along each wall.
const WALL: f32 = 0.45;

/// A box along each edge of the footprint, `thick` into it (less where it's thinner),
/// shortened at sharp corners so it stays inside: the walls cars meet are the real ones.
fn walls(rings: &[Vec<Vec2>], thick: f32) -> Vec<(Vec2, Vec2, f32)> {
    let mut out = Vec::new();
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let length = a.distance(b);
            if length < 0.2 {
                continue;
            }
            let along = (b - a) / length;
            let mid = (a + b) / 2.0;
            let inward = if inside(rings, mid + along.perp() * 0.05) {
                along.perp()
            } else {
                -along.perp()
            };
            let mut t = thick;
            while t > 0.1 && !inside(rings, mid + inward * (t - 0.02)) {
                t /= 2.0;
            }
            // Sharp corners: the box's inner corner would poke out of the next wall.
            let cut = |other: Vec2| {
                let c = along.dot((other).normalize_or_zero()).clamp(-1.0, 1.0);
                // The corner's angle between this wall and the other (from the corner).
                let angle = maths::acos(c);
                if angle < std::f32::consts::FRAC_PI_2 - 0.01 {
                    (t / maths::tan(angle).max(0.05)).min(length / 2.0)
                } else {
                    0.0
                }
            };
            // At an inner corner the box runs on past it (into the house) by its thickness.
            let reflex = |p: Vec2| inside(rings, p) && inside(rings, p + inward * t * 0.4);
            let start = if reflex(a - along * t * 0.6 + inward * t * 0.3) {
                -t
            } else {
                cut(ring[(i + n - 1) % n] - a)
            };
            let end = if reflex(b + along * t * 0.6 + inward * t * 0.3) {
                -t
            } else {
                cut(-(ring[(i + 2) % n] - b))
            };
            let (p, q) = (a + along * start, b - along * end);
            if p.distance(q) < 0.1 {
                continue;
            }
            out.push((
                (p + q) / 2.0 + inward * t / 2.0,
                Vec2::new(p.distance(q) / 2.0, t / 2.0),
                along.to_angle(),
            ));
        }
    }
    out
}

/// A slab across a footprint: from u to u, its stretches across.
type Slab = (f32, f32, Vec<(f32, f32)>);

/// The slabs' boxes keep within this of the footprint's walls (m; the walls' boxes cover the
/// rest).
pub const COVER: f32 = 0.3;

fn cover_within(rings: &[Vec<Vec2>], axis: Vec2, tolerance: f32) -> Vec<(Vec2, Vec2, f32)> {
    let outer = &rings[0];
    let perp = axis.perp();
    // Off the first point (f32 keeps centimetres far from the origin poorly).
    let origin = outer[0];
    let local: Vec<Vec<Vec2>> = (rings.iter())
        .map(|r| {
            r.iter()
                .map(|&p| Vec2::new((p - origin).dot(axis), (p - origin).dot(perp)))
                .collect()
        })
        .collect();
    // Stretches across (v) at u: every ring's crossings, paired.
    let at = |u: f32| -> Vec<(f32, f32)> {
        let mut cuts: Vec<f32> = Vec::new();
        for r in &local {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if (a.x > u) != (b.x > u) {
                    cuts.push(a.y + (u - a.x) / (b.x - a.x) * (b.y - a.y));
                }
            }
        }
        cuts.sort_by(f32::total_cmp);
        cuts.as_chunks::<2>()
            .0
            .iter()
            .map(|c| (c[0], c[1]))
            .collect()
    };
    let mut breaks: Vec<f32> = local.iter().flatten().map(|p| p.x).collect();
    breaks.sort_by(f32::total_cmp);
    // Corners within a centimetre of each other are one break: every corner lies at most
    // `JOIN` past its slab's start.
    const JOIN: f32 = 0.01;
    breaks.dedup_by(|a, b| (*a - *b).abs() < JOIN);
    // Slabs: (u0, u1, stretches as the hull over the slab).
    let mut slabs: Vec<Slab> = Vec::new();
    // Which slabs come of halving (no slivers: they hold no corner).
    let mut halved: Vec<bool> = Vec::new();
    let mut todo: Vec<(f32, f32, u32)> =
        (breaks.windows(2)).map(|w| (w[0], w[1], 0)).rev().collect();
    while let Some((u0, u1, depth)) = todo.pop() {
        // Sampled past the corners at the start and just before the end.
        let (a, b) = if u1 - u0 > 2.0 * JOIN {
            (u0 + 1.05 * JOIN, u1 - 0.05 * JOIN)
        } else {
            ((u0 + u1) / 2.0, (u0 + u1) / 2.0)
        };
        let (s0, s1) = (at(a), at(b));
        if s0.len() != s1.len() {
            if depth < 6 {
                let m = (u0 + u1) / 2.0;
                todo.push((m, u1, depth + 1));
                todo.push((u0, m, depth + 1));
            } else {
                // A corner within a sliver: both ends' stretches.
                slabs.push((u0, u1, s0));
                halved.push(false);
                slabs.push((u0, u1, s1));
                halved.push(false);
            }
            continue;
        }
        if s0.is_empty() {
            continue;
        }
        let off = (s0.iter().zip(&s1))
            .map(|(a, b)| (a.0 - b.0).abs().max((a.1 - b.1).abs()))
            .fold(0.0, f32::max);
        if off > tolerance / 2.0 && depth < 8 {
            let m = (u0 + u1) / 2.0;
            todo.push((m, u1, depth + 1));
            todo.push((u0, m, depth + 1));
            continue;
        }
        // What the slab holds all across (its walls' boxes cover the rest).
        let held = (s0.iter().zip(&s1))
            .map(|(a, b)| (a.0.max(b.0), a.1.min(b.1)))
            .collect();
        slabs.push((u0, u1, held));
        halved.push(depth > 0);
    }
    // Slivers (a slanted wall's end, narrower than `SLIVER`) go into a neighbour whose
    // stretches theirs hold: it then covers them, still inside the footprint.
    const SLIVER: f32 = 0.1;
    let holds = |big: &[(f32, f32)], small: &[(f32, f32)]| {
        big.len() == small.len()
            && (big.iter().zip(small)).all(|(b, s)| b.0 <= s.0 + 1e-3 && b.1 >= s.1 - 1e-3)
    };
    let mut k = 0;
    while k < slabs.len() {
        if slabs[k].1 - slabs[k].0 < SLIVER && slabs.len() > 1 && !halved[k] {
            let (u0, u1) = (slabs[k].0, slabs[k].1);
            let next = (k + 1 < slabs.len() && (slabs[k + 1].0 - u1).abs() < 0.03)
                .then_some(k + 1)
                .filter(|&j| holds(&slabs[k].2, &slabs[j].2));
            let before = (k > 0 && (slabs[k - 1].1 - u0).abs() < 0.03)
                .then(|| k - 1)
                .filter(|&j| holds(&slabs[k].2, &slabs[j].2));
            if let Some(j) = next {
                slabs[j].0 = u0;
                slabs.remove(k);
                halved.remove(k);
                continue;
            } else if let Some(j) = before {
                slabs[j].1 = u1;
                slabs.remove(k);
                halved.remove(k);
                continue;
            }
        }
        k += 1;
    }
    // Neighbouring slabs alike merged: a stretch's ends wander `tolerance` at most.
    let mut out = Vec::new();
    let mut k = 0;
    while k < slabs.len() {
        let (u0, mut u1, first) = slabs[k].clone();
        let mut range: Vec<((f32, f32), (f32, f32))> =
            first.iter().map(|&(a, b)| ((a, a), (b, b))).collect();
        let mut j = k + 1;
        while j < slabs.len() && (slabs[j].0 - u1).abs() < 0.03 && slabs[j].2.len() == range.len() {
            let widened: Vec<((f32, f32), (f32, f32))> = (range.iter().zip(&slabs[j].2))
                .map(|(&((lo0, lo1), (hi0, hi1)), &(a, b))| {
                    ((lo0.min(a), lo1.max(a)), (hi0.min(b), hi1.max(b)))
                })
                .collect();
            if widened
                .iter()
                .any(|(lo, hi)| lo.1 - lo.0 > tolerance / 2.0 || hi.1 - hi.0 > tolerance / 2.0)
            {
                break;
            }
            range = widened;
            u1 = slabs[j].1;
            j += 1;
        }
        for ((_, lo), (hi, _)) in range {
            if hi - lo < 0.05 {
                continue;
            }
            let centre = origin + axis * (u0 + u1) / 2.0 + perp * (lo + hi) / 2.0;
            out.push((
                centre,
                Vec2::new((u1 - u0) / 2.0, (hi - lo) / 2.0),
                axis.to_angle(),
            ));
        }
        k = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_box(b: &(Vec2, Vec2, f32), p: Vec2) -> bool {
        let d = Vec2::from_angle(-b.2).rotate(p - b.0);
        d.x.abs() <= b.1.x + 1e-3 && d.y.abs() <= b.1.y + 1e-3
    }

    fn distance(rings: &[Vec<Vec2>], p: Vec2) -> f32 {
        let mut best = f32::MAX;
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                best = best.min(p.distance(a + (b - a) * t));
            }
        }
        best
    }

    /// How a footprint's boxes fit it: whether every point of it is covered, and how far
    /// the boxes reach out of it at most (m), sampled every `step`.
    fn fit(rings: &[Vec<Vec2>], boxes: &[(Vec2, Vec2, f32)], step: f32) -> (bool, f32) {
        let (lo, hi) = (rings.iter().flatten()).fold((Vec2::MAX, Vec2::MIN), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });
        let (lo, hi) = (lo - Vec2::splat(2.0), hi + Vec2::splat(2.0));
        let (mut covered, mut out) = (true, 0.0f32);
        let mut y = lo.y;
        while y < hi.y {
            let mut x = lo.x;
            while x < hi.x {
                let p = Vec2::new(x, y);
                let boxed = boxes.iter().any(|b| in_box(b, p));
                if inside(rings, p) {
                    if !(boxed || distance(rings, p) < 0.5) {
                        if covered {
                            println!("UNCOVERED {p} {:.3}", distance(rings, p));
                        }
                        covered = false;
                    }
                } else if boxed {
                    out = out.max(distance(rings, p));
                }
                x += step;
            }
            y += step;
        }
        (covered, out)
    }

    /// An L's and a U's boxes cover them and leave their yards free; a slanted footprint
    /// is covered within `COVER`.
    #[test]
    fn boxes_follow_a_footprint() {
        let v =
            |p: &[(f32, f32)]| vec![p.iter().map(|&(x, y)| Vec2::new(x, y)).collect::<Vec<_>>()];
        let l = v(&[
            (0.0, 0.0),
            (30.0, 0.0),
            (30.0, 10.0),
            (10.0, 10.0),
            (10.0, 30.0),
            (0.0, 30.0),
        ]);
        let u = v(&[
            (0.0, 0.0),
            (40.0, 0.0),
            (40.0, 30.0),
            (30.0, 30.0),
            (30.0, 10.0),
            (10.0, 10.0),
            (10.0, 30.0),
            (0.0, 30.0),
        ]);
        for (rings, yard) in [(&l, Vec2::new(20.0, 20.0)), (&u, Vec2::new(20.0, 20.0))] {
            let boxes = cover(rings);
            assert!(boxes.len() <= 3 + rings[0].len(), "{boxes:?}");
            assert!(!boxes.iter().any(|b| in_box(b, yard)));
            let (covered, out) = fit(rings, &boxes, 0.25);
            assert!(covered && out < 0.01, "{out}");
        }
        // A trapezoid turned a little, and a ring round a courtyard.
        let turned: Vec<Vec<Vec2>> = v(&[(0.0, 0.0), (20.0, 0.0), (16.0, 9.0), (3.0, 9.0)])
            .into_iter()
            .map(|r| {
                r.into_iter()
                    .map(|p| Vec2::from_angle(0.4).rotate(p))
                    .collect()
            })
            .collect();
        let ring = vec![
            l[0].clone(),
            vec![
                Vec2::new(2.0, 2.0),
                Vec2::new(6.0, 2.0),
                Vec2::new(6.0, 6.0),
                Vec2::new(2.0, 6.0),
            ],
        ];
        for rings in [&turned, &ring] {
            let boxes = cover(rings);
            let (covered, out) = fit(rings, &boxes, 0.2);
            assert!(
                covered && out <= COVER + 0.05,
                "{out}, {} boxes",
                boxes.len()
            );
        }
        assert!(!cover(&ring).iter().any(|b| in_box(b, Vec2::new(4.0, 4.0))));
    }

    /// Every survey shape of Gerach: its boxes cover its footprint and reach out of it by
    /// `COVER` (or twice that, for the few needing too many boxes) at most; the houses
    /// sit on the ground (walls' feet below the lowest ground under them, the survey's
    /// ground near the game's), and the boxes are few.
    #[test]
    fn gerachs_shapes_are_solid_and_on_the_ground() {
        let terrain = Terrain::baked();
        let (mut parts, mut boxes, mut loose, mut worst, mut off) = (0, 0, 0, 0.0f32, Vec::new());
        let mut buried = 0;
        for shape in terrain.shapes.iter() {
            for part in &shape.parts {
                parts += 1;
                let cover = cover(&part.footprint);
                boxes += cover.len();
                let (covered, out) = fit(&part.footprint, &cover, 0.5);
                assert!(covered, "{:?} {:?}", part.footprint, cover);
                worst = worst.max(out);
                loose += usize::from(out > COVER + 0.3);
                let placed = place(&terrain, part);
                let mut highest = f32::MIN;
                for p in part.footprint.iter().flatten() {
                    let ground = terrain.sample(p.x, p.y).0;
                    highest = highest.max(ground);
                    assert!(
                        placed.low < ground - 0.29,
                        "{p}: feet {} over {ground}",
                        placed.low
                    );
                }
                buried += usize::from(placed.top < highest + 1.5);
                off.push((placed.ground - placed.base).abs());
            }
        }
        off.sort_by(f32::total_cmp);
        let median = off[off.len() / 2];
        let p99 = off[off.len() * 99 / 100];
        println!(
            "{parts} parts, {boxes} boxes ({:.2} a part), {loose} reaching out farther than {:.1} m (at most {worst:.2} m); the survey's ground off the game's: median {median:.2} m, 99 % within {p99:.2} m",
            boxes as f32 / parts as f32,
            COVER + 0.3
        );
        println!("{buried} parts reach less than 1.5 m over the highest ground under them");
        assert!(loose * 100 < parts, "{loose} of {parts}");
        assert!(buried * 100 < parts, "{buried} of {parts}");
        assert!(boxes < parts * 20, "{boxes} boxes");
        assert!(median < 0.5 && p99 < 3.0, "{median} {p99}");
    }
}
