//! Collision boxes, and contacts between them and with the ground, resolved with impulses.
//!
//! A car's body is one box. Houses, tree trunks, fences, bridge parapets, foot bridges'
//! piers and the edge barricades (`obstacles.rs`) are boxes standing upright, kept in a
//! uniform grid so a car only tests the few near it. Boxes collide by the separating axis
//! test; the same contact works between two cars, each moving by half.

use crate::maths;
use bevy::prelude::*;

use super::rigid_body::RigidBody;

/// A box with its centre, its axes (unit, perpendicular) and half its extent along each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obb {
    pub center: Vec3,
    pub axes: [Vec3; 3],
    pub half: Vec3,
}

/// Where two things touch: the point, the direction that pushes the first out of the
/// second (unit), and how far they overlap along it (m).
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub point: Vec3,
    pub normal: Vec3,
    pub depth: f32,
}

/// How surfaces slide and bounce on each other.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub friction: f32,
    pub restitution: f32,
}

/// The body scraping over the ground.
pub const GROUND: Surface = Surface {
    friction: 0.6,
    restitution: 0.1,
};
/// Against walls and trunks, and other cars.
pub const OBSTACLE: Surface = Surface {
    friction: 0.3,
    restitution: 0.15,
};

/// Share of an overlap pushed out per step, and the overlap left alone so resting contacts
/// don't jitter (m).
const CORRECTION: f32 = 0.4;
const SLOP: f32 = 0.005;
/// Approach speed below which nothing bounces (m/s).
const BOUNCE_SPEED: f32 = 1.0;
/// Rounds of impulses over a set of contacts.
const ITERATIONS: usize = 6;

/// Safety nets for chaotic crashes (`resolve`; they never act in driving, jumps, kerbs or
/// slow rollovers: `crashes.rs`'s `caps_never_act_in_driving`):
/// - a contact's change of a body's centre of mass speed (m/s) that counts as a hard hit;
/// - the spin a body is held under after one (rad/s: two turns a second; a car tumbling
///   at speed turns once or twice);
/// - how long that lasts once it's back on its wheels with its body touching nothing (s;
///   in the air or touching, it stays);
/// - the energy a contact may make before its change is scaled back (J, and a share of
///   what the bodies had): rounding stays under it.
pub const HARD_HIT: f32 = 8.0;
pub const MAX_SPIN: f32 = 12.5;
pub const WRECK_HOLD: f32 = 1.0;
const ROUNDING: (f32, f32) = (1.0, 1e-5);

impl Obb {
    /// An upright box: `footprint` centre and length axis in the xz plane, half its length
    /// and width, from `bottom` to `top`.
    pub fn upright(
        center: Vec2,
        axis: Vec2,
        half_length: f32,
        half_width: f32,
        bottom: f32,
        top: f32,
    ) -> Self {
        let axis = axis.normalize_or(Vec2::X);
        Self {
            center: Vec3::new(center.x, (bottom + top) / 2.0, center.y),
            axes: [
                Vec3::new(axis.x, 0.0, axis.y),
                Vec3::Y,
                Vec3::new(-axis.y, 0.0, axis.x),
            ],
            half: Vec3::new(half_length, (top - bottom) / 2.0, half_width),
        }
    }

    /// This box (given in a body's frame) where the body is now.
    pub fn placed(&self, position: Vec3, rotation: Quat) -> Self {
        Self {
            center: position + rotation * self.center,
            axes: self.axes.map(|axis| rotation * axis),
            half: self.half,
        }
    }

    /// Radius of the sphere around it.
    pub fn radius(&self) -> f32 {
        self.half.length()
    }

    /// The twelve edges, as pairs of corners.
    pub fn edges(&self) -> impl Iterator<Item = [Vec3; 2]> {
        let corners = self.corners();
        (0..8).flat_map(move |i| {
            [1, 2, 4]
                .into_iter()
                .filter(move |bit| i & bit == 0)
                .map(move |bit| [corners[i], corners[i | bit]])
        })
    }

    /// The eight corners.
    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let sign = |bit: usize| if i & bit == 0 { -1.0 } else { 1.0 };
            self.center
                + self.axes[0] * sign(1) * self.half.x
                + self.axes[1] * sign(2) * self.half.y
                + self.axes[2] * sign(4) * self.half.z
        })
    }

    /// Points to test against the ground: the corners, the middles of the edges, and the
    /// middle of each face, so a bump or a crest under the floor counts too.
    pub fn surface_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        (0..27).filter(|&i| i != 13).map(move |i| {
            let s = |k: usize| ((i / k) % 3) as f32 - 1.0;
            self.center
                + self.axes[0] * s(1) * self.half.x
                + self.axes[1] * s(3) * self.half.y
                + self.axes[2] * s(9) * self.half.z
        })
    }

    /// The point of the box closest to `p`.
    pub fn closest(&self, p: Vec3) -> Vec3 {
        let d = p - self.center;
        let mut out = self.center;
        for (axis, half) in self.axes.iter().zip(self.half.to_array()) {
            out += *axis * d.dot(*axis).clamp(-half, half);
        }
        out
    }

    /// Half the box's extent along `axis` (unit).
    fn reach(&self, axis: Vec3) -> f32 {
        (0..3)
            .map(|i| self.half[i] * self.axes[i].dot(axis).abs())
            .sum()
    }

    /// How this box overlaps `other`, if it does: the contact pushes this one out. Boxes
    /// whose spheres (`radius`) don't meet are let go at once.
    pub fn contact(&self, other: &Obb) -> Option<Contact> {
        let between = self.center - other.center;
        let reach = self.radius() + other.radius();
        if between.length_squared() > reach * reach {
            return None;
        }
        // The best axis so far: its score, overlap and normal.
        let mut best: Option<(f32, f32, Vec3)> = None;
        let mut test = |axis: Vec3, preference: f32| -> bool {
            let length = axis.length();
            if length < 1e-4 {
                return true;
            }
            let axis = axis / length;
            let overlap = self.reach(axis) + other.reach(axis) - between.dot(axis).abs();
            if overlap < 0.0 {
                return false;
            }
            // Edge axes must be clearly better than a face to win, which keeps the normal
            // from flipping between nearly equal ones.
            if best.is_none_or(|(score, _, _)| overlap * preference < score) {
                let normal = if between.dot(axis) < 0.0 { -axis } else { axis };
                best = Some((overlap * preference, overlap, normal));
            }
            true
        };
        for axis in self.axes.iter().chain(&other.axes) {
            if !test(*axis, 1.0) {
                return None;
            }
        }
        for a in &self.axes {
            for b in &other.axes {
                if !test(a.cross(*b), 1.05) {
                    return None;
                }
            }
        }
        let (_, depth, normal) = best?;
        // A point in the overlap: projecting back and forth between two convex shapes
        // closes in on where they meet.
        let mut point = (self.center + other.center) / 2.0;
        for _ in 0..4 {
            point = self.closest(other.closest(point));
        }
        Some(Contact {
            point,
            normal,
            depth,
        })
    }
}

/// Where the ground pushes on the box: the test points below it. `ground` gives the
/// ground's height and normal under a point, for something at that point.
pub fn ground_contacts(shape: &Obb, ground: impl Fn(Vec3) -> (f32, Vec3), out: &mut Vec<Contact>) {
    let lowest = shape.center.y - shape.reach(Vec3::Y);
    let (height, _) = ground(shape.center.with_y(lowest));
    // Well clear of the ground under its middle: nothing can touch (slopes aside).
    if lowest > height + shape.radius() {
        return;
    }
    for point in shape.surface_points() {
        let (height, normal) = ground(point);
        let depth = (height - point.y) * normal.y;
        if depth > 0.0 {
            out.push(Contact {
                point,
                normal,
                depth,
            });
        }
    }
}

/// One contact during a round of impulses.
struct Pending {
    contact: Contact,
    /// Normal speed it should part at (m/s), and the impulses so far along the normal and
    /// sideways.
    target: f32,
    normal_impulse: f32,
    friction_impulse: Vec3,
    /// How fast the overlap is pushed out (m/s), and the push's impulse so far.
    push: f32,
    push_impulse: f32,
}

/// Resolves `contacts` between `body` and something that doesn't move (the ground, a
/// house), or `other` body, whose contacts point out of `other` into `body`. Gives the
/// impulse it took along the normals (N·s).
///
/// The velocities change by what stops the bodies meeting (and bounces them, on the
/// approach only); what overlaps is pushed out by moving them, not by speeding them apart
/// (a push left as speed made energy: up to 2 m/s every step at each deep contact, in a
/// car wedged between others or rammed into a house).
///
/// Safety nets (`HARD_HIT` and on): should the impulses still make energy, their change is
/// scaled back to none made; a hard hit holds the body's spin (`RigidBody::wreck`).
pub fn resolve(
    body: &mut RigidBody,
    mut other: Option<&mut RigidBody>,
    contacts: &[Contact],
    surface: Surface,
    dt: f32,
) -> f32 {
    if contacts.is_empty() {
        return 0.0;
    }
    let energy = |body: &RigidBody, other: &Option<&mut RigidBody>| {
        body.kinetic_energy() + other.as_ref().map_or(0.0, |b| b.kinetic_energy())
    };
    let before = energy(body, &other);
    let was = Motion::of(body);
    let other_was = other.as_deref().map(Motion::of);
    thread_local! {
        /// The contacts being resolved, kept (a step allocates none once grown).
        static PENDING: std::cell::Cell<Vec<Pending>> = std::cell::Cell::default();
    }
    let mut pending = PENDING.take();
    pending.clear();
    pending.extend(contacts.iter().map(|&contact| {
        let approach = relative(body, &other, contact.point).dot(contact.normal);
        let bounce = if approach < -BOUNCE_SPEED {
            -surface.restitution * approach
        } else {
            0.0
        };
        // Pushing out what overlaps, a share per step.
        let push = CORRECTION * (contact.depth - SLOP).max(0.0) / dt;
        Pending {
            contact,
            target: bounce,
            normal_impulse: 0.0,
            friction_impulse: Vec3::ZERO,
            push: push.min(2.0),
            push_impulse: 0.0,
        }
    }));
    for _ in 0..ITERATIONS {
        for p in &mut pending {
            let Contact { point, normal, .. } = p.contact;
            let v = relative(body, &other, point);
            // Along the normal: never pulling, in all.
            let wanted = (p.target - v.dot(normal)) / inverse_mass(body, &other, point, normal);
            let total = (p.normal_impulse + wanted).max(0.0);
            let impulse = total - p.normal_impulse;
            p.normal_impulse = total;
            apply(body, &mut other, normal * impulse, point);
            // Sideways: stopping the sliding, as far as friction reaches.
            let v = relative(body, &other, point);
            let slide = v - normal * v.dot(normal);
            let speed = slide.length();
            if speed > 1e-6 {
                let direction = slide / speed;
                let wanted = -direction * speed / inverse_mass(body, &other, point, direction);
                let limit = surface.friction * p.normal_impulse;
                let total = (p.friction_impulse + wanted).clamp_length_max(limit);
                let impulse = total - p.friction_impulse;
                p.friction_impulse = total;
                apply(body, &mut other, impulse, point);
            }
        }
    }
    // Never more energy than before (beyond rounding): the change scaled back to where
    // it makes none. The energy is quadratic in the share s of the change kept,
    // E(s) = E(0) + a s + b s², so none is made at s = -a / b (or nowhere past 0 if a ≥ 0).
    let mut kept = 1.0;
    if energy(body, &other) > before + ROUNDING.0.max(ROUNDING.1 * before) {
        let now = Motion::of(body);
        let other_now = other.as_deref().map(Motion::of);
        let (mut a, mut b) = was.terms(&now, body);
        if let (Some(o), Some(was), Some(now)) = (other.as_deref(), &other_was, &other_now) {
            let (oa, ob) = was.terms(now, o);
            (a, b) = (a + oa, b + ob);
        }
        kept = if a < 0.0 && b > 0.0 {
            (-a / b).min(1.0)
        } else {
            0.0
        };
        was.blend(&now, kept, body);
        if let (Some(o), Some(was), Some(now)) = (other.as_deref_mut(), &other_was, &other_now) {
            was.blend(now, kept, o);
        }
        #[cfg(test)]
        log::count(|caps| caps.energy += 1);
    }
    // A hard hit: the spin is held from now on (and at once).
    for (body, was) in [
        (Some(&mut *body), Some(&was)),
        (other.as_deref_mut(), other_was.as_ref()),
    ] {
        let (Some(body), Some(was)) = (body, was) else {
            continue;
        };
        if (Motion::of(body).center - was.center).length() > HARD_HIT {
            body.wreck = WRECK_HOLD;
            #[cfg(test)]
            log::count(|caps| caps.hard_hits += 1);
        }
        hold_spin(body);
    }
    // The push: the same along the normals on still copies of the bodies, whose speeds
    // then move the bodies for the step.
    if pending.iter().any(|p| p.push > 0.0) {
        let still = |b: &RigidBody| {
            let mut b = b.clone();
            (b.velocity, b.angular_velocity) = (Vec3::ZERO, Vec3::ZERO);
            b
        };
        let mut pushed = still(body);
        let mut pushed_other = other.as_deref().map(still);
        for _ in 0..ITERATIONS {
            for p in &mut pending {
                let Contact { point, normal, .. } = p.contact;
                let mut others = pushed_other.as_mut();
                let v = relative(&pushed, &others, point).dot(normal);
                let wanted = (p.push - v) / inverse_mass(&pushed, &others, point, normal);
                let total = (p.push_impulse + wanted).max(0.0);
                let impulse = total - p.push_impulse;
                p.push_impulse = total;
                apply(&mut pushed, &mut others, normal * impulse, point);
            }
        }
        nudge(body, &mut pushed, dt);
        if let (Some(other), Some(pushed)) = (other.as_mut(), pushed_other.as_mut()) {
            nudge(other, pushed, dt);
        }
    }
    #[cfg(test)]
    log::record(before, energy(body, &other), contacts);
    let impulse = kept * pending.iter().map(|p| p.normal_impulse).sum::<f32>();
    PENDING.set(pending);
    impulse
}

/// Holds `body`'s spin under `MAX_SPIN` while it's a wreck (see `RigidBody::wreck`).
pub fn hold_spin(body: &mut RigidBody) {
    if body.wreck > 0.0 && body.hold_spin(MAX_SPIN) {
        #[cfg(test)]
        log::count(|caps| caps.spin += 1);
    }
}

/// A body's motion for weighing a contact's change: its centre of mass's velocity and
/// its spin in its own axes, and its velocities as they were.
struct Motion {
    center: Vec3,
    spin: Vec3,
    velocity: Vec3,
    angular_velocity: Vec3,
}

impl Motion {
    fn of(body: &RigidBody) -> Self {
        Self {
            center: body.velocity_at(body.center_of_mass()),
            spin: body.rotation.inverse() * body.angular_velocity,
            velocity: body.velocity,
            angular_velocity: body.angular_velocity,
        }
    }

    /// The terms a and b of the energy with a share s of the change to `now` kept:
    /// E(s) = E(0) + a s + b s².
    fn terms(&self, now: &Motion, body: &RigidBody) -> (f32, f32) {
        let (dv, dw) = (now.center - self.center, now.spin - self.spin);
        (
            body.mass * self.center.dot(dv) + (body.inertia * self.spin * dw).element_sum(),
            0.5 * (body.mass * dv.length_squared() + (body.inertia * dw * dw).element_sum()),
        )
    }

    /// `body` with a share `kept` of the change from this to `now`.
    fn blend(&self, now: &Motion, kept: f32, body: &mut RigidBody) {
        body.velocity = self.velocity.lerp(now.velocity, kept);
        body.angular_velocity = self.angular_velocity.lerp(now.angular_velocity, kept);
    }
}

/// What each `resolve` on this thread did, for tests looking for energy a contact made.
#[cfg(test)]
pub mod log {
    use std::cell::RefCell;

    use super::Contact;

    /// One `resolve`: the kinetic energy before and after (J), its contacts' count and
    /// their deepest overlap (m).
    #[derive(Clone, Copy, Debug)]
    pub struct Resolved {
        pub before: f32,
        pub after: f32,
        pub contacts: usize,
        pub depth: f32,
    }

    /// How often each safety net acted on this thread since `start`: the energy scaled
    /// back, a hard hit, the spin held.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Caps {
        pub energy: u32,
        pub hard_hits: u32,
        pub spin: u32,
    }

    thread_local! {
        static LOG: RefCell<Option<Vec<Resolved>>> = const { RefCell::new(None) };
        static CAPS: RefCell<Caps> = RefCell::new(Caps::default());
    }

    /// The safety nets' counts since `start`.
    pub fn caps() -> Caps {
        CAPS.with(|caps| *caps.borrow())
    }

    pub(super) fn count(change: impl FnOnce(&mut Caps)) {
        CAPS.with(|caps| change(&mut caps.borrow_mut()));
    }

    /// Starts logging on this thread (dropping what was logged).
    pub fn start() {
        LOG.with(|log| *log.borrow_mut() = Some(Vec::new()));
        CAPS.with(|caps| *caps.borrow_mut() = Caps::default());
    }

    /// What was logged since `start` or the last `take`.
    pub fn take() -> Vec<Resolved> {
        LOG.with(|log| {
            log.borrow_mut()
                .as_mut()
                .map(std::mem::take)
                .unwrap_or_default()
        })
    }

    pub(super) fn record(before: f32, after: f32, contacts: &[Contact]) {
        LOG.with(|log| {
            if let Some(log) = log.borrow_mut().as_mut() {
                log.push(Resolved {
                    before,
                    after,
                    contacts: contacts.len(),
                    depth: contacts.iter().map(|c| c.depth).fold(0.0, f32::max),
                });
            }
        });
    }
}

/// How fast `a` moves at `p` relative to `b` (or to the world).
fn relative(a: &RigidBody, b: &Option<&mut RigidBody>, p: Vec3) -> Vec3 {
    a.velocity_at(p) - b.as_ref().map_or(Vec3::ZERO, |b| b.velocity_at(p))
}

/// Moves `body` as far as its still copy `pushed` was pushed to move in `dt`, its
/// motion turned with it (the same spin about its own axes, its centre of mass as fast:
/// the push makes no energy).
fn nudge(body: &mut RigidBody, pushed: &mut RigidBody, dt: f32) {
    let center = body.velocity_at(body.center_of_mass());
    pushed.integrate_position(dt);
    let turn = pushed.rotation * body.rotation.inverse();
    body.position = pushed.position;
    body.rotation = pushed.rotation;
    body.angular_velocity = turn * body.angular_velocity;
    body.velocity = center - body.angular_velocity.cross(body.rotation * body.center);
}

/// How much an impulse along `n` at `point` changes how fast the two bodies part there.
fn inverse_mass(body: &RigidBody, other: &Option<&mut RigidBody>, point: Vec3, n: Vec3) -> f32 {
    body.inverse_mass_at(point, n) + other.as_ref().map_or(0.0, |b| b.inverse_mass_at(point, n))
}

fn apply(body: &mut RigidBody, other: &mut Option<&mut RigidBody>, impulse: Vec3, point: Vec3) {
    body.apply_impulse(impulse, point);
    if let Some(other) = other {
        other.apply_impulse(-impulse, point);
    }
}

/// A box standing upright, stored compactly (there are hundreds of thousands of trees):
/// its middle in the xz plane, half its extent along its length and across, its bottom
/// and top, and the angle of its length from the x axis about y.
#[derive(Clone, Copy, Debug)]
pub struct Upright {
    pub center: Vec2,
    pub half: Vec2,
    pub bottom: f32,
    pub top: f32,
    pub angle: f32,
}

impl Upright {
    pub fn obb(&self) -> Obb {
        let axis = Vec2::from_angle(self.angle);
        Obb::upright(
            self.center,
            axis,
            self.half.x,
            self.half.y,
            self.bottom,
            self.top,
        )
    }

    /// Lower and upper corners of its shadow on the xz plane.
    fn extent(&self) -> (Vec2, Vec2) {
        let (sin, cos) = maths::sin_cos(self.angle);
        let reach = Vec2::new(
            self.half.x * cos.abs() + self.half.y * sin.abs(),
            self.half.x * sin.abs() + self.half.y * cos.abs(),
        );
        (self.center - reach, self.center + reach)
    }

    /// Radius of the sphere around it, and that sphere's centre.
    fn sphere(&self) -> (Vec3, f32) {
        let height = (self.top - self.bottom) / 2.0;
        let center = Vec3::new(self.center.x, self.bottom + height, self.center.y);
        (center, self.half.extend(height).length())
    }
}

/// A box's place in the whole map's order of obstacles (`obstacles::build`'s): what made
/// it, which of those, which of its boxes (`obstacles::Key`).
pub type Key = (u8, u32, u32);

/// Things that don't move, in a uniform grid over the xz plane: each cell lists the boxes
/// reaching into it (`new`: the races' barriers, the parked cars, the tests' walls). A
/// map's are tiles (`tiled`): a grid per group of chunks, its boxes keyed by their place in
/// the whole map's order, so a group coming or going changes only its own (a made-up map's
/// all in one, `obstacles::build`).
#[derive(Clone, Default)]
pub struct Obstacles {
    /// Shared by clones (as the terrain's lists are), so a terrain's clone is cheap.
    pub boxes: crate::terrain::Shared<Upright>,
    origin: Vec2,
    cell: f32,
    columns: usize,
    rows: usize,
    /// Where each cell's list starts in `items` (one more than there are cells).
    starts: crate::terrain::Shared<u32>,
    items: crate::terrain::Shared<u32>,
    /// The parked cars' boxes (`traffic::parked`) in a small grid of their own over them
    /// (`PARKED_CELL`): changing them leaves the rest as it is. `near` gives the map's
    /// first, then theirs, each in their order.
    parked: Option<std::sync::Arc<Obstacles>>,
    /// A streamed map's tiles (then the grid above has no boxes); `near` gives their boxes
    /// in the order of their keys, each once (a box two groups carry is in both).
    tiles: std::sync::Arc<Vec<std::sync::Arc<Tile>>>,
}

/// A key packed into a word, in the same order: what made it (8 bits), which of those (32),
/// which of its boxes (24; a thing has never so many).
fn pack((kind, which, k): Key) -> u64 {
    u64::from(kind) << 56 | u64::from(which) << 24 | u64::from(k.min((1 << 24) - 1))
}

fn unpack(key: u64) -> Key {
    (
        (key >> 56) as u8,
        (key >> 24) as u32,
        (key & ((1 << 24) - 1)) as u32,
    )
}

/// A grid of its own over some boxes, each with its key (ascending), and their extent.
pub struct Tile {
    /// (Packed, `pack`: in the same order.)
    keys: Vec<u64>,
    grid: Obstacles,
    lo: Vec2,
    hi: Vec2,
}

impl Default for Tile {
    fn default() -> Self {
        Self::new(Vec::new(), 1.0)
    }
}

impl Tile {
    /// The tile of `boxes` (their keys ascending, each once) in cells of `cell` metres.
    pub fn new(boxes: Vec<(Key, Upright)>, cell: f32) -> Self {
        let (keys, boxes): (Vec<u64>, Vec<Upright>) =
            boxes.into_iter().map(|(key, b)| (pack(key), b)).unzip();
        debug_assert!(keys.windows(2).all(|w| w[0] < w[1]));
        let grid = Obstacles::new(boxes, cell);
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for b in grid.boxes.iter() {
            let (a, c) = b.extent();
            (lo, hi) = (lo.min(a), hi.max(c));
        }
        Self { keys, grid, lo, hi }
    }

    /// Its boxes, with their keys.
    pub fn boxes(&self) -> impl Iterator<Item = (Key, &Upright)> {
        self.keys
            .iter()
            .map(|&k| unpack(k))
            .zip(self.grid.boxes.iter())
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// The heap it holds (bytes).
    #[cfg(test)]
    pub fn memory(&self) -> usize {
        let g = &self.grid;
        self.keys.capacity() * 8
            + (g.boxes.len() * size_of::<Upright>())
            + (g.starts.len() + g.items.len()) * 4
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Its parts as they are (to hand a tile made on another thread over as flat arrays:
    /// `scenery::worker`; `from_parts` takes them back, to the bit).
    pub fn parts(&self) -> TileParts {
        let g = &self.grid;
        TileParts {
            keys: self.keys.clone(),
            boxes: g.boxes.to_vec(),
            origin: g.origin,
            cell: g.cell,
            columns: g.columns as u32,
            rows: g.rows as u32,
            starts: g.starts.to_vec(),
            items: g.items.to_vec(),
            lo: self.lo,
            hi: self.hi,
        }
    }

    /// The tile `parts` gave (checked: a damaged one is an error, never a panic later).
    pub fn from_parts(p: TileParts) -> Result<Self, String> {
        let cells = (p.columns as usize).checked_mul(p.rows as usize);
        let fine = p.keys.len() == p.boxes.len()
            && p.keys.windows(2).all(|w| w[0] < w[1])
            && p.columns > 0
            && p.rows > 0
            && p.cell > 0.0
            && cells.is_some_and(|n| p.starts.len() == n + 1)
            && p.starts.first() == Some(&0)
            && p.starts.windows(2).all(|w| w[0] <= w[1])
            && p.starts
                .last()
                .is_some_and(|&n| n as usize == p.items.len())
            && p.items.iter().all(|&k| (k as usize) < p.boxes.len());
        if !fine {
            return Err("a damaged tile of obstacles".into());
        }
        Ok(Self {
            keys: p.keys,
            grid: Obstacles {
                boxes: p.boxes.into(),
                origin: p.origin,
                cell: p.cell,
                columns: p.columns as usize,
                rows: p.rows as usize,
                starts: p.starts.into(),
                items: p.items.into(),
                parked: None,
                tiles: Default::default(),
            },
            lo: p.lo,
            hi: p.hi,
        })
    }
}

/// A tile's parts (`Tile::parts`, `Tile::from_parts`): its packed keys, its grid's boxes,
/// cells and lists, its extent.
#[derive(Clone, Debug)]
pub struct TileParts {
    pub keys: Vec<u64>,
    pub boxes: Vec<Upright>,
    pub origin: Vec2,
    pub cell: f32,
    pub columns: u32,
    pub rows: u32,
    pub starts: Vec<u32>,
    pub items: Vec<u32>,
    pub lo: Vec2,
    pub hi: Vec2,
}

/// What `Obstacles::near` goes through: one grid's boxes by their places, or a tiled
/// grid's gathered.
enum Near<'a> {
    Grid(&'a Obstacles, std::vec::IntoIter<u32>),
    Tiles(std::vec::IntoIter<&'a Upright>),
}

impl<'a> Iterator for Near<'a> {
    type Item = &'a Upright;

    #[inline]
    fn next(&mut self) -> Option<&'a Upright> {
        match self {
            Near::Grid(grid, places) => places.next().map(|k| &grid.boxes[k as usize]),
            Near::Tiles(boxes) => boxes.next(),
        }
    }
}

/// The parked cars' grid's cells (m): coarse, as they're few and far between (a cell
/// lists more of them, but `contacts` tests each exactly).
const PARKED_CELL: f32 = 32.0;

impl Obstacles {
    /// The boxes of the parked cars among them.
    pub fn parked(&self) -> &[Upright] {
        self.parked.as_ref().map_or(&[], |p| &p.boxes[..])
    }

    /// The same obstacles with `parked` as the parked cars' boxes in place of the ones
    /// it had (the rest shared, not built again).
    pub fn with_parked(&self, parked: Vec<Upright>) -> Self {
        let mut grid = self.clone();
        grid.parked =
            (!parked.is_empty()).then(|| std::sync::Arc::new(Self::new(parked, PARKED_CELL)));
        grid
    }

    /// These obstacles with `other`'s parked cars (a map's obstacles made anew keep them).
    pub fn keeping_parked(mut self, other: &Obstacles) -> Self {
        self.parked = other.parked.clone();
        self
    }

    /// The grid over `boxes`, in cells of `cell` metres.
    pub fn new(boxes: Vec<Upright>, cell: f32) -> Self {
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for b in &boxes {
            let (a, c) = b.extent();
            (lo, hi) = (lo.min(a), hi.max(c));
        }
        if boxes.is_empty() {
            (lo, hi) = (Vec2::ZERO, Vec2::ZERO);
        }
        let columns = ((hi.x - lo.x) / cell).floor() as usize + 1;
        let rows = ((hi.y - lo.y) / cell).floor() as usize + 1;
        let mut grid = Self {
            boxes: boxes.into(),
            origin: lo,
            cell,
            columns,
            rows,
            starts: Default::default(),
            items: Default::default(),
            parked: None,
            tiles: Default::default(),
        };
        // Count, then fill: one flat list, no list per cell.
        let mut counts = vec![0u32; columns * rows + 1];
        for b in &grid.boxes {
            grid.for_cells(b.extent(), |i| counts[i] += 1);
        }
        let mut start = 0;
        for count in &mut counts {
            (start, *count) = (start + *count, start);
        }
        let mut next = counts.clone();
        let mut items = vec![0; start as usize];
        for (k, b) in grid.boxes.iter().enumerate() {
            grid.for_cells(b.extent(), |i| {
                items[next[i] as usize] = k as u32;
                next[i] += 1;
            });
        }
        grid.items = items.into();
        grid.starts = counts.into();
        grid
    }

    fn for_cells(&self, (lo, hi): (Vec2, Vec2), mut each: impl FnMut(usize)) {
        let cell = |v: Vec2| {
            let c = ((v - self.origin) / self.cell).floor();
            (
                (c.x.max(0.0) as usize).min(self.columns - 1),
                (c.y.max(0.0) as usize).min(self.rows - 1),
            )
        };
        if self.boxes.is_empty() {
            return;
        }
        let ((x0, z0), (x1, z1)) = (cell(lo), cell(hi));
        for z in z0..=z1 {
            for x in x0..=x1 {
                each(z * self.columns + x);
            }
        }
    }

    /// The obstacles in the grid cells within `reach` of `center` (xz), each once: the
    /// map's, then the parked cars'.
    pub fn near(&self, center: Vec2, reach: f32) -> impl Iterator<Item = &Upright> {
        let parked = self.parked.as_deref().map(|p| p.near_own(center, reach));
        let own = if self.tiles.is_empty() {
            self.near_own(center, reach)
        } else {
            Near::Tiles(self.near_tiles(center, reach).into_iter())
        };
        own.chain(parked.into_iter().flatten())
    }

    /// `near`'s obstacles, in the same order, each handed to `each`: gathered in this
    /// thread's buffers (kept, so a car step allocates none once they've grown).
    pub fn each_near(&self, center: Vec2, reach: f32, mut each: impl FnMut(&Upright)) {
        /// A grid's places, and a tiled grid's keys, tiles and places.
        type Gathered = (Vec<u32>, Vec<(u64, u32, u32)>);
        thread_local! {
            static GATHERED: std::cell::Cell<Gathered> = std::cell::Cell::default();
        }
        let (mut seen, mut found) = GATHERED.take();
        if self.tiles.is_empty() {
            self.own_into(center, reach, &mut seen);
            seen.iter().for_each(|&k| each(&self.boxes[k as usize]));
        } else {
            self.tiles_into(center, reach, &mut seen, &mut found);
            for &(_, tile, k) in &found {
                each(&self.tiles[tile as usize].grid.boxes[k as usize]);
            }
        }
        if let Some(parked) = self.parked.as_deref() {
            parked.own_into(center, reach, &mut seen);
            seen.iter().for_each(|&k| each(&parked.boxes[k as usize]));
        }
        GATHERED.set((seen, found));
    }

    /// Those in this grid's own cells (not the parked cars').
    fn near_own(&self, center: Vec2, reach: f32) -> Near<'_> {
        let mut seen = Vec::new();
        self.own_into(center, reach, &mut seen);
        Near::Grid(self, seen.into_iter())
    }

    /// `near_own`'s places into `seen` (refilled).
    fn own_into(&self, center: Vec2, reach: f32, seen: &mut Vec<u32>) {
        seen.clear();
        self.for_cells((center - reach, center + reach), |i| {
            let range = self.starts[i] as usize..self.starts[i + 1] as usize;
            seen.extend_from_slice(&self.items[range]);
        });
        seen.sort_unstable();
        seen.dedup();
    }

    /// A tiled grid's (`tiled`): those near in each tile reaching there, in the order of
    /// their keys, each once.
    fn near_tiles(&self, center: Vec2, reach: f32) -> Vec<&Upright> {
        let mut found = Vec::new();
        self.tiles_into(center, reach, &mut Vec::new(), &mut found);
        (found.into_iter())
            .map(|(_, tile, k)| &self.tiles[tile as usize].grid.boxes[k as usize])
            .collect()
    }

    /// `near_tiles`' boxes into `found` (refilled) as their keys, tiles and places in the
    /// tile; `seen` is a tile's places on the way.
    fn tiles_into(
        &self,
        center: Vec2,
        reach: f32,
        seen: &mut Vec<u32>,
        found: &mut Vec<(u64, u32, u32)>,
    ) {
        let (lo, hi) = (center - reach, center + reach);
        found.clear();
        let mut tiles = 0;
        for (t, tile) in self.tiles.iter().enumerate() {
            if tile.is_empty() || tile.hi.cmplt(lo).any() || tile.lo.cmpgt(hi).any() {
                continue;
            }
            tiles += 1;
            seen.clear();
            tile.grid.for_cells((lo, hi), |i| {
                let range = tile.grid.starts[i] as usize..tile.grid.starts[i + 1] as usize;
                seen.extend_from_slice(&tile.grid.items[range]);
            });
            seen.sort_unstable();
            seen.dedup();
            found.extend(seen.iter().map(|&k| (tile.keys[k as usize], t as u32, k)));
        }
        if tiles > 1 {
            found.sort_unstable_by_key(|(key, ..)| *key);
            found.dedup_by_key(|(key, ..)| *key);
        }
    }

    /// A streamed map's obstacles: the tiles `tiles` together (a box in several, by its
    /// key, counts once).
    pub fn tiled(tiles: Vec<std::sync::Arc<Tile>>) -> Self {
        Self {
            tiles: std::sync::Arc::new(tiles),
            ..Self::new(Vec::new(), 1.0)
        }
    }

    /// Its tiles (none unless `tiled`).
    pub fn tiles(&self) -> &[std::sync::Arc<Tile>] {
        &self.tiles
    }

    /// A tiled grid's boxes (not the parked cars'), in the order of their keys, each once.
    pub fn keyed(&self) -> Vec<(Key, &Upright)> {
        let mut all: Vec<(Key, &Upright)> = self.tiles.iter().flat_map(|t| t.boxes()).collect();
        all.sort_unstable_by_key(|(key, _)| *key);
        all.dedup_by_key(|(key, _)| *key);
        all
    }

    /// How many boxes it has (of the map, not the parked cars; a tiled grid's as many as
    /// its tiles have, a box in two counted twice).
    pub fn len(&self) -> usize {
        self.boxes.len() + self.tiles.iter().map(|t| t.len()).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Contacts of `shape` with the obstacles near it (pushing `shape` out).
    pub fn contacts(&self, shape: &Obb, out: &mut Vec<Contact>) {
        let reach = shape.radius();
        self.each_near(shape.center.xz(), reach, |b| {
            let (center, radius) = b.sphere();
            if center.distance_squared(shape.center) > maths::powi(reach + radius, 2) {
                return;
            }
            out.extend(shape.contact(&b.obb()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(center: Vec3) -> Obb {
        Obb {
            center,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: Vec3::splat(0.5),
        }
    }

    #[test]
    fn boxes_overlap_along_the_shallowest_axis() {
        let a = cube(Vec3::new(0.9, 0.1, 0.0));
        let contact = a.contact(&cube(Vec3::ZERO)).unwrap();
        assert!((contact.depth - 0.1).abs() < 1e-5, "{contact:?}");
        assert!(contact.normal.abs_diff_eq(Vec3::X, 1e-5), "{contact:?}");
        assert!((contact.point.x - 0.45).abs() < 0.06, "{contact:?}");
        assert!(
            cube(Vec3::new(1.01, 0.0, 0.0))
                .contact(&cube(Vec3::ZERO))
                .is_none()
        );
        // Turned 45° about y, the corner reaches further.
        let turned = Obb {
            axes: [Vec3::X, Vec3::Y, Vec3::Z].map(|a| Quat::from_rotation_y(0.785) * a),
            ..cube(Vec3::new(1.1, 0.0, 0.0))
        };
        assert!(turned.contact(&cube(Vec3::ZERO)).is_some());
    }

    #[test]
    fn a_trunk_against_the_middle_of_a_face_is_found() {
        // A car-sized box, and a thin trunk poking into the middle of its front.
        let car = Obb {
            center: Vec3::new(0.0, 0.6, 0.0),
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: Vec3::new(0.9, 0.5, 2.2),
        };
        let trunk = Obb::upright(Vec2::new(0.0, -2.35), Vec2::X, 0.2, 0.2, 0.0, 8.0);
        let contact = car.contact(&trunk).unwrap();
        assert!(contact.normal.abs_diff_eq(Vec3::Z, 1e-4), "{contact:?}");
        assert!((contact.depth - 0.05).abs() < 1e-4, "{contact:?}");
        assert!(
            contact.point.x.abs() < 0.21 && (contact.point.z + 2.2).abs() < 0.1,
            "{contact:?}"
        );
    }

    #[test]
    fn the_grid_finds_what_is_near() {
        let upright = |x: f32, z: f32, length: f32, width: f32, angle: f32| Upright {
            center: Vec2::new(x, z),
            half: Vec2::new(length, width),
            bottom: 0.0,
            top: 6.0,
            angle,
        };
        let mut boxes: Vec<Upright> = (0..100)
            .map(|i| upright(i as f32 * 10.0, 0.0, 0.3, 0.3, 0.0))
            .collect();
        // One long house across many cells, and one turned a quarter.
        boxes.push(upright(500.0, 30.0, 200.0, 5.0, 0.0));
        boxes.push(upright(-50.0, 0.0, 30.0, 2.0, std::f32::consts::FRAC_PI_2));
        let obstacles = Obstacles::new(boxes, 8.0);
        let mut out = Vec::new();
        obstacles.contacts(&cube(Vec3::new(300.6, 1.0, 0.0)), &mut out);
        assert_eq!(out.len(), 1);
        out.clear();
        obstacles.contacts(&cube(Vec3::new(650.0, 1.0, 25.2)), &mut out);
        assert_eq!(out.len(), 1);
        out.clear();
        obstacles.contacts(&cube(Vec3::new(305.0, 1.0, 0.0)), &mut out);
        assert!(out.is_empty());
        obstacles.contacts(&cube(Vec3::new(-50.0, 1.0, 28.0)), &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn a_box_dropped_on_the_ground_comes_to_rest() {
        let mut body = RigidBody::new(
            Vec3::new(0.0, 2.0, 0.0),
            Quat::from_rotation_z(0.3),
            1000.0,
            Vec3::new(400.0, 500.0, 200.0),
        );
        let shape = Obb {
            center: Vec3::ZERO,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: Vec3::new(0.9, 0.6, 2.2),
        };
        let dt = 1.0 / 120.0;
        let mut contacts = Vec::new();
        for _ in 0..600 {
            body.add_force_at_center(Vec3::new(0.0, -9.81 * body.mass, 0.0));
            body.integrate_velocity(dt);
            contacts.clear();
            ground_contacts(
                &shape.placed(body.position, body.rotation),
                |_| (0.0, Vec3::Y),
                &mut contacts,
            );
            resolve(&mut body, None, &contacts, GROUND, dt);
            body.integrate_position(dt);
        }
        assert!(
            body.velocity.length() < 0.05 && body.angular_velocity.length() < 0.05,
            "{body:?}"
        );
        // Flat on its bottom, at its half height.
        assert!((body.position.y - 0.6).abs() < 0.03, "{}", body.position);
    }

    #[test]
    fn two_bodies_bounce_apart_keeping_their_momentum() {
        let inertia = Vec3::splat(300.0);
        let mut a = RigidBody::new(Vec3::new(-1.0, 0.0, 0.0), Quat::IDENTITY, 1000.0, inertia);
        let mut b = RigidBody::new(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY, 1500.0, inertia);
        a.velocity = Vec3::new(10.0, 0.0, 0.0);
        let shape = cube(Vec3::ZERO);
        let shape = Obb {
            half: Vec3::new(1.0, 0.5, 0.8),
            ..shape
        };
        let dt = 1.0 / 120.0;
        for _ in 0..120 {
            if let Some(contact) = shape
                .placed(a.position, a.rotation)
                .contact(&shape.placed(b.position, b.rotation))
            {
                resolve(&mut a, Some(&mut b), &[contact], OBSTACLE, dt);
            }
            a.integrate(dt);
            b.integrate(dt);
        }
        let momentum = a.velocity * a.mass + b.velocity * b.mass;
        assert!(
            momentum.abs_diff_eq(Vec3::new(10_000.0, 0.0, 0.0), 1.0),
            "{momentum}"
        );
        assert!(b.velocity.x > a.velocity.x, "{} {}", a.velocity, b.velocity);
        assert!(b.position.x - a.position.x > 1.99);
    }

    /// Should a contact still make energy (here a bounce faster than it came), its change
    /// is scaled back to none made: an elastic bounce.
    #[test]
    fn a_contact_making_energy_is_scaled_back() {
        let mut body = RigidBody::new(
            Vec3::new(0.0, 0.49, 0.0),
            Quat::IDENTITY,
            1000.0,
            Vec3::splat(300.0),
        );
        body.velocity = Vec3::new(0.0, -5.0, 0.0);
        let contacts = [Contact {
            point: Vec3::ZERO,
            normal: Vec3::Y,
            depth: 0.01,
        }];
        let springy = Surface {
            friction: 0.0,
            restitution: 1.5,
        };
        log::start();
        resolve(&mut body, None, &contacts, springy, 1.0 / 120.0);
        assert_eq!(log::caps().energy, 1);
        assert!((body.velocity.y - 5.0).abs() < 0.01, "{}", body.velocity);
        assert!(body.angular_velocity.length() < 1e-4);
    }
}
