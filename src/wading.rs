//! What wading does to a car, as seen and heard: how deep each wheel stands in water, a
//! splash as one goes in, how strongly the car pushes a wake, and how wet it is (up to
//! where on the body) and how it dries. Local and cosmetic, like the spray: worked out
//! for every car drawn near the camera from where it's drawn (`Looks`, `Motion`,
//! `Transform`) and the terrain alone, so other players' cars and AI racers wade as ours
//! does, with nothing sent. The physics' drag is elsewhere (`step_car`).
//!
//! Read by the wake (`wake`), the cars' wet materials (`visuals`) and the water's sound
//! (`audio::water`).

use bevy::prelude::*;

use crate::looks::{Looks, Motion};
use crate::maths::smoothstep;
use crate::terrain::Terrain;

/// Cars farther from the camera (m) aren't looked at: they only dry, and throw nothing
/// up (the spray's range too).
pub const RANGE: f32 = 150.0;
/// A wheel standing in more water than this (m) wades (the spray's and the wake's too).
pub const WET: f32 = 0.03;
/// How quickly the car's speed follows its drawn place (s): remote cars' places jitter.
const SPEED_LAG: f32 = 0.1;
/// Moving faster than this between frames (m/s), the car was put somewhere.
const JUMP: f32 = 90.0;
/// A wheel going in splashes as deep as the water is this far ahead of it (s of its way),
/// so the splash is heard as it goes in, not once it's deep.
const LOOK_AHEAD: f32 = 0.15;
/// No wheel splashes again within this (s), nor before it's been out (under `WET` / 2).
const SPLASH_GAP: f32 = 0.4;
/// A splash grows with the speed (m/s) from the first, fully at the second.
const SPLASH_SPEED: (f32, f32) = (0.7, 12.0);
/// The wake grows with the speed (m/s) from the first, fully at the second.
const WAKE_SPEED: (f32, f32) = (0.3, 9.0);
/// Water this deep (m) makes a full splash and wake (deeper, the wake grows on to 1.5).
const FULL_DEPTH: f32 = 0.3;
/// How long it takes to get wet through (s).
const SOAK: f32 = 0.4;
/// Out of the water, wet through dries in this long (s) standing, faster on the move:
/// each `DRY_FASTER` m/s takes one more share of it a second (60 s standing, 40 at
/// 36 km/h, 30 at 72).
const DRY: f32 = 60.0;
const DRY_FASTER: f32 = 20.0;
/// At speed the water splashes this much higher up the body (m) than it stands, fully
/// from the second speed (m/s).
const SPLASH_UP: f32 = 0.12;
const SPLASH_UP_SPEED: (f32, f32) = (1.0, 12.0);

pub struct WadingPlugin;

impl Plugin for WadingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            track
                .in_set(Wading)
                .in_set(crate::name_tags::PlaceTags)
                .before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

/// Where every car's `Wade` is brought up to date (in `PostUpdate`, from the drawn
/// `Transform`s, before they're propagated).
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wading;

/// One wheel in the water.
#[derive(Clone, Copy, Default, Debug)]
pub struct WheelWade {
    /// How deep its tire's bottom is under the water (m; 0 out of it).
    pub depth: f32,
    /// Where it stands, at the water's surface (world; only while wading).
    pub at: Vec3,
    /// How hard it splashed going in this frame (0..1; 0 for none).
    pub splash: f32,
    /// In the water (with some hysteresis), and how long since it last splashed (s).
    inside: bool,
    since: f32,
}

/// What wading does to a car as seen and heard (see the module).
#[derive(Component, Clone, Copy, Default, Debug)]
pub struct Wade {
    /// Front left, front right, rear left, rear right.
    pub wheels: [WheelWade; 4],
    /// The car's velocity (m/s, world), smoothed.
    pub velocity: Vec3,
    /// How wet it is (0 dry … 1 wet through) and up to where on the body (m over the
    /// ground in the body's frame).
    pub wet: f32,
    pub line: f32,
    /// Where it was drawn the frame before (none: not looked at).
    last: Option<Vec3>,
}

/// How hard a wheel going in at `speed` (m/s) into water `depth` deep (m) splashes
/// (0..1).
pub fn splash(speed: f32, depth: f32) -> f32 {
    let deep = (depth / FULL_DEPTH).clamp(0.0, 1.0);
    smoothstep(SPLASH_SPEED, speed) * (0.3 + 0.7 * deep)
}

/// How strong a wheel's wake is at `speed` (m/s) in water `depth` deep (m): 0 none, 1 a
/// full one (up to 1.5 deeper).
pub fn wake(speed: f32, depth: f32) -> f32 {
    if depth <= WET {
        return 0.0;
    }
    smoothstep(WAKE_SPEED, speed) * (depth / FULL_DEPTH).min(1.5)
}

impl Wade {
    /// The speed over the ground (m/s).
    pub fn speed(&self) -> f32 {
        self.velocity.xz().length()
    }

    /// The deepest any wheel stands (m).
    pub fn depth(&self) -> f32 {
        self.wheels.iter().map(|w| w.depth).fold(0.0, f32::max)
    }

    /// Any wheel in the water.
    pub fn wading(&self) -> bool {
        self.depth() > WET
    }

    /// Moves on by `dt` (s) with the wheels `depths` deep (m) now and `ahead` (as deep as
    /// it gets just ahead of each; only looked at as a wheel goes in), the car moving at
    /// `velocity` (m/s). `fresh`: just put here (nothing splashes).
    fn step(&mut self, depths: [f32; 4], ahead: [f32; 4], velocity: Vec3, fresh: bool, dt: f32) {
        if fresh {
            self.velocity = Vec3::ZERO;
        } else if dt > 0.0 {
            self.velocity += (velocity - self.velocity) * (dt / SPEED_LAG).min(1.0);
        }
        let speed = self.speed();
        for (wheel, (&depth, &ahead)) in self.wheels.iter_mut().zip(depths.iter().zip(&ahead)) {
            wheel.depth = depth;
            wheel.splash = 0.0;
            wheel.since += dt;
            if depth > WET && !wheel.inside {
                wheel.inside = true;
                if !fresh && wheel.since > SPLASH_GAP {
                    wheel.splash = splash(speed, depth.max(ahead));
                    wheel.since = 0.0;
                }
            } else if depth < WET / 2.0 {
                wheel.inside = false;
            }
        }
        let depth = self.depth();
        if depth > WET {
            // The water's line, higher up the faster it splashes.
            let line = depth + SPLASH_UP * smoothstep(SPLASH_UP_SPEED, speed);
            self.line = if self.wet < 0.05 {
                line
            } else {
                self.line.max(line)
            };
            self.wet += (1.0 - self.wet) * (dt / SOAK).min(1.0);
        } else {
            self.wet = (self.wet - dt * (1.0 + speed / DRY_FASTER) / DRY).max(0.0);
        }
    }

    /// A car wading at `speed` (m/s, along x), every wheel `depth` deep (m).
    #[cfg(test)]
    pub(crate) fn wading_at(speed: f32, depth: f32) -> Self {
        let mut wade = Self {
            velocity: Vec3::X * speed,
            ..default()
        };
        for wheel in &mut wade.wheels {
            wheel.depth = depth;
        }
        wade
    }

    /// Dries by `dt` (s) out of sight (nothing else looked at).
    fn dry(&mut self, dt: f32) {
        self.last = None;
        self.step([0.0; 4], [0.0; 4], Vec3::ZERO, true, dt);
    }
}

/// How deep the bottom of a tire at `center` with `radius` stands in water (m), and the
/// water's level there.
fn depth_at(terrain: &Terrain, center: Vec3, radius: f32) -> Option<(f32, f32)> {
    let level = terrain.water(center.x, center.z)?.level;
    let bottom = center.y - radius;
    if bottom > level {
        return None;
    }
    let ground = terrain.ground(center.x, center.z, center.y).height;
    Some(((level - ground.max(bottom)).clamp(0.0, 1.0), level))
}

/// Every car near the camera: its wheels in the water, splashes, wake and wetness.
#[allow(clippy::type_complexity)]
fn track(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Option<Res<Terrain>>,
    wheels: Option<Res<crate::spray::Wheels>>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    mut cars: Query<
        (
            Entity,
            &Looks,
            &Motion,
            &Transform,
            &InheritedVisibility,
            Option<&mut Wade>,
        ),
        Without<crate::traffic::parked::Parked>,
    >,
) {
    let dt = time.delta_secs();
    let eye = cameras.single().ok().map(|camera| camera.translation());
    for (entity, looks, motion, transform, visible, wade) in &mut cars {
        let Some(mut wade) = wade else {
            commands.entity(entity).insert(Wade::default());
            continue;
        };
        let near = eye.is_some_and(|eye| transform.translation.distance(eye) < RANGE);
        let (Some(terrain), true, true) = (terrain.as_deref(), near, visible.get()) else {
            if wade.wet > 0.0 || wade.last.is_some() || wade.wading() {
                wade.dry(dt);
            }
            continue;
        };
        let here = transform.translation;
        let moved = wade.last.map(|last| (here - last) / dt.max(1e-4));
        let fresh = dt <= 0.0 || moved.is_none_or(|v| v.length() > JUMP);
        let velocity = moved.unwrap_or_default();
        let mut depths = [0.0; 4];
        let mut ahead = [0.0; 4];
        let mut at = [None; 4];
        // The wheels' centres as followed for all (`spray::Wheels`, which has every car
        // near the camera).
        let centers = (wheels.as_deref())
            .and_then(|wheels| wheels.cars.get(&entity))
            .map(|car| car.centers)
            .unwrap_or_else(|| {
                std::array::from_fn(|corner| {
                    let pose = looks.corner_pose(corner, &motion.wheels);
                    transform.transform_point(pose.wheel_center)
                })
            });
        for (corner, depth) in depths.iter_mut().enumerate() {
            let radius = looks.axles[corner / 2].radius;
            let center = centers[corner];
            if let Some((d, level)) = depth_at(terrain, center, radius) {
                *depth = d;
                at[corner] = Some(Vec3::new(center.x, level, center.z));
                // Going in: as deep as it's about to be.
                let wheel = &wade.wheels[corner];
                if d > WET && !wheel.inside {
                    let further = center + velocity.with_y(0.0) * LOOK_AHEAD;
                    ahead[corner] = depth_at(terrain, further, radius).map_or(0.0, |(d, _)| d);
                }
            }
        }
        wade.last = Some(here);
        wade.step(depths, ahead, velocity, fresh, dt);
        for (wheel, at) in wade.wheels.iter_mut().zip(at) {
            if let Some(at) = at {
                wheel.at = at;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Runs a wade for `seconds` at `speed` (m/s) with every wheel `depth` deep.
    fn run(wade: &mut Wade, seconds: f32, speed: f32, depth: f32) -> f32 {
        let mut splashes = 0.0;
        for _ in 0..(seconds / DT).round() as usize {
            let depths = [depth; 4];
            wade.step(depths, depths, Vec3::X * speed, false, DT);
            splashes += wade.wheels.iter().map(|w| w.splash).sum::<f32>();
        }
        splashes
    }

    #[test]
    fn a_car_gets_wet_in_the_water_and_dries_over_half_a_minute_or_more() {
        let mut wade = Wade::default();
        run(&mut wade, 1.0, 1.0, 0.0);
        assert_eq!(wade.wet, 0.0);
        // Through a stream: wet at once, up to the water and higher at speed.
        run(&mut wade, 1.0, 1.0, 0.2);
        assert!(wade.wet > 0.9, "{}", wade.wet);
        assert!((0.2..0.25).contains(&wade.line), "{}", wade.line);
        run(&mut wade, 1.0, 12.0, 0.2);
        assert!(wade.line > 0.3, "{}", wade.line);
        // Out again, driving on at 36 km/h: still wet after 20 s, dry within a minute,
        // the line kept while it dries.
        let line = wade.line;
        run(&mut wade, 20.0, 10.0, 0.0);
        assert!(wade.wet > 0.3 && wade.wet < 0.8, "{}", wade.wet);
        assert_eq!(wade.line, line);
        run(&mut wade, 25.0, 10.0, 0.0);
        assert_eq!(wade.wet, 0.0);
        // Standing still it takes longer than driving fast.
        let mut standing = Wade::default();
        let mut fast = Wade::default();
        run(&mut standing, 1.0, 0.0, 0.3);
        run(&mut fast, 1.0, 0.0, 0.3);
        run(&mut standing, 30.0, 0.0, 0.0);
        run(&mut fast, 30.0, 25.0, 0.0);
        assert!(
            standing.wet > 0.4 && fast.wet < 0.05,
            "{} {}",
            standing.wet,
            fast.wet
        );
        // Wet again after drying: the line starts afresh.
        run(&mut standing, 40.0, 0.0, 0.0);
        run(&mut standing, 1.0, 0.0, 0.1);
        assert!(standing.line < 0.15, "{}", standing.line);
    }

    #[test]
    fn the_wake_grows_with_speed_and_depth() {
        assert_eq!(wake(10.0, 0.0), 0.0);
        assert_eq!(wake(0.0, 0.3), 0.0);
        assert!(wake(3.0, 0.3) > 0.1 && wake(3.0, 0.3) < wake(9.0, 0.3));
        assert!((wake(9.0, 0.3) - 1.0).abs() < 1e-6);
        assert!(wake(9.0, 0.1) < wake(9.0, 0.3));
        assert!((wake(20.0, 0.5) - 1.5).abs() < 1e-6);
    }

    #[test]
    fn a_wheel_splashes_once_going_in() {
        let mut wade = Wade::default();
        assert_eq!(run(&mut wade, 0.5, 8.0, 0.0), 0.0);
        // In at speed: each wheel once, the four together about four splashes' worth.
        let first = run(&mut wade, 2.0, 8.0, 0.25);
        assert!(first > 2.0 && first <= 4.0, "{first}");
        // Staying in: no more; bobbing about the edge without leaving: none either.
        assert_eq!(run(&mut wade, 1.0, 8.0, 0.25), 0.0);
        assert_eq!(run(&mut wade, 0.1, 8.0, 0.02), 0.0);
        assert_eq!(run(&mut wade, 0.1, 8.0, 0.25), 0.0);
        // Out and in again: another, harder deeper and faster; rolling in barely does.
        run(&mut wade, 1.0, 8.0, 0.0);
        assert!(run(&mut wade, 0.1, 8.0, 0.05) > 0.0);
        assert!(splash(8.0, 0.4) > splash(8.0, 0.1));
        assert!(splash(12.0, 0.3) > splash(4.0, 0.3));
        assert!(splash(0.5, 0.3) < 0.01);
        // Just put into the water (a rescue, a join): no splash.
        let mut placed = Wade::default();
        let depths = [0.3; 4];
        placed.step(depths, depths, Vec3::ZERO, true, DT);
        assert!(placed.wheels.iter().all(|w| w.splash == 0.0 && w.inside));
    }

    #[test]
    #[ignore]
    fn probe_depths() {
        let terrain = crate::terrain::Terrain::baked();
        let v: Vec<f32> = std::env::var("PROBE")
            .unwrap()
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect();
        let (x0, z0, half, step) = (v[0], v[1], v[2], v[3]);
        let n = (2.0 * half / step) as i32;
        for j in 0..=n {
            let z = z0 - half + j as f32 * step;
            let mut line = format!("{z:8.1} ");
            for i in 0..=n {
                let x = x0 - half + i as f32 * step;
                let g = terrain.ground(x, z, 1000.0).height;
                let d = terrain.wading(x, z, g);
                line.push(if d <= 0.0 {
                    '.'
                } else {
                    char::from(b'0' + ((d * 10.0).round() as u8).min(9))
                });
            }
            println!("{line}");
        }
    }
}
