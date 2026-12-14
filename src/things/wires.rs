//! Power lines' wires (user's decision: not solid): each span's conductors from the
//! insulators of one support to the same side's of the next (`power::Head::conductors`,
//! paired by how far left of the span they hang), sagging as a parabola by
//! `format::power::sag`, and the earth wires from peak to peak over high-voltage spans.
//! No lights.
//!
//! Drawn by `WiresPlugin` (with the scenery, so in the editors too), not per chunk: the
//! map's spans in tiles of `TILE`, a mesh each, seen from anywhere (a line's wires are
//! hundreds of metres long and shouldn't come and go with the chunks; beyond the fog's
//! end they are its colour, as everything). A wire is a ribbon its vertex shader
//! (`shaders/wire.wesl`) turns to face the eye and widens to at least `MIN_PIXELS`
//! pixels, its alpha its real width's share of that: thin and faint far off instead of
//! flickering in and out between pixels. Blended (they write no depth), lit, fogged, and
//! cast no shadows.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::power::{self, Span};
use crate::scenery::Reload;
use crate::terrain::Terrain;
use crate::terrain::format::power::{CATENARY_EARTH, CATENARY_HV, CATENARY_MINOR, sag};

/// The tiles' side (m).
const TILE: f32 = 600.0;
/// A wire is never drawn thinner than this (pixels): thinner, its alpha falls instead.
const MIN_PIXELS: f32 = 1.2;
/// Wires' radii (m): high-voltage conductors, earth wires, minor lines'.
const RADIUS_HV: f32 = 0.014;
const RADIUS_EARTH: f32 = 0.009;
const RADIUS_MINOR: f32 = 0.007;
/// Their colour: weathered aluminium, dark against the sky.
const COLOR: [f32; 4] = [0.16, 0.17, 0.17, 1.0];
/// A piece of a wire is about this long (m), at least `LEAST_PIECES` to a span.
const PIECE: f32 = 12.0;
const LEAST_PIECES: usize = 4;

/// One wire of a span: its ends (where it's held), how far its middle sags below the line
/// between them (m) and its radius (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    pub a: Vec3,
    pub b: Vec3,
    pub sag: f32,
    pub radius: f32,
}

impl Wire {
    /// The point `t` (0..1) of the way along it.
    pub fn at(&self, t: f32) -> Vec3 {
        self.a.lerp(self.b, t) - Vec3::Y * 4.0 * self.sag * t * (1.0 - t)
    }

    fn new(a: Vec3, b: Vec3, catenary: f64, radius: f32) -> Self {
        let length = a.xz().distance(b.xz());
        Self {
            a,
            b,
            sag: sag(f64::from(length), catenary) as f32,
            radius,
        }
    }
}

/// Points paired between a span's ends: each end's sorted by how far left of the span
/// they are (then how high), the first with the first; where one end has fewer, each of
/// the other's to its nearest.
fn pair(a: Vec<Vec3>, b: Vec<Vec3>, left: Vec2) -> Vec<(Vec3, Vec3)> {
    let sorted = |mut v: Vec<Vec3>| {
        v.sort_by(|p, q| {
            (p.xz().dot(left), p.y)
                .partial_cmp(&(q.xz().dot(left), q.y))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        v
    };
    let (a, b) = (sorted(a), sorted(b));
    if a.len() == b.len() {
        return a.into_iter().zip(b).collect();
    }
    let (many, few, flipped) = if a.len() > b.len() {
        (a, b, false)
    } else {
        (b, a, true)
    };
    if few.is_empty() {
        return Vec::new();
    }
    many.into_iter()
        .map(|p| {
            let q = *few
                .iter()
                .min_by(|x, y| x.distance_squared(p).total_cmp(&y.distance_squared(p)))
                .unwrap();
            if flipped { (q, p) } else { (p, q) }
        })
        .collect()
}

/// A span's wires.
pub fn wires(terrain: &Terrain, span: &Span) -> Vec<Wire> {
    let lines = &terrain.power;
    let (sa, sb) = (&lines.supports[span.a], &lines.supports[span.b]);
    let (Some(ha), Some(hb)) = (power::head(&sa.thing), power::head(&sb.thing)) else {
        return Vec::new();
    };
    let (fa, fb) = (power::frame(terrain, sa), power::frame(terrain, sb));
    let left = (sb.thing.at - sa.thing.at).normalize_or(Vec2::X).perp();
    let world = |f: &super::wayside::Frame, points: &[(f64, f64)]| -> Vec<Vec3> {
        (points.iter())
            .map(|&(across, up)| f.at(across as f32, 0.0, up as f32))
            .collect()
    };
    let n = usize::from(span.wires);
    let (catenary, radius) = if span.hv {
        (CATENARY_HV, RADIUS_HV)
    } else {
        (CATENARY_MINOR, RADIUS_MINOR)
    };
    let mut out: Vec<Wire> = pair(
        world(&fa, &ha.conductors(n)),
        world(&fb, &hb.conductors(n)),
        left,
    )
    .into_iter()
    .map(|(a, b)| Wire::new(a, b, catenary, radius))
    .collect();
    if span.hv {
        out.extend(
            pair(world(&fa, &ha.earth), world(&fb, &hb.earth), left)
                .into_iter()
                .map(|(a, b)| Wire::new(a, b, CATENARY_EARTH, RADIUS_EARTH)),
        );
    }
    out
}

/// The wires' mesh of the spans whose middles lie in a tile, round `origin`: per wire a
/// ribbon of pieces, each vertex at its centre line with the wire's direction as its
/// normal and (side, radius) as its first UV (the shader widens it).
fn tile_mesh(terrain: &Terrain, spans: &[usize], origin: Vec3) -> Mesh {
    let (mut positions, mut normals, mut uvs, mut colors, mut indices) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for &i in spans {
        for w in wires(terrain, &terrain.power.spans[i]) {
            let length = w.a.distance(w.b);
            let pieces = ((length / PIECE).ceil() as usize).max(LEAST_PIECES);
            let first = positions.len() as u32;
            for k in 0..=pieces {
                let t = k as f32 / pieces as f32;
                let p = w.at(t) - origin;
                let dt = 0.5 / pieces as f32;
                let along = (w.at((t + dt).min(1.0)) - w.at((t - dt).max(0.0))).normalize();
                for side in [-1.0, 1.0] {
                    positions.push(p.to_array());
                    normals.push(along.to_array());
                    uvs.push([side, w.radius]);
                    colors.push(COLOR);
                }
            }
            for k in 0..pieces as u32 {
                let v = first + 2 * k;
                indices.extend_from_slice(&[v, v + 1, v + 2, v + 1, v + 3, v + 2]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// The spans by tile (by their middles), each tile's middle on the ground.
fn tiles(terrain: &Terrain) -> Vec<(Vec3, Vec<usize>)> {
    let lines = &terrain.power;
    let mut by: std::collections::BTreeMap<(i32, i32), Vec<usize>> = Default::default();
    for (i, s) in lines.spans.iter().enumerate() {
        let mid = (lines.supports[s.a].thing.at + lines.supports[s.b].thing.at) / 2.0;
        let key = ((mid.x / TILE).floor() as i32, (mid.y / TILE).floor() as i32);
        by.entry(key).or_default().push(i);
    }
    by.into_iter()
        .map(|((x, z), spans)| {
            let s = &lines.supports[lines.spans[spans[0]].a];
            let y = power::ground(terrain, s);
            let mid = Vec3::new((x as f32 + 0.5) * TILE, y, (z as f32 + 0.5) * TILE);
            (mid, spans)
        })
        .collect()
}

pub struct WiresPlugin;

impl Plugin for WiresPlugin {
    fn build(&self, app: &mut App) {
        // (As `embedded_asset!` would from a file in `src/`.)
        app.world_mut()
            .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
            .insert_asset(
                std::path::PathBuf::new(),
                std::path::Path::new("car_sim/shaders/wire.wesl"),
                include_bytes!("../shaders/wire.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<WireMaterial>::default())
            .add_systems(Startup, spawn)
            .add_systems(Update, respawn);
    }
}

pub type WireMaterial = ExtendedMaterial<StandardMaterial, WireLook>;

/// What the shader is told (a vector of four: WebGL 2 wants 16 bytes): the least width
/// (x, pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct WireUniforms {
    pub least: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WireLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: WireUniforms,
}

impl MaterialExtension for WireLook {
    fn vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/wire.wesl".into()
    }
}

/// Everything `spawn` made (despawned on a `Reload`).
#[derive(Component)]
struct WireTile;

fn spawn(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WireMaterial>>,
) {
    if terrain.power.spans.is_empty() {
        return;
    }
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.6,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            ..default()
        },
        extension: WireLook {
            uniforms: WireUniforms {
                least: Vec4::new(MIN_PIXELS, 0.0, 0.0, 0.0),
            },
        },
    });
    for (mid, spans) in tiles(&terrain) {
        commands.spawn((
            WireTile,
            Mesh3d(meshes.add(tile_mesh(&terrain, &spans, mid))),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(mid),
            NotShadowCaster,
        ));
    }
}

/// On a `Reload` (another map), everything again.
fn respawn(
    mut commands: Commands,
    mut reloads: MessageReader<Reload>,
    old: Query<Entity, With<WireTile>>,
    terrain: Res<Terrain>,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<WireMaterial>>,
) {
    if reloads.read().count() == 0 {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    spawn(commands, terrain, meshes, materials);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the power lines cost: the supports' triangles (the densest chunk's, all on
    /// the map, beyond it) and the wires' (per tile, in all) and their build time.
    /// `cargo test --profile release-dev power_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn power_cost() {
        let terrain = Terrain::baked();
        let lines = &terrain.power;
        let triangles = |s: &power::Support, detailed: bool| {
            let mut mesh = crate::terrain::FlatMesh::default();
            super::super::tall::draw(&terrain, &s.thing, &mut mesh, detailed);
            mesh.triangles()
        };
        let mut by_chunk = vec![0usize; terrain.chunk_count()];
        let (mut on, mut beyond) = (0, 0);
        for s in &lines.supports {
            if s.placed {
                let t = triangles(s, true);
                by_chunk[terrain.chunk_at(s.thing.at)] += t;
                on += t;
            } else {
                beyond += triangles(s, false);
            }
        }
        let start = std::time::Instant::now();
        let tiles = tiles(&terrain);
        let meshes: Vec<Mesh> = (tiles.iter())
            .map(|(mid, spans)| tile_mesh(&terrain, spans, *mid))
            .collect();
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        let counts: Vec<usize> = meshes
            .iter()
            .map(|m| m.indices().map_or(0, |i| i.len() / 3))
            .collect();
        println!(
            "supports: {} triangles on the map (detailed; the densest chunk {}), {} beyond \
             it (simple); wires: {} tiles, {} triangles in all, at most {} a tile, built in \
             {ms:.1} ms",
            on,
            by_chunk.iter().max().unwrap(),
            beyond,
            tiles.len(),
            counts.iter().sum::<usize>(),
            counts.iter().max().unwrap()
        );
    }

    /// Wires pair up the same side's insulators (a circuit on one side of a tower stays
    /// there across the span, and a turned support doesn't cross them).
    #[test]
    fn wires_keep_their_sides() {
        let left = Vec2::new(0.0, 1.0);
        let a = vec![Vec3::new(0.0, 10.0, 2.0), Vec3::new(0.0, 10.0, -2.0)];
        let b = vec![Vec3::new(100.0, 10.0, -2.0), Vec3::new(100.0, 10.0, 2.0)];
        for (p, q) in pair(a, b, left) {
            assert_eq!(p.z, q.z);
        }
        // A tower's two earth peaks to the next's one.
        let two = vec![Vec3::new(0.0, 30.0, 4.0), Vec3::new(0.0, 30.0, -4.0)];
        let one = vec![Vec3::new(100.0, 30.0, 0.0)];
        assert_eq!(pair(two, one, left).len(), 2);
    }
}
