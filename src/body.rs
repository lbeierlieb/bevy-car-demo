//! Car bodies. A chassis' body is drawn from its model (`Body::model`, `model.rs`, made
//! in Blender, see "Car models"), which the server sends; until the game has it, the body
//! isn't drawn (user's decision: models are small and come quickly).
//!
//! A body is also described by a few outlines (the deck line over bonnet, belt and boot,
//! the cabin above it, how the plan narrows at nose and tail), which say where
//! everything is for what isn't drawing: the collision box, the engine room, the
//! mechanicals, the cockpit and the eyes. A model follows them
//! (`models_follow_their_outlines`).
//!
//! The body is in pieces, the car's body parts (`Panel`): a `Dress` says which are fitted
//! and in what colour; a missing one leaves its opening, the model's pieces having inner
//! faces (the engine bay's, the cabin's) so an opening shows what's inside.
//!
//! Outlines are given in metres from the nose (`x`, towards the tail) and above the
//! ground (`y`). Meshes are in the car's design frame: the origin on the ground midway
//! between the axles, forward along -z.

use crate::maths;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::items::Panel;

pub mod addons;
pub mod model;

pub(crate) use model::{Holes, Model};

/// Colours of the parts that aren't painted.
pub(crate) const DARK: [f32; 3] = [0.035, 0.035, 0.04];
const GLASS: [f32; 3] = [0.07, 0.09, 0.12];
const LAMP: [f32; 3] = [0.95, 0.93, 0.8];
const TAIL_LAMP: [f32; 3] = [0.75, 0.04, 0.03];
pub(crate) const METAL: [f32; 3] = [0.6, 0.62, 0.65];
/// Inside: the cabin's trim (door cards, the sides), its carpet and headliner.
pub(crate) const TRIM: [f32; 3] = [0.1, 0.1, 0.11];
pub(crate) const CARPET: [f32; 3] = [0.06, 0.06, 0.065];
const HEADLINER: [f32; 3] = [0.42, 0.42, 0.4];
/// Unpainted plastic body panels: paler than the trim, so their shapes show.
const CLADDING: [f32; 3] = [0.255, 0.255, 0.265];
/// Painted panels' insides in the engine bay, darker than their outsides.
const BAY: f32 = 0.7;

/// Lengths over which the plan widens from the nose and narrows to the tail.
const NOSE_TAPER: f32 = 0.9;
const TAIL_TAPER: f32 = 0.8;
/// The steepest a stretch of the cabin's outline is to count as roof (rise over run): the
/// glass slopes are steeper.
const ROOF_SLOPE: f32 = 0.2;
/// Width of the cabin's base, relative to the body's.
const CABIN_WIDTH: f32 = 0.85;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Body {
    pub length: f32,
    pub width: f32,
    /// From the nose to the front axle.
    pub front_overhang: f32,
    /// How far ahead of the front axle the box it collides with begins (`car::body_box`), if not at
    /// the nose: a body redrawn a little further back keeps the box it had.
    #[cfg_attr(any(test, server), serde(default))]
    pub hull_overhang: Option<f32>,
    /// How far ahead of the front axle what hangs at the nose counts its mass (and what hangs at the
    /// tail the rest of the length behind it), if not the front overhang: a redrawn body whose cars
    /// keep driving as they did.
    #[cfg_attr(any(test, server), serde(default))]
    pub hung_overhang: Option<f32>,
    /// How deep the cockpit's dashboard is, if not `cockpit::DASH_DEPTH`: less where the windscreen
    /// comes back so far at its sides that the dash's front corners would stand out through it.
    #[cfg_attr(any(test, server), serde(default))]
    pub dash_depth: Option<f32>,
    /// Height of the floor above the ground.
    pub floor: f32,
    /// The top of the lower body from nose to tail, as (x, y) points.
    pub deck: Vec<[f32; 2]>,
    /// The cabin's outline above the deck from the base of the windscreen to the base of
    /// the rear window, as (x, y) points. Two points are the base and the top of an open
    /// car's windscreen; none, no windscreen at all.
    pub cabin: Vec<[f32; 2]>,
    /// Width at the nose and at the tail, relative to the full width.
    pub nose: f32,
    pub tail: f32,
    /// The plan's half-width from nose to tail, as (x, half-width) points, interpolated
    /// linearly, for a body whose sides the nose's and tail's taper can't follow (a waist
    /// between the arches); empty: `half_width` is that taper (`nose`, `tail`).
    pub plan: Vec<[f32; 2]>,
    /// Width of the roof relative to the cabin's base.
    pub tumblehome: f32,
    /// Openings in the deck (a cockpit, a pickup's bed): from x, to x, half-width.
    pub openings: Vec<[f32; 3]>,
    /// How far the front and the rear bumper reach in from the ends.
    pub bumpers: [f32; 2],
    /// The exhaust leaves at the sides, ahead of the rear wheels (else under the rear
    /// bumper).
    pub side_pipes: bool,
    /// The wheels stand free outside the body (a formula car's): no arches, the body
    /// narrower than the track.
    pub open_wheels: bool,
    /// The fingerprint of the model it's drawn as (`model.rs`, built around the factory's
    /// wheels; the server sends it); until the game has it (or 0), nothing is drawn.
    #[cfg_attr(any(test, server), serde(skip))]
    pub model: u64,
}

/// The wheels the body is built around: front and rear.
#[derive(Clone, Copy, Debug)]
pub struct Wheels {
    pub wheelbase: f32,
    pub track: [f32; 2],
    pub radius: [f32; 2],
    pub width: [f32; 2],
}

/// Which side of the car a piece is on (one in the middle for those there's one of).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Middle,
    Right,
}

impl Side {
    /// The side a piece of `panel` on `side` is on: the paired ones keep it.
    fn of_panel(panel: Panel, side: Side) -> Side {
        match panel {
            Panel::Fender
            | Panel::Door
            | Panel::RearDoor
            | Panel::Mirror
            | Panel::SideSkirt
            | Panel::Flare => side,
            _ => Side::Middle,
        }
    }
}

/// The body's pieces that are fitted and their colours (sRGB), and the shell's.
#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    pub shell: [f32; 3],
    pub pieces: Vec<(Panel, Side, [f32; 3])>,
    /// The rear spoiler is a wing on stands (else a lip on the roof's edge).
    pub wing: bool,
    /// The fenders that are widebody ones (left, right): drawn as the model's wide ones
    /// where it has them.
    pub wide: [bool; 2],
    /// The front and the rear bumper are the hot version's: drawn as the model's own pieces for
    /// them where it has them.
    pub sport: [bool; 2],
    /// Rear flares welded onto the shell, in this colour (drawn where the model has them).
    pub flares: Option<[f32; 3]>,
    /// What's drawn of its own figures, over the model.
    pub addons: Vec<addons::Fitted>,
}

impl Dress {
    /// Every piece a stock car has (bumpers, bonnet, fenders, doors, mirrors, hatch) in
    /// `color` (rear doors too, which only a four-door's model has).
    pub fn stock(color: [f32; 3]) -> Self {
        let mut pieces = Vec::new();
        for panel in [
            Panel::FrontBumper,
            Panel::Bonnet,
            Panel::Hatch,
            Panel::RearBumper,
        ] {
            pieces.push((panel, Side::Middle, color));
        }
        for panel in [Panel::Fender, Panel::Door, Panel::RearDoor, Panel::Mirror] {
            for side in [Side::Left, Side::Right] {
                pieces.push((panel, side, color));
            }
        }
        Self {
            shell: color,
            pieces,
            wing: false,
            wide: [false; 2],
            sport: [false; 2],
            flares: None,
            addons: Vec::new(),
        }
    }

    /// The colour of the piece of `panel` on `side`, if it's fitted.
    pub fn get(&self, panel: Panel, side: Side) -> Option<[f32; 3]> {
        let side = Side::of_panel(panel, side);
        (self.pieces.iter())
            .find(|(p, s, _)| *p == panel && *s == side)
            .map(|piece| piece.2)
    }

    /// Without `panel` (on every side).
    #[cfg(test)]
    pub fn without(mut self, panel: Panel) -> Self {
        self.pieces.retain(|piece| piece.0 != panel);
        self
    }

    /// With `panel` (on both sides for a paired one) in `color`.
    pub fn with(mut self, panel: Panel, color: [f32; 3]) -> Self {
        for side in [Side::Left, Side::Right] {
            let side = Side::of_panel(panel, side);
            if self.get(panel, side).is_none() {
                self.pieces.push((panel, side, color));
            }
        }
        self
    }

    /// With every paint (the shell's, the pieces', the flares') mixed with `tint` by its
    /// alpha (`looks::Tint`).
    pub fn tinted(mut self, tint: crate::events::view::Rgba) -> Self {
        let [r, g, b, a] = tint.0.map(|c| f32::from(c) / 255.0);
        let mix = |color: &mut [f32; 3]| {
            for (c, t) in color.iter_mut().zip([r, g, b]) {
                *c += (t - *c) * a;
            }
        };
        mix(&mut self.shell);
        self.pieces.iter_mut().for_each(|piece| mix(&mut piece.2));
        if let Some(flares) = &mut self.flares {
            mix(flares);
        }
        self.addons
            .iter_mut()
            .for_each(|addon| mix(&mut addon.color));
        self
    }

    /// A key for caching meshes of this dress.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let bits = |color: &[f32; 3]| color.map(f32::to_bits);
        bits(&self.shell).hash(&mut hasher);
        self.wing.hash(&mut hasher);
        self.wide.hash(&mut hasher);
        self.sport.hash(&mut hasher);
        self.flares.as_ref().map(bits).hash(&mut hasher);
        for (panel, side, color) in &self.pieces {
            (*panel as u8, side, bits(color)).hash(&mut hasher);
        }
        for addon in &self.addons {
            addon.hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// Collects coloured triangles, flat shaded unless given their corners' normals.
#[derive(Default)]
pub(crate) struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

/// The alpha in a body's mesh of what's neither paint (1) nor glass (`model`'s
/// `GLASS_ALPHA`): the cars' material mirrors nothing in it.
pub(crate) const MATT_ALPHA: f32 = 0.875;

/// A colour (sRGB) as a vertex takes it: linear, opaque.
pub(crate) fn linear(color: [f32; 3]) -> [f32; 4] {
    Color::srgb(color[0], color[1], color[2])
        .to_linear()
        .to_f32_array()
}

/// A triangle's face normal (front face counter-clockwise), none if it's degenerate.
pub(crate) fn face_normal(a: Vec3, b: Vec3, c: Vec3) -> Option<Vec3> {
    let normal = (b - a).cross(c - a);
    (normal.length_squared() >= 1e-12).then(|| normal.normalize())
}

impl Builder {
    /// Room for `triangles` triangles at once: a model's mesh is large, and growing it
    /// step by step cost more than building it.
    pub(crate) fn with_capacity(triangles: usize) -> Self {
        Self {
            positions: Vec::with_capacity(3 * triangles),
            normals: Vec::with_capacity(3 * triangles),
            colors: Vec::with_capacity(3 * triangles),
        }
    }

    /// A triangle, front face counter-clockwise, flat shaded; degenerate ones are dropped.
    pub(crate) fn triangle(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 3]) {
        if let Some(normal) = face_normal(a, b, c) {
            self.shaded([a, b, c], [normal; 3], color);
        }
    }

    /// A triangle with a normal at each corner; degenerate ones are dropped.
    pub(crate) fn shaded(&mut self, corners: [Vec3; 3], normals: [Vec3; 3], color: [f32; 3]) {
        self.shaded_linear(corners, normals, linear(color));
    }

    /// Without its first `triangles` (as `triangles` counts them).
    #[cfg(editors)]
    pub(crate) fn drop_first(&mut self, triangles: usize) {
        let corners = (3 * triangles).min(self.positions.len());
        self.positions.drain(..corners);
        self.normals.drain(..corners);
        self.colors.drain(..corners);
    }

    /// `shaded` with the colour already linear (`linear`): converting it is most of a
    /// triangle's cost, and a model has few colours.
    pub(crate) fn shaded_linear(
        &mut self,
        corners: [Vec3; 3],
        normals: [Vec3; 3],
        color: [f32; 4],
    ) {
        let [a, b, c] = corners;
        if face_normal(a, b, c).is_none() {
            return;
        }
        for (vertex, normal) in corners.into_iter().zip(normals) {
            self.positions.push(vertex.to_array());
            self.normals.push(normal.to_array());
            self.colors.push(color);
        }
    }

    pub(crate) fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 3]) {
        self.triangle(a, b, c, color);
        self.triangle(a, c, d, color);
    }

    /// A box with its centre at `centre`, its axes along `axes` (right-handed), each as
    /// long as the matching `size`.
    pub(crate) fn oriented_box(
        &mut self,
        centre: Vec3,
        axes: [Vec3; 3],
        size: Vec3,
        color: [f32; 3],
    ) {
        let half = [
            axes[0] * size.x / 2.0,
            axes[1] * size.y / 2.0,
            axes[2] * size.z / 2.0,
        ];
        for axis in 0..3 {
            let (u, v) = (half[(axis + 1) % 3], half[(axis + 2) % 3]);
            for side in [1.0, -1.0] {
                let face = centre + half[axis] * side;
                // Counter-clockwise seen from outside: u × v points along the axis.
                let (u, v) = if side > 0.0 { (u, v) } else { (v, u) };
                self.quad(
                    face - u - v,
                    face + u - v,
                    face + u + v,
                    face - u + v,
                    color,
                );
            }
        }
    }

    pub(crate) fn cuboid(&mut self, centre: Vec3, size: Vec3, color: [f32; 3]) {
        self.oriented_box(centre, [Vec3::X, Vec3::Y, Vec3::Z], size, color);
    }

    /// A square bar from `a` to `b`.
    pub(crate) fn bar(&mut self, a: Vec3, b: Vec3, thickness: f32, color: [f32; 3]) {
        let along = (b - a).normalize_or_zero();
        if along == Vec3::ZERO {
            return;
        }
        let side = along.cross(Vec3::X).try_normalize().unwrap_or(Vec3::Y);
        let axes = [along, side, along.cross(side)];
        let size = Vec3::new(a.distance(b), thickness, thickness);
        self.oriented_box((a + b) / 2.0, axes, size, color);
    }

    /// A cylinder from `a` to `b` of `radius`, with `sides` facets and capped ends.
    pub(crate) fn cylinder(
        &mut self,
        a: Vec3,
        b: Vec3,
        radius: f32,
        sides: usize,
        color: [f32; 3],
    ) {
        self.round((a, b), radius, sides, [true; 2], color);
    }

    /// `cylinder` open at its ends: a stretch of a pipe that goes on in others.
    pub(crate) fn tube(&mut self, a: Vec3, b: Vec3, radius: f32, sides: usize, color: [f32; 3]) {
        self.round((a, b), radius, sides, [false; 2], color);
    }

    /// `cylinder` with its ends capped or not.
    pub(crate) fn round(
        &mut self,
        (a, b): (Vec3, Vec3),
        radius: f32,
        sides: usize,
        capped: [bool; 2],
        color: [f32; 3],
    ) {
        let along = (b - a).normalize_or_zero();
        if along == Vec3::ZERO {
            return;
        }
        let u = along.any_orthonormal_vector();
        let v = along.cross(u);
        let rim = |k: usize| {
            let angle = std::f32::consts::TAU * k as f32 / sides as f32;
            (u * maths::cos(angle) + v * maths::sin(angle)) * radius
        };
        for k in 0..sides {
            let (p, q) = (rim(k), rim(k + 1));
            self.quad(a + p, a + q, b + q, b + p, color);
            // (A cap's a fan from its rim: two triangles fewer than from its middle.)
            if k == 0 || k == sides - 1 {
                continue;
            }
            for (capped, at, first, second) in [(capped[0], a, q, p), (capped[1], b, p, q)] {
                if capped {
                    self.triangle(at + rim(0), at + first, at + second, color);
                }
            }
        }
    }

    /// How many triangles it holds.
    pub(crate) fn triangles(&self) -> usize {
        self.positions.len() / 3
    }

    /// Its triangles' corners.
    pub(crate) fn corners(&self) -> impl Iterator<Item = [Vec3; 3]> {
        (self.positions.as_chunks::<3>().0.iter()).map(|corners| corners.map(Vec3::from))
    }

    /// Everything from the triangle `from` on marked matt (`MATT_ALPHA`), but for what's in
    /// `paint` (sRGB).
    pub(crate) fn matt(&mut self, from: usize, paint: Option<[f32; 3]>) {
        let paint = paint.map(linear);
        for color in &mut self.colors[3 * from..] {
            if Some(*color) != paint {
                color[3] = MATT_ALPHA;
            }
        }
    }

    /// `other`'s triangles after these.
    pub(crate) fn extend(&mut self, other: &Builder) {
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.colors.extend_from_slice(&other.colors);
    }

    /// The mesh, its lists moved in as they are (no index list: every vertex is its
    /// triangle's own, in order).
    pub(crate) fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
    }
}

/// Height of a polyline of (x, y, ..) points at `x`, held level beyond its ends.
fn height<const N: usize>(line: &[[f32; N]], x: f32) -> f32 {
    let first = line[0];
    if x <= first[0] {
        return first[1];
    }
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if x <= b[0] {
            return a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]).max(1e-6);
        }
    }
    line[line.len() - 1][1]
}

impl Body {
    /// Half the body's width at `x`: its plan outline's, or narrower at the nose and the
    /// tail, rounded off.
    pub fn half_width(&self, x: f32) -> f32 {
        if !self.plan.is_empty() {
            return height(&self.plan, x);
        }
        let ease = |t: f32| maths::sin(t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2);
        let nose = self.nose + (1.0 - self.nose) * ease(x / NOSE_TAPER);
        let tail = self.tail + (1.0 - self.tail) * ease((self.length - x) / TAIL_TAPER);
        self.width / 2.0 * nose.min(tail)
    }

    /// Height of the deck (the lower body's top) at `x`.
    pub fn deck_height(&self, x: f32) -> f32 {
        height(&self.deck, x)
    }

    /// The outline's height at `x`: the cabin's where that is higher than the deck.
    pub fn outline_height(&self, x: f32) -> f32 {
        let deck = self.deck_height(x);
        match self.greenhouse() {
            Some((start, end)) if (start..=end).contains(&x) => deck.max(height(&self.cabin, x)),
            _ => deck,
        }
    }

    /// Half the cabin's width at its base at `x`.
    pub fn cabin_half_width(&self, x: f32) -> f32 {
        CABIN_WIDTH * self.half_width(x)
    }

    /// In an open car whose doors' tops lie lower than the dashboard would: how far out it goes (the
    /// cockpit's sides) and how high, its rear face at `rear` and its top meant to be at `top`.
    pub fn low_dash(&self, rear: f32, top: f32) -> Option<[f32; 2]> {
        let deck = self.deck_height(rear);
        let open = self.greenhouse().is_none() && !self.open_wheels;
        let [_, _, half] = self
            .openings
            .first()
            .filter(|_| open && deck + 0.01 < top)?;
        Some([*half, deck - 0.012])
    }

    /// The highest point of the roof (or of the deck, on an open car).
    pub fn height(&self) -> f32 {
        let points = self.cabin.iter().map(|p| p[1]);
        points
            .chain(self.deck.iter().map(|p| p[1]))
            .fold(0.0, f32::max)
    }

    /// z in the design frame of a point `x` behind the nose.
    pub fn z(&self, x: f32, wheels: &Wheels) -> f32 {
        x - self.front_overhang - wheels.wheelbase / 2.0
    }

    /// The x of a point `z` in the design frame.
    pub fn x(&self, z: f32, wheels: &Wheels) -> f32 {
        z + self.front_overhang + wheels.wheelbase / 2.0
    }

    /// The roof: the cabin's points from the windscreen's top to the rear glass's, the
    /// part of the outline flatter than `ROOF_SLOPE` (the glass slopes are densely
    /// sampled, so the roof isn't simply all but the first and last point); none on an
    /// open car.
    pub fn roof(&self) -> Option<&[[f32; 2]]> {
        self.greenhouse()?;
        let flat = |pair: &[[f32; 2]]| {
            let [a, b] = [pair[0], pair[1]];
            (b[1] - a[1]).abs() < ROOF_SLOPE * (b[0] - a[0])
        };
        let first = self.cabin.windows(2).position(flat)?;
        let last = self.cabin.windows(2).rposition(flat)? + 1;
        Some(&self.cabin[first..=last])
    }

    /// Where a greenhouse (a closed cabin) starts and ends, if there's one: between them
    /// the lower body is open to it.
    pub fn greenhouse(&self) -> Option<(f32, f32)> {
        match &self.cabin[..] {
            [first, _, .., last] => Some((first[0], last[0])),
            _ => None,
        }
    }

    /// Where the lower body is open on top: under a greenhouse, or an open car's cockpit
    /// (its first opening).
    pub fn cockpit(&self) -> Option<(f32, f32)> {
        (self.greenhouse()).or_else(|| self.openings.first().map(|o| (o[0], o[1])))
    }

    /// The body as a mesh in the design frame, with the pieces `dress` has: its model's,
    /// none until the game has it.
    pub fn mesh(&self, dress: &Dress) -> Option<Mesh> {
        Model::get(self.model).map(|model| model.mesh(dress))
    }

    /// The body in `dress` with what's under it (`mechanicals::underside`) as one mesh,
    /// built straight into its lists, each made once at its size, the body's triangles
    /// first, its floor open where `holes` say; and whether the body is in it (none until the game has its model).
    pub(crate) fn shell(&self, dress: &Dress, holes: &Holes, under: &Builder) -> (Mesh, bool) {
        let model = Model::get(self.model);
        let body = model.as_ref().map_or(0, |model| model.triangles(dress));
        let mut builder = Builder::with_capacity(body + under.triangles());
        if let Some(model) = &model {
            model.fill(dress, holes, &mut builder);
        }
        builder.extend(under);
        (builder.build(), model.is_some())
    }

    /// The lamps' lenses in the design frame, a little proud of the body's, to draw them
    /// lit over it (see `night`); none until the game has the model.
    pub fn lamps(&self) -> Option<model::Lamps> {
        Model::get(self.model).map(|model| model.lamps())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tint mixes into every paint by its alpha, and only the paint.
    #[test]
    fn a_tint_mixes_into_the_paint() {
        use crate::events::view::Rgba;
        let mut dress = Dress::stock([0.2, 0.4, 0.6]);
        dress.flares = Some([0.2, 0.4, 0.6]);
        let none = dress.clone().tinted(Rgba::rgb(255, 0, 0).with_alpha(0));
        assert_eq!(none, dress);
        let half = dress.clone().tinted(Rgba::rgb(0, 255, 0).with_alpha(51));
        let mixed = [0.16, 0.52, 0.48];
        let near = |a: [f32; 3]| a.iter().zip(mixed).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(near(half.shell), "{:?}", half.shell);
        assert!(half.pieces.iter().all(|piece| near(piece.2)));
        assert!(near(half.flares.unwrap()));
        assert_eq!((half.wing, half.wide), (dress.wing, dress.wide));
        assert_eq!(half.sport, dress.sport);
        assert_ne!(half.key(), dress.key());
    }

    fn positions(mesh: &Mesh) -> Vec<Vec3> {
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        positions.iter().map(|p| Vec3::from_array(*p)).collect()
    }

    /// `chassis`' body in `dress` (tests have every built-in model).
    fn mesh(chassis: &crate::chassis::Chassis, dress: &Dress) -> Mesh {
        (chassis.body.mesh(dress)).unwrap_or_else(|| panic!("{}: no model", chassis.name))
    }

    fn stock(chassis: &crate::chassis::Chassis) -> Mesh {
        mesh(chassis, &Dress::stock([1.0; 3]))
    }

    #[test]
    fn a_body_without_its_model_is_not_drawn() {
        let mut body = crate::catalogue::builtin().chassis[crate::catalogue::car("Vireo")]
            .body
            .clone();
        assert!(body.mesh(&Dress::stock([1.0; 3])).is_some());
        assert!(body.lamps().is_some());
        body.model ^= 1;
        assert!(body.mesh(&Dress::stock([1.0; 3])).is_none());
        assert!(body.lamps().is_none());
        body.model = 0;
        assert!(body.mesh(&Dress::stock([1.0; 3])).is_none());
    }

    #[test]
    fn bodies_are_closed_and_within_their_size() {
        for chassis in &crate::catalogue::builtin().chassis {
            let (body, wheels) = (&chassis.body, chassis.wheels());
            let positions = positions(&stock(chassis));
            let triangles = positions.len() / 3;
            assert!(
                (300..12000).contains(&triangles),
                "{}: {triangles} triangles",
                chassis.name
            );
            // Within the stated size (mirrors and wings may stand out a little), nose
            // at the front, on the ground side of the roof.
            let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            let mut sum = Vec3::ZERO;
            for &p in &positions {
                assert!(p.is_finite());
                (low, high) = (low.min(p), high.max(p));
                sum += p;
            }
            let nose = body.z(0.0, &wheels);
            assert!((low.z - nose).abs() < 0.08, "{}: nose", chassis.name);
            assert!(
                (high.z - low.z - body.length).abs() < 0.15,
                "{}: {} long",
                chassis.name,
                high.z - low.z
            );
            assert!(
                (high.x - low.x) < body.width + 0.45,
                "{}: {} wide",
                chassis.name,
                high.x - low.x
            );
            assert!(
                low.y > 0.08 && high.y < body.height() + 0.45,
                "{}",
                chassis.name
            );
            // Mirrored about the centreline.
            assert!((sum.x / positions.len() as f32).abs() < 1e-3);
            // The body covers the wheels, or they stand free outside it.
            let outside = wheels.track[0] / 2.0 + wheels.width[0] / 2.0;
            let inside = wheels.track[0] / 2.0 - wheels.width[0] / 2.0;
            let half = body.half_width(body.front_overhang);
            assert!(
                if body.open_wheels {
                    half < inside - 0.1
                } else {
                    half >= outside - 0.02
                },
                "{}",
                chassis.name
            );
        }
    }

    #[test]
    fn faces_point_outwards() {
        // The painted outside faces away from the body's middle (all but a little: the
        // mirrors' and spoiler's sides facing in), and the inner faces are another colour.
        for chassis in &crate::catalogue::builtin().chassis {
            let (body, wheels) = (&chassis.body, chassis.wheels());
            let mesh = stock(chassis);
            let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("no colours");
            };
            let (mut out, mut all) = (0.0, 0.0);
            for (t, color) in positions(&mesh).chunks(3).zip(colors.chunks(3)) {
                if color[0] != [1.0; 4] {
                    continue;
                }
                let normal = (t[1] - t[0]).cross(t[2] - t[0]);
                let centroid = (t[0] + t[1] + t[2]) / 3.0;
                // Away from the middle of the section it's in, but for the ends.
                let x = body.x(centroid.z, &wheels);
                let top = match body.greenhouse() {
                    Some((start, end)) if (start..end).contains(&x) => height(&body.cabin, x),
                    _ => body.deck_height(x),
                };
                let middle = (body.floor + top) / 2.0;
                let from = Vec3::new(
                    centroid.x / body.half_width(x),
                    (centroid.y - middle) / (top - body.floor),
                    0.0,
                );
                let area = normal.length();
                all += area;
                if normal.dot(from) >= 0.0 {
                    out += area;
                }
            }
            assert!(out > 0.93 * all, "{}: {out} of {all}", chassis.name);
        }
    }

    #[test]
    fn every_piece_has_its_own_faces() {
        // Each piece taken off takes triangles with it (rear doors only on a four-door,
        // which has them in the catalogue), and a piece in another colour changes only
        // its own faces' colours.
        let catalogue = crate::catalogue::builtin();
        for chassis in &catalogue.chassis {
            let four_door = (catalogue.defs.iter()).any(|def| {
                def.kind == crate::items::Kind::Body(Panel::RearDoor)
                    && crate::items::chassis_for(&catalogue, def)
                        .is_some_and(|c| catalogue.chassis[c].name == chassis.name)
            });
            let red = [0.8, 0.1, 0.1];
            let mut full = Dress::stock([0.5; 3])
                .with(Panel::FrontLip, red)
                .with(Panel::SideSkirt, red)
                .with(Panel::RearSpoiler, red)
                .with(Panel::Diffuser, red);
            // A formula car's rear spoiler is only ever a wing.
            full.wing = chassis.body.open_wheels;
            let count = |dress: &Dress| positions(&mesh(chassis, dress)).len() / 3;
            let all = count(&full);
            // A formula car has no doors, fenders, lid, skirts or rear bumper.
            let absent = |panel| {
                chassis.body.open_wheels
                    && matches!(
                        panel,
                        Panel::Fender
                            | Panel::Door
                            | Panel::Hatch
                            | Panel::RearBumper
                            | Panel::SideSkirt
                    )
            };
            for panel in Panel::ALL {
                let fewer = count(&full.clone().without(panel));
                let none = panel.by_figures() || absent(panel);
                if (panel == Panel::RearDoor && !four_door) || none {
                    assert_eq!(fewer, all, "{}", chassis.name);
                } else {
                    assert!(fewer < all, "{} {panel:?}: {fewer} of {all}", chassis.name);
                }
            }
            let mut green = full.clone();
            for piece in &mut green.pieces {
                if piece.0 == Panel::Bonnet {
                    piece.2 = [0.1, 0.8, 0.1];
                }
            }
            assert_eq!(count(&green), all);
            assert_ne!(green.key(), full.key());
        }
    }

    /// Widebody fenders and welded rear flares are drawn by the model's pieces: each side's arch
    /// stands further out, the fender's only while a fender is fitted there. Every car has them but
    /// those named, which are drawn as they were.
    #[test]
    fn widebody_pieces_are_drawn_where_a_model_has_them() {
        for chassis in &crate::catalogue::builtin().chassis {
            let plain = Dress::stock([0.5; 3]);
            let mut wide = plain.clone();
            (wide.wide, wide.flares) = ([true; 2], Some([0.5; 3]));
            assert_ne!(wide.key(), plain.key());
            if chassis.body.open_wheels {
                continue;
            }
            // How far out the body reaches at an axle (0 front) on a side (-1 left),
            // below the mirrors (the arches' lips: the Shrike's stand high).
            let reach = |dress: &Dress, axle: usize, side: f32| {
                let z = (axle as f32 - 0.5) * chassis.wheelbase;
                (positions(&mesh(chassis, dress)).iter())
                    .filter(|p| (p.z - z).abs() < 0.1 && p.y < 0.8)
                    .map(|p| p.x * side)
                    .fold(0.0, f32::max)
            };
            let pieces = |of: &dyn Fn(model::Part) -> bool| {
                let model = model::Model::get(chassis.body.model).unwrap();
                model.pieces.iter().filter(|p| of(p.part)).count()
            };
            let has = [
                pieces(&|p| matches!(p, model::Part::Panel(Panel::Fender, _, true))),
                pieces(&|p| matches!(p, model::Part::Flare(_))),
            ];
            let without = ["Merrow", "Linnet", "Pipit"].contains(&chassis.name.as_str());
            assert_eq!(
                has,
                if without { [0; 2] } else { [2; 2] },
                "{}",
                chassis.name
            );
            if without {
                assert_eq!(
                    positions(&mesh(chassis, &wide)),
                    positions(&mesh(chassis, &plain)),
                    "{}",
                    chassis.name
                );
                continue;
            }
            for axle in 0..2 {
                for side in [-1.0, 1.0] {
                    let (was, now) = (reach(&plain, axle, side), reach(&wide, axle, side));
                    assert!(now > was + 0.03, "axle {axle}: {now} for {was}");
                }
            }
            // One widebody fender, on the left; none where the fender is off.
            let mut left = plain.clone();
            left.wide = [true, false];
            assert!(reach(&left, 0, -1.0) > reach(&plain, 0, -1.0) + 0.03);
            assert_eq!(reach(&left, 0, 1.0), reach(&plain, 0, 1.0));
            assert_eq!(reach(&left, 1, -1.0), reach(&plain, 1, -1.0));
            let off = wide.clone().without(Panel::Fender);
            assert!(reach(&off, 0, 1.0) < reach(&plain, 0, 1.0));
            assert!(reach(&off, 1, 1.0) > reach(&plain, 1, 1.0) + 0.03);
        }
    }

    /// A hot version's bumpers are drawn in the plain ones' place, each on its own, for every car
    /// the catalogue has one for; the other models draw the car as it was.
    #[test]
    fn a_hot_versions_bumpers_are_drawn_where_a_model_has_them() {
        let catalogue = crate::catalogue::builtin();
        for chassis in &catalogue.chassis {
            let family = format!("{}.", chassis.name.to_lowercase());
            let plain = Dress::stock([0.5; 3]);
            let shape = |dress: &Dress| positions(&mesh(chassis, dress));
            for (at, panel) in [Panel::FrontBumper, Panel::RearBumper]
                .into_iter()
                .enumerate()
            {
                let mut sport = plain.clone();
                sport.sport[at] = true;
                assert_ne!(sport.key(), plain.key());
                let own = shape(&sport) != shape(&plain);
                let sold = (catalogue.defs.iter()).any(|part| {
                    part.sport
                        && part.kind == crate::items::Kind::Body(panel)
                        && part.mounts.iter().any(|mount| mount.starts_with(&family))
                });
                assert_eq!(own, sold, "{} {panel:?}", chassis.name);
                // Taken off, there's nothing of either.
                let off = |dress: Dress| shape(&dress.without(panel));
                assert_eq!(off(sport), off(plain.clone()), "{} {panel:?}", chassis.name);
            }
        }
    }

    #[test]
    fn the_shell_is_open_where_a_piece_is_missing() {
        // Without the bonnet, a ray straight down onto the bay hits the inside (the
        // floor's carpet side or a well) under the deck instead of the bonnet (a formula
        // car's engine cover, over the engine behind the driver).
        for chassis in &crate::catalogue::builtin().chassis {
            let (body, wheels) = (&chassis.body, chassis.wheels());
            let x = if body.open_wheels {
                body.front_overhang + chassis.bay.engine_at
            } else {
                body.front_overhang - 0.2
            };
            let highest =
                |dress: &Dress| highest(&positions(&mesh(chassis, dress)), 0.0, body.z(x, &wheels));
            let stock = Dress::stock([0.5; 3]);
            let on = highest(&stock);
            let off = highest(&stock.clone().without(Panel::Bonnet));
            assert!(
                (on - body.deck_height(x)).abs() < 0.05,
                "{}: {on}",
                chassis.name
            );
            assert!(off < on - 0.2, "{}: {off} under {on}", chassis.name);
        }
    }

    /// The floor between the wheels is the shell's: it's there with the front bumper off too.
    #[test]
    fn the_floor_stays_without_the_front_bumper() {
        for chassis in &crate::catalogue::builtin().chassis {
            let (body, wheels) = (&chassis.body, chassis.wheels());
            let stock = Dress::stock([0.5; 3]);
            let upside_down = |dress: &Dress| -> Vec<Vec3> {
                (positions(&mesh(chassis, dress)).iter())
                    .map(|p| Vec3::new(p.x, -p.y, p.z))
                    .collect()
            };
            let on = upside_down(&stock);
            let off = upside_down(&stock.clone().without(Panel::FrontBumper));
            for along in [0.05, 0.3, 0.6, 0.9] {
                let x = body.front_overhang + along * chassis.wheelbase;
                let floor = |p: &[Vec3]| -highest(p, 0.02, body.z(x, &wheels));
                let (on, off) = (floor(&on), floor(&off));
                assert!(on < 0.4, "{}: a floor at {on} m", chassis.name);
                assert!((on - off).abs() < 1e-3, "{}: {off} at {x}", chassis.name);
            }
        }
    }

    /// The highest point of the triangles of `p` over (`across`, `z`) (f32::MIN: none).
    fn highest(p: &[Vec3], across: f32, z: f32) -> f32 {
        let mut best = f32::MIN;
        for t in p.chunks(3) {
            let (a, b, c) = (t[0], t[1], t[2]);
            // Barycentric test in the x-z plane.
            let d = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z);
            if d.abs() < 1e-9 {
                continue;
            }
            let u = ((across - a.x) * (c.z - a.z) - (c.x - a.x) * (z - a.z)) / d;
            let v = ((b.x - a.x) * (z - a.z) - (across - a.x) * (b.z - a.z)) / d;
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                best = best.max(a.y + u * (b.y - a.y) + v * (c.y - a.y));
            }
        }
        best
    }

    #[test]
    fn models_follow_their_outlines() {
        // A model's bonnet and roof (an open car's rear deck) are where the outlines say
        // (the engine's room under the bonnet, the eyes under the roof and the collision
        // box go by those), and its sides as wide.
        for chassis in &crate::catalogue::builtin().chassis {
            let (body, wheels) = (&chassis.body, chassis.wheels());
            let p = positions(&stock(chassis));
            let name = &chassis.name;
            let (start, end) = body.cockpit().expect("a model with a roof or a cockpit");
            let deck_at = |x: f32, what: &str| {
                let top = highest(&p, 0.0, body.z(x, &wheels));
                let deck = body.deck_height(x);
                assert!(
                    (top - deck).abs() < 0.04,
                    "{name}: {what} {top} at {x}, not {deck}"
                );
            };
            for k in 1..10 {
                deck_at(
                    body.bumpers[0] + (start - body.bumpers[0]) * k as f32 / 10.0,
                    "bonnet",
                );
                if body.greenhouse().is_none() {
                    // Not right behind the cockpit, where a hoop may stand over the deck.
                    let tail = body.length - body.bumpers[1];
                    if k > 1 {
                        deck_at(end + (tail - end) * k as f32 / 10.0, "rear deck");
                    }
                    continue;
                }
                let roof_x = start + (end - start) * k as f32 / 10.0;
                let roof = height(&body.cabin, roof_x);
                let top = highest(&p, 0.0, body.z(roof_x, &wheels));
                assert!(
                    (top - roof).abs() < 0.04,
                    "{name}: roof {top} at {roof_x}, not {roof}"
                );
            }
            for k in 1..10 {
                let x = body.length * k as f32 / 10.0;
                let z = body.z(x, &wheels);
                // The widest point of the section through the triangles at x, under the
                // deck (not the mirrors).
                let mut side = 0.0f32;
                for t in p.chunks(3) {
                    for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                        if (a.z - z) * (b.z - z) > 0.0 || a.z == b.z {
                            continue;
                        }
                        let cut = a.lerp(b, (z - a.z) / (b.z - a.z));
                        if cut.y < body.deck_height(x) {
                            side = side.max(cut.x);
                        }
                    }
                }
                let half = body.half_width(x);
                assert!(
                    (side - half).abs() < 0.04,
                    "{name}: {side} wide at {x}, not {half}"
                );
            }
        }
    }
}
