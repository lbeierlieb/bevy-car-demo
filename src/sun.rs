//! Where the sun and the moon stand and what of their light reaches the ground, by how far
//! through the day it is (`grade::Clock`): the one source of that direction, for the light
//! and its shadows, the sky, the water's glint and whatever else asks. `grade::apply` takes
//! it (`Daylight::at`) and puts it on the light and the sky dome.
//!
//! The sun's path is a late spring day's at the map's latitude, all year (user's decision:
//! no seasons), laid out by the map's true north (`Compass`: the map's x and z follow the UTM
//! grid, which is turned a little against it): up in the north-east, over the south, down in
//! the north-west. The clock's day and night are as long as each other, so the sun's way
//! above the horizon is run through a little faster than the one below.
//!
//! - Everything goes by steps of the day (`stepped`), each turning the sun by a few
//!   hundredths of a degree: small enough that shadows don't jump, and between two of them
//!   nothing changes, so the shadows stand still and nothing is written.
//! - The light fades out as the sun nears the horizon and comes from no lower than `LOWEST`:
//!   the shadows get weak before they'd get endless, and the cascades never have to draw
//!   what stands far off towards the sun (`casters`). The disc in the sky goes all the way down.
//! - Once the sun is gone the moon's light fades in. It is up already then, high in the
//!   south-east, and goes over to the south-west: the light changes direction only where
//!   it's nothing, and the night's ground is as light as under a high sun.
//! - Under a low sun the ground gets little of its light: the light and the sky's are raised
//!   for it (`Daylight::gain`, `sky_gain`), as an eye or a camera would adapt.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::maths::smoothstep;
use crate::osm::Frame;
use crate::terrain::Terrain;

mod casters;

/// The sun's compass and its cascades' casters (`grade::apply` puts the rest on the light).
pub struct SunPlugin;

impl Plugin for SunPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Compass>()
            .add_systems(Update, find_compass)
            .add_plugins(casters::CastersPlugin);
    }
}

/// Towards the light where the time of day doesn't count: the editors, the catalogue viewer
/// and the shops' scenes (not normalised).
pub const FIXED: Vec3 = Vec3::new(30.0, 60.0, 20.0);

/// How far north of the equator the sun stands (radians): about 21 May's.
const DECLINATION: f32 = 20.0 * PI / 180.0;
/// How many steps the day goes by (see the module's header): a turn of about 0.05° each by
/// day, some three quarters of a second on a server's usual day.
pub const STEPS: f32 = 9600.0;
/// The light comes from at least this high (radians), wherever the sun is.
pub const LOWEST: f32 = 10.0 * PI / 180.0;
/// The sun's light is all there from the second height up and gone at the first (radians).
const SUN_FADE: (f32, f32) = (0.3 * PI / 180.0, 8.0 * PI / 180.0);
/// The moon's comes in with the sun this far below the horizon (radians).
const MOON_FADE: (f32, f32) = (-3.0 * PI / 180.0, -9.0 * PI / 180.0);
/// The moon's way over the night: its bearing as the sun sets and as it rises, its height
/// then and how much higher it is at midnight (radians).
const MOON_BEARINGS: (f32, f32) = (110.0 * PI / 180.0, 250.0 * PI / 180.0);
const MOON_HEIGHT: (f32, f32) = (48.0 * PI / 180.0, 11.0 * PI / 180.0);

/// The map's true directions.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Compass {
    /// Towards true north on the map (x, z), one long.
    north: Vec2,
    /// The latitude (radians).
    latitude: f32,
}

impl Default for Compass {
    /// Gerach's: before a server's map is here, and for the test grounds.
    fn default() -> Self {
        let (lat, lon) = crate::terrain::GERACH_CENTER;
        Self::of(&Frame::around(lat, lon))
    }
}

impl Compass {
    /// At that map's centre (over a map true north turns by a tenth of a degree at most).
    pub fn of(frame: &Frame) -> Self {
        let (lat, lon) = frame.center;
        let (here, up) = (frame.to_local(lat, lon), frame.to_local(lat + 1e-3, lon));
        let north = Vec2::new((up.0 - here.0) as f32, (up.1 - here.1) as f32);
        Self {
            north: north.normalize(),
            latitude: lat.to_radians() as f32,
        }
    }

    /// The direction (x, y up, z) at that bearing (radians clockwise from true north) and
    /// height over the horizon.
    pub fn direction(&self, bearing: f32, height: f32) -> Vec3 {
        let (sin, cos) = bearing.sin_cos();
        let east = self.north.perp();
        let flat = (self.north * cos + east * sin) * height.cos();
        Vec3::new(flat.x, height.sin(), flat.y)
    }
}

/// Follows the map's frame (a server's map can be another).
fn find_compass(terrain: Option<Res<Terrain>>, mut compass: ResMut<Compass>) {
    let Some(terrain) = terrain.filter(|terrain| terrain.is_changed()) else {
        return;
    };
    let found = (terrain.frame.as_ref()).map_or_else(Compass::default, Compass::of);
    compass.set_if_neq(found);
}

/// The step of the day `phase` is in.
pub fn stepped(phase: f32) -> f32 {
    (phase.rem_euclid(1.0) * STEPS).floor() / STEPS
}

/// Towards the sun (one long; from below the horizon at night) that far through the day
/// (0 sunrise, 0.25 noon, 0.5 sunset, 0.75 midnight).
pub fn sun(phase: f32, compass: &Compass) -> Vec3 {
    let (sin_lat, cos_lat) = compass.latitude.sin_cos();
    let (sin_dec, cos_dec) = DECLINATION.sin_cos();
    // Its turn from the south as it sets.
    let set = (-(sin_lat * sin_dec) / (cos_lat * cos_dec)).acos();
    let phase = phase.rem_euclid(1.0);
    let turn = if phase < 0.5 {
        (phase / 0.25 - 1.0) * set
    } else {
        set + (phase - 0.5) / 0.5 * (TAU - 2.0 * set)
    };
    let up = sin_lat * sin_dec + cos_lat * cos_dec * turn.cos();
    let south = sin_lat * cos_dec * turn.cos() - cos_lat * sin_dec;
    let west = cos_dec * turn.sin();
    let flat = -south * compass.north - west * compass.north.perp();
    Vec3::new(flat.x, up, flat.y).normalize()
}

/// Towards the moon (one long) over the night; by day it stands where the night left it.
fn moon(phase: f32, compass: &Compass) -> Vec3 {
    let night = ((phase.rem_euclid(1.0) - 0.5) / 0.5).clamp(0.0, 1.0);
    compass.direction(
        MOON_BEARINGS.0 + (MOON_BEARINGS.1 - MOON_BEARINGS.0) * night,
        MOON_HEIGHT.0 + MOON_HEIGHT.1 * (PI * night).sin(),
    )
}

/// The light's transform for light from that direction (one long, never straight up). Its
/// place doesn't count.
pub fn transform(light: Vec3) -> Transform {
    Transform::IDENTITY.looking_to(-light, Vec3::Y)
}

/// The light from the sky's bodies at a time of day, before the weather.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// Where the light comes from (one long): never lower than `LOWEST`.
    pub light: Vec3,
    /// Whether that's the moon.
    pub moonlight: bool,
    /// How much of the time of day's light it gives (0 as the sun and the moon change over).
    pub strength: f32,
    /// What the light and the sky's light are raised by under a low sun.
    pub gain: f32,
    pub sky_gain: f32,
    /// How much of a high sun's light the ground throws back at what's in the shade (0..1; a
    /// low sun's is in `sky_gain`): half of every village is in shade at noon.
    pub bounce: f32,
    /// Towards the sun and the moon in the sky (one long).
    pub sun: Vec3,
    pub moon: Vec3,
    /// How much the moon and its halo show.
    pub moon_shown: f32,
    /// How low the sun stands for the sky's colours (0 high, 1 near the horizon and below),
    /// and how much of its glow there is (going after sunset).
    pub low: f32,
    pub glow: f32,
}

impl Daylight {
    /// Where the time of day doesn't count.
    pub fn fixed() -> Self {
        let sun = FIXED.normalize();
        Self {
            light: sun,
            moonlight: false,
            strength: 1.0,
            gain: 1.0,
            sky_gain: 1.0,
            bounce: 0.0,
            sun,
            moon: -sun,
            moon_shown: 0.0,
            low: 0.0,
            glow: 1.0,
        }
    }

    pub fn at(phase: f32, compass: &Compass) -> Self {
        let degrees = |d: f32| d.to_radians();
        let (sun, moon) = (sun(phase, compass), moon(phase, compass));
        let height = sun.y.asin();
        let sunlight = smoothstep(SUN_FADE, height);
        let moon_shown = smoothstep((-MOON_FADE.0, -MOON_FADE.1), -height);
        let moonlight = height < 0.5 * (SUN_FADE.0 + MOON_FADE.0);
        let light = if moonlight {
            moon
        } else {
            let flat = sun.xz().normalize() * height.max(LOWEST).cos();
            Vec3::new(flat.x, height.max(LOWEST).sin(), flat.y)
        };
        // Low enough for the ground to want more, while the sun still gives any.
        let dim = 1.0 - smoothstep((degrees(10.0), degrees(38.0)), height);
        let there = smoothstep((degrees(-8.0), degrees(6.0)), height);
        Self {
            light,
            moonlight,
            strength: if moonlight { moon_shown } else { sunlight },
            gain: if moonlight { 1.0 } else { 1.0 + 0.5 * dim },
            sky_gain: 1.0 + 1.9 * dim * there,
            bounce: (1.0 - dim) * (1.0 - dim) * there,
            sun,
            moon,
            moon_shown,
            low: 1.0 - smoothstep((degrees(5.0), degrees(28.0)), height),
            glow: smoothstep((degrees(-11.0), degrees(-1.0)), height),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days() -> impl Iterator<Item = f32> {
        (0..STEPS as u32).map(|i| i as f32 / STEPS)
    }

    /// The bearing (degrees clockwise from true north) of a direction, by the map's own
    /// frame: a point that way, back to latitude and longitude.
    fn bearing(frame: &Frame, d: Vec3) -> f64 {
        let p = (f64::from(d.x) * 1000.0, f64::from(d.z) * 1000.0);
        let (lat, lon) = frame.to_geo(p);
        let (lat0, lon0) = frame.to_geo((0.0, 0.0));
        let east = (lon - lon0) * lat0.to_radians().cos();
        east.atan2(lat - lat0).to_degrees().rem_euclid(360.0)
    }

    #[test]
    fn the_sun_goes_from_the_north_east_over_the_south_by_the_maps_real_compass() {
        let frame = Terrain::baked().frame.expect("Gerach has its frame");
        let compass = Compass::of(&frame);
        assert_eq!(compass, Compass::default());
        let height = |d: Vec3| f64::from(d.y).asin().to_degrees();
        let at = |phase: f32| sun(phase, &compass);
        // As an almanac has 21 May at 50° north, but for the air's bending of the light.
        for (phase, way, up) in [(0.0, 57.9, 0.0), (0.25, 180.0, 60.0), (0.5, 302.1, 0.0)] {
            let d = at(phase);
            assert!((bearing(&frame, d) - way).abs() < 0.3, "{phase}: {d}");
            assert!((height(d) - up).abs() < 0.1, "{phase}: {d}");
        }
        // The map's grid isn't north: a degree and a half off here.
        assert!((compass.north.x.asin().to_degrees() + 1.4).abs() < 0.1);
        assert!(at(0.12).x > 0.5 && at(0.4).x < -0.5);
        assert!((0..100).all(|i| (at(i as f32 / 200.0).y > 0.0) == (i > 0)));
        assert!((101..200).all(|i| at(i as f32 / 200.0).y < 0.0));
        // The moon stands in the south at midnight.
        assert!((bearing(&frame, moon(0.75, &compass)) - 180.0).abs() < 0.3);
    }

    /// Step by step through a whole day and on over midnight and sunrise: the sun and the
    /// moon move smoothly, the light is never from below, and it changes from one to the
    /// other where it's next to nothing.
    #[test]
    fn the_light_never_jumps_nor_comes_from_below() {
        let compass = Compass::default();
        let mut was = Daylight::at(1.0 - 1.0 / STEPS, &compass);
        let mut changes = 0;
        for phase in days() {
            let now = Daylight::at(phase, &compass);
            assert!(now.light.is_normalized() && now.light.y > LOWEST.sin() - 1e-4);
            assert!((0.0..=1.0).contains(&now.strength));
            assert!(
                now.sun.angle_between(was.sun).to_degrees() < 0.06,
                "{phase}"
            );
            if now.moonlight == was.moonlight {
                let turned = now.light.angle_between(was.light).to_degrees();
                assert!(turned < 0.06, "at {phase}: {turned}°");
            } else {
                changes += 1;
                assert!(now.strength < 0.01 && was.strength < 0.01, "at {phase}");
            }
            for (a, b) in [
                (now.strength * now.gain, was.strength * was.gain),
                (now.sky_gain, was.sky_gain),
                (now.bounce, was.bounce),
                (now.low, was.low),
                (now.glow, was.glow),
                (now.moon_shown, was.moon_shown),
            ] {
                assert!((a - b).abs() < 0.02, "at {phase}: {a} after {b}");
            }
            was = now;
        }
        assert_eq!(changes, 2);
        // At the horizon there's no light to cast a shadow by; at noon and midnight all.
        for (phase, strength) in [(0.0, 0.0), (0.5, 0.0), (0.25, 1.0), (0.75, 1.0)] {
            assert!((Daylight::at(phase, &compass).strength - strength).abs() < 0.01);
        }
    }
}
