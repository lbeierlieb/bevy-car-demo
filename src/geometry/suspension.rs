//! Where a corner's damper and spring are, and an axle's anti-roll bar, of the parts' own figures
//! (`physics::springs`) and the linkage as it stands (`CornerPose`): what's checked (`fit`) and
//! what's drawn (`visuals`) is the same.
//!
//! The simulation has a spring's line from the arm (or the axle, or a strut's seat) to the body
//! (`CornerPose::spring_bottom`, `spring_top`) and nothing of what's on it. A damper lies along
//! that line, its rod up to the top mount, the spring round it from its seat; a strut's line runs
//! from where its knuckle clamps it (`Damper::foot`), so that it stands clear of the tire, and is
//! as long. A live axle's leaf spring goes from eye to eye under it, its damper beside that.

use bevy::prelude::*;

#[cfg(any(test, server))]
use super::{Geometry, Pose, Shape, Solid};
use crate::chassis::BarRun;
use crate::physics::springs::{Damper, Spring, Sprung, TOP};
use crate::physics::suspension::{ArmGeometry, CornerPose, Linkage};

/// Where a live axle's damper is from its spring: further in, and behind the axle (m).
const BESIDE_THE_LEAF: Vec3 = Vec3::new(-0.09, 0.0, 0.1);
/// A top mount: how wide (its radius) and how thick (m).
const MOUNT: [f32; 2] = [0.05, 0.022];
/// How far along the lower arm, from the body, a bar's link holds it.
const LINK: f32 = 0.72;

/// A corner's damper and spring where they are, in the frame of the pose they're worked out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    /// The damper's lower end (a strut's: its clamp), the end of its body, and where its rod's end
    /// is held.
    pub foot: Vec3,
    pub body: Vec3,
    pub head: Vec3,
    /// A coil's ends: on its seat, and as far up as it reaches.
    pub coil: [Vec3; 2],
    /// The middle of a leaf spring, and its eyes (the front one first).
    pub leaf: [Vec3; 3],
}

impl Stand {
    /// The line's way up.
    pub fn along(&self) -> Vec3 {
        (self.head - self.foot).normalize_or(Vec3::Y)
    }
}

/// What's at a corner, as `stand` needs it: the spring in its size and the damper, each if
/// there's one, and the damper's perch (mm up).
#[derive(Clone, Copy, Debug, Default)]
pub struct Fitted {
    pub spring: Option<(Spring, Sprung)>,
    pub damper: Option<Damper>,
    pub perch: f32,
    /// How far in the top mounts are pushed from where the body has them (m): camber plates do that,
    /// for the camber past what the knuckle's own bolts give (`plated`).
    pub plated: f32,
}

/// `Fitted::plated` of `build`'s front, with camber plates or without (`plates`): a strut leans with
/// its wheel about the hub.
pub fn plated(build: &crate::chassis::CarBuild, linkage: Linkage, plates: bool) -> f32 {
    if linkage != Linkage::Strut || !plates {
        return 0.0;
    }
    let [low, high] = build.chassis().cambers[0];
    let past = build.camber[0] - build.camber[0].clamp(low, high);
    let made = ArmGeometry::of(linkage);
    crate::maths::tan(-past.to_radians()) * (made.spring_top.y - made.wheel_center.y)
}

/// Where `fitted` is with the corner of the `side` (+1 right, -1 left) as `pose` has it. `out`: how
/// far the wheel's middle is out of the knuckle's bearing (m).
pub fn stand(linkage: Linkage, pose: &CornerPose, side: f32, out: f32, fitted: &Fitted) -> Stand {
    let mm = |mm: f32| mm / 1000.0;
    let long = pose.spring_length();
    let beside = Vec3::Z * fitted.damper.map_or(0.0, |damper| mm(damper.beside));
    let mut top = pose.spring_top - Vec3::X * (side * fitted.plated) + beside;
    let line = |from: Vec3| (top - from).normalize_or(Vec3::Y);
    let clamp = (fitted.damper)
        .and_then(|damper| damper.foot)
        .map(|[x, y]| {
            let bearing = pose.wheel_center - pose.upright * Vec3::X * (side * out);
            bearing + pose.upright * Vec3::new(side * mm(x), mm(y), 0.0)
        });
    let along = line(clamp.unwrap_or(pose.spring_bottom + beside));
    let mut foot = top - along * long;
    if linkage == Linkage::LiveAxle {
        let beside = BESIDE_THE_LEAF * Vec3::new(side, 1.0, 1.0);
        (foot, top) = (foot + beside, top + beside);
    }
    let head = top - along * TOP;
    let (body, seat) = (fitted.damper).map_or((0.0, 0.0), |damper| {
        (mm(damper.body[0]), mm(damper.seat + fitted.perch))
    });
    let free = fitted.spring.map_or(0.0, |(_, size)| size.free);
    let bottom = foot + along * seat;
    let reach = free.min(bottom.distance(head));
    // (The rear eye hangs on a shackle as high as the front one.)
    let front = pose.lower_pivot;
    let eyes = match fitted.spring {
        Some((Spring::Leaf { eyes, .. }, _)) => eyes.map(mm),
        _ => [0.0; 2],
    };
    let axle = front.z + eyes[0];
    Stand {
        foot: clamp.unwrap_or(foot),
        body: foot + along * body,
        head,
        coil: [bottom, bottom + along * reach],
        leaf: [pose.spring_bottom, front, front.with_z(axle + eyes[1])],
    }
}

/// The room `fitted` takes at a corner where it `stand`s: the damper's shapes, and the spring's. All
/// of a strut is "the strut", the spring round it too.
#[cfg(any(test, server))]
pub fn room(linkage: Linkage, at: &Stand, fitted: &Fitted) -> [Vec<Shape>; 2] {
    let strut = linkage == Linkage::Strut;
    let shape = |name: &str, solid| Shape {
        name: if strut { "strut".into() } else { name.into() },
        solid,
        margin: 0.0,
    };
    let rod = |from: Vec3, to: Vec3, radius: f32| Solid::Cylinder { from, to, radius };
    let damper = fitted.damper.map_or(Vec::new(), |damper| {
        vec![
            shape("damper", rod(at.foot, at.body, damper.body[1] / 2000.0)),
            shape("damper", rod(at.body, at.head, damper.rod / 2000.0)),
        ]
    });
    let spring = match fitted.spring {
        Some((Spring::Coil { inner, wire }, _)) => vec![shape(
            "spring",
            Solid::Ring {
                from: at.coil[0],
                to: at.coil[1],
                inner: inner / 2000.0,
                outer: (inner / 2.0 + wire) / 1000.0,
            },
        )],
        Some((
            Spring::Leaf {
                leaves,
                width,
                thick,
                ..
            },
            _,
        )) => (at.leaf[1..].iter())
            .filter_map(|&eye| {
                let pose = Pose::new((at.leaf[0] + eye) / 2.0, eye - at.leaf[0], Vec3::Y)?;
                // (The shorter leaves end before the eyes.)
                let deep = thick * (f32::from(leaves) + 1.0) / 2.0;
                let long = at.leaf[0].distance(eye);
                let size = Vec3::new(long, deep / 1000.0, width / 1000.0);
                Some(shape("leaf spring", Solid::Box { pose, size }))
            })
            .collect(),
        None => Vec::new(),
    };
    [damper, spring]
}

/// How far a strut's body goes on down past its line's lower end to its clamp (m), on its own; a
/// shock absorber's ends there.
#[cfg(any(test, server, editors))]
pub fn tail(damper: &Damper) -> f32 {
    if damper.foot.is_some() { 0.1 } else { 0.0 }
}

/// The top mount over a damper's upper end: from where to where it goes, and its radius (m).
pub fn mount(at: &Stand) -> (Vec3, Vec3, f32) {
    let [radius, thick] = MOUNT;
    (at.head, at.head + at.along() * thick, radius)
}

/// The room it takes.
#[cfg(any(test, server))]
pub fn top_mount(at: &Stand) -> Solid {
    let (from, to, radius) = mount(at);
    Solid::Cylinder { from, to, radius }
}

/// Where the top ends of an axle's spring lines are in a car's body's frame, on the right (m): out
/// from the middle, up from the ground. `arms`: the track as its arms have it (`items::arms_track`),
/// on wheels of `radius`.
pub fn top(linkage: Linkage, arms: f32, radius: f32) -> Vec2 {
    let made = ArmGeometry::of(linkage);
    made.spring_top - made.wheel_center + Vec2::new(arms / 2.0, radius)
}

/// An anti-roll bar's ends on the `side` (+1 right, -1 left): of its straight, which turns on the
/// body, and of the lever from there, where its link holds the lower arm. `axle`: the middle of the
/// axle on the ground, in the pose's frame.
pub fn bar_end(
    run: &BarRun,
    linkage: Linkage,
    pose: &CornerPose,
    axle: Vec3,
    side: f32,
) -> [Vec3; 2] {
    let end = axle + Vec3::new(side * run.reach, run.up, run.back);
    let link = match linkage {
        // (To the beam.)
        Linkage::LiveAxle => pose.spring_bottom.with_x(side * run.reach),
        _ => pose.lower_pivot.lerp(pose.lower_ball, LINK),
    };
    [end, link]
}

/// A damper, a spring, a bar or a pair of top mounts on its own, in the size `variant`: standing
/// upright on its lower end (a damper pulled halfway out), a bar as it lies in its car, about the
/// middle of its axle on the ground.
#[cfg(any(test, server))]
pub fn alone(def: &crate::items::PartDef, variant: usize) -> Option<Geometry> {
    use crate::items::{Does, Size};
    let size = def.variants.get(variant).map(|made| made.size);
    let point = |name: &str, at: Vec3| super::Point {
        name: name.into(),
        interface: None,
        pose: Pose::shifted(at),
        opening: None,
    };
    let shape = |name: &str, solid| Shape {
        name: name.into(),
        solid,
        margin: 0.0,
    };
    let up = |mm: f32| Vec3::Y * mm / 1000.0;
    let (points, shapes) = match (&def.does, size) {
        (Does::Damper(damper), _) => {
            let head = up((damper.long[0] + damper.long[1]) / 2.0);
            let foot = Vec3::NEG_Y * tail(damper);
            let at = Stand {
                foot,
                body: up(damper.body[0]),
                head,
                coil: [Vec3::ZERO; 2],
                leaf: [Vec3::ZERO; 3],
            };
            let fitted = Fitted {
                damper: Some(*damper),
                ..default()
            };
            let [shapes, _] = room(Linkage::Wishbone, &at, &fitted);
            let points = vec![
                point("lower end", foot),
                point("spring's seat", up(damper.seat)),
                point("top mount", head),
            ];
            (points, shapes)
        }
        (Does::Spring { made, .. }, Some(Size::Spring(size))) => {
            let long = Vec3::Y * size.free;
            let eyes = match made {
                Spring::Leaf { eyes, .. } => eyes.map(|eye| eye / 1000.0),
                Spring::Coil { .. } => [0.0; 2],
            };
            let at = Stand {
                foot: Vec3::ZERO,
                body: Vec3::ZERO,
                head: long,
                coil: [Vec3::ZERO, long],
                leaf: [
                    Vec3::ZERO,
                    long - Vec3::Z * eyes[0],
                    long + Vec3::Z * eyes[1],
                ],
            };
            let fitted = Fitted {
                spring: Some((*made, size)),
                ..default()
            };
            let [_, shapes] = room(Linkage::Wishbone, &at, &fitted);
            let points = match made {
                Spring::Coil { .. } => {
                    vec![point("lower seat", Vec3::ZERO), point("upper seat", long)]
                }
                Spring::Leaf { .. } => vec![
                    point("axle's seat", at.leaf[0]),
                    point("front eye", at.leaf[1]),
                    point("rear eye", at.leaf[2]),
                ],
            };
            (points, shapes)
        }
        (Does::AntiRollBar { run, .. }, Some(Size::Bar(diameter))) => {
            let radius = f32::from(diameter) / 2000.0;
            let end = |side: f32| Vec3::new(side * run.reach, run.up, run.back);
            let link = |side: f32| Vec3::new(side * (run.reach + 0.1), run.up, 0.0);
            let path = vec![link(-1.0), end(-1.0), end(1.0), link(1.0)];
            let points = vec![
                point("left link", path[0]),
                point("left bush", path[1]),
                point("right bush", path[2]),
                point("right link", path[3]),
            ];
            let solid = Solid::Tube { path, radius };
            (points, vec![shape("anti-roll bar", solid)])
        }
        (Does::TopMounts(_), _) => {
            let pair = [-0.09, 0.09].map(|x| {
                let at = Vec3::X * x;
                let [radius, thick] = MOUNT;
                let solid = Solid::Cylinder {
                    from: at,
                    to: at + Vec3::Y * thick,
                    radius,
                };
                (point("rod's end", at), shape("top mount", solid))
            });
            pair.into_iter().unzip()
        }
        _ => return None,
    };
    Some(Geometry {
        points,
        shapes,
        ..default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::items::corner_parts;

    /// `trim`'s corner `n` with its wheel `up` (m) from the design height: its spring and damper, and
    /// where they are (about the centre of mass).
    fn at(setup: &CarSetup, n: usize, up: f32) -> (Fitted, Stand) {
        let catalogue = &setup.build.catalogue;
        let corner = corner_parts(catalogue, &setup.car)[n];
        let geometry = &setup.axle(n < 2).geometry;
        let side = if n.is_multiple_of(2) { -1.0 } else { 1.0 };
        let pose = geometry.pose(geometry.angle_at(up), 0.0, side, 0.0);
        let fitted = Fitted {
            spring: corner.spring_of(catalogue),
            damper: corner.damper_of(catalogue).map(|(damper, _)| damper),
            perch: setup.build.perches[n / 2].unwrap_or(0.0),
            plated: 0.0,
        };
        let out = setup.build.chassis().offset[n / 2];
        let stand = stand(geometry.linkage, &pose, side, out, &fitted);
        (fitted, stand)
    }

    /// Every factory damper is as long as its corner goes, from the bump stop to the droop stop, its
    /// body in it all the way; its spring is under its top mount with room for its turns, and as long
    /// as the simulation has it.
    #[test]
    fn factory_dampers_and_springs_reach_as_far_as_their_wheels_go() {
        let catalogue = crate::catalogue::builtin();
        let mut wrong = Vec::new();
        for trim in &catalogue.trims {
            let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
            for n in [1, 3] {
                let axle = setup.axle(n < 2);
                let mut say = |fine: bool, why: String| {
                    if !fine {
                        wrong.push(format!("{} {}: {why}", trim.id, crate::items::CORNERS[n]));
                    }
                };
                let stands = axle.stands;
                for up in [-0.12, stands, 0.12] {
                    let (fitted, at) = at(&setup, n, up);
                    let (damper, (spring, size)) = (fitted.damper.unwrap(), fitted.spring.unwrap());
                    let long = at.body.distance(at.head) * 1000.0 + damper.body[0];
                    let [closed, open] = damper.long;
                    say(
                        (closed - 1.0..=open + 1.0).contains(&long),
                        format!("the damper is {long:.0} mm at {up} of {closed} to {open}"),
                    );
                    let coil = at.coil[0].distance(at.coil[1]);
                    if let Spring::Coil { .. } = spring {
                        let solid = spring.solid(size.rate);
                        say(
                            coil > solid,
                            format!("the spring is {coil:.3} m at {up}, {solid:.3} solid"),
                        );
                        if up == stands {
                            // (What's left of its length is what holds the car up.)
                            let line = axle.rest_length - (size.free - coil);
                            let pose = axle.geometry.angle_at(up);
                            let pose = axle.geometry.pose(pose, 0.0, 1.0, 0.0);
                            say(
                                (line - pose.spring_length()).abs() < 1e-4,
                                format!("the spring's line is {line}, {}", pose.spring_length()),
                            );
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The hot trims stand lower than the base ones on their shorter springs, in the same body.
    #[test]
    fn hot_trims_stand_lower() {
        for (base, hot, by) in [
            ("vireo.1-6", "vireo.1-6r", 0.022),
            ("harlow.2-3t", "harlow.5-0", 0.022),
            ("harlow.2-3t", "harlow.5-0-drift", 0.036),
            ("shrike.3-6", "shrike.4-0-r", 0.022),
        ] {
            let [base, hot] = [base, hot].map(CarSetup::named);
            for front in [true, false] {
                let lower = hot.axle(front).stands - base.axle(front).stands;
                assert!((by - 0.004..by + 0.004).contains(&lower), "{lower}");
            }
        }
    }

    /// A wheel going up shortens the spring and slides the rod into the damper's body, whose length
    /// stays; a strut's foot stays in its knuckle.
    #[test]
    fn a_spring_shortens_and_a_rod_slides_in() {
        for trim in ["harlow.2-3t", "vireo.1-6"] {
            let setup = CarSetup::named(trim);
            let (_, low) = at(&setup, 1, -0.03);
            let (_, high) = at(&setup, 1, 0.05);
            let coil = |at: &Stand| at.coil[0].distance(at.coil[1]);
            let rod = |at: &Stand| at.body.distance(at.head);
            let body = |at: &Stand| at.foot.distance(at.body);
            let shorter = coil(&low) - coil(&high);
            assert!(shorter > 0.04, "{trim}: {shorter}");
            assert!((rod(&low) - rod(&high) - shorter).abs() < 1e-4, "{trim}");
            assert!((body(&low) - body(&high)).abs() < 0.002, "{trim}");
            assert!((low.head - high.head).length() < 0.01, "{trim}");
        }
    }
}
