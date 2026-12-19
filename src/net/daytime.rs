//! The server's game clock: one time of day for everyone on a server, running faster than
//! real time (a game day takes the server's `--day-minutes`), from its `--day-start` on
//! as the server starts. It's the start and the server's elapsed time alone, so it's
//! predictable: the server keeps it as `Daytime` (for what goes by the time of day) and
//! tells each player its reading (`ToClient::Clock`) on joining and every `TELL_EVERY`
//! after; the game runs it on by its own clock in between (`Connection::daytime`).

use bevy::prelude::*;

/// Seconds in a day.
pub const DAY: f64 = 86_400.0;
/// How long a game day takes unless the server says otherwise (real minutes), and the
/// lengths a server may set.
pub const DAY_MINUTES: f64 = 120.0;
pub const DAY_MINUTES_RANGE: std::ops::RangeInclusive<f64> = 1.0..=1440.0;
/// The time of day a server starts at unless told otherwise (h).
pub const START_HOUR: f64 = 9.0;
/// How often the server tells a player its clock again (s), to keep the game's in step.
pub const TELL_EVERY: f64 = 60.0;

/// A clock showing the time of day, faster than real time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameClock {
    /// The time of day (s after midnight) at time 0 of the timeline it's read on.
    start: f64,
    /// Game seconds per real second.
    pub rate: f64,
}

impl Default for GameClock {
    fn default() -> Self {
        Self::new(DAY_MINUTES, START_HOUR)
    }
}

impl GameClock {
    /// A day in `day_minutes` real minutes, at `start_hour` at time 0.
    pub fn new(day_minutes: f64, start_hour: f64) -> Self {
        Self {
            start: start_hour * 3600.0,
            rate: DAY / (day_minutes * 60.0),
        }
    }

    /// The clock that shows what `reading` says at `time`.
    pub fn showing(reading: Reading, time: f64) -> Self {
        Self {
            start: reading.seconds - time * reading.rate,
            rate: reading.rate,
        }
    }

    /// The time of day at `time` (s after midnight, 0 up to `DAY`).
    pub fn at(&self, time: f64) -> f64 {
        (self.start + time * self.rate).rem_euclid(DAY)
    }

    /// The game time at `time` (s), not wrapped at midnight: days on from the day the
    /// clock started (the weather's time, `crate::weather`).
    pub fn game_seconds(&self, time: f64) -> f64 {
        self.start + time * self.rate
    }

    /// What the clock reads at `time`.
    pub fn reading(&self, time: f64) -> Reading {
        Reading {
            seconds: self.at(time),
            rate: self.rate,
            time,
        }
    }

    /// The clock `reading` was read off, on the timeline it was read on (the server's: what
    /// goes by its clock at a time of its own, the train, see `crate::rail`).
    pub fn read_off(reading: Reading) -> Self {
        Self::showing(reading, reading.time)
    }

    /// How far through the day the sky's cycle is at `time` (`grade::Clock`'s: 0 at
    /// sunrise, six o'clock; 0.25 noon, 0.5 sunset, 0.75 midnight).
    pub fn phase(&self, time: f64) -> f32 {
        ((self.at(time) / DAY - 0.25).rem_euclid(1.0)) as f32
    }
}

/// A clock's reading: the time of day (s after midnight), how fast it runs (game
/// seconds per real second) and when it was read (s, on the reader's timeline).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub seconds: f64,
    pub rate: f64,
    pub time: f64,
}

super::wire::fields!(Reading { seconds, rate, time } check |r| {
    (0.0..DAY).contains(&r.seconds) && r.rate > 0.0 && r.rate <= DAY / 60.0
});

/// The server's clock (a resource on the server): its setting, and the time of day now
/// (s after midnight).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Daytime {
    pub clock: GameClock,
    pub seconds: f64,
    /// The world's weather (`--weather`).
    pub weather: crate::weather::Timeline,
}

impl Daytime {
    /// The hour now, with its fraction (0 up to 24).
    pub fn hour(&self) -> f64 {
        self.seconds / 3600.0
    }
}

/// A time of day as `H` or `H:MM` (hours, from 0 up to 24).
pub fn parse_hour(text: &str) -> Result<f64, String> {
    let (hours, minutes) = text.trim().split_once(':').unwrap_or((text.trim(), "0"));
    let hours: f64 = hours.parse().map_err(|_| format!("not a time: {text}"))?;
    let minutes: u32 = minutes.parse().map_err(|_| format!("not a time: {text}"))?;
    let hour = hours + f64::from(minutes) / 60.0;
    if !(0.0..24.0).contains(&hour) || minutes >= 60 {
        return Err(format!("not a time of day: {text}"));
    }
    Ok(hour)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_runs_a_day_in_its_minutes_from_its_start() {
        let clock = GameClock::new(120.0, 9.0);
        assert_eq!(clock.at(0.0), 9.0 * 3600.0);
        // A game day in two real hours: twelve times real time.
        assert!((clock.rate - 12.0).abs() < 1e-12);
        assert!(
            (clock.at(300.0) - 10.0 * 3600.0).abs() < 1e-6,
            "an hour in 5 min"
        );
        // Round midnight and on to the next day.
        assert!(clock.at(75.0 * 60.0).abs() < 1e-6);
        assert!((clock.at(120.0 * 60.0) - 9.0 * 3600.0).abs() < 1e-6);
        assert!((0.0..DAY).contains(&clock.at(1e7)));
        // The sky's phase: sunrise at six, noon a quarter on, midnight three quarters.
        let real_time = GameClock::new(1440.0, 6.0);
        assert!(real_time.phase(0.0).abs() < 1e-6);
        assert!((real_time.phase(6.0 * 3600.0) - 0.25).abs() < 1e-6);
        assert!((real_time.phase(18.0 * 3600.0) - 0.75).abs() < 1e-6);
        assert!((GameClock::new(120.0, 0.0).phase(0.0) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn a_reading_carries_the_clock_to_another_timeline() {
        let server = GameClock::new(90.0, 17.5);
        // Read at 1000 s on the server's timeline, taken up at 3 s on ours: the same time
        // of day from then on.
        let ours = GameClock::showing(server.reading(1000.0), 3.0);
        // Read off on the server's own timeline: the server's clock.
        let theirs = GameClock::read_off(server.reading(1000.0));
        for later in [0.0, 1.0, 600.0, 10_000.0] {
            let (a, b) = (server.at(1000.0 + later), ours.at(3.0 + later));
            let apart = (a - b).abs().min(DAY - (a - b).abs());
            assert!(apart < 1e-6, "{later}: {a} {b}");
            let c = theirs.at(1000.0 + later);
            assert!(
                (a - c).abs().min(DAY - (a - c).abs()) < 1e-6,
                "{later}: {a} {c}"
            );
        }
    }

    #[test]
    fn times_of_day_parse() {
        assert_eq!(parse_hour("9"), Ok(9.0));
        assert_eq!(parse_hour("17:30"), Ok(17.5));
        assert_eq!(parse_hour("0:00"), Ok(0.0));
        for wrong in ["24", "-1", "9:60", "noon", "9:5x", ""] {
            assert!(parse_hour(wrong).is_err(), "{wrong}");
        }
    }
}
