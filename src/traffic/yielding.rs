//! Giving way at junctions: the junctions ahead of a driver, the one where it gives way
//! (`yielding`) and who may go there (`give_way`, `may_go`), traffic lights included.

use super::*;

/// The junctions on `route` within `SEE` of the front axle (`along` the path), with
/// where each one's leg in ends along `path`; and the one of `old` it's going through, its
/// leg in behind it now.
pub(super) fn crossings_ahead(
    network: &Network,
    route: &VecDeque<Leg>,
    path: &Path,
    along: f32,
    old: &mut Vec<JunctionAhead>,
) {
    let junctions = &network.junctions;
    old.retain(|c| {
        let length = junctions.list[c.junction as usize].turns[c.turn].length;
        c.entry < along
            && along - c.entry < length + 2.0 * CORNER + 10.0
            && !route.contains(&c.entrance)
    });
    for i in 0..route.len().saturating_sub(1) {
        let entry = path.at_lane(i, network.lane(route[i]).length());
        if entry - along > SEE {
            break;
        }
        if let Some((junction, turn)) = junctions.crossing(network, route, i) {
            old.push(JunctionAhead {
                junction,
                turn,
                entrance: route[i],
                entry,
            });
        }
    }
}

/// The first junction ahead where a driver's way meets others' (`Junction::meets`), once
/// it's within the gap the driver wants to a car standing where it would wait and `DECIDE`
/// (as `approaching`): what it knew of it already (`driver.give`), with how far its front
/// bumper (`overhang` ahead of the front axle) is from where it would wait.
pub(super) fn yielding(network: &Network, driver: &Driver, overhang: f32) -> Option<Yielding> {
    let reach = (DECIDE + driver.temper.wanted_gap(driver.speed, 0.0)).min(LOOKAHEAD);
    for c in &driver.crossings {
        let junction = &network.junctions.list[c.junction as usize];
        let turn = &junction.turns[c.turn];
        let wait = junction.entrances[turn.entrance].wait;
        let to_line = c.entry - wait - driver.along - overhang;
        // Past the line it goes on whatever (others see it going by where it is).
        if to_line < -COMMITTED || !junction.meets(c.turn) {
            continue;
        }
        if to_line > reach {
            return None;
        }
        return Some(match driver.give {
            Some(old) if old.junction == c.junction && old.turn == c.turn => {
                Yielding { to_line, ..old }
            }
            _ => Yielding {
                junction: c.junction,
                turn: c.turn,
                to_line,
                go: false,
                held: false,
                waited: 0.0,
                stood: false,
                // By its own generator's state and the junction, not taking a number
                // from it (that would change the ways it picks).
                blind: Rng(driver.rng.0 ^ u64::from(c.junction).wrapping_mul(BLIND_HASH) | 1)
                    .next()
                    < driver.temper.blind,
            },
        });
    }
    None
}

/// How long something `d` away going `v` takes to get there speeding up at `a` (s).
fn time_to(d: f32, v: f32, a: f32) -> f32 {
    if d <= 0.0 {
        0.0
    } else if a < 1e-3 {
        d / v.max(0.1)
    } else {
        ((v * v + 2.0 * a * d).sqrt() - v) / a
    }
}

/// Who goes at the junctions (`junctions.rs` has the rules), among the drivers coming up
/// to one where their way meets others' (`yielding`). One that gives way goes if it's
/// through each point where its way meets one with priority (its back `CLEAR_BEHIND`
/// past it) its temperament's gap (and `MERGE_TIME` where they merge) before anyone
/// coming that way gets there: traffic drivers by their route, going on at their speed or
/// speeding up from a crawl (not those held where they wait, nor those standing farther
/// back than `STANDING_NEAR`: held up in a queue); once it has waited `PATIENCE`, not
/// those who can still stop comfortably where they'd wait (they let it in). Players'
/// cars heading for any point where its way meets another count whatever the rules
/// (traffic never counts on a player giving way). One with priority waits only for one
/// already going there that wouldn't be through before it gets there. Held, a driver
/// stops where it waits (as for a car standing there). At a stop it stands still first.
/// Past where it waits (`COMMITTED`), or unable to stop comfortably before it once going,
/// it goes on whatever happens; one going without looking (`Temperament::blind`) just
/// goes. Who decides first: who's been held longer, then the lower id, and those deciding
/// later see those let go as going (right before left with all sides waiting lets one go).
/// At traffic lights (`lights.rs`; `clock`: the server's, s) a driver is held on red, red
/// and amber, and amber where it can stop, whatever else (and isn't counted as waiting
/// then); on green only those of its own phase have rules. Each realm on its own.
pub(super) fn give_way(
    network: &Network,
    cars: &mut [(&mut TrafficCar, Realm)],
    vehicles: &[Vehicle],
    clock: f64,
    dt: f32,
) {
    // Who decides, in the order they do.
    let mut order: Vec<(Realm, u32, f32, u32, usize)> = (cars.iter().enumerate())
        .filter_map(|(k, (car, realm))| {
            let give = car.driver.as_ref()?.give?;
            Some((*realm, give.junction, give.waited, car.id, k))
        })
        .collect();
    if order.is_empty() {
        return;
    }
    order.sort_by(|a, b| {
        (a.0.0.cmp(&b.0.0))
            .then(a.1.cmp(&b.1))
            .then(b.2.total_cmp(&a.2))
            .then(a.3.cmp(&b.3))
    });
    // Who's coming to which junction: (realm, junction, car, its crossing).
    let mut coming: Vec<(u32, u32, usize, usize)> = Vec::new();
    for (k, (car, realm)) in cars.iter().enumerate() {
        let Some(driver) = &car.driver else { continue };
        for (i, c) in driver.crossings.iter().enumerate() {
            coming.push((realm.0, c.junction, k, i));
        }
    }
    coming.sort_unstable();
    let mut here = Vec::new();
    for (realm, junction, _, _, k) in order {
        let from = coming.partition_point(|c| (c.0, c.1) < (realm.0, junction));
        let to = coming.partition_point(|c| (c.0, c.1) <= (realm.0, junction));
        here.clear();
        here.extend(coming[from..to].iter().map(|c| (c.2, c.3)));
        let (go, stood, red) = may_go(network, cars, vehicles, (realm, clock), &here, k);
        let give = cars[k].0.driver.as_mut().unwrap().give.as_mut().unwrap();
        give.go = go;
        give.held = !go;
        give.stood |= stood;
        if !go && !red {
            give.waited += dt;
        }
    }
}

/// Whether the driver of `cars[k]` (coming up to a junction) may go there, whether it
/// has stood still at a stop, and whether a light holds it (`give_way`); `vehicles`: the
/// cars' (as `cars`) then players'; `here`: the drivers coming to that junction (their car,
/// their crossing); `clock`: the server's (s).
fn may_go(
    network: &Network,
    cars: &[(&mut TrafficCar, Realm)],
    vehicles: &[Vehicle],
    (realm, clock): (Realm, f64),
    here: &[(usize, usize)],
    k: usize,
) -> (bool, bool, bool) {
    let car = &*cars[k].0;
    let driver = car.driver.as_ref().unwrap();
    let give = driver.give.unwrap();
    let temper = driver.temper;
    let v = driver.speed;
    let junction = &network.junctions.list[give.junction as usize];
    let turn = &junction.turns[give.turn];
    let phase = (junction.lights.as_ref()).map(|l| (l, l.phase[turn.entrance]));
    // Let go, it goes on once it can't stop (at lights, firmly: amber is short).
    let braking = if phase.is_some() {
        temper.braking.max(lights::AMBER_BRAKING)
    } else {
        temper.braking
    };
    if give.to_line < -COMMITTED || (give.go && v * v / (2.0 * braking) > give.to_line + 0.5) {
        return (true, give.stood, false);
    }
    if let Some((lights, _)) = phase {
        match lights.light(turn.entrance, clock) {
            lights::Light::Green => {}
            // Too near to stop, or first at the line having waited on green for others
            // (turning left): it clears the junction on amber, if nothing's coming.
            lights::Light::Amber
                if v * v / (2.0 * braking) > give.to_line
                    || (give.waited > 0.0 && give.to_line < STOPPED_AT) => {}
            _ => return (false, give.stood, true),
        }
    }
    if give.blind {
        return (true, give.stood, false);
    }
    let mut stood = give.stood;
    if phase.is_none() && junction.entrances[turn.entrance].rule == junctions::Rule::Stop && !stood
    {
        if v < STANDING && give.to_line < STOPPED_AT {
            stood = true;
        } else {
            return (false, false, false);
        }
    }
    let Some(mine) =
        (driver.crossings.iter()).find(|c| c.junction == give.junction && c.turn == give.turn)
    else {
        return (true, stood, false);
    };
    let overhang = |car: &TrafficCar| car.hull.half.z - car.wheels.wheelbase / 2.0;
    let length = 2.0 * car.hull.half.z;
    // At lights, no room past the junction (something standing in its way out, past its
    // line): it doesn't go in, to stand in the others' way when their green comes.
    let room = mine.entry + turn.length + length + STANDSTILL_GAP;
    let path = &driver.path;
    let wheelbase = car.wheels.wheelbase;
    let range = room - driver.along;
    if phase.is_some()
        && let Some((_, gap, speed)) =
            ahead(path, driver.along, (vehicles, k), wheelbase, |_| 0.0, range)
        && speed < CRAWLING
        && gap > give.to_line
        && driver.along + overhang(car) + gap < room
    {
        return (false, stood, false);
    }
    let visitors = &vehicles[cars.len()..];
    let patient = give.waited < PATIENCE;
    let position = car.body.position.xz();
    let forward = (car.body.rotation * Vec3::NEG_Z)
        .xz()
        .normalize_or(Vec2::NEG_Y);
    let moving = |v: f32, a: f32| if v > MOVING { 0.0 } else { a };
    for c in (junction.conflicts.iter()).filter(|c| c.turns.contains(&give.turn)) {
        let (s, o) = if c.turns[0] == give.turn {
            (0, 1)
        } else {
            (1, 0)
        };
        // At lights only the rules between legs of the same phase count (the others are
        // red: only those still going through are let through first).
        let from = junction.turns[c.turns[o]].entrance;
        let yields = c.yields == Some(s) && phase.is_none_or(|(l, p)| l.phase[from] == p);
        // Its front bumper to the point, and until it's through there.
        let reach = mine.entry + c.at[s] - driver.along - overhang(car);
        let needs = time_to(reach + length + CLEAR_BEHIND, v, temper.acceleration)
            + temper.gap
            + if c.merge { MERGE_TIME } else { 0.0 };
        let gets_there = time_to(reach, v, moving(v, temper.acceleration));
        for &(m, i) in here.iter().filter(|&&(m, _)| m != k) {
            let other = &*cars[m].0;
            let Some(them) = &other.driver else { continue };
            let theirs = them.crossings[i];
            if theirs.turn != c.turns[o] {
                continue;
            }
            let at = them
                .give
                .filter(|g| g.junction == give.junction && g.turn == theirs.turn);
            let (speed, braking) = (them.speed, them.temper.braking);
            // Past the line, or let go and too near it to stop comfortably (not those who
            // could still stop, nor those standing in a queue behind one held).
            let wait = junction.entrances[junction.turns[theirs.turn].entrance].wait;
            let past = theirs.entry - wait - them.along - overhang(other) < -COMMITTED;
            let stops = speed * speed / (2.0 * braking) + speed * REACTION + 1.0;
            let going = past || at.is_some_and(|g| g.go && g.to_line < stops);
            // Held where they wait, creeping up to it or braking enough to stop there: not
            // coming.
            let braked = speed * speed / (2.0 * braking);
            if at.is_some_and(|g| !g.go && (speed < CRAWLING || g.to_line > braked)) {
                continue;
            }
            let d = theirs.entry + c.at[o] - them.along - overhang(other);
            let through = d + 2.0 * other.hull.half.z + CLEAR_BEHIND;
            if through < 0.0 || d > SEE {
                continue;
            }
            // Standing in a queue short of the point (even past its line): not coming.
            if speed < CRAWLING && them.blocked && d > CLEAR_BEHIND {
                continue;
            }
            if yields {
                // Held up in a queue.
                if speed < CRAWLING && !going && d > STANDING_NEAR {
                    continue;
                }
                // Waited long: those who can still stop let it in.
                if !patient && !going && at.is_none_or(|g| g.to_line > stops) && d > stops {
                    continue;
                }
                let arrives = time_to(d, speed, moving(speed, them.temper.acceleration));
                if arrives < needs {
                    return (false, stood, false);
                }
            } else if going {
                // One going: let it through first.
                let clears = time_to(through, speed, them.temper.acceleration);
                let merge = if c.merge { MERGE_TIME } else { 0.0 };
                if gets_there < clears + LET_THROUGH + merge {
                    return (false, stood, false);
                }
            }
        }
        // Players' cars heading for the point (not one behind it in its own lane, nor one
        // on a bridge over it or under).
        let height = path.height(mine.entry + c.at[s]);
        for other in visitors.iter().filter(|o| o.realm == realm) {
            let to = c.point - other.at;
            let d = to.length();
            let behind =
                (other.at - position).dot(forward) < 0.0 && other.forward.dot(forward) > 0.7;
            if d > SEE || behind || !other.may_reach(c.point, height) {
                continue;
            }
            let speed = other.velocity.length();
            let closing = other.velocity.dot(to) / d.max(1e-3);
            let miss = other.velocity.normalize_or_zero().perp_dot(to).abs();
            let arrives = if d < other.half_length + 2.0 && speed > CRAWLING {
                0.0
            } else if closing > CRAWLING && miss < PLAYER_MISS {
                (d - other.half_length) / closing
            } else {
                continue;
            };
            if arrives < needs {
                return (false, stood, false);
            }
        }
    }
    (true, stood, false)
}
