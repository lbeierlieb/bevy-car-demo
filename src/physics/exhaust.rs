//! The exhaust after the engine, as real parts: pipes laid in the car, each with its bore, its bends
//! and its two ends, some with a body round them (a catalyst, a resonator, a silencer). A part is one
//! or more of them (a pair for two banks, a merge), drawn, checked and reduced by the same figures.
//! The intake's parts are made the same way, and come to what they do in `physics::intake`.
//!
//! What meets what follows from where the ends are (`meets`), so the parts of a car make a graph from
//! the engine's outlets to the open air. It's worked out once, as a car is built (`reduce`), into the
//! few figures the engine runs on (`Line`): never in a step. Where a part is missing or doesn't meet
//! the next, the gas leaves there, and what's after it counts for nothing.
//!
//! Lengths are in mm in the parts and the graph, in the body's design frame (right, up and back of the
//! middle between the axles), areas in mm²; a `Line`'s are the simulation's (m²).

use std::f64::consts::PI;

/// Where along the exhaust or the intake a part's place on the car is. Only which place it goes into:
/// what it does there is its pipes' business (a front pipe may have the catalyst in it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Stage {
    Front,
    Catalyst,
    Middle,
    Silencer,
    Tail,
    /// The air filter, in its box or open.
    Filter,
    /// From the filter to the throttle, or to the compressor.
    Inlet,
    /// From the compressor to the intercooler, and on from it to the throttle.
    Hot,
    Cold,
}

impl Stage {
    /// What a part there is called.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Front => "front pipe",
            Stage::Catalyst => "catalyst",
            Stage::Middle => "middle pipe",
            Stage::Silencer => "silencer",
            Stage::Tail => "tailpipe",
            Stage::Filter => "air filter",
            Stage::Inlet => "inlet pipe",
            Stage::Hot => "hot charge pipe",
            Stage::Cold => "cold charge pipe",
        }
    }

    pub const ALL: [Stage; 9] = [
        Stage::Front,
        Stage::Catalyst,
        Stage::Middle,
        Stage::Silencer,
        Stage::Tail,
        Stage::Filter,
        Stage::Inlet,
        Stage::Hot,
        Stage::Cold,
    ];
    pub const EXHAUST: [Stage; 5] = [
        Stage::Front,
        Stage::Catalyst,
        Stage::Middle,
        Stage::Silencer,
        Stage::Tail,
    ];

    /// It's a place of the intake, not of the exhaust.
    pub fn takes_air(self) -> bool {
        self >= Stage::Filter
    }

    /// It's between the compressor and the throttle.
    pub fn charged(self) -> bool {
        matches!(self, Stage::Hot | Stage::Cold)
    }
}

/// How a pipe's end is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum End {
    /// Two or three bolts and a gasket.
    Flange,
    /// A V-band clamp, as a turbine's outlet has.
    VBand,
    /// One pipe pushed into the other, and a clamp.
    Slip,
    /// Welded to its part's other pipes that end in the same place.
    Weld,
    /// Open: a tip.
    Tip,
    /// An engine's exhaust port: a header's primary starts on one, nothing else goes there.
    Port,
    /// A plain pipe's end with a rubber or silicone coupler over it and what it goes onto, and a clamp
    /// on each: the intake's usual joint.
    Coupler,
    /// A plastic pipe's quick connector, snapped on over a seal.
    Clip,
    /// Open, where the intake draws its air.
    Mouth,
}

impl End {
    /// How far off (mm) the other end may be for the two to be pulled together.
    fn play(self) -> f32 {
        match self {
            End::Flange => 12.0,
            End::VBand => 6.0,
            End::Slip => 25.0,
            End::Coupler => 15.0,
            End::Clip => 8.0,
            End::Weld | End::Tip | End::Port | End::Mouth => 0.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            End::Flange => "flange",
            End::VBand => "V-band",
            End::Slip => "slip joint",
            End::Weld => "weld",
            End::Tip => "tip",
            End::Port => "port",
            End::Coupler => "coupler",
            End::Clip => "quick connector",
            End::Mouth => "mouth",
        }
    }

    /// It's made to be open: a tip, or where the intake draws its air.
    pub fn open(self) -> bool {
        matches!(self, End::Tip | End::Mouth)
    }

    /// Whether the two go onto each other: made the same way, or a coupler or a quick connector over a
    /// spigot of the other's kind.
    fn takes(self, other: End) -> bool {
        let spigot = |end| matches!(end, End::Coupler | End::Clip);
        self == other || spigot(self) && spigot(other)
    }
}

/// How much two bores may differ (mm) for their ends to go together: past that it takes a reducer (a
/// pipe whose ends differ).
pub const BORES: f32 = 4.0;
/// How far apart two ends' ways may point (the cosine between them).
const WAYS: f32 = 0.94;

/// A body round a pipe.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Shell {
    pub is: Inside,
    /// How wide and how high it is (mm): round where they're the same.
    pub size: [f32; 2],
    /// Its effective flow area, measured (mm²): what the pipe in it gives counts for nothing.
    pub flow: f64,
    /// What of it the gas fills (l), where that isn't all of it: a filter's clean side.
    #[cfg_attr(any(test, server), serde(default))]
    pub holds: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Inside {
    Catalyst,
    Resonator,
    Silencer,
    /// An air filter's element, in a box where it's one (as wide as high it's an open cone).
    Filter,
    /// An intercooler's core with its tanks (never a part's own: `geometry::intake`).
    Cooler,
}

/// What a boss (a threaded hole) on a pipe is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Boss {
    Lambda,
    Egt,
    /// The charge air's temperature sensor's, and the hose that takes the boost to the wastegate and
    /// the ECU.
    AirTemperature,
    Boost,
    /// The flange a diverter or a blow-off valve sits on.
    Valve,
}

/// A pipe with its two ends.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Pipe {
    /// From where the gas comes in to where it leaves, from bend to bend.
    pub path: Vec<[f32; 3]>,
    /// Inside, at either end (they differ in a reducer).
    pub bore: [f32; 2],
    pub ends: [End; 2],
    /// Round all of it.
    #[cfg_attr(any(test, server), serde(default))]
    pub shell: Option<Shell>,
    /// Each and how far along the pipe it is (0 to 1).
    #[cfg_attr(any(test, server), serde(default))]
    pub bosses: Vec<(Boss, f32)>,
}

/// A part of the exhaust or the intake.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Piping {
    pub pipes: Vec<Pipe>,
}

/// How thick a pipe's wall is (mm).
pub const WALL: f32 = 1.5;
/// The friction factor of a pipe's rough, hot steel, how much of a dynamic head a bend of 90° loses
/// (mandrel bent), and how much is lost as the gas leaves into the open.
const FRICTION: f64 = 0.018;
const BEND: f64 = 0.15;
pub(super) const LEAVING: f64 = 1.0;

pub(super) fn area(bore: f64) -> f64 {
    PI / 4.0 * bore * bore
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn long(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// `a` made 1 long.
fn way(a: [f32; 3]) -> [f32; 3] {
    let by = long(a).max(1e-6);
    a.map(|x| x / by)
}

impl Pipe {
    /// How long it is (mm).
    pub fn length(&self) -> f32 {
        (self.path.windows(2)).map(|p| long(sub(p[1], p[0]))).sum()
    }

    fn mean_bore(&self) -> f64 {
        f64::from(self.bore[0] + self.bore[1]) / 2.0
    }

    /// What it holds (l).
    pub fn volume(&self) -> f32 {
        if let Some(holds) = self.shell.and_then(|shell| shell.holds) {
            return holds;
        }
        let across = match self.shell {
            Some(shell) => f64::from(shell.size[0]) * f64::from(shell.size[1]) * PI / 4.0,
            None => area(self.mean_bore()),
        };
        (across * f64::from(self.length()) / 1e6) as f32
    }

    /// How many right angles it turns by in all, as far as what's lost in bends goes.
    fn bends(&self) -> f64 {
        (self.path.windows(3))
            .map(|p| {
                let (a, b) = (way(sub(p[1], p[0])), way(sub(p[2], p[1])));
                turned(f64::from(dot(a, b)))
            })
            .sum()
    }

    /// What its bends alone lose, as `resistance`: of a header's pipes, whose length and bore are in
    /// the engine's maps.
    pub(super) fn bends_resistance(&self) -> f64 {
        let across = area(self.mean_bore());
        BEND * self.bends() / (across * across)
    }

    /// Its resistance (1/mm⁴): the pressure it loses is that times ṁ²/(2ρ).
    pub fn resistance(&self) -> f64 {
        if let Some(shell) = self.shell {
            return 1.0 / (shell.flow * shell.flow);
        }
        let bore = self.mean_bore();
        let lost = FRICTION * f64::from(self.length()) / bore + BEND * self.bends();
        lost / (area(bore) * area(bore))
    }

    /// It with the gas going the other way through it.
    pub fn back(&self) -> Self {
        let mut back = self.clone();
        back.path.reverse();
        back.bore.reverse();
        back.ends.reverse();
        for (_, along) in &mut back.bosses {
            *along = 1.0 - *along;
        }
        back
    }

    pub fn end(&self, n: usize) -> Opening {
        let last = self.path.len() - 1;
        let (at, to) = match n {
            0 => (self.path[0], sub(self.path[0], self.path[1])),
            _ => (self.path[last], sub(self.path[last], self.path[last - 1])),
        };
        Opening {
            at,
            to: way(to),
            bore: self.bore[n],
            end: self.ends[n],
        }
    }

    pub(super) fn fine(&self) -> bool {
        let shell = self.shell.is_none_or(|shell| {
            shell.size.iter().all(|mm| (20.0..=600.0).contains(mm))
                && (10.0..=100_000.0).contains(&shell.flow)
                && (shell.holds).is_none_or(|holds| (0.0..=100.0).contains(&holds))
        });
        (2..=24).contains(&self.path.len())
            && (self.path.iter().flatten()).all(|mm| mm.abs() <= 5000.0)
            && self.path.windows(2).all(|p| long(sub(p[1], p[0])) >= 5.0)
            && self.bore.iter().all(|mm| (15.0..=200.0).contains(mm))
            && self.bosses.iter().all(|(_, at)| (0.0..=1.0).contains(at))
            && shell
    }
}

/// How much of a right angle a bend turns by, from the cosine between its two ways: exact at none and
/// at a right angle, and between the two nearly.
fn turned(cos: f64) -> f64 {
    // (The half angle's sine squared, which goes with a bend's loss as well as its angle does.)
    (1.0 - cos).clamp(0.0, 2.0)
}

impl Piping {
    pub fn fine(&self) -> bool {
        let laid = |pipe: &Pipe| pipe.fine() && !pipe.ends.contains(&End::Port);
        (1..=12).contains(&self.pipes.len()) && self.pipes.iter().all(laid)
    }

    /// How long its longest pipe's way is, one after the other counted together (mm).
    pub fn length(&self) -> f32 {
        // (A pair's two are as long as each other.)
        let all: f32 = self.pipes.iter().map(Pipe::length).sum();
        all / self.inlets().max(1) as f32
    }

    /// How many ends of it take gas in from another part.
    pub fn inlets(&self) -> usize {
        let joined = |end: End| !matches!(end, End::Weld | End::Tip | End::Mouth);
        self.pipes.iter().filter(|p| joined(p.ends[0])).count()
    }

    /// The bores at its first pipe's start and its last one's end (mm).
    pub fn bores(&self) -> [f32; 2] {
        let last = self.pipes.last().map_or(0.0, |pipe| pipe.bore[1]);
        [self.pipes.first().map_or(0.0, |pipe| pipe.bore[0]), last]
    }

    /// What it holds (l).
    pub fn volume(&self) -> f32 {
        self.pipes.iter().map(Pipe::volume).sum()
    }

    /// How it goes onto what's before it and after it, for people.
    pub fn joints(&self) -> String {
        let of =
            |n: usize| (self.pipes.iter().map(|pipe| pipe.ends[n])).find(|end| *end != End::Weld);
        match [of(0), of(1)].map(|end| end.map_or("nothing", End::name)) {
            [from, to] if from == to => format!("a {from} at both ends"),
            [from, "tip"] => format!("a {from}, open at its tip"),
            ["mouth", to] => format!("open at its mouth, then a {to}"),
            [from, to] => format!("a {from}, then a {to}"),
        }
    }

    pub fn has(&self, inside: Inside) -> bool {
        (self.pipes.iter()).any(|pipe| pipe.shell.is_some_and(|shell| shell.is == inside))
    }

    /// Its effective flow area on its own (mm²), its pipes one after the other or side by side as they
    /// are; what's lost where it lets the gas out is another's.
    pub fn flow(&self) -> f32 {
        let inlets: Vec<Opening> = (self.pipes.iter().map(|pipe| pipe.end(0)))
            .filter(|end| end.end != End::Weld)
            .map(|end| Opening {
                to: end.to.map(|x| -x),
                ..end
            })
            .collect();
        // (One that draws its air itself: from where it gives it on.)
        let line = if inlets.iter().all(|end| end.end == End::Mouth) {
            let ends = self.pipes.iter().map(|pipe| pipe.end(1));
            let outlets: Vec<Opening> = (ends.filter(|end| end.end != End::Weld))
                .map(Opening::faced)
                .collect();
            let back: Vec<(usize, Pipe)> = self.pipes.iter().map(|pipe| (0, pipe.back())).collect();
            solve(&outlets, &back, &[], LEAVING).map(|(line, _)| line)
        } else {
            reduce(&inlets, &[self])
        };
        let Some(line) = line else {
            return 0.0;
        };
        let ends = self
            .pipes
            .iter()
            .flat_map(|pipe| [0, 1].map(|n| (n, pipe.end(n))));
        let mouths = self.pipes.iter().any(|pipe| pipe.ends[0] == End::Mouth);
        let last = if mouths { 0 } else { 1 };
        let ends = ends.filter(|(n, _)| *n == last).map(|(_, end)| end);
        let out: f64 = (ends.filter(|end| end.end != End::Weld))
            .map(|end| area(f64::from(end.bore)))
            .sum();
        let whole = f64::from(line.pipe) * 1e6;
        let lost = 1.0 / (whole * whole) - LEAVING / (out * out);
        (1.0 / lost.max(1e-30)).sqrt() as f32
    }
}

/// An end of a pipe, or where the engine lets its gas out: where, which way it points out of what it's
/// on, and how it's made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    pub at: [f32; 3],
    pub to: [f32; 3],
    pub bore: f32,
    pub end: End,
}

/// Why two ends don't go together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Apart {
    /// So far apart (mm).
    Far(f32),
    /// Made another way: a flange and a V-band.
    Made(End, End),
    /// Bores that don't go together (mm).
    Bores(f32, f32),
    /// Pointing past each other.
    Ways,
}

impl Opening {
    /// What goes onto it there.
    pub fn faced(self) -> Self {
        Self {
            to: self.to.map(|x| -x),
            ..self
        }
    }

    pub fn meets(&self, other: &Opening) -> Result<(), Apart> {
        let far = long(sub(self.at, other.at));
        if far > self.end.play().min(other.end.play()) {
            Err(Apart::Far(far))
        } else if !self.end.takes(other.end) {
            Err(Apart::Made(self.end, other.end))
        } else if (self.bore - other.bore).abs() > BORES {
            Err(Apart::Bores(self.bore, other.bore))
        } else if self.end != End::Weld && dot(self.to, other.to) > -WAYS {
            Err(Apart::Ways)
        } else {
            Ok(())
        }
    }
}

impl Apart {
    /// How the two ends don't go together, for people: "is 12 cm from", "has another bore than" the
    /// next part, and what would help.
    pub fn says(self, this: &str, next: &str) -> String {
        match self {
            Apart::Far(mm) if mm < 100.0 => {
                format!("The {this} ends {mm:.0} mm away from the {next}")
            }
            Apart::Far(mm) => format!("The {this} ends {:.0} cm away from the {next}", mm / 10.0),
            Apart::Made(a, b) => {
                format!(
                    "The {this} has a {} there, the {next} a {}",
                    a.name(),
                    b.name()
                )
            }
            Apart::Bores(a, b) => format!(
                "The {this} is {a:.0} mm wide inside and the {next} {b:.0}: that takes a reducer"
            ),
            Apart::Ways => format!("The {this} and the {next} point past each other"),
        }
    }
}

/// Where gas leaves that isn't a tip: a part is missing there or doesn't meet the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// Where, and the part it leaves (its place among those given; none: straight out of the engine).
    pub at: [f32; 3],
    pub after: Option<usize>,
    /// The nearest end that's meant to take it, of which part, and why it doesn't.
    pub next: Option<(usize, Apart)>,
}

/// An exhaust in the few figures the engine runs on (m, m²).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Effective flow areas of all its pipes with what the gas loses leaving, of the catalysts and of
    /// the resonators and silencers it goes through (none: none of it does).
    pub pipe: f32,
    pub catalyst: Option<f32>,
    pub silencer: Option<f32>,
    /// Each engine outlet's: the area that alone would hold its gas up as much as the whole does.
    pub banks: Vec<f32>,
    /// What's in the pipes and bodies the gas goes through (l).
    pub volume: f32,
    /// Where the gas leaves, in the middle of all the places it does.
    pub leaves: [f32; 3],
    /// Where it leaves that isn't a tip, by the share that does, and that share of all of it.
    pub gaps: Vec<Gap>,
    pub open: f32,
}

impl Line {
    /// With `resistance` (1/mm⁴) more before all of it: a made header's bends.
    pub fn after(mut self, resistance: f64) -> Self {
        let more = |across: f32| {
            let across = f64::from(across) * 1e6;
            (1.0 / (1.0 / (across * across) + resistance).sqrt() / 1e6) as f32
        };
        self.pipe = more(self.pipe);
        self.banks.iter_mut().for_each(|bank| *bank = more(*bank));
        self
    }
}

/// The exhaust from the engine's `outlets` through `parts` (none where a place is empty). None without
/// an outlet: there's no engine, or nothing on its ports.
pub fn reduce(outlets: &[Opening], parts: &[&Piping]) -> Option<Line> {
    let pipes: Vec<(usize, Pipe)> = (parts.iter().enumerate())
        .flat_map(|(n, part)| part.pipes.iter().map(move |pipe| (n, pipe.clone())))
        .collect();
    solve(outlets, &pipes, &[], LEAVING).map(|(line, _)| line)
}

/// What the gas loses going into what takes it (1/mm⁴): next to nothing, that's the taker's own.
const TAKEN: f64 = 1e-13;

/// What `pipes` (each with its part) from `outlets` on come to, and how much of the gas goes through
/// each: into what's to take it (`into`), and wherever it's open, where it loses `leaving` of its
/// dynamic head.
pub(super) fn solve(
    outlets: &[Opening],
    pipes: &[(usize, Pipe)],
    into: &[Opening],
    leaving: f64,
) -> Option<(Line, Vec<f64>)> {
    if outlets.is_empty() {
        return None;
    }
    // Every end: the outlets', then two a pipe; and the place each is at, the ends that meet at one.
    let ends: Vec<(Option<usize>, Opening)> = (outlets.iter())
        .map(|outlet| (None, *outlet))
        .chain((pipes.iter()).flat_map(|(n, pipe)| [0, 1].map(|end| (Some(*n), pipe.end(end)))))
        .chain(into.iter().map(|end| (None, *end)))
        .collect();
    let takers = ends.len() - into.len();
    let mut place: Vec<usize> = (0..ends.len()).collect();
    let joined = |a: &(Option<usize>, Opening), b: &(Option<usize>, Opening)| match (a.0, b.0) {
        (None, None) => false,
        (Some(m), Some(n)) if m == n => {
            a.1.end == End::Weld && b.1.end == End::Weld && long(sub(a.1.at, b.1.at)) < 1.0
        }
        _ => a.1.end != End::Weld && a.1.meets(&b.1).is_ok(),
    };
    for a in 0..ends.len() {
        for b in 0..a {
            if place[a] != place[b] && joined(&ends[a], &ends[b]) {
                let (from, to) = (place[a], place[b]);
                (place.iter_mut())
                    .filter(|p| **p == from)
                    .for_each(|p| *p = to);
            }
        }
    }
    let at_end = |pipe: usize, end: usize| place[outlets.len() + 2 * pipe + end];
    // What the engine's gas gets to.
    let mut reached = vec![false; ends.len()];
    (0..outlets.len()).for_each(|n| reached[place[n]] = true);
    loop {
        let mut more = false;
        for pipe in 0..pipes.len() {
            let [a, b] = [0, 1].map(|end| at_end(pipe, end));
            if reached[a] != reached[b] {
                (reached[a], reached[b]) = (true, true);
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    // The resistances between the places, then out of each open end into the air (`AIR`).
    const AIR: usize = usize::MAX;
    struct Way {
        from: usize,
        to: usize,
        resistance: f64,
        flow: f64,
        pipe: Option<usize>,
        end: usize,
    }
    let mut ways: Vec<Way> = (pipes.iter().enumerate())
        .filter(|&(n, _)| reached[at_end(n, 0)])
        .map(|(n, (_, pipe))| Way {
            from: at_end(n, 0),
            to: at_end(n, 1),
            resistance: pipe.resistance(),
            flow: 1.0,
            pipe: Some(n),
            end: 0,
        })
        .collect();
    for (n, (_, end)) in ends.iter().enumerate() {
        let alone = place.iter().filter(|p| **p == place[n]).count() == 1;
        let taken = n >= takers;
        if reached[place[n]] && (alone || taken) {
            let across = area(f64::from(end.bore));
            ways.push(Way {
                from: place[n],
                to: AIR,
                resistance: if taken {
                    TAKEN
                } else {
                    leaving / (across * across)
                },
                flow: 1.0,
                pipe: None,
                end: n,
            });
        }
    }
    let mut nodes: Vec<usize> = (ways.iter().flat_map(|way| [way.from, way.to]))
        .filter(|node| *node != AIR)
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    let node = |at: usize| nodes.iter().position(|n| *n == at);
    let share = 1.0 / outlets.len() as f64;
    let mut pressure = vec![0.0; nodes.len()];
    // Each way's flow goes with the root of what drives it: solved as a net of plain resistors, each
    // as big as the flow through it makes it, over and over (`ROUNDS`: always as many).
    const ROUNDS: usize = 60;
    for _ in 0..ROUNDS {
        let count = nodes.len();
        let mut net = vec![vec![0.0; count + 1]; count];
        for way in &ways {
            let lets = 1.0 / (way.resistance * way.flow.abs().max(1e-9)).max(1e-30);
            for (one, other) in [(way.from, way.to), (way.to, way.from)] {
                let Some(row) = node(one) else { continue };
                net[row][row] += lets;
                if let Some(column) = node(other) {
                    net[row][column] -= lets;
                }
            }
        }
        for &at in &place[..outlets.len()] {
            if let Some(row) = node(at) {
                net[row][count] += share;
            }
        }
        pressure = solved(net)?;
        let at = |place: usize| node(place).map_or(0.0, |n| pressure[n]);
        for way in &mut ways {
            let lets = 1.0 / (way.resistance * way.flow.abs().max(1e-9)).max(1e-30);
            let flow = (at(way.from) - at(way.to)) * lets;
            way.flow = (way.flow + flow) / 2.0;
        }
    }
    // What's lost in each is its share of the flow cubed times its resistance.
    let lost = |of: &dyn Fn(&Way) -> bool| {
        (ways.iter().filter(|way| of(way)))
            .map(|way| {
                let flow = way.flow.abs();
                flow * flow * flow * way.resistance
            })
            .sum::<f64>()
    };
    let inside = |way: &Way| way.pipe.and_then(|n| pipes[n].1.shell).map(|s| s.is);
    let to_m2 = |resistance: f64| (1.0 / resistance.sqrt() / 1e6) as f32;
    // (Next to nothing through one is none.)
    let through = |catalyst: bool| {
        let of = |way: &Way| inside(way).is_some_and(|is| (is == Inside::Catalyst) == catalyst);
        let any = ways.iter().any(|way| of(way) && way.flow.abs() > 1e-3);
        any.then(|| to_m2(lost(&of)))
    };
    let out = || ways.iter().filter(|way| way.pipe.is_none());
    let mut leaves = [0.0_f64; 3];
    for way in out() {
        let at = ends[way.end].1.at;
        (leaves.iter_mut().zip(at)).for_each(|(sum, x)| *sum += way.flow * f64::from(x) / 1e3);
    }
    let mut open: Vec<(&Way, Gap)> = out()
        .filter(|way| !ends[way.end].1.end.open() && way.end < takers)
        .map(|way| {
            let (after, end) = &ends[way.end];
            (
                way,
                Gap {
                    at: end.at,
                    after: *after,
                    next: nearest(*after, end, pipes),
                },
            )
        })
        .collect();
    open.sort_by(|a, b| b.0.flow.total_cmp(&a.0.flow));
    let mut through_each = vec![0.0; pipes.len()];
    for way in &ways {
        if let Some(pipe) = way.pipe {
            through_each[pipe] = way.flow.abs();
        }
    }
    let line = Line {
        pipe: to_m2(lost(&|way| inside(way).is_none())),
        catalyst: through(true),
        silencer: through(false),
        banks: (0..outlets.len())
            .map(|outlet| {
                let at = node(place[outlet]).map_or(0.0, |n| pressure[n]);
                (share / at.max(1e-30).sqrt() / 1e6) as f32
            })
            .collect(),
        volume: (ways.iter())
            .filter(|way| way.flow.abs() > 1e-3)
            .filter_map(|way| Some(pipes[way.pipe?].1.volume()))
            .fold(0.0, |sum, volume| sum + volume),
        leaves: leaves.map(|x| x as f32),
        open: open.iter().fold(0.0, |sum, (way, _)| sum + way.flow as f32),
        gaps: open.into_iter().map(|(_, gap)| gap).collect(),
    };
    Some((line, through_each))
}

/// The nearest end of another part than `after` that takes gas in, and why `end` doesn't meet it.
fn nearest(after: Option<usize>, end: &Opening, pipes: &[(usize, Pipe)]) -> Option<(usize, Apart)> {
    (pipes.iter())
        .filter(|(part, pipe)| Some(*part) != after && pipe.ends[0] != End::Weld)
        .map(|(part, pipe)| (*part, pipe.end(0)))
        .min_by(|(_, a), (_, b)| {
            let far = |other: &Opening| long(sub(other.at, end.at));
            far(a).total_cmp(&far(b))
        })
        .and_then(|(part, other)| Some((part, end.meets(&other).err()?)))
}

/// The solution of the linear equations `net` (each a row, its right side last).
fn solved(mut net: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let count = net.len();
    for column in 0..count {
        let best = (column..count)
            .max_by(|a, b| net[*a][column].abs().total_cmp(&net[*b][column].abs()))?;
        net.swap(column, best);
        let pivot = net[column].clone();
        if pivot[column].abs() < 1e-300 {
            return None;
        }
        for (n, row) in net.iter_mut().enumerate() {
            if n == column || row[column] == 0.0 {
                continue;
            }
            let by = row[column] / pivot[column];
            (row.iter_mut().zip(&pivot)).for_each(|(x, p)| *x -= by * p);
        }
    }
    Some((0..count).map(|n| net[n][count] / net[n][n]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipe(path: &[[f32; 3]], bore: f32, ends: [End; 2]) -> Pipe {
        Pipe {
            path: path.to_vec(),
            bore: [bore; 2],
            ends,
            shell: None,
            bosses: Vec::new(),
        }
    }

    fn can(z: [f32; 2], x: f32, is: Inside, flow: f64) -> Pipe {
        Pipe {
            shell: Some(Shell {
                is,
                size: [120.0; 2],
                flow,
                holds: None,
            }),
            ..pipe(
                &[[x, 0.0, z[0]], [x, 0.0, z[1]]],
                50.0,
                [End::Flange, End::Flange],
            )
        }
    }

    fn outlet(x: f32) -> Opening {
        Opening {
            at: [x, 0.0, 0.0],
            to: [0.0, 0.0, 1.0],
            bore: 50.0,
            end: End::Flange,
        }
    }

    fn part(pipes: Vec<Pipe>) -> Piping {
        Piping { pipes }
    }

    /// A line at `x`: a front pipe of a metre, a catalyst, a tailpipe of a metre.
    fn line(x: f32) -> [Piping; 3] {
        let straight = |from: f32, to: f32, last| {
            part(vec![pipe(
                &[[x, 0.0, from], [x, 0.0, to]],
                50.0,
                [End::Flange, last],
            )])
        };
        [
            straight(0.0, 1000.0, End::Flange),
            part(vec![can([1000.0, 1300.0], x, Inside::Catalyst, 2000.0)]),
            straight(1300.0, 2300.0, End::Tip),
        ]
    }

    /// Through one line everything loses what it alone would; two lines side by side each carry half
    /// the flow, so together they let twice as much through.
    #[test]
    fn two_lines_each_carry_half_the_flow() {
        let [front, cat, tail] = line(0.0);
        let one = reduce(&[outlet(0.0)], &[&front, &cat, &tail]).unwrap();
        assert_eq!(one.catalyst, Some(2e-3));
        assert_eq!(one.silencer, None);
        assert_eq!((one.gaps.len(), one.open), (0, 0.0));
        assert!((one.leaves[2] - 2.3).abs() < 1e-6, "{:?}", one.leaves);
        let across = area(50.0);
        let lost = 1.0 + FRICTION * 2000.0 / 50.0;
        let expected = (across / lost.sqrt() / 1e6) as f32;
        assert!((one.pipe / expected - 1.0).abs() < 1e-6, "{one:?}");
        let both: Vec<Piping> = [-200.0, 200.0].into_iter().flat_map(line).collect();
        let both: Vec<&Piping> = both.iter().collect();
        let two = reduce(&[outlet(-200.0), outlet(200.0)], &both).unwrap();
        assert!((two.pipe / one.pipe - 2.0).abs() < 1e-5, "{two:?}");
        assert!((two.catalyst.unwrap() - 4e-3).abs() < 1e-8);
        assert!(two.leaves[0].abs() < 1e-6);
        // A crossover between two lines alike carries nothing on the whole.
        let mut front = part(vec![
            pipe(
                &[[-200.0, 0.0, 0.0], [-200.0, 0.0, 500.0]],
                50.0,
                [End::Flange, End::Weld],
            ),
            pipe(
                &[[-200.0, 0.0, 500.0], [-200.0, 0.0, 1000.0]],
                50.0,
                [End::Weld, End::Flange],
            ),
            pipe(
                &[[200.0, 0.0, 0.0], [200.0, 0.0, 500.0]],
                50.0,
                [End::Flange, End::Weld],
            ),
            pipe(
                &[[200.0, 0.0, 500.0], [200.0, 0.0, 1000.0]],
                50.0,
                [End::Weld, End::Flange],
            ),
        ]);
        let cross = pipe(
            &[[-200.0, 0.0, 500.0], [200.0, 0.0, 500.0]],
            50.0,
            [End::Weld, End::Weld],
        );
        front.pipes.push(cross);
        let rest: Vec<&Piping> = [1, 2, 4, 5].into_iter().map(|n| both[n]).collect();
        let parts: Vec<&Piping> = std::iter::once(&front).chain(rest).collect();
        let crossed = reduce(&[outlet(-200.0), outlet(200.0)], &parts).unwrap();
        assert!((crossed.pipe / two.pipe - 1.0).abs() < 1e-5, "{crossed:?}");
    }

    /// Without a part the gas leaves where it was, and nothing after it counts; one that doesn't meet
    /// says why.
    #[test]
    fn a_gap_lets_the_gas_out() {
        let [front, cat, tail] = line(0.0);
        let whole = reduce(&[outlet(0.0)], &[&front, &cat, &tail]).unwrap();
        let without = reduce(&[outlet(0.0)], &[&front, &tail]).unwrap();
        assert_eq!(without.catalyst, None);
        assert!(without.pipe > whole.pipe && without.volume < whole.volume);
        assert_eq!(without.leaves, [0.0, 0.0, 1.0]);
        assert_eq!(without.open, 1.0);
        let gap = without.gaps[0];
        assert_eq!(
            (gap.after, gap.next),
            (Some(0), Some((1, Apart::Far(300.0))))
        );
        // Straight out of the engine.
        let bare = reduce(&[outlet(0.0)], &[&cat, &tail]).unwrap();
        assert_eq!((bare.gaps[0].after, bare.volume), (None, 0.0));
        assert!(bare.pipe > without.pipe);
        assert_eq!(reduce(&[], &[&front]), None);
        // Another bore, another joint, another way.
        let why = |change: &dyn Fn(&mut Pipe)| {
            let mut other = cat.clone();
            change(&mut other.pipes[0]);
            let made = reduce(&[outlet(0.0)], &[&front, &other, &tail]).unwrap();
            made.gaps
                .first()
                .and_then(|gap| gap.next)
                .map(|(_, why)| why)
        };
        assert_eq!(why(&|p| p.bore = [60.0; 2]), Some(Apart::Bores(50.0, 60.0)));
        let v_band = Some(Apart::Made(End::Flange, End::VBand));
        assert_eq!(why(&|p| p.ends = [End::VBand; 2]), v_band);
        assert_eq!(
            why(&|p| p.path[1] = [300.0, 0.0, 1000.0]),
            Some(Apart::Ways)
        );
        assert_eq!(why(&|p| p.path[0][0] = 20.0), Some(Apart::Far(20.0)));
        assert_eq!(why(&|p| p.path[0][0] = 5.0), None);
    }

    /// A bigger bore, a shorter pipe and fewer bends let more through.
    #[test]
    fn a_pipes_flow_follows_from_its_figures() {
        let of = |path: &[[f32; 3]], bore| {
            part(vec![pipe(path, bore, [End::Flange, End::Flange])]).flow()
        };
        let straight = of(&[[0.0; 3], [0.0, 0.0, 2000.0]], 50.0);
        assert!(of(&[[0.0; 3], [0.0, 0.0, 2000.0]], 60.0) > 1.4 * straight);
        assert!(of(&[[0.0; 3], [0.0, 0.0, 1000.0]], 50.0) > 1.3 * straight);
        let bent = [[0.0; 3], [0.0, 0.0, 1000.0], [1000.0, 0.0, 1000.0]];
        assert!(of(&bent, 50.0) < 0.95 * straight);
    }

    /// What's cut up and welded together again flows as what it was.
    #[test]
    fn a_part_flows_as_its_pipes_one_after_the_other() {
        let ends = [End::Flange, End::Flange];
        let whole = part(vec![pipe(
            &[[0.0; 3], [0.0, 0.0, 300.0], [0.0, 0.0, 1000.0]],
            50.0,
            ends,
        )]);
        let cut = part(vec![
            pipe(
                &[[0.0; 3], [0.0, 0.0, 300.0]],
                50.0,
                [End::Flange, End::Weld],
            ),
            pipe(
                &[[0.0, 0.0, 300.0], [0.0, 0.0, 700.0]],
                50.0,
                [End::Weld; 2],
            ),
            pipe(
                &[[0.0, 0.0, 700.0], [0.0, 0.0, 1000.0]],
                50.0,
                [End::Weld, End::Flange],
            ),
        ]);
        let (one, three) = (whole.flow(), cut.flow());
        assert!((one / three - 1.0).abs() < 1e-3, "{one} {three}");
        let alone = (1.0 / whole.pipes[0].resistance()).sqrt() as f32;
        assert!((one / alone - 1.0).abs() < 1e-3, "{one} {alone}");
    }
}
