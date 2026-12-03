//! Blended (half transparent) meshes that move: name tags, ghost cars, anything else
//! with a blending material.
//!
//! Blended meshes are drawn in the order of their middles, farthest first, none writing
//! depth. Bevy keeps each one's place in that order from when it was last queued: when
//! it came into view, or its mesh or material changed. One that has moved since is still
//! sorted as where it was then (a name tag: where it was spawned; a ghost car: where it
//! became one), so whatever blended lies between there and where it is now is drawn over
//! it. Marking the material's handle changed has it queued again, where it is.

use bevy::pbr::Material;
use bevy::prelude::*;

use crate::visuals::CarMaterial;

pub struct BlendedPlugin;

impl Plugin for BlendedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                sort_again::<StandardMaterial>
                    .before(bevy::pbr::check_entities_needing_specialization::<StandardMaterial>),
                sort_again::<CarMaterial>
                    .before(bevy::pbr::check_entities_needing_specialization::<CarMaterial>),
            )
                .after(bevy::transform::TransformSystems::Propagate),
        );
    }
}

/// Has every blended mesh of this material that moved sorted by where it is now.
fn sort_again<M: Material>(
    materials: Res<Assets<M>>,
    mut moved: Query<&mut MeshMaterial3d<M>, Changed<GlobalTransform>>,
) {
    for mut material in &mut moved {
        let blended = materials.get(&material.0).is_some_and(|m| {
            !matches!(
                m.alpha_mode(),
                AlphaMode::Opaque | AlphaMode::Mask(_) | AlphaMode::AlphaToCoverage
            )
        });
        if blended {
            material.set_changed();
        }
    }
}
