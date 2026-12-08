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
    /// The face of earth where one chunk on the map's edge ends, into `mesh` (none for a
    /// chunk inside): from the drawn ground's edge (the grid at the chunk's step) down to
    /// `SKIRT_BELOW` under the lowest ground along the whole edge, facing out.
    pub fn edge_skirt(&self, index: usize, mesh: &mut FlatMesh) {
        let (chunks_x, chunks_z) = (self.chunks_x(), self.chunks.len() / self.chunks_x());
        let (cx, cz) = (index % chunks_x, index / chunks_x);
        if cx != 0 && cz != 0 && cx != chunks_x - 1 && cz != chunks_z - 1 {
            return;
        }
        let s = self.chunks[index].step;
        let (n, x0, z0) = (
            self.chunk_cells,
            cx * self.chunk_cells,
            cz * self.chunk_cells,
        );
        let bottom = self.edge_low() - SKIRT_BELOW;
        // Each side on the edge: its grid points along it, and outwards.
        let mut sides: Vec<(Vec<(usize, usize)>, Vec3)> = Vec::new();
        let along_x = |iz: usize| (0..=n / s).map(move |k| (x0 + k * s, iz)).collect();
        let along_z = |ix: usize| (0..=n / s).map(move |k| (ix, z0 + k * s)).collect();
        if cz == 0 {
            sides.push((along_x(0), Vec3::NEG_Z));
        }
        if cz == chunks_z - 1 {
            sides.push((along_x(self.cells_z), Vec3::Z));
        }
        if cx == 0 {
            sides.push((along_z(0), Vec3::NEG_X));
        }
        if cx == chunks_x - 1 {
            sides.push((along_z(self.cells_x), Vec3::X));
        }
        for (points, out) in sides {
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

    /// The lowest ground on the map's edge (m).
    fn edge_low(&self) -> f32 {
        let (w, h) = (self.cells_x, self.cells_z);
        let rows = [0, h]
            .into_iter()
            .flat_map(|iz| (0..=w).map(move |ix| (ix, iz)));
        let columns = [0, w]
            .into_iter()
            .flat_map(|ix| (0..=h).map(move |iz| (ix, iz)));
        (rows.chain(columns))
            .map(|(ix, iz)| self.vertex(ix, iz).y)
            .fold(f32::INFINITY, f32::min)
    }

    /// A barricade across every road for cars but tracks where it crosses the line
    /// `EDGE_BARRICADES` in from the map's edge (each time it does), facing out: the
    /// race's barrier, `WIDER` than the road there. Found from the map alone, so the
    /// server and every game have the same.
    pub fn edge_barricades(&self) -> Vec<Barrier> {
        let mut barricades = Vec::new();
        let inside = |p: Vec2| self.within(p, EDGE_BARRICADES);
        let half = self.half_size() - EDGE_BARRICADES;
        for road in (self.roads.iter()).filter(|r| r.for_cars() && r.class != RoadClass::Track) {
            for (i, pair) in road.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let (a_in, b_in) = (inside(a), inside(b));
                if a_in == b_in {
                    continue;
                }
                let (from, to) = if a_in { (a, b) } else { (b, a) };
                // Where the segment crosses the line, going out.
                let mut t: f32 = 1.0;
                for (f, o, h) in [(from.x, to.x, half.x), (from.y, to.y, half.y)] {
                    if o.abs() >= h {
                        t = t.min((h.copysign(o) - f) / (o - f));
                    }
                }
                let at = from.lerp(to, t);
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

/// Draws the edge barricades (the driving apps; the editors show none), anew whenever
/// the map changes.
pub struct EdgePlugin;

impl Plugin for EdgePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw_barricades);
    }
}

/// The barricades drawn, and the map (its fingerprint) they're of.
#[derive(Default)]
struct Drawn {
    map: Option<u64>,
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
    if drawn.map == Some(terrain.fingerprint) {
        return;
    }
    drawn.map = Some(terrain.fingerprint);
    for entity in drawn.entities.drain(..) {
        commands.entity(entity).despawn();
    }
    let parts = (drawn.parts).get_or_insert_with(|| BarrierParts::new(&mut images, &mut materials));
    let entities = (terrain.edge_barricades().iter())
        .map(|barricade| spawn_barrier(&mut commands, &mut meshes, &terrain, parts, barricade))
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
        let half = terrain.half_size() - EDGE_BARRICADES;
        for b in &barricades {
            let off = (b.at.abs() - half).max_element();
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
        // The edge's face: on a chunk in a corner, none on one inside.
        let mut mesh = FlatMesh::default();
        terrain.edge_skirt(0, &mut mesh);
        assert!(mesh.triangles() > 0);
        let middle = terrain.chunk_at(Vec2::ZERO);
        let mut inside = FlatMesh::default();
        terrain.edge_skirt(middle, &mut inside);
        assert!(inside.is_empty());
        const { assert!(EDGE_RESCUE < EDGE_BARRICADES) };
    }
}
