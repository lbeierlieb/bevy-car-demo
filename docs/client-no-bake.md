# Plan: the game never bakes engine maps; the server does

The user's design (`4d25d6c`, "Server authority": the client knows nothing of cars but
generic code): engine maps come from the server. The game still carries the bake (the
cycle simulation and `maps::Bake`) and reaches it in two ways:

- **Shared builders** that bake when maps aren't shipped (`EngineBuild::of_parts`,
  `EngineMaps::for_hardware`, `CarSetup::of_trim`, `factory_in`, `CarSpec::setup`). The
  showroom's and the gift scene's per-frame bakes on the web came from these; they're
  fixed (`8b2a837`, now `looked_at`/`to_look_at`), but nothing stops the next one.
- **The dyno's trial builds** (`dyno/mod.rs`, `workshop.rs`): a part combination not
  fitted yet has no maps on the server, so the game bakes it itself (on a thread
  natively, 12 ms a frame on the web) and caches it.

The driven car already does it the right way: `client.rs` asks `ToServer::Maps` by
fingerprint and the car waits.

## Assumptions

1. **The dyno asks the server.** A new `ToServer::BakeFor { parts }`: the trial
   build's `Parts`, not its hardware. The server works the hardware out itself and checks
   the parts as it checks any build (catalogue ids, slots), so a client can't make it
   bake made-up hardware.
   - The server bakes on its low-priority thread, as for a car it's given (`BakedMaps`),
     and answers with the maps as `Maps` does today (zlib text, by fingerprint).
   - Maps already in `BakedMaps`, shipped or cached, answer at once.
2. **Limits on the server:**
   - one trial bake per player at a time (a newer request replaces a waiting one);
   - at most 2 bakes running at once over all players, the rest queued;
   - the baked maps kept in `BakedMaps` like any other, so a second player trying the
     same build gets them at once.
   - The server's cars stay first: trial bakes run at the lowest priority.
3. **The dyno waits.** While the maps come, the dyno shows "Working out the engine…"
   with the time so far, as its bake status does now. Back and other parts stay usable,
   and leaving drops the wait.
   - With maps in the game's cache (`workshop::at_hand`), it fits at once as today.
   - The game keeps caching what the server sends (native cache folder, web local
     storage).
   - A build the server refuses shows its reason.
4. **No bake in the web build.** The bake (`cycle.rs`, `maps::Bake` and the baking half of
   `maps.rs`, `store::bake_once`, `workshop.rs`'s bake jobs) is compiled only where a
   server runs:
   - natively, where "Play alone" runs the game's own server in the same program;
   - never on `wasm32`.
   On the web, `EngineMaps::for_hardware` and `EngineBuild::of_parts` don't exist in their
   baking form: anything that would bake doesn't compile, instead of hanging a frame.
   The web's wasm gets smaller too (measure it).
5. **Natively too, the game's side never bakes.** The game's own code (scenes, dyno,
   prediction) only uses maps that are shipped, cached or sent. Only the local server's
   thread bakes.
   - Natively this is a rule with a check: a debug assertion in the bake that it's not
     on the main thread, plus a test that walks the showroom, the gift scene and the
     dyno with a build that has no shipped maps and asserts nothing baked on the game's
     side.
   - It isn't a compile split, because the native game links the server.
6. **The server needs nothing new for players' cars.** It already bakes every car it's
   given. Only the dyno's trial builds are new work for it.
7. **`PROTOCOL` bumped** for the new message.

## Steps

1. **Audit:** every call into the bake from code the game runs (not the server's), listed
   with `file:line`. Each is moved to shipped, cached or server-sent maps, or to
   `looked_at`/`to_look_at` where only the looks or figures are needed.
2. **The server's trial bakes:** `BakeFor`, the checks, the queue and limits, the answer.
   Tests:
   - a trial build bakes once and is answered;
   - a second request for it answers at once;
   - bad parts are refused;
   - the queue holds two at a time.
3. **The dyno asks, waits and fits.** Tests over the test link: fit a cam at the dyno with
   no cached maps; the maps come from the server; the dyno fits them; nothing baked on
   the game's side.
4. **The split:** the bake compiled out of `wasm32`; `check.sh`'s wasm clippy proves it.
   The native guard and its test. Measure the web build's size before and after.
5. **Notes** (`src/physics/CLAUDE.md` "Engine model", `src/net/CLAUDE.md` "The server's
   car", the dyno's notes, the root `CLAUDE.md` if a rule applies everywhere), backlog,
   this plan deleted.

## Not in this plan

- Moving the ECU calibration (`Ecu::calibrated`, the factory tune button) to the server.
  It needs maps but doesn't bake, and takes a few ms.
- Other per-frame waste on the web, if any turns up: noted in the backlog, not fixed
  here.
