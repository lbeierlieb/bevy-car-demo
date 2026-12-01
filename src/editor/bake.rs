//! Re-baking from the editor (F5 or the panel's button): saves the map file, runs the
//! bake (`cargo run --release` in `tools/bake`, so it's built first if needed; the built
//! binary if there's no cargo) into the open map's `assets/<name>.terrain`, with the centre
//! and size the baked map says, and reloads the map in place.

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
    job: Option<Job>,
    /// How the last one went: what it said last, and whether it worked.
    pub last: Option<(bool, String)>,
}

struct Job {
    child: Child,
    started: Instant,
    /// How long it's expected to take (s).
    expected: f32,
    output: Arc<Mutex<Vec<String>>>,
}

/// How long a bake of the map is expected to take (s): as long as its last one did
/// (`last`), else an estimate from the map (`estimate`).
fn expected(last: Option<String>, terrain: &Terrain) -> f32 {
    last.and_then(|text| text.trim().parse::<f32>().ok())
        .filter(|seconds| *seconds > 0.0)
        .unwrap_or_else(|| estimate(terrain))
}

impl Bake {
    /// While one runs: seconds since it started, and its last line of output.
    pub fn running(&self) -> Option<(f32, String)> {
        let job = self.job.as_ref()?;
        let last = job.output.lock().ok()?.last().cloned().unwrap_or_default();
        Some((job.started.elapsed().as_secs_f32(), last))
    }

    /// How far along the running bake is (0..0.97), by the time it's expected to take.
    pub fn progress(&self, elapsed: f32) -> f32 {
        let expected = self.job.as_ref().map_or(1.0, |job| job.expected);
        (elapsed / expected).min(0.97)
    }
}

/// A first bake's guess (s): Gerach's 3474 roads (not counting paths) take about 25 s and
/// the time grows with the square of the roads (Dresden's 8733: about 2.5 min), whatever
/// the map's area.
fn estimate(terrain: &Terrain) -> f32 {
    let roads = terrain.roads.iter().filter(|r| !r.path).count() as f32 / 3474.0;
    (25.0 * roads * roads).max(5.0)
}

/// The bake's arguments: map file, centre, size, output. The centre and size are the
/// baked map's (the zone follows from the centre: the bake picks the region).
fn arguments(files: &MapFiles, terrain: &Terrain) -> Vec<String> {
    let center = super::frame(terrain).center;
    vec![
        files.osm.display().to_string(),
        center.0.to_string(),
        center.1.to_string(),
        terrain.bake_size(),
        files.terrain.display().to_string(),
    ]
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
    if !std::mem::take(&mut bake.requested) || bake.job.is_some() {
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
    // built with; then run.
    let manifest = repo_file("tools/bake/Cargo.toml");
    let binary = repo_file("tools/bake/target/release/bake");
    let mut script = Command::new("sh");
    script
        .env_remove("CARGO_TARGET_DIR")
        .arg("-c")
        .arg(BUILD_AND_RUN)
        .arg(&binary)
        .arg(&manifest)
        .args(&arguments);
    let spawned = spawn(script).or_else(|_| {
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
                output,
            });
            bake.last = None;
            tools.status = "Baking…".into();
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
    doc: Res<Doc>,
    files: Res<MapFiles>,
) {
    let Some(job) = &mut bake.job else {
        return;
    };
    let status = match job.child.try_wait() {
        Ok(None) => return,
        Ok(Some(status)) => status,
        Err(e) => {
            bake.job = None;
            bake.last = Some((false, format!("Lost the bake: {e}")));
            return;
        }
    };
    let seconds = job.started.elapsed().as_secs_f32();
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
            let _ = TIMES.save(&files.name, &format!("{seconds:.0}\n"));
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

    /// F5 bakes Gerach with what the README says it's baked with.
    #[test]
    fn gerach_is_baked_with_its_own_centre_and_size() {
        let files = MapFiles::gerach();
        let arguments = arguments(&files, &Terrain::baked());
        assert_eq!(arguments[1..4], ["50.0118569", "10.8455963", "9600x8448"]);
        assert!(arguments[0].ends_with("map/gerach.osm"));
        assert!(arguments[4].ends_with("assets/gerach.terrain"));
    }

    /// The progress bar expects the last bake's time, else ~25 s for Gerach and ~2.5 min
    /// for a map with Dresden's count of roads.
    #[test]
    fn a_bake_is_expected_to_take_as_long_as_the_last() {
        let gerach = Terrain::baked();
        assert!((expected(None, &gerach) - 25.0).abs() < 1.0);
        assert_eq!(expected(Some("140\n".into()), &gerach), 140.0);
        assert!((expected(Some("garbage".into()), &gerach) - 25.0).abs() < 1.0);
        let mut more = gerach.clone();
        let roads = gerach.roads.iter().filter(|r| !r.path);
        more.roads = roads.cycle().take(8733).cloned().collect();
        assert!((140.0..170.0).contains(&expected(None, &more)));
    }
}
