//! The sandbox: driving, the shops (new parts and cars cost nothing; a wallet for the
//! dealers and the marketplace) and the developer tools; alone or on a
//! server.

// No console window on Windows (release builds: the log goes nowhere there).
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use bevy::prelude::*;
use car_sim::*;

fn main() {
    let mut app = App::new();
    app.add_plugins(default_plugins("Car Sim"))
        .add_plugins(CorePlugin);
    // Headless screenshots (`tools/dev/shot.sh`).
    #[cfg(all(feature = "shot", not(target_arch = "wasm32")))]
    app.add_plugins((shot::ShotPlugin, shot::WheelLogPlugin));
    app.add_plugins((
        // The controls at the start (H), and hints when the car won't go.
        help::HelpPlugin,
        // The start menu (after the controls): play alone or join a server.
        online::OnlinePlugin,
        // Esc, Start or the wheel's menu button: everything else.
        menu::central::CentralMenuPlugin,
        // The shops the server puts on the map (alone, the game's own), and at each the trunk and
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
        (dyno::DynoPlugin, laptop::LaptopPlugin),
        alignment::AlignmentPlugin,
        gas::GasPlugin,
        paint::PaintPlugin,
    ))
    .run();
    // Playing alone, the game's own server saves the player's car as it stops.
    #[cfg(not(target_arch = "wasm32"))]
    net::local::wait_for_saves();
}
