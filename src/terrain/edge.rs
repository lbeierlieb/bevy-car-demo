//! The map's edge (see "The map's edge" in `src/editor/CLAUDE.md`): no wall, the land
//! ends in a cut face of earth (`Terrain::edge_skirt`); barricades close every road for
//! cars where it crosses the line `EDGE_BARRICADES` in from the edge
//! (`Terrain::edge_barricades`: solid for every car, part of the map's obstacles, drawn
//! by `EdgePlugin`), and a car past `EDGE_RESCUE` is rescued by the server
//! (`net::shadow`).

use bevy::prelude::*;

use super::stream::{ByGroup, Following, to_redo};
use super::{EDGE_BARRICADES, FlatMesh, RoadClass, Terrain};
use crate::events::barriers::{Barrier, BarrierParts, spawn_barrier};

/// The edge's face of earth reaches this far below the lowest ground along the edge (m).
const SKIRT_BELOW: f32 = 20.0;
/// Its dark topsoil band (m), and the colours of that and the subsoil under it.
const TOPSOIL: f32 = 0.6;
const TOPSOIL_COLOUR: [f32; 4] = [0.24, 0.18, 0.12, 1.0];
const SUBSOIL_COLOUR: [f32; 4] = [0.50, 0.40, 0.28, 1.0];
/// An edge barricade is this much wider than its road (m), as a race's barriers are.
const WIDER: f32 = 1.0;

impl Terrain {
    /// The face of earth where one chunk on the map's edge ends, into `mesh`: along each
    /// of its sides with a chunk that's out beyond (the map's outline, holes' too; none
    /// for a chunk inside), from the drawn ground's edge (the grid at the chunk's step)
    /// down to `SKIRT_BELOW` under the lowest ground along the whole outline, facing out.
    pub fn edge_skirt(&self, index: usize, mesh: &mut FlatMesh) {
        let sides = self.outer_sides(index);
        if sides.is_empty() {
            return;
        }
        if !self.chunk_resident(index) {
            return;
        }
        let s = self.chunk_step(index);
        let bottom = self.edge_low() - SKIRT_BELOW;
        for (points, out) in sides {
            let points: Vec<_> = points.into_iter().step_by(s).collect();
            for pair in points.windows(2) {
                let (a, b) = (
                    self.vertex(pair[0].0, pair[0].1),
                    self.vertex(pair[1].0, pair[1].1),
                );
                let (a_soil, b_soil) = (a - Vec3::Y * TOPSOIL, b - Vec3::Y * TOPSOIL);
                let (a_low, b_low) = (a.with_y(bottom), b.with_y(bottom));
                for (top, low, colour) in [
                    ([a, b], [a_soil, b_soil], TOPSOIL_COLOUR),
                    ([a_soil, b_soil], [a_low, b_low], SUBSOIL_COLOUR),
                ] {
                    mesh.facing([top[0], top[1], low[0]], colour, out);
                    mesh.facing([top[1], low[1], low[0]], colour, out);
                }
            }
        }
    }

    /// A chunk's sides on the map's outline (a chunk that's out beyond, or the
    /// rectangle's end): each its full-detail vertices along it (of the rectangle, in
    /// order of x or z) and outwards. None for a chunk that's out.
    fn outer_sides(&self, index: usize) -> Vec<(Vec<(usize, usize)>, Vec3)> {
        if !self.has_chunk(index) {
            return Vec::new();
        }
        let w = self.chunks_x();
        let c = IVec2::new((index % w) as i32, (index / w) as i32);
        let n = self.chunk_cells;
        let (x0, z0) = (c.x as usize * n, c.y as usize * n);
        // Each side: which way, and its line of vertices (along x at a z, or along z).
        [
            (IVec2::NEG_Y, (true, z0), Vec3::NEG_Z),
            (IVec2::Y, (true, z0 + n), Vec3::Z),
            (IVec2::NEG_X, (false, x0), Vec3::NEG_X),
            (IVec2::X, (false, x0 + n), Vec3::X),
        ]
        .into_iter()
        .filter(|(d, _, _)| !self.layout.has(c + *d))
        .map(|(_, (along_x, at), out)| {
            let points = (0..=n)
                .map(|k| if along_x { (x0 + k, at) } else { (at, z0 + k) })
                .collect();
            (points, out)
        })
        .collect()
    }

    /// The lowest ground on the map's outline (m; a streamed map's as the whole map's).
    pub(super) fn edge_low(&self) -> f32 {
        if let Some(stream) = &self.stream {
            return stream.edge_low();
        }
        (0..self.chunk_count())
            .filter(|&i| self.layout.edge[i] == super::NEAR_EDGE)
            .flat_map(|i| self.outer_sides(i))
            .flat_map(|(points, _)| points)
            .map(|(ix, iz)| self.vertex(ix, iz).y)
            .fold(f32::INFINITY, f32::min)
    }

    /// A barricade across every road for cars but tracks where it crosses the line
    /// `EDGE_BARRICADES` in from the map's edge (`edge_distance`; each time it does),
    /// facing out: the race's barrier, `WIDER` than the road there. Found from the map
    /// alone, so the server and every game have the same. (A streamed map's are found once,
    /// from its layer.)
    pub fn edge_barricades(&self) -> Vec<Barrier> {
        match self.stream.as_ref().and_then(|s| s.barricades()) {
            Some(barricades) => barricades.to_vec(),
            None => self.find_barricades(),
        }
    }

    /// `edge_barricades` worked out.
    pub(super) fn find_barricades(&self) -> Vec<Barrier> {
        let mut barricades = Vec::new();
        let inside = |p: Vec2| self.within(p, EDGE_BARRICADES);
        for road in (self.roads.iter()).filter(|r| r.for_cars() && r.class != RoadClass::Track) {
            for (i, pair) in road.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let (a_in, b_in) = (inside(a), inside(b));
                if a_in == b_in {
                    continue;
                }
                let (from, to) = if a_in { (a, b) } else { (b, a) };
                // Where the segment crosses the line, going out (by halving, to the float).
                let (mut t_in, mut t_out) = (0.0f32, 1.0f32);
                for _ in 0..40 {
                    let t = (t_in + t_out) / 2.0;
                    if inside(from.lerp(to, t)) {
                        t_in = t;
                    } else {
                        t_out = t;
                    }
                }
                let at = from.lerp(to, t_out);
                let along = road.along[i] + at.distance(a);
                barricades.push(Barrier {
                    at,
                    out: (to - from).normalize(),
                    width: road.width_at(along) + WIDER,
                });
            }
        }
        barricades
    }
}

/// Draws the edge barricades (the driving apps and the editors): those whose ground is
/// here (a streamed map's), each made again only when a group its ground may be on came
/// (one left out) or went (one drawn), `stream::to_redo`.
pub struct EdgePlugin;

impl Plugin for EdgePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Drawn>()
            .add_systems(Update, draw_barricades);
    }
}

/// The barricades drawn (by their place in `Terrain::edge_barricades`), and what of the
/// map's groups they follow.
#[derive(Resource, Default)]
struct Drawn {
    following: Following,
    barricades: Vec<Barrier>,
    by_group: ByGroup,
    entities: Vec<Option<Entity>>,
    parts: Option<BarrierParts>,
}

/// How far round a barricade (past its half width) its drawing may look at the ground (m):
/// more than it does (the ground under its ends).
const LOOKS: f32 = super::stream::MARGIN;

fn draw_barricades(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut drawn: ResMut<Drawn>,
) {
    let drawn = &mut *drawn;
    let Some(followed) = drawn.following.follow(&terrain) else {
        return;
    };
    if followed.new {
        for entity in drawn.entities.drain(..).flatten() {
            commands.entity(entity).despawn();
        }
        drawn.barricades = terrain.edge_barricades();
        let boxes = (drawn.barricades.iter()).map(|b| {
            let reach = b.width / 2.0 + LOOKS;
            (b.at - reach, b.at + reach)
        });
        drawn.by_group = ByGroup::new(&terrain, boxes);
        drawn.entities = vec![None; drawn.barricades.len()];
    }
    let parts = (drawn.parts).get_or_insert_with(|| BarrierParts::new(&mut images, &mut materials));
    let entities = &mut drawn.entities;
    let redo = to_redo(&followed, &drawn.by_group, entities.len(), |k| {
        entities[k].is_some()
    });
    for k in redo {
        if let Some(entity) = entities[k].take() {
            commands.entity(entity).despawn();
        }
        let (entity, missed) = super::watch_missing(|| {
            spawn_barrier(
                &mut commands,
                &mut meshes,
                &terrain,
                parts,
                &drawn.barricades[k],
            )
        });
        if missed {
            commands.entity(entity).despawn();
        } else {
            entities[k] = Some(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{EDGE_RESCUE, RoadClass};

    /// An app drawing `terrain`'s edge barricades.
    fn drawing(terrain: Terrain) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), EdgePlugin))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .insert_resource(terrain);
        app.update();
        app
    }

    /// Each barricade drawn: its place and its mesh's points, as bits.
    fn drawn(app: &mut App) -> Vec<Option<Vec<[u32; 3]>>> {
        let world = app.world();
        let meshes = world.resource::<Assets<Mesh>>();
        (world.resource::<Drawn>().entities.iter())
            .map(|entity| {
                let entity = world.entity((*entity)?);
                let mesh = meshes.get(&entity.get::<Mesh3d>()?.0)?;
                let at = entity.get::<Transform>()?.translation;
                let points = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
                Some(
                    std::iter::once(at.to_array())
                        .chain(points.iter().copied())
                        .map(|p| p.map(f32::to_bits))
                        .collect(),
                )
            })
            .collect()
    }

    /// A streamed map's groups coming and going in any order draw the barricades that
    /// drawing them all at once with the groups here at the end does, to the bit; only
    /// those a group came or went near are made again.
    #[test]
    fn the_edge_barricades_follow_the_groups_as_drawn_all_at_once() {
        use crate::terrain::stream::change_groups;
        use crate::terrain::stream::tests::{comings_and_goings, gerach, group_files, streamed};
        let (whole, split) = gerach();
        let barricades = whole.edge_barricades();
        // The groups round the barricades, and a few others.
        let mut pool: Vec<UVec2> = (barricades.iter())
            .flat_map(|b| whole.groups_near(b.at, b.width / 2.0 + LOOKS))
            .collect();
        pool.extend(whole.groups().into_iter().step_by(7));
        pool.sort_unstable_by_key(|g| (g.y, g.x));
        pool.dedup();
        for seed in 1..=3 {
            let (batches, here) = comings_and_goings(&pool, 6, seed);
            let mut app = drawing(Terrain::from_layer(&split.layer).unwrap());
            let mut longest: f32 = 0.0;
            for (came, went) in &batches {
                change_groups(app.world_mut(), &group_files(came), went).unwrap();
                let start = std::time::Instant::now();
                app.update();
                longest = longest.max(start.elapsed().as_secs_f32());
            }
            let mut fresh = drawing(streamed(|g| here.contains(&g)));
            let (mine, theirs) = (drawn(&mut app), drawn(&mut fresh));
            let shown = mine.iter().flatten().count();
            println!(
                "seed {seed}: {shown} of {} barricades drawn, a batch's frame {:.2} ms at most",
                mine.len(),
                longest * 1000.0
            );
            assert!(shown > 0 && shown < mine.len());
            assert!(mine == theirs, "seed {seed}: not those drawn at once");
            // Every mesh drawn is a barricade's (none left behind).
            let count = app.world_mut().query::<&Mesh3d>().iter(app.world()).count();
            assert_eq!(count, shown);
        }
        // The whole map: every one.
        let mut app = drawing(whole.clone());
        assert!(drawn(&mut app).iter().all(Option::is_some));
    }

    /// On Gerach every road for cars but tracks that crosses the barricades' line is closed
    /// there (the motorway's two carriageways too), each barricade on the line, across its
    /// road and solid; and the map's edge has its face of earth.
    #[test]
    fn the_roads_out_of_gerach_are_barricaded() {
        let terrain = Terrain::baked();
        let barricades = terrain.edge_barricades();
        for b in &barricades {
            let off = terrain.edge_distance(b.at) - EDGE_BARRICADES;
            assert!(off.abs() < 0.01, "{b:?} isn't on the line");
            assert!(
                !terrain.within(b.at + b.out, EDGE_BARRICADES),
                "{b:?} faces in"
            );
        }
        let mut motorway = 0;
        for road in (terrain.roads.iter()).filter(|r| r.for_cars() && r.class != RoadClass::Track) {
            let crossings = (road.points.windows(2))
                .filter(|w| {
                    terrain.within(w[0], EDGE_BARRICADES) != terrain.within(w[1], EDGE_BARRICADES)
                })
                .count();
            let closed = (barricades.iter())
                .filter(|b| road.points.iter().any(|p| p.distance(b.at) < 1.5))
                .count();
            assert!(
                closed >= crossings,
                "a road at {} isn't closed",
                road.points[0]
            );
            if road.class == RoadClass::Motorway && crossings > 0 {
                motorway += 1;
            }
        }
        println!(
            "{} edge barricades, {motorway} on motorway roads",
            barricades.len()
        );
        assert!(barricades.len() >= 20, "{} barricades", barricades.len());
        assert!(motorway >= 2, "the motorway's carriageways aren't closed");
        // Solid, as part of the map's obstacles.
        let obstacles = crate::obstacles::build(&terrain);
        for b in &barricades {
            assert!(
                obstacles
                    .near(b.at, 0.5)
                    .any(|o| o.top > terrain.sample(b.at.x, b.at.y).0)
            );
        }
        // The edge's face: on the old rectangle's corner chunk (on the edge still), none on
        // one inside.
        let mut mesh = FlatMesh::default();
        let corner = terrain.chunk_at(terrain.grid_origin() + 48.0);
        terrain.edge_skirt(corner, &mut mesh);
        assert!(mesh.triangles() > 0);
        let middle = terrain.chunk_at(Vec2::ZERO);
        let mut inside = FlatMesh::default();
        terrain.edge_skirt(middle, &mut inside);
        assert!(inside.is_empty());
        const { assert!(EDGE_RESCUE < EDGE_BARRICADES) };
    }
}
