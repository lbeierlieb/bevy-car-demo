//! The ground's material (`GroundMaterial`, shared by every chunk's ground, so they batch):
//! the standard material, and near the eye the villages' ground at half a metre
//! (`format::village`) drawn by `shaders/ground.wesl` from an array texture of the
//! chunks' layers (`Layers`), a slot each.
//!
//! - Only chunks with a layer whose nearest point is within `KEEP` of the eye hold a
//!   slot, kept until it's beyond `RELEASE` (`assign`); the slot is in the ground mesh's
//!   tag (`tag`), so taking or leaving one changes that mesh's tag alone, never the
//!   material (a material written makes bevy prepare every chunk's ground again).
//! - A slot's texture is written once, when it's given (`Uploads`, a texel a cell:
//!   `Terrain::village_texels`), straight into the image's texture on the render
//!   world's queue (`write`): the `Image` asset is never written (that would upload all
//!   of it again). Nothing is allocated a frame: the lists keep their room.
//! - The shader fades the detail out before `KEEP` (`FADE`), so a chunk's slot is there
//!   whenever any of it shows: `SLOTS` covers every chunk within `RELEASE`
//!   (`the_slots_cover_every_chunk_near_the_eye`).

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, Origin3d, ShaderType, TexelCopyBufferLayout, TexelCopyTextureInfo,
    TextureAspect, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;

use super::Scenery;
use crate::terrain::Terrain;

/// How many chunks' layers the array holds.
pub(super) const SLOTS: usize = 32;
/// The detail fades out from the eye between these (m; the shader's, `ground.more.zw`).
const FADE: (f32, f32) = (100.0, 150.0);
/// A chunk with a layer takes a slot once its nearest point is this near the eye (m), at
/// least as far as the detail shows.
const KEEP: f32 = FADE.1;
/// And gives it back beyond this (m).
const RELEASE: f32 = 180.0;

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundLook>;

/// The ground's extension: where the chunks are and the array of their layers.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct GroundLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub grid: GroundGrid,
    #[texture(101, sample_type = "u_int", dimension = "2d_array")]
    pub layers: Handle<Image>,
}

/// As `shaders/ground.wesl`'s `Ground`.
#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
pub struct GroundGrid {
    /// The chunks' grid's corner (x, z; m), a chunk's side (m), the layer's cells a metre.
    pub grid: Vec4,
    /// The grid's chunks a row, the layer's cells a chunk's side, the detail's fade (m).
    pub more: Vec4,
    /// The roads' wetness and the sky's haze as told (`weather::wet::Surface`): not the
    /// grid's, kept across a map's change.
    pub wet: Vec4,
    pub sky: Vec4,
}

impl GroundGrid {
    fn of(terrain: &Terrain) -> Self {
        let (lo, hi) = terrain.chunk_bounds(0);
        let side = terrain.village_side();
        Self {
            grid: Vec4::new(lo.x, lo.y, hi.x - lo.x, side as f32 / (hi.x - lo.x)),
            more: Vec4::new(terrain.chunks_x() as f32, side as f32, FADE.0, FADE.1),
            ..default()
        }
    }
}

impl MaterialExtension for GroundLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/ground.wesl".into()
    }
}

/// A chunk's ground mesh with a layer of the villages' ground: its chunk's index.
#[derive(Component)]
pub(super) struct VillageGround(pub usize);

/// The array (its image), who holds each slot (a chunk's ground mesh), what the material
/// was made for.
#[derive(Resource)]
pub(super) struct Layers {
    pub material: Handle<GroundMaterial>,
    image: Handle<Image>,
    grid: GroundGrid,
    holders: [Option<Entity>; SLOTS],
}

/// The slots to write (main world: queued by `assign`; taken by `extract`).
#[derive(Resource, Default)]
pub(super) struct Uploads {
    image: AssetId<Image>,
    list: Vec<Upload>,
}

/// A slot to write with chunk `index`'s layer of `terrain`.
pub(super) struct Upload {
    slot: u32,
    index: usize,
    terrain: Arc<Terrain>,
}

/// The render world's: what's still to write, into which image.
#[derive(Resource, Default)]
struct Pending {
    image: AssetId<Image>,
    list: Vec<Upload>,
}

/// The array of `SLOTS` layers for `terrain`'s chunks: a cell a texel, never written
/// as an asset (its texture is, `write`).
fn array(terrain: &Terrain) -> Image {
    let side = terrain.village_side().max(1) as u32;
    let mut image = Image::new_uninit(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: SLOTS as u32,
        },
        TextureDimension::D2,
        TextureFormat::R32Uint,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image
}

/// The ground's material for `terrain`.
pub(super) fn layers(
    terrain: &Terrain,
    materials: &mut Assets<GroundMaterial>,
    images: &mut Assets<Image>,
) -> Layers {
    let image = images.add(array(terrain));
    let grid = GroundGrid::of(terrain);
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.95,
            ..default()
        },
        extension: GroundLook {
            grid,
            layers: image.clone(),
        },
    });
    Layers {
        material,
        image,
        grid,
        holders: [None; SLOTS],
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<GroundMaterial>::default())
        .init_resource::<Uploads>();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<Pending>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, write.in_set(RenderSystems::PrepareResources));
    }
}

/// Tells the ground's material the wet surfaces' look (written only then).
pub(super) fn wet(
    layers: &Layers,
    materials: &mut Assets<GroundMaterial>,
    surface: crate::weather::wet::Surface,
) {
    if let Some(mut material) = materials.get_mut(&layers.material) {
        material.extension.grid.wet = surface.wet;
        material.extension.grid.sky = surface.sky;
    }
}

/// The ground mesh's tag for a slot (none: 0): the slot + 1, the chunk's index above it
/// (as `shaders/ground.wesl` reads it), the top bit where its borders have
/// lines (the parcel map is traced there).
fn tag(slot: Option<usize>, index: usize, traced: bool) -> u32 {
    slot.map_or(0, |slot| {
        u32::from(traced) << 31 | (index as u32) << 8 | (slot as u32 + 1)
    })
}

/// Gives the chunks near the eye slots and takes them back from those gone far or away;
/// the material and the array again for another map's grid.
pub(super) fn assign(
    scenery: Res<Scenery>,
    camera: Query<&GlobalTransform, crate::mirrors::MainView>,
    mut grounds: Query<(Entity, &VillageGround, &mut MeshTag)>,
    mut layers: ResMut<Layers>,
    mut uploads: ResMut<Uploads>,
    mut materials: ResMut<Assets<GroundMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let terrain = &scenery.terrain;
    let layers = &mut *layers;
    let grid = GroundGrid::of(terrain);
    if grid != layers.grid {
        // Another map: all its slots anew, the array too if its layers' size changed.
        let mut look = GroundLook {
            grid,
            layers: layers.image.clone(),
        };
        if grid.more.y != layers.grid.more.y {
            layers.image = images.add(array(terrain));
            look.layers = layers.image.clone();
        }
        if let Some(mut material) = materials.get_mut(&layers.material) {
            let was = material.extension.grid;
            look.grid.wet = was.wet;
            look.grid.sky = was.sky;
            material.extension = look;
        }
        layers.grid = grid;
        layers.holders = [None; SLOTS];
        for (_, _, mut tag) in &mut grounds {
            tag.set_if_neq(MeshTag::new(0));
        }
        uploads.list.clear();
    }
    uploads.image = layers.image.id();
    for holder in &mut layers.holders {
        if holder.is_some_and(|entity| !grounds.contains(entity)) {
            *holder = None;
        }
    }
    let eye = camera.translation().xz();
    for (entity, &VillageGround(index), mut mesh_tag) in &mut grounds {
        let (lo, hi) = terrain.chunk_bounds(index);
        let away = eye.clamp(lo, hi).distance(eye);
        let held = (mesh_tag.value & 255) as usize;
        if held != 0 && away > RELEASE {
            layers.holders[held - 1] = None;
            mesh_tag.set_if_neq(MeshTag::new(0));
        } else if held == 0
            && away < KEEP
            && let Some(slot) = layers.holders.iter().position(Option::is_none)
        {
            layers.holders[slot] = Some(entity);
            mesh_tag.set_if_neq(MeshTag::new(tag(
                Some(slot),
                index,
                terrain.has_village_borders(index),
            )));
            uploads.list.push(Upload {
                slot: slot as u32,
                index,
                terrain: Arc::clone(terrain),
            });
        }
    }
}

/// The slots to write, moved into the render world (the lists keep their room).
fn extract(mut main: ResMut<MainWorld>, mut pending: ResMut<Pending>) {
    let uploads = main.resource::<Uploads>();
    if uploads.list.is_empty() && uploads.image == pending.image {
        return;
    }
    let mut uploads = main.resource_mut::<Uploads>();
    if uploads.image != pending.image {
        pending.image = uploads.image;
        pending.list.clear();
    }
    pending.list.append(&mut uploads.list);
}

/// Writes each slot given its chunk's layer, once the array's texture is there.
fn write(
    mut pending: ResMut<Pending>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    mut bytes: Local<Vec<u8>>,
) {
    if pending.list.is_empty() {
        return;
    }
    let Some(image) = images.get(pending.image) else {
        return;
    };
    let size = image.texture_descriptor.size;
    for upload in pending.list.drain(..) {
        bytes.clear();
        upload.terrain.village_texels(upload.index, &mut bytes);
        if bytes.len() != (4 * size.width * size.height) as usize {
            continue;
        }
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d {
                    x: 0,
                    y: 0,
                    z: upload.slot,
                },
                aspect: TextureAspect::All,
            },
            &bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * size.width),
                rows_per_image: Some(size.height),
            },
            Extent3d {
                depth_or_array_layers: 1,
                ..size
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However the eye stands, the chunks (96 m, Gerach's) whose nearest point is within
    /// `RELEASE` of it are no more than `SLOTS`: every chunk near enough to show its
    /// detail has a slot.
    #[test]
    fn the_slots_cover_every_chunk_near_the_eye() {
        let side = 96.0;
        let reach = (RELEASE / side).ceil() as i32 + 1;
        let mut most = 0;
        for i in 0..=20 {
            for j in 0..=20 {
                let eye = Vec2::new(i as f32, j as f32) / 20.0 * side;
                let mut count = 0;
                for x in -reach..=reach {
                    for z in -reach..=reach {
                        let lo = Vec2::new(x as f32, z as f32) * side;
                        if eye.clamp(lo, lo + side).distance(eye) <= RELEASE {
                            count += 1;
                        }
                    }
                }
                most = most.max(count);
            }
        }
        assert!(most <= SLOTS, "{most} chunks within {RELEASE} m");
    }
}
