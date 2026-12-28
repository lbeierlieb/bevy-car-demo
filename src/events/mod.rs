//! Events on the map: places to drive to for a game with other players (a car hunt,
//! Infected, races and time trials, drag races) or alone (races and drag races against AI drivers). Like
//! the shops, the server says where they are (its own list, `--events`, e.g.
//! `assets/events.cfg`; none without one) when a player joins (a local server,
//! `tools/dev/run-local.sh`, has the repo's list). Each has a marker like a shop's, its name
//! floating above it.
//!
//! The game knows no kinds of events: it shows the markers as the server lists them
//! (`Listed`) and, once in one, whatever the server's view of it says (`view`: the menu,
//! `menus`; the bar and cues, `bar`; things in the world and on the map, `objects`;
//! the rules, `lobby`). The games themselves (`list`, `round`, `rounds`, `views`, `hunt`,
//! `infected`, `race`, `drag`, `ai`, `dragster`, `routes`) are the server's, built natively only.

#[cfg(any(test, server))]
pub mod ai;
pub mod bar;
pub mod barriers;
#[cfg(any(test, server))]
pub mod drag;
#[cfg(any(test, server))]
pub mod dragster;
#[cfg(any(test, server))]
pub mod hunt;
#[cfg(any(test, server))]
pub mod infected;
#[cfg(any(test, server))]
mod list;
pub mod lobby;
pub mod menus;
pub mod objects;
#[cfg(any(test, server))]
pub mod race;
pub mod racing;
#[cfg(any(test, server))]
pub mod round;
#[cfg(any(test, server))]
pub mod rounds;
#[cfg(any(test, server))]
pub mod routes;
pub mod view;
#[cfg(any(test, server))]
pub mod views;

#[cfg(any(test, server))]
pub use list::{
    Event, EventKind, marker_spot, parse, read_routes, resolve, resolve_route, resolve_strip,
    start_spot,
};

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::camera::ChaseCamera;
use crate::map::{MapLegend, MapMark, MapMarks};
use crate::net::wire::fields;
use crate::net::{Connection, Status};
use crate::shops::float_labels;
use crate::terrain::Terrain;

/// The repo's list (`assets/events.cfg`), for tests: the server has none of its own.
#[cfg(test)]
pub const LIST: &str = include_str!("../../assets/events.cfg");

/// On the map (M), event names show when zoomed in to fewer metres per screen point than
/// this (farther out than the shops': there are few).
const MAP_NAMES_BELOW: f32 = 4.0;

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

/// An event as players are told of it: what its marker shows, its name, and where its
/// marker is (map x and z).
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub look: Look,
    pub name: String,
    pub at: Vec2,
    /// The way a car on the marker faces (compass degrees).
    pub heading: f32,
}

fields!(Look {
    title,
    color,
    prompt
});
fields!(Listed {
    look,
    name,
    at,
    heading
});

/// An event where the client put it.
pub struct Placed {
    pub event: Listed,
    /// The marker's middle (map x and z): the event's point.
    pub marker: Vec2,
}

/// The events on the map: the server's, once joined.
#[derive(Resource, Default)]
pub struct Events {
    pub list: Vec<Placed>,
}

/// An event's marker.
#[derive(Component, Default)]
pub struct Marker;

pub struct EventsPlugin;

impl Plugin for EventsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Events>()
            .add_plugins((lobby::LobbyPlugin, menus::MenusPlugin, bar::BarPlugin))
            .add_plugins(objects::ObjectsPlugin)
            .add_systems(Update, place)
            .add_systems(EguiPrimaryContextPass, labels);
    }
}

/// Puts the server's events on the map (and the map, M) when they come, and takes them off
/// when we leave; a marker set down where its ground wasn't here (a streamed map's) is set
/// down again once it is (`shops::Missed`), only it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn place(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    mut events: ResMut<Events>,
    markers: Query<Entity, With<Marker>>,
    terrain: Res<Terrain>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    (mut marks, mut legend): (ResMut<MapMarks>, ResMut<MapLegend>),
    mut missed: Local<crate::shops::Missed>,
) {
    // None in a round under way: it's in a world of its own.
    let wanted: &[Listed] = match connection.as_deref() {
        Some(c) if matches!(c.status, Status::Joined { .. }) && !c.in_private_round() => &c.events,
        _ => &[],
    };
    let current = events.list.iter().map(|placed| &placed.event);
    if current.eq(wanted.iter()) {
        let list = &events.list;
        let assets = (&mut *meshes, &mut *materials);
        missed.again::<Marker>(&mut commands, &terrain, assets, |i| {
            (list[i].marker, list[i].event.look.rgb())
        });
        return;
    }
    let assets = (&mut *meshes, &mut *materials);
    let points = wanted.iter().map(|event| (event.at, event.look.rgb()));
    missed.respawn(&mut commands, &markers, &terrain, assets, points);
    events.list = (wanted.iter())
        .map(|event| Placed {
            event: event.clone(),
            marker: event.at,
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
    cameras: Query<(&Camera, &GlobalTransform, &RenderLayers), With<ChaseCamera>>,
) -> Result {
    if events.list.is_empty() {
        return Ok(());
    }
    let labels = (events.list.iter()).map(|placed| {
        let look = &placed.event.look;
        (placed.marker, &*placed.event.name, &*look.title, look.rgb())
    });
    float_labels(&mut contexts, &cameras, &terrain, labels)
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
        assert!(parse("race 1 2 0 Track").is_err(), "no route");
        assert!(parse("hunt 1 2 0 Hunt\nroute loop Round\ngrid 0 0 0\n1 2\n3 4").is_err());
        assert!(
            parse("race 1 2 0 Track\nroute loop Round\ngrid 0 0 0\n1 2").is_err(),
            "one checkpoint"
        );
        assert!(
            parse("race 1 2 0 Track\nroute loop Round\n1 2\n3 4").is_err(),
            "no grid"
        );
        assert!(parse("race 1 2 0 Track\nroute loop Round\ngrid 0 0\n1 2\n3 4").is_err());
        let race = parse(
            "race 1 2 0 Track\nroute loop Round the block\ngrid 9 9 400\ngrid 1.5 1 90\n1 2\n3 4 \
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
        assert_eq!(
            parse("hunt 1 2 0 Hunt\n\n# no heading:\nhunt 1 2 Hunt").unwrap_err(),
            "line 4: needs the heading (compass degrees) after x and z: hunt 1 2 Hunt"
        );
        assert_eq!(
            parse("hunt 1 2 -90 Hunt\n").unwrap()[0].marker(),
            (Vec2::new(1.0, 2.0), crate::shops::yaw_of(270.0))
        );
        assert_eq!(parse("hunt 1 2 -90 Big Hunt").unwrap()[0].heading, 270.0);
        assert_eq!(parse("hunt 1 2 -90 Big Hunt").unwrap()[0].name, "Big Hunt");
        assert!(parse("hunt 1 2 0 Hunt\nescape 30 40").is_err());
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

    /// A loop through Baunach, its grid before the first checkpoint: three spots one
    /// behind the other on the road (pole first).
    pub(crate) const RING: &str = "race -62 2280 0 Races\nroute loop Ring\n  grid 232.4 2560.2 106\n  grid 224.9 2557.5 111\n  grid 217.5 2554.4 114\n  254 2566\n  \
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
        let mut far =
            parse("race 0 0 0 R\nroute sprint S\ngrid 0 0 0\n254 2566\n800 2480").unwrap();
        assert!(
            resolve(&mut far, &terrain)
                .unwrap_err()
                .contains("from the nearest road")
        );
        let mut back =
            parse("race 0 0 0 R\nroute sprint S\ngrid 0 0 0\n254 2566\n518 2830\n254 2566")
                .unwrap();
        assert!(
            resolve(&mut back, &terrain)
                .unwrap_err()
                .contains("turns back at checkpoint 2")
        );
    }

    /// A checkpoint the roads' graph reaches only from the junction the route goes on
    /// from is refused, the spur out to it and back however short: the Güßbach loop with
    /// its start 10 m up a carriageway before an on-ramp's merge (what the turn over
    /// `TURN_LOOK` misses). Every route in the events file is taken
    /// (`every_event_is_on_paved_ground`).
    #[test]
    fn a_checkpoint_on_a_spur_is_refused() {
        let terrain = Terrain::baked();
        let mut events = parse(LIST).unwrap();
        events.retain(|event| !event.routes.is_empty());
        let route = (events.iter_mut().flat_map(|event| &mut event.routes))
            .find(|route| route.name == "Güßbach-Mitte-Nord-Schleife")
            .unwrap();
        let roads = routes::Roads::new(&terrain);
        resolve_route(&roads, route).unwrap();
        route.checkpoints[0] = Vec2::new(2361.3, 4384.4);
        let refused = resolve_route(&roads, route).unwrap_err();
        assert!(refused.contains("turns back at checkpoint 1"), "{refused}");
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
        let segment = crate::road_graph::segment_distance;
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
                // Nor across the road on from a sprint's finish, which they cross at speed.
                let [.., before, finish] = route.line[..] else {
                    panic!("no line");
                };
                if route.looped {
                    continue;
                }
                let on = terrain.road_from(finish, finish - before, 150.0);
                for p in [b.at, b.at + side, b.at - side] {
                    for pair in on.windows(2) {
                        let ((a, width), (c, _)) = (pair[0], pair[1]);
                        assert!(
                            segment(p, a, c) > width / 2.0 + 1.0,
                            "{}: {b:?} across the road past the finish at {a}",
                            route.name
                        );
                    }
                }
            }
        }
    }
}
