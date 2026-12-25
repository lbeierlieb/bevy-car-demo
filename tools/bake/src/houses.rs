//! What the game needs to give a house its looks beyond the outline: its kind (by the
//! `building` tag), a tagged roof shape and colours, which way the road is (its door and
//! front garden face it) and whether it's in a village's old core (near its church: some
//! there are half-timbered).

use std::collections::HashMap;

use crate::Point;
use crate::roads::Road;

/// A house's kind as the game numbers them (`buildings::BuildingKind`).
pub fn kind(tags: &crate::Tags) -> u8 {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    if tag("amenity") == Some("place_of_worship") {
        return CHURCH;
    }
    if tag("amenity") == Some("fire_station") || tag("building") == Some("fire_station") {
        return FIRE_STATION;
    }
    if tag("building") == Some("transformer_tower") {
        return TRANSFORMER_TOWER;
    }
    if tag("power") == Some("substation") {
        return STATION;
    }
    match tag("building").unwrap_or("yes") {
        "garage" | "garages" => GARAGE,
        "carport" | "roof" => CARPORT,
        "barn" | "farm_auxiliary" | "stable" | "cowshed" | "sty" | "silo" | "hangar" => BARN,
        "shed" | "hut" | "kiosk" | "greenhouse" | "allotment_house" => SHED,
        "church" | "chapel" | "cathedral" | "shrine" => CHURCH,
        "industrial" | "warehouse" | "manufacture" => HALL,
        "school" | "commercial" | "retail" | "office" | "public" | "hospital" | "kindergarten"
        | "civic" | "government" | "university" | "college" | "supermarket" | "service"
        | "sports_hall" | "train_station" | "hotel" | "transportation" => PLAIN,
        _ => HOUSE,
    }
}

/// What the tags say a building is, if they say anything but that it's one (then the
/// survey tells, `purpose.rs`).
pub fn tagged(tags: &crate::Tags) -> Option<u8> {
    let kind = kind(tags);
    let told = tags.get("building").is_some_and(|b| b != "yes");
    (kind != HOUSE || told).then_some(kind)
}

/// The kinds.
pub const HOUSE: u8 = 0;
pub const GARAGE: u8 = 1;
pub const BARN: u8 = 2;
pub const SHED: u8 = 3;
pub const CHURCH: u8 = 4;
/// Shops, schools, offices.
pub const PLAIN: u8 = 5;

/// An old transformer tower ("Turmstation"), and a transformer station's or substation's
/// small building: no windows, a steel door (the plots take them as untagged buildings,
/// `for_plots`).
pub const TRANSFORMER_TOWER: u8 = 6;
pub const STATION: u8 = 7;

/// A works' or farm's hall; a roof on posts.
pub const HALL: u8 = 8;
pub const CARPORT: u8 = 9;
/// A fire station: its bays' doors to the road.
pub const FIRE_STATION: u8 = 10;
pub const KINDS: usize = 11;

/// For the plots and gardens alone: a barn or hall the survey tells of (a tagged one is a
/// `BARN`): with its home's plot, a farm's if there's enough of them (`plots::FARM_BARNS`).
pub const OUTLYING: u8 = 100;

/// An untagged building this small (m²) is an outbuilding, whatever it's for.
const SMALL: f64 = 45.0;

/// The kind the plots and gardens see a building as: `tag` as its tags say, `kind` as the
/// survey tells too, `area` (m²). Small sheds stay untold (0: one by a drive becomes its
/// garage), as do the power's buildings; a carport is a garage.
pub fn for_plots(tag: Option<u8>, kind: u8, area: f64) -> u8 {
    match (tag, kind) {
        (_, TRANSFORMER_TOWER | STATION) => HOUSE,
        (_, CARPORT) => GARAGE,
        (Some(_), HALL) | (_, FIRE_STATION) => PLAIN,
        (Some(kind), _) => kind,
        (None, BARN | HALL | SHED) if area < SMALL => HOUSE,
        (None, BARN | HALL) => OUTLYING,
        (None, kind) => kind,
    }
}

/// Whether a kind is a farm building by its tags (a plot near one gets a yard, no front
/// garden).
pub fn farm(kind: u8) -> bool {
    kind == BARN
}

/// `roof:shape` as the game numbers them (`buildings::RoofShape::from_byte`; 0 untagged or
/// unknown).
pub fn roof_shape(tags: &crate::Tags) -> u8 {
    match tags.get("roof:shape").map(String::as_str) {
        Some("flat") => 1,
        Some("gabled" | "saltbox") => 2,
        Some("hipped" | "side_hipped" | "round" | "dome" | "onion") => 3,
        Some("half-hipped") => 4,
        Some("mansard" | "gambrel") => 5,
        Some("skillion" | "lean_to") => 6,
        Some("pyramidal") => 7,
        _ => 0,
    }
}

/// An OSM colour (a name or `#rrggbb`) as sRGB bytes.
pub fn colour(value: Option<&String>) -> Option<[u8; 3]> {
    let v = value?.trim().to_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let n = u32::from_str_radix(hex, 16).ok()?;
        return match hex.len() {
            6 => Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]),
            3 => Some([
                ((n >> 8) & 15) as u8 * 17,
                ((n >> 4) & 15) as u8 * 17,
                (n & 15) as u8 * 17,
            ]),
            _ => None,
        };
    }
    Some(match v.as_str() {
        "red" => [170, 50, 40],
        "darkred" | "dark_red" => [120, 35, 30],
        "brown" => [110, 70, 45],
        "darkbrown" => [80, 50, 35],
        "orange" => [200, 110, 60],
        "grey" | "gray" => [140, 140, 140],
        "darkgrey" | "darkgray" | "anthracite" => [70, 72, 76],
        "lightgrey" | "lightgray" | "silver" => [190, 190, 188],
        "black" => [40, 40, 42],
        "white" => [240, 238, 232],
        "beige" | "cream" => [225, 210, 175],
        "yellow" => [230, 205, 120],
        "green" => [70, 110, 70],
        "darkgreen" => [40, 70, 50],
        "blue" => [70, 90, 130],
        "pink" => [220, 160, 160],
        _ => return None,
    })
}

/// A building's centre (of its points).
fn centre(points: &[Point]) -> Point {
    let n = points.len().max(1) as f64;
    let (x, z) = points
        .iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    (x / n, z / n)
}

/// Per building, the way to the nearest point on a road for cars within `reach` of its
/// centre (unit), if any.
pub fn fronts(outlines: &[&[Point]], roads: &[Road], reach: f64) -> Vec<Option<Point>> {
    const CELL: f64 = 16.0;
    let cell = |v: f64| (v / CELL).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    for (r, road) in roads.iter().enumerate() {
        if !road.drivable() || road.path || road.bridge {
            continue;
        }
        for i in 0..road.points.len() - 1 {
            let (a, b) = (road.points[i], road.points[i + 1]);
            for cx in cell(a.0.min(b.0))..=cell(a.0.max(b.0)) {
                for cz in cell(a.1.min(b.1))..=cell(a.1.max(b.1)) {
                    grid.entry((cx, cz)).or_default().push((r, i));
                }
            }
        }
    }
    outlines
        .iter()
        .map(|o| {
            let c = centre(o);
            let mut best: Option<(f64, Point)> = None;
            let span = (reach / CELL).ceil() as i64;
            for cx in cell(c.0) - span..=cell(c.0) + span {
                for cz in cell(c.1) - span..=cell(c.1) + span {
                    for &(r, i) in grid.get(&(cx, cz)).map_or(&[][..], Vec::as_slice) {
                        let (a, b) = (roads[r].points[i], roads[r].points[i + 1]);
                        let (dx, dz) = (b.0 - a.0, b.1 - a.1);
                        let len2 = (dx * dx + dz * dz).max(1e-12);
                        let t = (((c.0 - a.0) * dx + (c.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
                        let p = (a.0 + dx * t, a.1 + dz * t);
                        let d = (p.0 - c.0).hypot(p.1 - c.1);
                        if d <= reach && best.is_none_or(|(e, _)| d < e) {
                            best = Some((d, p));
                        }
                    }
                }
            }
            best.and_then(|(d, p)| (d > 1e-6).then(|| ((p.0 - c.0) / d, (p.1 - c.1) / d)))
        })
        .collect()
}

/// Per building, whether it's within `reach` of a church (`kinds` 4): a village's old core.
pub fn cores(outlines: &[&[Point]], kinds: &[u8], reach: f64) -> Vec<bool> {
    let churches: Vec<Point> = (outlines.iter().zip(kinds))
        .filter(|(_, k)| **k == 4)
        .map(|(o, _)| centre(o))
        .collect();
    outlines
        .iter()
        .map(|o| {
            let c = centre(o);
            churches
                .iter()
                .any(|p| (p.0 - c.0).hypot(p.1 - c.1) < reach)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_read_names_and_hex() {
        let v = |s: &str| colour(Some(&s.to_string()));
        assert_eq!(v("#ff8000"), Some([255, 128, 0]));
        assert_eq!(v("#f80"), Some([255, 136, 0]));
        assert_eq!(v("Red"), Some([170, 50, 40]));
        assert_eq!(v("plaid"), None);
    }

    #[test]
    fn kinds_follow_the_building_tag() {
        let tags = |pairs: &[(&str, &str)]| -> crate::Tags {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(kind(&tags(&[("building", "garage")])), 1);
        assert_eq!(kind(&tags(&[("building", "farm_auxiliary")])), 2);
        assert_eq!(
            kind(&tags(&[
                ("building", "yes"),
                ("amenity", "place_of_worship")
            ])),
            4
        );
        assert_eq!(kind(&tags(&[("building", "house")])), 0);
        assert_eq!(
            kind(&tags(&[("building", "transformer_tower")])),
            TRANSFORMER_TOWER
        );
        assert_eq!(
            kind(&tags(&[("building", "yes"), ("power", "substation")])),
            STATION
        );
    }
}
