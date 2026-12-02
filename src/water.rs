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

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::graphics::{Buildings as Detail, Graphics};

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterLook>;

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
    /// Towards the sun (xyz) and its glint's strength (w: 0 for none).
    pub sun: Vec4,
    /// The sun's colour (rgb); ripple layers (w).
    pub light: Vec4,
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
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<WaterMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::linear_rgb(0.02, 0.05, 0.05),
            perceptual_roughness: 0.35,
            reflectance: 0.0,
            alpha_mode: AlphaMode::Blend,
            ..default()
        },
        extension: WaterLook::default(),
    });
    commands.insert_resource(Water(material));
}

/// Follows the sky (the dome's tint for the time of day), the sun and the setting.
fn look(
    water: Option<Res<Water>>,
    graphics: Option<Res<Graphics>>,
    dome: Option<Res<crate::sky::SkyMaterial>>,
    standard: Res<Assets<StandardMaterial>>,
    suns: Query<&DirectionalLight>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let Some(water) = water else {
        return;
    };
    let tint = dome
        .and_then(|dome| standard.get(&dome.0))
        .map_or(Vec4::ONE, |m| m.base_color.to_linear().to_vec4());
    let sky = |c: Color| (c.to_linear().to_vec4() * tint).with_w(1.0);
    let detailed = graphics.is_none_or(|g| g.water == Detail::Detailed);
    let (color, strength) = suns.iter().next().map_or((Vec4::ONE, 1.0), |sun| {
        (
            sun.color.to_linear().to_vec4(),
            sun.illuminance / crate::grade::SUN,
        )
    });
    let uniforms = Uniforms {
        zenith: sky(crate::sky::ZENITH),
        haze: sky(crate::sky::HAZE),
        sun: crate::sky::SUN
            .normalize()
            .extend(if detailed { strength } else { 0.0 }),
        light: color.truncate().extend(if detailed { 4.0 } else { 2.0 }),
    };
    if materials
        .get(&water.0)
        .is_some_and(|m| m.extension.uniforms != uniforms)
        && let Some(mut material) = materials.get_mut(&water.0)
    {
        material.extension.uniforms = uniforms;
    }
}
