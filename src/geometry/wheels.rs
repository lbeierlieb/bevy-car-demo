//! A car's wheels where its hubs hold them: the parts at the corners in their own frames, and
//! what a tire is in the way of.
//!
//! A corner's parts go from the arms' points (on the subframes) out: the knuckle, the hub in it,
//! the rim on the hub's face, the tire on the rim's bead seats. Their frame has x out of the car
//! on either side: a left corner's is the right one's mirror image. A rim and a tire are hollow
//! (`Solid::Ring`), so what's inside a wheel is checked like anything else.
//!
//! The bodies' models have a tire's room round it only as far as they draw it, so that is its own
//! check (`check`), not one of solids:
//! - **outwards** the tread, over the wheel's middle, is to be under the wing's lip (`Arch`, or
//!   the widebody's or the flare's further out);
//! - **inwards** the tire stays off the wheel well's inner wall and its ends, straight ahead and
//!   with a front wheel turned to its knuckle's full lock about the steering axis (`Well`);
//! - **at its own corner** it stays off the strut, spring or damper beside it (`fit::riding`), as it
//!   leans there (its camber);
//! - **upwards**, over a hard bump (`AxleSetup::bumped`), it stays under its well's top. The models'
//!   wells are a few centimetres over the tires while the simulation's wheels travel twelve, so the
//!   top is where the tallest tire the chassis takes at all (`Chassis::room`) comes on its factory
//!   suspension over the same bump, whatever the model has (`Well::top`).

use bevy::prelude::*;

use super::fit::{Hit, How, Placed, Riding};
use super::{Geometry, Pose, Solid, apart};
use crate::car::CarSetup;
use crate::catalogue::Catalogue;
use crate::items::{CORNERS, Item, Kind, Size, Steers, corner_parts};
use crate::maths;
use crate::physics::suspension::{ArmGeometry, Linkage};
use crate::wheels::{Rim, TireSize};

/// The share of a tire's width its tread is, and of its sidewalls' height they're as wide as
/// the tire over (its shoulders are round).
const TREAD: f32 = 0.9;
const SHOULDER: f32 = 0.75;
/// A rim's flanges past its width and its bead seats, and how thick its barrel is under them (m).
const FLANGE: f32 = 0.012;
const BARREL: f32 = 0.016;
/// What's less than this (m) is as near as the models are measured.
const MEASURED: f32 = 0.003;
/// How thick a wheel's middle is, out from its hub's face (m).
const MIDDLE: f32 = 0.03;

/// The room in a wheel well: straight walls, measured off the body's model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Well {
    pub front: bool,
    /// Its inner wall, from the car's middle (m), and as far as a turned wheel has it: no nearer
    /// than what the car's factory wheels sweep at full lock (some models' straight walls are
    /// drawn into that: `with_room_to_steer`).
    pub inner: f32,
    pub turned: f32,
    /// Its front and back ends, along the car (m, in the body's frame), and those as far as a
    /// turned wheel has them.
    pub ends: [f32; 2],
    pub turned_ends: [f32; 2],
    /// How high its top is over the ground, the car on its design height (m): as far as the car's
    /// tallest tires come over a hard bump (`with_room_to_steer`).
    pub top: f32,
}

/// How far out a wing's lip is over the wheel's middle (m from the car's middle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arch {
    pub front: bool,
    pub lip: f32,
}

/// The steering axis of a corner in its wheel's frame (from the wheel's middle on the factory's
/// offset, x out, y up): where it's at the wheel's height.
fn axis(linkage: Linkage) -> f32 {
    let made = ArmGeometry::of(linkage);
    let (low, high) = (
        made.lower_ball - made.wheel_center,
        made.upper_ball - made.wheel_center,
    );
    low.x + (high.x - low.x) * (-low.y / (high.y - low.y).max(0.01))
}

/// What an upright's points and shapes are: the arms' joints as `linkage` has them, on a hub
/// whose wheel stands `out` of the bearing (m, the factory's: `Chassis::offset`), in the
/// upright's frame (its bearing's middle). `joints`: where its own file has the lower and the
/// upper one (a strut's clamp).
pub fn upright(
    linkage: Linkage,
    out: f32,
    steers: bool,
    joints: Option<[Vec3; 2]>,
) -> (Vec<(&'static str, Vec3)>, Geometry) {
    let made = ArmGeometry::of(linkage);
    let at = |p: Vec2| {
        Vec3::new(
            p.x - made.wheel_center.x + out,
            p.y - made.wheel_center.y,
            0.0,
        )
    };
    let name = if steers {
        "steering knuckle"
    } else {
        "hub carrier"
    };
    let tube = |name: &str, path: Vec<Vec3>, radius: f32| super::Shape {
        name: name.into(),
        solid: Solid::Tube { path, radius },
        margin: 0.0,
    };
    let usual = [at(made.lower_ball), at(made.upper_ball)];
    // (A strut's top is its mount's in the body; its clamp is a good way over the hub.)
    let [low, high] = match (linkage, joints) {
        (Linkage::Strut, None) => [usual[0], usual[0].lerp(usual[1], 0.42)],
        (_, joints) => joints.unwrap_or(usual),
    };
    let mut points = vec![("lower ball joint", low)];
    let mut geometry = Geometry::default();
    // (Inside the wheel, behind the hub.)
    let bearing = Vec3::X * -0.03;
    match linkage {
        Linkage::Wishbone => {
            points.push(("upper ball joint", high));
            geometry
                .shapes
                .push(tube(name, vec![low, bearing, high], 0.018));
        }
        Linkage::Strut => {
            points.push(("strut", high));
            geometry
                .shapes
                .push(tube(name, vec![low, bearing, high], 0.018));
        }
        Linkage::Arm => {
            let end = Vec3::new(low.x - 0.1, low.y, -0.1);
            geometry.shapes.push(tube(name, vec![end, bearing], 0.025));
        }
        Linkage::LiveAxle => {
            let leaf = at(made.lower_ball);
            geometry.shapes.push(tube(
                name,
                vec![Vec3::new(leaf.x, 0.0, 0.0), bearing],
                0.035,
            ));
        }
    }
    if steers {
        points.push(("steering arm", Vec3::new(low.x + 0.01, low.y + 0.06, 0.13)));
    }
    (points, geometry)
}

/// The room a rim takes, about where it meets its hub (x out of the car): its barrel, and its
/// middle.
pub fn rim(rim: &Rim) -> [(&'static str, Solid); 2] {
    let (middle, half) = (
        -f32::from(rim.et) / 1000.0,
        rim.width_inches() * 0.0254 / 2.0 + FLANGE,
    );
    let radius = rim.radius();
    let at = |x: f32| Vec3::X * x;
    [
        (
            "rim",
            Solid::Ring {
                from: at(middle - half),
                to: at(middle + half),
                inner: radius - BARREL,
                outer: radius + FLANGE,
            },
        ),
        (
            "wheel's middle",
            Solid::Cylinder {
                from: at(0.0),
                to: at(MIDDLE.min((middle + half).max(0.01))),
                radius: radius - BARREL,
            },
        ),
    ]
}

/// The room a tire takes, about its middle: its sidewalls, and its tread over them.
pub fn tire(tire: &TireSize) -> [Solid; 2] {
    let ring = |half: f32, inner: f32, outer: f32| Solid::Ring {
        from: Vec3::X * -half,
        to: Vec3::X * half,
        inner,
        outer,
    };
    let (bead, radius, half) = (tire.rim_radius(), tire.radius(), tire.width_m() / 2.0);
    let shoulder = bead + SHOULDER * tire.sidewall();
    [
        ring(half, bead, shoulder),
        ring(TREAD * half, shoulder, radius),
    ]
}

/// A tire on a car: its size, where its middle is (in the body's frame, of a right wheel; a
/// left one's mirror image) and how it leans.
#[derive(Clone, Copy, Debug)]
struct Wheel {
    size: TireSize,
    /// From the car's middle, and along it (m).
    out: f32,
    along: f32,
    /// Its camber (radians, the top in: less than nothing).
    camber: f32,
}

impl Wheel {
    /// The outer edge of its tread at its top (m from the car's middle).
    fn tread_out(&self) -> f32 {
        let half = TREAD * self.size.width_m() / 2.0;
        self.out + half * maths::cos(self.camber) + self.size.radius() * maths::sin(self.camber)
    }

    /// Where the nearest it comes to the car's middle is, and how far it reaches to the front and
    /// the back (along the car), turned by `angle` (radians) about an axis `axis` (m, out) from its
    /// middle as the factory's offset has it, `further` (m) out from there.
    fn swept(&self, angle: f32, axis: f32) -> (f32, [f32; 2]) {
        let (sin, cos) = (maths::sin(angle), maths::cos(angle));
        // (Its middle out from the axis, turned.)
        let arm = self.out - axis;
        let middle = Vec2::new(axis + arm * cos, self.along - arm * sin);
        let (bead, side) = (self.size.rim_radius(), self.size.sidewall());
        let half = self.size.width_m() / 2.0;
        let edges = [
            (half, bead + SHOULDER * side),
            (TREAD * half, self.size.radius()),
        ];
        let mut reach = (f32::MAX, [f32::MAX, f32::MIN]);
        for (half, radius) in edges {
            let across = half * cos + radius * sin.abs();
            let along = half * sin.abs() + radius * cos;
            reach.0 = reach.0.min(middle.x - across);
            reach.1 = [
                reach.1[0].min(middle.y - along),
                reach.1[1].max(middle.y + along),
            ];
        }
        reach
    }
}

/// How far each of `car`'s front wheels turns at full lock (radians), to the inside of a turn and
/// to its outside, on `steers`' knuckles.
fn locks(catalogue: &Catalogue, car: &Item, steers: Steers) -> [f32; 2] {
    let crate::items::Does::Chassis(c) = car.def(catalogue).does else {
        return [0.0; 2];
    };
    let made = &catalogue.chassis[c];
    let track = crate::items::track(catalogue, car)[0];
    let share = (steers.ackermann / 100.0).clamp(-1.0, 1.5);
    [-1.0, 1.0].map(|side| {
        crate::sim::steering::ackermann(steers.lock, side, share, made.wheelbase, track).abs()
    })
}

/// The tires on `car`'s corners, on the points `placed` has them at.
fn wheels(catalogue: &Catalogue, car: &Item, placed: &[Placed]) -> [Option<Wheel>; 4] {
    let corners = corner_parts(catalogue, car);
    std::array::from_fn(|n| {
        let tire = (placed.iter())
            .find(|part| part.corner == Some(n) && part.item.def(catalogue).kind == Kind::Tire)?;
        let Some(Size::Tire(size)) = tire.item.size(catalogue) else {
            return None;
        };
        let camber = corners[n].knuckle.and_then(|upright| upright.knobs.first());
        Some(Wheel {
            size,
            out: tire.pose.at.x.abs(),
            along: tire.pose.at.z,
            camber: camber.copied().unwrap_or(0.0).to_radians(),
        })
    })
}

/// What of the tires on `car` stands out of a wing, or is in a wheel well's walls or the strut or
/// spring at its own corner: `placed` are the car's parts.
pub(super) fn check(
    catalogue: &Catalogue,
    car: &Item,
    (placed, rides): (&[Placed], &[Riding]),
    setup: Option<&CarSetup>,
    hits: &mut Vec<Hit>,
) {
    let steers = crate::items::steering(catalogue, car);
    let lock = steers.map(|steers| locks(catalogue, car, steers));
    let axis_in = axis(crate::items::linkages(catalogue, car)[0]);
    // How far the arms' own wheel is out: the axis goes by that, wherever this one's middle is.
    let further = crate::items::wheels_out(catalogue, car);
    for (n, wheel) in wheels(catalogue, car, placed).into_iter().enumerate() {
        let Some(wheel) = wheel else { continue };
        let (front, side) = (n < 2, if n % 2 == 0 { -1.0 } else { 1.0 });
        let own = |kind: Kind| {
            (placed.iter())
                .find(move |part| part.corner == Some(n) && part.item.def(catalogue).kind == kind)
        };
        let Some(tire) = own(Kind::Tire) else {
            continue;
        };
        let what = (tire.item.def, format!("{} tire", CORNERS[n]));
        let drawn: Vec<Solid> = tire.shapes().into_iter().map(|(_, solid)| solid).collect();
        let Some(tread) = drawn.last() else { continue };
        let add = &mut |other: (usize, String), short: f32, how: How, solid: Solid| {
            let hit = Hit::of_a_wheel(what.clone(), other, short, how, [tread.clone(), solid]);
            if short > MEASURED {
                hits.push(hit);
            }
        };
        // The wing furthest out: a front corner's own fender, the rear's flares over the shell's.
        let arches = placed.iter().filter_map(|part| {
            let arch = part
                .geometry
                .arches
                .iter()
                .find(|arch| arch.front == front)?;
            let mine = match part.item.def(catalogue).kind {
                Kind::Body(_) => part.is_nth_alike(catalogue, car, n % 2),
                _ => true,
            };
            mine.then_some((part.item.def, arch.lip))
        });
        if let Some((def, lip)) = arches.max_by(|a, b| a.1.total_cmp(&b.1)) {
            let name = if front { "front wing" } else { "rear wing" };
            let edge = Vec3::new(side * (lip + 0.004), 2.0 * wheel.size.radius(), wheel.along);
            let solid = Solid::cuboid(edge, Vec3::new(0.008, 0.03, wheel.size.radius()));
            add(
                (def, name.into()),
                wheel.tread_out() - lip,
                How::OutOf,
                solid,
            );
        }
        // The well's walls, straight ahead and turned.
        let well = placed.iter().find_map(|part| {
            let well = part
                .geometry
                .wells
                .iter()
                .find(|well| well.front == front)?;
            Some((part.item.def, *well))
        });
        if let Some((def, well)) = well {
            let axis = wheel.out - further[0] + axis_in;
            let locks = lock.filter(|_| front).unwrap_or([0.0; 2]);
            let turned = [locks[1], -locks[0]].map(|angle| wheel.swept(angle, axis));
            let straight = wheel.swept(0.0, axis);
            let mut worst: Vec<(&str, f32, How, f32, f32)> = Vec::new();
            let name = if front {
                "front wheel well"
            } else {
                "rear wheel well"
            };
            for (how, inner, ends, (x, [z0, z1])) in [
                (How::Into, well.inner, well.ends, straight),
                (How::Turned, well.turned, well.turned_ends, turned[0]),
                (How::Turned, well.turned, well.turned_ends, turned[1]),
            ] {
                worst.push(("inside of the", inner - x, how, inner, wheel.along));
                worst.push(("front of the", ends[0] - z0, how, wheel.out, ends[0]));
                worst.push(("back of the", z1 - ends[1], how, wheel.out, ends[1]));
            }
            let deepest = worst.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((wall, short, how, x, z)) = deepest {
                let at = Vec3::new(side * x, wheel.size.radius(), z);
                let size = match wall {
                    "inside of the" => Vec3::new(0.01, 0.3, 0.3),
                    _ => Vec3::new(0.2, 0.3, 0.01),
                };
                add(
                    (def, format!("{wall} {name}")),
                    short,
                    how,
                    Solid::cuboid(at, size),
                );
            }
        }
        // The top of the well, over a hard bump.
        if let (Some((def, well)), Some(setup)) = (well, setup) {
            let bumped = setup.axle(front).bumped(setup.corner_mass(front));
            let short = 2.0 * wheel.size.radius() + bumped - well.top;
            let name = if front {
                "top of the front wheel well"
            } else {
                "top of the rear wheel well"
            };
            let at = Vec3::new(side * wheel.out, well.top + 0.005, wheel.along);
            let solid = Solid::cuboid(at, Vec3::new(0.2, 0.01, 0.3));
            add((def, name.into()), short, How::Bumped, solid);
        }
        // What's beside it at its corner, the tire leaning there (a strut turns with the wheel, near
        // enough).
        let lean = Mat3::from_rotation_z(-side * wheel.camber);
        let leaned = Pose {
            at: tire.pose.at,
            axes: lean * tire.pose.axes,
        };
        let leans: Vec<Solid> = (tire.geometry.shapes.iter())
            .map(|shape| shape.solid.placed(&leaned))
            .collect();
        for part in rides.iter().filter(|part| part.corner == Some(n)) {
            for shape in &part.shapes {
                let nearest = leans.iter().map(|tire| apart(tire, &shape.solid));
                let short = -nearest.fold(f32::MAX, f32::min);
                let name = format!("{} {}", CORNERS[n], shape.name);
                add((part.item.def, name), short, How::Into, shape.solid.clone());
            }
        }
    }
}

/// `well` with at least the room `car` (a factory's, as `setup` has it) needs to steer and over a
/// bump: where its model has a straight wall nearer than the car's own wheels come at full lock, the
/// wall's taken as that far, for the car drives so; its top is as high as the tallest tire the
/// chassis takes comes on the car's own suspension.
pub fn with_room_to_steer(
    catalogue: &Catalogue,
    car: &Item,
    placed: &[Placed],
    setup: &CarSetup,
    well: &mut Well,
) {
    let room = setup.build.chassis().room[usize::from(!well.front)];
    let bumped = (setup.axle(well.front)).bumped(setup.corner_mass(well.front));
    well.top = well.top.max(room.diameter + bumped);
    let Some(steers) = crate::items::steering(catalogue, car).filter(|_| well.front) else {
        return;
    };
    let locks = locks(catalogue, car, steers);
    let axis_in = axis(crate::items::linkages(catalogue, car)[0]);
    for wheel in wheels(catalogue, car, placed)[..2].iter().flatten() {
        for angle in [locks[1], -locks[0]] {
            let (inner, ends) = wheel.swept(angle, wheel.out + axis_in);
            well.turned = well.turned.min(inner);
            well.turned_ends = [
                well.turned_ends[0].min(ends[0]),
                well.turned_ends[1].max(ends[1]),
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fit;
    use crate::catalogue::{Catalogue, Shared, builtin};
    use crate::items::{Item, Kind, Size};
    use crate::wheels::TireSize;

    /// `car` with `size` tires on the wheels at `corners`.
    fn on_tires(catalogue: &Catalogue, car: &Item, corners: &[usize], size: TireSize) -> Item {
        let mut car = car.clone();
        let paths: Vec<Vec<u8>> = (crate::fitting::tire_paths(catalogue, &car).into_iter())
            .enumerate()
            .filter(|(corner, _)| corners.contains(corner))
            .map(|(_, path)| path)
            .collect();
        for path in paths {
            let tire = crate::fitting::item_mut(&mut car, &path).expect("a tire");
            let made = tire.def(catalogue).variant_of(Size::Tire(size));
            tire.variant = made.unwrap_or_else(|| panic!("no {}", size.label()));
        }
        car
    }

    fn size(width: u16, aspect: u8, rim: u8) -> TireSize {
        TireSize { width, aspect, rim }
    }

    /// What hits what in `car`, in one line.
    fn says(catalogue: &Shared, car: &Item) -> Option<String> {
        fit::line(&fit::check(catalogue, car))
    }

    fn car(catalogue: &Catalogue, trim: &str) -> Item {
        crate::catalogue::trim(catalogue, trim).car.clone()
    }

    /// Each factory tire is where the simulation has it: as far out as the track, as high as its
    /// radius (and the springs) make it, over its axle; a left wheel is the right one's mirror
    /// image, its rim's barrel round what's inside it.
    #[test]
    fn wheels_are_where_the_car_has_them() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            let setup = crate::car::CarSetup::of_trim(&catalogue, &trim.id).unwrap();
            let placed = fit::placed(&catalogue, &trim.car);
            for (n, corner) in crate::items::corner_parts(&catalogue, &trim.car)
                .iter()
                .enumerate()
            {
                let part = |kind: Kind| {
                    let mut own = (placed.iter()).filter(|part| part.corner == Some(n));
                    own.find(|part| part.item.def(&catalogue).kind == kind)
                        .unwrap_or_else(|| panic!("{}: no {kind:?} at {n}", trim.id))
                };
                let (tire, side) = (part(Kind::Tire), if n % 2 == 0 { -1.0 } else { 1.0 });
                let (axle, at) = (n / 2, tire.pose.at);
                let track = setup.track[axle];
                assert!(
                    (at.x - side * track / 2.0).abs() < 1e-4,
                    "{}: {at}",
                    trim.id
                );
                let wheelbase = setup.build.chassis().wheelbase;
                let along = [-0.5, 0.5][axle] * wheelbase;
                assert!((at.z - along).abs() < 1e-4, "{}: {at}", trim.id);
                let radius = corner.rim_and_tire(&catalogue).1.unwrap().radius();
                let low = setup.axle(axle == 0).stands;
                let height = radius + low - at.y;
                assert!(height.abs() < 0.05, "{}: {at} {radius}", trim.id);
                // Its hub's face is further out than its middle by the offset.
                let (rim, hub) = (part(Kind::Rim).pose.at, part(Kind::Hub).pose.at);
                let et = f32::from(corner.rim_and_tire(&catalogue).0.unwrap().et) / 1000.0;
                assert!((side * (rim.x - at.x) - et).abs() < 1e-4, "{}", trim.id);
                assert!(side * (rim.x - hub.x) > 0.02, "{}", trim.id);
            }
        }
    }

    /// The Vireo 2.0's 205/50 tires go on; 205/55s hit the front wells turned, and only there: at
    /// the back they go on.
    #[test]
    fn a_tall_tire_hits_the_well_at_full_lock() {
        let catalogue = builtin();
        let vireo = car(&catalogue, "vireo.2-0");
        let on = |corners: &[usize], tire| {
            says(&catalogue, &on_tires(&catalogue, &vireo, corners, tire))
        };
        assert_eq!(on(&[0, 1, 2, 3], size(205, 50, 15)), None);
        assert_eq!(on(&[2, 3], size(205, 55, 15)), None);
        let why = on(&[0, 1, 2, 3], size(205, 55, 15)).expect("it hits");
        assert!(why.starts_with("The front left tire hits the "), "{why}");
        assert!(why.contains(" of the front wheel well by "), "{why}");
        assert!(why.ends_with(" at full lock, on both sides"), "{why}");
    }

    /// A tire too wide for the Harlow stands out of its rear wings, one too wide at the front is
    /// in its struts.
    #[test]
    fn a_wide_tire_stands_out_of_the_wing_or_hits_the_strut() {
        let catalogue = builtin();
        let harlow = car(&catalogue, "harlow.5-0");
        let rear = on_tires(&catalogue, &harlow, &[2, 3], size(325, 30, 19));
        assert_eq!(
            says(&catalogue, &rear).as_deref(),
            Some("The rear left tire stands 1 cm out of the rear wing, on both sides")
        );
        let front = on_tires(&catalogue, &harlow, &[0, 1], size(295, 30, 19));
        let why = says(&catalogue, &front).expect("it hits");
        assert!(
            why.starts_with("The front left tire hits the front left strut by "),
            "{why}"
        );
    }

    /// The catalogue with the tests' plain rim `size` (inches across, tenths of one wide) and
    /// offset by `et` mm, and which it is.
    fn plain_rims_out(size: (u8, u8), et: i16) -> (Shared, usize) {
        let every = crate::catalogue::with_every_variant();
        let out = crate::wheels::Rim {
            et,
            ..crate::wheels::Rim::plain(size.0, size.1)
        };
        let mut catalogue = Catalogue::clone(&every);
        let plain = crate::items::by_id(&catalogue, "rim.alloy").unwrap();
        catalogue.defs[plain].variants[0].size = Size::Rim(out);
        let [_, own] = crate::geometry::wheels::rim(&out).map(|(_, solid)| solid);
        let was = catalogue.geometry.1[&(plain, 0)].clone();
        let mut geometry = (*was).clone();
        geometry.points[0].pose.at.x = -f32::from(et) / 1000.0;
        geometry.points[0].interface = Some(format!("bead.{}", size.0));
        geometry.shapes[1].solid = own;
        catalogue
            .geometry
            .1
            .insert((plain, 0), std::sync::Arc::new(geometry));
        (Shared::new(catalogue), plain)
    }

    /// Less offset brings the Shrike's front wheels out of its wings; the R's widebody fenders go
    /// over them. Without fenders there's nothing to stand out of.
    #[test]
    fn offset_brings_a_wheel_out_and_wide_wings_go_over_it() {
        let (catalogue, plain) = plain_rims_out((19, 85), 5);
        let mut shrike = car(&catalogue, "shrike.3-6");
        for path in crate::fitting::tire_paths(&catalogue, &shrike) {
            let mut rim = path.clone();
            *rim.last_mut().unwrap() = 0;
            let rim = crate::fitting::item_mut(&mut shrike, &rim).unwrap();
            (rim.def, rim.variant) = (plain, 0);
        }
        let why = says(&catalogue, &shrike).expect("it stands out");
        assert!(why.contains(" tire stands "), "{why}");
        assert!(why.contains(" out of the front wing"), "{why}");
        let slots = shrike.def(&catalogue).slots.clone();
        let wide = crate::items::by_id(&catalogue, "shrike.fender.wide");
        for fenders in [wide, None] {
            let mut car = shrike.clone();
            for (slot, item) in slots.iter().zip(&mut car.slots) {
                if slot.kind == Kind::Body(crate::items::Panel::Fender) {
                    *item = fenders.map(|def| Item::new(&catalogue, def, 0));
                }
            }
            // (Every one of them, not only the first: these rims are on its brakes too.)
            for hit in fit::check(&catalogue, &car) {
                assert!(!hit.says().contains("front wing"), "{}", hit.says());
            }
        }
    }

    /// Rear wheels that stand out of the Vireo's wings go under flares bolted onto them.
    #[test]
    fn a_wheel_that_stands_out_goes_under_a_bolt_on_flare() {
        let (catalogue, plain) = plain_rims_out((15, 60), -13);
        let mut vireo = car(&catalogue, "vireo.2-0");
        for path in &crate::fitting::tire_paths(&catalogue, &vireo)[2..] {
            let mut rim = path.clone();
            *rim.last_mut().unwrap() = 0;
            let rim = crate::fitting::item_mut(&mut vireo, &rim).unwrap();
            (rim.def, rim.variant) = (plain, 0);
        }
        let why = says(&catalogue, &vireo).expect("it stands out");
        assert!(why.starts_with("The rear left tire stands "), "{why}");
        assert!(why.contains(" out of the rear wing"), "{why}");
        let flared =
            crate::catalogue::panels::tests::with(&catalogue, &vireo, "vireo.arch-flare-rear");
        assert_eq!(says(&catalogue, &flared), None);
    }

    /// Prints which sizes of its tires go on each factory car's own rims, and why the others
    /// don't: `cargo test --profile release-dev tires_in_the_arches -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn tires_in_the_arches() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            for (axle, corners) in [[0, 1], [2, 3]].into_iter().enumerate() {
                let parts = crate::items::corner_parts(&catalogue, &trim.car)[2 * axle];
                let tire = parts.wheel.unwrap().fitted(&catalogue, Kind::Tire).next();
                let (rim, was) = parts.rim_and_tire(&catalogue);
                let room = crate::items::wheel_room(&catalogue, &trim.car, axle);
                println!(
                    "{} {}: {} on {}, room {} mm {:.2} m",
                    trim.id,
                    ["front", "rear"][axle],
                    was.unwrap().label(),
                    rim.unwrap().fitment(),
                    room.width,
                    room.diameter,
                );
                for (_, size) in tire.unwrap().def(&catalogue).tires() {
                    let low = 2.0 * size.radius() <= room.diameter + 0.02;
                    if !size.fits(&rim.unwrap()) || !low {
                        continue;
                    }
                    let car = on_tires(&catalogue, &trim.car, &corners, size);
                    let says = fit::line(&fit::check(&catalogue, &car));
                    let says = says.unwrap_or_else(|| "goes on".into());
                    println!("    {}: {says}", size.label());
                }
            }
        }
    }
}
