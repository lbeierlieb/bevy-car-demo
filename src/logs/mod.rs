//! Data logs of programmable ECUs: what the sensors read and the ECU drove, 20 times a
//! second, recorded by the server from its own copy of the car (`Recorder`), saved with a
//! note per account on the server (or for the session, a guest's), and looked through in
//! the viewer (`view`). The recorder only reads the car: nothing of it is in the physics
//! or a snapshot.
//!
//! A log is a list of channels (`Channel`, each with a unit and a fixed range) and samples
//! of all of them at the same moments, every value packed into two bytes (`Log::to_bytes`).
//! The injector pulse is the one the ECU commanded, the duty that over a cycle (over 100 %
//! the injectors fitted can't keep up, and the engine runs lean).

pub mod fetch;
pub mod graph;
pub mod view;

use crate::car::Car;
use crate::net::wire::{Blob, Reader, Wire, fields, tagged};
use crate::physics::engine::ecu::EcuModel;
use crate::physics::engine::hardware::duty;

use crate::physics::engine::AMBIENT_PRESSURE;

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
    /// Knock control: the spark pulled back, and whether the sensor heard knock.
    KnockRetard = 28,
    KnockHeard = 29,
    /// What the EGT probe reads, and how far the ECU's EGT protection has stepped in.
    Egt = 30,
    EgtProtection = 31,
    /// The turbo's speed as a share of its limit.
    TurboShare = 32,
    /// The rail's pressure over the manifold, and what the engine asks for of the most the pump
    /// gives at it.
    FuelPressure = 33,
    PumpShare = 34,
    /// The intake manifold's pressure as the ECU has it (its sensor's, which may stick or be
    /// taken for another).
    PressureRead = 35,
    /// Boost control: the boost it's after, and the solenoid's duty.
    BoostTarget = 36,
    BoostDuty = 37,
    /// Direct injection: the share of the fuel injected directly, its rail's pressure, what's asked
    /// of its pump as a share of the most it gives, and how much of the time there is its injectors
    /// are open.
    DirectShare = 38,
    RailPressure = 39,
    HighPumpShare = 40,
    WindowShare = 41,
    /// The share of ethanol in the fuel, as the flex fuel sensor reads it.
    Ethanol = 42,
}

/// The groups the channels are listed in.
pub const GROUPS: [&str; 4] = ["Engine", "Fuel", "Spark and cams", "The rest"];

impl Channel {
    pub const ALL: [Channel; 43] = [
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
        Channel::KnockRetard,
        Channel::KnockHeard,
        Channel::Egt,
        Channel::EgtProtection,
        Channel::TurboShare,
        Channel::FuelPressure,
        Channel::PumpShare,
        Channel::PressureRead,
        Channel::BoostTarget,
        Channel::BoostDuty,
        Channel::DirectShare,
        Channel::RailPressure,
        Channel::HighPumpShare,
        Channel::WindowShare,
        Channel::Ethanol,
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
            Channel::KnockRetard => "Knock retard",
            Channel::KnockHeard => "Knock heard",
            Channel::Egt => "Exhaust temperature",
            Channel::EgtProtection => "EGT protection",
            Channel::TurboShare => "Turbo speed of its limit",
            Channel::FuelPressure => "Fuel pressure",
            Channel::PumpShare => "Fuel pump of its limit",
            Channel::PressureRead => "Intake pressure read",
            Channel::BoostTarget => "Boost target",
            Channel::BoostDuty => "Boost solenoid duty",
            Channel::DirectShare => "Fuel injected directly",
            Channel::RailPressure => "High-pressure rail",
            Channel::HighPumpShare => "High-pressure pump of its limit",
            Channel::WindowShare => "Direct injectors of their time",
            Channel::Ethanol => "Ethanol in the fuel",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Channel::Rpm => "rpm",
            Channel::Throttle
            | Channel::InjectorDuty
            | Channel::Trim
            | Channel::IdleValve
            | Channel::EgtProtection
            | Channel::TurboShare
            | Channel::PumpShare
            | Channel::DirectShare
            | Channel::HighPumpShare
            | Channel::WindowShare
            | Channel::Ethanol
            | Channel::BoostDuty => "%",
            Channel::FuelPressure | Channel::RailPressure => "bar",
            Channel::IntakePressure | Channel::PressureRead => "kPa",
            Channel::Boost | Channel::BoostTarget => "kPa",
            Channel::IntakeTemperature | Channel::Coolant | Channel::Oil | Channel::Egt => "°C",
            Channel::InjectorPulse => "ms",
            Channel::TargetLambda | Channel::Wideband => "λ",
            Channel::Narrowband => "V",
            Channel::Spark
            | Channel::Knock
            | Channel::KnockRetard
            | Channel::IntakeCam
            | Channel::ExhaustCam => "°",
            Channel::TurboSpeed => "krpm",
            Channel::Speed
            | Channel::WheelFrontLeft
            | Channel::WheelFrontRight
            | Channel::WheelRearLeft
            | Channel::WheelRearRight => "km/h",
            Channel::CamProfile
            | Channel::RevLimiter
            | Channel::OverrunCut
            | Channel::KnockHeard
            | Channel::Gear => "",
        }
    }

    /// The group it's listed in (in `GROUPS`).
    pub fn group(self) -> usize {
        match self as u8 {
            0..=5 | 35 => 0,
            6..=11 | 30 | 31 | 33 | 34 | 38..=42 => 1,
            12..=16 | 28 | 29 => 2,
            _ => 3,
        }
    }

    /// Whether 100 % is a limit: over it something can't keep up.
    pub fn has_limit(self) -> bool {
        matches!(
            self,
            Channel::InjectorDuty
                | Channel::PumpShare
                | Channel::HighPumpShare
                | Channel::WindowShare
        )
    }

    /// Whether it only takes whole numbers (a gear, a cam profile, on or off).
    pub fn whole(self) -> bool {
        matches!(
            self,
            Channel::Gear
                | Channel::CamProfile
                | Channel::RevLimiter
                | Channel::OverrunCut
                | Channel::KnockHeard
        )
    }

    /// The values two bytes cover (anything beyond is kept at the end).
    pub fn range(self) -> (f32, f32) {
        match self {
            Channel::Rpm => (0.0, 13_000.0),
            Channel::Throttle
            | Channel::IdleValve
            | Channel::EgtProtection
            | Channel::DirectShare
            | Channel::Ethanol
            | Channel::BoostDuty => (0.0, 100.0),
            Channel::Egt => (0.0, 1600.0),
            Channel::TurboShare => (0.0, 150.0),
            Channel::FuelPressure => (0.0, 10.0),
            Channel::RailPressure => (0.0, 400.0),
            Channel::PumpShare | Channel::HighPumpShare | Channel::WindowShare => (0.0, 300.0),
            Channel::IntakePressure | Channel::PressureRead => (0.0, 500.0),
            Channel::IntakeTemperature | Channel::Coolant | Channel::Oil => (-50.0, 250.0),
            Channel::InjectorPulse => (0.0, 120.0),
            Channel::InjectorDuty => (0.0, 300.0),
            Channel::TargetLambda | Channel::Wideband => (0.0, 2.5),
            Channel::Narrowband => (0.0, 1.5),
            Channel::Trim => (-100.0, 100.0),
            Channel::Spark => (-40.0, 80.0),
            Channel::Knock | Channel::KnockRetard => (0.0, 40.0),
            Channel::CamProfile => (0.0, 3.0),
            Channel::IntakeCam | Channel::ExhaustCam => (-10.0, 90.0),
            Channel::RevLimiter | Channel::OverrunCut | Channel::KnockHeard => (0.0, 1.0),
            Channel::Boost | Channel::BoostTarget => (-110.0, 400.0),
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
            Channel::RevLimiter | Channel::OverrunCut | Channel::KnockHeard => {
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
            Channel::InjectorPulse
            | Channel::Trim
            | Channel::Spark
            | Channel::Knock
            | Channel::KnockRetard => {
                format!("{value:.1} {unit}")
            }
            Channel::Rpm => format!("{value:.0} {unit}"),
            _ => format!("{value:.0} {unit}"),
        }
    }
}

/// Whether an ECU of `model` can record a log: one made to (`EcuModel::logging`: no stock
/// ECU, no carburettor).
pub fn can_log(model: EcuModel) -> bool {
    model.logging && !model.carburettor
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
            Channel::KnockRetard | Channel::KnockHeard => model.knock && hardware.knock_sensor,
            Channel::Egt => hardware.egt_probe,
            Channel::EgtProtection => model.egt && hardware.egt_probe,
            Channel::TurboShare => hardware.turbo.is_some(),
            Channel::BoostTarget | Channel::BoostDuty => {
                model.boost && hardware.boost_solenoid && hardware.turbo.is_some()
            }
            Channel::FuelPressure | Channel::PumpShare => hardware.fuel_pump.is_some(),
            Channel::InjectorPulse | Channel::InjectorDuty => {
                hardware.injectors.is_some() || hardware.direct.is_none()
            }
            Channel::Ethanol => model.flex && hardware.flex_sensor,
            Channel::DirectShare => hardware.direct.is_some() && hardware.injectors.is_some(),
            Channel::RailPressure | Channel::HighPumpShare | Channel::WindowShare => {
                hardware.direct.is_some()
            }
            _ => true,
        })
        .collect()
}

/// What `car` reads on `channel` now. On a
/// dyno's `rollers` (their speed, m/s) the car stands still: its speed is theirs, as are
/// its driven wheels'.
pub fn read(car: &Car, channel: Channel, rollers: Option<f32>) -> f32 {
    let drivetrain = &car.drivetrain;
    let engine = &drivetrain.engine;
    let build = &car.setup.engine.build;
    let rpm = drivetrain.rpm;
    let actuators = &engine.actuators;
    let map = engine.intake_pressure;
    let directly = || engine.fed_directly(build, rpm);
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
        Channel::InjectorPulse => actuators.pulse * 1000.0,
        Channel::InjectorDuty => duty(actuators.pulse, rpm) * 100.0,
        Channel::TargetLambda => {
            let (_, lambda, _) = build.ecu.maps_on(actuators.cam_profile);
            lambda.get(&[rpm.abs(), engine.ecu_reads()])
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
        Channel::KnockRetard => actuators.retard,
        Channel::KnockHeard => f32::from(u8::from(actuators.heard)),
        Channel::Egt => engine.egt - 273.15,
        Channel::EgtProtection => actuators.protecting * 100.0,
        Channel::TurboShare => build
            .hardware
            .turbo
            .map_or(0.0, |turbo| engine.turbo_speed / turbo.max_speed() * 100.0),
        Channel::FuelPressure => engine.fed(build, rpm).map_or(0.0, |feed| feed.rail),
        Channel::PumpShare => engine
            .fed(build, rpm)
            .map_or(0.0, |feed| feed.of_limit() * 100.0),
        Channel::PressureRead => engine.ecu_reads() / 1000.0,
        Channel::BoostTarget => actuators.boost_target / 1000.0,
        Channel::BoostDuty => actuators.boost_duty * 100.0,
        Channel::DirectShare => actuators.direct * 100.0,
        Channel::Ethanol => actuators.ethanol * 100.0,
        Channel::RailPressure => directly().map_or(0.0, |feed| feed.rail),
        Channel::HighPumpShare => directly().map_or(0.0, |feed| feed.of_limit() * 100.0),
        Channel::WindowShare => directly().map_or(0.0, |feed| feed.of_window * 100.0),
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
    steps: u32,
}

impl Recorder {
    /// Starts recording `car` (taking the first sample now): none if its ECU can't log.
    pub fn start(car: &Car) -> Option<Self> {
        why_not(car).is_none().then_some(())?;
        let mut recorder = Self {
            log: Log::new(channels_of(car)),
            steps: 0,
        };
        recorder.sample(car, None);
        Some(recorder)
    }

    /// A sample (as `Log::push` takes one, read straight into the log).
    fn sample(&mut self, car: &Car, rollers: Option<f32>) {
        let Log { channels, values } = &mut self.log;
        let read = |&channel: &Channel| pack(channel, read(car, channel, rollers));
        values.extend(channels.iter().map(read));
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

fields!(LogInfo {
    id,
    created,
    car,
    engine,
    engine_print,
    ecu,
    tune,
    seconds,
    note as Note,
    dyno,
    size,
});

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

tagged!(LogAsk {
    0 => Start { tune },
    1 => Stop,
    2 => Save { note as Note },
    3 => Discard,
    4 => Delete { id },
    5 => Piece { id, index },
    6 => Upload { index, last, bytes: upload_piece, tune },
});

/// A piece of a log uploaded: at most `PIECE` bytes.
fn upload_piece(r: &mut Reader) -> Option<Blob> {
    let bytes: Blob = r.get()?;
    (bytes.0.len() <= PIECE).then_some(bytes)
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

fields!(LogStatus {
    recording,
    unsaved,
    saved,
    said
});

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
        assert_eq!(Channel::ALL.len(), Channel::Ethanol as usize + 1);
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
        let mut setup = crate::car::CarSetup::tunable("vireo.1-6");
        let parts = &mut setup.engine.parts;
        parts.ecu = (parts.catalogue.ecus.iter())
            .position(|ecu| ecu.id == "ecu.programmable-4")
            .unwrap();
        setup.engine.build = crate::physics::engine::EngineBuild::of_parts(parts);
        setup.engine.build.hardware.wideband = wideband;
        setup
    }

    /// Driving off flat out in first, up to second after two seconds: the input in step
    /// `step`.
    fn pull(step: usize) -> crate::car::DriverInput {
        crate::car::DriverInput {
            throttle: 1.0,
            ..Default::default()
        }
        .shifting(i8::from(step >= 240))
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
        let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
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

    /// With an EGT probe the log has the exhaust's temperature and the ECU's EGT
    /// protection; without one neither; a naturally aspirated engine no turbo share.
    #[test]
    fn an_egt_probe_is_logged() {
        let mut setup = programmable(true);
        assert!(!channels_of(&ready(setup.clone())).contains(&Channel::Egt));
        setup.engine.build.hardware.egt_probe = true;
        let mut car = ready(setup);
        let channels = channels_of(&car);
        assert!(channels.contains(&Channel::Egt) && channels.contains(&Channel::EgtProtection));
        assert!(!channels.contains(&Channel::TurboShare), "no turbo");
        let mut recorder = Recorder::start(&car).unwrap();
        drive(&mut car, 240, Some(&mut recorder));
        let egt = recorder.log.at(Channel::Egt, 1.9).unwrap();
        assert!(
            (egt - (car.drivetrain.engine.egt - 273.15)).abs() < 150.0,
            "{egt}"
        );
        assert!((300.0..1100.0).contains(&egt), "{egt} °C");
    }

    #[test]
    fn a_stock_ecu_cant_log() {
        let terrain = crate::terrain::Terrain::flat();
        let stock = Car::spawn_at(
            crate::car::CarSetup::named("vireo.1-6"),
            &terrain,
            0.0,
            0.0,
            0.0,
        );
        assert!(Recorder::start(&stock).is_none());
        assert_eq!(why_not(&stock), Some("A programmable ECU logs"));
        let programmable = Car::spawn_at(programmable(false), &terrain, 0.0, 0.0, 0.0);
        let recorder = Recorder::start(&programmable).unwrap();
        assert!(recorder.log.index(Channel::Narrowband).is_some());
        assert!(recorder.log.index(Channel::Wideband).is_none());
    }

    #[test]
    fn ten_minutes_stop_a_log() {
        let terrain = crate::terrain::Terrain::flat();
        let car = Car::spawn_at(programmable(false), &terrain, 0.0, 0.0, 0.0);
        let mut recorder = Recorder::start(&car).unwrap();
        // (Nine minutes and fifty-nine seconds and more already.)
        let sample: Vec<f32> = (recorder.log.channels.clone().into_iter())
            .map(|channel| read(&car, channel, None))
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
}
