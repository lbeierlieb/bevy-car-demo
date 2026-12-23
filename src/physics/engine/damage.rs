//! What wears and breaks in the engine. Each part has a wear from 0 (new) to 1 (failed).
//! Pistons, valves and rods wear per cylinder: a holed piston or bent valves kill the
//! cylinder, and the others run on; so does a piston seized by running past the piston
//! speed limit. A blown head gasket costs compression and heats the
//! coolant. A broken rod or a spun bearing wrecks the engine for good. A failed turbo
//! stops spinning: no boost, and its wheels are in the way.

use super::hardware::EngineHardware;
use crate::maths;

/// Most cylinders an engine can have (the per-cylinder state is a fixed array).
pub const MAX_CYLINDERS: usize = 12;
/// How hard each cylinder has it against the average (cooling, mixture and tolerances
/// differ), so they don't all fail at once.
const SPREAD: [f32; MAX_CYLINDERS] = [
    0.96, 1.03, 1.08, 0.93, 1.01, 0.97, 1.05, 0.99, 1.02, 0.95, 1.06, 0.98,
];
/// Wear per second: per degree² of spark past the knock limit at full load, and per
/// kelvin of coolant (warping the head, lifting the gasket) or oil (thinning it, wearing
/// the bearings) over its limit.
const KNOCK_WEAR: f32 = 2e-4;
const HEAT_WEAR: f32 = 2e-3;
pub const COOLANT_LIMIT: f32 = 393.0;
const OIL_LIMIT: f32 = 423.0;
/// Valve float (spring force short of the valves' inertia, relative to it) where the
/// valves start to touch the pistons, and the wear per cycle per unit of float beyond.
const VALVE_CONTACT: f32 = 0.06;
const VALVE_WEAR: f32 = 0.3;
/// Rod fatigue: below this load (relative to the breaking load) a rod lasts for ever;
/// above it, it lasts load^-ROD_FATIGUE cycles (one at the breaking load).
const ROD_ENDURANCE: f32 = 0.75;
const ROD_FATIGUE: i32 = 40;
/// Scuffing: wear per second at `SCUFF_REFERENCE` past the piston speed limit (relative to
/// it), rising with the `SCUFF_POWER` of how far past; from `SCUFF_SEIZE` past the pistons
/// seize at once. A little past lasts minutes, well past seconds.
const SCUFF_WEAR: f32 = 0.003;
const SCUFF_REFERENCE: f32 = 0.05;
const SCUFF_POWER: i32 = 4;
const SCUFF_SEIZE: f32 = 0.3;
/// Head gasket wear per cycle per unit of peak pressure over what it seals (relative).
const GASKET_WEAR: f32 = 0.02;
/// Turbo overspeed: past its limit the wheels fatigue, at `TURBO_OVERSPEED_LASTS` seconds'
/// life `TURBO_OVERSPEED_REFERENCE` over it (relative), the wear rising with the cube of
/// the overspeed (a few % over lasts many minutes, 10 % half a minute); `TURBO_BURST`
/// over, the compressor wheel bursts at once (below `TURBO_LIMIT`, the shaft's clamp).
const TURBO_OVERSPEED_REFERENCE: f32 = 0.05;
const TURBO_OVERSPEED_LASTS: f32 = 240.0;
const TURBO_BURST: f32 = 0.22;
/// Turbine heat: the housing's metal it takes for good (K, `Engine::exhaust_metal`), and
/// past it a life of `TURBINE_LASTS` seconds `TURBINE_REFERENCE` K over, the wear rising
/// with the square of the excess (50 K over lasts minutes, 150 K over half a minute).
pub const TURBINE_LIMIT: f32 = 1323.0;
const TURBINE_REFERENCE: f32 = 50.0;
const TURBINE_LASTS: f32 = 300.0;
/// Efficiency lost with the pistons and rings worn out (blow-by), and with the head
/// gasket blown (leaking compression).
const PISTON_EFFICIENCY: f32 = 0.3;
const GASKET_EFFICIENCY: f32 = 0.15;
/// Share of the fuel's energy a blown head gasket puts into the coolant (combustion gas
/// pushed into the water jacket).
const GASKET_HEAT: f32 = 0.1;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CylinderWear {
    /// Pistons and rings, from knock.
    pub piston: f32,
    /// Valves, from meeting the piston when they float.
    pub valves: f32,
    /// Connecting rod fatigue.
    pub rod: f32,
    /// Pistons and rings scuffed on the bore, from running past the piston speed limit.
    pub scuff: f32,
}

impl CylinderWear {
    /// Why this cylinder no longer fires, if it doesn't.
    pub fn failure(&self) -> Option<&'static str> {
        if self.rod >= 1.0 {
            Some("broken rod")
        } else if self.scuff >= 1.0 {
            Some("seized piston")
        } else if self.piston >= 1.0 {
            Some("holed piston")
        } else if self.valves >= 1.0 {
            Some("bent valves")
        } else {
            None
        }
    }
}

/// What the engine went through in one step, for the wear.
pub struct Strain {
    pub rpm: f32,
    /// Valve float: spring force short of the valves' inertia, relative to it.
    pub float: f32,
    /// Load on the rods relative to what breaks them, and the highest cylinder pressure
    /// relative to what the head gasket seals.
    pub rod: f32,
    pub gasket: f32,
    /// Mean piston speed relative to what the pistons take (`BottomEnd::piston_speed`).
    pub piston_speed: f32,
    /// Turbo shaft speed relative to its limit, and the turbine housing's metal (K, with
    /// the manifold's: `Engine::exhaust_metal`).
    pub turbo_speed: f32,
    pub turbine_temperature: f32,
    /// Spark advance past the knock limit (degrees) and load (air relative to filling the
    /// displacement at ambient).
    pub knock: f32,
    pub load: f32,
    /// Coolant and oil temperatures (K).
    pub coolant: f32,
    pub oil: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Damage {
    pub cylinders: [CylinderWear; MAX_CYLINDERS],
    pub head_gasket: f32,
    pub bearings: f32,
    pub turbo: f32,
    /// The hot and the cold charge pipe have come off their couplers (1; else 0).
    pub popped: [f32; 2],
}

impl Damage {
    /// Wears the parts of `hardware` by what it went through in `dt`.
    pub fn step(&mut self, hardware: &EngineHardware, strain: &Strain, dt: f32) {
        let toughness = hardware.bottom_end.piston_toughness;
        let knock = KNOCK_WEAR * maths::powi(strain.knock, 2) * strain.load / toughness;
        let cycles = strain.rpm / 120.0;
        let contact = VALVE_WEAR * (strain.float - VALVE_CONTACT).max(0.0) * cycles;
        let fatigue = if strain.rod > ROD_ENDURANCE {
            maths::powi(strain.rod, ROD_FATIGUE) * cycles
        } else {
            0.0
        };
        let over = strain.piston_speed - 1.0;
        let scuffing = if over >= SCUFF_SEIZE {
            1e9
        } else if over > 0.0 {
            SCUFF_WEAR * maths::powi(over / SCUFF_REFERENCE, SCUFF_POWER)
        } else {
            0.0
        };
        let cylinders = hardware.cylinders as usize;
        for (cylinder, spread) in self.cylinders.iter_mut().zip(SPREAD).take(cylinders) {
            // A dead cylinder's piston still goes up and down on its rod.
            cylinder.rod = (cylinder.rod + fatigue * spread * dt).min(1.0);
            if cylinder.failure().is_none() {
                cylinder.piston = (cylinder.piston + knock * spread * dt).min(1.0);
                cylinder.valves = (cylinder.valves + contact * spread * dt).min(1.0);
                cylinder.scuff = (cylinder.scuff + scuffing * spread * dt).min(1.0);
            }
        }
        let wear = |part: &mut f32, rate: f32| *part = (*part + rate * dt).min(1.0);
        wear(
            &mut self.head_gasket,
            HEAT_WEAR * (strain.coolant - COOLANT_LIMIT).max(0.0)
                + GASKET_WEAR * (strain.gasket - 1.0).max(0.0) * cycles,
        );
        wear(
            &mut self.bearings,
            HEAT_WEAR * (strain.oil - OIL_LIMIT).max(0.0),
        );
        if hardware.turbo.is_some() {
            let over = (strain.turbo_speed - 1.0).max(0.0);
            let overspeed = if over >= TURBO_BURST {
                1e9
            } else {
                maths::powi(over / TURBO_OVERSPEED_REFERENCE, 3) / TURBO_OVERSPEED_LASTS
            };
            let excess = (strain.turbine_temperature - TURBINE_LIMIT).max(0.0);
            let heat = maths::powi(excess / TURBINE_REFERENCE, 2) / TURBINE_LASTS;
            wear(&mut self.turbo, overspeed + heat);
        }
    }

    /// Share of the `cylinders` cylinders that still fire.
    pub fn firing(&self, cylinders: usize) -> f32 {
        let cylinders = cylinders.min(MAX_CYLINDERS);
        let alive = self.cylinders[..cylinders]
            .iter()
            .filter(|cylinder| cylinder.failure().is_none())
            .count();
        alive as f32 / cylinders as f32
    }

    /// The dead cylinders (that don't fire), a bit each (cylinder `i` is bit `i`).
    pub fn dead(&self) -> u16 {
        (self.cylinders.iter().enumerate())
            .filter(|(_, cylinder)| cylinder.failure().is_some())
            .fold(0, |bits, (i, _)| bits | 1 << i)
    }

    /// Broken beyond running: it won't turn over, or no cylinder fires.
    pub fn wrecked(&self, cylinders: usize) -> bool {
        let rods = self.cylinders.iter().any(|cylinder| cylinder.rod >= 1.0);
        self.bearings >= 1.0 || rods || self.firing(cylinders) == 0.0
    }

    pub fn turbo_failed(&self) -> bool {
        self.turbo >= 1.0
    }

    pub fn gasket_blown(&self) -> bool {
        self.head_gasket >= 1.0
    }

    /// Share of the indicated efficiency the firing cylinders keep.
    pub fn efficiency(&self, cylinders: usize) -> f32 {
        let firing = self.cylinders[..cylinders.min(MAX_CYLINDERS)]
            .iter()
            .filter(|cylinder| cylinder.failure().is_none());
        // Scuffed rings leak as knocked ones do.
        let (sum, count) =
            firing.fold((0.0, 0), |(sum, n), c| (sum + c.piston.max(c.scuff), n + 1));
        let piston = if count > 0 { sum / count as f32 } else { 0.0 };
        let gasket = if self.gasket_blown() {
            GASKET_EFFICIENCY
        } else {
            0.0
        };
        (1.0 - PISTON_EFFICIENCY * piston) * (1.0 - gasket)
    }

    /// Share of the fuel's energy that goes into the coolant on top of the walls' heat.
    pub fn extra_coolant_heat(&self) -> f32 {
        if self.gasket_blown() {
            GASKET_HEAT
        } else {
            0.0
        }
    }

    /// The parts by name with their wear (0..1), the worst first.
    pub fn parts(&self, cylinders: usize) -> Vec<(String, f32)> {
        let mut parts: Vec<(String, f32)> = self.cylinders[..cylinders.min(MAX_CYLINDERS)]
            .iter()
            .enumerate()
            .flat_map(|(i, c)| {
                [
                    (format!("Piston {}", i + 1), c.piston.max(c.scuff)),
                    (format!("Valves {}", i + 1), c.valves),
                    (format!("Rod {}", i + 1), c.rod),
                ]
            })
            .collect();
        parts.push(("Head gasket".to_string(), self.head_gasket));
        parts.push(("Bearings".to_string(), self.bearings));
        parts.push(("Turbo".to_string(), self.turbo));
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        parts
    }

    /// What has failed, as the driver would hear it from a mechanic.
    pub fn failures(&self, cylinders: usize) -> Vec<String> {
        let mut failures: Vec<String> = self.cylinders[..cylinders.min(MAX_CYLINDERS)]
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some(format!("cylinder {}: {}", i + 1, c.failure()?)))
            .collect();
        if self.gasket_blown() {
            failures.push("head gasket blown".to_string());
        }
        if self.bearings >= 1.0 {
            failures.push("spun bearing".to_string());
        }
        if self.turbo_failed() {
            failures.push("turbo failed".to_string());
        }
        for (popped, pipe) in self.popped.iter().zip(["hot", "cold"]) {
            if *popped > 0.0 {
                failures.push(format!("the {pipe} charge pipe has come off: no boost"));
            }
        }
        failures
    }

    /// The worst wear of any part (0..1).
    pub fn worst(&self, cylinders: usize) -> f32 {
        self.parts(cylinders).first().map_or(0.0, |part| part.1)
    }
}

crate::snapshot::snapshot!(CylinderWear {
    piston,
    valves,
    rod,
    scuff
});
crate::snapshot::snapshot!(Damage {
    cylinders,
    head_gasket,
    bearings,
    turbo,
    popped
});

#[cfg(test)]
mod tests {
    use super::*;

    fn strain(knock: f32) -> Strain {
        Strain {
            rpm: 3000.0,
            float: 0.0,
            rod: 0.5,
            gasket: 0.6,
            piston_speed: 0.8,
            turbo_speed: 0.8,
            turbine_temperature: 1100.0,
            knock,
            load: 1.0,
            coolant: 360.0,
            oil: 370.0,
        }
    }

    #[test]
    fn pistons_hole_one_by_one() {
        let mut damage = Damage::default();
        let hardware = EngineHardware::default();
        let mut first = None;
        for step in 0..100_000 {
            damage.step(&hardware, &strain(12.0), 0.01);
            let firing = damage.firing(4);
            if firing < 1.0 && first.is_none() {
                first = Some(step);
                // The hottest cylinder goes first, and the engine runs on three.
                assert_eq!(damage.cylinders[2].failure(), Some("holed piston"));
                assert_eq!(firing, 0.75);
                assert!(!damage.wrecked(4));
            }
            if damage.wrecked(4) {
                let first = first.unwrap() as f32;
                assert!(step as f32 > first * 1.1, "{first} then {step}");
                return;
            }
        }
        panic!("never wrecked");
    }

    #[test]
    fn every_cylinder_of_a_v10_wears() {
        let catalogue = crate::catalogue::builtin();
        let (f, v) = catalogue.find_engine("R80").unwrap();
        let hardware = &catalogue.families[f].versions[v].block;
        let mut damage = Damage::default();
        damage.step(hardware, &strain(12.0), 1.0);
        let worn = damage.cylinders.iter().filter(|c| c.piston > 0.0).count();
        assert_eq!(worn, 10);
        let (parts, failures) = (damage.parts(10), damage.failures(10));
        assert!(
            parts.iter().any(|(name, _)| name == "Piston 10"),
            "{parts:?}"
        );
        assert!(failures.is_empty());
    }

    #[test]
    fn floating_valves_bend_on_a_missed_shift() {
        let mut damage = Damage::default();
        let hardware = EngineHardware::default();
        // Just floating: no contact yet.
        let floating = Strain {
            rpm: 7300.0,
            float: 0.03,
            ..strain(0.0)
        };
        damage.step(&hardware, &floating, 10.0);
        assert_eq!(damage.worst(4), 0.0);
        // A fifth-to-second shift: 9000 rpm for a tenth of a second.
        let missed = Strain {
            rpm: 9000.0,
            float: 0.55,
            ..strain(0.0)
        };
        for _ in 0..12 {
            damage.step(&hardware, &missed, 0.01);
        }
        assert!(damage.firing(4) < 0.5, "{:?}", damage.cylinders);
    }

    #[test]
    fn rods_tire_and_break() {
        let hardware = EngineHardware::default();
        let at = |rpm: f32| Strain {
            rpm,
            rod: hardware.rod_load(rpm, 20e5),
            ..strain(0.0)
        };
        // Within the redline, they last; a little past the float speed, for minutes;
        // further on, seconds.
        let mut damage = Damage::default();
        damage.step(&hardware, &at(6800.0), 3600.0);
        assert_eq!(damage.worst(4), 0.0);
        damage.step(&hardware, &at(7900.0), 10.0);
        let wear = damage.worst(4);
        assert!(wear > 0.0 && wear < 0.2, "{wear}");
        damage.step(&hardware, &at(8500.0), 10.0);
        assert!(damage.wrecked(4));
        assert!(damage.failures(4)[0].ends_with("broken rod"));
        // A missed shift to 9500 rpm breaks one at once.
        let mut damage = Damage::default();
        damage.step(&hardware, &at(9500.0), 0.02);
        assert!(damage.wrecked(4));
    }

    #[test]
    fn pistons_scuff_and_seize_past_their_speed() {
        let hardware = EngineHardware::default();
        let limit = hardware.bottom_end.piston_speed;
        let at = |rpm: f32| Strain {
            rpm,
            piston_speed: hardware.piston_speed(rpm) / limit,
            ..strain(0.0)
        };
        // 25 m/s on the 86 mm stroke: 8721 rpm. Within it, an hour does nothing; 5 % past,
        // they last minutes; 15 % past, seconds.
        let mut damage = Damage::default();
        damage.step(&hardware, &at(8700.0), 3600.0);
        assert_eq!(damage.worst(4), 0.0);
        damage.step(&hardware, &at(9150.0), 10.0);
        let wear = damage.worst(4);
        assert!(wear > 0.0 && wear < 0.2, "{wear}");
        assert!(damage.efficiency(4) < 1.0);
        damage.step(&hardware, &at(10_000.0), 10.0);
        assert!(damage.wrecked(4));
        assert!(damage.failures(4)[0].ends_with("seized piston"));
        // A missed shift far past seizes them at once.
        let mut damage = Damage::default();
        damage.step(&hardware, &at(11_500.0), 0.02);
        assert_eq!(damage.cylinders[0].failure(), Some("seized piston"));
    }

    #[test]
    fn the_wear_survives_a_snapshot() {
        let mut damage = Damage::default();
        damage.cylinders[1].scuff = 0.3;
        damage.cylinders[2].piston = 0.2;
        damage.cylinders[3].rod = 0.1;
        damage.turbo = 0.4;
        let mut back = Damage::default();
        assert!(crate::snapshot::load(
            &mut back,
            &crate::snapshot::save(&damage)
        ));
        assert_eq!(back, damage);
    }

    #[test]
    fn overheating_blows_the_gasket_and_spins_a_bearing() {
        let mut damage = Damage::default();
        let hardware = EngineHardware::default();
        let hot = Strain {
            coolant: 400.0,
            oil: 440.0,
            ..strain(0.0)
        };
        for _ in 0..100 {
            damage.step(&hardware, &hot, 1.0);
        }
        assert!(damage.gasket_blown() && damage.efficiency(4) < 0.9);
        assert!(damage.extra_coolant_heat() > 0.0);
        assert!(damage.wrecked(4));
        assert_eq!(damage.failures(4), ["head gasket blown", "spun bearing"]);
    }
}
