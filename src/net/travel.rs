//! Quick travel, the server's side (see `travel`): a player asks to be flown to a travel
//! point (`ToServer::Travel`); the server checks they may and has the rocket fly their
//! car there (`Shadow::travel`, `travel::flight`), or says why not
//! (`ToClient::TravelRefused`). Never in an event (its lobby or round, a car hunt's
//! hunted too) or while watching another player; the car's own checks are the shadow's.

use std::collections::HashSet;

use bevy::prelude::*;

use super::protocol::{PlayerId, ToClient};
use super::server::{Peer, Server};
use crate::events::rounds::Rounds;
use crate::terrain::Terrain;
use crate::traffic::Realm;

/// Why quick travel was refused, besides the car's own reasons.
const IN_EVENT: &str = "Not while you're in an event.";
const WATCHING: &str = "Not while you watch another player.";
const NO_SUCH: &str = "There's no such place to fly to.";

/// Takes up what players asked to be flown to.
pub fn run(
    mut peers: Query<(&mut Peer, Option<&Realm>)>,
    (server, rounds, terrain): (Res<Server>, Res<Rounds>, Res<Terrain>),
) {
    if peers.iter().all(|(peer, _)| peer.travel_asked.is_none()) {
        return;
    }
    let in_rounds: HashSet<PlayerId> = (rounds.iter())
        .flat_map(|round| round.players.iter().copied())
        .collect();
    for (mut peer, realm) in &mut peers {
        let peer = &mut *peer;
        let Some(to) = peer.travel_asked.take() else {
            continue;
        };
        let done = match server.travel().get(usize::from(to)) {
            None => Err(NO_SUCH),
            Some(_) if Realm::of(realm) != Realm::NORMAL || in_rounds.contains(&peer.id) => {
                Err(IN_EVENT)
            }
            Some(_) if peer.following.is_some() => Err(WATCHING),
            Some(point) => (peer.shadow)
                .travel(
                    &terrain,
                    (point.at, point.yaw()),
                    (&point.name, server.trip_pace),
                )
                .map(|()| &point.name),
        };
        match done {
            Ok(name) => info!("Player {} flies to {name}", peer.id),
            Err(why) => peer.tell(&ToClient::TravelRefused(why.to_string())),
        }
    }
}
