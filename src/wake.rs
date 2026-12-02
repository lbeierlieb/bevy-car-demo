//! White water where cars wade (from `wading::Wade`): a bow wave piled up in front of
//! each wheel in the water, and a wake left on the surface behind the car that spreads
//! into a V and fades over a few seconds. Both grow with the speed and the depth. Local
//! and cosmetic like the spray: other cars' from their drawn place and speed.
//!
//! Cheap: one blended, unlit mesh rebuilt every frame (one draw) with a generated lacy
//! foam texture, of
//! - the V's arms: per leading wheel a ribbon on the water from a point left behind every
//!   so often, each point moving outward and slowing, the ribbon widening and fading;
//! - churned water: flat patches in the wheels' tracks and a ring of them thrown out by
//!   a splash going in (particles: `Graphics::particles`);
//! - per wading wheel a small arched strip, the bow wave.
//!
//! The simple water setting leaves the ribbons' points twice as far apart and fewer
//! patches. The mesh's entity sits at the camera so it's sorted after the water's chunks
//! (drawn over them), and just before the spray's.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::graphics::{Buildings as Detail, Graphics, Particles};
use crate::looks::Looks;
use crate::wading::{WET, Wade, wake};

/// The most churn patches at once, for each particle setting (low, high).
const MOST: [usize; 2] = [250, 700];
/// Patches a leading wheel leaves per metre at a full wake (low and the simple water
/// setting each halve it); the wheels behind, running in their trough, `TROUGH` of it.
const PER_METRE: f32 = 4.0;
const TROUGH: f32 = 0.4;
/// A ribbon gets a point every this far (m; simple water twice as far), and lives this
/// long (s).
const POINT_EVERY: f32 = 0.5;
const RIBBON_LIFE: f32 = 4.0;
/// How fast the wake spreads sideways, of the car's speed (the V's half angle is about
/// its arctangent) and at most (m/s); how quickly the water slows it (1/s).
const SPREAD: f32 = 0.35;
const MOST_SPREAD: f32 = 4.0;
const DRAG: f32 = 0.3;
/// A ribbon's width (m) as it's left, and what it spreads to at a full wake.
const RIBBON_WIDTH: (f32, f32) = (0.4, 2.4);
/// A patch lives this long (s), more or less a quarter.
const LIFE: f32 = 2.5;
/// Foam lies this far over the water (m).
const LIFT: f32 = 0.015;
/// The bow wave: how high it piles up at a full wake (m) and how far it reaches out in
/// front and to the sides (m), plus a little even when slow.
const BOW_HEIGHT: f32 = 0.3;
const BOW_REACH: f32 = 0.8;
/// The bow wave's arc in segments (simple water, detailed).
const BOW_SEGMENTS: [usize; 2] = [4, 8];
/// The foam's colour (linear).
const FOAM: [f32; 3] = [0.86, 0.9, 0.92];

pub struct WakePlugin;

impl Plugin for WakePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wakes>()
            .add_systems(Startup, setup)
            .add_systems(
                PostUpdate,
                (emit, fly, draw)
                    .chain()
                    .after(crate::wading::Wading)
                    .in_set(crate::name_tags::PlaceTags)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// A patch of churned water lying on the surface.
#[derive(Clone, Copy, Debug)]
struct Patch {
    position: Vec3,
    /// Over the water (m/s; y is 0).
    velocity: Vec3,
    age: f32,
    life: f32,
    /// Size (m) at the start and what it spreads to.
    size: (f32, f32),
    angle: f32,
    turn: f32,
    alpha: f32,
}

/// A point of a wake's arm, left behind by a wheel.
#[derive(Clone, Copy, Debug)]
struct Point {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    /// The wake's strength as it was left (0..1.5).
    strength: f32,
    /// How far along the ribbon (m), for the texture.
    along: f32,
}

/// One arm of a wake: its points, oldest first, while a wheel (`owner`: the car and the
/// corner) still leaves more.
#[derive(Clone, Debug, Default)]
struct Ribbon {
    owner: Option<(Entity, usize)>,
    points: Vec<Point>,
    /// Where the wheel leaving it is now (drawn as its newest end), and the way out.
    head: Option<Point>,
    /// How far the wheel has gone since the last point (m).
    since: f32,
}

/// A wheel's bow wave this frame.
#[derive(Clone, Copy, Debug)]
struct Bow {
    /// Where the tire meets the water's surface in front (world, at the surface).
    at: Vec3,
    /// The way it goes and across it (unit, level).
    ahead: Vec3,
    across: Vec3,
    /// Half the tire's width (m) and the wave's strength (0..1.5).
    half: f32,
    strength: f32,
}

#[derive(Resource, Default)]
struct Wakes {
    patches: Vec<Patch>,
    ribbons: Vec<Ribbon>,
    bows: Vec<Bow>,
    /// Per car and wheel, patches owed but not yet left (fractions carry over).
    owed: HashMap<Entity, [f32; 4]>,
    seed: u32,
}

impl Wakes {
    /// A number in 0..1 (xorshift).
    fn random(&mut self) -> f32 {
        let mut x = self.seed.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }

    fn signed(&mut self) -> f32 {
        self.random() * 2.0 - 1.0
    }

    /// The ribbon `owner` is leaving, a new one if it has none.
    fn ribbon(&mut self, owner: (Entity, usize)) -> &mut Ribbon {
        let found = self.ribbons.iter().position(|r| r.owner == Some(owner));
        let i = found.unwrap_or_else(|| {
            self.ribbons.push(Ribbon {
                owner: Some(owner),
                ..default()
            });
            self.ribbons.len() - 1
        });
        &mut self.ribbons[i]
    }
}

/// The foam's mesh entity.
#[derive(Component)]
struct Foam;

/// The texture: a round lacy patch on the left half, lace on the right that repeats
/// along (v) for the ribbons and the bow waves.
const TEXTURE: u32 = 64;

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut image = texture();
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    let material = StandardMaterial {
        base_color_texture: Some(images.add(image)),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        double_sided: true,
        ..default()
    };
    commands.spawn((
        Foam,
        Mesh3d(meshes.add(crate::spray::empty_mesh())),
        MeshMaterial3d(materials.add(material)),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

/// Value noise on a lattice of `cells`, wrapping.
fn noise(x: f32, y: f32, cells: u32) -> f32 {
    crate::spray::noise(x, y, cells)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Lace: thin bright strands of foam with holes between, in 0..1 (tiles over 0..1).
fn lace(u: f32, v: f32) -> f32 {
    let n = 0.5 * noise(u, v, 4) + 0.3 * noise(u + 0.37, v + 0.71, 8) + 0.2 * noise(u, v, 16);
    // Where the noise is near its middle: strands round the cells.
    let strands = 1.0 - ((n - 0.5).abs() / 0.12).min(1.0);
    let flecks = smooth(0.62, 0.75, noise(u + 0.13, v + 0.29, 16));
    (0.35 + 0.65 * strands.max(flecks)).clamp(0.0, 1.0)
}

fn texture() -> Image {
    let size = TEXTURE;
    let mut data = Vec::with_capacity((size * 2 * size * 4) as usize);
    for y in 0..size {
        for x in 0..size * 2 {
            let strip = x >= size;
            let u = ((x % size) as f32 + 0.5) / size as f32;
            let v = (y as f32 + 0.5) / size as f32;
            let alpha = if strip {
                lace(u, v)
            } else {
                let r = ((u - 0.5).hypot(v - 0.5) * 2.0).min(1.0);
                // A ragged edge: the lace eats into it.
                let falloff = (1.0 - r).max(0.0).powf(0.8);
                (lace(u, v) * smooth(0.0, 0.5, falloff - 0.25 * noise(u, v, 8))).clamp(0.0, 1.0)
            };
            data.extend_from_slice(&[255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: size * 2,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Every wading car's bow waves, the arms of its wake and the churn its wheels leave.
fn emit(
    time: Res<Time>,
    graphics: Res<Graphics>,
    mut wakes: ResMut<Wakes>,
    cars: Query<(Entity, &Wade, &Looks, &Transform)>,
) {
    let dt = time.delta_secs();
    let wakes = &mut *wakes;
    wakes.bows.clear();
    let simple = graphics.water == Detail::Simple;
    let every = POINT_EVERY * if simple { 2.0 } else { 1.0 };
    let (most, rate) = match graphics.particles {
        Particles::Off => (0, 0.0),
        Particles::Low => (MOST[0], 0.5),
        Particles::High => (MOST[1], 1.0),
    };
    let rate = rate * if simple { 0.5 } else { 1.0 };
    wakes.owed.retain(|entity, _| cars.contains(*entity));
    // Every ribbon is let go unless its wheel still leaves it this frame.
    let mut kept = Vec::new();
    for (entity, wade, looks, transform) in &cars {
        if !wade.wading() {
            wakes.owed.remove(&entity);
            continue;
        }
        let speed = wade.speed();
        let flat = |v: Vec3| v.with_y(0.0).normalize_or_zero();
        let forward = flat(transform.rotation * Vec3::NEG_Z);
        // The way it goes (backwards when reversing), else the way it faces.
        let ahead = if speed > 0.3 {
            flat(wade.velocity)
        } else {
            forward
        };
        let across = Vec3::new(-ahead.z, 0.0, ahead.x);
        let right = flat(transform.rotation * Vec3::X);
        let mut owed = wakes.owed.get(&entity).copied().unwrap_or_default();
        for (corner, wheel) in wade.wheels.iter().enumerate() {
            if wheel.depth <= WET {
                owed[corner] = 0.0;
                continue;
            }
            let axle = &looks.axles[corner / 2];
            let half = looks.build.wheels[corner / 2].tire.width_m() / 2.0;
            let strength = wake(speed, wheel.depth);
            // Where the tire meets the water in front of its middle.
            let (r, d) = (axle.radius, wheel.depth.min(axle.radius));
            let lead = (2.0 * r * d - d * d).max(0.0).sqrt();
            // The wheels behind run in the front ones' trough: a smaller wave.
            let leading = (corner < 2) == (ahead.dot(forward) >= 0.0);
            wakes.bows.push(Bow {
                at: wheel.at + ahead * lead,
                ahead,
                across,
                half,
                strength: strength * if leading { 1.0 } else { 0.5 },
            });
            // The wheel's own side, out of the car.
            let outward = right * if corner % 2 == 0 { -1.0 } else { 1.0 };
            let side = if outward.dot(across) > 0.0 {
                across
            } else {
                -across
            };
            let out = (SPREAD * speed * (0.6 + 0.4 * strength.min(1.0))).min(MOST_SPREAD);

            // The V's arm on this side, from the leading wheels.
            if leading && strength > 0.02 {
                let head = Point {
                    position: wheel.at + side * (half + 0.05),
                    velocity: side * out + ahead * speed * 0.1,
                    age: 0.0,
                    strength,
                    along: 0.0,
                };
                kept.push((entity, corner));
                let ribbon = wakes.ribbon((entity, corner));
                ribbon.since += speed * dt;
                let along = ribbon.points.last().map_or(0.0, |p| p.along + ribbon.since);
                ribbon.head = Some(Point { along, ..head });
                if ribbon.points.is_empty() || ribbon.since >= every {
                    ribbon.points.push(Point { along, ..head });
                    ribbon.since = 0.0;
                }
            }

            // A splash going in: a ring of foam thrown out around the wheel.
            if wheel.splash > 0.05 && most > 0 {
                let ring = (6.0 + 10.0 * wheel.splash) as usize;
                for i in 0..ring {
                    if wakes.patches.len() >= most {
                        break;
                    }
                    let angle = TAU * (i as f32 + wakes.random()) / ring as f32;
                    let out = Vec3::new(angle.cos(), 0.0, angle.sin());
                    let patch = Patch {
                        position: wheel.at + out * 0.3,
                        velocity: out * (1.0 + 2.5 * wheel.splash)
                            + wade.velocity.with_y(0.0) * 0.3,
                        age: 0.0,
                        life: 1.2 + 0.8 * wakes.random(),
                        size: (0.3, 0.8 + 0.6 * wheel.splash),
                        angle: wakes.random() * TAU,
                        turn: wakes.signed() * 0.3,
                        alpha: 0.4 + 0.4 * wheel.splash,
                    };
                    wakes.patches.push(patch);
                }
            }

            // Churned water in the wheel's track and just outside it.
            let share = if leading { 1.0 } else { TROUGH };
            owed[corner] += speed * dt * PER_METRE * share * rate * strength.min(1.0).sqrt();
            while owed[corner] >= 1.0 {
                owed[corner] -= 1.0;
                if wakes.patches.len() >= most {
                    continue;
                }
                // Spread along the way it went this frame.
                let back = ahead * (speed * dt * wakes.random() + 0.15);
                let aside = side * (half * wakes.signed() + 0.2 * wakes.random());
                let jitter = Vec3::new(wakes.signed(), 0.0, wakes.signed()) * 0.1;
                let patch = Patch {
                    position: wheel.at + aside - back,
                    velocity: ahead * speed * 0.15 + side * out * 0.3 * wakes.random() + jitter,
                    age: 0.0,
                    life: LIFE * (0.75 + 0.5 * wakes.random()) * if simple { 0.7 } else { 1.0 },
                    size: (0.3, 0.6 + 0.5 * strength),
                    angle: wakes.random() * TAU,
                    turn: wakes.signed() * 0.1,
                    alpha: (0.15 + 0.4 * strength).min(0.6),
                };
                wakes.patches.push(patch);
            }
        }
        wakes.owed.insert(entity, owed);
    }
    for ribbon in &mut wakes.ribbons {
        if ribbon.owner.is_some_and(|owner| !kept.contains(&owner)) {
            // Its wheel left the water (or stopped): it ends where it was last left.
            ribbon.owner = None;
            ribbon.head = None;
        }
    }
}

/// Moves the foam on and lets the old go.
fn fly(time: Res<Time>, mut wakes: ResMut<Wakes>) {
    let dt = time.delta_secs();
    let drag = (-DRAG * dt).exp();
    wakes.patches.retain_mut(|p| {
        p.age += dt;
        p.velocity *= drag;
        p.position += p.velocity * dt;
        p.angle += p.turn * dt;
        p.age < p.life
    });
    for ribbon in &mut wakes.ribbons {
        for p in &mut ribbon.points {
            p.age += dt;
            p.velocity *= drag;
            p.position += p.velocity * dt;
        }
        ribbon.points.retain(|p| p.age < RIBBON_LIFE);
    }
    wakes
        .ribbons
        .retain(|r| r.owner.is_some() || r.points.len() >= 2);
}

/// How opaque foam is at `t` of its life: quickly in, slowly out.
fn fade(age: f32, t: f32) -> f32 {
    (age / 0.15).min(1.0) * (1.0 - t).max(0.0).powf(1.3)
}

/// The mesh being built.
#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, at: Vec3, uv: [f32; 2], color: [f32; 4]) {
        self.positions.push(at.to_array());
        self.uvs.push(uv);
        self.colors.push(color);
    }

    fn next(&self) -> u32 {
        self.positions.len() as u32
    }
}

/// The foam as one mesh, placed at the camera.
fn draw(
    wakes: Res<Wakes>,
    graphics: Res<Graphics>,
    darkness: Option<Res<crate::grade::Darkness>>,
    cameras: Query<&Transform, (With<Camera3d>, Without<Foam>)>,
    mut foams: Query<(&Mesh3d, &mut Visibility, &mut Transform), With<Foam>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Ok(eye), Ok((foam, mut visibility, mut place))) = (cameras.single(), foams.single_mut())
    else {
        return;
    };
    let shown = !wakes.patches.is_empty() || !wakes.ribbons.is_empty() || !wakes.bows.is_empty();
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    let Some(mut mesh) = meshes.get_mut(&foam.0) else {
        return;
    };
    // Just behind the camera's place: sorted after the water, before the spray (at it).
    let origin = eye.translation + eye.forward() * 0.5;
    place.translation = origin;
    let light = 1.0 - 0.85 * darkness.map_or(0.0, |d| d.0);
    let color = |alpha: f32| [FOAM[0] * light, FOAM[1] * light, FOAM[2] * light, alpha];
    let mut b = Builder::default();
    let lift = Vec3::Y * LIFT - origin;

    // The arms: three vertices across each point (clear edges, foam in the middle).
    for ribbon in &wakes.ribbons {
        let points: Vec<Point> = ribbon.points.iter().copied().chain(ribbon.head).collect();
        if points.len() < 2 {
            continue;
        }
        let base = b.next();
        for (i, p) in points.iter().enumerate() {
            let (before, after) = (
                points[i.saturating_sub(1)],
                points[(i + 1).min(points.len() - 1)],
            );
            let way = (after.position - before.position)
                .with_y(0.0)
                .normalize_or_zero();
            let across = Vec3::new(-way.z, 0.0, way.x);
            let t = p.age / RIBBON_LIFE;
            let spread = 1.0 - (-1.5 * t).exp();
            let s = p.strength.min(1.5);
            let half =
                (RIBBON_WIDTH.0 + (RIBBON_WIDTH.1 * s - RIBBON_WIDTH.0).max(0.0) * spread) / 2.0;
            // Fresh at the wheel, so it doesn't start abruptly.
            let alpha = (0.4 + 0.5 * s).min(0.9) * (p.age / 0.1).clamp(0.3, 1.0) * fade(1.0, t);
            let v = p.along / 2.0;
            let at = p.position + lift;
            b.vertex(at - across * half, [0.5, v], color(0.0));
            b.vertex(at, [0.75, v], color(alpha));
            b.vertex(at + across * half, [1.0, v], color(0.0));
        }
        for i in 0..points.len() as u32 - 1 {
            for side in 0..2 {
                let a = base + i * 3 + side;
                let c = a + 3;
                b.indices.extend([a, c, c + 1, a, c + 1, a + 1]);
            }
        }
    }

    for p in &wakes.patches {
        let t = p.age / p.life;
        let spread = 1.0 - (-2.5 * t).exp();
        let half = (p.size.0 + (p.size.1 - p.size.0) * spread) / 2.0;
        let (sin, cos) = p.angle.sin_cos();
        let x = Vec3::new(cos, 0.0, sin) * half;
        let z = Vec3::new(-sin, 0.0, cos) * half;
        let base = b.next();
        let at = p.position + lift;
        let alpha = p.alpha * fade(p.age, t);
        for (corner, uv) in [
            (-x - z, [0.0, 1.0]),
            (x - z, [0.5, 1.0]),
            (x + z, [0.5, 0.0]),
            (-x + z, [0.0, 0.0]),
        ] {
            b.vertex(at + corner, uv, color(alpha));
        }
        b.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    // Each bow wave: an arc around the front of the tire, three rows from the tire out:
    // piled up against it, the crest a little out, and flat at its foot.
    let segments = BOW_SEGMENTS[usize::from(graphics.water == Detail::Detailed)];
    for bow in &wakes.bows {
        let s = bow.strength.min(1.5);
        let height = 0.02 + BOW_HEIGHT * s;
        let reach = 0.08 + BOW_REACH * s;
        let alpha = (0.35 + 0.6 * s).min(0.95);
        let base = b.next();
        for i in 0..=segments {
            // From one side round the front to the other.
            let angle = PI * i as f32 / segments as f32;
            let (sin, cos) = angle.sin_cos();
            let out = bow.across * cos + bow.ahead * sin;
            // Against the tire: its front edge and its sides.
            let inner = bow.at + bow.across * (cos * bow.half) + bow.ahead * (sin * 0.05);
            let u = 0.5 + 0.5 * i as f32 / segments as f32;
            let rows = [
                (inner + Vec3::Y * height, 0.0, 0.8 * alpha),
                (
                    inner + out * (0.4 * reach) + Vec3::Y * (0.7 * height),
                    0.4,
                    alpha,
                ),
                (inner + out * reach + Vec3::Y * LIFT, 1.0, 0.0),
            ];
            for (at, v, a) in rows {
                b.vertex(at - origin, [u, v * (0.3 + reach)], color(a));
            }
        }
        for i in 0..segments as u32 {
            for row in 0..2 {
                let a = base + i * 3 + row;
                let c = a + 3;
                b.indices.extend([a, c, c + 1, a, c + 1, a + 1]);
            }
        }
    }

    let normals = vec![[0.0f32, 1.0, 0.0]; b.positions.len()];
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, b.colors);
    mesh.insert_indices(Indices::U32(b.indices));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_foam_texture_is_lacy_and_its_patch_round() {
        let image = texture();
        let data = image.data.unwrap();
        let alpha = |x: u32, y: u32| data[((y * TEXTURE * 2 + x) * 4 + 3) as usize];
        // The patch's corners are clear, its middle mostly foam.
        assert_eq!(alpha(0, 0), 0);
        let half = TEXTURE / 2;
        let middle: u32 = (half - 4..half + 4)
            .map(|x| u32::from(alpha(x, half)))
            .sum();
        assert!(middle > 8 * 80, "{middle}");
        // The lace has strands and holes.
        let strip: Vec<u8> = (0..TEXTURE).map(|y| alpha(TEXTURE + 10, y)).collect();
        let (lo, hi) = (strip.iter().min().unwrap(), strip.iter().max().unwrap());
        assert!(*hi > 200 && *lo < 130, "{lo} {hi}");
    }

    #[test]
    fn foam_fades_in_and_out() {
        assert_eq!(fade(0.0, 0.0), 0.0);
        assert!(fade(0.3, 0.1) > 0.8);
        assert!(fade(2.0, 0.7) < 0.3);
        assert_eq!(fade(3.0, 1.0), 0.0);
    }
}
