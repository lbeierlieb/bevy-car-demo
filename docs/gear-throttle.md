# Plan: throttle on keys limited by gear

User's wish: the Controls screen's "Maximum throttle" slider (one limit for all gears)
becomes a submenu with a slider per gear: 1st 60 %, 2nd 80 %, the rest 100 % by
default. Only for a throttle on keys or buttons (on/off). The full power binding
(`Action::FullThrottle`) stays as it is: held, it lifts the limit.

## Today

- `Profile::max_throttle` (`src/input/mod.rs`, per control profile, 0.3–1,
  `LEAST_MAX_THROTTLE`), saved in `wheel.cfg` as `max_throttle N`.
- Applied in `read_wheel` (`limit_throttle`) to every throttle, analogue included,
  before the car sees it; the car ramps keys towards it (`car::ramp`, `KEY_GAS_RISE`).
- The slider: `max_throttle` in `src/menu/central.rs`, drawn under the Full throttle row.

## Steps

1. **Setting**: `Profile::max_throttle` becomes `throttle_by_gear: [f32; GEAR_LIMITS]`
   with `GEAR_LIMITS` 6: 1st to 6th, the 6th's also for any higher gear; reverse takes
   the 1st's; neutral has no limit. Defaults `[0.6, 0.8, 1.0, 1.0, 1.0, 1.0]` in every
   profile, the keyboard's included. Range 0.3–1 as now, steps of 5 %.
   `wheel.cfg`: `throttle_by_gear 0.6 0.8 1 1 1 1` after the `profile` line; the old
   `max_throttle` line is ignored (unknown lines are skipped; no migration, the
   defaults apply).
2. **Applying it**: only when the throttle is on keys (`WheelInput::throttle_keys`; an
   analogue pedal or trigger is never limited any more). The limit needs the gear, so it
   moves out of `read_wheel` to where the step's input is taken (`car::take_input`,
   from the driven car's `drivetrain.gear` at that step); full power held lifts it as
   before. The input sent to the server already carries the limited throttle, so the
   server, the prediction and replays see the same thing: no protocol change. The car's
   ramp then rises towards the gear's limit; on a shift the next step's limit is the new
   gear's. An automatic gearbox uses the gear it is in, not the lever.
3. **Menu**: the slider's place under Full throttle becomes a submenu row, "Throttle on
   keys by gear", showing the values ("60 / 80 / 100 %": first, second, rest when the
   rest are equal, otherwise all six). Its screen: six sliders ("1st gear", …, "6th gear
   and up", "Off" at 100 % as now), "Back to the defaults", and a note: keys know only
   full or nothing, this makes a full press give less in low gears so the car pulls away
   without spinning its wheels; holding full power gives all of it; a pedal is never
   limited. Usable with the six buttons like every menu (`src/menu/CLAUDE.md`).
4. **Tests**: the limit per gear (1st 0.6, 2nd 0.8, 3rd 1, reverse = 1st, neutral 1,
   7th = 6th), not for an analogue throttle, lifted by full power; `wheel.cfg` round
   trip and an old file with `max_throttle` getting the defaults. A screenshot of the
   submenu.
5. **Notes**: `src/input/CLAUDE.md` ("Keys and buttons": the pedal ramps paragraph
   mentions the profile's `max_throttle`), `src/menu/CLAUDE.md` (Controls), the car.rs
   comment at `KEY_GAS_RISE`. Plan deleted.

## Assumptions

- Per control profile, as the old slider was.
- Six sliders cover every car (none has more than six forward gears in a way that
  needs its own), the 6th's value for any above.
- Reverse as 1st; neutral unlimited (free revving).
- The old single limit isn't carried over: everyone gets 60/80/100.
- Applied on the player's side, before sending, as the old limit was; the server
  trusts the throttle value as it does now.
