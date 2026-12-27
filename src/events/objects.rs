//! The things in the world and the marks on the map of the round we're in, as the server
//! shows them (`Connection::view`, `view::Object`, `view::MapMark`): whatever the game.
//! Things come only in the round's realm, so they're there only while we are. Each keeps
//! its entity while its id stays: a view changing only how one looks (a gate's banner, a
//! tree's lamps) changes that, the rest stays put. Lamps are lit by the clock their times
//! are on, every frame; marks go on the map under the key `event`.

use crate::maths;
use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::barriers::{Barrier, BarrierParts, spawn_barrier};
use super::racing::{Banner, GateParts, spawn_gate};
use super::view::{self, Clock, Object, ObjectKind, Rgba, TreeLamp};
use crate::map::{MapLegend, MapLine, MapLines, MapMark, MapMarks};
use crate::net::{Connection, Status};
use crate::terrain::{FlatMesh, Terrain};

/// Paint is drawn this far above the road (m).
const LIFT: f32 = 0.03;
/// A lamp tree's board reaches this far past its lamps' middles (m), sideways and up and
/// down; its lamps stand this far in front of it (m).
const BOARD_SIDE: f32 = 0.11;
const BOARD_END: f32 = 0.2;
const LAMP_OUT: f32 = 0.06;
/// The key of the view's marks on the map (`MapMarks`, `MapLines`, `MapLegend`).
pub(super) const MAP_KEY: &str = "event";

pub struct ObjectsPlugin;

impl Plugin for ObjectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>().add_systems(
            Update,
            ((objects, lamps).chain(), marks).after(super::lobby::follow),
        );
    }
}

/// The view's things in the world as they're shown.
#[derive(Resource, Default)]
struct Shown {
    /// The objects as last shown, and the map's fingerprint they were made on.
    shown: Vec<Object>,
    fingerprint: u64,
    /// Each one's entity (and a lamp tree's lamps'), by id.
    entities: HashMap<u16, (Entity, Vec<Entity>)>,
    parts: Option<Parts>,
    /// Those made where ground wasn't here (a streamed map's), made again when groups
    /// came or went since (`Terrain::revision`, the one they were made at).
    missed: Vec<u16>,
    missed_at: u64,
}

/// What things are made of, made once and kept.
struct Parts {
    gate: GateParts,
    barrier: BarrierParts,
    /// Paint (white, its colour the mesh's), a tree's post and board.
    paint: Handle<StandardMaterial>,
    black: Handle<StandardMaterial>,
    /// Banners, by colour; lamps lit and dark, by colour; lamps' spheres by radius (its
    /// bits).
    banners: HashMap<[u8; 4], Handle<StandardMaterial>>,
    lamps: HashMap<[u8; 4], [Handle<StandardMaterial>; 2]>,
    spheres: HashMap<u32, Handle<Mesh>>,
}

impl Parts {
    fn new(
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        Self {
            gate: GateParts::new(meshes, materials),
            barrier: BarrierParts::new(images, materials),
            paint: materials.add(StandardMaterial {
                perceptual_roughness: 0.9,
                ..default()
            }),
            black: materials.add(StandardMaterial {
                base_color: Color::srgb(0.03, 0.03, 0.03),
                perceptual_roughness: 0.8,
                ..default()
            }),
            banners: HashMap::new(),
            lamps: HashMap::new(),
            spheres: HashMap::new(),
        }
    }

    /// A banner's material: its colour glowing, see-through by its alpha.
    fn banner(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        color: Rgba,
    ) -> Handle<StandardMaterial> {
        (self.banners.entry(color.0))
            .or_insert_with(|| {
                let [.., alpha] = color.0;
                let opaque = color.with_alpha(255).color();
                materials.add(StandardMaterial {
                    base_color: color.color(),
                    emissive: opaque.to_linear() * 1.5,
                    alpha_mode: if alpha == 255 {
                        AlphaMode::Opaque
                    } else {
                        AlphaMode::Blend
                    },
                    unlit: true,
                    ..default()
                })
            })
            .clone()
    }

    /// A lamp's materials, lit (glowing, unlit: it shows by day and night) and dark.
    fn lamp(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        color: Rgba,
    ) -> [Handle<StandardMaterial>; 2] {
        (self.lamps.entry(color.0))
            .or_insert_with(|| {
                let [r, g, b, _] = color.0.map(|c| f32::from(c) / 255.0);
                let lit = materials.add(StandardMaterial {
                    base_color: Color::srgb(r, g, b),
                    emissive: LinearRgba::rgb(r, g, b) * 6.0,
                    unlit: true,
                    ..default()
                });
                let dark = materials.add(StandardMaterial {
                    base_color: Color::srgb(r * 0.12, g * 0.12, b * 0.12),
                    perceptual_roughness: 0.4,
                    ..default()
                });
                [lit, dark]
            })
            .clone()
    }
}

/// A lamp of a lamp tree: when it's lit, and its materials lit and dark.
#[derive(Component)]
pub(super) struct Lit {
    lamp: view::Lamp,
    looks: [Handle<StandardMaterial>; 2],
}

/// The objects of the view we have (none unless we're joined).
fn wanted(connection: Option<&Connection>) -> &[Object] {
    (connection.filter(|c| matches!(c.status, Status::Joined { .. })))
        .and_then(|c| c.view.as_ref())
        .map_or(&[], |view| &view.objects)
}

/// Shows the view's objects: new ones spawned, gone ones despawned, changed ones
/// changed (a gate's banner, a tree's lamps) or made anew; all of them anew on another
/// map, and those made where ground wasn't here once groups came or went.
#[allow(clippy::too_many_arguments)]
fn objects(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    mut shown: ResMut<Shown>,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    children: Query<&Children>,
    mut banners: Query<&mut MeshMaterial3d<StandardMaterial>, With<Banner>>,
    mut lits: Query<&mut Lit>,
) {
    let wanted = wanted(connection.as_deref());
    let again = !shown.missed.is_empty() && shown.missed_at != terrain.revision();
    if shown.fingerprint == terrain.fingerprint && shown.shown == wanted && !again {
        return;
    }
    let shown = &mut *shown;
    if again {
        for id in std::mem::take(&mut shown.missed) {
            if let Some((entity, _)) = shown.entities.remove(&id) {
                commands.entity(entity).despawn();
            }
        }
    }
    if shown.fingerprint != terrain.fingerprint {
        for (_, (entity, _)) in shown.entities.drain() {
            commands.entity(entity).despawn();
        }
        shown.shown.clear();
        shown.missed.clear();
        shown.fingerprint = terrain.fingerprint;
    }
    let parts =
        (shown.parts).get_or_insert_with(|| Parts::new(&mut meshes, &mut images, &mut materials));
    let before: HashMap<u16, &ObjectKind> = (shown.shown.iter())
        .map(|object| (object.id, &object.kind))
        .collect();
    let mut entities = HashMap::new();
    for object in wanted {
        let had = before.get(&object.id).copied();
        let entity = shown.entities.remove(&object.id);
        if let (Some(had), Some((entity, lamps))) = (had, entity) {
            if had == &object.kind {
                entities.insert(object.id, (entity, lamps));
                continue;
            }
            match (had, &object.kind) {
                // Only the banner's colour changed.
                (
                    ObjectKind::Gate {
                        at, forward, width, ..
                    },
                    ObjectKind::Gate {
                        at: at2,
                        forward: forward2,
                        width: width2,
                        color,
                    },
                ) if (at, forward, width) == (at2, forward2, width2) => {
                    let material = parts.banner(&mut materials, *color);
                    for child in children.iter_descendants(entity) {
                        if let Ok(mut banner) = banners.get_mut(child) {
                            banner.0 = material.clone();
                        }
                    }
                    entities.insert(object.id, (entity, lamps));
                    continue;
                }
                // Only when the lamps are lit (or their colours) changed.
                (
                    ObjectKind::LampTree {
                        at,
                        forward,
                        lamps: old,
                    },
                    ObjectKind::LampTree {
                        at: at2,
                        forward: forward2,
                        lamps: new,
                    },
                ) if (at, forward) == (at2, forward2) && same_places(old, new) => {
                    for (&lamp, new) in lamps.iter().zip(new) {
                        if let Ok(mut lit) = lits.get_mut(lamp) {
                            lit.looks = parts.lamp(&mut materials, new.lamp.color);
                            lit.lamp = new.lamp;
                        }
                    }
                    entities.insert(object.id, (entity, lamps));
                    continue;
                }
                _ => {
                    commands.entity(entity).despawn();
                }
            }
        }
        let (made, missed) = crate::terrain::watch_missing(|| {
            spawn(
                &mut commands,
                &mut meshes,
                &mut materials,
                &terrain,
                parts,
                &object.kind,
            )
        });
        if missed {
            shown.missed.push(object.id);
            shown.missed_at = terrain.revision();
        }
        entities.insert(object.id, made);
    }
    for (_, (entity, _)) in shown.entities.drain() {
        commands.entity(entity).despawn();
    }
    shown.entities = entities;
    shown.shown = wanted.to_vec();
}

/// Whether two trees' lamps are where they were, as big.
fn same_places(old: &[TreeLamp], new: &[TreeLamp]) -> bool {
    old.len() == new.len()
        && (old.iter().zip(new))
            .all(|(a, b)| (a.right, a.up, a.radius) == (b.right, b.up, b.radius))
}

/// An object in the world: its entity, and its lamps' (a lamp tree's).
fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    terrain: &Terrain,
    parts: &mut Parts,
    kind: &ObjectKind,
) -> (Entity, Vec<Entity>) {
    match kind {
        // (Words on a banner aren't drawn yet: it's a gate.)
        &ObjectKind::Gate {
            at,
            forward,
            width,
            color,
        }
        | &ObjectKind::Banner {
            at,
            forward,
            width,
            color,
            ..
        } => {
            let banner = parts.banner(materials, color);
            let gate = (at, forward, width);
            let entity = spawn_gate(commands, meshes, terrain, &parts.gate, gate, &banner);
            (entity, Vec::new())
        }
        &ObjectKind::Barrier { at, out, width } => {
            let barrier = Barrier { at, out, width };
            let entity = spawn_barrier(commands, meshes, terrain, &parts.barrier, &barrier);
            (entity, Vec::new())
        }
        ObjectKind::RoadLine {
            points,
            width,
            color,
            dash,
        } => {
            let mut mesh = FlatMesh::default();
            paint(&mut mesh, terrain, points, *width, *color, *dash);
            let origin = Vec3::new(
                points[0].x,
                terrain.sample(points[0].x, points[0].y).0,
                points[0].y,
            );
            let entity = commands
                .spawn((
                    Mesh3d(meshes.add(mesh.build_around(origin))),
                    MeshMaterial3d(parts.paint.clone()),
                    Transform::from_translation(origin),
                    NotShadowCaster,
                ))
                .id();
            (entity, Vec::new())
        }
        ObjectKind::LampTree { at, forward, lamps } => spawn_tree(
            commands, meshes, materials, terrain, parts, *at, *forward, lamps,
        ),
        &ObjectKind::Disc { at, radius, color } => {
            let [r, g, b, _] = color.0;
            let entity =
                crate::shops::spawn_marker(commands, meshes, materials, terrain, at, [r, g, b]);
            let scale = radius / crate::shops::MARKER_RADIUS;
            let ground = terrain.sample(at.x, at.y).0;
            commands.entity(entity).insert(
                Transform::from_xyz(at.x, ground, at.y).with_scale(Vec3::new(scale, 1.0, scale)),
            );
            (entity, Vec::new())
        }
    }
}

/// Paint `width` wide along `points` (dashed: so many metres painted, so many left out),
/// following the ground.
fn paint(
    mesh: &mut FlatMesh,
    terrain: &Terrain,
    points: &[Vec2],
    width: f32,
    color: Rgba,
    dash: Option<(f32, f32)>,
) {
    let color = color.color().to_linear().to_f32_array();
    let mut at = vec![0.0];
    for pair in points.windows(2) {
        at.push(at.last().unwrap() + pair[0].distance(pair[1]));
    }
    let length = *at.last().unwrap();
    // The point `s` along the line and `right` of it, on the ground.
    let point = |s: f32, right: f32| {
        let i = at.partition_point(|&a| a <= s).clamp(1, points.len() - 1) - 1;
        let way = (points[i + 1] - points[i]).normalize_or(Vec2::NEG_Y);
        let p = points[i] + way * (s - at[i]) + Vec2::new(-way.y, way.x) * right;
        let ground = terrain.ground(p.x, p.y, f32::INFINITY).height;
        Vec3::new(p.x, ground + LIFT, p.y)
    };
    let pieces = |from: f32, to: f32, most: f32| {
        let n = ((to - from) / most).ceil().max(1.0) as usize;
        (0..=n).map(move |i| from + (to - from) * i as f32 / n as f32)
    };
    let across: Vec<f32> = pieces(-width / 2.0, width / 2.0, 0.7).collect();
    let mut stretch = |from: f32, to: f32| {
        let along: Vec<f32> = pieces(from, to, 1.5).collect();
        for s in along.windows(2) {
            for r in across.windows(2) {
                let corners = [
                    point(s[0], r[0]),
                    point(s[1], r[0]),
                    point(s[1], r[1]),
                    point(s[0], r[1]),
                ];
                mesh.triangle([corners[0], corners[1], corners[2]], color);
                mesh.triangle([corners[0], corners[2], corners[3]], color);
            }
        }
    };
    match dash {
        None => stretch(0.0, length),
        Some((on, off)) => {
            let mut s = 0.0;
            while s < length {
                stretch(s, (s + on).min(length));
                s += on + off;
            }
        }
    }
}

/// A lamp tree: a post, a dark board over it reaching past its lamps, the lamps on it
/// facing along `forward`. Its entity and its lamps'.
#[allow(clippy::too_many_arguments)]
fn spawn_tree(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    terrain: &Terrain,
    parts: &mut Parts,
    at: Vec2,
    forward: Vec2,
    lamps: &[TreeLamp],
) -> (Entity, Vec<Entity>) {
    let ground = terrain.ground(at.x, at.y, f32::INFINITY).height;
    let yaw = maths::atan2(forward.x, forward.y);
    let (low, high) = (lamps.iter()).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), l| {
        (lo.min(l.up), hi.max(l.up))
    });
    let side = (lamps.iter()).fold(0.0f32, |most, l| most.max(l.right.abs()));
    let tree = commands
        .spawn((
            Transform::from_xyz(at.x, ground, at.y).with_rotation(Quat::from_rotation_y(yaw)),
            Visibility::default(),
        ))
        .id();
    if lamps.is_empty() {
        return (tree, Vec::new());
    }
    let post = meshes.add(Cylinder::new(0.05, low));
    let board = meshes.add(Cuboid::new(
        2.0 * (side + BOARD_SIDE),
        high - low + 2.0 * BOARD_END,
        0.1,
    ));
    commands.entity(tree).with_children(|tree| {
        tree.spawn((
            Mesh3d(post),
            MeshMaterial3d(parts.black.clone()),
            Transform::from_xyz(0.0, low / 2.0, 0.0),
        ));
        tree.spawn((
            Mesh3d(board),
            MeshMaterial3d(parts.black.clone()),
            Transform::from_xyz(0.0, (low + high) / 2.0, 0.0),
        ));
    });
    let mut entities = Vec::new();
    for lamp in lamps {
        let sphere = (parts.spheres.entry(lamp.radius.to_bits()))
            .or_insert_with(|| meshes.add(Sphere::new(lamp.radius)))
            .clone();
        let looks = parts.lamp(materials, lamp.lamp.color);
        let entity = commands
            .spawn((
                Mesh3d(sphere),
                MeshMaterial3d(looks[1].clone()),
                Transform::from_xyz(lamp.right, lamp.up, LAMP_OUT),
                NotShadowCaster,
                Lit {
                    lamp: lamp.lamp,
                    looks,
                },
                ChildOf(tree),
            ))
            .id();
        entities.push(entity);
    }
    (tree, entities)
}

/// Where `clock` is now (s), if known: the server's clock, or our car's timeline (the
/// server's time of the step our game is at, else of the latest step it told us of). Each
/// stands in for the other while it isn't known: the server's clock is known only from
/// other cars' states (none alone without traffic), our car's timeline only once our car
/// runs. `now` on `Time<Real>`.
pub fn clock_now(connection: &Connection, clock: Clock, now: f64) -> Option<f64> {
    let ours = || {
        (connection
            .last_step()
            .and_then(|step| connection.step_time(step)))
        .or_else(|| connection.told_time())
    };
    match clock {
        Clock::Server => connection.server_time(now).or_else(ours),
        Clock::OurCar => ours().or_else(|| connection.server_time(now)),
    }
}

/// Whether `lamp` is lit now (dark while its clock isn't known).
pub fn lit(connection: &Connection, lamp: &view::Lamp, now: f64) -> bool {
    let at = |time: view::Time| clock_now(connection, time.clock, now).map(|t| t >= time.at);
    at(lamp.on) == Some(true) && lamp.off.is_none_or(|off| at(off) == Some(false))
}

/// Lights the lamps whose time it is.
fn lamps(
    connection: Option<Res<Connection>>,
    time: Res<Time<Real>>,
    mut lamps: Query<(&Lit, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(connection) = connection else {
        return;
    };
    let now = time.elapsed_secs_f64();
    for (lit, mut material) in &mut lamps {
        let wanted = &lit.looks[usize::from(!self::lit(&connection, &lit.lamp, now))];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
    }
}

/// Puts the view's marks on the map: lines, dots, and the players' cars it points out
/// (where the map has them, each frame), with their legend.
fn marks(
    connection: Option<Res<Connection>>,
    time: Res<Time<Real>>,
    mut lines: ResMut<MapLines>,
    mut marks: ResMut<MapMarks>,
    mut legend: ResMut<MapLegend>,
    mut shown: Local<Vec<view::MapMark>>,
) {
    let connection = connection
        .as_deref()
        .filter(|c| matches!(c.status, Status::Joined { .. }));
    let wanted: &[view::MapMark] =
        (connection.and_then(|c| c.view.as_ref())).map_or(&[], |view| &view.marks);
    let cars = wanted
        .iter()
        .any(|mark| matches!(mark, view::MapMark::Cars { .. }));
    if *shown == wanted && !cars {
        return;
    }
    let rgb = |color: Rgba| {
        let [r, g, b, _] = color.0;
        [r, g, b]
    };
    let now = time.elapsed_secs_f64();
    let mut new_lines = Vec::new();
    let mut dots = Vec::new();
    let mut entries = Vec::new();
    for mark in wanted {
        match mark {
            view::MapMark::Line {
                points,
                color,
                width,
            } => new_lines.push(MapLine {
                points: points.clone(),
                color: rgb(*color),
                width: *width,
            }),
            view::MapMark::Point {
                at,
                color,
                label,
                radius,
            } => dots.push(MapMark {
                at: *at,
                color: rgb(*color),
                label: label.clone(),
                label_below: f32::INFINITY,
                radius: *radius,
            }),
            view::MapMark::Cars {
                players,
                color,
                legend,
            } => {
                let on_map = connection.into_iter().flat_map(|c| c.on_map(now));
                for player in on_map.filter(|p| players.contains(&p.id)) {
                    dots.push(MapMark {
                        at: player.position,
                        color: rgb(*color),
                        label: String::new(),
                        label_below: 0.0,
                        radius: crate::map::MARK_RADIUS,
                    });
                }
                entries.push((rgb(*color), legend.clone()));
            }
        }
    }
    put(&mut lines.0, new_lines);
    put(&mut marks.0, dots);
    put(&mut legend.0, entries);
    *shown = wanted.to_vec();
}

/// Puts `list` on the map under `MAP_KEY` (none: takes it off).
fn put<T>(map: &mut std::collections::BTreeMap<&'static str, Vec<T>>, list: Vec<T>) {
    if list.is_empty() {
        map.remove(MAP_KEY);
    } else {
        map.insert(MAP_KEY, list);
    }
}
