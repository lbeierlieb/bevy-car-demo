# Players' indicators

From the backlog: players can't work their indicators.
- **Already there:** the lamps (`looks::Lamps`, the blink in `night`), the wire byte
  (`Lamps::bits`) and traffic's own indicators.
- **Missing:** for players' cars, `Lamps::of` always gives `[false; 2]`.

## Assumptions (not the user's; any can be changed)

- **Keys:** three new bindable actions in the input profile (`src/input/mod.rs`), so
  wheel buttons can take them too: left indicator, right indicator, hazard lights.
  - Default keys: `,` left, `.` right, `-` hazards. These are physical keys
    (`KeyCode::Comma`, `Period`, `Slash`); on a German keyboard they sit side by side
    right of M.
  - Not in the quick start (only the essentials); in the help and the menu's key list
    like the other keys.
- **Behaviour:**
  - A press switches that side on; another press, or the other side, switches it off.
    Hazards switch both on and off and override the sides.
  - **Self-cancelling:** a side switches off once the car has turned that way by more
    than about 30° since it was switched on (or the steering came back after a turn of
    about 90° at the wheel) and the steering is back near the middle, like a real
    indicator stalk. Numbers to tune by driving; tests for the cases.
- **Server authority:**
  - The indicator state is part of what the player sends (its controls), so the
    server and other players see it.
  - It goes into the car's controls (`snapshot!` list, `PROTOCOL` bump), and
    `Lamps::of` reads it.
  - Self-cancelling runs in the simulation from the controls and the car's heading, so
    the game's prediction and the server agree. It is not decided on the game's side
    alone.
- **AI racers and the drag strip's bots:** unchanged (never indicate).
- **Traffic doesn't react** to a player's indicator (e.g. letting them in). That would
  be its own plan; note it in the backlog.
- **Sound:** a quiet relay tick while an indicator is on, in our own car only, if the
  audio has a cheap place for it (`src/audio/`). Otherwise leave it as a backlog item.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **The actions and the state:**
   - The input actions and the controls field.
   - The simulation's toggle, hazards and self-cancel, with tests.
   - `Lamps::of` reads it.
   - `PROTOCOL` bump.
2. **Screenshots:** our car with an indicator on, from behind, at night and by day
   (`screenshots` skill; one shot at a time). Another player's car blinking, if a
   two-player shot is cheap.
3. **Optional:** the tick sound.
4. **Notes:**
   - Keys in the input notes (`src/input/CLAUDE.md`).
   - The rule in the `visuals` skill's `night.md` (drop "Players' indicators are never
     on").
   - The controls field where `snapshot!` lists are described.
   - Delete the backlog item ("Lamps: players can't work their indicators yet …"),
     add "traffic doesn't react to players' indicators", and delete this plan.
