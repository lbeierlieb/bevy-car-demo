//! The driver's controls: keys, and steering wheel, pedals, shifter and gamepads through
//! Bevy's gamepad input. Bindings are kept in four profiles to switch between (the first
//! is the keyboard's defaults, the second an Xbox controller's, the others start empty:
//! say one for a wheel); each control takes one input (a key, or an input on a device by
//! name, or on any standard gamepad: `ANY_PAD`). A
//! profile's actions are in three modes (`Mode`: driving, the menus, the map), and an
//! input belongs to one action per mode: a button can shift up while driving and move
//! down in the menus.
//! The profiles and the wheel's settings are saved to a small text file, so they only
//! have to be set up once.

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::gamepad::{
    AxisSettings, ButtonAxisSettings, GamepadInput, GamepadSettings, RawGamepadEvent,
};
use bevy::input::keyboard::KeyboardInput;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::wheel_base::WheelBase;

pub mod curve;
pub mod filter;
pub use curve::{Curve, Preset};

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(WheelConfig::load())
            .init_resource::<WheelInput>()
            .init_resource::<Capture>()
            .init_resource::<JustBound>()
            .init_resource::<Taken>()
            .init_resource::<MenuPresses>()
            .init_resource::<Reported>()
            .init_resource::<StandardPads>()
            .add_systems(
                PreUpdate,
                (
                    unfilter_gamepads,
                    sort_pads,
                    track_reported,
                    capture,
                    (read_wheel, press_from_menus).chain().in_set(ReadWheel),
                )
                    .chain()
                    .after(bevy::input::InputSystems)
                    // Before a menu with the focus takes the keys away.
                    .before(crate::ui::Shield),
            )
            .add_systems(Last, save_changes);
    }
}

/// Where the wheel's input is read (`WheelInput`), in `PreUpdate`.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ReadWheel;

/// Something the driver does, which a wheel, pedal or shifter input can be bound to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// Steering by an axis (a wheel, a stick): straight to the front wheels.
    Steer,
    /// Steering by keys or buttons: the front wheels turn towards full lock at a rate.
    SteerLeft,
    SteerRight,
    Throttle,
    /// Held: the throttle isn't limited (the driving aids' most throttle).
    FullThrottle,
    Brake,
    Clutch,
    Handbrake,
    ShiftUp,
    ShiftDown,
    /// An H-shifter gate: -1 for reverse, 1..=6 forward. Held while the lever is in it.
    Gate(i8),
    Ignition,
    Reset,
    View,
    /// Held: the camera looks backwards.
    LookBack,
    /// Looking around by an axis (a stick): left and right, up and down, back to the front
    /// when let go.
    LookSide,
    LookUp,
    /// Opens the map (`MapClose` closes it).
    Map,
    /// Goes into the shop or event whose marker the car is stopped on
    /// (`shops::DiscChoice`).
    GoIn,
    /// Starts or stops recording an ECU log (see `logs`).
    Log,
    /// The indicator stalk, left and right, and the hazard switch (see `car::Indicators`).
    IndicateLeft,
    IndicateRight,
    Hazards,
    /// The horn, held to honk (see `items::Horn`).
    Horn,
    /// Held: the chase camera's distance zooms in or out (as the scroll wheel does).
    ZoomIn,
    ZoomOut,
    /// A menu button: opening the central menu (driving), or moving, choosing, going back
    /// and closing in menus.
    Menu(Nav),
    /// The map's own (`Mode::Map`, only while it's open): held zooms and moves,
    /// setting the destination, closing it.
    MapZoomIn,
    MapZoomOut,
    MapUp,
    MapDown,
    MapLeft,
    MapRight,
    /// The place in the map's middle is the destination (`map::directions`), or isn't any more.
    MapDestination,
    MapClose,
}

/// Which bindings of a profile count when (see `read_wheel`): an input is bound to one
/// action per mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Mode {
    /// Always, except that keys and buttons don't drive while a menu is shown, and
    /// an input bound in the map's mode does only that while the map is open.
    Driving,
    /// While a menu is shown; outside one, an input that does nothing else.
    Menus,
    /// While the map is open (and no menu is shown).
    Map,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Driving, Mode::Menus, Mode::Map];

    pub fn title(self) -> &'static str {
        match self {
            Mode::Driving => "Driving",
            Mode::Menus => "Menus",
            Mode::Map => "Map",
        }
    }
}

/// The keyboard's keys that always work the menus, whatever the bindings (the keyboard
/// profile shows them as its Menus mode's): read as they are (egui takes the arrows and
/// Enter, `nav::read` Esc), so a binding to one of them does nothing more there.
pub const MENU_KEYS: [KeyCode; 6] = [
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Enter,
    KeyCode::Escape,
];

/// The menu buttons: open the central menu (a driving action), move, choose, go back,
/// close whatever is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Nav {
    Open,
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Close,
}

impl Nav {
    pub const ALL: [Nav; 8] = [
        Nav::Open,
        Nav::Up,
        Nav::Down,
        Nav::Left,
        Nav::Right,
        Nav::Confirm,
        Nav::Back,
        Nav::Close,
    ];

    /// The buttons a controller needs for the menus, bound one after the other by the
    /// menu's guide: the menu button and the six.
    pub const GUIDE: [Nav; 7] = [
        Nav::Open,
        Nav::Up,
        Nav::Down,
        Nav::Left,
        Nav::Right,
        Nav::Confirm,
        Nav::Back,
    ];

    /// Its bit in `WheelInput`'s sets of menu buttons.
    fn bit(self) -> u8 {
        1 << self as u8
    }

    fn key(self) -> &'static str {
        match self {
            Nav::Open => "menu",
            Nav::Up => "menu_up",
            Nav::Down => "menu_down",
            Nav::Left => "menu_left",
            Nav::Right => "menu_right",
            Nav::Confirm => "menu_confirm",
            Nav::Back => "menu_back",
            Nav::Close => "menu_close",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Nav::Open => "Open menu",
            Nav::Up => "Up",
            Nav::Down => "Down",
            Nav::Left => "Left",
            Nav::Right => "Right",
            Nav::Confirm => "Choose",
            Nav::Back => "Back",
            Nav::Close => "Close menu",
        }
    }
}

impl Action {
    pub const ALL: [Action; 48] = [
        Action::Steer,
        Action::SteerLeft,
        Action::SteerRight,
        Action::Throttle,
        Action::FullThrottle,
        Action::Brake,
        Action::Clutch,
        Action::Handbrake,
        Action::ShiftUp,
        Action::ShiftDown,
        Action::Gate(-1),
        Action::Gate(1),
        Action::Gate(2),
        Action::Gate(3),
        Action::Gate(4),
        Action::Gate(5),
        Action::Gate(6),
        Action::Ignition,
        Action::Reset,
        Action::View,
        Action::LookBack,
        Action::LookSide,
        Action::LookUp,
        Action::Map,
        Action::GoIn,
        Action::Log,
        Action::IndicateLeft,
        Action::IndicateRight,
        Action::Hazards,
        Action::Horn,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::Menu(Nav::Open),
        Action::Menu(Nav::Up),
        Action::Menu(Nav::Down),
        Action::Menu(Nav::Left),
        Action::Menu(Nav::Right),
        Action::Menu(Nav::Confirm),
        Action::Menu(Nav::Back),
        Action::Menu(Nav::Close),
        Action::MapZoomIn,
        Action::MapZoomOut,
        Action::MapUp,
        Action::MapDown,
        Action::MapLeft,
        Action::MapRight,
        Action::MapDestination,
        Action::MapClose,
    ];

    /// The mode it belongs to: the menu button opening the menu and the map's button
    /// opening it are driving's.
    pub fn mode(self) -> Mode {
        match self {
            Action::Menu(Nav::Open) => Mode::Driving,
            Action::Menu(_) => Mode::Menus,
            Action::MapZoomIn
            | Action::MapZoomOut
            | Action::MapUp
            | Action::MapDown
            | Action::MapLeft
            | Action::MapRight
            | Action::MapDestination
            | Action::MapClose => Mode::Map,
            _ => Mode::Driving,
        }
    }

    /// Name in the config file.
    fn key(self) -> String {
        match self {
            Action::Steer => "steer".into(),
            Action::SteerLeft => "steer_left".into(),
            Action::SteerRight => "steer_right".into(),
            Action::Throttle => "throttle".into(),
            Action::FullThrottle => "full_throttle".into(),
            Action::Brake => "brake".into(),
            Action::Clutch => "clutch".into(),
            Action::Handbrake => "handbrake".into(),
            Action::ShiftUp => "shift_up".into(),
            Action::ShiftDown => "shift_down".into(),
            Action::Gate(-1) => "gate_r".into(),
            Action::Gate(gear) => format!("gate_{gear}"),
            Action::Ignition => "ignition".into(),
            Action::Reset => "reset".into(),
            Action::View => "view".into(),
            Action::LookBack => "look_back".into(),
            Action::LookSide => "look_side".into(),
            Action::LookUp => "look_up".into(),
            Action::Map => "map".into(),
            Action::GoIn => "go_in".into(),
            Action::Log => "log".into(),
            Action::IndicateLeft => "indicate_left".into(),
            Action::IndicateRight => "indicate_right".into(),
            Action::Hazards => "hazards".into(),
            Action::Horn => "horn".into(),
            Action::ZoomIn => "zoom_in".into(),
            Action::ZoomOut => "zoom_out".into(),
            Action::Menu(nav) => nav.key().into(),
            Action::MapZoomIn => "map_zoom_in".into(),
            Action::MapZoomOut => "map_zoom_out".into(),
            Action::MapUp => "map_up".into(),
            Action::MapDown => "map_down".into(),
            Action::MapLeft => "map_left".into(),
            Action::MapRight => "map_right".into(),
            Action::MapDestination => "map_destination".into(),
            Action::MapClose => "map_close".into(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Action::Steer => "Steering (wheel or stick)".into(),
            Action::SteerLeft => "Steer left".into(),
            Action::SteerRight => "Steer right".into(),
            Action::Throttle => "Throttle".into(),
            Action::FullThrottle => "Full power (held)".into(),
            Action::Brake => "Brake".into(),
            Action::Clutch => "Clutch".into(),
            Action::Handbrake => "Handbrake".into(),
            Action::ShiftUp => "Shift up".into(),
            Action::ShiftDown => "Shift down".into(),
            Action::Gate(-1) => "Shifter R".into(),
            Action::Gate(gear) => format!("Shifter {gear}"),
            Action::Ignition => "Ignition".into(),
            Action::Reset => "Reset car".into(),
            Action::View => "Camera view".into(),
            Action::LookBack => "Look back".into(),
            Action::LookSide => "Look left/right (stick)".into(),
            Action::LookUp => "Look up/down (stick)".into(),
            Action::Map => "Open map".into(),
            Action::GoIn => "Go into shop or event".into(),
            Action::Log => "ECU log start/stop".into(),
            Action::IndicateLeft => "Indicator left".into(),
            Action::IndicateRight => "Indicator right".into(),
            Action::Hazards => "Hazard lights".into(),
            Action::Horn => "Horn".into(),
            Action::ZoomIn => "Zoom in (chase camera)".into(),
            Action::ZoomOut => "Zoom out (chase camera)".into(),
            Action::Menu(nav) => nav.label().into(),
            Action::MapZoomIn => "Zoom in".into(),
            Action::MapZoomOut => "Zoom out".into(),
            Action::MapUp => "Move up".into(),
            Action::MapDown => "Move down".into(),
            Action::MapLeft => "Move left".into(),
            Action::MapRight => "Move right".into(),
            Action::MapDestination => "Set destination".into(),
            Action::MapClose => "Close map".into(),
        }
    }

    /// Steering, looking around and the pedals are read as analog values, the rest as
    /// buttons.
    pub fn analog(self) -> bool {
        self.whole_axis()
            || matches!(
                self,
                Action::Throttle | Action::Brake | Action::Clutch | Action::Handbrake
            )
    }

    /// Steering and looking around take a whole axis, from -1 to 1 about its centre (and
    /// never a key or button).
    pub fn whole_axis(self) -> bool {
        matches!(self, Action::Steer | Action::LookSide | Action::LookUp)
    }
}

/// What a binding reads: an input of a gamepad (a wheel, pedals, a shifter, a pad), or a
/// key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Pad(GamepadInput),
    Key(KeyCode),
}

impl Input {
    /// An axis (steering, a pedal, a lever), rather than a button or key.
    pub fn is_axis(self) -> bool {
        matches!(self, Input::Pad(GamepadInput::Axis(_)))
    }

    /// Only ever on or off: a key or a button, not an axis or a trigger (which some pads
    /// report as an analogue button).
    pub fn is_digital(self) -> bool {
        match self {
            Input::Key(_) => true,
            Input::Pad(GamepadInput::Button(button)) => !matches!(
                button,
                GamepadButton::LeftTrigger2 | GamepadButton::RightTrigger2
            ),
            Input::Pad(_) => false,
        }
    }
}

/// A pad binding's device that stands for any gamepad with the standard layout, whatever
/// its name (`StandardPads`: not a wheel base or pedals), as the ready-made profiles have
/// (`Profile::xbox`). Written to `wheel.cfg` as it is.
pub const ANY_PAD: &str = "*";

#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// The gamepad's name, as reported by the system (without padding spaces), or
    /// `ANY_PAD`; empty for a key.
    pub device: String,
    pub input: Input,
    /// Raw value at rest and fully applied. Pedals map linearly from one to the other,
    /// whichever way round they are; for steering, `full` is the value turned left (only its
    /// direction counts: the whole axis is the base's rotation range).
    pub rest: f32,
    pub full: f32,
}

impl Binding {
    pub fn key(code: KeyCode) -> Self {
        Self {
            device: String::new(),
            input: Input::Key(code),
            rest: 0.0,
            full: 1.0,
        }
    }

    /// Its name for people: "W", "Up", "button 3", "LeftStickX".
    pub fn label(&self) -> String {
        input_label(self.input)
    }

    /// Whether this binding is for the device with this name. Some devices pad their names
    /// with spaces, which the config file doesn't keep.
    pub fn is_on(&self, device: &str) -> bool {
        device.trim() == self.device.trim()
    }

    /// A pad input on any standard gamepad (`ANY_PAD`), not on a device by name.
    pub fn any_pad(&self) -> bool {
        matches!(self.input, Input::Pad(_)) && self.device.trim() == ANY_PAD
    }

    /// Whether this binding reads the gamepad with this name: by name (`is_on`), or for
    /// `ANY_PAD` when it has the standard layout (`standard`, see `StandardPads`).
    pub fn reads(&self, device: &str, standard: bool) -> bool {
        if self.any_pad() {
            standard
        } else {
            self.is_on(device)
        }
    }

    /// A pad binding of the ready-made profiles: on any standard gamepad.
    fn on_any_pad(input: GamepadInput, rest: f32, full: f32) -> Self {
        Self {
            device: ANY_PAD.into(),
            input: Input::Pad(input),
            rest,
            full,
        }
    }
    /// Whether this is the other half of the same axis as `other`: both resting at about
    /// the same value (a stick's centre) and pushed the opposite way, so a stick can be
    /// throttle one way and brake the other.
    fn other_half(&self, other: &Binding) -> bool {
        self.input.is_axis()
            && (self.device.trim(), self.input) == (other.device.trim(), other.input)
            && (self.rest - other.rest).abs() < 0.2
            && (self.full - self.rest) * (other.full - other.rest) < 0.0
    }

    /// Which way an axis is pushed from its rest: "up", "down", "left", "right", "+", "-".
    fn half(&self) -> Option<&'static str> {
        let Input::Pad(GamepadInput::Axis(axis)) = self.input else {
            return None;
        };
        let more = self.full > self.rest;
        Some(match axis {
            GamepadAxis::LeftStickY | GamepadAxis::RightStickY => ["down", "up"][usize::from(more)],
            GamepadAxis::LeftStickX | GamepadAxis::RightStickX => {
                ["left", "right"][usize::from(more)]
            }
            _ => ["-", "+"][usize::from(more)],
        })
    }

    /// Pedal travel from 0 (`rest`) to 1 (`full`), with a dead zone at both ends.
    fn travel(&self, raw: f32, deadzone: f32) -> f32 {
        let span = self.full - self.rest;
        if span.abs() < 1e-6 {
            return 0.0;
        }
        let travel = (raw - self.rest) / span;
        ((travel - deadzone) / (1.0 - 2.0 * deadzone)).clamp(0.0, 1.0)
    }

    /// Steering from -1 (right) to 1 (left).
    fn steer(&self, raw: f32) -> f32 {
        let left = if self.full >= self.rest { 1.0 } else { -1.0 };
        ((raw - self.rest) * left).clamp(-1.0, 1.0)
    }
}

#[cfg(target_arch = "wasm32")]
const STORAGE_KEY: &str = "car-sim-wheel";

/// Wheel bindings and settings.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct WheelConfig {
    /// The profiles (`PROFILES` of them), and which is in use.
    pub profiles: Vec<Profile>,
    pub active: usize,
    /// What the wheel base is set to (degrees), for when the game can't read it from the
    /// base itself. The game's rotation range is the car's (`Chassis::wheel_range`).
    pub base_range: f32,
    /// Dead zone at either end of pedal travel (0..0.5).
    pub deadzone: f32,
    /// Force feedback strength and on/off, and whether its direction is flipped.
    pub ffb_gain: f32,
    /// How much stronger the quick part of the force feedback (bumps, the driven front
    /// wheels' tugs) comes through than the steady pull: 1 is as the tires make it.
    pub ffb_road: f32,
    pub ffb_enabled: bool,
    pub ffb_invert: bool,
}

impl Default for WheelConfig {
    fn default() -> Self {
        Self {
            profiles: Profile::defaults(),
            active: 0,
            base_range: 900.0,
            deadzone: 0.02,
            ffb_gain: 0.5,
            ffb_road: 1.5,
            ffb_enabled: true,
            ffb_invert: false,
        }
    }
}

/// How many profiles there are.
pub const PROFILES: usize = 4;

/// How a profile's inputs become steering, throttle and brake: drawn curves of the push
/// (see `curve`). The steering's never applies to the force feedback wheel's axis (a
/// wheel stays 1:1 with the front wheels).
#[derive(Clone, Debug, PartialEq)]
pub struct Curves {
    pub steer: Curve,
    pub throttle: Curve,
    pub brake: Curve,
}

/// Which of a profile's curves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    Steer,
    Throttle,
    Brake,
}

impl CurveKind {
    pub const ALL: [CurveKind; 3] = [CurveKind::Steer, CurveKind::Throttle, CurveKind::Brake];

    pub fn key(self) -> &'static str {
        match self {
            CurveKind::Steer => "steer",
            CurveKind::Throttle => "throttle",
            CurveKind::Brake => "brake",
        }
    }

    pub fn action(self) -> Action {
        match self {
            CurveKind::Steer => Action::Steer,
            CurveKind::Throttle => Action::Throttle,
            CurveKind::Brake => Action::Brake,
        }
    }

    /// The preset a gamepad starts with.
    pub fn default_preset(self) -> Preset {
        match self {
            CurveKind::Steer => Preset::Stick,
            CurveKind::Throttle => Preset::Gentle,
            CurveKind::Brake => Preset::Progressive,
        }
    }
}

impl Curves {
    pub fn linear() -> Self {
        Self {
            steer: Curve::linear(),
            throttle: Curve::linear(),
            brake: Curve::linear(),
        }
    }

    pub fn get(&self, kind: CurveKind) -> &Curve {
        match kind {
            CurveKind::Steer => &self.steer,
            CurveKind::Throttle => &self.throttle,
            CurveKind::Brake => &self.brake,
        }
    }

    pub fn get_mut(&mut self, kind: CurveKind) -> &mut Curve {
        match kind {
            CurveKind::Steer => &mut self.steer,
            CurveKind::Throttle => &mut self.throttle,
            CurveKind::Brake => &mut self.brake,
        }
    }
}

impl Default for Curves {
    /// For a gamepad: a quarter push steers 8 % of full lock, half 29 %; throttle only a
    /// little (the pedal's linkage is progressive already), half 42 %; brake half 35 %.
    fn default() -> Self {
        Self {
            steer: CurveKind::Steer.default_preset().curve(),
            throttle: CurveKind::Throttle.default_preset().curve(),
            brake: CurveKind::Brake.default_preset().curve(),
        }
    }
}

/// A set of bindings with a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub bindings: Vec<(Action, Binding)>,
    pub curves: Curves,
    /// The most throttle a full press gives in each gear (1: no limit), first to sixth
    /// (see `throttle_limit`), for a throttle on keys or buttons, which know only full or
    /// nothing. The full power button (`Action::FullThrottle`) lifts it while held.
    pub throttle_by_gear: [f32; GEAR_LIMITS],
    /// How a stick steers (`filter::StickSteering`): any steering axis but a wheel's.
    pub stick: filter::StickSteering,
    /// The steering axis is a wheel though the game can't tell: it turns the front wheels
    /// directly, with no dead zones. On Linux one without force feedback, over the car's
    /// range by its curve (linear for a wheel); elsewhere any wheel whose name doesn't say so,
    /// over its base's range (`wheel_base`'s `is_wheel`).
    pub plain_wheel: bool,
    /// How the game helps on keys and a stick: Safe unless chosen otherwise (user's
    /// decision). Never for a wheel.
    pub driving_mode: filter::DrivingMode,
}

/// The gears with a throttle limit of their own: first to sixth, the sixth's also for
/// any higher.
pub const GEAR_LIMITS: usize = 6;

/// Every profile's throttle limits at first: 60 % in first, 80 % in second, none above.
pub const DEFAULT_THROTTLE_BY_GEAR: [f32; GEAR_LIMITS] = [0.6, 0.8, 1.0, 1.0, 1.0, 1.0];

/// The lowest a gear's throttle can be limited to.
pub const LEAST_THROTTLE_LIMIT: f32 = 0.3;

/// The most throttle `limits` (a profile's `throttle_by_gear`) allow in `gear`: reverse
/// takes first's, neutral has none, past sixth the sixth's.
pub fn throttle_limit(limits: &[f32; GEAR_LIMITS], gear: i8) -> f32 {
    match gear {
        0 => 1.0,
        g => limits[(g.unsigned_abs() as usize).min(GEAR_LIMITS) - 1],
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            bindings: Vec::new(),
            curves: Curves::default(),
            throttle_by_gear: DEFAULT_THROTTLE_BY_GEAR,
            stick: default(),
            plain_wheel: false,
            driving_mode: default(),
        }
    }
}

impl Profile {
    /// The keyboard's defaults.
    pub fn keyboard() -> Self {
        use KeyCode::*;
        let keys = [
            (Action::Throttle, KeyW),
            (Action::FullThrottle, ShiftLeft),
            (Action::Brake, KeyS),
            (Action::SteerLeft, KeyA),
            (Action::SteerRight, KeyD),
            (Action::Handbrake, Space),
            (Action::ShiftUp, KeyE),
            (Action::ShiftDown, KeyQ),
            (Action::Ignition, KeyI),
            (Action::Reset, KeyR),
            (Action::View, KeyC),
            (Action::LookBack, KeyB),
            (Action::Map, KeyM),
            // Also the menus' choose (`MENU_KEYS`): a driving binding counts only outside a
            // menu, and presses are edges, so the Enter choosing in a menu that closes it
            // doesn't go in too.
            (Action::GoIn, Enter),
            (Action::Log, KeyL),
            // Side by side right of M on a German keyboard: , . (user's decision: - zooms out,
            // the hazards are on # beside Enter).
            (Action::IndicateLeft, Comma),
            (Action::IndicateRight, Period),
            (Action::Hazards, Backslash),
            (Action::Horn, KeyN),
            // + and - on a German keyboard.
            (Action::ZoomIn, BracketRight),
            (Action::ZoomOut, Slash),
            // The menus' keys, which always work there (`MENU_KEYS`; "Close menu" is
            // unbound, Esc backs out a screen at a time).
            (Action::Menu(Nav::Up), ArrowUp),
            (Action::Menu(Nav::Down), ArrowDown),
            (Action::Menu(Nav::Left), ArrowLeft),
            (Action::Menu(Nav::Right), ArrowRight),
            (Action::Menu(Nav::Confirm), Enter),
            (Action::Menu(Nav::Back), Escape),
            // The map's: zoomed as the chase camera, moved by the arrows (which always
            // move it, `map::take_arrows`), closed by the key that opens it; G goes to the
            // place in its middle (a key driving has nothing on).
            (Action::MapZoomIn, BracketRight),
            (Action::MapZoomOut, Slash),
            (Action::MapUp, ArrowUp),
            (Action::MapDown, ArrowDown),
            (Action::MapLeft, ArrowLeft),
            (Action::MapRight, ArrowRight),
            (Action::MapDestination, KeyG),
            (Action::MapClose, KeyM),
        ];
        Self {
            name: "Keyboard".into(),
            bindings: keys
                .into_iter()
                .map(|(action, key)| (action, Binding::key(key)))
                .collect(),
            ..default()
        }
    }

    /// An Xbox controller's (the user's mapping), on any standard gamepad (`ANY_PAD`), with a
    /// gamepad's curves and stick steering (`Profile::default`'s). Bound as the capture
    /// would bind them: steering and the looks by their whole axes, `full` the way pushed
    /// left or up; the triggers as analogue pedals from 0 at rest to 1. The menus' and the
    /// map's moves are the D-pad, as a pad's standard buttons are (see `menu::nav`).
    pub fn xbox() -> Self {
        use GamepadAxis::*;
        use GamepadButton::*;
        let axis = |axis, full| Binding::on_any_pad(GamepadInput::Axis(axis), 0.0, full);
        let button = |button| Binding::on_any_pad(GamepadInput::Button(button), 0.0, 1.0);
        let mut bindings = vec![
            (Action::Steer, axis(LeftStickX, -1.0)),
            (Action::LookSide, axis(RightStickX, -1.0)),
            (Action::LookUp, axis(RightStickY, 1.0)),
        ];
        let buttons = [
            (Action::Throttle, RightTrigger2),
            (Action::Brake, LeftTrigger2),
            (Action::Handbrake, East),
            (Action::ShiftUp, RightTrigger),
            (Action::ShiftDown, LeftTrigger),
            (Action::Ignition, North),
            (Action::Reset, DPadUp),
            (Action::View, DPadLeft),
            (Action::LookBack, West),
            (Action::Map, South),
            (Action::GoIn, DPadRight),
            (Action::Horn, RightThumb),
            (Action::Menu(Nav::Open), Start),
            (Action::Menu(Nav::Up), DPadUp),
            (Action::Menu(Nav::Down), DPadDown),
            (Action::Menu(Nav::Left), DPadLeft),
            (Action::Menu(Nav::Right), DPadRight),
            (Action::Menu(Nav::Confirm), South),
            (Action::Menu(Nav::Back), East),
            (Action::Menu(Nav::Close), Start),
            (Action::MapZoomIn, RightTrigger),
            (Action::MapZoomOut, LeftTrigger),
            (Action::MapUp, DPadUp),
            (Action::MapDown, DPadDown),
            (Action::MapLeft, DPadLeft),
            (Action::MapRight, DPadRight),
            // (The one button of the pad driving leaves free, but the left stick's.)
            (Action::MapDestination, Select),
            (Action::MapClose, South),
        ];
        bindings.extend((buttons.into_iter()).map(|(action, input)| (action, button(input))));
        Self {
            name: "Xbox controller".into(),
            bindings,
            ..default()
        }
    }

    /// The keyboard's, the Xbox controller's, then empty ones.
    pub fn defaults() -> Vec<Self> {
        let mut profiles = vec![Self::keyboard(), Self::xbox()];
        profiles.extend((3..=PROFILES).map(|n| Self {
            name: format!("Profile {n}"),
            ..default()
        }));
        profiles
    }

    /// The input bound to an action (one at most).
    pub fn bindings_of(&self, action: Action) -> impl Iterator<Item = &Binding> {
        self.bindings
            .iter()
            .filter(move |(a, _)| *a == action)
            .map(|(_, binding)| binding)
    }

    /// Binds an input to an action in place of what it had, taking the input away from
    /// any other action of its mode (an axis's other half stays with a pedal: see
    /// `Binding::other_half`). Gives the actions it was taken from.
    pub fn bind(&mut self, action: Action, binding: Binding) -> Vec<Action> {
        let mut taken = Vec::new();
        self.bindings.retain(|(a, b)| {
            if *a == action {
                return false;
            }
            let same = a.mode() == action.mode()
                && (b.device.trim(), b.input) == (binding.device.trim(), binding.input);
            let half = pedal(*a) && pedal(action) && b.other_half(&binding);
            if same && !half && !taken.contains(a) {
                taken.push(*a);
            }
            !same || half
        });
        self.bindings.push((action, binding));
        taken
    }

    pub fn unbind(&mut self, action: Action) {
        self.bindings.retain(|(a, _)| *a != action);
    }

    /// The name of an action's input for people: "W", "RightStickY up" (the half, when
    /// the other half of the axis is bound too).
    pub fn labels(&self, action: Action) -> Vec<String> {
        self.bindings_of(action)
            .map(|binding| {
                let shared = self.bindings.iter().any(|(a, b)| {
                    *a != action
                        && a.mode() == action.mode()
                        && (b.device.trim(), b.input) == (binding.device.trim(), binding.input)
                });
                match binding.half() {
                    Some(half) if shared => format!("{} {half}", binding.label()),
                    _ => binding.label(),
                }
            })
            .collect()
    }

    /// Whether this input (on the device of this name) is bound to an action of `mode`. A
    /// binding on `ANY_PAD` counts for a pad of any name (and asked for `ANY_PAD`, any
    /// binding of the input does).
    pub fn uses(&self, mode: Mode, device: &str, input: Input) -> bool {
        let any = |name: &str| name.trim() == ANY_PAD;
        self.bindings.iter().any(|(a, b)| {
            a.mode() == mode
                && b.input == input
                && (b.device.trim() == device.trim() || any(&b.device) || any(device))
        })
    }

    /// Whether this input does something outside the menus: it drives, or works the map
    /// while it's open. A menu binding (and a pad's standard menu button) works outside a
    /// menu only when it doesn't.
    pub fn drives_with(&self, device: &str, input: Input, map_open: bool) -> bool {
        self.uses(Mode::Driving, device, input) || (map_open && self.uses(Mode::Map, device, input))
    }

    /// A profile from when every steering axis bound by hand was a wheel off Linux: it stays
    /// one (`plain_wheel`) where it clearly is, with a shifter's gates or a clutch pedal's axis
    /// bound beside it, as no pad has them.
    fn find_wheel(&mut self) {
        let on = |action| self.bindings_of(action).filter(|b| !b.any_pad());
        let steered = on(Action::Steer).any(|b| b.input.is_axis());
        let shifter = (1..=6)
            .chain([-1])
            .any(|gear| on(Action::Gate(gear)).any(|b| matches!(b.input, Input::Pad(_))));
        let clutch = on(Action::Clutch).any(|b| b.input.is_axis());
        self.plain_wheel |= steered && (shifter || clutch);
    }

    /// A profile from before the modes (`wheel.cfg` without its `modes` line): the map's
    /// zoom gets copies of the chase camera's buttons (they zoomed both), "Close map"
    /// the map's button and "Close menu" the menu button (they opened and closed both).
    fn give_modes(&mut self) {
        for (from, to) in [
            (Action::ZoomIn, Action::MapZoomIn),
            (Action::ZoomOut, Action::MapZoomOut),
            (Action::Map, Action::MapClose),
            (Action::Menu(Nav::Open), Action::Menu(Nav::Close)),
        ] {
            let binding = self.bindings_of(from).next().cloned();
            if let Some(binding) = binding
                && self.bindings_of(to).next().is_none()
            {
                self.bind(to, binding);
            }
        }
    }
}

/// A pedal (or a handbrake lever) can have half an axis; steering and looking around
/// always have all of it.
fn pedal(action: Action) -> bool {
    action.analog() && !action.whole_axis()
}

impl WheelConfig {
    /// The profile in use.
    pub fn profile(&self) -> &Profile {
        &self.profiles[self.active.min(self.profiles.len() - 1)]
    }

    pub fn profile_mut(&mut self) -> &mut Profile {
        let active = self.active.min(self.profiles.len() - 1);
        &mut self.profiles[active]
    }

    /// The input bound to an action in the profile in use.
    pub fn binding(&self, action: Action) -> Option<&Binding> {
        self.profile().bindings_of(action).next()
    }

    /// See `Profile::bind`.
    pub fn bind(&mut self, action: Action, binding: Binding) -> Vec<Action> {
        self.profile_mut().bind(action, binding)
    }

    pub fn unbind(&mut self, action: Action) {
        self.profile_mut().unbind(action);
    }

    fn to_text(&self) -> String {
        // `modes`: the bindings are by mode (a file without it is from before them,
        // `Profile::give_modes`). `sticks`: off Linux a steering axis is a stick unless the
        // profile says it's a wheel (`Profile::find_wheel`).
        let mut text = format!(
            "# car-sim wheel settings\nmodes 1\nsticks 1\nbase_range {}\ndeadzone {}\nffb_gain {}\nffb_road {}\nffb_enabled {}\nffb_invert {}\nactive {}\n",
            self.base_range,
            self.deadzone,
            self.ffb_gain,
            self.ffb_road,
            self.ffb_enabled,
            self.ffb_invert,
            self.active,
        );
        // Each profile, then its bindings: action, input, rest and full values, and the
        // device name (may contain spaces, so it's last).
        for (i, profile) in self.profiles.iter().enumerate() {
            text += &format!("profile {i} {}\n", profile.name);
            for kind in CurveKind::ALL {
                let curve = profile.curves.get(kind).to_text();
                text += &format!("curve {} {curve}\n", kind.key());
            }
            let limits: Vec<String> = (profile.throttle_by_gear.iter())
                .map(|most| ((most * 100.0).round() / 100.0).to_string())
                .collect();
            text += &format!("throttle_by_gear {}\n", limits.join(" "));
            let stick = &profile.stick;
            text += &format!(
                "stick {} {} {} {}\n",
                stick.rate, stick.reach, stick.deadzone, stick.outer
            );
            text += &format!("plain_wheel {}\n", profile.plain_wheel);
            text += &format!("driving_mode {}\n", profile.driving_mode.key());
            for (action, b) in &profile.bindings {
                text += &format!(
                    "bind {} {} {} {} {}\n",
                    action.key(),
                    input_name(b.input),
                    b.rest,
                    b.full,
                    b.device
                );
            }
        }
        text
    }

    /// Reads settings written by `to_text`; unknown or broken lines are skipped. A file
    /// from before the modes (no `modes` line) is read as one with them, its bindings
    /// copied where they did two things (`Profile::give_modes`); off Linux, one from before the
    /// `sticks` line has its wheels' profiles marked (`Profile::find_wheel`).
    fn from_text(text: &str) -> Self {
        Self::from_text_on(text, cfg!(target_os = "linux"))
    }

    fn from_text_on(text: &str, linux: bool) -> Self {
        let mut config = Self::default();
        let mut profiles: Option<Vec<Profile>> = None;
        let mut current = 0;
        let mut active = None;
        let (mut by_mode, mut sticks) = (false, linux);
        for line in text.lines() {
            let mut words = line.split_whitespace();
            let (Some(key), Some(value)) = (words.next(), words.next()) else {
                continue;
            };
            match key {
                "base_range" => config.base_range = value.parse().unwrap_or(config.base_range),
                "deadzone" => config.deadzone = value.parse().unwrap_or(config.deadzone),
                "ffb_gain" => config.ffb_gain = value.parse().unwrap_or(config.ffb_gain),
                "ffb_road" => config.ffb_road = value.parse().unwrap_or(config.ffb_road),
                "ffb_enabled" => config.ffb_enabled = value.parse().unwrap_or(config.ffb_enabled),
                "ffb_invert" => config.ffb_invert = value.parse().unwrap_or(config.ffb_invert),
                "modes" => by_mode = true,
                "sticks" => sticks = true,
                "active" => active = value.parse::<usize>().ok().filter(|&a| a < PROFILES),
                "profile" => {
                    let Some(i) = value.parse::<usize>().ok().filter(|&i| i < PROFILES) else {
                        continue;
                    };
                    let list = profiles.get_or_insert_with(|| {
                        (1..=PROFILES)
                            .map(|n| Profile {
                                name: format!("Profile {n}"),
                                ..default()
                            })
                            .collect()
                    });
                    let name = words.collect::<Vec<_>>().join(" ");
                    if !name.is_empty() {
                        list[i].name = name;
                    }
                    current = i;
                }
                "throttle_by_gear" => {
                    let limits: Vec<f32> = std::iter::once(value)
                        .chain(words)
                        .map_while(|word| word.parse::<f32>().ok().filter(|v| v.is_finite()))
                        .collect();
                    if let (Some(list), Ok(limits)) =
                        (&mut profiles, <[f32; GEAR_LIMITS]>::try_from(limits))
                    {
                        list[current].throttle_by_gear =
                            limits.map(|most| most.clamp(LEAST_THROTTLE_LIMIT, 1.0));
                    }
                }
                "stick" => {
                    let numbers: Vec<f32> = std::iter::once(value)
                        .chain(words)
                        .map_while(|word| word.parse::<f32>().ok().filter(|v| v.is_finite()))
                        .collect();
                    if let (Some(list), &[rate, reach, deadzone, outer]) =
                        (&mut profiles, numbers.as_slice())
                    {
                        let (rates, reaches) = (filter::STICK_RATES, filter::STICK_REACHES);
                        list[current].stick = filter::StickSteering {
                            rate: rate.clamp(*rates.start(), *rates.end()),
                            reach: reach.clamp(*reaches.start(), *reaches.end()),
                            deadzone: deadzone.clamp(0.0, filter::STICK_MOST_DEADZONE),
                            outer: outer.clamp(0.0, filter::STICK_MOST_OUTER),
                        };
                    }
                }
                "plain_wheel" => {
                    if let (Some(list), Ok(plain)) = (&mut profiles, value.parse()) {
                        list[current].plain_wheel = plain;
                    }
                }
                // (An older file has the countersteer help's choice in its place.)
                "driving_mode" | "countersteer_help" => {
                    if let Some(list) = &mut profiles {
                        list[current].driving_mode = filter::DrivingMode::from_key(value);
                    }
                }
                "curve" => {
                    let kind = CurveKind::ALL.into_iter().find(|k| k.key() == value);
                    if let (Some(list), Some(kind), Some(curve)) =
                        (&mut profiles, kind, Curve::from_words(words))
                    {
                        *list[current].curves.get_mut(kind) = curve;
                    }
                }
                "bind" => {
                    let action = Action::ALL.into_iter().find(|a| a.key() == value);
                    let input = words.next().and_then(parse_input);
                    let rest = words.next().and_then(|w| w.parse().ok());
                    let full = words.next().and_then(|w| w.parse().ok());
                    let device = words.collect::<Vec<_>>().join(" ");
                    if let (Some(action), Some(input), Some(rest), Some(full)) =
                        (action, input, rest, full)
                    {
                        let binding = Binding {
                            device,
                            input,
                            rest,
                            full,
                        };
                        // (Two lines for one control: the later replaces the first.)
                        if let Some(list) = &mut profiles {
                            list[current].bind(action, binding);
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(mut list) = profiles {
            if !by_mode {
                list.iter_mut().for_each(Profile::give_modes);
            }
            if !sticks {
                list.iter_mut().for_each(Profile::find_wheel);
            }
            config.profiles = list;
            config.active = active.unwrap_or(0);
        }
        config
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn path() -> Option<std::path::PathBuf> {
        Some(crate::storage::game_dir(crate::storage::Kind::Config)?.join("wheel.cfg"))
    }

    /// The saved settings, or the defaults if there are none.
    pub fn load() -> Self {
        Self::read().map_or_else(Self::default, |text| Self::from_text(&text))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read() -> Option<String> {
        std::fs::read_to_string(Self::path()?).ok()
    }

    /// Writes the settings to the config file.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, self.to_text()));
        if let Err(err) = written {
            warn!("Couldn't save wheel settings to {}: {err}", path.display());
        }
    }

    /// On the web, the settings live in the browser's local storage.
    #[cfg(target_arch = "wasm32")]
    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    #[cfg(target_arch = "wasm32")]
    fn read() -> Option<String> {
        Self::storage()?.get_item(STORAGE_KEY).ok()?
    }

    #[cfg(target_arch = "wasm32")]
    pub fn save(&self) {
        let saved = Self::storage().map(|s| s.set_item(STORAGE_KEY, &self.to_text()));
        if let Some(Err(err)) = saved {
            warn!("Couldn't save wheel settings: {err:?}");
        }
    }
}

const AXES: [GamepadAxis; 6] = [
    GamepadAxis::LeftStickX,
    GamepadAxis::LeftStickY,
    GamepadAxis::LeftZ,
    GamepadAxis::RightStickX,
    GamepadAxis::RightStickY,
    GamepadAxis::RightZ,
];

const BUTTONS: [GamepadButton; 19] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::North,
    GamepadButton::West,
    GamepadButton::C,
    GamepadButton::Z,
    GamepadButton::LeftTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger,
    GamepadButton::RightTrigger2,
    GamepadButton::Select,
    GamepadButton::Start,
    GamepadButton::Mode,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

/// The keys a control can be bound to (Escape is the menu's).
/// Not H, T, 1 and 2: they're the help's, the chat's, the gizmos' and the telemetry's.
const KEYS: [KeyCode; 84] = {
    use KeyCode::*;
    [
        KeyA,
        KeyB,
        KeyC,
        KeyD,
        KeyE,
        KeyF,
        KeyG,
        KeyI,
        KeyJ,
        KeyK,
        KeyL,
        KeyM,
        KeyN,
        KeyO,
        KeyP,
        KeyQ,
        KeyR,
        KeyS,
        KeyU,
        KeyV,
        KeyW,
        KeyX,
        KeyY,
        KeyZ,
        Digit0,
        Digit3,
        Digit4,
        Digit5,
        Digit6,
        Digit7,
        Digit8,
        Digit9,
        ArrowUp,
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        Space,
        Enter,
        Tab,
        Backspace,
        ShiftLeft,
        ShiftRight,
        ControlLeft,
        ControlRight,
        AltLeft,
        AltRight,
        F1,
        F2,
        F3,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        F10,
        F12,
        Numpad0,
        Numpad1,
        Numpad2,
        Numpad3,
        Numpad4,
        Numpad5,
        Numpad6,
        Numpad7,
        Numpad8,
        Numpad9,
        NumpadAdd,
        NumpadSubtract,
        NumpadEnter,
        Comma,
        Period,
        Slash,
        Semicolon,
        Minus,
        Equal,
        BracketLeft,
        BracketRight,
        Backslash,
        Quote,
        Backquote,
        IntlBackslash,
        Home,
        End,
    ]
};

/// "key:KeyW", "axis:LeftStickX", "button:Other(300)" and so on.
pub fn input_name(input: Input) -> String {
    match input {
        Input::Key(key) => format!("key:{key:?}"),
        Input::Pad(GamepadInput::Axis(axis)) => format!("axis:{axis:?}"),
        Input::Pad(GamepadInput::Button(button)) => format!("button:{button:?}"),
    }
}

/// An input's name for people: "W", "Up", "button 3", "LeftStickX".
pub fn input_label(input: Input) -> String {
    match input {
        Input::Key(key) => {
            let name = format!("{key:?}");
            let name = name
                .strip_prefix("Key")
                .or_else(|| name.strip_prefix("Digit"))
                .or_else(|| name.strip_prefix("Arrow"))
                .unwrap_or(&name);
            name.to_string()
        }
        Input::Pad(GamepadInput::Button(GamepadButton::Other(n))) => format!("button {n}"),
        Input::Pad(GamepadInput::Axis(GamepadAxis::Other(n))) => format!("axis {n}"),
        Input::Pad(GamepadInput::Button(button)) => format!("{button:?}"),
        Input::Pad(GamepadInput::Axis(axis)) => format!("{axis:?}"),
    }
}

fn parse_input(name: &str) -> Option<Input> {
    let (kind, which) = name.split_once(':')?;
    let other = which
        .strip_prefix("Other(")
        .and_then(|w| w.strip_suffix(')'))
        .and_then(|code| code.parse().ok());
    match kind {
        // (Esc isn't bound by pressing it, but the keyboard's profile has it: "back".)
        "key" => (KEYS.into_iter().chain([KeyCode::Escape]))
            .find(|k| format!("{k:?}") == which)
            .map(Input::Key),
        "axis" => other
            .map(GamepadAxis::Other)
            .or_else(|| AXES.into_iter().find(|a| format!("{a:?}") == which))
            .map(|axis| Input::Pad(GamepadInput::Axis(axis))),
        "button" => other
            .map(GamepadButton::Other)
            .or_else(|| BUTTONS.into_iter().find(|b| format!("{b:?}") == which))
            .map(|button| Input::Pad(GamepadInput::Button(button))),
        _ => None,
    }
}

/// What the driver's controls ask for this frame, from the profile in use. Unbound or
/// disconnected axes are `None`.
#[derive(Resource, Default, Debug)]
pub struct WheelInput {
    /// Steering by an axis from -1 (right) to 1 (left) over the rotation range.
    pub steer: Option<f32>,
    /// That axis is a stick (any but a wheel's, see `Profile::plain_wheel`): how the
    /// profile has it steer.
    pub stick: Option<filter::StickSteering>,
    /// Steering by keys or buttons: -1 (right), 0 or 1 (left), to turn towards.
    pub steer_keys: f32,
    /// The profile's driving mode (`Profile::driving_mode`), for keys and a stick (never
    /// applied to a wheel, `WheelInput::safe`, `WheelInput::drifts`).
    pub driving_mode: filter::DrivingMode,
    /// Steering wheel angle from the centre (degrees, positive left). Past half the
    /// rotation range when the base turns farther than that.
    pub angle: Option<f32>,
    pub throttle: Option<f32>,
    pub brake: Option<f32>,
    /// Gas and brake come from keys or buttons only (no analogue input of theirs is
    /// connected): the filter ramps them (see `filter::KEY_GAS_RISE`).
    pub throttle_keys: bool,
    pub brake_keys: bool,
    /// The profile's throttle limits by gear (`Profile::throttle_by_gear`) for a throttle
    /// on keys; `None` for an analogue one or while full power is held. Applied with the
    /// gear the car is in when the step's input is taken (`car::take_input`).
    pub throttle_limits: Option<[f32; GEAR_LIMITS]>,
    /// Clutch pedal travel: 0 released, 1 pressed.
    pub clutch: Option<f32>,
    /// A handbrake lever's travel (`None` when the handbrake is a button).
    pub handbrake: Option<f32>,
    /// A handbrake button was pressed this frame (see `car::parking_brake_rule`).
    pub handbrake_toggle: bool,
    /// A handbrake button is held: it brakes while driving.
    pub handbrake_held: bool,
    /// Buttons pressed this frame.
    pub shift_up: bool,
    pub shift_down: bool,
    pub ignition: bool,
    pub reset: bool,
    pub view: bool,
    /// The look-back button is held.
    pub look_back: bool,
    /// Looking around by a stick: x from -1 (right) to 1 (left), y from -1 (down) to 1
    /// (up); zero when let go or unbound.
    pub look: Vec2,
    /// The ignition button is held (the starter runs while it is).
    pub ignition_held: bool,
    pub map: bool,
    /// "Go into shop or event" pressed this frame (`shops::DiscChoice`).
    pub go_in: bool,
    /// Start or stop an ECU log (see `logs`).
    pub log: bool,
    /// The indicators and the hazard switch pressed this frame.
    pub indicate_left: bool,
    pub indicate_right: bool,
    pub hazards: bool,
    /// The horn's button held.
    pub horn: bool,
    /// The chase camera's zoom buttons held.
    pub zoom_in: bool,
    pub zoom_out: bool,
    /// The menu button (`Nav::Open`, driving's) pressed this frame.
    pub menu: bool,
    /// While the map is open: its zoom buttons held, its move buttons held (x right, y
    /// down, each ±1), its "Set destination" and its close button pressed this frame.
    pub map_zoom_in: bool,
    pub map_zoom_out: bool,
    pub map_move: Vec2,
    pub map_destination: bool,
    pub map_close: bool,
    /// The menu buttons of the Menus mode that count now (`Nav::bit`): held, and pressed
    /// this frame. Not the keyboard's `MENU_KEYS`, which the menus read themselves.
    nav_down: u8,
    nav_pressed: u8,
    /// With an H-shifter bound: the gate the lever is in, or neutral (0) between gates.
    pub shifter: Option<i8>,
    /// Buttons held last frame, to find presses.
    held: Vec<Action>,
}

/// A wheel's axis is one 16-bit value over the whole rotation range: Bevy's default dead
/// zone and change threshold would throw away the small movements around the centre.
fn unfilter_gamepads(mut gamepads: Query<&mut GamepadSettings, Added<GamepadSettings>>) {
    for mut settings in &mut gamepads {
        settings.default_axis_settings =
            AxisSettings::new(-1.0, 0.0, 0.0, 1.0, 0.0).expect("valid axis settings");
        settings.default_button_axis_settings = ButtonAxisSettings {
            high: 1.0,
            low: 0.0,
            threshold: 0.0,
        };
    }
}

/// Inputs each gamepad has sent a value for since it (last) connected, with the first value each
/// sent. Bevy starts every axis at 0, which for a pedal resting at -1 reads as half
/// pressed, so an input only counts once it has reported a value of its own. A device
/// reports only changes, so an untouched pedal first reports when it's pressed: that first
/// value is the nearest to its rest there is (by the end of the frame it may be fully
/// pressed).
#[derive(Resource, Default)]
pub struct Reported(HashMap<(Entity, GamepadInput), f32>);

impl Reported {
    /// As if this input had reported this value first (for tests).
    #[cfg(test)]
    pub(crate) fn insert(&mut self, pad: Entity, input: GamepadInput, value: f32) {
        self.0.entry((pad, input)).or_insert(value);
    }
}

/// (From the messages of every kind in the order they came: a device that connects again can
/// get its old entity, and what it reported before then says nothing about now.)
fn track_reported(mut reported: ResMut<Reported>, mut events: MessageReader<RawGamepadEvent>) {
    for event in events.read() {
        let (gamepad, input, value) = match event {
            RawGamepadEvent::Connection(event) => {
                reported.0.retain(|(pad, _), _| *pad != event.gamepad);
                continue;
            }
            RawGamepadEvent::Axis(event) => {
                (event.gamepad, GamepadInput::Axis(event.axis), event.value)
            }
            RawGamepadEvent::Button(event) => (
                event.gamepad,
                GamepadInput::Button(event.button),
                event.value,
            ),
        };
        reported.0.entry((gamepad, input)).or_insert(value);
    }
}

/// The connected gamepads that don't have a gamepad's standard layout, which `ANY_PAD`
/// bindings leave alone: on Linux, a device that can play a constant force (a wheel base)
/// or has no `BTN_SOUTH` (wheels, pedals and shifters report joystick buttons;
/// `wheel_base::standard_pad`). Found once as each connects. Elsewhere, and where the
/// device can't be looked at, every gamepad counts as standard (Claude's choice: rather a
/// pad that works than one left out).
#[derive(Resource, Default)]
pub struct StandardPads {
    not: bevy::platform::collections::HashSet<Entity>,
}

impl StandardPads {
    /// Whether this gamepad has the standard layout (without the resource, every one has).
    pub fn standard(pads: Option<&Self>, gamepad: Entity) -> bool {
        pads.is_none_or(|pads| !pads.not.contains(&gamepad))
    }

    /// As if this gamepad were or weren't standard (for tests).
    #[cfg(test)]
    pub(crate) fn set(&mut self, gamepad: Entity, standard: bool) {
        if standard {
            self.not.remove(&gamepad);
        } else {
            self.not.insert(gamepad);
        }
    }
}

fn sort_pads(
    mut pads: ResMut<StandardPads>,
    added: Query<(Entity, &Name, &Gamepad), Added<Gamepad>>,
    mut removed: RemovedComponents<Gamepad>,
) {
    for gamepad in removed.read() {
        pads.not.remove(&gamepad);
    }
    for (gamepad, name, pad) in &added {
        let ids = pad.vendor_id().zip(pad.product_id());
        if !crate::wheel_base::standard_pad(name, ids) {
            info!("{name}: not a standard gamepad, the ready-made profiles leave it alone");
            pads.not.insert(gamepad);
        }
    }
}

/// The connected gamepads, with the inputs that have reported a value.
#[derive(SystemParam)]
pub struct Gamepads<'w, 's> {
    gamepads: Query<'w, 's, (Entity, &'static Name, &'static Gamepad)>,
    reported: Res<'w, Reported>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    standard: Option<Res<'w, StandardPads>>,
}

impl Gamepads<'_, '_> {
    /// Whether the binding reads this gamepad (see `Binding::reads`).
    fn reads(&self, binding: &Binding, gamepad: Entity, name: &str) -> bool {
        binding.reads(
            name,
            StandardPads::standard(self.standard.as_deref(), gamepad),
        )
    }

    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .gamepads
            .iter()
            .map(|(_, name, _)| name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Each gamepad's reported inputs and their values.
    fn values(&self) -> impl Iterator<Item = (Entity, &Name, GamepadInput, f32)> {
        self.gamepads
            .iter()
            .flat_map(move |(entity, name, gamepad)| {
                gamepad
                    .analog()
                    .all_axes_and_values()
                    .filter(move |(input, _)| self.reported.0.contains_key(&(entity, **input)))
                    .map(move |(input, value)| (entity, name, *input, value))
            })
    }

    /// Whether a device with the binding's name is connected (the keyboard always is).
    fn connected(&self, binding: &Binding) -> bool {
        match binding.input {
            Input::Key(_) => true,
            Input::Pad(_) => {
                (self.gamepads.iter()).any(|(e, name, _)| self.reads(binding, e, name))
            }
        }
    }

    /// Raw value of a bound input: from the first device with that name that has reported
    /// it (some wheel bases register a second, silent device under the same name); on
    /// `ANY_PAD`, of the standard pads that have, the one farthest from the binding's rest
    /// (so a second pad lying still doesn't hold the one in use back).
    fn raw(&self, binding: &Binding) -> Option<f32> {
        let input = match binding.input {
            Input::Key(key) => return Some(f32::from(u8::from(self.keys.pressed(key)))),
            Input::Pad(input) => input,
        };
        let mut values = (self.gamepads.iter())
            .filter(|(entity, name, _)| {
                self.reads(binding, *entity, name)
                    && self.reported.0.contains_key(&(*entity, input))
            })
            .filter_map(|(_, _, gamepad)| gamepad.get_unclamped(input));
        if binding.any_pad() {
            let off = |v: f32| (v - binding.rest).abs();
            values.reduce(|a, b| if off(b) > off(a) { b } else { a })
        } else {
            values.next()
        }
    }
}

/// A binding's value: steering from -1 to 1, pedals 0 to 1, buttons and keys 0 or 1.
fn binding_value(
    config: &WheelConfig,
    gamepads: &Gamepads,
    action: Action,
    binding: &Binding,
) -> Option<f32> {
    let raw = gamepads.raw(binding)?;
    let curves = &config.profile().curves;
    Some(match action {
        _ if action.whole_axis() => binding.steer(raw),
        Action::Throttle => curves.throttle.at(binding.travel(raw, config.deadzone)),
        Action::Brake => curves.brake.at(binding.travel(raw, config.deadzone)),
        _ if action.analog() => binding.travel(raw, config.deadzone),
        _ => binding.travel(raw, 0.0),
    })
}

/// An action's value in the profile in use, if its input passes `which`.
fn value_of(
    config: &WheelConfig,
    gamepads: &Gamepads,
    action: Action,
    which: impl Fn(&Binding) -> bool,
) -> Option<f32> {
    config
        .profile()
        .bindings_of(action)
        .filter(|b| which(b))
        .filter_map(|b| binding_value(config, gamepads, action, b))
        .reduce(|a, b| if b.abs() > a.abs() { b } else { a })
}

/// An action's value: steering from -1 to 1, pedals 0 to 1, buttons and keys 0 or 1.
pub fn action_value(config: &WheelConfig, gamepads: &Gamepads, action: Action) -> Option<f32> {
    value_of(config, gamepads, action, |_| true)
}

/// How far an action's input is pushed, before its curve: steering -1 to 1 (the
/// wheel's axis over the game's range), pedals 0 to 1. For showing on the curve.
pub fn push_value(config: &WheelConfig, gamepads: &Gamepads, action: Action) -> Option<f32> {
    config
        .profile()
        .bindings_of(action)
        .filter_map(|binding| {
            let raw = gamepads.raw(binding)?;
            Some(match action {
                _ if action.whole_axis() => binding.steer(raw),
                _ => binding.travel(raw, config.deadzone),
            })
        })
        .reduce(|a, b| if b.abs() > a.abs() { b } else { a })
}

/// The other axis of the stick a steering binding is on (a pad's stick's Y for its X),
/// resting at 0, for its radial dead zone; none for any other axis.
fn other_axis(binding: &Binding) -> Option<Binding> {
    let y = match binding.input {
        Input::Pad(GamepadInput::Axis(GamepadAxis::LeftStickX)) => GamepadAxis::LeftStickY,
        Input::Pad(GamepadInput::Axis(GamepadAxis::RightStickX)) => GamepadAxis::RightStickY,
        _ => return None,
    };
    Some(Binding {
        device: binding.device.clone(),
        input: Input::Pad(GamepadInput::Axis(y)),
        rest: 0.0,
        full: 1.0,
    })
}

/// The part of a look stick's travel around its centre that does nothing.
const LOOK_DEADZONE: f32 = 0.12;

/// Turns the profile in use into `WheelInput`, mode by mode (`Mode`):
///
/// - While a menu is shown (focused or not: `MenuFocus::active`) or any text field (the
///   chat's) has the focus, keys and buttons only work that (the Menus mode): nothing of
///   theirs reaches the driving, not even a pedal bound to a key. This runs before `ui::ShieldPlugin` clears the keys, so it must
///   check itself. Axes go on (a held brake pedal must stay held, a wheel keeps
///   steering), and so do the shifter's gates (where the lever is).
/// - While the map is open its bindings come first: an input bound in the Map mode does
///   only that, every other input keeps its driving job.
/// - A Menus binding outside a menu works when its input does nothing else
///   (`Profile::drives_with`): "back" opening the menu.
///
/// Presses are found on the inputs as held, whatever counts: a button that opens a
/// layer (the menu, the map) and does something else there doesn't do that too as it's
/// still held once the layer is open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_wheel(
    config: Res<WheelConfig>,
    base: Res<WheelBase>,
    ffb: Option<Res<crate::wheel_base::ForceFeedback>>,
    gamepads: Gamepads,
    menu: Option<Res<crate::menu::nav::MenuFocus>>,
    map: Option<Res<crate::map::MapView>>,
    mut wheel: ResMut<WheelInput>,
    mut spare: Local<Vec<Action>>,
) {
    let in_menu = menu.is_some_and(|menu| menu.active || menu.text);
    let map_open = !in_menu && map.is_some_and(|map| map.open);
    let profile = config.profile();
    // The map's bindings take their inputs from the driving while it's open.
    let shadowed = |b: &Binding| map_open && profile.uses(Mode::Map, &b.device, b.input);
    let counts = |action: Action, b: &Binding| match action.mode() {
        Mode::Driving => !in_menu && !shadowed(b),
        Mode::Map => map_open,
        Mode::Menus => {
            !matches!(b.input, Input::Key(key) if MENU_KEYS.contains(&key))
                && (in_menu || !profile.drives_with(&b.device, b.input, map_open))
        }
    };
    let active = |action: Action| profile.bindings_of(action).any(|b| counts(action, b));
    let value = |action| {
        value_of(&config, &gamepads, action, |b| {
            (!in_menu || b.input.is_axis()) && !shadowed(b)
        })
    };
    let axis = |action| value_of(&config, &gamepads, action, |b| b.input.is_axis());
    // A wheel base's axis covers the base's range, which may be wider than the game's; any
    // other axis (a stick) covers the game's, on a curve.
    let steering = (config.profile().bindings_of(Action::Steer))
        .filter(|b| b.input.is_axis())
        .filter_map(|b| {
            let value = binding_value(&config, &gamepads, Action::Steer, b)?;
            Some(match base.axis_range(&config, ffb.as_deref(), &b.device) {
                Some(range) => (value * range / 2.0, false),
                // A wheel without force feedback: its curve only, steering directly.
                None if config.profile().plain_wheel => (
                    config.profile().curves.steer.at(value) * base.wheel / 2.0,
                    false,
                ),
                None => {
                    // A stick: its dead zones (radial, with its other axis), then its curve.
                    let stick = &config.profile().stick;
                    let y = other_axis(b).and_then(|y| gamepads.raw(&y)).unwrap_or(0.0);
                    let push = filter::stick_push(value, y, stick.deadzone, stick.outer);
                    (
                        config.profile().curves.steer.at(push) * base.wheel / 2.0,
                        true,
                    )
                }
            })
        })
        .reduce(|a, b| if b.0.abs() > a.0.abs() { b } else { a });
    let angle = steering.map(|(angle, _)| angle);
    let stick = steering
        .is_some_and(|(_, stick)| stick)
        .then_some(config.profile().stick);
    // A handbrake bound to a button or key works the parking brake (and brakes while held
    // when driving); to an axis, it's a lever.
    let button =
        |a: Action, b: &Binding| !a.analog() || (a == Action::Handbrake && !b.input.is_axis());
    // (Into the list of the frame before last: the two kept, their room reused.)
    let mut held = std::mem::take(&mut *spare);
    held.clear();
    held.extend(
        Action::ALL.into_iter().filter(|&a| {
            value_of(&config, &gamepads, a, |b| button(a, b)).is_some_and(|v| v > 0.5)
        }),
    );
    let was = std::mem::take(&mut wheel.held);
    let pressed = |action| active(action) && held.contains(&action) && !was.contains(&action);
    let down = |action| active(action) && held.contains(&action);
    let (mut nav_down, mut nav_pressed) = (0, 0);
    for nav in Nav::ALL.into_iter().filter(|&nav| nav != Nav::Open) {
        if down(Action::Menu(nav)) {
            nav_down |= nav.bit();
        }
        if pressed(Action::Menu(nav)) {
            nav_pressed |= nav.bit();
        }
    }
    let map_move = |action, to: Vec2| if down(action) { to } else { Vec2::ZERO };
    // Each gate is a button held while the lever is in it: the gear is whichever is held.
    // A shifter that isn't connected doesn't count, so the shift buttons work instead.
    let gates = (1..=6).chain([-1]);
    let shifter_bound = gates.clone().any(|gear| {
        (config.profile().bindings_of(Action::Gate(gear)))
            .any(|binding| gamepads.connected(binding))
    });
    let shifter = shifter_bound.then(|| {
        gates
            .clone()
            .find(|&gear| held.contains(&Action::Gate(gear)))
            .unwrap_or(0)
    });
    // A stick never rests exactly at its centre.
    let look = |action| {
        let value = axis(action).filter(|_| !in_menu).unwrap_or(0.0);
        (value.abs() - LOOK_DEADZONE).max(0.0) / (1.0 - LOOK_DEADZONE) * value.signum()
    };
    // A pedal is on keys unless its input is a connected analogue one.
    let keys = |action| {
        !(config.profile().bindings_of(action))
            .any(|b| !b.input.is_digital() && gamepads.connected(b))
    };
    let steer_keys = f32::from(u8::from(down(Action::SteerLeft)))
        - f32::from(u8::from(down(Action::SteerRight)));
    *wheel = WheelInput {
        steer: angle.map(|angle| (angle / (base.wheel / 2.0)).clamp(-1.0, 1.0)),
        stick,
        steer_keys,
        driving_mode: config.profile().driving_mode,
        angle,
        throttle: value(Action::Throttle),
        brake: value(Action::Brake),
        throttle_keys: keys(Action::Throttle),
        throttle_limits: (keys(Action::Throttle) && !down(Action::FullThrottle))
            .then_some(config.profile().throttle_by_gear),
        brake_keys: keys(Action::Brake),
        clutch: value(Action::Clutch),
        handbrake: axis(Action::Handbrake),
        handbrake_toggle: pressed(Action::Handbrake),
        handbrake_held: down(Action::Handbrake),
        shift_up: pressed(Action::ShiftUp),
        shift_down: pressed(Action::ShiftDown),
        ignition: pressed(Action::Ignition),
        reset: pressed(Action::Reset),
        view: pressed(Action::View),
        look_back: down(Action::LookBack),
        look: Vec2::new(look(Action::LookSide), look(Action::LookUp)),
        ignition_held: down(Action::Ignition),
        map: pressed(Action::Map),
        go_in: pressed(Action::GoIn),
        log: pressed(Action::Log),
        indicate_left: pressed(Action::IndicateLeft),
        indicate_right: pressed(Action::IndicateRight),
        hazards: pressed(Action::Hazards),
        horn: down(Action::Horn),
        zoom_in: down(Action::ZoomIn),
        zoom_out: down(Action::ZoomOut),
        menu: pressed(Action::Menu(Nav::Open)),
        map_zoom_in: down(Action::MapZoomIn),
        map_zoom_out: down(Action::MapZoomOut),
        map_move: map_move(Action::MapUp, Vec2::NEG_Y)
            + map_move(Action::MapDown, Vec2::Y)
            + map_move(Action::MapLeft, Vec2::NEG_X)
            + map_move(Action::MapRight, Vec2::X),
        map_destination: pressed(Action::MapDestination),
        map_close: pressed(Action::MapClose),
        nav_down,
        nav_pressed,
        shifter,
        held,
    };
    *spare = was;
}

/// Buttons the central menu presses for the driver (reset, the map, the camera, the ECU
/// log; the screenshot hook a shift up), taken as the wheel's next frame: so a controller
/// without those buttons still has them, and nothing else needs to know about the menu.
#[derive(Resource, Default)]
pub struct MenuPresses {
    press: Vec<Action>,
}

impl MenuPresses {
    pub fn press(&mut self, action: Action) {
        self.press.push(action);
    }
}

fn press_from_menus(mut presses: ResMut<MenuPresses>, mut wheel: ResMut<WheelInput>) {
    for action in std::mem::take(&mut presses.press) {
        match action {
            Action::ShiftUp => wheel.shift_up = true,
            Action::Reset => wheel.reset = true,
            Action::View => wheel.view = true,
            Action::Map => wheel.map = true,
            Action::Log => wheel.log = true,
            _ => {}
        }
    }
}

impl WheelInput {
    /// The driving mode Safe counts: chosen, and no wheel steers.
    pub fn safe(&self) -> bool {
        self.mode_is(filter::DrivingMode::Safe)
    }

    /// The driving mode Drift counts, likewise.
    pub fn drifts(&self) -> bool {
        self.mode_is(filter::DrivingMode::Drift)
    }

    fn mode_is(&self, mode: filter::DrivingMode) -> bool {
        self.driving_mode == mode && !self.wheel_steers()
    }

    /// A steering wheel steers (with force feedback, or by `Profile::plain_wheel`), no keys or
    /// stick: the driver's own traction control and ABS count (`car::DriverAids`), no driving mode.
    pub fn wheel_steers(&self) -> bool {
        self.steer.is_some() && self.stick.is_none()
    }

    /// Whether the button bound to this menu action (of the Menus mode) is held and
    /// counts now (see `read_wheel`).
    pub fn nav_down(&self, nav: Nav) -> bool {
        self.nav_down & nav.bit() != 0
    }

    /// Whether it was pressed this frame and counts.
    pub fn nav_pressed(&self, nav: Nav) -> bool {
        self.nav_pressed & nav.bit() != 0
    }
}

/// Waiting for the driver to move the control to bind to an action.
#[derive(Resource, Default)]
pub struct Capture(pub Option<Capturing>);

/// Something was bound this frame (the key that did it isn't also the menu's).
#[derive(Resource, Default)]
pub struct JustBound(pub bool);

/// What the last binding took away from other actions, for the menu to say: the action
/// bound, the input's name and the actions that had it. The next binding replaces it; the
/// menu clears it when the bindings are left.
#[derive(Resource, Default)]
pub struct Taken(pub Option<(Action, String, Vec<Action>)>);

pub struct Capturing {
    pub action: Action,
    /// Each input's value where it rests: its value when the capture began, or for one
    /// first reported since, the first value it reported.
    start: Vec<(Entity, GamepadInput, f32)>,
    /// Whether the capture has seen a frame (and taken the starting values of every input
    /// reported before it began).
    began: bool,
    /// The inputs clearly pushed so far, for a pedal: each with its rest and its value
    /// farthest from rest.
    pedals: Vec<(Entity, GamepadInput, f32, f32)>,
    /// Keys (no entity) and buttons pressed since the capture began: one binds when it's
    /// let go, so it does nothing as what it was just bound to. A key or button already
    /// down when the capture began (the Enter that began it) isn't among them.
    pressed: Vec<(Option<Entity>, Input)>,
}

impl Capturing {
    pub fn new(action: Action) -> Self {
        Self {
            action,
            start: Vec::new(),
            began: false,
            pedals: Vec::new(),
            pressed: Vec::new(),
        }
    }
}

/// How far (of an axis's -1..1) an axis must move from rest to bind steering or a pedal,
/// and how many times as far as any other axis of its device.
const CLEAR_PUSH: f32 = 0.5;
const CLEAR_RATIO: f32 = 2.0;

/// Steering binds to the first axis clearly pushed (`CLEAR_PUSH`, `CLEAR_RATIO`) from its
/// starting value, buttons and shifter gates to the first button (or key) pressed, once
/// it's let go (bound while held, the press would count as one of what it was bound to:
/// "Menu back" left the bindings at once), and pedals to an axis clearly pushed, once it's
/// been pushed through and released again. Of the inputs clearly pushed meanwhile, a pedal
/// takes the most analogue (`pedal_rank`): some pads send a trigger as an axis and also as
/// a button that switches on part way, which the axis must win though it comes later.
///
/// Keys are read from the window's key messages, not `ButtonInput<KeyCode>`: while the
/// menu row has egui's focus (always, while binding) `ui::ShieldPlugin` resets the keys
/// every frame, and a key let go in a later frame than it went down then never reads as
/// released there.
fn capture(
    mut capture: ResMut<Capture>,
    mut config: ResMut<WheelConfig>,
    gamepads: Gamepads,
    reported: Res<Reported>,
    mut keyboard: MessageReader<KeyboardInput>,
    (mut just, mut taken): (ResMut<JustBound>, ResMut<Taken>),
) {
    just.0 = false;
    // Read every frame, so a capture sees only what happened since it began.
    let keys: Vec<(KeyCode, ButtonState)> = keyboard
        .read()
        .filter(|k| KEYS.contains(&k.key_code))
        .map(|k| (k.key_code, k.state))
        .collect();
    let Some(capturing) = &mut capture.0 else {
        return;
    };
    let action = capturing.action;
    let binding = |name: &Name, input, rest, full| Binding {
        device: name.trim().to_string(),
        input: Input::Pad(input),
        rest,
        full,
    };
    let mut found = None;
    // Any control but one taking a whole axis takes a key.
    if !action.whole_axis() {
        for (key, state) in keys {
            let pressed = (None, Input::Key(key));
            match state {
                ButtonState::Pressed if !capturing.pressed.contains(&pressed) => {
                    capturing.pressed.push(pressed);
                }
                ButtonState::Released if capturing.pressed.contains(&pressed) => {
                    found = found.or(Some(Binding::key(key)));
                }
                _ => {}
            }
        }
    }
    // A handbrake can be a lever (an axis) or a button.
    if found.is_none() && (!action.analog() || action == Action::Handbrake) {
        for (entity, name, gamepad) in &gamepads.gamepads {
            for &button in gamepad.digital().get_just_pressed() {
                let input = Input::Pad(GamepadInput::Button(button));
                capturing.pressed.push((Some(entity), input));
            }
            let released = capturing
                .pressed
                .iter()
                .find_map(|&(e, input)| match input {
                    Input::Pad(GamepadInput::Button(button))
                        if e == Some(entity) && gamepad.digital().just_released(button) =>
                    {
                        Some(button)
                    }
                    _ => None,
                });
            if found.is_none()
                && let Some(button) = released
            {
                found = Some(binding(name, GamepadInput::Button(button), 0.0, 1.0));
            }
        }
    }
    if action.analog() && found.is_none() {
        // Each input's value now and where it was when the capture first saw it (rest).
        let mut moves = Vec::new();
        for (entity, name, input, value) in gamepads.values() {
            let start = match capturing
                .start
                .iter()
                .find(|(e, i, _)| (*e, *i) == (entity, input))
            {
                Some(&(_, _, start)) => start,
                None => {
                    let first = reported.0.get(&(entity, input)).copied();
                    let start = first.filter(|_| capturing.began).unwrap_or(value);
                    capturing.start.push((entity, input, start));
                    start
                }
            };
            moves.push((entity, name, input, value, start));
        }
        capturing.began = true;
        let moved = |m: &(Entity, &Name, GamepadInput, f32, f32)| (m.3 - m.4).abs();
        // A clear push: well away from rest, and at least twice as far as any other axis
        // of the device (a stick pushed left drifts up or down a little, and a pedal's
        // axis is pressed beside a stick's or the wheel's).
        let clear = |m: &(Entity, &Name, GamepadInput, f32, f32)| {
            moved(m) > CLEAR_PUSH
                && moves.iter().all(|other| {
                    other.0 != m.0
                        || other.2 == m.2
                        || !matches!(other.2, GamepadInput::Axis(_))
                        || moved(m) >= CLEAR_RATIO * moved(other)
                })
        };
        if action.whole_axis() {
            // The axis centre is straight ahead; turning left (looking left or up) gives
            // the direction.
            if let Some(&(_, name, input, value, _)) = moves
                .iter()
                .find(|m| matches!(m.2, GamepadInput::Axis(_)) && clear(m))
            {
                found = Some(binding(name, input, 0.0, value));
            }
        } else {
            for m in &moves {
                let known = (capturing.pedals.iter()).any(|p| (p.0, p.1) == (m.0, m.2));
                if !known && clear(m) {
                    capturing.pedals.push((m.0, m.2, m.4, m.3));
                }
            }
            for (e, i, rest, full) in &mut capturing.pedals {
                if let Some(m) = moves.iter().find(|m| (m.0, m.2) == (*e, *i))
                    && (m.3 - *rest).abs() > (*full - *rest).abs()
                {
                    *full = m.3;
                }
            }
            // The most analogue so far (the first of those), bound once it's let go.
            let mut best: Option<&(Entity, GamepadInput, f32, f32)> = None;
            for p in &capturing.pedals {
                if best.is_none_or(|b| pedal_rank(p.1) > pedal_rank(b.1)) {
                    best = Some(p);
                }
            }
            if let Some(&(e, i, rest, full)) = best
                && let Some(&(_, name, input, value, _)) =
                    moves.iter().find(|m| (m.0, m.2) == (e, i))
                && (value - rest).abs() < 0.15 * (full - rest).abs()
            {
                found = Some(binding(name, input, rest, full));
            }
        }
    }
    if let Some(binding) = found {
        let label = binding.label();
        let from = config.bind(action, binding);
        taken.0 = (!from.is_empty()).then_some((action, label, from));
        capture.0 = None;
        just.0 = true;
    }
}

/// How analogue an input is, for a pedal: an axis 2, a pad's analogue trigger button 1, any
/// other button 0.
fn pedal_rank(input: GamepadInput) -> u8 {
    match input {
        GamepadInput::Axis(_) => 2,
        input => u8::from(!Input::Pad(input).is_digital()),
    }
}

/// When the settings are saved: at most once a second, and only if they differ from the file's.
/// (Screens of the menu touch them every frame they're shown, so that they were changed says
/// little, and waiting for it to end would wait for the screen to be left.)
#[derive(Default)]
struct Saving {
    /// Time until they're compared and saved, after they were touched.
    pending: Option<f32>,
    /// The settings as they were loaded or last saved.
    saved: Option<WheelConfig>,
}

impl Saving {
    /// Whether to save `config` now, `touched` this frame, a frame of `dt` after the last;
    /// `leaving` the game, what's left is saved at once.
    fn due(&mut self, config: &WheelConfig, touched: bool, dt: f32, leaving: bool) -> bool {
        let saved = self.saved.get_or_insert_with(|| config.clone());
        if touched && self.pending.is_none() {
            self.pending = Some(1.0);
        }
        let Some(left) = &mut self.pending else {
            return false;
        };
        *left -= dt;
        if *left > 0.0 && !leaving {
            return false;
        }
        self.pending = None;
        let differs = saved != config;
        if differs {
            saved.clone_from(config);
        }
        differs
    }
}

/// Saves the settings as they change, and on leaving the game.
fn save_changes(
    config: Res<WheelConfig>,
    time: Res<Time>,
    mut saving: Local<Saving>,
    mut exits: MessageReader<AppExit>,
) {
    let touched = config.is_changed() && !config.is_added();
    let leaving = exits.read().count() > 0;
    if saving.due(&config, touched, time.delta_secs(), leaving) {
        config.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(input: GamepadInput, rest: f32, full: f32) -> Binding {
        Binding {
            device: "FANATEC CSL DD".into(),
            input: Input::Pad(input),
            rest,
            full,
        }
    }

    #[test]
    fn config_round_trips_through_text() {
        let mut config = WheelConfig {
            base_range: 2520.0,
            ffb_gain: 0.35,
            ffb_road: 4.0,
            ffb_invert: true,
            active: 2,
            ..default()
        };
        config.profiles[2].name = "Wheel and pedals".into();
        config.bind(
            Action::Steer,
            pad(GamepadInput::Axis(GamepadAxis::LeftStickX), 0.0, -0.4),
        );
        config.bind(
            Action::Gate(-1),
            pad(GamepadInput::Button(GamepadButton::Other(300)), 0.0, 1.0),
        );
        config.bind(Action::Reset, Binding::key(KeyCode::F5));
        assert_eq!(WheelConfig::from_text(&config.to_text()), config);
    }

    /// The virtual wheel's settings (the `fake-wheel` skill) are in the format read here:
    /// its profile in use has the wheel, the pedals and a gate, and the keyboard's keys but
    /// gas and brake.
    #[test]
    fn the_fake_wheels_settings_are_read() {
        let text = include_str!("../../tools/dev/wheel-config/car-sim/wheel.cfg");
        let config = WheelConfig::from_text(text);
        let profile = config.profile();
        for action in [
            Action::Steer,
            Action::Throttle,
            Action::Brake,
            Action::Clutch,
            Action::Gate(1),
        ] {
            assert!(
                profile
                    .bindings_of(action)
                    .any(|b| b.device == "Fake Wheel"),
                "{action:?}"
            );
        }
        let keys = Profile::keyboard();
        for (action, key) in &keys.bindings {
            if ![Action::Throttle, Action::Brake].contains(action) {
                assert!(profile.bindings_of(*action).any(|b| b == key), "{action:?}");
            }
        }
        assert_eq!(profile.curves, Curves::linear());
    }

    #[test]
    fn a_control_takes_one_input_and_an_input_one_control() {
        let mut profile = Profile::default();
        for key in [KeyCode::KeyW, KeyCode::ArrowUp, KeyCode::KeyK] {
            assert_eq!(profile.bind(Action::Throttle, Binding::key(key)), []);
        }
        assert_eq!(profile.labels(Action::Throttle), ["K"]);
        // Bound again to the same, nothing is taken from anyone.
        assert_eq!(
            profile.bind(Action::Throttle, Binding::key(KeyCode::KeyK)),
            []
        );
        // Another control takes it, and says from whom.
        assert_eq!(
            profile.bind(Action::Brake, Binding::key(KeyCode::KeyK)),
            [Action::Throttle]
        );
        assert_eq!(profile.bindings_of(Action::Throttle).count(), 0);
        // Steering takes a stick's axis from both pedals on its halves.
        let stick = |full| pad(GamepadInput::Axis(GamepadAxis::LeftStickY), 0.0, full);
        profile.bind(Action::Throttle, stick(1.0));
        assert_eq!(profile.bind(Action::Brake, stick(-1.0)), []);
        assert_eq!(
            profile.bind(Action::Steer, stick(1.0)),
            [Action::Throttle, Action::Brake]
        );
        // Two lines for one control in a file: the later replaces the first.
        let text = "profile 0 Twice\nbind horn key:KeyN 0 1\nbind horn key:KeyJ 0 1\n";
        let config = WheelConfig::from_text(text);
        assert_eq!(config.profiles[0].labels(Action::Horn), ["J"]);
    }

    #[test]
    fn curves_are_fine_near_the_rest_position() {
        let curves = Curves::default();
        assert_eq!(curves.steer.at(0.0), 0.0);
        assert_eq!(curves.steer.at(1.0), 1.0);
        assert_eq!(curves.steer.at(-1.0), -1.0);
        let half = curves.steer.at(0.5);
        assert!((0.25..0.35).contains(&half), "{half}");
        assert_eq!(curves.steer.at(-0.5), -half);
        assert!((Curve::linear().at(0.4) - 0.4).abs() < 1e-6);
        // The throttle's is gentler than the brake's.
        assert!(curves.throttle.at(0.5) > curves.brake.at(0.5));
    }

    #[test]
    fn curves_are_kept_per_profile() {
        let mut config = WheelConfig::default();
        config.profiles[2].curves = Curves {
            steer: Curve::new(&[[0.0, 0.0], [0.3, 0.1], [0.6, 0.5], [1.0, 1.0]]),
            throttle: Curve::linear(),
            brake: Preset::Quick.curve(),
        };
        let back = WheelConfig::from_text(&config.to_text());
        assert_eq!(back, config);
        assert_eq!(back.profiles[0].curves, Curves::default());
    }

    #[test]
    fn a_stick_can_be_throttle_one_way_and_brake_the_other() {
        let stick = |full| pad(GamepadInput::Axis(GamepadAxis::RightStickY), 0.0, full);
        let mut profile = Profile::default();
        profile.bind(Action::Throttle, stick(1.0));
        profile.bind(Action::Brake, stick(-1.0));
        assert_eq!(profile.bindings_of(Action::Throttle).count(), 1);
        assert_eq!(profile.bindings_of(Action::Brake).count(), 1);
        assert_eq!(profile.labels(Action::Throttle), ["RightStickY up"]);
        assert_eq!(profile.labels(Action::Brake), ["RightStickY down"]);
        // Each half reads only its own way.
        let throttle = profile.bindings_of(Action::Throttle).next().unwrap();
        let brake = profile.bindings_of(Action::Brake).next().unwrap();
        assert_eq!(
            (throttle.travel(0.8, 0.0), brake.travel(0.8, 0.0)),
            (0.8, 0.0)
        );
        assert_eq!(
            (throttle.travel(-0.5, 0.0), brake.travel(-0.5, 0.0)),
            (0.0, 0.5)
        );
        // The same half again moves it; the clutch takes a half from the brake.
        profile.bind(Action::Clutch, stick(-0.9));
        assert_eq!(profile.bindings_of(Action::Brake).count(), 0);
        assert_eq!(profile.bindings_of(Action::Throttle).count(), 1);
        // Steering takes the whole axis, and a pedal takes it from steering.
        profile.bind(Action::Steer, stick(1.0));
        assert_eq!(profile.bindings.len(), 1);
        profile.bind(Action::Brake, stick(-1.0));
        assert_eq!(profile.bindings_of(Action::Steer).count(), 0);
        assert_eq!(profile.labels(Action::Brake), ["RightStickY"]);
        // Halves survive the config file.
        let mut config = WheelConfig::default();
        config.bind(Action::Throttle, stick(1.0));
        config.bind(Action::Brake, stick(-1.0));
        assert_eq!(WheelConfig::from_text(&config.to_text()), config);
    }

    #[test]
    fn a_stick_looks_around() {
        let axis = |axis, full| pad(GamepadInput::Axis(axis), 0.0, full);
        let mut config = WheelConfig::default();
        let profile = &mut config.profiles[1];
        // Bound by pushing left and up: those read positive, the other way negative.
        profile.bind(Action::LookSide, axis(GamepadAxis::RightStickX, -0.8));
        profile.bind(Action::LookUp, axis(GamepadAxis::RightStickY, 0.9));
        let side = profile.bindings_of(Action::LookSide).next().unwrap();
        assert_eq!((side.steer(-0.5), side.steer(0.7)), (0.5, -0.7));
        // A look takes the whole axis, from a pedal too.
        profile.bind(Action::Throttle, axis(GamepadAxis::RightStickY, 1.0));
        assert_eq!(profile.bindings_of(Action::LookUp).count(), 0);
        profile.bind(Action::LookUp, axis(GamepadAxis::RightStickY, 0.9));
        assert_eq!(profile.bindings_of(Action::Throttle).count(), 0);
        assert_eq!(WheelConfig::from_text(&config.to_text()), config);
    }

    #[test]
    fn the_keyboard_profile_drives_and_an_empty_one_doesnt() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(WheelConfig::default());
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::KeyA);
        world.insert_resource(keys);
        world.run_system_once(read_wheel).unwrap();
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.throttle, wheel.steer_keys), (Some(1.0), 1.0));
        assert_eq!(wheel.brake, Some(0.0));
        assert!(wheel.throttle_keys && wheel.brake_keys, "keys are ramped");
        assert_eq!(wheel.throttle_limits, Some(DEFAULT_THROTTLE_BY_GEAR));
        // Full power held lifts the limits.
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        world.run_system_once(read_wheel).unwrap();
        assert_eq!(world.resource::<WheelInput>().throttle_limits, None);
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ShiftLeft);
        // While a menu has the focus, no key reaches the driving.
        world.insert_resource(crate::menu::nav::MenuFocus {
            active: true,
            text: false,
        });
        world.run_system_once(read_wheel).unwrap();
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.throttle, wheel.steer_keys), (None, 0.0));
        // Nor while typing in a text field outside the menus (the chat's).
        world.insert_resource(crate::menu::nav::MenuFocus {
            active: false,
            text: true,
        });
        world.run_system_once(read_wheel).unwrap();
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.throttle, wheel.steer_keys), (None, 0.0));
        world.remove_resource::<crate::menu::nav::MenuFocus>();
        world.resource_mut::<WheelConfig>().active = 3;
        world.run_system_once(read_wheel).unwrap();
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.throttle, wheel.steer_keys), (None, 0.0));
    }

    /// Gas and brake are ramped (on keys) unless their input is a connected analogue one:
    /// a pedal works directly once its device is there.
    #[test]
    fn pedals_on_keys_are_told_apart_from_analogue_ones() {
        use bevy::ecs::system::RunSystemOnce;
        assert!(Input::Key(KeyCode::KeyW).is_digital());
        assert!(Input::Pad(GamepadInput::Button(GamepadButton::South)).is_digital());
        assert!(!Input::Pad(GamepadInput::Button(GamepadButton::RightTrigger2)).is_digital());
        assert!(!Input::Pad(GamepadInput::Axis(GamepadAxis::LeftZ)).is_digital());
        let mut world = World::new();
        let mut config = WheelConfig::default();
        config.bind(
            Action::Throttle,
            pad(GamepadInput::Axis(GamepadAxis::LeftZ), -1.0, 1.0),
        );
        world.insert_resource(config);
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.run_system_once(read_wheel).unwrap();
        let wheel = world.resource::<WheelInput>();
        assert!(
            wheel.throttle_keys && wheel.brake_keys,
            "the pedal isn't there"
        );
        world.spawn((Name::new("FANATEC CSL DD"), Gamepad::default()));
        world.run_system_once(read_wheel).unwrap();
        let wheel = world.resource::<WheelInput>();
        assert!(
            !wheel.throttle_keys && wheel.brake_keys,
            "the pedal is there"
        );
        assert_eq!(wheel.throttle_limits, None, "a pedal is never limited");
    }

    /// A frame of binding: the capture, then the wheel read as the game does.
    fn bind_frame(world: &mut World) -> bool {
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(capture).unwrap();
        world.run_system_once(read_wheel).unwrap();
        let back = world.resource::<WheelInput>().nav_down(Nav::Back);
        // The frame's presses and releases are over.
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        world.resource_mut::<Messages<KeyboardInput>>().clear();
        let mut pads = world.query::<&mut Gamepad>();
        for mut pad in pads.iter_mut(world) {
            pad.digital_mut().clear();
        }
        back
    }

    /// A key goes down or up, as the window tells it: a key message, and the keys' state.
    fn set_key(world: &mut World, key: KeyCode, down: bool) {
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        if down {
            keys.press(key);
        } else {
            keys.release(key);
        }
        world.write_message(KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: if down {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    fn set_button(world: &mut World, pad: Entity, button: GamepadButton, down: bool) {
        let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
        if down {
            gamepad.digital_mut().press(button);
        } else {
            gamepad.digital_mut().release(button);
        }
        let value = f32::from(u8::from(down));
        (gamepad.analog_mut()).set(GamepadInput::Button(button), value);
        let mut reported = world.resource_mut::<Reported>();
        (reported.0)
            .entry((pad, GamepadInput::Button(button)))
            .or_insert(value);
    }

    fn set_axis(world: &mut World, pad: Entity, axis: GamepadAxis, value: f32) {
        let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
        gamepad.analog_mut().set(GamepadInput::Axis(axis), value);
        let mut reported = world.resource_mut::<Reported>();
        (reported.0)
            .entry((pad, GamepadInput::Axis(axis)))
            .or_insert(value);
    }

    /// Binds an action on one stick moved through these (x, y), from the centre.
    fn bind_on_stick(world: &mut World, pad: Entity, action: Action, moves: &[(f32, f32)]) {
        let stick = |world: &mut World, (x, y)| {
            set_axis(world, pad, GamepadAxis::LeftStickX, x);
            set_axis(world, pad, GamepadAxis::LeftStickY, y);
        };
        stick(world, (0.0, 0.0));
        bind_frame(world);
        world.insert_resource(Capture(Some(Capturing::new(action))));
        bind_frame(world);
        for &at in moves {
            assert!(
                world.resource::<Capture>().0.is_some(),
                "{action:?} bound early"
            );
            stick(world, at);
            bind_frame(world);
        }
        assert!(
            world.resource::<Capture>().0.is_none(),
            "{action:?} not bound"
        );
        stick(world, (0.0, 0.0));
        bind_frame(world);
    }

    /// Gas up and brake down one stick and steering across it: each binds only on a clear
    /// push, whichever comes first, though the stick drifts the other way a little first.
    /// (Steering bound to the first axis moved 0.15 took the pedals' axis.)
    #[test]
    fn one_stick_steers_and_works_both_pedals() {
        for steering_first in [false, true] {
            let mut world = World::new();
            world.insert_resource(WheelConfig {
                active: 2,
                ..default()
            });
            world.init_resource::<WheelBase>();
            world.init_resource::<Reported>();
            world.init_resource::<WheelInput>();
            world.init_resource::<JustBound>();
            world.init_resource::<Taken>();
            world.init_resource::<Capture>();
            world.init_resource::<ButtonInput<KeyCode>>();
            world.init_resource::<Messages<KeyboardInput>>();
            let pad = world.spawn((Name::new("Pad"), Gamepad::default())).id();
            let steer = [(-0.1, 0.25), (-0.4, 0.3), (-0.7, 0.3)];
            let throttle = [
                (0.25, 0.1),
                (0.3, 0.5),
                (0.3, 0.9),
                (0.2, 1.0),
                (0.1, 0.4),
                (0.0, 0.05),
            ];
            let brake = [
                (0.25, -0.1),
                (-0.3, -0.5),
                (0.3, -0.9),
                (0.2, -1.0),
                (0.0, -0.05),
            ];
            if steering_first {
                bind_on_stick(&mut world, pad, Action::Steer, &steer);
            }
            bind_on_stick(&mut world, pad, Action::Throttle, &throttle);
            bind_on_stick(&mut world, pad, Action::Brake, &brake);
            if !steering_first {
                bind_on_stick(&mut world, pad, Action::Steer, &steer);
            }
            let profile = world.resource::<WheelConfig>().profile();
            assert_eq!(profile.labels(Action::Throttle), ["LeftStickY up"]);
            assert_eq!(profile.labels(Action::Brake), ["LeftStickY down"]);
            assert_eq!(profile.labels(Action::Steer), ["LeftStickX"]);
            assert_eq!(world.resource::<Taken>().0, None);
            // Left and up together: steering left and gas.
            set_axis(&mut world, pad, GamepadAxis::LeftStickX, -0.5);
            set_axis(&mut world, pad, GamepadAxis::LeftStickY, 0.6);
            bind_frame(&mut world);
            let wheel = world.resource::<WheelInput>();
            assert!(wheel.steer.is_some_and(|s| s > 0.0), "{:?}", wheel.steer);
            assert!(wheel.throttle.is_some_and(|t| t > 0.0));
            assert_eq!(wheel.brake, Some(0.0));
        }
    }

    /// A pad in DirectInput mode (an 8BitDo's) sends each trigger as an axis and as a button
    /// that switches on part way, and an untouched trigger reports nothing until pressed.
    /// Pressed in the capture, the pedal is the analogue one, at rest when let go, though the
    /// button came first and the trigger was half in by the end of its first frame. (The
    /// button bound, or the pedal read full at rest.) Either way round: the trigger an axis
    /// and the button `RightTrigger2`, or the trigger the pad's analogue `LeftTrigger2` and
    /// the button another.
    #[test]
    fn a_pedal_binds_the_analogue_trigger_at_rest_when_let_go() {
        let cases = [
            (
                GamepadInput::Axis(GamepadAxis::Other(9)),
                GamepadButton::RightTrigger2,
                -1.0,
            ),
            (
                GamepadInput::Button(GamepadButton::LeftTrigger2),
                GamepadButton::Other(8),
                0.0,
            ),
        ];
        for (trigger, button, rest) in cases {
            let mut world = World::new();
            world.insert_resource(WheelConfig {
                active: 2,
                ..default()
            });
            world.init_resource::<WheelBase>();
            world.init_resource::<Reported>();
            world.init_resource::<WheelInput>();
            world.init_resource::<JustBound>();
            world.init_resource::<Taken>();
            world.init_resource::<ButtonInput<KeyCode>>();
            world.init_resource::<Messages<KeyboardInput>>();
            let pad = world.spawn((Name::new("Pad"), Gamepad::default())).id();
            let set_trigger = |world: &mut World, value: f32| {
                let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
                gamepad.analog_mut().set(trigger, value);
                let mut reported = world.resource_mut::<Reported>();
                // The first event of the press, just off rest.
                (reported.0).entry((pad, trigger)).or_insert(rest + 0.02);
            };
            world.insert_resource(Capture(Some(Capturing::new(Action::Throttle))));
            bind_frame(&mut world);
            // Pressed: the button and half the trigger in the first frame, then all of it.
            set_trigger(&mut world, (rest + 1.0) / 2.0);
            set_button(&mut world, pad, button, true);
            bind_frame(&mut world);
            set_trigger(&mut world, 1.0);
            bind_frame(&mut world);
            // Let go: the button first.
            set_trigger(&mut world, (rest + 1.0) / 2.0);
            set_button(&mut world, pad, button, false);
            bind_frame(&mut world);
            assert!(world.resource::<Capture>().0.is_some(), "{trigger:?}");
            set_trigger(&mut world, rest);
            bind_frame(&mut world);
            assert!(world.resource::<Capture>().0.is_none(), "{trigger:?}");
            let profile = world.resource::<WheelConfig>().profile();
            let bound: Vec<_> = profile.bindings_of(Action::Throttle).collect();
            assert_eq!(bound.len(), 1);
            assert_eq!(bound[0].input, Input::Pad(trigger));
            assert_eq!(bound[0].full, 1.0);
            // No gas at rest, full gas pressed.
            assert_eq!(world.resource::<WheelInput>().throttle, Some(0.0));
            set_trigger(&mut world, 1.0);
            bind_frame(&mut world);
            assert_eq!(world.resource::<WheelInput>().throttle, Some(1.0));
        }
    }

    #[test]
    fn a_button_binds_when_let_go_and_does_nothing_meanwhile() {
        let mut world = World::new();
        world.insert_resource(WheelConfig {
            active: 2,
            ..default()
        });
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<JustBound>();
        world.init_resource::<Taken>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<KeyboardInput>>();
        let pad = world
            .spawn((Name::new("Fake Wheel"), Gamepad::default()))
            .id();
        let back = GamepadButton::Other(5);
        world.insert_resource(Capture(Some(Capturing::new(Action::Menu(Nav::Back)))));
        // Pressed: nothing bound yet, nothing pressed.
        set_button(&mut world, pad, back, true);
        assert!(!bind_frame(&mut world));
        assert!(world.resource::<Capture>().0.is_some());
        assert!(!bind_frame(&mut world));
        // Let go: bound, and still nothing pressed.
        set_button(&mut world, pad, back, false);
        assert!(!bind_frame(&mut world));
        assert!(world.resource::<Capture>().0.is_none());
        assert!(world.resource::<JustBound>().0);
        let labels = world
            .resource::<WheelConfig>()
            .profile()
            .labels(Action::Menu(Nav::Back));
        assert_eq!(labels.len(), 1);
        assert!(!bind_frame(&mut world));
        // The next press is "back".
        set_button(&mut world, pad, back, true);
        assert!(bind_frame(&mut world));
    }

    #[test]
    fn what_was_down_when_binding_began_isnt_bound() {
        let mut world = World::new();
        world.insert_resource(WheelConfig::default());
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<JustBound>();
        world.init_resource::<Taken>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<KeyboardInput>>();
        world.init_resource::<Capture>();
        let pad = world.spawn((Name::new("Pad"), Gamepad::default())).id();
        // South (choose) and a key, pressed before the capture: the press that began it.
        set_button(&mut world, pad, GamepadButton::South, true);
        set_key(&mut world, KeyCode::KeyJ, true);
        bind_frame(&mut world);
        world.insert_resource(Capture(Some(Capturing::new(Action::View))));
        bind_frame(&mut world);
        set_button(&mut world, pad, GamepadButton::South, false);
        set_key(&mut world, KeyCode::KeyJ, false);
        bind_frame(&mut world);
        assert!(world.resource::<Capture>().0.is_some());
        // A key pressed and let go in the capture is bound, on its release.
        set_key(&mut world, KeyCode::KeyK, true);
        bind_frame(&mut world);
        assert!(world.resource::<Capture>().0.is_some());
        assert!(!world.resource::<WheelInput>().view);
        set_key(&mut world, KeyCode::KeyK, false);
        bind_frame(&mut world);
        assert!(world.resource::<Capture>().0.is_none());
        assert!(!world.resource::<WheelInput>().view);
        let config = world.resource::<WheelConfig>();
        let views: Vec<_> = config.profile().bindings_of(Action::View).collect();
        assert!(views.iter().any(|b| b.input == Input::Key(KeyCode::KeyK)));
        assert!(!views.iter().any(|b| b.input == Input::Key(KeyCode::KeyJ)));
    }

    /// While binding, the menu row has egui's focus, so `ui::ShieldPlugin` resets the keys
    /// after every frame: a key let go frames after it went down still binds (it did only
    /// when both came in the same frame), and Esc, the menu's, never does. Taken from
    /// another control, the menu is told.
    #[test]
    fn a_key_binds_though_the_menu_resets_the_keys() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(WheelConfig::default());
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<JustBound>();
        world.init_resource::<Taken>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<KeyboardInput>>();
        world.insert_resource(Capture(Some(Capturing::new(Action::Horn))));
        let frame = |world: &mut World| {
            world.run_system_once(capture).unwrap();
            world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
            world.resource_mut::<Messages<KeyboardInput>>().clear();
        };
        set_key(&mut world, KeyCode::Escape, true);
        frame(&mut world);
        set_key(&mut world, KeyCode::Escape, false);
        frame(&mut world);
        set_key(&mut world, KeyCode::KeyM, true);
        frame(&mut world);
        frame(&mut world);
        assert!(world.resource::<Capture>().0.is_some());
        set_key(&mut world, KeyCode::KeyM, false);
        frame(&mut world);
        assert!(world.resource::<Capture>().0.is_none());
        let config = world.resource::<WheelConfig>();
        assert_eq!(config.profile().labels(Action::Horn), ["M"]);
        // M was the map's: the menu says so.
        let taken = world.resource::<Taken>().0.clone();
        assert_eq!(taken, Some((Action::Horn, "M".into(), vec![Action::Map])));
    }

    /// Each profile keeps its driving mode in `wheel.cfg`; an older file's countersteer help
    /// (or the switch before that), on or off, and the mode Manual there once was read as Safe,
    /// as do no line and a word it doesn't know.
    #[test]
    fn the_driving_mode_is_saved_and_an_older_countersteer_help_read() {
        use filter::DrivingMode::{self, *};
        let mut config = WheelConfig::default();
        assert!(config.profiles.iter().all(|p| p.driving_mode == Safe));
        for (profile, mode) in config.profiles.iter_mut().zip(DrivingMode::ALL) {
            profile.driving_mode = mode;
        }
        let text = config.to_text();
        let modes = |text: &str| -> Vec<DrivingMode> {
            let read = WheelConfig::from_text(text);
            read.profiles.iter().map(|p| p.driving_mode).collect()
        };
        assert_eq!(modes(&text)[..2], DrivingMode::ALL);
        let line = "driving_mode drift";
        let old = |key: &str, word: &str| {
            let old = text.replace(line, &format!("{key} {word}"));
            assert_ne!(old, text);
            modes(&old)[1]
        };
        for (word, mode) in [
            ("true", Safe),
            ("stable", Safe),
            ("lively", Safe),
            ("drift", Drift),
            ("false", Safe),
            ("off", Safe),
            ("sideways", Safe),
        ] {
            assert_eq!(old("countersteer_help", word), mode, "{word}");
        }
        assert_eq!(old("driving_mode", "manual"), Safe);
        assert_eq!(modes(&text.replace(&format!("{line}\n"), ""))[1], Safe);
    }

    /// Each profile keeps its stick steering and whether its axis is a plain wheel in
    /// `wheel.cfg`; out of range it's clamped, a broken line or none (an older file's)
    /// leaves the defaults.
    #[test]
    fn stick_steering_is_saved_per_profile() {
        use filter::{DrivingMode, StickSteering};
        let mut config = WheelConfig::default();
        config.profiles[1].stick = StickSteering {
            rate: 2.5,
            reach: 0.9,
            deadzone: 0.1,
            outer: 0.02,
        };
        config.profiles[2].plain_wheel = true;
        config.profiles[1].driving_mode = DrivingMode::Drift;
        let line = "stick 2.5 0.9 0.1 0.02";
        let text = config.to_text();
        assert!(text.contains(&format!("{line}\n")), "{text}");
        let read = WheelConfig::from_text(&text);
        assert_eq!(read.profiles[1].stick, config.profiles[1].stick);
        assert_eq!(read.profiles[0].stick, StickSteering::default());
        assert!(read.profiles[2].plain_wheel && !read.profiles[1].plain_wheel);
        let mode = |config: &WheelConfig, i: usize| config.profiles[i].driving_mode;
        assert_eq!(mode(&read, 1), DrivingMode::Drift);
        assert_eq!(mode(&read, 2), DrivingMode::Safe);
        // An older file without the line: Safe.
        let old = text.replace("driving_mode drift\n", "");
        assert_ne!(old, text);
        let old = WheelConfig::from_text(&old);
        assert_eq!(mode(&old, 1), DrivingMode::Safe);
        let wild = WheelConfig::from_text(&text.replace(line, "stick 99 3 2 2"));
        let stick = wild.profiles[1].stick;
        assert_eq!(
            (stick.rate, stick.reach, stick.deadzone, stick.outer),
            (
                *filter::STICK_RATES.end(),
                *filter::STICK_REACHES.end(),
                filter::STICK_MOST_DEADZONE,
                filter::STICK_MOST_OUTER
            )
        );
        for broken in ["stick 2.5 0.9", "stick grip 2.5 0.4 0.1 0.02", ""] {
            let read = WheelConfig::from_text(&text.replace(line, broken));
            assert_eq!(read.profiles[1].stick, StickSteering::default(), "{broken}");
        }
    }

    /// A stick's dead zones: nothing inside the middle one, whatever way the stick is
    /// pushed (radial: pushed ahead, no steering), full before the rim, smooth between.
    #[test]
    fn a_sticks_dead_zones() {
        use filter::stick_push;
        assert_eq!(stick_push(0.05, 0.0, 0.08, 0.05), 0.0);
        assert_eq!(
            stick_push(0.05, 0.05, 0.08, 0.05),
            0.0,
            "inside, diagonally"
        );
        assert!(stick_push(0.07, 0.9, 0.08, 0.05).abs() < 0.08, "ahead");
        assert_eq!(stick_push(0.95, 0.0, 0.08, 0.05), 1.0);
        assert_eq!(stick_push(-0.96, 0.0, 0.08, 0.05), -1.0);
        let half = stick_push(0.08 + 0.87 / 2.0, 0.0, 0.08, 0.05);
        assert!((half - 0.5).abs() < 1e-5, "{half}");
        assert_eq!(stick_push(0.3, 0.0, 0.0, 0.0), 0.3, "none");
        assert_eq!(stick_push(f32::NAN, 0.0, 0.08, 0.05), 0.0);
    }

    #[test]
    fn the_throttle_on_keys_is_limited_by_gear() {
        let limits = DEFAULT_THROTTLE_BY_GEAR;
        let at = |gear| throttle_limit(&limits, gear);
        assert_eq!((at(1), at(2), at(3)), (0.6, 0.8, 1.0));
        assert_eq!(at(-1), 0.6, "reverse as first");
        assert_eq!(at(0), 1.0, "neutral revs freely");
        let mut limits = limits;
        limits[5] = 0.7;
        assert_eq!(throttle_limit(&limits, 7), 0.7, "seventh as sixth");
        assert_eq!(throttle_limit(&limits, 10), 0.7);
        assert_eq!(
            Profile::keyboard().throttle_by_gear,
            DEFAULT_THROTTLE_BY_GEAR
        );
        // Each profile keeps its own; out of range, they're clamped; without the line (an
        // unknown one in its place) or with a broken one, the defaults.
        let mut config = WheelConfig::default();
        config.profiles[0].throttle_by_gear = [0.5, 0.65, 0.9, 1.0, 1.0, 0.95];
        let text = config.to_text();
        assert!(
            text.contains("throttle_by_gear 0.5 0.65 0.9 1 1 0.95\n"),
            "{text}"
        );
        let read = WheelConfig::from_text(&text);
        assert_eq!(
            read.profiles[0].throttle_by_gear,
            [0.5, 0.65, 0.9, 1.0, 1.0, 0.95]
        );
        assert_eq!(read.profiles[1].throttle_by_gear, DEFAULT_THROTTLE_BY_GEAR);
        let clamped = text.replace("throttle_by_gear 0.5 ", "throttle_by_gear 0.1 ");
        let read = WheelConfig::from_text(&clamped);
        assert_eq!(read.profiles[0].throttle_by_gear[0], LEAST_THROTTLE_LIMIT);
        let unknown = text.replace(
            "throttle_by_gear 0.5 0.65 0.9 1 1 0.95",
            "max_throttle 0.65",
        );
        let read = WheelConfig::from_text(&unknown);
        assert_eq!(read.profiles[0].throttle_by_gear, DEFAULT_THROTTLE_BY_GEAR);
        assert_eq!(read.profiles[0].bindings, config.profiles[0].bindings);
        let short = text.replace(
            "throttle_by_gear 0.5 0.65 0.9 1 1 0.95",
            "throttle_by_gear 0.5 0.65",
        );
        let read = WheelConfig::from_text(&short);
        assert_eq!(read.profiles[0].throttle_by_gear, DEFAULT_THROTTLE_BY_GEAR);
    }

    #[test]
    fn pedals_map_either_way_round() {
        let pedal = |rest, full| pad(GamepadInput::Axis(GamepadAxis::Other(2)), rest, full);
        // Resting at -1 and pressed at 1, or inverted: half way is half travel either way.
        assert!((pedal(-1.0, 1.0).travel(0.0, 0.0) - 0.5).abs() < 1e-6);
        assert!((pedal(1.0, -1.0).travel(0.0, 0.0) - 0.5).abs() < 1e-6);
        // The dead zone swallows a little noise at rest and saturates at the end.
        assert_eq!(pedal(-1.0, 1.0).travel(-0.97, 0.02), 0.0);
        assert_eq!(pedal(-1.0, 1.0).travel(0.97, 0.02), 1.0);
        // Steering uses the whole axis; `full` only gives the direction.
        assert_eq!(pedal(0.0, -0.3).steer(-0.5), 0.5);
    }

    #[test]
    fn disconnected_shifter_leaves_shifting_to_the_keys() {
        use bevy::ecs::system::RunSystemOnce;
        let mut config = WheelConfig::default();
        config.bind(
            Action::Gate(1),
            pad(GamepadInput::Button(GamepadButton::Other(300)), 0.0, 1.0),
        );
        let mut world = World::new();
        world.insert_resource(config);
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.run_system_once(read_wheel).unwrap();
        assert_eq!(world.resource::<WheelInput>().shifter, None);
    }

    /// The Xbox controller's profile is the user's mapping, every binding on any standard
    /// pad, bound as the capture would (whole axes pushed left or up, the triggers as
    /// analogue pedals), with a gamepad's settings; bound one by one, no binding takes an
    /// input from another of its mode.
    #[test]
    fn the_xbox_profile_is_complete_and_takes_an_input_once_a_mode() {
        use GamepadButton::*;
        let xbox = Profile::xbox();
        assert_eq!(xbox.name, "Xbox controller");
        let axis = |axis| Input::Pad(GamepadInput::Axis(axis));
        let button = |button| Input::Pad(GamepadInput::Button(button));
        let expected = [
            (Action::Steer, axis(GamepadAxis::LeftStickX), -1.0),
            (Action::LookSide, axis(GamepadAxis::RightStickX), -1.0),
            (Action::LookUp, axis(GamepadAxis::RightStickY), 1.0),
            (Action::Throttle, button(RightTrigger2), 1.0),
            (Action::Brake, button(LeftTrigger2), 1.0),
            (Action::Handbrake, button(East), 1.0),
            (Action::ShiftUp, button(RightTrigger), 1.0),
            (Action::ShiftDown, button(LeftTrigger), 1.0),
            (Action::Ignition, button(North), 1.0),
            (Action::Reset, button(DPadUp), 1.0),
            (Action::View, button(DPadLeft), 1.0),
            (Action::LookBack, button(West), 1.0),
            (Action::Map, button(South), 1.0),
            (Action::GoIn, button(DPadRight), 1.0),
            (Action::Horn, button(RightThumb), 1.0),
            (Action::Menu(Nav::Open), button(Start), 1.0),
            (Action::Menu(Nav::Up), button(DPadUp), 1.0),
            (Action::Menu(Nav::Down), button(DPadDown), 1.0),
            (Action::Menu(Nav::Left), button(DPadLeft), 1.0),
            (Action::Menu(Nav::Right), button(DPadRight), 1.0),
            (Action::Menu(Nav::Confirm), button(South), 1.0),
            (Action::Menu(Nav::Back), button(East), 1.0),
            (Action::Menu(Nav::Close), button(Start), 1.0),
            (Action::MapZoomIn, button(RightTrigger), 1.0),
            (Action::MapZoomOut, button(LeftTrigger), 1.0),
            (Action::MapUp, button(DPadUp), 1.0),
            (Action::MapDown, button(DPadDown), 1.0),
            (Action::MapLeft, button(DPadLeft), 1.0),
            (Action::MapRight, button(DPadRight), 1.0),
            (Action::MapDestination, button(Select), 1.0),
            (Action::MapClose, button(South), 1.0),
        ];
        for action in Action::ALL {
            let bound: Vec<_> = xbox.bindings_of(action).collect();
            match expected.iter().find(|(a, _, _)| *a == action) {
                Some(&(_, input, full)) => {
                    assert_eq!(bound.len(), 1, "{action:?}");
                    let b = bound[0];
                    assert_eq!((b.input, b.rest, b.full), (input, 0.0, full), "{action:?}");
                    assert!(b.any_pad(), "{action:?}");
                }
                None => assert!(bound.is_empty(), "{action:?} is bound"),
            }
        }
        assert_eq!(xbox.bindings.len(), expected.len());
        // Steering left and looking left and up read positive, the other way negative.
        let steer = xbox.bindings_of(Action::Steer).next().unwrap();
        assert_eq!((steer.steer(-0.5), steer.steer(0.5)), (0.5, -0.5));
        let up = xbox.bindings_of(Action::LookUp).next().unwrap();
        assert_eq!(up.steer(0.5), 0.5);
        // The triggers are analogue pedals, as the capture prefers them (`pedal_rank`).
        for action in [Action::Throttle, Action::Brake] {
            let b = xbox.bindings_of(action).next().unwrap();
            let Input::Pad(input) = b.input else {
                panic!("{action:?} on a key")
            };
            assert!(
                !b.input.is_digital() && pedal_rank(input) == 1,
                "{action:?}"
            );
            assert_eq!((b.travel(0.0, 0.0), b.travel(1.0, 0.0)), (0.0, 1.0));
        }
        // No input twice in a mode: bound one by one, nothing is taken.
        let mut again = Profile::default();
        for (action, binding) in &xbox.bindings {
            assert_eq!(again.bind(*action, binding.clone()), [], "{action:?}");
        }
        assert_eq!(again.bindings, xbox.bindings);
        // A gamepad's settings.
        let pad = Profile::default();
        assert_eq!(xbox.curves, Curves::default());
        assert_eq!(xbox.stick, pad.stick);
        assert_eq!(xbox.throttle_by_gear, pad.throttle_by_gear);
        assert_eq!(xbox.driving_mode, filter::DrivingMode::Safe);
        assert!(!xbox.plain_wheel);
    }

    /// A fresh config has the Xbox controller's profile second, the others empty, and it
    /// is written and read back as it is.
    #[test]
    fn a_fresh_config_has_the_xbox_profile_second() {
        let config = WheelConfig::default();
        assert_eq!(config.profiles.len(), PROFILES);
        assert_eq!(config.profiles[0], Profile::keyboard());
        assert_eq!(config.profiles[1], Profile::xbox());
        for (i, profile) in config.profiles.iter().enumerate().skip(2) {
            assert_eq!(profile.name, format!("Profile {}", i + 1));
            assert!(profile.bindings.is_empty());
        }
        let text = config.to_text();
        assert!(
            text.contains("bind steer axis:LeftStickX 0 -1 *\n"),
            "{text}"
        );
        assert!(text.contains("bind throttle button:RightTrigger2 0 1 *\n"));
        let read = WheelConfig::from_text(&text);
        assert_eq!(read, config);
        assert_eq!(read.profiles[1], Profile::xbox());
    }

    /// A binding on any pad reads a standard pad of any name, never one that isn't (a wheel
    /// base, pedals); a binding by name only its device, as ever.
    #[test]
    fn an_any_pad_binding_matches_a_pad_of_any_name() {
        let any = Binding::on_any_pad(GamepadInput::Button(GamepadButton::South), 0.0, 1.0);
        for name in [
            "Xbox Wireless Controller",
            "Microsoft X-Box 360 pad",
            "Xbox Series X Controller  ",
        ] {
            assert!(any.reads(name, true), "{name}");
            assert!(!any.reads(name, false), "{name}");
        }
        let named = pad(GamepadInput::Button(GamepadButton::South), 0.0, 1.0);
        assert!(!named.any_pad());
        assert!(named.reads("FANATEC CSL DD", true) && named.reads("FANATEC CSL DD", false));
        assert!(!named.reads("Xbox Wireless Controller", true));
        assert!(!Binding::key(KeyCode::KeyW).any_pad());
        // The menus' rule for a pad's standard buttons sees the binding on any pad.
        let xbox = Profile::xbox();
        let start = Input::Pad(GamepadInput::Button(GamepadButton::Start));
        assert!(xbox.drives_with("Xbox Wireless Controller", start, false));
        let down = Input::Pad(GamepadInput::Button(GamepadButton::DPadDown));
        assert!(!xbox.drives_with("Xbox Wireless Controller", down, false));
        assert!(xbox.drives_with("Xbox Wireless Controller", down, true));
        // A pad is never a wheel base: its stick steers as a stick.
        let base = WheelBase::default();
        assert_eq!(
            base.axis_range(&WheelConfig::default(), None, ANY_PAD),
            None
        );
    }

    /// With the Xbox controller's profile in use, a pad of any name drives: its right
    /// trigger is gas, its left the brake, its left stick steers (as a stick). A wheel
    /// base connected beside it, turned, doesn't steer, nor does a second pad lying still
    /// hold the first back.
    #[test]
    fn an_xbox_pad_drives_through_its_profile() {
        let mut world = wheel_world(WheelConfig {
            active: 1,
            ..default()
        });
        world.init_resource::<StandardPads>();
        let set = |world: &mut World, pad: Entity, input: GamepadInput, value: f32| {
            let mut gamepad = world.get_mut::<Gamepad>(pad).unwrap();
            gamepad.analog_mut().set(input, value);
            world.resource_mut::<Reported>().insert(pad, input, value);
        };
        let trigger = |button| GamepadInput::Button(button);
        let stick_x = GamepadInput::Axis(GamepadAxis::LeftStickX);
        let wheel_base = (world.spawn((Name::new("FANATEC CSL DD"), Gamepad::default()))).id();
        (world.resource_mut::<StandardPads>()).set(wheel_base, false);
        set(&mut world, wheel_base, stick_x, -1.0);
        let idle = (world.spawn((Name::new("Microsoft X-Box 360 pad"), Gamepad::default()))).id();
        set(&mut world, idle, stick_x, 0.0);
        set(&mut world, idle, trigger(GamepadButton::RightTrigger2), 0.0);
        let pad = (world.spawn((Name::new("Xbox Wireless Controller"), Gamepad::default()))).id();
        set(&mut world, pad, trigger(GamepadButton::RightTrigger2), 0.0);
        set(&mut world, pad, trigger(GamepadButton::LeftTrigger2), 0.0);
        set(&mut world, pad, stick_x, 0.0);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.throttle, wheel.brake), (Some(0.0), Some(0.0)));
        assert_eq!(
            wheel.steer,
            Some(0.0),
            "the wheel base turned doesn't steer"
        );
        assert!(!wheel.throttle_keys && !wheel.brake_keys, "analogue pedals");
        // Gas and steering left.
        set(&mut world, pad, trigger(GamepadButton::RightTrigger2), 0.8);
        set(&mut world, pad, stick_x, -0.7);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(
            wheel.throttle.is_some_and(|t| t > 0.3),
            "{:?}",
            wheel.throttle
        );
        assert_eq!(wheel.brake, Some(0.0));
        assert!(wheel.steer.is_some_and(|s| s > 0.3), "{:?}", wheel.steer);
        assert!(wheel.stick.is_some(), "steers as a stick");
        // Off the gas, braking and steering right.
        set(&mut world, pad, trigger(GamepadButton::RightTrigger2), 0.0);
        set(&mut world, pad, trigger(GamepadButton::LeftTrigger2), 1.0);
        set(&mut world, pad, stick_x, 1.0);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert_eq!(wheel.throttle, Some(0.0));
        assert!(wheel.brake.is_some_and(|b| b > 0.99), "{:?}", wheel.brake);
        assert!(wheel.steer.is_some_and(|s| s < -0.9), "{:?}", wheel.steer);
    }

    #[test]
    fn device_names_match_without_padding() {
        let mut config = WheelConfig::default();
        let mut binding = pad(GamepadInput::Axis(GamepadAxis::LeftStickX), 0.0, 1.0);
        binding.device = "Fanatec FANATEC Wheel    ".into();
        config.bind(Action::Steer, binding);
        let loaded = WheelConfig::from_text(&config.to_text());
        assert!(
            loaded
                .binding(Action::Steer)
                .unwrap()
                .is_on("Fanatec FANATEC Wheel    ")
        );
    }

    /// The fake wheel's settings as they were before the modes (`wheel.cfg` without its
    /// `modes` line).
    const BEFORE_MODES: &str = "\
# car-sim wheel settings\n\
base_range 540\n\
deadzone 0.02\n\
ffb_gain 0.5\n\
ffb_road 1.5\n\
ffb_enabled true\n\
ffb_invert false\n\
active 0\n\
profile 0 Fake wheel\n\
curve steer 0,0 1,1\n\
curve throttle 0,0 1,1\n\
curve brake 0,0 1,1\n\
max_throttle 1\n\
bind full_throttle key:ShiftLeft 0 1\n\
bind steer_left key:KeyA 0 1\n\
bind steer_right key:KeyD 0 1\n\
bind handbrake key:Space 0 1\n\
bind shift_up key:KeyE 0 1\n\
bind shift_down key:KeyQ 0 1\n\
bind ignition key:KeyI 0 1\n\
bind reset key:KeyR 0 1\n\
bind view key:KeyC 0 1\n\
bind look_back key:KeyB 0 1\n\
bind map key:KeyM 0 1\n\
bind log key:KeyL 0 1\n\
bind indicate_left key:Comma 0 1\n\
bind indicate_right key:Period 0 1\n\
bind hazards key:Backslash 0 1\n\
bind horn key:KeyN 0 1\n\
bind zoom_in key:BracketRight 0 1\n\
bind zoom_out key:Slash 0 1\n\
bind steer axis:LeftStickX 0 1 Fake Wheel\n\
bind throttle axis:LeftStickY 1 -1 Fake Wheel\n\
bind brake axis:LeftZ -1 1 Fake Wheel\n\
bind clutch axis:RightZ -1 1 Fake Wheel\n\
bind gate_1 button:West 0 1 Fake Wheel\n\
";

    /// A world that reads the wheel as the game does, with the map (closed) and no menu
    /// focus.
    fn wheel_world(config: WheelConfig) -> World {
        let mut world = World::new();
        world.insert_resource(config);
        world.init_resource::<WheelBase>();
        world.init_resource::<Reported>();
        world.init_resource::<WheelInput>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<crate::map::MapView>();
        world
    }

    /// A frame: the wheel read, then the frame's presses over.
    fn read_frame(world: &mut World) {
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(read_wheel).unwrap();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        let mut pads = world.query::<&mut Gamepad>();
        for mut pad in pads.iter_mut(world) {
            pad.digital_mut().clear();
        }
    }

    fn focus(world: &mut World, active: bool) {
        world.insert_resource(crate::menu::nav::MenuFocus {
            active,
            text: false,
        });
    }

    /// An input belongs to one action in each mode: binding it in one takes it from no
    /// action of another, and its label there never says it's shared.
    #[test]
    fn an_input_takes_one_action_per_mode() {
        let button = pad(GamepadInput::Button(GamepadButton::Other(5)), 0.0, 1.0);
        let mut profile = Profile::default();
        assert_eq!(profile.bind(Action::ShiftUp, button.clone()), []);
        assert_eq!(profile.bind(Action::Menu(Nav::Down), button.clone()), []);
        assert_eq!(profile.bind(Action::MapZoomIn, button.clone()), []);
        assert_eq!(profile.bindings.len(), 3);
        // In the same mode it's taken: the horn from the shift, the map's zoom out from its
        // zoom in; the menus keep theirs.
        assert_eq!(
            profile.bind(Action::Horn, button.clone()),
            [Action::ShiftUp]
        );
        assert_eq!(
            profile.bind(Action::MapZoomOut, button.clone()),
            [Action::MapZoomIn]
        );
        assert_eq!(profile.labels(Action::Menu(Nav::Down)), ["button 5"]);
        // The menu button opening the menu is driving's, closing it the menus'.
        assert_eq!(Action::Menu(Nav::Open).mode(), Mode::Driving);
        assert_eq!(Action::Menu(Nav::Close).mode(), Mode::Menus);
        assert_eq!(
            profile.bind(Action::Menu(Nav::Open), button.clone()),
            [Action::Horn]
        );
        assert_eq!(
            profile.bind(Action::Menu(Nav::Close), button),
            [Action::Menu(Nav::Down)]
        );
        // The keyboard's defaults: the arrows both the menus' and the map's, M opens and
        // closes the map, + and - zoom the chase camera and the map.
        let keys = Profile::keyboard();
        let key = |action| keys.labels(action);
        assert_eq!(key(Action::Menu(Nav::Up)), ["Up"]);
        assert_eq!(key(Action::MapUp), ["Up"]);
        assert_eq!(key(Action::Menu(Nav::Back)), ["Escape"]);
        assert_eq!(key(Action::Map), key(Action::MapClose));
        assert_eq!(key(Action::ZoomIn), key(Action::MapZoomIn));
        assert_eq!(key(Action::Menu(Nav::Close)), Vec::<String>::new());
        // Each mode on its own takes an input once.
        for mode in Mode::ALL {
            let mut seen = Vec::new();
            for (action, b) in keys.bindings.iter().filter(|(a, _)| a.mode() == mode) {
                assert!(!seen.contains(&b.input), "{action:?}");
                seen.push(b.input);
            }
        }
        // And they survive the file, Esc too.
        let config = WheelConfig::default();
        assert_eq!(WheelConfig::from_text(&config.to_text()), config);
    }

    /// While the map is open its bindings come first: + zooms the map, not the chase
    /// camera, and M closes it; everything the map hasn't bound still drives (W). Closed, the
    /// plus key is the chase camera's again. M pressed once opens it, and still held once it's
    /// open doesn't close it.
    #[test]
    fn the_map_comes_first_and_the_rest_drives() {
        let mut world = wheel_world(WheelConfig::default());
        let press =
            |world: &mut World, key| world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        let release =
            |world: &mut World, key| world.resource_mut::<ButtonInput<KeyCode>>().release(key);
        let open =
            |world: &mut World, open| world.resource_mut::<crate::map::MapView>().open = open;
        press(&mut world, KeyCode::KeyM);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(wheel.map && !wheel.map_close);
        open(&mut world, true);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(!wheel.map && !wheel.map_close, "M still held");
        release(&mut world, KeyCode::KeyM);
        press(&mut world, KeyCode::BracketRight);
        press(&mut world, KeyCode::KeyW);
        press(&mut world, KeyCode::KeyL);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(wheel.map_zoom_in && !wheel.zoom_in);
        assert_eq!(wheel.throttle, Some(1.0));
        assert!(wheel.log, "a driving key the map hasn't");
        // A map binding that's a key driving has too: the map's alone.
        world
            .resource_mut::<WheelConfig>()
            .bind(Action::MapDown, Binding::key(KeyCode::KeyS));
        press(&mut world, KeyCode::KeyS);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.brake.unwrap_or(0.0), wheel.map_move), (0.0, Vec2::Y));
        press(&mut world, KeyCode::KeyM);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(wheel.map_close && !wheel.map);
        open(&mut world, false);
        release(&mut world, KeyCode::KeyM);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(wheel.zoom_in && !wheel.map_zoom_in);
        assert_eq!((wheel.brake, wheel.map_move), (Some(1.0), Vec2::ZERO));
        // A menu with the focus over the map: neither the map nor the driving.
        open(&mut world, true);
        focus(&mut world, true);
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert!(!wheel.zoom_in && !wheel.map_zoom_in);
        assert_eq!(wheel.throttle, None);
    }

    /// One button for the menu: it opens it while driving and closes it in the menus
    /// (Start, a pad's), and held as the menu takes the focus it doesn't close it again.
    /// A menu button outside a menu works only if driving doesn't use its input.
    #[test]
    fn a_button_does_its_job_in_the_layer_in_use() {
        let mut config = WheelConfig {
            active: 3,
            ..default()
        };
        let start = pad(GamepadInput::Button(GamepadButton::Other(9)), 0.0, 1.0);
        let east = pad(GamepadInput::Button(GamepadButton::Other(1)), 0.0, 1.0);
        config.bind(Action::Menu(Nav::Open), start.clone());
        config.bind(Action::Menu(Nav::Close), start);
        config.bind(Action::Menu(Nav::Back), east.clone());
        config.bind(Action::ShiftDown, east);
        let mut world = wheel_world(config);
        let wheel_pad = world
            .spawn((Name::new("FANATEC CSL DD"), Gamepad::default()))
            .id();
        let pressed = |world: &World| {
            let wheel = world.resource::<WheelInput>();
            (
                wheel.menu,
                wheel.nav_pressed(Nav::Close),
                wheel.nav_pressed(Nav::Back),
                wheel.shift_down,
            )
        };
        set_button(&mut world, wheel_pad, GamepadButton::Other(9), true);
        read_frame(&mut world);
        assert_eq!(pressed(&world), (true, false, false, false));
        focus(&mut world, true);
        read_frame(&mut world);
        assert_eq!(pressed(&world), (false, false, false, false), "still held");
        set_button(&mut world, wheel_pad, GamepadButton::Other(9), false);
        read_frame(&mut world);
        set_button(&mut world, wheel_pad, GamepadButton::Other(9), true);
        read_frame(&mut world);
        assert_eq!(pressed(&world), (false, true, false, false));
        set_button(&mut world, wheel_pad, GamepadButton::Other(9), false);
        // Back in a menu, shift down while driving (never "back" there: driving has it).
        set_button(&mut world, wheel_pad, GamepadButton::Other(1), true);
        read_frame(&mut world);
        assert_eq!(pressed(&world), (false, false, true, false));
        set_button(&mut world, wheel_pad, GamepadButton::Other(1), false);
        read_frame(&mut world);
        focus(&mut world, false);
        set_button(&mut world, wheel_pad, GamepadButton::Other(1), true);
        read_frame(&mut world);
        assert_eq!(pressed(&world), (false, false, false, true));
        // Unbound from driving, it's "back" outside the menus too (which opens the menu).
        set_button(&mut world, wheel_pad, GamepadButton::Other(1), false);
        read_frame(&mut world);
        world
            .resource_mut::<WheelConfig>()
            .unbind(Action::ShiftDown);
        set_button(&mut world, wheel_pad, GamepadButton::Other(1), true);
        read_frame(&mut world);
        assert_eq!(pressed(&world), (false, false, true, false));
    }

    /// Enter goes into a shop or event while driving (the keyboard's default), never in a
    /// menu, and the Enter that chose in a menu, still held as the menu closes, doesn't go
    /// in too.
    #[test]
    fn enter_goes_in_only_outside_the_menus() {
        let mut world = wheel_world(WheelConfig::default());
        let enter = |world: &mut World, down: bool| {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            if down {
                keys.press(KeyCode::Enter);
            } else {
                keys.release(KeyCode::Enter);
            }
        };
        let go_in = |world: &World| world.resource::<WheelInput>().go_in;
        focus(&mut world, false);
        enter(&mut world, true);
        read_frame(&mut world);
        assert!(go_in(&world), "Enter while driving");
        enter(&mut world, false);
        read_frame(&mut world);
        // Chosen in a menu, which closes while Enter is held.
        focus(&mut world, true);
        enter(&mut world, true);
        read_frame(&mut world);
        assert!(!go_in(&world), "Enter in a menu");
        focus(&mut world, false);
        read_frame(&mut world);
        assert!(!go_in(&world), "the menu's Enter, still held");
        enter(&mut world, false);
        read_frame(&mut world);
        enter(&mut world, true);
        read_frame(&mut world);
        assert!(go_in(&world), "pressed again");
    }

    /// The keyboard's menu keys are the menus' own: bound in the Menus mode they press
    /// nothing more (egui and `nav::read` read them), whatever the profile.
    #[test]
    fn the_menu_keys_are_read_as_they_are() {
        let mut world = wheel_world(WheelConfig::default());
        focus(&mut world, true);
        for key in MENU_KEYS {
            world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        }
        read_frame(&mut world);
        let wheel = world.resource::<WheelInput>();
        assert_eq!((wheel.nav_down, wheel.nav_pressed), (0, 0));
        // Another key bound to a menu action presses it.
        for key in MENU_KEYS {
            world.resource_mut::<ButtonInput<KeyCode>>().release(key);
        }
        read_frame(&mut world);
        world
            .resource_mut::<WheelConfig>()
            .bind(Action::Menu(Nav::Confirm), Binding::key(KeyCode::KeyK));
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyK);
        read_frame(&mut world);
        assert!(world.resource::<WheelInput>().nav_pressed(Nav::Confirm));
    }

    /// A file from before the modes: the menu buttons stay the menus' (the menu button
    /// opening it, driving's, and also closing it), the zoom buttons the chase camera's
    /// with copies for the map, the map's button opens and closes it. A file with the
    /// modes isn't changed (a "Close map" cleared stays clear).
    #[test]
    fn settings_from_before_the_modes_are_read_into_them() {
        let config = WheelConfig::from_text(BEFORE_MODES);
        let profile = config.profile();
        let labels = |action| profile.labels(action);
        assert_eq!(labels(Action::ZoomIn), ["BracketRight"]);
        assert_eq!(labels(Action::MapZoomIn), ["BracketRight"]);
        assert_eq!(labels(Action::MapZoomOut), ["Slash"]);
        assert_eq!(labels(Action::MapClose), ["M"]);
        assert_eq!(labels(Action::Map), ["M"]);
        assert!(
            profile
                .bindings_of(Action::Steer)
                .any(|b| b.device == "Fake Wheel")
        );
        let pad = "profile 0 Pad\nbind menu button:Start 0 1 Pad\nbind menu_back button:East 0 1 Pad\nbind handbrake button:South 0 1 Pad\n";
        let config = WheelConfig::from_text(pad);
        let profile = &config.profiles[0];
        assert_eq!(profile.labels(Action::Menu(Nav::Open)), ["Start"]);
        assert_eq!(profile.labels(Action::Menu(Nav::Close)), ["Start"]);
        assert_eq!(profile.labels(Action::Menu(Nav::Back)), ["East"]);
        assert_eq!(profile.labels(Action::Handbrake), ["South"]);
        // Written again it has the modes, and nothing is copied any more.
        let mut config = config;
        config.profiles[0].unbind(Action::Menu(Nav::Close));
        let text = config.to_text();
        assert!(text.contains("\nmodes 1\n"), "{text}");
        assert_eq!(WheelConfig::from_text(&text), config);
        // The repo's fake wheel's, from before, reads as it does now.
        let now = WheelConfig::from_text(include_str!(
            "../../tools/dev/wheel-config/car-sim/wheel.cfg"
        ));
        let before = WheelConfig::from_text(BEFORE_MODES);
        // (The arrows' rows of the menus and the map are new: they always worked. So is
        // going in, which Enter did unbound.)
        let kept = |a: &Action| {
            (a.mode() == Mode::Driving && *a != Action::GoIn)
                || matches!(a, Action::MapZoomIn | Action::MapZoomOut | Action::MapClose)
        };
        for action in Action::ALL.into_iter().filter(kept) {
            assert_eq!(
                before.profile().labels(action),
                now.profile().labels(action),
                "{action:?}"
            );
        }
    }

    /// A device that connects again starts afresh: an axis pedal resting at 1 is unknown (not
    /// half pressed) until it reports, though the entity is the one it had before.
    #[test]
    fn a_reconnected_pedal_rests_until_it_reports() {
        use bevy::input::gamepad::{
            GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
        };
        let mut config = WheelConfig::default();
        let pedal = GamepadAxis::LeftStickY;
        *config.profile_mut() = Profile {
            curves: Curves::linear(),
            ..default()
        };
        config.deadzone = 0.0;
        config.bind(Action::Throttle, pad(GamepadInput::Axis(pedal), 1.0, -1.0));
        let mut world = wheel_world(config);
        world.init_resource::<Messages<RawGamepadEvent>>();
        let device = world.spawn_empty().id();
        // (As bevy_gilrs and bevy_input do it: the messages, then the component.)
        let connect = |world: &mut World, on: bool| {
            let connection = match on {
                true => GamepadConnection::Connected {
                    name: "FANATEC CSL DD".into(),
                    vendor_id: None,
                    product_id: None,
                },
                false => GamepadConnection::Disconnected,
            };
            world.write_message(RawGamepadEvent::from(GamepadConnectionEvent {
                gamepad: device,
                connection,
            }));
            let mut device = world.entity_mut(device);
            match on {
                true => device.insert((Name::new("FANATEC CSL DD"), Gamepad::default())),
                false => device.remove::<Gamepad>(),
            };
        };
        let report = |world: &mut World, value: f32| {
            let event = RawGamepadAxisChangedEvent::new(device, pedal, value);
            world.write_message(RawGamepadEvent::from(event));
            let mut pad = world.get_mut::<Gamepad>(device).unwrap();
            pad.analog_mut().set(pedal, value);
        };
        let frame = |world: &mut World| {
            world.run_system_cached(track_reported).unwrap();
            read_frame(world);
            world.resource::<WheelInput>().throttle
        };
        connect(&mut world, true);
        assert_eq!(frame(&mut world), None);
        report(&mut world, 0.0);
        assert_eq!(frame(&mut world), Some(0.5));
        report(&mut world, 1.0);
        assert_eq!(frame(&mut world), Some(0.0));
        // Unplugged (a last report in the same frame), and in again a while later.
        report(&mut world, 0.9);
        connect(&mut world, false);
        assert_eq!(frame(&mut world), None);
        connect(&mut world, true);
        assert_eq!(frame(&mut world), None);
        report(&mut world, 1.0);
        assert_eq!(frame(&mut world), Some(0.0));
        // Both within one frame, with a report after: that one counts.
        connect(&mut world, false);
        connect(&mut world, true);
        report(&mut world, -1.0);
        assert_eq!(frame(&mut world), Some(1.0));
    }

    /// Settings changed on a screen that touches them every frame are saved while it's open,
    /// but no more than once a second and only when they differ; leaving the game saves what's
    /// left at once.
    #[test]
    fn settings_are_saved_while_a_screen_touches_them() {
        let mut config = WheelConfig::default();
        let mut saving = Saving::default();
        assert!(!saving.due(&config, false, 0.1, false));
        let mut saves = Vec::new();
        for frame in 0..100 {
            if frame < 25 {
                config.deadzone += 0.001;
            }
            if saving.due(&config, true, 0.1, false) {
                saves.push(frame);
            }
        }
        assert!(
            matches!(saves[..], [a, b, c] if a < 12 && b < 24 && c < 36),
            "{saves:?}"
        );
        config.deadzone = 0.2;
        assert!(!saving.due(&config, true, 0.1, false));
        assert!(saving.due(&config, false, 0.1, true));
        assert!(!saving.due(&config, false, 0.1, true));
    }

    /// Off Linux, where every steering axis bound by hand was a wheel's once, an old file's
    /// profile with a clutch pedal or a shifter stays one; a pad's steers as a stick, and what a
    /// new file says stands. On Linux a file is read as it is.
    #[test]
    fn an_old_files_wheel_stays_a_wheel_off_linux() {
        let steer = "bind steer axis:LeftStickX 0 -1 Some Device\n";
        let clutch = "bind clutch axis:RightZ -1 1 Some Pedals\n";
        let gate = "bind gate_1 button:West 0 1 Some Shifter\n";
        let pedals =
            "bind throttle button:RightTrigger2 0 1 Some Device\nbind clutch key:KeyQ 0 1\n";
        let any_pad = "bind steer axis:LeftStickX 0 -1 *\n";
        for (binds, wheel) in [
            ([steer, clutch], true),
            ([steer, gate], true),
            ([steer, pedals], false),
            ([any_pad, clutch], false),
            ([gate, clutch], false),
        ] {
            let text = format!(
                "modes 1\nprofile 0 Mine\nplain_wheel false\n{}",
                binds.concat()
            );
            let read = |text: &str, linux| {
                let config = WheelConfig::from_text_on(text, linux);
                (config.profile().plain_wheel, config)
            };
            assert_eq!(read(&text, false).0, wheel, "{binds:?}");
            let (plain, config) = read(&text, true);
            assert!(!plain, "changed on Linux: {binds:?}");
            assert!(!read(&config.to_text(), false).0, "a new file: {binds:?}");
        }
    }
}
