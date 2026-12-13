//! A dual-clutch gearbox (`Automatic::dual_clutch`): the automatic's lever, controller and
//! shifts (`automatic.rs`), without a torque converter. Two wet clutches, one for the odd
//! gears and one for the even ones, the next gear preselected on the open one: a shift
//! hands the drive from one clutch to the other over the gearbox's short `shift_time`,
//! with no break in it, the engine pulled to the new gear's speed.
//!
//! Pulling away the gearbox works the clutch by the pedal: the more pedal, the higher the
//! engine speed it lets the engine reach before the clutch bites (`LAUNCH`), so it pulls
//! away gently or with the engine on its torque. Off the brake with the pedal up it
//! creeps (`CREEP`). Once the engine and the gear meet it stays shut until the gear's
//! speed falls near idle (`OPEN_RPM`).
//!
//! Launch control: standing in a forward gear with the brake and the throttle held down,
//! the engine is held at the top of `LAUNCH`, the clutch open; letting go of the brake
//! launches.
//!
//! The clutches heat up slipping and cool in the gearbox's oil (`clutch_heat`); hot, the
//! gearbox protects them, pulling away from lower down (`HOT`), and they wear faster.
//!
//! D floored shifts up near the redline as S does (a converter's D shifts early, the
//! converter's torque multiplication making up for it): its up point rises with the
//! square of the pedal (`controller`).
//!
//! M (manual) is past S on the lever: there up and down shift gears (a downshift that
//! would over-rev is refused, down in first goes back to S); it shifts down by itself only
//! where the engine would stall.

use super::*;

/// The clutch's torque with the pedal up, off the brake (N·m): the car creeps; less as
/// the engine falls under idle, gone `CREEP_SAG` (rpm) under it.
const CREEP: f32 = 25.0;
const CREEP_SAG: f32 = 150.0;
/// The engine speed the clutch lets it reach pulling away: from the first with the pedal
/// barely pressed to the second floored (rpm).
const LAUNCH: (f32, f32) = (1300.0, 4000.0);
/// How the clutch bites as the engine passes `BITE_FROM` under that speed: this much
/// more torque each rpm faster (N·m per rpm).
const BITE: f32 = 1.5;
const BITE_FROM: f32 = 400.0;
/// Slipping, the clutch passes up to this share of what the engine makes over it (and
/// `CREEP`): a little more pulls the engine down to the launch speed, never a clutch
/// dump's spike.
const MARGIN: f32 = 1.15;
/// The engine within this of the gear's speed (rpm), the clutch shuts; it opens again with
/// the gear's speed under this over idle.
const SHUT_SLIP: f32 = 40.0;
const OPEN_RPM: f32 = 150.0;
/// The pedal past this, braking and standing in a forward gear (its input shaft under
/// `STANDING` rpm): launch control.
const LAUNCH_PEDAL: f32 = 0.9;
const STANDING: f32 = 100.0;
/// The clutches' heat capacity (J/K) and how fast the oil cools them (W/K); past `HOT`
/// (K over the air) the gearbox protects them, pulling away from the bottom of `LAUNCH`,
/// and they wear faster by how hot they are over it.
const HEAT_CAPACITY: f32 = 12_000.0;
const COOLING: f32 = 120.0;
pub const HOT: f32 = 180.0;
/// While upshifting the ECU trims the spark less than an automatic's: the engine makes
/// this share of its torque.
pub(super) const UPSHIFT_TORQUE: f32 = 0.85;

impl Drivetrain {
    /// The engine speed the clutch lets the engine reach pulling away with `pedal`
    /// (rpm): lower once the clutches are hot.
    fn launch_rpm(&self, pedal: f32) -> f32 {
        if self.clutch_heat > HOT {
            return LAUNCH.0;
        }
        LAUNCH.0 + (LAUNCH.1 - LAUNCH.0) * pedal.clamp(0.0, 1.0)
    }

    /// Launch control: standing in a forward gear, braking with the throttle down.
    pub(super) fn launch_control(
        &self,
        engine: &EngineSetup,
        pedal: f32,
        braking: bool,
        wheel_omega: f32,
    ) -> bool {
        self.gear >= 1
            && braking
            && pedal > LAUNCH_PEDAL
            && engine.rpm_in(self.gear, wheel_omega).abs() < STANDING
    }

    /// The throttle with launch control holding the engine at its launch speed.
    pub(super) fn launch_throttle(&self, throttle: f32, launching: bool) -> f32 {
        if launching && self.rpm > self.launch_rpm(1.0) {
            0.0
        } else {
            throttle
        }
    }

    /// What the clutch passes at most this step (N·m) with the gear's side at `turbine`
    /// (rad/s), and whether it's shut (`lockup` 1): shut it passes all it can; pulling away
    /// it bites by the engine's speed against the launch speed for the pedal; open with the
    /// pedal up `braking`, or under launch control.
    pub(super) fn dual_clutch(
        &mut self,
        engine: &EngineSetup,
        (pedal, braking): (f32, bool),
        turbine: f32,
        wheel_omega: f32,
        launching: bool,
    ) -> f32 {
        let full = self.clutch_capacity(engine);
        let gear_rpm = turbine * RPM;
        if self.gear == 0 || launching {
            self.lockup = 0.0;
            return 0.0;
        }
        let open = gear_rpm.abs() < engine.idle_rpm() + OPEN_RPM && self.shift.is_none();
        // It shuts once the gear has come up to where the engine was let go to (pulling
        // away, the engine stays on the bite until then).
        let up = gear_rpm.abs() > self.launch_rpm(pedal) - BITE_FROM;
        if self.lockup >= 1.0 && open {
            self.lockup = 0.0;
        } else if !open && up && (self.rpm - gear_rpm.abs()).abs() < SHUT_SLIP {
            self.lockup = 1.0;
        }
        // Down a gear the new clutch slips until the blip has brought the engine up to
        // the gear's speed.
        self.matching = self.shift.is_some_and(|(gear, _)| {
            gear < self.gear && self.rpm < engine.rpm_in(gear, wheel_omega) - SHUT_SLIP
        });
        if self.matching {
            return full;
        }
        if self.lockup >= 1.0 || self.shift.is_some() {
            return full;
        }
        if braking && pedal < 0.05 {
            return 0.0;
        }
        let bite = BITE * (self.rpm - (self.launch_rpm(pedal) - BITE_FROM)).max(0.0);
        let creep =
            CREEP * ((self.rpm - engine.idle_rpm() + CREEP_SAG) / CREEP_SAG).clamp(0.0, 1.0);
        (creep + bite).min(full)
    }

    /// What the clutch passes at most (`capacity`) with the engine making `torque` (N·m):
    /// slipping (pulling away, matching a downshift's revs) no more than that and
    /// `MARGIN` of it and `CREEP`, as the gearbox's controller lets it bite; shut, all.
    pub(super) fn limit(&self, capacity: f32, torque: f32) -> f32 {
        let slipping = self.lockup < 1.0 || self.matching;
        if slipping {
            capacity.min(CREEP + MARGIN * torque.max(0.0))
        } else {
            capacity
        }
    }

    /// The clutches passing `torque` (N·m) slipping at `slip` (rad/s) for `dt`: they heat
    /// up, cool in the oil, and wear by the work (faster hot).
    pub(super) fn heat_clutches(&mut self, engine: &EngineSetup, torque: f32, slip: f32, dt: f32) {
        let work = (torque * slip).abs() * dt;
        self.clutch_heat += (work - COOLING * self.clutch_heat * dt) / HEAT_CAPACITY;
        self.clutch_heat = self.clutch_heat.max(0.0);
        let hot = 1.0 + (self.clutch_heat - HOT).max(0.0) / HOT;
        let life = CLUTCH_LIFE * engine.clutch_torque;
        self.clutch_wear = (self.clutch_wear + work * hot / life).min(1.0);
    }

    /// In M: `steps` gears up (positive) or down, refusing a downshift that would over-rev;
    /// down in first puts the lever back in S.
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
}
