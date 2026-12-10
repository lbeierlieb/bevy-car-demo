# Backlog

Open items that would otherwise get lost between sessions (the sandbox VM keeps only the
repo): known problems, things not done yet, things never tried, and ideas. One line each,
with a pointer to the topic note or code. Add an item when the user mentions something
for later or a known limitation is left in; delete it when it's done.

## Fitting rework: picked while the user was away, to confirm

What Claude picked building every part optional, the tree in the shop and tuning shops
that only sell; true now and in the notes, but not settled with the user.

- Tuning shops: any shop may sell with `Work::Buy` (the server checks only that it sells
  the part), but only a tuning shop's window offers it; car workshops fit their own new
  stock at once ("Fitting at shops").
- Tuning shops: a part bought may be shipped to the garage park too, not to the shop
  it's bought at ("Held here" is that) nor to a shop keeping no parts; the ship-to list
  is nearest first as the crow flies (not by road), default the trunk, else the nearest
  car workshop; full shops aren't greyed, the server refuses and says why ("Shops").
- Tuning shops: "Buy N" for a place of several slots (an axle's pair, all four, every
  turbo mount) buys one part each, all to the same place ("Shops").
- Car workshops' slot screens send what's brought to the fitting dialog too (only into a
  loose part, at the engine shop, is it fitted at once) ("Shops").
- Parts list: a row "Parts sold here" atop the tree screen, not tabs (left and right open
  and close the tree's rows); groups Engine, Drivetrain, Suspension, Brakes, Wheels,
  Body, Interior, Electronics, manifolds and turbos under Engine ("The parts list").
- Fitting dialog: "Take everything off it" takes the old part off whole with what's on
  it (not each piece loose: an engine's bolt-ons would fill the trunk and the shop's 20
  places), the new part going in as it comes; "Move what's on it over" is the default
  where anything moves ("The fitting dialog").
- Parts list: greyed "Needs …" rows go to the needed part's dialog where the shop sells
  it; "What stays" shows the gearbox's choice and slots where old and new differ, those
  alike after "More…" ("The fitting dialog").
- Tree: rows in the shell's slot order, exactly as the tree is (body panels first, the
  engine under the front subframe and its mounts), not grouped; at first only the car's
  slots and the way to the engine and to what's marked are open; a row's actions are on
  its slot's screen, left and right only open and close ("Shops").
- Swaps: "Replace with new" on a whole engine keeps the car's gearbox where it bolts;
  "Keep the car's gearbox" is the default for every whole-engine swap where it bolts
  (a Tessel's K20 swapped for a K20R keeps the K20's 5-speed), other slots default to
  the new engine's; a gearbox coming on a new part stays out, no choice, where the car
  has one elsewhere or the engine lies along the car ("Fitting at shops").
- Swaps: the shops don't swap the ECU along with an engine; the new engine's stock ECU
  is a separate buy at a car workshop ("Fitting at shops").
- Engine states: the engine is switched off on every step in a shop's scene, not only
  going in (also after a dyno run); a shop's work that leaves the engine as it was
  (paint, alignment) still starts the car anew, so off; a change that waited for its
  maps comes in engine off even if the player drove off meanwhile
  (`Shadow::take_switched`); own cars given back after a round are as when lent
  ("Shops", "Server authority").
- Missing parts: an engine lacking a part weighs `car::lacking_mass` (its parts' share
  of the factory assembly's by placeholder masses); real masses for the engine's parts
  would split it better ("Missing parts").
- Corners: a bare rim grips μ 0.3 (`wheels::RIM_GRIP`), rolls three times as hard as a
  tire, 1.5 MN/m, on its flange's radius; a front wheel without its knuckle touches
  nothing but its mass counts; a tire without a rim touches nothing; a car missing a
  wheel is `Car::stranded` (special rescue offered); a corner without a damper gets
  `BUMP_DAMPING` past its stops ("Corners lacking parts" in "Cars").
- Missing parts: the hints' words (a car it can't drive on pointed to the special
  rescue), a bare rim scraping at `effects::RIM_SCRAPE` (0.6 of a full scrape) and not
  squealing, the tach's "NO ENGINE" / "ENGINE INCOMPLETE", an empty engine stand
  ("Missing parts", "Audio").

## Lanes: picked while the user was away, to confirm

What Claude picked drawing and driving turn lanes from the map's lane tags; true now and
in the notes, but not settled with the user.

- Traffic: through lanes by turn pockets follow the lane layout averaged over 30 m
  either way (`SMOOTH`), not its exact middle, so drivers don't brake for a taper's
  shift; up to 0.35 m off the middle at the taper's ends (`traffic/network.rs`).
- Road markings: the 77 two-way roads tagged `lanes=2` with `change:lanes=no|no` have a
  solid centre line all along (as tagged); a line with a lane on one side that may not
  cross it and one that may is painted solid (no one-sided line) (`src/lanes.rs`).
- Road markings: turn arrows on every lane with `turn:lanes`, also on one-way motorway
  ways near their end (German motorways rarely have them); easy to leave out by class
  (`markings.rs`, "Road markings").
- Road markings: main roads' lines run on through junctions with less important roads,
  except where a turn lane ends there (then they stop short, as at a road as important)
  ("Road markings").

## Known problems

- Autobahn corridor (the bigger Gerach): three rest areas' branches off the
  carriageways (at (11536, -10396), (7427, -1174), (7444, -1026)) run into service
  roads, which aren't in traffic's network: the route ends there and the car vanishes
  mid-map ("Traffic"); a rest area's exit joins a carriageway with no merge lane mapped
  (11599, -10602); two ramps slow traffic to 23–25 km/h just before the join ((11205,
  -9615), (8557, -5585)); the carriageways come 0.97 m apart at (8022, -3310) (elsewhere
  ≥ 1 m); the paint lies 7.5 cm under the ground at two vertices near (8690, -5705); a
  two-way `highway=motorway` piece at (8428, -5521) (an OSM oddity?); carriageway pieces
  under 60 m get tapers of half their length and fade a lane in fast (6 of them).
- Bake: the road profiles are solved over the whole network until a sweep moves no
  height by 1 mm (`profile::SETTLED`), so adding roads anywhere moves heights everywhere a
  little: growing Gerach moved 1950 of the old area's 5423 roads, most under 1 cm, 21 by
  5–36 cm (and the ground beside them); a tighter settle or a per-region solve would keep
  untouched areas as they were ("Map editing").
- Map's edge: a lake or stream reaching the edge has no face of its own (the skirt is the
  ground's; the water's surface ends flush); a road clipped at the edge at a slant pokes
  its ribbon's corner up to half its width past `EDGE_CLIP` ("The map's edge").
- Idle: revs falling back to idle with the throttle shut (a blip in neutral, a gear
  taken out) undershoot it by 150–330 rpm for about a second before settling (the Vireo
  to ~700, the Corwin to ~545 of 875): the idle valve is shut above idle and only opens
  with the speed error (`ecu.rs`'s `IDLE_P`, `IDLE_I`; the integral not winding down
  above idle gains only ~40 rpm). Never stalls; `sim/shifting.rs` allows for it.
- Tests: `a_map_downloads_at_the_servers_rate_at_a_few_frames_a_second` (`net/tests/map_download.rs`)
  sometimes fails "took too long" in a full `check.sh` run (the machine busy with the
  other tests); it passes alone and on a re-run.
- Net: a remote car drawn on the ground (`client::seat`) lifts its body a little early
  (1–3 cm, under 1°, for the time it's drawn past its state) where one tire is over a
  kerb or road edge its wheel hasn't met yet in the state; seen on Gerach in
  `how_far_off_a_watched_car_is_drawn`. Taking the plane through the other three tires
  was tried and was worse along road edges.
- Drag races: never driven with a real wheel, clutch pedal and H-shifter (the design
  leaves the car free at the tree so a clutch launch works; the AI launches through the
  same clutch input; only the keys' way is tested end to end), nor by two real games at
  once (two test games are; the opponent seen in shots is the AI's car, dead reckoned),
  nor in a browser ("Drag races").
- Drag races: the tree between the lanes is only drawn (cars pass through it); a car
  off the road or in the other lane is still timed (no foul for crossing the middle);
  no best times list; R does nothing during a run (a car stuck waits for the run to
  close, 60 s after the green at the latest) ("Drag races").
- Drag races: the road's crown pulls an unsteered car out of its lane and onto the
  verge within about 80 m (seen in shots driven by keys alone): the driver has to hold
  it, as on any road here. From the chase camera the bar at the top (with its copy of
  the tree) covers the tree in the world at the start line; the driver's view sees it.
  The bar's "Go!" is blank for its first frame (a new text size in egui's atlas, as the
  races' "Go!") ("Drag races").
- Drag races: an automatic's AI driver differs by difficulty only in its reaction (it
  holds the brake and floors it; no stall launch) (`dragster.rs`).

- Water: where another land use area overlaps a lake (a forest polygon over a pond's
  edge), its bed there still follows the cells' staircase (`tools/bake/src/water.rs`).
- Water: blended things under the surface (a ghost car's wheels) aren't tinted by it,
  and the wake and the spray are drawn in the order of their quads' middles, not always
  the spray last (visuals skill, "Blended things").
- Water: no reflections of the land, houses or cars (sky only), no lamp reflections at
  night (visuals skill, "Water"). Foam patches show the 1 m cells' straight edges a
  little (foam is per vertex).
- Water: where a waterway falls into a lake (e.g. into the Main at 4578, 1617) its
  mouth is a shapeless flat pool on the lake's ring (visuals skill, "Water").
- Water: no wheel term in the wading drag (nothing on the wheels' rolling):
  the body drag and the bed's grip and rolling do it (physics notes, "Wading").
- Wading: the wake's ribbons and patches lie flat at the level they were left at; they
  aren't cut at the shore (the bank hides them by depth) nor carried by a stream's flow;
  a car's own body doesn't push water (only its wheels' bow waves) (visuals skill,
  "Wading: wake, wet cars").
- Wading: the wet look is one line per car (the deepest wheel), not per side or per
  wheel, and the windows and lamps never get wet; no drips while drying.
- Wading: the water's sounds aren't tuned by ear yet, and nothing sounds from the water
  standing still (no lapping) (`audio/water.rs`); lapping at lakes and streams near the
  camera could join the ambience's synth (its `Around::water` share is read already).
- Ambience: not tuned by ear (levels measured only; the user listens to
  `write_ambience_wavs`); the birds are a small synthesised repertoire and may sound
  like toys (recordings the fallback: a licence and wasm size question) ("Ambience").
- Ambience: the traffic hum is the one loudest busy road only, from the map's classes,
  not the traffic actually there; no echo or reverb for the bells; nothing in tunnels or
  under bridges; in a shop's scene it plays what the map has where the scene's camera
  stands (only the dyno's room hushes it) ("Ambience").

- Road markings: no text, hatched areas (islands before pockets: not
  in the data), parking bays, one-sided lines (solid one way, dashed the other: where
  only one way is blind it's solid both); no retroreflection at night; wet
  paint isn't slippery (no weather) ("Road markings" in `src/editor/CLAUDE.md`).
- Road markings: traffic overtakes across solid centre lines (its own sight check in
  `traffic/overtaking.rs`, the paint is looks only); making calm drivers respect them is
  the user's call ("Road markings").
- Road markings: a dual carriageway mapped as one line is painted as one road; a stop or give-way node
  on a junction's own point that the road passes through gets no line. The looks wait
  for the user's judgement (screenshots of a country road, a village junction, the
  motorway, day and night).
- Villages: Gerach's only cycle lanes (three ways of the service road Bahnhofstraße,
  `cycleway=lane`) aren't painted: baked 3.5 m wide (no `width` tag), too narrow to leave
  cars their core ("Road markings"); steps aren't baked; back gardens (OSM has no parcels here), street furniture (lamp posts,
  benches, bins, post boxes) and parked cars in villages don't exist ("Map editing").
- Villages: sidewalks run round curbed corners without a crossing (no lowered kerb at a
  corner, only where a road, driveway or path cuts them); a path's bridge or tunnel over
  30 m is left out unless it's a foot bridge over a road for cars (not a track), shorter
  ones lie on the ground (`PATH_BRIDGE`): the long ones over rivers (e.g. (2918, 3354),
  (4812, 990), (1019, 3572)) have tracks on the banks under their ends that a deck
  interpolated between the ends can't clear ("Roads", Paths).
- Houses: the old core (half-timbering) is only "within 150 m of a church"; villages
  without a mapped church have none (`houses::cores`). Ground-floor windows follow the
  highest corner, so on a slope they float on the low side (`buildings.rs`).

- Injectors: short pulses aren't linear (big injectors idling poorly), no wear or
  clogging; the dyno's injector flow steps 1 cc/min at a time on the arrows (no typing a
  number in). Knock control is one retard for the engine, not per cylinder. Fuel
  pressure as its own sensor and regulator part, a bigger fuel pump as a part. The
  carburettor never runs out of flow on boost (carburettors and boost don't meet). See
  "Engine model".
- ECU logs: oil pressure and a fuel pressure sensor as parts; logging on
  stock ECUs with a plug-in logger part ("ECU logs").
- ECU logs: exporting a log as CSV, two logs over each other, sharing logs with other
  players ("ECU logs").
- ECU logs: dates show in UTC (no time zone crate); the mouse wheel doesn't zoom the
  graph (the panel's scroll area takes it) ("ECU logs", `logs/view.rs`, `logs/graph.rs`).
- ECU logs: a dyno log samples only while the rollers run (runs back to back, the time
  between left out) ("ECU logs").
- Shops: corner weighting at the alignment shop: spring perches per corner, so cross
  weight can be set; needs ride height per corner instead of per axle (`AxleSetup`) and
  `corner_loads` to follow ("The shops", "The driver").
- Cars: ballast to move weight around (it would show on the scales); cargo isn't on
  the scales yet (`corner_loads` leaves `cargo_load` out, as `mass_with` does).
- Catalogue: engine parts' masses are placeholders, one per slot (`engine_part_size` in
  `catalogue/items.rs`: every intercooler or radiator weighs the same); what's in a gearbox
  (final drive, differential, adapter plate) isn't counted ("Parts with physics").
- Cars: a car parked empty (no driver) isn't a case: every car always carries one
  ("The driver").
- Tires: a real bias-ply tire model (the Corwin's "Classic" compound stands in for it:
  modern radial behaviour with less grip) ("Handling").
- Tires that pop: no punctures (kerbs, debris, a hard knock), no shredding or the tire
  coming off the rim (a flat rolls on for ever), no slow leaks; a flat's carcass doesn't
  bottom out on the rim (a soft spring alone); the numbers (`BURST` 4.3 bar, `CORDS`,
  the flat's grip, drag and relaxation) are picks to tune by driving; over-pressure is
  reachable only near 3.5 bar cold on hot tires ("Tires that pop" in "Handling").
- Keys and buttons: the ramps, rates and slip window (`KEY_GAS_RISE`, `KEY_STEER_HALF`,
  `KEY_SLIP`, `KEY_FREE_SLIP` …) are picks from tests, to tune by driving ("Keys and
  buttons" in `src/input/CLAUDE.md`).
- Traffic lights: 2 of Gerach's 47 signals are no junction's and stand as always-green
  poles: one on the link between two ramp junctions at 2436 4295 (each with only two
  legs in, opposite: one phase, no lights; a pole each way), one 35.7 m before its junction on a one-way
  road at −3929 −7833 (a 40 m `REACH` takes it but also lights another junction)
  ("Traffic lights" in `src/traffic/CLAUDE.md`).
- Stick steering: the four modes are there to try with the friends on pads; pick the one
  they like (the others may go), and tune its defaults (`StickSteering::default`,
  `STICK_SPEED_HALF`, `STICK_FADE_SPEED`) by driving ("Stick steering" in
  `src/input/CLAUDE.md`).
- Tires that pop: the flapping isn't felt in the wheel's force feedback (gamepads rumble
  at the burst only) nor heard from other cars (only their bang) ("Audio").
- Brakes: brake fade on the Corwin's drums isn't its own (drums heat like the other
  brakes, no fade by temperature beyond `fade`) ("Parts with physics").
- Cars: axle tramp doesn't emerge from the live axle's leaf wind-up in launches (the
  wind-up's there, `LEAF_WINDUP`; tramp would need the tire's stick-slip or the leaf's
  geometry coupling more) ("Cars", the physics reference's "The live axle: measured").
- Cars: a carburettor has no choke or cold start, no accelerator pump (it meters the
  cylinders' air, a perfect pump), no altitude or temperature richening; the ECU's idle
  control and rev limiter stand in for an idle screw and the valves' own limit (a hot
  cam's engine stays limited at the factory's 5800 on a carburettor) ("Engine model").
- Audio: a carburettor feeds on the overrun (no fuel cut) but there are no overrun pops;
  no four-barrel intake roar
  ("Audio").
- Cars: the Corwin's automatic held in first floored without traction control keeps its
  narrow tires lit (the test car spins round, `factory_cars_keep_their_shafts`) ("The
  Corwin").

- Engines: the D23T makes ~375 N·m (real one 475) with its boost in by 3000 rpm (2500):
  knock-limited on 95 RON at 9.5:1, accepted as it is (user's decision; no direct
  injection, ever). A twin-scroll turbo that spools early without hunting is still open
  ("The D and H families").
- Harlow: the 2.3T reaches 100 km/h in 6.6 s, the 5.0 in 5.6 (real ~5.8 and ~4.6): the
  test bot's automatic clutch bogs the off-boost four at pulling away, and both shift
  into third just short of 100; the four stalls pulling away in second (the slide and
  roll tests start in first) ("The Harlow"). The gap is accepted (user's decision); this
  is about the test bot's launch.
- Steering: full angle kits as new arms on the front subframe (a "Front arms" slot per
  linkage, more caster: `MECHANICAL_TRAIL` per car), and a steering rack slot (lock
  spacers, the steering ratio); Ackermann (both front wheels turn alike now); modified
  knuckles drawn (nothing is) ("Parts with physics", "Handling").
- Harlow: performance-pack variants (3.73 final drive, six-piston brakes) not made
  ("The Harlow").
- Harlow: left out of its model: the real car's active exhaust valve and line lock; its
  rear is wishbones standing in for the real integral-link rear, its front strut for a
  double-ball-joint one ("The Harlow").
- Widebody fenders and rear flares have no model pieces: the fenders draw as the stock
  ones, the flares not at all (Blender models, see "Car models"; "The chassis shop").
- Car tree, not built (see "Owning cars and parts"): ports for drive and
  exhaust (`items::driveline` still walks known places), arms as a slot of their own,
  unsprung masses from subframes and arms (still `Chassis::hub`), rim offset in the arch
  check, factory gearbox and engines only in the trims (`Chassis::gearbox`/`engines`).
- Catalogue: a catalogue file for the server (`--catalogue FILE`); it's Rust data now
  ("Server catalogue").
- Catalogue: the race editor uses the built-in catalogue (for the biggest car box).
- Money: prices for new parts and cars at shops (all 0 € for now); earning it other than
  by selling (e.g. race prizes); special parts only from multiplayer events ("Owning cars
  and parts").
- Without a car: nothing in the game leaves a player without a car now (the heist's bust
  did); the garage park's hall without one and the parents' gift wait for something that
  does, e.g. selling the last car ("Without a car" in the Shops notes).
- Dealers: scenes for the dealers (window-only now); shipping straight to the
  marketplace ("Trading").
- Fitting: the bay's rack and engine stand showing what's picked; removing the "None"
  parts from the catalogue; an intercooler needing a bumper opening ("Fitting at shops").
- Engine shop: bore wear (pistons carry the knock wear); selling internals loose; a lower
  bake priority on non-Linux; a bare block of another stroke offered with a crank (and
  rods) for it, as a crank comes with rods (now it's refused: the old crank doesn't go
  in); the crank-with-rods window not yet looked at in a screenshot ("The engine's
  insides" in "Owning cars and parts").
- No bake on the game's side ("Engine model", "Trial bakes"): the ECU's factory
  calibration (`Ecu::calibrated`: the dyno's factory tune button, `EngineBuild::on_maps`
  with an unlocked ECU) still runs in the game (a few ms, needs maps, doesn't bake); a
  trial wish isn't dropped on the server when the player leaves the dyno (it bakes
  anyway); the scenes' systems aren't run in a test, only the builders they use
  (`cars_only_looked_at_bake_nothing`).
- Superchargers: a boost knob at the dyno (pulleys are fixed); supercharger wear; retuning after fitting forced induction is by hand at
  a dyno ("Parts with physics"). Until retuned, a stock ECU's maps end at 110 kPa: the
  Roots blower on the Merrow's V10 (0.8 bar, hot) knocks 11–20° flat out and half wears
  its pistons in 20 s; the Harlow's V8 with either knocks 1–3° and wears slowly
  (`supercharged_cars_through_the_gears`). Past the redline with floating valves a Roots
  blower piles the intake up to the model's 10 bar limit.
- Drive shafts: `SHAFT_WEAR` isn't tuned to the pedal clutch, which passes its capacity
  only while the wheels spin up, so a clutch dump wears them little (the turbo hatch
  with the race clutch breaks its stock front shafts in 14 dumps, the AWD Bothy in 24)
  ("Cars", "Drive shafts").
- Pedal clutch: never driven with a real clutch pedal (only test
  drivers: `sim::blown`, `sim::shifting`, the drag races' AI); a locked clutch still
  drags the engine down to a stall when spinning wheels catch grip while traction
  control has the gas shut (the test driver's launch of the Tessel 2.0R) ("Cars").
- Cars: other suspension types; turbo kits limited by bay room; gearbox and clutch
  damage (they only wear); body damage ("Cars").
- Cars: hollow anti-roll bars, a bar's mass by its size (each weighs its part's) ("Cars", anti-roll bars).
- Traffic: overtaking judges the view only along the planned path (~200 m) and straight
  ahead beyond it, so calm and keen drivers seldom pass at 100 km/h; an oncoming car
  unseen when one pulled out that meets it alongside makes both stop face to face, and
  nothing resolves that until they despawn (never seen in tests) (`traffic/overtaking.rs`).
- Traffic: on very narrow streets (lanes ~2.1 m apart) a car leaving a junction can
  touch one standing at its line on the leg it turns into; the near-pass conflicts
  (`junctions.rs`, `NEAR_PASS`) only cover ways through the junction ("Traffic").
- Traffic: at a busy right-before-left crossing (a car every 8-20 s from each side) waits
  reach ~25 s; heavier, the side with the busiest road on its right is let in only by the
  courtesy after `PATIENCE` (`traffic/yielding.rs`, `give_way`).
- Traffic: single-lane stretches over `LONG` (200 m) stay out of the network: the 246 m
  of the 1.35 km lane on the map (the rest is off it) has no traffic (`traffic/network.rs`).
- Traffic lights: fixed cycles (no sensors, no green waves between neighbours, the
  numbers first guesses), phases by direction only (no left-turn arrows), all always
  working; no stop line painted at signals; players may run a red unpunished; not on the
  map (M) (`traffic/lights.rs`, "Traffic lights").
- Roundabouts: a ring of several lanes is driven in its outer lane only, no lane changes
  on it ("Traffic", roundabouts).
- Traffic on the motorway: drivers come off Gerach's entry ramps slow (their last bends,
  ~35 km/h) onto merge lanes of ~200 m, so they merge at ~70 km/h and in a dense stream
  wait at the merge lane's end; no "a little faster on the right in a queue" above
  60 km/h (left out at first, as planned); a lane that ends (more through lanes than
  beyond) is left by a move over without a look (none on Gerach) (`traffic/motorway.rs`).
- Tires: not tuned by driving: heating rates, temperature windows, what overheating
  costs, wear rates, how strongly camber and pressure matter ("Handling").
- Events: a car hunt round's own chat lines (who caught whom) ("Car Hunt").
- Races: saving best times (session only now), rolling starts, a minimap ("Races and
  time trials").
- AI drivers: the grip shares (78 % sideways, 70 % braking) not retuned (`ai.rs`).
- Dyno: what's changed on the copy while a run is under way (the ECU's cells during a
  hold, to tune them there) shows on the copy only: the server's car runs the tune the
  run started with until the next run or leaving, so wear from a tune made worse
  mid-hold isn't the car's (`dyno::start`, `Shadow::roll`).
- Dyno: a run's ECU log is still recorded by the game from its copy and uploaded
  (`LogAsk::Upload`); the server could record its own car on the rollers instead
  (`logging::step` stops when the driver is away, and at every change of tune).
- Menus: no default driving bindings for gamepads (sticks must be bound); typing on a
  controller ("Menus").
- Automatic gearbox ("Cars"): no manual mode in S (gears held by the paddles); no
  high-stall converters as a tuning part (nice for drifting); no transmission
  temperature; no launch control or line lock; automatics only for the Harlow and the
  Corwin.
- Automatic gearbox: one converter for both Harlows stalls the D23T off boost at ~1740
  rpm (wished: ~2400); S beats the test bot's manual to 100 km/h by 0.8–1 s (the
  bot's launches bog; wished: within 0.5 s); not yet tried on the user's wheel
  ("Cars", the reference's "Automatic gearbox: measured").
- Audio: nothing tuned by ear yet (constants at the top of `audio/mod.rs`); propagation
  delay and occlusion for other cars ("Audio").
- Net: checking a client's inputs (rates; ranges are clamped by the encoding); rate
  limits on what a player sends (chat has one) ("Server authority").
- Map editing: tunnels, piers under road bridges (only foot bridges have them,
  `Terrain::piers`; a motorway's bridges span it in one); junction middles as one mesh; the ground isn't cut under
  bridges and waterways ("Roads").
- Terrain: a 1 m grid near roads (smoother verges and slopes than the 2 m cells with the
  per-cell diagonal and the softer lidar); needs the full-detail `heights` stored per
  chunk (memory, the web build); the user decides after driving the current land ("The
  land" in `src/editor/CLAUDE.md`).
- Tire smoke and dirt: tuning by playing, soft particles (puffs cut hard into the
  ground), dirt left on the cars, tire marks (`visuals` skill).
- Tests on engines no car has (the user's call): `EngineSetup::default()`,
  `EngineBuild::new`, the W20 and the B16T (`#[cfg(test)]` hardware, but their maps are
  in `store::BAKED` and ship) carry about 70 test uses; moving them to factory engines
  means re-pinning many numbers.
- Events: `run_rounds` (`events/rounds.rs`) as a dispatcher over a per-game state enum
  (`Live` holds every game's fields flat); medium risk in server logic (the user's call).
- Net tests place cars by `ToServer::Put` (trusted placements, `net/tests/mod.rs`'s
  `teleport`); moving them from the server side would test the production path (the
  user's call).
- Dog boxes ("Cars", dog boxes): worn dogs never jump out of gear; the ignition cut's
  crack in the exhaust isn't heard (the firings only drop out for the cut, as `fill`
  goes to 0); while the clutch pulls the engine down after an upshift it passes a
  little more than the gears' rating, a trace of overload wear each shift.
- An automatic's P holds wheels its gearbox no longer turns: `sim::apply_controls` puts
  the pawl on `engine.drive`'s wheels, not on `Drivetrain::drive`'s (past broken shafts,
  `EngineSetup::connected`), so P still holds an axle beyond a broken drive shaft or
  prop shaft, or with nothing bolted to the gearbox ("Cars", automatic gearboxes).
- A turbo without an intercooler heats its charge as slowly as one with: `Engine`'s
  turbo step (`engine/mod.rs`) always lags the charge's temperature by `INTERCOOLER_LAG`
  (2 s), where a supercharger without a cooler takes `CHARGE_LAG` (0.5 s). Settled it's
  the same; in the first seconds on boost the uncooled charge is cooler than it should
  be (by estimate up to ~45 K a second in: denser air, more knock margin).

## To check / never tried

- Map's edge: from inside, the face of earth isn't seen (the land just ends against the
  sky, in the fog with far view) ("The map's edge").
- Horns: tuning by ear (each kind's tones, resonance, rasp, levels against the engines;
  `write_horn_wavs`, "Audio"); no Doppler on horns; traffic's honking rates and occasions
  by watching (no check that the car braked for had the right of way: "Traffic"
  reference).

- Events: the view is sent whole on every change (`run_rounds`); a 16-car race's
  standing changes places often. Never measured with a full grid: if it gets large, send
  the menu, bar and objects as separate messages ("The server's side: what each game
  shows" in `src/events/CLAUDE.md`).

- Ambience: its cost was measured natively only (a usual scene under half an engine
  voice); not in a browser's audio worklet. The Windows build's local time
  (`_localtime64_s` in `bells.rs`) builds and links but was never run ("Ambience").
- For the user's look: the open country's density (screenshot recipes in `recipes.md`,
  "Open country"); avenue trees are solid 2.6–3.5 m off the edge (the alternative: ≥ 4 m
  off); the generated field hedges are solid like every hedge, though the plan assumed
  hedges don't collide (a non-solid hedge kind would need a fence kind in the map file);
  the 30 m junction keep-out also gaps avenues at every field track's mouth.
- Tests: the full run is CPU-bound; the longest, the
  `events::ai` laps, take 3–5 times as long as alone beside the engine bakes that use
  every core (`store::bake_once`). Baking on fewer threads under `cfg(test)` never tried
  ("Sandbox workflow").
- The seated dead reckoning of other cars was only measured in tests (drawn against the
  server's car), never looked at: no screenshot or video, not in the browser. With the
  user's eyes: is the body's lean coming late visible.
- Water: the water's material and the cars' wet one (`wet.wesl`) only tried natively
  under `WGPU_SETTINGS_PRIO=webgl2`, never in a browser; their frame cost on the web not
  measured (visuals skill, "Water", "Wading: wake, wet cars").
- Water: lakes take the lidar's surface inside them as their level; a drained pond in the
  lidar sits low under its banks (`tools/bake/src/water.rs`). Gerach's biggest water
  (the Main and its gravel lakes) looks right.

- Web: Detailed houses (abrupt switch at 155 m, no crossfade on WebGL 2) only tried
  natively with `WGPU_SETTINGS_PRIO=webgl2`, never in a browser (visuals skill,
  `night.md`, "Houses").
- Web: the frame time in a village on Simple houses wasn't measured in a browser (none in
  the sandbox); natively the densest chunk's houses build in 0.21 ms simple, 0.82 ms with
  both levels, ~57 triangles a house simple against ~55 before (visuals skill,
  `night.md`, "Houses").
- Villages: front gardens' fences stand 1.8 m off roads without a sidewalk (a verge; the
  plan said 0.5 m) so AI drivers keep room to pass; see whether it looks right to the
  user (`gardens.rs` `OFF_ROAD`).

- ECU logs: the `logs` table's blob (`MEDIUMBLOB`, `BYTEA`) through sqlx `Any` on MySQL
  and PostgreSQL, not run yet (`db::tests::logs` is in `on_another_database`, ignored).
- Cars: the Corwin's look (renders and shots) not yet reviewed by the user; its
  cockpit's A pillar looks thick from the driver's seat ("The Corwin",
  `tools/models/corwin.py`).
- Cars: the Corwin 0–100 in 7.3 s (4.7) and 8.1 s (Automatic) against targets of ~8 and
  ~9 (period road tests on bias-plies) ("The Corwin").
- Cars: the Corwin's live axle on bumps under one wheel and over kerbs only checked by
  geometry and a bend, not driven over rough roads; mechanicals draw it as arms
  (`visuals.rs`' links: the leaf's front half and half the beam) ("Cars").

- Car models: the user's review of the Tessel, Merrow, Aldine and Bothy renders; the
  night lamps and mechanicals (seen through openings, not poking through)
  checked on every model ("Car models").

- Cars: the AWD Bothy's reactive coupling: the floored rear share (`preload` 0.4, by the
  pedal's square) and the 2500 N·m limit are guesses; try it on the wheel. A stiffer
  coupling than 250 N·m·s needs it applied implicitly (the explicit step got a limit
  cycle at 500) ("Cars").
- Wheel: "Test: push left" (Controls, Force feedback): turn on "Reverse direction" if it
  pushes right (hid-fanatecff's sign convention unverified without hardware).
- Wheel: try the defaults (road feel 1.5, the split at 0.08 s, no extra smoothing)
  with the base's damper (NDP) up: hands off at 100 km/h the test wheel settles in ~3 s
  at the most damper, still swings without it at strength 50 % (not at 100 %); see
  "Wheel support" and the numbers in `src/input/NOTES-reference.md`.
- Wheel: force feedback runs at the frame rate: the wheel is read once a frame and a
  frame's chassis steps run back to back, so at 60 fps the base gets a force every
  1/60 s and the hands-off swing grows even at the most damper (`wheel_in_the_loop`
  with `FRAMES=60`). Would need the wheel read and the force sent off the frame (a
  thread at the step rate or faster).
- Wheel: that the game can set the rotation range (last seen failing), and the soft lock
  where it can't (strength and feel on a direct drive base; may need damping).
- Wheel: modified steering knuckles on the wheel: whether the force feedback should
  weigh 1.5× with them (a shorter steering arm; try Strength × 1.5, e.g. 50 → 75 %, and
  if it's better scale `wheel_base.rs`'s share by `items::knuckle_lock`); the pull into
  the lock at walking pace (0.28 of full scale) ("Handling").
- Input: gamepad rumble strengths (`rumble.rs`, `WEAK`, `LENGTH`) are a first guess,
  never felt.
- Web: the browser's WebTransport path (`net/web.rs`) in a real browser; Safari.
- Web: render resolution below 100 % in a browser (`visuals` skill).
- Web: 6 voices of other cars on wasm (a slow page could lower `VOICES`).
- Editors: the map editor and the race editor were only tried headless, never with a
  real mouse.
- Shops: the parents' house scene at night (the door's lamp is lit, the windows aren't)
  (`garage/gift.rs`).
- Windows: never run on real Windows; playing alone not tried under wine (keys from
  xdotool never reached it) (`windows-build` skill).

## Ideas

- Events: heists were removed (user's decision: hard to balance once prices come, the
  police AI no real threat); the bank, the getaway and escort, the police (chases,
  roadblocks, helicopter, livery, sirens) and the impound lot are in git history before
  they went, if they come back.
- Map: houses on their true outlines (a wall along every edge, a flat roof following
  the outline, collision per edge) instead of fitted boxes, if the bake's split boxes
  look too blocky (`tools/bake/src/split.rs`, `buildings.rs`).
- Cars: the Linnet's pop-up lamps drawn closed (user's decision for now): working ones
  (lids that rise with the lights, the beams from them rather than the bumper's lamps);
  a 1.8 trim (and an N18), a limited-slip trim, a hard top, the top up ("The Linnet").
- Looks: dark wedges on a sloping nose in the game under a low sun from behind (the
  Linnet's in front of its lids, the Merrow's under its lamps), not in Blender's renders
  (`tools/models/CLAUDE.md`).
- Cars: the Corwin's other bodies (a coupé, a convertible), the six and a big-block
  trim; period options (power steering, a factory air conditioner) ("The Corwin").
- Cars: the Corwin's name and the F-series V8's are placeholders (Claude's), not chosen
  by the user ("The Corwin", "The F series").
- Cars: a top-class formula car (a high-revving V10/V8 family of its own, 600+ kW) after
  the F3-sized Skerry (user's decision: later; "The Skerry").
- Aero: slipstream and dirty air (less drag and downforce behind another car); needs the
  other cars' places in each step, which the game's prediction hasn't (user's decision:
  later; "The Skerry").
- Cars: the Skerry has no hint saying its grip grows with speed (planned, not done),
  no head lamps (dark at night), a road car's two gauges for instruments, and no
  circuit to show it on: Gerach's village roads stay as they are (bumps, scraping;
  "The Skerry").
- AI drivers: count on downforce (`events::ai::Grip` is the same at every speed, so a bot
  takes fast bends in a winged car too slowly; user's decision: later).

- Engine: electronic boost control (the wastegate's spring is set at the dyno), launch
  control / anti-lag.
- Audio: misfire sound for dead cylinders.
- Audio and engine: a turbo without a diverter valve ("None", `NO_DIVERTER`) doesn't
  surge or flutter on lifting yet ("Parts with physics", "Audio").
- Tires: rim width affecting the sidewall; brake heat into the rim and the tire's air.
- Graphics presets: Low and Medium were picked by frame times on lavapipe (software, MSAA
  most of the cost, shadows little); never measured on a real GPU or in a browser
  ("Presets" in the `visuals` skill).
- Quit to the start menu: never tried on the web (the browser's WebTransport closing and
  joining again) nor against a real server; playing alone, leaving holds the frame
  until the game's own server has saved (up to 4 s, `local::LAST_SAVE`).
- Code, considered and deferred: the car's two axles as an array instead of pairs of
  front/rear fields (`CarSetup`, `Corner::front`).
- Code, considered and deferred: one interface for the turbo and the supercharger (the
  valve's opening, the charge temperature's lag, the pressure lookups in
  `src/physics/engine/mod.rs`).
- Code, considered and deferred: the bake's `bake()` (`tools/bake/src/main.rs`, ~1,300
  lines) split into stages.
- Code: what the bake and the game still each have, as they differ in types
  (`src/terrain/format.rs` has what's shared): the chunk list's parser (the bake's
  `parse_list`: `f64`/`i64`, origin in whole cells; `Chunks::parse` in
  `src/editor/chunks/selection.rs`: `f32`/`i32`, other errors), `distance_out`
  (`tools/bake/src/chunks.rs` in `f64`, `src/terrain/grid.rs` in `f32`), the waterways'
  `depth`, `bottom` and `reach`; and `goes_on` (they find the partner differently).
