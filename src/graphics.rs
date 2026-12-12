//! The graphics settings (central menu, Settings, Graphics), kept in
//! `~/.config/car-sim/settings/graphics.cfg`: shadows, antialiasing and how far the land
//! is seen, the 3D view's resolution; natively also vsync and a frame rate limit, and
//! whether the frame rate is shown (these three are on the menu's Display screen).
//!
//! The 3D camera draws into an image of the window's size times the render resolution,
//! and egui (on a camera of its own) paints it over the whole window, under everything
//! else (`Backdrop`), so the menus stay sharp. The image's scale factor keeps the 3D
//! camera's logical size the window's, so `world_to_viewport` gives window points.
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

use std::sync::{Arc, Mutex};

use bevy::anti_alias::fxaa::Fxaa;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::prepass::MotionVectorPrepass;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorHandler, RenderErrorPolicy};
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::window::PrimaryWindow;
use bevy_egui::{
    EguiContexts, EguiGlobalSettings, EguiPrimaryContextPass, EguiTextureHandle,
    PrimaryEguiContext, egui,
};

use crate::car::SETTINGS;

pub struct GraphicsPlugin;

impl Plugin for GraphicsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Graphics::load())
            .insert_resource(RenderErrorHandler(forget_on_render_error))
            // egui goes on the camera `setup` makes, not on the first one there is.
            .insert_resource(EguiGlobalSettings {
                auto_create_primary_context: false,
                ..default()
            })
            .add_plugins(crate::grade::GradePlugin)
            .add_systems(Startup, setup)
            .add_systems(
                EguiPrimaryContextPass,
                frame_rate.run_if(|graphics: Res<Graphics>| graphics.show_fps),
            )
            .add_systems(Update, size_view)
            .add_systems(PostUpdate, (apply, save))
            .add_systems(
                PostUpdate,
                skip_cuts.after(bevy::transform::TransformSystems::Propagate),
            );
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(PostUpdate, present)
            .add_systems(Last, limit_frame_rate);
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

/// The colour grade's time of day (only with post-processing on).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimeOfDay {
    /// The server's game clock (`net::daytime`), the same for everyone there; the default
    /// (user's decision). Before a server has told it: the cycle.
    Server,
    Day,
    Dusk,
    Night,
    /// Dawn, day, dusk and night in turn, blended, a day in `Graphics::day_minutes`.
    Cycle,
}

impl TimeOfDay {
    pub const ALL: [Self; 5] = [
        Self::Server,
        Self::Day,
        Self::Dusk,
        Self::Night,
        Self::Cycle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Server => "Server time",
            Self::Day => "Day",
            Self::Dusk => "Dusk",
            Self::Night => "Night",
            Self::Cycle => "Cycle",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Day => "day",
            Self::Dusk => "dusk",
            Self::Night => "night",
            Self::Cycle => "cycle",
        }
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

/// The graphics presets: each sets everything that costs frames (shadows, antialiasing,
/// view distance, resolution, post-processing, tire smoke, buildings, water, crops, trees
/// in the wind), none of what's taste (vsync, the frame rate limit and showing it, day
/// and night, the time of day, a day's length, motion blur).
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
        Graphics {
            shadows,
            antialiasing,
            view,
            resolution,
            post,
            particles,
            buildings,
            water,
            crops,
            trees_sway,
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

/// The lengths of a day in the cycle offered (minutes).
pub const DAY_LENGTHS: [u32; 5] = [4, 12, 24, 48, 96];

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

/// The graphics settings.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Graphics {
    pub shadows: Shadows,
    pub antialiasing: Antialiasing,
    pub view: ViewDistance,
    /// The 3D view's resolution (% of the window's pixels each way); none: by the display
    /// (`by_display`).
    pub resolution: Option<u32>,
    /// Native only (the browser paces the page itself): wait for the display's refresh.
    pub vsync: bool,
    /// Native only: at most this many frames per second.
    pub frame_cap: Option<u32>,
    /// The frames per second and the frame time, top right.
    pub show_fps: bool,
    /// The colour grade pass (`grade`).
    pub post: bool,
    /// Whether the time of day changes the picture and the lights (off: always day).
    pub day_night: bool,
    pub time_of_day: TimeOfDay,
    /// How long a day of the cycle takes (minutes).
    pub day_minutes: u32,
    /// Tire smoke, dust and mud.
    pub particles: Particles,
    /// Houses simple or detailed near the camera.
    pub buildings: Buildings,
    /// The water's surface (`water`), at the same two levels: detailed has every ripple
    /// layer and the sun's glint, simple fewer layers and no glint.
    pub water: Buildings,
    /// The trees sway in the wind (`wind`); off they stand still.
    pub trees_sway: bool,
    /// The crops in the fields (`crops`).
    pub crops: Crops,
    /// Motion blur (taste: no preset sets it).
    pub motion_blur: Blur,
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
        day_night: true,
        time_of_day: TimeOfDay::Server,
        day_minutes: 24,
        particles: Particles::High,
        buildings: Buildings::Detailed,
        water: Buildings::Detailed,
        trees_sway: true,
        crops: Crops::Tufts,
        motion_blur: Blur::Off,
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
                ("day_night", "on") => graphics.day_night = true,
                ("day_night", "off") => graphics.day_night = false,
                ("time", key) => {
                    if let Some(&time) = TimeOfDay::ALL.iter().find(|t| t.key() == key) {
                        graphics.time_of_day = time;
                    }
                }
                ("day_length", minutes) => {
                    if let Ok(minutes) = minutes.parse()
                        && DAY_LENGTHS.contains(&minutes)
                    {
                        graphics.day_minutes = minutes;
                    }
                }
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
                ("motion_blur", key) => {
                    if let Some(&b) = Blur::ALL.iter().find(|b| b.key() == key) {
                        graphics.motion_blur = b;
                    }
                }
                ("trees_sway", "on") => graphics.trees_sway = true,
                ("trees_sway", "off") => graphics.trees_sway = false,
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
        let time = self.time_of_day.key();
        let day_night = if self.day_night { "on" } else { "off" };
        let day = self.day_minutes;
        let particles = self.particles.key();
        let buildings = self.buildings.key();
        let water = self.water.key();
        let sway = if self.trees_sway { "on" } else { "off" };
        let crops = self.crops.key();
        let blur = self.motion_blur.key();
        let cap = self.frame_cap.map_or("off".into(), |fps| fps.to_string());
        let resolution = self.resolution.map_or("display".into(), |p| p.to_string());
        format!(
            "shadows {shadows}\nantialiasing {antialiasing}\nview {view}\nresolution {resolution}\n\
             vsync {vsync}\nframe_cap {cap}\nfps {fps}\npost {post}\nday_night {day_night}\n\
             time {time}\nday_length {day}\nparticles {particles}\nbuildings {buildings}\n\
             water {water}\ntrees_sway {sway}\ncrops {crops}\nmotion_blur {blur}\n"
        )
    }
}

/// The image the 3D camera draws into, and its egui texture for `Backdrop`.
#[derive(Resource)]
struct View {
    image: Handle<Image>,
    texture: Arc<Mutex<Option<egui::TextureId>>>,
}

/// Paints the 3D view over the whole window at the start of every egui pass, so it's
/// under whatever else goes into the background layer.
struct Backdrop(Arc<Mutex<Option<egui::TextureId>>>);

impl egui::Plugin for Backdrop {
    fn debug_name(&self) -> &'static str {
        "3D view"
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        let Some(texture) = *self.0.lock().unwrap() else {
            return;
        };
        let rect = ui.ctx().viewport_rect();
        ui.ctx().layer_painter(egui::LayerId::background()).image(
            texture,
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
}

/// The camera egui draws with (the window's only one), and the image for the 3D view.
fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Off,
        PrimaryEguiContext,
    ));
    let image = Image::new_target_texture(1, 1, TextureFormat::Rgba8UnormSrgb, None);
    commands.insert_resource(View {
        image: images.add(image),
        texture: default(),
    });
}

/// Keeps the 3D view's image the window's size times the resolution, the 3D camera
/// drawing into it, and egui knowing it.
#[allow(clippy::too_many_arguments)]
fn size_view(
    mut commands: Commands,
    graphics: Res<Graphics>,
    view: Res<View>,
    mut images: ResMut<Assets<Image>>,
    mut contexts: EguiContexts,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(Entity, &RenderTarget), With<crate::camera::ChaseCamera>>,
    mut added: Local<bool>,
) -> Result {
    let Ok(window) = windows.single() else {
        return Ok(());
    };
    if !*added {
        let Ok(ctx) = contexts.ctx_mut() else {
            return Ok(());
        };
        ctx.add_plugin(Backdrop(view.texture.clone()));
        let id = contexts.add_image(EguiTextureHandle::Weak(view.image.id()));
        *view.texture.lock().unwrap() = Some(id);
        *added = true;
    }
    let percent = (graphics.resolution).unwrap_or_else(|| by_display(window.scale_factor()));
    let scale = percent as f32 / 100.0;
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
    for (camera, current) in &cameras {
        let same = matches!(
            (current, &target),
            (RenderTarget::Image(a), RenderTarget::Image(b))
                if a.handle == b.handle && a.scale_factor == b.scale_factor
        );
        if !same {
            commands.entity(camera).insert(target.clone());
        }
    }
    Ok(())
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
    mut fogs: Query<&mut DistanceFog, With<crate::camera::ChaseCamera>>,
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
    for mut fog in &mut fogs {
        if changed || fog.is_added() {
            let (start, end) = graphics.view.fog();
            fog.falloff = FogFalloff::Linear { start, end };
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

/// Holds each frame back until the limit's interval since the last one is over.
#[cfg(not(target_arch = "wasm32"))]
fn limit_frame_rate(graphics: Res<Graphics>, mut next: Local<Option<std::time::Instant>>) {
    use std::time::{Duration, Instant};
    let Some(fps) = graphics.frame_cap else {
        *next = None;
        return;
    };
    let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
    let now = Instant::now();
    if let Some(due) = *next
        && due > now
    {
        std::thread::sleep(due - now);
    }
    // From when this frame was due, so the rate holds on average, but never more than a
    // frame behind (after a slow frame it doesn't race to catch up).
    let now = Instant::now();
    *next =
        Some(next.map_or(now, |due| due.max(now.checked_sub(interval).unwrap_or(now))) + interval);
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
            day_night: false,
            time_of_day: TimeOfDay::Night,
            day_minutes: 48,
            particles: Particles::Low,
            buildings: Buildings::Simple,
            water: Buildings::Simple,
            trees_sway: false,
            crops: Crops::Off,
            motion_blur: Blur::Low,
        };
        assert_eq!(Graphics::parse(&graphics.text()), graphics);
        assert_eq!(Graphics::parse(&Graphics::NICEST.text()), Graphics::NICEST);
        // Every level of the crops reads back; natively the default is all of it.
        assert_eq!(Graphics::NICEST.crops, Crops::Tufts);
        for crops in Crops::ALL {
            let graphics = Graphics { crops, ..graphics };
            assert_eq!(Graphics::parse(&graphics.text()).crops, crops);
        }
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

    /// The sky follows the server's clock unless a saved file chose otherwise.
    #[test]
    fn the_time_of_day_reads_back_and_defaults_to_the_servers() {
        assert_eq!(Graphics::default().time_of_day, TimeOfDay::Server);
        assert_eq!(Graphics::parse("").time_of_day, TimeOfDay::Server);
        for time_of_day in TimeOfDay::ALL {
            let graphics = Graphics {
                time_of_day,
                ..Graphics::NICEST
            };
            assert_eq!(Graphics::parse(&graphics.text()), graphics);
        }
        assert_eq!(Graphics::parse("time cycle").time_of_day, TimeOfDay::Cycle);
        assert_eq!(Graphics::parse("time night").time_of_day, TimeOfDay::Night);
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
            day_night: false,
            time_of_day: TimeOfDay::Dusk,
            day_minutes: 96,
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
                day_night: false,
                time_of_day: TimeOfDay::Dusk,
                day_minutes: 96,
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
        // The presets are all different.
        for (i, a) in Preset::ALL.iter().enumerate() {
            for b in &Preset::ALL[i + 1..] {
                assert_ne!(a.applied(taste), b.applied(taste));
            }
        }
    }
}
