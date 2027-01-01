//! An AI driver on its way at will: from anywhere to anywhere along the roads, and it may
//! change its way at any step (`Driver`). A game's brain says where it wants to go (`Want`) as
//! often as it likes, the driver drives there as fast as the car can.
//!
//! On the road it's the race's driver (`Brain`) on a racing line of its own (`Path`): the next
//! stretch of its way, long enough to stop in, made anew every `AGAIN` and when it wants
//! elsewhere. A new line begins with the old one's points as far as it'll have driven by the
//! time it takes it up, so nothing jumps (`Bound::held`). A turn it can't slow down for any
//! more isn't taken: the next best way from there is (`line`). Standing off the road or facing
//! wrongly it goes by a plan of slow moves first (`manoeuvre::plan`).
//!
//! Nothing heavy is done in a step: ways, lines and moves are worked out at a `Desk`, on threads
//! of its own, and taken up a fixed number of steps after they were asked for (`LINE_TAKES`,
//! `MOVES_TAKE`; later if they aren't there yet: until then it drives on along the line it has,
//! which it can stop on, or stands; the next line then parts from the old one farther on). At a
//! desk without threads (`Desk::here`, for tests) they're worked out as they're asked for and taken
//! up at the same step as ever, so a run repeats.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use bevy::platform::cell::SyncCell;
use bevy::prelude::*;

use super::manoeuvre::{self, Moves, Pose, Shape};
use super::net::{Net, Pace, ToPlace, Turn, back};
use super::{
    BLEND, Bound, Brain, Line, Other, Path, Profile, SEARCH_BACK, SHIFT_AGAIN, SPACING, STEP,
    Sense, can_start, curvatures, racing_line, start, traffic,
};
use crate::car::{Button, Car, DriverInput};
use crate::maths;
use crate::road_graph::{Leg, OnRoad};

/// A line and a plan of moves are taken up so many steps after they were asked for.
const LINE_TAKES: u64 = 18;
const MOVES_TAKE: u64 = 36;
/// Where the last answer came later than that (a busy server), the next parts from the old one so much
/// farther on, as far as the car may get in the meantime speeding up so fast (m/s²), but this far
/// (m) before the old one ends.
const SPEEDS_UP: f32 = 4.0;
const BEFORE_END: f32 = 5.0;
/// A line is made anew this often, and after a new want no sooner than this after the last
/// (steps).
const AGAIN: u64 = 90;
const SOON: u64 = 24;
/// Without a plan of moves it's asked for again after so many steps; after so many times
/// without one it's stranded.
const RETRY: u64 = 120;
const STRANDED: u32 = 3;
/// With another car standing this near it (m) it waits for that to go.
const WAITS_FOR: f32 = 12.0;
/// So is one stuck so many times with no more than this between (m).
const MIRED: u32 = 3;
const MIRED_NEAR: f32 = 15.0;
/// So near a junction along its line (m) it's taking the turn there.
const AT_TURN: f32 = 8.0;
/// So is one that hasn't got that far away for so long (s), whatever keeps it.
const TOO_LONG: f32 = 40.0;
/// And one that drives about but hasn't come nearer to what it wants (by at least `NEARER`, s of
/// the time left) for so long (s).
const NO_NEARER: f32 = 90.0;
const NEARER: f32 = 1.0;
/// A line keeps to the one before for this long more than it takes to come (s), and this far
/// (m).
const KEPT_TIME: f32 = 0.1;
const KEPT: f32 = 4.0;
/// A line goes on for as far as it takes to stop, this much of it again, for this long at its
/// speed (s) and this far (m).
const STOPS: f32 = 1.2;
const ON_TIME: f32 = 3.0;
const ON: f32 = 70.0;
/// Its end's part so long (m) is made anew though the way's the same: a line bends otherwise
/// where it goes on.
const LOOSE: f32 = 60.0;
/// Where the line passes something this close to what it keeps from it (m), or nearer, its bends
/// within so many points are driven no harder than this (m/s²): a car cuts in a little.
const CLOSE: f32 = 0.15;
const CARE: usize = 3;
const CAREFUL: f32 = 2.0;
/// Of what `Grip` counts on it asks this much of the tires, on a road and on a track (narrower than
/// `TRACK`, m): what the car really holds (`roam::tests::yardstick`), with a little to spare. Less on
/// rubber that's colder or more worn than reckoned, down to so much.
const PUSH: (f32, f32) = (1.2, 1.08);
const TRACK: f32 = 4.0;
const RUBBER: f32 = 0.85;
/// A turn a line leaves the room at is within this of there (m), at most so far past it.
const TIGHT_NEAR: f32 = 25.0;
const TIGHT_PAST: f32 = 6.0;
/// A new line may ask it to be this much slower than it is as it takes it up (m/s).
const TOO_FAST: f32 = 0.7;
/// Moves are planned at most so often until the line from their end has no turn too tight.
const TURNS: usize = 3;
/// Getting away, from standing it comes out onto its way on one of so many of the legs from where it is.
const ONTO: usize = 5;
/// So many ways are tried until one can be driven from here.
const TRIES: usize = 5;
/// A place beside the road is driven to over the open ground as on a lane this wide (m).
const APRON: f32 = 3.4;
/// It's there within this of the place (m).
const THERE: f32 = 2.5;
/// Slower than this (m/s) where it's to turn round it stops and plans on from there.
const STOPPING: f32 = 1.5;
/// Turning round is looked into only where it'd save more than this (s).
const QUICK_TURN: f32 = 6.0;
/// Turning round in the road it stops this much short of braking all it can (a share), and
/// this far on (m).
const EASY: f32 = 1.3;
const EASY_ON: f32 = 3.0;
/// A line shorter than this (m) isn't worth setting off for where it can't turn round.
const SHORT: f32 = 6.0;
/// After a turning round that couldn't be done it goes on this far before it tries again (m).
const NOT_HERE: f32 = 40.0;

/// Slow moves: how fast (m/s) forwards and back, and how hard it brakes for their ends (m/s²).
const FORWARD: f32 = 4.5;
const BACK: f32 = 2.6;
const BRAKES: f32 = 2.0;
/// The brakes come in so much later (s).
const LAGS: f32 = 0.2;
/// Round their arcs so fast that they push it outwards no harder than this (m/s²).
const SIDEWAYS: f32 = 1.4;
/// In a hurry (`Driver::evades`) all of these are so much more, the speeds by its root.
const HURRY: f32 = 2.2;
/// Then it's stopped by another car only this near (m), and held up for this long (s) on its moves
/// or its line it plans anew.
const HURRY_GAP: f32 = 0.5;
const HURRY_WAITS: f32 = 0.8;
/// It feels for the gas its wheels take (`Foot`): from so much, more by this a second up to the
/// most, and gently from hardly any on ground with less grip than `FIRM` (of dry asphalt's), where
/// an engine near idle pulls hard on little gas. Once a wheel spins by more than this (m/s) it lets
/// go (the automatic clutch opens) until they have caught, and goes on from this share of it.
const GAS: f32 = 0.3;
const FIRM: f32 = 0.8;
const MORE_GAS: f32 = 0.12;
const MORE_FIRM: f32 = 0.4;
const MOST_GAS: f32 = 1.0;
const SPINS: f32 = 6.0;
const CAUGHT: f32 = 4.0;
const LESS_GAS: f32 = 0.7;
const LEAST_GAS: f32 = 0.16;
/// Along a line it drives so once its wheels have spun for so long (s) with the car at less than
/// this (m/s), until it's this fast (m/s).
const DUG_IN: f32 = 0.5;
const STANDS: f32 = 0.5;
const ROLLS: f32 = 2.5;

/// It looks this far ahead along them (m), and this long more at its speed (s).
const LOOK: f32 = 1.3;
const LOOK_TIME: f32 = 0.35;
/// A move is done this near its end (m), and the last before a line where the line takes over.
const DONE: f32 = 0.2;
/// (within this of its place (m) and the way it's to face (the sine)), else at its end.
const TAKES_OVER: f32 = 1.6;
const IN_LINE: f32 = 0.12;
/// Giving up this near to a turn's middle (m), that turn is what it doesn't get round.
const IN_TURN: f32 = 10.0;
/// So far off its line (m) at less than this (m/s) it stops, and goes on by moves: its lock doesn't
/// turn there, or something pushed it. Each time it has done so about here that's so much more: a
/// place too tight for its line would have it go to and fro for ever.
const WIDE: f32 = 1.5;
const WIDER: f32 = 1.0;
const CRAWLS: f32 = 4.5;
/// Farther off its moves than this (m), or held up for this long (s), it plans anew.
const OFF: f32 = 1.0;
const HELD_UP: f32 = 3.0;
/// Another car this near in its way (m) stops it.
const GAP: f32 = 1.0;
/// One standing nearer than this (m) to where its moves take it is in its way.
const TOUCHES: f32 = 0.05;

/// Behind traffic that stands with no room past it for so long (s) it looks for another way; the
/// road there counts as shut for so long, taking so much longer (s); longer still each time it
/// finds it shut again, up to so many times.
const QUEUES: f32 = 4.0;
const SHUT_FOR: f32 = 30.0;
const SHUT_COSTS: f32 = 30.0;
const SHUT_AGAIN: u32 = 5;
/// Traffic slower than this (m/s) this near (m), no more than so much higher or lower (m), stands
/// about it, and nearer than `LEANS` (m) against it; moving, it's looked for where it'll be so much
/// later (s).
const JAMS: f32 = 1.0;
const JAM_NEAR: f32 = 60.0;
const JAM_LEVEL: f32 = 2.5;
const LEANS: f32 = 0.35;
const COMES: [f32; 4] = [0.0, 0.5, 1.0, 1.5];
/// Before each of its slow moves it lets those by that come faster than this (m/s) to where it's going
/// to be, within so long (s): their way is so wide each side, and more for each metre off they are
/// (roads bend). For no longer than this in all (s).
const LETS_BY: (f32, f32) = (4.0, 5.0);
const LETS_WIDE: (f32, f32) = (2.5, 0.04);
const LETS: f32 = 12.0;

/// Where a driver is to go.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// To a place, the quickest way: on a road, on a parking lot or beside the road near one.
    /// To `stop` there, or through it at speed (a car it's after).
    To { at: Vec2, stop: bool },
    /// Along these stretches one after the other (of the net's graph), and on from the last.
    /// It finds its way to the first by itself, and back to them if it can't take one.
    Along(Vec<Leg>),
}

/// Where the work is done that would hold up a step.
#[derive(Clone)]
pub struct Desk {
    threads: Option<Arc<Mutex<Sender<Job>>>>,
    /// Hands everything over so many looks too late (`Desk::late`).
    #[cfg(test)]
    late: u32,
}

type Job = Box<dyn FnOnce() + Send>;

impl Desk {
    /// At once, as it's asked for: for tests.
    pub fn here() -> Self {
        Self {
            threads: None,
            #[cfg(test)]
            late: 0,
        }
    }

    /// As `here`, but what's given to it is there only `late` looks after it's first looked for: a
    /// busy server's, `late` steps behind.
    #[cfg(test)]
    pub fn late(late: u32) -> Self {
        Self {
            threads: None,
            late,
        }
    }

    /// On `count` threads of its own at the lowest priority, for as long as anyone has the desk.
    pub fn threads(count: usize) -> Self {
        let (send, receive) = channel::<Job>();
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..count.max(1) {
            let receive = receive.clone();
            std::thread::Builder::new()
                .name("ai ways".into())
                .spawn(move || {
                    crate::net::bakes::lowest_priority();
                    loop {
                        let job = match receive.lock() {
                            Ok(receive) => receive.recv(),
                            Err(_) => return,
                        };
                        let Ok(job) = job else {
                            return;
                        };
                        // (One that fails leaves its driver without an answer: it asks again.)
                        let _ = catch_unwind(AssertUnwindSafe(job));
                    }
                })
                .expect("couldn't start a thread");
        }
        Self {
            threads: Some(Arc::new(Mutex::new(send))),
            #[cfg(test)]
            late: 0,
        }
    }

    pub(in crate::events) fn give<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Work<T> {
        let Some(desk) = &self.threads else {
            #[cfg(test)]
            if self.late > 0 {
                return Work::Late(self.late, Some(Box::new(work())));
            }
            return Work::Done(Some(Box::new(work())));
        };
        let (send, receive) = channel();
        let job: Job = Box::new(move || {
            let _ = send.send(Box::new(work()));
        });
        if let Ok(desk) = desk.lock() {
            let _ = desk.send(job);
        }
        Work::Coming(SyncCell::new(receive))
    }
}

/// Work given to a desk.
pub(in crate::events) enum Work<T> {
    Done(Option<Box<T>>),
    /// (In a cell: a driver is part of a server's entity, which has to be `Sync`.)
    Coming(SyncCell<Receiver<Box<T>>>),
    #[cfg(test)]
    Late(u32, Option<Box<T>>),
}

/// Not there yet, or never.
pub(in crate::events) enum Not {
    Yet,
    Ever,
}

impl<T> Work<T> {
    pub(in crate::events) fn take(&mut self) -> Result<Box<T>, Not> {
        match self {
            Self::Done(done) => done.take().ok_or(Not::Ever),
            #[cfg(test)]
            Self::Late(0, done) => done.take().ok_or(Not::Ever),
            #[cfg(test)]
            Self::Late(looks, _) => {
                *looks -= 1;
                Err(Not::Yet)
            }
            Self::Coming(receive) => receive.get().try_recv().map_err(|e| match e {
                TryRecvError::Empty => Not::Yet,
                TryRecvError::Disconnected => Not::Ever,
            }),
        }
    }
}

/// How a line's way ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// At the place.
    Place,
    /// Where it turns round.
    Round,
    /// The road goes on.
    On,
    /// The road ends.
    Closed,
}

/// A stretch of a line's way: from where to where along the line (m), on which leg, and how
/// far along its stretch it begins (m).
#[derive(Clone, Copy, Debug)]
struct Piece {
    from: f32,
    until: f32,
    leg: Leg,
    s: f32,
    /// Off the roads, over a link: its first half still counts as where that was taken, its other as
    /// where it comes out.
    over: bool,
}

/// The way a line goes on the roads.
#[derive(Clone, Debug)]
struct Trail {
    pieces: Vec<Piece>,
    end: End,
    /// Where along the line it's at the place it wants to (m), or past the last of its legs.
    there: Option<f32>,
    /// Of which `Driver::want` it is.
    version: u32,
    /// How many of the legs it wants it has come to where the line's new part begins
    /// (`Want::Along`), and how many by each piece.
    come: Vec<usize>,
}

impl Trail {
    /// Which leg it's on `s` metres along the line, how far along its stretch, and the piece.
    fn on(&self, s: f32) -> Option<(Leg, f32, usize)> {
        let i = (self.pieces.iter())
            .position(|piece| s < piece.until)
            .or(self.pieces.len().checked_sub(1))?;
        let piece = self.pieces[i];
        let along = match piece {
            _ if piece.over => 0.0,
            _ if piece.leg.forward => s.clamp(piece.from, piece.until) - piece.from,
            _ => piece.from - s.clamp(piece.from, piece.until),
        };
        Some((piece.leg, piece.s + along, i))
    }

    /// Where the link it's on there comes out along the line (m), if it's on one.
    fn over(&self, s: f32) -> Option<f32> {
        let (.., i) = self.on(s)?;
        (self.pieces[i..].iter())
            .take_while(|piece| piece.over)
            .last()
            .map(|piece| piece.until)
    }

    /// The turn it's taking `s` metres along the line.
    fn turning(&self, s: f32) -> Option<Turn> {
        (self.pieces.windows(2))
            .find(|pair| pair[0].leg != pair[1].leg && (pair[0].until - s).abs() < AT_TURN)
            .map(|pair| (pair[0].leg, pair[1].leg))
    }

    /// The turn it's in or has just taken, or is about to.
    fn turned(&self, s: f32) -> Option<Turn> {
        (self.pieces.windows(2))
            .filter(|pair| pair[0].leg != pair[1].leg)
            .map(|pair| ((pair[0].until - s).abs(), (pair[0].leg, pair[1].leg)))
            .filter(|(far, _)| *far < IN_TURN)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, turn)| turn)
    }
}

/// A line to drive: the points up to `from` metres along are the last line's.
struct NewLine {
    path: Arc<Path>,
    profile: Profile,
    trail: Arc<Trail>,
    from: f32,
}

/// What it knows of where it wants to go: worked out for this want, and for so many of its legs
/// come to.
#[derive(Clone)]
struct Target {
    version: u32,
    come: usize,
    to: Arc<ToPlace>,
}

struct Answer {
    target: Target,
    /// The turns found too tight.
    tight: Vec<Turn>,
    what: What,
}

enum What {
    Line(NewLine),
    /// No way it can take up now but the one it's on.
    Keep,
    Moves(Moves, Option<NewLine>),
    /// No way out of here.
    Nothing,
}

/// What's worked out at the desk: a line on from the one it's on, or moves from where it stands.
struct Ask {
    net: Arc<Net>,
    pace: Arc<Pace>,
    want: Want,
    version: u32,
    target: Option<Target>,
    /// No turning round this near (m on along the way).
    not_round: f32,
    tight: Vec<Turn>,
    /// It's getting away (`Driver::evades`).
    evades: bool,
    /// Traffic blocks a road by it (`Driver::shut`).
    shut: bool,
    shape: Shape,
    /// How well its rubber grips, of what's reckoned with (`rubber`).
    rubber: f32,
    from: From,
}

enum From {
    Line {
        path: Arc<Path>,
        profile: Profile,
        trail: Arc<Trail>,
        /// Where along it it is (m), and how fast (m/s).
        s: f32,
        speed: f32,
        /// How many steps later than `LINE_TAKES` it's reckoned to come.
        late: u64,
    },
    Stand {
        pose: Pose,
        others: Vec<Other>,
        /// The traffic standing there.
        jam: Vec<Other>,
        come: usize,
        held: Option<bool>,
    },
}

/// What it does.
enum Doing {
    /// Stands, or comes to a stand.
    Stand,
    Drive(Box<Brain>, Arc<Trail>),
    Move(Box<Moving>),
}

/// Slow moves under way.
struct Moving {
    moves: Moves,
    line: Option<NewLine>,
    run: usize,
    /// The point of the run it's at, and how long it's been held up (s).
    at: usize,
    held: f32,
    /// How long it has let others by (s).
    lets: f32,
    integral: f32,
    foot: Foot,
}

/// Its foot on the gas where its wheels hardly grip: how far it may press it, and whether a wheel
/// spins (it has let go).
#[derive(Default)]
struct Foot {
    gas: f32,
    spins: bool,
}

/// How much faster than the car (m/s) its fastest wheel turns.
fn spin(car: &Car) -> f32 {
    let speed = car.forward_speed().abs();
    (car.corners.iter().zip(&car.setup.corners))
        .map(|(wheel, axle)| wheel.omega.abs() * axle.tire.radius - speed)
        .fold(0.0, f32::max)
}

impl Foot {
    /// The gas for this step, at most `pedal`. (Besides the car's traction control, whose brake on
    /// a spinning wheel gives the other the pull: that shuts the throttle at a crawl on soft
    /// ground.)
    fn press(&mut self, car: &Car, pedal: f32) -> f32 {
        let spin = spin(car);
        let firm = (car.corners.iter())
            .all(|wheel| wheel.contact.is_none_or(|on| on.surface.grip() > FIRM));
        self.gas = self.gas.max(if firm { GAS } else { LEAST_GAS });
        if self.spins {
            self.spins = spin > CAUGHT;
        } else if spin > SPINS {
            self.spins = true;
            self.gas = (self.gas * LESS_GAS).max(LEAST_GAS);
        } else if pedal > self.gas {
            self.gas = (self.gas + if firm { MORE_FIRM } else { MORE_GAS } * STEP).min(MOST_GAS);
        }
        pedal.clamp(0.0, if self.spins { 0.0 } else { self.gas })
    }
}

/// An AI driver of one car on its way at will.
pub struct Driver {
    net: Arc<Net>,
    desk: Desk,
    skill: f32,
    pace: Option<Arc<Pace>>,
    pacing: Option<Work<Pace>>,
    /// It's after somebody (`Pace::after`): it takes short ways over open ground, and goes against a
    /// one-way road where that's quicker.
    after: bool,
    want: Option<Want>,
    /// Counts its wants; the last one it was there for, and the one it was last asked for.
    version: u32,
    there: Option<u32>,
    asked_for: u32,
    target: Option<Target>,
    come: usize,
    doing: Doing,
    /// What it asked for, and from which step on it's taken up.
    work: Option<(u64, Work<Answer>)>,
    /// When it last asked (steps).
    asked: u64,
    /// How many steps later than due its last answer came.
    late: u64,
    step: u64,
    since_shift: f32,
    /// How long its engine has been off (s).
    off: f32,
    /// How often in a row it found no way out, and whether other cars stood about it.
    without: u32,
    crowded: bool,
    /// No turning round until it's this far along its line (m).
    not_round: f32,
    /// Turns its lock doesn't take between what stands there, found as it came to them.
    tight: Vec<Turn>,
    /// The last turn it took, and where it was then; those it got stranded in (hanging on a crest,
    /// say): not again, or the helicopter would put it back before the same one for ever.
    took: Option<(Turn, Vec2)>,
    hung: Vec<Turn>,
    /// How long it's stood on its line, getting away (s).
    held_up: f32,
    /// How long its wheels have spun without getting it away (s), and its foot since.
    dug_in: f32,
    foot: Option<Foot>,
    /// How much gas it took on its last moves, that didn't get it off its place.
    pushed: Option<Foot>,
    /// How often about here it was too wide of its line (`WIDE`).
    wides: u32,
    /// Which way (back, or on) it couldn't move.
    held: Option<bool>,
    /// How often it was stuck (gave up its line or its moves); how often in a row about here.
    pub stuck: u32,
    mired: u32,
    /// Where it was when it last got on, and for how long it's been about there (s).
    here: (Vec2, f32),
    /// The least time it has had left to what it wants, and how long ago (s).
    nearest: (f32, f32),
    /// When it last pressed R (steps).
    pressed: u64,
    /// The other cars are after it, a touch counting or not: it gets past them, whatever it takes
    /// (`Brain::evades`).
    pub evades: Option<bool>,
    /// The legs traffic blocks for it and until when (steps), and its pace without that.
    shut: Vec<Shut>,
    /// How often it has found each leg shut.
    found_shut: Vec<(Leg, u32)>,
    open: Option<Arc<Pace>>,
}

/// A leg traffic blocks: until which of its steps, and how much longer it takes (s).
struct Shut {
    leg: Leg,
    until: u64,
    costs: f32,
}

impl Driver {
    /// A driver on `net` with `skill` (as a race's), its ways worked out at `desk`.
    pub fn new(net: Arc<Net>, desk: Desk, skill: f32) -> Self {
        Self {
            net,
            desk,
            skill,
            pace: None,
            pacing: None,
            after: false,
            want: None,
            version: 0,
            there: None,
            asked_for: 0,
            target: None,
            come: 0,
            doing: Doing::Stand,
            work: None,
            asked: 0,
            late: 0,
            step: 0,
            since_shift: SHIFT_AGAIN,
            off: 0.0,
            without: 0,
            crowded: false,
            not_round: f32::NEG_INFINITY,
            tight: Vec::new(),
            took: None,
            hung: Vec::new(),
            held_up: 0.0,
            dug_in: 0.0,
            foot: None,
            pushed: None,
            wides: 0,
            held: None,
            stuck: 0,
            mired: 0,
            here: (Vec2::ZERO, 0.0),
            nearest: (f32::INFINITY, 0.0),
            pressed: 0,
            evades: None,
            shut: Vec::new(),
            found_shut: Vec::new(),
            open: None,
        }
    }

    /// The turns it's found its lock doesn't take.
    pub(super) fn tight(&self) -> &[Turn] {
        &self.tight
    }

    /// The roads it's on.
    pub fn net(&self) -> &Arc<Net> {
        &self.net
    }

    /// Where it's to go from now on (none: it stops where its line ends). May be said every
    /// step; the same as before changes nothing.
    pub fn want(&mut self, want: Option<Want>) {
        if self.want == want {
            return;
        }
        self.want = want;
        self.version += 1;
        self.come = 0;
        self.nearest = (f32::INFINITY, 0.0);
    }

    /// Whether it's after somebody from now on.
    pub fn is_after(&mut self, after: bool) {
        if self.after == after {
            return;
        }
        self.after = after;
        if let Some(open) = &self.open {
            self.open = Some(Arc::new(open.is(after)));
            self.shuts();
        }
    }

    /// Whether it's where it wanted to go: standing there, or past it if it wasn't to stop.
    pub fn arrived(&self) -> bool {
        self.want.is_some() && self.there == Some(self.version)
    }

    /// How its car goes on the roads (its times too), once that's worked out.
    pub fn pace(&self) -> Option<&Arc<Pace>> {
        self.pace.as_ref()
    }

    /// How long it takes from here to what it wants (s), as far as it knows by now: by the way
    /// last worked out.
    pub fn time_left(&self) -> Option<f32> {
        let (Doing::Drive(brain, trail), Some(target), Some(pace)) =
            (&self.doing, &self.target, &self.pace)
        else {
            return None;
        };
        let (leg, s, _) = trail.on(brain.along()?)?;
        (target.version == self.version).then(|| target.to.from(&self.net, pace, leg, s))
    }

    /// What it does, for a trace.
    #[cfg(test)]
    pub(super) fn does(&self) -> String {
        match &self.doing {
            Doing::Stand => format!(
                "stands, without {}, tight {}, hung {}",
                self.without,
                self.tight.len(),
                self.hung.len()
            ),
            Doing::Drive(_, trail) => format!("drives to its {:?}", trail.end),
            Doing::Move(moving) => format!(
                "moves {} of {} ({}, {:.0} m)",
                moving.run + 1,
                moving.moves.runs.len(),
                if moving.moves.runs[moving.run].back {
                    "back"
                } else {
                    "on"
                },
                (moving.moves.runs[moving.run].points.windows(2))
                    .map(|p| p[0].0.distance(p[1].0))
                    .sum::<f32>(),
            ),
        }
    }

    /// What it does about the traffic, for a trace.
    #[cfg(test)]
    pub(super) fn among_what(&self) -> String {
        match &self.doing {
            Doing::Drive(brain, _) => format!(
                "offset {:.1} {}",
                brain.offset,
                brain.among.what(brain.s.unwrap_or(0.0))
            ),
            Doing::Stand => "stands".into(),
            Doing::Move(_) => "moves".into(),
        }
    }

    /// The legs traffic blocks for it now, and how much longer they take (s).
    pub(super) fn shut(&self) -> impl Iterator<Item = (Leg, f32)> + '_ {
        self.shut.iter().map(|shut| (shut.leg, shut.costs))
    }

    /// Traffic blocks `leg` for it.
    fn finds_shut(&mut self, leg: Leg) {
        let times = match self.found_shut.iter_mut().find(|(found, _)| *found == leg) {
            Some((_, times)) => {
                *times = (*times + 1).min(SHUT_AGAIN);
                *times
            }
            None => {
                self.found_shut.push((leg, 1));
                1
            }
        } as f32;
        self.shut.retain(|shut| shut.leg != leg);
        self.shut.push(Shut {
            leg,
            until: self.step + (SHUT_FOR * times / STEP) as u64,
            costs: SHUT_COSTS * times,
        });
        self.shuts();
    }

    /// It doesn't get over the links that go as one of `turns`.
    fn unlink(&mut self, turns: &[Turn]) {
        if let Some(open) = &self.open
            && let Some(pace) = open.without_links(&self.net, turns)
        {
            self.open = Some(Arc::new(pace));
            self.shuts();
        }
    }

    /// Its ways as the legs blocked now have them.
    fn shuts(&mut self) {
        let Some(open) = &self.open else {
            return;
        };
        self.pace = Some(if self.shut.is_empty() {
            open.clone()
        } else {
            Arc::new(open.without(self.shut()))
        });
        (self.target, self.work) = (None, None);
    }

    /// Whether it's by slow moves (out of a place, or turning round): a new want is only taken up at
    /// their end, or between two, where it'd be planned anew.
    pub fn moves(&self) -> bool {
        matches!(self.doing, Doing::Move(_))
    }

    /// The leg it's on and how far along its stretch (m), while it drives on a road.
    pub fn on(&self) -> Option<(Leg, f32)> {
        let Doing::Drive(brain, trail) = &self.doing else {
            return None;
        };
        trail.on(brain.along()?).map(|(leg, s, _)| (leg, s))
    }

    /// The legs of the way it's on, from where it is as far as its line goes.
    pub fn ahead(&self) -> impl Iterator<Item = Leg> + '_ {
        let (trail, from) = match &self.doing {
            Doing::Drive(brain, trail) => {
                let on = trail.on(brain.along().unwrap_or(0.0));
                (Some(trail), on.map_or(0, |(.., i)| i))
            }
            _ => (None, 0),
        };
        (trail.into_iter()).flat_map(move |trail| trail.pieces[from..].iter().map(|p| p.leg))
    }

    /// Whether it doesn't get away from where it is by itself, though it wants to: no way out, or
    /// it was stuck on each, or it has tried for long enough (`TOO_LONG` about one place, `NO_NEARER` on the
    /// roads). It goes on trying; where the game lets it reset (`Sense::resets`) it presses R for the helicopter.
    pub fn stranded(&self) -> bool {
        self.wanting()
            && (self.without >= STRANDED
                || self.mired >= MIRED
                || self.here.1 > TOO_LONG
                || self.nearest.1 > NO_NEARER)
    }

    /// Set down somewhere, or got away: it begins afresh.
    fn afresh(&mut self, at: Vec2) {
        self.without = 0;
        self.mired = 0;
        self.wides = 0;
        self.pushed = None;
        self.here = (at, 0.0);
    }

    fn is_stuck(&mut self) {
        self.stuck += 1;
        self.mired += 1;
    }

    /// The input for `car`'s next step.
    pub fn drive(&mut self, car: &mut Car, sense: &Sense) -> DriverInput {
        Brain::prepare(car);
        self.step += 1;
        self.since_shift += STEP;
        self.off = if car.drivetrain.running {
            0.0
        } else {
            self.off + STEP
        };
        if sense.taken {
            if let Some((turn, at)) = self.took.take()
                && self.stranded()
                && at.distance(car.body.position.xz()) < MIRED_NEAR
            {
                self.hung.push(turn);
                self.unlink(&[turn]);
            }
            self.doing = Doing::Stand;
            self.work = None;
            self.afresh(car.body.position.xz());
            self.nearest = (f32::INFINITY, 0.0);
            return DriverInput::for_car(car);
        }
        let at = car.body.position.xz();
        if self.here.0.distance(at) > MIRED_NEAR {
            self.afresh(at);
        }
        // (It isn't to blame for what comes late.)
        let waits = self.step > 1 && self.pace.is_none()
            || matches!(self.doing, Doing::Stand)
                && (self.work.as_ref()).is_some_and(|(due, _)| self.step > *due);
        if waits {
        } else if self.wanting() && car.hold <= 0.0 {
            self.here.1 += STEP;
            self.nearest.1 += STEP;
        } else {
            (self.here.1, self.nearest.1) = (0.0, 0.0);
        }
        if sense.resets && self.stranded() && self.step >= self.pressed + RETRY {
            self.pressed = self.step;
            return self.stand(car).pressing(Button::Reset, 1);
        }
        if !self.paced(car) {
            return self.stand(car);
        }
        if self.shut.iter().any(|shut| shut.until <= self.step) {
            let step = self.step;
            self.shut.retain(|shut| shut.until > step);
            self.shuts();
        }
        self.take_up(car);
        match std::mem::replace(&mut self.doing, Doing::Stand) {
            Doing::Stand => {
                let input = self.stand(car);
                // (Held at the start, it's got its moves as it's let go.)
                let held = car.hold > MOVES_TAKE as f32 * STEP;
                let ready = self.work.is_none() && self.wanting() && !held;
                let waited = self.without == 0 || self.step >= self.asked + RETRY;
                if ready && waited && car.body.velocity.length() < 0.4 {
                    // (What of the traffic stands there. Against one it touches it finds no moves: once
                    // it hasn't, it pushes off it.)
                    let shape = Shape::of(&car.setup, wet_of(car));
                    let pose = Pose::of(car);
                    let leans = |there: &Other| {
                        self.without > 0 && traffic::apart(&shape, &pose, there) < LEANS
                    };
                    let jam: Vec<Other> = (sense.traffic.iter())
                        .filter(|there| there.car.velocity.length() < JAMS)
                        .filter(|there| there.car.at.distance(at) < JAM_NEAR)
                        .filter(|there| (there.height - car.body.position.y).abs() < JAM_LEVEL)
                        .map(|there| there.car)
                        .filter(|there| !leans(there))
                        .collect();
                    self.crowded = (sense.others.iter().chain(&jam)).any(|other| {
                        other.velocity.length() < 1.0 && other.at.distance(at) < WAITS_FOR
                    });
                    self.ask(
                        car,
                        From::Stand {
                            pose,
                            others: sense.others.to_vec(),
                            jam,
                            come: self.come,
                            held: self.held,
                        },
                    );
                }
                input
            }
            Doing::Drive(brain, trail) => self.on_line(car, sense, brain, trail),
            Doing::Move(moving) => self.by_moves(car, sense, moving),
        }
    }

    /// Whether it wants to go somewhere it isn't yet.
    fn wanting(&self) -> bool {
        self.want.is_some() && self.there != Some(self.version)
    }

    /// Whether its car's pace is known (else it's being worked out).
    fn paced(&mut self, car: &Car) -> bool {
        if self.pace.is_some() {
            return true;
        }
        let pacing = self.pacing.get_or_insert_with(|| {
            let (net, setup, skill) = (self.net.clone(), car.setup.clone(), self.skill);
            let wet = wet_of(car);
            self.desk.give(move || Pace::new(&net, &setup, skill, wet))
        });
        match pacing.take() {
            Ok(pace) => {
                let pace = if self.after { pace.after() } else { *pace };
                self.pace = Some(Arc::new(pace));
                self.open = self.pace.clone();
            }
            Err(Not::Yet) => {}
            Err(Not::Ever) => self.pacing = None,
        }
        self.pace.is_some()
    }

    fn ask(&mut self, car: &Car, from: From) {
        let (Some(want), Some(pace)) = (&self.want, &self.pace) else {
            return;
        };
        let takes = match from {
            From::Line { .. } => LINE_TAKES,
            From::Stand { .. } => MOVES_TAKE,
        };
        let ask = Ask {
            net: self.net.clone(),
            pace: pace.clone(),
            want: want.clone(),
            version: self.version,
            target: (self.target.clone()).filter(|target| target.version == self.version),
            not_round: self.not_round,
            tight: self.tight.iter().chain(&self.hung).copied().collect(),
            evades: self.evades.is_some(),
            shut: !self.shut.is_empty(),
            shape: Shape::of(&car.setup, wet_of(car)),
            rubber: rubber(car),
            from,
        };
        self.asked = self.step;
        self.asked_for = self.version;
        self.work = Some((self.step + takes, self.desk.give(move || ask.answer())));
    }

    /// Takes up what it asked for, once it's due and there.
    fn take_up(&mut self, car: &Car) {
        let Some((due, work)) = &mut self.work else {
            return;
        };
        if self.step < *due {
            return;
        }
        let answer = match work.take() {
            Ok(answer) => answer,
            Err(Not::Yet) => return,
            Err(Not::Ever) => {
                self.work = None;
                return;
            }
        };
        self.late = self.step - *due;
        self.work = None;
        if answer.target.version == self.version {
            self.target = Some(answer.target);
        }
        if !answer.tight.is_empty() {
            self.unlink(&answer.tight);
        }
        self.tight.extend(answer.tight);
        if matches!(self.doing, Doing::Stand) {
            self.held = None;
        }
        match (answer.what, &mut self.doing) {
            (What::Line(line), Doing::Drive(brain, trail)) => {
                // (Come too late, it's past where the lines part.)
                if brain.along().is_some_and(|s| s < line.from) {
                    brain.path = line.path;
                    brain.profile = line.profile;
                    *trail = line.trail;
                }
            }
            (What::Moves(moves, line), Doing::Stand) => {
                self.without = 0;
                self.not_round = f32::NEG_INFINITY;
                if moves.runs.is_empty() {
                    if let Some(line) = line {
                        self.set_off(car, line);
                    }
                } else {
                    self.doing = Doing::Move(Box::new(Moving {
                        moves,
                        line,
                        run: 0,
                        at: 0,
                        held: 0.0,
                        lets: 0.0,
                        integral: 0.0,
                        foot: self.pushed.take().unwrap_or_default(),
                    }));
                }
            }
            (What::Line(line), Doing::Stand) => {
                // (It couldn't turn round here: on, and round farther along.)
                self.without = 0;
                self.not_round = NOT_HERE;
                self.set_off(car, line);
            }
            // (No way left without the turns it hung in: they're all it has.)
            (What::Nothing, _) if !self.hung.is_empty() => self.hung.clear(),
            (What::Nothing, _) if self.crowded => {
                self.without = (self.without + 1).min(STRANDED - 1);
            }
            (What::Nothing, _) => self.without += 1,
            _ => {}
        }
    }

    /// Onto `line`.
    fn set_off(&mut self, car: &Car, line: NewLine) {
        let wet = wet_of(car);
        let mut brain = Brain::new(line.path, &car.setup, self.skill, 0.0, wet);
        brain.profile = line.profile;
        brain.roams = true;
        brain.among.power = self.pace.as_ref().map_or(0.0, |pace| pace.power);
        self.doing = Doing::Drive(Box::new(brain), line.trail);
        self.foot = None;
        self.asked = self.step;
    }

    /// Standing: the brakes on, its engine started if it's off.
    fn stand(&mut self, car: &Car) -> DriverInput {
        let input = DriverInput {
            brake: 1.0,
            abs: true,
            traction_control: true,
            ..DriverInput::for_car(car)
        };
        if can_start(car) {
            return start(input, car, self.off, &mut self.since_shift);
        }
        input
    }

    /// A step along its line.
    fn on_line(
        &mut self,
        car: &Car,
        sense: &Sense,
        mut brain: Box<Brain>,
        trail: Arc<Trail>,
    ) -> DriverInput {
        let sense = Sense {
            resets: false,
            ..*sense
        };
        brain.evades = self.evades;
        let on = brain.along().filter(|_| !sense.traffic.is_empty());
        match on {
            Some(s) => {
                let level = |at: f32, height: f32| {
                    trail.on(at).is_none_or(|(stretch, s, _)| {
                        let on = OnRoad {
                            stretch: stretch.stretch,
                            s,
                        };
                        self.net.is_at(on, height)
                    })
                };
                traffic::near(&brain.path, s, sense.traffic, level, &mut brain.among.near);
            }
            None => brain.among.near.clear(),
        }
        let mut input = brain.think(car, &sense);
        self.since_shift = brain.since_shift;
        let speed = car.body.velocity.length();
        self.dug_in = if speed < STANDS && spin(car) > CAUGHT {
            self.dug_in + STEP
        } else {
            0.0
        };
        if self.dug_in > DUG_IN {
            self.foot.get_or_insert_default();
        } else if speed > ROLLS {
            self.foot = None;
        }
        if let Some(foot) = &mut self.foot {
            input.throttle = foot.press(car, input.throttle);
        }
        let s = brain.along().unwrap_or(0.0);
        if let Some((.., i)) = trail.on(s)
            && trail.version == self.version
        {
            self.come = self.come.max(trail.come[i]);
        }
        if let Some(turn) = trail.turning(s) {
            self.took = Some((turn, car.body.position.xz()));
        }
        let stops = !matches!(
            self.want,
            Some(Want::To { stop: false, .. }) | Some(Want::Along(_))
        );
        if let Some(there) = trail.there
            && self.asked_for == self.version
            && if stops {
                s > there - THERE && speed < 0.4
            } else {
                s > there - 1.0
            }
        {
            self.there = Some(self.version);
        }
        // (Somebody stands in its way, getting away: round them by moves.)
        self.held_up = if self.evades.is_some() && speed < STANDS && self.wanting() {
            self.held_up + STEP
        } else {
            0.0
        };
        if self.held_up > HURRY_WAITS
            && (sense.others.iter())
                .chain(sense.traffic.iter().map(|there| &there.car))
                .any(|other| {
                    other.velocity.length() < 1.0
                        && other.at.distance(car.body.position.xz()) < WAITS_FOR
                })
        {
            self.held_up = 0.0;
            self.work = None;
            self.doing = Doing::Stand;
            return self.stand(car);
        }
        // (Traffic stands in its way with no room past it: round it by moves, or another way.)
        let patience = if self.evades.is_some() {
            HURRY_WAITS
        } else {
            QUEUES
        };
        if brain.among.waits > patience && self.wanting() {
            if let Some((leg, ..)) = trail.on(brain.among.behind) {
                self.finds_shut(leg);
            }
            self.work = None;
            self.doing = Doing::Stand;
            return self.stand(car);
        }
        if brain.gave_up {
            // (A turn that takes it round faster than its lock does: by moves from now on.)
            if speed < CRAWLS
                && let Some(turn) = trail.turned(s)
                && !self.tight.contains(&turn)
            {
                self.tight.push(turn);
                self.unlink(&[turn]);
            }
            self.is_stuck();
            self.held = Some(false);
            self.work = None;
            self.doing = Doing::Stand;
            return self.stand(car);
        }
        if speed < CRAWLS
            && (brain.off_left(&brain.path, s, car.body.position.xz()) - brain.offset).abs()
                > WIDE + WIDER * self.wides as f32
        {
            self.wides += 1;
            self.work = None;
            self.doing = Doing::Stand;
            return self.stand(car);
        }
        let left = brain.path.left(s);
        let stopped = if matches!(trail.end, End::Round) {
            STOPPING
        } else {
            0.4
        };
        if left < THERE && speed < stopped && self.wanting() {
            self.work = None;
            self.doing = Doing::Stand;
            return self.stand(car);
        }
        let changed = self.asked_for != self.version;
        let since = self.step - self.asked;
        // (A line that goes all the way to where it stops is good to the end.)
        let whole = !changed && matches!(trail.end, End::Place);
        if self.work.is_none()
            && self.wanting()
            && (since >= AGAIN && !whole || changed && since >= SOON)
            && brain.recovery.is_none()
        {
            self.ask(
                car,
                From::Line {
                    path: brain.path.clone(),
                    profile: brain.profile.clone(),
                    trail: trail.clone(),
                    s,
                    speed: speed.max(0.0),
                    late: self.late,
                },
            );
        }
        self.doing = Doing::Drive(brain, trail);
        if let Some(left) = self.time_left()
            && left < self.nearest.0 - NEARER
        {
            self.nearest = (left, 0.0);
        }
        input
    }

    /// A step of its slow moves.
    fn by_moves(&mut self, car: &Car, sense: &Sense, mut moving: Box<Moving>) -> DriverInput {
        let mut input = self.stand(car);
        if !car.drivetrain.running {
            self.doing = Doing::Move(moving);
            return input;
        }
        let pose = Pose::of(car);
        let shape = Shape::of(&car.setup, wet_of(car));
        let run = &moving.moves.runs[moving.run];
        let last = moving.run + 1 == moving.moves.runs.len();
        let sign = if run.back { -1.0 } else { 1.0 };
        let (hurry, near, waits) = if self.evades.is_some() {
            (HURRY, HURRY_GAP, HURRY_WAITS)
        } else {
            (HURRY, GAP, HELD_UP)
        };
        let speed = car.forward_speed() * sign;
        // Where along the run it is.
        while moving.at + 1 < run.points.len()
            && run.points[moving.at + 1].0.distance(pose.rear)
                <= run.points[moving.at].0.distance(pose.rear)
        {
            moving.at += 1;
        }
        let (at, facing) = run.points[moving.at];
        let beyond = (pose.rear - at).dot(facing) * sign;
        let mut left = -beyond;
        for pair in run.points[moving.at..].windows(2) {
            left += pair[0].0.distance(pair[1].0);
        }
        let off = (pose.rear - at).perp_dot(facing).abs();
        if off > OFF {
            self.doing = Doing::Stand;
            return input;
        }
        let (_, faces) = run.points[run.points.len() - 1];
        let straight = off < IN_LINE && pose.forward.perp_dot(faces).abs() < IN_LINE;
        if last && !run.back && moving.line.is_some() && left < TAKES_OVER && straight {
            let line = moving.line.take();
            self.set_off(car, line.unwrap());
            return DriverInput {
                brake: 0.0,
                ..input
            };
        }
        // (Forward onto its line it rolls on, no stop between.)
        let rolls = last && !run.back && moving.line.is_some();
        if left < DONE {
            // Stopped, then the next.
            if rolls || speed.abs() < 0.3 {
                if last {
                    if let Some(line) = moving.line.take() {
                        self.set_off(car, line);
                        return input;
                    }
                    if moving.moves.onto.is_none() {
                        self.there = Some(self.version);
                    }
                    self.doing = Doing::Stand;
                    return input;
                }
                if self.asked_for != self.version && self.wanting() {
                    // (It wants elsewhere by now: from here anew.)
                    self.doing = Doing::Stand;
                    return input;
                }
                (moving.run, moving.at) = (moving.run + 1, 0);
                (moving.held, moving.integral) = (0.0, 0.0);
            }
            self.doing = Doing::Move(moving);
            return input;
        }
        if moving.at == 0 && speed.abs() < 0.3 && moving.lets < LETS {
            let runs = &moving.moves.runs[moving.run..];
            if (sense.traffic.iter()).any(|there| comes_by(there, runs, pose.height)) {
                moving.lets += STEP;
                self.doing = Doing::Move(moving);
                return input;
            }
        }
        // To a point ahead of it on the run (straight on past its end).
        let mut look = LOOK + LOOK_TIME * speed.max(0.0) + beyond;
        let mut target = None;
        for pair in run.points[moving.at..].windows(2) {
            let far = pair[0].0.distance(pair[1].0);
            if look <= far {
                target = Some(pair[0].0.lerp(pair[1].0, look.max(0.0) / far.max(1e-6)));
                break;
            }
            look -= far;
        }
        let target = target.unwrap_or_else(|| {
            let (end, facing) = run.points[run.points.len() - 1];
            end + facing * sign * look
        });
        let to = target - pose.rear;
        let left_side = Vec2::new(pose.forward.y, -pose.forward.x);
        let curvature = 2.0 * to.dot(left_side) / to.length_squared().max(0.25);
        let wheelbase = car.setup.rear_z - car.setup.front_z;
        input.steer = (maths::atan(wheelbase * curvature) / car.setup.max_steer).clamp(-1.0, 1.0);
        // In gear first, standing.
        let gear = car.drivetrain.selected_gear();
        if (gear < 0) != run.back || gear == 0 {
            if speed.abs() < super::REVERSE_SPEED_SHIFT && self.since_shift >= SHIFT_AGAIN {
                let engine = &car.setup.engine;
                let presses = if run.back {
                    car.drivetrain.presses_to(engine, -1)
                } else {
                    car.drivetrain.presses_to_race(engine)
                };
                input = input.shifting(presses);
                self.since_shift = 0.0;
            }
            self.doing = Doing::Move(moving);
            return input;
        }
        // Another car in its way: it waits, and plans round it once it's waited long enough.
        let middle = pose.rear + pose.forward * shape.ahead;
        // (Traffic as it'll be there soon.)
        let coming = (sense.traffic.iter())
            .filter(|there| there.car.at.distance(middle) < JAM_NEAR)
            .filter(|there| (there.height - pose.height).abs() < JAM_LEVEL)
            .flat_map(|there| {
                COMES.map(|t| Other {
                    at: there.car.at + there.car.velocity * t,
                    ..there.car
                })
            });
        // (On loose ground it brakes as much less as that grips, or it'd run on past its moves' ends, up a
        // bank or down a ditch.)
        let grip = (car.corners.iter())
            .filter_map(|wheel| wheel.contact)
            .map(|on| on.surface.grip())
            .fold(1.0, f32::min);
        let brakes = BRAKES * (hurry * grip).max(1.0);
        let stops = near + maths::powi(speed.max(0.0), 2) / (2.0 * brakes);
        let blocked = (sense.others.iter().copied()).chain(coming).any(|other| {
            // (One that stands is only in its way where the run touches it: its moves lead close by.)
            if other.velocity.length() < 0.3 {
                let points = &run.points[moving.at..];
                let mut far = 0.0;
                let steps = (points.windows(2)).take_while(|pair| {
                    far += pair[0].0.distance(pair[1].0);
                    far < stops
                });
                return steps.map(|pair| pair[1]).any(|(rear, forward)| {
                    let there = Pose {
                        rear,
                        forward,
                        ..pose
                    };
                    traffic::apart(&shape, &there, &other) < TOUCHES
                });
            }
            let between = other.at - middle;
            let (along, across) = (
                between.dot(pose.forward) * sign,
                between.perp_dot(pose.forward).abs(),
            );
            let (c, n) = (
                other.forward.dot(pose.forward).abs(),
                other.forward.perp_dot(pose.forward).abs(),
            );
            let (long, wide) = (
                other.half_length * c + other.half_width * n,
                other.half_length * n + other.half_width * c,
            );
            let gap = along - shape.half.x - long;
            along > 0.0 && gap < stops && across < shape.half.y + wide + 0.2
        });
        let most = if run.back { BACK } else { FORWARD } * hurry.sqrt();
        let most = most.min((SIDEWAYS * hurry / curvature.abs().max(0.01)).sqrt());
        let aimed = if blocked {
            0.0
        } else if rolls {
            most
        } else {
            let left = left - DONE / 2.0 - LAGS * (speed.max(0.0) - 1.0).max(0.0);
            most.min((2.0 * brakes * left.max(0.0)).sqrt() + 0.3)
        };
        let error = aimed - speed;
        moving.integral = (moving.integral + 0.5 * error * STEP).clamp(-0.3, 0.6);
        let pedal = 0.5 * error + moving.integral;
        (input.throttle, input.brake) = if blocked {
            (0.0, 1.0)
        } else {
            (moving.foot.press(car, pedal), (-pedal).clamp(0.0, 1.0))
        };
        moving.held = if speed.abs() < 0.3 {
            moving.held + STEP
        } else {
            0.0
        };
        if moving.held > waits {
            self.held = Some(run.back);
            self.pushed = Some(moving.foot);
            self.is_stuck();
            self.doing = Doing::Stand;
            return input;
        }
        self.doing = Doing::Move(moving);
        input
    }
}

/// Whether a car of the traffic is about to come by where these moves go.
fn comes_by(there: &traffic::Vehicle, runs: &[manoeuvre::Run], height: f32) -> bool {
    let speed = there.car.velocity.length();
    if speed < LETS_BY.0 || (there.height - height).abs() > JAM_LEVEL {
        return false;
    }
    let way = there.car.velocity / speed;
    (runs.iter().flat_map(|run| &run.points)).any(|(rear, _)| {
        let to = *rear - there.car.at;
        let along = to.dot(way);
        (0.0..speed * LETS_BY.1).contains(&along)
            && to.perp_dot(way).abs() < LETS_WIDE.0 + LETS_WIDE.1 * along
    })
}

/// Where a line begins: its first points as they are (`held`, the road's middle and its width
/// there), how far along the first is (m), where on the roads the last of them is, and how
/// fast it'll be going there (m/s).
#[derive(Clone)]
struct Begin {
    held: Vec<Vec2>,
    middle: Vec<Vec2>,
    widths: Vec<f32>,
    first: f32,
    leg: Leg,
    s: f32,
    speed: f32,
    come: usize,
    /// The pieces of the way before that.
    pieces: Vec<Piece>,
    pieces_come: Vec<usize>,
    /// Which of the line's pieces it's on (going on from one).
    pieces_from: usize,
}

/// The way on from a line's beginning.
struct Way {
    /// On which leg, from where to where along its stretch (m); and how many of the legs wanted
    /// are come to by each.
    pieces: Vec<(Leg, f32, f32)>,
    come: Vec<usize>,
    /// From which leg into which, and where along the line (m).
    turns: Vec<(Leg, Leg, f32)>,
    /// After which of the pieces it goes over which link (`Net::takes`).
    links: Vec<(usize, u32)>,
    over: f32,
    end: End,
    /// By which entry it comes to the place, and where along the line that is (m).
    entry: Option<usize>,
    there: Option<f32>,
}

impl Way {
    /// The link (`Net::takes`) it goes over from the one leg to the other, if that's no junction.
    fn link(&self, net: &Net, turn: Turn) -> Option<u32> {
        let goes = |&k: &u32| {
            let take = &net.takes[k as usize];
            (take.from.0, take.to.0) == turn
        };
        self.links.iter().map(|(_, k)| *k).find(goes)
    }

    fn length(&self) -> f32 {
        self.over
            + self
                .pieces
                .iter()
                .map(|(_, a, b)| (b - a).abs())
                .sum::<f32>()
    }
}

impl Ask {
    fn answer(&self) -> Answer {
        match &self.from {
            From::Line {
                path,
                profile,
                trail,
                s,
                speed,
                late,
            } => self.on((path, profile, trail), *s, *speed, *late),
            From::Stand {
                pose,
                others,
                jam,
                come,
                held,
            } => self.out(pose, (others, jam), *come, *held),
        }
    }

    /// Where it wants to go, `come` of its legs come to already.
    fn target(&self, come: usize) -> Target {
        if let Some(target) = &self.target
            && target.come == come
        {
            return target.clone();
        }
        let (net, pace) = (&*self.net, &*self.pace);
        let to = match &self.want {
            Want::To { at, .. } => {
                let entries = manoeuvre::entries(net, *at, pace.turns.half_width);
                ToPlace::new(net, pace, *at, entries)
            }
            Want::Along(legs) => match legs.get(come.min(legs.len().saturating_sub(1))..) {
                Some(legs) if !legs.is_empty() => {
                    let count = if self.evades { ONTO } else { 1 };
                    ToPlace::onto(net, pace, &legs[..legs.len().min(count)])
                }
                _ => ToPlace::new(net, pace, Vec2::ZERO, Vec::new()),
            },
        };
        Target {
            version: self.version,
            come,
            to: Arc::new(to),
        }
    }

    /// A line on from the one it's on.
    fn on(
        &self,
        (path, profile, trail): (&Arc<Path>, &Profile, &Trail),
        s: f32,
        speed: f32,
        late: u64,
    ) -> Answer {
        // As far as the old line is kept: until the new one's there and a little; as long as the
        // way's the same, all but its end.
        let last = path.first + (path.points.len() - 1) as f32 * path.step;
        let mut there = s + speed * LINE_TAKES as f32 * STEP;
        let mut speed = speed;
        for _ in 0..late {
            speed = (speed + SPEEDS_UP * STEP).min(profile.at(path, there).max(0.0));
            there += speed * STEP;
        }
        let mut kept = there + speed * KEPT_TIME + KEPT;
        if late > 0 {
            kept = kept.min(last - BEFORE_END);
            there = there.min(kept);
        }
        // (The legs may be others by now: looked for from the first.)
        let old = trail.version != self.version;
        let come_to = |i: usize| if old { 0 } else { trail.come[i] };
        let begin = |kept: f32| -> Option<Begin> {
            // (Not from halfway over a link: from the road it comes out on.)
            let kept = (trail.over(kept)).map_or(kept, |out| out + 2.0 * SPACING);
            let to = path.index(((kept.min(last) - path.first) / SPACING).ceil() as isize);
            let from =
                path.index(((s - SEARCH_BACK - 4.0 - path.first) / SPACING).floor() as isize);
            let kept = path.first + to as f32 * SPACING;
            let (leg, on, piece) = trail.on(kept)?;
            if to < from + 4 || trail.pieces[piece].until < kept - 0.01 {
                return None;
            }
            let first = path.first + from as f32 * SPACING;
            let kept_pieces = || {
                (trail.pieces.iter().enumerate())
                    .take(piece + 1)
                    .filter(|(_, piece)| piece.until > first)
            };
            Some(Begin {
                held: path.points[from..=to].to_vec(),
                middle: path.centre[from..=to].to_vec(),
                widths: path.widths[from..=to].to_vec(),
                first,
                leg,
                s: on,
                speed,
                come: self.wanted_come(Some(leg), come_to(piece)),
                pieces: kept_pieces().map(|(_, piece)| *piece).collect(),
                pieces_come: kept_pieces().map(|(i, _)| come_to(i)).collect(),
                pieces_from: piece,
            })
        };
        let come = trail.on(kept).map_or(0, |(.., i)| come_to(i));
        let target = self.target(self.wanted_come(trail.on(kept).map(|on| on.0), come));
        let keep = |target: Target| Answer {
            target,
            tight: Vec::new(),
            what: What::Keep,
        };
        let Some(near) = begin(kept) else {
            return keep(target);
        };
        // The way from there, and whether it can still be driven at its speed; else without the
        // turn that's too near.
        let mut not: Vec<Turn> = Vec::new();
        let mut round = s >= self.not_round;
        let mut tight = None;
        for _ in 0..TRIES {
            let Some(way) = self.way(&target, &near, (&not, tight), round) else {
                break;
            };
            // (It ends where it turns round already: a new one farther on would put that off for ever.)
            let ends = near.first + (near.held.len() - 1) as f32 * SPACING + way.length();
            if trail.end == End::Round
                && way.end == End::Round
                && (self.evades || ends > last - EASY_ON)
            {
                break;
            }
            // (As far as it's the same way as the line's, more of that is kept.)
            let same = (way.pieces.iter().zip(&trail.pieces[near.pieces_from..]))
                .take_while(|((leg, ..), old)| *leg == old.leg)
                .count();
            let from = near.first + (near.held.len() - 1) as f32 * SPACING;
            let goes: f32 = way.pieces[..same]
                .iter()
                .map(|(_, a, b)| (b - a).abs())
                .sum();
            let far = (from + goes).min(last - LOOSE);
            let (begin, way) = if far > kept + 2.0 * SPACING
                && matches!(trail.end, End::On)
                && way.end != End::Round
                && let Some(begin) = begin(far)
                && let Some(way) = self.way(&target, &begin, (&not, tight), false)
            {
                (begin, way)
            } else {
                (near.clone(), way)
            };
            let from = begin.first + (begin.held.len() - 1) as f32 * SPACING;
            let Some((line, too_tight)) = self.line(&target, begin, &way) else {
                break;
            };
            // (A turn the line it's on gets round is too tight, or it's too fast for it, only from
            // beside that, past a car.)
            let legs = trail.pieces.windows(2).map(|two| (two[0].leg, two[1].leg));
            if self.evades && too_tight.is_some_and(|turn| legs.clone().any(|pair| pair == turn)) {
                break;
            }
            if let Some(turn) = too_tight.filter(|_| tight.is_none()) {
                // (Once: round it by moves, or another way.)
                tight = Some(turn);
                continue;
            }
            let asks = line.profile.at(&line.path, there);
            if speed <= asks + TOO_FAST || asks >= profile.at(path, there) - 0.3 {
                return Answer {
                    target,
                    tight: tight.into_iter().collect(),
                    what: What::Line(NewLine { from, ..line }),
                };
            }
            // Too fast for it: which turn is it?
            if way.end == End::Round {
                round = false;
                continue;
            }
            let braking = 2.0 * self.pace.grip.braking;
            let too_near = way.turns.iter().find(|(from, to, at)| {
                let slowed = speed * speed - braking * (at - there - 5.0).max(0.0);
                let turning = match way.link(&self.net, (*from, *to)) {
                    Some(k) => self.pace.over(&self.net, k)[0].1,
                    None => self.pace.turning(&self.net, *from, *to),
                };
                slowed > 1.2 * maths::powi(turning, 2)
            });
            let Some(&(from, to, _)) = too_near.or(way.turns.first()) else {
                break;
            };
            if self.evades && legs.clone().any(|pair| pair == (from, to)) {
                break;
            }
            not.push((from, to));
        }
        keep(target)
    }

    /// Which of its legs it's to come to next, being on `leg`, having come to `come` of them.
    fn wanted_come(&self, leg: Option<Leg>, come: usize) -> usize {
        match (&self.want, leg) {
            (Want::Along(legs), Some(leg)) => (legs.iter().skip(come))
                .position(|&l| l == leg)
                .map_or(come, |k| come + k),
            _ => 0,
        }
    }

    /// Out of where it stands.
    fn out(
        &self,
        pose: &Pose,
        (others, jam): (&[Other], &[Other]),
        come: usize,
        held: Option<bool>,
    ) -> Answer {
        let target = self.target(come);
        let shape = &self.shape;
        let (net, pace) = (&*self.net, &*self.pace);
        // (Only one it has waited behind for long enough: it may only just stand there else.)
        let queue = if self.shut { jam } else { &[] };
        let others: Vec<Other> = (others.iter())
            .filter(|other| other.velocity.length() < 1.0)
            .chain(jam)
            .copied()
            .collect();
        // (Where the line from the moves' end has a turn it doesn't get round, again without
        // that turn; the first, if there's no other way.)
        let mut tight = self.tight.clone();
        let mut first = None;
        for _ in 0..TURNS {
            let Some(moves) = manoeuvre::plan_past(
                net,
                (pace, &target.to),
                (pose, shape),
                (&others, queue),
                &tight,
                held,
            ) else {
                break;
            };
            let Some((leg, s)) = moves.onto else {
                first = first.or(Some((moves, None)));
                break;
            };
            let (rear, forward) = (moves.runs.last())
                .and_then(|run| run.points.last().copied())
                .unwrap_or((pose.rear, pose.forward));
            let begin = self.standing(leg, s, rear + forward * shape.middle, forward, come);
            let line = (self.way(&target, &begin, (&tight, None), false))
                .and_then(|way| self.line(&target, begin, &way));
            let Some((line, too_tight)) = line else {
                break;
            };
            match too_tight.filter(|turn| !tight.contains(turn)) {
                Some(turn) => {
                    tight.push(turn);
                    first = first.or(Some((moves, Some(line))));
                }
                None => {
                    first = Some((moves, Some(line)));
                    break;
                }
            }
        }
        if let Some((moves, line)) = first {
            return Answer {
                target,
                tight: tight.split_off(self.tight.len()),
                what: What::Moves(moves, line),
            };
        }
        // No moves: on along the road it's on, if it is, the way it faces.
        let at = pose.rear + pose.forward * shape.middle;
        let on = (net.near(at, 12.0).into_iter())
            .filter(|beside| beside.off < beside.width / 2.0)
            .filter(|beside| net.is_at(beside.on, pose.height))
            .map(|beside| {
                let way = net.graph.stretches[beside.on.stretch as usize].way(beside.on.s);
                (beside.on, way.dot(pose.forward))
            })
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .filter(|(_, along)| along.abs() > 0.8);
        // (Not into the queue it stands behind.)
        let on = on.filter(|(on, _)| !manoeuvre::jammed((at, pose.forward), net.width(*on), queue));
        let line = on.and_then(|(on, along)| {
            let leg = Leg {
                stretch: on.stretch,
                forward: along > 0.0,
            };
            let begin = self.standing(leg, on.s, at, pose.forward, come);
            let way = (self.way(&target, &begin, (&[], None), false))
                .filter(|way| way.length() > SHORT)?;
            Some(self.line(&target, begin, &way)?.0)
        });
        Answer {
            target,
            tight: Vec::new(),
            what: line.map_or(What::Nothing, What::Line),
        }
    }

    /// A line's beginning where a car stands on a road, or comes to by its moves: at `at` facing
    /// `forward`, on `leg` `s` metres along its stretch.
    fn standing(&self, leg: Leg, s: f32, at: Vec2, forward: Vec2, come: usize) -> Begin {
        const BEHIND: usize = 3;
        let net = &*self.net;
        let on = OnRoad {
            stretch: leg.stretch,
            s,
        };
        let (point, way, width) = (net.point(on), net.way(leg, s), net.width(on));
        let along = |k: usize| (k as f32 - BEHIND as f32) * SPACING;
        let count = BEHIND + 2;
        let come = self.wanted_come(Some(leg), come);
        let length = net.graph.stretches[leg.stretch as usize].length();
        let ahead = if leg.forward { length - s } else { s };
        let step = SPACING.min(ahead);
        Begin {
            held: (0..count).map(|k| at + forward * along(k)).collect(),
            middle: (0..count).map(|k| point + way * along(k)).collect(),
            widths: vec![width; count],
            first: along(0),
            leg,
            s: if leg.forward { s + step } else { s - step },
            speed: 0.0,
            come,
            pieces: vec![Piece {
                from: along(0),
                until: SPACING,
                leg,
                s: if leg.forward {
                    s + along(0)
                } else {
                    s - along(0)
                },
                over: false,
            }],
            pieces_come: vec![come],
            pieces_from: 0,
        }
    }

    /// The way on from `begin`: to the place, or as far as a line goes; none of the turns in
    /// `not`, turning `round` in the road if that's quicker. (Its lock doesn't take the turn
    /// `tight`, nor those in `self.tight`.)
    fn way(
        &self,
        target: &Target,
        begin: &Begin,
        (not, tight): (&[Turn], Option<Turn>),
        round: bool,
    ) -> Option<Way> {
        let (net, pace, to) = (&*self.net, &*self.pace, &*target.to);
        let length = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
        let far = |leg: Leg| if leg.forward { length(leg) } else { 0.0 };
        let braking = pace.grip.braking;
        let stops = begin.speed * begin.speed / (2.0 * braking);
        let mut most = STOPS * stops + ON_TIME * begin.speed + ON;
        let from = begin.first + (begin.held.len() - 1) as f32 * SPACING;
        let (mut leg, mut s) = (begin.leg, begin.s);
        let mut way = Way {
            pieces: Vec::new(),
            come: Vec::new(),
            turns: Vec::new(),
            links: Vec::new(),
            over: 0.0,
            end: End::On,
            entry: None,
            there: None,
        };
        let legs: &[Leg] = match &self.want {
            Want::Along(legs) => legs,
            Want::To { .. } => &[],
        };
        let stop = matches!(self.want, Want::To { stop: true, .. });
        let mut come = begin.come;
        let on_legs = legs.get(come) == Some(&leg);
        // Turning round here, if that's quicker than going on.
        if round && !on_legs && (pace.is_after() || !net.wrong_way(back(leg))) {
            let brakes = EASY * stops + EASY_ON;
            let turn = if leg.forward { s + brakes } else { s - brakes };
            let ahead = to.from(net, pace, leg, s);
            if (0.0..=length(leg)).contains(&turn) {
                let again = to.from(net, pace, back(leg), turn);
                let brakes = begin.speed / braking;
                if brakes + again + QUICK_TURN < ahead
                    && self
                        .turned(target, leg, turn, begin.speed > 0.5)
                        .is_some_and(|time| brakes + time < ahead)
                {
                    way.pieces.push((leg, s, turn));
                    way.come.push(come);
                    way.end = End::Round;
                    return Some(way);
                }
            }
        }
        let mut walked = 0.0;
        loop {
            // The place is on this one, straight on?
            let straight = (way.there.is_none() && legs.is_empty())
                .then(|| to.straight(net, pace, leg, s))
                .flatten();
            if let Some((entry, time)) = straight
                && time <= to.from(net, pace, leg, s) + 1e-3
            {
                let at = to.entries[entry].on.s;
                let apron = !to.entries[entry].apron.is_empty();
                let there = from + walked + (at - s).abs();
                if stop || apron {
                    way.pieces.push((leg, s, at));
                    way.come.push(come);
                    way.end = End::Place;
                    way.entry = Some(entry);
                    way.there = Some(there);
                    return Some(way);
                }
                way.there = Some(there);
            }
            // Over open ground from here on?
            let link = (way.there.is_none() && legs.get(come) != Some(&leg))
                .then(|| to.link(net, pace, leg, s))
                .flatten()
                .filter(|&k| {
                    let take = &net.takes[k as usize];
                    let turn = (take.from.0, take.to.0);
                    !not.contains(&turn) && tight != Some(turn) && !self.tight.contains(&turn)
                });
            if let Some(k) = link {
                let take = &net.takes[k as usize];
                way.pieces.push((leg, s, take.from.1));
                way.come.push(come);
                way.links.push((way.pieces.len() - 1, k));
                let over = net.links[take.link as usize].length;
                walked += (take.from.1 - s).abs();
                way.turns.push((take.from.0, take.to.0, from + walked));
                way.over += over;
                walked += over;
                most = most.max(walked + ON / 2.0);
                (leg, s) = take.to;
                continue;
            }
            let end = far(leg);
            way.pieces.push((leg, s, end));
            way.come.push(come);
            walked += (end - s).abs();
            if walked >= most {
                // (Not all of the last one.)
                let more = walked - most;
                let last = way.pieces.last_mut().unwrap();
                let back_by = more.min((last.2 - last.1).abs());
                last.2 += if leg.forward { -back_by } else { back_by };
                return Some(way);
            }
            let next = if way.there.is_some() {
                net.straight_on(leg)
            } else if legs.get(come) == Some(&leg) {
                match legs.get(come + 1) {
                    Some(&next) if net.onwards(leg).any(|l| l == next) => {
                        (!not.contains(&(leg, next))).then_some(next)
                    }
                    Some(_) => Some(back(leg)),
                    None => {
                        way.there = Some(from + walked);
                        net.straight_on(leg)
                    }
                }
            } else {
                to.next(net, pace, leg, not)
            };
            match next {
                Some(next)
                    if next != back(leg)
                        && pace.turns_into(net, leg, next)
                        && tight != Some((leg, next))
                        && !self.tight.contains(&(leg, next)) =>
                {
                    way.turns.push((leg, next, from + walked));
                    if legs.get(come) == Some(&leg) && legs.get(come + 1) == Some(&next) {
                        come += 1;
                    } else if let Some(k) = legs.iter().skip(come).position(|&l| l == next) {
                        come += k;
                    }
                    leg = next;
                    s = length(leg) - far(leg);
                }
                Some(_) => {
                    way.end = End::Round;
                    return Some(way);
                }
                None => {
                    // (After a turn that's too near there may be none at all: straight on.)
                    let on = net.straight_on(leg).filter(|_| way.there.is_none());
                    let Some(on) = on.filter(|&on| !not.contains(&(leg, on))) else {
                        way.end = End::Closed;
                        return Some(way);
                    };
                    way.turns.push((leg, on, from + walked));
                    leg = on;
                    s = length(leg) - far(leg);
                }
            }
        }
    }

    /// How long it takes to the place turning round where it has stopped on `leg`, at `s` metres
    /// along its stretch (s): by the moves that takes there, if there are any.
    fn turned(&self, target: &Target, leg: Leg, s: f32, moving: bool) -> Option<f32> {
        if !moving {
            return None;
        }
        let (net, shape) = (&*self.net, &self.shape);
        let on = OnRoad {
            stretch: leg.stretch,
            s,
        };
        let (at, forward) = (net.point(on), net.way(leg, s));
        let pose = Pose {
            rear: at - forward * shape.middle,
            forward,
            height: net.terrain.ground(at.x, at.y, f32::INFINITY).height + 0.5,
        };
        let to = (&*self.pace, &*target.to);
        manoeuvre::plan(net, to, (&pose, shape), &[], &self.tight, None)
            .filter(|moves| !moves.runs.is_empty())
            .map(|moves| moves.time)
    }

    /// The racing line along `way` from `begin`.
    fn line(&self, target: &Target, begin: Begin, way: &Way) -> Option<(NewLine, Option<Turn>)> {
        let net = &*self.net;
        let from = begin.first + (begin.held.len() - 1) as f32 * SPACING;
        // The road's middle and its width from there on.
        let mut middle: Vec<(Vec2, f32)> = vec![(*begin.middle.last()?, *begin.widths.last()?)];
        let mut walked = from;
        let mut pieces = begin.pieces;
        let mut come = begin.pieces_come;
        for (i, (&(leg, a, b), &by)) in way.pieces.iter().zip(&way.come).enumerate() {
            let stretch = &net.graph.stretches[leg.stretch as usize];
            let length = (b - a).abs();
            match pieces.last_mut() {
                Some(last)
                    if last.leg == leg && !last.over && (last.until - walked).abs() < 0.01 =>
                {
                    last.until = walked + length;
                    if let Some(come) = come.last_mut() {
                        *come = by;
                    }
                }
                _ => {
                    pieces.push(Piece {
                        from: walked,
                        until: walked + length,
                        leg,
                        s: a,
                        over: false,
                    });
                    come.push(by);
                }
            }
            walked += length;
            let mut along = a;
            for pair in stretch.piece(a, b).windows(2) {
                along += pair[0].distance(pair[1]) * if b > a { 1.0 } else { -1.0 };
                let on = OnRoad {
                    stretch: leg.stretch,
                    s: along,
                };
                middle.push((pair[1], net.width(on)));
            }
            if let Some(&(_, k)) = way.links.iter().find(|(after, _)| *after == i) {
                let take = &net.takes[k as usize];
                let [p, q] = net.over(k);
                let length = p.distance(q);
                // (As wide as it's free, from the edge of the one road to the edge of the
                // other.)
                let edge = |(leg, s): (Leg, f32)| {
                    let stretch = leg.stretch;
                    (net.width(OnRoad { stretch, s }) / 2.0).min(length / 3.0)
                };
                let way = (q - p) / length.max(1e-3);
                let width = net.links[take.link as usize].width;
                middle.push((p + way * edge(take.from), width));
                middle.push((q - way * edge(take.to), width));
                middle.push((q, width));
                for (leg, s) in [take.from, take.to] {
                    pieces.push(Piece {
                        from: walked,
                        until: walked + length / 2.0,
                        leg,
                        s,
                        over: true,
                    });
                    come.push(by);
                    walked += length / 2.0;
                }
            }
        }
        let mut end = None;
        if way.end == End::Place {
            let to = &target.to;
            let entry = &to.entries[way.entry?];
            if entry.apron.is_empty() {
                // (Beside the road's middle, as far as there's room.)
                let (last, width) = *middle.last()?;
                let most = (width / 2.0 - self.pace.turns.half_width - 0.2).max(0.0);
                end = Some(last + (to.at - last).clamp_length_max(most));
            } else {
                middle.extend(entry.apron[1..].iter().map(|&p| (p, APRON)));
            }
        }
        // Evenly spaced on from the held points.
        middle.dedup_by(|a, b| a.0.distance(b.0) < 1e-3);
        let mut centre = begin.middle;
        let mut widths = begin.widths;
        let held = centre.len();
        let mut next = SPACING;
        let mut gone = 0.0;
        for pair in middle.windows(2) {
            let ((a, wa), (b, wb)) = (pair[0], pair[1]);
            let far = a.distance(b);
            while next <= gone + far {
                let t = (next - gone) / far;
                centre.push(a.lerp(b, t));
                widths.push(wa + (wb - wa) * t);
                next += SPACING;
            }
            gone += far;
        }
        if centre.len() < held + 2 {
            // (Hardly any road: a couple of points on, for a line at all.)
            let (last, width) = *middle.last()?;
            let way = (centre[held - 1] - centre[held - 2]).normalize_or(Vec2::X);
            while centre.len() < held + 2 {
                let on = centre[centre.len() - 1] + way * SPACING;
                centre.push(if centre.len() == held {
                    last + way * 0.5
                } else {
                    on
                });
                widths.push(width);
            }
        }
        let n = centre.len();
        // (On a bridge or under it.)
        let level = (pieces.iter().rfind(|piece| piece.from <= begin.first))
            .or(pieces.first())
            .map(|piece| {
                let along = begin.first - piece.from;
                net.height(OnRoad {
                    stretch: piece.leg.stretch,
                    s: piece.s + if piece.leg.forward { along } else { -along },
                })
            });
        let bound = Bound {
            held: &begin.held,
            end: end.filter(|_| n > held + BLEND),
            rolling: true,
            level,
        };
        let terrain = &net.terrain;
        let half_width = self.pace.turns.half_width;
        let Line {
            points,
            walls: clear,
            edges,
            ground,
            verges,
        } = racing_line(
            (&centre, &widths),
            half_width,
            false,
            terrain,
            &net.barriers,
            true,
            &bound,
        );
        let path = Path {
            looped: false,
            curvature: curvatures(&points, false),
            going: super::Going::of(&points, false, terrain),
            points,
            widths,
            clear,
            edges,
            ground,
            centre,
            verges,
            length: begin.first + (n - 1) as f32 * SPACING,
            first: begin.first,
            step: SPACING,
            rolling: true,
            level,
        };
        let path = Arc::new(path).for_car_from(held, self.pace.turns, terrain, &net.barriers);
        let heights = super::levels(&path.points, false, terrain, level);
        // (A turn it doesn't get round: the sharpest before where it leaves the room.)
        let tight = path
            .lock_leaves(
                self.pace.turns,
                self.pace.middle,
                from,
                |rear, forward, i| {
                    manoeuvre::touches(net, &self.shape, (rear, forward), heights[i])
                },
            )
            .and_then(|s| {
                (way.turns.iter())
                    .filter(|&&(_, _, at)| (at - s).abs() < TIGHT_NEAR && at < s + TIGHT_PAST)
                    .map(|&(from, to, _)| {
                        let radius = match way.link(net, (from, to)) {
                            Some(k) => {
                                let [(into, _), (out, _)] = self.pace.over(net, k);
                                into.min(out)
                            }
                            None => net.turn_radius(from, to, self.pace.turns.half_width),
                        };
                        ((from, to), radius)
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            })
            .map(|(turn, _)| turn);
        let path = with_care(path, self.pace.turns.tightest);
        let path = pushed(path, self.rubber);
        let path = against(net, path, &pieces);
        let profile = Profile::new(&path, self.pace.grip);
        let trail = Arc::new(Trail {
            pieces,
            end: way.end,
            there: match way.end {
                End::Place => Some(path.length),
                _ => way.there,
            },
            version: self.version,
            come,
        });
        let line = NewLine {
            path,
            profile,
            trail,
            from,
        };
        Some((line, tight))
    }
}

/// How wet the ground is under `car` (0 dry, 1 soaked).
pub(super) fn wet_of(car: &Car) -> f32 {
    car.climate.map_or(0.0, |climate| climate.now().1)
}

/// How well `car`'s tires grip, warm or cold and worn as they are, of what `Grip::of` reckons with (the
/// worse axle; no more than all of it).
fn rubber(car: &Car) -> f32 {
    let axle = |front: bool| {
        let tire = &car.setup.axle(front).tire;
        let corners = if front { [0, 1] } else { [2, 3] };
        let grips = corners.map(|i| tire.condition(&car.corners[i].tread));
        (grips[0] + grips[1]) / (1.0 + tire.compound.cold)
    };
    axle(true).min(axle(false)).clamp(RUBBER, 1.0)
}

/// `path` with all asked of the tires that they hold there (`PUSH`).
fn pushed(path: Arc<Path>, rubber: f32) -> Arc<Path> {
    let mut path = Arc::unwrap_or_clone(path);
    for (hold, width) in path.going.hold.iter_mut().zip(&path.widths) {
        *hold *= rubber * if *width < TRACK { PUSH.1 } else { PUSH.0 };
    }
    Arc::new(path)
}

/// `path`, no faster where it goes against a one-way road.
fn against(net: &Net, path: Arc<Path>, pieces: &[Piece]) -> Arc<Path> {
    if !pieces.iter().any(|piece| net.wrong_way(piece.leg)) {
        return path;
    }
    let mut path = Arc::unwrap_or_clone(path);
    let (first, step) = (path.first, path.step);
    for (i, most) in path.going.most.iter_mut().enumerate() {
        let s = first + i as f32 * step;
        if (pieces.iter())
            .any(|piece| net.wrong_way(piece.leg) && (piece.from..piece.until).contains(&s))
        {
            *most = most.min(super::net::AGAINST_SPEED);
        }
    }
    Arc::new(path)
}

/// `path`, with its bends between close walls taken more slowly (a gate, a bridge's railings
/// right behind a junction), and those as tight as the car turns at all (`tightest`).
fn with_care(path: Arc<Path>, tightest: f32) -> Arc<Path> {
    let n = path.points.len();
    let close = |i: usize| {
        path.clear[i].0 > -CLOSE || path.clear[i].1 < CLOSE || path.curvature[i].abs() > tightest
    };
    let near = |i: usize| i.saturating_sub(CARE)..=(i + CARE).min(n - 1);
    let most: Vec<f32> = (0..n)
        .map(|i| {
            if !near(i).any(close) {
                return f32::INFINITY;
            }
            let bend = near(i).map(|j| path.curvature[j].abs()).fold(0.0, f32::max);
            (CAREFUL / bend.max(1e-4)).sqrt()
        })
        .collect();
    if most.iter().all(|most| most.is_infinite()) {
        return path;
    }
    let mut path = Arc::unwrap_or_clone(path);
    for (going, most) in path.going.most.iter_mut().zip(most) {
        *going = going.min(most);
    }
    Arc::new(path)
}

#[cfg(test)]
pub(super) mod tests;
