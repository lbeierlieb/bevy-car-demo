//! What's under the body, drawn from the parts a car is built of: the engine bay (the
//! engine's long block, intake and throttle, air filter, exhaust manifold and turbo, the
//! gearbox, radiator, intercooler and battery; the brakes' booster and master cylinder), the cabin's seats and dashboard, and
//! underneath the fuel tank and the exhaust line part by part (front pipe, catalyst,
//! silencer, tailpipe). One flat-shaded mesh with vertex colours in the body's design
//! frame (see `body`), drawn with it; seen where a body part is missing, through the
//! glass, or from below.

use bevy::prelude::*;

use crate::body::{Body, Builder, CARPET, DARK, Holes, METAL, TRIM, Wheels};
use crate::catalogue::{Catalogue, Shared};
use crate::chassis::{Chassis, Orientation, Tunnel};
use crate::cockpit::{DASH_REACH, LAYER};
use crate::geometry::engine::{Measured, frame as engine_frame, gearbox as gearbox_shapes};
use crate::geometry::shafts::{self, bay_of};
use crate::geometry::{Pose, Shape, Solid, brakes, view};
use crate::items::{BONNET_CUT_OUT, Does, Item, Kind, Panel, Seat};
use crate::physics::engine::carburettor::Carburettor;
use crate::physics::engine::families::{relative_size, usual_throttle};
use crate::physics::engine::hardware::{CamDrive, EngineHardware, Made};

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
/// How far the exhaust hangs under the floor (its pipe's centre).
const HANG: f32 = 0.03;
/// An air filter flowing more than this over the stock one is drawn as an open cone.
const OPEN_FILTER: f32 = 1.5;

/// A turbo's turbine snail's radius over its turbine wheel's diameter.
const SNAIL: f32 = 1.465;

/// A plain radiator's frontal area (m²): a bigger one is drawn bigger.
const PLAIN_RADIATOR: f32 = 0.24;

/// What the engine fitted to a car comes to (`hardware`, from the tree resolved), and an engine
/// of its size as engines usually are (`stock`): its block's own with the head on it, an air
/// filter and a throttle as its displacement asks for, a plain radiator. The parts are drawn by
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
                stock.cooling.radiator_area = PLAIN_RADIATOR;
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

    /// How much bigger across a flow area fitted is than the stock one (√ of the areas).
    fn wider(&self, area: impl Fn(&EngineHardware) -> Option<f32>) -> f32 {
        self.ratio(|h| area(h).unwrap_or(0.0)).sqrt()
    }
}

/// A key for caching meshes of `car`'s tree: what's fitted where and in what paint.
pub fn key(car: &Item) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    fn walk(item: &Item, hasher: &mut impl Hasher) {
        (item.def, item.paint, item.variant).hash(hasher);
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

/// How the exhaust manifold fitted looks: cast (a log with stubs) or bent of tubes, its
/// primaries' length against its family's usual ones, how many branches it gathers
/// the cylinders into, and the turbos on its mounts (their turbine snails' radius, m).
struct Headers {
    cast: bool,
    /// Cast in pairs (a cast 4-2-1).
    paired: bool,
    share: f32,
    branches: u32,
    turbos: Vec<f32>,
}

impl Headers {
    fn of(
        catalogue: &Catalogue,
        manifold: Option<&Item>,
        family: &crate::physics::engine::families::Family,
        engine: &Engine,
    ) -> Self {
        let made = manifold.and_then(|item| match item.def(catalogue).does {
            Does::Manifold { manifold, .. } => family.manifolds.get(manifold),
            _ => None,
        });
        // (The factory's where there's none.)
        let made = made.map_or(engine.stock.exhaust.manifold, |made| made.manifold);
        let share = made.primary_length / family.primaries;
        // A turbo on each mount filled, its snail as big as its turbine wheel (which the
        // turbo is sized to the displacement behind its mount with).
        let snail = (engine.hardware.turbo).map(|turbo| SNAIL * turbo.turbine.diameter);
        let turbos = match (manifold, snail) {
            (Some(item), Some(snail)) => {
                item.fitted(catalogue, Kind::Turbo).map(|_| snail).collect()
            }
            _ => Vec::new(),
        };
        Self {
            cast: made.made != Made::Tubes,
            paired: made.made == Made::CastPaired,
            share,
            branches: made.branches,
            turbos,
        }
    }

    fn short(&self) -> bool {
        self.share < 0.8
    }

    fn long(&self) -> bool {
        self.share > 1.2
    }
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
    exhaust_after(&mut b, catalogue, chassis, car);
    b
}

/// `underside` into `b`, and how the exhaust runs.
fn exhaust_after(
    b: &mut Builder,
    catalogue: &Shared,
    chassis: &Chassis,
    car: &Item,
) -> Option<(Vec<Vec<Vec3>>, f32)> {
    let exhaust = above(b, catalogue, chassis, car);
    let frame = Frame {
        body: &chassis.body,
        wheels: wheels_of(catalogue, chassis, car),
    };
    // An engine subframe's, or the chassis' own bay behind the rear axle.
    let rear = crate::items::rear_engine(catalogue, car).is_some()
        || chassis.bay.engine_at > chassis.wheelbase;
    underneath(b, &frame, chassis, exhaust, rear)
}

/// `chassis`' wheels where `car`'s subframes put them (the drive shafts reach out to them).
fn wheels_of(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Wheels {
    Wheels {
        track: crate::items::track(catalogue, car),
        ..chassis.wheels()
    }
}

/// Everything of `underside` but the tank and the exhaust line, into `b`; where that starts and the
/// engine it's of.
fn above(
    b: &mut Builder,
    catalogue: &Shared,
    chassis: &Chassis,
    car: &Item,
) -> Option<(Vec<Vec3>, Engine)> {
    let frame = Frame {
        body: &chassis.body,
        wheels: wheels_of(catalogue, chassis, car),
    };
    let exhaust = engine_bay(b, &frame, catalogue, chassis, car);
    pedal_box(b, catalogue, chassis, car);
    towers(b, catalogue, chassis, car);
    cabin(b, &frame, catalogue, chassis, car);
    exhaust
}

/// How the exhaust of `car` runs as it's drawn under `chassis`' body: from where it leaves the
/// engine from bend to bend, its lines where it has several, and its pipe's radius (m).
pub(crate) fn exhaust_line(
    catalogue: &Shared,
    chassis: &Chassis,
    car: &Item,
) -> Option<(Vec<Vec<Vec3>>, f32)> {
    exhaust_after(&mut Builder::default(), catalogue, chassis, car)
}

/// Where what `with` has and `without` hasn't is drawn under `chassis`' body (the exhaust line
/// aside: `exhaust_line`): its middle, and how far most of it reaches from there (m). None if
/// nothing of it is drawn.
pub(crate) fn drawn(
    catalogue: &Shared,
    chassis: &Chassis,
    with: &Item,
    without: &Item,
) -> Option<(Vec3, f32)> {
    let draw = |car: &Item| {
        let mut b = Builder::default();
        above(&mut b, catalogue, chassis, car);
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
        let lid = [top.y, top.y + THICK];
        match linkage {
            Linkage::Strut => {
                plate([inner, arms / 2.0 + 0.04], lid, along);
                let rail = chassis.body.floor + RAIL;
                plate([inner, inner + THICK], [rail, top.y], along);
                // (Its ends as deep as the tire lets them be.)
                let over = (2.0 * radius + 0.03).min(top.y - 0.05);
                for end in along {
                    plate([inner, top.x + IN], [over, top.y], [end, end + THICK]);
                }
            }
            _ => {
                // (No further than the well's wall.)
                let outer = top.x + 0.02;
                plate([inner, outer], lid, along);
                plate([outer - THICK, outer], [top.y - 0.2, top.y], along);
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

/// The engine (with its gearbox beside or behind it, and a rear-wheel drive's shafts and
/// differential), radiator, intercooler and battery. Returns where the exhaust leaves the
/// engine (the manifolds' collectors or the turbine) and the engine.
fn engine_bay(
    b: &mut Builder,
    frame: &Frame,
    catalogue: &Shared,
    chassis: &Chassis,
    car: &Item,
) -> Option<(Vec<Vec3>, Engine)> {
    let body = frame.body;
    let (bay, holder) = bay_of(catalogue, chassis, car);
    let rear = !std::ptr::eq(holder, car) || bay.engine_at > chassis.wheelbase;
    let block = holder.find(catalogue, Kind::LongBlock);
    let engine = block.and_then(|block| match block.def(catalogue).does {
        Does::Block { family, version } => Some(Engine::of(catalogue, car, family, version)),
        _ => None,
    });
    // The radiator behind the front bumper (bright with a bigger core than stock), an
    // intercooler low in front of it; a formula car's in its sidepods, and its battery
    // in the left one.
    let nose = body.bumpers[0] + 0.03;
    let width = 2.0 * 0.75 * body.half_width(nose);
    let pods = body.front_overhang + chassis.bay.engine_at - 0.45;
    if body.open_wheels {
        let bigger = (engine.as_ref()).is_some_and(|e| e.ratio(|h| h.cooling.radiator_area) > 1.0);
        let core = if bigger { ALLOY } else { CORE };
        let across = body.half_width(pods) - 0.1;
        for side in [-1.0, 1.0] {
            b.cuboid(
                frame.at(pods, body.floor + 0.2, side * across),
                Vec3::new(0.06, 0.28, 0.4),
                core,
            );
        }
        b.cuboid(
            frame.at(pods + 0.3, body.floor + 0.12, -across),
            Vec3::new(0.14, 0.15, 0.17),
            BLACK,
        );
    } else {
        let bigger = (engine.as_ref()).is_some_and(|e| e.ratio(|h| h.cooling.radiator_area) > 1.0);
        let core = if bigger { ALLOY } else { CORE };
        let y = body.floor + 0.3;
        b.cuboid(frame.at(nose, y, 0.0), Vec3::new(width, 0.34, 0.05), core);
        b.cylinder(
            frame.at(nose + 0.03, y, 0.1),
            frame.at(nose + 0.08, y, 0.1),
            0.13,
            10,
            BLACK,
        );
    }
    // A battery in the bay's front left corner, its terminals under the bonnet.
    if !body.open_wheels {
        let y = (body.floor + 0.42).min(body.deck_height(nose + 0.2) - 0.14);
        let battery = frame.at(nose + 0.2, y, -0.36 * body.width);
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
    let (block, engine) = block.zip(engine)?;
    let Does::Block {
        family: family_at,
        version,
    } = block.def(catalogue).does
    else {
        return None;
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
    // The exhaust manifold, and the turbos on its mounts; an intercooler that cools (a
    // turbo's or a supercharger's): low in front of the radiator, a formula car's in its
    // right sidepod ahead of the radiator, where the pipes go through it.
    let manifold = block.find(catalogue, Kind::Manifold);
    let cooled = (hardware.intercooler).is_some_and(|cooler| cooler.effectiveness > 0.0);
    let mut cooler = None;
    if cooled && body.open_wheels {
        let at = frame.at(pods - 0.12, body.floor + 0.2, body.half_width(pods) - 0.1);
        b.cuboid(at, Vec3::new(0.05, 0.24, 0.34), ALLOY);
        cooler = Some(at);
    } else if cooled {
        let y = body.floor + 0.12;
        b.cuboid(
            frame.at(nose - 0.08, y, 0.0),
            Vec3::new(width, 0.16, 0.06),
            ALLOY,
        );
    }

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
    let under_bonnet = body.deck_height(x) - 0.04;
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
    // The exhaust manifold as fitted (the family's own without one), and the turbos on its
    // mounts.
    let headers = Headers::of(catalogue, manifold, family, &engine);
    let mut turbos = Vec::new();
    // The intake's room, with its plenum, and which end of it the throttle is at (over a
    // transverse four's gearbox, else in front).
    let intake = measured.intake(hardware.intake.runner_length).solid;
    let intake_end = if transverse && !two_banks { -1.0 } else { 1.0 };
    let (collectors, mouth) = if two_banks {
        // Two heads with flat covers on the banks, the intake's plenum over the valley
        // between them with a runner down to each cylinder, the throttle at its front end.
        view::draw(b, &intake.placed(&placed), ALLOY);
        let plenum = placed.point(intake.middle());
        let per_bank = cylinders.div_ceil(2);
        let mut collectors = Vec::new();
        // The 10-into-1's: the far (left) bank's gathered behind the engine and crossing
        // over to the right bank's collector, where its one turbo sits.
        let crossover = headers.branches == 1;
        for bank in measured.banks().iter().rev() {
            let side = bank.axes.y_axis.z.signum();
            // A flat engine's exhausts are under its heads.
            let flat = bank.axes.z_axis.y < -0.9;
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
            }
            // The exhaust ports, rearmost first (the banks are offset by a rod's width
            // along the crank).
            let cylinder =
                |j: usize| ((j as f32 + 0.5) / per_bank as f32 - 0.5) * 0.86 + side * 0.02;
            let ports: Vec<Vec3> = (0..per_bank)
                .map(|j| on_bank(cylinder(j), deck + 0.2 * head_high, head_wide / 2.0))
                .collect();
            let beside = side * if flat { 0.6 } else { 1.0 } * measured.half_width();
            let low = if flat {
                -0.8 * measured.sizes.sump
            } else {
                -0.04
            };
            let turbo = (!crossover || side > 0.0)
                .then(|| headers.turbos.first().copied())
                .flatten();
            let collector = if headers.cast {
                // A log along the bank with a stub from each port; out of its rear end
                // down to the collector, or into the turbine on its flange, low and
                // outboard.
                let log = |port: Vec3| port + outward * 0.045;
                for &port in &ports {
                    b.bar(port, log(port), 0.05, IRON);
                }
                let (first, last) = (log(ports[0]), log(ports[ports.len() - 1]));
                let rear = first - axes[0] * 0.05;
                b.bar(rear, last + axes[0] * 0.03, 0.07, IRON);
                match turbo {
                    Some(radius) => {
                        let turbine = if flat {
                            // Beside the engine, not under it.
                            to(-0.3, -0.08, side * (measured.half_width() + 0.02 + radius))
                        } else {
                            rear + outward * (0.04 + radius) - Vec3::Y * 0.05
                        };
                        b.bar(rear, turbine, 0.07, IRON);
                        turbos.push((turbine, radius));
                        turbine
                    }
                    None => {
                        let collector = to(-0.38, low, beside);
                        b.bar(rear, collector, 0.065, IRON);
                        collector
                    }
                }
            } else {
                // Tubes: a primary from each port out and down to a collector behind the
                // bank, lower and further back the longer they are; the 10-into-1's
                // high, by the bulkhead.
                let collector = if crossover {
                    to(-0.42, 0.08, 1.05 * beside)
                } else if headers.long() {
                    to(-0.52, low - 0.02, 0.9 * beside)
                } else if headers.short() {
                    to(-0.3, low + 0.04, beside)
                } else {
                    to(-0.32, low, beside)
                };
                for &port in &ports {
                    let bend = port + outward * 0.09;
                    b.bar(port, bend, 0.035, HOT);
                    b.bar(bend, collector, 0.035, HOT);
                }
                if crossover && side < 0.0 {
                    // Over the bell housing to the other bank's collector.
                    let behind = to(-0.6, 0.24, -0.2);
                    let across = to(-0.6, 0.24, 0.2);
                    b.bar(collector, behind, 0.065, HOT);
                    b.bar(behind, across, 0.065, HOT);
                    b.bar(across, to(-0.42, 0.08, -1.05 * beside), 0.065, HOT);
                    continue;
                }
                if let Some(radius) = turbo {
                    let turbine = collector + Vec3::Y * 0.02 + outward * (radius * 0.5);
                    turbos.push((turbine, radius));
                    turbine
                } else {
                    collector
                }
            };
            for j in 0..per_bank {
                let u = cylinder(j);
                let inlet = on_bank(u, deck + 0.4 * head_high, -head_wide / 2.0);
                let entry = plenum + axes[0] * (0.8 * u * along) + axes[2] * (side * 0.08);
                b.bar(inlet, entry, 0.04, ALLOY);
            }
            collectors.push(collector);
        }
        let throat = plenum + axes[0] * (0.36 * along);
        let mouth = throat + axes[0] * 0.07;
        b.cylinder(throat, mouth, throttle, 8, ALLOY);
        (collectors, mouth)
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
        let throat = plenum + axes[0] * (intake_end * size.x / 2.0);
        let mouth = throat + axes[0] * (intake_end * 0.07);
        b.cylinder(throat, mouth, throttle, 8, ALLOY);
        // Beside the head on its exhaust side: up over the deck, and out from the head's face.
        let beside = |u: f32, up: f32, out: f32| to(u, up, head_wide / 2.0 + out);
        let ports: Vec<(f32, Vec3)> = (0..cylinders)
            .map(|k| {
                (
                    cylinder(k),
                    beside(cylinder(k), deck + 0.25 * head_high, 0.0),
                )
            })
            .collect();
        let turbo = headers.turbos.first().copied();
        let collector = if headers.paired && cylinders == 4 && turbo.is_none() {
            // A cast 4-2-1: the ports in pairs (the outer two, the inner two) into two
            // thick runners down to one collector, low, from a flange along the head.
            let flange = deck + 0.2 * head_high;
            b.bar(
                beside(-0.45, flange, 0.02),
                beside(0.45, flange, 0.02),
                0.04,
                IRON,
            );
            let collector = beside(0.0, -0.04, 0.06);
            for (pair, (a, c)) in [(0, 3), (1, 2)].into_iter().enumerate() {
                let merge = beside(0.12 * (pair as f32 * 2.0 - 1.0), deck - 0.08, 0.055);
                for k in [a, c] {
                    let (u, port) = ports[k];
                    let bend = beside(u * 0.7, deck, 0.055);
                    b.bar(port, bend, 0.05, IRON);
                    b.bar(bend, merge, 0.05, IRON);
                }
                b.bar(merge, collector, 0.06, IRON);
            }
            collector
        } else if headers.cast {
            // A log along the head with a stub from each port, its outlet in the middle:
            // down to the collector, or the turbine on its flange.
            let log = |u: f32| beside(u, deck, 0.05);
            for &(u, port) in &ports {
                b.bar(port, log(u), 0.05, IRON);
            }
            b.bar(log(-0.42), log(0.42), 0.075, IRON);
            match turbo {
                Some(radius) => {
                    let turbine = log(0.0) + axes[2] * (0.04 + radius) - Vec3::Y * 0.02;
                    b.bar(log(0.0), turbine, 0.07, IRON);
                    turbos.push((turbine, radius));
                    turbine
                }
                None => {
                    let collector = beside(0.0, 0.02, 0.06);
                    b.bar(log(0.0), collector, 0.065, IRON);
                    collector
                }
            }
        } else if headers.long() && cylinders == 4 {
            // 4-2-1: the primaries in pairs (the outer two, the inner two) into two
            // secondaries, low, then one.
            let collector = beside(0.0, -0.08, 0.12);
            for (pair, (a, c)) in [(0, 3), (1, 2)].into_iter().enumerate() {
                let merge = beside(0.14 * (pair as f32 * 2.0 - 1.0), 0.06, 0.11);
                for k in [a, c] {
                    let (u, port) = ports[k];
                    let bend = beside(u * 0.8, deck, 0.1);
                    b.bar(port, bend, 0.035, HOT);
                    b.bar(bend, merge, 0.035, HOT);
                }
                b.bar(merge, collector, 0.045, HOT);
            }
            collector
        } else {
            // Tubes into a collector behind the engine, lower the longer they are.
            let (out, drop) = if headers.short() {
                (0.08, 0.1)
            } else if headers.long() {
                (0.12, -0.08)
            } else {
                (0.1, 0.02)
            };
            let collector = beside(0.0, drop, out);
            for &(u, port) in &ports {
                let bend = beside(u * 0.6, deck, out);
                b.bar(port, bend, 0.035, HOT);
                b.bar(bend, collector, 0.035, HOT);
            }
            // Long tubes that aren't a four's 4-2-1 (a triple's 3-into-1): their merge, a
            // thicker stub on from where they meet.
            if headers.long() && turbo.is_none() {
                b.bar(collector, beside(0.0, drop, out + 0.06), 0.05, HOT);
            }
            match turbo {
                Some(radius) => {
                    let turbine = collector + Vec3::Y * 0.05;
                    turbos.push((turbine, radius));
                    turbine
                }
                None => collector,
            }
        };
        (vec![collector], mouth)
    };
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
    // A turbo at each turbine inlet: the turbine's snail, the compressor's beside it
    // (towards the intake's end) and its pipe to the throttle (through the intercooler,
    // which the pipes don't show).
    let mut intakes = vec![mouth + axes[0] * (0.05 * intake_end)];
    let mut exhaust = collectors.clone();
    if !turbos.is_empty() {
        exhaust.clear();
        intakes.clear();
        for &(turbine, radius) in &turbos {
            let width = radius * 1.05;
            b.cylinder(
                turbine - axes[0] * (width / 2.0),
                turbine + axes[0] * (width / 2.0),
                radius,
                12,
                IRON,
            );
            let compressor = turbine + axes[0] * (intake_end * (width + 0.02));
            b.cylinder(
                compressor - axes[0] * (radius * 0.5),
                compressor + axes[0] * (radius * 0.5),
                radius * 1.13,
                12,
                ALLOY,
            );
            b.bar(compressor + Vec3::Y * radius, mouth, 0.06, ALLOY);
            // The turbine's outlet, down into the exhaust; the compressor's inlet.
            exhaust.push(turbine - Vec3::Y * (radius + 0.01));
            intakes.push(compressor + axes[0] * (intake_end * (radius * 0.5 + 0.06)));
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
    // crank's pulley at the belt end, the air filter's pipe to its inlet.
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
        intakes = vec![base + axes[0] * (0.3 * along * intake_end) + Vec3::Y * 0.04];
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
    // A centrifugal supercharger at the belt end, low on the intake side: its snail, the
    // belt from the crank, and its pipe up to the throttle.
    if centrifugal {
        let snail = to(0.42, 0.1, -(head_wide / 2.0 + 0.13));
        b.cylinder(
            snail - axes[0] * 0.05,
            snail + axes[0] * 0.05,
            0.1,
            12,
            ALLOY,
        );
        b.cylinder(
            snail + axes[0] * 0.05,
            snail + axes[0] * 0.09,
            0.05,
            10,
            DARK,
        );
        b.bar(snail + axes[0] * 0.07, to(0.55, 0.0, 0.0), 0.02, BLACK);
        // (Through a formula car's intercooler in its sidepod and back.)
        match cooler {
            Some(cooler) => {
                b.bar(snail + Vec3::Y * 0.1, cooler, 0.05, ALLOY);
                b.bar(cooler, mouth, 0.05, ALLOY);
            }
            None => b.bar(snail + Vec3::Y * 0.1, mouth, 0.05, ALLOY),
        }
        intakes = vec![snail - axes[0] * 0.08];
    }
    // The air filter: the stock box (a panel filter in it, red if it flows more than
    // stock) over the gearbox with a pipe to the throttle or each turbo's compressor (ahead
    // of a longitudinal V, at the front of its intake), or, flowing much more, an open cone
    // on each pipe's end. At the rear the box sits lower and further in: the body's
    // hips beside the engine lid are lower than the lid.
    let filter = if two_banks && !transverse && !rear {
        let ahead = x - along / 2.0 - 0.22;
        frame.at(ahead, body.deck_height(ahead) - 0.16, 0.0)
    } else if rear {
        frame.at(x - 0.1, under_bonnet - 0.2, -0.27 * body.width)
    } else {
        frame.at(x - 0.1, under_bonnet - 0.09, -0.34 * body.width)
    };
    let flow = engine.ratio(|h| h.intake.filter_area);
    let cone = flow > OPEN_FILTER;
    for &from in &intakes {
        if cone {
            let end = from.lerp(filter, 0.7);
            b.bar(from, end, 0.06, BLACK);
            b.cylinder(
                end,
                end + (end - from).normalize_or_zero() * 0.16,
                0.07,
                10,
                RED,
            );
        } else {
            b.bar(from, filter, 0.06, BLACK);
        }
    }
    if !cone {
        b.cuboid(filter, Vec3::new(0.26, 0.12, 0.22), BLACK);
        if flow > 1.0 {
            b.cuboid(filter + Vec3::Y * 0.065, Vec3::new(0.2, 0.01, 0.16), RED);
        }
    }
    Some((exhaust, engine))
}

/// The seats fitted and a dashboard across the cabin's front.
fn cabin(b: &mut Builder, frame: &Frame, catalogue: &Catalogue, chassis: &Chassis, car: &Item) {
    let body = frame.body;
    let Some((start, _)) = body.cockpit() else {
        return;
    };
    let [eye, eye_height, left] = chassis.eye;
    let deck = body.deck_height(start + 0.2);
    let width = 2.0 * body.cabin_half_width(start + 0.3);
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
    let slots = &car.def(catalogue).slots;
    for (slot, item) in slots.iter().zip(&car.slots) {
        let Kind::Seat(seat) = slot.kind else {
            continue;
        };
        let front = seat == Seat::Front;
        if front {
            fronts += 1;
        }
        if item.is_none() {
            continue;
        }
        if front {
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
            let back = frame.at(x + 0.28, cushion + 0.28, 0.0);
            b.oriented_box(back, axes, Vec3::new(bench, 0.55, 0.1), CLOTH);
        }
    }
}

/// The fuel tank, as it's drawn and as anything else has to stay clear of it (in the body's design
/// frame): as big as its litres, under the floor on the left; a formula car's stands tall in the
/// middle of the tub's back, behind the seat.
pub(crate) fn tank_box(chassis: &Chassis) -> Solid {
    let body = &chassis.body;
    let litres = chassis.tank.litres / 1000.0;
    let depth = if body.open_wheels { 0.35 } else { 0.18 };
    let (length, width) = (
        0.8 * (litres / depth).sqrt(),
        1.25 * (litres / depth).sqrt(),
    );
    // Left of the middle: over the exhaust, and beside a prop shaft where the floor has room for one,
    // narrower and longer there.
    let (length, width, across, middle) = if body.open_wheels {
        (length, width, 0.0, depth / 2.0 + 0.02)
    } else if chassis.tunnel != Tunnel::Never {
        let [from, to] = [0.17, 0.55];
        (
            length * width / (to - from),
            to - from,
            -(from + to) / 2.0,
            0.04,
        )
    } else {
        (length, width, -0.4 * width + 0.05, 0.04)
    };
    let x = match body.cockpit().filter(|_| body.open_wheels) {
        // (In the tub's back, whose wall is there.)
        Some((_, back)) => back - length / 2.0,
        None => body.front_overhang + chassis.tank.at,
    };
    let at = Vec3::new(across, body.floor + middle, body.z(x, &chassis.wheels()));
    Solid::cuboid(at, Vec3::new(width, depth, length))
}

/// The fuel tank and the exhaust line under the floor, from where it leaves the engine
/// to the tailpipe under the rear bumper (`rear`: from an engine at the rear, straight
/// back under the bumper). Returns how that runs, and the pipe's radius.
fn underneath(
    b: &mut Builder,
    frame: &Frame,
    chassis: &Chassis,
    from: Option<(Vec<Vec3>, Engine)>,
    rear: bool,
) -> Option<(Vec<Vec<Vec3>>, f32)> {
    let body = frame.body;
    let floor = body.floor;
    let tank = body.front_overhang + chassis.tank.at;
    let tank_box = tank_box(chassis);
    view::draw(b, &tank_box, DARK);
    let [low, high] = tank_box.bounds();
    let length = high.z - low.z;

    let (starts, engine) = from.filter(|(starts, _)| !starts.is_empty())?;
    // (Each start's own way, the first's on to the end.)
    let gathered = |starts: &[Vec3], on: &[Vec3]| -> Vec<Vec<Vec3>> {
        let mut lines: Vec<Vec<Vec3>> = starts.iter().map(|&start| vec![start, on[0]]).collect();
        lines[0].extend_from_slice(&on[1..]);
        lines
    };
    // The pipe, catalyst and silencer as much wider than stock as they flow more; none
    // where the engine has none.
    let exhaust = &engine.hardware.exhaust;
    let radius = 0.024 * engine.wider(|h| Some(h.exhaust.pipe_area));
    let cat = (exhaust.cat_area).map(|_| 0.12 * engine.wider(|h| h.exhaust.cat_area));
    let silencer = (exhaust.silencer_area).map(|_| engine.wider(|h| h.exhaust.silencer_area));
    let low = floor - HANG;
    let pipe = |b: &mut Builder, a: Vec3, c: Vec3| b.bar(a, c, 2.0 * radius, HOT);
    if body.open_wheels {
        // A formula car's: over the floor beside the gearbox, catalyst and silencer in
        // line, out over the gearbox's end under the rear wing.
        let tail = body.length;
        let y = floor + 0.16;
        let start = body.x(starts[0].z, &frame.wheels);
        let gather = frame.at(start + 0.3, y, 0.2);
        for &from in &starts {
            pipe(b, from, gather);
        }
        let cat_out = frame.at(start + 0.65, y, 0.2);
        match cat {
            Some(size) => {
                let middle = (gather + cat_out) / 2.0;
                b.cuboid(middle, Vec3::new(size, size, cat_out.z - gather.z), METAL);
            }
            None => pipe(b, gather, cat_out),
        }
        let tip = frame.at(tail - 0.05, floor + 0.3, 0.1);
        let can_end = frame.at(tail - 0.3, floor + 0.26, 0.15);
        match silencer {
            Some(wider) => {
                let can_in = frame.at(start + 0.9, y + 0.04, 0.18);
                pipe(b, cat_out, can_in);
                b.cylinder(can_in, can_end, 0.05 * wider, 10, METAL);
            }
            None => pipe(b, cat_out, can_end),
        }
        b.cylinder(can_end, tip, 1.3 * radius, 8, DARK);
        return Some((gathered(&starts, &[gather, cat_out, can_end, tip]), radius));
    }
    let catalyst = |b: &mut Builder, from: Vec3, to: Vec3| match cat {
        None => pipe(b, from, to),
        Some(size) => {
            let length = (to - from).length();
            let axes = [Vec3::X, Vec3::Y, Vec3::Z];
            let turned = Quat::from_rotation_arc(Vec3::Z, (to - from).normalize_or(Vec3::Z));
            let axes = axes.map(|axis| turned * axis);
            let box_size = Vec3::new(size + 0.04, size, length);
            b.oriented_box((from + to) / 2.0, axes, box_size, METAL);
        }
    };
    if body.side_pipes {
        // Out at the sides: from each bank's collector down and back past the catalyst,
        // out under the sill, and along it in a pipe outside the body (the silencer's
        // in it) that ends just ahead of the rear wheel.
        let wheels = &frame.wheels;
        let arch = body.front_overhang + wheels.wheelbase - wheels.radius[1] - 0.07;
        let (first, last) = (arch - 1.0, arch - 0.06);
        let sides: Vec<(Vec3, f32)> = match starts.as_slice() {
            [one] => vec![(*one, -1.0), (*one, 1.0)],
            all => (all.iter()).map(|p| (*p, p.x.signum())).collect(),
        };
        let mut lines = Vec::new();
        for (start, side) in sides {
            let x = body.x(start.z, wheels);
            let cat_in = frame.at(x + 0.25, low + 0.02, side * 0.34);
            let cat_out = frame.at(x + 0.75, low + 0.02, side * 0.38);
            pipe(b, start, cat_in);
            catalyst(b, cat_in, cat_out);
            let out = body.half_width(first) + 0.04;
            let under = frame.at(first - 0.12, floor + 0.04, side * (out - 0.18));
            pipe(b, cat_out, under);
            let y = floor + 0.09;
            let (front, back) = (
                frame.at(first, y, side * out),
                frame.at(last, y, side * out),
            );
            pipe(b, under, front);
            match silencer {
                Some(wider) => {
                    let fat = 0.052 * wider;
                    b.cylinder(front, back, fat, 10, METAL);
                    b.cylinder(back, back + Vec3::Z * 0.03, 0.7 * fat, 8, DARK);
                }
                None => b.cylinder(front, back, 1.4 * radius, 8, METAL),
            }
            lines.push(vec![start, cat_in, cat_out, under, front, back]);
        }
        return Some((lines, radius));
    }
    let side = (high.x + radius + 0.04).max(0.12);
    let from = starts[0];
    let start = body.x(from.z, &frame.wheels);
    let tail = body.length;
    let can_at = if rear {
        (start + 0.45).min(tail - 0.35)
    } else {
        tail - 0.62
    };
    let down = frame.at(start + if rear { 0.1 } else { 0.35 }, low, 0.06);
    let cat_ends = if rear {
        [
            down.z + 0.03,
            frame.at(can_at - 0.04, low, 0.0).z.max(down.z + 0.1),
        ]
    } else {
        [down.z + 0.05, down.z + 0.5]
    };
    for &from in &starts {
        pipe(b, from, down);
    }
    let cat_in = down + Vec3::Z * 0.05;
    let cat_out = Vec3::new(0.06, low, cat_ends[1]);
    match cat {
        None => pipe(b, down, cat_out),
        Some(size) => {
            pipe(b, down, cat_in);
            b.cuboid(
                (cat_in + cat_out) / 2.0,
                Vec3::new(size + 0.04, size, cat_out.z - cat_in.z),
                METAL,
            );
        }
    }
    let can_in = frame.at(can_at, floor + 0.04, side.max(0.3));
    let mut on = vec![down, cat_in, cat_out];
    if rear {
        pipe(b, cat_out, can_in);
    } else {
        let past_tank = frame.at(tank - length, low, side);
        pipe(b, cat_out, past_tank);
        let along_tank = frame.at(tank + length / 2.0 + 0.1, low, side);
        pipe(b, past_tank, along_tank);
        pipe(b, along_tank, can_in);
        on.extend([past_tank, along_tank]);
    }
    let tip_y = floor + UNDER_TIP;
    let can_out = frame.at(tail - 0.1, tip_y, can_in.x);
    on.extend([can_in, can_out, frame.at(tail + 0.03, tip_y, can_in.x)]);
    match silencer {
        Some(wider) => {
            let (tall, wide) = (0.14 * wider, 0.26 * wider);
            let middle = (can_in + can_out) / 2.0;
            b.cuboid(
                middle.with_y(floor + 0.05),
                Vec3::new(wide, tall, can_out.z - can_in.z),
                METAL,
            );
            let tip = 0.03 * wider;
            b.cylinder(
                can_out,
                frame.at(tail + 0.03, tip_y, can_in.x),
                tip,
                8,
                METAL,
            );
        }
        None => {
            pipe(b, can_in, can_out);
            b.cylinder(
                can_out,
                frame.at(tail + 0.03, tip_y, can_in.x),
                radius,
                8,
                METAL,
            );
        }
    }
    Some((gathered(&starts, &on), radius))
}

/// How far above the floor the tailpipe leaves under the rear bumper.
const UNDER_TIP: f32 = 0.06;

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
            &["air-filter.sport-panel"],
            &["air-filter.open-cone"],
            &["porting.ported"],
            &["exhaust-pipe.big-bore"],
            &["catalyst.high-flow"],
            &["silencer.sport"],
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
                // Every manifold looks different, and the empty mounts less than full.
                let count = triangles(&mesh);
                assert!(!seen.contains(&count), "{}: {count}", made.id);
                seen.push(count);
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
