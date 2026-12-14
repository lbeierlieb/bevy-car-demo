//! The map's edge (see "The map's edge" in `src/editor/CLAUDE.md`): no wall, the land
//! ends in a cut face of earth (`Terrain::edge_skirt`); barricades close every road for
//! cars where it crosses the line `EDGE_BARRICADES` in from the edge
//! (`Terrain::edge_barricades`: solid for every car, part of the map's obstacles, drawn
//! by `EdgePlugin`), and a car past `EDGE_RESCUE` is rescued by the server
//! (`net::shadow`).

use bevy::prelude::*;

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

/// Draws the edge barricades (the driving apps and the editors), anew whenever
/// the map changes (a streamed map's whenever groups come or go: those whose ground is
/// here).
pub struct EdgePlugin;

impl Plugin for EdgePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw_barricades);
    }
}

/// The barricades drawn, and the map (its fingerprint and revision) they're of.
#[derive(Default)]
struct Drawn {
    map: Option<(u64, u64)>,
    entities: Vec<Entity>,
    parts: Option<BarrierParts>,
}

fn draw_barricades(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut drawn: Local<Drawn>,
) {
    let map = (terrain.fingerprint, terrain.revision());
    if drawn.map == Some(map) {
        return;
    }
    drawn.map = Some(map);
    for entity in drawn.entities.drain(..) {
        commands.entity(entity).despawn();
    }
    let parts = (drawn.parts).get_or_insert_with(|| BarrierParts::new(&mut images, &mut materials));
    let entities = (terrain.edge_barricades().iter())
        .filter_map(|barricade| {
            let (entity, missed) = super::watch_missing(|| {
                spawn_barrier(&mut commands, &mut meshes, &terrain, parts, barricade)
            });
            if missed {
                commands.entity(entity).despawn();
            }
            (!missed).then_some(entity)
        })
        .collect();
    drawn.entities = entities;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{EDGE_RESCUE, RoadClass};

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
