//! The water's surface: lakes and waterways as meshes of their own per chunk
//! (`Terrain::water_mesh`, streamed with the rest by `scenery`), drawn with a material of
//! their own (`shaders/water.wesl`, an extension of the standard material, so they're lit,
//! shaded and fogged like everything else): ripples from a few layers of moving noise
//! (along a waterway's flow, a breeze on lakes), the sky reflected by Fresnel (much more
//! at low angles; more on waterways, so narrow ones read as water), the sun's glint, a
//! bright line at the waterline and a wet band on the bank. Lakes are tinted from the bed
//! in the shallows to dark blue-green away from the shore; waterways are clear, the bed
//! seen through blue-green water by its depth, their ripples finer the narrower they are.
//! Works on WebGL 2: no depth prepass, no storage buffers, uniforms in `Vec4`s.
//!
//! `Graphics::water`: detailed has every ripple layer and the glint; simple (the web's
//! default) two layers, no glint, still the Fresnel, the tint, the line and the band.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::graphics::{Buildings as Detail, Graphics};

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterLook>;

/// The water is drawn before everything else that's blended, as if this much (m) farther
/// from the camera than it is: more than the far plane's 1000 m. Blended things are drawn
/// in the order of their meshes' middles, farthest first, and don't write depth: a
/// chunk's water, its middle nearer the camera than a name tag, a ghost car or a marker
/// standing in front of the far part of it, was drawn after them, over them. The water
/// lies on the ground and the camera is never under it, so whatever else is blended and
/// isn't hidden by something solid is in front of it.
pub const DRAWN_FIRST: f32 = -4096.0;

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/water.wesl");
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, look);
    }
}

/// The one water material every chunk's surface shares.
#[derive(Resource)]
pub struct Water(pub Handle<WaterMaterial>);

/// What the shader is told (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct Uniforms {
    /// The sky straight up and at the horizon as the dome draws them (rgb, linear).
    pub zenith: Vec4,
    pub haze: Vec4,
    /// Towards the sun, at night the moon (xyz), and its glint's strength (w: 0 for none).
    pub sun: Vec4,
    /// The sun's colour (rgb); ripple layers (w).
    pub light: Vec4,
    /// Towards the sun itself (xyz), and its glow over the sky as the dome draws it (rgb).
    pub glow_from: Vec4,
    pub glow: Vec4,
}

/// How far a number of the water's look moves before it's told (a colour's, or the sun's
/// place's: a fifth of a degree), so the sun's steps don't each write the material.
const STEP: f32 = 0.0035;

impl Uniforms {
    /// Whether `now` looks any different.
    fn moved(&self, now: &Self) -> bool {
        [
            self.zenith - now.zenith,
            self.haze - now.haze,
            self.sun - now.sun,
            self.light - now.light,
            self.glow_from - now.glow_from,
            self.glow - now.glow,
        ]
        .iter()
        .any(|d| d.abs().max_element() > STEP)
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WaterLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: Uniforms,
}

impl MaterialExtension for WaterLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/water.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The material's `depth_bias` is only for the drawing order (`DRAWN_FIRST`): the
    /// standard material also makes it the pipeline's depth bias, which would put the
    /// water behind the ground.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
            depth_stencil.bias.constant = 0;
        }
        Ok(())
    }
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<WaterMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::linear_rgb(0.02, 0.05, 0.05),
            perceptual_roughness: 0.35,
            reflectance: 0.0,
            alpha_mode: AlphaMode::Blend,
            depth_bias: DRAWN_FIRST,
            ..default()
        },
        extension: WaterLook::default(),
    });
    commands.insert_resource(Water(material));
}

/// Follows the sky (the dome's tint for the time of day), the sun and the setting: the
/// material written at most every `wind::TOLD_EVERY` (the day's light changes a little
/// with every step, and a material written makes bevy prepare every chunk's water again),
/// at once when the setting changed.
#[allow(clippy::too_many_arguments)]
fn look(
    time: Res<Time>,
    water: Option<Res<Water>>,
    graphics: Option<Res<Graphics>>,
    dome: Option<Res<crate::sky::SkyMaterial>>,
    domes: Res<Assets<crate::sky::DomeMaterial>>,
    suns: Query<(&DirectionalLight, &Transform)>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    mut written: Local<Option<(f32, bool)>>,
) {
    let Some(water) = water else {
        return;
    };
    let now = time.elapsed_secs();
    let detailed = graphics.is_none_or(|g| g.water == Detail::Detailed);
    if written
        .is_some_and(|(at, was)| was == detailed && now >= at && now < at + crate::wind::TOLD_EVERY)
    {
        return;
    }
    // The sky as the dome draws it: its tint, and the haze and the grey of the weather.
    let sky = dome
        .and_then(|dome| domes.get(&dome.0))
        .map_or(crate::sky::SkyUniforms::default(), |m| m.extension.uniforms);
    let (glow_from, glow) = (sky.sun, sky.glow.truncate() * (1.0 - sky.haze.w));
    let haze = sky.haze.truncate();
    let zenith = crate::sky::ZENITH
        .to_linear()
        .to_vec3()
        .lerp(haze, sky.haze.w);
    let sky = |c: Vec3| (c * sky.tint.truncate()).extend(1.0);
    let (color, strength, from) =
        (suns.iter().next()).map_or((Vec4::ONE, 1.0, Vec3::Y), |(sun, at)| {
            (
                sun.color.to_linear().to_vec4(),
                sun.illuminance / crate::grade::SUN,
                at.back().as_vec3(),
            )
        });
    // The light comes from no lower than `sun::LOWEST`; the glint lies under the disc.
    let from = match glow_from.truncate() {
        sun if from.dot(sun) > 0.95 => sun,
        _ => from,
    };
    let uniforms = Uniforms {
        zenith: sky(zenith),
        haze: sky(haze),
        sun: from.extend(if detailed { strength } else { 0.0 }),
        light: color.truncate().extend(if detailed { 4.0 } else { 2.0 }),
        glow_from,
        glow: sky(glow),
    };
    if materials
        .get(&water.0)
        .is_some_and(|m| m.extension.uniforms.moved(&uniforms))
        && let Some(mut material) = materials.get_mut(&water.0)
    {
        material.extension.uniforms = uniforms;
        *written = Some((now, detailed));
    }
}
