//! Data logs of programmable ECUs: what the sensors read and the ECU drove, 20 times a
//! second, recorded by the server from its own copy of the car (`Recorder`), saved with a
//! note per account on the server (or for the session, a guest's), and looked through in
//! the viewer (`view`). The recorder only reads the car: nothing of it is in the physics
//! or a snapshot.
//!
//! A log is a list of channels (`Channel`, each with a unit and a fixed range) and samples
//! of all of them at the same moments, every value packed into two bytes (`Log::to_bytes`).
//! The ECU's fuel is a mass per cycle; for a pulse width and a duty each engine version
//! has an implied injector (`implied_injector`), sized so its factory engine flat out
//! runs it at `FACTORY_DUTY`.

pub mod fetch;
pub mod graph;
pub mod view;

use std::collections::HashMap;
use std::sync::Mutex;

use crate::car::Car;
use crate::net::wire::{Blob, Reader, Wire};
use crate::physics::engine::ecu::EcuModel;
use crate::physics::engine::parts::Parts;
use crate::physics::engine::{AMBIENT_PRESSURE, Engine, EngineBuild};

/// Samples a second, and the simulation steps between two.
pub const RATE: u32 = 20;
pub const STEPS_PER_SAMPLE: u32 = (crate::sim::CHASSIS_HZ as u32) / RATE;
/// The longest a log runs (s): it stops by itself there, keeping what it has.
pub const MOST_SECONDS: u32 = 600;
pub const MOST_SAMPLES: usize = (MOST_SECONDS * RATE) as usize;
/// The most logs a player keeps saved.
pub const MOST_LOGS: usize = 20;
/// The longest note on a log (characters).
pub const NOTE_LENGTH: usize = 200;
/// A log goes over the network in pieces of this many bytes (the last shorter).
pub const PIECE: usize = 64 * 1024;
/// The longest a packed log can be (bytes): every channel for `MOST_SECONDS`.
pub const MOST_BYTES: usize = HEADER + Channel::ALL.len() + 2 * Channel::ALL.len() * MOST_SAMPLES;
/// The duty the implied injectors run at with their factory engine flat out, and their
/// dead time (s).
pub const FACTORY_DUTY: f32 = 0.8;
pub const DEAD_TIME: f32 = 0.9e-3;

/// What a log records. The numbers are what a packed log stores: never change one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Channel {
    Rpm = 0,
    Throttle = 1,
    IntakePressure = 2,
    IntakeTemperature = 3,
    Coolant = 4,
    Oil = 5,
    InjectorPulse = 6,
    InjectorDuty = 7,
    TargetLambda = 8,
    /// A wideband sensor's λ, or a narrowband sensor's volts (one or the other).
    Wideband = 9,
    Narrowband = 10,
    Trim = 11,
    Spark = 12,
    Knock = 13,
    CamProfile = 14,
    IntakeCam = 15,
    ExhaustCam = 16,
    IdleValve = 17,
    RevLimiter = 18,
    OverrunCut = 19,
    Boost = 20,
    TurboSpeed = 21,
    Gear = 22,
    Speed = 23,
    WheelFrontLeft = 24,
    WheelFrontRight = 25,
    WheelRearLeft = 26,
    WheelRearRight = 27,
}

/// The groups the channels are listed in.
pub const GROUPS: [&str; 4] = ["Engine", "Fuel", "Spark and cams", "The rest"];

impl Channel {
    pub const ALL: [Channel; 28] = [
        Channel::Rpm,
        Channel::Throttle,
        Channel::IntakePressure,
        Channel::IntakeTemperature,
        Channel::Coolant,
        Channel::Oil,
        Channel::InjectorPulse,
        Channel::InjectorDuty,
        Channel::TargetLambda,
        Channel::Wideband,
        Channel::Narrowband,
        Channel::Trim,
        Channel::Spark,
        Channel::Knock,
        Channel::CamProfile,
        Channel::IntakeCam,
        Channel::ExhaustCam,
        Channel::IdleValve,
        Channel::RevLimiter,
        Channel::OverrunCut,
        Channel::Boost,
        Channel::TurboSpeed,
        Channel::Gear,
        Channel::Speed,
        Channel::WheelFrontLeft,
        Channel::WheelFrontRight,
        Channel::WheelRearLeft,
        Channel::WheelRearRight,
    ];

    pub fn from_u8(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n)).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Channel::Rpm => "Engine speed",
            Channel::Throttle => "Throttle",
            Channel::IntakePressure => "Intake pressure",
            Channel::IntakeTemperature => "Intake air",
            Channel::Coolant => "Coolant",
            Channel::Oil => "Oil",
            Channel::InjectorPulse => "Injector pulse",
            Channel::InjectorDuty => "Injector duty",
            Channel::TargetLambda => "Target λ",
            Channel::Wideband => "Lambda sensor",
            Channel::Narrowband => "Lambda sensor",
            Channel::Trim => "Fuel trim",
            Channel::Spark => "Spark advance",
            Channel::Knock => "Knock",
            Channel::CamProfile => "Cam profile",
            Channel::IntakeCam => "Intake cam",
            Channel::ExhaustCam => "Exhaust cam",
            Channel::IdleValve => "Idle valve",
            Channel::RevLimiter => "Rev limiter",
            Channel::OverrunCut => "Overrun cut",
            Channel::Boost => "Boost",
            Channel::TurboSpeed => "Turbo speed",
            Channel::Gear => "Gear",
            Channel::Speed => "Speed",
            Channel::WheelFrontLeft => "Wheel front left",
            Channel::WheelFrontRight => "Wheel front right",
            Channel::WheelRearLeft => "Wheel rear left",
            Channel::WheelRearRight => "Wheel rear right",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Channel::Rpm => "rpm",
            Channel::Throttle | Channel::InjectorDuty | Channel::Trim | Channel::IdleValve => "%",
            Channel::IntakePressure => "kPa",
            Channel::Boost => "kPa",
            Channel::IntakeTemperature | Channel::Coolant | Channel::Oil => "°C",
            Channel::InjectorPulse => "ms",
            Channel::TargetLambda | Channel::Wideband => "λ",
            Channel::Narrowband => "V",
            Channel::Spark | Channel::Knock | Channel::IntakeCam | Channel::ExhaustCam => "°",
            Channel::TurboSpeed => "krpm",
            Channel::Speed
            | Channel::WheelFrontLeft
            | Channel::WheelFrontRight
            | Channel::WheelRearLeft
            | Channel::WheelRearRight => "km/h",
            Channel::CamProfile | Channel::RevLimiter | Channel::OverrunCut | Channel::Gear => "",
        }
    }

    /// The group it's listed in (in `GROUPS`).
    pub fn group(self) -> usize {
        match self as u8 {
            0..=5 => 0,
            6..=11 => 1,
            12..=16 => 2,
            _ => 3,
        }
    }

    /// Whether it only takes whole numbers (a gear, a cam profile, on or off).
    pub fn whole(self) -> bool {
        matches!(
            self,
            Channel::Gear | Channel::CamProfile | Channel::RevLimiter | Channel::OverrunCut
        )
    }

    /// The values two bytes cover (anything beyond is kept at the end).
    pub fn range(self) -> (f32, f32) {
        match self {
            Channel::Rpm => (0.0, 13_000.0),
            Channel::Throttle | Channel::IdleValve => (0.0, 100.0),
            Channel::IntakePressure => (0.0, 500.0),
            Channel::IntakeTemperature | Channel::Coolant | Channel::Oil => (-50.0, 250.0),
            Channel::InjectorPulse => (0.0, 120.0),
            Channel::InjectorDuty => (0.0, 300.0),
            Channel::TargetLambda | Channel::Wideband => (0.0, 2.5),
            Channel::Narrowband => (0.0, 1.5),
            Channel::Trim => (-100.0, 100.0),
            Channel::Spark => (-40.0, 80.0),
            Channel::Knock => (0.0, 40.0),
            Channel::CamProfile => (0.0, 3.0),
            Channel::IntakeCam | Channel::ExhaustCam => (-10.0, 90.0),
            Channel::RevLimiter | Channel::OverrunCut => (0.0, 1.0),
            Channel::Boost => (-110.0, 400.0),
            Channel::TurboSpeed => (0.0, 400.0),
            Channel::Gear => (-2.0, 12.0),
            Channel::Speed
            | Channel::WheelFrontLeft
            | Channel::WheelFrontRight
            | Channel::WheelRearLeft
            | Channel::WheelRearRight => (-200.0, 600.0),
        }
    }

    /// How a value reads (with its unit).
    pub fn show(self, value: f32) -> String {
        let unit = self.unit();
        match self {
            Channel::RevLimiter | Channel::OverrunCut => {
                if value > 0.5 { "on" } else { "off" }.to_string()
            }
            Channel::CamProfile => format!("{:.0}", value),
            Channel::Gear => match value.round() as i32 {
                -1 => "R".to_string(),
                0 => "N".to_string(),
                gear => gear.to_string(),
            },
            Channel::TargetLambda | Channel::Wideband | Channel::Narrowband => {
                format!("{value:.3} {unit}")
            }
            Channel::InjectorPulse | Channel::Trim | Channel::Spark | Channel::Knock => {
                format!("{value:.1} {unit}")
            }
            Channel::Rpm => format!("{value:.0} {unit}"),
            _ => format!("{value:.0} {unit}"),
        }
    }
}

/// An injector for display: how much it flows held open (kg/s) and how long it takes to
/// open (s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Injector {
    pub flow: f32,
    pub dead: f32,
}

impl Injector {
    /// The pulse width for `fuel` per cycle (kg; none without fuel), s.
    pub fn pulse(&self, fuel: f32) -> f32 {
        if fuel > 0.0 {
            fuel / self.flow + self.dead
        } else {
            0.0
        }
    }

    /// The share of a cycle (two revolutions at `rpm`) it's open for `fuel`.
    pub fn duty(&self, fuel: f32, rpm: f32) -> f32 {
        if rpm.abs() < 1.0 {
            return 0.0;
        }
        self.pulse(fuel) / (120.0 / rpm.abs())
    }

    /// Its flow in cc a minute of petrol (0.74 kg/l), as injectors are sold.
    pub fn cc_per_minute(&self) -> f32 {
        self.flow / 0.74 * 1000.0 * 60.0
    }
}

/// The injectors implied for the engine version `parts` started as: sized so its factory
/// engine with its own ECU, flat out where it burns the most fuel, holds them open
/// `FACTORY_DUTY` of the time. Worked out with the engine run up through its revs flat out
/// (a turbo given longer to spool), once per version (kept by its hardware's fingerprint).
pub fn implied_injector(parts: &Parts) -> Injector {
    static KEPT: Mutex<Option<HashMap<u64, Injector>>> = Mutex::new(None);
    let factory = Parts::of_version(&parts.catalogue, parts.family, parts.version);
    let hardware = factory.hardware();
    let print = crate::physics::engine::maps::fingerprint(&hardware);
    if let Some(kept) = KEPT
        .lock()
        .ok()
        .and_then(|kept| kept.as_ref()?.get(&print).copied())
    {
        return kept;
    }
    let build = EngineBuild::of_parts(&factory);
    let injector = size_injector(&build);
    if let Ok(mut kept) = KEPT.lock() {
        kept.get_or_insert_default().insert(print, injector);
    }
    injector
}

/// The injector `build` flat out holds open `FACTORY_DUTY` of the time where it burns the
/// most fuel.
fn size_injector(build: &EngineBuild) -> Injector {
    let boosted = build.hardware.turbo.is_some() || build.hardware.supercharger.is_some();
    let steps = if boosted { 1440 } else { 720 };
    let (from, to) = (1500.0, (build.ecu.rev_limit - 100.0).max(2000.0));
    let mut engine = Engine::default();
    // The most fuel a second each cylinder burns, and the fuel per cycle and rpm then.
    let mut most = (0.0f32, 0.0f32, from);
    for step in 0..steps {
        let rpm = from + (to - from) * step as f32 / steps as f32;
        engine.step(build, 1.0, rpm, true, crate::sim::STEP);
        let fuel = engine.actuators.fuel;
        if fuel * rpm > most.0 {
            most = (fuel * rpm, fuel, rpm);
        }
    }
    let (_, fuel, rpm) = most;
    let open = (FACTORY_DUTY * 120.0 / rpm - DEAD_TIME).max(1e-4);
    Injector {
        flow: (fuel / open).max(1e-6),
        dead: DEAD_TIME,
    }
}

/// Whether an ECU of `model` can record a log: a programmable one (not locked: no stock
/// ECU, no carburettor).
pub fn can_log(model: EcuModel) -> bool {
    !model.locked && !model.carburettor
}

/// What a car can't log, if it can't: why, for the menus.
pub fn why_not(car: &Car) -> Option<&'static str> {
    (!can_log(car.setup.engine.build.ecu.model)).then_some("A programmable ECU logs")
}

/// The channels `car` has: those its engine doesn't have (no turbo, no phasers, no
/// second cam) left out.
pub fn channels_of(car: &Car) -> Vec<Channel> {
    let build = &car.setup.engine.build;
    let (hardware, model) = (&build.hardware, build.ecu.model);
    Channel::ALL
        .into_iter()
        .filter(|&channel| match channel {
            Channel::Wideband => hardware.wideband && model.wideband,
            Channel::Narrowband => !(hardware.wideband && model.wideband),
            Channel::CamProfile => model.switching && hardware.cams.len() > 1,
            Channel::IntakeCam => model.phasers && hardware.intake_phasing > 0.0,
            Channel::ExhaustCam => model.phasers && hardware.exhaust_phasing > 0.0,
            Channel::Boost => hardware.turbo.is_some() || hardware.supercharger.is_some(),
            Channel::TurboSpeed => hardware.turbo.is_some(),
            _ => true,
        })
        .collect()
}

/// What `car` reads on `channel` now (with `injector` for the pulse and duty). On a
/// dyno's `rollers` (their speed, m/s) the car stands still: its speed is theirs, as are
/// its driven wheels'.
pub fn read(car: &Car, channel: Channel, injector: &Injector, rollers: Option<f32>) -> f32 {
    let drivetrain = &car.drivetrain;
    let engine = &drivetrain.engine;
    let build = &car.setup.engine.build;
    let rpm = drivetrain.rpm;
    let actuators = &engine.actuators;
    let map = engine.intake_pressure;
    let shares = car.setup.engine.drive.shares();
    let wheel = |i: usize| {
        let corner = &car.corners[i];
        match rollers {
            Some(speed) if shares[i] > 0.0 => speed * 3.6,
            Some(_) => 0.0,
            None => corner.omega * car.setup.axle(corner.front).tire.radius * 3.6,
        }
    };
    match channel {
        Channel::Rpm => rpm,
        Channel::Throttle => engine.throttle * 100.0,
        Channel::IntakePressure => map / 1000.0,
        Channel::IntakeTemperature => engine.charge_temperature - 273.15,
        Channel::Coolant => engine.thermal.coolant - 273.15,
        Channel::Oil => engine.thermal.oil - 273.15,
        Channel::InjectorPulse => injector.pulse(actuators.fuel) * 1000.0,
        Channel::InjectorDuty => injector.duty(actuators.fuel, rpm) * 100.0,
        Channel::TargetLambda => {
            let (_, lambda, _) = build.ecu.maps_on(actuators.cam_profile);
            lambda.get(&[rpm.abs(), map])
        }
        Channel::Wideband | Channel::Narrowband => actuators.lambda_sensor,
        Channel::Trim => actuators.trim * 100.0,
        Channel::Spark => actuators.spark,
        Channel::Knock => engine.cycle(build, rpm).knock,
        Channel::CamProfile => actuators.cam_profile as f32 + 1.0,
        Channel::IntakeCam => actuators.intake_phase,
        Channel::ExhaustCam => actuators.exhaust_phase,
        Channel::IdleValve => actuators.idle_valve * 100.0,
        Channel::RevLimiter => f32::from(u8::from(engine.ecu_state().limiting(&build.ecu, rpm))),
        Channel::OverrunCut => f32::from(u8::from(engine.ecu_state().overrun())),
        Channel::Boost => (engine.boost_pressure - AMBIENT_PRESSURE) / 1000.0,
        Channel::TurboSpeed => engine.turbo_speed * 60.0 / std::f32::consts::TAU / 1000.0,
        Channel::Gear => f32::from(drivetrain.gear),
        Channel::Speed => rollers.unwrap_or_else(|| car.forward_speed()) * 3.6,
        Channel::WheelFrontLeft => wheel(0),
        Channel::WheelFrontRight => wheel(1),
        Channel::WheelRearLeft => wheel(2),
        Channel::WheelRearRight => wheel(3),
    }
}

/// A recorded log: its channels and their samples, every value in two bytes.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Log {
    pub channels: Vec<Channel>,
    /// Sample after sample, each a value per channel.
    values: Vec<u16>,
}

/// A packed log starts with this, then its version, the samples a second, how many
/// channels and which, and how many samples.
const MAGIC: &[u8; 4] = b"ECUL";
const VERSION: u8 = 1;
const HEADER: usize = 4 + 1 + 1 + 1 + 4;

fn pack(channel: Channel, value: f32) -> u16 {
    let (lo, hi) = channel.range();
    let share = if value.is_finite() {
        ((value - lo) / (hi - lo)).clamp(0.0, 1.0)
    } else if value > 0.0 {
        1.0
    } else {
        0.0
    };
    (share * f32::from(u16::MAX)).round() as u16
}

fn unpack(channel: Channel, raw: u16) -> f32 {
    let (lo, hi) = channel.range();
    let value = lo + (hi - lo) * f32::from(raw) / f32::from(u16::MAX);
    if channel.whole() {
        value.round()
    } else {
        value
    }
}

impl Log {
    pub fn new(channels: Vec<Channel>) -> Self {
        Self {
            channels,
            values: Vec::new(),
        }
    }

    /// How many samples it has.
    pub fn len(&self) -> usize {
        self.values
            .len()
            .checked_div(self.channels.len())
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How long it runs (s).
    pub fn seconds(&self) -> f32 {
        self.len() as f32 / RATE as f32
    }

    /// Adds a sample: a value for each channel, in order.
    pub fn push(&mut self, values: impl IntoIterator<Item = f32>) {
        let before = self.values.len();
        let channels = &self.channels;
        self.values
            .extend((channels.iter().zip(values)).map(|(&channel, value)| pack(channel, value)));
        debug_assert_eq!(self.values.len() - before, channels.len());
    }

    /// Where `channel` is in it, if it has it.
    pub fn index(&self, channel: Channel) -> Option<usize> {
        self.channels.iter().position(|&c| c == channel)
    }

    /// Sample `sample`'s value on the channel at `index`.
    pub fn value(&self, sample: usize, index: usize) -> f32 {
        let n = self.channels.len();
        unpack(self.channels[index], self.values[sample * n + index])
    }

    /// The value on `channel` at `time` (s), if it has the channel (the nearest sample).
    pub fn at(&self, channel: Channel, time: f32) -> Option<f32> {
        let index = self.index(channel)?;
        let last = self.len().checked_sub(1)?;
        let sample = ((time * RATE as f32).round().max(0.0) as usize).min(last);
        Some(self.value(sample, index))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + self.channels.len() + 2 * self.values.len());
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        out.push(RATE as u8);
        out.push(self.channels.len() as u8);
        out.extend(self.channels.iter().map(|&c| c as u8));
        out.extend_from_slice(&(self.len() as u32).to_le_bytes());
        for value in &self.values {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    /// A packed log (`to_bytes`), if it reads: every channel known and once, the samples
    /// all there and no more than `MOST_SAMPLES`.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(MAGIC)?;
        let (&[version, rate, count], rest) = rest.split_first_chunk::<3>()?;
        (version == VERSION && u32::from(rate) == RATE).then_some(())?;
        let count = usize::from(count);
        (count > 0).then_some(())?;
        let (ids, rest) = rest.split_at_checked(count)?;
        let channels: Vec<Channel> = ids
            .iter()
            .map(|&id| Channel::from_u8(id))
            .collect::<Option<_>>()?;
        let unique: std::collections::HashSet<_> = channels.iter().collect();
        (unique.len() == channels.len()).then_some(())?;
        let (samples, rest) = rest.split_first_chunk::<4>()?;
        let samples = u32::from_le_bytes(*samples) as usize;
        (samples <= MOST_SAMPLES && rest.len() == 2 * samples * count).then_some(())?;
        let values = (rest.as_chunks::<2>().0.iter())
            .map(|&pair| u16::from_le_bytes(pair))
            .collect();
        Some(Self { channels, values })
    }

    /// The range of the values on the channel at `index` between samples `from` and `to`.
    pub fn extent(&self, index: usize, from: usize, to: usize) -> (f32, f32) {
        let mut extent = (f32::INFINITY, f32::NEG_INFINITY);
        for sample in from..to.min(self.len()) {
            let value = self.value(sample, index);
            extent = (extent.0.min(value), extent.1.max(value));
        }
        extent
    }
}

/// Recording a log of a car: a sample every `STEPS_PER_SAMPLE` steps it's driven.
#[derive(Clone, Debug)]
pub struct Recorder {
    pub log: Log,
    injector: Injector,
    steps: u32,
}

impl Recorder {
    /// Starts recording `car` (taking the first sample now): none if its ECU can't log.
    pub fn start(car: &Car) -> Option<Self> {
        why_not(car).is_none().then_some(())?;
        let injector = implied_injector(&car.setup.engine.parts);
        let mut recorder = Self {
            log: Log::new(channels_of(car)),
            injector,
            steps: 0,
        };
        recorder.sample(car, None);
        Some(recorder)
    }

    fn sample(&mut self, car: &Car, rollers: Option<f32>) {
        let injector = self.injector;
        let channels = self.log.channels.clone();
        self.log.push(
            channels
                .into_iter()
                .map(|channel| read(car, channel, &injector, rollers)),
        );
    }

    /// The car was driven a step: a sample when one's due. False once the log is full
    /// (`MOST_SECONDS`): it stops there.
    pub fn step(&mut self, car: &Car) -> bool {
        self.step_on(car, None)
    }

    /// The same, on a dyno's rollers turning at `rollers` (m/s; see `read`).
    pub fn step_on(&mut self, car: &Car, rollers: Option<f32>) -> bool {
        if self.full() {
            return false;
        }
        self.steps += 1;
        if self.steps.is_multiple_of(STEPS_PER_SAMPLE) {
            self.sample(car, rollers);
        }
        !self.full()
    }

    pub fn full(&self) -> bool {
        self.log.len() >= MOST_SAMPLES
    }

    pub fn injector(&self) -> Injector {
        self.injector
    }
}

/// What a log is, besides its samples: when it was made (ms since 1970), the car, its
/// engine (and its hardware's fingerprint, to tell whether it's the one fitted), the ECU,
/// the tune loaded (if one was), how long it runs, its note, whether it's of a dyno run,
/// and its number among the player's saved logs (0 for the one not saved yet).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LogInfo {
    pub id: i64,
    pub created: i64,
    pub car: String,
    pub engine: String,
    pub engine_print: u64,
    pub ecu: String,
    pub tune: Option<String>,
    pub seconds: f32,
    pub note: String,
    pub dyno: bool,
    /// Its packed size (bytes).
    pub size: u32,
}

impl LogInfo {
    /// What's saved of it besides the note: a line per field.
    pub fn meta(&self) -> String {
        let mut text = format!(
            "car {}\nengine {}\nprint {:016x}\necu {}\nseconds {}\ndyno {}\nsize {}\n",
            self.car,
            self.engine,
            self.engine_print,
            self.ecu,
            self.seconds,
            u8::from(self.dyno),
            self.size
        );
        if let Some(tune) = &self.tune {
            text += &format!("tune {tune}\n");
        }
        text
    }

    /// A log's info from what was saved (`meta`), anything missing left as nothing.
    pub fn from_meta(id: i64, created: i64, meta: &str, note: &str) -> Self {
        let mut info = Self {
            id,
            created,
            note: clean_note(note),
            ..Self::default()
        };
        for line in meta.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "car" => info.car = value.to_string(),
                "engine" => info.engine = value.to_string(),
                "print" => info.engine_print = u64::from_str_radix(value, 16).unwrap_or(0),
                "ecu" => info.ecu = value.to_string(),
                "seconds" => info.seconds = value.parse().unwrap_or(0.0),
                "dyno" => info.dyno = value == "1",
                "size" => info.size = value.parse().unwrap_or(0),
                "tune" => info.tune = Some(value.to_string()),
                _ => {}
            }
        }
        info
    }
}

/// A note as kept: one line, trimmed, at most `NOTE_LENGTH` characters.
pub fn clean_note(note: &str) -> String {
    let line: String = (note.chars())
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(NOTE_LENGTH)
        .collect();
    line.trim().to_string()
}

/// A note on the wire: up to `NOTE_LENGTH` characters (more bytes than a `String` takes).
struct Note(String);

impl Wire for Note {
    fn put(&self, out: &mut Vec<u8>) {
        Blob(clean_note(&self.0).into_bytes()).put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let Blob(bytes) = r.get()?;
        (bytes.len() <= 4 * NOTE_LENGTH).then_some(())?;
        let note = String::from_utf8(bytes).ok()?;
        (note.chars().count() <= NOTE_LENGTH).then_some(Self(note))
    }
}

impl Wire for LogInfo {
    fn put(&self, out: &mut Vec<u8>) {
        self.id.put(out);
        self.created.put(out);
        self.car.put(out);
        self.engine.put(out);
        self.engine_print.put(out);
        self.ecu.put(out);
        self.tune.put(out);
        self.seconds.put(out);
        Note(self.note.clone()).put(out);
        self.dyno.put(out);
        self.size.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            id: r.get()?,
            created: r.get()?,
            car: r.get()?,
            engine: r.get()?,
            engine_print: r.get()?,
            ecu: r.get()?,
            tune: r.get()?,
            seconds: r.get()?,
            note: r.get::<Note>()?.0,
            dyno: r.get()?,
            size: r.get()?,
        })
    }
}

/// What a player asks of their logs (`ToServer::Log`).
#[derive(Clone, Debug, PartialEq)]
pub enum LogAsk {
    /// Start recording our car (with the tune loaded, if one was, for the log's info).
    Start {
        tune: Option<String>,
    },
    Stop,
    /// The log not saved yet saved, with a note.
    Save {
        note: String,
    },
    /// The log not saved yet thrown away.
    Discard,
    /// A saved log deleted.
    Delete {
        id: i64,
    },
    /// Piece `index` of a saved log (answered with `ToClient::LogPiece`).
    Piece {
        id: i64,
        index: u32,
    },
    /// Piece `index` of a log the game recorded itself (a dyno run's, the copy on the
    /// rollers being the game's), in order; with the last it's the log not saved yet.
    Upload {
        index: u32,
        last: bool,
        bytes: Blob,
        tune: Option<String>,
    },
}

impl Wire for LogAsk {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            LogAsk::Start { tune } => {
                0u8.put(out);
                tune.put(out);
            }
            LogAsk::Stop => 1u8.put(out),
            LogAsk::Save { note } => {
                2u8.put(out);
                Note(note.clone()).put(out);
            }
            LogAsk::Discard => 3u8.put(out),
            LogAsk::Delete { id } => {
                4u8.put(out);
                id.put(out);
            }
            LogAsk::Piece { id, index } => {
                5u8.put(out);
                id.put(out);
                index.put(out);
            }
            LogAsk::Upload {
                index,
                last,
                bytes,
                tune,
            } => {
                6u8.put(out);
                index.put(out);
                last.put(out);
                bytes.put(out);
                tune.put(out);
            }
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(match r.get::<u8>()? {
            0 => LogAsk::Start { tune: r.get()? },
            1 => LogAsk::Stop,
            2 => LogAsk::Save {
                note: r.get::<Note>()?.0,
            },
            3 => LogAsk::Discard,
            4 => LogAsk::Delete { id: r.get()? },
            5 => LogAsk::Piece {
                id: r.get()?,
                index: r.get()?,
            },
            6 => {
                let (index, last, bytes): (u32, bool, Blob) = (r.get()?, r.get()?, r.get()?);
                (bytes.0.len() <= PIECE).then_some(())?;
                LogAsk::Upload {
                    index,
                    last,
                    bytes,
                    tune: r.get()?,
                }
            }
            _ => return None,
        })
    }
}

/// Where a player's logs are (`ToClient::Logging`, after each change): recording (for how
/// long so far, s), the log not saved yet, the saved ones (the oldest first), and what the
/// server said about the last thing asked, if anything.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LogStatus {
    pub recording: Option<f32>,
    pub unsaved: Option<LogInfo>,
    pub saved: Vec<LogInfo>,
    pub said: Option<String>,
}

impl Wire for LogStatus {
    fn put(&self, out: &mut Vec<u8>) {
        self.recording.put(out);
        self.unsaved.put(out);
        self.saved.put(out);
        self.said.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            recording: r.get()?,
            unsaved: r.get()?,
            saved: r.get()?,
            said: r.get()?,
        })
    }
}

/// What's asked of the database about an account's ECU logs.
pub enum LogJob {
    /// Saved (answered with the list after).
    Save { info: LogInfo, data: Vec<u8> },
    /// Deleted (answered with the list after).
    Delete(i64),
    /// Its samples, to send.
    Load(i64),
}

/// What the database says about an account's ECU logs.
#[derive(Clone, Debug, PartialEq)]
pub enum LogReply {
    /// Every saved log, after a save or a delete.
    List(Result<Vec<LogInfo>, String>),
    /// A log's samples (none: there's no such log, or it couldn't be read).
    Data { id: i64, data: Option<Vec<u8>> },
}

/// Piece `index` of packed `bytes` (empty past the end).
pub fn piece(bytes: &[u8], index: u32) -> &[u8] {
    let from = (index as usize).saturating_mul(PIECE).min(bytes.len());
    &bytes[from..(from + PIECE).min(bytes.len())]
}

/// How many pieces `size` bytes go in.
pub fn pieces(size: u32) -> u32 {
    size.div_ceil(PIECE as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::wire::{decode, encode};

    #[test]
    fn values_pack_into_two_bytes_and_back() {
        for channel in Channel::ALL {
            let (lo, hi) = channel.range();
            let step = (hi - lo) / f32::from(u16::MAX);
            for share in [0.0, 0.123, 0.5, 0.987, 1.0] {
                let mut value = lo + (hi - lo) * share;
                if channel.whole() {
                    value = value.round();
                }
                let back = unpack(channel, pack(channel, value));
                assert!((back - value).abs() <= step, "{channel:?} {value} {back}");
            }
            assert_eq!(unpack(channel, pack(channel, hi + 100.0)), hi);
            assert_eq!(unpack(channel, pack(channel, f32::INFINITY)), hi);
            assert_eq!(unpack(channel, pack(channel, f32::NAN)), lo);
        }
        assert_eq!(Channel::ALL.len(), Channel::WheelRearRight as usize + 1);
        for (i, channel) in Channel::ALL.into_iter().enumerate() {
            assert_eq!(channel as usize, i);
        }
    }

    #[test]
    fn a_log_reads_back() {
        let mut log = Log::new(vec![Channel::Rpm, Channel::Gear, Channel::Wideband]);
        for i in 0..100 {
            log.push([1000.0 + 50.0 * i as f32, 2.0, 0.9]);
        }
        let bytes = log.to_bytes();
        assert_eq!(bytes.len(), HEADER + 3 + 2 * 3 * 100);
        let back = Log::from_bytes(&bytes).unwrap();
        assert_eq!(back, log);
        assert_eq!(back.seconds(), 5.0);
        assert!((back.at(Channel::Rpm, 1.0).unwrap() - 2000.0).abs() < 0.5);
        assert_eq!(back.at(Channel::Boost, 1.0), None);
        // Cut short, a channel twice or unknown, too long: not a log.
        assert!(Log::from_bytes(&bytes[..bytes.len() - 1]).is_none());
        let mut twice = bytes.clone();
        twice[8] = Channel::Rpm as u8;
        assert!(Log::from_bytes(&twice).is_none());
        let mut unknown = bytes.clone();
        unknown[8] = 200;
        assert!(Log::from_bytes(&unknown).is_none());
        assert!(Log::from_bytes(b"ECUL").is_none());
    }

    #[test]
    fn infos_and_asks_read_back() {
        let info = LogInfo {
            id: 7,
            created: 1_790_000_000_000,
            car: "Vireo".into(),
            engine: "B16R".into(),
            engine_print: 0x1234_5678_9abc_def0,
            ecu: "Programmable ECU".into(),
            tune: Some("Track".into()),
            seconds: 83.25,
            note: "ä".repeat(NOTE_LENGTH),
            dyno: true,
            size: 1234,
        };
        assert_eq!(decode::<LogInfo>(&encode(&info)), Some(info.clone()));
        let back = LogInfo::from_meta(7, info.created, &info.meta(), &info.note);
        assert_eq!(back, info);
        for ask in [
            LogAsk::Start { tune: None },
            LogAsk::Stop,
            LogAsk::Save {
                note: "ö".repeat(NOTE_LENGTH),
            },
            LogAsk::Discard,
            LogAsk::Delete { id: -3 },
            LogAsk::Piece { id: 9, index: 2 },
            LogAsk::Upload {
                index: 1,
                last: true,
                bytes: Blob(vec![7; PIECE]),
                tune: Some("Road".into()),
            },
        ] {
            assert_eq!(decode::<LogAsk>(&encode(&ask)), Some(ask));
        }
        // A piece too big, a note too long: not read.
        let big = LogAsk::Upload {
            index: 0,
            last: true,
            bytes: Blob(vec![0; PIECE + 1]),
            tune: None,
        };
        assert_eq!(decode::<LogAsk>(&encode(&big)), None);
        let mut long = vec![2u8];
        Blob("x".repeat(NOTE_LENGTH + 1).into_bytes()).put(&mut long);
        assert_eq!(decode::<LogAsk>(&long), None);
        let status = LogStatus {
            recording: Some(12.5),
            unsaved: Some(info.clone()),
            saved: vec![info; MOST_LOGS],
            said: Some("Saved".into()),
        };
        assert_eq!(decode::<LogStatus>(&encode(&status)), Some(status));
        assert_eq!(clean_note(&"x".repeat(300)).len(), NOTE_LENGTH);
        assert_eq!(clean_note(" a\nb "), "a b");
    }

    /// The hot hatch with a programmable ECU (and a wideband sensor, if `wideband`).
    pub(crate) fn programmable(wideband: bool) -> crate::car::CarSetup {
        let mut setup = crate::car::CarSetup::factory(0, 0);
        let parts = &mut setup.engine.parts;
        parts.ecu = (parts.catalogue.ecus.iter())
            .position(|ecu| ecu.id == "ecu.programmable-4")
            .unwrap();
        setup.engine.build = EngineBuild::of_parts(parts);
        setup.engine.build.hardware.wideband = wideband;
        setup
    }

    /// Driving off flat out in first, up to second after two seconds: the input in step
    /// `step`.
    fn pull(step: usize) -> crate::car::DriverInput {
        crate::car::DriverInput {
            throttle: 1.0,
            shift: i8::from(step == 240),
            ..Default::default()
        }
    }

    /// `car` driven `steps` steps of `pull` on flat ground, recorded if `recorder`.
    fn drive(car: &mut Car, steps: usize, mut recorder: Option<&mut Recorder>) {
        let terrain = crate::terrain::Terrain::flat();
        for step in 0..steps {
            car.drive(&pull(step), crate::sim::STEP);
            crate::sim::step_car(car, &terrain, crate::sim::STEP);
            if let Some(recorder) = recorder.as_deref_mut() {
                recorder.step(car);
            }
        }
    }

    /// A car of `setup` at rest on flat ground, in first (shifted by hand), the parking
    /// brake off.
    fn ready(setup: crate::car::CarSetup) -> Car {
        let terrain = crate::terrain::Terrain::flat();
        let mut car = Car::spawn_at(0, setup, &terrain, 0.0, 0.0, 0.0);
        let engine = car.setup.engine.clone();
        car.drivetrain.automatic = false;
        car.drivetrain.shift_to(&engine, 1);
        car.parking_brake = false;
        car
    }

    #[test]
    fn a_log_of_a_pull_reads_what_the_car_did() {
        let mut car = ready(programmable(true));
        let mut recorder = Recorder::start(&car).unwrap();
        let log = |r: &Recorder| r.log.clone();
        let mut seen = Vec::new();
        let terrain = crate::terrain::Terrain::flat();
        for step in 0..480 {
            car.drive(&pull(step), crate::sim::STEP);
            crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
            recorder.step(&car);
            if (step + 1) % STEPS_PER_SAMPLE as usize == 0 {
                seen.push((
                    car.drivetrain.rpm,
                    car.drivetrain.gear,
                    car.drivetrain.engine.actuators.lambda_sensor,
                ));
            }
        }
        let log = log(&recorder);
        assert_eq!(log.len(), 1 + 480 / STEPS_PER_SAMPLE as usize);
        assert_eq!(log.seconds(), 4.05);
        let (rpm, gear, lambda) = (
            log.index(Channel::Rpm).unwrap(),
            log.index(Channel::Gear).unwrap(),
            log.index(Channel::Wideband).unwrap(),
        );
        assert!(log.index(Channel::Narrowband).is_none());
        assert!(log.index(Channel::TurboSpeed).is_none(), "no turbo");
        for (i, &(want_rpm, want_gear, want_lambda)) in seen.iter().enumerate() {
            let sample = i + 1;
            assert!((log.value(sample, rpm) - want_rpm).abs() < 0.3, "{sample}");
            assert_eq!(log.value(sample, gear), f32::from(want_gear), "{sample}");
            assert!(
                (log.value(sample, lambda) - want_lambda).abs() < 1e-4,
                "{sample}"
            );
        }
        // First, then second; the revs up and the mixture rich flat out.
        assert_eq!(log.at(Channel::Gear, 1.0), Some(1.0));
        assert_eq!(log.at(Channel::Gear, 3.9), Some(2.0));
        assert!(
            log.at(Channel::Rpm, 1.9).unwrap() > 4000.0,
            "{:?}",
            log.at(Channel::Rpm, 1.9)
        );
        assert!(log.at(Channel::Throttle, 1.0).unwrap() > 99.0);
        assert!(log.at(Channel::Wideband, 1.5).unwrap() < 0.95);
        assert!(log.at(Channel::TargetLambda, 1.5).unwrap() < 0.95);
        let duty = log.at(Channel::InjectorDuty, 1.9).unwrap();
        assert!((30.0..100.0).contains(&duty), "duty {duty} %");
        let speed = log.at(Channel::Speed, 3.9).unwrap();
        let wheel = log.at(Channel::WheelFrontLeft, 3.9).unwrap();
        assert!(
            speed > 40.0 && (wheel - speed).abs() < 0.2 * speed,
            "{speed} {wheel}"
        );
    }

    #[test]
    fn a_stock_ecu_cant_log() {
        let terrain = crate::terrain::Terrain::flat();
        let stock = Car::spawn_at(
            0,
            crate::car::CarSetup::factory(0, 0),
            &terrain,
            0.0,
            0.0,
            0.0,
        );
        assert!(Recorder::start(&stock).is_none());
        assert_eq!(why_not(&stock), Some("A programmable ECU logs"));
        let programmable = Car::spawn_at(0, programmable(false), &terrain, 0.0, 0.0, 0.0);
        let recorder = Recorder::start(&programmable).unwrap();
        assert!(recorder.log.index(Channel::Narrowband).is_some());
        assert!(recorder.log.index(Channel::Wideband).is_none());
    }

    #[test]
    fn ten_minutes_stop_a_log() {
        let terrain = crate::terrain::Terrain::flat();
        let car = Car::spawn_at(0, programmable(false), &terrain, 0.0, 0.0, 0.0);
        let mut recorder = Recorder::start(&car).unwrap();
        // (Nine minutes and fifty-nine seconds and more already.)
        let sample: Vec<f32> = (recorder.log.channels.clone().into_iter())
            .map(|channel| read(&car, channel, &recorder.injector(), None))
            .collect();
        while recorder.log.len() < MOST_SAMPLES - 2 {
            recorder.log.push(sample.iter().copied());
        }
        let mut steps = 0;
        while recorder.step(&car) {
            steps += 1;
            assert!(steps < 100);
        }
        assert_eq!(steps, 2 * STEPS_PER_SAMPLE as usize - 1);
        assert_eq!(recorder.log.len(), MOST_SAMPLES);
        assert_eq!(recorder.log.seconds(), MOST_SECONDS as f32);
        // Full, it takes no more.
        assert!(!recorder.step(&car));
        assert_eq!(recorder.log.len(), MOST_SAMPLES);
        let bytes = recorder.log.to_bytes();
        assert!(bytes.len() <= MOST_BYTES);
        assert_eq!(Log::from_bytes(&bytes).as_ref(), Some(&recorder.log));
    }

    #[test]
    fn recording_doesnt_change_a_replay() {
        let mut recorded = ready(programmable(true));
        let mut replay = ready(programmable(true));
        let mut recorder = Recorder::start(&recorded).unwrap();
        drive(&mut recorded, 600, Some(&mut recorder));
        drive(&mut replay, 600, None);
        assert!(recorder.log.len() > 90);
        assert_eq!(
            crate::snapshot::save(&recorded),
            crate::snapshot::save(&replay)
        );
    }

    /// The injectors the factory engines imply, and what they read flat out.
    /// `cargo test --profile release-dev implied_injectors -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn implied_injectors() {
        let catalogue = crate::catalogue::builtin();
        for (f, family) in catalogue.families.iter().enumerate() {
            for (v, version) in family.versions.iter().enumerate() {
                let parts = Parts::of_version(&catalogue, f, v);
                let started = std::time::Instant::now();
                let injector = implied_injector(&parts);
                let took = started.elapsed().as_secs_f64() * 1000.0;
                let duty = most_duty(&EngineBuild::of_parts(&parts), &injector);
                println!(
                    "{}: {:.0} cc/min ({:.2} g/s), flat out {:.0} % at most, in {took:.0} ms",
                    version.code,
                    injector.cc_per_minute(),
                    injector.flow * 1000.0,
                    duty * 100.0,
                );
            }
        }
        // The 1.6 turbocharged, on a programmable ECU's factory tune, with the 1.6's.
        let mut parts = Parts::turbo();
        parts.ecu = (parts.catalogue.ecus.iter())
            .position(|ecu| ecu.id == "ecu.programmable-4")
            .unwrap();
        let injector = implied_injector(&parts);
        let duty = most_duty(&EngineBuild::of_parts(&parts), &injector);
        println!("B16 turbo: flat out {:.0} % at most", duty * 100.0);
    }

    /// The most duty `build` flat out reads with `injector`, run up through its revs.
    fn most_duty(build: &EngineBuild, injector: &Injector) -> f32 {
        let (from, to) = (1500.0, build.ecu.rev_limit - 100.0);
        let mut engine = Engine::default();
        let mut most = 0.0f32;
        for step in 0..1440 {
            let rpm = from + (to - from) * step as f32 / 1440.0;
            engine.step(build, 1.0, rpm, true, crate::sim::STEP);
            most = most.max(injector.duty(engine.actuators.fuel, rpm));
        }
        most
    }
}
