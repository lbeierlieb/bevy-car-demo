//! The map editor: fly over the map, edit the map file, re-bake (native only; no cars).
//! `editor [MAP]`: Gerach by default; MAP is a name (`harbour`), a map file
//! (`map/harbour.osm`) or a baked map (`assets/harbour.terrain`), paired by name.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use bevy::prelude::*;
    use car_sim::*;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let files = match args.as_slice() {
        [] => editor::MapFiles::gerach(),
        [map] if !map.starts_with('-') => editor::MapFiles::from_arg(map),
        _ => {
            eprintln!(
                "Usage: editor [MAP]   (MAP: a map's name, e.g. harbour, its map file \
                 map/NAME.osm or its baked map assets/NAME.terrain; Gerach by default)"
            );
            std::process::exit(2);
        }
    };
    let mut app = App::new();
    app.add_plugins(default_plugins("Car Sim: Map editor"));
    if let Err(e) = files.load_into(&mut app) {
        eprintln!("Couldn't read the map: {e}");
        std::process::exit(1);
    }
    app.add_plugins(editor::EditorPlugin);
    #[cfg(feature = "shot")]
    app.add_plugins(shot::EditorShotPlugin);
    app.run();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
