//! The chunk view (C, or "Chunks" in the panel): choose which chunks are on the map, on
//! a full-window map of the baked map and the real country round it, and save the list
//! (`map/<name>.chunks`, beside the map file). See "Chunks" in `src/editor/CLAUDE.md`.
//!
//! - `selection`: the grid, the chosen chunks with undo, the file, the edge distance.
//! - `protect`: chunks something placed holds (shops, events, routes, the spawn).
//! - `edge`: the barricades' and the rescue line the selection makes, and its barricades.
//! - `overview`: the real country round the map, from Overpass.
//! - `view`: drawing it and what the mouse and keys do.

pub mod edge;
pub mod overview;
pub mod protect;
pub mod selection;
mod view;

use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;

use super::MapFiles;
use crate::map::{MapLine, MapLines, MapMark, MapMarks, MapView};
use crate::terrain::{RoadClass, Spawn, Terrain};
use edge::Edge;
use overview::Fetch;
use protect::Protected;
use selection::{Chunks, Grid};

/// The barricades' line and the rescue line, and a barricade, in the view and on the map.
const BARRICADE_LINE: [u8; 3] = [255, 170, 40];
const RESCUE_LINE: [u8; 3] = [255, 90, 90];
const BARRICADE: [u8; 3] = [230, 30, 30];

pub struct ChunksPlugin;

impl Plugin for ChunksPlugin {
    fn build(&self, app: &mut App) {
        let world = app.world();
        let (terrain, files) = (world.resource::<Terrain>(), world.resource::<MapFiles>());
        let view = ChunkView::load(terrain, files);
        app.insert_resource(view)
            .add_systems(
                PreUpdate,
                shield
                    .after(bevy::input::InputSystems)
                    .after(crate::ui::Shield),
            )
            .add_systems(Update, (toggle, prepare, work_out).chain())
            .add_systems(
                EguiPrimaryContextPass,
                view::draw.run_if(|view: Res<ChunkView>| view.open),
            );
    }
}

/// What to show besides the chunks.
pub struct Show {
    pub overview: bool,
    pub grid: bool,
    pub protected: bool,
}

#[derive(Resource)]
pub struct ChunkView {
    pub open: bool,
    /// Opened this frame (its key isn't taken as closing it again).
    fresh: bool,
    pub chunks: Chunks,
    /// The chunk list's file.
    path: PathBuf,
    /// What holds chunks, worked out when first opened (only on Gerach, whose lists
    /// the repo has).
    protected: Option<Protected>,
    gerach: bool,
    overview: Option<Fetch>,
    /// What's worked out from the selection, and for which (revision, map, overview).
    edge: Edge,
    narrow: Vec<IVec2>,
    islands: Vec<Vec<IVec2>>,
    worked_out: Option<(u64, u64, bool)>,
    /// Map point in the middle of the window, metres per point (0: fit on opening).
    center: Vec2,
    scale: f32,
    drag: Option<view::Drag>,
    /// The last thing said (good or not).
    message: Option<(bool, String)>,
    show: Show,
}

impl ChunkView {
    /// The map's chunk list (on its own origin), or (none yet) the baked map's chunks.
    fn load(terrain: &Terrain, files: &MapFiles) -> ChunkView {
        let path = files.osm.with_extension("chunks");
        let (mut chunks, message) = match std::fs::read_to_string(&path) {
            Ok(text) => match Chunks::parse(&text) {
                Ok((origin, rects)) => {
                    let origin = origin.unwrap_or(terrain.grid_origin());
                    let grid = Grid::new(origin, terrain.chunk_side());
                    (Chunks::from_rects(grid, &rects), None)
                }
                Err(e) => (
                    Chunks::baked(terrain),
                    Some((
                        false,
                        format!("{}: {e}; the baked map instead", path.display()),
                    )),
                ),
            },
            Err(_) => (Chunks::baked(terrain), None),
        };
        chunks.mark_baked(terrain);
        ChunkView {
            open: false,
            fresh: false,
            chunks,
            path,
            protected: None,
            gerach: *files == MapFiles::gerach(),
            overview: None,
            edge: Edge::default(),
            narrow: Vec::new(),
            islands: Vec::new(),
            worked_out: None,
            center: Vec2::ZERO,
            scale: 0.0,
            drag: None,
            message,
            show: Show {
                overview: true,
                grid: true,
                protected: false,
            },
        }
    }

    pub fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.fresh = true;
        }
    }

    fn save(&mut self) {
        let shown = self.path.display();
        self.message = Some(match std::fs::write(&self.path, self.chunks.write()) {
            Ok(()) => {
                self.chunks.saved = self.chunks.revision;
                (true, format!("Saved {shown}"))
            }
            Err(e) => (false, format!("Couldn't write {shown}: {e}")),
        });
    }
}

/// C opens the view (not over the map, M, nor Ctrl+C).
fn toggle(keys: Res<ButtonInput<KeyCode>>, map: Res<MapView>, mut view: ResMut<ChunkView>) {
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if !view.open && !map.open && !ctrl && keys.just_pressed(KeyCode::KeyC) {
        view.open();
    }
}

/// While the view is open the editor gets no keys (it reads its own from egui); the
/// pointer is the view's anyway, as it covers the window.
fn shield(view: Res<ChunkView>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if view.open {
        keys.reset_all();
    }
}

/// On opening: what holds chunks, and the overview's fetch.
fn prepare(
    mut view: ResMut<ChunkView>,
    terrain: Res<Terrain>,
    spawn: Res<Spawn>,
    files: Res<MapFiles>,
) {
    if !view.open {
        return;
    }
    if view.protected.is_none() {
        let started = std::time::Instant::now();
        let places = if view.gerach {
            let read = |name: &str| {
                std::fs::read_to_string(super::repo_file(name)).unwrap_or_else(|e| {
                    warn!("Chunks: {name}: {e}");
                    String::new()
                })
            };
            let (shops, events) = (read("assets/shops.cfg"), read("assets/events.cfg"));
            protect::places(&terrain, &shops, &events, &spawn)
        } else {
            // Other maps' lists aren't in the repo: only the spawn.
            protect::places(&terrain, "", "", &spawn)
        };
        view.protected = Some(Protected::new(&view.chunks.grid, &places));
        info!(
            "Chunks of {}: {} places hold chunks ({:.1} s)",
            files.name,
            places.len(),
            started.elapsed().as_secs_f32()
        );
    }
    if view.overview.is_none() {
        view.overview = Some(Fetch::start(super::frame(&terrain)));
    }
    if let Some(fetch) = &mut view.overview {
        fetch.poll();
    }
}

/// The edge, narrow parts and islands of the selection as it stands, whenever it (or
/// the map, or the overview) changed; its lines also on the map (M).
fn work_out(
    mut view: ResMut<ChunkView>,
    terrain: Res<Terrain>,
    mut lines: ResMut<MapLines>,
    mut marks: ResMut<MapMarks>,
) {
    let key = (
        view.chunks.revision,
        terrain.fingerprint,
        matches!(view.overview, Some(Fetch::Ready(_))),
    );
    if view.worked_out == Some(key) {
        return;
    }
    // Which chunks are baked (the map may have been baked since).
    view.chunks.mark_baked(&terrain);
    let overview = match &view.overview {
        Some(Fetch::Ready(overview)) => Some(overview),
        _ => None,
    };
    let grid = view.chunks.grid;
    let chunks = &view.chunks;
    let baked = (terrain.roads.iter())
        .filter(|r| r.for_cars() && r.class != RoadClass::Track)
        .map(|r| &r.points[..]);
    let mut edge = Edge::new(chunks, baked);
    // The overview's main roads have barricades where the baked map has none of its own.
    let outside_baked = |p: &Vec2| !chunks.is_baked(grid.chunk_at(*p));
    for line in overview.into_iter().flat_map(|o| &o.lines) {
        use overview::Kind::*;
        if matches!(line.kind, Motorway | Trunk | Primary) {
            let found = edge::crossings(chunks, &line.points);
            edge.marks.extend(found.into_iter().filter(outside_baked));
        }
    }
    let narrow = chunks.narrow();
    let islands = chunks.islands();
    let line = |points: &Vec<Vec2>, color: [u8; 3], width: f32| MapLine {
        points: points.clone(),
        color,
        width,
    };
    let map_lines = (edge.barricades.iter().map(|l| line(l, BARRICADE_LINE, 2.0)))
        .chain(edge.rescue.iter().map(|l| line(l, RESCUE_LINE, 1.5)))
        .collect();
    lines.0.insert("chunk edge", map_lines);
    let map_marks = (edge.marks.iter())
        .map(|&at| MapMark {
            at,
            color: BARRICADE,
            label: String::new(),
            label_below: 0.0,
            radius: 3.0,
        })
        .collect();
    marks.0.insert("chunk edge", map_marks);
    view.edge = edge;
    view.narrow = narrow;
    view.islands = islands;
    view.worked_out = Some(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C opens the view, Ctrl+C doesn't.
    #[test]
    fn only_c_alone_opens_the_view() {
        for (ctrl, opens) in [(true, false), (false, true)] {
            let mut keys = ButtonInput::default();
            if ctrl {
                keys.press(KeyCode::ControlLeft);
            }
            keys.press(KeyCode::KeyC);
            let mut app = App::new();
            app.insert_resource(keys)
                .init_resource::<MapView>()
                .insert_resource(ChunkView::load(&Terrain::flat(), &MapFiles::gerach()))
                .add_systems(Update, toggle);
            app.update();
            assert_eq!(app.world().resource::<ChunkView>().open, opens, "{ctrl}");
        }
    }
}
