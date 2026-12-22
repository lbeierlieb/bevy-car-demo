//! The built-in catalogue's body models (`tools/models/`, see "Car models"): the server
//! has them and sends them to players who ask (`ToServer::Model`); the game has none of
//! its own. Besides the chassis' bodies, the models of what isn't a catalogue car (the
//! lorry, the tractors, `looks::Rig`; the train, `crate::rail`; the quick travel rocket,
//! `crate::travel`).

use std::sync::LazyLock;

#[cfg(any(test, server))]
use std::collections::HashMap;

use crate::body::model;

/// The chassis' models by name (the script's).
const MODELS: &[(&str, &str)] = &[
    ("vireo", include_str!("models/vireo.model")),
    ("tessel", include_str!("models/tessel.model")),
    ("merrow", include_str!("models/merrow.model")),
    ("aldine", include_str!("models/aldine.model")),
    ("bothy", include_str!("models/bothy.model")),
    ("harlow", include_str!("models/harlow.model")),
    ("corwin", include_str!("models/corwin.model")),
    ("linnet", include_str!("models/linnet.model")),
    ("skerry", include_str!("models/skerry.model")),
    ("pipit", include_str!("models/pipit.model")),
    ("shrike", include_str!("models/shrike.model")),
];

/// The models of rigs (traffic that isn't a catalogue car), by name: drawn whole, the
/// shell only.
const RIGS: &[(&str, &str)] = &[
    ("lorry", include_str!("models/lorry.model")),
    ("tractor", include_str!("models/tractor.model")),
    (
        "tractor_cultivator",
        include_str!("models/tractor_cultivator.model"),
    ),
];

/// The railway's train (`crate::rail`), drawn whole as a rig is.
const TRAINS: &[(&str, &str)] = &[("train", include_str!("models/train.model"))];

/// Quick travel's rocket (`crate::travel`), drawn piece by piece.
const ROCKETS: &[(&str, &str)] = &[("rocket", include_str!("models/rocket.model"))];

/// Every model's name, text and fingerprint, worked out once (hashing them all, 2.5 MB,
/// took milliseconds of the server's thread at each ask for one).
static ALL: LazyLock<Vec<(&str, &str, u64)>> = LazyLock::new(|| {
    (MODELS.iter().chain(RIGS).chain(TRAINS).chain(ROCKETS))
        .map(|&(name, text)| (name, text, model::fingerprint(text)))
        .collect()
});

/// Every model's text packed for the network (`store::pack`), by fingerprint: packed
/// once (`pack_ahead`), not at each ask.
#[cfg(any(test, server))]
static PACKED: LazyLock<HashMap<u64, Vec<u8>>> = LazyLock::new(|| {
    (ALL.iter())
        .map(|&(_, text, print)| (print, crate::physics::engine::store::pack(text)))
        .collect()
});

/// The names of the chassis' models, for people.
pub fn names() -> Vec<&'static str> {
    MODELS.iter().map(|m| m.0).collect()
}

/// The fingerprint of the chassis' model called `name`, if there's one.
pub fn find(name: &str) -> Option<u64> {
    (MODELS.iter().any(|m| m.0 == name)).then(|| fingerprint(name))
}

/// The fingerprint of the model called `name` (for `Body::model`, `Rig::model`,
/// `rail::TrainLooks::model`, the rocket's in `ToClient::Travel`).
pub fn fingerprint(name: &str) -> u64 {
    (ALL.iter())
        .find(|m| m.0 == name)
        .unwrap_or_else(|| panic!("no model {name}"))
        .2
}

/// The model with `fingerprint`'s text, if it's one of these.
pub fn text(fingerprint: u64) -> Option<&'static str> {
    (ALL.iter()).find(|m| m.2 == fingerprint).map(|m| m.1)
}

/// The model with `fingerprint`'s text packed for the network (`store::unpack` reads
/// it), if it's one of these: what the server answers `ToServer::Model` with.
#[cfg(any(test, server))]
pub fn packed(fingerprint: u64) -> Option<Vec<u8>> {
    PACKED.get(&fingerprint).cloned()
}

/// Packs the models now, on a thread of its own (a server starting: the first asks
/// then find them packed, the server's thread never packs).
#[cfg(server)]
pub fn pack_ahead() {
    std::thread::spawn(|| LazyLock::force(&PACKED));
}

/// The chassis' models, by name.
#[cfg(test)]
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    MODELS.iter().copied()
}

/// The rigs' models, by name.
#[cfg(test)]
pub fn rigs() -> impl Iterator<Item = (&'static str, &'static str)> {
    RIGS.iter().copied()
}

#[cfg(test)]
mod tests {
    /// What answering a game's ask for a model (`ToServer::Model`) and for stock engine
    /// maps (`ToServer::Maps`) costs on the server's thread, each (ms).
    #[test]
    #[ignore]
    fn answering_models_and_maps_costs() {
        use crate::physics::engine::store;
        let prints: Vec<u64> = (super::MODELS.iter().chain(super::RIGS).chain(super::TRAINS))
            .map(|(_, text)| crate::body::model::fingerprint(text))
            .collect();
        for round in ["first", "again"] {
            let started = std::time::Instant::now();
            for &print in &prints {
                std::hint::black_box(super::packed(print).unwrap());
            }
            let models = started.elapsed().as_secs_f64() * 1e3 / prints.len() as f64;
            use crate::physics::engine::hardware::EngineHardware;
            let maps: Vec<u64> = [EngineHardware::default(), EngineHardware::turbo()]
                .iter()
                .map(crate::physics::engine::maps::fingerprint)
                .collect();
            let started = std::time::Instant::now();
            for &print in &maps {
                std::hint::black_box(store::packed(print));
            }
            let packed = started.elapsed().as_secs_f64() * 1e3 / maps.len() as f64;
            println!("{round}: a model {models:.1} ms, stock maps {packed:.1} ms");
        }
    }
}
