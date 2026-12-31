//! The graphics settings (central menu, Settings, Graphics), kept in
//! `~/.config/car-sim/settings/graphics.cfg`: shadows, antialiasing and how far the land
//! is seen, the 3D view's resolution; natively also vsync and a frame rate limit, and
//! whether the frame rate is shown (these three are on the menu's Display screen).
//!
//! The render resolution (one setting, done the cheapest way on each platform):
//!
//! - Natively the 3D camera draws at the window's size times it (its target is an image
//!   of that size, never written: `backdrop` scales its picture up to the window with
//!   egui's menus, which egui draws at the window's size on a camera of its own, so they
//!   stay sharp). The image's scale factor keeps the 3D camera's logical size the
//!   window's, so `world_to_viewport` gives window points.
//! - On the web the whole canvas has fewer pixels and the browser scales it up to the
//!   page (the menus softer too, the same size): the canvas's box is the percentage of the
//!   page's, scaled up by a CSS transform, and the window's scale factor is overridden to
//!   its pixels over the page's points, so bevy's and egui's logical sizes stay the
//!   page's. The browser gives the pointer in the canvas's own (untransformed) box, so it
//!   lands right. The 3D camera draws straight into the canvas with egui on it: no image
//!   and no compose pass (`size_canvas`, `egui_on_view`).
//!
//! Post-processing (`grade`): a colour grade for the time of day, which can be switched
//! off (one full-screen pass, for slow GPUs and some browsers).
//!
//! Motion blur (off by default, user's decision): bevy's `MotionBlur` on the 3D camera,
//! which adds the motion vector prepass. Blended things (water, smoke, name tags, ghost
//! cars) write no motion vectors, so they take the blur of what's behind them. A frame
//! the camera is put somewhere (a view changed, a rescue, a shop) isn't blurred
//! (`skip_cuts`). In the browser (WebGL 2) only without MSAA (`Blur::drawn`).
//!
//! The web starts on the quick settings, native on the nice ones. Only the
//! driving apps have them; the editors always draw at the nicest.

use bevy::anti_alias::fxaa::Fxaa;
use bevy::camera::visibility::VisibilityRange;
#[cfg(not(target_arch = "wasm32"))]
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::prepass::MotionVectorPrepass;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy};
#[cfg(not(target_arch = "wasm32"))]
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::window::PrimaryWindow;
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiPrimaryContextPass, PrimaryEguiContext, egui,
};

use crate::car::SETTINGS;

pub struct GraphicsPlugin;

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(target_arch = "wasm32"))]
        app.add_plugins((
            crate::backdrop::BackdropPlugin,
            crate::contact::ContactPlugin,
        ))
        .add_systems(Startup, setup)
        .add_systems(Update, size_view);
        #[cfg(target_arch = "wasm32")]
        app.add_observer(egui_on_view)
            .add_systems(Update, size_canvas);
        app.insert_resource(Graphics::load())
            .insert_resource(RenderErrorHandler(forget_on_render_error))
            // egui goes on the camera `setup` makes (on the web the 3D camera,
            // `egui_on_view`), not on the first one there is.
            .insert_resource(EguiGlobalSettings {
                auto_create_primary_context: false,
                ..default()
            })
            .add_plugins((
                crate::grade::GradePlugin,
                crate::weather::look::WeatherLookPlugin,
            ))
            .add_systems(
                EguiPrimaryContextPass,
                frame_rate.run_if(|graphics: Res<Graphics>| graphics.show_fps),
            )
            .add_systems(PostUpdate, (apply, save, refog))
            .add_systems(
                PostUpdate,
                skip_cuts.after(bevy::transform::TransformSystems::Propagate),
            );
        #[cfg(not(target_arch = "wasm32"))]
        app.add_plugins(crate::pacing::PacingPlugin)
            .add_systems(PostUpdate, present)
            .add_systems(First, limit_frame_rate.before(bevy::time::TimeSystems));
    }
}

/// The sun's shadows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shadows {
    Off,
    /// One cascade of 1024² to 60 m.
    Low,
    /// Two cascades of 2048² to 80 m.
    Medium,
    /// Three cascades of 2048² to 120 m.
    High,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Antialiasing {
    Off,
    /// A cheap pass over the finished picture.
    Fxaa,
    /// 4× multisampling: smoother edges, much more memory traffic.
    Msaa,
}

/// How far the land is seen (the fog's end) and loaded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewDistance {
    Near,
    Far,
}

impl ViewDistance {
    /// Where the fog starts and ends (m).
    pub fn fog(self) -> (f32, f32) {
        match self {
            Self::Near => (120.0, 320.0),
            Self::Far => (180.0, 480.0),
        }
    }

    /// Chunks whose centre is within the first distance of the camera are loaded (the
    /// fog's end plus half a chunk diagonal), dropped beyond the second (a little
    /// further out, so they don't flicker in and out at the edge).
    pub fn reach(self) -> (f32, f32) {
        let end = self.fog().1;
        (end + 80.0, end + 180.0)
    }
}

/// How far past the fog's end something `EndsInFog` is still drawn (m, from the middle
/// of its bounds): beyond, every pixel of it would be the fog's colour.
const PAST_FOG: f32 = 10.0;

/// Something drawn only to a little past the fog's end (`PAST_FOG`): every mesh of a car,
/// the traffic lights. Its `VisibilityRange` follows the view distance (`refog`), so
/// what's all fog costs nothing: not drawn, not in the shadows (a range is the camera's,
/// the shadows' too), not posed.
#[derive(Component)]
pub struct EndsInFog;

impl EndsInFog {
    /// The range for the view distance in `graphics` (the far one without settings).
    pub fn range(graphics: Option<&Graphics>) -> VisibilityRange {
        let end = graphics.map_or(ViewDistance::Far, |g| g.view).fog().1 + PAST_FOG;
        VisibilityRange {
            use_aabb: true,
            ..VisibilityRange::abrupt(0.0, end)
        }
    }

    /// The marker with its range, to spawn with.
    pub fn with(graphics: Option<&Graphics>) -> (Self, VisibilityRange) {
        (Self, Self::range(graphics))
    }
}

/// Everything `EndsInFog` takes the view distance's range when it changes.
fn refog(graphics: Res<Graphics>, mut ranges: Query<&mut VisibilityRange, With<EndsInFog>>) {
    if !graphics.is_changed() {
        return;
    }
    let range = EndsInFog::range(Some(&graphics));
    for mut had in &mut ranges {
        had.set_if_neq(range.clone());
    }
}
/// How much the tires throw up: smoke, dust, mud (`spray`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Particles {
    Off,
    Low,
    High,
}

impl Particles {
    pub const ALL: [Self; 3] = [Self::Off, Self::Low, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::High => "High",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
        }
    }
}

/// Motion blur: how long the shutter is open, as a share of a frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blur {
    Off,
    Low,
    High,
}

impl Blur {
    pub const ALL: [Self; 3] = [Self::Off, Self::Low, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::High => "High",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::High => "high",
        }
    }

    /// Bevy's settings for it (none: off).
    fn motion_blur(self) -> Option<MotionBlur> {
        let (shutter_angle, samples) = match self {
            Self::Off => return None,
            Self::Low => (0.35, 2),
            Self::High => (0.75, 3),
        };
        Some(MotionBlur {
            shutter_angle,
            samples,
        })
    }

    /// Whether it's drawn with that antialiasing: WebGL 2 can't read a multisampled depth
    /// texture, so in the browser not with MSAA.
    pub fn drawn(self, antialiasing: Antialiasing) -> bool {
        self != Self::Off && !(cfg!(target_arch = "wasm32") && antialiasing == Antialiasing::Msaa)
    }
}

/// How much of the houses is drawn (`buildings`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Buildings {
    /// Walls, roofs, colours and the kinds' shapes (towers, barns), windows as glass.
    Simple,
    /// Within `DETAILED_RANGE` also frames, doors, shutters, chimneys, dormers, beams.
    Detailed,
}

impl Buildings {
    pub const ALL: [Self; 2] = [Self::Simple, Self::Detailed];

    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Detailed => "Detailed",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Detailed => "detailed",
        }
    }
}

/// How much of the crops in the fields is drawn (`crops`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Crops {
    /// The fields' ground colour only.
    Off,
    /// A canopy over the fields of grain and green crop, waving in the wind.
    Canopy,
    /// The canopy and near the camera blades and ears sticking out of it.
    Tufts,
}

impl Crops {
    pub const ALL: [Self; 3] = [Self::Off, Self::Canopy, Self::Tufts];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Canopy => "Canopy",
            Self::Tufts => "Canopy and tufts",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Canopy => "canopy",
            Self::Tufts => "tufts",
        }
    }
}

/// How the trees are drawn (`trees`): today's few flat faces (the only ones in the browser),
/// or ready-made ones the GPU places (`trees::placed`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trees {
    /// A cone or a round crown on a trunk.
    Simple,
    /// Clumpy crowns in flat faces near the camera.
    Detailed,
    /// Branches and leaves near the camera, soft crowns farther away.
    Leafy,
}

impl Trees {
    pub const ALL: [Self; 3] = [Self::Simple, Self::Detailed, Self::Leafy];

    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Detailed => "Detailed",
            Self::Leafy => "Leafy",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Detailed => "detailed",
            Self::Leafy => "leafy",
        }
    }
}

/// Which mirrors show the world (`mirrors`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mirrors {
    Off,
    /// The interior rear-view mirror only.
    RearView,
    /// The door mirrors too.
    All,
}

impl Mirrors {
    pub const ALL: [Self; 3] = [Self::Off, Self::RearView, Self::All];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::RearView => "Rear-view only",
            Self::All => "All",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::RearView => "rear-view",
            Self::All => "all",
        }
    }
}

/// How sharp the mirrors' pictures are: pixels along a glass's longer side.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MirrorResolution {
    Low,
    Medium,
    High,
}

impl MirrorResolution {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// Pixels along a glass's longer side.
    pub fn pixels(self) -> u32 {
        match self {
            Self::Low => 256,
            Self::Medium => 512,
            Self::High => 1024,
        }
    }
}

/// The graphics presets: each sets everything that costs frames (shadows, antialiasing,
/// view distance, resolution, post-processing, tire smoke, buildings, water, crops, trees
/// and their swaying, the ground's detail, foliage, contact shading, car reflections, mirrors), none of what's taste (vsync, the frame rate limit and showing it, motion
/// blur).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Lowest,
    Low,
    Medium,
    High,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Lowest, Self::Low, Self::Medium, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Lowest => "Lowest",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    /// `graphics` with what the preset sets set so.
    pub fn applied(self, graphics: Graphics) -> Graphics {
        let (shadows, antialiasing, view, resolution) = match self {
            Self::Lowest => (
                Shadows::Off,
                Antialiasing::Off,
                ViewDistance::Near,
                Some(50),
            ),
            Self::Low => (Shadows::Low, Antialiasing::Fxaa, ViewDistance::Near, None),
            Self::Medium => (
                Shadows::Medium,
                Antialiasing::Fxaa,
                ViewDistance::Far,
                Some(100),
            ),
            Self::High => (
                Shadows::High,
                Antialiasing::Msaa,
                ViewDistance::Far,
                Some(100),
            ),
        };
        let (post, particles, buildings, water, crops, trees_sway) = match self {
            Self::Lowest => (
                false,
                Particles::Off,
                Buildings::Simple,
                Buildings::Simple,
                Crops::Off,
                false,
            ),
            Self::Low => (
                false,
                Particles::Low,
                Buildings::Simple,
                Buildings::Simple,
                Crops::Canopy,
                true,
            ),
            Self::Medium => (
                true,
                Particles::Low,
                Buildings::Detailed,
                Buildings::Simple,
                Crops::Canopy,
                true,
            ),
            Self::High => (
                true,
                Particles::High,
                Buildings::Detailed,
                Buildings::Detailed,
                Crops::Tufts,
                true,
            ),
        };
        let trees = match self {
            Self::Lowest | Self::Low => Trees::Simple,
            Self::Medium => Trees::Detailed,
            Self::High => Trees::Leafy,
        };
        let contact = matches!(self, Self::Medium | Self::High);
        let car_reflections = matches!(self, Self::Medium | Self::High);
        let ground = matches!(self, Self::Medium | Self::High);
        let foliage = self == Self::High;
        let (mirrors, mirror_resolution) = match self {
            Self::Lowest | Self::Low => (Mirrors::Off, MirrorResolution::Low),
            Self::Medium => (Mirrors::All, MirrorResolution::Low),
            Self::High => (Mirrors::All, MirrorResolution::Medium),
        };
        Graphics {
            shadows,
            antialiasing,
            view,
            resolution,
            post,
            contact,
            car_reflections,
            mirrors,
            mirror_resolution,
            mirror_limit: true,
            particles,
            buildings,
            water,
            crops,
            trees,
            trees_sway,
            ground,
            foliage,
            ..graphics
        }
    }

    /// The preset `graphics` are at, if any (else they're custom).
    pub fn of(graphics: &Graphics) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|preset| preset.applied(*graphics) == *graphics)
    }
}

/// The frame rate limits offered (frames per second; none: as fast as it goes).
pub const FRAME_CAPS: [Option<u32>; 6] = [None, Some(30), Some(60), Some(90), Some(120), Some(144)];

/// The render resolutions offered (% of the window's pixels each way; none: by the
/// display, `by_display`).
pub const RESOLUTIONS: [Option<u32>; 4] = [None, Some(50), Some(75), Some(100)];

/// The render resolution "by the display": 75 % on a high-density one (scale factor 1.5
/// or more), else 100 %.
pub fn by_display(scale_factor: f32) -> u32 {
    if scale_factor >= 1.5 { 75 } else { 100 }
}

/// The render resolution in this window (%): the setting, or by the display's own scale
/// factor (not an override, which on the web follows the setting).
fn percent(graphics: &Graphics, window: &Window) -> u32 {
    (graphics.resolution).unwrap_or_else(|| by_display(window.resolution.base_scale_factor()))
}

/// The window's size in the display's pixels: its physical size, unless its scale factor
/// is overridden (on the web, by the render resolution: the canvas has fewer pixels than
/// the display shows it with).
pub fn display_pixels(window: &Window) -> Vec2 {
    match window.resolution.scale_factor_override() {
        None => window.physical_size().as_vec2(),
        Some(_) => window.size() * window.resolution.base_scale_factor(),
    }
}

/// The graphics settings.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Graphics {
    pub shadows: Shadows,
    pub antialiasing: Antialiasing,
    pub view: ViewDistance,
    /// The render resolution (% of the window's pixels each way: natively the 3D view's,
    /// on the web the whole canvas's); none: by the display (`by_display`).
    pub resolution: Option<u32>,
    /// Native only (the browser paces the page itself): wait for the display's refresh.
    pub vsync: bool,
    /// Native only: at most this many frames per second.
    pub frame_cap: Option<u32>,
    /// The frames per second and the frame time, top right.
    pub show_fps: bool,
    /// The colour grade pass (`grade`).
    pub post: bool,
    /// Native only (WebGL 2 can't read a multisampled depth): a soft darkening where things meet
    /// (`contact`).
    pub contact: bool,
    /// The cars' paint and glass mirror a calculated sky and land (`shaders/wet.wesl`).
    pub car_reflections: bool,
    /// Tire smoke, dust and mud, spray, and the rain's drops (`weather::rain`).
    pub particles: Particles,
    /// Houses simple or detailed near the camera.
    pub buildings: Buildings,
    /// The water's surface (`water`), at the same two levels: detailed has every ripple
    /// layer and the sun's glint, simple fewer layers and no glint.
    pub water: Buildings,
    /// Native only (WebGL 2 has no storage buffers: today's trees there): how the trees are
    /// drawn.
    pub trees: Trees,
    /// The trees sway in the wind (`wind`); off they stand still.
    pub trees_sway: bool,
    /// The ground in detail by its use: furrows, mown lawns, a wood's litter
    /// (`terrain::detail`, `shaders/ground.wesl`).
    pub ground: bool,
    /// Low plants on the ground round the eye: grass, flowers, ferns (`scenery::foliage`).
    /// Not on the web, which can't draw them.
    pub foliage: bool,
    /// The crops in the fields (`crops`).
    pub crops: Crops,
    /// Motion blur (taste: no preset sets it, user's decision).
    pub motion_blur: Blur,
    /// Which mirrors show the world from the driver's seat, and how sharp.
    pub mirrors: Mirrors,
    pub mirror_resolution: MirrorResolution,
    /// The mirrors take turns, each drawn at least 30 times a second (`mirrors`), instead
    /// of every one every frame.
    pub mirror_limit: bool,
}

impl Default for Graphics {
    /// Low on the web, High natively.
    fn default() -> Self {
        if cfg!(target_arch = "wasm32") {
            Preset::Low.applied(Self::NICEST)
        } else {
            Self::NICEST
        }
    }
}

impl Graphics {
    /// What the editors draw with, and native's default: the High preset.
    pub const NICEST: Self = Self {
        shadows: Shadows::High,
        antialiasing: Antialiasing::Msaa,
        view: ViewDistance::Far,
        resolution: Some(100),
        vsync: true,
        frame_cap: None,
        show_fps: false,
        post: true,
        contact: true,
        car_reflections: true,
        particles: Particles::High,
        buildings: Buildings::Detailed,
        water: Buildings::Detailed,
        trees: Trees::Leafy,
        trees_sway: true,
        ground: true,
        foliage: true,
        crops: Crops::Tufts,
        motion_blur: Blur::Off,
        mirrors: Mirrors::All,
        mirror_resolution: MirrorResolution::Medium,
        mirror_limit: true,
    };

    fn load() -> Self {
        Self::parse(&SETTINGS.load("graphics").unwrap_or_default())
    }

    /// Reads the settings file over the defaults, skipping what it doesn't know.
    fn parse(text: &str) -> Self {
        let mut graphics = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            match (key, value.trim()) {
                ("shadows", "off") => graphics.shadows = Shadows::Off,
                ("shadows", "low") => graphics.shadows = Shadows::Low,
                ("shadows", "medium") => graphics.shadows = Shadows::Medium,
                ("shadows", "high") => graphics.shadows = Shadows::High,
                ("antialiasing", "off") => graphics.antialiasing = Antialiasing::Off,
                ("antialiasing", "fxaa") => graphics.antialiasing = Antialiasing::Fxaa,
                ("antialiasing", "msaa") => graphics.antialiasing = Antialiasing::Msaa,
                ("view", "near") => graphics.view = ViewDistance::Near,
                ("view", "far") => graphics.view = ViewDistance::Far,
                ("resolution", "display") => graphics.resolution = None,
                ("resolution", percent) => {
                    if let Ok(percent) = percent.parse()
                        && RESOLUTIONS.contains(&Some(percent))
                    {
                        graphics.resolution = Some(percent);
                    }
                }
                ("post", "on") => graphics.post = true,
                ("post", "off") => graphics.post = false,
                ("contact", "on") => graphics.contact = true,
                ("contact", "off") => graphics.contact = false,
                ("car_reflections", "on") => graphics.car_reflections = true,
                ("car_reflections", "off") => graphics.car_reflections = false,
                ("particles", key) => {
                    if let Some(&p) = Particles::ALL.iter().find(|p| p.key() == key) {
                        graphics.particles = p;
                    }
                }
                ("buildings", key) => {
                    if let Some(&b) = Buildings::ALL.iter().find(|b| b.key() == key) {
                        graphics.buildings = b;
                    }
                }
                ("water", key) => {
                    if let Some(&w) = Buildings::ALL.iter().find(|w| w.key() == key) {
                        graphics.water = w;
                    }
                }
                ("crops", key) => {
                    if let Some(&c) = Crops::ALL.iter().find(|c| c.key() == key) {
                        graphics.crops = c;
                    }
                }
                ("trees", key) => {
                    if let Some(&t) = Trees::ALL.iter().find(|t| t.key() == key) {
                        graphics.trees = t;
                    }
                }
                ("motion_blur", key) => {
                    if let Some(&b) = Blur::ALL.iter().find(|b| b.key() == key) {
                        graphics.motion_blur = b;
                    }
                }
                ("mirrors", key) => {
                    if let Some(&m) = Mirrors::ALL.iter().find(|m| m.key() == key) {
                        graphics.mirrors = m;
                    }
                }
                ("mirror_resolution", key) => {
                    if let Some(&r) = MirrorResolution::ALL.iter().find(|r| r.key() == key) {
                        graphics.mirror_resolution = r;
                    }
                }
                ("mirror_limit", "on") => graphics.mirror_limit = true,
                ("mirror_limit", "off") => graphics.mirror_limit = false,
                ("trees_sway", "on") => graphics.trees_sway = true,
                ("trees_sway", "off") => graphics.trees_sway = false,
                ("ground", "on") => graphics.ground = true,
                ("ground", "off") => graphics.ground = false,
                ("foliage", "on") => graphics.foliage = true,
                ("foliage", "off") => graphics.foliage = false,
                ("vsync", "on") => graphics.vsync = true,
                ("vsync", "off") => graphics.vsync = false,
                ("fps", "on") => graphics.show_fps = true,
                ("fps", "off") => graphics.show_fps = false,
                ("frame_cap", "off") => graphics.frame_cap = None,
                ("frame_cap", fps) => {
                    if let Ok(fps) = fps.parse()
                        && FRAME_CAPS.contains(&Some(fps))
                    {
                        graphics.frame_cap = Some(fps);
                    }
                }
                _ => {}
            }
        }
        graphics
    }

    /// These settings with the lines of a settings file over them (`key value`, as
    /// `graphics.cfg`; what isn't known is skipped).
    pub fn with(&self, lines: &str) -> Self {
        Self::parse(&format!("{}{lines}", self.text()))
    }

    fn text(&self) -> String {
        let shadows = match self.shadows {
            Shadows::Off => "off",
            Shadows::Low => "low",
            Shadows::Medium => "medium",
            Shadows::High => "high",
        };
        let antialiasing = match self.antialiasing {
            Antialiasing::Off => "off",
            Antialiasing::Fxaa => "fxaa",
            Antialiasing::Msaa => "msaa",
        };
        let view = match self.view {
            ViewDistance::Near => "near",
            ViewDistance::Far => "far",
        };
        let vsync = if self.vsync { "on" } else { "off" };
        let fps = if self.show_fps { "on" } else { "off" };
        let post = if self.post { "on" } else { "off" };
        let contact = if self.contact { "on" } else { "off" };
        let car_reflections = if self.car_reflections { "on" } else { "off" };
        let particles = self.particles.key();
        let buildings = self.buildings.key();
        let water = self.water.key();
        let sway = if self.trees_sway { "on" } else { "off" };
        let trees = self.trees.key();
        let ground = if self.ground { "on" } else { "off" };
        let foliage = if self.foliage { "on" } else { "off" };
        let crops = self.crops.key();
        let blur = self.motion_blur.key();
        let mirrors = self.mirrors.key();
        let mirror_resolution = self.mirror_resolution.key();
        let mirror_limit = if self.mirror_limit { "on" } else { "off" };
        let cap = self.frame_cap.map_or("off".into(), |fps| fps.to_string());
        let resolution = self.resolution.map_or("display".into(), |p| p.to_string());
        format!(
            "shadows {shadows}\nantialiasing {antialiasing}\nview {view}\nresolution {resolution}\n\
             vsync {vsync}\nframe_cap {cap}\nfps {fps}\npost {post}\n\
             contact {contact}\ncar_reflections {car_reflections}\nparticles {particles}\nbuildings {buildings}\n\
             water {water}\ntrees {trees}\ntrees_sway {sway}\nground {ground}\nfoliage {foliage}\ncrops {crops}\nmotion_blur {blur}\n\
             mirrors {mirrors}\nmirror_resolution {mirror_resolution}\n\
             mirror_limit {mirror_limit}\n"
        )
    }
}

/// The refresh rate of the display our window is on, for `aimed`.
#[derive(bevy::ecs::system::SystemParam)]
pub struct DisplayRate<'w, 's> {
    windows: Query<'w, 's, &'static bevy::window::OnMonitor, With<PrimaryWindow>>,
    monitors: Query<'w, 's, &'static bevy::window::Monitor>,
}

impl DisplayRate<'_, '_> {
    /// The frame rate the game runs at when it keeps up (`aimed_rate`).
    pub fn aimed(&self, graphics: &Graphics) -> Option<f32> {
        let on = self.windows.single().ok();
        let refresh = on
            .and_then(|on| self.monitors.get(on.0).ok())
            .and_then(|monitor| monitor.refresh_rate_millihertz)
            .map(|rate| rate as f32 / 1000.0);
        aimed_rate(graphics, refresh)
    }
}

/// The frame rate the settings aim at (frames a second): the limit or, with vsync, the
/// display's `refresh` rate, the lower of the two. None if neither is known, as on the web,
/// where the browser paces the page and doesn't say how fast.
fn aimed_rate(graphics: &Graphics, refresh: Option<f32>) -> Option<f32> {
    let refresh = refresh.filter(|&rate| graphics.vsync && rate > 0.0);
    let limit = graphics.frame_cap.map(|fps| fps as f32);
    match (limit, refresh) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The 3D camera's target: an image of the 3D view's size (never written, see the
/// module's header).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource)]
struct View {
    image: Handle<Image>,
}

/// The camera egui draws with (the window's only one: its menus over a transparent
/// picture, which `backdrop` puts over the 3D view onto the window, in place of bevy's
/// copy), and the image for the 3D view.
#[cfg(not(target_arch = "wasm32"))]
fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        Msaa::Off,
        PrimaryEguiContext,
        crate::backdrop::Menus,
    ));
    let image = Image::new_target_texture(1, 1, TextureFormat::Rgba8UnormSrgb, None);
    commands.insert_resource(View {
        image: images.add(image),
    });
}

/// Keeps the 3D view's image the window's size times the resolution and the 3D camera
/// drawing at its size, its picture left for `backdrop`.
#[cfg(not(target_arch = "wasm32"))]
fn size_view(
    mut commands: Commands,
    graphics: Res<Graphics>,
    view: Res<View>,
    mut images: ResMut<Assets<Image>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(Entity, &RenderTarget), With<crate::camera::ChaseCamera>>,
) -> Result {
    let Ok(window) = windows.single() else {
        return Ok(());
    };
    let scale = percent(&graphics, window) as f32 / 100.0;
    let size = UVec2::new(
        window.resolution.physical_width(),
        window.resolution.physical_height(),
    );
    let size = (size.as_vec2() * scale).round().as_uvec2().max(UVec2::ONE);
    let Some(image) = images.get(&view.image) else {
        return Ok(());
    };
    if image.size() != size {
        images.get_mut(&view.image).unwrap().resize(Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        });
    }
    let target = RenderTarget::Image(ImageRenderTarget {
        handle: view.image.clone(),
        scale_factor: window.scale_factor() * scale,
    });
    for (entity, current) in &cameras {
        let same = matches!(
            (current, &target),
            (RenderTarget::Image(a), RenderTarget::Image(b))
                if a.handle == b.handle && a.scale_factor == b.scale_factor
        );
        if !same {
            commands
                .entity(entity)
                .insert((target.clone(), crate::backdrop::Scene3d));
        }
    }
    Ok(())
}

/// On the web egui draws on the 3D camera, from the start (as natively on its own).
#[cfg(target_arch = "wasm32")]
fn egui_on_view(add: On<Add<crate::camera::ChaseCamera>>, mut commands: Commands) {
    commands.entity(add.entity).insert(PrimaryEguiContext);
}

/// The web's render resolution (see the module's header): the canvas's box the percentage of the page's and scaled up to it, and the window's scale
/// factor its pixels over the page's points. Read from the canvas's box, not worked out,
/// so the window's logical size stays the page's while the canvas's new size is on its
/// way (the browser reports it a frame or so later); none where that's the display's own.
#[cfg(target_arch = "wasm32")]
fn size_canvas(graphics: Res<Graphics>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    use wasm_bindgen::JsCast;
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let canvas = (window.canvas.as_deref()).and_then(|selector| {
        web_sys::window()?
            .document()?
            .query_selector(selector)
            .ok()?
    });
    let Some(canvas) = canvas else {
        return;
    };
    let canvas: web_sys::HtmlElement = canvas.unchecked_into();
    let percent = percent(&graphics, &window);
    // (Checked every frame: bevy sets the canvas to 100 % as it makes the window.)
    let style = canvas.style();
    let size = format!("{percent}%");
    if style.get_property_value("width").ok().as_deref() != Some(size.as_str()) {
        let scale = match percent {
            100 => "none".to_string(),
            _ => format!("scale({})", 100.0 / percent as f64),
        };
        for (property, value) in [
            ("width", size.as_str()),
            ("height", size.as_str()),
            ("transform-origin", "0 0"),
            ("transform", scale.as_str()),
        ] {
            if let Err(e) = style.set_property(property, value) {
                warn!("Couldn't size the canvas ({property}): {e:?}");
            }
        }
    }
    let shown = canvas.get_bounding_client_rect().width();
    let pixels = window.resolution.physical_width();
    if shown < 1.0 || pixels == 0 {
        return;
    }
    let factor = (pixels as f64 / shown) as f32;
    let own = window.resolution.base_scale_factor();
    let factor = ((factor - own).abs() > 0.005 * own).then_some(factor);
    if window.resolution.scale_factor_override() != factor {
        window.resolution.set_scale_factor_override(factor);
    }
}

/// The sun's shadow settings for that quality (the shadow map's size goes in
/// `DirectionalLightShadowMap`). Each cascade draws every caster its box touches (a
/// chunk's casters are one mesh, so a whole chunk's), so a cascade fewer is a good part of
/// the shadow pass less. The first cascade holds the car (the chase camera is some 9 m
/// behind it) and the street round it, the last reaches as far as shadows are drawn; the
/// texels stay about as fine as with more cascades: a cascade's map spans its stretch of
/// the view, so the first's 12 or 15 m make about a centimetre a texel. WebGL 2 has only
/// one cascade, out to the whole distance.
pub fn cascades(shadows: Shadows) -> CascadeShadowConfig {
    let most = CascadeShadowConfigBuilder::default().num_cascades;
    let (num_cascades, first_cascade_far_bound, maximum_distance) = match shadows {
        Shadows::Low => (1, 60.0, 60.0),
        Shadows::Medium => (2, 15.0, 80.0),
        Shadows::Off | Shadows::High => (3, 12.0, 120.0),
    };
    CascadeShadowConfigBuilder {
        num_cascades: num_cascades.min(most),
        first_cascade_far_bound,
        maximum_distance,
        ..default()
    }
    .build()
}

fn shadow_map_size(shadows: Shadows) -> usize {
    match shadows {
        Shadows::Low => 1024,
        Shadows::Off | Shadows::Medium | Shadows::High => 2048,
    }
}

/// Puts the settings on the sun and the camera: when they change, and on whatever sun or
/// camera is new.
#[allow(clippy::type_complexity)]
fn apply(
    mut commands: Commands,
    graphics: Res<Graphics>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<(&mut DirectionalLight, &mut CascadeShadowConfig)>,
    cameras: Query<
        (Entity, Ref<Camera3d>, Option<&Fxaa>, Option<&MotionBlur>),
        With<crate::camera::ChaseCamera>,
    >,
) {
    let changed = graphics.is_changed();
    let size = shadow_map_size(graphics.shadows);
    if shadow_map.size != size {
        shadow_map.size = size;
    }
    for (mut light, mut config) in &mut suns {
        if changed || light.is_added() {
            light.shadow_maps_enabled = graphics.shadows != Shadows::Off;
            *config = cascades(graphics.shadows);
        }
    }
    for (entity, added, fxaa, blur) in &cameras {
        if !(changed || added.is_added()) {
            continue;
        }
        let msaa = match graphics.antialiasing {
            Antialiasing::Msaa => Msaa::Sample4,
            Antialiasing::Off | Antialiasing::Fxaa => Msaa::Off,
        };
        let mut camera = commands.entity(entity);
        camera.insert(msaa);
        match (graphics.antialiasing, fxaa.is_some()) {
            (Antialiasing::Fxaa, false) => {
                camera.insert(Fxaa::default());
            }
            (Antialiasing::Off | Antialiasing::Msaa, true) => {
                camera.remove::<Fxaa>();
            }
            _ => {}
        }
        let wanted = graphics.motion_blur;
        match (wanted.drawn(graphics.antialiasing), blur.is_some()) {
            (true, _) => {
                camera.insert(wanted.motion_blur().unwrap());
            }
            // Its prepass goes too, so off costs nothing.
            (false, true) => {
                camera.remove::<(MotionBlur, MotionVectorPrepass)>();
            }
            (false, false) => {}
        }
    }
}

/// How far the camera may move in a frame before it counts as put somewhere (m: this
/// much plus `CUT_SPEED` times the frame's time), and turn (radians, plus `CUT_TURN` a
/// second).
const CUT_MOVE: f32 = 1.0;
const CUT_SPEED: f32 = 150.0;
const CUT_ANGLE: f32 = 0.5;
const CUT_TURN: f32 = 6.0;

/// No motion blur in a frame the 3D camera was put somewhere (the driver's view or the
/// look back switched, a rescue, a shop's scene): the motion vectors would smear the whole
/// picture over the jump.
fn skip_cuts(
    graphics: Res<Graphics>,
    time: Res<Time<Real>>,
    mut cameras: Query<(&GlobalTransform, &mut MotionBlur), With<crate::camera::ChaseCamera>>,
    mut last: Local<Option<(Vec3, Quat)>>,
) {
    let Ok((transform, mut blur)) = cameras.single_mut() else {
        *last = None;
        return;
    };
    let (_, rotation, place) = transform.to_scale_rotation_translation();
    let dt = time.delta_secs();
    let cut = last.is_none_or(|(was, turned)| {
        was.distance(place) > CUT_MOVE + CUT_SPEED * dt
            || turned.angle_between(rotation) > CUT_ANGLE + CUT_TURN * dt
    });
    *last = Some((place, rotation));
    let Some(wanted) = graphics.motion_blur.motion_blur() else {
        return;
    };
    let shutter_angle = if cut { 0.0 } else { wanted.shutter_angle };
    if blur.shutter_angle != shutter_angle {
        blur.shutter_angle = shutter_angle;
    }
}

/// Vsync on the window, when it changes.
#[cfg(not(target_arch = "wasm32"))]
fn present(
    graphics: Res<Graphics>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    use bevy::window::PresentMode;
    let mode = if graphics.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    };
    for mut window in &mut windows {
        if window.present_mode != mode {
            window.present_mode = mode;
        }
    }
}

/// Holds each frame back until the limit's interval since the last one is over: at its
/// start, before the time is read, the input polled (the wheel, pads) and the steps run,
/// so what it shows is as fresh as can be. (Waited at the end of a frame, after
/// everything was worked out, it was shown that much later; the window's own events come
/// at the start of the frame either way.) The frame's place in the limit's grid goes to
/// `pacing`, which evens out when the frames are finished.
#[cfg(not(target_arch = "wasm32"))]
fn limit_frame_rate(
    graphics: Res<Graphics>,
    mut next: Local<Option<std::time::Instant>>,
    mut released: ResMut<crate::pacing::Released>,
) {
    use std::time::{Duration, Instant};
    let Some(fps) = graphics.frame_cap else {
        *next = None;
        released.0 = None;
        return;
    };
    let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
    let now = Instant::now();
    let early = next.and_then(|due| due.checked_duration_since(now));
    if let Some(early) = early {
        std::thread::sleep(early);
    }
    // From when this frame was due, so the rate holds on average, but never more than a
    // frame behind (after a slow frame it doesn't race to catch up).
    let now = Instant::now();
    let due = next.map_or(now, |due| due.max(now.checked_sub(interval).unwrap_or(now)));
    *next = Some(due + interval);
    released.0 = Some(crate::pacing::Slot {
        due,
        interval,
        held: early.is_some(),
    });
}

/// Where the frame rate sits: top right (the panel, 2, opens top left). The gizmos' map
/// position (`debug`) goes under it while it's shown.
pub const FPS_OFFSET: egui::Vec2 = egui::vec2(-12.0, 12.0);
/// How far down the next readout in the top right corner starts under the frame rate.
pub const FPS_HEIGHT: f32 = 26.0;

/// How often the frame rate shown is renewed (s): the average over that time, so it's
/// readable however fast the frames come.
const FPS_INTERVAL: f32 = 0.5;
/// How far back the 1 % low looks (s): long enough for a few slow frames to count.
const LOW_WINDOW: f32 = 2.0;

/// The last `LOW_WINDOW` of frame times (s, oldest first), how many of them came since
/// the readout was last renewed, and what's shown.
#[derive(Default)]
struct FrameTimes {
    recent: std::collections::VecDeque<f32>,
    since: usize,
    shown: Option<FrameStats>,
}

/// What the frame rate readout shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FrameStats {
    /// The average over the interval.
    fps: f32,
    /// The interval's longest frame (ms).
    worst_ms: f32,
    /// The average frame rate of the slowest 1 % of frames in the window (at least one).
    low_fps: f32,
}

impl FrameStats {
    /// From the window's frame times (s, oldest first), the last `interval` of which are
    /// the interval's.
    fn of(window: impl ExactSizeIterator<Item = f32> + Clone, interval: usize) -> Self {
        let skip = window.len().saturating_sub(interval);
        let (frames, time, worst) = window
            .clone()
            .skip(skip)
            .fold((0, 0.0, 0.0_f32), |(n, sum, worst), dt| {
                (n + 1, sum + dt, worst.max(dt))
            });
        let mut slowest: Vec<f32> = window.collect();
        slowest.sort_by(|a, b| b.total_cmp(a));
        slowest.truncate(slowest.len().div_ceil(100));
        let low_time: f32 = slowest.iter().sum();
        Self {
            fps: frames as f32 / time,
            worst_ms: worst * 1000.0,
            low_fps: slowest.len() as f32 / low_time,
        }
    }

    /// Whether the worst frame took over twice the average: a stutter.
    fn spiky(&self) -> bool {
        self.worst_ms > 2.0 * 1000.0 / self.fps
    }
}

/// The frames per second averaged over `FPS_INTERVAL` (orange under 50 fps and red under
/// 30), that interval's longest frame (red when over twice the average) and the 1 % low
/// over `LOW_WINDOW`, from real time: an average alone hides single long frames.
fn frame_rate(
    mut contexts: EguiContexts,
    time: Res<Time<Real>>,
    mut times: Local<FrameTimes>,
) -> Result {
    let dt = time.delta_secs();
    if dt > 0.0 {
        times.recent.push_back(dt);
        times.since += 1;
    }
    let mut total: f32 = times.recent.iter().sum();
    while total > LOW_WINDOW && times.recent.len() > times.since {
        total -= times.recent.pop_front().unwrap_or_default();
    }
    let interval: f32 = times.recent.iter().rev().take(times.since).sum();
    if interval >= FPS_INTERVAL {
        times.shown = Some(FrameStats::of(times.recent.iter().copied(), times.since));
        times.since = 0;
    }
    let Some(stats) = times.shown else {
        return Ok(());
    };
    let red = egui::Color32::from_rgb(240, 70, 60);
    let color = if stats.fps < 30.0 {
        red
    } else if stats.fps < 50.0 {
        egui::Color32::from_rgb(255, 160, 60)
    } else {
        egui::Color32::WHITE
    };
    let worst = if stats.spiky() {
        red
    } else {
        egui::Color32::WHITE
    };
    egui::Area::new(egui::Id::new("frame rate"))
        .anchor(egui::Align2::RIGHT_TOP, FPS_OFFSET)
        .interactable(false)
        .show(contexts.ctx_mut()?, |ui| {
            let font = egui::TextStyle::Monospace.resolve(ui.style());
            let mut text = egui::text::LayoutJob::default();
            for (part, color) in [
                (format!("{:>4.0} fps", stats.fps), color),
                (format!("  1% {:>4.0}", stats.low_fps), egui::Color32::WHITE),
                (format!("  max {:>5.1} ms", stats.worst_ms), worst),
            ] {
                text.append(&part, 0.0, egui::TextFormat::simple(font.clone(), color));
            }
            egui::Frame::new()
                .fill(egui::Color32::from_black_alpha(150))
                .corner_radius(3.0)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| ui.label(text));
        });
    Ok(())
}

/// Quits on a rendering error, as bevy's own handler does, but first forgets the saved
/// graphics settings, so a setting this GPU can't draw doesn't quit every start again: the
/// next start is on the defaults. Not on a lost device, which the settings don't cause.
/// The error's source is logged too: its description alone may be just "Validation Error".
fn forget_on_render_error(
    error: &RenderError,
    main_world: &mut World,
    _: &mut World,
) -> RenderErrorPolicy {
    error!(
        "Quitting on a {:?} rendering error: {} ({:?})",
        error.ty, error.description, error.source
    );
    if error.ty != ErrorType::DeviceLost {
        warn!("The graphics settings go back to the defaults at the next start");
        SETTINGS.delete("graphics");
    }
    main_world.write_message(AppExit::error());
    RenderErrorPolicy::StopRendering
}

fn save(graphics: Res<Graphics>) {
    if graphics.is_changed()
        && !graphics.is_added()
        && let Err(e) = SETTINGS.save("graphics", &graphics.text())
    {
        warn!("Couldn't save the graphics settings: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_stats_show_the_long_frames() {
        // 2 s at 200 fps with one frame of 20 ms in the window's first part and one of
        // 30 ms in the interval's last 0.5 s.
        let mut window = vec![0.005; 400];
        window[10] = 0.020;
        window[390] = 0.030;
        let stats = FrameStats::of(window.iter().copied(), 100);
        // The average over the interval: 100 frames in 0.525 s.
        assert!((stats.fps - 100.0 / 0.525).abs() < 0.01, "{stats:?}");
        assert!((stats.worst_ms - 30.0).abs() < 1e-3, "{stats:?}");
        assert!(stats.spiky());
        // The slowest 1 % of 400 frames are 4: 30, 20, 5 and 5 ms.
        assert!((stats.low_fps - 4.0 / 0.060).abs() < 0.01, "{stats:?}");
        // Even frames: no spike, and the 1 % low is the frame rate.
        let even = FrameStats::of([0.004_f32; 300].into_iter(), 120);
        assert!(!even.spiky());
        assert!((even.fps - 250.0).abs() < 0.01 && (even.low_fps - 250.0).abs() < 0.01);
        // Fewer than 100 frames: the slowest one alone.
        let few = FrameStats::of([0.01, 0.02, 0.01].into_iter(), 3);
        assert!((few.low_fps - 50.0).abs() < 0.01 && (few.worst_ms - 20.0).abs() < 1e-3);
    }

    #[test]
    fn settings_read_back_what_was_written() {
        let graphics = Graphics {
            shadows: Shadows::Off,
            antialiasing: Antialiasing::Fxaa,
            view: ViewDistance::Near,
            vsync: false,
            resolution: Some(75),
            frame_cap: Some(60),
            show_fps: true,
            post: false,
            contact: false,
            car_reflections: false,
            particles: Particles::Low,
            buildings: Buildings::Simple,
            water: Buildings::Simple,
            trees: Trees::Detailed,
            trees_sway: false,
            ground: false,
            foliage: false,
            crops: Crops::Off,
            motion_blur: Blur::Low,
            mirrors: Mirrors::RearView,
            mirror_resolution: MirrorResolution::High,
            mirror_limit: false,
        };
        assert_eq!(Graphics::parse(&graphics.text()), graphics);
        // Every choice of the mirrors reads back.
        for mirrors in Mirrors::ALL {
            for mirror_resolution in MirrorResolution::ALL {
                let graphics = Graphics {
                    mirrors,
                    mirror_resolution,
                    ..graphics
                };
                assert_eq!(Graphics::parse(&graphics.text()), graphics);
            }
        }
        assert_eq!(Graphics::parse(&Graphics::NICEST.text()), Graphics::NICEST);
        for contact in [false, true] {
            let graphics = Graphics {
                contact,
                ..graphics
            };
            assert_eq!(Graphics::parse(&graphics.text()), graphics);
        }
        for car_reflections in [false, true] {
            let graphics = Graphics {
                car_reflections,
                ..graphics
            };
            assert_eq!(Graphics::parse(&graphics.text()), graphics);
        }
        for ground in [false, true] {
            let graphics = Graphics { ground, ..graphics };
            assert_eq!(Graphics::parse(&graphics.text()), graphics);
        }
        for foliage in [false, true] {
            let graphics = Graphics {
                foliage,
                ..graphics
            };
            assert_eq!(Graphics::parse(&graphics.text()), graphics);
        }
        // Every level of the crops reads back; natively the default is all of it.
        assert_eq!(Graphics::NICEST.crops, Crops::Tufts);
        for crops in Crops::ALL {
            let graphics = Graphics { crops, ..graphics };
            assert_eq!(Graphics::parse(&graphics.text()).crops, crops);
        }
        // Every level of the trees reads back; a file from before them keeps the default's.
        for trees in Trees::ALL {
            let graphics = Graphics { trees, ..graphics };
            assert_eq!(Graphics::parse(&graphics.text()), graphics);
        }
        assert_eq!(
            Graphics::parse("trees_sway off\n").trees,
            Graphics::default().trees
        );
        // Every level of motion blur reads back; it's off by default (user's decision).
        assert_eq!(Graphics::default().motion_blur, Blur::Off);
        for motion_blur in Blur::ALL {
            let graphics = Graphics {
                motion_blur,
                ..graphics
            };
            assert_eq!(Graphics::parse(&graphics.text()).motion_blur, motion_blur);
        }
        assert_eq!(
            Graphics::parse("shadows purple\nnonsense"),
            Graphics::default()
        );
        // "By the display" reads back too; an old file's `other_cars` line is ignored.
        let by_display = Graphics {
            resolution: None,
            ..graphics
        };
        assert_eq!(Graphics::parse(&by_display.text()), by_display);
        let old = graphics.text() + "other_cars simulated\n";
        assert_eq!(Graphics::parse(&old), graphics);
    }

    /// The lower of the limit and, with vsync, the display's rate; the one that's known;
    /// none without either.
    #[test]
    fn the_rate_aimed_at_is_the_lower_of_the_limit_and_the_displays() {
        let rate = |vsync, frame_cap, refresh| {
            let graphics = Graphics {
                vsync,
                frame_cap,
                ..Graphics::NICEST
            };
            aimed_rate(&graphics, refresh)
        };
        assert_eq!(rate(true, Some(120), Some(240.0)), Some(120.0));
        assert_eq!(rate(true, Some(120), Some(60.0)), Some(60.0));
        assert_eq!(rate(false, Some(120), Some(60.0)), Some(120.0));
        assert_eq!(rate(true, None, Some(144.0)), Some(144.0));
        assert_eq!(rate(true, Some(90), None), Some(90.0));
        assert_eq!(rate(false, None, Some(240.0)), None);
        assert_eq!(rate(true, None, None), None);
    }

    /// The mirrors' limit is on in every preset and in a file from before it.
    #[test]
    fn the_mirrors_limit_is_on_unless_switched_off() {
        for preset in Preset::ALL {
            assert!(preset.applied(Graphics::NICEST).mirror_limit);
        }
        let old = "mirrors all\nmirror_resolution medium\n";
        assert!(Graphics::parse(old).mirror_limit);
        assert!(!Graphics::parse("mirror_limit off\n").mirror_limit);
    }

    /// The time of day is no setting (players always see the server's, user's decision):
    /// an old file's lines for it are ignored, the rest still read.
    #[test]
    fn an_old_files_time_of_day_is_ignored() {
        let graphics = Graphics {
            shadows: Shadows::Low,
            post: false,
            ..Graphics::NICEST
        };
        let old = "shadows low\npost off\nday_night off\ntime night\nday_length 48\n";
        assert_eq!(Graphics::NICEST.with(old), graphics);
        assert!(!graphics.text().contains("time"));
    }

    /// A preset sets everything that costs frames and nothing that's taste; settings at a
    /// preset read back as it, anything changed after as none (custom).
    #[test]
    fn presets_set_what_they_cover() {
        assert_eq!(Preset::of(&Graphics::NICEST), Some(Preset::High));
        assert_eq!(
            Preset::of(&Graphics::default()),
            Some(if cfg!(target_arch = "wasm32") {
                Preset::Low
            } else {
                Preset::High
            })
        );
        let taste = Graphics {
            vsync: false,
            frame_cap: Some(60),
            show_fps: true,
            motion_blur: Blur::High,
            ..Graphics::NICEST
        };
        for preset in Preset::ALL {
            let graphics = preset.applied(taste);
            assert_eq!(Preset::of(&graphics), Some(preset), "{preset:?}");
            assert_eq!(Preset::of(&Graphics::parse(&graphics.text())), Some(preset));
            // Taste stays as it was.
            let back = Graphics {
                vsync: false,
                frame_cap: Some(60),
                show_fps: true,
                motion_blur: Blur::High,
                ..graphics
            };
            assert_eq!(back, graphics, "{preset:?} changed a matter of taste");
            // Any other preset applied over it gives that one, whatever was before.
            for other in Preset::ALL {
                assert_eq!(Preset::of(&other.applied(graphics)), Some(other));
            }
            // One setting changed: custom.
            let changed = Graphics {
                trees_sway: !graphics.trees_sway,
                ..graphics
            };
            assert_eq!(Preset::of(&changed), None, "{preset:?}");
        }
        // Lowest: everything off, at half the resolution.
        let lowest = Preset::Lowest.applied(taste);
        assert_eq!(
            (
                lowest.shadows,
                lowest.antialiasing,
                lowest.view,
                lowest.resolution
            ),
            (
                Shadows::Off,
                Antialiasing::Off,
                ViewDistance::Near,
                Some(50)
            )
        );
        assert_eq!(
            (
                lowest.post,
                lowest.particles,
                lowest.buildings,
                lowest.water
            ),
            (false, Particles::Off, Buildings::Simple, Buildings::Simple)
        );
        assert_eq!((lowest.crops, lowest.trees_sway), (Crops::Off, false));
        // Today's trees on Lowest and Low (so in the browser by default), nicer ones above.
        let trees = Preset::ALL.map(|preset| preset.applied(taste).trees);
        assert_eq!(
            trees,
            [Trees::Simple, Trees::Simple, Trees::Detailed, Trees::Leafy]
        );
        // Contact shading from Medium on.
        let contact = Preset::ALL.map(|preset| preset.applied(taste).contact);
        assert_eq!(contact, [false, false, true, true]);
        // The cars' reflections likewise.
        let reflections = Preset::ALL.map(|preset| preset.applied(taste).car_reflections);
        assert_eq!(reflections, [false, false, true, true]);
        // The ground's detail likewise (so off in the browser by default).
        let ground = Preset::ALL.map(|preset| preset.applied(taste).ground);
        assert_eq!(ground, [false, false, true, true]);
        // Foliage on High alone.
        let foliage = Preset::ALL.map(|preset| preset.applied(taste).foliage);
        assert_eq!(foliage, [false, false, false, true]);
        // The mirrors: off on Lowest and Low (so on the web by default), all of them from
        // Medium on, sharper on High.
        let mirrors = |preset: Preset| {
            let g = preset.applied(taste);
            (g.mirrors, g.mirror_resolution)
        };
        assert_eq!(mirrors(Preset::Lowest).0, Mirrors::Off);
        assert_eq!(mirrors(Preset::Low).0, Mirrors::Off);
        assert_eq!(
            mirrors(Preset::Medium),
            (Mirrors::All, MirrorResolution::Low)
        );
        assert_eq!(
            mirrors(Preset::High),
            (Mirrors::All, MirrorResolution::Medium)
        );
        assert_eq!(
            Graphics::default().mirrors,
            if cfg!(target_arch = "wasm32") {
                Mirrors::Off
            } else {
                Mirrors::All
            }
        );
        // The presets are all different.
        for (i, a) in Preset::ALL.iter().enumerate() {
            for b in &Preset::ALL[i + 1..] {
                assert_ne!(a.applied(taste), b.applied(taste));
            }
        }
    }
}
