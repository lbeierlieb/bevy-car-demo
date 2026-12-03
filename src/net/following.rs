//! Watching another player, the game's side of the connection: whom we watch
//! (`ToClient::Following`), and how late everything is shown meanwhile.
//!
//! While we watch, nothing is predicted (the server holds our car, `car::Spectating`):
//! every car, ours too, is shown as it was `delay` before the latest the server's word
//! can have come by now, between two of its states (`Connection::meet_time`). So what's
//! drawn is what the server simulated, never corrected, and all of it on one timeline.
//! The delay covers the time between two states of the watched car (30 a second near
//! it) and how late they come: the worst of the last `MEMORY`, followed up quickly and
//! down slowly (showing things a little slower or faster meanwhile).

use std::collections::VecDeque;

use super::protocol::{CarId, PlayerId};

/// The least and most a watcher's view is shown behind the server's latest (s).
pub const LEAST_DELAY: f64 = 0.1;
pub const MOST_DELAY: f64 = 0.3;
/// The time between two states of a car near the one watched (s), and room beyond the
/// latest late state's lateness (s).
const STATE_GAP: f64 = 1.0 / 30.0;
const ROOM: f64 = 0.02;
/// How long the states' lateness is remembered (s).
const MEMORY: f64 = 2.0;
/// How fast the delay follows: up and down (s a second).
const RISE: f64 = 0.2;
const FALL: f64 = 0.02;
/// How long a notice about watching shows (s).
pub const NOTICE_SHOWN: f64 = 5.0;

/// Whom we watch, as the server said.
#[derive(Clone, Debug)]
pub struct Following {
    pub player: PlayerId,
    pub car: CarId,
    /// How far behind the server's latest everything is shown (s).
    pub delay: f64,
    /// When the watched car's latest states came (s, our clock) and how much later than
    /// the quickest they came (s).
    late: VecDeque<(f64, f64)>,
    /// When the delay was last brought along (s).
    settled: Option<f64>,
}

impl Following {
    pub fn new(player: PlayerId, car: CarId) -> Self {
        Self {
            player,
            car,
            delay: LEAST_DELAY,
            late: VecDeque::new(),
            settled: None,
        }
    }

    /// A state of the watched car came at `now`, `late` later than the quickest.
    pub fn heard(&mut self, now: f64, late: f64) {
        self.late.push_back((now, late.max(0.0)));
        while self.late.front().is_some_and(|&(at, _)| now - at > MEMORY) {
            self.late.pop_front();
        }
    }

    /// The delay brought along towards what the states' lateness asks for, at `now`.
    pub fn settle(&mut self, now: f64) {
        let dt = self.settled.map_or(0.0, |before| (now - before).max(0.0));
        self.settled = Some(now);
        let worst = self.late.iter().map(|&(_, late)| late).fold(0.0, f64::max);
        let wanted = (STATE_GAP + worst + ROOM).clamp(LEAST_DELAY, MOST_DELAY);
        self.delay = if wanted > self.delay {
            (self.delay + RISE * dt).min(wanted)
        } else {
            (self.delay - FALL * dt).max(wanted)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delay_follows_how_late_states_come() {
        let mut following = Following::new(2, 7);
        following.settle(0.0);
        // On time: the least.
        for i in 0..60 {
            let now = f64::from(i) / 30.0;
            following.heard(now, 0.0);
            following.settle(now);
        }
        assert_eq!(following.delay, LEAST_DELAY);
        // States coming 150 ms late now and then: up quickly to cover them.
        for i in 60..120 {
            let now = f64::from(i) / 30.0;
            following.heard(now, if i % 10 == 0 { 0.15 } else { 0.0 });
            following.settle(now);
        }
        let covered = STATE_GAP + 0.15 + ROOM;
        assert!(
            (following.delay - covered).abs() < 1e-9,
            "{}",
            following.delay
        );
        // Never past the most, and down slowly once they're on time again.
        following.heard(4.0, 1.0);
        following.settle(6.0);
        assert_eq!(following.delay, MOST_DELAY);
        following.heard(9.0, 0.0);
        following.settle(10.0);
        assert!((following.delay - (MOST_DELAY - FALL * 4.0)).abs() < 1e-9);
    }
}
