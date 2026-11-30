# Plan: a modern front-engine, rear-drive 2+2 coupé (sixth-generation-pony-car-like)

Asked for by the user: a car like the sixth-generation American pony car (2015–2023), with
a turbocharged 2.3 four and a 5.0 twin-cam V8. Shaped and specified like the real one, but
under made-up names (repo rule: never a real car, business or brand).

## Assumptions (to confirm with the user)

1. **Names are made up.** Placeholders: the chassis **Harlow** (class "Coupé"), the engine
   families **D-series turbo four** (version `D23T`, "2.3 turbo four") and **H-series V8**
   (version `H50`, "5.0 DOHC V8"). No pony badge, no tri-bar tail lamps, no three-slat
   grille: a nose, tail and lamps of its own (as the Merrow is "a Viper RT/10" without
   being one).
2. **The era rule is bent for this car.** The notes say cars look early-90s/2000s; this
   one is a 2015+ shape at the user's request. If the user wants the rule kept, the same
   mechanicals go under a late-90s-styled body instead (only the model script changes).
3. **The facelift (2018+) numbers are the targets**, as the stock figures the engines are
   tuned to:

   | | D23T (turbo four) | H50 (V8) |
   |---|---|---|
   | Bore × stroke | 87.5 × 94.0 mm (2.26 l) | 93.0 × 92.7 mm (5.04 l) |
   | Compression | 9.5 | 12.0 |
   | Head | DOHC 4 valves, intake and exhaust phasers | DOHC 4 valves, intake and exhaust phasers |
   | Induction | one turbo (twin-scroll in reality), intercooler, ~1.2 bar | natural |
   | Power | ~230 kW at 5500 | ~343 kW at 7000 |
   | Torque | ~475 N·m at 3000 | ~570 N·m at 4600 |
   | Redline | 6500 | 7500 |
   | Mass, box (l × w × h) | ~145 kg, ~0.66 × 0.62 × 0.70 m | ~200 kg, ~0.70 × 0.80 × 0.70 m (wide heads) |

   Targets within ~5 %, as for the other factory engines (the reference's specs lists).
4. **Chassis** (public dimensions): wheelbase 2.72 m, length 4.78 m, width 1.92 m (no
   mirrors), height 1.38 m, track 1.58 / 1.65 m, kerb mass ~1530 kg (D23T) / ~1690 kg
   (H50), ~52–53 % front, tank 61 l, longitudinal front bay (engine behind the front
   axle line as far as a V8 allows), floor tunnel `Tunnel::Factory`, rear subframe with a
   mount (the differential in it, like the Merrow's).
5. **Suspension:** struts in front (`ArmGeometry::strut`; the real double-ball-joint strut
   isn't modelled), double wishbones at the rear standing in for the real integral-link
   rear (no such linkage here).
6. **Gearbox:** one inline 6-speed manual for both (the real car's ratios, the V8's: 3.66,
   2.43, 1.69, 1.32, 1.00, 0.65; the four's trim may use a shorter first), ~55 kg, rated
   ~600 N·m. Both families share one bellhousing pattern (as the real gearbox bolts to
   both), so the four and the V8 swap into each other's car directly. The 10-speed
   automatic is left out: players have no automatic (see the backlog).
7. **Trims** (two, like the others' lineups): `harlow.2-3t` (D23T, 3.31 final drive,
   235/55 R17, open differential; the start car stays the Vireo) and `harlow.5-0` (H50,
   3.55 final drive, limited slip, 255/40 R19 front, 275/40 R19 rear, large vented discs
   front and rear). Performance-pack variants (3.73, six-piston brakes) are left for later.
8. **Physics left out** (approximations, listed in the backlog when done): direct
   injection (its extra knock margin is what lets the real four run 9.5:1 at ~1.4 bar; here
   the boost or the timing will be lower, or the knock model gets a DI factor if the
   targets can't be met), the twin-scroll's quicker spool, the V8's dual injection, the
   active exhaust valve, line lock and launch control.
9. **Traffic weight** ~1.0 (common, between the Tessel and the Bothy).
10. **Prices** 0 € like everything now.

## What has to change

### Phase 1: the engines (`src/catalogue/engines.rs`, `physics/engine/`)

- `Block` gets an exhaust phaser range (`phaser` is the intake's only; `EngineHardware`
  already has `exhaust_phasing`). Both new heads have both phasers; the ECU model of their
  stock ECUs then says `phasers` (already derived).
- **H-series V8**: `Layout::V8` (cross-plane; it exists, with its sound in `audio.rs`),
  `Head::BIG_VALVES`-like twin-cam head, short runners (~350 mm), a cast manifold per bank
  (`h_manifolds`: stock cast, long-tube headers, a turbo manifold with two mounts for the
  tuning shops, like the R80's list). Tune flow, cams and runners to the table.
- **D-series turbo four**: `Layout::Inline4`, low compression, a cast manifold with one
  turbo mount as the factory manifold (`d_manifolds`: that and a tube turbo manifold;
  no non-turbo manifold from the factory, though a header for an NA build could be sold).
- **A factory turbo** is new: no factory version has one yet (the B16T is a test
  engine). The preset picks the turbo and intercooler (`preset.chosen[TURBO]`,
  `[INTERCOOLER]`), `preset.manifold` the turbo manifold, `preset.boost` the wastegate.
  Check and fix where code assumes the factory engine is the bare block:
  - `engines::ecus` calibrates the stock ECU on `version.block`: it must use the preset's
    full hardware (`Parts::hardware` of the factory parts), or the locked ECU runs NA maps
    on a turbo engine.
  - the baked maps' fingerprint and `store.rs`'s `BAKED` must be of the same hardware the
    game builds for a factory D23T (else the game bakes at startup).
  - `Parts::is_factory`, the engine shop's "stock" labels, the trims' assembly
    (`catalogue/items.rs`: the turbo on the manifold's mount, the intercooler in the car's
    slot) and `engine.d23t` sold whole with its turbo on.
- New ECUs come by themselves (`ecu.d23t`, `ecu.h50`); a programmable ECU for 8 cylinders
  with cam control: today's `ecu.programmable-10` has none. Add `ecu.programmable-8`
  (phasers, wideband) or give the 10 phasers (user's choice; recommend the new 8).
- Empty `baked/d23t.maps` and `baked/h50.maps`, lines in `BAKED`, then
  `bake_stock_maps`. Head defs come from `with_heads`.
- Tests: `blocks_are_what_they_say`, `the_factory_manifolds_are_the_blocks_headers`,
  `springs_and_rods_are_made_for_the_redline` cover the new blocks; add an ignored print
  and a test holding both to the targets' power and torque (±5 %), and that the D23T's
  boost comes in by ~2500 rpm. Specs and measured numbers go into the catalogue's
  reference.

Commit: the two families, their manifolds and ECUs, baked maps (no car yet; tuning shops
and engine shop don't sell them until phase 3).

### Phase 2: gearbox and drivetrain (`src/catalogue/chassis.rs`, `items.rs`)

- `Gearbox` "6-speed (inline, H/D pattern)" with the shared bellhousing; both families'
  `bellhousing` set to it. Adapter plates to the R-series gearbox (and back) are an option
  for later, not in this plan.
- Factory rear subframe with a mount and a limited slip for the V8 trim (open for the
  four: the trim's `limited_slip`), rear drive shafts and prop shaft ratings in
  `stock_shafts` ~1.2 × the most each trim passes floored (`factory_cars_keep_their_shafts`
  says the numbers).
- Engine mounts for both new families come from `front_defs` once the bay takes them.

### Phase 3: the chassis and its trims

- `harlow()` in `catalogue/chassis.rs` (place 5, appended: places are on the wire and in
  saved cars): masses, wheels and `room` per axle (room for 285s at the rear), hubs,
  `ride`, bars (front-biased roll stiffness, RWD), camber, pressures, `drag_area` ~0.75
  (Cd ~0.35 × 2.2 m²), small rear downforce from the lip, `Tank`, bay sized for the V8's
  width with header room for long tubes (no factory offering capped: a test), `engines`
  both codes, `eye`, hold (boot behind the rear seats; it has a "Rear bench"), body
  outlines (from the model, phase 4; a block-out from the dimensions until then).
- `catalogue/items.rs`: `layout` ("Boot lid", "Boot spoiler", rear bench, two doors),
  brakes (`scaled_brakes`, large front discs), linkages (strut front, wishbone rear),
  `stock_shafts`, `TrimSpec`s, chassis parts (`harlow.*`), `REAR_ENGINED` no.
- Traffic weight; `assets/shops.cfg` (car workshops `harlow.*`, the showroom's trims,
  engine shops `engine.d23t`, `engine.h50`, the long blocks and heads, tuning shops the
  `d.*`/`h.*` manifolds).
- Tests that list every chassis or trim: `tires_are_sized_for_their_cars` (70 % grip),
  the brake share, the fixtures' fingerprint (`CAR_SIM_BLESS=1`, the new trims only),
  `every_built_in_chassis_has_a_model_and_every_model_a_chassis` (needs phase 4 in the
  same commit, or a block-out model first), the traffic mix.
- Handling checks: 0–100 km/h (targets ~5.5 s four, ~4.5 s V8 with good launches), top
  speed, a power slide caught with traction control and not spun by the test bot with it
  on (`a_power_slide_can_be_caught` extended), braking from 100 km/h ~35 m on street
  tires. Numbers into the reference.

### Phase 4: the body model (`tools/models/harlow.py`)

- Like the other scripts (`vireo.py`'s one loft, `aldine.py`'s boot lid as the `Hatch`):
  a long bonnet with a raised middle, fastback roof running into a short boot lid, a
  rear lip (`RearSpoiler` on the lid), haunches over the rear wheels, wide lamps of its
  own, a shark-nose front with a low grille. From public dimensions and photos (out of
  the repo); no downloaded model traced.
- `models::fingerprint("harlow")`, a line in `MODELS`, the chassis' `deck`, `cabin`,
  `width`, `nose`, `tail` sampled from the script's curves; `models_follow_their_outlines`,
  `faces_point_outwards`, under 12000 triangles. Renders sent to the user for review
  before the in-game screenshots (`CAR=5`, the `screenshots` skill).
- Mechanicals (`mechanicals.rs`): the V8's two banks and the four with its turbo and
  intercooler drawn from the tree (check how a factory turbo is drawn on a longitudinal
  four: the B16T is transverse-only in tests).

### Phase 5: sound and the rest

- `audio.rs`: the cross-plane V8 exists; check it sounds right at 7500 and that the
  four's turbo whistle and blow-off play with a factory turbo (`ExhaustSound::turbos`).
- Saved-car fixtures for the two trims (`catalogue/testdata/saved`).
- `PROTOCOL`: only if a message's encoding changes (an exhaust phaser in a wire struct
  might; `check.sh` warns).
- Notes: the trims and engines into `src/catalogue/CLAUDE.md` (a "Harlow" section like
  "The K cars"), specs into its reference, model notes into `tools/models/CLAUDE.md`,
  what's left out (assumption 8, the automatic, performance packs) into the backlog;
  this plan deleted.

## Order and size

Phases 1 → 3 are the playable car (with a block-out body until phase 4 lands, if the
model takes longer); 4 and 5 after. Each phase is one or a few commits, each passing
`check.sh`. The engines are the riskiest part (a factory turbo is the first of its kind;
the V8's targets need tuning on the cycle simulation), so they go first.
