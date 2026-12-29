//! The sky: a dome around the camera, deep blue overhead fading to a pale haze at the
//! horizon (the fog's colour, so the land melts into it), the sun and the moon with the glow
//! around them and a layer of clouds lit from the sun's side. The clear sky and the clouds'
//! noise are a texture worked out at startup; the sun, the moon and the clouds are drawn by
//! the dome's shader (`shaders/sky.wesl`), the clouds from the noise with the weather's cover,
//! darkness and fog (`weather::look::sky_look`), so neither the time of day nor the weather
//! needs a new texture. Where the sun stands is `sun`'s.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;

use crate::maths::smoothstep;
use crate::sun::Daylight;
use crate::terrain::hash;

/// The haze at the horizon, also the fog's colour (in clear weather).
pub const HAZE: Color = Color::srgb(0.74, 0.83, 0.92);
/// Straight up.
pub const ZENITH: Color = Color::srgb(0.13, 0.38, 0.84);
/// The sun's glow over the sky towards it (linear; it falls off as `GLOW_POWER`): high up,
/// and near the horizon, where it's warm and lights up that side of the sky.
const GLOW_HIGH: Vec3 = Vec3::new(0.18, 0.154, 0.103);
const GLOW_LOW: Vec3 = Vec3::new(0.50, 0.25, 0.07);
/// How the glow falls off with the angle from the sun (the cosine to this power), as in the
/// dome's shader (the fog's too).
pub const GLOW_POWER: f32 = 6.0;
/// The halo close round the sun: how strong, high up and near the horizon (mild, user's
/// decision).
const HALO: (f32, f32) = (0.35, 0.5);
/// How bright the disc is with post-processing (the picture is HDR, and its bloom gives the
/// disc its glare) and without.
const DISC: (f32, f32) = (3.0, 1.0);

/// The dome's radius (m): inside the camera's far plane (1000 m), outside the loaded land.
const RADIUS: f32 = 900.0;
/// The texture: azimuth across, elevation from the zenith (top) to the horizon (bottom).
const WIDTH: usize = 2048;
const HEIGHT: usize = 512;
/// The cloud layer's scale (noise cells per unit of height).
const CLOUD_SCALE: f32 = 1.3;

pub struct SkyPlugin;

/// Where the dome follows the camera: anything moving the camera in `PostUpdate` goes
/// before it (the shots' cameras).
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct FollowCamera;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/sky.wesl");
        app.insert_resource(ClearColor(HAZE))
            .add_plugins(MaterialPlugin::<DomeMaterial>::default())
            .add_systems(Startup, spawn)
            .add_systems(
                PostUpdate,
                follow_camera
                    .in_set(FollowCamera)
                    .before(TransformSystems::Propagate),
            );
    }
}

#[derive(Component)]
struct SkyDome;

/// The dome's material: the standard one (unlit, the texture) with the sky's own
/// fragment shader.
pub type DomeMaterial = ExtendedMaterial<StandardMaterial, SkyLook>;

/// What the dome's shader is told (vectors of four: WebGL 2 wants 16 bytes): written by
/// `grade::apply` when it changes (one mesh).
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub struct SkyUniforms {
    /// The time of day's tint (rgb).
    pub tint: Vec4,
    /// The haze at the horizon under the weather (rgb, linear, before the tint); how
    /// grey the clear sky has gone (a).
    pub haze: Vec4,
    /// The noise level the clouds start at, how dark they are, how much the sun lights
    /// their edges, how much fog hides the sky (`weather::look::sky_look`).
    pub clouds: Vec4,
    /// Towards the sun (xyz, normalised) and its disc's brightness (w).
    pub sun: Vec4,
    /// The sun's glow over the sky (rgb, before the tint) and its halo's strength (a).
    pub glow: Vec4,
    /// Towards the moon (xyz, normalised) and how much it shows (w).
    pub moon: Vec4,
}

impl SkyUniforms {
    /// The sun and the moon as they stand; `hdr`: with post-processing.
    pub fn lit(self, daylight: &Daylight, hdr: bool) -> Self {
        let low = daylight.low;
        let glow = GLOW_HIGH.lerp(GLOW_LOW, low) * daylight.glow;
        let halo = (HALO.0 + (HALO.1 - HALO.0) * low) * daylight.glow;
        Self {
            sun: daylight.sun.extend(if hdr { DISC.0 } else { DISC.1 }),
            glow: glow.extend(halo),
            moon: daylight.moon.extend(daylight.moon_shown),
            ..self
        }
    }
}

impl Default for SkyUniforms {
    /// A clear day's, the sun where it stands without a time of day.
    fn default() -> Self {
        Self {
            tint: Vec4::ONE,
            haze: HAZE.to_linear().to_vec3().extend(0.0),
            clouds: Vec4::new(0.5, 0.0, 1.0, 0.0),
            sun: Vec4::ZERO,
            glow: Vec4::ZERO,
            moon: Vec4::ZERO,
        }
        .lit(&Daylight::fixed(), false)
    }
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct SkyLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: SkyUniforms,
}

impl MaterialExtension for SkyLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/sky.wesl".into()
    }
}

/// The dome's material (`grade` tints it for the time of day and the weather).
#[derive(Resource)]
pub struct SkyMaterial(pub Handle<DomeMaterial>);

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DomeMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let texture = images.add(texture());
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            base_color_texture: Some(texture),
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            ..default()
        },
        extension: SkyLook::default(),
    });
    commands.insert_resource(SkyMaterial(material.clone()));
    commands.spawn((
        SkyDome,
        Mesh3d(meshes.add(dome())),
        MeshMaterial3d(material),
        Transform::default(),
        // (Seen above a quick travel's clouds too.)
        bevy::camera::visibility::RenderLayers::from_layers(&[0, crate::travel::show::ALOFT]),
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

/// Keeps the dome centred on the camera, so it's always as far away, and inside its far
/// plane however far that is (above a quick travel's clouds it sees kilometres).
fn follow_camera(
    cameras: Query<(&Transform, &Projection), (crate::mirrors::MainView, Without<SkyDome>)>,
    mut domes: Query<&mut Transform, With<SkyDome>>,
) {
    let Some((camera, projection)) = cameras.iter().next() else {
        return;
    };
    let far = match projection {
        Projection::Perspective(perspective) => perspective.far,
        _ => PerspectiveProjection::default().far,
    };
    let scale = Vec3::splat((far / PerspectiveProjection::default().far).max(1.0));
    for mut dome in &mut domes {
        dome.translation = camera.translation;
        dome.scale = scale;
    }
}

/// A latitude-longitude sphere cap from a little below the horizon (all haze) to the
/// zenith, with the texture's coordinates linear in azimuth and elevation.
fn dome() -> Mesh {
    const SEGMENTS: usize = 96;
    const RINGS: usize = 40;
    // The bottom ring, below the horizon, so looking down a slope shows no gap.
    let mut elevations = vec![-0.6];
    elevations.extend((0..=RINGS).map(|i| FRAC_PI_2 * i as f32 / RINGS as f32));
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    for &e in &elevations {
        for s in 0..=SEGMENTS {
            let u = s as f32 / SEGMENTS as f32;
            let a = u * TAU;
            let d = Vec3::new(e.cos() * a.cos(), e.sin(), e.cos() * a.sin());
            positions.push((d * RADIUS).to_array());
            normals.push((-d).to_array());
            uvs.push([u, 1.0 - e.max(0.0) / FRAC_PI_2]);
        }
    }
    let row = SEGMENTS as u32 + 1;
    let mut indices = Vec::new();
    for r in 0..elevations.len() as u32 - 1 {
        for s in 0..SEGMENTS as u32 {
            let (a, b) = (r * row + s, (r + 1) * row + s);
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// The sky's texture, in the dome's coordinates: the clear sky's colour (rgb) and the
/// clouds' noise (a, 0..1; a half where there are no clouds to draw).
fn texture() -> Image {
    let mut data = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for j in 0..HEIGHT {
        let e = FRAC_PI_2 * (1.0 - (j as f32 + 0.5) / HEIGHT as f32);
        for i in 0..WIDTH {
            let a = TAU * (i as f32 + 0.5) / WIDTH as f32;
            let d = Vec3::new(e.cos() * a.cos(), e.sin(), e.cos() * a.sin());
            let color = Srgba::from(LinearRgba::from_vec3(sky(d)));
            let [r, g, b, _] = color.to_u8_array();
            let noise = (clouds(d) * 255.0).round().clamp(0.0, 255.0) as u8;
            data.extend([r, g, b, noise]);
        }
    }
    Image::new(
        Extent3d {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn linear(color: Color) -> Vec3 {
    color.to_linear().to_vec3()
}

/// The clear sky's colour (linear) looking along `d`, without the sun.
fn sky(d: Vec3) -> Vec3 {
    // Haze thins quickly above the horizon.
    linear(ZENITH).lerp(linear(HAZE), (-d.y.max(0.0) * 3.2).exp())
}

/// The clouds' noise looking along `d` (0..1): a flat layer, seen in perspective.
fn clouds(d: Vec3) -> f32 {
    let up = d.y.max(0.0);
    if up <= 0.02 {
        return 0.5;
    }
    let p = Vec2::new(d.x, d.z) / up * CLOUD_SCALE;
    // How far apart neighbouring texels land on the layer, so octaves finer than that
    // are left out instead of turning to noise.
    let footprint = CLOUD_SCALE * (FRAC_PI_2 / HEIGHT as f32) / (up * up);
    fbm(p, footprint)
}

/// Fractal value noise, 0..1, leaving out octaves finer than `footprint`.
fn fbm(p: Vec2, footprint: f32) -> f32 {
    let mut sum = 0.0;
    let mut total = 0.0;
    let mut amplitude = 1.0;
    let mut frequency = 1.0;
    for octave in 0..6 {
        // Fade an octave out as its cells shrink towards a texel.
        let keep = smoothstep((0.5, 0.15), footprint * frequency);
        if keep <= 0.0 {
            break;
        }
        // Each octave turned a little so their grids don't line up.
        let q = Vec2::from_angle(octave as f32 * 0.9).rotate(p) * frequency;
        sum += amplitude * keep * value_noise(q, octave);
        total += amplitude * keep;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    // Missing fine octaves leave the average where it was.
    if total > 0.0 { sum / total } else { 0.5 }
}

fn value_noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let (x, y) = (cell.x as i32, cell.y as i32);
    let corner = |dx: i32, dy: i32| {
        let n = (x.wrapping_add(dx) as u32)
            .wrapping_mul(73_856_093)
            .wrapping_add((y.wrapping_add(dy) as u32).wrapping_mul(19_349_663))
            .wrapping_add(seed.wrapping_mul(83_492_791));
        hash(n)
    };
    let s = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let bottom = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * s.x;
    let top = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * s.x;
    bottom + (top - bottom) * s.y
}
