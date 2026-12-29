//! The server's list of events (`--events FILE`, e.g. `assets/events.cfg`): what kinds
//! there are, reading the list, finding races' routes and drag strips along the roads
//! (`resolve`), and where players' cars wait and start. Players are told only each
//! event's marker (`Event::listed`); the race editor reads and finds routes the same way.

use bevy::prelude::*;

use super::{Listed, Look, drag, infected, race, round, routes, view};
use crate::maths;
use crate::terrain::Terrain;
use crate::terrain::lots::{LOT_CLEAR, LOT_IN};
use crate::traffic::network::Network;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventKind {
    /// One player hunted, the others hunting.
    Hunt,
    /// Races and time trials on its routes.
    Race,
    /// A drag strip: a quarter mile, one against one (or alone).
    Drag,
    /// Infected: one infected after the spread time, touching infects, fenced in to an
    /// area.
    Infected,
}

impl EventKind {
    pub const ALL: [EventKind; 4] = [Self::Hunt, Self::Race, Self::Drag, Self::Infected];

    /// Its word in a list of events.
    pub fn word(self) -> &'static str {
        match self {
            Self::Hunt => "hunt",
            Self::Race => "race",
            Self::Drag => "drag",
            Self::Infected => "infected",
        }
    }

    /// What it is, for people.
    pub fn title(self) -> &'static str {
        match self {
            Self::Hunt => "Car hunt",
            Self::Race => "Races",
            Self::Drag => "Drag strip",
            Self::Infected => "Infected",
        }
    }

    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Hunt => [255, 50, 50],
            Self::Race => [60, 200, 255],
            Self::Drag => [205, 255, 50],
            Self::Infected => [0, 190, 160],
        }
    }

    /// What its marker shows (the server's to say).
    pub fn look(self) -> Look {
        let [r, g, b] = self.color();
        let prompt = match self {
            Self::Race => "race or drive a time trial here",
            Self::Hunt => "join the car hunt here",
            Self::Drag => "race the quarter mile here",
            Self::Infected => "play Infected here",
        };
        Look {
            title: self.title().to_string(),
            color: view::Rgba::rgb(r, g, b),
            prompt: prompt.to_string(),
        }
    }
}

/// The most AI cars in a round of the hunt or Infected.
pub const MOST_AI: usize = 7;
/// The first start spots on a lot are this far from each other (m), as many as there are so: a car
/// gets out from between others.
pub const APART: f32 = 8.5;

/// Where the cars of a round start on the parking lot the marker at `at` is on (user's decision:
/// the hunt and Infected always start on one): `Terrain::lot_spots` where `keep` says, those with
/// room about them first (`APART`), the nearest the marker first; or what's wrong with the
/// marker.
pub fn lot_starts(
    terrain: &Terrain,
    at: Vec2,
    keep: impl Fn(Vec2) -> bool,
) -> Result<Vec<(Vec2, f32)>, String> {
    let Some(lot) = terrain.lot_at(at) else {
        return Err("the marker has to be on a parking lot: rounds start on it".into());
    };
    // (Parked cars take none: they keep off lots.)
    let mut starts: Vec<(Vec2, f32)> = Vec::new();
    let mut rest = Vec::new();
    for spot in terrain.lot_spots(lot, at, keep) {
        if starts.iter().all(|(p, _)| p.distance(spot.0) >= APART) {
            starts.push(spot);
        } else {
            rest.push(spot);
        }
    }
    starts.extend(rest);
    if starts.is_empty() {
        return Err("no room for a car on the marker's parking lot".into());
    }
    Ok(starts)
}

/// Whether a road goes on from a point the way it goes there.
pub type Leads<'a> = &'a dyn Fn(Vec2, Vec2) -> bool;

/// Where the cars of a hunt start whose hunted is an AI car (`starts`: `lot_starts`, the first the
/// nearest the marker): the hunted's spot, then those of its `hunters`. It leaves while they're
/// held, so it starts on a road out of the lot, near its edge and facing out, with none of them
/// near (`APART`): on which one, `seed` draws among those that go on (`leads`: from a point the way
/// it goes there), the paved ones if there are any.
pub fn hunted_starts(
    terrain: &Terrain,
    starts: &[(Vec2, f32)],
    hunters: usize,
    leads: Leads,
    seed: u64,
) -> Vec<(Vec2, f32)> {
    let first = starts.first().map(|&(at, _)| at);
    let Some(lot) = first.and_then(|at| terrain.lot_at(at)) else {
        return starts.to_vec();
    };
    let (lo, hi) = lot.bounds();
    let near = |p: Vec2| p.cmpge(lo - 1.0).all() && p.cmple(hi + 1.0).all();
    let clear = |p: Vec2| {
        (terrain.obstacles.near(p, LOT_CLEAR + 1.0)).all(|b| {
            let local = Vec2::from_angle(-b.angle).rotate(p - b.center);
            (local.abs() - b.half).max(Vec2::ZERO).length() >= LOT_CLEAR - 1.0
        })
    };
    let theirs = |own: Vec2| {
        (starts.iter().copied())
            .filter(move |(at, _)| at.distance(own) >= APART)
            .take(hunters)
    };
    // (How good, where, facing how.)
    let mut ways: Vec<(u8, Vec2, f32)> = Vec::new();
    let roads = (terrain.roads.iter()).filter(|r| r.for_cars() && !r.rail() && !r.bridge);
    for road in roads.filter(|r| r.points.iter().any(|&p| near(p))) {
        for out in [1i8, -1] {
            if road.oneway * out < 0 {
                continue;
            }
            let points: Vec<Vec2> = if out > 0 {
                road.points.clone()
            } else {
                road.points.iter().rev().copied().collect()
            };
            for (i, w) in points.windows(2).enumerate() {
                if !lot.contains(w[0]) || lot.contains(w[1]) {
                    continue;
                }
                // Back along it from the edge, for a run at the turn out there.
                let spot = (0..=i)
                    .rev()
                    .take_while(|&k| {
                        lot.contains(points[k]) && points[k].distance(w[1]) < FROM_EDGE
                    })
                    .filter(|&k| {
                        let p = points[k];
                        let way = |at: Vec2| points[k..=i].iter().all(|q| q.distance(at) > LANE);
                        lot.depth(p) >= LOT_IN / 2.0
                            && clear(p)
                            && terrain.set_down_inside(p)
                            && theirs(p).count() == hunters
                            && theirs(p).all(|(at, _)| way(at))
                    })
                    .last();
                let Some(k) = spot else { continue };
                let own = points[k];
                let along = points[k + 1] - own;
                let good = 2 * u8::from(leads(w[1], along.normalize_or(Vec2::X)))
                    + u8::from(road.kind.paved());
                // (The same road once more, drawn in two parts.)
                if ways.iter().all(|(_, at, _)| at.distance(own) > SAME_ROAD) {
                    ways.push((good, own, maths::atan2(-along.x, -along.y)));
                }
            }
        }
    }
    // (No road onto the lot, or no room: as in any round.)
    let best = ways.iter().map(|way| way.0).max();
    ways.retain(|way| Some(way.0) == best);
    let Some(&(_, own, yaw)) =
        ways.get((maths::splitmix(seed) % ways.len().max(1) as u64) as usize)
    else {
        return starts.to_vec();
    };
    std::iter::once((own, yaw)).chain(theirs(own)).collect()
}
/// At most so far in from the lot's edge (m).
const FROM_EDGE: f32 = 16.0;
/// The hunters keep so far off its way there (m).
const LANE: f32 = 3.0;
/// Starts this near each other (m) are on the same road out.
const SAME_ROAD: f32 = 3.0;

/// The most players of a round starting at `starts` (any number before they're found on a map).
pub fn places(starts: &[(Vec2, f32)]) -> usize {
    if starts.is_empty() {
        usize::MAX
    } else {
        starts.len()
    }
}

/// How many AI cars may be in a round starting at `starts` with so many players: as many as they
/// leave spots for.
pub fn ai_places(starts: &[(Vec2, f32)], players: usize) -> usize {
    MOST_AI.min(starts.len().saturating_sub(players))
}

/// An event as the server has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// What it is (the server's: the game knows only its `look`).
    pub kind: EventKind,
    pub look: Look,
    pub name: String,
    /// Where its marker is (map x and z), exactly as the list has it (a parking lot is a
    /// good place for one).
    pub at: Vec2,
    /// The way a car on the marker faces (compass degrees, as the gizmos show it): where
    /// no spot is found by the marker, a player's car is put on it so.
    pub heading: f32,
    /// A race's routes (none for other kinds).
    pub routes: Vec<race::Route>,
    /// A drag strip's start line as listed (its middle, map x and z, and the compass
    /// heading down the strip).
    pub start: Option<(Vec2, f32)>,
    /// A drag strip's road from the start line on, once found (`resolve`).
    pub strip: Option<drag::Strip>,
    /// The area a round of Infected is fenced in to (its road spots found by `resolve`).
    pub area: Option<infected::Area>,
    /// Where a hunt's cars start (found by `resolve`: `lot_starts`; Infected's are its area's).
    pub starts: Vec<(Vec2, f32)>,
}

impl Event {
    /// What players are told of it.
    pub fn listed(&self) -> Listed {
        Listed {
            look: self.look.clone(),
            name: self.name.clone(),
            at: self.at,
            heading: self.heading,
        }
    }

    /// Where a round's cars start on the marker's parking lot (the hunt, Infected).
    pub fn starts(&self) -> &[(Vec2, f32)] {
        self.area.as_ref().map_or(&self.starts, |area| &area.starts)
    }

    /// Its marker's middle and the yaw of a car on it facing its `heading`.
    pub fn marker(&self) -> (Vec2, f32) {
        (self.at, crate::shops::yaw_of(self.heading))
    }
}

/// Reads a list of events: one per line, its kind, its marker's x, z and heading (compass
/// degrees), and its name, with `#` comments and
/// blank lines skipped. Under a race come its routes (as the race editor writes them):
/// `route loop|sprint name`, then its grid spots, `grid x z heading` a line (compass
/// degrees), and its checkpoints, `x z` a line. Under a drag strip its `strip`, under
/// Infected its area's outline, `area x z` a line. The routes' lines along the roads and
/// the areas' road spots are left for `resolve`.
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
    // The outline of the latest Infected's area as read so far.
    let mut outlines: Vec<Vec<Vec2>> = Vec::new();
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
        if word == "area" {
            let v = numbers(words, 2, "an area's point is x and z (m)")?;
            let last = events.len().checked_sub(1);
            let outline = (last.filter(|&i| events[i].kind == EventKind::Infected))
                .and_then(|i| outlines.get_mut(i))
                .ok_or_else(|| wrong("an area's point, but no Infected above it"))?;
            outline.push(Vec2::new(v[0], v[1]));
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
                    heading: 0.0,
                    routes: Vec::new(),
                    start: None,
                    strip: None,
                    area: None,
                    starts: Vec::new(),
                });
                outlines.push(Vec::new());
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
        let heading = crate::shops::heading_word(words.next())
            .ok_or_else(|| wrong("needs the heading (compass degrees) after x and z"))?;
        let name = words.collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(wrong("needs a name after the heading"));
        }
        events.push(Event {
            kind,
            look: kind.look(),
            name,
            at,
            heading,
            routes: Vec::new(),
            start: None,
            strip: None,
            area: None,
            starts: Vec::new(),
        });
        outlines.push(Vec::new());
    }
    if events.len() > usize::from(u16::MAX) {
        return Err("too many events".into());
    }
    for (event, outline) in events.iter_mut().zip(outlines) {
        if event.kind == EventKind::Infected {
            let area = infected::Area::new(outline).map_err(|e| format!("{}: {e}", event.name))?;
            event.area = Some(area);
        }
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

/// Finds the races' routes along the roads (`routes`), the drag strips, and where hunts and
/// Infected start, or says what's wrong with one.
pub fn resolve(events: &mut [Event], terrain: &Terrain) -> Result<(), String> {
    for event in events.iter_mut() {
        resolve_strip(event, terrain)?;
        if event.kind == EventKind::Hunt {
            event.starts = lot_starts(terrain, event.at, |_| true)
                .map_err(|e| format!("{}: {e}", event.name))?;
        }
        if let Some(area) = &mut event.area {
            (area.resolve(terrain, event.at)).map_err(|e| format!("{}: {e}", event.name))?;
        }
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

/// The players' spots by an event's marker: within this far of it (m), at most this many.
const SPOT_RANGE: f32 = 300.0;
const SPOTS: usize = 32;

/// Where the car of the player in `slot` waits by an event's `marker` (its middle and
/// yaw, `Event::marker`): a spot nearby in a lane or on a parking lot, clear of the
/// `markers` (`net::spots::car_spots`; on the marker itself, as it faces, without the
/// road network or a spot).
pub fn marker_spot(
    terrain: &Terrain,
    network: Option<&Network>,
    marker: (Vec2, f32),
    markers: &[Vec2],
    slot: usize,
) -> (Vec2, f32) {
    let at = marker.0;
    let spots = network
        .map(|network| {
            crate::net::spots::car_spots(terrain, network, at, SPOT_RANGE, SPOTS, markers)
        })
        .unwrap_or_default();
    (spots.get(slot % spots.len().max(1)).copied()).unwrap_or(marker)
}

/// Where `player`'s car goes when `round` starts at an event's `marker` (its middle and
/// yaw, `Event::marker`): on the marker's parking lot in a hunt and Infected (`starts`:
/// `Event::starts`, and which roads go on for an AI car hunted), on the grid in a race (`course`).
pub fn start_spot(
    terrain: &Terrain,
    round: &round::Round,
    course: Option<&race::Course>,
    (starts, leads): (&[(Vec2, f32)], Leads),
    marker: (Vec2, f32),
    player: crate::net::protocol::PlayerId,
) -> Option<(Vec2, f32)> {
    let slot = round.slot(player);
    match &round.game {
        // (Found as the events were put on the map: always, on a server's.)
        round::Game::Hunt(settings) => {
            if let Some(hunted) = round.hunted().filter(|_| settings.ai_hunted.is_some()) {
                let hunters = round.players.len().saturating_sub(1);
                let starts = hunted_starts(terrain, starts, hunters, leads, round.seed());
                let own = round.slot(hunted);
                let slot = match slot {
                    _ if hunted == player => 0,
                    slot if slot < own => slot + 1,
                    slot => slot,
                };
                return Some((starts.get(slot % starts.len().max(1)).copied()).unwrap_or(marker));
            }
            Some((starts.get(slot % starts.len().max(1)).copied()).unwrap_or(marker))
        }
        round::Game::Infected(_) => starts.get(slot % starts.len().max(1)).copied(),
        round::Game::Race(_) | round::Game::Trial(_) => course.map(|course| course.grid(slot)),
        // (Staged by the server, which knows the car: `rounds`.)
        round::Game::Drag(_) => None,
    }
}
