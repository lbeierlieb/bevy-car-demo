//! The map editor (`bin/editor.rs`, native only): fly over the baked map and edit the map
//! file (`map/gerach.osm`, or another map's: `MapFiles`) it was baked from, then re-bake
//! and see the result in place. No cars. Agreed design in CLAUDE.md ("Map editor").
//!
//! - `doc`: the map file with undo/redo.
//! - `camera`: the fly camera, and teleporting from the map (M).
//! - `index`: what the map file's ways and nodes are, and where (for drawing and picking).
//! - `overlay`: the map file drawn over the baked map, and what's under the cursor.
//! - `tools`: selecting, moving, drawing, placing, deleting, heights.
//! - `panel`: the side panel (inspector, tags, tools, file, conflicts).
//! - `bake`: saving, running the bake, and reloading the map.
//! - `chunks`: the chunk view (C): which chunks are on the map (`map/<name>.chunks`).
//! - `conflicts`: the bake's list of problems (`map/<name>.conflicts.gpx`) in 3D.

pub mod bake;
pub mod camera;
pub mod chunks;
pub mod conflicts;
pub mod doc;
pub mod index;
pub mod overlay;
pub mod panel;
pub mod tools;

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_egui::EguiPlugin;

use crate::osm::Frame;

use crate::terrain::{Spawn, Terrain};

/// The map an editor works on, by name: its map file `map/<name>.osm`, the baked map
/// `assets/<name>.terrain` and the bake's problem list `map/<name>.conflicts.gpx`
/// (written next to the map file). What to bake it with: the centre from the baked map
/// (its frame), the chunks from the list beside the map file (`map/<name>.chunks`;
/// without one the baked rectangle's size), so a new map is baked by hand once ("The
/// bake's commands" in `NOTES-reference.md`).
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct MapFiles {
    pub name: String,
    pub osm: PathBuf,
    pub terrain: PathBuf,
    pub conflicts: PathBuf,
}

impl MapFiles {
    /// Gerach, the repo's map.
    pub fn gerach() -> Self {
        Self::named("gerach")
    }

    /// The map called `name`, in the repo.
    pub fn named(name: &str) -> Self {
        Self {
            name: name.to_string(),
            osm: repo_file(&format!("map/{name}.osm")),
            terrain: repo_file(&format!("assets/{name}.terrain")),
            conflicts: repo_file(&format!("map/{name}.conflicts.gpx")),
        }
    }

    /// A map as given on the command line: a name (`harbour`), a map file
    /// (`map/harbour.osm`, paired by name with `assets/harbour.terrain`) or a baked map
    /// (`assets/harbour.terrain`, paired with `map/harbour.osm`).
    pub fn from_arg(arg: &str) -> Self {
        let path = Path::new(arg);
        let stem = path
            .file_stem()
            .map_or(arg.to_string(), |s| s.to_string_lossy().into_owned());
        let mut files = Self::named(&stem);
        match path.extension().and_then(|e| e.to_str()) {
            Some("osm") => {
                files.osm = path.to_path_buf();
                files.conflicts = path.with_extension("conflicts.gpx");
            }
            Some("terrain") => files.terrain = path.to_path_buf(),
            _ => {}
        }
        files
    }

    /// Whether a command-line argument names a map rather than something else (a file
    /// ending in `.osm` or `.terrain`, or a name whose baked map is in `assets/`).
    pub fn is_map(arg: &str) -> bool {
        arg.ends_with(".osm")
            || arg.ends_with(".terrain")
            || (!arg.contains(['.', '/']) && Self::named(arg).terrain.is_file())
    }

    /// Reads the baked map, and puts it, the files and where the camera starts into the
    /// app (before the editor's plugins). Gerach is read as the server reads it (the file
    /// in `assets/`, from the working directory or the source tree).
    pub fn load_into(self, app: &mut App) -> Result<(), String> {
        let terrain = if self == Self::gerach() {
            Terrain::load()?
        } else {
            Terrain::read(&self.terrain)?
        };
        if terrain.frame.is_none() {
            return Err(format!("{}: no frame", self.terrain.display()));
        }
        info!("Map {}: {}", self.name, self.terrain.display());
        app.insert_resource(Spawn::for_map(&terrain))
            .insert_resource(terrain)
            .insert_resource(self);
        Ok(())
    }

    /// `load_into`, or the app (`bin/editor.rs`, `bin/races.rs`) exits saying why.
    pub fn load_or_exit(self, app: &mut App) {
        if let Err(e) = self.load_into(app) {
            eprintln!("Couldn't read the map: {e}");
            std::process::exit(1);
        }
    }
}

/// A file of the repo: from the working directory if it's there (`cargo run` from the
/// repo), else in the source tree the editor was built from.
pub fn repo_file(path: &str) -> PathBuf {
    let here = PathBuf::from(path);
    if here.exists() {
        here
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
    }
}

/// The map's frame, as baked.
pub fn frame(terrain: &Terrain) -> Frame {
    terrain.frame.expect("a baked map has its frame")
}

/// What both editors (this one and the race editor) stand on: the map (terrain, scenery,
/// sky, the 2D map: M, a click flies there), egui with only the keyboard shielded (the
/// editors check the pointer themselves, so a drag isn't dropped as the pointer crosses a
/// window), the fly camera and the sun.
pub struct BasePlugin;

impl Plugin for BasePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight {
            brightness: crate::grade::AMBIENT,
            ..default()
        })
        .add_plugins((
            crate::terrain::TerrainPlugin,
            crate::scenery::SceneryPlugin,
            crate::sky::SkyPlugin,
            crate::map::MapPlugin,
            EguiPlugin::default(),
            crate::ui::GlyphsInTimePlugin,
            crate::ui::ShieldPlugin { pointer: false },
            camera::FlyCameraPlugin,
            // The map's edge barricades, where the game has them.
            crate::terrain::edge::EdgePlugin,
        ))
        .add_systems(Startup, base_setup);
    }
}

fn base_setup(mut commands: Commands, mut map: ResMut<crate::map::MapView>) {
    crate::spawn_sun(&mut commands);
    map.click = Some("fly there");
}

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        // Gerach unless the app put another map in (`bin/editor.rs` does, from its
        // command line).
        if !app.world().contains_resource::<MapFiles>()
            && let Err(e) = MapFiles::gerach().load_into(app)
        {
            panic!("Couldn't read the map: {e}");
        }
        app.add_plugins((
            BasePlugin,
            index::IndexPlugin,
            overlay::OverlayPlugin,
            tools::ToolsPlugin,
            panel::PanelPlugin,
            bake::BakePlugin,
            conflicts::ConflictsPlugin,
            chunks::ChunksPlugin,
        ))
        .add_systems(PreStartup, load);
    }
}

/// Reads the map file; without it there's nothing to edit.
fn load(mut commands: Commands, files: Res<MapFiles>, terrain: Res<Terrain>) {
    let path = files.osm.clone();
    let started = std::time::Instant::now();
    match doc::Doc::load(path.clone(), frame(&terrain)) {
        Ok(doc) => {
            info!(
                "Read {} in {:.1} s: {} nodes, {} ways",
                path.display(),
                started.elapsed().as_secs_f32(),
                doc.osm.nodes.len(),
                doc.osm.ways.len()
            );
            commands.insert_resource(doc);
        }
        Err(e) => panic!("Couldn't read the map file {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_are_named_on_the_command_line() {
        let other = MapFiles::from_arg("harbour");
        assert!(other.osm.ends_with("map/harbour.osm"));
        assert!(other.terrain.ends_with("assets/harbour.terrain"));
        assert!(other.conflicts.ends_with("map/harbour.conflicts.gpx"));
        let file = MapFiles::from_arg("elsewhere/harbour.osm");
        assert_eq!(file.osm, PathBuf::from("elsewhere/harbour.osm"));
        assert_eq!(
            file.conflicts,
            PathBuf::from("elsewhere/harbour.conflicts.gpx")
        );
        assert_eq!(file.terrain, other.terrain);
        assert!(MapFiles::is_map("gerach") && MapFiles::is_map("x/y.terrain"));
        assert!(!MapFiles::is_map("route.txt") && !MapFiles::is_map("nowhere"));
    }
}
