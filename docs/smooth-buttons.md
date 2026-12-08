# Smoother driving on buttons

The user's wishes, for drivers on keys or buttons (not wheels, pedals or sticks):
- **Gas and brake** come in gradually, as key steering already turns the wheels
  gradually. Today a full press is full at once and often upsets the car into a spin.
- **Steering rate by speed:** the steering's rate falls with the car's speed. Today's
  rate is good when slow, but at speed even quick taps make big inputs. The user
  prefers slowing the rate over limiting the angle more.

Read first: "Wheel support" and the input notes (`src/input/CLAUDE.md`), `drive` in
`src/car.rs` (key steering: `KEY_STEER_RATE` 1.0 locks/s, `KEY_STEER_RETURN_RATE` 2.5,
and the target already scaled by `1 / (1 + 0.04·speed)`), `WheelInput` and
`limit_throttle` (`max_throttle`, the full power button) in `src/input/mod.rs`, "Server
authority" (`src/net/CLAUDE.md`: where controls are worked out and what's sent).

## Assumptions (not the user's; numbers picked, to tune by driving)

- **Only digital inputs:** keys and buttons bound to gas, brake or steering, known
  from the binding (a key or a button, not an axis). A real pedal, a trigger or a
  wheel works directly as now. With one of each bound, the analogue one wins as now.
- **Gas from a button:**
  - Rises at about 2.5 per second (0 to full in 0.4 s; to the profile's
    `max_throttle` sooner) and falls at about 8 per second (off in 0.12 s), so
    lifting is still quick.
  - The full power button lifts the limit as now; the throttle then rises on to full
    at the same rate.
- **Brake from a button:** rises at about 4 per second (full in 0.25 s) and falls at
  about 10 per second. Short taps give light braking. Holding gives full braking a
  quarter second later, which in an emergency is about a real driver's push.
- **Steering rate by speed:**
  - Turning in: `KEY_STEER_RATE / (1 + speed / V_HALF)`, with `V_HALF` about 15 m/s
    (54 km/h). That is half today's rate at 54 km/h and a third at 108 km/h.
  - Returning to the middle falls less (the same form with `V_HALF` about 30 m/s), so
    letting go still straightens the car quickly.
  - A tap at 130 km/h then turns the wheels about a third as far as now.
- **The angle limit becomes a slip limit around where the car is going** (agreed with
  the user).
  - **Today's cap is far too much at speed.** About 45 % of full lock at 108 km/h is
    13–15° at the front wheels. A car at 100 km/h needs about 2° to go round at 1 g,
    plus the tires' slip of a few degrees. So a held key buries the fronts and the
    car slides.
  - **Instead:** a key-steered car's front wheels are kept within a window around the
    direction the front axle is actually travelling (its velocity, yaw rate
    included). They may point at most `KEY_SLIP` (about 7°, around the tires' peak
    slip angle; check it against the tire model's peak and take that if it differs)
    off that direction, either way.
    - This replaces the `1 / (1 + 0.04·speed)` scaling.
    - At walking pace the axle goes where the wheels point, so the window moves with
      them and full lock is reached as now (the rate limits it).
    - At speed the wheels can't be turned much past the grip's peak: no buried front
      end from a held key.
    - When the rear slides, the front axle's direction swings with it, and so does the
      window: steering into the slide (countersteer) stays possible as far as the slide
      needs, and turning further into the spin is held back. A slide can still be
      caught, but the key doesn't make one.
  - **It also countersteers by itself** (the user asked; it's wanted): the window
    applies with no key held too. In a slide bigger than `KEY_SLIP` the window no
    longer contains the straight-ahead position, so the wheels are pushed towards the
    slide, as a real car's caster turns a loose wheel. As the rear grips again the
    window swings back and the wheels follow. It keeps the front wheels pointed
    roughly where the car goes; it doesn't judge the right amount or timing.
    - Measure whether that alone catches typical slides and whether it swings back and
      forth (an overshoot as the rear grips). If it does, damp it (follow the window's
      middle a little behind) and say so.
    - The wheels following the window may move at the return rate, or faster if a
      fast spin outruns it. Pick by the tests.
  - **Rates:** countersteering must be quick, so moving the wheels towards the
    window's middle uses the faster return rate (scaled by speed as above), not the
    turn-in rate.
  - **Tests:**
    - A key held at 100 km/h settles near the grip's peak, not 45 % of lock, and the
      car corners without spinning.
    - A provoked slide (handbrake at speed) can be caught with the keys.
    - At walking pace full lock is still reached.
- **The same path as today's key steering:** the ramps run where the key steering
  runs (`drive`, every fixed step), so they're part of the controls the server and
  the replay see. New state (the ramped gas and brake) goes into the `snapshot!`
  list if it isn't already the controls' own fields; `PROTOCOL` bump if the wire
  changes.
- **AI drivers and test drivers** set their controls directly and aren't affected.
- **A setting?** No new menu option. The rates are constants. If the user wants them
  adjustable later, that's another step.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Ramps for button gas and brake**, with tests:
   - A press rises at the rate and a release falls at its rate.
   - Analogue input is unchanged.
   - The full power button still lifts the limit.
   - A launch with a key held, in a strong car, spins the wheels less than before
     (a test driver).
2. **Steering rate by speed**, with tests:
   - A 0.1 s tap at 30 m/s turns the wheels about a third as far as at walking
     pace.
   - Holding at speed still reaches only the speed's angle limit.
   - Letting go comes back quickly.
   - A lane change at 130 km/h on keys doesn't spin (a test driver with the
     Harlow or the Vireo).
3. **Notes:** the rule and numbers in `src/input/CLAUDE.md` (and the help text if it
   describes keys' feel), then delete this plan. The user tunes it by driving.
