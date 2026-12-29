//! Post-processing and the time of day: a colour grade over the 3D view (one full-screen
//! pass, `shaders/grade.wesl`) and the sun's and the sky light's colour and strength,
//! through day, dusk, night and dawn, blended all the way, by the server's game clock
//! (`net::daytime`): players always see the server's time (user's decision). Before a
//! server has told it (the start menu) the cycle runs at its own pace (`LOCAL_DAY`);
//! only shots fix a time of day (`Fixed`). The weather shown (`weather::look`) goes over
//! the time of day's look: cloud, rain and fog weaken the sun, grey the sky, the haze
//! and the light, and flatten the grade.
//!
//! The day is graded like a modern spy thriller: cool, teal shadows against warm
//! highlights, crushed blacks, a firm S-curve, a little less saturation, a teal sky.
//! Night is "day for night" as in film (darker, bluer, washed out, the sky held down),
//! lit by weak, cold moonlight. Where the sun and the moon stand and how much of their light
//! there is comes from `sun`. Off in the graphics
//! settings, there's no pass, and the time of day is in the lights and the sky alone
//! (`Look::ungraded`; the web starts with it off). In a shop's scene
//! (`car::Away`) it's always day, the sun at its fixed place, so the rooms stay lit.
//!
//! With post-processing the camera renders in HDR with bloom (stronger at night, for
//! `night`'s lamps and windows), and one pass tonemaps the picture and grades it
//! (`graded`, in place of bevy's tonemapping: the camera's `Tonemapping` is `None` then,
//! the pass does TonyMcMapface and the deband dither as bevy's would), before FXAA.

use bevy::anti_alias::fxaa::fxaa;
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::{
    DebandDither, Tonemapping, TonemappingLuts, get_lut_bind_group_layout_entries,
    get_lut_bindings, tonemapping,
};
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::{FallbackImage, GpuImage};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{GpuResourceAppExt, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use bevy::transform::TransformSystems;

use crate::graphics::Graphics;
use crate::sun::{Compass, Daylight};

pub struct GradePlugin;

impl Plugin for GradePlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/grade.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Grade>::default(),
            UniformComponentPlugin::<Grade>::default(),
            crate::sun::SunPlugin,
        ))
        .init_resource::<Clock>()
        .init_resource::<Fixed>()
        .init_resource::<Darkness>()
        .add_systems(PostUpdate, apply.before(TransformSystems::Propagate));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<GradePipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                graded
                    .after(tonemapping)
                    .before(fxaa)
                    .in_set(Core3dSystems::PostProcess),
            );
    }
}

/// The sun's illuminance and the ambient light's brightness without a time of day (as
/// `lib.rs` sets them up). The ambient light is all that lights the shade: about a quarter of
/// the sun on a wall, so shaded walls keep their colours.
pub const SUN: f32 = 5_000.0;
pub const AMBIENT: f32 = 540.0;

/// How far through the day the cycle is (0..1: 0 sunrise, 0.25 noon, 0.5 sunset, 0.75
/// midnight). Set by the server's clock once told; before that advanced by the frame's
/// time over `LOCAL_DAY`.
#[derive(Resource)]
pub struct Clock(pub f32);

impl Default for Clock {
    /// Mid-morning.
    fn default() -> Self {
        Self(0.12)
    }
}

/// How long a day of the cycle takes before a server has told its clock (seconds).
const LOCAL_DAY: f32 = 24.0 * 60.0;

/// A time of day held in place of the cycle (the server's or the local one): only shots
/// set it (`TIME` in `shot`); players always see the server's time (user's decision).
#[derive(Resource, Default)]
pub struct Fixed(pub Option<Held>);

/// A time of day held: its look and how far through the day it is (as `Clock`: where the sun
/// stands).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub look: Look,
    pub phase: f32,
}

impl Held {
    /// The plain day, the sun high in the south-east.
    pub const DAY: Self = Self {
        look: Look::DAY,
        phase: 0.19,
    };
    /// Golden hour, the sun low in the west.
    pub const DUSK: Self = Self {
        look: Look::DUSK,
        phase: 0.465,
    };
    pub const NIGHT: Self = Self {
        look: Look::NIGHT,
        phase: 0.75,
    };

    /// The day's cycle standing still there.
    pub fn at(phase: f32) -> Self {
        Self {
            look: Look::cycle(phase),
            phase,
        }
    }
}

/// How dark it is (0 day, 1 night): how much `night`'s lamps and windows glow.
#[derive(Resource, Default)]
pub struct Darkness(pub f32);

/// The bloom's strength by day and added at night.
const BLOOM: (f32, f32) = (0.04, 0.2);
/// The bloom's first (finest) level's height (px) for a picture this tall: about a
/// quarter of it, a power of two, from 256 to bevy's default. Bevy's default would make it
/// half the height on a picture of 1080 rows (4K at half the resolution), whose first
/// pass then writes four times the pixels of this, for a glow round the lamps only a
/// little sharper; much less than a quarter and small bright lights would flicker in the
/// bloom (its first pass skips texels).
fn bloom_mip(height: u32) -> u32 {
    let quarter = (height / 4).max(1);
    (1 << quarter.ilog2()).clamp(256, Bloom::NATURAL.max_mip_dimension)
}

/// The grade's numbers, as the shader reads them (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default, PartialEq, Debug)]
#[extract_app(RenderApp)]
pub struct Grade {
    /// Tint times exposure (rgb).
    pub(crate) tint: Vec4,
    /// What the bright upper part of the picture (the sky) is multiplied by (rgb), and
    /// how much (a).
    pub(crate) sky: Vec4,
    /// Added to the shadows in linear light (rgb); saturation (a).
    pub(crate) lift: Vec4,
    /// S-curve (0 none, 1 a full smoothstep), vignette, grain, seconds (for the grain).
    pub(crate) look: Vec4,
    /// Split toning (perceptual offsets) of the shadows (rgb); black crush (a).
    pub(crate) shadows: Vec4,
    /// Split toning of the highlights (rgb); colour fringes at the edges (a).
    pub(crate) highlights: Vec4,
}

/// The graded tonemapping's pipeline: the HDR picture, its sampler, the grade, and
/// TonyMcMapface's lookup table.
#[derive(Resource)]
struct GradePipeline {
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
    let [lut, lut_sampler] = get_lut_bind_group_layout_entries();
    let layout = BindGroupLayoutDescriptor::new(
        "grade_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<Grade>(true),
                lut,
                lut_sampler,
            ),
        ),
    );
    commands.insert_resource(GradePipeline {
        layout,
        // Nearest, as bevy's tonemapping and the grade's pass sampled.
        sampler: device.create_sampler(&SamplerDescriptor::default()),
        fullscreen_shader: fullscreen_shader.clone(),
        fragment_shader: bevy::asset::load_embedded_asset!(assets.as_ref(), "shaders/grade.wesl"),
    });
}

impl SpecializedRenderPipeline for GradePipeline {
    /// The picture's format.
    type Key = TextureFormat;

    fn specialize(&self, format: Self::Key) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("grade".into()),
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

#[derive(Component)]
struct GradePipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<GradePipeline>>,
    pipeline: Res<GradePipeline>,
    views: Query<(Entity, &ExtractedView), With<Grade>>,
) {
    for (entity, view) in &views {
        let id = pipelines.specialize(&cache, &pipeline, view.target_format);
        commands.entity(entity).insert(GradePipelineId(id));
    }
}

/// Tonemaps and grades the picture in one pass (in place of bevy's tonemapping, which the
/// camera's `Tonemapping::None` turns off).
///
/// Only on a view that has the grade now: taking `Grade` off the camera (post-processing
/// off) takes it off the render world's view, but not the `GradePipelineId` and the
/// uniform's index put there, and the pipeline is for the HDR picture that is gone then
/// (wgpu refuses the pass, and a rendering error quits the game).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn graded(
    view: ViewQuery<(&ViewTarget, &GradePipelineId, &DynamicUniformIndex<Grade>), With<Grade>>,
    pipeline: Res<GradePipeline>,
    cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<Grade>>,
    images: Res<RenderAssets<GpuImage>>,
    luts: Res<TonemappingLuts>,
    fallback: Res<FallbackImage>,
    mut kept: Local<KeptBindGroups<GradeBinds>>,
    mut ctx: RenderContext,
) {
    let (target, id, index) = view.into_inner();
    let (Some(render_pipeline), Some(grade)) = (
        cache.get_render_pipeline(id.0),
        uniforms.uniforms().binding(),
    ) else {
        return;
    };
    let (lut, lut_sampler) =
        get_lut_bindings(&images, &luts, &Tonemapping::TonyMcMapface, &fallback);
    let post_process = target.post_process_write();
    let binds = (
        post_process.source.id(),
        (uniforms.uniforms().buffer()).map(|buffer| buffer.id()),
        lut.id(),
        lut_sampler.id(),
    );
    let bind_group = kept.get_or_make(binds, || {
        ctx.render_device().create_bind_group(
            "grade",
            &cache.get_bind_group_layout(&pipeline.layout),
            &BindGroupEntries::sequential((
                post_process.source,
                &pipeline.sampler,
                grade,
                lut,
                lut_sampler,
            )),
        )
    });
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let time_span = diagnostics.time_span(ctx.command_encoder(), "tonemapping and grade");
    {
        let mut pass = ctx
            .command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("tonemapping and grade"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: post_process.destination,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations::default(),
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(render_pipeline);
        pass.set_bind_group(0, bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }
    time_span.end(ctx.command_encoder());
}

/// What the grade's bind group binds that can change: the picture read (one of the
/// view's two, in turn), the uniforms' buffer, the look-up table and its sampler.
type GradeBinds = (TextureViewId, Option<BufferId>, TextureViewId, SamplerId);

/// Bind groups kept from frame to frame by what they bind (`K`, ids): one is made only for
/// something new (a picture made again at another size, a buffer grown), the oldest of
/// more than `KEPT` dropped. A pass's bind groups were made anew every frame.
pub(crate) struct KeptBindGroups<K> {
    kept: Vec<(K, BindGroup)>,
}

impl<K> Default for KeptBindGroups<K> {
    fn default() -> Self {
        Self { kept: Vec::new() }
    }
}

/// How many `KeptBindGroups` keeps: a view's post-processing reads its two pictures in
/// turn.
const KEPT: usize = 2;

impl<K: PartialEq> KeptBindGroups<K> {
    /// The bind group of `binds`, made with `make` if it isn't kept.
    pub(crate) fn get_or_make(&mut self, binds: K, make: impl FnOnce() -> BindGroup) -> &BindGroup {
        let i = match self.kept.iter().position(|(k, _)| *k == binds) {
            Some(i) => i,
            None => {
                if self.kept.len() >= KEPT {
                    self.kept.remove(0);
                }
                self.kept.push((binds, make()));
                self.kept.len() - 1
            }
        };
        &self.kept[i].1
    }
}

/// A time of day: the grade and the lights.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub grade: Grade,
    /// The sun's colour (rgb) and its illuminance as a share of `SUN` (a).
    pub sun: Vec4,
    /// The ambient light's colour (rgb) and its brightness as a share of `AMBIENT` (a).
    pub ambient: Vec4,
    /// What the sky dome, the fog and the clear colour are multiplied by (rgb).
    pub sky: Vec4,
}

impl Look {
    /// Midday: warm sun, cool sky light, teal and orange, hard contrast.
    pub const DAY: Self = Self {
        grade: Grade {
            tint: Vec4::new(1.04, 1.0, 0.95, 0.0),
            sky: Vec4::new(0.82, 0.97, 1.0, 0.45),
            lift: Vec4::new(0.0, 0.0, 0.0, 0.88),
            look: Vec4::new(0.55, 0.32, 0.004, 0.0),
            shadows: Vec4::new(-0.045, 0.01, 0.045, 0.035),
            highlights: Vec4::new(0.035, 0.01, -0.035, 0.0025),
        },
        sun: Vec4::new(1.0, 0.95, 0.86, 1.15),
        ambient: Vec4::new(0.8, 0.95, 1.1, 0.85),
        sky: Vec4::ONE,
    };
    /// The day in a shop's scene: a room gets less of the sky's light.
    const ROOM: Self = Self {
        ambient: Vec4::new(0.8, 0.95, 1.1, 0.394),
        ..Self::DAY
    };
    /// Golden hour: a low orange sun, a darker, warmer picture, the sky going orange.
    pub const DUSK: Self = Self {
        grade: Grade {
            tint: Vec4::new(1.03, 0.9, 0.78, 0.0),
            sky: Vec4::new(1.2, 0.72, 0.55, 0.6),
            lift: Vec4::new(0.006, 0.002, 0.008, 0.92),
            look: Vec4::new(0.45, 0.36, 0.006, 0.0),
            shadows: Vec4::new(-0.02, 0.0, 0.04, 0.03),
            highlights: Vec4::new(0.05, 0.01, -0.04, 0.0025),
        },
        sun: Vec4::new(1.0, 0.72, 0.5, 0.8),
        ambient: Vec4::new(0.75, 0.68, 0.85, 0.42),
        sky: Vec4::new(0.95, 0.8, 0.72, 1.0),
    };
    /// Moonlight: weak, cold light, a deep blue sky and fog, faint shadows; the grade only
    /// cools and washes it out, so lamps and windows keep their colour.
    pub const NIGHT: Self = Self {
        grade: Grade {
            tint: Vec4::new(0.85, 0.92, 1.08, 0.0),
            sky: Vec4::new(1.0, 1.0, 1.0, 0.0),
            lift: Vec4::new(0.001, 0.003, 0.008, 0.6),
            look: Vec4::new(0.35, 0.5, 0.012, 0.0),
            shadows: Vec4::new(-0.01, 0.0, 0.025, 0.02),
            highlights: Vec4::new(0.0, 0.0, 0.0, 0.002),
        },
        sun: Vec4::new(0.55, 0.68, 1.0, 0.07),
        ambient: Vec4::new(0.5, 0.62, 1.0, 0.2),
        sky: Vec4::new(0.07, 0.1, 0.2, 1.0),
    };
    /// Before sunrise: cooler and pinker than dusk.
    pub const DAWN: Self = Self {
        grade: Grade {
            tint: Vec4::new(0.82, 0.74, 0.78, 0.0),
            sky: Vec4::new(1.05, 0.78, 0.85, 0.5),
            lift: Vec4::new(0.006, 0.005, 0.012, 0.85),
            look: Vec4::new(0.35, 0.36, 0.006, 0.0),
            shadows: Vec4::new(-0.015, 0.0, 0.035, 0.025),
            highlights: Vec4::new(0.035, 0.0, -0.01, 0.0025),
        },
        sun: Vec4::new(1.0, 0.7, 0.6, 0.6),
        ambient: Vec4::new(0.7, 0.72, 0.95, 0.42),
        sky: Vec4::new(0.7, 0.62, 0.72, 1.0),
    };

    fn mix(self, other: Self, t: f32) -> Self {
        let (a, b) = (self.grade, other.grade);
        Self {
            grade: Grade {
                tint: a.tint.lerp(b.tint, t),
                sky: a.sky.lerp(b.sky, t),
                lift: a.lift.lerp(b.lift, t),
                look: a.look.lerp(b.look, t),
                shadows: a.shadows.lerp(b.shadows, t),
                highlights: a.highlights.lerp(b.highlights, t),
            },
            sun: self.sun.lerp(other.sun, t),
            ambient: self.ambient.lerp(other.ambient, t),
            sky: self.sky.lerp(other.sky, t),
        }
    }

    /// The look that far through the day (`Clock`), blended between the times of day.
    pub fn cycle(phase: f32) -> Self {
        const KEYS: [(f32, Look); 8] = [
            (0.0, Look::DAWN),
            (0.1, Look::DAY),
            (0.38, Look::DAY),
            (0.5, Look::DUSK),
            (0.58, Look::NIGHT),
            (0.9, Look::NIGHT),
            (0.97, Look::DAWN),
            (1.0, Look::DAWN),
        ];
        let phase = phase.rem_euclid(1.0);
        let next = KEYS
            .iter()
            .position(|&(at, _)| at > phase)
            .unwrap_or(KEYS.len() - 1);
        let (a, from) = KEYS[next - 1];
        let (b, to) = KEYS[next];
        let t = ((phase - a) / (b - a)).clamp(0.0, 1.0);
        from.mix(to, t * t * (3.0 - 2.0 * t))
    }

    /// How dark it is with this look (0 by day, 1 at night), from the sun's strength.
    pub fn darkness(&self) -> f32 {
        let (day, night) = (Self::DUSK.sun.w + 0.1, Self::NIGHT.sun.w);
        ((day - self.sun.w) / (day - night)).clamp(0.0, 1.0)
    }

    /// The time of day's look with the sun and the moon where they stand, and the weather over
    /// it.
    fn under(mut self, daylight: &Daylight, weather: &crate::weather::Conditions) -> Self {
        if daylight.moonlight {
            self.sun = Self::NIGHT.sun;
        }
        let clear = self.sun.w;
        let mut look = crate::weather::look::weathered(self, weather);
        let shining = look.sun.w / clear;
        look.sun.w *= daylight.strength * daylight.gain;
        look.ambient.w *= daylight.sky_gain;
        look.bounced(daylight.bounce * shining);
        look
    }

    /// Light thrown back by sunlit ground onto what's in the shade (`share`, 0..1): as much
    /// again as the sky's, and warm, so that walls facing away from a high sun keep their
    /// colours through the day's hard contrast; the sun a little weaker, so what it lights
    /// stays about as bright.
    fn bounced(&mut self, share: f32) {
        let warm = Vec3::new(1.05, 0.95, 0.9);
        let color = self.ambient.truncate().lerp(warm, 0.6 * share);
        self.ambient = color.extend(self.ambient.w * (1.0 + share));
        self.sun.w *= 1.0 - 0.1 * share;
    }

    /// The sun's, the ambient light's and the sky's colour and strength without the grade
    /// (post-processing off): the look's against the day's, with the grade's tint and
    /// exposure in them, so the plain day's lights stay as they are (all ones) and the
    /// rest of the day darkens and colours the scene from there.
    pub fn ungraded(&self) -> (Vec4, Vec4, Vec4) {
        let tint = |v: Vec4, day: Vec4| {
            let ratio = v / day;
            let tint = self.grade.tint.truncate() / Self::DAY.grade.tint.truncate();
            (ratio.truncate() * tint).extend(ratio.w)
        };
        (
            tint(self.sun, Self::DAY.sun),
            tint(self.ambient, Self::DAY.ambient),
            tint(self.sky, Self::DAY.sky),
        )
    }
}

/// Runs the clock (or takes the server's), puts the grade on the 3D camera (or takes it off with
/// post-processing off) and sets the lights.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn apply(
    mut commands: Commands,
    graphics: Res<Graphics>,
    (time, real): (Res<Time>, Res<Time<Real>>),
    connection: Option<Res<crate::net::Connection>>,
    away: Option<Res<crate::car::Away>>,
    mut clock: ResMut<Clock>,
    (fixed, compass): (Res<Fixed>, Res<Compass>),
    mut darkness: ResMut<Darkness>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear: ResMut<ClearColor>,
    dome: Option<Res<crate::sky::SkyMaterial>>,
    mut domes: ResMut<Assets<crate::sky::DomeMaterial>>,
    weather: Option<Res<crate::weather::look::Shown>>,
    mut suns: Query<(&mut DirectionalLight, &mut Transform)>,
    mut fogs: Query<&mut DistanceFog>,
    mut cameras: Query<
        (Entity, &Camera, Option<&mut Grade>, Option<&mut Bloom>),
        With<crate::camera::ChaseCamera>,
    >,
) {
    let server = (connection.as_ref()).and_then(|connection| connection.daytime);
    clock.0 = match server {
        Some(daytime) => daytime.phase(real.elapsed_secs_f64()),
        None => (clock.0 + time.delta_secs() / LOCAL_DAY).fract(),
    };
    let away = away.is_some_and(|away| away.0);
    // By steps of the day: between two of them nothing here changes, so nothing is written.
    let (look, daylight) = match fixed.0 {
        _ if away => (Look::ROOM, Daylight::fixed()),
        Some(held) => (held.look, Daylight::at(held.phase, &compass)),
        None => {
            let phase = crate::sun::stepped(clock.0);
            (Look::cycle(phase), Daylight::at(phase, &compass))
        }
    };
    // The weather over the time of day (the lamps' darkness from the time of day's own
    // sun, so an overcast noon doesn't light them all).
    let weather = weather.map_or(crate::weather::look::Shown::default().0, |w| w.0);
    let dark = crate::weather::look::darkness(look.darkness(), &weather);
    let look = look.under(&daylight, &weather);
    let (sun, light, sky) = if graphics.post {
        (look.sun, look.ambient, look.sky)
    } else {
        look.ungraded()
    };
    let color = |v: Vec4| Color::linear_rgb(v.x, v.y, v.z);
    let haze_weathered = crate::weather::look::haze(&weather);
    let haze = Color::from(LinearRgba::from_vec3(haze_weathered * sky.truncate()));
    if clear.0 != haze {
        clear.0 = haze;
    }
    let (clouds, grey) = crate::weather::look::sky_look(&weather);
    let uniforms = crate::sky::SkyUniforms {
        tint: sky.truncate().extend(1.0),
        haze: haze_weathered.extend(grey),
        clouds,
        ..default()
    }
    .lit(&daylight, graphics.post);
    // Towards a low sun the fog takes the sky's glow, so the far land still melts into the
    // sky there. Bevy adds the light's own colour and strength times this.
    let lit = sun.truncate() * SUN * sun.w * Exposure::default().exposure();
    let glow = if daylight.moonlight || daylight.low == 0.0 || lit.min_element() < 1e-3 {
        Color::NONE
    } else {
        let glow = uniforms.glow.truncate() * sky.truncate() * (1.0 - grey);
        Color::from(LinearRgba::from_vec3(
            glow * daylight.low * daylight.strength / lit,
        ))
    };
    for mut fog in &mut fogs {
        if fog.color != haze {
            fog.color = haze;
        }
        if fog.directional_light_color != glow {
            fog.directional_light_color = glow;
            fog.directional_light_exponent = crate::sky::GLOW_POWER;
        }
    }
    if let Some(dome) = dome {
        // One mesh: written when it changes.
        if domes
            .get(&dome.0)
            .is_some_and(|m| m.extension.uniforms != uniforms)
            && let Some(mut material) = domes.get_mut(&dome.0)
        {
            material.extension.uniforms = uniforms;
        }
    }
    let (sun_color, illuminance) = (color(sun), SUN * sun.w);
    for (mut light, mut at) in &mut suns {
        if light.color != sun_color || light.illuminance != illuminance {
            light.color = sun_color;
            light.illuminance = illuminance;
        }
        at.set_if_neq(crate::sun::transform(daylight.light));
    }
    let (sky_color, brightness) = (color(light), AMBIENT * light.w);
    if ambient.color != sky_color || ambient.brightness != brightness {
        ambient.color = sky_color;
        ambient.brightness = brightness;
    }
    if darkness.0 != dark {
        darkness.0 = dark;
    }
    let mut grade = look.grade;
    grade.look.w = time.elapsed_secs_wrapped();
    let bloom = BLOOM.0 + BLOOM.1 * dark;
    for (entity, camera, current, glow) in &mut cameras {
        let height = camera.physical_viewport_size().map_or(1080, |size| size.y);
        let mip = bloom_mip(height);
        match (graphics.post, current, glow) {
            (true, Some(mut current), Some(mut glow)) => {
                *current = grade;
                if glow.intensity != bloom {
                    glow.intensity = bloom;
                }
                if glow.max_mip_dimension != mip {
                    glow.max_mip_dimension = mip;
                }
            }
            (true, _, _) => {
                commands.entity(entity).insert((
                    grade,
                    Bloom {
                        intensity: bloom,
                        max_mip_dimension: mip,
                        ..Bloom::NATURAL
                    },
                    // `graded` tonemaps (and dithers).
                    Tonemapping::None,
                    DebandDither::Disabled,
                ));
            }
            (false, None, None) => {}
            (false, _, _) => {
                // Without HDR the main pass tonemaps, as bevy's default.
                commands
                    .entity(entity)
                    .remove::<(Grade, Bloom, Hdr)>()
                    .insert((Tonemapping::TonyMcMapface, DebandDither::Enabled));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn differ(a: Look, b: Look) -> f32 {
        let (g, h) = (a.grade, b.grade);
        [
            g.tint - h.tint,
            g.sky - h.sky,
            g.lift - h.lift,
            g.look - h.look,
            g.shadows - h.shadows,
            g.highlights - h.highlights,
            a.sun - b.sun,
            a.ambient - b.ambient,
            a.sky - b.sky,
        ]
        .iter()
        .map(|d| d.abs().max_element())
        .fold(0.0, f32::max)
    }

    #[test]
    fn the_bloom_starts_at_a_quarter_of_the_picture() {
        assert_eq!(bloom_mip(2160), 512);
        assert_eq!(bloom_mip(1440), 256);
        assert_eq!(bloom_mip(1080), 256);
        assert_eq!(bloom_mip(720), 256);
        assert_eq!(bloom_mip(4320), 512);
        assert_eq!(bloom_mip(1), 256);
    }

    #[test]
    fn the_cycle_runs_through_dawn_day_dusk_and_night_and_back() {
        for (phase, look) in [
            (0.0, Look::DAWN),
            (0.25, Look::DAY),
            (0.5, Look::DUSK),
            (0.75, Look::NIGHT),
            (1.0, Look::DAWN),
        ] {
            assert!(differ(Look::cycle(phase), look) < 1e-5, "at {phase}");
        }
        // No jumps: a minute of a 24-minute day changes nothing much.
        for i in 0..1440 {
            let (a, b) = (
                Look::cycle(i as f32 / 1440.0),
                Look::cycle((i + 1) as f32 / 1440.0),
            );
            assert!(differ(a, b) < 0.05, "at {i}");
        }
    }

    /// What the sky and the light are, over some frames of the evening: written once a step
    /// of the day (`sun::STEPS`), not a frame, the light where the sun is.
    #[test]
    fn between_two_steps_of_the_day_nothing_is_written() {
        #[derive(Resource, Default)]
        struct Written([u32; 4]);
        #[allow(clippy::type_complexity)]
        fn count(
            moved: Query<(), (With<DirectionalLight>, Changed<Transform>)>,
            lit: Query<(), Changed<DirectionalLight>>,
            fogged: Query<(), Changed<DistanceFog>>,
            mut domes: MessageReader<AssetEvent<crate::sky::DomeMaterial>>,
            mut written: ResMut<Written>,
        ) {
            let dome = domes
                .read()
                .filter(|e| matches!(e, AssetEvent::Modified { .. }));
            let dome = dome.count() as u32;
            let now = [
                moved.iter().count() as u32,
                lit.iter().count() as u32,
                fogged.iter().count() as u32,
                dome.min(1),
            ];
            for (sum, now) in written.0.iter_mut().zip(now) {
                *sum += now;
            }
        }
        const FPS: f32 = 120.0;
        const FRAMES: usize = 600;
        const EVENING: f32 = 0.45;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f32(1.0 / FPS),
            ))
            .init_asset::<crate::sky::DomeMaterial>()
            .init_resource::<Graphics>()
            .init_resource::<GlobalAmbientLight>()
            .init_resource::<ClearColor>()
            .init_resource::<Fixed>()
            .init_resource::<Darkness>()
            .init_resource::<Compass>()
            .init_resource::<Written>()
            .insert_resource(Clock(EVENING))
            .add_systems(PostUpdate, apply)
            .add_systems(Last, count);
        let dome = (app.world_mut())
            .resource_mut::<Assets<crate::sky::DomeMaterial>>()
            .add(crate::sky::DomeMaterial::default());
        app.insert_resource(crate::sky::SkyMaterial(dome));
        crate::spawn_sun(&mut app.world_mut().commands());
        app.world_mut().spawn(DistanceFog::default());
        for _ in 0..3 {
            app.update();
        }
        app.world_mut().resource_mut::<Written>().0 = [0; 4];
        for _ in 0..FRAMES {
            app.update();
        }
        let steps = FRAMES as f32 / FPS / LOCAL_DAY * crate::sun::STEPS;
        for (n, what) in (app.world().resource::<Written>().0).into_iter().zip([
            "the light's place",
            "the light",
            "the fog",
            "the dome",
        ]) {
            assert!(
                (n as f32) < steps + 3.0 && n as f32 > steps - 3.0,
                "{what}: written in {n} frames, {steps} steps"
            );
        }
        let phase = crate::sun::stepped(app.world().resource::<Clock>().0);
        let sun = crate::sun::sun(phase, &Compass::default());
        let at = (app.world_mut())
            .query_filtered::<&Transform, With<DirectionalLight>>()
            .single(app.world())
            .unwrap();
        assert!(at.back().angle_between(sun) < 1e-3);
    }

    /// The sun and the moon change over in the dark: under any weather the light is next to
    /// nothing there, and the ground (the sky's light with it) never darker than at night.
    #[test]
    fn the_ground_darkens_into_the_night_and_no_further() {
        let compass = Compass::default();
        let ground = |phase: f32| {
            let daylight = Daylight::at(phase, &compass);
            let look = Look::cycle(phase).under(&daylight, &clear());
            SUN * look.sun.w * daylight.light.y / std::f32::consts::PI + AMBIENT * look.ambient.w
        };
        let night = ground(0.75);
        // About as bright as with the light from where it is without a time of day.
        assert!((night / 204.0 - 1.0).abs() < 0.1, "{night}");
        for i in 0..2000 {
            let phase = i as f32 / 2000.0;
            assert!(
                ground(phase) > 0.85 * night,
                "at {phase}: {}",
                ground(phase)
            );
        }
    }

    fn clear() -> crate::weather::Conditions {
        crate::weather::look::Shown::default().0
    }

    /// Walls facing away from the sun get about as much light at noon as in the afternoon, and
    /// no bluer; under cloud, at night and without a time of day nothing is added.
    #[test]
    fn shaded_walls_keep_their_colours_all_day() {
        let shade = |phase: f32, weather: &crate::weather::Conditions| {
            Look::cycle(phase)
                .under(&Daylight::at(phase, &Compass::default()), weather)
                .ambient
        };
        let afternoon = shade(10.0 / 24.0, &clear());
        for hour in 9..=15 {
            let at = shade((hour as f32 - 6.0) / 24.0, &clear());
            assert!(at.w > 0.75 * afternoon.w, "at {hour}: {at} for {afternoon}");
            assert!(at.x > 0.9 * at.z, "at {hour}: {at}");
        }
        let mut overcast = clear();
        overcast.cover = 1.0;
        assert!(shade(0.25, &overcast).w < 0.7 * shade(0.25, &clear()).w);
        let mut cloudless = clear();
        cloudless.cover = 0.0;
        assert_eq!(shade(0.75, &cloudless), Look::NIGHT.ambient);
        let fixed = Look::DAY.under(&Daylight::fixed(), &cloudless);
        assert_eq!(fixed.ambient, Look::DAY.ambient);
    }
}
