//! A cluster laid out (`Cluster::pieces`): its look's blocks as flat quads, in as few
//! pieces as draw it, each a mesh made once (`cockpit::cluster`). What moves or changes is
//! in the vertices too: each knows when it's lit (`Vertex::when`), so while driving a piece
//! is only told its reading. Laying out checks the look as well: whatever a server sends,
//! it's refused, not drawn, unless it's within the slot and the bounds here.

use super::glyphs;
use super::look::*;
use super::{Cluster, SLOT_HEIGHT, SLOT_WIDTH};
use crate::maths;

/// The most of each thing a look has.
const COLOURS: usize = 32;
const BLOCKS: usize = 64;
const MARKS: usize = 12;
const POINTS: usize = 12;
const LAMPS: usize = 16;
const TIMES: u16 = 32;
const TEXT: usize = 16;
pub const PLACES: u8 = 4;
/// The most ticks, numbers or steps one mark has, layers a look has, quads it's made of.
const STEPS: f32 = 200.0;
const LAYERS: u32 = 250;
const QUADS: usize = 8000;
/// The largest length or angle anything is given (mm, degrees), the longest name.
const LARGEST: f32 = 1000.0;
const NAME: usize = 16;
/// How far in front of or behind the slot's face something is at most (mm).
const LIFT: f32 = 15.0;
/// How far out of the slot a corner may be (mm; rounding).
const SLACK: f32 = 0.05;

/// The colours by day and by night of something lit and dark (`None`: not seen).
pub type Inks = [Option<Rgb>; 4];

/// A corner of a piece's quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Where it is (m), on the slot's face or from the piece's pivot.
    pub at: [f32; 3],
    /// Lit by day and by night, dark by day and by night.
    pub inks: Inks,
    pub when: When,
    /// Its place in the order things are drawn over each other.
    pub layer: u32,
}

/// When a corner is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Always,
    /// While the reading (a share of the scale) is past the first and not past the second.
    Within([f32; 2]),
    /// While the digits' `place` (from the right) shows one of the things in `shows` (bits:
    /// `glyphs::SHOWN`'s), and that many digits show in all (0: any number).
    Shows {
        place: u8,
        shows: u16,
        count: u8,
    },
}

/// What a piece is told while driving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reads {
    /// A signal's share of a scale from the first to the second.
    Share(Signal, [f32; 2]),
    /// A signal as a number of so many places at most.
    Number(Signal, u8),
    /// An indicator's side.
    Blink(Side),
}

/// How a needle's piece moves with its reading, from 0 to 1 (m, degrees clockwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moves {
    Turns { at: At, from: f32, to: f32 },
    Slides { from: At, to: At },
}

/// Part of a cluster drawn as one mesh: quads, four corners each, counter-clockwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub reads: Option<Reads>,
    pub moves: Option<Moves>,
    pub corners: Vec<Vertex>,
}

type Fallible<T> = Result<T, String>;

/// A point `r` from `at` at `angle` (degrees clockwise from straight up).
fn round_at(at: At, r: f32, angle: f32) -> At {
    let (sin, cos) = maths::sin_cos(angle.to_radians());
    [at[0] + r * sin, at[1] + r * cos]
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A line of a scale's path at a share of it: a point and the way in from there.
#[derive(Clone, Copy)]
struct Across {
    at: At,
    inward: At,
}

impl Across {
    fn inset(self, inset: f32) -> At {
        [0, 1].map(|k| self.at[k] + self.inward[k] * inset)
    }
}

impl Path {
    /// The angles it goes from and to, the red part starting at `red` (a share).
    fn angles(&self, red: Option<f32>) -> [f32; 2] {
        match *self {
            Path::Arc {
                from,
                to,
                red_at: Some(red_at),
                ..
            } if red.is_some() => {
                let from = red_at - (to - from) * red.unwrap_or(0.0);
                [from, from + (to - self.start())]
            }
            Path::Arc { from, to, .. } | Path::Square { from, to, .. } => [from, to],
            Path::Line { .. } => [0.0; 2],
        }
    }

    fn start(&self) -> f32 {
        match *self {
            Path::Arc { from, .. } | Path::Square { from, .. } => from,
            Path::Line { .. } => 0.0,
        }
    }

    fn across(&self, share: f32, angles: [f32; 2]) -> Across {
        let angle = mix(angles[0], angles[1], share);
        match *self {
            Path::Arc { at, radius, .. } => {
                let out = round_at([0.0; 2], 1.0, angle);
                Across {
                    at: round_at(at, radius, angle),
                    inward: out.map(|x| -x),
                }
            }
            Path::Square { at, half, cut, .. } => {
                // (An inset is measured to a smaller square, so along the ray it's longer
                // towards the corners.)
                let [x, y] = round_at([0.0; 2], 1.0, angle);
                let (longer, both) = (x.abs().max(y.abs()), x.abs() + y.abs());
                let reach = (1.0 / longer).min((2.0 - cut / half) / both);
                Across {
                    at: [at[0] + x * reach * half, at[1] + y * reach * half],
                    inward: [-x * reach, -y * reach],
                }
            }
            Path::Line { from, to } => {
                let (x, y) = (to[0] - from[0], to[1] - from[1]);
                let length = (x * x + y * y).sqrt();
                Across {
                    at: [mix(from[0], to[0], share), mix(from[1], to[1], share)],
                    inward: [y / length, -x / length],
                }
            }
        }
    }

    /// How far it is round it `inset` in (mm).
    fn length(&self, inset: f32, angles: [f32; 2]) -> f32 {
        let sweep = (angles[1] - angles[0]).abs().to_radians();
        match *self {
            Path::Arc { radius, .. } => sweep * (radius - inset).abs(),
            Path::Square { half, .. } => sweep * (half - inset).abs(),
            Path::Line { from, to } => {
                let (x, y) = (to[0] - from[0], to[1] - from[1]);
                (x * x + y * y).sqrt()
            }
        }
    }

    /// How finely a band from one share to another is cut.
    fn cuts(&self, shares: f32, angles: [f32; 2]) -> usize {
        match self {
            Path::Line { .. } => 1,
            _ => ((angles[1] - angles[0]).abs() * shares / 4.58)
                .ceil()
                .max(1.0) as usize,
        }
    }

    fn check(&self) -> Fallible<()> {
        let sizes = match *self {
            Path::Arc {
                at,
                radius,
                from,
                to,
                red_at,
            } => {
                if radius <= 0.0 || from == to || (to - from).abs() > 360.0 {
                    return Err("an arc has a radius and goes at most once round".into());
                }
                vec![at[0], at[1], radius, from, to, red_at.unwrap_or(0.0)]
            }
            Path::Square {
                at,
                half,
                cut,
                from,
                to,
            } => {
                if half <= 0.0 || from == to || (to - from).abs() > 360.0 {
                    return Err("a square has a size and goes at most once round".into());
                }
                if !(0.0..=half).contains(&cut) {
                    return Err("a square's corners are cut by at most half its side".into());
                }
                vec![at[0], at[1], half, from, to]
            }
            Path::Line { from, to } => {
                if from == to {
                    return Err("a line goes somewhere".into());
                }
                vec![from[0], from[1], to[0], to[1]]
            }
        };
        sane(&sizes)
    }
}

/// Numbers no arithmetic here goes wrong with.
fn sane(sizes: &[f32]) -> Fallible<()> {
    match sizes.iter().all(|x| x.is_finite() && x.abs() <= LARGEST) {
        true => Ok(()),
        false => Err(format!(
            "sizes and angles are numbers up to {LARGEST} either way"
        )),
    }
}

/// `of` values, at least 0 and finite.
fn sized(sizes: &[f32]) -> Fallible<()> {
    sane(sizes)?;
    match sizes.iter().all(|&x| x > 0.0) {
        true => Ok(()),
        false => Err("a width, height or radius is more than 0".into()),
    }
}

impl Font {
    fn check(&self) -> Fallible<()> {
        sized(&[self.height, self.weight, self.stretch])?;
        sane(&[self.slant])?;
        match self.height >= 1.0
            && self.weight <= 0.4
            && self.slant.abs() <= 0.5
            && (0.3..=3.0).contains(&self.stretch)
        {
            true => Ok(()),
            false => Err(
                "characters are at least 1 mm tall, their strokes up to 0.4 of that wide, \
                          they lean up to 0.5 and are stretched 0.3 to 3 times"
                    .into(),
            ),
        }
    }

    fn width(&self, n: usize) -> f32 {
        glyphs::width(n) * self.height * self.stretch
    }

    /// Where a character's point is, of a text starting at `x` (its middle at `y`).
    fn place(&self, [x, y]: At, i: usize, [px, py]: At) -> At {
        let h = self.height;
        let along = i as f32 * glyphs::PITCH * self.stretch
            + px * glyphs::WIDTH / 0.6 * self.stretch
            + self.slant * (py - 0.5);
        [x + along * h, y + (py - 0.5) * h]
    }
}

/// Where a text `width` wide starts, aligned at `x`.
fn start(align: Align, x: f32, width: f32) -> f32 {
    match align {
        Align::Left => x,
        Align::Centre => x - width / 2.0,
        Align::Right => x - width,
    }
}

/// What a scale's marks need of it.
struct Scale<'a> {
    signal: Signal,
    path: &'a Path,
    angles: [f32; 2],
    range: [f32; 2],
    red: Option<[f32; 2]>,
}

impl Scale<'_> {
    fn share(&self, value: f32) -> f32 {
        (value - self.range[0]) / (self.range[1] - self.range[0])
    }

    /// The multiples of `every` on `part` of it. (An end of the red part is red.)
    fn values(&self, every: f32, part: Part) -> Fallible<Vec<f32>> {
        let span = self.range[1] - self.range[0];
        if !(every.is_finite() && every > 0.0 && span / every <= STEPS) {
            return Err(format!("a mark has 1 to {STEPS} steps on its scale"));
        }
        let near = 1e-3 * span;
        let first = ((self.range[0] - near) / every).ceil() as i32;
        let last = ((self.range[1] + near) / every).floor() as i32;
        Ok((first..=last)
            .map(|k| k as f32 * every)
            .filter(|value| {
                let red = (self.red)
                    .is_some_and(|[from, to]| *value >= from - near && *value <= to + near);
                match part {
                    Part::All => true,
                    Part::Plain => !red,
                    Part::Red => red,
                }
            })
            .collect())
    }

    /// The stretches (shares) `part` of it is.
    fn stretches(&self, part: Part) -> Vec<[f32; 2]> {
        let red = self
            .red
            .map(|red| red.map(|v| self.share(v).clamp(0.0, 1.0)));
        let all = match (part, red) {
            (Part::All, _) | (Part::Plain, None) => vec![[0.0, 1.0]],
            (Part::Red, None) => Vec::new(),
            (Part::Red, Some(red)) => vec![red],
            (Part::Plain, Some([from, to])) => vec![[0.0, from], [to, 1.0]],
        };
        all.into_iter().filter(|[a, b]| b - a > 1e-4).collect()
    }
}

/// The insets at a share of a scale.
fn insets(inset: [f32; 2], end: Option<[f32; 2]>, share: f32) -> [f32; 2] {
    let end = end.unwrap_or(inset);
    [0, 1].map(|k| mix(inset[k], end[k], share))
}

struct Maker<'a> {
    cluster: &'a Cluster,
    pieces: Vec<Piece>,
    lift: f32,
    /// What follows is seen only while this reading is there (`Block::While`).
    during: Option<(Reads, When)>,
    layer: u32,
    quads: usize,
}

impl Maker<'_> {
    /// The colours of something lit in one colour and dark in another.
    fn inks(&self, lit: Option<&str>, dark: Option<&str>) -> Fallible<Inks> {
        let find = |name: Option<&str>| -> Fallible<[Option<Rgb>; 2]> {
            let Some(name) = name else {
                return Ok([None; 2]);
            };
            let colour = (self.cluster.look.colours.iter())
                .find(|colour| colour.name == name)
                .ok_or_else(|| format!("there's no colour {name:?}"))?;
            Ok([Some(colour.day), Some(colour.night.unwrap_or(colour.day))])
        };
        let ([a, b], [c, d]) = (find(lit)?, find(dark)?);
        Ok([a, b, c, d])
    }

    fn plain(&self, colour: &str) -> Fallible<Inks> {
        self.inks(Some(colour), None)
    }

    /// The piece for what comes next: the last one, unless that moves or reads something else.
    fn piece(&mut self, reads: Option<Reads>) {
        let reads = reads.or(self.during.map(|(reads, _)| reads));
        let goes_on = self.pieces.last_mut().is_some_and(|last| {
            let same = last.moves.is_none()
                && (reads.is_none() || last.reads.is_none() || last.reads == reads);
            if same && reads.is_some() {
                last.reads = reads;
            }
            same
        });
        if !goes_on {
            self.pieces.push(Piece {
                reads,
                ..Piece::default()
            });
        }
    }

    /// What comes next is drawn over all before.
    fn over(&mut self) -> Fallible<()> {
        self.layer += 1;
        match self.layer <= LAYERS {
            true => Ok(()),
            false => Err(format!("at most {LAYERS} things one over the other")),
        }
    }

    /// A quad (a triangle's last corner twice) in the current piece, each corner lit `when`.
    fn quad(&mut self, at: [At; 4], inks: Inks, when: [When; 4]) -> Fallible<()> {
        self.quads += 1;
        if self.quads > QUADS {
            return Err(format!("it takes more than {QUADS} quads"));
        }
        // Counter-clockwise seen from the driver (the shoelace's sign).
        let area: f32 = (0..4)
            .map(|i| {
                let (a, b) = (at[i], at[(i + 1) % 4]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        let (layer, lift) = (self.layer, self.lift);
        let during = self.during.map_or(When::Always, |(_, when)| when);
        let when = when.map(|when| if when == When::Always { during } else { when });
        let mut corners: [Vertex; 4] = std::array::from_fn(|i| Vertex {
            at: [at[i][0], at[i][1], lift],
            inks,
            when: when[i],
            layer,
        });
        if area < 0.0 {
            corners.reverse();
        }
        let piece = self.pieces.last_mut().ok_or("nothing to draw on")?;
        piece.corners.extend(corners);
        Ok(())
    }

    /// A convex shape.
    fn shape(&mut self, points: &[At], inks: Inks, when: When) -> Fallible<()> {
        let mut i = 1;
        while i + 1 < points.len() {
            let last = points[(i + 2).min(points.len() - 1)];
            let quad = [points[0], points[i], points[i + 1], last];
            self.quad(quad, inks, [when; 4])?;
            i += 2;
        }
        Ok(())
    }

    /// A stroke from `a` to `b`, `width` wide, ending square there.
    fn line(&mut self, a: At, b: At, width: f32, inks: Inks, when: When) -> Fallible<()> {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let length = (x * x + y * y).sqrt().max(1e-6);
        let side = [-y / length * width / 2.0, x / length * width / 2.0];
        let quad = [
            [a[0] - side[0], a[1] - side[1]],
            [b[0] - side[0], b[1] - side[1]],
            [b[0] + side[0], b[1] + side[1]],
            [a[0] + side[0], a[1] + side[1]],
        ];
        self.quad(quad, inks, [when; 4])
    }

    /// A stroke reaching half its width past both ends, so strokes meeting at a corner join.
    fn stroke(&mut self, a: At, b: At, width: f32, inks: Inks, when: When) -> Fallible<()> {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let past = width / 2.0 / (x * x + y * y).sqrt().max(1e-6);
        let on = [x * past, y * past];
        let (a, b) = ([a[0] - on[0], a[1] - on[1]], [b[0] + on[0], b[1] + on[1]]);
        self.line(a, b, width, inks, when)
    }

    /// Text starting at `from` (its middle's height).
    fn text(&mut self, text: &str, from: At, font: &Font, inks: Inks, when: When) -> Fallible<()> {
        for (i, c) in text.chars().enumerate() {
            for line in glyphs::strokes(c) {
                for pair in line.windows(2) {
                    let [a, b] = [pair[0], pair[1]].map(|p| font.place(from, i, p));
                    self.stroke(a, b, font.weight * font.height, inks, when)?;
                }
            }
        }
        Ok(())
    }

    /// One large character, its strokes' corners mitred (the squares `stroke` joins them
    /// with would show).
    fn figure(&mut self, c: char, from: At, font: &Font, inks: Inks, when: When) -> Fallible<()> {
        let half = font.weight * font.height / 2.0;
        for line in glyphs::strokes(c) {
            let points: Vec<At> = line.iter().map(|&p| font.place(from, 0, p)).collect();
            let n = points.len();
            let near = |a: At, b: At| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-3 * half;
            let closed = near(points[0], points[n - 1]);
            let along = |i: usize| {
                let (a, b) = (points[i], points[i + 1]);
                let (x, y) = (b[0] - a[0], b[1] - a[1]);
                let length = (x * x + y * y).sqrt().max(1e-6);
                [x / length, y / length]
            };
            let mut round = Vec::new();
            // Each segment's corners at its two ends, on its left and its right.
            for i in 0..n - 1 {
                let way = along(i);
                let mut end = |at: At, other: Option<At>, forward: f32| -> [At; 2] {
                    let side = [-way[1], way[0]];
                    let turn = other.map(|o| {
                        let bend = [side[0] - o[1], side[1] + o[0]];
                        (bend, 1.0 + way[0] * o[0] + way[1] * o[1])
                    });
                    match turn {
                        // (Not one sharper than some 70 degrees, whose tip would stick out: rounded.)
                        Some((bend, both)) if both > 0.65 => {
                            let k = half / both;
                            [
                                [at[0] + bend[0] * k, at[1] + bend[1] * k],
                                [at[0] - bend[0] * k, at[1] - bend[1] * k],
                            ]
                        }
                        Some(_) => {
                            if forward > 0.0 {
                                round.push(at);
                            }
                            [
                                [at[0] + side[0] * half, at[1] + side[1] * half],
                                [at[0] - side[0] * half, at[1] - side[1] * half],
                            ]
                        }
                        None => {
                            let past = [
                                at[0] + way[0] * half * forward,
                                at[1] + way[1] * half * forward,
                            ];
                            [
                                [past[0] + side[0] * half, past[1] + side[1] * half],
                                [past[0] - side[0] * half, past[1] - side[1] * half],
                            ]
                        }
                    }
                };
                let before = match i {
                    0 if closed => Some(along(n - 2)),
                    0 => None,
                    _ => Some(along(i - 1)),
                };
                let after = match i + 2 < n {
                    true => Some(along(i + 1)),
                    false if closed => Some(along(0)),
                    false => None,
                };
                let ([a, b], [c, d]) =
                    (end(points[i], before, -1.0), end(points[i + 1], after, 1.0));
                self.quad([a, b, d, c], inks, [when; 4])?;
            }
            for at in round {
                let points: Vec<At> = (0..10)
                    .map(|k| round_at(at, half, 36.0 * k as f32))
                    .collect();
                self.shape(&points, inks, when)?;
            }
        }
        Ok(())
    }

    /// A band along a scale between two shares, `insets` in, lit from `lit` on there.
    fn band(
        &mut self,
        scale: &Scale,
        [from, to]: [f32; 2],
        inset: ([f32; 2], Option<[f32; 2]>),
        gap: f32,
        inks: Inks,
        lit: impl Fn(f32) -> When,
    ) -> Fallible<()> {
        let cuts = scale.path.cuts(to - from, scale.angles);
        for i in 0..cuts {
            let ends = [i, i + 1].map(|k| mix(from, to, k as f32 / cuts as f32));
            let mut quad = [[0.0; 2]; 4];
            for (k, share) in ends.into_iter().enumerate() {
                let across = scale.path.across(share, scale.angles);
                let [a, b] = insets(inset.0, inset.1, share).map(|inset| across.inset(inset));
                // A gap's half at a step's end, square to the way in.
                let trim = match (k, i) {
                    (0, 0) => gap / 2.0,
                    (1, last) if last + 1 == cuts => -gap / 2.0,
                    _ => 0.0,
                };
                let sweep = if scale.angles[1] < scale.angles[0] {
                    -1.0
                } else {
                    1.0
                };
                let on = [-across.inward[1] * sweep, across.inward[0] * sweep];
                let shift = |p: At| [p[0] + on[0] * trim, p[1] + on[1] * trim];
                quad[if k == 0 { 0 } else { 3 }] = shift(a);
                quad[if k == 0 { 1 } else { 2 }] = shift(b);
            }
            let when = [lit(ends[0]), lit(ends[0]), lit(ends[1]), lit(ends[1])];
            self.quad(quad, inks, when)?;
        }
        Ok(())
    }

    fn mark(&mut self, scale: &Scale, mark: &Mark) -> Fallible<()> {
        self.over()?;
        let reads = Some(Reads::Share(scale.signal, scale.range));
        match mark {
            Mark::Ticks {
                every,
                inset,
                width,
                colour,
                on,
            } => {
                sane(inset)?;
                sized(&[*width])?;
                let inks = self.plain(colour)?;
                self.piece(None);
                for value in scale.values(*every, *on)? {
                    let across = scale.path.across(scale.share(value), scale.angles);
                    let [a, b] = inset.map(|inset| across.inset(inset));
                    self.line(a, b, *width, inks, When::Always)?;
                }
            }
            Mark::Numbers {
                every,
                inset,
                end,
                font,
                colour,
                now,
                on,
            } => {
                sane(&[*inset, end.unwrap_or(0.0)])?;
                font.check()?;
                let written = |value: f32| match scale.signal {
                    Signal::Revs => format!("{}", (value / 1000.0).round()),
                    _ => format!("{}", (value * 10.0).round() / 10.0),
                };
                // As tall as the room between any two neighbours leaves them (on the whole
                // scale, so its red part's are as tall as the others).
                let all = scale.values(*every, Part::All)?;
                let long: Vec<usize> = all.iter().map(|&value| written(value).len()).collect();
                if long.iter().any(|&long| long > 5) {
                    return Err("a scale's numbers have at most 5 characters".into());
                }
                let widest = (long.windows(2))
                    .map(|two| (two[0] + two[1]) as f32 / 2.0)
                    .fold(1.0, f32::max);
                let step = every / (scale.range[1] - scale.range[0]);
                let mut font = font.clone();
                let middle = inset + 0.6 * font.height;
                let room = scale.path.length(middle, scale.angles) * step;
                let width = glyphs::PITCH * widest * font.stretch;
                font.height = font.height.min(room / width);
                let inks = match now {
                    Some(now) => self.inks(Some(now), Some(colour))?,
                    None => self.plain(colour)?,
                };
                self.piece(now.as_ref().and(reads));
                for value in scale.values(*every, *on)? {
                    let text = written(value);
                    let share = scale.share(value);
                    let inset = mix(*inset, end.unwrap_or(*inset), share);
                    let across = scale.path.across(share, scale.angles);
                    let half = [font.width(text.len()) / 2.0, font.height / 2.0];
                    let [x, y] = across.inward;
                    let length = (x * x + y * y).sqrt();
                    let reach =
                        (half[0] * (x / length).abs() + half[1] * (y / length).abs()) / length;
                    let [x, y] = across.inset(inset + reach);
                    let when = match now {
                        Some(_) => When::Within([share - step / 2.0, share + step / 2.0]),
                        None => When::Always,
                    };
                    self.text(&text, [x - half[0], y], &font, inks, when)?;
                }
            }
            Mark::Band {
                inset,
                end,
                colour,
                on,
            } => {
                sane(inset)?;
                sane(&end.unwrap_or_default())?;
                let inks = self.plain(colour)?;
                self.piece(None);
                for stretch in scale.stretches(*on) {
                    self.band(scale, stretch, (*inset, *end), 0.0, inks, |_| When::Always)?;
                }
            }
            Mark::Fill {
                inset,
                end,
                every,
                gap,
                colour,
                dark,
                on,
            } => {
                sane(inset)?;
                sane(&end.unwrap_or_default())?;
                sane(&[*gap])?;
                let inks = self.inks(Some(colour), dark.as_deref())?;
                self.piece(reads);
                let stretches = scale.stretches(*on);
                let Some(every) = every else {
                    for stretch in stretches {
                        self.band(scale, stretch, (*inset, *end), 0.0, inks, |share| {
                            When::Within([share, 2.0])
                        })?;
                    }
                    return Ok(());
                };
                // Each step lit as the reading passes its middle.
                let step = every / (scale.range[1] - scale.range[0]);
                for value in scale.values(*every, Part::All)? {
                    let from = scale.share(value);
                    let (to, middle) = (from + step, from + step / 2.0);
                    let here = stretches.iter().any(|[a, b]| (*a..*b).contains(&middle));
                    if here && to <= 1.0 + 1e-3 {
                        let when = When::Within([middle, 2.0]);
                        let inset = (*inset, *end);
                        self.band(scale, [from, to], inset, gap.max(0.0), inks, |_| when)?;
                    }
                }
            }
            Mark::Needle {
                inset,
                width,
                colour,
                weight,
            } => {
                sane(inset)?;
                sized(width)?;
                if let Some([inset, radius]) = weight {
                    sane(&[*inset])?;
                    sized(&[*radius])?;
                }
                let inks = self.plain(colour)?;
                // Along +y from the pivot, or from the line's start the other way in.
                let (moves, up) = match *scale.path {
                    Path::Arc { at, radius, .. } => (
                        Moves::Turns {
                            at,
                            from: scale.angles[0],
                            to: scale.angles[1],
                        },
                        [0.0, radius, 0.0, -1.0],
                    ),
                    Path::Square { at, half, .. } => (
                        Moves::Turns {
                            at,
                            from: scale.angles[0],
                            to: scale.angles[1],
                        },
                        [0.0, half, 0.0, -1.0],
                    ),
                    Path::Line { from, to } => {
                        let inward = scale.path.across(0.0, scale.angles).inward;
                        (Moves::Slides { from, to }, [0.0, 0.0, inward[0], inward[1]])
                    }
                };
                let along = |inset: f32| [up[0] + up[2] * inset, up[1] + up[3] * inset];
                let ([tip, tail], side) = (inset.map(along), [-up[3], up[2]]);
                let off = |[x, y]: At, by: f32| [x + side[0] * by, y + side[1] * by];
                self.pieces.push(Piece {
                    reads,
                    moves: Some(moves),
                    corners: Vec::new(),
                });
                let [thick, thin] = width.map(|width| width / 2.0);
                let quad = [
                    off(tail, -thick),
                    off(tail, thick),
                    off(tip, thin),
                    off(tip, -thin),
                ];
                self.quad(quad, inks, [When::Always; 4])?;
                if let Some([inset, radius]) = *weight {
                    self.disc(along(inset), radius, 16, inks)?;
                }
            }
        }
        Ok(())
    }

    fn disc(&mut self, at: At, radius: f32, sides: u16, inks: Inks) -> Fallible<()> {
        let points: Vec<At> = (0..sides)
            .map(|i| round_at(at, radius, 360.0 * f32::from(i) / f32::from(sides)))
            .collect();
        self.shape(&points, inks, When::Always)
    }

    fn block(&mut self, block: &Block) -> Fallible<()> {
        self.over()?;
        match block {
            Block::Lift(lift) => {
                if !lift.is_finite() || lift.abs() > LIFT {
                    return Err(format!("a lift is up to {LIFT} mm either way"));
                }
                self.lift = *lift;
            }
            Block::While { reads, within } => {
                let range = reads.range(self.cluster);
                if within[0] >= within[1] || within.iter().any(|x| x.is_nan() || x.abs() > 1e5) {
                    return Err("a signal is between two numbers, the lower first".into());
                }
                // (Past the scale's ends where it goes up to them: an empty tank, a pegged needle.)
                let share = |x: f32| (x - range[0]) / (range[1] - range[0]);
                let from = Some(share(within[0])).filter(|&x| x > 0.0).unwrap_or(-1.0);
                let to = Some(share(within[1])).filter(|&x| x < 1.0).unwrap_or(2.0);
                self.during = Some((Reads::Share(*reads, range), When::Within([from, to])));
            }
            Block::Always => self.during = None,
            Block::Box {
                at,
                size,
                cut,
                times,
                step,
                colour,
            } => {
                sane(at)?;
                sane(step)?;
                sized(size)?;
                let [w, h] = size.map(|size| size / 2.0);
                if !(0.0..=w.min(h)).contains(cut) {
                    return Err("a box's corners are cut by at most half its side".into());
                }
                let inks = self.plain(colour)?;
                self.piece(None);
                for [x, y] in again(*at, *times, *step)? {
                    let points: Vec<At> = match *cut {
                        0.0 => [(-w, -h), (w, -h), (w, h), (-w, h)].to_vec(),
                        k => vec![
                            (k - w, -h),
                            (w - k, -h),
                            (w, k - h),
                            (w, h - k),
                            (w - k, h),
                            (k - w, h),
                            (-w, h - k),
                            (-w, k - h),
                        ],
                    }
                    .into_iter()
                    .map(|(dx, dy)| [x + dx, y + dy])
                    .collect();
                    self.shape(&points, inks, When::Always)?;
                }
            }
            Block::Shape {
                points,
                times,
                step,
                colour,
            } => {
                sane(step)?;
                if !(3..=POINTS).contains(&points.len()) {
                    return Err(format!("a shape has 3 to {POINTS} points"));
                }
                points.iter().try_for_each(|point| sane(point))?;
                let turns = (0..points.len()).map(|i| {
                    let [a, b, c] = [0, 1, 2].map(|k| points[(i + k) % points.len()]);
                    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
                });
                let (left, right) = turns.fold((false, false), |(left, right), turn| {
                    (left || turn > 1e-3, right || turn < -1e-3)
                });
                if left == right {
                    return Err("a shape is convex (several make any other)".into());
                }
                let inks = self.plain(colour)?;
                self.piece(None);
                for [x, y] in again([0.0; 2], *times, *step)? {
                    let points: Vec<At> = points.iter().map(|p| [p[0] + x, p[1] + y]).collect();
                    self.shape(&points, inks, When::Always)?;
                }
            }
            Block::Disc {
                at,
                radius,
                sides,
                colour,
            } => {
                sane(at)?;
                sized(&[*radius])?;
                sides_fine(*sides)?;
                let inks = self.plain(colour)?;
                self.piece(None);
                self.disc(*at, *radius, *sides, inks)?;
            }
            Block::Ring {
                at,
                radii,
                sides,
                colour,
            } => {
                sane(at)?;
                sized(radii)?;
                sides_fine(*sides)?;
                let inks = self.plain(colour)?;
                self.piece(None);
                for i in 0..*sides {
                    let [a, b] = [i, i + 1].map(|i| 360.0 * f32::from(i) / f32::from(*sides));
                    let quad = [
                        round_at(*at, radii[0], a),
                        round_at(*at, radii[1], a),
                        round_at(*at, radii[1], b),
                        round_at(*at, radii[0], b),
                    ];
                    self.quad(quad, inks, [When::Always; 4])?;
                }
            }
            Block::Line {
                from,
                to,
                width,
                colour,
            } => {
                sane(from)?;
                sane(to)?;
                sized(&[*width])?;
                let inks = self.plain(colour)?;
                self.piece(None);
                self.line(*from, *to, *width, inks, When::Always)?;
            }
            Block::Text {
                text,
                at,
                colour,
                font,
                align,
            } => {
                sane(at)?;
                font.check()?;
                let n = text.chars().count();
                if n == 0 || n > TEXT || text.chars().any(|c| !glyphs::HAS.contains(c)) {
                    return Err(format!(
                        "{text:?}: a text is 1 to {TEXT} of these: {}",
                        glyphs::HAS
                    ));
                }
                let inks = self.plain(colour)?;
                self.piece(None);
                let from = [start(*align, at[0], font.width(n)), at[1]];
                self.text(text, from, font, inks, When::Always)?;
            }
            Block::Scale {
                reads,
                along,
                range,
                red,
                marks,
            } => {
                along.check()?;
                let range = range.unwrap_or_else(|| reads.range(self.cluster));
                let red = red.or_else(|| match reads {
                    Signal::Revs => Some([f32::from(self.cluster.red), range[1]]),
                    _ => None,
                });
                let fine = |[from, to]: [f32; 2]| {
                    from.is_finite() && to.is_finite() && from.abs() < 1e5 && to.abs() < 1e5
                };
                if !fine(range) || range[1] - range[0] < 1e-3 || !red.is_none_or(fine) {
                    return Err("a scale goes up from one reading to another".into());
                }
                if marks.len() > MARKS {
                    return Err(format!("a scale has at most {MARKS} marks"));
                }
                let mut scale = Scale {
                    signal: *reads,
                    path: along,
                    angles: [0.0; 2],
                    range,
                    red,
                };
                scale.angles = along.angles(red.map(|[from, _]| scale.share(from)));
                for mark in marks {
                    self.mark(&scale, mark)?;
                }
            }
            Block::Digits {
                reads,
                at,
                places,
                font,
                segments,
                align,
                colour,
                dark,
            } => {
                sane(at)?;
                font.check()?;
                if !(1..=PLACES).contains(places) || *reads == Signal::Boost {
                    return Err(format!(
                        "digits have 1 to {PLACES} places and don't read the boost"
                    ));
                }
                let inks = self.inks(Some(colour), dark.as_deref())?;
                self.piece(Some(Reads::Number(*reads, *places)));
                // Standing still from the right, or for every number of digits there may be.
                let still = dark.is_some() || *align == Align::Right;
                let align = if dark.is_some() { Align::Right } else { *align };
                let counts = if still { 0..=0 } else { 1..=*places };
                for count in counts {
                    let n = if count == 0 { *places } else { count };
                    let from = start(align, at[0], font.width(usize::from(n)));
                    for place in 0..n {
                        let i = usize::from(n - 1 - place);
                        let x = from + i as f32 * glyphs::PITCH * font.height * font.stretch;
                        self.digit([x, at[1]], font, *segments, inks, |shows| When::Shows {
                            place,
                            shows,
                            count,
                        })?;
                    }
                }
            }
            Block::Lamps {
                reads,
                from,
                to,
                shape,
                on,
                lamps,
            } => {
                sane(from)?;
                sane(to)?;
                sane(on)?;
                if !(1..=LAMPS).contains(&lamps.len()) {
                    return Err(format!("a row has 1 to {LAMPS} lamps"));
                }
                match shape {
                    Lamp::Round(radius) => sized(&[*radius])?,
                    Lamp::Box(size) => sized(size)?,
                }
                let range = reads.range(self.cluster);
                let whole = match reads {
                    Signal::Revs => f32::from(self.cluster.red) / range[1],
                    _ => 1.0,
                };
                self.piece(Some(Reads::Share(*reads, range)));
                let steps = (lamps.len() - 1).max(1) as f32;
                for (i, (lit, dark)) in lamps.iter().enumerate() {
                    let t = i as f32 / steps;
                    let [x, y] = [0, 1].map(|k| mix(from[k], to[k], t));
                    let inks = self.inks(Some(lit), Some(dark))?;
                    let when = When::Within([mix(on[0], on[1], t) * whole, 2.0]);
                    let points: Vec<At> = match shape {
                        Lamp::Round(radius) => (0..12)
                            .map(|k| round_at([x, y], *radius, 15.0 + 30.0 * k as f32))
                            .collect(),
                        Lamp::Box([w, h]) => {
                            let (w, h) = (w / 2.0, h / 2.0);
                            vec![
                                [x - w, y - h],
                                [x + w, y - h],
                                [x + w, y + h],
                                [x - w, y + h],
                            ]
                        }
                    };
                    self.shape(&points, inks, when)?;
                }
            }
            Block::Arrow {
                side,
                at,
                size,
                lit,
                dark,
            } => {
                sane(at)?;
                sized(&[*size])?;
                let inks = self.inks(lit.as_deref(), dark.as_deref())?;
                self.piece(Some(Reads::Blink(*side)));
                let way = if *side == Side::Left { -1.0 } else { 1.0 };
                let p = |x: f32, y: f32| [at[0] + way * x * size, at[1] + y * size];
                let when = [When::Within([0.5, 2.0]); 4];
                let head = [p(0.5, 0.0), p(0.0, 0.45), p(0.0, -0.45), p(0.0, -0.45)];
                self.quad(head, inks, when)?;
                let shaft = [p(-0.5, -0.17), p(0.02, -0.17), p(0.02, 0.17), p(-0.5, 0.17)];
                self.quad(shaft, inks, when)?;
            }
        }
        Ok(())
    }

    /// All a digit's place shows, one over the other, each lit as `when` says of the things
    /// (bits) it's part of.
    fn digit(
        &mut self,
        from: At,
        font: &Font,
        segments: bool,
        inks: Inks,
        when: impl Fn(u16) -> When,
    ) -> Fallible<()> {
        if !segments {
            for (k, c) in glyphs::SHOWN.chars().enumerate() {
                self.figure(c, from, font, inks, when(1 << k))?;
            }
            return Ok(());
        }
        let (h, width) = (font.height, glyphs::WIDTH * font.height * font.stretch);
        let (k, gap) = (font.weight * h / 2.0, 0.02 * h);
        let (top, right) = (h / 2.0 - k, width - k);
        for (name, a, b) in [
            ('a', [k, top], [right, top]),
            ('g', [k, 0.0], [right, 0.0]),
            ('d', [k, -top], [right, -top]),
            ('f', [k, top], [k, 0.0]),
            ('b', [right, top], [right, 0.0]),
            ('e', [k, 0.0], [k, -top]),
            ('c', [right, 0.0], [right, -top]),
        ] {
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let length = (x * x + y * y).sqrt().max(1e-6);
            let ([x, y], [u, v]) = ([x / length, y / length], [-y / length * k, x / length * k]);
            let on = |[px, py]: At, by: f32| [px + x * by, py + y * by];
            let (a, b, c, d) = (on(a, gap), on(a, gap + k), on(b, -gap - k), on(b, -gap));
            let points = [
                a,
                [b[0] + u, b[1] + v],
                [c[0] + u, c[1] + v],
                d,
                [c[0] - u, c[1] - v],
                [b[0] - u, b[1] - v],
            ]
            .map(|[px, py]| [from[0] + px + font.slant * py, from[1] + py]);
            let shows = (glyphs::SHOWN.chars().enumerate())
                .filter(|(_, c)| glyphs::segments(*c).contains(name))
                .fold(0, |shows, (k, _)| shows | 1 << k);
            let lit = [when(shows); 4];
            self.quad([points[0], points[1], points[2], points[3]], inks, lit)?;
            self.quad([points[3], points[4], points[5], points[0]], inks, lit)?;
        }
        Ok(())
    }
}

/// Where something is that's there so many `times`, a `step` apart.
fn again(at: At, times: [u16; 2], step: At) -> Fallible<Vec<At>> {
    if times.iter().any(|n| !(1..=TIMES).contains(n)) {
        return Err(format!("something is there 1 to {TIMES} times each way"));
    }
    let along = |k: usize, i: u16| at[k] + step[k] * f32::from(i);
    Ok((0..times[0])
        .flat_map(|i| (0..times[1]).map(move |j| [along(0, i), along(1, j)]))
        .collect())
}

fn sides_fine(sides: u16) -> Fallible<()> {
    match (3..=96).contains(&sides) {
        true => Ok(()),
        false => Err("something round has 3 to 96 sides".into()),
    }
}

impl Moves {
    /// Where the piece's pivot is and how far it's turned (degrees clockwise) at `share`.
    pub fn at(&self, share: f32) -> (At, f32) {
        match *self {
            Moves::Turns { at, from, to } => (at, mix(from, to, share)),
            Moves::Slides { from, to } => (
                [mix(from[0], to[0], share), mix(from[1], to[1], share)],
                0.0,
            ),
        }
    }
}

impl Piece {
    /// Whether all of it is within the slot, wherever its reading takes it (mm).
    fn within_slot(&self) -> bool {
        let fits = |[x, y]: At| {
            x.abs() <= 500.0 * SLOT_WIDTH + SLACK && y.abs() <= 500.0 * SLOT_HEIGHT + SLACK
        };
        let Some(moves) = self.moves else {
            return (self.corners.iter()).all(|corner| fits([corner.at[0], corner.at[1]]));
        };
        (0..=90).all(|k| {
            let ([px, py], turn) = moves.at(k as f32 / 90.0);
            let (sin, cos) = maths::sin_cos(turn.to_radians());
            (self.corners.iter()).all(|corner| {
                let [x, y, _] = corner.at;
                fits([px + x * cos + y * sin, py + y * cos - x * sin])
            })
        })
    }

    /// In metres.
    fn in_metres(mut self) -> Self {
        for corner in &mut self.corners {
            corner.at = corner.at.map(|x| x / 1000.0);
        }
        let metres = |at: At| at.map(|x| x / 1000.0);
        self.moves = self.moves.map(|moves| match moves {
            Moves::Turns { at, from, to } => Moves::Turns {
                at: metres(at),
                from,
                to,
            },
            Moves::Slides { from, to } => Moves::Slides {
                from: metres(from),
                to: metres(to),
            },
        });
        self
    }
}

impl Cluster {
    /// It laid out in its scales; or what's wrong with its look (`dials/` file or message).
    pub fn pieces(&self) -> Result<Vec<Piece>, String> {
        let Look { colours, blocks } = &self.look;
        if colours.len() > COLOURS || !(1..=BLOCKS).contains(&blocks.len()) {
            return Err(format!(
                "a look has at most {COLOURS} colours and 1 to {BLOCKS} blocks"
            ));
        }
        for (i, Colour { name, .. }) in colours.iter().enumerate() {
            let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            if name.is_empty() || name.len() > NAME || !name.chars().all(fine) {
                return Err(format!(
                    "the colour {name:?}: a name is 1 to {NAME} lower case letters, digits, dashes"
                ));
            }
            if colours[..i].iter().any(|other| other.name == *name) {
                return Err(format!("the colour {name:?} is there twice"));
            }
        }
        let mut maker = Maker {
            cluster: self,
            pieces: Vec::new(),
            lift: 0.0,
            during: None,
            layer: 0,
            quads: 0,
        };
        for (i, block) in blocks.iter().enumerate() {
            // (Which one, as its file's reader counts.)
            let at = |why: String| format!("block {}: {why}", i + 1);
            // What was there before it is in place already.
            let last = maker.pieces.len().saturating_sub(1);
            maker.block(block).map_err(at)?;
            if !maker.pieces[last.min(maker.pieces.len())..]
                .iter()
                .all(Piece::within_slot)
            {
                return Err(at("it reaches out of the slot".into()));
            }
        }
        maker.pieces.retain(|piece| !piece.corners.is_empty());
        Ok(maker.pieces.into_iter().map(Piece::in_metres).collect())
    }
}
