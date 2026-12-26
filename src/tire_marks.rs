//! Tire marks: dark streaks left on the road where a tire slides or spins (a drift's
//! arcs, a locked wheel's straight streak, a burnout's patch). Local and cosmetic like the
//! spray: for every car drawn near the camera (ours, other players', traffic), from its
//! wheels' slip as the smoke takes it (`spray::Wheels`, `spray::tread`: how the car really
//! moves, not how it's drawn), with nothing sent.
//!
//! Only on asphalt (cobbles fainter): elsewhere the spray shows what the wheel does. A
//! wheel lays a strip, a point every `STEP` along its way (a wheel spinning on the spot a
//! patch every `DWELL`), as dark as it slides (`strength`). Each point is when it was
//! laid (bevy's time wrapped, `Time::elapsed_secs_wrapped`); the shader fades the marks
//! out with their age (`FADE`) from `globals.time`, so nothing changes a frame but where
//! a mark is laid (the material is written once).
//!
//! The marks are a ring of `BLOCK`-segment meshes (`Graphics::particles` sets how many:
//! off none, `BLOCKS`), the oldest segment overwritten by the newest: only the block
//! being written is uploaded again. They lie `LIFT` over the ground (over the road's
//! ribbon and its paint) with a depth bias of their own (`BIAS`), and are drawn after the
//! water, before everything else blended (`DRAWN`): near black, they only darken what's
//! under them, so the smoke over them must be drawn after.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::graphics::{Graphics, Particles};
use crate::looks::{Looks, Motion, Moving};
use crate::maths::smoothstep;
use crate::physics::surface::Surface;
use crate::spray::Wheels;
use crate::terrain::{Ground, Terrain};
use crate::wading::WET;

pub type MarkMaterial = ExtendedMaterial<StandardMaterial, MarkLook>;

/// Segments per mesh.
pub const BLOCK: usize = 256;
/// How many meshes for each particle setting (low, high).
pub const BLOCKS: [usize; 2] = [8, 32];
/// A sliding wheel lays a point every this far (m).
const STEP: f32 = 0.35;
/// A wheel spinning on the spot (moving less than `STEP`) lays a patch every this long (s).
const DWELL: f32 = 0.3;
/// A patch's length along the wheel (m, about the tire's contact), and how dark it is of
/// the wheel's `strength` (they pile up).
const PATCH: f32 = 0.24;
const PATCH_SHARE: f32 = 0.4;
/// Further than this from its last point (m), a wheel starts a new mark.
const GAP: f32 = 4.0;
/// A mark from this sliding speed (m/s), darkest from the second.
const SLIDE: (f32, f32) = (2.5, 9.0);
/// How opaque a darkest mark is laid on asphalt, and on cobbles.
const DARKEST: f32 = 0.55;
const COBBLES: f32 = 0.5;
/// The marks' colour (linear).
const COLOR: [f32; 3] = [0.012, 0.011, 0.010];
/// Marks lie this far over the ground (m): over the road's ribbon and its paint
/// (`markings::LIFT`).
const LIFT: f32 = 0.02;
/// Their pipeline's depth bias (the paint's material has 4).
const BIAS: i32 = 8;
/// Drawn as if this much farther from the camera (m): after the water, before
/// everything else blended (see "Blended things").
const DRAWN: f32 = crate::water::DRAWN_FIRST / 2.0;
/// A mark starts fading at this age (s) and is gone at the second.
pub const FADE: (f32, f32) = (60.0, 120.0);

pub struct TireMarksPlugin;

impl Plugin for TireMarksPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/tire_marks.wesl");
        app.add_plugins(MaterialPlugin::<MarkMaterial>::default())
            .init_resource::<Marks>()
            .add_systems(Startup, setup)
            .add_systems(
                PostUpdate,
                (lay, draw)
                    .chain()
                    .after(crate::spray::follow_wheels)
                    .in_set(crate::name_tags::PlaceTags)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// What the shader is told, once (a vector of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct Uniforms {
    /// The period bevy's time wraps at (s: a mark laid before the wrap is that much
    /// older), and `FADE`.
    pub ages: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct MarkLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: Uniforms,
}

impl MaterialExtension for MarkLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/tire_marks.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The material's `depth_bias` is the drawing order (`DRAWN`); the pipeline's is
    /// `BIAS`.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
            depth_stencil.bias.constant = BIAS;
        }
        Ok(())
    }
}

/// How much is left of a mark this old (s), as the shader fades it.
pub fn fade(age: f32) -> f32 {
    let t = ((age - FADE.0) / (FADE.1 - FADE.0)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// How old a mark laid at `birth` is at `now` (both bevy's time wrapped at `wrap`), as the
/// shader works it out.
fn age(now: f32, birth: f32, wrap: f32) -> f32 {
    let age = now - birth;
    if age < 0.0 { age + wrap } else { age }
}

/// How opaque a wheel sliding at `slip` (m/s) over `surface` lays its mark (0: none).
pub fn strength(surface: Surface, slip: f32) -> f32 {
    let full = smoothstep(SLIDE, slip) * DARKEST;
    match surface {
        Surface::Asphalt => full,
        Surface::Cobbles => full * COBBLES,
        _ => 0.0,
    }
}

/// One end of a segment: its two corners (on the ground), how opaque and when laid.
#[derive(Clone, Copy, Debug)]
struct Point {
    left: Vec3,
    right: Vec3,
    alpha: f32,
    birth: f32,
}

/// A wheel's mark being laid.
#[derive(Clone, Copy, Default)]
pub struct WheelMark {
    /// Where the wheel was when it last laid a point, and that point (none at a mark's
    /// start: its first point lies across the way the wheel goes from there).
    last: Option<(Option<Point>, Vec3)>,
    /// How long since it laid anything (s).
    since: f32,
}

/// A wheel on the ground this frame, as `lay` takes it.
pub struct Contact {
    /// Under the wheel's middle, on the ground.
    pub at: Vec3,
    /// Where the wheel points (flat, a unit vector).
    pub forward: Vec3,
    pub ground: Ground,
    /// How fast its tread slides over the ground (m/s).
    pub slip: f32,
    /// The tire's width (m).
    pub width: f32,
}

/// A mesh's worth of segments, kept here and copied into its mesh when changed.
struct Block {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    /// When its newest segment was laid (s), if it has any.
    newest: Option<f32>,
    changed: bool,
}

impl Block {
    fn new() -> Self {
        Self {
            positions: vec![[0.0; 3]; BLOCK * 4],
            uvs: vec![[0.0; 2]; BLOCK * 4],
            colors: vec![[0.0; 4]; BLOCK * 4],
            newest: None,
            changed: true,
        }
    }

    /// Whether marks are left at `now` (see `age`). Once the newest has faded all are made
    /// clear for good: a wrap later they'd count as just laid.
    fn left(&mut self, now: f32, wrap: f32) -> bool {
        let Some(newest) = self.newest else {
            return false;
        };
        if fade(age(now, newest, wrap)) > 0.0 {
            return true;
        }
        for color in &mut self.colors {
            color[3] = 0.0;
        }
        self.newest = None;
        self.changed = true;
        false
    }
}

/// Every mark laid, and the wheels laying them.
#[derive(Resource, Default)]
pub struct Marks {
    /// Bevy's time wrapped (s, `Time::elapsed_secs_wrapped`: the shader's `globals.time`),
    /// and the period it wraps at.
    clock: f32,
    wrap: f32,
    blocks: Vec<Block>,
    /// The next segment's slot, counting on round the ring.
    next: usize,
    wheels: HashMap<Entity, ([WheelMark; 4], bool)>,
}

impl Marks {
    /// Room for this many blocks (all marks gone if it changes).
    fn resize(&mut self, blocks: usize) {
        if self.blocks.len() != blocks {
            self.blocks = (0..blocks).map(|_| Block::new()).collect();
            self.next = 0;
            self.wheels.clear();
        }
    }

    /// How many segments it holds at most.
    pub fn capacity(&self) -> usize {
        self.blocks.len() * BLOCK
    }

    /// How many segments are laid (the oldest overwritten beyond `capacity`).
    pub fn segments(&self) -> usize {
        self.next.min(self.capacity())
    }

    /// The segment from `a` to `b`, in the oldest slot.
    fn segment(&mut self, a: Point, b: Point) {
        let capacity = self.capacity();
        if capacity == 0 {
            return;
        }
        let slot = self.next % capacity;
        self.next += 1;
        let block = &mut self.blocks[slot / BLOCK];
        let first = (slot % BLOCK) * 4;
        let corners = [
            (a.left, a, -1.0),
            (a.right, a, 1.0),
            (b.right, b, 1.0),
            (b.left, b, -1.0),
        ];
        for (i, (at, end, across)) in corners.into_iter().enumerate() {
            block.positions[first + i] = at.to_array();
            block.uvs[first + i] = [end.birth, across];
            block.colors[first + i] = [COLOR[0], COLOR[1], COLOR[2], end.alpha];
        }
        block.newest = Some(b.birth);
        block.changed = true;
    }

    /// The wheel's mark goes on to `contact` (`dt` after the last frame), or ends
    /// (`None`: off the ground, or put somewhere). `height` is the ground's height at a
    /// map point.
    pub fn lay(
        &mut self,
        wheel: &mut WheelMark,
        contact: Option<Contact>,
        dt: f32,
        height: impl Fn(Vec2) -> f32,
    ) {
        let Some(contact) = contact else {
            *wheel = WheelMark::default();
            return;
        };
        let alpha = strength(contact.ground.surface, contact.slip);
        if alpha <= 0.0 {
            *wheel = WheelMark::default();
            return;
        }
        let up = contact.ground.normal;
        let birth = self.clock;
        // Across the way `along` goes, as wide as the tire's footprint is that way.
        let point = |at: Vec3, along: Vec3, alpha: f32| {
            let side = up.cross(along).normalize_or_zero();
            let across = contact.width * along.dot(contact.forward).abs()
                + PATCH * side.dot(contact.forward).abs();
            let corner = |p: Vec3| {
                let y = height(p.xz()) + LIFT;
                Vec3::new(p.x, y, p.z)
            };
            Point {
                left: corner(at + side * (across / 2.0)),
                right: corner(at - side * (across / 2.0)),
                alpha,
                birth,
            }
        };
        let Some((last, from)) = wheel
            .last
            .filter(|(_, from)| from.distance(contact.at) <= GAP)
        else {
            wheel.last = Some((None, contact.at));
            wheel.since = 0.0;
            return;
        };
        let way = contact.at - from;
        let gone = way.length();
        if gone >= STEP {
            let along = way / gone;
            // A new mark starts faint.
            let last = last.unwrap_or_else(|| point(from, along, 0.0));
            let next = point(contact.at, along, alpha);
            self.segment(last, next);
            wheel.last = Some((Some(next), contact.at));
            wheel.since = 0.0;
        } else {
            wheel.since += dt;
            if wheel.since >= DWELL {
                // Spinning on the spot: a patch under the tire.
                let half = contact.forward * (PATCH / 2.0);
                let patch = alpha * PATCH_SHARE;
                let (a, b) = (
                    point(contact.at - half, contact.forward, patch),
                    point(contact.at + half, contact.forward, patch),
                );
                self.segment(a, b);
                wheel.since = 0.0;
            }
        }
    }
}

/// The marks' meshes, one per block (their material written once, in `setup`).
#[derive(Resource)]
struct Drawn {
    meshes: Vec<(Entity, Handle<Mesh>)>,
}

fn setup(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MarkMaterial>>,
) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            depth_bias: DRAWN,
            ..default()
        },
        extension: MarkLook {
            uniforms: Uniforms {
                ages: Vec4::new(time.wrap_period().as_secs_f32(), FADE.0, FADE.1, 0.0),
            },
        },
    });
    let indices: Vec<u32> = (0..BLOCK as u32)
        .flat_map(|i| [0, 1, 2, 0, 2, 3].map(|k| i * 4 + k))
        .collect();
    let blocks = (0..BLOCKS[1])
        .map(|_| {
            let block = Block::new();
            let mesh = meshes.add(
                Mesh::new(
                    PrimitiveTopology::TriangleList,
                    RenderAssetUsages::default(),
                )
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, block.positions)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, block.uvs)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, block.colors)
                .with_inserted_indices(Indices::U32(indices.clone())),
            );
            let entity = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                    NoFrustumCulling,
                    NotShadowCaster,
                    NotShadowReceiver,
                ))
                .id();
            (entity, mesh)
        })
        .collect();
    commands.insert_resource(Drawn { meshes: blocks });
}

/// Every car drawn near the camera lays marks where its wheels slide.
#[allow(clippy::type_complexity)]
fn lay(
    time: Res<Time>,
    graphics: Res<Graphics>,
    terrain: Option<Res<Terrain>>,
    mut marks: ResMut<Marks>,
    wheels: Res<Wheels>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    cars: Query<
        (
            Entity,
            &Looks,
            &Motion,
            Option<&Moving>,
            &Transform,
            &InheritedVisibility,
        ),
        Without<crate::traffic::parked::Parked>,
    >,
) {
    let dt = time.delta_secs();
    let marks = &mut *marks;
    marks.clock = time.elapsed_secs_wrapped();
    marks.wrap = time.wrap_period().as_secs_f32();
    marks.resize(match graphics.particles {
        Particles::Off => 0,
        Particles::Low => BLOCKS[0],
        Particles::High => BLOCKS[1],
    });
    for wheels in marks.wheels.values_mut() {
        wheels.1 = false;
    }
    let (Some(terrain), Ok(_), true) = (terrain, cameras.single(), marks.capacity() > 0) else {
        marks.wheels.clear();
        return;
    };
    for (entity, looks, ..) in &cars {
        let Some(car) = wheels.cars.get(&entity) else {
            continue;
        };
        let (mut laying, _) = marks.wheels.get(&entity).copied().unwrap_or_default();
        for corner in 0..4 {
            let track = &car.tracks[corner];
            let tread = car.treads[corner].filter(|t| t.wading <= WET);
            // The ground at the level the wheel is on (a bridge's deck, not under it).
            let level = tread.as_ref().map_or(0.0, |t| t.center.y);
            let contact = tread.map(|t| Contact {
                at: Vec3::new(t.center.x, t.ground.height, t.center.z),
                forward: t.forward,
                ground: t.ground,
                slip: track.slip.length(),
                width: looks.build.wheels[corner / 2].tire.width_m(),
            });
            let height = |p: Vec2| terrain.ground(p.x, p.y, level).height;
            marks.lay(&mut laying[corner], contact, dt, height);
        }
        marks.wheels.insert(entity, (laying, true));
    }
    marks.wheels.retain(|_, wheels| wheels.1);
}

/// Copies changed blocks into their meshes and shows those with marks left.
fn draw(
    mut marks: ResMut<Marks>,
    drawn: Option<Res<Drawn>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut visibilities: Query<&mut Visibility>,
) {
    let Some(drawn) = drawn else {
        return;
    };
    let (clock, wrap) = (marks.clock, marks.wrap);
    for (i, (entity, handle)) in drawn.meshes.iter().enumerate() {
        let mut block = marks.blocks.get_mut(i);
        let shown = (block.as_mut()).is_some_and(|block| block.left(clock, wrap));
        if let Ok(mut visibility) = visibilities.get_mut(*entity) {
            visibility.set_if_neq(if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        let Some(block) = block else {
            continue;
        };
        if block.changed
            && let Some(mut mesh) = meshes.get_mut(handle)
        {
            block.changed = false;
            use bevy::mesh::VertexAttributeValues::{Float32x2, Float32x3, Float32x4};
            // Copied into the mesh's own (their room kept), else put in.
            match mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
                Some(Float32x3(to)) => refill(to, &block.positions),
                _ => mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, block.positions.clone()),
            }
            match mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
                Some(Float32x2(to)) => refill(to, &block.uvs),
                _ => mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, block.uvs.clone()),
            }
            match mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
                Some(Float32x4(to)) => refill(to, &block.colors),
                _ => mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, block.colors.clone()),
            }
        }
    }
}

/// `to` made `from`, in its own room.
fn refill<T: Copy>(to: &mut Vec<T>, from: &[T]) {
    to.clear();
    to.extend_from_slice(from);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn ground(surface: Surface) -> Ground {
        Ground {
            height: 0.0,
            normal: Vec3::Y,
            surface,
        }
    }

    /// A wheel driving along x at 10 m/s for a second, sliding at `slip`, on `surface`;
    /// how many segments it laid.
    fn drive(marks: &mut Marks, surface: Surface, slip: f32) -> usize {
        let before = marks.next;
        let mut wheel = WheelMark::default();
        let dt = 1.0 / 60.0;
        for frame in 0..60 {
            marks.clock += dt;
            let contact = Contact {
                at: Vec3::new(frame as f32 * 10.0 * dt, 0.0, 0.0),
                forward: Vec3::X,
                ground: ground(surface),
                slip,
                width: 0.2,
            };
            marks.lay(&mut wheel, Some(contact), dt, |_| 0.0);
        }
        marks.next - before
    }

    fn marks(blocks: usize) -> Marks {
        let mut marks = Marks::default();
        marks.resize(blocks);
        marks
    }

    #[test]
    fn a_sliding_wheel_marks_the_road_and_a_rolling_one_not() {
        let mut marks = marks(1);
        let laid = drive(&mut marks, Surface::Asphalt, 12.0);
        // 10 m in steps of `STEP` (whole frames of 1/6 m: every half metre).
        assert!((17..=21).contains(&laid), "{laid}");
        let block = &marks.blocks[0];
        assert!(block.positions[..laid * 4].iter().all(|p| p[1] == LIFT));
        assert!(block.colors[4..laid * 4].iter().all(|c| c[3] > 0.5));
        assert_eq!(drive(&mut marks, Surface::Asphalt, 0.3), 0);
        assert!(drive(&mut marks, Surface::Cobbles, 12.0) > 15);
        assert!(strength(Surface::Cobbles, 12.0) < strength(Surface::Asphalt, 12.0));
    }

    #[test]
    fn no_marks_off_the_road() {
        let mut marks = marks(1);
        for surface in [
            Surface::Grass,
            Surface::Gravel,
            Surface::Dirt,
            Surface::Field,
        ] {
            assert_eq!(drive(&mut marks, surface, 12.0), 0, "{surface:?}");
        }
    }

    #[test]
    fn a_wheel_spinning_on_the_spot_lays_patches() {
        let mut marks = marks(1);
        let mut wheel = WheelMark::default();
        let dt = 1.0 / 60.0;
        for _ in 0..120 {
            let contact = Contact {
                at: Vec3::ZERO,
                forward: Vec3::X,
                ground: ground(Surface::Asphalt),
                slip: 20.0,
                width: 0.2,
            };
            marks.lay(&mut wheel, Some(contact), dt, |_| 0.0);
        }
        // Every `DWELL` of the two seconds.
        assert!((5..=7).contains(&marks.next), "{}", marks.next);
        // Off the ground the mark ends: the next starts anew.
        marks.lay(&mut wheel, None, dt, |_| 0.0);
        assert!(wheel.last.is_none());
    }

    #[test]
    fn the_oldest_marks_make_room() {
        let mut marks = marks(BLOCKS[0]);
        for _ in 0..200 {
            marks.clock += 1.0;
            drive(&mut marks, Surface::Asphalt, 12.0);
        }
        assert!(marks.next > marks.capacity());
        assert_eq!(marks.segments(), BLOCKS[0] * BLOCK);
        // The slot written last holds the newest, the one after it the oldest left.
        let newest = (marks.next - 1) % marks.capacity();
        let birth = |slot: usize| marks.blocks[slot / BLOCK].uvs[(slot % BLOCK) * 4 + 2][0];
        assert!(birth(newest) > birth((newest + 1) % marks.capacity()));
        // Off, there's no room at all.
        marks.resize(0);
        assert_eq!(drive(&mut marks, Surface::Asphalt, 12.0), 0);
    }

    #[test]
    fn marks_fade() {
        assert_eq!(fade(0.0), 1.0);
        assert_eq!(fade(FADE.0), 1.0);
        assert!((0.0..1.0).contains(&fade((FADE.0 + FADE.1) / 2.0)));
        assert_eq!(fade(FADE.1), 0.0);
        // Laid just before bevy's time wrapped: as old as it is.
        assert_eq!(age(2.0, 3598.0, 3600.0), 4.0);
        assert_eq!(age(10.0, 4.0, 3600.0), 6.0);
    }

    /// Marks that have faded stay gone: an hour later, when bevy's time has wrapped, they
    /// don't count as just laid.
    #[test]
    fn faded_marks_dont_come_back_when_the_time_wraps() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        ));
        let entity = world.spawn(Visibility::Hidden).id();
        world.insert_resource(Drawn {
            meshes: vec![(entity, mesh.clone())],
        });
        let mut marks = marks(1);
        (marks.clock, marks.wrap) = (100.0, 3600.0);
        drive(&mut marks, Surface::Asphalt, 12.0);
        world.insert_resource(marks);
        let mut shown_at = |clock: f32| {
            world.resource_mut::<Marks>().clock = clock;
            world.run_system_once(draw).unwrap();
            let shown = *world.get::<Visibility>(entity).unwrap() == Visibility::Inherited;
            let mesh = world.resource::<Assets<Mesh>>().get(&mesh).unwrap();
            let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("coloured");
            };
            (shown, colors.iter().any(|c| c[3] > 0.0))
        };
        assert_eq!(shown_at(102.0), (true, true));
        assert_eq!(shown_at(101.0 + FADE.1), (false, false));
        assert_eq!(shown_at(102.0), (false, false), "an hour later");
        // Marks laid then in the same mesh don't bring the old ones back.
        let mut marks = world.resource_mut::<Marks>();
        let old = marks.next;
        drive(&mut marks, Surface::Asphalt, 12.0);
        let clock = marks.clock;
        world.run_system_once(draw).unwrap();
        let marks = world.resource::<Marks>();
        assert!(fade(age(clock, marks.blocks[0].newest.unwrap(), 3600.0)) > 0.0);
        assert!((marks.blocks[0].colors[..old * 4].iter()).all(|c| c[3] == 0.0));
    }
}
