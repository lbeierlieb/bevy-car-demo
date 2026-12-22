//! Where the drive runs, of the parts' own figures: a gearbox bolted to its engine with its
//! outputs, an axle drive at its axle, the drive shafts from either to the hubs and the prop shaft
//! between them, and the gearbox's mount. The server's check (`fit`) and what's drawn
//! (`mechanicals`, `visuals`) go by the same.
//!
//! A drive shaft goes from its inner joint, on what turns it, to its outer one, in the hub, which
//! goes with the wheel: so as the wheel travels it swings and gets longer and shorter, its inner
//! joint sliding (`DriveShafts::reach`: no further than it's made to). A live axle has its shafts in
//! its tubes, and its axle drive goes up and down with it.
//!
//! All of it is in the body's design frame, but for a corner's pose (`outer_joint`), in the frame
//! it's worked out in.

use bevy::prelude::*;

use super::engine::{Measured, frame, gearbox_ends};
use super::{Pose, Shape, Solid};
use crate::catalogue::Catalogue;
use crate::chassis::{Chassis, EngineBay};
use crate::items::{Does, Item, Kind};
use crate::physics::shafts::{AxleCase, DriveShafts, PropShaft};
use crate::physics::suspension::{CornerPose, Linkage};

/// How far out of an output its shaft's inner joint has its middle, and how far in of the hub's
/// bearing the outer one (m).
const INNER: f32 = 0.05;
const OUTER: f32 = 0.075;
/// How far a prop shaft's joints have their middles from the flanges (m).
const JOINT: f32 = 0.045;

/// What turns a car's axles, and where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drive {
    /// Front and rear, what a left and a right drive shaft go into: a gearbox's or an axle drive's
    /// sides (none: nothing's there that would turn them).
    pub sides: [Option<[Vec3; 2]>; 2],
    /// The flanges a prop shaft goes between, the gearbox's first (none: one of them isn't there).
    pub prop: Option<[Vec3; 2]>,
    /// Where the gearbox's mount is on it.
    pub mount: Option<Vec3>,
}

/// The engine bay of `car` and what holds its engine and gearbox: an engine subframe's, or the
/// chassis' own.
pub fn bay_of<'a>(
    catalogue: &'a Catalogue,
    chassis: &'a Chassis,
    car: &'a Item,
) -> (&'a EngineBay, &'a Item) {
    let holder = crate::items::powertrain(catalogue, car);
    match crate::items::engine_subframe(catalogue, car) {
        Some((_, subframe, bay)) if std::ptr::eq(subframe, holder) => (bay, holder),
        _ => (&chassis.bay, car),
    }
}

/// Where `car`'s gearbox is, bolted to its engine as the mounts have that, and which it is (its place
/// in the catalogue's). None without an engine, or where it doesn't bolt to it.
pub fn gearbox_at(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Option<(Pose, usize)> {
    let (bay, holder) = bay_of(catalogue, chassis, car);
    let Does::Gearbox(g) = holder.find(catalogue, Kind::Gearbox)?.def(catalogue).does else {
        return None;
    };
    let block = holder.find(catalogue, Kind::LongBlock)?.def(catalogue);
    let Does::Block { family, version } = block.does else {
        return None;
    };
    let made = &catalogue.families[family];
    if made.bellhousing != catalogue.gearboxes[g].bellhousing {
        return None;
    }
    let engine = Measured::of(made, &made.versions[version].block);
    let seat = chassis.engine_seat(bay, family, made);
    let at = frame(&chassis.body, &chassis.wheels(), bay, seat);
    Some((at.then(&engine.bell_at()), g))
}

/// The middle of `axle` at the height its hubs have on the car's own wheels.
fn axle_at(chassis: &Chassis, axle: usize) -> Vec3 {
    let along = [-0.5, 0.5][axle] * chassis.wheelbase;
    Vec3::new(0.0, chassis.wheels[axle].tire.radius(), along)
}

/// Where an axle drive of `axle` has its middle, its pinion's flange towards the car's (the frame's
/// x): between the hubs, which is where a live axle has it.
pub fn axle_drive_at(chassis: &Chassis, axle: usize) -> Pose {
    let to = [Vec3::Z, Vec3::NEG_Z][axle];
    Pose::new(axle_at(chassis, axle), to, Vec3::Y).expect("two axes")
}

/// The room an axle drive takes, in its frame (`axle_drive_at`).
pub fn axle_drive(case: &AxleCase) -> Vec<Shape> {
    let [wide, high, nose] = [case.wide, case.high, case.nose].map(|mm| mm / 1000.0);
    let shape = |solid| Shape {
        name: "axle drive".into(),
        solid,
        margin: 0.0,
    };
    vec![
        shape(Solid::cuboid(
            Vec3::X * -0.01,
            Vec3::new(high, high, 0.6 * wide),
        )),
        shape(Solid::Cylinder {
            from: Vec3::Z * (-wide / 2.0),
            to: Vec3::Z * (wide / 2.0),
            radius: 0.3 * high,
        }),
        shape(Solid::Cylinder {
            from: Vec3::ZERO,
            to: Vec3::X * nose,
            radius: 0.22 * high,
        }),
    ]
}

/// Where everything of `car`'s drive is.
pub fn drive(catalogue: &Catalogue, chassis: &Chassis, car: &Item) -> Drive {
    let mut out = Drive::default();
    let mut from = None;
    if let Some((pose, g)) = gearbox_at(catalogue, chassis, car) {
        let made = &catalogue.gearboxes[g];
        let ends = gearbox_ends(made.kind, &made.case);
        out.mount = Some(pose.point(ends.mount));
        from = ends.prop.map(|flange| pose.point(flange));
        if let Some(sides) = ends.sides {
            let [a, b] = sides.map(|side| pose.point(side));
            let sides = if a.x < b.x { [a, b] } else { [b, a] };
            // (At the axle it's by.)
            let rear = sides[0].z > 0.0;
            out.sides[usize::from(rear)] = Some(sides);
        }
    }
    let subframe = car.fitted(catalogue, Kind::RearSubframe).next();
    let mut to = None;
    for (axle, on) in [Some(car), subframe].into_iter().enumerate() {
        let made = on.and_then(|on| on.fitted(catalogue, Kind::AxleDrive).next());
        let Some(Does::AxleDrive(made)) = made.map(|item| &item.def(catalogue).does) else {
            continue;
        };
        let pose = axle_drive_at(chassis, axle);
        let half = made.case.wide / 2000.0;
        out.sides[axle] = Some([-half, half].map(|x| pose.at + Vec3::X * x));
        to = Some(pose.point(Vec3::X * made.case.nose / 1000.0));
    }
    out.prop = from.zip(to).map(|(from, to)| [from, to]);
    out
}

/// The middle of a drive shaft's outer joint at the corner of the `side` (+1 right, -1 left) as
/// `pose` has it: in the hub. `out`: how far the wheel's middle is out of the bearing (m).
pub fn outer_joint(pose: &CornerPose, side: f32, out: f32) -> Vec3 {
    pose.wheel_center - pose.upright * Vec3::X * (side * (out + OUTER))
}

/// And of its inner one, on the output at `end`.
pub fn inner_joint(end: Vec3, side: f32) -> Vec3 {
    end + Vec3::X * (side * INNER)
}

/// The middles of a prop shaft's joints between its two flanges.
pub fn prop_joints([from, to]: [Vec3; 2]) -> [Vec3; 2] {
    let along = (to - from).normalize_or(Vec3::Z) * JOINT;
    [from + along, to - along]
}

/// The room a drive shaft takes between its joints' middles, the outer one's along `axis`: the
/// shaft and the two joints.
pub fn drive_shaft(made: &DriveShafts, [inner, outer]: [Vec3; 2], axis: Vec3) -> Vec<Solid> {
    let [across, long] = made.joints.map(|mm| mm / 1000.0);
    let rod = |from: Vec3, to: Vec3, radius: f32| Solid::Cylinder { from, to, radius };
    let half = |along: Vec3| along * (long / 2.0);
    vec![
        rod(inner, outer, made.diameter / 2000.0),
        rod(inner - half(Vec3::X), inner + half(Vec3::X), across / 2.0),
        rod(outer - half(axis), outer + half(axis), across / 2.0),
    ]
}

/// The room a prop shaft takes between its joints' middles.
pub fn prop_shaft(made: &PropShaft, [from, to]: [Vec3; 2]) -> Vec<Solid> {
    let along = (to - from).normalize_or(Vec3::Z);
    let tube = made.diameter / 2000.0;
    let rod = |from: Vec3, to: Vec3, radius: f32| Solid::Cylinder { from, to, radius };
    let joint =
        |at: Vec3, way: f32| rod(at - along * (way * JOINT), at + along * (way * 0.03), tube);
    vec![
        joint(from, 1.0),
        rod(from + along * 0.03, to - along * 0.03, tube),
        joint(to, -1.0),
    ]
}

/// Whether an axle on `linkage` has its drive shafts in its own tubes, going up and down with it.
pub fn in_the_axle(linkage: Linkage) -> bool {
    linkage == Linkage::LiveAxle
}

/// Where `chassis` has the bolts for its gearbox's mount.
pub fn gearbox_mount(chassis: &Chassis) -> Vec3 {
    let [back, right, up] = chassis.gearbox_mount;
    Vec3::new(right, up, back - chassis.wheelbase / 2.0)
}

/// What they're on, for people.
#[cfg(any(test, server))]
pub fn mounted_on(chassis: &Chassis) -> &'static str {
    use crate::chassis::Orientation;
    match chassis.bay.orientation {
        Orientation::Transverse => "front subframe",
        Orientation::Longitudinal if chassis.bay.gearbox_at < chassis.bay.engine_at => {
            "rear subframe"
        }
        Orientation::Longitudinal if chassis.bay.engine_at > chassis.wheelbase / 2.0 => {
            "rear subframe"
        }
        Orientation::Longitudinal => "crossmember in the tunnel",
    }
}

/// A clutch, a converter or a dual clutch on its own, for the catalogue viewer: its cover and what
/// goes on the input shaft.
#[cfg(editors)]
pub fn clutch(made: &crate::catalogue::Clutch) -> [Solid; 3] {
    use crate::physics::drivetrain::Coupler;
    let across = made.diameter / 1000.0;
    let deep = match made.does {
        Coupler::Plates { plates, .. } => 0.035 + 0.012 * f32::from(plates),
        Coupler::Converter { .. } => 0.13,
        Coupler::Packs { .. } => 0.1,
    };
    let disc = |from: f32, to: f32, radius: f32| Solid::Cylinder {
        from: Vec3::Z * from,
        to: Vec3::Z * to,
        radius,
    };
    [
        disc(0.0, 0.012, 0.56 * across),
        disc(0.012, deep, 0.5 * across),
        disc(deep, deep + 0.03, 0.12 * across),
    ]
}

/// A pair of drive shafts or a prop shaft on its own, half pulled out: the pair side by side, across
/// the car; the prop shaft along it.
#[cfg(any(test, server))]
pub fn alone(does: &Does) -> Option<super::Geometry> {
    let point = |name: &str, interface: &str, at: Vec3| super::Point {
        name: name.into(),
        interface: Some(interface.into()),
        pose: Pose::shifted(at),
        opening: None,
    };
    let shape = |name: &str, solid: Solid| Shape {
        name: name.into(),
        solid,
        margin: 0.0,
    };
    let middle = |reach: [f32; 2]| (reach[0] + reach[1]) / 2000.0;
    let (points, shapes) = match does {
        Does::DriveShafts(made) => {
            let mut all = (Vec::new(), Vec::new());
            for (n, reach) in made.reach.into_iter().enumerate() {
                let (half, z) = (middle(reach) / 2.0, [-0.09, 0.09][n]);
                let ends = [-half, half].map(|x| Vec3::new(x, 0.0, z));
                let name = ["left drive shaft", "right drive shaft"][n];
                let solids = drive_shaft(made, ends, Vec3::X);
                all.1
                    .extend(solids.into_iter().map(|solid| shape(name, solid)));
                all.0.push(point("inner joint", &made.gearbox, ends[0]));
                all.0.push(point("outer joint", &made.hub, ends[1]));
            }
            all
        }
        Does::PropShaft(made) => {
            let half = Vec3::Z * middle(made.reach) / 2.0;
            let solids = prop_shaft(made, [-half, half]);
            let points = vec![
                point("gearbox's end", &made.gearbox, -half),
                point("axle drive's end", &made.axle, half),
            ];
            let shapes = (solids.into_iter()).map(|solid| shape("prop shaft", solid));
            (points, shapes.collect())
        }
        _ => return None,
    };
    Some(super::Geometry {
        points,
        shapes,
        ..default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{Shared, builtin, builtin_changed, trim};
    use crate::geometry::fit::{Hit, check};
    use crate::items::by_id;

    fn says(catalogue: &Shared, car: &Item) -> Vec<String> {
        check(catalogue, car).iter().map(Hit::says).collect()
    }

    /// What the check says of the trim `id` in the built-in catalogue with `change` made to it.
    fn with(id: &str, change: impl FnOnce(&mut Catalogue)) -> Vec<String> {
        let catalogue = builtin_changed(change);
        says(&catalogue, &trim(&catalogue, id).car)
    }

    /// Changes the drive shafts `id` as `change` says.
    fn shafts(catalogue: &mut Catalogue, id: &str, change: impl FnOnce(&mut DriveShafts)) {
        let d = by_id(catalogue, id).unwrap();
        if let Does::DriveShafts(made) = &mut catalogue.defs[d].does {
            change(made);
        }
    }

    /// A gearbox whose mount is too far from the car's bolts is refused, with how far; within what its
    /// engine mounts allow it goes on.
    #[test]
    fn a_gearboxs_mount_must_reach_its_bolts() {
        let moved = |by: f32| {
            with("harlow.5-0", |catalogue| {
                let harlow = catalogue.find_chassis("Harlow").unwrap();
                catalogue.chassis[harlow].gearbox_mount[0] += by;
            })
        };
        assert_eq!(moved(0.02), Vec::<String>::new());
        assert_eq!(
            moved(0.07),
            ["The gearbox's mount doesn't reach the crossmember in the tunnel: it's 4 cm short"]
        );
    }

    /// A drive shaft has to be as long as its wheel's travel asks for: too short it doesn't reach the
    /// hub, too long it doesn't go in.
    #[test]
    fn a_drive_shaft_must_be_long_enough_and_no_longer() {
        let of = |reach: [f32; 2]| {
            with("vireo.1-6", |catalogue| {
                shafts(catalogue, "vireo.drive-shafts", |made| {
                    made.reach[1] = reach;
                })
            })
        };
        assert_eq!(of([665.0, 685.0]), Vec::<String>::new());
        assert_eq!(
            of([600.0, 640.0]),
            ["The front right drive shaft doesn't reach the front right hub: it's 4 cm short"]
        );
        assert_eq!(
            of([700.0, 760.0]),
            ["The front right drive shaft is 3 cm too long to go onto the front right hub"]
        );
    }

    /// The Pipit 1.5 on the R4's wide front subframe has its hubs out of its shafts' reach.
    #[test]
    fn a_wider_track_wants_longer_shafts() {
        let catalogue = builtin();
        let mut car = trim(&catalogue, "pipit.1-5").car.clone();
        let wide = by_id(&catalogue, "pipit.front-subframe.wide").unwrap();
        let subframe = crate::items::find_mut(&catalogue, &mut car, Kind::FrontSubframe).unwrap();
        subframe.def = wide;
        let says = says(&catalogue, &car);
        assert!(
            says.iter()
                .any(|why| why.starts_with("The front left drive shaft doesn't reach")),
            "{says:?}"
        );
    }

    /// A drive shaft goes to the hub beside the spring: a damper standing over the axle is in its way.
    #[test]
    fn a_damper_over_the_axle_is_in_a_shafts_way() {
        let says = with("vireo.1-6", |catalogue| {
            let d = by_id(catalogue, "vireo.damper.front").unwrap();
            if let Does::Damper(damper) = &mut catalogue.defs[d].does {
                damper.beside = 0.0;
            }
        });
        assert!(
            (says.iter()).any(|why| why.starts_with("The front right drive shaft hits the front")),
            "{says:?}"
        );
    }

    /// Every factory car's shafts are drawn and checked from what turns them to its hubs: a pair for
    /// each driven axle, a prop shaft where both are, or the engine's at the other end of the car.
    #[test]
    fn every_drive_has_its_ends() {
        let catalogue = builtin();
        for trim in &catalogue.trims {
            let line = crate::items::driveline(&catalogue, &trim.car);
            let Does::Chassis(c) = trim.car.def(&catalogue).does else {
                unreachable!()
            };
            let drive = drive(&catalogue, &catalogue.chassis[c], &trim.car);
            for (axle, sides) in drive.sides.iter().enumerate() {
                assert_eq!(
                    sides.is_some(),
                    line.drive.drives(axle),
                    "{}'s axle {axle}",
                    trim.id
                );
            }
            let [_, _, prop] = crate::items::shafts(&catalogue, &trim.car);
            assert_eq!(drive.prop.is_some(), prop.is_some(), "{}", trim.id);
            assert!(drive.mount.is_some(), "{}", trim.id);
            for [left, right] in drive.sides.into_iter().flatten() {
                assert!(left.x < right.x && left.y == right.y, "{}", trim.id);
            }
        }
    }
}
