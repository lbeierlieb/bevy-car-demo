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

- the defaults (road feel 1.5, the split at `DETAIL` 0.08 s, no smoothing):
  1.41 / 0.96 / 0.67 (settles in 3 s at max)
- road feel 2.5, the split at 0.03 s, the force smoothed by 0.5: 1.59 / 1.12 / 0.80; the
  same without the smoothing: 1.29 / 0.91 / 0.65
- road feel 1.5 at 0.03 s: 2.84 / 1.58 / 1.09. Road feel 1: grows even at max damper.
- The Harlow 5.0 settles better (0.75 / 0.66 / 0.41); at strength 1.0 both settle in
  under 1 s with any damper.
- At 60 frames a second (two steps a frame): 1.92 / 1.23 / 0.79.

Harlow drift knocks, damper off / middle / max (standard; modified knuckles):

- strength 0.5: 15 / 9.9 / 4.0; 15 / 4.6 / 4.1. Strength 1: 15 / 9.8 / 4.3;
  15 / 10.0 / 10.3 (a ~6 Hz wobble of the stiff loop: modified knuckles turn the front
  wheels 1.5× as far per degree of rim).
- Road feel 2.5 with the 0.08 s split: hands off settles in under 1 s even without a
  damper, but at strength 1 the modified knuckles' drift knocks at the cap and can spin.
- A lower `MAX_SLEW` (8) caps the knock, but at strength 1 the rate limit makes the
  drift loop wobble harder. The last substep's rack instead of the step's average gains
  little (decay 1.30 → 1.19) and needs a new physics field.

## Keys and sticks: measured

From `key_runs` (`src/sim/keys.rs`, `TRACE=…`) and `stick_runs` (`STICK_RATE=…`,
`STICK_CENTRE=…`), both ignored tests, with the defaults in `filter.rs`.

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
- Sticks at twice the keys' rate: a full-stick lane change at 130 km/h spins the Harlow
  and the Merrow in every mode but Less with speed.
- Sticks at the keys' rate: Across the grip at centre 0.75 is the only mode that spins
  nowhere (full-stick lane change 7–9° body slip, the handbrake slide caught hands off
  at 9–13°); centre 0.5 spins the Merrow in the slide, 1.0 on the lane change. Direct
  spins half-stick lane changes; Less with speed and Limited to grip don't catch the
  handbrake slide in the Harlow or the Merrow.
