//! The sandbox: driving, the shops (new parts and cars cost nothing; a wallet for the
//! dealers and the marketplace) and the developer tools, on a server (the game has no
//! server or map of its own: see "Apps" in the notes).

// No console window on Windows (release builds: the log goes nowhere there).
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use bevy::prelude::*;
use car_sim::*;

fn main() {
    // The web's Worker and AudioWorklet run the same module, but no game (no window there:
    // `scenery::worker`, `audio::web`).
    #[cfg(target_arch = "wasm32")]
    if scenery::worker::web::in_worker() {
        return;
    }
    // The cache (models, engine maps) read in while the game starts.
    #[cfg(target_arch = "wasm32")]
    storage::open_cache();
    let mut app = App::new();
    app.add_plugins(default_plugins("Car Sim"))
        .add_plugins(CorePlugin);
    // The heap's allocations a frame (`--features allocs`, which `profile` brings).
    #[cfg(feature = "allocs")]
    app.add_plugins(allocs::AllocsPlugin);
    // Headless screenshots (`tools/dev/shot.sh`).
    #[cfg(all(feature = "shot", not(target_arch = "wasm32")))]
    app.add_plugins((shot::ShotPlugin, shot::WheelLogPlugin, shot::WebglPlugin));
    app.add_plugins((
        // The controls at the start (H), and hints when the car won't go.
        help::HelpPlugin,
        // The start menu (after the controls): join a server.
        online::OnlinePlugin,
        // Esc, Start or the wheel's menu button: everything else; quick travel (from it:
        // the rescue helicopter flies the car).
        (menu::central::CentralMenuPlugin, menu::travel::TravelPlugin),
        // The shops the server puts on the map, and at each the trunk and
        // the parts kept there (the garage's at the garage park).
        shops::ShopsPlugin,
        trunk::TrunkPlugin,
        // The shops that trade: used parts.
        dealers::DealersPlugin,
        // The events the server puts on the map: car hunts, races, drag strips.
        events::EventsPlugin,
        // Watching another player (from the central menu's Online screen).
        watching::WatchingPlugin,
        // (The car is the server's to give: `net::client::take_your_car`.)
        // 1: gizmos, 2: the panel with telemetry, driving aids and bindings (hidden
        // at first).
        debug::DebugPlugin,
        ui::PanelPlugin,
        // The garage (on its lift), the showroom, the chassis dyno and the ECU tuning (in it),
        // the alignment lift, the pumps and the paint booth are at shops; the ECU tuning also
        // on the laptop in the car.
        garage::GaragePlugin,
        (
            dyno::DynoPlugin,
            laptop::LaptopPlugin,
            // The seat and the mirrors, set from the driver's view.
            adjust::AdjustPlugin,
        ),
        alignment::AlignmentPlugin,
        gas::GasPlugin,
        paint::PaintPlugin,
    ))
    .run();
}

/// The web's Worker: a message from the page (`scenery::worker::web::message`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn worker_message(message: &[u8]) {
    scenery::worker::web::message(message);
}

/// The web's Worker: its next piece of work, and whether there's more
/// (`scenery::worker::web::work`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn worker_work() -> bool {
    scenery::worker::web::work()
}

/// The web's AudioWorklet (`web/audio.js`, no game in it either): a message from the
/// game, through the page (`audio::web::message`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn audio_message(words: &[u32]) {
    audio::web::message(words);
}

/// The web's AudioWorklet: the next `frames` mixed, where they are
/// (`audio::web::render`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn audio_render(frames: usize) -> *const f32 {
    audio::web::render(frames)
}
