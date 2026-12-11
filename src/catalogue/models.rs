//! The built-in catalogue's body models (`tools/models/`, see "Car models"): the server
//! has them and sends them to players who ask (`ToServer::Model`); the game has none of
//! its own. Besides the chassis' bodies, the models of what isn't a catalogue car (the
//! lorry, the tractors, `looks::Rig`; the train, `crate::rail`).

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

/// The fingerprint of the model called `name` (for `Body::model`, `Rig::model`,
/// `rail::TrainLooks::model`).
pub fn fingerprint(name: &str) -> u64 {
    let (_, text) = (MODELS.iter().chain(RIGS).chain(TRAINS))
        .find(|m| m.0 == name)
        .unwrap_or_else(|| panic!("no model {name}"));
    model::fingerprint(text)
}

/// The model with `fingerprint`'s text, if it's one of these.
pub fn text(fingerprint: u64) -> Option<&'static str> {
    (MODELS.iter().chain(RIGS).chain(TRAINS))
        .map(|m| m.1)
        .find(|text| model::fingerprint(text) == fingerprint)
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
