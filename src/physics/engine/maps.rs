//! The engine's maps: what the cylinders do at every operating point, baked from the
//! hardware by the cycle simulation (`cycle`), and curves that are the same for every
//! engine.
//!
//! Baking takes a few seconds, so maps are kept (see `store`), each with a fingerprint of
//! the hardware and of the simulation's code.
//!
//! Only the server bakes, on threads of its own (`bakes_here`): the game uses maps shipped
//! with it, cached or sent by the server. The bake isn't built for the web at all
//! (`wasm32`), and natively a bake on any other thread is an error (`check_baker`).

use super::hardware::EngineHardware;
use super::table::{self, Table, curve};

#[cfg(any(test, server))]
mod bake;
#[cfg(any(test, server))]
pub use bake::{Bake, bakes_here};
#[cfg(test)]
pub use bake::{game_side_here, stray_bakes};

#[derive(Clone, Debug)]
pub struct EngineMaps {
    /// Volumetric efficiency per cam profile (air trapped per cycle relative to filling the
    /// displacement at intake manifold density) by rpm, intake manifold pressure, exhaust
    /// over intake pressure, intake phase and exhaust phase.
    ve: Vec<Table>,
    /// The maps by load per cam profile.
    load: Vec<LoadMaps>,
    /// Friction mean effective pressure (Pa) with the oil warm, by rpm.
    friction: Table,
}

/// How many tables `LoadMaps` has.
const LOAD_TABLES: usize = 7;

/// What the cylinders do on one cam profile (unphased) by rpm and load.
#[derive(Clone, Debug)]
struct LoadMaps {
    /// Spark advance for best torque (degrees before top dead centre) by rpm and load.
    mbt: Table,
    /// Indicated efficiency at MBT spark and λ = 1 by rpm and load.
    efficiency: Table,
    /// Spark advance where knock starts (degrees before top dead centre) by rpm and load,
    /// at the reference conditions of `knock_limit_shift`.
    knock_limit: Table,
    /// Exhaust gas temperature at MBT spark and λ = 1 (K) by rpm and load.
    exhaust_temperature: Table,
    /// How much hotter the exhaust runs per degree the spark is retarded from MBT (K), by
    /// rpm and load: the burn ends later, nearer the exhaust valve's opening.
    retard_heat: Table,
    /// Share of the fuel's energy that goes into the coolant, by rpm and load.
    heat_to_coolant: Table,
    /// Highest cylinder pressure at MBT spark (Pa) by rpm and load.
    peak_pressure: Table,
}

impl LoadMaps {
    const NAMES: [&str; LOAD_TABLES] = [
        "mbt",
        "efficiency",
        "knock_limit",
        "exhaust_temperature",
        "retard_heat",
        "heat_to_coolant",
        "peak_pressure",
    ];

    fn tables(&self) -> [&Table; LOAD_TABLES] {
        [
            &self.mbt,
            &self.efficiency,
            &self.knock_limit,
            &self.exhaust_temperature,
            &self.retard_heat,
            &self.heat_to_coolant,
            &self.peak_pressure,
        ]
    }

    fn from_tables(
        [
            mbt,
            efficiency,
            knock_limit,
            exhaust_temperature,
            retard_heat,
            heat_to_coolant,
            peak_pressure,
        ]: [Table; LOAD_TABLES],
    ) -> Self {
        Self {
            mbt,
            efficiency,
            knock_limit,
            exhaust_temperature,
            retard_heat,
            heat_to_coolant,
            peak_pressure,
        }
    }
}

impl EngineMaps {
    /// Maps with nothing in them (zero everywhere), for a car only to be looked at: its
    /// engine never runs on them.
    pub fn blank() -> Self {
        let table = |axes: usize| Table::bake(vec![vec![0.0]; axes], |_| 0.0);
        Self {
            ve: vec![table(5)],
            load: vec![LoadMaps::from_tables(std::array::from_fn(|_| table(2)))],
            friction: table(1),
        }
    }

    /// The maps as text: the hardware's fingerprint, then the tables (see
    /// `table::write_table`).
    pub fn to_text(&self, hardware: &EngineHardware) -> String {
        let mut text = format!(
            "# car-sim engine maps: {}\nfingerprint {:016x}\n",
            hardware.name,
            fingerprint(hardware)
        );
        for (i, ve) in self.ve.iter().enumerate() {
            table::write_table(&mut text, &format!("ve{i}"), ve);
        }
        for (i, load) in self.load.iter().enumerate() {
            for (name, table) in LoadMaps::NAMES.iter().zip(load.tables()) {
                table::write_table(&mut text, &format!("{name}{i}"), table);
            }
        }
        table::write_table(&mut text, "friction", &self.friction);
        text
    }

    /// Maps read from `to_text`'s text, if they're all there and for hardware with this
    /// fingerprint.
    pub fn from_text(text: &str, fingerprint: u64) -> Option<Self> {
        let mut matches = false;
        let mut tables = Vec::new();
        table::read_text(
            text,
            |key, value| {
                if key == "fingerprint" {
                    matches = u64::from_str_radix(value, 16) == Ok(fingerprint);
                }
            },
            |name, axes, values| tables.push((name.to_string(), Table::from_parts(axes, values))),
        );
        if !matches {
            return None;
        }
        let mut take = |name: &str| {
            let i = tables.iter().position(|(n, _)| n == name)?;
            tables.swap_remove(i).1
        };
        let ve: Vec<Table> = (0..).map_while(|i| take(&format!("ve{i}"))).collect();
        let mut load = Vec::new();
        for i in 0..ve.len() {
            let tables: Vec<Table> = (LoadMaps::NAMES.iter())
                .map(|name| take(&format!("{name}{i}")))
                .collect::<Option<_>>()?;
            load.push(LoadMaps::from_tables(tables.try_into().ok()?));
        }
        if ve.is_empty() {
            return None;
        }
        Some(Self {
            ve,
            load,
            friction: take("friction")?,
        })
    }

    /// The maps by load on cam profile `profile`.
    fn on(&self, profile: usize) -> &LoadMaps {
        &self.load[profile.min(self.load.len() - 1)]
    }

    pub fn ve(
        &self,
        profile: usize,
        rpm: f32,
        intake: f32,
        ratio: f32,
        intake_phase: f32,
        exhaust_phase: f32,
    ) -> f32 {
        let table = &self.ve[profile.min(self.ve.len() - 1)];
        table.get(&[rpm, intake, ratio, intake_phase, exhaust_phase])
    }

    pub fn mbt(&self, profile: usize, rpm: f32, load: f32) -> f32 {
        self.on(profile).mbt.get(&[rpm, load])
    }

    pub fn efficiency(&self, profile: usize, rpm: f32, load: f32) -> f32 {
        self.on(profile).efficiency.get(&[rpm, load])
    }

    /// Spark advance where knock starts at the reference conditions.
    pub fn knock_limit(&self, profile: usize, rpm: f32, load: f32) -> f32 {
        self.on(profile).knock_limit.get(&[rpm, load])
    }

    /// Exhaust gas temperature at MBT spark and λ = 1 (K).
    pub fn exhaust_temperature(&self, profile: usize, rpm: f32, load: f32) -> f32 {
        self.on(profile).exhaust_temperature.get(&[rpm, load])
    }

    /// Exhaust gas temperature (K) with the spark `offset` degrees from MBT and the
    /// mixture at `lambda`: the baked temperature, shifted by `exhaust_temperature_shift`
    /// with this point's own heat per degree of retard.
    pub fn burnt_temperature(
        &self,
        profile: usize,
        rpm: f32,
        load: f32,
        offset: f32,
        lambda: f32,
    ) -> f32 {
        let point = [rpm, load];
        let maps = self.on(profile);
        let retard_heat = maps.retard_heat.get(&point);
        maps.exhaust_temperature.get(&point)
            + exhaust_temperature_shift(retard_heat, offset, lambda)
    }

    pub fn heat_to_coolant(&self, profile: usize, rpm: f32, load: f32) -> f32 {
        self.on(profile).heat_to_coolant.get(&[rpm, load])
    }

    /// Highest cylinder pressure at MBT spark (Pa).
    pub fn peak_pressure(&self, profile: usize, rpm: f32, load: f32) -> f32 {
        self.on(profile).peak_pressure.get(&[rpm, load])
    }

    /// Friction mean effective pressure (Pa) at `rpm` with the oil at `oil` (K).
    pub fn friction(&self, rpm: f32, oil: f32) -> f32 {
        self.friction.get(&[rpm]) * friction_oil_factor(oil)
    }
}

/// A fingerprint of what the maps depend on: the cylinder side of the hardware (the
/// manifold's primaries and collector, not how many branches: one cylinder is simulated),
/// whether it has a turbo (for the exhaust pressures by load), and the code that bakes
/// them.
pub fn fingerprint(hardware: &EngineHardware) -> u64 {
    let h = hardware;
    let key = format!(
        "{} {} {} {} {} {:?} {} {} {} {} {} {} {} {:?} {:?} {} {:?} {:?}",
        h.cylinders,
        h.bore,
        h.stroke,
        h.rod_length,
        h.compression_ratio,
        h.cams,
        h.intake_phasing,
        h.exhaust_phasing,
        h.intake_timing,
        h.exhaust_timing,
        h.intake.runner_length,
        h.exhaust.manifold.primary_length,
        h.exhaust.manifold.primary_bore,
        h.exhaust.manifold.collector,
        h.exhaust.manifold.made,
        h.turbo.is_some(),
        h.ports,
        h.valvetrain,
    );
    // FNV-1a over the code without its tests, and without line ends so a checkout's
    // don't matter.
    let code = [
        include_str!("cycle.rs"),
        include_str!("maps.rs"),
        include_str!("maps/bake.rs"),
        include_str!("ports.rs"),
    ]
    .map(|code| code.split("#[cfg(test)]\nmod tests").next().unwrap_or(code));
    let bytes = key
        .bytes()
        .chain(code.iter().flat_map(|c| c.bytes()))
        .filter(|&b| b != b'\r');
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Shift of the knock limit (degrees) from its reference conditions: charge at 300 K,
/// coolant at 363 K, 95 octane (RON). Hot charge and hot coolant knock earlier, better
/// fuel later.
pub fn knock_limit_shift(charge: f32, coolant: f32, octane: f32) -> f32 {
    -0.08 * (charge - 300.0) - 0.1 * (coolant - 363.0) + 1.5 * (octane - 95.0)
}

/// Friction relative to warm oil: thick cold oil almost doubles it.
pub fn friction_oil_factor(oil: f32) -> f32 {
    1.0 + 0.9 * ((363.0 - oil) / 65.0).clamp(0.0, 1.0)
}

/// Fraction of the best torque at a spark advance `offset` degrees from MBT.
pub fn spark_efficiency(offset: f32) -> f32 {
    (1.0 - 4.5e-4 * offset * offset).max(0.0)
}

/// Torque relative to λ = 1 for the same air: best a little rich, misfiring far from it.
const LAMBDA: [(f32, f32); 12] = [
    (0.5, 0.0),
    (0.6, 0.8),
    (0.7, 0.95),
    (0.8, 1.02),
    (0.88, 1.04),
    (0.95, 1.025),
    (1.0, 1.0),
    (1.1, 0.93),
    (1.2, 0.86),
    (1.3, 0.78),
    (1.45, 0.55),
    (1.6, 0.0),
];

pub fn lambda_efficiency(lambda: f32) -> f32 {
    curve(&LAMBDA, lambda)
}

/// Change of exhaust temperature (K) from a spark `offset` from MBT (retarded is hotter,
/// by `retard_heat` K a degree, the baked map's) and from λ (rich is cooler, slightly lean
/// hotter).
pub fn exhaust_temperature_shift(retard_heat: f32, offset: f32, lambda: f32) -> f32 {
    retard_heat * (-offset).max(0.0) - 3.0 * offset.max(0.0) - 400.0 * (1.0 - lambda).max(0.0)
        + 300.0 * (lambda - 1.0).clamp(0.0, 0.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_for_other_hardware_are_not_taken_from_the_stock() {
        let stock = EngineHardware::default();
        let text = EngineMaps::for_hardware(&stock).to_text(&stock);
        let mut ported = stock.clone();
        ported.cams[0].lift += 0.001;
        assert!(EngineMaps::from_text(&text, fingerprint(&ported)).is_none());
        // Parts that act live don't change the maps.
        let mut freer = stock.clone();
        freer.exhaust.cat_area = None;
        assert_eq!(fingerprint(&freer), fingerprint(&stock));
    }

    #[test]
    fn cold_oil_adds_friction() {
        let maps = EngineMaps::for_hardware(&EngineHardware::default());
        let (cold, warm) = (maps.friction(3000.0, 298.0), maps.friction(3000.0, 368.0));
        assert!(cold > warm * 1.5, "{cold} vs {warm}");
    }

    #[test]
    fn spark_and_mixture_cost_torque_away_from_best() {
        assert_eq!(spark_efficiency(0.0), 1.0);
        assert!(spark_efficiency(-10.0) > 0.9 && spark_efficiency(-30.0) < 0.7);
        assert!(lambda_efficiency(0.88) > 1.0);
        assert!(lambda_efficiency(1.2) < 0.9 && lambda_efficiency(2.0) == 0.0);
        assert!(exhaust_temperature_shift(8.0, -15.0, 1.0) > 100.0);
        assert!(exhaust_temperature_shift(8.0, 0.0, 0.85) < 0.0);
        assert!(knock_limit_shift(330.0, 363.0, 95.0) < -2.0);
        assert!(knock_limit_shift(300.0, 363.0, 98.0) > 4.0);
    }

    #[test]
    fn the_stock_maps_look_like_an_engine() {
        let maps = EngineMaps::for_hardware(&EngineHardware::default());
        let ve = |rpm, intake, ratio| maps.ve(0, rpm, intake, ratio, 0.0, 0.0);
        assert!((0.85..1.05).contains(&ve(4500.0, 100e3, 1.05)));
        assert!(ve(850.0, 30e3, 3.4) < ve(850.0, 100e3, 1.05));
        let efficiency = maps.efficiency(0, 4000.0, 1.0);
        assert!((0.35..0.45).contains(&efficiency), "{efficiency}");
        assert!(maps.efficiency(0, 2000.0, 0.2) < efficiency);
        let exhaust = maps.exhaust_temperature(0, 5000.0, 1.0);
        assert!((1050.0..1350.0).contains(&exhaust), "{exhaust} K");
        let heat = maps.heat_to_coolant(0, 3000.0, 0.8);
        assert!((0.15..0.35).contains(&heat), "{heat}");
        // Full load knocks short of MBT at low rpm; the spark has room at high rpm.
        let margin = |rpm, load| maps.knock_limit(0, rpm, load) - maps.mbt(0, rpm, load);
        assert!(margin(1500.0, 0.9) < -1.0);
        assert!(margin(6500.0, 0.9) > 0.0);
        assert!(margin(3000.0, 0.4) > 0.0);
        assert!((15.0..40.0).contains(&maps.mbt(0, 4000.0, 0.9)));
    }
}
