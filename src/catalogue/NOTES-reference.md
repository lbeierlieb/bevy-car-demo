# Reference: catalogue, owned cars and parts

Reference for the notes in `src/catalogue/CLAUDE.md`, read the section a task needs:
the tests per area, each stock car and engine family (what it is, its trims, rules,
specs and measured numbers), the server's account options, and the details behind the
notes' summaries (trading, parts with physics, the body in pieces, accounts and saving,
shop screens). Section names match the notes'.

Masses here are kerb masses (no driver). The measured times below are from before every
car carried its driver (75 kg, see "The driver" in `src/physics/CLAUDE.md`); with one the
bot is 0.3–0.4 s slower to 100 km/h and stops 0.6–2 m later, e.g. Tessel K20 7.7 s,
Aldine K24 7.9, Bothy K24 8.8 (AWD 8.4), Harlow 5.0 5.6 s and 34.7 m (top speed 310),
5.0 Automatic D 6.2 s, S 4.8, Corwin 4.7 Automatic 8.4 s and 44.6 m.

## Tests per area

- Accounts and saving: `db::tests` (all dialects through `on_another_database`, ignored,
  `CAR_SIM_TEST_DB=postgres://…|mysql://…`; tried against PostgreSQL 18 and MariaDB 11.4
  started by hand from nixpkgs in the scratchpad), `saved::tests`,
  `a_players_car_is_kept_between_sessions`; tests use `sqlite::memory:`.
- Garage park: `a_player_keeps_cars_and_parts_in_their_garage`.
- Fitting at shops: `fitting::tests`, `the_server_takes_a_car_changed_in_a_shop` (refused
  away from a paint shop), the garage test; `what_the_shops_sell_is_in_the_catalogue`.
- Tuning shops only sell: `a_tuning_shop_sells_into_the_trunk_held_or_shipped`,
  `a_car_workshop_fits_an_aftermarket_part_brought`,
  `a_part_bought_at_a_tuning_shop_is_shipped_to_a_workshop` (the server's limits),
  `what_tuning_shops_sell_is_fitted_somewhere`; the swaps bought there and fitted at a car
  workshop (`a_k20_goes_into_the_linnet_a_part_at_a_time`,
  `a_k20_goes_into_the_linnet_plate_first`, `a_k20r_goes_into_the_awd_bothy_keeping_its_gearbox`,
  `the_saloon_converts_at_the_shops_and_drives_all_four`), the rear-engine conversion with a
  subframe brought (`the_hatch_gets_its_engine_behind_the_seats`). Every chassis with
  every family it has mounts for: `fitting::tests::every_swap_drives` (a test per
  chassis; in the full run 0.5–1.5 s each, the Vireo's and Merrow's ~10 s: their bays'
  header room (0.84, 0.8) makes the K20R and K20S other than the factory's, so they bake,
  `bake_once`). Test helpers
  (`fitting::with_part`, `supercharged`, `mid_engined`, the fixtures' changed cars) fit
  at a car workshop selling everything.
- Engine shop: `an_engine_shop_works_on_long_blocks_only`,
  `a_rebored_block_takes_pistons_of_its_size`,
  `an_engine_kept_at_the_engine_shop_is_worked_on_and_swapped_in`,
  `saved::tests::the_wear_goes_onto_the_parts_it_is_in`,
  `the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs`.
- Parts with physics: `car::tests_with_parts`, `brakes::tests`,
  `a_worn_clutch_slips_and_wears_on`, `worn_synchros_grind_then_refuse_the_gear`,
  `torque_over_what_the_gearbox_takes_wears_the_gear`, `supercharger::tests`,
  `sim::blown` (`fitting::supercharged` fits one as a shop does, for tests),
  `fitting::tests::a_big_brake_needs_a_big_rim`,
  `a_roots_blower_sits_on_its_blower_manifold_under_a_cut_out`.
- Trading: `db::tests` (`wallet`, `market`), `trade::tests`,
  `a_used_parts_shop_sells_and_buys_parts`, `a_used_car_dealer_sells_worn_cars`,
  `players_trade_at_the_marketplace`;
  `every_shop_is_by_a_road` (also checks no two share a marker).
- Exhaust manifolds: `tube_headers_beat_the_cast_manifold`; ignored printers
  `turbo_layouts` and `factory_engines_on_their_manifolds` (every factory engine on each
  of its family's manifolds).
- Drivetrains made of parts: `the_hatch_is_made_all_wheel_drive_a_piece_at_a_time`,
  `the_saloon_converts_at_the_shops_and_drives_all_four`,
  `the_roadsters_prop_shaft_stays_and_the_vireo_takes_none`,
  `sim::all_wheel_drive`.
- Drive shafts: `a_workshop_mends_broken_drive_shafts`, `shaft_wear_reads_back`,
  `sim::shafts`, `factory_cars_keep_their_shafts`; ignored printers
  `shaft_torques_of_the_stock_cars` and `shaft_torques_of_a_power_build`.
- The rear-engine subframe: `the_hatch_gets_its_engine_behind_the_seats`,
  `sim::handling::the_mid_engined_hatch_pulls_away`,
  `mechanicals::tests::an_engine_at_the_rear_is_drawn_there`; `fitting::mid_engined(catalogue,
  trim)` (tests) builds one.
- The Merrow: `a_power_slide_can_be_caught` floors it on the circle in second and third
  **with traction control** (caught); without, the bot spins it (`power_slides` prints
  gears 2 and 3; `trace_power_slide` reads `SLIDE_GEAR`, `SLIDE_TC`);
  `traction_control_launches_the_roadster`; `zero_to_hundred` (ignored).
- The Vireo's lineup: `the_b16r_switches_to_its_wild_cam`,
  `the_twin_cam_head_on_the_two_litre_pays`; tests that break things with a turbo on the
  B16 use the B16R (`twin_cam_turbo`): the 8-valve head doesn't breathe enough.
- The K family and cars: `the_k20r_head_on_the_k24_block_pays`,
  `the_k_cars_reach_a_hundred_in_their_time`; `drivers_follow_the_roads` makes every fifth
  traffic car the rarest chassis.
- The Harlow: `the_harlow_is_what_the_plan_says`, `the_harlow_goes_and_stops_in_its_time`,
  `a_power_slide_can_be_caught`; `factory_cars_keep_their_shafts`.
- The D and H families: `the_pony_engines_make_their_numbers`,
  `the_factory_manifolds_are_the_blocks_headers`, `the_programmable_ecus_control_the_cams`,
  `a_factory_turbo_engine_goes_into_the_tree_whole`; ignored printer `pony_engine_curves`.
- The Corwin: `the_corwin_is_what_the_plan_says`, `the_corwin_goes_and_stops_in_its_time`,
  `street_tires_let_go_gently_and_race_tires_drop_off` (the classic compound).
- The Linnet: `the_linnet_is_what_the_plan_says`, `the_linnet_goes_and_stops_in_its_time`.
- The F series: `the_classic_v8_makes_its_numbers`,
  `the_carburettor_feeds_and_fires_the_classic_v8`,
  `a_carburettor_is_jetted_and_advanced_at_the_dyno`, `the_mixture_follows_the_circuits`,
  `the_distributor_advances_with_revs_and_vacuum`; ignored printer `classic_engine_curves`.
- The N series: `the_roadster_engine_makes_its_numbers`; ignored printer
  `roadster_engine_curves`.

## Server binary and NixOS options for accounts

`--database URL`, `--database-file F`, `--guests on|off` (off; needs a database),
`server --database URL user add|password|remove NAME | list` (password from the
terminal via rpassword, else a stdin line). NixOS: `database` (default
`sqlite:///var/lib/car-sim/car-sim.db`), `databaseFile` (credential), `guests`,
`car-sim-user` (runuser as car-sim, or root with a URL file).

## Exhaust manifolds: the built-in ones

B `b.manifold.stock` (700 mm), `b.headers.short`, `b.headers.long-tube`,
`b.manifold.turbo` (1 mount), `b.manifold.4-2-1` (850 mm, cast in pairs); R
`r.manifolds.stock`, `r.headers.long-tube`, `r.manifolds.turbo` (2),
`r.manifold.turbo-crossover` (1); K `k.manifold.stock` (650 mm), `k.headers.short`,
`k.headers.long-tube`, `k.manifold.turbo`, `k.manifold.4-2-1` (850 mm); D
`d.manifold.turbo` (350 mm, cast, 1 mount: the D23T's), `d.manifold.turbo-tubes` (600 mm,
1), `d.headers.long-tube` (900 mm); H `h.manifolds.stock` (450 mm, cast pair),
`h.headers.long-tube` (800 mm), `h.manifolds.turbo` (450 mm, 2); F `f.manifolds.stock`
(350 mm, cast pair: the F47's), `f.headers.tube` (760 mm, tubes); N `n.manifold.stock`
(650 mm: the N16's), `n.headers.short`, `n.headers.long-tube`, `n.manifold.turbo` (1).

Measured: long tubes make 5–6 % more peak power than the K's cast 4-into-1, the cast
4-2-1 between; on the 8-valve B16/B20 any header gains under 1 %.

## The Merrow

Chassis place 1: an early-90s open V10 roadster, the R80 at 0.42 m behind the front axle,
rear-wheel drive, limited slip (in its factory rear subframe), 1460 kg full (49.8 %
front), 2.44 m wheelbase, 4.45 × 1.92 m, 275/40 R17 front and 335/35 R17 rear on
9.5"/11.5" alloys, its own vented discs (`merrow.brake.front-vented`/`rear-vented`), 85 L
tank, two seats, a trunk over the rear axle, side pipes; trim `merrow.r80`, paint "Dull
navy", gearbox "6-speed heavy duty (inline)" (700 N·m, clutch 720). 0–100 in 4.7 s. ABS
stops it from 90 km/h in ~28 m (33 without).

## The Vireo's lineup

Chassis place 0, an early-90s three-door. Trims `vireo.1-6` (B16, the start car: 1.6
SOHC 8-valve), `vireo.2-0` (B20: 2.0 SOHC) and `vireo.1-6r` (B16R: 1.6 DOHC with
switching cams, on `b.manifold.4-2-1`; the B16 and B20 keep `b.manifold.stock`). Takes
no AWD parts (user's decision). Its bay is tall enough for a K (a swap; the K20R's long
tubes don't fit beside it). Saved B16Rs keep the manifold fitted (no conversion). Specs,
outputs and the B20 + B16R head build: the reference.
- Tests that break things with a turbo on the B16 use the B16R (`twin_cam_turbo`): the
  8-valve head doesn't breathe enough.
- The B20 block with the B16R head needs a programmable ECU (the B16R's runs 1.6-litre
  maps).

Chassis place 0, an early-90s three-door (4.07 m, 2.57 m wheelbase, 14" wheels, 820 kg
sprung). Trims `vireo.1-6` (B16; steel rims 185/60 R14, solid front discs, rear drums,
open differential), `vireo.2-0` (B20) and `vireo.1-6r` (B16R) with 15" alloys, 195/55 R15,
vented discs, rear discs, limited slip, roof spoiler. Its bay is 0.68 m tall (header room
0.84).
- B16: 1.6, SOHC, 8 valves (`Head::SINGLE_CAM`, flat ports, shroud 0.12), 155 N·m,
  67 kW at 4500, 6300 rpm.
- B20: 2.0, SOHC (shroud 0.10), 192 N·m, 79 kW at 4500, 6000 rpm.
- B16R: 1.6, DOHC (`Head::B_R`, sport ports, lift 0.073 of the bore), switching cams
  (`Block::high`: 212°/112° lifting 5.9 mm, out of breath past 6000, and 236°/108° × 1.8
  lift, 10.6 mm), on `b.manifold.4-2-1` (the B16 and B20 keep `b.manifold.stock`),
  171 N·m, 127 kW at 8000, 8200 rpm; its locked ECU switches at 5600.
- The B20 block with the B16R head: 212 N·m, 123 kW, long runners peak it at 6500; short
  runners + forged rods (B20 rods cap at 7300) + the B16R's manifold 133 kW at 7000;
  needs a programmable ECU (the B16R's runs 1.6-litre maps), torque near the stock
  5-speed's 200 N·m.

## The K family

`K-series four`: K20 (fixed cams), K20R (`Head::K_R`, switching cams and its head's
intake phaser, `k.manifold.4-2-1` from the factory: `preset.manifold` = 4), K24 (2.4),
K20S (the first factory supercharged engine: the K20R's block at 10.5:1, its preset the
4-2-1, the centrifugal supercharger and the large intercooler; listed last, so the
others keep their places); each with its locked ECU. Saved K20Rs keep the long tubes they have (their maps aren't
stock, so the server bakes them). The K24 with the K20R head needs a programmable ECU.
Specs and outputs: the reference. Sold: long blocks and heads at engine shops, stock ECUs and the
cast manifolds at car workshops, `k.*` at tuning shops.

`K-series four`, 115 kg: K20 (86 × 86, 9.8:1, fixed 236°/112° cams, `Head::K` (free
ports), 211 N·m, 117 kW at 6500, 6900 rpm), K20R (11.5:1, `Head::K_R` (sport ports, lift
0.109 of the bore: 9.4 mm, the wild cam 12.2), cams switched at 6000 and its head's
intake phaser (`Block::phaser`, 50°), runners 350 mm, `k.manifold.4-2-1` from the factory
(`preset.manifold` = 4), 216 N·m, 153 kW at 7500, 8600 rpm), K24 (87 × 99, 9.7:1,
244 N·m, 121 kW at 5500, 6500 rpm). The K24 with the K20R head: 259 N·m, 142 kW, rods cap
it at 7000; forged rods alone take it to 7500, where the cast pistons reach 25 m/s on the
long stroke; forged rods and pistons (8100, 27 m/s), short runners and long tubes 149 kW
at 6500 (the 2.0's head chokes 2.4 litres high up), race pistons 159 at 7000. The K20R
built for revs (`built_k20r`: forged rods and race (forged) pistons, race springs,
short-stroke crank (on its longer rods), race cams, porting, both phasers, the open intake and exhaust,
+1 mm bore, a programmable ECU; the ignored `built_k20r_peaks`): 216 N·m, 190 kW at
9000, limit 10,100 (its pistons' 27 m/s on the 80 mm stroke; rods would take 12,400).
The built N16 (`built_n16_peaks`: race (forged) pistons, stroker on its shorter forged rods,
race cams phased both ways, long runners, race porting, long tubes, free exhaust):
191 N·m, 136 kW at 7500, limit 7900. K20S (the K20R's block at 10.5:1, `k_r_block`; its preset the cast
4-2-1, the centrifugal supercharger (`CENTRIFUGAL_PART`) and the large intercooler,
520 cc/min injectors at ~80 % flat out, a knock sensor): 278 N·m, 219 kW at 8000, 8600
rpm, no knock (with the earlier port-flow heads `a_supercharged_k20r_by_compression`
printed 283, 286, 287 N·m at 11.5, 10.5 and 10.0:1).

## The D and H families

The Harlow's engines (see "The Harlow").
`D-series turbo four` (D23T, 2.3, 9.5:1) and `H-series V8` (H50, 5.0 cross-plane
`Layout::V8`, 12.0:1): twin-cam heads with intake and exhaust phasers (`Block::phaser`,
`exhaust_phaser`), so their locked ECUs phase both cams. They share one bellhousing
pattern (`H_D_BELLHOUSING`, "H/D-series"), so their engine mounts are named by family
(`items::mounts_name`), and one gearbox bolts to both: "6-speed (inline, H/D pattern)"
(`gearbox.6-speed-inline-h-d-pattern`; 3.66 … 0.65, 55 kg, 600 N·m, clutch 620). Inline,
so it fits the Merrow's "Gearbox" slot too, but bolts to neither the R80 nor a K (no
adapter plates for it), and the Merrow's gearbox not to them: a D or H drives in the Merrow
only with this gearbox (`a_d_or_h_goes_into_the_roadster_with_its_own_gearbox`).
- **The D23T is the first factory turbo**: its preset fits `turbocharger.53-mm` on the
  cast `d.manifold.turbo` (the family's first manifold, with one mount),
  `intercooler.large`, wastegate 1.0 bar. Everything factory goes through
  `Parts::hardware` of the preset (the block alone is NA): `engines::ecus` calibrates
  the stock ECU on it, `store.rs`'s stock maps and `is_factory` follow it, and
  `items::assemble` puts the turbo on the mount and the intercooler in the car
  (`a_factory_turbo_engine_goes_into_the_tree_whole`).
- **The D23T misses its torque and spool targets** (power is met): knock-limited at 9.5:1
  on 95 RON (no direct injection, user's decision: more boost makes no more torque),
  the 53 mm turbo in at 3000 rpm, a smaller one hunting (backlog). Numbers in the
  reference; `the_pony_engines_make_their_numbers` holds both, `pony_engine_curves`
  prints them. Accepted as it is (user's decision).
- The automatic for both: "10-speed automatic (inline, H/D pattern)"
  (`gearbox.10-speed-automatic-inline-h-d-pattern`): 4.70 … 0.64,
  reverse 4.87, 95 kg with its fluid, 800 N·m, `Automatic` capacity 117 (stalls the H50
  at ~2580 rpm, the D23T off boost at ~1740), multiplication 2.0, coupling 0.87, lock-up
  900 N·m, shift 0.25 s. Its clutch torque means nothing.
- Sold: long blocks and heads at engine shops; `engine.d23t`, `engine.h50`, the stock
  ECUs, the cast manifolds, both gearboxes and the D23T's turbo and intercooler at car
  workshops; `d.*`, `h.*` at tuning shops.

Targets (the facelifted sixth-generation pony car's: 2018+ figures) and what the
factory engines make on 95 RON with their locked ECUs (`pony_engine_curves`, 250 rpm
steps):

- **D23T** (`D-series turbo four`, 127 kg bare, 145 with turbo and intercooler
  (`Family::built_mass`), 0.66 × 0.62 × 0.70 m): 87.5 × 94.0, 9.5:1,
  `Head::TURBO_TWIN_CAM` (the 2-litre four's valves, racy ports, lift 0.117 of the
  bore), 240°/112° cams, phasers 40° intake and exhaust, runners 400 mm, inertia 0.14;
  `turbocharger.53-mm` on `d.manifold.turbo`, `intercooler.large`, wastegate 1.0 bar;
  redline 6500. Makes 393 N·m at 4000 (about 390 from 3500 to 4500), 233 kW at 6250
  (225 at 6000, 214 at 5500); boost 0.26 bar at 2500, 0.91 at 3000, 1.02–1.09 above.
  Targets 475 N·m at 3000 (−17 %), 230 kW at 5500 (met, but at the top), boost in by
  2500 (500 rpm late). On its own injectors at 6000 it knocks lean on 310s (λ 1.16).
  - Why (sweeps with a programmable ECU, with the earlier port-flow heads): it's
    knock-limited on boost. Its turbo (then sized for its displacement, as the 53 mm now)
    at 1.0/1.2/1.4/1.6 bar: 374/371/361/360 N·m (spark −1° → −9°); the large the same
    later; 8.5:1 at 1.4 bar 386 N·m, 230 kW; 7.5:1 at 1.4 bar 413 N·m. Tuned for better
    fuel at 1.2 bar: 98 RON 437 N·m, 101 RON 479 N·m, 104 RON 512 N·m: the target needs
    about 6 RON more knock margin, about what direct injection's charge cooling gives.
    A smaller turbo (about the 45 mm) spools in by 2500 (0.86 bar at 2500) but its boost hunts ±0.1–0.24 bar
    (torque ±40 N·m) and it overspeeds past ~5000 rpm above 1.3 bar. Cams (228°, 118°
    separation) and phaser range changed little.
- **H50** (`H-series V8`, 200 kg, 0.70 × 0.80 × 0.70 m): 93.0 × 92.7, 12.0:1,
  `Head::BIG_VALVES` (racy ports, lift 0.126 of the bore: 11.7 mm on 38 mm valves),
  244°/112°, phasers 50° intake and exhaust, runners 420 mm, inertia 0.25,
  `h.manifolds.stock`; redline 7500. Makes 549 N·m at 4500, 340 kW at 7000; targets 570 at
  4600 (−4 %), 343 at 7000 (−1 %). Not knock-limited at full load on 95.

## The F series

`F-series V8` (bellhousing `F-series`, its own): the F47 ("4.7 V8", 4.73 l, 10.0:1,
pushrods, two valves, hydraulic flat tappets: `Head::SMALL_PUSHROD`), a 60s small block
for the Corwin (see "The Corwin"), fed by a carburettor (see "ECUs").
Its cast log manifolds
(`f.manifolds.stock`) from the factory, tube headers (`f.headers.tube`) at tuning shops.
Its cam is abstract like the R80's (290° on a 134° lobe separation: see "Engine model").
Specs and outputs: the reference.

Target (a 60s small-block's net figures, about 20 % under the period's gross
ratings) and what the F47 makes on 95 RON with its own ECU (`classic_engine_curves`,
held by `the_classic_v8_makes_its_numbers`):

- **F47** (`F-series V8`, 215 kg, 0.70 × 0.66 × 0.72 m): 101.6 × 72.9 (4.73 l), 10.0:1,
  `Head::SMALL_PUSHROD` (one cam in the block, hydraulic flat tappets, 1.6:1 rockers,
  a 289's valves 0.417/0.36 of the bore lifting 0.092 of it, small sharp ports, shroud
  0.4), 290°/134° cam (abstract like the R80's: a period cam's real 270° made far too
  much torque; only a late intake closing brings the low end and top end down), runners
  510 mm, inertia 0.28, `f.manifolds.stock`; redline 5800. With its carburettor (factory
  jets and advance): 351 N·m at 3000 (298 at 1500), 135 kW at 4250 (spark 11° at 1500,
  21° at 3000, 28° from 4000); targets ~360 N·m at 3200, ~135 kW at 4800 (its power peaks
  ~500 rpm early).
  - With the earlier port-flow heads: injected (`ecu.efi-8` or any programmable ECU,
    its factory tune) +1.8 %; the hot build from parts (a 60s high-performance V8's
    place; target ~170 kW): sport cam, uprated springs, tube headers, ported heads and No. 52 jets: 358 N·m,
    165 kW at 5000, springs good to 7000 (the carburettor's rev limit stays 5800). The
    race cam is worse (151 kW: 326° on this abstract cam is too long); jets 58 at full
    load λ 0.78, ~13 % down.

## The N series

`N-series four` (bellhousing `N-series`, its own: `N_BELLHOUSING`): the N16 ("1.6 DOHC
four", 78 × 83.6, 9.4:1, fixed cams, `Head::TWIN_CAM`, no knock sensor), a small
twin-cam set along a light roadster's nose, for the Linnet (see "The Linnet").
Its cam is abstract like the F47's (256° on a 130° lobe separation: a real cam made
~160 N·m, far over the 136 the real engine makes). Manifolds as the B series' without
the 4-2-1 (`n.manifold.stock` from the factory). Specs and outputs: the reference. Sold:
the long block and head at engine shops, `engine.n16`, its ECU, injectors and cast
manifold at car workshops, `n.*` at tuning shops.
- The N gearbox takes a K-series four through `adapter-plate.k-to-n` (user's decision; `chassis::adapters`,
  9 kg like the K-to-R plate; sold where `adapter-plate.*` is: the tuning shops and the
  engine shop). Its 200 N·m stays its limit: a K20R over it wears it (user's decision).

Target (the plan's: a first-generation small roadster's 1.6 twin-cam) and what the N16
makes on 95 RON with its own ECU (`roadster_engine_curves`, held by
`the_roadster_engine_makes_its_numbers`):

- **N16** (`N-series four`, 108 kg, 0.60 × 0.60 × 0.66 m): 78.0 × 83.6 (1.6 l), 9.4:1,
  `Head::TWIN_CAM` (pent roof ports), 256°/130° cam (abstract: 236°/112° made 162 N·m
  and 90 kW; the wide separation's late intake closing brings the middle down), runners
  400 mm, inertia 0.11, `n.manifold.stock` (650 mm); redline 7200; injectors 188 cc/min.
  Makes 137 N·m at 5000 (110 at 1500), 87 kW at 6500–6750; targets ~136 N·m at 5500,
  ~85 kW at 6500.

## The K cars

Chassis places 2–4, all front-drive with transverse bays sized for a K, its gearbox and
the K20R's 960 mm long tubes (bay 0.85–0.9 m long, header room 1.2: no factory offering
capped):
- **Tessel** (tall one-box three-door; `tessel.2-0` K20, `tessel.2-0r` K20R), **Aldine**
  (four-door saloon with a boot: "Boot lid", "Boot spoiler"; `aldine.2-0` K20,
  `aldine.2-4` K24), **Bothy** (tall box, four doors, a "Tailgate" (one part, a dark seam
  at the belt), tall load space; `bothy.2-4` K24, `bothy.2-4-awd` with a reactive centre
  coupling, its AWD rear subframe, rear drive shafts and prop shaft; floor tunnel
  `Tunnel::Factory`). Specs, masses and measured times: the reference.
- Layouts (`catalogue/items.rs`'s `layout`) say lid, spoiler, rear bench and
  `rear_doors` (slots "Left/Right rear door", part `<chassis>.rear-door`; slot needs found
  by name). Brakes are `scaled_brakes` of the hatch's. They don't power-slide (front
  drive).
- Traffic weights (`Chassis::traffic`): Vireo 3.0, Aldine 2.0, Bothy 1.6, Harlow 1.0,
  Tessel 0.8, Linnet 0.5, Corwin 0.3, Merrow 0.15 (~1 in 62), Skerry 0.

- **Tessel**: tall one-box three-door, 4.15 m, 2.57 m wheelbase, 50 L. `tessel.2-0` (K20,
  K 5-speed, 4.29, open, 195/60 R15, vented front, rear drums) 1194 kg full, 62 % front;
  `tessel.2-0r` (K20R, K 6-speed close-ratio, 4.76, limited slip, 205/45 R17,
  `front-vented-large`, rear discs, roof spoiler) 1208 kg. Paint Off-white.
- **Aldine**: four-door saloon, 4.80 m, 2.74 m, 65 L, a boot ("Boot lid", "Boot
  spoiler"), rear doors. `aldine.2-0` (K20, 205/60 R16), `aldine.2-4` (K24, 215/50 R17),
  both K 5-speed long, 4.44, open, vented front, rear discs; ~1360 kg, 62 % front. Paint
  Slate.
- **Bothy**: tall box, 4.30 × 1.82 × 1.79 m, 2.575 m, 60 L, four doors, a "Tailgate" (one
  part, a dark seam at the belt), tall load space (ceiling 1.5 m). `bothy.2-4` (K24, K
  5-speed short, 4.76, open, 215/70 R16 steel, vented front, rear drums) 1562 kg, 60 %
  front; `bothy.2-4-awd`: K 5-speed AWD, reactive centre coupling,
  `bothy.rear-subframe.awd` (open differential), `bothy.rear-drive-shafts`,
  `bothy.prop-shaft`; 1630 kg. Floor tunnel (`Tunnel::Factory`). Paint Khaki.
- Brakes are `scaled_brakes` of the hatch's (× 1.28, 1.55, 1.9; front rims from
  15/15/16"): `front-vented`, `front-vented-large`, `front-big`, `rear-drum`, `rear-disc`.
- Measured: 0–100 Tessel 2.0 7.3 s, 2.0R 6.2, Aldine 2.0 7.4, 2.4 7.5 (the K24 reaches 100
  just in second; a 4.25 final drive didn't help), Bothy 8.4 (AWD 8.1); top speeds 223,
  244, 222, 226, 187 km/h. The Bothy's load transfer is 63 % front on 61 % weight (a
  stiffer rear bar made the brake test lock its rear on track tires).

## The Harlow

Chassis place 5: a modern long-bonnet fastback 2+2 (shaped like the sixth-generation
pony car), class "Coupé", rear-wheel drive
through "6-speed (inline, H/D pattern)" (on the shell's "Gearbox" slot), floor tunnel
`Tunnel::Factory`, the differential in its factory rear subframe. Trims `harlow.2-3t`
(D23T, 3.31, open, 235/55 R17, vented front, solid rear discs) and `harlow.5-0` (H50,
3.55, limited slip, 255/40 R19 / 275/40 R19, `front-vented-large` four-piston, vented
rear). Its own brakes (`coupe_brakes` in `catalogue/items.rs`, not `scaled_brakes`:
those are 83 % front, too much for a 52 % front car); the big six-piston kit at tuning
shops. Struts in front, wishbones at the rear (`linkages`). "Boot lid", "Boot
spoiler", rear bench, two doors. Specs and measured numbers: the reference.
- **Automatic trims** `harlow.2-3t-auto` and `harlow.5-0-auto` ("Harlow 2.3T
  Automatic", "… 5.0 Automatic"; `TrimSpec::id` sets the id where it isn't the name's
  slug): the manual trims with `items::HARLOW_AUTOMATIC` and a 3.15 final drive, 40 kg
  heavier by the gearbox. Listed after the manuals, so `trim_of` (a chassis' engine's
  stock car) stays the manual. Half the traffic Harlows sound like automatics
  (`traffic::powertrain::Powertrain::automatic`, by a bit of the driver's seed; user's
  decision). Tests: `sim::automatic` (see "Cars" for the gearbox).
- Accepted as they are (user's decisions): the 5.0 is ~70 kg lighter than the real one
  (1618 kg; the trims differ only in engine, wheels and brakes, no per-trim mass), and
  the test bot's 0–100 km/h times are ~1 s slower than the real cars'.
- **Its body has a waist** (doors 6 cm in from the arches): `Body::plan`, a half-width
  outline that `half_width` follows instead of the nose/tail taper (empty on every other
  car). Its outlines (deck, cabin, plan, tumblehome) are in one block in `harlow()`;
  a new model changes only them.
- Bay: front, longitudinal, 1.05 m wide (the H50's 0.80 with room for its long tubes:
  header room 1.0, the D's 900 mm and the H's 800 mm uncapped).
- Tests: `the_harlow_is_what_the_plan_says`, `the_harlow_goes_and_stops_in_its_time`,
  `a_power_slide_can_be_caught` (the 5.0 with traction control; without, the bot spins
  it in second).

Chassis place 5: 4.78 × 1.92 m, 2.72 m wheelbase, track 1.58 / 1.65, 816.6 kg bare shell
(without seats and the 238.4 kg of factory parts on it: subframes, mounts and shafts 93, panels, suspension, exhaust, cooling and ECU 145.4; centre 1.36 m behind the front axle, CG 0.50 m up), 61 L tank under the
rear bench, drag area 0.75 (Cd ~0.35 × 2.2 m²), rear downforce area 0.04 (the lid's
lip), ride 1.4 / 1.55 Hz, bars 24–32 mm (28) front at 220 N·m/° per 20 mm, 16–24 (20)
rear at 300, camber −0.8 / −1.0, pressures 2.4 / 2.2, room 275 mm front (0.72 m),
295 rear (0.73 m), rims from 17". Bay: front, longitudinal, 0.95 × 1.05 × 0.76 m, engine
0.30 m and gearbox 1.05 m behind the front axle, header room 1.0. Paint "Oxide red".
Eye [2.75, 1.07, 0.37]. Hold: the boot (0.6 × 1.3 m, 0.5 m tall) behind the rear bench,
the bench's and passenger seat's places.

- Brakes (`coupe_brakes`): front vented 2000 N·m (17"), large vented four-piston 2300
  (18"), big six-piston kit 2700 (19"); rear disc 900, vented 1100: ~69 % front.
- Measured (full tank): 2.3T 1540 kg, 52.3 % front; 5.0 1618 kg, 53.4 % (targets ~1530
  and ~1690: the V8 trim is only the engine, 19s and brakes heavier). Roll 2.9°/g, load
  moved 56 % front (`roll_stiffness`).
- 0–100 (`time_to_hundred`, the bot's automatic and traction control): 2.3T 6.6 s, 5.0
  5.6 s (targets ~5.5 and ~4.5: the launch bogs the four off boost to ~1100 rpm for a
  second; both shift into third at ~96 km/h). 100–0 with ABS, warm tires: 35.4 m and
  34.1 m. Top speed (`top_speed`, still gaining at full throttle; generous by ~3 % against
  the K cars' earlier figures, no limiter): 252 and 313 km/h.
- Power slides with traction control (`power_slides`): the 5.0 in second deepest 5.9°,
  third 6.3°, caught; without, spun in second, 38° in third. The 2.3T stalls pulling
  away in second (the bot), so it shows nothing there.
- Shafts floored (`shaft_torques_of_the_stock_cars`): rear 2676 N·m, prop 1507 (5.0, no
  traction control).

## The Corwin

Chassis place 6: a sixties long-bonnet fastback 2+2 (shaped like the first-generation
pony car's 1965–66 fastback), class "Coupé", the F47 along the nose (its carburettor:
see "ECUs"), rear-wheel drive through the shell's "Gearbox" slot, floor tunnel
`Tunnel::Factory`, a limited slip in its factory rear subframe. Trims `corwin.4-7` ("4.7":
"4-speed (inline, F pattern)", 3.00) and `corwin.4-7-auto` ("4.7 Automatic":
`items::CORWIN_AUTOMATIC`, "3-speed automatic (inline, F pattern)", 2.80, 25 kg heavier),
both 205/70 R14 on steel rims, the "Classic" compound (`tire::CLASSIC`), "Front disc
brake" and "Rear drum brake" (`classic_brakes` in `catalogue/items.rs`; a four-piston
kit and a rear disc conversion at tuning shops, both needing 15" rims). "Boot lid",
"Boot spoiler", rear bench, two doors. No rear anti-roll bar: its rear bars' sizes start
with 0 mm, "None" (`RollBars::label`), the factory's. Specs and measured numbers: the
reference.
- The F series' gearboxes (their own `F_BELLHOUSING`): the four-speed (2.78 … 1.00,
  45 kg, 500 N·m, clutch 450) and the three-speed automatic (2.46, 1.46, 1.00, reverse
  2.20, 70 kg, `Automatic` capacity 121 (stalls the F47 at ~2200 rpm), multiplication
  2.1, coupling 0.85, no lock-up (`lockup` 0), shift 0.45 s). Inline, so the Merrow's and
  the Harlow's "Gearbox" slots take them too, but they bolt to nothing else.
- Its rear: a live axle on leaf springs (`Linkage::LiveAxle`; see "Cars").
- Traffic weight 0.3; half its traffic cars sound like automatics (as the Harlow's).
- Tests: `the_corwin_is_what_the_plan_says`, `the_corwin_goes_and_stops_in_its_time`.

Chassis place 6: 4.61 × 1.73 m, 2.74 m wheelbase, track 1.43 / 1.43, 547 kg bare shell
(without seats and the 238 kg of factory parts on it, centre 1.21 m behind the front axle, CG 0.52 m up), 61 L tank in the
boot's floor (3.15 m behind the nose, 0.45 up), drag area 0.95 (Cd ~0.48 × 2.0 m²), no
downforce, ride 1.15 / 1.25 Hz, damping 0.25, front bars 18–26 mm (20) at 550 N·m/° per
20 mm, rear none (sizes 0, 16, 18, 20 at 250), camber −0.3 / 0, pressures 2.5 / 2.2,
lock 30° (0.52), hubs 13 / 32 kg (the front without its 3 kg knuckles, the rear the axle's beam and differential), room 225 mm
(0.67 m) front, 235 (0.68 m) rear, rims from 14". Bay: front, longitudinal,
0.85 × 0.95 × 0.78 m, engine 0.25 m and gearbox 0.95 m behind the front axle, header room
0.9 (the tube headers' 760 mm uncapped). Paint "Faded olive". Eye [2.8, 1.04, 0.36].
Hold: the boot behind the rear bench, the bench's and passenger seat's places.

- Brakes (`classic_brakes`): front disc 1300 N·m (14"), big four-piston kit 1900 (15");
  rear drum 560, disc conversion 650 (15").
- Measured (full tank): 4.7 1334 kg, 56.1 % front; Automatic 1359 kg, 56.3 % (targets
  ~1330 and ~1360, ~56 %).
- 0–100 (`time_to_hundred`, the bot's automatic and traction control): 4.7 7.3 s,
  Automatic 8.1 s (targets ~8 and ~9: quicker than period road tests on bias-plies).
  100–0 with ABS, warm tires: 42.1 m and 42.6 m (target ~42). Top speed 212 km/h both
  (the four-speed is drag-limited short of its 5800 rpm in fourth).
- Shafts floored (`shaft_torques_of_the_stock_cars`): rear 1477 N·m, prop 985 (4.7, no
  traction control); clutch dumps 1877 / 1251 (the stock 1900 / 1250 shafts just hold).
  Held in first without traction control, the automatic's loose converter keeps its
  tires lit and the unsteered test car spins round.

## The Linnet

Chassis place 8: a small, light open two-seater of the late eighties (shaped like the
first-generation small Japanese roadster, under a made-up name; name, engine family and
closed pop-ups the user's decisions), class "Roadster", the N16 set back along the nose
(bay "front-mid, longitudinal", 0.9 m wide so the N's long tubes fit uncapped), rear-wheel
drive through "5-speed (inline, N pattern)" (`gearbox.5-speed-inline-n-pattern`; 3.136 …
0.814, 30 kg, 200 N·m; inline, so the other rear-drive shells take it too, but it bolts
only to the N series) on the shell's "Gearbox" slot, floor tunnel `Tunnel::Factory`, an
open differential in its factory rear subframe. Trim `linnet.1-6` ("1.6": 4.30 final
drive, 185/60 R14 on alloys). Its own brakes (`small_roadster_brakes`: vented front,
solid rear discs, a four-piston front kit at tuning shops; the rear held light so the
track springs and race tires don't lock it). Layout as the Merrow's (two seats, "Boot
lid", no rear bench). Double wishbones all round. Traffic weight 0.5. Specs and measured
numbers: the reference.
- Always open: the soft top folded behind the seats is part of the model; no hard top,
  no top up.
- **The pop-up lamps are drawn closed** (user's decision; working ones in the backlog):
  the head lights at night shine from the bumper's parking lamps (the model's only
  `Lamp` faces in front; the side marker is glass so it doesn't pull their centres back).
- Factory pressures 2.25 / 2.1 (what `factory_pressures_suit_the_tires` wants, not the
  real car's 1.8).
- A K swap (the user's): `linnet.engine-mounts.k-series`, `engine.k20` and
  `adapter-plate.k-to-n` bought at a tuning shop (shipped to a car workshop), which fits
  them with the N16 off in any order (the K's transverse gearbox stays out, the trunk or
  held); the N16's ECU stays (locked to its maps), the K's own is sold at car workshops. Tests `a_k20_goes_into_the_linnet_a_part_at_a_time`,
  `a_k20_goes_into_the_linnet_plate_first`.
- Tests: `the_linnet_is_what_the_plan_says`, `the_linnet_goes_and_stops_in_its_time`.

Chassis place 8: 3.95 × 1.675 m, 2.265 m wheelbase, track 1.41 / 1.43, 382 kg bare shell
(without seats and the 233 kg of factory parts on it, centre 1.15 m behind the front axle, CG 0.45 m up), 45 L tank behind the
seats (2.05 m behind the front axle, 0.4 up), drag area 0.8 (Cd ~0.47 top down × 1.7 m²),
no downforce, ride 1.45 / 1.55 Hz, damping 0.3, front bars 16–24 mm (19) at 300 N·m/° per
20 mm, rear 0–17 (11) at 250, camber −0.8 / −1.2, pressures 2.25 / 2.1, lock 0.58, hubs
13 / 14 kg, room 215 mm (0.62 m) both ends, rims from 14". Bay: front-mid, longitudinal,
0.8 × 0.9 × 0.7 m, engine 0.25 m and gearbox 0.85 m behind the front axle, header room
0.96. Paint "Dove grey". Eye [2.4, 0.98, 0.33]. Hold: the boot behind the tank, the
passenger seat's place.

- Brakes (`small_roadster_brakes`): front vented 1050 N·m (14"), big four-piston kit 1400
  (15"); rear disc 400 (480 locked a rear wheel on track springs and race tires,
  `brakes_without_rear_lock_or_spinning`).
- Measured (full tank): 955 kg, 52.3 % front (targets ~955, ~52).
- 0–100 (`time_to_hundred`) 8.1 s (the maker's 8.6; road tests ~9), 100–0 with ABS, warm
  tires 34.8 m (today's street tires), top speed 194 km/h (~195).
- Shafts (`shaft_torques_of_the_stock_cars`): floored rear 899 N·m, prop 418; clutch dumps
  1348 / 627 (stock 1400 / 700 hold).

## The Skerry

Chassis place 7: a single-seat formula car (F3-sized, user's decision; made up, no real
car), class "Formula", to show aerodynamics (Gerach's roads left as they are). Trim
`skerry.2-0`: the K20R behind the driver (bay "middle, longitudinal", width 0.92 so
the long tubes fit: no bake), "K 6-speed close-ratio (transaxle)" (an H-pattern box with synchros, renamed from
"sequential", user's decision; it keeps the id `gearbox.k-6-speed-sequential-transaxle`
as saved cars have it, `items.rs`) on the shell's "Gearbox" slot with a limited slip in it, 235/40 R13 / 295/45 R13 on the race compound,
its own brakes (`formula_brakes`). Never in traffic, no hold (nothing carried). A quick
rack: 240° lock to lock (`wheel_range`, the road cars 540°; user's decision) for its
21.8° (`max_steer` 0.38), 5.5:1.
Trim `skerry.2-0s` ("2.0S", user's decision): the same with the supercharged K20S (see
"The K family") on the dog box (`items::SKERRY_DOG_BOX`), 16 kg heavier (the
supercharger and intercooler in `Family::built_mass`).
- **Layout** (`Layout::formula`): body slots Nose (front bumper's panel) with the
  Front wing on it (the lip's), Engine cover (bonnet's), Left/Right mirror, Rear wing
  (rear spoiler's) and Diffuser on the shell; the sidepods are the shell's; one seat;
  no fenders, doors, lid, skirts, rear bumper, flares or kits. Parts in `formula_body`:
  both wings are `Aero::wing` with the angle knob, a "Low-drag rear wing" at tuning
  shops, the diffuser carries the floor's ground effect. Only the stock springs, with
  a "Ride height" knob (−20..+30 mm).
- **The dog box** "K 6-speed dog (transaxle)" (`gearbox.k-6-speed-dog-transaxle`; see
  "Cars", dog boxes): the close-ratio box's ratios, 400 N·m, clutch 420, 0.05 s shifts, at car
  workshops and tuning shops (user's decision), so the 2.0 takes it too (only the
  Skerry's bay takes a transaxle).
- **The transaxle** (`GearboxKind::Transaxle`): its differential in it, the factory
  rear subframe has only a "Rear drive shafts" slot (`rear_defs`), rear shafts made
  without a tunnel (`shaft_defs`); `items::driveline` needs them ("Nothing drives the
  wheels").
- **Open wheels** (`Body::open_wheels`, on the wire): the tests that want the body
  over the wheels, doors, a lid or a driver on the left take it into account; the
  filler is on the tub over the tank (`gas::filler`), the radiators and battery in the
  sidepods, the exhaust over the floor to the gearbox's end, the transaxle's shafts
  drawn (`mechanicals.rs`). Its body's roll inertia is a box as wide as the track
  (`CarSetup::new`): as wide as the tub it shook itself up standing still.
- `Body::floor` 0.1: lower, the collision box (out to the wheels) met the road as the
  car rolled and pumped energy into it (5 cm bounced it off the ground).
- No head lamps: no head lights at night.
- The rear wing's angle is `CarBuild::wing` (`assemble` sets the knob from it), so the
  trim sets it to the knob's default; the front wing's lives only in the tree.
- Tests: `sim::aero` (its weight on the air, more grip the faster, wings against top
  speed, braking from 200, the floor clear at top speed); numbers in the reference.

Chassis place 7: 658 kg with the driver and a full 40 L tank (40 % front), 2.75 m
wheelbase, 4.2 × 0.92 m body (track 1.56 / 1.50), 235/40 R13 on 8.5" and 295/45 R13 on
10.5" on the race compound, K20R, "K 6-speed close-ratio (transaxle)" (2.69 … 1.00, 38
kg, 320 N·m, shifts 0.08 s), final drive 3.6, ride 3.2 / 3.6 Hz, damping 0.5.
- Aero at the factory wing angle (6°): downforce area 1.17 front / 1.65 rear m² (42 %
  front; the diffuser 0.28 / 0.58 with 4 %/cm ground effect), drag area 0.90 m²; its
  downforce equals its weight at ~222 km/h.
- Measured (`sim::aero`, `formula_car_numbers` prints them): holds 1.8 g at 60 km/h,
  2.2 at 100, 2.6 at 140, 2.85 at 180; 0–100 in 3.3 s; 100–0 in 19 m, 200–0 in 65 m;
  top speed 241 km/h with the wings flat (0°, 2.5 g at 180), 234 at 6°, 209 at 16°
  (3.1 g); 4.3 cm lower at 225 km/h, the floor clear.
- The 2.0S (`skerry.2-0s`: K20S, "K 6-speed dog (transaxle)": 2.69 … 1.00, 38 kg,
  400 N·m, clutch 420, shifts 0.05 s): 674 kg; 0–100 in 2.7 s; top speed 266 km/h at 6°
  (about where sixth runs out at the redline, at its peak power: the 3.6 suits it), 281
  flat, 238 at 16°; 2.8 g at 180, 3.2 at 220; 100–0 in 19 m, 200–0 in 66 m
  (`the_supercharged_formula_car_is_faster_on_top`). A minute flat out through the gears
  and on at top speed: no knock, no wear, the clutch and gears next to nothing
  (`the_supercharged_formula_car_holds_flat_out`). Through the gears
  (`supercharged_cars_through_the_gears`): 100/150/200 km/h in 2.7/4.6/7.8 s with the
  automatic clutch, 256 km/h after 25 s; the 2.0 with the centrifugal fitted at a shop
  (11.5:1, no intercooler, its own ECU) 3.0/5.1/9.5 s, its engine 0.006 worn in 25 s.
- Roll 0.56 °/g (`factory_cars_roll_like_real_ones` gives open wheels 0.3–1.5).

## Drive shafts: stock ratings

`stock_shafts`: Vireo 1400, Merrow rear 2600 / prop 1700, Skerry 2000 (the fallback), Tessel 1850, Aldine 1800,
Bothy 2100 (rear as the front, prop half), Harlow rear 3200 / prop 1800, Corwin rear 1900 /
prop 1250, Linnet rear 1400 / prop 700 (both a clutch dump's), the others each ~1.2× the
most a factory car of the chassis passes floored.

## The rear-engine subframe

Tessel 2.0R converted: 1217 kg, 47.8 % front, 0–100 5.9 s.

## Trading (`trade.rs`, `net/trading.rs`, `dealers.rs`)

- **Wallet**: `START_MONEY` 5 000 €, cents everywhere (`euros` formats "5 000 €");
  `accounts.money` (a test checks the column default equals the constant) →
  `Peer::money` (guests and servers without a database: the start amount, for the
  session). Money changes only on the server: `Peer::pay(delta, accounts, catalogue)`
  adds it and, with an account, sends `Job::Pay` (`Store::pay`: `add_money` `WHERE money
  + ? >= 0` and the belongings in one transaction); `Peer::paid` when the database did it
  already. The memory's wallet is a lower bound: the lock refresh also reads wallets
  (`Answer::Balances`), taken only if the server didn't change that wallet since asking
  (`money_changes`, `Server::asked_money`). Shown in the central menu and every
  `shop_window` (`Shops::money`).
- **Used parts shops** (kind `used`): `trade::used_parts` makes up `USED_PARTS` (12)
  wares from the `sells` lines every `STOCK_PERIOD` (30 min; seeded by shop name, period
  and a per-server number, `net::trading::Stocks`), worn at random (`wear_out`), sold at
  `selling_price` (half of `worn_value`, at least 5 €); anything brought bought at
  `buying_price` (15 %, at least 1 €) and gone. While catalogue prices are 0, `new_value`
  is a guess per `Kind` (×2.5 for tuning ids) — so free new parts sold here make money.
- **Used car dealers** (kind `usedcars`): `used_cars` (`USED_CARS` 4 of the sold trims,
  any paint, `wear_by_mileage` 25–240k km), `car_price` (40 % of worn value, less up to
  45 % by mileage, in fifties), `Trade::BuyCar { trade_in }` (`stash::bought`,
  `spec_of_trim`), trade-in at `trade_in_price` (15 % of car and trunk).
- **Marketplace** (kind `market`; needs a database): table `offers`; `Store::offer` (at
  most `MOST_OFFERS` 20 each, saved with the seller's belongings in one transaction),
  `offers` (newest 300), `withdraw` (into the seller's garage), `buy_offer` (one
  transaction: the offer must still be there at that price, `DELETE`'s row count decides
  between two buyers, buyer debited (not a guest), seller credited). Answers in the
  `market` system (`trading::answered`); `Peer::market_waiting` stops `save_all`
  overwriting what the database did meanwhile, and a player leaving waits (`flush`).
  Guests buy, never offer.
- Protocol: `ToServer::Trade(Trade)` (`Look`, `BuyPart`, `Sell`, `BuyCar`, `Offer`,
  `Withdraw`, `BuyOffer`), `ToClient::Stock`, `ToClient::Market`.
- Game (`dealers.rs`, `DealersPlugin`): window-only shops (no scenes); a price slider over
  `trade::price_steps` (1 € to 1 000 000 €); `dealers::inspect` (every part with its
  wear) for used cars, offers and garage cars. Screens are `trunk::Screen::Deal` on
  `AtShop::stash`; a window asks `Look` again every second until something came.
  `every_shop_is_by_a_road` also checks no two share a marker.

## Parts with physics: details

- **Aero**: `Does::Body(Aero)` (drag, downforce front/rear at the design ride height,
  `ground`: share more per cm nearer the ground; a `wing` scales by its angle knob,
  `Aero::at`, numbers at `WING_REFERENCE` 10°, no lift at −4°); a missing piece adds
  `Panel::missing_drag` (mirrors take drag away); `CarSetup::downforce(lowered)` per axle
  from the axles' mean travel (`GROUND_LEAST`..`GROUND_MOST`), so ride height and pitch
  matter. "Rear wing" (`vireo.wing`, "Wing angle" 0–16°, `Dress::wing`).
- **Ride height**: sport and track springs' knob "Ride height" (mm, sport −40..0 from
  −25, track −70..+10 from −40), `CarBuild::ride_height`/`wing`, `AxleSetup::lowered`
  shortens the spring's rest length (`spring_rest_length`). Set at alignment shops.
- **Brakes** (`physics/brakes.rs`): `Does::Brake(Brake)` (torque per wheel floored,
  smallest rim, heat capacity, cooling, fade temperature, pad life in MJ); `BrakeState`
  per corner (temperature, pad wear, the pads' torque) in the `Corner` snapshot, heated by
  torque × ω, `grip` fades over `fade` (to `FADED` 0.45 of it, `FADE_SPAN` 200 K over) and falls with worn pads
  (past `WEARING` 0.8, `THROUGH` worn through). A "Big front brake kit" needs bigger rims
  (`fitting::finish` checks each corner). Brake parts aren't kept apart front/rear.
- **Clutch and gearbox** (`drivetrain.rs`): `clutch_wear` (by slipping work,
  `CLUTCH_LIFE` J per N·m; `clutch_grip` from 0.6 on), `Gearbox::torque` (5-speed 200,
  6-speed 360 N·m; more wears the gear in, `OVERLOAD_WEAR`), `gear_wear` per forward gear
  (synchro work ½·`SYNCHRO_INERTIA`·Δω²; `synchro_reach` shrinks from 0.5 to `SYNC_RPM`
  worn out: refused gears grind (`grind` 0.3 s with the automatic clutch) and stay out;
  double-clutching gets them in). `Condition` has `pads`, `clutch`, `gears`; `Car::place`
  keeps them, `rebuilt` for the same parts.
- **Superchargers** (`physics/engine/supercharger.rs`): `EngineHardware::supercharger`
  (Roots' displacement per rotor turn and leak area, or a centrifugal `Compressor`; ratio;
  belt drag; bypass `Diverter`), `Effect::Supercharger(SuperchargerKit)` (scaled like a
  turbo kit), slots `catalogue::SUPERCHARGER_SLOT` "Supercharger" (`CENTRIFUGAL`; ids stay
  `turbocharger.*`) and `ROOTS_BLOWER` "Roots blower" (`ROOTS`, on its family's blower
  manifold: see "Superchargers" in the notes). A kit is for a 2-litre engine: a Roots
  blower's displacement and leak go with the engine's size, a centrifugal one's impeller
  with its root and the gearing with one over that (`SuperchargerKit::fit`: the same tip
  speed, so about the same boost, on any engine, 0.35–0.45 bar at 85 % of the redline
  on the 1.6, the 5-litre V8 and the V10; never the same gearing for every size, the V8
  got 1.7 bar and holed its pistons in a second). The charge follows the blower's outlet
  temperature (`CHARGE_LAG`), or through an intercooler (`EngineHardware::intercooler`,
  the "Intercooler" slot, `Needs::Compressor`: a kit comes without one (an intercooler
  with nothing to cool is dropped in `Parts::hardware`), the large one
  takes ~60 K off the centrifugal's charge on the B16 at 6500 rpm for ~0.07 bar of drop,
  +18 % torque, `an_intercooler_cools_a_superchargers_charge`) its effectiveness with
  the turbo's heat soak (`INTERCOOLER_LAG`) and its drop on the blower's outlet; `Engine::torque` takes the drive torque off
  (`blower_torque`). Not in the fingerprint (no bake); `Ecu::calibrated` reaches 300 kPa
  with any forced induction (`expected_charge`). Whine in the engine sound
  (`EngineCharacter::whine`, `WHINE*`).

## The body in pieces (`body.rs`, `mechanicals.rs`)

- The body is drawn from its model (`body/model.rs`, see "Car models") with a `Dress`
  (the shell's colour and each fitted body part's, `items::dress` from the tree: the
  first of a pair of slots is the left one; `Side::Middle` for single ones): each of the
  model's pieces is drawn if its part is fitted (mounted ones with what they're on), in
  its paint. Until the game has the model, no body is drawn (user's decision).
- The model's pieces are hollow (inner faces in the bay's or the cabin's colours, glass
  single-sided), so a missing piece shows what's under it.
- `mechanicals.rs` draws what's under the body from the tree as a second mesh (cached by
  `mechanicals::key`): engine from its family and layout (transverse: exhaust towards the
  bulkhead, gearbox on the left), cam cover by its head (one narrow hump over a single
  cam, a ridge over each of two; red on a reworked head), intake, filter, manifold,
  turbos, supercharger, radiator, battery, seats, dashboard, tank, exhaust line. Parts
  are drawn by what they do, never by name (`mechanicals::Engine`: the tree resolved,
  against the same engine with each slot's first part): sizes follow the stock ones'
  (throttle by its diameter, runners by their length, pipe, catalyst and silencer by
  the square root of their areas, a turbo's snail by its turbine wheel), the cam covers
  red on a head flowing more, the filter's panel red flowing more and an open cone past
  1.5×, the radiator bright when bigger, the intercooler where it cools (a turbo's or a
  supercharger's: low in front of the radiator, a formula car's in its right sidepod
  ahead of the radiator with the centrifugal's pipe through it), the blower's
  shape by `Supercharger::roots` (the centrifugal's snail low at the belt end on the
  intake side), the catalyst and silencer where the engine has them.
  `Looks::car` is the tree; `visuals` caches bodies by `Dress::key`.

## Accounts and saving (`db.rs`, `net/accounts.rs`, `saved.rs`)

- `db.rs` (native only): sqlx `Any` over SQLite (bundled), MySQL/MariaDB, PostgreSQL by
  the URL's scheme (a plain path is an SQLite file made if missing); the schema (version
  6, `BASE`) and the steps after it per
  dialect in `MIGRATIONS`, `schema_version`; `?` placeholders numbered for PostgreSQL by
  `Store::sql`. Tables: `accounts` (name, `folded` lowercase unique, argon2 PHC hash,
  empty = no password (the default user's), `money`), `active` (the instance lock:
  taken if ours, missing, older than `STALE` 30 s, or by force alone; refreshed every
  `REFRESH` 10 s; deleted on leaving), `cars` (owner, text, `place`: `driven`,
  `garage`; free text), `items` (place `garage` or `shop NAME`), `offers`,
  `tunes`, `logs` (owner, created, meta, note, the samples as a blob; see "ECU logs"). `Database` runs a `Store` on a thread of its own (current-thread tokio
  runtime, jobs in order; `db::Answer` enum sorted by `Accounts` into `answers`,
  `balances`, `market`; `flush` waits).
- Server: a player with accounts waits (`Peer::logging_in`) until the database answers,
  then `admit`: the saved car with its `Condition` given to the server's car when it
  starts (a move), else the start car (also when unreadable, logged). An account plays
  once per server, a name once (case-insensitive). Saved (`Shadow::kept`: the own car
  while one is lent) every `SAVE_EVERY` 60 s, when the player leaves, and by
  `Server::save_everyone` when the game's own server stops. The car driven is saved alone
  unless `Owned::revision` moved (then `save_belongings`, one transaction).
- `saved.rs`: one version (`VERSION`), the only one read (another is refused). `part` lines
  (tab-separated depth, slot name, def id, paint name, variant (rims/tires by label),
  `knob=value`s, `wear=…`); a definition gone or renamed drops its item, a slot renamed
  takes the part into a free one of its kind, a new required engine part or knuckle slot
  gets its factory part (a required slot saved empty, `empty=<slot>` on its part's line,
  stays empty); then `fuel`, `cargo`, `tune` and the whole
  ECU (`Ecu::to_text_whole`), read into `Ecu::blank`, checked by a wire round trip.
- Server binary: `--database URL`, `--guests on|off` (off; needs a database), `server
  --database URL user …` for accounts; NixOS options alike (all under "Server binary and
  NixOS options for accounts").
- Tests use `sqlite::memory:`; the other dialects only in ignored tests
  (`CAR_SIM_TEST_DB`).
- Playing alone: `Accounts::alone`, SQLite at `storage::data_dir()/alone.db`, user
  `default`. The start menu has `kit::password_field` (never saved).

## UI and looks details

- Game (`garage/fit.rs`, in the workshop scene): "Parts sold here" (the parts list: the
  shop's wares by group, what fits now live, what needs another part first greyed with
  "Needs …"), the car's tree as it is (every slot,
  collapsible; the shop's own slots live, the rest greyed; what the car lacks to run or
  drive marked), a slot's screen (fitted, take it off with what comes off and where it
  goes, replace with new, new from the shop, brought), the fitting dialog for a new part
  (where: a slot, both on the axle, all four, the knuckles' pair, every turbo mount;
  sizes that go with what's on the wheel and in the well; paint; what's on the old part
  moving over or all coming off with it; what stays; the bolting; "Fit it"; at tuning
  shops the tree only to look at and the dialog ending in "Where it goes" and "Buy it"); the final
  drive's ratio; tire shops: a new wheel, loose wheels taken
  apart or made of a rim brought. Every workshop shows a part's wear ("worn 40 %",
  `fit::Bench::worn`). Paint shop: "What" picks the whole car or one body part.

- Game (engine shop): the tree's Engine slot, its long block with a "Rebore" row, the internals (crank, rods
  on it, pistons on them), "Brought" (`Screen::Loose`), the rebore screen (one request of
  two works), a crank of another stroke with new rods ("Fit it with new …", two works).

- **Garage park** (shop kind `garage`; `garage/park.rs`): its window and the hall 250 m
  under the marker (a bay per car, at least 3, the car driven in the first; parts on
  shelves, `MOST_SHOWN` 120; the camera looks at the car whose row has the focus).
  `trunk.rs`: "Trunk and parts" in the window of every shop that keeps parts
  (`AtShop::stash`, a stack of `trunk::Screen`s; back pops it). The trunk can be looked
  into anywhere from the central menu ("Look in the trunk", `trunk::look_inside`, view
  only).

- Looks: `mechanicals` (`Headers`: cast logs with stubs or tubes, long ones low and far
  back, cast in pairs as a 4-2-1 (`Headers::paired`), the 10-into-1's left bank piped
  across to the right bank's turbo; a snail and compressor per filled mount, sized by
  the displacement behind it); `ExhaustSound::turbos` (twins whistle as two bands
  `TWIN_DETUNE` apart, together as loud as one).
