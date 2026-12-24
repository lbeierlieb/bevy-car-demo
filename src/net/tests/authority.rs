//! The server in charge of every car: driving, prediction, meeting other cars, putting cars back, filling up, the rescue.

use super::*;
use crate::maths;

#[test]
fn the_server_drives_a_players_car_as_they_do() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    // Anna drives off, steering this way and that, braking now and then, shifting up.
    for frame in 0..900 {
        let t = frame as f32 * FRAME as f32;
        let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.5 + 0.5 * maths::sin(t * 0.8));
        wheel.brake = Some((2.0 * (maths::sin(t * 1.3) - 0.8)).max(0.0));
        wheel.steer = Some(0.3 * maths::sin(t * 0.6));
        wheel.shift_up = frame == 200 || frame == 400;
        run(&mut [&mut server, &mut anna], 1);
    }
    // The server's states of Anna's car (since the last log) agree with hers to the bit.
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    let (corrected, compared) = prediction.corrections();
    println!("{corrected} of {compared} of the server's states corrected Anna's car");
    assert!(compared >= 20, "{compared} compared");
    assert_eq!(corrected, 0, "the server's copy went its own way");
    assert!(
        car(&mut anna).fuel.distance > 50.0,
        "Anna should have driven off"
    );
}

/// In the rain the server's car and the game's prediction meet the same weather to the
/// bit: the car carries its climate, which the server set as it started it.
#[test]
fn the_server_and_the_game_drive_alike_in_the_rain() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let rainy = (server.world_mut().remove_resource::<Server>().unwrap()).with_weather(
        crate::weather::Source::Fixed(crate::weather::Kind::HeavyRain),
    );
    server.insert_resource(rainy);
    let mut anna = driver(&listener, "Anna");
    for frame in 0..900 {
        let t = frame as f32 * FRAME as f32;
        let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(0.5 + 0.5 * maths::sin(t * 0.8));
        wheel.brake = Some((2.0 * (maths::sin(t * 1.3) - 0.8)).max(0.0));
        wheel.steer = Some(0.3 * maths::sin(t * 0.6));
        wheel.shift_up = frame == 200 || frame == 400;
        run(&mut [&mut server, &mut anna], 1);
    }
    let climate = car(&mut anna).climate.expect("Anna's car in the weather");
    let (air, wet) = climate.now();
    println!("{air:.1} °C, the road {wet:.2} wet");
    assert!(wet > 0.99, "{wet}");
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    let (corrected, compared) = prediction.corrections();
    println!("{corrected} of {compared} of the server's states corrected Anna's car");
    assert!(compared >= 20, "{compared} compared");
    assert_eq!(corrected, 0, "the server's copy went its own way");
}

/// Our car runs ahead of the server (by the way there and back, and a margin): the
/// other cars are carried on to where the server has them when it drives our car's
/// step, so that ours meets them here where it does there.
#[test]
fn other_cars_are_met_where_the_server_has_them_as_it_drives_our_step() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    // Anna's game is 100 ms from the server each way.
    let slow = Slow::new(listener.connect(), 6);
    let mut anna = driver_over(slow, "Anna", Vec2::new(-8.0, 0.0));
    let mut ben = driver(&listener, "Ben");
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    ben.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.3);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    // Where Anna's game has Ben's car as of each of her steps, and where the server has
    // it as of each of hers it drives.
    let mut ours = Vec::new();
    let mut theirs = Vec::new();
    for _ in 0..90 {
        server.update();
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let peers: Vec<_> = peers.iter(server.world()).collect();
        let peer = |name: &str| {
            *peers
                .iter()
                .find(|peer| peer.name.as_deref() == Some(name))
                .unwrap()
        };
        let ben_there = peer("Ben").shadow.car().unwrap().body.clone();
        theirs.push((
            peer("Anna").shadow.done(),
            ben_there.position,
            ben_there.velocity,
        ));
        anna.update();
        ben.update();
        let step = connection(&anna).last_step().unwrap();
        let mut remote = anna.world_mut().query::<(&RemoteCar, &Tag)>();
        let body = (remote.iter(anna.world()))
            .find(|(_, tag)| tag.0.name == "Ben")
            .and_then(|(car, _)| car.body.clone())
            .expect("Ben's car in Anna's game");
        ours.push((step, body.position));
    }
    let speed = theirs.last().unwrap().2.length();
    assert!(speed > 5.0, "Ben drives at {speed} m/s");
    let mut farthest: f32 = 0.0;
    let mut compared = 0;
    for (step, at) in ours {
        // Ben's car on the server between the server's frames around Anna's step.
        let Some(w) = theirs.windows(2).find(|w| {
            let (a, b) = (w[0].0 as i64, w[1].0 as i64);
            a <= step as i64 && (step as i64) <= b && a < b
        }) else {
            continue;
        };
        let (a, b) = (&w[0], &w[1]);
        let t = (step - a.0) as f32 / (b.0 - a.0) as f32;
        farthest = farthest.max(a.1.lerp(b.1, t).distance(at));
        compared += 1;
    }
    println!("Ben at {speed:.1} m/s: Anna's game had his car up to {farthest:.3} m off");
    assert!(compared > 30, "{compared} steps compared");
    assert!(farthest < 0.15, "up to {farthest} m off");
}

/// Anna, 100 ms from the server, drives into the back of Ben's car, driving on ahead
/// more slowly: her game feels the knock in the step it comes on the server, within a
/// few steps.
#[test]
fn a_car_rear_ended_is_met_in_the_same_step_here_and_on_the_server() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let slow = Slow::new(listener.connect(), 6);
    let mut anna = driver_over(slow, "Anna", Vec2::new(0.0, 16.0));
    let mut ben = driver(&listener, "Ben");
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    let throttle = |app: &mut App, throttle: f32| {
        app.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .throttle = Some(throttle);
    };
    throttle(&mut ben, 0.15);
    throttle(&mut anna, 1.0);
    car(&mut anna).knocks = 0.0;
    let (mut here, mut there) = (None, None);
    for _ in 0..600 {
        server.update();
        if there.is_none() {
            let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
            let peers: Vec<_> = peers.iter(server.world()).collect();
            let car = |name: &str| {
                (peers.iter())
                    .find(|peer| peer.name.as_deref() == Some(name))
                    .and_then(|peer| peer.shadow.car())
                    .unwrap()
            };
            let hull = |car: &Car| car.setup.hull.placed(car.body.position, car.body.rotation);
            if hull(car("Anna")).contact(&hull(car("Ben"))).is_some() {
                let anna = peers.iter().find(|p| p.name.as_deref() == Some("Anna"));
                there = Some(anna.unwrap().shadow.done());
            }
        }
        anna.update();
        ben.update();
        if here.is_none() && car(&mut anna).knocks > 0.0 {
            here = connection(&anna).last_step();
        }
        if here.is_some() && there.is_some() {
            break;
        }
    }
    let (here, there) = (
        here.expect("no knock here"),
        there.expect("none on the server"),
    );
    let apart = here as i64 - there as i64;
    println!("Anna's car met Ben's in step {here} in her game, {there} on the server");
    assert!(apart.abs() <= 4, "{apart} steps apart");
}

#[test]
fn the_server_is_in_charge_of_a_players_car() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.4);
    run(&mut [&mut server, &mut anna], 300);
    let (corrected, compared) = (anna.world())
        .resource::<crate::net::predict::Prediction>()
        .corrections();
    assert!(compared > 10, "{compared} of the server's states compared");
    assert_eq!(corrected, 0, "driven alike, the server agrees");
    // Something only the server knew of shoves her car sideways.
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let shoved = peer.shadow.car_mut().expect("the server's car");
    shoved.body.velocity += shoved.body.rotation * Vec3::new(3.0, 0.0, 0.0);
    let corrections = |anna: &App| {
        (anna.world())
            .resource::<crate::net::predict::Prediction>()
            .corrections()
    };
    run(&mut [&mut server, &mut anna], 30);
    let (corrected, compared) = corrections(&anna);
    assert!(corrected > 0, "her game should take up the server's word");
    // From then on they agree again.
    run(&mut [&mut server, &mut anna], 60);
    let (again, more) = corrections(&anna);
    assert_eq!(again, corrected, "corrected again and again");
    assert!(
        more > compared + 3,
        "the server's states should keep coming"
    );
}

#[test]
fn a_players_game_cant_move_their_car_but_the_server_can() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 120);
    let start = on_server(&mut server, "Anna").expect("Anna's car on the server");
    // Her game puts her car 50 m on: refused, and her game takes up the server's word.
    car(&mut anna).body.position.x += 50.0;
    run(&mut [&mut server, &mut anna], 60);
    let there = on_server(&mut server, "Anna").unwrap();
    assert!(there.distance(start) < 1.0, "moved to {there}");
    let ours = car(&mut anna).body.position;
    assert!(ours.distance(start) < 1.0, "her game kept it at {ours}");
    // The server moves it 30 m to the side: her game takes that up.
    let terrain = Terrain::flat();
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let spot = crate::net::shadow::Spot {
        at: Vec2::new(30.0, 0.0),
        yaw: 0.0,
        parked: true,
        hold: 0.0,
        start: false,
    };
    peer.shadow.put(&terrain, spot);
    run(&mut [&mut server, &mut anna], 30);
    let ours = car(&mut anna).body.position.xz();
    assert!(
        ours.distance(Vec2::new(30.0, 0.0)) < 0.5,
        "her car is at {ours}"
    );
    // And stays there, as the server has it.
    run(&mut [&mut server, &mut anna], 60);
    let there = on_server(&mut server, "Anna").unwrap().xz();
    assert!(
        there.distance(Vec2::new(30.0, 0.0)) < 0.5,
        "on the server at {there}"
    );
    let (corrected, compared) = (anna.world())
        .resource::<crate::net::predict::Prediction>()
        .corrections();
    assert!(compared > 3);
    // Put back, held for 2 s: floored, she stays put until then, as predicted.
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let spot = crate::net::shadow::Spot {
        at: Vec2::ZERO,
        yaw: 0.0,
        parked: false,
        hold: 2.0,
        start: false,
    };
    peer.shadow.put(&terrain, spot);
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(1.0);
    run(&mut [&mut server, &mut anna], 30);
    let shift = |anna: &mut App, on: bool| {
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .shift_up = on;
    };
    shift(&mut anna, true);
    run(&mut [&mut server, &mut anna], 1);
    shift(&mut anna, false);
    run(&mut [&mut server, &mut anna], 59);
    let ours = car(&mut anna).body.position.xz();
    assert!(ours.length() < 0.3, "held, yet at {ours}");
    assert!(car(&mut anna).hold > 0.0);
    run(&mut [&mut server, &mut anna], 90);
    let ours = car(&mut anna).body.position.xz();
    assert!(ours.length() > 1.0, "still at {ours}");
    let (again, _) = (anna.world())
        .resource::<crate::net::predict::Prediction>()
        .corrections();
    assert_eq!(again, corrected, "the hold predicted");
}

#[test]
fn the_server_puts_a_car_whose_simulation_blew_up_back() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.4);
    run(&mut [&mut server, &mut anna], 240);
    let was = on_server(&mut server, "Anna").expect("Anna's car on the server");
    let moves = (anna.world().resource::<crate::net::predict::Prediction>()).moves();
    // The server's car blows up.
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let theirs = peer.shadow.car_mut().expect("the server's car");
    theirs.body.velocity = Vec3::NAN;
    theirs.body.position.y = f32::NAN;
    run(&mut [&mut server, &mut anna], 2);
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let theirs = peer.shadow.car_mut().expect("the server's car");
    assert!(
        crate::snapshot::sound(theirs, &mut Vec::new()),
        "still blown up"
    );
    let there = theirs.body.position;
    assert!(there.distance(was) < 1.0, "put at {there}, it was at {was}");
    // Her game takes the move up and drives on with the server.
    run(&mut [&mut server, &mut anna], 30);
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    assert_eq!(prediction.moves(), moves + 1, "the move taken up");
    let (ours, theirs) = (
        car(&mut anna).body.position,
        on_server(&mut server, "Anna").unwrap(),
    );
    assert!(ours.distance(theirs) < 1.0, "at {ours}, {theirs} there");
    // Her game's own car blowing up is put right by the server's next state.
    car(&mut anna).body.velocity = Vec3::NAN;
    run(&mut [&mut server, &mut anna], 30);
    let ours = car(&mut anna).body.position;
    let theirs = on_server(&mut server, "Anna").unwrap();
    assert!(ours.distance(theirs) < 1.0, "at {ours}, {theirs} there");
}

/// Anna stands with the parking brake on (at a shop, if `at_shop`); Ben comes from
/// behind, flat out: how far Anna's car was pushed on the server, how far in her game,
/// and how far Ben got past where she stood (m).
fn ben_drives_into_anna(at_shop: bool) -> (f32, f32, f32) {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    if at_shop {
        let shop = crate::shops::Shop {
            kind: crate::shops::ShopKind::Gas,
            name: "Pump".to_string(),
            at: Vec2::ZERO,
            heading: 0.0,
            sells: Vec::new(),
        };
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        server.insert_resource(with.with_shops(vec![shop]));
    }
    let mut anna = driver(&listener, "Anna");
    let mut ben = driver_at(&listener, "Ben", Vec2::new(0.3, 14.0));
    ben.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(1.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let before = on_server(&mut server, "Anna").expect("Anna's car on the server");
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    let after = on_server(&mut server, "Anna").expect("Anna's car on the server");
    let ben_at = on_server(&mut server, "Ben").expect("Ben's car on the server");
    (
        before.z - after.z,
        before.z - car(&mut anna).body.position.z,
        before.z - ben_at.z,
    )
}

/// Anna pumps at the game's pump with 10 L in her car's tank on the server (stopped at
/// a gas station's marker if `at_gas`), for five seconds and what it takes for the
/// answers: how much the pump says it let through, what's in the tank as the pump
/// shows it, in her game's car and on the server. Her game fills nothing itself, and
/// the tank the pump shows goes up with the pump, without a jump when a fill lands.
fn anna_fills_up(at_gas: bool) -> [f32; 3] {
    use crate::gas::Station;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    if at_gas {
        with_shop(&mut server, crate::shops::ShopKind::Gas);
    }
    // Three frames from the server each way.
    let mut anna = driver_over(Slow::new(listener.connect(), 3), "Anna", Vec2::ZERO);
    anna.init_resource::<Station>()
        .add_systems(Update, (crate::gas::fill, crate::gas::tell_server).chain());
    run(&mut [&mut server, &mut anna], 120);
    let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
    let mut peer = peers.single_mut(server.world_mut()).unwrap();
    let theirs = peer.shadow.car_mut().expect("Anna's car on the server");
    theirs.fuel = crate::physics::fuel::Fuel::new(10.0);
    theirs.load_fuel();
    run(&mut [&mut server, &mut anna], 60);
    anna.world_mut().resource_mut::<crate::car::Away>().0 = true;
    run(&mut [&mut server, &mut anna], 30);
    let in_tank = car(&mut anna).fuel.litres();
    assert!((in_tank - 10.0).abs() < 0.05, "{in_tank} L");
    anna.insert_resource(Station::pumping_at(in_tank));
    let mut shown = in_tank;
    for frame in 0..420 {
        if frame == 300 {
            let pumping = anna.world().resource::<Station>().state().0;
            assert_eq!(pumping, at_gas, "pumping after 5 s");
            *anna.world_mut().resource_mut::<Station>() = Station::default();
        }
        run(&mut [&mut server, &mut anna], 1);
        if frame < 300 {
            let (_, _, now) = anna.world().resource::<Station>().state();
            let rose = now - shown;
            let smooth = (-1e-3..0.02).contains(&rose);
            assert!(smooth || !at_gas, "{rose} L in frame {frame}");
            shown = now;
        }
    }
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let on_server = (peers.single(server.world()).ok())
        .and_then(|peer| Some(peer.shadow.car()?.fuel.litres()))
        .unwrap();
    [shown, car(&mut anna).fuel.litres(), on_server]
}

#[test]
fn a_car_is_only_filled_up_at_a_gas_station_by_the_server() {
    let [shown, ours, theirs] = anna_fills_up(false);
    assert!(
        shown < 10.5 && ours < 10.5 && theirs < 10.5,
        "filled to {ours} L, {theirs} L on the server, {shown} L shown"
    );
    let [shown, ours, theirs] = anna_fills_up(true);
    assert!(
        (shown - 15.0).abs() < 0.1 && (ours - 15.0).abs() < 0.1 && (theirs - 15.0).abs() < 0.1,
        "filled to {ours} L, {theirs} L on the server, {shown} L shown"
    );
}

/// E85 comes only from a station that has it, mixes with what's in the tank, and is paid for, by the
/// drop too; petrol is free, and without money nothing goes in.
#[test]
fn e85_is_sold_where_there_is_some_and_paid_for() {
    use crate::gas::GRADES;
    let e85 = GRADES.iter().position(|sold| sold.id.is_some()).unwrap();
    let price = GRADES[e85].price;
    let at_a_station = |sells: &[&str], grade: usize, fills: usize, litres: f32, money: i64| {
        let listener = LoopbackListener::default();
        let mut server = server(&listener);
        let with = server.world_mut().remove_resource::<Server>().unwrap();
        let station = crate::shops::Shop {
            kind: crate::shops::ShopKind::Gas,
            name: "Station".into(),
            at: Vec2::ZERO,
            heading: 0.0,
            sells: sells.iter().map(|id| id.to_string()).collect(),
        };
        server.insert_resource(with.with_shops(vec![station]));
        let mut anna = driver(&listener, "Anna");
        run(&mut [&mut server, &mut anna], 120);
        let mut peers = server.world_mut().query::<&mut crate::net::server::Peer>();
        let mut peer = peers.single_mut(server.world_mut()).unwrap();
        peer.money = money;
        let theirs = peer.shadow.car_mut().expect("Anna's car on the server");
        theirs.fuel = crate::physics::fuel::Fuel::new(10.0);
        for _ in 0..fills {
            let grade = grade as u8;
            let fill = crate::net::protocol::ToServer::Fill { grade, litres };
            anna.world_mut().resource_mut::<Connection>().say(&fill);
        }
        run(&mut [&mut server, &mut anna], 60);
        let fuel = car(&mut anna).fuel;
        let peer = peers.single(server.world()).unwrap();
        (fuel.litres(), fuel.grade().ethanol, money - peer.money)
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.05;
    let (litres, ethanol, paid) = at_a_station(&["fuel.e85"], e85, 20, 0.5, 100_000);
    assert!(
        near(litres, 20.0) && near(ethanol, 0.425),
        "{litres} L, {ethanol}"
    );
    assert_eq!(paid, 10 * price);
    let (litres, _, paid) = at_a_station(&["fuel.e85"], e85, 100, 0.01, 100_000);
    assert!(
        near(litres, 11.0) && (paid - price).abs() <= 1,
        "{litres} L for {paid}"
    );
    let (litres, _, paid) = at_a_station(&["fuel.e85"], e85, 10, 1.0, 3 * price);
    assert!(
        near(litres, 13.0) && paid == 3 * price,
        "{litres} L for {paid}"
    );
    let (litres, _, paid) = at_a_station(&[], e85, 10, 1.0, 100_000);
    assert!(near(litres, 10.0) && paid == 0);
    let (litres, ethanol, paid) = at_a_station(&["fuel.e85"], 0, 10, 1.0, 100_000);
    assert!(near(litres, 20.0) && ethanol == 0.0 && paid == 0);
}

#[test]
fn players_cars_meet_on_the_server() {
    let (pushed, ahead, _) = ben_drives_into_anna(false);
    println!("Ben pushed Anna's car {pushed:.2} m on the server");
    assert!(pushed > 0.5, "{pushed} m");
    // Her game took up the server's word.
    assert!(ahead > 0.5, "her car moved {ahead} m in her game");
}

#[test]
fn a_car_stopped_at_a_shop_is_a_ghost_by_the_servers_word() {
    let (pushed, ahead, past) = ben_drives_into_anna(true);
    assert!(pushed.abs() < 0.1, "pushed {pushed} m on the server");
    assert!(ahead.abs() < 0.1, "pushed {ahead} m in her game");
    assert!(past > 5.0, "Ben only got {past} m past her");
}

#[test]
fn players_near_each_other_see_each_other() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 100.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    assert!(matches!(connection(&anna).status, Status::Joined { .. }));
    assert_eq!(
        connection(&anna).players.values().collect::<Vec<_>>(),
        ["Ben"]
    );
    assert_eq!(
        connection(&ben).players.values().collect::<Vec<_>>(),
        ["Anna"]
    );
    // Ben drives off along x at 10 m/s.
    for _ in 0..60 {
        teleport(&mut ben, move |car| {
            car.body.velocity = Vec3::new(10.0, 0.0, 0.0)
        });
        run(&mut [&mut server, &mut anna, &mut ben], 1);
    }
    let ben_at = car(&mut ben).body.position;
    let seen = remote(&mut anna);
    assert_eq!(seen.len(), 1);
    let (_, at, looks, tag) = &seen[0];
    assert_eq!(looks.as_ref(), Some(&Looks::of(&car(&mut ben).setup)));
    assert_eq!(tag.as_deref(), Some("Ben"), "his car shows his name");
    // Predicted to where he is by now.
    let behind = ben_at.x - at.x;
    println!("Anna sees Ben {behind:.2} m behind where he is");
    assert!((-0.1..0.8).contains(&behind), "{behind}");
    assert_eq!(remote(&mut ben).len(), 1);
}

#[test]
fn the_server_rescues_a_players_car_while_their_game_looks_on() {
    use crate::car::{ServerDriven, Spectating};
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    let mut ben = player(&listener, "Ben", 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let heli = |app: &mut App, id: Option<protocol::CarId>| {
        (app.world_mut().query::<&RemoteCar>())
            .iter(app.world())
            .find(|car| id.is_none_or(|id| car.id == id))
            .and_then(|car| car.latest()?.heli)
    };
    assert_eq!(heli(&mut ben, None), None);
    // Whether the car is scripted (shown as it went, never guessed ahead) as `app`
    // has it.
    let scripted = |app: &mut App, id: Option<protocol::CarId>| {
        (app.world_mut().query::<&RemoteCar>())
            .iter(app.world())
            .find(|car| id.is_none_or(|id| car.id == id))
            .is_some_and(|car| car.latest().is_some_and(|state| state.scripted))
    };
    assert!(!scripted(&mut ben, None));
    let start = car(&mut anna).body.position;
    // Anna presses R: the server has her car from then on.
    let press = |anna: &mut App, on: bool| {
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .reset = on;
    };
    press(&mut anna, true);
    run(&mut [&mut server, &mut anna, &mut ben], 1);
    press(&mut anna, false);
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    let notice = anna
        .world()
        .resource::<Spectating>()
        .notice()
        .map(str::to_string);
    assert!(notice.is_some_and(|n| n.contains("rescued")));
    let driven = |anna: &mut App| {
        (anna
            .world_mut()
            .query_filtered::<(), (With<Car>, With<ServerDriven>)>())
        .iter(anna.world())
        .count()
    };
    assert_eq!(driven(&mut anna), 1, "her game doesn't drive it");
    // She sees her car and the helicopter as the server sends them, as Ben does.
    let ours = connection(&anna).car;
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    let hers = heli(&mut anna, ours).expect("Anna doesn't see her helicopter");
    let his = heli(&mut ben, None).expect("Ben doesn't see it");
    assert!(hers.position.distance(his.position) < 5.0);
    assert!(scripted(&mut anna, ours) && scripted(&mut ben, None));
    // Carried up, her car with it.
    let mut highest = f32::NEG_INFINITY;
    for _ in 0..600 {
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        highest = highest.max(car(&mut anna).body.position.y);
    }
    assert!(highest > start.y + 5.0, "only lifted to {highest}");
    // Set down: hers again, where the server put it, and she drives on from there
    // as the server does.
    run(&mut [&mut server, &mut anna, &mut ben], 600);
    assert_eq!(anna.world().resource::<Spectating>().0, None);
    assert_eq!(driven(&mut anna), 0);
    let there = on_server(&mut server, "Anna").unwrap();
    assert!(car(&mut anna).body.position.distance(there) < 0.5);
    let corrections = |anna: &App| {
        (anna.world())
            .resource::<crate::net::predict::Prediction>()
            .corrections()
    };
    let (before, _) = corrections(&anna);
    run(&mut [&mut server, &mut anna, &mut ben], 120);
    let (after, compared) = corrections(&anna);
    assert!(compared > 5);
    assert_eq!(after, before, "corrected after being given it back");
    assert_eq!(heli(&mut ben, None), None, "flown off");
    assert!(!scripted(&mut ben, None), "driven again");
    // Its engine ran on through it all.
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let theirs = (peers.iter(server.world()))
        .find(|peer| peer.name.as_deref() == Some("Anna"))
        .and_then(|peer| Some(peer.shadow.latest()?.drivetrain.running));
    assert_eq!(theirs, Some(true), "the server's stopped");
    assert!(car(&mut anna).drivetrain.running, "hers stopped");
}

/// A car put into the world afresh (joining) has its engine running, here and on the
/// server; I pressed switches it off and held starts it again. Going into a shop's scene
/// switches it off, and it comes out running, in neutral with the parking brake on, even
/// switched off before; the game predicts it as the server does it.
#[test]
fn a_car_comes_with_its_engine_running_and_it_goes_off_in_a_shop() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = player(&listener, "Anna", 0.0);
    // Where the server starts it, as it starts it.
    anna.insert_resource(Placing::default());
    run(&mut [&mut server, &mut anna], 60);
    let running = |server: &mut App, anna: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let peer = peers.single(server.world()).unwrap();
        let theirs = peer.shadow.latest().expect("the server's car");
        let ours = car(anna);
        assert_eq!(
            theirs.drivetrain.switched_off(),
            ours.drivetrain.switched_off()
        );
        (theirs.drivetrain.running, ours.drivetrain.running)
    };
    assert_eq!(running(&mut server, &mut anna), (true, true), "joined");
    let idle = car(&mut anna).setup.engine.idle_rpm();
    let rpm = car(&mut anna).drivetrain.rpm;
    assert!((rpm - idle).abs() < 200.0, "{rpm} rpm at idle");
    let ignition = |anna: &mut App, held: bool| {
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .ignition_held = held;
    };
    let switch_off = |anna: &mut App| {
        (anna.world_mut().resource_mut::<crate::car::Presses>())
            .counters
            .press(crate::car::Button::Ignition);
    };
    switch_off(&mut anna);
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(
        running(&mut server, &mut anna),
        (false, false),
        "switched off"
    );
    assert!(car(&mut anna).drivetrain.switched_off());
    ignition(&mut anna, true);
    run(&mut [&mut server, &mut anna], 120);
    ignition(&mut anna, false);
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(running(&mut server, &mut anna), (true, true), "started");
    // Into a shop's scene and out again, the engine switched off before going in.
    switch_off(&mut anna);
    run(&mut [&mut server, &mut anna], 10);
    assert_eq!(
        running(&mut server, &mut anna),
        (false, false),
        "switched off again"
    );
    anna.insert_resource(crate::car::Away(true));
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(
        running(&mut server, &mut anna),
        (false, false),
        "in the shop"
    );
    anna.insert_resource(crate::car::Away(false));
    run(&mut [&mut server, &mut anna], 30);
    assert_eq!(running(&mut server, &mut anna), (true, true), "out of it");
    let ours = car(&mut anna);
    assert!(!ours.drivetrain.switched_off() && ours.parking_brake);
    assert_eq!(ours.drivetrain.selected_gear(), 0);
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    let (corrected, compared) = prediction.corrections();
    assert!(compared > 5, "{compared} compared");
    assert_eq!(corrected, 0, "the server's car went its own way");
}

/// While the rescue carries our car, it's drawn in one place a frame: the server's
/// copy (the remote car of our number) shown, ours hidden and following it, the
/// camera placed on where the car's drawn that frame (`car::Placed`), and the car on
/// its way, never back and forth. (The camera ran before or after `spectate` as the
/// executor had it, a frame's travel behind on some frames and not on others: the car
/// seemed to be in two places.) On the game's own (multi-threaded) executor, carried
/// from 60 m off a road on Gerach, at frame rates that are, and aren't, a share of the
/// steps' (120 Hz).
#[test]
fn a_carried_car_is_drawn_in_one_place_with_the_camera_on_it() {
    for rate in [60.0, 144.0, 45.0] {
        carried_at(rate);
    }
}

/// The above, the game drawing `rate` frames a second (the server 60).
fn carried_at(rate: f64) {
    use crate::camera::ChaseCamera;
    use crate::car::Spectating;
    /// Where our car was when the camera followed it, each frame.
    #[derive(Resource, Default)]
    struct Followed(Option<Vec3>);
    fn note(cars: Query<(&Car, &Transform)>, mut followed: ResMut<Followed>) {
        followed.0 = cars.single().ok().map(|(_, at)| at.translation);
    }
    let terrain = Terrain::baked();
    let (spawn, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
    let at = spawn + 60.0 * Vec2::new(maths::cos(yaw), -maths::sin(yaw));
    let listener = LoopbackListener::default();
    let mut server = app_on(terrain.clone());
    let mut host = Server::new(listener.clone()).with_spawn(Spawn { at, heading: None });
    host.trust_placements = true;
    server.add_plugins(ServerPlugin).insert_resource(host);
    let mut anna = player_over(listener.connect(), "Anna", at, terrain);
    anna.add_plugins(crate::camera::CameraPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / rate,
        )))
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
        .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>()
        .init_resource::<Followed>()
        .add_systems(Update, note.after(crate::camera::follow));
    anna.world_mut().spawn((
        ChaseCamera::default(),
        Transform::default(),
        Projection::default(),
    ));
    // A frame of hers, and the server's frames up to then.
    let (mut hers, mut its) = (0.0, 0.0);
    let mut frame = |server: &mut App, anna: &mut App| {
        hers += 1.0 / rate;
        while its < hers {
            its += FRAME;
            run(&mut [&mut *server], 1);
        }
        anna.update();
    };
    for _ in 0..rate as usize {
        frame(&mut server, &mut anna);
    }
    let press = |anna: &mut App, on: bool| {
        anna.world_mut()
            .resource_mut::<crate::input::WheelInput>()
            .reset = on;
    };
    press(&mut anna, true);
    frame(&mut server, &mut anna);
    press(&mut anna, false);
    let ours = connection(&anna).car.expect("a car");
    // Each frame while carried: where the car's drawn, where the camera followed it,
    // whether ours is hidden.
    let mut rows: Vec<(Vec3, Vec3, bool)> = Vec::new();
    for _ in 0..40 * rate as usize {
        frame(&mut server, &mut anna);
        if anna.world().resource::<Spectating>().0.is_none() {
            if rows.is_empty() {
                continue;
            }
            break;
        }
        let world = anna.world_mut();
        let shown = (world.query::<(&RemoteCar, &Transform, Option<&Visibility>)>())
            .iter(world)
            .filter(|(car, ..)| car.id == ours)
            .filter(|(.., shown)| *shown != Some(&Visibility::Hidden))
            .map(|(_, at, _)| at.translation)
            .collect::<Vec<_>>();
        let hidden = (world.query::<(&Car, Option<&Visibility>)>())
            .iter(world)
            .all(|(_, shown)| shown == Some(&Visibility::Hidden));
        let followed = world.resource::<Followed>().0.expect("followed nothing");
        if let [drawn] = shown[..] {
            rows.push((drawn, followed, hidden));
        }
    }
    assert!(
        rows.len() as f64 > 5.0 * rate,
        "carried {} frames",
        rows.len()
    );
    let fastest = (rows.windows(2))
        .map(|w| w[1].0.distance(w[0].0))
        .fold(0.0, f32::max);
    println!(
        "At {rate} Hz: {} frames carried, at most {fastest:.3} m a frame",
        rows.len()
    );
    let mut moved = 0.0;
    for (i, &(drawn, followed, hidden)) in rows.iter().enumerate() {
        let lag = followed.distance(drawn);
        if i > 0 {
            moved = drawn.distance(rows[i - 1].0);
        }
        if lag > 0.01 {
            println!("{i:4} moved {moved:.3} m, the camera followed {lag:.3} m off");
        }
        assert!(hidden, "frame {i}: our own car shown too");
    }
    let off = (rows.iter()).filter(|(drawn, followed, _)| followed.distance(*drawn) > 0.01);
    assert_eq!(off.count(), 0, "frames the camera followed elsewhere");
    // Drawn on its way, never back and forth.
    for (i, w) in rows.windows(3).enumerate() {
        let (a, b) = (w[1].0 - w[0].0, w[2].0 - w[1].0);
        if a.length() > 0.01 && b.length() > 0.01 {
            assert!(a.dot(b) > 0.0, "frame {i}: moved {a}, then {b}");
        }
    }
}

/// Anna's horn held is her car's on the server and in Ben's view of it; let go, it stops.
#[test]
fn a_horn_held_is_heard_by_the_server_and_other_players() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    let mut ben = player(&listener, "Ben", 30.0);
    run(&mut [&mut server, &mut anna, &mut ben], 60);
    let honking = |server: &mut App, ben: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        let on_server = (peers.iter(server.world()))
            .find(|peer| peer.name.as_deref() == Some("Anna"))
            .and_then(|peer| Some(peer.shadow.car()?.controls.horn))
            .expect("Anna's car on the server");
        let seen: Vec<bool> = (ben.world_mut().query::<(&RemoteCar, &Motion)>())
            .iter(ben.world())
            .map(|(_, motion)| motion.lamps.horn)
            .collect();
        assert_eq!(seen.len(), 1, "Ben sees Anna's car");
        (on_server, seen[0])
    };
    assert_eq!(honking(&mut server, &mut ben), (false, false));
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .horn = true;
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert!(car(&mut anna).controls.horn, "her own car");
    assert_eq!(honking(&mut server, &mut ben), (true, true));
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .horn = false;
    run(&mut [&mut server, &mut anna, &mut ben], 30);
    assert_eq!(honking(&mut server, &mut ben), (false, false));
}

/// Anna (100 ms from the server) and Ben drive at 150 km/h, Ben 10 m ahead (`beside`:
/// level alongside her, half a metre between them; in another realm with `apart`): for
/// `frames` frames each holding the speed, steering straight. After it: the air Anna's
/// car meets where the server has the cars now (its wakes come from states a little
/// before, `net::drafting`, much the same holding the speed) and in her game's last step
/// (`sim::AirMet`), the distance between their
/// middles (m), how many of the server's states corrected her car of how many compared
/// and the farthest correction (m), and her speed on the server and in her game (m/s).
fn draft(
    apart: bool,
    beside: bool,
    frames: usize,
) -> ([crate::sim::Air; 2], f32, (usize, usize), f32, [f32; 2]) {
    use crate::sim::slipstream::air;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let slow = Slow::new(listener.connect(), 6);
    let mut anna = driver_over(slow, "Anna", Vec2::ZERO);
    let length = 2.0 * CarSetup::default().hull.half.z;
    let width = 2.0 * CarSetup::default().hull.half.x;
    let spot = match beside {
        true => Vec2::new(width + 0.5, 0.0),
        false => Vec2::new(0.0, -(length + 10.0)),
    };
    let mut ben = driver_at(&listener, "Ben", spot);
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    if apart {
        super::world::move_to_realm(&mut server, "Ben", crate::traffic::Realm(7));
    }
    let speed = 150.0 / 3.6;
    for app in [&mut anna, &mut ben] {
        teleport(app, move |car| {
            let engine = car.setup.engine.clone();
            car.drivetrain.shift_to(&engine, engine.gears.len() as i8);
            car.rolling(speed);
        });
    }
    let hold = |app: &mut App| {
        let car = car(app);
        let throttle = (0.4 + 0.5 * (speed - car.forward_speed())).clamp(0.0, 1.0);
        let steer = crate::sim::steer_straight(&car, 0.0);
        let mut wheel = app.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(throttle);
        wheel.steer = Some(steer);
    };
    for _ in 0..frames {
        hold(&mut anna);
        hold(&mut ben);
        run(&mut [&mut server, &mut anna, &mut ben], 1);
    }
    let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
    let peers: Vec<_> = peers.iter(server.world()).collect();
    let there = |name: &str| {
        (peers.iter())
            .find(|peer| peer.name.as_deref() == Some(name))
            .and_then(|peer| peer.shadow.car())
            .unwrap()
    };
    let (a, b) = (there("Anna"), there("Ben"));
    let on_server = air((&a.body, &a.setup.hull), [(&b.body, &b.setup.hull)]);
    let apart = a.body.position.distance(b.body.position);
    let speed_there = a.forward_speed();
    // The air her car met in the game's last step (from where it and the wakes were as
    // the step started: her car after it is a step further on than the wakes).
    let here = anna.world().resource::<crate::sim::AirMet>().0;
    let ours = car(&mut anna).clone();
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    (
        [on_server, here],
        apart,
        prediction.corrections(),
        prediction.farthest(),
        [speed_there, ours.forward_speed()],
    )
}

#[test]
fn a_car_in_a_wake_is_towed_on_the_server_and_in_its_game_alike() {
    let (air, apart, (corrected, compared), farthest, speeds) = draft(false, false, 300);
    let gap = apart - 2.0 * CarSetup::default().hull.half.z;
    let drag = air.map(|air| air.drag);
    println!(
        "{gap:.1} m behind: drag {drag:?}, {corrected} of {compared} states corrected, \
         the farthest {farthest} m; at {speeds:?} m/s"
    );
    assert!((5.0..15.0).contains(&gap), "{gap} m behind");
    assert!(drag[0] < 0.92 && drag[1] < 0.92, "{drag:?}");
    assert!((drag[0] - drag[1]).abs() < 0.01, "{drag:?}");
    assert!(compared >= 20, "{compared} compared");
    // (The wakes come from what both sides have to the bit: see `net::drafting`.)
    assert_eq!(corrected, 0, "corrected by up to {farthest} m");
    assert!((speeds[0] - speeds[1]).abs() < 1.0, "{speeds:?}");
}

#[test]
fn a_car_alongside_pulls_on_the_server_and_in_its_game_alike() {
    let (air, apart, (corrected, compared), farthest, _) = draft(false, true, 300);
    let pull = air.map(|air| air.pull.length());
    println!(
        "{apart:.2} m apart: pulled {pull:?}, {corrected} of {compared} states corrected, \
         the farthest {farthest} m"
    );
    let width = 2.0 * CarSetup::default().hull.half.x;
    assert!(apart < width + 1.0, "{apart} m apart");
    assert!(pull[0] > 0.005 && pull[1] > 0.005, "{pull:?}");
    assert!((pull[0] - pull[1]).abs() < 0.2 * pull[0], "{pull:?}");
    assert!(compared >= 20, "{compared} compared");
    // (The wakes come from what both sides have to the bit: see `net::drafting`.)
    assert_eq!(corrected, 0, "corrected by up to {farthest} m");
}

#[test]
fn no_wake_comes_from_another_realm() {
    let (air, _, (corrected, compared), _, _) = draft(true, false, 300);
    assert_eq!(air[1].drag, 1.0, "a wake in Anna's game");
    assert!(compared >= 20, "{compared} compared");
    assert_eq!(corrected, 0, "the server towed Anna's car");
}

/// Anna drives into a car parked in front of a house: it stops her car where it stands,
/// in her game as on the server (both have it among the map's obstacles), and nothing
/// of hers is corrected.
#[test]
fn a_parked_car_stops_a_car_here_and_on_the_server() {
    use crate::traffic::parked::{self, ParkedPlugin};
    let terrain = Terrain::baked();
    let spots = parked::spots(&terrain, &terrain.obstacles);
    let cars = parked::cars(&terrain, &spots, &crate::catalogue::builtin());
    // One with clear ground behind it, near the spawn.
    let clear = |p: Vec2, reach: f32| {
        (terrain.obstacles.near(p, reach + 3.0))
            .all(|o| o.center.distance(p) > reach + o.half.length())
    };
    let (solid, forward, start) = (cars.iter())
        .map(|car| {
            let forward = Vec2::from_angle(car.solid.angle);
            let start = car.solid.center - forward * (car.solid.half.x + 9.0);
            (car.solid, forward, start)
        })
        .filter(|(solid, forward, start)| {
            // Clear and about level all the way (not down a garden's bank).
            let level = |p: Vec2| {
                (terrain.land(p.x, p.y).0 - terrain.land(solid.center.x, solid.center.y).0).abs()
                    < 0.5
            };
            (1..=8).all(|i| {
                let p = *start + *forward * i as f32;
                clear(p, 1.5) && level(p)
            }) && clear(*start, 3.0)
                && level(*start)
                && level(*start - *forward * 2.5)
        })
        .min_by(|a, b| {
            let d = |p: Vec2| p.distance(Spawn::DEFAULT.at);
            d(a.2).total_cmp(&d(b.2))
        })
        .expect("a parked car to drive into");
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    let mut there = Server::new(listener.clone());
    there.trust_placements = true;
    server
        .add_plugins((
            crate::obstacles::ObstaclesPlugin,
            ParkedPlugin,
            ServerPlugin,
        ))
        .insert_resource(there);
    let yaw = maths::atan2(-forward.x, -forward.y);
    let mut anna = player_facing(listener.connect(), "Anna", (start, yaw), Terrain::baked());
    anna.add_plugins((crate::obstacles::ObstaclesPlugin, ParkedPlugin));
    teleport(&mut anna, |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1);
    });
    run(&mut [&mut server, &mut anna], 240);
    let parked_here = |app: &App| app.world().resource::<Terrain>().obstacles.parked().len();
    assert_eq!(
        parked_here(&anna),
        cars.len(),
        "the parked cars in her game"
    );
    assert_eq!(
        parked_here(&server),
        cars.len(),
        "the parked cars on the server"
    );
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.6);
    // How far her car's nose gets towards the parked car's middle (m, along its way).
    let mut nearest = f32::MIN;
    for _ in 0..360 {
        run(&mut [&mut server, &mut anna], 1);
        let car = car(&mut anna);
        let along = (car.body.position.xz() - solid.center).dot(forward);
        nearest = nearest.max(along + car.setup.hull.half.z);
    }
    println!(
        "Anna's nose got {:.2} m from the parked car's tail",
        -solid.half.x - nearest
    );
    assert!(
        nearest > -solid.half.x - 0.5,
        "she didn't get there: {nearest}"
    );
    assert!(
        nearest < -solid.half.x + 0.3,
        "she drove through it: {nearest}"
    );
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    let (corrected, compared) = prediction.corrections();
    assert!(compared >= 5, "{compared} compared");
    assert_eq!(corrected, 0, "the server's copy went its own way");
}

#[test]
fn a_car_driven_into_the_train_stops_here_and_on_the_server() {
    use crate::net::daytime::GameClock;
    use crate::rail::{RailPlugin, Railway, WIDTH};
    let terrain = Terrain::baked();
    let railway = Railway::new(&terrain);
    let timetable = &railway.timetables[0];
    // The clock set so the train has just stopped at Rentweinsdorf on its way out (it
    // stands there long after the test).
    let rate = GameClock::default().rate;
    let stop = timetable.stops()[1];
    let arrived = (0..7200)
        .find(|&u| {
            let pose = timetable.pose(f64::from(u) * rate, rate);
            pose.speed == 0.0 && (pose.along - stop).abs() < 0.01
        })
        .expect("a stop at Rentweinsdorf");
    let clock = GameClock::new(120.0, (f64::from(arrived) + 1.0) * rate / 3600.0);
    let train = railway.trains(&terrain, &clock, 0.0)[0].body.clone();
    let way = (train.rotation * Vec3::NEG_Z).xz().normalize();
    // Her car 11 m beside its middle, on clear ground about as high, facing it.
    let obstacles = crate::obstacles::build(&terrain);
    let (start, towards) = [1.0, -1.0]
        .into_iter()
        .map(|side: f32| {
            (
                train.position.xz() + way.perp() * side * 11.0,
                -way.perp() * side,
            )
        })
        .find(|(start, towards)| {
            (0..=8).all(|i| {
                let p = *start + *towards * i as f32;
                obstacles.near(p, 4.0).next().is_none()
            }) && (terrain.land(start.x, start.y).0 - train.position.y).abs() < 1.0
        })
        .expect("clear ground beside the train");
    let listener = LoopbackListener::default();
    let mut server = app_on(Terrain::baked());
    server
        .add_plugins((crate::obstacles::ObstaclesPlugin, RailPlugin, ServerPlugin))
        .insert_resource(Server::new(listener.clone()).with_clock(clock));
    let yaw = maths::atan2(-towards.x, -towards.y);
    let mut anna = player_facing(listener.connect(), "Anna", (start, yaw), Terrain::baked());
    anna.add_plugins((crate::obstacles::ObstaclesPlugin, RailPlugin));
    teleport(&mut anna, |car| {
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_to(&engine, 1);
    });
    run(&mut [&mut server, &mut anna], 240);
    anna.world_mut()
        .resource_mut::<crate::input::WheelInput>()
        .throttle = Some(0.6);
    // How near her car's middle gets to the train's (m, across).
    let mut nearest = f32::MAX;
    for _ in 0..360 {
        run(&mut [&mut server, &mut anna], 1);
        let car = car(&mut anna);
        let across = (car.body.position.xz() - train.position.xz())
            .dot(way.perp())
            .abs();
        nearest = nearest.min(across);
    }
    println!("Anna's middle got {nearest:.2} m from the train's");
    assert!(
        nearest < WIDTH / 2.0 + 2.6,
        "she didn't get there: {nearest}"
    );
    assert!(nearest > WIDTH / 2.0 + 0.5, "she drove into it: {nearest}");
    let prediction = anna.world().resource::<crate::net::predict::Prediction>();
    let (corrected, compared) = prediction.corrections();
    assert!(compared >= 5, "{compared} compared");
    assert_eq!(corrected, 0, "the server's copy went its own way");
}

/// An automatic's lever and M's gears from the shift buttons, here and on the server
/// alike (each press once, never lost or doubled in the prediction's replays): in a
/// dual-clutch Shrike, up twice from N to S, floored to fourth, up into M (still fourth),
/// up to fifth, down to fourth.
#[test]
fn m_shifts_gears_on_the_server_as_in_the_game() {
    use crate::physics::drivetrain::Selector;
    use crate::spec::CarSpec;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    run(&mut [&mut server, &mut anna], 60);
    let shrike = CarSetup::of_trim(&crate::catalogue::builtin(), "shrike.3-6").unwrap();
    let spec = Box::new(CarSpec::of(&shrike));
    (anna.world_mut().resource_mut::<Connection>()).say(&protocol::ToServer::PutSpec { spec });
    run(&mut [&mut server, &mut anna], 60);
    assert!(car(&mut anna).setup.engine.automatic.is_some());
    let set = |anna: &mut App, throttle: f32, up: bool, down: bool| {
        let mut wheel = anna.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(throttle);
        wheel.steer = Some(0.0);
        wheel.shift_up = up;
        wheel.shift_down = down;
    };
    let label = |app: &mut App| {
        let car = car(app);
        car.drivetrain.gear_label(&car.setup.engine)
    };
    let theirs = |server: &mut App| {
        let mut peers = server.world_mut().query::<&crate::net::server::Peer>();
        (peers.iter(server.world()))
            .find(|peer| peer.name.as_deref() == Some("Anna"))
            .and_then(|peer| {
                let car = peer.shadow.car()?;
                Some(car.drivetrain.gear_label(&car.setup.engine))
            })
    };
    // A press: one frame down, then a few up.
    let press = |all: &mut [&mut App; 2], throttle: f32, up: bool| {
        set(all[1], throttle, up, !up);
        run(all, 1);
        set(all[1], throttle, false, false);
        run(all, 30);
    };
    let mut all = [&mut server, &mut anna];
    press(&mut all, 0.0, true);
    press(&mut all, 0.0, true);
    assert_eq!(car(all[1]).drivetrain.selector(), Selector::Sport);
    set(all[1], 1.0, false, false);
    for _ in 0..1200 {
        run(&mut all, 1);
        if car(all[1]).drivetrain.selected_gear() == 4 {
            break;
        }
    }
    assert_eq!(label(all[1]), "S4");
    press(&mut all, 1.0, true);
    assert_eq!(label(all[1]), "M4");
    press(&mut all, 1.0, true);
    assert_eq!(label(all[1]), "M5");
    press(&mut all, 1.0, false);
    assert_eq!(label(all[1]), "M4");
    set(all[1], 0.3, false, false);
    run(&mut all, 60);
    assert_eq!(label(all[1]), "M4");
    assert_eq!(theirs(all[0]).as_deref(), Some("M4"));
    let prediction = all[1].world().resource::<crate::net::predict::Prediction>();
    let (corrected, compared) = prediction.corrections();
    println!("{corrected} of {compared} of the server's states corrected Anna's car");
    assert!(compared >= 10, "{compared} compared");
    assert_eq!(corrected, 0, "the server's copy went its own way");
}

/// Our car and another player's driving side by side at the same speed are drawn the
/// same way apart frame after frame, however far past a step each frame is (no shake
/// between them: both are carried on to the frame's time, `car::Ahead`), and both move on
/// with every frame, as far as its time says (none shows a step twice).
#[test]
fn a_car_alongside_is_drawn_beside_ours_at_every_frames_time() {
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    let mut anna = driver(&listener, "Anna");
    let width = 2.0 * CarSetup::default().hull.half.x;
    let mut ben = driver_at(&listener, "Ben", Vec2::new(width + 2.0, 0.0));
    run(&mut [&mut server, &mut anna, &mut ben], 240);
    let speed = 100.0 / 3.6;
    for app in [&mut anna, &mut ben] {
        teleport(app, move |car| {
            let engine = car.setup.engine.clone();
            car.drivetrain.shift_to(&engine, 4);
            car.rolling(speed);
        });
    }
    let hold = |app: &mut App| {
        let car = car(app);
        let throttle = (0.4 + 0.5 * (speed - car.forward_speed())).clamp(0.0, 1.0);
        let steer = crate::sim::steer_straight(&car, 0.0);
        let mut wheel = app.world_mut().resource_mut::<crate::input::WheelInput>();
        wheel.throttle = Some(throttle);
        wheel.steer = Some(steer);
    };
    // Frames of a screen at 144, 165, 240 Hz and a slow one or two, all over a step's
    // overstep.
    let frames = [
        1.0 / 144.0,
        1.0 / 165.0,
        1.0 / 240.0,
        1.0 / 240.0,
        1.0 / 90.0,
    ];
    // Where Anna's game draws her car and Ben's.
    let drawn = |app: &mut App| {
        let mut ours = app.world_mut().query_filtered::<&Transform, With<Car>>();
        let ours = ours.single(app.world()).unwrap().translation;
        let mut remote = app.world_mut().query::<(&Transform, &RemoteCar)>();
        let mut others = remote.iter(app.world()).map(|(at, _)| at.translation);
        let ben = others.next().unwrap();
        assert!(others.next().is_none());
        (ours, ben)
    };
    let mut seen = Vec::new();
    for frame in 0..600 {
        let dt = if frame < 300 {
            FRAME
        } else {
            frames[frame % frames.len()]
        };
        for app in [&mut server, &mut anna, &mut ben] {
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                dt,
            )));
        }
        hold(&mut anna);
        hold(&mut ben);
        run(&mut [&mut server, &mut anna, &mut ben], 1);
        if frame >= 300 {
            seen.push((dt as f32, drawn(&mut anna)));
        }
    }
    let forward = car(&mut anna).body.rotation * Vec3::NEG_Z;
    let corrections = anna
        .world()
        .resource::<crate::net::predict::Prediction>()
        .corrections();
    let (mut shake, mut worst_pace) = (0.0_f32, 1.0_f32);
    for pair in seen.windows(2) {
        let [(_, (anna_was, ben_was)), (dt, (anna_at, ben_at))] = pair else {
            unreachable!()
        };
        let apart = |anna: Vec3, ben: Vec3| (ben - anna).dot(forward);
        shake = shake.max((apart(*anna_at, *ben_at) - apart(*anna_was, *ben_was)).abs());
        let pace = (*anna_at - *anna_was).dot(forward) / (speed * dt);
        if (pace - 1.0).abs() > (worst_pace - 1.0).abs() {
            worst_pace = pace;
        }
    }
    println!(
        "shaking {:.1} mm a frame at most, our car moving on at {worst_pace:.3} of its \
         speed's pace at the farthest; {corrections:?} states corrected",
        shake * 1000.0
    );
    // A step at speed is 23 cm: one car carried on and not the other shook by up to that.
    assert!(shake < 0.02, "shaking {shake} m");
    assert!(
        (worst_pace - 1.0).abs() < 0.1,
        "moving on at {worst_pace} of its pace"
    );
}
