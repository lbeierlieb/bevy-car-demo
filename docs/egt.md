# Plan: EGT probes, an EGT gauge, EGT in the ECU logs

Exhaust gas temperature: a probe in the headers, a gauge on the dashboard that reads it
out, and a log channel. What the player gets: lean running and a turbine near its limit
become visible (today only turbo wear shows them, after the fact; see "Engine model":
the factory tune richens near `TURBINE_LIMIT`, a tune or injectors that can't deliver
that cook the turbine unseen).

## What the probe reads

- The model has one exhaust temperature per step: `Cycle::exhaust_temperature`, the
  burnt gas mixed with the air of dead cylinders (`Engine::cycle`), and it's what the
  turbine gets (`turbine_temperature` in the damage's strain). The probe reads that,
  so the gauge, the log and the turbo's wear all talk about the same number.
- A thermocouple lags: the reading follows the gas over a time constant (a sheathed
  probe, about a second). New state `Engine::egt` (K), stepped in `Engine::step` only
  when a probe is fitted, in the engine's `snapshot!` list. Physics, not display, so the
  own car's gauge, a log recorded by the server, the dyno's copy and (later) an ECU input
  all agree.
- Model limit to say in the part's text and the notes: there's no exhaust thermal mass,
  so the model's EGTs run hot; the gauge's scale is set from the model's limits, not
  from real-world numbers.

## Parts

1. **The probe**: a new engine part slot "EGT probe" (`EGT_PROBE = 24`, `SLOTS = 25`),
   parts "None" and "Thermocouple", the latter `Effect::EgtProbe` setting
   `EngineHardware::egt_probe`. On the exhaust manifold's item, after the lambda sensor
   (`bolted(EGT_PROBE)`: older slots keep their places), so it goes wherever headers go
   and comes off with them. Size and mass in `engine_part_size`. No factory engine has
   one. Not in the maps' fingerprint (no bake); it is in the catalogue's fingerprint
   (`testdata/fingerprint.txt`, the `chosen` lists grow).
   - Saved cars: a new required engine part slot is filled by `fill_new_slots` (its
     first part, "None"): no `VERSION` bump. Check with the saved fixtures.
   - Wire: `Effect::EgtProbe` gets the next tag in `catalogue/wire.rs`.
2. **The gauge**: `Gadget::EgtGauge`, a dashboard slot appended to `gadget_slots` (after
   "Boost gauge"), `gauge.egt` in the gadgets' list, `Gadgets::egt_gauge`. Like the λ
   gauge needs the wideband, it shows only with a probe fitted; without one it reads
   nothing (a dash, as the λ gauge does).
3. **Shops** (`assets/shops.cfg`): the tuning shops' lines that sell
   `lambda-sensor.* injectors.* knock-sensor.*` add `egt-probe.*`; `gauge.*` already
   covers the gauge.

## The gauge on the HUD (`hud.rs`)

A column like the boost gauge's (`gauge_layout`): the reading in °C as the number on
top, a pointer on a bar below. Scale from about 200 °C to a little over
`TURBINE_LIMIT`; dim when cold, the bar's colour in the normal range, orange from
`TURBINE_LIMIT - TURBINE_MARGIN` (where the factory tune starts richening), red at
`TURBINE_LIMIT` (where the turbine wears). The same marks for an engine without a turbo
(the number still tells lean from rich). Width counted in `instruments` as the others.
Hidden while watching another player, as all our gauges are.

## ECU logs (`logs/mod.rs`)

- New channel `Channel::ExhaustTemperature = 30` (never renumber, only add), in
  `Channel::ALL`, group "Fuel" (next to λ and injector duty: lean shows on both), name
  "Exhaust temperature", unit °C, range (0, 1500).
- `channels_of`: only with `hardware.egt_probe` (a channel the engine lacks is left out).
- `read`: `Engine::egt` in °C. Logs need a programmable ECU as now; the probe is wired to
  it.
- The dyno's log gets it for free (`DynoLog` samples the same channels).

## Protocol and checks

- `PROTOCOL` bump: the catalogue (new slot, part, gadget, effect) and the snapshot
  (`Engine::egt`) change. `net/testdata/wire_bytes.txt` re-recorded.
- No re-bake: none of `cycle.rs`, `maps.rs`, `maps/bake.rs`, `ports.rs` changes.

## Tests

- The probe follows the exhaust temperature with its lag: a step in load, the reading
  gets to most of the way in about the time constant, and settles on
  `Cycle::exhaust_temperature`.
- Without a probe nothing changes: a factory car's replay stays bit-identical (the
  existing replay and snapshot tests), and `Engine::egt` isn't stepped.
- A lean engine reads hotter than the same engine fed (`exhaust_temperature_shift`).
- `Engine::egt` survives a snapshot (with the other state tests).
- The log: the channel is in a probe-fitted car's log and not in one without;
  `recording_doesnt_change_a_replay` still holds.
- Gadgets: the gauge counts only when fitted (`Gadgets::of` test, as for the boost
  gauge).
- A saved car from before loads with the probe slot holding "None".

## Steps (a commit each)

1. Probe part, `EngineHardware::egt_probe`, `Engine::egt` with its lag and snapshot,
   the wire, the shop; tests. `PROTOCOL` bump.
2. Log channel; tests.
3. Gauge gadget and the HUD column; a screenshot of the HUD with it (the `screenshots`
   skill).
4. Notes: "Engine model" (the probe and its lag), "Gadgets: sensors, gauges, the laptop"
   (the gauge and that it needs the probe), "ECU logs" (the channel); backlog: what's
   left open (per-cylinder probes, EGT as an ECU input). Delete this plan.

## Open questions (for the user)

- **One reading or one per cylinder?** The model has one exhaust temperature for all
  cylinders. A probe per primary would read the same on each, except that a dead
  cylinder could read cold (its share is known: `Damage::firing`). The plan: one probe
  on the headers reading the mean. Per-cylinder probes, to spot a dead cylinder, could
  come later.
- **Lag:** in the physics as planned (agreeing everywhere, at the cost of a snapshot
  field and a protocol bump), or only in the gauge's needle and the log, reading
  `Cycle::exhaust_temperature` raw?
- **Scale and colours** of the gauge as above?
- **Later, not in this plan:** EGT as an ECU input (a programmable ECU richening on
  measured EGT, an over-temperature cut).
