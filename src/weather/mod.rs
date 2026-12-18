//! The weather: one per server, decided by the server and the same for everyone (see
//! "Weather" in `src/weather/CLAUDE.md`). A pure function of a seed and the game time
//! (`Timeline::at`), like the game clock (`net::daytime`): nothing stepped or saved, so
//! the server, the game's prediction and a replay agree to the bit. Only `+ - * /`,
//! `floor` and `maths` (libm) here: the physics will read it.
//!
//! One slow "moisture" value (value noise over a few octaves) sets the clouds and the
//! rain: the cover rises through cloudy and overcast before any rain starts, so rain only
//! comes out of overcast and every change is smooth. Fog is a second noise, favoured
//! round dawn, only while it doesn't rain. The air's temperature follows the time of day
//! and the weather.

pub mod forecast;
#[allow(clippy::disallowed_methods)]
pub mod look;

use crate::maths;
use crate::net::daytime::{DAY, GameClock, Reading};

/// What the weather is, as the forecast names it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Clear,
    Cloudy,
    Overcast,
    Fog,
    Drizzle,
    Rain,
    HeavyRain,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Clear,
        Kind::Cloudy,
        Kind::Overcast,
        Kind::Fog,
        Kind::Drizzle,
        Kind::Rain,
        Kind::HeavyRain,
    ];

    /// Its name, as shown and as `parse` takes it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Clear => "Clear",
            Kind::Cloudy => "Cloudy",
            Kind::Overcast => "Overcast",
            Kind::Fog => "Fog",
            Kind::Drizzle => "Drizzle",
            Kind::Rain => "Rain",
            Kind::HeavyRain => "Heavy rain",
        }
    }

    /// A kind by its name (any case, `-`, `_` or a space between words).
    pub fn parse(text: &str) -> Option<Self> {
        let wanted = text.trim().to_lowercase().replace(['-', '_'], " ");
        Self::ALL
            .into_iter()
            .find(|kind| kind.name().to_lowercase() == wanted)
    }

    /// Whether it rains.
    pub fn rains(self) -> bool {
        matches!(self, Kind::Drizzle | Kind::Rain | Kind::HeavyRain)
    }

    /// The cover, rain and fog it stands for when fixed (`Source::Fixed`).
    fn held(self) -> (f32, f32, f32) {
        match self {
            Kind::Clear => (0.08, 0.0, 0.0),
            Kind::Cloudy => (0.5, 0.0, 0.0),
            Kind::Overcast => (0.92, 0.0, 0.0),
            Kind::Fog => (0.7, 0.0, 1.0),
            Kind::Drizzle => (1.0, 0.12, 0.0),
            Kind::Rain => (1.0, 0.45, 0.0),
            Kind::HeavyRain => (1.0, 0.9, 0.0),
        }
    }
}

crate::net::wire::listed!(Kind, Kind::ALL);

/// Where a world's weather comes from: the seed's timeline, or one state held.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Source {
    #[default]
    World,
    Fixed(Kind),
}

crate::net::wire::tagged!(Source {
    0 => World,
    1 => Fixed(kind),
});

impl Source {
    /// `cycle` (the world's timeline) or a kind's name (`Kind::parse`).
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.trim().eq_ignore_ascii_case("cycle") {
            return Ok(Source::World);
        }
        Kind::parse(text).map(Source::Fixed).ok_or_else(|| {
            let names: Vec<_> = Kind::ALL.iter().map(|k| k.name().to_lowercase()).collect();
            format!("cycle or one of {}, not {text}", names.join(", "))
        })
    }
}

/// A moment's weather.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Conditions {
    /// How much of the sky the clouds cover (0..1).
    pub cover: f32,
    /// How hard it rains (0 dry, 1 the heaviest).
    pub rain: f32,
    /// How thick the fog is (0 none, 1 the thickest).
    pub fog: f32,
    /// The air's temperature (°C).
    pub temperature: f32,
}

/// Where the kinds part, by the cover and the rain.
const CLOUDY: f32 = 0.25;
const OVERCAST: f32 = 0.8;
const RAIN: f32 = 0.2;
const HEAVY: f32 = 0.6;
/// How far one sees in clear air, and through the thickest fog and the heaviest rain
/// alone (m).
const CLEAR_SIGHT: f32 = 20_000.0;
const FOG_SIGHT: f32 = 180.0;
const RAIN_SIGHT: f32 = 1_500.0;

impl Conditions {
    /// What it is, as the forecast names it.
    pub fn kind(&self) -> Kind {
        if self.rain > 0.0 {
            if self.rain < RAIN {
                Kind::Drizzle
            } else if self.rain < HEAVY {
                Kind::Rain
            } else {
                Kind::HeavyRain
            }
        } else if self.fog >= 0.5 {
            Kind::Fog
        } else if self.cover < CLOUDY {
            Kind::Clear
        } else if self.cover < OVERCAST {
            Kind::Cloudy
        } else {
            Kind::Overcast
        }
    }

    /// How far one sees (m): the fog's and the rain's thickness add up.
    pub fn visibility(&self) -> f32 {
        1.0 / (1.0 / CLEAR_SIGHT + self.fog / FOG_SIGHT + self.rain / RAIN_SIGHT)
    }
}

/// The moisture's octaves: their knots' spacing (game hours) and weight (adding up to 1).
const MOIST: [(f64, f64); 3] = [(16.0, 0.5), (3.0, 0.3), (1.0, 0.2)];
/// The moisture where the clouds start and where they cover the sky, and where rain
/// starts and is heaviest (`rain_share_is_about_a_tenth` holds the rain's share).
const M_CLEAR: f64 = 0.38;
const M_OVERCAST: f64 = 0.68;
const M_RAIN: f64 = 0.705;
const M_HEAVY: f64 = 0.855;
/// The fog's octaves, as `MOIST`; how much dawn adds; where the fog starts and is
/// thickest.
const FOGGY: [(f64, f64); 2] = [(6.0, 0.6), (2.0, 0.4)];
const FOG_DAWN: f64 = 0.3;
const F_START: f64 = 0.82;
const F_THICK: f64 = 1.02;
/// The temperature (°C): the mean and how far it wanders over days (knots `T_DAYS`
/// apart), the day's swing either side under a clear sky and how much of it full cover
/// takes, what rain and fog take, and the range it's kept in.
const T_MEAN: f64 = 18.0;
const T_WANDER: f64 = 4.0;
const T_DAYS: f64 = 3.0;
const T_SWING: f64 = 6.5;
const T_CLOUDED: f64 = 0.6;
const T_RAIN: (f64, f64) = (1.5, 2.0);
const T_FOG: f64 = 1.5;
const T_RANGE: (f64, f64) = (8.0, 28.0);
/// The coolest and warmest hours of the day.
const COOLEST: f64 = 5.5;
const WARMEST: f64 = 15.0;

/// Salts telling the noises apart.
const SALT_MOIST: u64 = 0x6d6f_6973;
const SALT_FOG: u64 = 0x0066_6f67;
const SALT_TEMP: u64 = 0x7465_6d70;

/// A world's weather through time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Timeline {
    pub seed: u64,
    pub source: Source,
}

impl Timeline {
    /// The world's weather from `seed`.
    pub fn world(seed: u64) -> Self {
        Self {
            seed,
            source: Source::World,
        }
    }

    /// The weather at game time `game` (s, unwrapped: `GameClock::game_seconds`).
    pub fn at(&self, game: f64) -> Conditions {
        match self.source {
            Source::World => self.shaped(game, self.moisture(game), self.fog_level(game)),
            Source::Fixed(kind) => {
                let (cover, rain, fog) = kind.held();
                Conditions {
                    cover,
                    rain,
                    fog,
                    temperature: self.temperature(game, cover, rain, fog),
                }
            }
        }
    }

    /// The moisture at `game` (0..1, about a half on average).
    fn moisture(&self, game: f64) -> f64 {
        octaves(self.seed, SALT_MOIST, &MOIST, game)
    }

    /// The fog's own noise at `game`, raised round dawn.
    fn fog_level(&self, game: f64) -> f64 {
        octaves(self.seed, SALT_FOG, &FOGGY, game) + FOG_DAWN * dawn(game)
    }

    /// The weather at `game` from its moisture and fog level (the forecast's, off by its
    /// error, too).
    fn shaped(&self, game: f64, moisture: f64, fog_level: f64) -> Conditions {
        let cover = smooth(M_CLEAR, M_OVERCAST, moisture);
        let rain = smooth(M_RAIN, M_HEAVY, moisture);
        // No fog while it rains (nor just before).
        let fog =
            smooth(F_START, F_THICK, fog_level) * (1.0 - smooth(M_RAIN - 0.1, M_RAIN, moisture));
        let (cover, rain, fog) = (cover as f32, rain as f32, fog as f32);
        Conditions {
            cover,
            rain,
            fog,
            temperature: self.temperature(game, cover, rain, fog),
        }
    }

    /// The air's temperature at `game` (°C) under that cover, rain and fog.
    fn temperature(&self, game: f64, cover: f32, rain: f32, fog: f32) -> f32 {
        let (cover, rain, fog) = (f64::from(cover), f64::from(rain), f64::from(fog));
        let mean =
            T_MEAN + T_WANDER * (2.0 * noise(self.seed, SALT_TEMP, game / (T_DAYS * DAY)) - 1.0);
        let swing = T_SWING * (1.0 - T_CLOUDED * cover) * (1.0 - 0.5 * fog);
        // Any rain cools, the first of it most (no step as it starts).
        let wet = T_RAIN.0 * (rain / 0.3).min(1.0) + T_RAIN.1 * rain;
        let t = mean + swing * day_swing(hour(game)) - wet - T_FOG * fog;
        t.clamp(T_RANGE.0, T_RANGE.1) as f32
    }
}

/// The hour of the day at `game` (0 up to 24).
pub fn hour(game: f64) -> f64 {
    game.rem_euclid(DAY) / 3600.0
}

/// The day's swing (-1 at `COOLEST`, 1 at `WARMEST`, smooth in between both ways).
fn day_swing(hour: f64) -> f64 {
    let pi = std::f64::consts::PI;
    let rising = WARMEST - COOLEST;
    let since = (hour - COOLEST).rem_euclid(24.0);
    if since < rising {
        -maths::cos(pi * since / rising)
    } else {
        maths::cos(pi * (since - rising) / (24.0 - rising))
    }
}

/// How near dawn it is (1 at half past six, falling off over the hours either side).
fn dawn(game: f64) -> f64 {
    let c = 0.5 + 0.5 * maths::cos(std::f64::consts::TAU * (hour(game) - 6.5) / 24.0);
    c * c * c * c
}

/// Hermite smoothstep from `from` to `to` (0 below, 1 above).
fn smooth(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A weighted sum of value noises, each with its knots `hours` apart.
fn octaves(seed: u64, salt: u64, octaves: &[(f64, f64)], game: f64) -> f64 {
    let mut sum = 0.0;
    for (i, &(hours, weight)) in octaves.iter().enumerate() {
        sum += weight * noise(seed, salt.wrapping_add(i as u64), game / (hours * 3600.0));
    }
    sum
}

/// Value noise (0..1) at `x` (in knots): smoothstep between hashed knots.
fn noise(seed: u64, salt: u64, x: f64) -> f64 {
    let i = x.floor();
    let f = x - i;
    let s = f * f * (3.0 - 2.0 * f);
    let i = i as i64;
    let (a, b) = (knot(seed, salt, i), knot(seed, salt, i.wrapping_add(1)));
    a + (b - a) * s
}

/// The knot `i`'s value (0..1).
fn knot(seed: u64, salt: u64, i: i64) -> f64 {
    let h = mix(seed ^ mix(salt.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ i as u64));
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// SplitMix64's finaliser.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The weather as the server tells it (`ToClient::Weather`): the timeline, and the game
/// time (unwrapped) `at` the server's time `time`, running `rate` game seconds a second.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Told {
    pub seed: u64,
    pub source: Source,
    pub at: f64,
    pub rate: f64,
    pub time: f64,
}

crate::net::wire::fields!(Told { seed, source, at, rate, time } check |t| {
    t.at.is_finite() && t.at >= 0.0 && t.time.is_finite() && t.rate > 0.0 && t.rate <= DAY / 60.0
});

impl Told {
    /// What the server tells at its time `time`, its clock `clock`.
    pub fn of(timeline: Timeline, clock: &GameClock, time: f64) -> Self {
        Self {
            seed: timeline.seed,
            source: timeline.source,
            at: clock.game_seconds(time),
            rate: clock.rate,
            time,
        }
    }

    fn reading(&self) -> Reading {
        Reading {
            seconds: self.at,
            rate: self.rate,
            time: self.time,
        }
    }
}

/// The weather a game was told (`Connection::weather`): its timeline, and the game time
/// on our `Time<Real>` and on the server's timeline (`GameClock::game_seconds`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Known {
    pub timeline: Timeline,
    pub clock: GameClock,
    pub server_clock: GameClock,
}

impl Known {
    /// Told at `now` on our `Time<Real>`.
    pub fn told(told: Told, now: f64) -> Self {
        Self {
            timeline: Timeline {
                seed: told.seed,
                source: told.source,
            },
            clock: GameClock::showing(told.reading(), now),
            server_clock: GameClock::read_off(told.reading()),
        }
    }

    /// The game time at `now` on our `Time<Real>`.
    pub fn game_seconds(&self, now: f64) -> f64 {
        self.clock.game_seconds(now)
    }

    /// The weather at `now` on our `Time<Real>`.
    pub fn now(&self, now: f64) -> Conditions {
        self.timeline.at(self.game_seconds(now))
    }
}

#[cfg(test)]
mod tests;
