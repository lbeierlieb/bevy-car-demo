//! The cloud sea of our own quick travel (the game's, cosmetic; drawn only while our car
//! flies, see `flight`): a layer of cloud between its base (`RocketState::clouds`) and
//! `CLOUD_THICKNESS` above, drawn as its top and its underside, which follow the camera
//! (snapped to their texture's tile, so the pattern stays put), and white all round while
//! the camera is inside it (`Whiteout`, stepped materials swapped, never written).
//!
//! **Above it nothing of the ground is drawn or built** (`Aloft`): the camera sees only
//! the layer `show::ALOFT` (the sky, the sun's light, the clouds, the rocket and the car
//! in it), and the scenery's chunks aren't streamed (`scenery::stream` waits) but over the
//! trip's point (`Aloft::builds`: hanging under the parachute, so the ground is there
//! when it sinks through). The map's groups are fetched round the trip's ends, not under
//! the flight (`map_stream`'s focus, `Connection::trip_from`). The camera follows the
//! rocket from behind along its course (`camera::TripView`).
//!
//! **Kilometres up** the sea is far below the eye: while above it the camera sees to
//! `ALOFT_FAR` (the sky dome grows with the far plane, `sky::follow_camera`), and the fog
//! is the high air's haze (`ALOFT_FOG`, `weather::look`), so the sea fades into it towards
//! the horizon; the sheets are `SPAN` wide, their texture mipmapped (no shimmer far off).

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::flight::{CLOUD_THICKNESS, TRIP};
use super::show::{ALOFT, Rocket};
use crate::camera::{ChaseCamera, TripView};
use crate::maths;
use crate::net::client::{Connection, Leave, Leaving, RemoteCar};

/// Whether the camera is above the cloud sea's middle (nothing of the ground is drawn
/// meanwhile), and whether over the trip's point there (its ground is built all the same).
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct Aloft {
    pub above: bool,
    pub over_point: bool,
}

impl Aloft {
    /// Whether the scenery's chunks round the camera are built: not above the clouds but
    /// over the trip's point.
    pub fn builds(&self) -> bool {
        !self.above || self.over_point
    }
}

/// Above the clouds: how far the camera sees (m), and the high air's haze (its start and
/// end, m).
pub const ALOFT_FAR: f32 = 60_000.0;
pub const ALOFT_FOG: (f32, f32) = (1500.0, 20_000.0);
/// Within this of the trip's point (m, across) the camera is over it.
const OVER_POINT: f32 = 400.0;

/// The layers' size (m, a side), their texture's tile (m), its pixels.
const SPAN: f32 = 100_000.0;
const TILE: f32 = 1200.0;
const TEXELS: u32 = 256;
/// The whiteout's steps of opacity, and its sphere's radius round the eye (m).
const WHITE_STEPS: usize = 8;
const WHITE_RADIUS: f32 = 4.0;

pub struct CloudsPlugin;

impl Plugin for CloudsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Aloft>()
            .init_resource::<TripView>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    follow
                        .after(super::show::Posed)
                        .before(crate::camera::look_from),
                    place.after(crate::camera::follow),
                )
                    .run_if(resource_exists::<Connection>),
            )
            .add_systems(Leave, forget.in_set(Leaving::Gone));
    }
}

#[derive(Resource)]
struct Kit {
    mesh: Handle<Mesh>,
    top: Handle<StandardMaterial>,
    under: Handle<StandardMaterial>,
    white_mesh: Handle<Mesh>,
    whites: Vec<Handle<StandardMaterial>>,
}

/// A layer drawn (its top, or its underside).
#[derive(Component)]
struct Layer {
    top: bool,
}

/// The white round the eye inside the clouds, its step of opacity.
#[derive(Component)]
struct Whiteout(usize);

/// The cloud sea's entities: its layers and the whiteout.
type OurClouds = Or<(With<Layer>, With<Whiteout>)>;

/// Our flight's cloud sea, as of this frame: its base and top (m), none without a flight.
#[derive(Resource, Default, Clone, Copy)]
struct Sea(Option<(f32, f32)>);

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut image = texture();
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        anisotropy_clamp: 8,
        ..ImageSamplerDescriptor::linear()
    });
    let texture = images.add(image);
    let layer = |color: Color| StandardMaterial {
        base_color: color,
        base_color_texture: Some(texture.clone()),
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        cull_mode: None,
        double_sided: true,
        ..default()
    };
    // (Unlit: sunlit tops are white whatever the sun's tint; the billows' shading is the
    // texture's.)
    let top = materials.add(StandardMaterial {
        unlit: true,
        ..layer(Color::srgb(1.0, 1.0, 1.0))
    });
    let under = materials.add(StandardMaterial {
        unlit: true,
        ..layer(Color::srgb(0.62, 0.64, 0.68))
    });
    let whites = (1..=WHITE_STEPS)
        .map(|step| {
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.92, 0.93, 0.95, step as f32 / WHITE_STEPS as f32),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })
        })
        .collect();
    commands.insert_resource(Kit {
        mesh: meshes.add(sheet()),
        top,
        under,
        white_mesh: meshes.add(Sphere::new(WHITE_RADIUS).mesh().ico(2).unwrap()),
        whites,
    });
    commands.init_resource::<Sea>();
}

/// A square sheet `SPAN` wide facing up, its texture repeating every `TILE`.
fn sheet() -> Mesh {
    let h = SPAN / 2.0;
    let r = SPAN / TILE / 2.0;
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-h, 0.0, -h], [h, 0.0, -h], [h, 0.0, h], [-h, 0.0, h]],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 4])
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[-r, -r], [r, -r], [r, r], [-r, r]],
    )
    .with_inserted_indices(Indices::U32(vec![0, 2, 1, 0, 3, 2]))
}

/// Billows: white, darker in the creases (soft noise on a wrapping lattice), with its
/// mipmaps (each level the mean of the last's squares of four, in linear light).
fn texture() -> Image {
    let n = TEXELS;
    let mut level: Vec<f32> = Vec::with_capacity((n * n) as usize);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let noise = crate::spray::noise;
            let billows = 0.3 * noise(u, v, 3)
                + 0.25 * noise(u, v, 7)
                + 0.2 * noise(u, v, 16)
                + 0.15 * noise(u, v, 32)
                + 0.1 * noise(u, v, 64);
            let shade = (0.68 + 0.5 * billows).min(1.0);
            level.push(Color::srgb(shade, shade, shade).to_linear().red);
        }
    }
    let mut data = Vec::new();
    let mut side = n;
    let mut levels = 0;
    loop {
        for &linear in &level {
            let srgb = Color::linear_rgb(linear, linear, linear).to_srgba().red;
            let c = (srgb * 255.0).round() as u8;
            data.extend_from_slice(&[c, c, c, 255]);
        }
        levels += 1;
        if side == 1 {
            break;
        }
        let half = side / 2;
        let at = |x: u32, y: u32| level[(y * side + x) as usize];
        level = (0..half * half)
            .map(|k| {
                let (x, y) = (2 * (k % half), 2 * (k / half));
                (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0
            })
            .collect();
        side = half;
    }
    let mut image = Image::new(
        Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data[..(n * n * 4) as usize].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = levels;
    image.data = Some(data);
    image
}

/// Our flight's sea (from our car's rocket), the camera's view along its course
/// (`TripView`), and the layers made or gone with it.
#[allow(clippy::too_many_arguments)]
fn follow(
    mut commands: Commands,
    connection: Res<Connection>,
    kit: Res<Kit>,
    mut sea: ResMut<Sea>,
    mut view: ResMut<TripView>,
    rockets: Query<&Rocket>,
    cars: Query<&RemoteCar>,
    layers: Query<Entity, OurClouds>,
) {
    let ours = (rockets.iter()).find(|rocket| {
        cars.get(rocket.car)
            .is_ok_and(|car| Some(car.id) == connection.car)
    });
    let flying = ours.filter(|rocket| rocket.clock < TRIP);
    let wanted = flying.map(|rocket| (rocket.clouds, rocket.clouds + CLOUD_THICKNESS));
    // The course: from where it started to the point.
    let course = (connection.trip_from.zip(connection.trip))
        .map(|(from, to)| to - from)
        .filter(|way| way.length() > 1.0)
        .map(|way| maths::atan2(-way.x, -way.y));
    let trip = TripView {
        on: flying.is_some(),
        course: course.filter(|_| flying.is_some()),
    };
    view.set_if_neq(trip);
    match (sea.0, wanted) {
        (None, Some(_)) => {
            for top in [true, false] {
                commands.spawn((
                    Layer { top },
                    Mesh3d(kit.mesh.clone()),
                    MeshMaterial3d(if top {
                        kit.top.clone()
                    } else {
                        kit.under.clone()
                    }),
                    Transform::default(),
                    NotShadowCaster,
                    NotShadowReceiver,
                    RenderLayers::from_layers(&[0, ALOFT]),
                ));
            }
            commands.spawn((
                Whiteout(0),
                Mesh3d(kit.white_mesh.clone()),
                MeshMaterial3d(kit.whites[0].clone()),
                Transform::default(),
                Visibility::Hidden,
                NotShadowCaster,
                NotShadowReceiver,
                RenderLayers::from_layers(&[0, ALOFT]),
            ));
        }
        (Some(_), None) => {
            for entity in &layers {
                commands.entity(entity).try_despawn();
            }
        }
        _ => {}
    }
    sea.0 = wanted;
}

/// The layers under and over the camera where it is (after it's placed), the white round
/// it inside, and whether it's above (`Aloft`: the camera's layers switched).
#[allow(clippy::type_complexity)]
fn place(
    sea: Res<Sea>,
    kit: Res<Kit>,
    connection: Res<Connection>,
    mut aloft: ResMut<Aloft>,
    mut cameras: Query<
        (&Transform, &mut RenderLayers, &mut Projection),
        (With<ChaseCamera>, Without<Layer>, Without<Whiteout>),
    >,
    mut layers: Query<(&Layer, &mut Transform), Without<Whiteout>>,
    mut whites: Query<
        (
            &mut Whiteout,
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        Without<Layer>,
    >,
) {
    let Ok((camera, mut seen, mut projection)) = cameras.single_mut() else {
        return;
    };
    let eye = camera.translation;
    let high = sea.0.is_some_and(|(base, top)| eye.y > (base + top) / 2.0);
    let over_point =
        high && (connection.trip).is_some_and(|point| point.distance(eye.xz()) < OVER_POINT);
    if aloft.above != high {
        let wanted = if high {
            RenderLayers::layer(ALOFT)
        } else {
            crate::main_layers()
        };
        *seen = wanted;
        set_far(&mut projection, high);
    }
    aloft.set_if_neq(Aloft {
        above: high,
        over_point,
    });
    let Some((base, top)) = sea.0 else {
        return;
    };
    // (Snapped to the tile, so the billows stay where they are as the sheet moves.)
    let snap = |x: f32| (x / TILE).round() * TILE;
    for (layer, mut transform) in &mut layers {
        let y = if layer.top { top } else { base };
        transform.set_if_neq(Transform::from_xyz(snap(eye.x), y, snap(eye.z)));
    }
    // Inside: whiter the deeper in.
    let depth = ((eye.y - base).min(top - eye.y) / (CLOUD_THICKNESS / 2.0)).clamp(-1.0, 1.0);
    let step = if depth > 0.0 {
        ((depth * WHITE_STEPS as f32).ceil() as usize).clamp(1, WHITE_STEPS)
    } else {
        0
    };
    for (mut white, mut transform, mut visibility, mut material) in &mut whites {
        transform.set_if_neq(Transform::from_translation(eye));
        visibility.set_if_neq(if step > 0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if step > 0 && white.0 != step {
            white.0 = step;
            material.0 = kit.whites[step - 1].clone();
        }
    }
}

/// The camera's far plane: `ALOFT_FAR` above the clouds, bevy's own else.
fn set_far(projection: &mut Projection, aloft: bool) {
    if let Projection::Perspective(perspective) = projection {
        perspective.far = if aloft {
            ALOFT_FAR
        } else {
            PerspectiveProjection::default().far
        };
    }
}

/// Leaving: no clouds, the camera's layers and far plane as ever.
fn forget(
    mut commands: Commands,
    mut sea: ResMut<Sea>,
    mut aloft: ResMut<Aloft>,
    mut view: ResMut<TripView>,
    mut cameras: Query<(&mut RenderLayers, &mut Projection), With<ChaseCamera>>,
    layers: Query<Entity, OurClouds>,
) {
    for entity in &layers {
        commands.entity(entity).try_despawn();
    }
    sea.0 = None;
    *view = TripView::default();
    if aloft.above {
        for (mut seen, mut projection) in &mut cameras {
            *seen = crate::main_layers();
            set_far(&mut projection, false);
        }
    }
    *aloft = Aloft::default();
}
