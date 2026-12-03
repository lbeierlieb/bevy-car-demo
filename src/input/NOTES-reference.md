# Reference: wheel support

Reference for the notes in `src/input/CLAUDE.md`, read when the user reports a problem
with the wheel on their machine (no force feedback, the range not set), or before tuning
the force feedback chain (`wheel_base.rs`).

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

From `wheel_in_the_loop` (`sim/wheel_loop.rs`; 120 frames a second). Hands off: the
wheel nudged 5° and let go, decay = what's left of the swing after a cycle (above 1 it
grows, to the soft lock), at 100 km/h. Drift: the Harlow 5.0 holding 30° on a 15 m
circle, the hand correcting ±22° once a second; knock = fastest change of the force
(full scale per second; `MAX_SLEW` caps it at 15).

Vireo 1.6 hands off, strength 0.5, damper off / middle / max (decay per cycle; ~1.5 Hz):

- the defaults (road feel 1.5, the split at 0.08 s, no smoothing): 1.41 / 0.96 / 0.67
  (settles 3 s at max)
- road feel 2.5, the split at 0.03 s, the force smoothed by 0.5: 1.59 / 1.12 / 0.80
  (settles 5 s); the same without the smoothing: 1.29 / 0.91 / 0.65
- road feel 1.5 at 0.03 s: 2.84 / 1.58 / 1.09; at 0.02 s (split up) with road feel 2.5:
  2.02 / 1.32 / 0.96. Road feel 1: grows even at max damper (1.43).
- The Harlow 5.0 settles better (0.75 / 0.66 / 0.41); at strength 1.0 both settle
  in under 1 s with any damper (the swing is quicker, ~3 Hz, away from the car's own).
- At 60 frames a second (two steps a frame): 1.92 / 1.23 / 0.79 (2.32 / 1.38 / 0.97
  with road feel 2.5, 0.03 s and the smoothing).

Harlow drift knocks, damper off / middle / max (standard; modified knuckles):

- before, strength 0.5: 15 / 10.8 / 3.9; 14 / 5.6 / 4.4. Strength 1: 15 / 8.2 / 3.9;
  15 / 9.2 / 10.1.
- now, strength 0.5: 15 / 9.9 / 4.0; 15 / 4.6 / 4.1. Strength 1: 15 / 9.8 / 4.3;
  15 / 10.0 / 10.3 (a ~6 Hz wobble of the stiff loop: modified knuckles turn the front
  wheels 1.5× as far per degree of rim).
- Road feel 2.5 with the 0.08 s split: hands off settles in under 1 s even without a
  damper, but at strength 1 the modified knuckles' drift knocks at the cap and can spin.

Tried and not kept: `MAX_SLEW` 8 (caps the knock, but at strength 1 the rate limit makes
the drift loop wobble harder: tires' own knock 7 → 34/s); the last substep's rack
instead of the step's average (decay 1.30 → 1.19 at best, needs a new physics field).
Bumps (Vireo, 20 m/s, rough road, strength 0.5): force ±0.013 before, ±0.014 now.

Rig: rim and rotor 0.05 kg·m², 8 N·m (CSL DD with the 8 N·m kit), base damper 0 / 0.07
/ 0.15 N·m·s/rad (a guess at NDP's range), hand 10 N·m/rad with an integral over 0.5 s
and 0.3 N·m·s/rad; the rim integrated 10× per chassis step.
