//! Signs by the road (the bake's `signs.rs` places them, facing the traffic they're for):
//! the yellow place-name signs at the villages' entrances (German sign 310, behind it 311:
//! the next place and the name crossed out; what stands on each is `Terrain::boards`) and
//! a few road signs (`format::thing::ROAD_SIGN`'s looks): priority road, give way, stop,
//! the 30 zone (its end behind it), dead end, parking. The rules they follow are the
//! traffic's own (`signs_say_what_the_traffic_does`).
//!
//! The boards and the road signs go into the chunk's `Fine` mesh. What's written on a
//! place-name sign is a mesh of letters (`letters`) in a layer of its own
//! (`scenery::Layer::Letters`, drawn within `LETTERS_RANGE`): its vertex shader
//! (`shaders/letters.wesl`) fades a letter into the board's yellow once its strokes are
//! thinner than a pixel, so far writing goes grey and calm in place of flickering. A
//! letter's colour carries its strokes' width for that (`ink`).

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::letters::text;
use super::wayside::Frame;
use super::{BLACK, METAL, Thing};
use crate::maths;
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Terrain};

/// Letters are drawn this near their chunk's middle (m): farther they'd be a grey haze.
pub const LETTERS_RANGE: f32 = 170.0;

/// The boards' yellow (the shader's too), and the road signs' colours.
const YELLOW: [f32; 4] = [0.95, 0.72, 0.05, 1.0];
const RED: [f32; 4] = [0.62, 0.02, 0.03, 1.0];
const WHITE: [f32; 4] = [0.86, 0.86, 0.85, 1.0];
const BLUE: [f32; 4] = [0.01, 0.10, 0.42, 1.0];
/// A sign's back, unpainted.
const BACK: [f32; 4] = [0.42, 0.43, 0.44, 1.0];

/// What stands on the place-name sign at `at` (a thing of the map's list).
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub at: Vec2,
    pub name: String,
    /// Below it, each where the map's data has it (else empty): the municipality, if the
    /// place isn't its main one, and the district.
    pub municipality: String,
    pub district: String,
    /// Behind it: the next place that way and how far it is (km; empty: unknown).
    pub next: String,
    pub km: u8,
}

/// Whether a kind is one of these.
pub fn is_sign(kind: u8) -> bool {
    matches!(kind, thing::PLACE_SIGN | thing::ROAD_SIGN)
}

/// A flat face standing upright, as its reader sees it: its middle, to the reader's right,
/// and towards the reader.
pub struct Face {
    pub middle: Vec3,
    pub right: Vec3,
    pub out: Vec3,
}

/// A layer of paint on a face stands this far off the one below (m).
const PAINT: f32 = 0.004;

impl Face {
    /// The front (or the back) of a sign `up` over the ground, `out` before the pole's
    /// middle.
    fn new(f: &Frame, up: f32, out: f32, back: bool) -> Self {
        let turn = if back { -1.0 } else { 1.0 };
        Self {
            middle: f.at(0.0, out * turn, up),
            right: Vec3::new(f.axis.x, 0.0, f.axis.y) * turn,
            out: Vec3::new(f.side.x, 0.0, f.side.y) * turn,
        }
    }

    /// The same face, `layers` of paint nearer the reader.
    fn over(&self, layers: f32) -> Self {
        Self {
            middle: self.middle + self.out * PAINT * layers,
            ..*self
        }
    }

    fn at(&self, p: Vec2) -> Vec3 {
        self.middle + self.right * p.x + Vec3::Y * p.y
    }

    pub fn quad(&self, mesh: &mut FlatMesh, q: [Vec2; 4], color: [f32; 4]) {
        let q = q.map(|p| self.at(p));
        mesh.facing([q[0], q[1], q[2]], color, self.out);
        mesh.facing([q[0], q[2], q[3]], color, self.out);
    }

    /// An upright rectangle round `middle`, `half` its half sides.
    fn rect(&self, mesh: &mut FlatMesh, middle: Vec2, half: Vec2, color: [f32; 4]) {
        let corner = |x: f32, y: f32| middle + half * Vec2::new(x, y);
        let q = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        self.quad(mesh, q, color);
    }

    /// A regular shape of `n` corners of `radius`, the first `turn` degrees round.
    fn shape(
        &self,
        mesh: &mut FlatMesh,
        middle: Vec2,
        radius: f32,
        (n, turn): (usize, f32),
        color: [f32; 4],
    ) {
        let at = |k: usize| {
            let a = (turn + 360.0 * k as f32 / n as f32).to_radians();
            self.at(middle + Vec2::new(maths::cos(a), maths::sin(a)) * radius)
        };
        for k in 1..n - 1 {
            mesh.facing([at(0), at(k), at(k + 1)], color, self.out);
        }
    }
}

/// A place-name sign's letters' colour: black, its alpha its strokes' width (in quarters
/// of a metre) for the shader.
fn ink(width: f32) -> [f32; 4] {
    [0.015, 0.015, 0.015, (width / 0.25).min(1.0)]
}

/// A place-name sign's half width, half height, and its board's thickness (m).
const BOARD: Vec2 = Vec2::new(0.85, 0.53);
const THICK: f32 = 0.02;

/// Draws a sign: its board and pole into `fine`, a place-name sign's letters into
/// `letters`.
pub fn draw(
    terrain: &Terrain,
    t: &Thing,
    fine: &mut FlatMesh,
    letters: &mut FlatMesh,
    detailed: bool,
) {
    let axis = Vec2::from_angle(t.angle);
    let f = Frame {
        base: Vec3::new(t.at.x, terrain.sample(t.at.x, t.at.y).0, t.at.y),
        axis,
        side: axis.perp(),
    };
    if t.kind == thing::PLACE_SIGN {
        let board = terrain.boards.iter().find(|b| b.at == t.at);
        place_sign(&f, t.height, board, fine, letters, detailed);
    } else {
        road_sign(&f, t, fine, detailed);
    }
}

fn place_sign(
    f: &Frame,
    top: f32,
    board: Option<&Board>,
    fine: &mut FlatMesh,
    letters: &mut FlatMesh,
    detailed: bool,
) {
    let up = top - BOARD.y;
    for l in [-0.62, 0.62] {
        f.cuboid(fine, l, 0.0, 0.03, 0.03, -0.4, top - 0.06, METAL);
    }
    // (The poles' heads show at neither side: the board's two sheets close over them.)
    f.cuboid(
        fine,
        0.0,
        0.0,
        BOARD.x,
        0.03 + THICK,
        up - BOARD.y,
        top,
        BLACK,
    );
    let (front, back) = (
        Face::new(f, up, 0.03 + THICK, false).over(1.0),
        Face::new(f, up, 0.03 + THICK, true).over(1.0),
    );
    for face in [&front, &back] {
        // Yellow inside the black edge, itself inside a yellow rim.
        face.rect(fine, Vec2::ZERO, BOARD, YELLOW);
        if detailed {
            let line = 0.012;
            let half = BOARD - 0.035;
            let ends = [
                (Vec2::new(0.0, half.y), Vec2::new(half.x, line / 2.0)),
                (Vec2::new(0.0, -half.y), Vec2::new(half.x, line / 2.0)),
                (Vec2::new(half.x, 0.0), Vec2::new(line / 2.0, half.y)),
                (Vec2::new(-half.x, 0.0), Vec2::new(line / 2.0, half.y)),
            ];
            for (middle, half) in ends {
                face.over(1.0).rect(fine, middle, half, BLACK);
            }
        }
    }
    let Some(board) = board else {
        return;
    };
    let room = 2.0 * BOARD.x - 0.2;
    // The front: the name, below it where it belongs.
    let written = front.over(1.0);
    let small: Vec<&str> = [&board.municipality, &board.district]
        .into_iter()
        .map(String::as_str)
        .filter(|l| detailed && !l.is_empty())
        .collect();
    let (name, lines): (f32, &[f32]) = match small.len() {
        0 => (0.0, &[]),
        1 => (0.12, &[-0.27]),
        _ => (0.21, &[-0.12, -0.32]),
    };
    let step = if detailed { 30.0 } else { 45.0 };
    let size = 0.27;
    let at = Vec2::new(0.0, name);
    text(letters, &written, &board.name, at, size, room, step, ink);
    for (line, &y) in small.iter().zip(lines) {
        let at = Vec2::new(0.0, y);
        text(letters, &written, line, at, 0.115, room, 45.0, ink);
    }
    // The back: the next place above, the name crossed out below.
    let written = back.over(1.0);
    let (y, half) = if board.next.is_empty() {
        (0.0, BOARD.y)
    } else {
        let next = format!("{} {} km", board.next, board.km);
        let at = Vec2::new(0.0, BOARD.y / 2.0);
        text(letters, &written, &next, at, 0.19, room, step, ink);
        written.rect(fine, Vec2::ZERO, Vec2::new(BOARD.x - 0.035, 0.01), BLACK);
        (-BOARD.y / 2.0, BOARD.y / 2.0)
    };
    let at = Vec2::new(0.0, y);
    text(letters, &written, &board.name, at, 0.22, room, step, ink);
    let end = Vec2::new(BOARD.x - 0.07, half - 0.07);
    let side = end.perp().normalize() * 0.028;
    let middle = Vec2::new(0.0, y);
    back.over(2.0).quad(
        fine,
        [
            middle - end - side,
            middle + end - side,
            middle + end + side,
            middle - end + side,
        ],
        RED,
    );
}

/// The road signs' looks: which is which, as the bake writes them.
fn road_sign(f: &Frame, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    use thing::road_sign as sign;
    let h = t.height;
    f.cuboid(mesh, 0.0, 0.0, 0.03, 0.03, -0.4, h, METAL);
    if detailed {
        // The pole's cap.
        f.cuboid(mesh, 0.0, 0.0, 0.036, 0.036, h - 0.015, h + 0.015, BLACK);
    }
    // A sheet's front `size` over its middle, `up` high, and its bare back.
    let sheet = |mesh: &mut FlatMesh, up: f32, radius: f32, shape: (usize, f32), color| {
        let front = Face::new(f, up, 0.045, false);
        front.shape(mesh, Vec2::ZERO, radius, shape, color);
        // (Seen from behind its corners are mirrored.)
        let (n, turn) = shape;
        Face::new(f, up, -0.035, true).shape(mesh, Vec2::ZERO, radius, (n, 180.0 - turn), BACK);
        front
    };
    let plain = |color: [f32; 4]| move |_: f32| color;
    let square = std::f32::consts::SQRT_2;
    match t.variant {
        // Sign 306: a yellow square on its corner in a white one.
        sign::PRIORITY => {
            let up = h - 0.43;
            let face = sheet(mesh, up, 0.42, (4, 0.0), WHITE);
            face.over(1.0)
                .shape(mesh, Vec2::ZERO, 0.275, (4, 0.0), YELLOW);
        }
        // Sign 205: a white triangle on its corner, red round it.
        sign::GIVE_WAY => {
            let up = h - 0.30;
            let face = sheet(mesh, up, 0.52, (3, -90.0), RED);
            face.over(1.0)
                .shape(mesh, Vec2::ZERO, 0.31, (3, -90.0), WHITE);
        }
        // Sign 206: STOP on a red octagon.
        sign::STOP => {
            let up = h - 0.44;
            let face = sheet(mesh, up, 0.46, (8, 22.5), WHITE);
            face.over(1.0).shape(mesh, Vec2::ZERO, 0.43, (8, 22.5), RED);
            let letters = face.over(2.0);
            let color = plain(WHITE);
            text(mesh, &letters, "STOP", Vec2::ZERO, 0.29, 0.72, 45.0, color);
        }
        // Sign 274.1, behind it 274.2.
        sign::ZONE_30 => {
            let up = h - 0.45;
            let half = Vec2::new(0.34, 0.44);
            for (back, ring, ink) in [(false, RED, BLACK), (true, BACK, BACK)] {
                let face = Face::new(f, up, 0.045, back);
                face.rect(mesh, Vec2::ZERO, half, BLACK);
                face.over(1.0).rect(mesh, Vec2::ZERO, half - 0.015, WHITE);
                let middle = Vec2::new(0.0, 0.10);
                let disc = face.over(2.0);
                disc.shape(mesh, middle, 0.29, (16, 0.0), ring);
                let inner = face.over(3.0);
                inner.shape(mesh, middle, 0.225, (16, 0.0), WHITE);
                let written = face.over(4.0);
                text(mesh, &written, "30", middle, 0.25, 0.34, 45.0, plain(ink));
                let below = Vec2::new(0.0, -0.31);
                text(mesh, &written, "ZONE", below, 0.13, 0.56, 45.0, plain(ink));
                if back {
                    let end = Vec2::new(0.27, 0.36);
                    let side = end.perp().normalize() * 0.035;
                    face.over(5.0).quad(
                        mesh,
                        [-end - side, end - side, end + side, -end + side],
                        BLACK,
                    );
                }
            }
        }
        // Sign 357: a white T, its bar red.
        sign::DEAD_END => {
            let up = h - 0.32;
            let face = sheet(mesh, up, 0.32 * square, (4, 45.0), WHITE);
            let paint = face.over(1.0);
            paint.rect(mesh, Vec2::ZERO, Vec2::splat(0.30), BLUE);
            let paint = face.over(2.0);
            paint.rect(mesh, Vec2::new(0.0, -0.10), Vec2::new(0.05, 0.19), WHITE);
            paint.rect(mesh, Vec2::new(0.0, 0.13), Vec2::new(0.17, 0.06), RED);
        }
        // Sign 314: a white P.
        _ => {
            let up = h - 0.32;
            let face = sheet(mesh, up, 0.32 * square, (4, 45.0), WHITE);
            let paint = face.over(1.0);
            paint.rect(mesh, Vec2::ZERO, Vec2::splat(0.30), BLUE);
            let letters = face.over(2.0);
            text(
                mesh,
                &letters,
                "P",
                Vec2::ZERO,
                0.42,
                0.5,
                45.0,
                plain(WHITE),
            );
        }
    }
}

pub type LettersMaterial = ExtendedMaterial<StandardMaterial, LettersLook>;

/// The letters' material: rough, its vertex shader fading them (see the module's head).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct LettersLook {
    /// The boards' colour the letters fade into.
    #[uniform(100)]
    pub board: LinearRgba,
}

impl MaterialExtension for LettersLook {
    fn vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/letters.wesl".into()
    }
}

/// The letters' one material.
pub fn material() -> LettersMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.85,
            ..default()
        },
        extension: LettersLook {
            board: LinearRgba::from_f32_array(YELLOW),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every place-name sign has its board, every board its sign; each says something that
    /// can be written, and faces out of its village.
    #[test]
    fn every_place_name_sign_says_something() {
        let terrain = Terrain::baked();
        let signs: Vec<&Thing> = (terrain.things.iter())
            .filter(|t| t.kind == thing::PLACE_SIGN)
            .collect();
        println!(
            "{} place-name signs, {} without a next place",
            signs.len(),
            terrain.boards.iter().filter(|b| b.next.is_empty()).count()
        );
        assert!(signs.len() > 60);
        assert_eq!(signs.len(), terrain.boards.len());
        for sign in signs {
            let board = terrain.boards.iter().find(|b| b.at == sign.at);
            let board = board.unwrap_or_else(|| panic!("nothing on {sign:?}"));
            assert!(!board.name.is_empty() && board.next != board.name);
            assert_eq!(board.next.is_empty(), board.km == 0, "{board:?}");
            for text in [
                &board.name,
                &board.municipality,
                &board.district,
                &board.next,
            ] {
                assert!(super::super::letters::known(text), "{text}");
            }
        }
    }

    /// A place-name sign's front faces out: there are more houses on past it than before it.
    #[test]
    fn place_name_signs_face_out_of_their_villages() {
        let terrain = Terrain::baked();
        let houses = |p: Vec2| {
            let near = |b: &&crate::terrain::Building| b.outline[0].distance(p) < 90.0;
            terrain.buildings.iter().filter(near).count()
        };
        let mut wrong = Vec::new();
        for board in terrain.boards.iter() {
            let sign = terrain.things.iter().find(|t| t.at == board.at).unwrap();
            let out = Vec2::from_angle(sign.angle).perp();
            let sum = |way: f32| -> usize {
                (1..=3)
                    .map(|k| houses(board.at + out * way * 60.0 * k as f32))
                    .sum()
            };
            let (before, on) = (sum(1.0), sum(-1.0));
            if before > on {
                wrong.push(format!(
                    "{} {}: {before} before, {on} on",
                    board.name, board.at
                ));
            }
        }
        println!("{} of {}: {wrong:#?}", wrong.len(), terrain.boards.len());
        assert!(wrong.len() * 12 < terrain.boards.len());
    }

    /// The letters stand upright and run left to right for who reads them: an L's foot is
    /// at the reader's right.
    #[test]
    fn letters_are_not_mirrored() {
        let out = Vec3::Z;
        let face = Face {
            middle: Vec3::ZERO,
            right: Vec3::Y.cross(out),
            out,
        };
        assert_eq!(face.right, Vec3::X);
        let mut mesh = FlatMesh::default();
        text(&mut mesh, &face, "L", Vec2::ZERO, 1.0, 9.0, 30.0, ink);
        let foot = (mesh.positions.iter()).filter(|p| p[1] < -0.4);
        assert!(foot.map(|p| p[0]).fold(f32::MIN, f32::max) > 0.15);
    }
}
