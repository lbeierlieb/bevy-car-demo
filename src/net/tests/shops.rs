//! A car changed in a shop: the server takes it, a request at a time.

use super::*;

/// What the server has a player's car built as.
fn servers_build(server: &mut App) -> crate::chassis::CarBuild {
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).unwrap();
    peer.shadow.spec().unwrap().build.clone()
}

/// A car repainted at a paint shop shows the paint at once; the shop asks the server
/// for it as works, which it does and says so, and the game's car stays so. Anywhere
/// else the server refuses: the game's car is the server's again, and the reason is
/// there to show.
#[test]
fn the_server_takes_a_car_changed_in_a_shop() {
    for at_paint_shop in [true, false] {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        with_shop(
            &mut server,
            match at_paint_shop {
                true => crate::shops::ShopKind::Paint,
                false => crate::shops::ShopKind::Gas,
            },
        );
        let mut anna = driver(&listener, "Anna");
        run(&mut [&mut server, &mut anna], 60);
        let before = car(&mut anna).setup.build.clone();
        let build = repaint(&mut anna);
        assert_ne!(build.paint, before.paint, "shown at once");
        assert!(connection(&anna).waiting());
        run(&mut [&mut server, &mut anna], 10);
        let kept = if at_paint_shop { &build } else { &before };
        assert_eq!(servers_build(&mut server), *kept);
        assert_eq!(car(&mut anna).setup.build, *kept);
        let connection = connection(&anna);
        assert!(connection.your_car.is_none() && !connection.waiting());
        let why = connection.refused.as_ref().map(|(why, _)| why.as_str());
        assert_eq!(
            why,
            (!at_paint_shop).then_some("Paint is sprayed at paint shops")
        );
    }
}

/// A slider dragged at the alignment shop asks every frame: what's set shows at once
/// and stays while the server's answers are on their way, but only one request is
/// under way at a time, the next with each setting as it is by then. A change of the
/// car's the server knows nothing of doesn't stay.
#[test]
fn settings_dragged_in_a_shop_are_asked_one_request_at_a_time() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    with_shop(&mut server, crate::shops::ShopKind::Alignment);
    // Over a link six frames long each way.
    let mut anna = driver_over(Slow::new(listener.connect(), 6), "Anna", Vec2::ZERO);
    run(&mut [&mut server, &mut anna], 120);
    let requests = |anna: &App| connection(anna).requests();
    let (before, was) = (requests(&anna), car(&mut anna).setup.build.clone());
    for frame in 0..30 {
        // From what's shown: the frame before's setting is still there.
        let build = set_build(&mut anna, |build| {
            build.camber[0] -= 0.005;
            build.toe[1] += 0.005;
        });
        run(&mut [&mut server, &mut anna], 1);
        assert_eq!(car(&mut anna).setup.build, build, "frame {frame}");
    }
    let asked = requests(&anna) - before;
    assert!((2..=4).contains(&asked), "{asked} requests in 30 frames");
    run(&mut [&mut server, &mut anna], 60);
    let build = car(&mut anna).setup.build.clone();
    assert!((build.camber[0] - (was.camber[0] - 0.15)).abs() < 1e-4);
    assert!((build.toe[1] - (was.toe[1] + 0.15)).abs() < 1e-4);
    assert_eq!(servers_build(&mut server), build);
    assert!(!connection(&anna).waiting());
    assert_eq!(connection(&anna).refused, None);
}
