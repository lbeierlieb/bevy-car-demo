//! A drag race's AI opponent (server only; tests drive it as the server does). Not the
//! racing AI's brain: there's no line to find, only a launch, the gears and a lane.
//!
//! Staged, it holds the car on the handbrake with the clutch down, first gear in and the
//! revs at its launch speed. It lets go so as to leave the start beam its reaction time
//! after the green (a sportsman tree is left on the last amber: the car takes a few
//! tenths to get out of the beam, which it finds out by a practice launch of a copy of
//! the car while it waits, a step of it per step: `Practice`), feeds the clutch in holding the revs,
//! shifts up near the limiter (clutch down, throttle shut, as a driver does), keeps to
//! its lane's middle, and brakes to a stop past the finish. How good it is at each of
//! those is its difficulty's (`LEVELS`).

use crate::maths;
use std::sync::Arc;

use bevy::prelude::*;

use super::drag::{QUARTER, ROLLOUT, Strip};
use crate::car::{Car, DriverInput};
use crate::sim::STEP;
use crate::terrain::Terrain;

/// What a difficulty is made of.
struct Level {
    /// Its reaction on the slip is between these (s, by a hash of the round).
    reaction: (f32, f32),
    /// One run in this many it leaves too soon: a red light (0: never).
    red_light_in: u64,
    /// The revs it launches at: this share of the way from idle to the redline.
    launch: f32,
    /// How fast it lets the clutch up at the most (the share of its torque it passes,
    /// per s).
    feed: f32,
    /// It shifts up this far below the redline (rpm), taking this long (s).
    shift_below: f32,
    shift_time: f32,
    /// The most throttle it gives in first gear.
    first_gear: f32,
}

/// Easy, medium, hard (`race::DIFFICULTIES`).
const LEVELS: [Level; 3] = [
    Level {
        reaction: (0.45, 0.75),
        red_light_in: 0,
        launch: 0.3,
        feed: 1.0,
        shift_below: 900.0,
        shift_time: 0.5,
        first_gear: 0.75,
    },
    Level {
        reaction: (0.2, 0.4),
        red_light_in: 0,
        launch: 0.45,
        feed: 2.0,
        shift_below: 450.0,
        shift_time: 0.32,
        first_gear: 1.0,
    },
    Level {
        reaction: (0.05, 0.17),
        red_light_in: 20,
        launch: 0.55,
        feed: 3.0,
        shift_below: 150.0,
        shift_time: 0.2,
        first_gear: 1.0,
    },
];
/// A red light is this much too soon (s, by the hash).
const RED_LIGHT: (f32, f32) = (0.02, 0.1);
/// Launching, the clutch passes none of its torque with the revs this far under the
/// launch revs, and all of it `CLUTCH_SPAN` higher (rpm): the more revs, the more clutch,
/// so they hold near the launch revs while it slips. It's locked once the gearbox, at
/// the speed the car goes, is within `LOCKED` of the engine (rpm).
const CLUTCH_UNDER: f32 = 500.0;
const CLUTCH_SPAN: f32 = 1500.0;
const LOCKED: f32 = 80.0;
/// The driven wheels turning this much faster than the car goes (m/s) are spinning: the
/// clutch comes back down.
const SPIN: f32 = 1.5;
/// The clutch's foot moves no faster than this, up and down (share of its torque per s).
const CLUTCH_UP: f32 = 4.0;
const CLUTCH_DOWN: f32 = 8.0;
/// The practice launch: the copy waits this long with the revs up (s), and is given up
/// after this long (s).
const PRACTICE_WAIT: f64 = 0.75;
const PRACTICE_MOST: f64 = 3.0;
/// Shift presses this far apart at the least (s), as a hand moves.
const SHIFT_AGAIN: f32 = 0.3;
/// Steering: back to the lane's middle (rad per metre off, eased by speed), and against
/// turning.
const CROSS_TRACK: f32 = 0.6;
const CROSS_TRACK_SPEED: f32 = 4.0;
const YAW_DAMPING: f32 = 0.15;
/// Past the finish line by this (m) it shuts off and brakes this hard.
const PAST_FINISH: f32 = 3.0;
const BRAKE: f32 = 0.7;
/// Its engine off on the strip: below this (m/s) it goes from first again.
const AGAIN_SPEED: f32 = 3.0;

/// What it's doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Staged,
    /// Letting the clutch up: how long it has been (s), and the share of its torque it
    /// passes.
    Launch(f32, f32),
    Run,
    /// Changing up: how long into it (s), and whether the lever has moved.
    Shift(f32, bool),
    Stop,
    /// Its engine went off on the strip (a crash): started again, then away from first.
    Again,
}

/// A drag race's AI driver.
pub struct Driver {
    strip: Arc<Strip>,
    lane: usize,
    /// When the tree turns green (s, the server's clock), and the reaction it's after
    /// (s; negative: it'll leave too soon).
    green: f64,
    reaction: f32,
    level: u8,
    phase: Phase,
    since_shift: f32,
    /// How long its engine has been off (s), if it can be started.
    off: f32,
    /// How long the car takes from letting go to leaving the start beam (s), once the
    /// practice launch found out; and that launch while it's under way.
    rollout: Option<f32>,
    practice: Option<Box<Practice>>,
}

/// A practice launch: a copy of the car as it stands staged, driven by a driver like its
/// own that lets go `PRACTICE_WAIT` in, timed out of the beam.
struct Practice {
    car: Car,
    driver: Driver,
    time: f64,
}

impl Driver {
    /// The driver of the car in `lane` of `strip`, the tree green at `green` (s, the
    /// server's clock), at difficulty `level` (an index into `race::DIFFICULTIES`);
    /// `seed`: any number telling rounds apart.
    pub fn new(strip: Arc<Strip>, lane: usize, green: f64, level: u8, seed: u64) -> Self {
        let level = level.min(LEVELS.len() as u8 - 1);
        let hash = |salt: u64| {
            let h = (seed ^ salt).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            (h >> 40) as f32 / (1u64 << 24) as f32
        };
        let made = &LEVELS[usize::from(level)];
        let (least, most) = made.reaction;
        let mut reaction = least + (most - least) * hash(0x51);
        if made.red_light_in > 0 && (hash(0xa7) * made.red_light_in as f32) < 1.0 {
            reaction = -(RED_LIGHT.0 + (RED_LIGHT.1 - RED_LIGHT.0) * hash(0x3d));
        }
        Self {
            strip,
            lane,
            green,
            reaction,
            level,
            phase: Phase::Staged,
            since_shift: SHIFT_AGAIN,
            off: 0.0,
            rollout: None,
            practice: None,
        }
    }

    /// The reaction it's after (s).
    pub fn reaction(&self) -> f32 {
        self.reaction
    }

    /// How long `car` takes from letting go to leaving the start beam (s): as the
    /// practice launch found, else a guess (`ROLLOUT` at what its driven tires can push
    /// with, and the time the clutch takes to bite).
    fn rollout(&self, car: &Car) -> f32 {
        self.rollout.unwrap_or_else(|| {
            let grip = super::ai::Grip::of(&car.setup);
            ROLLOUT_LAG + (2.0 * ROLLOUT / (grip.accel * ROLLOUT_GRIP)).sqrt()
        })
    }

    /// A step of the practice launch (`terrain`: the map), begun once `car` has settled
    /// on the line.
    fn practise(&mut self, car: &Car, terrain: &Terrain) {
        if self.rollout.is_some() || self.phase != Phase::Staged || car.hold > 0.0 {
            self.practice = None;
            return;
        }
        let practice = self.practice.get_or_insert_with(|| {
            let mut driver =
                Driver::new(self.strip.clone(), self.lane, PRACTICE_WAIT, self.level, 0);
            (driver.reaction, driver.rollout) = (0.0, Some(0.0));
            Box::new(Practice {
                car: car.clone(),
                driver,
                time: 0.0,
            })
        });
        practice.time += f64::from(STEP);
        let input = practice.driver.pedals(&practice.car, practice.time);
        practice.car.drive(&input, STEP);
        crate::sim::step_car(&mut practice.car, terrain, STEP);
        if self.strip.front(&practice.car) >= 0.0 {
            self.rollout = Some((practice.time - PRACTICE_WAIT) as f32);
            self.practice = None;
        } else if practice.time > PRACTICE_MOST {
            // (It didn't get going: the guess will do.)
            self.rollout = Some(self.rollout(car));
            self.practice = None;
        }
    }

    /// The input for `car`'s next step, which ends at `now` (s, the server's clock); on
    /// `terrain` (the map, for its practice launch; without, it guesses).
    pub fn drive(&mut self, car: &Car, now: f64, terrain: Option<&Terrain>) -> DriverInput {
        if let Some(terrain) = terrain {
            self.practise(car, terrain);
        }
        self.pedals(car, now)
    }

    fn pedals(&mut self, car: &Car, now: f64) -> DriverInput {
        let level = &LEVELS[usize::from(self.level)];
        let engine = &car.setup.engine;
        let automatic = engine.automatic.is_some();
        let mut input = DriverInput {
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(car)
        };
        self.since_shift += STEP;
        // (Off by a crash, say: started again before anything else.)
        let starting = super::ai::can_start(car);
        self.off = if starting { self.off + STEP } else { 0.0 };
        if starting {
            input = super::ai::start(input, car, self.off, &mut self.since_shift);
        }
        let speed = car.forward_speed();
        let rpm = car.drivetrain.rpm;
        let gear = car.drivetrain.selected_gear();
        let (idle, redline) = (engine.idle_rpm(), engine.redline_rpm());
        let launch = idle + (redline - idle) * level.launch;

        // The lane: back to its middle, facing down the strip.
        let position = car.body.position.xz();
        let forward = (car.body.rotation * Vec3::NEG_Z)
            .xz()
            .normalize_or(Vec2::NEG_Y);
        let left = Vec2::new(forward.y, -forward.x);
        let (along, right) = self.strip.along(position);
        let (_, way) = self.strip.point(along);
        let off = right - self.strip.lane_offset(self.lane);
        let facing = maths::atan2(way.dot(left), way.dot(forward));
        let back = maths::atan(CROSS_TRACK * off / (speed.max(0.0) + CROSS_TRACK_SPEED));
        let wheel = facing + back - YAW_DAMPING * car.body.angular_velocity.y;
        input.steer = (wheel / car.setup.max_steer).clamp(-1.0, 1.0);

        let front = self.strip.front(car);
        if front > QUARTER + PAST_FINISH {
            self.phase = Phase::Stop;
        }
        let leaves = self.green + f64::from(self.reaction - self.rollout(car));
        if self.phase == Phase::Staged && now >= leaves && car.hold <= 0.0 {
            self.phase = if automatic {
                Phase::Run
            } else {
                Phase::Launch(0.0, 0.0)
            };
        }
        if starting && !matches!(self.phase, Phase::Staged | Phase::Stop) {
            self.phase = Phase::Again;
        }
        match self.phase {
            Phase::Staged => {
                // In gear (an automatic in D, a dual-clutch one in S), held; a manual's clutch down and the revs up.
                if gear <= 0 && !starting && car.hold <= 0.0 && self.since_shift >= SHIFT_AGAIN {
                    input = input.shifting(car.drivetrain.presses_to_race(engine));
                    self.since_shift = 0.0;
                }
                if automatic {
                    input.brake = 1.0;
                } else {
                    input.clutch = Some(1.0);
                    input.handbrake = Some(1.0);
                    input.throttle = ((launch - rpm) / 1000.0 + 0.15).clamp(0.0, 1.0);
                }
            }
            Phase::Launch(time, share) => {
                // The clutch passes more the higher the revs (and no more than its foot
                // has come up by now), none while the wheels spin: the revs hold while it
                // slips. Locked, it's let go.
                let time = time + STEP;
                let spinning = car.shaft_speed() - speed > SPIN;
                let wanted = if spinning {
                    0.0
                } else {
                    ((rpm - (launch - CLUTCH_UNDER)) / CLUTCH_SPAN)
                        .clamp(0.0, 1.0)
                        .min(level.feed * time)
                };
                let share = share + (wanted - share).clamp(-CLUTCH_DOWN * STEP, CLUTCH_UP * STEP);
                // (Its own foot minds the wheelspin: the car's traction control shut the
                // throttle and the revs fell away, 0.3 s lost to 60 ft.)
                input.traction_control = false;
                input.clutch = Some(travel_for(share));
                input.throttle = level.first_gear;
                // (By the road's speed, not the wheels': spinning, they'd seem to have
                // caught up, and the revs would fall with them once they grip.)
                let shares = engine.drive.shares();
                let wheels: f32 = (car.corners.iter().zip(shares))
                    .map(|(corner, share)| share / car.setup.axle(corner.front).tire.radius)
                    .sum();
                let locked = engine.rpm_in(gear, wheels * speed) > rpm - LOCKED;
                self.phase = if locked {
                    Phase::Run
                } else {
                    Phase::Launch(time, share)
                };
            }
            Phase::Run => {
                input.clutch = (!automatic).then_some(0.0);
                input.throttle = if gear <= 1 { level.first_gear } else { 1.0 };
                let top = gear >= engine.top_gear();
                if !automatic && !top && rpm >= redline - level.shift_below {
                    self.phase = Phase::Shift(0.0, false);
                }
            }
            Phase::Shift(time, moved) => {
                // Clutch down and off the gas, the lever halfway through, then back on.
                input.clutch = Some(1.0);
                let time = time + STEP;
                let moves = !moved && time >= level.shift_time / 2.0;
                if moves {
                    input = input.shifting(1);
                }
                self.phase = if time >= level.shift_time {
                    Phase::Run
                } else {
                    Phase::Shift(time, moved || moves)
                };
            }
            Phase::Stop => {
                input.clutch = (!automatic).then_some(1.0);
                input.brake = if speed > 0.5 { BRAKE } else { 1.0 };
            }
            Phase::Again => {
                input.clutch = (!automatic).then_some(1.0);
                input.brake = if speed.abs() > AGAIN_SPEED {
                    BRAKE
                } else {
                    0.0
                };
                let ready = if automatic { gear > 0 } else { gear == 1 };
                if starting || speed.abs() > AGAIN_SPEED {
                    // (Slow first: a manual goes from first.)
                } else if !ready {
                    if self.since_shift >= SHIFT_AGAIN {
                        input = input.shifting(car.drivetrain.presses_to_race(engine));
                        self.since_shift = 0.0;
                    }
                } else if automatic {
                    self.phase = Phase::Run;
                } else {
                    input.throttle = ((launch - rpm) / 1000.0 + 0.15).clamp(0.0, 1.0);
                    if rpm > launch - CLUTCH_UNDER / 2.0 {
                        self.phase = Phase::Launch(0.0, 0.0);
                    }
                }
            }
        }
        input
    }
}

/// The clutch pedal's travel at which it passes `share` of its torque.
fn travel_for(share: f32) -> f32 {
    let (mut up, mut down) = (0.0, 1.0);
    for _ in 0..12 {
        let middle = (up + down) / 2.0;
        if crate::physics::drivetrain::clutch_engagement(middle) > share {
            up = middle;
        } else {
            down = middle;
        }
    }
    down
}

/// `Driver::rollout`: what the clutch takes to bite (s), and the share of the grip it
/// gets going with in the first 30 cm.
const ROLLOUT_LAG: f32 = 0.1;
const ROLLOUT_GRIP: f32 = 0.6;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::events::drag::{Clock, Slip, tests::strip};

    /// A car of `setup` driven down the repo's strip by the AI at `level` as the server
    /// has it: staged in `lane`, settled, the green `green` s after it's put there. Its
    /// slip, the farthest it was from its lane's middle (m), and how far past the finish
    /// it stopped (m).
    pub(crate) fn run(setup: CarSetup, level: u8, seed: u64) -> (Slip, f32, f32, f32) {
        run_with(setup, level, seed, |_, _| {})
    }

    /// `run`, `each` step done to the car first (how far its front is down the strip, m).
    fn run_with(
        setup: CarSetup,
        level: u8,
        seed: u64,
        mut each: impl FnMut(f32, &mut Car),
    ) -> (Slip, f32, f32, f32) {
        let terrain = Terrain::baked();
        let strip = Arc::new(strip());
        let (at, yaw) = strip.stage(1, setup.front_z);
        let mut car = Car::spawn_at(setup, &terrain, at.x, at.y, yaw);
        car.drivetrain.neutral();
        car.parking_brake = true;
        car.hold = crate::events::drag::SETTLE as f32;
        let green = 5.0;
        let mut driver = Driver::new(strip.clone(), 1, green, level, seed);
        let mut clock = Clock::new(green);
        let (mut time, mut strayed) = (0.0f64, 0.0f32);
        loop {
            time += f64::from(STEP);
            each(strip.front(&car), &mut car);
            let input = driver.drive(&car, time, Some(&terrain));
            car.drive(&input, STEP);
            crate::sim::step_car(&mut car, &terrain, STEP);
            clock.step(strip.front(&car), car.forward_speed(), time);
            let (along, right) = strip.along(car.body.position.xz());
            strayed = strayed.max((right - strip.lane_offset(1)).abs());
            assert!(
                time < 90.0,
                "not down the strip: {along:.0} m, {:?}",
                clock.slip
            );
            if clock.slip.elapsed().is_some() && car.forward_speed() < 0.3 {
                return (clock.slip, strayed, along - QUARTER, driver.reaction());
            }
        }
    }

    /// The start car at each difficulty: a credible quarter mile, the harder the quicker
    /// and the sooner off the line, in its lane, stopped well inside the shutdown zone;
    /// its reaction on the slip near the one it was after, never a red light it didn't
    /// mean.
    #[test]
    fn the_ai_runs_the_quarter_mile_in_its_lane() {
        let setup = CarSetup::start_car(&crate::catalogue::builtin());
        let mut times = Vec::new();
        for level in 0..3u8 {
            // (Seeds whose hard run isn't one of its red lights.)
            let seed = (1..)
                .find(|&seed| Driver::new(Arc::new(strip()), 1, 5.0, level, seed).reaction() > 0.0);
            let (slip, strayed, stopped, wanted) = run(setup.clone(), level, seed.unwrap());
            let reaction = slip.reaction.unwrap();
            let elapsed = slip.elapsed().unwrap();
            println!(
                "{}: reaction {reaction:.3} s (after {wanted:.3}), 60 ft {:.3}, 1/8 {:.3} at \
                 {:.0} km/h, 1/4 {elapsed:.3} at {:.0} km/h; {strayed:.2} m off its lane, \
                 stopped {stopped:.0} m past the line",
                crate::events::race::DIFFICULTIES[usize::from(level)],
                slip.marks[0].unwrap(),
                slip.marks[2].unwrap(),
                slip.speeds[0].unwrap() * 3.6,
                slip.speeds[1].unwrap() * 3.6,
            );
            assert!((reaction - wanted).abs() < 0.08, "{reaction} for {wanted}");
            assert!(reaction > 0.0, "a red light it didn't mean");
            assert!(strayed < 0.5, "{strayed} m off its lane");
            assert!(stopped < 250.0, "stopped {stopped} m past the line");
            assert!((14.0..24.0).contains(&elapsed), "{elapsed}");
            times.push(reaction + elapsed);
        }
        assert!(times[0] > times[1] && times[1] > times[2], "{times:?}");
    }

    /// A crash on the strip stops it with its engine off: started again, it goes on down it.
    #[test]
    fn a_crash_on_the_strip_is_driven_on_from() {
        for trim in ["vireo.1-6", "harlow.5-0-auto", "shrike.3-6"] {
            let mut crashed = false;
            let (slip, ..) = run_with(CarSetup::named(trim), 1, 1, |front, car| {
                if front > 100.0 && !std::mem::replace(&mut crashed, true) {
                    car.struck(Vec3::Z * 20.0);
                    car.rolling(2.0);
                    car.drivetrain.rpm = 0.0;
                    assert!(!car.drivetrain.running && car.impact.cut, "{trim}");
                }
            });
            println!("{trim}: {:.1} s with a crash", slip.elapsed().unwrap());
            assert!(crashed);
        }
    }

    /// Hard leaves too soon now and then, and only hard.
    #[test]
    fn only_hard_red_lights_and_rarely() {
        let strip = Arc::new(strip());
        let red = |level: u8| {
            (0..400u64)
                .filter(|&seed| Driver::new(strip.clone(), 0, 5.0, level, seed).reaction() < 0.0)
                .count()
        };
        assert_eq!((red(0), red(1)), (0, 0));
        assert!((8..=40).contains(&red(2)), "{} of 400", red(2));
    }

    /// Every factory car (trim) at every difficulty.
    #[test]
    #[ignore]
    fn every_car_runs_the_quarter_mile() {
        let catalogue = crate::catalogue::builtin();
        for trim in &catalogue.trims {
            let Some(setup) = CarSetup::of_trim(&catalogue, &trim.id) else {
                continue;
            };
            for level in 0..3u8 {
                let (slip, strayed, stopped, wanted) = run(setup.clone(), level, 3);
                println!(
                    "{} {}: reaction {:.3} (after {wanted:.3}), 60 ft {:.3}, 1/4 {:.3} at {:.0} km/h, {strayed:.2} m off, stopped {stopped:.0} m past",
                    trim.name,
                    level,
                    slip.reaction.unwrap(),
                    slip.marks[0].unwrap(),
                    slip.elapsed().unwrap(),
                    slip.speeds[1].unwrap() * 3.6,
                );
            }
        }
    }
}
