//! Accounts: cars and parts kept, garages, used shops, trading.

use super::*;

/// A player logs in to their account; their car, changed and worn, is kept when they
/// leave and is theirs again, as it was, when they come back. Wrong passwords and
/// guests (where there are none) are refused.
#[test]
fn a_players_car_is_kept_between_sessions() {
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    with_shop(&mut server, crate::shops::ShopKind::Paint);
    let mut wrong = account_driver(&listener, "Anna", "guess");
    assert!(matches!(
        log_in(&mut server, &mut wrong),
        Status::Refused(_)
    ));
    let mut guest = account_driver(&listener, "Ben", "");
    assert!(matches!(
        log_in(&mut server, &mut guest),
        Status::Refused(_)
    ));

    let mut anna = account_driver(&listener, "anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    assert_eq!(
        connection(&anna).owned.money,
        crate::trade::START_MONEY,
        "a new account's wallet"
    );
    // Repainted in a shop, the engine worn.
    run(&mut [&mut server, &mut anna], 30);
    let build = repaint(&mut anna);
    run(&mut [&mut server, &mut anna], 30);
    teleport(&mut anna, move |car| {
        car.drivetrain.engine.damage.head_gasket = 0.25
    });
    run(&mut [&mut server, &mut anna], 30);
    // A tune saved.
    let tune = crate::tunes::Tune {
        name: "Track".into(),
        text: "# car-sim ECU tune\nrev_limit 7100\n".into(),
    };
    let act = protocol::ToServer::Tune(crate::tunes::TuneAct::Save(tune.clone()));
    anna.world_mut().resource_mut::<Connection>().say(&act);
    run(&mut [&mut server, &mut anna], 10);
    assert_eq!(connection(&anna).tunes, std::slice::from_ref(&tune));
    // Twice at once is once too many.
    let mut again = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut again),
        Status::Refused(_)
    ));
    anna.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server], 5);

    let mut back = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut back),
        Status::Joined { .. }
    ));
    run(&mut [&mut server, &mut back], 60);
    let car = car(&mut back);
    assert_eq!(car.setup.build.paint, build.paint, "the paint");
    assert_eq!(car.drivetrain.engine.damage.head_gasket, 0.25, "the wear");
    assert_eq!(connection(&back).tunes, [tune], "the tune");
    let _ = std::fs::remove_file(file);
}

/// A player at the garage park: a part a shop took off goes into the trunk, is
/// unloaded into the garage and loaded again, left at a shop; a new car puts the old one
/// in the garage, and the old one is driven again. All of it is kept when they leave.
#[test]
fn a_player_keeps_cars_and_parts_in_their_garage() {
    use crate::owned::{Source, Stash};
    use crate::shops::{Shop, ShopKind};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    let shops = vec![
        Shop {
            kind: ShopKind::Garage,
            name: "Garages".into(),
            at: Vec2::ZERO,
            heading: 0.0,
            sells: Vec::new(),
        },
        Shop {
            kind: ShopKind::named("car"),
            name: "Parts".into(),
            at: Vec2::new(0.0, 500.0),
            heading: 0.0,
            sells: Vec::new(),
        },
    ];
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(shops.clone()));
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    let ids = |items: &[crate::items::Item]| -> Vec<String> {
        (items.iter())
            .map(|item| item.def(&catalogue).id.clone())
            .collect()
    };
    let trunk = |anna: &mut App| ids(&car(anna).setup.cargo);
    let ask = |anna: &mut App, stash: Stash| {
        anna.world_mut()
            .resource_mut::<Connection>()
            .say(&protocol::ToServer::Stash(stash));
    };
    let set_shops = |server: &mut App, shops: Vec<Shop>| {
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(shops));
    };
    // A sport clutch fitted (where the garage was, a car workshop for a moment): the
    // stock one goes into the trunk. A garage fits nothing.
    let clutch = |anna: &mut App| {
        let car = &car(anna).setup.car;
        let slot = crate::fitting::path_of(&catalogue, car, crate::items::Kind::Clutch).unwrap();
        let def = catalogue
            .defs
            .iter()
            .position(|d| d.id == "clutch.b-series-sport");
        let work = crate::fitting::Work::Fit {
            slots: vec![slot],
            supply: crate::fitting::Supply::Part {
                def: def.unwrap() as u16,
                variant: 0,
                paint: 0,
            },
            keep: Vec::new(),
        };
        anna.world_mut()
            .resource_mut::<Connection>()
            .work(vec![work]);
    };
    clutch(&mut anna);
    run(&mut [&mut server, &mut anna], 30);
    assert!(trunk(&mut anna).is_empty());
    assert!(connection(&anna).refused.is_some());
    let mut workshop = shops.clone();
    workshop[0].kind = ShopKind::named("car");
    workshop[0].sells = vec!["clutch.*".into()];
    set_shops(&mut server, workshop);
    clutch(&mut anna);
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(trunk(&mut anna), ["clutch.b-series"]);
    assert_eq!(
        car(&mut anna).setup.build.clutch,
        crate::catalogue::clutch("b-series-sport")
    );
    set_shops(&mut server, shops.clone());
    // Into the garage, and back.
    ask(&mut anna, Stash::Unload { item: 0 });
    run(&mut [&mut server, &mut anna], 30);
    assert!(trunk(&mut anna).is_empty());
    assert_eq!(ids(&connection(&anna).owned.parts), ["clutch.b-series"]);
    ask(&mut anna, Stash::Load { item: 0 });
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(trunk(&mut anna), ["clutch.b-series"]);
    assert!(connection(&anna).owned.parts.is_empty());
    // Unloaded again and shipped to the parts shop, which holds it.
    ask(&mut anna, Stash::Unload { item: 0 });
    ask(&mut anna, Stash::Ship { item: 0, shop: 1 });
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(ids(connection(&anna).owned.held_at(1)), ["clutch.b-series"]);
    // Shipping from here to here isn't a thing.
    ask(
        &mut anna,
        Stash::ShipHome {
            from: Source::Here,
            item: 0,
        },
    );
    run(&mut [&mut server, &mut anna], 10);
    assert!(connection(&anna).refused.is_some());
    // Filled up.
    teleport(&mut anna, |car| car.refuel(1.0));
    run(&mut [&mut server, &mut anna], 10);
    // A new car (where the garage was, a car dealer for a moment): the sport clutch
    // one goes into the garage.
    let mut dealer = shops.clone();
    dealer[0].kind = ShopKind::Showroom;
    dealer[0].sells = vec!["vireo.*".into()];
    set_shops(&mut server, dealer);
    let buy = |anna: &mut App, trade_in| {
        anna.world_mut()
            .resource_mut::<Connection>()
            .say(&protocol::ToServer::Buy { trim: 1, trade_in });
    };
    buy(&mut anna, false);
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(connection(&anna).owned.cars.len(), 1);
    // Another, the first traded in: the garage holds as many as before.
    buy(&mut anna, true);
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(connection(&anna).owned.cars.len(), 1);
    set_shops(&mut server, shops.clone());
    // Driven nearly dry.
    let tank = car(&mut anna).setup.tank.litres;
    teleport(&mut anna, move |car| car.refuel(5.0 / tank));
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(
        car(&mut anna).setup.engine.differentials[0],
        crate::physics::drivetrain::Differential::LIMITED_SLIP,
        "the 1.8"
    );
    // The old one again, as it was (its tank full); the 1.8 goes into the garage.
    ask(&mut anna, Stash::Drive { car: 0 });
    run(&mut [&mut server, &mut anna], 60);
    assert_eq!(
        car(&mut anna).setup.build.clutch,
        crate::catalogue::clutch("b-series-sport")
    );
    assert!(car(&mut anna).fuel.litres() > 40.0);
    let garage = &connection(&anna).owned.cars;
    assert_eq!(garage.len(), 1);
    // Kept when she leaves.
    anna.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server], 5);
    let mut back = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut back),
        Status::Joined { .. }
    ));
    run(&mut [&mut server, &mut back], 30);
    assert_eq!(
        car(&mut back).setup.build.clutch,
        crate::catalogue::clutch("b-series-sport")
    );
    let owned = &connection(&back).owned;
    assert_eq!(owned.cars.len(), 1);
    assert_eq!(ids(owned.held_at(1)), ["clutch.b-series"]);
    let _ = std::fs::remove_file(file);
}

/// A player at a used parts shop: what it has, a part bought (paid for, into the
/// trunk) and sold back (for less, gone); one that's gone or too dear isn't sold. Her
/// wallet is as it was left when she comes back.
#[test]
fn a_used_parts_shop_sells_and_buys_parts() {
    use crate::shops::{Shop, ShopKind};
    use crate::trade::{START_MONEY, Trade, buying_price};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    let shop = Shop {
        kind: ShopKind::Used,
        name: "Altteile".into(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: vec!["tire.*".into()],
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    let ask = |anna: &mut App, trade: Trade| {
        anna.world_mut()
            .resource_mut::<Connection>()
            .say(&protocol::ToServer::Trade(trade));
    };
    ask(&mut anna, Trade::Look);
    run(&mut [&mut server, &mut anna], 30);
    let stock = connection(&anna).stock.clone().expect("what the shop has");
    assert!(!stock.parts.is_empty());
    let ware = stock.parts[0].clone();
    assert!(ware.price > 0 && ware.price < START_MONEY);
    // Bought: paid for, in the trunk, gone from the shop.
    ask(&mut anna, Trade::BuyPart { ware: ware.id });
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(connection(&anna).owned.money, START_MONEY - ware.price);
    assert_eq!(car(&mut anna).setup.cargo, std::slice::from_ref(&ware.item));
    let stock = connection(&anna).stock.clone().unwrap();
    assert!(stock.parts.iter().all(|w| w.id != ware.id));
    // Not twice.
    ask(&mut anna, Trade::BuyPart { ware: ware.id });
    run(&mut [&mut server, &mut anna], 30);
    assert!(connection(&anna).refused.is_some());
    assert_eq!(connection(&anna).owned.money, START_MONEY - ware.price);
    // Sold back, for less.
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    let paid = buying_price(&catalogue, &ware.item);
    assert!(paid < ware.price);
    ask(
        &mut anna,
        Trade::Sell {
            from: crate::owned::Source::Trunk,
            item: 0,
        },
    );
    run(&mut [&mut server, &mut anna], 30);
    assert!(car(&mut anna).setup.cargo.is_empty());
    let money = START_MONEY - ware.price + paid;
    assert_eq!(connection(&anna).owned.money, money);
    // Kept as it is.
    anna.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server], 5);
    let mut back = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut back),
        Status::Joined { .. }
    ));
    assert_eq!(connection(&back).owned.money, money);
    assert!(car(&mut back).setup.cargo.is_empty());
    let _ = std::fs::remove_file(file);
}

/// A player at a used car dealer: a worn car bought with the new one traded in (worth
/// something there; driven, worn as it was sold; nothing parked), then another without
/// (the old one into the garage), if there's money enough, else not.
#[test]
fn a_used_car_dealer_sells_worn_cars() {
    use crate::shops::{Shop, ShopKind};
    use crate::trade::{START_MONEY, Trade, trade_in_price};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    let shop = Shop {
        kind: ShopKind::UsedCars,
        name: "Gebrauchte".into(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: vec!["vireo.*".into()],
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    let ask = |anna: &mut App, trade: Trade| {
        anna.world_mut()
            .resource_mut::<Connection>()
            .say(&protocol::ToServer::Trade(trade));
    };
    ask(&mut anna, Trade::Look);
    run(&mut [&mut server, &mut anna], 30);
    let mut cars = connection(&anna).stock.clone().expect("the cars").cars;
    assert_eq!(cars.len(), crate::trade::USED_CARS);
    cars.sort_by_key(|w| w.price);
    let (first, second) = (cars[0].clone(), cars[1].clone());
    assert!(first.price <= START_MONEY);
    // The new car traded in.
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    let credit = trade_in_price(&catalogue, &car(&mut anna).setup.car, &[]);
    assert!(credit > 0);
    ask(
        &mut anna,
        Trade::BuyCar {
            ware: first.id,
            trade_in: true,
        },
    );
    run(&mut [&mut server, &mut anna], 60);
    let money = START_MONEY - first.price + credit;
    assert_eq!(connection(&anna).owned.money, money);
    assert!(connection(&anna).owned.cars.is_empty(), "traded in");
    assert_eq!(car(&mut anna).setup.car.paint, first.car.paint);
    let worn = car(&mut anna).corners[0].tread.wear[2];
    assert!(worn > 0.05, "worn tires: {worn}");
    // Another, the first parked (if there's money enough).
    ask(
        &mut anna,
        Trade::BuyCar {
            ware: second.id,
            trade_in: false,
        },
    );
    run(&mut [&mut server, &mut anna], 60);
    if money >= second.price {
        assert_eq!(connection(&anna).owned.money, money - second.price);
        assert_eq!(connection(&anna).owned.cars.len(), 1, "the old one parked");
        assert_eq!(car(&mut anna).setup.car.paint, second.car.paint);
    } else {
        assert!(connection(&anna).refused.is_some());
        assert_eq!(connection(&anna).owned.money, money);
        assert!(connection(&anna).owned.cars.is_empty());
    }
    // Gone from the dealer's (what was bought).
    let cars = connection(&anna).stock.clone().unwrap().cars;
    assert!(cars.iter().all(|w| w.id != first.id));
    let _ = std::fs::remove_file(file);
}

/// Runs until the database (on its thread, in real time) has done all that `apps` (the server
/// first) asked for till now, and what follows from it, and everyone's been told.
fn settle(apps: &mut [&mut App]) {
    // (What was asked reaches the server.)
    run(apps, 20);
    let started = std::time::Instant::now();
    loop {
        let server = apps[0].world().resource::<Server>();
        let accounts = server.accounts.as_ref().expect("a server with accounts");
        assert!(accounts.flush(DATABASE_WAIT), "the database never answered");
        run(apps, 1);
        let world = apps[0].world_mut();
        let mut peers = world.query::<&crate::net::server::Peer>();
        if peers.iter(world).all(|peer| peer.market_waiting == 0) {
            break;
        }
        assert!(started.elapsed() < DATABASE_WAIT, "never settled");
    }
    run(apps, 20);
}

/// The wallets as the database has them after a sale wait until the sale was told: taken up
/// before it, a seller playing here would be paid twice.
#[test]
fn wallets_read_after_a_sale_are_told_after_it() {
    use crate::net::accounts::{MarketReply, PART};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, true);
    let mut server = server.world_mut().resource_mut::<Server>();
    let accounts = server.accounts.as_mut().unwrap();
    accounts.login(1, "Anna", "secret");
    assert!(accounts.flush(DATABASE_WAIT));
    let (_, anna) = accounts.answers().remove(0);
    let anna = anna.expect("let in").account.unwrap();
    let offer = (PART, "a part".to_string(), 1_000);
    accounts.offer(1, (anna, "Anna".into()), offer, Default::default());
    assert!(accounts.flush(DATABASE_WAIT));
    let replies = accounts.market(None);
    let [(1, MarketReply::Offered(Ok(offer)))] = replies[..] else {
        panic!("{replies:?}");
    };
    accounts.refresh(vec![anna]);
    accounts.buy_offer(2, None, offer, 1_000);
    accounts.refresh(vec![anna]);
    assert!(accounts.flush(DATABASE_WAIT));
    let start = crate::trade::START_MONEY;
    assert_eq!(accounts.balances(), [[(anna, start)]]);
    let replies = accounts.market(None);
    assert!(
        matches!(replies[..], [(2, MarketReply::Bought(Ok(_)))]),
        "{replies:?}"
    );
    assert_eq!(accounts.balances(), [[(anna, start + 1_000)]]);
    let _ = std::fs::remove_file(file);
}

/// Two players at the marketplace: Anna offers a part from her garage (locked there,
/// gone from what she owns), Ben sees it and buys it (not at another price, and only
/// once): the money goes to her, the part to his garage. She takes another offer back
/// (into her garage; it can't be bought then), and is paid for a third while she's
/// away. A guest can buy but not offer.
#[test]
fn players_trade_at_the_marketplace() {
    use crate::net::server::Peer;
    use crate::shops::{Shop, ShopKind};
    use crate::trade::{Offering, Origin, START_MONEY, Trade};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, true);
    // (Parts for hardware the factory doesn't fit.)
    every_variant(&mut server);
    let shop = Shop {
        kind: ShopKind::Market,
        name: "Markt".into(),
        at: Vec2::ZERO,
        heading: 0.0,
        sells: Vec::new(),
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![shop]));
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    let mut ben = account_driver(&listener, "Ben", "secret");
    assert!(matches!(
        log_in(&mut server, &mut ben),
        Status::Joined { .. }
    ));
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    // Three parts in Anna's garage, there for the test.
    let clutch = |id: &str| {
        let def = catalogue.defs.iter().position(|d| d.id == id).unwrap();
        crate::items::Item::new(&catalogue, def, 0)
    };
    let parts = [
        clutch("clutch.b-series-sport"),
        clutch("clutch.b-series-race"),
        clutch("clutch.b-series"),
    ];
    let mut peers = server.world_mut().query::<&mut Peer>();
    for mut peer in peers.iter_mut(server.world_mut()) {
        if peer.name.as_deref() == Some("Anna") {
            peer.owned.parts = parts.to_vec();
            peer.owned.touch();
        }
    }
    let ask = |player: &mut App, trade: Trade| {
        player
            .world_mut()
            .resource_mut::<Connection>()
            .say(&protocol::ToServer::Trade(trade));
    };
    let offer = |anna: &mut App, price| {
        let what = Offering::Part {
            from: Origin::Garage,
            item: 0,
        };
        ask(anna, Trade::Offer { what, price });
    };
    offer(&mut anna, 12_000);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert_eq!(connection(&anna).owned.parts, parts[1..], "locked there");
    let market = connection(&anna).market.clone().expect("the offers");
    assert_eq!(market.offers.len(), 1);
    assert!(market.offers[0].mine);
    // Ben looks and buys.
    ask(&mut ben, Trade::Look);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    let offers = connection(&ben).market.clone().expect("the offers").offers;
    assert_eq!(offers.len(), 1);
    let first = offers[0].clone();
    assert!(!first.mine);
    assert_eq!(first.seller, "Anna");
    assert_eq!(first.what, crate::trade::Offered::Part(parts[0].clone()));
    let buy = |ben: &mut App, offer: u64, price| ask(ben, Trade::BuyOffer { offer, price });
    buy(&mut ben, first.id, 9_000);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert!(connection(&ben).refused.is_some(), "another price");
    assert!(connection(&ben).owned.parts.is_empty());
    buy(&mut ben, first.id, 12_000);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert_eq!(connection(&ben).owned.parts, [parts[0].clone()]);
    assert_eq!(connection(&ben).owned.money, START_MONEY - 12_000);
    assert_eq!(connection(&anna).owned.money, START_MONEY + 12_000);
    assert!(connection(&ben).market.as_ref().unwrap().offers.is_empty());
    buy(&mut ben, first.id, 12_000);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert!(connection(&ben).refused.is_some(), "sold already");
    assert_eq!(connection(&ben).owned.money, START_MONEY - 12_000);
    // Offered and taken back.
    offer(&mut anna, 5_000);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert_eq!(connection(&anna).owned.parts, parts[2..]);
    let second = connection(&anna).market.clone().unwrap().offers[0].clone();
    ask(&mut anna, Trade::Withdraw { offer: second.id });
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert_eq!(connection(&anna).owned.parts.len(), 2);
    assert!(connection(&anna).owned.parts.contains(&parts[1]));
    buy(&mut ben, second.id, 5_000);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    assert!(connection(&ben).refused.is_some(), "taken back");
    // Offered, and bought while she's away: paid all the same.
    offer(&mut anna, 2_500);
    settle(&mut [&mut server, &mut anna, &mut ben]);
    let third = connection(&anna).market.clone().unwrap().offers[0].clone();
    anna.world_mut().resource_mut::<Connection>().close();
    run(&mut [&mut server, &mut ben], 5);
    buy(&mut ben, third.id, 2_500);
    settle(&mut [&mut server, &mut ben]);
    assert_eq!(connection(&ben).owned.parts.len(), 2);
    let mut back = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut back),
        Status::Joined { .. }
    ));
    assert_eq!(connection(&back).owned.money, START_MONEY + 12_000 + 2_500);
    assert_eq!(connection(&back).owned.parts.len(), 1);
    // A guest buys, but can't offer.
    let mut cleo = account_driver(&listener, "Cleo", "");
    assert!(matches!(
        log_in(&mut server, &mut cleo),
        Status::Joined { .. }
    ));
    offer(&mut back, 3_000);
    settle(&mut [&mut server, &mut back, &mut cleo]);
    let fourth = connection(&back).market.clone().unwrap().offers[0].clone();
    buy(&mut cleo, fourth.id, 3_000);
    settle(&mut [&mut server, &mut back, &mut cleo]);
    assert_eq!(connection(&cleo).owned.parts.len(), 1);
    assert_eq!(connection(&cleo).owned.money, START_MONEY - 3_000);
    assert_eq!(connection(&back).owned.money, START_MONEY + 17_500);
    let what = Offering::Part {
        from: Origin::Garage,
        item: 0,
    };
    ask(&mut cleo, Trade::Offer { what, price: 100 });
    settle(&mut [&mut server, &mut cleo]);
    assert!(connection(&cleo).refused.is_some());
    assert_eq!(connection(&cleo).owned.parts.len(), 1);
    let _ = std::fs::remove_file(file);
}

/// A guest asking for two offers at once, each worth more than half of what's in their wallet,
/// gets the first: the money is spent once. Two asked for at once into a garage with room for one
/// more part likewise; and an offer taken back needs room there too.
#[test]
fn two_offers_bought_at_once_are_paid_and_stored_for_both() {
    use crate::owned::GARAGE_PARTS;
    use crate::shops::ShopKind;
    use crate::trade::{Offering, Origin, START_MONEY, Trade};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, true);
    with_shop(&mut server, ShopKind::Market);
    let mut anna = account_driver(&listener, "Anna", "secret");
    log_in(&mut server, &mut anna);
    let mut cleo = account_driver(&listener, "Cleo", "");
    log_in(&mut server, &mut cleo);
    let catalogue = car(&mut anna).setup.build.catalogue.clone();
    let clutch = (catalogue.defs.iter())
        .position(|def| def.id == "clutch.b-series")
        .unwrap();
    let part = crate::items::Item::new(&catalogue, clutch, 0);
    let ask = |player: &mut App, trade: Trade| {
        (player.world_mut().resource_mut::<Connection>()).say(&protocol::ToServer::Trade(trade));
    };
    let offer = |server: &mut App, anna: &mut App, price| {
        let mut peer = peer_mut(server, "Anna");
        peer.owned.parts.insert(0, part.clone());
        peer.owned.touch();
        let what = Offering::Part {
            from: Origin::Garage,
            item: 0,
        };
        ask(anna, Trade::Offer { what, price });
        settle(&mut [server, anna]);
        let offers = &connection(anna).market.as_ref().unwrap().offers;
        offers.iter().map(|offer| offer.id).max().unwrap()
    };
    let price = START_MONEY / 5 * 3;
    let dear = [0, 1].map(|_| offer(&mut server, &mut anna, price));
    for offer in dear {
        ask(&mut cleo, Trade::BuyOffer { offer, price });
    }
    settle(&mut [&mut server, &mut anna, &mut cleo]);
    assert_eq!(connection(&cleo).owned.money, START_MONEY - price);
    assert_eq!(connection(&cleo).owned.parts.len(), 1);
    assert_eq!(connection(&anna).owned.money, START_MONEY + price);
    // Room for one more part.
    let cheap = [0, 1].map(|_| offer(&mut server, &mut anna, 100));
    let mut peer = peer_mut(&mut server, "Cleo");
    peer.owned.parts = vec![part.clone(); GARAGE_PARTS - 1];
    for offer in cheap {
        ask(&mut cleo, Trade::BuyOffer { offer, price: 100 });
    }
    settle(&mut [&mut server, &mut anna, &mut cleo]);
    assert_eq!(
        peer_mut(&mut server, "Cleo").owned.parts.len(),
        GARAGE_PARTS
    );
    // Anna's garage full, her offer stays up; with room it's back.
    let mut peer = peer_mut(&mut server, "Anna");
    let had = std::mem::replace(&mut peer.owned.parts, vec![part.clone(); GARAGE_PARTS]);
    let back = Trade::Withdraw { offer: dear[1] };
    ask(&mut anna, back);
    settle(&mut [&mut server, &mut anna]);
    let mut peer = peer_mut(&mut server, "Anna");
    assert_eq!(peer.owned.parts.len(), GARAGE_PARTS);
    let parts = had.len();
    peer.owned.parts = had;
    ask(&mut anna, back);
    settle(&mut [&mut server, &mut anna]);
    assert_eq!(peer_mut(&mut server, "Anna").owned.parts.len(), parts + 1);
    let _ = std::fs::remove_file(file);
}

/// The peer called `name` on `server`, to look at or change.
fn peer_mut<'a>(server: &'a mut App, name: &str) -> Mut<'a, crate::net::server::Peer> {
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    (peers.iter_mut(server.world_mut()))
        .find(|peer| peer.name.as_deref() == Some(name))
        .unwrap()
}

/// Whether a player's game has a car.
fn has_car(app: &mut App) -> bool {
    (app.world_mut().query_filtered::<(), With<Car>>())
        .iter(app.world())
        .count()
        > 0
}

/// A player back without a car driven (it went while they played, and was saved so) but
/// one in the garage is put in the garage park's hall without one, kept there (half a
/// minute on, still there: its game says it's here without a car's inputs) until they drive one of the garage's
/// out (its tank dry, its engine switched off). One put there with an empty garage gets
/// the start car from their parents, once, at the garage park, its engine running. (A player back with no car at all is given the start car at once.)
#[test]
fn a_player_back_without_a_car_drives_out_of_the_garage() {
    use crate::owned::{Parked, Stash};
    let listener = LoopbackListener::default();
    let (file, mut server) = server_with_accounts(&listener, false);
    let garage = crate::shops::Shop {
        kind: crate::shops::ShopKind::Garage,
        name: "Garages".to_string(),
        at: Vec2::new(225.0, 60.0),
        heading: 0.0,
        sells: Vec::new(),
    };
    let with = server.world_mut().remove_resource::<Server>().unwrap();
    server.insert_resource(with.with_shops(vec![garage.clone()]));
    let carless = |server: &mut App, back: &mut App, name: &str| {
        assert_eq!(connection(back).carless, Some(0));
        assert!(!has_car(back));
        assert!(peer_mut(server, name).carless());
        assert_eq!(on_server(server, name), None);
    };
    // Anna loses the car driven (keeping a copy of it in her garage), and leaves.
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    {
        let mut peer = peer_mut(&mut server, "Anna");
        let (spec, condition) = peer.shadow.take_car().expect("a car");
        // (Its tank run dry.)
        let condition = crate::saved::Condition {
            fuel: 0.0,
            ..condition
        };
        peer.owned.cars.push(Parked { spec, condition });
        peer.owned.touch();
    }
    anna.world_mut().resource_mut::<Connection>().close();
    settle(&mut [&mut server]);
    let mut anna = account_driver(&listener, "Anna", "secret");
    assert!(matches!(
        log_in(&mut server, &mut anna),
        Status::Joined { .. }
    ));
    carless(&mut server, &mut anna, "Anna");
    // Half a minute on: still there.
    run(&mut [&mut server, &mut anna], (35.0 / FRAME) as usize);
    assert!(matches!(connection(&anna).status, Status::Joined { .. }));
    // No free car with one in the garage.
    let say = |app: &mut App, stash: Stash| {
        let message = protocol::ToServer::Stash(stash);
        app.world_mut().resource_mut::<Connection>().say(&message);
    };
    say(&mut anna, Stash::FreeCar);
    run(&mut [&mut server, &mut anna], 30);
    let (why, _) = connection(&anna).refused.clone().expect("not refused");
    assert!(why.contains("in your garage"), "{why}");
    assert_eq!(connection(&anna).carless, Some(0));
    // Out in the garage's car, at the garage park.
    say(&mut anna, Stash::Drive { car: 0 });
    run(&mut [&mut server, &mut anna], 120);
    assert_eq!(connection(&anna).carless, None);
    assert!(has_car(&mut anna));
    assert!(car(&mut anna).body.position.xz().distance(garage.at) < 1.0);
    let there = on_server(&mut server, "Anna").expect("no car on the server");
    assert!(there.xz().distance(garage.at) < 1.0, "{there}");
    assert!(connection(&anna).owned.cars.is_empty());
    assert!(!peer_mut(&mut server, "Anna").carless());
    // Its tank dry, it comes switched off (started, it would die at once).
    let engine = |server: &mut App, player: &mut App, name: &str| {
        let theirs = peer_mut(server, name)
            .shadow
            .latest()
            .unwrap()
            .drivetrain
            .clone();
        let ours = car(player).drivetrain.clone();
        assert_eq!(theirs.running, ours.running, "{name}");
        assert_eq!(theirs.switched_off(), ours.switched_off(), "{name}");
        (ours.running, ours.switched_off())
    };
    assert_eq!(engine(&mut server, &mut anna, "Anna"), (false, true));

    // Ben's car goes while he plays, and he's put in the hall: his garage is empty, so his
    // parents give him the start car, once.
    let mut ben = account_driver(&listener, "Ben", "secret");
    assert!(matches!(
        log_in(&mut server, &mut ben),
        Status::Joined { .. }
    ));
    let home = (server.world().resource::<Server>())
        .garage_near(Vec2::ZERO)
        .expect("a garage park");
    {
        let mut peer = peer_mut(&mut server, "Ben");
        peer.shadow.take_car().expect("a car");
        peer.send_home(home, String::new());
    }
    run(&mut [&mut server, &mut ben], 30);
    carless(&mut server, &mut ben, "Ben");
    say(&mut ben, Stash::FreeCar);
    run(&mut [&mut server, &mut ben], 120);
    assert_eq!(connection(&ben).carless, None);
    assert!(has_car(&mut ben));
    let catalogue = (server.world().resource::<crate::catalogue::Current>().0).clone();
    let start = crate::items::Does::Chassis(car(&mut ben).setup.build.chassis);
    let given = catalogue.trims[catalogue.start].car.def(&catalogue);
    assert_eq!(given.does, start);
    assert!(car(&mut ben).body.position.xz().distance(garage.at) < 1.0);
    let there = on_server(&mut server, "Ben").expect("no car on the server");
    assert!(there.xz().distance(garage.at) < 1.0, "{there}");
    // A new car comes with its engine running.
    assert_eq!(engine(&mut server, &mut ben, "Ben"), (true, false));
    say(&mut ben, Stash::FreeCar);
    run(&mut [&mut server, &mut ben], 30);
    let (why, _) = connection(&ben).refused.clone().expect("not refused");
    assert!(why.contains("You have a car"), "{why}");
    assert!(
        peer_mut(&mut server, "Ben").owned.cars.is_empty(),
        "a second car"
    );
    let _ = std::fs::remove_file(file);
}
