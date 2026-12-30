//! Fences, walls, hedges and guard rails from the map's barriers (gates are gaps, cut out
//! by the bake). Drawn in pieces with the other objects of their chunk, and solid: each
//! piece is a box in the obstacle grid (`obstacles.rs`).

use bevy::prelude::*;

use crate::terrain::{FlatMesh, Terrain};

/// Longest piece (m): the ground is sampled at both ends, and the bigger posts stand this
/// far apart at most.
const PIECE: f32 = 2.5;
/// Collision boxes are at least this thick (m), so a fast car can't slip through.
pub(crate) const SOLID: f32 = 0.3;
/// Closed fences at least this tall cast shadows (m, `FenceKind::casts`).
const CASTS: f32 = 1.5;
/// Walls, hedges and panels reach this far into the ground (m), so slopes show no gap.
pub(crate) const FOOTING: f32 = 0.3;
/// A low wall under its fence is this high (m).
pub(crate) const LOW_WALL: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceKind {
    /// Wooden posts and two rails.
    Rails,
    /// Thin metal posts and rails (railings, mesh and wire fences).
    Metal,
    /// Closed boards or panels.
    Panel,
    Wall,
    Hedge,
    GuardRail,
    /// An old farmyard's masonry wall towards the street, a post beside its gate, a leaf of
    /// the gate or the door beside it: drawn with the houses (`buildings::yard`), in the
    /// colours of the house and the barn they belong to (`Fence::home`).
    YardWall,
    Post,
    Leaf,
    /// A low wall with a fence on it, before an old home's front garden.
    LowWall,
}

/// The house and the barn a wall belongs to (their ids), the house's age, whether they
/// stand in an old core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Home {
    pub house: u64,
    pub barn: u64,
    pub age: Option<crate::buildings::Age>,
    pub core: bool,
}

impl Home {
    /// How long one is in the files.
    pub const BYTES: usize = 17;

    /// As the files have it: the two ids, a byte of the age (`format::looks`; plus 128: in
    /// an old core).
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let id = |k: usize| Some(u64::from_le_bytes(bytes.get(k..k + 8)?.try_into().ok()?));
        let last = *bytes.get(16)?;
        Some(Self {
            house: id(0)?,
            barn: id(8)?,
            age: crate::buildings::Age::from_byte(last & 0x7f)?,
            core: last & 0x80 != 0,
        })
    }
}

impl FenceKind {
    /// The kind a baked file's byte stands for, if any.
    pub fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Rails,
            Self::Metal,
            Self::Panel,
            Self::Wall,
            Self::Hedge,
            Self::GuardRail,
            Self::YardWall,
            Self::Post,
            Self::Leaf,
            Self::LowWall,
        ]
        .get(usize::from(byte))
        .copied()
    }

    /// Whether one this tall casts a shadow: closed ones (boards, walls, hedges) from
    /// `CASTS` up; lower ones and the open ones (rails, metal, guard rails) are too thin or
    /// low for their shadow to show, so they stay out of the shadow pass.
    pub fn casts(self, height: f32) -> bool {
        matches!(self, Self::Panel | Self::Wall | Self::Hedge) && height >= CASTS
    }

    /// Whether it's too thin to see from afar: rails and metal fences (their posts and
    /// rails are a few centimetres, below a pixel a couple of hundred metres off), drawn
    /// only near (`scenery::FINE_RANGE`). Guard rails are drawn as far as the land.
    pub fn fine(self) -> bool {
        matches!(self, Self::Rails | Self::Metal | Self::LowWall)
    }

    /// Whether the files say whose it is (`Fence::home`).
    pub fn owned(self) -> bool {
        self.yard() || self == Self::LowWall
    }

    /// Whether it's of a closed farmyard's front.
    pub fn yard(self) -> bool {
        matches!(self, Self::YardWall | Self::Post | Self::Leaf)
    }

    /// How thick it is (m).
    fn thickness(self) -> f32 {
        crate::terrain::format::fence::THICK[self as usize] as f32
    }
}

#[derive(Clone)]
pub struct Fence {
    pub kind: FenceKind,
    /// Made by the bake (a plot's border, a front garden's fence, a field's hedge), not
    /// mapped.
    pub generated: bool,
    /// Height above the ground (m).
    pub height: f32,
    /// How thick it is (m; 0: its kind's, `FenceKind::thickness`): a hedge of the survey's
    /// its own.
    pub width: f32,
    pub points: Vec<Vec2>,
    /// Whose it is, for the kinds that take its colours (`FenceKind::owned`).
    pub home: Option<Home>,
}

/// A closed farmyard's gate.
pub struct Gate {
    /// Its middle, the way in (unit; a shut one's either way).
    pub at: Vec2,
    pub inward: Vec2,
    pub shut: bool,
}

/// The farmyards' gates: two leaves, one listed after the other (a door beside one is a
/// single one, thinner).
pub fn gates(fences: &[Fence]) -> Vec<Gate> {
    let leaf = |f: &Fence| f.kind == FenceKind::Leaf && f.width > 0.09;
    (fences.windows(2))
        .filter(|w| leaf(&w[0]) && leaf(&w[1]))
        .filter(|w| w[0].points[0].distance(w[1].points[0]) < 5.0)
        .map(|w| {
            let (a, b) = (&w[0].points, &w[1].points);
            let way = (b[0] - a[0]).normalize().perp();
            Gate {
                at: (a[0] + b[0]) / 2.0,
                inward: way
                    * if (a[1] - a[0]).dot(way) < 0.0 {
                        -1.0
                    } else {
                        1.0
                    },
                shut: a[1].distance(b[1]) < 0.3,
            }
        })
        .collect()
}

impl Gate {
    /// Whether `p` is on the way a car takes straight in through an open one.
    pub fn way_in(&self, p: Vec2) -> bool {
        let from = p - self.at;
        !self.shut && from.dot(self.inward).abs() < 6.3 && from.dot(self.inward.perp()).abs() < 1.4
    }
}

impl Fence {
    /// How thick it is (m).
    pub fn thickness(&self) -> f32 {
        if self.width > 0.0 {
            self.width
        } else {
            self.kind.thickness()
        }
    }
}

/// A straight piece of a fence, with a post at its start (and at its end if it's the
/// last).
#[derive(Clone, Copy)]
pub struct Piece {
    pub fence: usize,
    pub a: Vec2,
    pub b: Vec2,
    pub last: bool,
}

/// A fence in pieces at most `PIECE` long (the guard rail's posts 2 m apart).
pub fn pieces(fence: &Fence, index: usize) -> Vec<Piece> {
    let longest = if fence.kind == FenceKind::GuardRail {
        2.0
    } else {
        PIECE
    };
    let mut out = Vec::new();
    for w in fence.points.windows(2) {
        let steps = (w[0].distance(w[1]) / longest).ceil().max(1.0) as usize;
        for k in 0..steps {
            out.push(Piece {
                fence: index,
                a: w[0].lerp(w[1], k as f32 / steps as f32),
                b: w[0].lerp(w[1], (k + 1) as f32 / steps as f32),
                last: false,
            });
        }
    }
    if let Some(last) = out.last_mut() {
        last.last = true;
    }
    out
}

/// A guard rail's collision boxes join its pieces (2 m) this many at most (6 m), in runs
/// of this many from its start (`runs`): a run's boxes are made of its own posts alone, so
/// every group making one makes the same. No more: a box touches a car in one contact
/// (`Obb::contact`), and a car glancing off a rail of boxes longer than itself moved
/// otherwise than along the pieces: with 16 m boxes it stopped dead at the next box's
/// end, with 8 m ones it bounced off; with 6 m ones it slides as along the pieces
/// (`a_car_slides_along_a_joined_guard_rail_as_along_its_pieces`).
pub(crate) const JOINED: usize = 3;
/// Pieces join only while every post of the box lies this close (m) to its middle line: the
/// box (`SOLID` thick) then still holds the drawn rail (0.12 m) with room on both sides at
/// every post, so a car scraping along meets one flat face, no piece's end to catch on and
/// no gap.
const STRAIGHT: f32 = 0.03;
/// Pieces join only while their posts' ground differs by at most this (m): a box's top
/// (its highest post's ground plus the height) stands at most this above the rail at any
/// post, its bottom (half a metre under the lowest) as much lower; a single piece on a
/// 2.5 % slope is off by as much.
const LEVEL: f32 = 0.05;

/// The runs of a fence's `count` pieces (`pieces`) whose boxes are made together
/// (`solids`): a guard rail's `JOINED` at a time, any other fence's one by one.
pub fn runs(fence: &Fence, count: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    let n = if fence.kind == FenceKind::GuardRail {
        JOINED
    } else {
        1
    };
    (0..count).step_by(n).map(move |s| s..(s + n).min(count))
}

/// The boxes for collisions of a run of a fence's pieces (`runs`), into `out`: a piece's
/// own (`solid`), but a guard rail's consecutive pieces joined into one box while
/// straight and level enough (`STRAIGHT`, `LEVEL`). Each post's ground is found once
/// (`last`: a post's ground found before, as the run before ended; returned: the run's
/// last post's).
pub fn solids(
    terrain: &Terrain,
    fence: &Fence,
    pieces: &[Piece],
    mut last: Option<(Vec2, f32)>,
    out: &mut Vec<crate::physics::collision::Upright>,
) -> Option<(Vec2, f32)> {
    // The ground at each piece's ends (a piece mostly starts where the one before ended).
    let mut ends: Vec<(f32, f32)> = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let ya = match last {
            Some((p, y)) if p == piece.a => y,
            _ => ground(terrain, piece.a),
        };
        let yb = ground(terrain, piece.b);
        last = Some((piece.b, yb));
        ends.push((ya, yb));
    }
    let mut s = 0;
    while s < pieces.len() {
        let mut e = s + 1;
        if fence.kind == FenceKind::GuardRail {
            while e < pieces.len() && joins(&pieces[s..=e], &ends[s..=e]) {
                e += 1;
            }
        }
        if e == s + 1 {
            out.push(solid_on(fence, &pieces[s], ends[s].0, ends[s].1));
        } else {
            let (low, high) = (ends[s..e].iter())
                .fold((f32::MAX, f32::MIN), |(lo, hi), &(a, b)| {
                    (lo.min(a).min(b), hi.max(a).max(b))
                });
            let (a, b) = (pieces[s].a, pieces[e - 1].b);
            out.push(crate::physics::collision::Upright {
                center: (a + b) / 2.0,
                half: Vec2::new(a.distance(b) / 2.0, fence.thickness().max(SOLID) / 2.0),
                bottom: low - 0.5,
                top: high + fence.height,
                angle: (b - a).normalize_or(Vec2::X).to_angle(),
            });
        }
        s = e;
    }
    last
}

/// Whether consecutive pieces `pieces` (with the ground at their ends) make one box:
/// every post within `STRAIGHT` of the line from the first to the last, each piece going
/// on along it, the ground within `LEVEL`.
fn joins(pieces: &[Piece], ends: &[(f32, f32)]) -> bool {
    let (a, b) = (pieces[0].a, pieces[pieces.len() - 1].b);
    let Some(axis) = (b - a).try_normalize() else {
        return false;
    };
    let straight = pieces.iter().all(|piece| {
        (piece.b - piece.a).dot(axis) > 0.0
            && [piece.a, piece.b]
                .iter()
                .all(|&p| (p - a).perp_dot(axis).abs() <= STRAIGHT)
    });
    let (low, high) = (ends.iter()).fold((f32::MAX, f32::MIN), |(lo, hi), &(a, b)| {
        (lo.min(a).min(b), hi.max(a).max(b))
    });
    straight && high - low <= LEVEL
}

/// A fence piece's box for collisions: from below the ground to its top, at least
/// `SOLID` thick.
pub fn solid(
    terrain: &Terrain,
    fence: &Fence,
    piece: &Piece,
) -> crate::physics::collision::Upright {
    solid_on(
        fence,
        piece,
        ground(terrain, piece.a),
        ground(terrain, piece.b),
    )
}

/// `solid` with the ground at the piece's ends given (`ya`, `yb`: `ground`'s).
pub(crate) fn solid_on(
    fence: &Fence,
    piece: &Piece,
    ya: f32,
    yb: f32,
) -> crate::physics::collision::Upright {
    let axis = (piece.b - piece.a).normalize_or(Vec2::X);
    crate::physics::collision::Upright {
        center: (piece.a + piece.b) / 2.0,
        half: Vec2::new(
            piece.a.distance(piece.b) / 2.0,
            fence.thickness().max(SOLID) / 2.0,
        ),
        bottom: ya.min(yb) - 0.5,
        top: ya.max(yb) + fence.height,
        angle: axis.to_angle(),
    }
}

/// The ground a fence stands on: beneath any bridge, the road where there is one.
pub(crate) fn ground(terrain: &Terrain, p: Vec2) -> f32 {
    terrain.sample(p.x, p.y).0
}

const WOOD: [f32; 4] = [0.42, 0.31, 0.20, 1.0];
const BOARDS: [f32; 4] = [0.50, 0.38, 0.25, 1.0];
const METAL: [f32; 4] = [0.50, 0.52, 0.53, 1.0];
const IRON: [f32; 4] = [0.09, 0.10, 0.10, 1.0];
const STEEL: [f32; 4] = [0.72, 0.74, 0.76, 1.0];
const STONE: [f32; 4] = [0.66, 0.63, 0.57, 1.0];
const LEAVES: [f32; 4] = [0.22, 0.36, 0.17, 1.0];

/// The fences by the chunks their pieces' middles are in (a chunk's pieces are cut again
/// when it's built: cheap, and far smaller than keeping them).
pub struct Fences {
    by_chunk: Vec<Vec<u32>>,
}

impl Fences {
    pub fn new(terrain: &Terrain) -> Self {
        let mut by_chunk: Vec<Vec<u32>> = vec![Vec::new(); terrain.chunk_count()];
        for (i, fence) in terrain.fences.iter().enumerate() {
            for piece in pieces(fence, i) {
                let fences = &mut by_chunk[terrain.chunk_at((piece.a + piece.b) / 2.0)];
                if fences.last() != Some(&(i as u32)) {
                    fences.push(i as u32);
                }
            }
        }
        for fences in &mut by_chunk {
            fences.shrink_to_fit();
        }
        Self { by_chunk }
    }

    /// The pieces of chunk `index`, fence by fence.
    fn pieces<'a>(
        &'a self,
        terrain: &'a Terrain,
        index: usize,
    ) -> impl Iterator<Item = Piece> + 'a {
        (self.by_chunk[index].iter()).flat_map(move |&i| {
            (pieces(&terrain.fences[i as usize], i as usize).into_iter())
                .filter(move |piece| terrain.chunk_at((piece.a + piece.b) / 2.0) == index)
        })
    }

    /// The fence pieces of one chunk: those that cast shadows into `casting`
    /// (`FenceKind::casts`), the open ones that don't (`FenceKind::fine`) into `fine`,
    /// the others into `small`.
    pub fn mesh(
        &self,
        terrain: &Terrain,
        index: usize,
        casting: &mut FlatMesh,
        small: &mut FlatMesh,
        fine: &mut FlatMesh,
    ) {
        // (A piece mostly starts where the one before ended: its ground found once.)
        let mut last: Option<(Vec2, f32)> = None;
        for piece in self.pieces(terrain, index) {
            let fence = &terrain.fences[piece.fence];
            if fence.kind.yard() {
                continue;
            }
            let ya = match last {
                Some((p, y)) if p == piece.a => y,
                _ => ground(terrain, piece.a),
            };
            let yb = ground(terrain, piece.b);
            last = Some((piece.b, yb));
            let (a, b) = (piece.a.extend(ya).xzy(), piece.b.extend(yb).xzy());
            let mesh = if fence.kind.casts(fence.height) {
                &mut *casting
            } else if fence.kind.fine() {
                &mut *fine
            } else {
                &mut *small
            };
            draw(mesh, fence, a, b, piece.last);
        }
    }
}

/// A piece of a hedge on the ground from `a` to `b`: about `height` tall and `thickness`
/// wide (m).
#[derive(Clone, Copy, Debug)]
pub struct HedgePiece {
    pub a: Vec3,
    pub b: Vec3,
    pub height: f32,
    pub thickness: f32,
}

impl Fences {
    /// The hedges of chunk `index`, in pieces (their bodies are in `mesh`).
    pub fn hedges<'a>(
        &'a self,
        terrain: &'a Terrain,
        index: usize,
    ) -> impl Iterator<Item = HedgePiece> + 'a {
        (self.pieces(terrain, index)).filter_map(move |piece| {
            let fence = &terrain.fences[piece.fence];
            let on = |p: Vec2| Vec3::new(p.x, ground(terrain, p), p.y);
            (fence.kind == FenceKind::Hedge).then(|| HedgePiece {
                a: on(piece.a),
                b: on(piece.b),
                height: fence.height,
                thickness: fence.thickness(),
            })
        })
    }

    /// What of chunk `index`'s fences is drawn with its houses (`FenceKind::owned`).
    pub fn yards(&self, terrain: &Terrain, index: usize, out: &mut crate::buildings::HouseMeshes) {
        for piece in self.pieces(terrain, index) {
            let fence = &terrain.fences[piece.fence];
            if let Some(home) = fence.home.filter(|_| fence.kind.owned()) {
                let on = |p: Vec2| Vec3::new(p.x, ground(terrain, p), p.y);
                let first = piece.a == fence.points[0];
                let ends = [first, piece.last];
                crate::buildings::yard::draw(out, fence, home, on(piece.a), on(piece.b), ends);
            }
        }
    }
}

/// One piece from ground point `a` to `b`.
fn draw(mesh: &mut FlatMesh, fence: &Fence, a: Vec3, b: Vec3, last: bool) {
    let (kind, h) = (fence.kind, fence.height);
    let posts = |mesh: &mut FlatMesh, side: f32, height: f32, color| {
        post(mesh, a, side, height, color);
        if last {
            post(mesh, b, side, height, color);
        }
    };
    match kind {
        FenceKind::Rails => {
            posts(mesh, 0.12, h, WOOD);
            for low in [0.35 * h, 0.8 * h] {
                slab(mesh, a, b, low, low + 0.1, 0.05, WOOD);
            }
        }
        FenceKind::Metal => {
            posts(mesh, 0.06, h, METAL);
            for low in [0.1, 0.5 * h, h - 0.04] {
                slab(mesh, a, b, low, low + 0.04, 0.03, METAL);
            }
        }
        FenceKind::Panel => {
            posts(mesh, 0.1, h, WOOD);
            slab(mesh, a, b, -FOOTING, h, 0.04, BOARDS);
        }
        FenceKind::Wall => slab(mesh, a, b, -FOOTING, h, fence.thickness(), STONE),
        FenceKind::Hedge => hedge(mesh, a, b, h, fence.thickness()),
        FenceKind::GuardRail => {
            posts(mesh, 0.1, h - 0.05, STEEL);
            slab(mesh, a, b, h - 0.33, h, 0.06, STEEL);
        }
        // (The wall under it: `yards`.)
        FenceKind::LowWall => {
            let up = Vec3::Y * LOW_WALL;
            let (a, b, h) = (a + up, b + up, h - LOW_WALL);
            let metal = fence.home.is_some_and(|home| home.house % 5 < 2);
            let (side, color) = if metal { (0.05, IRON) } else { (0.09, WOOD) };
            post(mesh, a, side, h, color);
            if last {
                post(mesh, b, side, h, color);
            }
            for low in [0.18 * h, 0.78 * h] {
                slab(mesh, a, b, low, low + 0.07, 0.6 * side, color);
            }
        }
        FenceKind::YardWall | FenceKind::Post | FenceKind::Leaf => {}
    }
}

/// How much a hedge's height and width wander (shares of them), and how far down its
/// rounded top's shoulders are (a share of its height) and how narrow its crown (a share
/// of its width).
const HEDGE_WANDER: f32 = 0.08;
const HEDGE_SHOULDER: f32 = 0.2;
const HEDGE_CROWN: f32 = 0.45;

/// A wobble in [-1, 1] at a place, the same for every piece ending there (so a hedge's
/// pieces meet).
fn wobble(p: Vec3, salt: u32) -> f32 {
    let (x, z) = ((p.x * 2.0).round() as i32, (p.z * 2.0).round() as i32);
    let n = (x as u32).wrapping_mul(73_856_093) ^ (z as u32).wrapping_mul(19_349_663) ^ salt;
    crate::terrain::hash(n) * 2.0 - 1.0
}

/// A hedge from ground point `a` to `b`, about `h` tall and `thickness` wide: upright
/// sides, a rounded top (shoulders sloping in to a narrower crown), its height and width
/// wandering a little along it. No bottom.
fn hedge(mesh: &mut FlatMesh, a: Vec3, b: Vec3, h: f32, thickness: f32) {
    let along = (b - a).with_y(0.0).normalize_or(Vec3::X);
    let across = Vec3::new(-along.z, 0.0, along.x);
    // The cross-section at an end: from the bottom left over the top to the bottom right.
    let profile = |end: Vec3| -> [Vec3; 6] {
        let height = h * (1.0 + HEDGE_WANDER * wobble(end, 1));
        let half = thickness / 2.0 * (1.0 + HEDGE_WANDER * wobble(end, 2));
        let shoulder = height * (1.0 - HEDGE_SHOULDER);
        let at = |side: f32, up: f32| end + across * side + Vec3::Y * up;
        [
            at(-half, -FOOTING),
            at(-half, shoulder),
            at(-half * HEDGE_CROWN, height),
            at(half * HEDGE_CROWN, height),
            at(half, shoulder),
            at(half, -FOOTING),
        ]
    };
    let (p, q) = (profile(a), profile(b));
    let middle = (a + b) / 2.0 + Vec3::Y * h / 2.0;
    for i in 0..5 {
        let outward = ((p[i] + p[i + 1] + q[i] + q[i + 1]) / 4.0 - middle).with_y(
            // (The top faces up, the sides out.)
            if i == 2 { 1.0 } else { 0.0 },
        );
        mesh.facing([p[i], p[i + 1], q[i]], LEAVES, outward);
        mesh.facing([p[i + 1], q[i + 1], q[i]], LEAVES, outward);
    }
    for (ends, outward) in [(p, -along), (q, along)] {
        for i in 1..5 {
            mesh.facing([ends[0], ends[i], ends[i + 1]], LEAVES, outward);
        }
    }
}

/// A box along `a` to `b` (on the ground), from `low` to `high` above it (following the
/// slope) and `thickness` across, with end faces; no bottom.
fn slab(
    mesh: &mut FlatMesh,
    a: Vec3,
    b: Vec3,
    low: f32,
    high: f32,
    thickness: f32,
    color: [f32; 4],
) {
    let along = (b - a).with_y(0.0).normalize_or(Vec3::X);
    let across = Vec3::new(-along.z, 0.0, along.x) * thickness / 2.0;
    let up = Vec3::Y;
    // Corners: near/far end, left/right side, bottom/top.
    let c = |end: Vec3, side: f32, height: f32| end + across * side + up * height;
    let mut quad = |p: [Vec3; 4], outward: Vec3| {
        mesh.facing([p[0], p[1], p[2]], color, outward);
        mesh.facing([p[1], p[3], p[2]], color, outward);
    };
    for side in [-1.0, 1.0] {
        quad(
            [
                c(a, side, low),
                c(a, side, high),
                c(b, side, low),
                c(b, side, high),
            ],
            across * side,
        );
    }
    quad(
        [
            c(a, -1.0, high),
            c(a, 1.0, high),
            c(b, -1.0, high),
            c(b, 1.0, high),
        ],
        up,
    );
    for (end, outward) in [(a, -along), (b, along)] {
        quad(
            [
                c(end, -1.0, low),
                c(end, 1.0, low),
                c(end, -1.0, high),
                c(end, 1.0, high),
            ],
            outward,
        );
    }
}

/// An upright square post `side` wide standing on `base`, `height` tall.
fn post(mesh: &mut FlatMesh, base: Vec3, side: f32, height: f32, color: [f32; 4]) {
    let half = side / 2.0;
    slab(
        mesh,
        base - Vec3::X * half,
        base + Vec3::X * half,
        -0.2,
        height,
        side,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::collision::Upright;

    #[test]
    fn fences_come_in_short_pieces_with_a_post_at_the_end() {
        let fence = Fence {
            kind: FenceKind::Rails,
            generated: false,
            height: 1.2,
            width: 0.0,
            points: vec![Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 1.0)],
            home: None,
        };
        let pieces = pieces(&fence, 0);
        assert_eq!(pieces.len(), 5);
        assert!(pieces.iter().all(|p| p.a.distance(p.b) <= PIECE + 1e-5));
        assert_eq!(pieces.iter().filter(|p| p.last).count(), 1);
        assert_eq!(pieces[4].b, Vec2::new(10.0, 1.0));
    }

    /// A guard rail along `points` on `terrain`: its pieces and its boxes for collisions.
    fn rail(terrain: &Terrain, points: Vec<Vec2>) -> (Vec<Piece>, Vec<Upright>) {
        let fence = Fence {
            kind: FenceKind::GuardRail,
            generated: false,
            height: 0.75,
            width: 0.0,
            points,
            home: None,
        };
        let pieces = pieces(&fence, 0);
        let mut boxes = Vec::new();
        for run in runs(&fence, pieces.len()) {
            solids(terrain, &fence, &pieces[run], None, &mut boxes);
        }
        (pieces, boxes)
    }

    /// Every post (each piece's ends) stands in a box with the drawn rail (0.12 m thick)
    /// inside it, the box from at least half a metre under its ground to at least the
    /// rail's top there, and (a box of joined pieces) at most `LEVEL` higher. Returns the
    /// longest box.
    fn every_post_held(terrain: &Terrain, pieces: &[Piece], boxes: &[Upright]) -> f32 {
        for p in pieces.iter().flat_map(|piece| [piece.a, piece.b]) {
            let y = ground(terrain, p);
            let held = boxes.iter().any(|b| {
                let axis = Vec2::from_angle(b.angle);
                let d = p - b.center;
                d.dot(axis).abs() <= b.half.x + 1e-3
                    && d.perp_dot(axis).abs() + 0.06 <= b.half.y
                    && b.bottom <= y - 0.5 + 1e-4
                    && b.top >= y + 0.75 - 1e-4
                    && (b.top <= y + 0.75 + LEVEL + 1e-4 || b.half.x < 1.0 + 1e-3)
            });
            assert!(held, "the post at {p} isn't in a box");
        }
        boxes.iter().map(|b| 2.0 * b.half.x).fold(0.0, f32::max)
    }

    #[test]
    fn a_straight_level_guard_rail_makes_few_long_boxes() {
        let terrain = Terrain::flat();
        let (pieces, boxes) = rail(&terrain, vec![Vec2::new(-50.0, 3.0), Vec2::new(50.0, 3.0)]);
        assert_eq!(pieces.len(), 50);
        // `JOINED` pieces a box.
        assert_eq!(boxes.len(), 50usize.div_ceil(JOINED));
        let longest = every_post_held(&terrain, &pieces, &boxes);
        assert!((longest - 2.0 * JOINED as f32).abs() < 1e-3, "{longest}");
        // Its corners: a straight rail drawn as several lines joins across them.
        let (pieces, boxes) = rail(
            &terrain,
            vec![
                Vec2::new(-50.0, 3.0),
                Vec2::new(-20.0, 3.01),
                Vec2::new(10.0, 3.0),
            ],
        );
        assert_eq!((pieces.len(), boxes.len()), (32, 32usize.div_ceil(JOINED)));
        every_post_held(&terrain, &pieces, &boxes);
        // Other fences stay a box a piece.
        let fence = Fence {
            kind: FenceKind::Metal,
            generated: false,
            height: 1.2,
            width: 0.0,
            points: vec![Vec2::new(-50.0, 3.0), Vec2::new(50.0, 3.0)],
            home: None,
        };
        let cut = super::pieces(&fence, 0);
        let mut boxes = Vec::new();
        for run in runs(&fence, cut.len()) {
            solids(&terrain, &fence, &cut[run], None, &mut boxes);
        }
        assert_eq!(boxes.len(), cut.len());
    }

    #[test]
    fn a_curved_or_sloped_guard_rail_keeps_short_boxes() {
        // A bend of 30 m radius, a point every 2 m: no two pieces are straight enough.
        let terrain = Terrain::flat();
        let arc: Vec<Vec2> = (0..=24)
            .map(|k| Vec2::from_angle(k as f32 * 2.0 / 30.0) * 30.0)
            .collect();
        let (pieces, boxes) = rail(&terrain, arc);
        assert_eq!(boxes.len(), pieces.len());
        every_post_held(&terrain, &pieces, &boxes);
        // Up a 3 % slope (6 cm a piece): none join.
        let terrain = Terrain::tilted(0.03);
        let along = vec![Vec2::new(-50.0, 3.0), Vec2::new(50.0, 3.0)];
        let (pieces, boxes) = rail(&terrain, along.clone());
        assert_eq!(boxes.len(), pieces.len());
        every_post_held(&terrain, &pieces, &boxes);
        // Up 1 % (2 cm a piece): two at a time (of each run of three, two and one).
        let terrain = Terrain::tilted(0.01);
        let (pieces, boxes) = rail(&terrain, along);
        assert_eq!(JOINED, 3);
        assert_eq!(boxes.len(), 33);
        let longest = every_post_held(&terrain, &pieces, &boxes);
        assert!(longest < 4.0 + 1e-3, "{longest}");
    }
}
