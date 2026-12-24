//! `bake detail`: OpenStreetMap's objects of the kinds the world's detail is made of
//! (power lines and their towers and poles, substations, generators and solar plants,
//! masts and towers, wayside crosses, shrines and memorials, bus stops and shelters,
//! hunting stands, sport pitches' sport, places' names, place-name signs, fountains,
//! benches, notice boards, containers, hydrants), added to a map file whose areas were imported
//! before `import` fetched them (it fetches them for new areas too: `clauses`).
//!
//! It only adds: elements not in the file yet (nodes, ways and the nodes they need, also
//! those past the map's edge: a power line comes whole), and the keys in `KEYS` that
//! elements already in it lack (`Osm::retag`). Never a value changed, never an element
//! kept as deleted brought back (nor a way that needs one of its nodes), never one twice
//! (elements are matched by id). Deterministic: the answer of each query is cached by
//! the query, and the file is written in id order.

use crate::osm::{Osm, Tags};
use crate::{Error, Frame, Region};

/// What `detail` fetches, as Overpass filters, each for nodes and ways, and (`true`)
/// multipolygons. Extend it (and `KEYS`, and the mapping guide) when a phase of the
/// world's detail needs more; a run adds only what's new.
const KINDS: &[(&str, bool)] = &[
    // Lines, cables, towers, poles, portals, substations, transformers, generators and
    // plants (solar parks, the wind turbine, rooftop panels).
    ("[\"power\"]", true),
    (
        "[\"man_made\"~\"^(mast|tower|water_tower|chimney|silo|storage_tank|cross|flagpole)$\"]",
        false,
    ),
    (
        "[\"historic\"~\"^(wayside_cross|wayside_shrine|tree_shrine|memorial)$\"]",
        false,
    ),
    // Bus stops: the stop's node (often on the road) and its platform beside the road.
    ("[\"highway\"=\"bus_stop\"]", false),
    ("[\"public_transport\"=\"platform\"]", false),
    ("[\"amenity\"~\"^(shelter|hunting_stand)$\"]", false),
    // Pitches and tracks are in the file already (`leisure`); this brings their sport.
    ("[\"sport\"]", false),
    // What stands about a village.
    (
        "[\"amenity\"~\"^(fountain|drinking_water|recycling|bench|post_box)$\"]",
        false,
    ),
    ("[\"man_made\"~\"^(water_well|street_cabinet)$\"]", false),
];

/// The same for nodes alone (their tags on ways say something else): places, place-name
/// signs, dead ends, notice boards and maps, hydrants.
const NODES: &[&str] = &[
    "[\"place\"~\"^(city|town|village|hamlet|suburb|isolated_dwelling)$\"]",
    "[\"traffic_sign\"=\"city_limit\"]",
    "[\"noexit\"=\"yes\"]",
    "[\"information\"~\"^(board|map)$\"]",
    "[\"emergency\"=\"fire_hydrant\"]",
];

/// The keys added to elements already in the file: those `osm::KEEP` gained for the
/// world's detail. (`height`, `name`, `amenity`, `highway`, `leisure` and `surface`
/// were kept before.)
pub const KEYS: &[&str] = &[
    "bench",
    "board_type",
    "bus",
    "cables",
    "colour",
    "design",
    "direction",
    "emergency",
    "generator:method",
    "generator:place",
    "generator:source",
    "generator:type",
    "historic",
    "hunting_stand",
    "information",
    "line",
    "line_attachment",
    "location",
    "man_made",
    "material",
    "memorial",
    "noexit",
    "place",
    "plant:source",
    "power",
    "public_transport",
    "recycling_type",
    "rotor:diameter",
    "shelter",
    "shelter_type",
    "sport",
    "structure",
    "support",
    "tower:construction",
    "tower:type",
    "traffic_sign",
    "voltage",
    "wires",
];

/// The Overpass union's clauses for `KINDS` in a box (`south,west,north,east`).
pub fn clauses(bbox: &str) -> String {
    let mut out = String::new();
    for (filter, multipolygons) in KINDS {
        out += &format!("nw{filter}({bbox});");
        if *multipolygons {
            out += &format!("relation[\"type\"=\"multipolygon\"]{filter}({bbox});");
        }
    }
    for filter in NODES {
        out += &format!("node{filter}({bbox});");
    }
    out
}

/// What `KINDS` an element is, for the counts printed (the first that matches).
fn kind(tags: &Tags) -> Option<String> {
    for key in [
        "power",
        "man_made",
        "historic",
        "amenity",
        "public_transport",
        "place",
        "traffic_sign",
        "information",
        "emergency",
        "noexit",
    ] {
        if let Some(value) = tags.get(key) {
            return Some(format!("{key}={value}"));
        }
    }
    if tags.get("highway").map(String::as_str) == Some("bus_stop") {
        return Some("highway=bus_stop".into());
    }
    tags.contains_key("sport").then(|| "sport".into())
}

/// Adds the detail of the chunk list's chunks (centre and list file) to the map file.
pub fn detail(map: &str, lat: &str, lon: &str, list: &str) -> Result<(), Error> {
    let mut osm = Osm::parse(&std::fs::read_to_string(map)?)?;
    let (center, chunks) = crate::extent(lat, lon, list)?;
    let frame = Frame::in_zone(center.0, center.1, Region::at(center)?.zone());
    let mut fresh = Osm::default();
    let boxes = chunks.boxes(|_| false);
    for (k, b) in boxes.iter().enumerate() {
        let geo = crate::geo_box(&chunks, &frame, *b);
        let bbox = format!("{:.6},{:.6},{:.6},{:.6}", geo[0], geo[1], geo[2], geo[3]);
        eprintln!("box {} of {}: chunks {b:?}", k + 1, boxes.len());
        let query = format!(
            "[out:xml][timeout:600];({});(._;>;);out body;",
            clauses(&bbox)
        );
        // Cached by the query too, so asking for more fetches again (FNV-1a).
        let hash = query.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
        let name = format!("detail_{bbox}_{hash:016x}.xml");
        let xml = crate::cached(&name, || crate::overpass(&query, &bbox))?;
        let mut part = Osm::parse(&String::from_utf8(xml)?)?;
        part.strip_tags();
        part.bounds.clear();
        fresh.merge(part);
    }
    let (tagged, added) = add(&mut osm, &fresh);
    let told = municipalities(&mut osm)?;
    eprintln!("{told} places told their municipality and district");
    std::fs::write(map, osm.write())?;
    eprintln!(
        "{map}: added {} tags to elements in it, {} elements",
        tagged.values().sum::<usize>(),
        added.values().sum::<usize>()
    );
    for (key, count) in &tagged {
        eprintln!("  tag {key}: {count}");
    }
    for (kind, count) in &added {
        eprintln!("  new {kind}: {count}");
    }
    Ok(())
}

/// Tells the places (`place` nodes) that lack it which municipality and district they lie
/// in (`is_in:municipality`, `is_in:county`: what stands on their place-name signs below
/// the name), by the outlines of OSM's boundaries (`admin_level` 8 and 6), which are far
/// too long to keep in the file. How many it told.
fn municipalities(osm: &mut Osm) -> Result<usize, Error> {
    let places: Vec<(i64, (f64, f64))> = (osm.nodes.iter())
        .filter(|(_, n)| !n.meta.deleted() && n.meta.tags.contains_key("place"))
        .filter(|(_, n)| !n.meta.tags.contains_key("is_in:municipality"))
        .map(|(&id, n)| (id, (n.lon, n.lat)))
        .collect();
    if places.is_empty() {
        return Ok(0);
    }
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &(_, p) in &places {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let bbox = format!("{:.6},{:.6},{:.6},{:.6}", lo.1, lo.0, hi.1, hi.0);
    let query = format!(
        "[out:xml][timeout:600];relation[\"boundary\"=\"administrative\"]\
         [\"admin_level\"~\"^(6|8)$\"]({bbox});(._;>;);out body;"
    );
    let xml = crate::cached(&format!("boundaries_{bbox}.xml"), || {
        crate::overpass(&query, &bbox)
    })?;
    let borders = Osm::parse(&String::from_utf8(xml)?)?;
    let mut told = 0;
    for relation in borders.relations.values() {
        let tag = |k: &str| relation.meta.tags.get(k).map(String::as_str);
        let (key, Some(name)) = (
            match tag("admin_level") {
                Some("8") => "is_in:municipality",
                _ => "is_in:county",
            },
            tag("name"),
        ) else {
            continue;
        };
        // (Its border's pieces, in any order: inside by how many a ray crosses.)
        let pieces: Vec<[(f64, f64); 2]> = (relation.members.iter())
            .filter_map(|m| borders.ways.get(&m.id).filter(|_| m.kind == "way"))
            .flat_map(|w| w.refs.windows(2))
            .filter_map(|w| Some([borders.nodes.get(&w[0])?, borders.nodes.get(&w[1])?]))
            .map(|n| n.map(|n| (n.lon, n.lat)))
            .collect();
        for &(id, p) in &places {
            let crossed = (pieces.iter())
                .filter(|[a, b]| {
                    (a.1 > p.1) != (b.1 > p.1)
                        && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0)
                })
                .count();
            if crossed % 2 == 1 {
                let tags = &mut osm.nodes.get_mut(&id).expect("a place").meta.tags;
                tags.entry(key.into()).or_insert_with(|| name.into());
                told += usize::from(key == "is_in:municipality");
            }
        }
    }
    Ok(told)
}

/// Adds `fresh` to `osm` as `detail` does: the `KEYS` its elements lack, then the
/// elements it hasn't got. Returns the tags added per key and the elements added per
/// kind (`kind`; ways' and relations' plain nodes as "nodes of ways", ways skipped for a
/// deleted node as "skipped: …").
fn add(
    osm: &mut Osm,
    fresh: &Osm,
) -> (
    std::collections::BTreeMap<String, usize>,
    std::collections::BTreeMap<String, usize>,
) {
    let tagged = osm.retag(fresh, KEYS);
    let mut added = std::collections::BTreeMap::<String, usize>::new();
    let mut count = |kind: String| *added.entry(kind).or_default() += 1;
    let deleted = |osm: &Osm, id: &i64| osm.nodes.get(id).is_some_and(|n| n.meta.deleted());
    let mut needed = std::collections::BTreeSet::new();
    for (id, way) in &fresh.ways {
        if osm.ways.contains_key(id) {
            continue;
        }
        let what = kind(&way.meta.tags).unwrap_or_else(|| "other way".into());
        if way.refs.iter().any(|r| deleted(osm, r)) {
            count(format!("skipped: {what} way with a deleted node"));
            continue;
        }
        needed.extend(way.refs.iter().copied());
        osm.ways.insert(*id, way.clone());
        count(format!("{what} way"));
    }
    for (id, relation) in &fresh.relations {
        if osm.relations.contains_key(id) {
            continue;
        }
        // Only members the file has (or gets), as `import` keeps them.
        let mut relation = relation.clone();
        relation.members.retain(|m| match m.kind.as_str() {
            "node" => fresh.nodes.contains_key(&m.id) || osm.nodes.contains_key(&m.id),
            "way" => osm.ways.get(&m.id).is_some_and(|w| !w.meta.deleted()),
            _ => false,
        });
        if relation.members.is_empty() {
            continue;
        }
        for m in &relation.members {
            if m.kind == "node" {
                needed.insert(m.id);
            }
        }
        let what = kind(&relation.meta.tags).unwrap_or_else(|| "other".into());
        osm.relations.insert(*id, relation);
        count(format!("{what} relation"));
    }
    for (id, node) in &fresh.nodes {
        if osm.nodes.contains_key(id) {
            continue;
        }
        match kind(&node.meta.tags) {
            Some(what) => count(format!("{what} node")),
            None if needed.contains(id) => count("nodes of ways".into()),
            // A node only a skipped way needed.
            None => continue,
        }
        osm.nodes.insert(*id, node.clone());
    }
    (tagged, added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_only_adds() {
        let here = "<osm version='0.6'>\n\
            <node id='1' version='1' lat='50' lon='10.8'><tag k='highway' v='bus_stop' /></node>\n\
            <node id='2' version='1' lat='50' lon='10.9' />\n\
            <node id='3' action='delete' version='1' lat='50.1' lon='10.9' />\n\
            <node id='4' action='delete' version='1' lat='50.1' lon='10.8'><tag k='power' v='pole' /></node>\n\
            <way id='10' version='1'><nd ref='1' /><nd ref='2' /><tag k='leisure' v='pitch' /></way>\n\
            </osm>\n";
        let fresh = "<osm version='0.6'>\n\
            <node id='1' version='2' lat='50.001' lon='10.8'><tag k='highway' v='platform' />\
            <tag k='bus' v='yes' /><tag k='shelter' v='yes' /></node>\n\
            <node id='2' version='1' lat='50' lon='10.9' />\n\
            <node id='3' version='2' lat='50.1' lon='10.9' />\n\
            <node id='4' version='2' lat='50.1' lon='10.8'><tag k='power' v='pole' /></node>\n\
            <node id='5' version='1' lat='50.2' lon='10.9'><tag k='power' v='tower' /></node>\n\
            <node id='6' version='1' lat='50.3' lon='10.9'><tag k='power' v='tower' /></node>\n\
            <node id='7' version='1' lat='50.3' lon='11' />\n\
            <node id='8' version='1' lat='50.3' lon='11.1' />\n\
            <node id='9' version='1' lat='50.3' lon='11.2'><tag k='historic' v='wayside_cross' /></node>\n\
            <way id='10' version='2'><nd ref='1' /><tag k='sport' v='soccer' />\
            <tag k='leisure' v='track' /></way>\n\
            <way id='11' version='1'><nd ref='5' /><nd ref='6' /><tag k='power' v='line' /></way>\n\
            <way id='12' version='1'><nd ref='3' /><nd ref='7' /><tag k='power' v='minor_line' /></way>\n\
            <way id='13' version='1'><nd ref='8' /><nd ref='5' /><tag k='power' v='minor_line' /></way>\n\
            </osm>\n";
        let mut osm = Osm::parse(here).unwrap();
        let (tagged, added) = add(&mut osm, &Osm::parse(fresh).unwrap());
        // Existing elements gain only missing keys.
        let stop = &osm.nodes[&1];
        assert_eq!(stop.meta.tags["highway"], "bus_stop");
        assert_eq!(stop.meta.tags["bus"], "yes");
        assert_eq!(stop.lat, 50.0);
        assert_eq!(osm.ways[&10].meta.tags["leisure"], "pitch");
        assert_eq!(osm.ways[&10].meta.tags["sport"], "soccer");
        assert_eq!(osm.ways[&10].refs, [1, 2]);
        assert_eq!(tagged.values().sum::<usize>(), 3);
        // Deleted elements stay deleted, and a way needing one isn't added (nor its
        // other plain node).
        assert!(osm.nodes[&3].meta.deleted() && osm.nodes[&4].meta.deleted());
        assert!(!osm.ways.contains_key(&12) && !osm.nodes.contains_key(&7));
        // The rest is added once.
        assert!(osm.ways.contains_key(&11) && osm.ways.contains_key(&13));
        assert!([5, 6, 8, 9].iter().all(|id| osm.nodes.contains_key(id)));
        assert_eq!(added["power=tower node"], 2);
        assert_eq!(added["nodes of ways"], 1);
        assert_eq!(added["power=minor_line way"], 1);
        let again = osm.write();
        let (tagged, added) = add(&mut osm, &Osm::parse(fresh).unwrap());
        assert!(tagged.is_empty() && added.keys().all(|k| k.starts_with("skipped")));
        assert_eq!(osm.write(), again);
    }

    #[test]
    fn the_keys_added_are_kept() {
        for key in KEYS {
            assert!(crate::osm::KEEP.contains(key), "{key} isn't in osm::KEEP");
        }
    }
}
