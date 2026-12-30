//! An automatic gearbox: a torque converter between the engine and the gears, a lock-up
//! clutch across it, gears shifted clutch to clutch without a break in the drive, and a
//! lever with P, R, N, D, S and M that the shift controls move. The lever, the controller
//! and M are a dual-clutch gearbox's too (`dual_clutch.rs`), at the same shift points.
//!
//! The converter's impeller loads the engine by (engine rpm / capacity)² while the turbine
//! (turned by the wheels through the gear) is well behind it, less as it catches up, and
//! nothing at the same speed; the turbine gets that times the torque multiplication. The
//! engine's speed is updated implicitly against the impeller (the converter is stiff near
//! the coupling point), and so is the turbine side at the wheels (`WheelDrive::damping`,
//! the torque's fall per rad/s the wheels turn faster, which `Corner::step` takes implicitly).
//! It has no state of its own: the turbine turns with the wheels.
//!
//! The gearbox's controller picks the gear in D and S by the turbine's speed in each gear
//! (the driven wheels' speed times the ratio) and the pedal: up where the engine passes a
//! pedal-dependent speed, as long as the next gear lands above where it would shift down
//! again (so a steady speed and pedal never make it hunt); down below that, to the
//! nearest gear that lands above it. D shifts early and calmly, kicking down past
//! `KICKDOWN`; S keeps the engine between a down and an up point that rise with the
//! pedal, holding its gear for a while after a lift (`LIFT_HOLD`).
//!
//! In M the driver picks the gear with shift up and down (`manual_shift`): it holds it to
//! the limiter and shifts down by itself only where the engine would stall; down in
//! first puts the lever back in S. A converter's lock-up closes there from second gear.

use super::*;
use crate::maths;

/// The lever's positions, from the front: P, R, N, D, S and M. Shift up moves it one
/// towards M, shift down one towards P (user's decision: up is like pulling a console
/// lever back); in M they shift gears instead (`manual_shift`), down in first back to S.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selector {
    Park,
    Reverse,
    #[default]
    Neutral,
    Drive,
    Sport,
    Manual,
}

impl Selector {
    pub const ALL: [Selector; 6] = [
        Selector::Park,
        Selector::Reverse,
        Selector::Neutral,
        Selector::Drive,
        Selector::Sport,
        Selector::Manual,
    ];

    fn place(self) -> i8 {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(2) as i8
    }

    /// The letter on the lever.
    pub fn letter(self) -> char {
        match self {
            Selector::Park => 'P',
            Selector::Reverse => 'R',
            Selector::Neutral => 'N',
            Selector::Drive => 'D',
            Selector::Sport => 'S',
            Selector::Manual => 'M',
        }
    }

    /// The starter works only here (the neutral safety switch).
    pub fn starts(self) -> bool {
        matches!(self, Selector::Park | Selector::Neutral)
    }

    /// In a forward gear (in M the driver picks it, in D and S the gearbox).
    pub fn drives(self) -> bool {
        matches!(self, Selector::Drive | Selector::Sport | Selector::Manual)
    }
}

impl crate::snapshot::Snapshot for Selector {
    fn save(&self, out: &mut Vec<u8>) {
        use crate::net::wire::Wire;
        (self.place() as u8).put(out);
    }
    fn load(&mut self, r: &mut crate::net::wire::Reader) -> Option<()> {
        *self = *Self::ALL.get(usize::from(r.get::<u8>()?))?;
        Some(())
    }
}

/// How the turbine turning backwards against the engine (the car coasting, the engine
/// braking) couples: this much of the forward capacity (a converter's blades are shaped
/// for the drive).
const OVERRUN: f32 = 0.5;
/// While upshifting, the ECU retards the spark so the shift doesn't jerk: the engine
/// makes this share of its torque.
const UPSHIFT_TORQUE: f32 = 0.6;
/// Time the lock-up clutch takes to close (s) and to open.
const LOCKUP_CLOSE: f32 = 0.6;
const LOCKUP_OPEN: f32 = 0.1;
/// The lock-up clutch locks once the engine is within this of the turbine (rpm).
const LOCKUP_SLIP: f32 = 30.0;
/// The lock-up closes only with the turbine above this (rpm), in D from third gear, in S
/// from fourth, under this much pedal held steady (not moving faster than `STEADY` a
/// second).
const LOCKUP_RPM: f32 = 1200.0;
const LOCKUP_GEAR: [i8; 2] = [3, 4];
const LOCKUP_PEDAL: [f32; 2] = [0.6, 0.8];
const STEADY: f32 = 1.0;
/// Time a gear is held at least before the next shift (s), and the pedal's rate is
/// followed with (s).
const DWELL: f32 = 0.4;
const RATE_LAG: f32 = 0.1;
/// D's shift points, turbine rpm: up from `D_UP.0` with the pedal barely pressed to
/// `D_UP.1` floored; down below `D_DOWN.0` to `D_DOWN.1` floored. Kickdown past
/// `KICKDOWN` pedal, as far as keeps the turbine under `D_KICK`.
const D_UP: (f32, f32) = (1400.0, 3200.0);
const D_DOWN: (f32, f32) = (1000.0, 1300.0);
const KICKDOWN: f32 = 0.9;
/// The pedal must come back this far under `KICKDOWN` before it kicks down again.
const KICK_BACK: f32 = 0.1;
/// Under this pedal D cruises: up as many gears at once as land above the down point.
const CRUISE: f32 = 0.3;
const D_KICK: f32 = 3000.0;
/// S's: up from `S_UP` with the pedal barely pressed to `S_REDLINE` under the redline
/// floored; down below `S_SPAN` of the up point (at most `S_DOWN_MOST` of the redline)
/// for what the driver asks (the pedal, plus `RATE_GAIN` of its rate a second pressing it
/// further), into the lowest gear that keeps under `S_POWER.0` to `S_POWER.1` under the
/// redline and `S_ROOM` under the up point for the pedal (`sport_points`). So S keeps the
/// engine between its down and up points for the pedal: pressed again after a lift has
/// taken it up the gears, it always comes down, and not so far that it shifts straight
/// back up.
const S_UP: f32 = 2500.0;
const S_REDLINE: f32 = 300.0;
const S_SPAN: f32 = 0.6;
const S_DOWN_MOST: f32 = 0.5;
const S_ROOM: f32 = 400.0;
const RATE_GAIN: f32 = 0.25;
const S_POWER: (f32, f32) = (2500.0, 600.0);
/// S holds its gear this long after a lift (s): lifting faster than `LIFT_RATE` a
/// second. Braking (over `BRAKING`), it shifts down for engine braking while the lower
/// gear stays under `S_BRAKE_DOWN` of the redline.
const LIFT_HOLD: f32 = 3.0;
const LIFT_RATE: f32 = 1.5;
pub const BRAKING: f32 = 0.1;
const S_BRAKE_DOWN: f32 = 0.6;
/// An upshift must land this far above the gear's down shift point (rpm), a downshift
/// at least `DOWN_LANDING` above it.
const UP_LANDING: f32 = 250.0;
const DOWN_LANDING: f32 = 150.0;
/// Put into D or S at a speed, it takes the highest gear with the turbine above this.
const ENGAGE_RPM: f32 = 1200.0;

/// S's down and up points with the pedal at `pedal` (rpm: the turbine's under the first it
/// shifts down, past the second up).
pub fn sport_points(engine: &EngineSetup, pedal: f32) -> (f32, f32) {
    let redline = engine.redline_rpm();
    let up = S_UP + (redline - S_REDLINE - S_UP) * pedal.clamp(0.0, 1.0);
    ((S_SPAN * up).min(S_DOWN_MOST * redline), up)
}

/// The torque converter with the engine at `we` and the turbine at `wt` (rad/s): the
/// torque the impeller takes from the engine and the torque the turbine gives the gear
/// (N·m; both negative with the turbine driving the engine).
pub fn converter(a: &Automatic, we: f32, wt: f32) -> (f32, f32) {
    let share = |ratio: f32| {
        if ratio < a.coupling {
            1.0
        } else {
            ((1.0 - ratio) / (1.0 - a.coupling)).max(0.0)
        }
    };
    if wt <= we {
        // The turbine standing or turning backwards counts as stalled.
        let ratio = if we > 0.0 { (wt / we).max(0.0) } else { 1.0 };
        let impeller = maths::powi(we * RPM / a.capacity, 2) * share(ratio);
        let multiplied = if ratio < a.coupling {
            a.stall_ratio - (a.stall_ratio - 1.0) * ratio / a.coupling
        } else {
            1.0
        };
        (impeller, impeller * multiplied)
    } else {
        let ratio = (we / wt).max(0.0);
        let back = OVERRUN * maths::powi(wt * RPM / a.capacity, 2) * share(ratio);
        (-back, -back)
    }
}

impl Drivetrain {
    /// The lever's position (an automatic's; N with a manual gearbox).
    pub fn selector(&self) -> Selector {
        self.selector
    }

    /// The gear as the driver is shown it: R, N or the gear (the one being shifted into);
    /// an automatic's lever and its gear in D and S (P, R, N, D4, S3).
    pub fn gear_label(&self, engine: &EngineSetup) -> String {
        let gear = self.selected_gear();
        if engine.automatic.is_some() {
            let letter = self.selector.letter();
            return match self.selector.drives() {
                true => format!("{letter}{}", gear.max(1)),
                false => letter.to_string(),
            };
        }
        match gear {
            -1 => "R".to_string(),
            0 => "N".to_string(),
            g => g.to_string(),
        }
    }

    /// In reverse: a manual's gear −1 (or shifting into it), an automatic's lever in R.
    pub fn reversing(&self) -> bool {
        self.selected_gear() < 0 || self.selector == Selector::Reverse
    }

    /// In P: the output shaft is locked.
    pub fn in_park(&self) -> bool {
        self.selector == Selector::Park
    }

    /// The shift presses (positive up) that put the gearbox into forward drive (`gear`
    /// 1: first, or D) or reverse (-1).
    pub fn presses_to(&self, engine: &EngineSetup, gear: i8) -> i8 {
        if engine.automatic.is_none() {
            return gear - self.selected_gear();
        }
        let want = if gear < 0 {
            Selector::Reverse
        } else {
            Selector::Drive
        };
        if gear > 0 && self.selector.drives() {
            0
        } else {
            want.place() - self.selector.place()
        }
    }

    /// The shift presses (positive up) that put the gearbox into forward drive to race:
    /// a dual-clutch gearbox's lever in S, as a driver racing one would; anything else as
    /// `presses_to` first gear.
    pub fn presses_to_race(&self, engine: &EngineSetup) -> i8 {
        match engine.automatic {
            Some(automatic) if automatic.dual_clutch && self.selector != Selector::Manual => {
                Selector::Sport.place() - self.selector.place()
            }
            _ => self.presses_to(engine, 1),
        }
    }

    /// The shift presses that put an automatic where its starter turns: N, unless it's in
    /// P or N already (none for a manual).
    pub fn presses_to_start(&self, engine: &EngineSetup) -> i8 {
        if engine.automatic.is_none() || self.selector.starts() {
            return 0;
        }
        Selector::Neutral.place() - self.selector.place()
    }

    /// The lever moved `steps` (positive: shift up, towards D and S) one position at a time, the
    /// car at `speed` (m/s, forward) with the driven wheels at `wheel_omega`. P only goes
    /// in (nearly) standing, R not while rolling forward; a refused move stops the lever
    /// where it is. Says whether one was refused.
    pub fn move_lever(
        &mut self,
        engine: &EngineSetup,
        steps: i8,
        speed: f32,
        wheel_omega: f32,
    ) -> bool {
        let last = Selector::ALL.len() as i8 - 1;
        for _ in 0..steps.unsigned_abs() {
            let place = (self.selector.place() + steps.signum()).clamp(0, last);
            let next = Selector::ALL[place as usize];
            let refused = match next {
                Selector::Park => speed.abs() >= REVERSE_SPEED,
                Selector::Reverse => speed >= REVERSE_SPEED,
                _ => false,
            };
            if refused {
                return true;
            }
            self.select(engine, next, wheel_omega);
        }
        false
    }

    /// The gear D kicks down to if the driver floors it now with the driven wheels at
    /// `wheel_omega`, and the most gas that doesn't. `None` where it doesn't kick down.
    pub fn kickdown(&self, engine: &EngineSetup, wheel_omega: f32) -> Option<(i8, f32)> {
        let kicks = self.selector == Selector::Drive && !self.held && !self.kicked;
        (1..self.gear)
            .find(|&g| kicks && engine.rpm_in(g, wheel_omega) <= D_KICK)
            .map(|gear| (gear, KICKDOWN))
    }

    /// The lever into `selector`: P and N out of gear, R into reverse, D or S into the
    /// gear for the speed (keeping the one it's in, between them).
    pub(super) fn select(&mut self, engine: &EngineSetup, selector: Selector, wheel_omega: f32) {
        if selector == self.selector && !self.held {
            return;
        }
        self.selector = selector;
        self.held = false;
        let gear = match selector {
            Selector::Park | Selector::Neutral => 0,
            Selector::Reverse => -1,
            Selector::Drive | Selector::Sport | Selector::Manual if self.gear >= 1 => return,
            Selector::Drive | Selector::Sport | Selector::Manual => (1..=engine.top_gear())
                .rev()
                .find(|&g| engine.rpm_in(g, wheel_omega) >= ENGAGE_RPM)
                .unwrap_or(1),
        };
        self.engage(gear);
    }

    /// Into `gear` at once from the lever, its clutch closing over the shift time.
    fn engage(&mut self, gear: i8) {
        if gear != self.gear {
            self.gear = gear;
            self.engaged = 0.0;
        }
        self.shift = None;
        self.in_gear = 0.0;
        self.locked = false;
        self.lockup = 0.0;
    }

    /// A gear chosen by the game (the dyno, tests): `gear` -1 is R, 0 N, a forward gear
    /// is held in D, the gearbox not shifting by itself until the lever moves.
    pub(super) fn hold_gear(&mut self, engine: &EngineSetup, gear: i8) {
        let gear = gear.clamp(-1, engine.top_gear());
        match gear {
            -1 => self.select(engine, Selector::Reverse, 0.0),
            0 => self.select(engine, Selector::Neutral, 0.0),
            _ => {
                self.selector = Selector::Drive;
                self.held = true;
                if self.gear >= 1 {
                    self.powershift(engine, gear);
                } else {
                    self.engage(gear);
                }
            }
        }
    }

    /// In M: `steps` gears up (positive) or down, refusing a downshift that would over-rev;
    /// down in first puts the lever back in S. The lever moving from S into M shifts no
    /// gear.
    pub(super) fn manual_shift(&mut self, engine: &EngineSetup, steps: i8, wheel_omega: f32) {
        let gear = self.selected_gear();
        if steps < 0 && gear <= 1 {
            self.select(engine, Selector::Sport, wheel_omega);
            return;
        }
        let target = (gear + steps).clamp(1, engine.top_gear());
        let over_rev = engine.rpm_in(target, wheel_omega) > engine.redline_rpm();
        if target != gear && !(steps < 0 && over_rev) {
            self.powershift(engine, target);
        }
    }

    /// Starts a shift from one forward gear to another, blending the ratios over the
    /// shift time.
    pub(super) fn powershift(&mut self, engine: &EngineSetup, gear: i8) {
        if gear != self.selected_gear() {
            self.shift = Some((gear, engine.shift_time));
            self.locked = false;
        }
    }

    /// Advances an automatic by `dt` (see `step`): the gearbox's controller, the shift
    /// under way, the converter or the lock-up between the engine and the gear.
    pub(super) fn step_automatic(
        &mut self,
        engine: &EngineSetup,
        converter_of: Automatic,
        throttle: f32,
        wheel_omega: f32,
        grounded: bool,
        dt: f32,
    ) -> WheelDrive {
        self.clutch_pedal = None;
        let blown = self.dead(engine);
        if blown {
            self.running = false;
        }
        // The neutral safety switch: the starter turns it only in P or N.
        let cranking =
            self.starter && !self.running && self.selector.starts() && Self::crankable(engine);
        let synced = self.crank(cranking, dt);
        self.in_gear += dt;
        let pedal = self.pedal.take().unwrap_or(throttle);
        // The test drivers and the AI put it in D, once its engine can take it there.
        if self.automatic && self.running && self.selector == Selector::Neutral {
            self.select(engine, Selector::Drive, wheel_omega);
        }
        // The pedals (set before each step) go to the controller and are used up.
        let lockup = self.controller(engine, pedal, wheel_omega, grounded, dt);
        let braking = self.braking;
        self.braking = false;
        self.spinning = false;
        let mut progress = 1.0;
        if let Some((gear, left)) = &mut self.shift {
            *left -= dt;
            if *left <= 0.0 {
                self.gear = *gear;
                self.shift = None;
                self.in_gear = 0.0;
            } else {
                progress = 1.0 - *left / engine.shift_time.max(dt);
            }
        }
        self.last_gear = self.gear;
        self.engaged = (self.engaged + dt / engine.shift_time.max(dt)).min(1.0);
        let driven = self.drive(engine).is_some();
        let ratio = match self.shift {
            _ if !driven => 0.0,
            Some((gear, _)) => {
                let (from, to) = (engine.ratio(self.gear), engine.ratio(gear));
                from + (to - from) * progress
            }
            None => engine.ratio(self.gear),
        };
        let upshift = self.shift.is_some_and(|(gear, _)| gear > self.gear);
        // Down a gear, the engine is blipped up to the new gear's speed.
        let blip = match self.shift {
            Some((gear, _)) if gear < self.gear => self.blip_to(engine, gear, wheel_omega),
            _ => 0.0,
        };
        let throttle = throttle.max(blip);
        let dual = converter_of.dual_clutch;
        let turbine = wheel_omega * ratio;
        // A dual-clutch gearbox's clutch (its `lockup` says whether it's shut), launch
        // control holding the engine at its launch speed; a converter's lock-up closes
        // and opens.
        let launching = dual && self.launch_control(engine, pedal, braking, wheel_omega);
        let throttle = self.launch_throttle(throttle, launching);
        let dual_capacity = if dual {
            self.dual_clutch(engine, (pedal, braking), turbine, wheel_omega, launching)
        } else {
            self.lockup = if lockup && self.shift.is_none() && ratio != 0.0 {
                (self.lockup + dt / LOCKUP_CLOSE).min(1.0)
            } else {
                (self.lockup - dt / LOCKUP_OPEN).max(0.0)
            };
            0.0
        };
        let build = &engine.build;
        let firing = self.running || (cranking && synced && !blown);
        self.run_engine(build, throttle, firing, dt);
        let state = self.engine;
        let cut = match (upshift, dual) {
            (true, false) => UPSHIFT_TORQUE,
            (true, true) => super::dual_clutch::UPSHIFT_TORQUE,
            (false, _) => 1.0,
        };
        let engine_torque = move |rpm: f32| {
            let torque = state.torque(build, rpm);
            torque.max(0.0) * cut + torque.min(0.0) + starter_torque(cranking, rpm)
        };
        let inertia = build.hardware.inertia;
        let wheel_rpm = turbine * RPM;
        // The lock-up holds while it can pass the engine's torque.
        let capacity = match ratio == 0.0 {
            true => 0.0,
            // Slipping, the clutch passes no more than the engine makes and a little
            // (`dual_clutch::limit`).
            false if dual => self.limit(dual_capacity, engine_torque(self.rpm)) * self.engaged,
            false => converter_of.lockup * self.lockup * self.engaged,
        };
        let holds = engine_torque(wheel_rpm).abs() <= capacity;
        if ratio == 0.0 || self.lockup < 1.0 || !holds {
            self.locked = false;
        } else if (self.rpm - wheel_rpm).abs() < LOCKUP_SLIP {
            self.locked = true;
        }
        let (drive, input) = if self.locked {
            self.rpm = wheel_rpm;
            if dual {
                self.heat_clutches(engine, 0.0, 0.0, dt);
            }
            let torque = engine_torque(self.rpm);
            let drive = WheelDrive {
                torque: torque * ratio,
                inertia: inertia * ratio * ratio,
                damping: 0.0,
            };
            (drive, torque)
        } else {
            // The engine against the impeller, implicitly (stiff near the coupling point).
            let we = self.rpm / RPM;
            let engaged = self.engaged;
            let couple = |we: f32| {
                if ratio == 0.0 || dual {
                    return (0.0, 0.0);
                }
                let (impeller, turbine_torque) = converter(&converter_of, we, turbine);
                (impeller * engaged, turbine_torque * engaged)
            };
            let torque = engine_torque(self.rpm);
            let (load, _) = couple(we);
            let stiffness = (couple(we + 1.0).0 - load).max(0.0);
            let we = (we + dt * (torque - load) / (inertia + dt * stiffness)).max(0.0);
            // The lock-up slipping: as much as brings the engine to the turbine within
            // the step, up to what it holds; there, it locks.
            let clutch = ((we - turbine) * inertia / dt).clamp(-capacity, capacity);
            let we = we - clutch * dt / inertia;
            if capacity > 0.0 && clutch.abs() < capacity {
                self.locked = holds && self.lockup >= 1.0;
            }
            if dual {
                self.heat_clutches(engine, clutch, we - turbine, dt);
            }
            self.rpm = we * RPM;
            let (impeller, turbine_torque) = couple(we);
            // The turbine's torque falls as the wheels turn it faster: stiff against a
            // spinning wheel, so the wheels take that implicitly.
            let faster = if ratio == 0.0 || dual {
                0.0
            } else {
                converter(&converter_of, we, turbine + 1.0).1 * self.engaged
            };
            let drive = WheelDrive {
                torque: (turbine_torque + clutch) * ratio,
                inertia: 0.0,
                damping: (turbine_torque - faster).max(0.0) * ratio * ratio,
            };
            (drive, impeller + clutch)
        };
        // It never stalls driving: the converter lets the engine idle with the car stopped.
        self.catch(cranking && !blown);
        // The gear in wears by what goes into the gearbox over what it takes.
        if ratio != 0.0
            && let Some(wear) = (self.gear >= 1)
                .then(|| self.gear_wear.get_mut(self.gear as usize - 1))
                .flatten()
        {
            let over = input.abs() / engine.gearbox_torque - 1.0;
            if over > 0.0 {
                *wear = (*wear + over * OVERLOAD_WEAR * dt).min(1.0);
            }
        }
        self.shaft = wheel_rpm;
        drive
    }

    /// The gearbox's controller: shifts in D and S, and whether the lock-up is to close.
    fn controller(
        &mut self,
        engine: &EngineSetup,
        pedal: f32,
        wheel_omega: f32,
        grounded: bool,
        dt: f32,
    ) -> bool {
        let rate = (pedal - self.last_pedal) / dt;
        self.pedal_rate += (rate - self.pedal_rate) * (dt / RATE_LAG).min(1.0);
        self.last_pedal = pedal;
        if pedal < KICKDOWN - KICK_BACK {
            self.kicked = false;
        }
        self.lift = if self.pedal_rate < -LIFT_RATE {
            LIFT_HOLD
        } else {
            (self.lift - dt).max(0.0)
        };
        let rpm_in = |gear: i8| engine.rpm_in(gear, wheel_omega);
        if self.gear < 1 || !self.selector.drives() {
            return false;
        }
        let sport = self.selector == Selector::Sport;
        let manual = self.selector == Selector::Manual;
        let turbine = rpm_in(self.gear);
        let steady = self.pedal_rate.abs() < STEADY;
        // M locks up as S does, from second gear.
        let from = if manual {
            2
        } else {
            LOCKUP_GEAR[usize::from(sport)]
        };
        let lockup = turbine >= LOCKUP_RPM
            && self.gear >= from
            && pedal < LOCKUP_PEDAL[usize::from(sport || manual)]
            && (steady || self.lockup > 0.0);
        if self.held {
            return self.gear >= 2 && turbine >= LOCKUP_RPM;
        }
        if !grounded || self.shift.is_some() || self.in_gear < DWELL {
            return lockup;
        }
        // M: the driver's gears, down by itself only where the engine would stall.
        if manual {
            if turbine < D_DOWN.0 && self.gear > 1 {
                self.powershift(engine, self.gear - 1);
            }
            return lockup;
        }
        let redline = engine.redline_rpm();
        let top = engine.top_gear();
        let lerp = |(a, b): (f32, f32), t: f32| a + (b - a) * t.clamp(0.0, 1.0);
        let asked = (pedal + RATE_GAIN * self.pedal_rate.max(0.0)).min(1.0);
        let (up, down, asked_down) = if sport {
            let (down, up) = sport_points(engine, pedal);
            (up, down, sport_points(engine, asked).0)
        } else {
            let up = lerp(D_UP, pedal).min(redline - S_REDLINE);
            let down = lerp(D_DOWN, pedal);
            (up, down, down)
        };
        // S shifts up by the engine's speed too (it slips in the converter), so it never
        // runs into the limiter; D by the turbine's alone, so a kickdown doesn't shift
        // straight back up.
        let shift_rpm = if sport {
            self.rpm.max(turbine)
        } else {
            turbine
        };
        let flat_out = shift_rpm > redline - S_REDLINE / 2.0;
        // Spinning wheels are no speed to shift up on (in S that holds the gear in a
        // drift, the engine on the limiter, as with a manual).
        let held = self.spinning || (sport && (self.lift > 0.0 || self.braking) && !flat_out);
        // Up past the shift point, if the gear lands above where it would come back down
        // (in D cruising, as far up as that allows).
        let lands = |g: i8| rpm_in(g) >= down + UP_LANDING;
        if shift_rpm > up && self.gear < top && !held && (lands(self.gear + 1) || flat_out) {
            let mut gear = self.gear + 1;
            if !sport && pedal < CRUISE {
                while gear < top && lands(gear + 1) {
                    gear += 1;
                }
            }
            self.powershift(engine, gear);
            return false;
        }
        // Kickdown in D: as far down as keeps the engine under D's line.
        // Once for each time the pedal goes past the point.
        if !sport && pedal > KICKDOWN && !self.kicked {
            self.kicked = true;
            let gear = (1..self.gear).find(|&g| rpm_in(g) <= D_KICK);
            if let Some(gear) = gear {
                self.powershift(engine, gear);
                return false;
            }
        }
        // S asked for more: down into the gear with the most power for the speed, as far
        // as stays under the up point for the pedal as it is (or it shifts straight back
        // up once the pedal stops moving).
        if sport && turbine < asked_down {
            let most = lerp((S_POWER.0, redline - S_POWER.1), asked).min(up - S_ROOM);
            if let Some(gear) = (1..self.gear).find(|&g| rpm_in(g) <= most) {
                self.powershift(engine, gear);
                return false;
            }
        }
        // S braking: down a gear for engine braking.
        if sport && self.braking && self.gear > 1 && rpm_in(self.gear - 1) < S_BRAKE_DOWN * redline
        {
            self.powershift(engine, self.gear - 1);
            return false;
        }
        // Down below the shift point, to the nearest gear landing above it.
        if turbine < down && self.gear > 1 {
            let gear = (1..self.gear)
                .rev()
                .find(|&g| rpm_in(g) >= down + DOWN_LANDING)
                .unwrap_or(1);
            self.powershift(engine, gear);
            return false;
        }
        lockup
    }
}
