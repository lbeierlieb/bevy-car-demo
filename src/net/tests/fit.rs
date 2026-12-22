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
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    server.insert_resource(crate::catalogue::Current(catalogue));
    let shop = crate::swaps::shop_of_everything(crate::shops::ShopKind::Car);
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
    let clutch = swap(&tree, &catalogue, "clutch.stock", Kind::Clutch);
    assert_eq!(
        ask(&mut server, &mut anna, vec![clutch]),
        Default::default()
    );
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
    let out = Work::Remove {
        slot: path_of(&catalogue, &tree, Kind::LongBlock).unwrap(),
    };
    assert_eq!(ask(&mut server, &mut anna, vec![out]), Default::default());
}
