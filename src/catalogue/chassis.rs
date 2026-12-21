//! The built-in catalogue's chassis, gearboxes, clutches, suspension kits and paints.

use super::items::{BrakeDef, Layout, TrimSpec, brake, scaled_brakes};
use super::{AdapterDef, Clutch, Paint, Suspension};
use crate::body::Body;
use crate::cargo::{Area, Hold};
use crate::chassis::{
    Chassis, EngineBay, Gearbox, GearboxKind, Nose, Orientation, RollBars, Tunnel,
};
use crate::cluster::Dials;
use crate::items::Horn;
use crate::physics::drivetrain::{Automatic, SHAFTS};
use crate::physics::fuel::Tank;
use crate::physics::suspension::Linkage;
use crate::physics::tire::{CLASSIC, RACE, SPORT, STREET};
use crate::wheels::{Rim, TireSize, Wheel, WheelRoom};

pub fn clutches() -> Vec<Clutch> {
    let clutch = |name: &str, torque| Clutch {
        name: name.into(),
        torque,
    };
    vec![
        clutch("Stock", 1.0),
        clutch("Sport", 1.6),
        clutch("Race", 2.5),
    ]
}

/// The suspension kits. Their dampers (Claude's numbers, to tune by driving): rebound
/// half as stiff again as bump on the stock twin-tubes, more on the firmer kits; the knee
/// lower and the rate past it flatter the firmer the kit (stiff at the body's slow
/// motions, yet a kerb's strike comes through no harder); the track kit's coilovers
/// adjustable in clicks. Their bump rubbers (m of wheel travel before the hard stop, also
/// Claude's): the stock one long and soft; the lowered kits' shorter, so their dampers
/// keep the travel to the hard stop the lowering left, the rubber touching sooner from
/// the kit's ride height (stock 60 mm up, sport 50 mm at its perches' -25 mm, track 45 mm
/// at -40 mm) and stiffer for it.
pub fn suspensions() -> Vec<Suspension> {
    let kit = |name: &str,
               ride,
               damping,
               camber,
               reach,
               (rebound, knee, past_knee),
               adjustable,
               bumper| Suspension {
        name: name.into(),
        ride,
        damping,
        camber,
        reach,
        rebound,
        knee,
        past_knee,
        adjustable,
        bumper,
    };
    vec![
        kit("Stock", 1.0, 1.0, 0.0, 0.5, (1.5, 0.12, 0.45), false, 0.06),
        kit("Sport", 1.2, 1.15, 0.8, 1.0, (1.7, 0.1, 0.4), false, 0.045),
        kit("Track", 1.45, 1.3, 1.8, 2.0, (2.0, 0.08, 0.35), true, 0.035),
    ]
}

/// The paint shops' first, then the dull ones cars leave the factory in (one per
/// chassis, so there's a reason to go to a paint shop).
pub fn paints() -> Vec<Paint> {
    let shop = [
        ("Signal red", [0.80, 0.10, 0.08]),
        ("Racing blue", [0.10, 0.28, 0.75]),
        ("Sunflower", [0.95, 0.72, 0.08]),
        ("Glacier white", [0.90, 0.90, 0.88]),
        ("Graphite", [0.20, 0.21, 0.23]),
        ("Silver", [0.62, 0.64, 0.67]),
        ("Forest green", [0.08, 0.32, 0.18]),
        ("Tangerine", [0.92, 0.42, 0.08]),
        ("Black", [0.04, 0.04, 0.05]),
        ("Sky blue", [0.40, 0.66, 0.86]),
    ];
    let factory = [
        ("Pale beige", [0.76, 0.71, 0.60]),
        ("Putty", [0.62, 0.60, 0.54]),
        ("Faded olive", [0.42, 0.43, 0.32]),
        ("Primer grey", [0.47, 0.48, 0.47]),
        ("Mushroom", [0.55, 0.50, 0.45]),
        ("Off-white", [0.80, 0.79, 0.74]),
        ("Mud brown", [0.36, 0.29, 0.22]),
        ("Slate", [0.33, 0.36, 0.39]),
        ("Dull navy", [0.18, 0.21, 0.30]),
        ("Dove grey", [0.66, 0.66, 0.64]),
        ("Khaki", [0.58, 0.53, 0.40]),
        ("Oxide red", [0.45, 0.22, 0.18]),
    ];
    let paint = |shop: bool| {
        move |(name, color): (&str, [f32; 3])| Paint {
            name: name.into(),
            color,
            shop,
        }
    };
    (shop.into_iter().map(paint(true)))
        .chain(factory.into_iter().map(paint(false)))
        .collect()
}

/// Anti-roll bars of `sizes` (mm), the factory's at `factory` in them, and a 20 mm one
/// giving the axle `rate` (N·m per degree of roll).
fn bars(sizes: &[u8], factory: usize, rate: f32) -> RollBars {
    RollBars {
        sizes: sizes.to_vec(),
        factory,
        rate,
    }
}

/// The codes of engines.
fn codes(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|code| code.to_string()).collect()
}

pub fn gearboxes() -> Vec<Gearbox> {
    vec![
        Gearbox {
            name: "5-speed (transverse)".into(),
            kind: GearboxKind::Transverse,
            bellhousing: "B-series".into(),
            transfer: false,
            gears: vec![3.55, 1.95, 1.31, 0.97, 0.78],
            reverse: 3.4,
            mass: 35.0,
            clutch_torque: 200.0,
            torque: 200.0,
            shift_time: 0.28,
            engage_time: 0.16,
            dogs: false,
            automatic: None,
        },
        Gearbox {
            name: "6-speed close-ratio (transverse)".into(),
            kind: GearboxKind::Transverse,
            bellhousing: "B-series".into(),
            transfer: false,
            gears: vec![3.3, 2.05, 1.48, 1.14, 0.92, 0.76],
            reverse: 3.3,
            mass: 42.0,
            clutch_torque: 380.0,
            torque: 360.0,
            shift_time: 0.22,
            engage_time: 0.15,
            dogs: false,
            automatic: None,
        },
        // Behind a big longitudinal engine: long ratios, two overdrives, made for torque.
        Gearbox {
            name: "6-speed heavy duty (inline)".into(),
            kind: GearboxKind::Inline,
            bellhousing: "R-series".into(),
            transfer: false,
            gears: vec![2.66, 1.78, 1.3, 1.0, 0.74, 0.5],
            reverse: 2.9,
            mass: 60.0,
            clutch_torque: 720.0,
            torque: 700.0,
            shift_time: 0.28,
            engage_time: 0.16,
            dogs: false,
            automatic: None,
        },
        // The K series': close to the real cars' ratios (the hatch's 5-speed, the saloon's
        // with taller second and fifth, the box's short one, its all-wheel-drive version
        // with a transfer output, and the hot hatch's close 6-speed). The final drives are
        // the chassis'.
        k_gearbox(
            "K 5-speed (transverse)",
            &[3.27, 1.88, 1.21, 0.92, 0.74],
            38.0,
            250.0,
        ),
        k_gearbox(
            "K 5-speed long (transverse)",
            &[3.27, 1.77, 1.21, 0.92, 0.71],
            40.0,
            290.0,
        ),
        k_gearbox(
            "K 5-speed short (transverse)",
            &[3.53, 2.04, 1.39, 1.03, 0.78],
            40.0,
            290.0,
        ),
        Gearbox {
            transfer: true,
            ..k_gearbox(
                "K 5-speed AWD (transverse)",
                &[3.53, 2.04, 1.39, 1.03, 0.78],
                52.0,
                290.0,
            )
        },
        Gearbox {
            clutch_torque: 300.0,
            shift_time: 0.22,
            engage_time: 0.15,
            automatic: None,
            ..k_gearbox(
                "K 6-speed close-ratio (transverse)",
                &[3.27, 2.13, 1.52, 1.15, 0.92, 0.74],
                44.0,
                320.0,
            )
        },
        // The D and H series' (`H_D_BELLHOUSING`), for the modern 2+2 coupé: the real car's
        // ratios (its V8's), a tall sixth for cruising, made for the V8's torque with
        // margin (H50 ~558 N·m, D23T ~375).
        Gearbox {
            name: "6-speed (inline, H/D pattern)".into(),
            kind: GearboxKind::Inline,
            bellhousing: super::engines::H_D_BELLHOUSING.into(),
            transfer: false,
            gears: vec![3.66, 2.43, 1.69, 1.32, 1.0, 0.65],
            reverse: 3.2,
            mass: 55.0,
            clutch_torque: 620.0,
            torque: 600.0,
            shift_time: 0.24,
            engage_time: 0.15,
            dogs: false,
            automatic: None,
        },
        // The same bellhousing's automatic: the real 10-speed's ratios, a torque converter
        // stalling at about 2600 rpm behind the V8, its lock-up holding more than the
        // gears take. Heavier with its fluid. Its clutch torque means nothing (no clutch).
        Gearbox {
            name: "10-speed automatic (inline, H/D pattern)".into(),
            kind: GearboxKind::Inline,
            bellhousing: super::engines::H_D_BELLHOUSING.into(),
            transfer: false,
            gears: vec![4.70, 2.99, 2.15, 1.80, 1.52, 1.28, 1.00, 0.85, 0.69, 0.64],
            reverse: 4.87,
            mass: 95.0,
            clutch_torque: 800.0,
            torque: 800.0,
            shift_time: 0.25,
            engage_time: 0.0,
            dogs: false,
            automatic: Some(Automatic {
                capacity: 117.0,
                stall_ratio: 2.0,
                coupling: 0.87,
                lockup: 900.0,
                dual_clutch: false,
            }),
        },
        // The F series' (the sixties pony car's): a wide-ratio four-speed toploader, and a
        // three-speed automatic with a loose converter (stalling the F47 at about 2200
        // rpm) and no lock-up clutch, as they had then; slow, soft shifts.
        Gearbox {
            name: "4-speed (inline, F pattern)".into(),
            kind: GearboxKind::Inline,
            bellhousing: super::engines::F_BELLHOUSING.into(),
            transfer: false,
            gears: vec![2.78, 1.93, 1.36, 1.0],
            reverse: 2.78,
            mass: 45.0,
            clutch_torque: 450.0,
            torque: 500.0,
            shift_time: 0.32,
            engage_time: 0.18,
            dogs: false,
            automatic: None,
        },
        Gearbox {
            name: "3-speed automatic (inline, F pattern)".into(),
            kind: GearboxKind::Inline,
            bellhousing: super::engines::F_BELLHOUSING.into(),
            transfer: false,
            gears: vec![2.46, 1.46, 1.0],
            reverse: 2.2,
            mass: 70.0,
            clutch_torque: 500.0,
            torque: 500.0,
            shift_time: 0.45,
            engage_time: 0.0,
            dogs: false,
            automatic: Some(Automatic {
                capacity: 121.0,
                stall_ratio: 2.1,
                coupling: 0.85,
                lockup: 0.0,
                dual_clutch: false,
            }),
        },
        // The formula car's: behind the engine at the rear axle, the differential in it,
        // close ratios for a K revving to the limit, quick shifts (an H pattern with
        // synchros).
        Gearbox {
            name: "K 6-speed close-ratio (transaxle)".into(),
            kind: GearboxKind::Transaxle,
            bellhousing: "K-series".into(),
            transfer: false,
            gears: vec![2.69, 1.92, 1.55, 1.31, 1.13, 1.0],
            reverse: 2.9,
            mass: 38.0,
            clutch_torque: 330.0,
            torque: 320.0,
            shift_time: 0.08,
            engage_time: 0.06,
            dogs: false,
            automatic: None,
        },
        // The supercharged formula car's (the K20S's 286 N·m with the close-ratio's
        // margin): its ratios on straight-cut dogs without synchros, up a gear flat out on
        // an ignition cut and down blipped without the clutch, a multi-plate clutch only
        // for pulling away. Sold at shops, so the 2.0 takes it too.
        Gearbox {
            name: "K 6-speed dog (transaxle)".into(),
            kind: GearboxKind::Transaxle,
            bellhousing: "K-series".into(),
            transfer: false,
            gears: vec![2.69, 1.92, 1.55, 1.31, 1.13, 1.0],
            reverse: 2.9,
            mass: 38.0,
            clutch_torque: 420.0,
            torque: 400.0,
            shift_time: 0.05,
            engage_time: 0.06,
            dogs: true,
            automatic: None,
        },
        // The small roadster's (the N series'): the real car's close ratios, a short
        // throw, light; made for its 1.6's torque with a margin.
        Gearbox {
            name: "5-speed (inline, N pattern)".into(),
            kind: GearboxKind::Inline,
            bellhousing: super::engines::N_BELLHOUSING.into(),
            transfer: false,
            gears: vec![3.136, 1.888, 1.33, 1.0, 0.814],
            reverse: 3.76,
            mass: 30.0,
            clutch_torque: 200.0,
            torque: 200.0,
            shift_time: 0.22,
            engage_time: 0.15,
            dogs: false,
            automatic: None,
        },
        // The T series': the small hatch's light six-speed with wide ratios, made for the
        // 1.5's torque with a margin; and the hot one's, close ratios made for the turbo's
        // torque, with a transfer output to the rear axle.
        Gearbox {
            name: PIPIT_GEARBOX.into(),
            kind: GearboxKind::Transverse,
            bellhousing: super::engines::T_BELLHOUSING.into(),
            transfer: false,
            gears: vec![3.54, 1.91, 1.31, 1.03, 0.88, 0.74],
            reverse: 3.3,
            mass: 36.0,
            clutch_torque: 220.0,
            torque: 220.0,
            shift_time: 0.26,
            engage_time: 0.16,
            dogs: false,
            automatic: None,
        },
        Gearbox {
            name: PIPIT_AWD_GEARBOX.into(),
            kind: GearboxKind::Transverse,
            bellhousing: super::engines::T_BELLHOUSING.into(),
            transfer: true,
            gears: vec![3.54, 2.24, 1.54, 1.16, 0.93, 0.76],
            reverse: 3.3,
            mass: 72.0,
            clutch_torque: 400.0,
            torque: 400.0,
            shift_time: 0.22,
            engage_time: 0.15,
            dogs: false,
            automatic: None,
        },
        // The S series' manual transaxle: six speeds ahead of the flat six, made for its
        // torque with a margin.
        Gearbox {
            name: SHRIKE_GEARBOX.into(),
            kind: GearboxKind::Transaxle,
            bellhousing: super::engines::S_BELLHOUSING.into(),
            transfer: false,
            gears: vec![3.82, 2.26, 1.64, 1.29, 1.06, 0.88],
            reverse: 3.55,
            mass: 58.0,
            clutch_torque: 560.0,
            torque: 560.0,
            shift_time: 0.2,
            engage_time: 0.14,
            dogs: false,
            automatic: None,
        },
        // The S series' dual-clutch transaxles: eight speeds, the top two overdrives;
        // and the R's seven close ones, made for its revs. Wet clutches made for the
        // turbo's torque, shifting in a few hundredths.
        dual_clutch(
            SHRIKE_DCT,
            &[4.89, 3.17, 2.27, 1.72, 1.34, 1.05, 0.84, 0.65],
            72.0,
            750.0,
        ),
        dual_clutch(
            SHRIKE_R_DCT,
            &[3.75, 2.38, 1.72, 1.34, 1.11, 0.96, 0.84],
            66.0,
            600.0,
        ),
        // The TT's: the eight speeds with a transfer output forward, through the centre
        // coupling, to the front differential.
        Gearbox {
            transfer: true,
            ..dual_clutch(
                SHRIKE_AWD_DCT,
                &[4.89, 3.17, 2.27, 1.72, 1.34, 1.05, 0.84, 0.65],
                84.0,
                850.0,
            )
        },
    ]
}

/// A dual-clutch transaxle for the S series of these ratios, mass (kg) and torque rating
/// (N·m, its clutches' too).
fn dual_clutch(name: &str, gears: &[f32], mass: f32, torque: f32) -> Gearbox {
    Gearbox {
        name: name.into(),
        kind: GearboxKind::Transaxle,
        bellhousing: super::engines::S_BELLHOUSING.into(),
        transfer: false,
        gears: gears.to_vec(),
        reverse: 3.8,
        mass,
        clutch_torque: torque,
        torque,
        shift_time: 0.08,
        engage_time: 0.1,
        dogs: false,
        automatic: Some(Automatic {
            capacity: 1.0,
            stall_ratio: 1.0,
            coupling: 1.0,
            lockup: 0.0,
            dual_clutch: true,
        }),
    }
}

/// A transverse gearbox for the K series of these ratios, mass (kg) and torque rating
/// (N·m, its stock clutch's too).
fn k_gearbox(name: &str, gears: &[f32], mass: f32, torque: f32) -> Gearbox {
    Gearbox {
        name: name.into(),
        kind: GearboxKind::Transverse,
        bellhousing: "K-series".into(),
        transfer: false,
        gears: gears.to_vec(),
        reverse: 3.58,
        mass,
        clutch_torque: torque,
        torque,
        shift_time: 0.26,
        engage_time: 0.16,
        dogs: false,
        automatic: None,
    }
}

/// The adapter plates: a K-series four in front of the Merrow's inline gearbox (R series)
/// and the Linnet's (N series; the N gearbox's 200 N·m stays its limit, user's decision).
pub fn adapters() -> Vec<AdapterDef> {
    vec![
        AdapterDef {
            id: "adapter-plate.k-to-r".into(),
            name: "Adapter plate, K-series engine to R-series gearbox".into(),
            gearbox: "R-series".into(),
            engine: "K-series".into(),
            mass: 9.0,
        },
        AdapterDef {
            id: "adapter-plate.k-to-n".into(),
            name: "Adapter plate, K-series engine to N-series gearbox".into(),
            gearbox: super::engines::N_BELLHOUSING.into(),
            engine: "K-series".into(),
            mass: 9.0,
        },
    ]
}

pub const fn wheel(diameter: u8, rim_width: u8, width: u16, aspect: u8, compound: usize) -> Wheel {
    Wheel {
        rim: Rim {
            diameter,
            width: rim_width,
        },
        tire: TireSize {
            width,
            aspect,
            rim: diameter,
        },
        compound,
    }
}

/// The hot hatch (with its base engine, the B16), which the game starts with.
pub const DEFAULT_CHASSIS: usize = 0;

/// A car of the built-in catalogue: its chassis and what `items` makes its parts and
/// trims from. Everything the catalogue knows of one car by name is in its constructor
/// below; `cars` lists them in the chassis' places.
pub(super) struct Car {
    pub(super) chassis: Chassis,
    pub(super) layout: Layout,
    /// The horn it comes with (`Horn`'s part ids, `horn.<slug>`); some share a kind, the
    /// air horn is only ever swapped in. A formula car has no slot for one.
    pub(super) horn: Horn,
    /// The linkages its factory subframes have, front and rear (Claude's pick, after the
    /// user's example of a later hatch on MacPherson struts: the Tessel, like the real
    /// cars of its kind; the tall Bothy on trailing arms at the rear; the Harlow on
    /// struts in front, wishbones standing in for its real multi-link rear; the Corwin's
    /// live rear axle, the user's); the others double wishbones.
    pub(super) linkages: [Linkage; 2],
    /// What its stock front drive shafts, rear drive shafts and prop shaft take (N·m
    /// each): its factory engines with a margin (measured:
    /// `factory_cars_keep_their_shafts`). The rear ones (for an all-wheel-drive
    /// conversion) like the front ones, the prop shaft as strong for the rear axle's
    /// torque before its final drive.
    pub(super) shafts: [f32; SHAFTS],
    /// Whether an engine subframe is made for it (an aftermarket kit, like the real
    /// mid-engine swaps of front-drive hatches): the hatches and the saloon. Not the
    /// Bothy (its rear is the load floor under the tall tailgate, and it has all-wheel
    /// drive for traction) nor the Merrow (two seats, its engine behind the front axle
    /// already).
    pub(super) engine_subframe: bool,
    /// The wide-track subframes made for it, if any (`Wide`).
    pub(super) wide: Option<Wide>,
    /// Its brakes, the factory's and what shops sell for it (`<id>.brake.<part>`).
    pub(super) brakes: Vec<BrakeDef>,
    /// Its stock cars, the first the one a factory car of the chassis is.
    pub(super) trims: Vec<TrimSpec>,
    /// Its instrument clusters' design (`ClusterDesign`), every trim's.
    pub(super) cluster: ClusterDesign,
}

/// An instrument cluster's design (`cluster::Look`), a car's for all its trims (each trim's
/// part with its own scales, `TrimSpec::speedo`): its id's middle and its name (parts:
/// `cluster.<slug>.<speedo>-<revs>-<red>`, "<name>, 220 km/h, 7,000 rpm").
#[derive(Clone)]
pub(super) struct ClusterDesign {
    pub(super) slug: &'static str,
    pub(super) name: &'static str,
    pub(super) dials: Dials,
}

/// The plain cluster every car has until its own is made: two black dials in thin grey
/// rims, white ticks and numerals, orange needles, green arrows between the dials' tops.
fn standard_cluster() -> ClusterDesign {
    ClusterDesign {
        slug: "standard",
        name: "Standard cluster",
        dials: Dials {
            rev_dial: [-0.055, 0.045],
            speed_dial: [0.055, 0.045],
            bezel_width: 0.004,
            sweep: 270.0,
            speedo_ticks: 20,
            speedo_numbers: 40,
            minor_ticks: false,
            needle_width: 0.003,
            needle_tail: 0.12,
            arrows: [0.011, 0.04],
            arrow_size: 0.009,
            panel: [16, 16, 18],
            bezel: [92, 94, 98],
            bezel_inner: [58, 59, 62],
            face: [8, 8, 10],
            marks: [230, 230, 225],
            red: [230, 38, 26],
            needle: [255, 112, 24],
            cap: [34, 34, 36],
            arrow: [40, 230, 70],
        },
    }
}

/// Wide-track subframes made for a car (`<id>.front-subframe.wide`, with the factory's
/// linkage, and `<id>.rear-subframe.wide`, with a mount for a differential), and the arches
/// that make room for them: a hot trim's (`TrimSpec::wide`), sold for the others.
#[derive(Clone, Copy)]
pub(super) struct Wide {
    /// How much wider than the chassis' they make the track, front and rear (m).
    pub(super) track: [f32; 2],
    /// The rear one's linkage.
    pub(super) rear: Linkage,
    /// What they weigh, front and rear (kg): braced, heavier than the plain ones.
    pub(super) mass: [f32; 2],
    /// How much wider tires the car's widebody fenders and rear flares make room for
    /// (mm), in place of the usual: they must take the wheels the wider track moves out.
    pub(super) arches: u16,
}

/// The sport suspension kit (in `suspensions`) the hot trims leave the factory on.
const SPORT_KIT: usize = 1;
/// The track suspension kit (in `suspensions`), the drift trim's.
const TRACK_KIT: usize = 2;
/// The Harlow's automatic gearbox, by name (its automatic trims').
const HARLOW_AUTOMATIC: &str = "10-speed automatic (inline, H/D pattern)";
/// The supercharged formula car's gearbox.
const SKERRY_DOG_BOX: &str = "K 6-speed dog (transaxle)";
/// The Pipit's gearboxes, by name: the front-drive one and the all-wheel-drive one.
const PIPIT_GEARBOX: &str = "T 6-speed (transverse)";
const PIPIT_AWD_GEARBOX: &str = "T 6-speed AWD (transverse)";
/// The Shrike's gearboxes, by name: the 3.6's dual-clutch, the R's close-ratio one, and
/// the manual.
const SHRIKE_DCT: &str = "S 8-speed dual-clutch (transaxle)";
const SHRIKE_R_DCT: &str = "S 7-speed dual-clutch close-ratio (transaxle)";
const SHRIKE_AWD_DCT: &str = "S 8-speed dual-clutch AWD (transaxle)";
const SHRIKE_GEARBOX: &str = "S 6-speed (transaxle)";
/// The Corwin's automatic gearbox, by name.
const CORWIN_AUTOMATIC: &str = "3-speed automatic (inline, F pattern)";

pub(super) fn cars() -> Vec<Car> {
    vec![
        vireo(),
        merrow(),
        tessel(),
        aldine(),
        bothy(),
        harlow(),
        corwin(),
        skerry(),
        linnet(),
        pipit(),
        shrike(),
    ]
}

/// The modern 2+2 coupé: a long-bonnet fastback with a turbo four or a V8 along the nose,
/// driving the rear wheels.
fn harlow() -> Car {
    let chassis = Chassis {
        name: "Harlow".into(),
        class: "Coupé".into(),
        about: "A modern long-bonnet fastback with two seats in front and two small ones \
                behind: the engine along the nose, set back behind the front axle, the 2.3 \
                turbo four or the five-litre twin-cam V8, a six-speed and the rear wheels \
                driven"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: 784.1,
        mass_at: 1.36,
        cg_height: 0.5,
        wheelbase: 2.72,
        track: [1.58, 1.65],
        // The V8's wheels (the model is built round them); the four has its own (see
        // `items`).
        wheels: [
            wheel(19, 90, 255, 40, STREET),
            wheel(19, 95, 275, 40, STREET),
        ],
        // Room for 285s at the rear.
        room: [
            WheelRoom {
                diameter: 0.72,
                width: 275,
                min_rim: 17,
            },
            WheelRoom {
                diameter: 0.73,
                width: 295,
                min_rim: 17,
            },
        ],
        // Without the brakes (see `items`).
        hub: [12.0, 17.0],
        ride: [1.4, 1.55],
        damping: 0.3,
        // Front-biased roll stiffness, as a rear-drive car's.
        bars: [
            bars(&[24, 26, 28, 30, 32], 2, 220.0),
            bars(&[16, 18, 20, 22, 24], 2, 300.0),
        ],
        camber: [-0.8, -1.0],
        // A modern rear-drive coupé's: much caster for the stability and the weight at speed.
        caster: 7.0,
        // A modern rear-drive coupé's: some anti-dive, the rear's line from the hub
        // rising for anti-squat.
        side_angle: [4.0, 12.0],
        side_arm: [3.5, 2.5],
        // A little toe-out in bump at the front (roll understeer); none at the rear (with
        // toe-in in bump the power-slide bot in third left the 5.0 in a steady drift).
        bump_toe: [-1.0, 0.0],
        // The bushings: a modern coupé's, firm-ish. Toe-out at the front, toe-in at the
        // rear under cornering (both steer the car out of a bend); none with the drive at
        // the rear (linear in the force, toe-in braking would be toe-out under power).
        compliance_steer: [-0.12, 0.05],
        compliance_camber: [0.12, 0.1],
        recession: [1.5, 1.5],
        recession_steer: [0.02, 0.0],
        pressure: [2.4, 2.2],
        max_steer: 0.52,
        // Partial, as a modern coupé's: enough to park without scrubbing.
        ackermann: 40.0,
        wheel_range: 540.0,
        // Cd ~0.35 on ~2.2 m², a little downforce from the boot lid's lip.
        drag_area: 0.75,
        downforce_area: [0.0, 0.04],
        // Under the rear bench.
        tank: Tank {
            litres: 61.0,
            at: 2.3,
            height: 0.32,
        },
        // Along the nose, set back behind the front axle as far as the V8 allows: wide
        // enough for its heads and long-tube headers beside them.
        bay: EngineBay {
            place: "front, longitudinal".into(),
            orientation: Orientation::Longitudinal,
            length: 0.95,
            width: 1.05,
            height: 0.76,
            engine_at: 0.3,
            gearbox_at: 1.05,
            header_room: 1.0,
        },
        tunnel: Tunnel::Factory,
        nose: Nose {
            intercoolers: 4,
            radiators: 6,
        },
        gearbox: gearbox("6-speed (inline, H/D pattern)"),
        final_drive: 3.55,
        engines: codes(&["D23T", "H50"]),
        paint: 21,
        body: Body {
            length: 4.78,
            width: 1.92,
            front_overhang: 0.94,
            floor: 0.14,
            // The body's outlines, as its model (`tools/models/harlow.py`, sampled from its
            // curves): the shark nose's high leading edge, a long bonnet rising to the cowl,
            // the belt rising along the greenhouse, a short boot lid with its lip, the tail
            // falling nearly upright to the bumper.
            deck: vec![
                [0.0, 0.675],
                [0.006, 0.7],
                [0.02, 0.718],
                [0.05, 0.736],
                [0.1, 0.752],
                [0.15, 0.766],
                [0.25, 0.79],
                [0.45, 0.824],
                [0.7, 0.858],
                [1.0, 0.89],
                [1.3, 0.917],
                [1.6, 0.938],
                [1.84, 0.952],
                [1.9, 0.933],
                [2.283, 0.946],
                [2.667, 0.96],
                [3.05, 0.976],
                [3.433, 0.993],
                [3.817, 1.013],
                [4.2, 1.033],
                [4.3, 1.046],
                [4.42, 1.041],
                [4.55, 1.042],
                [4.63, 1.048],
                [4.675, 1.057],
                [4.7, 1.06],
                [4.708, 1.04],
                [4.716, 1.0],
                [4.726, 0.94],
                [4.737, 0.88],
                [4.748, 0.82],
                [4.758, 0.76],
                [4.766, 0.7],
                [4.773, 0.63],
                [4.778, 0.565],
                [4.78, 0.5],
            ],
            // A long raked windscreen, a short roof, the fastback's rear glass running
            // down to the boot lid.
            cabin: vec![
                [1.9, 0.958],
                [2.002, 1.007],
                [2.105, 1.057],
                [2.208, 1.107],
                [2.31, 1.155],
                [2.413, 1.2],
                [2.515, 1.245],
                [2.618, 1.289],
                [2.72, 1.33],
                [2.85, 1.362],
                [3.0, 1.378],
                [3.15, 1.376],
                [3.28, 1.362],
                [3.4, 1.34],
                [3.5, 1.312],
                [3.6, 1.278],
                [3.7, 1.24],
                [3.8, 1.2],
                [3.9, 1.16],
                [4.0, 1.12],
                [4.1, 1.083],
                [4.2, 1.058],
            ],
            nose: 0.86,
            tail: 0.86,
            // A waist between the arches (the model's half-width under the deck).
            plan: vec![
                [0.0, 0.72],
                [0.239, 0.8],
                [0.478, 0.878],
                [0.717, 0.927],
                [0.956, 0.944],
                [1.195, 0.932],
                [1.434, 0.912],
                [1.673, 0.903],
                [1.912, 0.9],
                [2.151, 0.9],
                [2.39, 0.9],
                [2.629, 0.9],
                [2.868, 0.906],
                [3.107, 0.924],
                [3.346, 0.944],
                [3.585, 0.96],
                [3.824, 0.953],
                [4.063, 0.926],
                [4.302, 0.885],
                [4.541, 0.819],
                [4.78, 0.75],
            ],
            // The roof (0.56 m across at the glass's top) over the cabin's base at the
            // doors' waist.
            tumblehome: 0.732,
            openings: vec![],
            bumpers: [0.3, 0.32],
            bumper_top: 0.6,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("harlow"),
        },
        eye: [2.75, 1.07, 0.37],
        insulation: 0.5,
        traffic: 1.0,
        // From the passenger's footwell to the boot: the boot under its lid behind the
        // rear bench, the bench's place and the passenger seat's while they're out.
        hold: Hold {
            from: 2.4,
            left: -0.65,
            base: 0.2,
            areas: vec![
                area([16, 22], [0, 13], 2, 7, None),
                area([8, 14], [0, 13], 1, 8, Some("Rear bench")),
                area([0, 7], [8, 13], 0, 8, Some("Passenger seat")),
            ],
        },
    };
    // The turbo four on staggered 17s (wider at the rear: on the same size all round it
    // oversteered, its nose lighter than the V8's) with the taller final drive and an open
    // differential; the V8 with a limited slip, staggered 19s and the large discs. Each also as an automatic:
    // the 10-speed with the taller 3.15 axle.
    let four = || TrimSpec {
        wheels: [
            wheel(17, 80, 235, 55, STREET),
            wheel(17, 90, 255, 50, STREET),
        ],
        final_drive: Some(3.31),
        ..TrimSpec::new(
            "D23T",
            "2.3T",
            wheel(17, 80, 235, 55, STREET),
            "rim.alloy",
            ["front-vented", "rear-disc"],
        )
    };
    let eight = || TrimSpec {
        wheels: [wheel(19, 90, 255, 40, SPORT), wheel(19, 95, 275, 40, SPORT)],
        limited_slip: true,
        final_drive: Some(3.55),
        suspension: SPORT_KIT,
        ..TrimSpec::new(
            "H50",
            "5.0",
            wheel(19, 90, 255, 40, SPORT),
            "rim.alloy",
            ["front-vented-large", "rear-vented"],
        )
    };
    // The V8 made to drift: the modified knuckles' lock, the track kit on camber and
    // caster plates with the front's camber past the kit's, so the loaded outside front
    // stands about upright at opposite lock 40° into a drift (the caster leans it out
    // there; `drift_setups`), the factory's caster (more drifts no deeper), bucket seats;
    // the 5.0's sport tires all round (street tires at the rear kicked out a tenth sooner
    // but oversteered on the road).
    let drift = || TrimSpec {
        name: "5.0 Drift".into(),
        suspension: TRACK_KIT,
        knuckle: "knuckle.modified",
        bucket_seats: true,
        camber: Some([-6.6, -1.0]),
        plates: Some(0.0),
        ..eight()
    };
    let automatic = |trim: TrimSpec, id: &'static str| TrimSpec {
        name: format!("{} Automatic", trim.name),
        gearbox: Some(HARLOW_AUTOMATIC),
        final_drive: Some(3.15),
        id: Some(id),
        ..trim
    };
    Car {
        chassis,
        // A fastback coupé: two doors, a short boot lid behind the rear glass.
        layout: Layout::COUPE,
        horn: Horn::LowDual,
        cluster: standard_cluster(),
        linkages: [Linkage::Strut, Linkage::Wishbone],
        shafts: [0.0, 3200.0, 1800.0],
        engine_subframe: false,
        wide: None,
        // The modern coupé's: vented discs all round behind 17" wheels, larger ones with
        // four pistons behind the V8's 19s.
        brakes: vec![
            (
                "front-vented",
                "Vented front disc brake",
                12.0,
                brake(2000.0, 17, 5000.0, [14.0, 3.2], 700.0, 700.0),
            ),
            (
                "front-vented-large",
                "Large vented front disc brake, four-piston",
                14.0,
                brake(2300.0, 18, 6000.0, [16.0, 3.6], 720.0, 800.0),
            ),
            (
                "front-big",
                "Big front brake kit, six-piston",
                15.0,
                brake(2700.0, 19, 7200.0, [18.0, 4.0], 740.0, 1000.0),
            ),
            (
                "rear-disc",
                "Rear disc brake",
                8.0,
                brake(900.0, 17, 3000.0, [8.0, 1.8], 660.0, 400.0),
            ),
            (
                "rear-vented",
                "Vented rear disc brake",
                10.0,
                brake(1100.0, 17, 3800.0, [10.0, 2.4], 680.0, 500.0),
            ),
        ],
        trims: vec![
            four().speedo(280),
            eight().speedo(320),
            automatic(four(), "2-3t-auto").speedo(300),
            automatic(eight(), "5-0-auto").speedo(340),
            // Last, so the others keep their places.
            drift().speedo(320),
        ],
    }
}

/// The Corwin's: a late-sixties fastback's, our own. Two big round dials side by side,
/// the speedometer on the left, in wide chrome bezels on a dark panel; black faces, white
/// needles with counterweight tails and chrome hub caps, white ticks with half-steps, a
/// red band; the two green arrows between the dials' tops.
fn corwin_cluster() -> ClusterDesign {
    ClusterDesign {
        slug: "chrome-twin",
        name: "Chrome twin-dial cluster",
        dials: Dials {
            rev_dial: [0.062, 0.05],
            speed_dial: [-0.062, 0.05],
            bezel_width: 0.007,
            sweep: 240.0,
            speedo_ticks: 20,
            speedo_numbers: 40,
            minor_ticks: true,
            needle_width: 0.0025,
            needle_tail: 0.25,
            arrows: [0.01, 0.046],
            arrow_size: 0.01,
            panel: [30, 27, 25],
            bezel: [218, 220, 224],
            bezel_inner: [132, 134, 140],
            face: [5, 5, 6],
            marks: [242, 240, 232],
            red: [214, 34, 22],
            needle: [248, 246, 238],
            cap: [196, 198, 204],
            arrow: [70, 235, 90],
        },
    }
}

/// The sixties pony car: a long-bonnet fastback with the small-block V8 along the nose,
/// driving the rear wheels through a live axle.
fn corwin() -> Car {
    let chassis = Chassis {
        name: "Corwin".into(),
        class: "Coupé".into(),
        about: "A sixties long-bonnet fastback with two seats in front and a small bench \
                behind: the small-block V8 with its four-barrel along the nose, a four-speed \
                or a three-speed automatic, the rear wheels driven through a live axle, \
                drum brakes at the back and narrow tires"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: 525.8,
        mass_at: 1.21,
        cg_height: 0.52,
        wheelbase: 2.74,
        track: [1.43, 1.43],
        wheels: [wheel(14, 60, 205, 70, CLASSIC); 2],
        room: [
            WheelRoom {
                diameter: 0.67,
                width: 225,
                min_rim: 14,
            },
            WheelRoom {
                diameter: 0.68,
                width: 235,
                min_rim: 14,
            },
        ],
        // Without the brakes (see `items`); the rear's the live axle's beam and
        // differential, half each side.
        hub: [13.0, 32.0],
        // Soft, and lots of body roll, as a sixties car has; no rear bar.
        ride: [1.15, 1.25],
        damping: 0.25,
        bars: [
            bars(&[18, 20, 22, 24, 26], 1, 550.0),
            bars(&[0, 16, 18, 20], 0, 250.0),
        ],
        camber: [-0.3, 0.0],
        // Little, as a sixties car's built for manual steering.
        caster: 1.5,
        // None, as many a sixties car's (with a little anti-dive, held on its brakes on a
        // slope it settled with its live axle's leaves wound, the rear 4 cm down); the live
        // axle has its leaves' own.
        side_angle: [0.0, 0.0],
        side_arm: [0.0, 0.0],
        // A little toe-out in bump at the front (roll understeer); the live axle has its
        // own roll steer.
        bump_toe: [-1.0, 0.0],
        // The bushings: a sixties car's soft rubber. Toe-out at the front under
        // cornering, and the leaves let the axle yaw a little with the side force
        // (compliance oversteer); the beam doesn't camber. Positive scrub: toe-out
        // braking at the front; the leaves' eyes let the axle back a long way.
        compliance_steer: [-0.22, -0.05],
        compliance_camber: [0.25, 0.0],
        recession: [3.0, 3.0],
        recession_steer: [-0.05, 0.0],
        pressure: [2.5, 2.2],
        max_steer: 0.52,
        // Much, as a sixties car's: parking it with manual steering.
        ackermann: 60.0,
        wheel_range: 540.0,
        // Cd ~0.48 on ~2.0 m², no downforce.
        drag_area: 0.95,
        downforce_area: [0.0, 0.0],
        // The boot's floor, behind the rear axle.
        tank: Tank {
            litres: 61.0,
            at: 3.15,
            height: 0.45,
        },
        // Along the nose, the engine just behind the front axle.
        bay: EngineBay {
            place: "front, longitudinal".into(),
            orientation: Orientation::Longitudinal,
            length: 0.85,
            width: 0.95,
            height: 0.78,
            engine_at: 0.25,
            gearbox_at: 0.95,
            header_room: 0.9,
        },
        tunnel: Tunnel::Factory,
        nose: Nose {
            intercoolers: 4,
            radiators: 6,
        },
        gearbox: gearbox("4-speed (inline, F pattern)"),
        final_drive: 3.0,
        engines: codes(&["F47"]),
        paint: 12,
        body: Body {
            length: 4.61,
            width: 1.71,
            front_overhang: 0.81,
            floor: 0.15,
            // The body's outlines, as its model (`tools/models/corwin.py`, sampled from its
            // curves): the shark nose's lip rounding into the long bonnet, rising gently to
            // the cowl; the belt along the greenhouse; the short boot lid, the tail panel
            // down to the bumper.
            deck: vec![
                [0.0, 0.785],
                [0.004, 0.8],
                [0.008, 0.805],
                [0.012, 0.809],
                [0.018, 0.813],
                [0.025, 0.815],
                [0.035, 0.818],
                [0.05, 0.823],
                [0.07, 0.829],
                [0.105, 0.839],
                [0.14, 0.847],
                [0.17, 0.857],
                [0.22, 0.87],
                [0.3, 0.888],
                [0.45, 0.901],
                [0.6, 0.909],
                [0.8, 0.916],
                [1.0, 0.923],
                [1.2, 0.929],
                [1.4, 0.934],
                [1.56, 0.937],
                [1.6, 0.939],
                [1.62, 0.868],
                [1.8, 0.885],
                [2.9, 0.885],
                [3.2, 0.889],
                [3.5, 0.893],
                [3.8, 0.885],
                [4.05, 0.874],
                [4.15, 0.872],
                [4.3, 0.862],
                [4.42, 0.855],
                [4.49, 0.852],
                [4.52, 0.857],
                [4.527, 0.835],
                [4.54, 0.774],
                [4.56, 0.67],
                [4.575, 0.595],
                [4.59, 0.52],
                [4.61, 0.52],
            ],
            // A raked windscreen, a short roof, the long fastback glass running down to
            // the boot lid.
            cabin: vec![
                [1.62, 0.942],
                [1.7, 1.004],
                [1.8, 1.074],
                [1.9, 1.145],
                [2.0, 1.218],
                [2.07, 1.254],
                [2.2, 1.29],
                [2.3, 1.301],
                [2.4, 1.303],
                [2.5, 1.301],
                [2.6, 1.293],
                [2.7, 1.282],
                [2.8, 1.267],
                [2.9, 1.249],
                [3.0, 1.228],
                [3.08, 1.205],
                [3.2, 1.166],
                [3.3, 1.132],
                [3.4, 1.099],
                [3.5, 1.065],
                [3.6, 1.031],
                [3.7, 0.998],
                [3.85, 0.948],
                [3.95, 0.914],
                [4.05, 0.88],
            ],
            nose: 0.936,
            tail: 0.96,
            plan: vec![],
            // The roof's flat middle over the cabin's base: the lining (`cockpit.rs`)
            // under it stays inside the roof, which falls away to its rails.
            tumblehome: 0.68,
            openings: vec![],
            bumpers: [0.2, 0.2],
            bumper_top: 0.53,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("corwin"),
        },
        eye: [2.64, 1.05, 0.36],
        insulation: 0.35,
        // A classic: rare in traffic.
        traffic: 0.3,
        // The boot under its lid behind the rear bench, the bench's place and the
        // passenger seat's while they're out.
        hold: Hold {
            from: 2.34,
            left: -0.65,
            base: 0.2,
            areas: vec![
                area([16, 21], [0, 13], 3, 6, None),
                area([8, 13], [0, 13], 1, 7, Some("Rear bench")),
                area([0, 6], [8, 13], 0, 7, Some("Passenger seat")),
            ],
        },
    };
    // The V8 with the four-speed, a 3.00 axle and a limited slip on 14" steel wheels,
    // front discs and rear drums; and the same with the three-speed automatic and a
    // taller 2.80 axle.
    let manual = || TrimSpec {
        limited_slip: true,
        final_drive: Some(3.0),
        ..TrimSpec::new(
            "F47",
            "4.7",
            wheel(14, 60, 205, 70, CLASSIC),
            "rim.steel",
            ["front-disc", "rear-drum"],
        )
    };
    Car {
        chassis,
        layout: Layout::COUPE,
        horn: Horn::Classic,
        cluster: corwin_cluster(),
        linkages: [Linkage::Wishbone, Linkage::LiveAxle],
        shafts: [0.0, 1900.0, 1250.0],
        engine_subframe: false,
        wide: None,
        // The sixties car's: small solid discs in front, drums at the rear, behind 14"
        // steel wheels; a modern four-piston kit and a rear disc conversion at tuning
        // shops (15" wheels).
        brakes: vec![
            (
                "front-disc",
                "Front disc brake",
                9.0,
                brake(1300.0, 14, 2800.0, [7.0, 1.6], 620.0, 350.0),
            ),
            (
                "front-big",
                "Big front brake kit, four-piston",
                13.0,
                brake(1900.0, 15, 4600.0, [14.0, 3.2], 720.0, 650.0),
            ),
            (
                "rear-drum",
                "Rear drum brake",
                8.0,
                brake(560.0, 14, 3000.0, [5.0, 0.6], 560.0, 300.0),
            ),
            (
                "rear-disc",
                "Rear disc brake conversion",
                7.0,
                brake(650.0, 15, 2400.0, [7.0, 1.4], 640.0, 280.0),
            ),
        ],
        trims: vec![
            manual().speedo(220),
            TrimSpec {
                name: "4.7 Automatic".into(),
                gearbox: Some(CORWIN_AUTOMATIC),
                final_drive: Some(2.8),
                id: Some("4-7-auto"),
                ..manual()
            }
            .speedo(220),
        ],
    }
}

/// The K-series box: a tall, square four-door with a split tailgate.
fn bothy() -> Car {
    let chassis = Chassis {
        name: "Bothy".into(),
        class: "Tall wagon".into(),
        about: "A tall, square box on wheels from the early two-thousands: upright glass, \
                four doors, a split tailgate, unpainted cladding all round and a floor made \
                for muddy boots, with the 2.4 K-series and a short five-speed; built with a \
                tunnel for a propeller shaft"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: 897.7,
        mass_at: 1.12,
        cg_height: 0.64,
        wheelbase: 2.575,
        track: [1.565, 1.565],
        wheels: [
            wheel(16, 65, 215, 70, STREET),
            wheel(16, 65, 215, 70, STREET),
        ],
        room: [
            WheelRoom {
                diameter: 0.74,
                width: 245,
                min_rim: 16,
            },
            WheelRoom {
                diameter: 0.74,
                width: 245,
                min_rim: 15,
            },
        ],
        // Without the brakes (see `items`).
        hub: [8.0, 9.0],
        ride: [1.35, 1.55],
        damping: 0.32,
        bars: [
            bars(&[20, 22, 24, 26, 28], 2, 320.0),
            bars(&[14, 16, 18, 20, 22], 1, 420.0),
        ],
        camber: [-0.5, -0.8],
        // A front-drive car's: little, the drive shafts' pull is in the wheel already.
        caster: 3.0,
        // The front as a front-drive car's; the trailing arms at the rear have their
        // own.
        side_angle: [4.0, 0.0],
        side_arm: [7.0, 0.0],
        // A little toe-out in bump at the front (roll understeer); the trailing arms have
        // their own.
        bump_toe: [-1.0, 0.0],
        // The bushings: a comfortable box's, soft. Toe-out at the front under cornering;
        // the trailing arms toe out under cornering and braking, as simple arms on rubber
        // do (a little compliance oversteer). Negative scrub: toe-in braking at the front.
        compliance_steer: [-0.2, -0.08],
        compliance_camber: [0.2, 0.15],
        recession: [2.5, 2.5],
        recession_steer: [0.03, -0.05],
        pressure: [2.65, 2.1],
        max_steer: 0.58,
        // Much, as a town car's, for its tight turning circle.
        ackermann: 55.0,
        wheel_range: 540.0,
        drag_area: 1.25,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 60.0,
            at: 2.0,
            height: 0.38,
        },
        // Room for a K-series four with its gearbox across the car and long headers.
        bay: EngineBay {
            place: "front, transverse".into(),
            orientation: Orientation::Transverse,
            length: 0.9,
            width: 1.2,
            height: 0.8,
            engine_at: -0.15,
            gearbox_at: -0.15,
            header_room: 1.2,
        },
        tunnel: Tunnel::Factory,
        nose: Nose {
            intercoolers: 3,
            radiators: 5,
        },
        gearbox: gearbox("K 5-speed short (transverse)"),
        final_drive: 4.76,
        engines: codes(&["K24"]),
        paint: 20,
        body: Body {
            length: 4.3,
            width: 1.82,
            front_overhang: 0.88,
            floor: 0.2,
            // As its model (`tools/models/bothy.py`): an unpainted bumper under an upright
            // nose, a short bonnet rising to the cowl, a high belt nearly level to the
            // upright tailgate, the rear bumper standing out under it as a step.
            deck: vec![
                [0.0, 0.32],
                [0.004, 0.4],
                [0.012, 0.48],
                [0.025, 0.535],
                [0.04, 0.56],
                [0.045, 0.572],
                [0.055, 0.63],
                [0.07, 0.74],
                [0.085, 0.83],
                [0.1, 0.89],
                [0.12, 0.918],
                [0.16, 0.935],
                [0.3, 0.955],
                [0.5, 0.977],
                [0.7, 1.0],
                [0.9, 1.025],
                [1.0, 1.04],
                [1.05, 1.03],
                [1.451, 1.037],
                [1.851, 1.045],
                [2.252, 1.052],
                [2.652, 1.06],
                [3.053, 1.067],
                [3.454, 1.075],
                [3.854, 1.084],
                [4.255, 1.095],
                [4.26, 1.0],
                [4.264, 0.85],
                [4.268, 0.64],
                [4.272, 0.626],
                [4.285, 0.615],
                [4.293, 0.6],
                [4.298, 0.55],
                [4.2995, 0.46],
                [4.3, 0.36],
            ],
            // A raked windscreen, a flat roof stepping up over the rear seats, the side
            // glass to the quarter windows, then the D pillars beside the tailgate's upright
            // glass.
            cabin: vec![
                [1.05, 1.055],
                [1.138, 1.152],
                [1.227, 1.261],
                [1.315, 1.364],
                [1.403, 1.467],
                [1.492, 1.568],
                [1.58, 1.67],
                [1.64, 1.695],
                [1.7, 1.715],
                [1.85, 1.728],
                [2.1, 1.735],
                [2.4, 1.738],
                [2.47, 1.748],
                [2.55, 1.775],
                [2.62, 1.79],
                [3.0, 1.795],
                [3.6, 1.795],
                [3.93, 1.793],
                [4.0, 1.792],
                [4.12, 1.788],
                [4.16, 1.78],
                [4.18, 1.77],
                [4.19, 1.758],
                [4.201, 1.694],
                [4.212, 1.592],
                [4.223, 1.491],
                [4.233, 1.387],
                [4.244, 1.27],
                [4.255, 1.12],
            ],
            nose: 0.86,
            tail: 0.96,
            plan: vec![],
            tumblehome: 0.9,
            openings: vec![],
            // The bumpers' tops along the sides' cladding.
            bumpers: [0.36, 0.3],
            bumper_top: 0.6,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("bothy"),
        },
        eye: [2.05, 1.42, 0.4],
        insulation: 0.4,
        traffic: 1.6,
        // From the passenger's footwell to the tailgate: the tall load space behind the
        // rear bench, the bench's place and the passenger seat's while they're out.
        hold: Hold {
            from: 1.75,
            left: -0.7,
            base: 0.2,
            areas: vec![
                area([16, 24], [0, 14], 3, 13, None),
                area([9, 16], [0, 14], 1, 13, Some("Rear bench")),
                area([0, 8], [8, 14], 0, 12, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        // A tall box: four doors and a split tailgate.
        layout: Layout {
            lid: "Tailgate",
            rear_doors: true,
            ..Layout::HATCH
        },
        horn: Horn::Dual,
        cluster: standard_cluster(),
        linkages: [Linkage::Wishbone, Linkage::Arm],
        shafts: [2100.0, 2100.0, 1050.0],
        engine_subframe: false,
        wide: None,
        brakes: scaled_brakes(&hatch_brakes(), 1.9, 16),
        trims: vec![
            TrimSpec::new(
                "K24",
                "2.4",
                wheel(16, 65, 215, 70, STREET),
                "rim.steel",
                ["front-vented", "rear-drum"],
            )
            .speedo(200),
            // All four driven: the AWD gearbox with its reactive coupling, a prop shaft
            // along the tunnel, the rear subframe with an open differential.
            TrimSpec {
                gearbox: Some("K 5-speed AWD (transverse)"),
                awd: true,
                ..TrimSpec::new(
                    "K24",
                    "2.4 AWD",
                    wheel(16, 65, 215, 70, STREET),
                    "rim.steel",
                    ["front-vented", "rear-drum"],
                )
            }
            .speedo(200),
        ],
    }
}

/// The K-series saloon: a mid-size four-door from the early two-thousands.
fn aldine() -> Car {
    let chassis = Chassis {
        name: "Aldine".into(),
        class: "Saloon".into(),
        about: "A long, quiet four-door saloon from the early two-thousands: a low nose, a \
                long cabin, a proper boot and a K-series four across the nose, the two-litre \
                or the torquey 2.4, through a long-legged five-speed"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: 691.3,
        mass_at: 1.12,
        cg_height: 0.53,
        wheelbase: 2.74,
        track: [1.56, 1.56],
        // The 2.0's wheels; the 2.4 has its own (see `items`).
        wheels: [
            wheel(16, 65, 205, 60, STREET),
            wheel(16, 65, 205, 60, STREET),
        ],
        room: [
            WheelRoom {
                diameter: 0.68,
                width: 235,
                min_rim: 15,
            },
            WheelRoom {
                diameter: 0.68,
                width: 235,
                min_rim: 14,
            },
        ],
        // Without the brakes (see `items`).
        hub: [7.0, 8.0],
        ride: [1.35, 1.5],
        damping: 0.3,
        bars: [
            bars(&[20, 22, 24, 26, 28], 1, 300.0),
            bars(&[14, 16, 18, 20, 22], 1, 420.0),
        ],
        camber: [-0.6, -1.0],
        // A front-drive car's.
        caster: 3.5,
        // A front-drive car's: the front's centre far back, so its line from the hub
        // still rises (anti-lift pulling away); some anti-lift at the rear braking.
        side_angle: [4.0, 8.0],
        side_arm: [7.0, 3.0],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend.
        bump_toe: [-1.0, 2.0],
        // The bushings: a comfortable saloon's, soft. Toe-out at the front, toe-in at the
        // rear under cornering (both steer the car out of a bend); toe-in braking at both
        // ends (negative scrub in front, the rear's links made for it).
        compliance_steer: [-0.18, 0.05],
        compliance_camber: [0.18, 0.1],
        recession: [2.5, 2.0],
        recession_steer: [0.03, 0.03],
        pressure: [2.6, 2.0],
        max_steer: 0.55,
        // Half, as a family saloon's.
        ackermann: 50.0,
        wheel_range: 540.0,
        drag_area: 0.66,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 65.0,
            at: 2.3,
            height: 0.3,
        },
        // Room for a K-series four with its gearbox across the car and long headers.
        bay: EngineBay {
            place: "front, transverse".into(),
            orientation: Orientation::Transverse,
            length: 0.9,
            width: 1.2,
            height: 0.75,
            engine_at: -0.18,
            gearbox_at: -0.18,
            header_room: 1.2,
        },
        tunnel: Tunnel::Kit,
        nose: Nose {
            intercoolers: 3,
            radiators: 5,
        },
        gearbox: gearbox("K 5-speed long (transverse)"),
        final_drive: 4.44,
        engines: codes(&["K20", "K24"]),
        paint: 17,
        body: Body {
            length: 4.8,
            width: 1.82,
            front_overhang: 0.95,
            floor: 0.15,
            // As its model (`tools/models/aldine.py`): a rounded bumper under the lamps, a
            // long bonnet rising to the cowl, the belt rising along the greenhouse to a
            // high, short boot, its lid falling nearly upright to the bumper.
            deck: vec![
                [0.0, 0.36],
                [0.004, 0.43],
                [0.015, 0.51],
                [0.035, 0.575],
                [0.06, 0.612],
                [0.085, 0.635],
                [0.13, 0.672],
                [0.19, 0.705],
                [0.26, 0.732],
                [0.32, 0.748],
                [0.4, 0.766],
                [0.6, 0.8],
                [0.8, 0.833],
                [1.0, 0.864],
                [1.2, 0.893],
                [1.33, 0.91],
                [1.4, 0.9],
                [1.8, 0.92],
                [2.2, 0.94],
                [2.6, 0.958],
                [3.0, 0.976],
                [3.4, 0.994],
                [3.8, 1.014],
                [4.14, 1.037],
                [4.22, 1.058],
                [4.35, 1.062],
                [4.5, 1.066],
                [4.62, 1.066],
                [4.69, 1.058],
                [4.73, 1.04],
                [4.755, 1.005],
                [4.77, 0.95],
                [4.778, 0.88],
                [4.783, 0.8],
                [4.788, 0.775],
                [4.794, 0.74],
                [4.798, 0.66],
                [4.7995, 0.56],
                [4.8, 0.46],
            ],
            // A raked windscreen, a rounded roof, the side glass ending in a small light in
            // the rear doors, then the broad C pillars beside the long rear glass.
            cabin: vec![
                [1.4, 0.925],
                [1.506, 0.981],
                [1.612, 1.039],
                [1.719, 1.096],
                [1.825, 1.153],
                [1.931, 1.209],
                [2.038, 1.266],
                [2.144, 1.322],
                [2.25, 1.37],
                [2.4, 1.415],
                [2.6, 1.443],
                [2.85, 1.456],
                [3.1, 1.455],
                [3.3, 1.445],
                [3.45, 1.428],
                [3.55, 1.405],
                [3.624, 1.364],
                [3.697, 1.32],
                [3.771, 1.275],
                [3.845, 1.231],
                [3.919, 1.187],
                [3.992, 1.142],
                [4.066, 1.097],
                [4.14, 1.062],
            ],
            nose: 0.82,
            tail: 0.9,
            plan: vec![],
            tumblehome: 0.8,
            openings: vec![],
            // Bumpers wrapping round the ends, their tops along the sides' lower line.
            bumpers: [0.32, 0.35],
            bumper_top: 0.62,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("aldine"),
        },
        eye: [2.3, 1.12, 0.38],
        insulation: 0.65,
        traffic: 2.0,
        // From the passenger's footwell to the boot: the boot under its lid, the rear
        // bench's place and the passenger seat's while they're out.
        hold: Hold {
            from: 2.0,
            left: -0.65,
            base: 0.2,
            areas: vec![
                area([21, 27], [0, 13], 2, 7, None),
                area([9, 17], [0, 13], 1, 10, Some("Rear bench")),
                area([0, 8], [8, 13], 0, 10, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        // A saloon: a boot lid behind the cabin, and rear doors.
        layout: Layout {
            rear_doors: true,
            ..Layout::COUPE
        },
        horn: Horn::Dual,
        cluster: standard_cluster(),
        linkages: [Linkage::Wishbone; 2],
        shafts: [1800.0, 1800.0, 900.0],
        engine_subframe: true,
        wide: None,
        brakes: scaled_brakes(&hatch_brakes(), 1.55, 15),
        trims: vec![
            TrimSpec::new(
                "K20",
                "2.0",
                wheel(16, 65, 205, 60, STREET),
                "rim.alloy",
                ["front-vented", "rear-disc"],
            )
            .speedo(240),
            // The 2.4 on 17s.
            TrimSpec::new(
                "K24",
                "2.4",
                wheel(17, 70, 215, 50, STREET),
                "rim.alloy",
                ["front-vented", "rear-disc"],
            )
            .speedo(240),
        ],
    }
}

/// The place of the gearbox called `name` in `gearboxes`.
fn gearbox(name: &str) -> usize {
    (gearboxes().iter())
        .position(|gearbox| gearbox.name == name)
        .unwrap_or_else(|| panic!("no gearbox {name}"))
}

/// The K-series hatch: a tall one-box three-door from the early two-thousands.
fn tessel() -> Car {
    let chassis = Chassis {
        name: "Tessel".into(),
        class: "Hatchback".into(),
        about: "A roomy three-door hatch from the early two-thousands: a short, sloping \
                bonnet running into a long windscreen, a tall cabin and a K-series two-litre \
                across the nose; the 2.0R revs to 8600 with a close six-speed, a limited-slip \
                differential, 17-inch wheels and bigger brakes"
            .into(),
        // The bare shell, without the parts on it and the seats (see `items`: 50 kg with
        // them, placed by the eyes, the car's centre
        // where it was).
        mass: 599.0,
        mass_at: 1.0527,
        cg_height: 0.52,
        wheelbase: 2.57,
        track: [1.48, 1.475],
        // The 2.0's wheels; the 2.0R has its own (see `items`).
        wheels: [
            wheel(15, 65, 195, 60, STREET),
            wheel(15, 65, 195, 60, STREET),
        ],
        room: [
            WheelRoom {
                diameter: 0.65,
                width: 225,
                min_rim: 15,
            },
            WheelRoom {
                diameter: 0.65,
                width: 225,
                min_rim: 14,
            },
        ],
        // Without the brakes (see `items`).
        hub: [6.0, 7.0],
        ride: [1.5, 1.7],
        damping: 0.32,
        bars: [
            bars(&[18, 20, 22, 24, 26], 1, 300.0),
            bars(&[14, 16, 18, 20, 22], 1, 380.0),
        ],
        camber: [-0.8, -1.2],
        // A front-drive car's, a little more for the 2.0R's sport tires.
        caster: 4.0,
        // A front-drive car's: the front's centre far back, so its line from the hub
        // still rises (anti-lift pulling away); some anti-lift at the rear braking.
        side_angle: [4.0, 8.0],
        side_arm: [7.0, 3.0],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend.
        bump_toe: [-1.0, 2.0],
        // The bushings: a hatch's. Toe-out at the front, toe-in at the rear under
        // cornering (both steer the car out of a bend); toe-in braking at both ends.
        compliance_steer: [-0.15, 0.05],
        compliance_camber: [0.15, 0.1],
        recession: [2.0, 2.0],
        recession_steer: [0.03, 0.03],
        pressure: [2.55, 1.95],
        max_steer: 0.55,
        // Half, as a hatch's, for town.
        ackermann: 50.0,
        wheel_range: 540.0,
        drag_area: 0.7,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 50.0,
            at: 2.05,
            height: 0.3,
        },
        // Room for a K-series four with its gearbox across the car and its long-tube
        // headers (the 2.0R's) behind it.
        bay: EngineBay {
            place: "front, transverse".into(),
            orientation: Orientation::Transverse,
            length: 0.85,
            width: 1.08,
            height: 0.72,
            engine_at: -0.14,
            gearbox_at: -0.14,
            header_room: 1.2,
        },
        tunnel: Tunnel::Kit,
        nose: Nose {
            intercoolers: 3,
            radiators: 4,
        },
        gearbox: gearbox("K 5-speed (transverse)"),
        final_drive: 4.29,
        engines: codes(&["K20", "K20R"]),
        paint: 15,
        body: Body {
            length: 4.15,
            width: 1.7,
            front_overhang: 0.87,
            floor: 0.15,
            // As its model (`tools/models/tessel.py`): a rounded bumper under the lamps, a
            // short, high bonnet rising to the cowl far forward, then the high belt along
            // the greenhouse rising to the rear and dipping into the tail; the tailgate falls
            // nearly upright from the rear glass's foot to the bumper.
            deck: vec![
                [0.0, 0.3],
                [0.005, 0.4],
                [0.016, 0.48],
                [0.04, 0.54],
                [0.07, 0.575],
                [0.1, 0.617],
                [0.14, 0.668],
                [0.18, 0.7],
                [0.24, 0.727],
                [0.35, 0.762],
                [0.55, 0.811],
                [0.75, 0.857],
                [0.92, 0.896],
                [1.045, 0.925],
                [1.1, 0.915],
                [1.4, 0.928],
                [1.8, 0.943],
                [2.2, 0.955],
                [2.6, 0.969],
                [3.0, 0.981],
                [3.3, 0.989],
                [3.6, 0.996],
                [3.75, 0.986],
                [3.94, 0.965],
                [3.97, 0.955],
                [4.01, 0.862],
                [4.045, 0.755],
                [4.075, 0.665],
                [4.11, 0.648],
                [4.135, 0.627],
                [4.146, 0.575],
                [4.149, 0.465],
                [4.15, 0.34],
            ],
            // A long windscreen raked nearly as the bonnet from over the front wheels, a
            // high roof falling a little to the rear, long door glass and a quarter window
            // kicking up to a forward-raked rear edge, then a painted D pillar beside the
            // steep rear glass in the hatch.
            cabin: vec![
                [1.1, 0.94],
                [1.2, 0.991],
                [1.3, 1.048],
                [1.4, 1.101],
                [1.5, 1.154],
                [1.6, 1.206],
                [1.7, 1.255],
                [1.78, 1.292],
                [1.86, 1.326],
                [1.96, 1.362],
                [2.04, 1.382],
                [2.2, 1.41],
                [2.5, 1.432],
                [2.85, 1.44],
                [3.2, 1.434],
                [3.45, 1.42],
                [3.62, 1.4],
                [3.66, 1.352],
                [3.71, 1.291],
                [3.76, 1.228],
                [3.81, 1.163],
                [3.86, 1.097],
                [3.9, 1.043],
                [3.94, 0.99],
            ],
            nose: 0.8,
            tail: 0.9,
            plan: vec![],
            tumblehome: 0.83,
            openings: vec![],
            // Bumpers wrapping round the ends, their tops along the side's crease.
            bumpers: [0.32, 0.28],
            bumper_top: 0.62,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("tessel"),
        },
        eye: [2.12, 1.14, 0.37],
        insulation: 0.45,
        traffic: 0.8,
        // From the passenger's footwell to the hatch: the trunk behind the rear bench,
        // the bench's place and the passenger seat's while they're out.
        hold: Hold {
            from: 1.75,
            left: -0.6,
            base: 0.2,
            areas: vec![
                area([16, 23], [0, 12], 3, 8, None),
                area([9, 16], [0, 12], 1, 10, Some("Rear bench")),
                area([0, 8], [7, 12], 0, 10, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        layout: Layout::HATCH,
        horn: Horn::Single,
        cluster: standard_cluster(),
        linkages: [Linkage::Strut, Linkage::Wishbone],
        shafts: [1850.0, 1850.0, 925.0],
        engine_subframe: true,
        wide: None,
        brakes: scaled_brakes(&hatch_brakes(), 1.28, 15),
        trims: vec![
            TrimSpec::new(
                "K20",
                "2.0",
                wheel(15, 65, 195, 60, STREET),
                "rim.alloy",
                ["front-vented", "rear-drum"],
            )
            .speedo(240),
            // The hot one: the close six-speed, a shorter final drive, a limited slip,
            // 17s, the large front discs, rear discs and the roof spoiler.
            TrimSpec {
                limited_slip: true,
                spoiler: true,
                gearbox: Some("K 6-speed close-ratio (transverse)"),
                final_drive: Some(4.76),
                suspension: SPORT_KIT,
                ..TrimSpec::new(
                    "K20R",
                    "2.0R",
                    wheel(17, 70, 205, 45, SPORT),
                    "rim.alloy",
                    ["front-vented-large", "rear-disc"],
                )
            }
            .speedo(260),
        ],
    }
}

/// The Vireo's: an early-nineties hatch's, our own. Two large plain dials close together
/// behind hair-thin dark rims, the rev counter on the left; matt black faces, crisp white
/// numerals at every twenty with fine half-step ticks, slim orange-red needles on dark
/// hub caps, a red band; the two green arrows between the dials' tops.
fn vireo_cluster() -> ClusterDesign {
    ClusterDesign {
        slug: "white-twin",
        name: "White-numeral twin-dial cluster",
        dials: Dials {
            rev_dial: [-0.058, 0.054],
            speed_dial: [0.058, 0.054],
            bezel_width: 0.0015,
            sweep: 250.0,
            speedo_ticks: 20,
            speedo_numbers: 20,
            minor_ticks: true,
            needle_width: 0.002,
            needle_tail: 0.2,
            arrows: [0.013, 0.049],
            arrow_size: 0.01,
            panel: [12, 12, 13],
            bezel: [40, 40, 42],
            bezel_inner: [20, 20, 22],
            face: [3, 3, 4],
            marks: [248, 248, 244],
            red: [226, 30, 20],
            needle: [255, 74, 20],
            cap: [46, 46, 48],
            arrow: [50, 230, 80],
        },
    }
}

/// The Shrike's: a rear-engined sports car's of the twenty-twenties, our own. A large rev
/// counter in the middle, the speedometer smaller on its right; thin dark rims, black
/// faces, crisp white ticks and numerals with fine half-steps (the small speedometer's
/// sparser), a red band, slim yellow needles on grey hub caps; the green arrows high in
/// the slot's corners, clear of the steering wheel.
fn shrike_cluster() -> ClusterDesign {
    ClusterDesign {
        slug: "sport-centre",
        name: "Centre rev counter cluster",
        dials: Dials {
            rev_dial: [-0.022, 0.058],
            speed_dial: [0.081, 0.04],
            bezel_width: 0.0018,
            sweep: 270.0,
            speedo_ticks: 40,
            speedo_numbers: 80,
            minor_ticks: true,
            needle_width: 0.0022,
            needle_tail: 0.18,
            arrows: [0.1, 0.052],
            arrow_size: 0.0095,
            panel: [10, 10, 11],
            bezel: [64, 64, 68],
            bezel_inner: [24, 24, 26],
            face: [3, 3, 4],
            marks: [248, 248, 246],
            red: [228, 32, 22],
            needle: [255, 208, 24],
            cap: [62, 62, 66],
            arrow: [50, 230, 80],
        },
    }
}

/// The hot hatch.
fn vireo() -> Car {
    let chassis = Chassis {
        name: "Vireo".into(),
        class: "Hatchback".into(),
        about: "A light three-door hatch from the early nineties: low nose, long glass, a \
                chopped tail, front-wheel drive and eager fours; the 2.0 and the high-revving \
                1.6R come with alloys, bigger brakes and a limited-slip differential"
            .into(),
        // The bare shell, without the parts on it and the seats (see `items`: 50 kg with
        // them, placed by the eyes, the car's centre
        // where it was).
        // To the bit (`factory_bodies_weigh_what_the_shells_did`).
        mass: 551.69995,
        mass_at: 1.2503,
        cg_height: 0.5,
        wheelbase: 2.57,
        track: [1.475, 1.465],
        // The 1.6's wheels; the 2.0 and 1.6R have their own (see `items`).
        wheels: [
            wheel(14, 55, 185, 60, STREET),
            wheel(14, 55, 185, 60, STREET),
        ],
        room: [
            WheelRoom {
                diameter: 0.62,
                width: 215,
                min_rim: 13,
            },
            WheelRoom {
                diameter: 0.62,
                width: 215,
                min_rim: 13,
            },
        ],
        // Without the brakes (see `items`).
        hub: [5.0, 6.0],
        ride: [1.5, 1.7],
        damping: 0.32,
        bars: [
            bars(&[18, 20, 22, 24, 26], 1, 270.0),
            bars(&[14, 16, 18, 20, 22], 1, 340.0),
        ],
        camber: [-1.0, -1.0],
        // A front-drive car's.
        caster: 3.5,
        // A front-drive car's: the front's centre far back, so its line from the hub
        // still rises (anti-lift pulling away); some anti-lift at the rear braking.
        side_angle: [4.0, 8.0],
        side_arm: [7.0, 3.0],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend.
        bump_toe: [-1.0, 2.0],
        // The bushings: a hatch's. Toe-out at the front, toe-in at the rear under
        // cornering (both steer the car out of a bend); toe-in braking at both ends.
        compliance_steer: [-0.15, 0.05],
        compliance_camber: [0.15, 0.1],
        recession: [2.0, 2.0],
        recession_steer: [0.03, 0.03],
        pressure: [2.45, 2.1],
        max_steer: 0.55,
        // A little under half, as a light hatch's.
        ackermann: 45.0,
        wheel_range: 540.0,
        drag_area: 0.62,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 45.0,
            at: 2.15,
            height: 0.3,
        },
        bay: EngineBay {
            place: "front, transverse".into(),
            orientation: Orientation::Transverse,
            length: 0.74,
            width: 1.0,
            // Tall enough for a K-series four too (0.68 m), the classic swap.
            height: 0.68,
            engine_at: -0.12,
            gearbox_at: -0.12,
            header_room: 1.15,
        },
        tunnel: Tunnel::Never,
        nose: Nose {
            intercoolers: 2,
            radiators: 4,
        },
        gearbox: 0,
        final_drive: 4.25,
        engines: codes(&["B16", "B20", "B16R"]),
        paint: 11,
        body: Body {
            length: 4.07,
            width: 1.695,
            front_overhang: 0.85,
            floor: 0.14,
            // As its model (`tools/models/vireo.py`): an upright bumper under slim lamps,
            // the bonnet rising in a long curve to the cowl, then the belt along the
            // greenhouse, low at the doors and rising over the rear arch; the tail panel
            // falls nearly upright from the rear glass's foot to the bumper.
            deck: vec![
                [0.0, 0.43],
                [0.001, 0.497],
                [0.004, 0.503],
                [0.035, 0.513],
                [0.075, 0.548],
                [0.115, 0.58],
                [0.15, 0.612],
                [0.2, 0.648],
                [0.3, 0.692],
                [0.45, 0.74],
                [0.6, 0.777],
                [0.8, 0.818],
                [1.0, 0.852],
                [1.12, 0.868],
                [1.3, 0.85],
                [1.5, 0.832],
                [2.0, 0.845],
                [2.4, 0.86],
                [2.6, 0.868],
                [3.0, 0.903],
                [3.3, 0.935],
                [3.45, 0.95],
                [3.71, 0.945],
                [3.86, 0.93],
                [3.991, 0.905],
                [3.995, 0.85],
                [3.998, 0.7],
                [4.0, 0.586],
                [4.066, 0.566],
                [4.069, 0.558],
                [4.07, 0.48],
            ],
            // A long, fast windscreen (its foot in the middle, ahead of the corners), a roof
            // highest over the doors and falling a little to the rear, then the steep rear
            // glass in the hatch, down to the tail panel.
            cabin: vec![
                [1.12, 0.868],
                [1.2, 0.91],
                [1.3, 0.967],
                [1.4, 1.024],
                [1.5, 1.08],
                [1.6, 1.133],
                [1.7, 1.185],
                [1.8, 1.232],
                [1.88, 1.268],
                [1.95, 1.292],
                [2.0, 1.305],
                [2.1, 1.322],
                [2.2, 1.333],
                [2.3, 1.34],
                [2.5, 1.345],
                [2.7, 1.3445],
                [3.0, 1.338],
                [3.3, 1.317],
                [3.5, 1.297],
                [3.6, 1.283],
                [3.66, 1.268],
                [3.71, 1.243],
                [3.76, 1.195],
                [3.8, 1.152],
                [3.85, 1.102],
                [3.9, 1.05],
                [3.94, 1.005],
                [3.975, 0.95],
                [3.991, 0.905],
            ],
            nose: 0.8,
            tail: 0.9,
            // The model's half-width under the deck: a nose round in plan, straight sides,
            // the tail drawn in.
            plan: vec![
                [0.0, 0.55],
                [0.1, 0.66],
                [0.2, 0.736],
                [0.3, 0.789],
                [0.407, 0.823],
                [0.5, 0.839],
                [0.62, 0.846],
                [0.814, 0.848],
                [3.5, 0.848],
                [3.663, 0.844],
                [3.8, 0.823],
                [3.9, 0.785],
                [3.97, 0.728],
                [4.07, 0.62],
            ],
            tumblehome: 0.87,
            openings: vec![],
            // Bumpers wrapping round the ends, their tops along the side's crease.
            bumpers: [0.3, 0.3],
            bumper_top: 0.53,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("vireo"),
        },
        eye: [2.25, 1.08, 0.36],
        insulation: 0.4,
        traffic: 3.0,
        // From the passenger's footwell to the hatch: the trunk under its cover, 0.7 m
        // deep; the rear bench's place and the passenger seat's while they're out.
        hold: Hold {
            from: 1.75,
            left: -0.6,
            base: 0.2,
            areas: vec![
                area([15, 22], [0, 12], 3, 7, None),
                area([8, 15], [0, 12], 1, 9, Some("Rear bench")),
                area([0, 8], [7, 12], 0, 9, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        layout: Layout::HATCH,
        horn: Horn::Single,
        cluster: vireo_cluster(),
        linkages: [Linkage::Wishbone; 2],
        shafts: [1400.0; 3],
        engine_subframe: true,
        wide: None,
        brakes: hatch_brakes(),
        trims: vec![
            TrimSpec::new(
                "B16",
                "1.6",
                wheel(14, 55, 185, 60, STREET),
                "rim.steel",
                ["front-solid", "rear-drum"],
            )
            .speedo(200),
            TrimSpec {
                limited_slip: true,
                spoiler: true,
                ..TrimSpec::new(
                    "B20",
                    "2.0",
                    wheel(15, 60, 195, 55, STREET),
                    "rim.alloy",
                    ["front-vented", "rear-disc"],
                )
            }
            .speedo(200),
            TrimSpec {
                limited_slip: true,
                spoiler: true,
                suspension: SPORT_KIT,
                ..TrimSpec::new(
                    "B16R",
                    "1.6R",
                    wheel(15, 60, 195, 55, SPORT),
                    "rim.alloy",
                    ["front-vented", "rear-disc"],
                )
            }
            .speedo(260),
        ],
    }
}

/// The small three-door hatch of the twenty-twenties, and its all-wheel-drive version
/// made for rallying.
fn pipit() -> Car {
    let chassis = Chassis {
        name: "Pipit".into(),
        class: "Hatchback".into(),
        about: "A small three-door hatch of the twenty-twenties: short and tall, a steep \
                tailgate under a falling roof, a thrifty 1.5 triple and front-wheel drive; \
                the 1.6 R4 is the one built for rallying, with a turbo triple, all four \
                wheels driven, a wider track under flared arches, 18-inch wheels and bigger \
                brakes"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: PIPIT_SHELL,
        mass_at: PIPIT_SHELL_AT,
        cg_height: 0.52,
        wheelbase: 2.56,
        track: [1.49, 1.49],
        // The 1.5's wheels (the model is built round them); the 1.6 R4 has its own (see
        // `items`).
        wheels: [
            wheel(15, 60, 185, 60, STREET),
            wheel(15, 60, 185, 60, STREET),
        ],
        // The wide-track subframes move the wheels out: with them, tires this wide need
        // the widebody arches (see `Wide`).
        room: [
            WheelRoom {
                diameter: 0.66,
                width: 225,
                min_rim: 14,
            },
            WheelRoom {
                diameter: 0.66,
                width: 225,
                min_rim: 14,
            },
        ],
        // Without the brakes (see `items`).
        hub: [5.0, 6.0],
        ride: [1.5, 1.7],
        damping: 0.32,
        bars: [
            bars(&[18, 20, 22, 24, 26], 1, 270.0),
            bars(&[14, 16, 18, 20, 22], 1, 340.0),
        ],
        camber: [-0.8, -1.2],
        // A front-drive car's.
        caster: 3.5,
        // A front-drive car's: the front's centre far back, so its line from the hub
        // still rises (anti-lift pulling away); the rear's for the wide wishbones (the
        // trailing arms have their own).
        side_angle: [4.0, 10.0],
        side_arm: [7.0, 2.5],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend (the rear's for the wide wishbones).
        bump_toe: [-1.0, 2.0],
        // The bushings: a modern hatch's. Toe-out at the front under cornering; the
        // trailing arms' bushings set to toe in a touch (a modern rear's), nothing with
        // braking; toe-in braking at the front.
        compliance_steer: [-0.15, 0.03],
        compliance_camber: [0.15, 0.1],
        recession: [2.0, 2.0],
        recession_steer: [0.03, 0.0],
        pressure: [2.4, 2.0],
        max_steer: 0.55,
        // Much, as a small town car's, for its tight turning circle.
        ackermann: 55.0,
        wheel_range: 540.0,
        // Cd ~0.31 on ~2.1 m².
        drag_area: 0.66,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 42.0,
            at: 2.1,
            height: 0.3,
        },
        // Room for the triple with its gearbox across the car, and for a four in its
        // place.
        bay: EngineBay {
            place: "front, transverse".into(),
            orientation: Orientation::Transverse,
            length: 0.8,
            width: 1.0,
            height: 0.68,
            engine_at: -0.12,
            gearbox_at: -0.12,
            header_room: 1.1,
        },
        tunnel: Tunnel::Kit,
        nose: Nose {
            intercoolers: 3,
            radiators: 4,
        },
        gearbox: gearbox(PIPIT_GEARBOX),
        final_drive: 3.9,
        engines: codes(&["T15", "T16T"]),
        paint: 14,
        body: Body {
            length: 4.0,
            width: 1.75,
            front_overhang: 0.8,
            floor: 0.15,
            // As its model (`tools/models/pipit.py`, sampled from its curves): a rounded
            // bumper under slim lamps, a short, high bonnet rising to the cowl, the belt
            // rising along the greenhouse and dipping into the tail; the tailgate leans
            // down from the rear glass's foot to the bumper standing out under it.
            deck: vec![
                [0.0, 0.3],
                [0.005, 0.4],
                [0.016, 0.48],
                [0.04, 0.535],
                [0.07, 0.57],
                [0.1, 0.615],
                [0.14, 0.668],
                [0.18, 0.705],
                [0.22, 0.732],
                [0.35, 0.79],
                [0.55, 0.85],
                [0.75, 0.9],
                [0.93, 0.935],
                [0.98, 0.925],
                [1.3, 0.943],
                [1.7, 0.968],
                [2.1, 0.995],
                [2.5, 1.025],
                [2.9, 1.056],
                [3.2, 1.065],
                [3.45, 1.054],
                [3.64, 1.005],
                [3.67, 1.0],
                [3.74, 0.93],
                [3.82, 0.83],
                [3.89, 0.725],
                [3.93, 0.665],
                [3.96, 0.648],
                [3.985, 0.627],
                [3.996, 0.575],
                [3.999, 0.465],
                [4.0, 0.34],
            ],
            // A windscreen set well back, the roof highest over the front seats and
            // falling to the rear, long door glass and a quarter window kicking up to a
            // raked rear edge, then a painted C pillar beside the steep rear glass.
            cabin: vec![
                [0.98, 0.95],
                [1.08, 1.012],
                [1.18, 1.079],
                [1.28, 1.141],
                [1.38, 1.201],
                [1.48, 1.26],
                [1.58, 1.317],
                [1.68, 1.37],
                [1.75, 1.403],
                [1.8, 1.42],
                [1.95, 1.448],
                [2.2, 1.46],
                [2.5, 1.456],
                [2.8, 1.44],
                [3.1, 1.415],
                [3.34, 1.385],
                [3.38, 1.34],
                [3.42, 1.293],
                [3.46, 1.245],
                [3.5, 1.196],
                [3.55, 1.135],
                [3.6, 1.075],
                [3.64, 1.03],
            ],
            nose: 0.8,
            tail: 0.88,
            plan: vec![],
            tumblehome: 0.766,
            openings: vec![],
            // Bumpers wrapping round the ends, their tops along the side's crease.
            bumpers: [0.3, 0.28],
            bumper_top: 0.62,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("pipit"),
        },
        eye: [2.0, 1.14, 0.36],
        insulation: 0.45,
        traffic: 0.9,
        // From the passenger's footwell to the hatch: the short trunk behind the rear
        // bench, the bench's place and the passenger seat's while they're out.
        hold: Hold {
            from: 1.6,
            left: -0.6,
            base: 0.2,
            areas: vec![
                area([15, 20], [0, 12], 3, 7, None),
                area([8, 15], [0, 12], 1, 9, Some("Rear bench")),
                area([0, 8], [7, 12], 0, 9, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        layout: Layout::HATCH,
        horn: Horn::Dual,
        cluster: standard_cluster(),
        // Struts in front; a beam's trailing arms at the rear, double wishbones under the
        // wide-track subframe with its differential.
        linkages: [Linkage::Strut, Linkage::Arm],
        shafts: [1500.0, 1500.0, 750.0],
        engine_subframe: true,
        // The 1.6 R4's: its track front and rear, and arches that take its 225s out
        // there.
        wide: Some(Wide {
            track: [0.05, 0.08],
            rear: Linkage::Wishbone,
            mass: [32.0, 48.0],
            arches: 80,
        }),
        brakes: scaled_brakes(&hatch_brakes(), 1.2, 15),
        trims: vec![
            TrimSpec::new(
                "T15",
                "1.5",
                wheel(15, 60, 185, 60, STREET),
                "rim.steel",
                ["front-vented", "rear-drum"],
            )
            .speedo(220),
            // The rally car for the road: the turbo triple, its six-speed with the centre
            // coupling, a prop shaft along the tunnel to the wide rear subframe's
            // differential, a limited slip in front, the wide front subframe, widebody
            // fenders and rear flares, 18s, the large front discs, rear discs and the roof
            // spoiler.
            TrimSpec {
                limited_slip: true,
                spoiler: true,
                awd: true,
                wide: true,
                gearbox: Some(PIPIT_AWD_GEARBOX),
                final_drive: Some(3.94),
                suspension: SPORT_KIT,
                fitted: &[("Silencer", "Sport")],
                ..TrimSpec::new(
                    "T16T",
                    "1.6 R4",
                    wheel(18, 80, 225, 40, SPORT),
                    "rim.alloy",
                    ["front-vented-large", "rear-disc"],
                )
            }
            .speedo(280),
        ],
    }
}

/// The rear-engined 2+2 coupé: a flat six hung behind the rear axle, a front trunk, a
/// long fastback roof over a pair of small rear seats; in three trims (user's decisions:
/// the 3.6, the 4.0 R and the 3.7 TT; see "Shrike" in `src/catalogue/CLAUDE.md`).
fn shrike() -> Car {
    let chassis = Chassis {
        name: "Shrike".into(),
        class: "Sports car".into(),
        about: "A rear-engined 2+2 coupé of the twenty-twenties: a flat six hung behind the \
                rear axle, a short front trunk, a long fastback roof and wide hips. The 3.6 \
                is the one for the road; the 4.0 R the one for the track, revving to 9000, \
                winged and wide; the 3.7 TT the fastest, twin-turbo and all four wheels \
                driven. All of them want 98 RON"
            .into(),
        // The bare shell, without the seats and the parts on it (see `items`).
        mass: SHRIKE_SHELL,
        mass_at: SHRIKE_SHELL_AT,
        cg_height: 0.46,
        wheelbase: 2.45,
        track: [1.59, 1.56],
        // The 3.6's staggered wheels (the model is built round them); the wide trims have
        // their own (see `items`).
        wheels: [
            wheel(19, 85, 235, 40, SPORT),
            wheel(20, 105, 305, 30, SPORT),
        ],
        // The wide-track subframes move the wheels out: with them, tires this wide need
        // the widebody arches (see `Wide`).
        room: [
            WheelRoom {
                diameter: 0.72,
                width: 255,
                min_rim: 18,
            },
            WheelRoom {
                diameter: 0.73,
                width: 315,
                min_rim: 19,
            },
        ],
        // Without the brakes (see `items`).
        hub: [6.0, 8.0],
        ride: [1.9, 1.75],
        damping: 0.34,
        bars: [
            bars(&[20, 22, 24, 26, 28], 4, 300.0),
            bars(&[16, 18, 20, 22, 24], 0, 280.0),
        ],
        camber: [-1.2, -2.0],
        // Much, as its kind's: the light nose's steering kept steady at speed.
        caster: 7.5,
        // Its kind's: some anti-dive and anti-lift, little anti-squat (with more the R's
        // tail came further round lifting off at 150 km/h, and at 12° traction control
        // hunted launching the 3.6).
        side_angle: [4.0, 8.0],
        side_arm: [3.5, 2.5],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend.
        bump_toe: [-1.0, 2.0],
        // The bushings: a sports car's, stiff. Toe-out at the front, toe-in at the rear
        // under cornering (both steer the car out of a bend; the tail-heavy car wants
        // it); none with the drive at the rear.
        compliance_steer: [-0.1, 0.06],
        compliance_camber: [0.1, 0.08],
        recession: [1.0, 1.0],
        recession_steer: [0.02, 0.0],
        pressure: [2.0, 2.15],
        max_steer: 0.56,
        // Little, as a sports car's: the front wheels work alike at speed.
        ackermann: 30.0,
        wheel_range: 450.0,
        // Cd ~0.30 on ~2.0 m², and the cooling air through the nose and round the engine
        // (its top speeds as the real cars of its kind).
        drag_area: 0.72,
        downforce_area: [0.0, 0.0],
        // In the nose, ahead of the front axle, under the front trunk's floor.
        tank: Tank {
            litres: 64.0,
            at: -0.15,
            height: 0.3,
        },
        // Behind the rear axle, along the car: the transaxle ahead of the engine, its
        // differential at the axle. Low: only a flat six fits under the engine lid.
        bay: EngineBay {
            place: "rear".into(),
            orientation: Orientation::Longitudinal,
            length: 0.8,
            width: 1.1,
            height: 0.6,
            engine_at: SHRIKE_ENGINE_AT,
            gearbox_at: 2.35,
            header_room: 1.2,
        },
        // Room along the floor for a prop shaft forward to the front axle (the TT's).
        tunnel: Tunnel::Factory,
        // The radiators and intercoolers in the nose, piped from the engine at the rear.
        nose: Nose {
            intercoolers: 3,
            radiators: 5,
        },
        gearbox: gearbox(SHRIKE_DCT),
        final_drive: 3.3,
        engines: codes(&["S36", "S40", "S37T"]),
        paint: 10,
        body: Body {
            length: 4.52,
            width: 1.852,
            front_overhang: 1.0,
            floor: 0.12,
            // As its model (`tools/models/shrike.py`, sampled from its curves): the
            // bumper's rounded nose under the lamps' band, the short front lid low between
            // the wings, the belt nearly level along the greenhouse to the quarter
            // windows' points, up the hips' crease to the rear glass's foot, then the
            // engine lid falling on in the roof's sweep to its lip, the tail panel under
            // it and the bumper's top sloping down to its face.
            deck: vec![
                [0.0, 0.47],
                [0.001, 0.545],
                [0.004, 0.56],
                [0.012, 0.568],
                [0.03, 0.578],
                [0.06, 0.598],
                [0.1, 0.625],
                [0.14, 0.648],
                [0.2, 0.668],
                [0.3, 0.698],
                [0.4, 0.727],
                [0.5, 0.754],
                [0.6, 0.779],
                [0.8, 0.826],
                [1.0, 0.866],
                [1.2, 0.899],
                [1.36, 0.925],
                [1.62, 0.922],
                [1.8, 0.915],
                [2.04, 0.92],
                [2.4, 0.93],
                [2.8, 0.942],
                [3.0, 0.95],
                [3.2, 0.959],
                [3.4, 0.967],
                [3.45, 0.972],
                [3.6, 0.951],
                [3.766, 0.942],
                [3.77, 1.057],
                [3.9, 1.019],
                [4.0, 0.989],
                [4.1, 0.958],
                [4.2, 0.927],
                [4.3, 0.893],
                [4.36, 0.868],
                [4.375, 0.86],
                [4.378, 0.853],
                [4.385, 0.843],
                [4.415, 0.802],
                [4.44, 0.77],
                [4.48, 0.716],
                [4.505, 0.678],
                [4.516, 0.648],
                [4.519, 0.635],
                [4.52, 0.5],
            ],
            // A short, steep windscreen (its foot swept ahead in the middle), the roof
            // peaking over the driver, the long rear glass falling ever steeper on to the
            // engine lid.
            cabin: vec![
                [1.36, 0.925],
                [1.4, 0.95],
                [1.48, 0.999],
                [1.56, 1.045],
                [1.64, 1.087],
                [1.72, 1.128],
                [1.8, 1.165],
                [1.88, 1.2],
                [1.96, 1.23],
                [2.0, 1.242],
                [2.04, 1.253],
                [2.08, 1.263],
                [2.12, 1.272],
                [2.2, 1.281],
                [2.3, 1.287],
                [2.4, 1.29],
                [2.5, 1.29],
                [2.6, 1.287],
                [2.7, 1.281],
                [2.8, 1.273],
                [2.9, 1.259],
                [3.0, 1.246],
                [3.1, 1.225],
                [3.2, 1.204],
                [3.3, 1.181],
                [3.4, 1.157],
                [3.5, 1.131],
                [3.6, 1.105],
                [3.7, 1.077],
                [3.766, 1.058],
            ],
            nose: 0.8,
            tail: 0.88,
            // A nose rounded far round, the front wings, a waist along the doors, the
            // rear hips the widest (over the 305s' outer faces), a tail rounded further
            // still (the model's half-width under the deck; the tips are lines across).
            plan: vec![
                [0.0, 0.1],
                [0.03, 0.272],
                [0.08, 0.43],
                [0.15, 0.585],
                [0.25, 0.731],
                [0.35, 0.808],
                [0.452, 0.848],
                [0.6, 0.898],
                [0.8, 0.918],
                [1.0, 0.918],
                [1.2, 0.917],
                [1.4, 0.913],
                [1.65, 0.899],
                [1.9, 0.89],
                [2.2, 0.886],
                [2.5, 0.886],
                [2.8, 0.89],
                [3.1, 0.925],
                [3.35, 0.933],
                [3.6, 0.933],
                [3.85, 0.926],
                [4.068, 0.832],
                [4.2, 0.766],
                [4.3, 0.689],
                [4.38, 0.6],
                [4.44, 0.463],
                [4.48, 0.296],
                [4.52, 0.1],
            ],
            // The roof (the side glass's top 0.55 m from the middle, the roof's panel
            // 0.49) over the cabin's base at the belt (0.735).
            tumblehome: 0.71,
            openings: vec![],
            bumpers: [0.3, 0.3],
            bumper_top: 0.58,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("shrike"),
        },
        // Checked against the model: 0.76 m behind the windscreen's foot at the sides
        // (the dash's front, `DASH_REACH` + 0.35 ahead, at 1.60 under the belt at 0.92;
        // its top 0.17 under the eye at 0.89), 0.23 under the roof, the roof lining (the
        // cabin from 2.12 to 3.0, lowest 1.246 at its rear end) 0.18 over it.
        eye: [2.38, 1.06, 0.37],
        // Its shell is lined less than a grand tourer's: the engine comes through.
        insulation: 0.4,
        traffic: 0.4,
        // The front trunk, the small rear seats' place while they're out and the
        // passenger seat's.
        hold: Hold {
            from: 0.3,
            left: -0.5,
            base: 0.25,
            areas: vec![
                area([0, 9], [0, 10], 0, 4, None),
                area([25, 29], [1, 10], 1, 6, Some("Rear bench")),
                area([19, 24], [7, 11], 0, 7, Some("Passenger seat")),
            ],
        },
    };
    // The 3.6: a limited slip and sport tires (with the street compound or an open
    // differential it swung its tail out hard lifting off in a fast bend).
    let base = TrimSpec {
        limited_slip: true,
        wheels: [
            wheel(19, 85, 235, 40, SPORT),
            wheel(20, 105, 305, 30, SPORT),
        ],
        ..TrimSpec::new(
            "S36",
            "3.6",
            wheel(19, 85, 235, 40, SPORT),
            "rim.alloy",
            ["front-vented", "rear-vented"],
        )
    };
    // The wide trims: widebody fenders, welded rear flares and the wide-track subframes,
    // 20s on sport tires, the large brakes, a limited slip, the sport suspension. The
    // tires staggered further than the 3.6's, the rears the widest there are: on 255/325s
    // (less stagger than the 3.6's 235/305) the tail-heavy car's rears ran out of grip
    // before the fronts, so turning in off the gas, or lifting or braking in a fast bend,
    // spun it (`sim/spins.rs`).
    let wide = TrimSpec {
        wheels: [
            wheel(20, 85, 245, 35, SPORT),
            wheel(20, 110, 345, 30, SPORT),
        ],
        brakes: ["front-vented-large", "rear-vented-large"],
        limited_slip: true,
        wide: true,
        suspension: SPORT_KIT,
        ..base.clone()
    };
    // The R: the high-revving 4.0, a shorter final drive, the light sound deadening (user's
    // decision), the fixed rear wing.
    let r = TrimSpec {
        engine: "S40".into(),
        name: "4.0 R".into(),
        gearbox: Some(SHRIKE_R_DCT),
        final_drive: Some(4.7),
        light_deadening: true,
        wing: true,
        ..wide.clone()
    };
    // The TT: the twin-turbo 3.7 driving all four wheels, the transaxle's output through
    // the controlled coupling (the reactive one, pulling the axles together braking, braked
    // the rears with the fronts and spun it braking in a fast bend) and a prop shaft
    // forward to an open front differential.
    let tt = TrimSpec {
        engine: "S37T".into(),
        name: "3.7 TT".into(),
        gearbox: Some(SHRIKE_AWD_DCT),
        final_drive: Some(3.15),
        awd: true,
        centre: Some("centre.controlled"),
        spoiler: true,
        ..wide.clone()
    };
    // The 3.6 with the six-speed manual (user's decision: the only one with a choice).
    let manual = TrimSpec {
        name: "3.6 manual".into(),
        gearbox: Some(SHRIKE_GEARBOX),
        final_drive: Some(3.44),
        ..base.clone()
    };
    Car {
        chassis,
        layout: Layout {
            bonnet: "Front lid",
            lid: "Engine lid",
            spoiler: "Rear spoiler",
            ..Layout::HATCH
        },
        horn: Horn::Dual,
        cluster: shrike_cluster(),
        // Struts in front, multi-link at the rear (wishbones stand in for it).
        linkages: [Linkage::Strut, Linkage::Wishbone],
        shafts: [5800.0, 7600.0, 4800.0],
        engine_subframe: false,
        wide: Some(Wide {
            track: [0.02, 0.05],
            rear: Linkage::Wishbone,
            mass: [34.0, 52.0],
            arches: 80,
        }),
        // Rear-engined: the rears carry more of the braking than a front-engined car's, but
        // the large ones (the wide trims') no more than the small: with more on the rears the
        // wide cars spun braking in a fast bend near the grip.
        brakes: vec![
            (
                "front-vented",
                "Vented front disc brake, four-piston",
                11.0,
                brake(2000.0, 19, 5000.0, [14.0, 3.2], 700.0, 700.0),
            ),
            (
                "front-vented-large",
                "Large vented front disc brake, six-piston",
                13.0,
                brake(2400.0, 20, 6200.0, [16.0, 3.8], 730.0, 850.0),
            ),
            (
                "rear-vented",
                "Vented rear disc brake, four-piston",
                9.0,
                brake(1100.0, 19, 4000.0, [10.0, 2.4], 690.0, 550.0),
            ),
            (
                "rear-vented-large",
                "Large vented rear disc brake, four-piston",
                10.0,
                brake(1100.0, 20, 4800.0, [12.0, 2.8], 710.0, 650.0),
            ),
        ],
        trims: vec![
            base.speedo(300),
            r.speedo(320),
            tt.speedo(380),
            manual.speedo(300),
        ],
    }
}

/// The Shrike's bare shell (kg), where its centre is, and where the engine's is (m behind
/// the front axle: behind the rear one).
const SHRIKE_SHELL: f32 = 750.0;
const SHRIKE_SHELL_AT: f32 = 1.2;
const SHRIKE_ENGINE_AT: f32 = 2.8;

/// The Pipit's bare shell (kg) and where its centre is behind the front axle (m).
const PIPIT_SHELL: f32 = 478.0;
const PIPIT_SHELL_AT: f32 = 1.07;

/// The hatch's brakes; the later, heavier cars' are its kinds made for their weight and
/// wheels (`scaled_brakes`).
fn hatch_brakes() -> Vec<BrakeDef> {
    vec![
        (
            "front-solid",
            "Solid front disc brake",
            8.0,
            brake(950.0, 13, 2300.0, [6.0, 1.2], 620.0, 300.0),
        ),
        (
            "front-vented",
            "Vented front disc brake",
            10.0,
            brake(1100.0, 14, 3000.0, [10.0, 2.4], 660.0, 400.0),
        ),
        (
            "front-big",
            "Big front brake kit, four-piston",
            12.0,
            brake(1400.0, 15, 4200.0, [14.0, 3.2], 720.0, 600.0),
        ),
        (
            "rear-drum",
            "Rear drum brake",
            7.0,
            brake(190.0, 13, 2600.0, [5.0, 0.6], 560.0, 250.0),
        ),
        (
            "rear-disc",
            "Rear disc brake",
            6.0,
            brake(230.0, 13, 1800.0, [6.0, 1.2], 640.0, 200.0),
        ),
    ]
}

/// The V10 roadster.
fn merrow() -> Car {
    let chassis = Chassis {
        name: "Merrow".into(),
        class: "Roadster".into(),
        about: "An early-nineties open two-seater built round an eight-litre V10: a long, low \
                bonnet, the engine set back behind the front axle, wide tires at the back, \
                side pipes and no roof to speak of"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: 537.8,
        mass_at: 1.42,
        cg_height: 0.46,
        wheelbase: 2.44,
        track: [1.52, 1.54],
        wheels: [
            wheel(17, 95, 275, 40, STREET),
            wheel(17, 115, 335, 35, STREET),
        ],
        room: [
            WheelRoom {
                diameter: 0.7,
                width: 295,
                min_rim: 17,
            },
            WheelRoom {
                diameter: 0.71,
                width: 345,
                min_rim: 17,
            },
        ],
        // Without the brakes (see `items`).
        hub: [13.0, 20.0],
        ride: [1.45, 1.6],
        damping: 0.3,
        bars: [
            bars(&[24, 26, 28, 30, 32], 2, 200.0),
            bars(&[16, 18, 20, 22, 24], 2, 300.0),
        ],
        camber: [-0.8, -1.0],
        // More than the Vireo's: rear-drive, and its nose is light.
        caster: 5.0,
        // A rear-drive car's: some anti-dive, the rear's line from the hub rising for
        // anti-squat.
        side_angle: [4.0, 12.0],
        side_arm: [3.5, 2.5],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend.
        bump_toe: [-1.0, 2.0],
        // The bushings: a sports car's, stiff. Toe-out at the front, toe-in at the rear
        // under cornering (both steer the car out of a bend); none with the drive at the
        // rear.
        compliance_steer: [-0.1, 0.04],
        compliance_camber: [0.1, 0.08],
        recession: [1.0, 1.0],
        recession_steer: [0.02, 0.0],
        pressure: [2.1, 1.85],
        max_steer: 0.5,
        // Little, as a sports car's: the front wheels work alike at speed.
        ackermann: 25.0,
        wheel_range: 540.0,
        drag_area: 0.82,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 85.0,
            at: 2.15,
            height: 0.35,
        },
        bay: EngineBay {
            place: "front-mid, longitudinal".into(),
            orientation: Orientation::Longitudinal,
            length: 0.98,
            width: 0.92,
            // Room for a twin-cam four's head too (a K through an adapter plate).
            height: 0.7,
            engine_at: 0.42,
            gearbox_at: 1.25,
            header_room: 0.8,
        },
        tunnel: Tunnel::Factory,
        nose: Nose {
            intercoolers: 4,
            radiators: 8,
        },
        gearbox: 2,
        final_drive: 3.07,
        engines: codes(&["R80"]),
        paint: 18,
        body: Body {
            length: 4.45,
            width: 1.92,
            front_overhang: 0.95,
            floor: 0.12,
            // As its model (`tools/models/merrow.py`): a raked nose over the bumper's mouth,
            // a very long bonnet (the top of its bulge) rising to the cowl, the doors' tops
            // through the cockpit, a high rear deck between the haunches and a short tail
            // falling nearly upright to the bumper.
            deck: vec![
                [0.0, 0.19],
                [0.008, 0.24],
                [0.025, 0.29],
                [0.05, 0.335],
                [0.09, 0.385],
                [0.14, 0.43],
                [0.2, 0.478],
                [0.28, 0.53],
                [0.36, 0.568],
                [0.44, 0.588],
                [0.55, 0.625],
                [0.8, 0.69],
                [1.1, 0.738],
                [1.4, 0.778],
                [1.65, 0.806],
                [1.8, 0.82],
                [1.88, 0.828],
                [1.92, 0.832],
                [2.2, 0.838],
                [2.5, 0.842],
                [2.8, 0.85],
                [2.95, 0.862],
                [3.16, 0.897],
                [3.4, 0.89],
                [3.8, 0.902],
                [4.1, 0.902],
                [4.22, 0.893],
                [4.29, 0.877],
                [4.335, 0.852],
                [4.37, 0.815],
                [4.4, 0.75],
                [4.425, 0.665],
                [4.438, 0.6],
                [4.446, 0.52],
                [4.449, 0.45],
                [4.45, 0.4],
            ],
            // The windscreen's foot and top: no roof.
            cabin: vec![[1.88, 0.828], [2.36, 1.115]],
            nose: 0.76,
            tail: 0.9,
            plan: vec![],
            tumblehome: 0.9,
            // The cockpit, from behind the windscreen's foot to behind the seats.
            openings: vec![[1.92, 3.16, 0.66]],
            bumpers: [0.36, 0.3],
            bumper_top: 0.42,
            side_pipes: true,
            open_wheels: false,
            model: super::models::fingerprint("merrow"),
        },
        eye: [2.68, 0.98, 0.36],
        insulation: 0.15,
        // Rare in traffic: about one car in fifty.
        traffic: 0.15,
        // A small trunk under the boot lid, over the rear axle, and the passenger seat's
        // place while it's out.
        hold: Hold {
            from: 2.4,
            left: -0.6,
            base: 0.2,
            areas: vec![
                area([10, 19], [1, 11], 2, 6, None),
                area([0, 7], [7, 12], 0, 6, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        layout: Layout::ROADSTER,
        horn: Horn::Dual,
        cluster: standard_cluster(),
        linkages: [Linkage::Wishbone; 2],
        shafts: [0.0, 2600.0, 1700.0],
        engine_subframe: false,
        wide: None,
        // A heavy, fast car's: big vented discs all round, behind 17" wheels.
        brakes: vec![
            (
                "front-vented",
                "Vented front disc brake, four-piston",
                14.0,
                brake(1500.0, 17, 5600.0, [16.0, 3.6], 720.0, 800.0),
            ),
            (
                "rear-vented",
                "Vented rear disc brake",
                10.0,
                brake(720.0, 17, 3600.0, [10.0, 2.4], 680.0, 500.0),
            ),
        ],
        trims: vec![
            TrimSpec {
                wheels: [
                    wheel(17, 95, 275, 40, SPORT),
                    wheel(17, 115, 335, 35, SPORT),
                ],
                limited_slip: true,
                suspension: SPORT_KIT,
                ..TrimSpec::new(
                    "R80",
                    "R80",
                    wheel(17, 95, 275, 40, SPORT),
                    "rim.alloy",
                    ["front-vented", "rear-vented"],
                )
            }
            .speedo(300),
        ],
    }
}

/// The formula car: a single seater of the early nineties the size of the junior series,
/// a K20R behind the driver and a transaxle at the rear axle, wings at both ends and a
/// shaped floor: grip that grows with the square of the speed.
fn skerry() -> Car {
    let chassis = Chassis {
        name: "Skerry".into(),
        class: "Formula".into(),
        about: "A single-seat formula car of the early nineties, the size of the junior \
                series: a two-litre four behind the driver, open wheels, wings at both ends \
                and a shaped floor that press it onto the road harder the faster it goes"
            .into(),
        // The bare shell, without the seat and the parts on it (see `items`): the tub,
        // floor and sidepods.
        mass: 109.0,
        mass_at: 1.5,
        cg_height: 0.3,
        wheelbase: 2.75,
        track: [1.56, 1.5],
        wheels: [wheel(13, 85, 235, 40, RACE), wheel(13, 105, 295, 45, RACE)],
        // Open wheels: only the suspension and the bodywork beside them limit their size.
        room: [
            WheelRoom {
                diameter: 0.6,
                width: 285,
                min_rim: 13,
            },
            WheelRoom {
                diameter: 0.66,
                width: 345,
                min_rim: 13,
            },
        ],
        // Without the brakes (see `items`).
        hub: [6.0, 11.0],
        ride: [3.2, 3.6],
        damping: 0.5,
        bars: [
            bars(&[14, 16, 18, 20, 22], 2, 900.0),
            bars(&[10, 12, 14, 16, 18], 2, 700.0),
        ],
        camber: [-2.5, -1.5],
        // A single-seater's.
        caster: 5.0,
        // A single-seater's: little of either.
        side_angle: [2.0, 6.0],
        side_arm: [3.0, 4.0],
        // Little: a single-seater's, a touch of toe-in in bump at the rear.
        bump_toe: [0.0, 1.0],
        // Rod ends, not rubber: next to nothing gives (the uprights and the arms' own
        // flex).
        compliance_steer: [-0.02, 0.0],
        compliance_camber: [0.02, 0.02],
        recession: [0.1, 0.1],
        recession_steer: [0.0, 0.0],
        pressure: [1.4, 1.4],
        max_steer: 0.38,
        // Next to none, as a single-seater's: it turns no tight corners, and at speed both
        // fronts slip alike.
        ackermann: 10.0,
        wheel_range: 240.0,
        // The tub, the open wheels and the driver's head in the air; the wings' drag is
        // theirs (`items`).
        drag_area: 0.62,
        downforce_area: [0.0, 0.0],
        tank: Tank {
            litres: 40.0,
            at: 1.62,
            height: 0.25,
        },
        bay: EngineBay {
            place: "middle, longitudinal".into(),
            orientation: Orientation::Longitudinal,
            length: 0.8,
            // The primaries run back beside the engine over the floor: the K20R's long
            // tubes fit.
            width: 0.92,
            height: 0.72,
            engine_at: 1.95,
            gearbox_at: 2.6,
            header_room: 1.0,
        },
        tunnel: Tunnel::Never,
        nose: Nose {
            intercoolers: 3,
            radiators: 4,
        },
        gearbox: gearbox("K 6-speed close-ratio (transaxle)"),
        // The K20R's limit in sixth past where the drag stops it.
        final_drive: 3.6,
        engines: codes(&["K20R", "K20S"]),
        paint: 13,
        body: Body {
            length: 4.2,
            width: 0.92,
            front_overhang: 0.9,
            // Lower, the collision box (out to the wheels) meets the road as it rolls.
            floor: 0.1,
            // As its model (`tools/models/skerry.py`): the nose rising from its tip to
            // the scuttle, the cockpit's rim, the airbox over the roll hoop behind the
            // driver's head and the engine cover falling to the gearbox.
            deck: vec![
                [0.0, 0.24],
                [0.05, 0.29],
                [0.2, 0.33],
                [0.5, 0.39],
                [0.9, 0.45],
                [1.3, 0.52],
                [1.55, 0.6],
                [1.62, 0.64],
                [2.0, 0.62],
                [2.45, 0.62],
                [2.5, 0.8],
                [2.6, 0.98],
                [2.75, 1.0],
                [3.0, 0.93],
                [3.3, 0.8],
                [3.6, 0.64],
                [3.9, 0.52],
                [4.05, 0.46],
                [4.2, 0.4],
            ],
            // No windscreen.
            cabin: vec![],
            nose: 0.2,
            tail: 0.35,
            // The narrow nose, the tub at the cockpit, the sidepods (the shell's) and the
            // engine cover tapering to the gearbox (no wings).
            plan: vec![
                [0.0, 0.1],
                [0.3, 0.13],
                [0.9, 0.18],
                [1.3, 0.24],
                [1.6, 0.3],
                [1.85, 0.3],
                [1.95, 0.44],
                [2.2, 0.46],
                [2.9, 0.46],
                [3.1, 0.4],
                [3.25, 0.31],
                [3.5, 0.26],
                [3.8, 0.2],
                [4.2, 0.16],
            ],
            tumblehome: 0.9,
            // The cockpit.
            openings: vec![[1.62, 2.48, 0.24]],
            bumpers: [0.9, 0.25],
            bumper_top: 0.45,
            side_pipes: false,
            open_wheels: true,
            model: super::models::fingerprint("skerry"),
        },
        // The driver lies back in the middle, the head over the cockpit's rim.
        eye: [2.33, 0.86, 0.0],
        insulation: 0.0,
        // Never in traffic.
        traffic: 0.0,
        // Nowhere to carry anything.
        hold: Hold {
            from: 0.0,
            left: 0.0,
            base: 0.0,
            areas: vec![],
        },
    };
    // Slicks' size on the race compound, its own brakes, a limited slip in the transaxle;
    // the wings come with its body (`trims`). The 2.0S: the supercharged K20S on the dog
    // box, otherwise the same.
    let two_litre = TrimSpec {
        wheels: [wheel(13, 85, 235, 40, RACE), wheel(13, 105, 295, 45, RACE)],
        limited_slip: true,
        ..TrimSpec::new(
            "K20R",
            "2.0",
            wheel(13, 85, 235, 40, RACE),
            "rim.alloy",
            ["front-vented", "rear-vented"],
        )
    };
    let supercharged = TrimSpec {
        engine: "K20S".into(),
        name: "2.0S".into(),
        gearbox: Some(SKERRY_DOG_BOX),
        ..two_litre.clone()
    };
    Car {
        chassis,
        layout: Layout {
            lid: "Engine cover",
            spoiler: "Rear wing",
            rear_bench: false,
            formula: true,
            ..Layout::HATCH
        },
        horn: Horn::Single,
        cluster: standard_cluster(),
        linkages: [Linkage::Wishbone; 2],
        shafts: [2000.0, 2000.0, 1000.0],
        engine_subframe: false,
        wide: None,
        // The formula car's: vented discs all round behind 13" wheels, light and
        // strong, made for the grip the wings give at speed.
        brakes: vec![
            (
                "front-vented",
                "Vented front disc brake, four-piston",
                5.0,
                brake(1250.0, 13, 3200.0, [14.0, 3.6], 760.0, 500.0),
            ),
            (
                "rear-vented",
                "Vented rear disc brake",
                4.0,
                brake(800.0, 13, 2600.0, [12.0, 3.0], 740.0, 400.0),
            ),
        ],
        trims: vec![two_litre.speedo(240), supercharged.speedo(280)],
    }
}

/// The small roadster: a light open two-seater of the late eighties, a 1.6 twin-cam set
/// back along the nose, the rear wheels driven, pop-up lamps.
fn linnet() -> Car {
    let chassis = Chassis {
        name: "Linnet".into(),
        class: "Roadster".into(),
        about: "A small, light open two-seater of the late eighties: a 1.6 twin-cam set back \
                along a short nose with pop-up lamps, a short-throw five-speed, the rear \
                wheels driven, the soft top folded behind the seats; little power and \
                nothing to carry it"
            .into(),
        // The bare shell: without the seats and the parts on it (see `items`).
        mass: 374.8,
        mass_at: 1.15,
        cg_height: 0.45,
        wheelbase: 2.265,
        track: [1.41, 1.43],
        wheels: [wheel(14, 55, 185, 60, STREET); 2],
        room: [
            WheelRoom {
                diameter: 0.62,
                width: 215,
                min_rim: 14,
            },
            WheelRoom {
                diameter: 0.62,
                width: 215,
                min_rim: 14,
            },
        ],
        // Without the brakes (see `items`).
        hub: [10.0, 14.0],
        ride: [1.45, 1.55],
        damping: 0.3,
        bars: [
            bars(&[16, 18, 19, 20, 22, 24], 2, 300.0),
            bars(&[0, 11, 13, 15, 17], 1, 250.0),
        ],
        camber: [-0.8, -1.2],
        // A light rear-drive roadster's.
        caster: 4.5,
        // A rear-drive roadster's: some anti-dive, the rear's line from the hub rising
        // for anti-squat.
        side_angle: [4.0, 12.0],
        side_arm: [3.5, 2.5],
        // A little toe-out in bump at the front, toe-in in bump at the rear: as it rolls,
        // both steer the car out of a bend.
        bump_toe: [-1.0, 2.0],
        // The bushings: a light roadster's, firm-ish. Toe-out at the front, toe-in at the
        // rear under cornering (both steer the car out of a bend); none with the drive at
        // the rear.
        compliance_steer: [-0.12, 0.05],
        compliance_camber: [0.12, 0.1],
        recession: [1.5, 1.5],
        recession_steer: [0.02, 0.0],
        // The rear's a little high for its load, for a touch more understeer.
        pressure: [2.25, 2.2],
        max_steer: 0.58,
        // Partial, as a light roadster's.
        ackermann: 35.0,
        wheel_range: 540.0,
        // Cd ~0.47 with the top down (0.38 with it up) on ~1.7 m², no downforce.
        drag_area: 0.8,
        downforce_area: [0.0, 0.0],
        // Behind the seats, over the rear axle.
        tank: Tank {
            litres: 45.0,
            at: 2.05,
            height: 0.4,
        },
        // Along the nose, the engine set back behind the front axle.
        bay: EngineBay {
            place: "front-mid, longitudinal".into(),
            orientation: Orientation::Longitudinal,
            length: 0.8,
            width: 0.9,
            height: 0.7,
            engine_at: 0.25,
            gearbox_at: 0.85,
            header_room: 0.96,
        },
        tunnel: Tunnel::Factory,
        nose: Nose {
            intercoolers: 1,
            radiators: 3,
        },
        gearbox: gearbox("5-speed (inline, N pattern)"),
        final_drive: 4.3,
        engines: codes(&["N16"]),
        paint: 19,
        body: Body {
            length: 3.95,
            width: 1.675,
            front_overhang: 0.85,
            floor: 0.12,
            // As its model (`tools/models/linnet.py`, sampled from its curves): a low nose
            // over the bumper's mouth, the pop-up lids' panel, the short bonnet rising to
            // the cowl, the doors' tops through the cockpit, the rear deck and the boot
            // lid's ducktail, the tail panel down to the bumper.
            deck: vec![
                [0.0, 0.33],
                [0.008, 0.39],
                [0.025, 0.44],
                [0.05, 0.485],
                [0.08, 0.52],
                [0.12, 0.55],
                [0.17, 0.572],
                [0.3, 0.6],
                [0.42, 0.618],
                [0.55, 0.636],
                [0.75, 0.665],
                [1.0, 0.705],
                [1.25, 0.74],
                [1.55, 0.78],
                [1.62, 0.79],
                [1.66, 0.798],
                [2.0, 0.81],
                [2.5, 0.82],
                [2.85, 0.83],
                [2.98, 0.832],
                [3.3, 0.842],
                [3.6, 0.852],
                [3.78, 0.861],
                [3.84, 0.862],
                [3.86, 0.85],
                [3.88, 0.81],
                [3.9, 0.76],
                [3.915, 0.7],
                [3.925, 0.64],
                [3.938, 0.58],
                [3.945, 0.52],
                [3.948, 0.47],
                [3.95, 0.42],
            ],
            // The windscreen's foot and top: no roof.
            cabin: vec![[1.62, 0.794], [2.02, 1.12]],
            nose: 0.75,
            tail: 0.85,
            plan: vec![],
            tumblehome: 0.9,
            // The cockpit, from behind the windscreen's foot to behind the seats.
            openings: vec![[1.66, 2.85, 0.6]],
            bumpers: [0.25, 0.22],
            bumper_top: 0.55,
            side_pipes: false,
            open_wheels: false,
            model: super::models::fingerprint("linnet"),
        },
        eye: [2.4, 0.98, 0.33],
        insulation: 0.15,
        traffic: 0.5,
        // A small boot under the lid behind the tank, and the passenger seat's place while
        // it's out.
        hold: Hold {
            from: 2.1,
            left: -0.6,
            base: 0.2,
            areas: vec![
                area([9, 17], [1, 11], 2, 6, None),
                area([0, 7], [7, 12], 0, 6, Some("Passenger seat")),
            ],
        },
    };
    Car {
        chassis,
        layout: Layout::ROADSTER,
        horn: Horn::Single,
        cluster: standard_cluster(),
        linkages: [Linkage::Wishbone; 2],
        shafts: [0.0, 1400.0, 700.0],
        engine_subframe: false,
        wide: None,
        // The small roadster's: vented discs in front and solid ones at the rear behind
        // 14" wheels, light; a four-piston kit at tuning shops (15" wheels).
        brakes: vec![
            (
                "front-vented",
                "Vented front disc brake",
                8.0,
                brake(1050.0, 14, 2800.0, [10.0, 2.4], 660.0, 380.0),
            ),
            (
                "front-big",
                "Big front brake kit, four-piston",
                11.0,
                brake(1400.0, 15, 4200.0, [14.0, 3.2], 720.0, 600.0),
            ),
            (
                "rear-disc",
                "Rear disc brake",
                6.0,
                brake(400.0, 14, 2000.0, [6.0, 1.2], 640.0, 250.0),
            ),
        ],
        // The 1.6 on 14" alloys, discs all round, an open differential.
        trims: vec![
            TrimSpec::new(
                "N16",
                "1.6",
                wheel(14, 55, 185, 60, STREET),
                "rim.alloy",
                ["front-vented", "rear-disc"],
            )
            .speedo(200),
        ],
    }
}

fn area(along: [u8; 2], across: [u8; 2], floor: u8, ceiling: u8, seat: Option<&str>) -> Area {
    Area {
        along,
        across,
        floor,
        ceiling,
        seat: seat.map(String::from),
    }
}

#[cfg(test)]
mod tests {
    use crate::catalogue::{Bolting, DEFAULT_CHASSIS, builtin};
    use crate::chassis::{CarBuild, Misfit};
    use crate::physics::engine::maps::EngineMaps;
    use crate::physics::engine::parts::Parts;
    use crate::wheels::{Rim, TireSize};

    fn family(code: &str) -> usize {
        builtin().find_engine(code).expect("an engine").0
    }

    #[test]
    fn factory_cars_are_complete() {
        let catalogue = builtin();
        assert_eq!(catalogue.chassis[DEFAULT_CHASSIS].name, "Vireo");
        for (index, made) in catalogue.chassis.iter().enumerate() {
            let build = CarBuild::factory(index);
            assert!(
                catalogue
                    .gearboxes_for(made)
                    .any(|gearbox| gearbox == made.gearbox)
            );
            assert!(!catalogue.paints[made.paint].shop);
            // The factory's wheels fit, on the sizes on offer.
            for (room, wheel) in made.room.iter().zip(&made.wheels) {
                assert_eq!(room.misfit(wheel), None, "{}", made.name);
                assert!(Rim::all().any(|rim| rim == wheel.rim), "{}", made.name);
                assert!(TireSize::all().any(|tire| tire == wheel.tire));
            }
            for (option, code) in made.engines.iter().enumerate() {
                // The factory's engines fit without a swap subframe or an adapter, with
                // their own exhaust manifold: their maps come baked with the game.
                let fit = made.fit(&catalogue, family(code)).expect("it fits");
                assert!(!fit.swap);
                assert_eq!(
                    catalogue.bolting(made.gearbox, family(code)),
                    Bolting::Direct
                );
                let parts = build.factory_engine(option);
                let hardware = parts.hardware();
                let free = Parts::factory(code).unwrap().hardware();
                assert_eq!(
                    hardware.exhaust.manifold.primary_length, free.exhaust.manifold.primary_length,
                    "{} with the {code}",
                    made.name
                );
                assert!(EngineMaps::stock(&hardware).is_some());
            }
            // The bay's place matches where the engine sits.
            let at = made.bay.engine_at / made.wheelbase;
            let place = &made.bay.place;
            assert_eq!(place.starts_with("front"), at < 0.3, "{}", made.name);
            assert_eq!(place == "rear", at > 1.0, "{}", made.name);
        }
    }

    /// The hot hatch with its bay `by` metres narrower (across the car).
    fn narrowed(by: f32) -> crate::chassis::Chassis {
        let mut made = builtin().chassis[DEFAULT_CHASSIS].clone();
        made.bay.width -= by;
        made
    }

    #[test]
    fn space_decides_what_fits() {
        let catalogue = builtin();
        let four = family("B16");
        let fit = catalogue.chassis[DEFAULT_CHASSIS].fit(&catalogue, four);
        assert!(!fit.expect("its own engine fits").swap);
        // A K-series four goes in too (the swap needs a subframe), its headers shorter
        // than the K20R's long tubes: a K20R swapped in needs its maps worked out.
        let k = catalogue.chassis[DEFAULT_CHASSIS]
            .fit(&catalogue, family("K20R"))
            .expect("a K fits the hatch");
        assert!(k.swap && k.header_room < 0.96, "{k:?}");
        // Across the car, the gearbox sits on the end of the crank.
        assert_eq!(
            narrowed(0.1).fit(&catalogue, four),
            Err(Misfit(
                "4 cm too wide for the front, transverse bay".to_string()
            ))
        );
    }

    #[test]
    fn tight_bays_shorten_the_headers() {
        // A four filling the bay from front to back leaves room only for short
        // primaries, and its maps aren't the factory's any more: the manifold is part of
        // the cylinder side.
        let catalogue = builtin();
        let four = family("B16");
        let roomy = catalogue.chassis[DEFAULT_CHASSIS]
            .fit(&catalogue, four)
            .unwrap();
        let mut tight = builtin().chassis[DEFAULT_CHASSIS].clone();
        tight.bay.length = catalogue.families[four].width;
        let tight = tight.fit(&catalogue, four).unwrap();
        assert!(tight.header_room < roomy.header_room);
        let mut parts = Parts::factory("B16").unwrap();
        parts.header_room = tight.header_room;
        let hardware = parts.hardware();
        assert_eq!(hardware.exhaust.manifold.primary_length, tight.header_room);
        assert!(EngineMaps::stock(&hardware).is_none());
    }

    #[test]
    fn the_roadster_is_a_heavy_v10_driving_its_rear_wheels() {
        use crate::car::CarSetup;
        use crate::chassis::{GearboxKind, Orientation};
        use crate::physics::drivetrain::{Differential, Drive};
        let catalogue = builtin();
        let merrow = catalogue.find_chassis("Merrow").expect("the roadster");
        let setup = CarSetup::factory(merrow, 0);
        let full = setup.tank.litres;
        let (mass, front) = (
            setup.kerb_mass_with(full),
            setup.kerb_front_weight_with(full),
        );
        let hardware = setup.engine.parts.hardware();
        println!(
            "Merrow: {mass:.0} kg full, {:.1} % front, {:.1} kg/kW",
            front * 100.0,
            mass / 305.0
        );
        assert!((1400.0..1500.0).contains(&mass), "{mass} kg");
        assert!((0.46..0.52).contains(&front), "{front} at the front");
        assert_eq!(hardware.name, "R80 8.0 V10");
        let made = &catalogue.chassis[merrow];
        assert_eq!(setup.engine.drive, Drive::Rear);
        assert_eq!(made.bay.orientation, Orientation::Longitudinal);
        assert_eq!(setup.engine.differentials[1], Differential::LIMITED_SLIP);
        // Its gearbox takes the V10's torque, and only inline gearboxes go in (the D and H
        // series' too: it bolts to their engines only).
        assert_eq!(setup.build.gearbox().kind, GearboxKind::Inline);
        assert!(setup.engine.gearbox_torque >= 640.0 && setup.engine.clutch_torque >= 650.0);
        let boxes: Vec<&str> = (catalogue.gearboxes_for(made))
            .map(|g| catalogue.gearboxes[g].name.as_str())
            .collect();
        assert_eq!(
            boxes,
            [
                "6-speed heavy duty (inline)",
                "6-speed (inline, H/D pattern)",
                "10-speed automatic (inline, H/D pattern)",
                "4-speed (inline, F pattern)",
                "3-speed automatic (inline, F pattern)",
                "5-speed (inline, N pattern)",
            ]
        );
        // Wider tires at the back, on 17" rims.
        let [f, r] = setup.build.wheels;
        assert_eq!(
            (f.tire.label(), r.tire.label()),
            ("275/40 R17".into(), "335/35 R17".into())
        );
        // The V10 goes into the roadster, not into the hatch.
        let vee = family("R80");
        assert!(
            catalogue.chassis[DEFAULT_CHASSIS]
                .fit(&catalogue, vee)
                .is_err()
        );
        assert!(made.fit(&catalogue, vee).is_ok());
        // Rare in traffic: one car in 40 to 80.
        let all: f32 = catalogue.chassis.iter().map(|c| c.traffic).sum();
        let one_in = all / made.traffic;
        assert!(
            (40.0..80.0).contains(&one_in),
            "one traffic car in {one_in}"
        );
    }

    #[test]
    fn the_k_gearboxes_take_their_engines() {
        let catalogue = builtin();
        let k = |name: &str| {
            let g = (catalogue.gearboxes.iter())
                .position(|g| g.name == format!("K {name} (transverse)"))
                .unwrap_or_else(|| panic!("the K {name}"));
            &catalogue.gearboxes[g]
        };
        // Stock engines with margin (K20 211 N·m, K20R 229, K24 245; the K20R's head on
        // the K24 271 in the close-ratio box).
        assert!(k("5-speed").torque >= 240.0);
        for name in ["5-speed long", "5-speed short", "5-speed AWD"] {
            assert!(k(name).torque >= 280.0, "{name}");
        }
        assert!(k("6-speed close-ratio").torque >= 300.0);
        // The saloon's is longer than the hatch's, the box's shorter, the hot hatch's
        // closer (the same span in six gears, its biggest step smaller).
        let top = |name: &str| *k(name).gears.last().unwrap();
        assert!(top("5-speed long") < top("5-speed") && top("5-speed short") > top("5-speed"));
        let widest = |name: &str| {
            let gears = &k(name).gears;
            gears.windows(2).map(|w| w[0] / w[1]).fold(0.0, f32::max)
        };
        assert!(widest("6-speed close-ratio") < widest("5-speed") - 0.15);
        // Only the AWD one has a transfer output; otherwise it's the short one.
        let (awd, short) = (k("5-speed AWD"), k("5-speed short"));
        assert!(awd.transfer && !short.transfer && awd.mass > short.mass);
        assert_eq!(awd.gears, short.gears);
        // (The other gearbox with one is the T series'.)
        let transfers = catalogue.gearboxes.iter().filter(|g| g.transfer);
        assert_eq!(transfers.filter(|g| g.bellhousing == "K-series").count(), 1);
    }

    #[test]
    fn gearboxes_bolt_to_their_engines() {
        let catalogue = builtin();
        let hatch = &catalogue.chassis[DEFAULT_CHASSIS];
        let boxes: Vec<&str> = (catalogue.gearboxes_for(hatch))
            .map(|g| catalogue.gearboxes[g].name.as_str())
            .collect();
        assert_eq!(
            boxes,
            [
                "5-speed (transverse)",
                "6-speed close-ratio (transverse)",
                "K 5-speed (transverse)",
                "K 5-speed long (transverse)",
                "K 5-speed short (transverse)",
                "K 5-speed AWD (transverse)",
                "K 6-speed close-ratio (transverse)",
                "T 6-speed (transverse)",
                "T 6-speed AWD (transverse)",
            ]
        );
        // The B gearboxes bolt to the B series only, the K ones to the K series only, the
        // T ones to the T series only: transverse gearboxes never cross families, and no
        // adapter plate is made for them.
        let (b, k, t) = (family("B16"), family("K20"), family("T15"));
        for gearbox in catalogue.gearboxes_for(hatch) {
            let own = match catalogue.gearboxes[gearbox].bellhousing.as_str() {
                "B-series" => b,
                "T-series" => t,
                _ => k,
            };
            for family in [b, k, t] {
                let bolts = if family == own {
                    Bolting::Direct
                } else {
                    Bolting::Never
                };
                assert_eq!(catalogue.bolting(gearbox, family), bolts);
            }
        }
        // The roadster's inline gearbox takes the K series through an adapter plate, the
        // B series not at all.
        let roadster = &catalogue.chassis[catalogue.find_chassis("Merrow").unwrap()];
        let Bolting::Adapter(plate) = catalogue.bolting(roadster.gearbox, k) else {
            panic!("an adapter plate for a K in the roadster");
        };
        assert_eq!(catalogue.adapters[plate].id, "adapter-plate.k-to-r");
        assert_eq!(catalogue.bolting(roadster.gearbox, b), Bolting::Never);
        assert_eq!(
            catalogue.bolting(roadster.gearbox, family("R80")),
            Bolting::Direct
        );
        // The Linnet's takes it through a plate of its own.
        let linnet = &catalogue.chassis[catalogue.find_chassis("Linnet").unwrap()];
        let Bolting::Adapter(plate) = catalogue.bolting(linnet.gearbox, k) else {
            panic!("an adapter plate for a K in the Linnet");
        };
        assert_eq!(catalogue.adapters[plate].id, "adapter-plate.k-to-n");
        assert_eq!(catalogue.bolting(linnet.gearbox, b), Bolting::Never);
        // The D and H series share their inline gearbox: it bolts straight to both, to no
        // other family, and they to no other gearbox (no adapter plates for them yet).
        let h_d = (catalogue.gearboxes.iter())
            .position(|g| g.name == "6-speed (inline, H/D pattern)")
            .expect("the D and H series' gearbox");
        for code in ["D23T", "H50"] {
            assert_eq!(catalogue.bolting(h_d, family(code)), Bolting::Direct);
            assert_eq!(
                catalogue.bolting(roadster.gearbox, family(code)),
                Bolting::Never
            );
        }
        for code in ["B16", "K20", "R80"] {
            assert_eq!(
                catalogue.bolting(h_d, family(code)),
                Bolting::Never,
                "{code}"
            );
        }
    }

    /// The D and H series' gearbox: the real car's ratios, inline (on the shell, its
    /// differential at the rear), taking the V8's torque with margin, its clutch too.
    /// Both Harlows also come as automatics: the 10-speed (the real one's ratios, 95 kg,
    /// 800 N·m) and the 3.15 axle, 40 kg heavier, nothing else changed; the manual stays
    /// the stock car of its engine.
    #[test]
    fn the_harlows_come_as_automatics() {
        use crate::car::CarSetup;
        use crate::chassis::GearboxKind;
        let catalogue = builtin();
        let made = (catalogue.gearboxes.iter())
            .find(|g| g.name == "10-speed automatic (inline, H/D pattern)")
            .expect("the automatic");
        assert_eq!(made.kind, GearboxKind::Inline);
        assert_eq!(made.bellhousing, super::super::engines::H_D_BELLHOUSING);
        assert_eq!(
            made.gears,
            [4.70, 2.99, 2.15, 1.80, 1.52, 1.28, 1.00, 0.85, 0.69, 0.64]
        );
        assert_eq!((made.reverse, made.mass, made.torque), (4.87, 95.0, 800.0));
        assert!(made.automatic.is_some_and(|a| a.lockup > made.torque));
        for (manual, automatic, name) in [
            ("harlow.2-3t", "harlow.2-3t-auto", "Harlow 2.3T Automatic"),
            ("harlow.5-0", "harlow.5-0-auto", "Harlow 5.0 Automatic"),
        ] {
            let trim = (catalogue.trims.iter()).find(|t| t.id == automatic);
            assert_eq!(trim.map(|t| t.name.as_str()), Some(name));
            let [manual, automatic] =
                [manual, automatic].map(|id| CarSetup::of_trim(&catalogue, id).unwrap());
            assert!(automatic.engine.automatic.is_some() && manual.engine.automatic.is_none());
            assert_eq!(automatic.build.final_drive, 3.15);
            let heavier = automatic.kerb_mass_with(0.0) - manual.kerb_mass_with(0.0);
            assert!((heavier - 40.0).abs() < 0.01, "{heavier} kg");
            assert_eq!(automatic.build.wheels, manual.build.wheels);
            assert_eq!(automatic.engine.parts, manual.engine.parts);
        }
        let harlow = catalogue.find_chassis("Harlow").unwrap();
        for option in 0..2 {
            let stock = crate::items::trim_of(&catalogue, harlow, option).unwrap();
            assert!(!stock.id.ends_with("-auto"), "{}", stock.id);
        }
    }

    #[test]
    fn the_pony_gearbox_takes_both_engines() {
        use crate::chassis::GearboxKind;
        let catalogue = builtin();
        let made = (catalogue.gearboxes.iter())
            .find(|g| g.name == "6-speed (inline, H/D pattern)")
            .expect("the D and H series' gearbox");
        assert_eq!(made.kind, GearboxKind::Inline);
        assert!(!made.transfer);
        assert_eq!(made.gears, [3.66, 2.43, 1.69, 1.32, 1.0, 0.65]);
        assert!((50.0..60.0).contains(&made.mass));
        // The H50 makes ~558 N·m (`the_pony_engines_make_their_numbers`, up to its 570
        // target), the D23T ~375.
        assert!(made.torque >= 1.05 * 570.0 && made.clutch_torque >= made.torque);
        // Its part goes on an inline gearbox's mount, with a final drive and an adapter
        // plate's slot but no differential (that's in the rear subframe).
        let def = (catalogue.defs.iter())
            .find(|d| d.id == "gearbox.6-speed-inline-h-d-pattern")
            .expect("its part");
        assert_eq!(def.mounts, ["inline gearbox"]);
        let kinds: Vec<_> = def.slots.iter().map(|slot| slot.kind).collect();
        assert!(
            !kinds.contains(&crate::items::Kind::Differential),
            "{kinds:?}"
        );
    }

    /// The roof lining (`cockpit.rs`) hangs under `Body::roof`: it must be found on every
    /// closed car and stay well above the driver's eye, or it hides the gauges.
    #[test]
    fn roof_linings_hang_above_the_eyes() {
        for super::Car { chassis, .. } in super::cars() {
            let Some(roof) = chassis.body.roof() else {
                assert!(chassis.body.greenhouse().is_none(), "{}", chassis.name);
                continue;
            };
            assert!(roof.len() >= 2, "{}", chassis.name);
            let lowest = roof.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            assert!(lowest - 0.045 > chassis.eye[1] + 0.12, "{}", chassis.name);
        }
    }
}

#[cfg(test)]
mod k_cars {
    use crate::car::CarSetup;
    use crate::catalogue::{Bolting, builtin};
    use crate::physics::drivetrain::{Differential, Drive};

    /// A K-series trim as the plan has it: chassis, factory engine, full mass (kg), share
    /// on the front, gearbox, limited slip, front tire.
    struct Plan {
        chassis: &'static str,
        engine: &'static str,
        mass: std::ops::Range<f32>,
        front: std::ops::Range<f32>,
        gearbox: &'static str,
        limited_slip: bool,
        tire: &'static str,
    }

    const PLANS: &[Plan] = &[
        Plan {
            chassis: "Tessel",
            engine: "K20",
            mass: 1150.0..1250.0,
            front: 0.58..0.65,
            gearbox: "K 5-speed (transverse)",
            limited_slip: false,
            tire: "195/60 R15",
        },
        Plan {
            chassis: "Tessel",
            engine: "K20R",
            mass: 1150.0..1250.0,
            front: 0.58..0.65,
            gearbox: "K 6-speed close-ratio (transverse)",
            limited_slip: true,
            tire: "205/45 R17",
        },
        Plan {
            chassis: "Aldine",
            engine: "K20",
            mass: 1300.0..1400.0,
            front: 0.58..0.64,
            gearbox: "K 5-speed long (transverse)",
            limited_slip: false,
            tire: "205/60 R16",
        },
        Plan {
            chassis: "Aldine",
            engine: "K24",
            mass: 1300.0..1400.0,
            front: 0.58..0.64,
            gearbox: "K 5-speed long (transverse)",
            limited_slip: false,
            tire: "215/50 R17",
        },
        Plan {
            chassis: "Bothy",
            engine: "K24",
            mass: 1500.0..1600.0,
            front: 0.55..0.62,
            gearbox: "K 5-speed short (transverse)",
            limited_slip: false,
            tire: "215/70 R16",
        },
    ];

    /// The K-series cars weigh what the plan says, with their gearboxes, differentials and
    /// tires; front-wheel drive, in bays the K family fits with its long-tube headers.
    #[test]
    fn the_k_cars_are_what_the_plan_says() {
        let catalogue = builtin();
        for plan in PLANS {
            let c = catalogue.find_chassis(plan.chassis).expect("the chassis");
            let made = &catalogue.chassis[c];
            let option = (made.engines.iter())
                .position(|code| code == plan.engine)
                .expect("the engine");
            let setup = CarSetup::factory(c, option);
            let full = setup.tank.litres;
            let (mass, front) = (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            );
            println!(
                "{} {}: {mass:.0} kg full, {:.1} % front, {}, final drive {}",
                plan.chassis,
                plan.engine,
                100.0 * front,
                setup.build.gearbox().name,
                setup.build.final_drive
            );
            let name = format!("{} {}", plan.chassis, plan.engine);
            assert!(plan.mass.contains(&mass), "{name}: {mass} kg");
            assert!(plan.front.contains(&front), "{name}: {front} front");
            assert_eq!(setup.build.gearbox().name, plan.gearbox, "{name}");
            let differential = match plan.limited_slip {
                true => Differential::LIMITED_SLIP,
                false => Differential::OPEN,
            };
            assert_eq!(setup.engine.differentials[0], differential, "{name}");
            assert_eq!(setup.build.wheels[0].tire.label(), plan.tire, "{name}");
            assert_eq!(setup.engine.drive, Drive::Front, "{name}");
            let family = catalogue.find_engine(plan.engine).unwrap().0;
            assert_eq!(
                catalogue.bolting(setup.build.gearbox, family),
                Bolting::Direct
            );
            // The K family's gearbox and its long tubes fit beside it.
            let fit = made.fit(&catalogue, family).expect("a K fits");
            assert!(!fit.swap && fit.header_room >= 0.96, "{name}: {fit:?}");
            // Sold whole as the trim has it.
            let id = format!("engine.{}", plan.engine.to_lowercase());
            assert!(catalogue.assemblies.iter().any(|a| a.id == id), "{id}");
        }
    }
}

#[cfg(test)]
mod harlow {
    use crate::car::CarSetup;
    use crate::catalogue::{Bolting, builtin};
    use crate::chassis::GearboxKind;
    use crate::physics::drivetrain::{Differential, Drive};

    /// The modern coupé's trims as planned (`harlow`): the turbo four
    /// and the V8, their full masses (kg) and front shares near the real car's, the shared
    /// inline six-speed, final drives, differentials and tires; rear-wheel drive, both
    /// engines with their long-tube headers fitting the bay.
    #[test]
    fn the_harlow_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue.find_chassis("Harlow").expect("the coupé");
        let made = &catalogue.chassis[c];
        // Its sides have a waist: a road car's body with a plan outline of its own, as the
        // Shrike's hips (the formula car's narrow tub and sidepods have one too, and the
        // Vireo's nose, round in plan).
        let planned: Vec<&str> = (catalogue.chassis.iter())
            .filter(|c| !c.body.plan.is_empty())
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(planned, ["Vireo", "Harlow", "Skerry", "Shrike"]);
        assert!(made.body.half_width(2.4) < made.body.half_width(3.6) - 0.05);
        let plans = [
            (
                "harlow.2-3t",
                "D23T",
                1500.0..1580.0,
                3.31,
                false,
                ["235/55 R17", "255/50 R17"],
            ),
            (
                "harlow.5-0",
                "H50",
                1590.0..1700.0,
                3.55,
                true,
                ["255/40 R19", "275/40 R19"],
            ),
        ];
        for (trim, engine, masses, final_drive, limited_slip, tires) in plans {
            let setup = CarSetup::of_trim(&catalogue, trim).expect("the trim");
            let full = setup.tank.litres;
            let (mass, front) = (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            );
            println!(
                "{trim}: {mass:.0} kg full, {:.1} % front, {}, final drive {}",
                100.0 * front,
                setup.build.gearbox().name,
                setup.build.final_drive
            );
            assert!(masses.contains(&mass), "{trim}: {mass} kg");
            assert!((0.51..0.54).contains(&front), "{trim}: {front} front");
            let parts = &setup.engine.parts;
            assert_eq!(
                parts.family().versions[parts.version].code,
                engine,
                "{trim}"
            );
            assert_eq!(setup.build.gearbox().name, "6-speed (inline, H/D pattern)");
            assert_eq!(setup.build.gearbox().kind, GearboxKind::Inline);
            assert_eq!(setup.build.final_drive, final_drive, "{trim}");
            assert_eq!(setup.engine.drive, Drive::Rear, "{trim}");
            let differential = match limited_slip {
                true => Differential::LIMITED_SLIP,
                false => Differential::OPEN,
            };
            assert_eq!(setup.engine.differentials[1], differential, "{trim}");
            let labels = setup.build.wheels.map(|w| w.tire.label());
            assert_eq!(labels, tires.map(String::from), "{trim}");
            let family = catalogue.find_engine(engine).unwrap().0;
            assert_eq!(
                catalogue.bolting(setup.build.gearbox, family),
                Bolting::Direct
            );
            // Its own engines without a swap, their long-tube headers uncapped (the D's
            // 900 mm, the H's 800).
            let fit = made.fit(&catalogue, family).expect("it fits");
            assert!(!fit.swap && fit.header_room >= 0.9, "{trim}: {fit:?}");
            // Sold whole as the trim has it.
            let id = format!("engine.{}", engine.to_lowercase());
            assert!(catalogue.assemblies.iter().any(|a| a.id == id), "{id}");
        }
    }
}

#[cfg(test)]
mod corwin {
    use crate::car::CarSetup;
    use crate::catalogue::{Bolting, builtin};
    use crate::chassis::GearboxKind;
    use crate::physics::drivetrain::{Differential, Drive};
    use crate::physics::suspension::Linkage;
    use crate::physics::tire::CLASSIC;

    /// The sixties pony car's trims as planned (`corwin`): the F47 with the
    /// four-speed and with the three-speed automatic, their full masses (kg) and front
    /// shares near the real car's, final drives, the limited slip, 205/70 R14 on the
    /// classic compound, front discs and rear drums; rear-wheel drive through a live axle,
    /// no rear anti-roll bar; the V8 with its tube headers fitting the bay.
    #[test]
    fn the_corwin_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue.find_chassis("Corwin").expect("the pony car");
        let made = &catalogue.chassis[c];
        let plans = [
            (
                "corwin.4-7",
                "4-speed (inline, F pattern)",
                1300.0..1370.0,
                3.0,
            ),
            (
                "corwin.4-7-auto",
                "3-speed automatic (inline, F pattern)",
                1325.0..1395.0,
                2.8,
            ),
        ];
        let mut masses = Vec::new();
        for (trim, gearbox, range, final_drive) in plans {
            let setup = CarSetup::of_trim(&catalogue, trim).expect("the trim");
            let full = setup.tank.litres;
            let (mass, front) = (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            );
            println!(
                "{trim}: {mass:.0} kg full, {:.1} % front, {}, final drive {}",
                100.0 * front,
                setup.build.gearbox().name,
                setup.build.final_drive
            );
            masses.push(mass);
            assert!(range.contains(&mass), "{trim}: {mass} kg");
            assert!((0.54..0.58).contains(&front), "{trim}: {front} front");
            let parts = &setup.engine.parts;
            assert_eq!(parts.family().versions[parts.version].code, "F47");
            assert!(parts.ecu_model().carburettor, "{trim}");
            assert_eq!(setup.build.gearbox().name, gearbox, "{trim}");
            assert_eq!(setup.build.gearbox().kind, GearboxKind::Inline);
            assert_eq!(setup.build.final_drive, final_drive, "{trim}");
            assert_eq!(setup.engine.drive, Drive::Rear, "{trim}");
            assert_eq!(
                setup.engine.differentials[1],
                Differential::LIMITED_SLIP,
                "{trim}"
            );
            let labels = setup.build.wheels.map(|w| w.tire.label());
            assert_eq!(labels, ["205/70 R14"; 2].map(String::from), "{trim}");
            assert!(setup.build.wheels.iter().all(|w| w.compound == CLASSIC));
            assert_eq!(setup.axle(false).geometry.linkage, Linkage::LiveAxle);
            assert_eq!(setup.axle(false).roll_bar, 0.0, "{trim}");
            let family = catalogue.find_engine("F47").unwrap().0;
            assert_eq!(
                catalogue.bolting(setup.build.gearbox, family),
                Bolting::Direct
            );
            // Its tube headers uncapped (760 mm).
            let fit = made.fit(&catalogue, family).expect("it fits");
            assert!(!fit.swap && fit.header_room >= 0.76, "{trim}: {fit:?}");
            assert!(catalogue.assemblies.iter().any(|a| a.id == "engine.f47"));
        }
        // The automatic weighs its gearbox's difference more.
        assert!((masses[1] - masses[0] - 25.0).abs() < 1.0, "{masses:?}");
        // The manual is the chassis' stock car.
        let trim = crate::items::trim_of(&catalogue, c, 0).expect("a trim");
        assert_eq!(trim.id, "corwin.4-7");
    }
}

#[cfg(test)]
mod linnet {
    use crate::car::CarSetup;
    use crate::catalogue::{Bolting, builtin};
    use crate::chassis::GearboxKind;
    use crate::physics::drivetrain::{Differential, Drive};
    use crate::physics::tire::STREET;

    /// The small roadster's trim as planned (`linnet`): the N16 with its
    /// five-speed and a 4.30 final drive, its full mass (kg) and front share near the real
    /// car's, an open differential, 185/60 R14 on alloys, discs all round; rear-wheel
    /// drive; the N16 with its long tubes fitting the bay.
    #[test]
    fn the_linnet_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue
            .find_chassis("Linnet")
            .expect("the small roadster");
        let made = &catalogue.chassis[c];
        let setup = CarSetup::of_trim(&catalogue, "linnet.1-6").expect("the trim");
        let full = setup.tank.litres;
        let (mass, front) = (
            setup.kerb_mass_with(full),
            setup.kerb_front_weight_with(full),
        );
        println!(
            "linnet.1-6: {mass:.0} kg full, {:.1} % front",
            100.0 * front
        );
        assert!((935.0..975.0).contains(&mass), "{mass} kg");
        assert!((0.505..0.535).contains(&front), "{front} front");
        let parts = &setup.engine.parts;
        assert_eq!(parts.family().versions[parts.version].code, "N16");
        let gearbox = setup.build.gearbox();
        assert_eq!(gearbox.name, "5-speed (inline, N pattern)");
        assert_eq!(gearbox.kind, GearboxKind::Inline);
        assert_eq!(setup.build.final_drive, 4.3);
        assert_eq!(setup.engine.drive, Drive::Rear);
        assert_eq!(setup.engine.differentials[1], Differential::OPEN);
        let labels = setup.build.wheels.map(|w| w.tire.label());
        assert_eq!(labels, ["185/60 R14"; 2].map(String::from));
        assert!(setup.build.wheels.iter().all(|w| w.compound == STREET));
        let family = catalogue.find_engine("N16").unwrap().0;
        assert_eq!(
            catalogue.bolting(setup.build.gearbox, family),
            Bolting::Direct
        );
        // Its long tubes uncapped (960 mm).
        let fit = made.fit(&catalogue, family).expect("it fits");
        assert!(!fit.swap && fit.header_room >= 0.96, "{fit:?}");
        assert!(catalogue.assemblies.iter().any(|a| a.id == "engine.n16"));
        let trim = crate::items::trim_of(&catalogue, c, 0).expect("a trim");
        assert_eq!(trim.id, "linnet.1-6");
    }
}

#[cfg(test)]
mod pipit {
    use crate::car::CarSetup;
    use crate::catalogue::{Bolting, builtin};
    use crate::items::{Does, Kind};
    use crate::physics::drivetrain::{Differential, Drive};
    use crate::physics::suspension::Linkage;

    /// The small hatch's trims as planned (`pipit`): the 1.5 about 1,030 kg full, the 1.6 R4
    /// about 1,210 kg (lighter than the 1,280 kg planned: it weighs more only by what its
    /// parts do), nose-heavy as the real cars; the front-drive six-speed and
    /// the all-wheel-drive one with its centre coupling, a prop shaft and a rear
    /// differential; the R4's track wider by its subframes under widebody fenders and
    /// welded flares, with the tunnel welded in, where the 1.5's shell has both slots
    /// empty; both triples with their long tubes fitting the bay.
    #[test]
    fn the_pipit_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue.find_chassis("Pipit").expect("the small hatch");
        let made = &catalogue.chassis[c];
        let base = CarSetup::of_trim(&catalogue, "pipit.1-5").expect("the trim");
        let hot = CarSetup::of_trim(&catalogue, "pipit.1-6-r4").expect("the trim");
        let figures = |setup: &CarSetup| {
            let full = setup.tank.litres;
            (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            )
        };
        let (mass, front) = figures(&base);
        println!("pipit.1-5: {mass:.0} kg full, {:.1} % front", 100.0 * front);
        assert!((1010.0..1050.0).contains(&mass), "{mass} kg");
        assert!((0.6..0.64).contains(&front), "{front} front");
        let (mass, front) = figures(&hot);
        println!(
            "pipit.1-6-r4: {mass:.0} kg full, {:.1} % front",
            100.0 * front
        );
        assert!((1185.0..1235.0).contains(&mass), "{mass} kg");
        assert!((0.58..0.63).contains(&front), "{front} front");
        // The 1.5: front-wheel drive, an open differential, the chassis' own track.
        let code = |setup: &CarSetup| {
            let parts = &setup.engine.parts;
            parts.family().versions[parts.version].code.clone()
        };
        assert_eq!(code(&base), "T15");
        assert_eq!(base.build.gearbox().name, "T 6-speed (transverse)");
        assert_eq!(base.engine.drive, Drive::Front);
        assert_eq!(base.engine.differentials[0], Differential::OPEN);
        assert_eq!(base.track, made.track);
        assert_eq!(base.track, [1.49, 1.49]);
        assert_eq!(base.build.wheels[0].tire.label(), "185/60 R15");
        // Its shell's slots for the floor tunnel and the rear flares are empty, and it
        // has no prop shaft.
        for kind in [Kind::Tunnel, Kind::Flares, Kind::PropShaft] {
            let slot = (base.car.def(&catalogue).slots.iter())
                .position(|slot| slot.kind == kind)
                .unwrap_or_else(|| panic!("no slot for {kind:?}"));
            assert!(base.car.slots[slot].is_none(), "{kind:?}");
            assert!(hot.car.slots[slot].is_some(), "{kind:?}");
        }
        // The 1.6 R4: all four driven through the centre coupling, a limited slip in
        // front, the wide track on wishbones at the rear, its 225s inside the arches.
        assert_eq!(code(&hot), "T16T");
        assert_eq!(hot.build.gearbox().name, "T 6-speed AWD (transverse)");
        assert_eq!(hot.build.gearbox().gears.len(), 6);
        assert!(matches!(hot.engine.drive, Drive::All { .. }));
        assert_ne!(hot.engine.centre, Differential::OPEN);
        assert_eq!(hot.engine.differentials[0], Differential::LIMITED_SLIP);
        assert_eq!(hot.engine.differentials[1], Differential::OPEN);
        assert_eq!(hot.track, [1.54, 1.57]);
        assert_eq!(
            crate::items::linkages(&catalogue, &hot.car),
            [Linkage::Strut, Linkage::Wishbone]
        );
        assert_eq!(
            crate::items::linkages(&catalogue, &base.car),
            [Linkage::Strut, Linkage::Arm]
        );
        assert_eq!(hot.build.wheels[0].tire.label(), "225/40 R18");
        for axle in 0..2 {
            let room = crate::items::wheel_room(&catalogue, &hot.car, axle);
            assert_eq!(room.misfit(&hot.build.wheels[axle]), None);
            // Without the widebody arches they'd stand out of the shell's.
            assert!(made.room[axle].width - 1000 * [5, 8][axle] / 100 < 225);
        }
        let fenders = (hot
            .car
            .fitted(&catalogue, Kind::Body(crate::items::Panel::Fender)))
        .filter(|fender| matches!(fender.def(&catalogue).does, Does::Arch { .. }))
        .count();
        assert_eq!(fenders, 2);
        // Bigger brakes than the 1.5's.
        assert!(hot.brake_torque > 1.1 * base.brake_torque);
        for (setup, code) in [(&base, "T15"), (&hot, "T16T")] {
            let family = catalogue.find_engine(code).unwrap().0;
            assert_eq!(
                catalogue.bolting(setup.build.gearbox, family),
                Bolting::Direct
            );
            // Its long tubes uncapped (900 mm).
            let fit = made.fit(&catalogue, family).expect("it fits");
            assert!(!fit.swap && fit.header_room >= 0.9, "{fit:?}");
            let id = format!("engine.{}", code.to_lowercase());
            assert!(catalogue.assemblies.iter().any(|a| a.id == id), "{id}");
        }
        let trim = crate::items::trim_of(&catalogue, c, 0).expect("a trim");
        assert_eq!(trim.id, "pipit.1-5");
    }
}
