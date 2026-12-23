//! What's bent and welded of plain tube for one car: a header, a front pipe, a pipe where a catalyst or
//! a silencer was. Each is an item with a shape of its own (`items::Item::shape`), of the same pipes a
//! bought exhaust part is made of (`physics::exhaust`), as they were made: any shape is allowed and
//! nothing of it is rounded (user's decision). It's the server that makes one; a game only asks for a
//! shape, which is bounded here (`Shape::fine`).
//!
//! An exhaust part's shape is in the body's design frame, as a bought one's; a header's in its engine's
//! (`geometry::engine`), so it goes with the engine: its primaries start on the ports, gather in one or
//! two collectors and end in a flange each. Lengths are in mm.

use std::f64::consts::PI;

use super::exhaust::{Boss, End, Opening, Pipe, Piping, WALL};

/// What it's made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metal {
    Mild,
    Stainless,
}

impl Metal {
    pub const ALL: [Metal; 2] = [Metal::Mild, Metal::Stainless];

    pub fn name(self) -> &'static str {
        match self {
            Metal::Mild => "mild steel",
            Metal::Stainless => "stainless steel",
        }
    }

    /// kg/m³.
    fn density(self) -> f64 {
        match self {
            Metal::Mild => 7850.0,
            Metal::Stainless => 7950.0,
        }
    }
}

/// A part's own shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub part: Piping,
    pub metal: Metal,
}

/// The most pipes of a header and of an exhaust part, the most points of all of them together, how long
/// they are together (mm), and how many bosses are on one.
const MOST_PRIMARIES: usize = 16;
const MOST_PIPES: usize = 6;
pub const MOST_POINTS: usize = 128;
pub const LONGEST: f32 = 14_000.0;
const MOST_BOSSES: usize = 4;
/// How far apart two ends may be that are welded to each other (mm).
const WELDED: f32 = 1.0;
/// What a flange weighs by the metre round its pipe, and the plate on one port (kg).
const FLANGE: f64 = 3.2;
const PORT_PLATE: f64 = 0.22;

/// A made header in the few figures the engine runs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gathers {
    /// How long a primary is (m), and how wide inside (mm), in the middle of them all.
    pub length: f32,
    pub bore: f64,
    /// How many collectors.
    pub outlets: u32,
    /// What its bends hold the gas up by (1/mm⁴): what its tubes' length and width do is in the maps.
    pub resistance: f64,
    /// Whether there's a boss for an EGT probe.
    pub egt: bool,
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    let off = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt()
}

impl Shape {
    /// Within what's made at all, whatever it's for: finite figures, not too many and not too long.
    fn within(&self, most: usize) -> bool {
        let pipes = &self.part.pipes;
        let points: usize = pipes.iter().map(|pipe| pipe.path.len()).sum();
        (1..=most).contains(&pipes.len())
            && points <= MOST_POINTS
            && (pipes.iter())
                .all(|pipe| pipe.fine() && pipe.shell.is_none() && pipe.bosses.len() <= MOST_BOSSES)
            && pipes.iter().map(Pipe::length).sum::<f32>() <= LONGEST
    }

    /// Whether it can be anything's at all.
    pub fn bounded(&self) -> bool {
        self.within(MOST_PRIMARIES)
    }

    /// Whether it can be a pipe's, of the exhaust or the intake.
    pub fn is_pipe(&self) -> bool {
        self.within(MOST_PIPES)
            && self.part.fine()
            && self.part.pipes.iter().any(|p| p.ends[0] != End::Weld)
            && self
                .part
                .pipes
                .iter()
                .all(|p| !p.ends[0].open() && p.ends[1] != End::Mouth)
    }

    /// Whether it can be a header's for an engine of `cylinders`: a primary on every port, each
    /// welded on to one of the collectors (over another pipe or two), a boss for the lambda sensor.
    pub fn is_header(&self, cylinders: usize) -> bool {
        let pipes = &self.part.pipes;
        let starts = |pipe: &&Pipe| pipe.ends[0] == End::Port;
        let out = |pipe: &Pipe| matches!(pipe.ends[1], End::Flange | End::VBand | End::Slip);
        self.within(MOST_PRIMARIES)
            && pipes.iter().filter(starts).count() == cylinders
            && (pipes.iter()).all(|pipe| match pipe.ends {
                [End::Port, End::Weld] => true,
                [End::Weld, to] => to == End::Weld || out(pipe),
                _ => false,
            })
            && (0..pipes.len()).all(|n| self.outlet_of(n).is_some())
            && (1..=2).contains(&pipes.iter().filter(|pipe| out(pipe)).count())
            && self.has(Boss::Lambda)
            && {
                // (What the bake takes, and nobody's engine has more.)
                let made = self.gathers();
                (0.1..=2.0).contains(&made.length) && (20.0..=100.0).contains(&made.bore)
            }
    }

    /// Whether it can be for `cylinders` ports, or an exhaust's where that's none.
    pub fn fine(&self, cylinders: Option<usize>) -> bool {
        match cylinders {
            Some(cylinders) => self.is_header(cylinders),
            None => self.is_pipe(),
        }
    }

    pub fn has(&self, boss: Boss) -> bool {
        (self.part.pipes.iter()).any(|pipe| pipe.bosses.iter().any(|(is, _)| *is == boss))
    }

    /// The pipe the gas goes into from `pipe`'s end, if it's welded to one.
    fn next(&self, pipe: usize) -> Option<usize> {
        let end = *self.part.pipes[pipe].path.last()?;
        (self.part.pipes.iter()).position(|other| {
            other.ends[0] == End::Weld
                && other.path.first().is_some_and(|at| far(*at, end) <= WELDED)
        })
    }

    /// Which pipe the gas of `pipe` leaves by.
    fn outlet_of(&self, mut pipe: usize) -> Option<usize> {
        // (No more steps than pipes: a ring has no outlet.)
        for _ in 0..self.part.pipes.len() {
            if self.part.pipes[pipe].ends[1] != End::Weld {
                return Some(pipe);
            }
            pipe = self.next(pipe)?;
        }
        None
    }

    /// Where a header lets the gas out.
    pub fn outlets(&self) -> Vec<Opening> {
        (self
            .part
            .pipes
            .iter()
            .filter(|pipe| pipe.ends[1] != End::Weld))
        .map(|pipe| pipe.end(1))
        .collect()
    }

    /// Where a header's primaries start.
    pub fn ports(&self) -> Vec<Opening> {
        (self
            .part
            .pipes
            .iter()
            .filter(|pipe| pipe.ends[0] == End::Port))
        .map(|pipe| pipe.end(0))
        .collect()
    }

    /// What a header (`is_header`) comes to.
    pub fn gathers(&self) -> Gathers {
        let pipes = &self.part.pipes;
        let primaries: Vec<usize> = (0..pipes.len())
            .filter(|n| pipes[*n].ends[0] == End::Port)
            .collect();
        let count = primaries.len().max(1) as f64;
        // Each cylinder's gas is its share of it all, through its primary and whatever comes after.
        let mut flow = vec![0.0f64; pipes.len()];
        for &primary in &primaries {
            let mut at = Some(primary);
            for _ in 0..pipes.len() {
                let Some(pipe) = at else { break };
                flow[pipe] += 1.0 / count;
                at = (pipes[pipe].ends[1] == End::Weld)
                    .then(|| self.next(pipe))
                    .flatten();
            }
        }
        let long: f32 = primaries.iter().map(|n| pipes[*n].length()).sum();
        let wide: f64 = (primaries.iter())
            .map(|n| f64::from(pipes[*n].bore[0] + pipes[*n].bore[1]) / 2.0)
            .sum();
        Gathers {
            length: long / count as f32 / 1000.0,
            bore: wide / count,
            outlets: self.outlets().len() as u32,
            // (What's lost in each: its flow cubed, as `exhaust::reduce` counts it.)
            resistance: (pipes.iter().zip(&flow))
                .map(|(pipe, flow)| flow * flow * flow * pipe.bends_resistance())
                .sum(),
            egt: self.has(Boss::Egt),
        }
    }

    /// What it weighs (kg): its tube and its flanges.
    pub fn mass(&self) -> f32 {
        let pipes = self.part.pipes.iter();
        let all: f64 = pipes
            .map(|pipe| {
                let bore = f64::from(pipe.bore[0] + pipe.bore[1]) / 2.0;
                let wall = f64::from(WALL);
                let tube = PI * (bore + wall) * wall * f64::from(pipe.length()) / 1e9;
                let ends: f64 = (pipe.ends.iter().zip(pipe.bore))
                    .map(|(end, bore)| match end {
                        End::Flange | End::VBand => FLANGE * f64::from(bore) * PI / 1000.0,
                        End::Port => PORT_PLATE,
                        End::Slip
                        | End::Weld
                        | End::Tip
                        | End::Coupler
                        | End::Clip
                        | End::Mouth => 0.0,
                    })
                    .sum();
                tube * self.metal.density() + ends
            })
            .sum();
        all as f32
    }

    /// What it takes up in a trunk (m), the longest first: a longer one comes in two lengths.
    pub fn packed(&self) -> [f32; 3] {
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for pipe in &self.part.pipes {
            let out = pipe.bore[0].max(pipe.bore[1]) / 2.0 + WALL;
            for point in &pipe.path {
                for n in 0..3 {
                    low[n] = low[n].min(point[n] - out);
                    high[n] = high[n].max(point[n] + out);
                }
            }
        }
        let mut size = [0, 1, 2].map(|n| (high[n] - low[n]) / 1000.0);
        size.sort_by(|a, b| b.total_cmp(a));
        size[0] = size[0].min(1.5);
        size
    }

    /// As much of it as others see of it: bends less than `OFF` off a straight way left out, places to
    /// the millimetre.
    pub fn reduced(&self) -> Self {
        /// How far off a pipe's way may be drawn (mm).
        const OFF: f32 = 12.0;
        let mut shape = self.clone();
        for pipe in &mut shape.part.pipes {
            let round = |point: [f32; 3]| point.map(f32::round);
            let mut path = vec![pipe.path[0]];
            let mut from = 0;
            for to in 2..pipe.path.len() {
                // (Straight from the last one kept, would any be too far off?)
                let (a, b) = (pipe.path[from], pipe.path[to]);
                if (from + 1..to).any(|n| off_line(pipe.path[n], a, b) > OFF) {
                    from = to - 1;
                    path.push(pipe.path[from]);
                }
            }
            path.extend(pipe.path.last());
            let path: Vec<[f32; 3]> = path.into_iter().map(round).collect();
            // (Rounded, a pipe of a few millimetres may be none.)
            let old = std::mem::replace(&mut pipe.path, path);
            if !pipe.fine() {
                pipe.path = old;
            }
        }
        // (Pipes no longer welded to each other would be another part.)
        let joined = |shape: &Self| -> Vec<Option<usize>> {
            (0..shape.part.pipes.len())
                .map(|n| shape.outlet_of(n))
                .collect()
        };
        if joined(&shape) == joined(self) {
            shape
        } else {
            self.clone()
        }
    }

    /// What it's told apart from others by, in keys.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.text().hash(&mut hasher);
        hasher.finish()
    }

    /// As text without spaces at its ends, for saves (`parse` reads it).
    pub fn text(&self) -> String {
        let metal = match self.metal {
            Metal::Mild => "mild",
            Metal::Stainless => "stainless",
        };
        let mut out = metal.to_string();
        for pipe in &self.part.pipes {
            let [from, to] = pipe.ends.map(letter);
            out += &format!("|{from}{to} {} {}", pipe.bore[0], pipe.bore[1]);
            for [x, y, z] in &pipe.path {
                out += &format!(" {x},{y},{z}");
            }
            for (boss, at) in &pipe.bosses {
                let boss = match boss {
                    Boss::Lambda => 'l',
                    Boss::Egt => 'e',
                    Boss::AirTemperature => 'a',
                    Boss::Boost => 'b',
                    Boss::Valve => 'v',
                };
                out += &format!(" {boss}{at}");
            }
        }
        out
    }

    /// `text`'s, if it's a shape (whether it can be what it's for is `fine`'s).
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('|');
        let metal = match parts.next()? {
            "mild" => Metal::Mild,
            "stainless" => Metal::Stainless,
            _ => return None,
        };
        let mut pipes = Vec::new();
        for text in parts.take(MOST_PRIMARIES + 1) {
            let mut words = text.split(' ');
            let mut ends = words.next()?.chars().map(ending);
            let ends = [ends.next()??, ends.next()??];
            let bore = [words.next()?.parse().ok()?, words.next()?.parse().ok()?];
            let (mut path, mut bosses) = (Vec::new(), Vec::new());
            for word in words {
                let boss = match word.chars().next()? {
                    'l' => Some(Boss::Lambda),
                    'e' => Some(Boss::Egt),
                    'a' => Some(Boss::AirTemperature),
                    'b' => Some(Boss::Boost),
                    'v' => Some(Boss::Valve),
                    _ => None,
                };
                if let Some(boss) = boss {
                    bosses.push((boss, word[1..].parse().ok()?));
                    continue;
                }
                let mut at = word.splitn(3, ',').map(str::parse::<f32>);
                path.push([at.next()?.ok()?, at.next()?.ok()?, at.next()?.ok()?]);
            }
            pipes.push(Pipe {
                path,
                bore,
                ends,
                shell: None,
                bosses,
            });
        }
        let part = Piping { pipes };
        Some(Self { part, metal })
    }
}

fn letter(end: End) -> char {
    match end {
        End::Flange => 'F',
        End::VBand => 'V',
        End::Slip => 'S',
        End::Weld => 'W',
        End::Tip => 'T',
        End::Port => 'P',
        End::Coupler => 'C',
        End::Clip => 'Q',
        End::Mouth => 'M',
    }
}

fn ending(letter: char) -> Option<End> {
    Some(match letter {
        'F' => End::Flange,
        'V' => End::VBand,
        'S' => End::Slip,
        'W' => End::Weld,
        'T' => End::Tip,
        'P' => End::Port,
        'C' => End::Coupler,
        'Q' => End::Clip,
        'M' => End::Mouth,
        _ => return None,
    })
}

/// How far `at` is off the straight way from `a` to `b`.
fn off_line(at: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let to = [0, 1, 2].map(|n| b[n] - a[n]);
    let from = [0, 1, 2].map(|n| at[n] - a[n]);
    let dot = |x: [f32; 3], y: [f32; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let along = (dot(from, to) / dot(to, to).max(1e-6)).clamp(0.0, 1.0);
    far(at, [0, 1, 2].map(|n| a[n] + to[n] * along))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn pipe(path: &[[f32; 3]], bore: f32, ends: [End; 2]) -> Pipe {
        Pipe {
            path: path.to_vec(),
            bore: [bore; 2],
            ends,
            shell: None,
            bosses: Vec::new(),
        }
    }

    /// Four primaries 500 mm long into a collector.
    fn header() -> Shape {
        let mut pipes: Vec<Pipe> = (0..4)
            .map(|n| {
                let x = [-120.0, -40.0, 40.0, 120.0][n];
                let down = (300.0f32 * 300.0 - x * x).sqrt();
                let path = [[x, 0.0, 0.0], [x, 0.0, 200.0], [0.0, -down, 200.0]];
                pipe(&path, 36.0, [End::Port, End::Weld])
            })
            .collect();
        for (n, down) in [0usize, 1, 2, 3].into_iter().zip([300.0; 4]) {
            // (All to one place, whatever their lengths.)
            *pipes[n].path.last_mut().unwrap() = [0.0, -down, 200.0];
        }
        let mut collector = pipe(
            &[[0.0, -300.0, 200.0], [0.0, -420.0, 260.0]],
            50.0,
            [End::Weld, End::Flange],
        );
        collector.bosses.push((Boss::Lambda, 0.5));
        pipes.push(collector);
        Shape {
            part: Piping { pipes },
            metal: Metal::Stainless,
        }
    }

    #[test]
    fn a_header_comes_to_its_primaries_and_reads_back_as_it_was() {
        let shape = header();
        assert!(shape.is_header(4) && !shape.is_header(6) && !shape.is_pipe());
        let made = shape.gathers();
        assert!((0.49..0.53).contains(&made.length), "{made:?}");
        assert!((made.bore - 36.0).abs() < 1e-6 && made.outlets == 1 && !made.egt);
        // (A quarter of the gas through each: its bends hold it up far less than the pipe after.)
        let after = pipe(&[[0.0; 3], [0.0, 0.0, 2500.0]], 50.0, [End::Flange; 2]);
        assert!(made.resistance > 0.0 && made.resistance < after.resistance());
        assert!((2.0..5.0).contains(&shape.mass()), "{} kg", shape.mass());
        assert_eq!(Shape::parse(&shape.text()).as_ref(), Some(&shape));
        // Any figure at all, to the last digit.
        let mut odd = shape.clone();
        odd.part.pipes[1].path[1] = [-40.123_456, 1.0 / 3.0, 199.999_98];
        odd.part.pipes[2].bore = [36.7, 1.0e2 / 3.0];
        assert_eq!(Shape::parse(&odd.text()), Some(odd));
        for wrong in [
            "",
            "gold",
            "mild|FF",
            "mild|F",
            "mild|FX 1 1 0,0,0",
            "mild|FF 1 1 0,0",
            "mild|FF a 1",
        ] {
            assert_eq!(Shape::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_shape_is_bounded() {
        let good = header();
        let change = |by: &dyn Fn(&mut Shape)| {
            let mut shape = good.clone();
            by(&mut shape);
            !shape.is_header(4)
        };
        assert!(change(&|s| s.part.pipes[0].path[1][0] = f32::NAN));
        assert!(change(&|s| s.part.pipes[0].path[1][0] = f32::INFINITY));
        assert!(change(&|s| s.part.pipes[0].path[1][0] = 1e6));
        assert!(change(&|s| s.part.pipes[0].bore[0] = f32::NAN));
        assert!(change(&|s| s.part.pipes[0].bore[1] = 2000.0));
        assert!(change(&|s| s.part.pipes[4].bosses[0].1 = f32::NAN));
        assert!(change(
            &|s| s.part.pipes[4].bosses = vec![(Boss::Lambda, 0.1); 5]
        ));
        assert!(change(&|s| s.part.pipes[4].bosses.clear()));
        assert!(change(&|s| s.part.pipes[0].path.truncate(1)));
        assert!(change(&|s| s.part.pipes.clear()));
        assert!(change(&|s| s.part.pipes[2].ends = [End::Weld; 2]));
        // A primary that ends in the air, and a ring no gas gets out of.
        assert!(change(&|s| s.part.pipes[0].path[2][1] += 5.0));
        assert!(change(&|s| {
            let back = s.part.pipes[4]
                .path
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>();
            s.part.pipes[4].ends[1] = End::Weld;
            s.part.pipes.push(pipe(&back, 50.0, [End::Weld; 2]));
        }));
        // Too many points, too much tube.
        assert!(change(&|s| {
            for pipe in &mut s.part.pipes[..4] {
                let (from, to) = (pipe.path[0], pipe.path[1]);
                let way =
                    |n: usize| [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * n as f32 / 23.0);
                pipe.path.splice(..2, (0..23).map(way));
            }
            s.part.pipes.extend(vec![s.part.pipes[4].clone(); 20]);
        }));
        let line = |long: f32| Shape {
            part: Piping {
                pipes: vec![pipe(&[[0.0; 3], [0.0, 0.0, long]], 50.0, [End::Slip; 2])],
            },
            metal: Metal::Mild,
        };
        assert!(line(2000.0).is_pipe());
        let mut long = line(2000.0);
        let there = [[0.0; 3], [0.0, 0.0, 4900.0]];
        long.part.pipes[0].path = there.into_iter().cycle().take(5).collect();
        assert!(!long.is_pipe(), "{} mm", long.part.length());
        let mut bent = line(2000.0);
        bent.part.pipes[0].ends[0] = End::Port;
        assert!(!bent.is_pipe());
    }

    #[test]
    fn others_see_less_of_it() {
        let mut shape = header();
        // A primary with a slight bend more: gone; the big ones stay.
        shape.part.pipes[0].path.insert(1, [-119.6, 3.3, 100.0]);
        let less = shape.reduced();
        assert_eq!(less.part.pipes[0].path.len(), 3);
        assert!(less.is_header(4));
        assert_eq!(less.reduced(), less);
    }
}
