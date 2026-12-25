//! Driveways and the paths from the gates to the doors (the bake's `plots.rs` and
//! `gardens.rs`; see "Plots" in `src/editor/CLAUDE.md`): paved strips of their own
//! ground, no roads (no traffic, no lanes, not in `Terrain::roads`). They lie on the
//! terrain's own triangles, cut along their outlines and drawn in their colour as the
//! parking lots are (`cut`); their land use is paved (`Terrain::land_class`) and they
//! drive as their surface (`Terrain::ground`). Parked cars stand on the drives
//! (`traffic::parked`). The gates in the front fences are listed too
//! (`Terrain::gates`): what's put along the streets keeps clear of them and the drives'
//! mouths.

use super::*;

/// What a drive is paved with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Pavers,
    Concrete,
    /// The path from a gate to a door: slabs.
    Path,
    /// No paving of its own: the yard it leads over is paved, the ground is the villages'.
    /// Only listed (cars park on it, what stands in the gardens keeps off it).
    Yard,
}

impl DriveKind {
    /// The kind a baked file's byte stands for, if any.
    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        [Self::Pavers, Self::Concrete, Self::Path, Self::Yard]
            .get(usize::from(byte))
            .copied()
    }

    /// Its colour: clearly lighter or warmer than the grass and the roads, so a drive
    /// reads as one from above and from the street.
    pub fn color(self) -> [f32; 4] {
        match self {
            Self::Pavers | Self::Yard => [0.31, 0.215, 0.17, 1.0],
            Self::Concrete => [0.33, 0.326, 0.31, 1.0],
            Self::Path => [0.29, 0.278, 0.252, 1.0],
        }
    }

    /// The colour of the kerb stones along a drive's sides and end (a path has none).
    pub fn edge_color(self) -> [f32; 4] {
        match self {
            Self::Pavers => [0.36, 0.355, 0.34, 1.0],
            _ => [0.24, 0.236, 0.228, 1.0],
        }
    }

    pub fn surface(self) -> Surface {
        match self {
            Self::Concrete => Surface::Asphalt,
            // Pavers and slabs grip as stones do.
            Self::Pavers | Self::Path | Self::Yard => Surface::Cobbles,
        }
    }
}

/// A drive (or a path to a door): from its mouth (at the road's edge, or the gate) to its
/// end (beside the house, at its garage, before its wall or door), this wide.
#[derive(Clone)]
pub struct Drive {
    pub kind: DriveKind,
    /// The house it belongs to, by its place in `Terrain::buildings`.
    pub house: usize,
    pub mouth: Vec2,
    pub end: Vec2,
    pub width: f32,
    /// Its outline (for the cut and the lookups), and inside it the paving within its
    /// kerb (`EDGE` in from its sides and end, open at the mouth; none for a path).
    pub area: Lot,
    pub inner: Option<Lot>,
}

/// A drive's kerb stones are this wide (m).
pub const EDGE: f32 = 0.2;

impl Drive {
    pub(super) fn new(kind: DriveKind, house: usize, mouth: Vec2, end: Vec2, width: f32) -> Self {
        let along = (end - mouth).normalize_or(Vec2::X);
        let ring = |mouth: Vec2, end: Vec2, half: f32| {
            let side = along.perp() * half;
            vec![
                mouth + side,
                end + side,
                end - side,
                mouth - side,
                mouth + side,
            ]
        };
        let inner = (kind != DriveKind::Path && mouth.distance(end) > 2.0 * EDGE).then(|| {
            Lot::new(
                RoadKind::Slabs,
                // (Its mouth a little out into the road, under it: no edge on the outline's.)
                vec![ring(
                    mouth - along * EDGE,
                    end - along * EDGE,
                    width / 2.0 - EDGE,
                )],
            )
        });
        Self {
            kind,
            house,
            mouth,
            end,
            width,
            area: Lot::new(RoadKind::Slabs, vec![ring(mouth, end, width / 2.0)]),
            inner,
        }
    }

    /// A drive for a car (not a path to a door).
    pub fn for_cars(&self) -> bool {
        self.kind != DriveKind::Path
    }

    /// Whether `p` is on it.
    pub fn contains(&self, p: Vec2) -> bool {
        self.area.contains(p)
    }
}

impl Terrain {
    /// The drive or path `p` is on, if any.
    pub fn drive_at(&self, p: Vec2) -> Option<&Drive> {
        if self.drives.is_empty() {
            return None;
        }
        (self.drive_grid.in_chunk(self.chunk_at(p)))
            .map(|k| &self.drives[k])
            .find(|drive| drive.contains(p))
    }

    /// The paving of the drive or path `p` is on, if it has its own.
    pub(super) fn drive_paving(&self, p: Vec2) -> Option<Surface> {
        (self.drive_at(p))
            .filter(|d| d.kind != DriveKind::Yard)
            .map(|d| d.kind.surface())
    }

    /// The drives with a paving of their own reaching into chunk `index` (by their place in
    /// `drives`).
    pub(super) fn drives_in_chunk(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        (self.drive_grid.in_chunk(index)).filter(|&k| self.drives[k].kind != DriveKind::Yard)
    }
}
