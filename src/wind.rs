//! The wind: one direction everywhere, always (from `FROM`), and a gust level rising and
//! falling over seconds (`Wind::gust`). Local to each game and only seen and heard (two
//! players may have different gusts): nothing goes to the server. The ambience's wind and
//! rustle follow the same gust (`audio::ambience`).
//!
//! The trees sway in it (`SwayMaterial`, `shaders/sway.wesl`): every vertex of a chunk's
//! trees (`trees::TreeMesh`) is moved downwind in the vertex shader, by its height on its
//! tree squared (trunk feet never move), leaning with the gust, swinging to and fro at
//! the tree's own pace and shaking a little on top; the shadows (the prepass shader is
//! the same) move with them. The normals stay as they are (flat shading; the bend is
//! small).
//!
//! Nothing on the CPU a frame: the shaders take the time from bevy's `globals.time`, and
//! the gust as told (`Told`): eased from what they showed to the gust then over
//! `TOLD_EVERY`, told again once that's over. So the trees' and crops' materials are
//! written only that often (a material written makes bevy prepare every mesh using it
//! again: some hundreds of chunks' trees), and the shown gust is the wind's
//! `TOLD_EVERY` late (straight lines between the times it was told).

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
/// How often the materials are told the gust (s): each time they ease towards it over
/// this long. Well under the gust's own pace (`SMOOTHING`, `GUSTS`), so the ease looks
/// as the gust did; at 60 fps one frame in 30 prepares the trees' meshes again.
pub const TOLD_EVERY: f32 = 0.5;

pub struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/sway.wesl");
        app.add_plugins(MaterialPlugin::<SwayMaterial>::default())
            .init_resource::<Wind>()
            .init_resource::<Told>()
            .add_systems(Startup, setup)
            .add_systems(Update, blow)
            .add_systems(PostUpdate, (tell, sway).chain());
    }
}

/// A value the shaders ease from `from` to `to` (linearly) between the times `start` and
/// `end` (s, bevy's time wrapped, `Time::elapsed_secs_wrapped`: the shaders'
/// `globals.time`), holding `to` after.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eased {
    pub from: f32,
    pub to: f32,
    pub start: f32,
    pub end: f32,
}

impl Eased {
    /// `value` from `now` on, at once.
    pub fn held(value: f32, now: f32) -> Self {
        Self {
            from: value,
            to: value,
            start: now,
            end: now + TOLD_EVERY,
        }
    }

    /// The value at `now`, as the shaders work it out.
    pub fn at(&self, now: f32) -> f32 {
        let k = ((now - self.start) / (self.end - self.start)).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * k
    }

    /// The same, or once bevy's time has wrapped (its start lies ahead) held where it went,
    /// to be told so: else it would show `from` until the time comes past its start again.
    pub fn after_wrap(self, now: f32) -> Self {
        if now < self.start {
            Self::held(self.to, now)
        } else {
            self
        }
    }

    /// Whether to tell it again: its ease is over (or the time wrapped).
    pub fn due(&self, now: f32) -> bool {
        now >= self.end || now < self.start
    }

    /// From what it shows at `now` towards `to`, over `TOLD_EVERY`.
    pub fn towards(&self, now: f32, to: f32) -> Self {
        Self {
            from: self.at(now),
            ..Self::held(to, now)
        }
    }

    /// For a uniform: from, to, start, end.
    pub fn to_vec4(self) -> Vec4 {
        Vec4::new(self.from, self.to, self.start, self.end)
    }

    /// From a uniform (`to_vec4`).
    pub fn from_vec4(told: Vec4) -> Self {
        Self {
            from: told.x,
            to: told.y,
            start: told.z,
            end: told.w,
        }
    }
}

/// The gust as the materials were last told it (`None` before the first frame); changed
/// (bevy's change detection) only when told again, every `TOLD_EVERY`.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Told(pub Option<Eased>);

/// Tells the gust anew once the last ease is over, towards the gust now: so the shown
/// gust is the wind's `TOLD_EVERY` late, joined by straight lines between the times it
/// was told. (Aimed ahead, carried on as it went since last told, it strayed further: the
/// gust is too rough over half a second to foresee.)
pub fn tell(time: Res<Time>, wind: Res<Wind>, mut told: ResMut<Told>) {
    let now = time.elapsed_secs_wrapped();
    let gust = wind.gust.clamp(0.0, 1.0);
    match told.0 {
        None => told.0 = Some(Eased::held(gust, now)),
        Some(eased) if eased.due(now) => told.0 = Some(eased.towards(now, gust)),
        Some(_) => {}
    }
}

pub type SwayMaterial = ExtendedMaterial<StandardMaterial, Sway>;

/// The one material every chunk's trees share.
#[derive(Resource)]
pub struct TreeMaterial(pub Handle<SwayMaterial>);

/// What the shader is told (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct SwayUniforms {
    /// Which way it blows (x, y: the map's x and z), the shake in a full gust (z, share of
    /// a tree's reach).
    pub wind: Vec4,
    /// The lean in a lull and in a full gust (x, y), the swing likewise (z, w; shares of
    /// a tree's reach).
    pub reach: Vec4,
    /// The gust (0..1) as told (`Eased::to_vec4`).
    pub gust: Vec4,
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
    /// For the gust as told; still where the trees don't move.
    pub fn of(told: Eased, moving: bool) -> Self {
        let to = Wind::toward();
        let k = if moving { 1.0 } else { 0.0 };
        Self {
            wind: Vec4::new(to.x, to.y, SHAKE * k, 0.0),
            reach: Vec4::new(LEAN.0, LEAN.1, SWING.0, SWING.1) * k,
            gust: told.to_vec4(),
        }
    }

    /// The lean, swing and shake at `now` (shares of a tree's reach), as the shader works
    /// them out.
    pub fn at(&self, now: f32) -> (f32, f32, f32) {
        let k = ((now - self.gust.z) / (self.gust.w - self.gust.z)).clamp(0.0, 1.0);
        let g = self.gust.x + (self.gust.y - self.gust.x) * k;
        let mix = |lull: f32, gust: f32| lull + (gust - lull) * g;
        (
            mix(self.reach.x, self.reach.y),
            mix(self.reach.z, self.reach.w),
            self.wind.z * g,
        )
    }
}

/// Tells the trees' material the gust when it's told anew (still with the setting off):
/// written only then.
fn sway(
    told: Res<Told>,
    graphics: Option<Res<crate::graphics::Graphics>>,
    material: Option<Res<TreeMaterial>>,
    mut materials: ResMut<Assets<SwayMaterial>>,
) {
    let (Some(material), Some(eased)) = (material, told.0) else {
        return;
    };
    let moving = graphics.is_none_or(|g| g.trees_sway);
    let uniforms = SwayUniforms::of(eased, moving);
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
        let (lull, gust) = (Eased::held(0.0, 3.0), Eased::held(1.0, 3.0));
        let (a, b) = (
            SwayUniforms::of(lull, true).at(3.0),
            SwayUniforms::of(gust, true).at(3.0),
        );
        assert!(b.0 > 3.0 * a.0 && b.1 > 2.0 * a.1 && b.2 > a.2);
        // At most 1.1 of a tree's reach.
        assert!(b.0 + b.1 + b.2 <= 1.1 + 1e-5);
        assert_eq!(SwayUniforms::of(gust, false).at(3.0), (0.0, 0.0, 0.0));
    }

    /// Told every `TOLD_EVERY`, the gust the shaders show follows the wind's smoothly
    /// (never jumping, the wind's `TOLD_EVERY` late but for the straight lines between), and
    /// the trees' material is written only when told, not every frame.
    #[test]
    fn the_gust_is_told_rarely_and_shown_smoothly() {
        let mut app = App::new();
        let dt = 1.0 / 60.0;
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f32(dt),
            ))
            .init_asset::<SwayMaterial>()
            .init_resource::<Wind>()
            .init_resource::<Told>()
            .add_systems(Startup, setup)
            .add_systems(Update, blow)
            .add_systems(PostUpdate, (tell, sway).chain());
        app.update();
        let handle = app.world().resource::<TreeMaterial>().0.clone();
        let mut written = 0;
        let mut last_version = None;
        let (mut jump, mut off) = (0.0f32, 0.0f32);
        let mut shown_before: Option<f32> = None;
        // The wind's gust over the last `TOLD_EVERY`, oldest first.
        let late = (TOLD_EVERY / dt).round() as usize;
        let mut gusts = std::collections::VecDeque::new();
        let seconds = 60.0;
        for _ in 0..(seconds / dt) as usize {
            app.update();
            let world = app.world();
            let now = world.resource::<Time>().elapsed_secs_wrapped();
            let uniforms = world
                .resource::<Assets<SwayMaterial>>()
                .get(&handle)
                .unwrap()
                .extension
                .uniforms;
            if last_version != Some(uniforms) {
                written += 1;
                last_version = Some(uniforms);
            }
            let k = ((now - uniforms.gust.z) / (uniforms.gust.w - uniforms.gust.z)).clamp(0.0, 1.0);
            let shown = uniforms.gust.x + (uniforms.gust.y - uniforms.gust.x) * k;
            if let Some(before) = shown_before {
                jump = jump.max((shown - before).abs());
            }
            shown_before = Some(shown);
            gusts.push_back(world.resource::<Wind>().gust);
            if gusts.len() > late + 1 {
                gusts.pop_front();
                off = off.max((shown - gusts[0]).abs());
            }
        }
        println!(
            "written {written} times in {seconds} s, at most {jump:.4} a frame, \
             {off:.3} off the wind's gust {TOLD_EVERY} s before"
        );
        let most = (seconds / TOLD_EVERY) as usize + 2;
        assert!(written <= most, "{written} > {most}");
        assert!(jump < 0.02, "{jump}");
        assert!(off < 0.05, "{off}");
    }
}
