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
}

impl DriveKind {
    /// The kind a baked file's byte stands for, if any.
    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        [Self::Pavers, Self::Concrete, Self::Path]
            .get(usize::from(byte))
            .copied()
    }

    pub fn color(self) -> [f32; 4] {
        match self {
            Self::Pavers => [0.44, 0.37, 0.34, 1.0],
            Self::Concrete => [0.56, 0.55, 0.52, 1.0],
            Self::Path => [0.50, 0.48, 0.45, 1.0],
        }
    }

    pub fn surface(self) -> Surface {
        match self {
            Self::Concrete => Surface::Asphalt,
            // Pavers and slabs grip as stones do.
            Self::Pavers | Self::Path => Surface::Cobbles,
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
    /// Its outline (for the cut and the lookups).
    pub area: Lot,
}

impl Drive {
    pub(super) fn new(kind: DriveKind, house: usize, mouth: Vec2, end: Vec2, width: f32) -> Self {
        let side = (end - mouth).normalize_or(Vec2::X).perp() * width / 2.0;
        let ring = vec![
            mouth + side,
            end + side,
            end - side,
            mouth - side,
            mouth + side,
        ];
        Self {
            kind,
            house,
            mouth,
            end,
            width,
            area: Lot::new(RoadKind::Slabs, vec![ring]),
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

    /// The drives reaching into chunk `index` (by their place in `drives`).
    pub(super) fn drives_in_chunk(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.drive_grid.in_chunk(index)
    }
}
