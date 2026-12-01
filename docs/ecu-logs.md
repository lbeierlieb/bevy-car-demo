# Plan: data logging on programmable ECUs

The user's wish: a programmable ECU can record a log. Start recording, save it with an
optional note, look through it. It shows every sensor and output, and is kept on the
server, with a limit on length and on the number of logs.

## What the model has today

- **The ECU's sensors:** `Sensors` in `engine/ecu.rs`: rpm, intake manifold pressure
  (speed-density), throttle position, intake air temperature, the lambda sensor's
  reading (wideband or narrowband).
- **Its outputs:** `Actuators`: fuel per cylinder and cycle (kg), spark advance, idle
  valve, cam profile, intake and exhaust phase. It also has the closed loop's trim, the
  rev limiter and the overrun cut.
- **The engine:** coolant and oil temperature (`thermal.rs`), boost and charge
  temperature, turbo speed and wastegate, knock, fuel supply.
- **Not modelled:** injector size. Fuel is a mass per cycle, so there's no pulse width
  or duty to read off. There's no oil pressure and no knock sensor as a part.

## Assumptions

1. **Which ECUs:** programmable ones only (`ecu.programmable-4`, `-10`, `ecu.efi-8`;
   any `EcuModel` that isn't locked). Stock ECUs and the carburettor can't log. The menu
   says why ("a programmable ECU logs").
2. **Injectors, for display:** each engine version gets an implied injector size, so
   the stock engine at full power runs at 80 % duty. That gives the injector's opening:
   - pulse width (ms) = fuel per cycle ÷ flow + a dead time (about 0.9 ms);
   - duty (%) = pulse width ÷ the time of one cycle (2 revs).
   A tuned engine can read over 100 %. That's shown in red but doesn't starve the engine
   yet. A real injector part that limits fuel is left for the backlog.
3. **Channels** (each with a unit, sampled at the same moment):
   - **Engine:** rpm, throttle position (%), intake pressure (kPa abs), intake air
     temperature, coolant and oil temperature;
   - **Fuel:** injector pulse (ms), duty (%), target λ, the lambda sensor's reading (λ
     from a wideband, the 0–1 V signal from a narrowband), closed-loop trim (%);
   - **Spark and cams:** spark advance (°), knock (the intensity the dyno shows,
     standing in for a knock sensor), active cam profile (1 or 2), intake and exhaust
     cam phase (°);
   - **The rest:** idle valve (%), rev limiter and overrun cut (on or off); boost and
     turbo speed when there's a turbo; gear, car speed and the four wheel speeds
     (km/h).
   A channel the engine doesn't have (no turbo, no phasers, no second cam) is left out
   of that log.
4. **Rate and limits:** 20 samples a second (every 1/20 s of simulation time), 10
   minutes at most per log, 20 saved logs per account. Each value is packed into 2
   bytes, so a log is at most about 0.7 MB and an account at most about 14 MB. A log
   that reaches 10 minutes stops by itself, keeping its first 10 minutes, and the HUD
   says so.
5. **Recorded on the server:** the server already runs every car, and the server is in
   charge (see "Server authority"). The game asks for start and stop, and the server
   samples its own copy of the car, so there's no big upload and the log is the real
   one. The server holds one unsaved log per player until it's saved, discarded or a
   new one starts. Nothing of this goes into the physics or `snapshot!`, since the
   recorder only reads.
6. **Saving:** after stop, a small panel offers "Save" with an optional note (up to 200
   characters) or "Discard". A saved log keeps:
   - the date and time, the car's name, the engine and the ECU;
   - the tune's name if one was loaded;
   - the length and the note.
   With 20 logs already saved, saving says so and offers the list to delete one.
   **Guests** (no account) keep their logs for the session only, like their tunes.
7. **Controls:**
   - Start and stop with a bindable action (a free key on the keyboard by default; a
     button on wheel or pad if bound). While driving, the HUD shows "● REC 1:23".
   - Also from the dyno room's ECU tab, so a dyno run can be logged.
   - Recording stops when the player leaves the car: a shop's scene, a change of car,
     leaving the server. A rescue or a round starting doesn't stop it.
8. **The viewer** ("Logs", in the central menu (Esc) and the dyno room's ECU tab):
   - The list of saved logs: date, car, length, note. Open or delete.
   - Opening one downloads it in pieces, like the map download.
   - A graph over time with stacked plots. The player picks channels (rpm, throttle,
     λ and target, spark by default) and can zoom and pan.
   - A cursor that shows every channel's value at that moment.
   - Where the cursor is, the dyno room's ECU tab can jump the VE, λ and spark grids
     to that rpm and load (only when the log's engine is the one fitted).
9. **Server, database and protocol:**
   - a `logs` table (account, created, meta, note, blob) with a migration per dialect
     (see "Accounts and saving");
   - messages to start, stop, save, discard, list, fetch (in pieces) and delete;
   - `PROTOCOL` bumped.
   - The server checks the limits and that the car's ECU can log.

## Phases

1. **The recorder** (server side): the channels, the implied injector, sampling,
   packing, the 10-minute stop, start and stop messages, the HUD's REC. Tests:
   - a log of a known run has the right rpm, gear and λ;
   - a stock ECU can't log;
   - 10 minutes stop it;
   - recording doesn't change a replay.
2. **Saving and the database:** the save panel with its note, the `logs` table, list,
   delete and the 20-log limit, the download in pieces, guests for the session. Tests
   against `sqlite::memory:` and round trips of a log.
3. **The viewer:** list, graph, channels, zoom, cursor, jump to the grids. Shots of the
   viewer with a real log (a dyno pull and a lap).
4. **Notes, backlog, plan deleted.**

## Not in this plan (backlog)

- An injector part with a flow that limits fuel (duty over 100 % starving the engine).
- Oil pressure, a knock sensor as a part, a fuel pressure sensor.
- Exporting a log as CSV; comparing two logs over each other; sharing logs with
  other players.
- Logging on stock ECUs with a plug-in logger part.
