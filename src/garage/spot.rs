//! Where a part is on the car on the lift, from which way it's looked at best, and how it runs if
//! it's a tube (the workshop's zoom on what's picked, `bay`): read off what's drawn there, so
//! whatever gets a drawing is found.

use bevy::prelude::*;

use crate::body::Dress;
use crate::catalogue::{Catalogue, INTERCOOLER, RADIATOR};
use crate::fitting::{item_at, item_mut, slot_at};
use crate::geometry::{exhaust, shafts, suspension};
use crate::items::{Craft, Does, Item, Kind, Panel};
use crate::looks::{Looks, Motion};
use crate::physics::drivetrain::PROP_SHAFT;
#[cfg(test)]
use crate::physics::exhaust::Stage;

/// Where to look: at `middle` (in the body's design frame), where something reaching `reach` (m)
/// from it is, from the way `from`.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub middle: Vec3,
    pub reach: f32,
    pub from: Vec3,
    /// The tube it is, or is in the line of.
    pub route: Option<Route>,
}

/// How a tube runs, from joint to joint (the exhaust's whole line, whichever part of it it is).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub lines: Vec<Vec<Vec3>>,
    pub radius: f32,
}

impl Route {
    /// How long it is, all its lines together (m).
    pub fn length(&self) -> f32 {
        let line = |line: &Vec<Vec3>| -> f32 { line.windows(2).map(|p| p[0].distance(p[1])).sum() };
        self.lines.iter().map(line).sum()
    }

    fn spot(self) -> Option<Spot> {
        let points = || self.lines.iter().flatten();
        let low = points().copied().reduce(Vec3::min)?;
        let high = points().copied().reduce(Vec3::max)?;
        let (middle, size) = ((low + high) / 2.0, high - low);
        // From below, across the way it runs.
        let from = match size.z > size.x {
            true => Vec3::new(-0.8, -0.4, 0.3),
            false => Vec3::new(-0.25, -0.35, middle.z.signum()),
        };
        Some(Spot {
            middle,
            reach: size.length() / 2.0,
            from,
            route: Some(self),
        })
    }
}

/// Where the part in the slot at `path` is on the car drawn as `looks` and `motion`, or would be;
/// what's not drawn is looked for where the part is that it's in. None: nowhere to be seen.
pub fn of(looks: &Looks, motion: &Motion, path: &[u8]) -> Option<Spot> {
    (1..=path.len())
        .rev()
        .find_map(|n| find(looks, motion, &path[..n]))
}

fn find(looks: &Looks, motion: &Motion, path: &[u8]) -> Option<Spot> {
    let (build, car) = (&looks.build, &looks.car);
    let (catalogue, chassis) = (&build.catalogue, build.chassis());
    let slot = slot_at(catalogue, car, path)?;
    let pose = |n: usize| looks.corner_pose(n, &motion.wheels);
    if let Some(corner) = crate::items::corner_of(catalogue, car, path) {
        let (pose, side) = (pose(corner), [-1.0, 1.0][corner % 2]);
        let (middle, reach) = match slot.kind {
            Kind::Spring | Kind::Damper => (
                (pose.spring_top + pose.spring_bottom) / 2.0,
                pose.spring_length() / 2.0,
            ),
            _ => (pose.wheel_center, 0.35),
        };
        let from = Vec3::new(side, 0.1, -0.5);
        return Some(Spot::at(middle - looks.body_offset, reach, from));
    }
    if let Some(route) = route(looks, motion, path, slot.kind) {
        return route.spot();
    }
    // What's between the wheels of an axle.
    let axle = |axle: usize| {
        let [left, right] = [0, 1].map(|n| pose(2 * axle + n).wheel_center - looks.body_offset);
        let front = [-1.0, 1.0][axle];
        Spot::at((left + right) / 2.0, 0.6, Vec3::new(-0.4, -0.35, front))
    };
    match slot.kind {
        Kind::FrontSubframe => return Some(axle(0)),
        Kind::RearSubframe => return Some(axle(1)),
        Kind::TopMounts => {
            let top = pose(0).spring_top - looks.body_offset;
            return Some(Spot::at(top, 0.25, Vec3::new(-0.6, 0.8, -0.7)));
        }
        _ => {}
    }
    // The car with the part, one of its kind where there's none, and the car without.
    let mut with = car.clone();
    let (&last, holder) = path.split_last()?;
    let place = |car: &mut Item, item: Option<Item>| {
        let on = item_mut(car, holder)?;
        Some(std::mem::replace(
            on.slots.get_mut(usize::from(last))?,
            item,
        ))
    };
    if item_at(car, path).is_none_or(|item| item.def(catalogue).absent) {
        let made = (catalogue.defs.iter()).position(|def| slot.takes(def) && !def.absent)?;
        place(&mut with, Some(Item::new(catalogue, made, 0)))?;
    }
    let mut without = with.clone();
    place(&mut without, None)?;
    if let Some([low, high]) = panel(catalogue, &with, &without, chassis.body.model) {
        let middle = (low + high) / 2.0;
        // From outside, a little to the left of what's in the middle.
        let aside = if middle.x.abs() < 0.2 {
            -0.8
        } else {
            2.0 * middle.x
        };
        // (Past the lift's posts, which stand beside the car's middle.)
        let along = if middle.z.abs() < 1.0 { -1.6 } else { middle.z };
        let from = Vec3::new(aside, 0.5, along);
        return Some(Spot::at(middle, (high - low).length() / 2.0, from));
    }
    let drawn = crate::mechanicals::drawn(catalogue, chassis, &with, &without);
    let nose = || {
        let body = &chassis.body;
        let z = body.z(body.bumpers[0], &chassis.wheels());
        Some((Vec3::new(0.0, body.floor + 0.3, z), 0.4))
    };
    let (middle, reach) = drawn.or_else(|| match slot.kind {
        Kind::EnginePart(RADIATOR | INTERCOOLER) => nose(),
        _ => None,
    })?;
    let front = if middle.z < 0.0 { -1.0 } else { 1.0 };
    let from = match slot.craft {
        Craft::Interior => Vec3::new(-0.9, 0.8, -0.7),
        // What's low is seen from below.
        _ if middle.y < 0.35 => Vec3::new(-0.7, -0.45, 0.6 * front),
        _ => Vec3::new(-0.5, 0.9, 0.8 * front),
    };
    Some(Spot::at(middle, reach, from))
}

impl Spot {
    fn at(middle: Vec3, reach: f32, from: Vec3) -> Self {
        Self {
            middle,
            reach,
            from,
            route: None,
        }
    }
}

/// How the tube of `kind` at `path` runs, if it's one.
fn route(looks: &Looks, motion: &Motion, path: &[u8], kind: Kind) -> Option<Route> {
    let (build, car) = (&looks.build, &looks.car);
    let (catalogue, chassis) = (&build.catalogue, build.chassis());
    let there = item_at(car, path);
    let does = there.map(|item| &item.def(catalogue).does);
    let pose = |n: usize| looks.corner_pose(n, &motion.wheels);
    let in_body = |line: Vec<Vec3>| -> Vec<Vec3> {
        line.into_iter().map(|p| p - looks.body_offset).collect()
    };
    match (kind, does) {
        // (An empty place shows the rest of the line, to see where the gap is.)
        (Kind::Piping(stage), _) => {
            let parts = exhaust::piping(catalogue, car, stage.takes_air());
            let shown: Vec<_> = match there.and_then(|item| item.piping(catalogue)) {
                Some(part) => vec![part],
                None => parts.iter().map(|(.., part)| *part).collect(),
            };
            let pipes = shown.iter().flat_map(|part| &part.pipes);
            Some(Route {
                radius: pipes.map(exhaust::radius).reduce(f32::max)?,
                lines: shown.into_iter().flat_map(exhaust::runs).collect(),
            })
        }
        (Kind::DriveShafts, Some(Does::DriveShafts(made))) => {
            let axle = usize::from(path.len() > 1);
            crate::items::shaft_misfits(catalogue, car)[axle]
                .is_none()
                .then_some(())?;
            let sides = shafts::drive(catalogue, chassis, car).sides[axle]?;
            let further = crate::items::wheels_out(catalogue, car)[axle] + chassis.offset[axle];
            let line = |n: usize| {
                let side = [-1.0, 1.0][n];
                let outer = shafts::outer_joint(&pose(2 * axle + n), side, further);
                let inner = shafts::inner_joint(sides[n], side);
                vec![inner, outer - looks.body_offset]
            };
            Some(Route {
                lines: vec![line(0), line(1)],
                radius: made.diameter / 2000.0,
            })
        }
        (Kind::PropShaft, Some(Does::PropShaft(made))) => {
            let misfit = &crate::items::shaft_misfits(catalogue, car)[PROP_SHAFT];
            misfit.is_none().then_some(())?;
            let ends = shafts::drive(catalogue, chassis, car).prop?;
            Some(Route {
                lines: vec![shafts::prop_joints(ends).into()],
                radius: made.diameter / 2000.0,
            })
        }
        (Kind::AntiRollBar, Some(_)) => {
            let item = item_at(car, path)?;
            let axle = item.def(catalogue).does_axle()?;
            let bar = item.roll_bar(catalogue)?;
            let on = &looks.axles[axle];
            let middle = Vec3::new(0.0, looks.body_offset.y, on.z);
            let end = |n: usize| {
                let side = [-1.0, 1.0][n];
                let pose = pose(2 * axle + n);
                suspension::bar_end(&bar.run, on.geometry.linkage, &pose, middle, side)
            };
            let [left, right] = [end(0), end(1)];
            Some(Route {
                lines: vec![in_body(vec![left[1], left[0], right[0], right[1]])],
                radius: f32::from(bar.diameter) / 2000.0,
            })
        }
        _ => None,
    }
}

/// The box of the body's piece that `with` has and `without` hasn't, as the body's model has it.
fn panel(catalogue: &Catalogue, with: &Item, without: &Item, model: u64) -> Option<[Vec3; 2]> {
    let [with, without] = [with, without].map(|car| crate::items::dress(catalogue, car));
    let flares = with.flares.filter(|_| without.flares.is_none());
    let alone = |piece: Option<&(Panel, crate::body::Side, [f32; 3])>| Dress {
        pieces: piece.cloned().into_iter().collect(),
        flares: flares.filter(|_| piece.is_none()),
        ..with.clone()
    };
    let model = crate::body::Model::get(model)?;
    let gone =
        |piece: &&(Panel, crate::body::Side, [f32; 3])| without.get(piece.0, piece.1).is_none();
    match with.pieces.iter().find(gone) {
        Some(piece) => model.panel_bounds(&alone(Some(piece))),
        None => flares.and_then(|_| model.panel_bounds(&alone(None))),
    }
}

/// `car` with what's over the part at `path` off: the lids over the bay and what's under them, a
/// wheel over what's behind it.
pub fn uncovered(catalogue: &Catalogue, car: &Item, path: &[u8]) -> Item {
    let Some(slot) = slot_at(catalogue, car, path) else {
        return car.clone();
    };
    if matches!(
        slot.craft,
        Craft::Body | Craft::Welding | Craft::Interior | Craft::Electronics | Craft::Wheels
    ) {
        return car.clone();
    }
    let mut car = crate::geometry::view::opened(catalogue, car);
    if let Some(corner) = crate::items::corner_of(catalogue, &car, path) {
        let slots = &car.def(catalogue).slots;
        let knuckle = (slots.iter().enumerate())
            .filter(|(_, slot)| slot.kind == Kind::Knuckle)
            .nth(corner);
        if let Some((at, _)) = knuckle
            && let Some(knuckle) = &mut car.slots[at]
            && let Some(wheel) = crate::fitting::path_of(catalogue, knuckle, Kind::Wheel)
            && let Some((&last, hub)) = wheel.split_last()
            && let Some(hub) = item_mut(knuckle, hub)
        {
            hub.slots[usize::from(last)] = None;
        }
    }
    car
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;

    /// Every place on every factory car whose part is drawn is found on the car, a wheel's at its
    /// corner; the exhaust runs on from the engine to the tail, shafts and bars from side to side.
    #[test]
    fn the_parts_are_found_where_they_are() {
        let catalogue = crate::catalogue::builtin();
        for trim in &catalogue.trims {
            let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
            let looks = Looks::of(&setup);
            let motion = crate::scene::at_rest(&looks);
            let body = &setup.build.chassis().body;
            // (Wheels stand clear of a narrow body.)
            let track = crate::items::track(&catalogue, &trim.car);
            let wide = track[0].max(track[1]).max(body.width);
            let half = Vec3::new(wide / 2.0 + 0.3, 2.0, body.length / 2.0 + 0.5);
            let slots = &trim.car.def(&catalogue).slots;
            let find = |kind: Kind| {
                let path = crate::fitting::path_of(&catalogue, &trim.car, kind)?;
                let there = item_at(&trim.car, &path)?;
                (!there.def(&catalogue).absent).then_some(())?;
                Some(of(&looks, &motion, &path))
            };
            for (at, slot) in slots.iter().enumerate() {
                let Some(spot) = of(&looks, &motion, &[at as u8]) else {
                    let unseen = matches!(slot.craft, Craft::Electronics | Craft::Interior)
                        || matches!(
                            slot.kind,
                            Kind::Bushings | Kind::BrakeValve | Kind::BrakeDucts | Kind::Tunnel
                        )
                        || trim.car.slots[at].is_none()
                        || slot.kind == Kind::EnginePart(crate::catalogue::DIVERTER);
                    assert!(unseen, "{}: {}", trim.id, slot.name);
                    continue;
                };
                let inside = spot.middle.abs().cmple(half).all();
                assert!(inside, "{}: {} is at {}", trim.id, slot.name, spot.middle);
                assert!(
                    (0.02..3.5).contains(&spot.reach),
                    "{}: {}",
                    trim.id,
                    slot.name
                );
            }
            let engine = find(Kind::LongBlock).flatten().expect("an engine");
            let wheel = find(Kind::Wheel).flatten().expect("a wheel").middle;
            assert!(wheel.x < 0.0 && wheel.z < 0.0, "{}: {wheel}", trim.id);
            for kind in [
                Kind::Piping(Stage::Front),
                Kind::DriveShafts,
                Kind::PropShaft,
                Kind::AntiRollBar,
            ] {
                let Some(spot) = find(kind) else { continue };
                // (A live axle's shafts are in it.)
                let route = spot.and_then(|spot| spot.route);
                let Some(route) = route else {
                    assert_eq!(kind, Kind::DriveShafts, "{}", trim.id);
                    continue;
                };
                assert!(
                    (0.2..14.0).contains(&route.length()),
                    "{} {kind:?}",
                    trim.id
                );
                assert!(
                    (0.005..0.08).contains(&route.radius),
                    "{} {kind:?}",
                    trim.id
                );
                if kind == Kind::Piping(Stage::Front) {
                    let first = route.lines[0][0];
                    let tail = find(Kind::Piping(Stage::Tail)).flatten().unwrap();
                    let last = *tail.route.unwrap().lines[0].last().unwrap();
                    let near = first.distance(engine.middle) < 1.2;
                    assert!(near, "{}: {first} by {}", trim.id, engine.middle);
                    assert!(last.z > first.z, "{}", trim.id);
                }
            }
        }
    }
}
