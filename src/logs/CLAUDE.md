# Notes: ECU logs

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/logs/`; keep it up to date.
Reference in `src/logs/NOTES-reference.md`: the tests, the implied injectors of the
factory engines; read it when changing the channels, the injectors or the tests. Shots of
real logs: the `screenshots` skill's `recipes.md` ("ECU logs").

## ECU logs

A programmable ECU (any `EcuModel` neither locked nor a carburettor: `logs::can_log`;
stock ECUs and the carburettor can't, the menus say "A programmable ECU logs") records
a log: every sensor and output 20 times a second (`RATE`, every `STEPS_PER_SAMPLE` = 6
simulation steps), each value in two bytes, at most 10 minutes (`MOST_SECONDS`; it stops
there by itself, keeping them, and the HUD says so), at most 20 saved per account
(`MOST_LOGS`). Limits are the user's (approved with the plan).

- **The recorder only reads the car** (`Recorder`, `read`): nothing of it is in the
  physics or a `snapshot!` list; `recording_doesnt_change_a_replay` checks a recorded
  car stays bit-identical. What the ECU read that the engine didn't keep is kept for it:
  `Engine::throttle` (the plate's opening, in the snapshot), `Engine::ecu_state`
  (`EcuState::limiting`, `overrun`). Knock is `Engine::cycle`'s (what the dyno shows).
- **Channels** (`Channel`; its numbers are stored in logs: never renumber, only add):
  engine (rpm, throttle %, intake kPa, intake air, coolant, oil °C), fuel (injector
  pulse ms and duty %, target λ, the lambda sensor (wideband λ or narrowband V, one of
  the two), trim %), spark and cams (spark °, knock °, cam profile 1/2, intake and
  exhaust phase °), the rest (idle valve %, rev limiter and overrun cut on/off, boost kPa
  with a turbo or supercharger, turbo krpm with a turbo, gear, speed, four wheel speeds
  km/h). A channel the engine lacks is left out of the log (`channels_of`). Each has a
  fixed range packed into a `u16` (`Channel::range`; whole-number channels round back,
  `Channel::whole`); a log at most ~0.65 MB (`MOST_BYTES`).
- **Implied injectors** (`implied_injector`, display only: fuel is a mass per cycle):
  each engine version's factory engine with its own ECU, run flat out up through its
  revs (`size_injector`, a few ms, kept per fingerprint), holds its injectors open
  `FACTORY_DUTY` (80 %) where it burns the most fuel; dead time `DEAD_TIME` 0.9 ms. Pulse
  = fuel ÷ flow + dead time; duty = pulse ÷ two revolutions. A tuned engine can read
  over 100 %: shown red, it doesn't starve the engine (backlog).
- **Recorded on the server** (`net/logging.rs`, `Peer::logging`): `LogAsk::Start` (with
  the tune last loaded or saved at the dyno, `Connection::tune_loaded`, for the log's
  info) makes a `Recorder` of the server's own car, sampled in `step_shadows` right after
  the car's step. It stops on `LogAsk::Stop`, when full, when the car changes (its
  `CarSpec`: another car, a part, a tune), when the player is away (a shop's scene,
  nobody at the wheel) or has no car; a rescue or a round starting doesn't. One log not
  saved yet per player (a new one replaces it). `ToClient::Logging(LogStatus)` after
  every change: recording (seconds so far), the unsaved one, the saved ones, what's said.
- **A dyno run's log is the game's** (user-facing exception to the server recording:
  the copy on the rollers is the game's own, see "Shops"): the ECU tab's "Record a log
  of the runs" (`view::dyno_rows`, `DynoLog`) samples the copy in `dyno::run` only while
  the rollers run, with the rollers' speed as the car's and the driven wheels' speed;
  stopped, full or out of the room, it goes up in pieces (`view::upload`,
  `LogAsk::Upload`; the server checks it reads and that its own car's ECU can log) and
  is the unsaved one. Logs never change a car, so trusting this is harmless.
- **Saving** (`LogAsk::Save` with a note, one line, up to `NOTE_LENGTH` 200 characters,
  `clean_note`; `Discard`; `Delete`): an account's in the database's `logs` table (owner,
  created, `LogInfo::meta` as text lines, note, the packed samples as a blob; the list
  read on logging in, the samples only when fetched, `db::LogJob`/`LogReply` answered
  through `Accounts::logs`), a guest's in `Logging` for the session. Over 20, saving says
  so and keeps the log; the save panel then lists the saved ones to delete.
- **Fetching** (`fetch.rs`): `LogAsk::Piece { id, index }`, answered with
  `ToClient::LogPiece` (`PIECE` 64 KiB, the size; size 0: gone), four asked ahead; an
  account's samples are read from the database on the first piece (`Logging::open`
  keeps the last read).
- **In the game** (`view.rs`, `LogsPlugin` in `CorePlugin`): `Action::Log` (L on the
  keyboard profile, bindable) starts and stops; the central menu's In-game actions have
  "Start/Stop the ECU log" and "ECU logs". The HUD shows "● REC 1:23" over the rev
  counter (the server's log, or the dyno's), and what's said for 5 s. The save panel
  (rank `WINDOW` + 5) shows once a log stopped and the car is under 2 m/s or in the
  dyno's room; back is "Later" (the viewer's list offers it again). The dyno's window
  hides while the save panel or the viewer is up.
- **The viewer** (`view::viewer`, `graph.rs`): the list (the unsaved one, then the
  saved, newest first), a log opened: stacked plots of the channels chosen (rpm,
  throttle, λ with its target drawn over a wideband's, spark by default; toggles for
  every channel the log has), one focusable widget like the ECU grids (left/right move
  the cursor and the view follows, choose zooms in, "Zoom out", "The whole log"; mouse
  click sets the cursor, drag pans), every channel's value at the cursor on the right
  (duty over 100 % red). From the dyno, "Show this point in the ECU grids" (only for a log
  whose engine fingerprint is the one on the rollers) sets `EcuPanel::jump`: the grids'
  cell nearest that rpm and intake pressure selected, on the log's cam profile.
- Dates show in UTC (`view::date`, no time zone crate).
