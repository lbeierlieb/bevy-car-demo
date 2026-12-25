//! What's under the body, drawn from the parts a car is built of: the engine bay (the
//! engine's long block, intake and throttle, air filter, exhaust manifold and turbo, the
//! gearbox, radiator, intercooler and battery; the brakes' booster and master cylinder), the cabin's seats and dashboard, and
//! underneath the fuel tank and the exhaust line part by part (front pipe, catalyst,
//! silencer, tailpipe). One flat-shaded mesh with vertex colours in the body's design
//! frame (see `body`), drawn with it; seen where a body part is missing, through the
//! glass, or from below.

use bevy::prelude::*;

use crate::body::{Body, Builder, CARPET, DARK, Holes, METAL, TRIM, Wheels};
use crate::catalogue::{Catalogue, DIRECT_INJECTORS, HIGH_PRESSURE_PUMP, Shared, THROTTLE_BODY};
use crate::chassis::{Chassis, Orientation};
use crate::cockpit::{DASH_REACH, LAYER};
use crate::geometry::engine::{Measured, frame as engine_frame, gearbox as gearbox_shapes};
use crate::geometry::exhaust::{self, Headers, under_turbine};
use crate::geometry::shafts::{self, bay_of};
use crate::geometry::{Pose, Shape, Solid, brakes, cooling, intake, view};
use crate::items::{BONNET_CUT_OUT, Does, Item, Kind, Panel, Seat};
use crate::physics::cooling::Material;
use crate::physics::engine::carburettor::Carburettor;
use crate::physics::engine::families::{relative_size, usual_throttle};
use crate::physics::engine::hardware::{CamDrive, EngineHardware};
use crate::physics::exhaust::{Boss, End, Inside, Pipe, Piping, Stage};

const CAST: [f32; 3] = [0.42, 0.43, 0.45];
const ALLOY: [f32; 3] = [0.68, 0.69, 0.7];
const COVER: [f32; 3] = [0.08, 0.08, 0.09];
const RED: [f32; 3] = [0.72, 0.08, 0.06];
const HOT: [f32; 3] = [0.4, 0.31, 0.26];
/// Cast iron manifolds and turbine housings.
const IRON: [f32; 3] = [0.24, 0.21, 0.19];
const BLACK: [f32; 3] = [0.03, 0.03, 0.03];
/// The brake fluid's reservoir.
const TANK: [f32; 3] = [0.75, 0.72, 0.6];
const CORE: [f32; 3] = [0.14, 0.14, 0.15];
const CLOTH: [f32; 3] = [0.16, 0.16, 0.18];
/// A hose over a joint.
const RUBBER: [f32; 3] = [0.05, 0.05, 0.06];

/// What the engine fitted to a car comes to (`hardware`, from the tree resolved), and an engine
/// of its size as engines usually are (`stock`): its block's own with the head on it, an air
/// filter and a throttle as its displacement asks for. The parts are drawn by
/// what they change, sizes relative to the stock ones, so any catalogue's parts draw as what
/// they do.
struct Engine {
    hardware: EngineHardware,
    stock: EngineHardware,
}

impl Engine {
    /// `car`'s engine; one that doesn't resolve (not a whole car) is drawn as its
    /// block comes (`version`'s).
    fn of(catalogue: &Shared, car: &Item, family: usize, version: usize) -> Self {
        match car.resolve(catalogue) {
            Ok((_, parts)) => {
                let family = parts.family();
                let mut stock = family.versions[parts.version].block.clone();
                if let Some(head) = family.heads.get(parts.head) {
                    head.fit(&mut stock);
                }
                let two_litres = EngineHardware::default().intake;
                stock.intake.filter_area = two_litres.filter_area * relative_size(&stock);
                stock.intake.throttle_diameter = usual_throttle(&stock);
                let hardware = parts.hardware();
                if hardware.carburettor.is_some() {
                    // (A carburettor has bores of its own.)
                    stock.intake.throttle_diameter = Carburettor::throttle_diameter();
                }
                Self { hardware, stock }
            }
            Err(_) => {
                let block = &catalogue.families[family].versions[version].block;
                Self {
                    hardware: block.clone(),
                    stock: block.clone(),
                }
            }
        }
    }

    /// The fitted engine's `field` over the stock one's (1 where the stock one has none).
    fn ratio(&self, field: impl Fn(&EngineHardware) -> f32) -> f32 {
        let stock = field(&self.stock);
        if stock > 0.0 {
            field(&self.hardware) / stock
        } else {
            1.0
        }
    }
}

/// A key for caching meshes of `car`'s tree: what's fitted where and in what paint.
pub fn key(car: &Item) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    fn walk(item: &Item, hasher: &mut impl Hasher) {
        (item.def, item.paint, item.variant).hash(hasher);
        (item.shape.as_ref()).map(|shape| shape.key()).hash(hasher);
        for slot in &item.slots {
            match slot {
                Some(child) => walk(child, hasher),
                None => usize::MAX.hash(hasher),
            }
        }
    }
    walk(car, &mut hasher);
    hasher.finish()
}

/// Places things in the body's design frame by x from the nose, height, and across
/// (+ right).
struct Frame<'a> {
    body: &'a Body,
    wheels: Wheels,
}

impl Frame<'_> {
    fn at(&self, x: f32, y: f32, across: f32) -> Vec3 {
        Vec3::new(across, y, self.body.z(x, &self.wheels))
    }
}

/// What's under `chassis`' body when it's built of `car` (its tree): the lists of its
/// triangles, built into one mesh with the body (`Body::shell`).
pub(crate) fn underside(catalogue: &Shared, chassis: &Chassis, car: &Item) -> Builder {
    let mut b = Builder::default();
    everything(&mut b, catalogue, chassis, car);
    b
}

/// `chassis`' wheels where `car`'s subframes put them (the drive shafts reach out to them).
fn wheels_of(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Wheels {
    Wheels {
        track: crate::items::track(catalogue, car),
        ..chassis.wheels()
    }
}

/// `underside` into `b`.
fn everything(b: &mut Builder, catalogue: &Shared, chassis: &Chassis, car: &Item) {
    let frame = Frame {
        body: &chassis.body,
        wheels: wheels_of(catalogue, chassis, car),
    };
    engine_bay(b, &frame, catalogue, chassis, car);
    pedal_box(b, catalogue, chassis, car);
    towers(b, catalogue, chassis, car);
    cabin(b, &frame, catalogue, chassis, car);
    if let Some(tank) = crate::items::fuel_parts(catalogue, car).0 {
        view::draw(b, &tank.solid(), DARK);
    }
    let intake = intake::parts(catalogue, car);
    for (stage, _, _, part) in exhaust::parts(catalogue, car).into_iter().chain(intake) {
        piping(b, stage, part);
    }
}

/// A pressed body of `size` along x, its long edges cut off.
fn canister(b: &mut Builder, pose: &Pose, size: Vec3, color: [f32; 3]) {
    let [long, up, wide] = (size / 2.0).to_array();
    let cut = 0.45 * up.min(wide);
    let rim = [
        (up, wide - cut),
        (up - cut, wide),
        (cut - up, wide),
        (-up, wide - cut),
        (-up, cut - wide),
        (cut - up, -wide),
        (up - cut, -wide),
        (up, cut - wide),
    ];
    let at = |x: f32, k: usize| {
        let (y, z) = rim[k % rim.len()];
        pose.point(Vec3::new(x, y, z))
    };
    let ends = [-long, long].map(|x| pose.point(Vec3::X * x));
    for k in 0..rim.len() {
        b.quad(
            at(-long, k),
            at(-long, k + 1),
            at(long, k + 1),
            at(long, k),
            color,
        );
        b.triangle(ends[0], at(-long, k + 1), at(-long, k), color);
        b.triangle(ends[1], at(long, k), at(long, k + 1), color);
    }
}

/// A part of the exhaust or the intake as it's laid in the car: its pipes with their flanges and
/// couplers, the bodies on them, its tips dark inside.
pub(crate) fn piping(b: &mut Builder, stage: Stage, part: &Piping) {
    // (An intake's are many and small.)
    let sides = if stage.takes_air() { 6 } else { 8 };
    for pipe in &part.pipes {
        let path = exhaust::path(pipe);
        let (first, last) = (path[0], path[path.len() - 1]);
        let radius = exhaust::radius(pipe);
        let color = match stage {
            Stage::Front | Stage::Catalyst => HOT,
            Stage::Filter | Stage::Inlet => BLACK,
            Stage::Hot | Stage::Cold => ALLOY,
            _ => METAL,
        };
        let inside = pipe.shell.map(|shell| shell.is);
        if inside == Some(Inside::Filter) {
            // A box, its lid a little lighter; or an open cone, all element.
            match exhaust::solid(pipe) {
                Solid::Box { pose, size } => {
                    let axes = [pose.axes.x_axis, pose.axes.y_axis, pose.axes.z_axis];
                    b.oriented_box(pose.at, axes, size, BLACK);
                    let (lid, up) = match pose.axes.y_axis.y.abs() > 0.5 {
                        true => (Vec3::new(size.x, 0.02, size.z), Vec3::Y * size.y / 2.0),
                        false => (Vec3::new(0.02, size.y, size.z), Vec3::X * size.x / 2.0),
                    };
                    b.oriented_box(pose.point(up), axes, lid + Vec3::splat(0.008), DARK);
                }
                round => view::draw(b, &round, RED),
            }
        } else if pipe.shell.is_some() {
            // The body short of the ends, which are the pipe's, and their cones.
            let along = (last - first).normalize_or(Vec3::Z);
            let body_color = if stage.takes_air() { color } else { METAL };
            let stub = (0.12 * first.distance(last)).min(0.05);
            let body = Pipe {
                path: [first + along * stub, last - along * stub]
                    .map(|at| (at * 1000.0).to_array())
                    .to_vec(),
                ..pipe.clone()
            };
            match exhaust::solid(&body) {
                Solid::Box { pose, size } => canister(b, &pose, size, body_color),
                round => view::draw(b, &round, body_color),
            }
            for (from, to) in [(first, first + along * stub), (last - along * stub, last)] {
                b.tube(from, to, radius, sides, body_color);
            }
        } else {
            // How far two legs go on past the bend between them, so that their outsides meet.
            let past = |way: Vec3, next: Vec3| {
                let bend = way.angle_between(next).min(2.0);
                radius * crate::maths::tan(bend / 2.0)
            };
            let way = |leg: usize| (path[leg + 1] - path[leg]).normalize_or(Vec3::Z);
            let legs = path.len() - 1;
            for leg in 0..legs {
                let (mut from, mut to) = (path[leg], path[leg + 1]);
                if leg > 0 {
                    from -= way(leg) * past(way(leg - 1), way(leg));
                }
                if leg + 1 < legs {
                    to += way(leg) * past(way(leg), way(leg + 1));
                }
                b.tube(from, to, radius, sides, color);
            }
        }
        // The valve on its flange, and the bosses for the sensor and the hose.
        for (boss, along) in &pipe.bosses {
            let (there, way) = exhaust::along(&path, *along);
            let up = (Vec3::Y - way * way.y).normalize_or(Vec3::X);
            let mut stub = |long: f32, wide: f32, color| {
                let from = there + up * (0.9 * radius);
                let to = from + up * (0.1 * radius + long);
                b.round((from, to), wide, 5, [false, true], color);
            };
            match boss {
                Boss::Valve => stub(0.018, 0.02, METAL),
                Boss::AirTemperature => stub(0.02, 0.008, BLACK),
                Boss::Boost => stub(0.015, 0.005, METAL),
                Boss::Lambda | Boss::Egt => {}
            }
        }
        for (end, at, next) in [
            (pipe.ends[0], first, path[1]),
            (pipe.ends[1], last, path[path.len() - 2]),
        ] {
            let way = (next - at).normalize_or(Vec3::Z);
            match end {
                End::Flange | End::VBand => {
                    let wide = if end == End::Flange { 1.6 } else { 1.3 };
                    // (The next one's is on its face.)
                    let flange = (at, at + way * 0.008);
                    b.round(flange, wide * radius, sides, [false, true], METAL);
                }
                End::Slip => {
                    let sleeve = (at, at + way * 0.03);
                    b.round(sleeve, 1.12 * radius, sides, [false, true], METAL);
                }
                // Dark inside, a hair out of the end.
                End::Tip => {
                    b.cylinder(
                        at - way * 0.002,
                        at + way * 0.01,
                        0.85 * radius,
                        sides,
                        BLACK,
                    );
                }
                // Its mouth, dark inside as a tip is.
                End::Mouth => {
                    b.cylinder(
                        at - way * 0.002,
                        at + way * 0.01,
                        0.85 * radius,
                        sides,
                        BLACK,
                    );
                }
                // Its half of the hose over the joint, with its clamp.
                End::Coupler => {
                    b.tube(at, at + way * 0.03, 1.12 * radius, sides, RUBBER);
                    // (A charge pipe's: what only draws has no more than a spring clip.)
                    if stage.charged() {
                        let clamp = at + way * 0.018;
                        b.tube(clamp, clamp + way * 0.007, 1.18 * radius, sides, METAL);
                    }
                }
                End::Clip => b.tube(at, at + way * 0.022, 1.18 * radius, sides, DARK),
                End::Weld | End::Port => {}
            }
        }
    }
}

/// An exhaust part on its own, about its middle, for the catalogue viewer.
#[cfg(editors)]
pub(crate) fn exhaust_alone(stage: Stage, part: &Piping) -> Mesh {
    let mut b = Builder::default();
    piping(&mut b, stage, part);
    let points = part.pipes.iter().flat_map(exhaust::path);
    let (low, high) = points.fold((Vec3::MAX, Vec3::MIN), |(low, high), at| {
        (low.min(at), high.max(at))
    });
    b.build().translated_by(-(low + high) / 2.0)
}

/// Where what `with` has and `without` hasn't is drawn under `chassis`' body: its middle, and how far most of it reaches from there (m). None if
/// nothing of it is drawn.
pub(crate) fn drawn(
    catalogue: &Shared,
    chassis: &Chassis,
    with: &Item,
    without: &Item,
) -> Option<(Vec3, f32)> {
    let draw = |car: &Item| {
        let mut b = Builder::default();
        everything(&mut b, catalogue, chassis, car);
        b
    };
    let bits = |corners: [Vec3; 3]| corners.map(|corner| corner.to_array().map(f32::to_bits));
    let bare: std::collections::HashSet<_> = draw(without).corners().map(bits).collect();
    // (By area, so that a long thin shaft that goes with it weighs little.)
    let left: Vec<(Vec3, f32)> = (draw(with).corners())
        .filter(|corners| !bare.contains(&bits(*corners)))
        .map(|[a, b, c]| ((a + b + c) / 3.0, (b - a).cross(c - a).length() / 2.0))
        .collect();
    let area: f32 = left.iter().map(|(_, area)| area).sum();
    (area > 1e-5).then(|| {
        let middle = left.iter().map(|(at, area)| *at * *area).sum::<Vec3>() / area;
        let spread = (left.iter()).map(|(at, area)| at.distance_squared(middle) * area);
        (middle, 1.6 * (spread.sum::<f32>() / area).sqrt() + 0.05)
    })
}

/// `car`'s engine alone as it's drawn in `chassis` (a car's tree, fitted): with the gearbox
/// and what's bolted to it, without the shafts, and without the radiator and the battery,
/// which are there with no engine too. For the catalogue viewer.
#[cfg(editors)]
pub(crate) fn engine_alone(catalogue: &Shared, chassis: &Chassis, car: &Item) -> Mesh {
    fn without(catalogue: &Catalogue, item: &mut Item, kinds: &[Kind]) {
        let slots = &item.def(catalogue).slots;
        for (slot, fitted) in slots.iter().zip(&mut item.slots) {
            match fitted {
                Some(_) if kinds.contains(&slot.kind) => *fitted = None,
                Some(fitted) => without(catalogue, fitted, kinds),
                None => {}
            }
        }
    }
    let mut car = car.clone();
    let shafts = [Kind::PropShaft, Kind::RearSubframe, Kind::DriveShafts];
    without(catalogue, &mut car, &shafts);
    let mut bare = car.clone();
    without(catalogue, &mut bare, &[Kind::LongBlock]);
    let frame = Frame {
        body: &chassis.body,
        wheels: chassis.wheels(),
    };
    let [mut whole, mut bay] = [Builder::default(), Builder::default()];
    engine_bay(&mut whole, &frame, catalogue, chassis, &car);
    engine_bay(&mut bay, &frame, catalogue, chassis, &bare);
    // (The bay's own comes first.)
    whole.drop_first(bay.triangles());
    whole.build()
}

/// What the front's struts and springs are held up to, in the shell's paint, dull: a strut's tower,
/// closed to the engine down to the frame rail, its top reaching out over the wheel; a shelf off
/// the wheel well over a spring in the bay. (The bodies' models have none.)
fn towers(b: &mut Builder, catalogue: &Catalogue, chassis: &Chassis, car: &Item) {
    use crate::physics::suspension::Linkage;
    /// How thick the metal is, how long a tower is along the car, and how far in of the strut its
    /// wall is (m).
    const THICK: f32 = 0.006;
    const LONG: f32 = 0.24;
    const IN: f32 = 0.08;
    /// The rails' height over the floor.
    const RAIL: f32 = 0.3;
    if chassis.body.open_wheels {
        return;
    }
    let paint = (car.paint.and_then(|paint| catalogue.paints.get(paint)))
        .map_or([0.4; 3], |paint| paint.color);
    let sheet = paint.map(|c| 0.05 + 0.45 * c);
    let linkage = crate::items::linkages(catalogue, car)[0];
    let arms = crate::items::arms_track(catalogue, car)[0];
    let corners = crate::items::corner_parts(catalogue, car);
    let tire = (corners[..2].iter()).find_map(|corner| corner.rim_and_tire(catalogue).1);
    let radius = tire.unwrap_or(chassis.wheels[0].tire).radius();
    let top = crate::geometry::suspension::top(linkage, arms, radius);
    let z = -chassis.wheelbase / 2.0;
    for side in [-1.0, 1.0] {
        // From `x0` to `x1` out from the middle, `y0` to `y1` up, about the axle.
        let mut plate = |[x0, x1]: [f32; 2], [y0, y1]: [f32; 2], [z0, z1]: [f32; 2]| {
            let at = Vec3::new(side * (x0 + x1) / 2.0, (y0 + y1) / 2.0, z + (z0 + z1) / 2.0);
            b.cuboid(at, Vec3::new(x1 - x0, y1 - y0, z1 - z0), sheet);
        };
        let along = [-LONG / 2.0, LONG / 2.0];
        let inner = top.x - IN;
        // (Under a low bonnet, the Shrike's, no higher than it is ahead of the tower.)
        let ahead = chassis.body.front_overhang - LONG / 2.0;
        let up = top.y.min(chassis.body.deck_height(ahead) - THICK);
        let lid = [up, up + THICK];
        match linkage {
            Linkage::Strut => {
                // (No further out: the Shrike's and the Tessel's wings slope down over it.)
                plate([inner, arms / 2.0 + 0.01], lid, along);
                let rail = chassis.body.floor + RAIL;
                plate([inner, inner + THICK], [rail, up], along);
                // (Its ends as deep as the tire lets them be.)
                let over = (2.0 * radius + 0.03).min(up - 0.05);
                for end in along {
                    plate([inner, top.x + IN], [over, up], [end, end + THICK]);
                }
            }
            _ => {
                // (No further than the well's wall.)
                let outer = top.x + 0.02;
                plate([inner, outer], lid, along);
                plate([outer - THICK, outer], [up - 0.2, up], along);
            }
        }
    }
}

/// The brakes' booster where the shell has it, and the master cylinder on it (on the shell of a car
/// without a place for a booster; with that place empty there's nothing it's on).
fn pedal_box(b: &mut Builder, catalogue: &Catalogue, chassis: &Chassis, car: &Item) {
    let does = |kind| (car.fitted(catalogue, kind).next()).map(|part| &part.def(catalogue).does);
    let mut at = brakes::on_the_shell(chassis.brakes_at, chassis.wheelbase);
    let mut draw = |shapes: Vec<Shape>, at: &Pose| {
        for (n, shape) in shapes.iter().enumerate() {
            let color = match (shape.name.contains("booster"), n) {
                (true, _) => COVER,
                (_, 0) => ALLOY,
                _ => TANK,
            };
            view::draw(b, &shape.solid.placed(at), color);
        }
    };
    let slots = &car.def(catalogue).slots;
    if slots.iter().any(|slot| slot.kind == Kind::Booster) {
        let Some(Does::Booster(booster)) = does(Kind::Booster) else {
            return;
        };
        draw(brakes::booster(booster), &at);
        at = at.then(&Pose::shifted(Vec3::X * booster.depth / 1000.0));
    }
    if let Some(Does::MasterCylinder(master)) = does(Kind::MasterCylinder) {
        draw(brakes::master_cylinder(master), &at);
    }
}

/// Half as wide as the floor's tunnel is, and how high over the floor it goes (m; the catalogue's
/// spaces say it too: `tools/models/space.py`), and as an open bay's or an axle's hole in the floor.
const TUNNEL: [f32; 2] = [0.09, 0.27];
const OPEN: f32 = 0.42;

/// Where `car`'s floor is open from below: under its engine and gearbox, along a prop shaft, about an
/// axle drive or a transaxle. The bodies' models have a flat floor under all of it.
pub(crate) fn openings(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Holes {
    let body = &chassis.body;
    if body.open_wheels {
        return Holes::default();
    }
    let drive = shafts::drive(catalogue, chassis, car);
    let front = -chassis.wheelbase / 2.0;
    let (bay, _) = bay_of(catalogue, chassis, car);
    let mut open = Vec::new();
    let mut hole = |half: f32, from: f32, to: f32| {
        open.push([Vec2::new(-half, from), Vec2::new(half, to)]);
    };
    let ends = [-0.5, 0.5].map(|half| front + bay.engine_at + half * bay.length);
    hole(OPEN, ends[0], ends[1]);
    let mount = drive.mount.map(|mount| mount.z);
    if let Some(mount) = mount.filter(|_| bay.orientation == Orientation::Longitudinal) {
        let past = 0.12;
        hole(
            TUNNEL[0] + 0.05,
            mount.min(ends[1]) - past,
            mount.max(ends[0]) + past,
        );
    }
    if let Some([from, to]) = drive.prop {
        hole(TUNNEL[0], from.z.min(to.z), from.z.max(to.z));
    }
    for (axle, sides) in drive.sides.iter().enumerate() {
        let transverse = axle == 0 && bay.orientation == Orientation::Transverse;
        if sides.is_some() && !transverse {
            let at = [front, -front][axle];
            hole(OPEN, at - 0.24, at + 0.24);
        }
    }
    Holes {
        below: body.floor + 0.3,
        open,
    }
}

/// The drive past the gearbox, as the server's check has it (`geometry::shafts`): the gearbox's mount
/// on the car, an axle drive, the prop shaft. The drive shafts swing with their wheels, and a live
/// axle takes its axle drive along: `visuals` draws those.
fn drive_line(b: &mut Builder, catalogue: &Catalogue, chassis: &Chassis, car: &Item) {
    let drive = shafts::drive(catalogue, chassis, car);
    let live = shafts::in_the_axle(crate::items::linkages(catalogue, car)[1]);
    if let Some(mount) = drive.mount.filter(|_| !chassis.body.open_wheels) {
        let there = shafts::gearbox_mount(chassis);
        b.bar(mount, there, 0.05, DARK);
        b.cuboid(there, Vec3::new(0.09, 0.03, 0.07), BLACK);
        // (Across the tunnel, for one along the car's.)
        if chassis.bay.orientation == Orientation::Longitudinal {
            let under = there - Vec3::Y * 0.02;
            b.cuboid(under, Vec3::new(0.34, 0.012, 0.06), METAL);
        }
    }
    let subframe = car.fitted(catalogue, Kind::RearSubframe).next();
    for (axle, on) in [Some(car), subframe].into_iter().enumerate() {
        let made = on.and_then(|on| on.fitted(catalogue, Kind::AxleDrive).next());
        if let Some(Does::AxleDrive(made)) = made.map(|item| &item.def(catalogue).does)
            && !(axle == 1 && live)
        {
            let at = shafts::axle_drive_at(chassis, axle);
            for shape in shafts::axle_drive(&made.case) {
                view::draw(b, &shape.solid.placed(&at), CAST);
            }
        }
    }
    // The sheet over them, where the floor is open (`openings`).
    let floor = chassis.body.floor;
    if let Some([from, to]) = drive.prop.filter(|_| !chassis.body.open_wheels) {
        let (half, high) = (TUNNEL[0], TUNNEL[1]);
        let (middle, long) = ((from.z + to.z) / 2.0, (from.z - to.z).abs());
        let roof = Vec3::new(0.0, floor + high, middle);
        b.cuboid(roof, Vec3::new(2.0 * half, 0.004, long), CARPET);
        for side in [-half, half] {
            let wall = Vec3::new(side, floor + high / 2.0, middle);
            b.cuboid(wall, Vec3::new(0.004, high, long), CARPET);
        }
    }
    let [_, _, prop] = crate::items::shafts(catalogue, car);
    let [_, _, misfit] = crate::items::shaft_misfits(catalogue, car);
    if let (Some(ends), Some(Does::PropShaft(made)), None) = (
        drive.prop,
        prop.map(|item| &item.def(catalogue).does),
        misfit,
    ) && !live
    {
        for solid in shafts::prop_shaft(made, shafts::prop_joints(ends)) {
            view::draw(b, &solid, METAL);
        }
    }
}

/// The radiator with its support, its fans and the intercooler, as the server's check has them
/// (`geometry::cooling`).
fn cooling(b: &mut Builder, catalogue: &Catalogue, chassis: &Chassis, car: &Item) {
    let (made, wheelbase) = (&chassis.cooling, chassis.wheelbase);
    for shape in cooling::support(made, wheelbase) {
        // (With a radiator lying back it would float over it like a board.)
        if made.leans != 0.0 && shape.name == "crash bar" {
            continue;
        }
        view::draw(b, &shape.solid, DARK);
    }
    let (radiator, fans, cooler) = crate::items::cooling_parts(catalogue, car);
    let mut cores = |all: Vec<[Solid; 3]>, at: &Pose, colors: [[f32; 3]; 2]| {
        for [core, ends @ ..] in all {
            view::draw(b, &core.placed(at), colors[0]);
            for end in ends {
                view::draw(b, &end.placed(at), colors[1]);
            }
        }
    };
    let foot = cooling::radiator_at(made, wheelbase);
    if let Some(radiator) = &radiator {
        let colors = match radiator.material {
            Material::Aluminium => [CORE, ALLOY],
            Material::CopperBrass => [CORE, BLACK],
        };
        cores(cooling::core(&radiator.core), &foot, colors);
    }
    if let Some((cooler, at)) = cooler.and_then(|cooler| {
        let at = cooling::cooler_at(made, wheelbase, cooler.layout)?;
        Some((cooler, at))
    }) {
        cores(cooling::core(&cooler.core), &at, [ALLOY, CAST]);
    }
    if let (Some(radiator), Some(fans)) = (&radiator, &fans) {
        let back = foot.then(&cooling::back(radiator));
        for [shroud, motor] in cooling::fan(fans) {
            view::draw(b, &shroud.placed(&back), BLACK);
            view::draw(b, &motor.placed(&back), DARK);
        }
    }
}

/// The engine (with its gearbox beside or behind it, and a rear-wheel drive's shafts and
/// differential), radiator, intercooler and battery.
fn engine_bay(b: &mut Builder, frame: &Frame, catalogue: &Shared, chassis: &Chassis, car: &Item) {
    let body = frame.body;
    let (bay, holder) = bay_of(catalogue, chassis, car);
    let rear = !std::ptr::eq(holder, car) || bay.engine_at > chassis.wheelbase;
    let block = holder.find(catalogue, Kind::LongBlock);
    let engine = block.and_then(|block| match block.def(catalogue).does {
        Does::Block { family, version } => Some(Engine::of(catalogue, car, family, version)),
        _ => None,
    });
    let nose = body.bumpers[0] + 0.03;
    cooling(b, catalogue, chassis, car);
    if body.open_wheels {
        // The battery in the right sidepod, behind its radiator.
        let along = body.front_overhang + chassis.bay.engine_at - 0.2;
        let across = 0.65 * body.half_width(along);
        b.cuboid(
            frame.at(along, body.floor + 0.12, across),
            Vec3::new(0.14, 0.15, 0.17),
            BLACK,
        );
    }
    // A battery in the bay's front left corner, its terminals under the bonnet.
    if !body.open_wheels {
        let y = (body.floor + 0.42).min(body.deck_height(nose + 0.2) - 0.14);
        // (Further in where a nose round in plan, the Linnet's, has its wings slope down over it.)
        let room = body.half_width(nose + 0.13) - 0.178;
        let battery = frame.at(nose + 0.2, y, -(0.36 * body.width).min(room));
        b.cuboid(battery, Vec3::new(0.18, 0.17, 0.14), BLACK);
        b.cuboid(
            battery + Vec3::new(0.05, 0.09, 0.0),
            Vec3::splat(0.025),
            RED,
        );
    }

    // An engine subframe's firewall behind the front seats, across the cabin from the
    // floor to the belt.
    if let Some((_, _, rear_bay)) = crate::items::engine_subframe(catalogue, car) {
        let wall = body.front_overhang + rear_bay.engine_at - rear_bay.length / 2.0;
        let top = body.deck_height(wall) - 0.02;
        let width = 2.0 * 0.92 * body.half_width(wall);
        let middle = (body.floor + top) / 2.0;
        b.cuboid(
            frame.at(wall, middle, 0.0),
            Vec3::new(width, top - body.floor, 0.03),
            DARK,
        );
    }
    let Some((block, engine)) = block.zip(engine) else {
        return;
    };
    let Does::Block {
        family: family_at,
        version,
    } = block.def(catalogue).does
    else {
        return;
    };
    let family = &catalogue.families[family_at];
    let cylinders = family.versions[version].block.cylinders.max(1) as usize;
    // Its head's cams: one cover over a single cam, a wide one with a ridge over each of
    // two.
    let twin_cam = match block.fitted(catalogue, Kind::Head).next() {
        Some(head) => match head.def(catalogue).does {
            Does::Head { head, .. } => {
                (family.heads.get(head)).is_some_and(|head| head.valvetrain.drive == CamDrive::Dohc)
            }
            _ => false,
        },
        None => true,
    };
    // What's drawn only when fitted: the head (on an inline engine: its cams' covers with
    // it) and the gearbox.
    let head = block.fitted(catalogue, Kind::Head).next().is_some();
    let gearbox = holder.find(catalogue, Kind::Gearbox).and_then(|gearbox| {
        match gearbox.def(catalogue).does {
            Does::Gearbox(g) => Some(&catalogue.gearboxes[g]),
            _ => None,
        }
    });
    let hardware = &engine.hardware;
    let charger = hardware.supercharger.map(|charger| charger.roots);
    let (roots, centrifugal) = (charger == Some(true), charger == Some(false));
    // The exhaust manifold, and the turbos on its mounts.
    let manifold = block.find(catalogue, Kind::Manifold);

    // The engine measured by its figures, as the server's check of what fits has it, and its
    // frame: u along the crank, v up, w towards an inline engine's exhaust side.
    let measured = Measured::of(family, hardware);
    let seat = chassis.engine_seat(bay, family_at, family);
    let placed = engine_frame(body, &frame.wheels, bay, seat);
    let axes = [placed.axes.x_axis, placed.axes.y_axis, placed.axes.z_axis];
    let transverse = axes[0].x.abs() > 0.5;
    let two_banks = measured.banks().len() > 1;
    let along = measured.length;
    let x = body.front_overhang + seat[0];
    let bottom = seat[2] - measured.sizes.sump;
    // An engine at the rear keeps the radiator at the front: two coolant lines along the
    // floor from one to the other.
    if rear {
        let ahead = x - if transverse { 0.2 } else { along / 2.0 };
        for side in [-0.12, 0.12] {
            let points = [
                frame.at(nose + 0.06, body.floor + 0.2, side),
                frame.at(nose + 0.3, body.floor - 0.01, side),
                frame.at(ahead - 0.1, body.floor - 0.01, side),
                frame.at(ahead, bottom + 0.25, side),
            ];
            for pair in points.windows(2) {
                b.bar(pair[0], pair[1], 0.035, BLACK);
            }
        }
    }
    // A place on it: along the crank by the block's length, up from the crankshaft and across (m).
    let to = |u: f32, up: f32, w: f32| placed.point(Vec3::new(u * along, up, w));
    // A part's rough shapes, those called as `color` says.
    let shapes = measured.shapes();
    let deck = measured.deck;
    let [head_wide, head_high] = measured.sizes.head;
    let draw = |b: &mut Builder, shapes: &[Shape], at: &Pose, color: &dyn Fn(&str) -> [f32; 3]| {
        for shape in shapes {
            view::draw(b, &shape.solid.placed(at), color(&shape.name));
        }
    };
    draw(b, &shapes.block, &placed, &|name| match name {
        "engine block" => CAST,
        _ => DARK,
    });
    // Red cam covers on a ported head (its throats opened up), the throttle as wide
    // as it is against the stock one's.
    let cover = if engine.ratio(|h| h.ports.intake.throat) > 1.0 {
        RED
    } else {
        COVER
    };
    let throttle = 0.035 * engine.ratio(|h| h.intake.throttle_diameter);
    // The exhaust manifold as fitted (without one there's only where its ports are), and the turbos
    // on its mounts.
    let made = manifold.and_then(|item| match item.def(catalogue).does {
        Does::Manifold { manifold, .. } => family.manifolds.get(manifold),
        _ => None,
    });
    let aside = made.map_or(exhaust::ASIDE, |made| made.aside);
    let made = made.map_or(engine.stock.exhaust.manifold, |made| made.manifold);
    let header = manifold.and_then(|item| item.header(catalogue));
    let mounted = manifold.map_or(0, |item| item.fitted(catalogue, Kind::Turbo).count());
    let headers = Headers::of(family, (&made, aside), mounted, hardware);
    // How thick its tubes are, or a cast one's stubs.
    let inside = made.primary_bore as f32 / 1000.0;
    let (primary, stub) = (
        inside + 2.0 * crate::physics::exhaust::WALL / 1000.0,
        inside + 0.02,
    );
    let banks = headers.gathered(&measured, &placed, cylinders);
    // (One made for the car is drawn as it was made.)
    if let Some(header) = header {
        piping(b, Stage::Front, &exhaust::carried(header, &placed));
    }
    let manifold = manifold.filter(|_| header.is_none());
    let turbos: Vec<(Vec3, f32)> = (banks.iter())
        .filter_map(|bank| Some((bank.end, bank.turbine?)))
        .collect();
    // Direct injection's rail along the head's intake side, and its pump on the cams' covers.
    let there = |slot: usize| {
        (block.find(catalogue, Kind::EnginePart(slot)))
            .is_some_and(|part| !part.def(catalogue).absent)
    };
    let (rail, pump) = (there(DIRECT_INJECTORS), there(HIGH_PRESSURE_PUMP));
    // The intake's room, with its plenum, and the throttle body on its end.
    let intake = measured.intake(hardware.intake.runner_length).solid;
    let ends = intake::throttle_at(&measured, hardware.intake.runner_length, &placed);
    let throttle_body = (block
        .find(catalogue, Kind::EnginePart(THROTTLE_BODY))
        .is_some())
    .then_some(ends);
    if two_banks {
        // Two heads with flat covers on the banks, the intake's plenum over the valley
        // between them with a runner down to each cylinder, the throttle at its front end.
        view::draw(b, &intake.placed(&placed), ALLOY);
        let plenum = placed.point(intake.middle());
        for (bank, side_of) in measured.banks().iter().zip(&banks).rev() {
            let side = bank.axes.y_axis.z.signum();
            let outward = placed.axes * bank.axes.z_axis;
            // (Along the crank by the block's length, up the bank, across it outwards.)
            let on_bank = |u: f32, up: f32, out: f32| {
                placed.point(bank.point(Vec3::new(0.0, up, out))) + axes[0] * (u * along)
            };
            if head {
                let turned = [
                    placed.axes * bank.axes.x_axis,
                    placed.axes * bank.axes.y_axis,
                    outward,
                ];
                let mut part = |up: f32, size: Vec3, color| {
                    b.oriented_box(
                        on_bank(0.0, deck + up * head_high, 0.0),
                        turned,
                        size,
                        color,
                    );
                };
                part(0.3, Vec3::new(along, 0.6 * head_high, head_wide), ALLOY);
                part(
                    0.8,
                    Vec3::new(0.92 * along, 0.4 * head_high, 0.8 * head_wide),
                    cover,
                );
                // (In the head's room, beside the cover on the valley's side.)
                if rail {
                    let along = |u: f32| on_bank(u, deck + 0.68 * head_high, -0.45 * head_wide);
                    b.bar(along(-0.4), along(0.3), 0.018, ALLOY);
                }
                if pump {
                    let at = on_bank(0.4, deck + 0.8 * head_high, -0.45 * head_wide);
                    let size = Vec3::new(0.05, 0.38 * head_high, 0.09 * head_wide);
                    b.oriented_box(at, turned, size, CAST);
                }
            }
            let ports = &side_of.ports;
            let end = side_of.end;
            if manifold.is_none() {
                // (Bare ports.)
            } else if headers.cast {
                // A log along the bank with a stub from each port, out of its rear end down to the
                // collector or into the turbine.
                let log = |port: Vec3| port + outward * 0.045;
                for &port in ports {
                    b.bar(port, log(port), stub, IRON);
                }
                let (first, last) = (log(ports[0]), log(ports[ports.len() - 1]));
                let rear = first - axes[0] * 0.05;
                b.bar(rear, last + axes[0] * 0.03, 0.07, IRON);
                let thick = if side_of.turbine.is_some() {
                    0.07
                } else {
                    0.065
                };
                b.bar(rear, end, thick, IRON);
            } else {
                // A primary from each port out and down to the collector.
                let collector = match side_of.turbine {
                    Some(radius) => end - Vec3::Y * 0.02 - outward * (radius * 0.5),
                    None => end,
                };
                for &port in ports {
                    let bend = port + outward * 0.09;
                    b.bar(port, bend, primary, HOT);
                    b.bar(bend, collector, primary, HOT);
                }
                if side_of.crosses {
                    // Over the bell housing to the other bank's collector.
                    let behind = to(-0.6, 0.24, -0.2);
                    let across = to(-0.6, 0.24, 0.2);
                    b.bar(collector, behind, 0.065, HOT);
                    b.bar(behind, across, 0.065, HOT);
                    b.bar(
                        across,
                        to(-0.42, 0.08, 1.05 * measured.half_width()),
                        0.065,
                        HOT,
                    );
                    continue;
                }
            }
            for &u in &side_of.along {
                let inlet = on_bank(u, deck + 0.4 * head_high, -head_wide / 2.0);
                let entry = plenum + axes[0] * (0.8 * u * along) + axes[2] * (side * 0.08);
                b.bar(inlet, entry, 0.04, ALLOY);
            }
        }
        // (A flat engine's stands on the plenum.)
        let neck = ends[0] - Vec3::Y * (ends[0].y - plenum.y);
        if ends[0].y - neck.y > throttle {
            b.bar(
                neck - axes[0] * 0.03,
                ends[0] - axes[0] * 0.03,
                1.8 * throttle,
                ALLOY,
            );
        }
    } else {
        // Head and cam cover (red on a reworked head).
        if head {
            let mut part = |up: f32, w: f32, size: [f32; 3], color| {
                let size = Vec3::new(size[0] * along, size[1] * head_high, size[2] * head_wide);
                b.oriented_box(to(0.0, deck + up * head_high, w), axes, size, color);
            };
            part(0.25, 0.0, [1.0, 0.5, 1.0], ALLOY);
            if twin_cam {
                part(0.65, 0.0, [0.94, 0.3, 0.8], cover);
                for side in [-0.21, 0.21] {
                    part(0.9, side * head_wide, [0.88, 0.2, 0.24], cover);
                }
            } else {
                part(0.65, 0.0, [0.94, 0.3, 0.56], cover);
                part(0.9, 0.0, [0.84, 0.2, 0.38], cover);
            }
            // (Between the covers at the flywheel's end; the rail under the intake's runners.)
            if pump {
                let at = to(-0.4, deck + 0.9 * head_high, 0.0);
                let size = Vec3::new(0.055, 0.2 * head_high, 0.17 * head_wide);
                b.oriented_box(at, axes, size, CAST);
            }
            if rail {
                let along = |u: f32| to(u, deck + 0.08 * head_high, -head_wide / 2.0 - 0.012);
                b.bar(along(-0.4), along(0.34), 0.02, CAST);
            }
        }
        // The intake: a runner per cylinder from the head out to the plenum on its side, as far
        // out as the runners are long, and the throttle body on its end.
        let [low, high] = intake.placed(&measured.head_at()).bounds();
        let thick = 0.07;
        let plenum = to(0.0, (low.y + high.y) / 2.0, low.z + thick / 2.0);
        let cylinder = |k: usize| ((k as f32 + 0.5) / cylinders as f32 - 0.5) * 0.82;
        for k in 0..cylinders {
            let u = cylinder(k);
            let port = to(u, deck + 0.3 * head_high, -head_wide / 2.0);
            let entry = to(0.8 * u, (low.y + high.y) / 2.0, low.z + thick);
            b.bar(port, entry, 0.045, ALLOY);
        }
        let size = Vec3::new(high.x - low.x, 0.9 * (high.y - low.y), thick);
        b.oriented_box(plenum, axes, size, ALLOY);
        // Beside the head on its exhaust side: up over the deck, and out from the head's face.
        let beside = |u: f32, up: f32, out: f32| to(u, up, head_wide / 2.0 + out);
        let ports: Vec<(f32, Vec3)> = (banks[0].along.iter().copied())
            .zip(banks[0].ports.iter().copied())
            .collect();
        let (end, turbo) = (banks[0].end, banks[0].turbine);
        if manifold.is_none() {
            // (Bare ports.)
        } else if headers.paired && cylinders == 4 && turbo.is_none() {
            // A cast 4-2-1: the ports in pairs (the outer two, the inner two) into two
            // thick runners down to one collector, low, from a flange along the head.
            let flange = deck + 0.2 * head_high;
            b.bar(
                beside(-0.45, flange, 0.02),
                beside(0.45, flange, 0.02),
                0.04,
                IRON,
            );
            for (pair, (a, c)) in [(0, 3), (1, 2)].into_iter().enumerate() {
                let merge = beside(0.12 * (pair as f32 * 2.0 - 1.0), deck - 0.08, 0.055);
                for k in [a, c] {
                    let (u, port) = ports[k];
                    let bend = beside(u * 0.7, deck, 0.055);
                    b.bar(port, bend, stub, IRON);
                    b.bar(bend, merge, stub, IRON);
                }
                b.bar(merge, end, 0.06, IRON);
            }
        } else if headers.cast {
            // A log along the head with a stub from each port, its outlet in the middle:
            // down to the collector, or the turbine on its flange.
            let log = |u: f32| beside(u, deck, 0.05);
            for &(u, port) in &ports {
                b.bar(port, log(u), stub, IRON);
            }
            b.bar(log(-0.42), log(0.42), 0.075, IRON);
            b.bar(
                log(0.0),
                end,
                if turbo.is_some() { 0.07 } else { 0.065 },
                IRON,
            );
        } else if headers.long() && cylinders == 4 {
            // 4-2-1: the primaries in pairs (the outer two, the inner two) into two
            // secondaries, low, then one.
            for (pair, (a, c)) in [(0, 3), (1, 2)].into_iter().enumerate() {
                let merge = beside(0.14 * (pair as f32 * 2.0 - 1.0), 0.06, 0.11);
                for k in [a, c] {
                    let (u, port) = ports[k];
                    let bend = beside(u * 0.8, deck, 0.1);
                    b.bar(port, bend, primary, HOT);
                    b.bar(bend, merge, primary, HOT);
                }
                b.bar(merge, end, 0.045, HOT);
            }
        } else {
            // Tubes into a collector behind the engine, lower the longer they are.
            let collector = match turbo {
                Some(_) => end - Vec3::Y * 0.05,
                None => end,
            };
            let out = if headers.short() {
                0.08
            } else if headers.long() {
                0.12
            } else {
                0.1
            };
            for &(u, port) in &ports {
                let bend = beside(u * 0.6, deck, out);
                b.bar(port, bend, primary, HOT);
                b.bar(bend, collector, primary, HOT);
            }
            // Long tubes that aren't a four's 4-2-1 (a triple's 3-into-1): their merge, a
            // thicker stub on from where they meet.
            if headers.long() && turbo.is_none() {
                b.bar(collector, collector + axes[2] * 0.06, 0.05, HOT);
            }
        }
    }
    if let Some([throat, mouth]) = throttle_body {
        // Its motor (or the cable's wheel) beside it.
        b.cylinder(throat, mouth, throttle + 0.008, 10, ALLOY);
        let beside = (throat + mouth) / 2.0 - Vec3::Y * (throttle + 0.015);
        b.oriented_box(beside, axes, Vec3::new(0.05, 0.035, 0.05), BLACK);
    }
    // The gearbox on the flywheel's end.
    if let Some(made) = gearbox {
        let bell = placed.then(&measured.bell_at());
        draw(b, &gearbox_shapes(made.kind, &made.case), &bell, &|_| CAST);
    }
    if let Some(own) = holder.find(catalogue, Kind::EngineMounts) {
        let family = matches!(own.def(catalogue).does,
            Does::EngineMounts { family } if family == family_at);
        for (n, solid) in measured.mounts(transverse).iter().enumerate() {
            let color = if n % 2 == 0 { DARK } else { BLACK };
            if family {
                view::draw(b, &solid.placed(&placed), color);
            }
        }
    }
    drive_line(b, catalogue, chassis, car);
    // A turbo at each turbine inlet: the turbine's snail and the compressor's beside it, each with its
    // spigots.
    for &(turbine, radius) in &turbos {
        let width = radius * 1.05;
        b.cylinder(
            turbine - axes[0] * (width / 2.0),
            turbine + axes[0] * (width / 2.0),
            radius,
            12,
            IRON,
        );
        // The turbine's outlet, a stub down to the exhaust's flange.
        let under = under_turbine(turbine, radius);
        b.bar(under + Vec3::Y * (radius * 0.5), under, 0.06, IRON);
    }
    let mouths = intake::mouths(catalogue, chassis, car, hardware);
    for compressor in &mouths.compressors {
        view::draw(b, &compressor.housing, ALLOY);
        let Solid::Cylinder { from, to, .. } = compressor.housing else {
            continue;
        };
        for (opening, from) in [
            (&compressor.inlet, to),
            (&compressor.outlet, (from + to) / 2.0),
        ] {
            let mouth = exhaust::at(opening.at);
            let way = Vec3::from(opening.to);
            let radius = opening.bore / 2000.0 + 0.003;
            // (Straight, or by an elbow.)
            let bend = mouth - way * way.dot(mouth - from);
            b.tube(
                from,
                bend + (bend - from).normalize_or_zero() * radius,
                radius,
                8,
                ALLOY,
            );
            b.tube(bend, mouth, radius, 8, ALLOY);
        }
    }
    // Where a bonnet's cut-out goes (over the intake, where a Roots blower sticks up
    // through it): its middle, half its length along the engine's crank and across, and
    // the bonnet's highest point round it.
    let cut_out_middle = to(0.0, measured.top(), if two_banks { 0.0 } else { -0.1 });
    let (half_u, half_w) = (0.32 * along + 0.04, 0.16);
    let cut_out_top = [-1.0, 1.0]
        .into_iter()
        .flat_map(|su| [-1.0, 1.0].map(|sw| (su, sw)))
        .map(|(su, sw)| {
            let p = cut_out_middle + axes[0] * (su * half_u) + axes[2] * (sw * half_w);
            body.deck_height(body.x(p.z, &frame.wheels))
        })
        .fold(f32::MIN, f32::max);
    // A Roots blower on top of the engine, over the intake, sticking up through the
    // bonnet's cut-out; its belt from the
    // crank's pulley at the belt end.
    if roots {
        let base = cut_out_middle;
        let top = cut_out_top + 0.12;
        let rise = (top - base.y).max(0.12);
        let centre = base + Vec3::Y * (rise / 2.0);
        b.oriented_box(centre, axes, Vec3::new(0.58 * along, rise, 0.24), ALLOY);
        for k in 0..5 {
            let u = (k as f32 / 4.0 - 0.5) * 0.5 * along;
            b.oriented_box(
                centre + axes[0] * u + Vec3::Y * 0.02,
                axes,
                Vec3::new(0.015, rise - 0.02, 0.26),
                CAST,
            );
        }
        // The scoop on top, and the pulley and belt down to the crank.
        b.oriented_box(
            Vec3::new(centre.x, top + 0.04, centre.z),
            axes,
            Vec3::new(0.32 * along, 0.08, 0.2),
            BLACK,
        );
        let pulley = base + axes[0] * (0.34 * along) + Vec3::Y * 0.04;
        b.cylinder(
            pulley - axes[0] * 0.02,
            pulley + axes[0] * 0.02,
            0.06,
            10,
            DARK,
        );
        b.bar(pulley, to(0.55, 0.0, 0.0), 0.02, BLACK);
    }
    // A bonnet with a cut-out: the opening over the intake (where a Roots blower sticks
    // through) framed in the bonnet's paint, dark down into the engine bay when there's no
    // blower in it.
    if let Some(bonnet) = car.fitted(catalogue, Kind::Body(Panel::Bonnet)).next()
        && (bonnet.def(catalogue).provides.iter()).any(|p| p == BONNET_CUT_OUT)
    {
        let paint = bonnet.paint.or(car.paint).unwrap_or(0);
        let color = catalogue.paints.get(paint).map_or([0.5; 3], |p| p.color);
        let ring = Vec3::new(cut_out_middle.x, cut_out_top + 0.01, cut_out_middle.z);
        for (u, w, long) in [
            (0.0, half_w, true),
            (0.0, -half_w, true),
            (half_u, 0.0, false),
            (-half_u, 0.0, false),
        ] {
            let size = if long {
                Vec3::new(2.0 * half_u + 0.04, 0.04, 0.04)
            } else {
                Vec3::new(0.04, 0.04, 2.0 * half_w)
            };
            b.oriented_box(ring + axes[0] * u + axes[2] * w, axes, size, color);
        }
        if !roots {
            let size = Vec3::new(2.0 * half_u, 0.02, 2.0 * half_w);
            b.oriented_box(ring + Vec3::Y * 0.005, axes, size, BLACK);
        }
    }
    // A centrifugal supercharger's pulley, and its belt from the crank.
    if centrifugal && let Some(made) = mouths.compressors.first() {
        let Solid::Cylinder { from, .. } = made.housing else {
            return;
        };
        b.cylinder(from, from + axes[0] * 0.04, 0.05, 10, DARK);
        b.bar(from + axes[0] * 0.02, to(0.55, 0.0, 0.0), 0.02, BLACK);
    }
}

/// The seats fitted and a dashboard across the cabin's front.
fn cabin(b: &mut Builder, frame: &Frame, catalogue: &Catalogue, chassis: &Chassis, car: &Item) {
    let body = frame.body;
    let Some((start, _)) = body.cockpit() else {
        return;
    };
    let [eye, eye_height, left] = chassis.eye;
    // (The block's top is 2 cm under the deck; under the cockpit's dash where an open car's is low.)
    let mut deck = body.deck_height(start + 0.2);
    let mut width = 2.0 * body.cabin_half_width(start + 0.3);
    if let Some([half, top]) = body.low_dash(eye - DASH_REACH, eye_height - 0.17) {
        deck = deck.min(top - LAYER + 0.02);
        width = 2.0 * half;
    }
    // No nearer the driver than the cockpit's dash (`cockpit.rs`), or it hides the gauges
    // (the Merrow's eye is close behind the cockpit's start); a `LAYER` short of its rear
    // face, or the two flicker through each other far out on the map.
    // (A formula car's tub is its dash and its floor: the model's.)
    let open = body.open_wheels;
    let depth = (eye - DASH_REACH - LAYER - start).clamp(0.1, 0.4);
    if !open {
        b.cuboid(
            frame.at(start + depth / 2.0, deck - 0.1, 0.0),
            Vec3::new(width, 0.16, depth),
            TRIM,
        );
    }
    let floor = body.floor + 0.08;
    // The cushions' middle: off the floor, lower for a driver sitting low.
    let cushion = (floor + 0.2).min(eye_height - 0.68);
    let lower = crate::adjust::seat_lower(catalogue, car);
    // Carpet over the floor pan, between the wells, either side of a prop shaft's tunnel.
    let rear = body.front_overhang + chassis.wheelbase - 0.4;
    let tunnel = shafts::drive(catalogue, chassis, car).prop.is_some();
    let half = if tunnel { TUNNEL[0] } else { 0.0 };
    for side in [-1.0, 1.0] {
        if open {
            break;
        }
        let wide = width / 2.0 - half;
        b.cuboid(
            frame.at(
                (start + rear) / 2.0,
                floor - 0.04,
                side * (half + wide / 2.0),
            ),
            Vec3::new(wide, 0.02, rear - start),
            CARPET,
        );
    }
    let mut fronts = 0;
    let mut driver = None;
    let slots = &car.def(catalogue).slots;
    for (slot, item) in slots.iter().zip(&car.slots) {
        let Kind::Seat(seat) = slot.kind else {
            continue;
        };
        let front = seat == Seat::Front;
        if front {
            fronts += 1;
        }
        // (Nothing on a bracket without its seat.)
        let Some(item) = item
            .as_ref()
            .filter(|item| item.slots.iter().all(Option::is_some))
        else {
            continue;
        };
        if front {
            // (The passenger's sits as the driver's, if it's one like it.)
            let same = driver.get_or_insert(item.def) == &item.def;
            let cushion = if same { cushion - lower } else { cushion };
            // The driver's on the left, the passenger on the right.
            let across = if fronts == 1 { -left } else { left };
            let x = eye + 0.1;
            b.cuboid(
                frame.at(x, cushion, across),
                Vec3::new(0.48, 0.12, 0.5),
                CLOTH,
            );
            // A formula car's driver lies back in a moulded seat, the head against the
            // airbox: no upright back or headrest.
            if open {
                let lean = Quat::from_rotation_x(-0.75);
                let axes = [lean * Vec3::X, lean * Vec3::Y, lean * Vec3::Z];
                let back = frame.at(x + 0.24, cushion + 0.2, across);
                b.oriented_box(back, axes, Vec3::new(0.42, 0.45, 0.08), CLOTH);
                continue;
            }
            let lean = Quat::from_rotation_x(-0.25);
            let axes = [lean * Vec3::X, lean * Vec3::Y, lean * Vec3::Z];
            let back = frame.at(x + 0.3, cushion + 0.35, across);
            b.oriented_box(back, axes, Vec3::new(0.48, 0.62, 0.1), CLOTH);
            let head = back + axes[1] * 0.38;
            b.oriented_box(head, axes, Vec3::new(0.24, 0.16, 0.08), CLOTH);
        } else {
            let x = eye + 1.0;
            let bench = 2.0 * 0.85 * body.cabin_half_width(x);
            b.cuboid(
                frame.at(x, cushion, 0.0),
                Vec3::new(bench, 0.12, 0.45),
                CLOTH,
            );
            let lean = Quat::from_rotation_x(-0.3);
            let axes = [lean * Vec3::X, lean * Vec3::Y, lean * Vec3::Z];
            // (Under a low rear end, a fastback's, only as high as it lets it.)
            let back = frame.at(x + 0.28, cushion + 0.28, 0.0);
            let (roof, deck) = (body.outline_height(x + 0.36), body.deck_height(x + 0.36));
            let room = roof - 0.05 - (cushion + 0.28);
            let high = (0.275 + room / axes[1].y).min(0.55);
            // (Up beside a low rear glass, the hips fall away: no wider than the roof there.)
            let top = cushion + 0.28 + (high - 0.275) * axes[1].y;
            let beside = deck < roof && roof < deck + 0.15 && top > deck - 0.08;
            let wide = bench * if beside { body.tumblehome } else { 1.0 };
            let back = back - axes[1] * (0.55 - high) / 2.0;
            b.oriented_box(back, axes, Vec3::new(wide, high, 0.1), CLOTH);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(catalogue: &Shared, chassis: &Chassis, car: &Item) -> Mesh {
        underside(catalogue, chassis, car).build()
    }

    fn triangles(mesh: &Mesh) -> usize {
        mesh.count_vertices() / 3
    }

    /// How far out from the middle what's drawn may reach: the body's sides, side pipes
    /// past them, a formula car's drive shafts out to its wheels.
    fn outside(chassis: &Chassis) -> f32 {
        let body = &chassis.body;
        if body.open_wheels {
            return chassis.track[0].max(chassis.track[1]) / 2.0;
        }
        body.width / 2.0 + if body.side_pipes { 0.12 } else { 0.0 }
    }

    #[test]
    fn what_is_fitted_is_drawn() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        for trim in &catalogue.trims {
            let Does::Chassis(c) = trim.car.def(&catalogue).does else {
                panic!("not a car");
            };
            let chassis = &catalogue.chassis[c];
            let mesh = mesh(&catalogue, chassis, &trim.car);
            let count = triangles(&mesh);
            assert!((300..4000).contains(&count), "{}: {count}", trim.name);
            // Within the body's length and width, above the ground.
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("no positions");
            };
            // Side pipes stand out of the body, a formula car's drive shafts out to its
            // open wheels.
            let body = &chassis.body;
            let wide = outside(chassis);
            for p in positions {
                let p = Vec3::from_array(*p);
                assert!(p.y > 0.0 && p.y < body.height(), "{p}");
                assert!(p.x.abs() < wide, "{}: {p}", trim.name);
            }
            // Seats out, fewer triangles; another key.
            let mut stripped = trim.car.clone();
            let slots = stripped.def(&catalogue).slots.clone();
            for (slot, item) in slots.iter().zip(&mut stripped.slots) {
                if matches!(slot.kind, Kind::Seat(_)) {
                    *item = None;
                }
            }
            assert!(triangles(&self::mesh(&catalogue, chassis, &stripped)) < count);
            assert_ne!(key(&stripped), key(&trim.car));
        }
        // A turbo shows.
        let chassis = &catalogue.chassis[crate::catalogue::car("Vireo")];
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut parts = setup.engine.parts.clone();
        parts.fit_turbo(2);
        parts.manifold = parts.turbo_manifold().unwrap();
        let turbo = crate::items::assemble(&catalogue, Some(car), &setup.build, &parts).unwrap();
        let manifold = turbo.find(&catalogue, Kind::Manifold).unwrap();
        assert!(manifold.fitted(&catalogue, Kind::Turbo).next().is_some());
        let slot = crate::catalogue::SUPERCHARGER;
        fn swap(item: &mut Item, catalogue: &Catalogue, slot: usize, def: usize) {
            let kinds: Vec<Kind> = (item.def(catalogue).slots.iter()).map(|s| s.kind).collect();
            for (kind, child) in kinds.into_iter().zip(&mut item.slots) {
                if let Some(child) = child {
                    if kind == Kind::EnginePart(slot) {
                        child.def = def;
                    } else {
                        swap(child, catalogue, slot, def);
                    }
                }
            }
        }
        let (plain, boosted) = (
            triangles(&mesh(&catalogue, chassis, car)),
            triangles(&mesh(&catalogue, chassis, &turbo)),
        );
        assert!(boosted > plain, "{boosted} vs {plain}");
        // So do the superchargers: the centrifugal one on the block, the Roots blower on
        // its blower manifold.
        let def = (catalogue.defs.iter())
            .position(|d| d.does == Does::EnginePart { slot, part: 1 })
            .unwrap();
        let mut charged = car.clone();
        swap(&mut charged, &catalogue, slot, def);
        assert!(triangles(&mesh(&catalogue, chassis, &charged)) > plain);
        let mut parts = setup.engine.parts.clone();
        parts.chosen[crate::catalogue::items::INTAKE_MANIFOLD] = crate::catalogue::BLOWER_MANIFOLD;
        parts.chosen[crate::catalogue::ROOTS_BLOWER] = 1;
        let blown = crate::items::assemble(&catalogue, Some(car), &setup.build, &parts).unwrap();
        assert!(triangles(&mesh(&catalogue, chassis, &blown)) > plain);
    }

    /// Parts are drawn by what they do, not by their names: renamed, a car with every kind
    /// of bolt-on draws the same, and each bolt-on draws otherwise than the stock part.
    #[test]
    fn what_is_missing_isnt_drawn() {
        use crate::car::tests_with_parts::fit;
        let catalogue = crate::catalogue::builtin();
        // A transverse inline four, a longitudinal V8 (its heads are drawn with the banks).
        let heads: [&[&str]; 2] = [&["Cylinder head"], &[]];
        for (trim, head) in ["vireo.1-6", "corwin.4-7"].into_iter().zip(heads) {
            let car = &catalogue.trims.iter().find(|t| t.id == trim).unwrap().car;
            let Does::Chassis(c) = car.def(&catalogue).does else {
                panic!("not a car");
            };
            let chassis = &catalogue.chassis[c];
            let count = |car: &Item| triangles(&mesh(&catalogue, chassis, car));
            let whole = count(car);
            // No engine (nor its gearbox, the radiator and battery stay), no head, no
            // gearbox: each draws less.
            for slots in [&["Engine"][..], head, &["Gearbox"]] {
                if slots.is_empty() {
                    continue;
                }
                let mut lacking = car.clone();
                fit(&catalogue, &mut lacking, slots, None);
                let fewer = count(&lacking);
                assert!(
                    fewer < whole,
                    "{trim} without {slots:?}: {fewer} of {whole}"
                );
                assert!(fewer > 0, "{trim} without {slots:?}");
                assert_ne!(key(&lacking), key(car));
            }
        }
    }

    #[test]
    fn parts_are_drawn_by_what_they_do() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let chassis = &catalogue.chassis[crate::catalogue::car("Vireo")];
        let stock = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let fitted = |catalogue: &Catalogue, car: &mut Item, ids: &[&str]| {
            for id in ids {
                let def = (catalogue.defs.iter()).position(|d| d.id == *id).unwrap();
                let kind = catalogue.defs[def].kind;
                let item = crate::items::find_mut(catalogue, car, kind).unwrap();
                item.def = def;
            }
        };
        let changes: [&[&str]; 8] = [
            &["intake-manifold.long-runners"],
            &["throttle-body.biggest"],
            &["vireo.intake.air-filter-panel"],
            &["vireo.intake.air-filter-cone"],
            &["porting.ported"],
            &["vireo.exhaust.middle-pipe-reduced"],
            &["vireo.exhaust.catalyst-straight"],
            &["vireo.exhaust.silencer-straight"],
        ];
        // What's drawn: the vertices' places and colours.
        let positions = |catalogue: &Shared, car: &Item| {
            let mesh = mesh(catalogue, chassis, car);
            let [places, colours] = [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_COLOR]
                .map(|attribute| format!("{:?}", mesh.attribute(attribute).unwrap()));
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(places, colours), &mut hasher);
            std::hash::Hasher::finish(&hasher)
        };
        let plain = positions(&catalogue, stock);
        let mut renamed = (*catalogue).clone();
        for slot in &mut renamed.slots {
            for (k, part) in slot.parts.iter_mut().enumerate() {
                part.name = format!("part {k}");
            }
        }
        let renamed = std::sync::Arc::new(renamed);
        for ids in changes {
            let mut car = stock.clone();
            fitted(&catalogue, &mut car, ids);
            assert!(car.fine(&catalogue), "{ids:?}");
            let drawn = positions(&catalogue, &car);
            assert_ne!(drawn, plain, "{ids:?}");
            assert_eq!(positions(&renamed, &car), drawn, "{ids:?}");
        }
    }

    /// `car` with the manifold `id` on its engine and the turbo `turbo` on every mount.
    fn with_manifold(catalogue: &Catalogue, car: &Item, id: &str, turbo: Option<&str>) -> Item {
        let def = |id: &str| (catalogue.defs.iter()).position(|d| d.id == id).unwrap();
        let mut car = car.clone();
        // The part with the manifold's slot (the head), wherever it is.
        fn holder<'a>(catalogue: &Catalogue, item: &'a mut Item) -> Option<&'a mut Item> {
            if item
                .def(catalogue)
                .slots
                .iter()
                .any(|s| s.kind == Kind::Manifold)
            {
                return Some(item);
            }
            item.slots
                .iter_mut()
                .flatten()
                .find_map(|child| holder(catalogue, child))
        }
        let engine = holder(catalogue, &mut car).unwrap();
        let at = (engine.def(catalogue).slots.iter())
            .position(|s| s.kind == Kind::Manifold)
            .unwrap();
        let mut manifold = Item::new(catalogue, def(id), 0);
        let old = engine.slots[at].take().unwrap();
        let mounts = manifold.def(catalogue).slots.clone();
        for (slot, mount) in mounts.iter().zip(&mut manifold.slots) {
            *mount = match (slot.kind, turbo) {
                (Kind::Turbo, Some(turbo)) => Some(Item::new(catalogue, def(turbo), 0)),
                (Kind::Turbo, None) => None,
                // What else is on it (the lambda sensor) moves over.
                (kind, _) => (old.slots.iter().flatten())
                    .find(|i| i.def(catalogue).kind == kind)
                    .cloned(),
            };
        }
        engine.slots[at] = Some(manifold);
        assert!(car.fine(catalogue), "{id} with {turbo:?}");
        car
    }

    #[test]
    fn every_manifold_is_drawn_with_a_turbo_on_each_mount() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        for trim in &catalogue.trims {
            let Does::Chassis(c) = trim.car.def(&catalogue).does else {
                panic!("not a car");
            };
            let chassis = &catalogue.chassis[c];
            let body = &chassis.body;

            let block = trim.car.find(&catalogue, Kind::LongBlock).unwrap();
            let Does::Block { family, .. } = block.def(&catalogue).does else {
                panic!("no block");
            };
            let mut seen = Vec::new();
            // (A supercharged engine takes no turbo: its turbo manifold isn't tried.)
            let (_, parts) = trim.car.resolve(&catalogue).expect("a car");
            let blown = parts.hardware().supercharger.is_some();
            for made in &catalogue.families[family].manifolds {
                if made.mounts && blown {
                    continue;
                }
                let turbo = made.mounts.then_some("turbo.45-mm");
                let car = with_manifold(&catalogue, &trim.car, &made.id, turbo);
                let mesh = mesh(&catalogue, chassis, &car);
                let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("no positions");
                };
                let wide = outside(chassis);
                for p in positions {
                    let p = Vec3::from_array(*p);
                    assert!(p.y > 0.0 && p.y < body.height(), "{}: {p}", made.id);
                    assert!(p.x.abs() < wide, "{}: {p}", made.id);
                }
                // Every manifold looks different, and the empty mounts less than full. (One that's
                // another's but for how wide it is inside looks it.)
                let count = triangles(&mesh);
                for (other, as_many, at) in &seen {
                    let mut twin = made.manifold;
                    let other: &&crate::physics::engine::families::ManifoldDef = other;
                    twin.primary_bore = other.manifold.primary_bore;
                    let wider = twin == other.manifold && made.manifold != twin;
                    assert!(*as_many != count || wider, "{}: {count}", made.id);
                    assert!(at != positions, "{} is drawn as {}", made.id, other.id);
                }
                seen.push((made, count, positions.clone()));
                if made.mounts {
                    let empty = with_manifold(&catalogue, &trim.car, &made.id, None);
                    let bare = triangles(&self::mesh(&catalogue, chassis, &empty));
                    assert!(bare < count, "{}: {bare} {count}", made.id);
                }
            }
        }
        // The R80's pair of turbo manifolds carries two turbos, the 10-into-1 one: the
        // pair more to draw (a snail, a compressor and their pipes each).
        let merrow = (catalogue.trims.iter())
            .find(|t| t.id == "merrow.r80")
            .unwrap();
        let chassis = &catalogue.chassis[crate::catalogue::car("Merrow")];
        let [pair, crossover] = [
            "r-series.exhaust-manifold.turbo",
            "r-series.exhaust-manifold.turbo-crossover",
        ]
        .map(|id| {
            let car = with_manifold(&catalogue, &merrow.car, id, Some("turbo.45-mm"));
            let empty = with_manifold(&catalogue, &merrow.car, id, None);
            triangles(&mesh(&catalogue, chassis, &car))
                - triangles(&mesh(&catalogue, chassis, &empty))
        });
        assert!(pair > crossover, "{pair} {crossover}");
    }

    /// A car's shell (`Body::shell`) is its body's mesh with its underside's after it,
    /// to the bit, as merging the two meshes gave; with neither model, its underside.
    #[test]
    fn a_shell_is_its_body_then_its_underside() {
        let catalogue = crate::catalogue::builtin();
        let same = |a: &Mesh, b: &Mesh, what: &str| {
            assert_eq!(a.count_vertices(), b.count_vertices(), "{what}");
            for attribute in [
                Mesh::ATTRIBUTE_POSITION,
                Mesh::ATTRIBUTE_NORMAL,
                Mesh::ATTRIBUTE_COLOR,
            ] {
                let bytes = |m: &Mesh| m.attribute(attribute).map(|a| a.get_bytes().to_vec());
                assert!(bytes(a) == bytes(b), "{what}: {}", attribute.name);
            }
            assert_eq!(a.indices(), b.indices(), "{what}");
        };
        for trim in &catalogue.trims {
            let Does::Chassis(c) = trim.car.def(&catalogue).does else {
                panic!("not a car");
            };
            let chassis = &catalogue.chassis[c];
            let dress = crate::items::dress(&catalogue, &trim.car);
            let under = underside(&catalogue, chassis, &trim.car);
            let (shell, drawn) = chassis.body.shell(&dress, &Holes::default(), &under);
            assert!(drawn, "{}", trim.name);
            let mut merged = chassis.body.mesh(&dress).unwrap();
            merged.merge(&under.build()).unwrap();
            same(&shell, &merged, &trim.name);
        }
        let mut body = catalogue.chassis[crate::catalogue::car("Vireo")]
            .body
            .clone();
        body.model ^= 1;
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let under = underside(
            &catalogue,
            &catalogue.chassis[crate::catalogue::car("Vireo")],
            car,
        );
        let (shell, drawn) = body.shell(
            &crate::items::dress(&catalogue, car),
            &Holes::default(),
            &under,
        );
        assert!(!drawn);
        same(&shell, &under.build(), "no model");
    }

    /// What building a car's shell (`Body::shell`) and its underside take, a car on
    /// average over the stock cars (the shell's time the median of 20 builds):
    /// `cargo test --profile release-dev car_shell_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn car_shell_costs() {
        use crate::terrain::memory::measure;
        let catalogue = crate::catalogue::builtin();
        let (mut allocs, mut bytes, mut peak, mut seconds) = (0, 0, 0, 0.0);
        let mut unders = (0, 0);
        for trim in &catalogue.trims {
            let Does::Chassis(c) = trim.car.def(&catalogue).does else {
                panic!("not a car");
            };
            let chassis = &catalogue.chassis[c];
            let dress = crate::items::dress(&catalogue, &trim.car);
            let (under, took) = measure(|| underside(&catalogue, chassis, &trim.car));
            let holes = openings(&catalogue, chassis, &trim.car);
            unders = (unders.0 + took.allocs, unders.1 + took.allocated);
            // The first build reads the model.
            std::hint::black_box(chassis.body.shell(&dress, &holes, &under));
            let mut times = Vec::new();
            for round in 0..20 {
                let (shell, took) = measure(|| chassis.body.shell(&dress, &holes, &under));
                std::hint::black_box(shell);
                times.push(took.seconds);
                if round == 0 {
                    allocs += took.allocs;
                    bytes += took.allocated;
                    peak = peak.max(took.peak);
                }
            }
            times.sort_by(f64::total_cmp);
            seconds += times[10];
        }
        let n = catalogue.trims.len() as f64;
        println!(
            "{} stock cars, a shell: {:.1} allocations, {:.0} KB, {:.3} ms (the heap's peak \
             {:.0} KB at most); an underside: {:.1} allocations, {:.0} KB",
            catalogue.trims.len(),
            allocs as f64 / n,
            bytes as f64 / n / 1e3,
            seconds / n * 1e3,
            peak as f64 / 1e3,
            unders.0 as f64 / n,
            unders.1 as f64 / n / 1e3,
        );
    }
}
