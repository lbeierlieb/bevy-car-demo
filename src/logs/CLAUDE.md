# Notes: ECU logs

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/logs/`; keep it up to date.
Shots of real logs: the `screenshots` skill's `recipes.md` ("ECU logs"). The channels and their ranges are the `Channel` enum (`mod.rs`); the viewer is `view.rs` and `graph.rs`, fetching `fetch.rs`.

## ECU logs

A programmable ECU (`logs::can_log`: any `EcuModel` neither locked nor a carburettor)
records every sensor and output `RATE` times a second. The catalogue has none now (see
"Items" in `src/catalogue/CLAUDE.md`): its tests fit one on `catalogue::with_every_variant`.

- **Limits** (user's decision): a log is at most `MOST_SECONDS` long (it stops there
  by itself and is kept), and an account keeps at most `MOST_LOGS`. Over
  that, saving says so and keeps the unsaved log.
- **The recorder only reads the car** (`Recorder`, `read`): nothing of it is in the
  physics or a `snapshot!` list, and `recording_doesnt_change_a_replay` checks a recorded
  car stays bit-identical. What the ECU did that the engine didn't keep is kept for it
  (`Engine::throttle`, `Engine::ecu_state`).
- **Channels** (`Channel`): the numbers are stored in logs, so **never renumber, only
  add**. A channel the engine lacks is left out of a log (`channels_of`). Each value is
  packed into a `u16` over a fixed range (`Channel::range`).
- The injector pulse is the one the ECU commanded and the duty that over two revolutions
  (`hardware::duty`): over 100 % the fitted injectors can't keep up and the engine really
  runs lean (see "Engine model"). So with the pump's share of its limit, where the fuel pressure falls
  (`Engine::fed`).
- **The server records** (`net/logging.rs`): `LogAsk::Start` makes a `Recorder` of the
  server's own car, sampled right after the car's step. It stops on `LogAsk::Stop`, when
  full, when the car changes (another car, a part, a tune) and when the player is away (a
  shop's scene, nobody at the wheel); a rescue or a round starting doesn't stop it. One
  unsaved log per player: a new one replaces it.
- **A dyno run's log is the game's**, the one exception: the server's recorder stops
  when the driver is away, so the game samples its own copy on the rollers (`DynoLog`,
  only while they run) and sends it up in pieces (`view::upload`, `LogAsk::Upload`). The
  server checks that it reads and that its own car's ECU can log. Logs never change a
  car, so trusting this is harmless.
- Saved logs: an account's in the database's `logs` table, a guest's for the session.
- Dates show in the player's local time (`view::date`, through `src/local_time.rs`; with
  " UTC" after them where there's no time zone).
