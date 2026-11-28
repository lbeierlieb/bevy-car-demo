//! Police: traffic cars that chase someone wanted (a heist's robber, `Wanted`) in their
//! realm. Scripted like the rest of the traffic, not simulated: a pursuit driver routes
//! along the road network towards the target (A* by time, planned again every
//! `REPLAN`), over the limit and through the bends harder than traffic, passing slower
//! cars on the other lane when it's clear, and within `AIM_RANGE` of the target (or where
//! the roads end) leaves the lanes to aim at it: even-numbered ones at the car, ramming
//! it, odd ones ahead of it, cutting it off. A knock only ends the drive past
//! `KNOCK_OUT`; a lighter one slows the car. `Traffic::police` says how many each realm
//! wants; `dispatch` keeps that many driving, out of sight 300–500 m from the target.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, VecDeque};

use bevy::prelude::*;

use super::network::{Leg, Network};
use super::{
    Anchor, CarNumbers, DESPAWN, DESPAWN_CRASHED, Realm, Spawner, Traffic, TrafficCar, Visitor,
};
use crate::catalogue::{Current, Shared};
use crate::physics::collision::{self, Contact, OBSTACLE};
use crate::physics::rigid_body::RigidBody;
use crate::terrain::Terrain;

/// Someone the police chase in their realm (on the server: a heist's robber).
#[derive(Component)]
pub struct Wanted;

/// The share of the limit a pursuit driver goes, how hard it takes bends (sideways,
/// m/s²), its acceleration and the braking it plans with (m/s²), and the fastest it goes
/// (m/s).
pub(super) const KEEN: f32 = 1.3;
pub(super) const CORNERING: f32 = 5.0;
pub(super) const ACCELERATION: f32 = 3.5;
pub(super) const BRAKING: f32 = 5.0;
const TOP_SPEED: f32 = 50.0;
/// The route to the target is planned again this often (s).
const REPLAN: f32 = 1.0;
/// Nearer the target than this it leaves the lanes to aim at it, and farther than this
/// it goes back to the roads (m).
const AIM_RANGE: f32 = 40.0;
const LEAVE_AIM: f32 = 70.0;
/// Where the route ends this near, it goes on off the road (m).
const ROUTE_END: f32 = 15.0;
/// How far ahead of the target the ones cutting it off aim (m), once it goes faster than
/// `CUT_OFF_SPEED` (m/s).
const CUT_OFF: f32 = 9.0;
const CUT_OFF_SPEED: f32 = 4.0;
/// How quickly it closes on the target off the road: the speed over the target's per
/// metre of gap (1/s), at most this much more (m/s), and what it shoves with once there.
const CLOSING: f32 = 0.6;
const MOST_CLOSING: f32 = 14.0;
const SHOVE: f32 = 1.5;
/// The tightest it turns off the road (front wheels, rad).
const MOST_STEER: f32 = 0.6;
/// A knock changing its speed by more than this ends its drive (m/s).
pub const KNOCK_OUT: f32 = 6.0;
/// Passing: a slower car this near ahead is passed on the other lane if that's clear
/// this far ahead (m); it moves across at this rate (m/s).
pub(super) const PASS_NEAR: f32 = 45.0;
pub(super) const PASS_CLEAR: f32 = 90.0;
pub(super) const PASS_RATE: f32 = 2.5;
/// Turning round where it is costs this much more than driving on (s), and it turns at
/// this speed (m/s), until it faces this way to the lane back (cosine).
const TURN_COST: f32 = 6.0;
const TURN_SPEED: f32 = 5.0;
const TURNED: f32 = 0.7;
/// Stopped by a house or a tree, it backs away this long (s) at this speed (m/s).
const BACK_TIME: f32 = 1.5;
const BACK_SPEED: f32 = 3.0;
/// Stopped by houses or trees more than this many times lately, it goes back to the
/// roads; one is forgotten in every 1 / this driving freely (1/s).
const STUCK: f32 = 3.0;
const FORGET_STUCK: f32 = 0.2;
/// Where police appear: this far from the target, and no nearer anyone in its realm (m).
const SPAWN_RING: (f32, f32) = (300.0, 500.0);
/// A sample of the lanes this often along them, in cells this big, for finding the
/// nearest lane to a point (m).
const SAMPLE_STEP: f32 = 5.0;
const CELL: f32 = 50.0;
/// The speed the route planner's guess of the time left assumes (m/s): faster than any
/// limit, so the guess is never more than the time.
const FASTEST: f32 = 40.0;

/// Where a target is and how it moves.
#[derive(Clone, Copy, Debug)]
pub(super) struct Target {
    pub at: Vec2,
    pub velocity: Vec2,
    pub forward: Vec2,
}

/// A pursuit driver's state beside the traffic driver's.
#[derive(Default)]
pub(super) struct Pursuit {
    /// Its number in its realm: even ones ram, odd ones cut off.
    pub index: u32,
    /// The target this step, if there's one.
    pub target: Option<Target>,
    /// Until the route is planned again (s).
    pub replan: f32,
    /// The route goes to the target (else it drives at random, as traffic does).
    pub routed: bool,
    /// Off the lanes: where its front axle is.
    pub loose: Option<Vec2>,
    /// How far left of its lane it is (m, passing), and how far it wants to be.
    pub shift: f32,
    pub pass: f32,
    /// How often houses or trees stopped it lately, off the road.
    pub stuck: f32,
    /// Off the road on its way back to the lanes (not chasing).
    pub rejoining: bool,
    /// Turning round to the lane back: the way it wants to face.
    pub turn: Option<Vec2>,
    /// Backing away from a house or a tree it ran into (s left).
    pub backing: f32,
}

/// The lanes sampled in a grid, the time to drive each stretch and where each junction
/// is, for routing police.
#[derive(Resource)]
pub struct Lanes {
    cells: HashMap<(i32, i32), Vec<Sample>>,
    /// Each stretch's time at its limits (s).
    times: Vec<f32>,
    nodes: Vec<Vec2>,
}

/// A point on a lane: the leg, how far along its lane, where.
type Sample = (Leg, f32, Vec2);

fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

impl Lanes {
    pub fn new(network: &Network) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<Sample>> = HashMap::new();
        let mut times = Vec::with_capacity(network.edges.len());
        let mut nodes = vec![Vec2::ZERO; network.nodes.len()];
        for (e, edge) in network.edges.iter().enumerate() {
            for forward in [true, false] {
                let leg = Leg {
                    edge: e as u32,
                    forward,
                };
                let lane = network.lane(leg);
                let mut s = 0.0;
                while s < lane.length() {
                    let p = lane.point(s);
                    cells.entry(cell(p)).or_default().push((leg, s, p));
                    s += SAMPLE_STEP;
                }
            }
            let mean = edge.limits.iter().sum::<f32>() / edge.limits.len().max(1) as f32;
            times.push(edge.length / mean.max(1.0));
            let lane = &edge.lanes[0];
            nodes[edge.ends[0] as usize] = lane.points[0];
            nodes[edge.ends[1] as usize] = *lane.points.last().unwrap();
        }
        Self {
            cells,
            times,
            nodes,
        }
    }

    /// The nearest lane to `p` within `reach` (m): the leg, how far along its lane and
    /// the point there. With `facing`, a lane going the other way counts 20 m farther.
    pub fn nearest(
        &self,
        p: Vec2,
        reach: f32,
        facing: Option<(&Network, Vec2)>,
    ) -> Option<(Leg, f32, Vec2)> {
        let (cx, cy) = cell(p);
        let r = (reach / CELL).ceil() as i32;
        let mut best: Option<((Leg, f32, Vec2), f32)> = None;
        for x in cx - r..=cx + r {
            for y in cy - r..=cy + r {
                for &(leg, s, q) in self.cells.get(&(x, y)).into_iter().flatten() {
                    let mut d = q.distance(p);
                    if d > reach {
                        continue;
                    }
                    if let Some((network, direction)) = facing
                        && network.lane(leg).direction(s).dot(direction) < 0.0
                    {
                        d += 20.0;
                    }
                    if best.is_none_or(|(_, b)| d < b) {
                        best = Some(((leg, s, q), d));
                    }
                }
            }
        }
        best.map(|(found, _)| found)
    }

    /// The legs to drive after `from` (its lane driven to its end, from `along` on) to
    /// get to the target at `goal` (a leg, how far along its lane), the quickest way by
    /// the limits, and its time (s). None if there's no way; no legs if the target is
    /// ahead on `from`.
    pub fn route(
        &self,
        network: &Network,
        from: Leg,
        along: f32,
        goal: (Leg, f32),
    ) -> Option<(Vec<Leg>, f32)> {
        let (goal_leg, goal_s) = goal;
        let edge = &network.edges[goal_leg.edge as usize];
        let lane_length = network.lane(goal_leg).length().max(1e-3);
        // How far along the centreline from the stretch's first end the target is.
        let share = (goal_s / lane_length).clamp(0.0, 1.0);
        let from_first = if goal_leg.forward { share } else { 1.0 - share };
        let time = self.times[goal_leg.edge as usize];
        if from.edge == goal_leg.edge {
            let ahead = if from.forward {
                from_first
            } else {
                1.0 - from_first
            };
            let mine = along / network.lane(from).length().max(1e-3);
            if ahead >= mine {
                return Some((Vec::new(), (ahead - mine) * time));
            }
        }
        // Into the target's stretch from either end, the time on along it.
        let goals = [
            (edge.ends[0], from_first * time, true),
            (edge.ends[1], (1.0 - from_first) * time, false),
        ];
        let target =
            self.nodes[edge.ends[0] as usize].lerp(self.nodes[edge.ends[1] as usize], from_first);
        let n = network.nodes.len();
        let mut best_time = vec![f32::INFINITY; n];
        let mut came: Vec<Option<(u32, Leg)>> = vec![None; n];
        let mut open = BinaryHeap::new();
        let start = network.end(from);
        let left = (1.0 - along / network.lane(from).length().max(1e-3)).max(0.0);
        best_time[start as usize] = left * self.times[from.edge as usize];
        let guess = |node: u32| self.nodes[node as usize].distance(target) / FASTEST;
        open.push(Open(best_time[start as usize] + guess(start), start));
        let mut found: Option<(f32, u32, bool)> = None;
        while let Some(Open(f, node)) = open.pop() {
            if found.is_some_and(|(t, ..)| f >= t) {
                break;
            }
            let g = best_time[node as usize];
            if f > g + guess(node) + 1e-3 {
                continue;
            }
            for &(end, extra, forward) in &goals {
                if end == node && found.is_none_or(|(t, ..)| g + extra < t) {
                    found = Some((g + extra, node, forward));
                }
            }
            for &e in &network.nodes[node as usize].edges {
                let edge = &network.edges[e as usize];
                let forward = edge.ends[0] == node;
                let next = edge.ends[usize::from(forward)];
                let t = g + self.times[e as usize];
                if t < best_time[next as usize] {
                    best_time[next as usize] = t;
                    came[next as usize] = Some((node, Leg { edge: e, forward }));
                    open.push(Open(t + guess(next), next));
                }
            }
        }
        let (total, mut node, forward) = found?;
        let mut legs = vec![Leg {
            edge: goal_leg.edge,
            forward,
        }];
        while node != start {
            let (before, leg) = came[node as usize]?;
            legs.push(leg);
            node = before;
        }
        legs.reverse();
        Some((legs, total))
    }
}

/// A node to look at, by its time so far plus the guess of the time left.
struct Open(f32, u32);

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    /// The least first (the heap gives the greatest).
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0)
    }
}

/// The chassis police drive (the saloon, else the first) and their paint (the whitest).
pub(super) fn livery(catalogue: &Shared) -> (usize, usize) {
    let chassis = (catalogue.chassis.iter())
        .position(|c| c.name == "Aldine")
        .unwrap_or(0);
    let paint = (0..catalogue.paints.len())
        .max_by(|&a, &b| {
            let sum = |p: usize| catalogue.paints[p].color.iter().sum::<f32>();
            sum(a).total_cmp(&sum(b))
        })
        .unwrap_or(0);
    (chassis, paint)
}

impl TrafficCar {
    /// A police car of `chassis` and `paint` on `leg`'s lane `s` along, chasing.
    pub(super) fn police(
        world: (&Shared, &Network, &Terrain),
        (chassis, paint): (usize, usize),
        leg: Leg,
        s: f32,
        index: u32,
        seed: u64,
    ) -> Self {
        let mut car = Self::new(world, chassis, paint, leg, s, super::KEEN.1, seed);
        car.police = true;
        if let Some(driver) = car.driver.as_mut() {
            driver.keen = KEEN;
            // Only the leg it's on: the route comes from the planner.
            driver.route.truncate(1);
            driver.path.build(world.1, &driver.route, driver.start);
            driver.pursuit = Some(Pursuit { index, ..default() });
        }
        car
    }
}

/// Left of a direction (in the xz plane, x east and z south).
pub(super) fn left_of(direction: Vec2) -> Vec2 {
    Vec2::new(direction.y, -direction.x)
}

/// A police driver's planning before its step: the route to the target again when due,
/// and whether it leaves the lanes (then its front axle is where it is now).
pub(super) fn plan(car: &mut TrafficCar, network: &Network, lanes: &Lanes, dt: f32) {
    let Some(driver) = car.driver.as_mut() else {
        return;
    };
    let Some(pursuit) = driver.pursuit.as_mut() else {
        return;
    };
    if pursuit.loose.is_some() {
        return;
    }
    let (front, direction) = driver.path.point(driver.along);
    let front = front + left_of(direction) * pursuit.shift;
    let Some(target) = pursuit.target else {
        pursuit.routed = false;
        return;
    };
    let distance = front.distance(target.at);
    let route_left = driver.path.length() - driver.along;
    if distance < AIM_RANGE || (pursuit.routed && route_left < ROUTE_END && distance > ROUTE_END) {
        pursuit.loose = Some(front);
        pursuit.rejoining = false;
        pursuit.stuck = 0.0;
        pursuit.shift = 0.0;
        pursuit.pass = 0.0;
        return;
    }
    pursuit.replan -= dt;
    if pursuit.replan > 0.0 {
        return;
    }
    pursuit.replan = REPLAN;
    let goal = lanes.nearest(target.at, 300.0, None);
    let from = driver.route[0];
    let along = driver.start + driver.along;
    let legs = goal.and_then(|(leg, s, _)| lanes.route(network, from, along, (leg, s)));
    // Quicker the other way: it turns round where it is, back onto the lane the other way.
    let back = Leg {
        edge: from.edge,
        forward: !from.forward,
    };
    let length = network.lane(from).length();
    let turned = goal
        .and_then(|(leg, s, _)| lanes.route(network, back, (length - along).max(0.0), (leg, s)));
    if let (Some((_, there)), Some((_, back_there))) = (&legs, &turned)
        && back_there + TURN_COST < *there
    {
        pursuit.loose = Some(front);
        pursuit.rejoining = true;
        pursuit.turn = Some(-direction);
        pursuit.stuck = 0.0;
        pursuit.shift = 0.0;
        pursuit.pass = 0.0;
        return;
    }
    match legs.map(|(legs, _)| legs) {
        Some(legs) => {
            let mut route = VecDeque::from([from]);
            route.extend(legs);
            if route != driver.route || !pursuit.routed {
                driver.route = route;
                driver.path.build(network, &driver.route, driver.start);
            }
            pursuit.routed = true;
        }
        None => pursuit.routed = false,
    }
}

/// A police car off the lanes: it aims at the target (or ahead of it), or at the nearest
/// lane on its way back to the roads, steering no tighter than its grip allows, and is
/// stopped by houses and trees. Back on a lane, it drives on along it.
pub(super) fn drive_loose(
    car: &mut TrafficCar,
    network: &Network,
    lanes: &Lanes,
    terrain: &Terrain,
    dt: f32,
) {
    let wheelbase = car.wheels.wheelbase;
    let mass = car.body.mass;
    let grade = (car.body.rotation * Vec3::NEG_Z).y;
    let hull = car.hull;
    let level = car.body.position;
    let Some(driver) = car.driver.as_mut() else {
        return;
    };
    let Some(pursuit) = driver.pursuit.as_mut() else {
        return;
    };
    let Some(front) = pursuit.loose else {
        return;
    };
    let heading = (front - driver.rear).normalize_or(Vec2::NEG_Y);
    let v = driver.speed;
    // Back to the roads when the target is far or gone (or it's stuck).
    let chasing = pursuit.target.filter(|target| {
        !pursuit.rejoining && target.at.distance(front) < LEAVE_AIM
            || !pursuit.routed && target.at.distance(front) < 2.0 * LEAVE_AIM
    });
    let turning = pursuit.turn.filter(|&way| way.dot(heading) < TURNED);
    if pursuit.turn.is_some() && turning.is_none() {
        pursuit.turn = None;
    }
    let chasing = chasing.filter(|_| turning.is_none());
    let (aim, wanted) = match chasing {
        Some(target) => {
            let to = target.at - front;
            let distance = to.length();
            let closing = (driver.speed - target.velocity.dot(to.normalize_or_zero())).max(5.0);
            let lead = (distance / closing).min(2.0);
            let mut aim = target.at + target.velocity * lead;
            let speed = target.velocity.length();
            if pursuit.index % 2 == 1 && speed > CUT_OFF_SPEED {
                aim += target.forward * CUT_OFF;
            }
            let gap = (distance - 2.0 * hull.half.z).max(0.0);
            let along = target.velocity.dot(to.normalize_or_zero()).max(0.0);
            let wanted = if gap < 1.0 {
                along + SHOVE
            } else {
                along + (CLOSING * gap).min(MOST_CLOSING)
            };
            (aim, wanted)
        }
        None if turning.is_some() => {
            // Round on full lock, slowly: aim far to the side it turns to.
            let way = turning.unwrap();
            let side = if heading.perp_dot(way) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let aim = front + Vec2::from_angle(side * 1.5).rotate(heading) * 20.0;
            (aim, TURN_SPEED)
        }
        None => {
            pursuit.rejoining = true;
            let Some((leg, s, p)) = lanes.nearest(front, 200.0, Some((network, heading))) else {
                driver.speed = 0.0;
                return;
            };
            let lane = network.lane(leg);
            if p.distance(front) < 2.5 && lane.direction(s).dot(heading) > 0.7 {
                // Back on a lane: drives along it from here.
                driver.route = VecDeque::from([leg]);
                driver.start = s;
                driver.along = 0.0;
                driver.path.build(network, &driver.route, driver.start);
                pursuit.loose = None;
                pursuit.rejoining = false;
                pursuit.routed = false;
                pursuit.replan = 0.0;
                return;
            }
            let aim = lane.point((s + 10.0).min(lane.length()));
            (aim, 10.0)
        }
    };
    let wanted = wanted.min(TOP_SPEED);
    let mut acceleration = ((wanted - v) / 0.5).clamp(-super::HARDEST_BRAKING, ACCELERATION);
    acceleration = acceleration.min(driver.shifter.most_acceleration(mass, v, grade));
    driver.speed = (v + acceleration * dt).max(0.0);
    let real = (driver.speed - v) / dt.max(1e-6);
    (driver.shifter).step(mass, driver.speed, (real, acceleration), grade, dt);

    // Steer towards the aim, no tighter than the grip allows at this speed.
    let toward = (aim - front).normalize_or(heading);
    let grip = (wheelbase * CORNERING * 1.3 / (driver.speed * driver.speed).max(1e-3)).atan();
    let steer = heading
        .angle_to(toward)
        .clamp(-MOST_STEER.min(grip), MOST_STEER.min(grip));
    let direction = Vec2::from_angle(steer).rotate(heading);
    let backing = pursuit.backing > 0.0;
    let (new_front, rear) = if backing {
        // Backing away from what stopped it, the rear swinging the other way, the front
        // dragged after it.
        pursuit.backing -= dt;
        driver.speed = 0.0;
        let back = Vec2::from_angle(-steer).rotate(-heading);
        let rear = driver.rear + back * BACK_SPEED * dt;
        let front = rear + (front - rear).normalize_or(heading) * wheelbase;
        (front, rear)
    } else {
        let new_front = front + direction * driver.speed * dt;
        let rear = new_front - (new_front - driver.rear).normalize_or(-direction) * wheelbase;
        (new_front, rear)
    };
    let new_heading = (new_front - rear).normalize_or(direction);
    // Into a house or a tree: it stays where it was, stopped, and backs away.
    let middle = (new_front + rear) / 2.0;
    let placed = hull.placed(
        Vec3::new(middle.x, level.y, middle.y),
        Quat::from_rotation_y((-new_heading.x).atan2(-new_heading.y)),
    );
    let mut contacts: Vec<Contact> = Vec::new();
    terrain.obstacles.contacts(&placed, &mut contacts);
    let (front, rear, steer) = if contacts.iter().any(|c| c.depth > 0.02) {
        driver.speed = 0.0;
        if !backing {
            pursuit.backing = BACK_TIME;
            pursuit.stuck += 1.0;
        }
        if pursuit.stuck > STUCK {
            pursuit.rejoining = true;
            pursuit.turn = None;
            pursuit.stuck = 0.0;
        }
        (front, driver.rear, steer)
    } else {
        if !backing {
            pursuit.stuck = (pursuit.stuck - FORGET_STUCK * dt).max(0.0);
        }
        (new_front, rear, steer)
    };
    let yaw_rate = -heading.angle_to((front - rear).normalize_or(heading)) / dt.max(1e-6);
    pursuit.loose = Some(front);
    driver.rear = rear;
    let speed = if pursuit.backing > 0.0 {
        -BACK_SPEED
    } else {
        driver.speed
    };
    car.steer = -steer;
    car.rolled += speed * dt;
    car.place(terrain, front, rear, speed, yaw_rate);
}

/// A knock between a car of the traffic and another body (a car of the traffic's, or a
/// player's, which isn't moved): traffic crashes at any knock, police only past
/// `KNOCK_OUT`, else they drive on, slowed by it.
pub(super) fn knock(car: &mut TrafficCar, other: &mut RigidBody, contact: Contact, dt: f32) {
    let impulse = collision::resolve(&mut car.body, Some(other), &[contact], OBSTACLE, dt);
    if car.police && impulse / car.body.mass < KNOCK_OUT {
        let forward = (car.body.rotation * Vec3::NEG_Z).normalize();
        if let Some(driver) = car.driver.as_mut() {
            driver.speed = car.body.velocity.dot(forward).max(0.0);
        }
    } else {
        super::crash(car);
    }
}

/// Who's wanted: where they are, their car (if it's not a ghost) and their realm.
type WantedQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        Option<&'static Visitor>,
        Option<&'static Realm>,
    ),
    With<Wanted>,
>;

/// Keeps as many police driving in each realm as `Traffic::police` asks for, while it
/// has someone wanted: new ones out of sight on the roads 300–500 m from the target,
/// those left far behind (or in a realm that wants none) gone. Each knows its target
/// (the nearest wanted in its realm) for the step.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch(
    mut commands: Commands,
    traffic: Res<Traffic>,
    (network, terrain): (Res<Network>, Res<Terrain>),
    mut spawner: ResMut<Spawner>,
    mut numbers: ResMut<CarNumbers>,
    catalogue: Res<Current>,
    wanted: WantedQuery,
    anchors: Query<(&Transform, Option<&Realm>), With<Anchor>>,
    mut police: Query<(Entity, &mut TrafficCar, Option<&Realm>)>,
) {
    let mut targets: HashMap<Realm, Vec<Target>> = HashMap::new();
    for (transform, visitor, realm) in &wanted {
        // Where the server has their car (else where they said it was: a ghost).
        let (at, velocity, rotation) = visitor.map_or(
            (transform.translation, Vec3::ZERO, transform.rotation),
            |v| (v.body.position, v.body.velocity, v.body.rotation),
        );
        let target = Target {
            at: at.xz(),
            velocity: velocity.xz(),
            forward: (rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::NEG_Y),
        };
        targets.entry(Realm::of(realm)).or_default().push(target);
    }
    let mut around: HashMap<Realm, Vec<Vec2>> = HashMap::new();
    for (transform, realm) in &anchors {
        let entry = around.entry(Realm::of(realm)).or_default();
        entry.push(transform.translation.xz());
    }
    let mut driving: HashMap<Realm, (usize, u32)> = HashMap::new();
    for (entity, mut car, realm) in &mut police {
        if !car.police {
            continue;
        }
        let realm = Realm::of(realm);
        let p = car.body.position.xz();
        let near = (targets.get(&realm).into_iter().flatten())
            .min_by(|a, b| a.at.distance(p).total_cmp(&b.at.distance(p)))
            .copied();
        let reach = if car.driver.is_some() {
            DESPAWN
        } else {
            DESPAWN_CRASHED
        };
        // Without a target (the escort has the robber), they drive on as traffic until
        // they're far from everyone.
        let nearest = (near.map(|t| t.at).into_iter())
            .chain(around.get(&realm).into_iter().flatten().copied())
            .map(|q| q.distance(p))
            .fold(f32::INFINITY, f32::min);
        if !traffic.police.contains_key(&realm) || nearest > reach {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(driver) = car.driver.as_mut()
            && let Some(pursuit) = driver.pursuit.as_mut()
        {
            pursuit.target = near;
            let entry = driving.entry(realm).or_default();
            entry.0 += 1;
            entry.1 = entry.1.max(pursuit.index + 1);
        }
    }
    for (&realm, &wants) in &traffic.police {
        let Some(target) = targets.get(&realm).and_then(|t| t.first()).copied() else {
            continue;
        };
        let (count, next) = driving.get(&realm).copied().unwrap_or_default();
        if count >= wants {
            continue;
        }
        let others = around.get(&realm).map_or(&[][..], |a| &a[..]);
        let free: Vec<usize> = (0..spawner.spots.len())
            .filter(|&i| {
                let p = spawner.spots[i].2;
                let d = p.distance(target.at);
                (SPAWN_RING.0..SPAWN_RING.1).contains(&d)
                    && terrain.inside(p.x, p.y)
                    && others.iter().all(|o| o.distance(p) > SPAWN_RING.0)
            })
            .collect();
        if free.is_empty() {
            continue;
        }
        let pick = (spawner.rng.next() * free.len() as f32) as usize % free.len();
        let (leg, s, _) = spawner.spots[free[pick]];
        let seed = spawner.rng.0;
        let world = (&**catalogue, &*network, &*terrain);
        let mut car = TrafficCar::police(world, livery(&catalogue), leg, s, next, seed);
        car.id = numbers.take();
        commands.spawn((
            Transform::from_translation(car.body.position).with_rotation(car.body.rotation),
            car,
            realm,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Spawn;

    /// A step of the police car alone, chasing `target`.
    fn chase(car: &mut TrafficCar, target: Target, world: (&Network, &Lanes, &Terrain), dt: f32) {
        let (network, lanes, terrain) = world;
        if let Some(pursuit) = car.driver.as_mut().and_then(|d| d.pursuit.as_mut()) {
            pursuit.target = Some(target);
        }
        plan(car, network, lanes, dt);
        let vehicles = [super::super::Vehicle::of(&car.body, &car.hull, None)];
        if car
            .driver
            .as_ref()
            .is_some_and(|d| d.pursuit.as_ref().is_some_and(|p| p.loose.is_some()))
        {
            drive_loose(car, network, lanes, terrain, dt);
        } else {
            super::super::drive(car, 0, &vehicles, network, terrain, dt);
        }
    }

    /// A police car on the roads gets to a car parked about a kilometre away along them.
    #[test]
    fn a_police_car_reaches_a_car_parked_a_kilometre_away() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let started = std::time::Instant::now();
        let lanes = Lanes::new(&network);
        println!("lanes in {:?}", started.elapsed());
        let spawner = Spawner::new(&network);
        let catalogue = crate::catalogue::builtin();
        let (parked, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        // A spot 900–1100 m away in a straight line.
        let &(leg, s, from) = (spawner.spots.iter())
            .find(|spot| {
                (900.0..1100.0).contains(&spot.2.distance(parked))
                    && terrain.inside(spot.2.x, spot.2.y)
            })
            .unwrap();
        let world = (&catalogue, &network, &terrain);
        let mut car = TrafficCar::police(world, livery(&catalogue), leg, s, 0, 7);
        let target = Target {
            at: parked,
            velocity: Vec2::ZERO,
            forward: Vec2::NEG_Y,
        };
        let goal = lanes.nearest(parked, 300.0, None).unwrap();
        let started = std::time::Instant::now();
        let (route, _) = lanes.route(&network, leg, s, (goal.0, goal.1)).unwrap();
        println!(
            "from {from} to {parked}: {} legs, planned in {:?}",
            route.len(),
            started.elapsed()
        );
        let dt = 1.0 / 120.0;
        let length: f32 = route.iter().map(|&leg| network.lane(leg).length()).sum();
        println!("the way is {length:.0} m");
        let mut reached = None;
        let (mut fastest, mut loose_at) = (0.0f32, None);
        for step in 0..180 * 120 {
            chase(&mut car, target, (&network, &lanes, &terrain), dt);
            let driver = car.driver.as_ref().expect("crashed");
            fastest = fastest.max(driver.speed);
            if loose_at.is_none() && driver.pursuit.as_ref().unwrap().loose.is_some() {
                loose_at = Some((step as f32 * dt, car.body.position.xz().distance(parked)));
            }
            if step % (10 * 120) == 0 {
                println!(
                    "{:.0} s: {:.0} km/h, {:.0} m to go",
                    step as f32 * dt,
                    driver.speed * 3.6,
                    car.body.position.xz().distance(parked)
                );
            }
            if car.body.position.xz().distance(parked) < 8.0 {
                reached = Some(step as f32 * dt);
                break;
            }
        }
        println!(
            "reached in {reached:?} s, fastest {:.0} km/h, off the road at {loose_at:?}",
            fastest * 3.6
        );
        assert!(
            reached.is_some_and(|t| t < 120.0),
            "ended at {}",
            car.body.position.xz()
        );
    }

    /// Police come to a realm that wants them and has someone wanted, out of sight
    /// around the target, none to the normal world; they go when the realm wants none.
    #[test]
    fn police_come_to_whoever_is_wanted_in_their_realm() {
        use super::super::TrafficPlugin;
        let terrain = Terrain::baked();
        let (spawn, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(terrain)
            .add_plugins(TrafficPlugin);
        let heist = Realm(5);
        {
            let mut traffic = app.world_mut().resource_mut::<Traffic>();
            traffic.realms.insert(heist, 0);
            traffic.police.insert(heist, 2);
        }
        let at = Transform::from_xyz(spawn.x, 0.0, spawn.y);
        app.world_mut().spawn((at, Anchor, Wanted, heist));
        // Someone in the normal world, wanted there too: no police come to them.
        app.world_mut().spawn((at, Anchor, Wanted));
        for _ in 0..10 {
            app.update();
        }
        let police = |app: &mut App| -> Vec<(Realm, f32)> {
            let mut cars = app.world_mut().query::<(&TrafficCar, Option<&Realm>)>();
            (cars.iter(app.world()))
                .filter(|(car, _)| car.police)
                .map(|(car, realm)| (Realm::of(realm), car.body.position.xz().distance(spawn)))
                .collect()
        };
        let there = police(&mut app);
        println!("{there:?}");
        assert_eq!(there.len(), 2);
        assert!(
            there
                .iter()
                .all(|&(realm, d)| realm == heist && (300.0..500.0).contains(&d))
        );
        app.world_mut()
            .resource_mut::<Traffic>()
            .police
            .remove(&heist);
        app.update();
        app.update();
        assert_eq!(police(&mut app), []);
    }

    /// A light knock slows a police car; a hard one ends its drive.
    #[test]
    fn a_police_car_takes_a_light_knock_but_not_a_hard_one() {
        let terrain = Terrain::baked();
        let network = Network::new(&terrain);
        let spawner = Spawner::new(&network);
        let catalogue = crate::catalogue::builtin();
        let world = (&catalogue, &network, &terrain);
        let &(leg, s, _) = spawner
            .spots
            .iter()
            .find(|spot| terrain.inside(spot.2.x, spot.2.y))
            .unwrap();
        let knocked = |closing: f32| {
            let mut car = TrafficCar::police(world, livery(&catalogue), leg, s, 0, 7);
            car.driver.as_mut().unwrap().speed = 20.0;
            let forward = (car.body.rotation * Vec3::NEG_Z).normalize();
            car.body.velocity = forward * 20.0;
            // Another car of its mass just ahead, overlapping it a little, going slower.
            let mut other = car.body.clone();
            other.position += forward * (2.0 * car.hull.half.z - 0.05);
            other.velocity = forward * (20.0 - closing);
            let a = car.hull.placed(car.body.position, car.body.rotation);
            let b = car.hull.placed(other.position, other.rotation);
            let contact = a.contact(&b).expect("they overlap");
            knock(&mut car, &mut other, contact, 1.0 / 120.0);
            car
        };
        let light = knocked(2.0);
        let speed = light.driver.as_ref().map(|d| d.speed);
        println!("after a light knock: {speed:?} m/s");
        assert!(speed.is_some_and(|v| v < 20.0), "slowed, driving on");
        let hard = knocked(25.0);
        assert!(hard.driver.is_none(), "a hard knock ends the drive");
    }
}
