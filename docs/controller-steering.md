# Plan: steering on a controller

Pad players struggle at speed: a stick goes straight to the front wheels (only its curve
in between, no dead zone), while keys get a speed-dependent rate and the slip window.
What other games do: BeamNG's gamepad filter (rate limit by speed, a steering limit from
the car's physics, understeer and oversteer reduction), Forza/GT's "normal" steering
(the stick asks for grip, hidden countersteer), AC/ACC/rFactor's knobs (speed
sensitivity, gamma, filter).

All filtering is on the input side (user's decision): the game works out the step's
steering and pedals from its predicted car (`car::take_input`, as the throttle by gear
already does) and sends the result; the server, prediction and replays only apply it.

## Steps (a commit each)

1. Keys to the input side, behaving the same: `input::filter` takes over the key
   steering's rate and slip window and the pedal ramps from `Car::drive`;
   `DriverInput` carries only the final steer, throttle and brake (`PROTOCOL` bump).
   `sim/keys.rs`'s tests go through the filter and pass unchanged.
2. Stick steering modes, per profile (`wheel.cfg`, Controls): Direct (as now),
   Speed-scaled (less lock with speed, rate-limited), Grip-limited (direct, capped at
   the slip window's edge), Slip-window (the stick moves the wheels across the window:
   centre where the axle goes, full at the peak slip). Settings: the turning rate, the
   countersteer at the centre. The force feedback wheel's axis stays direct.
3. A radial and an outer dead zone for pad sticks (none now on steering).

Then: notes ("Keys and buttons" and the new section), backlog items for tuning by
driving, delete this plan.
