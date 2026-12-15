//! Following the groups here (see "Streaming the map" in `src/editor/CLAUDE.md`): what
//! is made of the chunks here (entities, lists) adds what arriving groups bring and takes
//! away what leaving ones had, touching nothing else (`Following`, `ByGroup`).
//!
//! The rule that keeps it the same as making everything at once: an item made of the
//! map (a barricade, a parked car, a tile of tufts) is a function of the map and of the
//! groups here among those its making can look at (`ByGroup`'s boxes, a superset). So
//! one made whole only changes when one of those groups goes, and one left out (its
//! ground missing) only when one of them comes.

use std::collections::{BTreeMap, HashMap};

use super::*;

/// What a consumer saw of the map last (`follow`): its fingerprint and revision, and
/// each group here with the revision it came at (a group gone and come again is another).
#[derive(Default, Clone)]
pub struct Following {
    map: Option<(u64, u64)>,
    had: BTreeMap<u32, u64>,
}

/// The groups that came and went since the last look (`Following::follow`); on another
/// map (`new`) every group here came.
#[derive(Default, Debug)]
pub struct Followed {
    pub new: bool,
    pub came: Vec<UVec2>,
    pub went: Vec<UVec2>,
}

impl Following {
    /// What changed since the last call, `None` if nothing did (the same map and revision).
    pub fn follow(&mut self, terrain: &Terrain) -> Option<Followed> {
        let map = (terrain.fingerprint, terrain.revision());
        if self.map == Some(map) {
            return None;
        }
        // Another map, or the same one read again (its revision starting over).
        let new = self
            .map
            .is_none_or(|(fingerprint, revision)| fingerprint != map.0 || revision > map.1);
        self.map = Some(map);
        let now: BTreeMap<u32, u64> = terrain.groups_came().into_iter().collect();
        let gx = terrain.group_count().x;
        let group = |i: u32| UVec2::new(i % gx, i / gx);
        let mut followed = Followed { new, ..default() };
        if new {
            self.had.clear();
        }
        for (&i, &came) in &now {
            if self.had.get(&i) != Some(&came) {
                followed.came.push(group(i));
            }
        }
        for (&i, &came) in &self.had {
            if now.get(&i) != Some(&came) {
                followed.went.push(group(i));
            }
        }
        self.had = now;
        Some(followed)
    }

    /// Forgets what it saw: the next `follow` is a new map's.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// Items on the map (by their place in a list), by the groups the making of each can
/// look at (a box round it: `Terrain::groups_in`), for `touching`.
#[derive(Default, Clone)]
pub struct ByGroup {
    items: HashMap<UVec2, Vec<u32>>,
}

impl ByGroup {
    /// `boxes` (each item's lowest and highest corner it may look at, in the list's order).
    pub fn new(terrain: &Terrain, boxes: impl Iterator<Item = (Vec2, Vec2)>) -> Self {
        let mut items: HashMap<UVec2, Vec<u32>> = HashMap::new();
        for (k, (lo, hi)) in boxes.enumerate() {
            for g in terrain.groups_in(lo, hi) {
                items.entry(g).or_default().push(k as u32);
            }
        }
        Self { items }
    }

    /// The items any of `groups` touches (ascending, each once).
    pub fn touching(&self, groups: &[UVec2]) -> Vec<usize> {
        let mut found: Vec<usize> = (groups.iter())
            .flat_map(|g| self.items.get(g).into_iter().flatten())
            .map(|&k| k as usize)
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// Which items to make again after `followed`, of those made (`made(k)`) and left out: on
/// a new map every one; else those made a group they may look at went from, and those
/// left out a group they may look at came to. Ascending.
pub fn to_redo(
    followed: &Followed,
    by_group: &ByGroup,
    count: usize,
    made: impl Fn(usize) -> bool,
) -> Vec<usize> {
    if followed.new {
        return (0..count).collect();
    }
    let went = (by_group.touching(&followed.went).into_iter()).filter(|&k| made(k));
    let came = (by_group.touching(&followed.came).into_iter()).filter(|&k| !made(k));
    let mut redo: Vec<usize> = went.chain(came).collect();
    redo.sort_unstable();
    redo.dedup();
    redo
}

impl Terrain {
    /// The groups here, each by its index (row-major in z) with the revision it came at
    /// (0 on a map read whole or made up).
    pub(crate) fn groups_came(&self) -> Vec<(u32, u64)> {
        match &self.stream {
            Some(stream) => (stream.groups.iter())
                .map(|(&i, group)| (i, group.came))
                .collect(),
            None => {
                let gx = self.group_count().x;
                (self.groups().into_iter())
                    .map(|g| (g.y * gx + g.x, 0))
                    .collect()
            }
        }
    }
}
