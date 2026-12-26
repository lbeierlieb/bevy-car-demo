//! Engine control units: they read the sensors and drive the actuators, using their own
//! idea of the engine (their maps), which matches the real one only as well as the tune.

use super::carburettor::Carburettor;
use super::damage::TURBINE_LIMIT;
use super::direct;
use super::hardware::{EngineHardware, Injectors, Intake};
use super::maps::{self, EngineMaps};
use super::table::{self, Table};
use super::turbo;
use super::{
    AMBIENT_PRESSURE, AMBIENT_TEMPERATURE, R_AIR, SLOPE_STEP, STOICHIOMETRIC, SUBSTEPS,
    intake_area, orifice_flow,
};
use crate::maths;
use crate::physics::fuel::Blend;

/// Opening of the idle air valve with the engine at its idle speed, and the controller's
/// gains on the speed error (per rpm, and per rpm·s).
const IDLE_BASE: f32 = 0.02;
const IDLE_P: f32 = 6e-4;
const IDLE_I: f32 = 6e-4;
/// Below this the engine is stopped or cranking, and idle control waits.
const RUNNING_RPM: f32 = 300.0;
/// Overrun fuel cut with the throttle closed: from this far above idle, until the revs
/// drop to the lower margin.
const OVERRUN_CUT: f32 = 700.0;
/// A factory tune keeps the turbine inlet this far under what the turbine takes (K),
/// going richer where it would be hotter: a hot charge and heat soak on the road add to
/// what the dyno saw.
const TURBINE_MARGIN: f32 = 40.0;
/// Richest a factory tune goes to cool the exhaust.
const RICHEST: f32 = 0.68;
const OVERRUN_RESUME: f32 = 400.0;
/// The cams switch back to the first profile this far below the switch-over (rpm, Pa).
const CAM_HYSTERESIS_RPM: f32 = 200.0;
const CAM_HYSTERESIS_MAP: f32 = 5e3;
/// Manifold pressures between which the factory phase maps go from leaving the cams at
/// rest (light load and idle, for a steady idle) to the most air (Pa).
const PHASE_FROM: f32 = 45e3;
const PHASE_TO: f32 = 75e3;
/// Manifold pressure above which the factory tune switches cams (Pa).
const SWITCH_MAP: f32 = 60e3;
/// How long the lambda sensor takes to follow the exhaust (s).
const SENSOR_LAG: f32 = 0.08;
/// A narrowband sensor's closed loop: the trim's jump each time the sensor switches
/// between rich and lean, and its ramp in between (per second); target λ within
/// `STOICHIOMETRIC_BAND` of 1 is where it runs.
const NARROWBAND_JUMP: f32 = 0.02;
const NARROWBAND_RAMP: f32 = 0.08;
const STOICHIOMETRIC_BAND: f32 = 0.005;
/// A wideband sensor's closed loop: trim per second per share the mixture is off.
const WIDEBAND_GAIN: f32 = 1.5;
/// The loop closes only at part throttle: below this throttle opening.
const PART_THROTTLE: f32 = 0.8;
/// Out of closed loop the trim lets go within about this long (s).
const TRIM_RELEASE: f32 = 0.5;
/// The most a factory tune lets the closed loop trim the fuel by (share).
const TRIM_LIMIT: f32 = 0.25;
/// The injectors an ECU calibrated on an engine without any (a carburettor's) takes to be
/// fitted: the smallest set tuning shops sell.
pub const UNTOLD_INJECTORS: Injectors = Injectors {
    flow: 240.0,
    dead: 0.9e-3,
};
/// The injectors an ECU can be told of: flow (cc/min) and dead time (s).
pub const INJECTOR_FLOWS: std::ops::RangeInclusive<f32> = 50.0..=3000.0;
pub const INJECTOR_DEAD_TIMES: std::ops::RangeInclusive<f32> = 0.0..=3e-3;
/// How far the intake pressure sensors read that there are, and that an ECU can be told of
/// (Pa, absolute); and what one calibrated on an engine without any (a carburettor's) takes to
/// be fitted: an unboosted engine's.
pub const MAP_SENSORS: std::ops::RangeInclusive<f32> = 100e3..=500e3;
pub const UNTOLD_MAP_SENSOR: f32 = 105e3;
/// Knock control: it pulls again at most this often while it hears knock, and gives back
/// after this long without (s); the engine's own noise at 7000 rpm, as degrees of knock.
const KNOCK_REACTION: f32 = 0.1;
const KNOCK_HOLD: f32 = 0.5;
const KNOCK_NOISE: f32 = 3.0;
/// The lowest manifold pressure the ECU reckons with (Pa), as the engine's.
const MAP_LEAST: f32 = 1e3;
/// A narrowband sensor's output (V): about 0.1 lean, 0.8 rich, switching at λ = 1.
fn narrowband_volts(lambda: f32) -> f32 {
    0.45 + 0.4 * maths::tanh((1.0 - lambda) / 0.01)
}

/// What an ECU can do: the features its box is made with, whatever the engine. A sensor or
/// an actuator does something only if the ECU has the feature for it. The catalogue names
/// them (`EcuDef`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EcuModel {
    /// The most it fires.
    pub cylinders: u32,
    /// It switches cams (to the second cam profile), and drives cam phasers.
    pub switching: bool,
    pub phasers: bool,
    /// It reads a wideband lambda sensor.
    pub wideband: bool,
    /// A factory's: its maps only change by flashing it, at a dyno (`Ecu::fine` says with
    /// what). Any other is tuned from a laptop too.
    pub flashed: bool,
    /// It's a carburettor and distributor (the fuel and spark theirs, see `carburettor`): it
    /// keeps only its idle speed and rev limit, and has no maps to change.
    pub carburettor: bool,
    /// It reads a knock sensor (`KnockControl`).
    pub knock: bool,
    /// It reads an EGT probe, if one is fitted, and protects the turbine
    /// (`EgtProtection`): the programmable ECUs and the turbo engines' own.
    pub egt: bool,
    /// It drives a boost control solenoid (`BoostControl`).
    pub boost: bool,
    /// The manifold pressure (kPa) and the revs (rpm) its maps reach; its rev limiter goes no
    /// higher either.
    pub pressure: u32,
    pub revs: u32,
    /// It records logs (`logs`).
    pub logging: bool,
    /// The injectors it drives.
    pub injection: Injection,
    /// It reads a flex fuel sensor (`FlexControl`).
    pub flex: bool,
    /// It has launch control, and cuts the ignition for a shift with the throttle open. Neither
    /// does anything yet.
    pub launch: bool,
    pub flat_shift: bool,
}

/// The kinds of injectors an ECU drives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Injection {
    #[default]
    Port,
    Direct,
    Both,
}

impl Injection {
    pub const ALL: [Injection; 3] = [Injection::Port, Injection::Direct, Injection::Both];

    pub fn name(self) -> &'static str {
        match self {
            Injection::Port => "port injectors",
            Injection::Direct => "direct injectors",
            Injection::Both => "port and direct injectors",
        }
    }

    /// It drives injectors into the ports, and into the cylinders.
    pub fn port(self) -> bool {
        self != Injection::Direct
    }

    pub fn direct(self) -> bool {
        self != Injection::Port
    }
}

impl EcuModel {
    /// For tests and tools: fuelling, spark, rev limiter and idle control for any engine.
    pub const STOCK: Self = Self {
        cylinders: super::damage::MAX_CYLINDERS as u32,
        switching: false,
        phasers: false,
        wideband: false,
        flashed: false,
        carburettor: false,
        knock: false,
        egt: false,
        boost: false,
        pressure: 300,
        revs: 9500,
        logging: false,
        injection: Injection::Both,
        flex: false,
        launch: false,
        flat_shift: false,
    };
    /// The same, with cam switching, phasers, a wideband sensor and knock control.
    #[cfg(test)]
    pub const PROGRAMMABLE: Self = Self {
        switching: true,
        phasers: true,
        wideband: true,
        knock: true,
        egt: true,
        boost: true,
        logging: true,
        flex: true,
        ..Self::STOCK
    };

    /// It drives cam switching (to the second cam profile) or the cam phasers.
    pub fn cam_control(self) -> bool {
        self.switching || self.phasers
    }

    /// What it reads and what it drives besides injectors and spark, for people.
    pub fn features(self) -> [Vec<&'static str>; 2] {
        let some = |all: &[(bool, &'static str)]| {
            (all.iter().filter(|(has, _)| *has))
                .map(|(_, what)| *what)
                .collect()
        };
        [
            some(&[
                (!self.carburettor, "intake pressure sensor"),
                (self.wideband, "wideband lambda sensor"),
                (self.knock, "knock sensor"),
                (self.egt, "EGT probe"),
                (self.flex, "flex fuel sensor"),
            ]),
            some(&[
                (self.switching, "cam switching"),
                (self.phasers, "cam phasers"),
                (self.boost, "boost control solenoid"),
                (self.launch, "launch control"),
                (self.flat_shift, "flat-shift cut"),
            ]),
        ]
    }
}

impl Default for EcuModel {
    fn default() -> Self {
        Self::STOCK
    }
}

/// What the engine's sensors read.
#[derive(Clone, Copy, Debug)]
pub struct Sensors {
    pub rpm: f32,
    /// Intake manifold pressure (Pa), as it is: what a carburettor goes by; and how far the
    /// intake pressure sensor reads, if one is fitted (`Ecu::reads`).
    pub map: f32,
    pub map_sensor: Option<f32>,
    /// Throttle position (0 closed, 1 wide open).
    pub throttle: f32,
    /// Air the cylinders draw, each per cycle (kg): what a carburettor's venturis meter
    /// (no ECU reads it).
    pub air: f32,
    /// Air temperature in the intake manifold (K).
    pub intake_temperature: f32,
    /// The exhaust's λ where the lambda sensor sits, and whether it's a wideband sensor
    /// (which reads it; a narrowband one only says rich or lean). None without an exhaust to
    /// have one in.
    pub lambda: Option<f32>,
    pub wideband: bool,
    /// The knock in the last step (degrees past the knock limit), and whether a knock
    /// sensor is there to hear it (`KnockControl::hears`).
    pub knock: f32,
    pub knock_sensor: bool,
    /// What the EGT probe reads (K), if one is fitted.
    pub egt: Option<f32>,
    /// The forward gear it's in (below 1: as in first), and whether there's a turbo with a boost
    /// control solenoid on its wastegate.
    pub gear: i8,
    pub solenoid: bool,
    /// The share of ethanol in the fuel, if there's a flex fuel sensor to read it.
    pub ethanol: Option<f32>,
}

/// What the ECU commands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Actuators {
    /// Fuel per cylinder and cycle the ECU means to inject (kg), and the injector pulse it
    /// commands for it from the injectors it's told of (s; none with a carburettor or
    /// without fuel). What the cylinders get is what the injectors fitted deliver in
    /// that pulse (`Engine::cycle`).
    pub fuel: f32,
    pub pulse: f32,
    /// Spark advance (degrees before top dead centre).
    pub spark: f32,
    /// Idle air valve opening (0..1).
    pub idle_valve: f32,
    /// Cam profile in use, and the phasers' positions (crank degrees; intake advanced,
    /// exhaust retarded).
    pub cam_profile: usize,
    pub intake_phase: f32,
    pub exhaust_phase: f32,
    /// What the lambda sensor reads (a narrowband's volts, a wideband's λ), and the closed
    /// loop's fuel trim (share more fuel).
    pub lambda_sensor: f32,
    pub trim: f32,
    /// Knock control: how far the spark is pulled back from the map (degrees, already
    /// taken off `spark`), and whether the knock sensor heard knock this step.
    pub retard: f32,
    pub heard: bool,
    /// EGT protection (`EgtProtection`): how far it has stepped in (0..1; its lamp lit
    /// above 0), and the boost it takes off the wastegate's target (Pa: the gate opens as
    /// if the boost were this much higher).
    pub protecting: f32,
    pub boost_cut: f32,
    /// The intake manifold's pressure as the ECU has it (Pa, `Ecu::reads`).
    pub reads: f32,
    /// Boost control (`BoostControl`): what boost it's after (Pa; 0 while it leaves the wastegate
    /// to its spring), and how much of the time it holds the solenoid open (0..1).
    pub boost_target: f32,
    pub boost_duty: f32,
    /// The share of `fuel` it has injected straight into the cylinders (`DirectControl`; `pulse` is
    /// the port injectors' for the rest).
    pub direct: f32,
    /// The share of ethanol in the fuel it injects for (0..1).
    pub ethanol: f32,
}

/// Direct injection (`EcuModel::injection`): the injectors it drives and their rail's pressure. An
/// ECU for direct injectors alone injects everything with them; one that drives both kinds as much
/// as its table says, the rest with the port injectors.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectControl {
    /// The direct injectors it works its pulses out for (flow at `direct::RATED_AT`).
    pub injectors: Injectors,
    /// The pressure it holds the rail at (bar), as far as the pump on the head goes.
    pub rail: f32,
    /// The share of the fuel injected directly (0..1), by rpm and manifold pressure.
    pub share: Table,
}

impl DirectControl {
    /// What a factory sets it to for `hardware`, with its share in `share`.
    fn of(hardware: &EngineHardware, share: Table) -> Self {
        let there = hardware.direct.unwrap_or_default();
        Self {
            injectors: there.injectors.unwrap_or(direct::UNTOLD_INJECTORS),
            rail: there.pump.map_or(direct::UNTOLD_RAIL, |pump| pump.pressure),
            share,
        }
    }
}

/// The fuel an ECU takes to be in the tank: what its flex fuel sensor reads (`EcuModel::flex`), else
/// what its tune says. One that reads the sensor has a second set of figures for E85, which it adds to
/// its own in proportion to the ethanol there is, whatever it knows it from.
#[derive(Clone, Debug, PartialEq)]
pub struct FlexControl {
    /// The share of ethanol (0..1) it injects for without a sensor to ask: none is petrol.
    pub ethanol: f32,
    /// On E85: the spark added to the spark map's (degrees), by rpm and manifold pressure, and the
    /// boost added to the boost targets (Pa).
    pub spark: Table,
    pub boost: f32,
}

/// The ethanol in E85, where the second set of figures counts in full.
pub const E85: f32 = 0.85;
/// The octane number a factory's figures for E85 count on.
const E85_OCTANE: f32 = 104.0;
/// The boost a factory adds on E85, as a share of the wastegate's spring's.
const FLEX_BOOST: f32 = 0.6;
/// The most spark it adds (degrees).
const FLEX_SPARK: f32 = 25.0;

impl FlexControl {
    /// The figures for petrol alone, `spark` holding no spark.
    fn none(spark: Table) -> Self {
        Self {
            ethanol: 0.0,
            spark,
            boost: 0.0,
        }
    }

    /// How far its figures for E85 count on a fuel with so much `ethanol` in it (0..1).
    pub fn counts(ethanol: f32) -> f32 {
        (ethanol / E85).clamp(0.0, 1.0)
    }
}

/// The axes of the map of spark for E85 on an ECU of `model`: far fewer cells than the maps.
fn flex_axes(model: &EcuModel) -> Vec<Vec<f32>> {
    let within = |all: &[f32], most: f32| all.iter().copied().filter(|x| *x <= most).collect();
    vec![
        within(
            &[
                1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0,
            ],
            model.revs as f32,
        ),
        within(
            &[50e3, 100e3, 150e3, 200e3, 250e3],
            model.pressure as f32 * 1e3,
        ),
    ]
}

/// Where an ECU with both kinds of injectors keeps the direct ones to: so much of the most they (or
/// their pump) give goes through them, what's over that through the port ones.
const DIRECT_UP_TO: f32 = 0.9;

/// Boost control (`EcuModel::boost`, with a boost control solenoid fitted and an intake pressure
/// sensor to see the boost by): with the pedal down it makes the boost its targets say for the
/// revs and the gear. The solenoid keeps up to `SOLENOID_SHARE` of the boost from the wastegate's
/// actuator, so it only ever adds to what the spring makes. The duty is worked out from the
/// spring (what the target would take) and learnt from how far off the boost reads. The targets are
/// held to what the ECU's sensor reads less `BOOST_MARGIN`, so it always sees where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct BoostControl {
    /// Where the wastegate's spring opens it, as the ECU is told (Pa of boost).
    pub spring: f32,
    /// Boost (Pa) by rpm and gear.
    pub target: Table,
}

/// The most of the boost a solenoid keeps from the wastegate's actuator.
pub const SOLENOID_SHARE: f32 = 0.5;
/// Boost control's targets stay this far under what the intake pressure sensor reads (Pa).
pub const BOOST_MARGIN: f32 = 10e3;
/// The throttle over which boost control comes in, from the spring's boost to the target.
const BOOST_THROTTLE: [f32; 2] = [0.5, 0.9];
/// How far past its spring's boost the actuator is at the opening that holds a boost, roughly: half
/// its travel (Pa).
const HALF_OPEN: f32 = 6e3;
/// Boost control's gains on how far the boost is off (duty per Pa, and per Pa·s), how near the
/// target it learns (Pa), and the most it learns (duty). The spring answers to the boost by
/// itself, at high boost so sharply that it hunts; the first gain takes some of that back, so a
/// boost under the target has *less* duty at once, and more as it learns.
const BOOST_EASES: f32 = 2e-6;
const BOOST_LEARNING: f32 = 5e-6;
const BOOST_NEAR: f32 = 20e3;
const BOOST_LEARNS: f32 = 0.3;
/// The gears the targets are for, and the most a tune asks for (Pa).
const BOOST_GEARS: usize = 6;
pub const MOST_BOOST: f32 = 250e3;

impl BoostControl {
    /// The factory's: the spring's boost everywhere, which it makes by itself.
    fn of(hardware: &EngineHardware) -> Self {
        let spring = hardware.turbo.as_ref().map_or(0.0, |t| t.wastegate.spring);
        let axes = vec![
            (1..=9).map(|i| i as f32 * 1000.0).collect(),
            (1..=BOOST_GEARS).map(|gear| gear as f32).collect(),
        ];
        Self {
            spring,
            target: Table::bake(axes, |_| spring),
        }
    }

    /// The highest boost it asks for.
    pub fn most(&self) -> f32 {
        self.target.values().iter().copied().fold(0.0, f32::max)
    }
}

/// EGT protection (`EcuModel::egt`, with an EGT probe fitted): while the probe reads over
/// `limit` (K) it steps in over `EGT_RISE`, richening the mixture by up to `EGT_RICHER` of
/// its λ in its first half and, in its second, taking up to `EGT_BOOST_CUT` off the
/// wastegate's target; it lets go over `EGT_FALL` once the probe reads under the limit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EgtProtection {
    pub on: bool,
    pub limit: f32,
}

impl EgtProtection {
    /// The factory's settings: the limit a little under where the turbine wears.
    pub const FACTORY: Self = Self {
        on: true,
        limit: super::damage::TURBINE_LIMIT - 20.0,
    };
    /// The limits a tune can hold (K).
    pub const LIMITS: std::ops::RangeInclusive<f32> = 973.0..=1373.0;
}

/// EGT protection's pace: the time to step in fully, and to let go (s); the most it
/// richens (share of the target λ) and the most boost it takes off (Pa).
const EGT_RISE: f32 = 1.0;
const EGT_FALL: f32 = 4.0;
const EGT_RICHER: f32 = 0.1;
const EGT_BOOST_CUT: f32 = 30e3;

/// Knock control (`EcuModel::knock`, with a knock sensor fitted): the sensor hears knock
/// louder than the engine's own clatter, which grows with the revs (`hears`); then the
/// spark comes back by `step` (°) at once, again every `KNOCK_REACTION` while it still
/// hears it, up to `most`; once it's heard nothing for `KNOCK_HOLD` it gives back
/// `recovery` (°/s) every `KNOCK_HOLD`. One retard for the whole engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnockControl {
    pub on: bool,
    /// How loud a knock it takes: 1 the factory's (0.5° past the limit at 2000 rpm, 2° at
    /// 7000); more hears fainter knock, and from some point the engine's own clatter.
    pub sensitivity: f32,
    pub step: f32,
    pub recovery: f32,
    pub most: f32,
}

impl KnockControl {
    /// The factory's settings.
    pub const FACTORY: Self = Self {
        on: true,
        sensitivity: 1.0,
        step: 3.0,
        recovery: 1.0,
        most: 10.0,
    };

    /// The settings a tune can hold: sensitivity, step, recovery (°/s), most (°).
    pub const SENSITIVITIES: std::ops::RangeInclusive<f32> = 0.25..=4.0;
    pub const STEPS: std::ops::RangeInclusive<f32> = 0.5..=8.0;
    pub const RECOVERIES: std::ops::RangeInclusive<f32> = 0.1..=10.0;
    pub const MOSTS: std::ops::RangeInclusive<f32> = 0.0..=20.0;

    /// The settings are all within what a tune can hold.
    pub fn fine(&self) -> bool {
        Self::SENSITIVITIES.contains(&self.sensitivity)
            && Self::STEPS.contains(&self.step)
            && Self::RECOVERIES.contains(&self.recovery)
            && Self::MOSTS.contains(&self.most)
    }

    /// Whether the sensor, as set, hears `knock` (degrees past the limit) at `rpm`: the
    /// knock's ring and the engine's own mechanical noise together over a threshold, which
    /// the factory set where the noise alone never reaches it (0.5° of knock at 2000 rpm,
    /// 2° at 7000). Deterministic: no random noise.
    pub fn hears(&self, knock: f32, rpm: f32) -> bool {
        let noise = engine_noise(rpm);
        let factory = noise + (0.5 + 1.5 * (rpm - 2000.0) / 5000.0).max(0.2);
        knock + noise > factory / self.sensitivity
    }
}

/// The engine's own mechanical noise at the knock sensor, as degrees of knock that would
/// ring as loud: it grows with the square of the revs.
fn engine_noise(rpm: f32) -> f32 {
    KNOCK_NOISE * maths::powi(rpm / 7000.0, 2)
}

/// The most rows and columns of an ECU's map.
const MOST_ROWS: usize = 40;

/// What the cells of a tune's maps hold, in the order of `Ecu::tables`, and its settings in
/// that of `Ecu::settings`: what's past them is no tune.
type Held = (&'static str, std::ops::RangeInclusive<f32>);
const TABLES: [Held; 11] = [
    ("ve", 0.0..=3.0),
    ("lambda", 0.5..=2.0),
    ("spark", -40.0..=80.0),
    ("intake_phase", 0.0..=90.0),
    ("exhaust_phase", 0.0..=90.0),
    ("ve_high", 0.0..=3.0),
    ("lambda_high", 0.5..=2.0),
    ("spark_high", -40.0..=80.0),
    ("boost_target", 0.0..=MOST_BOOST),
    ("direct_share", 0.0..=1.0),
    ("flex_spark", -20.0..=40.0),
];
const SETTINGS: [Held; 18] = [
    ("displacement", 1e-4..=2e-2),
    ("idle_rpm", 300.0..=3000.0),
    ("rev_limit", 1000.0..=20_000.0),
    ("limiter_cut", 0.0..=1.0),
    ("limiter_fuel", 0.0..=1.0),
    ("trim_limit", 0.0..=0.5),
    ("cam_switch_rpm", 0.0..=20_000.0),
    ("cam_switch_map", 0.0..=1e6),
    ("knock_sensitivity", KnockControl::SENSITIVITIES),
    ("knock_step", KnockControl::STEPS),
    ("knock_recovery", KnockControl::RECOVERIES),
    ("knock_most", KnockControl::MOSTS),
    ("egt_limit", EgtProtection::LIMITS),
    ("map_sensor", MAP_SENSORS),
    ("boost_spring", 0.0..=MOST_BOOST),
    ("rail_pressure", direct::RAIL_PRESSURES),
    ("ethanol", 0.0..=1.0),
    ("flex_boost", 0.0..=MOST_BOOST),
];

impl EcuModel {
    /// Whether `table` is one its map `name` can be: by rpm and manifold pressure (boost
    /// targets: gear), as far as they reach and with only so many cells.
    fn reaches(&self, name: &str, table: &Table) -> bool {
        let up = match name {
            "boost_target" => 12.0,
            _ => self.pressure as f32 * 1e3,
        };
        let within = |axis: &[f32], most: f32| {
            axis.len() <= MOST_ROWS && axis.iter().all(|x| (0.0..=most).contains(x))
        };
        matches!(table.axes(), [rpm, map]
            if within(rpm, self.revs as f32) && within(map, up))
    }
}

/// An ECU: speed-density fuelling from rpm, manifold pressure and intake air temperature,
/// a spark map, a rev limiter and idle control; and, if its model can, cam switching and
/// phasing (otherwise the cams stay on the first profile, unphased).
#[derive(Clone, Debug, PartialEq)]
pub struct Ecu {
    pub model: EcuModel,
    /// Engine size as set up in the ECU: displacement (m³) and cylinders.
    pub displacement: f32,
    pub cylinders: u32,
    /// Volumetric efficiency the ECU assumes, by rpm and manifold pressure (Pa).
    pub ve: Table,
    /// Air-fuel ratio to aim for (λ), by rpm and manifold pressure.
    pub lambda: Table,
    /// Spark advance (degrees before top dead centre), by rpm and manifold pressure.
    pub spark: Table,
    pub idle_rpm: f32,
    /// Rev limiter: at `rev_limit` the fuel is cut for `limiter_cut`, then back on for at
    /// least `limiter_fuel` (s), so the engine audibly bounces off the limiter.
    pub rev_limit: f32,
    pub limiter_cut: f32,
    pub limiter_fuel: f32,
    /// The most the closed loop trims the fuel by (share either way).
    pub trim_limit: f32,
    /// Cam control, used if the model has it.
    pub cams: CamControl,
    /// The injectors the ECU works its pulses out for: a stock ECU's the factory's, a
    /// programmable one's what its tune says (right or not).
    pub injectors: Injectors,
    /// How far the intake pressure sensor reads the ECU takes to be fitted (Pa), right or not.
    pub sensor: f32,
    /// Knock control, used if the model has it and a knock sensor is fitted.
    pub knock: KnockControl,
    /// EGT protection, used if the model has it and an EGT probe is fitted.
    pub egt: EgtProtection,
    /// Boost control, used if the model has it and a solenoid is fitted.
    pub boost: BoostControl,
    /// Direct injection, used if the model drives direct injectors.
    pub direct: DirectControl,
    /// The fuel it injects for, and what it does on E85 if it reads a flex fuel sensor.
    pub flex: FlexControl,
    /// The intake behind the throttle as the ECU was calibrated for it (throttle and idle
    /// valve sizes, plenum volume): its model of how the manifold fills (`manifold_ahead`).
    pub intake: Intake,
}

/// The share of `fuel` (kg a cylinder and cycle at `rpm`) that an ECU driving `injection` has the
/// direct injectors of `hardware` inject, as the factory has it: none where there are none, all of it
/// without injectors in the ports, else as much as they and their pump give with something in hand.
fn direct_share(hardware: &EngineHardware, injection: Injection, fuel: f32, rpm: f32) -> f32 {
    match &hardware.direct {
        Some(there) if injection.direct() => match hardware.injectors {
            Some(_) if injection.port() => {
                let rail = there.rail(f32::MAX);
                let most = there.most(&Blend::of(0.0), rail, hardware.cylinders, rpm);
                (DIRECT_UP_TO * most / fuel).min(1.0)
            }
            _ => 1.0,
        },
        _ => 0.0,
    }
}

/// The factory's idle speed for `hardware`: wild cams (on the profile it idles on) run too
/// roughly for a low idle, from the overlap of the intake's and exhaust's opening (crank
/// degrees: a long duration on a wide lobe separation idles smoothly).
fn idle_rpm(hardware: &EngineHardware) -> f32 {
    let cam = &hardware.cams[0];
    let overlap = (cam.intake_duration + cam.exhaust_duration) / 2.0 - 2.0 * cam.lobe_separation;
    850.0 + 12.5 * (overlap - 20.0).max(0.0)
}

/// The factory's rev limit for `hardware` with a `model` ECU: without cam control, the
/// valvetrain stays on the first profile.
fn rev_limit(hardware: &EngineHardware, model: EcuModel) -> f32 {
    hardware.safe_rpm(if model.switching { usize::MAX } else { 0 })
}

/// When to switch cam profiles, and where to put the phasers.
#[derive(Clone, Debug, PartialEq)]
pub struct CamControl {
    /// Switch to the second cam profile above `switch_rpm` with the manifold pressure above
    /// `switch_map` (Pa), and back a little below either.
    pub switch_rpm: f32,
    pub switch_map: f32,
    /// Intake cam advance and exhaust cam retard (crank degrees), by rpm and manifold
    /// pressure.
    pub intake_phase: Table,
    pub exhaust_phase: Table,
    /// The fuel (VE), target λ and spark maps on the second cam profile (the ECU's own on
    /// the first).
    pub ve: Table,
    pub lambda: Table,
    pub spark: Table,
}

/// The ECU's memory between steps.
#[derive(Clone, Copy, Debug)]
pub struct EcuState {
    /// Time left in the rev limiter's cycle: fuel cut, then fuel back on.
    limiter: f32,
    /// Integral term of the idle controller (valve opening).
    idle: f32,
    /// Fuel cut on the overrun.
    overrun: bool,
    /// On the second cam profile.
    high_cam: bool,
    /// The λ the lambda sensor has caught up with, the closed loop's fuel trim, and which
    /// side of λ = 1 a narrowband sensor last said.
    sensed: f32,
    trim: f32,
    rich: bool,
    /// Knock control: the spark pulled back (°), the time since it last changed and since
    /// the sensor last heard knock (s).
    retard: f32,
    since: f32,
    quiet: f32,
    /// EGT protection: how far it has stepped in (0..1).
    protecting: f32,
    /// The ducts' and the manifold's pressures in the ECU's own model of the intake (Pa; 0
    /// until it first runs), which say how far the manifold moves within a step
    /// (`Ecu::manifold_ahead`).
    tract: f32,
    manifold: f32,
    /// What boost control has learnt the solenoid's duty needs over what it reckons.
    boost: f32,
}

impl Default for EcuState {
    fn default() -> Self {
        Self {
            limiter: 0.0,
            idle: 0.0,
            overrun: false,
            high_cam: false,
            sensed: 1.0,
            trim: 0.0,
            rich: false,
            retard: 0.0,
            since: 0.0,
            quiet: 0.0,
            protecting: 0.0,
            tract: 0.0,
            manifold: 0.0,
            boost: 0.0,
        }
    }
}

impl EcuState {
    /// Whether the rev limiter cuts the fuel at `rpm` (as in `Ecu::step`).
    pub fn limiting(&self, ecu: &Ecu, rpm: f32) -> bool {
        self.limiter > ecu.limiter_fuel || rpm > ecu.rev_limit + 200.0
    }

    /// The λ the lambda sensor has caught up with (what a wideband sensor reads, whatever
    /// the ECU makes of it; infinite without fuel).
    pub fn sensed(&self) -> f32 {
        self.sensed
    }

    /// Whether the fuel is cut on the overrun.
    pub fn overrun(&self) -> bool {
        self.overrun
    }
}

impl Ecu {
    /// A `model` ECU with nothing in its tables, for an engine only to be looked at (or
    /// heard, by its idle speed and rev limit): it never runs one.
    pub fn blank(hardware: &EngineHardware, model: EcuModel) -> Self {
        let table = || Table::bake(vec![vec![0.0]; 2], |_| 0.0);
        Self {
            model,
            displacement: hardware.displacement(),
            cylinders: hardware.cylinders,
            ve: table(),
            lambda: table(),
            spark: table(),
            idle_rpm: idle_rpm(hardware),
            rev_limit: rev_limit(hardware, model),
            limiter_cut: 0.08,
            limiter_fuel: 0.04,
            trim_limit: TRIM_LIMIT,
            injectors: hardware.injectors.unwrap_or(UNTOLD_INJECTORS),
            sensor: hardware.map_sensor.unwrap_or(UNTOLD_MAP_SENSOR),
            knock: KnockControl::FACTORY,
            egt: EgtProtection::FACTORY,
            intake: hardware.intake.calibrated(),
            boost: BoostControl::of(hardware),
            direct: DirectControl::of(hardware, table()),
            flex: FlexControl::none(table()),
            cams: CamControl {
                switch_rpm: f32::INFINITY,
                switch_map: f32::INFINITY,
                intake_phase: table(),
                exhaust_phase: table(),
                ve: table(),
                lambda: table(),
                spark: table(),
            },
        }
    }

    /// A factory tune of a `model` ECU for the hardware: its VE table matches the engine,
    /// it runs λ = 1 at part load and richer towards full load, and the spark just short
    /// of MBT or of the knock limit on `octane` fuel (with the charge as hot as the turbo's
    /// or supercharger's compressor leaves it), whichever comes first. With a turbo or a
    /// supercharger, the maps reach 300 kPa (further with a sensor that reads further, on an ECU
    /// whose maps do) and go richer still on boost; with a turbo
    /// richer again where the
    /// turbine inlet would come near its limit (`TURBINE_MARGIN`). With cam control, it switches
    /// cams where the second profile breathes better, and phases the cams for the most air
    /// under load (at rest at light load).
    pub fn calibrated(
        hardware: &EngineHardware,
        maps: &EngineMaps,
        octane: f32,
        model: EcuModel,
    ) -> Self {
        let boosted = hardware.turbo.is_some() || hardware.supercharger.is_some();
        // (No further than the ECU's maps reach.)
        let top = (if boosted { 30 } else { 11 }).min(model.pressure / 10);
        let axes = || {
            let rpm = (0..19).map(|i| i as f32 * 500.0).collect();
            let further = (1..=5).map(|i| 300e3 + i as f32 * 25e3);
            let far = (hardware.map_sensor.unwrap_or(0.0)).min(model.pressure as f32 * 1e3);
            let further = further.filter(|&map| boosted && far > 300e3 && map <= far);
            let map = (1..=top).map(|i| i as f32 * 10e3).chain(further).collect();
            vec![rpm, map]
        };
        let lambda = |map: f32| {
            1.0 - 0.12 * ((map - 60e3) / 35e3).clamp(0.0, 1.0)
                - 0.1 * ((map - 100e3) / 100e3).clamp(0.0, 1.0)
        };
        // On the dyno: the charge as warm as the intercooler leaves it, the exhaust
        // pressure whatever the turbo and exhaust make with the wastegate on its spring.
        let cooler = hardware.intercooler.as_ref();
        let charge = |map| match (&hardware.turbo, &hardware.supercharger) {
            (Some(turbo), _) => turbo::expected_charge(turbo, cooler, map),
            (None, Some(charger)) => super::supercharger::expected_charge(charger, cooler, map),
            (None, None) => AMBIENT_TEMPERATURE,
        };
        let wastegate = |map: f32| {
            hardware.turbo.as_ref().map_or(0.0, |turbo| {
                turbo::wastegate_opening(&turbo.wastegate, map - AMBIENT_PRESSURE)
            })
        };
        let displacement = hardware.displacement();
        let mut cams = CamControl::calibrated(hardware, maps, model.switching, axes);
        // The phasers where the ECU puts them.
        let phases = |rpm: f32, map: f32| {
            if !model.phasers {
                return (0.0, 0.0);
            }
            let point = [rpm, map];
            (
                cams.intake_phase.get(&point),
                cams.exhaust_phase.get(&point),
            )
        };
        let load = |ve: f32, map: f32| ve * map / (R_AIR * charge(map)) / super::ambient_density();
        // What's injected straight into the cylinders where they draw `ve`: the share of the fuel,
        // and what it is for each kg of air.
        let share = |ve: f32, rpm: f32, map: f32| {
            let air = load(ve, map) * super::ambient_density() * displacement;
            let fuel = air / hardware.cylinders as f32 / (STOICHIOMETRIC * lambda(map));
            direct_share(hardware, model.injection, fuel, rpm)
        };
        let injected = |share: f32, lambda: f32| share / (STOICHIOMETRIC * lambda);
        // The exhaust's flow (kg/s) at a load, and what the manifold cools it from `port`
        // (K) to by its end (the turbine's inlet).
        let flow = |load: f32, rpm: f32, lambda: f32| {
            let air = load * super::ambient_density() * displacement;
            air * (1.0 + 1.0 / (STOICHIOMETRIC * lambda)) * rpm / 120.0
        };
        let collector = |flow: f32, port: f32| {
            super::manifold::collector_temperature(hardware, flow, port, AMBIENT_TEMPERATURE)
        };
        // The fuel, spark and λ maps for cam profile `profile`.
        let tables = |profile: usize| {
            let ve = Table::bake(axes(), |p| {
                let (rpm, map) = (p[0], p[1]);
                let (intake, exhaust_phase) = phases(rpm, map);
                let mut exhaust = AMBIENT_PRESSURE;
                let mut ve = 0.0;
                for _ in 0..3 {
                    ve = maps.ve(profile, rpm, map, exhaust / map, intake, exhaust_phase);
                    let share = share(ve, rpm, map);
                    if share > 0.0 {
                        let cooled = direct::cooling(&direct::PETROL, injected(share, lambda(map)));
                        ve *= direct::breathing(cooled, charge(map));
                    }
                    let flow = flow(load(ve, map), rpm, lambda(map));
                    let port = maps.exhaust_temperature(profile, rpm, load(ve, map));
                    let temperature = collector(flow, port);
                    exhaust = super::exhaust_pressure(hardware, flow, temperature, wastegate(map));
                }
                ve
            });
            let spark = Table::bake(axes(), |p| {
                let (rpm, map) = (p[0], p[1]);
                let direct = share(ve.get(p), rpm, map);
                let load = load(ve.get(p), map);
                let shift = maps::knock_limit_shift(charge(map), 363.0, octane);
                let mut knock = maps.knock_limit(profile, rpm, load) + shift;
                if direct > 0.0 {
                    knock += direct::knock_shift(&direct::PETROL, injected(direct, lambda(map)));
                }
                maps.mbt(profile, rpm, load).min(knock) - 2.0
            });
            let lambda = Table::bake(axes(), |p| {
                let (rpm, map) = (p[0], p[1]);
                let lambda = lambda(map);
                if hardware.turbo.is_none() {
                    return lambda;
                }
                let load = load(ve.get(p), map);
                let offset = spark.get(p) - maps.mbt(profile, rpm, load);
                let port = maps.burnt_temperature(profile, rpm, load, offset, lambda);
                let hot = collector(flow(load, rpm, lambda), port);
                // Each hundredth richer takes 4 K off.
                let over = hot - (TURBINE_LIMIT - TURBINE_MARGIN);
                (lambda - over.max(0.0) / 400.0).max(RICHEST)
            });
            (ve, spark, lambda)
        };
        let (ve, spark, lambda) = tables(0);
        // The second profile's maps where the ECU can switch to one (else the first's).
        (cams.ve, cams.spark, cams.lambda) = if model.switching && hardware.cams.len() > 1 {
            tables(1)
        } else {
            (ve.clone(), spark.clone(), lambda.clone())
        };
        // (Of both profiles' air the most: their pump and injectors have to keep up with either.)
        let flex = match model.flex {
            true => {
                // The spark there is room for on E85 over the map's, on either profile.
                let blend = Blend::of(E85);
                let gain = |rpm: f32, map: f32| {
                    [(0, &ve, &spark), (1, &cams.ve, &cams.spark)]
                        .into_iter()
                        .take(if model.switching {
                            hardware.cams.len()
                        } else {
                            1
                        })
                        .map(|(profile, ve, spark)| {
                            let (p, lambda) = ([rpm, map], lambda.get(&[rpm, map]));
                            let direct = share(ve.get(&p), rpm, map);
                            let fuel = &blend.evaporating;
                            let injected = 1.0 / (fuel.stoichiometric * lambda);
                            let load = load(ve.get(&p), map);
                            let knock = maps.knock_limit(profile, rpm, load)
                                + maps::knock_limit_shift(charge(map), 363.0, E85_OCTANE)
                                + direct::knock_shift(fuel, direct * injected)
                                + direct::port_knock_shift(fuel, (1.0 - direct) * injected);
                            let best = maps.mbt(profile, rpm, load) * blend.advance;
                            best.min(knock) - 2.0 - spark.get(&p)
                        })
                        .fold(FLEX_SPARK, f32::min)
                };
                // (So coarse a map takes the least around each of its points.)
                let around = |p: &[f32]| {
                    let near = |[r, m]: [f32; 2]| gain((p[0] + r).max(500.0), p[1] + m);
                    [
                        [0.0, 0.0],
                        [-500.0, -20e3],
                        [500.0, -20e3],
                        [-500.0, 20e3],
                        [500.0, 20e3],
                    ]
                    .map(near)
                    .into_iter()
                    .fold(f32::MAX, f32::min)
                };
                let boosts = model.boost && hardware.boost_solenoid;
                let spring = hardware.turbo.as_ref().map_or(0.0, |t| t.wastegate.spring);
                FlexControl {
                    ethanol: 0.0,
                    spark: Table::bake(flex_axes(&model), around),
                    boost: if boosts { FLEX_BOOST * spring } else { 0.0 },
                }
            }
            false => FlexControl::none(Table::bake(vec![vec![0.0]; 2], |_| 0.0)),
        };
        let directly = Table::bake(axes(), |p| share(ve.get(p).max(cams.ve.get(p)), p[0], p[1]));
        Self {
            model,
            cams,
            direct: DirectControl::of(hardware, directly),
            flex,
            displacement: hardware.displacement(),
            cylinders: hardware.cylinders,
            lambda,
            ve,
            spark,
            idle_rpm: idle_rpm(hardware),
            rev_limit: rev_limit(hardware, model),
            limiter_cut: 0.08,
            limiter_fuel: 0.04,
            trim_limit: TRIM_LIMIT,
            injectors: hardware.injectors.unwrap_or(UNTOLD_INJECTORS),
            sensor: hardware.map_sensor.unwrap_or(UNTOLD_MAP_SENSOR),
            knock: KnockControl::FACTORY,
            egt: EgtProtection::FACTORY,
            boost: BoostControl::of(hardware),
            intake: hardware.intake.calibrated(),
        }
    }

    /// Whether the tune can go on an ECU of its model, whose maps reach only so far and whose
    /// settings only go so far: why not, if not. What a player's game sends is held to it.
    pub fn fine(&self) -> Result<(), String> {
        let model = &self.model;
        for ((name, table), (_, values)) in self.tables().into_iter().zip(TABLES) {
            if !model.reaches(name, table) {
                return Err(match name {
                    "boost_target" => format!(
                        "The tune's boost targets aren't by rpm (up to {}) and gear",
                        model.revs
                    ),
                    _ => format!(
                        "The tune's {name} map isn't one this ECU holds: it takes maps of up to \
                     {MOST_ROWS} by {MOST_ROWS} cells, to {} rpm and {} kPa",
                        model.revs, model.pressure
                    ),
                });
            }
            if !table.values().iter().all(|value| values.contains(value)) {
                return Err(format!(
                    "The tune's {name} map has values no engine runs on ({} to {} at most)",
                    values.start(),
                    values.end()
                ));
            }
        }
        for ((name, &value), (_, range)) in self.settings().into_iter().zip(SETTINGS) {
            if !range.contains(&value) {
                return Err(format!(
                    "The tune's {} is out of range ({} to {})",
                    name.replace('_', " "),
                    range.start(),
                    range.end()
                ));
            }
        }
        let intake = &self.intake;
        let intake = [
            intake.filter_area,
            intake.throttle_diameter,
            intake.idle_valve_area,
            intake.runner_length,
            intake.plenum_volume,
            intake.tract_volume,
        ];
        let fine = self.rev_limit <= model.revs as f32
            && self.rev_limit > self.idle_rpm
            && INJECTOR_FLOWS.contains(&self.injectors.flow)
            && INJECTOR_DEAD_TIMES.contains(&self.injectors.dead)
            && INJECTOR_FLOWS.contains(&self.direct.injectors.flow)
            && INJECTOR_DEAD_TIMES.contains(&self.direct.injectors.dead)
            && (1..=model.cylinders).contains(&self.cylinders)
            && intake.iter().all(|x| (1e-6..=2.0).contains(x));
        (fine.then_some(())).ok_or_else(|| "The tune's settings are out of range".into())
    }

    /// The intake manifold's pressure as the ECU has it (Pa), with it at `map`: what the sensor
    /// `fitted` reads (up to `fitted`; more pressure than that reads the same), taken for the
    /// one the ECU is told of. Without a sensor what its own model of the intake has (`state`),
    /// which knows nothing of boost.
    fn reads(&self, state: &EcuState, map: f32, fitted: Option<f32>) -> f32 {
        match fitted {
            Some(range) => {
                let seen = map.min(range);
                // (Told right, exactly what the sensor reads.)
                match self.sensor == range {
                    true => seen,
                    false => seen * self.sensor / range,
                }
            }
            None if state.manifold > 0.0 => state.manifold,
            None => AMBIENT_PRESSURE,
        }
    }

    /// The most boost its targets ask for (Pa) on whatever fuel, or without a flex fuel sensor (`sensed`)
    /// on the one it's told of.
    pub fn most_boost(&self, sensed: bool) -> f32 {
        let counts = match (self.model.flex, sensed) {
            (false, _) => 0.0,
            (true, true) => 1.0,
            (true, false) => FlexControl::counts(self.flex.ethanol),
        };
        self.boost.most() + self.flex.boost * counts
    }

    /// The share of ethanol it takes the fuel to have, with a flex fuel sensor reading `sensed`.
    pub fn takes_for(&self, sensed: Option<f32>) -> f32 {
        sensed
            .filter(|_| self.model.flex)
            .unwrap_or(self.flex.ethanol)
    }

    /// The boost asked for (Pa) with the `throttle` open so far, and the solenoid's duty for it
    /// (`BoostControl`), with the manifold read at `reads` (Pa) and `cut` (Pa) taken off by EGT
    /// protection and `more` (Pa) added for the fuel there is. Neither where the spring makes that much by itself.
    fn control_boost(
        &self,
        state: &mut EcuState,
        (rpm, gear): (f32, i8),
        throttle: f32,
        reads: f32,
        (cut, more): (f32, f32),
        dt: f32,
    ) -> (f32, f32) {
        let control = &self.boost;
        let spring = control.spring;
        let seen = self.sensor - AMBIENT_PRESSURE - BOOST_MARGIN;
        let asked = (control.target.get(&[rpm, f32::from(gear)]) + more).min(seen) - cut;
        let [from, to] = BOOST_THROTTLE;
        let pressed = ((throttle - from) / (to - from)).clamp(0.0, 1.0);
        let goal = spring + (asked - spring) * pressed;
        if goal <= spring || spring <= 0.0 {
            state.boost = 0.0;
            return (0.0, 0.0);
        }
        // What it takes for the actuator to feel just what holds it half open at the goal.
        let reckoned = (1.0 - (spring + HALF_OPEN) / goal) / SOLENOID_SHARE;
        let off = goal - (reads - AMBIENT_PRESSURE);
        let wanted = reckoned - BOOST_EASES * off + state.boost;
        // Learning only near the goal and while the duty can still follow.
        if off.abs() < BOOST_NEAR && (0.0..=1.0).contains(&wanted) {
            state.boost =
                (state.boost + BOOST_LEARNING * off * dt).clamp(-BOOST_LEARNS, BOOST_LEARNS);
        }
        (goal, wanted.clamp(0.0, 1.0))
    }

    /// The fuel (VE), target λ and spark maps on cam profile `profile`.
    pub fn maps_on(&self, profile: usize) -> (&Table, &Table, &Table) {
        if profile > 0 {
            (&self.cams.ve, &self.cams.lambda, &self.cams.spark)
        } else {
            (&self.ve, &self.lambda, &self.spark)
        }
    }

    /// How far the manifold's pressure moves within the next `dt` as the ECU's model of the
    /// intake has it (Pa): the ducts filled through the air filter from ambient, the
    /// manifold from them past the throttle (and idle valve) and drawn off by the cylinders
    /// as its `ve` table says, stepped as the engine steps its intake. Its pressures run on
    /// by themselves, never set from the sensor, so a steady engine gets nothing however
    /// well the model matches it; it knows nothing of a turbo's compressor (no boost comes
    /// of it: the sensor sees boost build). It starts from `reads`, what the ECU has the
    /// manifold at.
    fn manifold_ahead(
        &self,
        state: &mut EcuState,
        ve: &Table,
        sensors: &Sensors,
        reads: f32,
        idle_valve: f32,
        dt: f32,
    ) -> f32 {
        let (rpm, temperature) = (sensors.rpm.abs(), sensors.intake_temperature);
        if state.manifold <= 0.0 {
            (state.tract, state.manifold) = (AMBIENT_PRESSURE, reads);
        }
        let before = state.manifold;
        let intake = &self.intake;
        let area = intake_area(intake, sensors.throttle, idle_valve);
        let (tract_fill, manifold_fill) = (
            R_AIR * temperature / intake.tract_volume,
            R_AIR * temperature / intake.plenum_volume,
        );
        let swept = self.displacement * rpm / 120.0 / (R_AIR * temperature);
        let filter = |pt: f32| {
            orifice_flow(
                intake.filter_area,
                AMBIENT_PRESSURE,
                pt,
                AMBIENT_TEMPERATURE,
            )
        };
        let through = |pt: f32, pm: f32| orifice_flow(area, pt, pm, temperature);
        let draw = |pm: f32| ve.get(&[rpm, pm]) * pm * swept;
        let (h, d) = (dt / SUBSTEPS as f32, SLOPE_STEP);
        for _ in 0..SUBSTEPS {
            let (pt, pm) = (state.tract, state.manifold);
            let (fill, pass, drawn) = (filter(pt), through(pt, pm), draw(pm));
            let fill_slope = (filter(pt + d) - fill) / d;
            let pass_up = (through(pt + d, pm) - pass) / d;
            let pass_down = (through(pt, pm + d) - pass) / d;
            let draw_slope = (draw(pm + d) - drawn) / d;
            let (ht, hm) = (h * tract_fill, h * manifold_fill);
            let (a, b) = (1.0 - ht * (fill_slope - pass_up), ht * pass_down);
            let (c, e) = (-hm * pass_up, 1.0 - hm * (pass_down - draw_slope));
            let (rt, rm) = (ht * (fill - pass), hm * (pass - drawn));
            let det = a * e - b * c;
            state.tract = (pt + (rt * e - b * rm) / det).clamp(MAP_LEAST, 1e6);
            state.manifold = (pm + (a * rm - c * rt) / det).clamp(MAP_LEAST, 1e6);
        }
        state.manifold - before
    }

    /// One step with the engine as `sensors` read it; with a `carburettor` (and
    /// distributor) feeding and firing it, the ECU only idles it and limits its revs.
    pub fn step(
        &self,
        state: &mut EcuState,
        sensors: &Sensors,
        carburettor: Option<&Carburettor>,
        dt: f32,
    ) -> Actuators {
        let Sensors {
            rpm,
            map,
            map_sensor,
            throttle,
            air: drawn,
            intake_temperature,
            lambda: exhaust_lambda,
            wideband,
            knock: heard_knock,
            knock_sensor,
            egt,
            gear,
            solenoid,
            ethanol,
        } = *sensors;
        // The fuel it takes to be there (a carburettor's jets are for petrol), and how far its
        // figures for E85 count.
        let ethanol = match carburettor {
            Some(_) => 0.0,
            None => self.takes_for(ethanol),
        };
        let flex = match self.model.flex {
            true => FlexControl::counts(ethanol),
            false => 0.0,
        };
        // (A carburettor feels the pressure itself.)
        let map = match carburettor {
            Some(_) => map,
            None => self.reads(state, map, map_sensor),
        };
        let reads = map;
        // Rev limiter: a cut starts at the limit; after it the fuel comes back for a moment
        // even if the revs haven't dropped (in gear they barely do), unless the engine is
        // well over the limit.
        state.limiter = (state.limiter - dt).max(0.0);
        if state.limiter == 0.0 && rpm >= self.rev_limit {
            state.limiter = self.limiter_cut + self.limiter_fuel;
        }
        let limiter = state.limiter > self.limiter_fuel || rpm > self.rev_limit + 200.0;
        // Overrun: no fuel while the throttle is closed well above idle.
        let above_idle = rpm - self.idle_rpm;
        state.overrun = throttle < 0.01
            && (above_idle > OVERRUN_CUT || state.overrun && above_idle > OVERRUN_RESUME);
        // (A carburettor's idle circuit feeds on the overrun.)
        let cut = limiter || state.overrun && carburettor.is_none();

        // Idle: the valve holds the idle speed with the throttle closed; above idle it
        // closes for engine braking.
        let error = self.idle_rpm - rpm;
        if rpm < RUNNING_RPM {
            state.idle = 0.0;
        } else if throttle < 0.01 && error > -400.0 {
            state.idle = (state.idle + IDLE_I * error * dt).clamp(-IDLE_BASE, 0.5);
        }
        let idle_valve = (IDLE_BASE + state.idle + IDLE_P * error).clamp(0.0, 1.0);

        // Cams: switched with some hysteresis, phased by the maps.
        let cams = &self.cams;
        let margin = if state.high_cam { 1.0 } else { 0.0 };
        state.high_cam = self.model.switching
            && rpm > cams.switch_rpm - margin * CAM_HYSTERESIS_RPM
            && map > cams.switch_map - margin * CAM_HYSTERESIS_MAP;
        let point = [rpm, map];
        let (intake_phase, exhaust_phase) = if self.model.phasers {
            (
                cams.intake_phase.get(&point),
                cams.exhaust_phase.get(&point),
            )
        } else {
            (0.0, 0.0)
        };
        let cam_profile = usize::from(state.high_cam);

        let (ve, lambda, spark) = self.maps_on(cam_profile);
        // Transient fuelling: the cylinders fill at the end of the step, with the manifold
        // where the throttle takes it within the step; the sensor read it before. The ECU
        // fuels and fires for what its own model of the intake says the step adds (the
        // throttle's movement: in a tip-in the manifold fills within a step), nothing once
        // the manifold has settled. A carburettor's fuel follows the air by itself.
        let map = match carburettor {
            Some(_) => map,
            None => {
                let ahead = self.manifold_ahead(state, ve, sensors, reads, idle_valve, dt);
                (map + ahead).max(MAP_LEAST)
            }
        };
        let point = [rpm, map];
        let air = ve.get(&point) * map * self.displacement
            / (R_AIR * intake_temperature * self.cylinders as f32);
        // EGT protection: stepping in while the probe reads over the limit, letting go
        // once it's back under.
        let guarding = self.model.egt && self.egt.on && carburettor.is_none();
        state.protecting = match egt {
            Some(egt) if guarding && egt > self.egt.limit => state.protecting + dt / EGT_RISE,
            Some(_) if guarding => state.protecting - dt / EGT_FALL,
            _ => 0.0,
        }
        .clamp(0.0, 1.0);
        let protecting = state.protecting;
        let richer = 1.0 - EGT_RICHER * (2.0 * protecting).min(1.0);
        let boost_cut = EGT_BOOST_CUT * (2.0 * protecting - 1.0).max(0.0);
        let target = lambda.get(&point) * richer;
        let boosts = self.model.boost && solenoid && map_sensor.is_some() && carburettor.is_none();
        let (boost_target, boost_duty) = match boosts && !cut {
            true => {
                let more = (boost_cut, self.flex.boost * flex);
                self.control_boost(state, (rpm, gear), throttle, reads, more, dt)
            }
            false => (0.0, 0.0),
        };

        // The lambda sensor follows the exhaust. Only at part throttle does the loop close:
        // with a wideband sensor (and an ECU that reads one) to any target; with a
        // narrowband one only where the target is λ = 1, the trim jumping at each switch
        // and ramping between (so the mixture hunts round it). Otherwise (full throttle
        // included) it's open and the trim lets go.
        // (No sensor in the exhaust reads as air does.)
        let seen = match exhaust_lambda {
            Some(lambda) if lambda.is_finite() => lambda.clamp(0.5, 2.0),
            _ => 2.0,
        };
        state.sensed += (seen - state.sensed) * (dt / SENSOR_LAG).min(1.0);
        let wideband = wideband && self.model.wideband;
        let running = exhaust_lambda.is_some()
            && rpm > RUNNING_RPM
            && !cut
            && throttle < PART_THROTTLE
            && carburettor.is_none();
        let limit = self.trim_limit.max(0.0);
        if running && wideband {
            let lean = state.sensed / target - 1.0;
            state.trim += WIDEBAND_GAIN * lean * dt;
        } else if running && (target - 1.0).abs() < STOICHIOMETRIC_BAND {
            let rich = state.sensed < 1.0;
            if rich != state.rich {
                state.trim += if rich {
                    -NARROWBAND_JUMP
                } else {
                    NARROWBAND_JUMP
                };
                state.rich = rich;
            }
            state.trim += if rich {
                -NARROWBAND_RAMP
            } else {
                NARROWBAND_RAMP
            } * dt;
        } else {
            state.trim *= (1.0 - dt / TRIM_RELEASE).max(0.0);
        }
        state.trim = state.trim.clamp(-limit, limit);
        let blend = Blend::of(ethanol);
        let direct = match (carburettor, self.model.injection) {
            (Some(_), _) | (_, Injection::Port) => 0.0,
            (_, Injection::Direct) => 1.0,
            // (As many litres as of petrol at most: their pump gives no more.)
            (_, Injection::Both) => {
                (self.direct.share.get(&point) / blend.volume()).clamp(0.0, 1.0)
            }
        };
        let air = match ethanol > 0.0 {
            true => air * direct::more_air(&blend.evaporating, target, direct, intake_temperature),
            false => air,
        };
        let fuel = match carburettor {
            _ if cut => 0.0,
            Some(carb) => drawn / (STOICHIOMETRIC * carb.mixture(rpm, map, throttle)),
            None => air / (blend.evaporating.stoichiometric * target) * (1.0 + state.trim),
        };
        let pulse = match carburettor {
            Some(_) => 0.0,
            None => direct::passing(&self.injectors, blend.passes).pulse(fuel * (1.0 - direct)),
        };
        // Knock control: pull the spark back when the sensor hears knock, a step at once
        // and again while it goes on; give it back slowly once it's quiet.
        let knock = &self.knock;
        let listening = self.model.knock && knock_sensor && knock.on && carburettor.is_none();
        let heard = listening && rpm > RUNNING_RPM && knock.hears(heard_knock, rpm);
        state.since += dt;
        state.quiet += dt;
        if !listening {
            state.retard = 0.0;
        } else if heard {
            state.quiet = 0.0;
            if state.retard == 0.0 || state.since >= KNOCK_REACTION {
                state.retard = (state.retard + knock.step).min(knock.most.max(0.0));
                state.since = 0.0;
            }
        } else if state.retard > 0.0 && state.quiet >= KNOCK_HOLD && state.since >= KNOCK_HOLD {
            state.retard = (state.retard - knock.recovery * KNOCK_HOLD).max(0.0);
            state.since = 0.0;
        }
        let retard = state.retard;
        let spark = match carburettor {
            Some(carb) => carb.advance(rpm, map, throttle),
            None if flex > 0.0 => spark.get(&point) + self.flex.spark.get(&point) * flex - retard,
            None => spark.get(&point) - retard,
        };
        let lambda_sensor = if wideband {
            state.sensed
        } else {
            narrowband_volts(state.sensed)
        };
        Actuators {
            fuel,
            pulse,
            spark,
            idle_valve,
            cam_profile,
            intake_phase,
            exhaust_phase,
            lambda_sensor,
            trim: state.trim,
            retard,
            heard,
            protecting,
            boost_cut,
            reads,
            boost_target,
            boost_duty,
            direct,
            ethanol,
        }
    }
}

impl CamControl {
    /// The factory's cam control over the ECU's map `axes`: switching to the second
    /// profile (if there is one) where it gives more air at full load up to the redline,
    /// and phasing
    /// for the most air from the middle of the load range up.
    fn calibrated(
        hardware: &EngineHardware,
        maps: &EngineMaps,
        switching: bool,
        axes: impl Fn() -> Vec<Vec<f32>>,
    ) -> Self {
        let positions = |range: f32| [0.0, range / 2.0, range];
        let ratio = |map: f32| (1.05 * AMBIENT_PRESSURE).max(1.1 * map) / map;
        // The phasing with the most air at a point on a profile, and that air.
        let best = |profile: usize, rpm: f32, map: f32| {
            let mut best = (0.0, 0.0, 0.0);
            for intake in positions(hardware.intake_phasing) {
                for exhaust in positions(hardware.exhaust_phasing) {
                    let ve = maps.ve(profile, rpm, map, ratio(map), intake, exhaust);
                    if ve > best.2 {
                        best = (intake, exhaust, ve);
                    }
                }
            }
            best
        };
        // From where the second profile breathes better all the way to the redline.
        let mut switch_rpm = 9500.0;
        if switching && hardware.cams.len() > 1 {
            let mut rpm = hardware.redline();
            while rpm >= 2000.0 && best(1, rpm, 100e3).2 > best(0, rpm, 100e3).2 {
                switch_rpm = rpm;
                rpm -= 100.0;
            }
        }
        let phase = |p: &[f32], exhaust: bool| {
            let (rpm, map) = (p[0], p[1]);
            let profile = usize::from(rpm > switch_rpm && map > SWITCH_MAP);
            let (intake_phase, exhaust_phase, _) = best(profile, rpm, map);
            let share = ((map - PHASE_FROM) / (PHASE_TO - PHASE_FROM)).clamp(0.0, 1.0);
            share * if exhaust { exhaust_phase } else { intake_phase }
        };
        let none = || Table::bake(vec![vec![0.0]; 2], |_| 0.0);
        Self {
            switch_rpm,
            switch_map: SWITCH_MAP,
            intake_phase: Table::bake(axes(), |p| phase(p, false)),
            exhaust_phase: Table::bake(axes(), |p| phase(p, true)),
            // Made by `Ecu::calibrated`.
            ve: none(),
            lambda: none(),
            spark: none(),
        }
    }
}

/// What a tune's text says it was made for: an engine build and an ECU, each if it has
/// the line (a saved car's text has no `ecu` line).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TuneOrigin {
    pub engine: Option<String>,
    pub ecu: Option<String>,
}

/// A tune's text's keys and the ECU's fields they stand for, one list for both ways: `$all`
/// gives every one in the text's order (writing), `$one` the field of a key (reading).
macro_rules! by_key {
    ($all:ident, $one:ident, $field:ty, $count:literal, { $($key:literal => $($at:ident).+,)* }) => {
        fn $all(&self) -> [(&'static str, &$field); $count] {
            [$(($key, &self.$($at).+)),*]
        }

        fn $one(&mut self, key: &str) -> Option<&mut $field> {
            match key {
                $($key => Some(&mut self.$($at).+),)*
                _ => None,
            }
        }
    };
}

/// What of the engine the ECU doesn't read or drive, or has wrong, and what an engine makes of
/// that, in plain sentences: for the dyno, the laptop and the shops. `name` is the ECU's. Nothing
/// on a factory car.
pub fn mismatches(hardware: &EngineHardware, ecu: &Ecu, name: &str) -> Vec<String> {
    use super::parts::bar;
    let model = &ecu.model;
    let mut said: Vec<String> = direct_mismatches(hardware, ecu, name).into_iter().collect();
    let mut say = |so: bool, what: &dyn Fn() -> String| {
        if so {
            said.push(what());
        }
    };
    say(hardware.wideband && !model.wideband, &|| {
        format!(
            "The {name} can't read a wideband lambda sensor: it only takes it for rich or lean."
        )
    });
    say(hardware.knock_sensor && !model.knock, &|| {
        format!("The {name} doesn't read a knock sensor: the one on the block does nothing for it.")
    });
    say(hardware.egt_probe && !model.egt, &|| {
        format!("The {name} doesn't read an EGT probe: only a gauge shows what it reads.")
    });
    say(hardware.cams.len() > 1 && !model.switching, &|| {
        format!("The {name} doesn't switch cams: the engine stays on its mild profile.")
    });
    let phased = hardware.intake_phasing > 0.0 || hardware.exhaust_phasing > 0.0;
    say(phased && !model.phasers, &|| {
        format!("The {name} doesn't drive cam phasers: the cams stay at rest.")
    });
    say(hardware.flex_sensor && !model.flex, &|| {
        format!(
            "The {name} doesn't read a flex fuel sensor: it takes whatever is in the tank for \
             {}.",
            fuel_name(ecu.flex.ethanol)
        )
    });
    let told = ecu.flex.ethanol > 0.0 && !(hardware.flex_sensor && model.flex);
    say(told && !model.carburettor, &|| {
        format!(
            "The tune is for {}, and nothing tells the {name} what's in the tank: on any other \
             fuel the mixture is wrong.",
            fuel_name(ecu.flex.ethanol)
        )
    });
    let gate = hardware.turbo.as_ref().map(|turbo| turbo.wastegate);
    say(hardware.boost_solenoid && !model.boost, &|| {
        format!(
            "The {name} doesn't drive a boost control solenoid: the wastegate's spring alone sets \
             the boost."
        )
    });
    if model.carburettor {
        return said;
    }
    let most = ecu.most_boost(hardware.flex_sensor);
    if let Some(gate) = gate.filter(|gate| model.boost && most > gate.spring + 1e3) {
        let (asked, held) = (bar(most), bar(gate.spring));
        if !hardware.boost_solenoid {
            say(true, &|| {
                format!(
                    "The tune asks for up to {asked} of boost, but there's no boost control solenoid: \
                 the wastegate's spring holds it at {held}."
                )
            });
        } else if most * (1.0 - SOLENOID_SHARE) > gate.spring {
            let reach = bar(gate.spring / (1.0 - SOLENOID_SHARE));
            say(true, &|| {
                format!(
                    "The tune asks for up to {asked} of boost: with the wastegate's spring at {held} \
                 the solenoid gets about {reach} at most."
                )
            });
        }
        let seen = ecu.sensor - AMBIENT_PRESSURE - BOOST_MARGIN;
        if hardware.boost_solenoid && hardware.map_sensor.is_some() && most > seen {
            say(true, &|| {
                format!(
                    "The tune asks for up to {asked} of boost, more than the {name} can see with its \
                 intake pressure sensor: it holds it to {}.",
                    bar(seen.max(gate.spring))
                )
            });
        }
    }
    let Some(range) = hardware.map_sensor else {
        said.push(format!(
            "No intake pressure sensor: the {name} guesses the pressure from the throttle and the \
             revs. It knows nothing of boost, and runs lean on it."
        ));
        return said;
    };
    say(ecu.sensor != range, &|| {
        let way = if ecu.sensor < range { "lean" } else { "rich" };
        format!(
            "The {name} is told of an intake pressure sensor up to {}, the one fitted reads up to \
             {}: it gets every pressure wrong and runs {way}.",
            bar(ecu.sensor),
            bar(range)
        )
    });
    // The boost its wastegate lets a turbo make, if the turbo can.
    if let Some(gate) = gate {
        let controlled = match hardware.boost_solenoid && model.boost {
            true => most.min(ecu.sensor - AMBIENT_PRESSURE - BOOST_MARGIN),
            false => 0.0,
        };
        let boost = AMBIENT_PRESSURE + (gate.spring + gate.span).max(controlled);
        said.extend(short_of(ecu, range, boost, name));
    }
    said
}

/// "petrol", "E85".
pub fn fuel_name(ethanol: f32) -> String {
    match ethanol >= 0.005 {
        true => crate::physics::fuel::share_label(ethanol),
        false => "petrol".into(),
    }
}

/// The same of the injectors into the ports and into the cylinders.
fn direct_mismatches(hardware: &EngineHardware, ecu: &Ecu, name: &str) -> Option<String> {
    if ecu.model.carburettor {
        return None;
    }
    let drives = ecu.model.injection;
    let shares = ecu.direct.share.values();
    let some_in_ports = drives == Injection::Both && shares.iter().any(|share| *share < 1.0);
    match (&hardware.direct, hardware.injectors) {
        (Some(_), Some(_)) if !drives.port() => Some(format!(
            "The {name} doesn't drive the injectors in the intake manifold: only the direct ones \
             inject."
        )),
        (Some(_), None) if some_in_ports => Some(format!(
            "The {name}'s tune has injectors in the ports inject some of the fuel, but there are \
             none: it runs lean."
        )),
        (None, _) if drives == Injection::Both && shares.iter().any(|s| *s > 0.0) => {
            Some(format!(
                "The {name}'s tune has direct injectors inject some of the fuel, but the engine has \
                 none: it runs lean."
            ))
        }
        (Some(there), _) => (there.pump)
            .filter(|pump| drives.direct() && ecu.direct.rail > pump.pressure + 0.5)
            .map(|pump| {
                format!(
                    "The {name} asks for {:.0} bar in the direct injectors' rail, but its pump holds \
                     {:.0} at most.",
                    ecu.direct.rail, pump.pressure
                )
            }),
        _ => None,
    }
}

/// What a manifold at `pressure` (Pa) is too much for: the sensor (which reads up to `range`),
/// else the maps.
pub fn short_of(ecu: &Ecu, range: f32, pressure: f32, name: &str) -> Option<String> {
    use super::parts::bar;
    let reach = ecu.ve.axes().get(1).and_then(|axis| axis.last()).copied();
    if range < pressure {
        Some(format!(
            "The intake pressure sensor reads up to {}, the boost takes the manifold to {}: past \
             what it reads the engine runs lean. It needs one that reads further.",
            bar(range),
            bar(pressure)
        ))
    } else if reach.is_some_and(|reach| reach < pressure) {
        Some(format!(
            "The {name}'s maps end at {}, the boost takes the manifold to {}: past them the spark \
             and the mixture are those of the last row.",
            bar(reach.unwrap_or(0.0)),
            bar(pressure)
        ))
    } else {
        None
    }
}

/// Tunes as text: a comment, `engine <name>` (the build it was made for), `ecu <name>` (the
/// ECU it was made on), the settings as `<key> <value>`, and the maps (see
/// `table::write_table`). The cam control's settings and maps are only written for ECUs
/// that have it.
impl Ecu {
    pub fn to_text(&self, engine: &str, ecu: &str) -> String {
        let model = &self.model;
        let has = [
            model.cam_control(),
            model.boost,
            model.injection.direct(),
            model.flex,
        ];
        self.write_text(engine, ecu, has)
    }

    /// As `to_text`, with the cam control's settings and maps whatever the ECU, and the
    /// intake it was calibrated for (a saved car's ECU comes back exactly as it was).
    pub fn to_text_whole(&self, engine: &str) -> String {
        let intake = &self.intake;
        let figures = [
            intake.filter_area,
            intake.throttle_diameter,
            intake.idle_valve_area,
            intake.runner_length,
            intake.plenum_volume,
            intake.tract_volume,
        ];
        let words: Vec<String> = figures.iter().map(f32::to_string).collect();
        self.write_text(engine, "", [true; 4]) + &format!("intake {}\n", words.join(" "))
    }

    /// With the settings and maps of the cam control, the boost control, the direct injection and the
    /// flex fuel control as the ECU `has` them.
    fn write_text(&self, engine: &str, ecu: &str, has: [bool; 4]) -> String {
        let [cams, boost, direct, flex] = has;
        let mut text = format!("# car-sim ECU tune\nengine {engine}\n");
        if !ecu.is_empty() {
            text += &format!("ecu {ecu}\n");
        }
        text += &format!("cylinders {}\n", self.cylinders);
        let injectors = &self.injectors;
        text += &format!("injectors {} {:.3}\n", injectors.flow, injectors.dead * 1e3);
        if direct {
            let Injectors { flow, dead } = self.direct.injectors;
            text += &format!("direct_injectors {flow} {:.3}\n", dead * 1e3);
        }
        text += &format!("knock_control {}\n", u8::from(self.knock.on));
        text += &format!("egt_protection {}\n", u8::from(self.egt.on));
        for (key, value) in self.settings() {
            let there = match key {
                "boost_spring" => boost,
                "rail_pressure" => direct,
                "flex_boost" => flex,
                _ => cams || !key.starts_with("cam_"),
            };
            if there {
                text += &format!("{key} {value}\n");
            }
        }
        for (name, table) in self.tables() {
            let there = match name {
                "boost_target" => boost,
                "direct_share" => direct,
                "flex_spark" => flex,
                _ => cams || !(name.ends_with("_phase") || name.ends_with("_high")),
            };
            if there {
                table::write_table(&mut text, name, table);
            }
        }
        text
    }

    /// Reads a tune written by `to_text` into this ECU; whatever is missing or broken keeps
    /// its value, and the ECU stays the model it is. Returns what the tune was made for.
    pub fn read_text(&mut self, text: &str) -> TuneOrigin {
        let mut origin = TuneOrigin::default();
        let mut tables = Vec::new();
        table::read_text(
            text,
            |key, value| match key {
                "engine" => origin.engine = Some(value.to_string()),
                "ecu" => origin.ecu = Some(value.to_string()),
                "cylinders" => self.cylinders = value.parse().unwrap_or(self.cylinders),
                "knock_control" => self.knock.on = value != "0",
                "egt_protection" => self.egt.on = value != "0",
                // Flow (cc/min) and dead time (ms).
                "injectors" | "direct_injectors" => {
                    let numbers: Vec<f32> = (value.split_whitespace())
                        .filter_map(|word| word.parse().ok())
                        .collect();
                    // (To 10 µs, so the text's milliseconds come back as they were.)
                    if let [flow, ms] = numbers[..]
                        && let dead = (ms * 100.0).round() / 1e5
                        && INJECTOR_FLOWS.contains(&flow)
                        && INJECTOR_DEAD_TIMES.contains(&dead)
                    {
                        let told = match key {
                            "injectors" => &mut self.injectors,
                            _ => &mut self.direct.injectors,
                        };
                        *told = Injectors { flow, dead };
                    }
                }
                // (Only a saved car's text has it.)
                "intake" => {
                    let numbers: Vec<f32> = (value.split_whitespace())
                        .filter_map(|word| word.parse().ok())
                        .collect();
                    if let [filter, throttle, idle, runner, plenum, tract] = numbers[..]
                        && numbers.iter().all(|x| (1e-6..=2.0).contains(x))
                    {
                        let intake = &mut self.intake;
                        (intake.filter_area, intake.throttle_diameter) = (filter, throttle);
                        (intake.idle_valve_area, intake.runner_length) = (idle, runner);
                        (intake.plenum_volume, intake.tract_volume) = (plenum, tract);
                    }
                }
                _ => {
                    let value = value.parse::<f32>().ok().filter(|v| v.is_finite());
                    if let (Some(field), Some(value)) = (self.setting(key), value) {
                        *field = value;
                    }
                }
            },
            |name, axes, values| tables.push((name.to_string(), axes, values)),
        );
        // Knock control's settings within what a tune holds.
        let knock = &mut self.knock;
        let within = |value: f32, range: std::ops::RangeInclusive<f32>| {
            value.clamp(*range.start(), *range.end())
        };
        knock.sensitivity = within(knock.sensitivity, KnockControl::SENSITIVITIES);
        knock.step = within(knock.step, KnockControl::STEPS);
        knock.recovery = within(knock.recovery, KnockControl::RECOVERIES);
        knock.most = within(knock.most, KnockControl::MOSTS);
        self.egt.limit = within(self.egt.limit, EgtProtection::LIMITS);
        self.sensor = within(self.sensor, MAP_SENSORS);
        self.direct.rail = within(self.direct.rail, direct::RAIL_PRESSURES);
        self.flex.ethanol = within(self.flex.ethanol, 0.0..=1.0);
        self.flex.boost = within(self.flex.boost, 0.0..=MOST_BOOST);
        // (And maps only as far as this ECU's reach.)
        let model = self.model;
        for (name, axes, values) in tables {
            if let (Some(target), Some(table)) = (
                self.table(&name),
                Table::from_parts(axes, values).filter(|table| model.reaches(&name, table)),
            ) {
                *target = table;
            }
        }
        origin
    }

    by_key!(settings, setting, f32, 18, {
        "displacement" => displacement,
        "idle_rpm" => idle_rpm,
        "rev_limit" => rev_limit,
        "limiter_cut" => limiter_cut,
        "limiter_fuel" => limiter_fuel,
        "trim_limit" => trim_limit,
        "cam_switch_rpm" => cams.switch_rpm,
        "cam_switch_map" => cams.switch_map,
        "knock_sensitivity" => knock.sensitivity,
        "knock_step" => knock.step,
        "knock_recovery" => knock.recovery,
        "knock_most" => knock.most,
        "egt_limit" => egt.limit,
        "map_sensor" => sensor,
        "boost_spring" => boost.spring,
        "rail_pressure" => direct.rail,
        "ethanol" => flex.ethanol,
        "flex_boost" => flex.boost,
    });

    by_key!(tables, table, Table, 11, {
        "ve" => ve,
        "lambda" => lambda,
        "spark" => spark,
        "intake_phase" => cams.intake_phase,
        "exhaust_phase" => cams.exhaust_phase,
        "ve_high" => cams.ve,
        "lambda_high" => cams.lambda,
        "spark_high" => cams.spark,
        "boost_target" => boost.target,
        "direct_share" => direct.share,
        "flex_spark" => flex.spark,
    });
}

crate::snapshot::snapshot!(EcuState {
    limiter,
    idle,
    overrun,
    high_cam,
    sensed,
    trim,
    rich,
    retard,
    since,
    quiet,
    protecting,
    tract,
    manifold,
    boost
});
crate::snapshot::snapshot!(Actuators {
    fuel,
    pulse,
    spark,
    idle_valve,
    cam_profile,
    intake_phase,
    exhaust_phase,
    lambda_sensor,
    trim,
    retard,
    heard,
    protecting,
    boost_cut,
    reads,
    boost_target,
    boost_duty,
    direct,
    ethanol,
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::engine::EngineBuild;
    use crate::physics::engine::hardware::EngineHardware;

    /// Each cam profile has its own maps by load, and an ECU that switches its own fuel,
    /// λ and spark maps for each.
    #[test]
    fn switching_cams_have_maps_of_their_own() {
        let mut parts = crate::physics::engine::parts::Parts::stock();
        // The switching camshafts.
        parts.chosen[4] = 3;
        let hardware = parts.hardware();
        assert_eq!(hardware.cams.len(), 2);
        let build = EngineBuild::new(hardware.clone(), EcuModel::PROGRAMMABLE);
        let maps = &build.maps;
        let (rpm, load) = (7000.0, 0.9);
        let differs = |a: f32, b: f32| (a - b).abs() > 1e-3 * a.abs().max(1.0);
        assert!(differs(maps.mbt(0, rpm, load), maps.mbt(1, rpm, load)));
        assert!(differs(
            maps.exhaust_temperature(0, rpm, load),
            maps.exhaust_temperature(1, rpm, load)
        ));
        let ecu = &build.ecu;
        let point = [rpm, 100e3];
        assert!(differs(ecu.ve.get(&point), ecu.cams.ve.get(&point)));
        assert!(differs(ecu.spark.get(&point), ecu.cams.spark.get(&point)));
        // Without cam control the cams stay on the first profile: both the same.
        let stock = Ecu::calibrated(&hardware, maps, 95.0, EcuModel::STOCK);
        assert_eq!(stock.ve, stock.cams.ve);
        assert_eq!(stock.spark, stock.cams.spark);
    }

    #[test]
    fn tunes_survive_text() {
        let build = EngineBuild::default();
        let mut tuned = build.ecu.clone();
        tuned.rev_limit = 7234.5;
        tuned.spark.set_cell(&[10, 8], 31.25);
        tuned.ve.scale_at(&[3300.0, 71e3], 1.07);
        let text = tuned.to_text("test engine", "Stock");
        // Read into a different ECU (the turbo's, with longer maps): all of it comes over.
        let turbo = EngineBuild::new(EngineHardware::turbo(), EcuModel::STOCK);
        let mut read = turbo.ecu.clone();
        let origin = read.read_text(&text);
        assert_eq!(origin.engine.as_deref(), Some("test engine"));
        assert_eq!(origin.ecu.as_deref(), Some("Stock"));
        assert_eq!(read.to_text("test engine", "Stock"), text);
        assert_eq!(read.spark.cell(&[10, 8]), 31.25);
        assert_eq!(read.ve.values(), tuned.ve.values());
    }

    #[test]
    fn cam_control_switches_with_hysteresis_and_phases() {
        let mut ecu = EngineBuild::default().ecu;
        ecu.cams.switch_rpm = 5000.0;
        ecu.cams.switch_map = 60e3;
        ecu.cams.intake_phase = Table::bake(vec![vec![0.0], vec![0.0]], |_| 25.0);
        let mut state = EcuState::default();
        let mut step = |ecu: &Ecu, rpm, map| {
            let sensors = Sensors {
                rpm,
                map,
                map_sensor: Some(300e3),
                throttle: 1.0,
                air: 0.0,
                intake_temperature: 300.0,
                lambda: Some(1.0),
                wideband: false,
                knock: 0.0,
                knock_sensor: false,
                egt: None,
                gear: 1,
                solenoid: false,
                ethanol: None,
            };
            ecu.step(&mut state, &sensors, None, 0.01)
        };
        // The stock ECU leaves the cams alone.
        let stock = step(&ecu, 6000.0, 90e3);
        assert_eq!((stock.cam_profile, stock.intake_phase), (0, 0.0));
        ecu.model = EcuModel::PROGRAMMABLE;
        assert_eq!(step(&ecu, 4900.0, 90e3).cam_profile, 0);
        let high = step(&ecu, 5100.0, 90e3);
        assert_eq!((high.cam_profile, high.intake_phase), (1, 25.0));
        assert_eq!(step(&ecu, 4900.0, 90e3).cam_profile, 1);
        assert_eq!(step(&ecu, 4700.0, 90e3).cam_profile, 0);
        assert_eq!(step(&ecu, 6000.0, 40e3).cam_profile, 0);
    }

    #[test]
    fn cam_control_is_in_the_tune_only_with_a_programmable_ecu() {
        let mut ecu = EngineBuild::default().ecu;
        assert!(!ecu.to_text("e", "Stock").contains("intake_phase"));
        ecu.model = EcuModel::PROGRAMMABLE;
        ecu.cams.switch_rpm = 6123.0;
        ecu.cams.exhaust_phase.set_cell(&[12, 8], 17.0);
        let text = ecu.to_text("e", "Programmable");
        let mut read = EngineBuild::default().ecu;
        let origin = read.read_text(&text);
        assert_eq!(origin.ecu.as_deref(), Some("Programmable"));
        // It stays the ECU it is, but keeps what the tune says about the cams.
        assert_eq!(read.model, EcuModel::STOCK);
        assert_eq!(read.cams.switch_rpm, 6123.0);
        assert_eq!(read.cams.exhaust_phase.cell(&[12, 8]), 17.0);
    }

    /// The lists of what a tune holds are in the order of the tune's own.
    #[test]
    fn a_tunes_limits_are_its_maps_and_settings() {
        let ecu = EngineBuild::default().ecu;
        assert_eq!(
            ecu.tables().map(|(name, _)| name),
            TABLES.map(|(name, _)| name)
        );
        let named = SETTINGS.map(|(name, _)| name);
        assert_eq!(ecu.settings().map(|(name, _)| name), named);
    }

    #[test]
    fn broken_tunes_keep_what_they_cannot_replace() {
        let factory = EngineBuild::default().ecu;
        let mut ecu = factory.clone();
        let text = "rev_limit lots\nidle_rpm 900\ntable spark\naxis 0 1000\naxis 1 2\nvalues 1 2\n\
                    table lambda\naxis 0 500\nvalues 1 1\nvalues 1 1\n";
        assert_eq!(ecu.read_text(text), TuneOrigin::default());
        assert_eq!(ecu.rev_limit, factory.rev_limit);
        assert_eq!(ecu.idle_rpm, 900.0);
        // A spark map short of values and a λ map with the wrong axes stay as they were.
        assert_eq!(ecu.spark.values(), factory.spark.values());
        assert_eq!(ecu.lambda.values(), factory.lambda.values());
    }
}
