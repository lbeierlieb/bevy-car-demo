//! What the intake's parts come to: the pipes, the filter and the couplers laid in a car, made the way
//! the exhaust's are (`physics::exhaust`), worked out once as a car is built into the few figures the
//! engine runs on (`Breath`), never in a step. The air's way is the exhaust's the other way round: from
//! the throttle, or a compressor's inlet, back to where it comes from; and past a compressor from its
//! outlet through the intercooler to the throttle (`Charge`).

use super::engine::hardware::NEVER;
use super::exhaust::{End, Gap, Inside, Opening, Pipe, Piping, Stage, area, solve};

/// How much of a dynamic head the air loses going into an open mouth.
const ENTRY: f64 = 0.5;
/// What of the charge pipes' friction counts: the air in them is denser than the outside's the loss is
/// reckoned with, and drawn aluminium and plastic are smoother than an exhaust's steel.
const COUNTS: f64 = 0.35;
/// What an engine without charge pipes of its own is reckoned to have been measured with (m²).
const USUAL: f32 = 2.5e-3;
/// The boost a joint holds times its bore (Pa·mm): what pushes a pipe out of a coupler goes with the
/// bore's square, what holds it with its girth. A clamped coupler (3.2 bar at 60 mm), and a plastic
/// pipe's quick connector (2.3 bar).
const COUPLER_HOLDS: f32 = 3.2e5 * 60.0;
const CLIP_HOLDS: f32 = 2.3e5 * 60.0;
/// What the ducts hold at least (m³): the throttle's own mouth.
const LEAST: f32 = 0.3e-3;

/// Where outside air gets to in or by a car's bay: behind the grille, in a wheel arch, under a scoop
/// (m, in the body's design frame), and how far round there it does.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub struct Fresh {
    pub at: [f32; 3],
    pub reach: f32,
}

impl Fresh {
    fn gets_to(&self, mm: [f32; 3]) -> bool {
        let off = [0, 1, 2].map(|n| mm[n] / 1000.0 - self.at[n]);
        off.iter().map(|x| x * x).sum::<f32>() <= self.reach * self.reach
    }
}

/// An intake in the few figures the engine runs on.
#[derive(Clone, Debug, PartialEq)]
pub struct Breath {
    /// The effective flow area of all the air is drawn through: filter, pipes, bends, its mouth (m²).
    pub area: f32,
    /// What's between the filter's element and the throttle or the compressors (m³).
    pub duct: f32,
    /// The share drawn out of the engine bay, and the share no filter cleans.
    pub bay: f32,
    pub unfiltered: f32,
    /// Where it's drawn that isn't a mouth.
    pub gaps: Vec<Gap>,
    /// Past the compressors, if the engine has one.
    pub charge: Option<Charge>,
}

/// The way from the compressors to the throttle.
#[derive(Clone, Debug, PartialEq)]
pub struct Charge {
    /// The pipes' effective flow area, and what they and the intercooler hold (m², m³).
    pub pipes: f32,
    pub volume: f32,
    /// The boost (Pa) at which the hot pipe's and the cold pipe's weakest joint lets go.
    pub holds: [f32; 2],
    /// There's a flange for a diverter valve on it.
    pub valve: bool,
    /// Where it's open: any of it, and there's no boost.
    pub gaps: Vec<Gap>,
    /// The throttle gets what the compressors give.
    pub whole: bool,
}

impl Charge {
    /// No pipe at all.
    pub const NONE: Self = Self {
        pipes: 0.0,
        volume: LEAST,
        holds: [NEVER; 2],
        valve: false,
        gaps: Vec::new(),
        whole: false,
    };

    /// The flow area (m²) of an intercooler rated at `rated` with an engine's own pipes (`usual`; none:
    /// about the usual ones'), with these.
    pub fn with_cooler(&self, rated: f32, usual: Option<f32>) -> f32 {
        let usual = usual.unwrap_or(USUAL);
        if self.pipes == usual || self.pipes <= 0.0 {
            return rated;
        }
        let lost = |across: f32| 1.0 / (f64::from(across) * f64::from(across));
        let more = COUNTS * (lost(self.pipes) - lost(usual));
        // (However smooth the pipes, the core's own stays.)
        (1.0 / (lost(rated) + more).max(0.5 * lost(rated))).sqrt() as f32
    }
}

/// Of `share` of the air, all or none where next to all or none is.
fn whole(share: f64) -> f32 {
    match share {
        most if most > 0.999 => 1.0,
        least if least < 0.001 => 0.0,
        some => some as f32,
    }
}

/// The intake's parts (each with its place) before what draws the air: `inlets`, the throttle's or the
/// compressors' (which way each points: out of it). `fresh`: where the car gets outside air. None
/// without an inlet.
pub fn drawn(inlets: &[Opening], parts: &[(Stage, &Piping)], fresh: &[Fresh]) -> Option<Breath> {
    let pipes: Vec<(usize, Pipe)> = (parts.iter().enumerate())
        .filter(|(_, (stage, _))| stage.takes_air() && !stage.charged())
        .flat_map(|(n, (_, part))| part.pipes.iter().map(move |pipe| (n, pipe.back())))
        .collect();
    let (line, through) = solve(inlets, &pipes, &[], ENTRY)?;
    let is = |pipe: &Pipe, inside: Inside| pipe.shell.is_some_and(|shell| shell.is == inside);
    let each = || pipes.iter().zip(&through);
    let outside = each()
        .filter(|((_, pipe), _)| {
            let mouth = pipe.end(1);
            mouth.end == End::Mouth && fresh.iter().any(|spot| spot.gets_to(mouth.at))
        })
        .fold(0.0, |sum, (_, flow)| sum + flow);
    let cleaned = each()
        .filter(|((_, pipe), _)| is(pipe, Inside::Filter))
        .fold(0.0, |sum, (_, flow)| sum + flow);
    // (What's ahead of the element, in the part it's in, is no part of the duct.)
    let holds = |part: usize| parts[part].1.has(Inside::Filter);
    let duct = each()
        .filter(|((part, pipe), flow)| **flow > 1e-3 && (!holds(*part) || is(pipe, Inside::Filter)))
        .fold(0.0, |sum, ((_, pipe), _)| sum + f64::from(pipe.volume()));
    let across = |area: Option<f32>| {
        area.map_or(0.0, |area| {
            let area = f64::from(area);
            1.0 / (area * area)
        })
    };
    let lost = across(Some(line.pipe)) + across(line.silencer) + across(line.catalyst);
    Some(Breath {
        area: (1.0 / lost.sqrt()) as f32,
        duct: ((duct / 1e3) as f32).max(LEAST),
        bay: whole(1.0 - outside),
        unfiltered: whole(1.0 - cleaned),
        gaps: line.gaps,
        charge: None,
    })
}

/// The charge pipes among `parts` (each with its place) from the compressors' `outlets` through the
/// intercooler's `cores` (what each holds with its tanks, its two ends the tanks' ports) to the
/// `throttle`.
pub fn charged(
    outlets: &[Opening],
    parts: &[(Stage, &Piping)],
    cores: &[Pipe],
    throttle: &Opening,
) -> Charge {
    let pipes: Vec<(usize, Pipe)> = (parts.iter().enumerate())
        .filter(|(_, (stage, _))| stage.charged())
        .flat_map(|(n, (_, part))| part.pipes.iter().map(move |pipe| (n, pipe.clone())))
        .chain(cores.iter().map(|core| (usize::MAX, core.clone())))
        .collect();
    let Some((line, through)) = solve(outlets, &pipes, std::slice::from_ref(throttle), ENTRY)
    else {
        return Charge::NONE;
    };
    let used = || {
        (pipes.iter().zip(&through))
            .filter(|(_, flow)| **flow > 1e-3)
            .map(|(pipe, _)| pipe)
    };
    let volume = used().fold(0.0, |sum, (_, pipe)| sum + f64::from(pipe.volume()));
    let holds = [Stage::Hot, Stage::Cold].map(|stage| {
        used()
            .filter(|(part, _)| parts.get(*part).is_some_and(|(at, _)| *at == stage))
            .map(|(_, pipe)| weakest(pipe))
            .fold(NEVER, f32::min)
    });
    Charge {
        pipes: line.pipe,
        volume: ((volume / 1e3) as f32).max(LEAST),
        holds,
        valve: used().any(|(_, pipe)| {
            (pipe.bosses.iter()).any(|(boss, _)| *boss == super::exhaust::Boss::Valve)
        }),
        whole: line.gaps.is_empty() && line.open == 0.0,
        gaps: line.gaps,
    }
}

/// The boost (Pa) at which the weakest of `pipe`'s joints lets go.
fn weakest(pipe: &Pipe) -> f32 {
    (pipe.ends.into_iter().zip(pipe.bore))
        .map(|(end, bore)| match end {
            End::Coupler => COUPLER_HOLDS / bore,
            End::Clip => CLIP_HOLDS / bore,
            _ => NEVER,
        })
        .fold(NEVER, f32::min)
}

/// The boost (Pa) at which `part` comes off, if it's one that carries boost (it has a boss or a flange
/// for it) and can.
pub fn holds(part: &Piping) -> Option<f32> {
    use super::exhaust::Boss;
    let boosted = |boss: &Boss| matches!(boss, Boss::Boost | Boss::Valve | Boss::AirTemperature);
    (part.pipes.iter())
        .any(|pipe| pipe.bosses.iter().any(|(boss, _)| boosted(boss)))
        .then(|| part.pipes.iter().map(weakest).fold(NEVER, f32::min))
        .filter(|holds| *holds < NEVER)
}

/// How warm the air of an engine bay is over the outside's (K), with the coolant at `coolant` (K), the
/// outside air at `air` and the car driving through it at `airspeed` (m/s).
pub fn bay_warmth(coolant: f32, air: f32, airspeed: f32) -> f32 {
    const SOAKS: f32 = 0.35;
    const BLOWN: f32 = 12.0;
    SOAKS * (coolant - air).max(0.0) / (1.0 + airspeed.abs() / BLOWN)
}

/// The area (mm²) of a bore (mm): a filter's or a pipe's flow is told against it.
pub fn across(bore: f32) -> f32 {
    area(f64::from(bore)) as f32
}
