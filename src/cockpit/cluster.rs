//! Draws the instrument cluster fitted to our car in its slot (`cluster::layout`'s pieces),
//! and tells it what it reads. Each piece is a mesh made once, all in one material
//! (`shaders/cluster.wesl`): a frame writes a piece's tag (its reading, by day or by night)
//! and a needle's pose, where they changed.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::slot_mount;
use crate::car::Car;
use crate::cluster::layout::{Moves, Piece, Reads, When};
use crate::cluster::look::{Block, Colour, Look};
use crate::cluster::reading::{NIGHT, Readings};
use crate::cluster::{Cluster, Rgb, SLOT_HEIGHT, SLOT_WIDTH};
use crate::looks::Motion;
use crate::physics::engine::AMBIENT_PRESSURE;

pub struct ClusterPlugin;

impl Plugin for ClusterPlugin {
    fn build(&self, app: &mut App) {
        // (As `embedded_asset!` would from a file in `src/`.)
        app.world_mut()
            .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
            .insert_asset(
                std::path::PathBuf::new(),
                std::path::Path::new("car_sim/shaders/cluster.wesl"),
                include_bytes!("../shaders/cluster.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<ClusterMaterial>::default())
            .add_systems(Startup, setup)
            // After the client's despawns (in `car::Placed`): it adds to our car.
            .add_systems(Update, (fit.after(crate::car::Placed), tell).chain());
    }
}

/// Every cluster's one material: all it draws is in the meshes and their tags.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
struct ClusterMaterial {}

impl Material for ClusterMaterial {
    fn vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/cluster.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/cluster.wesl".into()
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource)]
struct Painted(Handle<ClusterMaterial>);

/// The cluster drawn in a car's slot: its part's definition (none: the slot is empty) and
/// the entity its pieces hang from.
#[derive(Component)]
struct ClusterShown {
    def: Option<usize>,
    root: Entity,
}

/// A piece of the cluster of the car `car`.
#[derive(Component)]
struct Drawn {
    car: Entity,
    reads: Option<Reads>,
    moves: Option<Moves>,
    /// The number its digits show.
    shown: Option<i32>,
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<ClusterMaterial>>) {
    commands.insert_resource(Painted(materials.add(ClusterMaterial::default())));
}

/// An empty slot: its dark face.
fn empty() -> Cluster {
    let [width, height] = [SLOT_WIDTH, SLOT_HEIGHT].map(|size| 1000.0 * size);
    Cluster {
        speedo: 20,
        revs: 1000,
        red: 1000,
        look: Look {
            colours: vec![Colour {
                name: "face".into(),
                day: [10, 10, 11],
                night: None,
            }],
            blocks: vec![Block::Box {
                at: [0.0; 2],
                size: [width, height],
                cut: 0.0,
                times: [1; 2],
                step: [0.0; 2],
                colour: "face".into(),
            }],
        },
    }
}

/// Draws the cluster fitted to our car, again whenever another is fitted (a shop's work
/// rebuilds the car in place unless its `CarBuild` changes).
fn fit(
    mut commands: Commands,
    cars: Query<(Entity, &Car, Option<&ClusterShown>)>,
    painted: Res<Painted>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (entity, car, shown) in &cars {
        let catalogue = &car.setup.build.catalogue;
        let item = (car.setup.car)
            .fitted(catalogue, crate::items::Kind::Cluster)
            .next();
        let def = item.map(|item| item.def);
        if shown.is_some_and(|shown| shown.def == def) {
            continue;
        }
        if let Some(shown) = shown {
            commands.entity(shown.root).try_despawn();
        }
        let cluster = Cluster::of(catalogue, &car.setup.car);
        // (One read from the wire has been laid out once already: `catalogue::wire`.)
        let pieces = cluster.map_or_else(|| empty().pieces(), Cluster::pieces);
        let mut root = Entity::PLACEHOLDER;
        commands.entity(entity).with_children(|parent| {
            let mut slot = parent.spawn((slot_mount(car.setup.eye), Visibility::default()));
            root = slot.id();
            slot.with_children(|slot| {
                for piece in pieces.unwrap_or_default() {
                    let mesh = meshes.add(mesh(&piece));
                    slot.spawn((
                        Drawn {
                            car: entity,
                            reads: piece.reads,
                            moves: piece.moves,
                            shown: None,
                        },
                        Transform::default(),
                        Mesh3d(mesh),
                        MeshMaterial3d(painted.0.clone()),
                        MeshTag::new(0),
                        NotShadowCaster,
                    ));
                }
            });
        });
        commands
            .entity(entity)
            .try_insert(ClusterShown { def, root });
    }
}

/// A piece as the shader reads it: the colours packed in the vertex colour, when it's lit in
/// the first UV, how that's meant and its layer in the second.
fn mesh(piece: &Piece) -> Mesh {
    let packed = |rgb: Option<Rgb>| {
        rgb.map_or(-1.0, |[r, g, b]| {
            (u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)) as f32
        })
    };
    let corners = &piece.corners;
    let positions: Vec<[f32; 3]> = corners.iter().map(|corner| corner.at).collect();
    let colours: Vec<[f32; 4]> = (corners.iter())
        .map(|corner| corner.inks.map(packed))
        .collect();
    let when = |when: When| match when {
        When::Always => ([0.0; 2], 0),
        When::Within(stretch) => (stretch, 1),
        When::Shows {
            place,
            shows,
            count,
        } => ([f32::from(place), f32::from(shows)], 2 + count),
    };
    let (lit, modes): (Vec<[f32; 2]>, Vec<[f32; 2]>) = (corners.iter())
        .map(|corner| {
            let (lit, mode) = when(corner.when);
            (lit, [f32::from(mode), corner.layer as f32])
        })
        .unzip();
    let indices = (0..corners.len() as u32 / 4)
        .flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| 4 * q + i))
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, lit)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, modes)
    .with_inserted_indices(Indices::U32(indices))
}

/// What our car's signals are; `blink`: an indicator that's on is lit just now.
fn readings(car: &Car, motion: &Motion, blink: bool) -> Readings {
    let drivetrain = &car.drivetrain;
    // (An automatic's label is its lever's letter and the gear: "D3".)
    let gear = drivetrain.gear_label(&car.setup.engine).chars().last();
    Readings {
        revs: drivetrain.rpm,
        speed: car.shaft_speed().abs() * 3.6,
        gear: gear.unwrap_or('-'),
        fuel: car.setup.tank.share(car.fuel.litres()),
        coolant: drivetrain.engine.thermal.coolant - 273.15,
        boost: (drivetrain.engine.intake_pressure - AMBIENT_PRESSURE) / 1e5,
        lit: motion.lamps.indicators.map(|on| on && blink),
    }
}

/// A piece's pose at `share` of its scale.
fn posed(moves: &Moves, share: f32) -> Transform {
    let ([x, y], angle) = moves.at(share);
    Transform::from_xyz(x, y, 0.0).with_rotation(Quat::from_rotation_z(-angle.to_radians()))
}

/// Tells every piece what it reads.
fn tell(
    time: Res<Time>,
    lamps: Res<crate::night::LampsOn>,
    cars: Query<(&Car, &Motion)>,
    mut pieces: Query<(&mut Drawn, &mut MeshTag, &mut Transform)>,
) {
    let now = time.elapsed_secs_wrapped();
    let mut last: Option<(Entity, Readings)> = None;
    for (mut drawn, mut tag, mut transform) in &mut pieces {
        let Ok((car, motion)) = cars.get(drawn.car) else {
            continue;
        };
        let readings = match last {
            Some((entity, readings)) if entity == drawn.car => readings,
            _ => {
                let blink = crate::night::blink_lit(now, drawn.car);
                last.insert((drawn.car, readings(car, motion, blink))).1
            }
        };
        let mut shown = drawn.shown;
        let night = if lamps.0 { NIGHT } else { 0 };
        let told = match (&drawn.reads, &drawn.moves) {
            // A needle's reading is its pose.
            (Some(reads), Some(moves)) => {
                transform.set_if_neq(posed(moves, reads.share(&readings)));
                0
            }
            (Some(reads), None) => reads.tag(&readings, &mut shown),
            (None, _) => 0,
        };
        tag.set_if_neq(MeshTag::new(night | told));
        drawn.shown = shown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty slot has its face.
    #[test]
    fn an_empty_slot_is_drawn() {
        assert_eq!(empty().pieces().unwrap().len(), 1);
    }

    /// A needle's angles are clockwise from straight up.
    #[test]
    fn needles_turn_clockwise() {
        let moves = Moves::Turns {
            at: [0.01, 0.02],
            from: -90.0,
            to: 90.0,
        };
        let tip = |share: f32| posed(&moves, share).transform_point(Vec3::Y * 0.05);
        assert!(tip(0.0).distance(Vec3::new(-0.04, 0.02, 0.0)) < 1e-6);
        assert!(tip(0.5).distance(Vec3::new(0.01, 0.07, 0.0)) < 1e-6);
        assert!(tip(1.0).distance(Vec3::new(0.06, 0.02, 0.0)) < 1e-6);
    }
}
