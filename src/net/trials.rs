//! The dyno's trial builds (`ToServer::BakeFor`): a player tries other settings of their
//! car's engine (cam timing, boost, a carburettor's) on the rollers, and the server bakes
//! the maps the game needs for them, as it bakes a car's (the game never bakes): in the
//! same queue (`bakes`), one wish a player (a newer replaces the one before).

use bevy::prelude::*;

use super::bakes::{BakedMaps, Ticket};
use super::protocol::ToClient;
use super::server::Peer;
use super::wire::Blob;
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::maps;
use crate::physics::engine::parts::Parts;
use crate::spec::CarSpec;

/// A player's wish.
pub struct Wish {
    baking: Ticket,
}

/// The answer to a wish the maps are there for: shipped with the server or baked here.
fn answer(print: u64, baked: &BakedMaps) -> Option<ToClient> {
    let text = crate::physics::engine::store::packed(print).or_else(|| baked.packed(print))?;
    Some(ToClient::BakedFor {
        fingerprint: print,
        text: Some(Blob(text)),
        why: String::new(),
    })
}

/// `parts` as the hardware to bake for the player whose car is `spec`, or why not: they
/// must be the car's own engine as fitted, only set otherwise (cam timing, boost, the
/// carburettor's knobs: what the dyno sets), so no one has the server bake made-up
/// hardware. (The header room is the car's.)
fn trial_hardware(spec: Option<&CarSpec>, parts: &Parts) -> Result<EngineHardware, String> {
    let fitted = &spec.ok_or("There's no car to try it in.")?.parts;
    if !fitted.runs() {
        return Err("The engine lacks a part it needs to run.".into());
    }
    let mut same = parts.clone();
    same.intake_timing = fitted.intake_timing;
    same.exhaust_timing = fitted.exhaust_timing;
    same.boost = fitted.boost;
    same.carburettor = fitted.carburettor;
    same.exhaust = fitted.exhaust.clone();
    same.intake = fitted.intake.clone();
    same.cooling = fitted.cooling;
    same.fuel_pump = fitted.fuel_pump;
    if same != *fitted {
        return Err("That isn't the engine in your car.".into());
    }
    let mut parts = parts.clone();
    parts.exhaust = fitted.exhaust.clone();
    parts.intake = fitted.intake.clone();
    parts.cooling = fitted.cooling;
    parts.fuel_pump = fitted.fuel_pump;
    Ok(parts.hardware())
}

/// A player asks for the maps of their engine built of `parts`: answered at once if the
/// maps are there or the parts are refused, else wished for (replacing a wish waiting).
pub fn ask(peer: &mut Peer, parts: &Parts, baked: &mut BakedMaps) {
    let hardware = match trial_hardware(peer.shadow.spec(), parts) {
        Ok(hardware) => hardware,
        Err(why) => {
            peer.trial = None;
            peer.tell(&ToClient::BakedFor {
                fingerprint: maps::fingerprint(&parts.hardware()),
                text: None,
                why,
            });
            return;
        }
    };
    let print = maps::fingerprint(&hardware);
    if let Some(answer) = answer(print, baked) {
        peer.trial = None;
        peer.tell(&answer);
        return;
    }
    let counted = peer.counted();
    if !baked.at_hand(&hardware)
        && let Some(why) = baked.too_many(counted.as_deref())
    {
        peer.trial = None;
        peer.tell(&ToClient::BakedFor {
            fingerprint: print,
            text: None,
            why,
        });
        return;
    }
    let baking = baked.want(&hardware, counted.as_deref());
    peer.trial = Some(Wish { baking });
}

/// Between server frames: the bakes go on, and the players who wished for maps done are told.
pub fn run(mut baked: ResMut<BakedMaps>, mut peers: Query<&mut Peer>) {
    baked.go_on();
    for mut peer in &mut peers {
        let Some(wish) = &peer.trial else {
            continue;
        };
        if let Some(answer) = answer(wish.baking.print, &baked) {
            peer.trial = None;
            peer.tell(&answer);
        }
    }
}
