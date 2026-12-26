//! Parts to build an engine from, as a garage stocks them: a slot per kind of part, each
//! with a few to choose from, fitted onto a factory version of an engine family. A part is
//! data, a list of `Effect`s on the engine's hardware, so a catalogue can describe parts
//! the game's code has never heard of, as long as they do what effects can. The
//! catalogue's parts state their own figures (`Change::To`, a turbo's whole `Turbo`),
//! whatever engine they go onto; an effect may also change what's there (a regrind of the
//! cams, more compression), which is then what the factory builds the engine with. Some
//! slots change the cylinder side, so fitting their parts means baking the maps again; the
//! rest act live.

use super::carburettor::Carburettor;
use super::direct::HighPressurePump;
use super::families::{Family, Version, relative_size, usual_throttle};
use super::hardware::{
    CamProfile, Diverter, EngineHardware, Injectors, Intercooler, Manifold, Turbo,
};
use super::ports::Finish;
use crate::catalogue::{Catalogue, Shared};
use crate::physics::cooling::{Cooler, InCar, Radiator};
use crate::physics::exhaust::Line;
use crate::physics::fuel::Pump;
use crate::physics::intake::Breath;

/// A kind of part, and the parts there are of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// What it's known by, whatever it's called and wherever it stands (`intake-manifold`).
    pub role: String,
    pub name: String,
    pub about: String,
    pub parts: Vec<Part>,
    /// The part (in `parts`) standing for none, in a slot that may do without one.
    pub none: Option<usize>,
    /// What the slot's part comes to on an engine, e.g. "92 mm, 2.1 l" for a crank.
    pub readout: Readout,
    /// What its parts need to do anything (an intercooler a compressor).
    pub needs: Needs,
    /// Its parts go on the exhaust manifold's turbo mounts, one on each (turbos), not into
    /// a slot of the engine's.
    pub mounted: bool,
}

/// What a slot's parts need on the engine to do anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    /// A turbo (a diverter valve).
    Turbo,
    /// A turbo or a supercharger (an intercooler).
    Compressor,
}

impl Needs {
    pub const ALL: [Needs; 3] = [Needs::Nothing, Needs::Turbo, Needs::Compressor];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// Its definition's (`PartDef::id`).
    pub id: String,
    pub name: String,
    pub effects: Vec<Effect>,
}

impl Part {
    /// What it sets `field` to, if it does.
    pub fn sets(&self, field: Field) -> Option<f32> {
        self.effects.iter().find_map(|effect| match effect {
            Effect::Change {
                field: of,
                change: Change::To(value),
                ..
            } if *of == field => Some(*value),
            _ => None,
        })
    }
}

/// What a part does to an engine's hardware.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// Changes a number, then rounds it to a whole number of `step`s (a power of ten;
    /// none for 0). A number that's missing (no turbo, no catalyst) stays missing.
    Change {
        field: Field,
        change: Change,
        step: f32,
    },
    /// Takes the catalyst or the silencer out.
    Remove(Field),
    /// Camshafts of these profiles: one, or two to switch between.
    Cams {
        mild: CamProfile,
        wild: Option<CamProfile>,
    },
    /// Regrinds every cam profile.
    Regrind(Regrind),
    /// Cams that switch between two profiles: a single profile becomes `mild` and `wild`
    /// made from it; on an engine switching already, the wild profile becomes `wilder`.
    Switching {
        mild: Regrind,
        wild: Regrind,
        wilder: Regrind,
    },
    /// A turbo, one on each of the exhaust manifold's branches, with a diverter valve and
    /// the piping (more volume ahead of the throttle); no intercooler (`Intercooler`). Its
    /// wastegate opens at the engine's boost (`Parts::boost`).
    Turbo(Turbo),
    /// A supercharger kit (see `SuperchargerKit`).
    Supercharger(SuperchargerKit),
    /// This intercooler, the same on any engine; nothing without a turbo or a
    /// supercharger (which come without one).
    Intercooler(Intercooler),
    /// An intercooler of this size, in its usual air: in a car it does what the air that gets to it
    /// there makes of it (`Parts::cooling`).
    Cooler(Cooler),
    /// A radiator: a car's (`Parts::cooling`); on a test bench the engine has its block's cooling.
    Radiator(Radiator),
    /// A wideband lambda sensor in place of the narrowband one.
    Wideband,
    /// A blow-off valve venting to the open air in place of each turbo's recirculating
    /// diverter valve (nothing without a turbo).
    Vented,
    /// A set of fuel injectors.
    Injectors(Injectors),
    /// A knock sensor on the block.
    KnockSensor,
    /// An EGT probe at the turbine's inlet (or the headers' collector).
    EgtProbe,
    /// An intake pressure sensor that reads up to this (Pa, absolute).
    MapSensor(f32),
    /// A boost control solenoid.
    BoostSolenoid,
    /// A flex fuel sensor.
    FlexSensor,
    /// A set of injectors into the cylinders, their flow at `direct::RATED_AT`, and the pump the
    /// camshaft drives for them: nothing on a head without bores for them.
    DirectInjectors(Injectors),
    HighPressurePump(HighPressurePump),
    /// Work on the head's ports and valves (see `Porting`).
    Porting(Porting),
}

/// Porting both of a head's ports: `throat` added to their throats' share of the valve,
/// their areas and short sides' radii times `area` and `short_turn`, the walls left
/// `finish`, and the valves `valves` times as big across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Porting {
    pub throat: f32,
    pub area: f32,
    pub short_turn: f32,
    pub valves: f32,
    pub finish: Finish,
}

impl Porting {
    fn apply(&self, h: &mut EngineHardware) {
        for port in [&mut h.ports.intake, &mut h.ports.exhaust] {
            port.throat = round_to(port.throat + self.throat, 1e-3).min(0.98);
            port.area = round_to(port.area * self.area, 1e-3);
            port.short_turn = round_to(port.short_turn * self.short_turn, 1e-3);
            port.finish = self.finish;
        }
        let layout = &mut h.valvetrain;
        layout.intake_diameter = round_to(layout.intake_diameter * self.valves, 1e-4);
        layout.exhaust_diameter = round_to(layout.exhaust_diameter * self.valves, 1e-4);
    }
}

/// A number in the hardware a part can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    CompressionRatio,
    Stroke,
    RodStrength,
    RodMass,
    PistonMass,
    PistonToughness,
    HeadGasket,
    IntakePhasing,
    ExhaustPhasing,
    SeatForce,
    SpringRate,
    ValveMass,
    ThrottleDiameter,
    RunnerLength,
    HeaderLength,
    IntercoolerEffectiveness,
    IntercoolerArea,
    Inertia,
    /// The turbos' diverter valve (`Effect::Remove` takes it off: no valve).
    DiverterArea,
    PistonSpeed,
    RodLength,
    IdleValveArea,
    PlenumVolume,
}

impl Field {
    pub const ALL: [Field; 23] = [
        Field::CompressionRatio,
        Field::Stroke,
        Field::RodStrength,
        Field::RodMass,
        Field::PistonMass,
        Field::PistonToughness,
        Field::HeadGasket,
        Field::IntakePhasing,
        Field::ExhaustPhasing,
        Field::SeatForce,
        Field::SpringRate,
        Field::ValveMass,
        Field::ThrottleDiameter,
        Field::RunnerLength,
        Field::HeaderLength,
        Field::IntercoolerEffectiveness,
        Field::IntercoolerArea,
        Field::Inertia,
        Field::DiverterArea,
        Field::PistonSpeed,
        Field::RodLength,
        Field::IdleValveArea,
        Field::PlenumVolume,
    ];

    /// The number in `h`, if it has it.
    fn of(self, h: &mut EngineHardware) -> Option<&mut f32> {
        Some(match self {
            Field::CompressionRatio => &mut h.compression_ratio,
            Field::Stroke => &mut h.stroke,
            Field::RodStrength => &mut h.bottom_end.rod_strength,
            Field::RodMass => &mut h.bottom_end.rod_mass,
            Field::RodLength => &mut h.rod_length,
            Field::PistonMass => &mut h.bottom_end.piston_mass,
            Field::PistonToughness => &mut h.bottom_end.piston_toughness,
            Field::PistonSpeed => &mut h.bottom_end.piston_speed,
            Field::HeadGasket => &mut h.head_gasket,
            Field::IntakePhasing => &mut h.intake_phasing,
            Field::ExhaustPhasing => &mut h.exhaust_phasing,
            Field::SeatForce => &mut h.valves.seat_force,
            Field::SpringRate => &mut h.valves.rate,
            Field::ValveMass => &mut h.valves.mass,
            Field::ThrottleDiameter => &mut h.intake.throttle_diameter,
            Field::IdleValveArea => &mut h.intake.idle_valve_area,
            Field::RunnerLength => &mut h.intake.runner_length,
            Field::PlenumVolume => &mut h.intake.plenum_volume,
            Field::HeaderLength => &mut h.exhaust.manifold.primary_length,
            Field::IntercoolerEffectiveness => &mut h.intercooler.as_mut()?.effectiveness,
            Field::IntercoolerArea => &mut h.intercooler.as_mut()?.area,
            Field::DiverterArea => &mut h.turbo.as_mut()?.diverter.as_mut()?.area,
            Field::Inertia => &mut h.inertia,
        })
    }
}

/// How a number changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Times(f32),
    Over(f32),
    Plus(f32),
    To(f32),
    AtLeast(f32),
}

impl Change {
    fn apply(self, x: f32) -> f32 {
        match self {
            Change::Times(by) => x * by,
            Change::Over(by) => x / by,
            Change::Plus(by) => x + by,
            Change::To(value) => value,
            Change::AtLeast(value) => x.max(value),
        }
    }
}

/// A cam profile reground: `duration` more crank degrees, the lobes `separation` cam
/// degrees further apart, and `lift` times the lift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Regrind {
    pub duration: f32,
    pub separation: f32,
    pub lift: f32,
}

impl Regrind {
    fn apply(&self, cam: &CamProfile) -> CamProfile {
        CamProfile {
            intake_duration: cam.intake_duration + self.duration,
            exhaust_duration: cam.exhaust_duration + self.duration,
            lobe_separation: cam.lobe_separation + self.separation,
            lift: round_to(cam.lift * self.lift, 1e-4),
        }
    }
}

/// How much bigger a turbo's piping, or a supercharger's, makes the volume ahead of the
/// throttle than the air filter's duct alone.
const TURBO_PIPING: f32 = 3.0;
pub(super) const ROOTS_PIPING: f32 = 1.5;
const CENTRIFUGAL_PIPING: f32 = 2.5;

/// A supercharger kit: its numbers are those of one for a 2-litre engine, made `size` times as
/// big (none: as big as the engine is, by its displacement, a kit made to measure): a Roots
/// blower's volume per turn of its rotors (m³) and its leak area (m²), or a centrifugal one's impeller diameter (m); the pulleys' (and step-up gear's) ratio;
/// the belt's drag (N·m, and per 1000 rpm). The piping adds volume ahead of the throttle.
/// No intercooler comes with it (`Effect::Intercooler` adds one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuperchargerKit {
    pub roots: bool,
    pub displacement: f32,
    pub leak: f32,
    pub impeller: f32,
    pub ratio: f32,
    pub drag: [f32; 2],
    pub size: Option<f32>,
}

impl SuperchargerKit {
    fn fit(&self, hardware: &mut EngineHardware) {
        let size = self.size.unwrap_or_else(|| relative_size(hardware));
        hardware.intake.tract_volume *= if self.roots {
            ROOTS_PIPING
        } else {
            CENTRIFUGAL_PIPING
        };
        hardware.supercharger = Some(super::hardware::Supercharger {
            roots: self.roots,
            displacement: self.displacement * size,
            leak: self.leak * size,
            compressor: super::supercharger::impeller(self.impeller * size.sqrt()),
            // A centrifugal one's boost goes with its impeller's tip speed: a bigger
            // engine's bigger impeller is geared down to the same tip speed, or it would
            // make as many times the boost as the engine is bigger. A Roots blower's
            // rotors just carry more air a turn.
            ratio: if self.roots {
                self.ratio
            } else {
                self.ratio / size.sqrt()
            },
            drag: self.drag.map(|drag| drag * size),
            bypass: Diverter {
                area: 6e-4 * size,
                opens: 0.3e5,
                span: 0.2e5,
                vents: false,
            },
        });
    }
}

impl Effect {
    pub fn apply(&self, h: &mut EngineHardware) {
        match self {
            Effect::Change {
                field,
                change,
                step,
            } => {
                if let Some(x) = field.of(h) {
                    let changed = change.apply(*x);
                    *x = if *step > 0.0 {
                        round_to(changed, *step)
                    } else {
                        changed
                    };
                }
            }
            Effect::Remove(field) => match field {
                Field::IntercoolerArea | Field::IntercoolerEffectiveness => h.intercooler = None,
                Field::DiverterArea => {
                    if let Some(turbo) = h.turbo.as_mut() {
                        turbo.diverter = None;
                    }
                }
                _ => {}
            },
            Effect::Cams { mild, wild } => {
                h.cams = std::iter::once(*mild).chain(*wild).collect();
            }
            Effect::Regrind(regrind) => {
                for cam in &mut h.cams {
                    *cam = regrind.apply(cam);
                }
            }
            Effect::Switching { mild, wild, wilder } => {
                h.cams = match h.cams[..] {
                    [cam] => vec![mild.apply(&cam), wild.apply(&cam)],
                    [first, second, ..] => vec![first, wilder.apply(&second)],
                    [] => vec![],
                };
            }
            Effect::Turbo(turbo) => {
                h.intake.tract_volume *= TURBO_PIPING;
                h.turbos = h.exhaust.manifold.branches.max(1);
                h.turbo = Some(*turbo);
            }
            Effect::Supercharger(kit) => kit.fit(h),
            // (Taken off again where nothing compresses: `Parts::hardware`.)
            Effect::Intercooler(cooler) => h.intercooler = Some(*cooler),
            Effect::Cooler(cooler) => h.intercooler = Some(cooler.on_the_bench()),
            Effect::Radiator(_) => {}
            Effect::Wideband => h.wideband = true,
            Effect::Vented => {
                if let Some(diverter) = h.turbo.as_mut().and_then(|t| t.diverter.as_mut()) {
                    diverter.vents = true;
                }
            }
            Effect::Injectors(injectors) => h.injectors = Some(*injectors),
            Effect::KnockSensor => h.knock_sensor = true,
            Effect::EgtProbe => h.egt_probe = true,
            Effect::MapSensor(range) => h.map_sensor = Some(*range),
            Effect::BoostSolenoid => h.boost_solenoid = true,
            Effect::FlexSensor => h.flex_sensor = true,
            Effect::DirectInjectors(injectors) => {
                if let Some(direct) = &mut h.direct {
                    direct.injectors = Some(*injectors);
                }
            }
            Effect::HighPressurePump(pump) => {
                if let Some(direct) = &mut h.direct {
                    direct.pump = Some(*pump);
                }
            }
            Effect::Porting(porting) => porting.apply(h),
        }
    }
}

/// The lift the shop's flow bench reads a head at (a share of the valve's diameter), at
/// 28 inH₂O as benches are (`ports::bench`).
const BENCH_LIFT: f64 = 0.25;

/// What a slot's part comes to on an engine, shown with its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readout {
    Nothing,
    Compression,
    Crank,
    RodLength,
    HeadGasket,
    Cams,
    ValveFloat,
    Phasers,
    Runners,
    Headers,
    Throttle,
    Flywheel,
    /// The intake ports' flow on a flow bench (see `ports::bench`).
    FlowBench,
    /// An injector's flow and dead time, as on its box.
    Injectors,
    /// How far the intake pressure sensor reads.
    MapSensor,
    /// A direct injector's flow and dead time, and a high-pressure pump's stroke and pressure.
    DirectInjectors,
    HighPressurePump,
}

impl Readout {
    pub const ALL: [Readout; 17] = [
        Readout::Nothing,
        Readout::Compression,
        Readout::Crank,
        Readout::RodLength,
        Readout::HeadGasket,
        Readout::Cams,
        Readout::ValveFloat,
        Readout::Phasers,
        Readout::Runners,
        Readout::Headers,
        Readout::Throttle,
        Readout::Flywheel,
        Readout::FlowBench,
        Readout::Injectors,
        Readout::MapSensor,
        Readout::DirectInjectors,
        Readout::HighPressurePump,
    ];

    /// E.g. "92 mm, 2.1 l" for a crank.
    pub fn of(self, h: &EngineHardware) -> String {
        match self {
            Readout::Nothing => String::new(),
            Readout::Compression => format!("{:.1}:1", h.compression_ratio),
            Readout::Crank => {
                let litres = h.displacement() * 1e3;
                format!("{:.1} mm, {litres:.1} l", h.stroke * 1e3)
            }
            Readout::RodLength => format!("{:.0} mm", h.rod_length * 1e3),
            Readout::HeadGasket => format!("{:.0} bar", h.head_gasket / 1e5),
            Readout::Cams => {
                let durations: Vec<String> = (h.cams.iter())
                    .map(|cam| format!("{:.0}°", cam.intake_duration))
                    .collect();
                let lift = h.cams.last().map_or(0.0, |cam| cam.lift * 1e3);
                format!("{}, {lift:.1} mm", durations.join(" / "))
            }
            Readout::ValveFloat => match h.cams.last() {
                Some(cam) => format!(
                    "float at {:.0} rpm",
                    round_to(h.valves.float_rpm(cam), 100.0)
                ),
                None => String::new(),
            },
            Readout::Phasers => match (h.intake_phasing, h.exhaust_phasing) {
                (0.0, 0.0) => "none".to_string(),
                (intake, 0.0) => format!("intake {intake:.0}°"),
                (intake, exhaust) => format!("{intake:.0}° / {exhaust:.0}°"),
            },
            Readout::Runners => format!("{:.0} mm runners", h.intake.runner_length * 1e3),
            Readout::Headers => {
                let made = &h.exhaust.manifold;
                let (long, wide) = (made.primary_length * 1e3, made.primary_bore);
                format!("{long:.0} mm, {wide:.0} mm wide")
            }
            Readout::Throttle => format!("{:.0} mm", h.intake.throttle_diameter * 1e3),
            Readout::Flywheel => format!("{:.2} kg·m²", h.inertia),
            Readout::FlowBench => {
                let flow = super::ports::bench(h, BENCH_LIFT);
                format!(
                    "{:.0} cfm a cylinder on the flow bench",
                    super::ports::cfm(flow)
                )
            }
            Readout::Injectors => match h.injectors {
                Some(injectors) => injectors_label(&injectors),
                None => "none".to_string(),
            },
            Readout::MapSensor => match h.map_sensor {
                Some(range) => format!("up to {}", bar(range)),
                None => String::new(),
            },
            Readout::DirectInjectors => (h.direct.and_then(|direct| direct.injectors))
                .map_or("none".into(), |set| direct_label(&set)),
            Readout::HighPressurePump => {
                (h.direct.and_then(|direct| direct.pump)).map_or("none".into(), |pump| pump.label())
            }
        }
    }
}

/// A pressure (Pa) as people say it, with no more decimals than it needs: "2.5 bar".
pub fn bar(pressure: f32) -> String {
    format!("{} bar", (pressure / 1e3).round() / 100.0)
}

/// What's on an injector's box: "440 cc/min, 1.00 ms dead time".
pub fn injectors_label(injectors: &Injectors) -> String {
    format!(
        "{:.0} cc/min, {:.2} ms dead time",
        injectors.flow,
        injectors.dead * 1e3
    )
}

/// What's on a direct injector's box: "900 cc/min at 100 bar, 0.30 ms dead time".
pub fn direct_label(injectors: &Injectors) -> String {
    format!(
        "{:.0} cc/min at {:.0} bar, {:.2} ms dead time",
        injectors.flow,
        super::direct::RATED_AT,
        injectors.dead * 1e3
    )
}

/// `value` rounded to a whole number of `step`s (a power of ten), to the nearest f32
/// there, so that 0.6 m comes out as 0.6.
pub fn round_to(value: f32, step: f32) -> f32 {
    if step >= 1.0 {
        (value / step).round() * step
    } else {
        let per = (1.0 / step).round();
        (value * per).round() / per
    }
}

/// What the factory fits to a version of an engine: a part per slot (by its place in the
/// slot), the exhaust manifold and the cylinder head (by their places in the family's),
/// the wastegate's spring and the ECU.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub chosen: Vec<usize>,
    pub manifold: usize,
    pub head: usize,
    pub boost: f32,
    /// The factory's ECU, by its place in the catalogue's `ecus`.
    pub ecu: usize,
}

/// Whether a car's engine is there and has every part it needs to run (see `Parts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fitted {
    /// Every part it needs: it runs, on its maps.
    #[default]
    Whole,
    /// In the car but lacking a part it needs, or with one not made for it
    /// (`items::engine_lacks`): dead weight. It never fires, needs no maps (it's built on
    /// blank ones) and weighs its parts; the `Parts` are what's fitted, the factory's
    /// where something's missing.
    Lacking,
    /// No engine in the car: the `Parts` only stand in (the chassis' first factory
    /// engine's), nothing of them counts.
    Absent,
}

/// What's on an engine's exhaust ports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Header {
    /// The family's manifold `Parts::manifold`.
    #[default]
    Bought,
    /// Nothing: the exhaust blows straight out into the engine bay, past any turbo and sensor.
    Open,
    /// One made for this car, as it was made.
    Made(Manifold),
}

/// The parts an engine is built from: the factory version of an engine family it started
/// as, a part per slot, the cam gears' timing, the wastegate's spring, and the ECU.
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    /// What the family and the parts are in.
    pub catalogue: Shared,
    /// The engine family (in the catalogue's `families`) and its version.
    pub family: usize,
    pub version: usize,
    /// The part fitted in each of the catalogue's `slots`, by its place in the slot.
    pub chosen: Vec<usize>,
    /// The exhaust manifold, by its place in the family's `manifolds` (the factory's where
    /// `header` says there's another or none).
    pub manifold: usize,
    pub header: Header,
    /// The cylinder head, by its place in the family's `heads`.
    pub head: usize,
    /// How far the block is bored over (a step of `items::OVERSIZES`).
    pub bore: usize,
    /// Cam timing (crank degrees; intake advanced, exhaust retarded).
    pub intake_timing: f32,
    pub exhaust_timing: f32,
    /// Boost where the wastegate starts to open (bar).
    pub boost: f32,
    /// The ECU, by its place in the catalogue's `ecus`.
    pub ecu: usize,
    /// How the carburettor and distributor are set, if the ECU is one (its knobs; kept
    /// at the factory's otherwise).
    pub carburettor: Carburettor,
    /// The exhaust after the manifold, as its car has it (its tree says it: not on the wire).
    /// None: on a test bench, whose exhaust is the block's.
    pub exhaust: Option<Line>,
    /// The intake up to the throttle, the same way.
    pub intake: Option<Breath>,
    /// The radiator, the fans and the intercooler in the air that gets to them in its car (its tree
    /// says it: not on the wire). None: on a test bench, where the block's own figures do.
    pub cooling: Option<InCar>,
    /// The pump in its car's tank (its tree says it: not on the wire). None: on a test bench, whose
    /// fuel is never short.
    pub fuel_pump: Option<Pump>,
    /// Whether the engine is there and can run (not on the wire: a car's tree says it).
    pub fitted: Fitted,
}

impl Parts {
    /// Version `version` of `family` as the factory builds it (wherever it's fitted).
    pub fn of_version(catalogue: &Shared, family: usize, version: usize) -> Self {
        let preset = &catalogue.families[family].versions[version].preset;
        Self {
            catalogue: catalogue.clone(),
            family,
            version,
            chosen: preset.chosen.clone(),
            manifold: preset.manifold,
            header: Header::Bought,
            head: preset.head,
            bore: 0,
            intake_timing: 0.0,
            exhaust_timing: 0.0,
            boost: preset.boost,
            ecu: preset.ecu,
            carburettor: Carburettor::FACTORY,
            exhaust: None,
            intake: None,
            cooling: None,
            fuel_pump: None,
            fitted: Fitted::Whole,
        }
    }

    /// Whether the engine is there with every part it needs (see `Fitted`): only then does
    /// it run, and only then has it maps.
    pub fn runs(&self) -> bool {
        self.fitted == Fitted::Whole
    }

    /// The factory version with the code `code` in `catalogue`.
    pub fn factory_in(catalogue: &Shared, code: &str) -> Option<Self> {
        let (family, version) = catalogue.find_engine(code)?;
        Some(Self::of_version(catalogue, family, version))
    }

    /// The factory version with the code `code` in the built-in catalogue with the tests'
    /// parts (`catalogue::with_every_variant`), to build on.
    #[cfg(test)]
    pub fn factory(code: &str) -> Option<Self> {
        Self::factory_in(&crate::catalogue::with_every_variant(), code)
    }

    /// The part `id` in its slot, wherever it is in the list.
    #[cfg(test)]
    pub fn fit(&mut self, id: &str) {
        let slots = &self.catalogue.slots;
        let at = (slots.iter().enumerate())
            .find_map(|(s, slot)| Some((s, slot.parts.iter().position(|part| part.id == id)?)));
        let (slot, part) = at.unwrap_or_else(|| panic!("no part {id}"));
        self.chosen[slot] = part;
    }

    /// The family's head `id` with the cams, springs, phasers and ports of the engine it's
    /// the factory's on.
    #[cfg(test)]
    pub fn fit_head(&mut self, id: &str) {
        use crate::catalogue::HEAD_SLOTS;
        let family = &self.catalogue.families[self.family];
        let head = family.heads.iter().position(|head| head.id == id);
        self.head = head.unwrap_or_else(|| panic!("no head {id}"));
        let version = family.versions.iter().find(|v| v.preset.head == self.head);
        let whole = version.expect("the head's engine").preset.chosen.clone();
        for slot in HEAD_SLOTS {
            self.chosen[slot] = whole[slot];
        }
    }

    /// The family's exhaust manifold `id`.
    #[cfg(test)]
    pub fn fit_manifold(&mut self, id: &str) {
        let made = self
            .family()
            .manifolds
            .iter()
            .position(|made| made.id == id);
        self.manifold = made.unwrap_or_else(|| panic!("no manifold {id}"));
    }

    /// The built-in catalogue's stock engine, the hot hatch's 1.6 four.
    #[cfg(test)]
    pub fn stock() -> Self {
        Self::factory("B16").expect("the 1.6 four")
    }

    /// Turbo `turbo` (its place in the turbo slot; 0 none) on, with the small intercooler
    /// and a recirculating diverter valve where those slots hold "None" (as a player fits
    /// them at a shop, each a part of its own), and an intake pressure sensor that reads the
    /// boost: the tests' turbo engines.
    #[cfg(test)]
    pub fn fit_turbo(&mut self, turbo: usize) {
        use crate::catalogue::{DIVERTER, INTERCOOLER, NO_DIVERTER, NO_INTERCOOLER, TURBO};
        self.chosen[TURBO] = turbo;
        if turbo != 0 {
            if self.chosen[INTERCOOLER] == NO_INTERCOOLER {
                self.chosen[INTERCOOLER] = NO_INTERCOOLER + 1;
            }
            if self.chosen[DIVERTER] == NO_DIVERTER {
                self.chosen[DIVERTER] = 0;
            }
            self.fit("map-sensor.kit-3-bar");
        }
        // (With its own pipes, as on a test bench.)
        self.intake = None;
    }

    /// The bench's intake with a filter flowing `by` times as much.
    #[cfg(test)]
    pub fn filtering(&mut self, by: f32) {
        self.intake = None;
        let bench = self.hardware().intake;
        self.intake = Some(Breath {
            area: bench.filter_area * by,
            duct: bench.tract_volume,
            bay: 0.0,
            unfiltered: 0.0,
            gaps: Vec::new(),
            charge: None,
        });
    }

    /// The bench's exhaust with its pipe, catalyst and silencer flowing so many times as much
    /// (none: without one).
    #[cfg(test)]
    pub fn flowing(&mut self, pipe: f32, catalyst: Option<f32>, silencer: Option<f32>) {
        let bench = &self.version().block.exhaust;
        self.exhaust = Some(Line {
            pipe: bench.pipe_area * pipe,
            catalyst: bench.cat_area.zip(catalyst).map(|(area, by)| area * by),
            silencer: bench
                .silencer_area
                .zip(silencer)
                .map(|(area, by)| area * by),
            banks: Vec::new(),
            volume: 0.0,
            leaves: bench.leaves,
            gaps: Vec::new(),
            open: 0.0,
        });
    }

    /// The 1.6 four turbocharged: low compression pistons, the turbo manifold and the
    /// medium turbo on it (on the B16's injectors, which `EngineHardware::turbo` changes).
    #[cfg(test)]
    pub fn turbo() -> Self {
        let mut parts = Self::stock();
        parts.chosen[crate::catalogue::PISTONS] = 1;
        parts.fit_turbo(2);
        parts.manifold = parts.turbo_manifold().expect("a turbo manifold");
        parts
    }

    /// The ECU fitted.
    pub fn ecu_def(&self) -> &crate::catalogue::EcuDef {
        &self.catalogue.ecus[self.ecu]
    }

    /// What the ECU fitted can do.
    pub fn ecu_model(&self) -> super::ecu::EcuModel {
        self.ecu_def().model
    }

    /// The exhaust manifold fitted, as it gathers the exhaust.
    pub fn gathers(&self) -> Manifold {
        match self.header {
            Header::Bought => self.family().manifolds[self.manifold].manifold,
            Header::Open => Manifold::none(self.version().block.cylinders),
            Header::Made(manifold) => manifold,
        }
    }

    /// The family's exhaust manifold fitted.
    #[cfg(test)]
    pub fn manifold(&self) -> &super::families::ManifoldDef {
        &self.family().manifolds[self.manifold]
    }

    /// The first of the family's manifolds with turbo mounts, if it has one.
    #[cfg(test)]
    pub fn turbo_manifold(&self) -> Option<usize> {
        (self.family().manifolds.iter()).position(|manifold| manifold.mounts)
    }

    /// One cam works both the intake and the exhaust valves (a pushrod engine or a single
    /// overhead cam): its gear timing is one setting.
    pub fn one_cam(&self) -> bool {
        let block = &self.version().block;
        (self.family().heads.get(self.head))
            .map_or(block.valvetrain.drive, |head| head.valvetrain.drive)
            .one_cam()
    }

    pub fn family(&self) -> &Family {
        &self.catalogue.families[self.family]
    }

    fn version(&self) -> &Version {
        &self.family().versions[self.version]
    }

    /// The fuel its version's factory calibrates for and fills its cars with (RON).
    pub fn octane(&self) -> f32 {
        self.version().octane
    }

    /// The part fitted in each slot.
    pub fn fitted(&self) -> impl Iterator<Item = &Part> {
        let slots = &self.catalogue.slots;
        (slots.iter().zip(&self.chosen)).map(|(slot, &chosen)| &slot.parts[chosen])
    }

    /// It has a turbo or a supercharger.
    #[cfg(test)]
    pub fn has_compressor(&self) -> bool {
        let charger = |effect: &Effect| matches!(effect, Effect::Supercharger(_));
        self.has_turbo() || self.fitted().any(|part| part.effects.iter().any(charger))
    }

    pub fn has_turbo(&self) -> bool {
        let turbo = |effect: &Effect| matches!(effect, Effect::Turbo(_));
        self.fitted().any(|part| part.effects.iter().any(turbo))
            || self.version().block.turbo.is_some()
    }

    /// Just as the factory builds this version (wherever it's fitted, whatever ECU runs
    /// it, whatever radiator the car has).
    pub fn is_factory(&self) -> bool {
        let mut factory = Self {
            exhaust: self.exhaust.clone(),
            intake: self.intake.clone(),
            cooling: self.cooling,
            fuel_pump: self.fuel_pump,
            ecu: self.ecu,
            carburettor: self.carburettor,
            ..Self::of_version(&self.catalogue, self.family, self.version)
        };
        // The radiator is the car's.
        let slot = crate::catalogue::RADIATOR;
        if let (Some(theirs), Some(&ours)) = (factory.chosen.get_mut(slot), self.chosen.get(slot)) {
            *theirs = ours;
        }
        *self == factory
    }

    /// The engine these parts make.
    pub fn hardware(&self) -> EngineHardware {
        let version = self.version();
        let mut hardware = version.block.clone();
        if let Some(head) = self.family().heads.get(self.head) {
            head.fit(&mut hardware);
        }
        // The manifold first: the turbos go on its branches, sized for them.
        if self.manifold < self.family().manifolds.len() {
            hardware.exhaust.manifold = self.gathers();
        }
        for part in self.fitted() {
            for effect in &part.effects {
                effect.apply(&mut hardware);
            }
        }
        // What sits on the manifold isn't there without one.
        if self.header == Header::Open {
            (hardware.turbo, hardware.turbos) = (None, 0);
            (hardware.wideband, hardware.egt_probe) = (false, false);
        }
        // An intercooler with nothing to cool does nothing.
        if hardware.turbo.is_none() && hardware.supercharger.is_none() {
            hardware.intercooler = None;
        }
        // The rods are made for their crank: as long as lets the pistons reach the deck,
        // so another stroke takes half its difference off them (a stroker's are shorter).
        let stroke = version.block.stroke;
        if hardware.stroke != stroke {
            hardware.rod_length =
                round_to(hardware.rod_length + (stroke - hardware.stroke) / 2.0, 1e-4);
        }
        // A block bored over takes bigger pistons.
        if let Some(&mm) = crate::items::OVERSIZES
            .get(self.bore)
            .filter(|&&mm| mm > 0.0)
        {
            hardware.bore = round_to(hardware.bore + mm * 1e-3, 1e-5);
        }
        if let Some(line) = &self.exhaust {
            hardware.exhaust.take(line);
        }
        if let Some(breath) = &self.intake {
            hardware.breathe(breath, version.charge);
        }
        if let Some(cooling) = &self.cooling {
            cooling.fit(&mut hardware);
        }
        hardware.fuel_pump = self.fuel_pump;
        hardware.intake_timing = self.intake_timing;
        hardware.exhaust_timing = self.exhaust_timing;
        // One cam in the block: its gear advances the exhaust lobes with the intake ones.
        if hardware.valvetrain.drive.one_cam() {
            // (0 − rather than −: at no advance that's 0, not −0, which would fingerprint
            // apart from the block's own 0 and bake the factory engine anew.)
            hardware.exhaust_timing = 0.0 - self.intake_timing;
        }
        if let Some(turbo) = &mut hardware.turbo {
            turbo.wastegate.spring = (self.boost * 1e5).round();
        }
        // A carburettor feeds it through its venturis, as it's set. (While the catalogue's
        // ECUs are being made, there are none to look at: the engine is calibrated as
        // injected.)
        if (self.catalogue.ecus.get(self.ecu)).is_some_and(|ecu| ecu.model.carburettor) {
            // (A bigger throttle body than usual stands for a bigger carburettor.)
            let bigger = hardware.intake.throttle_diameter / usual_throttle(&version.block);
            hardware.carburettor = Some(self.carburettor);
            hardware.intake.throttle_diameter = Carburettor::throttle_diameter() * bigger;
        }
        hardware.name = if self.is_factory() {
            format!("{} {}", version.code, version.name)
        } else {
            let kind = if hardware.turbo.is_some() {
                " turbo"
            } else if hardware.supercharger.is_some() {
                " supercharged"
            } else {
                ""
            };
            let litres = hardware.displacement() * 1e3;
            format!("{} {litres:.1}{kind}, modified", self.family().name)
        };
        hardware
    }

    /// What `part` of `slot` comes to on this engine, e.g. "Stroker (92.0 mm, 2.1 l)".
    pub fn label(&self, slot: usize, part: usize) -> String {
        let mut fitted = self.clone();
        fitted.chosen[slot] = part;
        let slot = &self.catalogue.slots[slot];
        let detail = slot.readout.of(&fitted.hardware());
        let name = &slot.parts[part].name;
        if detail.is_empty() {
            name.to_string()
        } else {
            format!("{name} ({detail})")
        }
    }

    /// What the family's manifold `manifold` comes to on this engine, e.g. "Long-tube
    /// 4-2-1 headers (960 mm)".
    #[cfg(test)]
    pub fn manifold_label(&self, manifold: usize) -> String {
        let mut fitted = self.clone();
        fitted.manifold = manifold;
        let detail = Readout::Headers.of(&fitted.hardware());
        format!("{} ({detail})", self.family().manifolds[manifold].name)
    }
}

/// Whether `catalogue`'s parts all fit `parts`' slots.
pub fn fits(catalogue: &Catalogue, chosen: &[usize]) -> bool {
    chosen.len() == catalogue.slots.len()
        && (chosen.iter().zip(&catalogue.slots)).all(|(&part, slot)| part < slot.parts.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{INTERCOOLER, TURBO, builtin};

    #[test]
    fn one_cam_moves_both_rows_of_valves() {
        let mut parts = Parts::factory("B16R").unwrap();
        parts.intake_timing = 4.0;
        parts.exhaust_timing = 2.0;
        let dohc = parts.hardware();
        assert!(!parts.one_cam());
        assert_eq!((dohc.intake_timing, dohc.exhaust_timing), (4.0, 2.0));
        // The B16's head: one cam over both rows.
        parts.fit_head("b-series.head.b16");
        assert!(parts.one_cam());
        // Advancing the cam advances the exhausts too: they're retarded by minus as much.
        let sohc = parts.hardware();
        assert_eq!((sohc.intake_timing, sohc.exhaust_timing), (4.0, -4.0));
        let (family, head) = (parts.family, parts.head);
        parts.catalogue = crate::catalogue::changed(&parts.catalogue, |c| {
            c.families[family].heads[head].valvetrain =
                crate::physics::engine::hardware::ValveLayout::PUSHROD;
        });
        assert!(parts.one_cam());
        let ohv = parts.hardware();
        assert_eq!((ohv.intake_timing, ohv.exhaust_timing), (4.0, -4.0));
    }

    #[test]
    fn a_head_keeps_its_valves_on_another_bore() {
        let mut parts = Parts::factory("B20").unwrap();
        let own = parts.hardware();
        parts.fit_head("b-series.head.b16");
        let swapped = parts.hardware();
        let b16 = Parts::stock().hardware();
        assert_eq!((swapped.bore, swapped.stroke), (own.bore, own.stroke));
        assert_eq!(swapped.cams, b16.cams);
        assert_eq!(swapped.ports, b16.ports);
        let size = |h: &EngineHardware| h.valvetrain.intake_diameter * h.bore;
        assert!((size(&swapped) - size(&b16)).abs() < 1e-5);
        assert!(size(&own) > size(&swapped));
    }

    #[test]
    fn the_presets_are_the_stock_engines() {
        let stock = Parts::stock().hardware();
        assert_eq!(stock.name, "B16 1.6 SOHC four");
        let (family, version) = builtin().find_engine("B16").unwrap();
        let block = &builtin().families[family].versions[version].block;
        // The block with its factory injectors, its pressure sensor and the small radiator (about its own).
        let injectors = Injectors {
            flow: 140.0,
            dead: 0.9e-3,
        };
        assert!((block.cooling.radiator_area - 0.24).abs() < 1e-3);
        assert_eq!(
            stock,
            EngineHardware {
                name: stock.name.clone(),
                injectors: Some(injectors),
                map_sensor: Some(105e3),
                cooling: super::super::hardware::Cooling {
                    radiator_area: 0.24,
                    ..block.cooling
                },
                ..block.clone()
            }
        );
        let turbo = Parts::turbo().hardware();
        assert_eq!(turbo.compression_ratio, block.compression_ratio - 1.7);
        let charger = turbo.turbo.unwrap();
        assert_eq!(charger.wastegate.spring, 0.6e5);
    }

    #[test]
    fn parts_are_sized_for_the_engine_but_turbos_are_not() {
        // A stroker crank adds 7 % to any block; a turbo is the same on any engine.
        let mut parts = Parts::stock();
        let stock = parts.hardware();
        parts.chosen[1] = 2;
        parts.fit_turbo(2);
        let built = parts.hardware();
        let grown = built.displacement() / stock.displacement();
        assert!((grown - 1.07).abs() < 0.002, "{grown}");
        assert_eq!(built.name, "B-series four 1.7 turbo, modified");
        let (big, small) = (
            built.turbo.unwrap(),
            Parts::turbo().hardware().turbo.unwrap(),
        );
        assert_eq!(big.compressor, small.compressor);
        assert_eq!(parts.label(1, 2), "Stroker (89.5 mm, 1.7 l)");
        assert_eq!(parts.label(TURBO, 2), "45 mm turbo");
        // Each size flows √2 times the one before: its wheels √√2 as big.
        let wheel = |turbo| {
            let mut parts = Parts::stock();
            parts.fit_turbo(turbo);
            parts.hardware().turbo.unwrap().compressor.diameter
        };
        for turbo in 1..6 {
            let step = wheel(turbo + 1) / wheel(turbo);
            assert!((step - 2f32.sqrt().sqrt()).abs() < 2e-3, "{turbo}: {step}");
        }
    }

    /// A manifold's label: its name, how many (a V's pair), its primaries' length and width.
    #[test]
    fn a_manifolds_label_gives_its_primaries_length() {
        let mut parts = Parts::factory("R80").unwrap();
        parts.fit_manifold("r-series.exhaust-manifold.long-tube");
        let label = parts.manifold_label(parts.manifold);
        assert_eq!(label, "Long-tube headers (pair) (690 mm, 35 mm wide)");
    }

    #[test]
    fn springs_and_stroke_set_the_redline() {
        let redline = |choices: &[(usize, usize)]| {
            let mut parts = Parts::stock();
            for &(slot, part) in choices {
                parts.chosen[slot] = part;
            }
            parts.hardware().redline()
        };
        use crate::catalogue::{CONNECTING_RODS, CRANKSHAFT, FORGED_PISTONS, FORGED_RODS, PISTONS};
        let (crank, cams, springs) = (CRANKSHAFT, 4, 5);
        assert_eq!(redline(&[]), 6300.0);
        // A wilder cam on the stock springs floats later (the longer duration eases the
        // valves' deceleration more than the lift adds), but not much.
        let sport = redline(&[(cams, 1)]);
        assert!((6400.0..6900.0).contains(&sport), "{sport}");
        // Stiffer springs: the rods limit then, and a short stroke revs higher.
        let sprung = redline(&[(cams, 1), (springs, 2)]);
        assert!(sprung > sport, "{sprung}");
        assert!(redline(&[(cams, 1), (springs, 2), (crank, 1)]) >= sprung + 300.0);
        assert!(redline(&[(cams, 1), (springs, 2), (crank, 2)]) <= sprung - 300.0);
        // Forged rods and pistons rev higher still.
        let forged = redline(&[
            (cams, 1),
            (springs, 2),
            (CONNECTING_RODS, FORGED_RODS),
            (PISTONS, FORGED_PISTONS[0]),
        ]);
        assert!(forged > sprung + 1000.0, "{forged} against {sprung}");
    }

    /// The rods are made for the crank: a stroker's are shorter by half the extra stroke,
    /// a short stroke's longer, and the rods' slot reads their length.
    #[test]
    fn a_strokers_rods_are_shorter_by_half_the_extra_stroke() {
        use crate::catalogue::{CONNECTING_RODS, CRANKSHAFT};
        let mut parts = Parts::factory("K20").unwrap();
        let stock = parts.hardware();
        for crank in [1, 2] {
            parts.chosen[CRANKSHAFT] = crank;
            let built = parts.hardware();
            let shorter = stock.rod_length - built.rod_length;
            let extra = built.stroke - stock.stroke;
            assert!((shorter - extra / 2.0).abs() < 1e-4, "{shorter} {extra}");
            let mm = format!("{:.0} mm", built.rod_length * 1e3);
            assert!(
                parts
                    .label(CONNECTING_RODS, 0)
                    .ends_with(&format!("({mm})"))
            );
        }
        assert_ne!(
            parts.label(CONNECTING_RODS, 0),
            Parts::factory("K20").unwrap().label(CONNECTING_RODS, 0)
        );
    }

    /// The porting slot reads what the head flows on the bench: more ported, more again
    /// with race porting and big valves.
    #[test]
    fn porting_reads_off_the_flow_bench() {
        let mut parts = Parts::factory("K20").unwrap();
        let slot = (parts.catalogue.slots.iter())
            .position(|s| s.name == "Porting")
            .unwrap();
        let cfm = |parts: &Parts| {
            let text = Readout::FlowBench.of(&parts.hardware());
            assert!(text.ends_with("cfm a cylinder on the flow bench"), "{text}");
            text.split(' ').next().unwrap().parse::<f32>().unwrap()
        };
        let stock = cfm(&parts);
        parts.chosen[slot] = 1;
        let ported = cfm(&parts);
        parts.chosen[slot] = 2;
        let race = cfm(&parts);
        assert!((130.0..200.0).contains(&stock), "{stock}");
        assert!(
            ported > stock && race > 1.1 * ported,
            "{stock} {ported} {race}"
        );
    }

    /// (With the tests' parts, and none made for another family.)
    #[test]
    fn every_part_fits_every_engine() {
        let catalogue = crate::catalogue::with_every_variant();
        let families: Vec<&str> = catalogue.families.iter().map(|f| f.id.as_str()).collect();
        let theirs = |part: &Part, family: &str| {
            let made_for = part.id.split('.').next().unwrap_or("");
            made_for != family && families.contains(&made_for)
        };
        for (f, family) in catalogue.families.iter().enumerate() {
            for (v, version) in family.versions.iter().enumerate() {
                let factory = Parts::of_version(&catalogue, f, v);
                let stock = factory.hardware();
                assert_eq!(stock.name, format!("{} {}", version.code, version.name));
                for (m, manifold) in family.manifolds.iter().enumerate() {
                    let mut parts = factory.clone();
                    parts.manifold = m;
                    let hardware = parts.hardware();
                    // Every manifold makes another engine (a turbo manifold without
                    // turbos ends in the turbine flanges).
                    if m != version.preset.manifold {
                        assert_ne!(hardware, stock, "{}: {}", version.code, manifold.name);
                    }
                    assert!(!parts.manifold_label(m).is_empty());
                }
                for (i, slot) in catalogue.slots.iter().enumerate() {
                    for (j, part) in slot.parts.iter().enumerate() {
                        if theirs(part, &family.id) {
                            continue;
                        }
                        let mut parts = factory.clone();
                        parts.chosen[i] = j;
                        let hardware = parts.hardware();
                        let what = format!("{}: {}", version.code, part.name);
                        assert!(hardware.redline() >= 5000.0, "{what}");
                        assert!(!parts.label(i, j).is_empty());
                        // (The radiator is the car's: on a bench none does anything.)
                        if i == crate::catalogue::RADIATOR {
                            assert_eq!(hardware, stock, "{what}");
                            continue;
                        }
                        // Every part changes something, except an intercooler without
                        // a compressor to cool, or none in place of none (a
                        // supercharger comes without).
                        let idle = i == INTERCOOLER
                            && (!parts.has_compressor() || hardware.intercooler.is_none());
                        if parts != factory && !idle {
                            assert_ne!(hardware, stock, "{what}");
                            assert!(hardware.name.ends_with(", modified"), "{what}");
                        }
                    }
                }
            }
        }
    }

    /// The slot numbers the game knows the car's engine parts by are the slots they name.
    #[test]
    fn the_car_side_slots_are_where_they_are_named() {
        let slots = &crate::catalogue::builtin().slots;
        let name = |s: usize| slots[s].name.as_str();
        assert_eq!(name(crate::catalogue::RADIATOR), "Radiator");
        assert_eq!(name(crate::catalogue::INTERCOOLER), "Intercooler");
        assert_eq!(name(crate::catalogue::DIVERTER), "Diverter valve");
    }
}
