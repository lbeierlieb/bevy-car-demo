//! What a car is built of, whole, as the server tells the game (`ToClient::YourCar`; only
//! the dev tool's `ToServer::PutSpec` sends one up): the chassis and what's fitted to it
//! (alignment and brakes too), the engine's parts and its ECU's tune. Both build the same
//! `CarSetup` from it, so the game simulates the car exactly as the server does. Everything is
//! checked when read: catalogue places, settings within what the shops offer, and that the
//! engine fits the car.

use crate::car::CarSetup;
use crate::chassis::{BRAKE_BALANCES, CarBuild, PRESSURES};
use crate::items::Item;
use crate::net::wire::{Reader, Wire, fields, tagged};
use crate::physics::engine::EngineBuild;
use crate::physics::engine::carburettor::Carburettor;
use crate::physics::engine::direct::RAIL_PRESSURES;
use crate::physics::engine::ecu::{
    CamControl, Ecu, EcuModel, INJECTOR_DEAD_TIMES, INJECTOR_FLOWS, Injection, MAP_SENSORS,
};
use crate::physics::engine::maps::EngineMaps;
use crate::physics::engine::parts::{Header, Parts};
use crate::physics::engine::table::Table;
use crate::physics::fuel::Grade;

/// A car as built: from it, `setup` makes the car the simulation runs. On the wire it's
/// the car's items and the tune; `build` and `parts` are what the items resolve to.
#[derive(Clone, Debug, PartialEq)]
pub struct CarSpec {
    pub car: Item,
    pub build: CarBuild,
    /// As installed in the car (`CarBuild::install`).
    pub parts: Parts,
    pub ecu: Ecu,
    /// The loose parts it carries (see `cargo`).
    pub cargo: Vec<Item>,
}

/// Slack on settings' ranges for values a slider left a hair outside them.
const SLACK: f32 = 1e-3;

/// The most values in a table read (the ECU's are a few hundred).
const MOST_VALUES: usize = 4096;

impl CarSpec {
    pub fn of(setup: &CarSetup) -> Self {
        Self {
            car: setup.car.clone(),
            build: setup.build.clone(),
            parts: setup.engine.parts.clone(),
            ecu: setup.engine.build.ecu.clone(),
            cargo: setup.cargo.clone(),
        }
    }

    /// The car's setup with its engine's `maps` (see `maps`).
    pub fn setup_with(&self, maps: EngineMaps) -> CarSetup {
        let engine = EngineBuild {
            hardware: self.parts.hardware(),
            maps,
            ecu: self.ecu.clone(),
            fuel: Grade::petrol(self.parts.octane()),
        };
        let mut setup = CarSetup::with_car(
            self.build.clone(),
            self.parts.clone(),
            engine,
            self.car.clone(),
        );
        setup.set_cargo(self.cargo.clone());
        setup
    }

    /// The engine's maps, if they come with the game (a factory engine on the cylinder
    /// side); otherwise they have to be baked (`EngineMaps::bake`, seconds). An engine
    /// that can't run (`Parts::runs`) needs none: blank maps.
    pub fn stock_maps(&self) -> Option<EngineMaps> {
        if !self.parts.runs() {
            return Some(EngineMaps::blank());
        }
        EngineMaps::stock(&self.parts.hardware())
    }

    /// The car's setup, baking its engine's maps if they don't come with the game: for
    /// tests (the game never bakes; the server bakes on threads of its own).
    #[cfg(test)]
    pub fn setup(&self) -> CarSetup {
        match self.parts.runs() {
            true => self.setup_with(EngineMaps::for_hardware(&self.parts.hardware())),
            false => self.setup_with(EngineMaps::blank()),
        }
    }
}

/// Within `range`, give or take `SLACK`.
fn within(x: f32, range: &std::ops::RangeInclusive<f32>) -> bool {
    (range.start() - SLACK..=range.end() + SLACK).contains(&x)
}

impl Wire for CarSpec {
    fn put(&self, out: &mut Vec<u8>) {
        self.car.put(out);
        self.ecu.put(out);
        self.cargo.put(out);
    }

    fn get(r: &mut Reader) -> Option<Self> {
        let catalogue = r.catalogue()?;
        // Items read only as they fit the catalogue (`Item::fine`).
        let car: Item = r.get()?;
        let ecu: Ecu = r.get()?;
        // Loose parts (no cars), all with room in the hold.
        let cargo: Vec<Item> = r.get()?;
        let loose =
            (cargo.iter()).all(|item| item.def(catalogue).kind != crate::items::Kind::Chassis);
        (loose && crate::cargo::stow(catalogue, &car, &cargo).is_ok()).then_some(())?;
        let (build, parts) = car.resolve(catalogue).ok()?;
        let settings = (0..2).all(|axle| {
            within(build.toe[axle], &build.toe_range(axle))
                && within(build.pressure[axle], &PRESSURES)
                && within(build.camber[axle], &build.camber_range(axle))
                && (build.dampers[axle].iter().flatten())
                    .all(|click| within(*click, &build.click_range(axle)))
        }) && within(build.caster, &build.caster_range())
            && within(build.brake_balance.unwrap_or(0.0), &BRAKE_BALANCES);
        // A tune is for the engine's cylinders, or it's a factory ECU's own, which runs on
        // whatever engine until it's flashed. An engine that can't run keeps whatever tune it had
        // (`fitting::Bench::finish`).
        let def = parts.ecu_def();
        let cylinders = parts.hardware().cylinders;
        let tune = !parts.runs()
            || ecu.model == def.model
                && cylinders <= def.model.cylinders
                && (ecu.cylinders == cylinders
                    || def.model.flashed
                        && (def.tune.as_ref()).is_some_and(|tune| ecu.cylinders == tune.cylinders));
        let parts_fine = within(parts.intake_timing, &(-10.0..=10.0))
            && within(parts.exhaust_timing, &(-10.0..=10.0))
            && within(parts.boost, &(0.3..=1.5));
        (settings && tune && parts_fine).then_some(Self {
            car,
            build,
            parts,
            ecu,
            cargo,
        })
    }
}

impl Wire for Parts {
    fn put(&self, out: &mut Vec<u8>) {
        self.family.put(out);
        self.version.put(out);
        // As many as the catalogue has slots.
        for chosen in &self.chosen {
            chosen.put(out);
        }
        self.manifold.put(out);
        self.header.put(out);
        self.head.put(out);
        self.bore.put(out);
        self.intake_timing.put(out);
        self.exhaust_timing.put(out);
        self.boost.put(out);
        self.ecu.put(out);
        self.carburettor.knobs().put(out);
    }

    /// Their exhaust is the car's to say (`Item::resolve`).
    fn get(r: &mut Reader) -> Option<Self> {
        let catalogue = r.catalogue()?;
        let family: usize = r.get()?;
        let version: usize = r.get()?;
        let chosen = (0..catalogue.slots.len())
            .map(|_| r.get())
            .collect::<Option<_>>()?;
        let parts = Self {
            catalogue: catalogue.clone(),
            family,
            version,
            chosen,
            manifold: r.get()?,
            header: r.get()?,
            head: r.get()?,
            bore: r.get()?,
            intake_timing: r.get()?,
            exhaust_timing: r.get()?,
            boost: r.get()?,
            ecu: r.get()?,
            carburettor: Carburettor::from_knobs(r.get()?),
            exhaust: None,
            intake: None,
            cooling: None,
            fuel_pump: None,
            fitted: crate::physics::engine::parts::Fitted::Whole,
        };
        let fine = (catalogue.families.get(family)).is_some_and(|f| {
            version < f.versions.len()
                && parts.ecu < catalogue.ecus.len()
                && parts.manifold < f.manifolds.len()
                && parts.head < f.heads.len()
        }) && crate::physics::engine::parts::fits(catalogue, &parts.chosen)
            && parts.bore < crate::items::OVERSIZES.len()
            && within(parts.intake_timing, &(-10.0..=10.0))
            && within(parts.exhaust_timing, &(-10.0..=10.0))
            && within(parts.boost, &(0.3..=1.5))
            && parts.carburettor.fine();
        fine.then_some(parts)
    }
}

tagged!(Header {
    0 => Bought,
    1 => Open,
    2 => Made(manifold),
});

fields!(EcuModel {
    cylinders,
    switching,
    phasers,
    wideband,
    flashed,
    carburettor,
    knock,
    egt,
    boost,
    pressure,
    revs,
    logging,
    injection,
    flex,
    launch,
    flat_shift,
} check |model| {
    let most = crate::physics::engine::damage::MAX_CYLINDERS as u32;
    (1..=most).contains(&model.cylinders)
});
tagged!(Injection {
    0 => Port,
    1 => Direct,
    2 => Both,
});

fields!(Ecu {
    model,
    displacement,
    cylinders,
    ve,
    lambda,
    spark,
    idle_rpm,
    rev_limit,
    limiter_cut,
    limiter_fuel,
    trim_limit,
    cams,
    injectors,
    sensor,
    knock,
    egt,
    boost,
    direct,
    flex,
    intake,
} check |ecu| {
    // The tables' axes are rpm and pressure, so more than two is nonsense.
    let tables = [
        &ecu.ve,
        &ecu.lambda,
        &ecu.spark,
        &ecu.cams.intake_phase,
        &ecu.cams.exhaust_phase,
        &ecu.cams.ve,
        &ecu.cams.lambda,
        &ecu.cams.spark,
        &ecu.boost.target,
        &ecu.direct.share,
        &ecu.flex.spark,
    ];
    tables.iter().all(|table| table.axes().len() <= 2)
        && ecu.displacement > 0.0
        && (0.0..=0.5).contains(&ecu.trim_limit)
        && ecu.idle_rpm > 0.0
        && ecu.rev_limit > ecu.idle_rpm
        && INJECTOR_FLOWS.contains(&ecu.injectors.flow)
        && INJECTOR_DEAD_TIMES.contains(&ecu.injectors.dead)
        && MAP_SENSORS.contains(&ecu.sensor)
        && INJECTOR_FLOWS.contains(&ecu.direct.injectors.flow)
        && INJECTOR_DEAD_TIMES.contains(&ecu.direct.injectors.dead)
        && RAIL_PRESSURES.contains(&ecu.direct.rail)
        && (0.0..=1.0).contains(&ecu.flex.ethanol)
        && ecu.knock.fine()
        && ecu.intake.plenum_volume > 0.0
});
fields!(CamControl {
    switch_rpm,
    switch_map,
    intake_phase,
    exhaust_phase,
    ve,
    lambda,
    spark,
});

impl Wire for Table {
    fn put(&self, out: &mut Vec<u8>) {
        (self.axes().len() as u8).put(out);
        for axis in self.axes() {
            axis.put(out);
        }
        self.values().to_vec().put(out);
    }

    fn get(r: &mut Reader) -> Option<Self> {
        let count = r.get::<u8>()?;
        let axes: Vec<Vec<f32>> = (0..count).map(|_| r.get()).collect::<Option<_>>()?;
        let values: Vec<f32> = r.get()?;
        if values.len() > MOST_VALUES {
            return None;
        }
        Table::from_parts(axes, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::wire::encode;

    /// Reads a message with cars of the built-in catalogue.
    fn decode<T: Wire>(bytes: &[u8]) -> Option<T> {
        crate::net::wire::decode_with(bytes, Some(&crate::catalogue::builtin()))
    }
    use crate::snapshot::save;
    use crate::terrain::Terrain;

    #[test]
    fn every_factory_car_reads_back_as_the_same_car() {
        let terrain = Terrain::flat();
        for (chassis, model) in crate::catalogue::builtin().chassis.iter().enumerate() {
            for option in 0..model.engines.len() {
                let setup = CarSetup::factory(chassis, option);
                let spec = CarSpec::of(&setup);
                let read: CarSpec = decode(&encode(&spec)).expect("reads back");
                let again = read.stock_maps().map(|maps| read.setup_with(maps));
                let again = again.expect("a factory engine's maps come with the game");
                // Driven alike, they stay alike to the bit.
                let mut cars = [setup, again]
                    .map(|setup| crate::car::Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0));
                for car in &mut cars {
                    car.drivetrain.automatic = true;
                    for _ in 0..240 {
                        car.controls.throttle = 1.0;
                        crate::sim::step_car(car, &terrain, 1.0 / 120.0);
                    }
                }
                assert_eq!(
                    save(&cars[0]),
                    save(&cars[1]),
                    "chassis {chassis}, option {option}"
                );
            }
        }
    }

    /// The chassis' last fitted part (its horn).
    fn last_fitted(spec: &mut CarSpec) -> &mut crate::items::Item {
        (spec.car.slots.iter_mut().rev())
            .find_map(Option::as_mut)
            .unwrap()
    }

    #[test]
    fn a_spec_out_of_range_is_refused() {
        // A knob past its range, a part that isn't in the catalogue, a part in a slot of
        // another kind.
        let mut spec = CarSpec::of(&CarSetup::default());
        let catalogue = spec.build.catalogue.clone();
        let upright = crate::fitting::path_of(&catalogue, &spec.car, crate::items::Kind::Knuckle);
        let upright = crate::fitting::item_mut(&mut spec.car, &upright.unwrap()).unwrap();
        upright.knobs[1] = 5.0;
        assert!(decode::<CarSpec>(&encode(&spec)).is_none());
        let defs = CarSetup::default().build.catalogue.defs.len();
        let mut spec = CarSpec::of(&CarSetup::default());
        last_fitted(&mut spec).def = defs;
        assert!(decode::<CarSpec>(&encode(&spec)).is_none());
        let mut spec = CarSpec::of(&CarSetup::default());
        let seat = spec
            .car
            .all()
            .iter()
            .find(|i| i.slots.is_empty())
            .unwrap()
            .def;
        last_fitted(&mut spec).def = seat;
        assert!(decode::<CarSpec>(&encode(&spec)).is_none());
        let mut spec = CarSpec::of(&CarSetup::default());
        // (A slot left empty only keeps the car from running: no ECU.)
        let catalogue = CarSetup::default().build.catalogue;
        let ecu = (spec.car.def(&catalogue).slots.iter())
            .position(|slot| slot.kind == crate::items::Kind::Ecu)
            .unwrap();
        spec.car.slots[ecu] = None;
        let read = decode::<CarSpec>(&encode(&spec)).unwrap();
        assert!(!read.parts.runs());
        let mut spec = CarSpec::of(&CarSetup::default());
        spec.ecu.cylinders += 1;
        assert!(decode::<CarSpec>(&encode(&spec)).is_none());
        // More in the trunk than there's room for, or a car in it.
        let mut spec = CarSpec::of(&CarSetup::default());
        let wheel = spec
            .car
            .find(&spec.build.catalogue, crate::items::Kind::Wheel)
            .unwrap()
            .clone();
        spec.cargo = vec![wheel.clone()];
        assert_eq!(decode::<CarSpec>(&encode(&spec)), Some(spec.clone()));
        spec.cargo = vec![wheel.clone(), wheel];
        assert!(decode::<CarSpec>(&encode(&spec)).is_none());
        spec.cargo = vec![spec.car.clone()];
        assert!(decode::<CarSpec>(&encode(&spec)).is_none());
    }

    #[test]
    fn what_a_car_carries_weighs() {
        let setup = CarSetup::default();
        let mut spec = CarSpec::of(&setup);
        let wheel = spec
            .car
            .find(&spec.build.catalogue, crate::items::Kind::Wheel)
            .unwrap()
            .clone();
        spec.cargo = vec![wheel];
        let laden = spec.setup_with(setup.engine.build.maps.clone());
        let terrain = Terrain::flat();
        let [empty, laden] =
            [setup, laden].map(|setup| crate::car::Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0));
        // (A 14" steel rim and its tire, as heavy as on the car.)
        let wheel = laden.setup.build.wheels[0];
        let wheel = laden.setup.build.catalogue.wheel_mass(&wheel);
        assert!((laden.body.mass - empty.body.mass - wheel).abs() < 1e-3);
        assert!((12.0..16.0).contains(&wheel), "{wheel} kg");
        // In the trunk, behind the centre of mass.
        assert!(laden.body.center.z > empty.body.center.z);
    }
}
