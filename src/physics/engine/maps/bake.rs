//! Baking the maps (not built for the web): the grid, the cycle simulation at every point
//! of it, spread over the cores; only on the server's baking threads (`check_baker`).
//! Its text is in the maps' fingerprint, as `maps.rs`'s is.

use super::super::cycle::{Conditions, Cylinder};
use super::super::hardware::EngineHardware;
use super::super::table::Table;
use super::super::{AMBIENT_PRESSURE, AMBIENT_TEMPERATURE, R_AIR};
use super::{EngineMaps, LOAD_TABLES, LoadMaps};

/// Conditions the maps are baked at: intake air and coolant temperatures (K), and the
/// fuel's octane number. The knock limit's shifts (`knock_limit_shift`) start from them.
const REFERENCE_CHARGE: f64 = 300.0;
const REFERENCE_COOLANT: f64 = 363.0;
const REFERENCE_OCTANE: f64 = 95.0;
/// Exhaust pressures simulated (Pa): the ratio axis reaches pressures no engine sees.
const EXHAUST_RANGE: (f64, f64) = (10e3, 800e3);

thread_local! {
    /// Whether this thread may bake (the server's baking threads; any in tests unless
    /// one says it's the game's, `game_side_here`), and how many bakes started on it
    /// where none may.
    static BAKER: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(test)) };
    static STRAY: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// This thread bakes maps: one of the server's baking threads.
pub fn bakes_here() {
    BAKER.set(true);
}

/// In a test, this thread is the game's, which never bakes: a bake started on it counts
/// (`stray_bakes`).
#[cfg(test)]
pub fn game_side_here() {
    BAKER.set(false);
    STRAY.set(0);
}

/// How many bakes started on this thread where none may.
#[cfg(test)]
pub fn stray_bakes() -> u32 {
    STRAY.get()
}

/// The game never bakes (on the web it couldn't: a whole bake in one frame): a bake on a
/// thread that isn't one of the server's baking threads is a bug. Logged as an error,
/// counted (for the tests) and, in debug builds, a panic.
fn check_baker() {
    if !BAKER.get() {
        STRAY.set(STRAY.get() + 1);
        bevy::log::error!("Engine maps baked outside the server's baking threads");
        debug_assert!(
            false,
            "engine maps baked outside the server's baking threads"
        );
    }
}

/// Grid of the baked maps, in rpm.
fn rpm_axis() -> Vec<f32> {
    (0..20).map(|i| i as f32 * 500.0).collect()
}

/// Intake manifold pressure (Pa).
fn pressure_axis() -> Vec<f32> {
    [
        10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0, 130.0, 160.0, 200.0,
        250.0, 300.0,
    ]
    .map(|kpa| kpa * 1000.0)
    .to_vec()
}

/// Exhaust over intake manifold pressure; coarser with cam phasers, whose phase axes
/// multiply the grid.
fn ratio_axis(phasers: bool) -> Vec<f32> {
    if phasers {
        vec![0.5, 0.85, 1.15, 1.6, 3.0, 10.0]
    } else {
        vec![
            0.5, 0.7, 0.85, 1.0, 1.15, 1.3, 1.6, 2.0, 3.0, 4.0, 6.0, 10.0,
        ]
    }
}

/// Air per cycle relative to filling the displacement at ambient conditions.
fn load_axis() -> Vec<f32> {
    vec![
        0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.8, 1.0, 1.2, 1.5, 2.0, 2.5, 3.0,
    ]
}

/// A cam phaser's positions from 0 to `range` (crank degrees), or just 0 without one.
/// Three points keep the bake short: with both phasers they make the VE grid 9 times
/// bigger.
fn phase_axis(range: f32) -> Vec<f32> {
    if range > 0.0 {
        vec![0.0, range / 2.0, range]
    } else {
        vec![0.0]
    }
}

impl EngineMaps {
    /// Bakes the maps by simulating cycles all over the grid, on all cores (only on the
    /// server's baking threads, see `check_baker`).
    pub fn bake(hardware: &EngineHardware) -> Self {
        let mut bake = Bake::new(hardware);
        loop {
            if let Some(maps) = bake.advance(usize::MAX) {
                return maps;
            }
        }
    }
}

/// Baking the maps a batch of grid points at a time: first the volumetric efficiency,
/// then the maps by load (which find their intake pressures in it).
pub struct Bake {
    hardware: EngineHardware,
    /// Grid points of the VE tables (cam profile and point), and their values so far.
    ve_points: Vec<(usize, Vec<f32>)>,
    ve_values: Vec<f32>,
    /// The VE tables once they're done.
    ve: Vec<Table>,
    /// Grid points of the maps by load (cam profile and point), and their values so far
    /// (in `LoadMaps::NAMES`'s order).
    load_points: Vec<(usize, Vec<f32>)>,
    load_values: Vec<[f32; LOAD_TABLES]>,
}

impl Bake {
    pub fn new(hardware: &EngineHardware) -> Self {
        check_baker();
        let axes = ve_axes(hardware);
        let ve_points = (0..hardware.cams.len())
            .flat_map(|profile| grid(&axes).into_iter().map(move |point| (profile, point)))
            .collect();
        Self {
            hardware: hardware.clone(),
            ve_points,
            ve_values: Vec::new(),
            ve: Vec::new(),
            load_points: (0..hardware.cams.len())
                .flat_map(|profile| grid(&load_axes()).into_iter().map(move |p| (profile, p)))
                .collect(),
            load_values: Vec::new(),
        }
    }

    /// Share of the work done (0..1).
    pub fn progress(&self) -> f32 {
        let done = self.ve_values.len() + self.load_values.len();
        done as f32 / (self.ve_points.len() + self.load_points.len()) as f32
    }

    /// Bakes up to `count` more grid points (on all cores), and returns the maps when it has done the last.
    pub fn advance(&mut self, count: usize) -> Option<EngineMaps> {
        let hardware = &self.hardware;
        let done = self.ve_values.len();
        if done < self.ve_points.len() {
            let batch = &self.ve_points[done..self.ve_points.len().min(done.saturating_add(count))];
            let values = parallel(batch, |(profile, point)| {
                ve_point(hardware, *profile, point)
            });
            self.ve_values.extend(values);
            if self.ve_values.len() == self.ve_points.len() {
                let size = self.ve_points.len() / hardware.cams.len();
                self.ve = self
                    .ve_values
                    .chunks(size)
                    .map(|values| {
                        let axes = ve_axes(hardware);
                        Table::from_parts(axes, values.to_vec()).expect("finite maps")
                    })
                    .collect();
            }
            return None;
        }
        let done = self.load_values.len();
        let end = self.load_points.len().min(done.saturating_add(count));
        let ve = &self.ve;
        let values = parallel(&self.load_points[done..end], |(profile, point)| {
            load_point(hardware, *profile, &ve[*profile], point)
        });
        self.load_values.extend(values);
        (self.load_values.len() == self.load_points.len()).then(|| self.finish())
    }

    fn finish(&mut self) -> EngineMaps {
        let hardware = &self.hardware;
        let size = self.load_values.len() / hardware.cams.len();
        let load = (self.load_values.chunks(size))
            .map(|values| {
                LoadMaps::from_tables(std::array::from_fn(|i| {
                    let values = values.iter().map(|values| values[i]).collect();
                    Table::from_parts(load_axes(), values).expect("finite maps")
                }))
            })
            .collect();
        // Rings and skirts by mean piston speed, more side thrust with shorter rods.
        let rod = 1.0 + 0.5 * (hardware.stroke / (2.0 * hardware.rod_length) - 0.3);
        let friction = Table::bake(vec![rpm_axis()], |p| {
            let speed = 2.0 * hardware.stroke * p[0] / 60.0;
            (60e3 + 4.2e3 * speed + 0.4e3 * speed * speed) * rod
        });
        EngineMaps {
            ve: std::mem::take(&mut self.ve),
            load,
            friction,
        }
    }
}

fn ve_axes(hardware: &EngineHardware) -> Vec<Vec<f32>> {
    vec![
        rpm_axis(),
        pressure_axis(),
        ratio_axis(hardware.intake_phasing > 0.0 || hardware.exhaust_phasing > 0.0),
        phase_axis(hardware.intake_phasing),
        phase_axis(hardware.exhaust_phasing),
    ]
}

fn load_axes() -> Vec<Vec<f32>> {
    vec![rpm_axis(), load_axis()]
}

/// The cycle simulation's conditions at the reference temperatures and fuel.
fn conditions(rpm: f32, intake: f64, exhaust: f64) -> Conditions {
    Conditions {
        rpm: f64::from(rpm),
        intake_pressure: intake,
        exhaust_pressure: exhaust.clamp(EXHAUST_RANGE.0, EXHAUST_RANGE.1),
        intake_temperature: REFERENCE_CHARGE,
        coolant_temperature: REFERENCE_COOLANT,
        octane: REFERENCE_OCTANE,
    }
}

/// Volumetric efficiency on cam profile `profile` at a point of `ve_axes`.
fn ve_point(hardware: &EngineHardware, profile: usize, point: &[f32]) -> f32 {
    let cam = &hardware.cams[profile];
    let cylinder = Cylinder::new(hardware, cam, point[3], point[4]);
    let intake = f64::from(point[1]);
    let conditions = conditions(point[0], intake, intake * f64::from(point[2]));
    let result = cylinder.run(&conditions, None);
    result.volumetric_efficiency(&cylinder, &conditions) as f32
}

/// The maps by load at a point of `load_axes` (in `LoadMaps::NAMES`'s order: MBT,
/// efficiency, knock limit, exhaust temperature and its heat per degree of retard, heat to
/// coolant, peak pressure) on cam profile `profile`, unphased, finding the intake pressure
/// for the load in `ve`, that profile's VE.
fn load_point(
    hardware: &EngineHardware,
    profile: usize,
    ve: &Table,
    point: &[f32],
) -> [f32; LOAD_TABLES] {
    let (rpm, load) = (point[0], point[1]);
    // The exhaust pressure the engine would about have: a little over ambient, or over
    // the boost.
    let exhaust = |intake: f64| {
        let over = if hardware.turbo.is_some() { 1.3 } else { 1.1 };
        (1.05 * f64::from(AMBIENT_PRESSURE)).max(over * intake)
    };
    let reference = AMBIENT_PRESSURE / (R_AIR * AMBIENT_TEMPERATURE);
    let load_at = |intake: f32| {
        let ratio = exhaust(f64::from(intake)) as f32 / intake;
        let ve = ve.get(&[rpm, intake, ratio, 0.0, 0.0]);
        ve * intake / (R_AIR * REFERENCE_CHARGE as f32) / reference
    };
    // The intake pressure that traps this much air.
    let (mut low, mut high) = (2e3f32, 1e6f32);
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if load_at(mid) < load {
            low = mid;
        } else {
            high = mid;
        }
    }
    let intake = f64::from(low + high) / 2.0;
    let conditions = conditions(rpm, intake, exhaust(intake));
    let cylinder = Cylinder::new(hardware, &hardware.cams[profile], 0.0, 0.0);
    let result = cylinder.run(&conditions, None);
    let mbt = cylinder.mbt(&result.trapped, &conditions);
    let knock_limit = cylinder.knock_limit(&result.trapped, &conditions);
    // The work at MBT: the closed part at MBT, the gas exchange as it ran. The runtime
    // model takes the pumping as (exhaust − intake pressure) × the swept volume, so the
    // efficiency is of the work before that.
    let burn = cylinder.burn(&result.trapped, &conditions, mbt);
    let closed = burn.work;
    let swept = f64::from(hardware.displacement()) / f64::from(hardware.cylinders);
    let pumping = (conditions.exhaust_pressure - intake) * swept;
    let work = result.work - result.closed_work + closed + pumping;
    // The exhaust's temperature from whole cycles at MBT, as the work is, and RETARD
    // degrees later, for how much hotter a retarded spark runs it.
    let exhaust_at = |spark| cylinder.run(&conditions, Some(spark)).exhaust_temperature;
    let exhaust_temperature = exhaust_at(mbt);
    let retard_heat = ((exhaust_at(mbt - RETARD) - exhaust_temperature) / RETARD).max(0.0);
    // Without any fresh charge trapped, there's nothing to burn.
    let per_fuel = |energy: f64| {
        if result.fuel_energy > 0.0 {
            energy / result.fuel_energy
        } else {
            0.0
        }
    };
    [
        mbt,
        per_fuel(work),
        knock_limit,
        exhaust_temperature,
        retard_heat,
        per_fuel(result.heat),
        burn.peak,
    ]
    .map(|value| value as f32)
}

/// Degrees of retard from MBT over which the exhaust's heat per degree is measured, about
/// what a factory calibration takes off at boost.
const RETARD: f64 = 10.0;

/// Every point of a grid on `axes`, the last axis varying fastest (as in `Table`).
fn grid(axes: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let mut points = vec![Vec::new()];
    for axis in axes {
        points = points
            .into_iter()
            .flat_map(|point| {
                axis.iter().map(move |&x| {
                    let mut point = point.clone();
                    point.push(x);
                    point
                })
            })
            .collect();
    }
    points
}

/// `f` of each item, in order: spread over the cores (on wasm, built only for its tests'
/// sake, on this thread).
fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let next = AtomicUsize::new(0);
        let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    scope.spawn(|| {
                        let mut done = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(item) = items.get(i) else {
                                return done;
                            };
                            done.push((i, f(item)));
                        }
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().expect("baking thread"))
                .collect()
        });
        done.sort_by_key(|(i, _)| *i);
        done.into_iter().map(|(_, result)| result).collect()
    }
    #[cfg(target_arch = "wasm32")]
    items.iter().map(f).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tuning tool: prints the full-load volumetric efficiency of each cam profile of a
    /// factory engine (unphased) across the rev range, on each of a few manifolds:
    /// `VE_ENGINE` (code, default B16R), `VE_HEADERS` (primary lengths in mm, default the
    /// factory one), `VE_MADE` (how the manifold is made: `tubes`, `cast` or `paired`, default
    /// the factory one's), `VE_CAMS` (profiles in place of the engine's, `duration/separation/lift
    /// in mm` separated by `;`), `VE_FLOW` (the head's port flow), `VE_RPM` (from, to and step, default 2000,9000,500).
    /// `cargo test --profile release-dev full_load_ve_by_cam -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn full_load_ve_by_cam() {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let numbers = |text: &str, split: char| -> Vec<f32> {
            text.split(split)
                .map(|n| n.trim().parse().unwrap())
                .collect()
        };
        let code = var("VE_ENGINE").unwrap_or("B16R".into());
        let parts = crate::physics::engine::parts::Parts::factory(&code).expect("a factory code");
        let mut hardware = parts.hardware();
        if let Some(cams) = var("VE_CAMS") {
            hardware.cams = (cams.split(';'))
                .map(|cam| {
                    let [duration, separation, lift] = numbers(cam, '/')[..] else {
                        panic!("duration/separation/lift: {cam}");
                    };
                    crate::physics::engine::hardware::CamProfile {
                        intake_duration: duration,
                        exhaust_duration: duration,
                        lobe_separation: separation,
                        lift: lift / 1000.0,
                    }
                })
                .collect();
        }
        if let Some(made) = var("VE_MADE") {
            use crate::physics::engine::hardware::Made;
            hardware.exhaust.manifold.made = match made.as_str() {
                "tubes" => Made::Tubes,
                "cast" => Made::Cast,
                "paired" => Made::CastPaired,
                _ => panic!("tubes, cast or paired: {made}"),
            };
        }
        if let Some(area) = var("VE_PORT") {
            hardware.ports.intake.area = area.parse().unwrap();
        }
        let headers = var("VE_HEADERS").map_or_else(
            || vec![hardware.exhaust.manifold.primary_length * 1000.0],
            |h| numbers(&h, ','),
        );
        let rpm = var("VE_RPM").map_or(vec![2000.0, 9000.0, 500.0], |r| numbers(&r, ','));
        // At full load as the factory's cam control measures it.
        let map = 100e3;
        let ratio = (1.05 * AMBIENT_PRESSURE).max(1.1 * map) / map;
        for cam in &hardware.cams {
            println!("profile {cam:?}");
        }
        for header in headers {
            println!(
                "{code}, primaries {header} mm ({:?}), redline {}",
                hardware.exhaust.manifold.made,
                hardware.redline()
            );
            hardware.exhaust.manifold.primary_length = header / 1000.0;
            let mut at = rpm[0];
            while at <= rpm[1] {
                let ve: Vec<_> = (0..hardware.cams.len())
                    .map(|p| format!("{:.3}", ve_point(&hardware, p, &[at, map, ratio, 0.0, 0.0])))
                    .collect();
                println!("{at:6} {}", ve.join(" "));
                at += rpm[2];
            }
        }
    }
}
