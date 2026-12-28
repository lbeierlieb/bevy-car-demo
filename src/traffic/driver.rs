//! A driver at work: planning its route (`Driver::plan`), what's ahead in its way (`ahead`)
//! and its step (`drive`): choosing a speed and moving along its path.

use super::*;
use crate::maths;

impl Driver {
    /// Where its front axle is on `path` (beside it, passing or in another lane), and the
    /// path's direction there. Beside the path it's off square to the path's smoothed
    /// direction (`Path::across`): square to its segments, it jumped back or on at each
    /// kink by the offset times the kink's angle (a fifth of a metre in a step where a
    /// merge lane's taper meets the next leg).
    pub(super) fn front(&self, path: &Path) -> (Vec2, Vec2) {
        let (point, direction) = path.point(self.along);
        let offset = self.overtake.map_or(0.0, |o| o.offset)
            + self
                .lanes
                .map_or(0.0, |l| l.offset(path.beside(self.along)));
        if offset == 0.0 {
            return (point, direction);
        }
        (
            point + overtaking::left(path.across(self.along)) * offset,
            direction,
        )
    }

    /// The ways it may go on from `leg`: the legal ones, a lorry's only along carriageways
    /// (it never leaves the motorway), a tractor's never onto the motorway.
    pub(super) fn ways(&self, network: &Network, leg: Leg) -> Vec<Leg> {
        (network.next(leg))
            .filter(|way| {
                let edge = &network.edges[way.edge as usize];
                match self.kind {
                    Kind::Car => true,
                    Kind::Lorry => edge.carriageway,
                    Kind::Tractor => tractor::may_drive(edge),
                }
            })
            .collect()
    }

    /// Whether its route ends after `leg`: nowhere to go on and no turning back (a one-way
    /// road's dead end at the map's edge, a lorry's carriageway's end).
    pub(super) fn ends_after(&self, network: &Network, leg: Leg) -> bool {
        self.ways(network, leg).is_empty()
            && (self.kind == Kind::Lorry || network.turn_back(leg).is_none())
    }

    /// The leg it came along and the lane it took there, while that has it merge (`came`,
    /// for `choices`): once it's out of the merge lane (in a carriageway's lane 0 or
    /// more) none, so its path is the through lane's from the next leg on, not the merge
    /// lane's on to where that closes (over a short taper the path's kink threw a car
    /// offset from it sideways and turned it in jumps).
    fn merging_from(&self) -> Option<(Leg, LaneChoice)> {
        self.came.filter(|_| self.lanes.is_none_or(|l| l.lane < 0))
    }

    /// Plans the route at least `LOOKAHEAD` past the front axle, and past the last leg
    /// with turn lanes by `SIGNAL_CHORD` (so which lane it takes there is settled,
    /// `choices`): at each junction a way at random, wide roads more likely, turning
    /// round at dead ends (the route ends at a one-way road's, and a lorry's where the
    /// carriageways end). Whether it planned more.
    pub(super) fn plan(&mut self, network: &Network) -> bool {
        let mut planned = false;
        let mut ahead = -self.start - self.along;
        for &leg in &self.route {
            ahead += network.lane(leg).length();
        }
        let unsettled = |route: &VecDeque<Leg>| {
            let mut after = 0.0;
            for &leg in route.iter().rev() {
                if after >= SIGNAL_CHORD {
                    return false;
                }
                if network.has_turn_lanes(leg) {
                    return true;
                }
                after += network.lane(leg).length();
            }
            false
        };
        while ahead < LOOKAHEAD || (unsettled(&self.route) && self.route.len() < 64) {
            let last = *self.route.back().unwrap();
            let ways = self.ways(network, last);
            let next = if ways.is_empty() {
                match network.turn_back(last).filter(|_| self.kind != Kind::Lorry) {
                    Some(back) => back,
                    None => break,
                }
            } else {
                let weights = ways
                    .iter()
                    .map(|way| maths::powi(network.edges[way.edge as usize].width, 2));
                ways[self.rng.pick(weights)]
            };
            ahead += network.lane(next).length();
            self.route.push_back(next);
            planned = true;
        }
        planned
    }
}

/// One coming the other way is taken to brake this hard for what's on its way (m/s²).
const COMES_ON: f32 = 5.0;

/// The nearest thing ahead of `vehicles[me]` reaching into its way along `path` (from its
/// front axle `along` it; `offset` left of it, passing) within `range`: which, its gap
/// (from the front bumper, the front axle `wheelbase` / 2 ahead of the middle, to its back)
/// and its speed along the way. A car coming the other way only counts once it's on the
/// way (its middle within `ONCOMING`), and, one of the two out passing, to where
/// it can stop (`COMES_ON`): both would brake for the other as if it stood where it is,
/// and meet; one changing lanes on the motorway counts where it
/// moves to too (`Vehicle::changing`): it moves over over a few seconds, and the one it
/// moves in front of let it in only once it had crept into its way.
pub(super) fn ahead(
    path: &Path,
    along: f32,
    (vehicles, me): (&[Vehicle], usize),
    wheelbase: f32,
    offset: impl Fn(usize) -> f32,
    range: f32,
) -> Option<(usize, f32, f32)> {
    let mine = &vehicles[me];
    let first = path.at.partition_point(|&a| a <= along);
    let mut leader: Option<(usize, f32, f32)> = None;
    for (j, other) in vehicles.iter().enumerate() {
        if j == me
            || other.realm != mine.realm
            || other.at.distance_squared(mine.at) > maths::powi(range + 10.0, 2)
        {
            continue;
        }
        // At most this far from the way (and where it moves to, from it), it's on it.
        let widest = ONCOMING.max(mine.half_width + other.half_length + other.half_width + IN_LANE)
            + other.changing.abs();
        for k in first.saturating_sub(1)..path.points.len().saturating_sub(1) {
            let start = path.at[k] - along;
            if start > range {
                break;
            }
            // (Most pieces of the path are far from it: no more work for those.)
            let offset = offset(k);
            let near = widest + offset.abs() + path.at[k + 1] - path.at[k] + 0.1;
            if path.points[k].distance_squared(other.at) > near * near {
                continue;
            }
            let d = path.points[k + 1] - path.points[k];
            let direction = d.normalize_or_zero();
            let a = path.points[k] + overtaking::left(direction) * offset;
            // How far it reaches across the way; a car coming the other way only counts
            // once it's on it.
            let across = other.half_length * other.forward.perp_dot(direction).abs()
                + other.half_width * other.forward.dot(direction).abs();
            let coming = other.velocity.dot(direction) < -1.0;
            let width = if coming {
                ONCOMING
            } else {
                mine.half_width + across + IN_LANE
            };
            let within = |p: Vec2| {
                let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                (p.distance_squared(a + d * t) <= width * width && other.on(path.height_at(k, t)))
                    .then_some(t)
            };
            // One moving over into the way counts by where it moves to too.
            let to = other.at + overtaking::left(other.forward) * other.changing;
            let Some(t) = within(other.at).or_else(|| within(to).filter(|_| other.changing != 0.0))
            else {
                continue;
            };
            let to = start + t * (path.at[k + 1] - path.at[k]);
            let on = if mine.passing || other.passing {
                other.velocity.dot(direction).min(0.0)
            } else {
                0.0
            };
            let stops = on * on / (2.0 * COMES_ON);
            let gap = to - other.half_length - (mine.half_length - wheelbase / 2.0) - stops;
            if to > -0.5 * mine.half_length && leader.is_none_or(|(_, g, _)| gap < g) {
                leader = Some((j, gap, other.velocity.dot(direction).max(0.0)));
            }
            break;
        }
    }
    leader
}

/// A driver's step: plan, choose a speed, move along the path.
pub(super) fn drive(
    car: &mut TrafficCar,
    me: usize,
    vehicles: &[Vehicle],
    network: &Network,
    terrain: &Terrain,
    dt: f32,
) {
    if let Some(driver) = car.driver.as_mut()
        && driver.overtake.is_some_and(|o| o.backing.is_some())
    {
        driver.honker.step(dt);
        backing::back_up(car, me, vehicles, terrain, dt);
        return;
    }
    let wheelbase = car.wheels.wheelbase;
    let hull = car.hull;
    let mass = car.body.mass;
    // The sine of the slope it's on.
    let grade = (car.body.rotation * Vec3::NEG_Z).y;
    let level = car.body.position.y;
    let Some(driver) = car.driver.as_mut() else {
        return;
    };
    driver.honker.step(dt);
    let mut path = std::mem::take(&mut driver.path);
    if driver.plan(network) || path.points.is_empty() {
        path.build(network, &driver.route, driver.start, driver.merging_from());
    }
    // Past the corner into the next leg, that leg is the one it's on.
    while let Some(seam) = path.seam.filter(|&seam| driver.along >= seam) {
        let leg = driver.route.pop_front().unwrap();
        driver.came = Some((leg, path.choices[0]));
        driver.start = corner(network, leg, driver.route[0]);
        driver.along -= seam;
        for c in &mut driver.crossings {
            c.entry -= seam;
        }
        driver.indicators = None;
        driver.plan(network);
        path.build(network, &driver.route, driver.start, driver.merging_from());
    }

    // At the end of a route that ends (a one-way road's dead end, a lorry's last
    // carriageway): gone.
    if driver.along >= path.length()
        && driver.route.len() == 1
        && driver.ends_after(network, driver.route[0])
    {
        car.driver = None;
        car.gone = true;
        return;
    }

    // On a carriageway it's in a lane: the one its path is in when it comes on (the merge
    // lane off a ramp); off one, none.
    let choice = path.choices.first().copied().unwrap_or_default();
    if !network.edges[driver.route[0].edge as usize].carriageway {
        driver.lanes = None;
    } else if let Some(lanes) = driver.lanes.as_mut() {
        // Out of a merge lane that closed: in the through lane.
        if lanes.lane < 0 && lanes.change.is_none() && choice != LaneChoice::Right {
            lanes.lane = 0;
        }
    } else {
        let lane = if choice == LaneChoice::Right { -1 } else { 0 };
        driver.lanes = Some(motorway::Lanes::new(lane));
    }
    driver.joining = slip(network, driver.route[0])
        && (driver.route.get(1)).is_some_and(|&next| network.edges[next.edge as usize].carriageway);

    // The narrow part ahead.
    let overhang = vehicles[me].half_length - wheelbase / 2.0;
    driver.narrow = approaching(network, driver, &path, overhang, driver.narrow);
    // The junctions ahead, and where it gives way.
    let mut crossings = std::mem::take(&mut driver.crossings);
    crossings_ahead(network, &driver.route, &path, driver.along, &mut crossings);
    driver.crossings = crossings;
    driver.give = yielding(network, driver, overhang);

    // The fastest it can go here and still slow down in time for every bend and limit
    // ahead.
    let along = driver.along;
    let first = path.at.partition_point(|&a| a <= along);
    let temper = driver.temper;
    // Out of the merge or exit lane its path is in: the bends of the lane it's in.
    let bends = match driver.lanes {
        Some(l) if l.lane >= 0 => &path.kept,
        _ => &path.bends,
    };
    // Passing (not at a walk) up to `overtaking::PASS_SHARE` of the limit, easing back
    // to its own share after; what it would go passing, to decide whether to.
    if driver.overtake.is_some_and(|o| !o.slow) {
        driver.boost = (overtaking::PASS_SHARE - temper.speed).max(0.0);
    } else {
        driver.boost = (driver.boost - overtaking::SETTLE * dt).max(0.0);
    }
    let shares = [
        temper.speed + driver.boost,
        temper.speed.max(overtaking::PASS_SHARE),
    ];
    let mut allowed = shares.map(|share| share * path.limits[first.saturating_sub(1)]);
    for k in first..path.points.len() {
        let d = path.at[k] - along;
        if d > LOOKAHEAD {
            break;
        }
        for (allowed, share) in allowed.iter_mut().zip(shares) {
            let v = (share * path.limits[k]).min(temper.bend(bends[k]));
            *allowed = allowed.min((v * v + 2.0 * temper.braking * d).sqrt());
        }
    }
    // (A lorry or tractor no faster than it goes whatever the limit.)
    let [allowed, passing] = allowed.map(|allowed| allowed.min(temper.top));
    // On a carriageway: keeping its lane or changing; merging, where it waits if it must.
    let was = driver.lanes.map(|l| l.lane);
    let merge_line = motorway::lanes(
        network,
        driver,
        &path,
        (vehicles, me),
        wheelbase,
        allowed,
        dt,
    );
    // Setting off out of the merge lane (still open there): its path is the through lane
    // from here on (`merging_from`), the same place at the change's start.
    if was.is_some_and(|l| l < 0) && driver.lanes.is_some_and(|l| l.lane >= 0) {
        let (at, _) = path.point(driver.along);
        path.build(network, &driver.route, driver.start, driver.merging_from());
        let first = path.at.partition_point(|&a| a <= driver.along - 5.0);
        let last = path.at.partition_point(|&a| a <= driver.along + 5.0);
        driver.along = (first.saturating_sub(1)..last.min(path.points.len().saturating_sub(1)))
            .map(|k| {
                let (a, b) = (path.points[k], path.points[k + 1]);
                let d = b - a;
                let t = ((at - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
                (
                    at.distance(a + d * t),
                    path.at[k] + t * (path.at[k + 1] - path.at[k]),
                )
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(driver.along, |(_, along)| along);
    }
    // Up a ramp onto a carriageway with no merge lane mapped: giving way at the join.
    let join_line = motorway::join(
        network,
        driver,
        &path,
        (vehicles, me),
        wheelbase,
        allowed,
        dt,
    );
    // In the right-hand lane coming up to a car broken down on the shoulder: no faster
    // than `breakdown::PASS` beside it (one that may moves left for it: `motorway::lanes`).
    let allowed = match driver.lanes {
        Some(l) if l.lane <= 0 => {
            let (point, direction) = path.point(along);
            breakdown::ahead(vehicles, me, (&path, along), (point, direction)).map_or(
                allowed,
                |x| {
                    let slow = breakdown::PASS * breakdown::PASS;
                    allowed.min((slow + 2.0 * temper.braking * x.max(0.0)).sqrt())
                },
            )
        }
        _ => allowed,
    };
    // On a carriageway it looks as far as it goes in `FOLLOW_TIME` too: at 170 km/h it
    // saw a car going 40 only 100 m ahead and braked hard for it.
    let range = if driver.lanes.is_some() {
        FOLLOW_RANGE.max(driver.speed * FOLLOW_TIME)
    } else {
        FOLLOW_RANGE
    };
    let follow = |offset: &dyn Fn(usize) -> f32| {
        ahead(&path, along, (vehicles, me), wheelbase, offset, range)
    };
    // Passing something: on a line beside the path.
    let offset = driver.overtake.map_or(0.0, |o| o.offset);
    let leader = match driver.lanes {
        // On a carriageway: along its lane, or the line its change will take it along,
        // and in the lane it leaves until it's clear of it.
        Some(lanes) => {
            let mut leader = follow(&|k| lanes.ahead(&path, k, along));
            if let Some(from) = lanes.leaving(path.beside(along).0)
                && let Some(other) = follow(&|k| motorway::lane_offset(&path, from, k))
                && leader.is_none_or(|(_, g, _)| other.1 < g)
            {
                leader = Some(other);
            }
            leader
        }
        None => ahead(
            &path,
            along,
            (vehicles, me),
            wheelbase,
            |_| offset,
            FOLLOW_RANGE,
        ),
    };
    let pace = overtaking::Pace {
        own: allowed,
        passing,
        pull: driver
            .shifter
            .floored_acceleration(mass, driver.speed, grade),
        level,
    };
    let cap = overtaking::overtaking(
        (network, terrain),
        driver,
        &path,
        vehicles,
        me,
        leader,
        pace,
        dt,
    );
    let allowed = cap.map_or(allowed, |cap| allowed.min(cap));
    // Passing: along the line it's moving over on.
    let leader = match driver.overtake {
        Some(o) => ahead(
            &path,
            along,
            (vehicles, me),
            wheelbase,
            |k| o.ahead(path.at[k] - along),
            FOLLOW_RANGE,
        ),
        None => leader,
    };
    let in_front = leader;
    // The car it follows (which, how fast), for honking at.
    let car_ahead = leader.map(|(j, _, speed)| (j, speed));
    let mut leader = leader.map(|(_, gap, speed)| (gap, speed));
    // No passing on the right (above `motorway::V_CRIT`): one slower in the lane to the
    // left is kept a distance to as a leader.
    let v = driver.speed;
    let left_leader = (driver.lanes)
        .filter(|l| l.lane >= 0 && v > motorway::V_CRIT)
        .filter(|l| l.lane < path.beside(along).0.left as i8)
        .and_then(|l| follow(&|k| motorway::lane_offset(&path, l.lane + 1, k)))
        .filter(|&(_, _, speed)| speed < v)
        .map(|(_, gap, speed)| (gap, speed));
    // Held at a narrow part's waiting line: as for a car standing with its back there.
    // Or where it gives way at a junction.
    // Or before a level crossing the train is on or coming to, or without room past it
    // (where it would stop: the car ahead or a line it's held at, but a stop's, where it
    // must stand first).
    let held = [
        driver.narrow.filter(|a| a.held).map(|a| a.to_line),
        (driver.give)
            .filter(|g| {
                let junction = &network.junctions.list[g.junction as usize];
                let rule = junction.entrances[junction.turns[g.turn].entrance].rule;
                let stop = junction.lights.is_none() && rule == junctions::Rule::Stop;
                g.held && (g.stood || !stop)
            })
            .map(|g| g.to_line),
    ];
    let room = driver.no_room_past_rails(
        (network, &path),
        (overhang, 2.0 * vehicles[me].half_length),
        leader,
        &held.into_iter().flatten().collect::<Vec<_>>(),
    );
    let lines = [
        driver.narrow.filter(|a| a.held).map(|a| a.to_line),
        driver.give.filter(|g| g.held).map(|g| g.to_line),
        merge_line,
        join_line,
        driver.train,
        room,
    ];
    let mut by_line = false;
    for to_line in lines.into_iter().flatten() {
        let gap = to_line + STANDSTILL_GAP;
        if leader.is_none_or(|(g, _)| gap < g) {
            leader = Some((gap, 0.0));
            by_line = true;
        }
    }
    // Behind something standing it might go round (not queued: a player's car, a wreck),
    // it stops with room to pull out.
    if let Some((gap, speed)) = leader.as_mut()
        && let Some((j, _)) = car_ahead
        && !by_line
        && driver.overtake.is_none()
        && *speed < CRAWLING
        && !vehicles[j].queued
        && !vehicles[j].passing
        && overtaking::may_go_round(network, driver, *gap)
    {
        *gap -= overtaking::ROUND_GAP - STANDSTILL_GAP;
    }
    // One out passing, standing face to face with it or backing up: it leaves that one
    // room to get back in (`backing`).
    if let Some((gap, _)) = leader.as_mut()
        && let Some((j, _)) = car_ahead
        && !by_line
        && driver.overtake.is_none()
        && vehicles[j].passing
        && vehicles[j].velocity.length() < overtaking::FACING
        && vehicles[j].forward.dot(vehicles[me].forward) < 0.0
    {
        *gap -= overtaking::FACE_GAP - STANDSTILL_GAP;
    }

    // The intelligent driver model. Up a ramp and merging onto the motorway it floors it
    // (to the bends' pace), and pulling
    // out to pass (not at a walk) until it pulls back in.
    let merging = driver.joining || driver.lanes.is_some_and(|l| l.merging);
    let pulling = driver.overtake.is_some_and(|o| !o.slow && !o.back);
    driver.shifter.floored = merging || pulling;
    let mut temper = temper;
    if merging {
        temper.acceleration = temper.acceleration.max(MERGE_ACCELERATION);
    }
    let pull = if pulling {
        PASS_ACCELERATION
    } else {
        temper.acceleration
    };
    let mut acceleration = pull * (1.0 - maths::powi(v / allowed.max(0.1), 4));
    // Over what's allowed, it brakes enough to get back to it quickly.
    if v > allowed {
        acceleration = acceleration.min((allowed - v) / TRACKING);
    }
    driver.blocked = false;
    let mut behind = 0.0f32;
    if let Some((gap, speed)) = leader {
        let wanted = temper.wanted_gap(v, speed);
        behind = temper.acceleration * maths::powi(wanted / gap.max(0.1), 2);
        driver.blocked = gap < wanted + QUEUED;
    }
    if let Some((gap, speed)) = left_leader {
        let wanted = temper.wanted_gap(v, speed);
        behind = behind.max(temper.acceleration * maths::powi(wanted / gap.max(0.1), 2));
    }
    acceleration -= behind;
    // No more than the engine gives in the gear it's in.
    let wanted = acceleration;
    // Made to brake hard for a car, to stand behind one standing for no reason it sees
    // (not queued itself: a player's, a wreck), or held at a give-way line: it may honk.
    let car_ahead = car_ahead.filter(|_| !by_line);
    // Braking hard from speed on the motorway for a slow car ahead in its lane (not one
    // merging or moving over in front of it): the hazards.
    driver.hazards.step(
        driver.lanes.is_some(),
        (v, wanted),
        car_ahead
            .filter(|&(j, _)| !vehicles[j].merging && vehicles[j].changing == 0.0)
            .map(|(_, speed)| speed),
        &temper,
        dt,
    );
    let behind_standing = v < STANDING
        && driver.blocked
        && car_ahead.is_some_and(|(j, speed)| speed < CRAWLING && !vehicles[j].queued);
    // (Tractors never honk.)
    if driver.kind.honks() {
        driver.honker.notice(
            &temper,
            (wanted, car_ahead.is_some() || left_leader.is_some()),
            behind_standing,
            driver.give.filter(|g| g.held).map(|g| g.waited),
            v > CRAWLING,
            dt,
        );
    }
    let acceleration = acceleration.min(driver.shifter.most_acceleration(mass, v, grade));
    driver.speed = (v + acceleration.max(-HARDEST_BRAKING) * dt).max(0.0);
    let acceleration = (driver.speed - v) / dt.max(1e-6);
    driver.braking = if driver.speed < STANDING {
        wanted <= 0.0
    } else {
        (driver.shifter).brakes(mass, driver.speed, acceleration, grade)
    };
    (driver.shifter).step(mass, driver.speed, (acceleration, wanted), grade, dt);
    // (Which way it pointed after the last step: the yaw rate is all it turned since,
    // which players' games carry it on with between states.)
    let old = (car.body.rotation * Vec3::NEG_Z)
        .xz()
        .normalize_or(Vec2::NEG_Y);
    driver.along += driver.speed * dt;
    if let Some(o) = driver.overtake.as_mut() {
        o.advance(driver.speed * dt, driver.speed < CRAWLING, dt);
    }
    if let Some(lanes) = driver.lanes.as_mut() {
        lanes.advance(driver.speed * dt, driver.speed < CRAWLING, dt);
    }

    // The front axle on the path (or beside it, passing), the rear dragged after it.
    let (front, direction) = driver.front(&path);
    let rear = front - (front - driver.rear).normalize_or(-direction) * wheelbase;
    let heading = (front - rear).normalize_or(direction);
    driver.rear = rear;
    let yaw_rate = -old.angle_to(heading) / dt.max(1e-6);
    let steer = heading.angle_to(direction);
    // Signalling the turn ahead from a few seconds before it (slowing down for it doesn't
    // switch it off again) until through it.
    let lead = (SIGNAL_TIME * driver.speed).max(SIGNAL_LEAD);
    if driver.indicators.is_none()
        && let Some(seam) = path.seam
        && seam - driver.along <= lead
    {
        let (leg, next) = (driver.route[0], driver.route[1]);
        driver.indicators = Some(signal(network, &path, heading, leg, next));
    }
    let speed = driver.speed;
    let rear = driver.rear;
    // Standing out passing with no way on: how it gets back in.
    let others = (vehicles, me);
    let hull = (hull, wheelbase);
    backing::look(network, driver, &mut path, hull, others, in_front, dt);
    driver.path = path;
    car.steer = -steer;
    car.rolled += speed * dt;
    car.place(terrain, front, rear, speed, yaw_rate);
}
