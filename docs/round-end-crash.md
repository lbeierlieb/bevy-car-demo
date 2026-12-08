# Crashes after a round ends

User's report: playing online, a friend's Windows game crashed once right after a drag
race ended, and the user's NixOS game crashed twice right after Car Hunt rounds ended.
Many other rounds with the same builds were fine. The log showed a panic, and the
usual warnings about despawning entities that don't exist.

## What the investigation found (reading only; to be confirmed)

- **Bevy 0.20.1** panics on `commands.entity(e).insert(..)` (and `queue`, `add_child`,
  `despawn_children` …) for an entity that is gone. It only warns for `.remove` and
  `.despawn`. The panic comes from Bevy's error handler, so the log names no game
  file: "Encountered an error in command `…`: Entity despawned …". The despawn
  warnings are the same mistake at warning level.
- **Ranked causes:**
  1. **`receive` in `src/net/client.rs`:** `ToClient::Gone` queues a despawn
     (around :1061), and a `ToClient::Looks` or `Tag` for the same car later in the
     same call still finds the entity and queues an insert (:975–979, :991), which
     panics.
     - The server sends Gone and then Looks at a round's end. `run_rounds` moves both
       cars back to the marker, and `send` uses our fresh position but the other
       player's position from before the move (`peer.state`, updated only in
       `run_shadows`). So the other car, if it ended more than 600 m (`NEAR`) away,
       is reported Gone, then resent next frame with its looks: the player's own car,
       not the lent one.
     - It needs a lent car, the other player far away, and two server sends landing
       in one game frame (likely in the slow frame at a round's end).
  2. **`haunt` against `take_your_car`** (`client.rs` :166 vs :236–242): not ordered.
     `haunt` can insert `Ghost` on our old car in the frame `take_your_car` despawns
     it.
  3. **The visuals chain** (`visuals.rs` :62–69, `add_car_meshes`, `refinish`): not
     ordered after the client's despawns. It inserts on cars that may be despawned
     that frame.
  4. **`move_cars` against `remove_cars`** (`client.rs` :152): not ordered with each
     other (latent: only when `GhostPlayers` flips).
- **Server side:** a server thread's panic only drops the connection. That's not this.
- **The user confirms** the hunt rounds used lent cars, and the other player was very
  possibly far away: cause 1 fits the Car Hunt crashes. For the drag race the distance
  is less sure (maybe under 600 m), so causes 2 and 3 may be what hit there: fix all
  of them.

## Assumptions (not the user's)

- **Fix every one of these kinds, not only the likeliest.** The user has no panic line
  to confirm which it was.
- **No blanket handler:** no global error handler that swallows command errors. It
  would hide real bugs.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Reproduce** cause 1 in a test, if feasible. In `src/net/tests/hunt.rs` (after
   `a_hunt_lends_cars_and_gives_them_back`), or a scripted link delivering
   `[Gone{X}, Looks{X, other looks}]` in one frame. The test must panic before the
   fix.
2. **Fix `receive`:**
   - Keep the entities despawned this call and skip them in `Looks`, `Tag`, `Built`
     and `Whole`.
   - A `Cars` state for one of them makes the car anew.
   - `try_insert`/`try_remove` where an insert may meet a car despawned elsewhere.
3. **Fix the server's stale position at a round's end:** `send` sees the moved cars
   (update `peer.state` when a round moves a car, or read the shadow's position for
   everyone). Then no needless Gone and resend at every round end.
4. **Order the systems** (causes 2–4): `haunt` after `take_your_car`, the visuals
   chain after the client's despawns (`car::Placed` or the like), `move_cars` and
   `remove_cars` chained.
   - Then grep the game's systems for other `insert`/`queue`/`add_child` on entities
     another system may despawn in the same frame (cars, event objects, name tags,
     lamps). Order them or use `try_`.
5. **The warnings:** find the double despawns (two Gone in one frame, old meshes of a
   despawned car, `night.rs` head-lamp lights). Make them `try_despawn`, or stop
   them where they're a real double despawn, so the log stays quiet and a new warning
   means something.
6. **Notes:**
   - A line in `src/net/CLAUDE.md`, and a cross-cutting rule in `/repo/CLAUDE.md`:
     commands on an entity another system may despawn the same frame use `try_*`, or
     the systems are ordered.
   - Delete this plan.
