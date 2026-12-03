//! Watching another player, the server's side: a player asks to watch someone
//! (`ToServer::Follow`); while they do, the server holds their car (`Shadow::hold`: it
//! brakes to a stop and parks, seen and run into as ever) and sends them the cars around
//! the watched one's, in its world (`server::send`). Only from the normal world, outside
//! every round (lobbies too), and only players with a car (no AI drivers). Both are told
//! when it starts and ends (`ToClient::Following`, `ToClient::Watched`).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::protocol::{CarId, PlayerId, ToClient};
use super::server::Peer;
use crate::events::rounds::Rounds;
use crate::traffic::Realm;

/// Why watching didn't start or is over (not our own wish).
const GONE: &str = "The player you watched isn't here any more";
const NOT_HERE: &str = "That player can't be watched right now";
const IN_ROUND: &str = "Not while you're in an event";
const YOURSELF: &str = "That's you";

/// Takes up what players asked to watch, ends watching that can't go on, holds the
/// watchers' cars, and tells whom it concerns.
pub fn run(mut peers: Query<(&mut Peer, Option<&Realm>)>, rounds: Res<Rounds>) {
    let in_rounds: HashSet<PlayerId> = (rounds.iter())
        .flat_map(|round| round.players.iter().copied())
        .collect();
    // Who can be watched: players let in, with a car on the road.
    let watchable: HashMap<PlayerId, CarId> = (peers.iter())
        .filter(|(peer, _)| peer.bot.is_none() && peer.name.is_some() && peer.state.is_some())
        .map(|(peer, _)| (peer.id, peer.car))
        .collect();
    // Who's to be told they're watched now, or not (whom, by whom).
    let mut watched: Vec<(PlayerId, PlayerId, bool)> = Vec::new();
    for (mut peer, realm) in &mut peers {
        let peer = &mut *peer;
        if peer.bot.is_some() {
            continue;
        }
        let free =
            Realm::of(realm) == Realm::NORMAL && !in_rounds.contains(&peer.id) && !peer.carless();
        let asked = peer.follow_asked.take();
        let wanted = asked.unwrap_or(peer.following.map(|(player, _)| player));
        let (now, why) = match wanted {
            None => (None, ""),
            Some(player) if player == peer.id => (None, YOURSELF),
            Some(_) if !free => (None, IN_ROUND),
            Some(player) => match watchable.get(&player) {
                Some(&car) => (Some((player, car)), ""),
                None if asked.is_some() => (None, NOT_HERE),
                None => (None, GONE),
            },
        };
        peer.shadow.hold(now.is_some());
        if now == peer.following && asked.is_none() {
            continue;
        }
        if let Some((was, _)) = peer.following.filter(|_| now != peer.following) {
            watched.push((was, peer.id, false));
        }
        if let Some((player, _)) = now.filter(|_| now != peer.following) {
            watched.push((player, peer.id, true));
        }
        peer.following = now;
        peer.tell(&ToClient::Following {
            player: now.map(|(player, _)| player),
            car: now.map_or(0, |(_, car)| car),
            why: why.to_string(),
        });
    }
    for (whom, by, on) in watched {
        if let Some((mut peer, _)) = peers.iter_mut().find(|(peer, _)| peer.id == whom) {
            peer.tell(&ToClient::Watched { by, on });
        }
    }
}
