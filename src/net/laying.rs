//! Ways found for what players have made of tube (`ToServer::Lay`, `geometry::exhaust::routing`): each on
//! a thread of its own at the lowest priority, `MOST_RUNNING` at once over all players, one waiting a
//! player (a newer takes its place). The answer is only a plan: what's made of it is asked for as any
//! other work, and checked then.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use super::protocol::ToClient;
use super::server::Peer;
use crate::catalogue::Shared;
use crate::geometry::exhaust::making::{Plan, Wanted};
use crate::geometry::exhaust::routing;
use crate::items::Item;
use crate::shops::{Job, Shop};

/// Searches running at once, over all players.
const MOST_RUNNING: usize = 2;

struct Order {
    who: Entity,
    id: u32,
    wanted: Wanted,
    car: Item,
    catalogue: Shared,
}

struct Search {
    who: Entity,
    id: u32,
    found: Arc<Mutex<Option<Result<Plan, String>>>>,
}

#[derive(Resource, Default)]
pub struct Laying {
    waiting: Vec<Order>,
    running: Vec<Search>,
}

/// `peer` (`who`) wants a way for `wanted` in their car, at the shop it's at.
pub fn ask(
    peer: &mut Peer,
    who: Entity,
    (id, wanted): (u32, Wanted),
    laying: &mut Laying,
    shops: &[Shop],
    catalogue: &Shared,
) {
    laying.waiting.retain(|order| order.who != who);
    let makes = (peer.at_shop().and_then(|at| shops.get(at)))
        .is_some_and(|shop| shop.kind.does(Job::Tubes));
    let car = peer.shadow.spec().map(|spec| spec.car.clone());
    let why = match car {
        _ if !makes => "Nobody bends tubes here",
        None => "You have no car yet",
        Some(_) if peer.shadow.lent() => "Not while you drive a lent car",
        Some(car) => {
            laying.waiting.push(Order {
                who,
                id,
                wanted,
                car,
                catalogue: catalogue.clone(),
            });
            return;
        }
    };
    peer.tell(&ToClient::Laid {
        id,
        plan: None,
        why: why.into(),
    });
}

/// Between server frames: those done are told, and the next ones started.
pub fn run(mut laying: ResMut<Laying>, mut peers: Query<&mut Peer>) {
    if laying.running.is_empty() && laying.waiting.is_empty() {
        return;
    }
    let Laying { waiting, running } = &mut *laying;
    running.retain(|search| {
        let found = search.found.lock().ok().and_then(|mut found| found.take());
        // (A search that broke off has let go of its place for it.)
        let found = match found {
            Some(found) => found,
            None if Arc::strong_count(&search.found) == 1 => {
                error!("Finding a way for a pipe broke off");
                Err("That can't be worked out".into())
            }
            None => return true,
        };
        if let Ok(mut peer) = peers.get_mut(search.who) {
            let (plan, why) = match found {
                Ok(plan) => (Some(plan), String::new()),
                Err(why) => (None, why),
            };
            peer.tell(&ToClient::Laid {
                id: search.id,
                plan,
                why,
            });
        }
        false
    });
    waiting.retain(|order| peers.contains(order.who));
    while running.len() < MOST_RUNNING {
        // (One at a time a player.)
        let next = (waiting.iter()).position(|order| running.iter().all(|s| s.who != order.who));
        let Some(next) = next else {
            break;
        };
        let order = waiting.remove(next);
        let found = Arc::default();
        running.push(Search {
            who: order.who,
            id: order.id,
            found: Arc::clone(&found),
        });
        std::thread::spawn(move || {
            super::bakes::lowest_priority();
            let plan = routing::plan(&order.catalogue, &order.car, &order.wanted);
            if let Ok(mut found) = found.lock() {
                *found = Some(plan);
            }
        });
    }
}
