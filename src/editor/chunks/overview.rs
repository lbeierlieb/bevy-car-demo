//! The real country round the map, for the chunk view's greyed background: motorways,
//! trunk and primary roads, railways, rivers, canals and lakes, and the towns' and
//! villages' names within `MOST_REACH` of the centre, from one Overpass query, cached in
//! the bake's cache (`tools/bake/cache/overview_<query hash>_<bounds>.xml`), fetched on a
//! thread of its own.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use bevy::prelude::*;

use super::selection::MOST_REACH;
use crate::osm::{Frame, Osm};

/// Public Overpass servers, tried in turn (as the bake's).
const OVERPASS: &[&str] = &[
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
];
/// Generic, nothing about who runs it.
const USER_AGENT: &str = "car-sim-editor/0.1 (Bevy car simulation demo)";
/// The overview reaches this far past `MOST_REACH` (m).
const MARGIN: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Motorway,
    Trunk,
    Primary,
    Rail,
    River,
    Lake,
}

pub struct Line {
    pub kind: Kind,
    pub points: Vec<Vec2>,
    /// Its bounding box, to skip lines off screen.
    pub lo: Vec2,
    pub hi: Vec2,
}

#[derive(Default)]
pub struct Overview {
    pub lines: Vec<Line>,
    /// Places' names: where, the name, and whether a town (else a village).
    pub towns: Vec<(Vec2, String, bool)>,
}

/// The overview being fetched, there, or why not.
pub enum Fetch {
    Loading(Mutex<Receiver<Result<Overview, String>>>),
    Ready(Overview),
    Failed(String),
}

impl Fetch {
    /// Starts fetching (or reading the cache) on a thread of its own.
    pub fn start(frame: Frame) -> Fetch {
        let (send, receive) = channel();
        std::thread::spawn(move || {
            let _ = send.send(fetch(frame));
        });
        Fetch::Loading(Mutex::new(receive))
    }

    /// Takes up the thread's answer when it's come.
    pub fn poll(&mut self) {
        if let Fetch::Loading(receive) = self
            && let Ok(answer) = receive
                .get_mut()
                .map_err(drop)
                .and_then(|r| r.try_recv().map_err(drop))
        {
            *self = match answer {
                Ok(overview) => Fetch::Ready(overview),
                Err(e) => Fetch::Failed(e),
            };
        }
    }
}

/// The query for the box round the frame's centre.
fn query(frame: Frame) -> (String, String) {
    let reach = MOST_REACH as f64 + MARGIN;
    let corners = [
        (-reach, -reach),
        (reach, -reach),
        (-reach, reach),
        (reach, reach),
    ];
    let geo: Vec<(f64, f64)> = corners.iter().map(|&p| frame.to_geo(p)).collect();
    let (lat0, lat1) =
        (geo.iter().map(|g| g.0)).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let (lon0, lon1) =
        (geo.iter().map(|g| g.1)).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let bbox = format!("{lat0:.4},{lon0:.4},{lat1:.4},{lon1:.4}");
    let query = format!(
        "[out:xml][timeout:300];\
         (way[\"highway\"~\"^(motorway|trunk|primary)$\"]({bbox});\
         way[\"railway\"=\"rail\"]({bbox});\
         way[\"waterway\"~\"^(river|canal)$\"]({bbox});\
         way[\"natural\"=\"water\"]({bbox}););\
         out body qt;>;out skel qt;\
         node[\"place\"~\"^(city|town|village)$\"]({bbox});out body qt;"
    );
    (query, bbox)
}

fn fetch(frame: Frame) -> Result<Overview, String> {
    let (query, bbox) = query(frame);
    // Named by the query too, so a changed query fetches afresh (FNV-1a, as the bake).
    let hash = query.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    let cache = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/bake/cache");
    let path = cache.join(format!("overview_{hash:016x}_{bbox}.xml"));
    let xml = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => {
            let bytes = overpass(&query)?;
            let _ = std::fs::create_dir_all(&cache);
            if let Err(e) = std::fs::write(&path, &bytes) {
                warn!("Couldn't cache the overview in {}: {e}", path.display());
            }
            bytes
        }
    };
    let xml = String::from_utf8(xml).map_err(|e| e.to_string())?;
    parse(&xml, frame)
}

/// Posts the query to each server in turn. A busy server answers 429, 502 or 504, a
/// broken one a page without data: the next is tried.
fn overpass(query: &str) -> Result<Vec<u8>, String> {
    let mut errors = Vec::new();
    for server in OVERPASS {
        info!("Chunks' overview: POST {server}");
        match ureq::post(*server)
            .header("User-Agent", USER_AGENT)
            .send_form([("data", query)])
        {
            Ok(mut response) => {
                let body = (response.body_mut().with_config().limit(1 << 28))
                    .read_to_vec()
                    .map_err(|e| e.to_string())?;
                if body.windows(4).any(|w| w == b"<osm") {
                    return Ok(body);
                }
                let text = String::from_utf8_lossy(&body);
                let error = text.split("Error</strong>:").nth(1).unwrap_or(&text);
                errors.push(format!(
                    "{server}: no data ({})",
                    error.chars().take(100).collect::<String>().trim()
                ));
            }
            Err(ureq::Error::StatusCode(code @ (429 | 502 | 504))) => {
                errors.push(format!("{server}: busy ({code})"));
            }
            Err(e) => errors.push(format!("{server}: {e}")),
        }
        warn!("Chunks' overview: {}", errors[errors.len() - 1]);
    }
    Err(errors.join("; "))
}

fn parse(xml: &str, frame: Frame) -> Result<Overview, String> {
    let osm = Osm::parse(xml).map_err(|e| e.to_string())?;
    let local = |lat: f64, lon: f64| {
        let (x, z) = frame.to_local(lat, lon);
        Vec2::new(x as f32, z as f32)
    };
    let mut overview = Overview::default();
    for way in osm.ways.values() {
        let tag = |key: &str| way.meta.tags.get(key).map(String::as_str);
        let kind = match (
            tag("highway"),
            tag("railway"),
            tag("waterway"),
            tag("natural"),
        ) {
            (Some("motorway"), ..) => Kind::Motorway,
            (Some("trunk"), ..) => Kind::Trunk,
            (Some("primary"), ..) => Kind::Primary,
            (_, Some("rail"), ..) => Kind::Rail,
            (_, _, Some("river" | "canal"), _) => Kind::River,
            (.., Some("water")) => Kind::Lake,
            _ => continue,
        };
        let points: Vec<Vec2> = (way.refs.iter())
            .filter_map(|id| osm.nodes.get(id))
            .map(|n| local(n.lat, n.lon))
            .collect();
        if points.len() < 2 {
            continue;
        }
        let lo = points
            .iter()
            .copied()
            .reduce(Vec2::min)
            .expect("two points");
        let hi = points
            .iter()
            .copied()
            .reduce(Vec2::max)
            .expect("two points");
        overview.lines.push(Line {
            kind,
            points,
            lo,
            hi,
        });
    }
    for node in osm.nodes.values() {
        let tags = &node.meta.tags;
        if let (Some(place), Some(name)) = (tags.get("place"), tags.get("name")) {
            let town = place != "village";
            overview
                .towns
                .push((local(node.lat, node.lon), name.clone(), town));
        }
    }
    Ok(overview)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overview_reads_lines_and_towns() {
        let frame = Frame::around(50.0, 10.8);
        let xml = "<?xml version='1.0'?><osm version='0.6'>\
            <node id='1' lat='50.0' lon='10.8'/><node id='2' lat='50.01' lon='10.8'/>\
            <node id='3' lat='50.02' lon='10.81'><tag k='place' v='town'/>\
            <tag k='name' v='Somewhere'/></node>\
            <way id='5'><nd ref='1'/><nd ref='2'/><tag k='highway' v='motorway'/></way>\
            <way id='6'><nd ref='1'/><nd ref='2'/><tag k='highway' v='footway'/></way>\
            </osm>";
        let overview = parse(xml, frame).unwrap();
        assert_eq!(overview.lines.len(), 1);
        assert_eq!(overview.lines[0].kind, Kind::Motorway);
        // North is −z.
        assert!(overview.lines[0].points[1].y < -1000.0);
        assert_eq!(overview.towns.len(), 1);
        assert!(overview.towns[0].2);
        let (query, bbox) = query(frame);
        assert!(query.contains(&bbox) && query.starts_with("[out:xml]"));
    }
}

#[cfg(test)]
mod fetch_tests {
    /// Fetches Gerach's overview from Overpass (the network; ignored).
    #[test]
    #[ignore]
    fn fetch_gerachs_overview() {
        let terrain = crate::terrain::Terrain::baked();
        let overview = super::fetch(terrain.frame.unwrap()).unwrap();
        println!(
            "{} lines, {} towns",
            overview.lines.len(),
            overview.towns.len()
        );
    }
}
