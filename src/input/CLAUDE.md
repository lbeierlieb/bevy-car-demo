# Notes: Wheel support

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/input/`; keep it up to date.
Reference in `src/input/NOTES-reference.md`: troubleshooting the user's wheel base (driver, permissions), read it when the wheel misbehaves on their machine; the force feedback loop's measured numbers, read them before tuning `wheel_base.rs`.

## Wheel support

Wheel and pedals come through gamepad input (gilrs), bound in a control profile in the
central menu (Esc, Settings, Controls) and saved to a config file. `src/wheel_base.rs`
sets the base's rotation range and plays force feedback, both through hid-fanatecff on
Linux.

### Design decisions (user's decisions)

- Target: Linux with hid-fanatecff. Force feedback only there; input works everywhere.
- Force feedback: the rack torque (`sim/steering.rs`, `Rack`, averaged over the
  substeps): every front tire force's moment about its steering axis from the linkage
  (the axis tilted back for 30 mm of caster trail, which the linkage lacks), pneumatic
  trail (falls with slip angle and slip ratio), Fx at the carcass' sideways deflection,
  and the driveshaft torque along the shaft (inner joints by the differential, 0.12 m
  left of the middle with a transverse gearbox: torque steer). Full scale is 0.055 m ×
  the front axle's weight (`full_scale`, every car ~0.6 at 0.7 g), so light cars don't
  feel too light; "Road feel" (`ffb_road`, default 1.5) scales what's off a 0.08 s
  low-pass (`DETAIL`). `steering_feel` (ignored test) prints every car. Rate-limited
  (`MAX_SLEW`), no other smoothing, fades in with speed. The chain from rack to level is
  `wheel_base::Feel`, shared with the tests.
- **The base's damper is how it's meant to be set up** (user's decision: the game adds
  no damping of its own): damping/friction come from the base's tuning menu (NDP on a
  Fanatec; evdev 0.13 can't send damper parameters anyway), and the menu says so under
  Force feedback. Hands off on a straight, wheel and car make a loop (~1.5 Hz at
  100 km/h at strength 0.5) that only the base's damper and the lead from road feel
  above 1 keep from swinging on; any delay in the chain makes it worse.
- **Virtual wheel in the loop** (`sim/wheel_loop.rs`): the real car and `Feel` with a
  modelled direct-drive rim (0.05 kg·m², 8 N·m, 540°, damper off 0 / middle 0.07 / max
  0.15 N·m·s/rad, a compliant hand); `wheel_in_the_loop` (ignored) prints hands-off
  swings, drift knocks and bumps (`ROAD=…`, `FRAMES=60`). Check any change to
  `wheel_base.rs`'s chain with it. What it showed (moving the split up, a lower
  `MAX_SLEW`, the last substep's rack) is in `src/input/NOTES-reference.md`.
- Rotation range: each car's own (`Chassis::wheel_range`, lock to lock: the road cars
  540°, the Skerry 240°; user's decision), kept in `WheelBase::wheel` from the driven car
  (540° until there's one); no setting. Either end is full lock; the cockpit's wheel
  turns as far. The game sets the base to it and restores it on exit. If it can't, soft
  lock like BeamNG: the base's range is read from sysfs (readable even when not
  writable); only when that fails is it given in the menu (`WheelConfig::base_range`,
  shown only then); the axis is scaled to the car's range, and force feedback pushes
  back past either end (full force 10° past; stays on with the tire forces switched
  off). Only the force feedback device's
  axis covers the base's range (`WheelBase::axis_range`; on Linux the device taking a
  constant force); any other steering axis (a pad's stick) covers the game's, on a curve,
  and steers by the profile's stick mode (see "Stick steering").
- **Curves**: each control profile has `input::Curves` for steering, gas and brake.
  `input::Curve` is 2–9 drawn points (ends at push 0 and 1, any height), joined by a
  monotone cubic (Fritsch–Carlson, no overshoot), baked into a 257-entry table whenever
  the points change (`Curve::at` is a lookup and lerp). `input::Preset`s: Linear, Gentle
  (^1.25, gas default), Progressive (^1.5, brake default), Stick (^1.8, steering
  default), Precise (^2.6), Smooth (S), Quick.
  - `wheel.cfg`: `curve steer|throttle|brake x,y x,y …` after the `profile` line
    (`WheelConfig::from_text`; unknown lines are skipped, no older formats are read).
  - Menu: Controls, Bindings, Curves, a screen per curve (`menu::curve::editor`): the
    graph with the control's push now (`input::push_value`); left/right pick a point,
    choose grabs, arrows move, choose keeps, back restores
    (`CentralMenu::grabbed`/`cancel_grab`); mouse drags, double-click adds, right-click
    removes.
  - Always applied, no guessing what's a stick (triggers report as buttons 0..1 or axes
    -1..1, some pedals share one axis): a wheel profile sets them to linear; the
    steering curve never applies to the force feedback wheel's axis.
- Starter: the ignition button (I or bound) held runs the starter
  (`Drivetrain::starter`: `STARTER_TORQUE` falling to nothing at `STARTER_SPEED`,
  ignition on); the ECU fires after `SYNC_TURNS` revolutions and the engine has caught
  past `CATCH_RPM` (0.5 s for small engines to 1.25 s for the V12); pressed while
  running it switches the engine off (`switch_off`), which stays off. Nothing restarts
  a stalled engine by itself. Cranking is heard as the engine at the starter's speed
  plus the starter's whine (`audio/effects.rs`).
- Clutch pedal: the engine can stall, the starter restarts it. Without a bound pedal the
  clutch is automatic, and stalls pulling away in too high a gear (see "Cars", the
  automatic clutch). The pedal works like a real one (`drivetrain::ENGAGEMENT`): fully
  engaged over the top 12 %, apart over the bottom 28 % (gears go in from there), biting
  at 55 % with 3 % of the capacity (creeps at idle), rising steeply to the top. On idle
  alone it pulls away held around 45–50 % until rolling; with 10 % throttle even a
  half-second release works (stock coupé, 350 N·m).
- An automatic gearbox (see "Cars"): shift up and down (keys, the shifter's sequential
  buttons, the paddles) move its lever (up: P → R → N → D → S, user's decision); the H-shifter's gates
  and the clutch pedal do nothing. Keyboard drivers want D (only 0 or 100 % pedal: S
  just runs every gear to the redline). `Drivetrain::automatic` (the robot clutch's
  rpm-based shifting on a manual) is only for the test drivers and the AI.
- H-shifter: with a clutch pedal bound, a gear only goes in with the clutch pressed
  (otherwise neutral, grinding), or when the engine already turns within `SYNC_RPM`
  (150) of the gear's speed (engine off and standing, or rev-matched). Without a pedal,
  the automatic clutch shifts, blipping up to the lower gear's speed on a downshift
  (`BLIP_RPM`). Paddles shift with the automatic clutch even when a pedal is bound.
  Out of gear never needs the clutch: with a pedal bound the gear is out in the step the
  lever leaves its gate (`select_gate`: no shift, so the throttle stays the driver's for
  a blip before the next gear), and the engine runs on from wherever the wheels had
  dragged it above the stall speed (`sim/shifting.rs`). No shift cuts the firing hard:
  the throttle is shut and the ECU's overrun cut does it, so near idle it idles on.
- Each H gate is a button held while the lever is in it; neutral is "no gate held".
  Put in neutral by the game (`Drivetrain::neutral`: a reset, the rescue, a round's
  start or end, a car built anew), the gate the lever is still in counts as neutral
  until the lever moves (`Drivetrain::parked`, `lever`; otherwise it goes straight back
  into gear). A car put down afresh doesn't know the lever, so the first gate it sees
  waits too. These are snapshot fields.
- No hill hold. The handbrake is a parking brake worked by Space or a handbrake button
  (`Car::parking_brake`, on when a car spawns or resets, a red (P) under the gear); a
  handbrake lever (an axis) works directly on top of it. `car::parking_brake_rule`
  ("keep it simple"): pressed while on, it comes off; pressed standing (under
  `PARKING_SPEED`, 0.5 m/s), it goes on; pressed while driving, no toggle, it only
  brakes while held; **any gas releases it**, whatever the gear or clutch. Holding it
  until the car stops doesn't park it.
- Indicators: three bindable actions, `IndicateLeft`, `IndicateRight`, `Hazards`
  (keyboard `,` `.` `-` on a German layout: `KeyCode::Comma`, `Period`, `Slash`, side
  by side right of M); in the Bindings list under "Other", not in the quick start. A
  side's press switches it on (the other side off), again off; the hazards flash both
  over the sides (`car::Indicators`, worked in `Car::drive`, so the server's car and the
  prediction agree). A side cancels itself like a stalk: once the car has turned its way
  by `CANCEL_TURN` (30°) since it went on, or the steering wheel by `CANCEL_WHEEL` (90°,
  degrees at the wheel: `Controls::steer` × half `wheel_range`), and the wheel is back
  within `CANCEL_MIDDLE` (20°) of the middle or past it. Not tuned by driving yet. A lane
  change (small turns both ways) and waiting with the wheel straight keep it on. The
  presses travel as counters, like every press (`car::Counters`, see "Server authority"). A
  `wheel.cfg` saved before the actions came has them unbound (no migration): bind them,
  or restore the keyboard's defaults in Controls.
- Horn: a bindable action `Horn` (keyboard `N`), held: `WheelInput::horn`, a bit of
  `DriverInput`'s flags, `Controls::horn` (see "Server authority"); in the Bindings
  list under "Other", not in the quick start. Saved `wheel.cfg`s have it unbound until
  bound or the defaults restored.
- Gamepad rumble on crashes (no settings): `rumble.rs`, bevy's `GamepadRumbleRequest`
  (bevy_gilrs plays it), on the gamepads the profile in use binds, never the force
  feedback wheel; the crash rule is the crash sound's (`effects::CrashGate`; read in
  `Update`, before `effects::cue` clears the knocks); not while away, held or while the
  server has the car; native only. Strengths (`WEAK`, `LENGTH`) are a first guess.

### Keys and buttons

Gas, brake and steering on keys or buttons are smoothed by the controls' filter,
`input::filter` (user's wishes, numbers picked by Claude, to tune by driving; no menu
option). **The filter is on the input side only** (user's decision: no input filtering
in the physics): `car::take_input` runs it every fixed step from the predicted car as it
is then (`DriverInput::take`, `filter::filtered`: what's asked for, `filter::Asked`, to
the step's steer, throttle and brake), and the input sent carries the result; the
server, the prediction's replays and `Car::drive` only apply it. Without a car (the
server has ours) what's asked for goes through unfiltered. AI and test drivers set
`DriverInput` directly and aren't affected. Tests and the printer `key_runs` (ignored,
`TRACE=…`) in `src/sim/keys.rs`, through the filter.

- Since the throttle sent is the ramped one, "any gas releases the parking brake" holds
  for the ramp's fall too (0.12 s after letting go a press doesn't park).
- **Which inputs**: a pedal is "on keys" unless its input is a connected analogue one
  (`Input::is_digital`: a key or a button, not an axis and not a pad's
  `LeftTrigger2`/`RightTrigger2`, which report as analogue buttons). `WheelInput::throttle_keys`/`brake_keys` say so to
  the filter. Steering is on keys whenever `WheelInput::steer` is `None`.
- **Pedal ramps** (`filter::ramp`): gas rises at `KEY_GAS_RISE` 2.5/s (full in 0.4 s, the
  gear's limit sooner, see "Throttle on keys by gear"; the full power button lifts the
  limit and it rises on) and falls at `KEY_GAS_FALL` 8/s; the brake rises at `KEY_BRAKE_RISE` 4/s, falls at
  `KEY_BRAKE_FALL` 10/s. The ramp starts from the predicted car's
  `Controls::throttle`/`brake` (the last step's). Launching the Harlow 5.0 with traction control on spins the wheels
  1.3 m instead of 3.2 m in 1.5 s; off, 17.7 m instead of 22.3 m (a 0.4 s ramp doesn't
  stop a burnout).
- **Throttle on keys by gear** (user's wish): `Profile::throttle_by_gear` (per control
  profile, `GEAR_LIMITS` 6: 1st to 6th, the 6th's for any higher gear (the 10-speed
  automatic's 7th–10th); reverse takes 1st's, neutral none; 30–100 %, defaults
  `DEFAULT_THROTTLE_BY_GEAR` 60/80/100/100/100/100 in every profile). `wheel.cfg`:
  `throttle_by_gear 0.6 0.8 1 1 1 1` after the profile's curves (an old `max_throttle`
  line is skipped: defaults; a line without six numbers too). Only for a throttle on
  keys: `read_wheel` puts the profile's limits in `WheelInput::throttle_limits`, `None`
  for an analogue throttle or while `Action::FullThrottle` ("Full power", left Shift) is
  held; `car::take_input` applies them (`input::throttle_limit`) with the driven car's
  `drivetrain.gear` at that step (an automatic's gear, not its lever), inside
  `DriverInput::take`, so the input sent already carries the limited throttle: the
  server, the prediction and replays see the same (no protocol change; the server
  trusts it). The ramp rises towards the gear's limit; after a shift the next step has
  the new gear's. The limit scales the throttle after the curve, before the linkage, so
  it isn't exactly the torque share. Menu: Controls, Bindings, a row under Full power
  (`Screen::ThrottleByGear`, showing "60 / 80 / 100 %": all six when 3rd–6th differ).
- **Steering rate by speed**: turning in at `KEY_STEER_RATE` (1 lock/s standing) /
  (1 + v/`KEY_STEER_HALF` 15 m/s); back towards the middle (or the window's middle) at
  `KEY_STEER_RETURN_RATE` (2.5) / (1 + v/`KEY_RETURN_HALF` 30). A 0.1 s tap at 30 m/s
  turns the wheels 0.36 as far as at walking pace.
- **Slip window** (`filter::key_window`, agreed with the user; replaced an angle cap that
  fell with speed): the front wheels stay within a window around the way the front axle
  goes (its velocity, yaw rate included; reversing, the line it moves along). Half-width
  with a key held: `KEY_SLIP` (1.0) × the front tires' `peak_angle` (10–11° on street
  tires, so the plan's 7° became the tire's own peak); with no key held `KEY_FREE_SLIP`
  (0.25 of that). Under `KEY_WINDOW_SPEED` (3 m/s) the window opens by a radian per m/s,
  so full lock works when slow.
  - Held key at 100 km/h: the wheels settle at the peak slip (Vireo 0.30 of the lock,
    where the old cap gave 0.47), 0.9 g, 2.7° body slip, no spin.
  - Let go, the wheels follow where the axle goes, so they countersteer by themselves.
    With the window's full width when let go (the plan's first idea), they stayed at the
    peak slip *into* the slide: the Harlow and the Merrow spun after a 0.2 s handbrake
    and the Harlow on a key lane change at 130 km/h. At 0.25: a 0.3 s handbrake in a
    0.65–0.7 g bend at 80 km/h is caught alone (Harlow 16°, Merrow 27° deepest, one swing
    back of 0.3–1.2°); a yaw kick at 130 km/h hands off dies out without a swing. At 0
    (wheels exactly where the axle goes, a caster's zero slip) it catches even more
    (7–8°) but swings twice and takes over the keys' catching altogether. No extra
    damping was needed; a faster catch-up rate than the return rate made no difference.
- Drifting on keys isn't a goal (drifting is for wheels, see "Handling").

### Stick steering

A steering axis that isn't the force feedback wheel's (`WheelInput::stick`, from
`read_wheel`: `WheelBase::axis_range` says none) goes through the filter by the profile's
`filter::StickSteering` (`Profile::stick`): a mode, to try them out side by side (user's
decision), and its settings. `wheel.cfg`: `stick <mode> <rate> <centre> <deadzone>
<outer>` after the profile's curves (`direct`, `speed`, `grip`, `window`); none or a
broken line: the defaults. Menu: Controls, "Stick steering" under the curves
(`stick_steering` in `menu/central.rs`).

- In `read_wheel`, first the stick's dead zones (`filter::stick_push`, every mode;
  defaults 8 % and 5 %): radial around the middle (with the stick's Y, `other_axis`: a
  pad's left or right stick; any other axis alone), and at the rim; then its curve. The
  pedal dead zone (`WheelConfig::deadzone`) never applied to steering, and Bevy's is off
  (`unfilter_gamepads`): before these, a stick had none.

- Modes (`filter::StickMode`): Direct (as a wheel); Less with speed (full push gives
  1/(1 + v/`STICK_SPEED_HALF` 12 m/s) of the lock, 0.3 at 100 km/h); Limited to grip
  (direct, clamped to the held keys' slip window); Across the grip (default: the stick
  moves the wheels across the window, full push at the peak slip either side,
  the middle at `centre` × the way the front axle goes; under `STICK_FADE_SPEED` 10 m/s
  the reach widens to full lock and the middle comes to straight).
- Every mode but Direct is rate-limited the keys' way, scaled by `rate` (locks/s
  standing; 1 is the keys' own rates, the default): turning in slower with speed, back
  towards the middle quicker.
- What `stick_runs` (ignored, `STICK_RATE=…`, `STICK_CENTRE=…`) showed: at twice the
  keys' rate a full-stick lane change at 130 km/h spins the Harlow and the Merrow in
  every mode but Less with speed; at the keys' rate, Across the grip at centre 0.75 is the
  only mode that doesn't spin anywhere (full-stick lane change 7–9° body slip, a 0.3 s
  handbrake slide at 80 km/h caught hands-off at 9–13°; centre 0.5 spun the Merrow in it,
  1.0 spun it on the lane change). Direct spins half-stick lane changes; Less with speed
  and Limited to grip don't catch the handbrake slide in the Harlow or the Merrow.
- A wheel without force feedback (no hid-fanatecff, other systems) counts as a stick: its
  profile wants Direct and no dead zones (the menu says so). Not picked by driving yet: the defaults are
  from the tests.

What's still to check on the real wheel (force direction, default strengths, setting
the rotation range) is in `docs/backlog.md`.

### Troubleshooting on the user's machine

The base is a CSL DD on hid-fanatecff; when force feedback or the rotation range fails
there, read `src/input/NOTES-reference.md` (checks and fixes).
