//! How a player says what's made of tube for their car (`physics::tubes`), without a coordinate: a plan
//! with a few figures to turn, and the shape that comes of it. A header's is worked out from where the
//! engine's ports are (`HeaderPlan`), a pipe's (`PipePlan`) runs from what's before its place to what's
//! after it, along the bends the server found a way for (`routing`). The game works out the shapes as
//! the player turns the figures; the server only ever sees shapes.

use bevy::prelude::*;

use super::{Headers, at, frame, gathered_by, side};
use crate::catalogue::Catalogue;
use crate::chassis::Chassis;
use crate::geometry::Pose;
use crate::items::{Item, Kind};
use crate::net::wire::{fields, tagged};
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::exhaust::{Boss, End, Opening, Pipe, Piping, Stage};
use crate::physics::tubes::{Metal, Shape};

/// How far straight on a pipe goes from what's before it and to what's after it (mm).
const LEAD: f32 = 60.0;
/// The same of an intake's, whose couplers may be right after a bend.
const AIR_LEAD: f32 = 35.0;
/// How far a primary goes straight out of its port at least, how high over the collector they come
/// together, and how long the collector is (mm).
const OUT: f32 = 35.0;
const TOGETHER: f32 = 60.0;
const COLLECTOR: f32 = 80.0;

/// A tube from one place to another (mm, in the body's design frame), bent at `bends`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tube {
    /// The ends it goes onto, as they are on the parts there.
    pub from: Opening,
    pub to: Opening,
    pub bends: Vec<[f32; 3]>,
}

/// What goes into a place of the exhaust: a tube, or two side by side, or one with another running into
/// it or out of it.
#[derive(Clone, Debug, PartialEq)]
pub struct PipePlan {
    pub tubes: Vec<Tube>,
    /// Two tubes are one from (or, `parts`, up to) this bend of the first on.
    pub joins: Option<Joins>,
    /// How wide inside (mm).
    pub bore: f32,
    pub lambda: bool,
    pub egt: bool,
    /// A flange for a diverter valve, with the charge air's sensor's boss by it.
    pub valve: bool,
    pub metal: Metal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joins {
    pub bend: u8,
    /// One goes out into two, not two into one.
    pub parts: bool,
}

/// Where a pipe on `end` first bends (mm).
pub fn led(end: &Opening) -> Vec3 {
    let lead = match end.end {
        End::Coupler | End::Clip | End::Mouth => AIR_LEAD,
        _ => LEAD,
    };
    Vec3::from(end.at) + Vec3::from(end.to) * lead
}

impl Tube {
    /// Its way with its leads.
    pub fn path(&self) -> Vec<[f32; 3]> {
        let lead = |end: &Opening| led(end).to_array();
        let mut path = vec![self.from.at, lead(&self.from)];
        path.extend(&self.bends);
        path.extend([lead(&self.to), self.to.at]);
        path
    }
}

impl PipePlan {
    pub fn shape(&self) -> Shape {
        let mut pipes: Vec<Pipe> = Vec::new();
        let pipe = |path: &[[f32; 3]], bore: [f32; 2], ends: [End; 2]| Pipe {
            path: path.to_vec(),
            bore,
            ends,
            shell: None,
            bosses: Vec::new(),
        };
        // (A tip's as wide as the tube.)
        let wide = |end: &Opening| match end.end {
            End::Tip => self.bore,
            _ => end.bore,
        };
        let main = self.tubes.first().map(Tube::path).unwrap_or_default();
        // (Its bends follow its first two points.)
        let joint = self.joins.map(|joins| usize::from(joins.bend) + 2);
        for (n, tube) in self.tubes.iter().enumerate() {
            let mut path = tube.path();
            // The second goes only as far as the first's bend, or starts there.
            let (mut head, mut tail) = (true, true);
            if let (1, Some(joins), Some(at)) =
                (n, self.joins, joint.and_then(|joint| main.get(joint)))
            {
                if joins.parts {
                    path.splice(..2, [*at]);
                    head = false;
                } else {
                    path.truncate(path.len() - 2);
                    path.push(*at);
                    tail = false;
                }
            }
            let last = path.len() - 1;
            let mut from = 0;
            if head {
                pipes.push(pipe(
                    &path[..2],
                    [wide(&tube.from), self.bore],
                    [tube.from.end, End::Weld],
                ));
                from = 1;
            }
            let to = if tail { last - 1 } else { last };
            // (Two pipes, where another is welded on between.)
            let cut = joint.filter(|&joint| n == 0 && (from + 1..to).contains(&joint));
            for (a, b) in match cut {
                Some(cut) => vec![(from, cut), (cut, to)],
                None => vec![(from, to)],
            } {
                pipes.push(pipe(&path[a..=b], [self.bore; 2], [End::Weld; 2]));
            }
            if tail {
                pipes.push(pipe(
                    &path[last - 1..],
                    [self.bore, wide(&tube.to)],
                    [End::Weld, tube.to.end],
                ));
            }
        }
        // (The bosses on the first tube's first stretch, one after the other.)
        if let Some(first) = pipes.get_mut(1) {
            let bosses = [
                (self.lambda, Boss::Lambda, 0.7),
                (self.egt, Boss::Egt, 0.3),
                (self.valve, Boss::Valve, 0.5),
                (self.valve, Boss::AirTemperature, 0.8),
            ];
            first.bosses = (bosses.into_iter())
                .filter_map(|(there, boss, at)| there.then_some((boss, at)))
                .collect();
        }
        let part = Piping { pipes };
        let metal = self.metal;
        Shape { part, metal }
    }

    /// How many bends one can move.
    pub fn bends(&self) -> usize {
        self.tubes.iter().map(|tube| tube.bends.len()).sum()
    }

    /// The `n`th of them, the first tube's first.
    pub fn bend_mut(&mut self, n: usize) -> Option<&mut [f32; 3]> {
        self.tubes
            .iter_mut()
            .flat_map(|tube| &mut tube.bends)
            .nth(n)
    }

    /// Whether the server could have laid it (what a game reads).
    fn sound(&self) -> bool {
        let fine = |at: &[f32; 3]| at.iter().all(|mm| mm.abs() <= 5000.0);
        (1..=2).contains(&self.tubes.len())
            && (self.tubes.iter()).all(|tube| {
                tube.bends.len() <= 12
                    && tube.bends.iter().all(fine)
                    && [tube.from, tube.to]
                        .iter()
                        .all(|end| fine(&end.at) && fine(&end.to))
            })
            && (15.0..=200.0).contains(&self.bore)
    }
}

/// What's to be laid: a pipe for a place of the exhaust (the car's slot), or a header (none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    pub place: Option<u8>,
    /// How wide inside, and a header's primaries' length (mm; 0: as it's usual there).
    pub bore: f32,
    pub length: f32,
}

/// What the server found.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Pipe(PipePlan),
    Header(HeaderPlan),
}

impl Plan {
    pub fn shape(&self) -> Shape {
        match self {
            Plan::Pipe(plan) => plan.shape(),
            Plan::Header(plan) => plan.shape(),
        }
    }
}

/// A header: a primary from each port to the collector of its bank (all in the engine's frame, mm).
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderPlan {
    /// Each bank's ports, and where its collector ends as it's proposed.
    pub banks: Vec<(Vec<Opening>, Opening)>,
    /// How far the collectors are from there: along the crank (towards the engine's front), up, and out
    /// from the engine (mm).
    pub moved: [f32; 3],
    /// The primaries' length and how wide they and the collectors are inside (mm).
    pub length: f32,
    pub bore: f32,
    pub collector: f32,
    /// Which way the primaries go to be as long as they are, before they turn to the collector: so far
    /// down, and along the crank towards the engine's front, for each millimetre out from the engine.
    pub down: f32,
    pub along: f32,
    /// How far out over the collector they turn to it: 0 right over it, 1 as far out as they went.
    pub turn: f32,
    pub egt: bool,
    pub metal: Metal,
}

impl HeaderPlan {
    /// One for the engine of `car` as it is: as long and as wide as its factory's, its collectors where
    /// the front pipe that's there wants them, else where a bought one of tubes has them. None without
    /// an engine.
    pub fn proposed(
        catalogue: &Catalogue,
        chassis: &Chassis,
        car: &Item,
        hardware: &EngineHardware,
    ) -> Option<Self> {
        let side = side(catalogue, chassis, car, hardware)?;
        let back = side.placed.back();
        let own = hardware.exhaust.manifold;
        let inside = |at: Vec3, to: Vec3, bore: f32, end: End| Opening {
            at: (back.point(at) * 1000.0).to_array(),
            to: (back.axes * to).to_array(),
            bore,
            end,
        };
        // The ends in the car the front pipe (or the first part there is) takes gas in by.
        let next = super::parts(catalogue, car);
        let next = next.first().map(|(.., part)| *part);
        let inlets: Vec<Opening> = (next.iter().flat_map(|part| &part.pipes))
            .map(|pipe| pipe.end(0))
            .filter(|end| !matches!(end.end, End::Weld | End::Tip | End::Port))
            .collect();
        let (_, measured, cylinders) = gathered_by(catalogue, car, hardware)?;
        let tubes = Headers::of_tubes(side.banks.len() as u32);
        let gathered = tubes.gathered(&measured, &side.placed, cylinders);
        // (No wider than the tubes together, nor than what goes on it.)
        let bore = (own.primary_bore as f32).max(28.0);
        let wide = (bore * 1.5).round().clamp(40.0, 90.0);
        let banks: Vec<(Vec<Opening>, Opening)> = (gathered.iter())
            .map(|bank| {
                let ports = (bank.ports.iter())
                    .map(|port| inside(*port, bank.out, bore, End::Port))
                    .collect();
                // (Each takes the inlet nearest it, where there's one for every bank.)
                let near =
                    (inlets.iter().filter(|_| inlets.len() == gathered.len())).min_by(|a, b| {
                        let far = |end: &Opening| at(end.at).distance_squared(bank.end);
                        far(a).total_cmp(&far(b))
                    });
                let end = match near {
                    Some(end) => inside(at(end.at), -Vec3::from(end.to), end.bore, end.end),
                    None => inside(bank.end, Vec3::NEG_Y, wide, End::Flange),
                };
                (ports, end)
            })
            .collect();
        let collector = banks.first()?.1.bore;
        Some(Self {
            banks,
            moved: [0.0; 3],
            length: (own.primary_length * 1000.0).clamp(300.0, 1200.0),
            bore,
            collector,
            down: 0.4,
            along: 0.0,
            turn: 0.5,
            egt: false,
            metal: Metal::Stainless,
        })
    }

    pub fn shape(&self) -> Shape {
        let mut pipes = Vec::new();
        for (ports, end) in &self.banks {
            let out = (ports.iter().map(|port| Vec3::from(port.to))).sum::<Vec3>();
            // (Level: a flat engine's point down.)
            let level = Vec3::new(0.0, 0.0, out.z).normalize_or(Vec3::Z);
            let [along, up, away] = self.moved;
            let moved = Vec3::new(along, up, 0.0) + level * away;
            let there = Vec3::from(end.at) + moved;
            let gas = Vec3::from(end.to).normalize_or(Vec3::NEG_Y);
            let joint = there - gas * COLLECTOR;
            for port in ports {
                let path = self.primary(Vec3::from(port.at), Vec3::from(port.to), joint, gas);
                pipes.push(Pipe {
                    path: path.into_iter().map(|p| p.to_array()).collect(),
                    bore: [self.bore; 2],
                    ends: [End::Port, End::Weld],
                    shell: None,
                    bosses: match self.egt && pipes.is_empty() {
                        true => vec![(Boss::Egt, 0.8)],
                        false => Vec::new(),
                    },
                });
            }
            pipes.push(Pipe {
                path: vec![joint.to_array(), there.to_array()],
                bore: [self.collector, self.collector],
                ends: [End::Weld, end.end],
                shell: None,
                bosses: vec![(Boss::Lambda, 0.5)],
            });
        }
        Shape {
            part: Piping { pipes },
            metal: self.metal,
        }
    }

    /// Whether it's one of an engine's (what's read).
    fn sound(&self) -> bool {
        let ends = self
            .banks
            .iter()
            .flat_map(|(ports, end)| ports.iter().chain([end]));
        let figures = [
            self.length,
            self.bore,
            self.collector,
            self.down,
            self.along,
            self.turn,
        ];
        (1..=2).contains(&self.banks.len())
            && self.banks.iter().all(|(ports, _)| ports.len() <= 8)
            && ends
                .flat_map(|end| end.at.into_iter().chain(end.to))
                .chain(self.moved)
                .chain(figures)
                .all(|mm| mm.abs() <= 5000.0)
    }

    /// The way of a primary from `port`, pointing `out`, to `joint`, where the gas goes on along `gas`:
    /// out as far as makes it as long as it's to be, if that's further than it has to go at least.
    fn primary(&self, port: Vec3, out: Vec3, joint: Vec3, gas: Vec3) -> Vec<Vec3> {
        let away = out.normalize_or(Vec3::Z) + Vec3::new(self.along, -self.down, 0.0);
        let away = away.normalize_or(Vec3::Z);
        let over = joint - gas * TOGETHER;
        let way = |far: f32| {
            let first = port + out.normalize_or(Vec3::Z) * OUT;
            let corner = first + away * far;
            // (Back over the collector as far out as it went.)
            let turn = over + (corner - over).reject_from(gas) * self.turn;
            vec![port, first, corner, turn, over, joint]
        };
        let long = |path: &[Vec3]| path.windows(2).map(|p| p[0].distance(p[1])).sum::<f32>();
        let (mut near, mut far) = (10.0, 1500.0);
        if long(&way(near)) < self.length {
            for _ in 0..24 {
                let middle = (near + far) / 2.0;
                match long(&way(middle)) < self.length {
                    true => near = middle,
                    false => far = middle,
                }
            }
        }
        // (No stub shorter than is bent.)
        let mut path: Vec<Vec3> = Vec::new();
        for point in way(near) {
            if path.last().is_none_or(|last| last.distance(point) >= 8.0) {
                path.push(point);
            }
        }
        if let Some(last) = path.last_mut() {
            *last = joint;
        }
        path
    }
}

/// The ends on `car` that a pipe in the place of `stage` goes between: those gas comes out of before
/// it, and those it goes into after it (none: into the open, at the bumper). `Err`: why there's
/// nothing to start from.
pub fn ends(
    catalogue: &Catalogue,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
    stage: Stage,
) -> Result<(Vec<Opening>, Vec<Opening>), String> {
    if stage.takes_air() {
        return crate::geometry::intake::ends(catalogue, chassis, car, hardware, stage);
    }
    let parts = super::parts(catalogue, car);
    let before = parts.iter().rev().find(|(at, ..)| *at < stage);
    let after = parts.iter().find(|(at, ..)| *at > stage);
    let of = |part: &Piping, n: usize| -> Vec<Opening> {
        (part.pipes.iter().map(|pipe| pipe.end(n)))
            .filter(|end| !matches!(end.end, End::Weld | End::Tip | End::Port))
            .collect()
    };
    let from = match before {
        Some((.., part)) => of(part, 1),
        None => super::outlets(catalogue, chassis, car, hardware),
    };
    if car.find(catalogue, Kind::LongBlock).is_none() && before.is_none() {
        return Err("There's no engine for it to start from".into());
    }
    if from.iter().any(|end| end.end == End::Port) {
        return Err("The engine needs a header or a manifold first".into());
    }
    if from.is_empty() {
        return Err("What's before it lets no gas out it could take".into());
    }
    Ok((from, after.map_or(Vec::new(), |(.., part)| of(part, 0))))
}

/// The engine of `car` in its frame: where a header made for it is drawn.
pub fn engine_pose(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Option<Pose> {
    let (bay, holder) = super::bay_of(catalogue, chassis, car);
    let block = holder.find(catalogue, Kind::LongBlock)?;
    let crate::items::Does::Block { family, .. } = block.def(catalogue).does else {
        return None;
    };
    let seat = chassis.engine_seat(bay, family, &catalogue.families[family]);
    Some(frame(&chassis.body, &chassis.wheels(), bay, seat))
}

fields!(Wanted { place, bore, length } check |wanted| {
    [wanted.bore, wanted.length].iter().all(|mm| (0.0..=5000.0).contains(mm))
});
tagged!(Plan {
    0 => Pipe(plan),
    1 => Header(plan),
});
fields!(Tube { from, to, bends });
fields!(Joins { bend, parts });
fields!(HeaderPlan {
    banks,
    moved,
    length,
    bore,
    collector,
    down,
    along,
    turn,
    egt,
    metal
} check |plan| plan.sound());
fields!(PipePlan {
    tubes,
    joins,
    bore,
    lambda,
    egt,
    valve,
    metal
} check |plan| plan.sound());

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::items::Does;
    use crate::physics::engine::parts::{Fitted, Header};

    /// `car` with the header `shape` in place of its manifold.
    pub fn with_header(catalogue: &Catalogue, car: &Item, shape: Shape) -> Item {
        let mut car = car.clone();
        let block = car.find(catalogue, Kind::LongBlock).unwrap();
        let Does::Block { family, .. } = block.def(catalogue).does else {
            unreachable!()
        };
        let def = (catalogue.defs.iter())
            .position(|def| def.does == Does::MadeHeader { family })
            .unwrap();
        let path = crate::fitting::path_of(catalogue, &car, Kind::Manifold).unwrap();
        let at = crate::fitting::item_mut(&mut car, &path).unwrap();
        *at = Item::made(catalogue, def, shape);
        car
    }

    /// The header proposed for every factory engine is one, starts on its ports, meets the front pipe
    /// that's there, and comes to what was asked for; the car with it is saved and sent as it is.
    #[test]
    fn a_header_is_proposed_for_every_engine() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
            let hardware = setup.engine.parts.hardware();
            let chassis = setup.build.chassis();
            let plan = HeaderPlan::proposed(&catalogue, chassis, &trim.car, &hardware).unwrap();
            let shape = plan.shape();
            assert!(
                shape.is_header(hardware.cylinders as usize),
                "{}: {shape:?}",
                trim.id
            );
            let made = shape.gathers();
            assert!((made.bore as f32 - plan.bore).abs() < 0.01);
            assert!(
                made.length * 1000.0 > plan.length - 2.0,
                "{}: {made:?}",
                trim.id
            );
            let long = plan.length;
            assert!(
                made.length * 1000.0 < long.max(700.0) + 2.0,
                "{}: {made:?} for {long}",
                trim.id
            );
            let car = with_header(&catalogue, &trim.car, shape.clone());
            let with = CarSetup::looked_at(&catalogue, &car, &[]).unwrap();
            assert_eq!(with.engine.parts.fitted, Fitted::Whole, "{}", trim.id);
            assert!(matches!(with.engine.parts.header, Header::Made(_)));
            let line = with.engine.parts.exhaust.as_ref().unwrap();
            println!(
                "{}: {:.0} mm × {:.1} mm, {:.1} kg, open {:.2}, {:?}",
                trim.id,
                made.length * 1000.0,
                made.bore,
                shape.mass(),
                line.open,
                (crate::geometry::fit::check(&catalogue, &car).iter())
                    .map(|hit| hit.says())
                    .collect::<Vec<_>>()
            );
            // (A turbo's outlet is another flange than a header's.)
            if hardware.turbo.is_none() {
                assert_eq!(line.open, 0.0, "{}: {:?}", trim.id, line.gaps);
            }
            assert!(
                crate::geometry::exhaust::off_its_ports(
                    &catalogue,
                    chassis,
                    &car,
                    &with.engine.parts.hardware()
                )
                .is_none()
            );
            // Saved, sent, and as others have it.
            let sent = crate::net::wire::encode(&car);
            let read = crate::net::wire::decode_with::<Item>(&sent, Some(&catalogue));
            assert_eq!(read.as_ref(), Some(&car));
            assert_eq!(Shape::parse(&shape.text()).as_ref(), Some(&shape));
            let spec = crate::spec::CarSpec::of(&with);
            let new = crate::car::Car::new(with.clone(), Vec3::ZERO, Quat::IDENTITY);
            let condition = crate::saved::Condition::of(&new);
            let text = crate::saved::write(&catalogue, &spec, &condition);
            let (read, _) = crate::saved::read(&catalogue, &text).unwrap();
            // (Just the header: a turbo's car has a valve left that does nothing, read as none.)
            let header = |car: &Item| car.find(&catalogue, Kind::Manifold).cloned();
            assert_eq!(header(&read.car), header(&car), "{}", trim.id);
            assert!(header(&car).is_some_and(|header| header.shape.is_some()));
            let mut seen = car.clone();
            seen.reduce_shapes();
            assert!(seen.fine(&catalogue), "{}", trim.id);
        }
    }

    /// A shape no one makes isn't a car's, whatever a game sends.
    #[test]
    fn made_parts_have_shapes_that_can_be() {
        let catalogue = builtin();
        let trim = &catalogue.trims[0];
        let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
        let hardware = setup.engine.parts.hardware();
        let plan =
            HeaderPlan::proposed(&catalogue, setup.build.chassis(), &trim.car, &hardware).unwrap();
        let read = |change: &dyn Fn(&mut Shape)| {
            let mut shape = plan.shape();
            change(&mut shape);
            let car = with_header(&catalogue, &trim.car, shape);
            let sent = crate::net::wire::encode(&car);
            crate::net::wire::decode_with::<Item>(&sent, Some(&catalogue)).is_some()
        };
        assert!(read(&|_| {}));
        assert!(!read(&|shape| shape.part.pipes[0].path[1][0] = f32::NAN));
        assert!(!read(&|shape| shape.part.pipes[0].path[1][0] = 1e9));
        assert!(!read(&|shape| shape.part.pipes[0].bore = [f32::INFINITY; 2]));
        assert!(!read(&|shape| shape.part.pipes.clear()));
        assert!(!read(&|shape| {
            shape.part.pipes.remove(0);
        }));
        assert!(!read(&|shape| shape.part.pipes[0].path.truncate(1)));
        assert!(!read(
            &|shape| shape.part.pipes[0].path = vec![[0.0, 0.0, 0.0]; 2000]
        ));
        assert!(!read(&|shape| shape.part.pipes[4].bosses.clear()));
        // One without its shape is none, nor is any other part with one.
        let mut car = with_header(&catalogue, &trim.car, plan.shape());
        let path = crate::fitting::path_of(&catalogue, &car, Kind::Manifold).unwrap();
        crate::fitting::item_mut(&mut car, &path).unwrap().shape = None;
        assert!(!car.fine(&catalogue));
        let mut car = trim.car.clone();
        car.shape = Some(Box::new(plan.shape()));
        assert!(!car.fine(&catalogue));
    }
}
