//! How a race's gate looks on the road (`spawn_gate`: the server's gates, `objects`, and
//! the race editor's), and a racer's name marked if they're an AI driver. (Everything
//! else a race shows is the server's view: `race::shown`.)

use crate::maths;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::terrain::Terrain;

/// The gates' posts: how tall, how thick, how far past the road's edge (m); the banner's
/// height and depth.
const POST_HEIGHT: f32 = 5.0;
const POST_RADIUS: f32 = 0.2;
const POST_OUT: f32 = 1.0;
const BANNER: f32 = 0.7;

/// A gate's banner (its posts are its children's siblings: the gate's entity is their
/// parent).
#[derive(Component)]
pub struct Banner;

/// What every gate's posts are made of.
pub struct GateParts {
    post: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

impl GateParts {
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            post: meshes.add(Cylinder::new(POST_RADIUS, POST_HEIGHT)),
            material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.9, 0.9, 0.9),
                ..default()
            }),
        }
    }
}

/// A gate on the road as a race shows it, its middle `at` on a road `width` wide, facing
/// `forward` (a unit vector): two posts past the road's edges and a banner across
/// (`Banner`, in `banner`), standing on the higher side's ground. Its entity, the posts'
/// and banner's parent.
pub fn spawn_gate(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    terrain: &Terrain,
    parts: &GateParts,
    (at, forward, width): (Vec2, Vec2, f32),
    banner: &Handle<StandardMaterial>,
) -> Entity {
    let half = width / 2.0 + POST_OUT;
    let side = Vec2::new(-forward.y, forward.x);
    let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
    let (left, right) = (at - side * half, at + side * half);
    let base = ground(left).max(ground(right));
    let mesh = meshes.add(Cuboid::new(2.0 * half, BANNER, 0.1));
    commands
        .spawn((
            Transform::from_xyz(at.x, base, at.y)
                .with_rotation(Quat::from_rotation_y(maths::atan2(-forward.x, -forward.y))),
            Visibility::default(),
        ))
        .with_children(|parent| {
            for x in [-half, half] {
                parent.spawn((
                    Mesh3d(parts.post.clone()),
                    MeshMaterial3d(parts.material.clone()),
                    Transform::from_xyz(x, POST_HEIGHT / 2.0, 0.0),
                ));
            }
            parent.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(banner.clone()),
                Transform::from_xyz(0.0, POST_HEIGHT - BANNER / 2.0, 0.0),
                NotShadowCaster,
                Banner,
            ));
        })
        .id()
}

/// A racer's name, marked if they're an AI driver.
pub fn marked(name: &str, ai: bool) -> String {
    if ai {
        format!("{name} (AI)")
    } else {
        name.to_string()
    }
}
