//! The wind: one direction everywhere, always (from `FROM`), and a gust level rising and
//! falling over seconds (`Wind::gust`). Local to each game and only seen and heard (two
//! players may have different gusts): nothing goes to the server. The ambience's wind and
//! rustle follow the same gust (`audio::ambience`).

use bevy::prelude::*;

/// Where the wind comes from (compass degrees: west-south-west).
pub const FROM: f32 = 247.5;
/// The gusts' random walk: how long it takes to wander (s) and how far (its standard
/// deviation, of 1), around a middle of 0.5.
pub const GUSTS: (f32, f32) = (6.0, 0.25);
/// How slowly the gust follows its walk (s): the walk itself is rough from step to step.
const SMOOTHING: f32 = 0.4;
/// The walk is stepped at most this far at a time (s).
const MAX_STEP: f32 = 0.05;

pub struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wind>().add_systems(Update, blow);
    }
}

/// The wind now.
#[derive(Resource, Clone, Debug)]
pub struct Wind {
    /// How strong the wind blows now: 0 a lull, 1 a full gust.
    pub gust: f32,
    /// The walk the gust follows, around 0.
    walk: f32,
    rng: u32,
}

impl Default for Wind {
    fn default() -> Self {
        Self {
            gust: 0.5,
            walk: 0.0,
            rng: 0x2f6b_91c3,
        }
    }
}

impl Wind {
    /// Which way it blows, in the map's frame (x east, z south): towards east-north-east.
    pub fn toward() -> Vec2 {
        let to = (FROM + 180.0).to_radians();
        Vec2::new(to.sin(), -to.cos())
    }

    /// Moves the wind on by `dt` (s).
    pub fn step(&mut self, dt: f32) {
        let mut left = dt.max(0.0);
        while left > 0.0 {
            let step = left.min(MAX_STEP);
            left -= step;
            // xorshift, uniform from -1 to 1 (a deviation of 1/√3).
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 17;
            self.rng ^= self.rng << 5;
            let noise = self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let (time, deviation) = GUSTS;
            let kick = deviation * (2.0 * step / time).sqrt() * 3f32.sqrt();
            self.walk += -self.walk * step / time + kick * noise;
            let target = (0.5 + self.walk).clamp(0.0, 1.0);
            self.gust += (target - self.gust) * (step / SMOOTHING).min(1.0);
        }
    }
}

fn blow(time: Res<Time>, mut wind: ResMut<Wind>) {
    wind.step(time.delta_secs());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It blows towards east-north-east, gusting between lulls over seconds, smoothly
    /// from frame to frame.
    #[test]
    fn the_wind_gusts_and_lulls_over_seconds() {
        let to = Wind::toward();
        assert!((to.length() - 1.0).abs() < 1e-5);
        // East (x) and north (−z), mostly east.
        assert!(to.x > 0.9 && to.y < -0.3 && to.y > -0.45, "{to}");
        let mut wind = Wind::default();
        let dt = 1.0 / 60.0;
        let (mut lo, mut hi, mut jump) = (1.0f32, 0.0f32, 0.0f32);
        let mut crossings = 0;
        let mut above = wind.gust > 0.5;
        for _ in 0..(300.0 / dt) as usize {
            let last = wind.gust;
            wind.step(dt);
            assert!((0.0..=1.0).contains(&wind.gust));
            jump = jump.max((wind.gust - last).abs());
            (lo, hi) = (lo.min(wind.gust), hi.max(wind.gust));
            if (wind.gust > 0.5) != above {
                above = !above;
                crossings += 1;
            }
        }
        println!("gust {lo:.2}..{hi:.2}, at most {jump:.4} a frame, {crossings} crossings");
        assert!(lo < 0.25 && hi > 0.75, "{lo} {hi}");
        assert!(jump < 0.02, "{jump}");
        // Rising and falling over seconds: not every frame, not once in five minutes.
        assert!((10..1000).contains(&crossings), "{crossings}");
    }
}
