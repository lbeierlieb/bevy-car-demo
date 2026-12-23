//! Tuning from the laptop in the car (`ToServer::LaptopTune`): the server's call.

use super::*;
use crate::items::{Does, Gadget, Item, Kind};
use crate::spec::CarSpec;

/// The start car with a programmable ECU (its tune the factory's on that model), and
/// the laptop if `laptop`.
fn programmable(laptop: bool) -> CarSpec {
    let catalogue = crate::catalogue::with_every_variant();
    let mut spec = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap());
    let place = (catalogue.ecus.iter())
        .position(|ecu| ecu.id == "ecu.programmable-4")
        .unwrap();
    let def = |does: &Does| catalogue.defs.iter().position(|d| d.does == *does);
    let slots = spec.car.def(&catalogue).slots.clone();
    for (slot, item) in slots.iter().zip(&mut spec.car.slots) {
        let wanted = match slot.kind {
            Kind::Ecu => def(&Does::Ecu(place)),
            Kind::Gadget(Gadget::Laptop) if laptop => {
                (catalogue.defs.iter()).position(|d| d.id == "laptop.tuning")
            }
            _ => continue,
        };
        *item = Some(Item::new(&catalogue, wanted.unwrap(), 0));
    }
    (spec.build, spec.parts) = spec.car.resolve(&catalogue).unwrap();
    spec.ecu.model = catalogue.ecus[place].model;
    spec
}

/// Anna's car as `spec` says, then a tune with the rev limit 500 rpm lower sent from her
/// laptop: the rev limit her game's car and the server's have after, and why not, if not.
fn anna_retunes(spec: CarSpec) -> (f32, f32, Option<String>) {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // (Parts for hardware the factory doesn't fit: the programmable ECU.)
    every_variant(&mut server);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 60);
    let spec = Box::new(spec);
    (anna.world_mut().resource_mut::<Connection>()).say(&protocol::ToServer::PutSpec { spec });
    run(&mut [&mut server, &mut anna], 60);
    let mut ecu = car(&mut anna).setup.engine.build.ecu.clone();
    ecu.rev_limit -= 500.0;
    (anna.world_mut().resource_mut::<Connection>()).laptop_tune(&ecu);
    run(&mut [&mut server, &mut anna], 30);
    let ours = car(&mut anna).setup.engine.build.ecu.rev_limit;
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).unwrap();
    let theirs = peer.shadow.car().unwrap().setup.engine.build.ecu.rev_limit;
    assert_eq!(peer.shadow.driven().unwrap().ecu.rev_limit, theirs);
    let why = (anna.world().resource::<Connection>().laptop_refused.clone()).map(|(why, _)| why);
    (ours, theirs, why)
}

#[test]
fn a_laptop_tune_goes_on_the_car_as_it_drives() {
    let spec = programmable(true);
    let limit = spec.ecu.rev_limit;
    let (ours, theirs, why) = anna_retunes(spec);
    assert_eq!(why, None);
    assert_eq!((ours, theirs), (limit - 500.0, limit - 500.0));
}

#[test]
fn without_a_laptop_or_with_a_factory_ecu_the_server_says_no() {
    let spec = programmable(false);
    let limit = spec.ecu.rev_limit;
    let (ours, theirs, why) = anna_retunes(spec);
    assert_eq!((ours, theirs), (limit, limit));
    assert_eq!(why.as_deref(), Some("There's no laptop in the car"));
    // The start car's stock ECU, with a laptop.
    let catalogue = crate::catalogue::with_every_variant();
    let mut spec = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap());
    let slots = spec.car.def(&catalogue).slots.clone();
    let laptop = (slots.iter())
        .position(|slot| slot.kind == Kind::Gadget(Gadget::Laptop))
        .unwrap();
    let def = (catalogue.defs.iter()).position(|d| d.id == "laptop.tuning");
    spec.car.slots[laptop] = Some(Item::new(&catalogue, def.unwrap(), 0));
    let limit = spec.ecu.rev_limit;
    let (ours, theirs, why) = anna_retunes(spec);
    assert_eq!((ours, theirs), (limit, limit));
    assert!(why.unwrap().ends_with("can't be tuned"));
}
