//! Bodies modelled in Blender (`tools/models/`): a model is the shell and the body parts
//! as triangles in the design frame, each with a tone, baked into `baked/<name>.model`
//! by the model's script and built in. A chassis' `Body::model` names its model; the
//! outlines stay for everything that isn't drawing (collision, mechanicals, livery).
//!
//! The file (little-endian): `CARMODEL`, version (u32), piece count (u32); per piece its
//! name (u8 length, UTF-8: "Shell", a `Panel`'s name with ".L"/".R" for paired ones,
//! "RearWing" for the rear spoiler as a wing), triangle count (u32) and the triangles:
//! three corners (x, y, z as f32) and a tone (u8, `color`).

use std::collections::HashMap;
use std::sync::OnceLock;

use bevy::prelude::*;

use super::{
    BAY, Builder, CARPET, DARK, Dress, GLASS, HEADLINER, LAMP, METAL, Side, TAIL_LAMP, TRIM,
};
use crate::items::Panel;

/// The built-in models: a name (`Body::model`) and the baked file.
const BAKED: &[(&str, &[u8])] = &[("vireo", include_bytes!("baked/vireo.model"))];

const MAGIC: &[u8] = b"CARMODEL";
const VERSION: u32 = 1;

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

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let slice = self.bytes.get(self.at..self.at + n).ok_or("cut short")?;
        self.at += n;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

pub(crate) struct Model {
    pub(crate) pieces: Vec<Piece>,
}

impl Model {
    /// Reads a model file.
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Cursor { bytes, at: 0 };
        if r.take(MAGIC.len())? != MAGIC {
            return Err("not a model".into());
        }
        let version = r.u32()?;
        if version != VERSION {
            return Err(format!("version {version}, not {VERSION}"));
        }
        let mut pieces = Vec::new();
        for _ in 0..r.u32()? {
            let n = usize::from(r.take(1)?[0]);
            let name = std::str::from_utf8(r.take(n)?).map_err(|e| e.to_string())?;
            let part = Part::from_name(name).ok_or_else(|| format!("no piece {name}"))?;
            let count = r.u32()? as usize;
            let mut triangles = Vec::with_capacity(count);
            for _ in 0..count {
                let data = r.take(37)?;
                let f = |k: usize| f32::from_le_bytes(data[4 * k..4 * k + 4].try_into().unwrap());
                let corner = |c: usize| Vec3::new(f(3 * c), f(3 * c + 1), f(3 * c + 2));
                let tone = data[36];
                if usize::from(tone) >= TONES {
                    return Err(format!("{name}: tone {tone}"));
                }
                triangles.push(([corner(0), corner(1), corner(2)], tone));
            }
            pieces.push(Piece { part, triangles });
        }
        if r.at != bytes.len() {
            return Err("trailing bytes".into());
        }
        Ok(Self { pieces })
    }

    /// The built-in model called `name`.
    pub(crate) fn baked(name: &str) -> Option<&'static Model> {
        static MODELS: OnceLock<HashMap<&'static str, Model>> = OnceLock::new();
        let models = MODELS.get_or_init(|| {
            (BAKED.iter())
                .filter_map(|&(name, bytes)| match Model::parse(bytes) {
                    Ok(model) => Some((name, model)),
                    Err(e) => {
                        error!("model {name}: {e}");
                        None
                    }
                })
                .collect()
        });
        models.get(name)
    }

    /// The names of the built-in models.
    #[cfg(test)]
    pub(crate) fn names() -> impl Iterator<Item = &'static str> {
        BAKED.iter().map(|b| b.0)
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

    /// The lamps' lenses a little proud of the body's (see `Body::lamps`): the head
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
    fn the_baked_models_read_and_have_every_piece() {
        for name in Model::names() {
            let model = Model::baked(name).unwrap_or_else(|| panic!("{name} doesn't read"));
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
    fn every_baked_model_is_some_chassis_body() {
        let catalogue = crate::catalogue::builtin();
        for name in Model::names() {
            assert!(
                catalogue.chassis.iter().any(|c| c.body.model == name),
                "{name} isn't used"
            );
        }
        for chassis in &catalogue.chassis {
            let model = &chassis.body.model;
            assert!(
                model.is_empty() || Model::baked(model).is_some(),
                "{}: no model {model}",
                chassis.name
            );
        }
    }
}
