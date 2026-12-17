//! The railway (see "Railway" in `src/rail/CLAUDE.md`): a train on each of the map's lines
//! (`terrain::RailLine`), running back and forth by the server's game clock alone
//! (`Timetable`, `Train::at`), so the server and every game have it in the same place
//! with nothing sent but the clock. It is solid (`Train::body`, `Train::hull`), and
//! traffic waits for it at the level crossings (`closed`). The game draws the rails
//! (`track.rs`) and the train (`show.rs`).

pub mod show;
pub mod track;

use bevy::prelude::*;

use crate::net::daytime::{DAY, GameClock};
use crate::physics::collision::Obb;
use crate::physics::rigid_body::RigidBody;
use crate::terrain::stream::{ByGroup, Following};
use crate::terrain::{RailLine, Terrain};
use track::RAIL_TOP;

/// The train's top speed (m/s; the branch line's limit), how hard it speeds up and slows
/// down (m/s²).
pub const SPEED: f32 = 60.0 / 3.6;
pub const ACCELERATION: f32 = 0.6;
/// How long it stands at a stop, and at least at each end of the line (real s).
pub const DWELL: f64 = 40.0;
pub const TURN: f64 = 120.0;
/// Stops nearer an end or another stop than this are left out (m).
const STOPS_APART: f32 = 40.0;
/// The train: a railcar this long, wide and high (m), its bogies' centres this far apart.
pub const LENGTH: f32 = 25.0;
pub const WIDTH: f32 = 2.9;
pub const HEIGHT: f32 = 4.0;
pub const BOGIES: f32 = 17.5;
/// Its underside's height above the rails (m): its box starts there.
const UNDERSIDE: f32 = 0.3;
/// Its mass (kg).
pub const MASS: f32 = 70_000.0;
/// It keeps this far off the line's ends (m).
const END_GAP: f32 = 5.0;
/// A level crossing is closed while the train (and this much either side, m) is on it or
/// will be within `WARN` (s).
const CROSSING_MARGIN: f32 = 8.0;
pub const WARN: f64 = 20.0;

/// When and where the train on a line is: there and back along its stops, waiting at
/// each end, a whole number of times a game day (so midnight is no jump).
#[derive(Clone, Debug)]
pub struct Timetable {
    /// Where it stands at the ends and stops, from the first end (its middle, m along).
    stops: Vec<f32>,
    /// The time each leg between them takes (s).
    legs: Vec<f64>,
    /// One way, with its stops (s).
    run: f64,
}

/// Where a train is: its middle (m along its line) and how fast it goes along it (m/s;
/// negative going back).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub along: f32,
    pub speed: f32,
}

impl Timetable {
    pub fn new(line: &RailLine) -> Self {
        let (first, last) = (
            LENGTH / 2.0 + END_GAP,
            (line.length() - LENGTH / 2.0 - END_GAP).max(LENGTH / 2.0 + END_GAP),
        );
        let mut stops = vec![first];
        for &s in &line.stops {
            let s = s.clamp(first, last);
            if s - stops[stops.len() - 1] >= STOPS_APART && last - s >= STOPS_APART {
                stops.push(s);
            }
        }
        stops.push(last);
        let legs: Vec<f64> = (stops.windows(2)).map(|w| leg_time(w[1] - w[0])).collect();
        let run = legs.iter().sum::<f64>() + (stops.len() - 2) as f64 * DWELL;
        Self { stops, legs, run }
    }

    /// Where it stands at the ends and stops (its middle, m along).
    pub fn stops(&self) -> &[f32] {
        &self.stops
    }

    /// The real seconds there and back take at the least.
    fn natural(&self) -> f64 {
        2.0 * (self.run + TURN)
    }

    /// Where the train is at the time of day `seconds` on a clock running at `rate`
    /// (game seconds per real second).
    pub fn pose(&self, seconds: f64, rate: f64) -> Pose {
        let day = DAY / rate.max(1e-6);
        let rounds = (day / self.natural()).floor().max(1.0);
        let period = day / rounds;
        // A day too short for a round: it all goes faster.
        let pace = (self.natural() / period).max(1.0);
        let wait = (period * pace - 2.0 * self.run) / 2.0;
        let u = (seconds / rate.max(1e-6)).rem_euclid(period) * pace;
        let (along, speed) = if u < wait {
            (self.stops[0], 0.0)
        } else if u < wait + self.run {
            self.out(u - wait)
        } else if u < 2.0 * wait + self.run {
            (self.stops[self.stops.len() - 1], 0.0)
        } else {
            // Back is out run backwards.
            let (along, speed) = self.out(2.0 * (wait + self.run) - u);
            (along, -speed)
        };
        Pose {
            along,
            speed: speed * pace as f32,
        }
    }

    /// Where it is `t` s into the way out, and its speed.
    fn out(&self, mut t: f64) -> (f32, f32) {
        let last = self.legs.len() - 1;
        for (k, &time) in self.legs.iter().enumerate() {
            if t < time || k == last {
                let (s, v) = on_leg(self.stops[k + 1] - self.stops[k], t.min(time));
                return (self.stops[k] + s, v);
            }
            t -= time;
            if t < DWELL {
                return (self.stops[k + 1], 0.0);
            }
            t -= DWELL;
        }
        unreachable!()
    }
}

/// How long a leg of `d` m takes: speeding up, at `SPEED`, slowing down.
fn leg_time(d: f32) -> f64 {
    let (a, v, d) = (
        f64::from(ACCELERATION),
        f64::from(SPEED),
        f64::from(d.max(0.0)),
    );
    if d >= v * v / a {
        d / v + v / a
    } else {
        2.0 * (d / a).sqrt()
    }
}

/// How far along a leg of `d` m it is `t` s into it, and its speed.
fn on_leg(d: f32, t: f64) -> (f32, f32) {
    let (a, v, d) = (
        f64::from(ACCELERATION),
        f64::from(SPEED),
        f64::from(d.max(0.0)),
    );
    let total = leg_time(d as f32);
    let top = if d >= v * v / a { v } else { (d * a).sqrt() };
    let ramp = top / a;
    let (s, speed) = if t < ramp {
        (a * t * t / 2.0, a * t)
    } else if t < total - ramp {
        (top * top / (2.0 * a) + top * (t - ramp), top)
    } else {
        let left = (total - t).max(0.0);
        (d - a * left * left / 2.0, a * left)
    };
    (s.clamp(0.0, d) as f32, speed as f32)
}

/// A train where it is.
#[derive(Clone, Debug)]
pub struct Train {
    /// Which of the map's lines it's on.
    pub line: usize,
    pub pose: Pose,
    pub body: RigidBody,
}

impl Train {
    /// The train on `line` (the map's line `index`) at `time` on the server's clock, its
    /// game clock `clock`.
    pub fn at(
        index: usize,
        line: &RailLine,
        timetable: &Timetable,
        clock: &GameClock,
        time: f64,
    ) -> Self {
        let pose = timetable.pose(clock.at(time), clock.rate);
        Self {
            line: index,
            pose,
            body: body(line, pose),
        }
    }

    /// Its box in its body's frame.
    pub fn hull() -> Obb {
        Obb {
            center: Vec3::new(0.0, (UNDERSIDE + HEIGHT) / 2.0, 0.0),
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: Vec3::new(WIDTH / 2.0, (HEIGHT - UNDERSIDE) / 2.0, LENGTH / 2.0),
        }
    }
}

/// Its body for `pose`: on the rails between its bogies, facing the way along the line
/// (its design frame's -z), moving at its speed.
fn body(line: &RailLine, pose: Pose) -> RigidBody {
    let rails = |s: f32| {
        let (p, _) = line.at(s);
        p + Vec3::Y * RAIL_TOP
    };
    let (front, rear) = (
        rails(pose.along + BOGIES / 2.0),
        rails(pose.along - BOGIES / 2.0),
    );
    let forward = (front - rear).normalize_or(Vec3::NEG_Z);
    let rotation = Transform::IDENTITY.looking_to(forward, Vec3::Y).rotation;
    let size = Vec3::new(WIDTH, HEIGHT, LENGTH);
    let mut body = RigidBody::new(
        (front + rear) / 2.0,
        rotation,
        MASS,
        RigidBody::box_inertia(MASS, size),
    );
    body.velocity = forward * pose.speed;
    body
}

/// The map's lines' timetables and level crossings, worked out once per map.
#[derive(Resource, Clone, Debug, Default)]
pub struct Railway {
    pub timetables: Vec<Timetable>,
    /// Per line, its level crossings.
    pub crossings: Vec<Vec<crate::terrain::LevelCrossing>>,
}

impl Railway {
    pub fn new(terrain: &Terrain) -> Self {
        Self {
            timetables: terrain.rail_lines.iter().map(Timetable::new).collect(),
            crossings: (terrain.rail_lines.iter())
                .map(|line| terrain.level_crossings(line))
                .collect(),
        }
    }

    /// The trains at `time` on the server's clock, its game clock `clock`.
    pub fn trains(&self, terrain: &Terrain, clock: &GameClock, time: f64) -> Vec<Train> {
        self.each_train(terrain, clock, time).collect()
    }

    /// The same one by one (nothing gathered).
    pub fn each_train<'a>(
        &'a self,
        terrain: &'a Terrain,
        clock: &'a GameClock,
        time: f64,
    ) -> impl Iterator<Item = Train> + 'a {
        (terrain.rail_lines.iter().zip(&self.timetables).enumerate())
            .map(move |(i, (line, timetable))| Train::at(i, line, timetable, clock, time))
    }

    /// The train on the map's line `index` at `time`, as `trains` has it.
    pub fn train(
        &self,
        terrain: &Terrain,
        clock: &GameClock,
        time: f64,
        index: usize,
    ) -> Option<Train> {
        let (line, timetable) = (terrain.rail_lines.get(index)?, self.timetables.get(index)?);
        Some(Train::at(index, line, timetable, clock, time))
    }

    /// The level crossings closed at `time`: the train on or over them, or coming within
    /// `WARN` s. Each as where on the map it is, its road and the line's way there.
    pub fn closed(&self, terrain: &Terrain, clock: &GameClock, time: f64) -> Vec<Closed> {
        let mut closed = Vec::new();
        for (i, (line, timetable)) in terrain.rail_lines.iter().zip(&self.timetables).enumerate() {
            let reach = LENGTH / 2.0 + CROSSING_MARGIN;
            // Where it will be over the next `WARN` s, a second apart.
            let poses: Vec<f32> = (0..=WARN as usize)
                .map(|k| timetable.pose(clock.at(time + k as f64), clock.rate).along)
                .collect();
            for crossing in &self.crossings[i] {
                if poses.iter().any(|&s| (s - crossing.along).abs() <= reach) {
                    let (_, way) = line.at(crossing.along);
                    closed.push(Closed {
                        at: crossing.at,
                        road: crossing.road,
                        way,
                    });
                }
            }
        }
        closed
    }
}

/// What the server tells of the trains (`ToClient::Train`): their model's fingerprint
/// (`ToServer::Model`; 0: none) and their paint (sRGB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainLooks {
    pub model: u64,
    pub paint: [u8; 3],
}

crate::net::wire::fields!(TrainLooks { model, paint });

/// The trains' paint: a made-up livery's red under the light band (no operator's).
pub const PAINT: [u8; 3] = [196, 64, 48];

impl TrainLooks {
    /// The built-in train (the server's: it has the models; none on the web).
    pub fn built_in() -> Self {
        Self {
            model: crate::catalogue::models::fingerprint("train"),
            paint: PAINT,
        }
    }
}

/// A closed level crossing: where the centrelines cross, the road, the line's way there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closed {
    pub at: Vec2,
    pub road: usize,
    pub way: Vec2,
}

/// Keeps `Railway` for the map (on the server and in the game): the timetables worked
/// out for each map, the level crossings as the road grid here has them (a streamed
/// map's: only those of the line's segments a group came or went near again).
pub struct RailPlugin;

impl Plugin for RailPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Railway>()
            .add_systems(PreUpdate, keep_railway);
    }
}

/// What `keep_railway` follows of the map's groups: per line, its segments by the groups
/// round them and the crossings each found (`Terrain::segment_crossings`).
#[derive(Default)]
struct Kept {
    following: Following,
    lines: Vec<(ByGroup, Vec<Vec<crate::terrain::LevelCrossing>>)>,
}

/// How far round a segment of a line its crossings may look (m): more than the road
/// grid's cells at its ends reach.
const LOOKS: f32 = crate::terrain::stream::MARGIN;

fn keep_railway(
    terrain: Option<Res<Terrain>>,
    mut railway: ResMut<Railway>,
    mut kept: Local<Kept>,
) {
    let Some(terrain) = terrain else {
        return;
    };
    if terrain.is_added() {
        kept.following.forget();
    }
    let Some(followed) = kept.following.follow(&terrain) else {
        return;
    };
    let kept = &mut *kept;
    if followed.new {
        railway.timetables = terrain.rail_lines.iter().map(Timetable::new).collect();
        railway.crossings = vec![Vec::new(); terrain.rail_lines.len()];
        kept.lines = (terrain.rail_lines.iter())
            .map(|line| {
                let boxes = (line.points.windows(2))
                    .map(|w| (w[0].min(w[1]) - LOOKS, w[0].max(w[1]) + LOOKS));
                let segments = line.points.len().saturating_sub(1);
                (ByGroup::new(&terrain, boxes), vec![Vec::new(); segments])
            })
            .collect();
    }
    let changed: Vec<UVec2> = followed
        .came
        .iter()
        .chain(&followed.went)
        .copied()
        .collect();
    for (i, line) in terrain.rail_lines.iter().enumerate() {
        let (by_group, found) = &mut kept.lines[i];
        let redo = if followed.new {
            (0..found.len()).collect()
        } else {
            by_group.touching(&changed)
        };
        if redo.is_empty() && !followed.new {
            continue;
        }
        for k in redo {
            found[k] = terrain.segment_crossings(line, k);
        }
        railway.crossings[i] = crate::terrain::gather_crossings(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A streamed map's groups coming and going in any order give the level crossings
    /// that the groups here at the end give at once (and the whole map's where they're
    /// all here).
    #[test]
    fn level_crossings_follow_the_groups_as_found_all_at_once() {
        use crate::terrain::stream::change_groups;
        use crate::terrain::stream::tests::{comings_and_goings, gerach, group_files, streamed};
        let (whole, split) = gerach();
        let railway = |terrain: Terrain| {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, RailPlugin))
                .insert_resource(terrain);
            app.update();
            app
        };
        let crossings = |app: &App| app.world().resource::<Railway>().crossings.clone();
        // The groups along the line.
        let mut pool: Vec<UVec2> = (whole.rail_lines.iter())
            .flat_map(|line| line.points.iter().step_by(4))
            .flat_map(|&p| whole.groups_near(p, 50.0))
            .collect();
        pool.sort_unstable_by_key(|g| (g.y, g.x));
        pool.dedup();
        let all = crossings(&railway(whole.clone()));
        let total: usize = all.iter().map(Vec::len).sum();
        assert!(total > 5, "{total} crossings");
        for seed in 1..=3 {
            let (batches, here) = comings_and_goings(&pool, 6, seed);
            let mut app = railway(Terrain::from_layer(&split.layer).unwrap());
            for (came, went) in &batches {
                change_groups(app.world_mut(), &group_files(came), went).unwrap();
                app.update();
            }
            let mine = crossings(&app);
            let at_once = crossings(&railway(streamed(|g| here.contains(&g))));
            let count: usize = mine.iter().map(Vec::len).sum();
            println!("seed {seed}: {count} of {total} crossings");
            assert_eq!(mine, at_once, "seed {seed}");
            if seed > 1 {
                continue;
            }
            // Then every group: the whole map's.
            let rest: Vec<UVec2> = (whole.groups().into_iter())
                .filter(|g| !here.contains(g))
                .collect();
            change_groups(app.world_mut(), &group_files(&rest), &[]).unwrap();
            app.update();
            assert_eq!(crossings(&app), all, "seed {seed}: all here");
        }
    }

    #[test]
    fn the_train_runs_there_and_back_by_the_clock() {
        // Gerach's line on the default clock (a day in two hours): every real second of a
        // day, round midnight too.
        let terrain = Terrain::baked();
        let line = &terrain.rail_lines[0];
        let timetable = Timetable::new(line);
        let clock = GameClock::default();
        let day = DAY / clock.rate;
        let poses: Vec<Pose> = (0..=day as usize + 10)
            .map(|t| timetable.pose(clock.at(t as f64), clock.rate))
            .collect();
        let (first, last) = (
            timetable.stops[0],
            timetable.stops[timetable.stops.len() - 1],
        );
        for (t, pair) in poses.windows(2).enumerate() {
            let moved = (pair[1].along - pair[0].along).abs();
            assert!(moved <= SPEED * 1.01 + 0.01, "{t} s: {moved} m in a second");
            assert!((first..=last).contains(&pair[0].along), "{t}: {pair:?}");
            assert!(pair[0].speed.abs() <= SPEED + 1e-3, "{t}: {pair:?}");
            // Where it goes is what its speed says.
            let mean = (pair[0].speed + pair[1].speed) / 2.0;
            assert!(
                (pair[1].along - pair[0].along - mean).abs() < 0.5,
                "{t}: {pair:?}"
            );
        }
        // Out and back a whole number of times a day: at each end and through every stop,
        // standing at each, both ways.
        let at = |s: f32| {
            poses
                .iter()
                .filter(move |p| (p.along - s).abs() < 0.5 && p.speed == 0.0)
        };
        assert!(
            at(first).count() as f64 >= 2.0 * TURN,
            "{}",
            at(first).count()
        );
        assert!(at(last).count() as f64 >= 2.0 * TURN);
        for &stop in &timetable.stops[1..timetable.stops.len() - 1] {
            let standing = at(stop).count() as f64;
            assert!(standing >= 2.0 * (DWELL - 1.0), "{stop}: {standing} s");
        }
        let rounds = (poses.windows(2))
            .filter(|w| w[0].along == first && w[1].along > first)
            .count();
        assert!(rounds >= 2, "{rounds} rounds a day");
        assert!(
            timetable.run > 1100.0 && timetable.run < 1600.0,
            "{}",
            timetable.run
        );
        // A day of ten minutes is too short for a round: it goes faster, there and back.
        let fast = GameClock::new(10.0, 0.0);
        let poses: Vec<f32> = (0..600)
            .map(|t| timetable.pose(fast.at(t as f64), fast.rate).along)
            .collect();
        assert!(poses.contains(&first) && poses.contains(&last));
    }

    /// A car driving at the train's side at `speed` (m/s), the train standing or passing
    /// at `train` (m/s) on a straight line on flat ground: where the car's middle gets
    /// to across the line beside the train (m, negative before it), and the car's speed
    /// towards it at the end.
    fn into_the_train(speed: f32, train: f32) -> (f32, f32) {
        use crate::car::Car;
        use crate::sim::{STEP, push_off, step_car};
        let terrain = Terrain::flat();
        let line = RailLine::new(
            vec![Vec2::new(-500.0, 0.0), Vec2::new(500.0, 0.0)],
            vec![0.0, 0.0],
            Vec::new(),
        );
        // Facing north (-z), 12 m south of the line.
        let mut car = Car::spawn_at(crate::car::CarSetup::default(), &terrain, 0.0, 12.0, 0.0);
        let forward = (car.body.rotation * Vec3::NEG_Z).normalize();
        assert!(forward.z < -0.99, "{forward}");
        car.body.velocity = forward * speed;
        car.parking_brake = false;
        let radii = [true, false].map(|front| car.setup.axle(front).tire.radius);
        for corner in &mut car.corners {
            corner.omega = speed / radii[usize::from(!corner.front)];
        }
        let hull = Train::hull();
        let mut farthest = f32::MIN;
        for k in 0..(4.0 / STEP) as usize {
            let pose = Pose {
                along: 500.0 + train * k as f32 * STEP,
                speed: train,
            };
            let body = body(&line, pose);
            step_car(&mut car, &terrain, STEP);
            push_off(&mut car, [(&body, &hull)], STEP, |_, _, _, _| {});
            // (Once a passing train has gone by, the way is clear.)
            if (car.body.position.x - body.position.x).abs() < LENGTH / 2.0 - 3.0 {
                farthest = farthest.max(-car.body.position.z);
            }
        }
        (farthest, car.body.velocity.dot(forward))
    }

    #[test]
    fn a_car_driven_into_the_train_stops_at_it() {
        // Standing and passing, at a walk and fast: never through it, nor into it more
        // than a little.
        for (speed, train) in [(5.0, 0.0), (40.0, 0.0), (60.0, 0.0), (30.0, SPEED)] {
            let (farthest, after) = into_the_train(speed, train);
            assert!(
                farthest < -WIDTH / 2.0,
                "{speed} m/s, train {train}: its middle got to {farthest} m"
            );
            if train == 0.0 {
                assert!(after < 1.0, "{speed} m/s: still {after} m/s on");
            }
        }
    }

    #[test]
    fn the_trains_model_reads_and_fits_its_box() {
        let model = crate::body::Model::get(TrainLooks::built_in().model).unwrap();
        let hull = Train::hull();
        let mut lowest = f32::MAX;
        for (t, _) in model.pieces.iter().flat_map(|p| &p.triangles) {
            for &v in t {
                let d = (v - hull.center).abs() - hull.half;
                assert!(d.max_element() < 0.4, "{v} outside its box");
                lowest = lowest.min(v.y);
            }
        }
        // On the rails.
        assert!(lowest.abs() < 0.05, "{lowest}");
    }
}
