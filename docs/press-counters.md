# Presses that count once

From the backlog: when a player's step offset moves back on the server (`shadow`,
inputs come late), steps already driven are driven again with their inputs. A press in
them counts twice: a shift, the parking brake, ignition, R. The indicators fixed the
same thing by sending presses as counters (commit b88c569, "Indicators: presses as
counters …").

User's decision: make all presses reliable the same way.

Read first: "Server authority" (`src/net/CLAUDE.md`), how the indicators' press counters
work (`car.rs`, the input message), the shadow's re-driving (`net/shadow.rs`).

## Assumptions (not the user's)

- **Every edge-triggered input becomes a counter like the indicators'.** Hold-type
  inputs (gas, brake, steering, a held handbrake, the starter held) are states and stay
  as they are.
  - The counted ones: shift up, shift down, the parking brake toggle, ignition, R
    (reset), and any other `pressed` in the step's input.
  - The car's controls remember the counts they've taken (`snapshot!`). A press counts
    only when its counter is ahead.
  - One shared helper for the indicators and these, not a copy each.
- **The wire:** the same compact encoding as the indicators' (a few bits per counter,
  sent once anything has been pressed); `PROTOCOL` bump.
- **R and other requests** that go to the server as messages of their own (if any of
  them do, not in the step's input) stay as they are. Only step inputs are affected.
- **Look for the same bug elsewhere:** anything else that runs once per driven step
  and has a side effect outside the car's state (sounds, messages, `ReverseRefused`)
  should not fire twice either. List what's found; fix the ones a player would notice.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Reproduce:** a test where the server re-drives steps (the offset moving back) with
   a shift press in them. The gear changes twice before the fix.
2. **The counters** for every press, through the shared helper, with tests: each press
   counts once when re-driven, repeated inputs, wrap-around, a snapshot round trip.
3. **Other once-per-step side effects** found in step 1's search, fixed or listed.
4. **Notes:**
   - The rule in "Server authority" (`src/net/CLAUDE.md`): presses are counters,
     never plain flags.
   - Delete the backlog item and this plan.
