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

/// At a tuning shop a part bought goes into the trunk, is held there, or is shipped to a
/// shop that keeps parts, which then holds it for the player (the server puts it there,
/// checking the room as `Stash::Ship` does): a car workshop far off, held up to
/// `SHOP_HOLD`; this very shop, or one that keeps no parts, is refused.
#[test]
fn a_part_bought_at_a_tuning_shop_is_shipped_to_a_workshop() {
    use crate::fitting::{Dest, Supply, Work};
    use crate::shops::{Shop, ShopKind};
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    let shop = |kind, name: &str, at| Shop {
        kind,
        name: name.into(),
        at,
        heading: 0.0,
        sells: vec!["clutch.*".into(), "engine.k20".into()],
    };
    let shops = vec![
        shop(ShopKind::named("tuning"), "Teile", Vec2::ZERO),
        shop(ShopKind::named("car"), "Werkstatt", Vec2::new(0.0, 900.0)),
        shop(ShopKind::Gas, "Tanke", Vec2::new(900.0, 0.0)),
    ];
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(shops));
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    let clutch = Supply::Part {
        def: crate::items::by_id(&catalogue, "clutch.b-series-race").unwrap() as u16,
        variant: 0,
        paint: 0,
    };
    let engine = (catalogue.assemblies.iter()).position(|a| a.id == "engine.k20");
    let engine = Supply::Assembly(engine.unwrap() as u16);
    let mut buy = |anna: &mut App, supply: &Supply, to: Dest| {
        let work = Work::Buy {
            supply: supply.clone(),
            to,
        };
        anna.world_mut()
            .resource_mut::<Connection>()
            .work(vec![work]);
        run(&mut [&mut server, anna], 20);
        let why = connection(anna)
            .refused
            .as_ref()
            .map(|(why, _)| why.clone());
        anna.world_mut().resource_mut::<Connection>().refused = None;
        why
    };
    let held = |anna: &App, shop: usize| connection(anna).owned.held_at(shop).len();
    assert_eq!(buy(&mut anna, &clutch, Dest::Trunk), None);
    assert_eq!(car(&mut anna).setup.cargo.len(), 1);
    assert_eq!(buy(&mut anna, &engine, Dest::Here), None);
    assert_eq!(held(&anna, 0), 1);
    assert_eq!(buy(&mut anna, &engine, Dest::Ship(1)), None);
    assert_eq!((held(&anna, 0), held(&anna, 1)), (1, 1));
    // The car's parts (the tires wear as it stands).
    fn parts(item: &crate::items::Item) -> Vec<usize> {
        let mut defs = vec![item.def];
        defs.extend(item.slots.iter().flatten().flat_map(parts));
        defs
    }
    let car_now = parts(&car(&mut anna).setup.car);
    assert!(buy(&mut anna, &clutch, Dest::Ship(0)).is_some());
    assert!(buy(&mut anna, &clutch, Dest::Ship(2)).is_some());
    assert!(buy(&mut anna, &clutch, Dest::Ship(9)).is_some());
    for _ in 1..crate::owned::SHOP_HOLD {
        assert_eq!(buy(&mut anna, &clutch, Dest::Ship(1)), None);
    }
    assert_eq!(held(&anna, 1), crate::owned::SHOP_HOLD);
    let why = buy(&mut anna, &clutch, Dest::Ship(1)).unwrap();
    assert!(why.contains("at most"), "{why}");
    assert_eq!(parts(&car(&mut anna).setup.car), car_now, "nothing fitted");
}

/// A workshop whose file asks money for its work is paid for what it does, once; without enough in
/// the wallet it does nothing and says what it costs.
#[test]
fn a_shops_work_is_paid_for() {
    use crate::fitting::{Work, path_of};
    use crate::items::Kind;
    use crate::shops::{PartsShop, Shop, ShopKind};
    use crate::trade::START_MONEY;
    let catalogue = crate::catalogue::changed(&crate::catalogue::builtin(), |catalogue| {
        for shop in &mut catalogue.shops {
            let mut dear = PartsShop::clone(shop);
            dear.prices.taking_off = START_MONEY as u32 * 2 / 3;
            *shop = Arc::new(dear);
        }
    });
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let shop = Shop {
        kind: ShopKind::called(&catalogue, "car").unwrap(),
        name: "Werkstatt".into(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: Vec::new(),
    };
    server.insert_resource(crate::catalogue::Current(catalogue.clone()));
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    let tree = car(&mut anna).setup.car.clone();
    let mut off = |kind: Kind| {
        let slot = path_of(&catalogue, &tree, kind).unwrap();
        let works = vec![Work::Remove { slot: slot.clone() }];
        (anna.world_mut().resource_mut::<Connection>()).work(works);
        run(&mut [&mut server, &mut anna], 30);
        let gone = crate::fitting::item_at(&car(&mut anna).setup.car, &slot).is_none();
        let connection = connection(&anna);
        let why = connection.refused.as_ref().map(|(why, _)| why.clone());
        (gone, connection.owned.money, why)
    };
    let left = START_MONEY - START_MONEY * 2 / 3;
    assert_eq!(off(Kind::Horn), (true, left, None));
    let (gone, money, why) = off(Kind::Deadening);
    assert_eq!((gone, money), (false, left));
    assert!(why.unwrap().starts_with("That costs "));
}

/// Another car bought before the last one bought has started: refused, or that one would be gone.
#[test]
fn a_car_bought_before_the_last_one_started_doesnt_replace_it() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    let start = car(&mut anna).setup.car.def;
    for trim in [1, 2] {
        let buy = protocol::ToServer::Buy {
            trim,
            trade_in: false,
        };
        anna.world_mut().resource_mut::<Connection>().say(&buy);
    }
    run(&mut [&mut server, &mut anna], 60);
    let connection = connection(&anna);
    assert!(connection.refused.is_some(), "not refused");
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peer = peers.single(server.world()).unwrap();
    let spec = peer.shadow.driven().unwrap();
    let catalogue = &spec.build.catalogue;
    assert_eq!(spec.car.def, catalogue.trims[1].car.def);
    assert_eq!(peer.owned.cars.len(), 1, "the first car");
    assert_eq!(peer.owned.cars[0].spec.car.def, start);
}

/// Buying the very trim driven, unchanged: the showroom is left only once the server has given
/// it, and stays with the reason where it's refused.
#[test]
fn a_car_like_the_one_driven_is_bought_only_when_the_server_says_so() {
    use crate::garage::Showroom;
    use crate::garage::showroom::Buying;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    let trim = catalogue.start;
    let chassis = (0..catalogue.chassis.len())
        .find(|&chassis| {
            let trims = crate::items::trims_of(&catalogue, chassis);
            trims.iter().any(|t| t.id == catalogue.trims[trim].id)
        })
        .unwrap();
    let place = (crate::items::trims_of(&catalogue, chassis).iter())
        .position(|t| t.id == catalogue.trims[trim].id)
        .unwrap();
    let shown = Showroom {
        chassis,
        trim: place,
    };
    let buy = |anna: &mut App| {
        let mut asking = anna.world_mut().resource_mut::<Connection>();
        asking.refused = None;
        asking.say(&protocol::ToServer::Buy {
            trim: trim as u16,
            trade_in: false,
        });
        let buying = Buying::new(shown, &asking);
        let setup = car(anna).setup.clone();
        assert!(!buying.done(connection(anna), &setup), "not answered");
        buying
    };
    let done = |anna: &mut App, buying: &Buying| {
        let setup = car(anna).setup.clone();
        buying.done(connection(anna), &setup)
    };
    let buying = buy(&mut anna);
    run(&mut [&mut server, &mut anna], 60);
    assert!(done(&mut anna, &buying), "bought");
    // The garage full, it's refused.
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let parked = peer.owned.cars[0].clone();
    peer.owned.cars = vec![parked; crate::owned::GARAGE_CARS];
    let buying = buy(&mut anna);
    run(&mut [&mut server, &mut anna], 60);
    assert!(connection(&anna).refused.is_some(), "not refused");
    assert!(!done(&mut anna, &buying), "left before the reason was seen");
}

/// Loose parts put into the trunk and taken out leave the car as worn and as full as it was.
#[test]
fn parts_loaded_and_unloaded_leave_the_car_as_worn_and_as_full() {
    use crate::owned::Stash;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    with_shop(&mut server, crate::shops::ShopKind::Garage);
    let mut anna = driver(&listener, "Anna");
    teleport(&mut anna, |car| {
        car.drivetrain.engine.damage.head_gasket = 0.5;
        car.corners[0].tread.wear[2] = 0.3;
        let tank = car.setup.tank.litres;
        car.refuel(7.0 / tank);
    });
    run(&mut [&mut server, &mut anna], 60);
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let catalogue = peer.shadow.spec().unwrap().build.catalogue.clone();
    let clutch = crate::items::by_id(&catalogue, "clutch.b-series").unwrap();
    (peer.owned.parts).push(crate::items::Item::new(&catalogue, clutch, 0));
    for (stash, carried) in [(Stash::Load { item: 0 }, 1), (Stash::Unload { item: 0 }, 0)] {
        (anna.world_mut().resource_mut::<Connection>()).say(&protocol::ToServer::Stash(stash));
        run(&mut [&mut server, &mut anna], 60);
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let car = (peers.single(server.world()).unwrap().shadow.latest()).unwrap();
        assert_eq!(car.setup.cargo.len(), carried);
        let gasket = car.drivetrain.engine.damage.head_gasket;
        let worn = (gasket, car.corners[0].tread.wear[2]);
        assert!(worn.0 >= 0.5 && worn.1 >= 0.3, "{stash:?}: {worn:?}");
        let litres = car.fuel.litres();
        assert!((6.8..=7.0).contains(&litres), "{stash:?}: {litres} L");
    }
}
