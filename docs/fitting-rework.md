# Plan: fitting rework (every part optional, the tree in the shop, tuning shops sell)

What the user wants: swaps that can be done part by part in any order (a K20 into the
Linnet, a K20R into the Bothy 2.4 AWD), a shop window that shows the car's tree as it
is, a flat list of what the shop sells that fits, and tuning shops that only sell.

## Why swaps fail today

- Every single work must leave a complete, valid car: required slots can't be emptied
  (`Bench::work`'s `Work::Remove`), and a part that's right only once the next part is in
  (an adapter plate on the N gearbox while the N16 is still in) is refused by
  `drivetrain_misfit` in `Bench::finish`.
- A whole engine (`engine.<code>`) brings its transverse gearbox. Into a car with an inline
  gearbox on the shell (the Linnet) that's two gearboxes (`bay_problem`); into the Bothy
  AWD it replaces the AWD gearbox with a front-drive one, and the prop shaft has nothing
  to turn it (`Driveline::problem`). `take_over` never keeps the car's gearbox, since the
  assembly's slot is already full.
- The only adapter plate is K to R (`chassis::adapters`); there's none for K to N.

## Decisions (user's)

- **Every slot is optional.** A bare shell lies on the ground on its body. A subframe and
  one wheel make a car with one wheel; a rim without a tire rolls on the rim with very low
  grip. No car is refused for what it lacks. What can't exist is still refused: two
  engines, two gearboxes, a welded part coming off, one item in two places.
- **Engine state:**
  - Off when a car is put into the world afresh: joining, a new car (the start car, the
    gift, a dealer's), and coming out of a shop (the engine goes off going in).
  - R and the rescue helicopters (R, special rescue, the simulation-blew-up put-back)
    change nothing about the engine: running stays running, stalled or switched off
    stays so, blown stays blown. Today `Car::place` builds a fresh car, which runs.
  - An event's round start: running (started as `Drivetrain::start` does; a blown engine
    or one that can't run stays dead).
  - The quick start then needs I (ignition) beside E/W for driving off.
- **K to N adapter plate**: added (`adapter-plate.k-to-n`). The N gearbox's 200 N·m is
  its limit: the K20R over it wears it.
- **Tuning shops only sell** (car workshops fit everything, aftermarket included, and the
  rear-engine conversion); engine, tire and chassis shops stay as they are. A part bought
  goes into the trunk if it fits, else is held at the shop, or is shipped (free) to a
  parts-keeping shop the player picks.
- **The shop window**: the car's tree exactly as it is, each part with "Take off" (with
  what's on it) and "Replace with new" (the same part, if the shop sells it); and a flat
  list, by category, of what the shop sells that fits the car. Fitting asks where (left,
  right, both), whether what's on the old part moves over or comes off ("move over"
  greyed only where nothing can move; otherwise it says what stays behind), and, where
  both the old and the new part have something in a slot, which one stays (the engine's
  own gearbox or the car's).

## What a missing part does

| Missing | Then |
|---|---|
| Wheel (or its hub, or a front knuckle) | that corner has no contact; the body rests on the ground there |
| Tire on a rim | contact at the rim's radius, very low grip, very stiff, no pressure |
| Spring / damper | bump stop only / undamped |
| Brake | that corner doesn't brake |
| A subframe | nothing hangs there (mounts, engine, rear parts) |
| The engine, or any part it needs to run (head, insides, manifolds, intake, injectors, flywheel, ECU, …) | dead weight: it doesn't start, a hint says what's missing |
| Clutch, gearbox, final drive, differential, shafts, or a gearbox that doesn't bolt | the engine runs, those wheels aren't driven |
| Driver's seat | its mass is gone; the car still drives |
| Body parts | as today (drag) |

An engine runs only with every part it needs today, so engine maps and the bake don't
change: a part-built engine never needs maps.

## Steps (each its own commits, `check.sh` green, done one after another)

1. **Part masses off the chassis** (done: `car::hung_masses`). The factory front and rear subframes, engine mounts
   and other factory parts whose masses are in `Chassis` mass get their own masses, and the
   chassis' mass drops by as much, so a bare shell weighs what a shell weighs. Stock cars
   must drive exactly as before: the fixtures' fingerprint (`catalogue/fixtures.rs`) must
   not change. If it moves, that's a bug, not a re-bless.
1b. **Every other part's mass off the chassis** (done: `car::hung` walks the shell's slots
   into groups, `car::hung_at` places them). Body panels, springs, dampers, bars, flares,
   the car's engine parts, the ECU and gadgets carry their own masses; absent parts
   weigh nothing; a supercharger's intercooler stays in `built_mass`. Re-blessed (user's
   decision) only where trims differ in such parts: Vireo 2.0, 1.6R, Tessel 2.0R (+2 kg
   spoiler), Harlow 5.0 and 5.0 Automatic (−5.4 kg), and the changed car
   `vireo.1-6r.turbo` (+7.4 kg). Left for step 2: the engine's (`built_mass`) and the
   gearbox's masses, and what's in the gearbox (final drive, differential, adapter).
2. **Every slot optional, physics and rules** (done). 2a rules, engine and drivetrain
   (`Parts::fitted`, `items::engine_lacks`, `Driveline::driven`, `EngineSetup::connected`,
   `sim/missing.rs`); 2b the corners (`CarSetup::corners`, `items::corner_parts`, `Rolls`,
   `Rim::params`; a bare shell on its body); 2c what's seen, heard and said of it (hints,
   the HUD, telemetry, sound, `visuals` per corner, `mechanicals`, the shop's stand, the
   dyno's reason; see "Missing parts" in `src/catalogue/CLAUDE.md`). Traffic and lent
   cars stay complete trims. Left over, for later steps or the backlog:
   - `mechanicals` draws a gearbox, prop shaft or transaxle shafts only with an engine
     there (their places come from the engine's size): a gearbox alone in the bay isn't
     drawn. A V engine's heads are drawn with its banks whether fitted or not; other
     missing engine parts (manifolds, intake) are drawn as the family's own.
   - The dyno's screen in the room says READY for a car that can't run (the window says
     why not).
   - The shop's tire rack shows the axles' tires (`CarBuild::wheels`), not what each
     corner has.
3. **Engine states** (done): `Shadow::start` switches every player's car started off
   (`Drivetrain::stop`), `Car::in_scene` switches it off every step the player's game is
   in a shop's scene (game, prediction replays, server by real inputs only), `Car::place`
   keeps the engine's state (`Drivetrain::keep_engine_state`), `Car::rebuilt` too for the
   same engine (another is off), `Spot::start` at a round's start, `Rollers::new` starts
   it for a dyno run and `Strapped::undo` switches it off again; the quick start's I.
   PROTOCOL 164. See "Shops" (`src/garage/CLAUDE.md`).
4. **Shop rules** (done): parts came off freely already (2a); a part that leaves the
   gearbox not bolting is fitted alone too (the window warns, `fit::bolting_rows`), engine
   mounts for another family alone; `Work::Fit`'s `keep` (places of the new part's slots
   where the old one's stays; `fitting::choices` with defaults, the window's "What
   stays"); a gearbox coming on a part stays out where the car has one elsewhere or the
   engine lies along the car (`fitting::stays_out`); `adapter-plate.k-to-n`. PROTOCOL
   165. Tests `a_k20_goes_into_the_linnet_a_part_at_a_time`,
   `a_k20_goes_into_the_linnet_plate_first`,
   `a_k20r_goes_into_the_awd_bothy_keeping_its_gearbox`. For later steps:
   - `keep` covers only the new part's own slots (a level down), and applies to a fit of
     one place ("Fit it here"; pairs, axles and mounts send none).
   - The window offers a choice for every such slot the shop works on, so a K-to-K
     swap lists the manifold, intake and the rest beside the gearbox: the tree screen
     (step 5/6's dialog) may want to fold those.
   - A transverse gearbox can still be fitted on purpose onto an engine lying along the
     car (it drives nothing); the parts list (step 6) shouldn't offer it.
   - The ECU stays with the car on a whole-engine swap: the Linnet's N16 ECU (locked)
     runs the K20 on its own maps until the K's ECU goes in at a car workshop (tuning
     shops don't sell stock ECUs; step 7 makes the car workshop fit what's brought).
5. **The tree screen** (done): `fit::tree_screen` replaced the rows by group: every slot
   of the car as it is (`tree_rows`, rows `kit::branch`, ids by path), the shop's own
   live, the rest greyed; `Fitter::open`; marks by `Lacks` (no engine, the engine's
   needs, drivetrain pieces while nothing's driven, wheels, knuckles, rims, tires, the
   gearbox that doesn't bolt); a slot's screen with "Take it off" (`coming_off`) and
   "Replace with new" (`replacement`). Test
   `the_tree_shows_the_engine_and_marks_what_is_missing`. For later steps:
   - The tree is long (the Vireo: 55 rows, the engine 37th, the shell's slot order). The
     parts list (step 6) is where buying starts; the tree's empty slots say
     "empty (sold here)" where the shop has something for them, but don't list it.
   - "Replace with new" and a slot's screen still use the old flow (`Screen::Ware`, its
     `keep_rows`, `bolting_rows`, `fit_buttons`); step 6's fitting dialog should replace
     `Screen::Ware` and be reachable from both the list and a slot's screen.
   - The tree marks only what the car needs to run or drive; springs, dampers, brakes
     and seats missing just say "empty".
   - `still_a_car` still gates "Take it off" (a resolve); with every slot optional it's
     nearly always true.
6. **The parts list** (done): "Parts sold here" atop the tree screen, `fit::parts_list`
   by group (`fits_now`; greyed "Needs …" one level deep: a part the car hasn't got
   that goes in now and has a slot for it; no transverse gearbox where the engine lies
   along, `fitting::drives_nothing`); the fitting dialog `Screen::Ware(ware, from)`
   (`places`, `old_rows` with `fitting::moves_over`, folded `keep_rows`,
   `bolting_rows`), reached from the list and a slot's screen. No protocol change:
   "Take everything off it" is `Work::Remove` then `Work::Fit`. Tests
   `the_parts_list_has_what_goes_on_the_car`,
   `the_k20_for_the_linnet_needs_its_engine_mounts_first`,
   `what_moves_over_onto_a_new_manifold_and_what_comes_off`. For later steps:
   - Buying (step 7) starts at the dialog: a tuning shop's dialog would end in "Buy it"
     (into the trunk, held, shipped) instead of "Fit it"; the list's `sold` and
     `fits_now` take the shop as it is, so a list of what a tuning shop sells that fits
     needs nothing new. The car workshop fitting what's brought: the slot screen's
     "Brought" rows still fit at once (move over, no dialog); bringing them into the
     dialog means a `Supply::Trunk`/`Held` ware (`places`, `ware_item` and the list
     only know new parts and assemblies now).
   - "Replace with new" still fits at once with `choices`' defaults (not the dialog).
   - The list is worked out every frame (all the tree's slots × the catalogue); fine at
     Gerach's sizes, cache it by the car's tree if it ever shows.
   - "Needs" looks one part deep only (a turbo needs a turbo manifold, an engine its
     mounts); a part needing two (mounts, then an engine, then its gearbox) isn't
     listed.
7. **Tuning shops only sell** (done): `Work::Buy { supply, to }` (`fitting::Dest`:
   `Trunk`, `Here`, `Ship(shop)`; shipped parts come out of the bench as
   `Done::shipped` and `stash::try_work` puts them, checked as `Stash::Ship`);
   `fits_into` is false at tuning shops (`ONLY_SELLS`), their lists go by
   `fitting::lists_into`; the final drive's ratio and the rear-engine conversion are car
   workshops' only; the window's tree is to look at there, the dialog ends in "Where it
   goes" and "Buy it" (`fit::buy_rows`); car workshops' parts list has "Brought"
   (`brought_rows`) and the dialog takes `Supply::Trunk`/`Held` (`Bench::part`).
   PROTOCOL 166. Tests `a_tuning_shop_sells_into_the_trunk_held_or_shipped`,
   `a_car_workshop_fits_an_aftermarket_part_brought`,
   `a_part_bought_at_a_tuning_shop_is_shipped_to_a_workshop`,
   `what_tuning_shops_sell_is_fitted_somewhere`; the step 4 swap tests rewritten as
   bought then fitted. For step 8:
   - Tests fit at a car workshop selling `*` (`shop(ShopKind::Car, &["*"])`, the
     helpers `with_part`, `mid_engined`): a car workshop fits every `WORKSHOP` slot,
     whatever it sells; buying first (`Work::Buy`, then `Supply::Held`) only changes
     where the part lies, so step 8 needn't go through it, beyond checking that a Gerach
     shop sells what a swap needs (`what_tuning_shops_sell_is_fitted_somewhere` checks
     the other way round).
   - Engine mounts are `WORKSHOP`, a whole engine into them too, a long block alone
     `ENGINE`; adapter plates are fitted by car workshops and engine shops.
   - A swap's ECU: the car keeps its own (often locked to the old engine's maps); the
     new engine's stock ECU is sold new at car workshops (`ecu.<code>`).
   - The parts list's "Needs" looks one part deep, and a part brought goes into one
     slot only (from "Brought" no axle pair or every mount; turbos brought still go on
     all mounts from the slot's screen).
8. **The swap test** (done): `fitting::tests::every_swap_drives`, a test per chassis
   (`every_swap_into`): every factory engine (all 12 versions) of every family the
   chassis has engine mounts for, into the front bay and the engine subframe's
   (`REAR_ENGINED`), at a car workshop selling `*` (`swapped`): the engine subframe, the
   family's mounts unless fitted, the engine assembly (`choices`' defaults), the gearbox
   of a route (0: what the swap leaves with the plate it needs; then each other gearbox
   of the slot's kind that bolts, with a final drive and open differential where none
   moved over), the engine's own ECU; checked by `Bench::finish` (resolve), the
   driveline driven, the gearbox bolting, the engine running, maps (stock or
   `bake_once`) and `pulls_away` over 5 m/s, every part sold at a Gerach shop. Routes
   go on until one pulls away. Known gaps: `IMPOSSIBLE` (32 chassis, bay and family
   pairs, see "Open for the user") and `STALLS` (routes made that stall pulling away);
   the test fails if one goes or a new one appears. 83 pairs drive. For step 9:
   - `engine.k20s` (taken from the Skerry, whose gearbox is on the shell) comes without
     a gearbox: into the Vireo its K mounts first take the B and its gearbox off, so a
     transverse K gearbox, a final drive and a differential go in too (into the other
     transverse cars, on their K mounts, the car's gearbox stays).
   - The parts list offers the `IMPOSSIBLE` pairs' mounts (they fit the slot) and
     nothing says no gearbox will make that engine drive.
9. **Notes**: what's worth knowing into the topic notes (`src/catalogue/CLAUDE.md`,
   `src/garage/CLAUDE.md`, `src/physics/CLAUDE.md`, `/repo/CLAUDE.md`'s "Beginner help"),
   the user's decisions marked, open items into the backlog, this plan deleted.

Bump `PROTOCOL` in every step that changes a message's content (steps 2–4, 7 at least).

## Hard refusals (what can't exist; step 2a)

Everything else a car lacks or that doesn't go together only keeps it from running or
driving. Still refused (by `Item::fine` on the wire and in saves, by `resolve`, and by
`Bench` at shops):
- A part in a slot that doesn't take it (another kind, not made for its mount: a head or
  manifold of another family), a definition not in the catalogue, knobs, sizes or paints
  out of range (`Item::fine`, `items::engine_misfit`).
- A manifold whose turbo mounts aren't all empty or all the same turbo set alike, a turbo
  and a supercharger together (`engine_misfit`; the shops fit turbos on every mount at
  once, so it's never reached).
- Two engines or two gearboxes, a rear bench where an engine subframe has its bay
  (`items::bay_problem`).
- A part that needs another the car lacks (the Roots blower and a bonnet without a
  cut-out: `items::unmet_need`).
- An engine that doesn't fit its bay (`CarBuild::install`; engine mounts are only made
  for families that fit, so it's never reached).
- A mixed pair of front knuckles (`items::knuckle_misfit`).
- A welded part coming off (`Work::Remove`); one item in two places can't be built.

No longer refused, now only a car that doesn't run or drive: any required slot empty
(a corner's wheel, rim, tire, knuckle, spring, damper or brake, an anti-roll bar too)
(the engine itself too), pistons not made for the block or not its oversize, an ECU
firing fewer cylinders than the engine has, an injected ECU without injectors (no fuel),
a gearbox that doesn't bolt on, a prop shaft with nothing to turn it or nothing to
drive, front drive shafts or a prop shaft left with the engine at the rear, a car
driving no wheels.

## Open for the user

- The swap test (step 8) found swaps the shops seem to offer (the mounts are sold) that
  can't drive, listed in `fitting.rs`'s `IMPOSSIBLE`; Claude added no parts and removed
  no mounts (engine mounts are made for every family that fits the bay, `front_defs`):
  - D, H, F and N engines across the car (the Vireo's N mounts, the Tessel's, Aldine's
    and Bothy's D, H, F and N mounts, front and engine subframe): their gearboxes are
    all inline, none goes on the bellhousing, and the shells have no inline gearbox slot.
  - The B along the car (Merrow, Harlow, Corwin, Linnet): its gearboxes are all
    transverse (they drive nothing there) and no adapter plate bolts an inline gearbox
    to it.
  - Anything but a K in the Skerry: its slot takes transaxles, both of the K pattern,
    and adapter plates only bolt R and N gearboxes to a K.
  Either `front_defs` makes mounts only where some gearbox the bay takes bolts (directly
  or through a plate), or new gearboxes or plates (e.g. a transverse H/D box, a B-to-R
  plate, a plate for the Skerry's transaxle).
- A K20, K20R or K20S behind the R80's heavy-duty gearbox through the K-to-R plate (the
  plate the parts list offers as the fix in the Merrow; in the Harlow and Corwin that
  gearbox fitted with it), and the K24 in the Harlow, stall pulling away with the
  automatic clutch: 2.66 times the final drive (8.2 to 1 in the Merrow) is too long a
  first gear for them. The N gearbox through the K-to-N plate drives them all. Left as
  it is (no physics change): the robot clutch could slip longer, or the window could
  warn (`STALLS`).
- Tuning shops only sell (step 7), picked by Claude:
  - Any shop may sell a part with `Work::Buy` (the server only checks that it sells
    it), but only a tuning shop's window offers it; car workshops still fit their new
    stock parts at once.
  - A part bought may be shipped to the garage park too (into the garage), not to the
    shop it's bought at ("Held here" is that), nor to a shop that keeps no parts.
  - The ship-to list is every parts-keeping shop, nearest first by the buildings'
    distance as the crow flies (not by road); the default, where it doesn't fit the
    trunk, the nearest car workshop. Full shops aren't greyed (the server refuses and
    says why).
  - "Buy N" for a place of several slots (an axle's pair, all four, every turbo mount):
    one part each, all to the same place.
  - Car workshops' slot screens send what's brought to the fitting dialog too (only
    into a loose part, at the engine shop, is it fitted at once as before).
  - The tests' shops that fitted aftermarket parts ("a tuning shop selling `*`") are now
    car workshops selling them, standing for parts bought and brought.

- The parts list and fitting dialog (step 6), picked by Claude:
  - The list is a row "Parts sold here" at the top of the tree screen (not tabs: left
    and right open and close the tree's rows). Groups: Engine, Drivetrain, Suspension,
    Brakes, Wheels, Body, Interior, Electronics (manifolds and turbos under Engine).
  - "Take everything off it" takes the old part off whole with what's on it (the
    turbos stay on the old manifold, into the trunk or held as one), not each part loose:
    an engine's bolt-ons each loose would fill the trunk and the shop's 20 places. The
    new part then goes in as it comes (a new gearbox without final drive and
    differential). "Move what's on it over" is picked by default where anything moves.
  - Greyed rows ("Needs …") go to the needed part's dialog on choose where the shop
    sells it.
  - In "What stays", the gearbox's choice and slots where old and new hold different
    parts are shown; slots holding the same part on both are after "More…".

- The tree screen (step 5), picked by Claude:
  - Rows in the shell's slot order, exactly as the tree is (body panels first, the
    engine under the front subframe and its mounts), not grouped; at first the car's
    slots and the way down to the engine are open, everything else closed.
  - A row's actions are on its slot's screen (choose goes in): "Take it off", "Replace
    with new", then new wares and what's brought; left and right only open and close
    (left on a closed row goes to the part it's on). Greyed rows (other shops' work)
    open and close on choose.
  - "Replace with new" on a whole engine keeps what `fitting::choices` keeps by default
    (the car's gearbox where it bolts): the new engine's own gearbox goes into the
    trunk or is held.

- Shop rules (step 4), picked by Claude:
  - A gearbox that comes on a new part (a whole engine's) stays out by itself, no choice,
    where the car keeps a gearbox elsewhere (inline on the shell) or where the engine lies
    along the car (a transverse box drives nothing there), even with the car's own gearbox
    taken off first. The window says so.
  - "Keep the car's gearbox" is the default for *every* whole-engine swap where the car's
    gearbox bolts to the new engine, not only the AWD Bothy: a Tessel's K20 swapped for a
    K20R keeps the K20's 5-speed, and the K20R's close-ratio box goes into the trunk or is
    held (one pick away). Other slots (manifold, intake, …) default to the new engine's.
  - Swap tests end with the new engine's own stock ECU fitted at a car workshop; the
    shops don't swap the ECU along with an engine.

- Engine states (step 3), picked by Claude:
  - The engine is switched off on *every* step in a shop's scene, not only going in,
    so it can't be started in a shop (the ignition does nothing while away anyway) and
    is off after a dyno run or hold too.
  - A shop's work that leaves the engine as it was (paint, alignment) still starts the
    car anew on the server, so off; the player is in the shop then anyway.
  - A change that waited for its engine's maps is started anew where the car is once
    baked (`Shadow::take_switched`), engine off, even if the player drove off meanwhile.
  - Own cars given back after a round are as they were when lent (running, usually).
  - The "engine off" hint shows on gas only (as before); its words no longer point to
    a "Start the engine" menu row, which doesn't exist.

- An engine lacking a part weighs `car::lacking_mass`: its parts' share (by their
  placeholder masses) of its factory assembly's, times `Family::built_mass`. Picked so a
  dead engine never weighs more than a whole one; a better split by real part masses
  would need real masses for the engine's parts.
- The shop's refusal "fit injectors first" (an injected ECU onto an engine without
  injectors) is gone, as the plan says only what can't exist is refused: such an engine
  gets no fuel. A hint (step 2c) should say so.
- Still refused at shops when an engine becomes whole: a programmable ECU's tune for
  another number of cylinders ("The tune is for another number of cylinders"). A swap
  across cylinder counts with a programmable ECU kept needs a new tune first; step 4
  may want the ECU's factory tune for the new engine instead.
- Corners (step 2b), all picked by Claude, not settled with the user:
  - A bare rim grips μ 0.3 (`wheels::RIM_GRIP`, the same under any load), rolls three
    times as hard as a tire, 1.5 MN/m stiff, on its flange's radius (bead seat + 15 mm).
  - A front wheel without its steering knuckle hangs on nothing: it doesn't touch the
    ground, but its mass and the brake's still count at the corner (unsprung).
  - A wheel with a tire but no rim touches nothing (a tire alone can't carry the car).
  - A car missing a wheel (or with one that touches nothing) is `Car::stranded`, so
    the special rescue is offered; it may still crawl on its body.
  - A corner without a damper gets a little damping from its bump stops' rubber while
    past the limit (`BUMP_DAMPING`), or a hub hanging on its droop stop rings for ever;
    corners with dampers are as before.
- What a car lacking parts says and sounds like (step 2c), picked by Claude: the hints'
  words (`help.rs`; a car it can't drive on is pointed to the special rescue), a bare
  rim scraping like the body (`effects::RIM_SCRAPE` 0.6 of a full scrape) and not
  squealing, the tach's "NO ENGINE" / "ENGINE INCOMPLETE", an empty engine stand.
