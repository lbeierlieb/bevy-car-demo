//! Sport pitches and running tracks (user's decisions: from the map, goals and nets solid,
//! lines paint only): each closed `leisure=pitch` way on the map's chunks is a patch of
//! ground of its own (`format::pitch`; the game cuts it into the terrain and paints its
//! lines by its sport), its surface from `surface` (else by its sport: grass for soccer,
//! clay for tennis …), its frame the rectangle fitted to it (`min_rect`). Its things by
//! the same layout the game paints by (`format::pitch::soccer`, `tennis`, `court`):
//! - soccer: a goal at each end (full size on a full pitch, else a youth goal, a mini goal
//!   on a small pitch); floodlight masts along the touchlines on a hashed share of full
//!   ones (`FLOODLIT`);
//! - tennis: a net across each court; basketball: a hoop at each end; volleyball and
//!   beach volleyball: a net;
//! - several sports (`multi`, a list): a few lines, no things.
//!
//! `leisure=track`: a closed way round a field over `RING` wide is a running track's
//! inner edge, its lanes (`lanes`, else by its length) outward on tartan; any other is a
//! patch of its ground (closed) or a strip along it (open, `STRIP` wide). Things are
//! placed with `wayside::Placer` (their own way, `Facing::Fixed`, never moved to a road's
//! verge); what finds no place is dropped as the objects are.

use std::collections::BTreeMap;

use crate::Point;
use crate::format::pitch::{self, sport, surface};
use crate::format::thing;
use crate::gardens::{add, dot, roll, scale};
use crate::osm::{Frame, Osm, Tags};
use crate::wayside::{Facing, Piece, Placer, Wayside};

/// The share of full soccer pitches with floodlights, and their masts' heights (m).
const FLOODLIT: f64 = 0.4;
const MAST: (f64, f64) = (16.0, 22.0);
/// How far outside the touchline the masts stand (m).
const MAST_OUT: f64 = 3.0;
/// A closed track this wide at least (its fitted rectangle's narrow side, m) is a ring.
const RING: f64 = 30.0;
/// An open track's strip's width (m).
const STRIP: f64 = 3.0;

/// A patch of ground of its own (the terrain file's patches, `format::pitch`).
#[derive(Clone, Debug)]
pub struct Patch {
    pub sport: u8,
    pub surface: u8,
    pub lanes: u8,
    pub centre: Point,
    /// Radians from x towards z.
    pub angle: f64,
    pub length: f64,
    pub width: f64,
    /// A running track's inner edge (closed), its lanes on its left (`perp`).
    pub line: Vec<Point>,
    pub rings: Vec<Vec<Point>>,
}

impl Patch {
    /// A patch over `rings` (the first the outer), framed by the rectangle fitted to it.
    pub fn new(sport: u8, surface: u8, rings: Vec<Vec<Point>>) -> Self {
        let (centre, axis, half) = min_rect(&rings[0]);
        Self {
            sport,
            surface,
            lanes: 0,
            centre,
            angle: axis.1.atan2(axis.0),
            length: 2.0 * half.0,
            width: 2.0 * half.1,
            line: Vec::new(),
            rings,
        }
    }

    pub fn axis(&self) -> Point {
        (self.angle.cos(), self.angle.sin())
    }

    /// A point `along` its length and `across` it from its middle.
    pub fn at(&self, along: f64, across: f64) -> Point {
        let a = self.axis();
        add(add(self.centre, scale(a, along)), scale(perp(a), across))
    }
}

/// The game's `perp`: to the left of `a` as the file has it.
pub fn perp(a: Point) -> Point {
    (-a.1, a.0)
}

/// The smallest rectangle round `ring` with a side along one of its edges: its middle,
/// its long axis (unit) and its half length and width.
pub fn min_rect(ring: &[Point]) -> (Point, Point, (f64, f64)) {
    let n = ring.len();
    let mut best: Option<(f64, Point, Point, (f64, f64))> = None;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let d = (b.0 - a.0, b.1 - a.1);
        let len = dot(d, d).sqrt();
        if len < 1e-6 {
            continue;
        }
        let u = (d.0 / len, d.1 / len);
        let v = perp(u);
        let span = |dir: Point| {
            (ring.iter().map(|p| dot(*p, dir)))
                .fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
        };
        let ((u0, u1), (v0, v1)) = (span(u), span(v));
        let area = (u1 - u0) * (v1 - v0);
        if best.as_ref().is_none_or(|b| area < b.0 - 1e-9) {
            let centre = add(scale(u, (u0 + u1) / 2.0), scale(v, (v0 + v1) / 2.0));
            let (hu, hv) = ((u1 - u0) / 2.0, (v1 - v0) / 2.0);
            best = Some(if hu >= hv {
                (area, centre, u, (hu, hv))
            } else {
                (area, centre, v, (hv, hu))
            });
        }
    }
    best.map_or(((0.0, 0.0), (1.0, 0.0), (0.0, 0.0)), |(_, c, a, h)| {
        (c, a, h)
    })
}

/// What a pitch's `sport` is for.
fn sport_of(tags: &Tags) -> u8 {
    let Some(value) = tags.get("sport") else {
        return sport::NONE;
    };
    let balls: Vec<u8> = (value.split(';'))
        .filter_map(|s| match s.trim() {
            "soccer" => Some(sport::SOCCER),
            "tennis" => Some(sport::TENNIS),
            "basketball" => Some(sport::BASKETBALL),
            "volleyball" => Some(sport::VOLLEYBALL),
            "beachvolleyball" => Some(sport::BEACH_VOLLEYBALL),
            "multi" => Some(sport::MULTI),
            _ => None,
        })
        .collect();
    match balls.as_slice() {
        [one] => *one,
        [] => sport::NONE,
        _ => sport::MULTI,
    }
}

/// A patch's surface from its `surface` tag, else by its sport.
fn surface_of(tags: &Tags, what: u8) -> u8 {
    let tagged = tags.get("surface").map(|s| s.to_lowercase());
    match tagged.as_deref() {
        Some("grass") => surface::GRASS,
        Some("artificial_turf") => surface::ARTIFICIAL_TURF,
        // (A tennis court of "sand" is a clay court.)
        Some("clay") => surface::CLAY,
        Some("sand") if what == sport::TENNIS => surface::CLAY,
        Some("sand") => surface::SAND,
        Some("tartan") => surface::TARTAN,
        Some("asphalt" | "paved" | "concrete" | "acrylic" | "hard") => surface::ASPHALT,
        Some("paving_stones" | "sett" | "concrete:plates") => surface::PAVING,
        Some("fine_gravel" | "hartplatz" | "compacted") if what == sport::SOCCER => surface::CLAY,
        Some("fine_gravel" | "gravel" | "compacted" | "hartplatz") => surface::GRAVEL,
        Some("dirt" | "ground" | "earth" | "mud") => surface::DIRT,
        _ => match what {
            sport::TENNIS => surface::CLAY,
            sport::BASKETBALL | sport::MULTI => surface::ASPHALT,
            sport::BEACH_VOLLEYBALL => surface::SAND,
            sport::TRACK => surface::TARTAN,
            _ => surface::GRASS,
        },
    }
}

/// The pitches and tracks: their patches, and their things placed among what's on the
/// map.
pub struct Sport {
    pub patches: Vec<Patch>,
    pub wayside: Wayside,
}

pub fn sport(osm: &Osm, frame: &Frame, placer: &mut Placer) -> Sport {
    let mut out = Sport {
        patches: Vec::new(),
        wayside: Wayside {
            things: Vec::new(),
            dropped: Vec::new(),
            counts: BTreeMap::new(),
            skipped: BTreeMap::new(),
            moved: BTreeMap::new(),
            farthest: 0.0,
        },
    };
    for (&id, way) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
        let tags = &way.meta.tags;
        let leisure = tags.get("leisure").map(String::as_str);
        if !matches!(leisure, Some("pitch" | "track")) {
            continue;
        }
        let points: Vec<Point> = (way.refs.iter())
            .filter_map(|r| osm.nodes.get(r).filter(|n| !n.meta.deleted()))
            .map(|n| frame.to_local(n.lat, n.lon))
            .collect();
        let closed = way.refs.len() >= 4 && way.refs.first() == way.refs.last();
        if points.len() < 2 || !points.iter().all(|&p| (placer.inside)(p)) {
            *out.wayside
                .skipped
                .entry("pitches off the map's chunks")
                .or_default() += 1;
            continue;
        }
        if leisure == Some("track") {
            out.patches.extend(track(tags, &points, closed));
            continue;
        }
        if !closed {
            *out.wayside.skipped.entry("pitches not closed").or_default() += 1;
            continue;
        }
        let what = sport_of(tags);
        let patch = Patch::new(what, surface_of(tags, what), vec![points]);
        things(id as u64, &patch, placer, &mut out.wayside);
        out.patches.push(patch);
    }
    out
}

/// A track's patch: a running track's ring of lanes, or its ground.
fn track(tags: &Tags, points: &[Point], closed: bool) -> Option<Patch> {
    let running = tags
        .get("sport")
        .is_none_or(|s| s.contains("running") || s.contains("athletics"));
    let ground = surface_of(tags, if running { sport::TRACK } else { sport::NONE });
    if !closed {
        // A strip along it.
        let half = STRIP / 2.0;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for (i, &p) in points.iter().enumerate() {
            let d = direction(points, i, false);
            let n = scale(perp(d), half);
            left.push(add(p, n));
            right.push(add(p, scale(n, -1.0)));
        }
        right.reverse();
        let mut ring: Vec<Point> = left.into_iter().chain(right).collect();
        ring.push(ring[0]);
        return Some(Patch::new(sport::NONE, ground, vec![ring]));
    }
    let (_, _, half) = min_rect(&points[..points.len() - 1]);
    if 2.0 * half.1 < RING || !running {
        return Some(Patch::new(sport::NONE, ground, vec![points.to_vec()]));
    }
    // Smoothed (corners cut twice), then turned so its lanes lie on its left, outside.
    let mut line: Vec<Point> = points[..points.len() - 1].to_vec();
    for _ in 0..2 {
        let n = line.len();
        line = (0..n)
            .flat_map(|i| {
                let (a, b) = (line[i], line[(i + 1) % n]);
                [
                    add(scale(a, 0.75), scale(b, 0.25)),
                    add(scale(a, 0.25), scale(b, 0.75)),
                ]
            })
            .collect();
    }
    let area: f64 = (0..line.len())
        .map(|i| {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    if area > 0.0 {
        line.reverse();
    }
    let length: f64 = (0..line.len())
        .map(|i| {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            (b.0 - a.0).hypot(b.1 - a.1)
        })
        .sum();
    let lanes = tags
        .get("lanes")
        .and_then(|l| l.parse::<u8>().ok())
        .filter(|l| (1..=10).contains(l))
        .unwrap_or(if length >= 380.0 { 6 } else { 4 });
    let width = f64::from(lanes) * pitch::LANE + 0.2;
    let outer: Vec<Point> = (0..line.len())
        .map(|i| add(line[i], scale(miter(&line, i), width)))
        .collect();
    let close = |mut r: Vec<Point>| {
        r.push(r[0]);
        r
    };
    let (line, outer) = (close(line), close(outer));
    // (Its frame from the outer edge.)
    let mut patch = Patch::new(sport::TRACK, ground, vec![outer, line.clone()]);
    patch.lanes = lanes;
    patch.line = line;
    Some(patch)
}

/// The direction of a line at its point `i` (unit; the mean of the segments round it).
fn direction(points: &[Point], i: usize, closed: bool) -> Point {
    let n = points.len();
    let seg = |a: usize, b: usize| {
        let d = (points[b].0 - points[a].0, points[b].1 - points[a].1);
        let l = dot(d, d).sqrt().max(1e-9);
        (d.0 / l, d.1 / l)
    };
    let prev = if i > 0 {
        Some(seg(i - 1, i))
    } else if closed {
        Some(seg(n - 1, 0))
    } else {
        None
    };
    let next = if i + 1 < n {
        Some(seg(i, i + 1))
    } else if closed {
        Some(seg(n - 1, 0))
    } else {
        None
    };
    let sum = match (prev, next) {
        (Some(a), Some(b)) => add(a, b),
        (Some(a), None) | (None, Some(a)) => a,
        _ => (1.0, 0.0),
    };
    let l = dot(sum, sum).sqrt().max(1e-9);
    (sum.0 / l, sum.1 / l)
}

/// A closed line's mitred normal at its point `i` (to its left, as long as a unit offset
/// of its segments needs).
fn miter(line: &[Point], i: usize) -> Point {
    let n = line.len();
    let unit = |a: Point, b: Point| {
        let d = (b.0 - a.0, b.1 - a.1);
        let l = dot(d, d).sqrt().max(1e-9);
        perp((d.0 / l, d.1 / l))
    };
    let (a, b) = (
        unit(line[(i + n - 1) % n], line[i]),
        unit(line[i], line[(i + 1) % n]),
    );
    let sum = add(a, b);
    let l = dot(sum, sum).sqrt().max(1e-9);
    let m = (sum.0 / l, sum.1 / l);
    scale(m, 1.0 / dot(m, a).max(0.5))
}

/// Places a pitch's things.
fn things(id: u64, patch: &Patch, placer: &mut Placer, wayside: &mut Wayside) {
    let half = (patch.length / 2.0, patch.width / 2.0);
    let axis = patch.axis();
    let mut place = |what: &'static str, at: Point, piece: Piece, front: Point| {
        let result = placer.place(at, &[piece], None, Facing::Fixed(front), false);
        wayside.record(what, -(id as i64), at, result);
    };
    match patch.sport {
        sport::SOCCER => {
            let field = pitch::soccer(half);
            let (kind, variant) = field.goal;
            let (back, height) = if kind == thing::GOAL {
                (pitch::GOAL_BACK, 2.5)
            } else {
                (pitch::SMALL_GOAL_BACK, 2.1)
            };
            for end in [-1.0, 1.0] {
                let at = patch.at(end * (field.length / 2.0 + back), 0.0);
                let front = scale(axis, -end);
                place("goal", at, Piece::new(kind, variant, height), front);
            }
            if kind == thing::GOAL && roll(id, 40) < FLOODLIT {
                let height = MAST.0 + (MAST.1 - MAST.0) * roll(id, 41);
                for along in [-0.3, 0.3] {
                    for side in [-1.0, 1.0] {
                        let at =
                            patch.at(along * field.length, side * (field.width / 2.0 + MAST_OUT));
                        let front = scale(perp(axis), -side);
                        let piece = Piece::new(thing::FLOODLIGHT, 0, height);
                        place("floodlight", at, piece, front);
                    }
                }
            }
        }
        sport::TENNIS => {
            let (scale_down, courts) = pitch::tennis(half);
            if scale_down < 0.8 {
                return;
            }
            for (a, b) in courts {
                let at = patch.at(a, b);
                place(
                    "tennis net",
                    at,
                    Piece::new(thing::TENNIS_NET, 0, 1.07),
                    axis,
                );
            }
        }
        sport::BASKETBALL => {
            let (length, _) = pitch::court(half, pitch::BASKETBALL, 1.0);
            for end in [-1.0, 1.0] {
                let at = patch.at(end * (length / 2.0 - pitch::HOOP_IN), 0.0);
                place(
                    "basketball hoop",
                    at,
                    Piece::new(thing::HOOP, 0, 3.95),
                    scale(axis, -end),
                );
            }
        }
        sport::VOLLEYBALL | sport::BEACH_VOLLEYBALL => {
            let beach = patch.sport == sport::BEACH_VOLLEYBALL;
            let (_, width) = pitch::court(
                half,
                if beach {
                    pitch::BEACH
                } else {
                    pitch::VOLLEYBALL
                },
                pitch::NET_POST + 0.5,
            );
            if width + 2.0 * pitch::NET_POST > 2.0 * thing::BOX[thing::VOLLEY_NET as usize][0] {
                return;
            }
            place(
                "volleyball net",
                patch.centre,
                Piece::new(thing::VOLLEY_NET, u8::from(beach), 2.43),
                axis,
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_fits_a_turned_pitch() {
        let a: f64 = 0.4;
        let (u, v) = ((a.cos(), a.sin()), perp((a.cos(), a.sin())));
        let ring: Vec<Point> = [(-50.0, -30.0), (50.0, -30.0), (50.0, 30.0), (-50.0, 30.0)]
            .iter()
            .map(|&(x, y)| add(add((10.0, 5.0), scale(u, x)), scale(v, y)))
            .collect();
        let (centre, axis, half) = min_rect(&ring);
        assert!((centre.0 - 10.0).abs() < 1e-6 && (centre.1 - 5.0).abs() < 1e-6);
        assert!((dot(axis, u).abs() - 1.0).abs() < 1e-9);
        assert!((half.0 - 50.0).abs() < 1e-6 && (half.1 - 30.0).abs() < 1e-6);
    }

    #[test]
    fn a_pitchs_sport_and_surface_come_from_its_tags() {
        let tags = |pairs: &[(&str, &str)]| -> Tags {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        let soccer = tags(&[("sport", "soccer")]);
        assert_eq!(sport_of(&soccer), sport::SOCCER);
        assert_eq!(surface_of(&soccer, sport::SOCCER), surface::GRASS);
        let both = tags(&[("sport", "soccer;basketball"), ("surface", "hartplatz")]);
        assert_eq!(sport_of(&both), sport::MULTI);
        let tennis = tags(&[("sport", "tennis"), ("surface", "sand")]);
        assert_eq!(surface_of(&tennis, sport::TENNIS), surface::CLAY);
        let beach = tags(&[("sport", "beachvolleyball")]);
        assert_eq!(surface_of(&beach, sport_of(&beach)), surface::SAND);
    }

    /// A track's ring lies outside its line, its lanes on the line's left.
    #[test]
    fn a_running_tracks_lanes_lie_outside_its_inner_edge() {
        let ring: Vec<Point> = (0..=24)
            .map(|k| {
                let a = -(k as f64) * std::f64::consts::TAU / 24.0;
                (60.0 * a.cos(), 35.0 * a.sin())
            })
            .collect();
        let tags: Tags = [("sport", "running"), ("surface", "tartan")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        for ring in [ring.clone(), ring.iter().rev().copied().collect()] {
            let patch = track(&tags, &ring, true).unwrap();
            assert_eq!((patch.sport, patch.lanes), (sport::TRACK, 4));
            let (a, b) = (patch.line[0], patch.line[1]);
            let d = (b.0 - a.0, b.1 - a.1);
            let out = add(a, scale(perp(d), 0.5 / dot(d, d).sqrt()));
            assert!(!crate::terrain::inside(&patch.line, out));
            assert!(crate::terrain::inside(&patch.rings[0], out));
        }
    }
}
