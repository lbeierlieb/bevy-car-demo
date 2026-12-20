//! Working the menus with six buttons (up, down, left, right, choose, back) and a menu
//! button, from any device: the keyboard (arrows, Enter, Esc), any gamepad (D-pad, South,
//! East, Start; no setup) and buttons bound to the menu actions (the profile's Menus mode;
//! the menu button is the Driving mode's, see `input::Mode`). No axes: pedals
//! report as sticks too, and a clutch held halfway scrolled the menus.
//!
//! The directions and "choose" go to egui as arrow keys and Enter, so egui's own focus
//! moves between the widgets (sliders take left and right) and the focused one is
//! clicked. A menu claims the focus with `claim` (the highest rank shown wins), the
//! focused widget gets a ring and is scrolled into view, and while a menu is shown
//! (focus or not) no key or wheel button reaches the driving. "Back" and the menu button are
//! `MenuInput`'s, taken by whichever menu is on top (see `MenuSet`). "Close menu" backs
//! out of everything open at once (`MenuInput::closing`).

use bevy::input::InputSystems;
use bevy::input::mouse::{AccumulatedMouseMotion, MouseButton};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiInput, EguiPreUpdateSet, PrimaryEguiContext, egui};

use bevy::input::gamepad::GamepadInput;

use crate::input::{Capture, Input, JustBound, Nav, WheelConfig, WheelInput};

/// "Close menu" backs out for at most this many frames (each window open takes "back"
/// as long as it is: a shop's screens one a frame).
const CLOSE_FRAMES: u8 = 30;

/// A held direction repeats after this long, then this often (s).
const REPEAT_DELAY: f32 = 0.4;
const REPEAT_EVERY: f32 = 0.08;

/// The pad buttons a menu uses unless the driving has them bound.
const PAD_CONFIRM: GamepadButton = GamepadButton::South;
const PAD_BACK: GamepadButton = GamepadButton::East;
const PAD_MENU: GamepadButton = GamepadButton::Start;

pub struct NavPlugin;

impl Plugin for NavPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuInput>()
            .init_resource::<MenuFocus>()
            .configure_sets(
                Update,
                (MenuSet::Top, MenuSet::Windows, MenuSet::Open).chain(),
            )
            .add_systems(Update, (install, end_closing.after(MenuSet::Open)))
            .add_systems(
                PreUpdate,
                (
                    focus_state.before(crate::input::ReadWheel),
                    read.after(crate::input::ReadWheel)
                        .after(InputSystems)
                        .before(crate::ui::Shield),
                    hand_to_egui
                        .after(read)
                        .after(EguiPreUpdateSet::ProcessInput)
                        .before(EguiPreUpdateSet::BeginPass),
                ),
            );
    }
}

/// Who handles "back" and the menu button first: the menu on top (the central menu, the
/// controls screen), then the windows (shops, lobbies, the map), then what opens the
/// central menu with a "back" nobody took.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MenuSet {
    Top,
    Windows,
    Open,
}

/// The device last used, for the prompts and the focus ring.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Device {
    #[default]
    Keyboard,
    Mouse,
    Pad,
    Wheel,
}

/// This frame's menu buttons, from every device.
#[derive(Resource, Default, Debug)]
pub struct MenuInput {
    /// Directions pressed this frame, held ones repeating: up, down, left, right.
    pub pressed: [bool; 4],
    /// The same from pads and bindings only, which go to egui as arrows (egui has the
    /// keyboard's own).
    pushed: [bool; 4],
    /// The directions held, ±1 (x right, y down).
    pub held: Vec2,
    /// The same from pads and the wheel's menu buttons only (the keyboard's arrows steer
    /// the car where nothing has the focus: the map).
    pub pad_held: Vec2,
    /// "Choose" pressed this frame.
    pub confirm: bool,
    /// "Back" pressed this frame and not yet taken (see `take_back`).
    back: bool,
    /// A pad's or the wheel's "back" while a text field is typed in: Esc for it.
    escape: bool,
    /// The menu button pressed and not yet taken.
    open: bool,
    /// "Close menu" is backing out of everything open: frames left (see `closing`), and
    /// whether something took "back" this frame.
    closing: u8,
    closed: bool,
    /// Zooming (the map): the pad's shoulder buttons and triggers (as buttons), -1 out to
    /// 1 in.
    pub zoom: f32,
    pub device: Device,
    /// How long each direction has been held, and when it last fired.
    hold: [(f32, f32); 4],
    /// How long each direction held by a pad or a binding has been held, and when it
    /// last fired (these go to egui as arrows; the keyboard's own arrows are egui's).
    pad_hold: [(f32, f32); 4],
}

impl MenuInput {
    /// "Back", if pressed and nobody took it yet; or "Close menu" backing out of
    /// everything: then every window open takes it, frame after frame, until none is.
    pub fn take_back(&mut self) -> bool {
        if std::mem::take(&mut self.back) {
            return true;
        }
        if self.closing > 0 {
            self.closed = true;
            return true;
        }
        false
    }

    /// "Back" pressed, never "Close menu" (for what isn't a menu: watching a player).
    pub fn take_pressed_back(&mut self) -> bool {
        std::mem::take(&mut self.back)
    }

    /// "Close menu" is backing out of everything open: a menu with screens closes whole
    /// (and says so, `closed_one`).
    pub fn closing(&self) -> bool {
        self.closing > 0
    }

    /// Something was closed by "Close menu" this frame: it goes on next frame.
    pub fn closed_one(&mut self) {
        self.closed = true;
    }

    /// "Back" pressed (as `read` has it).
    #[cfg(test)]
    pub(crate) fn press_back(&mut self) {
        self.back = true;
    }

    /// Starts "Close menu" (as its button does).
    pub fn close_all(&mut self) {
        self.closing = CLOSE_FRAMES;
        self.closed = false;
    }

    /// The menu button, if pressed and nobody took it yet.
    pub fn take_open(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }

    pub fn up(&self) -> bool {
        self.pressed[0]
    }

    pub fn left(&self) -> bool {
        self.pressed[2]
    }

    pub fn right(&self) -> bool {
        self.pressed[3]
    }
}

/// Whether a menu is shown (then keys and wheel buttons work it and don't drive, even
/// with nothing in it focused), and whether a text field has the focus (then Esc is the
/// field's, not "back"). From the last egui pass.
#[derive(Resource, Default, Debug)]
pub struct MenuFocus {
    pub active: bool,
    pub text: bool,
}

/// What the egui callbacks keep between passes (in the context's memory).
#[derive(Clone, Default)]
struct Scopes {
    /// The menus shown in the last pass and in this one: (rank, layer).
    last: Vec<(u8, egui::LayerId)>,
    this: Vec<(u8, egui::LayerId)>,
    /// The widget that had the focus in the last pass, and in the one before.
    focused: Option<egui::Id>,
    previous: Option<egui::Id>,
    /// The menu holding the focus in this pass (the top one that claimed it so far).
    holder: Option<egui::LayerId>,
    /// The focus moved since the last pass: scroll to it.
    scroll: bool,
    /// The device last used: no ring while it's the mouse.
    device: Device,
}

/// The device the menus were last worked with.
pub fn device(ctx: &egui::Context) -> Device {
    ctx.data_mut(|d| d.get_temp::<Scopes>(scopes_id()).unwrap_or_default().device)
}

fn scopes_id() -> egui::Id {
    egui::Id::new("menu scopes")
}

/// Changes what the callbacks keep.
fn scopes_mut(ctx: &egui::Context) -> ScopesGuard<'_> {
    let scopes = ctx.data_mut(|d| d.get_temp(scopes_id()).unwrap_or_default());
    ScopesGuard { ctx, scopes }
}

struct ScopesGuard<'a> {
    ctx: &'a egui::Context,
    scopes: Scopes,
}

impl std::ops::Deref for ScopesGuard<'_> {
    type Target = Scopes;
    fn deref(&self) -> &Scopes {
        &self.scopes
    }
}

impl std::ops::DerefMut for ScopesGuard<'_> {
    fn deref_mut(&mut self) -> &mut Scopes {
        &mut self.scopes
    }
}

impl Drop for ScopesGuard<'_> {
    fn drop(&mut self) {
        let scopes = std::mem::take(&mut self.scopes);
        self.ctx.data_mut(|d| d.insert_temp(scopes_id(), scopes));
    }
}

/// Hooks into egui's passes: each pass starts by scrolling a newly focused widget into
/// view and ends by drawing the ring round the focused one.
fn install(mut contexts: EguiContexts, mut done: Local<bool>) -> Result {
    if *done {
        return Ok(());
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return Ok(());
    };
    *done = true;
    hook(ctx);
    Ok(())
}

/// Adds the hooks to egui's passes.
pub(crate) fn hook(ctx: &egui::Context) {
    ctx.on_begin_pass(
        "menu focus",
        std::sync::Arc::new(|ui: &mut egui::Ui| {
            let ctx = ui.ctx();
            let focused = ctx.memory(|m| m.focused());
            let mut scopes: Scopes = ctx.data_mut(|d| d.get_temp(scopes_id()).unwrap_or_default());
            scopes.last = std::mem::take(&mut scopes.this);
            scopes.holder = None;
            // A newly focused widget is scrolled into view by its menu (`claim`).
            scopes.scroll = focused != scopes.focused;
            scopes.previous = std::mem::replace(&mut scopes.focused, focused);
            ctx.data_mut(|d| d.insert_temp(scopes_id(), scopes));
        }),
    );
    ctx.on_end_pass(
        "menu focus",
        std::sync::Arc::new(|ui: &mut egui::Ui| {
            let ctx = ui.ctx();
            let scopes: Scopes = ctx.data_mut(|d| d.get_temp(scopes_id()).unwrap_or_default());
            if scopes.device == Device::Mouse {
                return;
            }
            let Some(response) = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
            else {
                return;
            };
            if !scopes
                .this
                .iter()
                .any(|(_, layer)| *layer == response.layer_id)
            {
                return;
            }
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("focus ring"),
            ));
            // Only what's in view of it (a row half scrolled out of its list).
            if !response.interact_rect.is_positive() {
                return;
            }
            let painter = painter.with_clip_rect(response.interact_rect.expand(6.0));
            painter.rect_stroke(
                response.rect.expand(2.5),
                7.0,
                egui::Stroke::new(2.5, super::ACCENT),
                egui::StrokeKind::Outside,
            );
        }),
    );
}

/// Called by a menu at the start of its contents: it's a menu of this rank (the central
/// menu outranks a shop's window), and if it ranks highest of those shown, the focus is
/// kept in it (given to its first widget when it's elsewhere). A text field being typed
/// in elsewhere (the chat) keeps the focus.
pub fn claim(ui: &egui::Ui, rank: u8) {
    let ctx = ui.ctx();
    let layer = ui.layer_id();
    let mut scopes: Scopes = ctx.data_mut(|d| d.get_temp(scopes_id()).unwrap_or_default());
    scopes.this.push((rank, layer));
    let top = scopes.last.iter().max_by_key(|(rank, _)| *rank).copied();
    let on_top = top.is_none_or(|(top_rank, top_layer)| top_layer == layer || rank > top_rank);
    if on_top {
        scopes.holder = Some(layer);
    }
    ctx.data_mut(|d| d.insert_temp(scopes_id(), scopes));
    if !on_top {
        return;
    }
    let focused = ctx.memory(|m| m.focused());
    let response = focused.and_then(|id| ctx.read_response(id));
    let here = response.as_ref().is_some_and(|r| r.layer_id == layer);
    // A widget not drawn yet (asked for the focus, as coming back to a screen asks for
    // the row gone into) keeps it: if it doesn't turn up, egui drops the focus at the
    // end of the pass and the next claim hands it on.
    let unknown = focused.is_some() && response.is_none();
    if here || unknown || (focused.is_some() && ctx.text_edit_focused()) {
        return;
    }
    // egui's arrows look for the next widget in every layer: one outside the menu (which
    // shouldn't be focusable, see `kit::mouse_button`) gives the focus back to the row it
    // came from, rather than the first row (the list thrown back to its top).
    let came_from = scopes_mut(ctx).previous;
    let from_here = came_from
        .and_then(|id| ctx.read_response(id))
        .is_some_and(|r| r.layer_id == layer);
    if response.is_some()
        && from_here
        && let Some(id) = came_from
    {
        ctx.memory_mut(|m| m.request_focus(id));
        return;
    }
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
        m.move_focus(egui::FocusDirection::Next);
    });
    // egui gives the first widget the focus in this pass: the Enter that opened the menu
    // (going into a shop's scene) would choose it too. (Not on a panel's very first
    // showing, an invisible sizing pass, but on every one after.)
    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
}

/// A widget of the menu holding the focus takes it when the mouse is pressed on it. egui
/// gives the focus to nothing on a click (only text fields take it), so a click left the
/// menu without a focus and `claim` gave it to the first row, scrolling the list to the
/// top. Widgets outside a menu that claimed (watching's bar) never take it:
/// a focus there would keep the keys from the driving.
pub fn take_pressed(ui: &egui::Ui, response: &egui::Response) {
    let ctx = ui.ctx();
    if !response.is_pointer_button_down_on() || ctx.memory(|m| m.has_focus(response.id)) {
        return;
    }
    let holder = ctx.data_mut(|d| d.get_temp::<Scopes>(scopes_id()).unwrap_or_default().holder);
    if holder == Some(ui.layer_id()) {
        response.request_focus();
    }
}

/// While a text field has the focus, a press anywhere outside it ends the typing. (egui's
/// own rule, dropping the focus on a click outside the focused widget, is off: a click on
/// a menu's background or the world behind it took the focus from a menu's row and the
/// menu gave it to its first row; `style` sets `SurrenderFocusOn::Never`.)
pub fn drop_on_press_outside(ui: &egui::Ui, response: &egui::Response) {
    let ctx = ui.ctx();
    let focused = ctx.memory(|m| m.has_focus(response.id));
    if focused && ctx.input(|i| i.pointer.any_pressed()) && !response.hovered() {
        ctx.memory_mut(|m| m.surrender_focus(response.id));
    }
}

/// Called at the start of a menu's scrolling list: a widget in it that got the focus since
/// the last pass is scrolled into view (a scroll area only takes what's asked inside it).
pub fn follow_focus(ui: &egui::Ui) {
    let ctx = ui.ctx();
    let layer = ui.layer_id();
    let Some(response) = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    if response.layer_id == layer && std::mem::take(&mut scopes_mut(ctx).scroll) {
        response.scroll_to_me(None);
    }
}

/// Whether a menu is shown and whether a text field has the focus, from the last pass.
fn focus_state(mut contexts: EguiContexts, mut state: ResMut<MenuFocus>) -> Result {
    let Ok(ctx) = contexts.ctx_mut() else {
        return Ok(());
    };
    let focus = focus_of(ctx);
    if (state.active, state.text) != (focus.active, focus.text) {
        *state = focus;
    }
    Ok(())
}

/// The menus' hold on the input after the last pass: a menu shown (one that claimed)
/// takes the buttons whether or not a widget of it has the focus. A screen with nothing
/// to choose (the weather) has none, and its "back" must still be back, not the driving
/// job of the same button.
fn focus_of(ctx: &egui::Context) -> MenuFocus {
    let scopes: Scopes = ctx.data_mut(|d| d.get_temp(scopes_id()).unwrap_or_default());
    MenuFocus {
        active: !scopes.this.is_empty(),
        text: ctx.text_edit_focused(),
    }
}

/// The menu buttons of every device into `MenuInput`.
#[allow(clippy::too_many_arguments)]
fn read(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    pads: Query<(&Name, &Gamepad)>,
    wheel: Res<WheelInput>,
    config: Res<WheelConfig>,
    capture: Res<Capture>,
    focus: Res<MenuFocus>,
    map: Option<Res<crate::map::MapView>>,
    mut input: ResMut<MenuInput>,
) {
    let mut held = [false; 4];
    let mut pad_held = [false; 4];
    let (mut confirm, mut back, mut open, mut zoom) = (false, false, false, 0.0);
    let mut close = false;
    let mut device = None;
    // The keyboard: egui reads the arrows and Enter itself; Esc is "back" (unless it's a
    // text field's).
    let arrows = [
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
    ];
    for (i, key) in arrows.into_iter().enumerate() {
        held[i] |= keys.pressed(key);
    }
    if keys.just_pressed(KeyCode::Escape) && !focus.text {
        back = true;
    }
    if keys.get_just_pressed().next().is_some() {
        device = Some(Device::Keyboard);
    }
    if motion.delta.length_squared() > 4.0 || mouse.get_just_pressed().next().is_some() {
        device = Some(Device::Mouse);
    }
    // Pads, while nothing is being bound: their standard buttons, in a menu always, else
    // unless the profile in use does something with them there (B mustn't open the menu
    // while it's the handbrake, nor the D-pad move the map twice).
    let capturing = capture.0.is_some();
    let profile = config.profile();
    let map_open = map.is_some_and(|map| map.open);
    for (name, pad) in pads.iter().filter(|_| !capturing) {
        let bound = |button: GamepadButton| {
            let input = Input::Pad(GamepadInput::Button(button));
            !focus.active && profile.drives_with(name, input, map_open)
        };
        let pressed = |button| pad.digital().just_pressed(button) && !bound(button);
        let down = |button| pad.digital().pressed(button) && !bound(button);
        let dpad = [
            GamepadButton::DPadUp,
            GamepadButton::DPadDown,
            GamepadButton::DPadLeft,
            GamepadButton::DPadRight,
        ];
        for (i, button) in dpad.into_iter().enumerate() {
            held[i] |= down(button);
            pad_held[i] |= down(button);
        }
        confirm |= pressed(PAD_CONFIRM);
        back |= pressed(PAD_BACK);
        open |= pressed(PAD_MENU);
        let zoom_in = down(GamepadButton::RightTrigger) || down(GamepadButton::RightTrigger2);
        let zoom_out = down(GamepadButton::LeftTrigger) || down(GamepadButton::LeftTrigger2);
        zoom += f32::from(u8::from(zoom_in)) - f32::from(u8::from(zoom_out));
        if pad.digital().get_just_pressed().next().is_some() {
            device = Some(Device::Pad);
        }
    }
    // The buttons bound to the menu actions (`read_wheel` says which count now), and
    // the menu button (driving's).
    if !capturing {
        let dirs = [Nav::Up, Nav::Down, Nav::Left, Nav::Right];
        for (i, nav) in dirs.into_iter().enumerate() {
            held[i] |= wheel.nav_down(nav);
            pad_held[i] |= wheel.nav_down(nav);
        }
        confirm |= wheel.nav_pressed(Nav::Confirm);
        back |= wheel.nav_pressed(Nav::Back);
        close |= wheel.nav_pressed(Nav::Close);
        open |= wheel.menu;
        if Nav::ALL.into_iter().any(|nav| wheel.nav_pressed(nav)) || wheel.menu {
            device = Some(Device::Wheel);
        }
    }
    // Pressed this frame, or held long enough to repeat: all of them, and those egui
    // doesn't have from the keyboard already.
    let dt = time.delta_secs();
    let pressed = repeat(&mut input.hold, held, dt);
    let pushed = repeat(&mut input.pad_hold, pad_held, dt);
    let digital = |held: [bool; 4]| {
        Vec2::new(
            f32::from(u8::from(held[3])) - f32::from(u8::from(held[2])),
            f32::from(u8::from(held[1])) - f32::from(u8::from(held[0])),
        )
    };
    input.pressed = pressed;
    input.pushed = pushed;
    input.held = digital(held);
    input.pad_held = digital(pad_held);
    input.confirm = confirm;
    // Typing, "back" is the field's (the keyboard's Esc goes to it anyway).
    input.escape = back && focus.text;
    input.back = back && !focus.text;
    input.open = open;
    if close {
        input.close_all();
    }
    input.zoom = zoom.clamp(-1.0, 1.0);
    if let Some(device) = device {
        input.device = device;
    }
}

/// Which directions fire this frame: on the press, then repeating once held long enough.
fn repeat(hold: &mut [(f32, f32); 4], held: [bool; 4], dt: f32) -> [bool; 4] {
    let mut pressed = [false; 4];
    for i in 0..4 {
        let (since, fired) = &mut hold[i];
        if !held[i] {
            *since = 0.0;
            continue;
        }
        if *since == 0.0 {
            pressed[i] = true;
            *fired = 0.0;
        } else if *since >= REPEAT_DELAY && *since - *fired >= REPEAT_EVERY {
            pressed[i] = true;
            *fired = *since;
        } else if *since < REPEAT_DELAY {
            *fired = *since;
        }
        *since += dt.max(1e-4);
    }
    pressed
}

/// "Close menu" goes on while something took "back" this frame (and for at most
/// `CLOSE_FRAMES`): once nothing is open, it's over.
pub(crate) fn end_closing(mut input: ResMut<MenuInput>) {
    if input.closing == 0 {
        return;
    }
    input.closing = if std::mem::take(&mut input.closed) {
        input.closing - 1
    } else {
        0
    };
}

/// The pads' and wheel's directions and "choose" go to egui as arrow keys and Enter (the
/// keyboard's own go there anyway); whether to ring the focus follows the device.
fn hand_to_egui(
    input: Res<MenuInput>,
    (capture, just): (Res<Capture>, Res<JustBound>),
    mut contexts: EguiContexts,
    mut egui_input: Query<&mut EguiInput, With<PrimaryEguiContext>>,
) -> Result {
    let Ok(ctx) = contexts.ctx_mut() else {
        return Ok(());
    };
    ctx.data_mut(|d| {
        let scopes = d.get_temp_mut_or_default::<Scopes>(scopes_id());
        scopes.device = input.device;
    });
    let Ok(mut egui_input) = egui_input.single_mut() else {
        return Ok(());
    };
    // A key being bound is the binding's, not the menu's (Enter would choose the row and
    // start binding again).
    if capture.0.is_some() || just.0 {
        egui_input
            .events
            .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        return Ok(());
    }
    // Only Enter chooses: egui would click the focused widget on Space too (typing a
    // space comes as text, which stays).
    egui_input.events.retain(|e| {
        !matches!(
            e,
            egui::Event::Key {
                key: egui::Key::Space,
                ..
            }
        )
    });
    let arrows = [
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::ArrowLeft,
        egui::Key::ArrowRight,
    ];
    let mut keys_out = Vec::new();
    // The keyboard's arrows are egui's already (repeating as the system repeats them).
    for (i, key) in arrows.into_iter().enumerate() {
        if input.pushed[i] {
            keys_out.push(key);
        }
    }
    if input.confirm {
        keys_out.push(egui::Key::Enter);
    }
    if input.escape {
        keys_out.push(egui::Key::Escape);
    }
    for key in keys_out {
        for pressed in [true, false] {
            egui_input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Action, Binding, Reported, WheelConfig};
    use bevy::ecs::system::RunSystemOnce;

    fn world(config: WheelConfig) -> World {
        let mut world = World::new();
        world.insert_resource(config);
        world.init_resource::<crate::wheel_base::WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<Capture>();
        world.init_resource::<MenuFocus>();
        world.init_resource::<MenuInput>();
        world.init_resource::<crate::map::MapView>();
        world.init_resource::<Time>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<AccumulatedMouseMotion>();
        world
    }

    /// A frame of the menus' input: the wheel read, then the menu buttons, then the
    /// frame's presses over.
    fn frame(world: &mut World) {
        world.run_system_once(crate::input::read_wheel).unwrap();
        world.run_system_once(read).unwrap();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        let mut pads = world.query::<&mut Gamepad>();
        for mut pad in pads.iter_mut(world) {
            pad.digital_mut().clear();
        }
    }

    fn button(world: &mut World, pad: Entity, button: GamepadButton, down: bool) {
        let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
        if down {
            gamepad.digital_mut().press(button);
        } else {
            gamepad.digital_mut().release(button);
        }
        let value = f32::from(u8::from(down));
        gamepad
            .analog_mut()
            .set(GamepadInput::Button(button), value);
        let input = GamepadInput::Button(button);
        world.resource_mut::<Reported>().insert(pad, input, value);
    }

    fn tap(world: &mut World, pad: Entity, which: GamepadButton) {
        button(world, pad, which, true);
        frame(world);
    }

    fn focus(world: &mut World, active: bool) {
        world.resource_mut::<MenuFocus>().active = active;
    }

    /// A wheel with the menu button and the six (the guide's), some of them driving too:
    /// in a menu they work it (to egui as arrows and Enter, and back), outside one the
    /// menu button opens it and the others drive. (The menus' rule: every menu usable
    /// with them.)
    #[test]
    fn six_buttons_and_the_menu_button_work_the_menus() {
        let mut config = WheelConfig {
            active: 2,
            ..default()
        };
        let on = |n| Binding {
            device: "Wheel".into(),
            input: Input::Pad(GamepadInput::Button(GamepadButton::Other(n))),
            rest: 0.0,
            full: 1.0,
        };
        for (n, nav) in (1..).zip(Nav::GUIDE) {
            config.bind(Action::Menu(nav), on(n));
        }
        config.bind(Action::ShiftUp, on(2));
        config.bind(Action::Handbrake, on(7));
        let mut world = world(config);
        let wheel = world.spawn((Name::new("Wheel"), Gamepad::default())).id();
        let other = GamepadButton::Other;
        tap(&mut world, wheel, other(1));
        assert!(world.resource_mut::<MenuInput>().take_open());
        button(&mut world, wheel, other(1), false);
        focus(&mut world, true);
        frame(&mut world);
        for (i, n) in (2..=5).enumerate() {
            tap(&mut world, wheel, other(n));
            let input = world.resource::<MenuInput>();
            assert!(input.pushed[i] && input.pressed[i], "{i}");
            assert_eq!(input.device, Device::Wheel);
            button(&mut world, wheel, other(n), false);
            frame(&mut world);
        }
        tap(&mut world, wheel, other(6));
        assert!(world.resource::<MenuInput>().confirm);
        tap(&mut world, wheel, other(7));
        assert!(world.resource_mut::<MenuInput>().take_back());
        assert!(!world.resource::<WheelInput>().handbrake_toggle);
        for n in [6, 7] {
            button(&mut world, wheel, other(n), false);
        }
        frame(&mut world);
        // Out of the menu, up is a shift up and the handbrake's button no "back".
        focus(&mut world, false);
        tap(&mut world, wheel, other(2));
        tap(&mut world, wheel, other(7));
        let input = world.resource::<MenuInput>();
        assert!(!input.pushed[0] && !input.back);
        assert!(world.resource::<WheelInput>().handbrake_toggle);
    }

    /// A menu shown with nothing in it to focus (the central menu's weather screen): a
    /// pad's button that is both the handbrake and "back" goes back, and doesn't pull the
    /// handbrake. With no menu shown it's the handbrake again.
    #[test]
    fn back_works_in_a_menu_with_nothing_focused() {
        let mut config = WheelConfig {
            active: 2,
            ..default()
        };
        let east = Binding {
            device: "Pad".into(),
            input: Input::Pad(GamepadInput::Button(GamepadButton::East)),
            rest: 0.0,
            full: 1.0,
        };
        config.bind(Action::Handbrake, east.clone());
        config.bind(Action::Menu(Nav::Back), east);
        let mut world = world(config);
        let pad = world.spawn((Name::new("Pad"), Gamepad::default())).id();
        let ctx = egui::Context::default();
        super::super::style(&ctx);
        hook(&ctx);
        let pass = |menu: bool| {
            let _ = ctx.run_ui(egui::RawInput::default(), |root| {
                if menu {
                    crate::menu::kit::Panel::new("test", "Weather").show(root.ctx(), |ui| {
                        crate::menu::kit::note(ui, "Nothing to choose here.");
                    });
                }
            });
            focus_of(&ctx)
        };
        for _ in 0..3 {
            pass(true);
        }
        let focus = pass(true);
        assert!(ctx.memory(|m| m.focused()).is_none(), "nothing to focus");
        assert!(focus.active && !focus.text);
        world.insert_resource(focus);
        tap(&mut world, pad, GamepadButton::East);
        assert!(world.resource_mut::<MenuInput>().take_back());
        assert!(!world.resource::<WheelInput>().handbrake_toggle);
        button(&mut world, pad, GamepadButton::East, false);
        frame(&mut world);
        // The menu gone (back closed it), the same button pulls the handbrake.
        world.insert_resource(pass(false));
        tap(&mut world, pad, GamepadButton::East);
        assert!(!world.resource_mut::<MenuInput>().take_back());
        assert!(world.resource::<WheelInput>().handbrake_toggle);
    }

    /// Lock-out: with every binding cleared, the keyboard's arrows and Esc (and Enter,
    /// which egui reads itself) and a pad's D-pad, A, B and Start still work the menus,
    /// B also where the profile brakes with it.
    #[test]
    fn the_menu_keys_and_a_pads_buttons_always_work() {
        let mut config = WheelConfig::default();
        config.profile_mut().bindings.clear();
        let mut world = world(config);
        focus(&mut world, true);
        let keys = |world: &mut World, key| {
            world.resource_mut::<ButtonInput<KeyCode>>().press(key);
            frame(world);
            world.resource_mut::<ButtonInput<KeyCode>>().release(key);
        };
        keys(&mut world, KeyCode::ArrowDown);
        let input = world.resource::<MenuInput>();
        assert_eq!(input.held, Vec2::Y);
        assert_eq!(input.pushed, [false; 4], "egui has the keyboard's own");
        keys(&mut world, KeyCode::Escape);
        assert!(world.resource_mut::<MenuInput>().take_back());
        let pad = world.spawn((Name::new("Pad"), Gamepad::default())).id();
        world.resource_mut::<WheelConfig>().bind(
            Action::Handbrake,
            Binding {
                device: "Pad".into(),
                input: Input::Pad(GamepadInput::Button(GamepadButton::East)),
                rest: 0.0,
                full: 1.0,
            },
        );
        tap(&mut world, pad, GamepadButton::DPadUp);
        assert!(world.resource::<MenuInput>().pushed[0]);
        tap(&mut world, pad, GamepadButton::South);
        assert!(world.resource::<MenuInput>().confirm);
        tap(&mut world, pad, GamepadButton::East);
        assert!(world.resource_mut::<MenuInput>().take_back());
        tap(&mut world, pad, GamepadButton::Start);
        assert!(world.resource_mut::<MenuInput>().take_open());
    }

    /// "Close menu" backs out of everything: "back" for whoever takes it, frame after
    /// frame, then it's over (and no "back" is left over to open the menu).
    #[test]
    fn close_menu_backs_out_until_nothing_is_open() {
        let mut input = MenuInput::default();
        input.close_all();
        assert!(input.closing());
        let mut world = World::new();
        world.insert_resource(input);
        for _ in 0..3 {
            assert!(world.resource_mut::<MenuInput>().take_back());
            world.run_system_once(end_closing).unwrap();
        }
        world.run_system_once(end_closing).unwrap();
        let mut input = world.resource_mut::<MenuInput>();
        assert!(!input.closing() && !input.take_back());
        // A real "back" isn't one of the closing's.
        input.close_all();
        assert!(!input.take_pressed_back());
    }
}
