//! Whether a car's parts fit it: where each is (`placed`), by what it connects to from the shell
//! on, and which of them hit each other or the shell's walls (`check`). The server works it out
//! as a car changes and tells a shop (`net::stash`); the catalogue viewer uses the same.
//!
//! No part of `Item::fine` nor of what resolves a car: a car that doesn't fit (after a change of
//! the catalogue) loads and drives, and a shop refuses only what's new (`Hit::worse_than_in`).

use std::sync::Arc;

use bevy::prelude::*;

use super::exhaust;
use super::intake;
use super::suspension::{Fitted, bar_end, plated, room, top_mount};
use super::{
    Collision, Geometry, Pieces, Point, Pose, Shape, Solid, apart, length, shafts, suspension,
};
use crate::car::CarSetup;
use crate::catalogue::{Catalogue, Shared};
use crate::items::{Does, Item, Kind};
use crate::physics::drivetrain::PROP_SHAFT;
use crate::physics::exhaust::{End, Gap, Inside, Stage};
use crate::physics::suspension::{AxleSetup, CornerPose, TRAVEL_LIMIT};

/// How much deeper than before a part that didn't fit may be in the other for it to be the same
/// misfit (m): what the float's rounding makes.
const SAME: f32 = 0.001;
/// Parts this far into each other only touch (m).
const TOUCH: f32 = 0.0005;

/// A corner's damper or spring, an axle's anti-roll bar or a top mount where it is on a standing car,
/// in the body's design frame (`geometry::suspension`): it goes between the arms and the body, so it
/// isn't placed by a point.
pub struct Riding<'a> {
    pub item: &'a Item,
    /// Where on the car it is (`items::CORNERS`; none: a bar).
    pub corner: Option<usize>,
    pub shapes: Vec<Shape>,
}

/// A corner of a car: what it rides on there, and its linkage to stand it at any travel.
struct Corner<'a> {
    parts: crate::items::CornerParts<'a>,
    fitted: Fitted,
    axle: &'a AxleSetup,
    side: f32,
    z: f32,
    /// How far the wheel's middle is out of its hub's bearing (m).
    out: f32,
    /// From the poses' frame (about the centre of mass) to the body's.
    body: Vec3,
}

impl Corner<'_> {
    /// Its upright and arms with the wheel `up` (m) from the design height.
    fn pose(&self, up: f32) -> CornerPose {
        let made = &self.axle.geometry;
        made.pose(made.angle_at(up), 0.0, self.side, self.z)
    }

    fn stand(&self, pose: &CornerPose) -> suspension::Stand {
        let linkage = self.axle.geometry.linkage;
        suspension::stand(linkage, pose, self.side, self.out, &self.fitted)
    }

    /// The middle of its drive shaft's outer joint, and that joint's way out, in the body's frame.
    fn joint(&self, pose: &CornerPose) -> (Vec3, Vec3) {
        let at = shafts::outer_joint(pose, self.side, self.out) + self.body;
        (at, pose.upright * Vec3::X * self.side)
    }
}

/// `car`'s corners (`items::CORNERS`), as `setup` (its own) has them.
fn corners<'a>(catalogue: &'a Catalogue, car: &'a Item, setup: &'a CarSetup) -> [Corner<'a>; 4] {
    let parts = crate::items::corner_parts(catalogue, car);
    let further = crate::items::wheels_out(catalogue, car);
    let offset = setup.build.chassis().offset;
    std::array::from_fn(|n| {
        let axle = setup.axle(n < 2);
        let corner = parts[n];
        let plates = setup.build.plates.is_some();
        Corner {
            parts: corner,
            fitted: Fitted {
                spring: corner.spring_of(catalogue),
                damper: corner.damper_of(catalogue).map(|(damper, _)| damper),
                perch: (corner.damper)
                    .and_then(|damper| damper.knob(catalogue, crate::items::PERCH))
                    .unwrap_or(0.0),
                plated: match n < 2 {
                    true => plated(&setup.build, axle.geometry.linkage, plates),
                    false => 0.0,
                },
            },
            axle,
            side: if n % 2 == 0 { -1.0 } else { 1.0 },
            z: if n < 2 { setup.front_z } else { setup.rear_z },
            out: offset[n / 2] + further[n / 2],
            body: -setup.body_offset,
        }
    })
}

/// What `car` rides on, standing as `setup` (its own) has it.
pub fn riding<'a>(catalogue: &'a Catalogue, car: &'a Item, setup: &CarSetup) -> Vec<Riding<'a>> {
    let corners = corners(catalogue, car, setup);
    ridden(catalogue, car, setup, &corners)
}

fn ridden<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
    setup: &CarSetup,
    corners: &[Corner],
) -> Vec<Riding<'a>> {
    let mounts = car.fitted(catalogue, Kind::TopMounts).next();
    let mut out = Vec::new();
    let mut poses = Vec::new();
    // (The items for as long as the car's.)
    let parts = crate::items::corner_parts(catalogue, car);
    for (n, corner) in corners.iter().enumerate() {
        let pose = corner.pose(corner.axle.stands);
        poses.push(pose);
        let at = corner.stand(&pose);
        let mut add = |item: Option<&'a Item>, shapes: Vec<Shape>| {
            let Some(item) = item else { return };
            out.push(Riding {
                item,
                corner: Some(n),
                shapes,
            });
        };
        let [damper, spring] = room(corner.axle.geometry.linkage, &at, &corner.fitted);
        add(parts[n].damper, damper);
        add(parts[n].spring, spring);
        if n < 2 {
            let solid = top_mount(&at);
            add(
                mounts,
                vec![Shape {
                    name: "top mount".into(),
                    solid,
                    margin: 0.0,
                }],
            );
        }
    }
    for axle in 0..2 {
        let Some((item, bar)) = crate::items::bar_of(catalogue, car, axle)
            .and_then(|item| Some((item, item.roll_bar(catalogue)?)))
        else {
            continue;
        };
        let z = [setup.front_z, setup.rear_z][axle];
        let middle = Vec3::new(0.0, setup.body_offset.y, z);
        let linkage = setup.axle(axle == 0).geometry.linkage;
        let [left, right] = [(0, -1.0), (1, 1.0)]
            .map(|(n, side)| bar_end(&bar.run, linkage, &poses[2 * axle + n], middle, side));
        out.push(Riding {
            item,
            corner: None,
            shapes: vec![Shape {
                name: ["front anti-roll bar", "rear anti-roll bar"][axle].into(),
                solid: Solid::Tube {
                    path: vec![left[1], left[0], right[0], right[1]],
                    radius: f32::from(bar.diameter) / 2000.0,
                },
                margin: 0.0,
            }],
        });
    }
    // (The poses are about the centre of mass.)
    let body = Pose::shifted(-setup.body_offset);
    for part in &mut out {
        for shape in &mut part.shapes {
            shape.solid = shape.solid.placed(&body);
        }
    }
    out
}

/// A shaft of a car's, and how it runs: a drive shaft of a corner, or the prop shaft.
struct Shaft<'a> {
    item: &'a Item,
    corner: Option<usize>,
    /// Between its joints' middles as the car stands, and as its wheel (its live axle) goes down to
    /// the stop and up over a hard bump: how long it is (m).
    long: [f32; 3],
    solids: Vec<Solid>,
}

/// The shafts of `car`, standing as `setup` has it, those that go into what turns them.
fn driving<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
    setup: &CarSetup,
    corners: &[Corner],
    drive: &shafts::Drive,
) -> Vec<Shaft<'a>> {
    let fitted = crate::items::shafts(catalogue, car);
    let misfits = crate::items::shaft_misfits(catalogue, car);
    let shaft = |n: usize| {
        let item = fitted[n].filter(|_| misfits[n].is_none())?;
        Some((item, &item.def(catalogue).does))
    };
    let mut out = Vec::new();
    for (n, corner) in corners.iter().enumerate() {
        let axle = n / 2;
        let Some((item, Does::DriveShafts(made))) = shaft(axle) else {
            continue;
        };
        let Some(sides) = drive.sides[axle] else {
            continue;
        };
        let live = shafts::in_the_axle(corner.axle.geometry.linkage);
        let runs = travels(setup, corner).map(|up| {
            let (outer, way) = corner.joint(&corner.pose(up));
            // (In a live axle's tubes: its middle goes with it, level enough.)
            let end = sides[n % 2];
            let end = if live { end.with_y(outer.y) } else { end };
            ([shafts::inner_joint(end, corner.side), outer], way)
        });
        out.push(Shaft {
            item,
            corner: Some(n),
            long: runs.map(|([inner, outer], _)| inner.distance(outer)),
            solids: match live {
                true => Vec::new(),
                false => shafts::drive_shaft(made, runs[0].0, runs[0].1),
            },
        });
    }
    if let Some((item, Does::PropShaft(made))) = shaft(PROP_SHAFT)
        && let Some([from, to]) = drive.prop
    {
        let rear = &corners[2];
        let live = shafts::in_the_axle(rear.axle.geometry.linkage) && to.z > 0.0;
        let runs = travels(setup, rear).map(|up| {
            let up = if live { up } else { 0.0 };
            shafts::prop_joints([from, to + Vec3::Y * up])
        });
        out.push(Shaft {
            item,
            corner: None,
            long: runs.map(|[from, to]| from.distance(to)),
            solids: shafts::prop_shaft(made, runs[0]),
        });
    }
    out
}

/// Where the wheel at `corner` is as the car stands, hanging on its droop stop, and over a hard bump
/// (m from the design height).
fn travels(setup: &CarSetup, corner: &Corner) -> [f32; 3] {
    let bumped = (corner.axle).bumped(setup.corner_mass(corner.z < 0.0));
    [corner.axle.stands, -TRAVEL_LIMIT, bumped]
}

/// Every part's geometry, by its place in the catalogue's `defs`, and those of the sizes of the
/// parts that have one for each (a rim, a tire), by their places; worked out once as the
/// catalogue is made. A part without any isn't checked.
#[derive(Clone, Debug, Default)]
pub struct Geometries(
    pub Vec<Option<Arc<Geometry>>>,
    pub std::collections::BTreeMap<(usize, usize), Arc<Geometry>>,
);

impl Geometries {
    /// The part `def`'s, whatever its size: the first one's, where each has its own.
    pub fn of(&self, def: usize) -> Option<&Arc<Geometry>> {
        self.0.get(def)?.as_ref().or(self.1.get(&(def, 0)))
    }

    /// Of the part `def` in its size `variant`.
    pub fn in_size(&self, def: usize, variant: usize) -> Option<&Arc<Geometry>> {
        self.1.get(&(def, variant)).or(self.0.get(def)?.as_ref())
    }
}

/// A part of a car where it is, in the body's design frame.
#[derive(Clone, Debug)]
pub struct Placed<'a> {
    pub item: &'a Item,
    /// The slots to it from the car.
    pub path: Vec<u8>,
    pub pose: Pose,
    pub geometry: Arc<Geometry>,
    /// The part it's joined to (its place in the list): the one with its slot, or whose point holds
    /// it. None on the shell, but where the shell has a point for it.
    joined: Option<usize>,
    /// The corner of the car it's at (`items::CORNERS`), if it's at one: a knuckle and what's on
    /// it.
    pub corner: Option<usize>,
}

impl Placed<'_> {
    /// Whether it's in the `n`th of the car's slots of its kind (a pair's left one is 0).
    pub fn is_nth_alike(&self, catalogue: &Catalogue, car: &Item, n: usize) -> bool {
        let [slot] = self.path[..] else { return false };
        let slots = &car.def(catalogue).slots;
        let kind = self.item.def(catalogue).kind;
        let before = slots[..usize::from(slot)].iter();
        before.filter(|slot| slot.kind == kind).count() == n
    }
    /// Its shapes where they are, each called as people say it: by its side of the car where the
    /// part has several alike (the left cylinder head).
    pub fn shapes(&self) -> Vec<(String, Solid)> {
        let solids: Vec<Solid> = (self.geometry.shapes.iter())
            .map(|shape| shape.solid.placed(&self.pose))
            .collect();
        (self.geometry.shapes.iter().zip(&solids))
            .map(|(shape, solid)| {
                let size = |solid: &Solid| {
                    let [low, high] = solid.bounds();
                    high - low
                };
                let alike: Vec<Vec3> = (self.geometry.shapes.iter().zip(&solids))
                    .filter(|(other, _)| other.name == shape.name)
                    .filter(|(_, other)| size(other).abs_diff_eq(size(solid), 0.005))
                    .map(|(_, solid)| solid.middle())
                    .collect();
                let name = match solid {
                    // (A wall's pieces are one wall.)
                    Solid::Wall { .. } => shape.name.clone(),
                    _ => sided(&shape.name, solid.middle(), &alike),
                };
                (name, solid.clone())
            })
            .collect()
    }
}

/// `name` with which of the ones alike it is, in the middles `alike`: the left and the right one,
/// or the front and the rear one, where they're a pair.
fn sided(name: &str, at: Vec3, alike: &[Vec3]) -> String {
    let [a, b] = alike else {
        return name.into();
    };
    let apart = (*a - *b).abs();
    let middle = (*a + *b) / 2.0;
    if apart.max_element() < 0.1 || apart.y >= apart.x.max(apart.z) {
        return name.into();
    }
    let side = match (apart.x > apart.z, at.x < middle.x, at.z < middle.z) {
        (true, true, _) => "left",
        (true, false, _) => "right",
        (false, _, true) => "front",
        (false, _, false) => "rear",
    };
    format!("{side} {name}")
}

/// `car`'s parts with a geometry, where they are, the shell first. What nothing on the car holds
/// (a gearbox that doesn't bolt to the engine) isn't anywhere.
pub fn placed<'a>(catalogue: &'a Shared, car: &'a Item) -> Vec<Placed<'a>> {
    let setup = crate::car::CarSetup::looked_at(catalogue, car, &[]);
    placed_as(catalogue, car, setup.as_ref())
}

/// `placed`, of a car that stands as `setup` (its own; none: it isn't a whole car) has it.
fn placed_as<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
    setup: Option<&crate::car::CarSetup>,
) -> Vec<Placed<'a>> {
    let mut out = Vec::new();
    // Those held by a point that isn't there (yet), and those they'd be put on.
    let mut waiting = vec![Hung {
        item: car,
        path: Vec::new(),
        pose: Pose::HERE,
        joined: None,
        nth: 0,
    }];
    let stands = setup.map(|setup| [true, false].map(|front| setup.axle(front).stands));
    let heights = hub_heights(catalogue, car, stands);
    loop {
        let before = out.len();
        for hung in std::mem::take(&mut waiting) {
            put(catalogue, (car, &heights), hung, &mut out, &mut waiting);
        }
        if waiting.is_empty() || out.len() == before {
            return out;
        }
    }
}

/// How high the hubs of `car` (a car's tree) are in its body's frame (m): it stands on its tires,
/// as far under its design height as its springs have it (`stands`, front and rear). None at a corner
/// without a tire.
fn hub_heights(catalogue: &Catalogue, car: &Item, stands: Option<[f32; 2]>) -> [Option<f32>; 4] {
    if car.def(catalogue).kind != Kind::Chassis {
        return [None; 4];
    }
    let corners = crate::items::corner_parts(catalogue, car);
    std::array::from_fn(|n| {
        let (_, tire) = corners[n].rim_and_tire(catalogue);
        Some(tire?.radius() + stands.map_or(0.0, |stands| stands[n / 2]))
    })
}

/// A part to be placed: with its path, at its slot's place, joined to the one with the slot, the
/// `nth` of its holder's slots with the same mount.
struct Hung<'a> {
    item: &'a Item,
    path: Vec<u8>,
    pose: Pose,
    joined: Option<usize>,
    nth: usize,
}

/// `hung` where it is, or where it's held, with all that's on it: into `out`, or into `waiting`
/// what's held by a point none of `out` has. `heights`: how high `car`'s hubs are.
fn put<'a>(
    catalogue: &'a Catalogue,
    (car, heights): (&'a Item, &[Option<f32>; 4]),
    hung: Hung<'a>,
    out: &mut Vec<Placed<'a>>,
    waiting: &mut Vec<Hung<'a>>,
) {
    let Hung {
        item,
        ref path,
        mut pose,
        mut joined,
        nth,
    } = hung;
    let path = path.clone();
    // (What the car rides on isn't placed by a point: `riding`; nor are the shafts: `driving`.)
    let rides = matches!(
        item.def(catalogue).kind,
        Kind::Spring
            | Kind::Damper
            | Kind::AntiRollBar
            | Kind::TopMounts
            | Kind::DriveShafts
            | Kind::PropShaft
    );
    // (What's made of tube takes the room its own shape does; a header is with the engine's:
    // `exhaust::collectors`.)
    let made = (item.shape.as_ref()).filter(|_| item.def(catalogue).kind != Kind::Manifold);
    let geometry = match made {
        Some(shape) => {
            let kind = item.def(catalogue).kind;
            Some(Arc::new(exhaust::geometry(&shape.part, kind)))
        }
        None => (catalogue.geometry.in_size(item.def, item.variant))
            .filter(|_| !rides)
            .cloned(),
    };
    let geometry = geometry.as_ref();
    let corner = crate::items::corner_of(catalogue, car, &path);
    if let Some(held) = geometry.and_then(|geometry| geometry.held.as_ref()) {
        // Those nearest it in the tree first (a tire's own wheel's rim), and of several of one
        // part (an axle's ends) the one its slot is.
        let near = |other: &Placed| {
            let same = other.path.iter().zip(&path).take_while(|(a, b)| a == b);
            same.count()
        };
        let mut met: Vec<(usize, usize, Pose)> = Vec::new();
        for (at, other) in out.iter().enumerate() {
            let points = held.interface.as_deref().into_iter().flat_map(|interface| {
                (other.geometry.points.iter())
                    .filter(move |point| point.interface.as_deref() == Some(interface))
            });
            met.extend(points.map(|point| (near(other), at, other.pose.then(&point.pose))));
        }
        let nearest = met.iter().map(|(near, ..)| *near).max();
        met.retain(|(near, ..)| Some(*near) == nearest);
        let Some((_, on, at)) = met.get(nth).or(met.last()) else {
            waiting.push(hung);
            return;
        };
        pose = at.then(&held.pose.back());
        joined = Some(*on);
    }
    if let (Kind::Knuckle, Some(height)) = (
        item.def(catalogue).kind,
        corner.and_then(|corner| heights.get(corner).copied().flatten()),
    ) {
        pose.at.y = height;
    }
    // (A part without a geometry only passes on where it is.)
    let own = geometry.map(|geometry| {
        out.push(Placed {
            item,
            path: path.clone(),
            pose,
            geometry: Arc::clone(geometry),
            joined,
            corner: corner.filter(|_| at_a_corner(catalogue, item)),
        });
        out.len() - 1
    });
    let slots = &item.def(catalogue).slots;
    for (n, (slot, child)) in slots.iter().zip(&item.slots).enumerate() {
        let Some(child) = child else { continue };
        let point = (slot.mount.as_deref())
            .zip(geometry)
            .and_then(|(mount, geometry)| offered(geometry, mount));
        let at = point.map_or(pose, |point| pose.then(&point.pose));
        let shell = item.def(catalogue).kind == Kind::Chassis;
        let on = own.filter(|_| point.is_some() || !shell);
        let alike =
            |other: &&crate::items::SlotDef| other.kind == slot.kind && other.mount == slot.mount;
        let hung = Hung {
            item: child,
            path: [path.as_slice(), &[n as u8]].concat(),
            pose: at,
            joined: on,
            nth: slots[..n].iter().filter(alike).count(),
        };
        put(catalogue, (car, heights), hung, out, waiting);
    }
}

/// The point of `geometry` that offers `interface`.
fn offered<'a>(geometry: &'a Geometry, interface: &str) -> Option<&'a Point> {
    (geometry.points.iter()).find(|point| point.interface.as_deref() == Some(interface))
}

/// Two shapes of a car in each other's way.
#[derive(Clone, Debug)]
pub struct Hit {
    /// What they're called, with their parts' definitions (which tell a part swapped for another
    /// from the one before).
    what: [(usize, String); 2],
    /// How far they are into each other (m), and how much more room there should be.
    depth: f32,
    short: f32,
    how: How,
    solids: [Solid; 2],
}

/// How two parts are in each other's way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// One's in the other, or too near it.
    Into,
    /// A tire's in something with the steering at full lock.
    Turned,
    /// A tire stands out of a wing.
    OutOf,
    /// A tire's in the top of its well over a hard bump.
    Bumped,
    /// A shaft that's too short, or a mount that's too far away.
    Short,
    /// A shaft too long to go in.
    Long,
    /// A tailpipe's tip beside the opening it goes out through.
    Beside,
}

impl Hit {
    /// "The compressor housing hits the left strut tower by 2 cm".
    pub fn says(&self) -> String {
        let [(_, what), (_, other)] = &self.what;
        if self.depth > 0.0 {
            let deep = length(self.depth);
            match self.how {
                How::Into => format!("The {what} hits the {other} by {deep}"),
                How::Turned => format!("The {what} hits the {other} by {deep} at full lock"),
                How::OutOf => format!("The {what} stands {deep} out of the {other}"),
                How::Bumped => format!("The {what} hits the {other} by {deep} over a hard bump"),
                How::Short => format!("The {what} doesn't reach the {other}: it's {deep} short"),
                How::Beside => format!("The {what} is {deep} beside the {other}"),
                How::Long => format!("The {what} is {deep} too long to go onto the {other}"),
            }
        } else {
            let (is, should) = (length(-self.depth), length(self.short - self.depth));
            format!("The {what} is too near the {other}: {is}, and it needs {should}")
        }
    }

    /// A tire (`what`) `short` (m) too far into or out of `other`, as `wheels::check` found it.
    pub(super) fn of_a_wheel(
        what: (usize, String),
        other: (usize, String),
        short: f32,
        how: How,
        solids: [Solid; 2],
    ) -> Self {
        Self {
            what: [what, other],
            depth: short,
            short,
            how,
            solids,
        }
    }

    /// Whether it wasn't there before, among `before`, or is deeper now.
    fn worse_than_in(&self, before: &[Hit]) -> bool {
        let was = before.iter().find(|hit| hit.what == self.what);
        was.is_none_or(|was| self.short > was.short + SAME)
    }

    /// The two solids, of a wall only what's by the other.
    fn solids_near(&self) -> Vec<Solid> {
        const ROUND: f32 = 0.05;
        let [a, b] = &self.solids;
        let cut = |solid: &Solid, other: &Solid| match solid {
            Solid::Wall { pose, size } => {
                // (In the wall's frame: high along y, wide along z.)
                let [low, high] = other.placed(&pose.back()).bounds();
                let part = |low: f32, high: f32, size: f32| {
                    let half = size / 2.0;
                    let from = (low - ROUND).clamp(-half, half);
                    (from, (high + ROUND).clamp(from, half))
                };
                let (bottom, top) = part(low.y, high.y, size[1]);
                let (left, right) = part(low.z, high.z, size[0]);
                let middle = Vec3::new(0.0, (bottom + top) / 2.0, (left + right) / 2.0);
                Solid::Wall {
                    pose: pose.then(&Pose::shifted(middle)),
                    size: [right - left, top - bottom],
                }
            }
            _ => solid.clone(),
        };
        vec![cut(a, b), cut(b, a)]
    }

    pub fn collision(&self) -> Collision {
        Collision {
            says: self.says(),
            solids: self.solids_near(),
        }
    }
}

/// What hits what in `car`, the worst first; two parts that are joined don't, and neither do a
/// part's own shapes. Of shapes with the same names only the worst counts.
pub fn check(catalogue: &Shared, car: &Item) -> Vec<Hit> {
    struct Part {
        def: usize,
        joined: Option<usize>,
        shell: bool,
        /// The corner it's at: what's there is in the wheel well, which is taken for everything
        /// else (its own room is `wheels::check`'s).
        corner: Option<usize>,
        /// The engine it's bolted to: what is moves with it, and needs no room to do so.
        engine: Option<usize>,
        /// Each with what it's called, its margin and its pieces.
        shapes: Vec<(String, Solid, f32, Pieces)>,
        kind: Kind,
    }
    let setup = crate::car::CarSetup::looked_at(catalogue, car, &[]);
    let setup = setup.as_ref();
    let all = placed_as(catalogue, car, setup);
    let standing_on = setup.map(|setup| corners(catalogue, car, setup));
    let drive = setup.map(|setup| shafts::drive(catalogue, setup.build.chassis(), car));
    let turning = match (setup, &standing_on, &drive) {
        (Some(setup), Some(corners), Some(drive)) => driving(catalogue, car, setup, corners, drive),
        _ => Vec::new(),
    };
    let engine = |n: usize| {
        let mut at = Some(n);
        while let Some(n) = at {
            if all[n].item.def(catalogue).kind == Kind::LongBlock {
                break;
            }
            at = all[n].joined;
        }
        at
    };
    let shape = |name: String, solid: Solid, margin: f32, corner: Option<usize>| {
        let name = match corner {
            Some(corner) => format!("{} {name}", crate::items::CORNERS[corner]),
            None => name,
        };
        let pieces = Pieces::of(&solid);
        (name, solid, margin, pieces)
    };
    let rides = match (setup, &standing_on) {
        (Some(setup), Some(corners)) => ridden(catalogue, car, setup, corners),
        _ => Vec::new(),
    };
    // (A shaft goes with the engine it's turned by, as it rocks.)
    let block = (all.iter()).position(|part| part.item.def(catalogue).kind == Kind::LongBlock);
    let turned = turning.iter().map(|shaft| Part {
        engine: block,
        def: shaft.item.def,
        joined: None,
        corner: shaft.corner,
        shell: false,
        kind: shaft.item.def(catalogue).kind,
        shapes: (shaft.solids.iter())
            .map(|solid| shape(shaft_name(shaft).into(), solid.clone(), 0.0, shaft.corner))
            .collect(),
    });
    let standing = rides.iter().map(|part| Part {
        engine: None,
        def: part.item.def,
        joined: None,
        corner: part.corner,
        shell: false,
        kind: part.item.def(catalogue).kind,
        shapes: (part.shapes.iter())
            .map(|made| {
                shape(
                    made.name.clone(),
                    made.solid.clone(),
                    made.margin,
                    part.corner,
                )
            })
            .collect(),
    });
    // (They're on the engine, wherever they are by it.)
    let hardware = setup.map(|setup| (setup, setup.engine.parts.hardware()));
    let gathered = hardware.map_or(Vec::new(), |(setup, hardware)| {
        let chassis = setup.build.chassis();
        let mut all = exhaust::collectors(catalogue, chassis, car, &hardware);
        all.extend(intake::housings(catalogue, chassis, car, &hardware));
        all
    });
    let gathering = gathered.into_iter().map(|(item, name, solid)| Part {
        engine: block,
        def: item.def,
        joined: None,
        corner: None,
        shell: false,
        kind: item.def(catalogue).kind,
        shapes: vec![shape(name.into(), solid, 0.0, None)],
    });
    let parts: Vec<Part> = (all.iter().enumerate())
        .map(|(n, placed)| Part {
            kind: placed.item.def(catalogue).kind,
            engine: engine(n),
            def: placed.item.def,
            joined: placed.joined,
            corner: placed.corner,
            shell: made_for_the_shell(catalogue, placed.item),
            shapes: (placed.shapes().into_iter().zip(&placed.geometry.shapes))
                .map(|((name, solid), made)| shape(name, solid, made.margin, placed.corner))
                .collect(),
        })
        .chain(standing)
        .chain(turned)
        .chain(gathering)
        .collect();
    // A welded floor tunnel is where the shell's floor was, and goes on through its firewall.
    let tunnel = car.fitted(catalogue, Kind::Tunnel).next().is_some();
    let alone = |a: &Part, b: &Part| {
        // What a car rides on is held by the arms, the upright and the body, and by each other: it
        // only minds the wheel, the brake and the engine, and the bonnet over it. (A tire's as it
        // leans: `wheels::check`.)
        let springs = |kind| matches!(kind, Kind::Spring | Kind::Damper | Kind::TopMounts);
        match (springs(a.kind), springs(b.kind)) {
            (true, true) => true,
            (true, false) => match b.kind {
                Kind::Knuckle | Kind::AntiRollBar | Kind::Tire => true,
                Kind::Body(crate::items::Panel::Bonnet) => false,
                _ => b.shell,
            },
            // (A bar's lever goes to the arm beside the upright.)
            _ => a.kind == Kind::AntiRollBar && (b.shell || b.kind == Kind::Knuckle),
        }
    };
    let drives = |kind| matches!(kind, Kind::DriveShafts | Kind::PropShaft | Kind::AxleDrive);
    // The drive's parts are joined to each other, and a drive shaft goes through its own upright:
    // over its wheel's travel it only minds what's beside that (`over_travel`). Engine mounts are
    // bolted to whatever they're by.
    let in_line = |a: &Part, b: &Part| match a.kind {
        Kind::EngineMounts => true,
        Kind::DriveShafts => drives(b.kind) || b.kind == Kind::Gearbox || b.corner.is_some(),
        Kind::PropShaft => drives(b.kind) || b.kind == Kind::Gearbox || b.corner.is_some(),
        Kind::AxleDrive => drives(b.kind),
        _ => false,
    };
    // What of the shell a part of the drive goes through: the wells, and the floor, whose models
    // have no hollow for an axle drive.
    let through = |kind: Kind, wall: &str| {
        drives(kind)
            && (wall.contains("wheel well")
                || wall.contains("floor") && (kind != Kind::PropShaft || tunnel)
                || wall == "firewall" && tunnel)
    };
    let rides_on = |kind| {
        matches!(
            kind,
            Kind::Spring | Kind::Damper | Kind::TopMounts | Kind::AntiRollBar
        )
    };
    // The exhaust's parts are joined to each other and to what lets the gas out. A front pipe on
    // none of the engine's outlets (another engine's) is on nothing there: it hangs aside.
    let line = setup.and_then(|setup| setup.engine.parts.exhaust.as_ref());
    let unhung = line.is_some_and(|line| line.gaps.iter().all(|gap| gap.after.is_none()))
        && line.is_some_and(|line| line.open > 0.99);
    // Nor are an inlet pipe and charge pipes that don't meet what the engine breathes by.
    let breath = setup.and_then(|setup| setup.engine.parts.intake.as_ref());
    let bare = |gaps: &[Gap]| gaps.iter().any(|gap| gap.after.is_none());
    let aside = [
        breath.is_none_or(|breath| bare(&breath.gaps)),
        (breath.and_then(|breath| breath.charge.as_ref()))
            .is_none_or(|charge| !charge.whole && (charge.gaps.is_empty() || bare(&charge.gaps))),
    ];
    let piped = |a: &Part, b: &Part| {
        // (What the engine's own gas is gathered in goes round the engine.)
        let gathers = |part: &Part| {
            let named = ["exhaust collector", "turbine housing", intake::COMPRESSOR];
            (part.shapes.first()).is_some_and(|(name, ..)| named.contains(&name.as_str()))
        };
        // (A header made for the car is where its maker laid it: it minds the engine's block, the
        // gearbox and the shafts, not the head it's on.)
        let header =
            |part: &Part| (part.shapes.first()).is_some_and(|(name, ..)| name == exhaust::HEADER);
        if header(a) && header(b) {
            return true;
        }
        if header(a) && a.engine.is_some() && a.engine == b.engine {
            return !matches!(
                b.kind,
                Kind::LongBlock | Kind::Gearbox | Kind::DriveShafts | Kind::PropShaft
            );
        }
        if gathers(a) && a.engine.is_some() && a.engine == b.engine {
            return !matches!(b.kind, Kind::DriveShafts | Kind::PropShaft);
        }
        let Kind::Piping(stage) = a.kind else {
            return false;
        };
        // (The intake's go on the throttle, the compressors and the intercooler's tanks.)
        if stage.takes_air() {
            use crate::catalogue::{INTAKE_MANIFOLD, INTERCOOLER, SUPERCHARGER, THROTTLE_BODY};
            return match b.kind {
                Kind::Piping(other) => other.takes_air(),
                Kind::Turbo => true,
                Kind::EnginePart(INTERCOOLER) => stage.charged(),
                Kind::EnginePart(INTAKE_MANIFOLD | THROTTLE_BODY | SUPERCHARGER) => true,
                _ => aside[usize::from(stage.charged())] && b.engine.is_some(),
            };
        }
        match b.kind {
            Kind::Piping(other) => !other.takes_air(),
            Kind::Manifold | Kind::Turbo => true,
            _ => stage == Stage::Front && unhung && b.engine.is_some(),
        }
    };
    let mut hits: Vec<Hit> = Vec::new();
    for (n, b) in parts.iter().enumerate() {
        for (m, a) in parts[..n].iter().enumerate() {
            // (What stands in the shell's room is held by it, and has to have the room.)
            let stands_in = a.shell && in_the_shells_room(b.kind);
            let joined = (b.joined == Some(m) || a.joined == Some(n)) && !stands_in;
            let cornered = a.corner.is_some() && b.shell || b.corner.is_some() && a.shell;
            let apart_anyway = match rides_on(a.kind) || rides_on(b.kind) {
                true => alone(a, b) || alone(b, a),
                false => cornered,
            };
            let along = in_line(a, b) || in_line(b, a) || piped(a, b) || piped(b, a);
            if joined || (a.shell && b.shell) || apart_anyway || along {
                continue;
            }
            // (The part first, then the wall or panel it hits; else the one further on.)
            let (what, other) = if a.shell { (b, a) } else { (a, b) };
            let one = a.engine.is_some() && a.engine == b.engine;
            for (name, solid, shape, pieces) in &what.shapes {
                for (wall, into, room, others) in &other.shapes {
                    if other.shell && through(what.kind, wall) {
                        continue;
                    }
                    let margin = if one { 0.0 } else { shape.max(*room) };
                    let Some(apart) = pieces.apart_within(others, margin) else {
                        continue;
                    };
                    let depth = -apart;
                    let short = depth + margin;
                    if short <= TOUCH {
                        continue;
                    }
                    let hit = Hit {
                        what: [(what.def, name.clone()), (other.def, wall.clone())],
                        depth,
                        short,
                        how: How::Into,
                        solids: [solid.clone(), into.clone()],
                    };
                    match hits.iter_mut().find(|other| other.what == hit.what) {
                        Some(known) if known.short >= short => {}
                        Some(known) => *known = hit,
                        None => hits.push(hit),
                    }
                }
            }
        }
    }
    super::wheels::check(catalogue, car, (&all, &rides), setup, &mut hits);
    if let (Some(setup), Some(corners), Some(drive)) = (setup, &standing_on, &drive) {
        over_travel(catalogue, setup, corners, drive, &turning, &mut hits);
        reaches(catalogue, setup, (&all, &turning), drive, &mut hits);
        hung(catalogue, car, &all, &mut hits);
        let hardware = setup.engine.parts.hardware();
        let off = exhaust::off_its_ports(catalogue, setup.build.chassis(), car, &hardware);
        if let Some((item, far, [made, port])) = off {
            let ball = |at: Vec3| Solid::cuboid(at, Vec3::splat(0.04));
            hits.push(Hit::of_a_wheel(
                (item.def, exhaust::HEADER.into()),
                (car.def, "exhaust ports of this engine".into()),
                far,
                How::Short,
                [ball(made), ball(port)],
            ));
        }
    }
    hits.sort_by(|a, b| b.short.total_cmp(&a.short));
    hits
}

/// Whether a part of `kind` goes into room the shell has for it, which another size of it may not
/// go into.
fn in_the_shells_room(kind: Kind) -> bool {
    use crate::catalogue::{INTERCOOLER, RADIATOR};
    matches!(kind, Kind::EnginePart(RADIATOR | INTERCOOLER) | Kind::Fans)
}

/// What a shaft's called, its corner before it.
fn shaft_name(shaft: &Shaft) -> &'static str {
    match shaft.corner {
        Some(_) => "drive shaft",
        None => "prop shaft",
    }
}

/// Which drive shaft is in the way of the spring or the damper beside it, with its wheel where the car
/// stands, hanging down and over a hard bump: into `hits`, the worst of each.
fn over_travel(
    catalogue: &Catalogue,
    setup: &CarSetup,
    corners: &[Corner],
    drive: &shafts::Drive,
    turning: &[Shaft],
    hits: &mut Vec<Hit>,
) {
    for shaft in turning.iter().filter(|shaft| !shaft.solids.is_empty()) {
        let Some(n) = shaft.corner else { continue };
        let (corner, name) = (&corners[n], crate::items::CORNERS[n]);
        let (Does::DriveShafts(made), Some(sides)) =
            (&shaft.item.def(catalogue).does, drive.sides[n / 2])
        else {
            continue;
        };
        let mut worst: Option<Hit> = None;
        for up in travels(setup, corner) {
            let pose = corner.pose(up);
            let (outer, way) = corner.joint(&pose);
            let inner = shafts::inner_joint(sides[n % 2], corner.side);
            let solids = shafts::drive_shaft(made, [inner, outer], way);
            let at = corner.stand(&pose);
            let beside = room(corner.axle.geometry.linkage, &at, &corner.fitted);
            let parts = [corner.parts.damper, corner.parts.spring];
            for (part, shapes) in parts.into_iter().zip(beside) {
                let Some(part) = part else { continue };
                for made in shapes {
                    let other = made.solid.placed(&Pose::shifted(corner.body));
                    for solid in &solids {
                        let depth = -apart(solid, &other);
                        let deeper = worst.as_ref().is_none_or(|worst| depth > worst.short);
                        if depth > TOUCH && deeper {
                            worst = Some(Hit {
                                what: [
                                    (shaft.item.def, format!("{name} drive shaft")),
                                    (part.def, format!("{name} {}", made.name)),
                                ],
                                depth,
                                short: depth,
                                how: How::Into,
                                solids: [solid.clone(), other.clone()],
                            });
                        }
                    }
                }
            }
        }
        hits.extend(worst);
    }
}

/// What doesn't reach: a shaft too short or too long for its two ends anywhere in its wheel's travel,
/// a gearbox whose mount is too far from where the car has the bolts for it.
fn reaches(
    catalogue: &Catalogue,
    setup: &CarSetup,
    (all, turning): (&[Placed], &[Shaft]),
    drive: &shafts::Drive,
    hits: &mut Vec<Hit>,
) {
    for shaft in turning {
        let (reach, to) = match &shaft.item.def(catalogue).does {
            Does::DriveShafts(made) => (made.reach[shaft.corner.unwrap_or(0) % 2], "hub"),
            Does::PropShaft(made) => (made.reach, "axle drive"),
            _ => continue,
        };
        let [short, long] = reach.map(|mm| mm / 1000.0);
        let [least, most] =
            [f32::min, f32::max].map(|of| shaft.long.into_iter().fold(shaft.long[0], of));
        let (too, how) = match (most - long, short - least) {
            (over, under) if over >= under => (over, How::Short),
            (_, under) => (under, How::Long),
        };
        if too <= SAME {
            continue;
        }
        let side = shaft
            .corner
            .map_or(String::new(), |n| format!("{} ", crate::items::CORNERS[n]));
        let solid =
            (shaft.solids.first().cloned()).unwrap_or(Solid::cuboid(Vec3::ZERO, Vec3::splat(0.01)));
        let end = shaft.solids.last().cloned().unwrap_or(solid.clone());
        hits.push(Hit::of_a_wheel(
            (shaft.item.def, format!("{side}{}", shaft_name(shaft))),
            (shaft.item.def, format!("{side}{to}")),
            too,
            how,
            [solid, end],
        ));
    }
    let kind = |kind: Kind| (all.iter()).find(|part| part.item.def(catalogue).kind == kind);
    let (Some(mount), Some(gearbox), Some(mounts)) =
        (drive.mount, kind(Kind::Gearbox), kind(Kind::EngineMounts))
    else {
        return;
    };
    let chassis = setup.build.chassis();
    if setup.build.rear_bay.is_some() {
        return;
    }
    let there = shafts::gearbox_mount(chassis);
    let too = mount.distance(there) - mounts.geometry.reach;
    if too > SAME {
        let ball = |at: Vec3| Solid::cuboid(at, Vec3::splat(0.05));
        hits.push(Hit::of_a_wheel(
            (gearbox.item.def, "gearbox's mount".into()),
            (setup.car.def, shafts::mounted_on(chassis).into()),
            too,
            How::Short,
            [ball(mount), ball(there)],
        ));
    }
}

/// How far from one of the shell's hangers a silencer or a long part may be: what its bracket reaches
/// (m); and how long one is that what it's bolted to can't hold (mm).
const BRACKET: f32 = 0.15;
const HOLDS_ITSELF: f32 = 400.0;
/// How far a tip's middle may be from an opening's edge inside it (m).
const BESIDE: f32 = 0.0;

/// What of the exhaust nothing holds up, and which tips miss the openings in the bumper (or the sill)
/// there is.
fn hung(catalogue: &Catalogue, car: &Item, all: &[Placed], hits: &mut Vec<Hit>) {
    let points = |what: &'static str| {
        (all.iter()).flat_map(move |part| {
            (part.geometry.points.iter())
                .filter(move |point| point.name.starts_with(what))
                .map(|point| (part.item.def, part.pose.then(&point.pose), point.opening))
        })
    };
    // (There's one by each opening too.)
    let hangers: Vec<Vec3> = points("exhaust ").map(|(_, pose, _)| pose.at).collect();
    let openings: Vec<_> = points("exhaust ")
        .filter_map(|(def, pose, opening)| Some((def, pose, opening?)))
        .collect();
    let ball = |at: Vec3| Solid::cuboid(at, Vec3::splat(0.05));
    for (stage, _, item, part) in exhaust::parts(catalogue, car) {
        let nearest = (hangers.iter())
            .flat_map(|hanger| {
                (part.pipes.iter()).map(|pipe| {
                    let solid = exhaust::solid(pipe);
                    (apart(&solid, &ball(*hanger)), *hanger, solid)
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        // (The engine holds its front pipe.)
        let long = stage != Stage::Front && part.length() > HOLDS_ITSELF;
        let hangs = long || part.has(Inside::Silencer);
        if let Some((far, hanger, solid)) = nearest.filter(|_| hangs)
            && far > BRACKET + SAME
        {
            hits.push(Hit::of_a_wheel(
                (item.def, stage.name().into()),
                (car.def, "exhaust hanger nearest it".into()),
                far - BRACKET,
                How::Short,
                [solid, ball(hanger)],
            ));
        }
        for pipe in part.pipes.iter().filter(|pipe| pipe.ends[1] == End::Tip) {
            let tip = exhaust::at(pipe.path[pipe.path.len() - 1]);
            let past = (openings.iter())
                .map(|(def, pose, [wide, high])| {
                    let at = pose.back().point(tip);
                    let past = (at.y.abs() - high / 2.0).max(at.z.abs() - wide / 2.0);
                    (past - BESIDE, *def, pose.at)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((past, def, at)) = past
                && past > SAME
            {
                // (Of two, which.)
                let other = (part.pipes.iter())
                    .filter(|other| other.ends[1] == End::Tip && *other != pipe)
                    .map(|other| exhaust::at(other.path[other.path.len() - 1]).x);
                let name = match other.reduce(f32::min) {
                    None => "tailpipe",
                    Some(x) if x > tip.x => "left tailpipe",
                    Some(_) => "right tailpipe",
                };
                hits.push(Hit::of_a_wheel(
                    (item.def, name.into()),
                    (def, "opening for it".into()),
                    past,
                    How::Beside,
                    [exhaust::solid(pipe), ball(at)],
                ));
            }
        }
    }
}

/// Whether `item` is at a corner: a knuckle, or what's on it.
fn at_a_corner(catalogue: &Catalogue, item: &Item) -> bool {
    matches!(
        item.def(catalogue).kind,
        Kind::Knuckle | Kind::Hub | Kind::Rim | Kind::Tire | Kind::Caliper | Kind::Disc
    )
}

/// Whether `item` is the shell or made for it alone and hung on it where its model has it: a
/// panel, a subframe. These never collide with each other: each car's come from one model.
fn made_for_the_shell(catalogue: &Catalogue, item: &Item) -> bool {
    matches!(
        item.def(catalogue).kind,
        Kind::Chassis | Kind::Body(_) | Kind::FrontSubframe | Kind::RearSubframe
    )
}

/// Tells cars apart whose parts may fit differently: what's fitted where, and those settings that
/// move something (the wheels' camber and the springs' perches; toe, pressure, a tune don't).
pub fn key(catalogue: &Catalogue, car: &Item) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(catalogue: &Catalogue, item: &Item, hasher: &mut impl Hasher) {
        (item.def, item.variant).hash(hasher);
        (item.shape.as_ref()).map(|shape| shape.key()).hash(hasher);
        let moves = match item.def(catalogue).kind {
            Kind::Knuckle => item.knobs.first().copied(),
            Kind::Damper => item.knob(catalogue, crate::items::PERCH),
            _ => None,
        };
        moves.map(f32::to_bits).hash(hasher);
        for slot in &item.slots {
            match slot {
                Some(child) => walk(catalogue, child, hasher),
                None => usize::MAX.hash(hasher),
            }
        }
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    walk(catalogue, car, &mut hasher);
    hasher.finish()
}

/// What of `after` hits something that didn't in `before`, or is further in it: why a shop
/// refuses the works that made the one car of the other. A car that didn't fit already stays as
/// it is.
pub fn new_hits(before: &[Hit], after: &[Hit]) -> Vec<Hit> {
    (after.iter())
        .filter(|hit| hit.worse_than_in(before))
        .cloned()
        .collect()
}

/// Keeps `hits` among those `known`: of the same two shapes the deeper.
pub fn remember(known: &mut Vec<Hit>, hits: Vec<Hit>) {
    for hit in hits {
        match known.iter_mut().find(|was| was.what == hit.what) {
            Some(was) if was.short < hit.short => *was = hit,
            Some(_) => {}
            None => known.push(hit),
        }
    }
}

/// `hits` in one line, for people: the worst, and how many more. What's the same on both sides of
/// the car is said once.
pub fn line(hits: &[Hit]) -> Option<String> {
    let mirrored = |says: &str| {
        let swap = says.replace("left", "\0").replace("right", "left");
        swap.replace('\0', "right")
    };
    let mut said: Vec<(String, bool)> = Vec::new();
    for hit in hits {
        let says = hit.says();
        let other = mirrored(&says);
        match said
            .iter_mut()
            .find(|(had, _)| *had == other && had != &says)
        {
            Some((_, both)) => *both = true,
            None => said.push((says, false)),
        }
    }
    let first = match said.first()? {
        (says, true) => format!("{says}, on both sides"),
        (says, false) => says.clone(),
    };
    Some(match said.len() {
        1 => first,
        2 => format!("{first}, and it hits something else"),
        n => format!("{first}, and {} other things don't fit", n - 1),
    })
}

/// What of `car` is lower than `under` (m), with what it's called and the room it needs: what an
/// exhaust is laid round. (Not what the gas comes out of, nor the exhaust itself.)
#[cfg(any(test, server))]
pub(super) fn low_down(catalogue: &Shared, car: &Item, under: f32) -> Vec<(String, Solid, f32)> {
    let setup = CarSetup::looked_at(catalogue, car, &[]).unwrap();
    let drive = shafts::drive(catalogue, setup.build.chassis(), car);
    let corners = corners(catalogue, car, &setup);
    let mut all = Vec::new();
    for part in placed(catalogue, car) {
        let kind = part.item.def(catalogue).kind;
        if !matches!(kind, Kind::Piping(_) | Kind::Manifold | Kind::Turbo) {
            for ((name, solid), made) in part.shapes().into_iter().zip(&part.geometry.shapes) {
                all.push((name, solid, made.margin));
            }
        }
    }
    for part in riding(catalogue, car, &setup) {
        for made in part.shapes {
            all.push((made.name, made.solid, made.margin));
        }
    }
    for shaft in driving(catalogue, car, &setup, &corners, &drive) {
        for solid in &shaft.solids {
            all.push((shaft_name(&shaft).into(), solid.clone(), 0.0));
        }
    }
    all.retain(|(_, solid, _)| solid.bounds()[0].y < under);
    all
}

/// The room `car`'s exhaust manifold takes, with what an intake has to keep from it.
#[cfg(any(test, server))]
pub(super) fn manifold(catalogue: &Shared, car: &Item) -> Vec<(Solid, f32)> {
    (placed(catalogue, car).iter())
        .filter(|part| part.item.def(catalogue).kind == Kind::Manifold)
        .flat_map(|part| {
            let margins = part.geometry.shapes.iter().map(|made| made.margin);
            (part.shapes().into_iter().zip(margins)).map(|((_, solid), margin)| (solid, margin))
        })
        .collect()
}

/// Where the exhaust hangs on the shell of `car`, and which of them are by an opening for a tailpipe
/// (their places are the opening's middle).
#[cfg(any(test, server))]
pub(super) fn hangers(catalogue: &Shared, car: &Item) -> Vec<(Vec3, bool)> {
    let all = placed(catalogue, car);
    let points = all.iter().flat_map(|part| {
        (part.geometry.points.iter())
            .filter(|point| point.name.starts_with("exhaust "))
            .map(|point| (part.pose.then(&point.pose).at, point.opening.is_some()))
    });
    points.collect()
}

/// A car's bay to look at (the catalogue viewer's): the room taken in and under its body, what its
/// parts take, and what hits what.
#[cfg(editors)]
pub struct Bay {
    pub walls: Vec<Solid>,
    pub parts: Vec<Solid>,
    pub hits: Vec<Collision>,
    /// Where the engine is, if it has one.
    pub engine: Option<Vec3>,
}

#[cfg(editors)]
impl Bay {
    pub fn of(catalogue: &Shared, car: &Item) -> Self {
        let placed = placed(catalogue, car);
        let solids = |shell: bool| -> Vec<Solid> {
            (placed.iter())
                .filter(|part| made_for_the_shell(catalogue, part.item) == shell)
                // (The wheels aren't in the bay.)
                .filter(|part| part.corner.is_none())
                .flat_map(|part| part.shapes().into_iter().map(|(_, solid)| solid))
                .collect()
        };
        // (With what it rides on: the struts stand in the bay.)
        let setup = crate::car::CarSetup::looked_at(catalogue, car, &[]);
        let rides = setup.map_or(Vec::new(), |setup| riding(catalogue, car, &setup));
        let rides = rides
            .into_iter()
            .flat_map(|part| part.shapes)
            .map(|shape| shape.solid);
        let setup = CarSetup::looked_at(catalogue, car, &[]);
        let shafts = setup.map_or(Vec::new(), |setup| {
            let drive = shafts::drive(catalogue, setup.build.chassis(), car);
            let corners = corners(catalogue, car, &setup);
            let shafts = driving(catalogue, car, &setup, &corners, &drive);
            shafts.into_iter().flat_map(|shaft| shaft.solids).collect()
        });
        Self {
            walls: solids(true),
            parts: (solids(false).into_iter().chain(rides))
                .chain(shafts)
                .collect(),
            hits: check(catalogue, car).iter().map(Hit::collision).collect(),
            engine: (placed.iter())
                .find(|part| part.item.def(catalogue).kind == Kind::LongBlock)
                .map(|part| part.pose.at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::builtin;

    fn says(catalogue: &Shared, car: &Item) -> Vec<String> {
        check(catalogue, car).iter().map(Hit::says).collect()
    }

    /// Every factory trim fits together: nothing in it hits anything.
    #[test]
    fn every_factory_car_fits() {
        let catalogue = builtin();
        let mut wrong = Vec::new();
        for trim in &catalogue.trims {
            for what in says(&catalogue, &trim.car) {
                wrong.push(format!("{}: {what}", trim.id));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The kinds of part a car has its engine and gearbox by, and where each is.
    fn at(catalogue: &Shared, car: &Item, kind: Kind) -> Option<Pose> {
        (placed(catalogue, car).iter())
            .find(|part| part.item.def(catalogue).kind == kind)
            .map(|part| part.pose)
    }

    /// Parts go where they connect: the engine where its mounts hold it, its head on its deck, the
    /// gearbox on its bellhousing, whether it hangs in the engine's slot or the shell's; a gearbox
    /// of another pattern bolts to nothing, and is nowhere.
    #[test]
    fn parts_are_placed_by_what_they_connect_to() {
        let catalogue = builtin();
        for (id, turned) in [
            // Across the car, its flywheel's end to the left; along it, to the back; behind the
            // rear axle, to the front.
            ("vireo.1-6", Vec3::NEG_X),
            ("harlow.5-0", Vec3::Z),
            ("shrike.3-6", Vec3::NEG_Z),
        ] {
            let car = &crate::catalogue::trim(&catalogue, id).car;
            let chassis = car.resolve(&catalogue).unwrap().0;
            let chassis = chassis.chassis();
            let engine = at(&catalogue, car, Kind::LongBlock).unwrap();
            let front = -chassis.wheelbase / 2.0;
            assert!(
                (engine.at.z - front - chassis.bay.engine_at).abs() < 1e-4,
                "{id}"
            );
            let gearbox = at(&catalogue, car, Kind::Gearbox).unwrap();
            assert!(gearbox.axes.x_axis.abs_diff_eq(turned, 1e-5), "{id}");
            let off = gearbox.at - engine.at;
            assert!(
                off.dot(turned) > 0.15 && off.cross(turned).length() < 1e-5,
                "{id}: {off}"
            );
            let head = at(&catalogue, car, Kind::Head).unwrap();
            assert!(head.at.y >= engine.at.y, "{id}");
        }
        // The Harlow's engine out, its gearbox is held by nothing.
        let mut car = crate::catalogue::trim(&catalogue, "harlow.5-0").car.clone();
        let path = crate::fitting::path_of(&catalogue, &car, Kind::LongBlock).unwrap();
        let (last, holder) = path.split_last().unwrap();
        crate::fitting::item_mut(&mut car, holder).unwrap().slots[usize::from(*last)] = None;
        assert!(car.find(&catalogue, Kind::Gearbox).is_some());
        assert_eq!(at(&catalogue, &car, Kind::Gearbox), None);
    }

    /// Every car has its walls, inside its body as it's drawn.
    #[test]
    fn every_body_has_its_space_inside_it() {
        let catalogue = builtin();
        for (c, chassis) in catalogue.chassis.iter().enumerate() {
            let car = &crate::items::base_trim(&catalogue, c).unwrap().car;
            let body = &chassis.body;
            let wheels = chassis.wheels();
            let (nose, tail) = (body.z(0.0, &wheels), body.z(body.length, &wheels));
            let mut names = Vec::new();
            for part in placed(&catalogue, car) {
                let tank = part.item.def(&catalogue).kind == Kind::FuelTank;
                if !tank && !made_for_the_shell(&catalogue, part.item) {
                    continue;
                }
                for (name, solid) in part.shapes() {
                    // (A wall's face: what's behind it is as deep as it counts.)
                    let mesh = super::super::view::mesh([&solid], [1.0; 3]);
                    let bounds = bevy::camera::primitives::MeshAabb::get_aabb(&mesh).unwrap();
                    let (low, high) = (Vec3::from(bounds.min()), Vec3::from(bounds.max()));
                    let what = format!("{}'s {name}: {low} {high}", chassis.name);
                    assert!(low.z > nose - 0.01 && high.z < tail + 0.01, "{what}");
                    assert!(high.x.max(-low.x) < body.width / 2.0 + 0.01, "{what}");
                    assert!(low.y > 0.05 && high.y < body.height() + 0.01, "{what}");
                    names.push(name);
                }
            }
            let has = |what: &str| names.iter().any(|name| name.contains(what));
            assert!(
                has("firewall") || has("bulkhead"),
                "{}: {names:?}",
                chassis.name
            );
            for what in ["steering rack", "fuel tank"] {
                assert!(has(what), "{} has no {what}", chassis.name);
            }
            assert!(
                has("bonnet") || has("engine lid") || has("engine cover"),
                "{names:?}"
            );
            if !body.open_wheels {
                assert!(
                    has("wheel well") && has("frame rail") && has("floor"),
                    "{names:?}"
                );
            }
        }
    }

    /// Every swap that drives (`fitting::tests::every_swap_drives`) also goes in: nothing hits
    /// anything that didn't in the car before. With the tests' mounts for the families the factory
    /// doesn't put in a car too.
    #[test]
    fn every_swap_that_drives_goes_in() {
        use crate::spec::CarSpec;
        let catalogue = crate::catalogue::with_every_variant();
        let mut wrong = Vec::new();
        for c in 0..catalogue.chassis.len() {
            let base = crate::items::base_trim(&catalogue, c).unwrap();
            let before = CarSpec::of(&crate::car::CarSetup::of_trim(&catalogue, &base.id).unwrap());
            let had = check(&catalogue, &before.car);
            for family in &catalogue.families {
                for version in &family.versions {
                    let code = &version.code;
                    for route in 0.. {
                        let Some(made) = crate::swaps::swapped(&catalogue, &before, code, route)
                        else {
                            break;
                        };
                        let Ok(swap) = made else { continue };
                        let now = check(&catalogue, &swap.spec.car);
                        for hit in new_hits(&had, &now) {
                            wrong.push(format!("{} in the {}: {}", code, base.id, hit.says()));
                        }
                        break;
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Prints how long a check of each factory car takes, and its parts: `cargo test --profile
    /// release-dev how_long_a_check_takes -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn how_long_a_check_takes() {
        let catalogue = builtin();
        let timed = |what: &dyn Fn()| {
            let started = std::time::Instant::now();
            (0..100).for_each(|_| what());
            started.elapsed().as_secs_f32() * 10.0
        };
        for trim in &catalogue.trims {
            let car = &trim.car;
            let setup = crate::car::CarSetup::looked_at(&catalogue, car, &[]).unwrap();
            println!(
                "{:18} {:.3} ms (the car's setup {:.3}, what's where {:.3}, what it rides on {:.3})",
                trim.id,
                timed(&|| drop(check(&catalogue, car))),
                timed(&|| drop(crate::car::CarSetup::looked_at(&catalogue, car, &[]))),
                timed(&|| drop(placed_as(&catalogue, car, Some(&setup)))),
                timed(&|| drop(riding(&catalogue, car, &setup))),
            );
        }
    }

    /// Prints where each factory car's gearbox has its mount and how long its shafts are, as it stands,
    /// hanging down and over a hard bump: what the files' `gearbox_mount` and `reach` are found by.
    /// `cargo test --profile release-dev where_the_drive_runs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn where_the_drive_runs() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
            let chassis = setup.build.chassis();
            let drive = shafts::drive(&catalogue, chassis, &trim.car);
            let mount = drive.mount.unwrap();
            println!(
                "{}: mount {:.3} {:.3} {:.3}",
                trim.id,
                mount.z + chassis.wheelbase / 2.0,
                mount.x,
                mount.y
            );
            let corners = corners(&catalogue, &trim.car, &setup);
            for shaft in driving(&catalogue, &trim.car, &setup, &corners, &drive) {
                let corner = shaft.corner.map_or("prop", |n| crate::items::CORNERS[n]);
                println!(
                    "  {} {corner}: {:?}",
                    trim.id,
                    shaft.long.map(|m| (m * 1000.0).round())
                );
            }
            println!(
                "  {} sides {:?} prop {:?}",
                trim.id, drive.sides, drive.prop
            );
        }
    }
}
