//! The wind: one direction everywhere, always (from `FROM`), and a gust level rising and
//! falling over seconds (`Wind::gust`). Local to each game and only seen and heard (two
//! players may have different gusts): nothing goes to the server. The ambience's wind and
//! rustle follow the same gust (`audio::ambience`).
//!
//! The trees sway in it (`SwayMaterial`, `shaders/sway.wesl`): every vertex of a chunk's
//! trees (`trees::TreeMesh`) is moved downwind in the vertex shader, by its height on its
//! tree squared (trunk feet never move), leaning with the gust, swinging to and fro at
//! the tree's own pace and shaking a little on top; the shadows (the prepass shader is
//! the same) move with them. Nothing on the CPU but one uniform a frame. The normals stay
//! as they are (flat shading; the bend is small).

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Where the wind comes from (compass degrees: west-south-west).
pub const FROM: f32 = 247.5;
/// The gusts' random walk: how long it takes to wander (s) and how far (its standard
/// deviation, of 1), around a middle of 0.5.
pub const GUSTS: (f32, f32) = (6.0, 0.25);
/// How slowly the gust follows its walk (s): the walk itself is rough from step to step.
const SMOOTHING: f32 = 0.4;
/// The walk is stepped at most this far at a time (s).
const MAX_STEP: f32 = 0.05;
/// How far the trees lean downwind (shares of how far their tops sway, `trees::TreeMesh`)
/// in a lull and in a full gust, how far they swing to and fro about that, and how much
/// their crowns shake in a full gust: at most 1.1 of the reach in all.
const LEAN: (f32, f32) = (0.15, 0.75);
const SWING: (f32, f32) = (0.08, 0.3);
const SHAKE: f32 = 0.05;

pub struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/sway.wesl");
        app.add_plugins(MaterialPlugin::<SwayMaterial>::default())
            .init_resource::<Wind>()
            .add_systems(Startup, setup)
            .add_systems(Update, blow)
            .add_systems(PostUpdate, sway);
    }
}

pub type SwayMaterial = ExtendedMaterial<StandardMaterial, Sway>;

/// The one material every chunk's trees share.
#[derive(Resource)]
pub struct TreeMaterial(pub Handle<SwayMaterial>);

/// What the shader is told (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct SwayUniforms {
    /// Which way it blows (x, z of the map), the lean and the swing (shares of a tree's
    /// reach).
    pub wind: Vec4,
    /// The time (s), the shake (share of the reach).
    pub time: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct Sway {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: SwayUniforms,
}

impl MaterialExtension for Sway {
    fn vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/sway.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/sway.wesl".into()
    }
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<SwayMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        // As the other objects' (`scenery`).
        base: StandardMaterial {
            perceptual_roughness: 0.85,
            ..default()
        },
        extension: Sway::default(),
    });
    commands.insert_resource(TreeMaterial(material));
}

impl SwayUniforms {
    /// For the wind now, `time` (s) on; still where the trees don't move.
    pub fn of(wind: &Wind, time: f32, moving: bool) -> Self {
        let to = Wind::toward();
        let g = if moving { wind.gust } else { 0.0 };
        let share = |(lull, gust): (f32, f32)| {
            if moving {
                lull + (gust - lull) * g
            } else {
                0.0
            }
        };
        Self {
            wind: Vec4::new(to.x, to.y, share(LEAN), share(SWING)),
            time: Vec4::new(time, SHAKE * g, 0.0, 0.0),
        }
    }
}

/// Tells the trees' material the wind now (still with the setting off).
fn sway(
    time: Res<Time>,
    wind: Res<Wind>,
    graphics: Option<Res<crate::graphics::Graphics>>,
    material: Option<Res<TreeMaterial>>,
    mut materials: ResMut<Assets<SwayMaterial>>,
) {
    let Some(material) = material else {
        return;
    };
    let moving = graphics.is_none_or(|g| g.trees_sway);
    let uniforms = SwayUniforms::of(&wind, time.elapsed_secs(), moving);
    if materials
        .get(&material.0)
        .is_some_and(|m| m.extension.uniforms != uniforms)
        && let Some(mut m) = materials.get_mut(&material.0)
    {
        m.extension.uniforms = uniforms;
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

    /// The shader's uniforms: leaning further and swinging more in a gust than in a lull;
    /// nothing at all with the setting off (the same mesh, still).
    #[test]
    fn the_trees_lean_with_the_gust_and_stand_still_when_off() {
        let lull = Wind {
            gust: 0.0,
            ..default()
        };
        let gust = Wind {
            gust: 1.0,
            ..default()
        };
        let (a, b) = (
            SwayUniforms::of(&lull, 3.0, true),
            SwayUniforms::of(&gust, 3.0, true),
        );
        assert!(b.wind.z > 3.0 * a.wind.z && b.wind.w > 2.0 * a.wind.w && b.time.y > a.time.y);
        // At most 1.1 of a tree's reach.
        assert!(b.wind.z + b.wind.w + b.time.y <= 1.1 + 1e-5);
        let off = SwayUniforms::of(&gust, 3.0, false);
        assert_eq!((off.wind.z, off.wind.w, off.time.y), (0.0, 0.0, 0.0));
    }
}
