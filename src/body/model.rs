//! Bodies modelled in Blender (`tools/models/`, see "Car models"): a model is the shell
//! and the body parts as triangles in the design frame, each with a tone. The game has
//! none of its own: a chassis' `Body::model` is a model's fingerprint, the server sends
//! the model when asked (`ToServer::Model`, from `catalogue::models`) and the game keeps
//! it (here and in its cache, `~/.cache/car-sim/models`). Until it has it, the body isn't
//! drawn; the outlines say where everything is for what isn't drawing.
//!
//! The file is text: "carmodel 1", then per piece "piece <name>" ("Shell", a `Panel`'s
//! name with ".L"/".R" for paired ones, "RearWing" for the rear spoiler as a wing), its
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

/// What a piece of a model is: the shell, or a body part on a side; the rear spoiler as
/// a wing (`Dress::wing`) or a lip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    Shell,
    Panel(Panel, Side, bool),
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
        let (base, wing) = match base {
            "RearWing" => ("RearSpoiler", true),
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
    /// bumper).
    fn paint(self, dress: &Dress) -> Option<[f32; 3]> {
        let Part::Panel(panel, side, wing) = self else {
            return Some(dress.shell);
        };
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
        if on.is_some_and(|(panel, side)| dress.get(panel, side).is_none()) {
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
        (self.pieces.iter()).filter_map(|piece| piece.part.paint(dress).map(|paint| (piece, paint)))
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
    /// lamps (lamp-coloured faces in the front half; behind, the number plate's), the
    /// tail lamps and the head lamps' centres, one each side.
    pub(crate) fn lamps(&self) -> (Mesh, Mesh, Vec<Vec3>) {
        let (mut heads, mut tails) = (Builder::default(), Builder::default());
        let mut centres = [(Vec3::ZERO, 0.0); 2];
        for piece in &self.pieces {
            for &(t, tone) in &piece.triangles {
                let centroid = (t[0] + t[1] + t[2]) / 3.0;
                let builder = match tone {
                    5 => &mut tails,
                    4 if centroid.z < 0.0 => &mut heads,
                    _ => continue,
                };
                let normal = (t[1] - t[0]).cross(t[2] - t[0]);
                let area = normal.length() / 2.0;
                let out = normal.normalize_or_zero() * 0.006;
                builder.triangle(t[0] + out, t[1] + out, t[2] + out, [1.0; 3]);
                if tone == 4 {
                    let side = &mut centres[usize::from(centroid.x > 0.0)];
                    side.0 += centroid * area;
                    side.1 += area;
                }
            }
        }
        let centres = (centres.iter())
            .filter(|c| c.1 > 0.0)
            .map(|c| c.0 / c.1)
            .collect();
        (heads.build(), tails.build(), centres)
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
            for panel in Panel::ALL {
                let sides: &[Side] = match panel {
                    Panel::RearDoor => &[],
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

    #[test]
    fn a_model_is_kept_only_if_it_is_the_one_asked_for() {
        let (_, text) = crate::catalogue::models::all().next().unwrap();
        assert!(Model::keep(fingerprint(text) ^ 1, text).is_err());
        assert!(Model::keep(fingerprint(text), "carmodel 1\nv 1 2").is_err());
        assert!(Model::parse("carmodel 1\npiece Shell\nt 0 1 2 0").is_err());
    }
}
