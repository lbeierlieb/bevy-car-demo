//! Buildings that aren't homes: what they are, as the map has it.

use super::*;

/// What a building that's no home is, if it's one of these (`format::premises`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PremisesKind {
    /// A supermarket or another big low shop (`BuildingKind::Plain`).
    BigShop,
    /// A car dealer (`Plain`).
    CarDealer,
    /// A small hall with roller doors (`Hall`).
    Workshop,
    /// An industrial or commercial hall (`Hall`, `Plain`): looks as its kind.
    Works,
    /// A house with a shop in its ground floor (`House`, `Plain`): looks as its kind.
    VillageShop,
}

impl PremisesKind {
    /// What a baked file's byte stands for (0: none of these).
    pub fn from_byte(byte: u8) -> Option<Option<Self>> {
        use crate::terrain::format::premises;
        Some(match byte {
            premises::NONE => None,
            premises::BIG_SHOP => Some(Self::BigShop),
            premises::CAR_DEALER => Some(Self::CarDealer),
            premises::WORKSHOP => Some(Self::Workshop),
            premises::WORKS => Some(Self::Works),
            premises::VILLAGE_SHOP => Some(Self::VillageShop),
            _ => return None,
        })
    }
}

/// What a building, or a part of its shape, is if it's no home, and which ways (unit) its
/// front (the glass of a shop, a workshop's side with its windows, a hall's with its
/// office) and its delivery or roller doors face, where the bake found a wall for them
/// (the bake's `premises.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Premises {
    pub kind: PremisesKind,
    pub front: Option<Vec2>,
    pub door: Option<Vec2>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the map has for a few buildings known by their OSM ids.
    #[test]
    fn known_shops_are_what_they_are() {
        use PremisesKind::{BigShop, CarDealer, VillageShop, Works, Workshop};
        let terrain = Terrain::baked();
        for (id, kind) in [
            // Reckendorf's supermarket, its car dealer with the workshop beside, its baker.
            (136083541, Some(BigShop)),
            (221218354, Some(CarDealer)),
            (221218356, Some(Workshop)),
            (136275082, Some(VillageShop)),
            // Ebern's: a supermarket, a metalworker's hall; an inn and a town hall as before.
            (118783660, Some(BigShop)),
            (118807939, Some(Works)),
            (136263741, None),
            (136273011, None),
        ] {
            let b = (terrain.buildings.iter())
                .find(|b| b.id == id)
                .unwrap_or_else(|| panic!("no building {id}"));
            assert_eq!(b.premises.map(|p| p.kind), kind, "{id}");
        }
        // The supermarket's glass looks over its parking lot (one of its two pieces').
        let (b, front) = (terrain.buildings.iter())
            .filter(|b| b.id == 136083541)
            .find_map(|b| Some((b, b.premises?.front?)))
            .unwrap();
        let f = Footprint::fit(&b.outline).unwrap();
        let half =
            (f.length * f.axis.dot(front).abs() + f.width * f.axis.perp().dot(front).abs()) / 2.0;
        let before = f.center + front * (half + 12.0);
        let lots = (terrain.lots.iter()).filter(|l| shaped::inside(&l.rings, before));
        assert_eq!(lots.count(), 1, "no lot at {before}");
    }
}
