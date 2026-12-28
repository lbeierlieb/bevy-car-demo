//! A driver out passing with something standing in front of it in the other lane: it backs
//! up and gets back in (`backing.rs`).

use super::passing::a_straight;
use super::*;

/// The one coming the other way: another driver, or a player's car that brakes to a stop
/// in front of anything in its lane (as near as `gap`, m) and then stands there until
/// `goes` (s) after it stopped, closing up again before (`pushes`) or not.
#[derive(Clone, Copy, Debug)]
enum Comes {
    Driver,
    Player { gap: f32, goes: f32, pushes: bool },
}

/// What the drivers pass: a car standing in their lane, or one going this fast (m/s).
#[derive(Clone, Copy, PartialEq)]
enum Passing {
    Standing,
    Slow(f32),
}

/// How it went: for how long the one passing stood out in the other lane, how long after
/// it first stood there it was back in its lane, and when all were past what they passed
/// (s; none if never).
#[derive(Debug, Default)]
struct Standoff {
    faced: f32,
    back_in: Option<f32>,
    all_past: Option<f32>,
}

/// `queue` drivers behind something on a straight, the first passing it; once that one is
/// beside it, `comes` appears close ahead (`behind` more behind it if drivers), nearer than
/// anyone it could have seen. Until all are past it or `seconds`; nobody touches anyone.
fn standoff(
    (what, early): (Passing, f32),
    comes: Comes,
    (queue, behind): (usize, usize),
    seconds: f32,
) -> Standoff {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
    let limit = network.limit(leg, s);
    let lane = network.lane(leg);
    let back = Leg {
        edge: leg.edge,
        forward: !leg.forward,
    };
    let other_lane = network.lane(back);
    // A player's car `at` along a lane.
    let player = |lane: &network::Lane, at: f32, speed: f32| {
        let (p, d) = (lane.point(at), lane.direction(at));
        let mut car = TrafficCar::parked(&catalogue, 0, 0);
        let half = car.wheels.wheelbase / 2.0;
        car.body.position.y = f32::NEG_INFINITY;
        car.place(&terrain, p + d * half, p - d * half, speed, 0.0);
        Visitor {
            body: car.body.clone(),
            hull: car.hull,
            horn: false,
        }
    };
    let mut cars: Vec<TrafficCar> = Vec::new();
    let mut visitors = Vec::new();
    match what {
        Passing::Standing => visitors.push(player(lane, s + 150.0, 0.0)),
        Passing::Slow(speed) => {
            let temper = Temperament::keen(speed / limit);
            cars.push(set_off(world, leg, s + 30.0, temper, speed, 3));
        }
    }
    let first = cars.len();
    for k in 0..queue {
        let ahead = if what == Passing::Standing {
            110.0
        } else {
            10.0
        };
        cars.push(set_off(
            world,
            leg,
            s + ahead - 12.0 * k as f32,
            Temperament::keen(1.0),
            if what == Passing::Standing { 5.0 } else { 8.0 },
            5 + k as u64,
        ));
    }
    for (k, car) in cars.iter_mut().enumerate() {
        car.id = k as u32 + 1;
    }
    // How far the player's car is along the other lane, how fast, how long it's stood.
    let mut coming: Option<(f32, f32, f32)> = None;
    let mut seen = Standoff::default();
    let mut stood_at = None;
    let dt = 1.0 / 60.0;
    let length = 2.0 * cars[first].hull.half.z;
    let along = |p: Vec3| (p.xz() - lane.point(s)).dot(direction);
    let mut came = false;
    // From where on beside what it passes the other one appears (m before it).
    let early = if what == Passing::Standing {
        early
    } else {
        3.0
    };
    for step in 0..(seconds / dt) as usize {
        let time = step as f32 * dt;
        let passed = |cars: &[TrafficCar], visitors: &[Visitor]| match what {
            Passing::Standing => along(visitors[0].body.position),
            Passing::Slow(_) => along(cars[0].body.position),
        };
        let at = along(cars[first].body.position);
        let driver = cars[first].driver.as_ref().unwrap();
        if !came
            && driver.overtake.is_some_and(|o| o.offset > 1.0)
            && at > passed(&cars, &visitors) - early
        {
            came = true;
            // Face to face with it soon: 40 m ahead, 45 km/h.
            let from = other_lane.length() - (s + at + 40.0);
            match comes {
                Comes::Player { .. } => {
                    coming = Some((from, 45.0 / 3.6, 0.0));
                    visitors.push(player(other_lane, from, 45.0 / 3.6));
                }
                Comes::Driver => {
                    for k in 0..=behind {
                        let from = from - 25.0 * k as f32;
                        let temper = Temperament::keen(1.0);
                        let mut car = set_off(world, back, from, temper, 45.0 / 3.6, 50 + k as u64);
                        car.id = 50 + k as u32;
                        cars.push(car);
                    }
                }
            }
        }
        if let (Some((at, speed, stood)), Comes::Player { gap, goes, pushes }) =
            (coming.as_mut(), comes)
        {
            // How far the way's free in its lane.
            let here = other_lane.point(*at);
            let free = (cars.iter())
                .filter_map(|car| {
                    let to = car.body.position.xz() - here;
                    let x = -to.dot(direction);
                    let side = to.perp_dot(direction).abs();
                    (x > 0.0 && side < 2.3).then_some(x - length)
                })
                .fold(f32::INFINITY, f32::min);
            let stop = (2.0 * 9.0 * (free - gap).max(0.0)).sqrt();
            let drives = pushes || *stood == 0.0 || *stood > goes;
            let wanted = if drives { stop.min(45.0 / 3.6) } else { 0.0 };
            *speed = wanted.min(*speed + 3.0 * dt);
            if *speed < 0.1 || *stood > 0.0 {
                *stood += dt;
            }
            *at += *speed * dt;
            let last = visitors.len() - 1;
            visitors[last] = player(other_lane, *at, *speed);
            if *at > other_lane.length() - 10.0 {
                visitors.pop();
                coming = None;
            }
        }
        let crashed = step_all((&network, &terrain), &mut cars, &visitors, true, dt);
        assert_eq!(crashed, 0, "touched at {time:.1} s: {seen:?}");
        let driver = cars[first].driver.as_ref().unwrap();
        if let Some(o) = driver.overtake {
            if came && o.offset > 0.5 && cars[first].body.velocity.length() < 0.1 {
                seen.faced += dt;
                stood_at.get_or_insert(time);
            }
        } else if let Some(at) = stood_at
            && seen.back_in.is_none()
        {
            seen.back_in = Some(time - at);
        }
        let front = passed(&cars, &visitors);
        let through = (cars[first..first + queue].iter())
            .all(|car| along(car.body.position) > front + 10.0)
            && (cars[first + queue..].iter()).all(|car| along(car.body.position) < front - 10.0);
        if came
            && through
            && coming
                .is_none_or(|_| along(visitors[visitors.len() - 1].body.position) < front - 10.0)
        {
            seen.all_past = Some(time);
            break;
        }
    }
    println!("{seen:?}");
    seen
}

/// `standoff` beside a car standing in the driver's lane, the other one appearing while the
/// driver's half out behind it, and when it's nearly beside it: the driver stands, is back
/// in its lane soon, and everyone gets past in the end.
#[track_caller]
fn resolved(comes: Comes, cars: (usize, usize), seconds: f32) {
    for early in [16.0, 11.0, 7.0] {
        let seen = standoff((Passing::Standing, early), comes, cars, seconds);
        let what = format!("{comes:?}, {cars:?}, from {early} m: {seen:?}");
        assert!(seen.faced > 0.0, "stood out there: {what}");
        // (Behind the queue it has to back all along it.)
        let within = if cars.0 > 1 { 45.0 } else { 30.0 };
        assert!(seen.back_in.is_some_and(|t| t < within), "back in: {what}");
        assert!(seen.all_past.is_some(), "all past: {what}");
    }
}

/// A player's car comes round fast and stands face to face with a driver beside a car
/// standing in its lane; the player waits there. The driver gets back in behind that one,
/// the player goes on, and the driver round it. With others queued behind it too.
#[test]
fn a_driver_backs_out_of_a_players_way() {
    let comes = Comes::Player {
        gap: 2.0,
        goes: 30.0,
        pushes: false,
    };
    resolved(comes, (1, 0), 180.0);
    resolved(comes, (4, 0), 240.0);
}

/// The same with a player that closes up behind the driver backing out.
#[test]
fn a_driver_backs_out_with_a_player_closing_up() {
    let comes = Comes::Player {
        gap: 2.0,
        goes: 0.0,
        pushes: true,
    };
    resolved(comes, (1, 0), 180.0);
    resolved(comes, (4, 0), 240.0);
}

/// Two drivers face to face, alone and with others queued behind both.
#[test]
fn a_driver_backs_out_of_another_drivers_way() {
    resolved(Comes::Driver, (1, 0), 180.0);
    resolved(Comes::Driver, (4, 3), 300.0);
}

/// Face to face beside a slow one that goes on: the driver gets in behind it (or behind
/// those following it).
#[test]
fn a_driver_gets_back_in_behind_a_slow_one_it_was_passing() {
    let player = Comes::Player {
        gap: 2.0,
        goes: 30.0,
        pushes: false,
    };
    for comes in [player, Comes::Driver] {
        for queue in [1, 4] {
            let seen = standoff((Passing::Slow(6.0), 0.0), comes, (queue, 0), 60.0);
            assert!(seen.faced > 0.0, "stood face to face: {seen:?}");
            assert!(seen.back_in.is_some_and(|t| t < 30.0), "{seen:?}");
        }
    }
}

/// Before a player's car that never moves on, the driver still gets back in, out of the
/// other lane.
#[test]
fn a_driver_gets_back_in_before_a_player_who_stays() {
    let comes = Comes::Player {
        gap: 2.0,
        goes: f32::INFINITY,
        pushes: false,
    };
    for queue in [1, 4] {
        let seen = standoff((Passing::Standing, 7.0), comes, (queue, 0), 60.0);
        assert!(seen.faced > 0.0, "stood face to face: {seen:?}");
        assert!(seen.back_in.is_some_and(|t| t < 45.0), "{seen:?}");
    }
}
