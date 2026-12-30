//! Contact shading (ambient occlusion; `Graphics::contact`): a soft darkening where things
//! meet, under the cars, at the walls' feet, in corners and under the eaves. Native only:
//! WebGL 2 can't read the depth the main pass drew.
//!
//! Two full-screen passes at the render resolution (`shaders/contact.wesl`), between the
//! opaque things and the blended ones, from the depth of the main pass alone: no prepass, so
//! no mesh is drawn or prepared once more, and any antialiasing goes (bevy's own ambient
//! occlusion wants a prepass of depth and normals, and no MSAA). What's blended (water, rain,
//! smoke, the lamps' glow, name tags, ghost cars) comes over it and stays clean. It lies over
//! all the light there is on a surface, not over the shade alone, so it's kept gentle.
//!
//! Only on the view that has `ContactShading` (the main 3D camera, never a mirror's); without
//! one the passes don't run and the picture between them is dropped.

use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::pbr::{FogMeta, GpuFog, ViewFogUniformOffset};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::binding_types::{
    texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::{
    ExtractedView, ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset,
    ViewUniforms,
};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;

use crate::camera::ChaseCamera;
use crate::grade::KeptBindGroups;
use crate::graphics::Graphics;

pub struct ContactPlugin;

impl Plugin for ContactPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/contact.wesl");
        app.add_plugins(ExtractComponentPlugin::<ContactShading>::default())
            .add_systems(PostUpdate, apply);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<ContactPipeline>>()
            .init_gpu_resource::<Between>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare.in_set(RenderSystems::PrepareResources))
            .add_systems(
                Core3d,
                shaded
                    .after(main_opaque_pass_3d)
                    .before(main_transparent_pass_3d)
                    .in_set(Core3dSystems::MainPass),
            );
    }
}

/// The 3D camera whose picture has contact shading (put there by `apply`).
#[derive(Component, ExtractComponent, Clone, Copy, Default)]
#[extract_app(RenderApp)]
pub struct ContactShading;

/// Puts contact shading on the 3D camera, its depth readable for it, or takes both off, when
/// the settings change or a camera is new.
fn apply(
    mut commands: Commands,
    graphics: Res<Graphics>,
    mut cameras: Query<(Entity, &mut Camera3d, Has<ContactShading>), With<ChaseCamera>>,
) {
    for (entity, mut camera, on) in &mut cameras {
        if graphics.contact == on || !(graphics.is_changed() || camera.is_added()) {
            continue;
        }
        let mut usages = TextureUsages::RENDER_ATTACHMENT;
        if graphics.contact {
            usages |= TextureUsages::TEXTURE_BINDING;
            commands.entity(entity).insert(ContactShading);
        } else {
            commands.entity(entity).remove::<ContactShading>();
        }
        camera.depth_texture_usages = usages.into();
    }
}

/// What's kept between the passes and from frame to frame while there's contact shading:
/// the picture of what's lost, the passes' pipelines and bind groups.
#[derive(Resource, Default)]
struct Between(Option<Kept>);

struct Kept {
    size: UVec2,
    lost: TextureView,
    lost_bind_group: BindGroup,
    /// By the ids of the view's and the fog's buffers and of the depth.
    view_bind_groups: KeptBindGroups<(Option<BufferId>, Option<BufferId>, TextureViewId)>,
    occluded: CachedRenderPipelineId,
    shade: CachedRenderPipelineId,
}

/// The format of the picture between: what's lost, and the depth it was found at.
const LOST: TextureFormat = TextureFormat::Rg16Float;

#[derive(Resource)]
struct ContactPipeline {
    /// The view, the fog and the depth: of one sample, of several.
    view_layouts: [BindGroupLayoutDescriptor; 2],
    lost_layout: BindGroupLayoutDescriptor,
    fullscreen_shader: FullscreenShader,
    fragment_shader: Handle<Shader>,
}

impl ContactPipeline {
    fn view_layout(&self, samples: u32) -> &BindGroupLayoutDescriptor {
        &self.view_layouts[usize::from(samples > 1)]
    }
}

fn init_pipeline(
    mut commands: Commands,
    fullscreen_shader: Res<FullscreenShader>,
    assets: Res<AssetServer>,
) {
    let view_layout = |depth: BindGroupLayoutEntryBuilder| {
        BindGroupLayoutDescriptor::new(
            "contact_view_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    uniform_buffer::<ViewUniform>(true),
                    uniform_buffer::<GpuFog>(true),
                    depth,
                ),
            ),
        )
    };
    commands.insert_resource(ContactPipeline {
        view_layouts: [
            view_layout(texture_depth_2d()),
            view_layout(texture_depth_2d_multisampled()),
        ],
        lost_layout: BindGroupLayoutDescriptor::new(
            "contact_lost_layout",
            &BindGroupLayoutEntries::single(
                ShaderStages::FRAGMENT,
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        ),
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: bevy::asset::load_embedded_asset!(assets.as_ref(), "shaders/contact.wesl"),
    });
}

/// Which pass, for how many samples a pixel.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    /// What's lost, into the picture between.
    Occluded { samples: u32 },
    /// The light left, multiplied into the 3D view's picture of that format.
    Shade { samples: u32, format: TextureFormat },
}

impl SpecializedRenderPipeline for ContactPipeline {
    type Key = Pass;

    fn specialize(&self, pass: Self::Key) -> RenderPipelineDescriptor {
        let (label, entry, samples, target) = match pass {
            Pass::Occluded { samples } => ("contact: occluded", "occluded", samples, LOST.into()),
            Pass::Shade { samples, format } => {
                let multiplied = BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::Dst,
                        dst_factor: BlendFactor::Zero,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                };
                let target = ColorTargetState {
                    format,
                    blend: Some(multiplied),
                    write_mask: ColorWrites::COLOR,
                };
                ("contact: shade", "shade", samples, target)
            }
        };
        let mut layout = vec![self.view_layout(samples).clone()];
        let mut count = 1;
        if matches!(pass, Pass::Shade { .. }) {
            layout.push(self.lost_layout.clone());
            count = samples;
        }
        RenderPipelineDescriptor {
            label: Some(label.into()),
            layout,
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.fragment_shader.clone(),
                constants: vec![],
                shader_defs: if samples > 1 {
                    vec!["MULTISAMPLED".into()]
                } else {
                    vec![]
                },
                entry_point: Some(entry.into()),
                targets: vec![Some(target)],
            }),
            multisample: MultisampleState { count, ..default() },
            ..default()
        }
    }
}

/// Keeps the picture between at the 3D view's size, and the pipelines for its format and
/// samples; drops it all when no view has contact shading.
fn prepare(
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    pipeline: Res<ContactPipeline>,
    mut pipelines: ResMut<SpecializedRenderPipelines<ContactPipeline>>,
    mut between: ResMut<Between>,
    views: Query<(&ExtractedCamera, &ExtractedView, &Msaa), With<ContactShading>>,
) {
    let view = views.iter().next();
    let Some((Some(size), view, msaa)) = view.map(|(c, v, m)| (c.physical_target_size, v, m))
    else {
        between.0 = None;
        return;
    };
    let samples = msaa.samples();
    let occluded = pipelines.specialize(&cache, &pipeline, Pass::Occluded { samples });
    let format = view.target_format;
    let shade = pipelines.specialize(&cache, &pipeline, Pass::Shade { samples, format });
    if let Some(kept) = between.0.as_mut().filter(|kept| kept.size == size) {
        if kept.shade != shade {
            // Another depth picture, of other samples.
            (kept.occluded, kept.shade) = (occluded, shade);
            kept.view_bind_groups = default();
        }
        return;
    }
    let lost = device
        .create_texture(&TextureDescriptor {
            label: Some("contact: lost light"),
            size: Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: LOST,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default());
    let lost_bind_group = device.create_bind_group(
        "contact_lost",
        &cache.get_bind_group_layout(&pipeline.lost_layout),
        &BindGroupEntries::single(&lost),
    );
    between.0 = Some(Kept {
        size,
        lost,
        lost_bind_group,
        view_bind_groups: default(),
        occluded,
        shade,
    });
}

/// Draws both passes over what's opaque.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn shaded(
    view: ViewQuery<
        (
            &ViewTarget,
            &ViewDepthStencilTexture,
            &ViewUniformOffset,
            &ViewFogUniformOffset,
            &Msaa,
        ),
        With<ContactShading>,
    >,
    pipeline: Res<ContactPipeline>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    fogs: Res<FogMeta>,
    mut between: ResMut<Between>,
    mut ctx: RenderContext,
) {
    let (target, depth, view_offset, fog_offset, msaa) = view.into_inner();
    let Some(kept) = &mut between.0 else {
        return;
    };
    let (Some(occluded), Some(shade), Some(view_uniform), Some(fog)) = (
        cache.get_render_pipeline(kept.occluded),
        cache.get_render_pipeline(kept.shade),
        views.uniforms.binding(),
        fogs.gpu_fogs.binding(),
    ) else {
        return;
    };
    // The frame contact shading comes on, the depth may still be one that can't be read.
    if !(depth.texture().usage()).contains(TextureUsages::TEXTURE_BINDING) {
        return;
    }
    let depth = &depth.attachment.texture.default_view;
    let binds = (
        views.uniforms.buffer().map(|buffer| buffer.id()),
        fogs.gpu_fogs.buffer().map(|buffer| buffer.id()),
        depth.id(),
    );
    let view_bind_group = kept.view_bind_groups.get_or_make(binds, || {
        ctx.render_device().create_bind_group(
            "contact_view",
            &cache.get_bind_group_layout(pipeline.view_layout(msaa.samples())),
            &BindGroupEntries::sequential((view_uniform, fog, depth)),
        )
    });
    let offsets = [view_offset.offset, fog_offset.offset];
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "contact shading");
    {
        let mut pass = ctx
            .command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("contact: occluded"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &kept.lost,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations::default(),
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(occluded);
        pass.set_bind_group(0, view_bind_group, &offsets);
        pass.draw(0..3, 0..1);
    }
    {
        let mut pass = ctx
            .command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("contact: shade"),
                color_attachments: &[Some(target.get_color_attachment())],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(shade);
        pass.set_bind_group(0, view_bind_group, &offsets);
        pass.set_bind_group(1, &kept.lost_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    time_span.end(ctx.command_encoder());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::Preset;

    /// On, the 3D camera (and no other) has it and its depth can be read; off, the camera is
    /// as without it.
    #[test]
    fn only_the_3d_camera_has_contact_shading_and_only_while_it_is_on() {
        let mut app = App::new();
        app.insert_resource(Preset::Low.applied(Graphics::NICEST))
            .add_systems(PostUpdate, apply);
        let camera = (app.world_mut())
            .spawn((Camera3d::default(), ChaseCamera::default()))
            .id();
        let mirror = app.world_mut().spawn(Camera3d::default()).id();
        let plain = Camera3d::default().depth_texture_usages.0;
        let check = |app: &mut App, on: bool| {
            app.update();
            let world = app.world();
            assert_eq!(world.get::<ContactShading>(camera).is_some(), on);
            let usages = |entity| {
                world
                    .get::<Camera3d>(entity)
                    .unwrap()
                    .depth_texture_usages
                    .0
            };
            let read = TextureUsages::TEXTURE_BINDING.bits();
            assert_eq!(usages(camera), if on { plain | read } else { plain });
            assert_eq!(usages(mirror), plain);
            assert!(world.get::<ContactShading>(mirror).is_none());
        };
        check(&mut app, false);
        for (preset, on) in [
            (Preset::High, true),
            (Preset::Lowest, false),
            (Preset::Medium, true),
            (Preset::Low, false),
        ] {
            let mut graphics = app.world_mut().resource_mut::<Graphics>();
            *graphics = preset.applied(*graphics);
            check(&mut app, on);
        }
    }
}
