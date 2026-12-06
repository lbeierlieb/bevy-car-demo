//! The dyno's trial builds (`ToServer::BakeFor`): a player tries other settings of their
//! car's engine (cam timing, boost, a carburettor's) on the rollers, and the server bakes
//! the maps the game needs for them, as it bakes a car's (the game never bakes). One wish
//! a player (a newer replaces a waiting one), at most `MOST_RUNNING` bakes at once over
//! all players at the lowest priority, the rest waiting in the order asked; baked maps go
//! into `BakedMaps`, so anyone trying the same build gets them at once.

use std::collections::HashMap;

use bevy::prelude::*;

use super::protocol::ToClient;
use super::server::Peer;
use super::shadow::{BakedMaps, Baking};
use super::wire::Blob;
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::maps;
use crate::physics::engine::parts::Parts;
use crate::spec::CarSpec;

/// Trial bakes running at once, over all players.
pub const MOST_RUNNING: usize = 2;

/// What starts a bake (`shadow::bake`; tests put in one they finish by hand).
pub type Start = Box<dyn Fn(EngineHardware) -> Baking + Send + Sync>;

/// The trial bakes running, by fingerprint, and the count of wishes so far (their order).
#[derive(Resource)]
pub struct Trials {
    running: HashMap<u64, Baking>,
    asked: u64,
    start: Start,
}

impl Default for Trials {
    fn default() -> Self {
        Self::with_start(Box::new(super::shadow::bake))
    }
}

impl Trials {
    /// Trial bakes started by `start`.
    pub fn with_start(start: Start) -> Self {
        Self {
            running: HashMap::new(),
            asked: 0,
            start,
        }
    }

    /// How many bakes are running.
    pub fn running(&self) -> usize {
        self.running.len()
    }
}

/// A player's wish: the hardware to bake, its fingerprint, when it was asked (in order).
pub struct Wish {
    print: u64,
    hardware: EngineHardware,
    asked: u64,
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
    same.header_room = fitted.header_room;
    if same != *fitted {
        return Err("That isn't the engine in your car.".into());
    }
    let mut parts = parts.clone();
    parts.header_room = fitted.header_room;
    Ok(parts.hardware())
}

/// A player asks for the maps of their engine built of `parts`: answered at once if the
/// maps are there or the parts are refused, else wished for (replacing a wish waiting).
pub fn ask(peer: &mut Peer, parts: &Parts, baked: &BakedMaps, trials: &mut Trials) {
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
    trials.asked += 1;
    peer.trial = Some(Wish {
        print,
        hardware,
        asked: trials.asked,
    });
}

/// Between server frames: bakes done go into `BakedMaps`, the players who wished for
/// them are told, and the next wishes start baking while fewer than `MOST_RUNNING` run.
pub fn run(mut trials: ResMut<Trials>, mut baked: ResMut<BakedMaps>, mut peers: Query<&mut Peer>) {
    let done: Vec<u64> = (trials.running.iter())
        .filter_map(|(&print, baking)| {
            let maps = baking.lock().ok()?.take()?;
            info!("Baked the maps of a trial build ({print:016x})");
            baked.insert(print, maps);
            Some(print)
        })
        .collect();
    for print in done {
        trials.running.remove(&print);
    }
    for mut peer in &mut peers {
        let Some(wish) = &peer.trial else {
            continue;
        };
        if let Some(answer) = answer(wish.print, &baked) {
            peer.trial = None;
            peer.tell(&answer);
        }
    }
    while trials.running.len() < MOST_RUNNING {
        let next = (peers.iter())
            .filter_map(|peer| peer.trial.as_ref())
            .filter(|wish| !trials.running.contains_key(&wish.print))
            .min_by_key(|wish| wish.asked);
        let Some(wish) = next else {
            break;
        };
        info!("Baking the maps of a trial build ({:016x})", wish.print);
        let baking = (trials.start)(wish.hardware.clone());
        trials.running.insert(wish.print, baking);
    }
}
