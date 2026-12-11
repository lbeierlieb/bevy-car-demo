//! Waiting for the train at level crossings (user's decision: no barriers, traffic waits
//! for it; see "Railway" in `src/rail/CLAUDE.md`). A crossing is closed while the train
//! is on it or comes within `rail::WARN` (`rail::Railway::closed`, by the server's
//! clock); a driver whose path crosses a closed one ahead stops with its front
//! `STOP_BACK` before the rails' middle, as at a line, unless it can't stop comfortably
//! any more (it goes on across: the warning leaves it time) or it's already past the line.
//!
//! At every crossing, train or not, a driver doesn't go onto the rails without room for
//! it beyond them (`Driver::no_room_past_rails`, as at a junction with lights): where it
//! would stop for the car ahead (stopping as hard as it can) or a line it's held at, its
//! back must be clear of the rails by `STOP_BACK`; else it waits before them as at a
//! closed crossing. So a queue backing up over a crossing never stands on the rails.

use super::*;
use crate::rail::Closed;

/// Its front stops this far before the rails' middle (m): the bed's half and room.
const STOP_BACK: f32 = 4.5;
/// The rails looked at this far either way from where the road crosses them (m).
const REACH: f32 = 15.0;
/// Past its line by more than this (m), or unable to stop at it braking this hard
/// (m/s²), it goes on.
const PAST: f32 = 1.5;
const COMFORT: f32 = 3.0;

impl Driver {
    /// How far its front bumper (`overhang` ahead of the front axle) is from the line
    /// before the first closed crossing on its path ahead, where it's held (m).
    pub(super) fn held_by_train(&self, overhang: f32, closed: &[Closed]) -> Option<f32> {
        if closed.is_empty() {
            return None;
        }
        let path = &self.path;
        let first = path.at.partition_point(|&a| a <= self.along);
        let front = self.along + overhang;
        let mut held: Option<f32> = None;
        for k in first.saturating_sub(1)..path.points.len().saturating_sub(1) {
            if path.at[k] - self.along > LOOKAHEAD {
                break;
            }
            let (a, b) = (path.points[k], path.points[k + 1]);
            for crossing in closed {
                let (c, d) = (
                    crossing.at - crossing.way * REACH,
                    crossing.at + crossing.way * REACH,
                );
                let Some(t) = crosses(a, b, c, d) else {
                    continue;
                };
                let rails = path.at[k] + t * (path.at[k + 1] - path.at[k]);
                let to_line = rails - STOP_BACK - front;
                let can_stop = self.speed * self.speed / (2.0 * COMFORT) <= to_line + 1.0;
                if rails > self.along && to_line > -PAST && can_stop {
                    held = Some(held.map_or(to_line, |h: f32| h.min(to_line)));
                }
            }
        }
        held
    }

    /// How far its front bumper (`overhang` ahead of the front axle) is from the line
    /// before the first level crossing on `path` ahead where there's no room for it
    /// (`length` long) beyond the rails (m): where it would have to stop for what's ahead
    /// (`leader`: the gap to the car ahead and its speed; `lines`: those it's held at or
    /// not yet let past; m from the front bumper), with the car ahead stopping as hard as
    /// it can and stopping `ROUND_GAP` behind one standing, its back wouldn't be
    /// `STOP_BACK` past the rails' middle. As at a closed
    /// crossing, unless it's past the line or can't stop comfortably any more.
    pub(super) fn no_room_past_rails(
        &self,
        (network, path): (&Network, &Path),
        (overhang, length): (f32, f32),
        leader: Option<(f32, f32)>,
        lines: &[f32],
    ) -> Option<f32> {
        let front = self.along + overhang;
        // Where it would stop, from its front bumper (m).
        // (Behind one standing, as far back as it might stop to go round it.)
        let ahead = leader.map(|(gap, speed)| {
            let back = if speed < CRAWLING {
                overtaking::ROUND_GAP
            } else {
                STANDSTILL_GAP
            };
            gap - back + speed * speed / (2.0 * HARDEST_BRAKING)
        });
        let stop = (lines.iter().copied().chain(ahead)).fold(f32::INFINITY, f32::min);
        if stop == f32::INFINITY {
            return None;
        }
        for (k, &leg) in self.route.iter().enumerate().take(path.legs.len()) {
            for &r in network.rails(leg) {
                let rails = path.at_lane(k, r);
                if rails - self.along > LOOKAHEAD {
                    return None;
                }
                let to_line = rails - STOP_BACK - front;
                if to_line < -PAST {
                    continue;
                }
                let can_stop = self.speed * self.speed / (2.0 * COMFORT) <= to_line + 1.0;
                // Room for it past the rails before where it would stop.
                let room = stop - (rails + STOP_BACK - front) >= length;
                return (!room && can_stop).then_some(to_line);
            }
        }
        None
    }
}

/// Where along a–b it crosses c–d (the share of a–b), if it does.
fn crosses(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<f32> {
    let (r, s) = (b - a, d - c);
    let denominator = r.perp_dot(s);
    if denominator.abs() < 1e-9 {
        return None;
    }
    let t = (c - a).perp_dot(s) / denominator;
    let u = (c - a).perp_dot(r) / denominator;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}
