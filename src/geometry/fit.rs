//! Whether a car's parts fit it: where each is (`placed`), by what it connects to from the shell
//! on, and which of them hit each other or the shell's walls (`check`). The server works it out
//! as a car changes and tells a shop (`net::stash`); the catalogue viewer uses the same.
//!
//! No part of `Item::fine` nor of what resolves a car: a car that doesn't fit (after a change of
//! the catalogue) loads and drives, and a shop refuses only what's new (`Hit::worse_than_in`).

use std::sync::Arc;

use bevy::prelude::*;

use super::{Collision, Geometry, Point, Pose, Shape, Solid, apart, length};
use crate::catalogue::{Catalogue, Shared};
use crate::items::{Item, Kind};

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

/// What `car` rides on, standing as `setup` (its own) has it.
pub fn riding<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
    setup: &crate::car::CarSetup,
) -> Vec<Riding<'a>> {
    use super::suspension::{Fitted, bar_end, plated, room, stand, top_mount};
    let corners = crate::items::corner_parts(catalogue, car);
    let chassis = setup.build.chassis();
    let further = crate::items::wheels_out(catalogue, car);
    let mounts = car.fitted(catalogue, Kind::TopMounts).next();
    let mut out = Vec::new();
    let mut poses = Vec::new();
    for (n, corner) in corners.iter().enumerate() {
        let (axle, side) = (setup.axle(n < 2), if n % 2 == 0 { -1.0 } else { 1.0 });
        let z = if n < 2 { setup.front_z } else { setup.rear_z };
        let geometry = &axle.geometry;
        let pose = geometry.pose(geometry.angle_at(axle.stands), 0.0, side, z);
        poses.push(pose);
        let fitted = Fitted {
            spring: corner.spring_of(catalogue),
            damper: corner.damper_of(catalogue).map(|(damper, _)| damper),
            perch: (corner.damper)
                .and_then(|damper| damper.knob(catalogue, crate::items::PERCH))
                .unwrap_or(0.0),
            plated: match n < 2 {
                true => plated(&setup.build, geometry.linkage, setup.build.plates.is_some()),
                false => 0.0,
            },
        };
        let at = stand(
            geometry.linkage,
            &pose,
            side,
            chassis.offset[n / 2] + further[n / 2],
            &fitted,
        );
        let mut add = |item: Option<&'a Item>, shapes: Vec<Shape>| {
            let Some(item) = item else { return };
            out.push(Riding {
                item,
                corner: Some(n),
                shapes,
            });
        };
        let [damper, spring] = room(geometry.linkage, &at, &fitted);
        add(corner.damper, damper);
        add(corner.spring, spring);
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
    pub geometry: &'a Geometry,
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
    // (What the car rides on isn't placed by a point: `riding`.)
    let rides = matches!(
        item.def(catalogue).kind,
        Kind::Spring | Kind::Damper | Kind::AntiRollBar | Kind::TopMounts
    );
    let geometry = (catalogue.geometry.in_size(item.def, item.variant))
        .filter(|_| !rides)
        .map(Arc::as_ref);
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
            geometry,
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
        /// Each with what it's called, its margin and its bounds.
        shapes: Vec<(String, Solid, f32, [Vec3; 2])>,
        kind: Kind,
    }
    let setup = crate::car::CarSetup::looked_at(catalogue, car, &[]);
    let all = placed_as(catalogue, car, setup.as_ref());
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
        let grown = Vec3::splat(margin);
        let [low, high] = solid.bounds();
        (name, solid, margin, [low - grown, high + grown])
    };
    let rides = (setup.as_ref()).map_or(Vec::new(), |setup| riding(catalogue, car, setup));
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
        .collect();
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
    let rides_on = |kind| {
        matches!(
            kind,
            Kind::Spring | Kind::Damper | Kind::TopMounts | Kind::AntiRollBar
        )
    };
    let mut hits: Vec<Hit> = Vec::new();
    for (n, b) in parts.iter().enumerate() {
        for (m, a) in parts[..n].iter().enumerate() {
            let joined = b.joined == Some(m) || a.joined == Some(n);
            let cornered = a.corner.is_some() && b.shell || b.corner.is_some() && a.shell;
            let apart_anyway = match rides_on(a.kind) || rides_on(b.kind) {
                true => alone(a, b) || alone(b, a),
                false => cornered,
            };
            if joined || (a.shell && b.shell) || apart_anyway {
                continue;
            }
            // (The part first, then the wall or panel it hits; else the one further on.)
            let (what, other) = if a.shell { (b, a) } else { (a, b) };
            let one = a.engine.is_some() && a.engine == b.engine;
            for (name, solid, shape, bounds) in &what.shapes {
                for (wall, into, room, others) in &other.shapes {
                    let clear =
                        bounds[0].cmpgt(others[1]).any() || others[0].cmpgt(bounds[1]).any();
                    if clear {
                        continue;
                    }
                    let depth = -apart(solid, into);
                    let margin = if one { 0.0 } else { shape.max(*room) };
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
    super::wheels::check(catalogue, car, (&all, &rides), setup.as_ref(), &mut hits);
    hits.sort_by(|a, b| b.short.total_cmp(&a.short));
    hits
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
        Self {
            walls: solids(true),
            parts: solids(false).into_iter().chain(rides).collect(),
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
                if !made_for_the_shell(&catalogue, part.item) {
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
}
