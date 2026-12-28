//! A driver out passing that can't go on (nothing may hold traffic for good): something
//! stands in the other lane in front of it, face to face as a rule (one
//! that came faster than the view allowed for when it pulled out, a player's car).
//! Standing so for `STUCK` it gets out of the way as a driver would (`look`): it backs
//! up straight as far as it must (`Backing::straight`), then pulls into its own lane,
//! forwards if there's room for that before what faces it, else on backwards, in behind
//! what it was passing or behind the queue there. Only traffic doing this reverses.
//!
//! Which way: the shortest way back whose every step keeps `ROOM` between its box and
//! everyone else's (`Boxes`; moving ones as far as they go in `SOON`). It looks farther
//! back the longer it's stood (`REACH`), no farther than the road is a two-way one with
//! no junction, and again every `AGAIN` while there's no way. Backing up (`back_up`) it
//! stops for anything coming behind it, and looks for another way if that stays. One
//! facing it waits `overtaking::FACE_GAP` off, not following it back (`drive`).
//!
//! Both its axles run along the line it backs up on (dragged after the front one, as
//! going forwards, the rear one would swing out).

use super::overtaking::{ease, left, two_way};
use super::*;

/// It stands this long before it looks for a way out, and looks again this often (s).
const STUCK: f32 = 1.5;
const AGAIN: f32 = 1.0;
/// It looks this far back for every second it's stood, up to this far (m/s, m).
const REACH: f32 = 8.0;
const FARTHEST: f32 = 120.0;
/// It moves over into its lane over one of these (m), and keeps this far off everyone (m;
/// a slot before or behind it as much again).
const OVER: [f32; 4] = [8.0, 10.0, 12.0, 15.0];
const ROOM: f32 = 0.3;
/// Pulling in behind what it was passing it stops up to this much farther back than it
/// must, if there's room: to pull out again (m).
const FARTHER: usize = 8;
/// Those moving are taken to be anywhere they get to in this long (s).
const SOON: f32 = 2.0;
/// How fast it backs up (m/s), gets there and stops (m/s²), and how far on it looks
/// whether the way's still free (m).
const SPEED: f32 = 2.5;
const PULL: f32 = 1.0;
const STOP: f32 = 4.0;
const FREE: f32 = 1.0;
/// Backing up, the body comes round to its line over this far (m).
const ALIGN: f32 = 2.0;
/// The way back's checked every so far (m).
const STEP: f32 = 0.5;

/// Backing up: from `from` left of its path straight back for `straight`, then over into
/// its lane over `over` (m), going back or (`forward`) as any driver pulling back in;
/// `run` of it done, how fast (m/s), and how long something's been in its way (s).
#[derive(Clone, Copy, Debug)]
pub(super) struct Backing {
    from: f32,
    straight: f32,
    over: f32,
    forward: bool,
    run: f32,
    speed: f32,
    waited: f32,
    look: f32,
}

impl Backing {
    /// How far left of its path its line is `run` back along it (m).
    fn offset(&self, run: f32) -> f32 {
        if self.forward {
            self.from
        } else {
            self.from * (1.0 - ease((run - self.straight) / self.over))
        }
    }

    /// How far back it goes (m).
    fn length(&self) -> f32 {
        self.straight + if self.forward { 0.0 } else { self.over }
    }
}

/// A box on the map: its middle, the way it points (unit), half its length and width (m).
#[derive(Clone, Copy)]
struct Box2 {
    at: Vec2,
    forward: Vec2,
    half: Vec2,
}

impl Box2 {
    fn touches(&self, other: &Box2) -> bool {
        let between = other.at - self.at;
        let far = self.half.length() + other.half.length();
        if between.length_squared() > far * far {
            return false;
        }
        let reach = |b: &Box2, axis: Vec2| {
            b.half.x * b.forward.dot(axis).abs() + b.half.y * b.forward.perp_dot(axis).abs()
        };
        [
            self.forward,
            self.forward.perp(),
            other.forward,
            other.forward.perp(),
        ]
        .into_iter()
        .all(|axis| between.dot(axis).abs() <= reach(self, axis) + reach(other, axis))
    }
}

/// The driver's car as it backs up along `path`: its box in the body's frame, its
/// wheelbase (m), and the others' boxes.
struct Boxes<'a> {
    path: &'a Path,
    hull: Obb,
    wheelbase: f32,
    others: Vec<Box2>,
}

impl<'a> Boxes<'a> {
    /// Those within `far` of `vehicles[me]` on its level, where they get to in `soon` (s).
    fn new(
        path: &'a Path,
        (hull, wheelbase): (Obb, f32),
        (vehicles, me): (&[Vehicle], usize),
        far: f32,
        soon: f32,
    ) -> Self {
        let mine = &vehicles[me];
        let others = (vehicles.iter().enumerate())
            .filter(|&(j, v)| {
                j != me
                    && v.realm == mine.realm
                    && v.at.distance_squared(mine.at) < far * far
                    && v.may_reach(mine.at, mine.height)
            })
            .map(|(_, v)| {
                let on = v.velocity * soon / 2.0;
                let along = on.dot(v.forward).abs();
                let across = on.perp_dot(v.forward).abs();
                Box2 {
                    at: v.at + on,
                    forward: v.forward,
                    half: Vec2::new(v.half_length + along, v.half_width + across),
                }
            })
            .collect();
        Self {
            path,
            hull,
            wheelbase,
            others,
        }
    }

    /// Where an axle is `along` the path, `offset` left of it.
    fn axle(&self, along: f32, offset: f32) -> Vec2 {
        self.path.point(along).0 + left(self.path.across(along)) * offset
    }

    /// Whether its box is clear of the others' by `ROOM` with its axles there.
    fn clear(&self, front: Vec2, rear: Vec2) -> bool {
        let forward = (front - rear).normalize_or(Vec2::NEG_Y);
        let mine = Box2 {
            at: (front + rear) / 2.0 - forward * self.hull.center.z,
            forward,
            half: Vec2::new(self.hull.half.z + 2.0 * ROOM, self.hull.half.x + ROOM),
        };
        !self.others.iter().any(|other| mine.touches(other))
    }

    /// Whether it's clear at `run` of `backing`, set off from `along`.
    fn clear_at(&self, along: f32, backing: &Backing, run: f32) -> bool {
        let at = along - run;
        self.clear(
            self.axle(at, backing.offset(run)),
            self.axle(at - self.wheelbase, backing.offset(run + self.wheelbase)),
        )
    }

    /// Whether it's clear all the way over into its lane, `backing`'s straight part done.
    fn clear_over(&self, along: f32, backing: &Backing) -> bool {
        let steps = (backing.over / STEP) as usize;
        let from = along - backing.straight;
        (0..=steps).all(|k| {
            let x = k as f32 * STEP;
            if backing.forward {
                let offset = |x: f32| backing.from * (1.0 - ease(x / backing.over));
                self.clear(
                    self.axle(from + x, offset(x)),
                    self.axle(from + x - self.wheelbase, offset(x - self.wheelbase)),
                )
            } else {
                self.clear_at(along, backing, backing.straight + x)
            }
        })
    }
}

/// Makes the path (and the route) reach at least `want` back behind the front axle, or as
/// far as its road goes back without a junction, two-way with a lane each way.
fn reach_back(network: &Network, driver: &mut Driver, path: &mut Path, want: f32) {
    let was = driver.along;
    for _ in 0..16 {
        let leg = driver.route[0];
        let node = network.start(leg);
        let edges = &network.nodes[node as usize].edges;
        let before = (edges.iter())
            .filter(|&&edge| edges.len() == 2 && edge != leg.edge)
            .map(|&edge| Leg {
                edge,
                forward: network.edges[edge as usize].ends[1] == node,
            })
            .find(|&before| two_way(network, before) && network.next(before).any(|n| n == leg));
        let into = before.map_or(CORNER.min(0.4 * network.lane(leg).length()), |before| {
            corner(network, before, leg)
        });
        if driver.start > into {
            driver.along += driver.start - into;
            driver.start = into;
            path.build(network, &driver.route, driver.start, None);
        }
        let Some(before) = before.filter(|_| driver.along < want) else {
            break;
        };
        driver.route.push_front(before);
        driver.came = None;
        driver.start = CORNER.min(0.4 * network.lane(before).length());
        path.build(network, &driver.route, driver.start, None);
        driver.along += path.seam.unwrap_or(0.0);
    }
    for crossing in &mut driver.crossings {
        crossing.entry += driver.along - was;
    }
}

/// The way out for the driver of `vehicles[me]` standing `offset` left of its path, back
/// no farther than `far` before moving over (m).
fn way_out(
    path: &Path,
    along: f32,
    offset: f32,
    car: (Obb, f32),
    (vehicles, me): (&[Vehicle], usize),
    far: f32,
) -> Option<Backing> {
    let boxes = Boxes::new(path, car, (vehicles, me), far + 40.0, SOON);
    let wheelbase = car.1;
    let with = |straight: usize, over: f32, forward: bool| Backing {
        from: offset,
        straight: straight as f32,
        over,
        forward,
        run: 0.0,
        speed: 0.0,
        waited: 0.0,
        look: AGAIN,
    };
    // Room behind for it (the path begins there).
    let room = |b: &Backing| b.length() + wheelbase + 1.0 < along;
    for straight in 0..=far as usize {
        // (Standing where it does it may be nearer someone than `ROOM`.)
        let back = with(straight, OVER[0], true);
        if !room(&back) || (straight > 0 && !boxes.clear_at(along, &back, straight as f32)) {
            return None;
        }
        for over in OVER {
            let ahead_in = |b: &Backing| {
                let from = along - b.straight;
                let line = |k: usize| offset * (1.0 - ease((path.at[k] - from) / over));
                let reach = over + STANDSTILL_GAP + 1.0;
                ahead(path, from, (vehicles, me), wheelbase, line, reach + 10.0)
                    .is_none_or(|(_, gap, _)| gap > reach)
            };
            let forward = with(straight, over, true);
            if boxes.clear_over(along, &forward) && ahead_in(&forward) {
                return Some(forward);
            }
        }
        for over in OVER {
            let fits = |straight: usize| {
                Some(with(straight, over, false)).filter(|b| {
                    room(b)
                        && (straight == 0 || boxes.clear_at(along, b, b.straight))
                        && boxes.clear_over(along, b)
                })
            };
            if let Some(first) = fits(straight) {
                return (1..=FARTHER)
                    .map_while(|more| fits(straight + more))
                    .last()
                    .or(Some(first));
            }
        }
    }
    None
}

/// Whether the driver of `vehicles[me]`, passing, stands with no way on (`leader`: what's
/// ahead on its line, the gap to it and its speed), for how long, and the way out it takes
/// then (`Overtake::backing`, or straight back in). `path` may reach farther back after.
pub(super) fn look(
    network: &Network,
    driver: &mut Driver,
    path: &mut Path,
    car: (Obb, f32),
    (vehicles, me): (&[Vehicle], usize),
    leader: Option<(usize, f32, f32)>,
    dt: f32,
) {
    let Some(mut o) = driver.overtake else {
        return;
    };
    let facing = |j: usize| vehicles[j].forward.dot(vehicles[me].forward) < 0.0;
    let stuck = driver.speed < CRAWLING
        && leader.is_some_and(|(j, gap, speed)| {
            speed < CRAWLING
                && gap < overtaking::ROUND_GAP
                // (Not squeezing out from close behind what it goes round.)
                && (o.settled() || facing(j))
        });
    if !stuck {
        o.stuck = 0.0;
        o.look = STUCK;
        driver.overtake = Some(o);
        return;
    }
    o.stuck += dt;
    if o.stuck >= o.look {
        o.look = o.stuck + AGAIN;
        let far = (REACH * o.stuck).min(FARTHEST);
        let most = far + FARTHER as f32 + OVER[OVER.len() - 1] + car.1 + 2.0;
        reach_back(network, driver, path, most);
        if let Some(way) = way_out(path, driver.along, o.offset, car, (vehicles, me), far) {
            if way.forward && way.straight < STEP {
                o.pull_in(way.over);
            } else {
                o.backing = Some(way);
            }
        }
    }
    driver.overtake = Some(o);
}

/// A step of a driver backing up (`Overtake::backing`), in `drive`'s place.
pub(super) fn back_up(
    car: &mut TrafficCar,
    me: usize,
    vehicles: &[Vehicle],
    terrain: &Terrain,
    dt: f32,
) {
    let (hull, wheelbase, mass) = (car.hull, car.wheels.wheelbase, car.body.mass);
    let grade = (car.body.rotation * Vec3::NEG_Z).y;
    let old = (car.body.rotation * Vec3::NEG_Z)
        .xz()
        .normalize_or(Vec2::NEG_Y);
    let Some(driver) = car.driver.as_mut() else {
        return;
    };
    let Some(mut o) = driver.overtake else {
        return;
    };
    let Some(mut b) = o.backing else {
        return;
    };
    let path = std::mem::take(&mut driver.path);
    // Room beside it by now (those there gone on)? The shorter way then.
    b.look -= dt;
    let to_go = b.straight - b.run;
    if b.look <= 0.0 && to_go > 1.0 {
        b.look = AGAIN;
        let car = (hull, wheelbase);
        let far = to_go - 1.0;
        if let Some(way) = way_out(&path, driver.along, b.from, car, (vehicles, me), far) {
            b = Backing {
                speed: b.speed,
                ..way
            };
        }
    }
    let boxes = Boxes::new(&path, (hull, wheelbase), (vehicles, me), 20.0, SOON / 2.0);
    // Still free behind it?
    let left = b.length() - b.run;
    let free = [FREE.min(left) / 2.0, FREE.min(left)]
        .into_iter()
        .all(|on| boxes.clear_at(driver.along + b.run, &b, b.run + on));
    b.speed = if free {
        let end = (2.0 * PULL * left).sqrt() + 0.05;
        (b.speed + PULL * dt).min(SPEED).min(end)
    } else {
        (b.speed - STOP * dt).max(0.0)
    };
    b.waited = if free { 0.0 } else { b.waited + dt };
    let back = (b.speed * dt).min(left);
    b.run += back;
    driver.along -= back;
    o.stay(b.offset(b.run));
    // Both axles on its line, the body coming round to it as it goes.
    let front = boxes.axle(driver.along, o.offset);
    let rear = boxes.axle(driver.along - wheelbase, b.offset(b.run + wheelbase));
    let line = (front - rear).normalize_or(old);
    let heading = old.lerp(line, (back / ALIGN).min(1.0)).normalize_or(line);
    let steer = heading.angle_to(line);
    driver.rear = front - heading * wheelbase;
    driver.path = path;
    // For the others it stands there passing.
    driver.speed = 0.0;
    driver.blocked = true;
    driver.braking = !free;
    driver.shifter.floored = false;
    (driver.shifter).step(
        mass,
        b.speed,
        (0.0, if free { PULL } else { 0.0 }),
        grade,
        dt,
    );
    if b.run >= b.length() - 1e-3 {
        // There: on forwards into its lane, or back in it already.
        o.backing = None;
        if b.forward {
            o.pull_in(b.over);
            driver.overtake = Some(o);
        } else {
            driver.overtake = None;
            driver.rest = overtaking::REST;
        }
    } else {
        // (Held up for long: another way.)
        o.backing = (b.waited < STUCK).then_some(b);
        driver.overtake = Some(o);
    }
    let speed = -back / dt.max(1e-6);
    let rear = driver.rear;
    car.steer = steer;
    car.rolled -= back;
    car.place(
        terrain,
        front,
        rear,
        speed,
        -old.angle_to(heading) / dt.max(1e-6),
    );
}
