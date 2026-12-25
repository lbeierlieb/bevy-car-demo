//! How the factory's exhausts were laid, and how to lay them again (a car's floor, tank, engine or
//! subframe changed): each is a rough way by hand (`cars`), pushed clear of all it's by, with the bores
//! that flow what its engine's own exhaust does. It writes their files (`catalogue/<car>/exhaust/`):
//! `cargo test --profile release-dev lay_the_factory_exhausts -- --ignored --nocapture`.

use std::fmt::Write;

use super::super::fit::low_down;
use super::super::{Pieces, Solid};
use super::routing::Dice;
use super::*;
use crate::car::CarSetup;
use crate::catalogue::{Shared, builtin};
use crate::physics::exhaust::Shell;

/// A straight body: where its front end is, which way it runs, how long, wide and high it is (mm).
#[derive(Clone, Copy, Debug)]
struct Body {
    at: [f32; 3],
    along: [f32; 3],
    long: f32,
    size: [f32; 2],
}

/// One line's rough way (mm).
#[derive(Clone, Debug)]
struct Way {
    outlet: usize,
    down: Vec<[f32; 3]>,
    catalyst: Body,
    between: Vec<[f32; 3]>,
    silencer: Body,
    behind: Vec<[f32; 3]>,
    tip: [f32; 3],
    /// Which way the tip points.
    out: [f32; 3],
}

const BACK: [f32; 3] = [0.0, 0.0, 1.0];
/// How far straight on a pipe goes at either end of a body, and out of an outlet and at a tip (mm).
const LEAD: f32 = 60.0;
const DROP: f32 = 40.0;
/// How near the road anything may be (mm).
const LOW: f32 = 40.0;

struct Laid {
    points: Vec<Vec3>,
    /// Of the segments between them, the catalyst's and the silencer's.
    bodies: [usize; 2],
}

impl Way {
    fn free(&mut self) -> Vec<&mut [f32; 3]> {
        (self.down.iter_mut())
            .chain([&mut self.catalyst.at])
            .chain(self.between.iter_mut())
            .chain([&mut self.silencer.at])
            .chain(self.behind.iter_mut())
            .chain([&mut self.tip])
            .collect()
    }

    fn laid(&self, outlet: &Opening) -> Laid {
        let v = |mm: [f32; 3]| Vec3::from(mm);
        let start = v(outlet.at);
        let mut points = vec![start, start + v(outlet.to) * DROP];
        points.extend(self.down.iter().copied().map(v));
        let mut bodies = [0; 2];
        for (n, body) in [self.catalyst, self.silencer].iter().enumerate() {
            let (at, along) = (v(body.at), v(body.along));
            points.push(at - along * LEAD);
            bodies[n] = points.len();
            points.push(at);
            points.push(at + along * body.long);
            points.push(at + along * (body.long + LEAD));
            let after = if n == 0 { &self.between } else { &self.behind };
            points.extend(after.iter().copied().map(v));
        }
        points.push(v(self.tip) - v(self.out) * LEAD);
        points.push(v(self.tip));
        Laid { points, bodies }
    }
}

type Low = Vec<(String, Pieces, f32)>;

/// What's wrong with a way: how far it's into what it should be clear of, how sharp its bends are, how
/// far it is from where it was meant to be.
struct Judge<'a> {
    low: &'a Low,
    outlet: Opening,
    rough: Way,
    bore: f32,
}

impl Judge<'_> {
    fn solids(&self, way: &Way) -> Vec<Solid> {
        let laid = way.laid(&self.outlet);
        let sizes = [way.catalyst.size, way.silencer.size];
        (laid.points.windows(2).enumerate())
            .map(|(n, ends)| {
                let path = ends.iter().map(|p| *p / 1000.0).collect::<Vec<_>>();
                match laid.bodies.iter().position(|body| *body == n) {
                    Some(body) => solid(&Pipe {
                        path: ends.iter().map(|p| p.to_array()).collect(),
                        bore: [self.bore; 2],
                        ends: [End::Flange; 2],
                        shell: Some(Shell {
                            is: Inside::Silencer,
                            size: sizes[body],
                            flow: 1.0,
                            holds: None,
                        }),
                        bosses: Vec::new(),
                    }),
                    None => Solid::Tube {
                        path,
                        radius: (self.bore / 2.0 + WALL) / 1000.0,
                    },
                }
            })
            .collect()
    }

    fn cost(&self, way: &Way) -> f32 {
        let mut cost = 0.0;
        for solid in self.solids(way) {
            let pieces = Pieces::of(&solid);
            for (_, other, margin) in self.low {
                let room = margin + 0.006;
                if let Some(apart) = pieces.apart_within(other, room) {
                    let into = ((room - apart) * 1000.0).max(0.0);
                    cost += 40.0 * into + into * into;
                }
            }
            let under = LOW - pieces.bounds[0].y * 1000.0;
            cost += 40.0 * under.max(0.0);
        }
        let points = way.laid(&self.outlet).points;
        for p in points.windows(2) {
            cost += (50.0 - p[0].distance(p[1])).max(0.0) * 60.0;
        }
        for p in points.windows(3) {
            let bend = (p[1] - p[0])
                .normalize_or_zero()
                .dot((p[2] - p[1]).normalize_or_zero());
            cost += 40.0 * (1.0 - bend) + (0.05 - bend).max(0.0) * 4000.0;
        }
        let long: f32 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
        cost += 0.05 * long;
        let (mut now, mut rough) = (way.clone(), self.rough.clone());
        for (a, b) in now.free().into_iter().zip(rough.free()) {
            let off = Vec3::from(*a).distance(Vec3::from(*b));
            cost += 0.12 * off;
        }
        cost + self.at_the_tip(way)
    }

    /// (The tip stays in its opening.)
    fn at_the_tip(&self, way: &Way) -> f32 {
        let off = (Vec3::from(way.tip) - Vec3::from(self.rough.tip)).abs();
        400.0 * (off.max_element() - 25.0).max(0.0)
    }

    fn wrong(&self, way: &Way) -> Vec<String> {
        let mut wrong = Vec::new();
        for (n, solid) in self.solids(way).iter().enumerate() {
            let pieces = Pieces::of(solid);
            for (name, other, margin) in self.low {
                if let Some(apart) = pieces.apart_within(other, *margin)
                    && *margin - apart > 0.0005
                {
                    wrong.push(format!(
                        "piece {n} {name} {:.0} mm",
                        (margin - apart) * 1000.0
                    ));
                }
            }
        }
        wrong
    }
}

/// `judge`'s rough way made a good one, moving only `those` of its points (of `Way::free`).
fn settle(judge: &Judge, steps: usize, those: std::ops::Range<usize>) -> Way {
    let count = those.end;
    let mut dice = Dice(7);
    let mut best = judge.rough.clone();
    let mut cost = judge.cost(&best);
    for step in 0..steps {
        let mut tried = best.clone();
        let reach = 160.0 * (1.0 - step as f32 / steps as f32) + 4.0;
        let n = step % (count + 2);
        for (k, point) in tried.free().into_iter().enumerate() {
            // (One at a time, or a few beside each other together.)
            let by: Vec3 = Vec3::new(dice.roll(), dice.roll(), dice.roll()) * reach;
            if those.contains(&k) && (k == n || n >= count && dice.roll() > 0.0) {
                *point = (Vec3::from(*point) + by).to_array();
            }
        }
        let now = judge.cost(&tried);
        if now < cost {
            (best, cost) = (tried, now);
        }
    }
    for point in best.free() {
        *point = point.map(f32::round);
    }
    best
}

fn low(catalogue: &Shared, car: &Item, open_wheels: bool) -> Low {
    // (A formula car's line goes over the gearbox: a flat six's, which goes in too, stands higher. And
    // beside a charged engine's cone, which `intake/laying.rs` puts there.)
    let higher = [
        ([0.0, 0.33, 0.76], [0.34, 0.34, 0.14]),
        ([0.0, 0.31, 1.05], [0.23, 0.24, 0.44]),
        ([-0.12, 0.505, 0.91], [0.12, 0.12, 0.1]),
    ];
    let higher = higher
        .into_iter()
        .filter(|_| open_wheels)
        .map(|(at, size)| {
            let solid = Solid::cuboid(at.into(), size.into());
            ("another engine's gearbox or cone".into(), solid, 0.01)
        });
    (low_down(catalogue, car, 0.6).into_iter().chain(higher))
        .map(|(name, solid, margin)| (name, Pieces::of(&solid), margin))
        .collect()
}

include!("cars.rs");

/// The files of `car`'s exhaust for the engine `code`, along `ways`: the bores that flow as much as its
/// engine's own exhaust does.
fn parts_of(
    catalogue: &Shared,
    trim: &str,
    ways: &[(Way, Opening)],
    more: [f64; 3],
    crossover: bool,
) -> (Vec<(Stage, Piping)>, String) {
    let setup = CarSetup::looked_at(catalogue, &crate::catalogue::trim(catalogue, trim).car, &[]);
    let parts = &setup.unwrap().engine.parts;
    let own = &catalogue.families[parts.family].versions[parts.version]
        .block
        .exhaust;
    let sides = ways.len() as f64;
    let [pipe, catalyst, silencer] = [
        own.pipe_area as f64 * more[0],
        own.cat_area.unwrap() as f64 * more[1],
        own.silencer_area.unwrap() as f64 * more[2],
    ];
    let flows = [catalyst, silencer].map(|area| (area * 1e6 / sides * 1e4).round() / 1e4);
    // (Each line's: the front pipe's, the middle pipe's before a crossover and after it, the tailpipe's.)
    let made = |ways: &[(Way, Opening)], bores: &[[f32; 4]], crossover: bool| {
        let mut all: Vec<(Stage, Piping)> = (Stage::ALL.iter())
            .map(|stage| (*stage, Piping { pipes: Vec::new() }))
            .collect();
        let mut crossings = Vec::new();
        for ((way, outlet), [front, middle, after, tail]) in ways.iter().zip(bores.iter().copied())
        {
            let laid = way.laid(outlet);
            let points: Vec<[f32; 3]> = laid.points.iter().map(|p| p.to_array()).collect();
            let [cat, silencer] = laid.bodies;
            let mut add = |stage: usize, path: &[[f32; 3]], bore: [f32; 2], ends, shell, bosses| {
                all[stage].1.pipes.push(Pipe {
                    path: path.to_vec(),
                    bore,
                    ends,
                    shell,
                    bosses,
                });
            };
            let shell = |is, size, flow| {
                Some(Shell {
                    is,
                    size,
                    flow,
                    holds: None,
                })
            };
            // (Out of the engine's outlet it widens to the front pipe's bore.)
            add(
                0,
                &points[..2],
                [outlet.bore, front],
                [outlet.end, End::Weld],
                None,
                vec![],
            );
            let boss = vec![(Boss::Lambda, 0.5)];
            add(
                0,
                &points[1..=cat],
                [front; 2],
                [End::Weld, End::Flange],
                None,
                boss,
            );
            let inside = shell(Inside::Catalyst, way.catalyst.size, flows[0]);
            add(
                1,
                &points[cat..cat + 2],
                [front, middle],
                [End::Flange; 2],
                inside,
                vec![],
            );
            let run = &points[cat + 1..=silencer];
            if crossover {
                // An H: a short pipe between the two lines, at their first bends after the catalysts.
                let at = 2;
                crossings.push(run[at]);
                add(
                    2,
                    &run[..=at],
                    [middle; 2],
                    [End::Flange, End::Weld],
                    None,
                    vec![],
                );
                add(
                    2,
                    &run[at..],
                    [after; 2],
                    [End::Weld, End::Slip],
                    None,
                    vec![],
                );
            } else {
                add(2, run, [middle; 2], [End::Flange, End::Slip], None, vec![]);
            }
            let inside = shell(Inside::Silencer, way.silencer.size, flows[1]);
            let middle = if crossover { after } else { middle };
            add(
                3,
                &points[silencer..silencer + 2],
                [middle, tail],
                [End::Slip; 2],
                inside,
                vec![],
            );
            add(
                4,
                &points[silencer + 1..],
                [tail; 2],
                [End::Slip, End::Tip],
                None,
                vec![],
            );
        }
        if let [a, b] = crossings[..] {
            all[2].1.pipes.push(Pipe {
                path: vec![a, b],
                bore: [(bores[0][1] * 0.8).round(); 2],
                ends: [End::Weld; 2],
                shell: None,
                bosses: Vec::new(),
            });
        }
        all
    };
    let line = |ways: &[(Way, Opening)], bores: &[[f32; 4]], crossover: bool| {
        let outlets: Vec<Opening> = ways.iter().map(|(_, outlet)| *outlet).collect();
        let made = made(ways, bores, crossover);
        let parts: Vec<&Piping> = made.iter().map(|(_, part)| part).collect();
        reduce(&outlets, &parts).unwrap()
    };
    let pipe = pipe as f32;
    // What a line's pipes hold the gas up by, with what it loses leaving.
    let held = |way: &(Way, Opening), bores: [f32; 4]| -> f64 {
        let across = f64::from(bores[3]) * f64::from(bores[3]) * std::f64::consts::PI / 4.0;
        let made = made(std::slice::from_ref(way), &[bores], crossover);
        let pipes = made.iter().flat_map(|(_, part)| &part.pipes);
        let plain = pipes.filter(|pipe| pipe.shell.is_none());
        plain.map(Pipe::resistance).sum::<f64>() + 1.0 / (across * across)
    };
    // By dice, until it's to the bit what the engine's own exhaust has: each line half of it, and
    // before a crossover the two alike, so that nothing goes across.
    // (What little does takes a hair.)
    let hair = if crossover { 1.0 - 4e-7 } else { 1.0 };
    let wanted = sides / (f64::from(pipe) * 1e6);
    let wanted = wanted * wanted * hair;
    let mut dice = Dice(11);
    let mut bores: Vec<[f32; 4]> = Vec::new();
    // (Not every first line of two leaves the second one that goes.)
    let mut tries = 0;
    while bores.len() < ways.len() {
        let way = &ways[bores.len()];

        let even = (2000..15_000).find(|n| held(way, [*n as f32 / 100.0; 4]) <= wanted);
        let even = even.unwrap() as f32 / 100.0;
        let (mut best, mut least) = ([even; 4], f32::INFINITY);
        for _ in 0..400_000 {
            let mut tried = [0; 4].map(|_| ((even + 1.5 * dice.even()) * 100.0).round() / 100.0);
            match bores.first() {
                Some([front, middle, ..]) if crossover => {
                    tried[..2].copy_from_slice(&[*front, *middle])
                }
                _ if !crossover => tried[2] = tried[1],
                _ => {}
            }
            // (The tailpipe's by the others, to a hundredth, for a hair more or less.)
            let wanted = wanted
                * (1.0
                    + if crossover {
                        2e-6 * f64::from(dice.even())
                    } else {
                        0.0
                    });
            let (mut under, mut over) = (2000, 15_000);
            while over - under > 1 {
                tried[3] = ((under + over) / 2) as f32 / 100.0;
                match held(way, tried) > wanted {
                    true => under = (under + over) / 2,
                    false => over = (under + over) / 2,
                }
            }
            tried[3] = under as f32 / 100.0;
            // (By what the game makes of it.)
            let joined: Vec<[f32; 4]> = match crossover {
                true => bores.iter().copied().chain([tried]).collect(),
                false => vec![tried],
            };
            let from = if crossover { 0 } else { bores.len() };
            let some = &ways[from..from + joined.len()];
            let came = line(some, &joined, crossover);
            let share = joined.len() as f32 / sides as f32;
            let flows =
                |came: Option<f32>, own: f64| (came.unwrap() / (own as f32 * share) - 1.0).abs();
            let first = if crossover && joined.len() == 1 {
                1.8e-7
            } else {
                0.0
            };
            let off = (came.pipe / (pipe * share) - 1.0 - first).abs()
                + flows(came.catalyst, catalyst)
                + flows(came.silencer, silencer);
            if off < least {
                (best, least) = (tried, off);
            }
            if off < 3e-8 {
                break;
            }
        }
        bores.push(best);
        tries += 1;
        if crossover && bores.len() == 2 && least >= 3e-8 && tries < 40 {
            bores.clear();
        }
    }
    let came = line(ways, &bores, crossover);
    let says = format!(
        "{trim}: {} bores {bores:?}, pipe {:.4} for {:.4} mm² ({:+.1e}), catalyst {:?} for {:?}, silencer {:?} \
         for {:?}, {:.1} l, open {:.2}, gaps {:?}",
        match (came.pipe, came.catalyst, came.silencer) {
            same if same == (pipe, Some(catalyst as f32), Some(silencer as f32)) => "to the bit",
            _ => "NOT to the bit",
        },
        came.pipe * 1e6,
        pipe * 1e6,
        came.pipe / pipe - 1.0,
        came.catalyst.map(|a| a * 1e6),
        catalyst as f32 * 1e6,
        came.silencer.map(|a| a * 1e6),
        silencer as f32 * 1e6,
        came.volume,
        came.open,
        came.gaps,
    );
    (made(ways, &bores, crossover), says)
}

const NAMES: [(&str, &str, f32); 5] = [
    ("front-pipe", "front pipe", 3.0),
    ("catalyst", "catalyst", 5.0),
    ("middle-pipe", "middle pipe", 2.0),
    ("silencer", "silencer", 7.0),
    ("tailpipe", "tailpipe", 1.0),
];

/// The text of the file of `part`, called `name`, for the chassis `car`.
/// (`kind`: what it is, what its mount and its test are called.)
pub(in crate::geometry) fn file(
    (kind, mount, test): (&str, &str, &str),
    car: &str,
    name: &str,
    stage: Stage,
    mass: f32,
    about: &str,
    part: &Piping,
) -> String {
    let mut bounds = [Vec3::INFINITY, Vec3::NEG_INFINITY];
    for pipe in &part.pipes {
        let [low, high] = solid(pipe).bounds();
        bounds = [bounds[0].min(low), bounds[1].max(high)];
    }
    let mut packed = (bounds[1] - bounds[0])
        .to_array()
        .map(|m| (m * 100.0).ceil() / 100.0);
    packed.sort_by(|a, b| b.total_cmp(a));
    // (A longer one comes in two lengths.)
    packed[0] = packed[0].min(1.5);
    let mut out = String::new();
    let point = |p: [f32; 3]| format!("({}, {}, {})", p[0], p[1], p[2]);
    if !about.is_empty() {
        writeln!(out, "// {about}").unwrap();
    }
    writeln!(
        out,
        "// Laid by the ignored test `{test}` (in the body's design frame, mm)."
    )
    .unwrap();
    writeln!(
        out,
        "{kind}(\n    maker: \"exhausts\",\n    name: \"{name}\","
    )
    .unwrap();
    writeln!(
        out,
        "    packed: ({:?}, {:?}, {:?}),\n    mass: {mass:?},",
        packed[0], packed[1], packed[2]
    )
    .unwrap();
    writeln!(out, "    interfaces: [\"{car}.{mount}\"],").unwrap();
    writeln!(
        out,
        "    data: (\n        place: {stage:?},\n        pipes: ["
    )
    .unwrap();
    for pipe in &part.pipes {
        let path: Vec<String> = pipe.path.iter().map(|p| point(*p)).collect();
        writeln!(out, "            (").unwrap();
        writeln!(out, "                path: [{}],", path.join(", ")).unwrap();
        let ([a, b], [from, to]) = (pipe.bore, pipe.ends);
        writeln!(
            out,
            "                bore: ({a:?}, {b:?}), ends: ({from:?}, {to:?}),"
        )
        .unwrap();
        if let Some(Shell {
            is,
            size: [w, h],
            flow,
            holds,
        }) = pipe.shell
        {
            let holds = holds.map_or(String::new(), |l| format!(", holds: Some({l:?})"));
            writeln!(
                out,
                "                shell: (is: {is:?}, size: ({w:?}, {h:?}), flow: {flow:?}{holds}),"
            )
            .unwrap();
        }
        if !pipe.bosses.is_empty() {
            writeln!(out, "                bosses: {:?},", pipe.bosses).unwrap();
        }
        writeln!(out, "            ),").unwrap();
    }
    writeln!(out, "        ],\n    ),\n)").unwrap();
    out
}

#[test]
#[ignore]
fn lay_the_factory_exhausts() {
    let catalogue = builtin();
    let only = std::env::var("LAY").ok();
    for lay in cars() {
        let mut last: Option<Vec<Way>> = None;
        for (code, trim) in lay.engines {
            if only
                .as_ref()
                .is_some_and(|only| !trim.starts_with(only.as_str()))
            {
                continue;
            }
            let car = &crate::catalogue::trim(&catalogue, trim).car;
            let setup = CarSetup::looked_at(&catalogue, car, &[]).unwrap();
            let chassis = setup.build.chassis();
            let found = outlets(&catalogue, chassis, car, &setup.engine.parts.hardware());
            let low = low(&catalogue, car, chassis.body.open_wheels);
            let rough = last.clone().unwrap_or_else(|| lay.ways.clone());
            let mut ways: Vec<(Way, Opening)> = Vec::new();
            for (n, way) in rough.iter().enumerate() {
                let mut outlet = found[way.outlet];
                outlet.at = outlet.at.map(f32::round);
                let judge = Judge {
                    low: &low,
                    outlet,
                    rough: way.clone(),
                    bore: lay.bore,
                };
                // (The same from the catalyst back for all of a car's engines, if that goes.)
                let front = settle(&judge, 60_000, 0..way.down.len());
                let all = way.clone().free().len();
                let settled = match last.is_some() && judge.wrong(&front).is_empty() {
                    true => front,
                    false => settle(&judge, 60_000, 0..all),
                };
                // (Up to the crossover the other line's mirror image, so that they hold the gas up alike.)
                let settled = match (lay.crossover && n == 1, ways.first()) {
                    (true, Some((first, _))) => {
                        let mut mirrored = way.clone();
                        let shared = way.down.len() + 2;
                        let mut first: Way = first.clone();
                        let points = mirrored.free().into_iter().zip(first.free());
                        for (to, [x, y, z]) in points.take(shared).map(|(to, from)| (to, *from)) {
                            *to = [-x, y, z];
                        }
                        let judge = Judge {
                            rough: mirrored,
                            ..judge
                        };
                        let settled = settle(&judge, 60_000, shared..all);
                        println!("   mirrored: {:?}", judge.wrong(&settled));
                        settled
                    }
                    _ => settled,
                };
                println!(
                    "{code} {trim}: cost {:.0} {:?}",
                    judge.cost(&settled),
                    judge.wrong(&settled)
                );
                println!(
                    "   {:?}",
                    settled
                        .laid(&outlet)
                        .points
                        .iter()
                        .map(|p| p.to_array())
                        .collect::<Vec<_>>()
                );
                ways.push((settled, outlet));
            }
            last = Some(ways.iter().map(|(way, _)| way.clone()).collect());
            let (made, says) = parts_of(&catalogue, trim, &ways, lay.more(code), lay.crossover);
            println!("   {says}");
            let folder = format!("catalogue/{}/exhaust/{code}", lay.car);
            std::fs::create_dir_all(&folder).unwrap();
            for ((stage, part), (name, called, mass)) in made.iter().zip(NAMES) {
                let title = format!("{} {} {called}", chassis.name, code.to_uppercase());
                let from = ("Exhaust", "exhaust", "lay_the_factory_exhausts");
                let text = file(from, lay.car, &title, *stage, mass, lay.about, part);
                std::fs::write(format!("{folder}/{name}.ron"), text).unwrap();
            }
        }
    }
}
