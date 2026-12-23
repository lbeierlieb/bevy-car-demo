//! A cylinder head's ports and valves as a flow bench sees them: each valve and its port
//! a chain of restrictions in series, each an effective area, combined as
//! 1/A² = Σ 1/Aᵢ² (the pressure drops of the same flow add up):
//!
//! - the curtain between the valve and its seat, π·d·L, by a discharge coefficient that
//!   falls as the flow leaves the seat with more lift (flow-bench data: Heywood, *Internal
//!   Combustion Engine Fundamentals*, §6.3, figs. 6-11 to 6-13, after Kastner et al. and
//!   Annand and Roe);
//! - the throat under the seat, less the valve's stem;
//! - the port, its area over the square root of its loss coefficient: the bend into the
//!   valve (Idelchik, *Handbook of Hydraulic Resistance*, diagram 6-1) and the walls'
//!   friction (Darcy, the friction factor by Haaland's formula).
//!
//! The cycle simulation (`cycle.rs`) breathes through these, and the shop's flow bench
//! reads them (`bench`), so both are here, built for every target. Its text is in the
//! maps' fingerprint like `cycle.rs`'s: any change here needs the stock maps re-baked.

use crate::maths;
use std::f64::consts::PI;

use super::hardware::EngineHardware;

/// The curtain's discharge coefficient at low lift (the flow attached to the seat, about
/// 0.7 on a 45° seat) and once the flow has left the seat and runs as a free jet (from
/// about a quarter of the diameter of lift), between them a smooth step.
const CURTAIN_LOW: f64 = 0.75;
const CURTAIN_HIGH: f64 = 0.72;
const CURTAIN_LEAVES: (f64, f64) = (0.08, 0.25);
/// Per degree a seat is flatter than 45°: a 30° seat flows a little more at low lift and a
/// little less at high lift.
const SEAT_LOW: f64 = 0.004;
const SEAT_HIGH: f64 = -0.002;
/// The throat's discharge coefficient (a smooth contraction from the port).
const THROAT_CD: f64 = 0.95;
/// The Reynolds number the port's friction factor is taken at (air at about 50 m/s
/// through a 30 mm port).
const REYNOLDS: f64 = 1e5;
/// Air at 20 °C, for the bench's readings: its density (kg/m³), and the bench's
/// depression (28 inH₂O, Pa).
const BENCH_DENSITY: f64 = 1.204;
const BENCH_DEPRESSION: f64 = 6970.0;
const AMBIENT: f64 = 101_325.0;
const R: f64 = 287.0;

/// How rough a port's walls are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// As cast in sand.
    Cast,
    /// Ground smooth by a porter.
    Ported,
    Polished,
}

impl Finish {
    pub const ALL: [Finish; 3] = [Finish::Cast, Finish::Ported, Finish::Polished];

    /// Relative roughness: the walls' equivalent sand grain (about 0.1 mm as cast, 0.03
    /// ground, 6 µm polished) over a port of about 30 mm.
    fn roughness(self) -> f64 {
        match self {
            Finish::Cast => 4e-3,
            Finish::Ported => 1e-3,
            Finish::Polished => 2e-4,
        }
    }
}

/// One valve's port, its sizes relative to the valve's diameter (so a head keeps its
/// shape on another bore, as `ValveLayout`'s diameters do) or to the bore.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Port {
    /// Throat diameter over the valve's (0.85–0.90 as made, past 0.9 ported).
    pub throat: f32,
    /// The valve seat's angle (degrees; 45 usually, 30 on some intakes).
    pub seat_angle: f32,
    /// The port's cross-section over the valve head's area.
    pub area: f32,
    /// How far the port turns into the valve (degrees between the port's axis and the
    /// valve's: small for a downdraft port, large for a flat one).
    pub turn: f32,
    /// The short side's radius over the port's diameter.
    pub short_turn: f32,
    /// The valve's stem over its diameter.
    pub stem: f32,
    /// The port's length over the bore.
    pub length: f32,
    pub finish: Finish,
    /// The share of the valve's curtain flow the combustion chamber and the bore's wall
    /// take away, crowding the valve on one side (0 for valves in the open, as in a pent
    /// roof; a sixties wedge's sit deep in their chamber, close to the wall).
    pub shroud: f32,
}

impl Port {
    /// It makes sense: sizes a head could have.
    pub fn fine(&self) -> bool {
        (0.7..=0.98).contains(&self.throat)
            && (20.0..=60.0).contains(&self.seat_angle)
            && (0.3..=1.6).contains(&self.area)
            && (0.0..=120.0).contains(&self.turn)
            && (0.0..=2.0).contains(&self.short_turn)
            && (0.1..=0.35).contains(&self.stem)
            && (0.2..=3.0).contains(&self.length)
            && (0.0..=0.5).contains(&self.shroud)
            && self.stem < self.throat
    }

    /// The port's loss coefficient (pressure drop over the dynamic head in it): the bend
    /// into the valve and the walls' friction, for a valve `bore` (its bore over its
    /// diameter) times smaller than the bore.
    fn loss(&self, bore: f64) -> f64 {
        // Idelchik's bend: A1 by the angle, B1 by the centreline radius over the diameter
        // (the short side's radius plus half the port).
        let turn = f64::from(self.turn);
        let a1 = if turn <= 70.0 {
            0.9 * maths::sin(turn.to_radians())
        } else if turn >= 100.0 {
            0.7 + 0.35 * turn / 90.0
        } else {
            let (low, high) = (
                0.9 * maths::sin(70f64.to_radians()),
                0.7 + 0.35 * 100.0 / 90.0,
            );
            low + (high - low) * (turn - 70.0) / 30.0
        };
        let radius = f64::from(self.short_turn) + 0.5;
        let b1 = if radius < 1.0 {
            0.21 / maths::powf(radius, 2.5)
        } else {
            0.21 / radius.sqrt()
        };
        // Haaland's friction factor, over the port's length in its diameters.
        let roughness = self.finish.roughness();
        let f = maths::powi(
            -1.8 * maths::log10(maths::powf(roughness / 3.7, 1.11) + 6.9 / REYNOLDS),
            -2,
        );
        // The port's length in its own diameters.
        let length = f64::from(self.length) * bore / f64::from(self.area).sqrt();
        a1 * b1 + f * length
    }
}

/// A head's intake and exhaust ports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ports {
    pub intake: Port,
    pub exhaust: Port,
}

impl Ports {
    /// A modern four-valve pent roof head's, as cast: steep ports with a fair short side.
    pub const PENT_ROOF: Self = Self {
        intake: Port {
            throat: 0.87,
            seat_angle: 45.0,
            area: 0.85,
            turn: 45.0,
            short_turn: 0.35,
            stem: 0.18,
            length: 1.0,
            finish: Finish::Cast,
            shroud: 0.0,
        },
        exhaust: Port {
            throat: 0.85,
            seat_angle: 45.0,
            area: 0.8,
            turn: 40.0,
            short_turn: 0.3,
            stem: 0.2,
            length: 0.8,
            finish: Finish::Cast,
            shroud: 0.0,
        },
    };

    pub fn fine(&self) -> bool {
        self.intake.fine() && self.exhaust.fine()
    }

    /// With both valves shrouded `shroud` (see `Port::shroud`).
    pub const fn with_shroud(self, shroud: f32) -> Self {
        let mut ports = self;
        ports.intake.shroud = shroud;
        ports.exhaust.shroud = shroud;
        ports
    }
}

/// A valve with its port as the flow sees it: the curtain by the lift, the throat and
/// port fixed.
#[derive(Clone, Copy, Debug)]
pub struct ValveFlow {
    /// The valve's diameter (m) and its seat's angle (degrees).
    pub diameter: f64,
    seat_angle: f64,
    /// The share of the curtain left open by the shroud.
    open: f64,
    /// The throat's and port's restrictions: Σ 1/A² (1/m⁴).
    fixed: f64,
}

impl ValveFlow {
    /// A valve of `diameter` (m) in a bore of `bore` (m) and its port.
    pub fn new(port: &Port, diameter: f64, bore: f64) -> Self {
        let head = PI / 4.0 * diameter * diameter;
        let (throat, stem) = (f64::from(port.throat), f64::from(port.stem));
        let throat = THROAT_CD * head * (throat * throat - stem * stem);
        let port_area = f64::from(port.area) * head / port.loss(bore / diameter).sqrt();
        Self {
            diameter,
            seat_angle: f64::from(port.seat_angle),
            open: 1.0 - f64::from(port.shroud),
            fixed: 1.0 / (throat * throat) + 1.0 / (port_area * port_area),
        }
    }

    /// The curtain's discharge coefficient at `lift` (m).
    fn curtain_cd(&self, lift: f64) -> f64 {
        let (from, to) = CURTAIN_LEAVES;
        let x = ((lift / self.diameter - from) / (to - from)).clamp(0.0, 1.0);
        let left = x * x * (3.0 - 2.0 * x);
        let flatter = 45.0 - self.seat_angle;
        let low = CURTAIN_LOW * (1.0 + SEAT_LOW * flatter);
        let high = CURTAIN_HIGH * (1.0 + SEAT_HIGH * flatter);
        low + (high - low) * left
    }

    /// Effective flow area (m²) of the valve and its port at `lift` (m).
    pub fn area(&self, lift: f64) -> f64 {
        if lift <= 0.0 {
            return 0.0;
        }
        let curtain = self.open * self.curtain_cd(lift) * PI * self.diameter * lift;
        1.0 / (1.0 / (curtain * curtain) + self.fixed).sqrt()
    }
}

/// The share of full lift at `x` (−1 to 1 over the valve's opening, 0 at full lift).
pub fn lift_shape(x: f64) -> f64 {
    maths::powf((1.0 - x * x).max(0.0), 1.5)
}

/// A valve's diameter (m) on `hardware`'s bore from its share, to a ten-thousandth of the
/// bore (so 0.36 is 0.36 here, not the f32's nearest).
pub fn valve_diameter(hardware: &EngineHardware, share: f32) -> f64 {
    (f64::from(share) * 1e4).round() / 1e4 * f64::from(hardware.bore)
}

/// How big (m²) all of one cylinder's exhaust ports of `hardware` are together.
pub fn exhaust_area(hardware: &EngineHardware) -> f64 {
    let layout = hardware.valvetrain;
    let diameter = valve_diameter(hardware, layout.exhaust_diameter);
    let area = f64::from(hardware.ports.exhaust.area);
    area * f64::from(layout.exhausts()) * PI / 4.0 * diameter * diameter
}

/// What a pipe `bore` (mm) wide inside has across (m²).
pub fn pipe_area(bore: f64) -> f64 {
    // (Another order of it is another last digit, which the factory's maps would show.)
    PI * bore * (bore / 4e6)
}

/// How wide (mm) a pipe as big as all of one cylinder's exhaust ports of `hardware` is.
pub fn exhaust_bore(hardware: &EngineHardware) -> f64 {
    (exhaust_area(hardware) * (4e6 / PI)).sqrt()
}

/// One cylinder's intake valves of `hardware` and their ports (as many as it has).
pub fn intake(hardware: &EngineHardware) -> (ValveFlow, f64) {
    let layout = hardware.valvetrain;
    let diameter = valve_diameter(hardware, layout.intake_diameter);
    let valve = ValveFlow::new(&hardware.ports.intake, diameter, f64::from(hardware.bore));
    (valve, f64::from(layout.intakes()))
}

/// What one cylinder's intake ports of `hardware` flow on a flow bench with the valves
/// open `lift` × their diameter: air at 20 °C drawn through by 28 inH₂O (kg/s).
pub fn bench(hardware: &EngineHardware, lift: f64) -> f64 {
    let (valve, count) = intake(hardware);
    let area = count * valve.area(lift * valve.diameter);
    let ratio: f64 = (AMBIENT - BENCH_DEPRESSION) / AMBIENT;
    let psi = (7.0 * (maths::powf(ratio, 2.0 / 1.4) - maths::powf(ratio, 2.4 / 1.4))).sqrt();
    area * AMBIENT / (R * 293.0).sqrt() * psi
}

/// A flow (kg/s) of air at 20 °C in cubic feet a minute, as benches read.
pub fn cfm(flow: f64) -> f64 {
    flow / BENCH_DENSITY * 2118.88
}

/// The mean intake flow coefficient of `hardware` on cam profile `profile`: its intake
/// valves' mean effective area over their opening, against their heads' area.
pub fn mean_flow_coefficient(hardware: &EngineHardware, profile: usize) -> f64 {
    let (valve, _) = intake(hardware);
    let lift = f64::from(hardware.cams[profile].lift);
    let steps = 400;
    let sum: f64 = (0..steps)
        .map(|i| {
            let x = (i as f64 + 0.5) / steps as f64 * 2.0 - 1.0;
            valve.area(lift * lift_shape(x))
        })
        .sum();
    let head = PI / 4.0 * valve.diameter * valve.diameter;
    sum / steps as f64 / head
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A good four-valve head flows about half its valves' area at a third of their
    /// diameter of lift, a big-throat ported one a little more; the bends and the walls
    /// cost what they should.
    #[test]
    fn ports_flow_like_real_heads() {
        let d = 0.033;
        let coefficient = |port: &Port, lift: f64| {
            ValveFlow::new(port, d, 0.086).area(lift * d) / (PI / 4.0 * d * d)
        };
        let stock = Ports::PENT_ROOF.intake;
        let at = coefficient(&stock, 0.3);
        assert!((0.42..0.52).contains(&at), "{at}");
        let ported = Port {
            throat: 0.92,
            area: 1.0,
            short_turn: 0.5,
            finish: Finish::Polished,
            ..stock
        };
        assert!(coefficient(&ported, 0.3) > at * 1.05);
        // At low lift the curtain sets it, whatever the port.
        let low = (coefficient(&ported, 0.05) / coefficient(&stock, 0.05) - 1.0).abs();
        assert!(low < 0.02, "{low}");
        // A sharp flat turn loses more than a steep one.
        let flat = Port {
            turn: 80.0,
            short_turn: 0.15,
            ..stock
        };
        let loss = |port: &Port| port.loss(2.6);
        assert!(
            loss(&flat) > 2.0 * loss(&stock),
            "{} {}",
            loss(&flat),
            loss(&stock)
        );
        let polished = Port {
            finish: Finish::Polished,
            ..stock
        };
        assert!(loss(&polished) < loss(&stock));
    }

    /// No factory head, nor any porting on it, flows past what real heads do over a cam's
    /// opening (a mean flow coefficient of about 0.45).
    #[test]
    fn no_head_flows_more_than_real_heads() {
        use crate::physics::engine::parts::Parts;
        let catalogue = crate::catalogue::with_every_variant();
        let slot = (catalogue.slots.iter())
            .position(|s| s.name == "Porting")
            .unwrap();
        for family in &catalogue.families {
            for version in &family.versions {
                for porting in 0..catalogue.slots[slot].parts.len() {
                    let mut parts = Parts::factory(&version.code).unwrap();
                    parts.chosen[slot] = porting;
                    let hardware = parts.hardware();
                    for profile in 0..hardware.cams.len() {
                        let cf = mean_flow_coefficient(&hardware, profile);
                        assert!(
                            (0.15..=0.45).contains(&cf),
                            "{} porting {porting} cam {profile}: {cf}",
                            version.code
                        );
                    }
                }
            }
        }
    }
}
