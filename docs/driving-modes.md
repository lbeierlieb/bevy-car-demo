# Plan: driving modes for keys and a controller

Safe is built (step 1): "Keys and buttons" in `src/input/CLAUDE.md` says how. Drift is
still only the countersteer help's: steering, the gas the player's own.

Deleted once built: what's worth knowing then goes into `src/input/CLAUDE.md`, what's left
open into the backlog.

## The user's decisions

- One driving mode a profile, in place of the countersteer help's choice: **Safe**, **Drift**
  and Manual (no help; the player's own ABS and traction control). No Sport for now. Never for
  a wheel.
- The modes work the steering, gas and brake, by the inputs alone: the same physics for all,
  no grip made up, nothing on the server.
- Safe never brakes by itself and doesn't lift the gas to make a bend: too fast, the car runs
  wide.

## Drift

- The stick says where to go, the trigger how deep: the game steers and works the gas to hold
  the angle. A drift starts with the stick over and gas (a flick of the handbrake if the car
  needs it), straightens with the stick let go, changes sides with the stick pushed across.
- Keys: arrow and gas start it, the angle grows while the gas is held and shrinks let go;
  the arrow let go or the other one tapped straightens, the other one held changes sides.
- Front-wheel drive and weak cars drift badly on dry roads, and that's fine.

## Steps

1. Safe (built, the default until the user has tried it). 2. Drift. The user tries each before
the default is settled.
