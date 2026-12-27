//! Help for beginners: a quick start with the essential keys (shown at the start, H brings it
//! back; "back" closes it), and hints over the road when the car won't do what the
//! driver seems to want: what's wrong, what to press, and what that does.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, text::LayoutJob};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::car::{Car, ReverseRefused};
use crate::input::{Action, WheelConfig, WheelInput};
use crate::items::CORNERS;
use crate::menu::kit::{self, Panel, rank};
use crate::menu::nav::{MenuInput, MenuSet};
use crate::physics::drivetrain::{FRONT_SHAFTS, PROP_SHAFT, REAR_SHAFTS};
use crate::physics::engine::damage;
use crate::physics::engine::parts::Fitted;
use crate::terrain::{EDGE_BARRICADES, Terrain};
use crate::wheels::Rim;

/// The key that brings the quick start back.
const KEY: KeyCode = KeyCode::KeyH;

/// The essentials to start driving with the keyboard: (keys, what they do). The rest is
/// in the menu (Esc), with the profile's bindings under Controls.
pub const QUICK_START: [(&str, &str); 8] = [
    (
        "I",
        "Ignition: hold to start a stalled engine (press to switch it off)",
    ),
    ("W / S", "Throttle / brake"),
    ("A / D", "Steer"),
    ("E / Q", "Shift up / down (Q in neutral, standing: reverse)"),
    (
        "Space",
        "Parking brake: on when standing, off (gas lets it off too)",
    ),
    ("R", "Stuck? A helicopter carries the car back to the road"),
    ("M", "Map: click a place to be shown the way there"),
    ("Esc", "Menu: everything else is in it"),
];

pub struct HelpPlugin;

impl Plugin for HelpPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            crate::net::client::reset::<Hints>.in_set(crate::net::client::Leaving::Reset),
        );
        app.insert_resource(Intro { open: true })
            .init_resource::<Hints>()
            .add_systems(Update, (toggle.in_set(MenuSet::Top), hints))
            .add_systems(EguiPrimaryContextPass, (intro, show_hint));
    }
}

/// Whether the quick start is shown. The start menu waits for it.
#[derive(Resource)]
pub struct Intro {
    pub open: bool,
}

/// H opens or closes it; open, "back" or the menu button closes it.
fn toggle(keys: Res<ButtonInput<KeyCode>>, mut input: ResMut<MenuInput>, mut intro: ResMut<Intro>) {
    if keys.just_pressed(KEY) {
        intro.open ^= true;
    } else if intro.open && (input.take_back() || input.take_open()) {
        intro.open = false;
    }
}

/// The quick start: the essential keys, and where the rest is.
fn intro(mut contexts: EguiContexts, mut intro: ResMut<Intro>) -> Result {
    if !intro.open {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let close = Panel::new("intro", "Quick start")
        .rank(rank::INTRO)
        .width(560.0)
        .back(Some("Close"))
        .show(ctx, |ui| {
            let drive = kit::button(ui, "Let's drive").clicked();
            kit::note(
                ui,
                "You start in neutral with the parking brake on: E for first gear, then W \
                 (gas lets the brake off).",
            );
            for (keys, action) in QUICK_START {
                kit::info(ui, action, keys);
            }
            kit::note(
                ui,
                "Wheels, pedals and gamepads are set up in the menu, under Settings, \
                 Controls. H shows this again.",
            );
            drive
        });
    if close {
        intro.open = false;
    }
    Ok(())
}

/// The things the hints are about, most important first: only the first that's due is
/// shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hint {
    MapEdge,
    NoEngine,
    Lacking,
    Blown,
    NoFuel,
    Undriven,
    FrontShafts,
    RearShafts,
    PropShaft,
    NoWheel,
    BareRim,
    Flat,
    Stalled,
    Crashed,
    Off,
    StartInGear,
    Neutral,
    Reverse,
    RevLimit,
    Stuck,
    Fading,
    Pads,
    Slipping,
    Synchro,
    SensorStuck,
    RailFalls,
    LeanFuel,
    PetrolTune,
    TurboHot,
    TurboFast,
}

impl Hint {
    const ALL: [Hint; 30] = [
        Hint::MapEdge,
        Hint::NoEngine,
        Hint::Lacking,
        Hint::Blown,
        Hint::NoFuel,
        Hint::Undriven,
        Hint::FrontShafts,
        Hint::RearShafts,
        Hint::PropShaft,
        Hint::NoWheel,
        Hint::BareRim,
        Hint::Flat,
        Hint::StartInGear,
        Hint::Crashed,
        Hint::Stalled,
        Hint::Off,
        Hint::Neutral,
        Hint::Reverse,
        Hint::RevLimit,
        Hint::Stuck,
        Hint::Fading,
        Hint::Pads,
        Hint::Slipping,
        Hint::Synchro,
        Hint::SensorStuck,
        Hint::RailFalls,
        Hint::LeanFuel,
        Hint::PetrolTune,
        Hint::TurboHot,
        Hint::TurboFast,
    ];

    /// How long the situation must last before the hint shows (s).
    fn delay(self) -> f32 {
        match self {
            Hint::Reverse | Hint::Synchro => 0.0,
            Hint::RevLimit => 0.8,
            Hint::Stuck => 3.0,
            _ => 0.6,
        }
    }

    /// How long the hint stays up after the situation is over (s): a refused shift is
    /// over at once, the rest end when the driver does something about them.
    fn linger(self) -> f32 {
        match self {
            Hint::Reverse | Hint::Synchro => 5.0,
            _ => 1.5,
        }
    }
}

/// How long each situation has lasted (s), and the hint shown with the time it stays up.
#[derive(Resource, Default)]
struct Hints {
    held: [f32; Hint::ALL.len()],
    shown: Option<(Hint, f32)>,
    /// What the hint says, worked out when it's due: (what's wrong, what to do).
    text: (String, String),
}

/// Throttle above which the driver means to go, and speed below which the car stands
/// (m/s).
const GAS: f32 = 0.2;
const STANDING: f32 = 1.0;
/// The turbo hints: the turbine's metal this close under its limit (K), the shaft past this
/// share of its speed limit.
const TURBO_HOT_MARGIN: f32 = 30.0;
const TURBO_FAST_SHARE: f32 = 0.98;
/// So much more pressure than the intake pressure sensor reads counts (Pa).
const SENSOR_PAST: f32 = 3e3;
/// Direct injection giving less than this share of what the ECU wants counts as short.
const RAIL_SHORT: f32 = 0.97;
/// So much more or less ethanol in the fuel than the ECU injects for counts (share).
const FUEL_OFF: f32 = 0.08;
/// The rev limiter counts from this far below its limit (rpm): it cuts and lets the revs
/// drop a little each time.
const LIMITER_BAND: f32 = 250.0;

/// Watches the active car for situations a beginner may not understand.
fn hints(
    time: Res<Time>,
    cars: Query<&Car>,
    mut refused: MessageReader<ReverseRefused>,
    mut hints: ResMut<Hints>,
    spectating: Option<Res<crate::car::Spectating>>,
    (config, wheel, terrain): (Res<WheelConfig>, Res<WheelInput>, Res<Terrain>),
) {
    let dt = time.delta_secs();
    let reverse = refused.read().count() > 0;
    // (Not while the server has the car: nobody here drives it.)
    let Some(car) = cars
        .single()
        .ok()
        .filter(|_| spectating.is_none_or(|s| s.0.is_none()))
    else {
        *hints = Hints::default();
        return;
    };
    let engine = &car.setup.engine;
    let drivetrain = &car.drivetrain;
    let c = &car.controls;
    let gas = c.throttle > GAS;
    let standing = car.forward_speed().abs() < STANDING;
    let gear = drivetrain.selected_gear();
    let blown = drivetrain.engine.blown(&engine.build.hardware);
    let no_fuel = car.fuel.supply < 0.5;
    let running = drivetrain.running;
    let (off, cranking) = (drivetrain.switched_off(), drivetrain.cranking());
    let clutch_in = c.clutch.is_some_and(|travel| travel > 0.5);
    let automatic = engine.automatic.is_some();
    // An automatic's starter only turns in P or N.
    let start_in_gear = drivetrain.starter && !running && !drivetrain.selector().starts();
    let at_limit = drivetrain.rpm >= engine.build.ecu.rev_limit - LIMITER_BAND;
    // What the car lacks: the engine, a part the engine needs, the way to the wheels, a
    // wheel (or what it hangs on) or a tire on a rim.
    let trying = gas || drivetrain.starter;
    let fitted = engine.parts.fitted;
    let corners = &car.setup.corners;
    let no_wheel = corners.iter().any(|corner| !corner.contact);
    let bare_rim = (corners.iter()).any(|corner| corner.contact && Rim::is_bare(&corner.tire));
    let flat = car.corners.iter().any(|corner| corner.tread.popped());
    // The brakes as hot and worn as they are, braking hard at speed.
    let braking = c.brake > 0.5 && car.forward_speed().abs() > 5.0;
    let brakes = |grip: fn(&crate::car::Car, usize) -> bool| (0..4).any(|i| grip(car, i));
    let fading = braking
        && brakes(|car, i| {
            let brake = &car.setup.brakes[i / 2];
            let state = car.corners[i].brake;
            state.temperature > brake.fade + 50.0
        });
    let pads = braking && brakes(|car, i| car.corners[i].brake.wear > 0.85);
    // A worn clutch slipping: the engine running away from the wheels in gear.
    let shares = engine.drive.shares();
    let driven = (car.corners.iter().zip(shares))
        .map(|(c, s)| s * c.omega)
        .sum();
    let slipping = gas
        && drivetrain.clutch_wear > 0.6
        && !clutch_in
        && gear >= 1
        && drivetrain.rpm > engine.rpm_in(gear, driven) + 300.0;
    let synchro = drivetrain.grinding.is_some_and(|gear| {
        gear >= 1
            && drivetrain
                .gear_wear
                .get(gear as usize - 1)
                .is_some_and(|&w| w > 0.5)
    });
    // The turbo near where it starts to wear: the turbine's metal hot, or its shaft fast.
    let turbo = engine.build.hardware.turbo.filter(|_| running);
    let turbo_hot = turbo.is_some()
        && drivetrain.engine.exhaust_metal > damage::TURBINE_LIMIT - TURBO_HOT_MARGIN;
    let turbo_fast = turbo
        .is_some_and(|turbo| drivetrain.engine.turbo_speed > TURBO_FAST_SHARE * turbo.max_speed());
    // More boost than the intake pressure sensor reads: the engine runs lean.
    let hardware = &engine.build.hardware;
    let sensor_stuck = running
        && hardware.carburettor.is_none()
        && (hardware.map_sensor)
            .is_some_and(|range| drivetrain.engine.intake_pressure > range + SENSOR_PAST);
    // The high-pressure pump or the direct injectors at their end: less fuel than the ECU wants.
    let rail_falls = running
        && drivetrain
            .engine
            .fed_directly(&engine.build, drivetrain.rpm)
            .is_some_and(|feed| feed.wants > 0.0 && feed.share < RAIL_SHORT);
    // Fuel with more ethanol in it than the ECU injects for, or with less.
    let ethanol = car.fuel.grade().ethanol - drivetrain.engine.actuators.ethanol;
    let loaded = running && c.throttle > 0.5;
    // A broken shaft on the way to an axle the car drives.
    let broken =
        |shaft: usize, axle: usize| gas && drivetrain.broken(shaft) && engine.drive.drives(axle);
    // Past the edge barricades: the server rescues the car at the rescue line.
    let past_barricades = !terrain.within(car.body.position.xz(), EDGE_BARRICADES);
    let now = |hint: Hint| match hint {
        Hint::MapEdge => past_barricades,
        Hint::NoEngine => trying && fitted == Fitted::Absent,
        Hint::Lacking => trying && fitted == Fitted::Lacking,
        Hint::Blown => gas && blown,
        Hint::Undriven => gas && running && !engine.connected,
        Hint::NoWheel => gas && no_wheel,
        Hint::BareRim => gas && bare_rim,
        Hint::Flat => gas && flat,
        Hint::FrontShafts => broken(FRONT_SHAFTS, 0),
        Hint::RearShafts => broken(REAR_SHAFTS, 1),
        Hint::PropShaft => broken(PROP_SHAFT, 1) && !drivetrain.broken(REAR_SHAFTS),
        Hint::NoFuel => gas && no_fuel && !blown,
        Hint::Stalled => gas && !running && !off && !cranking && !blown && !no_fuel,
        // (Gas or not: nothing the driver did switched it off.)
        Hint::Crashed => car.impact.cut && off && !cranking && !blown && !no_fuel,
        Hint::Off => gas && off && !cranking && !blown,
        Hint::StartInGear => automatic && start_in_gear && !blown,
        Hint::Reverse => reverse,
        Hint::Neutral => gas && running && gear == 0 && standing,
        // Only in first: past it, the driver knows about shifting (asked for by the user).
        Hint::RevLimit => {
            running
                && !automatic
                && c.throttle > 0.5
                && at_limit
                && gear == 1
                && gear < engine.top_gear()
        }
        Hint::Stuck => {
            gas && standing
                && running
                && gear != 0
                && !car.parking_brake
                && !clutch_in
                && c.brake < 0.5
        }
        Hint::Fading => fading,
        Hint::Pads => pads,
        Hint::Slipping => slipping,
        Hint::Synchro => synchro,
        Hint::SensorStuck => sensor_stuck,
        Hint::RailFalls => rail_falls,
        Hint::LeanFuel => loaded && ethanol > FUEL_OFF,
        Hint::PetrolTune => loaded && ethanol < -FUEL_OFF,
        Hint::TurboHot => turbo_hot,
        Hint::TurboFast => turbo_fast,
    };
    let mut due = None;
    for (i, hint) in Hint::ALL.into_iter().enumerate() {
        let held = &mut hints.held[i];
        // Falling back twice as fast keeps an on-and-off situation (the limiter) counting.
        *held = if now(hint) {
            *held + dt
        } else {
            (*held - 2.0 * dt).max(0.0)
        };
        if due.is_none() && now(hint) && *held >= hint.delay() {
            due = Some(hint);
        }
    }
    match (due, hints.shown) {
        (Some(hint), shown) => {
            if shown.is_none_or(|(old, _)| old != hint) {
                let lever = automatic.then(|| drivetrain.selector().letter());
                let detail = detail(hint, car);
                hints.text = text(hint, &config, &wheel, c.clutch.is_some(), lever, &detail);
            }
            hints.shown = Some((hint, hint.linger()));
        }
        (None, Some((hint, left))) => {
            hints.shown = (left > dt).then_some((hint, left - dt));
        }
        (None, None) => {}
    }
}

/// What a hint about what the car lacks says it lacks (empty for the other hints): what
/// part the engine needs (`items::engine_lacks`), why nothing's driven
/// (`items::driveline`), which corners have no wheel to roll on or a bare rim.
fn detail(hint: Hint, car: &Car) -> String {
    let catalogue = &car.setup.build.catalogue;
    let tree = &car.setup.car;
    let corners = &car.setup.corners;
    // "front left", "front left and rear right", "front left, front right and rear left".
    let names = |corners: &[usize]| {
        let names: Vec<&str> = corners.iter().map(|&n| CORNERS[n]).collect();
        match names.split_last() {
            Some((last, [])) => last.to_string(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
            None => String::new(),
        }
    };
    match hint {
        Hint::Lacking => crate::items::engine_lacks(catalogue, tree)
            .unwrap_or_else(|| "The engine lacks a part it needs".into()),
        Hint::Undriven => {
            let why = (crate::items::driveline(catalogue, tree).problem)
                .unwrap_or_else(|| "Something is missing on the way to the wheels".into());
            // (Said once: the hint's first line says nothing drives the wheels.)
            match why.strip_prefix("Nothing drives the wheels: ") {
                Some(rest) => {
                    let mut chars = rest.chars();
                    (chars.next().map(|c| c.to_uppercase().collect::<String>())).unwrap_or_default()
                        + chars.as_str()
                }
                None => why,
            }
        }
        Hint::NoWheel => {
            // What each corner touching nothing lacks: what its wheel hangs on, its wheel,
            // the wheel's rim. Said for those lacking what the first one lacks.
            let parts = crate::items::corner_parts(catalogue, tree);
            let lacks = |n: usize| {
                let corner = &parts[n];
                if corner.knuckle.is_none() {
                    ["steering knuckle", "hub carrier"][n / 2]
                } else if corner.hub.is_none() {
                    "hub"
                } else if corner.wheel.is_none() {
                    "wheel"
                } else {
                    "rim"
                }
            };
            let missing: Vec<usize> = (0..4).filter(|&n| !corners[n].contact).collect();
            let Some(&first) = missing.first() else {
                return String::new();
            };
            let same: Vec<usize> = (missing.iter().copied())
                .filter(|&n| lacks(n) == lacks(first))
                .collect();
            let plural = if same.len() > 1 { "s" } else { "" };
            format!("No {}{plural} at {}", lacks(first), names(&same))
        }
        Hint::BareRim => {
            let bare: Vec<usize> = (0..4)
                .filter(|&n| corners[n].contact && Rim::is_bare(&corners[n].tire))
                .collect();
            let plural = if bare.len() > 1 { "s" } else { "" };
            format!("Bare rim{plural} at {}", names(&bare))
        }
        Hint::Flat => {
            let flat: Vec<usize> = (0..4).filter(|&n| car.corners[n].tread.popped()).collect();
            let plural = if flat.len() > 1 { "s" } else { "" };
            format!("Flat tire{plural} at {}", names(&flat))
        }
        Hint::LeanFuel => crate::physics::fuel::share_label(car.fuel.grade().ethanol),
        Hint::PetrolTune => {
            crate::physics::fuel::share_label(car.drivetrain.engine.actuators.ethanol)
        }
        _ => String::new(),
    }
}

/// What a hint says: what's wrong, and what to press and what that does. Keys are in
/// [brackets], shown highlighted. `detail` is what the car lacks (see `detail`).
fn text(
    hint: Hint,
    config: &WheelConfig,
    wheel: &WheelInput,
    pedal: bool,
    lever: Option<char>,
    detail: &str,
) -> (String, String) {
    // What the profile in use has bound to an action: "[I]", "[E] or [button 4]".
    let key = |action| {
        let names: Vec<String> = (config.profile().labels(action).into_iter())
            .map(|label| format!("[{label}]"))
            .collect();
        if names.is_empty() {
            format!(
                "its control (none bound in \"{}\": Controls, in the menu)",
                config.profile().name
            )
        } else {
            names.join(" or ")
        }
    };
    let shifter = wheel.shifter.is_some();
    let clutch_first = if pedal { "press the clutch and " } else { "" };
    // Where a car that can't drive on is taken.
    let rescue = "The special rescue (in the menu, [Esc]) takes the car to a workshop.";
    let (what, how) = match hint {
        Hint::MapEdge => (
            "The map ends ahead".into(),
            "You'll be taken back to the road.".into(),
        ),
        Hint::NoEngine => (
            "There's no engine".into(),
            format!("Nothing can drive the wheels. {rescue}"),
        ),
        Hint::Lacking => (
            detail.into(),
            "It can't run without it: the starter only turns it over.".into(),
        ),
        Hint::Undriven => (
            "Nothing drives the wheels".into(),
            format!("{detail}. The engine runs, but its power goes nowhere."),
        ),
        Hint::NoWheel => (
            detail.into(),
            format!("The car rests on its body there. {rescue}"),
        ),
        Hint::BareRim => (
            detail.into(),
            "No tire on it: the rim slides on the road, barely gripping.".into(),
        ),
        Hint::Flat => (
            detail.into(),
            "It burst: it drags, pulls the car to its side and grips little. A tire shop \
             puts on a new one."
                .into(),
        ),
        Hint::Blown => (
            "The engine is wrecked".into(),
            "It was pushed past what its parts can take.".into(),
        ),
        Hint::NoFuel => (
            "The tank is empty".into(),
            "Without fuel the engine stops.".into(),
        ),
        Hint::FrontShafts => (
            "A front drive shaft has broken".into(),
            "It took more torque than it's made for: nothing drives the front wheels.".into(),
        ),
        Hint::RearShafts => (
            "A rear drive shaft has broken".into(),
            "It took more torque than it's made for: nothing drives the rear wheels.".into(),
        ),
        Hint::PropShaft => (
            "The prop shaft has broken".into(),
            "It took more torque than it's made for: nothing drives the rear wheels.".into(),
        ),
        Hint::Stalled if pedal => (
            "The engine has stalled".into(),
            format!(
                "The clutch dragged it below idle. Hold {} to start it again. To pull \
                 away, give a little gas and let the clutch out slowly; press the clutch \
                 whenever you stop.",
                key(Action::Ignition)
            ),
        ),
        Hint::Stalled => (
            "The engine has stalled".into(),
            format!(
                "Pulling away in too high a gear, the clutch dragged it below idle. Hold \
                 {} to start it again, and pull away in first or second.",
                key(Action::Ignition)
            ),
        ),
        Hint::Crashed if lever.is_some() => (
            "The crash switched the engine off".into(),
            format!(
                "Press {} to move the lever into N or P, then hold {} until it fires up.",
                key(Action::ShiftDown),
                key(Action::Ignition)
            ),
        ),
        Hint::Crashed => (
            "The crash switched the engine off".into(),
            format!("Hold {} until it fires up again.", key(Action::Ignition)),
        ),
        Hint::Off => (
            "The engine is off".into(),
            format!(
                "Hold {} until it fires up: the starter turns it over. Pressed while the \
                 engine runs, it switches it off.",
                key(Action::Ignition)
            ),
        ),
        Hint::StartInGear => (
            "Put it in P or N to start".into(),
            format!(
                "The starter only turns the engine with the lever in P or N. Press {} to \
                 move the lever towards P (S, D, N, R, P), then hold {}.",
                key(Action::ShiftDown),
                key(Action::Ignition)
            ),
        ),
        Hint::Reverse if lever.is_some() => (
            "P and R only go in at a standstill".into(),
            format!(
                "Brake to a stop with {}, then press {} to move the lever from N into R \
                 (and on into P). {} moves it the other way: R, N, D, then S.",
                key(Action::Brake),
                key(Action::ShiftDown),
                key(Action::ShiftUp)
            ),
        ),
        Hint::Neutral if lever.is_some() => (
            if lever == Some('P') {
                "The gearbox is in park (P)".into()
            } else {
                "The gearbox is in neutral (N)".into()
            },
            format!(
                "The engine turns, but nothing drives the wheels. Press {} to move the \
                 lever into D (drive; once more for S, sport).",
                key(Action::ShiftUp)
            ),
        ),
        Hint::Reverse => (
            "Reverse only goes in at a standstill".into(),
            if shifter {
                format!(
                    "Brake to a stop with {}, then move the shifter into reverse.",
                    key(Action::Brake)
                )
            } else {
                format!(
                    "Brake to a stop with {}, then press {} in neutral to shift into \
                     reverse (R). {} shifts back up into neutral and first.",
                    key(Action::Brake),
                    key(Action::ShiftDown),
                    key(Action::ShiftUp)
                )
            },
        ),
        Hint::Neutral => (
            "The gearbox is in neutral (N)".into(),
            if shifter {
                format!(
                    "The engine turns, but nothing drives the wheels: {clutch_first}move the \
                     shifter into first gear."
                )
            } else {
                format!(
                    "The engine turns, but nothing drives the wheels. Press {} to shift up \
                     into first gear.",
                    key(Action::ShiftUp)
                )
            },
        ),
        Hint::RevLimit => (
            "The engine is at its rev limit".into(),
            format!(
                "The limiter cuts the fuel to keep the engine from breaking, so the car \
                 can't go faster in this gear. {} up a gear: more speed at lower revs.",
                if shifter {
                    if pedal {
                        "Press the clutch and move the shifter".to_string()
                    } else {
                        "Move the shifter".to_string()
                    }
                } else {
                    format!("Press {} to shift", key(Action::ShiftUp))
                }
            ),
        ),
        Hint::Stuck => (
            "Stuck?".into(),
            format!(
                "Press {} (or \"Reset the car\" in the menu, [Esc]) and a helicopter carries \
                 the car back to the road.",
                key(Action::Reset)
            ),
        ),
        Hint::Fading => (
            "The brakes are fading".into(),
            "They're too hot: they grip less until the air has cooled them.".into(),
        ),
        Hint::Pads => (
            "The brake pads are worn".into(),
            "Worn through, the brakes barely stop the car.".into(),
        ),
        Hint::TurboHot => (
            "The turbo is nearly too hot".into(),
            "Ease off: past its limit the turbine wears. A richer mixture or less boost \
             keeps it cooler."
                .into(),
        ),
        Hint::SensorStuck => (
            "The engine runs lean: more boost than its pressure sensor reads".into(),
            "Ease off: it knocks and wears. It needs an intake pressure sensor that reads further, \
             and a dyno to tell the ECU of it."
                .into(),
        ),
        Hint::RailFalls => (
            "The engine runs lean: its direct injection can't keep up".into(),
            "Ease off: it knocks and wears. The high-pressure pump on the engine is at its limit, or \
             the injectors have no time left at these revs: it needs a bigger pump, bigger \
             injectors, or less boost."
                .into(),
        ),
        Hint::LeanFuel => (
            format!("The engine runs lean on {detail}"),
            "The car isn't set up for so much ethanol: the engine gets too little fuel, pulls weakly, \
             and may knock and wear. Go easy on the gas, and fill up with petrol."
                .into(),
        ),
        Hint::PetrolTune => (
            format!("The engine is tuned for {detail}"),
            "There's less ethanol in the tank: it runs rich, and may knock where its spark and boost \
             count on E85. Fill up with E85, or load a tune for petrol."
                .into(),
        ),
        Hint::TurboFast => (
            "The turbo is spinning nearly too fast".into(),
            "Ease off or lower the boost: past its limit it wears, and well past it it bursts."
                .into(),
        ),
        Hint::Slipping => (
            "The clutch is slipping".into(),
            "It's worn: it can't pass the engine's torque any more.".into(),
        ),
        Hint::Synchro => (
            "The gear's synchro is worn".into(),
            "It grinds when shifted quickly; matching the revs gets it in.".into(),
        ),
    };
    (what, how)
}

const KEY_COLOR: Color32 = Color32::from_rgb(255, 196, 60);

/// The hint, in a box at the top middle, over the road (an event's bar is in the top left
/// corner).
fn show_hint(mut contexts: EguiContexts, hints: Res<Hints>, intro: Res<Intro>) -> Result {
    if hints.shown.is_none() || intro.open {
        return Ok(());
    }
    let top = 70.0;
    let (what, how) = &hints.text;
    egui::Area::new(egui::Id::new("hint"))
        .anchor(Align2::CENTER_TOP, egui::vec2(0.0, top))
        .interactable(false)
        .show(contexts.ctx_mut()?, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_premultiplied(10, 12, 16, 210))
                .corner_radius(8.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.set_max_width(440.0);
                    ui.label(
                        egui::RichText::new(what)
                            .font(FontId::proportional(20.0))
                            .color(Color32::WHITE),
                    );
                    ui.add_space(4.0);
                    ui.label(highlighted(how, FontId::proportional(15.0), 440.0));
                });
        });
    Ok(())
}

/// `text` with the parts in [brackets] highlighted (without the brackets).
fn highlighted(text: &str, font: FontId, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let plain = Color32::from_rgb(220, 222, 226);
    for (i, part) in text.split(['[', ']']).enumerate() {
        let color = if i % 2 == 1 { KEY_COLOR } else { plain };
        job.append(
            part,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color,
                ..default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_highlighted_without_brackets() {
        let job = highlighted("Press [R] now", FontId::default(), 100.0);
        assert_eq!(job.text, "Press R now");
        assert_eq!(job.sections.len(), 3);
        assert_eq!(job.sections[1].format.color, KEY_COLOR);
    }

    /// The hatch with `change` made to its tree, built as the server builds what a game
    /// sends, standing.
    fn hatch(change: impl FnOnce(&crate::catalogue::Catalogue, &mut crate::items::Item)) -> Car {
        use crate::net::wire::{decode_with, encode};
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut spec = crate::spec::CarSpec::of(&setup);
        change(&catalogue, &mut spec.car);
        let spec: crate::spec::CarSpec =
            decode_with(&encode(&spec), Some(&catalogue)).expect("a car all the same");
        let setup = spec.setup_with(spec.stock_maps().expect("maps at hand"));
        Car::standing(setup, &crate::terrain::Terrain::flat())
    }

    #[test]
    fn the_hints_say_what_the_car_lacks() {
        use crate::car::tests_with_parts::fit;
        let stock = hatch(|_, _| {});
        assert!(
            stock
                .setup
                .corners
                .iter()
                .all(|c| c.contact && !Rim::is_bare(&c.tire))
        );
        let wheels = hatch(|catalogue, car| {
            fit(
                catalogue,
                car,
                &["Wheel, front left", "Wheel, rear right"],
                None,
            );
        });
        assert_eq!(
            detail(Hint::NoWheel, &wheels),
            "No wheels at front left and rear right"
        );
        let knuckle = hatch(|catalogue, car| {
            fit(catalogue, car, &["Steering knuckle, front right"], None);
        });
        assert_eq!(
            detail(Hint::NoWheel, &knuckle),
            "No steering knuckle at front right"
        );
        let rim = hatch(|catalogue, car| {
            fit(catalogue, car, &["Tire, rear left"], None);
        });
        assert_eq!(detail(Hint::BareRim, &rim), "Bare rim at rear left");
        let mut flat = hatch(|_, _| {});
        flat.corners[1].tread.cords = 1.0;
        flat.corners[2].tread.cords = 1.0;
        assert_eq!(
            detail(Hint::Flat, &flat),
            "Flat tires at front right and rear left"
        );
        let head = hatch(|catalogue, car| fit(catalogue, car, &["Cylinder head"], None));
        assert_eq!(head.setup.engine.parts.fitted, Fitted::Lacking);
        let lacks = detail(Hint::Lacking, &head);
        assert!(lacks.contains("cylinder head"), "{lacks}");
        let gearbox = hatch(|catalogue, car| fit(catalogue, car, &["Gearbox"], None));
        assert!(!gearbox.setup.engine.connected);
        assert_eq!(detail(Hint::Undriven, &gearbox), "There's no gearbox");
    }
}
