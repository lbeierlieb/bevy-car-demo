//! The heist's rules, the robber's settings and how a round of it ended (the round itself
//! is `round`'s; see "Heists" in `src/events/CLAUDE.md`).
//!
//! Stopping on a bank's marker opens a private round of one: the robber picks how much to
//! take (`LOOT`), which sets the heat (`heat`). Running, it's in a realm of its own: the
//! car starts by the bank, and the server picks one of the bank's escape points (the more
//! loot, the farther: `pick_escape`). Stopping within `ESCAPE_RANGE` of it, slower than
//! `ESCAPE_SPEED`, gets away with the loot (paid then: the escort flies them to the garage
//! park). Slower than `BUST_SPEED` for `BUST_TIME` with a police car within `BUST_RANGE`,
//! they're busted: the police impound the car, and the robber is put in the garage park's
//! hall without one. Giving up (or leaving) is a bust too.

use bevy::math::Vec2;

use crate::net::wire::{Reader, Wire};

/// A player may rob a bank once in this long (s, the server's clock; for the session).
pub const COOLDOWN: f64 = 600.0;

/// What can be taken (€), in steps.
pub const LOOT: [u32; 11] = [
    2_000, 5_000, 10_000, 20_000, 30_000, 50_000, 70_000, 100_000, 150_000, 200_000, 250_000,
];
/// The most loot of each heat level (€): 1 up to the first, 5 up to the last.
const HEAT: [u32; 5] = [10_000, 30_000, 70_000, 150_000, 250_000];
pub const HOTTEST: u8 = HEAT.len() as u8;
/// The robber gets away stopped this near the escape point (m), slower than this (m/s).
pub const ESCAPE_RANGE: f32 = 8.0;
pub const ESCAPE_SPEED: f32 = 10.0 / 3.6;
/// What each heat level sends after the robber (`force`): how many police cars, how long
/// after the start they come (s), how much over the limit they go (a share of it), how
/// many of them cut the robber off rather than ram (one in this many), whether they set up
/// roadblocks and whether a helicopter follows the robber (telling the police where they
/// are wherever they are).
pub struct Level {
    pub cars: usize,
    pub join: f32,
    pub over: f32,
    pub cut_off_every: u32,
    pub roadblocks: bool,
    pub helicopter: bool,
}

pub const LEVELS: [Level; HEAT.len()] = [
    Level {
        cars: 2,
        join: 25.0,
        over: 0.2,
        cut_off_every: 2,
        roadblocks: false,
        helicopter: false,
    },
    Level {
        cars: 3,
        join: 20.0,
        over: 0.35,
        cut_off_every: 2,
        roadblocks: false,
        helicopter: false,
    },
    Level {
        cars: 5,
        join: 15.0,
        over: 0.5,
        cut_off_every: 2,
        roadblocks: true,
        helicopter: false,
    },
    Level {
        cars: 7,
        join: 10.0,
        over: 0.7,
        cut_off_every: 2,
        roadblocks: true,
        helicopter: true,
    },
    // More ramming: only one in three cuts off.
    Level {
        cars: 10,
        join: 5.0,
        over: 0.9,
        cut_off_every: 3,
        roadblocks: true,
        helicopter: true,
    },
];

/// Heat level `heat`'s (1 to `HOTTEST`).
pub fn level(heat: u8) -> &'static Level {
    &LEVELS[usize::from(heat.clamp(1, HOTTEST) - 1)]
}

/// The police a heist at `heat` gets, roadblocks (if any) on the way to `escape`.
pub fn force(heat: u8, escape: Option<Vec2>) -> crate::traffic::Force {
    let level = level(heat);
    crate::traffic::Force {
        cars: level.cars,
        join: level.join,
        keen: 1.0 + level.over,
        cut_off_every: level.cut_off_every,
        roadblocks: escape.filter(|_| level.roadblocks),
        informed: level.helicopter,
    }
}
/// The robber is busted when their car is slower than this (m/s) for this long (s) with a
/// police car (not knocked out) within this (m) of it. A wrecked or stalled car is slow
/// like any other.
pub const BUST_SPEED: f32 = 10.0 / 3.6;
pub const BUST_TIME: f64 = 5.0;
pub const BUST_RANGE: f32 = 12.0;

/// How hot `loot` (€) makes it: 1 to `HOTTEST`.
pub fn heat(loot: u32) -> u8 {
    let level = HEAT.iter().position(|&most| loot <= most);
    level.map_or(HOTTEST, |i| i as u8 + 1)
}

/// Which of `escapes` (the bank's, map x and z) a heist at heat `heat` gets away from,
/// the bank being at `bank`: ordered by distance from it, the hotter the farther, one of
/// two neighbours by `roll` (any number: the server's dice).
pub fn pick_escape(escapes: &[Vec2], bank: Vec2, heat: u8, roll: u64) -> Option<u8> {
    if escapes.is_empty() {
        return None;
    }
    let mut order: Vec<usize> = (0..escapes.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (escapes[a].distance(bank), escapes[b].distance(bank));
        a.total_cmp(&b)
    });
    let last = order.len() - 1;
    let share = f32::from(heat.clamp(1, HOTTEST) - 1) / f32::from(HOTTEST - 1);
    let low = ((share * last as f32).floor() as usize).min(last);
    let high = (low + 1).min(last);
    let i = if roll.is_multiple_of(2) { low } else { high };
    u8::try_from(order[i]).ok()
}

/// What the robber sets, and (the server's word) when they may rob again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How much they take (€, one of `LOOT`).
    pub loot: u32,
    /// From when on (the server's clock, whole s) the robber may rob a bank again
    /// (`COOLDOWN` after their last heist started); 0: any time. Only the server sets it.
    pub ready: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            loot: LOOT[2],
            ready: 0,
        }
    }
}

impl Settings {
    /// Within what can be set: the step of `LOOT` nearest.
    pub fn clamped(self) -> Self {
        let loot = (LOOT.into_iter())
            .min_by_key(|&step| step.abs_diff(self.loot))
            .unwrap_or(LOOT[0]);
        Self { loot, ..self }
    }

    /// How long until the robber may rob again (s) at `now` (the server's clock).
    pub fn wait(&self, now: f64) -> f64 {
        (f64::from(self.ready) - now).max(0.0)
    }

    pub fn heat(&self) -> u8 {
        heat(self.loot)
    }
}

/// How a heist ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ending {
    /// They got away, this long after the start (s).
    Escaped(f32),
    /// The police stopped them this long after the start (s), or they gave up (left the
    /// round or the server): the car is impounded.
    Busted { after: f32, gave_up: bool },
}

/// The last heist's end, as shown in the lobby afterwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// Who robbed the bank (as they were called).
    pub robber: String,
    /// What they took (€).
    pub loot: u32,
    pub ending: Ending,
}

impl Outcome {
    /// For people.
    pub fn text(&self) -> String {
        let (name, loot) = (
            &self.robber,
            crate::trade::euros(i64::from(self.loot) * 100),
        );
        let time = |after: f32| {
            let after = after.max(0.0) as u32;
            format!("{}:{:02}", after / 60, after % 60)
        };
        match self.ending {
            Ending::Escaped(after) => format!("{name} got away with {loot} in {}", time(after)),
            Ending::Busted {
                gave_up: false,
                after,
            } => format!(
                "{name} was busted after {}: the police impounded the car, the {loot} are \
                 back in the bank",
                time(after)
            ),
            Ending::Busted { gave_up: true, .. } => {
                format!("{name} gave up: the police impounded the car, the {loot} stay in the bank")
            }
        }
    }

    /// The server's line in everyone's chat.
    pub fn news(&self) -> String {
        let (name, loot) = (
            &self.robber,
            crate::trade::euros(i64::from(self.loot) * 100),
        );
        match self.ending {
            Ending::Escaped(_) => format!("{name} got away with {loot}"),
            Ending::Busted { gave_up: false, .. } => format!("{name} was busted with {loot}"),
            Ending::Busted { gave_up: true, .. } => format!("{name} gave up a heist"),
        }
    }
}

impl Wire for Settings {
    fn put(&self, out: &mut Vec<u8>) {
        self.loot.put(out);
        self.ready.put(out);
    }
    fn get(r: &mut Reader) -> Option<Self> {
        Some(Self {
            loot: r.get()?,
            ready: r.get()?,
        })
    }
}

impl Wire for Outcome {
    fn put(&self, out: &mut Vec<u8>) {
        self.robber.put(out);
        self.loot.put(out);
        match self.ending {
            Ending::Escaped(after) => {
                0u8.put(out);
                after.put(out);
            }
            Ending::Busted { after, gave_up } => {
                1u8.put(out);
                after.put(out);
                gave_up.put(out);
            }
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        let robber = r.get()?;
        let loot = r.get()?;
        let ending = match r.get::<u8>()? {
            0 => Ending::Escaped(r.get()?),
            1 => Ending::Busted {
                after: r.get()?,
                gave_up: r.get()?,
            },
            _ => return None,
        };
        Some(Self {
            robber,
            loot,
            ending,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_loot_is_hotter_and_farther() {
        assert_eq!(heat(2_000), 1);
        assert_eq!(heat(10_000), 1);
        assert_eq!(heat(20_000), 2);
        assert_eq!(heat(70_000), 3);
        assert_eq!(heat(100_000), 4);
        assert_eq!(heat(250_000), HOTTEST);
        let taking = |loot| Settings {
            loot,
            ..Settings::default()
        };
        assert_eq!(taking(61_000).clamped().loot, 70_000);
        assert_eq!(taking(9_999_999).clamped().loot, 250_000);
        let bank = Vec2::ZERO;
        let escapes = [
            Vec2::new(3000.0, 0.0),
            Vec2::new(1000.0, 0.0),
            Vec2::new(0.0, 2000.0),
        ];
        // Heat 1: the nearest two; heat 5: the farthest.
        for roll in 0..4 {
            assert!(matches!(pick_escape(&escapes, bank, 1, roll), Some(1 | 2)));
            assert_eq!(pick_escape(&escapes, bank, 5, roll), Some(0));
        }
        assert_eq!(pick_escape(&escapes[..1], bank, 3, 1), Some(0));
        assert_eq!(pick_escape(&[], bank, 3, 1), None);
    }
}
