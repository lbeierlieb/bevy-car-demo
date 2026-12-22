//! The parts' geometry (`Catalogue::geometry`): what their files say, a body's space measured off
//! its model (`files::Space`), and what the engines' and gearboxes' figures make
//! (`geometry::engine`). Only the server has it; it's no part of the catalogue's fingerprint nor
//! of its message.

use std::sync::Arc;

use super::Catalogue;
use super::files::{Contents, Slots};
use super::items::{bellhousing_mount, engine_mount, head_mount};
use super::roles::Role;
use crate::geometry::engine::{Measured, frame, gearbox, seat};
use crate::geometry::fit::Geometries;
use crate::geometry::{Geometry, Point, Pose, Shape};
use crate::items::{Does, Kind};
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
        all[d] = figured(catalogue, &def.does).map(Arc::new);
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
    for (d, def) in catalogue.defs.iter().enumerate() {
        if let Does::Chassis(c) = def.does {
            // (Drawn from its litres, not measured.)
            let own = all[d]
                .take()
                .map_or_else(Geometry::default, |own| (*own).clone());
            let mut shapes = own.shapes.clone();
            shapes.push(Shape {
                name: "fuel tank".into(),
                solid: crate::mechanicals::tank_box(&catalogue.chassis[c]),
                margin: 0.0,
            });
            all[d] = Some(Arc::new(Geometry { shapes, ..own }));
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
            all[d] = Some(Arc::new(Geometry { points, ..own }));
        }
    }
    Ok(Geometries(all))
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
fn figured(catalogue: &Catalogue, does: &Does) -> Option<Geometry> {
    match *does {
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
            Some(Geometry {
                held: Some(point(
                    "bellhousing",
                    &bellhousing_mount(&made.bellhousing),
                    Pose::HERE,
                )),
                shapes: gearbox(made.kind),
                ..Geometry::default()
            })
        }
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
