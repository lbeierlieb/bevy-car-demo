//! The roofs of the buildings drawn as their outline's fitted box (no survey shape of their
//! own, or one `shapes.rs` or the roads dropped), as the survey (LoD2) has them: form, the
//! ridge's way, the eaves' and the ridge's height. The walls stay the box.
//!
//! Which survey building tells a box's roof: the one covering most of its outline (of several
//! that make up a house so its main one), if it covers `COVERED` of it; or `PARTLY` of it
//! where most of the survey building lies in this outline, or as much and it's no other
//! building's (the map has the house a few metres off). A survey building much bigger than the
//! outline (`BIGGER`: a row of houses, an outline split into boxes) tells only what stands in
//! it. The others keep the game's guess.
//!
//! The form is read off the roof's faces, sampled on a grid from above (each point its
//! highest face), not off the survey's roof type: that names a roof by its code even where
//! only one end is hipped (three in five of its hipped roofs) or a shallow slope is called
//! flat, and agrees with the faces otherwise. The faces are sorted by the four ways a house's
//! sides face; the two opposite ones with most of the roof are the slopes to the ridge, their
//! biggest faces the main ones (their mean eave the eaves). A face of the other two ways is a
//! hip only where it lies across the ridge's line (`ACROSS`) and reaches up to it (`UP`): a
//! wing's or a dormer's slopes don't.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, TAU};

use crate::Point;
use crate::format::looks;
use crate::lod2::{Lod2, P3, Surface};
use crate::shapes::{area, bounds, inside_ring, newell};

/// The share of an outline the survey's building must cover.
const COVERED: f64 = 0.5;
/// Or this share, with as much of the survey's building in the outline.
const PARTLY: f64 = 0.3;
/// A survey building this many times as big as the outline tells only what's in it.
const BIGGER: f64 = 1.6;
/// The grids' step (m; coarser for big ones, `MOST_SAMPLES`).
const STEP: f64 = 0.25;
const MOST_SAMPLES: f64 = 3000.0;
/// A roof less steep than this (its normal's upright share, 5.7°) is flat; one flat over
/// this share of it too.
const LEVEL: f64 = 0.995;
const FLAT: f64 = 0.55;
/// A roof with less than this share of its slopes on one side of the ridge falls one way.
const ONE_WAY: f64 = 0.12;
/// A hip's middle lies this near the ridge's line (of the roof's width), its top within this
/// of the rise under the ridge, and it is this share of the roof at least.
const ACROSS: f64 = 0.13;
const UP: f64 = 0.35;
const LEAST_HIP: f64 = 0.004;
/// A gable reaching this far up is one to the ridge.
const GABLE: f64 = 0.93;
/// Eaves lower than this (m) are no house's.
const LOWEST: f64 = 1.6;
/// Index cells (m).
const CELL: f64 = 32.0;

/// `roof:shape`'s numbers (the terrain file's).
const FLAT_ROOF: u8 = 1;
const GABLED: u8 = 2;
const HIPPED: u8 = 3;
const HALF_HIPPED: u8 = 4;
const SKILLION: u8 = 6;

/// A box's roof.
#[derive(Clone, Debug)]
pub struct Roof {
    /// As `roof:shape`'s numbers.
    pub form: u8,
    /// The way its ridge runs, or a skillion falls (radians from x towards z).
    pub way: f64,
    /// Its eaves over the mean ground at the outline's points, its ridge over the eaves (m).
    pub eave: f64,
    pub rise: f64,
    /// How far up the gables reach at the ridge's far end and its near one (of the rise).
    pub knees: [f64; 2],
}

impl Roof {
    /// As the terrain file has it.
    pub fn bytes(&self) -> Vec<u8> {
        let cm = |v: f64| ((v * 100.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes();
        let mut out = vec![self.form, looks::byte_of_way(self.way)];
        out.extend(cm(self.eave));
        out.extend(cm(self.rise));
        out.extend(self.knees.map(|k| (k * 255.0).round() as u8));
        out
    }
}

/// What was found, for the log.
#[derive(Default, Debug)]
pub struct Counts {
    pub boxes: usize,
    pub nothing_there: usize,
    pub poor_match: usize,
    pub no_roof: usize,
    /// Flat, gabled, hipped at one end, hipped, half-hipped, falling one way.
    pub forms: [usize; 6],
}

/// Whether `p` is inside a surface's rings (even-odd, from above).
fn within(s: &[Vec<Point>], p: Point) -> bool {
    s.iter().filter(|r| inside_ring(r, p)).count() % 2 == 1
}

/// The grid points of a box inside `keep`.
fn samples((lo, hi): (Point, Point), keep: impl Fn(Point) -> bool) -> (Vec<Point>, f64) {
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    if w <= 0.0 || h <= 0.0 {
        return (Vec::new(), STEP);
    }
    let step = STEP.max((w * h / MOST_SAMPLES).sqrt());
    let n = |v: f64| (v / step).ceil() as usize;
    let at = |i: usize, j: usize| {
        (
            lo.0 + (i as f64 + 0.5) * step,
            lo.1 + (j as f64 + 0.5) * step,
        )
    };
    let points = (0..n(w))
        .flat_map(|i| (0..n(h)).map(move |j| (i, j)))
        .map(|(i, j)| at(i, j))
        .filter(|&p| keep(p))
        .collect();
    (points, step)
}

/// The roofs of `boxes` (buildings drawn as their outline's box: their place, outline), by
/// building. `taken`: the survey buildings (their ids) whose shapes others have; `local`: UTM to local metres; `ground`: the bake's ground (local).
pub fn roofs(
    survey: &[Lod2],
    boxes: &[(usize, &[Point])],
    taken: &HashSet<u64>,
    local: &dyn Fn(f64, f64) -> Point,
    ground: &dyn Fn(Point) -> f64,
) -> (Vec<(usize, Roof)>, Counts) {
    let flat = |s: &Surface| -> Vec<Vec<Point>> {
        (s.rings.iter())
            .map(|r| r.iter().map(|p| local(p[0], p[1])).collect())
            .collect()
    };
    let prints: Vec<Vec<Vec<Point>>> = (survey.iter())
        .map(|b| b.grounds.iter().flat_map(&flat).collect())
        .collect();
    let cell = |v: f64| (v / CELL).floor() as i64;
    let mut index: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, rings) in prints.iter().enumerate() {
        let Some(ring) = rings.first() else { continue };
        let (lo, hi) = bounds(ring);
        for cx in cell(lo.0)..=cell(hi.0) {
            for cz in cell(lo.1)..=cell(hi.1) {
                index.entry((cx, cz)).or_default().push(k);
            }
        }
    }
    // Per box the survey building with the most of it (its place, m²), and per survey
    // building the box it has the most of.
    let mut told: Vec<Option<(usize, f64)>> = Vec::with_capacity(boxes.len());
    let mut most: HashMap<usize, (f64, usize)> = HashMap::new();
    for &(b, outline) in boxes {
        let (lo, hi) = bounds(outline);
        let mut near: Vec<usize> = (cell(lo.0)..=cell(hi.0))
            .flat_map(|cx| (cell(lo.1)..=cell(hi.1)).map(move |cz| (cx, cz)))
            .flat_map(|c| index.get(&c).into_iter().flatten().copied())
            .collect();
        near.sort_unstable();
        near.dedup();
        let (points, step) = samples((lo, hi), |p| inside_ring(outline, p));
        let mut best: Option<(usize, f64)> = None;
        for k in near {
            let hits = points.iter().filter(|&&p| within(&prints[k], p)).count();
            let over = hits as f64 * step * step;
            if hits == 0 {
                continue;
            }
            if best.is_none_or(|(_, o)| over > o) {
                best = Some((k, over));
            }
            let e = most.entry(k).or_insert((over, b));
            if over > e.0 {
                *e = (over, b);
            }
        }
        told.push(best);
    }
    let mut counts = Counts {
        boxes: boxes.len(),
        ..Default::default()
    };
    let mut out = Vec::new();
    for (&(b, outline), best) in boxes.iter().zip(told) {
        let Some((k, over)) = best else {
            counts.nothing_there += 1;
            continue;
        };
        let size: f64 = prints[k].iter().map(|r| area(r)).sum();
        let (of_box, of_survey) = (over / area(outline), over / size.max(1e-9));
        let shared = of_survey >= COVERED
            || (of_survey >= PARTLY && most[&k].1 == b && !taken.contains(&survey[k].id));
        if of_box < COVERED && !(of_box >= PARTLY && shared) {
            counts.poor_match += 1;
            continue;
        }
        let part = (size > BIGGER * area(outline)).then_some(outline);
        let faces: Vec<Face> = (survey[k].roofs.iter())
            .filter_map(|s| Face::of(s, local))
            .collect();
        let Some(mut roof) =
            read(&prints[k], &faces, part).filter(|r| r.eave - survey[k].ground() >= LOWEST)
        else {
            counts.no_roof += 1;
            continue;
        };
        roof.eave -= outline.iter().map(|&p| ground(p)).sum::<f64>() / outline.len() as f64;
        counts.forms[match (roof.form, roof.knees) {
            (FLAT_ROOF, _) => 0,
            (GABLED, _) => 1,
            (HIPPED, _) => 3,
            (SKILLION, _) => 5,
            (_, [a, b]) if a.max(b) == 1.0 && a.min(b) < 0.2 => 2,
            _ => 4,
        }] += 1;
        out.push((b, roof));
    }
    (out, counts)
}

/// A roof's face: its rings from above, its normal (upwards, unit), a point of it, its
/// lowest and highest point.
struct Face {
    rings: Vec<Vec<Point>>,
    normal: P3,
    at: P3,
    low: f64,
    high: f64,
}

impl Face {
    fn of(s: &Surface, local: &dyn Fn(f64, f64) -> Point) -> Option<Self> {
        let rings: Vec<Vec<P3>> = (s.rings.iter())
            .map(|r| {
                r.iter()
                    .map(|p| {
                        let (x, z) = local(p[0], p[1]);
                        [x, z, p[2]]
                    })
                    .collect()
            })
            .collect();
        let outer = rings.first()?;
        let n = newell(outer);
        let size = n.iter().map(|v| v * v).sum::<f64>().sqrt() * n[2].signum();
        let normal = n.map(|v| v / size);
        // (An upright one isn't seen from above.)
        if size.abs() < 1e-6 || normal[2] < 0.05 {
            return None;
        }
        let heights = outer.iter().map(|p| p[2]);
        Some(Self {
            normal,
            at: outer[0],
            low: heights.clone().fold(f64::MAX, f64::min),
            high: heights.fold(f64::MIN, f64::max),
            rings: (rings.iter())
                .map(|r| r.iter().map(|p| (p[0], p[1])).collect())
                .collect(),
        })
    }

    /// Its plane's height at `p`.
    fn height(&self, p: Point) -> f64 {
        let ([x, z, h], [nx, nz, up]) = (self.at, self.normal);
        h - ((p.0 - x) * nx + (p.1 - z) * nz) / up
    }

    /// The way it falls (radians from x towards z).
    fn way(&self) -> f64 {
        self.normal[1].atan2(self.normal[0])
    }

    fn sloped(&self) -> bool {
        self.normal[2] <= LEVEL
    }
}

/// The roof of a survey building (its footprint, its roof's faces), or of what of it stands
/// in `part`; its eaves' height as the survey's.
fn read(footprint: &[Vec<Point>], faces: &[Face], part: Option<&[Point]>) -> Option<Roof> {
    let points: Vec<Point> = footprint.iter().flatten().copied().collect();
    let (mut lo, mut hi) = bounds(&points);
    if let Some(part) = part {
        let (a, b) = bounds(part);
        lo = (lo.0.max(a.0), lo.1.max(a.1));
        hi = (hi.0.min(b.0), hi.1.min(b.1));
    }
    let keep = |p| within(footprint, p) && part.is_none_or(|r| inside_ring(r, p));
    let (points, _) = samples((lo, hi), keep);
    // Each point's highest face.
    let mut on: Vec<Vec<Point>> = vec![Vec::new(); faces.len()];
    let mut flats: Vec<f64> = Vec::new();
    for &p in &points {
        let top = (0..faces.len())
            .filter(|&f| within(&faces[f].rings, p))
            .map(|f| (faces[f].height(p), f))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((height, f)) = top {
            on[f].push(p);
            if !faces[f].sloped() {
                flats.push(height);
            }
        }
    }
    let seen: usize = on.iter().map(Vec::len).sum();
    if points.len() < 8 || (seen as f64) < 0.7 * points.len() as f64 {
        return None;
    }
    if flats.len() as f64 > FLAT * seen as f64 {
        flats.sort_by(f64::total_cmp);
        return Some(Roof {
            form: FLAT_ROOF,
            way: 0.0,
            eave: flats[flats.len() / 2],
            rise: 0.0,
            knees: [1.0; 2],
        });
    }
    // The way the house stands, and which of its four sides each face falls to.
    let sloped: Vec<usize> = (0..faces.len())
        .filter(|&f| !on[f].is_empty() && faces[f].sloped())
        .collect();
    let (sin, cos) = (sloped.iter()).fold((0.0, 0.0), |s, &f| {
        let (a, n) = (4.0 * faces[f].way(), on[f].len() as f64);
        (s.0 + n * a.sin(), s.1 + n * a.cos())
    });
    let stands = f64::atan2(sin, cos) / 4.0;
    let mut sides: [Vec<usize>; 4] = Default::default();
    for &f in &sloped {
        let quarter = ((faces[f].way() - stands) / FRAC_PI_2).round() as i64;
        sides[quarter.rem_euclid(4) as usize].push(f);
    }
    let count = |side: usize| -> usize { sides[side].iter().map(|&f| on[f].len()).sum() };
    let main = usize::from(count(0) + count(2) < count(1) + count(3));
    let (one, other) = (main, main + 2);
    let biggest = |side: usize| (sides[side].iter().copied()).max_by_key(|&f| (on[f].len(), f));
    let both = (count(one) + count(other)) as f64;
    if (count(one).min(count(other)) as f64) < ONE_WAY * both {
        let face = &faces[biggest(if count(one) > count(other) {
            one
        } else {
            other
        })?];
        return Some(Roof {
            form: SKILLION,
            way: face.way(),
            eave: face.low,
            rise: face.high - face.low,
            knees: [1.0; 2],
        });
    }
    let (a, b) = (biggest(one)?, biggest(other)?);
    let (na, nb) = (on[a].len() as f64, on[b].len() as f64);
    let ridge = faces[a].high.max(faces[b].high);
    let eave = (faces[a].low * na + faces[b].low * nb) / (na + nb);
    let rise = ridge - eave;
    if rise < 0.1 {
        return None;
    }
    // How far off the ridge's line (where the main faces' planes meet) a point is.
    let slope = |f: usize| {
        let n = faces[f].normal;
        (-n[0] / n[2], -n[1] / n[2])
    };
    let (sa, sb) = (slope(a), slope(b));
    let steep = (sa.0 - sb.0).hypot(sa.1 - sb.1).max(1e-9);
    let off = |p: Point| (faces[a].height(p) - faces[b].height(p)) / steep;
    let wide = |f: usize| {
        let (lo, hi) = (on[f].iter().map(|&p| off(p)))
            .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    let width = wide(a) + wide(b);
    let knee = |side: usize| -> f64 {
        let hips = sides[side % 4].iter().filter(|&&f| {
            let n = on[f].len() as f64;
            n >= LEAST_HIP * seen as f64
                && faces[f].high >= ridge - UP * rise
                && (on[f].iter().map(|&p| off(p)).sum::<f64>() / n).abs() <= ACROSS * width
        });
        let knee = (hips.map(|&f| (faces[f].low - eave) / rise)).fold(1.0, f64::min);
        if knee > GABLE { 1.0 } else { knee.max(0.0) }
    };
    let knees = [knee(main + 1), knee(main + 3)];
    // Along the ridge, towards the first end: across the main faces' falls.
    let (fa, fb) = (faces[a].normal, faces[b].normal);
    let fall = (fa[0] * na - fb[0] * nb, fa[1] * na - fb[1] * nb);
    let way = (fall.1.atan2(fall.0) + FRAC_PI_2).rem_euclid(TAU);
    let form = match knees {
        [1.0, 1.0] => GABLED,
        [p, q] if p.max(q) < 0.05 => HIPPED,
        _ => HALF_HIPPED,
    };
    Some(Roof {
        form,
        way,
        eave,
        rise,
        knees,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A house from (0, 0) to (12, 8) with walls 5 m high on the ground at 100 m and these
    /// roof faces (x, z, height over the eaves).
    fn house(roofs: &[&[P3]]) -> Lod2 {
        let up = |r: &[P3], by: f64| Surface {
            rings: vec![r.iter().map(|p| [p[0], p[1], p[2] + by]).collect()],
        };
        let ground: [P3; 4] = [
            [0.0, 0.0, 0.0],
            [12.0, 0.0, 0.0],
            [12.0, 8.0, 0.0],
            [0.0, 8.0, 0.0],
        ];
        Lod2 {
            grounds: vec![up(&ground, 100.0)],
            roofs: roofs.iter().map(|r| up(r, 105.0)).collect(),
            ..Default::default()
        }
    }

    fn told(house: Lod2, outline: &[Point]) -> Option<Roof> {
        let (roofs, _) = roofs(
            &[house],
            &[(7, outline)],
            &HashSet::new(),
            &|e, n| (e, n),
            &|_| 101.0,
        );
        roofs.into_iter().next().map(|(b, roof)| {
            assert_eq!(b, 7);
            roof
        })
    }

    const OUTLINE: [Point; 4] = [(1.0, 0.0), (13.0, 0.0), (13.0, 8.0), (1.0, 8.0)];

    #[test]
    fn a_roofs_form_is_read_off_its_faces() {
        // Hipped at x = 12 alone, the ridge along x, the hip from the eaves up.
        let one_end: [&[P3]; 3] = [
            &[
                [0.0, 0.0, 0.0],
                [12.0, 0.0, 0.0],
                [8.0, 4.0, 4.0],
                [0.0, 4.0, 4.0],
            ],
            &[
                [0.0, 8.0, 0.0],
                [12.0, 8.0, 0.0],
                [8.0, 4.0, 4.0],
                [0.0, 4.0, 4.0],
            ],
            &[[12.0, 0.0, 0.0], [12.0, 8.0, 0.0], [8.0, 4.0, 4.0]],
        ];
        let roof = told(house(&one_end), &OUTLINE).unwrap();
        assert!((roof.eave - 4.0).abs() < 1e-9 && (roof.rise - 4.0).abs() < 1e-9);
        assert!(roof.way.sin().abs() < 1e-6, "{roof:?}");
        let far = usize::from(roof.way.cos() < 0.0);
        assert_eq!((roof.knees[far], roof.knees[1 - far]), (0.0, 1.0));
        assert_eq!(roof.form, HALF_HIPPED);
        // Gabled, the ridge along z, with a wing's slopes on one side: no hips.
        let wing: [&[P3]; 4] = [
            &[
                [0.0, 0.0, 0.0],
                [0.0, 8.0, 0.0],
                [6.0, 8.0, 5.0],
                [6.0, 0.0, 5.0],
            ],
            &[
                [12.0, 0.0, 0.0],
                [12.0, 4.0, 0.0],
                [9.0, 6.0, 2.5],
                [12.0, 8.0, 0.0],
                [6.0, 8.0, 5.0],
                [6.0, 0.0, 5.0],
            ],
            &[[12.0, 4.0, 0.0], [12.0, 6.0, 2.5], [9.0, 6.0, 2.5]],
            &[[12.0, 8.0, 0.0], [12.0, 6.0, 2.5], [9.0, 6.0, 2.5]],
        ];
        let roof = told(house(&wing), &OUTLINE).unwrap();
        assert_eq!((roof.form, roof.knees), (GABLED, [1.0; 2]));
        assert!(roof.way.cos().abs() < 1e-6, "{roof:?}");
        // One slope falling towards low z; a level one.
        let slope = |high: f64| {
            let r = [
                [0.0, 0.0, 0.0],
                [12.0, 0.0, 0.0],
                [12.0, 8.0, high],
                [0.0, 8.0, high],
            ];
            told(house(&[&r]), &OUTLINE).unwrap()
        };
        let roof = slope(2.0);
        assert_eq!(roof.form, SKILLION);
        assert!((roof.way + FRAC_PI_2).abs() < 1e-6, "{roof:?}");
        assert_eq!(slope(0.4).form, FLAT_ROOF);
    }

    #[test]
    fn only_a_house_at_the_outline_tells_its_roof() {
        let flat: [P3; 4] = [
            [0.0, 0.0, 0.0],
            [12.0, 0.0, 0.0],
            [12.0, 8.0, 0.0],
            [0.0, 8.0, 0.0],
        ];
        let at = |x: f64| OUTLINE.map(|p| (p.0 + x, p.1));
        assert!(told(house(&[&flat]), &at(3.0)).is_some());
        // (Half off, but it's no other box's; mostly beside it.)
        assert!(told(house(&[&flat]), &at(6.0)).is_some());
        assert!(told(house(&[&flat]), &at(9.0)).is_none());
        assert!(told(house(&[&flat]), &at(40.0)).is_none());
    }
}
