//! The race editor: fly over the map, place a race's grid and checkpoints, export the
//! route for the server's events file (native only; no cars). `races [MAP] [FILE]` opens
//! FILE on MAP (Gerach by default; a map's name, e.g. `dresden`, or its baked map
//! `assets/NAME.terrain`).

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use bevy::prelude::*;
    use car_sim::*;

    let mut files = editor::MapFiles::gerach();
    let mut open = None;
    let mut usage = false;
    for arg in std::env::args().skip(1) {
        if arg.starts_with('-') || open.is_some() {
            usage = true;
        } else if editor::MapFiles::is_map(&arg) && files == editor::MapFiles::gerach() {
            files = editor::MapFiles::from_arg(&arg);
        } else {
            open = Some(std::path::PathBuf::from(arg));
        }
    }
    if usage {
        eprintln!(
            "Usage: races [MAP] [FILE]   (MAP: a map's name, e.g. dresden, or its baked map \
             assets/NAME.terrain, Gerach by default; FILE: a route the race editor exported, \
             to open)"
        );
        std::process::exit(2);
    }
    let mut app = App::new();
    app.add_plugins(default_plugins("Car Sim: Race editor"));
    if let Err(e) = files.load_into(&mut app) {
        eprintln!("Couldn't read the map: {e}");
        std::process::exit(1);
    }
    app.add_plugins(race_editor::RaceEditorPlugin { open });
    #[cfg(feature = "shot")]
    app.add_plugins(shot::EditorShotPlugin);
    app.run();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
