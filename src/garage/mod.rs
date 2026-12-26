//! The car dealers' showroom, the workshops of car workshops, tuning shops and tire shops,
//! and the garage park (see `shops`). The showroom has every trim as it leaves the factory,
//! in its hall (`showroom`), the car picked on a turntable; the workshops fit parts
//! (`fit`), the car up on a lift (`bay`). The alignment (`alignment`) is set at alignment
//! shops.

use bevy::prelude::*;
use bevy_egui::egui;

use crate::car::{Car, CarSetup};
use crate::catalogue::Shared;
use crate::chassis::{BRAKE_BALANCES, CLICKS, CarBuild, PRESSURES};
use crate::items::{Kind, Panel};
use crate::menu::kit;

mod bay;
pub mod fit;
mod gift;
pub mod park;
pub(crate) mod showroom;
mod spot;

pub struct GaragePlugin;

impl Plugin for GaragePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            (|mut commands: Commands| commands.remove_resource::<Garage>())
                .in_set(crate::net::client::Leaving::Reset),
        );
        app.add_plugins((
            bay::BayPlugin,
            showroom::ShowroomPlugin,
            park::ParkPlugin,
            gift::GiftPlugin,
        ))
        .add_systems(Update, open);
    }
}

#[derive(Resource)]
struct Garage {
    /// The showroom: the chassis looked at, and the engine option picked for it.
    showroom: Showroom,
    /// The catalogue it's for (another server's: afresh).
    catalogue: u64,
    status: String,
}

#[derive(Clone, Copy)]
pub(crate) struct Showroom {
    pub(crate) chassis: usize,
    /// The trim shown, by its place among the chassis' (`items::trims_of`).
    pub(crate) trim: usize,
}

impl Showroom {
    /// The trim shown.
    fn trim<'a>(
        &self,
        catalogue: &'a crate::catalogue::Catalogue,
    ) -> Option<&'a crate::items::Trim> {
        crate::items::trims_of(catalogue, self.chassis)
            .get(self.trim)
            .copied()
    }
}

impl Garage {
    /// The shops, for `car`'s catalogue.
    fn new(car: &Car) -> Self {
        let setup = &car.setup;
        Self {
            showroom: Showroom {
                chassis: setup.build.chassis,
                trim: 0,
            },
            catalogue: setup.build.catalogue.fingerprint(),
            status: String::new(),
        }
    }
}

/// The shops open once there's a car (the server's first, in its catalogue): again when
/// the catalogue changes (another server).
fn open(mut commands: Commands, garage: Option<Res<Garage>>, cars: Query<&Car>) {
    let Ok(car) = cars.single() else {
        return;
    };
    if garage.is_none_or(|garage| garage.catalogue != car.setup.build.catalogue.fingerprint()) {
        commands.insert_resource(Garage::new(car));
    }
}

/// Each tire's load with the car standing (N), front and rear.
pub fn static_loads(setup: &CarSetup) -> [f32; 2] {
    [true, false].map(|front| (setup.corner_mass(front) + setup.axle(front).unsprung_mass) * 9.81)
}

/// What the corner-weight scales read under each wheel (front left, front right, rear left,
/// rear right; kg) with `litres` of fuel and the driver: the car standing level, worked out
/// from its setup (`CarSetup::corner_loads`), not from wherever it's parked.
pub fn corner_weights(setup: &CarSetup, litres: f32) -> [f32; 4] {
    setup.corner_loads(litres)
}

/// Camber and toe (within what the chassis' adjusters and camber plates allow), the coilovers' perches
/// and clicks, where they have them, and the cold tire pressure per axle,
/// with the pressure the tires suit standing; and the brakes' balance with a valve
/// to set it. `setup`
/// is the car as it is now (for the loads and the factory brake balance).
pub fn alignment(ui: &mut egui::Ui, build: &mut CarBuild, setup: &CarSetup) {
    let loads = static_loads(setup);
    for axle in 0..2 {
        let name = ["Front", "Rear"][axle];
        kit::section(ui, name);
        let range = build.camber_range(axle);
        // (A live axle holds its wheels as they are.)
        if range.start() < range.end() {
            kit::slider(ui, "Camber", &mut build.camber[axle], range, 0.1, |v| {
                format!("{v:.1}°")
            });
        }
        // On camber and caster plates, the caster too.
        if axle == 0 && build.plates.is_some() {
            let factory = build.chassis().caster;
            let range = build.caster_range();
            kit::slider(ui, "Caster", &mut build.caster, range, 0.1, |v| {
                format!("{:.1}° (factory {factory:.1}°)", factory + v)
            });
        }
        let range = build.toe_range(axle);
        if range.start() < range.end() {
            kit::slider(ui, "Toe-in", &mut build.toe[axle], range, 0.05, |v| {
                format!("{v:.2}°")
            });
        }
        // Adjustable dampers: their bump and rebound in clicks.
        if let Some(clicks) = &mut build.dampers[axle] {
            for (name, click) in ["Damper bump", "Damper rebound"].iter().zip(clicks) {
                kit::slider(ui, name, click, CLICKS, 1.0, |v| {
                    if v.abs() < 0.5 {
                        "as made".to_string()
                    } else {
                        format!("{v:+.0} clicks")
                    }
                });
            }
        }
        // A coilover's perch; how high the car stands follows, on any springs.
        if let (Some(perch), Some(range)) = (
            &mut build.perches[axle],
            knob_range(setup, Kind::Damper, 2 * axle, crate::items::PERCH),
        ) {
            kit::slider(ui, "Spring perch", perch, range, 1.0, |v| {
                if v.abs() < 0.5 {
                    "as delivered".to_string()
                } else {
                    format!("{v:+.0} mm")
                }
            });
        }
        kit::info(ui, "Ride height", &ride_height(setup, axle));
        let wheel = &build.wheels[axle];
        let suited = wheel
            .tire
            .params(build.rubber(axle))
            .suited_pressure(loads[axle]);
        kit::slider(
            ui,
            "Tire pressure (cold)",
            &mut build.pressure[axle],
            PRESSURES,
            0.05,
            |v| format!("{v:.2} bar, suits {suited:.1}"),
        );
    }
    kit::note(
        ui,
        "Negative camber leans the tops of the wheels in: it evens out the load across the \
         outside tire in a corner, but wears and heats the inside shoulders on the straight. \
         Tires warm up and gain pressure as they work: too little and they carry on their \
         shoulders, too much and on their middle. Toe-in steadies an axle, toe-out makes it \
         keener to turn.",
    );
    if build.perches.iter().any(Option::is_some) {
        kit::note(
            ui,
            "The coilovers' perches carry the springs: turned down, that end of the car stands \
             lower, with less travel left before the bump rubbers.",
        );
    }
    if build.dampers.iter().any(Option::is_some) {
        kit::note(
            ui,
            "The coilovers' dampers are set in clicks: harder bump holds the body flatter \
             as it rolls and pitches but passes more of the road; harder rebound keeps it \
             down over crests and slows a wheel dropping back, too much and it can't follow \
             the road.",
        );
    }
    if build.plates.is_some() {
        kit::note(
            ui,
            "The camber and caster plates take the front camber further, and set the \
             caster: more of it makes more trail, so the steering is heavier and centres \
             harder, and steered the outside wheel leans further into the turn.",
        );
    }
    let wing = knob_range(setup, Kind::Body(Panel::RearSpoiler), 0, "Wing angle");
    if let Some(range) = wing {
        kit::section(ui, "Rear wing");
        kit::slider(ui, "Angle", &mut build.wing, range, 1.0, |v| {
            format!("{v:.0}°")
        });
        kit::note(
            ui,
            "A steeper wing pushes the rear down harder at speed, and holds the car back \
             more on the straights.",
        );
    }
    // The brakes' balance, where a proportioning valve (or a balance bar) sets it; without one it's
    // what the brakes' parts make it, and nothing to set.
    if let Some(balance) = &mut build.brake_balance {
        kit::section(ui, "Brakes");
        let made = setup.brake_bias - setup.build.brake_balance.unwrap_or(0.0);
        let mut front = (made + *balance) * 100.0;
        let range = (made + BRAKE_BALANCES.start()) * 100.0..=(made + BRAKE_BALANCES.end()) * 100.0;
        let slider = kit::slider(ui, "Balance", &mut front, range, 1.0, |v| {
            format!("{v:.0} % front (as made {:.0} %)", made * 100.0)
        });
        // (Not set by the rounding there and back.)
        if slider.changed() {
            *balance = front / 100.0 - made;
        }
        kit::note(
            ui,
            "More at the front keeps the rear wheels from locking first; more at the rear stops \
             harder until the rear steps out.",
        );
    }
    build.clamp_alignment();
}

/// How high `setup`'s car stands over its `axle` on its springs with half a tank and the driver, for
/// people: the floor over the road.
pub fn ride_height(setup: &CarSetup, axle: usize) -> String {
    let lower = setup.axle(axle == 0).stands;
    let floor = setup.build.chassis().body.floor - lower;
    format!("{:.0} mm under the floor", floor * 1000.0)
}

/// The range of the knob `name` of the `n`th part in a slot of `kind` of the car, if it has
/// such a part and the part the knob (a coilover's perch, a wing's angle).
fn knob_range(
    setup: &CarSetup,
    kind: Kind,
    n: usize,
    name: &str,
) -> Option<std::ops::RangeInclusive<f32>> {
    let catalogue = &setup.build.catalogue;
    let item = *setup.car.find_all(catalogue, kind).get(n)?;
    let knob = (item.def(catalogue).knobs.iter()).find(|knob| knob.name == name)?;
    (knob.low < knob.high).then_some(knob.low..=knob.high)
}

/// A chassis' page in the showroom: what it is, its engines and paint, and the button
/// to drive it (true when clicked).
fn brochure(ui: &mut egui::Ui, catalogue: &Shared, shown: &Showroom) {
    let chassis = &catalogue.chassis[shown.chassis];
    let body = &chassis.body;
    kit::section(ui, &chassis.class);
    kit::note(ui, &chassis.about);
    // The trim: its wheels, brakes and drivetrain as well as its engine.
    let Some(setup) =
        (shown.trim(catalogue)).and_then(|trim| CarSetup::looked_at(catalogue, &trim.car, &[]))
    else {
        return;
    };
    let (build, parts) = (&setup.build, &setup.engine.parts);
    kit::note(ui, &parts.family().about);
    let gearbox = build.gearbox();
    let mass = setup.kerb_mass_with(0.0);
    kit::info(ui, "Engine", &format!("at the {}", build.bay().place));
    kit::info(ui, "Drive", setup.engine.drive.name());
    kit::info(ui, "Gearbox", &gearbox.name.to_lowercase());
    kit::info(ui, "Weight", &format!("{mass:.0} kg"));
    kit::info(
        ui,
        "Size",
        &format!(
            "{:.2} × {:.2} × {:.2} m",
            body.length,
            body.width,
            body.height()
        ),
    );
    kit::info(ui, "Wheelbase", &format!("{:.2} m", chassis.wheelbase));
    let [front, rear] = build.wheels.map(|wheel| catalogue.wheel_label(&wheel));
    if front == rear {
        kit::info(ui, "Tires", &front);
    } else {
        kit::info(ui, "Tires", &format!("{front} / {rear}"));
    }
    kit::info(ui, "Paint", &catalogue.paints[chassis.paint].name);
    kit::note(
        ui,
        "Car workshops swap engines and fit parts; any paint shop changes the paint.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scales add up to the car with its fuel and driver, front and rear as its balance
    /// says, the driver's side (left) heavier; the fuel weighs where its tank is.
    #[test]
    fn the_scales_weigh_the_whole_car() {
        let catalogue = crate::catalogue::builtin();
        for chassis in 0..catalogue.chassis.len() {
            let setup = CarSetup::factory(chassis, 0);
            for litres in [0.0, setup.tank.litres / 2.0, setup.tank.litres] {
                let [fl, fr, rl, rr] = corner_weights(&setup, litres);
                let total = fl + fr + rl + rr;
                let name = &setup.name;
                assert!(
                    (total - setup.mass_with(litres)).abs() < 0.01,
                    "{name}: {total}"
                );
                let front = (fl + fr) / total;
                assert!(
                    (front - setup.front_weight_with(litres)).abs() < 1e-4,
                    "{name}"
                );
                // The driver on the left (a single seater's in the middle).
                if setup.build.chassis().eye[2] == 0.0 {
                    assert!((fl - fr).abs() < 0.5 && (rl - rr).abs() < 0.5, "{name}");
                } else {
                    assert!(fl > fr && rl > rr, "{name}: {:?}", [fl, fr, rl, rr]);
                }
            }
            let empty = corner_weights(&setup, 0.0).iter().sum::<f32>();
            let full = corner_weights(&setup, setup.tank.litres)
                .iter()
                .sum::<f32>();
            let fuel = setup.tank.litres * crate::physics::fuel::DENSITY;
            assert!((full - empty - fuel).abs() < 0.01);
        }
    }
}
