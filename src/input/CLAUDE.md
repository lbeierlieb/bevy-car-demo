# Notes: Wheel support

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/input/`; keep it up to date.
Reference in `src/input/NOTES-reference.md`: troubleshooting the user's wheel base (driver, permissions), read it when the wheel misbehaves on their machine; measured runs of the force feedback loop and of key and stick steering, read them before tuning `wheel_base.rs` or `filter.rs`.

## Wheel support

Wheel, pedals and pads come through gamepad input (gilrs), bound in a control profile
(`input/mod.rs`) and saved to `wheel.cfg`. `src/wheel_base.rs` sets the base's rotation
range and plays force feedback, both through hid-fanatecff on Linux. What's still to
check on the real wheel is in `docs/backlog.md`.

### Design decisions (user's decisions)

- Target: Linux with hid-fanatecff. Force feedback only there; input works everywhere.
- **Force feedback** is the rack torque (`sim/steering.rs`, `Rack`, averaged over the
  substeps), scaled by the front axle's weight (`full_scale`) so light cars don't feel
  too light. "Road feel" (`ffb_road`) scales what's above a low-pass (`DETAIL`). It's
  rate-limited (`MAX_SLEW`), with no other smoothing, and fades in with speed. The chain
  from rack to level is `wheel_base::Feel`, shared with the tests.
- **The base's damper is how it's meant to be set up** (user's decision). The game adds
  only the power steering's damping, a part of the rack's torque
  (`steering::RACK_DAMPING`, user's decision: with real caster a front-drive car's wheel
  swung on without it); the rest of the damping and the friction come from the base's
  tuning menu, and the menu says so under Force feedback. Hands off on a straight, wheel and car make a loop
  that only the base's damper and the lead from road feel keep from swinging on; any
  delay in the chain makes it worse.
- **Check any change to `wheel_base.rs`'s chain with `wheel_in_the_loop`** (ignored
  test, `sim/wheel_loop.rs`): the real car and `Feel` with a modelled direct-drive rim.
  `steering_feel` (ignored) prints every car's force.
- **Rotation range**: each car's own (`Chassis::wheel_range`, lock to lock; user's
  decision), kept in `WheelBase::wheel` from the driven car; no setting. The game sets
  the base to it and restores it on exit. If it can't, soft lock: the base's range is
  read from sysfs, and only when that fails is it given in the menu
  (`WheelConfig::base_range`); the axis is scaled to the car's range and force feedback
  pushes back past either end.
- Only the force feedback device's axis covers the base's range
  (`WheelBase::axis_range`; off Linux see "Stick steering"). Any other steering axis
  covers the game's, on a curve, and steers as a stick (see "Stick steering"), unless the
  profile says it's a wheel.
- **Curves**: each profile has `input::Curves` for steering, gas and brake
  (`input::Curve`: drawn points joined by a monotone cubic, baked into a table when they
  change; `input::Preset`s; the editor is `menu::curve::editor`). Always applied, with
  no guessing what's a stick: a wheel profile sets them to linear. The steering curve
  never applies to the force feedback wheel's axis.
- Gamepad rumble on crashes (`rumble.rs`, no settings, native only): on the gamepads the
  profile in use binds (by name, or every standard pad for `ANY_PAD` bindings), never
  the force feedback wheel. The crash rule is the crash
  sound's (`effects::CrashGate`), read in `Update` before `effects::cue` clears the
  knocks.

### Control profiles

`input/mod.rs`. Keys are bindings like pad inputs (`Input::Key`, `Input::Pad`).
`WheelConfig` holds `PROFILES` profiles and which is `active`; a fresh one has
`Profile::keyboard()` first (which is the list of default keys), `Profile::xbox()`
second ("Xbox controller", the user's mapping), the others empty. An existing
`wheel.cfg` keeps its profiles; the bindings menu's whole-profile rows fill the profile
being edited with the keyboard's bindings or with the Xbox controller's profile (its
bindings, curves and stick settings; the name stays).

- **Any standard pad** (`input::ANY_PAD`, `*` as a binding's device, written to
  `wheel.cfg` as it is; Claude's choice): the ready-made pad profile can't know the
  pad's name (Xbox pads report several), so its bindings read any gamepad with the
  standard layout (`Binding::reads`). Bindings by name match exactly as ever
  (`Binding::is_on`). `input::StandardPads` keeps out what isn't a pad, found as each
  connects (`wheel_base::standard_pad`, Linux only: a device that can play a constant
  force or has no `BTN_SOUTH` is a wheel base, pedals or a shifter); elsewhere, or a
  device that can't be looked at, every gamepad counts (Claude's choice). Of several
  pads, an any-pad input reads the one farthest from its rest. Steering on any pad is
  always a stick (`WheelBase::axis_range`), never the force feedback device.
  `Profile::uses` (so `drives_with`, the menus' rule for a pad's standard buttons)
  counts an any-pad binding for a pad of any name.
- The Xbox profile is bound as the capture would bind it (see the capture's bullets
  below: whole axes with `full` the way pushed left or up, the triggers `LeftTrigger2`
  and `RightTrigger2` as analogue pedals from 0 to 1) with `Profile::default`'s gamepad
  settings; `the_xbox_profile_is_complete_and_takes_an_input_once_a_mode` holds it to
  the modes' rule.

- **Modes** (user's decision): a profile's actions are in three modes (`input::Mode`,
  `Action::mode`): Driving, Menus and Map. "Open menu" (`Nav::Open`) and "Open map"
  (`Action::Map`) are Driving's; "Close menu" (`Nav::Close`) and the rest of `Nav` the
  menus'; `MapZoomIn`/`MapZoomOut`, the four map moves, `MapDestination` and `MapClose` the
  map's. `MapDestination` ("Set destination": the map's middle, where a cross stands unless the mouse is
  used; G, Select on the Xbox profile) is unbound in a `wheel.cfg` from before it, like `GoIn`.
- **One input per action per mode** (user's decision): binding replaces what the action
  had. An input belongs to one action per mode, except that an axis's two halves can go
  to two pedals (`Binding::other_half`). Binding an input another action of the mode has
  takes it from that one, and the row says so (`input::Taken`, from `Profile::bind`'s
  return); another mode's keep it.
- **Which mode counts** (`read_wheel`'s header; user's decisions): a menu shown,
  whether or not a widget of it has the focus (`MenuFocus::active`: a screen with nothing
  to choose, the weather's, still takes back): Menus (keys and buttons don't drive, axes
  and the gates go on). The map open (no pause):
  its bindings first; an input bound in Map does only that, every other input keeps its
  driving job (falls through). A Menus binding outside a menu works only where its input
  does nothing else (`Profile::drives_with`, also the pads' standard buttons' rule).
  Presses are edges of the inputs as held whatever counts, so a button opening a layer
  (Start: Open menu while driving, Close menu in the menus; M: Open map and Close map)
  doesn't act again in the new layer while still held.
- **Lock-out safety** (user's decision): the keyboard's `MENU_KEYS` (arrows, Enter, Esc)
  always work the menus, and the arrows always move the open map (`map::take_arrows`),
  whatever the bindings; the keyboard profile shows them as its Menus and Map defaults.
  Menus bindings on them are skipped (the menus read them themselves). A pad's D-pad,
  South, East and Start work the menus as ever (see "Navigation" in `src/menu/CLAUDE.md`).
- **Going in** (`Action::GoIn`, Driving's, Enter in the keyboard profile, unbound in
  others; user's wish): into the shop or event whose marker the car is stopped on
  (`shops::DiscChoice::chosen`; the prompt names its input). Enter is also the menus'
  choose, which is safe because a Driving binding never counts while a menu is shown
  and presses are edges: the Enter that chose a row closing a menu doesn't go in too
  (`enter_goes_in_only_outside_the_menus`). The menus' choose still goes in where its
  input does nothing in Driving (a pad's A; the keyboard's Enter in a `wheel.cfg` from
  before the action, where it's unbound).
- Only the profile in use drives: `read_wheel` turns it into `WheelInput`, and `drive`,
  the camera, reset and the map read only that.
- Steering, the looks and pedals bind only on a clear push (`CLEAR_PUSH`, and
  `CLEAR_RATIO` times as far as any other axis of that device). Otherwise a stick's
  drift binds the wrong axis. A whole axis binds only to an axis, never a button.
- An input's rest is its value when the capture began, or, for one that hadn't reported
  yet (a device reports only changes, so an untouched trigger is silent until pressed),
  the first value it ever reported (`Reported`), not where it was by the end of that
  frame: the pedal read full at rest otherwise.
- A pedal binds the most analogue input clearly pushed (`pedal_rank`: an axis, then an
  analogue trigger button, then a button), once that one's let go. Pads in DirectInput
  mode (8BitDo) send a trigger as an axis and as a button that switches on part way.
- Keys and buttons bind when let go, and only one pressed during the binding. Bound on
  the press, it would count at once as what it was bound to.
- The capture reads keys from the window's `KeyboardInput` messages, not
  `ButtonInput<KeyCode>`: the row has egui's focus while binding, so `ui::ShieldPlugin`
  resets the keys every frame and a release is never seen. Headless shots and tests
  press and release in one frame and don't catch this. Esc isn't in `KEYS`: it cancels.
- Steering by keys or buttons is `Action::SteerLeft`/`SteerRight`, by an axis
  `Action::Steer`. Looking around by a stick is `Action::LookSide`/`LookUp`, whole axes
  like steering (`Action::whole_axis`).
- Fixed, never bindable: H, T, 1, 2, F11; Esc can't be bound by pressing it (it cancels
  the binding; the keyboard profile has it as "Back", `parse_input` reads it). The
  keyboard profile drives with no arrows.
- **Zoom** (held; user's decision: separate actions): Driving's `Action::ZoomIn`/`ZoomOut`
  are the chase camera's distance only, the Map mode's `MapZoomIn`/`MapZoomOut` the map's
  only; defaults + and - of a German keyboard (`BracketRight`, `Slash`) for both, so the
  hazards are on # (`Backslash`). The scroll wheel zooms the map while it's open, else
  the chase camera. The editors' map keeps egui's + and - (they have no profile).
- `wheel.cfg` is read by `WheelConfig::from_text`: unknown lines are skipped, a missing
  or broken line means the default. An action without a `bind` line is unbound until
  bound or the keyboard's defaults are restored (new actions in an old file). One older
  format is read: a file without the `modes` line is from before the modes, and each
  profile gets copies where one binding did two things (`Profile::give_modes`: the map's
  zoom from the chase camera's, Close map from Open map, Close menu from Open menu); the
  menu buttons' `bind` lines are the Menus mode's as they are. Written again it has the
  line, and nothing is copied any more.

### Driving controls

How the drivetrain takes these is in "Cars"; here is what the input side must know.

- Starter: the ignition button held runs it (`Drivetrain::starter`); pressed while the
  engine runs it switches it off. Nothing restarts a stalled engine by itself.
  A hard crash switches it off as the button does: still held, it cranks only once let go.
- Without a bound clutch pedal the clutch is automatic; the pedal's curve is
  `drivetrain::ENGAGEMENT`. Paddles shift with the automatic clutch even with a pedal.
- H-shifter: each gate is a button held while the lever is in it; neutral is "no gate
  held". With a pedal bound a gear goes in only with the clutch pressed or the speeds
  within `SYNC_RPM`, else it grinds; out of gear never needs the clutch (`select_gate`
  in `src/physics/drivetrain.rs`).
- **The lever counts as neutral**: put in neutral by the game (`Drivetrain::neutral`: a
  reset, the rescue, a round's start or end, a car built anew), the gate the lever is
  still in counts as neutral until the lever moves (`Drivetrain::parked`, `lever`), or
  the car goes straight back into gear. These are snapshot fields.
- An automatic gearbox: shift up and down move its lever (up: P → R → N → D → S → M,
  user's decision), in M they shift gears (down in first back to S); the gates and the
  clutch pedal do nothing. `Drivetrain::automatic`
  (rpm-based shifting on a manual) is only for the test drivers and the AI.
- Parking brake, no hill hold (`car::parking_brake_rule`): pressed while on, it comes
  off; pressed standing (under `PARKING_SPEED`), it goes on; pressed while driving it
  only brakes while held; **any gas releases it**, whatever the gear or clutch.
- Indicators (`car::Indicators`) are worked in `Car::drive`, so the server's car and the
  prediction agree; a side cancels itself like a stalk (`CANCEL_TURN`, `CANCEL_WHEEL`,
  `CANCEL_MIDDLE`). Presses travel as counters (`car::Counters`, see "Server
  authority"); the horn is held (`Controls::horn`).

### Keys and buttons

Gas, brake and steering on keys or buttons are smoothed by `input::filter` (user's
wishes; the numbers, all named constants there, are to tune by driving; no menu option).

- **The filter is on the input side only** (user's decision: no input filtering in the
  physics). `car::take_input` runs it every fixed step from the predicted car as it is
  then (`DriverInput::take`, `filter::filtered`), and the input sent carries the result;
  the server, the prediction's replays and `Car::drive` only apply it. AI and test
  drivers set `DriverInput` directly. Without a car what's asked for goes through
  unfiltered.
- **Typing holds keys back**: `read_wheel` runs before `ui::ShieldPlugin` clears the
  keys, so it drops every key and button itself while a menu or any text field has the
  focus (`menu::nav::MenuFocus`'s `active` or `text`: the chat's field is in no menu).
- **Which inputs count as keys**: a pedal is "on keys" unless its input is a connected
  analogue one (`Input::is_digital`: a key or a button, but not an axis and not a pad's
  `LeftTrigger2`/`RightTrigger2`, which report as analogue buttons).
  `WheelInput::throttle_keys`/`brake_keys` tell the filter. Steering is on keys whenever
  `WheelInput::steer` is `None`.
- Pedal ramps (`filter::pedal`) start from the predicted car's `Controls`. Since the
  throttle sent is the ramped one, "any gas releases the parking brake" holds while the
  ramp falls too.
- **Throttle on keys by gear** (user's wish): `Profile::throttle_by_gear`
  (`GEAR_LIMITS` gears, the last for any higher; reverse takes first's; defaults
  `DEFAULT_THROTTLE_BY_GEAR`). Only for a throttle on keys, and not while
  `Action::FullThrottle` is held, nor in Safe and Drift, which work the gas: `read_wheel` puts the limits in
  `WheelInput::throttle_limits`, and `car::take_input` applies them
  (`input::throttle_limit`) by the driven car's gear at that step (an automatic's gear,
  not its lever). The input sent carries the limited throttle, so the server trusts it
  and nothing in the protocol knows.
- Steering turns in slower with speed and returns quicker (`KEY_STEER_RATE`,
  `KEY_STEER_RETURN_RATE`).
- **Slip window** (`filter::key_window`, agreed with the user): the front wheels stay
  within a window around the way the front axle goes. Its half-width is the front tires'
  `peak_angle` times `KEY_SLIP` with a key held and `KEY_FREE_SLIP` with none, so let
  go, the wheels countersteer by themselves. It opens under `KEY_WINDOW_SPEED`, so full
  lock works when slow.
- **Driving mode** (`Profile::driving_mode`, a `filter::DrivingMode`; user's decision): Safe
  (the default; its feel is liked and stays) or Drift, for keys and a stick, never a wheel or a
  `plain_wheel` (`WheelInput::wheel_steers`). No mode without help, and no Sport mode for now
  (user's decision). Saved as `driving_mode` in `wheel.cfg`; an older file's `manual`, or its
  `countersteer_help` on or off, reads as Safe (`DrivingMode::from_key`). Chosen on the "Steering
  and pedals" screen.
  - Traction control and ABS (`DriverAids::with`): both on in Safe, in Drift traction control off
    (it stops a drift) and ABS on. The driver's own switches count for a steering wheel only
    (user's decision), and the menu shows them only while one steers.
  - The modes work the inputs alone, on the game's side: nothing in the physics, the server
    or the protocol knows of them.
- **Safe** (`src/input/filter/safe.rs`, its header says how it works; user's decisions):
  steering and gas or brake share the grip the tires have now; it never brakes by itself and
  never lifts to make a bend (too fast, the car runs wide and about keeps its speed); the
  gas is cut for grip only, so little steering at speed cuts none.
  - It goes by the tires' `total_grip`, forces and slip of the last step and turns the engine
    model round for the pedal (`Engine::opening_for`, `drivetrain::pedal_for`): no table a car,
    and no state but `Controls`. Something new that takes torque between the engine and the
    tires belongs in `most_gas`, or Safe's cars turn slow.
  - What the rears hold sideways swings with the car's yaw, and gas following it keeps the
    swing going: `grips` takes it mostly at what the steady turn needs. An automatic's
    kickdown is a pedal threshold the gas would hunt across (`Drivetrain::kickdown`).
  - The help's Stable is under it, for a stick let go too (in a slide its wheels aren't held
    straight, as elsewhere), and the wheels turn quicker while it steadies
    (`STEADY_QUICKER`): let go after a fast lane change on a wet road, cars spun without
    either.
  - The handbrake stands it aside, as the help.
  - Check a change with `safe_runs` (`src/sim/safe.rs`, ignored: `ONLY=…`, `LINES=0`,
    `TRACE=12`) and `safe_on_the_road` (`src/sim/spins.rs`, ignored); what they gave is in
    `NOTES-reference.md`.
- **Drift** (`src/input/filter/drift.rs`, its header says how it works; user's decisions): the
  player says where to go and how deep, the game steers and works the gas to hold the angle.
  - On a stick, its push is where to go (further over, a tighter arc) and the trigger how deep.
    Stick well over and gas starts one, with a flick of the handbrake if the gas alone doesn't
    do it; let go it straightens, pushed across it changes sides. The player's own handbrake
    starts one too. Little or half steering on the gas starts none: one drives normally.
  - On keys, arrow and gas start one; the angle grows while the gas is held and shrinks let go;
    the arrow let go or the other one tapped straightens, the other one held changes sides.
  - Braking straightens and slows. Deep angles shrink with speed.
  - Faster than `STARTS_BELOW` it starts none by itself, the arrow held or the stick fully over
    either: it drives as Safe. Only the player's handbrake, or a tail already past the rears'
    peak while they steer into it on the gas, is taken up, at the shallow angle of that speed. A
    drift begun slower goes on past it.
  - Front-wheel drive and weak cars drift badly on dry roads, and that's fine: front-wheel drive
    never starts one, and a car that doesn't get the tail out is left to Safe until the gas is
    let go or pressed deeper (`GIVES_UP`).
  - Its state, `Drifting`, is in `car::Presses` on the game's side and never sent: replays and
    the server see only the inputs. No table a car.
  - Whatever isn't a drift is Safe's `driven` underneath; as the car slides with none wanted it
    blends into Drift's steering, which brings the tail in, and the gas gives way (`EASES`):
    without traction control a strong car wanders at full gas on a wet straight otherwise.
  - With the handbrake pulled in a drift the clutch is opened, or the locked rears stall the
    engine and nothing holds the drift afterwards.
  - The gas looks ahead by how fast the tail moves (`AHEAD`): on the angle alone it swings about
    near the tires' peak.
  - Check a change with `drift_runs` (`src/sim/drift.rs`, ignored: `ONLY=…`, `TRACE=12`) and
    `drift_on_the_road` (`src/sim/spins.rs`, ignored); what they gave is in
    `NOTES-reference.md`.
- **Countersteer help** (`filter::CountersteerHelp`: Off or Stable, by the mode:
  `DrivingMode::countersteer_help`) only steers: gas, brake and traction control are the
  driver's. **Stable**: while
  the rear axle slides past its grip (`filter::HELP_SLIP`, shares of the rear tires'
  `peak_angle`) or the car turns the way steered faster than its path does
  (`HELP_SWING`), the target blends from the window's edge to where the wheels steady
  the car: where the front axle goes, less `HELP_YAW` times the yaw rate beyond the
  path's (the velocity's turning from the last step's tire forces and gravity). A
  countersteer at the edge asks the front's peak force out of the slide and throws the
  car the other way; helped, the slide ends without a snap, and held on, the key turns
  the car normally once steady. Normal cornering (the rear under its peak) is
  untouched. Not while the handbrake is on (the car's `Controls::handbrake` of the last
  step; user's wish: handbrake turns), so it catches the car once it's let off. No
  state; the rate limits still apply, so the change from the help's angle to the
  window's edge is smooth. `Asked::countersteer_help` defaults to off:
  `car::take_input` sets it from the mode; tests that measure without it say so.
- Off and Stable steer exactly as the switch did, off and on: `steered_by_the_switch`
  (`src/sim/countersteer.rs`) is their rule written out apart, and every step of those
  scenes is held to it. Changing Stable on purpose changes both.
- Tests and the printer `key_runs` (ignored) are in `src/sim/keys.rs`; the countersteer
  help's in `src/sim/countersteer.rs` (the printer `countersteer_runs`, ignored), Safe's in
  `src/sim/safe.rs`, Drift's in `src/sim/drift.rs`; `src/sim/tail_out.rs` (the printer
  `tail_runs`, ignored) lays the help and Drift side by side on the gas.

### Stick steering

A steering axis that isn't the force feedback wheel's (`WheelInput::stick`) goes through
the filter by the profile's `filter::StickSteering` (`Profile::stick`).

- **One way a stick steers** (user's decision; `filter::stick_target`; in Safe full push is less, see "Keys and buttons"): no push, the
  front wheels straight ahead (not where the front axle goes: let go in a slide, they
  don't countersteer); full push, where the front tires sit at their peak slip angle
  right now, from the predicted car (the slip window's edge that way, `key_window`'s
  with its half-width `StickSteering::reach` times `peak_angle`, opening up when slow
  as the keys'), so in a slide full push either way is measured from where the axle
  goes; linear in the push between; never past full lock.
- With the countersteer help (see "Keys and buttons"), a push in a slide is blended
  towards that share of the steadying angle instead.
- `reach` (the menu's "Full push turns to", `STICK_REACHES`, default 1) is the only
  setting of the mode besides the rate and the dead zones (user's decision).
- Rate-limited the keys' way, scaled by the profile's `rate` (the menu's turning
  speed), quicker back towards the middle or where the front axle goes.
- The stick's dead zones (`filter::stick_push`, in `read_wheel`) come before its curve.
  The pedal dead zone (`WheelConfig::deadzone`) never applies to steering, and Bevy's is
  off (`unfilter_gamepads`).
- **A wheel without force feedback** isn't a stick when its profile says so
  (`Profile::plain_wheel`, a switch on the stick screen): its axis then steers directly
  as the force feedback wheel's does, with no dead zones, on its curve (linear for a
  wheel), over the game's range. Otherwise it would steer as a stick.
- **Off Linux** (Windows, the web) the game can't ask a device whether it's a wheel, so a
  steering axis bound by hand is a stick unless the device's name says it's a wheel
  (`wheel_base::named_a_wheel`) or the profile does (`Profile::plain_wheel`, the same switch:
  the wheel then covers its base's range, no curve). An older file's profile with a shifter
  or a clutch pedal's axis bound is taken for a wheel's (`Profile::find_wheel`; the `sticks`
  line says a file is newer).
- `wheel.cfg`'s `stick` line holds `rate reach deadzone outer`; a line of another shape
  (an older file's, which had a mode word first) leaves the defaults.
- The defaults are from the tests (`stick_runs`, ignored), not picked by driving.
