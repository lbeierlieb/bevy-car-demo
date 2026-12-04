//! Church bells striking the time by the local wall clock: the quarters on a higher bell
//! (one at a quarter past, two at half past, three at a quarter to, four at the full hour),
//! and at the full hour the hours on the low bell after them, as many Franconian churches
//! do. Silent at night. Heard from the nearest church (placed, dulled and quieter with the
//! distance, and late by the sound's travel).
//!
//! A bell's sound is its partials, each a sine dying away on its own: the hum an octave
//! under the strike note, the prime, a minor third, a fifth, the nominal an octave up and a
//! few higher ones, the hum ringing longest. Strikes ring on over each other.

use super::Rng;

/// A bell: the hours' (low) or the quarters' (high).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bell {
    Hour,
    Quarter,
}

/// Each bell's strike note (its prime, Hz).
const HOUR_BELL: f32 = 262.0;
const QUARTER_BELL: f32 = 392.0;
/// The partials: times the prime, level, how long it takes to die to a third (s). Two
/// hums a little apart beat slowly (the bell's warble).
const PARTIALS: [(f32, f32, f32); 10] = [
    (0.5, 0.35, 4.0),
    (0.5016, 0.25, 3.6),
    (1.0, 0.55, 2.5),
    (1.2, 0.45, 2.0),
    (1.5, 0.25, 1.4),
    (2.0, 0.7, 1.6),
    (2.52, 0.25, 0.9),
    (2.67, 0.3, 0.8),
    (3.01, 0.2, 0.6),
    (4.18, 0.25, 0.12),
];
/// The higher bell is quieter and dies sooner (times the decays).
const QUARTER_LEVEL: f32 = 0.8;
const QUARTER_DECAY: f32 = 0.75;
/// A strike's level at its loudest, from `NEAR` (m); heard up to `RANGE` (m), fading over
/// its last fifth.
const BELL: f32 = 0.06;
const NEAR: f32 = 60.0;
pub(super) const RANGE: f32 = 1200.0;
/// The low-pass's cutoff (Hz) at `NEAR`, falling with the distance's square root.
const NEAR_CUTOFF: f32 = 9000.0;
/// Seconds from one strike to the next, and from the last quarter to the first hour.
const STRIKE_GAP: f32 = 2.5;
const HOUR_GAP: f32 = 4.0;
/// The bells are silent from the first hour to the second.
const NIGHT: (u32, u32) = (22, 7);
/// At most this many strikes ring at once (the oldest gives way).
const RINGING: usize = 12;
/// A strike is over once its loudest partial is under this.
const DONE: f32 = 1e-4;
const SOUND_SPEED: f32 = 343.0;

/// The strikes of the peal at `hour`:`minute` (local time), each with its time after the
/// peal starts (s).
pub(super) fn peal(hour: u32, minute: u32) -> Vec<(f32, Bell)> {
    if hour >= NIGHT.0 || hour < NIGHT.1 || !minute.is_multiple_of(15) {
        return Vec::new();
    }
    let quarters = if minute == 0 { 4 } else { minute / 15 };
    let mut strikes: Vec<(f32, Bell)> = (0..quarters)
        .map(|i| (i as f32 * STRIKE_GAP, Bell::Quarter))
        .collect();
    if minute == 0 {
        let hours = match hour % 12 {
            0 => 12,
            h => h,
        };
        let start = (quarters - 1) as f32 * STRIKE_GAP + HOUR_GAP;
        strikes.extend((0..hours).map(|i| (start + i as f32 * STRIKE_GAP, Bell::Hour)));
    }
    strikes
}

/// The strikes due after `from` up to `to` (seconds into the local day): none if time went
/// back or jumped on (a clock set, a long pause).
pub(super) fn due(from: f64, to: f64) -> Vec<Bell> {
    if to <= from || to - from > 10.0 {
        return Vec::new();
    }
    // A peal lasts under a minute.
    let first = ((from - 60.0) / 900.0).floor().max(0.0) as u32;
    let last = (to / 900.0).floor() as u32;
    let mut strikes = Vec::new();
    for quarter in first..=last {
        let start = f64::from(quarter) * 900.0;
        let (hour, minute) = (quarter / 4 % 24, quarter % 4 * 15);
        for (time, bell) in peal(hour, minute) {
            let at = start + f64::from(time);
            if at > from && at <= to {
                strikes.push(bell);
            }
        }
    }
    strikes
}

/// Seconds into the local day by the wall clock (natively the system's time zone, on the
/// web the browser's), if it can be told.
pub(super) fn local_time() -> Option<f64> {
    #[cfg(target_arch = "wasm32")]
    {
        let now = js_sys::Date::new_0();
        Some(
            f64::from(now.get_hours()) * 3600.0
                + f64::from(now.get_minutes()) * 60.0
                + f64::from(now.get_seconds())
                + f64::from(now.get_milliseconds()) / 1000.0,
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        let seconds = since.as_secs() as i64;
        let day = match local_clock(seconds) {
            Some((hour, minute, second)) => hour * 3600 + minute * 60 + second,
            // No time zone to be had: UTC.
            None => seconds.rem_euclid(86_400),
        };
        Some(day as f64 + f64::from(since.subsec_nanos()) * 1e-9)
    }
}

/// Room for a C library's `struct tm` (under 64 bytes everywhere), of which only the first
/// three fields are read: the second, minute and hour (the same everywhere).
#[cfg(any(unix, windows))]
#[repr(C, align(8))]
struct Tm([i32; 32]);

/// The local hour, minute and second at `time` (seconds since 1970) from the C library.
#[cfg(all(unix, not(target_arch = "wasm32")))]
fn local_clock(time: i64) -> Option<(i64, i64, i64)> {
    unsafe extern "C" {
        fn localtime_r(time: *const i64, tm: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm([0; 32]);
    // SAFETY: localtime_r reads the time and writes a `struct tm` into `tm`, which has
    // room and alignment for it, nothing else.
    let done = unsafe { localtime_r(&time, &mut tm) };
    (!done.is_null()).then(|| tm.clock())
}

#[cfg(windows)]
fn local_clock(time: i64) -> Option<(i64, i64, i64)> {
    unsafe extern "C" {
        fn _localtime64_s(tm: *mut Tm, time: *const i64) -> i32;
    }
    let mut tm = Tm([0; 32]);
    // SAFETY: as localtime_r: it writes a `struct tm` (36 bytes) into `tm`.
    let failed = unsafe { _localtime64_s(&mut tm, &time) };
    (failed == 0).then(|| tm.clock())
}

#[cfg(not(any(unix, windows, target_arch = "wasm32")))]
fn local_clock(_time: i64) -> Option<(i64, i64, i64)> {
    None
}

#[cfg(any(unix, windows))]
impl Tm {
    fn clock(&self) -> (i64, i64, i64) {
        let [second, minute, hour] = [0, 1, 2].map(|i| i64::from(self.0[i]));
        (hour, minute, second)
    }
}

/// How a church at `distance` (m) is heard: its level and its low-pass's cutoff (Hz), and
/// how late (s).
pub(super) fn heard(distance: f32) -> (f32, f32, f32) {
    let near = distance.max(NEAR);
    let fade = ((RANGE - distance) / (0.2 * RANGE)).clamp(0.0, 1.0);
    let cutoff = NEAR_CUTOFF * (NEAR / near).sqrt();
    (NEAR / near * fade, cutoff, distance / SOUND_SPEED)
}

/// A partial ringing: its state and its step each sample, as complex numbers (the step
/// turns it and lets it die).
#[derive(Clone, Copy, Default)]
struct Partial {
    state: (f32, f32),
    step: (f32, f32),
    /// Still heard (checked now and then; the high partials die soon).
    on: bool,
}

/// One strike ringing.
#[derive(Clone, Copy, Default)]
struct Strike {
    partials: [Partial; PARTIALS.len()],
    /// The loudest partial's level, roughly (checked now and then to retire it).
    level: f32,
    age: f32,
    playing: bool,
}

/// The bells' synth: the strikes ringing, mono (the church is placed by the caller).
pub(super) struct Bells {
    strikes: [Strike; RINGING],
    tick: u32,
}

impl Bells {
    pub(super) fn new() -> Self {
        Bells {
            strikes: [Strike::default(); RINGING],
            tick: 0,
        }
    }

    /// Strikes `bell`.
    pub(super) fn strike(&mut self, bell: Bell, rng: &mut Rng) {
        let slot = (0..RINGING)
            .find(|&i| !self.strikes[i].playing)
            .or_else(|| {
                (0..RINGING).max_by(|&a, &b| self.strikes[a].age.total_cmp(&self.strikes[b].age))
            })
            .unwrap_or(0);
        let (prime, level, decay) = match bell {
            Bell::Hour => (HOUR_BELL, 1.0, 1.0),
            Bell::Quarter => (QUARTER_BELL, QUARTER_LEVEL, QUARTER_DECAY),
        };
        let rate = crate::audio::SAMPLE_RATE as f32;
        let mut strike = Strike {
            level: 1.0,
            playing: true,
            ..Strike::default()
        };
        for (partial, &(times, gain, dies)) in strike.partials.iter_mut().zip(&PARTIALS) {
            // Each strike a little different.
            let gain = gain * level * (1.0 + 0.1 * rng.noise());
            let w = std::f32::consts::TAU * prime * times / rate;
            let r = (-1.0 / (dies * decay * rate)).exp();
            *partial = Partial {
                state: (gain, 0.0),
                step: (r * w.cos(), r * w.sin()),
                on: true,
            };
        }
        self.strikes[slot] = strike;
    }

    /// Advances by one sample: the mono sound at a level of 1 (a strike's peak is about
    /// `BELL`).
    pub(super) fn next(&mut self, dt: f32) -> f32 {
        self.tick = (self.tick + 1) % 256;
        let check = self.tick == 0;
        let mut out = 0.0;
        for strike in &mut self.strikes {
            if !strike.playing {
                continue;
            }
            strike.age += dt;
            let mut loudest = 0.0f32;
            for partial in &mut strike.partials {
                if !partial.on {
                    continue;
                }
                let (re, im) = partial.state;
                let (c, s) = partial.step;
                partial.state = (re * c - im * s, re * s + im * c);
                out += partial.state.1;
                if check {
                    let level = re.abs().max(im.abs());
                    partial.on = level > DONE;
                    loudest = loudest.max(level);
                }
            }
            if check {
                strike.level = loudest;
                strike.playing = loudest > DONE;
            }
        }
        BELL * out
    }

    /// Whether anything is ringing.
    pub(super) fn ringing(&self) -> bool {
        self.strikes.iter().any(|s| s.playing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bells_strike_the_hours_and_quarters_by_day() {
        let count = |hour, minute, bell| {
            peal(hour, minute)
                .iter()
                .filter(|&&(_, b)| b == bell)
                .count()
        };
        assert_eq!(count(15, 0, Bell::Hour), 3);
        assert_eq!(count(15, 0, Bell::Quarter), 4);
        assert_eq!(count(12, 0, Bell::Hour), 12);
        assert_eq!(count(14, 30, Bell::Quarter), 2);
        assert_eq!(count(14, 30, Bell::Hour), 0);
        assert_eq!(count(14, 45, Bell::Quarter), 3);
        assert!(peal(14, 20).is_empty());
        assert!(peal(23, 0).is_empty() && peal(22, 0).is_empty() && peal(6, 45).is_empty());
        assert_eq!(count(7, 0, Bell::Hour), 7);
        // The hours come after the quarters.
        let strikes = peal(15, 0);
        assert!(strikes.windows(2).all(|w| w[1].0 > w[0].0 + 2.0));
        assert_eq!(strikes.last().map(|s| s.1), Some(Bell::Hour));
    }

    #[test]
    fn strikes_come_due_once_as_time_goes_by() {
        // Frame by frame over 15:00's peal: every strike once.
        let start = 15.0 * 3600.0 - 1.0;
        let mut strikes = Vec::new();
        let mut t = start;
        while t < start + 60.0 {
            strikes.extend(due(t, t + 1.0 / 60.0));
            t += 1.0 / 60.0;
        }
        assert_eq!(strikes.len(), 7);
        assert_eq!(strikes.iter().filter(|&&b| b == Bell::Hour).count(), 3);
        assert!(due(23.0 * 3600.0 - 1.0, 23.0 * 3600.0 + 5.0).is_empty());
        // A jump strikes nothing.
        assert!(due(15.0 * 3600.0 - 100.0, 15.0 * 3600.0 + 5.0).is_empty());
    }

    #[test]
    fn the_local_time_is_a_time_of_day() {
        let time = local_time().unwrap();
        assert!((0.0..86_400.0).contains(&time), "{time}");
    }

    #[test]
    fn a_strike_rings_and_dies_away() {
        let mut bells = Bells::new();
        let mut rng = Rng(7);
        let dt = 1.0 / crate::audio::SAMPLE_RATE as f32;
        assert_eq!(bells.next(dt), 0.0);
        bells.strike(Bell::Hour, &mut rng);
        let mut peak = 0.0f32;
        for _ in 0..crate::audio::SAMPLE_RATE {
            peak = peak.max(bells.next(dt).abs());
        }
        assert!(peak > 0.5 * BELL && peak < 3.0 * BELL, "{peak}");
        for _ in 0..60 * crate::audio::SAMPLE_RATE {
            bells.next(dt);
        }
        assert!(!bells.ringing());
        // Many at once is fine.
        for i in 0..30 {
            bells.strike(
                if i % 2 == 0 {
                    Bell::Hour
                } else {
                    Bell::Quarter
                },
                &mut rng,
            );
            bells.next(dt);
        }
        assert!(bells.next(dt).is_finite());
    }
}
