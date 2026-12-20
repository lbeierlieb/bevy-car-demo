//! The central menu (Esc, a pad's Start, or a wheel's menu button): everything a driver
//! may need, also for whoever doesn't know the keys or whose controller lacks a button:
//! reset, the map, the camera, the engine and the parking brake; quick travel; the driving
//! aids, the controls and bindings, force feedback, sound, display, the players online,
//! help.
//! The game goes on while it's open.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::{MonitorSelection, WindowMode};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use super::curve;
use super::kit::{self, Panel, rank};
use super::nav::{MenuInput, MenuSet};
use super::{CHASE_FOVS, DRIVER_FOVS, Display, SIZES, SPEED_FOVS};
use crate::audio::SoundSettings;
use crate::car::{Away, Car, DriverAids, Spectating};
use crate::graphics::{
    Antialiasing, Blur, Buildings, Crops, FRAME_CAPS, Graphics, MirrorResolution, Mirrors,
    Particles, Preset as GraphicsPreset, RESOLUTIONS, Shadows, ViewDistance,
};
use crate::input::{
    self, Action, Capture, Capturing, CurveKind, DEFAULT_THROTTLE_BY_GEAR, GEAR_LIMITS, Gamepads,
    LEAST_THROTTLE_LIMIT, MenuPresses, Nav, Preset, Profile, Taken, WheelConfig, action_value,
};
use crate::net::{Connection, Status};
use crate::shops::ShopKind;
use crate::wheel_base::{ForceFeedback, WheelBase};

pub struct CentralMenuPlugin;

impl Plugin for CentralMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CentralMenu>()
            .add_systems(
                Update,
                (
                    (open_and_back, follow_guide).chain().in_set(MenuSet::Top),
                    open_on_back.in_set(MenuSet::Open),
                ),
            )
            .add_systems(EguiPrimaryContextPass, show);
    }
}

/// The screens of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Main,
    Actions,
    Settings,
    Aids,
    Controls,
    Bindings,
    ForceFeedback,
    Sound,
    Display,
    Graphics,
    Online,
    Trunk,
    Curve(CurveKind),
    ThrottleByGear,
    StickSteering,
    Weather,
}

impl Screen {
    fn title(self) -> &'static str {
        match self {
            Screen::Main => "Menu",
            Screen::Actions => "In-game actions",
            Screen::Settings => "Settings",
            Screen::Aids => "Driving aids",
            Screen::Controls => "Controls",
            Screen::Bindings => "Bindings",
            Screen::ForceFeedback => "Force feedback",
            Screen::Sound => "Sound",
            Screen::Display => "Display",
            Screen::Graphics => "Graphics",
            Screen::Online => "Online",
            Screen::Trunk => "Trunk",
            Screen::Curve(CurveKind::Steer) => "Steering curve",
            Screen::Curve(CurveKind::Throttle) => "Gas curve",
            Screen::Curve(CurveKind::Brake) => "Brake curve",
            Screen::ThrottleByGear => "Throttle on keys by gear",
            Screen::StickSteering => "Stick steering",
            Screen::Weather => "Weather",
        }
    }
}

#[derive(Resource, Default)]
pub struct CentralMenu {
    /// Open, with the screens gone into (the last shown), each with the row to focus
    /// when coming back to it.
    stack: Vec<(Screen, Option<egui::Id>)>,
    /// Focus this row next pass (coming back to a screen).
    refocus: Option<egui::Id>,
    /// Going through the menu buttons one by one to bind them: which is next.
    guide: Option<usize>,
    /// "Clear every binding" was chosen once: the next time clears.
    clearing: bool,
    /// A curve's point is grabbed: "back" puts it back (`cancel_grab`) instead.
    grabbed: bool,
    cancel_grab: bool,
}

impl CentralMenu {
    pub fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    pub fn open(&mut self) {
        self.stack = vec![(Screen::Main, None)];
    }

    pub fn close(&mut self) {
        self.stack.clear();
        self.guide = None;
    }

    fn push(&mut self, screen: Screen, from: Option<egui::Id>) {
        if let Some(top) = self.stack.last_mut() {
            top.1 = from;
        }
        self.stack.push((screen, None));
    }

    fn pop(&mut self) {
        self.stack.pop();
        self.refocus = self.stack.last().and_then(|(_, id)| *id);
    }
}

/// Whether another menu owns the screen (the start menu, the controls screen at the
/// start): then the menu button and "back" aren't the central menu's.
fn others_open(world_menus: &OtherMenus) -> bool {
    world_menus.start.as_ref().is_some_and(|m| m.open)
        || world_menus.intro.as_ref().is_some_and(|i| i.open)
}

#[derive(SystemParam)]
struct OtherMenus<'w> {
    start: Option<Res<'w, crate::online::Menu>>,
    intro: Option<Res<'w, crate::help::Intro>>,
}

/// The menu button opens or closes it; "back" goes back a screen (or cancels a
/// binding).
fn open_and_back(
    mut menu: ResMut<CentralMenu>,
    mut input: ResMut<MenuInput>,
    mut capture: ResMut<Capture>,
    others: OtherMenus,
) {
    if others_open(&others) {
        return;
    }
    if input.take_open() {
        if menu.is_open() {
            menu.close();
            capture.0 = None;
        } else {
            menu.open();
        }
        return;
    }
    if menu.is_open() && input.take_back() {
        if capture.0.is_some() {
            capture.0 = None;
            menu.guide = None;
        } else if menu.grabbed {
            menu.cancel_grab = true;
        } else if menu.stack.len() > 1 {
            menu.pop();
        } else {
            menu.close();
        }
    }
}

/// "Back" that no window took opens the menu.
fn open_on_back(mut menu: ResMut<CentralMenu>, mut input: ResMut<MenuInput>, others: OtherMenus) {
    if !menu.is_open() && !others_open(&others) && input.take_back() {
        menu.open();
    }
}

/// Binding the menu buttons one after the other: once one is bound, the next.
fn follow_guide(mut menu: ResMut<CentralMenu>, mut capture: ResMut<Capture>) {
    let Some(next) = menu.guide else {
        return;
    };
    if capture.0.is_some() {
        return;
    }
    if next < Nav::ALL.len() {
        capture.0 = Some(Capturing::new(Action::Menu(Nav::ALL[next])));
        menu.guide = Some(next + 1);
    } else {
        menu.guide = None;
    }
}

/// The driving's state the main screen shows and acts on.
#[derive(SystemParam)]
struct Driving<'w, 's> {
    cars: Query<'w, 's, &'static Car>,
    spectating: Option<Res<'w, Spectating>>,
    away: Res<'w, Away>,
    presses: ResMut<'w, MenuPresses>,
    shops: Option<Res<'w, crate::shops::Shops>>,
    catalogue: Option<Res<'w, crate::catalogue::Current>>,
    logs: Option<ResMut<'w, crate::logs::view::Viewer>>,
    laptop: Option<ResMut<'w, crate::laptop::Laptop>>,
}

#[derive(SystemParam)]
struct Settings<'w> {
    aids: ResMut<'w, DriverAids>,
    sound: ResMut<'w, SoundSettings>,
    display: ResMut<'w, Display>,
    graphics: ResMut<'w, Graphics>,
}

#[derive(SystemParam)]
struct Wheel<'w, 's> {
    config: ResMut<'w, WheelConfig>,
    capture: ResMut<'w, Capture>,
    taken: ResMut<'w, Taken>,
    gamepads: Gamepads<'w, 's>,
    base: Res<'w, WheelBase>,
    ffb: ResMut<'w, ForceFeedback>,
}

#[derive(SystemParam)]
struct Online<'w> {
    connection: Option<ResMut<'w, Connection>>,
    start: Option<ResMut<'w, crate::online::Menu>>,
    intro: Option<ResMut<'w, crate::help::Intro>>,
    event: Option<ResMut<'w, crate::events::lobby::EventState>>,
    terrain: Option<Res<'w, crate::terrain::Terrain>>,
    travel: Option<ResMut<'w, super::travel::QuickTravel>>,
    real: Res<'w, Time<Real>>,
}

#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    mut contexts: EguiContexts,
    mut menu: ResMut<CentralMenu>,
    mut driving: Driving,
    mut settings: Settings,
    mut wheel: Wheel,
    mut online: Online,
    mut windows: Query<&mut Window>,
) -> Result {
    // What a binding took from other controls is said until the bindings are left.
    if !matches!(menu.stack.last(), Some((Screen::Bindings, _))) && wheel.taken.0.is_some() {
        wheel.taken.0 = None;
    }
    let Some(&(screen, _)) = menu.stack.last() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    if let Some(id) = menu.refocus.take() {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let back = if menu.stack.len() > 1 {
        "Back"
    } else {
        "Close"
    };
    let width = match screen {
        Screen::Bindings => 560.0,
        Screen::Controls | Screen::Curve(_) => 520.0,
        _ => 460.0,
    };
    let focused = ctx.memory(|m| m.focused());
    let mut go = None;
    menu.grabbed = false;
    Panel::new("central menu", screen.title())
        .rank(rank::CENTRAL)
        .width(width)
        .choose(screen != Screen::Weather)
        .back(Some(back))
        .show(ctx, |ui| match screen {
            Screen::Main => go = main(ui, &mut menu, &mut online, &mut commands),
            Screen::Actions => {
                go = actions(ui, &mut menu, &mut driving, &wheel.config, &mut online)
            }
            Screen::Trunk => trunk(ui, &driving),
            Screen::Settings => {
                for screen in [
                    Screen::Aids,
                    Screen::Controls,
                    Screen::Sound,
                    Screen::Display,
                    Screen::Graphics,
                ] {
                    if kit::submenu(ui, screen.title()).clicked() {
                        go = Some(screen);
                    }
                }
            }
            Screen::Aids => aids(ui, &mut settings),
            Screen::Controls => go = controls(ui, &mut wheel.config),
            Screen::Bindings => go = bindings(ui, &mut menu, &mut wheel),
            Screen::ForceFeedback => force_feedback(ui, &mut wheel),
            Screen::Sound => sound(ui, &mut settings),
            Screen::Display => display(ui, &mut settings, &mut windows),
            Screen::Graphics => graphics(ui, &mut settings.graphics),
            Screen::Online => {
                let has_car = driving.cars.single().is_ok();
                let why_not = (online.connection.as_deref())
                    .and_then(|c| crate::watching::why_not(c, driving.away.0, has_car));
                if online_screen(ui, &mut online, &mut commands, why_not) {
                    menu.close();
                }
            }
            Screen::Curve(kind) => curve_screen(ui, &mut menu, &mut wheel, kind),
            Screen::ThrottleByGear => throttle_by_gear(ui, &mut wheel.config),
            Screen::StickSteering => stick_steering(ui, &mut wheel.config),
            Screen::Weather => super::forecast::screen(
                ui,
                (online.connection.as_deref()).and_then(|c| c.weather.as_ref()),
                online.real.elapsed_secs_f64(),
            ),
        });
    if let Some(next) = go {
        menu.push(next, focused);
        // The new screen starts at its first row (rows on different screens can share
        // egui's ids, which would keep the focus where it was).
        if let Some(id) = focused {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
    Ok(())
}

/// The main screen: the in-game actions and settings, an event's round, online and help.
/// Its parts that come and go (watching, quick travel, the weather, a round's rows) are
/// each in a scope of its own id, as is everything after them, so no row's id depends on
/// what's shown above it (a focused row would lose the focus when one came or went).
fn main(
    ui: &mut egui::Ui,
    menu: &mut CentralMenu,
    online: &mut Online,
    commands: &mut Commands,
) -> Option<Screen> {
    let mut go = None;
    // Watching another player: back to our car first.
    kit::scoped(ui, "watching", |ui| {
        if let Some(connection) = &mut online.connection
            && let Some(following) = &connection.following
        {
            let name = (connection.players.get(&following.player).cloned()).unwrap_or_default();
            if kit::button(ui, &format!("Stop watching {name}")).clicked() {
                crate::watching::watch(connection, None);
                menu.close();
            }
        }
    });
    kit::scoped(ui, "screens", |ui| {
        for screen in [Screen::Actions, Screen::Settings] {
            if kit::submenu(ui, screen.title()).clicked() {
                go = Some(screen);
            }
        }
    });
    // Quick travel, where the server has places to fly to (not in an event's round).
    kit::scoped(ui, "travel", |ui| {
        if let (Some(connection), Some(travel)) = (&online.connection, &mut online.travel)
            && !connection.travel.is_empty()
            && !connection.in_private_round()
            && kit::button(ui, "Quick travel").clicked()
        {
            travel.show();
            menu.close();
        }
    });
    // The weather now, and the forecast behind it.
    kit::scoped(ui, "weather", |ui| {
        if let Some(known) = online.connection.as_ref().and_then(|c| c.weather) {
            let now = known.now(online.real.elapsed_secs_f64());
            let shown = super::forecast::summary(&now);
            if kit::submenu_with(ui, Screen::Weather.title(), &shown).clicked() {
                go = Some(Screen::Weather);
            }
        }
    });
    // In an event's round under way: the rows the server has for here (what it is,
    // starting a time trial again), and leaving (as the round's rules call it).
    kit::scoped(ui, "round", |ui| {
        if let (Some(connection), Some(state)) = (&mut online.connection, &mut online.event)
            && connection.in_private_round()
            && let Some(view) = connection.view.clone()
        {
            use crate::events::view::CENTRAL;
            for (row, act) in crate::events::menus::rows_in(ui, &view.central) {
                connection.menu_act(CENTRAL, 0, row, act);
                menu.close();
            }
            let leave = view.rules.leave.as_deref().unwrap_or("Leave");
            let left = kit::scoped(ui, "leave", |ui| kit::button(ui, leave).clicked());
            if left {
                crate::events::lobby::leave(connection, state);
                menu.close();
            }
        }
    });
    kit::scoped(ui, "rest", |ui| rest(ui, menu, online, commands, &mut go));
    go
}

/// The main screen's rows after the round's: money, online, help and quitting.
fn rest(
    ui: &mut egui::Ui,
    menu: &mut CentralMenu,
    online: &mut Online,
    commands: &mut Commands,
    go: &mut Option<Screen>,
) {
    let joined = online
        .connection
        .as_ref()
        .is_some_and(|c| matches!(c.status, Status::Joined { .. }));
    if joined && let Some(connection) = &online.connection {
        kit::section(ui, "Money");
        kit::info(
            ui,
            "In your wallet",
            &crate::trade::euros(connection.owned.money),
        );
    }
    if joined {
        kit::section(ui, "Online");
        let count = online
            .connection
            .as_ref()
            .map_or(0, |c| c.players.len() + 1);
        let label = format!("Players ({count})");
        if kit::submenu(ui, &label).clicked() {
            *go = Some(Screen::Online);
        }
    } else if online.connection.is_none()
        && !cfg!(target_arch = "wasm32")
        && let Some(start) = &mut online.start
    {
        kit::section(ui, "Online");
        if kit::button(ui, "Join a server").clicked() {
            start.open = true;
            menu.close();
        }
    }
    kit::section(ui, "Help");
    if let Some(intro) = &mut online.intro
        && kit::button_with(ui, "Quick start", "H").clicked()
    {
        intro.open = true;
        menu.close();
    }
    let about = online
        .terrain
        .as_deref()
        .map(crate::terrain::Terrain::about);
    kit::note(ui, about.unwrap_or(crate::terrain::ABOUT_GERACH));
    ui.add_space(8.0);
    // Back to the start menu (the game is closed from there).
    if online.connection.is_some() && kit::button(ui, "Quit").clicked() {
        crate::net::client::leave(commands);
        menu.close();
    }
}

/// What the profile in use has bound to an action, for a row's right side.
fn bound(config: &WheelConfig, action: Action) -> String {
    config.profile().labels(action).join(", ")
}

/// "N was Horn's; Horn is now unbound."
fn taken_note(input: &str, from: &[Action]) -> String {
    let names: Vec<String> = from.iter().map(|a| a.label()).collect();
    match names.as_slice() {
        [one] => format!("{input} was {one}'s; {one} is now unbound."),
        [first @ .., last] => format!(
            "{input} was {}'s and {last}'s; they are now unbound.",
            first.join("'s, ")
        ),
        [] => String::new(),
    }
}

/// Things to do while driving, also for a controller without the buttons: reset, the
/// map, the camera.
fn actions(
    ui: &mut egui::Ui,
    menu: &mut CentralMenu,
    driving: &mut Driving,
    config: &WheelConfig,
    online: &mut Online,
) -> Option<Screen> {
    let car = driving.cars.single().ok();
    // (Whether R does anything here is the server's call: the event's rules.)
    let can_reset = car.is_some()
        && !driving.away.0
        && (driving.spectating.as_deref()).is_none_or(|s| s.0.is_none());
    // Without a car (in the garage park's hall) there's nothing to reset or look
    // at from the driver's seat.
    if car.is_some() {
        let reset = ui
            .add_enabled_ui(can_reset, |ui| {
                kit::button_with(
                    ui,
                    "Reset the car (helicopter)",
                    &bound(config, Action::Reset),
                )
            })
            .inner;
        if reset.clicked() {
            driving.presses.press(Action::Reset);
            menu.close();
        }
    }
    if kit::button_with(ui, "Map", &bound(config, Action::Map)).clicked() {
        driving.presses.press(Action::Map);
        menu.close();
    }
    if car.is_some()
        && kit::button_with(ui, "Chase or driver's view", &bound(config, Action::View)).clicked()
    {
        driving.presses.press(Action::View);
        menu.close();
    }
    // ECU logs: one of the car (a programmable ECU's), and the saved ones.
    if let Some(viewer) = &mut driving.logs {
        let recording = (online.connection.as_ref()).is_some_and(|c| c.logging.recording.is_some());
        let label = if recording {
            "Stop the ECU log"
        } else {
            "Start an ECU log"
        };
        if car.is_some() && kit::button_with(ui, label, &bound(config, Action::Log)).clicked() {
            driving.presses.press(Action::Log);
            menu.close();
        }
        if kit::button(ui, "ECU logs").clicked() {
            viewer.show(false);
            menu.close();
        }
    }
    // The ECU tuning on the laptop in the car (a programmable ECU's maps, while driving).
    if let (Some(car), Some(laptop)) = (car, &mut driving.laptop)
        && crate::items::Gadgets::of(&car.setup.build.catalogue, &car.setup.car).laptop
        && kit::button(ui, "ECU tuning on the laptop").clicked()
    {
        laptop.show();
        menu.close();
    }
    // What's in the trunk, to look at anywhere (loading it is at the shops that keep parts).
    let mut go = None;
    if let (Some(car), Some(_)) = (car, &driving.catalogue) {
        let count = car.setup.cargo.len();
        let carried = match count {
            0 => "empty".to_string(),
            1 => "1 part".to_string(),
            n => format!("{n} parts"),
        };
        if kit::submenu_with(ui, "Look in the trunk", &carried).clicked() {
            go = Some(Screen::Trunk);
        }
    }
    // The special rescue: a car that can't drive on, to the nearest gas station or car
    // workshop (whether it goes is the server's call too).
    let (Some(car), Some(connection)) = (car, online.connection.as_deref_mut()) else {
        return go;
    };
    kit::section(ui, "Special rescue");
    let stranded = can_reset && car.stranded();
    let p = car.body.position.xz();
    for kind in [ShopKind::Gas, ShopKind::Car] {
        let list = driving
            .shops
            .as_ref()
            .map_or(&[][..], |shops| &shops.list[..]);
        let nearest = (list.iter().enumerate())
            .filter(|(_, placed)| placed.shop.kind == kind)
            .min_by(|(_, a), (_, b)| a.marker.distance(p).total_cmp(&b.marker.distance(p)));
        let Some((i, placed)) = nearest else {
            continue;
        };
        let label = format!("To {}", placed.shop.name);
        let far = format!("{:.1} km", placed.marker.distance(p) / 1000.0);
        let go = ui
            .add_enabled_ui(stranded, |ui| kit::button_with(ui, &label, &far))
            .inner;
        if go.clicked() {
            connection.say(&crate::net::protocol::ToServer::Rescue { to: i as u16 });
            menu.close();
        }
    }
    kit::note(
        ui,
        "For a car that can't drive on (its engine wrecked or missing, its tank empty, its \
         drive shafts broken, a wheel missing): the rescue helicopter takes it to the \
         nearest gas station or parts shop.",
    );
    go
}

/// What's in the trunk of the car driven (`trunk::look_inside`).
fn trunk(ui: &mut egui::Ui, driving: &Driving) {
    let car = driving.cars.single().ok();
    match (car, &driving.catalogue) {
        (Some(car), Some(catalogue)) => {
            crate::trunk::look_inside(ui, &catalogue.0, &car.setup.cargo);
        }
        _ => kit::note(ui, "No car."),
    }
}

fn toggle_fullscreen(windows: &mut Query<&mut Window>) {
    for mut window in windows.iter_mut() {
        window.mode = match window.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
}

fn aids(ui: &mut egui::Ui, settings: &mut Settings) {
    let aids = &mut settings.aids;
    let mut tc = aids.traction_control;
    kit::toggle(ui, "Traction control", &mut tc);
    kit::note(
        ui,
        "Eases the throttle when the driven wheels spin: full throttle on a key would \
         just spin the wheels of anything strong.",
    );
    let mut abs = aids.abs;
    kit::toggle(ui, "ABS", &mut abs);
    kit::note(
        ui,
        "Eases the brakes before a wheel locks, so the car still steers while braking.",
    );
    if (tc, abs) != (aids.traction_control, aids.abs) {
        aids.traction_control = tc;
        aids.abs = abs;
        aids.save();
    }
}

/// A throttle limit as a slider shows it ("Off" at 100 %).
fn limit_shown(most: f32) -> String {
    if most >= 1.0 {
        "Off".to_string()
    } else {
        format!("{:.0} %", most * 100.0)
    }
}

/// The profile's throttle limits in a row: first, second and the rest when the rest are
/// alike ("60 / 80 / 100 %"), otherwise all six.
fn limits_shown(limits: &[f32; GEAR_LIMITS]) -> String {
    let shown = if limits[2..].iter().all(|&most| most == limits[2]) {
        &limits[..3]
    } else {
        &limits[..]
    };
    let percents: Vec<String> = (shown.iter())
        .map(|most| format!("{:.0}", most * 100.0))
        .collect();
    format!("{} %", percents.join(" / "))
}

/// The profile's throttle limit in each gear, for a throttle on keys.
fn throttle_by_gear(ui: &mut egui::Ui, config: &mut WheelConfig) {
    let names = ["1st gear", "2nd gear", "3rd gear", "4th gear", "5th gear"];
    for gear in 0..GEAR_LIMITS {
        let name = names.get(gear).copied().unwrap_or("6th gear and up");
        let mut most = config.profile().throttle_by_gear[gear];
        let range = LEAST_THROTTLE_LIMIT..=1.0;
        if kit::slider(ui, name, &mut most, range, 0.05, limit_shown).changed() {
            config.profile_mut().throttle_by_gear[gear] = most;
        }
    }
    if kit::button(ui, "Back to the defaults").clicked() {
        config.profile_mut().throttle_by_gear = DEFAULT_THROTTLE_BY_GEAR;
    }
    kit::note(
        ui,
        "Keys only know full or nothing: this makes a full press give less in the low \
         gears, so the car pulls away without spinning its wheels. Reverse is limited as \
         first. Holding full power gives all of it. A pedal or trigger is never limited.",
    );
}

/// How the profile's stick steers: its settings, or that its steering axis is a wheel
/// without force feedback.
fn stick_steering(ui: &mut egui::Ui, config: &mut WheelConfig) {
    use crate::input::filter::{
        STICK_MOST_DEADZONE, STICK_MOST_OUTER, STICK_RATES, STICK_REACHES, StickSteering,
    };
    let profile = config.profile_mut();
    kit::toggle(
        ui,
        "Steering is a wheel without force feedback",
        &mut profile.plain_wheel,
    );
    if profile.plain_wheel {
        kit::note(
            ui,
            "The wheel turns the front wheels directly, as a force feedback wheel does, \
             with no dead zones. Set its steering curve to linear.",
        );
        return;
    }
    let stick = &mut profile.stick;
    kit::slider(
        ui,
        "Full push turns to",
        &mut stick.reach,
        STICK_REACHES,
        0.05,
        |v| format!("{:.0} % of the peak grip angle", v * 100.0),
    );
    kit::slider(
        ui,
        "Turning speed",
        &mut stick.rate,
        STICK_RATES,
        0.5,
        |v| format!("{v:.1} locks/s"),
    );
    let percent = |v: f32| format!("{:.0} %", v * 100.0);
    kit::slider(
        ui,
        "Dead zone",
        &mut stick.deadzone,
        0.0..=STICK_MOST_DEADZONE,
        0.01,
        percent,
    );
    kit::slider(
        ui,
        "Dead zone at the rim",
        &mut stick.outer,
        0.0..=STICK_MOST_OUTER,
        0.01,
        percent,
    );
    if kit::button(ui, "Back to the defaults").clicked() {
        *stick = StickSteering::default();
    }
    kit::note(
        ui,
        "Let go, the front wheels point straight ahead. Full push turns them as far as \
         their tires grip best right now (the slip angle of the most grip; past 100 % they \
         go beyond it, scrubbing), never past full lock; in between as far as the stick \
         is pushed. The wheels turn no faster than the turning speed.",
    );
    kit::note(
        ui,
        "Only for a stick: a force feedback wheel always steers directly. The dead zone \
         takes the whole stick's push, so pushing it ahead doesn't steer.",
    );
}

/// The profile in use (and its name), its bindings, force feedback, and the keys that
/// are always the same.
fn controls(ui: &mut egui::Ui, config: &mut WheelConfig) -> Option<Screen> {
    let mut go = None;
    let names: Vec<String> = config.profiles.iter().map(|p| p.name.clone()).collect();
    let mut active = config.active;
    if kit::choice(ui, "Profile in use", &mut active, &names).changed() {
        config.active = active;
    }
    let label = format!("Bindings of \"{}\"", config.profile().name);
    if kit::submenu(ui, &label).clicked() {
        go = Some(Screen::Bindings);
    }
    if kit::submenu(ui, Screen::ForceFeedback.title()).clicked() {
        go = Some(Screen::ForceFeedback);
    }
    kit::note(
        ui,
        "Four profiles to switch between: the first is the keyboard's, the others start \
         empty, say one for a gamepad and one for a wheel. Only the one in use drives.",
    );
    kit::section(ui, "The profile's name");
    let mut name = config.profile().name.clone();
    if kit::text_field(ui, &mut name, "Name", 1).changed() && !name.trim().is_empty() {
        config.profile_mut().name = name.replace(['\n', '\r'], " ");
    }
    kit::section(ui, "Always");
    for (keys, what) in [
        ("Esc", "Menu"),
        ("H", "Quick start"),
        ("T", "Chat (on a server)"),
        ("1 / 2", "Gizmos / telemetry"),
        ("F11", "Fullscreen"),
        ("Left-drag, scroll", "Look around, zoom"),
    ] {
        kit::info(ui, what, keys);
    }
    kit::note(
        ui,
        "A gamepad works the menus as it is: the D-pad moves, A chooses, B goes back, \
         Start opens this menu.",
    );
    go
}

fn bindings(ui: &mut egui::Ui, menu: &mut CentralMenu, wheel: &mut Wheel) -> Option<Screen> {
    let mut go = None;
    let Wheel {
        config,
        capture,
        taken,
        gamepads,
        base,
        ..
    } = wheel;
    let names = gamepads.names();
    if names.is_empty() {
        kit::note(ui, "No wheel or gamepad connected.");
    } else {
        kit::note(ui, &format!("Connected: {}", names.join(", ")));
    }
    kit::note(
        ui,
        "Choose a row, then press the key or move the control: it replaces what the row had. \
         Left or a right-click clears a row; back cancels.",
    );
    if kit::button(ui, "Set up the menu buttons, one by one").clicked() {
        capture.0 = None;
        menu.guide = Some(0);
    }
    let listening = capture.0.as_ref().map(|c| c.action);
    let mut section = "";
    for action in Action::ALL {
        let group = match action {
            Action::Steer
            | Action::SteerLeft
            | Action::SteerRight
            | Action::Throttle
            | Action::FullThrottle
            | Action::Brake
            | Action::Clutch => "Driving",
            Action::Handbrake | Action::ShiftUp | Action::ShiftDown | Action::Gate(_) => {
                "Brake and gears"
            }
            Action::Menu(_) => "Menus (the keyboard's arrows, Enter and Esc always work)",
            _ => "Other",
        };
        if group != section {
            section = group;
            kit::section(ui, group);
        }
        let detail = if listening == Some(action) {
            match action {
                Action::Steer => "turn the wheel or push the stick left…".to_string(),
                Action::LookSide => "push the stick fully left…".to_string(),
                Action::LookUp => "push the stick fully up…".to_string(),
                Action::Gate(_) => "move the lever into the gate and out…".to_string(),
                _ if action.analog() => "press it fully, then release…".to_string(),
                _ => "press and release it…".to_string(),
            }
        } else {
            let names = bound(config, action);
            if names.is_empty() {
                "—".to_string()
            } else {
                let shown = match action_value(config, gamepads, action) {
                    Some(v) if action.whole_axis() => format!("  {:+.0} %", v * 100.0),
                    Some(v) if action.analog() && v > 0.0 => format!("  {:.0} %", v * 100.0),
                    Some(v) if v > 0.5 => "  ●".to_string(),
                    _ => String::new(),
                };
                format!("{names}{shown}")
            }
        };
        let response = kit::button_with(ui, &action.label(), &detail);
        if response.clicked() {
            capture.0 = Some(Capturing::new(action));
            menu.guide = None;
        }
        let left = kit::focused(ui, &response) && ui.input(|i| i.key_pressed(egui::Key::ArrowLeft));
        if (left || response.secondary_clicked()) && listening.is_none() {
            config.unbind(action);
        }
        // Scoped: the note coming and going doesn't shift the ids of the rows below.
        kit::scoped(ui, &format!("taken {action:?}"), |ui| {
            if let Some((bound, input, from)) = &taken.0
                && *bound == action
            {
                kit::warning(ui, &taken_note(input, from));
            }
        });
        if action == Action::FullThrottle {
            let shown = limits_shown(&config.profile().throttle_by_gear);
            if kit::submenu_with(ui, Screen::ThrottleByGear.title(), &shown).clicked() {
                go = Some(Screen::ThrottleByGear);
            }
        }
    }
    kit::section(ui, "The whole profile");
    if kit::button(ui, "Fill it with the keyboard's defaults").clicked() {
        config.profile_mut().bindings = Profile::keyboard().bindings;
    }
    let clear = if menu.clearing {
        "Really clear every binding?"
    } else {
        "Clear every binding"
    };
    if kit::button(ui, clear).clicked() {
        if menu.clearing {
            config.profile_mut().bindings.clear();
        }
        menu.clearing ^= true;
    }
    kit::section(ui, "Wheel");
    kit::info(
        ui,
        "Rotation range",
        &format!("{:.0}°, the car's", base.wheel),
    );
    match (base.applied, base.actual) {
        (Some(range), _) => kit::note(
            ui,
            &format!("Wheel base set to {range:.0}° (restored on exit)"),
        ),
        (None, Some(actual)) => kit::note(
            ui,
            &format!(
                "Wheel base is at {actual:.0}° and can't be changed: soft lock at the car's range"
            ),
        ),
        (None, None) => {
            kit::slider(
                ui,
                "Wheel base set to",
                &mut config.base_range,
                180.0..=2880.0,
                10.0,
                |v| format!("{v:.0}°"),
            );
            kit::note(
                ui,
                "The game can't read the base's range: set it to what the base is set to. Past the car's range, force feedback holds the wheel (soft lock).",
            );
        }
    }
    kit::slider(
        ui,
        "Pedal dead zone",
        &mut config.deadzone,
        0.0..=0.15,
        0.01,
        |v| format!("{:.0} %", v * 100.0),
    );
    kit::section(ui, "Curves");
    for kind in CurveKind::ALL {
        let shown = Preset::of(config.profile().curves.get(kind)).map_or("Your own", Preset::name);
        if kit::submenu_with(ui, Screen::Curve(kind).title(), shown).clicked() {
            go = Some(Screen::Curve(kind));
        }
    }
    kit::note(
        ui,
        "For the profile in use: how far a stick, trigger or pedal is pushed against what \
         it asks for. Linear for a wheel and pedals; a force feedback wheel always steers \
         linearly.",
    );
    let shown = if config.profile().plain_wheel {
        "A wheel".to_string()
    } else {
        format!("{:.0} % of peak grip", config.profile().stick.reach * 100.0)
    };
    if kit::submenu_with(ui, Screen::StickSteering.title(), &shown).clicked() {
        go = Some(Screen::StickSteering);
    }
    kit::toggle(
        ui,
        "Countersteer help",
        &mut config.profile_mut().countersteer_help,
    );
    kit::note(
        ui,
        "Keys or a stick steered against a slide turn the wheels just far enough to \
         steady the car, so it doesn't swing the other way. Hold on and it turns that \
         way as usual. Never for a wheel.",
    );
    go
}

/// One of the profile's curves, drawn and edited.
fn curve_screen(ui: &mut egui::Ui, menu: &mut CentralMenu, wheel: &mut Wheel, kind: CurveKind) {
    let live = input::push_value(&wheel.config, &wheel.gamepads, kind.action());
    // Edited on a copy, so the settings only count as changed (and get saved) when they are.
    let mut curve = wheel.config.profile().curves.get(kind).clone();
    let cancel = std::mem::take(&mut menu.cancel_grab);
    let edited = curve::editor(ui, kind.key(), &mut curve, live, cancel);
    menu.grabbed = edited.grabbed;
    if edited.changed {
        *wheel.config.profile_mut().curves.get_mut(kind) = curve;
    }
    if kit::button_with(ui, "Back to the default", kind.default_preset().name()).clicked() {
        *wheel.config.profile_mut().curves.get_mut(kind) = kind.default_preset().curve();
    }
    kit::note(
        ui,
        match kind {
            CurveKind::Steer => {
                "Across: how far the steering is pushed; up: how far the front wheels \
                 turn. Lower in the middle is finer around straight ahead. Not for a force \
                 feedback wheel, which always steers 1:1."
            }
            CurveKind::Throttle => {
                "Across: how far the gas is pushed; up: how far it opens. Lower early is \
                 finer at part throttle."
            }
            CurveKind::Brake => {
                "Across: how far the brake is pushed; up: how hard it brakes. Lower early is \
                 easier to trail off."
            }
        },
    );
}

fn force_feedback(ui: &mut egui::Ui, wheel: &mut Wheel) {
    let Wheel { config, ffb, .. } = wheel;
    let mut on = config.ffb_enabled;
    if kit::toggle(ui, "Force feedback", &mut on).changed() {
        config.ffb_enabled = on;
    }
    let Some(device) = ffb.device.clone() else {
        kit::note(
            ui,
            &match &ffb.problem {
                Some(problem) => format!("No force feedback: {problem}"),
                None => "No force feedback device: bind the steering to a wheel.".into(),
            },
        );
        return;
    };
    kit::note(ui, &format!("On {device}"));
    kit::slider(ui, "Strength", &mut config.ffb_gain, 0.0..=1.0, 0.05, |v| {
        format!("{:.0} %", v * 100.0)
    });
    kit::slider(ui, "Road feel", &mut config.ffb_road, 0.0..=5.0, 0.1, |v| {
        format!("{v:.1}")
    });
    kit::note(
        ui,
        "How strongly bumps and the driven front wheels' tugs come through, against the \
         steady pull of the tires: 1 is as they make it.",
    );
    kit::note(
        ui,
        "Turn up your base's damper (e.g. NDP on Fanatec) for a calmer wheel.",
    );
    let side = if ffb.level >= 0.0 { "left" } else { "right" };
    let clipping = if ffb.level.abs() > 0.99 {
        "  clipping: lower the strength"
    } else {
        ""
    };
    kit::info(
        ui,
        "Force now",
        &format!("{:.0} % {side}{clipping}", ffb.level.abs() * 100.0),
    );
    if kit::button(ui, "Test: push left").clicked() {
        ffb.test_push();
    }
    let mut invert = config.ffb_invert;
    if kit::toggle(ui, "Reverse direction", &mut invert).changed() {
        config.ffb_invert = invert;
    }
    kit::note(
        ui,
        "Turn this on if the test pushes the wheel to the right.",
    );
}

fn sound(ui: &mut egui::Ui, settings: &mut Settings) {
    let sound = &mut settings.sound;
    let percent = |v: f32| format!("{:.0} %", v * 100.0);
    if let Some(on) = kit::edited(sound.on, |on| kit::toggle(ui, "Sound", on)) {
        sound.on = on;
    }
    let edit = |v: &mut f32| kit::slider(ui, "Volume", v, 0.0..=1.0, 0.05, percent);
    if let Some(volume) = kit::edited(sound.volume, edit) {
        sound.volume = volume;
    }
    let edit = |v: &mut f32| kit::slider(ui, "Ambience", v, 0.0..=1.0, 0.05, percent);
    if let Some(ambience) = kit::edited(sound.ambience, edit) {
        sound.ambience = ambience;
    }
    kit::note(ui, "The sounds of the world around you, under the volume.");
}

fn display(ui: &mut egui::Ui, settings: &mut Settings, windows: &mut Query<&mut Window>) {
    let percent = |v: f32| format!("{:.0} %", v * 100.0);
    let edit = |v: &mut f32| kit::slider(ui, "Size of menus and text", v, SIZES, 0.05, percent);
    if let Some(size) = kit::edited(settings.display.ui_size, edit) {
        settings.display.ui_size = size;
    }
    kit::note(
        ui,
        "Everything grows with the window; this scales it on top (the window's height \
         sets 100 %).",
    );
    let degrees = |v: f32| format!("{v:.0}°");
    let edit =
        |v: &mut f32| kit::slider(ui, "Field of view (driver)", v, DRIVER_FOVS, 1.0, degrees);
    if let Some(fov) = kit::edited(settings.display.driver_fov, edit) {
        settings.display.driver_fov = fov;
    }
    let edit = |v: &mut f32| kit::slider(ui, "Field of view (chase)", v, CHASE_FOVS, 1.0, degrees);
    if let Some(fov) = kit::edited(settings.display.chase_fov, edit) {
        settings.display.chase_fov = fov;
    }
    let wider = |v: f32| {
        if v > 0.0 {
            format!("+{v:.0}°")
        } else {
            "Off".into()
        }
    };
    let edit = |v: &mut f32| kit::slider(ui, "Wider with speed (chase)", v, SPEED_FOVS, 1.0, wider);
    if let Some(wider) = kit::edited(settings.display.speed_fov, edit) {
        settings.display.speed_fov = wider;
    }
    kit::note(
        ui,
        "The view's height in degrees (vertical), as field of view calculators give it. \
         The chase view can widen from town speed to motorway speed, for the sense of speed.",
    );
    if !cfg!(target_arch = "wasm32") {
        let mut full = windows
            .iter()
            .any(|window| !matches!(window.mode, WindowMode::Windowed));
        if kit::toggle(ui, "Fullscreen", &mut full).changed() {
            toggle_fullscreen(windows);
        }
    }
    // Kept with the graphics settings (`graphics.cfg`), which apply them.
    let mut new = *settings.graphics;
    if !cfg!(target_arch = "wasm32") {
        kit::toggle(ui, "Vsync", &mut new.vsync);
        kit::pick(
            ui,
            "Frame rate limit",
            &mut new.frame_cap,
            &FRAME_CAPS,
            |cap| cap.map_or("Off".into(), |fps| format!("{fps} fps")),
        );
    }
    kit::toggle(ui, "Show frame rate", &mut new.show_fps);
    if new != *settings.graphics {
        *settings.graphics = new;
    }
}

fn graphics(ui: &mut egui::Ui, graphics: &mut ResMut<Graphics>) {
    let mut new = **graphics;
    // The presets, and "Custom" while the settings are at none of them.
    let mut preset = GraphicsPreset::of(&new);
    let mut presets: Vec<Option<GraphicsPreset>> =
        GraphicsPreset::ALL.into_iter().map(Some).collect();
    if preset.is_none() {
        presets.push(None);
    }
    if kit::pick(ui, "Preset", &mut preset, &presets, |p| {
        p.map_or("Custom", GraphicsPreset::name).into()
    }) && let Some(preset) = preset
    {
        new = preset.applied(new);
    }
    kit::pick(
        ui,
        "Shadows",
        &mut new.shadows,
        &[Shadows::Off, Shadows::Low, Shadows::Medium, Shadows::High],
        |s| {
            match s {
                Shadows::Off => "Off",
                Shadows::Low => "Low",
                Shadows::Medium => "Medium",
                Shadows::High => "High",
            }
            .into()
        },
    );
    kit::pick(
        ui,
        "Antialiasing",
        &mut new.antialiasing,
        &[Antialiasing::Off, Antialiasing::Fxaa, Antialiasing::Msaa],
        |a| {
            match a {
                Antialiasing::Off => "Off",
                Antialiasing::Fxaa => "FXAA",
                Antialiasing::Msaa => "MSAA 4×",
            }
            .into()
        },
    );
    kit::pick(
        ui,
        "View distance",
        &mut new.view,
        &[ViewDistance::Near, ViewDistance::Far],
        |v| {
            match v {
                ViewDistance::Near => "Near",
                ViewDistance::Far => "Far",
            }
            .into()
        },
    );
    kit::pick(
        ui,
        "Render resolution",
        &mut new.resolution,
        &RESOLUTIONS,
        |p| p.map_or("By the display".into(), |p| format!("{p} %")),
    );
    kit::pick(
        ui,
        "Tire smoke, dirt and rain",
        &mut new.particles,
        &Particles::ALL,
        |p| p.name().into(),
    );
    kit::pick(ui, "Buildings", &mut new.buildings, &Buildings::ALL, |b| {
        b.name().into()
    });
    kit::pick(ui, "Water", &mut new.water, &Buildings::ALL, |w| {
        w.name().into()
    });
    kit::toggle(ui, "Trees in the wind", &mut new.trees_sway);
    kit::pick(ui, "Crops", &mut new.crops, &Crops::ALL, |c| {
        c.name().into()
    });
    kit::pick(ui, "Mirrors", &mut new.mirrors, &Mirrors::ALL, |m| {
        m.name().into()
    });
    kit::pick(
        ui,
        "Mirror resolution",
        &mut new.mirror_resolution,
        &MirrorResolution::ALL,
        |r| r.name().into(),
    );
    // In the browser not with MSAA (`Blur::drawn`).
    if !(cfg!(target_arch = "wasm32") && new.antialiasing == Antialiasing::Msaa) {
        kit::pick(ui, "Motion blur", &mut new.motion_blur, &Blur::ALL, |b| {
            b.name().into()
        });
    }
    kit::toggle(ui, "Post-processing", &mut new.post);
    kit::note(
        ui,
        "Shadows, multisampling, a far view and a high resolution cost the most. FXAA \
         smooths edges cheaply. Post-processing (the colour grade and the lamps' glow) \
         is one cheap pass; switch it off if the browser struggles. Each mirror draws the \
         world once more from the driver's seat. Motion blur blurs what moves past fast; in the browser not with MSAA.",
    );
    if new != **graphics {
        **graphics = new;
    }
}

/// Who's on the server with their pings (choose one to watch them drive, unless
/// `why_not`), and leaving it. Returns whether the menu closes (we left, or watch).
fn online_screen(
    ui: &mut egui::Ui,
    online: &mut Online,
    commands: &mut Commands,
    why_not: Option<&str>,
) -> bool {
    let Some(connection) = &mut online.connection else {
        return false;
    };
    let Status::Joined { you } = connection.status else {
        return false;
    };
    let ping = |id| (connection.pings.get(&id)).map_or(String::new(), |ms| format!("{ms} ms"));
    let event = |id| {
        (connection.busy.get(&id))
            .and_then(|&e| connection.events.get(usize::from(e)))
            .map_or(String::new(), |event| format!("{}   ", event.name))
    };
    let name = online.start.as_ref().map_or("", |m| m.name());
    kit::info(
        ui,
        &format!("You: {name}"),
        &format!("{}{}", event(you), ping(you)),
    );
    let mut watch = None;
    let watching = connection.following.as_ref().map(|f| f.player);
    ui.add_enabled_ui(why_not.is_none(), |ui| {
        for (&id, name) in &connection.players {
            let label = if watching == Some(id) {
                format!("{name} (watching)")
            } else {
                name.clone()
            };
            if kit::button_with(ui, &label, &format!("{}{}", event(id), ping(id))).clicked() {
                watch = Some(id);
            }
        }
    });
    if connection.players.is_empty() {
        kit::note(ui, "Nobody else is here.");
    } else if let Some(why) = why_not {
        kit::note(ui, &format!("Choose a player to watch them drive. {why}."));
    } else {
        kit::note(ui, "Choose a player to watch them drive.");
    }
    if let Some(id) = watch {
        crate::watching::watch(connection, Some(id));
        return true;
    }
    ui.add_space(8.0);
    if kit::button(ui, "Leave the server").clicked() {
        crate::net::client::leave(commands);
        return true;
    }
    false
}
