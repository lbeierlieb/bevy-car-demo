# Plan: the engine's insides as a tree (crank, rods, pistons)

Status: plan, waiting for the user's review.

## What and why

Today the long block holds five flat engine shop slots: "Pistons" (compression),
"Crankshaft" (stroke), "Connecting rods" (length), "Internals" (cast or forged rods and
pistons) and "Head gasket". They don't match real parts: the pistons' material sits in
"Internals", rod length is a free choice, a part type carries only one kind of wear (so
the pistons' scuffing sits on "Internals"), and any piston fits any block of the same
oversize step (B16 pistons in a K20).

After this change (user's decisions):

- **Block → crankshaft → connecting rods → pistons**, nested. The head stays a slot of the
  long block, the head gasket a slot of the long block. The long block stays the top item
  (no new "engine" level above it).
- **No rod length choice.** Rods are made for a crank: their length follows from it so the
  piston still reaches the same deck height (rod = deck − stroke/2 − compression
  height, with deck and compression height fixed). Rods come cast or forged.
- **Pistons are made for their engine** (family and bore), in the oversizes, with
  compression low / stock / high / race and cast or forged. A stroker or destroke crank
  keeps the family's pistons; the rods take up the difference.
- **Pistons carry two kinds of wear**: knock damage and scuffing.
- Saved cars are lost (the save version is bumped; no converting, user's decision).

## The parts

All made per engine, from the catalogue's families and versions, like the heads are.

- **Engine key**: a family and a (bore, stroke) pair. Versions of one family with the
  same bore and stroke share pistons, cranks and rods (e.g. K20 and K20R if they do in
  `engines.rs`; K20 at 86 mm and K24 at 87 mm don't). Name each group by its first
  version's code ("K20 pistons", "K24 stroker crankshaft").
- **Crankshafts**: stock, stroker, short stroke (the strokes as today: ×1.07, ×0.93),
  per family and stock stroke. Mount: the block's "Crankshaft" slot offers
  `crank_mount(family, stroke)`; the crank goes on it. Wear: bearings (as now). Each
  crank offers a "Connecting rods" slot with `rods_mount(family, stroke, crank)`.
- **Connecting rods**: cast, forged (forged as today's `FORGED_RODS`), one set per crank
  (so three strokes × two materials per engine key). They go on their crank's mount.
  Wear: rod fatigue (as now). Each set offers a "Pistons" slot (no mount: pistons of any
  engine go in the slot; the bore rule below decides).
- **Pistons**: low, stock, high compression in cast and forged, race forged only (seven
  sets per engine key; forged as today's forged pistons: mass ×0.857, toughness 2,
  `FORGED_PISTON_SPEED`). Oversizes stay the item's `variant`. Wear: knock damage and
  scuffing.
- The "Internals" slot and the rod length parts go. The "Connecting rods" slot's readout
  shows the rods' length (mm) as worked out.
- Factory engines: the stock crank, stock rods and stock pistons of their key, cast. The
  factory's own bottom end (rod strength, piston toughness of turbo engines) stays in the
  block's hardware, as now: "cast" adds nothing to it, "forged" sets what forged sets.

### Rod length from the crank

In `Parts::hardware`, after the parts: `rod_length = factory rod_length + (factory stroke
− stroke) / 2`. The rods' parts carry no length effect. `Field::RodLength` goes from the
effects if nothing else uses it. A stroker gets shorter rods (higher rod pull and side
load, lower `safe_rpm` where rod pull limits), a destroke longer ones.

### Physics stays generic

`Parts::chosen` stays one choice per catalogue slot. The per-engine item definitions all
map to the slot's generic parts (`Does::EnginePart { slot, part }`): e.g. every engine's
"forged rods" is the rods slot's forged part. Slots are renumbered where "Internals" goes
(update the slot constants: `LONG_BLOCK_SLOTS`, `PISTONS`, …).

## Fitting

- **Crank to block, rods to crank**: mounts, so the existing `SlotDef::takes` does it,
  and shop windows only offer what fits.
- **Pistons to bore**: a rule beside the mounts, since their parent is the rods.
  `fitting::bores_mismatch` grows to: every piston set anywhere under a long block must
  be made for the block's engine key (family, bore) and have its oversize step. It
  searches the whole subtree (today only the block's own slots) and moves into
  `Item::fine`, so every tree read or checked (wire, save) is held to it, not only a
  shop's `finish`. The shop's wares for a piston slot offer only the block's sets in its
  oversize.
- **Changing the crank** changes the rods' mount: the old rods (with the pistons on them)
  no longer fit. The window offers a crank together with matching rods of the fitted
  rods' material (as engine mounts come with an engine, `ware_screen`), and the old
  pistons move onto the new rods (`take_over` must move them a level down: from the old
  rods into the new rods). Old crank and rods go into the trunk.
- Changing rods moves the pistons over (`take_over`, as today one level).
- Reboring keeps working: the block gets bigger, the pistons no longer match until
  oversize ones go in.

## Wear

- `PartDef::wear` becomes a list of kinds; `Item::wear` holds them one after another,
  each `cylinders` values long (the part knows its engine's cylinder count; the last
  kind's trailing zeros may still be trimmed). `items::MOST_WEAR` 12 → 24 (also the wire
  check in `catalogue/wire.rs`). `saved::Condition::put_on`/`of_parts` and
  `trade.rs` follow.
- Pistons: `Wear::Pistons` (knock) and `Wear::Scuff`. Rods: `Wear::Rods`. Crank:
  `Wear::Bearings`.
- `trade.rs`'s `wear_values` makes up wear for the part's engine's cylinder count, not
  always four (bug today: a used V8 head has worn valves on cylinders 1–4 only).

## Saving, wire, tests

- `saved.rs` `VERSION` 4 → 5; delete and rewrite `catalogue/testdata/saved`
  (`write_saved_cars`), fix `changed_cars` (cars built with long or short rods or the
  "Internals" parts get the nearest equivalent).
- Bump `PROTOCOL`.
- Factory engines don't change: every trim's fingerprint in `catalogue/fixtures.rs` must
  stay the same and the stock maps must not need a re-bake. Re-bless only the changed
  cars.
- The printers and tests that pick "Long" rods or "Internals" (the K20R and N16 builds,
  `the_k20r_head_on_the_k24_block_pays`, `the_built_k20r_is_held_by_its_pistons`, …)
  move to the new parts. Record in `src/physics/NOTES-reference.md` what the built K20R
  and N16 make now (before → after). If an agreed number fails, stop and report rather
  than weakening it.
- New tests: a stroker gets shorter rods by half the extra stroke; pistons of another
  engine or oversize anywhere under a block are refused by `Item::fine`; a crank swap at
  the engine shop ends with matching rods and the old pistons on them; pistons keep both
  kinds of wear through a save and a wire round trip; a used V8 part has wear on all
  eight cylinders.

## Notes

- `src/catalogue/CLAUDE.md` (Items, Engine shop, saving), `src/physics/CLAUDE.md`
  (Engine model: the rod length rule, the slots), `src/garage/CLAUDE.md` if the windows
  change. Mark as user's decisions: the nesting, rods matched to the crank, pistons per
  engine, both kinds of piston wear on the pistons.
- Then this plan goes; what's left open goes into `docs/backlog.md`.

## Commits (each passing `tools/dev/check.sh`)

1. Wear: a part carries several kinds of wear; `MOST_WEAR` 24; used parts worn for their
   cylinder count.
2. Engine parts made per engine and nested (crank, rods, pistons), "Internals" and rod
   lengths gone, rods' length from the crank, scuffing on the pistons; save version 5,
   `PROTOCOL` bump, fixtures.
3. Fitting: the bore rule over the whole block in `Item::fine`; the engine shop's crank
   swap with rods and pistons.
4. Notes, backlog, plan deleted.
