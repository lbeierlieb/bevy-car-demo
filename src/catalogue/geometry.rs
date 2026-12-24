//! The parts' geometry (`Catalogue::geometry`): what their files say, a body's space measured off
//! its model (`files::Space`), and what the engines' and gearboxes' figures make
//! (`geometry::engine`). Only the server has it; it's no part of the catalogue's fingerprint nor
//! of its message.

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy::math::Vec3;

use super::files::{Contents, Slots};
use super::items::{RADIATOR_FANS, bellhousing_mount, engine_mount, head_mount};
use super::roles::Role;
use super::{Catalogue, INTERCOOLER, RADIATOR, Shared};
use crate::car::CarSetup;
use crate::geometry::engine::{Measured, frame, gearbox, gearbox_ends, seat};
use crate::geometry::exhaust;
use crate::geometry::fit::{Geometries, placed};
use crate::geometry::{
    Geometry, Point, Pose, Shape, Solid, brakes, cooling, shafts, suspension, wheels,
};
use crate::items::{Does, Kind, PartDef, Size};
use crate::physics::engine::parts::{Change, Effect, Field};

/// For each chassis, where the mounts made for it put each family's crankshaft
/// (`Chassis::seats`): the mounts on the subframes that go under its shell.
pub fn seats(catalogue: &mut Catalogue, contents: &Contents) {
    let offers = |slots: &Slots, role| slots.get(role).and_then(|place| place.mount.clone());
    let shells = super::chassis::shells(contents);
    for (chassis, shell) in catalogue.chassis.iter_mut().zip(shells) {
        let under = offers(&shell.data.slots, Role::FrontSubframe);
        let mounts: Vec<String> = (contents.front_subframes.iter())
            .filter(|subframe| {
                under
                    .iter()
                    .any(|mount| subframe.interfaces.contains(mount))
            })
            .filter_map(|subframe| offers(&subframe.data.slots, Role::EngineMounts))
            .collect();
        for made in &contents.engine_mounts {
            let goes = made.interfaces.iter().any(|on| mounts.contains(on));
            let family = (catalogue.families.iter())
                .position(|family| goes && family.id == made.data.family);
            let Some(f) = family.filter(|f| chassis.seats.iter().all(|(of, _)| of != f)) else {
                continue;
            };
            let usual = seat(&chassis.body, &chassis.bay, &catalogue.families[f]);
            let moved = made.data.moved;
            let at = std::array::from_fn(|n| usual[n] + moved[n]);
            chassis.seats.push((f, at));
        }
    }
}

/// Every part's geometry, or what's wrong with what the files say of it.
pub fn all(catalogue: &Catalogue, contents: &Contents) -> Result<Geometries, String> {
    let mut all = vec![None; catalogue.defs.len()];
    for (d, def) in catalogue.defs.iter().enumerate() {
        all[d] = figured(catalogue, def).map(Arc::new);
    }
    let place = |id: &str| catalogue.defs.iter().position(|def| def.id == id);
    let mut said = Vec::new();
    let shells = super::chassis::shells(contents);
    for space in &contents.spaces {
        for shell in shells
            .iter()
            .filter(|shell| space.parts.contains_key(&shell.id))
        {
            let model = super::models::find(&shell.data.model).unwrap_or(0);
            if format!("{model:016x}") != space.model {
                return Err(format!(
                    "{}: it was measured off another body model than the {}'s now: run \
                     tools/models/space.py",
                    space.file, shell.name
                ));
            }
        }
        for (id, geometry) in &space.parts {
            let d = place(id).ok_or_else(|| format!("{}: there's no part {id}", space.file))?;
            said.push((d, space.file.as_str(), geometry));
        }
    }
    for (id, file, geometry) in contents.geometries() {
        // (A part's own file goes before its body's space.)
        if let Some(d) = place(id) {
            said.push((d, file, geometry));
        }
    }
    for (d, file, geometry) in said {
        let made = geometry.made().map_err(|why| format!("{file}: {why}"))?;
        all[d] = Some(Arc::new(made));
    }
    // A panel after another's shape takes its room.
    for panel in &contents.panels {
        let like = panel.data.like.as_deref().and_then(place);
        if let (Some(d), Some(like), None) = (place(&panel.id), like, &panel.geometry) {
            all[d] = all[like].clone();
        }
    }
    for (d, def) in catalogue.defs.iter().enumerate() {
        if let Does::Chassis(c) = def.does {
            let own = all[d]
                .take()
                .map_or_else(Geometry::default, |own| (*own).clone());
            let mut shapes = own.shapes.clone();
            let made = &catalogue.chassis[c];
            shapes.extend(cooling::support(&made.cooling, made.wheelbase));
            let mut points = own.points.clone();
            points.extend(cooling::points(made));
            // (The tank says itself where in the shell it is.)
            let tank = def.slots.iter().find(|slot| slot.kind == Kind::FuelTank);
            if let Some(mount) = tank.and_then(|slot| slot.mount.as_deref()) {
                points.push(point("fuel tank", mount, Pose::HERE));
            }
            all[d] = Some(Arc::new(Geometry {
                points,
                shapes,
                ..own
            }));
        }
    }
    // An engine's place under a car's bonnet is the bay's: the subframes it's mounted on have a
    // point for it, and the mounts one for each family's crankshaft.
    for (d, def) in catalogue.defs.iter().enumerate() {
        if let Does::EngineMounts { family } = def.does {
            let own = all[d]
                .take()
                .map_or_else(Geometry::default, |own| (*own).clone());
            let mut points = own.points.clone();
            points.extend(mounted(catalogue, d, family));
            let made = (contents.engine_mounts.iter()).find(|product| product.id == def.id);
            let reach = made.map_or(0.0, |product| product.data.gearbox / 1000.0);
            // (Its brackets, of the family's first engine.)
            let mut shapes = own.shapes.clone();
            if let Some(at) = points.last() {
                let made = &catalogue.families[family];
                let engine = Measured::of(made, &made.versions[0].block);
                let across = at.pose.axes.x_axis.x.abs() > 0.5;
                shapes.extend(engine.mounts(across).iter().map(|solid| Shape {
                    name: "engine mount".into(),
                    solid: solid.placed(&at.pose),
                    margin: 0.0,
                }));
            }
            all[d] = Some(Arc::new(Geometry {
                points,
                shapes,
                reach,
                ..own
            }));
        }
    }
    pedal_box(catalogue, contents, &mut all);
    axle_drives(catalogue, &mut all);
    corners(catalogue, contents, &mut all);
    let mut geometries = Geometries(all, sizes(catalogue));
    room_to_steer(catalogue, &mut geometries);
    Ok(geometries)
}

/// Where each shell (for its front axle) and rear subframe with a place for an axle drive has it.
fn axle_drives(catalogue: &Catalogue, all: &mut [Option<Arc<Geometry>>]) {
    for shell in &catalogue.defs {
        let Does::Chassis(c) = shell.does else {
            continue;
        };
        for (d, def) in catalogue.defs.iter().enumerate() {
            let axle = match def.kind {
                Kind::Chassis if std::ptr::eq(def, shell) => 0,
                Kind::RearSubframe if shell.slots.iter().any(|slot| slot.takes(def)) => 1,
                _ => continue,
            };
            let slot = def.slots.iter().find(|slot| slot.kind == Kind::AxleDrive);
            let Some(mount) = slot.and_then(|slot| slot.mount.as_deref()) else {
                continue;
            };
            let at = shafts::axle_drive_at(&catalogue.chassis[c], axle);
            let own = all[d].take();
            let mut own = own.map_or_else(Geometry::default, |own| (*own).clone());
            own.points.push(point("axle drive", mount, at));
            all[d] = Some(Arc::new(own));
        }
    }
}

/// Where the brakes' booster bolts to each shell (without a place for one, the master cylinder),
/// and the master cylinder to each booster.
fn pedal_box(catalogue: &Catalogue, contents: &Contents, all: &mut [Option<Arc<Geometry>>]) {
    for (d, def) in catalogue.defs.iter().enumerate() {
        let made = match def.does {
            Does::Chassis(c) => {
                let made = &catalogue.chassis[c];
                let slot = |kind: Kind| def.slots.iter().find(|slot| slot.kind == kind);
                let slot = slot(Kind::Booster).or(slot(Kind::MasterCylinder));
                let mount = slot.and_then(|slot| slot.mount.clone());
                mount.map(|mount| {
                    let at = brakes::on_the_shell(made.brakes_at, made.wheelbase);
                    point("brake pedal's rod", &mount, at)
                })
            }
            Does::Booster(booster) => (contents.boosters.iter())
                .find(|product| product.id == def.id)
                .map(|product| {
                    let at = Pose::shifted(Vec3::X * booster.depth / 1000.0);
                    point("master cylinder", &product.data.master, at)
                }),
            _ => None,
        };
        let Some(made) = made else { continue };
        let own = all[d].take();
        let mut own = own.map_or_else(Geometry::default, |own| (*own).clone());
        own.points.push(made);
        all[d] = Some(Arc::new(own));
    }
}

/// The rims' and the tires' geometry, each size's own.
fn sizes(catalogue: &Catalogue) -> BTreeMap<(usize, usize), Arc<Geometry>> {
    let mut all = BTreeMap::new();
    let bead = |diameter: u8, at: f32| {
        let bead = format!("bead.{diameter}");
        point("bead seats", &bead, Pose::shifted(Vec3::X * at))
    };
    let shape = |name: &str, solid| Shape {
        name: name.into(),
        solid,
        margin: 0.0,
    };
    for (d, def) in catalogue.defs.iter().enumerate() {
        for (v, made) in def.variants.iter().enumerate() {
            let geometry = match made.size {
                Size::Rim(rim) => Geometry {
                    points: vec![bead(rim.diameter, -f32::from(rim.et) / 1000.0)],
                    shapes: (wheels::rim(&rim).into_iter())
                        .map(|(name, solid)| shape(name, solid))
                        .collect(),
                    ..Geometry::default()
                },
                Size::Tire(tire) => Geometry {
                    held: Some(bead(tire.rim, 0.0)),
                    shapes: wheels::tire(&tire).map(|solid| shape("tire", solid)).into(),
                    ..Geometry::default()
                },
                Size::Bar(_) | Size::Spring(_) => match suspension::alone(def, v) {
                    Some(alone) => alone,
                    None => continue,
                },
                Size::Damper(_) | Size::Ratio(_) => continue,
            };
            all.insert((d, v), Arc::new(geometry));
        }
    }
    all
}

/// The corners: where the arms on each subframe hold the uprights, and the uprights' and hubs'
/// own.
fn corners(catalogue: &Catalogue, contents: &Contents, all: &mut [Option<Arc<Geometry>>]) {
    let mut add = |d: usize, change: &mut dyn FnMut(&mut Geometry)| {
        let own = all[d].take();
        let mut own = own.map_or_else(Geometry::default, |own| (*own).clone());
        change(&mut own);
        all[d] = Some(Arc::new(own));
    };
    let on = |mount: &Option<String>, def: &PartDef| {
        mount
            .as_ref()
            .is_some_and(|mount| def.mounts.contains(mount))
    };
    for shell in &catalogue.defs {
        let Does::Chassis(c) = shell.does else {
            continue;
        };
        let made = &catalogue.chassis[c];
        let Some(base) = crate::items::base_trim(catalogue, c) else {
            continue;
        };
        let linkages = crate::items::linkages(catalogue, &base.car);
        let slots = |kind: Kind| shell.slots.iter().filter(move |slot| slot.kind == kind);
        for (axle, frame) in [Kind::FrontSubframe, Kind::RearSubframe]
            .into_iter()
            .enumerate()
        {
            let Some(knuckles) = slots(Kind::Knuckle).nth(2 * axle).map(|slot| &slot.mount) else {
                continue;
            };
            let along = [-0.5, 0.5][axle] * made.wheelbase;
            let height = made.wheels[axle].tire.radius();
            for (d, subframe) in catalogue.defs.iter().enumerate() {
                if !slots(frame).any(|slot| slot.takes(subframe)) {
                    continue;
                }
                let wider = match subframe.does {
                    Does::FrontSubframe { wider, .. } | Does::RearSubframe { wider, .. } => wider,
                    _ => 0.0,
                };
                let x = (made.track[axle] + wider) / 2.0 - made.offset[axle];
                add(d, &mut |own| {
                    let end = ["front", "rear"][axle];
                    for (side, sign) in [("left", -1.0), ("right", 1.0)] {
                        let at = Vec3::new(sign * x, height, along);
                        let pose = match side {
                            "left" => Pose::mirrored(at),
                            _ => Pose::shifted(at),
                        };
                        let name = format!("{end} {side} upright");
                        let mount = knuckles.as_deref().unwrap_or_default();
                        own.points.push(point(&name, mount, pose));
                    }
                });
            }
            for (d, def) in catalogue.defs.iter().enumerate() {
                let Does::Knuckle(steers) = def.does else {
                    continue;
                };
                if !on(knuckles, def) {
                    continue;
                }
                let offset = made.offset[axle];
                let made = contents
                    .knuckles
                    .iter()
                    .find(|product| product.id == def.id);
                let caliper = made.map(|product| product.data.caliper.clone());
                let joints = made.and_then(|product| product.data.joints).map(|joints| {
                    let at = |[out, up]: [f32; 2]| Vec3::new(out, up, 0.0) / 1000.0;
                    [at(joints.lower), at(joints.upper)]
                });
                let (points, figured) =
                    wheels::upright(linkages[axle], offset, steers.is_some(), joints);
                add(d, &mut |own| {
                    let mount = knuckles.as_deref().unwrap_or_default();
                    own.held = Some(point("arms", mount, Pose::HERE));
                    for slot in def.slots.iter().filter(|slot| slot.kind == Kind::Hub) {
                        let hub = slot.mount.as_deref().unwrap_or_default();
                        own.points.push(point("hub", hub, Pose::HERE));
                    }
                    if let Some(caliper) = &caliper {
                        let at = Pose::shifted(brakes::MOUNT);
                        own.points.push(point("caliper", caliper, at));
                    }
                    for (name, at) in &points {
                        own.points.push(Point {
                            name: (*name).into(),
                            interface: None,
                            pose: Pose::shifted(*at),
                            opening: None,
                        });
                    }
                    own.shapes.extend(figured.shapes.iter().cloned());
                });
            }
        }
    }
    for (d, def) in catalogue.defs.iter().enumerate() {
        let Does::Hub(hub) = def.does else { continue };
        let made = contents.hubs.iter().find(|product| product.id == def.id);
        let splines = made.and_then(|product| product.data.splines.clone());
        add(d, &mut |own| {
            let face = Pose::shifted(Vec3::X * hub.face);
            // (The wheel's and the disc's: both go over the same studs.)
            own.points
                .push(point("wheel", &hub.bolts.interface(), face));
            if let (Some(splines), Some(inwards)) =
                (&splines, Pose::new(Vec3::X * -0.04, Vec3::NEG_X, Vec3::Y))
            {
                own.points.push(point("drive shaft", splines, inwards));
            }
            // (Its flange a little wider than its studs' circle.)
            let circle = f32::from(hub.bolts.circle.max(hub.bore)) / 10_000.0;
            own.shapes.push(Shape {
                name: "hub".into(),
                solid: Solid::Cylinder {
                    from: Vec3::X * -0.04,
                    to: Vec3::X * hub.face,
                    radius: circle / 2.0 + 0.012,
                },
                margin: 0.0,
            });
        });
    }
}

/// Every shell's wells with the room its factory cars need to steer and over a bump
/// (`wheels::with_room_to_steer`).
fn room_to_steer(catalogue: &Catalogue, geometries: &mut Geometries) {
    let mut catalogue = catalogue.clone();
    catalogue.geometry = geometries.clone();
    let catalogue = Shared::new(catalogue);
    for trim in &catalogue.trims {
        let placed = placed(&catalogue, &trim.car);
        let Some(setup) = CarSetup::looked_at(&catalogue, &trim.car, &[]) else {
            continue;
        };
        let Some(own) = &mut geometries.0[trim.car.def] else {
            continue;
        };
        for well in &mut Arc::make_mut(own).wells {
            wheels::with_room_to_steer(&catalogue, &trim.car, &placed, &setup, well);
        }
    }
}

/// The mounts `d` for `family`: where they hold its crankshaft, in the body's design frame (the
/// subframe's own, whose they are).
fn mounted(catalogue: &Catalogue, d: usize, family: usize) -> Option<Point> {
    let holds = |def: &crate::items::PartDef, kind: Kind, on: usize| {
        (def.slots.iter()).any(|slot| slot.kind == kind && slot.takes(&catalogue.defs[on]))
    };
    let made = &catalogue.families[family];
    let at = catalogue
        .defs
        .iter()
        .enumerate()
        .find_map(|(s, subframe)| {
            if !holds(subframe, Kind::EngineMounts, d) {
                return None;
            }
            let kind = subframe.kind;
            let shell = (catalogue.defs.iter())
                .find(|def| matches!(def.does, Does::Chassis(_)) && holds(def, kind, s))?;
            let Does::Chassis(c) = shell.does else {
                return None;
            };
            let chassis = &catalogue.chassis[c];
            let bay = match &subframe.does {
                Does::EngineSubframe(bay) => bay,
                _ => &chassis.bay,
            };
            let seat = chassis.engine_seat(bay, family, made);
            Some(frame(&chassis.body, &chassis.wheels(), bay, seat))
        })?;
    Some(point("crankshaft", &engine_mount(&made.id), at))
}

fn point(name: &str, interface: &str, pose: Pose) -> Point {
    Point {
        name: name.into(),
        interface: Some(interface.into()),
        pose,
        opening: None,
    }
}

/// The geometry a part's figures make, if it's one of the kinds drawn from them.
fn figured(catalogue: &Catalogue, def: &PartDef) -> Option<Geometry> {
    let taking = |shapes| {
        Some(Geometry {
            shapes,
            ..Geometry::default()
        })
    };
    if let Some(addon) = &def.addon {
        let angle = def.knobs.first().map_or(0.0, |knob| knob.default);
        let shape = |(name, solid): (&str, Solid)| Shape {
            name: name.into(),
            solid,
            margin: 0.0,
        };
        return Some(Geometry {
            shapes: addon.room(angle).into_iter().map(shape).collect(),
            arches: addon.arch().into_iter().collect(),
            ..Geometry::default()
        });
    }
    match def.does {
        Does::Caliper(caliper) => taking(brakes::caliper(&caliper)),
        Does::Disc(disc) => taking(brakes::disc(&disc)),
        Does::Booster(booster) => taking(brakes::booster(&booster)),
        Does::FuelTank(tank) => Some(Geometry {
            held: (def.mounts.first()).map(|mount| point("shell", mount, Pose::HERE)),
            shapes: vec![Shape {
                name: "fuel tank".into(),
                solid: tank.solid(),
                margin: 0.0,
            }],
            ..Geometry::default()
        }),
        Does::Fans(fans) => Some(Geometry {
            held: Some(point("shroud", RADIATOR_FANS, Pose::HERE)),
            shapes: cooling::fans(&fans),
            ..Geometry::default()
        }),
        Does::EnginePart { slot, part } if [RADIATOR, INTERCOOLER].contains(&slot) => {
            let effects = &catalogue.slots[slot].parts[part].effects;
            let (interface, points, shapes) = effects.iter().find_map(|effect| match effect {
                Effect::Radiator(made) => {
                    let fans = point("fans", RADIATOR_FANS, cooling::back(made));
                    Some((cooling::RADIATOR, vec![fans], cooling::radiator(made)))
                }
                Effect::Cooler(made) => {
                    let interface = made.layout.interface();
                    Some((interface, Vec::new(), cooling::intercooler(made)))
                }
                _ => None,
            })?;
            Some(Geometry {
                held: Some(point("foot", interface, Pose::HERE)),
                points,
                shapes,
                ..Geometry::default()
            })
        }
        Does::Damper(_) | Does::TopMounts(_) => suspension::alone(def, 0),
        // (On the booster, or on the shell of a car without a place for one.)
        Does::MasterCylinder(master) => Some(Geometry {
            held: (def.mounts.first()).map(|mount| point("flange", mount, Pose::HERE)),
            shapes: brakes::master_cylinder(&master),
            ..Geometry::default()
        }),
        Does::Block { family, version } => {
            let family = &catalogue.families[family];
            let engine = Measured::of(family, &family.versions[version].block);
            Some(Geometry {
                points: vec![
                    point("head", &head_mount(&family.id), engine.head_at()),
                    point(
                        "bellhousing",
                        &bellhousing_mount(&family.bellhousing),
                        engine.bell_at(),
                    ),
                ],
                shapes: engine.shapes().block,
                ..Geometry::default()
            })
        }
        Does::Head { family, head } => Some(Geometry {
            shapes: with_head(catalogue, family, head)?.shapes().head,
            ..Geometry::default()
        }),
        Does::Manifold { family, manifold } => {
            let made = &catalogue.families[family];
            // (On the head of the first engine with it, else of the family's first.)
            let version = (made.versions.iter())
                .find(|version| version.preset.manifold == manifold)
                .or(made.versions.first())?;
            let engine = Measured::of(made, &version.block);
            Some(Geometry {
                shapes: engine.exhaust(made.manifolds[manifold].manifold.made),
                ..Geometry::default()
            })
        }
        Does::EnginePart { slot, part } if slot == super::parts::INTAKE_MANIFOLD => {
            let (engine, stock) = (catalogue.families.iter()).find_map(|family| {
                let version = (family.versions.iter())
                    .find(|version| version.preset.chosen.get(slot) == Some(&part))?;
                Some((Measured::of(family, &version.block), &version.block))
            })?;
            let runners = (catalogue.slots[slot].parts[part].effects.iter())
                .find_map(|effect| match effect {
                    Effect::Change {
                        field: Field::RunnerLength,
                        change: Change::To(long),
                        ..
                    } => Some(*long),
                    _ => None,
                })
                .unwrap_or(stock.intake.runner_length);
            Some(Geometry {
                shapes: vec![engine.intake(runners)],
                ..Geometry::default()
            })
        }
        Does::Gearbox(g) => {
            let made = &catalogue.gearboxes[g];
            let ends = gearbox_ends(made.kind, &made.case);
            let at = |name: &str, interface: Option<&String>, at: Vec3, to: Vec3| Point {
                name: name.into(),
                interface: interface.cloned(),
                pose: Pose::new(at, to, Vec3::Y).unwrap_or(Pose::shifted(at)),
                opening: None,
            };
            let mut points = vec![at("mount", None, ends.mount, Vec3::X)];
            for side in ends.sides.into_iter().flatten() {
                let to = side - Vec3::from(made.case.axle.unwrap_or_default()) / 1000.0;
                points.push(at("drive shaft", made.drive_shafts.as_ref(), side, to));
            }
            if let (Some(flange), Some(there)) = (&made.prop_shaft, ends.prop) {
                let to = match made.kind {
                    crate::chassis::GearboxKind::Transverse => Vec3::NEG_Z,
                    _ => Vec3::X,
                };
                points.push(at("prop shaft", Some(flange), there, to));
            }
            Some(Geometry {
                held: Some(point(
                    "bellhousing",
                    &bellhousing_mount(&made.bellhousing),
                    Pose::HERE,
                )),
                points,
                shapes: gearbox(made.kind, &made.case),
                ..Geometry::default()
            })
        }
        Does::AxleDrive(ref made) => {
            let nose = Vec3::X * made.case.nose / 1000.0;
            let half = Vec3::Z * made.case.wide / 2000.0;
            let side = |half: Vec3| Pose::new(half, half, Vec3::Y).unwrap_or(Pose::HERE);
            Some(Geometry {
                points: vec![
                    point("prop shaft", &made.prop_shaft, Pose::shifted(nose)),
                    point("drive shaft", &made.drive_shafts, side(-half)),
                    point("drive shaft", &made.drive_shafts, side(half)),
                ],
                shapes: shafts::axle_drive(&made.case),
                ..Geometry::default()
            })
        }
        Does::DriveShafts(_) | Does::PropShaft(_) => shafts::alone(&def.does),
        Does::Piping(ref made) => Some(exhaust::geometry(made, def.kind)),
        _ => None,
    }
}

/// The engine of `family` the factory builds with its head `head` (the first with a bore as the
/// head's, where none has it).
fn with_head(catalogue: &Catalogue, family: usize, head: usize) -> Option<Measured> {
    let made = &catalogue.families[family];
    let version = (made.versions.iter())
        .find(|version| version.preset.head == head)
        .or(made.versions.first())?;
    Some(Measured::of(made, &version.block))
}
