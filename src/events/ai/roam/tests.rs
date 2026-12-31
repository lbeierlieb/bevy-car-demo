//! Tours along the map's roads: random places one after the other, new ones at any moment,
//! starts from odd places, in Infected's fence and seven at once.

use std::time::{Duration, Instant};

use super::super::tests::with_obstacles;
use super::*;
use crate::car::CarSetup;
use crate::physics::collision::Obstacles;
use crate::terrain::Terrain;

/// Random numbers, the same for a seed.
pub(in super::super) struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.roll() * n as f32) as usize).min(n - 1)
    }
}

/// The map with obstacles and its roads, made once for all tests.
pub(in super::super) fn gerach() -> (Terrain, Arc<Net>) {
    static NET: std::sync::OnceLock<Arc<Net>> = std::sync::OnceLock::new();
    let terrain = with_obstacles();
    let net = NET
        .get_or_init(|| Arc::new(Net::new(&terrain, Default::default(), None)))
        .clone();
    (terrain, net)
}

/// Infected's area in Gerach: the map with its fence standing on it, and the roads inside.
pub(in super::super) fn village() -> (Terrain, Arc<Net>) {
    static NET: std::sync::OnceLock<(Terrain, Arc<Net>)> = std::sync::OnceLock::new();
    NET.get_or_init(|| {
        let terrain = with_obstacles();
        let mut events = crate::events::parse(crate::events::LIST).unwrap();
        events.retain(|event| event.area.is_some());
        crate::events::resolve(&mut events, &terrain).unwrap();
        let area = events[0].area.clone().unwrap();
        let fence = Arc::new(crate::events::race::barrier_obstacles(
            &area.fence,
            &terrain,
        ));
        let inside = |p: Vec2| area.contains(p);
        let net = Arc::new(Net::new(&terrain, fence.clone(), Some(&inside)));
        let mut boxes: Vec<_> = (terrain.obstacles.keyed().into_iter())
            .map(|(key, b)| (key, *b))
            .collect();
        boxes.extend((fence.boxes.iter().enumerate()).map(|(k, b)| ((u8::MAX, k as u32, 0), *b)));
        let mut among = terrain.clone();
        among.obstacles = Obstacles::tiled(vec![Arc::new(crate::physics::collision::Tile::new(
            boxes, 8.0,
        ))]);
        (among, net)
    })
    .clone()
}

struct Roamer {
    name: String,
    car: Car,
    driver: Driver,
    /// Steps it touched something in (after the first second: it may be put against it), where
    /// first; and how long it's stood, at most, and where.
    touched: u32,
    touched_at: Option<(Vec2, f32)>,
    /// Each run of touches: where.
    touches: Vec<Vec2>,
    last_touch: f32,
    standing: f32,
    stood: (f32, Vec2),
    stuck_at: Vec<Vec2>,
    wrong_way: f32,
    /// How it came to where it is, for `ROAM_DUMP` (prints it at each touch and as it's stuck).
    recent: std::collections::VecDeque<String>,
}

impl Roamer {
    fn new(
        terrain: &Terrain,
        net: &Arc<Net>,
        desk: &Desk,
        trim: &str,
        (at, yaw): (Vec2, f32),
    ) -> Self {
        Self::of(
            terrain,
            net,
            desk,
            trim,
            CarSetup::named(trim),
            (at, yaw),
            None,
        )
    }

    fn of(
        terrain: &Terrain,
        net: &Arc<Net>,
        desk: &Desk,
        name: &str,
        setup: CarSetup,
        (at, yaw): (Vec2, f32),
        climate: Option<crate::weather::Climate>,
    ) -> Self {
        let mut car = Car::spawn_at(setup, terrain, at.x, at.y, yaw);
        if let Some(climate) = climate {
            car.into_climate(climate, true);
        }
        car.parking_brake = false;
        Self {
            name: name.into(),
            car,
            driver: Driver::new(net.clone(), desk.clone(), 0.96),
            touched: 0,
            touched_at: None,
            touches: Vec::new(),
            last_touch: -10.0,
            standing: 0.0,
            stood: (0.0, Vec2::ZERO),
            stuck_at: Vec::new(),
            wrong_way: 0.0,
            recent: default(),
        }
    }

    fn at(&self) -> Vec2 {
        self.car.body.position.xz()
    }

    /// What went wrong: touches, being stuck, standing longer than `stands` (s), the wrong way.
    fn trouble(&self, stands: f32) -> Option<String> {
        let clean = self.touches.is_empty()
            && self.stuck_at.is_empty()
            && self.stood.0 < stands
            && self.wrong_way == 0.0;
        (!clean).then(|| {
            format!(
                "{}: touched {} steps at {:.0?}, stuck at {:.0?}, stood {:.0} s at most at {:.0}, the wrong way {:.1} s",
                self.name, self.touched, self.touches, self.stuck_at, self.stood.0, self.stood.1, self.wrong_way
            )
        })
    }
}

/// What thinking cost: the worst step, all of them, how many.
#[derive(Default, Debug)]
struct Cost {
    worst: Duration,
    sum: Duration,
    steps: u32,
    each: Vec<Duration>,
}

/// One step of all, as the server does it: they think, are stepped, and meet.
fn step(terrain: &Terrain, all: &mut [Roamer], time: f32, cost: &mut Cost) -> u32 {
    let others: Vec<Other> = (all.iter())
        .map(|r| Other::of(&r.car.body, &r.car.setup.hull))
        .collect();
    let mut near = Vec::new();
    let mut inputs = Vec::new();
    let mut thought = Duration::ZERO;
    for (i, roamer) in all.iter_mut().enumerate() {
        near.clear();
        let at = roamer.at();
        near.extend((others.iter().enumerate()).filter_map(|(j, other)| {
            (j != i && other.at.distance(at) < super::super::SEE).then_some(*other)
        }));
        let sense = Sense {
            others: &near,
            traffic: &[],
            resets: false,
            taken: false,
            now: 0.0,
            terrain: None,
        };
        let started = Instant::now();
        inputs.push(roamer.driver.drive(&mut roamer.car, &sense));
        thought += started.elapsed();
    }
    cost.worst = cost.worst.max(thought);
    cost.sum += thought;
    cost.steps += 1;
    cost.each.push(thought);
    for (roamer, input) in all.iter_mut().zip(&inputs) {
        roamer.car.drive(input, STEP);
        crate::sim::step_car_in(&mut roamer.car, terrain, None, crate::sim::Air::CLEAR, STEP);
    }
    let mut met = 0;
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            let (a, b) = all.split_at_mut(j);
            met += u32::from(crate::sim::collide_cars(&mut a[i].car, &mut b[0].car, STEP));
        }
    }
    let mut contacts = Vec::new();
    let dump = std::env::var("ROAM_DUMP").is_ok();
    for roamer in all.iter_mut() {
        let p = roamer.car.body.position;
        assert!(p.is_finite(), "{}: the simulation blew up", roamer.name);
        if dump && ((time / STEP).round() as u32).is_multiple_of(24) {
            let state = state_of(roamer, time);
            roamer.recent.push_back(state);
            if roamer.recent.len() > 25 {
                roamer.recent.pop_front();
            }
        }
        contacts.clear();
        let hull = (roamer.car.setup.hull).placed(p, roamer.car.body.rotation);
        terrain.obstacles.contacts(&hull, &mut contacts);
        if !contacts.is_empty() && time > 1.0 {
            roamer.touched += 1;
            roamer.touched_at.get_or_insert((p.xz(), time));
            if time - roamer.last_touch > 1.0 {
                roamer.touches.push(p.xz());
                if dump {
                    dumped(terrain, roamer, "touches");
                }
            }
            roamer.last_touch = time;
        }
        if roamer.driver.stuck as usize > roamer.stuck_at.len() {
            roamer.stuck_at.push(p.xz());
            if dump {
                dumped(terrain, roamer, "is stuck");
            }
        }
        if roamer.car.body.velocity.length() < 0.5 && !roamer.driver.arrived() {
            roamer.standing += STEP;
            if dump && (roamer.standing / STEP).round() as u32 == 1200 {
                dumped(terrain, roamer, "stands and stands");
            }
            if roamer.standing > roamer.stood.0 {
                roamer.stood = (roamer.standing, p.xz());
            }
        } else {
            roamer.standing = 0.0;
        }
        if let Some((leg, _)) = roamer.driver.on()
            && roamer.driver.net.wrong_way(leg)
        {
            roamer.wrong_way += STEP;
        }
    }
    met
}

/// A random place on the roads one gets to and away from, that `keep` says.
pub(in super::super) fn place(
    net: &Net,
    dice: &mut Dice,
    keep: impl Fn(OnRoad, &crate::terrain::Road) -> bool,
) -> OnRoad {
    for _ in 0..5_000_000 {
        let stretch = dice.below(net.graph.stretches.len()) as u32;
        let length = net.graph.stretches[stretch as usize].length();
        // (The longer ones as much more often.)
        if dice.roll() * 400.0 > length {
            continue;
        }
        let on = OnRoad {
            stretch,
            s: dice.roll() * length,
        };
        let road = &net.terrain.roads[net.graph.stretches[stretch as usize].road as usize];
        if net.core(stretch) && keep(on, road) {
            return on;
        }
    }
    panic!("no such place");
}

/// On the road at `on`, facing along it (against it, `back`).
fn standing_at(net: &Net, on: OnRoad, back: bool) -> (Vec2, f32) {
    let way = net.graph.stretches[on.stretch as usize].way(on.s);
    let way = if back { -way } else { way };
    (net.point(on), maths::atan2(-way.x, -way.y))
}

/// Drives `all` until `done`, or for `most` seconds; how long it took.
fn drive(
    terrain: &Terrain,
    all: &mut [Roamer],
    most: f32,
    cost: &mut Cost,
    mut each: impl FnMut(f32, &mut [Roamer]) -> bool,
) -> f32 {
    let mut time = 0.0;
    let trace = std::env::var("ROAM_TRACE").ok().map(|span| {
        let span: Vec<f32> = span.split(',').map(|v| v.parse().unwrap()).collect();
        (span[0], span[1])
    });
    let mut steps = 0u32;
    while time < most {
        if each(time, all) {
            break;
        }
        step(terrain, all, time, cost);
        time += STEP;
        steps += 1;
        if let Some((from, to)) = trace
            && (from..to).contains(&time)
            && steps.is_multiple_of(30)
        {
            all.iter().for_each(|r| trace_of(r, time));
        }
    }
    time
}

fn trace_of(r: &Roamer, time: f32) {
    println!("{}", state_of(r, time));
}

/// What a driver with its car at `p` is at.
pub(in super::super) fn doing_of(driver: &Driver, p: Vec2) -> String {
    match &driver.doing {
        Doing::Stand => format!("stands, {} without", driver.without),
        Doing::Drive(brain, trail) => {
            let s = brain.along().unwrap_or(0.0);
            format!(
                "drives at {s:.1} of {:.1} ({:?}), aims for {:.1}, {:.2} off the line, k {:.3}, offset {:.2}, {:?}",
                brain.path.length,
                trail.end,
                brain.profile.at(&brain.path, s),
                brain.off_left(&brain.path, s, p),
                brain.path.value(&brain.path.curvature, s),
                brain.offset,
                brain.recovery
            )
        }
        Doing::Move(moving) => format!(
            "moves {} of {}, at {} of {}, {}",
            moving.run,
            moving.moves.runs.len(),
            moving.at,
            moving.moves.runs[moving.run].points.len(),
            if moving.moves.runs[moving.run].back {
                "back"
            } else {
                "on"
            }
        ),
    }
}

/// How a driver on its line with its car at `p` is off the track: how far past the road and the ground
/// its line may use (m), the speed aimed for there (m/s), how it bends (1/m), its offset and
/// how far left of its line it is (m).
pub(in super::super) fn off_track(driver: &Driver, p: Vec2) -> Option<(f32, f32, f32, f32, f32)> {
    let Doing::Drive(brain, _) = &driver.doing else {
        return None;
    };
    let (path, s) = (&brain.path, brain.along()?);
    let off = brain.off_left(path, s, p);
    let ((right, left), (edge_right, edge_left)) = (path.ground_at(s), path.edges_at(s));
    let past = (off - left.max(edge_left)).max(right.min(edge_right) - off);
    let aimed = brain.profile.at(path, s);
    Some((
        past,
        aimed,
        path.value(&path.curvature, s),
        brain.offset,
        off,
    ))
}

fn state_of(r: &Roamer, time: f32) -> String {
    let p = r.at();
    let doing = doing_of(&r.driver, p);
    let forward = Pose::of(&r.car).forward;
    format!(
        "TRACE {time:.2} s {} ({:.1}, {:.1}) facing ({:.2}, {:.2}) v {:.1}, gear {}, steer {:.2}, throttle {:.2}, brake {:.2}, {:.0} rpm, wheels {:.1?} m/s: {doing}",
        r.name,
        p.x,
        p.y,
        forward.x,
        forward.y,
        r.car.forward_speed(),
        r.car.drivetrain.selected_gear(),
        r.car.controls.steer,
        r.car.controls.throttle,
        r.car.controls.brake,
        r.car.drivetrain.rpm,
        [0, 1, 2, 3].map(|i| r.car.corners[i].omega * r.car.setup.corners[i].tire.radius),
    )
}

const VILLAGE: Vec2 = Vec2::new(-2850.0, -2000.0);

/// What a tour came to.
#[derive(Default, Debug)]
struct Tour {
    goals: u32,
    reached: u32,
    /// How long it took against how long it was reckoned to (s), over those reached.
    took: f32,
    reckoned: f32,
    failed: Vec<String>,
}

/// `goals` places one after the other, each within `far` of the last as the crow flies.
fn tour(
    (terrain, net): (&Terrain, &Arc<Net>),
    roamer: &mut Roamer,
    dice: &mut Dice,
    goals: u32,
    far: (f32, f32),
    cost: &mut Cost,
) -> Tour {
    let mut tour = Tour::default();
    for _ in 0..goals {
        let from = roamer.at();
        let to = place(net, dice, |on, _| {
            let d = net.point(on).distance(from);
            (far.0..far.1).contains(&d)
        });
        let at = net.point(to);
        roamer.driver.want(Some(Want::To { at, stop: true }));
        let mut reckoned = None;
        let (stuck, touches) = (roamer.stuck_at.len(), roamer.touches.len());
        let most = 90.0 + far.1 / 3.0;
        let took = drive(
            terrain,
            std::slice::from_mut(roamer),
            most,
            cost,
            |time, r| {
                if reckoned.is_none()
                    && let Some(left) = r[0].driver.time_left()
                {
                    reckoned = Some(left + time);
                }
                r[0].driver.arrived() || r[0].standing > 60.0 || r[0].stuck_at.len() > stuck + 12
            },
        );
        tour.goals += 1;
        let off = roamer.at().distance(at);
        if roamer.driver.arrived() {
            tour.reached += 1;
            tour.took += took;
            tour.reckoned += reckoned.unwrap_or(took);
        }
        if !roamer.driver.arrived()
            || off > 6.0
            || roamer.stuck_at.len() > stuck
            || roamer.touches.len() > touches
        {
            tour.failed.push(format!(
                "{} from {from:.0} to {at:.0}: {} after {took:.0} s, {off:.1} m off at {:.0}, stuck at {:.0?}, touched at {:.0?}",
                roamer.name,
                match (roamer.driver.arrived(), roamer.driver.stranded()) {
                    (true, _) => "there",
                    (_, true) => "NOT THERE, and says so,",
                    _ => "NOT THERE",
                },
                roamer.at(),
                &roamer.stuck_at[stuck..],
                &roamer.touches[touches..],
            ));
        }
        if !roamer.driver.arrived() {
            // (On from a road.)
            let yaw = standing_at(net, to, false);
            *roamer = Roamer {
                stood: roamer.stood,
                ..Roamer::of(
                    terrain,
                    net,
                    &roamer.driver.desk.clone(),
                    &roamer.name.clone(),
                    roamer.car.setup.clone(),
                    yaw,
                    None,
                )
            };
        }
    }
    tour
}

/// `work` for each of `jobs`, on several threads.
pub(in super::super) fn in_parallel<J: Sync, T: Send>(
    jobs: &[J],
    work: impl Fn(&J) -> T + Sync,
) -> Vec<T> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        let most = std::env::var("PARALLEL").map_or(8, |v| v.parse().unwrap());
        for _ in 0..jobs.len().min(most) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(job) = jobs.get(i) else {
                        return;
                    };
                    let result = work(job);
                    done.lock().unwrap().push((i, result));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Measuring: tours in Gerach's village, between the villages and by the Autobahn, prints how
/// they went. `ROAM_CARS` (trims), `ROAM_SEEDS` (how many tours each), `ROAM_GOALS`,
/// `ROAM_SEED` (the first).
#[test]
#[ignore = "measures: minutes"]
fn measure_tours() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let (terrain, net) = gerach();
    let seeds: u64 = var("ROAM_SEEDS", "2").parse().unwrap();
    let first: u64 = var("ROAM_SEED", "0").parse().unwrap();
    let goals: u32 = var("ROAM_GOALS", "6").parse().unwrap();
    let cars = var("ROAM_CARS", "vireo.1-6,merrow.r80,harlow.5-0-auto");
    let areas = [("near", (60.0, 500.0)), ("far", (800.0, 3000.0))];
    let mut jobs = Vec::new();
    for trim in cars.split(',') {
        for (area, far) in areas {
            jobs.extend((first..first + seeds).map(|seed| (trim, area, far, seed)));
        }
    }
    let tours = in_parallel(&jobs, |&(trim, area, far, seed)| {
        let mut dice = Dice(seed * 7919 + 13);
        let around = if area == "near" { 900.0 } else { 1.0e6 };
        let begin = place(&net, &mut dice, |on, _| {
            net.point(on).distance(VILLAGE) < around
        });
        let at = standing_at(&net, begin, dice.roll() < 0.5);
        let mut roamer = Roamer::new(&terrain, &net, &Desk::here(), trim, at);
        let mut cost = Cost::default();
        tour(
            (&terrain, &net),
            &mut roamer,
            &mut dice,
            goals,
            far,
            &mut cost,
        )
    });
    let mut summary = Vec::new();
    for trim in cars.split(',') {
        for (area, _) in areas {
            let mut all = Tour::default();
            for (job, tour) in jobs.iter().zip(&tours) {
                if (job.0, job.1) != (trim, area) {
                    continue;
                }
                all.goals += tour.goals;
                all.reached += tour.reached;
                all.took += tour.took;
                all.reckoned += tour.reckoned;
                for failed in &tour.failed {
                    println!("  {area} {}: {failed}", job.3);
                    all.failed.push(failed.clone());
                }
            }
            summary.push(format!(
                "| {trim} | {area} | {} of {} reached, {} not clean | took {:.0} s, reckoned {:.0} s |",
                all.reached,
                all.goals,
                all.failed.len(),
                all.took,
                all.reckoned,
            ));
        }
    }
    println!("SUMMARY");
    for line in summary {
        println!("{line}");
    }
}

/// Looking at one: `ROAM_FROM=x,z,heading` (compass degrees; without a heading along the road),
/// `ROAM_TO=x,z`, `ROAM_CAR`, `ROAM_VILLAGE=1` in the fence; with `ROAM_TRACE=from,to` (s) a line
/// four times a second. Prints the roads round the start and how it went.
#[test]
#[ignore = "looks at one drive"]
fn look_at_a_drive() {
    let var = |name: &str| std::env::var(name).ok();
    let numbers =
        |text: String| -> Vec<f32> { text.split(',').map(|v| v.parse().unwrap()).collect() };
    let (terrain, net) = if var("ROAM_VILLAGE").is_some() {
        village()
    } else {
        gerach()
    };
    let from = numbers(var("ROAM_FROM").unwrap());
    let to = numbers(var("ROAM_TO").unwrap());
    let (at, to) = (Vec2::new(from[0], from[1]), Vec2::new(to[0], to[1]));
    for beside in net.near(at, 25.0) {
        let stretch = &net.graph.stretches[beside.on.stretch as usize];
        let road = &terrain.roads[stretch.road as usize];
        println!(
            "#{} of road {} ({:?} {:?}, one way {}), {:.1} m high: {:.1} m off at {:.1} of {:.1} m, {:.1} m wide, core {}, from {:.0} to {:.0}, ends lead to {:?}",
            beside.on.stretch,
            stretch.road,
            road.class,
            road.kind,
            road.oneway,
            net.height(beside.on),
            beside.off,
            beside.on.s,
            stretch.length(),
            beside.width,
            net.core(beside.on.stretch),
            stretch.points[0],
            stretch.points[stretch.points.len() - 1],
            stretch.ends.map(|n| net.graph.nodes[n as usize].clone()),
        );
    }
    let yaw = match from.get(2) {
        Some(heading) => -heading.to_radians(),
        None => standing_at(&net, net.nearest(at).unwrap().on, false).1,
    };
    let trim = var("ROAM_CAR").unwrap_or("vireo.1-6".into());
    let mut roamer = Roamer::new(&terrain, &net, &Desk::here(), &trim, (at, yaw));
    roamer.driver.want(Some(Want::To { at: to, stop: true }));
    let took = drive(
        &terrain,
        std::slice::from_mut(&mut roamer),
        120.0,
        &mut Cost::default(),
        |_, r| r[0].driver.arrived(),
    );
    println!(
        "{} after {took:.1} s at {:.1}, stuck at {:.0?}, touched {} steps at {:.0?}",
        if roamer.driver.arrived() {
            "there"
        } else {
            "NOT THERE"
        },
        roamer.at(),
        roamer.stuck_at,
        roamer.touched,
        roamer.touches
    );
    println!("{}", stands_round(&terrain, &roamer));
}

/// What stands round `at`, and what the car touches.
fn stands_round(terrain: &Terrain, roamer: &Roamer) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let body = &roamer.car.body;
    let hull = (roamer.car.setup.hull).placed(body.position, body.rotation);
    let mut contacts = Vec::new();
    terrain.obstacles.contacts(&hull, &mut contacts);
    let _ = writeln!(
        out,
        "at {:.1}, up {:.2}, {} contacts, hull {:?}",
        body.position,
        body.rotation * Vec3::Y,
        contacts.len(),
        roamer.car.setup.hull
    );
    let car = &roamer.car;
    let _ = writeln!(
        out,
        "  {:?} hold {}, parking brake {}, traction {:?} {:?}, clutch {:?}",
        car.controls,
        car.hold,
        car.parking_brake,
        car.traction,
        car.traction_brake,
        car.controls.clutch
    );
    for b in terrain.obstacles.near(roamer.at(), 4.0) {
        let _ = writeln!(out, "  {b:?}");
    }
    for z in -8..=8 {
        let row: Vec<String> = (-10..=10)
            .map(|x| {
                let p = Vec3::new(x as f32 * 0.4, 0.5, z as f32 * 0.4) + body.position;
                format!(
                    "{:5.2}",
                    terrain.ground(p.x, p.z, p.y).height - body.position.y
                )
            })
            .collect();
        let _ = writeln!(out, "  {}", row.join(" "));
    }
    for corner in &car.corners {
        let _ = writeln!(
            out,
            "  wheel omega {:.1}, drive {:.0}, {:?}",
            corner.omega,
            corner.drive_torque,
            corner
                .contact
                .map(|c| (c.surface, c.load.round(), c.force.round(), c.normal))
        );
    }
    out
}

fn dumped(terrain: &Terrain, roamer: &mut Roamer, what: &str) {
    let lines: Vec<String> = roamer.recent.drain(..).collect();
    println!(
        "DUMP {} {what}\n{}\n{}",
        roamer.name,
        lines.join("\n"),
        stands_round(terrain, roamer)
    );
}

/// A tour in heavy rain, else dry.
fn rain() -> crate::weather::Climate {
    let timeline = crate::weather::Timeline {
        seed: 1,
        source: crate::weather::Source::Fixed(crate::weather::Kind::HeavyRain),
    };
    crate::weather::Climate::at(timeline, 48.0, 14.0 * 3600.0)
}

/// They drive changing ways: each a new goal every so often, some right behind it, some as it's
/// just before a junction. How many steps they touched each other in.
fn restless(
    (terrain, net): (&Terrain, &Arc<Net>),
    all: &mut [Roamer],
    dice: &mut Dice,
    (seconds, far, inside): (f32, f32, &(dyn Fn(Vec2) -> bool + Sync)),
    cost: &mut Cost,
) -> u32 {
    let mut change: Vec<f32> = all.iter().map(|_| 0.0).collect();
    let mut met = 0;
    let mut time = 0.0;
    while time < seconds {
        for (roamer, change) in all.iter_mut().zip(&mut change) {
            let junction = roamer.driver.on().is_some_and(|(leg, s)| {
                let length = net.graph.stretches[leg.stretch as usize].length();
                (if leg.forward { length - s } else { s }) < 25.0
            });
            if time < *change && !(junction && dice.roll() < 0.004) {
                continue;
            }
            let at = roamer.at();
            let forward = Pose::of(&roamer.car).forward;
            // (Only where there's a road behind it.)
            let behind = dice.roll() < 0.25
                && (net.near(at - forward * 40.0, 15.0).iter())
                    .any(|beside| net.core(beside.on.stretch) && inside(net.point(beside.on)));
            let to = place(net, dice, |on, _| {
                let p = net.point(on);
                let d = p - at;
                inside(p)
                    && if behind {
                        d.length() < 60.0 && d.length() > 10.0 && d.normalize().dot(forward) < -0.5
                    } else {
                        (30.0..far).contains(&d.length())
                    }
            });
            roamer.driver.want(Some(Want::To {
                at: net.point(to),
                stop: dice.roll() < 0.5,
            }));
            *change = time + 1.0 + dice.roll() * dice.roll() * 25.0;
        }
        met += step(terrain, all, time, cost);
        time += STEP;
    }
    met
}

/// Measuring: `it_goes_elsewhere_at_any_moment` and `inside_a_fence_it_keeps_to_the_roads_there` over
/// many places, how many went without trouble and what was wrong with the rest. `ROAM_CARS`,
/// `ROAM_SEEDS`, `ROAM_SEED` as in `measure_tours`; `ROAM_VILLAGE=1` only inside the fence, `=0` only
/// outside.
#[test]
#[ignore = "measures: minutes"]
fn measure_restless() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let seeds: u64 = var("ROAM_SEEDS", "8").parse().unwrap();
    let first: u64 = var("ROAM_SEED", "0").parse().unwrap();
    let cars = var("ROAM_CARS", &CARS.join(","));
    let fence = var("ROAM_VILLAGE", "");
    let mut jobs = Vec::new();
    for inside in [false, true] {
        if !fence.is_empty() && inside != (fence == "1") {
            continue;
        }
        for trim in cars.split(',') {
            jobs.extend((first..first + seeds).map(|seed| (inside, trim, seed)));
        }
    }
    let went = in_parallel(&jobs, |&(inside, trim, seed)| {
        let (terrain, net) = if inside { village() } else { gerach() };
        let around = |p: Vec2| inside || p.distance(VILLAGE) < 900.0;
        let mut dice = Dice(1000 + seed);
        let begin = place(&net, &mut dice, |on, _| around(net.point(on)));
        let at = standing_at(&net, begin, false);
        let mut all = [Roamer::new(&terrain, &net, &Desk::here(), trim, at)];
        let wants = (90.0, 600.0, &around as &(dyn Fn(Vec2) -> bool + Sync));
        let mut cost = Cost::default();
        restless((&terrain, &net), &mut all, &mut dice, wants, &mut cost);
        let [roamer] = &all;
        (
            roamer.trouble(20.0),
            roamer.touches.len(),
            roamer.stuck_at.len(),
            roamer.stood.0,
        )
    });
    for ((inside, _, seed), (trouble, ..)) in jobs.iter().zip(&went) {
        if let Some(trouble) = trouble {
            println!(
                "  {} {seed}: {trouble}",
                if *inside { "fence" } else { "open" }
            );
        }
    }
    println!(
        "== {} of {} without trouble; {} touches, stuck {} times, {} stood 20 s or longer",
        went.iter()
            .filter(|(trouble, ..)| trouble.is_none())
            .count(),
        went.len(),
        went.iter().map(|w| w.1).sum::<usize>(),
        went.iter().map(|w| w.2).sum::<usize>(),
        went.iter().filter(|w| w.3 >= 20.0).count(),
    );
}

/// At speed along a road when what it's after is behind it and moves (its want is a little another twice
/// a second, as a hunter's is): how long until it's back where it began (none: not in a minute), and
/// what was wrong.
fn turns_back(trim: &str, seed: u64) -> (Option<f32>, Option<String>) {
    let (terrain, net) = gerach();
    let mut dice = Dice(700 + seed);
    let begin = place(&net, &mut dice, |on, road| {
        road.for_cars()
            && road.oneway == 0
            && road.width > 4.0
            && on.s < 100.0
            && net.graph.stretches[on.stretch as usize].length() > 300.0
    });
    let (at, yaw) = standing_at(&net, begin, false);
    let ahead = net.way(
        Leg {
            stretch: begin.stretch,
            forward: true,
        },
        begin.s,
    );
    let far = place(&net, &mut dice, |on, _| {
        let to = net.point(on) - at;
        (600.0..2000.0).contains(&to.length()) && to.normalize().dot(ahead) > 0.7
    });
    let mut all = [Roamer::new(&terrain, &net, &Desk::here(), trim, (at, yaw))];
    all[0].driver.want(Some(Want::To {
        at: net.point(far),
        stop: false,
    }));
    let mut time = 0.0;
    while time < 10.0 {
        step(&terrain, &mut all, time, &mut Cost::default());
        time += STEP;
    }
    let mut steps = 0u32;
    while time < 70.0 {
        if steps.is_multiple_of(60) {
            let aside = ahead * if steps.is_multiple_of(120) { 1.0 } else { -1.0 };
            all[0].driver.want(Some(Want::To {
                at: at + aside,
                stop: false,
            }));
        }
        step(&terrain, &mut all, time, &mut Cost::default());
        (time, steps) = (time + STEP, steps + 1);
        if all[0].at().distance(at) < 12.0 {
            return (Some(time - 10.0), all[0].trouble(20.0));
        }
    }
    (None, all[0].trouble(20.0))
}

/// It turns round for what's behind it where it first can, not farther on with each new want.
#[test]
fn it_turns_round_for_what_is_behind_it() {
    let took = in_parallel(
        &[(0u64, 36.0), (4, 34.0), (6, 34.0), (18, 34.0)],
        |&(seed, most)| (turns_back("vireo.1-6", seed).0, most),
    );
    println!("{took:.1?}");
    for (took, most) in took {
        assert!(
            took.is_some_and(|took| took < most),
            "{took:?} s, not {most}"
        );
    }
}

/// Measuring: `turns_back` over many places. `ROAM_CARS`, `ROAM_SEEDS`.
#[test]
#[ignore = "measures: a minute"]
fn measure_turning_back() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let seeds: u64 = var("ROAM_SEEDS", "24").parse().unwrap();
    for trim in var("ROAM_CARS", &CARS.join(",")).split(',') {
        let jobs: Vec<u64> = (0..seeds).collect();
        let went = in_parallel(&jobs, |&seed| turns_back(trim, seed));
        let mut took: Vec<f32> = went.iter().map(|w| w.0.unwrap_or(60.0)).collect();
        for (seed, (took, trouble)) in went.iter().enumerate() {
            println!("  {trim} {seed}: {took:.1?} {trouble:?}");
        }
        took.sort_by(f32::total_cmp);
        println!(
            "== {trim}: {:.1} s on average, the median {:.1}, {} of {} not back, {} with trouble",
            took.iter().sum::<f32>() / took.len() as f32,
            took[took.len() / 2],
            went.iter().filter(|w| w.0.is_none()).count(),
            went.len(),
            went.iter().filter(|w| w.1.is_some()).count(),
        );
    }
}

/// Where a player might stand.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Odd {
    Lot,
    Garden,
    Wall,
    DeadEnd,
    Across,
}

const ODD: [Odd; 5] = [Odd::Lot, Odd::Garden, Odd::Wall, Odd::DeadEnd, Odd::Across];

/// Whether a car's box standing at `at` is clear of all by `room` (m).
fn stands_clear(terrain: &Terrain, setup: &CarSetup, (at, yaw): (Vec2, f32), room: f32) -> bool {
    let height = terrain.ground(at.x, at.y, f32::INFINITY).height + 0.6;
    let mut hull = setup.hull;
    hull.half += Vec3::new(room, 0.0, room);
    let placed = hull.placed(Vec3::new(at.x, height, at.y), Quat::from_rotation_y(yaw));
    let mut contacts = Vec::new();
    terrain.obstacles.contacts(&placed, &mut contacts);
    contacts.is_empty()
}

/// An odd place in Gerach a car can stand at.
fn odd_place(
    (terrain, net): (&Terrain, &Net),
    dice: &mut Dice,
    setup: &CarSetup,
    odd: Odd,
) -> (Vec2, f32) {
    loop {
        let near = |on: OnRoad| net.point(on).distance(VILLAGE) < 900.0;
        let on = place(net, dice, |on, _| near(on));
        let (at, yaw) = standing_at(net, on, dice.roll() < 0.5);
        let turn = dice.roll() * std::f32::consts::TAU;
        let spot = match odd {
            Odd::Lot => {
                let lots: Vec<_> = (terrain.lots.iter())
                    .filter(|lot| lot.rings[0][0].distance(VILLAGE) < 900.0)
                    .collect();
                let lot = lots[dice.below(lots.len())];
                let spots = terrain.lot_spots(lot, lot.rings[0][0], |_| true);
                if spots.is_empty() {
                    continue;
                }
                let (at, yaw) = spots[dice.below(spots.len())];
                (at, yaw + if dice.roll() < 0.5 { 0.0 } else { turn })
            }
            Odd::Garden => (
                at + Vec2::from_angle(turn) * (6.0 + 14.0 * dice.roll()),
                turn,
            ),
            Odd::Wall => {
                let walls = terrain.obstacles.near(at, 25.0);
                let Some(b) = walls.max_by(|a, b| a.half.x.total_cmp(&b.half.x)) else {
                    continue;
                };
                let way = Vec2::from_angle(b.angle).perp();
                let way = way * (at - b.center).dot(way).signum();
                let at = b.center + way * (b.half.y + setup.hull.half.z + 0.6);
                (at, maths::atan2(way.x, way.y))
            }
            Odd::DeadEnd => {
                let ends = |n: usize| {
                    let stretch = &net.graph.stretches[on.stretch as usize];
                    net.graph.nodes[stretch.ends[n] as usize].len() == 1
                };
                let length = net.graph.stretches[on.stretch as usize].length();
                let (s, back) = match (ends(0), ends(1)) {
                    (true, _) => (3.0f32.min(length), true),
                    (_, true) => ((length - 3.0).max(0.0), false),
                    _ => continue,
                };
                standing_at(net, OnRoad { s, ..on }, back)
            }
            Odd::Across => (at, yaw + std::f32::consts::FRAC_PI_2),
        };
        // (By a wall it stands nearer.)
        if stands_clear(terrain, setup, spot, 0.3)
            && terrain.has(spot.0.x, spot.0.y)
            && !net.near(spot.0, 40.0).is_empty()
        {
            return spot;
        }
    }
}

/// From the odd place `seed` is, in one of `trims`, to a place in the village.
fn odd_start(
    (terrain, net): (&Terrain, &Arc<Net>),
    trims: &[&str],
    (odd, seed): (Odd, u64),
) -> Tour {
    let trim = trims[seed as usize % trims.len()];
    let mut dice = Dice(seed * 104_729 + odd as u64 * 31 + 5);
    let at = odd_place((terrain, net), &mut dice, &CarSetup::named(trim), odd);
    let mut roamer = Roamer::new(terrain, net, &Desk::here(), trim, at);
    tour(
        (terrain, net),
        &mut roamer,
        &mut dice,
        1,
        (150.0, 600.0),
        &mut Cost::default(),
    )
}

/// From `count` odd places of each kind to a place in the village: what failed, by kind.
fn odd_starts(trims: &[&str], count: u64, first: u64) -> Vec<(Odd, u32, Vec<String>, f32)> {
    let (terrain, net) = gerach();
    let mut jobs = Vec::new();
    for odd in ODD {
        jobs.extend((first..first + count).map(|seed| (odd, seed)));
    }
    let done = in_parallel(&jobs, |&job| odd_start((&terrain, &net), trims, job));
    (ODD.iter())
        .map(|&odd| {
            let mut sum = (odd, 0, Vec::new(), 0.0);
            for ((kind, seed), tour) in jobs.iter().zip(&done) {
                if *kind == odd {
                    sum.1 += tour.reached;
                    sum.3 += tour.took;
                    sum.2
                        .extend(tour.failed.iter().map(|f| format!("{odd:?} {seed}: {f}")));
                }
            }
            sum
        })
        .collect()
}

/// Measuring: odd starts, `ROAM_SEEDS` of each kind.
#[test]
#[ignore = "measures: minutes"]
fn measure_odd_starts() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let cars = var("ROAM_CARS", "vireo.1-6,merrow.r80,harlow.5-0-auto");
    let cars: Vec<&str> = cars.split(',').collect();
    let count: u64 = var("ROAM_SEEDS", "20").parse().unwrap();
    let kinds = odd_starts(&cars, count, var("ROAM_SEED", "0").parse().unwrap());
    for failed in kinds.iter().flat_map(|(_, _, failed, _)| failed) {
        println!("  {failed}");
    }
    println!("SUMMARY");
    for (odd, reached, failed, took) in kinds {
        println!(
            "| {odd:?} | {reached} of {count} reached, {} not clean | {:.0} s each |",
            failed.len(),
            took / reached.max(1) as f32
        );
    }
}

/// Seven at once with goals that keep changing, for `ROAM_TIME` seconds, in the village
/// (`ROAM_VILLAGE=1`: in the fence), their ways worked out on threads (`ROAM_THREADS`; 0: here).
#[test]
#[ignore = "measures: minutes"]
fn measure_seven() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let fenced = std::env::var("ROAM_VILLAGE").is_ok();
    let before = std::time::Instant::now();
    let (terrain, net) = if fenced { village() } else { gerach() };
    println!("the ground in {:.1?}", before.elapsed());
    let threads: usize = var("ROAM_THREADS", "2").parse().unwrap();
    let desk = if threads == 0 {
        Desk::here()
    } else {
        Desk::threads(threads)
    };
    let seconds: f32 = var("ROAM_TIME", "180").parse().unwrap();
    let mut dice = Dice(var("ROAM_SEED", "3").parse().unwrap());
    let trims = [
        "vireo.1-6",
        "merrow.r80",
        "harlow.5-0-auto",
        "bothy.2-4-awd",
        "corwin.4-7",
        "linnet.1-6",
        "shrike.3-6",
    ];
    let inside = |p: Vec2| fenced || p.distance(VILLAGE) < 700.0;
    let mut all: Vec<Roamer> = trims
        .iter()
        .map(|trim| {
            let on = place(&net, &mut dice, |on, _| inside(net.point(on)));
            let at = standing_at(&net, on, dice.roll() < 0.5);
            Roamer::new(&terrain, &net, &desk, trim, at)
        })
        .collect();
    let mut cost = Cost::default();
    let met = restless(
        (&terrain, &net),
        &mut all,
        &mut dice,
        (seconds, 700.0, &inside),
        &mut cost,
    );
    cost.each.sort();
    let at = |share: f64| cost.each[((cost.each.len() - 1) as f64 * share) as usize];
    println!(
        "seven for {seconds:.0} s: a step's thinking {:.1?} on average, {:.1?} at 99 %, {:.1?} at 99.9 %, {:.1?} at worst; {met} steps of contact between them",
        cost.sum / cost.steps,
        at(0.99),
        at(0.999),
        cost.worst,
    );
    for r in &all {
        println!(
            "  {}",
            r.trouble(20.0).unwrap_or(format!("{}: clean", r.name))
        );
    }
}

/// The legs of `course`'s line: from the one it begins on, at each node on by the one that
/// keeps to it.
fn legs_of(net: &Net, course: &crate::events::race::Course) -> Vec<Leg> {
    let line = &course.line;
    let at = |s: f32| {
        let i = course
            .at
            .partition_point(|&a| a <= s)
            .clamp(1, line.len() - 1);
        let (a, b) = (course.at[i - 1], course.at[i]);
        line[i - 1].lerp(line[i], ((s - a) / (b - a).max(1e-3)).clamp(0.0, 1.0))
    };
    let length = *course.at.last().unwrap();
    // How far `leg` from `from` (m along its stretch) is off the line at most, within its first
    // 80 m, from `s` along the line on.
    let off = |leg: Leg, from: f32, s: f32| {
        let stretch = &net.graph.stretches[leg.stretch as usize];
        let far = if leg.forward {
            stretch.length() - from
        } else {
            from
        };
        let count = (far.min(80.0).min(length - s).max(0.0) / 2.0) as usize;
        (0..=count)
            .map(|k| {
                let on = k as f32 * 2.0;
                let p = stretch.point(if leg.forward { from + on } else { from - on });
                (-3..=3)
                    .map(|d| at(s + on + d as f32).distance(p))
                    .fold(f32::INFINITY, f32::min)
            })
            .fold(0.0, f32::max)
    };
    let (_, mut leg, from) = (net.near(at(0.0), 8.0).into_iter())
        .flat_map(|beside| {
            [false, true].map(|forward| {
                let leg = Leg {
                    stretch: beside.on.stretch,
                    forward,
                };
                (off(leg, beside.on.s, 0.0), leg, beside.on.s)
            })
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    let whole = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
    let mut legs = vec![leg];
    let mut s = if leg.forward { whole(leg) - from } else { from };
    while s < length - 1.0 {
        let begin = |leg: Leg| if leg.forward { 0.0 } else { whole(leg) };
        let (far, next) = (net.onwards(leg))
            .map(|next| (off(next, begin(next), s), next))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        assert!(far < 12.0, "lost the line at {:.0}, {s:.0} m along", at(s));
        legs.push(next);
        leg = next;
        s += whole(leg);
    }
    legs
}

/// A race route driven by a race's driver and by one given its roads as its way, from the grid
/// to the finish alone: how long each took, and how long the way is reckoned to take (s).
fn against_a_racer(
    name: &str,
    trim: &str,
    climate: Option<crate::weather::Climate>,
) -> (f32, f32, f32) {
    let (terrain, net) = gerach();
    let course = super::super::tests::user_course(&terrain, name, 1);
    let setup = CarSetup::named(trim);
    let raced = super::super::tests::raced_alone(&terrain, &course, setup, 0.96, climate);
    let legs = legs_of(&net, &course);
    let at = course.grid(0);
    let mut all = [Roamer::of(
        &terrain,
        &net,
        &Desk::here(),
        trim,
        CarSetup::named(trim),
        at,
        climate,
    )];
    let whole = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
    let last = *legs.last().unwrap();
    let wet = climate.map_or(0.0, |climate| climate.now().1);
    let pace = Pace::new(&net, &CarSetup::named(trim), 0.96, wet);
    let begin = net
        .near(at.0, 8.0)
        .into_iter()
        .find(|b| b.on.stretch == legs[0].stretch);
    let begin = begin.map_or(0.0, |beside| beside.on.s);
    let reckoned = pace.time_along(
        &net,
        &legs,
        begin,
        if last.forward { whole(last) } else { 0.0 },
    );
    all[0].driver.want(Some(Want::Along(legs)));
    let mut last = all[0].at();
    let gates = course.gates.len();
    let mut passed = 0;
    let took = drive(&terrain, &mut all, 1500.0, &mut Cost::default(), |_, r| {
        let at = r[0].at();
        if passed < gates && course.gates[passed].crossed(last, at) {
            passed += 1;
        }
        last = at;
        passed == gates || r[0].standing > 30.0
    });
    println!(
        "{name}: {trim}: raced in {raced:.1} s, roamed in {took:.1} s ({:+.1} %), reckoned {reckoned:.1} s, {passed} of {gates} gates, touched {:?}, stuck {:?}",
        (took / raced - 1.0) * 100.0,
        all[0].touches,
        all[0].stuck_at,
    );
    if passed < gates {
        println!("  got to {:.0}", all[0].at());
    }
    (raced, took, reckoned)
}

/// Measuring: how long a way takes against a race's driver. `ROAM_ROUTES`, `ROAM_CARS`,
/// `ROAM_RAIN=1`.
#[test]
#[ignore = "measures: minutes"]
fn measure_against_racers() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
    let routes = var(
        "ROAM_ROUTES",
        "Gerach-Rattelsdorf-Sprint,Rattelsdorf-Ebing-Sprint,Autobahn Lang,Wasserhäusle Hillclimb,Geracher Dorfrunde,Grubenholz-Schleife",
    );
    let cars = var("ROAM_CARS", "vireo.1-6,merrow.r80,harlow.5-0-auto");
    let climate = std::env::var("ROAM_RAIN").is_ok().then(rain);
    let mut jobs = Vec::new();
    for route in routes.split(',') {
        jobs.extend(cars.split(',').map(|trim| (route, trim)));
    }
    let times = in_parallel(&jobs, |(route, trim)| against_a_racer(route, trim, climate));
    let (raced, took) = (times.iter()).fold((0.0, 0.0), |sum, t| (sum.0 + t.0, sum.1 + t.1));
    let reckoned: f32 = times.iter().map(|t| t.2).sum();
    println!(
        "SUMMARY: raced {raced:.0} s, roamed {took:.0} s: {:+.1} %, reckoned {reckoned:.0} s",
        (took / raced - 1.0) * 100.0
    );
}

/// The cars the tests take turns with: front, rear and all wheels driven.
const CARS: [&str; 4] = [
    "vireo.1-6",
    "merrow.r80",
    "harlow.5-0-auto",
    "bothy.2-4-awd",
];

/// From place to place in the village and between the villages: each reached, nothing touched,
/// never stuck.
#[test]
fn tours_come_to_every_place() {
    let (terrain, net) = gerach();
    let mut jobs = Vec::new();
    for (i, trim) in CARS.into_iter().enumerate() {
        jobs.push((trim, (60.0, 500.0), 3, i as u64));
        jobs.push((trim, (800.0, 2000.0), 2, 10 + i as u64));
    }
    let tours = in_parallel(&jobs, |&(trim, far, goals, seed)| {
        let mut dice = Dice(seed * 7919 + 13);
        let begin = place(&net, &mut dice, |on, _| {
            net.point(on).distance(VILLAGE) < 900.0
        });
        let at = standing_at(&net, begin, dice.roll() < 0.5);
        let mut roamer = Roamer::new(&terrain, &net, &Desk::here(), trim, at);
        let mut cost = Cost::default();
        let tour = tour(
            (&terrain, &net),
            &mut roamer,
            &mut dice,
            goals,
            far,
            &mut cost,
        );
        assert_eq!(roamer.wrong_way, 0.0, "{trim} drove against a one-way road");
        tour
    });
    let failed: Vec<&String> = tours.iter().flat_map(|tour| &tour.failed).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// New goals at any moment, right before junctions and right behind the car too: it turns off,
/// drives on or turns round, touches nothing, never gets stuck nor stands about.
#[test]
fn it_goes_elsewhere_at_any_moment() {
    let (terrain, net) = gerach();
    let jobs: Vec<(usize, &str)> = CARS.into_iter().enumerate().collect();
    let failed = in_parallel(&jobs, |&(i, trim)| {
        let mut dice = Dice(41 + i as u64);
        let begin = place(&net, &mut dice, |on, _| {
            net.point(on).distance(VILLAGE) < 500.0
        });
        let at = standing_at(&net, begin, false);
        let mut all = [Roamer::new(&terrain, &net, &Desk::here(), trim, at)];
        let around = |p: Vec2| p.distance(VILLAGE) < 900.0;
        let wants = (90.0, 600.0, &around as &(dyn Fn(Vec2) -> bool + Sync));
        restless(
            (&terrain, &net),
            &mut all,
            &mut dice,
            wants,
            &mut Cost::default(),
        );
        all[0].trouble(20.0)
    });
    let failed: Vec<String> = failed.into_iter().flatten().collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Off a parking lot, across a lane, out of a dead end, off a garden: it finds onto the roads.
#[test]
fn it_gets_onto_the_road_from_odd_places() {
    let (terrain, net) = gerach();
    let jobs: Vec<(Odd, u64)> = [
        (Odd::Lot, 0),
        (Odd::Lot, 1),
        (Odd::Lot, 5),
        (Odd::Across, 1),
        (Odd::Across, 2),
        (Odd::Across, 3),
        (Odd::DeadEnd, 4),
        (Odd::DeadEnd, 7),
        (Odd::Garden, 1),
        (Odd::Garden, 4),
        (Odd::Wall, 3),
    ]
    .into();
    let tours = in_parallel(&jobs, |&job| odd_start((&terrain, &net), &CARS[..3], job));
    let failed: Vec<&String> = tours.iter().flat_map(|tour| &tour.failed).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Boxed in all round it can't get away: it says so before long, again and again until it's set
/// down elsewhere, and presses R where it may.
#[test]
fn it_says_when_it_does_not_get_away() {
    let (terrain, net) = gerach();
    let mut dice = Dice(8);
    let on = place(&net, &mut dice, |on, road| {
        net.point(on).distance(VILLAGE) < 900.0 && road.width > 5.0
    });
    let (at, yaw) = standing_at(&net, on, false);
    let forward = Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
    let side = Vec2::new(forward.y, -forward.x);
    let car = |at: Vec2, yaw: f32| Roamer::new(&terrain, &net, &Desk::here(), CARS[0], (at, yaw));
    let mut all = vec![car(at, yaw)];
    for off in [-1.0, 1.0] {
        all.push(car(at + side * off * 2.4, yaw));
        all.push(car(
            at + forward * off * 4.6,
            yaw + std::f32::consts::FRAC_PI_2,
        ));
    }
    let to = net.point(place(&net, &mut dice, |on, _| {
        net.point(on).distance(at) > 300.0
    }));
    all[0].driver.want(Some(Want::To { at: to, stop: true }));
    let took = drive(&terrain, &mut all, 60.0, &mut Cost::default(), |_, r| {
        r[0].driver.stranded()
    });
    assert!(
        all[0].driver.stranded() && took <= TOO_LONG + 1.0,
        "after {took:.0} s"
    );
    assert!(
        all[1..].iter().all(|r| !r.driver.stranded()),
        "those that want nowhere aren't"
    );
    let mut sense = Sense {
        others: &[],
        traffic: &[],
        resets: true,
        taken: false,
        now: 0.0,
        terrain: None,
    };
    let Roamer { car, driver, .. } = &mut all[0];
    let presses = (0..240).filter(|_| {
        let input = driver.drive(car, &sense);
        car.pressed(&input).any(Button::Reset)
    });
    assert_eq!(presses.count(), 2, "every so often");
    sense.taken = true;
    driver.drive(car, &sense);
    assert!(!driver.stranded());
}

/// Inside Infected's fence: the ways keep inside, nobody touches it nor gets stuck at it.
#[test]
fn inside_a_fence_it_keeps_to_the_roads_there() {
    let (terrain, net) = village();
    let mut dice = Dice(77);
    let mut all: Vec<Roamer> = (CARS[..3].iter())
        .map(|trim| {
            let on = place(&net, &mut dice, |_, _| true);
            Roamer::new(
                &terrain,
                &net,
                &Desk::here(),
                trim,
                standing_at(&net, on, false),
            )
        })
        .collect();
    let wants = (60.0, 700.0, &(|_| true) as &(dyn Fn(Vec2) -> bool + Sync));
    restless(
        (&terrain, &net),
        &mut all,
        &mut dice,
        wants,
        &mut Cost::default(),
    );
    let failed: Vec<String> = all.iter().flat_map(|r| r.trouble(20.0)).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Seven in the same few streets, each with goals of its own that change all the time: they get
/// by each other, and none stands about for long.
#[test]
fn seven_drive_about_together() {
    let (terrain, net) = gerach();
    let mut dice = Dice(19);
    let around = |p: Vec2| p.distance(VILLAGE) < 450.0;
    let mut all: Vec<Roamer> = (CARS.iter().chain(&CARS[..3]))
        .map(|trim| {
            let on = place(&net, &mut dice, |on, _| around(net.point(on)));
            Roamer::new(
                &terrain,
                &net,
                &Desk::here(),
                trim,
                standing_at(&net, on, false),
            )
        })
        .collect();
    let wants = (45.0, 450.0, &around as &(dyn Fn(Vec2) -> bool + Sync));
    restless(
        (&terrain, &net),
        &mut all,
        &mut dice,
        wants,
        &mut Cost::default(),
    );
    let stood: Vec<String> = (all.iter().filter(|r| r.stood.0 > 20.0))
        .map(|r| {
            format!(
                "{} stood for {:.0} s at {:.0}",
                r.name, r.stood.0, r.stood.1
            )
        })
        .collect();
    assert!(stood.is_empty(), "{stood:#?}");
}

/// Its line between bends, cut over the ground beside the road, doesn't go through a post there (a
/// petrol station's canopy's, close by the road).
#[test]
fn a_post_between_bends_is_kept_off() {
    let (terrain, net) = gerach();
    let begin = net.near(Vec2::new(2258.0, 4256.0), 6.0)[0].on;
    let mut roamer = Roamer::new(
        &terrain,
        &net,
        &Desk::here(),
        "vireo.2-0",
        standing_at(&net, begin, true),
    );
    let to = Vec2::new(2204.3, 4211.8);
    roamer.driver.want(Some(Want::To {
        at: to,
        stop: false,
    }));
    let mut all = [roamer];
    let time = drive(&terrain, &mut all, 30.0, &mut Cost::default(), |_, all| {
        all[0].at().distance(to) < 15.0
    });
    println!("there after {time:.1} s");
    assert!(time < 30.0, "still at {:.0}", all[0].at());
    assert_eq!(all[0].touched, 0, "at {:?}", all[0].touches);
}

/// The same wants give the same drive, bit for bit.
#[test]
fn a_drive_repeats() {
    let (terrain, net) = gerach();
    let drives = in_parallel(&[(), ()], |()| {
        let mut dice = Dice(5);
        let begin = place(&net, &mut dice, |on, _| {
            net.point(on).distance(VILLAGE) < 500.0
        });
        let at = standing_at(&net, begin, false);
        let mut all = [Roamer::new(&terrain, &net, &Desk::here(), CARS[0], at)];
        let wants = (20.0, 400.0, &(|_| true) as &(dyn Fn(Vec2) -> bool + Sync));
        restless(
            (&terrain, &net),
            &mut all,
            &mut dice,
            wants,
            &mut Cost::default(),
        );
        all[0].car.body.position.to_array().map(f32::to_bits)
    });
    assert_eq!(drives[0], drives[1]);
}

/// However late its lines and moves come (`Desk::late`: a busy server's), it gets there, taking up
/// lines as it goes: it doesn't come to a stand at each one's end.
#[test]
fn it_arrives_with_its_ways_worked_out_late() {
    let (terrain, net) = gerach();
    let jobs: Vec<(u64, f32)> = [3, 5, 8]
        .into_iter()
        .flat_map(|seed| [0.0, 0.5, 1.5, 3.0].map(|late| (seed, late)))
        .collect();
    let done = in_parallel(&jobs, |&(seed, late)| {
        let mut dice = Dice(seed);
        let begin = place(&net, &mut dice, |on, _| {
            net.point(on).distance(VILLAGE) < 500.0
        });
        let desk = Desk::late((late / STEP) as u32);
        let at = standing_at(&net, begin, true);
        let mut roamer = Roamer::new(&terrain, &net, &desk, CARS[0], at);
        let to = place(&net, &mut dice, |on, _| {
            (100.0..300.0).contains(&net.point(on).distance(at.0))
        });
        let to = net.point(to);
        roamer.driver.want(Some(Want::To { at: to, stop: true }));
        // How often it stood once it was on its way.
        let (mut stands, mut standing) = (0, true);
        let took = drive(
            &terrain,
            std::slice::from_mut(&mut roamer),
            120.0,
            &mut Cost::default(),
            |_, r| {
                let speed = r[0].car.body.velocity.length();
                if standing && speed > 3.0 {
                    standing = false;
                } else if !standing && speed < 0.3 && matches!(r[0].driver.doing, Doing::Stand) {
                    standing = true;
                    stands += 1;
                }
                r[0].driver.arrived()
            },
        );
        let there = roamer.driver.arrived() && roamer.at().distance(to) < 6.0;
        (there, stands, took, roamer.driver.stuck)
    });
    for ((seed, late), done) in jobs.iter().zip(&done) {
        println!("{seed}, {late} s late: {done:?}");
    }
    for (job, (there, stands, ..)) in jobs.iter().zip(done) {
        assert!(there && stands == 0, "{job:?}: stood {stands} times");
    }
}

impl<T> Work<T> {
    /// Waits until it's there.
    fn wait(&mut self) {
        if let Self::Coming(receive) = self {
            *self = Self::Done(receive.get().recv().ok());
        }
    }
}

/// Its lines and moves worked out on threads: it comes there as well.
#[test]
fn it_drives_with_its_ways_worked_out_on_threads() {
    let (terrain, net) = gerach();
    let mut dice = Dice(3);
    let begin = place(&net, &mut dice, |on, _| {
        net.point(on).distance(VILLAGE) < 500.0
    });
    const LATEST: u64 = 60;
    let desk = Desk::threads(2);
    let at = standing_at(&net, begin, true);
    let mut roamer = Roamer::new(&terrain, &net, &desk, CARS[0], at);
    let to = place(&net, &mut dice, |on, _| {
        (100.0..300.0).contains(&net.point(on).distance(at.0))
    });
    let to = net.point(to);
    roamer.driver.want(Some(Want::To { at: to, stop: true }));
    drive(
        &terrain,
        std::slice::from_mut(&mut roamer),
        120.0,
        &mut Cost::default(),
        |_, r| {
            // (Its steps go far quicker than the clock, and the threads get as little of a busy
            // machine as there is: none comes more than so many steps late.)
            let driver = &mut r[0].driver;
            if driver.step > LATEST
                && let Some(pacing) = &mut driver.pacing
            {
                pacing.wait();
            }
            if let Some((due, work)) = &mut driver.work
                && driver.step > *due + LATEST
            {
                work.wait();
            }
            driver.arrived()
        },
    );
    assert!(
        roamer.driver.arrived() && roamer.at().distance(to) < 6.0,
        "at {:.0}",
        roamer.at()
    );
}

/// Along a race's route given as its way it's within a few percent of the race's driver, dry
/// and soaked, and takes about as long as it's reckoned to.
#[test]
fn a_given_way_takes_about_as_long_as_a_race() {
    let jobs = [None, Some(rain())];
    let times = in_parallel(&jobs, |climate| {
        against_a_racer("Geracher Dorfrunde", CARS[0], *climate)
    });
    for (raced, took, reckoned) in times {
        assert!(
            (took / raced - 1.0).abs() < 0.04,
            "raced in {raced} s, roamed in {took} s"
        );
        assert!(
            (took / reckoned - 1.0).abs() < 0.2,
            "in {took} s, reckoned {reckoned} s"
        );
    }
}

/// Told its way anew again and again, from the road it's on, it drives on as if it had been told
/// once: no road left out, nor turned round on.
#[test]
fn a_way_told_anew_is_driven_on() {
    let (terrain, net) = gerach();
    let course = super::super::tests::user_course(&terrain, "Geracher Dorfrunde", 1);
    let legs = legs_of(&net, &course);
    let took = in_parallel(&[false, true], |&anew| {
        let at = course.grid(0);
        let setup = CarSetup::named(CARS[0]);
        let desk = Desk::here();
        let mut all = [Roamer::of(&terrain, &net, &desk, CARS[0], setup, at, None)];
        all[0].driver.want(Some(Want::Along(legs.clone())));
        let (mut last, mut passed, mut told, mut left) = (all[0].at(), 0, 0.0, 0);
        let took = drive(
            &terrain,
            &mut all,
            600.0,
            &mut Cost::default(),
            |time, r| {
                let at = r[0].at();
                if passed < course.gates.len() && course.gates[passed].crossed(last, at) {
                    passed += 1;
                }
                last = at;
                if anew && time > told + 0.7 {
                    told = time;
                    let on = r[0].driver.on().map(|(leg, _)| leg);
                    left += (legs[left..].iter())
                        .position(|leg| Some(*leg) == on)
                        .unwrap_or(0);
                    r[0].driver.want(Some(Want::Along(legs[left..].to_vec())));
                }
                passed == course.gates.len() || r[0].standing > 30.0
            },
        );
        assert_eq!(
            passed,
            course.gates.len(),
            "gates passed, told anew: {anew}"
        );
        took
    });
    assert!(
        (took[1] / took[0] - 1.0).abs() < 0.03,
        "{} s told once, {} s told anew",
        took[0],
        took[1]
    );
}

mod open;
pub(in super::super) mod yardstick;
