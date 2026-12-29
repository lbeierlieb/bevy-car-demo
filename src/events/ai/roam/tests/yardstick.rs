//! How fast a car goes over a way at its best: what a good player would do there, to know what the
//! AI cars lose and where.
//!
//! The way's line is driven again and again by the race's driver with a speed profile of its own:
//! everywhere a little more is asked of the tires each time, and less again just before where the car
//! ran wide, slid or touched something, until nothing's left to find (`learn`). The best clean run is
//! the yardstick.

use super::*;
use crate::events::ai::{Grip, Path, Profile};

/// So often it's driven; the last so many ask for no more anywhere.
const RUNS: usize = 48;
const SETTLES: usize = 22;
/// Each time so much more is asked of the tires, up to so much of what `Grip` counts on; where it went wrong
/// so much less, and never again more than that.
const MORE: f32 = 1.05;
const MOST: f32 = 1.45;
const LESS: f32 = 0.9;
/// Its side this far past the road's edge (m), or its middle this far off a line that's nearer the edge
/// or past it, it ran wide.
const PAST_EDGE: f32 = 0.3;
const OFF_LINE: f32 = 0.7;
/// Slower than this (m/s) that's no fault.
const HAIRPIN: f32 = 8.0;
/// The body slides by more than this (rad).
const SLIDES: f32 = 0.3;

/// A way over the roads: its line, what's asked of the tires at each of its points, and where on it the
/// place is.
pub(in super::super::super) struct Course {
    pub path: Arc<Path>,
    pub grip: Grip,
    pub there: f32,
    pub start: (Vec2, f32),
}

/// What went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super::super) enum Fault {
    Wide,
    Slid,
    Touched,
    Stopped,
}

/// A run over it: how long it took (s), when it was at each point (s) and how fast (m/s), where it
/// went wrong (m along).
#[derive(Clone)]
pub(in super::super::super) struct Run {
    pub time: f32,
    pub at: Vec<f32>,
    pub speeds: Vec<f32>,
    pub faults: Vec<(f32, Fault)>,
}

impl Course {
    /// The quickest way for `trim` from `on` to `to` (the direction it sets off in that needs no turning
    /// round).
    pub fn new(net: &Arc<Net>, trim: &str, on: OnRoad, to: Vec2) -> Option<Self> {
        let setup = CarSetup::named(trim);
        let pace = Arc::new(Pace::new(net, &setup, 1.0, 0.0));
        let ask = |pose: Pose| Ask {
            net: net.clone(),
            pace: pace.clone(),
            want: Want::To {
                at: to,
                stop: false,
            },
            version: 0,
            target: None,
            not_round: f32::INFINITY,
            tight: Vec::new(),
            evades: false,
            shut: false,
            shape: Shape::of(&setup, 0.0),
            rubber: 1.0,
            from: From::Stand {
                pose,
                others: Vec::new(),
                jam: Vec::new(),
                come: 0,
                held: None,
            },
        };
        let leg = |forward| Leg {
            stretch: on.stretch,
            forward,
        };
        let pose = |leg: Leg| {
            let forward = net.way(leg, on.s);
            Pose {
                rear: net.point(on) - forward * Shape::of(&setup, 0.0).middle,
                forward,
                height: net.height(on) + 0.5,
            }
        };
        let target = ask(pose(leg(true))).target(0);
        let leg = [leg(true), leg(false)]
            .into_iter()
            .filter(|&leg| !net.wrong_way(leg))
            .min_by(|&a, &b| {
                let time = |leg| target.to.from(net, &pace, leg, on.s);
                time(a).total_cmp(&time(b))
            })?;
        let ask = ask(pose(leg));
        let way = net.way(leg, on.s);
        let mut begin = ask.standing(leg, on.s, net.point(on), way, 0);
        // (As far as a car this fast looks ahead: to the end.)
        begin.speed = 400.0;
        let way = ask.way(&target, &begin, (&[], None), false)?;
        let there = way.there.filter(|_| way.end != End::Round)?;
        let (line, tight) = ask.line(&target, begin, &way)?;
        if tight.is_some() {
            return None;
        }
        // (What `Grip` counts on, not what the driver asks.)
        let mut path = Arc::unwrap_or_clone(line.path);
        for (hold, width) in path.going.hold.iter_mut().zip(&path.widths) {
            *hold /= if *width < TRACK { PUSH.1 } else { PUSH.0 };
        }
        let start = standing_at(net, on, !leg.forward);
        Some(Self {
            path: Arc::new(path),
            grip: pace.grip,
            there,
            start,
        })
    }

    /// Driven once with `asks` of the tires at each point (of what `Grip` counts on).
    pub fn run(&self, terrain: &Terrain, trim: &str, asks: &[f32]) -> Run {
        let mut path = (*self.path).clone();
        for (hold, asks) in path.going.hold.iter_mut().zip(asks) {
            *hold *= asks;
        }
        let path = Arc::new(path);
        let (at, yaw) = self.start;
        let mut car = Car::spawn_at(CarSetup::named(trim), terrain, at.x, at.y, yaw);
        car.parking_brake = false;
        let mut brain = Brain::new(path.clone(), &car.setup, 1.0, 0.0, 0.0);
        brain.profile = Profile::new(&path, self.grip);
        brain.roams = true;
        let n = path.points.len();
        let mut run = Run {
            time: f32::INFINITY,
            at: vec![f32::NAN; n],
            speeds: vec![0.0; n],
            faults: Vec::new(),
        };
        let half = car.setup.hull.half.x;
        let mut time = 0.0;
        let mut contacts = Vec::new();
        while time < 900.0 {
            Brain::prepare(&mut car);
            let input = brain.think(&car, &Sense::default());
            car.drive(&input, STEP);
            crate::sim::step_car_in(&mut car, terrain, None, crate::sim::Air::CLEAR, STEP);
            time += STEP;
            let Some(s) = brain.along() else { continue };
            let i = path.index(((s - path.first) / path.step).round() as isize);
            if run.at[i].is_nan() {
                run.at[i] = time;
                run.speeds[i] = car.body.velocity.length();
            }
            if s > self.there - 20.0 {
                run.time = time;
                break;
            }
            let p = car.body.position;
            let off = brain.off_left(&path, s, p.xz());
            let (right, left) = path.edges_at(s);
            let within =
                (right + half - PAST_EDGE).min(-OFF_LINE)..=(left - half + PAST_EDGE).max(OFF_LINE);
            let forward = (car.body.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::X);
            let going = car.body.velocity.xz();
            let slides = going.length() > 6.0
                && maths::atan2(going.perp_dot(forward).abs(), going.dot(forward)) > SLIDES;
            contacts.clear();
            let hull = car.setup.hull.placed(p, car.body.rotation);
            terrain.obstacles.contacts(&hull, &mut contacts);
            let wrong = if !contacts.is_empty() {
                Some(Fault::Touched)
            } else if slides {
                Some(Fault::Slid)
            } else {
                // (Slowly round the hairpins of tracks it's off them however slowly it goes.)
                let wide = !within.contains(&off) && going.length() > HAIRPIN;
                wide.then_some(Fault::Wide)
            };
            if let Some(wrong) = wrong
                && time > 1.0
                && run.faults.last().is_none_or(|last| s - last.0 > 15.0)
            {
                run.faults.push((s, wrong));
            }
            if brain.gave_up || !car.drivetrain.running {
                run.faults.push((s, Fault::Stopped));
                break;
            }
        }
        run
    }

    /// The best clean run, and what it asked of the tires at each point.
    pub fn learn(&self, terrain: &Terrain, trim: &str) -> Option<(Run, Vec<f32>)> {
        let path = &*self.path;
        let n = path.points.len();
        let mut asks = vec![0.9f32; n];
        let mut most = vec![MOST; n];
        let mut best: Option<(Run, Vec<f32>)> = None;
        for k in 0..RUNS {
            let run = self.run(terrain, trim, &asks);
            if run.faults.is_empty() && best.as_ref().is_none_or(|(best, _)| run.time < best.time) {
                best = Some((run.clone(), asks.clone()));
            }
            let was = asks.clone();
            if k + SETTLES < RUNS {
                for (asks, most) in asks.iter_mut().zip(&most) {
                    *asks = (*asks * MORE).min(*most);
                }
            }
            for &(s, _) in &run.faults {
                let i = path.index(((s - path.first) / path.step).round() as isize);
                let v = run.speeds[..=i]
                    .iter()
                    .rev()
                    .take(20)
                    .copied()
                    .fold(0.0, f32::max);
                let from = s - 12.0 - 1.0 * v;
                for j in 0..n {
                    let at = path.first + j as f32 * path.step;
                    if (from..s + 6.0).contains(&at) {
                        asks[j] = asks[j].min(was[j] * LESS);
                        most[j] = asks[j];
                    }
                }
            }
        }
        best
    }
}

/// Ways of so many km for the measuring runs, the same for a number: where from and to, and in what.
pub(in super::super::super) fn way(net: &Net, seed: u64) -> (OnRoad, Vec2, &'static str) {
    let mut dice = Dice(100 + seed);
    let from = place(net, &mut dice, |_, road| {
        road.for_cars() && road.oneway == 0
    });
    let at = net.point(from);
    let to = place(net, &mut dice, |on, road| {
        road.for_cars() && (2000.0..5000.0).contains(&net.point(on).distance(at))
    });
    let trim = ["vireo.2-0", "merrow.r80"][(seed / 2 % 2) as usize];
    (from, net.point(to), trim)
}

/// The AI car's drive over the same way: when it was at each point of the course's line, how long it
/// stood or went by slow moves, and where it was off that way.
fn driven(terrain: &Terrain, net: &Arc<Net>, course: &Course, trim: &str, to: Vec2) -> (Run, f32) {
    let path = &*course.path;
    let mut roamer = Roamer::new(terrain, net, &Desk::here(), trim, course.start);
    roamer.driver = Driver::new(net.clone(), Desk::here(), 1.0);
    roamer.driver.want(Some(Want::To {
        at: to,
        stop: false,
    }));
    let n = path.points.len();
    let mut run = Run {
        time: f32::INFINITY,
        at: vec![f32::NAN; n],
        speeds: vec![0.0; n],
        faults: Vec::new(),
    };
    let (mut s, mut moves) = (path.first, 0.0);
    let mut time = 0.0;
    while time < 900.0 {
        step(
            terrain,
            std::slice::from_mut(&mut roamer),
            time,
            &mut Cost::default(),
        );
        time += STEP;
        let near = path.nearest(roamer.at(), s - 20.0, s + 60.0);
        moves += if matches!(roamer.driver.doing, Doing::Drive(..)) {
            0.0
        } else {
            STEP
        };
        if near.1 > 15.0 {
            // (Another way: from where it comes back.)
            let near = path.nearest(roamer.at(), s, course.there);
            if near.1 < 5.0 {
                s = near.0;
            }
        } else {
            s = near.0;
            let i = path.index(((s - path.first) / path.step).round() as isize);
            if run.at[i].is_nan() {
                run.at[i] = time;
                run.speeds[i] = roamer.car.body.velocity.length();
            }
        }
        if s > course.there - 20.0 {
            run.time = time;
            break;
        }
    }
    run.faults = (roamer.touches.iter())
        .map(|_| (0.0, Fault::Touched))
        .collect();
    (run, moves)
}

/// What a car does at a point of its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    SetsOff,
    Bend,
    Brakes,
    Pulls,
}

/// Measuring: how much longer the AI's drivers take over ways than the same car at its best, and
/// where. (`WAYS=n`, `WAY=k` one; `YARD_BENDS=1` prints what each bend held.)
#[test]
#[ignore = "measures: minutes"]
fn measure_against_the_best() {
    let ways: u64 = std::env::var("WAYS").map_or(32, |v| v.parse().unwrap());
    let only: Option<u64> = std::env::var("WAY").ok().map(|v| v.parse().unwrap());
    let (terrain, net) = gerach();
    let jobs: Vec<u64> = (0..ways).filter(|k| only.is_none_or(|o| o == *k)).collect();
    let done = in_parallel(&jobs, |&seed| {
        let (from, to, trim) = way(&net, seed);
        let Some(course) = Course::new(&net, trim, from, to) else {
            return Err(format!("way {seed}: a turn too tight on it"));
        };
        let path = &*course.path;
        let n = path.points.len();
        let same = course.run(&terrain, trim, &vec![1.0; n]);
        if std::env::var("YARD_EVEN").is_ok() {
            for asks in [0.9, 1.0, 1.1, 1.2, 1.3, 1.4] {
                let run = course.run(&terrain, trim, &vec![asks; n]);
                let of = |kind| run.faults.iter().filter(|f| f.1 == kind).count();
                println!(
                    "EVEN {seed} {trim} {asks}: {:.1} s, wide {}, slid {}, touched {}, stopped {}",
                    run.time,
                    of(Fault::Wide),
                    of(Fault::Slid),
                    of(Fault::Touched),
                    of(Fault::Stopped),
                );
                for &(s, fault) in &run.faults {
                    let i = path.index(((s - path.first) / path.step).round() as isize);
                    let span = i.saturating_sub(12)..(i + 1).min(n);
                    let k = span.clone().map(|j| path.curvature[j]);
                    let k = k.fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
                    let (right, left) = path.edges[i];
                    println!(
                        "FAULT {seed} {trim} {asks} {fault:?} s {s:.0} at {:.0} v {:.1} k {k:.3} edges \
                         {right:.1} {left:.1} hold {:.2} fall {:.1}",
                        path.points[i], run.speeds[i], path.going.hold[i], path.going.fall[i],
                    );
                }
            }
        }
        let Some((best, asks)) = course.learn(&terrain, trim) else {
            return Err(format!("way {seed}: no clean run"));
        };
        let (drive, moves) = driven(&terrain, &net, &course, trim, to);
        // Where the time goes, every so many points.
        const EVERY: usize = 5;
        let mut lost = [0.0f32; 4];
        let time = |run: &Run, i: usize| {
            (i..(i + EVERY).min(n))
                .map(|i| run.at[i])
                .find(|t| !t.is_nan())
        };
        for i in (0..n.saturating_sub(2 * EVERY)).step_by(EVERY) {
            let j = i + EVERY;
            let (Some(a), Some(b)) = (time(&best, i), time(&best, j)) else {
                continue;
            };
            let (Some(c), Some(d)) = (time(&drive, i), time(&drive, j)) else {
                continue;
            };
            let v = best.speeds[i..j].iter().copied().fold(0.0, f32::max);
            let bend = path.curvature[i..j]
                .iter()
                .map(|k| k.abs())
                .fold(0.0, f32::max);
            let hold = path.going.hold[i];
            let part = if c < 6.0 {
                Part::SetsOff
            } else if v * v * bend > 0.6 * course.grip.lateral * hold * asks[i] {
                Part::Bend
            } else if best.speeds[j].max(0.1) < best.speeds[i] - 0.4 {
                Part::Brakes
            } else {
                Part::Pulls
            };
            lost[part as usize] += (d - c) - (b - a);
        }
        if std::env::var("YARD_BENDS").is_ok() {
            // Each bend it was slowest at: what it held, and the room.
            for i in 3..n - 3 {
                let k = path.curvature[i].abs();
                let near = i.saturating_sub(4)..(i + 5).min(n);
                if k < 0.008 || near.clone().any(|j| path.curvature[j].abs() > k) {
                    continue;
                }
                let out = if path.curvature[i] > 0.0 {
                    -path.edges[i].0
                } else {
                    path.edges[i].1
                };
                let clear = if path.curvature[i] > 0.0 {
                    -path.clear[i].0
                } else {
                    path.clear[i].1
                };
                let v = best.speeds[near].iter().copied().filter(|v| *v > 0.0);
                println!(
                    "BEND {seed} {trim} k {k:.3} v {:.1} asks {:.2} hold {:.2} out {out:.1} clear {:.1} width {:.1} fall {:.1}",
                    v.fold(f32::INFINITY, f32::min),
                    asks[i],
                    path.going.hold[i],
                    clear.min(99.0),
                    path.widths[i],
                    path.going.fall[i],
                );
            }
        }
        Ok((seed, trim, best.time, same, drive, moves, lost))
    });
    let (mut sums, mut lost, mut stood) = ([0.0f32; 3], [0.0f32; 4], 0.0);
    for done in done {
        let (seed, trim, best, same, drive, moves, parts) = match done {
            Ok(done) => done,
            Err(why) => {
                println!("{why}");
                continue;
            }
        };
        println!(
            "way {seed} {trim}: at its best {best:.1} s, as reckoned {:.1} s ({} faults), the AI car {:.1} s \
             ({:+.1} %, {} touches, {moves:.0} s by moves or standing), lost {parts:.1?}",
            same.time,
            same.faults.len(),
            drive.time,
            (drive.time / best - 1.0) * 100.0,
            drive.faults.len(),
        );
        if drive.time.is_finite() && same.time.is_finite() {
            sums[0] += best;
            sums[1] += same.time;
            sums[2] += drive.time;
            stood += moves;
            (lost.iter_mut().zip(parts)).for_each(|(lost, part)| *lost += part);
        }
    }
    println!(
        "== at their best {:.0} s, as reckoned on one line {:.0} s ({:+.1} %), the AI cars {:.0} s ({:+.1} %), \
         {stood:.0} s of it by moves or standing; lost setting off {:.1}, in bends {:.1}, braking {:.1}, on \
         the gas {:.1}",
        sums[0],
        sums[1],
        (sums[1] / sums[0] - 1.0) * 100.0,
        sums[2],
        (sums[2] / sums[0] - 1.0) * 100.0,
        lost[0],
        lost[1],
        lost[2],
        lost[3],
    );
}

/// Looking at one way (`WAY=k` of `traffic::tests::measure_time_among_traffic`), without traffic: all
/// it does.
#[test]
#[ignore = "prints what one does"]
fn trace_a_way() {
    let (terrain, net) = gerach();
    let seed = std::env::var("WAY").map_or(0, |v| v.parse().unwrap());
    let (from, to, trim) = way(&net, seed);
    let start = standing_at(&net, from, !seed.is_multiple_of(2));
    let mut roamer = Roamer::new(&terrain, &net, &Desk::here(), trim, start);
    roamer.driver = Driver::new(net.clone(), Desk::here(), 0.95);
    roamer.driver.want(Some(Want::To {
        at: to,
        stop: false,
    }));
    let (mut time, mut did) = (0.0, String::new());
    while time < 600.0 && roamer.at().distance(to) > 20.0 {
        step(
            &terrain,
            std::slice::from_mut(&mut roamer),
            time,
            &mut Cost::default(),
        );
        time += STEP;
        let doing = roamer.driver.does();
        if doing != did {
            println!(
                "{time:.2} s at {:.1} faces {:.2} v {:.1}: {doing}",
                roamer.at(),
                roamer.car.body.rotation * Vec3::NEG_Z,
                roamer.car.forward_speed()
            );
            did = doing;
        }
    }
    println!(
        "there after {time:.0} s, {:.0} m off",
        roamer.at().distance(to)
    );
}
