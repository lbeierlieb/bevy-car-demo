//! The game's library, shared by its apps: the sandbox (`main.rs`: driving, shops, with
//! the developer tools), the dedicated server (`bin/server.rs`, native only, headless),
//! the map editor (`bin/editor.rs`) and the race editor (`bin/races.rs`; both native
//! only, no cars). Each app is the plugins it adds; `CorePlugin` is what a driving app
//! has: the world, driving a car, and seeing and hearing it.

/// A span over the rest of the block for Tracy (`--features profile`, see "Profiling" in
/// the root note), named and with fields as `info_span!`; without the feature nothing,
/// not even the fields' values. Bevy's trace spans every system already: these mark the
/// parts of a heavy one, e.g. `let _span = crate::profile_span!("chunk", index);`.
#[macro_export]
macro_rules! profile_span {
    ($($span:tt)*) => {{
        #[cfg(feature = "profile")]
        let span = bevy::log::info_span!($($span)*).entered();
        #[cfg(not(feature = "profile"))]
        let span = $crate::NoSpan;
        span
    }};
}

/// What `profile_span!` gives without the feature: ended with `drop` as a span is.
#[doc(hidden)]
pub struct NoSpan;

impl Drop for NoSpan {
    fn drop(&mut self) {}
}

pub mod alignment;
pub mod audio;
pub mod backdrop;
pub mod blended;
pub mod body;
pub mod buildings;
pub mod camera;
pub mod car;
pub mod cargo;
pub mod catalogue;
pub mod chassis;
pub mod chat;
pub mod cockpit;
pub mod crops;
#[cfg(not(target_arch = "wasm32"))]
pub mod db;
pub mod dealers;
pub mod debug;
pub mod delineators;
pub mod dyno;
pub mod ecu_ui;
#[cfg(not(target_arch = "wasm32"))]
pub mod editor;
pub mod events;
pub mod fences;
pub mod fitting;
pub mod garage;
pub mod gas;
pub mod grade;
pub mod graphics;
pub mod heli;
pub mod help;
pub mod hud;
pub mod icon;
pub mod input;
pub mod items;
pub mod lanes;
pub mod lanterns;
pub mod laptop;
pub mod local_time;
pub mod logs;
pub mod looks;
pub mod map;
pub mod markings;
pub mod mechanicals;
pub mod menu;
pub mod name_tags;
pub mod net;
pub mod night;
pub mod obstacles;
pub mod online;
pub mod osm;
pub mod owned;
pub mod paint;
pub mod physics;
#[cfg(not(target_arch = "wasm32"))]
pub mod race_editor;
pub mod rail;
pub mod relief;
pub mod rumble;
pub mod saved;
pub mod scene;
pub mod scenery;
pub mod shops;
#[cfg(all(feature = "shot", not(target_arch = "wasm32")))]
pub mod shot;
pub mod sim;
pub mod sky;
pub mod snapshot;
pub mod spec;
pub mod spray;
pub mod storage;
pub mod terrain;
pub mod things;
pub mod tire_marks;
pub mod trade;
pub mod traffic;
pub mod trees;
pub mod trunk;
pub mod tunes;
pub mod ui;
pub mod visuals;
pub mod wading;
pub mod wake;
pub mod watching;
pub mod water;
pub mod wheel_base;
pub mod wheels;
pub mod wind;
pub mod workshop;

use bevy::prelude::*;

/// The engine's own plugins, with the game's window titled `title` (with the icon), and F11 for
/// fullscreen.
pub fn default_plugins(title: &str) -> impl PluginGroup {
    DefaultPlugins
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: title.into(),
                canvas: Some("#bevy".into()),
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        })
        .add(FullscreenPlugin)
        .add(icon::WindowIconPlugin)
}

/// F11 switches the window between windowed and borderless fullscreen. On the web the
/// page keeps the F keys from the game and the browser does it.
struct FullscreenPlugin;

impl Plugin for FullscreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, toggle_fullscreen);
    }
}

fn toggle_fullscreen(keys: Res<ButtonInput<KeyCode>>, mut windows: Query<&mut Window>) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    for mut window in &mut windows {
        window.mode = match window.mode {
            bevy::window::WindowMode::Windowed => bevy::window::WindowMode::BorderlessFullscreen(
                bevy::window::MonitorSelection::Current,
            ),
            _ => bevy::window::WindowMode::Windowed,
        };
    }
}

/// The world without anything to see or hear, which the server has too: the map with its
/// houses and trees to hit, the simulation, and the road network (the traffic's
/// simulation is the server's alone, `traffic::TrafficPlugin`).
pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            terrain::TerrainPlugin,
            obstacles::ObstaclesPlugin,
            sim::SimPlugin,
            traffic::NetworkPlugin,
            traffic::parked::ParkedPlugin,
            rail::RailPlugin,
        ));
    }
}

/// What the driving app (the sandbox) stands on: the world, its scenery and traffic to
/// see, wheel and keyboard input, driving a car and its looks, the camera, the HUD, the
/// map view, sound, and the egui setup the windows share. The car is the server's.
pub struct CorePlugin;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight {
            brightness: grade::AMBIENT,
            ..default()
        })
        .add_plugins((
            (
                WorldPlugin,
                scenery::SceneryPlugin,
                terrain::edge::EdgePlugin,
            ),
            input::InputPlugin,
            (wheel_base::WheelBasePlugin, rumble::RumblePlugin),
            car::CarPlugin,
            looks::LooksPlugin,
            net::ClientPlugin,
            visuals::VisualsPlugin,
            heli::HeliPlugin,
            cockpit::CockpitPlugin,
            camera::CameraPlugin,
            ui::UiPlugin,
            (hud::HudPlugin, logs::view::LogsPlugin),
            map::MapPlugin,
            audio::AudioPlugin,
            (
                sky::SkyPlugin,
                graphics::GraphicsPlugin,
                night::NightPlugin,
                lanterns::LanternLightsPlugin,
                traffic::lights::LightsPlugin,
                traffic::parked::ShowParkedPlugin,
                rail::show::ShowTrainsPlugin,
                (spray::SprayPlugin, tire_marks::TireMarksPlugin),
                blended::BlendedPlugin,
                (wading::WadingPlugin, wake::WakePlugin),
            ),
        ))
        .add_systems(Startup, setup);
    }
}

fn setup(mut commands: Commands) {
    spawn_sun(&mut commands);
    commands.spawn((Camera3d::default(), camera::ChaseCamera::default(), fog()));
}

/// The sun, with shadows near the camera (the high setting's, until the graphics
/// settings are applied; the editors keep them). It sees the shadow casters no camera
/// draws (`scenery::SHADOW_LAYER`).
pub fn spawn_sun(commands: &mut Commands) {
    commands.spawn((
        DirectionalLight {
            illuminance: grade::SUN,
            shadow_maps_enabled: true,
            ..default()
        },
        bevy::camera::visibility::RenderLayers::from_layers(&[0, scenery::SHADOW_LAYER]),
        Transform::from_translation(sky::SUN).looking_at(Vec3::ZERO, Vec3::Y),
        graphics::cascades(graphics::Shadows::High),
    ));
}

/// The haze the land fades into, ending before the scenery stops being loaded (the far
/// view distance's).
pub fn fog() -> DistanceFog {
    let (start, end) = graphics::ViewDistance::Far.fog();
    DistanceFog {
        color: sky::HAZE,
        falloff: FogFalloff::Linear { start, end },
        ..default()
    }
}
