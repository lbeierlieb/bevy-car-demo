//! What a cluster's pieces are told while driving (`Readings`, `Reads::tag`): the number in
//! their mesh's tag, from which the shader (`shaders/cluster.wesl`) picks what's lit, so no
//! mesh or material changes.

use super::Cluster;
use super::glyphs;
use super::layout::Reads;
use super::look::{Side, Signal};

/// A tag's bits: the night's colours; a reading's share of its scale in sixteen; or the
/// digits, four each from the right, then how many show in three.
pub const NIGHT: u32 = 1 << 31;
const SHARE: f32 = 65535.0;
const DIGIT: u32 = 4;
const COUNT: u32 = 16;
/// What a place shows that shows nothing.
const BLANK: u32 = 13;

/// How far past the half-way to the next number a reading goes before the digits change (as
/// a share of a step), so they don't flicker between two.
const CALM: f32 = 0.25;

/// A car's signals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readings {
    /// The engine's speed (rpm) and the road speed (km/h).
    pub revs: f32,
    pub speed: f32,
    /// The gear engaged: a number, N, R or P.
    pub gear: char,
    /// The tank's share, the coolant (°C), the intake's pressure over the air's (bar).
    pub fuel: f32,
    pub coolant: f32,
    pub boost: f32,
    /// The left and right indicator are lit just now.
    pub lit: [bool; 2],
}

impl Signal {
    /// The scale it's shown on unless a look says another.
    pub fn range(self, cluster: &Cluster) -> [f32; 2] {
        match self {
            Signal::Revs => [0.0, f32::from(cluster.revs)],
            Signal::Speed => [0.0, f32::from(cluster.speedo)],
            Signal::Gear => [0.0, 8.0],
            Signal::Fuel => [0.0, 1.0],
            Signal::Coolant => [50.0, 130.0],
            Signal::Boost => [-1.0, 2.0],
        }
    }

    fn of(self, readings: &Readings) -> f32 {
        match self {
            Signal::Revs => readings.revs,
            Signal::Speed => readings.speed,
            Signal::Gear => readings.gear.to_digit(10).unwrap_or(0) as f32,
            Signal::Fuel => readings.fuel,
            Signal::Coolant => readings.coolant,
            Signal::Boost => readings.boost,
        }
    }
}

/// How far along a scale `value` is, 0 to 1: a needle stops at the scale's ends.
pub fn share(value: f32, [from, to]: [f32; 2]) -> f32 {
    let share = (value - from) / (to - from);
    if share.is_finite() {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `value` as the digits show it, `shown` before: another number only once it's clearly
/// past it.
fn calm(value: f32, shown: Option<i32>) -> i32 {
    match shown {
        Some(shown) if (value - shown as f32).abs() < 0.5 + CALM => shown,
        _ => value.round() as i32,
    }
}

impl Reads {
    /// How far along its scale (0 to 1).
    pub fn share(&self, readings: &Readings) -> f32 {
        match *self {
            Reads::Share(signal, range) => share(signal.of(readings), range),
            Reads::Number(..) => 0.0,
            Reads::Blink(side) => {
                let side = usize::from(side == Side::Right);
                f32::from(u8::from(readings.lit[side]))
            }
        }
    }

    /// The tag for `readings` by day, the number `shown` last kept in it.
    pub fn tag(&self, readings: &Readings, shown: &mut Option<i32>) -> u32 {
        let Reads::Number(signal, places) = *self else {
            return (self.share(readings) * SHARE).round() as u32;
        };
        if signal == Signal::Gear {
            let gear = (glyphs::SHOWN.chars().position(|c| c == readings.gear)).unwrap_or(14);
            return digits(places, [gear as u32].into_iter());
        }
        // The revs in tens, the fuel in per cent.
        let (value, tens) = match signal {
            Signal::Revs => (readings.revs / 10.0, true),
            Signal::Fuel => (100.0 * readings.fuel, false),
            _ => (signal.of(readings), false),
        };
        let number = calm(if value.is_finite() { value } else { 0.0 }, *shown);
        *shown = Some(number);
        let mut left = number.unsigned_abs() * if tens { 10 } else { 1 };
        left = left.min(10u32.pow(u32::from(places)) - 1);
        let figures = std::iter::successors(Some(left), |&left| (left >= 10).then_some(left / 10));
        digits(places, figures.map(|left| left % 10))
    }
}

/// A tag for what the places show from the right, those left of it blank.
fn digits(places: u8, shown: impl Iterator<Item = u32>) -> u32 {
    let (mut tag, mut count) = (0, 0);
    let all = shown.chain(std::iter::repeat(BLANK));
    for (place, shows) in all.take(usize::from(places)).enumerate() {
        tag |= shows << (DIGIT * place as u32);
        count += u32::from(shows != BLANK);
    }
    tag | count << COUNT
}

#[cfg(test)]
mod tests {
    use super::super::look::Side;
    use super::*;

    const RANGE: [f32; 2] = [0.0, 7000.0];

    fn readings() -> Readings {
        Readings {
            revs: 3500.0,
            speed: 98.0,
            gear: '3',
            fuel: 0.5,
            coolant: 90.0,
            boost: 0.0,
            lit: [false; 2],
        }
    }

    /// What the digits of a tag show, as text.
    fn shown(tag: u32, places: u32) -> String {
        (0..places)
            .rev()
            .map(|place| {
                let k = tag >> (DIGIT * place) & 15;
                glyphs::SHOWN.chars().nth(k as usize).unwrap()
            })
            .collect()
    }

    /// A needle or a bar stops at its scale's ends: an engine revving past the top, a car
    /// rolling backwards, an empty tank, a figure that is none.
    #[test]
    fn scales_stop_at_their_ends() {
        let revs = Reads::Share(Signal::Revs, RANGE);
        let at = |revs_now: f32| {
            let mut now = readings();
            now.revs = revs_now;
            revs.tag(&now, &mut None)
        };
        assert_eq!(at(9000.0), 65535);
        assert_eq!(at(3500.0), 32768);
        assert_eq!(at(-100.0), 0);
        assert_eq!(at(f32::NAN), 0);
        let mut now = readings();
        now.fuel = 0.0;
        assert_eq!(
            Reads::Share(Signal::Fuel, [0.0, 1.0]).tag(&now, &mut None),
            0
        );
        assert_eq!(
            shown(Reads::Number(Signal::Fuel, 3).tag(&now, &mut None), 3),
            "  0"
        );
    }

    #[test]
    fn digits_show_numbers_and_gears() {
        let mut now = readings();
        let speed = |now: &Readings| shown(Reads::Number(Signal::Speed, 3).tag(now, &mut None), 3);
        assert_eq!(speed(&now), " 98");
        now.speed = 1234.0;
        assert_eq!(speed(&now), "999");
        now.speed = -7.0;
        assert_eq!(speed(&now), "  7");
        now.speed = f32::INFINITY;
        assert_eq!(speed(&now), "  0");
        let gear = |gear: char| {
            let mut now = readings();
            now.gear = gear;
            let tag = Reads::Number(Signal::Gear, 1).tag(&now, &mut None);
            (shown(tag, 1), tag >> COUNT)
        };
        for c in ['1', '6', 'N', 'R', 'P'] {
            assert_eq!(gear(c), (c.to_string(), 1));
        }
        assert_eq!(gear('?'), ("-".to_string(), 1));
        let mut now = readings();
        now.revs = 6543.0;
        assert_eq!(
            shown(Reads::Number(Signal::Revs, 4).tag(&now, &mut None), 4),
            "6540"
        );
    }

    /// A speed wavering about a half shows one number, and one that goes on another.
    #[test]
    fn digits_stay_calm() {
        let speed = Reads::Number(Signal::Speed, 3);
        let mut last = None;
        let mut now = readings();
        let mut seen = Vec::new();
        for k in 0..100 {
            now.speed = 98.5 + 0.2 * crate::maths::sin(k as f32 * 0.7);
            seen.push(speed.tag(&now, &mut last));
        }
        seen.dedup();
        assert_eq!(seen.len(), 1);
        now.speed = 99.8;
        assert_eq!(shown(speed.tag(&now, &mut last), 3), "100");
    }

    #[test]
    fn arrows_light_on_their_own_side() {
        let mut now = readings();
        now.lit = [true, false];
        assert_eq!(Reads::Blink(Side::Left).tag(&now, &mut None), 65535);
        assert_eq!(Reads::Blink(Side::Right).tag(&now, &mut None), 0);
    }
}
