//! Where a car's exhaust runs: the engine's outlets, of its manifold's and its turbos' figures, and
//! the parts after them as they're laid in the body (`physics::exhaust`). What a car's engine runs
//! with (`items::Item::resolve`), what's drawn (`mechanicals`, `garage::spot`) and the server's check
//! (`fit`) all go by these.

use bevy::prelude::*;

use super::engine::{Measured, frame};
use super::shafts::bay_of;
use super::{Pose, Solid};
use crate::catalogue::Catalogue;
use crate::chassis::Chassis;
use crate::items::{Does, Item, Kind};
use crate::physics::engine::families::{Family, ManifoldDef};
use crate::physics::engine::hardware::{EngineHardware, Made, Manifold};
use crate::physics::engine::ports::exhaust_bore;
#[cfg(any(test, server))]
use crate::physics::exhaust::Boss;
use crate::physics::exhaust::{End, Inside, Line, Opening, Pipe, Piping, Stage, WALL, reduce};
use crate::physics::tubes::Shape;

/// A turbo's turbine snail's radius over its turbine wheel's diameter, and its outlet's bore.
const SNAIL: f32 = 1.465;
const OUTLET: f32 = 1.25;
/// How far under the middle of the snail its outlet's flange is, past its radius (m).
const UNDER_SNAIL: f32 = 0.01;
/// How far a made header's primary may be from its port for its flange to go on (m).
#[cfg(any(test, server))]
const ON_PORT: f32 = 0.012;
/// What a made header is called.
pub const HEADER: &str = "header";
/// How far an inline engine's collector (or a cast manifold's turbo, unless it says otherwise) is from
/// its middle (by the block's length), and from its head (m): between a transverse one's drive shaft
/// and the steering rack.
pub const ASIDE: f32 = 0.2;
const PAST_THE_SHAFT: f32 = 0.118;

/// An exhaust manifold's shape: cast (a log with stubs) or bent of tubes, its primaries' length
/// against its family's usual ones, how many branches it gathers the cylinders into, and the turbos on
/// its mounts (their turbine snails' radius, m).
pub struct Headers {
    pub cast: bool,
    /// Cast in pairs (a cast 4-2-1).
    pub paired: bool,
    share: f32,
    /// How far a turbo on a cast inline one is from the engine's middle, as `ASIDE`.
    aside: f32,
    pub branches: u32,
    turbos: Vec<f32>,
}

/// A bank's exhaust side: its ports, rearmost first (an inline engine's from the gearbox's end), and
/// where its manifold ends.
pub struct Gathered {
    pub ports: Vec<Vec3>,
    /// How far along the crank each is (by the block's length).
    pub along: Vec<f32>,
    /// Its collector, or the middle of the turbine it feeds.
    pub end: Vec3,
    /// That turbine's snail's radius (m).
    pub turbine: Option<f32>,
    /// Which way its ports point.
    pub out: Vec3,
    /// The other bank's gas comes out there too, so it has no way out of its own.
    pub crosses: bool,
}

impl Headers {
    /// The `manifold` of `family` with `turbos` on it, `aside` from the engine's middle, on an engine
    /// with `hardware`.
    pub fn of(
        family: &Family,
        (manifold, aside): (&Manifold, f32),
        turbos: usize,
        hardware: &EngineHardware,
    ) -> Self {
        // (Each snail as big as its turbine wheel.)
        let snail = (hardware.turbo).map(|turbo| SNAIL * turbo.turbine.diameter);
        Self {
            cast: manifold.made != Made::Tubes,
            paired: manifold.made == Made::CastPaired,
            share: manifold.primary_length / family.primaries,
            aside,
            branches: manifold.branches,
            turbos: snail.map_or(Vec::new(), |snail| vec![snail; turbos]),
        }
    }

    /// Tubes on an engine of `family` with `banks` of cylinders, each bank's gathered alone, no turbo.
    fn of_tubes(banks: u32) -> Self {
        Self {
            cast: false,
            paired: false,
            share: 1.0,
            aside: ASIDE,
            branches: banks.max(2),
            turbos: Vec::new(),
        }
    }

    pub fn short(&self) -> bool {
        self.share < 0.8
    }

    pub fn long(&self) -> bool {
        self.share > 1.2
    }

    pub fn turbo(&self) -> Option<f32> {
        self.turbos.first().copied()
    }

    /// Each bank's (as `Measured::banks` has them) of an engine of `cylinders`, `measured` and
    /// `placed` in its car.
    pub fn gathered(&self, measured: &Measured, placed: &Pose, cylinders: usize) -> Vec<Gathered> {
        let banks = measured.banks();
        match banks.len() {
            1 => vec![self.inline(measured, placed, cylinders)],
            _ => (banks.iter())
                .map(|bank| self.bank(measured, placed, bank, cylinders))
                .collect(),
        }
    }

    /// A V's or a flat engine's `bank`.
    fn bank(&self, measured: &Measured, placed: &Pose, bank: &Pose, cylinders: usize) -> Gathered {
        let along = measured.length;
        let [head_wide, head_high] = measured.sizes.head;
        let crank = placed.axes.x_axis;
        let to = |u: f32, up: f32, w: f32| placed.point(Vec3::new(u * along, up, w));
        let per_bank = cylinders.div_ceil(2);
        let side = bank.axes.y_axis.z.signum();
        // A flat engine's exhausts are under its heads.
        let flat = bank.axes.z_axis.y < -0.9;
        let outward = placed.axes * bank.axes.z_axis;
        // (The banks are offset by a rod's width along the crank.)
        let cylinder = |j: usize| ((j as f32 + 0.5) / per_bank as f32 - 0.5) * 0.86 + side * 0.02;
        let us: Vec<f32> = (0..per_bank).map(cylinder).collect();
        let (up, out) = (measured.deck + 0.2 * head_high, head_wide / 2.0);
        let ports: Vec<Vec3> = (us.iter())
            .map(|u| placed.point(bank.point(Vec3::new(0.0, up, out))) + crank * (u * along))
            .collect();
        let beside = side * if flat { 0.6 } else { 1.0 } * measured.half_width();
        let low = if flat {
            -0.8 * measured.sizes.sump
        } else {
            -0.04
        };
        // The 10-into-1's: the far (left) bank's gathered behind the engine and crossing over to the
        // right bank's collector, where its one turbo sits.
        let crossover = self.branches == 1;
        let turbine = self.turbo().filter(|_| !crossover || side > 0.0);
        let end = if self.cast {
            // Out of the log's rear end down to the collector, or into the turbine on its flange,
            // low and outboard.
            match turbine {
                // (Beside a flat engine, not under it, up against its head's corner.)
                Some(radius) if flat => {
                    to(-0.25, -0.1, side * (measured.half_width() - 0.057 + radius))
                }
                Some(radius) => {
                    let rear = ports[0] + outward * 0.045 - crank * 0.05;
                    rear + outward * (0.04 + radius) - Vec3::Y * 0.05
                }
                None => to(-0.38, low, beside),
            }
        } else {
            // Tubes: into a collector behind the bank, lower and further back the longer they are;
            // the 10-into-1's high, by the bulkhead.
            let collector = if crossover {
                to(-0.42, 0.08, 1.05 * beside)
            } else if self.long() {
                to(-0.52, low - 0.02, 0.9 * beside)
            } else if self.short() {
                to(-0.3, low + 0.04, beside)
            } else {
                to(-0.32, low, beside)
            };
            match turbine {
                Some(radius) => collector + Vec3::Y * 0.02 + outward * (radius * 0.5),
                None => collector,
            }
        };
        Gathered {
            ports,
            along: us,
            end,
            turbine,
            out: outward,
            crosses: crossover && !self.cast && side < 0.0,
        }
    }

    fn inline(&self, measured: &Measured, placed: &Pose, cylinders: usize) -> Gathered {
        let along = measured.length;
        let [head_wide, head_high] = measured.sizes.head;
        let deck = measured.deck;
        let beside = |u: f32, up: f32, out: f32| {
            placed.point(Vec3::new(u * along, up, head_wide / 2.0 + out))
        };
        let us: Vec<f32> = (0..cylinders)
            .map(|k| ((k as f32 + 0.5) / cylinders as f32 - 0.5) * 0.82)
            .collect();
        let ports = (us.iter())
            .map(|&u| beside(u, deck + 0.25 * head_high, 0.0))
            .collect();
        let turbine = self.turbo();
        // Off the engine's middle, clear of its mount there: across the car away from the gearbox (and
        // out past the drive shaft under it), along it towards the gearbox.
        let across = placed.axes.x_axis.x.abs() > 0.5;
        let place = |aside: f32| if across { aside } else { -aside };
        let u = place(ASIDE);
        let end = if self.paired && cylinders == 4 && turbine.is_none() {
            beside(u, -0.04, PAST_THE_SHAFT)
        } else if self.cast {
            match turbine {
                Some(radius) => beside(place(self.aside), deck, 0.04 + radius) - Vec3::Y * 0.02,
                None => beside(u, 0.02, PAST_THE_SHAFT),
            }
        } else {
            // Tubes: into a collector the lower the longer they are.
            let drop = if self.short() {
                0.1
            } else if self.long() {
                -0.08
            } else {
                0.02
            };
            beside(u, drop, PAST_THE_SHAFT) + turbine.map_or(Vec3::ZERO, |_| Vec3::Y * 0.05)
        };
        Gathered {
            ports,
            along: us,
            end,
            turbine,
            out: placed.axes.z_axis,
            crosses: false,
        }
    }
}

/// The turbine's outlet of a turbo with its snail's middle at `at`.
pub fn under_turbine(at: Vec3, radius: f32) -> Vec3 {
    at - Vec3::Y * (radius + UNDER_SNAIL)
}

/// What an engine's gas is gathered in, in its car: its manifold as a part and as it's made (none:
/// its ports are open), or the header made for it; each bank's side; and where the engine is.
pub(super) struct Side<'a> {
    manifold: Option<(&'a Item, &'a ManifoldDef)>,
    header: Option<(&'a Item, &'a Shape)>,
    pub(super) placed: Pose,
    pub(super) banks: Vec<Gathered>,
    pub(super) measured: Measured,
}

/// The exhaust side of the engine of `car`, whose engine comes to `hardware`. None without an engine.
pub(super) fn side<'a>(
    catalogue: &'a Catalogue,
    chassis: &'a Chassis,
    car: &'a Item,
    hardware: &EngineHardware,
) -> Option<Side<'a>> {
    let (bay, holder) = bay_of(catalogue, chassis, car);
    let block = holder.find(catalogue, Kind::LongBlock)?;
    let Does::Block { family: f, .. } = block.def(catalogue).does else {
        return None;
    };
    let family = &catalogue.families[f];
    let manifold = block.find(catalogue, Kind::Manifold).and_then(|item| {
        let Does::Manifold { manifold, .. } = item.def(catalogue).does else {
            return None;
        };
        Some((item, family.manifolds.get(manifold)?))
    });
    let turbos = manifold.map_or(0, |(item, _)| item.fitted(catalogue, Kind::Turbo).count());
    let aside = manifold.map_or(ASIDE, |(_, made)| made.aside);
    let made = (&hardware.exhaust.manifold, aside);
    let headers = Headers::of(family, made, turbos, hardware);
    let measured = Measured::of(family, hardware);
    let seat = chassis.engine_seat(bay, f, family);
    let placed = frame(&chassis.body, &chassis.wheels(), bay, seat);
    let cylinders = hardware.cylinders.max(1) as usize;
    let banks = headers.gathered(&measured, &placed, cylinders);
    let header = (block.find(catalogue, Kind::Manifold))
        .and_then(|item| Some((item, item.header(catalogue)?)));
    Some(Side {
        manifold,
        header,
        placed,
        banks,
        measured,
    })
}

/// A header's `shape` with its engine at `placed`: its pipes in the body's design frame.
pub fn carried(shape: &Shape, placed: &Pose) -> Piping {
    let mut part = shape.part.clone();
    for point in part.pipes.iter_mut().flat_map(|pipe| &mut pipe.path) {
        *point = (placed.point(at(*point)) * 1000.0).to_array();
    }
    part
}

/// The header made for the engine of `car`, if it has one, where its pipes are in the car.
pub fn header<'a>(
    catalogue: &'a Catalogue,
    chassis: &'a Chassis,
    car: &'a Item,
    hardware: &EngineHardware,
) -> Option<(&'a Item, Piping)> {
    let side = side(catalogue, chassis, car, hardware)?;
    let (item, shape) = side.header?;
    Some((item, carried(shape, &side.placed)))
}

/// How far the primaries of a header made for the engine of `car` are from its ports, where that's
/// too far to bolt it on (m): it's made for another engine of the family. With the worst's two places.
#[cfg(any(test, server))]
pub fn off_its_ports<'a>(
    catalogue: &'a Catalogue,
    chassis: &'a Chassis,
    car: &'a Item,
    hardware: &EngineHardware,
) -> Option<(&'a Item, f32, [Vec3; 2])> {
    let side = side(catalogue, chassis, car, hardware)?;
    let (item, shape) = side.header?;
    let ports: Vec<Vec3> = side
        .banks
        .iter()
        .flat_map(|bank| bank.ports.clone())
        .collect();
    let far = (shape.ports().iter())
        .map(|made| {
            let made = side.placed.point(at(made.at));
            let near = (ports.iter()).min_by(|a, b| {
                a.distance_squared(made)
                    .total_cmp(&b.distance_squared(made))
            });
            let near = near.copied().unwrap_or(made);
            (made.distance(near), [made, near])
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    (far.0 > ON_PORT).then_some((item, far.0, far.1))
}

/// Where the engine of `car` lets its gas out: its manifold's flanges, or its turbines', or its open
/// ports. None without an engine. `hardware`: what its engine comes to.
pub fn outlets(
    catalogue: &Catalogue,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
) -> Vec<Opening> {
    let Some(side) = side(catalogue, chassis, car, hardware) else {
        return Vec::new();
    };
    if let Some((_, header)) = side.header {
        let laid = carried(header, &side.placed);
        let out = laid.pipes.iter().filter(|pipe| pipe.ends[1] != End::Weld);
        return out.map(|pipe| pipe.end(1)).collect();
    }
    let Some((_, made)) = side.manifold else {
        let bore = exhaust_bore(hardware) as f32;
        let ports = (side.banks.iter()).flat_map(|bank| bank.ports.iter().map(|at| (at, bank.out)));
        return ports
            .map(|(at, out)| Opening {
                at: (*at * 1e3).to_array(),
                to: out.to_array(),
                bore,
                end: End::Port,
            })
            .collect();
    };
    let out = side.banks.iter().filter(|bank| !bank.crosses).map(|bank| {
        let (at, bore, end) = match (bank.turbine, &hardware.turbo) {
            (Some(radius), Some(turbo)) => (
                under_turbine(bank.end, radius),
                (OUTLET * turbo.turbine.diameter * 1e3).round(),
                End::VBand,
            ),
            _ => (bank.end, made.outlet, End::Flange),
        };
        Opening {
            at: (at * 1e3).to_array(),
            to: [0.0, -1.0, 0.0],
            bore,
            end,
        }
    });
    out.collect()
}

/// The room the engine's collectors and turbines take beyond its manifold's along the head, each of
/// which part and what it's called: what says whether long tubes go into a bay.
#[cfg(any(test, server))]
pub fn collectors<'a>(
    catalogue: &'a Catalogue,
    chassis: &'a Chassis,
    car: &'a Item,
    hardware: &EngineHardware,
) -> Vec<(&'a Item, &'static str, Solid)> {
    let Some(side) = side(catalogue, chassis, car, hardware) else {
        return Vec::new();
    };
    if let Some((item, shape)) = side.header {
        let laid = carried(shape, &side.placed);
        return laid
            .pipes
            .iter()
            .map(|pipe| (item, HEADER, solid(pipe)))
            .collect();
    }
    let Some((item, made)) = side.manifold else {
        return Vec::new();
    };
    let turbos: Vec<&Item> = item.fitted(catalogue, Kind::Turbo).collect();
    let mut turbos = turbos.into_iter();
    let mut out = Vec::new();
    for bank in side.banks.iter().filter(|bank| !bank.crosses) {
        let middle = bank.ports.iter().sum::<Vec3>() / bank.ports.len().max(1) as f32;
        match (bank.turbine, turbos.next()) {
            (Some(radius), Some(turbo)) => {
                let half = Vec3::new(0.0, 0.0, 0.6 * radius);
                out.push((
                    turbo,
                    "turbine housing",
                    Solid::Cylinder {
                        from: bank.end - half,
                        to: bank.end + half,
                        radius,
                    },
                ));
            }
            _ => out.push((
                item,
                "exhaust collector",
                Solid::Tube {
                    // (Its last stretch: the tubes to it are beside the head.)
                    path: vec![bank.end.lerp(middle, 0.4), bank.end],
                    radius: (made.outlet / 2.0 + WALL) / 1000.0,
                },
            )),
        }
    }
    out
}

/// The exhaust parts on `car`, front to back: each one's place, the slot it's in, the part.
pub fn parts<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
) -> Vec<(Stage, usize, &'a Item, &'a Piping)> {
    piping(catalogue, car, false)
}

/// The exhaust's parts on `car`, or (`air`) the intake's (`geometry::intake::parts`).
pub fn piping<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
    air: bool,
) -> Vec<(Stage, usize, &'a Item, &'a Piping)> {
    let slots = &car.def(catalogue).slots;
    let mut all: Vec<_> = (slots.iter().zip(&car.slots).enumerate())
        .filter_map(|(n, (slot, item))| {
            let (Kind::Piping(stage), Some(item)) = (slot.kind, item) else {
                return None;
            };
            if stage.takes_air() != air {
                return None;
            }
            Some((stage, n, item, item.piping(catalogue)?))
        })
        .collect();
    all.sort_by_key(|(stage, n, ..)| (*stage, *n));
    all
}

/// What the exhaust of `car` comes to (`physics::exhaust::reduce`), its parts by their places in
/// `parts`.
pub fn line(
    catalogue: &Catalogue,
    chassis: &Chassis,
    car: &Item,
    hardware: &EngineHardware,
) -> Option<Line> {
    let laid = parts(catalogue, car);
    let laid: Vec<&Piping> = laid.iter().map(|(.., part)| *part).collect();
    let line = reduce(&outlets(catalogue, chassis, car, hardware), &laid)?;
    let header = (car.find(catalogue, Kind::Manifold)).and_then(|item| item.header(catalogue));
    Some(match header {
        Some(header) => line.after(header.gathers().resistance),
        None => line,
    })
}

/// Where the exhaust of `car`, which comes to `line`, lets the gas out before its tips, and why: the
/// slot (of the car's) that's empty or holds the part that doesn't go on, the one of what's before the
/// gap where none is, and what to say there.
pub fn gaps(catalogue: &Catalogue, car: &Item, line: &Line) -> Vec<(Option<usize>, String)> {
    // (Its ports are each a gap of their own: said once, where the front pipe goes.)
    let manifold = |item: &Item| item.find(catalogue, Kind::Manifold).is_some();
    if line.gaps.iter().any(|gap| gap.after.is_none()) && !manifold(car) {
        let slots = &car.def(catalogue).slots;
        let front = (slots.iter()).position(|slot| slot.kind == Kind::Piping(Stage::Front));
        return vec![(front, OPEN_PORTS.into())];
    }
    let laid = parts(catalogue, car);
    let slots = &car.def(catalogue).slots;
    let said = line.gaps.iter().map(|gap| {
        let after = gap.after.and_then(|n| laid.get(n));
        let this = after.map_or("engine's outlet", |(stage, ..)| stage.name());
        let next = gap.next.and_then(|(n, why)| Some((laid.get(n)?, why)));
        // (The first empty place between the two is what's missing, unless they're meant to meet.)
        let from = after.map(|(stage, ..)| *stage);
        let to = next.map(|((stage, ..), _)| *stage);
        let missing = slots.iter().zip(&car.slots).position(|(slot, item)| {
            matches!(slot.kind, Kind::Piping(stage)
                if item.is_none()
                    && !stage.takes_air()
                    && from.is_none_or(|from| stage > from)
                    && to.is_none_or(|to| stage < to))
        });
        match (missing, next) {
            (Some(slot), _) => {
                let Kind::Piping(stage) = slots[slot].kind else {
                    unreachable!()
                };
                let says = format!("No {}: the exhaust is open there, and loud", stage.name());
                (Some(slot), says)
            }
            (None, Some(((stage, slot, ..), why))) => {
                let says = why.says(this, stage.name());
                (Some(*slot), format!("{says}. The exhaust is open there"))
            }
            (None, None) => (
                after.map(|(_, slot, ..)| *slot),
                format!("Nothing goes on after the {this}: the exhaust is open there"),
            ),
        }
    });
    said.collect()
}

/// What's said of an engine without an exhaust manifold.
pub const OPEN_PORTS: &str = "No exhaust manifold: the exhaust blows straight out of the engine's \
    ports into the engine bay, very loud, and the engine draws the hot air back in";

/// Where along an exhaust `mm` is (m).
pub fn at(mm: [f32; 3]) -> Vec3 {
    Vec3::from(mm) / 1000.0
}

/// The way `pipe` runs (m).
pub fn path(pipe: &Pipe) -> Vec<Vec3> {
    pipe.path.iter().map(|&mm| at(mm)).collect()
}

/// The ways `part`'s gas goes (m): its pipes that go on in one another as one.
pub fn runs(part: &Piping) -> Vec<Vec<Vec3>> {
    let mut runs: Vec<Vec<Vec3>> = Vec::new();
    for pipe in &part.pipes {
        let way = path(pipe);
        match runs.last_mut() {
            Some(run) if run.last() == way.first() => run.extend(&way[1..]),
            _ => runs.push(way),
        }
    }
    runs
}

/// How thick `pipe` is outside, in radius (m).
pub fn radius(pipe: &Pipe) -> f32 {
    (pipe.bore[0].max(pipe.bore[1]) / 2.0 + WALL) / 1000.0
}

/// The room `pipe` takes: its tube, or the body round it.
pub fn solid(pipe: &Pipe) -> Solid {
    let path = path(pipe);
    let Some(shell) = pipe.shell else {
        return Solid::Tube {
            path,
            radius: radius(pipe),
        };
    };
    let (from, to) = (path[0], path[path.len() - 1]);
    let [wide, high] = shell.size.map(|mm| mm / 1000.0);
    if wide == high {
        return Solid::Cylinder {
            from,
            to,
            radius: wide / 2.0,
        };
    }
    let middle = (from + to) / 2.0;
    let pose = Pose::new(middle, to - from, Vec3::Y).or(Pose::new(middle, to - from, Vec3::Z));
    let pose = pose.unwrap_or(Pose::HERE);
    Solid::Box {
        pose,
        size: Vec3::new(from.distance(to), high, wide),
    }
}

/// The points where `part` (of the `kind` it is) joins the next, its tips and its bosses, and the
/// room it takes, in the body's design frame, where it's laid.
#[cfg(any(test, server))]
pub fn geometry(part: &Piping, kind: Kind) -> super::Geometry {
    use super::Point;
    let Kind::Piping(stage) = kind else {
        return super::Geometry::default();
    };
    let mut made = super::Geometry::default();
    for pipe in &part.pipes {
        let run = path(pipe);
        let last = run.len() - 1;
        let ends = [
            (run[0], run[0] - run[1]),
            (run[last], run[last] - run[last - 1]),
        ];
        for ((end, bore), (at, to)) in pipe.ends.iter().zip(pipe.bore).zip(ends) {
            if *end != End::Weld {
                made.points.push(Point {
                    name: format!("{}, {bore:.0} mm", end.name()),
                    interface: None,
                    pose: Pose::new(at, to, Vec3::Y)
                        .or(Pose::new(at, to, Vec3::Z))
                        .unwrap_or(Pose::shifted(at)),
                    opening: None,
                });
            }
        }
        for (boss, along) in &pipe.bosses {
            made.points.push(Point {
                name: match boss {
                    Boss::Lambda => "lambda sensor's boss".into(),
                    Boss::Egt => "EGT probe's boss".into(),
                    Boss::AirTemperature => "charge air temperature sensor's boss".into(),
                    Boss::Boost => "boost hose's fitting".into(),
                    Boss::Valve => "diverter valve's flange".into(),
                },
                interface: None,
                pose: Pose::shifted(self::along(&run, *along).0),
                opening: None,
            });
        }
        made.shapes.push(super::Shape {
            name: name(stage, pipe).into(),
            solid: solid(pipe),
            margin: 0.0,
        });
    }
    made
}

/// Where a share `share` of the way along `path` is, and which way it goes there.
pub fn along(path: &[Vec3], share: f32) -> (Vec3, Vec3) {
    let long: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
    let mut left = share.clamp(0.0, 1.0) * long;
    for p in path.windows(2) {
        let far = p[0].distance(p[1]);
        if left <= far {
            return (
                p[0].lerp(p[1], left / far.max(1e-6)),
                (p[1] - p[0]).normalize_or(Vec3::Z),
            );
        }
        left -= far;
    }
    (path.last().copied().unwrap_or_default(), Vec3::Z)
}

/// What `pipe` is called, on a part of `stage`.
pub fn name(stage: Stage, pipe: &Pipe) -> &'static str {
    match pipe.shell.map(|shell| shell.is) {
        Some(Inside::Catalyst) => "catalyst",
        Some(Inside::Resonator) => "resonator",
        Some(Inside::Silencer) => "silencer",
        Some(Inside::Filter) if stage == Stage::Filter => match pipe.ends[0] {
            End::Mouth => "air filter",
            _ => "airbox",
        },
        Some(Inside::Filter) => "air filter",
        Some(Inside::Cooler) => "intercooler",
        None => match stage {
            // (A pipe of a catalyst's or a silencer's own.)
            Stage::Catalyst | Stage::Silencer => "exhaust pipe",
            Stage::Filter => "airbox's snorkel",
            stage => stage.name(),
        },
    }
}

/// The engine of `car` (which comes to `hardware`): its family, its rough shape, its cylinders.
fn gathered_by<'a>(
    catalogue: &'a Catalogue,
    car: &Item,
    hardware: &EngineHardware,
) -> Option<(&'a Family, Measured, usize)> {
    let block = car.find(catalogue, Kind::LongBlock)?;
    let Does::Block { family, .. } = block.def(catalogue).does else {
        return None;
    };
    let family = &catalogue.families[family];
    let measured = Measured::of(family, hardware);
    Some((family, measured, hardware.cylinders.max(1) as usize))
}

pub mod making;
#[cfg(any(test, server))]
pub mod routing;

/// Laying the factory's exhausts (tests only: it writes their files).
#[cfg(test)]
pub(in crate::geometry) mod laying;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::catalogue::builtin;

    /// Every factory exhaust goes together from the engine to its tips, and holds the gas up as much
    /// as its engine's own does on the bench, to the bit (the R4's silencer and the 4.0's exhaust as
    /// much freer as they were made).
    #[test]
    fn a_factory_exhaust_flows_as_its_engines_own() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            let setup = CarSetup::looked_at(&catalogue, &trim.car, &[]).unwrap();
            let parts = &setup.engine.parts;
            let line = parts.exhaust.as_ref().unwrap();
            assert!(
                line.gaps.is_empty() && line.open == 0.0,
                "{}: {line:?}",
                trim.id
            );
            let version = &catalogue.families[parts.family].versions[parts.version];
            let own = &version.block.exhaust;
            let [pipe, catalyst, silencer] = match version.code.as_str() {
                "S40" => [1.37, 1.5, 1.5],
                "T16T" => [1.0, 1.0, 1.5],
                _ => [1.0; 3],
            };
            let hardware = parts.hardware().exhaust;
            assert_eq!(hardware.pipe_area, own.pipe_area * pipe, "{}", trim.id);
            assert_eq!(hardware.cat_area, own.cat_area.map(|area| area * catalyst));
            assert_eq!(
                hardware.silencer_area,
                own.silencer_area.map(|area| area * silencer)
            );
            assert_eq!(
                line.banks.len(),
                outlets(
                    &catalogue,
                    setup.build.chassis(),
                    &trim.car,
                    &parts.hardware()
                )
                .len()
            );
        }
    }

    /// A Vireo's exhaust with parts swapped: what goes together does, and what doesn't lets the gas out
    /// there.
    #[test]
    fn a_wrong_or_missing_part_is_a_gap() {
        let catalogue = crate::catalogue::with_every_variant();
        let factory = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let made = |changes: &[(Stage, Option<&str>)]| {
            let mut car = factory.clone();
            for (stage, id) in changes {
                let slots = &car.def(&catalogue).slots;
                let slot = slots
                    .iter()
                    .position(|slot| slot.kind == Kind::Piping(*stage));
                let slot = slot.unwrap();
                car.slots[slot] = id.map(|id| {
                    let id = format!("vireo.exhaust.{id}");
                    let def = catalogue.defs.iter().position(|def| def.id == id);
                    Item::new(&catalogue, def.unwrap_or_else(|| panic!("{id}")), 0)
                });
            }
            let setup = CarSetup::looked_at(&catalogue, &car, &[]).unwrap();
            setup.engine.parts.exhaust.unwrap()
        };
        let whole = made(&[]);
        // Freer ones, and pipes in their places: nothing left out, less in the way.
        let sport = made(&[(Stage::Silencer, Some("silencer-sport"))]);
        assert!(sport.gaps.is_empty() && sport.silencer > whole.silencer);
        let straight = made(&[
            (Stage::Silencer, Some("silencer-straight")),
            (Stage::Catalyst, Some("catalyst-straight")),
        ]);
        assert!(straight.gaps.is_empty() && straight.leaves == whole.leaves);
        assert_eq!((straight.catalyst, straight.silencer), (None, None));
        // The catalyst in the front pipe, its own place empty.
        let short = made(&[
            (Stage::Front, Some("front-pipe-catalyst")),
            (Stage::Catalyst, None),
        ]);
        assert!(short.gaps.is_empty(), "{short:?}");
        assert_eq!(short.catalyst, whole.catalyst);
        // A wide pipe goes in with reducers only.
        let wide = made(&[(Stage::Middle, Some("middle-pipe-reduced"))]);
        assert!(wide.gaps.is_empty() && wide.pipe > whole.pipe, "{wide:?}");
        let loose = made(&[(Stage::Middle, Some("middle-pipe-big-bore"))]);
        assert!(loose.open == 1.0 && loose.silencer.is_none() && loose.catalyst.is_some());
        // Without the catalyst it's open there, and nothing after it is in the way.
        let gap = made(&[(Stage::Catalyst, None)]);
        assert!(gap.open == 1.0 && gap.silencer.is_none() && gap.leaves[2] < 0.0);
        // (The other engines' of the car go on from the catalyst back or don't: by their bores.)
        let none = made(&Stage::ALL.map(|stage| (stage, None)));
        assert!(none.open == 1.0 && none.catalyst.is_none() && none.volume == 0.0);
    }

    /// Another car's exhaust in a car is in the way of what's there, and doesn't end where it should.
    #[test]
    fn an_exhaust_laid_wrong_hits_what_it_goes_by() {
        let catalogue = builtin();
        let hits = |trim: &str, from: &str| {
            let mut car = crate::catalogue::trim(&catalogue, trim).car.clone();
            let other = &crate::catalogue::trim(&catalogue, from).car;
            for (slot, item) in car.def(&catalogue).slots.iter().zip(&mut car.slots) {
                if matches!(slot.kind, Kind::Piping(_)) {
                    *item = other.fitted(&catalogue, slot.kind).next().cloned();
                }
            }
            let hits = super::super::fit::check(&catalogue, &car);
            hits.iter().map(|hit| hit.says()).collect::<Vec<_>>()
        };
        let says = |trim: &str, from: &str, what: &str| {
            let hits = hits(trim, from);
            assert!(
                hits.iter().any(|hit| hit == what),
                "{trim} with {from}'s: {hits:#?}"
            );
        };
        says(
            "corwin.4-7",
            "harlow.5-0",
            "The silencer hits the fuel tank by 16 cm",
        );
        says(
            "linnet.1-6",
            "bothy.2-4-awd",
            "The middle pipe hits the floor by 6 cm",
        );
        says(
            "linnet.1-6",
            "bothy.2-4-awd",
            "The front pipe hits the steering rack by 2 cm",
        );
        says(
            "harlow.5-0",
            "corwin.4-7",
            "The left tailpipe is 14 cm beside the opening for it",
        );
        says(
            "bothy.2-4-awd",
            "skerry.2-0",
            "The middle pipe hits the rear right drive shaft by 5 cm",
        );
    }
}
