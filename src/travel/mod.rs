//! Quick travel: a rocket flies a player's car to one of the server's travel points
//! (`flight`), seen by everyone. The shell grows round the car, it launches, flies over a
//! cloud sea and comes down under a parachute on the point, in the same time from anywhere
//! (`flight::TRIP`). The points are a list of the server's own (`server --travel FILE`,
//! the repo's `assets/travel.cfg`), sent to the game after the shops (`ToClient::Travel`);
//! a trip is asked for by the point's place in it (`ToServer::Travel`), and the server
//! decides (`net::travel`). Not shown in the world; the game's window to pick one is
//! `menu::travel`. The game draws the rocket (`show`), the cloud sea for our own flight
//! (`clouds`) and hears it (`audio::rocket`).

pub mod clouds;
pub mod flight;
pub mod shell;
pub mod show;

/// The game's side: the rockets drawn, our flight's clouds.
pub struct TravelPlugin;

impl bevy::app::Plugin for TravelPlugin {
    fn build(&self, app: &mut bevy::app::App) {
        app.add_plugins((show::ShowPlugin, clouds::CloudsPlugin));
    }
}

use bevy::prelude::*;

use crate::net::wire::fields;
use crate::shops::{heading_word, yaw_of};

/// The repo's list (`assets/travel.cfg`), for tests: the server has none of its own.
#[cfg(test)]
pub const LIST: &str = include_str!("../../assets/travel.cfg");

/// The most points a list may have (the window lists them all).
pub const MOST_POINTS: usize = 200;

/// A place quick travel goes to: where a car is set down and the way it faces there.
#[derive(Clone, Debug, PartialEq)]
pub struct TravelPoint {
    /// The village's name.
    pub name: String,
    /// Where the car is set down (map x and z), exactly as the list has it.
    pub at: Vec2,
    /// The way it faces there (compass degrees, 0 north, 90 east, as the gizmos show it).
    pub heading: f32,
}

impl TravelPoint {
    /// The yaw of a car set down there facing its `heading`.
    pub fn yaw(&self) -> f32 {
        yaw_of(self.heading)
    }
}

fields!(TravelPoint { name, at, heading });

/// Reads a list of travel points: one per line, x and z, the heading (compass degrees),
/// then the name, with `#` comments and blank lines skipped.
pub fn parse(text: &str) -> Result<Vec<TravelPoint>, String> {
    let mut points: Vec<TravelPoint> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let wrong = |what: &str| format!("line {}: {what}: {line}", n + 1);
        let mut words = line.split_whitespace();
        let mut number = || {
            (words.next())
                .and_then(|w| w.parse::<f32>().ok())
                .filter(|x| x.is_finite())
                .ok_or_else(|| wrong("needs x and z (m) first"))
        };
        let at = Vec2::new(number()?, number()?);
        let heading = heading_word(words.next())
            .ok_or_else(|| wrong("needs the heading (compass degrees) after x and z"))?;
        let name = words.collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(wrong("needs a name after the heading"));
        }
        if points.iter().any(|p| p.name == name) {
            return Err(wrong("a name already in the list"));
        }
        points.push(TravelPoint { name, at, heading });
    }
    if points.len() > MOST_POINTS {
        return Err(format!("more than {MOST_POINTS} points"));
    }
    Ok(points)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{RoadKind, Terrain};

    #[test]
    fn a_travel_list_reads_and_says_whats_wrong() {
        let points = parse("# comment\n1.5 -2 90 Somewhere Else\n\n3 4 0 There # here\n").unwrap();
        assert_eq!(
            points[0],
            TravelPoint {
                name: "Somewhere Else".into(),
                at: Vec2::new(1.5, -2.0),
                heading: 90.0,
            }
        );
        assert_eq!(points[1].name, "There");
        assert_eq!(
            parse("1 2 Here").unwrap_err(),
            "line 1: needs the heading (compass degrees) after x and z: 1 2 Here"
        );
        assert_eq!(
            parse("1 2 3").unwrap_err(),
            "line 1: needs a name after the heading: 1 2 3"
        );
        assert!(parse("1 2 3 A\n4 5 6 A").unwrap_err().contains("already"));
        assert!(parse("x 2 3 A").unwrap_err().contains("needs x and z"));
    }

    /// Every point of the repo's list is where a car can be set down and drive off: inside
    /// the barricades, on a parking lot or on a paved road for cars (not a track) facing
    /// along it, clear of houses, trees and parked cars, and away from every shop's and
    /// event's marker (a car there would be offered it, and be a ghost waiting at it).
    #[test]
    fn every_travel_point_is_on_paved_ground() {
        /// The least room from the point to anything standing (m): a car's half length
        /// and some.
        const CLEAR: f32 = 2.5;
        let terrain = Terrain::baked();
        let mut markers: Vec<(Vec2, String)> = (crate::shops::parse(crate::shops::LIST))
            .unwrap()
            .into_iter()
            .map(|shop| (shop.at, shop.name))
            .collect();
        let events = crate::events::parse(crate::events::LIST).unwrap();
        markers.extend(events.into_iter().map(|event| (event.at, event.name)));
        let points = parse(LIST).unwrap();
        assert!(points.len() > 20, "{} points", points.len());
        for point in &points {
            let (p, name) = (point.at, &point.name);
            assert!(terrain.set_down_inside(p), "{name} is past the barricades");
            let facing = Vec2::new(
                -crate::maths::sin(point.yaw()),
                -crate::maths::cos(point.yaw()),
            );
            if !terrain.in_lot(p, 3.0) {
                let road = terrain.closest_on_road(p, |r| {
                    r.for_cars() && r.kind.paved() && r.kind != RoadKind::Track
                });
                let (road, i, on) = road.unwrap();
                assert!(
                    p.distance(on) < road.width / 2.0,
                    "{name} is {:.1} m from a paved road's middle ({} m wide)",
                    p.distance(on),
                    road.width
                );
                let along = (road.points[i + 1] - road.points[i]).normalize();
                assert!(
                    facing.dot(along).abs() > 0.95,
                    "{name} faces across its road"
                );
            }
            let room = (terrain.obstacles.near(p, CLEAR + 5.0))
                .map(|o| {
                    let local = Vec2::from_angle(-o.angle).rotate(p - o.center);
                    (local.abs() - o.half).max(Vec2::ZERO).length()
                })
                .fold(f32::INFINITY, f32::min);
            assert!(
                room >= CLEAR,
                "{name} is {room:.1} m from something standing"
            );
            for (marker, shop) in &markers {
                assert!(
                    marker.distance(p) >= crate::net::spots::MARKER_CLEAR,
                    "{name} is {:.1} m from {shop}'s marker",
                    marker.distance(p)
                );
            }
        }
    }
}
