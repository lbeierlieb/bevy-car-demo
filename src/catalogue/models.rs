//! The built-in catalogue's body models (`tools/models/`, see "Car models"): the server
//! has them and sends them to players who ask (`ToServer::Model`); the game has none of
//! its own.

use crate::body::model;

/// The models by name (the script's).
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
];

/// The fingerprint of the model called `name` (for `Body::model`).
pub fn fingerprint(name: &str) -> u64 {
    let (_, text) = (MODELS.iter())
        .find(|m| m.0 == name)
        .unwrap_or_else(|| panic!("no model {name}"));
    model::fingerprint(text)
}

/// The model with `fingerprint`'s text, if it's one of these.
pub fn text(fingerprint: u64) -> Option<&'static str> {
    (MODELS.iter())
        .map(|m| m.1)
        .find(|text| model::fingerprint(text) == fingerprint)
}

/// All of them, by name (tests, and the shot hook's offline modes, which have no server
/// to send them).
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    MODELS.iter().copied()
}
