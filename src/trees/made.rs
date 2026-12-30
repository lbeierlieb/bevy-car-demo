//! The ready-made trees (`Trees::Detailed`, `Trees::Leafy`): some variants of every
//! `Shape`, each at every `Level` of detail, made once (`Made::of`, by whoever asks first:
//! natively the chunks' builder) and placed by the GPU (`placed`).
//!
//! A variant is planned first (`Plan`: its clumps, trunk and limbs) and every level drawn
//! from that plan, so its levels have the same height, width and mass. Everything is made
//! of four-cornered faces (a triangle alone repeats its last corner), in runs of
//! `Level::run` faces, `Set::words` as `shaders/placed_trees.wesl` reads them: a crown's
//! places are shares of the tree's height and of its crown's radius; the leaves' colour is
//! a share of the tree's own, the bark's a colour.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::Kind;
use crate::graphics::Trees;
use crate::maths;
use crate::terrain::hash;

/// The kinds' looks: a broadleaf is one of the first three, a bank's tree an alder or a
/// willow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Wide and clumpy on a thick short trunk.
    Oak,
    /// Egg-shaped, dense.
    Linden,
    /// Slim and airy, white bark.
    Birch,
    Fruit,
    /// Several slim stems.
    Alder,
    /// Round and grey-green, on a stout trunk.
    Willow,
    Bush,
    Column,
    Spruce,
    /// The leaves round a piece of a hedge (its body is the fences'), as long as the tree is
    /// wide, not in the far trees.
    Hedge,
    /// The same of a high one.
    TallHedge,
}

/// How far a tree is (`placed` says where each starts), and what stands in for it in the
/// shadow map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Near,
    /// (None with `Trees::Detailed`.)
    Middle,
    Far,
    Caster,
}

impl Level {
    pub const ALL: [Self; 4] = [Self::Near, Self::Middle, Self::Far, Self::Caster];

    /// How many faces a run of it has: whole runs are drawn, so the fewer of the last
    /// one's are left over the better, and each run is an entry in a chunk's list.
    pub const fn run(self) -> usize {
        match self {
            Self::Near => 64,
            Self::Middle | Self::Caster => 32,
            Self::Far => 24,
        }
    }

    /// The most triangles a tree has at it.
    pub fn budget(self, style: Trees) -> usize {
        match (self, style) {
            (Self::Near, Trees::Leafy) => 1700,
            (Self::Near, _) => 900,
            (Self::Middle, _) => 520,
            (Self::Far, _) => 32,
            (Self::Caster, _) => 330,
        }
    }
}

/// A run starts at a multiple of this many faces.
pub const UNIT: usize = 8;

/// What a corner's surface is (`shaders/placed_trees.wesl`).
pub const BARK: u32 = 1;
pub const BIRCH: u32 = 2;
/// Leaves painted on a skin, one flat face of them, cut out of a card.
pub const DABS: u32 = 3;
pub const FACET: u32 = 4;
pub const LEAVES: u32 = 5;
/// Needles painted on a skin, a bough's ragged tip.
pub const NEEDLES: u32 = 6;
pub const TIP: u32 = 7;
/// Large leaves cut out of a card, for the shadow map and farther away.
pub const TUFT: u32 = 8;

/// The runs of a variant at a level: the first face (in `UNIT`s) and how many runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Runs {
    pub first: u32,
    pub count: u32,
}

/// A style's ready-made trees.
pub struct Made {
    /// Four words a corner, four corners a face.
    pub words: Vec<[u32; 4]>,
    /// By shape (as `Shape::ALL`), variant and level.
    table: Vec<Vec<[Runs; 4]>>,
}

impl Made {
    /// The trees of `style` (none for today's), made the first time they're asked for.
    pub fn of(style: Trees) -> Option<&'static Self> {
        static DETAILED: OnceLock<Made> = OnceLock::new();
        static LEAFY: OnceLock<Made> = OnceLock::new();
        let made = match style {
            Trees::Simple => return None,
            Trees::Detailed => &DETAILED,
            Trees::Leafy => &LEAFY,
        };
        Some(made.get_or_init(|| Self::make(style)))
    }

    fn make(style: Trees) -> Self {
        let _span = crate::profile_span!("ready-made trees");
        let mut made = Self {
            words: Vec::new(),
            table: Vec::new(),
        };
        for shape in Shape::ALL {
            let variants = (0..shape.variants()).map(|variant| {
                Level::ALL.map(|level| {
                    let faces = draw(style, shape, variant, level);
                    made.add(&faces, shape, level)
                })
            });
            let variants = variants.collect();
            made.table.push(variants);
        }
        made
    }

    /// A variant's runs at `level`.
    pub fn runs(&self, shape: Shape, variant: usize, level: Level) -> Runs {
        self.table[shape as usize][variant][level as usize]
    }

    fn add(&mut self, faces: &[Face], shape: Shape, level: Level) -> Runs {
        if faces.is_empty() {
            return Runs::default();
        }
        let first = self.words.len() / 4;
        let (height, radius) = (shape.height(), shape.radius());
        let count = faces.len().div_ceil(level.run());
        for corner in faces.iter().flatten() {
            self.words.push(corner.words(height, radius));
        }
        // (The rest of the last run: faces of no size.)
        let end = first + (count * level.run()).next_multiple_of(UNIT);
        self.words.resize(4 * end, [0; 4]);
        Runs {
            first: (first / UNIT) as u32,
            count: count as u32,
        }
    }
}

/// A corner of a face, in the metres of its shape's usual tree, about its foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub at: Vec3,
    pub normal: Vec3,
    /// The leaves': shares of the tree's colour (to 2); the bark's a colour.
    pub colour: Vec3,
    pub code: u32,
    /// Where on its card (0 to 2 each way), and which card.
    pub card: [u32; 2],
    pub seed: u32,
}

pub type Face = [Corner; 4];

/// Whether a surface takes the tree's own colour.
pub fn leafy(code: u32) -> bool {
    code > BIRCH
}

impl Corner {
    /// As the shader reads it: places in 1/16383 of the tree's height and crown's radius.
    fn words(&self, height: f32, radius: f32) -> [u32; 4] {
        let snorm16 = |v: f32| ((v / 2.0).clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16 as u32;
        let snorm8 = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8 as u32;
        let unorm8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        let colour = if leafy(self.code) {
            self.colour / 2.0
        } else {
            self.colour
        };
        let (n, c) = (self.normal, colour);
        [
            snorm16(self.at.x / radius) | snorm16(self.at.y / height) << 16,
            snorm16(self.at.z / radius)
                | self.code << 16
                | self.card[0] << 20
                | self.card[1] << 22
                | self.seed << 24,
            snorm8(n.x) | snorm8(n.y) << 8 | snorm8(n.z) << 16,
            unorm8(c.x) | unorm8(c.y) << 8 | unorm8(c.z) << 16,
        ]
    }
}

/// Rings of clumps: (height of the tree's, how far out of the crown's radius, how many,
/// their radius of the crown's, how tall they are for that).
type Rings = &'static [(f32, f32, usize, f32, f32)];

impl Shape {
    pub const ALL: [Self; 11] = [
        Self::Oak,
        Self::Linden,
        Self::Birch,
        Self::Fruit,
        Self::Alder,
        Self::Willow,
        Self::Bush,
        Self::Column,
        Self::Spruce,
        Self::Hedge,
        Self::TallHedge,
    ];

    /// The shape of a tree of `kind`.
    pub fn of(kind: Kind, seed: u32) -> Self {
        match kind {
            Kind::Bush => Self::Bush,
            Kind::Spruce => Self::Spruce,
            Kind::Broadleaf => [Self::Oak, Self::Linden, Self::Birch][seed as usize % 3],
            Kind::Fruit => Self::Fruit,
            Kind::Bank if seed % 3 == 1 => Self::Willow,
            Kind::Bank => Self::Alder,
            Kind::Column => Self::Column,
        }
    }

    /// How many ready-made ones there are (each also placed mirrored, turned, wider or
    /// taller, leaning, in its own green).
    pub fn variants(self) -> usize {
        match self {
            Self::Spruce => 14,
            Self::Oak | Self::Linden | Self::Birch | Self::Fruit | Self::Bush => 8,
            Self::Alder | Self::Willow => 6,
            Self::Column | Self::Hedge | Self::TallHedge => 5,
        }
    }

    fn kind(self) -> Kind {
        match self {
            Self::Oak | Self::Linden | Self::Birch => Kind::Broadleaf,
            Self::Fruit => Kind::Fruit,
            Self::Alder | Self::Willow => Kind::Bank,
            Self::Bush | Self::Hedge | Self::TallHedge => Kind::Bush,
            Self::Column => Kind::Column,
            Self::Spruce => Kind::Spruce,
        }
    }

    /// The height of the tree it's drawn as (m).
    pub fn height(self) -> f32 {
        match self {
            Self::Hedge | Self::TallHedge => self.piece().y,
            _ => self.kind().top(),
        }
    }

    /// Its crown's radius (m; of a hedge's piece half its length).
    pub fn radius(self) -> f32 {
        match self {
            Self::Hedge | Self::TallHedge => self.piece().x,
            _ => self.kind().crown() * self.wide(),
        }
    }

    /// The shape of a piece of a hedge as high as this (m).
    pub fn of_hedge(height: f32) -> Self {
        if height < 2.8 {
            Self::Hedge
        } else {
            Self::TallHedge
        }
    }

    pub fn is_hedge(self) -> bool {
        matches!(self, Self::Hedge | Self::TallHedge)
    }

    /// A hedge's ready-made piece: half its length, its height and half its thickness (m).
    pub fn piece(self) -> Vec3 {
        match self {
            Self::TallHedge => Vec3::new(1.2, 4.6, 0.8),
            _ => Vec3::new(1.2, 1.6, 0.45),
        }
    }

    /// Its crown's radius of its kind's in today's trees.
    pub fn wide(self) -> f32 {
        match self {
            Self::Oak => 1.5,
            Self::Linden | Self::Spruce => 1.25,
            Self::Birch | Self::Column | Self::Hedge | Self::TallHedge => 1.0,
            Self::Fruit => 1.08,
            Self::Alder => 1.05,
            Self::Willow => 1.4,
            Self::Bush => 1.12,
        }
    }

    /// Its leaves' colour.
    pub fn colour(self) -> Vec3 {
        match self {
            Self::Oak => Vec3::new(0.200, 0.335, 0.105),
            Self::Linden => Vec3::new(0.235, 0.400, 0.125),
            Self::Birch => Vec3::new(0.320, 0.450, 0.150),
            Self::Fruit => Vec3::new(0.290, 0.430, 0.155),
            Self::Alder => Vec3::new(0.175, 0.310, 0.130),
            Self::Willow => Vec3::new(0.290, 0.390, 0.225),
            Self::Bush => Vec3::new(0.225, 0.370, 0.130),
            Self::Column => Vec3::new(0.100, 0.215, 0.115),
            Self::Spruce => Vec3::new(0.105, 0.235, 0.125),
            Self::Hedge | Self::TallHedge => Vec3::new(0.22, 0.36, 0.17),
        }
    }

    fn rings(self) -> Rings {
        match self {
            Self::Oak => &[
                (0.66, 0.0, 1, 0.55, 1.0),
                (0.47, 0.66, 5, 0.38, 0.78),
                (0.67, 0.50, 4, 0.43, 0.82),
                (0.84, 0.18, 2, 0.42, 0.8),
            ],
            Self::Linden => &[
                (0.52, 0.0, 1, 0.68, 1.25),
                (0.36, 0.52, 4, 0.46, 0.95),
                (0.56, 0.50, 4, 0.48, 1.05),
                (0.75, 0.24, 2, 0.48, 1.05),
                (0.88, 0.0, 1, 0.40, 1.1),
            ],
            Self::Birch => &[
                (0.42, 0.48, 3, 0.40, 1.15),
                (0.58, 0.46, 3, 0.44, 1.2),
                (0.73, 0.30, 3, 0.40, 1.25),
                (0.89, 0.06, 1, 0.36, 1.35),
            ],
            Self::Fruit => &[
                (0.60, 0.0, 1, 0.56, 0.9),
                (0.52, 0.60, 5, 0.42, 0.8),
                (0.77, 0.32, 3, 0.42, 0.82),
            ],
            Self::Alder => &[
                (0.34, 0.45, 3, 0.48, 1.25),
                (0.54, 0.42, 3, 0.50, 1.25),
                (0.72, 0.26, 2, 0.46, 1.3),
                (0.88, 0.04, 1, 0.36, 1.5),
            ],
            Self::Willow => &[
                (0.60, 0.0, 1, 0.62, 1.2),
                (0.42, 0.62, 5, 0.42, 1.3),
                (0.68, 0.48, 4, 0.44, 1.05),
                (0.85, 0.12, 1, 0.48, 0.95),
            ],
            Self::Bush => &[(0.42, 0.42, 4, 0.56, 0.95), (0.66, 0.10, 1, 0.60, 0.95)],
            Self::Column => &[
                (0.17, 0.05, 1, 0.92, 1.5),
                (0.38, 0.05, 1, 1.0, 1.9),
                (0.62, 0.05, 1, 0.84, 2.0),
                (0.83, 0.02, 1, 0.56, 2.4),
            ],
            Self::Spruce | Self::Hedge | Self::TallHedge => &[],
        }
    }

    /// The trunk's height of the tree's (to where the limbs leave it) and its radius
    /// (likewise).
    fn trunk(self) -> (f32, f32) {
        match self {
            Self::Oak => (0.30, 0.034),
            Self::Linden => (0.24, 0.027),
            Self::Birch => (0.36, 0.0165),
            Self::Fruit => (0.28, 0.032),
            Self::Alder => (0.2, 0.016),
            Self::Willow => (0.26, 0.036),
            Self::Column => (0.05, 0.02),
            Self::Spruce => (0.1, 0.016),
            Self::Bush | Self::Hedge | Self::TallHedge => (0.0, 0.01),
        }
    }

    fn bark(self) -> Vec3 {
        match self {
            Self::Birch => Vec3::new(0.72, 0.70, 0.64),
            Self::Alder => Vec3::new(0.215, 0.185, 0.15),
            Self::Willow => Vec3::new(0.30, 0.25, 0.185),
            Self::Spruce => Vec3::new(0.25, 0.17, 0.115),
            _ => Vec3::new(0.27, 0.205, 0.145),
        }
    }
}

/// How deep under the ground a trunk starts (m, of a usual tree).
const SUNK: f32 = 0.5;

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x915f_77f5).wrapping_add(0x3c6e_f372);
        hash(self.0 ^ (self.0 >> 13))
    }

    /// Between `a` and `b`.
    fn of(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }

    /// A direction.
    fn way(&mut self) -> Vec3 {
        let y = self.of(-1.0, 1.0);
        let a = self.of(0.0, TAU);
        let r = (1.0 - y * y).max(0.0).sqrt();
        Vec3::new(r * maths::cos(a), y, r * maths::sin(a))
    }
}

/// How flat a clump's skin is below its middle, of above.
const BELOW: f32 = 0.72;

/// A clump of the crown.
#[derive(Clone)]
struct Blob {
    at: Vec3,
    r: Vec3,
    salt: u32,
}

impl Blob {
    /// How far out `p` is in it (1: on it).
    fn out(&self, p: Vec3) -> f32 {
        ((p - self.at) / self.r).length()
    }

    /// The same in its skin, flatter below.
    fn within(&self, p: Vec3) -> f32 {
        let flat = if p.y < self.at.y { BELOW } else { 1.0 };
        ((p - self.at) / (self.r * Vec3::new(1.0, flat, 1.0))).length()
    }

    fn scaled(&self, by: f32) -> Self {
        Self {
            r: self.r * by,
            ..self.clone()
        }
    }
}

/// A tier of a spruce's boughs: its foot's height, how far up it goes, how wide it is, and
/// how it's turned.
struct Tier {
    y: f32,
    up: f32,
    wide: f32,
    turn: f32,
}

/// What a variant is made of, at every level.
struct Plan {
    shape: Shape,
    height: f32,
    radius: f32,
    turn: f32,
    bend: Vec3,
    blobs: Vec<Blob>,
    /// The crown's middle and half its height.
    middle: Vec3,
    half: f32,
    /// (A spruce's) where its boughs start and how full it is.
    foot: f32,
    full: f32,
}

impl Plan {
    fn new(shape: Shape, variant: usize) -> (Self, Rng) {
        let mut rng = Rng((shape as u32 * 977 + variant as u32).wrapping_mul(0x9e37_79b9));
        for _ in 0..3 {
            rng.next();
        }
        let (h, r) = (shape.height(), shape.radius());
        let mut plan = Self {
            shape,
            height: h,
            radius: r,
            turn: rng.of(0.0, TAU),
            bend: rng.way().with_y(0.0) * 0.012 * h,
            blobs: Vec::new(),
            middle: Vec3::Y * 0.55 * h,
            half: 0.45 * h,
            foot: h * rng.of(0.08, 0.17),
            full: rng.of(0.86, 1.08),
        };
        for (i, &(y, out, count, size, tall)) in shape.rings().iter().enumerate() {
            for k in 0..count {
                let spread = rng.of(-0.22, 0.22);
                let a = plan.turn + i as f32 * 0.9 + (k as f32 + spread) * TAU / count as f32;
                let far = out * r * rng.of(0.82, 1.15);
                let size = size * r * rng.of(0.85, 1.16);
                let up = if count == 1 {
                    0.0
                } else {
                    rng.of(-0.055, 0.055)
                };
                plan.blobs.push(Blob {
                    at: Vec3::new(far * maths::cos(a), (y + up) * h, far * maths::sin(a)),
                    r: Vec3::new(size, size * tall, size * rng.of(0.9, 1.1)),
                    salt: (rng.next() * 1e6) as u32,
                });
            }
        }
        if !plan.blobs.is_empty() {
            plan.fit();
        }
        (plan, rng)
    }

    /// As tall as it's to be: the clumps moved so the highest touches the top (and no
    /// clump so tall that it reaches the ground, but for a bush).
    fn fit(&mut self) {
        let h = self.height;
        let top = (self.blobs.iter())
            .map(|b| b.at.y + b.r.y)
            .fold(0.0, f32::max);
        for b in &mut self.blobs {
            b.at.y *= h / top;
            b.r.y *= h / top;
            if matches!(self.shape, Shape::Bush | Shape::Column) {
                b.at.y = b.at.y.max(0.8 * b.r.y);
            } else {
                b.r.y = b.r.y.min((b.at.y - 0.14 * h).max(0.3 * b.r.y));
            }
        }
        // (A bush's clumps lifted off the ground stand no higher than its top.)
        for b in &mut self.blobs {
            b.at.y = b.at.y.min(h - b.r.y);
        }
        let low = (self.blobs.iter())
            .map(|b| b.at.y - b.r.y)
            .fold(h, f32::min)
            .max(0.0);
        self.middle = Vec3::Y * (low + h) / 2.0;
        self.half = (h - low) / 2.0;
    }

    /// How far a spruce's boughs reach at height `y`: wide low down, not straight to the
    /// tip.
    fn reach(&self, y: f32) -> f32 {
        let h = self.height;
        let t = ((h - y) / (h - self.foot)).clamp(0.0, 1.0);
        self.radius * self.full * maths::powf(t, 0.82) * (1.0 - 0.16 * maths::powf(t, 6.0))
    }

    /// A spruce's boughs in `n` tiers, closer together towards the tip.
    fn tiers(&self, n: usize, rng: &mut Rng) -> Vec<Tier> {
        let mut y = self.foot;
        (0..n)
            .map(|i| {
                let left = self.height - y;
                let last = i + 1 == n;
                let share = 0.55 / (n - i) as f32 + 0.45 * 1.9 / (n - i + 1) as f32;
                let step = if last { left } else { left * share.min(0.6) };
                let tier = Tier {
                    y,
                    up: if last {
                        left
                    } else {
                        (step * 1.75).min(left * 0.98)
                    },
                    wide: self.reach(y) * rng.of(0.88, 1.12),
                    turn: rng.of(0.0, TAU),
                };
                y += step;
                tier
            })
            .collect()
    }
}

/// A unit ball of triangles: the icosahedron, and split once.
fn ball(finer: bool) -> &'static (Vec<Vec3>, Vec<[usize; 3]>) {
    static BALLS: OnceLock<[(Vec<Vec3>, Vec<[usize; 3]>); 2]> = OnceLock::new();
    let balls = BALLS.get_or_init(|| {
        let g = (1.0 + 5f32.sqrt()) / 2.0;
        let points: Vec<Vec3> = [
            (-1., g, 0.),
            (1., g, 0.),
            (-1., -g, 0.),
            (1., -g, 0.),
            (0., -1., g),
            (0., 1., g),
            (0., -1., -g),
            (0., 1., -g),
            (g, 0., -1.),
            (g, 0., 1.),
            (-g, 0., -1.),
            (-g, 0., 1.),
        ]
        .map(|(x, y, z)| Vec3::new(x, y, z).normalize())
        .to_vec();
        let faces = vec![
            [0, 11, 5],
            [0, 5, 1],
            [0, 1, 7],
            [0, 7, 10],
            [0, 10, 11],
            [1, 5, 9],
            [5, 11, 4],
            [11, 10, 2],
            [10, 7, 6],
            [7, 1, 8],
            [3, 9, 4],
            [3, 4, 2],
            [3, 2, 6],
            [3, 6, 8],
            [3, 8, 9],
            [4, 9, 5],
            [2, 4, 11],
            [6, 2, 10],
            [8, 6, 7],
            [9, 8, 1],
        ];
        let mut finer = points.clone();
        let mut split = Vec::new();
        let mut middles = HashMap::<(usize, usize), usize>::default();
        for f in &faces {
            let m: [usize; 3] = std::array::from_fn(|k| {
                let (a, b): (usize, usize) = (f[k], f[(k + 1) % 3]);
                *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    finer.push(((points[a] + points[b]) / 2.0).normalize());
                    finer.len() - 1
                })
            });
            split.extend([
                [f[0], m[0], m[2]],
                [f[1], m[1], m[0]],
                [f[2], m[2], m[1]],
                m,
            ]);
        }
        [(points, faces), (finer, split)]
    });
    &balls[usize::from(finer)]
}

/// A variant of `shape` at `level`.
pub fn draw(style: Trees, shape: Shape, variant: usize, level: Level) -> Vec<Face> {
    if level == Level::Middle && style != Trees::Leafy {
        return Vec::new();
    }
    let (plan, rng) = Plan::new(shape, variant);
    let mut drawing = Drawing {
        faceted: style != Trees::Leafy,
        level,
        // (Its own turns of the dice at every level.)
        rng: Rng(rng.0 ^ (level as u32).wrapping_mul(0x51ed_270b)),
        plan,
        faces: Vec::new(),
        alone: Vec::new(),
    };
    match (shape, level) {
        (Shape::Hedge | Shape::TallHedge, Level::Near | Level::Middle) => drawing.hedge(),
        // (Farther away and for the shadows the hedge's own body does.)
        (Shape::Hedge | Shape::TallHedge, _) => {}
        (Shape::Spruce, Level::Far) => drawing.far_spruce(),
        (_, Level::Far) => drawing.far_crown(),
        (Shape::Spruce, _) => drawing.spruce(),
        _ => drawing.leafy(),
    }
    drawing.done()
}

/// A variant being drawn.
struct Drawing {
    /// In flat faces (`Trees::Detailed`), else soft with painted and cut out leaves.
    faceted: bool,
    level: Level,
    rng: Rng,
    plan: Plan,
    faces: Vec<Face>,
    /// Triangles, joined in pairs at the end (`done`).
    alone: Vec<[Corner; 3]>,
}

impl Drawing {
    /// The faces, the triangles that share a side (its corners the same in all) joined.
    fn done(mut self) -> Vec<Face> {
        let key = |c: &Corner| {
            let bits = |v: Vec3| v.to_array().map(f32::to_bits);
            (bits(c.at), bits(c.normal), bits(c.colour))
        };
        let mut open = HashMap::<_, usize>::default();
        for tri in &self.alone {
            let joined = (0..3).find_map(|k| {
                let (a, b) = (key(&tri[k]), key(&tri[(k + 1) % 3]));
                // (The neighbour runs along the side the other way.)
                open.remove(&(b, a))
                    .map(|at| (at, tri[(k + 2) % 3], tri[k]))
            });
            if let Some((at, corner, start)) = joined {
                // Its neighbour from the side's end on: the other corner goes between.
                let first: Face = self.faces[at];
                let k = (0..3).find(|&k| key(&first[k]) == key(&start)).unwrap();
                let (p, q, r) = (first[k], first[(k + 1) % 3], first[(k + 2) % 3]);
                self.faces[at] = [p, q, r, corner];
                for k in 0..3 {
                    let (a, b) = (key(&first[k]), key(&first[(k + 1) % 3]));
                    if open.get(&(a, b)) == Some(&at) {
                        open.remove(&(a, b));
                    }
                }
            } else {
                for k in 0..3 {
                    open.insert((key(&tri[k]), key(&tri[(k + 1) % 3])), self.faces.len());
                }
                self.faces.push([tri[0], tri[1], tri[2], tri[2]]);
            }
        }
        self.faces
    }

    fn corner(at: Vec3, normal: Vec3, colour: Vec3, code: u32) -> Corner {
        Corner {
            at,
            normal,
            colour: colour.max(Vec3::ZERO),
            code,
            card: [1, 1],
            seed: 0,
        }
    }

    /// A triangle with a normal a corner, facing them.
    fn tri(&mut self, p: [Vec3; 3], n: [Vec3; 3], colour: [Vec3; 3], code: u32) {
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        if face.length() < 1e-6 {
            return;
        }
        let c = |k: usize| Self::corner(p[k], n[k], colour[k], code);
        self.alone.push(if face.dot(n[0] + n[1] + n[2]) < 0.0 {
            [c(0), c(2), c(1)]
        } else {
            [c(0), c(1), c(2)]
        });
    }

    /// A flat triangle facing `outward`.
    fn flat(&mut self, p: [Vec3; 3], outward: Vec3, colour: Vec3, code: u32) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
        if n.dot(outward) < 0.0 {
            n = -n;
        }
        self.tri(p, [n; 3], [colour; 3], code);
    }

    /// The leaves' colour at `p` facing `n`, a share of the tree's own: lighter and
    /// yellower on top, darker and bluer below and in the folds (`fold` 0..1).
    fn shade(&self, p: Vec3, n: Vec3, fold: f32) -> Vec3 {
        let h = ((p.y - self.plan.middle.y) / self.plan.half).clamp(-1.0, 1.0);
        let t = (0.5 + 0.28 * h + 0.30 * n.y).clamp(0.0, 1.0);
        let light = 0.56 + 0.66 * t;
        let tint = Vec3::new(0.84, 0.95, 1.12).lerp(Vec3::new(1.14, 1.03, 0.78), t);
        tint * light * (1.0 - 0.55 * fold)
    }

    /// A tube through `path` (places and radii).
    fn tube(&mut self, path: &[(Vec3, f32)], sides: usize, colour: Vec3, code: u32) {
        let first = (path[1].0 - path[0].0).normalize_or(Vec3::Y);
        let side = first.any_orthonormal_vector();
        let ring = |i: usize| -> Vec<(Vec3, Vec3)> {
            let a = path[i.saturating_sub(1)].0;
            let b = path[(i + 1).min(path.len() - 1)].0;
            let d = (b - a).normalize_or(Vec3::Y);
            let u = (side - d * side.dot(d)).normalize_or(Vec3::X);
            let v = d.cross(u);
            (0..sides)
                .map(|k| {
                    let a = k as f32 * TAU / sides as f32;
                    let n = u * maths::cos(a) + v * maths::sin(a);
                    (path[i].0 + n * path[i].1, n)
                })
                .collect()
        };
        for i in 0..path.len() - 1 {
            let (low, high) = (ring(i), ring(i + 1));
            for k in 0..sides {
                let l = (k + 1) % sides;
                let mut face = [low[k], low[l], high[l], high[k]];
                let mut colour = colour;
                if self.faceted {
                    let n = (face[0].1 + face[1].1).normalize_or(Vec3::Y);
                    face = face.map(|(p, _)| (p, n));
                    colour *= 1.0 + 0.16 * (self.rng.next() - 0.5);
                }
                self.faces
                    .push(face.map(|(p, n)| Self::corner(p, n, colour, code)));
            }
        }
    }

    /// How deep `p` lies in the folds between the other clumps (0..1).
    fn fold(blobs: &[Blob], own: usize, p: Vec3) -> f32 {
        (blobs.iter().enumerate())
            .filter(|&(k, _)| k != own)
            .map(|(_, b)| ((1.32 - b.out(p)) / 0.4).clamp(0.0, 1.0))
            .fold(0.0, f32::max)
    }

    /// The clumps' skins, but for what lies inside others; `dark` the least fold.
    fn skins(&mut self, blobs: &[Blob], finer: bool, bump: f32, dark: f32) {
        let (dirs, faces) = ball(finer);
        let close = if self.faceted { 0.82 } else { 0.88 };
        for (own, b) in blobs.iter().enumerate() {
            let turn = Quat::from_rotation_y(hash(b.salt) * TAU);
            let p: Vec<Vec3> = (dirs.iter().enumerate())
                .map(|(i, &d)| {
                    let by = 1.0 + bump * (2.0 * hash(b.salt ^ (i as u32 * 7919)) - 1.0);
                    let d = turn * d;
                    let flat = if d.y < 0.0 { BELOW } else { 1.0 };
                    let p = b.at + b.r * d * Vec3::new(1.0, flat, 1.0) * by;
                    // (Never higher than the tree is to be.)
                    p.with_y(p.y.min(self.plan.height))
                })
                .collect();
            let hidden: Vec<bool> = (p.iter())
                .map(|&p| {
                    (blobs.iter().enumerate()).any(|(k, o)| k != own && o.within(p) < 1.0 - bump)
                })
                .collect();
            for f in faces {
                let tri = f.map(|i| p[i]);
                let mid = (tri[0] + tri[1] + tri[2]) / 3.0;
                let deep = |(k, o): (usize, &Blob)| k != own && o.within(mid) < close;
                if f.iter().all(|&i| hidden[i]) || blobs.iter().enumerate().any(deep) {
                    continue;
                }
                if self.faceted {
                    let n = (tri[1] - tri[0])
                        .cross(tri[2] - tri[0])
                        .normalize_or(Vec3::Y);
                    let n = if n.dot(mid - b.at) < 0.0 { -n } else { n };
                    let jitter = 1.0 + 0.16 * (self.rng.next() - 0.5);
                    let fold = Self::fold(blobs, own, mid).max(dark);
                    self.flat(tri, mid - b.at, self.shade(mid, n, fold) * jitter, FACET);
                } else {
                    let n = tri.map(|p| self.round(p, b));
                    let c = std::array::from_fn(|k| {
                        self.shade(tri[k], n[k], Self::fold(blobs, own, tri[k]).max(dark))
                    });
                    self.tri(tri, n, c, DABS);
                }
            }
        }
    }

    /// A soft normal at `p` of clump `b`: from the clump's middle and the crown's.
    fn round(&self, p: Vec3, b: &Blob) -> Vec3 {
        let own = ((p - b.at) / b.r).normalize_or(Vec3::Y);
        let all = (p - self.plan.middle).normalize_or(Vec3::Y);
        (own * 0.62 + all * 0.38).normalize_or(Vec3::Y)
    }

    /// A card of leaves about `at`: half its sides `u` and `v`.
    fn card(&mut self, at: Vec3, u: Vec3, v: Vec3, n: Vec3, colour: Vec3, code: u32) {
        let seed = (self.rng.next() * 255.0) as u32;
        let corner = |a: u32, b: u32| {
            let (x, y) = (a as f32 - 1.0, b as f32 - 1.0);
            let side = u * x + v * y;
            // Curved a little about the crown.
            let n = (n + side.normalize_or_zero() * 0.25).normalize_or(Vec3::Y);
            Corner {
                card: [a, b],
                seed,
                ..Self::corner(at + side, n, colour, code)
            }
        };
        let face = [corner(0, 0), corner(2, 0), corner(2, 2), corner(0, 2)];
        self.faces.push(face);
    }

    /// `count` cards over the clumps, by their size: `out` how far out in them, `size` the
    /// cards' half side of the clump's radius, `hang` whether they hang down, `light` how
    /// light they are.
    fn cards(
        &mut self,
        count: usize,
        out: (f32, f32),
        size: f32,
        hang: f32,
        light: f32,
        code: u32,
    ) {
        let blobs = std::mem::take(&mut self.plan.blobs);
        let area = |b: &Blob| b.r.x * (b.r.x + b.r.y);
        let all: f32 = blobs.iter().map(area).sum();
        for (own, b) in blobs.iter().enumerate() {
            let n = (count as f32 * area(b) / all).round() as usize;
            for _ in 0..n {
                let (mut p, mut d) = (Vec3::ZERO, Vec3::Y);
                for _ in 0..6 {
                    d = self.rng.way();
                    let q = self.rng.next().sqrt();
                    p = b.at + b.r * d * (out.0 + (out.1 - out.0) * q);
                    let inside = |(k, o): (usize, &Blob)| k != own && o.out(p) < 0.85;
                    if !blobs.iter().enumerate().any(inside) {
                        break;
                    }
                }
                let slim = if self.plan.shape == Shape::Column {
                    0.75
                } else {
                    1.35
                };
                let across = ((b.r.x + b.r.y) / 2.0).min(slim * b.r.x);
                let half = size * across * self.rng.of(0.75, 1.25);
                let normal = self.round(p, b);
                let face = (d + self.rng.way() * 0.9).normalize_or(Vec3::Y);
                let v = self.rng.way() + d * 0.4 - Vec3::Y * 2.0 * hang;
                let v = (v - face * v.dot(face)).normalize_or(Vec3::X);
                let u = v.cross(face) * half;
                let v = v * half * (1.0 + 0.5 * hang);
                // Inside the tree's height, and above the ground.
                let rise = u.y.abs() + v.y.abs();
                p.y = (p.y.min(self.plan.height - 0.9 * rise)).max(rise);
                let deep = ((1.0 - b.out(p)) * 1.3).clamp(0.0, 0.5);
                let fold = (0.8 * Self::fold(&blobs, own, p) + deep).min(1.0);
                let c = self.shade(p, normal, fold) * light * self.rng.of(0.88, 1.12);
                self.card(p, u, v, normal, c, code);
            }
        }
        self.plan.blobs = blobs;
    }

    /// The trunk's (or stems') path through the crown, and the limbs to the clumps.
    fn wood(&mut self) {
        let shape = self.plan.shape;
        if shape == Shape::Bush {
            return;
        }
        let (h, r) = (self.plan.height, self.plan.radius);
        let (fork, thick) = shape.trunk();
        let (t, bark, bend) = (thick * h, shape.bark(), self.plan.bend);
        let code = if shape == Shape::Birch { BIRCH } else { BARK };
        let sides = match self.level {
            Level::Near => 6,
            Level::Middle => 4,
            _ => 3,
        };
        let stems = if shape == Shape::Alder { 3 } else { 1 };
        for s in 0..stems {
            let a = self.plan.turn + s as f32 * TAU / 3.0;
            let (out, up) = if stems == 1 {
                (Vec3::ZERO, 0.88)
            } else {
                let up = 0.58 + 0.2 * hash(s as u32 ^ self.plan.turn.to_bits());
                (Vec3::new(maths::cos(a), 0.0, maths::sin(a)) * r, up)
            };
            let path = [
                (out * 0.04 - Vec3::Y * SUNK, t * 1.5),
                (out * 0.07 + Vec3::Y * 0.05 * h, t),
                (out * 0.16 + bend + Vec3::Y * fork * h, t * 0.78),
                (out * 0.34 + Vec3::Y * up * h, t * 0.14),
            ];
            // (Farther away without its flare.)
            let from = usize::from(self.level != Level::Near);
            let mut path = path[from..].to_vec();
            path[0].0.y = -SUNK;
            self.tube(&path, sides, bark, code);
        }
        if matches!(shape, Shape::Column | Shape::Alder) || self.level != Level::Near {
            return;
        }
        let limb = bark * if shape == Shape::Birch { 0.45 } else { 0.9 };
        for i in 0..self.plan.blobs.len() {
            let (b, reach) = (self.plan.blobs[i].at, self.plan.blobs[i].r);
            let side = b.with_y(0.0);
            if side.length() < 0.15 * r {
                continue;
            }
            // Off the trunk lower than the clump, rising to it.
            let from =
                (fork * h * self.rng.of(0.86, 1.05)).max(b.y - 1.15 * side.length() - 0.05 * h);
            let from = from.min(b.y - 0.1 * h).max(0.12 * h);
            let mid = side * 0.52 + Vec3::Y * (from + 0.42 * (b.y - from));
            let start = (Vec3::Y * from, t * 0.5);
            let end = (side * 0.96 + Vec3::Y * b.y, t * 0.12);
            if self.faceted {
                self.tube(&[start, end], 3, limb, BARK);
                continue;
            }
            self.tube(&[start, (mid, t * 0.34), end], 4, limb, BARK);
            // Twigs through the clump.
            for _ in 0..2 {
                let w = (self.rng.way() + side.normalize_or_zero() * 0.6 + Vec3::Y * 0.3)
                    .normalize_or(Vec3::Y);
                let to = b + reach * w * 0.8;
                self.tube(
                    &[(mid.lerp(b, 0.5), t * 0.17), (to, t * 0.05)],
                    3,
                    limb,
                    BARK,
                );
            }
        }
    }

    /// A tree or bush with a crown of clumps.
    fn leafy(&mut self) {
        let shape = self.plan.shape;
        self.wood();
        let blobs = self.plan.blobs.clone();
        // How airy its crown is, and how many cards it needs (its size).
        let (airy, few) = match shape {
            Shape::Birch => (0.5, 1.0),
            Shape::Willow => (0.2, 1.0),
            Shape::Alder => (0.15, 1.0),
            Shape::Fruit => (0.1, 0.72),
            Shape::Bush => (0.0, 0.42),
            Shape::Column => (0.0, 0.6),
            _ => (0.0, 1.0),
        };
        let hang = match shape {
            Shape::Birch => 0.55,
            Shape::Willow => 0.8,
            _ => 0.0,
        };
        let count = |n: f32| (n * few * (1.0 - 0.35 * airy)) as usize;
        match (self.level, self.faceted) {
            (Level::Near, true) => self.skins(&blobs, true, 0.17, 0.0),
            // A solid stand-in inside the drawn one, so it doesn't shade its own faces.
            (_, true) => {
                let inner: Vec<Blob> = blobs.iter().map(|b| b.scaled(0.92)).collect();
                self.skins(&inner, false, 0.05, 0.0);
            }
            (Level::Near, _) => {
                // A few large dark leaves in each clump's heart, the gaps between the clumps
                // open.
                self.cards(count(56.0), (0.1, 0.45), 0.6, hang, 0.62, TUFT);
                let out = if shape == Shape::Column { 0.94 } else { 1.06 };
                self.cards(count(560.0), (0.5, out), 0.31, hang, 1.14, LEAVES);
            }
            (Level::Middle, _) => {
                // Clumps, their outlines broken up by large leaves.
                let inner = 0.86 - 0.4 * airy;
                let skin: Vec<Blob> = blobs.iter().map(|b| b.scaled(inner)).collect();
                self.skins(&skin, false, 0.12, 0.12);
                self.cards(
                    count(112.0),
                    (inner - 0.1, 1.0),
                    0.46,
                    0.7 * hang,
                    1.05,
                    TUFT,
                );
            }
            _ => {
                // (A column's are small: more of them, closer together.)
                let (more, to) = if shape == Shape::Column {
                    (1.6, 0.7)
                } else {
                    (1.0, 0.78)
                };
                self.cards(count(118.0 * more), (0.3, to), 0.6, hang, 1.0, TUFT);
            }
        }
    }

    /// A spruce: tiers of drooping boughs round a straight trunk, uneven.
    fn spruce(&mut self) {
        let h = self.plan.height;
        let near = self.level == Level::Near;
        let thick = self.plan.shape.trunk().1 * h;
        let trunk = [
            (Vec3::Y * -SUNK, thick * 1.35),
            (Vec3::Y * 0.05 * h, thick),
            (Vec3::Y * 0.9 * h, thick * 0.12),
        ];
        let bark = self.plan.shape.bark();
        if near {
            self.tube(&trunk, 6, bark, BARK);
        } else {
            self.tube(&[trunk[0], trunk[2]], 3, bark, BARK);
        }
        let (tiers, round) = match (self.level, self.faceted) {
            (Level::Near, true) => (10, 10),
            (Level::Near, _) => (12, 10),
            (Level::Middle, _) => (8, 8),
            _ => (6, 6),
        };
        let stand_in = self.level == Level::Caster;
        for tier in self.plan.tiers(tiers, &mut self.rng) {
            let Tier { y, up, turn, .. } = tier;
            let wide = tier.wide * if stand_in { 0.95 } else { 1.0 };
            let off = Vec3::new(self.rng.of(-0.06, 0.06), 0.0, self.rng.of(-0.06, 0.06)) * wide;
            let droop = 0.24 * wide;
            let apex = Vec3::Y * (y + up);
            let mut rim = Vec::new();
            let mut mid = Vec::new();
            for k in 0..round {
                let a = turn + (k as f32 + 0.3 * self.rng.next()) * TAU / round as f32;
                let d = Vec3::new(maths::cos(a), 0.0, maths::sin(a));
                let long = if k % 2 == 0 {
                    self.rng.of(0.95, 1.16)
                } else {
                    self.rng.of(0.70, 0.86)
                };
                let drop = droop * self.rng.of(0.5, 1.5) * if k % 2 == 0 { 1.25 } else { 0.5 };
                rim.push(off + d * wide * long + Vec3::Y * (y - drop).max(0.02 * h));
                mid.push(
                    off * 0.5 + d * wide * 0.5 * (0.6 + 0.4 * long) + Vec3::Y * (y + 0.36 * up),
                );
            }
            let jitter = self.rng.of(0.92, 1.08);
            let side =
                |p: Vec3| (p.with_y(0.0).normalize_or(Vec3::X) * 0.85 + Vec3::Y * 0.5).normalize();
            for k in 0..round {
                let l = (k + 1) % round;
                let (r0, r1, m0, m1) = (rim[k], rim[l], mid[k], mid[l]);
                if !self.faceted {
                    // (Darker near the trunk, under the tier above.)
                    let dark = |s: &Self, p: Vec3, f: f32| s.shade(p, side(p), f) * jitter;
                    let rims = [r0, r1].map(|p| dark(self, p, 0.0));
                    let mids = [m0, m1].map(|p| dark(self, p, 0.45));
                    let tip = dark(self, apex, 0.7);
                    let n = |p: [Vec3; 3]| p.map(side);
                    let code = NEEDLES;
                    self.tri(
                        [r0, r1, m0],
                        n([r0, r1, m0]),
                        [rims[0], rims[1], mids[0]],
                        code,
                    );
                    self.tri(
                        [m0, r1, m1],
                        n([m0, r1, m1]),
                        [mids[0], rims[1], mids[1]],
                        code,
                    );
                    self.tri(
                        [m0, m1, apex],
                        [side(m0), side(m1), Vec3::Y],
                        [mids[0], mids[1], tip],
                        code,
                    );
                } else {
                    let out = r0 + r1 - Vec3::Y * (r0.y + r1.y) + Vec3::Y;
                    let close = [
                        ([r0, r1, m0], 0.0),
                        ([m0, r1, m1], 0.12),
                        ([m0, m1, apex], 0.42),
                    ];
                    let rough = [([r0, r1, apex], 0.15)];
                    for &(t, f) in if near { &close[..] } else { &rough[..] } {
                        let mid = (t[0] + t[1] + t[2]) / 3.0;
                        let c = self.shade(mid, side(mid), f) * self.rng.of(0.9, 1.1) * jitter;
                        self.flat(t, out, c, FACET);
                    }
                }
                // The underside, dark.
                if near {
                    let under = Vec3::Y * (y + 0.1 * up);
                    let n =
                        Vec3::new(r0.x + r1.x, -2.0 * wide, r0.z + r1.z).normalize_or(Vec3::NEG_Y);
                    let c = Vec3::new(0.52, 0.58, 0.64);
                    self.tri([r0, r1, under], [n; 3], [c, c, c * 0.75], FACET);
                }
            }
            if !self.faceted && near {
                // Boughs' ragged tips standing out of the rim.
                for k in 0..round {
                    let (p, q) = (rim[k], rim[(k + 1) % round]);
                    for (p, by) in [(p, 0.36), ((p + q) / 2.0, 0.3)] {
                        let long = by * wide.max(0.35) * self.rng.of(0.85, 1.2);
                        self.tip(p, long, jitter);
                    }
                }
            }
        }
    }

    /// The end of a spruce's bough at `p` on its tier's rim, reaching `long` past it.
    fn tip(&mut self, p: Vec3, long: f32, tone: f32) {
        let d = p.with_y(0.0).normalize_or(Vec3::X);
        let across = d.cross(Vec3::Y);
        let seed = (self.rng.next() * 255.0) as u32;
        let tone = tone * self.rng.of(0.9, 1.1);
        let (from, to) = (
            p - d * long * 0.8 + Vec3::Y * 0.22 * long,
            p + d * long * 0.8 - Vec3::Y * 0.3 * long,
        );
        let tilt = self.rng.of(-0.25, 0.25);
        let corner = |a: u32, b: u32| {
            let s = b as f32 - 1.0;
            let along = if a == 0 { from } else { to };
            let at = along + (across + Vec3::Y * tilt) * s * 0.72 * long;
            let n = (d * 0.65 + Vec3::Y * 0.65 + across * s * 0.4).normalize();
            let fold = if a == 0 { 0.35 } else { 0.0 };
            Corner {
                card: [a, b],
                seed,
                ..Self::corner(at, n, self.shade(at, n, fold) * tone, TIP)
            }
        };
        let face = [corner(0, 0), corner(2, 0), corner(2, 2), corner(0, 2)];
        self.faces.push(face);
    }

    /// Today's far trees' forms: a cone on a trunk.
    fn far_spruce(&mut self) {
        let h = self.plan.height;
        let thick = self.plan.shape.trunk().1 * h;
        let bark = self.plan.shape.bark();
        self.tube(
            &[
                (Vec3::Y * -SUNK, thick * 1.2),
                (Vec3::Y * self.plan.foot * 1.5, thick),
            ],
            3,
            bark,
            BARK,
        );
        let foot = self.plan.foot;
        let rim = self.ring(0.85 * foot, 0.92 * self.plan.reach(foot), 0.0);
        self.cone(&rim, Vec3::Y * h, Vec3::Y * foot, 0.2);
    }

    /// A rounded crown of three rings of faces on a trunk.
    fn far_crown(&mut self) {
        let h = self.plan.height;
        let (fork, thick) = self.plan.shape.trunk();
        let low = self.plan.middle.y - 0.94 * self.plan.half;
        if self.plan.shape != Shape::Bush {
            let bark = self.plan.shape.bark();
            let path = [
                (Vec3::Y * -SUNK, 1.2 * thick * h),
                (Vec3::Y * (low + 0.2 * h).max(fork * h), 0.8 * thick * h),
            ];
            self.tube(&path, 3, bark, BARK);
        }
        // How far the clumps reach at a height, all round.
        let reach = |y: f32| {
            let far = (self.plan.blobs.iter()).map(|b| {
                let up = ((y - b.at.y) / b.r.y).clamp(-1.0, 1.0);
                let out = b.r.x * (1.0 - up * up).sqrt();
                if out > 0.0 {
                    b.at.with_y(0.0).length() + out
                } else {
                    0.0
                }
            });
            0.94 * far.fold(0.0, f32::max)
        };
        let (a, b) = (low + 0.32 * (h - low), low + 0.70 * (h - low));
        let wide = [reach(a), reach(b)];
        let lower = self.ring(a, wide[0], 0.0);
        let upper = self.ring(b, wide[1], 0.5);
        let middle = Vec3::Y * (a + b) / 2.0;
        for k in 0..lower.len() {
            let l = (k + 1) % lower.len();
            self.far_face([lower[k], lower[l], upper[k]], middle, 0.0);
            self.far_face([upper[k], upper[l], lower[l]], middle, 0.0);
        }
        self.cone(&lower, Vec3::Y * low, middle, 0.15);
        self.cone(&upper, Vec3::Y * h, middle, 0.0);
    }

    /// Five places round the trunk at height `y`, turned by `by` of a side.
    fn ring(&self, y: f32, radius: f32, by: f32) -> [Vec3; 5] {
        std::array::from_fn(|k| {
            let a = self.plan.turn + (k as f32 + by) * TAU / 5.0;
            Vec3::new(radius * maths::cos(a), y, radius * maths::sin(a))
        })
    }

    fn cone(&mut self, rim: &[Vec3; 5], tip: Vec3, middle: Vec3, fold: f32) {
        for k in 0..rim.len() {
            self.far_face([rim[k], rim[(k + 1) % rim.len()], tip], middle, fold);
        }
    }

    /// A face of a far crown, flat, or soft as the nearer ones are.
    fn far_face(&mut self, p: [Vec3; 3], middle: Vec3, fold: f32) {
        let out = (p[0] + p[1] + p[2]) / 3.0 - middle;
        if self.faceted {
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
            let n = if n.dot(out) < 0.0 { -n } else { n };
            let mid = (p[0] + p[1] + p[2]) / 3.0;
            self.flat(p, out, self.shade(mid, n, fold + 0.1), FACET);
        } else {
            let half = Vec3::new(self.plan.radius, self.plan.half, self.plan.radius);
            let n = p.map(|p| ((p - middle) / half).normalize_or(Vec3::Y));
            let c = std::array::from_fn(|k| self.shade(p[k], n[k], fold + 0.15));
            self.tri(p, n, c, FACET);
        }
    }

    /// The leaves round a hedge's piece: over both its sides and its top.
    fn hedge(&mut self) {
        let Vec3 { x, y, z } = self.plan.shape.piece();
        self.plan.middle = Vec3::Y * 0.5 * y;
        self.plan.half = 0.5 * y;
        // Its section, from one side's foot over the shoulders to the other's (as
        // `fences::hedge`).
        let section = [
            Vec2::new(-z, 0.0),
            Vec2::new(-z, 0.8 * y),
            Vec2::new(-0.45 * z, y),
            Vec2::new(0.45 * z, y),
            Vec2::new(z, 0.8 * y),
            Vec2::new(z, 0.0),
        ];
        let long: f32 = section.windows(2).map(|w| w[0].distance(w[1])).sum();
        let on = |along: f32| {
            let mut left = along * long;
            for w in section.windows(2) {
                let side = w[0].distance(w[1]);
                if left <= side {
                    let way = (w[1] - w[0]) / side;
                    return (w[0] + way * left, Vec2::new(-way.y, way.x));
                }
                left -= side;
            }
            (section[5], Vec2::X)
        };
        let rows = if y > 3.0 { 13 } else { 9 };
        let columns = 6;
        if self.faceted {
            // A bumpy skin, its ends on the body's so that pieces meet.
            let mut places = Vec::new();
            for i in 0..=rows {
                for k in 0..=columns {
                    let (p, n) = on(i as f32 / rows as f32);
                    let end = k == 0 || k == columns;
                    let out = if end {
                        0.03
                    } else {
                        self.rng.of(0.0, 0.17) * z.max(0.4) / 0.45
                    };
                    let slip = if end { 0.0 } else { self.rng.of(-0.07, 0.07) };
                    let p = p + n * out;
                    let k = 2.0 * k as f32 / columns as f32 - 1.0;
                    places.push(Vec3::new((k + slip) * x, p.y.min(1.1 * y), p.x));
                }
            }
            for i in 0..rows {
                for k in 0..columns {
                    let at = |i: usize, k: usize| places[i * (columns + 1) + k];
                    let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
                    for t in [[a, b, c], [a, c, d]] {
                        let mid = (t[0] + t[1] + t[2]) / 3.0;
                        let out = mid - Vec3::new(mid.x, 0.5 * y, 0.0);
                        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Y);
                        let n = if n.dot(out) < 0.0 { -n } else { n };
                        let c = self.shade(mid, n, 0.12) * self.rng.of(0.92, 1.08);
                        self.flat(t, out, c, FACET);
                    }
                }
            }
            return;
        }
        let near = self.level == Level::Near;
        let coarse = if y > 3.0 { 1.45 } else { 1.0 };
        let (apart, code) = if near {
            (0.34 * coarse, LEAVES)
        } else {
            (0.62 * coarse, TUFT)
        };
        // Over the sides and the top, and over the ends (mostly inside the next piece).
        let count = (long * 2.0 * x / (apart * apart)) as usize;
        let ends = (4.0 * y * z / (apart * apart) * 0.8) as usize;
        for i in 0..count + ends {
            let half = self.rng.of(0.6, 0.9) * apart;
            let (p, out) = if i < count {
                let (p, n) = on((i as f32 + self.rng.next()) / count as f32);
                let p = p + n * self.rng.of(-0.02, 0.07);
                // (Not past the piece's ends by much: the next one goes on there.)
                let k = self.rng.of(-1.0, 1.0);
                (Vec3::new(k * x, p.y, p.x), Vec3::new(0.0, n.y, n.x))
            } else {
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let (up, over) = (self.rng.of(0.0, 0.95), self.rng.of(-0.8, 0.8));
                (Vec3::new(side * x, up * y, over * z), Vec3::X * side)
            };
            let face = (out + self.rng.way() * 0.6).normalize_or(Vec3::Y);
            let v = self.rng.way() + Vec3::Y * 0.5;
            let v = (v - face * v.dot(face)).normalize_or(Vec3::X) * half;
            let u = v.cross(face);
            let p = p.with_y(p.y.max(u.y.abs() + v.y.abs()));
            let normal = (out + Vec3::Y * 0.25).normalize();
            let fold = self.rng.of(0.0, 0.35);
            let c = self.shade(p, normal, fold);
            self.card(p, u, v, normal, c, code);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: [Trees; 2] = [Trees::Detailed, Trees::Leafy];

    /// Every ready-made tree at every level it's drawn at, and what it's called.
    fn all(mut check: impl FnMut(Trees, Shape, Level, &[Face], &str)) {
        for style in STYLES {
            for shape in Shape::ALL {
                for variant in 0..shape.variants() {
                    for level in Level::ALL {
                        let faces = draw(style, shape, variant, level);
                        let name = format!("{style:?} {shape:?} {variant} {level:?}");
                        check(style, shape, level, &faces, &name);
                    }
                }
            }
        }
    }

    fn triangles(faces: &[Face]) -> usize {
        (faces.iter())
            .map(|f| if f[2] == f[3] { 1 } else { 2 })
            .sum()
    }

    /// Every tree has every level its style has (a hedge's leaves the nearer ones), as
    /// tall and about as wide at each, and within the levels' budgets.
    #[test]
    fn the_levels_agree() {
        let mut most = std::collections::BTreeMap::<String, (usize, usize)>::new();
        let mut near = (0.0, 0.0);
        all(|style, shape, level, faces, name| {
            let none = (level == Level::Middle && style == Trees::Detailed)
                || (shape.is_hedge() && !matches!(level, Level::Near | Level::Middle));
            assert_eq!(faces.is_empty(), none, "{name}");
            if none {
                return;
            }
            let count = triangles(faces);
            assert!(count <= level.budget(style), "{name}: {count} triangles");
            let entry = (most.entry(format!("{style:?} {level:?} {shape:?}"))).or_default();
            *entry = (entry.0.max(count), entry.1 + count / shape.variants());
            if shape.is_hedge() {
                return;
            }
            let leaves = faces.iter().flatten().filter(|c| leafy(c.code));
            let (mut top, mut wide) = (0.0f32, Vec::new());
            for c in leaves {
                top = top.max(c.at.y / shape.height());
                wide.push(c.at.with_y(0.0).length() / shape.radius());
            }
            wide.sort_by(f32::total_cmp);
            // (A crown's few outermost corners aside.)
            let wide = wide[wide.len() * 97 / 100];
            assert!((0.9..=1.05).contains(&top), "{name}: {top} of its height");
            if level == Level::Near {
                near = (top, wide);
                return;
            }
            assert!((top - near.0).abs() < 0.09, "{name}: {top}, near {near:?}");
            let by = wide / near.1;
            assert!((0.72..1.3).contains(&by), "{name}: {wide}, near {near:?}");
        });
        for (name, (most, mean)) in most {
            println!("{name}: at most {most} triangles, {mean} on average");
        }
    }

    /// Normals of unit length, every place and colour in the range the GPU's words keep, no
    /// face without a size, and nothing under the ground but the trunk's foot.
    #[test]
    fn the_faces_are_sound() {
        all(|_, shape, _, faces, name| {
            for face in faces {
                for c in face {
                    let far = c.at / Vec3::new(shape.radius(), shape.height(), shape.radius());
                    assert!(far.abs().max_element() < 1.99, "{name}: {far}");
                    assert!((c.normal.length() - 1.0).abs() < 1e-3, "{name}: {c:?}");
                    let most = if leafy(c.code) { 2.0 } else { 1.0 };
                    let [lo, hi] = [c.colour.min_element(), c.colour.max_element()];
                    assert!(lo > 0.0 && hi <= most, "{name}: {c:?}");
                    let least = if leafy(c.code) { -0.02 } else { -SUNK - 0.1 };
                    assert!(c.at.y >= least * shape.height().max(1.0), "{name}: {c:?}");
                }
                let [a, b, c, d] = face.map(|c| c.at);
                let size = (b - a).cross(c - a).length() + (c - a).cross(d - a).length();
                assert!(size > 1e-7, "{name}: a face of no size");
            }
        });
    }

    /// No loose parts: from any face of a tree one gets to every other by faces that touch,
    /// or nearly (a leaf's card hangs within a hand's breadth of the next).
    #[test]
    fn the_trees_hang_together() {
        all(|_, shape, level, faces, name| {
            if faces.is_empty() {
                return;
            }
            let near = 0.03 * shape.height().min(8.0);
            let boxes: Vec<(Vec3, Vec3)> = (faces.iter())
                .map(|f| {
                    let (lo, hi) = (f.iter()).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| {
                        (lo.min(c.at), hi.max(c.at))
                    });
                    (lo - near / 2.0, hi + near / 2.0)
                })
                .collect();
            let mut found = vec![false; boxes.len()];
            let mut next = vec![0];
            found[0] = true;
            while let Some(i) = next.pop() {
                for k in 0..boxes.len() {
                    if !found[k]
                        && boxes[i].0.cmple(boxes[k].1).all()
                        && boxes[k].0.cmple(boxes[i].1).all()
                    {
                        found[k] = true;
                        next.push(k);
                    }
                }
            }
            let loose = found.iter().filter(|&&f| !f).count();
            assert_eq!(
                loose,
                0,
                "{name}: loose faces of {} at {level:?}",
                faces.len()
            );
        });
    }

    /// The words hold what was drawn, in whole runs from whole units on, the same every
    /// time; how long they take to make and how much memory they are.
    #[test]
    fn the_words_hold_every_tree() {
        for style in STYLES {
            let start = std::time::Instant::now();
            let made = Made::make(style);
            println!(
                "{style:?}: {} faces, {:.0} KB, made in {:.0} ms",
                made.words.len() / 4,
                made.words.len() as f32 * 16.0 / 1024.0,
                start.elapsed().as_secs_f32() * 1000.0
            );
            assert_eq!(made.words.len() % (4 * UNIT), 0);
            // (An entry's upper half numbers the units.)
            assert!(made.words.len() / (4 * UNIT) < 1 << 16);
            for shape in Shape::ALL {
                for variant in 0..shape.variants() {
                    for level in Level::ALL {
                        let faces = draw(style, shape, variant, level);
                        let runs = made.runs(shape, variant, level);
                        assert_eq!(runs.count as usize, faces.len().div_ceil(level.run()));
                        let first = runs.first as usize * UNIT * 4;
                        let words = &made.words[first..][..runs.count as usize * level.run() * 4];
                        let (drawn, rest) = words.split_at(4 * faces.len());
                        for (word, c) in drawn.iter().zip(faces.iter().flatten()) {
                            assert_eq!(*word, c.words(shape.height(), shape.radius()));
                            let y = (word[0] >> 16) as u16 as i16 as f32 / 32767.0 * 2.0;
                            assert!((y * shape.height() - c.at.y).abs() < 1e-3);
                        }
                        assert!(rest.iter().all(|w| *w == [0; 4]));
                    }
                }
            }
        }
        assert!(Made::of(Trees::Simple).is_none());
    }
}
