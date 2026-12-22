//! Brakes, made of their parts. The pedal pushes on the master cylinder (`Master`), the booster
//! (`Booster`) pushes along, and the line pressure (`pressures`) presses a caliper's pistons
//! (`Caliper`), its pads (`Pads`) on the disc (`Disc`). A drum's are the same with other names:
//! its backing plate has a wheel cylinder, whose pistons press shoes into the drum.
//!
//! Of those each corner's brake (`Brake::of`) has a torque (at the pedal floored), a heat capacity
//! and cooling, a temperature its pads start to fade at, and pads that wear with the energy they
//! take (faster hot). A brake gets worse before it fails: hot, it fades; worn, its pads grip less,
//! and worn through, metal on metal, it barely stops the car. The fluid never boils (user's
//! decision).

use super::engine::AMBIENT_TEMPERATURE;
use crate::wheels::Bolts;

/// Worn past this the pads grip less, down to `WORN` just before they're through; worn
/// through, metal on metal, `THROUGH` is left.
const WEARING: f32 = 0.8;
const WORN: f32 = 0.6;
const THROUGH: f32 = 0.3;
/// The pads wear this much faster per this many kelvins over the fade temperature.
const HOT_WEAR: f32 = 100.0;

/// What the pedal floored pushes on the master cylinder's rod with (N): a firm foot's 250 N
/// through a lever of four.
const PEDAL: f32 = 1000.0;
/// What a cubic metre of a disc's iron takes a kelvin (J/K), and how much more takes heat with it:
/// the caliper, the hub and the knuckle round it (the brake has one temperature for all).
const IRON: f32 = 7200.0 * 460.0;
const SOAK: f32 = 1.35;
/// How much of its thickness is iron: a vented disc's channels, a drilled one's holes are air.
const VENTED: f32 = 0.65;
const DRILLED: f32 = 0.6;
/// What a square metre of a plain disc of its size gives off per kelvin over the air, standing and
/// more per m/s (W/K), and how much more a vented one, a drilled one and a slotted one do, and
/// a drum, whose hot side is shut in.
const COOLS: [f32; 2] = [130.0, 27.0];
const VENTED_COOLS: [f32; 2] = [1.5, 1.7];
const DRILLED_COOLS: [f32; 2] = [1.55, 1.8];
const SLOTTED_COOLS: [f32; 2] = [1.5, 1.75];
const DRUM_COOLS: [f32; 2] = [1.2, 0.7];

/// How a caliper presses.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub enum Acts {
    /// Pistons on the inside alone; the caliper slides, and pulls its outer pad on.
    Floating,
    /// Bolted fast, half of its pistons on either side.
    Fixed,
    /// A drum's backing plate: its wheel cylinder presses two shoes into the drum, whose turning
    /// pulls them on by themselves: so many times what the lining alone would hold.
    Drum { servo: f32 },
}

/// A caliper, or a drum's backing plate with its wheel cylinder.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Caliper {
    pub acts: Acts,
    /// How many pistons it has in all (a wheel cylinder's two count as one, which presses both
    /// ways), and how wide each is (mm).
    pub pistons: u8,
    pub bore: f32,
    /// The disc it's made for: its diameter and thickness (mm); a drum's inside and depth.
    pub takes: [f32; 2],
    /// How high its pads are, out from the hub (mm): they press at the disc's edge, so the disc's
    /// brake force acts half of that in from there. (A drum's shoes press on its inside.)
    pub pad: f32,
    /// How far out of the middle of the knuckle's bearing the middle of its disc runs (mm); a
    /// drum's open edge.
    pub at: f32,
    /// How much room it takes round the disc.
    pub body: Room,
    /// sRGB.
    pub color: [f32; 3],
}

/// The room a caliper takes (mm): how long it is along the disc, how far it stands out of the
/// disc's faces to the car's middle and to the wheel's spokes, and how far over the disc's edge.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Room {
    pub long: f32,
    pub inside: f32,
    pub outside: f32,
    pub over: f32,
}

impl Caliper {
    /// Whether it's a drum's.
    pub fn drum(&self) -> bool {
        matches!(self.acts, Acts::Drum { .. })
    }

    /// The area of the pistons pressing one pad (m²).
    pub fn area(&self) -> f32 {
        let pressing = match self.acts {
            Acts::Fixed => f32::from(self.pistons) / 2.0,
            _ => f32::from(self.pistons),
        };
        pressing * std::f32::consts::FRAC_PI_4 * self.bore * self.bore / 1e6
    }

    /// How far from the axle its pads pull (m).
    pub fn reach(&self) -> f32 {
        let across = match self.acts {
            Acts::Drum { .. } => self.takes[0],
            _ => self.takes[0] - self.pad,
        };
        across / 2.0 / 1000.0
    }

    /// Whether its figures are ones a caliper can have.
    pub fn fine(&self) -> bool {
        let Room {
            long,
            inside,
            outside,
            over,
        } = self.body;
        let servo = match self.acts {
            Acts::Drum { servo } => servo,
            _ => 1.0,
        };
        let pistons = (1..=12).contains(&self.pistons)
            && (self.acts != Acts::Fixed || self.pistons.is_multiple_of(2));
        pistons
            && (5.0..=100.0).contains(&self.bore)
            && rotor(self.takes)
            && (5.0..=100.0).contains(&self.pad)
            && (-100.0..=100.0).contains(&self.at)
            && [long, inside, outside, over]
                .iter()
                .all(|mm| (0.0..=300.0).contains(mm))
            && (0.5..=6.0).contains(&servo)
            && colored(self.color)
    }

    /// Whether it goes over `disc`.
    pub fn goes_over(&self, disc: &Disc) -> bool {
        self.drum() == disc.drum() && self.takes == [disc.diameter, disc.thickness]
    }
}

/// How a disc is made.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub enum Cast {
    Solid,
    /// Two faces with channels between them that draw air through.
    Vented,
    /// Vented, and drilled through or slotted besides.
    Drilled,
    Slotted,
    /// A drum, whose wall is so thick (mm).
    Drum {
        wall: f32,
    },
}

/// A brake disc, or a drum: it sits on the hub, under the wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Disc {
    pub cast: Cast,
    /// mm; a drum's inside, and how deep it is from the hub's face to its open edge.
    pub diameter: f32,
    pub thickness: f32,
    /// How far in from the hub's face a disc's middle runs (mm; a drum's nothing: it starts there).
    pub depth: f32,
    /// The hub's bolts it goes over, and its bore, which goes over the hub's centre (mm).
    pub bolts: Bolts,
    pub bore: f32,
    /// How well it cools against others of its make and size, standing and driving: its vanes,
    /// and what shields it.
    pub air: [f32; 2],
}

/// Whether a disc's or a drum's size is one (mm).
fn rotor([diameter, thickness]: [f32; 2]) -> bool {
    (100.0..=500.0).contains(&diameter) && (3.0..=120.0).contains(&thickness)
}

fn colored(color: [f32; 3]) -> bool {
    color.iter().all(|part| (0.0..=1.0).contains(part))
}

impl Disc {
    /// Whether its figures are ones a disc can have.
    pub fn fine(&self) -> bool {
        let wall = match self.cast {
            Cast::Drum { wall } => (2.0..=40.0).contains(&wall),
            _ => true,
        };
        wall && rotor([self.diameter, self.thickness])
            && (0.0..=120.0).contains(&self.depth)
            && (20.0..=200.0).contains(&self.bore)
            && self.air.iter().all(|more| (0.1..=10.0).contains(more))
    }

    pub fn drum(&self) -> bool {
        matches!(self.cast, Cast::Drum { .. })
    }

    /// Whether it goes over a hub's centre of `bore` (tenths of a mm).
    pub fn goes_on(&self, bore: u16) -> bool {
        self.bore * 10.0 > f32::from(bore) - 0.5
    }

    /// Its size as it's written.
    pub fn label(&self) -> String {
        size_label([self.diameter, self.thickness])
    }

    /// What it's called: how it's made.
    pub fn make(&self) -> &'static str {
        match self.cast {
            Cast::Solid => "solid",
            Cast::Vented => "vented",
            Cast::Drilled => "vented and drilled",
            Cast::Slotted => "vented and slotted",
            Cast::Drum { .. } => "drum",
        }
    }

    /// Heat capacity (J/K; to ten, which is as good as it's known).
    fn heat(&self) -> f32 {
        let [r, t] = [self.diameter / 2000.0, self.thickness / 1000.0];
        let face = std::f32::consts::PI * r * r;
        let iron = match self.cast {
            Cast::Solid => face * t,
            Cast::Vented | Cast::Slotted => face * t * VENTED,
            Cast::Drilled => face * t * DRILLED,
            Cast::Drum { wall } => (face + 2.0 * std::f32::consts::PI * r * t) * wall / 1000.0,
        };
        (iron * IRON * SOAK / 10.0).round() * 10.0
    }

    /// Heat it gives off per kelvin over the air, standing and more per m/s (W/K, to a tenth),
    /// with ducts blowing `more` (a share) of the air on it that driving does.
    fn cooling(&self, more: f32) -> [f32; 2] {
        let r = self.diameter / 2000.0;
        let face = std::f32::consts::PI * r * r;
        let made = match self.cast {
            Cast::Solid => [1.0; 2],
            Cast::Vented => VENTED_COOLS,
            Cast::Drilled => DRILLED_COOLS,
            Cast::Slotted => SLOTTED_COOLS,
            Cast::Drum { .. } => DRUM_COOLS,
        };
        [0, 1].map(|n| {
            let ducts = [1.0, 1.0 + more][n];
            (face * COOLS[n] * made[n] * self.air[n] * ducts * 10.0).round() / 10.0
        })
    }
}

/// "262 × 19.2 mm".
pub fn size_label([diameter, thickness]: [f32; 2]) -> String {
    format!("{diameter} × {thickness} mm")
}

/// A caliper's pads, the pair (a drum's shoes): what they grip like, and how much they take.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Pads {
    /// Their friction on iron, up to the temperature they start to fade at (K); so many kelvins
    /// over that they've lost the most they lose, and that share of it is left.
    pub friction: f32,
    pub fade: f32,
    pub span: f32,
    pub left: f32,
    /// Energy they take until they're worn through (MJ).
    pub life: f32,
}

impl Pads {
    /// Whether their figures are ones pads can have.
    pub fn fine(&self) -> bool {
        (0.05..=1.5).contains(&self.friction)
            && (300.0..=2000.0).contains(&self.fade)
            && (1.0..=2000.0).contains(&self.span)
            && (0.0..=1.0).contains(&self.left)
            && (1.0..=1e5).contains(&self.life)
    }
}

/// A master cylinder.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Master {
    /// mm.
    pub bore: f32,
    /// The share of the pressure it lets through to the rear brakes: the valve built into it for
    /// the car it's made for.
    pub rear: f32,
}

impl Master {
    /// Whether its figures are ones a master cylinder can have.
    pub fn fine(&self) -> bool {
        (8.0..=60.0).contains(&self.bore) && (0.05..=1.0).contains(&self.rear)
    }
}

/// A brake booster: so many times the foot's push, and the room it takes: its diameter and how
/// far it stands out of the wall it's on (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Booster {
    pub gain: f32,
    pub diameter: f32,
    pub depth: f32,
}

impl Booster {
    /// Whether its figures are ones a booster can have.
    pub fn fine(&self) -> bool {
        (1.0..=10.0).contains(&self.gain)
            && (50.0..=400.0).contains(&self.diameter)
            && (20.0..=400.0).contains(&self.depth)
    }
}

/// The line pressure at the front and the rear brakes (Pa) with the pedal floored: nothing without
/// a master cylinder, the foot's alone without a booster.
pub fn pressures(master: Option<Master>, booster: Option<Booster>) -> [f32; 2] {
    let Some(master) = master else {
        return [0.0; 2];
    };
    let push = PEDAL * booster.map_or(1.0, |booster| booster.gain);
    let front = push / (std::f32::consts::FRAC_PI_4 * master.bore * master.bore / 1e6);
    [front, front * master.rear]
}

/// What a corner's brake does, whole: what its parts come to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brake {
    /// Torque at the wheel with the pedal floored (N·m).
    pub torque: f32,
    /// Heat capacity of the disc or drum (J/K).
    pub heat: f32,
    /// Heat it gives off per kelvin over the air, standing and more per m/s (W/K).
    pub cooling: [f32; 2],
    /// Temperature the pads start to fade at (K), how far over it they've lost the most they
    /// lose, and what's left then (a share of its torque).
    pub fade: f32,
    pub span: f32,
    pub left: f32,
    /// Energy the pads take until they're worn through (MJ).
    pub life: f32,
}

impl Brake {
    /// What `caliper` with `pads` on `disc` does at the line's `pressure` (Pa), ducts blowing
    /// `more` air on it. Its figures are to the newton metre, as good as they're known.
    pub fn of(caliper: &Caliper, disc: &Disc, pads: &Pads, pressure: f32, more: f32) -> Self {
        let servo = match caliper.acts {
            Acts::Drum { servo } => servo,
            _ => 1.0,
        };
        // (Two pads press, each with the pistons' force.)
        let held = 2.0 * pressure * caliper.area() * pads.friction * servo;
        Self {
            torque: (held * caliper.reach()).round(),
            heat: disc.heat(),
            cooling: disc.cooling(more),
            fade: pads.fade,
            span: pads.span,
            left: pads.left,
            life: pads.life,
        }
    }
}

/// A brake as it's used: hot or cold, its pads worn or new.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrakeState {
    pub temperature: f32,
    /// 0 new, 1 worn through.
    pub wear: f32,
    /// What the pads hold the wheel back with this step (N·m), for the heat.
    pub torque: f32,
}

impl Default for BrakeState {
    fn default() -> Self {
        Self {
            temperature: AMBIENT_TEMPERATURE,
            wear: 0.0,
            torque: 0.0,
        }
    }
}

impl BrakeState {
    /// The share of its torque the brake gives as it is: less hot (fading), less worn.
    pub fn grip(&self, brake: &Brake) -> f32 {
        let over = ((self.temperature - brake.fade) / brake.span).clamp(0.0, 1.0);
        let fade = 1.0 - (1.0 - brake.left) * over;
        let pads = if self.wear >= 1.0 {
            THROUGH
        } else if self.wear > WEARING {
            1.0 - (1.0 - WORN) * (self.wear - WEARING) / (1.0 - WEARING)
        } else {
            1.0
        };
        fade * pads
    }

    /// Advances by `dt` with the wheel turning at `omega` (rad/s) and the car moving at
    /// `speed` (m/s, for the cooling) through air at `air` (K): the pads' work heats the
    /// disc and wears them.
    pub fn step(&mut self, brake: &Brake, omega: f32, speed: f32, air: f32, dt: f32) {
        let power = self.torque.abs() * omega.abs();
        let cooling =
            (brake.cooling[0] + brake.cooling[1] * speed.abs()) * (self.temperature - air);
        self.temperature += (power - cooling) * dt / brake.heat;
        let hot = 1.0 + ((self.temperature - brake.fade) / HOT_WEAR).max(0.0);
        self.wear = (self.wear + power * dt * hot / (brake.life * 1e6)).min(1.0);
    }
}

crate::snapshot::snapshot!(BrakeState {
    temperature,
    wear,
    torque
});

#[cfg(test)]
mod tests {
    use super::*;

    fn brake() -> Brake {
        Brake {
            torque: 1000.0,
            heat: 3000.0,
            cooling: [10.0, 2.0],
            fade: 650.0,
            span: 200.0,
            left: 0.45,
            life: 100.0,
        }
    }

    /// A floating caliper with a 54 mm piston on a 262 mm disc.
    fn parts() -> (Caliper, Disc, Pads) {
        let caliper = Caliper {
            acts: Acts::Floating,
            pistons: 1,
            bore: 54.0,
            takes: [262.0, 20.0],
            pad: 44.0,
            at: 5.0,
            body: Room {
                long: 120.0,
                inside: 55.0,
                outside: 28.0,
                over: 20.0,
            },
            color: [0.4; 3],
        };
        let disc = Disc {
            cast: Cast::Vented,
            diameter: 262.0,
            thickness: 20.0,
            depth: 45.0,
            bolts: Bolts {
                studs: 4,
                circle: 1000,
            },
            bore: 56.1,
            air: [1.0; 2],
        };
        let pads = Pads {
            friction: 0.4,
            fade: 650.0,
            span: 200.0,
            left: 0.45,
            life: 400.0,
        };
        (caliper, disc, pads)
    }

    /// The torque is the pressure times the pistons' area, the pads' friction and how far out they
    /// press, twice; a fixed caliper's pistons press from both sides.
    #[test]
    fn the_torque_follows_from_the_parts() {
        let (caliper, disc, pads) = parts();
        let torque = |caliper: &Caliper, pads: &Pads, bar: f32| {
            Brake::of(caliper, &disc, pads, bar * 1e5, 0.0).torque
        };
        // 60 bar on 22.9 cm² is 13.7 kN on each pad, 109 mm out.
        let one = torque(&caliper, &pads, 60.0);
        assert!((one - 1198.0).abs() <= 1.0, "{one}");
        let near = |a: f32, b: f32| assert!((a - b).abs() <= 1.0, "{a} {b}");
        near(torque(&caliper, &pads, 30.0), one / 2.0);
        let grippy = Pads {
            friction: 0.6,
            ..pads
        };
        near(torque(&caliper, &grippy, 60.0), 1.5 * one);
        let fixed = |pistons| Caliper {
            acts: Acts::Fixed,
            pistons,
            ..caliper
        };
        near(torque(&fixed(2), &pads, 60.0), one);
        near(torque(&fixed(4), &pads, 60.0), 2.0 * one);
        let drum = Caliper {
            acts: Acts::Drum { servo: 1.5 },
            ..caliper
        };
        near(torque(&drum, &pads, 60.0), one * 1.5 * 262.0 / 218.0);
    }

    /// The booster pushes along, a wider master cylinder makes less pressure; without one there's
    /// none.
    #[test]
    fn the_pressure_is_the_pedals_over_the_master_cylinder() {
        let master = Master {
            bore: 22.2,
            rear: 0.7,
        };
        let booster = Booster {
            gain: 2.5,
            diameter: 200.0,
            depth: 110.0,
        };
        let [front, rear] = pressures(Some(master), Some(booster));
        assert!((front / 1e5 - 64.6).abs() < 0.1, "{front}");
        assert!((rear / front - 0.7).abs() < 1e-6);
        let [alone, _] = pressures(Some(master), None);
        assert!((alone * 2.5 / front - 1.0).abs() < 1e-6);
        let wide = Master {
            bore: 25.4,
            ..master
        };
        assert!(pressures(Some(wide), Some(booster))[0] < 0.8 * front);
        assert_eq!(pressures(None, Some(booster)), [0.0; 2]);
    }

    /// A bigger, thicker disc takes more heat; a vented one cools better than a solid one, and
    /// ducts blow only while the car moves.
    #[test]
    fn heat_and_cooling_follow_from_the_disc() {
        let (caliper, disc, pads) = parts();
        let brake = |disc: &Disc, more: f32| Brake::of(&caliper, disc, &pads, 6e6, more);
        let was = brake(&disc, 0.0);
        let big = brake(
            &Disc {
                diameter: 330.0,
                thickness: 28.0,
                ..disc
            },
            0.0,
        );
        assert!(big.heat > 2.0 * was.heat && big.cooling[1] > 1.5 * was.cooling[1]);
        let solid = brake(
            &Disc {
                cast: Cast::Solid,
                ..disc
            },
            0.0,
        );
        assert!(solid.heat > was.heat && solid.cooling[1] < 0.7 * was.cooling[1]);
        let ducted = brake(&disc, 0.5);
        assert_eq!(ducted.cooling[0], was.cooling[0]);
        assert!((ducted.cooling[1] / was.cooling[1] - 1.5).abs() < 0.05);
        assert_eq!(ducted.heat, was.heat);
    }

    #[test]
    fn a_hot_brake_fades_and_a_worn_one_grips_less() {
        let brake = brake();
        let cold = BrakeState::default();
        assert_eq!(cold.grip(&brake), 1.0);
        let hot = BrakeState {
            temperature: 800.0,
            ..cold
        };
        assert!(hot.grip(&brake) < 0.7);
        let worn = BrakeState { wear: 0.9, ..cold };
        let through = BrakeState { wear: 1.0, ..cold };
        assert!(worn.grip(&brake) < 1.0 && through.grip(&brake) < worn.grip(&brake));
    }

    #[test]
    fn braking_heats_the_disc_and_the_air_cools_it() {
        let brake = brake();
        let mut state = BrakeState {
            torque: 1000.0,
            ..Default::default()
        };
        for _ in 0..120 {
            state.step(&brake, 50.0, 15.0, AMBIENT_TEMPERATURE, 1.0 / 120.0);
        }
        let hot = state.temperature;
        assert!(hot > AMBIENT_TEMPERATURE + 10.0, "{hot} K");
        assert!(state.wear > 0.0);
        state.torque = 0.0;
        for _ in 0..1200 {
            state.step(&brake, 50.0, 15.0, AMBIENT_TEMPERATURE, 1.0 / 120.0);
        }
        assert!(state.temperature < hot);
    }
}
