//! The trains drawn in the game: each line's train where the server's clock puts it
//! (`Railway::trains`), at our car's step's time on the server's clock as the remote cars
//! are (`Connection::step_time`), so what's seen is what our car runs into, drawn as of
//! the frame's time past it as everything moving is (`car::Ahead`). Its model
//! and paint come from the server (`ToClient::Train`); until the model has come nothing
//! is drawn.

use bevy::prelude::*;

use super::Railway;
use crate::net::client::{Connection, Leave, Leaving};
use crate::terrain::Terrain;

/// A train drawn: the line it's on, how fast it goes (m/s, either way; its rumble is
/// the ambience's, `audio/ambience.rs`).
#[derive(Component)]
pub struct Shown {
    line: usize,
    pub speed: f32,
}

pub struct ShowTrainsPlugin;

impl Plugin for ShowTrainsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            show.after(crate::car::Placed)
                .run_if(resource_exists::<Connection>),
        )
        .add_systems(Leave, hide.in_set(Leaving::Gone));
    }
}

/// The server's time our car's latest step is met at (as the remote cars are), else the
/// server's time now.
pub fn now_on_server(
    connection: &Connection,
    real: &Time<Real>,
    fixed: &Time<Fixed>,
) -> Option<f64> {
    (connection.last_step())
        .and_then(|step| connection.step_time(step))
        .or_else(|| connection.server_time(crate::net::stamp(real, fixed)))
}

#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    (connection, terrain, railway): (Res<Connection>, Res<Terrain>, Res<Railway>),
    (real, fixed, ahead): (Res<Time<Real>>, Res<Time<Fixed>>, Res<crate::car::Ahead>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut made: Local<Option<(u64, [u8; 3], usize)>>,
    mut trains: Query<(Entity, &mut Shown, &mut Transform)>,
) {
    let looks = connection.train.filter(|t| t.model != 0);
    let clock = connection.server_clock;
    let time = now_on_server(&connection, &real, &fixed).map(|t| t + f64::from(ahead.time()));
    let (Some(looks), Some(clock), Some(time)) = (looks, clock, time) else {
        return;
    };
    let count = terrain.rail_lines.len();
    let wanted = (looks.model, looks.paint, count);
    // (None drawn after leaving: made anew.)
    if trains.is_empty() {
        *made = None;
    }
    if count > 0 && *made != Some(wanted) {
        let Some(model) = crate::body::Model::get(looks.model) else {
            return;
        };
        for (entity, ..) in &trains {
            commands.entity(entity).despawn();
        }
        let dress = crate::body::Dress {
            shell: looks.paint.map(|c| f32::from(c) / 255.0),
            pieces: Vec::new(),
            wing: false,
            wide: [false; 2],
            sport: [false; 2],
            flares: None,
            addons: Vec::new(),
        };
        let mesh = meshes.add(model.mesh(&dress));
        let material = materials.add(StandardMaterial {
            perceptual_roughness: 0.55,
            ..default()
        });
        for line in 0..count {
            commands.spawn((
                Shown { line, speed: 0.0 },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Visibility::default(),
            ));
        }
        *made = Some(wanted);
        return;
    }
    for (_, mut shown, mut transform) in &mut trains {
        if let Some(train) = railway.train(&terrain, &clock, time, shown.line) {
            let speed = train.pose.speed.abs();
            if shown.speed != speed {
                shown.speed = speed;
            }
            transform.set_if_neq(
                Transform::from_translation(train.body.position).with_rotation(train.body.rotation),
            );
        }
    }
}

/// Leaving: no trains (the next server tells its own).
fn hide(mut commands: Commands, trains: Query<Entity, With<Shown>>) {
    for entity in &trains {
        commands.entity(entity).despawn();
    }
}
