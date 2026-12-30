# Reference: wheel support

Reference for the notes in `src/input/CLAUDE.md`, read when the user reports a problem
with the wheel on their machine (no force feedback, the range not set), or before tuning
the force feedback chain (`wheel_base.rs`) or key and stick steering (`filter.rs`).

## Troubleshooting on the user's machine

The base is a CSL DD in PC mode (USB `0eb7:0020`); it shows up as two input devices,
both named "Fanatec FANATEC Wheel" (padded with spaces). NixOS config uses
`hardware.hid-fanatecff.enable = true`, which adds the kernel module and its udev rules.

- **"No constant-force support" on every device:** the base is bound to `hid-generic`
  (input works, no force feedback) instead of the `fanatec` driver. Check
  `basename "$(readlink -f /sys/class/input/eventN/device/device/driver)"`,
  `lsmod | grep hid_fanatec`, `sudo evtest /dev/input/eventN` (EV_FF with FF_CONSTANT).
  A reboot into a kernel with the module fixed it; replugging the base can also help.
- **"Couldn't set the wheel range in …/range: Permission denied":** the game falls back
  to the soft lock (the menu says "Wheel base is at …°"). The `range` sysfs file is
  root's; the udev rule only does `chown -f :games` on it when the device is added. Needs
  a `games` group (NixOS doesn't create one; `users.groups.games = { };`), the user in it
  (log in again), and the rule to have run after that (replug, or
  `sudo udevadm trigger --action=change --subsystem-match=hid`). Check with
  `ls -l /sys/module/hid_fanatec/drivers/hid:fanatec/*/range`, `getent group games` and
  `id`. If the group owns it but can't write, the mode needs `g+w` too.
- The menu (Controls, "Wheel, pedals and gamepad") shows "Wheel base set to 540°" once
  the range was written, and names the force feedback device or what's wrong with each
  candidate.

## Force feedback in the loop: measured

From `wheel_in_the_loop` (`sim/wheel_loop.rs`; `ROAD=…`, `FRAMES=60`; 120 frames a
second unless said). Hands off: the wheel nudged 5° and let go at 100 km/h, decay =
what's left of the swing after a cycle (above 1 it grows, to the soft lock). Drift: the
Harlow 5.0 holding 30° on a 15 m circle, the hand correcting ±22° once a second; knock =
fastest change of the force (full scale per second, capped by `MAX_SLEW`).

Rig: rim and rotor 0.05 kg·m², 8 N·m (CSL DD with the 8 N·m kit), base damper 0 / 0.07
/ 0.15 N·m·s/rad (a guess at NDP's range), a compliant hand; the rim integrated 10× per
chassis step.

Vireo 1.6 hands off, strength 0.5, damper off / middle / max (decay per cycle; ~1.5 Hz):

- the defaults (road feel 1.5, the split at `DETAIL` 0.08 s, no smoothing; real caster
  and the rack's damping `RACK_DAMPING`): 1.25 / 0.96 / 0.83. Without the rack's
  damping: 1.84 / 1.27 / 0.96; it at 0.3: 0.96 / 0.85 / 0.71.
- The Harlow 5.0 settles better (0.44 / 0.45 / 0.36); at strength 1.0 both settle in
  under 1 s with any damper (the Vireo 0.60 / 0.57 / 0.64).
- Measured before the caster was real and the rack had its damping (the defaults then
  1.69 / 1.21 / 0.87): road feel 2.5, the split at 0.03 s, the force smoothed by 0.5,
  and road feel 1 all settled worse than the defaults; at 60 frames a second (two steps
  a frame) the swing grew more.

Harlow drift knocks, damper off / middle / max (standard; modified knuckles):

- strength 0.5: 12.2 / 1.8 / 3.0; 3.6 / 2.5 / 2.3. Strength 1: 3.3 / 2.3 / 2.1;
  12.1 / 10.4 / 9.8 (a ~6 Hz wobble of the stiff loop: modified knuckles turn the front
  wheels 1.5× as far per degree of rim). None spins (before the rack's damping, the
  standard knuckles' drift spun at strength 0.5).
- Road feel 2.5 with the 0.08 s split: hands off settles in under 1 s even without a
  damper, but at strength 1 the modified knuckles' drift knocks at the cap and can spin.
- A lower `MAX_SLEW` (8) caps the knock, but at strength 1 the rate limit makes the
  drift loop wobble harder. The last substep's rack instead of the step's average gains
  little (decay 1.30 → 1.19) and needs a new physics field.

## Keys and sticks: measured

From `key_runs` (`src/sim/keys.rs`, `TRACE=…`) and `stick_runs` (`STICK_RATE=…`,
`STICK_REACH=…`), both ignored tests, with the defaults in `filter.rs`.

- Gas ramp: launching the Harlow 5.0 with traction control on spins the wheels 1.3 m
  instead of 3.2 m in 1.5 s; off, 17.7 m instead of 22.3 m (the ramp doesn't stop a
  burnout).
- A 0.1 s steering tap at 30 m/s turns the wheels 0.36 as far as at walking pace.
- Held key at 100 km/h: the Vireo's wheels settle at the peak slip (0.30 of the lock),
  0.9 g, 2.7° body slip, no spin.
- `KEY_FREE_SLIP` at 0.25: a 0.3 s handbrake in a 0.65–0.7 g bend at 80 km/h is caught
  hands off (Harlow 16°, Merrow 27° deepest, one swing back); a yaw kick at 130 km/h
  dies out without a swing. At 1 the wheels stay at the peak slip into the slide and the
  Harlow and the Merrow spin; at 0 it catches more (7–8°) but swings twice.
- Sticks at the keys' rate: full stick at 100 km/h settles at the peak slip (0.28–0.30
  of the lock, 0.9–1.05 g); full-stick lane changes at 130 km/h 8–11° body slip, no
  spin. Let go in the 0.3 s handbrake slide the wheels stay straight and the Harlow and
  the Merrow spin (nothing catches it hands off).
- At twice the rate, a full-stick lane change spins the Harlow and the Merrow.

## Countersteer help: measured

From `countersteer_runs` (`src/sim/countersteer.rs`, ignored; `TRIMS=…`, `SCENES=…`,
`TRACE=…`), warm tires, the driver reacting 0.3 s after the tail is 5° out. "Catch" is
the help on only from the countersteer, "on" all along (as the game has it).

- Off the edge at 80 km/h (right-hand wheels on grass, steering back onto the road off
  the gas), keys, let go once straight: without the help the Shrike 4.0 R snaps back
  10.4°, the Harlow 5.0 29°, the Merrow and the Vireo spin; with it from the catch every
  car snaps back 0.8–2.1° and settles in 1.9–2.1 s (on all along, the slide is 5–10°
  instead of 7–20° and settles in 1.4–1.7 s). The stick fully over: the same figures
  with the help; without, the Shrike, Harlow and Vireo spin.
- Held on after the catch: without the help every car spins the other way; with it it
  slips back 4–6° and turns that way steadily at 17–43°/s with 0–3° of slip.
- Lifting off in a bend at 130 km/h: only the Harlow 5.0 slides (8°) and spins without
  the help; caught it snaps back 3.4° and settles in 1.9 s. The Shrikes, the Merrow and
  the Vireo don't slide past 4°.
- On grass at 40 km/h the Merrow spins before the driver reacts; with the help all
  along the held key into the bend keeps the tail in (2°).

## Safe: measured

`safe_runs` (`src/sim/safe.rs`, ignored): the Harlow 5.0 and 2.3T automatic, Vireo 2.0, Bothy
2.4, Shrike 4.0 R and Merrow R80 on flat ground at 30, 60, 100, 130, 180 and 250 km/h (as far
as each goes), dry and wet, on keys and a stick: 132 runs a scene, warm tires. "Aids" is the
help's Stable with traction control, ABS and (keys) the gas by the gear. Turn: how much of
all four tires' grip goes sideways; kept: the speed against the start's 2.5 s and 6.5 s in,
the driver lifting, braking or not at 2.5 s; both means of the runs that didn't spin.

| | spun, aids / Safe | deepest slip | turn | kept, aids | kept, Safe |
|---|---|---|---|---|---|
| a fifth of the grip, full gas | 3 / 0 | 56 / 3° | .22 / .20 | 1.33, 1.83 | 1.32, 1.84 |
| two thirds of it, full gas | 11 / 0 | 55 / 6° | .64 / .63 | 1.27, 1.70 | 1.25, 1.69 |
| full over, full gas | 2 / 0 | 43 / 7° | .86 / .87 | 1.18, 1.49 | 1.13, 1.38 |
| that, then lifting over 1 s | 2 / 0 | 18 / 7° | .91 / .95 | 1.18, 0.92 | 1.13, 0.95 |
| lifting at once | 2 / 0 | 17 / 8° | .95 / .98 | 1.18, 0.83 | 1.13, 0.90 |
| full brake | 2 / 0 | 17 / 12° | .62 / .58 | 1.18, 0.17 | 1.13, 0.22 |
| lane change at full gas | 17 / 0 | 36 / 6° | | 1.33, 1.89 | 1.29, 1.82 |
| two thirds, over grass | 12 / 0 | 59 / 6° | .66 / .64 | 1.24, 1.65 | 1.21, 1.66 |
| two thirds, over a wet patch | 9 / 0 | 56 / 6° | .65 / .63 | 1.26, 1.67 | 1.25, 1.69 |

- Traction control holds something back 10–35 % of the time with the aids, 0–2 % in Safe;
  ABS while braking in half the run's time and 2 %.
- Three bends of 40, 60 or 100 m on keys, flat out from the turn-in (`safe_on_the_road`): the
  Harlow 5.0 and the Merrow spin in every run with the aids, never in Safe; the Vireo, the
  Bothy and the Shrike take the same time within 1 % or up to 9 % less in Safe.
- 0–100 km/h (`a_launch_in_safe_is_as_quick_as_with_traction_control`): Safe takes 0–7 %
  longer than traction control on a dry road, 3–13 % on a wet one.
- The gas still swings slowly (over 2 s, a third of the pedal and more) at full steering in
  the 2.3T at 180 km/h in the wet, and with that automatic's shifts in slow bends.

## Drift: measured

`drift_runs` (`src/sim/drift.rs`, ignored): on flat ground, warm tires, traction control off,
in a low gear that isn't changed; 4 s with the steering over and the gas on, then the driver acts
for 4 s. The rear axle's angle held, medians of the Harlow 5.0 and 5.0 Drift, Merrow R80 and
Shrike 4.0 R. "Help" is steering alone holding the tail out at full gas, the gas the driver's own
(what a mode without the gas can do).

| full stick | help | trigger 0.3 / 0.6 / 1 | keys | out within |
|---|---|---|---|---|
| dry, 30 km/h | 21° | 13 / 20 / 28° | 28° | 1.1 s |
| dry, 50 km/h | 16° | 13 / 22 / 28° | 29° | 1.0 s |
| dry, 80 km/h | 12° | 11 / 16 / 21° | 21° | 0.9 s |
| dry, 105 km/h | 9° | 10 / 12 / 16° | 16° | 0.8 s |
| wet, 30 km/h | 25° | 13 / 21 / 29° | 29° | 1.1 s |
| wet, 50 km/h | 20° | 14 / 22 / 29° | 29° | 1.0 s |
| wet, 80 km/h | 13° | 12 / 15 / 21° | 22° | 0.8 s |
| wet, 105 km/h | 10° | 11 / 13 / 15° | 15° | 0.7 s |
| grass, 50 km/h | 23° | 14 / 22 / 29° | 29° | 1.1 s |

- Held, the angle swings by 0.1–1.3° (the help's by 1–2.5°, its steering ten times as busy).
  Keys take 0.1–0.2 s longer.
- Spins, of 3276 runs (these cars, the Vireo 2.0, Pipit 1.6 R4 and Shrike 3.7 TT, 30–200 km/h,
  dry, wet, grass): none. With the help the handbrake pulled at the start span 154 of 252 runs.
- Let go, countersteered or braking: straight in 0.4–0.5 s, at most 4.3° over the other way.
  The gas let go: in within 0.4 s (trigger) or 1.5 s (key), up to 3 s in slow bends.
- The arc at 50 km/h, stick full and at 0.4: the Harlow 21 and 34 m dry, 26 and 43 m wet; the
  Merrow 22 and 42 m, 27 and 49 m; the Shrike 4.0 R speeds up in it, 45 and 72 m.
- Lane changes at full gas at 130, 160 and 200 km/h: never a drift, under 0.5° afterwards.
- A slide thrown out at 1.4 rad/s, steered into on the gas: held at 10–13° at 130 and 8–9° at
  160 on a wet road by all four, on a dry one by the Harlows (the Merrow and at times the Shrike
  haven't the power in that gear: it dies away); at 200 it dies away in a second. Let go it's
  straight within 0.4 s.
- Front-wheel drive (the Vireo) drives as in Safe. The Pipit (all-wheel drive, mostly to the
  front) makes one short slide with the handbrake, then grips. The Shrike TT drifts to 50 km/h
  on wet roads and grass (24–28°), on dry ones only from about 30 km/h.
- `drift_on_the_road`: bends of 100 m on a stick and the motorway at 130 km/h slide as little as
  in Safe. On keys an arrow held on the gas in a bend is a drift, and in bends of 60 m the
  stick's bot, which steers past `OVER` leaving the bend at full gas, starts some.
