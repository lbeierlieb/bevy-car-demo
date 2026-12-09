# Plan: no smoke from corrections

User's report: on network hiccups and corrections every car puffs tire smoke; the
moves corrections make must not count as sliding. Smoke only (user's decision): the
squeal comes from the physics, not from how cars are drawn, and wasn't noticed.

## What causes it (from reading the code)

- **Smoke** (`src/spray.rs`, every car near the camera): a wheel's slip is the drawn
  wheel centre's movement since the last frame less what its spin rolls
  (`emit`: `moved`, `rolling = (spin - was.spin) / dt * radius`). Anything that moves the
  *drawn* car other than driving counts as sliding:
  - remote cars: `Drawn::follow` (`net/client.rs`) closes on the dead-reckoned pose
    with a 0.1 s time constant (snapping past `SNAP` 5 m). After a hiccup (states
    stop, the car is carried on up to 0.8 s, then the real state comes), all cars
    glide to where they really are at once: 1 m off closes at up to 10 m/s, read as a
    10 m/s slide. Their wheels' `spin` is the state's angle plus an extrapolation from
    the state it's drawn from; a new state makes the angle jump, a one-frame spike in
    `rolling` (0.5 rad at 60 fps on a 0.3 m wheel reads as 9 m/s of wheelspin).
  - our car: `car::Correction` draws it where it was and glides it to the corrected
    place (0.1 s, at once past 4 m): the same false slide.
  - Only teleports are caught (`JUMP` 90 m/s); `SLIP_LAG` (0.08 s) only softens it.

## Steps

1. **Reproduce in a test** (`net/tests/links.rs` has links with delay and loss, `Slow`):
   our car and a remote car (traffic or a second player) in a steady bend at ~60 km/h,
   the link dropping everything for 0.3 s and 0.6 s. Record per frame the spray's slip
   per wheel (our car, the remote car). Expect: slip spikes of several m/s after the
   gap.
2. **Smoke from how the car moves, not how it's drawn**: a component on every drawn
   car, e.g. `Moving { velocity, turning, rolling: [f32; 4] }` (the car's velocity,
   angular velocity, each wheel's spin rate in rad/s), set where the car is placed:
   our car from its body and corners (`omega`), remote cars from the dead-reckoned
   kinematics (`by_now.velocity`, `turning`) and the spin rate already worked out from
   their last two states. `spray::emit` takes a wheel's ground velocity as
   `velocity + turning × (wheel centre − car centre)` (flattened on the ground, as now)
   and `rolling = rolling[corner] * radius`. Glides of corrections and jumps of the
   spin angle then never count; a real slide (the server's state sliding) still
   smokes. Keep `JUMP`-like reset for a car put somewhere and `SLIP_LAG`. Traffic cars
   are remote cars here, so they get it too. Local only, nothing sent: no protocol
   change.
3. **Tests** from step 1 turned into asserts: after a 0.6 s gap, no wheel's slip above
   a small bound (e.g. 1 m/s) on a car driving steadily; a car really sliding (a
   handbrake turn) still smokes. Existing
   `spray` tests stay.
4. **Notes**: `visuals` skill (tire smoke: where the slip comes from),
   `src/net/CLAUDE.md` (`Moving` set where cars are
   placed). Plan deleted.

## Assumptions

- Smoke should follow the car's real motion (as simulated or carried on), not the
  drawn smoothing: a remote car the server says is sliding still smokes, even during
  a correction.
- The wheels' drawn spin keeps jumping a little on a new state (looks only); not part
  of this.
- No change to how corrections are drawn (the 0.1 s glides stay).
