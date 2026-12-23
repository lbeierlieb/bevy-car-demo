//! The stock cars, put together from their files (`files::Trim`): each part a trim lists goes
//! into its place (`Role`), the engine in whole, then everything is set as the trim says. A
//! trim that doesn't make a car that runs and drives is refused, with its file and why.

use super::files::{self, Contents, Pick};
use super::items::find_part;
use super::roles::Role;
use super::{Shared, chassis};
use crate::items::{self, Does, Item, Kind, Trim, assemble};
use crate::physics::engine::parts::Parts;

/// Every chassis' stock cars, each chassis' in the order they're shown.
pub(super) fn all(catalogue: &Shared, contents: &Contents) -> Result<Vec<Trim>, String> {
    let mut trims = Vec::new();
    for shell in chassis::shells(contents) {
        for file in chassis::trims(contents, &shell.id) {
            let name = format!("{} {}", shell.name, file.name);
            let car = built(catalogue, contents, file, &name)
                .map_err(|why| format!("{}: {why}", file.file))?;
            trims.push(Trim {
                id: file.id.clone(),
                name,
                base: file.base,
                stock: file.stock,
                year: file.year,
                price: file.price,
                car,
            });
        }
    }
    Ok(trims)
}

/// A part a trim has, and for which place: its definition and variant.
struct Part {
    role: Role,
    def: usize,
    variant: usize,
}

/// The parts `file` lists, `name`'s: each made, and in its size.
fn listed(
    catalogue: &Shared,
    contents: &Contents,
    file: &files::Trim,
    name: &str,
) -> Result<Vec<Part>, String> {
    let part = |&(role, ref pick): &(Role, Pick)| {
        let id = &pick.part;
        let def = (find_part(catalogue, id))
            .ok_or_else(|| format!("there's no {id}, which the {name} has"))?;
        let variants = &catalogue.defs[def].variants;
        let variant = match (&pick.variant, variants.is_empty()) {
            (None, true) => 0,
            (None, false) => return Err(format!("{role:?}: in which size is the {id}?")),
            (Some(_), true) => return Err(format!("{role:?}: the {id} comes in one form")),
            (Some(size), false) => (pick.of(variants.iter().map(|made| made.name.as_str())))
                .ok_or_else(|| {
                    let made = contents.file(id);
                    format!("the {name} has it in {size}, which isn't a variant of {made}")
                })?,
        };
        Ok(Part { role, def, variant })
    };
    file.parts.0.iter().map(part).collect()
}

fn built(
    catalogue: &Shared,
    contents: &Contents,
    file: &files::Trim,
    name: &str,
) -> Result<Item, String> {
    let parts = listed(catalogue, contents, file, name)?;
    let shell = find_part(catalogue, &file.chassis).ok_or("there's no such chassis")?;
    let paint = chassis::paint(contents, &file.paint)
        .ok_or_else(|| format!("there's no paint {:?}", file.paint))?;
    let mut engine = Parts::factory_in(catalogue, &file.engine)
        .ok_or_else(|| format!("there's no engine {:?}", file.engine))?;
    let mut fitting = Fitting {
        catalogue,
        parts: &parts,
        paint,
        placed: Vec::new(),
    };
    let mut car = Item::new(catalogue, shell, paint);
    fitting.fill(&mut car, false)?;
    // What the car's own parts come to, and the rest as the trim says.
    let (mut build, _) = car.resolve(catalogue).map_err(|why| why.0)?;
    let made = build.chassis().clone();
    let settings = &file.settings;
    build.pressure = made.pressure;
    build.toe = crate::chassis::FACTORY_TOE;
    build.camber = settings.camber.unwrap_or(made.camber);
    if settings.caster != 0.0 && build.plates.is_none() {
        return Err("only camber and caster plates (TopMounts) let its caster be set".into());
    }
    build.caster = settings.caster;
    for part in &parts {
        match catalogue.defs[part.def].does {
            Does::Gearbox(gearbox) => build.gearbox = gearbox,
            Does::Clutch(clutch) => build.clutch = clutch,
            Does::Ecu(ecu) => engine.ecu = ecu,
            Does::EnginePart { slot, part } => engine.chosen[slot] = part,
            _ => {}
        }
    }
    let engine = build.install(engine).map_err(|why| {
        let code = &file.engine;
        format!("its engine {code} is {}", why.0)
    })?;
    // The engine comes with its own parts; what the trim says of the car's parts on it (the
    // clutch, a transverse gearbox) goes on then, and is set.
    let assembled = |car: &Item| assemble(catalogue, Some(car), &build, &engine);
    let mut car = assembled(&car).map_err(|why| why.0)?;
    fitting.fill(&mut car, false)?;
    let car = assembled(&car).map_err(|why| why.0)?;
    if let Some(part) = parts.iter().find(|part| !fitting.is_in(part.role)) {
        return Err(format!(
            "nothing on the car has a place for {:?}",
            part.role
        ));
    }
    match problem(catalogue, &car) {
        Some(why) => Err(why),
        None => Ok(car),
    }
}

/// Puts a trim's parts into their places.
struct Fitting<'a> {
    catalogue: &'a Shared,
    parts: &'a [Part],
    paint: usize,
    /// The places that got theirs.
    placed: Vec<Role>,
}

impl Fitting<'_> {
    /// Whether `role`'s part has its place.
    fn is_in(&self, role: Role) -> bool {
        self.placed.contains(&role)
    }

    /// Fills the places on `on` and on what's in them (`front`: it's at a front corner). What's
    /// there and isn't listed stays (the engine's own parts); a place that needs a part and
    /// has none listed is an error.
    fn fill(&mut self, on: &mut Item, front: bool) -> Result<(), String> {
        let catalogue = self.catalogue;
        let def = on.def(catalogue);
        let mut counts: Vec<(Kind, usize)> = Vec::new();
        for (slot, place) in def.slots.iter().zip(&mut on.slots) {
            let n = counts.iter().filter(|(kind, _)| *kind == slot.kind).count();
            counts.push((slot.kind, n));
            // A wheel is what holds its rim and tire together.
            if slot.kind == Kind::Wheel && place.is_none() {
                let wheel = find_part(catalogue, "wheel").ok_or("there's no wheel")?;
                *place = Some(Item::new(catalogue, wheel, self.paint));
            }
            let front = match slot.kind {
                Kind::Knuckle => n < 2,
                Kind::AxleDrive => def.kind == Kind::Chassis,
                _ => front,
            };
            if let Some(role) = Role::of(def.kind, slot.kind, n, front) {
                match self.parts.iter().find(|part| part.role == role) {
                    Some(part) => {
                        let made = &catalogue.defs[part.def];
                        // (An engine has a place for a gearbox too, which stays empty where
                        // the gearbox hangs on the shell.)
                        if !slot.takes(made) && def.kind == Kind::LongBlock && self.is_in(role) {
                            continue;
                        }
                        if !slot.takes(made) {
                            let id = &made.id;
                            return Err(match (&slot.mount, made.kind == slot.kind) {
                                (Some(mount), true) => format!(
                                    "{role:?}: the {id} goes on {}, and there's {mount:?} there",
                                    made.mounts.join(", ")
                                ),
                                _ => format!("{role:?}: the {id} is no part for there"),
                            });
                        }
                        let there = place.as_ref().map(|item| (item.def, item.variant));
                        if there != Some((part.def, part.variant)) {
                            let mut item = Item::new(catalogue, part.def, self.paint);
                            item.variant = part.variant;
                            *place = Some(item);
                        }
                        self.placed.push(role);
                    }
                    None if slot.required => {
                        return Err(format!(
                            "it says nothing for {role:?}, which a car must have"
                        ));
                    }
                    None => {}
                }
            }
            if let Some(item) = place {
                self.fill(item, front)?;
            }
        }
        Ok(())
    }
}

/// Why `car` isn't one that leaves a factory, if it isn't: a setting out of its range, parts
/// that don't go together, something it lacks to run or drive, wheels its arches have no room
/// for.
fn problem(catalogue: &Shared, car: &Item) -> Option<String> {
    let set = (car.all().into_iter()).find_map(|item| {
        let def = item.def(catalogue);
        let mut knobs = def.knobs.iter().zip(&item.knobs);
        let (knob, x) = knobs.find(|(knob, x)| !(knob.low..=knob.high).contains(*x))?;
        Some(format!(
            "the {}'s {} at {x} is outside {} to {}",
            def.name.to_lowercase(),
            knob.name.to_lowercase(),
            knob.low,
            knob.high
        ))
    });
    let needs = || {
        items::unmet_need(catalogue, car).map(|(part, need)| format!("the {part} needs a {need}"))
    };
    let drives = || {
        let line = items::driveline(catalogue, car);
        let undriven = (!line.driven).then(|| "nothing drives its wheels".to_string());
        line.problem.or(undriven)
    };
    let wheels = || {
        let (build, _) = match car.resolve(catalogue) {
            Ok(resolved) => resolved,
            Err(why) => return Some(why.0),
        };
        ([0, 1].into_iter())
            .find_map(|axle| {
                let set = |what: &str, x: f32, range: std::ops::RangeInclusive<f32>| {
                    let end = ["front", "rear"][axle];
                    let (low, high) = (range.start(), range.end());
                    (!range.contains(&x)).then(|| {
                        format!("the {end}'s {what} at {x} is outside the chassis' {low} to {high}")
                    })
                };
                set("camber", build.camber[axle], build.camber_range(axle))
                    .or_else(|| set("toe", build.toe[axle], build.toe_range(axle)))
                    .or_else(|| items::wheel_room(catalogue, car, axle).misfit(&build.wheels[axle]))
            })
            .or_else(|| {
                let bolted = items::corner_parts(catalogue, car);
                (bolted.iter()).find_map(|corner| {
                    (corner.misbolt(catalogue))
                        .or_else(|| corner.brake_misfit(catalogue))
                        .or_else(|| corner.spring_misfit(catalogue))
                })
            })
    };
    set.or_else(needs)
        .or_else(|| items::drivetrain_misfit(catalogue, car))
        .or_else(|| items::cooling_misfit(catalogue, car))
        .or_else(|| items::engine_lacks(catalogue, car))
        .or_else(drives)
        .or_else(wheels)
}
