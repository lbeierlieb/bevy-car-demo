//! Tractors working fields (user's decisions: rare; slowly up and down in strips across a
//! field, the crops as they are, then off by the road; server-driven, so everyone sees
//! the same, and solid as any traffic).
//!
//! A field tractor works a `Plot`: a rectangle of one field (cells of one field class,
//! `land_class`) beside a two-way road it may drive (`tractor::may_drive`, not a
//! single-lane one), on the right of one of its legs, clear of other roads, fences,
//! hedges, houses and trees. It works it in strips `STRIP` apart (its cultivator's
//! width) along the road, from the far side towards the road, turning in the headlands
//! (`HEADLAND`) with a bulb turn (`turn`: the strips are closer than it can turn round),
//! at `WORK_SPEED` (`TURN_SPEED` in the turns), then leaves across the field's edge onto
//! the leg's lane (`Work::exit` on), waiting there until the road is clear (`clear`), and
//! drives on as any tractor (`TrafficCar::drive_off`, keeping its cultivator). It holds
//! for anything in its way (`blocked`). Its front axle follows the work's line and the
//! rear is dragged after it, as a driver's.
//!
//! Where: within the ring cars appear in round a player (`Spawner::field_spots`, the
//! plots found once per spot and kept), seldom (`due`: at most one round a player, in
//! `FIELD_CHANCE` of the `FIELD_WINDOW`s, by day), starting mid-work (a strip picked at
//! random in the first half).

use super::*;
use crate::maths;
use crate::terrain::format::class;

/// The strips are this far apart (m, the cultivator's width); the headland at each end of
/// them is this deep (m: the bulb turn's reach and the tractor's front), the tightest
/// radius it turns at (m).
pub(super) const STRIP: f32 = 3.0;
const HEADLAND: f32 = 14.0;
const RADIUS: f32 = 4.5;
/// The first strip's side is this far right of the lane's middle (m).
const NEAR: f32 = 9.0;
/// The plots tried at a spot, longest first: their length along the road (m) and their
/// number of strips.
const LENGTHS: [f32; 4] = [180.0, 140.0, 100.0, 70.0];
const STRIPS: [usize; 4] = [16, 12, 8, 6];
/// The way out: from the last strip's end to the lane over this far along it (m).
const EXIT: f32 = 30.0;
/// How fast it works, turns and goes out onto the road (m/s), how quickly it speeds up
/// and slows down (m/s²). Guesses (user's decision: slowly).
pub(super) const WORK_SPEED: f32 = 10.0 / 3.6;
const TURN_SPEED: f32 = 1.6;
const EXIT_SPEED: f32 = 3.0;
const PULL: f32 = 0.5;
const SLOW: f32 = 1.2;
/// The road is clear for it to come out when nothing is within this of where it joins
/// the lane coming towards it, nor this near it at all (m).
const CLEAR_FAR: f32 = 120.0;
const CLEAR_NEAR: f32 = 15.0;
/// It waits for the road this far before the lane (m along its line).
const WAIT_BEFORE: f32 = 12.0;
/// Round each player a field tractor works in this share of the windows of this long
/// (s), by day (the server's clock: from this hour to this one). Guesses (user's
/// decision: rare).
const FIELD_CHANCE: f32 = 0.35;
const FIELD_WINDOW: f64 = 600.0;
const FIELD_HOURS: (f64, f64) = (7.0, 20.0);
/// It looks for a plot round a player at most this often (s).
pub(super) const FIELD_TRIES: f64 = 5.0;

/// A rectangle of a field by a road, worked in strips: `u` along the lane's direction at
/// `s` (from there), `v` to its right.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plot {
    /// The leg it leaves onto, and where along its lane the rectangle starts.
    pub(super) leg: Leg,
    pub(super) s: f32,
    origin: Vec2,
    along: Vec2,
    right: Vec2,
    /// Its length along the road (m) and number of strips.
    pub(super) length: f32,
    pub(super) strips: usize,
    /// The field's class.
    pub(super) class: u8,
}

impl Plot {
    fn at(&self, u: f32, v: f32) -> Vec2 {
        self.origin + self.along * u + self.right * v
    }

    /// Where `p` is in it (u, v).
    pub(super) fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.origin;
        Vec2::new(d.dot(self.along), d.dot(self.right))
    }

    /// The middle of strip `i` (0 the farthest from the road) across it (v, m).
    pub(super) fn strip(&self, i: usize) -> f32 {
        NEAR + (self.strips - i) as f32 * STRIP - STRIP / 2.0
    }

    /// Its middle.
    pub(super) fn middle(&self) -> Vec2 {
        self.at(self.length / 2.0, self.width() / 2.0)
    }

    /// Its far side's v (m).
    pub(super) fn width(&self) -> f32 {
        NEAR + self.strips as f32 * STRIP
    }

    /// Whether `p` is in the field it works (with the headlands round its strips: the
    /// turns' reach) with `margin` more (m).
    #[cfg(test)]
    pub(super) fn contains(&self, p: Vec2, margin: f32) -> bool {
        let q = self.local(p);
        (-margin..=self.length + margin).contains(&q.x)
            && (NEAR - 2.0 - margin..=self.width() + RADIUS + margin).contains(&q.y)
    }

    /// Strip `i`'s way along: along the road (true) or back. The last, by the road, goes
    /// along it, the way it leaves.
    pub(super) fn forward(&self, i: usize) -> bool {
        (self.strips - 1 - i).is_multiple_of(2)
    }

    /// Where along the leg's lane its way out joins it.
    fn join(&self) -> f32 {
        self.s + self.length - HEADLAND + EXIT
    }
}

/// The fences' straight pieces by the cells of a grid (`FENCE_CELL` square) their bounds
/// reach into, for `fenced` to look only at those near (scanning all of a map's fences,
/// tens of thousands with the gardens', took up to most of a second for one plot on the
/// server's thread). Built once for the map (`Spawner`).
pub(super) struct FenceGrid {
    cells: HashMap<(i32, i32), Vec<(Vec2, Vec2)>>,
}

const FENCE_CELL: f32 = 64.0;

impl FenceGrid {
    pub(super) fn new(terrain: &Terrain) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<(Vec2, Vec2)>> = HashMap::new();
        for fence in &terrain.fences {
            for w in fence.points.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (low, high) = (fence_cell(a.min(b)), fence_cell(a.max(b)));
                for x in low.0..=high.0 {
                    for z in low.1..=high.1 {
                        cells.entry((x, z)).or_default().push((a, b));
                    }
                }
            }
        }
        Self { cells }
    }

    /// The pieces in the cells within `reach` of `p` (some more than once).
    fn near(&self, p: Vec2, reach: f32) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        let (low, high) = (fence_cell(p - reach), fence_cell(p + reach));
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |z| (x, z)))
            .filter_map(|key| self.cells.get(&key))
            .flatten()
            .copied()
    }
}

fn fence_cell(p: Vec2) -> (i32, i32) {
    let c = (p / FENCE_CELL).floor();
    (c.x as i32, c.y as i32)
}

/// The plot on the right of `leg` from `s` along its lane, if there's one: the longest
/// and widest that fits (clear of the fences in `fences`, the map's).
pub(super) fn plot(
    network: &Network,
    terrain: &Terrain,
    fences: &FenceGrid,
    leg: Leg,
    s: f32,
) -> Option<Plot> {
    let edge = &network.edges[leg.edge as usize];
    if !tractor::may_drive(edge) || edge.single || edge.roundabout || !network.legal(leg) {
        return None;
    }
    let lane = network.lane(leg);
    let along = lane.direction(s);
    let right = Vec2::new(-along.y, along.x);
    let origin = lane.point(s);
    let class = terrain.land_class(origin.x + right.x * 30.0, origin.y + right.y * 30.0);
    if !(class::FARMLAND..=class::GREEN_CROP).contains(&class) {
        return None;
    }
    for length in LENGTHS {
        for strips in STRIPS {
            let plot = Plot {
                leg,
                s,
                origin,
                along,
                right,
                length,
                strips,
                class,
            };
            if s < 20.0 || plot.join() > lane.length() - 20.0 {
                continue;
            }
            if fits(terrain, fences, &plot) && exit_clear(network, terrain, fences, &plot) {
                return Some(plot);
            }
        }
    }
    None
}

/// Whether the plot is all one field, clear of roads, fences, houses and trees.
fn fits(terrain: &Terrain, fences: &FenceGrid, plot: &Plot) -> bool {
    let (v0, v1) = (NEAR - 2.0, plot.width() + RADIUS);
    let step = 4.0;
    let mut u = 0.0;
    while u <= plot.length {
        let mut v = v0;
        while v <= v1 {
            let p = plot.at(u, v);
            if terrain.land_class(p.x, p.y) != plot.class
                || terrain.road_edge(p, 6.0).0 < 3.0
                || !terrain.inside(p.x, p.y)
            {
                return false;
            }
            v += step;
        }
        u += step;
    }
    // Houses and trees (once built), fences and hedges.
    let middle = plot.at(plot.length / 2.0, (v0 + v1) / 2.0);
    let reach = Vec2::new(plot.length, v1 - v0).length() / 2.0 + 5.0;
    let inside = |p: Vec2, margin: f32| {
        let q = plot.local(p);
        (-margin..=plot.length + margin).contains(&q.x)
            && (v0 - margin..=v1 + margin).contains(&q.y)
    };
    if (terrain.obstacles.near(middle, reach)).any(|o| inside(o.center, o.half.max_element() + 1.0))
    {
        return false;
    }
    !fenced(fences, middle, reach, &inside)
}

/// Whether a fence near `middle` (within `reach`, which holds all that's `inside`) has a
/// point `inside` (sampled every metre or two along it).
fn fenced(
    fences: &FenceGrid,
    middle: Vec2,
    reach: f32,
    inside: &dyn Fn(Vec2, f32) -> bool,
) -> bool {
    fences.near(middle, reach).any(|(a, b)| {
        if a.distance(middle).min(b.distance(middle)) > reach + a.distance(b) {
            return false;
        }
        let n = (a.distance(b) / 1.5).ceil().max(1.0) as usize;
        (0..=n).any(|k| inside(a.lerp(b, k as f32 / n as f32), 1.0))
    })
}

/// Whether its way out (from the last strip's end to the lane) crosses no fence, house
/// or tree, nor another road.
fn exit_clear(network: &Network, terrain: &Terrain, fences: &FenceGrid, plot: &Plot) -> bool {
    let points = exit_points(network, plot);
    let near = |q: Vec2| move |p: Vec2, margin: f32| p.distance(q) < 2.0 + margin;
    points.iter().all(|&p| {
        !(terrain.obstacles.near(p, 4.0)).any(|o| o.center.distance(p) < o.half.max_element() + 2.0)
            && !fenced(fences, p, 4.0, &near(p))
    })
}

/// Its way out: from the last strip's end at the headland, curving onto the lane where it
/// joins it, along the lane's direction there.
fn exit_points(network: &Network, plot: &Plot) -> Vec<Vec2> {
    let lane = network.lane(plot.leg);
    let start = plot.at(plot.length - HEADLAND, plot.strip(plot.strips - 1));
    let (end, direction) = (lane.point(plot.join()), lane.direction(plot.join()));
    let reach = EXIT / 2.5;
    let [p0, p1, p2, p3] = [
        start,
        start + plot.along * reach,
        end - direction * reach,
        end,
    ];
    (1..=30)
        .map(|k| {
            let t = k as f32 / 30.0;
            let m = 1.0 - t;
            p0 * m * m * m + p1 * 3.0 * m * m * t + p2 * 3.0 * m * t * t + p3 * t * t * t
        })
        .collect()
}

/// A turn from a strip's end (at the origin, going along `x`) round into the next strip
/// `gap` away (along `y`, going back): a half circle where the gap allows `RADIUS`, else
/// a bulb turn (out away from it, round the long way, in). Points every half metre or
/// so, the first past the start.
fn turn(gap: f32) -> Vec<Vec2> {
    let mut points = Vec::new();
    let mut arc = |centre: Vec2, radius: f32, from: f32, to: f32| {
        let n = ((to - from).abs() * radius / 0.5).ceil().max(1.0) as usize;
        for k in 1..=n {
            let a = from + (to - from) * k as f32 / n as f32;
            points.push(centre + radius * Vec2::from_angle(a));
        }
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    if gap >= 2.0 * RADIUS {
        arc(Vec2::new(0.0, gap / 2.0), gap / 2.0, -FRAC_PI_2, FRAC_PI_2);
    } else {
        let r = RADIUS;
        let x = (4.0 * r * r - maths::powi(gap / 2.0 + r, 2)).sqrt();
        let a = maths::atan2(gap / 2.0 + r, x);
        arc(Vec2::new(0.0, -r), r, FRAC_PI_2, a);
        arc(Vec2::new(x, gap / 2.0), r, a - PI, PI - a);
        arc(Vec2::new(0.0, gap + r), r, -a, -FRAC_PI_2);
    }
    points
}

/// A line it follows: points, their distance from the first, and the speed it goes
/// there (m/s).
#[derive(Default)]
struct Line {
    points: Vec<Vec2>,
    at: Vec<f32>,
    speeds: Vec<f32>,
}

impl Line {
    fn push(&mut self, p: Vec2, speed: f32) {
        if let Some(&last) = self.points.last() {
            let step = last.distance(p);
            if step < 1e-3 {
                return;
            }
            self.at.push(self.at.last().unwrap() + step);
        } else {
            self.at.push(0.0);
        }
        self.points.push(p);
        self.speeds.push(speed);
    }

    fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The point `d` along it (straight on past its ends) and its direction there.
    fn point(&self, d: f32) -> (Vec2, Vec2) {
        let n = self.points.len();
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let (a, b) = (self.points[i], self.points[i + 1]);
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = (d - self.at[i]) / span;
        let direction = (b - a).normalize_or(Vec2::Y);
        let t = if (i == 0 && t < 0.0) || (i == n - 2 && t > 1.0) {
            t
        } else {
            t.clamp(0.0, 1.0)
        };
        (a + (b - a) * t, direction)
    }
}

/// A tractor at work in a field (`TrafficCar::work`).
pub(super) struct Work {
    pub(super) plot: Plot,
    line: Line,
    /// How far its front axle is along the line (m), its rear axle, its speed (m/s).
    pub(super) along: f32,
    rear: Vec2,
    pub(super) speed: f32,
    /// Where along the line the way out begins (m).
    exit: f32,
    pub(super) shifter: Shifter,
    pub(super) braking: bool,
    /// Waiting for the road to clear.
    pub(super) waiting: bool,
    seed: u64,
}

impl Work {
    /// The work from strip `first` on: up and down the strips, the turns, the way out.
    fn new(network: &Network, plot: Plot, first: usize, seed: u64) -> Self {
        let mut line = Line::default();
        let (start, end) = (HEADLAND, plot.length - HEADLAND);
        for i in first..plot.strips {
            let v = plot.strip(i);
            let (from, to) = if plot.forward(i) {
                (start, end)
            } else {
                (end, start)
            };
            let mut u = from;
            let step: f32 = if to > from { 2.0 } else { -2.0 };
            while (to - u) * step.signum() > 0.0 {
                line.push(plot.at(u, v), WORK_SPEED);
                u += step;
            }
            line.push(plot.at(to, v), WORK_SPEED);
            if i + 1 < plot.strips {
                // Round into the next strip, nearer the road.
                let heading = plot.along * step.signum();
                let toward = -plot.right;
                let corner = plot.at(to, v);
                for q in turn(STRIP) {
                    line.push(corner + heading * q.x + toward * q.y, TURN_SPEED);
                }
            }
        }
        let exit = line.length();
        for p in exit_points(network, &plot) {
            line.push(p, EXIT_SPEED);
        }
        let (front, direction) = line.point(0.0);
        Self {
            plot,
            line,
            along: 0.0,
            rear: front - direction * tractor::WHEELBASE,
            speed: WORK_SPEED,
            exit,
            shifter: Shifter::new(Powertrain::tractor(), 0.0),
            braking: false,
            waiting: false,
            seed,
        }
    }

    /// Whether it's on its way out (to the road).
    pub(super) fn leaving(&self) -> bool {
        self.along >= self.exit
    }
}

impl TrafficCar {
    /// A tractor with its cultivator working `plot` from strip `first`, in a paint picked
    /// by `rng`.
    pub(super) fn field_tractor(
        (network, terrain): (&Network, &Terrain),
        plot: Plot,
        first: usize,
        rng: &mut Rng,
    ) -> Self {
        let mut car = tractor::tractor(tractor::paint(rng), true);
        let work = Work::new(network, plot, first, rng.0);
        let (front, rear) = (work.line.point(0.0).0, work.rear);
        car.body.position.y = f32::NEG_INFINITY;
        car.place(terrain, front, rear, work.speed, 0.0);
        car.work = Some(Box::new(work));
        car
    }
}

/// Whether something of `vehicles` (not `me`) is in its way within `reach` along its line.
fn blocked(work: &Work, vehicles: &[Vehicle], me: usize, reach: f32) -> bool {
    let mine = &vehicles[me];
    let mut d = work.along + 1.0;
    while d <= work.along + reach {
        let (p, _) = work.line.point(d);
        let room =
            |other: &Vehicle| mine.half_width + other.half_width.max(other.half_length) + 0.5;
        if (vehicles.iter().enumerate()).any(|(j, other)| {
            j != me
                && other.realm == mine.realm
                && other.at.distance(p) < room(other)
                && other.may_reach(mine.at, mine.height)
        }) {
            return true;
        }
        d += 1.0;
    }
    false
}

/// Whether the road is clear where it comes out onto `leg`'s lane at `join`: nothing
/// near, nothing coming towards it along the road.
fn clear(network: &Network, plot: &Plot, vehicles: &[Vehicle], me: usize) -> bool {
    let lane = network.lane(plot.leg);
    let p = lane.point(plot.join());
    let height = network.height(plot.leg, plot.join());
    vehicles.iter().enumerate().all(|(j, other)| {
        let d = other.at.distance(p);
        j == me
            || other.realm != vehicles[me].realm
            || !other.may_reach(p, height)
            || (d > CLEAR_NEAR && (d > CLEAR_FAR || other.velocity.dot(p - other.at) <= 0.0))
    })
}

/// A field tractor's step: along its line at the speed there (slowing in time for the
/// turns), holding for anything in its way and for the road at the way out; at its end,
/// it drives off along the road as any tractor.
pub(super) fn work(
    car: &mut TrafficCar,
    me: usize,
    vehicles: &[Vehicle],
    network: &Network,
    terrain: &Terrain,
    dt: f32,
) {
    let mass = car.body.mass;
    let grade = (car.body.rotation * Vec3::NEG_Z).y;
    let Some(work) = car.work.as_mut() else {
        return;
    };
    let line = &work.line;
    // The fastest it may go here and still slow down in time.
    let first = line
        .at
        .partition_point(|&a| a <= work.along)
        .saturating_sub(1);
    let mut allowed = f32::INFINITY;
    for k in first..line.points.len() {
        let d = (line.at[k] - work.along).max(0.0);
        if d > 30.0 {
            break;
        }
        allowed = allowed.min((maths::powi(line.speeds[k], 2) + 2.0 * SLOW * d).sqrt());
    }
    // Holding for what's in its way, and before the road until it's clear.
    let stopping = work.speed * work.speed / (2.0 * SLOW) + 6.0;
    let wait_at = line.length() - WAIT_BEFORE;
    work.waiting = work.along < wait_at
        && work.along + stopping >= wait_at
        && !clear(network, &work.plot, vehicles, me);
    if work.waiting {
        let d = (wait_at - work.along - 0.3).max(0.0);
        allowed = allowed.min((2.0 * SLOW * d).sqrt());
    }
    if blocked(work, vehicles, me, stopping) {
        allowed = 0.0;
    }
    let v = work.speed;
    let wanted = if allowed > v {
        PULL.min((allowed - v) / dt.max(1e-6))
    } else {
        ((allowed - v) / dt.max(1e-6)).max(-HARDEST_BRAKING)
    };
    work.speed = (v + wanted * dt).max(0.0);
    let acceleration = (work.speed - v) / dt.max(1e-6);
    work.braking = acceleration < -0.3 || work.speed < STANDING;
    work.shifter
        .step(mass, work.speed, (acceleration, acceleration), grade, dt);
    let old = (line.point(work.along).0 - work.rear).normalize_or(Vec2::Y);
    work.along += work.speed * dt;
    let (front, direction) = line.point(work.along);
    let wheelbase = car.wheels.wheelbase;
    let rear = front - (front - work.rear).normalize_or(-direction) * wheelbase;
    let heading = (front - rear).normalize_or(direction);
    work.rear = rear;
    let yaw_rate = -old.angle_to(heading) / dt.max(1e-6);
    let speed = work.speed;
    let done = work.along >= work.line.length();
    car.steer = -heading.angle_to(direction);
    car.rolled += speed * dt;
    car.place(terrain, front, rear, speed, yaw_rate);
    // On the lane: a tractor on the road from now on.
    if done {
        let work = car.work.take().unwrap();
        let (plot, seed, shifter) = (work.plot, work.seed, work.shifter);
        let world = (network, terrain);
        car.drive_off(
            world,
            (plot.leg, plot.join()),
            Temperament::tractor(),
            (seed, shifter),
        );
        if let Some(driver) = car.driver.as_mut() {
            driver.speed = speed;
        }
    }
}

/// Whether a field tractor works round a player at `cell` (its square of `CELL` m) in the
/// window `time` (s) is in, at `hour` of the server's day (if there's a clock).
pub(super) fn due(time: f64, cell: (i32, i32), hour: Option<f64>) -> bool {
    if hour.is_some_and(|h| !(FIELD_HOURS.0..FIELD_HOURS.1).contains(&h.rem_euclid(24.0))) {
        return false;
    }
    let window = (time / FIELD_WINDOW).floor() as u32;
    let key = window.wrapping_mul(0x9e37_79b9)
        ^ (cell.0 as u32).wrapping_mul(0x85eb_ca6b)
        ^ (cell.1 as u32).wrapping_mul(0xc2b2_ae35);
    crate::terrain::hash(key) < FIELD_CHANCE
}
