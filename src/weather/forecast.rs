//! The forecast: hour by hour ahead, from the timeline with an error that grows with how
//! far ahead the hour is. The error is a fixed noise of the seed (by the hour's time)
//! scaled by the lead, so the same for everyone, and an hour's forecast sharpens
//! smoothly as it nears. A fixed source forecasts itself.

use super::{Conditions, Kind, M_RAIN, SALT_FOG, SALT_MOIST, Source, Timeline, noise};

/// How many hours the forecast covers.
pub const HOURS: usize = 6;
/// The moisture's error a game hour ahead (it grows in step with the lead), the fog's,
/// and the temperature's (°C).
const MOIST_ERROR: f64 = 0.012;
const FOG_ERROR: f64 = 0.02;
const TEMP_ERROR: f64 = 0.35;
/// How far apart the error's knots are (game hours).
const ERROR_HOURS: f64 = 2.0;
/// Salts of the errors' noises (apart from the timeline's own).
const SALT_ERROR: u64 = 0x0065_7272;
/// Samples taken over an hour.
const SAMPLES: usize = 4;

/// An hour of the forecast.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hour {
    /// Its start (game s, unwrapped).
    pub start: f64,
    pub kind: Kind,
    /// The air's temperature in its middle (°C).
    pub temperature: f32,
    /// The chance of rain in it (0..1, in tenths).
    pub rain_chance: f32,
}

impl Timeline {
    /// The forecast made at `now` (game s) for the next `HOURS` whole hours.
    pub fn forecast(&self, now: f64) -> [Hour; HOURS] {
        let first = (now / 3600.0).floor() + 1.0;
        std::array::from_fn(|i| self.hour_ahead(now, (first + i as f64) * 3600.0))
    }

    /// The forecast made at `now` for the hour starting at `start`.
    fn hour_ahead(&self, now: f64, start: f64) -> Hour {
        let samples: [(f64, Conditions); SAMPLES] = std::array::from_fn(|i| {
            let at = start + 3600.0 * (i as f64 + 0.5) / SAMPLES as f64;
            (at, self.forecast_at(now, at))
        });
        let middle = start + 1800.0;
        let lead = ((middle - now) / 3600.0).max(0.0);
        let (kind, rain_chance) = match self.source {
            Source::Fixed(kind) => (kind, if kind.rains() { 1.0 } else { 0.0 }),
            Source::World => {
                // The wettest sample names a rainy hour, else its middle does.
                let wettest = samples
                    .iter()
                    .max_by(|a, b| a.1.rain.total_cmp(&b.1.rain))
                    .map_or(Conditions::default(), |s| s.1);
                let kind = if wettest.rain > 0.0 {
                    wettest.kind()
                } else {
                    samples[SAMPLES / 2].1.kind()
                };
                // How sure the forecast is of rain: how far over (or under) the rain's
                // start its wettest moisture comes, against its error then.
                let most = samples
                    .iter()
                    .map(|&(at, _)| self.moisture(at) + self.moist_error(at, lead))
                    .fold(f64::MIN, f64::max);
                let spread = MOIST_ERROR * lead + 0.01;
                let chance = (0.4 + 0.5 * (most - M_RAIN) / spread).clamp(0.0, 1.0);
                (kind, ((chance * 10.0).round() / 10.0) as f32)
            }
        };
        let temperature = self.forecast_at(now, middle).temperature
            + (TEMP_ERROR * lead * self.error(SALT_ERROR + 2, middle)) as f32;
        Hour {
            start,
            kind,
            temperature,
            rain_chance,
        }
    }

    /// The weather the forecast made at `now` expects at `at`.
    fn forecast_at(&self, now: f64, at: f64) -> Conditions {
        match self.source {
            Source::Fixed(_) => self.at(at),
            Source::World => {
                let lead = ((at - now) / 3600.0).max(0.0);
                let moisture = self.moisture(at) + self.moist_error(at, lead);
                let fog = self.fog_level(at) + FOG_ERROR * lead * self.error(SALT_ERROR + 1, at);
                self.shaped(at, moisture, fog)
            }
        }
    }

    fn moist_error(&self, at: f64, lead: f64) -> f64 {
        MOIST_ERROR * lead * self.error(SALT_ERROR, at)
    }

    /// An error's noise at `at` (-1.5..1.5, about ±1 on average).
    fn error(&self, salt: u64, at: f64) -> f64 {
        let salt = salt ^ SALT_MOIST ^ SALT_FOG;
        3.0 * (noise(self.seed, salt, at / (ERROR_HOURS * 3600.0)) - 0.5)
    }
}
