//! Re-baking from the editor (F5 or the panel's button): saves the map file, runs the
//! bake (`cargo run --release` in `tools/bake`, so it's built first if needed; the built
//! binary if there's no cargo) into the open map's `assets/<name>.terrain`, with the centre
//! and size the baked map says, and reloads the map in place. "Import and bake" first adds
//! OSM data to the map file, which the open `Doc` then takes up; it can't be saved before.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::prelude::*;

use super::conflicts::Conflicts;
use super::doc::Doc;
use super::tools::Tools;
use super::{MapFiles, repo_file};
use crate::map::MapView;
use crate::scenery::Reload;
use crate::terrain::Terrain;

/// How long the last bake of each map took (s), for the progress bar: a file per map
/// (`~/.cache/car-sim/bake-times/<name>.seconds`).
const TIMES: crate::storage::Folder = crate::storage::Folder {
    cache: true,
    name: "bake-times",
    extension: "seconds",
    web_prefix: "car-sim-bake-time:",
};
/// Output lines kept.
const KEEP_LINES: usize = 200;

pub struct BakePlugin;

impl Plugin for BakePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bake>()
            .add_systems(Update, (start, poll));
    }
}

#[derive(Resource, Default)]
pub struct Bake {
    /// Set by the panel (or F5) to start one.
    pub requested: bool,
    /// Set by the chunk view's "Import and bake": first fetch OSM for the listed chunks the
    /// map file has nothing for (`bake import` with the list), then bake.
    pub import_requested: bool,
    job: Option<Job>,
    /// How the last one went: what it said last, and whether it worked.
    pub last: Option<(bool, String)>,
}

struct Job {
    child: Child,
    started: Instant,
    /// How long the bake is expected to take (s).
    expected: f32,
    /// It imports first; when (s) the bake after it started.
    import: bool,
    bake_since: Option<f32>,
    output: Arc<Mutex<Vec<String>>>,
}

/// The bake's first line (`terrain from …`): the import before it is done.
const BAKE_STARTS: &str = "terrain from";

/// How long a bake of the map is expected to take (s): as long as its last one did
/// (`last`), else an estimate from the map (`estimate`).
fn expected(last: Option<String>, terrain: &Terrain) -> f32 {
    last.and_then(|text| text.trim().parse::<f32>().ok())
        .filter(|seconds| *seconds > 0.0)
        .unwrap_or_else(|| estimate(terrain))
}

/// Where a running job is: importing (box k of n fetched), or baking since `since` s.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Importing(f32),
    Baking { since: f32 },
}

impl Bake {
    /// While one runs: seconds since it started, and its last line of output.
    pub fn running(&self) -> Option<(f32, String)> {
        let job = self.job.as_ref()?;
        let last = job.output.lock().ok()?.last().cloned().unwrap_or_default();
        Some((job.started.elapsed().as_secs_f32(), last))
    }

    fn phase(&self) -> Phase {
        let Some(job) = &self.job else {
            return Phase::Baking { since: 0.0 };
        };
        let lines = job.output.lock().map(|l| l.clone()).unwrap_or_default();
        phase_of(job.import, &lines, job.bake_since)
    }

    /// How far along the running job is (0..0.97): the import by its boxes (the first
    /// tenth), the bake by the time it's expected to take.
    pub fn progress(&self, elapsed: f32) -> f32 {
        let expected = self.job.as_ref().map_or(1.0, |job| job.expected);
        let import = self.job.as_ref().is_some_and(|job| job.import);
        let share = if import { 0.1 } else { 0.0 };
        match self.phase() {
            Phase::Importing(done) => share * done,
            Phase::Baking { since } => {
                (share + (1.0 - share) * (elapsed - since) / expected).min(0.97)
            }
        }
    }

    /// What the running job is doing, for its progress bar.
    pub fn doing(&self, elapsed: f32) -> String {
        match self.phase() {
            Phase::Importing(_) => format!("Importing OSM… {elapsed:.0} s"),
            Phase::Baking { .. } => format!("Baking… {elapsed:.0} s"),
        }
    }
}

/// The phase a job is in: an import's `box k of n` lines until the bake started (at
/// `bake_since` s), then the bake.
fn phase_of(import: bool, lines: &[String], bake_since: Option<f32>) -> Phase {
    if !import {
        return Phase::Baking { since: 0.0 };
    }
    if let Some(since) = bake_since {
        return Phase::Baking { since };
    }
    let done = (lines.iter().rev())
        .find_map(|l| {
            let rest = l.strip_prefix("box ")?;
            let (k, rest) = rest.split_once(" of ")?;
            let n = rest.split(':').next()?;
            Some((k.parse::<f32>().ok()? - 1.0) / n.parse::<f32>().ok()?)
        })
        .unwrap_or(0.0);
    Phase::Importing(done)
}

/// A first bake's guess (s): the larger of what its roads take (3548 roads, not counting
/// paths, about 25 s, growing with their square: 8733 about 2.5 min) and what the rectangle
/// round its chunks takes (the bake works on all of it: Gerach's 195 × 176 chunks about
/// 2 min).
fn estimate(terrain: &Terrain) -> f32 {
    let roads = terrain.roads.iter().filter(|r| !r.path).count() as f32 / 3548.0;
    let rectangle = terrain.chunk_count() as f32 / (195.0 * 176.0);
    (25.0 * roads * roads).max(120.0 * rectangle).max(5.0)
}

/// The bake's arguments: map file, centre, chunks, output. The centre is the baked map's
/// (the zone follows from the centre: the bake picks the region); the chunks are the
/// map's chunk list (`map/<name>.chunks`) if it has one, else the baked rectangle's size.
fn arguments(files: &MapFiles, terrain: &Terrain) -> Vec<String> {
    let center = super::frame(terrain).center;
    let list = files.osm.with_extension("chunks");
    let chunks = if list.exists() {
        list.display().to_string()
    } else {
        terrain.bake_size()
    };
    vec![
        files.osm.display().to_string(),
        center.0.to_string(),
        center.1.to_string(),
        chunks,
        files.terrain.display().to_string(),
    ]
}

/// The import's arguments before a bake (`arguments`): OSM for the listed chunks the map
/// file has nothing for yet.
fn import_arguments(bake: &[String]) -> Vec<String> {
    let mut import = vec!["import".to_string()];
    import.extend_from_slice(&bake[1..4]);
    import.push(bake[0].clone());
    import
}
fn start(
    keys: Res<ButtonInput<KeyCode>>,
    mut bake: ResMut<Bake>,
    mut doc: ResMut<Doc>,
    mut tools: ResMut<Tools>,
    files: Res<MapFiles>,
    terrain: Res<Terrain>,
) {
    if keys.just_pressed(KeyCode::F5) {
        bake.requested = true;
    }
    let import = std::mem::take(&mut bake.import_requested);
    if !(std::mem::take(&mut bake.requested) || import) || bake.job.is_some() {
        return;
    }
    if doc.dirty
        && let Err(e) = doc.save()
    {
        tools.status = format!("Couldn't save: {e}");
        return;
    }
    let arguments = arguments(&files, &terrain);
    // Built first if cargo is there (`cargo build`: the dev shell's `cargo run` adds a
    // profile of its own), where `tools/bake` builds it by itself, whatever this app was
    // built with; then run (the import first, if asked for).
    let manifest = repo_file("tools/bake/Cargo.toml");
    let binary = repo_file("tools/bake/target/release/bake");
    let mut script = Command::new("sh");
    script
        .env_remove("CARGO_TARGET_DIR")
        .arg("-c")
        .arg(if import {
            BUILD_IMPORT_AND_RUN
        } else {
            BUILD_AND_RUN
        })
        .arg(&binary)
        .arg(&manifest);
    if import {
        script.args(import_arguments(&arguments));
    }
    script.args(&arguments);
    let spawned = spawn(script).or_else(|e| {
        if import {
            return Err(e);
        }
        let mut built = Command::new(&binary);
        built.args(&arguments);
        spawn(built)
    });
    match spawned {
        Ok((child, output)) => {
            bake.job = Some(Job {
                child,
                started: Instant::now(),
                expected: expected(TIMES.load(&files.name), &terrain),
                import,
                bake_since: None,
                output,
            });
            bake.last = None;
            doc.importing = import;
            tools.status = if import {
                "Importing and baking…"
            } else {
                "Baking…"
            }
            .into();
        }
        Err(e) => {
            bake.last = Some((false, format!("Couldn't start the bake: {e}")));
        }
    }
}

/// `sh -c` script: $0 is the bake's binary, $1 its manifest, the rest its arguments.
const BUILD_AND_RUN: &str = r#"if command -v cargo >/dev/null; then
    cargo build --release --manifest-path "$1" || exit 1
fi
shift
exec "$0" "$@""#;

/// As `BUILD_AND_RUN`, the import's five arguments (`import_arguments`) before the bake's.
const BUILD_IMPORT_AND_RUN: &str = r#"if command -v cargo >/dev/null; then
    cargo build --release --manifest-path "$1" || exit 1
fi
shift
"$0" "$1" "$2" "$3" "$4" "$5" || exit 1
shift 5
exec "$0" "$@""#;

type Output = Arc<Mutex<Vec<String>>>;

/// Starts a command with its output (both streams) collected line by line.
fn spawn(mut command: Command) -> std::io::Result<(Child, Output)> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()?;
    let output: Output = Arc::default();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|s| Box::new(s) as _),
        child.stderr.take().map(|s| Box::new(s) as _),
    ];
    for stream in streams.into_iter().flatten() {
        let output = output.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if let Ok(mut lines) = output.lock() {
                    lines.push(line);
                    if lines.len() > KEEP_LINES {
                        lines.remove(0);
                    }
                }
            }
        });
    }
    Ok((child, output))
}

#[allow(clippy::too_many_arguments)]
fn poll(
    mut commands: Commands,
    mut bake: ResMut<Bake>,
    mut tools: ResMut<Tools>,
    mut map: ResMut<MapView>,
    mut conflicts: ResMut<Conflicts>,
    mut reload: MessageWriter<Reload>,
    mut doc: ResMut<Doc>,
    files: Res<MapFiles>,
) {
    let Some(job) = &mut bake.job else {
        return;
    };
    // When the bake after an import starts (for the progress bar and its time).
    if job.import && job.bake_since.is_none() {
        let started = (job.output.lock().ok())
            .is_some_and(|lines| lines.iter().any(|l| l.starts_with(BAKE_STARTS)));
        if started {
            job.bake_since = Some(job.started.elapsed().as_secs_f32());
        }
    }
    let ended = job.child.try_wait();
    // The import is over: it has written the map file, or failed before it did.
    if doc.importing && (job.bake_since.is_some() || !matches!(ended, Ok(None))) {
        match doc.take_up_import() {
            Ok(added) => info!("The import added {added} elements"),
            Err(e) => {
                error!("Couldn't read the imported map file: {e}");
                tools.status = format!(
                    "Couldn't read the imported map file, saving would undo the import: {e}"
                );
            }
        }
    }
    let status = match ended {
        Ok(None) => return,
        Ok(Some(status)) => status,
        Err(e) => {
            bake.job = None;
            bake.last = Some((false, format!("Lost the bake: {e}")));
            return;
        }
    };
    let seconds = job.started.elapsed().as_secs_f32();
    let baking = seconds - job.bake_since.unwrap_or(0.0);
    let lines = job.output.lock().map(|l| l.clone()).unwrap_or_default();
    bake.job = None;
    if !status.success() {
        let tail = lines[lines.len().saturating_sub(8)..].join("\n");
        bake.last = Some((false, format!("The bake failed ({status}):\n{tail}")));
        tools.status = "The bake failed".into();
        return;
    }
    match Terrain::read(&files.terrain) {
        Ok(terrain) => {
            commands.insert_resource(terrain);
            reload.write(Reload);
            map.rebuild();
            conflicts.reload(&files.conflicts, doc.frame);
            let summary = lines
                .iter()
                .rev()
                .find(|l| l.starts_with("wrote"))
                .cloned()
                .unwrap_or_default();
            bake.last = Some((true, format!("Baked in {seconds:.0} s. {summary}")));
            let _ = TIMES.save(&files.name, &format!("{baking:.0}\n"));
            tools.status = "Baked and reloaded".into();
        }
        Err(e) => {
            bake.last = Some((false, format!("Couldn't load the new map: {e}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F5 bakes Gerach with what the notes say it's baked with: its centre and its
    /// chunk list; "Import and bake" imports for the same list first.
    #[test]
    fn gerach_is_baked_with_its_own_centre_and_chunks() {
        let files = MapFiles::gerach();
        let arguments = arguments(&files, &Terrain::baked());
        assert_eq!(arguments[1..3], ["50.0118569", "10.8455963"]);
        assert!(arguments[0].ends_with("map/gerach.osm"));
        assert!(arguments[3].ends_with("map/gerach.chunks"));
        assert!(arguments[4].ends_with("assets/gerach.terrain"));
        let import = import_arguments(&arguments);
        assert_eq!(import[0], "import");
        assert_eq!(import[1..4], arguments[1..4]);
        assert_eq!(import[4], arguments[0]);
    }

    /// What an import wrote into the map file is in the open document when it's done, also
    /// if the bake after it fails; an edit made meanwhile (and what was deleted) stays, and
    /// can't be saved over the file before.
    #[test]
    fn an_import_is_taken_up_beside_unsaved_edits() {
        let dir = std::env::temp_dir().join(format!("car-sim-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("map.osm");
        let node = |id: i64| format!("<node id='{id}' version='1' lat='50.0' lon='10.8' />");
        let file = |nodes: &str| format!("<osm version='0.6'>{nodes}</osm>");
        std::fs::write(&path, file(&(node(-1) + &node(1) + &node(2)))).unwrap();
        let mut doc = Doc::load(path.clone(), crate::osm::Frame::around(50.0, 10.8)).unwrap();
        doc.importing = true;
        doc.edit("edit", |e| {
            e.move_node(1, Vec2::new(50.0, 0.0));
            e.delete_node(2);
            e.delete_node(-1);
        });
        let moved = doc.pos(1).unwrap();
        doc.save().unwrap_err();

        let imported = file(&(node(-1) + &node(1) + &node(2) + &node(3)));
        let mut script = Command::new("sh");
        script
            .args(["-c", r#"printf %s "$1" > "$2"; exit 1"#, "import"])
            .arg(&imported)
            .arg(&path);
        let (child, output) = spawn(script).unwrap();
        let mut app = App::new();
        app.insert_resource(Bake {
            job: Some(Job {
                child,
                started: Instant::now(),
                expected: 1.0,
                import: true,
                bake_since: None,
                output,
            }),
            ..default()
        })
        .insert_resource(doc)
        .insert_resource(MapFiles::from_arg(path.to_str().unwrap()))
        .init_resource::<Tools>()
        .init_resource::<MapView>()
        .init_resource::<Conflicts>()
        .add_message::<Reload>()
        .add_systems(Update, poll);
        while app.world().resource::<Bake>().running().is_some() {
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(
            app.world().resource::<Bake>().last,
            Some((false, _))
        ));

        let mut doc = app.world_mut().resource_mut::<Doc>();
        assert!(doc.node(3).is_some() && doc.pos(3).is_some());
        assert_eq!(doc.pos(1), Some(moved));
        assert!(doc.dirty && doc.can_undo().is_some());
        doc.save().unwrap();
        let saved = Doc::load(path, doc.frame).unwrap();
        assert!(saved.node(3).is_some() && saved.pos(1).unwrap().distance(moved) < 0.05);
        assert!(saved.node(2).is_none() && saved.node(-1).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An import's progress is its boxes, then the bake's from when it started.
    #[test]
    fn an_import_then_a_bake_show_their_progress() {
        let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(phase_of(false, &[], None), Phase::Baking { since: 0.0 });
        assert_eq!(phase_of(true, &[], None), Phase::Importing(0.0));
        let some = lines(&[
            "12 of the … boxes",
            "box 3 of 4: chunks [1, 2, 3, 4]",
            "cached x",
        ]);
        assert_eq!(phase_of(true, &some, None), Phase::Importing(0.5));
        assert_eq!(
            phase_of(true, &some, Some(12.0)),
            Phase::Baking { since: 12.0 }
        );
    }

    /// The progress bar expects the last bake's time, else ~2 min for Gerach and ~2.5 min
    /// for a map with 8733 roads.
    #[test]
    fn a_bake_is_expected_to_take_as_long_as_the_last() {
        let gerach = Terrain::baked();
        assert!((expected(None, &gerach) - 120.0).abs() < 1.0);
        assert_eq!(expected(Some("140\n".into()), &gerach), 140.0);
        assert!((expected(Some("garbage".into()), &gerach) - 120.0).abs() < 1.0);
        let mut more = gerach.clone();
        let roads = gerach.roads.iter().filter(|r| !r.path);
        more.roads = roads.cycle().take(8733).cloned().collect();
        assert!((140.0..170.0).contains(&expected(None, &more)));
    }
}
