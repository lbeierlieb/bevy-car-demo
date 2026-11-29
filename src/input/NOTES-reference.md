# Reference: wheel support

Reference for the notes in `src/input/CLAUDE.md`, read when the user reports a problem
with the wheel on their machine (no force feedback, the range not set).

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
