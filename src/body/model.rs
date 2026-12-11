//! Bodies modelled in Blender (`tools/models/`, see "Car models"): a model is the shell
//! and the body parts as triangles in the design frame, each with a tone. The game has
//! none of its own: a chassis' `Body::model` is a model's fingerprint, the server sends
//! the model when asked (`ToServer::Model`, from `catalogue::models`) and the game keeps
//! it (here and in its cache, `~/.cache/car-sim/models`). Until it has it, the body isn't
//! drawn; the outlines say where everything is for what isn't drawing.
//!
//! The file is text: "carmodel 1", then per piece "piece <name>" ("Shell", a `Panel`'s
//! name with ".L"/".R" for paired ones, "RearWing" for the rear spoiler as a wing,
//! "WideFender" for a fender as a widebody one, "RearFlare" for the welded rear flares), its
//! vertices "v x y z" (millimetres) and triangles "t a b c tone" (vertices of the piece,
//! the tone as in `color`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use super::{
    BAY, Builder, CARPET, DARK, Dress, GLASS, HEADLINER, LAMP, METAL, Side, TAIL_LAMP, TRIM,
};
use crate::items::Panel;

const HEADER: &str = "carmodel 1";

#[cfg(not(test))]
const CACHE: crate::storage::Folder = crate::storage::Folder {
    cache: true,
    name: "models",
    extension: "model",
    web_prefix: "car-sim-model:",
};

/// A model's fingerprint: FNV-1a of its text (the same everywhere).
pub fn fingerprint(text: &str) -> u64 {
    (text.bytes()).fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The models the game has, by fingerprint (none: looked for in the cache and not there).
static MODELS: Mutex<Option<HashMap<u64, Option<Arc<Model>>>>> = Mutex::new(None);
/// Counts the models that came, so the cars drawn before are drawn again.
static CAME: AtomicU32 = AtomicU32::new(0);

/// How many tones there are.
const TONES: usize = 10;

/// The tone in the file (`car.py`'s `TONES`, in order): paint, a painted piece's inside,
/// then the fixed colours.
fn color(tone: u8, paint: [f32; 3]) -> [f32; 3] {
    match tone {
        0 => paint,
        1 => paint.map(|c| c * BAY),
        2 => DARK,
        3 => GLASS,
        4 => LAMP,
        5 => TAIL_LAMP,
        6 => METAL,
        7 => TRIM,
        8 => CARPET,
        _ => HEADLINER,
    }
}

/// What a piece of a model is: the shell, or a body part on a side, in its other make if
/// it has one (the rear spoiler as a wing, `Dress::wing`, or a lip; a fender as a widebody
/// one, `Dress::wide`, or the stock one), or a rear flare welded onto the shell
/// (`Dress::flares`). A model needn't have the widebody pieces: a widebody fender is then
/// drawn as the stock one, and flares aren't drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    Shell,
    Panel(Panel, Side, bool),
    Flare(Side),
}

impl Part {
    fn from_name(name: &str) -> Option<Self> {
        if name == "Shell" {
            return Some(Part::Shell);
        }
        let (base, side) = match name.rsplit_once('.') {
            Some((base, "L")) => (base, Side::Left),
            Some((base, "R")) => (base, Side::Right),
            Some(_) => return None,
            None => (name, Side::Middle),
        };
        if base == "RearFlare" {
            return (side != Side::Middle).then_some(Part::Flare(side));
        }
        let (base, wing) = match base {
            "RearWing" => ("RearSpoiler", true),
            "WideFender" => ("Fender", true),
            base => (base, false),
        };
        let panel = Panel::ALL.into_iter().find(|p| format!("{p:?}") == base)?;
        let paired = matches!(
            panel,
            Panel::Fender | Panel::Door | Panel::RearDoor | Panel::Mirror | Panel::SideSkirt
        );
        (paired == (side != Side::Middle)).then_some(Part::Panel(panel, side, wing))
    }

    /// The colour of this part's paint as `dress` has it, if it's there: a body part
    /// fitted, with what it's mounted on (a mirror on its door, the lip on the front
    /// bumper, the spoiler, as the dress's kind, on the hatch, the diffuser on the rear
    /// bumper) where the model `has` that (a formula car's mirrors, wing and diffuser
    /// are on the shell); `wide` says whether the model has widebody fenders.
    fn paint(self, dress: &Dress, has: impl Fn(Panel) -> bool, wide: bool) -> Option<[f32; 3]> {
        let (panel, side, wing) = match self {
            Part::Shell => return Some(dress.shell),
            Part::Flare(_) => return dress.flares,
            Part::Panel(panel, side, other) => (panel, side, other),
        };
        if panel == Panel::Fender && wing != (wide && dress.wide[usize::from(side == Side::Right)])
        {
            return None;
        }
        let on = match panel {
            Panel::Mirror => Some((Panel::Door, side)),
            Panel::FrontLip => Some((Panel::FrontBumper, Side::Middle)),
            Panel::RearSpoiler => Some((Panel::Hatch, Side::Middle)),
            Panel::Diffuser => Some((Panel::RearBumper, Side::Middle)),
            _ => None,
        };
        if panel == Panel::RearSpoiler && wing != dress.wing {
            return None;
        }
        if on.is_some_and(|(panel, side)| has(panel) && dress.get(panel, side).is_none()) {
            return None;
        }
        dress.get(panel, side)
    }
}

pub(crate) struct Piece {
    pub(crate) part: Part,
    /// Corners and tone.
    pub(crate) triangles: Vec<([Vec3; 3], u8)>,
}

pub(crate) struct Model {
    pub(crate) pieces: Vec<Piece>,
}

impl Model {
    /// Reads a model file.
    fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().enumerate();
        if lines.next().map(|l| l.1) != Some(HEADER) {
            return Err("not a model".into());
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut vertices: Vec<Vec3> = Vec::new();
        for (n, line) in lines {
            let fail = || format!("line {}: {line}", n + 1);
            let mut words = line.split_ascii_whitespace();
            let first = words.next();
            let mut numbers = |count: usize| -> Result<Vec<i32>, String> {
                let numbers: Vec<i32> = (words.by_ref())
                    .map(|w| w.parse().map_err(|_| fail()))
                    .collect::<Result<_, _>>()?;
                (numbers.len() == count).then_some(numbers).ok_or_else(fail)
            };
            match first {
                Some("piece") => {
                    let name = line[5..].trim();
                    let part = Part::from_name(name).ok_or_else(|| format!("no piece {name}"))?;
                    if pieces.iter().any(|p| p.part == part) {
                        return Err(format!("{name} twice"));
                    }
                    pieces.push(Piece {
                        part,
                        triangles: Vec::new(),
                    });
                    vertices.clear();
                }
                Some("v") => {
                    let v = numbers(3)?;
                    vertices.push(Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32) / 1000.0);
                }
                Some("t") => {
                    let t = numbers(4)?;
                    let corner = |k: usize| {
                        (usize::try_from(t[k]).ok())
                            .and_then(|i| vertices.get(i).copied())
                            .ok_or_else(fail)
                    };
                    let tone = u8::try_from(t[3]).ok().filter(|&t| usize::from(t) < TONES);
                    let piece = pieces.last_mut().ok_or_else(fail)?;
                    let corners = [corner(0)?, corner(1)?, corner(2)?];
                    piece.triangles.push((corners, tone.ok_or_else(fail)?));
                }
                None => {}
                Some(_) => return Err(fail()),
            }
        }
        Ok(Self { pieces })
    }

    /// The model with `fingerprint`, if the game has it (or has it in its cache).
    pub(crate) fn get(fingerprint: u64) -> Option<Arc<Model>> {
        if fingerprint == 0 {
            return None;
        }
        let mut models = MODELS.lock().unwrap_or_else(|e| e.into_inner());
        let models = models.get_or_insert_with(HashMap::new);
        (models.entry(fingerprint))
            .or_insert_with(|| {
                let text = Self::cached(fingerprint)?;
                (self::fingerprint(&text) == fingerprint)
                    .then(|| Self::parse(&text).ok().map(Arc::new))
                    .flatten()
            })
            .clone()
    }

    #[cfg(not(test))]
    fn cached(fingerprint: u64) -> Option<String> {
        CACHE.load(&format!("{fingerprint:016x}"))
    }

    /// Tests have the built-in catalogue's models at hand.
    #[cfg(test)]
    fn cached(fingerprint: u64) -> Option<String> {
        crate::catalogue::models::text(fingerprint).map(str::to_string)
    }

    /// Takes the text of the model with `fingerprint` (from the server): kept if it is
    /// that model.
    pub fn keep(fingerprint: u64, text: &str) -> Result<(), String> {
        if self::fingerprint(text) != fingerprint {
            return Err("not the model asked for".into());
        }
        let model = Self::parse(text)?;
        #[cfg(not(test))]
        let _ = CACHE.save(&format!("{fingerprint:016x}"), text);
        let mut models = MODELS.lock().unwrap_or_else(|e| e.into_inner());
        (models.get_or_insert_with(HashMap::new)).insert(fingerprint, Some(Arc::new(model)));
        CAME.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// How many models have come from the server so far.
    pub fn came() -> u32 {
        CAME.load(Ordering::Relaxed)
    }

    /// The pieces `dress` has, with their paint.
    fn dressed<'a>(&'a self, dress: &'a Dress) -> impl Iterator<Item = (&'a Piece, [f32; 3])> {
        let has = |panel: Panel| {
            (self.pieces.iter()).any(|p| matches!(p.part, Part::Panel(q, _, _) if q == panel))
        };
        let wide =
            (self.pieces.iter()).any(|p| matches!(p.part, Part::Panel(Panel::Fender, _, true)));
        (self.pieces.iter()).filter_map(move |piece| {
            (piece.part.paint(dress, has, wide)).map(|paint| (piece, paint))
        })
    }

    pub(crate) fn mesh(&self, dress: &Dress) -> Mesh {
        let mut builder = Builder::default();
        for (piece, paint) in self.dressed(dress) {
            for &([a, b, c], tone) in &piece.triangles {
                builder.triangle(a, b, c, color(tone, paint));
            }
        }
        builder.build()
    }

    /// The lamps' lenses a little proud of the body's (for `Body::lamps`): the head
    /// lamps (lamp-coloured faces in the front half; behind, the number plate's) but
    /// their outer edges, the tail lamps split into the inner parts that are the reverse
    /// lamps, the outer edges and what's between (`split_tail`), the outer edges front
    /// and rear by side (the indicators, `split_heads`), the head lamps' centres and the
    /// reverse lamps', one each side.
    pub(crate) fn lamps(&self) -> Lamps {
        let mut heads = Vec::new();
        let mut tails = Vec::new();
        let mut centres = [(Vec3::ZERO, 0.0); 2];
        for piece in &self.pieces {
            for &(t, tone) in &piece.triangles {
                let centroid = (t[0] + t[1] + t[2]) / 3.0;
                if tone != 5 && (tone != 4 || centroid.z >= 0.0) {
                    continue;
                }
                let normal = (t[1] - t[0]).cross(t[2] - t[0]);
                let out = normal.normalize_or_zero() * 0.006;
                let proud = t.map(|v| v + out);
                if tone == 5 {
                    tails.push(proud);
                    continue;
                }
                heads.push(proud);
                let side = &mut centres[usize::from(centroid.x > 0.0)];
                side.0 += centroid * area(&t);
                side.1 += area(&t);
            }
        }
        let (head, front) = split_heads(&heads);
        let [tail, inner, rear] = split_tail(&tails);
        let reversing = sides(&inner).map(|side| {
            (side.iter()).fold((Vec3::ZERO, 0.0), |(sum, total), t| {
                (sum + (t[0] + t[1] + t[2]) / 3.0 * area(t), total + area(t))
            })
        });
        let [front, rear] = [front, rear].map(|ts: Vec<[Vec3; 3]>| sides(&ts));
        Lamps {
            head: mesh_of(&head),
            tail: mesh_of(&tail),
            reverse: mesh_of(&inner),
            indicators: [&front[0], &front[1], &rear[0], &rear[1]].map(|ts| mesh_of(ts)),
            heads: middles(centres),
            reversing: middles(reversing),
        }
    }
}

/// A model's lamp lenses (`Model::lamps`), in the design frame.
pub struct Lamps {
    /// The head lamps but their outer edges.
    pub head: Mesh,
    /// The tail lamps but their inner parts and outer edges.
    pub tail: Mesh,
    /// The tail lamps' inner parts: the reverse lamps (lit like the rest otherwise).
    pub reverse: Mesh,
    /// The lamps' outer edges, the indicators (lit like the lamp otherwise): front left,
    /// front right, rear left, rear right (empty where there's no lamp).
    pub indicators: [Mesh; 4],
    /// The head lamps' and the reverse lamps' centres, left first.
    pub heads: Vec<Vec3>,
    pub reversing: Vec<Vec3>,
}

/// How much of each side's tail lamp (as seen from behind), across the car from its inner
/// edge, is the reverse lamp (user's decision: the models have none of their own).
pub(crate) const REVERSE_SHARE: f32 = 1.0 / 3.0;

/// How much of each side's head and tail lamp (as seen from the front, from behind),
/// across the car from its outer edge, is the indicator (the models have none of their
/// own).
pub(crate) const INDICATOR_SHARE: f32 = 1.0 / 3.0;

/// Which way a lamp faces: the head lamps forwards (−z), the tail lamps back (+z).
pub(crate) const FRONT: f32 = -1.0;
pub(crate) const REAR: f32 = 1.0;

fn area(t: &[Vec3; 3]) -> f32 {
    (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0
}

fn mesh_of(triangles: &[[Vec3; 3]]) -> Mesh {
    let mut builder = Builder::default();
    for t in triangles {
        builder.triangle(t[0], t[1], t[2], [1.0; 3]);
    }
    builder.build()
}

/// The weighted centres (sum, weight) that have any weight.
fn middles(centres: [(Vec3, f32); 2]) -> Vec<Vec3> {
    (centres.iter())
        .filter(|c| c.1 > 0.0)
        .map(|c| c.0 / c.1)
        .collect()
}

/// Triangles by the side of the car their centre is on: left (x < 0), right.
pub(crate) fn sides(triangles: &[[Vec3; 3]]) -> [Vec<[Vec3; 3]>; 2] {
    let mut sides = [Vec::new(), Vec::new()];
    for t in triangles {
        sides[usize::from(t[0].x + t[1].x + t[2].x > 0.0)].push(*t);
    }
    sides
}

/// Where each side's lamp facing `facing` (`FRONT`, `REAR`) is cut (the distance from the
/// centre line, left and right): so that the inner part is `share` of the lamp as seen
/// from there (by width, a lamp wrapping round the car's side would leave a sliver).
pub(crate) fn cuts(lamps: &[[Vec3; 3]], share: f32, facing: f32) -> [f32; 2] {
    let seen = |t: &[Vec3; 3]| seen(t, facing);
    sides(lamps).map(|side| {
        let xs = side.iter().flatten().map(|v| v.x.abs());
        let (mut lo, mut hi) = xs.fold((f32::INFINITY, 0.0f32), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        });
        if lo > hi {
            return 0.0;
        }
        let total = side.iter().map(seen).sum::<f32>();
        // The inner part's share grows with the cut: halve the bracket.
        for _ in 0..32 {
            let cut = (lo + hi) / 2.0;
            let inner: f32 = (side.iter())
                .map(|t| {
                    let mut part = Vec::new();
                    fan(&clip(t, |v| cut - v.x.abs()).0, &mut part);
                    part.iter().map(seen).sum::<f32>()
                })
                .sum();
            if inner < share * total {
                lo = cut;
            } else {
                hi = cut;
            }
        }
        (lo + hi) / 2.0
    })
}

/// How much of a triangle is seen from `facing` (m², `FRONT` or `REAR`), or a little of
/// its area if it faces sideways only.
pub(crate) fn seen(t: &[Vec3; 3], facing: f32) -> f32 {
    let normal = (t[1] - t[0]).cross(t[2] - t[0]);
    (normal.z * facing).max(0.0) / 2.0 + 1e-3 * normal.length()
}

/// Where each side's tail lamp is cut for the reverse lamp (`REVERSE_SHARE` inside) and
/// for the indicator (`INDICATOR_SHARE` outside).
pub(crate) fn tail_cuts(tails: &[[Vec3; 3]]) -> ([f32; 2], [f32; 2]) {
    (
        cuts(tails, REVERSE_SHARE, REAR),
        cuts(tails, 1.0 - INDICATOR_SHARE, REAR),
    )
}

/// The tail lamps' triangles split into the middle parts, the inner ones (the reverse
/// lamps) and the outer ones (the indicators), at `tail_cuts`.
pub(crate) fn split_tail(tails: &[[Vec3; 3]]) -> [Vec<[Vec3; 3]>; 3] {
    let (reverse, indicator) = tail_cuts(tails);
    let (outer, inner) = split(tails, reverse);
    let (indicator, middle) = split(&outer, indicator);
    [middle, inner, indicator]
}

/// The head lamps' triangles split into the inner parts and the outer ones (the
/// indicators, `INDICATOR_SHARE` of each seen from the front).
pub(crate) fn split_heads(heads: &[[Vec3; 3]]) -> (Vec<[Vec3; 3]>, Vec<[Vec3; 3]>) {
    let (outer, inner) = split(heads, cuts(heads, 1.0 - INDICATOR_SHARE, FRONT));
    (inner, outer)
}

/// Triangles split into the parts outside and inside each side's cut across the car (the
/// distance from the centre line, left and right); triangles over a cut are cut in two.
pub(crate) fn split(triangles: &[[Vec3; 3]], cuts: [f32; 2]) -> (Vec<[Vec3; 3]>, Vec<[Vec3; 3]>) {
    let (mut outer, mut inner) = (Vec::new(), Vec::new());
    for (side, triangles) in sides(triangles).into_iter().enumerate() {
        let sign = if side == 0 { -1.0 } else { 1.0 };
        // How far inside the cut a point is (positive: towards the centre line).
        let inside = |v: Vec3| cuts[side] - sign * v.x;
        for t in triangles {
            let (inn, out) = clip(&t, inside);
            fan(&inn, &mut inner);
            fan(&out, &mut outer);
        }
    }
    (outer, inner)
}

/// A triangle's parts where `d` is ≥ 0 and < 0, as polygons.
fn clip(t: &[Vec3; 3], d: impl Fn(Vec3) -> f32) -> (Vec<Vec3>, Vec<Vec3>) {
    let (mut pos, mut neg) = (Vec::new(), Vec::new());
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        let (da, db) = (d(a), d(b));
        if da >= 0.0 {
            pos.push(a);
        } else {
            neg.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let cut = a + (b - a) * (da / (da - db));
            pos.push(cut);
            neg.push(cut);
        }
    }
    (pos, neg)
}

/// A convex polygon as a fan of triangles, keeping its winding.
fn fan(polygon: &[Vec3], out: &mut Vec<[Vec3; 3]>) {
    for i in 1..polygon.len().saturating_sub(1) {
        out.push([polygon[0], polygon[i], polygon[i + 1]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_models_read_and_have_every_piece() {
        for (name, text) in crate::catalogue::models::all() {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let has = |part: Part| model.pieces.iter().any(|p| p.part == part);
            assert!(has(Part::Shell), "{name}");
            // A formula car's: no doors, fenders, lid, skirts or bumper at the back, the
            // rear spoiler only as a wing.
            let open = (crate::catalogue::builtin().chassis.iter())
                .any(|c| c.body.open_wheels && c.body.model == fingerprint(text));
            for panel in Panel::ALL {
                let sides: &[Side] = match panel {
                    Panel::RearDoor => &[],
                    Panel::Fender
                    | Panel::Door
                    | Panel::Hatch
                    | Panel::RearBumper
                    | Panel::SideSkirt
                        if open =>
                    {
                        &[]
                    }
                    Panel::RearSpoiler if open => &[],
                    Panel::Fender | Panel::Door | Panel::Mirror | Panel::SideSkirt => {
                        &[Side::Left, Side::Right]
                    }
                    _ => &[Side::Middle],
                };
                for &side in sides {
                    assert!(
                        has(Part::Panel(panel, side, false)),
                        "{name}: {panel:?} {side:?}"
                    );
                }
            }
            assert!(
                has(Part::Panel(Panel::RearSpoiler, Side::Middle, true)),
                "{name}: wing"
            );
        }
    }

    #[test]
    fn painted_pieces_have_their_insides() {
        // Every painted piece but the small mounted ones has an inside (the bay's or the
        // cabin's colour, the headliner under the roof) about as large as its paint, so a
        // missing piece shows what's under it, not the far side's back faces.
        let area = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0;
        for (name, text) in crate::catalogue::models::all() {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            for piece in &model.pieces {
                // (A flare is a skin welded onto the shell.)
                if matches!(piece.part, Part::Flare(_)) {
                    continue;
                }
                if let Part::Panel(panel, _, _) = piece.part
                    && matches!(
                        panel,
                        Panel::Mirror
                            | Panel::FrontLip
                            | Panel::SideSkirt
                            | Panel::RearSpoiler
                            | Panel::Diffuser
                    )
                {
                    continue;
                }
                let sum = |tones: &[u8]| -> f32 {
                    (piece.triangles.iter())
                        .filter(|(_, tone)| tones.contains(tone))
                        .map(|(t, _)| area(t))
                        .sum()
                };
                let (paint, inside) = (sum(&[0]), sum(&[1, 7, 9]));
                assert!(paint > 0.0, "{name} {:?}: no paint", piece.part);
                assert!(
                    inside > 0.8 * paint,
                    "{name} {:?}: {inside} m² inside, {paint} m² painted",
                    piece.part
                );
            }
        }
    }

    #[test]
    fn every_built_in_chassis_has_a_model_and_every_model_a_chassis() {
        let catalogue = crate::catalogue::builtin();
        for (name, text) in crate::catalogue::models::all() {
            assert!(
                (catalogue.chassis.iter()).any(|c| c.body.model == fingerprint(text)),
                "{name} isn't used"
            );
        }
        for chassis in &catalogue.chassis {
            let model = chassis.body.model;
            assert!(
                crate::catalogue::models::text(model).is_some(),
                "{}: no model {model:016x}",
                chassis.name
            );
        }
    }

    /// A rig's model (the lorry's, the tractor's) reads, is the shell alone (drawn whole),
    /// lies within the rig's box and has head and reverse lamps on both sides.
    #[test]
    fn the_rigs_models_read_and_fit_their_boxes() {
        let rigs = crate::traffic::rigs();
        assert_eq!(rigs.len(), crate::catalogue::models::rigs().count());
        for (name, text) in crate::catalogue::models::rigs() {
            let (_, rig) = (rigs.iter())
                .find(|r| r.0 == name)
                .unwrap_or_else(|| panic!("no rig {name}"));
            assert_eq!(rig.model, fingerprint(text), "{name}");
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(model.pieces.iter().all(|p| p.part == Part::Shell), "{name}");
            let triangles: usize = model.pieces.iter().map(|p| p.triangles.len()).sum();
            assert!(triangles < 5000, "{name}: {triangles} triangles");
            // The box in the design frame, with a little room for what stands proud (the
            // mirrors).
            let (centre, half) = (rig.hull.center - rig.body_offset, rig.hull.half);
            for (t, _) in model.pieces.iter().flat_map(|p| &p.triangles) {
                for v in t {
                    let d = (*v - centre).abs() - half;
                    assert!(d.max_element() < 0.2, "{name}: {v} outside its box");
                }
            }
            let lamps = model.lamps();
            assert_eq!(lamps.heads.len(), 2, "{name}");
            assert_eq!(lamps.reversing.len(), 2, "{name}");
        }
    }

    #[test]
    fn every_models_tail_lamps_have_a_reverse_part_inside_on_both_sides() {
        for (name, text) in crate::catalogue::models::all() {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let tails: Vec<[Vec3; 3]> = (model.pieces.iter())
                .flat_map(|p| &p.triangles)
                .filter(|(_, tone)| *tone == 5)
                .map(|(t, _)| *t)
                .collect();
            let (cuts, outer_cuts) = tail_cuts(&tails);
            let [middle, inner, outer] = split_tail(&tails);
            let sum = |ts: &[[Vec3; 3]]| ts.iter().map(area).sum::<f32>();
            // Nothing lost or made in the cutting.
            let whole = sum(&tails);
            assert!(
                (sum(&middle) + sum(&outer) + sum(&inner) - whole).abs() < 1e-3 * whole,
                "{name}"
            );
            let [inners, middles, outers] = [&inner, &middle, &outer].map(|ts| sides(ts));
            for side in 0..2 {
                let (inner, middle, outer) = (&inners[side], &middles[side], &outers[side]);
                let seen = |ts: &[[Vec3; 3]]| ts.iter().map(|t| seen(t, REAR)).sum::<f32>();
                let all = seen(inner) + seen(middle) + seen(outer);
                let share = seen(inner) / all;
                assert!(
                    (share - REVERSE_SHARE).abs() < 0.02,
                    "{name} side {side}: the reverse part is {share:.2} of the lamp"
                );
                let share = seen(outer) / all;
                assert!(
                    (share - INDICATOR_SHARE).abs() < 0.02,
                    "{name} side {side}: the indicator is {share:.2} of the lamp"
                );
                let (cut, outer_cut) = (cuts[side], outer_cuts[side]);
                for t in inner {
                    assert!(t.iter().all(|v| v.x.abs() <= cut + 1e-4), "{name}: {t:?}");
                }
                for t in middle {
                    let x = |v: &Vec3| v.x.abs();
                    assert!(t.iter().all(|v| x(v) >= cut - 1e-4), "{name}: {t:?}");
                    assert!(t.iter().all(|v| x(v) <= outer_cut + 1e-4), "{name}: {t:?}");
                }
                for t in outer {
                    let out = |v: &Vec3| v.x.abs() >= outer_cut - 1e-4;
                    assert!(t.iter().all(out), "{name}: {t:?}");
                }
            }
            let lamps = model.lamps();
            assert_eq!(lamps.reversing.len(), 2, "{name}");
            assert!(
                lamps.reversing.iter().all(|c| c.z > 0.0),
                "{name}: at the back"
            );
        }
    }

    /// Every model's head lamps (but the Skerry's: it has none) and tail lamps have an
    /// indicator at the outer edge on both sides, a third of the lamp seen from the
    /// front or behind.
    #[test]
    fn every_models_lamps_have_indicators_at_the_outer_edges() {
        for (name, text) in crate::catalogue::models::all() {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let lamps = model.lamps();
            let triangles = |mesh: &Mesh| mesh.count_vertices() / 3;
            for (i, indicator) in lamps.indicators.iter().enumerate() {
                let (front, side) = (i < 2, i % 2);
                if front && name == "skerry" {
                    assert_eq!(triangles(indicator), 0, "{name}: no head lamps");
                    continue;
                }
                assert!(triangles(indicator) > 0, "{name}: indicator {i}");
                let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
                    indicator.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("no positions");
                };
                let sign = if side == 0 { -1.0 } else { 1.0 };
                let middle = positions.iter().map(|p| p[0] * sign).sum::<f32>();
                assert!(middle > 0.0, "{name}: indicator {i} on its side");
                let z = positions.iter().map(|p| p[2]).sum::<f32>();
                assert_eq!(z < 0.0, front, "{name}: indicator {i} at its end");
            }
            let heads: Vec<[Vec3; 3]> = (model.pieces.iter())
                .flat_map(|p| &p.triangles)
                .filter(|(t, tone)| *tone == 4 && t[0].z + t[1].z + t[2].z < 0.0)
                .map(|(t, _)| *t)
                .collect();
            let (inner, outer) = split_heads(&heads);
            let [inners, outers] = [&inner, &outer].map(|ts| sides(ts));
            for side in 0..2 {
                let seen = |ts: &[[Vec3; 3]]| ts.iter().map(|t| seen(t, FRONT)).sum::<f32>();
                let (inner, outer) = (seen(&inners[side]), seen(&outers[side]));
                if inner + outer == 0.0 {
                    continue;
                }
                let share = outer / (inner + outer);
                assert!(
                    (share - INDICATOR_SHARE).abs() < 0.02,
                    "{name} side {side}: the indicator is {share:.2} of the head lamp"
                );
            }
        }
    }

    #[test]
    fn a_model_is_kept_only_if_it_is_the_one_asked_for() {
        let (_, text) = crate::catalogue::models::all().next().unwrap();
        assert!(Model::keep(fingerprint(text) ^ 1, text).is_err());
        assert!(Model::keep(fingerprint(text), "carmodel 1\nv 1 2").is_err());
        assert!(Model::parse("carmodel 1\npiece Shell\nt 0 1 2 0").is_err());
    }
}
