//! How a driver drives: its temperament, from calm to keen and some aggressive ones, and
//! how it drives for the road's conditions (`Road`: wet roads, fog).

use super::*;
use crate::physics::surface::Surface;
use crate::weather::Timeline;

/// The conditions drivers drive for (their realm's weather, `Road::of`): the share of its
/// dry grip a street tire keeps on the road's asphalt (the physics' wet grip,
/// `Surface::grip_in`), and how far they see (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Road {
    pub(super) grip: f32,
    pub(super) sight: f32,
}

impl Road {
    pub(super) const DRY: Self = Self {
        grip: 1.0,
        sight: f32::INFINITY,
    };

    /// `timeline`'s at game time `game`: the roads' wetness (the physics' closed form) and
    /// the visibility.
    pub(super) fn of(timeline: &Timeline, game: f64) -> Self {
        let wet = timeline.wetness(game);
        Self {
            grip: Surface::Asphalt.grip_in(wet, 1.0),
            sight: timeline.at(game).visibility(),
        }
    }
}

/// How a driver drives (user's decision: from calm to keen, and some aggressive ones,
/// `AGGRESSIVE`): rolled when it appears (`Temperament::roll`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Temperament {
    /// The share of the limit it likes to go, and the most it goes whatever the limit
    /// (m/s; a lorry's).
    pub(super) speed: f32,
    pub(super) top: f32,
    /// The intelligent driver model's time gap (s), acceleration and comfortable braking
    /// (m/s²), and how hard it takes bends (sideways, m/s²).
    pub(super) time_gap: f32,
    pub(super) acceleration: f32,
    pub(super) braking: f32,
    pub(super) cornering: f32,
    /// How eagerly it shifts (`Shifter`: 0 the calmest, 1 the keenest, more aggressive).
    pub(super) eager: f32,
    /// Giving way at a junction: how long before someone with priority reaches where
    /// their ways meet it must be through there (s), and the chance it goes without
    /// looking.
    pub(super) gap: f32,
    pub(super) blind: f32,
    /// Overtaking: a leader slower than it would go by this share (one standing or
    /// crawling: any), followed this long (s); how much time it wants to spare before
    /// anyone coming would reach it once back in its lane (s; aggressive ones may shave
    /// it below what's safe).
    pub(super) slower: f32,
    pub(super) patience: f32,
    pub(super) care: f32,
    /// Changing lanes on the motorway (`motorway.rs`, MOBIL): how much what others lose or
    /// gain counts against what it gains (0 to 1), how hard it lets the car it moves in
    /// front of brake at most (m/s²), how much it must gain to change (m/s²), how much
    /// more to move left than right (m/s², keeping right), and how long moving over
    /// takes (s).
    pub(super) politeness: f32,
    pub(super) safe: f32,
    pub(super) threshold: f32,
    pub(super) keep: f32,
    pub(super) change: f32,
    /// It never moves left on the motorway (a lorry: keeps right, never passes).
    pub(super) stays_right: bool,
    /// Aggressive (they honk the most: `horns::chance`).
    pub(super) aggressive: bool,
}

impl Temperament {
    /// A driver from the calmest to the keenest, liking to go `speed` × the limit
    /// (`KEEN`): all with the same intelligent driver model, the keener shifting later
    /// and taking shorter gaps.
    pub(super) fn keen(speed: f32) -> Self {
        let k = ((speed - KEEN.0) / (KEEN.1 - KEEN.0)).clamp(0.0, 1.0);
        Self {
            speed,
            top: f32::INFINITY,
            time_gap: TIME_GAP,
            acceleration: ACCELERATION,
            braking: COMFORT_BRAKING,
            cornering: CORNERING,
            eager: k,
            gap: 1.5 - 0.5 * k,
            blind: 0.0,
            slower: 0.25 - 0.1 * k,
            patience: 8.0 - 4.0 * k,
            care: 3.0 - 1.5 * k,
            politeness: 0.5 - 0.2 * k,
            safe: 2.0 + k,
            threshold: 0.2 - 0.1 * k,
            keep: KEEP_RIGHT,
            change: 5.0 - 0.5 * k,
            stays_right: false,
            aggressive: false,
        }
    }

    /// An aggressive driver: faster than the limit, closer, quicker, harder in bends;
    /// `t` (0 to 1) from the mildest to the wildest, `care` its margin overtaking (s).
    pub(super) fn aggressive(t: f32, care: f32) -> Self {
        let lerp = |(a, b): (f32, f32)| a + (b - a) * t;
        Self {
            speed: lerp(AGGRESSIVE_SPEED),
            top: f32::INFINITY,
            time_gap: AGGRESSIVE_GAP,
            acceleration: AGGRESSIVE_ACCELERATION,
            braking: AGGRESSIVE_BRAKING,
            cornering: lerp(AGGRESSIVE_CORNERING),
            eager: AGGRESSIVE_EAGER,
            gap: 0.5,
            blind: 0.15,
            slower: 0.08,
            patience: 2.0,
            care,
            politeness: AGGRESSIVE_POLITENESS,
            // Those that misjudge passing misjudge cutting in too.
            safe: 4.5 - 1.5 * care,
            threshold: AGGRESSIVE_THRESHOLD,
            keep: AGGRESSIVE_KEEP,
            change: AGGRESSIVE_CHANGE,
            stays_right: false,
            aggressive: true,
        }
    }

    /// A driver's temperament, at random: aggressive with the chance `AGGRESSIVE`.
    pub(super) fn roll(rng: &mut Rng) -> Self {
        if rng.next() < AGGRESSIVE {
            let t = rng.next();
            Self::aggressive(t, rng.range((-1.0, 1.0)))
        } else {
            Self::keen(rng.range(KEEN))
        }
    }

    /// How it drives on `road` (its temperament as rolled is `self`): on a wet road it
    /// counts on the share of its grip the tires keep there in bends and braking
    /// comfortably (so it takes bends slower and brakes earlier), keeps its time gap that
    /// much longer and goes a little under the speed it likes (`WET_SLOWER`); in fog no
    /// faster than it can stop within what it sees (`SIGHT_BRAKING` on that grip, after
    /// `REACTION`). Dry and clear, as rolled. The hardest it can brake stays
    /// `HARDEST_BRAKING`: traffic isn't the physics.
    pub(super) fn within(self, road: Road) -> Self {
        if road == Road::DRY {
            return self;
        }
        let grip = road.grip.clamp(0.1, 1.0);
        // v·REACTION + v² / 2b within the sight.
        let b = SIGHT_BRAKING * grip;
        let seen = b * ((REACTION * REACTION + 2.0 * road.sight.max(0.0) / b).sqrt() - REACTION);
        Self {
            speed: self.speed * (1.0 - WET_SLOWER * (1.0 - grip)),
            top: self.top.min(seen),
            time_gap: self.time_gap / grip,
            braking: self.braking * grip,
            cornering: self.cornering * grip,
            ..self
        }
    }

    /// How fast it takes a bend that `bend` (m/s, at `CORNERING`) allows.
    pub(super) fn bend(&self, bend: f32) -> f32 {
        bend * (self.cornering / CORNERING).sqrt()
    }

    /// The gap it wants to something ahead going `speed` while it goes `v` (m), as the
    /// intelligent driver model has it.
    pub(super) fn wanted_gap(&self, v: f32, speed: f32) -> f32 {
        STANDSTILL_GAP
            + (v * self.time_gap
                + v * (v - speed) / (2.0 * (self.acceleration * self.braking).sqrt()))
            .max(0.0)
    }
}
