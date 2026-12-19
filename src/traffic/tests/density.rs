//! How busy the roads are: the cars around a player follow the roads around them and the
//! time of day (`density.rs`).

use super::*;
use crate::net::daytime::{Daytime, GameClock};

/// The day's level: quiet at night, busier at the rush hours than at midday, the main
/// roads' rush more than the village streets', and no jump at midnight.
#[test]
fn the_night_is_quiet_and_the_rush_hours_busy() {
    let at = |hour: f64| level(hour, Busy::Primary);
    for hour in [0.0, 6.0, 7.5, 9.0, 12.0, 17.0, 20.0, 23.0] {
        println!(
            "{hour:4.1} h: primary {:.2}, residential {:.2}",
            at(hour),
            level(hour, Busy::Residential)
        );
    }
    assert!(at(3.0) < 0.25 && at(23.5) < 0.3, "the night quiet");
    assert!(at(7.5) > 1.3 * at(12.0), "the morning's rush");
    assert!(at(17.0) > 1.3 * at(12.0), "the evening's rush");
    assert!(at(12.0) > 4.0 * at(3.0));
    let rush = |busy: Busy| level(7.5, busy) - level(12.0, busy);
    assert!(rush(Busy::Primary) > rush(Busy::Residential));
    assert!((at(23.999) - at(0.0)).abs() < 0.01, "on round midnight");
    for i in 0..24 * 60 {
        let hour = f64::from(i) / 60.0;
        assert!(Busy::ALL.iter().all(|&b| level(hour, b) >= 0.0));
        assert_eq!(level(hour, Busy::Quiet) * Busy::Quiet.per_km(), 0.0);
    }
}

/// Where in Gerach a player has a village's many streets around (the most residential
/// streets, no motorway), and where a lone country road (one through road of one kind,
/// nothing else, far from the village).
fn village_and_lone_road(spawner: &Spawner) -> (Vec2, Vec2) {
    let mut cells = std::collections::HashSet::new();
    let places: Vec<(Vec2, Vec<f32>)> = (spawner.spots.iter())
        .filter(|spot| cells.insert(((spot.2.x / 300.0) as i32, (spot.2.y / 300.0) as i32)))
        .map(|spot| {
            let km = Busy::ALL.iter().map(|&b| spawner.near_km(spot.2, b));
            (spot.2, km.collect())
        })
        .collect();
    let village = (places.iter())
        .filter(|(_, km)| km[Busy::Motorway as usize] == 0.0)
        .max_by(|a, b| a.1[Busy::Residential as usize].total_cmp(&b.1[Busy::Residential as usize]))
        .unwrap()
        .0;
    let lone = (places.iter())
        .filter(|(p, km)| {
            let kinds = km.iter().filter(|&&km| km > 0.0).count();
            let main = (km[Busy::Primary as usize]).max(km[Busy::Secondary as usize]);
            kinds == 1 && main > 2.0 && p.distance(village) > 3.0 * DESPAWN
        })
        .max_by(|a, b| a.1.iter().sum::<f32>().total_cmp(&b.1.iter().sum::<f32>()))
        .unwrap()
        .0;
    (village, lone)
}

/// At midday, a player in a village and one on a lone country road have as many cars
/// around as their roads want, a few on each of the village's streets and the lone
/// road's share on it; at night the lone road wants far fewer than at the evening's rush.
#[test]
fn the_roads_around_a_player_decide_how_busy() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let (village, lone) = village_and_lone_road(&spawner);
    let noon = levels(Some(&Daytime {
        clock: GameClock::default(),
        seconds: 12.0 * 3600.0,
        ..Default::default()
    }));
    let at = |hour: f64| {
        let daytime = Daytime {
            clock: GameClock::default(),
            seconds: hour * 3600.0,
            ..Default::default()
        };
        wanted_around(&spawner, lone, &levels(Some(&daytime)), DEFAULT_CARS).1
    };
    println!(
        "the lone road wants {} cars at 3:00, {} at 17:00",
        at(3.0),
        at(17.0)
    );
    assert!(3 * at(3.0) < at(17.0));

    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 60.0),
        ))
        .insert_resource(terrain)
        .insert_resource(Daytime {
            clock: GameClock::default(),
            seconds: 12.0 * 3600.0,
            ..Default::default()
        })
        .add_plugins(TrafficPlugin);
    for p in [village, lone] {
        app.world_mut()
            .spawn((Transform::from_xyz(p.x, 0.0, p.y), Anchor));
    }
    // A minute's driving.
    for _ in 0..60 * 60 {
        app.update();
    }
    let cars: Vec<(Vec2, Option<Busy>)> = (app.world_mut())
        .query::<&TrafficCar>()
        .iter(app.world())
        .map(|car| {
            let busy = (car.driver.as_ref())
                .and_then(|driver| driver.route.front())
                .map(|leg| Busy::of(&network.edges[leg.edge as usize]));
            (car.body.position.xz(), busy)
        })
        .collect();
    let per_km = |c: Vec2, busy: Busy| {
        let n = (cars.iter())
            .filter(|&&(p, b)| p.distance(c) <= DESPAWN && b == Some(busy))
            .count();
        n as f32 / spawner.near_km(c, busy).max(1e-3)
    };
    let mut around = Vec::new();
    for (name, c) in [("village", village), ("lone road", lone)] {
        let (kinds, wanted) = wanted_around(&spawner, c, &noon, DEFAULT_CARS);
        let have = cars
            .iter()
            .filter(|(p, _)| p.distance(c) <= DESPAWN)
            .count();
        println!("{name} at {c}: {have} cars, {wanted} wanted ({kinds:.1?})");
        for busy in Busy::ALL {
            let km = spawner.near_km(c, busy);
            if km > 0.0 {
                let wants = busy.per_km() * level(12.0, busy);
                println!(
                    "  {busy:?}: {km:.1} km, {:.2} cars per km (wanted {wants:.2} per lane)",
                    per_km(c, busy)
                );
            }
        }
        assert!(
            have + 2 >= wanted && have <= wanted + wanted / SLACK,
            "{name}"
        );
        around.push(have);
    }
    // The lone road's cars are on it, more of them per km than on the village's streets.
    let main = |c: Vec2| per_km(c, Busy::Primary).max(per_km(c, Busy::Secondary));
    assert!(per_km(village, Busy::Residential) * 3.0 < main(lone));
}
