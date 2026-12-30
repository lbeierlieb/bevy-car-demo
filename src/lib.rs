//! The game's library, shared by its apps: the sandbox (`main.rs`: driving, shops, with
//! the developer tools), the dedicated server (`bin/server.rs`, native only, headless),
//! the map editor (`bin/editor.rs`), the race editor (`bin/races.rs`; both native
//! only, no cars) and the catalogue viewer (`bin/catalogue.rs`, native only). Each app is the plugins it adds; `CorePlugin` is what a driving app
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

// The standard library's sines, exponentials and powers (`clippy.toml`) are allowed only in
// the modules that draw, sound, edit or take input, never in what makes a car's state:
// everywhere else they go through `maths`, the same bits on every platform.
#[allow(clippy::disallowed_methods)]
pub mod alignment;
// The heap's allocations counted (`--features allocs`; tests count their own way).
#[cfg(all(feature = "allocs", not(test)))]
pub mod allocs;
#[allow(clippy::disallowed_methods)]
pub mod audio;
// The web draws the 3D view straight into the canvas (`graphics`, "Render resolution").
pub mod adjust;
#[cfg(not(target_arch = "wasm32"))]
pub mod backdrop;
pub mod blended;
pub mod body;
pub mod buildings;
#[allow(clippy::disallowed_methods)]
pub mod camera;
pub mod car;
pub mod cargo;
pub mod catalogue;
pub mod chassis;
pub mod chat;
pub mod cluster;
pub mod cockpit;
#[cfg(not(target_arch = "wasm32"))]
pub mod contact;
#[allow(clippy::disallowed_methods)]
pub mod crops;
#[cfg(server)]
pub mod db;
pub mod dealers;
#[allow(clippy::disallowed_methods)]
pub mod debug;
#[allow(clippy::disallowed_methods)]
pub mod delineators;
#[allow(clippy::disallowed_methods)]
pub mod dyno;
pub mod ecu_ui;
#[cfg(editors)]
#[allow(clippy::disallowed_methods)]
pub mod editor;
pub mod events;
pub mod fences;
pub mod fitting;
#[allow(clippy::disallowed_methods)]
pub mod garage;
pub mod gas;
pub mod geometry;
pub mod grade;
pub mod graphics;
pub mod heli;
pub mod help;
#[allow(clippy::disallowed_methods)]
pub mod hud;
#[allow(clippy::disallowed_methods)]
pub mod icon;
#[allow(clippy::disallowed_methods)]
pub mod input;
pub mod items;
pub mod lanes;
pub mod lanterns;
pub mod laptop;
pub mod local_time;
#[allow(clippy::disallowed_methods)]
pub mod logs;
pub mod looks;
#[allow(clippy::disallowed_methods)]
pub mod map;
#[allow(clippy::disallowed_methods)]
pub mod markings;
pub mod maths;
pub mod mechanicals;
#[allow(clippy::disallowed_methods)]
pub mod menu;
pub mod mirrors;
pub mod name_tags;
pub mod net;
pub mod night;
pub mod obstacles;
pub mod online;
#[allow(clippy::disallowed_methods)]
pub mod osm;
pub mod owned;
#[cfg(not(target_arch = "wasm32"))]
pub mod pacing;
#[allow(clippy::disallowed_methods)]
pub mod paint;
pub mod physics;
#[cfg(editors)]
pub mod race_editor;
pub mod rail;
pub mod relief;
mod rims;
pub mod road_graph;
pub mod rumble;
pub mod saved;
#[allow(clippy::disallowed_methods)]
pub mod scene;
pub mod scenery;
#[allow(clippy::disallowed_methods)]
pub mod shops;
#[cfg(all(feature = "shot", not(target_arch = "wasm32")))]
#[allow(clippy::disallowed_methods)]
pub mod shot;
pub mod sim;
#[allow(clippy::disallowed_methods)]
pub mod sky;
pub mod snapshot;
pub mod spec;
#[allow(clippy::disallowed_methods)]
pub mod spray;
mod springs;
pub mod storage;
#[allow(clippy::disallowed_methods)]
pub mod sun;
#[cfg(any(test, editors))]
pub mod swaps;
pub mod terrain;
pub mod things;
pub mod tire_marks;
pub mod trade;
pub mod traffic;
pub mod travel;
pub mod trees;
pub mod trunk;
pub mod tunes;
pub mod ui;
#[cfg(editors)]
#[allow(clippy::disallowed_methods)]
pub mod viewer;
pub mod visuals;
pub mod wading;
#[allow(clippy::disallowed_methods)]
pub mod wake;
pub mod watching;
pub mod water;
pub mod weather;
pub mod wheel_base;
pub mod wheels;
#[allow(clippy::disallowed_methods)]
pub mod wind;
pub mod workshop;

use bevy::prelude::*;

/// The engine's own plugins, with the game's window titled `title` (with the icon), and F11 for
/// fullscreen.
pub fn default_plugins(title: &str) -> impl PluginGroup {
    let plugins = DefaultPlugins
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
        .add(icon::WindowIconPlugin);
    // Headless measuring: WebGL 2's limits (`WEBGL=1`, `tools/dev/shot.sh`).
    #[cfg(all(feature = "shot", not(target_arch = "wasm32")))]
    let plugins = shot::webgl_limits(plugins);
    plugins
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
            (heli::HeliPlugin, travel::TravelPlugin),
            (cockpit::CockpitPlugin, mirrors::MirrorsPlugin),
            camera::CameraPlugin,
            ui::UiPlugin,
            (hud::HudPlugin, logs::view::LogsPlugin),
            (map::MapPlugin, map::MinimapPlugin, map::DirectionsPlugin),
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
    // Natively it draws into an image, not the window: without the mark bevy would judge
    // ranges (`VisibilityRange`) in the sun's cascades from the window's camera (egui's).
    // It sees what the mirrors leave out too (`mirrors::MAIN_ONLY`).
    commands.spawn((
        Camera3d::default(),
        camera::ChaseCamera::default(),
        fog(),
        bevy::camera::ShadowLodOrigin,
        main_layers(),
    ));
}

/// What the main camera sees (but above a quick travel's clouds, `travel::clouds`).
pub fn main_layers() -> bevy::camera::visibility::RenderLayers {
    bevy::camera::visibility::RenderLayers::from_layers(&[0, mirrors::MAIN_ONLY])
}

/// The sun (at night the moon), with shadows near the camera (the high setting's, until the
/// graphics settings are applied; the editors keep them). It stands at `sun::FIXED` until
/// `grade::apply` moves it (the editors and the catalogue viewer leave it there). It sees the shadow casters no camera
/// draws (`scenery::SHADOW_LAYER`).
pub fn spawn_sun(commands: &mut Commands) {
    commands.spawn((
        DirectionalLight {
            illuminance: grade::SUN,
            shadow_maps_enabled: true,
            ..default()
        },
        // (Above a quick travel's clouds too.)
        bevy::camera::visibility::RenderLayers::from_layers(&[
            0,
            scenery::SHADOW_LAYER,
            travel::show::ALOFT,
        ]),
        sun::transform(sun::FIXED.normalize()),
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
