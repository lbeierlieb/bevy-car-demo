//! The map editor: fly over the map, edit the map file, re-bake (native only; no cars).

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use bevy::prelude::*;
    use car_sim::*;

    let mut app = App::new();
    app.add_plugins(default_plugins("Car Sim: Map editor"))
        .add_plugins(editor::EditorPlugin);
    #[cfg(feature = "shot")]
    app.add_plugins(shot::EditorShotPlugin);
    app.run();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
