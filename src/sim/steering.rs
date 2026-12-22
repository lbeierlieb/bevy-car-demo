//! What the front wheels do to the steering: the moment each one's forces make about its
//! steering axis, summed at the rack. This is what force feedback plays.
//!
//! Worked out from the linkage as it stands each substep, so it carries everything a real
//! rack feels:
//!
//! - the tire's lateral force behind the axis: pneumatic trail (gone towards the limit, also
//!   under drive and braking) and the caster's mechanical trail;
//! - the tire's longitudinal force at the patch's lateral offset from the axis (scrub
//!   radius): braking and rolling resistance, uneven between the sides over bumps;
//! - the driveshaft's torque on the hub (front- and all-wheel drive): with the kingpin
//!   inclination it acts as if the drive force pushed at the wheel centre, far outboard of
//!   the axis, and with the shaft inclined as the wheel moves up and down, it tugs the
//!   wheel over bumps under power and straightens it with the body's roll in a corner.
//!   Beside a transverse engine the shafts differ in length, so the short one tilts more
//!   as the nose lifts: torque steer;
//! - the load through the inclined, castered axis: centring when steered (the car is lifted)
//!   and a pull towards the more loaded side (a bump under one wheel);
//! - the drive force acting where the carcass has moved the patch sideways in a corner;
//! - the power steering's damping against the wheels turning (`RACK_DAMPING`).
//!
//! Equal forces on both sides cancel at the rack, as on a real car. With Ackermann the two
//! wheels turn by different amounts for the same rack travel (`wheel_steer`), so each
//! one's moment reaches the rack by its own ratio.

use crate::maths;
use bevy::prelude::*;

use crate::car::CarSetup;
use crate::chassis::GearboxKind;
use crate::physics::suspension::{AxleSetup, Corner};

/// Distance the front tires' contact points trail the steering axes at the chassis' own
/// caster (from caster, m), as the front linkage is built (`ArmGeometry::kingpin_z`):
/// whatever that caster, its axis meets the road this far ahead of the patch. Caster set
/// otherwise on plates turns the axis about its lower ball joint, so the trail changes
/// with it (`ArmGeometry::trail`); the rack takes the moments from the linkage as it
/// stands, never this figure. Past the peak slip angle the pneumatic trail is gone and the
/// mechanical one is all that keeps the wheel pulling towards where the front tires roll:
/// into countersteer in a slide.
pub const MECHANICAL_TRAIL: f32 = 0.03;
/// Sideways stiffness of a tire's carcass (N/m): how far a lateral force moves the patch
/// out of the wheel's plane, where the longitudinal force then acts.
const CARCASS_RATE: f32 = 180_000.0;
/// Where a transverse gearbox's differential sits: left of the car's middle (m), so the
/// left driveshaft is the short one.
const TRANSVERSE_DIFFERENTIAL: f32 = -0.12;
/// Full scale per newton on the front axle (m): see `full_scale`.
const FULL_SCALE_LEVER: f32 = 0.055;
/// The power steering's damping: full scale per rad/s the front wheels turn (s). The
/// tires' side force lags the steering (their relaxation) and pushes a swing on; the load
/// through a castered axis damps it only a little, so without this a front-drive car's
/// wheel let go on a straight swung on with the base's damper at its most.
const RACK_DAMPING: f32 = 0.15;

/// The moments about the front wheels' steering axes, summed at the rack, by what makes
/// them (N·m, positive turns the wheels left).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rack {
    /// The tires' lateral forces: pneumatic and mechanical trail.
    pub lateral: f32,
    /// The tires' longitudinal forces at the patches (braking, rolling resistance, bump
    /// impacts, the drive's reaction on the road), with the carcass' sideways deflection.
    pub longitudinal: f32,
    /// The loads through the inclined, castered axes.
    pub vertical: f32,
    /// The driveshafts' torque on the hubs.
    pub drive: f32,
    /// The power steering's damping, against the wheels turning.
    pub damping: f32,
}

impl Rack {
    pub fn total(&self) -> f32 {
        self.lateral + self.longitudinal + self.vertical + self.drive + self.damping
    }

    /// The moments of one front corner about its own steering axis, added, its chassis at
    /// `position` and `rotation`, the driveshafts' inner joints either side of
    /// `differential` (x in the chassis).
    pub fn add(
        &mut self,
        axle: &AxleSetup,
        corner: &Corner,
        differential: f32,
        position: Vec3,
        rotation: Quat,
    ) {
        let pose = &corner.pose;
        let to_local = rotation.inverse();
        let kingpin = (pose.upper_ball - pose.lower_ball).normalize();

        // The driveshaft's torque, from the inner joint (beside the differential, at the
        // hub's design height) to the hub, pointing outwards like the axle. A positive
        // drive torque rolls the wheel forward, a spin about -x.
        let g = &axle.geometry;
        let x = differential + corner.side * g.lower_pivot.x;
        let inner = Vec3::new(x, g.wheel_center.y, corner.axle_z);
        let shaft = (pose.wheel_center - inner).normalize() * corner.side;
        self.drive -= corner.drive_torque * shaft.dot(kingpin);

        let Some(contact) = corner.contact else {
            return;
        };
        let point = to_local * (contact.point - position);
        let normal = to_local * contact.normal;
        let forward = normal.cross(pose.upright * Vec3::X).normalize();
        let right = forward.cross(normal);
        let axis = kingpin;
        let arm = point - pose.lower_ball;
        let moment = |force: Vec3| arm.cross(force).dot(axis);
        // The tire's own aligning moment about the road's normal: the lateral force
        // behind the patch's centre by the pneumatic trail, and the longitudinal force
        // beside it where the carcass has carried the patch.
        let tire = &contact.tire;
        let about_normal = normal.dot(axis);
        self.lateral += moment(right * tire.fy) + axle.tire.trail(tire) * tire.fy * about_normal;
        self.longitudinal +=
            moment(forward * tire.fx) + tire.fx * tire.fy / CARCASS_RATE * about_normal;
        self.vertical += moment(normal * contact.load);
    }

    /// The front corners' moments in a car built as `setup`, `gearing` worked out for
    /// them this chassis step.
    pub fn of(
        setup: &CarSetup,
        gearing: &Gearing,
        corners: &[Corner],
        position: Vec3,
        rotation: Quat,
    ) -> Self {
        let mut rack = Self::default();
        let (mut rate, mut fronts) = (0.0, 0.0);
        for (corner, ratio) in corners.iter().zip(gearing.ratios) {
            if !corner.front {
                continue;
            }
            // By virtual work: the wheel's moment times how far it turns per the steering's
            // own angle (the rack's travel).
            let mut own = Self::default();
            own.add(
                &setup.front,
                corner,
                gearing.differential,
                position,
                rotation,
            );
            rack += own.scaled(ratio);
            rate += corner.steer_rate;
            fronts += 1.0;
        }
        // The rack's speed: the front wheels' mean sweep.
        let rate = rate / f32::max(fronts, 1.0);
        rack.damping = -RACK_DAMPING * gearing.full_scale * rate;
        rack
    }

    pub fn scaled(self, by: f32) -> Self {
        Self {
            lateral: self.lateral * by,
            longitudinal: self.longitudinal * by,
            vertical: self.vertical * by,
            drive: self.drive * by,
            damping: self.damping * by,
        }
    }
}

/// What `Rack::of` takes from the car and its steering, which stay as they are through a
/// chassis step's substeps (the front wheels are steered once a step): worked out once.
pub struct Gearing {
    /// Where the driveshafts' inner joints sit (see `Rack::add`).
    differential: f32,
    /// How far each front wheel turns per the steering's own angle (`steer_ratio`; the
    /// rears' are unused).
    ratios: [f32; 4],
    /// The rack's `full_scale`.
    full_scale: f32,
}

impl Gearing {
    /// A car built as `setup` with its `corners` steered as they are.
    pub fn of(setup: &CarSetup, corners: &[Corner; 4]) -> Self {
        let differential = match setup.build.gearbox().kind {
            GearboxKind::Transverse => TRANSVERSE_DIFFERENTIAL,
            GearboxKind::Inline | GearboxKind::Transaxle => 0.0,
        };
        let ratios = corners.each_ref().map(|corner| {
            if corner.front {
                steer_ratio(setup, steering_angle(setup, corner), corner.side)
            } else {
                0.0
            }
        });
        Self {
            differential,
            ratios,
            full_scale: full_scale(setup),
        }
    }
}

impl std::ops::AddAssign for Rack {
    fn add_assign(&mut self, other: Self) {
        self.lateral += other.lateral;
        self.longitudinal += other.longitudinal;
        self.vertical += other.vertical;
        self.drive += other.drive;
        self.damping += other.damping;
    }
}

/// A front wheel's steer (rad, positive left; the toe aside) on the side `side` (+1 right,
/// -1 left) of a car built as `setup`, for the steering's own angle `steer` (a bicycle's
/// front wheel's on the axle's middle, what `CarSetup::max_steer` is at full lock): the
/// share `ackermann` of the way from parallel (both at `steer`) to full Ackermann, where
/// each wheel's axis passes through the point on the rear axle's line that the bicycle
/// turns about. The inside wheel of the turn steers more, the outside one less; less than
/// nothing, the other way round.
pub fn wheel_steer(setup: &CarSetup, steer: f32, side: f32) -> f32 {
    let wheelbase = setup.rear_z - setup.front_z;
    ackermann(steer, side, setup.ackermann, wheelbase, setup.track[0])
}

/// `wheel_steer` for a wheelbase and front track (m).
pub fn ackermann(steer: f32, side: f32, share: f32, wheelbase: f32, track: f32) -> f32 {
    // The turn's centre is `wheelbase / tan(steer)` to the left of the rear axle's middle;
    // the wheel `side * track / 2` to the right of the front axle's.
    let tan = maths::tan(steer);
    let full = maths::atan2(wheelbase * tan, wheelbase + side * track / 2.0 * tan);
    steer + share * (full - steer)
}

/// The steering's own angle a front corner was steered for (rad, the inverse of
/// `wheel_steer`; it gives the same for either wheel).
fn steering_angle(setup: &CarSetup, corner: &Corner) -> f32 {
    // Newton's method from the wheel's own angle: `wheel_steer` is smooth and near 1:1.
    let mut steer = corner.steer;
    for _ in 0..3 {
        let off = wheel_steer(setup, steer, corner.side) - corner.steer;
        steer -= off / steer_ratio(setup, steer, corner.side);
    }
    steer
}

/// How far a front wheel turns per the steering's own angle at `steer` (rad/rad).
fn steer_ratio(setup: &CarSetup, steer: f32, side: f32) -> f32 {
    const H: f32 = 1e-3;
    (wheel_steer(setup, steer + H, side) - wheel_steer(setup, steer - H, side)) / (2.0 * H)
}

/// Steering torque that drives the wheel at full force with the strength at 1 (N·m): in
/// proportion to the weight on the front axle, like power steering sized for the car, so
/// a light car's wheel is as alive as a heavy one's. Near the limit the tires reach about
/// this much.
pub fn full_scale(setup: &CarSetup) -> f32 {
    let front = 2.0 * (setup.corner_mass(true) + setup.front.unsprung_mass) * 9.81;
    FULL_SCALE_LEVER * front
}

crate::snapshot::snapshot!(Rack {
    lateral,
    longitudinal,
    vertical,
    drive,
    damping
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::Car;
    use crate::physics::drivetrain::Drive;
    use crate::sim::{CHASSIS_HZ, step_car};
    use crate::terrain::Terrain;

    /// At full Ackermann both front wheels' axes meet the rear axle's line where the
    /// bicycle of the steering's own angle turns about; parallel, both steer that angle;
    /// in between the split is the share of full; reversed, the outside wheel steers more.
    /// A car steps with its wheels so steered.
    #[test]
    fn the_front_wheels_steer_by_the_ackermann() {
        let (wheelbase, track) = (2.7, 1.55);
        // Where a front wheel's axis meets the rear axle's line: how far left of the car's
        // middle (m). The wheel sits `side * track / 2` right of it, `wheelbase` ahead.
        let centre = |steer: f32, side: f32| -side * track / 2.0 + wheelbase / maths::tan(steer);
        for steer in [0.05f32, 0.3, 0.6, -0.4] {
            let at = |share: f32, side: f32| ackermann(steer, side, share, wheelbase, track);
            let bicycle = wheelbase / maths::tan(steer);
            for side in [-1.0, 1.0] {
                let full = centre(at(1.0, side), side);
                assert!(
                    (full - bicycle).abs() < 1e-3 * bicycle.abs(),
                    "{steer} {side}"
                );
                assert_eq!(at(0.0, side), steer);
            }
            // The inside wheel (the left turning left, positive) steers more.
            let (inside, outside) = if steer > 0.0 {
                (-1.0, 1.0)
            } else {
                (1.0, -1.0)
            };
            let split = |share: f32| at(share, inside).abs() - at(share, outside).abs();
            assert!(split(1.0) > 0.0, "{steer}");
            assert!((split(0.4) - 0.4 * split(1.0)).abs() < 1e-6, "{steer}");
            assert!(split(-0.5) < 0.0, "{steer}");
        }

        let terrain = Terrain::flat();
        let setup = CarSetup::default();
        assert!(setup.ackermann > 0.2, "{}", setup.ackermann);
        let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
        car.controls.steer = 0.5;
        step_car(&mut car, &terrain, 1.0 / CHASSIS_HZ as f32);
        let steer = 0.5 * car.setup.max_steer;
        let [left, right] = [0, 1].map(|i| car.corners[i].steer);
        assert_eq!(left, wheel_steer(&car.setup, steer, -1.0));
        assert_eq!(right, wheel_steer(&car.setup, steer, 1.0));
        assert!(left > steer && right < steer, "{left} {right} {steer}");
    }

    /// Steering torque (shares of full scale) on a 60 m left-hand circle at `lateral` g,
    /// held steady, then with the throttle floored for half a second (traction control on).
    fn cornering(setup: CarSetup, lateral: f32) -> (f32, f32) {
        let terrain = Terrain::flat();
        let radius = 60.0;
        let speed = (lateral * 9.81 * radius).sqrt();
        let scale = full_scale(&setup);
        let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
        car.warm_tires();
        car.parking_brake = false;
        car.drivetrain.gear = 2;
        let dt = 1.0 / CHASSIS_HZ as f32;
        let mut steady = 0.0;
        let steps = 10 * CHASSIS_HZ as usize;
        for step in 0..steps {
            let forward = car.forward_speed();
            let wanted = forward.max(1.0) / radius;
            let yaw = car.body.angular_velocity.y;
            let c = &mut car.controls;
            c.steer = (c.steer + 2.0 * (wanted - yaw) * dt).clamp(0.0, 1.0);
            c.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
            step_car(&mut car, &terrain, dt);
            if step >= steps - CHASSIS_HZ as usize {
                steady += car.rack.total() / CHASSIS_HZ as f32;
            }
        }
        let mut power = 0.0;
        let steps = CHASSIS_HZ as usize / 2;
        car.controls.throttle = 1.0;
        for step in 0..steps {
            step_car(&mut car, &terrain, dt);
            if step >= steps / 2 {
                power += car.rack.total() / (steps - steps / 2) as f32;
            }
        }
        (steady / scale, power / scale)
    }

    /// How much the steering torque shakes (standard deviation, shares of full scale; in all,
    /// then lateral, longitudinal, vertical and drive) driving straight at 20 m/s on a road
    /// as rough as `roughness`, on part throttle or floored; and the torque's mean.
    fn shake(setup: CarSetup, roughness: f32, floored: bool) -> ([f32; 5], f32) {
        let terrain = Terrain::flat_road(roughness);
        let scale = full_scale(&setup);
        let mut car = Car::spawn_at(setup, &terrain, 0.0, 400.0, 0.0);
        car.warm_tires();
        car.parking_brake = false;
        car.drivetrain.automatic = true;
        let dt = 1.0 / CHASSIS_HZ as f32;
        let (mut sum, mut squares, mut n) = ([0.0; 5], [0.0; 5], 0.0);
        for step in 0..10 * CHASSIS_HZ as usize {
            let forward = car.forward_speed();
            let cruise = (0.3 + 0.5 * (20.0 - forward)).clamp(0.0, 1.0);
            let floor = floored && step >= 6 * CHASSIS_HZ as usize;
            car.controls.throttle = if floor { 1.0 } else { cruise };
            // Keeping it on the road: steer against heading off and drifting sideways.
            let heading = (car.body.rotation * Vec3::NEG_Z).x;
            car.controls.steer = (0.5 * car.body.position.x + 2.0 * heading).clamp(-0.3, 0.3);
            step_car(&mut car, &terrain, dt);
            if step >= 6 * CHASSIS_HZ as usize {
                let r = car.rack;
                let parts = [r.total(), r.lateral, r.longitudinal, r.vertical, r.drive];
                for (i, part) in parts.iter().enumerate() {
                    let level = part / scale;
                    sum[i] += level;
                    squares[i] += level * level;
                }
                n += 1.0;
            }
        }
        let deviation = |i: usize| {
            (squares[i] / n - maths::powi(sum[i] / n, 2))
                .max(0.0)
                .sqrt()
        };
        (std::array::from_fn(deviation), sum[0] / n)
    }

    /// The Harlow 5.0 on camber and caster plates with its caster set `by` degrees from
    /// the chassis'.
    fn castered(by: f32) -> CarSetup {
        let catalogue = crate::catalogue::builtin();
        let stock = CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap();
        let mut build = stock.build.clone();
        build.plates = Some(crate::catalogue::plates());
        build.caster = by;
        stock.changed(
            build,
            stock.engine.parts.clone(),
            stock.engine.build.clone(),
        )
    }

    /// Caster set on plates turns the steering axis about its lower ball joint: the
    /// factory's keeps `MECHANICAL_TRAIL`, more caster trails further (by the joint's
    /// height times the tangent's change), and in a corner the wheel pulls back harder.
    #[test]
    fn more_caster_trails_further_and_centres_harder() {
        let factory = castered(0.0);
        let radius = factory.front.tire.radius;
        let factory_caster = factory.build.chassis().caster.to_radians();
        let mut pulls = Vec::new();
        for by in [-1.0, 0.0, 1.0, 3.0] {
            let setup = castered(by);
            assert_eq!(setup.build.caster, by);
            let g = &setup.front.geometry;
            // Where the axis through the ball joints meets the road, standing unsteered.
            let pose = g.pose(g.design_angle(), 0.0, 1.0, 0.0);
            let contact = pose.contact_point(radius);
            let (lower, upper) = (pose.lower_ball, pose.upper_ball);
            let foot = lower + (upper - lower) * (contact.y - lower.y) / (upper.y - lower.y);
            let trail = contact.z - foot.z;
            assert!((trail - g.trail(radius)).abs() < 1e-4, "{by}: {trail}");
            // The lower ball joint stays where the factory's is.
            let factory_pose = factory.front.geometry.pose(g.design_angle(), 0.0, 1.0, 0.0);
            assert!(lower.distance(factory_pose.lower_ball) < 1e-5, "{by}");
            let above = lower.y - (contact.y);
            let wanted = MECHANICAL_TRAIL
                + above
                    * (maths::tan(factory_caster + by.to_radians()) - maths::tan(factory_caster));
            assert!(
                (trail - wanted).abs() < 1e-3,
                "{by}°: {trail} against {wanted}"
            );
            let (steady, _) = cornering(setup, 0.5);
            println!(
                "caster {by:+}°: trail {:.1} mm, pull {steady:.3}",
                trail * 1000.0
            );
            pulls.push((trail, steady));
        }
        assert!((pulls[1].0 - MECHANICAL_TRAIL).abs() < 1e-3, "{pulls:?}");
        // Turning left, the wheels pull back right: harder with each degree more.
        for pair in pulls.windows(2) {
            assert!(pair[1].0 > pair[0].0, "{pulls:?}");
            assert!(pair[1].1 < pair[0].1, "{pulls:?}");
        }
    }

    /// Light and heavy cars pull the wheel alike near the limit (the hatch, and the hatch
    /// 900 kg heavier on springs and dampers for that weight), and the pull grows with the
    /// cornering.
    #[test]
    fn light_and_heavy_cars_pull_alike() {
        use crate::items::Size;
        let heavier = |c: &mut crate::catalogue::Catalogue| {
            c.chassis[crate::catalogue::car("Vireo")].mass += 900.0;
        };
        let light = CarSetup::named("vireo.1-6");
        let unsprung = CarSetup::of_trim(&crate::catalogue::builtin_changed(heavier), "vireo.1-6");
        let more = [true, false]
            .map(|front| unsprung.as_ref().unwrap().corner_mass(front) / light.corner_mass(front));
        let heavy = crate::catalogue::builtin_changed(|c| {
            heavier(c);
            for def in &mut c.defs {
                let axle = match def.id.as_str() {
                    "vireo.spring.front" | "vireo.damper.front" => 0,
                    "vireo.spring.rear" | "vireo.damper.rear" => 1,
                    _ => continue,
                };
                for made in &mut def.variants {
                    match &mut made.size {
                        Size::Spring(size) => size.rate *= more[axle],
                        Size::Damper(damping) => *damping *= more[axle],
                        _ => {}
                    }
                }
            }
        });
        for (chassis, setup) in [
            CarSetup::named("vireo.1-6"),
            CarSetup::of_trim(&heavy, "vireo.1-6").unwrap(),
        ]
        .into_iter()
        .enumerate()
        {
            let (mild, _) = cornering(setup.clone(), 0.3);
            let (hard, _) = cornering(setup, 0.7);
            // Turning left, the tires pull the wheels back to the right.
            assert!((-0.45..-0.2).contains(&mild), "{chassis}: {mild} at 0.3 g");
            assert!((-0.8..-0.45).contains(&hard), "{chassis}: {hard} at 0.7 g");
        }
    }

    /// The steering shakes on a rough road and hardly on a smooth one, and the front wheels
    /// putting the power down tug at it over the bumps (the hatch, front-wheel drive), unlike
    /// the rear ones (the hatch made to drive its rear wheels).
    #[test]
    fn bumps_and_driven_front_wheels_come_through() {
        let hatch = CarSetup::named("vireo.1-6");
        let (smooth, _) = shake(hatch.clone(), 16.0, false);
        let (rough, _) = shake(hatch.clone(), 256.0, false);
        let (floored, _) = shake(hatch, 256.0, true);
        // (On the smooth road the torque swings about twice what it did symmetric: the front
        // wheels loaded unevenly with the driver on the left, the test's driver corrects
        // more. A bump's pull through the steering axis is the car's own caster's: the
        // hatch's is small, so the rough road shakes it about half as much again; a fifth
        // since the side view and bump steer: its caster and toe changing with the travel,
        // the driver corrects more on the smooth road too, while the bumps' own part, the
        // vertical, still grows threefold.)
        assert!(rough[0] > 1.1 * smooth[0], "{rough:?} against {smooth:?}");
        assert!(rough[3] > 2.5 * smooth[3], "{rough:?} against {smooth:?}");
        assert!(floored[0] > 1.5 * rough[0], "{floored:?} against {rough:?}");
        assert!(floored[4] > 0.008, "the driveshafts: {floored:?}");
        let mut rear = CarSetup::named("vireo.1-6");
        rear.engine.drive = Drive::Rear;
        let (rough, _) = shake(rear.clone(), 256.0, false);
        let (floored, _) = shake(rear, 256.0, true);
        assert!(floored[0] < 1.3 * rough[0], "{floored:?} against {rough:?}");
        assert_eq!(floored[4], 0.0);
    }

    /// Prints every car's steering torque in corners and on rough roads:
    /// `cargo test --profile release-dev steering_feel -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn steering_feel() {
        for (index, chassis) in crate::catalogue::builtin().chassis.iter().enumerate() {
            let setup = CarSetup::factory(index, 0);
            let drive = match setup.engine.drive {
                Drive::Front => "FWD",
                Drive::Rear => "RWD",
                Drive::All { .. } => "AWD",
            };
            let scale = full_scale(&setup);
            let (mild, mild_floored) = cornering(setup.clone(), 0.3);
            let (hard, floored) = cornering(setup.clone(), 0.7);
            let smooth = shake(setup.clone(), 16.0, false).0[0];
            let (_, pull) = shake(setup.clone(), 16.0, true);
            let rough = shake(setup.clone(), 256.0, false);
            let (power, _) = shake(setup, 256.0, true);
            let rough = rough.0;
            let f = |s: [f32; 5]| s.map(|x| format!("{x:.3}")).join(" ");
            println!(
                "{:10} {drive}: full scale {scale:3.0} N·m, 0.3 g {mild:5.2} floored {mild_floored:5.2}, 0.7 g {hard:5.2}, \
                 floored {floored:5.2}, pull {pull:5.2}, shake {smooth:.3} smooth, rough {}, floored {}",
                chassis.name,
                f(rough),
                f(power),
            );
        }
    }
}
