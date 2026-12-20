---
name: fake-wheel
description: Running the virtual uinput wheel (tools/dev/fakewheel) to test wheel input and force feedback headless, and its gotchas.
---

# Virtual wheel (`tools/dev/fakewheel`)

A uinput device named "Fake Wheel" with steering, three pedal axes, buttons and
FF_CONSTANT. It runs a script over wall-clock time (axes wiggle at 20 s so the game
registers them, gate 1 at 32 s, clutch out with throttle from 40 s, steer from 90 s)
and logs the force levels the game uploads.

The game plays on a server as any shot does: `shot.sh` builds, starts a server of its
own (see the `screenshots` skill) and then the game, which takes a minute or more, so
start the wheel once the game runs, or its script's times have passed before the game
sees it (`S` a scratch folder):

```sh
cd tools/dev/fakewheel && nix develop ../../.. -c cargo build --release && cd ../../..
XDG_CONFIG_HOME=$PWD/tools/dev/wheel-config WHEELLOG=1 bash tools/dev/shot.sh $S/wheel.png 600 > $S/wheel.out 2>&1 &
shot=$!
until pgrep -x car-sim >/dev/null || ! kill -0 $shot 2>/dev/null; do sleep 1; done
sudo tools/dev/fakewheel/target/release/fakewheel > $S/fakewheel.log &
wait $shot
sudo pkill -x fakewheel
```

The `WHEEL` lines (the input and drivetrain twice a second) are in `$S/wheel.out`.

`tools/dev/wheel-config` holds the settings for it: one profile, "Fake wheel", in use, with
the keyboard's keys of every mode (not W and S: gas and brake are the pedals; the file
has the `modes` line, see "Control profiles") and the fake wheel's axes and gate 1, all curves linear
(`the_fake_wheels_settings_are_read` checks the game reads it; note: the game saves
changed settings back there). Gotchas found with it:

- The game runs at a few frames per second under lavapipe; the script runs in wall time.
- Xvfb never focuses the window; `WHEELLOG=1` forces focus so force feedback runs.
- gilrs flips Y axes (ABS_Y reads inverted); binding by moving the control handles it.
- The kernel only reports changes, and gilrs doesn't read initial state: a control
  counts once it has moved.
