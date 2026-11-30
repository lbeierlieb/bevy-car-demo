//! Dresden (`assets/dresden.terrain`, read from disk: it isn't built in), checked as a
//! server running it (`server --map`) needs it. The other tests stay on Gerach.

use std::collections::HashMap;
use std::sync::LazyLock;

use bevy::prelude::*;

use super::{RoadKind, Spawn, Terrain};

static DRESDEN: LazyLock<Terrain> = LazyLock::new(|| {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dresden.terrain");
    Terrain::read(&path).expect("assets/dresden.terrain")
});

#[test]
fn dresden_is_framed_in_zone_33_and_bakes_as_it_was() {
    let frame = DRESDEN.frame.expect("a frame");
    assert_eq!(frame.zone, 33);
    assert_eq!(frame.center, (51.0493, 13.742));
    assert_eq!(DRESDEN.bake_size(), "5760x4512");
    assert_eq!(DRESDEN.about(), super::ABOUT_DRESDEN);
}

/// Without `--spawn`, players start on the paved road nearest the map's centre.
#[test]
fn dresden_starts_near_its_centre() {
    let spawn = Spawn::for_map(&DRESDEN);
    assert_eq!(spawn.at, Vec2::ZERO);
    let (at, _) = DRESDEN.road_spawns(&spawn, 1, 0.0)[0];
    println!("starts at {at}");
    assert!(at.length() < 300.0, "starts at {at}");
}

/// Roads meet where they share a point: the drivable roads that hang together with the
/// biggest network hold nearly all the length (cut-off bits at the rim, car parks and
/// tracks mapped apart are the rest).
#[test]
fn dresden_roads_are_mostly_connected() {
    let roads: Vec<_> = DRESDEN
        .roads
        .iter()
        .filter(|r| r.kind != RoadKind::Water)
        .collect();
    let mut parent: Vec<usize> = (0..roads.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut at: HashMap<(i32, i32), usize> = HashMap::new();
    for (r, road) in roads.iter().enumerate() {
        for p in &road.points {
            let key = ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32);
            let other = *at.entry(key).or_insert(r);
            let (a, b) = (root(&mut parent, r), root(&mut parent, other));
            parent[a] = b;
        }
    }
    let mut length: HashMap<usize, f32> = HashMap::new();
    let mut total = 0.0;
    for (r, road) in roads.iter().enumerate() {
        let metres = *road.along.last().unwrap();
        *length.entry(root(&mut parent, r)).or_default() += metres;
        total += metres;
    }
    let biggest = length.values().copied().fold(0.0, f32::max);
    println!(
        "{} roads, {:.0} km, {} networks, the biggest {:.1} %",
        roads.len(),
        total / 1000.0,
        length.len(),
        biggest / total * 100.0
    );
    assert!(
        biggest > 0.9 * total,
        "the biggest network is {biggest} of {total} m"
    );
}

const SHOPS: &str = include_str!("../../assets/dresden/shops.cfg");
const EVENTS: &str = include_str!("../../assets/dresden/events.cfg");

/// The spawn the server is run with (`--spawn`): on Zwickauer Straße in front of the
/// climbing gym's lot, facing north-east.
#[test]
fn dresden_spawns_on_zwickauer_strasse() {
    let spawn = Spawn::parse("-1789 922 34").unwrap();
    let (at, yaw) = DRESDEN.road_spawns(&spawn, 1, 0.0)[0];
    assert!(at.distance(spawn.at) < 1.0, "starts at {at}");
    let heading = (-yaw.to_degrees()).rem_euclid(360.0);
    assert!((heading - 34.0).abs() < 5.0, "faces {heading}°");
}

/// One shop of every kind, all on the climbing gym's lot (user's decision, for now): each
/// marker on the lot's lanes, not out on Zwickauer Straße, and none on another's.
#[test]
fn dresden_shops_are_on_the_gym_lot() {
    use crate::shops::{self, MARKER_RADIUS, ShopKind};
    let list = shops::parse(SHOPS).unwrap();
    for kind in ShopKind::ALL {
        assert_eq!(
            list.iter().filter(|shop| shop.kind == kind).count(),
            1,
            "{kind:?}"
        );
    }
    // Zwickauer Straße along the lot (its centreline, south-west to north-east).
    let (street, along) = (
        Vec2::new(-1795.0, 931.0),
        Vec2::new(39.0, -57.0).normalize(),
    );
    let mut markers: Vec<(Vec2, &str)> = Vec::new();
    for shop in &list {
        let (marker, _) = shops::kerb(&DRESDEN, shop.at);
        println!("{} at {marker:.1}", shop.name);
        assert!(marker.distance(shop.at) < 5.0, "{} at {marker}", shop.name);
        assert!(
            marker.distance(Vec2::new(-1825.0, 911.0)) < 45.0,
            "{} is off the lot",
            shop.name
        );
        let off_street = (marker - street).perp_dot(along).abs();
        assert!(off_street > 15.0, "{} is on Zwickauer Straße", shop.name);
        for (other, name) in &markers {
            assert!(
                other.distance(marker) > 2.0 * MARKER_RADIUS + 1.0,
                "{} and {name} overlap",
                shop.name
            );
        }
        markers.push((marker, &shop.name));
    }
}

/// Every shop with wares sells everything of its kind of wares there is, and nothing else
/// (user's decision). The categories, from the catalogue: a showroom's and a used car
/// dealer's every trim; a tire shop's rims and tires; a car workshop's every part a
/// workshop fits that a stock car has, the factory's other options (`FACTORY_OPTIONS`)
/// and the factory engines; a tuning shop's every other part a workshop fits, and the
/// stock ones its work takes (engines and mounts for swaps, the plain rear subframe of a
/// chassis that takes an engine subframe, exhaust manifolds, the engine's and exhaust's
/// bolt-ons, anti-roll bars, the limited slip, the K's close-ratio gearbox); an engine
/// shop's long blocks, heads, what's inside them and adapter plates; a chassis shop's
/// what's welded in; a used parts shop's everything.
#[test]
fn dresden_shops_sell_their_whole_category() {
    use crate::items::{Item, Kind, PartDef, Trades};
    use crate::shops::{self, Shop, ShopKind};
    const FACTORY_OPTIONS: &[&str] = &[
        "tessel.rear-subframe.awd",
        "tessel.prop-shaft",
        "tessel.rear-drive-shafts",
        "aldine.rear-subframe.awd",
        "aldine.prop-shaft",
        "aldine.rear-drive-shafts",
        "aldine.brake.front-vented-large",
        "aldine.brake.rear-drum",
        "bothy.brake.front-vented-large",
        "bothy.brake.rear-disc",
    ];
    const TUNING_STOCK: &[&str] = &[
        "differential.limited-slip",
        "gearbox.k-6-speed-close-ratio-transverse",
    ];
    let catalogue = crate::catalogue::builtin();
    fn walk(catalogue: &crate::catalogue::Catalogue, item: &Item, ids: &mut Vec<String>) {
        ids.push(catalogue.defs[item.def].id.clone());
        for child in item.slots.iter().flatten() {
            walk(catalogue, child, ids);
        }
    }
    let mut stock_ids = Vec::new();
    for trim in &catalogue.trims {
        walk(&catalogue, &trim.car, &mut stock_ids);
    }
    let fits = |def: &PartDef, trade: Trades| {
        (catalogue.defs.iter())
            .any(|holder| (holder.slots.iter()).any(|s| s.takes(def) && s.trades.has(trade)))
    };
    let has = |id: &str| catalogue.defs.iter().any(|def| def.id == id);
    let workshop = |def: &PartDef| fits(def, Trades::WORKSHOP) && def.kind != Kind::LongBlock;
    let stock = |def: &PartDef| {
        workshop(def) && (stock_ids.contains(&def.id) || FACTORY_OPTIONS.contains(&def.id.as_str()))
    };
    let tuning_stock = |def: &PartDef| {
        matches!(
            def.kind,
            Kind::EngineMounts | Kind::Manifold | Kind::Turbo | Kind::AntiRollBar
        ) || matches!(def.kind, Kind::EnginePart(_)) && !fits(def, Trades::ENGINE)
            || def.kind == Kind::RearSubframe && has(&format!("{}.engine", def.id))
            || TUNING_STOCK.contains(&def.id.as_str())
    };
    // Whether a shop of `kind` is to sell `def` (None: it sells no parts).
    let part = |kind: ShopKind, def: &PartDef| match kind {
        ShopKind::Car => Some(stock(def)),
        ShopKind::Tuning => Some(workshop(def) && (!stock(def) || tuning_stock(def))),
        ShopKind::Tire => Some(matches!(def.kind, Kind::Rim | Kind::Tire)),
        ShopKind::Engine => Some(
            matches!(def.kind, Kind::LongBlock | Kind::Head | Kind::Adapter)
                || matches!(def.kind, Kind::EnginePart(_)) && !fits(def, Trades::WORKSHOP),
        ),
        ShopKind::Chassis => Some(fits(def, Trades::CHASSIS)),
        ShopKind::Used => Some(true),
        _ => None,
    };
    let dealers = |shop: &&Shop| matches!(shop.kind, ShopKind::Showroom | ShopKind::UsedCars);
    let list = shops::parse(SHOPS).unwrap();
    // The car dealers' lines name trims only (their `vireo.*` matches parts too, unread).
    let part_shops = || list.iter().filter(|shop| !dealers(shop));
    let sold_new = |id: &str| {
        (list.iter())
            .filter(|shop| shop.kind != ShopKind::Used)
            .any(|shop| shop.sells(id))
    };
    let mut nowhere = Vec::new();
    for def in catalogue.defs.iter().filter(|def| !def.absent) {
        if def.kind == Kind::Chassis {
            continue;
        }
        for shop in part_shops() {
            let wanted = part(shop.kind, def).unwrap_or(false);
            assert_eq!(shop.sells(&def.id), wanted, "{} and {}", shop.name, def.id);
        }
        if !sold_new(&def.id) {
            nowhere.push(def.id.as_str());
        }
    }
    for assembly in &catalogue.assemblies {
        for shop in part_shops() {
            let wanted = matches!(shop.kind, ShopKind::Car | ShopKind::Tuning | ShopKind::Used);
            assert_eq!(
                shop.sells(&assembly.id),
                wanted,
                "{} and {}",
                shop.name,
                assembly.id
            );
        }
    }
    for shop in list.iter().filter(dealers) {
        for trim in &catalogue.trims {
            assert!(shop.sells(&trim.id), "{} and {}", shop.name, trim.id);
        }
    }
    // Shops that sell nothing have no wares to list.
    for shop in &list {
        let sells_parts = part(shop.kind, &catalogue.defs[0]).is_some() || dealers(&shop);
        assert_eq!(!shop.sells.is_empty(), sells_parts, "{}", shop.name);
    }
    // A wheel is put together from a rim and a tire at the tire shop, never sold whole.
    assert_eq!(nowhere, ["wheel"]);
}

/// Gerach's shops (`assets/shops.cfg`) aren't each a whole category, but what Dresden's sell
/// new is sold somewhere in Gerach too, at a shop of the same kind: every part, engine and
/// trim of the catalogue can be had on either map.
#[test]
fn gerach_shops_sell_what_dresdens_do() {
    use crate::shops::{self, ShopKind};
    let catalogue = crate::catalogue::builtin();
    let parts: Vec<&str> = (catalogue.defs.iter())
        .filter(|def| !def.absent)
        .map(|def| def.id.as_str())
        .chain(catalogue.assemblies.iter().map(|a| a.id.as_str()))
        .collect();
    let trims: Vec<&str> = catalogue.trims.iter().map(|t| t.id.as_str()).collect();
    let (dresden, gerach) = (
        shops::parse(SHOPS).unwrap(),
        shops::parse(shops::LIST).unwrap(),
    );
    let mut missing = Vec::new();
    for kind in ShopKind::ALL.into_iter().filter(|&k| k != ShopKind::Used) {
        // The car dealers' lines name trims (their `vireo.*` matches parts too, unread).
        let dealer = matches!(kind, ShopKind::Showroom | ShopKind::UsedCars);
        for &id in if dealer { &trims } else { &parts } {
            let sells = |list: &[shops::Shop]| {
                (list.iter()).any(|shop| shop.kind == kind && shop.sells(id))
            };
            if sells(&dresden) && !sells(&gerach) {
                missing.push(format!("{kind:?} {id}"));
            }
        }
    }
    assert!(missing.is_empty(), "no Gerach shop sells {missing:#?}");
}

/// The car hunt and the heist: the server takes the bank's escape points (`resolve`), and
/// they're each farther from the bank.
#[test]
fn dresden_heist_escapes_are_on_the_banks_roads() {
    let mut events = crate::events::parse(EVENTS).unwrap();
    crate::events::resolve(&mut events, &DRESDEN).unwrap();
    let heist = (events.iter())
        .find(|event| event.kind == crate::events::EventKind::Heist)
        .unwrap();
    let distances: Vec<f32> = (heist.escapes.iter())
        .map(|escape| escape.distance(heist.at))
        .collect();
    println!("escapes {distances:?} m from the bank");
    assert!(distances.windows(2).all(|pair| pair[0] + 500.0 < pair[1]));
}
