//! Events on the map: places to drive to for a game with other players (a car hunt, races
//! and time trials, drag races) or alone (races and drag races against AI drivers). Like the shops, the server says where they are (its own list,
//! `--events`, e.g. `assets/events.cfg`; none without one) when a player joins; the
//! game's own server (playing alone) has the repo's list. Each has a marker like a shop's, its name floating above it. A
//! race's routes are in the list too, under it (made with the race editor): grid spots and
//! checkpoints; the server finds the way along the roads between the checkpoints
//! (`resolve`) and sends the lines.

pub mod ai;
pub mod barriers;
pub mod drag;
pub mod dragster;
pub mod hunt;
pub mod lobby;
pub mod menus;
pub mod objects;
pub mod race;
pub mod racing;
pub mod round;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod rounds;
pub mod routes;
pub mod strip;
pub mod view;
#[cfg(any(test, not(target_arch = "wasm32")))]
pub mod views;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use crate::camera::ChaseCamera;
use crate::map::{MapLegend, MapMark, MapMarks};
use crate::net::wire::{Reader, Wire, fields, listed};
use crate::net::{Connection, Status};
use crate::shops::{float_label, spawn_marker};
use crate::terrain::Terrain;
use crate::traffic::network::Network;

/// The repo's list (`assets/events.cfg`), for tests: the server has none of its own.
#[cfg(test)]
pub const LIST: &str = include_str!("../../assets/events.cfg");

/// On the map (M), event names show when zoomed in to fewer metres per screen point than
/// this (farther out than the shops': there are few).
const MAP_NAMES_BELOW: f32 = 4.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventKind {
    /// One player hunted, the others hunting.
    Hunt,
    /// Races and time trials on its routes.
    Race,
    /// A drag strip: a quarter mile, one against one (or alone).
    Drag,
}

impl EventKind {
    pub const ALL: [EventKind; 3] = [Self::Hunt, Self::Race, Self::Drag];

    /// Its word in a list of events.
    pub fn word(self) -> &'static str {
        match self {
            Self::Hunt => "hunt",
            Self::Race => "race",
            Self::Drag => "drag",
        }
    }

    /// What it is, for people.
    pub fn title(self) -> &'static str {
        match self {
            Self::Hunt => "Car hunt",
            Self::Race => "Races",
            Self::Drag => "Drag strip",
        }
    }

    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Hunt => [255, 50, 50],
            Self::Race => [60, 200, 255],
            Self::Drag => [205, 255, 50],
        }
    }

    /// What its marker shows (the server's to say).
    pub fn look(self) -> Look {
        let [r, g, b] = self.color();
        let prompt = match self {
            Self::Race => "race or drive a time trial here",
            Self::Hunt => "join the car hunt here",
            Self::Drag => "race the quarter mile here",
        };
        Look {
            title: self.title().to_string(),
            color: view::Rgba::rgb(r, g, b),
            prompt: prompt.to_string(),
        }
    }
}

/// What an event's marker shows, as the server says: what it is (the legend's entry, the
/// word under its name), its colour, and what going in does ("Press Enter to …").
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub title: String,
    pub color: view::Rgba,
    pub prompt: String,
}

impl Look {
    /// Its colour as sRGB bytes (markers, the map).
    pub fn rgb(&self) -> [u8; 3] {
        let [r, g, b, _] = self.color.0;
        [r, g, b]
    }
}

/// An event as the server lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// What it is (the server's: the game knows only its `look`).
    pub kind: EventKind,
    pub look: Look,
    pub name: String,
    /// Where its marker is (map x and z), exactly (unlike a shop's, it isn't moved to a
    /// road: a parking lot is a good place for one).
    pub at: Vec2,
    /// A race's routes (none for other kinds).
    pub routes: Vec<race::Route>,
    /// A drag strip's start line as listed (its middle, map x and z, and the compass
    /// heading down the strip).
    pub start: Option<(Vec2, f32)>,
    /// A drag strip's road from the start line on, once found (`resolve`).
    pub strip: Option<drag::Strip>,
}

/// Reads a list of events: one per line, its kind, x, z and name, with `#` comments and
/// blank lines skipped. Under a race come its routes (as the race editor writes them):
/// `route loop|sprint name`, then its grid spots, `grid x z heading` a line (compass
/// degrees), and its checkpoints, `x z` a line. The routes' lines along the roads are left
/// for `resolve`.
pub fn parse(text: &str) -> Result<Vec<Event>, String> {
    read(text, false)
}

/// Reads the routes in a file the race editor wrote (or a list of events): routes need
/// no race above them.
pub fn read_routes(text: &str) -> Result<Vec<race::Route>, String> {
    let events = read(text, true)?;
    Ok(events.into_iter().flat_map(|event| event.routes).collect())
}

/// `parse`, with routes needing a race above them unless `loose`.
fn read(text: &str, loose: bool) -> Result<Vec<Event>, String> {
    let mut events: Vec<Event> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let wrong = |what: &str| format!("line {}: {what}: {line}", n + 1);
        let mut words = line.split_whitespace();
        let word = words.next().unwrap_or("");
        let numbers = |words: std::str::SplitWhitespace, count: usize, what: &str| {
            let numbers: Vec<f32> = (words.map(|w| w.parse::<f32>()))
                .collect::<Result<_, _>>()
                .map_err(|_| wrong(what))?;
            if numbers.len() != count || numbers.iter().any(|x| !x.is_finite()) {
                return Err(wrong(what));
            }
            Ok(numbers)
        };
        // A route's checkpoint, grid spot or barrier, or a found barrier taken away.
        if word.parse::<f32>().is_ok() || matches!(word, "grid" | "barrier" | "open") {
            let route = (events.last_mut())
                .and_then(|event| event.routes.last_mut())
                .ok_or_else(|| wrong("no route above it"))?;
            if word == "grid" {
                let what = "a grid spot is x, z (m) and heading (compass degrees)";
                let v = numbers(words, 3, what)?;
                if route.grid.len() >= race::MAX_RACERS {
                    return Err(wrong(&format!("{} grid spots at most", race::MAX_RACERS)));
                }
                route.grid.push(race::GridSpot {
                    at: Vec2::new(v[0], v[1]),
                    heading: v[2].rem_euclid(360.0),
                });
            } else if word == "barrier" {
                let what = "a barrier is x, z (m), the heading along its road away from the \
                            route (compass degrees) and its width (m)";
                let v = numbers(words, 4, what)?;
                if !(0.5..=50.0).contains(&v[3]) {
                    return Err(wrong("a barrier is 0.5 to 50 m wide"));
                }
                let heading = race::GridSpot {
                    at: Vec2::ZERO,
                    heading: v[2],
                };
                route.placed.push(race::Barrier {
                    at: Vec2::new(v[0], v[1]),
                    out: heading.forward(),
                    width: v[3],
                });
            } else if word == "open" {
                let v = numbers(words, 2, "an open point is x and z (m)")?;
                route.open.push(Vec2::new(v[0], v[1]));
            } else {
                let v = numbers(
                    line.split_whitespace(),
                    2,
                    "a checkpoint is x and z (m), nothing more",
                )?;
                route.checkpoints.push(Vec2::new(v[0], v[1]));
            }
            continue;
        }
        if word == "strip" {
            let what = "a strip is its start line's x, z (m) and heading (compass degrees)";
            let v = numbers(words, 3, what)?;
            let event = (events.last_mut())
                .filter(|event| event.kind == EventKind::Drag && event.start.is_none())
                .ok_or_else(|| wrong("a strip, but no drag strip without one above it"))?;
            event.start = Some((Vec2::new(v[0], v[1]), v[2].rem_euclid(360.0)));
            continue;
        }
        if word == "route" {
            let looped = match words.next() {
                Some("loop") => true,
                Some("sprint") => false,
                _ => return Err(wrong("a route is a loop or a sprint")),
            };
            let name = words.collect::<Vec<_>>().join(" ");
            if name.is_empty() {
                return Err(wrong("a route needs a name"));
            }
            if loose
                && events
                    .last()
                    .is_none_or(|event| event.kind != EventKind::Race)
            {
                events.push(Event {
                    kind: EventKind::Race,
                    look: EventKind::Race.look(),
                    name: String::new(),
                    at: Vec2::ZERO,
                    routes: Vec::new(),
                    start: None,
                    strip: None,
                });
            }
            let event = (events.last_mut())
                .filter(|event| event.kind == EventKind::Race)
                .ok_or_else(|| wrong("a route, but no race above it"))?;
            if event.routes.len() >= 255 {
                return Err(wrong("too many routes"));
            }
            event.routes.push(race::Route {
                name,
                looped,
                grid: Vec::new(),
                checkpoints: Vec::new(),
                line: Vec::new(),
                widths: Vec::new(),
                marks: Vec::new(),
                barriers: Vec::new(),
                placed: Vec::new(),
                open: Vec::new(),
            });
            continue;
        }
        let kind = (EventKind::ALL.into_iter())
            .find(|kind| kind.word() == word)
            .ok_or_else(|| {
                let kinds: Vec<_> = EventKind::ALL.iter().map(|k| k.word()).collect();
                wrong(&format!("not a kind of event ({})", kinds.join(", ")))
            })?;
        let mut number = || {
            (words.next())
                .and_then(|w| w.parse::<f32>().ok())
                .filter(|x| x.is_finite())
                .ok_or_else(|| wrong("needs x and z (m) after the kind"))
        };
        let at = Vec2::new(number()?, number()?);
        let name = words.collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(wrong("needs a name after x and z"));
        }
        events.push(Event {
            kind,
            look: kind.look(),
            name,
            at,
            routes: Vec::new(),
            start: None,
            strip: None,
        });
    }
    if events.len() > usize::from(u16::MAX) {
        return Err("too many events".into());
    }
    for event in &mut events {
        if event.kind == EventKind::Race && event.routes.is_empty() {
            return Err(format!("{}: a race needs a route", event.name));
        }
        if event.kind == EventKind::Drag && event.start.is_none() {
            return Err(format!("{}: a drag strip needs its strip", event.name));
        }
        for route in &mut event.routes {
            let wrong = |what: &str| format!("{}, {}: {what}", event.name, route.name);
            if route.checkpoints.len() < 2 {
                return Err(wrong("a route needs two checkpoints at least"));
            }
            if route.grid.is_empty() {
                return Err(wrong("a route needs a grid spot at least"));
            }
            race::order_grid(&mut route.grid, route.checkpoints[0]);
        }
    }
    Ok(events)
}

/// Finds the races' routes along the roads (`routes`), or says what's wrong with one.
pub fn resolve(events: &mut [Event], terrain: &Terrain) -> Result<(), String> {
    for event in events.iter_mut() {
        resolve_strip(event, terrain)?;
    }
    if events.iter().all(|event| event.routes.is_empty()) {
        return Ok(());
    }
    let roads = routes::Roads::new(terrain);
    for event in events {
        for route in &mut event.routes {
            resolve_route(&roads, route)
                .map_err(|e| format!("{}, {}: {e}", event.name, route.name))?;
        }
    }
    Ok(())
}

/// Finds a drag strip's road from its start line on (nothing for other kinds), or says
/// what's wrong with it.
pub fn resolve_strip(event: &mut Event, terrain: &Terrain) -> Result<(), String> {
    if let Some((at, heading)) = event.start {
        let strip = drag::Strip::resolve(terrain, at, heading)
            .map_err(|e| format!("{}: {e}", event.name))?;
        event.strip = Some(strip);
    }
    Ok(())
}

/// Finds a route along the roads (its line, widths and marks), or says what's wrong
/// with it (also for the race editor, as the server will).
pub fn resolve_route(roads: &routes::Roads, route: &mut race::Route) -> Result<(), String> {
    route.line.clear();
    route.widths.clear();
    route.marks.clear();
    route.barriers.clear();
    if route.checkpoints.len() < 2 {
        return Err("needs two checkpoints at least".into());
    }
    let grid: Vec<Vec2> = route.grid.iter().map(|spot| spot.at).collect();
    let found = roads.route(&route.checkpoints, route.looped, &grid)?;
    route.line = found.line;
    route.widths = found.widths;
    route.marks = found.marks;
    route.barriers = found.barriers;
    let open = &route.open;
    (route.barriers).retain(|b| open.iter().all(|p| p.distance(b.at) > race::OPEN_REACH));
    route.barriers.extend_from_slice(&route.placed);
    let length = route.length();
    if length < race::SHORTEST {
        return Err(format!(
            "{length:.0} m long, shorter than {:.0} m",
            race::SHORTEST
        ));
    }
    if route.grid.is_empty() {
        return Err("needs a grid spot at least".into());
    }
    Ok(())
}

listed!(EventKind, EventKind::ALL);
fields!(Look {
    title,
    color,
    prompt
});

/// Its start as two options (a place, a heading).
impl Wire for Event {
    fn put(&self, out: &mut Vec<u8>) {
        self.kind.put(out);
        self.look.put(out);
        self.name.put(out);
        self.at.put(out);
        self.routes.put(out);
        self.start.map(|(at, _)| at).put(out);
        self.start.map(|(_, heading)| heading).put(out);
        self.strip.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            kind: r.get()?,
            look: r.get()?,
            name: r.get()?,
            at: r.get()?,
            routes: r.get()?,
            start: r.get::<Option<Vec2>>()?.zip(r.get::<Option<f32>>()?),
            strip: r.get()?,
        })
    }
}

/// An event where the client put it.
pub struct Placed {
    pub event: Event,
    /// The marker's middle (map x and z): the event's point.
    pub marker: Vec2,
}

/// The events on the map: the server's, once joined (alone, the game's own server's).
#[derive(Resource, Default)]
pub struct Events {
    pub list: Vec<Placed>,
}

/// An event's marker.
#[derive(Component)]
pub struct Marker;

pub struct EventsPlugin;

impl Plugin for EventsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Events>()
            .add_plugins((
                lobby::LobbyPlugin,
                menus::MenusPlugin,
                racing::RacingPlugin,
                strip::StripPlugin,
            ))
            .add_plugins(objects::ObjectsPlugin)
            .add_systems(Update, place)
            .add_systems(EguiPrimaryContextPass, labels);
    }
}

/// Puts the server's events on the map (and the map, M) when they come, and takes them off
/// when we leave.
fn place(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    mut events: ResMut<Events>,
    markers: Query<Entity, With<Marker>>,
    terrain: Res<Terrain>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    (mut marks, mut legend): (ResMut<MapMarks>, ResMut<MapLegend>),
) {
    // None in a round under way: it's in a world of its own.
    let wanted: &[Event] = match connection.as_deref() {
        Some(c) if matches!(c.status, Status::Joined { .. }) && !c.in_private_round() => &c.events,
        _ => &[],
    };
    let current = events.list.iter().map(|placed| &placed.event);
    if current.eq(wanted.iter()) {
        return;
    }
    for marker in &markers {
        commands.entity(marker).despawn();
    }
    events.list = (wanted.iter())
        .map(|event| {
            let marker = event.at;
            let entity = spawn_marker(
                &mut commands,
                &mut meshes,
                &mut materials,
                &terrain,
                marker,
                event.look.rgb(),
            );
            commands.entity(entity).insert(Marker);
            Placed {
                event: event.clone(),
                marker,
            }
        })
        .collect();
    let event_marks = (events.list.iter())
        .map(|placed| MapMark {
            at: placed.marker,
            color: placed.event.look.rgb(),
            label: placed.event.name.clone(),
            label_below: MAP_NAMES_BELOW,
            radius: crate::map::MARK_RADIUS,
        })
        .collect();
    marks.0.insert("events", event_marks);
    // The legend: a line per title (in the order they come), in its first event's colour.
    let mut kinds: Vec<([u8; 3], String)> = Vec::new();
    for placed in &events.list {
        let look = &placed.event.look;
        if !kinds.iter().any(|(_, title)| *title == look.title) {
            kinds.push((look.rgb(), look.title.clone()));
        }
    }
    legend.0.insert("events", kinds);
}

/// The events' names above their markers, when they're near and in view.
fn labels(
    mut contexts: EguiContexts,
    events: Res<Events>,
    terrain: Res<Terrain>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
) -> Result {
    if events.list.is_empty() {
        return Ok(());
    }
    let Ok(camera) = cameras.single() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let painter = ctx.layer_painter(egui::LayerId::background());
    let eye = camera.1.translation().xz();
    let mut list: Vec<_> = events.list.iter().collect();
    list.sort_by(|a, b| {
        let away = |p: &&Placed| p.marker.distance_squared(eye);
        away(b).total_cmp(&away(a))
    });
    for placed in list {
        let look = &placed.event.look;
        let label = (placed.marker, &*placed.event.name, &*look.title, look.rgb());
        float_label(&painter, camera, &terrain, label);
    }
    Ok(())
}

/// The players' spots by an event's marker: within this far of it (m), at most this many.
const SPOT_RANGE: f32 = 300.0;
const SPOTS: usize = 32;

/// Where the car of the player in `slot` waits by an event's marker at `at`: a lane spot
/// nearby (by the nearest road without the road network). The same in the player's game
/// and on the server.
pub fn marker_spot(
    terrain: &Terrain,
    network: Option<&Network>,
    at: Vec2,
    slot: usize,
) -> (Vec2, f32) {
    let (marker, yaw) = crate::shops::kerb(terrain, at);
    let spots = network
        .map(|network| crate::online::lane_spots(network, at, SPOT_RANGE, SPOTS))
        .unwrap_or_default();
    (spots.get(slot % spots.len().max(1)).copied()).unwrap_or((marker, yaw))
}

/// Where `player`'s car goes when `round` starts at an event's marker at `at`: by the
/// marker in a hunt, on the grid in a race (`course`).
pub fn start_spot(
    round: &round::Round,
    course: Option<&race::Course>,
    terrain: &Terrain,
    network: Option<&Network>,
    at: Vec2,
    player: crate::net::protocol::PlayerId,
) -> Option<(Vec2, f32)> {
    let slot = round.slot(player);
    match round.game {
        round::Game::Hunt(_) => Some(marker_spot(terrain, network, at, slot)),
        round::Game::Race(_) | round::Game::Trial(_) => course.map(|course| course.grid(slot)),
        // (Staged by the server, which knows the car: `rounds`.)
        round::Game::Drag(_) => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::physics::surface::Surface;

    #[test]
    fn the_list_reads() {
        let events = parse(LIST).unwrap();
        assert!(events.iter().any(|event| event.kind == EventKind::Hunt));
        assert!(
            parse("rally 1 2 Track")
                .unwrap_err()
                .starts_with("line 1: not a kind")
        );
        assert!(parse("race 1 2 Track").is_err(), "no route");
        assert!(parse("hunt 1 2 Hunt\nroute loop Round\ngrid 0 0 0\n1 2\n3 4").is_err());
        assert!(
            parse("race 1 2 Track\nroute loop Round\ngrid 0 0 0\n1 2").is_err(),
            "one checkpoint"
        );
        assert!(
            parse("race 1 2 Track\nroute loop Round\n1 2\n3 4").is_err(),
            "no grid"
        );
        assert!(parse("race 1 2 Track\nroute loop Round\ngrid 0 0\n1 2\n3 4").is_err());
        let race = parse(
            "race 1 2 Track\nroute loop Round the block\ngrid 9 9 400\ngrid 1.5 1 90\n1 2\n3 4 \
             # here\n5 6\nroute sprint Up\ngrid 7 7 0\n7 8\n9 10",
        )
        .unwrap()
        .remove(0);
        assert_eq!(race.routes.len(), 2);
        let round = &race.routes[0];
        assert_eq!(round.name, "Round the block");
        assert!(round.looped && !race.routes[1].looped);
        assert_eq!(
            round.checkpoints,
            [
                Vec2::new(1.0, 2.0),
                Vec2::new(3.0, 4.0),
                Vec2::new(5.0, 6.0)
            ]
        );
        // Pole first (nearest the first checkpoint), headings within a turn.
        assert_eq!(round.grid[0].at, Vec2::new(1.5, 1.0));
        assert_eq!(round.grid[1].heading, 40.0);
        assert!(parse("hunt 1 Hunt").is_err());
        assert!(parse("hunt 1 2 Hunt\nescape 30 40").is_err());
        assert!(parse("hunt 1 2").is_err());
        // What the race editor writes reads back, with no race above it.
        let text = round.text();
        let back = read_routes(&text).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].grid, round.grid);
        assert_eq!(back[0].checkpoints, round.checkpoints);
        assert!(
            parse(&text).is_err(),
            "the events list wants a race above it"
        );
    }

    /// A loop through Baunach (the old "Baunacher Ring"'s points), its grid before the
    /// first checkpoint: three spots one behind the other on the road (pole first).
    pub(crate) const RING: &str = "race -62 2280 Races\nroute loop Ring\n  grid 232.4 2560.2 106\n  grid 224.9 2557.5 111\n  grid 217.5 2554.4 114\n  254 2566\n  \
                        518 2830\n  380 2970\n  150 3140\n  -100 3108\n  -250 2962\n  -100 2716\n";

    #[test]
    fn the_races_routes_are_found_along_the_roads() {
        let terrain = Terrain::baked();
        let mut events = parse(RING).unwrap();
        resolve(&mut events, &terrain).unwrap();
        let route = &events[0].routes[0];
        let length = route.length();
        println!("{}: {length:.0} m, {} points", route.name, route.line.len());
        assert!(length > race::SHORTEST);
        // Along the roads: every point on one.
        for &p in &route.line {
            let (on, _, _) = terrain.paved_road_near(p).unwrap();
            assert!(on.distance(p) < 1.0, "{} at {p}", route.name);
        }
        assert_eq!(route.line.first(), route.line.last());
        // Its grid spots on the road, facing along it, pole first.
        assert_eq!(route.grid.len(), 3);
        for spot in &route.grid {
            let (on, along, width) = terrain.paved_road_near(spot.at).unwrap();
            assert!(on.distance(spot.at) < width / 2.0 - 1.0, "{spot:?}");
            assert!(
                along.dot(spot.forward()).abs() > 0.99,
                "{spot:?} along {along}"
            );
        }
        assert_eq!(route.grid[0].at, Vec2::new(232.4, 2560.2));
        // Every checkpoint has its place in the line, near it, in order; a loop's first
        // again at the end.
        assert_eq!(route.marks.len(), route.checkpoints.len() + 1);
        assert_eq!(route.marks[0], 0);
        assert_eq!(
            usize::from(*route.marks.last().unwrap()),
            route.line.len() - 1
        );
        for (&mark, &p) in route.marks.iter().zip(&route.checkpoints) {
            assert!(route.line[usize::from(mark)].distance(p) < 30.0);
        }
        // Its gates face the way the line goes there: forwards against the way in and the
        // way out.
        let course = race::Course::new(route, 1);
        assert_eq!(course.gates.len(), route.checkpoints.len());
        for gate in &course.gates {
            let ahead = course.point((gate.s + 3.0) % course.length()).1;
            let came = course.point((gate.s - 3.0).rem_euclid(course.length())).1;
            assert!(
                gate.forward.dot(ahead) > 0.2 && gate.forward.dot(came) > 0.2,
                "{gate:?} in {came} out {ahead}"
            );
        }
        // A checkpoint off the roads, or one the route turns back at, is refused.
        let mut far = parse("race 0 0 R\nroute sprint S\ngrid 0 0 0\n254 2566\n800 2480").unwrap();
        assert!(
            resolve(&mut far, &terrain)
                .unwrap_err()
                .contains("from the nearest road")
        );
        let mut back =
            parse("race 0 0 R\nroute sprint S\ngrid 0 0 0\n254 2566\n518 2830\n254 2566").unwrap();
        assert!(
            resolve(&mut back, &terrain)
                .unwrap_err()
                .contains("turns back at checkpoint 2")
        );
    }

    #[test]
    fn every_event_is_on_paved_ground() {
        let terrain = Terrain::baked();
        let mut events = parse(LIST).unwrap();
        resolve(&mut events, &terrain).unwrap();
        for event in events {
            let surface = terrain.surface(event.at.x, event.at.y);
            assert!(
                matches!(surface, Surface::Asphalt | Surface::Cobbles),
                "{} is on {surface:?}",
                event.name,
            );
        }
    }
    #[test]
    fn barriers_are_taken_away_and_placed_by_hand() {
        let terrain = Terrain::baked();
        let mut found = parse(RING).unwrap();
        resolve(&mut found, &terrain).unwrap();
        let first = found[0].routes[0].barriers[0];
        let edited = format!(
            "{RING}  open {} {}\n  barrier 300 2700 45 7.5\n",
            first.at.x + 2.0,
            first.at.y
        );
        let mut events = parse(&edited).unwrap();
        resolve(&mut events, &terrain).unwrap();
        let route = &events[0].routes[0];
        let all = &found[0].routes[0].barriers;
        assert_eq!(route.barriers.len(), all.len(), "one less, one more");
        assert!(!route.barriers.contains(&first), "taken away");
        let placed = route.barriers.last().unwrap();
        assert_eq!((placed.at, placed.width), (Vec2::new(300.0, 2700.0), 7.5));
        let heading = race::GridSpot::heading_of(placed.out);
        assert!((heading - 45.0).abs() < 0.01, "{heading}");
        assert!(parse(&format!("{RING}  barrier 1 2 3\n")).is_err());
        assert!(parse(&format!("{RING}  barrier 1 2 3 90\n")).is_err());
        assert!(parse(&format!("{RING}  open 1\n")).is_err());
    }

    #[test]
    fn barriers_close_the_roads_a_route_doesnt_take() {
        let terrain = Terrain::baked();
        let mut events = parse(&format!("{LIST}\n{RING}")).unwrap();
        resolve(&mut events, &terrain).unwrap();
        let segment = |p: Vec2, a: Vec2, b: Vec2| {
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            a.lerp(b, t).distance(p)
        };
        for route in events.iter().flat_map(|e| &e.routes) {
            let barriers = &route.barriers;
            println!("{}: {} barriers", route.name, barriers.len());
            for b in barriers {
                println!(
                    "  {:.1} {:.1} out {:.2} {:.2} {:.1} m",
                    b.at.x, b.at.y, b.out.x, b.out.y, b.width
                );
            }
            assert!(barriers.len() >= 3, "{}", route.name);
            assert!(route.placed.is_empty() && route.open.is_empty());
            for b in barriers {
                // On a road, across it.
                let (road, i, on) =
                    (terrain.closest_on_road(b.at, |r| r.for_cars())).expect("on a road");
                let along = (road.points[i + 1] - road.points[i]).normalize();
                let width = road.width;
                assert!(on.distance(b.at) < 0.5, "{b:?}");
                assert!(
                    along.dot(b.out).abs() > 0.8,
                    "{b:?} across a road along {along}"
                );
                assert!(b.width >= width, "{b:?} narrower than its road ({width} m)");
                // Clear of the route's road: its ends and middle.
                let side = b.out.perp() * b.width / 2.0;
                for p in [b.at, b.at + side, b.at - side] {
                    for (pair, w) in route.line.windows(2).zip(route.widths.windows(2)) {
                        let d = segment(p, pair[0], pair[1]);
                        assert!(
                            d > w[0].min(w[1]) / 2.0 + 1.0,
                            "{b:?} on the route's road: {d:.1} m from {pair:?} {w:?}"
                        );
                    }
                }
            }
        }
    }
}
