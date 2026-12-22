//! The catalogue's chassis, made from their files (`files::Chassis`): what the files name
//! by its id is a place in one of the catalogue's lists here. The tests say what the cars
//! are to be like.

use super::files::{self, Contents, Pick, Product};
use super::models;
use super::roles::Role;
use crate::body::Body;
use crate::cargo::{Area, Hold};
use crate::chassis::{BarRun, Chassis, RollBar};
use crate::wheels::Wheel;

/// The chassis' files, in the order the cars are shown in: their places in the catalogue.
pub(super) fn shells(contents: &Contents) -> Vec<&Product<files::Chassis>> {
    let mut shells: Vec<_> = contents.chassis.iter().collect();
    shells.sort_by(|a, b| (a.data.shown, &a.id).cmp(&(b.data.shown, &b.id)));
    shells
}

/// The trims of the chassis `id`, in the order they're shown in.
pub(super) fn trims<'a>(contents: &'a Contents, id: &str) -> Vec<&'a files::Trim> {
    let mut trims: Vec<_> = (contents.trims.iter())
        .filter(|trim| trim.chassis == id)
        .collect();
    trims.sort_by(|a, b| (a.shown, &a.id).cmp(&(b.shown, &b.id)));
    trims
}

/// Every chassis, or what's wrong with the first that isn't one.
pub(super) fn all(contents: &Contents) -> Result<Vec<Chassis>, String> {
    let shells = shells(contents);
    if let Some(lost) =
        (contents.trims.iter()).find(|trim| !shells.iter().any(|shell| shell.id == trim.chassis))
    {
        return Err(format!(
            "{}: there's no chassis {:?}",
            lost.file, lost.chassis
        ));
    }
    shells
        .into_iter()
        .map(|shell| made(contents, shell))
        .collect()
}

/// The place of the paint `id`.
pub(super) fn paint(contents: &Contents, id: &str) -> Option<usize> {
    contents.paints.iter().position(|paint| paint.id == id)
}

fn made(contents: &Contents, shell: &Product<files::Chassis>) -> Result<Chassis, String> {
    let (name, data) = (&shell.name, &shell.data);
    let at = |why: String| format!("{}: {why}", shell.file);
    let whose = format!("the {name}");
    let lacks = |id: &str| at(format!("there's no {id}, which {whose} has"));
    fn place<'a>(mut ids: impl Iterator<Item = &'a String>, id: &str) -> Option<usize> {
        ids.position(|other| other == id)
    }
    let (engines, paint) = factory(contents, shell)?;
    let wheel = |wheel: &files::Wheel| -> Result<Wheel, String> {
        let design = place(contents.rims.iter().map(|rim| &rim.id), &wheel.rim.part)
            .ok_or_else(|| lacks(&wheel.rim.part))?;
        let compound = place(contents.tires.iter().map(|tire| &tire.id), &wheel.tire.part)
            .ok_or_else(|| lacks(&wheel.tire.part))?;
        Ok(Wheel {
            rim: wheel.rim.size(&contents.rims[design], &whose)?.rim(),
            design,
            tire: wheel.tire.size(&contents.tires[compound], &whose)?.tire(),
            compound,
        })
    };
    let bar = |axle: files::Axle, pick: &Option<Pick>| -> Result<RollBar, String> {
        let Some(pick) = pick else {
            return Ok(RollBar {
                diameter: 0,
                rate: 0.0,
                run: BarRun::default(),
            });
        };
        let bar = (contents.bars.iter())
            .find(|bar| bar.id == pick.part && bar.data.axle == axle)
            .ok_or_else(|| lacks(&pick.part))?;
        Ok(RollBar {
            diameter: *pick.size(bar, &whose)?,
            rate: bar.data.rate,
            run: bar.data.run,
        })
    };
    let hung = corners(contents, shell)?;
    let [front_wheel, rear_wheel] = &data.axles.wheels;
    let [front_bar, rear_bar] = &data.suspension.bars;
    let (axles, suspension, drive) = (&data.axles, &data.suspension, &data.drive);
    // A seat's place in the hold is known by its slot's name.
    let seat = |role| {
        let place = data.slots.get(role)?;
        let usual = || super::roles::Role::single(role).to_string();
        Some(place.name.clone().unwrap_or_else(usual))
    };
    Ok(Chassis {
        name: name.clone(),
        class: data.class.clone(),
        about: data.about.split_whitespace().collect::<Vec<_>>().join(" "),
        brakes_at: data.brakes_at,
        mass: shell.mass.unwrap_or(0.0),
        mass_at: data.weight.at,
        cg_height: data.weight.height,
        wheelbase: axles.wheelbase,
        track: axles.track,
        wheels: [wheel(front_wheel)?, wheel(rear_wheel)?],
        room: axles.room,
        arms: axles.arms,
        offset: hung.offset,
        bars: [
            bar(files::Axle::Front, front_bar)?,
            bar(files::Axle::Rear, rear_bar)?,
        ],
        camber: suspension.camber,
        cambers: suspension.cambers,
        toes: suspension.toes,
        caster: suspension.caster,
        side_angle: suspension.side_angle,
        side_arm: suspension.side_arm,
        bump_toe: suspension.bump_toe,
        compliance_steer: suspension.compliance_steer,
        compliance_camber: suspension.compliance_camber,
        recession: suspension.recession,
        recession_steer: suspension.recession_steer,
        pressure: axles.pressure,
        max_steer: hung.steering.lock,
        ackermann: hung.steering.ackermann,
        wheel_range: data.steering.wheel_range,
        drag_area: data.air.drag_area,
        downforce_area: data.air.downforce_area,
        tank: data.tank,
        bay: data.bay.clone(),
        // (`geometry::seats`, once there are engines.)
        seats: Vec::new(),
        gearbox_mount: drive.gearbox_mount,
        tunnel: drive.tunnel,
        gearbox: place(
            contents.gearboxes.iter().map(|made| &made.id),
            &drive.gearbox,
        )
        .ok_or_else(|| lacks(&drive.gearbox))?,
        clutch: place(contents.clutches.iter().map(|made| &made.id), &drive.clutch)
            .ok_or_else(|| lacks(&drive.clutch))?,
        final_drive: hung.final_drive,
        engines,
        paint,
        body: Body {
            model: models::find(&data.model).ok_or_else(|| {
                at(format!(
                    "there's no body model {:?} in the game (it has {})",
                    data.model,
                    models::names().join(", ")
                ))
            })?,
            ..data.body.clone()
        },
        eye: data.cabin.eye,
        insulation: data.cabin.insulation,
        traffic: data.traffic,
        hold: Hold {
            from: data.hold.from,
            left: data.hold.left,
            base: data.hold.base,
            areas: (data.hold.areas.iter())
                .map(|area| Area {
                    along: area.along,
                    across: area.across,
                    floor: area.floor,
                    ceiling: area.ceiling,
                    seat: area.seat.and_then(seat),
                })
                .collect(),
        },
    })
}

/// What the hubs and front knuckles `shell`'s base trim has make of its corners, whatever goes
/// on them later.
struct Corners {
    steering: files::Steering,
    /// `Chassis::offset`.
    offset: [f32; 2],
    /// How many turns of the gearbox's output make one of the wheels.
    final_drive: f32,
}

fn corners(contents: &Contents, shell: &Product<files::Chassis>) -> Result<Corners, String> {
    let base = trims(contents, &shell.id)
        .into_iter()
        .find(|trim| trim.base);
    let base = base.ok_or_else(|| format!("{}: none of its trims is its `base`", shell.file))?;
    let picked = |role| (base.parts.0.iter()).find(|(of, _)| *of == role);
    let part = |role| {
        (picked(role).map(|(_, pick)| &pick.part))
            .ok_or_else(|| format!("{}: it says nothing for {role:?}", base.file))
    };
    let lacks = |id: &str| {
        let (file, car) = (&base.file, &shell.name);
        format!("{file}: there's no {id}, which the {car} {} has", base.name)
    };
    let id = part(Role::FrontKnuckles)?;
    let knuckle = (contents.knuckles.iter())
        .find(|made| made.id == *id)
        .ok_or_else(|| lacks(id))?;
    let steering = (knuckle.data.steering)
        .ok_or_else(|| format!("{}: a front knuckle steers (`steering`)", knuckle.file))?;
    let mut offset = [0.0; 2];
    for (axle, role) in [Role::FrontHubs, Role::RearHubs].into_iter().enumerate() {
        let id = part(role)?;
        let hub = (contents.hubs.iter()).find(|made| made.id == *id);
        let face = hub.ok_or_else(|| lacks(id))?.data.face;
        let pick = &shell.data.axles.wheels[axle].rim;
        let rim = (contents.rims.iter())
            .find(|rim| rim.id == pick.part)
            .ok_or_else(|| lacks(&pick.part))?;
        let rim = pick.size(rim, &format!("the {}", shell.name))?;
        offset[axle] = crate::wheels::out(face / 1000.0, &rim.rim());
    }
    // The final drive: its gearbox's own, or the axle drive's the base trim has.
    let gearbox = (contents.gearboxes.iter())
        .find(|made| made.id == shell.data.drive.gearbox)
        .ok_or_else(|| lacks(&shell.data.drive.gearbox))?;
    let final_drive = match gearbox.data.final_drive {
        Some(ratio) => ratio,
        None => {
            let (_, pick) = picked(Role::RearAxleDrive)
                .ok_or_else(|| format!("{}: it says nothing for RearAxleDrive", base.file))?;
            let made = (contents.axle_drives.iter()).find(|made| made.id == pick.part);
            *pick.size(
                made.ok_or_else(|| lacks(&pick.part))?,
                &format!("the {}", shell.name),
            )?
        }
    };
    Ok(Corners {
        steering,
        offset,
        final_drive,
    })
}

/// What `shell`'s trims make of it: the engines the factory offers in it, the base trim's
/// first, then as the trims are shown; and the base trim's paint. One trim is its base, and
/// one with each engine the stock car with it.
fn factory(
    contents: &Contents,
    shell: &Product<files::Chassis>,
) -> Result<(Vec<String>, usize), String> {
    let at = |why: String| Err(format!("{}: {why}", shell.file));
    let mut trims = trims(contents, &shell.id);
    // (Stable: the others stay as they're shown.)
    trims.sort_by_key(|trim| !trim.base);
    let bases = trims.iter().filter(|trim| trim.base).count();
    let Some(base) = trims.first().filter(|_| bases == 1) else {
        return at(format!(
            "{bases} of its {} trims say they're its `base`, and one must",
            trims.len()
        ));
    };
    let mut engines: Vec<String> = Vec::new();
    for trim in &trims {
        if !engines.contains(&trim.engine) {
            engines.push(trim.engine.clone());
        }
    }
    for engine in &engines {
        let stock = (trims.iter()).filter(|trim| trim.stock && trim.engine == *engine);
        let stock = stock.count();
        if stock != 1 {
            return at(format!(
                "{stock} of its trims with the {engine} say they're its `stock` car, and one must"
            ));
        }
    }
    if !base.stock {
        return at(format!("its base trim {} is a `stock` car too", base.id));
    }
    match paint(contents, &base.paint) {
        Some(paint) => Ok((engines, paint)),
        None => Err(format!("{}: there's no paint {:?}", base.file, base.paint)),
    }
}

#[cfg(test)]
mod tests {
    use crate::catalogue::builtin;
    use crate::chassis::{CarBuild, Misfit};
    use crate::physics::engine::maps::EngineMaps;
    use crate::physics::engine::parts::Parts;
    use crate::wheels::{Rim, TireSize};

    fn family(code: &str) -> usize {
        builtin().find_engine(code).expect("an engine").0
    }

    /// The place of the hot hatch.
    fn hatch() -> usize {
        builtin().find_chassis("Vireo").expect("the hatch")
    }

    #[test]
    fn factory_cars_are_complete() {
        let catalogue = builtin();
        let start = &catalogue.trims[catalogue.start];
        assert_eq!(start.car.def(&catalogue).name, "Vireo");
        assert!(start.base && start.stock);
        for (index, made) in catalogue.chassis.iter().enumerate() {
            let build = CarBuild::factory(index);
            assert!(
                catalogue
                    .gearboxes_for(made)
                    .any(|gearbox| gearbox == made.gearbox)
            );
            assert!(!catalogue.paints[made.paint].shop);
            // The factory's wheels fit, on the sizes on offer.
            for (room, wheel) in made.room.iter().zip(&made.wheels) {
                assert_eq!(room.misfit(wheel), None, "{}", made.name);
                let size = |rim: Rim| (rim.diameter, rim.width);
                assert!(
                    Rim::all().any(|rim| size(rim) == size(wheel.rim)),
                    "{}",
                    made.name
                );
                assert!(TireSize::all().any(|tire| tire == wheel.tire));
            }
            for (option, code) in made.engines.iter().enumerate() {
                // The factory's engines fit without a swap subframe, with
                // their own exhaust manifold: their maps come baked with the game.
                let fit = made.fit(&catalogue, family(code)).expect("it fits");
                assert!(!fit.swap);
                assert!(catalogue.bolts(made.gearbox, family(code)));
                let parts = build.factory_engine(option);
                let hardware = parts.hardware();
                let free = Parts::factory(code).unwrap().hardware();
                assert_eq!(
                    hardware.exhaust.manifold.primary_length, free.exhaust.manifold.primary_length,
                    "{} with the {code}",
                    made.name
                );
                assert!(EngineMaps::stock(&hardware).is_some());
            }
            // The bay's place matches where the engine sits.
            let at = made.bay.engine_at / made.wheelbase;
            let place = &made.bay.place;
            assert_eq!(place.starts_with("front"), at < 0.3, "{}", made.name);
            assert_eq!(place == "rear", at > 1.0, "{}", made.name);
        }
    }

    /// The hot hatch with its bay `by` metres narrower (across the car).
    fn narrowed(by: f32) -> crate::chassis::Chassis {
        let mut made = builtin().chassis[hatch()].clone();
        made.bay.width -= by;
        made
    }

    #[test]
    fn space_decides_what_fits() {
        let catalogue = builtin();
        let four = family("B16");
        let fit = catalogue.chassis[hatch()].fit(&catalogue, four);
        assert!(!fit.expect("its own engine fits").swap);
        // A K-series four goes in too (the swap needs a subframe), its headers shorter
        // than the K20R's long tubes: a K20R swapped in needs its maps worked out.
        let k = catalogue.chassis[hatch()]
            .fit(&catalogue, family("K20R"))
            .expect("a K fits the hatch");
        assert!(k.swap && k.header_room < 0.96, "{k:?}");
        // Across the car, the gearbox sits on the end of the crank.
        assert_eq!(
            narrowed(0.1).fit(&catalogue, four),
            Err(Misfit(
                "4 cm too wide for the front, transverse bay".to_string()
            ))
        );
    }

    #[test]
    fn tight_bays_shorten_the_headers() {
        // A four filling the bay from front to back leaves room only for short
        // primaries, and its maps aren't the factory's any more: the manifold is part of
        // the cylinder side.
        let catalogue = builtin();
        let four = family("B16");
        let roomy = catalogue.chassis[hatch()].fit(&catalogue, four).unwrap();
        let mut tight = builtin().chassis[hatch()].clone();
        tight.bay.length = catalogue.families[four].width;
        let tight = tight.fit(&catalogue, four).unwrap();
        assert!(tight.header_room < roomy.header_room);
        let mut parts = Parts::factory("B16").unwrap();
        parts.header_room = tight.header_room;
        let hardware = parts.hardware();
        assert_eq!(hardware.exhaust.manifold.primary_length, tight.header_room);
        assert!(EngineMaps::stock(&hardware).is_none());
    }

    #[test]
    fn the_roadster_is_a_heavy_v10_driving_its_rear_wheels() {
        use crate::car::CarSetup;
        use crate::chassis::{GearboxKind, Orientation};
        use crate::physics::drivetrain::{Differential, Drive};
        let catalogue = builtin();
        let merrow = catalogue.find_chassis("Merrow").expect("the roadster");
        let setup = CarSetup::factory(merrow, 0);
        let full = setup.tank.litres;
        let (mass, front) = (
            setup.kerb_mass_with(full),
            setup.kerb_front_weight_with(full),
        );
        let hardware = setup.engine.parts.hardware();
        println!(
            "Merrow: {mass:.0} kg full, {:.1} % front, {:.1} kg/kW",
            front * 100.0,
            mass / 305.0
        );
        assert!((1400.0..1500.0).contains(&mass), "{mass} kg");
        assert!((0.46..0.52).contains(&front), "{front} at the front");
        assert_eq!(hardware.name, "R80 8.0 V10");
        let made = &catalogue.chassis[merrow];
        assert_eq!(setup.engine.drive, Drive::Rear);
        assert_eq!(made.bay.orientation, Orientation::Longitudinal);
        assert_eq!(setup.engine.differentials[1], Differential::LIMITED_SLIP);
        // Its gearbox takes the V10's torque, and only inline gearboxes go in (the D and H
        // series' too: it bolts to their engines only).
        assert_eq!(setup.build.gearbox().kind, GearboxKind::Inline);
        assert!(setup.engine.gearbox_torque >= 640.0 && setup.engine.clutch_torque >= 650.0);
        let mut boxes: Vec<&str> = (catalogue.gearboxes_for(made))
            .map(|g| catalogue.gearboxes[g].name.as_str())
            .collect();
        boxes.sort_unstable();
        assert_eq!(
            boxes,
            [
                "10-speed automatic (inline, H/D pattern)",
                "3-speed automatic (inline, F pattern)",
                "4-speed (inline, F pattern)",
                "5-speed (inline, N pattern)",
                "6-speed (inline, H/D pattern)",
                "6-speed heavy duty (inline)",
            ]
        );
        // Wider tires at the back, on 17" rims.
        let [f, r] = setup.build.wheels;
        assert_eq!(
            (f.tire.label(), r.tire.label()),
            ("275/40 R17".into(), "335/35 R17".into())
        );
        // The V10 goes into the roadster, not into the hatch.
        let vee = family("R80");
        assert!(catalogue.chassis[hatch()].fit(&catalogue, vee).is_err());
        assert!(made.fit(&catalogue, vee).is_ok());
        // Rare in traffic: one car in 40 to 80.
        let all: f32 = catalogue.chassis.iter().map(|c| c.traffic).sum();
        let one_in = all / made.traffic;
        assert!(
            (40.0..80.0).contains(&one_in),
            "one traffic car in {one_in}"
        );
    }

    #[test]
    fn the_k_gearboxes_take_their_engines() {
        let catalogue = builtin();
        let k = |name: &str| {
            let g = (catalogue.gearboxes.iter())
                .position(|g| g.name == format!("K {name} (transverse)"))
                .unwrap_or_else(|| panic!("the K {name}"));
            &catalogue.gearboxes[g]
        };
        // Stock engines with margin (K20 211 N·m, K20R 229, K24 245; the K20R's head on
        // the K24 271 in the close-ratio box).
        assert!(k("5-speed").torque >= 240.0);
        for name in ["5-speed long", "5-speed short", "5-speed AWD"] {
            assert!(k(name).torque >= 280.0, "{name}");
        }
        assert!(k("6-speed close-ratio").torque >= 300.0);
        // The saloon's is longer than the hatch's, the box's shorter, the hot hatch's
        // closer (the same span in six gears, its biggest step smaller).
        let top = |name: &str| *k(name).gears.last().unwrap();
        assert!(top("5-speed long") < top("5-speed") && top("5-speed short") > top("5-speed"));
        let widest = |name: &str| {
            let gears = &k(name).gears;
            gears.windows(2).map(|w| w[0] / w[1]).fold(0.0, f32::max)
        };
        assert!(widest("6-speed close-ratio") < widest("5-speed") - 0.15);
        // Only the AWD one has a transfer output; otherwise it's the short one.
        let (awd, short) = (k("5-speed AWD"), k("5-speed short"));
        assert!(awd.transfer() && !short.transfer() && awd.mass > short.mass);
        assert_eq!(awd.gears, short.gears);
        // (The other gearbox with one is the T series'.)
        let transfers = catalogue.gearboxes.iter().filter(|g| g.transfer());
        assert_eq!(transfers.filter(|g| g.bellhousing == "K-series").count(), 1);
    }

    #[test]
    fn gearboxes_bolt_to_their_engines() {
        let catalogue = crate::catalogue::with_every_variant();
        let hatch = &catalogue.chassis[hatch()];
        let mut boxes: Vec<&str> = (catalogue.gearboxes_for(hatch))
            .map(|g| catalogue.gearboxes[g].name.as_str())
            .collect();
        boxes.sort_unstable();
        assert_eq!(
            boxes,
            [
                "5-speed (transverse)",
                "6-speed close-ratio (transverse)",
                "K 5-speed (transverse)",
                "K 5-speed AWD (transverse)",
                "K 5-speed long (transverse)",
                "K 5-speed short (transverse)",
                "K 6-speed close-ratio (transverse)",
                "T 6-speed (transverse)",
                "T 6-speed AWD (transverse)",
            ]
        );
        // The B gearboxes bolt to the B series only, the K ones to the K series only, the
        // T ones to the T series only: transverse gearboxes never cross families.
        let (b, k, t) = (family("B16"), family("K20"), family("T15"));
        for gearbox in catalogue.gearboxes_for(hatch) {
            let own = match catalogue.gearboxes[gearbox].bellhousing.as_str() {
                "B-series" => b,
                "T-series" => t,
                _ => k,
            };
            for family in [b, k, t] {
                assert_eq!(catalogue.bolts(gearbox, family), family == own);
            }
        }
        // The roadster's inline gearbox takes the R series only.
        let roadster = &catalogue.chassis[catalogue.find_chassis("Merrow").unwrap()];
        assert!(!catalogue.bolts(roadster.gearbox, k));
        assert!(!catalogue.bolts(roadster.gearbox, b));
        assert!(catalogue.bolts(roadster.gearbox, family("R80")));
        // The Linnet's takes no K or B.
        let linnet = &catalogue.chassis[catalogue.find_chassis("Linnet").unwrap()];
        assert!(!catalogue.bolts(linnet.gearbox, k));
        assert!(!catalogue.bolts(linnet.gearbox, b));
        // The D and H series share their inline gearbox: it bolts straight to both, to no
        // other family, and they to no other gearbox.
        let h_d = (catalogue.gearboxes.iter())
            .position(|g| g.name == "6-speed (inline, H/D pattern)")
            .expect("the D and H series' gearbox");
        for code in ["D23T", "H50"] {
            assert!(catalogue.bolts(h_d, family(code)));
            assert!(!catalogue.bolts(roadster.gearbox, family(code)));
        }
        for code in ["B16", "K20", "R80"] {
            assert!(!catalogue.bolts(h_d, family(code)), "{code}");
        }
    }

    /// The D and H series' gearbox: the real car's ratios, inline (on the shell, its
    /// differential at the rear), taking the V8's torque with margin, its clutch too.
    /// Both Harlows also come as automatics: the 10-speed (the real one's ratios, 95 kg,
    /// 800 N·m) and the 3.15 axle, 40 kg heavier, nothing else changed; the manual stays
    /// the stock car of its engine.
    #[test]
    fn the_harlows_come_as_automatics() {
        use crate::car::CarSetup;
        use crate::chassis::GearboxKind;
        let catalogue = builtin();
        let made = (catalogue.gearboxes.iter())
            .find(|g| g.name == "10-speed automatic (inline, H/D pattern)")
            .expect("the automatic");
        assert_eq!(made.kind, GearboxKind::Inline);
        assert_eq!(made.bellhousing, "H/D-series");
        assert_eq!(
            made.gears,
            [4.70, 2.99, 2.15, 1.80, 1.52, 1.28, 1.00, 0.85, 0.69, 0.64]
        );
        assert_eq!((made.reverse, made.mass, made.torque), (4.87, 95.0, 800.0));
        assert_eq!(made.shifts, crate::chassis::Shifts::Converter);
        for (manual, automatic, name) in [
            ("harlow.2-3t", "harlow.2-3t-auto", "Harlow 2.3T Automatic"),
            ("harlow.5-0", "harlow.5-0-auto", "Harlow 5.0 Automatic"),
        ] {
            let trim = (catalogue.trims.iter()).find(|t| t.id == automatic);
            assert_eq!(trim.map(|t| t.name.as_str()), Some(name));
            let [manual, automatic] =
                [manual, automatic].map(|id| CarSetup::of_trim(&catalogue, id).unwrap());
            let converter = automatic.engine.automatic.expect("a converter");
            assert!(converter.lockup > made.torque && manual.engine.automatic.is_none());
            assert_eq!(automatic.build.final_drive, 3.15);
            let heavier = automatic.kerb_mass_with(0.0) - manual.kerb_mass_with(0.0);
            assert!((heavier - 40.0).abs() < 0.01, "{heavier} kg");
            assert_eq!(automatic.build.wheels, manual.build.wheels);
            assert_eq!(automatic.engine.parts, manual.engine.parts);
        }
        let harlow = catalogue.find_chassis("Harlow").unwrap();
        for option in 0..2 {
            let stock = crate::items::trim_of(&catalogue, harlow, option).unwrap();
            assert!(!stock.id.ends_with("-auto"), "{}", stock.id);
        }
    }

    #[test]
    fn the_pony_gearbox_takes_both_engines() {
        use crate::chassis::GearboxKind;
        let catalogue = builtin();
        let made = (catalogue.gearboxes.iter())
            .find(|g| g.name == "6-speed (inline, H/D pattern)")
            .expect("the D and H series' gearbox");
        assert_eq!(made.kind, GearboxKind::Inline);
        assert!(!made.transfer());
        assert_eq!(made.gears, [3.66, 2.43, 1.69, 1.32, 1.0, 0.65]);
        assert!((50.0..60.0).contains(&made.mass));
        // The H50 makes ~558 N·m (`the_pony_engines_make_their_numbers`, up to its 570
        // target), the D23T ~375.
        let clutch = crate::car::CarSetup::named("harlow.5-0")
            .engine
            .clutch_torque;
        assert!(made.torque >= 1.05 * 570.0 && clutch >= made.torque);
        // Its part goes on an inline gearbox's mount, without a differential (that's in the rear
        // axle drive).
        let def = (catalogue.defs.iter())
            .find(|d| d.id == "gearbox.6-speed-inline-h-d-pattern")
            .expect("its part");
        assert_eq!(def.mounts, ["inline gearbox"]);
        let kinds: Vec<_> = def.slots.iter().map(|slot| slot.kind).collect();
        assert!(
            !kinds.contains(&crate::items::Kind::Differential),
            "{kinds:?}"
        );
    }

    /// The roof lining (`cockpit.rs`) hangs under `Body::roof`: it must be found on every
    /// closed car and stay well above the driver's eye, or it hides the gauges.
    #[test]
    fn roof_linings_hang_above_the_eyes() {
        for chassis in &builtin().chassis {
            let Some(roof) = chassis.body.roof() else {
                assert!(chassis.body.greenhouse().is_none(), "{}", chassis.name);
                continue;
            };
            assert!(roof.len() >= 2, "{}", chassis.name);
            let lowest = roof.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            assert!(lowest - 0.045 > chassis.eye[1] + 0.12, "{}", chassis.name);
        }
    }
}

#[cfg(test)]
mod k_cars {
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::physics::drivetrain::{Differential, Drive};

    /// A K-series trim as the plan has it: chassis, factory engine, full mass (kg), share
    /// on the front, gearbox, limited slip, front tire.
    struct Plan {
        chassis: &'static str,
        engine: &'static str,
        mass: std::ops::Range<f32>,
        front: std::ops::Range<f32>,
        gearbox: &'static str,
        limited_slip: bool,
        tire: &'static str,
    }

    const PLANS: &[Plan] = &[
        Plan {
            chassis: "Tessel",
            engine: "K20",
            mass: 1150.0..1250.0,
            front: 0.58..0.65,
            gearbox: "K 5-speed (transverse)",
            limited_slip: false,
            tire: "195/60 R15",
        },
        Plan {
            chassis: "Tessel",
            engine: "K20R",
            mass: 1150.0..1250.0,
            front: 0.58..0.65,
            gearbox: "K 6-speed close-ratio (transverse)",
            limited_slip: true,
            tire: "205/45 R17",
        },
        Plan {
            chassis: "Aldine",
            engine: "K20",
            mass: 1300.0..1400.0,
            front: 0.58..0.64,
            gearbox: "K 5-speed long (transverse)",
            limited_slip: false,
            tire: "205/60 R16",
        },
        Plan {
            chassis: "Aldine",
            engine: "K24",
            mass: 1300.0..1400.0,
            front: 0.58..0.64,
            gearbox: "K 5-speed long (transverse)",
            limited_slip: false,
            tire: "215/50 R17",
        },
        Plan {
            chassis: "Bothy",
            engine: "K24",
            mass: 1500.0..1600.0,
            front: 0.55..0.62,
            gearbox: "K 5-speed short (transverse)",
            limited_slip: false,
            tire: "215/70 R16",
        },
    ];

    /// The K-series cars weigh what the plan says, with their gearboxes, differentials and
    /// tires; front-wheel drive, in bays the K family fits with its long-tube headers.
    #[test]
    fn the_k_cars_are_what_the_plan_says() {
        let catalogue = builtin();
        for plan in PLANS {
            let c = catalogue.find_chassis(plan.chassis).expect("the chassis");
            let made = &catalogue.chassis[c];
            let option = (made.engines.iter())
                .position(|code| code == plan.engine)
                .expect("the engine");
            let setup = CarSetup::factory(c, option);
            let full = setup.tank.litres;
            let (mass, front) = (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            );
            println!(
                "{} {}: {mass:.0} kg full, {:.1} % front, {}, final drive {}",
                plan.chassis,
                plan.engine,
                100.0 * front,
                setup.build.gearbox().name,
                setup.build.final_drive
            );
            let name = format!("{} {}", plan.chassis, plan.engine);
            assert!(plan.mass.contains(&mass), "{name}: {mass} kg");
            assert!(plan.front.contains(&front), "{name}: {front} front");
            assert_eq!(setup.build.gearbox().name, plan.gearbox, "{name}");
            let differential = match plan.limited_slip {
                true => Differential::LIMITED_SLIP,
                false => Differential::OPEN,
            };
            assert_eq!(setup.engine.differentials[0], differential, "{name}");
            assert_eq!(setup.build.wheels[0].tire.label(), plan.tire, "{name}");
            assert_eq!(setup.engine.drive, Drive::Front, "{name}");
            let family = catalogue.find_engine(plan.engine).unwrap().0;
            assert!(catalogue.bolts(setup.build.gearbox, family));
            // The K family's gearbox and its long tubes fit beside it.
            let fit = made.fit(&catalogue, family).expect("a K fits");
            assert!(!fit.swap && fit.header_room >= 0.96, "{name}: {fit:?}");
            // Sold whole as the trim has it.
            let id = format!("engine.{}", plan.engine.to_lowercase());
            assert!(catalogue.assemblies.iter().any(|a| a.id == id), "{id}");
        }
    }
}

#[cfg(test)]
mod harlow {
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::chassis::GearboxKind;
    use crate::physics::drivetrain::{Differential, Drive};

    /// The modern coupé's trims as planned (`harlow`): the turbo four
    /// and the V8, their full masses (kg) and front shares near the real car's, the shared
    /// inline six-speed, final drives, differentials and tires; rear-wheel drive, both
    /// engines with their long-tube headers fitting the bay.
    #[test]
    fn the_harlow_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue.find_chassis("Harlow").expect("the coupé");
        let made = &catalogue.chassis[c];
        // Its sides have a waist: a road car's body with a plan outline of its own, as the
        // Shrike's hips (the formula car's narrow tub and sidepods have one too, and the
        // Vireo's nose, round in plan).
        let planned: Vec<&str> = (catalogue.chassis.iter())
            .filter(|c| !c.body.plan.is_empty())
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(planned, ["Vireo", "Harlow", "Skerry", "Shrike"]);
        assert!(made.body.half_width(2.4) < made.body.half_width(3.6) - 0.05);
        let plans = [
            (
                "harlow.2-3t",
                "D23T",
                1500.0..1580.0,
                3.31,
                false,
                ["235/55 R17", "255/50 R17"],
            ),
            (
                "harlow.5-0",
                "H50",
                1590.0..1700.0,
                3.55,
                true,
                ["255/40 R19", "275/40 R19"],
            ),
        ];
        for (trim, engine, masses, final_drive, limited_slip, tires) in plans {
            let setup = CarSetup::of_trim(&catalogue, trim).expect("the trim");
            let full = setup.tank.litres;
            let (mass, front) = (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            );
            println!(
                "{trim}: {mass:.0} kg full, {:.1} % front, {}, final drive {}",
                100.0 * front,
                setup.build.gearbox().name,
                setup.build.final_drive
            );
            assert!(masses.contains(&mass), "{trim}: {mass} kg");
            assert!((0.51..0.54).contains(&front), "{trim}: {front} front");
            let parts = &setup.engine.parts;
            assert_eq!(
                parts.family().versions[parts.version].code,
                engine,
                "{trim}"
            );
            assert_eq!(setup.build.gearbox().name, "6-speed (inline, H/D pattern)");
            assert_eq!(setup.build.gearbox().kind, GearboxKind::Inline);
            assert_eq!(setup.build.final_drive, final_drive, "{trim}");
            assert_eq!(setup.engine.drive, Drive::Rear, "{trim}");
            let differential = match limited_slip {
                true => Differential::LIMITED_SLIP,
                false => Differential::OPEN,
            };
            assert_eq!(setup.engine.differentials[1], differential, "{trim}");
            let labels = setup.build.wheels.map(|w| w.tire.label());
            assert_eq!(labels, tires.map(String::from), "{trim}");
            let family = catalogue.find_engine(engine).unwrap().0;
            assert!(catalogue.bolts(setup.build.gearbox, family));
            // Its own engines without a swap, their long-tube headers uncapped (the D's
            // 900 mm, the H's 800).
            let fit = made.fit(&catalogue, family).expect("it fits");
            assert!(!fit.swap && fit.header_room >= 0.9, "{trim}: {fit:?}");
            // Sold whole as the trim has it.
            let id = format!("engine.{}", engine.to_lowercase());
            assert!(catalogue.assemblies.iter().any(|a| a.id == id), "{id}");
        }
    }
}

#[cfg(test)]
mod corwin {
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::chassis::GearboxKind;
    use crate::physics::drivetrain::{Differential, Drive};
    use crate::physics::suspension::Linkage;

    /// The sixties pony car's trims as planned (`corwin`): the F47 with the
    /// four-speed and with the three-speed automatic, their full masses (kg) and front
    /// shares near the real car's, final drives, the limited slip, 205/70 R14 on the
    /// classic compound, front discs and rear drums; rear-wheel drive through a live axle,
    /// no rear anti-roll bar; the V8 with its tube headers fitting the bay.
    #[test]
    fn the_corwin_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue.find_chassis("Corwin").expect("the pony car");
        let made = &catalogue.chassis[c];
        let plans = [
            (
                "corwin.4-7",
                "4-speed (inline, F pattern)",
                1300.0..1370.0,
                3.0,
            ),
            (
                "corwin.4-7-auto",
                "3-speed automatic (inline, F pattern)",
                1325.0..1395.0,
                2.8,
            ),
        ];
        let mut masses = Vec::new();
        for (trim, gearbox, range, final_drive) in plans {
            let setup = CarSetup::of_trim(&catalogue, trim).expect("the trim");
            let full = setup.tank.litres;
            let (mass, front) = (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            );
            println!(
                "{trim}: {mass:.0} kg full, {:.1} % front, {}, final drive {}",
                100.0 * front,
                setup.build.gearbox().name,
                setup.build.final_drive
            );
            masses.push(mass);
            assert!(range.contains(&mass), "{trim}: {mass} kg");
            assert!((0.54..0.58).contains(&front), "{trim}: {front} front");
            let parts = &setup.engine.parts;
            assert_eq!(parts.family().versions[parts.version].code, "F47");
            assert!(parts.ecu_model().carburettor, "{trim}");
            assert_eq!(setup.build.gearbox().name, gearbox, "{trim}");
            assert_eq!(setup.build.gearbox().kind, GearboxKind::Inline);
            assert_eq!(setup.build.final_drive, final_drive, "{trim}");
            assert_eq!(setup.engine.drive, Drive::Rear, "{trim}");
            assert_eq!(
                setup.engine.differentials[1],
                Differential::LIMITED_SLIP,
                "{trim}"
            );
            let labels = setup.build.wheels.map(|w| w.tire.label());
            assert_eq!(labels, ["205/70 R14"; 2].map(String::from), "{trim}");
            assert!(
                setup
                    .build
                    .wheels
                    .iter()
                    .all(|w| w.compound == crate::catalogue::tire("classic"))
            );
            assert_eq!(setup.axle(false).geometry.linkage, Linkage::LiveAxle);
            assert_eq!(setup.axle(false).roll_bar, 0.0, "{trim}");
            let family = catalogue.find_engine("F47").unwrap().0;
            assert!(catalogue.bolts(setup.build.gearbox, family));
            // Its tube headers uncapped (760 mm).
            let fit = made.fit(&catalogue, family).expect("it fits");
            assert!(!fit.swap && fit.header_room >= 0.76, "{trim}: {fit:?}");
            assert!(catalogue.assemblies.iter().any(|a| a.id == "engine.f47"));
        }
        // The automatic weighs its gearbox's difference more.
        assert!((masses[1] - masses[0] - 25.0).abs() < 1.0, "{masses:?}");
        // The manual is the chassis' stock car.
        let trim = crate::items::trim_of(&catalogue, c, 0).expect("a trim");
        assert_eq!(trim.id, "corwin.4-7");
    }
}

#[cfg(test)]
mod linnet {
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::chassis::GearboxKind;
    use crate::physics::drivetrain::{Differential, Drive};

    /// The small roadster's trim as planned (`linnet`): the N16 with its
    /// five-speed and a 4.30 final drive, its full mass (kg) and front share near the real
    /// car's, an open differential, 185/60 R14 on alloys, discs all round; rear-wheel
    /// drive; the N16 with its long tubes fitting the bay.
    #[test]
    fn the_linnet_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue
            .find_chassis("Linnet")
            .expect("the small roadster");
        let made = &catalogue.chassis[c];
        let setup = CarSetup::of_trim(&catalogue, "linnet.1-6").expect("the trim");
        let full = setup.tank.litres;
        let (mass, front) = (
            setup.kerb_mass_with(full),
            setup.kerb_front_weight_with(full),
        );
        println!(
            "linnet.1-6: {mass:.0} kg full, {:.1} % front",
            100.0 * front
        );
        assert!((935.0..975.0).contains(&mass), "{mass} kg");
        assert!((0.505..0.535).contains(&front), "{front} front");
        let parts = &setup.engine.parts;
        assert_eq!(parts.family().versions[parts.version].code, "N16");
        let gearbox = setup.build.gearbox();
        assert_eq!(gearbox.name, "5-speed (inline, N pattern)");
        assert_eq!(gearbox.kind, GearboxKind::Inline);
        assert_eq!(setup.build.final_drive, 4.3);
        assert_eq!(setup.engine.drive, Drive::Rear);
        assert_eq!(setup.engine.differentials[1], Differential::OPEN);
        let labels = setup.build.wheels.map(|w| w.tire.label());
        assert_eq!(labels, ["185/60 R14"; 2].map(String::from));
        assert!(
            setup
                .build
                .wheels
                .iter()
                .all(|w| w.compound == crate::catalogue::tire("street"))
        );
        let family = catalogue.find_engine("N16").unwrap().0;
        assert!(catalogue.bolts(setup.build.gearbox, family));
        // Its long tubes uncapped (960 mm).
        let fit = made.fit(&catalogue, family).expect("it fits");
        assert!(!fit.swap && fit.header_room >= 0.96, "{fit:?}");
        assert!(catalogue.assemblies.iter().any(|a| a.id == "engine.n16"));
        let trim = crate::items::trim_of(&catalogue, c, 0).expect("a trim");
        assert_eq!(trim.id, "linnet.1-6");
    }
}

#[cfg(test)]
mod pipit {
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::items::{Does, Kind};
    use crate::physics::drivetrain::{Differential, Drive};
    use crate::physics::suspension::Linkage;

    /// The small hatch's trims as planned (`pipit`): the 1.5 about 1,030 kg full, the 1.6 R4
    /// about 1,210 kg (lighter than the 1,280 kg planned: it weighs more only by what its
    /// parts do), nose-heavy as the real cars; the front-drive six-speed and
    /// the all-wheel-drive one with its centre coupling, a prop shaft and a rear
    /// differential; the R4's track wider by its subframes under widebody fenders and
    /// welded flares, with the tunnel welded in, where the 1.5's shell has both slots
    /// empty; both triples with their long tubes fitting the bay.
    #[test]
    fn the_pipit_is_what_the_plan_says() {
        let catalogue = builtin();
        let c = catalogue.find_chassis("Pipit").expect("the small hatch");
        let made = &catalogue.chassis[c];
        let base = CarSetup::of_trim(&catalogue, "pipit.1-5").expect("the trim");
        let hot = CarSetup::of_trim(&catalogue, "pipit.1-6-r4").expect("the trim");
        let figures = |setup: &CarSetup| {
            let full = setup.tank.litres;
            (
                setup.kerb_mass_with(full),
                setup.kerb_front_weight_with(full),
            )
        };
        let (mass, front) = figures(&base);
        println!("pipit.1-5: {mass:.0} kg full, {:.1} % front", 100.0 * front);
        assert!((1010.0..1050.0).contains(&mass), "{mass} kg");
        assert!((0.6..0.64).contains(&front), "{front} front");
        let (mass, front) = figures(&hot);
        println!(
            "pipit.1-6-r4: {mass:.0} kg full, {:.1} % front",
            100.0 * front
        );
        assert!((1185.0..1235.0).contains(&mass), "{mass} kg");
        assert!((0.58..0.63).contains(&front), "{front} front");
        // The 1.5: front-wheel drive, an open differential, the chassis' own track.
        let code = |setup: &CarSetup| {
            let parts = &setup.engine.parts;
            parts.family().versions[parts.version].code.clone()
        };
        assert_eq!(code(&base), "T15");
        assert_eq!(base.build.gearbox().name, "T 6-speed (transverse)");
        assert_eq!(base.engine.drive, Drive::Front);
        assert_eq!(base.engine.differentials[0], Differential::OPEN);
        assert_eq!(base.track, made.track);
        assert_eq!(base.track, [1.49, 1.49]);
        assert_eq!(base.build.wheels[0].tire.label(), "185/60 R15");
        // Its shell's slots for the floor tunnel and the rear flares are empty, and it
        // has no prop shaft.
        for kind in [Kind::Tunnel, Kind::Flares, Kind::PropShaft] {
            let slot = (base.car.def(&catalogue).slots.iter())
                .position(|slot| slot.kind == kind)
                .unwrap_or_else(|| panic!("no slot for {kind:?}"));
            assert!(base.car.slots[slot].is_none(), "{kind:?}");
            assert!(hot.car.slots[slot].is_some(), "{kind:?}");
        }
        // The 1.6 R4: all four driven through the centre coupling, a limited slip in
        // front, the wide track on wishbones at the rear, its 225s inside the arches.
        assert_eq!(code(&hot), "T16T");
        assert_eq!(hot.build.gearbox().name, "T 6-speed AWD (transverse)");
        assert_eq!(hot.build.gearbox().gears.len(), 6);
        assert!(matches!(hot.engine.drive, Drive::All { .. }));
        assert_ne!(hot.engine.centre, Differential::OPEN);
        assert_eq!(hot.engine.differentials[0], Differential::LIMITED_SLIP);
        assert_eq!(hot.engine.differentials[1], Differential::OPEN);
        assert_eq!(hot.track, [1.54, 1.57]);
        assert_eq!(
            crate::items::linkages(&catalogue, &hot.car),
            [Linkage::Strut, Linkage::Wishbone]
        );
        assert_eq!(
            crate::items::linkages(&catalogue, &base.car),
            [Linkage::Strut, Linkage::Arm]
        );
        assert_eq!(hot.build.wheels[0].tire.label(), "225/40 R18");
        for axle in 0..2 {
            let room = crate::items::wheel_room(&catalogue, &hot.car, axle);
            assert_eq!(room.misfit(&hot.build.wheels[axle]), None);
            // Without the widebody arches they'd stand out of the shell's.
            assert!(made.room[axle].width - 1000 * [5, 8][axle] / 100 < 225);
        }
        let fenders = (hot
            .car
            .fitted(&catalogue, Kind::Body(crate::items::Panel::Fender)))
        .filter(|fender| matches!(fender.def(&catalogue).does, Does::Arch { .. }))
        .count();
        assert_eq!(fenders, 2);
        // Bigger brakes than the 1.5's.
        assert!(hot.brake_torque > 1.1 * base.brake_torque);
        for (setup, code) in [(&base, "T15"), (&hot, "T16T")] {
            let family = catalogue.find_engine(code).unwrap().0;
            assert!(catalogue.bolts(setup.build.gearbox, family));
            // Its long tubes uncapped (900 mm).
            let fit = made.fit(&catalogue, family).expect("it fits");
            assert!(!fit.swap && fit.header_room >= 0.9, "{fit:?}");
            let id = format!("engine.{}", code.to_lowercase());
            assert!(catalogue.assemblies.iter().any(|a| a.id == id), "{id}");
        }
        let trim = crate::items::trim_of(&catalogue, c, 0).expect("a trim");
        assert_eq!(trim.id, "pipit.1-5");
    }
}
