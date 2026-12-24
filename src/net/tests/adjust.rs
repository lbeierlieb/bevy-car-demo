//! The seat and the mirrors set from the driver's seat (`ToServer::Adjust`): the server's call.

use super::*;
use crate::adjust;
use crate::body::model::MirrorKind;

#[test]
fn a_mirror_and_the_seat_are_set_on_the_car_as_it_drives() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    run(&mut [&mut server, &mut anna], 60);
    let left = |setup: &CarSetup| {
        adjust::mirror(&setup.build.catalogue, &setup.car, MirrorKind::Left).unwrap()
    };
    let path = left(&car(&mut anna).setup);
    let mut set = |path: &[u8], knob, value| {
        (anna.world_mut().resource_mut::<Connection>()).adjust(path, knob, value);
        run(&mut [&mut server, &mut anna], 30);
        let tilt = |car: &crate::items::Item, catalogue: &crate::catalogue::Shared| {
            adjust::mirror_tilt(catalogue, car, MirrorKind::Left)
        };
        let setup = car(&mut anna).setup.clone();
        let catalogue = setup.build.catalogue.clone();
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        // The car driven, the one to be saved and the game's have it alike.
        let ours = tilt(&setup.car, &catalogue);
        assert_eq!(
            tilt(&peer.shadow.car().unwrap().setup.car, &catalogue),
            ours
        );
        assert_eq!(tilt(&peer.shadow.driven().unwrap().car, &catalogue), ours);
        let connection = anna.world().resource::<Connection>();
        let why = (connection.adjust_refused.clone()).map(|(why, _)| why);
        (ours, setup.eyes_moved, why)
    };
    assert_eq!(set(&path, 0, 4.0), ([4.0, 0.0], Vec3::ZERO, None));
    let (tilt, _, why) = set(&path, 1, 40.0);
    assert_eq!(
        (tilt, why.as_deref()),
        ([4.0, 0.0], Some("It doesn't go that far"))
    );
    // The door it's on has nothing to set.
    assert!(set(&path[..1], 0, 1.0).2.is_some());
    // The seat, back by 6 cm.
    let catalogue = crate::catalogue::builtin();
    let slots = &crate::catalogue::trim(&catalogue, "vireo.1-6")
        .car
        .def(&catalogue)
        .slots;
    let seat = (slots.iter())
        .position(|slot| slot.kind == crate::items::Kind::Seat(crate::items::Seat::Front))
        .unwrap();
    let (_, eyes, why) = set(&[seat as u8], 0, 6.0);
    assert_eq!((eyes, why), (Vec3::new(0.0, 0.0, 0.06), None));
}
