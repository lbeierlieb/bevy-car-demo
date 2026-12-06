# Pistons cap the revs: a mean piston speed limit

Built engines rev far past anything real: the K20R with forged rods and pistons, race
springs with titanium retainers and the short-stroke crank gets a 12,400 rpm limit (33 m/s
mean piston speed) and 351 hp naturally aspirated, its power still climbing at the limit.
Real engines of every kind top out around 25–27 m/s (the rule of thumb behind Honda's own
redlines, F1, superbikes). Nothing in the model knows it: `safe_rpm` takes only valve float
and rod pull, and the shop's parts multiply both far past the factory's (`made_for` sizes
springs and rods for each version's redline, the parts scale them).

Decided with the user: a mean piston speed limit, 25 m/s for cast pistons, 27 m/s for
forged; past it the pistons scuff, a wear state of their own.

## What to build

1. **Hardware** (`src/physics/engine/hardware.rs`): `BottomEnd` gains `piston_speed`, the
   highest mean piston speed (m/s, 2 × stroke × rpm / 60) the pistons, rings and bearings
   take. 25.0 in `EngineHardware::default` and every factory block (`catalogue/engines.rs`,
   `block`/`Block`; the K20R and K20S at 8600 × 86 mm are the fastest factory engines,
   24.65 m/s, so no factory redline changes). `safe_rpm` takes the lowest of valve float,
   rod pull and `piston_speed × 60 / (2 × stroke)`, floored to 100 rpm as now. A helper
   for the mean piston speed at an rpm, used by `safe_rpm` and the damage.
   - Not in `maps::fingerprint` (not cylinder side; the stock maps must not change, no
     re-bake).
2. **Parts** (`src/physics/engine/parts.rs`, `src/catalogue/parts.rs`): `Field::PistonSpeed`;
   "Forged rods and pistons" (the "Internals" slot) sets it to 27.0. "Forged rods" alone
   doesn't change it (the pistons are the limit here).
3. **Damage** (`src/physics/engine/damage.rs`): `CylinderWear` gains `scuff` (pistons and
   rings scuffed by running past the piston speed limit), in its `snapshot!` list.
   `Strain` gains the mean piston speed relative to the limit (`Engine`'s strain in
   `src/physics/engine/mod.rs` fills it). Below 1: no wear. Past it, like the rods
   (`rods_tire_and_break`): a little past (~5 %), minutes; well past (~15 %), seconds; a
   missed shift far past, at once. At 1.0 the cylinder stops firing: failure "seized
   piston" (`CylinderWear::failure`, after the rod's). Scuffed rings leak like knocked
   ones: the efficiency loss (`PISTON_EFFICIENCY`) takes the larger of `piston` and `scuff`
   per cylinder; the damage list (the "Piston n" lines) shows scuffing too. Repairs and
   anything else that resets or lists `CylinderWear` (search for `.piston`, `valves`,
   `CylinderWear`) cover the new field.
4. **Wire and protocol**: `piston_speed` in `fields!(BottomEnd …)` in
   `src/catalogue/wire.rs` (with a sanity check like its neighbours', e.g. 10..=40 m/s);
   anything else that serializes `BottomEnd` or `CylinderWear` (server catalogue files,
   the database) too. Bump `PROTOCOL` (`src/net/protocol.rs`).
5. **Tests**:
   - every factory engine keeps its rev limit (the existing tests mostly hold this; add
     one over the whole catalogue that `safe_rpm` isn't set by the pistons' limit in any
     factory version, or is within 100 rpm of the old value);
   - the built K20R (forged rods and pistons, race springs, short-stroke crank) is capped
     by its pistons at about 10,100 rpm (27 m/s at 80.0 mm);
   - held past the limit, the pistons scuff and seize like `rods_tire_and_break`; within
     the limit, an hour does nothing;
   - the scuff wear survives a snapshot round trip (as the other wear does).
6. **Measure and update the notes**:
   - re-measure built numbers the notes quote that the new limit may cap (the K24 with the
     K20R head in `src/catalogue/NOTES-reference.md`, "The K family"; the B20 with the
     B16R head; anything else quoting a built engine's limit) and correct them;
   - `src/physics/CLAUDE.md`, "Engine model": the redline line (`safe_rpm`) names the
     pistons' limit; the damage notes (wherever wear kinds are listed) name scuffing;
   - `src/catalogue/CLAUDE.md` if it describes what the "Internals" parts do;
   - `docs/backlog.md`: add the head-flow item (below);
   - delete this plan when done.

## Expected

The built K20R: about 220 kW (≈295 hp) at about 10,000 rpm, limit ~10,100 (was 262 kW at
12,250, limit 12,400). The built N16 doesn't change (it runs out of air at 7000). The built
B16R: limit ~10,400 (was 11,200).

## Not in this change: the head's flow (backlog)

`cycle.rs`'s `Valve::area` multiplies the whole effective valve area by the head's port
flow (`count = valves × flow`), not just the port's limit, so heads flow more than the
valves physically pass: the mean intake flow coefficient against the valves' head area is
~0.35–0.38 without it (real heads ~0.3–0.4), 0.49 on the factory K20R (port 1.4), 0.64 on
the built one (×1.2 race porting). Letting the port flow widen only the port's saturation
(`lift / (0.225 × d × flow)`) is the physical fix, but it takes the factory B16R from 129 to
118 kW, the K20R from 160 to 151, the K20 from 119 to 115, so every factory head's flow
would need retuning against the agreed numbers, and a re-bake. Alone it took the built
K20R only from 351 to 320 hp, still climbing at 12,000.
