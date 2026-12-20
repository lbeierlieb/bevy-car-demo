//! The rocket's flight, the server's (see "Quick travel"): a pure function of the trip's
//! clock (s since the server started it), the same for every trip whatever the distance
//! (`TRIP`). The shell grows round the car, the rocket rears up about its tail and
//! launches straight up, flies a ballistic arc up through a cloud sea to its apex (`APEX`
//! over the land) and down over the travel point, its nose along the way it goes, opens
//! its parachute above the clouds (where it holds until the player's game has the map
//! round the point, `ToServer::TripReady`), sinks through them level, fires its retro
//! rockets, lands, opens its petals, and the car is set on the point by `Car::place`.
//!
//! The server runs it on its copy of the car (`net::shadow`) after each step's simulation
//! (`Trip::fly`), as the rescue's carry: the car's body is put on the path, its
//! velocities the path's. Every game shows it as any scripted car (between its states),
//! the shell drawn by the clock each state carries (`net::protocol::RocketState`).

/// The phases' lengths (s): the shell growing round the car, the rocket rearing up,
/// the launch straight up, the arc, the parachute catching the fall, the descent (the
/// retro rockets fire in its last `RETRO`), the petals opening, the shell falling away.
pub const GROW: f32 = 1.4;
pub const REAR: f32 = 0.6;
pub const LAUNCH: f32 = 1.0;
pub const ARC: f32 = 5.4;
pub const CATCH: f32 = 0.8;
pub const DESCENT: f32 = 4.4;
pub const RETRO: f32 = 1.2;
pub const OPEN: f32 = 0.8;
pub const AWAY: f32 = 0.6;
/// When each phase starts (s on the trip's clock), and the whole trip.
pub const REARING: f32 = GROW;
pub const LAUNCHED: f32 = REARING + REAR;
pub const ARCING: f32 = LAUNCHED + LAUNCH;
pub const CAUGHT: f32 = ARCING + ARC;
/// Where the clock holds until the player's game has the map round the point: hanging
/// under the parachute, still, above the cloud sea.
pub const HOLD: f32 = CAUGHT + CATCH;
pub const RETROS: f32 = HOLD + DESCENT - RETRO;
pub const LANDED: f32 = HOLD + DESCENT;
pub const OPENED: f32 = LANDED + OPEN;
pub const TRIP: f32 = OPENED + AWAY;
/// The engine burns out this long into the arc (s): it coasts up to the apex from there.
pub const BURNOUT: f32 = ARCING + 2.0;

/// The most the clock holds for the map (s): then it lands anyway, and the game holds
/// the car there as after any far move.
pub const MOST_HOLD: f32 = 60.0;
/// The cloud sea: its base this far over the ground at each end (lerped along the way,
/// m), this thick (m).
pub const CLOUD_BASE: f32 = 400.0;
pub const CLOUD_THICKNESS: f32 = 120.0;
/// The arc's apex: this far over the higher end's ground (m), and at least `CLEARANCE`
/// over the land and what stands on it between.
pub const APEX: f32 = 1500.0;

#[cfg(any(test, server))]
pub use script::{Pose, Trip};

/// The flight itself: the server's only.
#[cfg(any(test, server))]
mod script {
    use bevy::prelude::*;

    use super::*;
    use crate::car::{Car, heading};
    use crate::heli::yaw_of;
    use crate::maths;
    use crate::terrain::Terrain;
    use crate::travel::shell::Fit;

    /// How hard it speeds up off the ground (m/s²).
    const THRUST: f32 = 40.0;
    /// The arc: the share of it it goes across in (straight up off the ground at first,
    /// straight down over the point at the end): within these of its start and end (s).
    /// The apex comes when a fall from it would take as long against the climb as the drop
    /// against the rise (a ballistic arc's split).
    const ACROSS_FROM: f32 = 0.6;
    const ACROSS_TO: f32 = 0.8;
    /// Its apex at least this far over the land and what stands on it between (within
    /// `REACH` of the way, sampled every `SAMPLE`, m), and the clouds' top (m).
    const CLEARANCE: f32 = 300.0;
    const OVER_CLOUDS: f32 = 400.0;
    const REACH: f32 = 10.0;
    const SAMPLE: f32 = 20.0;
    /// It falls at this speed when the parachute opens (m/s), this far over the clouds' top
    /// at the point (m); sinking, it speeds up to its pace in `SINK_UP` (s).
    const FALL: f32 = 120.0;
    const CHUTE_ABOVE: f32 = 80.0;
    const SINK_UP: f32 = 0.4;

    /// A trip under way: where it goes, how, and how far on it is.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Trip {
        /// The car's centre of mass and its rotation at the start.
        from: Vec3,
        rotation: Quat,
        /// Where the car is set down (xz) facing `yaw`, and where its centre of mass is then.
        to: Vec2,
        yaw: f32,
        end: Vec3,
        /// The shell's tail on the ground in the chassis frame (it rears up about it).
        pivot: Vec3,
        /// The cloud sea's base at each end, and the arc's height (m).
        clouds: (f32, f32),
        height: f32,
        /// The way it faces as it flies (rad: towards the point, or as the car stood).
        course: f32,
        /// The clock (s) and how long it held for the map; whether the player's game has the
        /// map round the point.
        clock: f32,
        held: f32,
        ready: bool,
    }

    /// Where the car is and how it's turned at a moment of the trip.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Pose {
        pub position: Vec3,
        pub rotation: Quat,
    }

    impl Trip {
        /// A trip for `car` to `to` (xz), facing `yaw` there.
        pub fn new(car: &Car, terrain: &Terrain, to: Vec2, yaw: f32) -> Self {
            let setup = &car.setup;
            let lift = setup.build.chassis().cg_height + 0.15;
            let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
            let end = Vec3::new(to.x, ground(to) + lift, to.y);
            let from = car.body.position;
            let pivot = Fit::of(&setup.hull, setup.body_offset).pivot();
            let mut trip = Self {
                from,
                rotation: car.body.rotation,
                to,
                yaw,
                end,
                pivot,
                clouds: (0.0, 0.0),
                height: 0.0,
                course: heading(car.body.rotation),
                clock: 0.0,
                held: 0.0,
                ready: false,
            };
            let stand = trip.stand();
            if stand.xz().distance(to) > 1.0 {
                trip.course = yaw_of(to - stand.xz());
            }
            let start = from.y + setup.body_offset.y;
            trip.clouds = (start + CLOUD_BASE, end.y - lift + CLOUD_BASE);
            // Clear of the land and what stands on it between.
            let steps = (stand.xz().distance(to) / SAMPLE).ceil().max(1.0) as usize;
            let highest = (0..=steps)
                .map(|k| {
                    let p = stand.xz().lerp(to, k as f32 / steps as f32);
                    let tops = terrain.obstacles.near(p, REACH).map(|o| o.top);
                    tops.fold(terrain.sample(p.x, p.y).0, f32::max)
                })
                .fold(f32::NEG_INFINITY, f32::max);
            let top = trip.clouds.0.max(trip.clouds.1) + CLOUD_THICKNESS;
            let higher = (from.y + setup.body_offset.y).max(end.y - lift);
            trip.height = (higher + APEX)
                .max(top + OVER_CLOUDS)
                .max(highest + CLEARANCE);
            trip
        }

        /// The player's game has the map round the point: it may land.
        pub fn ready(&mut self) {
            self.ready = true;
        }

        /// The clock (s since the start).
        pub fn clock(&self) -> f32 {
            self.clock
        }

        /// Whether the clock holds for the map (hanging under the parachute).
        pub fn holding(&self) -> bool {
            self.clock >= HOLD && self.clock < HOLD + 1e-3 && !self.free()
        }

        /// Whether it may go on past `HOLD`.
        fn free(&self) -> bool {
            self.ready || self.held >= MOST_HOLD
        }

        /// How long until the car is set down (s), as far as the clock goes on.
        pub fn time_left(&self) -> f32 {
            TRIP - self.clock
        }

        /// Where the car is set down and the way it faces there.
        pub fn to(&self) -> (Vec2, f32) {
            (self.to, self.yaw)
        }

        /// Where the trip started (xz).
        pub fn from(&self) -> Vec2 {
            self.from.xz()
        }

        /// The cloud sea's base under the car (m) at `clock`.
        pub fn clouds(&self, clock: f32) -> f32 {
            let across = self.across(clock);
            self.clouds.0 + (self.clouds.1 - self.clouds.0) * across
        }

        /// The cloud sea's base under the car now.
        pub fn clouds_now(&self) -> f32 {
            self.clouds(self.clock)
        }

        /// How far across it is at `clock` (0 at the start, 1 over the point).
        fn across(&self, clock: f32) -> f32 {
            let u = clock - ARCING;
            smootherstep((u - ACROSS_FROM) / (ARC - ACROSS_FROM - ACROSS_TO))
        }

        /// Where the car stands with the rocket upright, before the launch.
        fn stand(&self) -> Vec3 {
            let upright = Quat::from_rotation_y(heading(self.rotation));
            let reared = upright * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            self.reared(reared)
        }

        /// The car's centre with the rocket turned `rotation` about its tail.
        fn reared(&self, rotation: Quat) -> Vec3 {
            let pivot = self.from + self.rotation * self.pivot;
            pivot + rotation * -self.pivot
        }

        /// Where the parachute opens: over the point, `CHUTE_ABOVE` over the clouds' top.
        fn chute(&self) -> Vec3 {
            self.end
                .with_y(self.clouds.1 + CLOUD_THICKNESS + CHUTE_ABOVE)
                .max(self.end + Vec3::Y * 20.0)
        }

        /// Where the arc starts: off the ground at the launch's end, going straight up.
        fn launched(&self) -> Vec3 {
            self.stand() + Vec3::Y * (THRUST * LAUNCH * LAUNCH / 2.0)
        }

        /// When in the arc it's at its apex (s into it).
        fn apex(&self) -> f32 {
            let rise = (self.height - self.launched().y).max(1.0);
            let drop = (self.height - self.chute().y).max(1.0);
            let (rise, drop) = (rise.sqrt(), drop.sqrt());
            ARC * rise / (rise + drop)
        }

        /// Where it hangs at `HOLD`: the fall caught (from `FALL` to rest over `CATCH`).
        fn hang(&self) -> Vec3 {
            self.chute() - Vec3::Y * (FALL * CATCH / 2.0)
        }

        /// The car's centre on the arc at `u` seconds into it: up to the apex from the
        /// launch's speed, down from it to the chute at `FALL`, across meanwhile (no level
        /// stretch: it turns over at the apex).
        fn arc(&self, u: f32) -> Vec3 {
            let launched = self.launched();
            let chute = self.chute();
            let xz = launched.xz().lerp(chute.xz(), self.across(ARCING + u));
            let apex = self.apex();
            let y = if u < apex {
                hermite(
                    launched.y,
                    THRUST * LAUNCH,
                    self.height,
                    0.0,
                    apex,
                    u / apex,
                )
            } else {
                let dive = ARC - apex;
                let s = (u - apex) / dive;
                hermite(self.height, 0.0, chute.y, -FALL, dive, s)
            };
            Vec3::new(xz.x, y, xz.y)
        }

        /// The car's height sinking from where it hangs to the ground, `s` seconds after
        /// `HOLD`: speeding up over `SINK_UP` to a steady pace, the retro rockets braking it to
        /// rest in the last `RETRO`.
        fn sink(&self, s: f32) -> f32 {
            let (from, to) = (self.hang().y, self.end.y);
            // The pace that covers the drop: half of each end's time at it.
            let pace = (from - to) / (DESCENT - SINK_UP / 2.0 - RETRO / 2.0);
            let s = s.clamp(0.0, DESCENT);
            let fallen = if s < SINK_UP {
                pace * s * s / (2.0 * SINK_UP)
            } else if s < DESCENT - RETRO {
                pace * (SINK_UP / 2.0 + (s - SINK_UP))
            } else {
                let left = DESCENT - s;
                (from - to) - pace * left * left / (2.0 * RETRO)
            };
            from - fallen
        }

        /// Where the car is and how it's turned at `clock`.
        pub fn at(&self, clock: f32) -> Pose {
            let course = Quat::from_rotation_y(self.course);
            let up = std::f32::consts::FRAC_PI_2;
            let (position, rotation) = if clock < REARING {
                (self.from, self.rotation)
            } else if clock < LAUNCHED {
                let u = smootherstep((clock - REARING) / REAR);
                let upright = Quat::from_rotation_y(heading(self.rotation));
                let rotation = self.rotation.slerp(upright, u) * Quat::from_rotation_x(up * u);
                (self.reared(rotation), rotation)
            } else if clock < ARCING {
                // Straight up, rolling to face its course.
                let s = clock - LAUNCHED;
                let upright = Quat::from_rotation_y(heading(self.rotation));
                let yaw = upright.slerp(course, smootherstep(s / LAUNCH));
                let position = self.stand() + Vec3::Y * (THRUST * s * s / 2.0);
                (position, yaw * Quat::from_rotation_x(up))
            } else if clock < CAUGHT {
                // Nose along the way it goes (up first, over at the apex, down at the end).
                let u = clock - ARCING;
                let position = self.arc(u);
                let (before, after) = (
                    self.arc((u - 0.005).max(0.0)),
                    self.arc((u + 0.005).min(ARC)),
                );
                let way = after - before;
                let forward = Vec2::new(-maths::sin(self.course), -maths::cos(self.course));
                let pitch = maths::atan2(way.y, way.xz().dot(forward).max(0.0) + 1e-4);
                (position, course * Quat::from_rotation_x(pitch))
            } else if clock < HOLD {
                // The parachute open: the fall caught, turned to hang level facing the
                // point's way.
                let s = (clock - CAUGHT) / CATCH;
                let chute = self.chute();
                let y = hermite(chute.y, -FALL, self.hang().y, 0.0, CATCH, s);
                let falling = course * Quat::from_rotation_x(-up);
                let level = Quat::from_rotation_y(self.yaw);
                (chute.with_y(y), falling.slerp(level, smootherstep(s)))
            } else {
                let y = self.sink(clock - HOLD);
                (self.end.with_y(y), Quat::from_rotation_y(self.yaw))
            };
            Pose {
                position,
                rotation: rotation.normalize(),
            }
        }

        /// Flies the trip on by a step of `dt` (s; the clock by `dt` times `pace`, 1 but in
        /// shots), the car on its path; at the end the car is set on the point (`Car::place`:
        /// in neutral with the parking brake on, the engine as it was). Whether it's over.
        pub fn fly(&mut self, car: &mut Car, terrain: &Terrain, dt: f32, pace: f32) -> bool {
            car.drivetrain.neutral();
            car.parking_brake = true;
            let was = self.clock;
            let mut clock = self.clock + dt * pace;
            if was < HOLD + 1e-3 && clock > HOLD && !self.free() {
                // (Held: waiting for the map round the point.)
                if was >= HOLD {
                    self.held += dt;
                }
                clock = HOLD;
            }
            self.clock = clock;
            if clock >= TRIP {
                car.place(terrain, self.to, self.yaw);
                return true;
            }
            let (now, before) = (self.at(clock), self.at(was));
            let body = &mut car.body;
            body.position = now.position;
            body.rotation = now.rotation;
            body.velocity = (now.position - before.position) / dt;
            body.angular_velocity =
                (now.rotation * before.rotation.inverse()).to_scaled_axis() / dt;
            false
        }
    }

    fn smootherstep(x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        x * x * x * (x * (6.0 * x - 15.0) + 10.0)
    }

    /// A cubic from `a` going at `va` to `b` going at `vb` over `h` seconds, at `u` (0..1)
    /// of the way.
    fn hermite(a: f32, va: f32, b: f32, vb: f32, h: f32, u: f32) -> f32 {
        let u = u.clamp(0.0, 1.0);
        let (u2, u3) = (u * u, u * u * u);
        a * (2.0 * u3 - 3.0 * u2 + 1.0)
            + va * h * (u3 - 2.0 * u2 + u)
            + b * (3.0 * u2 - 2.0 * u3)
            + vb * h * (u3 - u2)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::car::{CarSetup, DriverInput};

        /// Flies `car` to `to` facing `yaw` as the server does (the game ready at once):
        /// how long it took, the car's centre at each step, and the car at the end.
        fn fly(mut car: Car, terrain: &Terrain, to: Vec2, yaw: f32) -> (f32, Vec<Vec3>, Car) {
            let dt = crate::sim::STEP;
            let mut trip = Trip::new(&car, terrain, to, yaw);
            trip.ready();
            let (mut t, mut path) = (0.0, Vec::new());
            loop {
                let away = DriverInput {
                    away: true,
                    ..default()
                };
                car.drive(&away, dt);
                crate::sim::step_car(&mut car, terrain, dt);
                t += dt;
                let over = trip.fly(&mut car, terrain, dt, 1.0);
                path.push(car.body.position);
                if over {
                    return (t, path, car);
                }
                assert!(t < 2.0 * TRIP, "never landed");
            }
        }

        /// From any of the repo's travel points to any other (and a few metres on), the trip
        /// takes `TRIP`, its path never jumps, and between the launch and the landing it
        /// stays clear of the land and of what stands on it; it ends on the point facing its
        /// way.
        #[test]
        fn every_trip_takes_the_same_time_and_clears_the_land() {
            let terrain = Terrain::baked();
            let points = crate::travel::parse(crate::travel::LIST).unwrap();
            let dt = crate::sim::STEP;
            let mut trips = 0;
            // (Every point once as a start, to the next and the one farthest from it, and a
            // few metres on from it.)
            for (i, start) in points.iter().enumerate() {
                let farthest = (points.iter())
                    .max_by(|a, b| a.at.distance(start.at).total_cmp(&b.at.distance(start.at)))
                    .unwrap();
                let next = &points[(i + 1) % points.len()];
                let near = crate::travel::TravelPoint {
                    at: start.at + Vec2::new(6.0, 0.0),
                    ..start.clone()
                };
                for to in [farthest, next, &near] {
                    let car = Car::spawn_at(
                        CarSetup::default(),
                        &terrain,
                        start.at.x,
                        start.at.y,
                        start.yaw(),
                    );
                    let (t, path, car) = fly(car, &terrain, to.at, to.yaw());
                    trips += 1;
                    assert!(
                        (t - TRIP).abs() < 1.5 * dt,
                        "{} to {}: {t} s",
                        start.name,
                        to.name
                    );
                    // (Across at most twice its mean speed, up and down within the apex's
                    // height a second.)
                    let across = ARC - ACROSS_FROM - ACROSS_TO;
                    let fastest = to.at.distance(start.at) / across * 2.0 + APEX;
                    for (k, pair) in path.windows(2).enumerate() {
                        let speed = pair[0].distance(pair[1]) / dt;
                        assert!(
                            speed < fastest,
                            "{} to {}: {speed} m/s at {:.2} s",
                            start.name,
                            to.name,
                            k as f32 * dt
                        );
                    }
                    for (k, p) in path.iter().enumerate() {
                        let clock = (k + 1) as f32 * dt;
                        if !(ARCING..LANDED).contains(&clock) {
                            continue;
                        }
                        // (Coming down on the retro rockets it's low, but never into it.)
                        let margin = if clock < RETROS - 0.3 { 3.0 } else { 0.0 };
                        let ground = terrain.ground(p.x, p.z, f32::INFINITY).height;
                        // (Straight down over the point from the hold: what stands near it is
                        // clear of the point, as the list's test checks.)
                        let near = (clock < HOLD).then(|| terrain.obstacles.near(p.xz(), 3.0));
                        let tops = near.into_iter().flatten().map(|o| o.top);
                        let under = tops.fold(ground, f32::max);
                        assert!(
                            p.y > under + margin,
                            "{} to {}: {:.1} m over the land at {clock:.2} s ({p})",
                            start.name,
                            to.name,
                            p.y - under
                        );
                    }
                    assert!(car.body.position.xz().distance(to.at) < 0.05);
                    let off = (heading(car.body.rotation) - to.yaw() + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI;
                    assert!(
                        off.abs() < 0.01,
                        "{} to {}: {off} rad off",
                        start.name,
                        to.name
                    );
                    assert!(car.parking_brake && car.drivetrain.gear == 0);
                }
            }
            assert!(trips > 60, "{trips} trips");
        }

        /// Without the game's word that the map round the point is here, it hangs under the
        /// parachute (still, over the clouds' top) until the word comes, at most `MOST_HOLD`;
        /// then it lands as it would have.
        #[test]
        fn a_trip_holds_under_the_parachute_until_the_map_is_there() {
            let terrain = Terrain::flat();
            let dt = crate::sim::STEP;
            let start =
                |terrain: &Terrain| Car::spawn_at(CarSetup::default(), terrain, 0.0, 0.0, 0.0);
            let to = Vec2::new(3000.0, -500.0);
            let run = |ready_at: Option<f32>| {
                let mut car = start(&terrain);
                let mut trip = Trip::new(&car, &terrain, to, 1.0);
                let (mut t, mut held_at, mut still) = (0.0, None, true);
                while !trip.fly(&mut car, &terrain, dt, 1.0) {
                    t += dt;
                    if ready_at.is_some_and(|at| t >= at) {
                        trip.ready();
                    }
                    if trip.holding() {
                        let at = *held_at.get_or_insert(car.body.position);
                        still &= car.body.position.distance(at) < 1e-3;
                        assert!(car.body.position.y > trip.clouds_now() + CLOUD_THICKNESS);
                    }
                    assert!(t < 200.0);
                }
                (t + dt, held_at.is_some(), still)
            };
            let (t, held, still) = run(Some(40.0));
            assert!(held && still);
            assert!((t - (40.0 + TRIP - HOLD)).abs() < 2.0 * dt, "{t} s");
            let (t, ..) = run(None);
            assert!(
                (t - (HOLD + MOST_HOLD + TRIP - HOLD)).abs() < 3.0 * dt,
                "{t} s"
            );
            let (t, held, _) = run(Some(1.0));
            assert!(!held && (t - TRIP).abs() < 2.0 * dt, "{t} s");
        }

        /// The car's engine is as it was when it's set down, and so is the rest of what
        /// `Car::place` keeps: as the rescue's.
        #[test]
        fn a_trip_leaves_the_engine_as_it_was() {
            let terrain = Terrain::flat();
            let flown = |change: fn(&mut Car)| {
                let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.0);
                change(&mut car);
                fly(car, &terrain, Vec2::new(800.0, 0.0), 0.5).2.drivetrain
            };
            let running = flown(|_| {});
            assert!(running.running && running.rpm > 500.0, "{}", running.rpm);
            let stalled = flown(|car| car.drivetrain.running = false);
            assert!(!stalled.running && !stalled.switched_off());
            let off = flown(|car| car.drivetrain.switch_off());
            assert!(!off.running && off.switched_off());
        }

        /// The path goes as the phases say: still while the shell grows, nose up from the
        /// launch, `APEX` up at the apex (level there, far over the clouds' top, which is
        /// `CLOUD_BASE` and more over the ground), level under the parachute over the clouds.
        #[test]
        fn the_rocket_rears_up_flies_high_over_the_clouds_and_hangs_level() {
            let terrain = Terrain::flat();
            let car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.0);
            let trip = Trip::new(&car, &terrain, Vec2::new(2000.0, 0.0), 0.0);
            let ground = terrain.sample(0.0, 0.0).0;
            let nose = |pose: Pose| pose.rotation * Vec3::NEG_Z;
            assert_eq!(trip.at(REARING - 0.01).position, car.body.position);
            assert!(nose(trip.at(LAUNCHED)).y > 0.999);
            assert!(nose(trip.at(ARCING + 0.1)).y > 0.99);
            assert!(trip.clouds(ARCING) - ground >= CLOUD_BASE - 1.0);
            let top = trip.at(ARCING + trip.apex());
            assert!(top.position.y - ground > APEX, "{}", top.position);
            assert!(top.position.y > trip.clouds(ARCING) + CLOUD_THICKNESS + 400.0);
            assert!(nose(top).y.abs() < 0.05, "{}", nose(top));
            let highest = (0..=200)
                .map(|k| trip.at(ARCING + ARC * k as f32 / 200.0).position.y)
                .fold(f32::MIN, f32::max);
            assert!(
                highest - top.position.y < 1.0,
                "{highest} over {}",
                top.position
            );
            assert!(nose(trip.at(CAUGHT - 0.05)).y < -0.95);
            let hanging = trip.at(HOLD);
            assert!((hanging.rotation * Vec3::Y).y > 0.999);
            assert!(hanging.position.y > trip.clouds(HOLD) + CLOUD_THICKNESS);
            assert!(trip.at(LANDED).position.distance(trip.end) < 1e-3);
        }

        /// From the launch to the parachute the nose points along the way it goes (no level
        /// cruise, no sideways drift), short trips and long, uphill and down: what everyone
        /// sees between the states the server sends.
        #[test]
        fn the_rocket_points_where_it_flies() {
            let terrain = Terrain::flat();
            let car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.3);
            for to in [
                Vec2::new(6.0, 0.0),
                Vec2::new(900.0, 400.0),
                Vec2::new(-5000.0, 3000.0),
            ] {
                let trip = Trip::new(&car, &terrain, to, 1.0);
                let h = 0.002;
                let mut clock = LAUNCHED + 0.1;
                while clock < CAUGHT - 0.01 {
                    let way = trip.at(clock + h).position - trip.at(clock - h).position;
                    let nose = trip.at(clock).rotation * Vec3::NEG_Z;
                    if way.length() / (2.0 * h) > 5.0 {
                        let along = nose.dot(way.normalize());
                        assert!(along > 0.99, "to {to} at {clock:.2} s: {along}");
                    }
                    clock += 0.01;
                }
            }
        }
    }
}
