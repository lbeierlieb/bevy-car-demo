//! Sport pitches (the bake's `sport.rs` places their things and writes their patches,
//! `terrain::patches`): the goals, tennis and volleyball nets, basketball hoops and
//! floodlight masts, and the pitches' lines painted on their ground (`paint`): soccer's
//! by its field (`format::pitch::soccer`), tennis courts', basketball's, volleyball's, a
//! few on a pitch for several sports, a running track's lanes. Paint only, as the road
//! markings: it changes no grip.

use crate::maths;
use bevy::prelude::*;

use super::wayside::Frame;
use super::{Thing, beam, taper};
use crate::terrain::format::pitch::{self, sport, surface};
use crate::terrain::format::thing;
use crate::terrain::{FlatMesh, Patch, Terrain};

const WHITE: [f32; 4] = [0.92, 0.92, 0.90, 1.0];
const NET: [f32; 4] = [0.80, 0.80, 0.78, 1.0];
const DARK_NET: [f32; 4] = [0.10, 0.12, 0.11, 1.0];
const STEEL: [f32; 4] = [0.45, 0.47, 0.48, 1.0];
const GALVANISED: [f32; 4] = [0.62, 0.64, 0.64, 1.0];
const ORANGE: [f32; 4] = [0.88, 0.40, 0.10, 1.0];
const LAMP: [f32; 4] = [0.85, 0.86, 0.80, 1.0];
const LINE_BLUE: [f32; 4] = [0.15, 0.32, 0.70, 1.0];

/// The lines' width (m): soccer's, a court's.
const LINE: f32 = 0.12;
const COURT_LINE: f32 = 0.05;
/// Paint lies this far over the ground (m; with the paint's depth bias).
const LIFT: f32 = 0.012;
/// Arcs are drawn in pieces about this long (m).
const ARC_STEP: f32 = 0.8;

/// Whether a kind is one of these.
pub fn is_sport(kind: u8) -> bool {
    (thing::SPORT..thing::GRAVES).contains(&usize::from(kind))
}

/// Draws one of the pitches' things.
pub fn draw(terrain: &Terrain, t: &Thing, mesh: &mut FlatMesh, detailed: bool) {
    let ground = terrain.sample(t.at.x, t.at.y).0;
    let axis = Vec2::from_angle(t.angle);
    let f = Frame {
        base: Vec3::new(t.at.x, ground, t.at.y),
        axis,
        side: axis.perp(),
    };
    let h = t.height;
    match t.kind {
        thing::GOAL => goal(&f, 3.66, 2.44, pitch::GOAL_BACK as f32, mesh, detailed),
        thing::SMALL_GOAL => {
            let half = if t.variant == 0 { 2.5 } else { 1.5 };
            goal(&f, half, 2.0, pitch::SMALL_GOAL_BACK as f32, mesh, detailed);
        }
        thing::TENNIS_NET => {
            let post = thing::BOX[thing::TENNIS_NET as usize][0] as f32 - 0.05;
            for l in [-post, post] {
                f.cuboid(mesh, l, 0.0, 0.04, 0.04, -0.1, h + 0.03, DARK_NET);
            }
            // The net dips to 0.914 m in the middle; its white band on top.
            let middle = 0.914;
            for (a, b) in [(-post, 0.0), (0.0, post)] {
                let (ha, hb) = if a < 0.0 { (h, middle) } else { (middle, h) };
                let q = [
                    f.at(a, 0.0, 0.05),
                    f.at(b, 0.0, 0.05),
                    f.at(b, 0.0, hb - 0.06),
                    f.at(a, 0.0, ha - 0.06),
                ];
                for out in [f.side, -f.side] {
                    let out = Vec3::new(out.x, 0.0, out.y);
                    mesh.facing([q[0], q[1], q[2]], DARK_NET, out);
                    mesh.facing([q[0], q[2], q[3]], DARK_NET, out);
                }
                beam(
                    mesh,
                    f.at(a, 0.0, ha - 0.03),
                    f.at(b, 0.0, hb - 0.03),
                    0.03,
                    WHITE,
                );
            }
            if detailed {
                f.cuboid(mesh, 0.0, 0.0, 0.025, 0.012, 0.0, middle, WHITE);
            }
        }
        thing::HOOP => {
            // The pole behind the baseline, the arm forward, the board, the ring.
            let pole = -0.8;
            f.cuboid(mesh, 0.0, pole, 0.08, 0.08, -0.2, h - 0.6, STEEL);
            beam(
                mesh,
                f.at(0.0, pole, h - 0.7),
                f.at(0.0, 0.75, h - 0.7),
                0.05,
                STEEL,
            );
            f.cuboid(mesh, 0.0, 0.8, 0.9, 0.03, h - 1.05, h, WHITE);
            let ring = |a: f32| f.at(maths::cos(a) * 0.225, 1.175 + maths::sin(a) * 0.225, 3.05);
            let sides = if detailed { 10 } else { 6 };
            for k in 0..sides {
                let (a, b) = (
                    k as f32 * std::f32::consts::TAU / sides as f32,
                    (k + 1) as f32 * std::f32::consts::TAU / sides as f32,
                );
                beam(mesh, ring(a), ring(b), 0.012, ORANGE);
            }
            if detailed {
                f.cuboid(mesh, 0.0, pole, 0.25, 0.25, -0.1, 0.15, STEEL);
                f.plate(mesh, 0.0, 0.84, h - 0.55, 0.3, 0.23, ORANGE);
            }
        }
        thing::VOLLEY_NET => {
            let post = thing::BOX[thing::VOLLEY_NET as usize][0] as f32 - 0.1;
            let color = if t.variant == 1 { GALVANISED } else { STEEL };
            for l in [-post, post] {
                f.cuboid(mesh, l, 0.0, 0.05, 0.05, -0.2, h + 0.1, color);
            }
            let band = post - 0.6;
            for w in [-0.005, 0.005] {
                f.plate(mesh, 0.0, w, h - 0.5, band, 0.47, DARK_NET);
            }
            beam(
                mesh,
                f.at(-post, 0.0, h - 0.03),
                f.at(post, 0.0, h - 0.03),
                0.03,
                WHITE,
            );
            if detailed {
                for l in [-band + 0.5, band - 0.5] {
                    beam(
                        mesh,
                        f.at(l, 0.0, h - 1.0),
                        f.at(l, 0.0, h + 0.8),
                        0.01,
                        ORANGE,
                    );
                }
            }
        }
        thing::FLOODLIGHT => {
            // A tapered mast; at its top a frame of lamps facing the pitch (+w), tilted.
            let segments = if detailed { 8 } else { 4 };
            taper(
                mesh,
                f.at(0.0, 0.0, 0.0),
                0.2,
                0.1,
                -0.3,
                h,
                segments,
                GALVANISED,
            );
            f.cuboid(mesh, 0.0, 0.25, 1.1, 0.05, h - 0.2, h - 0.1, GALVANISED);
            let lamps = if detailed { 4 } else { 2 };
            for k in 0..lamps {
                let l = (k as f32 + 0.5 - lamps as f32 / 2.0) * 2.0 / lamps as f32;
                f.cuboid(mesh, l, 0.4, 0.22, 0.12, h - 0.55, h - 0.05, STEEL);
                f.plate(mesh, l, 0.53, h - 0.3, 0.2, 0.22, LAMP);
            }
        }
        _ => {}
    }
}

/// A soccer goal: its posts on the line (+w side), `half` its inner half width, `high`
/// its height, its net reaching `back` behind the posts' middle.
fn goal(f: &Frame, half: f32, high: f32, back: f32, mesh: &mut FlatMesh, detailed: bool) {
    let (post, t) = (half + 0.06, 0.06);
    let line = back;
    for l in [-post, post] {
        f.cuboid(mesh, l, line, t, t, -0.1, high + 2.0 * t, WHITE);
    }
    f.cuboid(mesh, 0.0, line, post + t, t, high, high + 2.0 * t, WHITE);
    // The net's frame: from the crossbar's ends back at the top, down to the ground far
    // back, along the ground.
    let top = (high - 0.2).max(1.0);
    let (near, far) = (line - 0.8, -back + 0.1);
    for l in [-post, post] {
        beam(mesh, f.at(l, line, high), f.at(l, near, top), 0.025, NET);
        beam(mesh, f.at(l, near, top), f.at(l, far, 0.02), 0.025, NET);
        beam(mesh, f.at(l, line, 0.02), f.at(l, far, 0.02), 0.02, NET);
    }
    beam(
        mesh,
        f.at(-post, near, top),
        f.at(post, near, top),
        0.02,
        NET,
    );
    beam(
        mesh,
        f.at(-post, far, 0.02),
        f.at(post, far, 0.02),
        0.02,
        NET,
    );
    if detailed {
        // The netting: lines down the back and over the top.
        let n = (2.0 * post / 0.6).round() as usize;
        for k in 1..n {
            let l = -post + 2.0 * post * k as f32 / n as f32;
            beam(mesh, f.at(l, line, high), f.at(l, near, top), 0.008, NET);
            beam(mesh, f.at(l, near, top), f.at(l, far, 0.02), 0.008, NET);
        }
        for k in 1..4 {
            let s = k as f32 / 4.0;
            let (w, y) = (near + (far - near) * s, top * (1.0 - s));
            beam(mesh, f.at(-post, w, y), f.at(post, w, y), 0.008, NET);
        }
    }
}

/// The pitches' lines of chunk `index` (those of the patches whose middle is in it).
pub fn paint(terrain: &Terrain, index: usize, mesh: &mut FlatMesh) {
    for k in terrain.patches_in_chunk(index) {
        let patch = &terrain.patches[k];
        if terrain.chunk_at(patch.centre) == index {
            Painter {
                terrain,
                patch,
                mesh,
            }
            .lines();
        }
    }
}

/// Paints one patch's lines.
struct Painter<'a> {
    terrain: &'a Terrain,
    patch: &'a Patch,
    mesh: &'a mut FlatMesh,
}

impl Painter<'_> {
    /// A point `along` and `across` the patch's frame.
    fn at(&self, along: f32, across: f32) -> Vec2 {
        self.patch.at(along, across)
    }

    /// A straight line from `a` to `b` (in the world's plane), `width` wide.
    fn line_between(&mut self, a: Vec2, b: Vec2, width: f32, color: [f32; 4]) {
        let d = (b - a).normalize_or_zero();
        let n = d.perp() * width / 2.0;
        // Long lines in pieces, so a piece never spans much uneven ground.
        let pieces = ((a.distance(b) / 20.0).ceil() as usize).max(1);
        for k in 0..pieces {
            let p = a.lerp(b, k as f32 / pieces as f32);
            let q = a.lerp(b, (k + 1) as f32 / pieces as f32);
            self.terrain
                .drape(&[p - n, q - n, q + n, p + n], LIFT, color, self.mesh);
        }
    }

    /// A line in the patch's frame.
    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32) {
        let (a, b) = (self.at(a.0, a.1), self.at(b.0, b.1));
        self.line_between(a, b, width, WHITE);
    }

    /// A rectangle's outline round (`along`, `across`), half `half`, the lines inside it.
    fn rect(&mut self, along: f32, across: f32, half: Vec2, width: f32) {
        let (l, w) = (half.x - width / 2.0, half.y - width / 2.0);
        let c = [(-l, -w), (l, -w), (l, w), (-l, w)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            // (The ends reach over the corners, so they're closed.)
            let ext = |p: (f32, f32), q: (f32, f32)| {
                let d = Vec2::new(q.0 - p.0, q.1 - p.1).normalize_or_zero() * width / 2.0;
                (
                    (p.0 - d.x + along, p.1 - d.y + across),
                    (q.0 + d.x + along, q.1 + d.y + across),
                )
            };
            let (a, b) = ext(a, b);
            self.line(a, b, width);
        }
    }

    /// An arc round (`along`, `across`) of `radius` from angle `a0` to `a1` (radians from
    /// the patch's axis towards its across).
    fn arc(&mut self, along: f32, across: f32, radius: f32, a0: f32, a1: f32, width: f32) {
        let n = (((a1 - a0).abs() * radius / ARC_STEP).ceil() as usize).max(3);
        let point = |a: f32| {
            (
                along + radius * maths::cos(a),
                across + radius * maths::sin(a),
            )
        };
        for k in 0..n {
            let (s, t) = (
                a0 + (a1 - a0) * k as f32 / n as f32,
                a0 + (a1 - a0) * (k + 1) as f32 / n as f32,
            );
            // (A hair longer, so the pieces meet.)
            let (p, q) = (point(s - 0.01 / radius), point(t + 0.01 / radius));
            self.line(p, q, width);
        }
    }

    /// A spot (a small octagon) at (`along`, `across`).
    fn spot(&mut self, along: f32, across: f32, radius: f32) {
        let centre = self.at(along, across);
        let poly: Vec<Vec2> = (0..8)
            .map(|k| centre + Vec2::from_angle(k as f32 * std::f32::consts::TAU / 8.0) * radius)
            .collect();
        self.terrain.drape(&poly, LIFT, WHITE, self.mesh);
    }

    fn lines(&mut self) {
        let half = self.patch.half;
        match self.patch.sport {
            sport::SOCCER => self.soccer(),
            sport::TENNIS => {
                let (scale, courts) = pitch::tennis((f64::from(half.x), f64::from(half.y)));
                for (a, b) in courts {
                    self.tennis(a as f32, b as f32, scale as f32);
                }
            }
            sport::BASKETBALL => self.basketball(),
            sport::VOLLEYBALL | sport::BEACH_VOLLEYBALL => self.volleyball(),
            sport::MULTI => {
                let (l, w) = (half.x - 1.0, half.y - 1.0);
                if l > 3.0 && w > 3.0 {
                    self.rect(0.0, 0.0, Vec2::new(l, w), LINE);
                    self.line((0.0, -w), (0.0, w), LINE);
                    let r = (w * 0.25).min(3.0);
                    self.arc(0.0, 0.0, r, 0.0, std::f32::consts::TAU, LINE);
                }
            }
            sport::TRACK => self.track(),
            _ => {}
        }
    }

    /// A soccer field (`format::pitch::soccer`): touchlines and goal lines, the halfway
    /// line, the centre circle and spot, each end's penalty area, goal area, penalty spot
    /// and arc, the corner arcs.
    fn soccer(&mut self) {
        let half = self.patch.half;
        let field = pitch::soccer((f64::from(half.x), f64::from(half.y)));
        let (l, w, s) = (
            field.length as f32 / 2.0,
            field.width as f32 / 2.0,
            field.scale as f32,
        );
        self.rect(0.0, 0.0, Vec2::new(l, w), LINE);
        self.line((0.0, -w), (0.0, w), LINE);
        self.arc(0.0, 0.0, 9.15 * s, 0.0, std::f32::consts::TAU, LINE);
        self.spot(0.0, 0.0, 0.11);
        for end in [-1.0f32, 1.0] {
            let goal_line = end * l;
            let inward = -end;
            let area = |depth: f32, width: f32| {
                let (d, hw) = (depth * s, (width * s / 2.0).min(w - 0.5));
                (d, hw)
            };
            for (depth, width) in [(16.5, 40.32), (5.5, 18.32)] {
                let (d, hw) = area(depth, width);
                self.line(
                    (goal_line + inward * d, -hw),
                    (goal_line + inward * d, hw),
                    LINE,
                );
                for side in [-hw, hw] {
                    self.line((goal_line, side), (goal_line + inward * d, side), LINE);
                }
            }
            let spot = goal_line + inward * 11.0 * s;
            self.spot(spot, 0.0, 0.11);
            // The arc outside the penalty area.
            let r = 9.15 * s;
            let edge = 16.5 * s - 11.0 * s;
            if edge < r {
                let a = maths::acos(edge / r);
                let facing = if inward > 0.0 {
                    0.0
                } else {
                    std::f32::consts::PI
                };
                self.arc(spot, 0.0, r, facing - a, facing + a, LINE);
            }
            for side in [-1.0f32, 1.0] {
                // A quarter circle into the field from the corner.
                let corner_dir = Vec2::new(inward, -side);
                let base = corner_dir.to_angle();
                self.arc(
                    goal_line,
                    side * w,
                    1.0 * s.max(0.5),
                    base - std::f32::consts::FRAC_PI_4,
                    base + std::f32::consts::FRAC_PI_4,
                    LINE,
                );
            }
        }
    }

    /// A tennis court (doubles) round (`along`, `across`), scaled by `scale`.
    fn tennis(&mut self, along: f32, across: f32, scale: f32) {
        let (l, w) = (
            pitch::COURT.0 as f32 / 2.0 * scale,
            pitch::COURT.1 as f32 / 2.0 * scale,
        );
        let single = 4.115 * scale;
        let service = 6.40 * scale;
        self.rect(along, across, Vec2::new(l, w), COURT_LINE * 2.0);
        for side in [-single, single] {
            self.line(
                (along - l, across + side),
                (along + l, across + side),
                COURT_LINE,
            );
        }
        for end in [-service, service] {
            self.line(
                (along + end, across - single),
                (along + end, across + single),
                COURT_LINE,
            );
        }
        self.line(
            (along - service, across),
            (along + service, across),
            COURT_LINE,
        );
        for end in [-l, l] {
            let inward = -end.signum() * 0.1;
            self.line(
                (along + end, across),
                (along + end + inward, across),
                COURT_LINE,
            );
        }
    }

    /// A basketball court (FIBA, scaled to fit): its outline, halfway line and centre
    /// circle, each end's key, free-throw circle and three-point line.
    fn basketball(&mut self) {
        let half = self.patch.half;
        let (length, width) = pitch::court(
            (f64::from(half.x), f64::from(half.y)),
            pitch::BASKETBALL,
            1.0,
        );
        let (l, w) = (length as f32 / 2.0, width as f32 / 2.0);
        let s = l / 14.0;
        self.rect(0.0, 0.0, Vec2::new(l, w), LINE);
        self.line((0.0, -w), (0.0, w), LINE);
        self.arc(0.0, 0.0, 1.8 * s, 0.0, std::f32::consts::TAU, LINE);
        for end in [-1.0f32, 1.0] {
            let base = end * l;
            let inward = -end;
            let key = 5.8 * s;
            let hw = 2.45 * s;
            self.line((base + inward * key, -hw), (base + inward * key, hw), LINE);
            for side in [-hw, hw] {
                self.line((base, side), (base + inward * key, side), LINE);
            }
            let facing = if inward > 0.0 {
                0.0
            } else {
                std::f32::consts::PI
            };
            self.arc(
                base + inward * key,
                0.0,
                1.8 * s,
                facing - std::f32::consts::FRAC_PI_2,
                facing + std::f32::consts::FRAC_PI_2,
                LINE,
            );
            // The three-point line: straight from the baseline, then round the ring.
            let ring = base + inward * 1.575 * s;
            let (r, straight) = (6.75 * s, (6.6 * s).min(w - 0.3));
            let reach = (r * r - straight * straight).max(0.0).sqrt();
            for side in [-straight, straight] {
                self.line((base, side), (ring + inward * reach, side), LINE);
            }
            let a = maths::asin((straight / r).clamp(-1.0, 1.0));
            self.arc(ring, 0.0, r, facing - a, facing + a, LINE);
        }
    }

    /// A volleyball court: its outline, the centre line and the attack lines (a beach
    /// court only its outline, in blue bands).
    fn volleyball(&mut self) {
        let half = self.patch.half;
        let beach = self.patch.sport == sport::BEACH_VOLLEYBALL;
        let size = if beach {
            pitch::BEACH
        } else {
            pitch::VOLLEYBALL
        };
        let (length, width) = pitch::court(
            (f64::from(half.x), f64::from(half.y)),
            size,
            pitch::NET_POST + 0.5,
        );
        let (l, w) = (length as f32 / 2.0, width as f32 / 2.0);
        if beach {
            let c = [(-l, -w), (l, -w), (l, w), (-l, w)].map(|(a, b)| self.at(a, b));
            for k in 0..4 {
                self.line_between(c[k], c[(k + 1) % 4], 0.06, LINE_BLUE);
            }
            return;
        }
        self.rect(0.0, 0.0, Vec2::new(l, w), 0.05);
        self.line((0.0, -w), (0.0, w), 0.05);
        let attack = l / 3.0;
        for a in [-attack, attack] {
            self.line((a, -w), (a, w), 0.05);
        }
    }

    /// A running track's lanes: a line between each two, along its inner edge (`line`,
    /// the lanes on its left: `perp`), and a finish line across them at its first point.
    fn track(&mut self) {
        let line = &self.patch.line;
        let lanes = self.patch.lanes as usize;
        if line.len() < 3 || lanes == 0 || self.patch.surface != surface::TARTAN {
            return;
        }
        let closed = line[0] == line[line.len() - 1];
        let n = line.len();
        // Each point's offset direction: the mitred normal of the segments round it.
        let normal = |i: usize| {
            let prev = if i > 0 {
                Some(line[i] - line[i - 1])
            } else if closed {
                Some(line[n - 1] - line[n - 2])
            } else {
                None
            };
            let next = if i + 1 < n {
                Some(line[i + 1] - line[i])
            } else if closed {
                Some(line[1] - line[0])
            } else {
                None
            };
            let ns: Vec<Vec2> = [prev, next]
                .into_iter()
                .flatten()
                .map(|d| d.normalize_or_zero().perp())
                .collect();
            let sum = ns.iter().copied().sum::<Vec2>().normalize_or_zero();
            let cos = ns
                .iter()
                .map(|m| m.dot(sum))
                .fold(1.0f32, f32::min)
                .max(0.5);
            sum / cos
        };
        let normals: Vec<Vec2> = (0..n).map(normal).collect();
        let lane = pitch::LANE as f32;
        for k in 0..=lanes {
            let off = k as f32 * lane;
            for i in 0..n - 1 {
                let (a, b) = (
                    line[i] + normals[i] * off,
                    line[i + 1] + normals[i + 1] * off,
                );
                let d = (b - a).normalize_or_zero() * 0.03;
                self.line_between(a - d, b + d, 0.05, WHITE);
            }
        }
        let (a, b) = (line[0], line[0] + normals[0] * lanes as f32 * lane);
        self.line_between(a, b, 0.05, WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::surface::Surface;

    /// Gerach's pitches: about as many of each sport as mapped on its chunks, each painted
    /// and furnished by its sport (a goal at each end of a soccer field, a net on a tennis
    /// court, a hoop at each end of a basketball court), its things clear of the roads and
    /// paths, and its ground driving as its surface. `--nocapture` lists them.
    #[test]
    fn gerachs_pitches_are_painted_furnished_and_drivable() {
        let terrain = Terrain::baked();
        let of = |what: u8| terrain.patches.iter().filter(move |p| p.sport == what);
        let counts = [
            ("soccer", of(sport::SOCCER).count(), 20),
            ("tennis", of(sport::TENNIS).count(), 10),
            ("basketball", of(sport::BASKETBALL).count(), 2),
            (
                "volleyball",
                of(sport::VOLLEYBALL).count() + of(sport::BEACH_VOLLEYBALL).count(),
                3,
            ),
            ("running tracks", of(sport::TRACK).count(), 2),
            ("cemeteries' paths", of(sport::PATH).count(), 100),
        ];
        println!("{counts:?}");
        for (what, n, least) in counts {
            assert!(n >= least, "{n} {what}");
        }
        let things_on = |patch: &Patch, kinds: &[u8]| {
            (terrain.things.iter())
                .filter(|t| kinds.contains(&t.kind))
                .filter(|t| {
                    let local = Vec2::from_angle(-patch.angle).rotate(t.at - patch.centre);
                    local.x.abs() <= patch.half.x + 2.0 && local.y.abs() <= patch.half.y + 2.0
                })
                .count()
        };
        for patch in &terrain.patches {
            if patch.sport != sport::PATH {
                println!(
                    "sport {} on {} at {:.1}, {:.1}: {:.0} × {:.0} m",
                    patch.sport,
                    patch.surface,
                    patch.centre.x,
                    patch.centre.y,
                    2.0 * patch.half.x,
                    2.0 * patch.half.y
                );
            }
            let mut paint = FlatMesh::default();
            Painter {
                terrain: &terrain,
                patch,
                mesh: &mut paint,
            }
            .lines();
            let lined = matches!(
                patch.sport,
                sport::SOCCER | sport::TENNIS | sport::BASKETBALL | sport::VOLLEYBALL
            );
            assert!(
                !lined || paint.triangles() > 50,
                "sport {} unpainted",
                patch.sport
            );
            let furnished = match patch.sport {
                sport::SOCCER => things_on(patch, &[thing::GOAL, thing::SMALL_GOAL]) == 2,
                sport::TENNIS => things_on(patch, &[thing::TENNIS_NET]) >= 1,
                sport::BASKETBALL => things_on(patch, &[thing::HOOP]) == 2,
                _ => true,
            };
            assert!(
                furnished,
                "sport {} at {} unfurnished",
                patch.sport, patch.centre
            );
            // Its ground drives as its surface, where no road covers it.
            if patch.sport != sport::TRACK
                && terrain.road_clearance(patch.centre, 1.0) > 0.5
                && terrain
                    .patch_at(patch.centre)
                    .is_some_and(|p| std::ptr::eq(p, patch))
            {
                let surface = terrain.surface(patch.centre.x, patch.centre.y);
                assert_eq!(surface, patch.drives_as(), "at {}", patch.centre);
            }
        }
        // Grass on most soccer pitches, artificial turf a little worse.
        assert!(
            of(sport::SOCCER)
                .filter(|p| p.drives_as() == Surface::Grass)
                .count()
                > 15
        );
        assert!(Surface::Turf.grip() < Surface::Grass.grip());
        for t in terrain.things.iter().filter(|t| is_sport(t.kind)) {
            super::super::wayside::tests::stands_clear(&terrain, t);
        }
    }

    /// A volleyball net is seen from both sides: its faces look as much one way as the
    /// other.
    #[test]
    fn a_volleyball_net_has_two_sides() {
        let terrain = Terrain::flat();
        let net = Thing {
            kind: thing::VOLLEY_NET,
            variant: 0,
            at: Vec2::ZERO,
            angle: 0.0,
            height: 2.4,
        };
        let mut mesh = FlatMesh::default();
        draw(&terrain, &net, &mut mesh, false);
        let mut faces = [0.0f32; 2];
        for ((t, c), n) in
            (mesh.positions.chunks(3).zip(mesh.colors.chunks(3))).zip(mesh.normals.chunks(3))
        {
            if c[0] == DARK_NET && n[0][2].abs() > 0.9 {
                let [a, b, c] = [t[0], t[1], t[2]].map(Vec3::from);
                faces[usize::from(n[0][2] > 0.0)] += (b - a).cross(c - a).length() / 2.0;
            }
        }
        println!("{faces:?} m2 to each side");
        assert!(faces[0] > 1.0 && (faces[0] - faces[1]).abs() < 0.01);
    }
}
