//! The ECU tuning, shown in the dyno's room (`dyno`) for the car on the rollers: its fuel,
//! target λ and spark maps (and the cam maps of a programmable ECU) as grids to edit, with
//! the engine's operating point on them, live readings to tune by, the rev limiter and idle
//! settings, and saving and loading tunes.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};

use crate::car::Car;
use crate::menu::kit;
use crate::physics::engine::direct::DirectFeed;
use crate::physics::engine::ecu::{Ecu, EcuModel, Injection};
use crate::physics::engine::hardware::{EngineHardware, Injectors};
use crate::physics::engine::table::Table;
use crate::tunes;

/// Grid cell size and the width of the row labels (points).
const CELL: egui::Vec2 = egui::Vec2::new(40.0, 18.0);
const LABEL_WIDTH: f32 = 56.0;
/// Mixture this far from its target shows as off.
const LAMBDA_OFF: f32 = 0.03;

/// What the tuning shows and holds between frames.
#[derive(Default)]
pub struct EcuPanel {
    map: MapKind,
    /// The map the grid showed last and whether its second cam profile's (see `shows`).
    shown: (MapKind, bool),
    /// Editing the second cam profile's fuel, λ and spark maps.
    high_cam: bool,
    /// Selected cells: two corners of the block, as (rpm, manifold pressure) indices.
    selection: Option<[(usize, usize); 2]>,
    /// The cell the arrows (or the pointer, while selecting) are on.
    cursor: (usize, usize),
    /// Browsing, selecting a block or editing it (see `Mode`).
    mode: Mode,
    /// The grid had the focus in the last pass (then "back" is its, see `takes_back`).
    grid_focused: bool,
    /// "Back" handed to the grid (`back`), for its next pass.
    cancel: bool,
    /// Value for "Set", as shown.
    value: f32,
    /// Name to save the tune under, the saved tune picked, whether "Delete" was clicked
    /// once already, and what the last save or load did.
    name: String,
    chosen: Option<String>,
    deleting: bool,
    status: String,
    /// A point (rpm, manifold pressure in Pa, on the second cam profile) for the grids to
    /// show: a log's, from the viewer.
    pub jump: Option<(f32, f32, bool)>,
    focus_grid: bool,
    /// On the laptop in the car (not the dyno): the readings are only what the ECU reads.
    pub laptop: bool,
}

/// Working a grid with six buttons: browse (the arrows move the cursor, choose starts a
/// block), select (the arrows stretch the block, choose closes it, back drops it), edit
/// (up and down raise and lower every selected cell a step, shown at once; choose keeps
/// the change, back puts the cells back and selects again).
#[derive(Clone, PartialEq, Default, Debug)]
enum Mode {
    #[default]
    Browse,
    Selecting {
        anchor: (usize, usize),
    },
    /// The selected cells as they were before the edit.
    Editing {
        was: Vec<([usize; 2], f32)>,
    },
}

/// One press on the grid: a button, or the mouse on a cell.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    Up,
    Down,
    Left,
    Right,
    Choose,
    Back,
    /// A click on a cell: the cursor goes there, then it's choose.
    Click((usize, usize)),
    /// The pointer over a cell: while selecting, the block's end follows it.
    Hover((usize, usize)),
}

/// What a press asks of the menu around the grid.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Leave {
    Stay,
    Up,
    Down,
}

impl EcuPanel {
    /// A block's cells are being edited (the change shown, not kept yet).
    pub fn editing(&self) -> bool {
        matches!(self.mode, Mode::Editing { .. })
    }

    /// "Back" is the grid's now: a block is being selected or edited, or one is selected
    /// while the grid has the focus. Then back goes to `back` instead of leaving.
    pub fn takes_back(&self) -> bool {
        self.grid_focused && (self.mode != Mode::Browse || self.selection.is_some())
    }

    /// Hands "back" to the grid (see `takes_back`).
    pub fn back(&mut self) {
        self.cancel = true;
    }

    /// What "back" does now, for the prompt line (`None`: the panel's own).
    pub fn back_label(&self) -> Option<&'static str> {
        if !self.takes_back() {
            return None;
        }
        Some(match self.mode {
            Mode::Editing { .. } => "Discard the change",
            Mode::Selecting { .. } => "Drop the selection",
            Mode::Browse => "Clear the selection",
        })
    }

    /// Ends an edit under way, keeping it (the grid lost the focus, a button acts on the
    /// cells), and stops selecting: the block stays selected.
    fn settle(&mut self) {
        self.mode = Mode::Browse;
    }

    /// The grid shows `table` now, the map `kind` on the second cam profile if `high`: the
    /// cells selected are dropped if that's another map or they aren't all on it (the axes
    /// changed, say with a tune loaded), an edit under way ends on another cam profile too.
    fn shows(&mut self, kind: MapKind, high: bool, table: &Table) {
        let (columns, rows) = (table.axis(0).len(), table.axis(1).len());
        let on_it = (self.selection.iter().flatten()).all(|&(i, j)| i < columns && j < rows);
        if self.shown.0 != kind || !on_it {
            self.selection = None;
        }
        if self.shown != (kind, high) || !on_it {
            self.settle();
            self.shown = (kind, high);
        }
    }

    /// One press on `table` (`columns` × `rows` cells, shown as `kind`).
    fn press(&mut self, press: Press, table: &mut Table, kind: MapKind) -> Leave {
        let (columns, rows) = (table.axis(0).len(), table.axis(1).len());
        let (mut i, mut j) = self.cursor;
        let mut leave = Leave::Stay;
        match (&self.mode, press) {
            (Mode::Editing { .. }, Press::Up | Press::Down) => {
                let step = if press == Press::Up {
                    kind.step()
                } else {
                    -kind.step()
                };
                let (low, high) = kind.range();
                if let Some(selection) = self.selection {
                    for cell in cells(selection) {
                        let value = (table.cell(&cell) * kind.scale() + step) / kind.scale();
                        table.set_cell(&cell, value.clamp(low, high));
                    }
                }
            }
            (Mode::Editing { .. }, Press::Left | Press::Right | Press::Hover(_)) => {}
            (Mode::Editing { .. }, Press::Choose | Press::Click(_)) => self.mode = Mode::Browse,
            (Mode::Editing { was }, Press::Back) => {
                for (cell, value) in was {
                    table.set_cell(cell, *value);
                }
                let anchor = self.selection.map_or(self.cursor, |[a, _]| a);
                self.mode = Mode::Selecting { anchor };
            }
            (Mode::Selecting { .. }, Press::Back) => {
                self.selection = None;
                self.mode = Mode::Browse;
            }
            (Mode::Browse, Press::Back) => self.selection = None,
            (Mode::Selecting { .. }, Press::Choose | Press::Click(_)) => {
                if let Press::Click(cell) = press {
                    (i, j) = cell;
                }
                let anchor = match self.mode {
                    Mode::Selecting { anchor } => anchor,
                    _ => (i, j),
                };
                self.selection = Some([anchor, (i, j)]);
                let was = cells([anchor, (i, j)])
                    .map(|cell| (cell, table.cell(&cell)))
                    .collect();
                self.mode = Mode::Editing { was };
            }
            (Mode::Browse, Press::Choose | Press::Click(_)) => {
                if let Press::Click(cell) = press {
                    (i, j) = cell;
                }
                self.selection = Some([(i, j), (i, j)]);
                self.mode = Mode::Selecting { anchor: (i, j) };
            }
            (Mode::Selecting { .. }, Press::Hover(cell)) => (i, j) = cell,
            (Mode::Browse, Press::Hover(_)) => {}
            (_, Press::Left) => i = i.saturating_sub(1),
            (_, Press::Right) => i = (i + 1).min(columns - 1),
            // Up is a higher manifold pressure (the top row). Browsing, the arrows leave
            // at the top and bottom; selecting, they stop there.
            (mode, Press::Up) => {
                if j + 1 < rows {
                    j += 1;
                } else if *mode == Mode::Browse {
                    leave = Leave::Up;
                }
            }
            (mode, Press::Down) => {
                if j > 0 {
                    j -= 1;
                } else if *mode == Mode::Browse {
                    leave = Leave::Down;
                }
            }
        }
        self.cursor = (i, j);
        if let Mode::Selecting { anchor } = self.mode {
            self.selection = Some([anchor, (i, j)]);
        }
        leave
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum MapKind {
    #[default]
    Fuel,
    Lambda,
    Spark,
    IntakeCam,
    ExhaustCam,
    Boost,
    Direct,
    Flex,
}

impl MapKind {
    const ALL: [Self; 8] = [
        Self::Fuel,
        Self::Lambda,
        Self::Spark,
        Self::IntakeCam,
        Self::ExhaustCam,
        Self::Boost,
        Self::Direct,
        Self::Flex,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Fuel => "Fuel (VE %)",
            Self::Lambda => "Target λ",
            Self::Spark => "Spark °",
            Self::IntakeCam => "Intake cam °",
            Self::ExhaustCam => "Exhaust cam °",
            Self::Boost => "Boost (bar)",
            Self::Direct => "Direct fuel %",
            Self::Flex => "More spark on E85 °",
        }
    }

    /// The ECU has this map and the engine something to do with it: the cam maps are the phasers',
    /// the boost's is boost control's (on a turbo engine), the direct injectors' share that of an
    /// ECU with port injectors too (on an engine with a place for direct ones), the spark for E85 that
    /// of one that reads a flex fuel sensor.
    fn available(self, model: EcuModel, hardware: &EngineHardware) -> bool {
        match self {
            Self::IntakeCam | Self::ExhaustCam => model.phasers,
            Self::Boost => model.boost && hardware.turbo.is_some(),
            Self::Direct => model.injection == Injection::Both && hardware.direct.is_some(),
            Self::Flex => model.flex,
            _ => true,
        }
    }

    /// Fuel, λ and spark: by manifold pressure, for each cam profile.
    fn by_cam(self) -> bool {
        matches!(self, Self::Fuel | Self::Lambda | Self::Spark)
    }

    /// A row's name: its manifold pressure (Pa), or its gear.
    fn row(self, value: f32) -> String {
        match self {
            Self::Boost => format!("gear {value:.0}"),
            _ => format!("{:.0} kPa", value / 1000.0),
        }
    }

    /// The map, on the second cam profile if `high`.
    fn table(self, ecu: &mut Ecu, high: bool) -> &mut Table {
        match self {
            Self::Fuel if high => &mut ecu.cams.ve,
            Self::Lambda if high => &mut ecu.cams.lambda,
            Self::Spark if high => &mut ecu.cams.spark,
            Self::Fuel => &mut ecu.ve,
            Self::Lambda => &mut ecu.lambda,
            Self::Spark => &mut ecu.spark,
            Self::IntakeCam => &mut ecu.cams.intake_phase,
            Self::ExhaustCam => &mut ecu.cams.exhaust_phase,
            Self::Boost => &mut ecu.boost.target,
            Self::Direct => &mut ecu.direct.share,
            Self::Flex => &mut ecu.flex.spark,
        }
    }

    /// Shown value per stored value: VE shows in percent, boost in bar.
    fn scale(self) -> f32 {
        match self {
            Self::Fuel | Self::Direct => 100.0,
            Self::Boost => 1e-5,
            _ => 1.0,
        }
    }

    /// One step of the +/- buttons, as shown.
    fn step(self) -> f32 {
        match self {
            Self::Fuel => 1.0,
            Self::Direct => 5.0,
            Self::Lambda => 0.01,
            Self::Spark | Self::Flex => 0.5,
            Self::IntakeCam | Self::ExhaustCam => 1.0,
            Self::Boost => 0.05,
        }
    }

    fn decimals(self) -> usize {
        match self {
            Self::Fuel | Self::Direct => 0,
            Self::Lambda | Self::Boost => 2,
            Self::Spark | Self::Flex => 1,
            Self::IntakeCam | Self::ExhaustCam => 0,
        }
    }

    /// Sensible range of stored values.
    fn range(self) -> (f32, f32) {
        match self {
            Self::Fuel => (0.05, 2.0),
            Self::Lambda => (0.6, 1.5),
            Self::Spark => (-10.0, 60.0),
            Self::IntakeCam | Self::ExhaustCam => (0.0, 60.0),
            Self::Boost => (0.0, crate::physics::engine::ecu::MOST_BOOST),
            Self::Direct => (0.0, 1.0),
            Self::Flex => (-20.0, 40.0),
        }
    }
}

/// The ECU tuning in the dyno's room, on the car on the rollers: what the engine does
/// right now against what the ECU aims for, the maps as grids to edit with the operating
/// point on them, the rev limiter and idle settings, and saving and loading tunes.
/// The saved tunes are the player's on the server (`connection`).
pub fn tuning(
    ui: &mut egui::Ui,
    panel: &mut EcuPanel,
    car: &mut Car,
    connection: &mut crate::net::Connection,
) {
    // Set again by the grid, if it's drawn.
    panel.grid_focused = false;
    if panel.laptop {
        ecu_readings(ui, car);
    } else {
        readings(ui, car);
    }
    kit::scoped(ui, "mismatches", |ui| mismatches(ui, car));
    let ecu = car.setup.engine.parts.ecu_def();
    if ecu.model.flashed && panel.laptop {
        kit::note(
            ui,
            &format!(
                "The {} takes new maps only at a dyno, where they flash it. An ECU made to be \
                 tuned can be, from the laptop, on the road.",
                ecu.name
            ),
        );
        return;
    }
    if ecu.model.flashed {
        let engine = ecu.factory.as_deref().unwrap_or("engine it was made for");
        let own = ecu.tune.as_ref() == Some(&car.setup.engine.build.ecu);
        let runs = match own {
            true => format!("It runs the factory's maps for the {engine}."),
            false => "It's flashed with maps of your own.".to_string(),
        };
        kit::note(
            ui,
            &format!(
                "{runs} Here the {} is flashed with what you change, up to {:.1} bar and {} rpm.",
                ecu.name,
                ecu.model.pressure as f32 / 100.0,
                ecu.model.revs
            ),
        );
    }
    // Each part in an id scope of its own (`kit::scoped`): a row that comes and goes in one (a
    // warning, a status) doesn't shift the ids of the widgets after it.
    kit::scoped(ui, "injectors", |ui| ecu_injectors(ui, car));
    kit::scoped(ui, "sensor", |ui| pressure_sensor(ui, car));
    kit::scoped(ui, "fuel", |ui| fuel(ui, car));
    kit::scoped(ui, "maps", |ui| map_editor(ui, panel, car));
    kit::scoped(ui, "boost", |ui| boost(ui, car));
    kit::scoped(ui, "settings", |ui| settings(ui, car));
    kit::scoped(ui, "tunes", |ui| saved_tunes(ui, panel, car, connection));
}

/// What the car's ECU doesn't read or drive of its engine, or has wrong (`ecu::mismatches`), and
/// whether the intake pressure sensor is at its end now.
pub fn mismatches(ui: &mut egui::Ui, car: &Car) {
    let build = &car.setup.engine.build;
    let name = &car.setup.engine.parts.ecu_def().name;
    let engine = &car.drivetrain.engine;
    let stuck = (build.hardware.map_sensor).is_some_and(|range| {
        build.hardware.carburettor.is_none() && engine.intake_pressure > range
    });
    if stuck {
        kit::warning(
            ui,
            "The intake pressure sensor is at the end of what it reads: the engine runs lean now.",
        );
    }
    for what in crate::physics::engine::ecu::mismatches(&build.hardware, &build.ecu, name) {
        kit::warning(ui, &what);
    }
}

/// Telling the ECU how far the intake pressure sensor reads that's fitted (an injected engine).
fn pressure_sensor(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::ecu::MAP_SENSORS;
    use crate::physics::engine::parts::bar;
    let build = &mut car.setup.engine.build;
    if build.hardware.carburettor.is_some() {
        return;
    }
    kit::section(ui, "Intake pressure sensor");
    let fitted = build.hardware.map_sensor;
    let reads = fitted.map_or("none".into(), |range| format!("reads up to {}", bar(range)));
    kit::info(ui, "Fitted", &reads);
    let mut told = build.ecu.sensor / 1e5;
    let (lo, hi) = (MAP_SENSORS.start() / 1e5, MAP_SENSORS.end() / 1e5);
    let slider = kit::slider(ui, "The ECU is told", &mut told, lo..=hi, 0.05, |v| {
        format!("up to {v:.2} bar")
    });
    if slider.changed() {
        build.ecu.sensor = (told * 100.0).round() * 1e3;
    }
    if let Some(range) = fitted.filter(|&range| range != build.ecu.sensor)
        && kit::button(ui, "Tell it the fitted sensor's range").clicked()
    {
        build.ecu.sensor = range;
    }
}

/// Boost control, on an ECU that has it and a turbo engine: what it does now, and telling it the
/// wastegate's spring. (Its targets are a map: `MapKind::Boost`.)
fn boost(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::AMBIENT_PRESSURE;
    use crate::physics::engine::parts::bar;
    let engine = &car.drivetrain.engine;
    let (actuators, pressure) = (engine.actuators, engine.boost_pressure);
    let build = &mut car.setup.engine.build;
    let Some(turbo) = build.hardware.turbo.filter(|_| build.ecu.model.boost) else {
        return;
    };
    kit::section(ui, "Boost control");
    let now = match actuators.boost_duty > 0.0 {
        true => format!(
            "after {:.2} bar, at {:.2}, solenoid {:.0} %",
            actuators.boost_target / 1e5,
            (pressure - AMBIENT_PRESSURE) / 1e5,
            actuators.boost_duty * 100.0
        ),
        false if build.hardware.boost_solenoid => "the wastegate's spring sets the boost".into(),
        false => "no solenoid: the wastegate's spring sets the boost".into(),
    };
    kit::info(ui, "Now", &now);
    let (spring, told) = (turbo.wastegate.spring, build.ecu.boost.spring);
    kit::info(ui, "Wastegate's spring", &bar(spring));
    if (spring - told).abs() > 500.0 {
        kit::warning(
            ui,
            &format!("The ECU is told of a spring of {}.", bar(told)),
        );
        if kit::button(ui, "Tell it the wastegate's spring").clicked() {
            build.ecu.boost.spring = spring;
        }
    }
    kit::note(
        ui,
        "The boost map says how much boost to make in each gear, by the revs. Only the solenoid \
         makes more than the spring does, up to about twice as much; what asks for less leaves \
         the spring to it.",
    );
}

/// The fuel: what's in the tank, whether the ECU is told of it, else telling it what the tune is for;
/// and what it does on E85. (The spark it adds is a map: `MapKind::Flex`.)
fn fuel(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::ecu::{MOST_BOOST, fuel_name};
    let ethanol = car.fuel.grade().ethanol;
    let build = &mut car.setup.engine.build;
    if build.hardware.carburettor.is_some() {
        return;
    }
    kit::section(ui, "Fuel");
    kit::info(ui, "In the tank", &fuel_name(ethanol));
    let (fitted, reads) = (build.hardware.flex_sensor, build.ecu.model.flex);
    let sensor = match (fitted, reads) {
        (true, true) => format!("reads {:.0} % ethanol", ethanol * 100.0),
        (true, false) => "fitted, the ECU doesn't read it".into(),
        (false, _) => "none".into(),
    };
    kit::info(ui, "Flex fuel sensor", &sensor);
    let flex = &mut build.ecu.flex;
    if !(fitted && reads) {
        let mut percent = flex.ethanol * 100.0;
        let slider = kit::slider(ui, "The tune is for", &mut percent, 0.0..=100.0, 5.0, |v| {
            fuel_name(v / 100.0)
        });
        if slider.changed() {
            flex.ethanol = (percent / 100.0).clamp(0.0, 1.0);
        }
        if (flex.ethanol - ethanol).abs() > 0.03 {
            let way = if flex.ethanol < ethanol {
                "lean"
            } else {
                "rich"
            };
            kit::warning(
                ui,
                &format!(
                    "The ECU injects for {}, there's {} in the tank: the engine runs {way}.",
                    fuel_name(flex.ethanol),
                    fuel_name(ethanol)
                ),
            );
        }
    }
    if !reads {
        return;
    }
    if build.ecu.model.boost && build.hardware.turbo.is_some() {
        let mut more = flex.boost / 1e5;
        let slider = kit::slider(
            ui,
            "More boost on E85",
            &mut more,
            0.0..=MOST_BOOST / 1e5,
            0.05,
            |v| format!("+{v:.2} bar"),
        );
        if slider.changed() {
            flex.boost = (more * 1e5).clamp(0.0, MOST_BOOST);
        }
    }
    kit::note(
        ui,
        "On E85 the ECU adds the map \"More spark on E85\" to the spark map, and this boost to the \
         boost map's; on a mix, as much of both as there is ethanol in it.",
    );
}

/// How wide `tuning` is (points).
pub const WIDTH: f32 = LABEL_WIDTH + 19.0 * CELL.x + 8.0;

/// What the engine does right now, against what the ECU aims for.
pub fn readings(ui: &mut egui::Ui, car: &Car) {
    let (drivetrain, build) = (&car.drivetrain, &car.setup.engine.build);
    let engine = &drivetrain.engine;
    let (rpm, map, reads) = (drivetrain.rpm, engine.intake_pressure, engine.ecu_reads());
    let cycle = engine.cycle(build, rpm);
    let target = (build.ecu.maps_on(engine.actuators.cam_profile).1).get(&[rpm, reads]);
    // (A step apart, they're never quite the same.)
    let told = match (map - reads).abs() > 5e3 && drivetrain.running {
        true => format!(" (the ECU reads {:.0})", reads / 1000.0),
        false => String::new(),
    };
    kit::info(
        ui,
        &format!("{rpm:.0} rpm    {:.0} kPa{told}", map / 1000.0),
        &format!("intake {:.0} °C", engine.charge_temperature - 273.15),
    );
    let lambda = if cycle.lambda.is_finite() && build.hardware.carburettor.is_some() {
        // A carburettor has no target: it gives what its jets give.
        format!("λ {:.2}", cycle.lambda)
    } else if cycle.lambda.is_finite() {
        let off = if (cycle.lambda - target).abs() > LAMBDA_OFF {
            "  off"
        } else {
            ""
        };
        format!("λ {:.2} (target {target:.2}){off}", cycle.lambda)
    } else {
        "λ - (no fuel)".to_string()
    };
    // With knock control, how far it pulls the spark back.
    let retard = if build.ecu.model.knock && build.hardware.knock_sensor {
        format!("  retard {:.1}°", engine.actuators.retard)
    } else {
        String::new()
    };
    kit::info(
        ui,
        &lambda,
        &format!(
            "spark {:.1}°  knock {:.1}°{retard}  wear {:.0} %",
            engine.actuators.spark,
            cycle.knock,
            engine.damage.worst(build.hardware.cylinders as usize) * 100.0,
        ),
    );
    kit::info(ui, "Lambda sensor", &lambda_sensor(car));
    if build.ecu.model.cam_control() {
        let actuators = &engine.actuators;
        let profile = if actuators.cam_profile == 0 {
            "first"
        } else {
            "second"
        };
        kit::info(
            ui,
            &format!("Cams on the {profile} profile"),
            &format!(
                "intake +{:.0}°, exhaust −{:.0}°",
                actuators.intake_phase, actuators.exhaust_phase,
            ),
        );
    }
}

/// What the ECU reads and does right now, as a laptop plugged into it shows: no engine
/// values only a dyno measures (the true λ, knock, wear), the λ only from a wideband
/// sensor the ECU reads.
fn ecu_readings(ui: &mut egui::Ui, car: &Car) {
    let (drivetrain, build) = (&car.drivetrain, &car.setup.engine.build);
    let engine = &drivetrain.engine;
    let actuators = &engine.actuators;
    let (rpm, map) = (drivetrain.rpm, engine.ecu_reads());
    let target = (build.ecu.maps_on(actuators.cam_profile).1).get(&[rpm, map]);
    kit::info(
        ui,
        &format!("{rpm:.0} rpm    {:.0} kPa", map / 1000.0),
        &format!("intake {:.0} °C", engine.charge_temperature - 273.15),
    );
    let retard = if build.ecu.model.knock && build.hardware.knock_sensor {
        format!("  knock retard {:.1}°", actuators.retard)
    } else {
        String::new()
    };
    kit::info(
        ui,
        &format!("target λ {target:.2}"),
        &format!("spark {:.1}°{retard}", actuators.spark),
    );
    kit::info(ui, "Lambda sensor", &lambda_sensor(car));
    if build.ecu.model.cam_control() {
        let profile = if actuators.cam_profile == 0 {
            "first"
        } else {
            "second"
        };
        kit::info(
            ui,
            &format!("Cams on the {profile} profile"),
            &format!(
                "intake +{:.0}°, exhaust −{:.0}°",
                actuators.intake_phase, actuators.exhaust_phase,
            ),
        );
    }
}

/// What the car's lambda sensor tells its ECU, and the closed loop's fuel trim: a
/// narrowband's volts (rich or lean), a wideband's λ (if the ECU reads one).
pub fn lambda_sensor(car: &Car) -> String {
    let build = &car.setup.engine.build;
    let actuators = &car.drivetrain.engine.actuators;
    let reading = actuators.lambda_sensor;
    let sensor = if build.hardware.wideband && build.ecu.model.wideband {
        format!("wideband λ {reading:.2}")
    } else {
        let side = if reading > 0.45 { "rich" } else { "lean" };
        format!("narrowband {reading:.2} V ({side})")
    };
    format!("{sensor}, trim {:+.0} %", actuators.trim * 100.0)
}

/// The injectors page: what the pump gives of its most, what's fitted, what the ECU thinks is,
/// the pulse and duty now; telling it the injectors' flow and dead time (what's on their box).
pub fn injectors(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::hardware::duty;
    use crate::physics::engine::parts::injectors_label;
    let (rpm, actuators) = (car.drivetrain.rpm, car.drivetrain.engine.actuators);
    let build = &mut car.setup.engine.build;
    let fed = car.drivetrain.engine.fed(build, rpm);
    if let Some(feed) = fed {
        kit::section(ui, "Fuel pump");
        let reading = feed.label();
        if feed.share < 1.0 {
            kit::warning(
                ui,
                &format!("{reading}: it can't keep up, the engine runs lean"),
            );
        } else {
            kit::info(ui, "Now", &reading);
        }
    }
    if build.hardware.direct.is_some() {
        let feed = (car.drivetrain.engine).fed_directly(build, rpm);
        kit::scoped(ui, "direct", |ui| direct_injection(ui, build, feed));
        if build.hardware.injectors.is_none() {
            return;
        }
    }
    kit::section(ui, "Injectors");
    let fitted = build.hardware.injectors;
    match fitted {
        Some(fitted) => kit::info(ui, "Fitted", &injectors_label(&fitted)),
        None => kit::warning(ui, "No injectors fitted: an injected engine won't start."),
    }
    if build.hardware.carburettor.is_some() {
        kit::note(
            ui,
            "The carburettor feeds this engine: injectors do nothing until an ECU is fitted in \
             its place.",
        );
        return;
    }
    kit::info(ui, "The ECU thinks", &injectors_label(&build.ecu.injectors));
    let duty = duty(actuators.pulse, rpm);
    let reading = format!(
        "pulse {:.2} ms, duty {:.0} %",
        actuators.pulse * 1e3,
        duty * 100.0
    );
    if duty > 1.0 {
        kit::warning(ui, &format!("{reading}: they can't keep up, it runs lean"));
    } else {
        kit::info(ui, "Now", &reading);
    }
    injector_figures(ui, build);
}

/// The injectors on the ECU's tuning page (an injected engine):
/// what's fitted, what the ECU is told, and telling it. A swap of injectors puts the
/// whole fuel map off until the ECU knows of them.
fn ecu_injectors(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::parts::injectors_label;
    let build = &mut car.setup.engine.build;
    if build.hardware.carburettor.is_some() {
        return;
    }
    if build.hardware.direct.is_some() {
        kit::scoped(ui, "direct", |ui| direct_injection(ui, build, None));
        if build.hardware.injectors.is_none() {
            return;
        }
    }
    kit::section(ui, "Injectors");
    match build.hardware.injectors {
        Some(fitted) => kit::info(ui, "Fitted", &injectors_label(&fitted)),
        None => kit::warning(ui, "No injectors fitted: an injected engine won't start."),
    }
    kit::info(
        ui,
        "The ECU is told",
        &injectors_label(&build.ecu.injectors),
    );
    injector_figures(ui, build);
}

/// Direct injection, on an engine with a place for it: what's fitted, what it does now (`feed`), and
/// telling the ECU of its injectors and the pressure to hold their rail at.
fn direct_injection(
    ui: &mut egui::Ui,
    build: &mut crate::physics::engine::EngineBuild,
    feed: Option<DirectFeed>,
) {
    use crate::physics::engine::direct::RAIL_PRESSURES;
    use crate::physics::engine::parts::direct_label;
    kit::section(ui, "Direct injection");
    let there = build.hardware.direct.unwrap_or_default();
    match there.injectors {
        Some(fitted) => kit::info(ui, "Injectors", &direct_label(&fitted)),
        None => kit::warning(ui, "No direct injectors fitted: the engine won't start."),
    }
    match there.pump {
        Some(pump) => kit::info(ui, "High-pressure pump", &pump.label()),
        None => kit::warning(ui, "No high-pressure pump: the engine won't start."),
    }
    let drives = build.ecu.model.injection;
    if !drives.direct() {
        kit::warning(
            ui,
            "The ECU doesn't drive direct injectors: the engine won't start.",
        );
        return;
    }
    if let Some(feed) = feed.filter(|feed| feed.wants > 0.0) {
        let reading = format!(
            "{}, {:.2} ms, {:.0} % of the time",
            feed.label(),
            feed.pulse * 1e3,
            feed.of_window * 100.0
        );
        if feed.share < 0.999 {
            let why = match feed.of_limit() > 1.0 {
                true => "the pump can't keep up",
                false => "there's no more time to inject",
            };
            kit::warning(ui, &format!("{reading}: {why}, the engine runs lean"));
        } else if feed.rail < 0.99 * feed.target {
            kit::warning(
                ui,
                &format!("{reading}: the pump is at its limit, its rail's pressure falls"),
            );
        } else {
            kit::info(ui, "Now", &reading);
        }
    }
    let direct = &mut build.ecu.direct;
    let (lo, hi) = (*RAIL_PRESSURES.start(), *RAIL_PRESSURES.end());
    kit::slider(ui, "Rail pressure", &mut direct.rail, lo..=hi, 5.0, |v| {
        format!("{v:.0} bar")
    });
    if let Some(pump) = there.pump.filter(|pump| pump.pressure < direct.rail) {
        kit::note(
            ui,
            &format!("The pump holds {:.0} bar at most.", pump.pressure),
        );
    }
    kit::info(ui, "The ECU is told of", &direct_label(&direct.injectors));
    let names = ["Direct injectors' flow", "Direct injectors' dead time"];
    told_figures(ui, names, &mut direct.injectors, there.injectors);
}

/// Whether the ECU is told other injectors than these (to the sliders' steps).
fn told_otherwise(told: &Injectors, fitted: &Injectors) -> bool {
    (told.flow - fitted.flow).abs() > 0.5 || (told.dead - fitted.dead).abs() > 0.005e-3
}

/// Telling the ECU the injectors' flow and dead time, with a warning and a
/// shortcut while it's told other figures than the fitted injectors' (under the sliders:
/// coming and going, it doesn't move their ids).
fn injector_figures(ui: &mut egui::Ui, build: &mut crate::physics::engine::EngineBuild) {
    let names = ["Injector flow", "Dead time"];
    told_figures(
        ui,
        names,
        &mut build.ecu.injectors,
        build.hardware.injectors,
    );
}

/// The same of the injectors the ECU is `told` of and those `fitted`, the sliders called `names`.
fn told_figures(
    ui: &mut egui::Ui,
    [flow, dead_time]: [&str; 2],
    told: &mut Injectors,
    fitted: Option<Injectors>,
) {
    use crate::physics::engine::ecu::{INJECTOR_DEAD_TIMES, INJECTOR_FLOWS};
    let (lo, hi) = (*INJECTOR_FLOWS.start(), *INJECTOR_FLOWS.end());
    kit::slider(ui, flow, &mut told.flow, lo..=hi, 1.0, |v| {
        format!("{v:.0} cc/min")
    });
    let mut dead = told.dead * 1e3;
    let (lo, hi) = (
        INJECTOR_DEAD_TIMES.start() * 1e3,
        INJECTOR_DEAD_TIMES.end() * 1e3,
    );
    kit::slider(ui, dead_time, &mut dead, lo..=hi, 0.01, |v| {
        format!("{v:.2} ms")
    });
    told.dead = (dead * 100.0).round() / 1e5;
    kit::note(
        ui,
        "Set them to what's on the injectors' box (the shop's window says it): the ECU works \
         every pulse out from them, so a wrong number puts the whole fuel map off.",
    );
    if let Some(fitted) = fitted
        && told_otherwise(told, &fitted)
    {
        kit::warning(
            ui,
            "The ECU is told other injectors than the fitted ones: it works every pulse out \
             wrong, so the mixture is off everywhere (bigger ones than it's told run rich).",
        );
        if kit::button(ui, "Tell it the fitted injectors' figures").clicked() {
            *told = fitted;
        }
    }
}

/// The knock sensor and knock control: whether there's a sensor and an ECU that listens,
/// what it does now, its settings.
pub fn knock(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::ecu::KnockControl;
    let def = car.setup.engine.parts.ecu_def().clone();
    let actuators = car.drivetrain.engine.actuators;
    let build = &mut car.setup.engine.build;
    kit::section(ui, "Knock control");
    let sensor = build.hardware.knock_sensor;
    kit::info(ui, "Knock sensor", if sensor { "fitted" } else { "none" });
    if !def.model.knock {
        kit::note(
            ui,
            &format!(
                "The {} doesn't read a knock sensor: knock goes on until the tune or the \
                 fuel changes (or something breaks).",
                def.name
            ),
        );
        return;
    }
    if !sensor {
        kit::note(
            ui,
            "Without a sensor the ECU hears no knock (tuning shops sell one, a car workshop fits it).",
        );
    }
    let heard = if actuators.heard {
        "hears knock"
    } else {
        "quiet"
    };
    kit::info(
        ui,
        "Now",
        &format!("{heard}, spark pulled back {:.1}°", actuators.retard),
    );
    let knock = &mut build.ecu.knock;
    kit::toggle(ui, "Knock control", &mut knock.on);
    let range = |r: std::ops::RangeInclusive<f32>| *r.start()..=*r.end();
    kit::slider(
        ui,
        "Sensitivity",
        &mut knock.sensitivity,
        range(KnockControl::SENSITIVITIES),
        0.05,
        |v| format!("{:.0} %", v * 100.0),
    );
    kit::slider(
        ui,
        "Spark back per knock",
        &mut knock.step,
        range(KnockControl::STEPS),
        0.5,
        |v| format!("{v:.1}°"),
    );
    kit::slider(
        ui,
        "Given back",
        &mut knock.recovery,
        range(KnockControl::RECOVERIES),
        0.1,
        |v| format!("{v:.1}° a second"),
    );
    kit::slider(
        ui,
        "Most spark back",
        &mut knock.most,
        range(KnockControl::MOSTS),
        0.5,
        |v| format!("{v:.1}°"),
    );
    kit::note(
        ui,
        "Sensitivity 100 % is the factory's: it hears 0.5° of knock at 2000 rpm, 2° at 7000. \
         More hears fainter knock, but high up the engine's own clatter starts to sound \
         like knock and it pulls spark for nothing; less lets real knock go unheard.",
    );
}

/// The EGT probe and the ECU's EGT protection: what it reads, whether the ECU guards the
/// turbine and what it does now, its settings.
pub fn egt(ui: &mut egui::Ui, car: &mut Car) {
    use crate::physics::engine::ecu::EgtProtection;
    let def = car.setup.engine.parts.ecu_def().clone();
    let engine = &car.drivetrain.engine;
    let (actuators, reading) = (engine.actuators, engine.egt);
    let build = &mut car.setup.engine.build;
    kit::section(ui, "EGT protection");
    let probe = build.hardware.egt_probe;
    let read = if probe {
        format!("fitted, reads {:.0} °C", reading - 273.15)
    } else {
        "none".to_string()
    };
    kit::info(ui, "EGT probe", &read);
    if !def.model.egt {
        kit::note(
            ui,
            &format!(
                "The {} doesn't read an EGT probe: a gauge can still show it.",
                def.name
            ),
        );
        return;
    }
    if !probe {
        kit::note(
            ui,
            "Without a probe the ECU can't tell how hot the turbine gets (tuning shops sell \
             one, a car workshop fits it on the exhaust manifold).",
        );
    }
    let now = if actuators.protecting > 0.0 {
        format!(
            "guarding the turbine: richer, {:.2} bar off the boost",
            actuators.boost_cut / 1e5
        )
    } else {
        "clear".to_string()
    };
    kit::info(ui, "Now", &now);
    let egt = &mut build.ecu.egt;
    kit::toggle(ui, "EGT protection", &mut egt.on);
    let range = EgtProtection::LIMITS;
    let mut limit = egt.limit - 273.15;
    let celsius = *range.start() - 273.15..=*range.end() - 273.15;
    if kit::slider(ui, "From", &mut limit, celsius, 5.0, |v| {
        format!("{v:.0} °C")
    })
    .changed()
    {
        egt.limit = limit + 273.15;
    }
    kit::note(
        ui,
        "Over this the ECU richens the mixture, then opens the wastegate early, and lights \
         the EGT lamp. The turbine starts wearing at 1050 °C.",
    );
}

/// Rev limiter, idle speed, and going back to the factory tune.
fn settings(ui: &mut egui::Ui, car: &mut Car) {
    let factory = car.setup.engine.parts.ecu_def().tune.clone();
    let build = &mut car.setup.engine.build;
    let ecu = &mut build.ecu;
    kit::section(ui, "Limits and idle");
    kit::slider(
        ui,
        "Rev limit",
        &mut ecu.rev_limit,
        3000.0..=ecu.model.revs as f32,
        50.0,
        |v| format!("{v:.0} rpm"),
    );
    kit::slider(ui, "Idle", &mut ecu.idle_rpm, 600.0..=1500.0, 10.0, |v| {
        format!("{v:.0} rpm")
    });
    let mut cut = ecu.limiter_cut * 1000.0;
    kit::slider(ui, "Limiter: cut for", &mut cut, 10.0..=300.0, 5.0, |v| {
        format!("{v:.0} ms")
    });
    ecu.limiter_cut = cut / 1000.0;
    let mut fuel = ecu.limiter_fuel * 1000.0;
    kit::slider(
        ui,
        "Limiter: then fuel for",
        &mut fuel,
        10.0..=300.0,
        5.0,
        |v| format!("{v:.0} ms"),
    );
    ecu.limiter_fuel = fuel / 1000.0;
    let mut trim = ecu.trim_limit * 100.0;
    kit::slider(
        ui,
        "Closed loop trims up to",
        &mut trim,
        0.0..=50.0,
        1.0,
        |v| format!("±{v:.0} %"),
    );
    ecu.trim_limit = trim / 100.0;
    if ecu.model.switching {
        let revs = ecu.model.revs as f32;
        let cams = &mut ecu.cams;
        kit::slider(
            ui,
            "Second cam profile above",
            &mut cams.switch_rpm,
            1000.0..=revs,
            50.0,
            |v| format!("{v:.0} rpm"),
        );
        let mut map = cams.switch_map / 1000.0;
        kit::slider(ui, "… and above", &mut map, 10.0..=300.0, 5.0, |v| {
            format!("{v:.0} kPa")
        });
        cams.switch_map = map * 1000.0;
        kit::note(
            ui,
            "Only for switching cams: with fixed cams there is no second profile.",
        );
    }
    if kit::button(ui, "Maps worked out for this engine (95 octane)").clicked() {
        *ecu = Ecu::calibrated(&build.hardware, &build.maps, 95.0, ecu.model);
    }
    if let Some(factory) = factory
        && kit::button(ui, "Back to the factory's own maps").clicked()
    {
        *ecu = factory;
    }
}

/// Saving the tune under a name, and loading or deleting saved ones (kept by the server).
fn saved_tunes(
    ui: &mut egui::Ui,
    panel: &mut EcuPanel,
    car: &mut Car,
    connection: &mut crate::net::Connection,
) {
    use crate::net::protocol::ToServer;
    use crate::tunes::{Tune, TuneAct};
    let ecu_name = &car.setup.engine.parts.ecu_def().name.clone();
    // A tune that doesn't say which injectors it's for is for the engine's factory set.
    let parts = &car.setup.engine.parts;
    let factory_injectors = crate::physics::engine::parts::Parts::of_version(
        &parts.catalogue,
        parts.family,
        parts.version,
    )
    .hardware()
    .injectors;
    let build = &mut car.setup.engine.build;
    let saved: Vec<String> = connection
        .tunes
        .iter()
        .map(|tune| tune.name.clone())
        .collect();
    kit::section(ui, "Tunes");
    kit::text_field(ui, &mut panel.name, "Name to save the tune under", 1);
    if kit::button(ui, "Save the tune").clicked() {
        // Without a name typed (a controller), a numbered one.
        let name = if panel.name.trim().is_empty() {
            (1..)
                .map(|n| format!("Tune {n}"))
                .find(|name| !saved.contains(name))
                .expect("a free number")
        } else {
            panel.name.clone()
        };
        panel.status = match tunes::clean_name(&name) {
            None => "That name won't do.".to_string(),
            Some(name) if !saved.contains(&name) && saved.len() >= tunes::MOST_TUNES => {
                format!("{} tunes at most: delete one first.", tunes::MOST_TUNES)
            }
            Some(name) => {
                let text = build.ecu.to_text(&build.hardware.name, ecu_name);
                connection.say(&ToServer::Tune(TuneAct::Save(Tune {
                    name: name.clone(),
                    text,
                })));
                panel.chosen = Some(name.clone());
                connection.tune_loaded = Some(name.clone());
                panel.name = name.clone();
                format!("Saved \"{name}\".")
            }
        };
    }
    if !saved.is_empty() {
        let mut index = (panel.chosen.as_ref())
            .and_then(|chosen| saved.iter().position(|name| name == chosen))
            .unwrap_or(0);
        kit::choice(ui, "Saved tune", &mut index, &saved);
        panel.chosen = saved.get(index).cloned();
    }
    let chosen = (panel.chosen.clone()).filter(|chosen| saved.contains(chosen));
    if let Some(chosen) = chosen {
        if kit::button(ui, &format!("Load \"{chosen}\"")).clicked() {
            panel.deleting = false;
            let text = (connection.tunes.iter())
                .find(|tune| tune.name == chosen)
                .map(|tune| tune.text.clone())
                .unwrap_or_default();
            // Over this engine's factory tune: anything the text lacks comes from it.
            let model = build.ecu.model;
            let mut ecu = Ecu::calibrated(&build.hardware, &build.maps, 95.0, model);
            if let Some(factory) = factory_injectors {
                ecu.injectors = factory;
            }
            let origin = ecu.read_text(&text);
            build.ecu = ecu;
            panel.name = chosen.clone();
            connection.tune_loaded = Some(chosen.clone());
            let mut status = format!("Loaded \"{chosen}\".");
            if let Some(engine) = origin.engine.filter(|e| *e != build.hardware.name) {
                status += &format!(" Made for the {engine}: watch λ and knock.");
            }
            if let Some(made) = origin.ecu.filter(|made| made != ecu_name) {
                status += &format!(" Made on the {made}: this one takes what it can use.");
            }
            panel.status = status;
        }
        let delete = if panel.deleting {
            format!("Really delete \"{chosen}\"?")
        } else {
            format!("Delete \"{chosen}\"")
        };
        if kit::button(ui, &delete).clicked() {
            if panel.deleting {
                connection.say(&ToServer::Tune(TuneAct::Delete {
                    name: chosen.clone(),
                }));
                panel.chosen = None;
                panel.status = format!("Deleted \"{chosen}\".");
            }
            panel.deleting = !panel.deleting;
        }
    }
    if !panel.status.is_empty() {
        kit::note(ui, &panel.status);
    }
}

/// Map choice, the grid, and the editing tools under it.
fn map_editor(ui: &mut egui::Ui, panel: &mut EcuPanel, car: &mut Car) {
    let model = car.setup.engine.build.ecu.model;
    if let Some((_, _, high)) = panel.jump {
        if !panel.map.by_cam() {
            panel.map = MapKind::Fuel;
        }
        panel.high_cam = high;
    }
    let hardware = &car.setup.engine.build.hardware;
    if !panel.map.available(model, hardware) {
        panel.map = MapKind::Fuel;
    }
    let kinds: Vec<MapKind> = MapKind::ALL
        .into_iter()
        .filter(|kind| kind.available(model, hardware))
        .collect();
    kit::pick(ui, "Map", &mut panel.map, &kinds, |kind| {
        kind.name().to_string()
    });
    let kind = panel.map;
    // Switching cams have maps for each profile.
    let switching = model.switching && car.setup.engine.build.hardware.cams.len() > 1;
    let per_cam = switching && kind.by_cam();
    if per_cam {
        kit::pick(ui, "Cam", &mut panel.high_cam, &[false, true], |high| {
            if high {
                "Second profile"
            } else {
                "First profile"
            }
            .to_string()
        });
    }
    let high_cam = per_cam && panel.high_cam;
    let (rpm, map) = (car.drivetrain.rpm, car.drivetrain.engine.ecu_reads());
    // What "Correct VE" goes by: the true λ at the dyno; on the laptop, a wideband sensor
    // the ECU reads (none otherwise).
    let build = &car.setup.engine.build;
    let lambda = if !panel.laptop {
        car.drivetrain.engine.cycle(build, rpm).lambda
    } else if build.hardware.wideband && build.ecu.model.wideband {
        car.drivetrain.engine.actuators.lambda_sensor
    } else {
        f32::NAN
    };
    let ecu = &mut car.setup.engine.build.ecu;
    let profile = car.drivetrain.engine.actuators.cam_profile;
    let target = ecu.maps_on(profile).1.get(&[rpm, map]);
    let table = kind.table(ecu, high_cam);
    panel.shows(kind, high_cam, table);
    let (low, high) = kind.range();

    let operating = match kind {
        MapKind::Boost => [rpm, f32::from(car.drivetrain.gear.max(1))],
        _ => [rpm, map],
    };
    // A point of a log to show: the cell nearest it, selected.
    if let Some((rpm, map, _)) = panel.jump.take() {
        let nearest = |axis: &[f32], value: f32| {
            (0..axis.len())
                .min_by(|&a, &b| (axis[a] - value).abs().total_cmp(&(axis[b] - value).abs()))
                .unwrap_or(0)
        };
        let cell = (nearest(table.axis(0), rpm), nearest(table.axis(1), map));
        panel.settle();
        panel.cursor = cell;
        panel.selection = Some([cell, cell]);
        panel.focus_grid = true;
    }
    if let Some(cell) = grid(ui, panel, table, kind, operating) {
        panel.value = table.cell(&[cell.0, cell.1]) * kind.scale();
    }
    kit::note(
        ui,
        "Choose (or a click) starts a block, the arrows (or the pointer) stretch it, choose \
         closes it; then up and down raise and lower its cells, choose keeps that, back puts \
         them back. A double click picks a cell's value for \"Set\". The yellow ring is \
         where the engine runs.",
    );
    let selected = panel.selection;
    let mut apply = |panel: &mut EcuPanel, f: &dyn Fn(f32) -> f32| {
        panel.settle();
        if let Some(selection) = selected {
            for cell in cells(selection) {
                let value = f(table.cell(&cell) * kind.scale()) / kind.scale();
                table.set_cell(&cell, value.clamp(low, high));
            }
        }
    };
    let step = kind.step();
    ui.add_enabled_ui(selected.is_some(), |ui| {
        if kit::button(ui, &format!("Raise the selected cells by {step}")).clicked() {
            apply(panel, &|v| v + step);
        }
        if kit::button(ui, &format!("Lower them by {step}")).clicked() {
            apply(panel, &|v| v - step);
        }
        let (lo, hi) = (low * kind.scale(), high * kind.scale());
        kit::slider(ui, "Value to set", &mut panel.value, lo..=hi, step, |v| {
            format!("{v:.*}", kind.decimals())
        });
        let value = panel.value;
        if kit::button(ui, &format!("Set them to {value:.*}", kind.decimals())).clicked() {
            apply(panel, &|_| value);
        }
    });
    if kind == MapKind::Fuel {
        let measured = lambda.is_finite();
        let correct = ui
            .add_enabled_ui(measured, |ui| {
                kit::button(ui, "Correct VE where the engine runs")
            })
            .inner;
        if correct.clicked() {
            table.scale_at(&[rpm, map], lambda / target);
        }
        kit::note(
            ui,
            "Scales the cells around the operating point by measured over target λ, so the \
             mixture comes out on target.",
        );
    }
}

/// The cells of a selection, as [rpm, manifold pressure] indices.
fn cells([a, b]: [(usize, usize); 2]) -> impl Iterator<Item = [usize; 2]> {
    let rows = a.1.min(b.1)..=a.1.max(b.1);
    (a.0.min(b.0)..=a.0.max(b.0)).flat_map(move |i| rows.clone().map(move |j| [i, j]))
}

fn selected(selection: Option<[(usize, usize); 2]>, cell: [usize; 2]) -> bool {
    selection.is_some_and(|[a, b]| {
        (a.0.min(b.0)..=a.0.max(b.0)).contains(&cell[0])
            && (a.1.min(b.1)..=a.1.max(b.1)).contains(&cell[1])
    })
}

/// Draws the table (rpm across, manifold pressure up) coloured by value, with the selection
/// and the operating point, and works it (see `Mode`): one widget for the focus, taking
/// the arrows, choose and (while selecting or editing) back; the mouse clicks where choose
/// would, the pointer stretches a block, a right click is back. Returns a double-clicked
/// cell (its value for "Set").
fn grid(
    ui: &mut egui::Ui,
    panel: &mut EcuPanel,
    table: &mut Table,
    kind: MapKind,
    operating: [f32; 2],
) -> Option<(usize, usize)> {
    let (rpms, maps) = (table.axis(0).to_vec(), table.axis(1).to_vec());
    let (columns, rows) = (rpms.len(), maps.len());
    let size = vec2(
        LABEL_WIDTH + CELL.x * columns as f32,
        CELL.y * (rows + 1) as f32,
    );
    let (rect, response) = crate::menu::kit::allocate(ui, size, Sense::click());
    // Jumped to a point of a log: the grid in view, with the focus.
    if std::mem::take(&mut panel.focus_grid) {
        response.request_focus();
        response.scroll_to_me(Some(egui::Align::Center));
    }
    let origin = rect.min + vec2(LABEL_WIDTH, CELL.y);
    let cell_at = |pointer: egui::Pos2| {
        let i = ((pointer.x - origin.x) / CELL.x).floor();
        let row = ((pointer.y - origin.y) / CELL.y).floor();
        (i >= 0.0 && row >= 0.0 && (i as usize) < columns && (row as usize) < rows)
            .then(|| (i as usize, rows - 1 - row as usize))
    };
    panel.cursor = (
        panel.cursor.0.min(columns.saturating_sub(1)),
        panel.cursor.1.min(rows.saturating_sub(1)),
    );
    let cancel = std::mem::take(&mut panel.cancel);
    let mut presses = Vec::new();
    // The mouse: a click is choose there, a right click back.
    let mut double = None;
    if let Some(pointer) = response.interact_pointer_pos()
        && let Some(cell) = cell_at(pointer)
    {
        if response.clicked() {
            response.request_focus();
            presses.push(Press::Click(cell));
        }
        if response.double_clicked() {
            double = Some(cell);
        }
    }
    if response.secondary_clicked() {
        presses.push(Press::Back);
    }
    // Only a moving pointer: a still one left over the grid would fight the arrows.
    let moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    if let Some(cell) = response.hover_pos().and_then(cell_at).filter(|_| moved) {
        presses.push(Press::Hover(cell));
    }
    let focused = kit::focused(ui, &response) || response.clicked();
    if focused {
        ui.input(|i| {
            for (key, press) in [
                (egui::Key::ArrowUp, Press::Up),
                (egui::Key::ArrowDown, Press::Down),
                (egui::Key::ArrowLeft, Press::Left),
                (egui::Key::ArrowRight, Press::Right),
                (egui::Key::Enter, Press::Choose),
            ] {
                for _ in 0..i.num_presses(key) {
                    presses.push(press);
                }
            }
        });
        if cancel {
            presses.push(Press::Back);
        }
    } else {
        // The focus went elsewhere (a button under the grid, another row): an edit under
        // way is kept, the block stays selected.
        panel.settle();
    }
    for press in presses {
        match panel.press(press, table, kind) {
            Leave::Stay => {}
            Leave::Up => ui.memory_mut(|m| m.move_focus(egui::FocusDirection::Up)),
            Leave::Down => ui.memory_mut(|m| m.move_focus(egui::FocusDirection::Down)),
        }
    }
    panel.grid_focused = focused;
    if focused {
        // The arrows are always the grid's (it leaves at its edges itself); Esc only while
        // back is the grid's, so egui doesn't drop the focus. Egui applies this to the next
        // pass's keys.
        let escape = panel.takes_back();
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape,
                    ..Default::default()
                },
            );
        });
    }
    let shown: &Table = table;
    let values = || (0..columns).flat_map(|i| (0..rows).map(move |j| shown.cell(&[i, j])));
    let low = values().fold(f32::INFINITY, f32::min);
    let high = values().fold(f32::NEG_INFINITY, f32::max);
    let editing = matches!(panel.mode, Mode::Editing { .. });
    let painter = ui.painter_at(rect);
    let font = FontId::monospace(11.0);
    let text_color = ui.visuals().text_color();
    for (i, rpm) in rpms.iter().enumerate() {
        let at = origin + vec2((i as f32 + 0.5) * CELL.x, -CELL.y / 2.0);
        painter.text(
            at,
            Align2::CENTER_CENTER,
            format!("{:.1}k", rpm / 1000.0),
            font.clone(),
            text_color,
        );
    }
    for (row, j) in (0..maps.len()).rev().enumerate() {
        let y = origin.y + row as f32 * CELL.y;
        let label = pos2(rect.min.x + LABEL_WIDTH - 6.0, y + CELL.y / 2.0);
        painter.text(
            label,
            Align2::RIGHT_CENTER,
            kind.row(maps[j]),
            font.clone(),
            text_color,
        );
        for i in 0..rpms.len() {
            let cell = Rect::from_min_size(pos2(origin.x + i as f32 * CELL.x, y), CELL);
            let value = table.cell(&[i, j]);
            let t = if high > low {
                (value - low) / (high - low)
            } else {
                0.5
            };
            painter.rect_filled(cell.shrink(0.5), 2.0, heat(t));
            let shown = format!("{:.*}", kind.decimals(), value * kind.scale());
            painter.text(
                cell.center(),
                Align2::CENTER_CENTER,
                shown,
                font.clone(),
                Color32::WHITE,
            );
            if selected(panel.selection, [i, j]) {
                // Being edited: in the accent colour.
                let color = if editing {
                    crate::menu::ACCENT
                } else {
                    Color32::WHITE
                };
                painter.rect_stroke(
                    cell.shrink(1.0),
                    2.0,
                    Stroke::new(2.0, color),
                    egui::StrokeKind::Inside,
                );
            }
            if focused && !editing && panel.cursor == (i, j) {
                painter.rect_stroke(
                    cell,
                    2.0,
                    Stroke::new(2.0, crate::menu::ACCENT),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }
    // The operating point, where the lookup blends the cells.
    let x = origin.x + (fraction(&rpms, operating[0]) + 0.5) * CELL.x;
    let y = origin.y + (maps.len() as f32 - 0.5 - fraction(&maps, operating[1])) * CELL.y;
    painter.circle(
        pos2(x, y),
        5.0,
        Color32::from_black_alpha(80),
        Stroke::new(2.0, Color32::YELLOW),
    );
    double
}

/// Position of `x` along an axis in grid steps (0 at the first point), clamped to it.
fn fraction(axis: &[f32], x: f32) -> f32 {
    let i = axis
        .partition_point(|&a| a <= x)
        .clamp(1, axis.len().max(2) - 1)
        - 1;
    match axis.get(i + 1) {
        Some(&next) => i as f32 + ((x - axis[i]) / (next - axis[i])).clamp(0.0, 1.0),
        None => 0.0,
    }
}

/// Cell colour from low (blue) through green to high (red).
fn heat(t: f32) -> Color32 {
    let stops = [
        (40.0, 70.0, 150.0),
        (40.0, 130.0, 70.0),
        (190.0, 70.0, 40.0),
    ];
    let t = t.clamp(0.0, 1.0) * 2.0;
    let (a, b, t) = if t < 1.0 {
        (stops[0], stops[1], t)
    } else {
        (stops[1], stops[2], t - 1.0)
    };
    let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
    Color32::from_rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_cover_their_block() {
        let block: Vec<_> = cells([(3, 1), (2, 2)]).collect();
        assert_eq!(block, vec![[2, 1], [2, 2], [3, 1], [3, 2]]);
        assert!(selected(Some([(3, 1), (2, 2)]), [2, 2]));
        assert!(!selected(Some([(3, 1), (2, 2)]), [1, 2]));
    }

    /// A 4 × 3 spark table, every cell 10°.
    fn spark_table() -> Table {
        let axes = vec![
            vec![1000.0, 2000.0, 3000.0, 4000.0],
            vec![30e3, 60e3, 100e3],
        ];
        Table::bake(axes, |_| 10.0)
    }

    #[test]
    fn a_block_is_selected_edited_and_kept_with_six_buttons() {
        let (mut table, mut panel) = (spark_table(), EcuPanel::default());
        let kind = MapKind::Spark;
        // Choose starts a block, the arrows stretch it, choose closes it.
        assert_eq!(panel.press(Press::Choose, &mut table, kind), Leave::Stay);
        panel.press(Press::Right, &mut table, kind);
        panel.press(Press::Up, &mut table, kind);
        assert_eq!(panel.selection, Some([(0, 0), (1, 1)]));
        panel.press(Press::Choose, &mut table, kind);
        assert!(matches!(panel.mode, Mode::Editing { .. }));
        // Up and down change every selected cell, and nothing else; the block stays.
        panel.press(Press::Up, &mut table, kind);
        panel.press(Press::Up, &mut table, kind);
        panel.press(Press::Down, &mut table, kind);
        panel.press(Press::Left, &mut table, kind);
        assert_eq!(panel.selection, Some([(0, 0), (1, 1)]));
        for cell in cells([(0, 0), (1, 1)]) {
            assert_eq!(table.cell(&cell), 10.5);
        }
        assert_eq!(table.cell(&[2, 0]), 10.0);
        // Choose keeps it: browsing with the block still selected, the arrows move only
        // the cursor and leave at the edges.
        panel.press(Press::Choose, &mut table, kind);
        assert_eq!(panel.mode, Mode::Browse);
        assert_eq!(table.cell(&[1, 1]), 10.5);
        assert_eq!(panel.press(Press::Down, &mut table, kind), Leave::Stay);
        assert_eq!(panel.press(Press::Down, &mut table, kind), Leave::Down);
        assert_eq!(panel.selection, Some([(0, 0), (1, 1)]));
        // Back clears it.
        panel.grid_focused = true;
        assert!(panel.takes_back());
        panel.press(Press::Back, &mut table, kind);
        assert_eq!(panel.selection, None);
        assert!(!panel.takes_back());
    }

    #[test]
    fn back_puts_an_edit_back_then_drops_the_block() {
        let (mut table, mut panel) = (spark_table(), EcuPanel::default());
        let kind = MapKind::Spark;
        panel.press(Press::Click((2, 1)), &mut table, kind);
        panel.press(Press::Hover((3, 2)), &mut table, kind);
        panel.press(Press::Click((3, 2)), &mut table, kind);
        panel.press(Press::Down, &mut table, kind);
        assert_eq!(table.cell(&[3, 2]), 9.5);
        // Back: the cells as they were, selecting again from the same corner.
        panel.press(Press::Back, &mut table, kind);
        assert_eq!(table.cell(&[3, 2]), 10.0);
        assert_eq!(panel.mode, Mode::Selecting { anchor: (2, 1) });
        assert_eq!(panel.selection, Some([(2, 1), (3, 2)]));
        // Selecting, the arrows stop at the edges instead of leaving.
        assert_eq!(panel.press(Press::Up, &mut table, kind), Leave::Stay);
        // Back again: no selection.
        panel.press(Press::Back, &mut table, kind);
        assert_eq!((panel.mode.clone(), panel.selection), (Mode::Browse, None));
    }

    #[test]
    fn injectors_told_otherwise_are_noticed_to_the_sliders_steps() {
        let fitted = Injectors {
            flow: 440.0,
            dead: 1.0e-3,
        };
        let rounded = Injectors {
            flow: 440.2,
            dead: (1.0f32 * 100.0).round() / 1e5,
        };
        assert!(!told_otherwise(&rounded, &fitted));
        let factory = Injectors {
            flow: 242.0,
            dead: 1.0e-3,
        };
        assert!(told_otherwise(&factory, &fitted));
    }

    #[test]
    fn operating_point_lies_between_cells() {
        let axis = [0.0, 500.0, 1000.0];
        assert_eq!(fraction(&axis, 750.0), 1.5);
        assert_eq!(fraction(&axis, -10.0), 0.0);
        assert_eq!(fraction(&axis, 5000.0), 2.0);
    }

    /// A car on an ECU with boost control and a turbo engine, for all its maps.
    fn boosted() -> Car {
        use crate::physics::engine::EngineBuild;
        let model = EcuModel {
            boost: true,
            flex: true,
            ..EcuModel::PROGRAMMABLE
        };
        let mut setup = crate::car::CarSetup::default();
        setup.engine.build = EngineBuild::new(EngineHardware::turbo(), model);
        Car::new(setup, Vec3::ZERO, Quat::IDENTITY)
    }

    /// The map editor, one pass.
    fn draw(ctx: &egui::Context, panel: &mut EcuPanel, car: &mut Car) {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| map_editor(ui, panel, car));
    }

    /// Cells picked on a big map aren't cells of a smaller one: another map starts with
    /// nothing picked, and so does a map whose axes no longer reach them (another tune).
    #[test]
    fn a_selection_stays_on_its_map() {
        let (ctx, mut car) = (egui::Context::default(), boosted());
        crate::menu::style(&ctx);
        crate::menu::nav::hook(&ctx);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let mut panel = EcuPanel::default();
        draw(&ctx, &mut panel, &mut car);
        let picked = Some([(15, 12), (15, 12)]);
        for kind in [MapKind::Boost, MapKind::Flex, MapKind::Lambda] {
            panel.map = MapKind::Fuel;
            draw(&ctx, &mut panel, &mut car);
            panel.selection = picked;
            draw(&ctx, &mut panel, &mut car);
            assert_eq!(panel.selection, picked, "still on the fuel map");
            panel.map = kind;
            draw(&ctx, &mut panel, &mut car);
            assert_eq!(panel.selection, None, "{}", kind.name());
        }
        panel.map = MapKind::Fuel;
        draw(&ctx, &mut panel, &mut car);
        panel.selection = picked;
        car.setup.engine.build.ecu.ve = spark_table();
        draw(&ctx, &mut panel, &mut car);
        assert_eq!(panel.selection, None);
    }

    /// The fuel map's first cam profile and its second have the same cells: the block stays
    /// for both, but an edit under way ends (its cells were the first one's).
    #[test]
    fn a_selection_stays_for_the_other_cam_profile() {
        let mut panel = EcuPanel::default();
        let table = spark_table();
        panel.shows(MapKind::Fuel, false, &table);
        panel.selection = Some([(1, 1), (2, 2)]);
        panel.mode = Mode::Editing { was: Vec::new() };
        panel.shows(MapKind::Fuel, false, &table);
        assert!(panel.editing());
        panel.shows(MapKind::Fuel, true, &table);
        assert!(!panel.editing());
        assert_eq!(panel.selection, Some([(1, 1), (2, 2)]));
    }
}
