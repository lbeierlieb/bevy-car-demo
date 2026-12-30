# Plan: driving modes for keys and a controller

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

## Safe

- Steering and gas share the tires' grip: on the gas the steering stops at some 90 to 95 % of
  what the front has, the gas gets what the driven tires have left (enough to hold the speed);
  off the gas the steering has all of it. Little steering at speed cuts no gas.
- Gas short of wheelspin, brake short of locking; braking in a bend some 70 % each.
- Lifting off in a hard bend mustn't spin the car: the gas eases off (at once when braking, quick
  on a straight), a touch of it stays against the engine's braking, the steering opens as the
  rear nears its grip. The countersteer help's Stable stays as the net under it.
- To be tested at 30 to 250 km/h, dry and wet, front, rear and all-wheel drive: small steering
  at full gas, a bend at a good speed, too fast on the gas, too fast and lifting (slowly and at
  once), braking in a bend, a tight slow corner at full gas.

## Drift

- The stick says where to go, the trigger how deep: the game steers and works the gas to hold
  the angle. A drift starts with the stick over and gas (a flick of the handbrake if the car
  needs it), straightens with the stick let go, changes sides with the stick pushed across.
- Keys: arrow and gas start it, the angle grows while the gas is held and shrinks let go;
  the arrow let go or the other one tapped straightens, the other one held changes sides.
- Front-wheel drive and weak cars drift badly on dry roads, and that's fine.

## Steps

1. Safe. 2. Drift. The user tries each before the default is settled.
