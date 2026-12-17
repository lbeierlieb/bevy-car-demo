//! The window's picture in one pass: the 3D view (drawn at the render resolution into a
//! texture of its own) scaled up bilinearly to the window's size, with egui's menus
//! composited over it (`shaders/backdrop.wesl`). Native only: the web draws the 3D view
//! straight into the canvas (see `graphics`'s header).
//!
//! The 3D camera (`ChaseCamera`, `Scene3d`) writes nothing to its target (an image only
//! there for its size); egui's camera (`Menus`, on the window) draws the menus over a
//! transparent picture of the window's size, and `compose` writes the window from both:
//! each pixel the menus' (premultiplied, as egui blends) over the 3D view's. That is the
//! same picture as painting the 3D view into egui's background and the menus over it,
//! with two passes over the window's pixels and one over the 3D view's fewer.
//!
//! Neither camera's picture is copied to its target by bevy's upscaling pass:
//! `no_copies` takes its pipeline off both views each frame, so it doesn't run (bevy's
//! `CameraOutputMode::Skip` can't be used: a view skipping its output gets no
//! `ViewTarget` unless another camera writes the same target).

use bevy::core_pipeline::upscaling::ViewUpscalingPipeline;
use bevy::core_pipeline::{Core2d, Core2dSystems, FullscreenShader};
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::binding_types::{sampler, texture_2d};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::FallbackImageZero;
use bevy::render::view::ViewTarget;
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;

pub struct BackdropPlugin;

impl Plugin for BackdropPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/backdrop.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Scene3d>::default(),
            ExtractComponentPlugin::<Menus>::default(),
        ));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<ComposePipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, no_copies.in_set(RenderSystems::PrepareBindGroups))
            .add_systems(
                Core2d,
                compose
                    .after(Core2dSystems::PostProcess)
                    .after(bevy::core_pipeline::upscaling::upscaling),
            );
    }
}

/// The camera whose picture is the backdrop (the 3D view).
#[derive(Component, ExtractComponent, Clone, Copy, Default)]
#[extract_app(RenderApp)]
pub struct Scene3d;

/// The camera that draws the menus over it, onto the window.
#[derive(Component, ExtractComponent, Clone, Copy, Default)]
#[extract_app(RenderApp)]
pub struct Menus;

/// Takes bevy's upscaling pipeline off both cameras' views (set in `Prepare`), so their
/// pictures aren't copied to their targets: `compose` writes the window.
#[allow(clippy::type_complexity)]
fn no_copies(
    world: &mut World,
    views: &mut QueryState<
        Entity,
        (
            With<ViewUpscalingPipeline>,
            Or<(With<Scene3d>, With<Menus>)>,
        ),
    >,
    mut found: Local<Vec<Entity>>,
) {
    found.clear();
    found.extend(views.iter(world));
    for &view in found.iter() {
        world.entity_mut(view).remove::<ViewUpscalingPipeline>();
    }
}

#[derive(Resource)]
struct ComposePipeline {
    layout: BindGroupLayoutDescriptor,
    sampler: Sampler,
    fullscreen_shader: FullscreenShader,
    fragment_shader: Handle<Shader>,
}

fn init_pipeline(
    mut commands: Commands,
    device: Res<RenderDevice>,
    fullscreen_shader: Res<FullscreenShader>,
    assets: Res<AssetServer>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "backdrop_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        ),
    );
    // Bilinear, as egui drew the 3D view's image.
    let sampler = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    commands.insert_resource(ComposePipeline {
        layout,
        sampler,
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: bevy::asset::load_embedded_asset!(
            assets.as_ref(),
            "shaders/backdrop.wesl"
        ),
    });
}

impl SpecializedRenderPipeline for ComposePipeline {
    /// The window's format.
    type Key = TextureFormat;

    fn specialize(&self, format: Self::Key) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("backdrop".into()),
            layout: vec![self.layout.clone()],
            vertex: self.fullscreen_shader.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.fragment_shader.clone(),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        }
    }
}

/// Writes the window: the menus over the 3D view.
#[allow(clippy::too_many_arguments)]
fn compose(
    view: ViewQuery<&ViewTarget, With<Menus>>,
    scenes: Query<&ViewTarget, With<Scene3d>>,
    pipeline: Res<ComposePipeline>,
    mut pipelines: ResMut<SpecializedRenderPipelines<ComposePipeline>>,
    cache: Res<PipelineCache>,
    black: Res<FallbackImageZero>,
    mut kept: Local<crate::grade::KeptBindGroups<(TextureViewId, TextureViewId)>>,
    mut ctx: RenderContext,
) {
    let target = view.into_inner();
    // Specialized here, where the window's format is known (a screenshot's too).
    let Some(format) = target.out_texture_view_format() else {
        return;
    };
    let id = pipelines.specialize(&cache, &pipeline, format);
    let Some(render_pipeline) = cache.get_render_pipeline(id) else {
        return;
    };
    // The 3D camera has drawn by now (cameras go in their order); before it ever has, the
    // menus go over black.
    let scene = match scenes.iter().next() {
        Some(scene) => scene.main_texture_view(),
        None => &black.texture_view,
    };
    let binds = (scene.id(), target.main_texture_view().id());
    let bind_group = kept.get_or_make(binds, || {
        ctx.render_device().create_bind_group(
            "backdrop",
            &cache.get_bind_group_layout(&pipeline.layout),
            &BindGroupEntries::sequential((scene, &pipeline.sampler, target.main_texture_view())),
        )
    });
    // (Cleared, not loaded: every pixel is written.)
    let Some(out) = target.out_texture_color_attachment(Some(LinearRgba::BLACK)) else {
        return;
    };
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "backdrop");
    {
        let mut pass = ctx
            .command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("backdrop"),
                color_attachments: &[Some(out)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(render_pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    time_span.end(ctx.command_encoder());
}
