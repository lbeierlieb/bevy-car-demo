//! Bodies modelled in Blender (`tools/models/`, see "Car models"): a model is the shell
//! and the body parts as triangles in the design frame, each with a tone. The game has
//! none of its own: a chassis' `Body::model` is a model's fingerprint, the server sends
//! the model when asked (`ToServer::Model`, from `catalogue::models`) and the game keeps
//! it (here and in its cache, `~/.cache/car-sim/models`). Until it has it, the body isn't
//! drawn; the outlines say where everything is for what isn't drawing.
//!
//! The file is text: "carmodel 1", optionally "smooth <degrees>" (the model's smoothing
//! angle, `shade`; without it, or 0, flat shaded) and "convex <left> <right>" (how much
//! wider the door mirrors show, %: `Model::convex`), then per piece "piece <name>"
//! ("Shell", a `Panel`'s name with ".L"/".R" for paired ones, "RearWing" for the rear
//! spoiler as a wing, "WideFender" for a fender as a widebody one, "RearFlare" for the
//! welded rear flares, "SportFrontBumper" and "SportRearBumper" for a hot version's bumpers), its vertices "v x y z" (millimetres) and triangles "t a b c tone"
//! (vertices of the piece, the tone as in `color`).

use crate::maths;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use super::{
    BAY, Builder, CARPET, DARK, Dress, GLASS, HEADLINER, LAMP, METAL, Side, TAIL_LAMP, TRIM,
    face_normal,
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
const TONES: usize = 20;

/// The lamps' tones (`car.py`'s `TONES`): the older models' head lamps (in the front
/// half) and tail lamps, cut by the game (`Model::cut_lamps`), then one per job, each
/// face a lens where it is (`Model::marked_lamps`, `Lens::of`).
const LAMP_TONE: u8 = 4;
const TAIL_LAMP_TONE: u8 = 5;
const HEAD_LAMP: u8 = 10;
const TAIL_LIGHT: u8 = 11;
const BRAKE_LAMP: u8 = 12;
const TAIL_BRAKE: u8 = 13;
const TAIL_TURN: u8 = 14;
const INDICATOR: u8 = 15;
const REVERSE_LAMP: u8 = 16;
const FOG_LAMP: u8 = 17;
const REAR_FOG: u8 = 18;
/// A mirror's reflecting glass (`Model::mirrors`).
const MIRROR_TONE: u8 = 19;
/// The mirrors' glass where no view is drawn on it: a dull silver.
const MIRROR_GLASS: [f32; 3] = [0.3, 0.32, 0.35];

/// How far from the middle a mirror on the shell is still the interior one (m).
const INTERIOR_HALF: f32 = 0.3;

/// The amber of the indicators' lenses and the white of the reverse lamps' (the body's
/// faces under the lenses).
const AMBER: [f32; 3] = [1.0, 0.45, 0.03];
const REVERSE_WHITE: [f32; 3] = [0.92, 0.92, 0.9];

/// The tone in the file (`car.py`'s `TONES`, in order): paint, a painted piece's inside,
/// then the fixed colours.
fn color(tone: u8, paint: [f32; 3]) -> [f32; 3] {
    match tone {
        0 => paint,
        1 => paint.map(|c| c * BAY),
        2 => DARK,
        3 => GLASS,
        LAMP_TONE | HEAD_LAMP | FOG_LAMP => LAMP,
        TAIL_LAMP_TONE | TAIL_LIGHT | BRAKE_LAMP | TAIL_BRAKE | TAIL_TURN | REAR_FOG => TAIL_LAMP,
        6 => METAL,
        7 => TRIM,
        8 => CARPET,
        INDICATOR => AMBER,
        REVERSE_LAMP => REVERSE_WHITE,
        MIRROR_TONE => MIRROR_GLASS,
        _ => HEADLINER,
    }
}

/// The glass's tone.
const GLASS_TONE: u8 = 3;
/// The glass's alpha in the mesh's colours, every other tone's 1: it tells the cars'
/// material which faces are glass (`shaders/wet.wesl` takes those under 0.75 for glass and
/// puts the material's own alpha back, so a ghost's glass is as see-through as the rest).
const GLASS_ALPHA: f32 = 0.5;

/// A tone's colour in the mesh (linear, the glass marked by its alpha).
fn mesh_color(tone: u8, paint: [f32; 3]) -> [f32; 4] {
    let mut linear = super::linear(color(tone, paint));
    if tone == GLASS_TONE {
        linear[3] = GLASS_ALPHA;
    }
    linear
}

/// What a piece of a model is: the shell, or a body part on a side, in its other make if
/// it has one (the rear spoiler as a wing, `Dress::wing`, or a lip; a fender as a widebody
/// one, `Dress::wide`, or the stock one; a bumper as the hot version's, `Dress::sport`, or the
/// plain one), or a rear flare welded onto the shell (`Dress::flares`). A model needn't have the
/// widebody pieces nor the hot version's: such a part is then drawn as the stock one, and flares
/// aren't drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    Shell,
    Panel(Panel, Side, bool),
    Flare(Side),
    /// A piece of the quick travel rocket (`travel::show`), by its name's place in
    /// `ROCKET_PIECES`: drawn in the shell's paint.
    Rocket(u8),
}

/// The quick travel rocket's pieces besides the shell (`tools/models/rocket.py`).
pub(crate) const ROCKET_PIECES: [&str; 5] = ["Petal.L", "Petal.R", "Petal.TL", "Petal.TR", "Chute"];

impl Part {
    fn from_name(name: &str) -> Option<Self> {
        if name == "Shell" {
            return Some(Part::Shell);
        }
        if let Some(i) = ROCKET_PIECES.iter().position(|&piece| piece == name) {
            return Some(Part::Rocket(i as u8));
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
            "SportFrontBumper" => ("FrontBumper", true),
            "SportRearBumper" => ("RearBumper", true),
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
    /// are on the shell); `other` says whether the model has another make of a panel.
    fn paint(
        self,
        dress: &Dress,
        has: impl Fn(Panel) -> bool,
        other: impl Fn(Panel) -> bool,
    ) -> Option<[f32; 3]> {
        let (panel, side, wing) = match self {
            Part::Shell | Part::Rocket(_) => return Some(dress.shell),
            Part::Flare(_) => return dress.flares,
            Part::Panel(panel, side, other) => (panel, side, other),
        };
        let make = match panel {
            Panel::Fender => Some(dress.wide[usize::from(side == Side::Right)]),
            Panel::FrontBumper => Some(dress.sport[0]),
            Panel::RearBumper => Some(dress.sport[1]),
            _ => None,
        };
        if make.is_some_and(|make| wing != (make && other(panel))) {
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
    /// The normal at each triangle's corners (`shade`).
    normals: Vec<[Vec3; 3]>,
}

pub(crate) struct Model {
    pub(crate) pieces: Vec<Piece>,
    /// How much wider the door mirrors (left, right) show than flat glass of their
    /// outline would (a share: 0.3 is 30 % wider), as convex mirrors do.
    pub(crate) convex: [f32; 2],
}

/// Where a car's floor is open to what's in it: the models have a flat one under everything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holes {
    /// How high the floor goes (m): what's over that and faces down is something else.
    pub below: f32,
    /// From one corner to the other, x and z, in the body's design frame (m).
    pub open: Vec<[Vec2; 2]>,
}

impl Holes {
    /// Whether a face is the floor's, and near a hole.
    fn meets(&self, corners: &[Vec3; 3], normal: Vec3) -> bool {
        let [a, b, c] = corners.map(|p| p.xz());
        let (low, high) = (a.min(b).min(c), a.max(b).max(c));
        normal.y < -0.7
            && corners.iter().all(|corner| corner.y < self.below)
            && (self.open.iter()).any(|[from, to]| low.cmplt(*to).all() && high.cmpgt(*from).all())
    }

    /// What the holes leave of a face.
    fn cut(&self, corners: &[Vec3; 3]) -> Vec<[Vec3; 3]> {
        let mut left = vec![corners.to_vec()];
        for [from, to] in &self.open {
            left = (left.into_iter())
                .flat_map(|face| {
                    // Off each side of the hole what's past it, the rest to the next side.
                    let mut out = Vec::new();
                    let mut rest = face;
                    for (axis, at, way) in [
                        (0, from.x, -1.0),
                        (0, to.x, 1.0),
                        (2, from.y, -1.0),
                        (2, to.y, 1.0),
                    ] {
                        out.push(half(&rest, axis, at, way));
                        rest = half(&rest, axis, at, -way);
                    }
                    out
                })
                .filter(|face| face.len() > 2)
                .collect();
        }
        (left.iter())
            .flat_map(|face| (2..face.len()).map(|n| [face[0], face[n - 1], face[n]]))
            .collect()
    }
}

/// The part of a flat face where `axis` is past `at`, the `way` it says.
fn half(face: &[Vec3], axis: usize, at: f32, way: f32) -> Vec<Vec3> {
    let past = |p: Vec3| (p[axis] - at) * way;
    let mut out = Vec::new();
    for (n, &p) in face.iter().enumerate() {
        let next = face[(n + 1) % face.len()];
        let (here, there) = (past(p), past(next));
        if here >= 0.0 {
            out.push(p);
        }
        if (here > 0.0) != (there > 0.0) && here != there {
            out.push(p.lerp(next, here / (here - there)));
        }
    }
    out
}

/// Which of a car's mirrors a glass is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MirrorKind {
    Left,
    Right,
    /// The rear-view mirror inside.
    Interior,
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
        let mut smooth = 0;
        let mut convex = [0.0; 2];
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
                Some("smooth") if n == 1 => {
                    smooth = numbers(1)?[0];
                    if !(0..=180).contains(&smooth) {
                        return Err(fail());
                    }
                }
                Some("convex") if pieces.is_empty() => {
                    let shares = numbers(2)?;
                    if shares.iter().any(|share| !(0..=300).contains(share)) {
                        return Err(fail());
                    }
                    convex = [0, 1].map(|side| shares[side] as f32 / 100.0);
                }
                Some("piece") => {
                    let name = line[5..].trim();
                    let part = Part::from_name(name).ok_or_else(|| format!("no piece {name}"))?;
                    if pieces.iter().any(|p| p.part == part) {
                        return Err(format!("{name} twice"));
                    }
                    pieces.push(Piece {
                        part,
                        triangles: Vec::new(),
                        normals: Vec::new(),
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
        for piece in &mut pieces {
            piece.normals = shade(&piece.triangles, (smooth as f32).to_radians());
        }
        Ok(Self { pieces, convex })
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
        if let Err(e) = CACHE.save(&format!("{fingerprint:016x}"), text) {
            warn!("Couldn't cache body model {fingerprint:016x}: {e}");
        }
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
        let other = |panel: Panel| {
            (self.pieces.iter()).any(|p| matches!(p.part, Part::Panel(q, _, true) if q == panel))
        };
        (self.pieces.iter()).filter_map(move |piece| {
            (piece.part.paint(dress, has, other)).map(|paint| (piece, paint))
        })
    }

    /// The piece called `name` alone in `paint` (the rocket's), if the model has it.
    pub(crate) fn piece_mesh(&self, name: &str, paint: [f32; 3]) -> Option<Mesh> {
        let part = Part::from_name(name)?;
        let piece = self.pieces.iter().find(|p| p.part == part)?;
        let mut builder = Builder::with_capacity(piece.triangles.len());
        let tones: [[f32; 4]; TONES] = std::array::from_fn(|tone| mesh_color(tone as u8, paint));
        for (&(corners, tone), &normals) in piece.triangles.iter().zip(&piece.normals) {
            builder.shaded_linear(corners, normals, tones[usize::from(tone)]);
        }
        Some(builder.build())
    }

    /// Only the pieces of `panel` (the rear flares without one), as `dress` has them, where
    /// they sit on the car (for the catalogue viewer), if the model has any.
    #[cfg(editors)]
    pub(crate) fn panel_mesh(&self, dress: &Dress, panel: Option<Panel>) -> Option<Mesh> {
        let mut builder = Builder::default();
        for (piece, paint) in self.dressed(dress) {
            let wanted = match piece.part {
                Part::Panel(of, _, _) => panel == Some(of),
                Part::Flare(_) => panel.is_none(),
                _ => false,
            };
            if !wanted {
                continue;
            }
            for (&(corners, tone), &normals) in piece.triangles.iter().zip(&piece.normals) {
                builder.shaded_linear(corners, normals, mesh_color(tone, paint));
            }
        }
        (dress.addons.iter())
            .filter(|addon| panel == Some(addon.panel))
            .for_each(|addon| addon.fill(&mut builder));
        (builder.triangles() > 0).then(|| builder.build())
    }

    /// The box round the panels and flares `dress` has (its lowest and highest corner), if the model
    /// has any of them.
    pub(crate) fn panel_bounds(&self, dress: &Dress) -> Option<[Vec3; 2]> {
        let mut addons = Builder::default();
        dress
            .addons
            .iter()
            .for_each(|addon| addon.fill(&mut addons));
        let corners = || {
            (self.dressed(dress))
                .filter(|(piece, _)| matches!(piece.part, Part::Panel(..) | Part::Flare(_)))
                .flat_map(|(piece, _)| piece.triangles.iter().flat_map(|(corners, _)| *corners))
                .chain(addons.corners().flatten())
        };
        Some([corners().reduce(Vec3::min)?, corners().reduce(Vec3::max)?])
    }

    pub(crate) fn mesh(&self, dress: &Dress) -> Mesh {
        let mut builder = Builder::with_capacity(self.triangles(dress));
        self.fill(dress, &Holes::default(), &mut builder);
        builder.build()
    }

    /// How many triangles its pieces in `dress` have (at most what `fill` adds: it drops
    /// degenerate ones).
    pub(crate) fn triangles(&self, dress: &Dress) -> usize {
        (self.dressed(dress)).map(|(p, _)| p.triangles.len()).sum()
    }

    /// Its pieces in `dress` into `builder`, the shell's floor open where `holes` say.
    pub(crate) fn fill(&self, dress: &Dress, holes: &Holes, builder: &mut Builder) {
        for (piece, paint) in self.dressed(dress) {
            // Each tone's colour in this paint, made linear once.
            let tones: [[f32; 4]; TONES] =
                std::array::from_fn(|tone| mesh_color(tone as u8, paint));
            let floor = piece.part == Part::Shell && !holes.open.is_empty();
            for (&(corners, tone), &normals) in piece.triangles.iter().zip(&piece.normals) {
                // (By the face's own way: the corners' are smoothed into the sills'.)
                let down = super::face_normal(corners[0], corners[1], corners[2]);
                if let Some(normal) = down.filter(|_| floor)
                    && holes.meets(&corners, normal)
                {
                    for left in holes.cut(&corners) {
                        builder.shaded_linear(left, [normal; 3], tones[usize::from(tone)]);
                    }
                    continue;
                }
                builder.shaded_linear(corners, normals, tones[usize::from(tone)]);
            }
        }
        dress.addons.iter().for_each(|addon| addon.fill(builder));
    }

    /// The lamps' lenses a little proud of the body's (for `Body::lamps`), with the head
    /// lamps' centres and the reverse lamps', one each side. A model that marks its
    /// lamps by job (any of the lamp tones from `HEAD_LAMP` on) has a lens where each of
    /// those faces is (`marked_lamps`); one marking them only as `Lamp` and `TailLamp`
    /// has them cut by the game (`cut_lamps`).
    pub(crate) fn lamps(&self) -> Lamps {
        self.lamps_without(0)
    }

    /// The lamps but those on the pieces `off` (`lamps_off`).
    pub(crate) fn lamps_without(&self, off: u64) -> Lamps {
        if self.marks_lamps() {
            self.marked_lamps(off)
        } else {
            self.cut_lamps()
        }
    }

    /// The pieces with lamps marked by job that `dress` hasn't got (a bit each, by their place): their
    /// lenses go with them. None on a whole car, and none of an older model's, whose lamps are cut
    /// from all of it.
    pub(crate) fn lamps_off(&self, dress: &Dress) -> u64 {
        let panel = |piece: &Piece| match piece.part {
            Part::Panel(panel, side, _) => Some((panel, side)),
            _ => None,
        };
        let on: Vec<_> = (self.dressed(dress))
            .map(|(piece, _)| panel(piece))
            .collect();
        let off = |piece: &Piece| {
            let lit = |&(_, tone): &(_, u8)| (HEAD_LAMP..=REAR_FOG).contains(&tone);
            panel(piece).is_some() && !on.contains(&panel(piece)) && piece.triangles.iter().any(lit)
        };
        (self.pieces.iter().enumerate())
            .filter(|(_, piece)| off(piece))
            .fold(0, |bits, (n, _)| bits | 1 << n)
    }

    /// Whether the model marks its lamps by job (any face in a tone from `HEAD_LAMP` to
    /// `REAR_FOG`).
    pub(crate) fn marks_lamps(&self) -> bool {
        (self.pieces.iter())
            .flat_map(|p| &p.triangles)
            .any(|&(_, tone)| (HEAD_LAMP..=REAR_FOG).contains(&tone))
    }

    /// Whether the shell has an interior mirror (glass in the `Mirror` tone near its
    /// middle), drawn in place of the cockpit's stand-in.
    pub(crate) fn has_interior_mirror(&self) -> bool {
        (self.pieces.iter().filter(|p| p.part == Part::Shell))
            .flat_map(|p| &p.triangles)
            .any(|(t, tone)| {
                *tone == MIRROR_TONE && ((t[0].x + t[1].x + t[2].x) / 3.0).abs() < INTERIOR_HALF
            })
    }

    /// The glass of each mirror `dress` has (the `Mirror` tone's triangles, in the design
    /// frame): a door mirror's where it's fitted (with its door), the shell's always; one
    /// on the shell is the interior mirror near the middle, else a door mirror by its side.
    /// Each kind once at most, in the order left, right, interior.
    pub(crate) fn mirrors(&self, dress: &Dress) -> Vec<(MirrorKind, Vec<[Vec3; 3]>)> {
        let mut glass: Vec<(MirrorKind, Vec<[Vec3; 3]>)> = Vec::new();
        for (piece, _) in self.dressed(dress) {
            for &(t, tone) in &piece.triangles {
                if tone != MIRROR_TONE {
                    continue;
                }
                let x = (t[0].x + t[1].x + t[2].x) / 3.0;
                let kind = match piece.part {
                    Part::Panel(_, Side::Left, _) => MirrorKind::Left,
                    Part::Panel(_, Side::Right, _) => MirrorKind::Right,
                    _ if x.abs() < INTERIOR_HALF => MirrorKind::Interior,
                    _ if x < 0.0 => MirrorKind::Left,
                    _ => MirrorKind::Right,
                };
                match glass.iter_mut().find(|(k, _)| *k == kind) {
                    Some((_, triangles)) => triangles.push(t),
                    None => glass.push((kind, vec![t])),
                }
            }
        }
        glass.sort_by_key(|(kind, _)| *kind as u8);
        glass
    }

    /// The lenses of a model marking its lamps by job: each lamp tone's faces a lens
    /// (`Lens::of`), the indicators and the tail-and-turn lamps by side; the beams from
    /// each side's head lamps' centre, the reverse lights from each side's reverse
    /// lamps'. Without the pieces `off`. `Lamp` and `TailLamp` faces are no lenses here (just their colours).
    /// Shaded as the faces under them are, or a bowed lens glints in wedges and parts
    /// along its triangles.
    fn marked_lamps(&self, off: u64) -> Lamps {
        let mut lenses: Vec<(Lens, Builder)> = Vec::new();
        let mut heads = [(Vec3::ZERO, 0.0); 2];
        let mut reversing = [(Vec3::ZERO, 0.0); 2];
        let on = (self.pieces.iter().enumerate()).filter(|(n, _)| off & 1 << n == 0);
        for (_, piece) in on {
            for (&(t, tone), &normals) in piece.triangles.iter().zip(&piece.normals) {
                let centroid = (t[0] + t[1] + t[2]) / 3.0;
                let right = centroid.x > 0.0;
                let Some(lens) = Lens::of(tone, right) else {
                    continue;
                };
                let centres = match lens {
                    Lens::Head => Some(&mut heads),
                    Lens::Reverse => Some(&mut reversing),
                    _ => None,
                };
                if let Some(centres) = centres {
                    let side = &mut centres[usize::from(right)];
                    side.0 += centroid * area(&t);
                    side.1 += area(&t);
                }
                let proud = std::array::from_fn(|k| t[k] + normals[k] * 0.006);
                let n = (lenses.iter().position(|l| l.0 == lens)).unwrap_or_else(|| {
                    lenses.push((lens, Builder::default()));
                    lenses.len() - 1
                });
                (lenses[n].1).shaded_linear(proud, normals, [1.0; 4]);
            }
        }
        lenses.sort_by_key(|l| l.0 as u8);
        Lamps {
            lenses: (lenses.into_iter())
                .map(|(lens, builder)| (lens, builder.build()))
                .collect(),
            heads: middles(heads),
            reversing: middles(reversing),
        }
    }

    /// The lenses of an older model, marking its lamps only as `Lamp` and `TailLamp`: the
    /// head lamps (lamp-coloured faces in the front half; behind, the number plate's) but
    /// their outer edges, the tail lamps split into the inner parts that are the reverse
    /// lamps, the outer edges and what's between (`split_tail`), the outer edges front
    /// and rear by side (the indicators, `split_heads`), the head lamps' centres and the
    /// reverse lamps', one each side. To be dropped once every model is remade.
    fn cut_lamps(&self) -> Lamps {
        let mut heads = Vec::new();
        let mut tails = Vec::new();
        let mut centres = [(Vec3::ZERO, 0.0); 2];
        for piece in &self.pieces {
            for &(t, tone) in &piece.triangles {
                let centroid = (t[0] + t[1] + t[2]) / 3.0;
                if tone != TAIL_LAMP_TONE && (tone != LAMP_TONE || centroid.z >= 0.0) {
                    continue;
                }
                let normal = (t[1] - t[0]).cross(t[2] - t[0]);
                let out = normal.normalize_or_zero() * 0.006;
                let proud = t.map(|v| v + out);
                if tone == TAIL_LAMP_TONE {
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
        let lenses = [
            (Lens::Head, &head),
            (Lens::TailBrake, &tail),
            (Lens::CutReverse, &inner),
            (Lens::CutFrontLeft, &front[0]),
            (Lens::CutFrontRight, &front[1]),
            (Lens::CutRearLeft, &rear[0]),
            (Lens::CutRearRight, &rear[1]),
        ];
        Lamps {
            lenses: lenses.map(|(lens, ts)| (lens, mesh_of(ts))).into(),
            heads: middles(centres),
            reversing: middles(reversing),
        }
    }
}

/// The normal at each corner of a piece's triangles (corners and tone), smooth shaded as
/// `car.py`'s smooth renders are (`car.shade_smooth`), so the game looks like them: corners
/// at the same place (the file's millimetres) share the normal of their fan, the triangles
/// round the corner reached across smooth edges, weighted by their angle at it. An edge is
/// smooth where exactly two triangles meet over it, wound alike, of one tone, at less than
/// `angle` (radians); anywhere else sharp. A corner whose fan is its triangle alone (all
/// of them at `angle` 0: a flat model) has the triangle's face normal, exactly as a flat
/// `Builder::triangle` (degenerate triangles, which it drops, get none).
fn shade(triangles: &[([Vec3; 3], u8)], angle: f32) -> Vec<[Vec3; 3]> {
    let faces: Vec<Option<Vec3>> = (triangles.iter())
        .map(|&([a, b, c], _)| face_normal(a, b, c))
        .collect();
    // The corners' places, numbered; each edge (lower number first) with the triangle
    // and which corner it starts at, sorted so the triangles on an edge come together.
    let mut places: bevy::platform::collections::HashMap<[i32; 3], u32> =
        bevy::platform::collections::HashMap::with_capacity(triangles.len());
    let mut edges: Vec<(u64, u32)> = Vec::with_capacity(3 * triangles.len());
    for (t, (corners, _)) in triangles.iter().enumerate() {
        if faces[t].is_none() {
            continue;
        }
        let ids = corners.map(|v| {
            let next = places.len() as u32;
            *places
                .entry((v * 1000.0).round().as_ivec3().to_array())
                .or_insert(next)
        });
        for k in 0..3 {
            let (a, b) = (ids[k], ids[(k + 1) % 3]);
            let edge = u64::from(a.min(b)) << 32 | u64::from(a.max(b));
            edges.push((edge, (3 * t + k) as u32));
        }
    }
    edges.sort_unstable_by_key(|e| e.0);
    // Corners (3 t + k) joined into fans across smooth edges.
    let mut fans: Vec<u32> = (0..3 * triangles.len() as u32).collect();
    fn root(fans: &mut [u32], mut i: u32) -> u32 {
        while fans[i as usize] != i {
            fans[i as usize] = fans[fans[i as usize] as usize];
            i = fans[i as usize];
        }
        i
    }
    let cos = maths::cos(angle);
    for group in edges.chunk_by(|e, f| e.0 == f.0) {
        let [(_, first), (_, second)] = *group else {
            continue;
        };
        let (s, i) = (first as usize / 3, first as usize % 3);
        let (t, j) = (second as usize / 3, second as usize % 3);
        let [Some(m), Some(n)] = [faces[s], faces[t]] else {
            continue;
        };
        let place = |t: usize, k: usize| (triangles[t].0[k] * 1000.0).round();
        // Wound alike: the edge runs the other way round in the second triangle.
        let alike = place(s, i) == place(t, (j + 1) % 3);
        if !alike || triangles[s].1 != triangles[t].1 || angle <= 0.0 || m.dot(n) <= cos {
            continue;
        }
        for (k, l) in [(i, (j + 1) % 3), ((i + 1) % 3, j)] {
            let (a, b) = (
                root(&mut fans, (3 * s + k) as u32),
                root(&mut fans, (3 * t + l) as u32),
            );
            fans[a as usize] = b;
        }
    }
    // Each fan's normal: its triangles' normals weighted by their angle at the corner
    // (a fan of one triangle keeps its face normal).
    for i in 0..fans.len() {
        fans[i] = root(&mut fans, i as u32);
    }
    let mut counts = vec![0u32; fans.len()];
    for &fan in &fans {
        counts[fan as usize] += 1;
    }
    let mut sums = vec![Vec3::ZERO; fans.len()];
    for (corner, &fan) in fans.iter().enumerate() {
        let (t, k) = (corner / 3, corner % 3);
        if let Some(n) = faces[t].filter(|_| counts[fan as usize] > 1) {
            let c = triangles[t].0;
            let weight = (c[(k + 1) % 3] - c[k]).angle_between(c[(k + 2) % 3] - c[k]);
            sums[fan as usize] += n * weight;
        }
    }
    (0..triangles.len())
        .map(|t| {
            let Some(n) = faces[t] else {
                return [Vec3::ZERO; 3];
            };
            [0, 1, 2].map(|k| {
                let fan = fans[3 * t + k] as usize;
                if counts[fan] > 1 {
                    sums[fan].normalize_or(n)
                } else {
                    n
                }
            })
        })
        .collect()
}

/// A model's lamp lenses (`Model::lamps`), in the design frame.
pub struct Lamps {
    /// Each lens's triangles (as `night::lenses_mesh` merges them, in this order; an
    /// older model's cut lenses all seven, some maybe empty).
    pub lenses: Vec<(Lens, Mesh)>,
    /// The head lamps' and the reverse lamps' centres, left first.
    pub heads: Vec<Vec3>,
    pub reversing: Vec<Vec3>,
}

/// What a lens is: its code in the lenses' mesh (`night::lenses_mesh`, the vertex
/// colour's red), as `shaders/lamps.wesl` reads it to light it by the car's lamps' tag
/// (`night::lamp_tag`). The first seven are the older models' cut lamps (`Model::
/// cut_lamps`), the rest the lenses of a model marking each lamp's job (`Lens::of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Lens {
    /// The head lamps (an older model's but their outer edges).
    Head = 0,
    /// Tail and brake in one red lens (an older model's tail lamps' middles).
    TailBrake = 1,
    /// An older model's tail lamps' inner parts: tail, brake and reverse in one.
    CutReverse = 2,
    /// An older model's head and tail lamps' outer edges: amber while their side
    /// indicates (lit in the blink), else as the lamp they're part of.
    CutFrontLeft = 3,
    CutFrontRight = 4,
    CutRearLeft = 5,
    CutRearRight = 6,
    /// Red, lit at night only.
    Tail = 7,
    /// Red, lit braking only.
    Brake = 8,
    /// White, lit reversing.
    Reverse = 9,
    /// Amber, lit in the blink while their side indicates (front, rear or on the side).
    IndicatorLeft = 10,
    IndicatorRight = 11,
    /// Tail, brake and indicator in one red lens: while their side indicates bright in
    /// the blink and the tail's glow between, else as `TailBrake`.
    TailTurnLeft = 12,
    TailTurnRight = 13,
    /// The fog lamps, white in front and red behind, lit in fog.
    Fog = 14,
    RearFog = 15,
}

impl Lens {
    /// The lens of a face in a lamp's job tone (`HEAD_LAMP` on), on the car's right
    /// (`right`) or left; none for other tones.
    fn of(tone: u8, right: bool) -> Option<Self> {
        let side = |left, right_one| if right { right_one } else { left };
        Some(match tone {
            HEAD_LAMP => Lens::Head,
            TAIL_LIGHT => Lens::Tail,
            BRAKE_LAMP => Lens::Brake,
            TAIL_BRAKE => Lens::TailBrake,
            TAIL_TURN => side(Lens::TailTurnLeft, Lens::TailTurnRight),
            INDICATOR => side(Lens::IndicatorLeft, Lens::IndicatorRight),
            REVERSE_LAMP => Lens::Reverse,
            FOG_LAMP => Lens::Fog,
            REAR_FOG => Lens::RearFog,
            _ => return None,
        })
    }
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

    /// A hole in a floor takes away what's in it and nothing else; a face it doesn't reach stays.
    #[test]
    fn a_hole_takes_its_own_from_the_floor() {
        let at = |x: f32, z: f32| Vec3::new(x, 0.1, z);
        let holes = Holes {
            below: 0.4,
            open: vec![
                [Vec2::new(-0.2, -1.0), Vec2::new(0.2, 1.0)],
                [Vec2::new(-0.4, 0.5), Vec2::new(0.4, 0.8)],
            ],
        };
        let area = |face: &[Vec3; 3]| (face[1] - face[0]).cross(face[2] - face[0]).length() / 2.0;
        let floor = [
            [at(-1.0, -2.0), at(1.0, -2.0), at(1.0, 2.0)],
            [at(-1.0, -2.0), at(1.0, 2.0), at(-1.0, 2.0)],
        ];
        let left: Vec<[Vec3; 3]> = floor.iter().flat_map(|face| holes.cut(face)).collect();
        let total: f32 = left.iter().map(area).sum();
        // (8 m², less 0.8 and the 0.12 of the second hole past the first.)
        assert!((total - 7.08).abs() < 1e-3, "{total}");
        for face in &left {
            let middle = (face[0] + face[1] + face[2]) / 3.0;
            let open = holes
                .open
                .iter()
                .any(|[from, to]| middle.xz().cmpgt(*from).all() && middle.xz().cmplt(*to).all());
            assert!(!open, "{middle}");
        }
        let up = [at(-1.0, -2.0), at(1.0, 2.0), at(1.0, -2.0)];
        assert!(holes.meets(&floor[0], Vec3::NEG_Y) && !holes.meets(&up, Vec3::Y));
        let ahead = [at(-1.0, -5.0), at(1.0, -5.0), at(1.0, -3.0)];
        assert!(!holes.meets(&ahead, Vec3::NEG_Y));
    }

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
                    of if of.by_figures() => {
                        assert!(!has(Part::Panel(of, Side::Middle, false)), "{name}: {of:?}");
                        &[]
                    }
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
                let sum = |piece: &Piece, tones: &[u8]| -> f32 {
                    (piece.triangles.iter())
                        .filter(|(_, tone)| tones.contains(tone))
                        .map(|(t, _)| area(t))
                        .sum()
                };
                // (A widebody fender is the stock one's skin with a bolt-on flare, a solid
                // of its own with no inside: its inside is as large as the stock one's.)
                let skin = match piece.part {
                    Part::Panel(panel, side, true) => (model.pieces.iter())
                        .find(|p| p.part == Part::Panel(panel, side, false))
                        .unwrap_or(piece),
                    _ => piece,
                };
                let (paint, inside) = (sum(skin, &[0]), sum(piece, &[1, 7, 9]));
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
            if model.marks_lamps() {
                continue;
            }
            let tails: Vec<[Vec3; 3]> = (model.pieces.iter())
                .flat_map(|p| &p.triangles)
                .filter(|(_, tone)| *tone == TAIL_LAMP_TONE)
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

    /// Every older model's head lamps and tail lamps have an indicator at the outer edge on
    /// both sides, a third of the lamp seen from the front or behind.
    #[test]
    fn every_models_lamps_have_indicators_at_the_outer_edges() {
        for (name, text) in crate::catalogue::models::all() {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            if model.marks_lamps() {
                continue;
            }
            let lamps = model.lamps();
            let triangles = |mesh: &Mesh| mesh.count_vertices() / 3;
            let indicators = &lamps.lenses[3..7];
            for (i, (_, indicator)) in indicators.iter().enumerate() {
                let (front, side) = (i < 2, i % 2);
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
                .filter(|(t, tone)| *tone == LAMP_TONE && t[0].z + t[1].z + t[2].z < 0.0)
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

    /// Two dresses that between them draw every piece a model can have: every panel
    /// fitted, then with the wing, the widebody fenders and the flares.
    fn every_piece() -> [Dress; 2] {
        let mut all = Dress::stock([0.7, 0.2, 0.1]);
        for panel in Panel::ALL {
            for side in [Side::Middle, Side::Left, Side::Right] {
                if all.get(panel, side).is_none() {
                    all.pieces.push((panel, side, [0.3, 0.5, 0.9]));
                }
            }
        }
        let mut other = Dress {
            wing: true,
            wide: [true; 2],
            sport: [true; 2],
            flares: Some([0.4, 0.6, 0.2]),
            ..Dress::stock([0.7, 0.2, 0.1])
        };
        other.pieces = all.pieces.clone();
        [all, other]
    }

    /// The flat mesh every model was drawn with before smooth shading: a face normal on
    /// each corner.
    fn flat_mesh(model: &Model, dress: &Dress) -> Mesh {
        let mut builder = Builder::default();
        for (piece, paint) in model.dressed(dress) {
            for &([a, b, c], tone) in &piece.triangles {
                if let Some(normal) = face_normal(a, b, c) {
                    builder.shaded_linear([a, b, c], [normal; 3], mesh_color(tone, paint));
                }
            }
        }
        builder.build()
    }

    fn same_meshes(a: &Mesh, b: &Mesh, what: &str) {
        for attribute in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_NORMAL,
            Mesh::ATTRIBUTE_COLOR,
        ] {
            let bytes = |m: &Mesh| m.attribute(attribute).map(|a| a.get_bytes().to_vec());
            assert!(bytes(a) == bytes(b), "{what}: {}", attribute.name);
        }
        assert_eq!(a.indices(), b.indices(), "{what}");
    }

    /// Every model's mesh is what building it triangle by triangle gives, to the bit (its
    /// tones' colours made linear once per piece, not per triangle).
    #[test]
    fn a_models_mesh_is_its_triangles_one_by_one() {
        for (name, text) in crate::catalogue::models::all().chain(crate::catalogue::models::rigs())
        {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            for dress in every_piece() {
                let mut builder = Builder::default();
                for (piece, paint) in model.dressed(&dress) {
                    for (&(corners, tone), &normals) in piece.triangles.iter().zip(&piece.normals) {
                        builder.shaded_linear(corners, normals, mesh_color(tone, paint));
                    }
                }
                same_meshes(&model.mesh(&dress), &builder.build(), name);
            }
        }
    }

    /// The flat models (every one but those with a smoothing angle) are drawn exactly as
    /// they were before the game could shade smooth.
    #[test]
    fn flat_models_are_drawn_as_they_always_were() {
        for (name, text) in crate::catalogue::models::all().chain(crate::catalogue::models::rigs())
        {
            if text
                .lines()
                .nth(1)
                .is_some_and(|line| line.starts_with("smooth "))
            {
                continue;
            }
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            for dress in every_piece() {
                same_meshes(&model.mesh(&dress), &flat_mesh(&model, &dress), name);
            }
        }
    }

    /// A smooth model is the same flat shading with its angle at 0 (one way to shade,
    /// whatever the angle), and smooth with it: most corners' normals lean off their
    /// triangles', none away from them.
    #[test]
    fn a_smooth_model_is_flat_at_angle_0_and_smooth_within_its_angle() {
        let (_, text) = (crate::catalogue::models::all())
            .find(|(name, _)| *name == "corwin")
            .unwrap();
        let (header, rest) = text.split_once('\n').unwrap();
        let (smooth, rest) = rest.split_once('\n').unwrap();
        let angle: f32 = smooth.strip_prefix("smooth ").unwrap().parse().unwrap();
        assert!(angle > 0.0);
        let smooth = Model::parse(text).unwrap();
        let flat = Model::parse(&format!("{header}\nsmooth 0\n{rest}")).unwrap();
        let without = Model::parse(&format!("{header}\n{rest}")).unwrap();
        for dress in every_piece() {
            same_meshes(&flat.mesh(&dress), &flat_mesh(&flat, &dress), "at 0");
            same_meshes(&without.mesh(&dress), &flat_mesh(&flat, &dress), "without");
        }
        let (mut corners, mut leaning) = (0, 0);
        for piece in &smooth.pieces {
            for (&([a, b, c], _), normals) in piece.triangles.iter().zip(&piece.normals) {
                let Some(face) = face_normal(a, b, c) else {
                    continue;
                };
                for n in normals {
                    corners += 1;
                    assert!((n.length() - 1.0).abs() < 1e-4);
                    let off = n.angle_between(face).to_degrees();
                    assert!(off < 80.0, "{off}° off its triangle");
                    leaning += usize::from(off > 0.5);
                }
            }
        }
        assert!(
            leaning * 4 > corners,
            "{leaning} of {corners} corners smooth"
        );
    }

    /// What reading a model and building its mesh cost (the game does both as a model
    /// comes, the mesh again for each dress): `cargo test --profile release-dev
    /// model_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn model_costs() {
        for (name, text) in crate::catalogue::models::all() {
            let runs = 20;
            let start = std::time::Instant::now();
            for _ in 0..runs {
                std::hint::black_box(Model::parse(text).unwrap());
            }
            let parse = start.elapsed() / runs;
            let model = Model::parse(text).unwrap();
            let dress = Dress::stock([0.7, 0.2, 0.1]);
            let start = std::time::Instant::now();
            for _ in 0..runs {
                std::hint::black_box(model.mesh(&dress));
            }
            let mesh = start.elapsed() / runs;
            let triangles: usize = model.pieces.iter().map(|p| p.triangles.len()).sum();
            println!("{name}: {triangles} triangles, read {parse:?}, mesh {mesh:?}");
        }
    }
    /// A digest of a model's lamps: its lenses' mesh (`night::lenses_mesh`, to the bit:
    /// positions, normals, the lens codes, indices) and the lights' places.
    fn lamps_digest(model: &Model) -> u64 {
        let lamps = model.lamps();
        let mut bytes = Vec::new();
        for c in lamps.heads.iter().chain(&lamps.reversing) {
            bytes.extend(
                c.to_array()
                    .map(f32::to_bits)
                    .iter()
                    .flat_map(|b| b.to_le_bytes()),
            );
        }
        bytes.push(b'|');
        let mesh = crate::night::lenses_mesh(lamps);
        for attribute in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_NORMAL,
            Mesh::ATTRIBUTE_COLOR,
        ] {
            bytes.extend(mesh.attribute(attribute).map_or(&[][..], |a| a.get_bytes()));
            bytes.push(b'|');
        }
        if let Some(indices) = mesh.indices() {
            bytes.extend(indices.iter().flat_map(|i| (i as u32).to_le_bytes()));
        }
        // FNV-1a, as `fingerprint`.
        (bytes.iter()).fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// The models that mark their lamps only by `Lamp` and `TailLamp` (every one not yet
    /// remade) have the lamps they had before the explicit tones, to the bit: the same
    /// lens meshes (each side's head and tail lamps cut into indicators and reverse lamps)
    /// and the same lights' places. `LAMPS_DIGESTS=1` prints the digests.
    #[test]
    fn old_models_lamps_are_cut_as_they_always_were() {
        const DIGESTS: &[(&str, u64)] = &[
            ("bothy", 0x8fdea3174e7bad69),
            ("lorry", 0x0ea769e1025c554c),
            ("tractor", 0xfc72558dcf3c2ba0),
            ("tractor_cultivator", 0xe2607c5b85386276),
        ];
        let print = std::env::var_os("LAMPS_DIGESTS").is_some();
        for (name, text) in crate::catalogue::models::all().chain(crate::catalogue::models::rigs())
        {
            let model = Model::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let digest = lamps_digest(&model);
            if print {
                println!("        (\"{name}\", 0x{digest:016x}),");
                continue;
            }
            match DIGESTS.iter().find(|d| d.0 == name) {
                Some(&(_, old)) => assert_eq!(digest, old, "{name}'s lamps changed"),
                // (A model remade with the lamps' tones isn't cut.)
                None => assert!(model.marks_lamps(), "{name}: no digest"),
            }
        }
    }

    /// A model of small square lamps (two triangles each, mm), each `(tone, centre,
    /// normal)` facing forwards (-z), back (+z) or out to a side (±x).
    fn lamps_model(lamps: &[(u8, [i32; 3], [i32; 3])]) -> Model {
        let mut text = String::from("carmodel 1\npiece Shell\n");
        let mut faces = String::new();
        for (k, &(tone, [x, y, z], n)) in lamps.iter().enumerate() {
            // Two axes across the normal, so that u × v is the normal.
            let (u, v) = match n {
                [0, 0, 1] => ([1, 0, 0], [0, 1, 0]),
                [0, 0, -1] => ([0, 1, 0], [1, 0, 0]),
                [1, 0, 0] => ([0, 1, 0], [0, 0, 1]),
                _ => ([0, 0, 1], [0, 1, 0]),
            };
            for (a, b) in [(-1, -1), (1, -1), (1, 1), (-1, 1)] {
                let p = [0, 1, 2].map(|i| [x, y, z][i] + 20 * (a * u[i] + b * v[i]));
                text += &format!("v {} {} {}\n", p[0], p[1], p[2]);
            }
            let o = 4 * k;
            faces += &format!(
                "t {o} {} {} {tone}\nt {o} {} {} {tone}\n",
                o + 1,
                o + 2,
                o + 2,
                o + 3
            );
        }
        Model::parse(&(text + &faces)).unwrap()
    }

    fn triangles_of(lamps: &Lamps, lens: Lens) -> Vec<[Vec3; 3]> {
        let Some((_, mesh)) = lamps.lenses.iter().find(|l| l.0 == lens) else {
            return Vec::new();
        };
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        let p = |i: usize| Vec3::from(positions[i]);
        let corners: Vec<usize> = match mesh.indices() {
            Some(indices) => indices.iter().collect(),
            None => (0..positions.len()).collect(),
        };
        (corners.chunks(3))
            .map(|c| [p(c[0]), p(c[1]), p(c[2])])
            .collect()
    }

    /// A piece taken off takes its lenses along; a whole car has them all.
    #[test]
    fn lenses_go_with_their_pieces() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::named("vireo.2-0");
        let model = Model::get(setup.build.chassis().body.model).unwrap();
        let mut dress = crate::items::dress(&catalogue, &setup.car);
        assert_eq!(model.lamps_off(&dress), 0);
        let count = |lamps: Lamps| {
            let faces = |(_, mesh): &(Lens, Mesh)| mesh.count_vertices();
            lamps.lenses.iter().map(faces).sum::<usize>()
        };
        let whole = count(model.lamps());
        dress.pieces.retain(|(panel, _, _)| *panel != Panel::Hatch);
        let off = model.lamps_off(&dress);
        assert_eq!(off.count_ones(), 1);
        assert!(count(model.lamps_without(off)) < whole);
    }

    /// A model marking each lamp's job has a lens on each such face, a little proud of it,
    /// whatever and wherever it is: indicators (also on the side) and red tail-and-turn
    /// lamps by side, a brake lamp across the middle; the beams start at each side's head
    /// lamps' centre, the reverse lights at each side's reverse lamps'; `Lamp` and
    /// `TailLamp` faces are no lenses then.
    #[test]
    fn marked_lamps_are_lenses_where_the_model_puts_them() {
        let (fwd, back, left) = ([0, 0, -1], [0, 0, 1], [-1, 0, 0]);
        let model = lamps_model(&[
            // Two head lamps each side.
            (HEAD_LAMP, [-700, 700, -2000], fwd),
            (HEAD_LAMP, [-500, 700, -2000], fwd),
            (HEAD_LAMP, [500, 700, -2000], fwd),
            (HEAD_LAMP, [700, 700, -2000], fwd),
            (FOG_LAMP, [-400, 400, -2000], fwd),
            (INDICATOR, [-750, 450, -2000], fwd),
            (INDICATOR, [750, 450, -2000], fwd),
            // A side repeater on the left wing.
            (INDICATOR, [-850, 650, -1500], left),
            (TAIL_TURN, [-600, 750, 2000], back),
            (TAIL_TURN, [600, 750, 2000], back),
            (TAIL_LIGHT, [-600, 650, 2000], back),
            (TAIL_BRAKE, [600, 650, 2000], back),
            (BRAKE_LAMP, [0, 1200, 1800], back),
            (REVERSE_LAMP, [-300, 700, 2000], back),
            (REVERSE_LAMP, [300, 700, 2000], back),
            (REAR_FOG, [-400, 400, 2000], back),
            // An older model's tones: colours only.
            (LAMP_TONE, [0, 500, -2000], fwd),
            (TAIL_LAMP_TONE, [0, 500, 2000], back),
        ]);
        assert!(model.marks_lamps());
        let lamps = model.lamps();
        let kinds: Vec<Lens> = lamps.lenses.iter().map(|l| l.0).collect();
        use Lens::*;
        assert_eq!(
            kinds,
            [
                Head,
                TailBrake,
                Tail,
                Brake,
                Reverse,
                IndicatorLeft,
                IndicatorRight,
                TailTurnLeft,
                TailTurnRight,
                Fog,
                RearFog
            ]
        );
        let count = |lens| triangles_of(&lamps, lens).len();
        assert_eq!(count(Head), 8);
        assert_eq!(count(IndicatorLeft), 4, "the front one and the repeater");
        assert_eq!(count(IndicatorRight), 2);
        assert_eq!(count(Brake), 2);
        let total: usize = kinds.iter().map(|&k| count(k)).sum();
        assert_eq!(total, 2 * 16, "every lamp but the older tones' faces");
        // Each lens 6 mm proud of its face.
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        for t in triangles_of(&lamps, Head) {
            assert!(t.iter().all(|v| (v.z + 2.006).abs() < 1e-4), "{t:?}");
        }
        let repeater = triangles_of(&lamps, IndicatorLeft);
        assert!(
            repeater
                .iter()
                .flatten()
                .any(|v| (v.x + 0.856).abs() < 1e-4)
        );
        let tail = triangles_of(&lamps, TailTurnRight);
        assert!(tail.iter().flatten().all(|v| (v.z - 2.006).abs() < 1e-4));
        // The beams and the reverse lights from each side's centre, left first.
        assert_eq!(lamps.heads.len(), 2);
        assert!(
            near(lamps.heads[0], Vec3::new(-0.6, 0.7, -2.0)),
            "{:?}",
            lamps.heads
        );
        assert!(
            near(lamps.heads[1], Vec3::new(0.6, 0.7, -2.0)),
            "{:?}",
            lamps.heads
        );
        assert_eq!(lamps.reversing.len(), 2);
        assert!(near(lamps.reversing[0], Vec3::new(-0.3, 0.7, 2.0)));
        assert!(near(lamps.reversing[1], Vec3::new(0.3, 0.7, 2.0)));
        // A model of only the older tones is cut as ever.
        let old = lamps_model(&[
            (LAMP_TONE, [-600, 700, -2000], fwd),
            (TAIL_LAMP_TONE, [600, 700, 2000], back),
        ]);
        assert!(!old.marks_lamps());
        let kinds: Vec<Lens> = old.lamps().lenses.iter().map(|l| l.0).collect();
        let cut = [Head, TailBrake, CutReverse];
        let edges = [CutFrontLeft, CutFrontRight, CutRearLeft, CutRearRight];
        assert_eq!(kinds, [&cut[..], &edges[..]].concat());
    }

    /// The remade models (the Corwin, the Vireo, the Aldine, the Shrike, the Tessel, the Harlow, the Pipit, the Skerry, the Merrow, the Linnet: all but the Bothy) have a flat glass per mirror, facing the
    /// driver's eye: a door mirror each side and the interior one; the others none.
    #[test]
    fn remade_models_mirrors_face_their_drivers() {
        for chassis in &crate::catalogue::builtin().chassis {
            let model = Model::get(chassis.body.model).unwrap();
            let mirrors = model.mirrors(&Dress::stock([1.0; 3]));
            // The remade models have mirrors, each its own convex door mirrors.
            let convex = match chassis.name.as_str() {
                "Corwin" => [0.35, 0.7],
                "Vireo" => [0.2, 0.5],
                "Aldine" => [0.25, 0.5],
                "Shrike" => [0.25, 0.5],
                "Tessel" => [0.25, 0.5],
                "Harlow" => [0.25, 0.5],
                "Pipit" => [0.25, 0.5],
                "Skerry" => [0.45, 0.45],
                "Merrow" => [0.25, 0.5],
                "Linnet" => [0.25, 0.5],
                _ => {
                    assert!(mirrors.is_empty() && !model.has_interior_mirror());
                    assert_eq!(model.convex, [0.0; 2], "{}", chassis.name);
                    continue;
                }
            };
            // (An open car has no interior mirror.)
            let open = chassis.body.open_wheels;
            assert_eq!(model.has_interior_mirror(), !open);
            assert_eq!(model.convex, convex);
            let kinds: Vec<MirrorKind> = mirrors.iter().map(|m| m.0).collect();
            use MirrorKind::*;
            assert_eq!(kinds, [Left, Right, Interior][..if open { 2 } else { 3 }]);
            // The driver's eye in the design frame.
            let [x, height, left] = chassis.eye;
            let eye = Vec3::new(-left, height, chassis.body.z(x, &chassis.wheels()));
            for (kind, triangles) in &mirrors {
                let glass = crate::mirrors::Glass::of(*kind, triangles, 1.0).unwrap();
                // Flat, facing the eye, a hand's width or more across.
                for p in triangles.iter().flatten() {
                    assert!(
                        (*p - glass.centre).dot(glass.normal).abs() < 0.002,
                        "{kind:?}"
                    );
                }
                let to_eye = eye - glass.centre;
                assert!(to_eye.normalize().dot(glass.normal) > 0.3, "{kind:?}");
                assert!(glass.half.max_element() > 0.05, "{kind:?}");
                // Each on its side (a formula car's beside its narrow tub), the interior one in the
                // middle ahead of the eye.
                let out = if open { 0.3 } else { 0.8 };
                match kind {
                    Left => assert!(glass.centre.x < -out),
                    Right => assert!(glass.centre.x > out),
                    Interior => assert!(glass.centre.x.abs() < 0.05 && glass.centre.z < eye.z),
                }
            }
            // A door mirror taken off: its glass is gone.
            let mut dress = Dress::stock([1.0; 3]);
            dress
                .pieces
                .retain(|&(panel, side, _)| (panel, side) != (Panel::Mirror, Side::Left));
            let kinds: Vec<MirrorKind> = model.mirrors(&dress).iter().map(|m| m.0).collect();
            assert_eq!(kinds, [Right, Interior][..if open { 1 } else { 2 }]);
        }
    }

    /// The Corwin (the blueprint) marks each lamp's job: round head lamps, fog lamps and
    /// amber indicators in front, red tail-and-turn lamps and reverse lamps behind, on
    /// both sides; the beams and reverse lights from them; nothing cut.
    #[test]
    fn the_corwins_lamps_are_where_its_model_puts_them() {
        let (_, text) = (crate::catalogue::models::all())
            .find(|(name, _)| *name == "corwin")
            .unwrap();
        let model = Model::parse(text).unwrap();
        assert!(model.marks_lamps());
        let lamps = model.lamps();
        use Lens::*;
        let kinds: Vec<Lens> = lamps.lenses.iter().map(|l| l.0).collect();
        assert_eq!(
            kinds,
            [
                Head,
                Reverse,
                IndicatorLeft,
                IndicatorRight,
                TailTurnLeft,
                TailTurnRight,
                Fog
            ]
        );
        for (lens, front, side) in [
            (IndicatorLeft, true, -1.0),
            (IndicatorRight, true, 1.0),
            (TailTurnLeft, false, -1.0),
            (TailTurnRight, false, 1.0),
        ] {
            let ts = triangles_of(&lamps, lens);
            assert!(!ts.is_empty(), "{lens:?}");
            for v in ts.iter().flatten() {
                assert!(v.x * side > 0.0, "{lens:?} on its side: {v}");
                assert_eq!(v.z < 0.0, front, "{lens:?} at its end: {v}");
            }
        }
        assert_eq!(lamps.heads.len(), 2);
        assert!(lamps.heads.iter().all(|c| c.z < -1.0), "{:?}", lamps.heads);
        assert!(lamps.heads[0].x < 0.0 && lamps.heads[1].x > 0.0);
        assert_eq!(lamps.reversing.len(), 2);
        assert!(
            lamps.reversing.iter().all(|c| c.z > 1.0),
            "{:?}",
            lamps.reversing
        );
        assert!(lamps.reversing[0].x < 0.0 && lamps.reversing[1].x > 0.0);
    }

    #[test]
    fn a_model_is_kept_only_if_it_is_the_one_asked_for() {
        let (_, text) = crate::catalogue::models::all().next().unwrap();
        assert!(Model::keep(fingerprint(text) ^ 1, text).is_err());
        assert!(Model::keep(fingerprint(text), "carmodel 1\nv 1 2").is_err());
        assert!(Model::parse("carmodel 1\npiece Shell\nt 0 1 2 0").is_err());
    }
}
