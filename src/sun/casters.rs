//! What the sun's cascades draw under a low sun, kept to what can throw a shadow into the
//! picture. Bevy draws every caster in a cascade's box and all the way from it towards the
//! sun. The box goes as far under the ground as over it: with the sun low that way runs
//! close along the ground, and the lower half of the box takes in every house, tree and
//! parked car for hundreds of metres, whose shadows end long before the picture. So the
//! box's lower side is moved up to the lowest ground the cascade can see (`lowest_seen`),
//! before bevy looks for the casters in it, from the land looked up at the same few points of
//! the view every frame. The shadows in the picture are the same.

use bevy::camera::primitives::CascadesFrusta;
use bevy::light::{CascadeShadowConfig, SimulationLightSystems};
use bevy::math::Vec3A;
use bevy::prelude::*;
use bevy::shape::HalfSpace;

use crate::terrain::Terrain;

pub(super) struct CastersPlugin;

impl Plugin for CastersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            bound
                .after(SimulationLightSystems::UpdateLightFrusta)
                .before(SimulationLightSystems::CheckLightVisibility),
        );
    }
}

/// Where the land is looked up: so many steps out to the far end of the shadows, at so many
/// points across the view each (some 15 m apart at the far end).
const OUT: usize = 8;
const ACROSS: usize = 7;
/// How much lower than at those points the ground may be between them (m).
const HOLLOW: f32 = 4.0;
/// The lower side of a cascade's box among its frustum's half spaces.
const LOWER: usize = 2;

/// How high along the light's `up` (square to its rays, leaning away from the sun) the lowest
/// ground lies that's among `corners` (the cascade's part of the view) or on the way there
/// from the `eye`, `depth` (m) at most under the eye: what's below it, all of it, throws its
/// shadow onto ground nobody sees.
fn lowest_seen(light: Vec3, up: Vec3, eye: Vec3, corners: [Vec3; 8], depth: f32) -> f32 {
    let toward = light.with_y(0.0).normalize_or_zero();
    let reach = (corners.iter()).fold(0.0_f32, |reach, c| reach.max((c - eye).dot(toward)));
    up.dot(eye) - reach * light.y - depth * up.y
}

/// How far under the `eye` (m) the land gets in the view as far as `corners` (its near ones
/// first, as bevy gives them: bottom right, top right, top left, bottom left).
fn depth(eye: Vec3, corners: &[Vec3; 8], land: impl Fn(f32, f32) -> f32) -> f32 {
    let mut lowest = land(eye.x, eye.z);
    for (right, left) in [(corners[4], corners[7]), (corners[5], corners[6])] {
        for across in 0..ACROSS {
            let far = right.lerp(left, across as f32 / (ACROSS - 1) as f32);
            for out in 1..=OUT {
                let at = eye.lerp(far, out as f32 / OUT as f32);
                lowest = lowest.min(land(at.x, at.z));
            }
        }
    }
    (eye.y - lowest).max(0.0) + HOLLOW
}

fn bound(
    terrain: Option<Res<Terrain>>,
    cameras: Query<(Entity, &GlobalTransform, &Projection), crate::mirrors::MainView>,
    mut suns: Query<(&GlobalTransform, &CascadeShadowConfig, &mut CascadesFrusta)>,
) {
    let Some(terrain) = terrain else {
        return;
    };
    for (camera, at, projection) in &cameras {
        let eye = at.translation();
        for (sun, config, mut frusta) in &mut suns {
            let Some(cascades) = frusta.frusta.get_mut(&camera) else {
                continue;
            };
            let corners = |far: f32| {
                let corners = projection.get_frustum_corners(-config.minimum_distance, -far);
                corners.map(|c| at.transform_point(c.into()))
            };
            let Some(&end) = config.bounds.last() else {
                continue;
            };
            let depth = depth(eye, &corners(end), |x, z| terrain.drawn_land(x, z));
            let (light, up) = (sun.back().as_vec3(), sun.up().as_vec3());
            for (frustum, &far) in cascades.iter_mut().zip(&config.bounds) {
                let corners = corners(far);
                let lowest = lowest_seen(light, up, eye, corners, depth);
                let side = &mut frustum.0.half_spaces[LOWER];
                if side.d() > -lowest {
                    *side = HalfSpace::new(Vec3A::from(up).extend(-lowest));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On flat ground: whatever throws a shadow onto ground in the cascade's part of the view
    /// lies above the bound, wherever the sun and the camera look; far off towards a low sun
    /// houses are under it.
    #[test]
    fn only_what_cant_shade_the_picture_is_left_out() {
        let eye = Vec3::new(3000.0, 102.0, -2000.0);
        let mut dropped = 0;
        for heading in 0..12 {
            for height in [10.0_f32, 20.0, 60.0] {
                let height = height.to_radians();
                let light = Vec3::new(height.cos(), height.sin(), 0.0);
                let up = super::super::transform(light).up().as_vec3();
                let view = Transform::from_translation(eye).with_rotation(Quat::from_rotation_y(
                    heading as f32 * std::f32::consts::FRAC_PI_6,
                ));
                let projection = Projection::default();
                let corners = (projection.get_frustum_corners(-0.1, -120.0))
                    .map(|c| view.transform_point(c.into()));
                let lowest = lowest_seen(light, up, eye, corners, 2.0);
                for corner in &corners[4..] {
                    // Seen ground, and the caster's tip that shades it.
                    let seen = eye.lerp(*corner, 0.9).with_y(100.0);
                    for tall in [0.0, 5.0, 30.0] {
                        let tip = seen + light * (tall / light.y);
                        assert!(up.dot(tip) >= lowest - 0.01, "{heading} {height} {tall}");
                    }
                }
                let far = eye.with_y(110.0) + Vec3::X * 400.0;
                dropped += u32::from(up.dot(far) < lowest);
            }
        }
        assert!(dropped >= 24, "{dropped}");
    }

    /// A dip in the land anywhere in the view, as wide as the points are apart, is seen; one
    /// behind the camera isn't looked for.
    #[test]
    fn the_lowest_ground_in_the_view_is_found() {
        let eye = Vec3::new(500.0, 12.0, -300.0);
        let corners =
            (Projection::default().get_frustum_corners(-0.1, -120.0)).map(|c| eye + Vec3::from(c));
        let dip = |x: f32, z: f32| {
            let middle = Vec2::new(x, z);
            depth(eye, &corners, move |x, z| {
                10.0 - 20.0 * f32::from(middle.distance(Vec2::new(x, z)) < 10.0)
            })
        };
        assert_eq!(dip(500.0, 0.0), 2.0 + HOLLOW);
        for (x, z) in [(500.0, -310.0), (470.0, -360.0), (520.0, -415.0)] {
            assert_eq!(dip(x, z), 22.0 + HOLLOW, "{x} {z}");
        }
    }
}
