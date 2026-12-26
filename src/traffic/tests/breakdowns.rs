//! Cars broken down on the motorway's hard shoulder (`breakdown.rs`).

use std::collections::HashMap;

use super::carriageways::in_lane;
use super::*;

/// A spot on a carriageway where a car may break down (`breakdown::may`, `place`) with
/// `behind` m of the same leg's lane before it: the leg, how far along, and where the car
/// stands.
fn a_breakdown_spot(network: &Network, terrain: &Terrain, behind: f32) -> (Leg, f32, (Vec2, Vec2)) {
    (0..network.edges.len() as u32)
        .filter(|&e| network.edges[e as usize].carriageway)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
        .filter(|&leg| network.legal(leg))
        .find_map(|leg| {
            let length = network.lane(leg).length();
            let mut s = behind;
            while s < length {
                if breakdown::may(network, leg, s)
                    && let Some(place) = breakdown::place((network, terrain), leg, s)
                {
                    return Some((leg, s, place));
                }
                s += SPAWN_STEP;
            }
            None
        })
        .expect("a spot for a breakdown")
}

/// Drivers coming up in the right-hand lane to a car broken down on the hard shoulder,
/// one with a car beside it in the left lane, and a lorry (which never moves left): nobody
/// touches it, the cars move left for it where they may or pass it slowly, and so does
/// the lorry; it stands with its hazards on and its
/// engine off, as the server sends its motion.
#[test]
fn traffic_keeps_clear_of_a_car_broken_down_on_the_shoulder() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, at, place) = a_breakdown_spot(&network, &terrain, 320.0);
    let broken = TrafficCar::broken_down((&catalogue, &terrain), (0, 0), place);
    let looks = FactoryLooks::default().get(&catalogue, 0, 0);
    let motion = broken.motion(&looks);
    assert_eq!(motion.lamps.indicators, Lamps::HAZARDS);
    assert!(!motion.engine.running && !motion.lamps.braking);
    let stands = broken.body.position;
    // Who's passed it, how: in the left lane or how fast in the right one (m/s).
    let fast = Temperament::keen(1.0);
    let speed = fast.speed * network::MOTORWAY;
    let mut cars = vec![broken];
    for (k, &(back, lane)) in [(300.0, 0), (300.0, 1), (200.0, 0), (120.0, 0)]
        .iter()
        .enumerate()
    {
        let temper = if lane == 1 {
            Temperament::keen(0.97)
        } else {
            fast
        };
        let car = in_lane(world, (leg, at - back, lane), temper, speed, 21 + k as u64);
        cars.push(car);
    }
    let lorry = cars.len();
    cars.push(TrafficCar::lorry(
        (&network, &terrain),
        leg,
        at - 60.0,
        &mut Rng(5),
    ));
    let mut passed: HashMap<usize, (i8, f32)> = HashMap::new();
    let dt = 1.0 / 60.0;
    for _ in 0..40 * 60 {
        let crashed = step_all((&network, &terrain), &mut cars, &[], false, dt);
        assert_eq!(crashed, 0);
        assert!(!cars[0].crashed && cars[0].body.position.distance(stands) < 0.01);
        let d = network.lane(leg).direction(at);
        for (k, car) in cars.iter().enumerate().skip(1) {
            let Some(driver) = car.driver.as_ref() else {
                continue;
            };
            let x = (car.body.position - stands).xz().dot(d);
            if x.abs() < 3.0 {
                let lane = driver.lanes.map_or(0, |l| l.lane);
                let seen = passed.entry(k).or_insert((lane, 0.0));
                seen.0 = seen.0.min(lane);
                seen.1 = seen.1.max(driver.speed);
            }
        }
        if passed.len() == cars.len() - 1 {
            break;
        }
    }
    println!("passed it (lane, km/h): {passed:?}");
    assert_eq!(passed.len(), cars.len() - 1, "all passed it");
    let mut left = 0;
    for (&k, &(lane, fastest)) in &passed {
        if k == lorry {
            assert!(lane == 0 && fastest < breakdown::PASS + 1.0, "the lorry");
            continue;
        }
        if k == 2 {
            continue;
        }
        assert!(
            lane >= 1 || fastest < breakdown::PASS + 1.0,
            "car {k} in the right lane at {:.0} km/h",
            fastest * 3.6
        );
        left += usize::from(lane >= 1);
    }
    assert!(left >= 1, "nobody moved left for it");
}

/// How far `p` is from `lane`'s line (m).
fn off_lane(lane: &network::Lane, p: Vec2) -> f32 {
    (lane.points.windows(2))
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
            a.lerp(b, t).distance(p)
        })
        .fold(f32::INFINITY, f32::min)
}

/// A car breaks down in some windows (a few an hour); round a player on the motorway
/// (breaking down whenever it may, as the screenshots' `BREAKDOWNS`) one appears out of
/// sight on the hard shoulder, only one, and stands there while traffic passes it.
#[test]
fn a_car_breaks_down_on_the_motorways_shoulder() {
    let due = (0..1000u32)
        .filter(|&w| breakdown::due(f64::from(w) * 900.0 + 1.0).is_some())
        .count();
    println!("{due} of 1000 windows");
    assert!((300..900).contains(&due));
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let (leg, at, _) = a_breakdown_spot(&network, &terrain, 320.0);
    let player = network.lane(leg).point(at - 100.0);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 30.0),
        ))
        .insert_resource(terrain.clone())
        .add_plugins(TrafficPlugin);
    app.world_mut()
        .spawn((Transform::from_xyz(player.x, 0.0, player.y), Anchor));
    app.update();
    app.world_mut().resource_mut::<Spawner>().breakdowns_always = true;
    let mut seen: Option<(u32, Vec3)> = None;
    let mut near = std::collections::HashSet::new();
    for _ in 0..90 * 30 {
        app.update();
        let cars: Vec<&TrafficCar> = (app.world_mut().query::<&TrafficCar>())
            .iter(app.world())
            .collect();
        let broken: Vec<&&TrafficCar> = cars.iter().filter(|c| c.broken).collect();
        assert!(broken.len() <= 1, "{} broken down", broken.len());
        let Some(car) = broken.first() else {
            assert!(seen.is_none(), "it went");
            continue;
        };
        let p = car.body.position;
        match seen {
            None => {
                assert!(p.xz().distance(player) > SPAWN_NEAR, "out of sight");
                // On a shoulder: beside a carriageway's through lane, out of it.
                let off = (network.edges.iter().zip(0u32..))
                    .filter(|(e, _)| e.carriageway)
                    .flat_map(|(_, edge)| [true, false].map(|forward| Leg { edge, forward }))
                    .filter(|&leg| network.legal(leg))
                    .map(|leg| off_lane(network.lane(leg), p.xz()))
                    .fold(f32::INFINITY, f32::min);
                assert!((2.6..5.0).contains(&off), "{off} m off the through lane");
                seen = Some((car.id, p));
            }
            Some((id, at)) => {
                assert_eq!(car.id, id);
                assert!(p.distance(at) < 0.01, "it moved");
            }
        }
        for other in cars.iter().filter(|c| c.driver.is_some()) {
            if other.body.position.distance(p) < 15.0 {
                near.insert(other.id);
            }
        }
        assert!(!car.crashed, "hit");
    }
    println!("{} cars went by it", near.len());
    assert!(seen.is_some(), "a car broke down");
    assert!(near.len() >= 2, "{} cars went by it", near.len());
}

/// Two wrecks lying against each other come to rest, and aren't simulated from then on.
#[test]
fn wrecks_against_each_other_settle() {
    let terrain = Terrain::flat();
    let wreck = |x: f32| {
        let mut car = tractor::tractor([90; 3], false);
        car.body.position = Vec3::new(x, 0.1, 0.0);
        car.body.rotation = Quat::IDENTITY;
        crash(&mut car);
        car
    };
    let mut a = wreck(0.0);
    // Side by side, a little into each other.
    let mut b = wreck(2.0 * a.hull.half.x - 0.01);
    assert!(a.placed_hull().contact(&b.placed_hull()).is_some());
    let mut contacts = Vec::new();
    let dt = 1.0 / 120.0;
    let mut touching = 0;
    for _ in 0..20 * 120 {
        tumble(&mut a, &terrain, &mut contacts, dt);
        tumble(&mut b, &terrain, &mut contacts, dt);
        if let Some(contact) = a.placed_hull().contact(&b.placed_hull()) {
            collide(&mut a, &mut b, &contact, dt);
            touching += 1;
        }
    }
    println!(
        "touching {touching} steps, still {} s, {} s",
        a.still, b.still
    );
    assert!(a.still > SETTLE_TIME && b.still > SETTLE_TIME);
}
