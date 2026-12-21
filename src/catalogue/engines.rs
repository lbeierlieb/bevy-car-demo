//! The built-in catalogue's engines: the families and their factory versions, each
//! version's block made from a few numbers (`Block`) and scaled from the 2-litre four.

use crate::maths;
use std::f32::consts::PI;

use super::parts::{
    AIR_FILTER, DIVERTER, INJECTORS, INTERCOOLER, KNOCK_SENSED, KNOCK_SENSOR, LARGE_INTERCOOLER,
    NO_DIVERTER, RADIATOR, SUPERCHARGER, THROTTLE_BODY, TURBO, injectors_part, radiator_part,
};
use super::{Catalogue, EXHAUST, EcuDef, Shared};
use crate::physics::engine::ecu::{Ecu, EcuModel};
use crate::physics::engine::families::{
    Family, HeadDef, Layout, ManifoldDef, Version, relative_size,
};
use crate::physics::engine::hardware::{
    BottomEnd, CamDrive, CamProfile, Collector, Cooling, EngineHardware, Exhaust, FLOAT_MARGIN,
    Intake, Made, Manifold, PISTON_SPEED, ROD_MARGIN, ValveLayout, ValveTrain,
};
use crate::physics::engine::maps::EngineMaps;
use crate::physics::engine::parts::{Parts, Preset, round_to};
use crate::physics::engine::ports::{Port, Ports};
use crate::physics::fuel::PUMP_OCTANE;

/// What sets one block apart from another; the rest follows from its size.
struct Block {
    cylinders: u32,
    /// Bore and stroke (mm).
    bore: f32,
    stroke: f32,
    compression: f32,
    /// Cam duration (crank degrees) and lobe separation (cam degrees).
    duration: f32,
    separation: f32,
    /// A second cam profile to switch to, if it has one: its duration, lobe separation
    /// and lift over the first's.
    high: Option<(f32, f32, f32)>,
    /// The ranges of the intake and exhaust cam phasers in its head (crank degrees), 0
    /// without one.
    phaser: f32,
    exhaust_phaser: f32,
    /// The speed its valve springs and rods are made for (rpm).
    redline: f32,
    /// Intake runner length (mm). (The header's primaries are its factory manifold's.)
    runner: f32,
    /// Flywheel and crank inertia (kg·m²).
    inertia: f32,
    /// How much its chamber shrouds the valves (`Port::shroud`): the value its breathing is
    /// tuned by.
    shroud: f32,
    /// Its valvetrain and ports.
    head: Head,
}

/// Where a block's cams are and what they move, and the ports to its valves.
#[derive(Clone, Copy)]
struct Head {
    layout: ValveLayout,
    /// Valve lift over the lifter's, and the lifter's and pushrod's mass (kg; see
    /// `ValveTrain`).
    rocker_ratio: f32,
    cam_side_mass: f32,
    rollers: bool,
    /// Valve lift relative to the bore.
    lift: f32,
    /// Its ports (their shroud is each block's own: `Block::shroud`).
    ports: Ports,
}

/// A flat SOHC head's ports, as cast: they come in nearly level and turn hard into the
/// valves over a tight short side, and they're long.
const FLAT_PORTS: Ports = Ports {
    intake: Port {
        throat: 0.86,
        turn: 70.0,
        short_turn: 0.25,
        stem: 0.17,
        length: 1.2,
        ..Ports::PENT_ROOF.intake
    },
    exhaust: Port {
        throat: 0.84,
        turn: 60.0,
        short_turn: 0.25,
        length: 0.9,
        ..Ports::PENT_ROOF.exhaust
    },
};

/// A good modern twin-cam's: wide throats, steep ports with a generous short side.
const FREE_PORTS: Ports = Ports {
    intake: Port {
        throat: 0.9,
        turn: 40.0,
        short_turn: 0.6,
        ..Ports::PENT_ROOF.intake
    },
    exhaust: Port {
        throat: 0.87,
        turn: 35.0,
        short_turn: 0.45,
        ..Ports::PENT_ROOF.exhaust
    },
};

/// A sporting twin-cam's, made to rev: big throats, steep, a wide short side.
const RACY_PORTS: Ports = Ports {
    intake: Port {
        throat: 0.92,
        turn: 35.0,
        short_turn: 0.8,
        ..Ports::PENT_ROOF.intake
    },
    exhaust: Port {
        throat: 0.88,
        turn: 35.0,
        short_turn: 0.5,
        ..Ports::PENT_ROOF.exhaust
    },
};

/// A high-revving four's: as the sporting twin-cam's, the intake ports a little narrower
/// than the valves for the charge's speed at low revs.
const SPORT_PORTS: Ports = Ports {
    intake: Port {
        area: 0.75,
        ..RACY_PORTS.intake
    },
    ..RACY_PORTS
};

/// A modern pushrod head's: long ports around the pushrods, turning down into the valves.
const PUSHROD_PORTS: Ports = Ports {
    intake: Port {
        throat: 0.87,
        turn: 60.0,
        short_turn: 0.3,
        stem: 0.17,
        length: 1.4,
        ..Ports::PENT_ROOF.intake
    },
    exhaust: Port {
        turn: 55.0,
        length: 1.0,
        ..Ports::PENT_ROOF.exhaust
    },
};

/// A sixties small block's: long ports pinched by the pushrods, turning hard over a tight
/// short side into valves sunk in a wedge, close to the bore's wall.
const SMALL_PUSHROD_PORTS: Ports = Ports {
    intake: Port {
        throat: 0.85,
        turn: 80.0,
        short_turn: 0.1,
        stem: 0.19,
        length: 1.5,
        ..Ports::PENT_ROOF.intake
    },
    exhaust: Port {
        throat: 0.8,
        turn: 70.0,
        short_turn: 0.1,
        length: 1.1,
        ..Ports::PENT_ROOF.exhaust
    },
};

impl Head {
    /// One cam over two valves per cylinder, working them through rockers.
    const SINGLE_CAM: Self = Self {
        layout: ValveLayout {
            drive: CamDrive::Sohc,
            valves: 2,
            intake_diameter: 0.46,
            exhaust_diameter: 0.38,
        },
        rocker_ratio: 1.0,
        cam_side_mass: 0.0,
        rollers: false,
        lift: 0.11,
        ports: FLAT_PORTS,
    };
    /// Big valves through sporting ports, the intakes a little narrower than the valves:
    /// a big-bore six's, its charge fast enough to burn in time.
    const SPORT_BIG_VALVES: Self = Self {
        ports: SPORT_PORTS,
        ..Self::BIG_VALVES
    };
    /// Two cams over four big valves, lifting far (about a third of their diameter).
    const BIG_VALVES: Self = Self {
        layout: ValveLayout {
            drive: CamDrive::Dohc,
            valves: 4,
            intake_diameter: 0.41,
            exhaust_diameter: 0.35,
        },
        lift: 0.126,
        ports: RACY_PORTS,
        ..Self::TWIN_CAM
    };
    /// A racing engine's head made for the road: the biggest valves a pent roof takes,
    /// lifting far, through big-throated intake ports a little narrower than the valves
    /// (for the charge's speed, which its big bores need to burn in time).
    const RACE_VALVES: Self = Self {
        layout: ValveLayout {
            drive: CamDrive::Dohc,
            valves: 4,
            intake_diameter: 0.43,
            exhaust_diameter: 0.365,
        },
        lift: 0.13,
        ports: Ports {
            intake: Port {
                area: 0.6,
                ..RACY_PORTS.intake
            },
            ..RACY_PORTS
        },
        ..Self::BIG_VALVES
    };
    /// Big valves under two switching cams, the mild profile lifting very little: it
    /// runs out of breath past the middle, where the wild one takes over.
    const B_R: Self = Self {
        lift: 0.073,
        ports: SPORT_PORTS,
        ..Self::BIG_VALVES
    };
    /// Big valves under two switching cams, the mild profile lifting little (the wild
    /// one makes up for it).
    const K_R: Self = Self {
        lift: 0.109,
        ..Self::B_R
    };
    /// One cam in the block, hydraulic flat tappets and pushrods to 1.6:1 rockers over two
    /// valves smaller than a modern pushrod head's (a sixties small block's: 1.67" and
    /// 1.45" on a 4" bore), lifting little.
    const SMALL_PUSHROD: Self = Self {
        layout: ValveLayout {
            intake_diameter: 0.417,
            exhaust_diameter: 0.36,
            ..ValveLayout::PUSHROD
        },
        cam_side_mass: 0.25,
        rollers: false,
        lift: 0.092,
        ports: SMALL_PUSHROD_PORTS,
        ..Self::PUSHROD
    };
    /// Two cams over four valves, as on the 2-litre four.
    const TWIN_CAM: Self = Self {
        layout: ValveLayout::FOUR_VALVE,
        rocker_ratio: 1.0,
        cam_side_mass: 0.0,
        rollers: false,
        lift: 0.11,
        ports: Ports::PENT_ROOF,
    };
    /// The K series' plain twin-cam: the 2-litre four's valves through freer ports.
    const K: Self = Self {
        ports: FREE_PORTS,
        ..Self::TWIN_CAM
    };
    /// A modern turbo four's twin-cam: the 2-litre four's valves lifting further, through
    /// big-throated steep ports.
    const TURBO_TWIN_CAM: Self = Self {
        lift: 0.117,
        ports: RACY_PORTS,
        ..Self::TWIN_CAM
    };
    /// The modern turbo twin-cam's lift through sporting ports (the intakes a little
    /// narrower than the valves): a big-bore turbo six's, its charge fast enough to burn
    /// in time.
    const SPORT_TURBO_TWIN_CAM: Self = Self {
        ports: SPORT_PORTS,
        ..Self::TURBO_TWIN_CAM
    };
    /// One cam in the block, hydraulic roller lifters and long pushrods to 1.6:1 rockers
    /// over two big valves.
    const PUSHROD: Self = Self {
        layout: ValveLayout::PUSHROD,
        rocker_ratio: 1.6,
        cam_side_mass: 0.2,
        rollers: true,
        lift: 0.125,
        ports: PUSHROD_PORTS,
    };
}

/// The hardware of a block: the 2-litre four's cylinder scaled to the bore (masses with
/// its cube, forces with its square; a valve also with its diameter), the parts around
/// the cylinders sized by the displacement, and springs and rods for the redline.
fn block(b: Block) -> EngineHardware {
    let reference = EngineHardware::default();
    let (bore, stroke) = (b.bore / 1000.0, b.stroke / 1000.0);
    let scale = bore / reference.bore;
    let head = b.head;
    let valve = head.layout.intake_diameter / reference.valvetrain.intake_diameter;
    let cam = CamProfile {
        intake_duration: b.duration,
        exhaust_duration: b.duration,
        lobe_separation: b.separation,
        lift: round_to(head.lift * bore, 1e-4),
    };
    let mut hardware = EngineHardware {
        name: String::new(),
        cylinders: b.cylinders,
        bore,
        stroke,
        rod_length: round_to(1.66 * stroke, 1e-3),
        compression_ratio: b.compression,
        bottom_end: BottomEnd {
            piston_mass: round_to(0.42 * maths::powi(scale, 3), 1e-3),
            rod_mass: round_to(0.6 * scale * scale * stroke / reference.stroke, 1e-3),
            rod_strength: 0.0,
            piston_toughness: 1.0,
            piston_speed: PISTON_SPEED,
        },
        head_gasket: reference.head_gasket,
        cams: std::iter::once(cam)
            .chain(b.high.map(|(duration, separation, lift)| CamProfile {
                intake_duration: duration,
                exhaust_duration: duration,
                lobe_separation: separation,
                lift: round_to(cam.lift * lift, 1e-4),
            }))
            .collect(),
        intake_phasing: b.phaser,
        exhaust_phasing: b.exhaust_phaser,
        intake_timing: 0.0,
        exhaust_timing: 0.0,
        valves: ValveTrain {
            seat_force: reference.valves.seat_force * scale * scale,
            rate: reference.valves.rate * scale,
            mass: round_to(reference.valves.mass * maths::powi(scale, 3) * valve, 1e-3),
            rocker_ratio: head.rocker_ratio,
            cam_side_mass: head.cam_side_mass,
            rollers: head.rollers,
        },
        valvetrain: head.layout,
        ports: head.ports.with_shroud(b.shroud),
        intake: reference.intake,
        turbo: None,
        turbos: 0,
        supercharger: None,
        intercooler: None,
        exhaust: reference.exhaust,
        wideband: false,
        cooling: reference.cooling,
        inertia: b.inertia,
        carburettor: None,
        // (The preset fits its injectors.)
        injectors: None,
        knock_sensor: false,
        egt_probe: false,
    };
    let size = relative_size(&hardware);
    let (intake, exhaust, cooling) = (reference.intake, reference.exhaust, reference.cooling);
    hardware.intake = Intake {
        filter_area: intake.filter_area * size,
        throttle_diameter: round_to(intake.throttle_diameter * size.sqrt(), 1e-3),
        idle_valve_area: intake.idle_valve_area * size,
        runner_length: b.runner / 1000.0,
        plenum_volume: intake.plenum_volume * size,
        tract_volume: intake.tract_volume * size,
    };
    hardware.exhaust = Exhaust {
        // The factory manifold's, once the family's manifolds are known
        // (`with_factory_manifolds`).
        manifold: exhaust.manifold,
        pipe_area: exhaust.pipe_area * size,
        cat_area: exhaust.cat_area.map(|area| area * size),
        silencer_area: exhaust.silencer_area.map(|area| area * size),
    };
    hardware.cooling = Cooling {
        radiator_area: cooling.radiator_area * size,
        coolant_capacity: cooling.coolant_capacity * (0.4 + 0.6 * size),
        oil_capacity: cooling.oil_capacity * (0.4 + 0.6 * size),
        ..cooling
    };
    made_for(&mut hardware, b.redline);
    hardware
}

/// Fits valve springs that keep the valves on the (wildest) cam a little past `redline`,
/// and rods that take the pull there with their margin (and the push of the gas, like the
/// 2-litre four's, if that needs more).
fn made_for(hardware: &mut EngineHardware, redline: f32) {
    let cam = hardware.cams[hardware.cams.len() - 1];
    let float = (redline + 60.0) / FLOAT_MARGIN;
    let stiffer = maths::powi(float / hardware.valves.float_rpm(&cam), 2);
    hardware.valves.seat_force = (hardware.valves.seat_force * stiffer).round();
    hardware.valves.rate = round_to(hardware.valves.rate * stiffer, 100.0);
    let omega = 1.09 * redline * 2.0 * PI / 60.0;
    let pull = hardware.rod_pull(omega) / ROD_MARGIN;
    let reference = EngineHardware::default();
    let push = reference.bottom_end.rod_strength * maths::powi(hardware.bore / reference.bore, 2);
    hardware.bottom_end.rod_strength = round_to(pull.max(push), 100.0);
}

fn version(
    code: &str,
    name: &str,
    block: fn() -> EngineHardware,
    preset: fn(&mut Preset),
) -> Version {
    let mut parts = Preset::stock(&super::parts::slots());
    preset(&mut parts);
    Version {
        code: code.into(),
        name: name.into(),
        block: block(),
        preset: parts,
        octane: PUMP_OCTANE,
    }
}

fn none(_: &mut Preset) {}

/// The centrifugal supercharger's place in its slot (`catalogue::CENTRIFUGAL`).
const CENTRIFUGAL_PART: usize = 1;

/// The T16T's turbo (its place among the turbos) and its wastegate's boost (bar).
const T16T_TURBO: usize = 2;
const T16T_BOOST: f32 = 1.0;

/// The K20R's block at `compression`: a head with big valves and ports that flow under a
/// mild cam (phased on the intake) and a wild one with far more lift switched in from the
/// middle up (about 5500 rpm), for a long cast 4-2-1 manifold: it revs. (Its runners hold
/// the top end to the table's power, and leave shorter ones to the swaps.)
fn k_r_block(compression: f32) -> EngineHardware {
    block(Block {
        cylinders: 4,
        bore: 86.0,
        stroke: 86.0,
        compression,
        duration: 224.0,
        separation: 112.0,
        high: Some((236.0, 110.0, 1.3)),
        phaser: 50.0,
        exhaust_phaser: 0.0,
        redline: 8600.0,
        runner: 350.0,
        inertia: 0.12,
        shroud: 0.0,
        head: Head::K_R,
    })
}

/// A manifold: its id and name, primaries (mm) into `branches` collectors, or into as many
/// turbine inlets (`mounts`), made as `made`.
fn manifold(
    id: &str,
    name: &str,
    primary: f32,
    branches: u32,
    mounts: bool,
    made: Made,
) -> ManifoldDef {
    ManifoldDef {
        id: id.into(),
        name: name.into(),
        manifold: Manifold {
            primary_length: primary / 1000.0,
            collector: if mounts {
                Collector::Turbine
            } else {
                Collector::Tuned
            },
            branches,
            made,
        },
        mounts,
    }
}

/// The B16R's cast 4-2-1 manifold's primaries (mm).
const B_R_HEADER: f32 = 850.0;

/// The B series' manifolds: the cast 4-into-1 (its primaries the B16's and B20's headers),
/// short and long-tube headers, a turbo manifold (the turbo where the cast one's collector
/// is), and the B16R's longer cast 4-2-1.
fn b_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "b.manifold.stock",
            "Stock cast 4-into-1 manifold",
            700.0,
            1,
            false,
            Cast,
        ),
        manifold(
            "b.headers.short",
            "Short 4-into-1 headers",
            390.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "b.headers.long-tube",
            "Long-tube 4-2-1 headers",
            960.0,
            1,
            false,
            Tubes,
        ),
        manifold("b.manifold.turbo", "Turbo manifold", 700.0, 1, true, Cast),
        manifold(
            "b.manifold.4-2-1",
            "Stock cast 4-2-1 manifold",
            B_R_HEADER,
            1,
            false,
            CastPaired,
        ),
    ]
}

/// The K20R's cast 4-2-1 manifold's primaries (mm).
const K_R_HEADER: f32 = 850.0;

/// The K series' cast manifold's primaries (mm), its fixed mild cams (duration, lobe
/// separation).
const K_HEADER: f32 = 650.0;
const K_DURATION: f32 = 236.0;
const K_SEPARATION: f32 = 112.0;

/// The K series' manifolds, as the B series': the cast 4-into-1, short and long-tube
/// headers, a turbo manifold, and the K20R's cast 4-2-1.
fn k_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "k.manifold.stock",
            "Stock cast 4-into-1 manifold",
            K_HEADER,
            1,
            false,
            Cast,
        ),
        manifold(
            "k.headers.short",
            "Short 4-into-1 headers",
            390.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "k.headers.long-tube",
            "Long-tube 4-2-1 headers",
            960.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "k.manifold.turbo",
            "Turbo manifold",
            K_HEADER,
            1,
            true,
            Cast,
        ),
        manifold(
            "k.manifold.4-2-1",
            "Stock cast 4-2-1 manifold",
            K_R_HEADER,
            1,
            false,
            CastPaired,
        ),
    ]
}

/// The D series' factory manifold's primaries (mm): short, cast with the turbo's flange.
const D_HEADER: f32 = 350.0;

/// The D series' manifolds: the factory's cast one with its turbo mount, a tubular turbo
/// manifold with longer primaries, and long-tube headers for a build without a turbo.
fn d_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "d.manifold.turbo",
            "Stock cast turbo manifold",
            D_HEADER,
            1,
            true,
            Cast,
        ),
        manifold(
            "d.manifold.turbo-tubes",
            "Tubular turbo manifold",
            600.0,
            1,
            true,
            Tubes,
        ),
        manifold(
            "d.headers.long-tube",
            "Long-tube 4-2-1 headers",
            900.0,
            1,
            false,
            Tubes,
        ),
    ]
}

/// The H series' manifolds, a pair (one per bank): the factory's cast ones, long-tube
/// headers, and cast turbo manifolds with a turbo on each bank.
fn h_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "h.manifolds.stock",
            "Stock cast manifolds (pair)",
            450.0,
            2,
            false,
            Cast,
        ),
        manifold(
            "h.headers.long-tube",
            "Long-tube headers (pair)",
            800.0,
            2,
            false,
            Tubes,
        ),
        manifold(
            "h.manifolds.turbo",
            "Turbo manifolds (pair)",
            450.0,
            2,
            true,
            Cast,
        ),
    ]
}

/// The F series' cam (duration, lobe separation) and intake runners (mm).
const F_DURATION: f32 = 290.0;
const F_SEPARATION: f32 = 134.0;
const F_RUNNER: f32 = 510.0;

/// The F series' manifolds, a pair (one per bank): the factory's short cast logs, and
/// tube headers.
fn f_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "f.manifolds.stock",
            "Stock cast manifolds (pair)",
            350.0,
            2,
            false,
            Cast,
        ),
        manifold(
            "f.headers.tube",
            "Tube headers (pair)",
            760.0,
            2,
            false,
            Tubes,
        ),
    ]
}

/// The N series' cam (duration, lobe separation), intake runners (mm) and
/// factory manifold's primaries (mm).
const N_DURATION: f32 = 256.0;
const N_SEPARATION: f32 = 130.0;
const N_RUNNER: f32 = 400.0;
const N_HEADER: f32 = 650.0;

/// The N series' manifolds, as the B series': the cast 4-into-1, short and long-tube
/// headers and a turbo manifold.
fn n_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "n.manifold.stock",
            "Stock cast 4-into-1 manifold",
            N_HEADER,
            1,
            false,
            Cast,
        ),
        manifold(
            "n.headers.short",
            "Short 4-into-1 headers",
            390.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "n.headers.long-tube",
            "Long-tube 4-2-1 headers",
            960.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "n.manifold.turbo",
            "Turbo manifold",
            N_HEADER,
            1,
            true,
            Cast,
        ),
    ]
}

/// The T series' factory manifold's primaries (mm), its turbo manifold's (short, cast with
/// the turbo's flange), and the pattern of its bellhousing.
const T_HEADER: f32 = 550.0;
const T_TURBO_HEADER: f32 = 350.0;
pub(super) const T_BELLHOUSING: &str = "T-series";

/// The T series' manifolds: the cast 3-into-1, short and long-tube headers and the turbo
/// manifold (the T16T's from the factory).
fn t_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "t.manifold.stock",
            "Stock cast 3-into-1 manifold",
            T_HEADER,
            1,
            false,
            Cast,
        ),
        manifold(
            "t.headers.short",
            "Short 3-into-1 headers",
            390.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "t.headers.long-tube",
            "Long-tube 3-into-1 headers",
            900.0,
            1,
            false,
            Tubes,
        ),
        manifold(
            "t.manifold.turbo",
            "Turbo manifold",
            T_TURBO_HEADER,
            1,
            true,
            Cast,
        ),
    ]
}

/// The S series' bellhousing pattern, and the fuel its engines are made for (RON; user's
/// decision: they need it, and the cars come filled with it).
pub(super) const S_BELLHOUSING: &str = "S-series";
const S_OCTANE: f32 = 98.0;

/// The S series' manifolds, a pair (one per bank, the primaries running back under the
/// heads): the factory's cast ones, long-tube headers (the 4.0's from the factory: the
/// long primaries make its top end), and cast turbo manifolds with a turbo on each bank
/// (the 3.7 TT's).
fn s_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "s.manifolds.stock",
            "Stock cast manifolds (pair)",
            450.0,
            2,
            false,
            Cast,
        ),
        manifold(
            "s.headers.long-tube",
            "Long-tube headers (pair)",
            1000.0,
            2,
            false,
            Tubes,
        ),
        manifold(
            "s.manifolds.turbo",
            "Turbo manifolds (pair)",
            400.0,
            2,
            true,
            Cast,
        ),
    ]
}

/// The S series' 3.7 TT's turbos (their place among the turbos, one on each bank) and
/// their wastegate's boost (bar).
const S37T_TURBO: usize = 3;
const S37T_BOOST: f32 = 0.95;

/// A version made for `S_OCTANE`.
fn on_98(version: Version) -> Version {
    Version {
        octane: S_OCTANE,
        ..version
    }
}

/// The N series' bellhousing pattern: its own gearbox bolts to it, nothing else's.
pub(super) const N_BELLHOUSING: &str = "N-series";

/// The F series' bellhousing pattern: its own gearboxes bolt to it, nothing else's.
pub(super) const F_BELLHOUSING: &str = "F-series";

/// The bellhousing pattern the D and H series share: a gearbox for one bolts to the other.
pub(super) const H_D_BELLHOUSING: &str = "H/D-series";

/// The R series' manifolds, a pair (one per bank) but for the 10-into-1, whose primaries
/// cross over the valley from the far bank to one big turbo.
fn r_manifolds() -> Vec<ManifoldDef> {
    use Made::*;
    vec![
        manifold(
            "r.manifolds.stock",
            "Stock cast manifolds (pair)",
            500.0,
            2,
            false,
            Cast,
        ),
        manifold(
            "r.headers.long-tube",
            "Long-tube headers (pair)",
            690.0,
            2,
            false,
            Tubes,
        ),
        manifold(
            "r.manifolds.turbo",
            "Turbo manifolds (pair)",
            500.0,
            2,
            true,
            Cast,
        ),
        manifold(
            "r.manifold.turbo-crossover",
            "10-into-1 turbo manifold (crossover)",
            900.0,
            1,
            true,
            Tubes,
        ),
    ]
}

/// The ECUs: a stock one for each factory version (locked on its factory tune, firing its
/// cylinders and switching or phasing its cams if it has them; for the sixties' engines a
/// carburettor and distributor, `CARBURETTED`), each version's preset fitting its own; and the programmable ones, for up to four cylinders and for up to
/// ten, both with cam control. A stock ECU is calibrated on the engine as the factory
/// builds it: the block with its preset's parts (a factory turbo, its intercooler and
/// boost), so `catalogue`'s families and slots must be in place.
pub fn ecus(catalogue: &mut Catalogue) -> Vec<EcuDef> {
    let shared: Shared = std::sync::Arc::new(catalogue.clone());
    let mut ecus = Vec::new();
    for (f, family) in catalogue.families.iter_mut().enumerate() {
        for (v, version) in family.versions.iter_mut().enumerate() {
            let hardware = Parts::of_version(&shared, f, v).hardware();
            let carburettor = CARBURETTED.contains(&version.code.as_str());
            let model = EcuModel {
                cylinders: hardware.cylinders,
                switching: hardware.cams.len() > 1,
                phasers: hardware.intake_phasing > 0.0 || hardware.exhaust_phasing > 0.0,
                wideband: false,
                locked: true,
                carburettor,
                // It listens to the knock sensor its engine comes with.
                knock: hardware.knock_sensor && !carburettor,
                // A turbo engine's guards its turbine, should an EGT probe be fitted.
                egt: hardware.turbo.is_some() && !carburettor,
            };
            let maps = EngineMaps::for_hardware(&hardware);
            // (A carburettor's tune is the injected engine's: it keeps only its idle
            // speed and rev limit, and it's what a programmable ECU fitted in its place
            // starts from.)
            let tune = Ecu::calibrated(&hardware, &maps, version.octane, model);
            version.preset.ecu = ecus.len();
            let name = if carburettor {
                format!("{} carburettor and distributor", version.code)
            } else {
                format!("{} ECU", version.code)
            };
            ecus.push(EcuDef {
                id: format!("ecu.{}", version.code.to_lowercase()),
                name,
                model,
                factory: Some(version.code.clone()),
                tune: Some(tune),
            });
        }
    }
    let programmable = |id: &str, name: &str, model| EcuDef {
        id: id.into(),
        name: name.into(),
        model,
        factory: None,
        tune: None,
    };
    ecus.push(programmable(
        "ecu.programmable-4",
        "Programmable ECU (4 cylinders)",
        EcuModel {
            cylinders: 4,
            ..EcuModel::PROGRAMMABLE
        },
    ));
    ecus.push(programmable(
        "ecu.programmable-10",
        "Programmable ECU (up to 10 cylinders)",
        EcuModel {
            cylinders: 10,
            ..EcuModel::PROGRAMMABLE
        },
    ));
    // The sixties V8s' way to injection: a throttle body and injectors on the intake in
    // place of the carburettor, run by a programmable ECU (the restomod).
    ecus.push(programmable(
        "ecu.efi-8",
        "Fuel injection conversion, programmable ECU (8 cylinders)",
        EcuModel {
            cylinders: 8,
            ..EcuModel::PROGRAMMABLE
        },
    ));
    ecus
}

/// The factory versions fed by a carburettor and fired by a distributor (their stock
/// "ECU" is that, `EcuModel::carburettor`): the sixties' engines.
const CARBURETTED: [&str; 1] = ["F47"];

/// Every version's block given its factory manifold.
fn with_factory_manifolds(mut family: Family) -> Family {
    for version in &mut family.versions {
        version.block.exhaust.manifold = family.manifolds[version.preset.manifold].manifold;
    }
    family
}

/// Every version's factory head made one of its family's heads (`<code>.head`), and the
/// version's preset fitting it.
fn with_heads(mut family: Family) -> Family {
    family.heads = (family.versions.iter())
        .map(|version| {
            let id = format!("{}.head", version.code.to_lowercase());
            let name = format!("{} cylinder head", version.code);
            HeadDef::of(&id, &name, &version.block)
        })
        .collect();
    for (v, version) in family.versions.iter_mut().enumerate() {
        version.preset.head = v;
    }
    family
}

/// Every version's preset fitting its factory injectors (`FACTORY_INJECTORS`; none for a
/// carburetted one) and, on those in `KNOCK_SENSED`, a knock sensor.
fn with_injectors(mut family: Family) -> Family {
    for version in &mut family.versions {
        version.preset.chosen[INJECTORS] = injectors_part(&version.code);
        version.preset.chosen[KNOCK_SENSOR] =
            usize::from(KNOCK_SENSED.contains(&version.code.as_str()));
    }
    family
}

/// Every version's preset without a diverter valve where the factory fits no turbo: "None"
/// in that slot, not a stock part that would do nothing. (An intercooler's slot holds
/// "None" unless the preset fits one.)
fn without_forced_induction_parts(mut family: Family) -> Family {
    for version in &mut family.versions {
        let chosen = &mut version.preset.chosen;
        if chosen[TURBO] == 0 {
            chosen[DIVERTER] = NO_DIVERTER;
        }
    }
    family
}

/// Every version's preset fitting the radiator nearest its block's own (`radiator_part`):
/// the block is made with one sized for its displacement.
fn with_radiators(mut family: Family) -> Family {
    for version in &mut family.versions {
        version.preset.chosen[RADIATOR] = radiator_part(version.block.cooling.radiator_area);
    }
    family
}

pub fn families() -> Vec<Family> {
    [
        Family {
            name: "B-series four".into(),
            about: "A small four: light, simple and willing".into(),
            layout: Layout::Inline4,
            length: 0.58,
            width: 0.58,
            height: 0.63,
            mass: 100.0,
            versions: vec![
                version(
                    "B16",
                    "1.6 SOHC four",
                    || {
                        block(Block {
                            cylinders: 4,
                            bore: 78.0,
                            stroke: 83.6,
                            compression: 9.4,
                            duration: 236.0,
                            separation: 112.0,
                            high: None,
                            phaser: 0.0,
                            exhaust_phaser: 0.0,
                            redline: 6300.0,
                            runner: 420.0,
                            inertia: 0.13,
                            shroud: 0.12,
                            head: Head::SINGLE_CAM,
                        })
                    },
                    none,
                ),
                version(
                    "B20",
                    "2.0 SOHC four",
                    || {
                        block(Block {
                            cylinders: 4,
                            bore: 84.0,
                            stroke: 89.0,
                            compression: 9.2,
                            duration: 240.0,
                            separation: 112.0,
                            high: None,
                            phaser: 0.0,
                            exhaust_phaser: 0.0,
                            redline: 6000.0,
                            runner: 440.0,
                            inertia: 0.15,
                            shroud: 0.1,
                            head: Head::SINGLE_CAM,
                        })
                    },
                    none,
                ),
                version(
                    "B16R",
                    "1.6 DOHC four",
                    || {
                        // Short and oversquare, big valves and ports that flow freely, a
                        // mild cam lifting little for the street (out of breath past about
                        // 6000 rpm) and a wild one with far more lift switched in from
                        // about 5500, and a long cast 4-2-1 manifold tuned for it: it revs.
                        block(Block {
                            cylinders: 4,
                            bore: 81.0,
                            stroke: 77.4,
                            compression: 10.4,
                            duration: 212.0,
                            separation: 112.0,
                            high: Some((236.0, 108.0, 1.8)),
                            phaser: 0.0,
                            exhaust_phaser: 0.0,
                            redline: 8200.0,
                            runner: 300.0,
                            inertia: 0.11,
                            shroud: 0.0,
                            head: Head::B_R,
                        })
                    },
                    // The cast 4-2-1 from the factory.
                    |preset| preset.manifold = 4,
                ),
            ],
            manifolds: b_manifolds(),
            heads: Vec::new(),
            bellhousing: "B-series".into(),
        },
        Family {
            name: "R-series V10".into(),
            about: "Eight litres in a low, wide V10 with pushrods: torque everywhere".into(),
            layout: Layout::OddFireV10,
            length: 0.86,
            width: 0.78,
            height: 0.60,
            mass: 300.0,
            versions: vec![version(
                "R80",
                "8.0 V10",
                || {
                    block(Block {
                        cylinders: 10,
                        bore: 101.6,
                        stroke: 98.6,
                        compression: 9.1,
                        // A long duration on a wide lobe separation: the intake
                        // closes late (the torque comes early and stays flat, as on
                        // the big American V10s), with little overlap (it idles low).
                        duration: 276.0,
                        separation: 130.0,
                        high: None,
                        phaser: 0.0,
                        exhaust_phaser: 0.0,
                        redline: 6000.0,
                        runner: 400.0,
                        inertia: 0.35,
                        shroud: 0.12,
                        head: Head::PUSHROD,
                    })
                },
                none,
            )],
            manifolds: r_manifolds(),
            heads: Vec::new(),
            bellhousing: "R-series".into(),
        },
        Family {
            name: "K-series four".into(),
            about: "A modern twin-cam four, square or long-stroke: strong everywhere".into(),
            layout: Layout::Inline4,
            length: 0.62,
            width: 0.62,
            height: 0.68,
            mass: 115.0,
            versions: vec![
                version(
                    "K20",
                    "2.0 DOHC four",
                    || {
                        // Square, mild fixed cams and long runners: torque low down and
                        // a modest top end.
                        block(Block {
                            cylinders: 4,
                            bore: 86.0,
                            stroke: 86.0,
                            compression: 9.8,
                            duration: K_DURATION,
                            separation: K_SEPARATION,
                            high: None,
                            phaser: 0.0,
                            exhaust_phaser: 0.0,
                            redline: 6900.0,
                            runner: 430.0,
                            inertia: 0.13,
                            shroud: 0.0,
                            head: Head::K,
                        })
                    },
                    none,
                ),
                version(
                    "K20R",
                    "2.0 DOHC four",
                    || k_r_block(11.5),
                    // The cast 4-2-1 from the factory.
                    |preset| preset.manifold = 4,
                ),
                version(
                    "K24",
                    "2.4 DOHC four",
                    || {
                        // Long-stroke: the K20's head on a taller block, rods made for
                        // its lower revs.
                        block(Block {
                            cylinders: 4,
                            bore: 87.0,
                            stroke: 99.0,
                            compression: 9.7,
                            duration: K_DURATION,
                            separation: K_SEPARATION,
                            high: None,
                            phaser: 0.0,
                            exhaust_phaser: 0.0,
                            redline: 6500.0,
                            runner: 450.0,
                            inertia: 0.15,
                            shroud: 0.0,
                            head: Head::K,
                        })
                    },
                    none,
                ),
                version(
                    "K20S",
                    "2.0 supercharged four",
                    // The K20R's block, head, cams and redline at 10.5:1 for its boost on
                    // 95 RON (11.5 and 10.0 made about the same torque without knocking:
                    // 10.5 keeps a margin on worse fuel; `a_supercharged_k20r_by_compression`).
                    || k_r_block(10.5),
                    // From the factory: the K20R's cast 4-2-1, the centrifugal
                    // supercharger beside it and the large intercooler.
                    |preset| {
                        preset.manifold = 4;
                        preset.chosen[SUPERCHARGER] = CENTRIFUGAL_PART;
                        preset.chosen[INTERCOOLER] = LARGE_INTERCOOLER;
                    },
                ),
            ],
            manifolds: k_manifolds(),
            heads: Vec::new(),
            bellhousing: "K-series".into(),
        },
        Family {
            name: "D-series turbo four".into(),
            about: "A modern turbocharged four: a big engine's torque from 2.3 litres".into(),
            layout: Layout::Inline4,
            length: 0.66,
            width: 0.62,
            height: 0.70,
            // 145 kg with its turbo and intercooler (`Family::built_mass`).
            mass: 127.0,
            versions: vec![version(
                "D23T",
                "2.3 turbo four",
                || {
                    // Long-stroke, low compression for its boost, a twin-cam head phased
                    // on both cams, long runners for the low end, and a turbo on a short
                    // cast manifold from the factory.
                    block(Block {
                        cylinders: 4,
                        bore: 87.5,
                        stroke: 94.0,
                        compression: 9.5,
                        duration: 240.0,
                        separation: 112.0,
                        high: None,
                        phaser: 40.0,
                        exhaust_phaser: 40.0,
                        redline: 6500.0,
                        runner: 400.0,
                        inertia: 0.14,
                        shroud: 0.0,
                        head: Head::TURBO_TWIN_CAM,
                    })
                },
                // From the factory: the 53 mm turbo on its cast manifold's mount, the
                // large intercooler, the wastegate at 1.0 bar. (More boost knocks more on
                // 95 RON at 9.5:1 and makes no more torque here; a smaller turbo spools
                // earlier but hunts. See the catalogue's reference, "The D and H
                // families".)
                |preset| {
                    preset.manifold = 0;
                    preset.chosen[TURBO] = 3;
                    preset.chosen[INTERCOOLER] = LARGE_INTERCOOLER;
                    preset.boost = 1.0;
                },
            )],
            manifolds: d_manifolds(),
            heads: Vec::new(),
            bellhousing: H_D_BELLHOUSING.into(),
        },
        Family {
            name: "H-series V8".into(),
            about: "Five litres of twin-cam V8, square and high-revving: it pulls and it sings"
                .into(),
            layout: Layout::V8,
            length: 0.70,
            width: 0.80,
            height: 0.70,
            mass: 200.0,
            versions: vec![version(
                "H50",
                "5.0 DOHC V8",
                || {
                    // Square, high compression, big valves under two phased cams, short
                    // runners: it revs.
                    block(Block {
                        cylinders: 8,
                        bore: 93.0,
                        stroke: 92.7,
                        compression: 12.0,
                        duration: 244.0,
                        separation: 112.0,
                        high: None,
                        phaser: 50.0,
                        exhaust_phaser: 50.0,
                        redline: 7500.0,
                        runner: 420.0,
                        inertia: 0.25,
                        shroud: 0.0,
                        head: Head::BIG_VALVES,
                    })
                },
                none,
            )],
            manifolds: h_manifolds(),
            heads: Vec::new(),
            bellhousing: H_D_BELLHOUSING.into(),
        },
        Family {
            name: "F-series V8".into(),
            about: "A sixties small-block V8: pushrods, two valves and a four-barrel, torque \
                    from idle and a lazy rumble"
                .into(),
            layout: Layout::V8,
            length: 0.70,
            width: 0.66,
            height: 0.72,
            mass: 215.0,
            versions: vec![version(
                "F47",
                "4.7 V8",
                || {
                    // Oversquare and short-stroke, a mild hydraulic cam on flat tappets, a
                    // small-valve head that runs out of breath early, a dual-plane
                    // intake's long runners: the torque low down, the power done by 5000.
                    block(Block {
                        cylinders: 8,
                        bore: 101.6,
                        stroke: 72.9,
                        compression: 10.0,
                        duration: F_DURATION,
                        separation: F_SEPARATION,
                        high: None,
                        phaser: 0.0,
                        exhaust_phaser: 0.0,
                        redline: 5800.0,
                        runner: F_RUNNER,
                        inertia: 0.28,
                        shroud: 0.4,
                        head: Head::SMALL_PUSHROD,
                    })
                },
                none,
            )],
            manifolds: f_manifolds(),
            heads: Vec::new(),
            bellhousing: F_BELLHOUSING.into(),
        },
        Family {
            name: "N-series four".into(),
            about: "A small twin-cam four made to sit along a light roadster's nose: eager \
                    to rev, light on torque"
                .into(),
            layout: Layout::Inline4,
            length: 0.6,
            width: 0.6,
            height: 0.66,
            mass: 108.0,
            versions: vec![version(
                "N16",
                "1.6 DOHC four",
                || {
                    // Long-stroke for a twin-cam, four small valves under mild fixed cams
                    // and long runners: it pulls evenly and keeps going to 7000, without
                    // much torque anywhere.
                    block(Block {
                        cylinders: 4,
                        bore: 78.0,
                        stroke: 83.6,
                        compression: 9.4,
                        duration: N_DURATION,
                        separation: N_SEPARATION,
                        high: None,
                        phaser: 0.0,
                        exhaust_phaser: 0.0,
                        redline: 7200.0,
                        runner: N_RUNNER,
                        inertia: 0.11,
                        shroud: 0.0,
                        head: Head::TWIN_CAM,
                    })
                },
                none,
            )],
            manifolds: n_manifolds(),
            heads: Vec::new(),
            bellhousing: N_BELLHOUSING.into(),
        },
        Family {
            name: "T-series triple".into(),
            about: "A modern twin-cam three-cylinder, short and light: thrifty without a \
                    turbo, fierce with one"
                .into(),
            layout: Layout::Inline3,
            length: 0.5,
            width: 0.6,
            height: 0.66,
            mass: 88.0,
            versions: vec![
                version(
                    "T15",
                    "1.5 DOHC triple",
                    || {
                        // Long-stroke, high compression, mild cams (the intake's phased)
                        // and long runners: an even pull, done by 6600.
                        block(Block {
                            cylinders: 3,
                            bore: 80.5,
                            stroke: 97.6,
                            compression: 10.5,
                            duration: 240.0,
                            separation: 112.0,
                            high: None,
                            phaser: 40.0,
                            exhaust_phaser: 0.0,
                            redline: 6800.0,
                            runner: 400.0,
                            inertia: 0.12,
                            shroud: 0.06,
                            head: Head::BIG_VALVES,
                        })
                    },
                    none,
                ),
                version(
                    "T16T",
                    "1.6 turbo triple",
                    || {
                        // Nearly square with big bores, low compression for its boost, a
                        // twin-cam head phased on both cams and a turbo on a short cast
                        // manifold from the factory.
                        block(Block {
                            cylinders: 3,
                            bore: 87.5,
                            stroke: 89.7,
                            compression: 9.0,
                            duration: 240.0,
                            separation: 112.0,
                            high: None,
                            phaser: 40.0,
                            exhaust_phaser: 40.0,
                            redline: 7000.0,
                            runner: 380.0,
                            inertia: 0.13,
                            shroud: 0.0,
                            head: Head::TURBO_TWIN_CAM,
                        })
                    },
                    // From the factory: the turbo on its manifold's mount, the large
                    // intercooler, the wastegate's boost. (More boost or a lower
                    // compression made no more on 95 RON: it is knock-limited, as the
                    // D23T; the next turbo up spools 1200 rpm later for no more power.)
                    |preset| {
                        preset.manifold = 3;
                        preset.chosen[TURBO] = T16T_TURBO;
                        preset.chosen[INTERCOOLER] = LARGE_INTERCOOLER;
                        preset.boost = T16T_BOOST;
                    },
                ),
            ],
            manifolds: t_manifolds(),
            heads: Vec::new(),
            bellhousing: T_BELLHOUSING.into(),
        },
        Family {
            name: "S-series flat six".into(),
            about: "A twin-cam flat six made to hang behind a sports car's rear axle: low, \
                    short and wide, all of them on 98 RON"
                .into(),
            layout: Layout::Flat6,
            length: 0.64,
            width: 0.88,
            height: 0.56,
            mass: 180.0,
            versions: vec![
                on_98(version(
                    "S36",
                    "3.6 DOHC flat six",
                    || {
                        // Oversquare, high compression for 98 RON, big valves under two
                        // cams (the intake's phased) and middling runners: strong all
                        // through, done by 7500.
                        block(Block {
                            cylinders: 6,
                            bore: 97.0,
                            stroke: 81.5,
                            compression: 12.0,
                            duration: 244.0,
                            separation: 112.0,
                            high: None,
                            phaser: 50.0,
                            exhaust_phaser: 0.0,
                            redline: 7500.0,
                            runner: 380.0,
                            inertia: 0.2,
                            shroud: 0.0,
                            head: Head::SPORT_BIG_VALVES,
                        })
                    },
                    none,
                )),
                on_98(version(
                    "S40",
                    "4.0 DOHC flat six",
                    || {
                        // Big bores on the same stroke, very high compression, a racing
                        // head's valves under a mild cam and a wild one switched in from
                        // the middle up, both phased, short runners and light internals:
                        // it revs to 9000.
                        block(Block {
                            cylinders: 6,
                            bore: 102.0,
                            stroke: 81.5,
                            compression: 13.3,
                            duration: 224.0,
                            separation: 112.0,
                            high: Some((250.0, 108.0, 1.25)),
                            phaser: 50.0,
                            exhaust_phaser: 30.0,
                            redline: 9000.0,
                            runner: 300.0,
                            inertia: 0.16,
                            shroud: 0.0,
                            head: Head::RACE_VALVES,
                        })
                    },
                    // From the factory: the long-tube headers, a sport filter, the
                    // biggest throttle and a free exhaust (a high-flow catalyst, the sport
                    // silencer, the big-bore pipe), which it needs high up.
                    |preset| {
                        preset.manifold = 1;
                        preset.chosen[AIR_FILTER] = 1;
                        preset.chosen[THROTTLE_BODY] = 2;
                        preset.chosen[EXHAUST[0]] = 1;
                        preset.chosen[EXHAUST[1]] = 1;
                        preset.chosen[EXHAUST[2]] = 1;
                    },
                )),
                on_98(version(
                    "S37T",
                    "3.7 twin-turbo flat six",
                    || {
                        // The 4.0's bores on a shorter stroke, low compression for its
                        // boost, both cams phased.
                        block(Block {
                            cylinders: 6,
                            bore: 102.0,
                            stroke: 75.5,
                            compression: 9.0,
                            duration: 240.0,
                            separation: 112.0,
                            high: None,
                            phaser: 50.0,
                            exhaust_phaser: 40.0,
                            redline: 7200.0,
                            runner: 350.0,
                            inertia: 0.2,
                            shroud: 0.0,
                            head: Head::SPORT_TURBO_TWIN_CAM,
                        })
                    },
                    // From the factory: a turbo on each bank's cast manifold, the large
                    // intercooler, the wastegates' boost.
                    |preset| {
                        preset.manifold = 2;
                        preset.chosen[TURBO] = S37T_TURBO;
                        preset.chosen[INTERCOOLER] = LARGE_INTERCOOLER;
                        preset.boost = S37T_BOOST;
                    },
                )),
            ],
            manifolds: s_manifolds(),
            heads: Vec::new(),
            bellhousing: S_BELLHOUSING.into(),
        },
    ]
    .into_iter()
    .map(with_factory_manifolds)
    .map(with_heads)
    .map(with_injectors)
    .map(without_forced_induction_parts)
    .map(with_radiators)
    .collect()
}

#[cfg(test)]
mod tests {
    use crate::catalogue::{TURBO, builtin};

    #[test]
    fn blocks_are_what_they_say() {
        let catalogue = builtin();
        assert_eq!(catalogue.families[0].versions[0].code, "B16");
        for family in &catalogue.families {
            for version in &family.versions {
                let hardware = &version.block;
                assert_eq!(
                    hardware.cylinders,
                    family.layout.cylinders(),
                    "{}",
                    version.code
                );
                // The code and the name give the displacement: "B16", "1.6 four".
                let litres = hardware.displacement() * 1e3;
                let digits: String = version.code.chars().filter(char::is_ascii_digit).collect();
                let coded = digits.parse::<f32>().unwrap() / 10.0;
                assert!(
                    (litres - coded).abs() < 0.06,
                    "{}: {litres} l",
                    version.code
                );
                assert!(
                    version.name.starts_with(&format!("{coded:.1} ")),
                    "{}",
                    version.name
                );
                let found = catalogue.find_engine(&version.code);
                assert_eq!(
                    found.map(|(f, _)| &catalogue.families[f].name),
                    Some(&family.name)
                );
            }
        }
    }

    /// Each version's block has its factory manifold, which has turbo mounts exactly when
    /// the factory fits a turbo (the D23T's).
    #[test]
    fn the_factory_manifolds_are_the_blocks_headers() {
        for family in &builtin().families {
            for version in &family.versions {
                let manifold = &family.manifolds[version.preset.manifold];
                let turbo = version.preset.chosen[TURBO] != 0;
                assert_eq!(manifold.mounts, turbo, "{}", version.code);
                assert_eq!(
                    manifold.manifold, version.block.exhaust.manifold,
                    "{}",
                    version.code
                );
            }
        }
    }

    /// The programmable ECUs switch cams and drive phasers, the 10 for up to ten
    /// cylinders (the V8s' phasers and any switching cams), the fuel injection conversion for
    /// eight; the stock ones (and the carburettors) are locked.
    #[test]
    fn the_programmable_ecus_control_the_cams() {
        let catalogue = builtin();
        let programmable = [
            ("ecu.programmable-4", 4),
            ("ecu.programmable-10", 10),
            ("ecu.efi-8", 8),
        ];
        for (id, cylinders) in programmable {
            let ecu = (catalogue.ecus.iter()).find(|e| e.id == id).unwrap();
            let model = ecu.model;
            assert!(model.switching && model.phasers && model.wideband, "{id}");
            assert!(!model.locked && model.cylinders == cylinders, "{id}");
        }
        assert!((catalogue.ecus.iter()).all(|e| e.factory.is_none() || e.model.locked));
    }

    #[test]
    fn springs_and_rods_are_made_for_the_redline() {
        for family in &builtin().families {
            for version in &family.versions {
                let hardware = &version.block;
                let redline = hardware.redline();
                assert!(
                    (5800.0..=9000.0).contains(&redline) && redline % 100.0 == 0.0,
                    "{}: {redline} rpm",
                    version.code
                );
                // The valves float before the rods are in danger, and a naturally
                // aspirated full load is far from buckling them.
                let load = hardware.rod_load(redline, 80e5);
                assert!(load < 0.7, "{}: rod load {load}", version.code);
            }
        }
    }
}
