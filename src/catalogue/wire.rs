//! The catalogue on the network: the server sends it to every player on joining. Reading
//! checks that it holds together (every place it refers to is in it, every list that must
//! have something does), so a car built from it can't index out of it.

use super::{Catalogue, Clutch, EcuDef, Maker, MakerKind, Paint, TireCompound, WheelDesign};
use crate::adjust::Chair;
use crate::body::Body;
use crate::body::addons::{Addon, Sheet};
use crate::cargo::{Area, Hold};
use crate::chassis::{
    BarRun, Case, Chassis, CoolingPlaces, EngineBay, Gearbox, GearboxKind, Orientation, Plates,
    Shifts, Tunnel,
};
use crate::cluster::Cluster;
use crate::cluster::look::{Align, Block, Colour, Font, Lamp, Look, Mark, Path, Side, Signal};
use crate::geometry::engine::Sizes;
use crate::items::{
    Aero, Assembly, Craft, Does, Gadget, Horn, Hub, Item, Kind, Knob, Panel, PartDef, Seat, Size,
    SlotDef, Steers, Trim, Variant, Wear,
};
use crate::net::wire::{LongText, Reader, Wire, fields, listed, tagged};
use crate::physics::brakes::{Acts, Booster, Caliper, Cast, Disc, Master, Pads, Room};
use crate::physics::cooling::{
    Cooler, Core, Fans, Layout as CoolerLayout, Material as CoreOf, Radiator,
};
use crate::physics::drivetrain::{Coupler, Differential, Drive, Facing, MAX_GEARS, Slip};
use crate::physics::engine::carburettor::Carburettor;
use crate::physics::engine::direct::{Direct, HighPressurePump};
use crate::physics::engine::ecu::{
    BoostControl, DirectControl, EgtProtection, FlexControl, KnockControl,
};
use crate::physics::engine::families::{Family, HeadDef, Layout, ManifoldDef, Version};
use crate::physics::engine::hardware::{
    BottomEnd, CamDrive, CamProfile, Collector, Compressor, Cooling, Diverter, EngineHardware,
    Exhaust, Injectors, Intake, Intercooler, Made, Manifold, Supercharger, Turbine, Turbo,
    ValveLayout, ValveTrain, Wastegate,
};
use crate::physics::engine::parts::{
    Change, Effect, Field, Needs, Part, Porting, Preset, Readout, Regrind, Slot, SuperchargerKit,
};
use crate::physics::engine::ports::{Finish, Port, Ports};
use crate::physics::exhaust::{Boss, End, Inside, Pipe, Piping, Shell, Stage};
use crate::physics::fuel::{Pump, Tank};
use crate::physics::intake::Fresh;
use crate::physics::shafts::{AxleCase, AxleDrive, DriveShafts, PropShaft};
use crate::physics::springs::{Damper, Spring, Sprung, Thread};
use crate::physics::tire::Compound;
use crate::physics::tubes::{Metal, Shape};
use crate::rims::{RimLook, Style};
use crate::wheels::{Category, Construction, Material, Rating, SpeedIndex, WheelRoom};

/// A share (0 to 1; anything past is the nearest end).
fn share(r: &mut Reader) -> Option<f32> {
    Some(r.get::<f32>()?.clamp(0.0, 1.0))
}

/// Not below zero (anything below is zero).
fn non_negative(r: &mut Reader) -> Option<f32> {
    Some(r.get::<f32>()?.max(0.0))
}

listed!(
    Orientation,
    [Orientation::Transverse, Orientation::Longitudinal]
);
listed!(
    GearboxKind,
    [
        GearboxKind::Transverse,
        GearboxKind::Inline,
        GearboxKind::Transaxle
    ]
);
listed!(Tunnel, Tunnel::ALL);
listed!(
    crate::physics::suspension::Linkage,
    crate::physics::suspension::Linkage::ALL
);
listed!(Field, Field::ALL);
listed!(Readout, Readout::ALL);
listed!(Needs, Needs::ALL);
listed!(Layout, Layout::ALL);
listed!(CamDrive, CamDrive::ALL);
listed!(Collector, Collector::ALL);
listed!(Made, Made::ALL);
listed!(Finish, Finish::ALL);

fields!(Sizes {
    spacing,
    piston,
    head,
    sump
});
fields!(Tank { litres, at, height, slosh, middle, size } check |made| made.fine());
fields!(Pump { flow, at, most } check |made| made.fine());
fields!(CoolingPlaces { openings, radiator, leans, support, top, side, side_leans } check |made| made.fine());
listed!(CoolerLayout, CoolerLayout::ALL);
listed!(CoreOf, [CoreOf::Aluminium, CoreOf::CopperBrass]);
fields!(Core { width, height, thickness, apart, turned } check |made| made.fine());
fields!(Radiator { core, material, rows } check |made| made.fine());
fields!(Cooler { core, layout, passes } check |made| made.fine());
fields!(Fans { diameter, deep, apart, turned, flow, on, off } check |made| made.fine());
fields!(WheelRoom { diameter, width });
fields!(EngineBay {
    place as LongText,
    orientation,
    length,
    width,
    height,
    engine_at,
    gearbox_at,
});
fields!(Body {
    length,
    width,
    front_overhang,
    hull_overhang,
    hung_overhang,
    dash_depth,
    floor,
    deck,
    cabin,
    nose,
    tail,
    plan,
    tumblehome,
    openings,
    bumpers,
    side_pipes,
    open_wheels,
    model,
});
fields!(Gearbox {
    id as LongText,
    name as LongText,
    bellhousing as LongText,
    kind,
    shifts,
    splines as LongText,
    clutch_room,
    gears,
    reverse,
    final_drive,
    mass,
    drive_shafts,
    prop_shaft,
    case,
    torque,
    shift_time,
    engage_time,
    dogs,
});
fields!(Case { bell, long, axle, prop } check |case| case.fine());
listed!(Shifts, Shifts::ALL);
listed!(Facing, Facing::ALL);
tagged!(Coupler {
    0 => Plates { torque, facing, plates, takes },
    1 => Converter { capacity, stall_ratio, coupling, lockup },
    2 => Packs { torque, takes },
});
fields!(Clutch {
    id as LongText,
    name as LongText,
    splines as LongText,
    diameter,
    does,
} check |clutch| clutch.does.fine());
tagged!(Spring {
    0 => Coil { inner, wire },
    1 => Leaf { leaves, width, thick, eyes },
});
fields!(Sprung { rate, free });
fields!(Thread { inner, perch });
fields!(Damper {
    rebound,
    knee,
    past_knee,
    bumper,
    clicks,
    seat,
    thread,
    foot,
    beside,
    long,
    body,
    rod,
    color,
} check |damper| damper.fine());
fields!(BarRun { back, up, reach });
fields!(Plates {
    further_in,
    further_out,
    caster
});
fields!(Paint { id as LongText, name as LongText, color, shop });
fields!(Compound {
    grip,
    peak_angle,
    peak_ratio,
    c_lat,
    c_long,
    best,
    cold,
    overheat,
    life,
    rolling,
    wet,
});
listed!(MakerKind, MakerKind::ALL);
fields!(Maker { id as LongText, name as LongText, kinds, price_level, origin });
listed!(Material, Material::ALL);
listed!(Style, Style::ALL);
fields!(RimLook { style, count, cover, waist, inset, color } check |look| look.fine());
fields!(WheelDesign { id as LongText, name as LongText, material, look });
listed!(Category, Category::ALL);
listed!(SpeedIndex, SpeedIndex::ALL);
fields!(Rating { load, speed });
fields!(Construction { stiffness, weight } check |made| {
    [made.stiffness, made.weight].iter().all(|x| (0.5..=2.0).contains(x))
});
fields!(TireCompound {
    id as LongText,
    category,
    construction,
    name as LongText,
    about as LongText,
    rubber
});
fields!(Chassis {
    name as LongText,
    class as LongText,
    about as LongText,
    brakes_at,
    mass,
    mass_at,
    cg_height,
    wheelbase,
    track,
    wheels,
    room,
    arms,
    offset,
    bars,
    camber,
    cambers,
    toes,
    caster,
    side_angle,
    side_arm,
    bump_toe,
    compliance_steer,
    compliance_camber,
    recession,
    recession_steer,
    pressure,
    max_steer,
    ackermann,
    wheel_range,
    drag_area,
    downforce_area,
    cooling,
    fresh,
    tank,
    bay,
    seats,
    gearbox_mount,
    tunnel,
    gearbox,
    clutch,
    final_drive,
    engines,
    paint,
    body,
    eye,
    insulation,
    traffic,
    hold,
});
fields!(Hold {
    from,
    left,
    base,
    areas
});
fields!(Area {
    along,
    across,
    floor,
    ceiling,
    seat
});

tagged!(Drive {
    0 => Rear,
    1 => Front,
    2 => All { front: share },
});

fields!(CamProfile {
    intake_duration,
    exhaust_duration,
    lobe_separation,
    lift
});
fields!(BottomEnd {
    piston_mass,
    rod_mass,
    rod_strength,
    piston_toughness,
    piston_speed,
} check |bottom| (10.0..=40.0).contains(&bottom.piston_speed));
// Something moves, and the rockers pass the lift on.
fields!(ValveTrain {
    seat_force,
    rate,
    mass,
    rocker_ratio,
    cam_side_mass,
    rollers,
} check |valves| valves.mass > 0.0
    && valves.cam_side_mass >= 0.0
    && (0.5..=3.0).contains(&valves.rocker_ratio));

fields!(ValveLayout {
    drive,
    valves,
    intake_diameter,
    exhaust_diameter,
} check |layout| layout.fine());
// A shape a head could have.
fields!(Port {
    throat,
    seat_angle,
    area,
    turn,
    short_turn,
    stem,
    length,
    finish,
    shroud,
} check |port| port.fine());
fields!(Ports { intake, exhaust });
fields!(Porting {
    throat,
    area,
    short_turn,
    valves,
    finish,
} check |p| (0.0..=0.1).contains(&p.throat)
    && [p.area, p.short_turn].iter().all(|x| (0.5..=2.0).contains(x))
    && (0.9..=1.2).contains(&p.valves));
fields!(Intake {
    filter_area,
    throttle_diameter,
    idle_valve_area,
    runner_length,
    plenum_volume,
    tract_volume,
    from_bay,
    holds,
    open,
});
fields!(Compressor {
    diameter,
    head,
    choke,
    efficiency
});
fields!(Turbine {
    diameter,
    area,
    efficiency
});
fields!(Wastegate { area, spring, span });
fields!(Diverter {
    area,
    opens,
    span,
    vents
});
fields!(Intercooler {
    effectiveness,
    area
});
fields!(Turbo {
    compressor,
    turbine,
    inertia,
    wastegate,
    diverter
});
fields!(Supercharger {
    roots,
    displacement,
    leak,
    compressor,
    ratio,
    drag,
    bypass
});
fields!(Exhaust {
    manifold,
    pipe_area,
    cat_area,
    silencer_area,
    leaves,
    open
});
fields!(Cooling {
    radiator_area,
    radiator_effectiveness,
    thermostat_opens,
    thermostat_open,
    fan_on,
    fan_off,
    fan_speed,
    coolant_capacity,
    oil_capacity,
});
fields!(EngineHardware {
    name as LongText,
    cylinders,
    bore,
    stroke,
    rod_length,
    compression_ratio,
    bottom_end,
    head_gasket,
    cams,
    intake_phasing,
    exhaust_phasing,
    intake_timing,
    exhaust_timing,
    valves,
    valvetrain,
    ports,
    intake,
    turbo,
    turbos,
    supercharger,
    intercooler,
    exhaust,
    wideband,
    cooling,
    inertia,
    carburettor,
    injectors,
    fuel_pump,
    knock_sensor,
    egt_probe,
    map_sensor,
    boost_solenoid,
    flex_sensor,
    direct,
});
fields!(Direct { injectors, pump });
fields!(HighPressurePump { sweeps, pressure } check |pump| pump.fine());
fields!(Injectors { flow, dead });
fields!(EgtProtection { on, limit });
fields!(BoostControl { spring, target });
fields!(DirectControl {
    injectors,
    rail,
    share
});
fields!(FlexControl {
    ethanol,
    spark,
    boost
});
fields!(KnockControl {
    on,
    sensitivity,
    step,
    recovery,
    most
});
fields!(Carburettor {
    jets,
    initial,
    mechanical,
    all_in
});
fields!(Preset {
    chosen,
    manifold,
    head,
    boost,
    ecu
});
fields!(Version { code as LongText, name as LongText, block, preset, octane, charge }
    check |version| (80.0..=110.0).contains(&version.octane));
fields!(Family {
    id as LongText,
    name as LongText,
    about as LongText,
    bellhousing as LongText,
    layout,
    length,
    width,
    height,
    mass,
    versions,
    manifolds,
    primaries,
    heads,
    sizes,
} check |family| (0.05..=3.0).contains(&family.primaries));

fields!(Manifold {
    primary_length,
    primary_bore,
    collector,
    branches,
    made,
} check |manifold| (0.05..=3.0).contains(&manifold.primary_length)
    && (0.0..=200.0).contains(&manifold.primary_bore)
    && (manifold.open() || manifold.primary_bore >= 5.0)
    && (1..=crate::physics::engine::damage::MAX_CYLINDERS as u32).contains(&manifold.branches));
fields!(ManifoldDef { id as LongText, name as LongText, manifold, mounts, outlet, aside }
    check |made| (-0.4..=0.4).contains(&made.aside));
fields!(EcuDef { id as LongText, name as LongText, model, factory, tune });
fields!(HeadDef {
    id as LongText,
    name as LongText,
    bore,
    valve_mass,
    rocker_ratio,
    cam_side_mass,
    rollers,
    valvetrain,
    ports,
    direct,
} check |head| head.valve_mass > 0.0
    && head.cam_side_mass >= 0.0
    && (0.5..=3.0).contains(&head.rocker_ratio));

fields!(Regrind {
    duration,
    separation,
    lift
});
fields!(SuperchargerKit {
    roots,
    displacement,
    leak,
    impeller,
    ratio,
    drag,
    size
});

impl Wire for Change {
    fn put(&self, out: &mut Vec<u8>) {
        let (kind, x) = match *self {
            Change::Times(x) => (0u8, x),
            Change::Over(x) => (1, x),
            Change::Plus(x) => (2, x),
            Change::To(x) => (3, x),
            Change::AtLeast(x) => (4, x),
        };
        kind.put(out);
        x.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let kind: u8 = r.get()?;
        let x: f32 = r.get()?;
        Some(match kind {
            0 => Change::Times(x),
            1 if x != 0.0 => Change::Over(x),
            2 => Change::Plus(x),
            3 => Change::To(x),
            4 => Change::AtLeast(x),
            _ => return None,
        })
    }
}

tagged!(Effect {
    0 => Change { field, change, step: non_negative },
    1 => Remove(field),
    2 => Regrind(regrind),
    3 => Switching { mild, wild, wilder },
    4 => Turbo(turbo),
    5 => Supercharger(kit),
    6 => Wideband,
    7 => Vented,
    8 => Injectors(injectors),
    9 => KnockSensor,
    10 => Intercooler(cooler),
    11 => Porting(porting),
    12 => EgtProbe,
    13 => Cams { mild, wild },
    14 => Cooler(cooler),
    15 => Radiator(radiator),
    16 => MapSensor(range),
    17 => BoostSolenoid,
    18 => DirectInjectors(injectors),
    19 => HighPressurePump(pump),
    20 => FlexSensor,
});

fields!(Part { id as LongText, name as LongText, effects });
fields!(Slot { role, name as LongText, about as LongText, parts, none, readout, needs, mounted });

listed!(Panel, Panel::ALL);
listed!(Seat, Seat::ALL);
listed!(Gadget, Gadget::ALL);
listed!(Horn, Horn::ALL);
listed!(Wear, Wear::ALL);

tagged!(Kind {
    0 => Chassis,
    1 => Body(panel),
    2 => Seat(seat),
    3 => Wheel,
    4 => Rim,
    5 => Tire,
    6 => Caliper,
    7 => Spring,
    8 => Damper,
    9 => AntiRollBar,
    10 => Gearbox,
    11 => AxleDrive,
    12 => Differential,
    13 => Clutch,
    14 => Ecu,
    16 => LongBlock,
    17 => EnginePart(slot),
    18 => Manifold,
    19 => Turbo,
    20 => Head,
    22 => RearSubframe,
    23 => PropShaft,
    24 => DriveShafts,
    25 => Centre,
    26 => Tunnel,
    27 => FrontSubframe,
    28 => EngineMounts,
    29 => Flares,
    30 => Knuckle,
    37 => Hub,
    38 => Disc,
    39 => Pads,
    40 => MasterCylinder,
    41 => Booster,
    42 => BrakeValve,
    43 => BrakeDucts,
    45 => Fans,
    46 => FuelTank,
    47 => FuelPump,
    44 => Piping(stage),
    31 => Gadget(gadget),
    32 => Horn,
    33 => Deadening,
    34 => Bushings,
    35 => TopMounts,
    36 => Cluster,
});

tagged!(Does {
    0 => Chassis(c),
    1 => Nothing,
    2 => Wheel,
    3 => Rim(d),
    4 => Tire(c),
    5 => Caliper(caliper),
    6 => Spring { made, coilover },
    7 => Damper(made),
    8 => AntiRollBar { axle: axle, rate: non_negative, run },
    9 => Gearbox(g),
    10 => AxleDrive(made),
    11 => Differential(slip),
    12 => Clutch(k),
    13 => Ecu(model),
    15 => Block { family, version },
    16 => EnginePart { slot, part },
    17 => Body(aero),
    18 => Manifold { family, manifold },
    19 => Head { family, head },
    21 => RearSubframe { mount, linkage, wider: track_wider },
    22 => PropShaft(made),
    23 => DriveShafts(made),
    24 => Centre { front: share, coupling },
    25 => Tunnel,
    26 => EngineSubframe(bay),
    27 => FrontSubframe { linkage, wider: track_wider },
    28 => EngineMounts { family },
    29 => Arch { wider: arch },
    30 => Knuckle(steers),
    36 => Hub(hub),
    37 => Disc(disc),
    38 => Pads(pads),
    39 => MasterCylinder(master),
    40 => Booster(booster),
    41 => BrakeValve,
    42 => BrakeDucts(more: non_negative),
    43 => Piping(part),
    46 => Fans(fans),
    47 => FuelTank(tank),
    48 => FuelPump(pump),
    31 => Horn(horn),
    32 => Deadening(share),
    33 => Bushings(factor: give),
    34 => TopMounts(plates),
    35 => Cluster(cluster),
    44 => MadePipe,
    45 => MadeHeader { family },
    49 => Seat(chair),
});

// An instrument cluster: sane scales, and a look that can be laid out in them
// (`cluster::layout`: within the slot, bounded).
fields!(Cluster { speedo, revs, red, look } check |c| {
    (20..=1000).contains(&c.speedo)
        && (1000..=30000).contains(&c.revs)
        && c.red <= c.revs
        && c.pieces().is_ok()
});
fields!(Look { colours, blocks });
fields!(Colour { name, day, night });
fields!(Font {
    height,
    weight,
    slant,
    stretch
});
listed!(Signal, Signal::ALL);
listed!(crate::cluster::look::Part, crate::cluster::look::Part::ALL);
listed!(Align, Align::ALL);
listed!(Side, Side::ALL);
tagged!(Lamp {
    0 => Round(radius),
    1 => Box(size),
});
tagged!(Block {
    0 => Lift(lift),
    1 => Box { at, size, cut, times, step, colour },
    2 => Shape { points, times, step, colour },
    3 => Disc { at, radius, sides, colour },
    4 => Ring { at, radii, sides, colour },
    5 => Line { from, to, width, colour },
    6 => Text { text, at, colour, font, align },
    7 => Scale { reads, along, range, red, marks },
    8 => Digits { reads, at, places, font, segments, align, colour, dark },
    9 => Lamps { reads, from, to, shape, on, lamps },
    10 => Arrow { side, at, size, lit, dark },
    11 => While { reads, within },
    12 => Always,
});
tagged!(Path {
    0 => Arc { at, radius, from, to, red_at },
    1 => Square { at, half, cut, from, to },
    2 => Line { from, to },
});
tagged!(Mark {
    0 => Ticks { every, inset, width, colour, on },
    1 => Numbers { every, inset, end, font, colour, now, on },
    2 => Band { inset, end, colour, on },
    3 => Fill { inset, end, every, gap, colour, dark, on },
    4 => Needle { inset, width, colour, weight },
});
/// Bushings' factor on the chassis' compliance: none (rigid) to three times as soft.
fn give(r: &mut Reader) -> Option<f32> {
    let factor = r.get::<f32>()?;
    factor.is_finite().then_some(factor.clamp(0.0, 3.0))
}

/// The front or rear (anything past is the rear).
fn axle(r: &mut Reader) -> Option<usize> {
    Some(r.get::<usize>()?.min(1))
}

/// A subframe's track at most 0.2 m narrower or 0.3 m wider than the chassis'.
fn track_wider(r: &mut Reader) -> Option<f32> {
    let wider = r.get::<f32>()?;
    wider.is_finite().then_some(wider.clamp(-0.2, 0.3))
}

/// Flares at most 200 mm wider.
fn arch(r: &mut Reader) -> Option<u16> {
    Some(r.get::<u16>()?.min(200))
}

fields!(Steers { lock, ackermann } check |made| {
    (0.1..=1.2).contains(&made.lock) && (-100.0..=150.0).contains(&made.ackermann)
});
fields!(Hub { bolts, bore, face } check |hub| (0.0..=0.2).contains(&hub.face));

fields!(AxleCase { wide, high, nose } check |case| case.fine());
fields!(AxleDrive { prop_shaft as LongText, drive_shafts as LongText, case });
fields!(DriveShafts {
    torque,
    gearbox as LongText,
    hub as LongText,
    diameter,
    joints,
    reach,
} check |made| made.fine());
fields!(PropShaft {
    torque,
    gearbox as LongText,
    axle as LongText,
    diameter,
    reach,
} check |made| made.fine());
listed!(Stage, Stage::ALL);
tagged!(End {
    0 => Flange,
    1 => VBand,
    2 => Slip,
    3 => Weld,
    4 => Tip,
    5 => Port,
    6 => Coupler,
    7 => Clip,
    8 => Mouth,
});
tagged!(Inside {
    0 => Catalyst,
    1 => Resonator,
    2 => Silencer,
    3 => Filter,
    4 => Cooler,
});
tagged!(Boss {
    0 => Lambda,
    1 => Egt,
    2 => AirTemperature,
    3 => Boost,
    4 => Valve,
});
fields!(Shell {
    is,
    size,
    flow,
    holds
});
fields!(Fresh { at, reach });
fields!(Pipe {
    path,
    bore,
    ends,
    shell,
    bosses
});
// (Whether its pipes can be a part's is its definition's or its item's to say.)
fields!(Piping { pipes });
listed!(Metal, Metal::ALL);
fields!(crate::physics::exhaust::Opening { at, to, bore, end });
fields!(Shape { part, metal } check |shape| shape.bounded());
tagged!(Slip {
    0 => Open,
    1 => Viscous { coupling, limit },
    2 => Plates { preload, lock },
    3 => Helical { bias },
});
fields!(Differential {
    coupling,
    limit,
    preload,
    bite,
} check |made| (0.0..=1e4).contains(&made.coupling)
    && (0.0..=1e5).contains(&made.limit)
    && (0.0..=1.0).contains(&made.bite)
    && (0.0..=1.0).contains(&made.preload));

// Brakes: what they're drawn by within what a wheel or a bay holds, no figure that makes nothing
// of the others.
tagged!(Acts {
    0 => Floating,
    1 => Fixed,
    2 => Drum { servo },
});
tagged!(Cast {
    0 => Solid,
    1 => Vented,
    2 => Drilled,
    3 => Slotted,
    4 => Drum { wall },
});
fields!(Room {
    long,
    inside,
    outside,
    over
});
fields!(Caliper { acts, pistons, bore, takes, pad, at, body, color } check |made| made.fine());
fields!(Disc { cast, diameter, thickness, depth, bolts, bore, air } check |made| made.fine());
fields!(Pads { friction, fade, span, left, life } check |made| made.fine());
fields!(Master { bore, rear } check |made| made.fine());
fields!(Booster { gain, diameter, depth } check |made| made.fine());
fields!(Aero {
    drag,
    downforce,
    ground,
    wing,
    openings
});
listed!(Sheet, Sheet::ALL);
tagged!(Addon {
    0 => Wing { span, chord, foot, over, back, swan },
    1 => Splitter { edge, reach },
    2 => Canards { edges, out },
    3 => Diffuser { end, floor, long },
    4 => Flare { edge, out },
});
fields!(Chair { lower, travel, height } check |made| made.fine());
fields!(Knob { name as LongText, low, high, default });
fields!(SlotDef { name as LongText, kind, required, mount, craft, stock });
listed!(Craft, Craft::ALL);
tagged!(Size {
    0 => Tire(size),
    1 => Rim(size),
    2 => Bar(diameter),
    3 => Spring(size),
    4 => Damper(damping),
    5 => Ratio(ratio),
});
fields!(Variant { name as LongText, size, mass, price, rating } check |v| {
    v.mass.is_none_or(|mass| mass.is_finite() && mass >= 0.0)
});
fields!(PartDef {
    id as LongText,
    maker,
    name as LongText,
    variants,
    kind,
    does,
    mounts,
    size,
    mass,
    price,
    painted,
    absent,
    wear,
    cylinders,
    bores,
    needs,
    provides,
    knobs,
    slots,
    sheet,
    addon,
    sport,
});
fields!(Trim { id as LongText, name as LongText, base, stock, year, price, car });
fields!(Assembly { id as LongText, name as LongText, item });

/// How deep a tree of items goes at most (a car, its engine, its long block, a part).
const ITEM_DEPTH: usize = 10;

impl Wire for Item {
    fn put(&self, out: &mut Vec<u8>) {
        // Places past 255: definitions, and tire sizes.
        (self.def as u16).put(out);
        self.paint.put(out);
        (self.variant as u16).put(out);
        self.knobs.put(out);
        self.slots.put(out);
        self.wear.put(out);
        self.shape.as_deref().cloned().put(out);
    }

    /// Read only into a tree that's right for the reader's catalogue (`Item::fine`).
    fn get(r: &mut Reader) -> Option<Self> {
        let item = read_item(r, 0)?;
        match r.catalogue() {
            Some(catalogue) => item.fine(catalogue).then_some(item),
            None => Some(item),
        }
    }
}

fn read_item(r: &mut Reader, depth: usize) -> Option<Item> {
    (depth < ITEM_DEPTH).then_some(())?;
    let def = usize::from(r.get::<u16>()?);
    let paint = r.get()?;
    let variant = usize::from(r.get::<u16>()?);
    let knobs = r.get()?;
    // As `Vec<Option<Item>>` puts them.
    let n: u16 = r.get()?;
    (n <= 256).then_some(())?;
    let slots = (0..n)
        .map(|_| match r.get::<bool>()? {
            false => Some(None),
            true => Some(Some(read_item(r, depth + 1)?)),
        })
        .collect::<Option<_>>()?;
    let wear: Vec<f32> = r.get()?;
    let worn =
        wear.len() <= crate::items::MOST_WEAR && wear.iter().all(|w| (0.0..=1.0).contains(w));
    worn.then_some(())?;
    let shape: Option<Shape> = r.get()?;
    Some(Item {
        def,
        paint,
        variant,
        knobs,
        slots,
        wear,
        shape: shape.map(Box::new),
    })
}

impl Item {
    /// Whether the tree refers only to what's in `catalogue`, with each part in a slot
    /// that takes it, sizes, paints and knobs within what there is, and nothing that can't go together
    /// (`items::engine_misfit`, a car's `items::unmet_need`). Any slot may be empty, a
    /// car's too (it then doesn't run or drive), and pistons not made for their block
    /// only keep the engine from running (`items::engine_lacks`).
    pub fn fine(&self, catalogue: &Catalogue) -> bool {
        let car = (catalogue.defs.get(self.def)).is_some_and(|def| def.kind == Kind::Chassis);
        self.fine_in(catalogue, car) && crate::items::engine_misfit(catalogue, self).is_none()
    }

    fn fine_in(&self, catalogue: &Catalogue, whole: bool) -> bool {
        let Some(def) = catalogue.defs.get(self.def) else {
            return false;
        };
        let knobs = self.knobs.len() == def.knobs.len()
            && (self.knobs.iter().zip(&def.knobs))
                .all(|(x, knob)| (knob.low - 1e-3..=knob.high + 1e-3).contains(x));
        let paint = match self.paint {
            Some(paint) => def.painted && paint < catalogue.paints.len(),
            None => !def.painted,
        };
        // Any slot may be empty (a car lacking a part it needs doesn't run or drive).
        let slots = self.slots.len() == def.slots.len()
            && (self.slots.iter().zip(&def.slots)).all(|(item, slot)| match item {
                Some(item) => {
                    (catalogue.defs.get(item.def)).is_some_and(|d| slot.takes(d))
                        && item.fine_in(catalogue, whole)
                }
                None => true,
            });
        let needs = !(whole && def.kind == Kind::Chassis)
            || crate::items::unmet_need(catalogue, self).is_none();
        let shape = self.shape_fits(catalogue);
        knobs && paint && slots && needs && shape && self.variant < def.variant_count()
    }
}

impl Wire for Catalogue {
    fn put(&self, out: &mut Vec<u8>) {
        self.makers.put(out);
        self.chassis.put(out);
        self.gearboxes.put(out);
        self.clutches.put(out);
        self.paints.put(out);
        self.compounds.put(out);
        self.designs.put(out);
        self.families.put(out);
        self.slots.put(out);
        self.start.put(out);
        self.ecus.put(out);
        self.defs.put(out);
        self.trims.put(out);
        self.assemblies.put(out);
        self.shops.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let mut catalogue = Catalogue {
            makers: r.get()?,
            chassis: r.get()?,
            gearboxes: r.get()?,
            clutches: r.get()?,
            paints: r.get()?,
            compounds: r.get()?,
            designs: r.get()?,
            families: r.get()?,
            slots: r.get()?,
            start: r.get()?,
            ecus: r.get()?,
            defs: r.get()?,
            trims: r.get()?,
            assemblies: r.get()?,
            shops: r.get()?,
            ..Self::default()
        };
        catalogue.rehash();
        catalogue.holds_together().then_some(catalogue)
    }
}

impl Catalogue {
    /// Whether the trims of the chassis `c` say which is its base car (with its first engine)
    /// and which its stock car with each of its engines: one, and only one.
    fn stock_cars_stated(&self, c: usize) -> bool {
        let trims = crate::items::trims_of(self, c);
        let engines = &self.chassis[c].engines;
        let base = crate::items::base_trim(self, c);
        base.is_some()
            && trims.iter().filter(|trim| trim.base).count() == 1
            && trims.iter().filter(|trim| trim.stock).count() == engines.len()
            && (0..engines.len()).all(|o| crate::items::trim_of(self, c, o).is_some())
            && crate::items::trim_of(self, c, 0) == base
    }

    /// Whether every place it refers to is in it, and the lists cars need have something.
    pub fn holds_together(&self) -> bool {
        let wheels = |wheels: &[crate::wheels::Wheel; 2]| {
            (wheels.iter()).all(|wheel| {
                wheel.compound < self.compounds.len() && wheel.design < self.designs.len()
            })
        };
        let chassis = |chassis: &Chassis| {
            chassis.gearbox < self.gearboxes.len()
                && chassis.clutch < self.clutches.len()
                && chassis.paint < self.paints.len()
                && wheels(&chassis.wheels)
                && !chassis.engines.is_empty()
                && (chassis.engines.iter()).all(|code| self.find_engine(code).is_some())
                && chassis.wheelbase > 0.5
                && chassis.mass > 50.0
        };
        let version = |version: &Version| {
            version.block.cylinders > 0
                && !version.block.cams.is_empty()
                && crate::physics::engine::parts::fits(self, &version.preset.chosen)
        };
        let family = |family: &Family| {
            !family.versions.is_empty()
                && family.versions.iter().all(version)
                && (family.versions.iter()).all(|version| {
                    version.preset.ecu < self.ecus.len()
                        && version.preset.manifold < family.manifolds.len()
                        && version.preset.head < family.heads.len()
                })
                && (family.heads.iter()).all(|head| head.bore > 0.0)
        };
        let slot = |slot: &Slot| slot.none.is_none_or(|none| none < slot.parts.len());
        let does = |def: &PartDef| match def.does {
            Does::Chassis(c) => c < self.chassis.len(),
            Does::Tire(c) => c < self.compounds.len(),
            Does::Rim(d) => d < self.designs.len(),
            Does::Spring { made, .. } => made.fine(),
            Does::Gearbox(g) => g < self.gearboxes.len(),
            Does::Differential(slip) => slip.fine(),
            Does::Clutch(k) => k < self.clutches.len(),
            Does::EngineMounts { family } => family < self.families.len(),
            Does::Block { family, version } => {
                (self.families.get(family)).is_some_and(|f| version < f.versions.len())
            }
            Does::EnginePart { slot, part } => {
                (self.slots.get(slot)).is_some_and(|s| part < s.parts.len())
            }
            Does::Piping(ref part) => part.fine(),
            Does::MadeHeader { family } => family < self.families.len(),
            Does::Manifold { family, manifold } => {
                (self.families.get(family)).is_some_and(|f| manifold < f.manifolds.len())
            }
            Does::Head { family, head } => {
                (self.families.get(family)).is_some_and(|f| head < f.heads.len())
            }
            _ => true,
        };
        let kind = |kind: &Kind| match kind {
            Kind::EnginePart(slot) => *slot < self.slots.len(),
            _ => true,
        };
        let sizes = |def: &PartDef| match def.does {
            Does::Tire(_) => def.tires().count() == def.variants.len() && !def.variants.is_empty(),
            Does::AntiRollBar { .. } => {
                (def.variants.iter()).all(|made| matches!(made.size, Size::Bar(_)))
                    && !def.variants.is_empty()
            }
            Does::Rim(_) => def.rims().count() == def.variants.len() && !def.variants.is_empty(),
            Does::Spring { .. } => {
                let fine = |size| matches!(size, Size::Spring(made) if made.fine());
                def.variants.iter().all(|made| fine(made.size)) && !def.variants.is_empty()
            }
            Does::Damper(_) => {
                let fine = |size| matches!(size, Size::Damper(made) if made > 0.0);
                def.variants.iter().all(|made| fine(made.size)) && !def.variants.is_empty()
            }
            Does::AxleDrive(_) => {
                let fine = |size| matches!(size, Size::Ratio(ratio) if ratio > 0.0);
                def.variants.iter().all(|made| fine(made.size)) && !def.variants.is_empty()
            }
            _ => def.variants.is_empty(),
        };
        let def = |def: &PartDef| {
            does(def)
                && sizes(def)
                && def.maker.is_none_or(|maker| maker < self.makers.len())
                && def.addon.as_ref().is_none_or(|addon| addon.fine())
                && kind(&def.kind)
                && def.slots.iter().all(|slot| kind(&slot.kind))
                && def
                    .knobs
                    .iter()
                    .all(|knob| knob.low <= knob.default && knob.default <= knob.high)
        };
        // Every trim makes a car (`resolve` needs a shared catalogue).
        let shared = std::sync::Arc::new(self.clone());
        let trim = |trim: &Trim| trim.car.fine(self) && trim.car.resolve(&shared).is_ok();
        let assembly = |assembly: &Assembly| {
            assembly.item.fine(self) && assembly.item.def(self).kind != Kind::Chassis
        };
        let gearbox = |gearbox: &Gearbox| (1..=MAX_GEARS).contains(&gearbox.gears.len());
        self.start < self.trims.len()
            && !self.clutches.is_empty()
            && self.chassis.iter().all(chassis)
            && self.gearboxes.iter().all(gearbox)
            && self.slots.iter().all(slot)
            && self.families.iter().all(family)
            && self.defs.iter().all(def)
            && self.trims.iter().all(trim)
            && (0..self.chassis.len()).all(|c| self.stock_cars_stated(c))
            && self.assemblies.iter().all(assembly)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::builtin;
    use crate::net::wire::{decode, encode};

    #[test]
    fn the_catalogue_reads_back_as_it_was() {
        let catalogue = builtin();
        assert!(catalogue.holds_together());
        let bytes = encode(&*catalogue);
        println!("the built-in catalogue is {} bytes", bytes.len());
        let read: Catalogue = decode(&bytes).expect("reads back");
        assert_eq!(read.fingerprint(), catalogue.fingerprint());
        assert_eq!(read.chassis, catalogue.chassis);
        assert_eq!(read.families, catalogue.families);
        assert_eq!(read.slots, catalogue.slots);
        assert_eq!(read.compounds, catalogue.compounds);
    }

    #[test]
    fn a_catalogue_that_refers_out_of_itself_is_refused() {
        let mut catalogue = Catalogue::clone(&builtin());
        catalogue.chassis[0].gearbox = catalogue.gearboxes.len();
        assert_eq!(decode::<Catalogue>(&encode(&catalogue)), None);
        let mut catalogue = Catalogue::clone(&builtin());
        catalogue.chassis[0].engines.push("Q99".into());
        assert_eq!(decode::<Catalogue>(&encode(&catalogue)), None);
    }
}
