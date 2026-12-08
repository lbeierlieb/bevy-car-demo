//! Traffic honking (user's decisions: by temperament, the aggressive the most, sometimes
//! when made to stop or slow down; answering a honk nearby, but never a loop of traffic
//! honking at each other for good). Numbers are assumptions, not the user's.
//!
//! - **Occasions** (found in `drive`): braking harder than `HARD_BRAKING` for a car (a
//!   player's or traffic's) ahead, so also for one that pulled out in front of it; standing
//!   for `WAIT` behind a car standing for no reason it can see (a player's, a wreck, one
//!   not queued itself), once per wait; held at a give-way line past `PATIENCE`, once.
//!   On each it honks with its temperament's chance (`chance`).
//! - **Answering** (`answer`, in `step`): a honk that isn't itself an answer, a player's
//!   too, may be answered by one traffic car within `ANSWER_RANGE`, the nearest first,
//!   each with half its chance, after `ANSWER_DELAY`.
//! - **No loops**: an answer is never answered; a car honks at most once in `COOLDOWN`
//!   (answers too); a honk gets at most one answer.
//!
//! Rolls are hashes of the driver's seed and a count of its rolls, never numbers taken from
//! its `Rng` (which picks its ways: tests rely on the ways seeded drivers take).

use bevy::prelude::*;

use super::{PATIENCE, Realm, Temperament};

/// Braking harder than this (m/s²) for a car ahead is an occasion; it's over once the
/// braking eases below `EASED`.
pub(super) const HARD_BRAKING: f32 = 4.0;
const EASED: f32 = 2.0;
/// Standing this long (s) behind a standing car is an occasion.
pub(super) const WAIT: f32 = 6.0;
/// The chance of a honk on an occasion: calm to keen drivers (by their keenness), and
/// aggressive ones.
const CALM: f32 = 0.05;
const KEEN: f32 = 0.2;
const AGGRESSIVE: f32 = 0.6;
/// A toot's length (s); an aggressive driver's honk is sometimes a long one (`LONG`) or
/// two toots `TWICE` apart (each share `PATTERN`).
const TOOT: (f32, f32) = (0.2, 0.4);
const LONG: f32 = 1.0;
const TWICE: f32 = 0.15;
const PATTERN: f32 = 0.3;
/// A driver honks at most once this often (s).
pub(super) const COOLDOWN: f32 = 20.0;
/// A honk is heard for answering this far (m), answered this long after (s).
pub(super) const ANSWER_RANGE: f32 = 40.0;
pub(super) const ANSWER_DELAY: (f32, f32) = (0.5, 1.5);

const HASH: u64 = 0x6a09_e667_f3bc_c909;

/// A driver's horn: what it sounds and when it may again.
#[derive(Clone, Copy, Debug)]
pub(super) struct Honker {
    seed: u64,
    /// How many rolls it made (each its own hash).
    rolls: u64,
    /// The toot sounding: how long it still sounds (s); then a second one after a gap
    /// (gap, length).
    sounding: f32,
    then: Option<(f32, f32)>,
    /// How long since its last honk began (s).
    since: f32,
    /// The honk sounding is an answer (never answered), and it began this step.
    pub(super) answer: bool,
    pub(super) started: bool,
    /// An answer to come, in this long (s).
    answering: Option<f32>,
    /// Braking hard for a car now (the occasion was taken); how long it stood behind a
    /// standing car (s), and whether this wait (or this give-way) was an occasion yet.
    hard: bool,
    waited: f32,
    waited_out: bool,
}

/// The chance of a honk on an occasion for a driver of `temper`.
pub(super) fn chance(temper: &Temperament) -> f32 {
    if temper.aggressive {
        AGGRESSIVE
    } else {
        CALM + (KEEN - CALM) * temper.eager.clamp(0.0, 1.0)
    }
}

impl Honker {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            seed,
            rolls: 0,
            sounding: 0.0,
            then: None,
            since: COOLDOWN,
            answer: false,
            started: false,
            answering: None,
            hard: false,
            waited: 0.0,
            waited_out: false,
        }
    }

    /// Its horn sounds.
    pub(super) fn honking(&self) -> bool {
        self.sounding > 0.0
    }

    /// The next roll, 0 to 1.
    fn roll(&mut self) -> f32 {
        self.rolls += 1;
        let mut x = self.seed ^ HASH ^ self.rolls.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        // splitmix64's finish.
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }

    /// May it honk now (not sounding, not too soon after its last)?
    fn free(&self) -> bool {
        !self.honking() && self.then.is_none() && self.since >= COOLDOWN
    }

    /// Begins a honk: a short toot, or for an aggressive driver (`wild`) sometimes a long
    /// one or two.
    fn begin(&mut self, wild: bool, answer: bool) {
        let length = TOOT.0 + (TOOT.1 - TOOT.0) * self.roll();
        let pattern = if wild { self.roll() } else { 1.0 };
        self.sounding = if pattern < PATTERN { LONG } else { length };
        self.then = (PATTERN..2.0 * PATTERN)
            .contains(&pattern)
            .then_some((TWICE, length));
        self.since = 0.0;
        self.answer = answer;
        self.started = true;
        self.answering = None;
    }

    /// A step of `dt`: the toots sound on, an answer due begins.
    pub(super) fn step(&mut self, dt: f32) {
        self.started = false;
        self.since += dt;
        if self.sounding > 0.0 {
            self.sounding = (self.sounding - dt).max(0.0);
        } else if let Some((gap, length)) = self.then {
            let gap = gap - dt;
            self.then = Some((gap, length));
            if gap <= 0.0 {
                self.sounding = length;
                self.then = None;
            }
        }
        if let Some(left) = self.answering {
            let left = left - dt;
            self.answering = Some(left);
            if left <= 0.0 {
                self.begin(false, true);
            }
        }
    }

    /// An occasion to honk: it does with its temperament's chance, if it may.
    pub(super) fn occasion(&mut self, temper: &Temperament) -> bool {
        if !self.free() || self.answering.is_some() {
            return false;
        }
        let honk = self.roll() < chance(temper);
        if honk {
            self.begin(temper.aggressive, false);
        }
        honk
    }

    /// It heard a honk it may answer: it does (later) with half its chance, if it may.
    /// Whether it will.
    pub(super) fn hear(&mut self, temper: &Temperament) -> bool {
        if !self.free() || self.answering.is_some() {
            return false;
        }
        let answer = self.roll() < 0.5 * chance(temper);
        if answer {
            let delay = ANSWER_DELAY.0 + (ANSWER_DELAY.1 - ANSWER_DELAY.0) * self.roll();
            self.answering = Some(delay);
        }
        answer
    }

    /// What it's made to do this step: brake `wanted` (m/s², less than 0 braking) for a
    /// car ahead (`for_car`); stand behind one standing for no reason it sees
    /// (`behind_standing`); held at a give-way line for `held` s (if it is); moving
    /// (`moving`) ends a wait. Honks on the occasions it finds.
    pub(super) fn notice(
        &mut self,
        temper: &Temperament,
        (wanted, for_car): (f32, bool),
        behind_standing: bool,
        held: Option<f32>,
        moving: bool,
        dt: f32,
    ) {
        let hard = for_car && wanted < -HARD_BRAKING;
        if hard && !self.hard {
            self.occasion(temper);
        }
        self.hard = (hard || self.hard) && wanted < -EASED;
        if moving {
            self.waited = 0.0;
            self.waited_out = false;
        }
        if behind_standing {
            self.waited += dt;
        }
        let long = self.waited > WAIT || held.is_some_and(|waited| waited > PATIENCE);
        if long && !self.waited_out {
            self.waited_out = true;
            self.occasion(temper);
        }
    }
}

/// Someone who may hear a honk: where, in which realm, its horn and temperament.
pub(super) struct Listener<'a> {
    pub(super) at: Vec2,
    pub(super) realm: Realm,
    pub(super) honker: &'a mut Honker,
    pub(super) temper: Temperament,
}

/// The honks begun this step (where, in which realm, and which listener honked, if one
/// did: a player's honk is no listener's) answered: each by at most one listener within
/// `ANSWER_RANGE`, the nearest that will. Answers aren't among the honks.
pub(super) fn answer(honks: &[(Vec2, Realm, Option<usize>)], listeners: &mut [Listener]) {
    for &(at, realm, by) in honks {
        let mut near: Vec<(usize, f32)> = (listeners.iter().enumerate())
            .filter(|&(i, l)| Some(i) != by && l.realm == realm)
            .map(|(i, l)| (i, l.at.distance(at)))
            .filter(|&(_, d)| d <= ANSWER_RANGE)
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (i, _) in near {
            let listener = &mut listeners[i];
            if listener.honker.hear(&listener.temper) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn tempers() -> [(Temperament, f32); 3] {
        [
            (Temperament::keen(super::super::KEEN.0), CALM),
            (Temperament::keen(super::super::KEEN.1), KEEN),
            (Temperament::aggressive(0.5, 0.0), AGGRESSIVE),
        ]
    }

    /// Without an occasion nobody honks; on one, drivers honk at their temperament's
    /// rate (over many seeds), a short toot, an aggressive one sometimes longer or twice.
    #[test]
    fn traffic_honks_on_occasions_at_its_temperaments_rate() {
        for (temper, rate) in tempers() {
            let mut honked = 0;
            let mut longest = 0.0f32;
            let mut twice = 0;
            let drivers = 4000;
            for seed in 0..drivers {
                let mut honker = Honker::new(seed);
                for _ in 0..600 {
                    honker.step(DT);
                    honker.notice(&temper, (-1.0, true), false, None, true, DT);
                    assert!(!honker.honking(), "without an occasion");
                }
                // Braking hard for a car ahead, for a while: one occasion.
                let (mut sounded, mut toots, mut was) = (0.0, 0, false);
                for _ in 0..300 {
                    honker.step(DT);
                    honker.notice(&temper, (-6.0, true), false, None, true, DT);
                    if honker.honking() {
                        sounded += DT;
                        toots += usize::from(!was);
                    }
                    was = honker.honking();
                }
                honked += usize::from(sounded > 0.0);
                longest = longest.max(sounded);
                twice += usize::from(toots == 2);
                if !temper.aggressive && sounded > 0.0 {
                    assert!(sounded <= TOOT.1 + 2.0 * DT, "{sounded}");
                    assert_eq!(toots, 1);
                }
            }
            let share = honked as f32 / drivers as f32;
            println!("chance {rate}: {share:.3} honked, longest {longest:.2} s, {twice} twice");
            assert!((share - rate).abs() < 0.03, "{share} for {rate}");
            if temper.aggressive {
                assert!(longest > 0.9 && twice > 0);
            }
        }
        // Braking hard for a bend or a line (not a car) is no occasion.
        let (temper, _) = tempers()[2];
        for seed in 0..200 {
            let mut honker = Honker::new(seed);
            for _ in 0..300 {
                honker.step(DT);
                honker.notice(&temper, (-6.0, false), false, None, true, DT);
                assert!(!honker.honking());
            }
        }
    }

    /// Standing behind a standing car honks once a wait, after `WAIT`; held at a give-way
    /// line, after `PATIENCE`.
    #[test]
    fn a_wait_is_one_occasion_once_long_enough() {
        let (temper, _) = tempers()[2];
        for held in [false, true] {
            let mut first = Vec::new();
            for seed in 0..100 {
                let mut honker = Honker::new(seed);
                let mut began = Vec::new();
                for step in 0..(40.0 / DT) as usize {
                    honker.step(DT);
                    let waited = step as f32 * DT;
                    let line = held.then_some(waited);
                    honker.notice(&temper, (0.0, !held), !held, line, false, DT);
                    if honker.started {
                        began.push(waited);
                    }
                }
                assert!(began.len() <= 1, "once a wait: {began:?}");
                first.extend(began);
            }
            let after = if held { PATIENCE } else { WAIT };
            println!("held {held}: {} of 100 honked", first.len());
            assert!(
                first.len() > 40 && first.iter().all(|&t| t >= after - 2.0 * DT),
                "{first:?}"
            );
        }
    }

    /// However many occasions, a driver honks at most once in `COOLDOWN`.
    #[test]
    fn traffic_honks_no_more_often_than_the_cooldown() {
        let (temper, _) = tempers()[2];
        for seed in 0..50 {
            let mut honker = Honker::new(seed);
            let mut began = Vec::new();
            for step in 0..(300.0 / DT) as usize {
                honker.step(DT);
                // Braking hard and easing off every other step: an occasion each time.
                let wanted = if step % 2 == 0 { -6.0 } else { 0.0 };
                honker.notice(&temper, (wanted, true), false, None, true, DT);
                if honker.started {
                    began.push(step as f32 * DT);
                }
            }
            assert!(began.len() >= 5, "{began:?}");
            for pair in began.windows(2) {
                assert!(pair[1] - pair[0] >= COOLDOWN - DT, "{began:?}");
            }
        }
    }

    /// Cars at `places`, all aggressive, honking (on occasions from `occasions`: which,
    /// when), answering each other as `step` has them, for `seconds`: each honk begun
    /// (when, by which, an answer?).
    fn crowd(
        places: &[Vec2],
        occasions: impl Fn(usize, usize) -> bool,
        player_honks: impl Fn(usize) -> Option<Vec2>,
        seconds: f32,
    ) -> Vec<(f32, Option<usize>, bool)> {
        let temper = Temperament::aggressive(0.5, 0.0);
        let mut honkers: Vec<Honker> = (0..places.len())
            .map(|i| Honker::new(0x5eed + i as u64 * 7919))
            .collect();
        let mut log = Vec::new();
        for step in 0..(seconds / DT) as usize {
            let t = step as f32 * DT;
            for (i, honker) in honkers.iter_mut().enumerate() {
                honker.step(DT);
                let wanted = if occasions(i, step) { -6.0 } else { 0.0 };
                honker.notice(&temper, (wanted, true), false, None, true, DT);
            }
            let mut honks: Vec<(Vec2, Realm, Option<usize>)> = Vec::new();
            for (i, honker) in honkers.iter().enumerate() {
                if honker.started {
                    log.push((t, Some(i), honker.answer));
                    if !honker.answer {
                        honks.push((places[i], Realm::NORMAL, Some(i)));
                    }
                }
            }
            if let Some(at) = player_honks(step) {
                log.push((t, None, false));
                honks.push((at, Realm::NORMAL, None));
            }
            let mut listeners: Vec<Listener> = (honkers.iter_mut().zip(places))
                .map(|(honker, &at)| Listener {
                    at,
                    realm: Realm::NORMAL,
                    honker,
                    temper,
                })
                .collect();
            answer(&honks, &mut listeners);
        }
        log
    }

    /// Thirty aggressive drivers around a player honking: each honk of the player's
    /// gets at most one answer, and nothing answers that answer.
    #[test]
    fn a_crowd_answers_a_honk_once() {
        let places: Vec<Vec2> = (0..30)
            .map(|i| Vec2::new((i % 6) as f32 * 6.0, (i / 6) as f32 * 6.0))
            .collect();
        // The player honks every 3 s for a minute.
        let every = (3.0 / DT) as usize;
        let log = crowd(
            &places,
            |_, _| false,
            |step| (step % every == 0 && step < 20 * every).then_some(Vec2::new(15.0, 12.0)),
            90.0,
        );
        let players = log.iter().filter(|h| h.1.is_none()).count();
        let answers: Vec<_> = log.iter().filter(|h| h.2).collect();
        let originals = log.iter().filter(|h| h.1.is_some() && !h.2).count();
        println!("{players} honks of the player's, {} answers", answers.len());
        assert_eq!(players, 20);
        assert_eq!(originals, 0, "nothing honks on its own");
        assert!(!answers.is_empty() && answers.len() <= players);
        // Each answer within the delay after a honk of the player's, one each.
        let mut answered = std::collections::HashSet::new();
        for &&(t, _, _) in &answers {
            let honk = (t / (every as f32 * DT)).floor() as usize;
            let since = t - honk as f32 * every as f32 * DT;
            assert!((ANSWER_DELAY.0 - DT..=ANSWER_DELAY.1 + DT).contains(&since));
            assert!(answered.insert(honk), "two answers to one honk");
        }
        // Long after the last, quiet.
        assert!(log.iter().all(|h| h.0 < 20.0 * 3.0 + 2.0));
    }

    /// A long run of many drivers close together, honking on occasions at random: no
    /// more answers than honks, every answer just after a honk within reach, and once the
    /// occasions stop, quiet within the longest delay: no loop.
    #[test]
    fn traffic_honking_at_each_other_never_loops() {
        let places: Vec<Vec2> = (0..60)
            .map(|i| Vec2::new((i % 10) as f32 * 9.0, (i / 10) as f32 * 9.0))
            .collect();
        let stop = 600.0;
        let rate = (stop / DT) as usize;
        // Each driver brakes hard for something now and then (about every 40 s).
        let occasions = |i: usize, step: usize| {
            step < rate
                && (step * 31 + i * 7919)
                    .wrapping_mul(2654435761)
                    .is_multiple_of(2400)
        };
        let log = crowd(&places, occasions, |_| None, stop + 60.0);
        let originals: Vec<_> = log.iter().filter(|h| !h.2).collect();
        let answers: Vec<_> = log.iter().filter(|h| h.2).collect();
        println!(
            "{} honks, {} answers over {stop} s",
            originals.len(),
            answers.len()
        );
        assert!(originals.len() > 100 && !answers.is_empty());
        assert!(answers.len() <= originals.len());
        for &&(t, by, _) in &answers {
            let by = by.expect("only traffic answers");
            assert!(
                originals.iter().any(|&&(t0, o, _)| {
                    let since = t - t0;
                    o != Some(by)
                        && (ANSWER_DELAY.0 - DT..=ANSWER_DELAY.1 + DT).contains(&since)
                        && places[o.unwrap()].distance(places[by]) <= ANSWER_RANGE
                }),
                "an answer at {t} to nothing"
            );
        }
        let last = log.iter().map(|h| h.0).fold(0.0, f32::max);
        assert!(
            last < stop + ANSWER_DELAY.1 + COOLDOWN,
            "honking on at {last}"
        );
        let after = log
            .iter()
            .filter(|h| h.0 > stop + ANSWER_DELAY.1 + DT)
            .count();
        assert_eq!(after, 0, "honking on after the occasions stopped");
    }
}
