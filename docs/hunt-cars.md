# A car hunt in any stock car

User's wish: the car hunt's cars should not be "Factory cars" (only the start car, the
Vireo), but the same choice races have: players' own cars, or any stock car lent to
everyone.

Read first: "Car Hunt" and "Races and time trials" in `src/events/CLAUDE.md`. The code:
`hunt::Cars` (`Own`, `Factory`), `race::Cars` (`Own`, `Trim(u16)`), `race::known_trims`,
the race window's car row (`trim_name`, `rows::CARS`), how a race lends a trim
(`Shadow::lend`, `give_back`).

## Assumptions (not the user's)

- **One type for both:** the hunt's `Cars` becomes the race's (`Own | Trim(u16)`),
  shared rather than copied. The hunt's settings row lists "Player cars" and then every
  stock trim of the server's catalogue, as the race window does. Everyone (hunters and
  the hunted) is lent the same trim, full and on fresh tires, and gets their own car
  back afterwards as it was (as today's factory cars).
- **Default:** player cars, as now.
- **Old settings:** wherever a hunt's settings are kept or sent with "Factory", it
  becomes the start car's trim (what "Factory" lent).
- **The wire:** `PROTOCOL` bump if the hunt's settings message changes.
- **No other hunt rule changes.**

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. Share the type, offer every trim in the hunt's window, lend it.
   - Tests: a hunt lending a trim other than the start car lends it to everyone and
     gives the own cars back. Extend `a_hunt_lends_cars_and_gives_them_back` in
     `src/net/tests/hunt.rs`.
   - An unknown trim falls back to the start car (as `known_trims`).
2. Notes ("Car Hunt" in `src/events/CLAUDE.md`), then delete this plan.

The round-end crash this made likelier (a lent car told gone and back in one frame)
is fixed: `a_hunt_ending_far_away_in_one_slow_frame` in `src/net/tests/hunt.rs`.
