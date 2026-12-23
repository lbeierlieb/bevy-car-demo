//! What fits a car, as the server has it (`geometry::fit`): works that would put something in
//! something's way refused, and a car that didn't fit already.

use super::*;
use crate::fitting::{Supply, Work, path_of};
use crate::geometry::{Shape, Solid};
use crate::items::{Item, Kind};

/// The tests' catalogue (which has mounts for a K-series four in the Vireo) with a beam across the
/// Vireo's bay, `low` over the ground, over where its engine is.
fn with_a_beam(low: f32) -> crate::catalogue::Shared {
    let catalogue = crate::catalogue::with_every_variant();
    crate::catalogue::changed(&catalogue, |catalogue| {
        let shell = crate::items::by_id(catalogue, "vireo").unwrap();
        let mut geometry = (**catalogue.geometry.of(shell).unwrap()).clone();
        geometry.shapes.push(Shape {
            name: "test beam".into(),
            solid: Solid::cuboid(Vec3::new(0.0, low + 0.05, -1.4), Vec3::new(1.2, 0.1, 0.1)),
            margin: 0.0,
        });
        catalogue.geometry.0[shell] = Some(Arc::new(geometry));
    })
}

fn swap(car: &Item, catalogue: &crate::catalogue::Catalogue, part: &str, at: Kind) -> Work {
    Work::Fit {
        slots: vec![path_of(catalogue, car, at).unwrap()],
        supply: match crate::items::by_id(catalogue, part) {
            Some(def) => Supply::Part {
                def: def as u16,
                variant: 0,
                paint: 0,
            },
            None => Supply::Assembly(
                (catalogue.assemblies.iter())
                    .position(|made| made.id == part)
                    .unwrap() as u16,
            ),
        },
        keep: Vec::new(),
    }
}

/// Anna in the Vireo at a car workshop that sells everything, on `catalogue`.
fn at_a_workshop(catalogue: crate::catalogue::Shared) -> (App, App) {
    at_a(crate::shops::ShopKind::named("car"), catalogue)
}

/// Anna in the Vireo at a shop of `kind` that sells everything, on `catalogue`.
fn at_a(kind: crate::shops::ShopKind, catalogue: crate::catalogue::Shared) -> (App, App) {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    server.insert_resource(crate::catalogue::Current(catalogue));
    let shop = crate::swaps::shop_of_everything(kind);
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    (server, anna)
}

/// The works asked, and what the game then knows of the car.
fn ask(server: &mut App, anna: &mut App, works: Vec<Work>) -> crate::geometry::Fit {
    let mut connection = anna.world_mut().resource_mut::<Connection>();
    connection.refused = None;
    connection.work(works);
    run(&mut [server, anna], 30);
    connection_of(anna).fit.clone()
}

fn connection_of(app: &App) -> &Connection {
    app.world().resource::<Connection>()
}

fn engine_code(anna: &mut App) -> String {
    let setup = &car(anna).setup;
    let block = setup.car.find(&setup.build.catalogue, Kind::LongBlock);
    block.unwrap().def(&setup.build.catalogue).id.clone()
}

#[test]
fn a_shop_refuses_what_hits_something_and_says_what() {
    // The B16 goes under the beam, the taller K24 hits it.
    let catalogue = with_a_beam(0.715);
    let (mut server, mut anna) = at_a_workshop(catalogue.clone());
    assert_eq!(connection_of(&anna).fit, Default::default());
    let tree = car(&mut anna).setup.car.clone();
    let mounts = "vireo.engine-mounts.k-series";
    // Whole, on its mounts, in one go: all or none.
    let at = path_of(&catalogue, &tree, Kind::EngineMounts).unwrap();
    let on = [at.as_slice(), &[0]].concat();
    let mut engine = swap(&tree, &catalogue, "engine.k24", Kind::LongBlock);
    if let Work::Fit { slots, .. } = &mut engine {
        *slots = vec![on];
    }
    let works = vec![swap(&tree, &catalogue, mounts, Kind::EngineMounts), engine];
    let fit = ask(&mut server, &mut anna, works);
    assert_eq!(fit.hits, Vec::new());
    let says: Vec<&str> = fit.refused.iter().map(|hit| hit.says.as_str()).collect();
    assert_eq!(says.len(), 1, "{says:?}");
    assert!(
        says[0].starts_with("The cylinder head hits the test beam by "),
        "{says:?}"
    );
    assert_eq!(fit.refused[0].solids.len(), 2);
    let why = connection_of(&anna).refused.clone().expect("why not").0;
    assert_eq!(why, says[0]);
    // The car is as it was.
    assert_eq!(car(&mut anna).setup.car, tree);
    // Something else done, there's nothing refused any more.
    let clutch = swap(&tree, &catalogue, "clutch.b-series", Kind::Clutch);
    assert_eq!(
        ask(&mut server, &mut anna, vec![clutch]),
        Default::default()
    );
}

/// What the server says to works tried out, nothing done.
fn try_out(server: &mut App, anna: &mut App, works: &[Work]) -> (Option<String>, usize) {
    let ask = |anna: &mut App| {
        let mut connection = anna.world_mut().resource_mut::<Connection>();
        let answer = connection.try_out(works);
        answer.map(|(why, hits)| (why.clone(), hits.len()))
    };
    assert_eq!(ask(anna), None);
    run(&mut [server, anna], 30);
    ask(anna).expect("an answer")
}

/// What a dialog shows is tried out before it's asked for: the server says what would hit what, and
/// nothing is done. Something done, it's asked again.
#[test]
fn a_part_is_tried_before_its_asked_for() {
    let catalogue = with_a_beam(0.715);
    let (mut server, mut anna) = at_a_workshop(catalogue.clone());
    let tree = car(&mut anna).setup.car.clone();
    let at = path_of(&catalogue, &tree, Kind::EngineMounts).unwrap();
    let mut engine = swap(&tree, &catalogue, "engine.k24", Kind::LongBlock);
    if let Work::Fit { slots, .. } = &mut engine {
        *slots = vec![[at.as_slice(), &[0]].concat()];
    }
    let mounts = swap(
        &tree,
        &catalogue,
        "vireo.engine-mounts.k-series",
        Kind::EngineMounts,
    );
    let (why, hits) = try_out(&mut server, &mut anna, &[mounts, engine]);
    let why = why.expect("why not");
    assert!(why.contains("hits the test beam by "), "{why}");
    assert_eq!(hits, 1);
    let clutch = [swap(&tree, &catalogue, "clutch.b-series", Kind::Clutch)];
    assert_eq!(try_out(&mut server, &mut anna, &clutch), (None, 0));
    // Nothing was done, refused or shown on the car.
    assert_eq!(car(&mut anna).setup.car, tree);
    assert_eq!(connection_of(&anna).fit, Default::default());
    assert_eq!(connection_of(&anna).refused, None);
    ask(&mut server, &mut anna, clutch.to_vec());
    assert_eq!(try_out(&mut server, &mut anna, &clutch), (None, 0));
}

/// A car that doesn't fit any more (a change of the catalogue: here a beam its engine is in)
/// loads and drives, its game is told what hits what, and works that have nothing to do with that
/// are done. Another engine that hits it is new, and refused.
#[test]
fn a_car_that_no_longer_fits_drives_and_is_only_refused_what_is_new() {
    let catalogue = with_a_beam(0.67);
    let (mut server, mut anna) = at_a_workshop(catalogue.clone());
    let was = connection_of(&anna).fit.clone();
    assert_eq!(was.hits.len(), 1, "{was:?}");
    assert!(was.hits[0].says.contains("test beam"), "{was:?}");
    assert!(on_server(&mut server, "Anna").is_some());
    assert!(car(&mut anna).setup.engine.parts.runs());
    let tree = car(&mut anna).setup.car.clone();
    // The gearbox off, and a new one on: no concern of the beam's.
    let gearbox = path_of(&catalogue, &tree, Kind::Gearbox).unwrap();
    let off = vec![Work::Remove {
        slot: gearbox.clone(),
    }];
    let fit = ask(&mut server, &mut anna, off);
    assert_eq!(fit, was);
    let now = car(&mut anna).setup.car.clone();
    assert_eq!(crate::fitting::item_at(&now, &gearbox), None);
    // The taller engine of the family is another part, and hits it too.
    let b20 = swap(&tree, &catalogue, "engine.b20", Kind::LongBlock);
    let fit = ask(&mut server, &mut anna, vec![b20]);
    assert_eq!(fit.hits, was.hits);
    assert!(!fit.refused.is_empty());
    assert!(engine_code(&mut anna).ends_with("b16"));
    // The engine out: nothing hits anything.
    let at = path_of(&catalogue, &tree, Kind::LongBlock).unwrap();
    let out = Work::Remove { slot: at.clone() };
    assert_eq!(ask(&mut server, &mut anna, vec![out]), Default::default());
    // And back in as it was, though it hits the beam still; the other one, still not.
    let (cargo, held) = {
        let cargo = car(&mut anna).setup.cargo.clone();
        let held = connection_of(&anna).owned.held_at(0).to_vec();
        (cargo, held)
    };
    let b16 = |list: &[Item]| {
        let found = (list.iter()).position(|item| item.def(&catalogue).kind == Kind::LongBlock);
        found.map(|at| at as u16)
    };
    let own = match (b16(&cargo), b16(&held)) {
        (Some(at), _) => Supply::Trunk(at),
        (_, at) => Supply::Held(at.expect("the engine is kept")),
    };
    let back = |supply: Supply| Work::Fit {
        slots: vec![at.clone()],
        supply,
        keep: Vec::new(),
    };
    let b20 = swap(&tree, &catalogue, "engine.b20", Kind::LongBlock);
    let fit = ask(&mut server, &mut anna, vec![b20]);
    assert!(!fit.refused.is_empty(), "{fit:?}");
    assert_eq!(ask(&mut server, &mut anna, vec![back(own)]), was);
    assert!(engine_code(&mut anna).ends_with("b16"));
    // Another car's in the same place is its own matter: this one is parked, and forgotten.
    let shell = catalogue.start;
    let peer = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        peers.single(server.world()).unwrap().fitting.knows()
    };
    assert_eq!(peer(&mut server), 1);
    let mut connection = anna.world_mut().resource_mut::<Connection>();
    connection.say(&protocol::ToServer::Buy {
        trim: shell as u16,
        trade_in: true,
    });
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(peer(&mut server), 0);
}

/// A tire shop refuses wheels whose tires hit the wells turned, says so and shows the tire and
/// the wall; in the size below they go on, and a wheel drilled for other hubs doesn't.
#[test]
fn a_tire_shop_refuses_a_tire_in_the_well_and_a_wheel_of_another_pattern() {
    let catalogue = crate::catalogue::builtin();
    let (mut server, mut anna) = at_a(crate::shops::ShopKind::named("tire"), catalogue.clone());
    let tree = car(&mut anna).setup.car.clone();
    let wheels = |rim: &str, tire: &str, size: &str| {
        let part = |id: &str, name: &str| {
            let def = crate::items::by_id(&catalogue, id).unwrap();
            let variants = &catalogue.defs[def].variants;
            let variant = variants.iter().position(|made| made.name.starts_with(name));
            Box::new(Supply::Part {
                def: def as u16,
                variant: variant.expect("made in that size") as u16,
                paint: 0,
            })
        };
        let slots = (crate::fitting::tire_paths(&catalogue, &tree).into_iter())
            .map(|path| path[..path.len() - 1].to_vec())
            .collect();
        vec![Work::Fit {
            slots,
            supply: Supply::Wheel(part(rim, ""), part(tire, size)),
            keep: Vec::new(),
        }]
    };
    let tall = wheels("vireo.rim.alloy", "tire.street", "205/55 R15");
    let fit = ask(&mut server, &mut anna, tall);
    assert_eq!((fit.hits.len(), fit.refused.len()), (0, 2), "{fit:?}");
    assert_eq!(fit.refused[0].solids.len(), 2);
    let why = connection_of(&anna).refused.clone().expect("why not").0;
    assert!(why.starts_with("The front left tire hits the "), "{why}");
    assert!(why.ends_with(" at full lock, on both sides"), "{why}");
    assert_eq!(car(&mut anna).setup.car, tree);
    let other = wheels("tessel.rim.alloy", "tire.street", "195/55 R15");
    assert_eq!(ask(&mut server, &mut anna, other), Default::default());
    let why = connection_of(&anna).refused.clone().expect("why not").0;
    assert!(
        why.contains("drilled 5×114.3, and the hub is 4×100"),
        "{why}"
    );
    let low = wheels("vireo.rim.alloy", "tire.street", "205/50 R15");
    assert_eq!(ask(&mut server, &mut anna, low), Default::default());
    assert_eq!(connection_of(&anna).refused, None);
    assert_eq!(car(&mut anna).setup.build.wheels[0].tire.width, 205);
}

/// An alignment shop's settings that move the wheels are checked too: a coilover's perch turned down
/// under the biggest tires the arches take is refused, saying what would hit; the perch a little
/// down is done, and so is any other setting on a car that didn't fit before.
#[test]
fn an_alignment_shop_refuses_a_height_that_puts_the_tires_in_the_wells() {
    // Coilovers all round, on wells no higher than the car needs as it stands now.
    let every = crate::catalogue::with_every_variant();
    let mut coilovers = crate::catalogue::trim(&every, "vireo.1-6").car.clone();
    crate::catalogue::on_track_springs(&every, &mut coilovers);
    let setup = CarSetup::looked_at(&every, &coilovers, &[]).unwrap();
    let up = setup.front.bumped(setup.corner_mass(true));
    let top = 2.0 * setup.front.tire.radius + up + 0.002;
    let catalogue = crate::catalogue::changed(&every, |catalogue| {
        for trim in &mut catalogue.trims {
            if trim.id == "vireo.1-6" {
                trim.car = coilovers.clone();
            }
        }
        let shell = crate::items::by_id(catalogue, "vireo").unwrap();
        let mut geometry = (**catalogue.geometry.of(shell).unwrap()).clone();
        for well in &mut geometry.wells {
            well.top = top;
        }
        catalogue.geometry.0[shell] = Some(Arc::new(geometry));
    });
    let (mut server, mut anna) = at_a(crate::shops::ShopKind::Alignment, catalogue.clone());
    let tree = car(&mut anna).setup.car.clone();
    let slots = &tree.def(&catalogue).slots;
    let front: Vec<u8> = (slots.iter().enumerate())
        .filter(|(_, slot)| slot.kind == Kind::Damper)
        .map(|(n, _)| n as u8)
        .take(2)
        .collect();
    let perches = |to: f32| -> Vec<Work> {
        (front.iter())
            .map(|&at| Work::Knob {
                at: vec![at],
                knob: 0,
                value: to,
            })
            .collect()
    };
    let fit = ask(&mut server, &mut anna, perches(-45.0));
    assert!(fit.hits.is_empty() && !fit.refused.is_empty(), "{fit:?}");
    let why = connection_of(&anna).refused.clone().expect("why not").0;
    assert!(
        why.starts_with("The front left tire hits the top of the front wheel well by "),
        "{why}"
    );
    assert!(why.ends_with(" over a hard bump, on both sides"), "{why}");
    assert_eq!(car(&mut anna).setup.car, tree);
    assert_eq!(
        ask(&mut server, &mut anna, perches(10.0)),
        Default::default()
    );
    assert_eq!(connection_of(&anna).refused, None);
    assert_eq!(car(&mut anna).setup.build.perches[0], Some(10.0));
}

/// At a fabrication shop the server finds a way for a pipe of tube and the player has it made of the
/// plan; nobody else makes one.
#[test]
fn a_pipe_is_laid_made_and_fitted_at_a_fabrication_shop() {
    use crate::geometry::exhaust::making::Wanted;
    use crate::physics::exhaust::Stage;
    let catalogue = crate::catalogue::builtin();
    let kind = Kind::Exhaust(Stage::Front);
    let made = |anna: &mut App| {
        let tree = car(anna).setup.car.clone();
        tree.find(&catalogue, kind)
            .and_then(|item| item.shape.clone())
    };
    let mut shape = None;
    for word in ["fabrication", "car"] {
        let shop = crate::shops::ShopKind::named(word);
        let (mut server, mut anna) = at_a(shop, catalogue.clone());
        let at = path_of(&catalogue, &car(&mut anna).setup.car, kind).unwrap();
        let wanted = Wanted {
            place: Some(at[0]),
            bore: 50.0,
            length: 0.0,
        };
        let mut connection = anna.world_mut().resource_mut::<Connection>();
        connection.lay(wanted);
        let mut answer = None;
        for _ in 0..600 {
            run(&mut [&mut server, &mut anna], 5);
            let mut connection = anna.world_mut().resource_mut::<Connection>();
            if !connection.laying() {
                answer = connection.laid();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let answer = answer.expect("an answer");
        if word == "fabrication" {
            shape = Some(answer.unwrap().shape());
        } else {
            assert_eq!(answer, Err("Nobody bends tubes here".into()));
        }
        let shape = shape.clone().unwrap();
        let def = (catalogue.defs.iter())
            .position(|def| def.made() && def.kind == kind)
            .unwrap();
        let work = Work::Fit {
            slots: vec![at],
            supply: Supply::Made {
                def: def as u16,
                shape: Box::new(shape.clone()),
            },
            keep: Vec::new(),
        };
        ask(&mut server, &mut anna, vec![work]);
        let refused = connection_of(&anna).refused.clone().map(|(why, _)| why);
        if word == "fabrication" {
            assert_eq!(refused, None);
            assert_eq!(made(&mut anna).as_deref(), Some(&shape));
        } else {
            let why = "Only a fabrication shop makes parts of tube";
            assert_eq!(refused.as_deref(), Some(why));
            assert_eq!(made(&mut anna), None);
        }
    }
}
