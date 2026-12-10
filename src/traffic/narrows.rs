//! Narrow parts (`network::Narrows`): drivers coming up to one (`approaching`) and who
//! goes in (`admit`).

use super::*;

/// The narrow part a driver's route goes into next (not the one it's in), once its
/// waiting line is within the gap the driver wants to a car standing there (the
/// intelligent driver model's, so it stops comfortably) and `DECIDE`: what it knew of it
/// already (`old`), with how far its front bumper (`overhang` ahead of the front axle) is
/// from the line now.
pub(super) fn approaching(
    network: &Network,
    driver: &Driver,
    path: &Path,
    overhang: f32,
    old: Option<Approach>,
) -> Option<Approach> {
    let v = driver.speed;
    let reach = (DECIDE + driver.temper.wanted_gap(v, 0.0)).min(LOOKAHEAD);
    let route = &driver.route;
    for i in 0..route.len().saturating_sub(1) {
        let Some(entry) = network.narrows.entry(route, i) else {
            continue;
        };
        let line = match entry.line {
            AtLine::Ahead(k, s) => path.at_lane(k, s),
            AtLine::Passed => f32::NEG_INFINITY,
            // From another narrow part: before the corner into this one.
            AtLine::None => path.legs[i + 1].0 - 2.0 * CORNER,
        };
        let to_line = line - driver.along - overhang;
        if to_line > reach {
            return None;
        }
        return Some(match old {
            Some(old) if old.part == entry.part && old.end == entry.end => {
                Approach { to_line, ..old }
            }
            _ => Approach {
                part: entry.part,
                end: entry.end,
                to_line,
                go: false,
                held: false,
                waited: 0.0,
            },
        });
    }
    None
}

/// Who goes into the narrow parts drivers are coming up to (`network::Narrows`; user's
/// decisions): a driver goes in unless someone inside comes the other way (traffic drivers
/// by their route, players' cars and wrecks, `visitors` and crashed `cars`, by being inside
/// its lane box, whichever way they point), or someone has been held at the other end since
/// before it came; else it's held at its waiting line. Drivers going the same way follow
/// each other in. Who came first: who's been held longer, then the lower id. Past its line
/// a driver goes on whatever happens; before it, one let in is held again only for a
/// player's car or a wreck inside. Each realm on its own.
pub(super) fn admit(
    network: &Network,
    cars: &mut [(&mut TrafficCar, Realm)],
    visitors: &[(Vec2, Realm)],
    dt: f32,
) {
    let narrows = &network.narrows;
    let mut parts: Vec<(u32, u32)> = (cars.iter())
        .filter_map(|(car, realm)| Some((realm.0, car.driver.as_ref()?.narrow?.part)))
        .collect();
    if parts.is_empty() {
        return;
    }
    parts.sort_unstable();
    parts.dedup();
    for (realm, part) in parts {
        let realm = Realm(realm);
        let narrow = &narrows.parts[part as usize];
        let ours = |r: &Realm| *r == realm;
        // A player's car or a wreck inside.
        let blocked = (visitors.iter().filter(|v| ours(&v.1)).map(|v| v.0))
            .chain(
                (cars.iter())
                    .filter(|(car, r)| ours(r) && car.driver.is_none())
                    .map(|(car, _)| car.body.position.xz()),
            )
            .any(|p| narrow.inside(network, p, 0.0));
        // Which ways drivers are going through: those inside, those let in.
        let mut going = [false; 2];
        for (car, _) in cars.iter().filter(|(_, r)| ours(r)) {
            let Some(driver) = &car.driver else {
                continue;
            };
            let leg = driver.route[0];
            if narrows.of(leg.edge) == Some(part)
                && let Some(way) = narrow.way(leg)
            {
                going[way] = true;
            }
        }
        // The farthest from its line of those let in that can still stop, each way.
        let mut last_in = [f32::NEG_INFINITY; 2];
        let mut waiting = Vec::new();
        for (k, (car, _)) in cars.iter_mut().enumerate().filter(|(_, (_, r))| ours(r)) {
            let id = car.id;
            let Some(approach) = (car.driver.as_mut())
                .and_then(|driver| driver.narrow.as_mut())
                .filter(|approach| approach.part == part)
            else {
                continue;
            };
            if approach.to_line < -COMMITTED {
                approach.go = true;
            } else if blocked {
                approach.go = false;
            }
            if approach.go {
                approach.held = false;
                going[approach.end] = true;
                if approach.to_line >= -COMMITTED {
                    last_in[approach.end] = last_in[approach.end].max(approach.to_line);
                }
            } else {
                waiting.push((approach.waited, id, k));
            }
        }
        // First come, first served.
        waiting.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut came = [false; 2];
        for (_, _, k) in waiting {
            let approach = cars[k].0.driver.as_mut().unwrap().narrow.as_mut().unwrap();
            let end = approach.end;
            // One let in behind it on the same way: it goes too.
            let followed = last_in[end] > approach.to_line;
            approach.go = !blocked && !going[1 - end] && (followed || !came[1 - end]);
            approach.held = !approach.go;
            if approach.go {
                going[end] = true;
            } else {
                approach.waited += dt;
            }
            came[end] = true;
        }
    }
}
