//! Engine maps the game keeps: those the server sent (for our car, or for a build tried
//! at the dyno) are cached (`~/.cache/car-sim/engines`, IndexedDB on the web), so
//! going back to a build is quick. The game never bakes maps: the server does.

use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::maps::{self, EngineMaps};
use crate::storage::Folder;

const MAPS: Folder = Folder {
    cache: true,
    name: "engines",
    extension: "maps",
    web_prefix: "car-sim-maps:",
};

/// The maps for `hardware` if they're here: a factory engine's, or cached ones.
pub fn at_hand(hardware: &EngineHardware) -> Option<EngineMaps> {
    EngineMaps::stock(hardware).or_else(|| {
        let text = MAPS.load(&cache_name(hardware))?;
        EngineMaps::from_text(&text, maps::fingerprint(hardware))
    })
}

/// The maps an engine of `parts` runs on if they're here (see `at_hand`); one that can't
/// run (`Parts::runs`) needs none and has blank ones at once (never asked of the server).
pub fn maps_for(parts: &crate::physics::engine::parts::Parts) -> Option<EngineMaps> {
    match parts.runs() {
        true => at_hand(&parts.hardware()),
        false => Some(EngineMaps::blank()),
    }
}

/// Caches maps' text (`EngineMaps::to_text`) for the hardware with `fingerprint` (as the
/// server sent them).
pub fn keep_text(fingerprint: u64, text: &str) {
    if let Err(e) = MAPS.save(&format!("{fingerprint:016x}"), text) {
        bevy::log::warn!("Couldn't cache engine maps: {e}");
    }
}

/// Drops the cached maps for `hardware` (tests that need them not to be here).
#[cfg(test)]
pub fn forget(hardware: &EngineHardware) {
    MAPS.delete(&cache_name(hardware));
}

fn cache_name(hardware: &EngineHardware) -> String {
    format!("{:016x}", maps::fingerprint(hardware))
}
