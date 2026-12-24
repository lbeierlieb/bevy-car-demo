//! What an engine makes of a fuel before it's in the tank, for a gas station's page: the engine is run
//! on it flat out at a few speeds, as it stands, and what went wrong is told in plain sentences.

use super::ecu::FlexControl;
use super::hardware::duty;
use super::{Engine, EngineBuild};
use crate::physics::fuel::Grade;

/// The speeds it's tried at, as shares of its rev limit, how long it's floored at each (s) and the
/// step (s).
const SPEEDS: [f32; 3] = [0.45, 0.7, 0.93];
const FLOORED: f32 = 5.0;
const STEP: f32 = 1.0 / 60.0;
/// The mixture counts as wrong from this far off (share of λ), knock from this much (degrees, what
/// knock control took back included).
const WRONG: f32 = 0.04;
const KNOCKS: f32 = 1.5;

/// How an engine runs on a fuel at full throttle, at its worst.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Suits {
    /// How far the mixture is off what the ECU aims for (share of λ; over 0: lean).
    pub off: f32,
    /// How far it knocks (degrees), with what knock control pulled back.
    pub knock: f32,
    /// What's asked of the injectors, the pump and the high-pressure pump (or the direct injectors'
    /// time), as shares of the most they give.
    pub asked: [f32; 3],
}

impl Suits {
    /// `build` run on `fuel`.
    pub fn of(build: &EngineBuild, fuel: Grade) -> Self {
        let mut build = build.clone();
        build.fuel = fuel;
        let mut worst = Self::default();
        for speed in SPEEDS {
            let rpm = speed * build.ecu.rev_limit;
            let mut engine = Engine::default();
            for step in 0..((1.0 + FLOORED) / STEP) as usize {
                let throttle = if step as f32 * STEP < 1.0 { 0.2 } else { 1.0 };
                engine.step(&build, throttle, rpm, true, STEP);
            }
            let actuators = &engine.actuators;
            let aims = match &build.hardware.carburettor {
                Some(carburettor) => carburettor.mixture(rpm, engine.intake_pressure, 1.0),
                None => (build.ecu.maps_on(actuators.cam_profile).1).get(&[rpm, actuators.reads]),
            };
            let off = engine.exhaust_lambda / aims - 1.0;
            if off.is_finite() && off.abs() > worst.off.abs() {
                worst.off = off;
            }
            worst.knock = worst.knock.max(engine.knock + actuators.retard);
            let directly = engine.fed_directly(&build, rpm);
            let asked = [
                duty(actuators.pulse, rpm),
                engine.fed(&build, rpm).map_or(0.0, |feed| feed.of_limit()),
                directly.map_or(0.0, |feed| feed.of_limit().max(feed.of_window)),
            ];
            for (most, now) in worst.asked.iter_mut().zip(asked) {
                *most = most.max(now);
            }
        }
        worst
    }

    /// What can't bring as much as is asked of it.
    pub fn short(&self) -> Option<&'static str> {
        let names = [
            "injectors",
            "fuel pump",
            "high-pressure pump and direct injectors",
        ];
        // (The first of them the fuel runs out at: past the pump the rest have nothing to give.)
        [1, 2, 0]
            .into_iter()
            .find(|&i| self.asked[i] > 1.0)
            .map(|i| names[i])
    }

    /// Whether anything is wrong.
    pub fn fine(&self) -> bool {
        self.off.abs() < WRONG && self.knock < KNOCKS && self.short().is_none()
    }
}

/// What `build` makes of `fuel`, and whether that's something to be warned of.
pub fn say(build: &EngineBuild, fuel: Grade) -> (bool, String) {
    let suits = Suits::of(build, fuel);
    let (hardware, ecu) = (&build.hardware, &build.ecu);
    let sensed = ecu.model.flex && hardware.flex_sensor && hardware.carburettor.is_none();
    let percent = (suits.off.abs() * 100.0).round();
    let mut said = Vec::new();
    if let Some(what) = suits.short() {
        said.push(format!(
            "Its {what} can't bring as much of this fuel as the engine burns at full throttle."
        ));
    }
    if suits.off > WRONG {
        let why = match hardware.carburettor {
            Some(_) => "The carburettor's jets are too small for it: ",
            None if sensed => "",
            None => "Its ECU doesn't know the fuel and injects too little of it: ",
        };
        said.push(format!(
            "{why}at full throttle the engine runs {percent:.0} % lean, makes less power and wears."
        ));
        if !sensed && hardware.carburettor.is_none() {
            said.push(
                "It would need a flex fuel sensor, an ECU that reads it, and injectors and a fuel \
                 pump for a good third more fuel."
                    .into(),
            );
        }
    } else if suits.off < -WRONG {
        said.push(format!(
            "Its ECU is set up for a fuel with more ethanol and injects too much: it runs \
             {percent:.0} % rich."
        ));
    }
    if suits.knock >= KNOCKS {
        said.push("It knocks at full throttle.".into());
    }
    if !said.is_empty() {
        return (true, said.join(" "));
    }
    let more = FlexControl::counts(fuel.ethanol) > 0.0 && ecu.flex.boost > 0.0;
    let fine = match sensed {
        true if more => {
            "Its flex fuel sensor tells the ECU what's in the tank: the engine runs on any mix of \
             petrol and E85, with more boost and power the more ethanol there is."
        }
        true => {
            "Its flex fuel sensor tells the ECU what's in the tank: the engine runs on any mix of \
             petrol and E85."
        }
        false => "The engine runs well on it.",
    };
    (false, fine.into())
}
