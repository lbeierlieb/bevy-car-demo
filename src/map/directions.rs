//! Directions: the way to a place chosen on the map (M: a click, or "Set destination" at its
//! cross), drawn on it and on the minimap, worked out again once the car has left it. The
//! client's alone: nothing of it goes to the server.
//!
//! The way is the quickest (`Times`: the traffic's speeds, one-way roads their way only) along the
//! roads' graph (`road_graph`), which is made when the first destination is set. Both are done
//! on a thread of their own, or, on the web, which has none, in `BUDGET` a frame (`Finding`).
//! Each frame only finds the car on the stretch of the way round where it was (`Route::follow`).

use std::sync::Arc;
use std::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;

use super::{MARK_RADIUS, MapClicked, MapLine, MapLines, MapMark, MapMarks, MapTarget};
use super::{MapTargets, MapView};
use crate::car::Car;
use crate::events::objects::MAP_KEY as EVENT;
use crate::input::WheelInput;
use crate::net::{Connection, Status};
use crate::road_graph::{Building, Graph, Leg, OnRoad, Search, Weigh, along_segment};
use crate::terrain::{EDGE_BARRICADES, Outline, Road, RoadClass, Shared, Terrain};
use crate::traffic::network::{self, Houses};

/// The key of what it puts on the maps.
const KEY: &str = "directions";
/// The way: a violet no ground, road or race's route has, edged in dark; its width, and that
/// of the lines off the roads (points).
const COLOR: [u8; 3] = [205, 70, 255];
const EDGE: [u8; 3] = [45, 8, 66];
const WIDTH: f32 = 4.5;
const THIN: f32 = 2.0;

/// A click this near a mark or the destination means it (screen points).
const PICK: f32 = 14.0;
/// This near the destination one is there (m).
const ARRIVED: f32 = 30.0;
/// Farther from the way than `OFF_WAY`, or back along it by more than `BACK` (m), for `OFF_FOR`
/// (s): it's worked out again, but only `AGAIN` or more from where it last was (m), and at once
/// if the car was put somewhere else (`ELSEWHERE`).
const OFF_WAY: f32 = 30.0;
const BACK: f32 = 60.0;
const OFF_FOR: f32 = 1.0;
const AGAIN: f32 = 40.0;
const ELSEWHERE: f32 = 300.0;
/// Without a way from here, it's looked for again this far on (m).
const RETRY: f32 = 200.0;
/// Farther than this from the road a thin line leads there (m).
const OFF_ROAD: f32 = 15.0;
/// The car is looked for on the way from this far behind where it was to this far ahead (m); a
/// place on it this much farther from there than another must be a metre nearer to the car (m),
/// so where the way crosses itself it goes on along it.
const BEHIND: f32 = 80.0;
const AHEAD: f32 = 150.0;
const JUMPED: f32 = 10.0;

/// The web's time a frame for making the graph and searching.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const BUDGET: Duration = Duration::from_millis(1);
/// Steps (a road, a node) between looks at the clock.
const PER_LOOK: usize = 8;

/// The graph's roads are thinned to within this (m), as the map's (`super::TOLERANCES`): a
/// fifteenth of the points.
const THINNED: f32 = 0.5;
/// What one drives at most on what the traffic leaves out or takes slowly (m/s): farm and
/// forest tracks and unpaved roads, service roads and parking aisles, living streets, roads too
/// narrow for two.
const TRACK: f32 = 20.0 / 3.6;
const SERVICE: f32 = 20.0 / 3.6;
const LIVING: f32 = 15.0 / 3.6;
const NARROW: (f32, f32) = (3.5, 40.0 / 3.6);
/// A turn sharper than the first cosine costs its time, one back on itself (the second) that
/// (s): a hairpin into a slip lane meant for the other way.
const CORNER: (f32, f32) = (0.6, 4.0);
const HAIRPIN: (f32, f32) = (-0.5, 45.0);
/// The way a stretch leaves its node is measured over this far (m).
const LEAVING: f32 = 8.0;
/// Setting off against the way the car stands costs this much (s).
const TURN_ROUND: f32 = 25.0;
/// Where it stands across the road (cosine), either way is as good.
const ACROSS: f32 = 0.3;
/// Among the roads near the car one across its heading counts this much farther (m), a one-way
/// road against it twice as much.
const NOT_OURS: f32 = 6.0;

pub struct DirectionsPlugin;

impl Plugin for DirectionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Directions>()
            .add_systems(Update, (choose, follow).chain());
    }
}

/// The destination and the way there.
#[derive(Resource, Default)]
pub struct Directions {
    destination: Option<Destination>,
    /// The map all of this is on (its fingerprint).
    map: u64,
    roads: Option<Arc<Roads>>,
    finding: Option<Work>,
    route: Option<Route>,
    /// Where the way was last looked for from.
    asked: Vec2,
    /// There's none from there.
    none: bool,
    /// How long the car has been off it (s).
    lost: f32,
    /// A destination may be set now, and what there is is shown: not in an event with a way
    /// or marks of its own, nor off a server.
    pub open: bool,
    said: Said,
    caption: String,
}

struct Destination {
    at: Vec2,
    /// The shop's or event's, if it's one's mark.
    name: String,
}

/// What `Directions::caption` says.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Said {
    #[default]
    Nothing,
    Finding,
    NoWay,
    /// Metres to go, as shown.
    Left(u32),
}

impl Directions {
    /// The destination's name and how far it still is (or that it's being looked for, or that
    /// there's no way), if there's one to show.
    pub fn shown(&self) -> Option<(&str, &str)> {
        let destination = self.destination.as_ref().filter(|_| self.open)?;
        Some((&destination.name, &self.caption))
    }

    /// What the map says a click does.
    fn click(&self) -> Option<&'static str> {
        self.open.then_some(match self.destination {
            None => "set destination",
            Some(_) => "set destination (on it: clear)",
        })
    }

    /// No destination any more.
    pub fn clear(&mut self) {
        self.destination = None;
        self.route = None;
        self.none = false;
    }

    /// To `at` on the map drawn at `scale` metres a point: a mark near it if there is one;
    /// clears it if it's the destination already.
    fn choose(&mut self, at: Vec2, scale: f32, marks: &MapMarks) {
        let near = PICK * scale;
        let set = (self.destination.as_ref()).is_some_and(|d| d.at.distance(at) <= near);
        self.clear();
        if set {
            return;
        }
        let mark = (marks.iter())
            .map(|mark| (mark, mark.at.distance(at)))
            .filter(|(_, off)| *off <= near)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        self.destination = Some(match mark {
            Some((mark, _)) => Destination {
                at: mark.at,
                name: mark.label.clone(),
            },
            None => Destination {
                at,
                name: "Destination".into(),
            },
        });
    }

    /// `dt` later, the car at `at` heading `heading` (none: it isn't driving): there, or the
    /// way looked for if there's none or it's left. Whether the lines are to be put on the maps
    /// anew.
    fn go_on(&mut self, car: Option<(Vec2, Vec2)>, terrain: &Terrain, dt: f32) -> bool {
        let mut new = false;
        if let Some(found) = self.finding.as_mut().and_then(Work::poll) {
            self.finding = None;
            match found {
                Ok(found) => {
                    self.roads = Some(found.roads);
                    // (Not another one's, chosen meanwhile.)
                    if self.destination.as_ref().is_some_and(|d| d.at == found.to) {
                        self.none = found.route.is_none();
                        self.route = found.route;
                        self.lost = 0.0;
                        new = true;
                        if let (Some(route), Some((at, _))) = (&mut self.route, car) {
                            route.locate(at);
                        }
                    }
                }
                Err(why) => {
                    warn!("No directions: {why}");
                    self.none = true;
                }
            }
        }
        let (Some(destination), Some((at, heading))) = (&self.destination, car) else {
            return new;
        };
        let to = destination.at;
        if at.distance(to) < ARRIVED {
            self.clear();
            return true;
        }
        let moved = self.asked.distance(at);
        let wanted = match &mut self.route {
            Some(route) => {
                route.follow(at);
                self.lost = if route.left_by(at) {
                    self.lost + dt
                } else {
                    0.0
                };
                moved > AGAIN && (self.lost > OFF_FOR || self.lost > 0.0 && route.off > ELSEWHERE)
            }
            None => !self.none || moved > RETRY,
        };
        if wanted && self.finding.is_none() {
            self.asked = at;
            self.finding = Some(Work::start(Finding::new(
                match &self.roads {
                    Some(roads) => Making::Made(roads.clone()),
                    None => Making::Of(Box::new(Unmade::new(terrain))),
                },
                (at, heading),
                to,
            )));
        }
        new
    }

    /// What there is to say now.
    fn say(&mut self) {
        let said = match (&self.destination, &self.route) {
            (None, _) => Said::Nothing,
            (_, Some(route)) => Said::Left(rounded(route.left())),
            _ if self.none => Said::NoWay,
            _ => Said::Finding,
        };
        if said == self.said {
            return;
        }
        self.said = said;
        self.caption = match said {
            Said::Nothing => String::new(),
            Said::Finding => "Finding the way…".into(),
            Said::NoWay => "No way there by road".into(),
            Said::Left(m) if m < 1000 => format!("{m} m"),
            Said::Left(m) => format!("{}.{} km", m / 1000, m % 1000 / 100),
        };
    }
}

/// A distance as it's shown: to 10 m, from a kilometre on to 100 m.
fn rounded(metres: f32) -> u32 {
    let to = if metres < 995.0 { 10.0 } else { 100.0 };
    ((metres / to).round() * to) as u32
}

/// A click on the map, or "Set destination" at the cross in its middle.
fn choose(
    mut clicks: MessageReader<MapClicked>,
    wheel: Option<Res<WheelInput>>,
    view: Res<MapView>,
    marks: Res<MapMarks>,
    mut directions: ResMut<Directions>,
) {
    let (center, scale) = view.center_scale();
    let clicked = clicks.read().last().map(|click| click.0);
    let pressed = view.open && wheel.is_some_and(|wheel| wheel.map_destination);
    if let Some(at) = clicked.or(pressed.then_some(center))
        && directions.open
    {
        directions.choose(at, scale, &marks);
    }
}

/// Follows the car along the way and puts it on the maps.
#[allow(clippy::too_many_arguments)]
fn follow(
    connection: Option<Res<Connection>>,
    terrain: Res<Terrain>,
    time: Res<Time>,
    cars: Query<(&Car, &Transform)>,
    mut view: ResMut<MapView>,
    mut directions: ResMut<Directions>,
    (mut lines, mut marks, mut targets): (ResMut<MapLines>, ResMut<MapMarks>, ResMut<MapTargets>),
) {
    let joined = (connection.as_deref()).filter(|c| matches!(c.status, Status::Joined { .. }));
    let directions = &mut *directions;
    if directions.map != terrain.fingerprint || joined.is_none() {
        *directions = Directions {
            map: terrain.fingerprint,
            ..default()
        };
    }
    let event = joined.is_some_and(|c| c.in_private_round())
        || lines.0.get(EVENT).is_some_and(|list| !list.is_empty())
        || marks.0.get(EVENT).is_some_and(|list| !list.is_empty())
        || targets.0.get(EVENT).is_some_and(|list| !list.is_empty());
    let was = std::mem::replace(
        &mut directions.open,
        joined.is_some() && !event && !terrain.roads.is_empty(),
    );
    // (Not while a rocket carries it.)
    let car = (cars.single().ok())
        .filter(|_| directions.open && joined.is_some_and(|c| c.trip.is_none()))
        .map(|(_, drawn)| {
            let ahead = (drawn.rotation * Vec3::NEG_Z).xz();
            (drawn.translation.xz(), ahead.normalize_or(Vec2::NEG_Y))
        });
    let new = directions.go_on(car, &terrain, time.delta_secs());
    directions.say();
    let click = directions.click();
    if view.click != click {
        view.click = click;
    }

    let shown = (directions.destination.as_ref()).filter(|_| directions.open);
    let Some(destination) = shown else {
        if marks.0.contains_key(KEY) {
            lines.0.remove(KEY);
            marks.0.remove(KEY);
            targets.0.remove(KEY);
        }
        return;
    };
    let put = (targets.0.get(KEY)).is_some_and(|list| list[0].at == destination.at);
    if !put {
        let (at, color) = (destination.at, COLOR);
        targets.0.insert(KEY, vec![MapTarget { at, color }]);
        let mark = MapMark {
            at,
            color,
            label: destination.name.clone(),
            label_below: f32::INFINITY,
            radius: MARK_RADIUS + 2.0,
        };
        marks.0.insert(KEY, vec![mark]);
    }
    match &directions.route {
        Some(route) => {
            if new || !put || !was || !lines.0.contains_key(KEY) {
                lines.0.insert(KEY, route.lines());
            }
            if let Some(list) = lines.0.get_mut(KEY) {
                route.draw(list, car.map(|(at, _)| at));
            }
        }
        None if lines.0.contains_key(KEY) => {
            lines.0.remove(KEY);
        }
        None => {}
    }
}

/// The way to the destination, and where on it the car is.
struct Route {
    points: Vec<Vec2>,
    /// How far along it each point is (m).
    along: Vec<f32>,
    /// The destination, off its end.
    to: Vec2,
    /// The segment the car is at (its first point's number), how far along the way that is, how
    /// far it has been, and how far off it the car is (m).
    segment: usize,
    s: f32,
    farthest: f32,
    off: f32,
}

impl Route {
    fn new(mut points: Vec<Vec2>, to: Vec2) -> Self {
        if points.len() == 1 {
            points.push(points[0]);
        }
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
        }
        Self {
            points,
            along,
            to,
            segment: 0,
            s: 0.0,
            farthest: 0.0,
            off: 0.0,
        }
    }

    /// Finds the car, at `at`, on all of it: it's just been worked out (from where the car was
    /// then).
    fn locate(&mut self, at: Vec2) {
        self.find(at, 0..self.points.len() - 1, 0.0);
        self.farthest = self.s;
    }

    /// Finds the car on the stretch round where it was.
    fn follow(&mut self, at: Vec2) {
        let last = self.points.len() - 1;
        let (from, to) = (self.s - BEHIND, self.s + AHEAD);
        let from = self.along.partition_point(|&s| s < from).max(1) - 1;
        let to = self.along.partition_point(|&s| s < to).clamp(1, last);
        self.find(at, from.min(last - 1)..to, 1.0 / JUMPED);
        self.farthest = self.farthest.max(self.s);
    }

    /// Finds the car on `segments`: the nearest, a metre along from where it was counting
    /// `jumped` off it.
    fn find(&mut self, at: Vec2, segments: std::ops::Range<usize>, jumped: f32) {
        let mut best = f32::INFINITY;
        let was = self.s;
        for i in segments {
            let (a, b) = (self.points[i], self.points[i + 1]);
            let t = along_segment(at, a, b);
            let off = at.distance(a.lerp(b, t));
            let s = self.along[i] + (self.along[i + 1] - self.along[i]) * t;
            let rank = off + (s - was).abs() * jumped;
            if rank < best {
                best = rank;
                (self.segment, self.s, self.off) = (i, s, off);
            }
        }
    }

    /// Where on it the car is.
    fn here(&self) -> Vec2 {
        let i = self.segment;
        let length = (self.along[i + 1] - self.along[i]).max(1e-6);
        self.points[i].lerp(self.points[i + 1], (self.s - self.along[i]) / length)
    }

    /// Whether the car at `at` is off it or going back along it.
    fn left_by(&self, at: Vec2) -> bool {
        // (Off the road's end, towards a destination off it, isn't off the way.)
        let end = self.points[self.points.len() - 1];
        let last = self.s >= self.along[self.along.len() - 1] - 1.0;
        let leaving = last && at.distance(self.to) <= end.distance(self.to) + OFF_WAY;
        self.off > OFF_WAY && !leaving || self.farthest - self.s > BACK
    }

    /// How far it still is (m).
    fn left(&self) -> f32 {
        let end = self.points.len() - 1;
        let off = |metres: f32| if metres > OFF_ROAD { metres } else { 0.0 };
        off(self.off) + self.along[end] - self.s + off(self.points[end].distance(self.to))
    }

    /// The lines on the maps: off the roads to the way and from it (thin), and the way.
    fn lines(&self) -> Vec<MapLine> {
        let end = self.points[self.points.len() - 1];
        let thin = |points| MapLine::new(points, COLOR, THIN).outlined(EDGE);
        let mut lines = vec![
            thin(Vec::new()),
            MapLine::new(self.points.clone(), COLOR, WIDTH).outlined(EDGE),
        ];
        if end.distance(self.to) > OFF_ROAD {
            lines.insert(0, thin(vec![end, self.to]));
        }
        lines
    }

    /// Drops what of the lines (`lines`) lies behind the car, and leads the car at `at` to the
    /// way.
    fn draw(&self, lines: &mut [MapLine], at: Option<Vec2>) {
        if let [.., lead, way] = lines {
            way.begin(self.segment, self.here());
            match at.filter(|_| self.off > OFF_ROAD) {
                Some(at) => *lead = MapLine::new(vec![at, self.here()], COLOR, THIN).outlined(EDGE),
                None if !lead.points().is_empty() => {
                    *lead = MapLine::new(Vec::new(), COLOR, THIN).outlined(EDGE);
                }
                None => {}
            }
        }
    }
}

/// The roads' graph, and how long each stretch takes.
#[derive(Default)]
struct Roads {
    graph: Graph,
    times: Times,
}

/// What a way costs: its time (s).
#[derive(Default)]
struct Times {
    /// Seconds a metre, by stretch (infinite: it's closed).
    pace: Vec<f32>,
    /// Whether its first and its last point lie beyond the map's edge barricades, by stretch:
    /// there's no way on from there.
    beyond: Vec<[bool; 2]>,
    /// `Road::oneway`, by stretch.
    oneway: Vec<i8>,
    /// The way it leaves its first and its last point (unit vectors), by stretch.
    leaves: Vec<[Vec2; 2]>,
}

impl Weigh for Times {
    const TURNS: bool = true;

    fn metre(&self, leg: Leg) -> f32 {
        let i = leg.stretch as usize;
        let against = if leg.forward { -1 } else { 1 };
        if self.oneway[i] == against {
            f32::INFINITY
        } else {
            self.pace[i]
        }
    }

    fn turn(&self, from: Leg, to: Leg) -> f32 {
        if self.beyond[from.stretch as usize][usize::from(from.forward)] {
            return f32::INFINITY;
        }
        // Back the same way is for the start alone (`TURN_ROUND`): elsewhere it's never quicker.
        if from.stretch == to.stretch && from.forward != to.forward {
            return f32::INFINITY;
        }
        let came = -self.leaves[from.stretch as usize][usize::from(from.forward)];
        let goes = self.leaves[to.stretch as usize][usize::from(!to.forward)];
        let straight = came.dot(goes);
        if straight < HAIRPIN.0 {
            HAIRPIN.1
        } else if straight < CORNER.0 {
            CORNER.1
        } else {
            0.0
        }
    }
}

impl Roads {
    /// Puts a stretch into the times.
    fn time(&mut self, roads: &[Road], houses: &Houses, outline: &Outline) {
        let stretch = &self.graph.stretches[self.times.pace.len()];
        let road = &roads[stretch.road as usize];
        let length = stretch.length();
        let count = (length / network::LIMIT_STEP).round() as usize + 1;
        let most = match road.class {
            _ if road.aisle => SERVICE,
            RoadClass::Track => TRACK,
            RoadClass::Service => SERVICE,
            RoadClass::LivingStreet => LIVING,
            _ if !road.kind.paved() => TRACK,
            _ if road.oneway == 0 && road.width < NARROW.0 => NARROW.1,
            _ => f32::INFINITY,
        };
        let pace: f32 = (0..count)
            .map(|i| {
                let at = || stretch.point(i as f32 * network::LIMIT_STEP);
                1.0 / network::speed(road, || houses.built_up(at())).min(most)
            })
            .sum();
        // (Between two junctions out over the edge and back in: closed by its barricades.)
        let out = |p: Vec2| !outline.within(p, EDGE_BARRICADES);
        let points = &stretch.points;
        let beyond = [out(points[0]), out(points[points.len() - 1])];
        let closed = beyond == [false; 2] && points.iter().any(|&p| out(p));
        let pace = if closed { f32::INFINITY } else { pace };
        self.times.pace.push(pace / count as f32);
        self.times.beyond.push(beyond);
        self.times.oneway.push(road.oneway);
        let reach = LEAVING.min(length);
        let (first, last) = (stretch.point(0.0), stretch.point(length));
        self.times.leaves.push([
            (stretch.point(reach) - first).normalize_or_zero(),
            (stretch.point(length - reach) - last).normalize_or_zero(),
        ]);
    }

    /// The road the car at `at` heading `heading` is on, or the nearest it might mean.
    fn under(&self, at: Vec2, heading: Vec2) -> Option<OnRoad> {
        let rank = |index: u32, i: usize, distance: f32| {
            let stretch = &self.graph.stretches[index as usize];
            let way = (stretch.points[i + 1] - stretch.points[i]).normalize_or_zero();
            let with = match self.times.oneway[index as usize] {
                0 => way.dot(heading).abs(),
                oneway => way.dot(heading) * f32::from(oneway),
            };
            let beside = (distance - stretch.width / 2.0).max(0.0);
            beside + 0.1 * distance + NOT_OURS * (1.0 - with)
        };
        self.graph.nearest(at, rank).map(|(on, _)| on)
    }

    /// What setting off along `on`'s stretch, and against it, costs a car heading `heading`.
    fn setting_off(&self, on: OnRoad, heading: Vec2) -> [f32; 2] {
        let stretch = &self.graph.stretches[on.stretch as usize];
        let way = (stretch.point(on.s + 1.0) - stretch.point(on.s - 1.0)).normalize_or_zero();
        match way.dot(heading) {
            with if with > ACROSS => [0.0, TURN_ROUND],
            with if with < -ACROSS => [TURN_ROUND, 0.0],
            _ => [0.0; 2],
        }
    }
}

/// The graph, made already or being made.
enum Making {
    Made(Arc<Roads>),
    Of(Box<Unmade>),
}

/// What the graph is made of, and what there is of it.
struct Unmade {
    roads: Shared<Road>,
    building: Building,
    /// The map's bounds and its houses' middles, then in a grid: where it's built up.
    bounds: (Vec2, Vec2),
    outline: Outline,
    middles: Vec<Vec2>,
    houses: Option<Houses>,
    made: Roads,
}

impl Unmade {
    fn new(terrain: &Terrain) -> Self {
        Self {
            roads: terrain.roads.clone(),
            building: Building::new(terrain.roads.clone(), Some(THINNED)),
            bounds: terrain.bounds(),
            outline: terrain.outline(),
            middles: Houses::middles_of(terrain),
            houses: None,
            made: Roads::default(),
        }
    }

    /// Goes on making it; the roads once they're made.
    fn step(&mut self) -> Option<Roads> {
        let Some(houses) = &self.houses else {
            if self.building.step() {
                self.made.graph = std::mem::take(&mut self.building.graph);
                let middles = std::mem::take(&mut self.middles);
                self.houses = Some(Houses::of(self.bounds, middles));
            }
            return None;
        };
        if self.made.times.pace.len() < self.made.graph.stretches.len() {
            self.made.time(&self.roads, houses, &self.outline);
            return None;
        }
        Some(std::mem::take(&mut self.made))
    }
}

/// A way being looked for: the graph made first if it isn't, then the search, in small steps.
struct Finding {
    roads: Making,
    /// Where the car is and heads.
    car: (Vec2, Vec2),
    to: Vec2,
    search: Option<Search>,
}

struct Found {
    roads: Arc<Roads>,
    to: Vec2,
    route: Option<Route>,
}

impl Finding {
    fn new(roads: Making, car: (Vec2, Vec2), to: Vec2) -> Self {
        Self {
            roads,
            car,
            to,
            search: None,
        }
    }

    /// Goes on for up to `budget`; what it came to, once it's done.
    fn go_on(&mut self, budget: Duration) -> Option<Found> {
        let start = Instant::now();
        loop {
            for _ in 0..PER_LOOK {
                if let Some(found) = self.step() {
                    return Some(found);
                }
            }
            if start.elapsed() >= budget {
                return None;
            }
        }
    }

    fn step(&mut self) -> Option<Found> {
        let roads = match &mut self.roads {
            Making::Made(roads) => roads,
            Making::Of(unmade) => {
                if let Some(roads) = unmade.step() {
                    self.roads = Making::Made(Arc::new(roads));
                }
                return None;
            }
        };
        let (graph, times) = (&roads.graph, &roads.times);
        let route = match &mut self.search {
            None => {
                let (at, heading) = self.car;
                let to = graph.nearest(self.to, |_, _, distance| distance);
                if let (Some(from), Some((to, _))) = (roads.under(at, heading), to) {
                    let first = roads.setting_off(from, heading);
                    self.search = Some(Search::new(graph, times, from, to, first));
                    return None;
                }
                None
            }
            Some(search) => {
                if !search.step(graph, times) {
                    return None;
                }
                (search.way(graph, times)).map(|way| Route::new(way.points, self.to))
            }
        };
        Some(Found {
            roads: roads.clone(),
            to: self.to,
            route,
        })
    }
}

/// A `Finding` at work: on a thread of its own.
#[cfg(not(target_arch = "wasm32"))]
struct Work(crate::net::map_file::Task<Found>);

#[cfg(not(target_arch = "wasm32"))]
impl Work {
    fn start(mut finding: Finding) -> Self {
        Self(crate::net::map_file::Task::spawn(move || {
            loop {
                if let Some(found) = finding.go_on(Duration::MAX) {
                    return found;
                }
            }
        }))
    }

    fn poll(&mut self) -> Option<Result<Found, String>> {
        self.0.poll()
    }
}

/// On the web a little a frame (`BUDGET`).
#[cfg(target_arch = "wasm32")]
struct Work(Box<Finding>);

#[cfg(target_arch = "wasm32")]
impl Work {
    fn start(finding: Finding) -> Self {
        Self(Box::new(finding))
    }

    fn poll(&mut self) -> Option<Result<Found, String>> {
        self.0.go_on(BUDGET).map(Ok)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const EAST: Vec2 = Vec2::X;
    const WEST: Vec2 = Vec2::NEG_X;
    /// Rothhof's street, and by Baunach's middle.
    const VILLAGE: Vec2 = Vec2::new(-2650.0, -1780.0);
    const BAUNACH: Vec2 = Vec2::new(645.0, 2572.0);
    /// The map's far end, by the motorway.
    const FAR: Vec2 = Vec2::new(11076.0, -9510.0);

    fn roads(terrain: &Terrain) -> Arc<Roads> {
        let mut unmade = Unmade::new(terrain);
        loop {
            if let Some(roads) = unmade.step() {
                return Arc::new(roads);
            }
        }
    }

    /// Gerach's, made once for all tests.
    fn gerach() -> &'static Arc<Roads> {
        static ROADS: std::sync::OnceLock<Arc<Roads>> = std::sync::OnceLock::new();
        ROADS.get_or_init(|| roads(&Terrain::baked()))
    }

    fn find(roads: &Arc<Roads>, from: Vec2, heading: Vec2, to: Vec2) -> Option<Route> {
        let mut finding = Finding::new(Making::Made(roads.clone()), (from, heading), to);
        finding.go_on(Duration::MAX).expect("no end of time").route
    }

    /// The legs of the way, as the search has them.
    fn legs(roads: &Roads, from: Vec2, heading: Vec2, to: Vec2) -> Vec<(u32, bool)> {
        let on = roads.under(from, heading).unwrap();
        let (to, _) = roads.graph.nearest(to, |_, _, d| d).unwrap();
        let first = roads.setting_off(on, heading);
        let mut search = Search::new(&roads.graph, &roads.times, on, to, first);
        while !search.step(&roads.graph, &roads.times) {}
        let way = search.way(&roads.graph, &roads.times).unwrap();
        // Which way each is driven: from the node before to the one after.
        (way.stretches.windows(1).enumerate())
            .map(|(i, stretch)| {
                let ends = roads.graph.stretches[stretch[0] as usize].ends;
                let forward = match way.nodes.get(i) {
                    Some(&node) => ends[1] == node && (i == 0 || way.nodes[i - 1] == ends[0]),
                    None => ends[0] == way.nodes[i - 1],
                };
                (stretch[0], forward)
            })
            .collect()
    }

    /// A road's points every 10 m from `a` to `b`.
    fn line(a: Vec2, b: Vec2) -> Vec<Vec2> {
        let steps = (a.distance(b) / 10.0).round().max(1.0) as usize;
        (0..=steps)
            .map(|i| a.lerp(b, i as f32 / steps as f32))
            .collect()
    }

    fn two_way(terrain: Terrain, a: Vec2, b: Vec2) -> Terrain {
        terrain.with_road(line(a, b), 6.0, RoadClass::Tertiary, (2, 0))
    }

    /// A straight road from west to east, 400 m, with a block round its middle to the north, and
    /// far off it a road joined to nothing.
    fn block() -> Terrain {
        let (w, e) = (Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0));
        let north = Vec2::new(0.0, -100.0);
        let terrain = two_way(Terrain::flat(), Vec2::new(-200.0, 0.0), w);
        let terrain = two_way(terrain, w, e);
        let terrain = two_way(terrain, e, Vec2::new(200.0, 0.0));
        let terrain = two_way(terrain, w, w + north);
        let terrain = two_way(terrain, w + north, e + north);
        let terrain = two_way(terrain, e + north, e);
        two_way(terrain, Vec2::new(-100.0, 300.0), Vec2::new(100.0, 300.0))
    }

    /// Between two places by the motorway, there and back: each way by the carriageway going
    /// there, so the two differ, and no one-way road is driven against its way.
    #[test]
    fn one_way_roads_and_carriageways_are_driven_their_way() {
        let terrain = Terrain::baked();
        let roads = gerach();
        let (a, b) = (BAUNACH, Vec2::new(7120.0, -240.0));
        let there = legs(roads, a, EAST, b);
        let back = legs(roads, b, WEST, a);
        let carriageway = |&(stretch, _): &(u32, bool)| {
            let road = roads.graph.stretches[stretch as usize].road;
            terrain.roads[road as usize].shoulder
        };
        for way in [&there, &back] {
            let on: Vec<_> = way.iter().filter(|leg| carriageway(leg)).collect();
            assert!(!on.is_empty(), "not by the motorway");
            for &(stretch, forward) in way {
                let oneway = roads.times.oneway[stretch as usize];
                assert!(oneway == 0 || (oneway > 0) == forward, "against {stretch}");
            }
        }
        let shared = there.iter().filter(|leg| carriageway(leg));
        let shared = shared
            .filter(|(s, _)| back.iter().any(|(b, _)| b == s))
            .count();
        assert_eq!(shared, 0, "both ways on one carriageway");

        // On a carriageway, eastbound, it goes on along it though the destination is behind.
        let on = Vec2::new(4957.0, 1085.0);
        let legs = legs(roads, on, Vec2::new(0.6, -0.8), a);
        assert!(carriageway(&legs[0]) && legs[0].1);
        let route = find(roads, on, Vec2::new(0.6, -0.8), a).unwrap();
        assert!(route.points[1].x > on.x, "turned round on the motorway");
    }

    /// Round a roundabout the way it goes (counterclockwise seen from above, driving on the
    /// right): to the next arm on the left three quarters of it, though a quarter is shorter.
    #[test]
    fn a_roundabout_is_driven_round() {
        let ring: Vec<Vec2> = (0..=32)
            .map(|i| {
                // From the east, over north and west: right-hand traffic's way.
                let angle = -i as f32 / 32.0 * std::f32::consts::TAU;
                Vec2::from_angle(angle) * 20.0
            })
            .map(|p| {
                if (p - Vec2::new(20.0, 0.0)).length() < 0.01 {
                    Vec2::new(20.0, 0.0)
                } else {
                    p
                }
            })
            .collect();
        let arms = [ring[0], ring[8], ring[16], ring[24]];
        let mut terrain = Terrain::flat().with_road(ring, 6.0, RoadClass::Tertiary, (1, 1));
        for arm in arms {
            terrain = two_way(terrain, arm, arm * 10.0);
        }
        let roads = roads(&terrain);
        // Coming from the south, going north; left is west.
        let (south, west) = (Vec2::new(0.0, 150.0), Vec2::new(-150.0, 0.0));
        let left = find(&roads, south, Vec2::NEG_Y, west).unwrap();
        assert!(
            left.points.iter().any(|p| p.distance(arms[0]) < 0.1),
            "not by the east"
        );
        assert!(
            left.points.iter().any(|p| p.distance(arms[1]) < 0.1),
            "not by the north"
        );
        let quarter = 20.0 * std::f32::consts::FRAC_PI_2;
        let length = 130.0 * 2.0 + 3.0 * quarter;
        assert!(
            (left.left() - length).abs() < 3.0,
            "{} of {length}",
            left.left()
        );
        // Back from there to the south it's the first exit.
        let right = find(&roads, west, EAST, south).unwrap();
        assert!(
            (right.left() - 260.0 - quarter).abs() < 3.0,
            "{}",
            right.left()
        );
    }

    /// Places all over Gerach's map inside its edge.
    fn places(terrain: &Terrain) -> Vec<Vec2> {
        let roads = (terrain.roads.iter()).filter(|r| r.for_cars() && r.class < RoadClass::Service);
        (roads
            .step_by(37)
            .map(|road| road.points[road.points.len() / 2]))
        .filter(|&p| terrain.within(p, EDGE_BARRICADES + 20.0))
        .collect()
    }

    /// Every shop, nearly every place on the map has a way there and back (a few roads are joined
    /// to the rest only beyond the edge), and no way passes the edge's barricades.
    #[test]
    fn ways_lead_everywhere_but_over_the_maps_edge() {
        let terrain = Terrain::baked();
        let roads = gerach();
        let shops = crate::shops::parse(crate::shops::LIST, &crate::catalogue::builtin());
        let mut places: Vec<Vec2> = shops.unwrap().iter().map(|shop| shop.at).collect();
        let shops = places.len();
        places.extend(self::places(&terrain));
        let (mut found, mut all) = (0, 0);
        for (i, &place) in places.iter().enumerate() {
            for (from, to) in [(BAUNACH, place), (place, BAUNACH)] {
                all += 1;
                let Some(route) = find(roads, from, EAST, to) else {
                    assert!(i >= shops, "no way from {from} to {to}");
                    continue;
                };
                found += 1;
                let inside = |p: &Vec2| terrain.within(*p, EDGE_BARRICADES);
                assert!(
                    route.points.iter().all(inside),
                    "over the edge from {from} to {to}"
                );
            }
        }
        assert!(all > 100 && found * 100 >= all * 95, "{found} of {all}");
    }

    /// Heading away from it, one goes round the block rather than turning in the road; round
    /// a longer way than that turning is quicker, and heading there it's straight on.
    #[test]
    fn it_sets_off_the_way_the_car_heads() {
        let roads = roads(&block());
        let (at, to) = (Vec2::new(40.0, 0.0), Vec2::new(-150.0, 0.0));
        let straight = find(&roads, at, WEST, to).unwrap();
        assert!((straight.left() - 190.0).abs() < 1.0);
        let round = find(&roads, at, EAST, to).unwrap();
        assert!(round.points[1].x > at.x, "{:?}", &round.points[..3]);
        assert!((round.left() - 410.0).abs() < 2.0, "{}", round.left());
        // Out in the east there's no block to go round.
        let turned = find(&roads, Vec2::new(150.0, 0.0), EAST, to).unwrap();
        assert!((turned.left() - 300.0).abs() < 1.0);
    }

    /// Goes on at `at` until nothing is being looked for (frames of 10 ms).
    fn settle(directions: &mut Directions, terrain: &Terrain, at: Vec2, heading: Vec2) {
        for _ in 0..2000 {
            directions.go_on(Some((at, heading)), terrain, 0.01);
            directions.say();
            if directions.finding.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("still looking");
    }

    fn caption(directions: &Directions) -> &str {
        directions.shown().unwrap().1
    }

    /// Off the way for a moment it's worked out again, the old one there until then; a wobble or
    /// standing beside it doesn't; there, it's cleared.
    #[test]
    fn off_the_way_it_is_worked_out_again_and_there_it_ends() {
        let terrain = block();
        let marks = MapMarks::default();
        let mut directions = Directions {
            open: true,
            ..default()
        };
        directions.choose(Vec2::new(195.0, 40.0), 0.5, &marks);
        let mut at = Vec2::new(-190.0, 0.0);
        settle(&mut directions, &terrain, at, EAST);
        assert_eq!(caption(&directions), "430 m", "the last 40 off the road");
        // Along it nothing's looked for again, and what's left shrinks.
        while at.x < -50.0 {
            at.x += 1.0;
            directions.go_on(Some((at, EAST)), &terrain, 0.05);
            assert!(directions.finding.is_none());
        }
        let left = directions.route.as_ref().unwrap().left();
        assert!((left - 285.0).abs() < 2.0, "{left}");
        // A wrong turn, north round the block.
        let mut looked = 0;
        while at.y > -100.0 {
            at.y -= 1.0;
            directions.go_on(Some((at, Vec2::NEG_Y)), &terrain, 0.05);
            assert!(directions.route.is_some(), "the old one stays");
            looked += u32::from(directions.finding.is_some());
        }
        assert!(looked > 0, "not looked for again");
        settle(&mut directions, &terrain, at, EAST);
        let route = directions.route.as_ref().unwrap();
        let left = route.left();
        assert!(route.off < 1.0 && (left - 385.0).abs() < 5.0, "{left}");
        // On, round and to the end.
        for to in [
            Vec2::new(50.0, -100.0),
            Vec2::new(50.0, 0.0),
            Vec2::new(195.0, 0.0),
        ] {
            while at.distance(to) > 0.5 {
                let way = (to - at).normalize();
                at += way;
                directions.go_on(Some((at, way)), &terrain, 0.05);
                assert!(directions.destination.is_some(), "too early at {at}");
            }
        }
        // (It's 40 m off the road: not there yet; off the road's end towards it isn't off the way.)
        while at.y < 9.0 {
            at.y += 1.0;
            directions.go_on(Some((at, Vec2::Y)), &terrain, 0.5);
            assert!(directions.finding.is_none() && directions.destination.is_some());
        }
        at.y = 15.0;
        assert!(directions.go_on(Some((at, Vec2::Y)), &terrain, 0.05));
        assert!(directions.destination.is_none() && directions.route.is_none());
        assert!(directions.shown().is_none());
    }

    /// To a road joined to nothing there's no way: said so, no way drawn, not looked for again
    /// standing there, but from farther on.
    #[test]
    fn an_island_of_roads_has_no_way() {
        let terrain = block();
        let mut directions = Directions {
            open: true,
            ..default()
        };
        directions.choose(Vec2::new(50.0, 300.0), 1.0, &MapMarks::default());
        let at = Vec2::new(-190.0, 0.0);
        settle(&mut directions, &terrain, at, EAST);
        assert_eq!(caption(&directions), "No way there by road");
        for _ in 0..100 {
            directions.go_on(Some((at, EAST)), &terrain, 0.1);
            assert!(directions.finding.is_none() && directions.route.is_none());
        }
        // From that road there is one.
        settle(&mut directions, &terrain, Vec2::new(-90.0, 300.0), EAST);
        assert_eq!(caption(&directions), "140 m");
        // Nor does it end where there are no roads at all.
        let mut nowhere = Directions {
            open: true,
            ..default()
        };
        nowhere.choose(Vec2::new(50.0, 300.0), 1.0, &MapMarks::default());
        settle(&mut nowhere, &Terrain::flat(), at, EAST);
        assert_eq!(caption(&nowhere), "No way there by road");
    }

    /// The web's way of working, a little at a time, comes to the same.
    #[test]
    fn step_by_step_it_finds_the_same() {
        let terrain = block();
        let (at, to) = (Vec2::new(-190.0, 0.0), Vec2::new(60.0, -100.0));
        let making = Making::Of(Box::new(Unmade::new(&terrain)));
        let mut finding = Finding::new(making, (at, EAST), to);
        let mut steps = 0;
        let found = loop {
            steps += 1;
            if let Some(found) = finding.go_on(Duration::ZERO) {
                break found;
            }
        };
        assert!(steps > 3, "all at once");
        let whole = find(&roads(&terrain), at, EAST, to).unwrap();
        assert_eq!(found.route.unwrap().points, whole.points);
    }

    /// A click near a shop's mark means the shop, one on the destination clears it.
    #[test]
    fn a_click_takes_the_mark_near_it_and_clears_on_the_destination() {
        let mut marks = MapMarks::default();
        let shop = Vec2::new(100.0, 40.0);
        let mark = |at, label: &str| MapMark {
            at,
            color: [0; 3],
            label: label.into(),
            label_below: 1.0,
            radius: MARK_RADIUS,
        };
        let list = vec![mark(shop, "Tires"), mark(shop + 30.0, "Paint")];
        marks.0.insert("shops", list);
        let mut directions = Directions {
            open: true,
            ..default()
        };
        directions.choose(shop + 12.0, 2.0, &marks);
        let to = directions.destination.as_ref().unwrap();
        assert_eq!((to.at, &*to.name), (shop, "Tires"));
        directions.choose(shop + 10.0, 2.0, &marks);
        assert!(directions.destination.is_none(), "cleared");
        // Zoomed in, that's a place of its own.
        directions.choose(shop + 12.0, 0.5, &marks);
        let to = directions.destination.as_ref().unwrap();
        assert_eq!((to.at, &*to.name), (shop + 12.0, "Destination"));
        assert_eq!(
            [4.0, 846.0, 996.0, 3449.0].map(rounded),
            [0, 850, 1000, 3400]
        );
    }

    /// Where a way crosses itself the car goes on along it.
    #[test]
    fn a_way_crossing_itself_is_followed_in_order() {
        let corners = [
            (0.0, 0.0),
            (60.0, 0.0),
            (60.0, 30.0),
            (30.0, 30.0),
            (30.0, -60.0),
        ];
        let points: Vec<Vec2> = (corners.windows(2))
            .flat_map(|w| line(w[0].into(), w[1].into()))
            .collect();
        let mut route = Route::new(points.clone(), points[points.len() - 1]);
        route.locate(points[0]);
        let mut was = 0.0;
        for pair in points.windows(2) {
            for k in 0..10 {
                route.follow(pair[0].lerp(pair[1], k as f32 / 10.0) + 0.5);
                assert!(
                    (-1.5..4.0).contains(&(route.s - was)),
                    "{was} to {}",
                    route.s
                );
                was = route.s;
            }
        }
    }

    /// A way across the whole map as `map_view_cost` draws it, followed from `through` on.
    pub(in crate::map) struct WayThrough {
        pub lines: MapLines,
        route: Route,
        s: f32,
    }

    pub(in crate::map) fn way_through(through: Vec2) -> WayThrough {
        let roads = gerach();
        let mut points = Vec::new();
        for (from, to) in [(VILLAGE, through), (through, FAR)] {
            points.extend(find(roads, from, EAST, to).map_or(Vec::new(), |way| way.points));
        }
        assert!(points.len() > 500, "{}", points.len());
        let mut route = Route::new(points, FAR);
        route.locate(through);
        let mut lines = MapLines::default();
        lines.0.insert(KEY, route.lines());
        let s = route.s;
        WayThrough { lines, route, s }
    }

    impl WayThrough {
        /// The next frame at 40 m/s, following and drawing as `follow` does.
        pub fn next(&mut self) {
            self.s += 0.33;
            let i = self.route.along.partition_point(|&a| a <= self.s) - 1;
            let at = self.route.points[i.min(self.route.points.len() - 1)];
            self.route.follow(at);
            self.route
                .draw(self.lines.0.get_mut(KEY).unwrap(), Some(at));
        }
    }

    /// Prints what directions cost on Gerach: making the graph (its time, the longest step of
    /// it, its memory), searches across the map (as a whole and the longest step), a frame's
    /// following. Run it alone:
    /// `cargo test --profile release-dev directions_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn directions_cost() {
        let terrain = Terrain::baked();
        let ms = |start: std::time::Instant| start.elapsed().as_secs_f64() * 1000.0;
        let start = std::time::Instant::now();
        let mut unmade = Unmade::new(&terrain);
        println!(
            "what the graph is made of, on the main thread: {:.2} ms",
            ms(start)
        );
        let (mut longest, mut steps) = (0.0f64, 0);
        let start = std::time::Instant::now();
        let made = loop {
            let step = std::time::Instant::now();
            let made = unmade.step();
            steps += 1;
            longest = longest.max(ms(step));
            if let Some(made) = made {
                break made;
            }
        };
        println!(
            "the graph: {:.1} ms, {steps} steps, the longest {longest:.2} ms",
            ms(start)
        );
        let points: usize = made.graph.stretches.iter().map(|s| s.points.len()).sum();
        println!("{} stretches, {points} points", made.graph.stretches.len());
        drop((unmade, made));
        let (made, took) = crate::terrain::memory::measure(|| roads(&terrain));
        println!(
            "holds {} KB, at most {} KB",
            took.held / 1024,
            took.peak / 1024
        );
        // The web's frames.
        let making = Making::Of(Box::new(Unmade::new(&terrain)));
        let mut finding = Finding::new(making, (VILLAGE, EAST), BAUNACH);
        let (mut frames, mut longest) = (0, 0.0f64);
        loop {
            let frame = std::time::Instant::now();
            let found = finding.go_on(BUDGET);
            frames += 1;
            longest = longest.max(ms(frame));
            if found.is_some() {
                break;
            }
        }
        println!("in {BUDGET:?} a frame: {frames} frames, the longest {longest:.2} ms");
        let ways = [
            (VILLAGE, FAR),
            (FAR, VILLAGE),
            (BAUNACH, FAR),
            (VILLAGE, BAUNACH),
        ];
        for (from, to) in ways {
            let start = std::time::Instant::now();
            let route = find(&made, from, EAST, to);
            let took = ms(start);
            match route {
                Some(mut route) => {
                    let start = std::time::Instant::now();
                    for i in 0..1000 {
                        route.follow(route.points[i * (route.points.len() - 1) / 1000]);
                    }
                    println!(
                        "{:.1} km found in {took:.2} ms, {} points, followed in {:.4} ms",
                        route.along[route.along.len() - 1] / 1000.0,
                        route.points.len(),
                        ms(start) / 1000.0
                    );
                }
                None => println!("no way, {took:.2} ms"),
            }
        }
    }
}
