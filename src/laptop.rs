//! The tuning laptop (a gadget in the car, see `items::Gadgets`): with a programmable ECU,
//! the ECU tuning (`ecu_ui::tuning`) while driving, opened from the central menu. The game
//! never changes its car itself: the window edits a draft of the ECU, sends it once a
//! change has settled (`ToServer::LaptopTune`), and the car runs it once the server has put
//! it on (`ToClient::Retuned`, `net::client`'s `take_retune`).

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::car::{Away, Car};
use crate::ecu_ui::{self, EcuPanel};
use crate::items::Gadgets;
use crate::menu::kit::{self, Panel, Place, rank};
use crate::menu::nav::{MenuInput, MenuSet};
use crate::net::Connection;
use crate::physics::engine::ecu::Ecu;

/// A change to the draft is sent once it's been left alone this long (s on `Time<Real>`):
/// a slider stepped along sends once.
const SETTLE: f64 = 0.4;

pub struct LaptopPlugin;

impl Plugin for LaptopPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            crate::net::client::reset::<Laptop>.in_set(crate::net::client::Leaving::Reset),
        );
        app.init_resource::<Laptop>()
            .add_systems(Update, back.in_set(MenuSet::Top))
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// The laptop's window and what it holds between frames.
#[derive(Resource, Default)]
pub struct Laptop {
    pub open: bool,
    panel: EcuPanel,
    /// The ECU as edited (none until the window shows it: then the car's).
    draft: Option<Ecu>,
    /// When the draft last changed, and the draft sent and not yet answered.
    changed: f64,
    sent: Option<Ecu>,
    /// The server's last refusal seen (its time), to go back to the car's ECU once.
    refusal: Option<f64>,
}

impl Laptop {
    /// Opens the window on the car's ECU as it is.
    pub fn show(&mut self) {
        self.open = true;
        self.draft = None;
        self.sent = None;
        self.panel.laptop = true;
    }
}

/// "Back" in the window: the ECU grid's while it has it (a block selected or edited), else
/// it closes.
fn back(mut input: ResMut<MenuInput>, mut laptop: ResMut<Laptop>) {
    if laptop.open && input.take_back() {
        if laptop.panel.takes_back() {
            laptop.panel.back();
        } else {
            laptop.open = false;
        }
    }
}

/// The window, on the right so the road stays in view: the tuning on the draft, sent to
/// the server when it's settled and differs from the car's.
fn window(
    mut contexts: EguiContexts,
    mut laptop: ResMut<Laptop>,
    mut cars: Query<&mut Car>,
    connection: Option<ResMut<Connection>>,
    away: Res<Away>,
    time: Res<Time<Real>>,
) -> Result {
    if !laptop.open {
        return Ok(());
    }
    let (Ok(mut car), Some(mut connection)) = (cars.single_mut(), connection) else {
        laptop.open = false;
        return Ok(());
    };
    // Away from the wheel (a shop's scene) or the laptop taken out: closed.
    if away.0 || !Gadgets::of(&car.setup.build.catalogue, &car.setup.car).laptop {
        laptop.open = false;
        return Ok(());
    }
    let now = time.elapsed_secs_f64();
    let laptop = &mut *laptop;
    let live = car.setup.engine.build.ecu.clone();
    // The server's answer came: nothing waits; refused, the draft is the car's again.
    if laptop.sent.as_ref() == Some(&live) {
        laptop.sent = None;
    }
    let refused = connection.laptop_refused.clone();
    if let Some((_, at)) = &refused
        && laptop.refusal != Some(*at)
    {
        laptop.refusal = Some(*at);
        laptop.draft = Some(live.clone());
        laptop.sent = None;
    }
    let mut draft = laptop.draft.take().unwrap_or_else(|| live.clone());
    let before = draft.clone();
    let model = car.setup.engine.parts.ecu_model();
    let back = laptop.panel.back_label().unwrap_or("Close");
    Panel::new("laptop", "Laptop: ECU tuning")
        .place(Place::Right)
        .rank(rank::WINDOW)
        .width(ecu_ui::WIDTH + 32.0)
        .back(Some(back))
        .show(contexts.ctx_mut()?, |ui| {
            if model.carburettor {
                kit::note(
                    ui,
                    "A carburettor has nothing to plug a laptop into: its jets and advance \
                     are set at a dyno.",
                );
                return;
            }
            if let Some((why, _)) = &refused {
                kit::warning(ui, why);
            }
            if laptop.sent.is_some() || draft != live {
                kit::note(ui, "Sending the tune to the ECU…");
            }
            // The tuning works on the car with the draft in its ECU's place, put back after:
            // the car itself runs what the server put on it.
            // (In an id scope of its own: the notes above come and go.)
            let car = car.bypass_change_detection();
            std::mem::swap(&mut car.setup.engine.build.ecu, &mut draft);
            kit::scoped(ui, "tuning", |ui| {
                ecu_ui::tuning(ui, &mut laptop.panel, car, &mut connection);
            });
            if !model.flashed {
                kit::scoped(ui, "knock", |ui| ecu_ui::knock(ui, car));
                kit::scoped(ui, "egt", |ui| ecu_ui::egt(ui, car));
            }
            std::mem::swap(&mut car.setup.engine.build.ecu, &mut draft);
        });
    if draft != before {
        laptop.changed = now;
    }
    if draft != live
        && laptop.sent.as_ref() != Some(&draft)
        && !laptop.panel.editing()
        && now - laptop.changed >= SETTLE
    {
        connection.laptop_tune(&draft);
        laptop.sent = Some(draft.clone());
    }
    laptop.draft = Some(draft);
    Ok(())
}
