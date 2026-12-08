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
- Net: other cars driven on here (`remote`): a whole state is ~1.16 kB packed, 40 bytes
  under a datagram (`a_whole_state_comes_through_in_a_datagram`); a car with more state
  goes by the reliable stream, behind everything else. Splitting it or sending less
  would fix it. Six watched cars are 70 kB/s to a player.
- Net: the game knows the server's clock only from other cars' states: a player who
  never saw one (alone without traffic) has none, and an event's times on the server's
  clock count on our car's timeline instead (`objects::clock_now`: a little ahead). `Yours::time` could set the clock too (never tried: it's the step's
  stamp, check it against `Cars`' stamps first).
- Net: dead reckoning carries a car in the air straight on, without gravity
  (`Kinematics::ahead`): 2 cm low after 50 ms, 35 cm after 267 ms of a jump.
- Web: the map download and its IndexedDB cache (`net/map_file.rs`) were never tried in
  a browser; reading a map there holds the page up (natively 1.7 s for a 5.8 × 4.5 km map; the
  browser's console logs "The server's map read in …"). If it's too long, read it in
  steps over frames. The page shows an empty green placeholder behind the start menu.
  Also untried there: an unreadable map's message and its removal from IndexedDB
  (`map_cache_forget`).
- Net: a map file that parses but holds nonsense the bounds in `Terrain::parse` don't
  catch (e.g. a house of two points) could still panic later, drawing or driving; the
  fuzz test (`a_damaged_map_file_is_an_error`) covers reading, obstacles and the network.

- Events: the drag race's bar shows its running clock as ".1 s" while the 60 ft time
  reads 2.6 s (`drag::shown::hud`; seen in shots).
- Events: the Grubenholz-Schleife turns back 150° at the junction near (−3291, −1511),
  just before its checkpoint at (−3286.3, −1519.8): tighter than any car's lock in the
  2.8 m lane, so every AI car runs 1.5–4.7 m onto the grass (one got stuck once and
  needed R). The route file is the user's: tell them; moving that checkpoint or routing
  the loop the other way there would fix it (`assets/events.cfg`, "AI drivers").
- Events: on the loops' grids (Grubenholz-Schleife, Geracher Dorfrunde) fences and houses
  leave no room beside a car standing on pole (within `KEEP_OFF`), so AI drivers wait
  behind it (R before the first gate puts them back on the grid) ("AI drivers").
- Events: a car whose engine can't run (blown, or once parts are optional, missing) starts a
  round dead and stays on the grid or start line; nothing in the events handles it (the
  time trial's restart puts it back there) ("Every round starts with the engine running"
  in the Events notes).
- Events: an AI driver off a 3.5 m embankment in a race without resets never gets back.
- Swaps: engine mounts are made for every family that fits a bay, but 31 chassis, bay and
  family pairs have no gearbox that drives (`fitting.rs`'s `IMPOSSIBLE`, test
  `every_swap_drives`): D, H, F, N across the car (Vireo N, Tessel, Aldine, Bothy, front
  and engine subframe; their gearboxes are all inline), the B along it (Merrow, Harlow,
  Corwin, Linnet; its gearboxes are all transverse, no plate to it), anything but a K in
  the Skerry (K transaxles only). The user decides: no mounts for those (`front_defs`
  making mounts only where a gearbox the bay takes bolts, directly or through a plate),
  or new gearboxes or plates, e.g. a transverse H/D box, a B-to-R plate, a plate for the
  Skerry's transaxle ("Every swap drives or is a known gap" in "Fitting at shops").
- Swaps: the parts list offers the `IMPOSSIBLE` pairs' engine mounts (they fit the slot)
  and nothing says no gearbox will make that engine drive ("Fitting at shops").
- Swaps: a K20, K20R or K20S behind the R80's heavy-duty gearbox (the K-to-R plate the
  parts list offers; Merrow, Harlow, Corwin; the K24 in the Harlow too) stalls pulling
  away with the automatic clutch: first gear too long (8.2 to 1 in the Merrow). The N
  gearbox through the K-to-N plate drives (`fitting.rs`'s `STALLS`). Left as it is (no
  physics change): the robot clutch could slip longer, or the window could warn.
- Parts list: "Needs …" looks one part deep (a turbo needs a turbo manifold, an engine
  its mounts); a part needing two first (mounts, then an engine, then its gearbox) isn't
  listed ("The parts list" in the Shops notes).
- Fitting: a part brought goes into one slot only from "Brought" (no axle pair, not
  every mount; turbos brought still go on all mounts from the slot's screen); `keep`
  ("What stays") covers only the new part's own slots, a level down, and only a fit into
  one place ("Fitting at shops").
- Fitting: a programmable ECU kept through a swap to another number of cylinders is
  refused until it has a tune for it ("The tune is for another number of cylinders");
  the ECU's factory tune for the new engine could be put in instead ("Fitting at shops").
- Missing parts: `mechanicals` draws a gearbox, prop shaft or transaxle shafts only with
  an engine there (a gearbox alone in the bay isn't drawn); a V engine's heads are drawn
  with its banks fitted or not, other missing engine parts (manifolds, intake) as the
  family's own ("Missing parts").
- Missing parts: the dyno's screen in the room says READY for a car that can't run (the
  window says why not); the shop's tire rack shows the axles' tires
  (`CarBuild::wheels`), not what each corner has ("Missing parts", "Shops").
- Races: traffic drives through the barriers (user's decision), and so do the other
  racers' cars as our game extrapolates them (the server's states correct them); a side
  road too short to put a barrier clear of the route gets none ("Races and time trials").
- Events: AI racing offsets are assumed constant along the path (rough in junction
  turns) (`ai.rs`).
- Menus: in Firefox (wasm) black rectangles flickered over the lower half of the screen,
  not following geometry; not investigated ("Menus", flicker).
- Cars: traffic wrecks (and players' cars) standing on a slip road or a single-lane road
  hold the queue behind them until they despawn: overtaking is only on two-way roads with
  a lane each way, lane changes only on the motorway's carriageways ("Traffic").
- Traffic: narrow parts' capacity: with queues at both ends the sides alternate car by
  car, ~4 cars a minute at the Baunach bridge, so in heavy traffic the queues grow
  (`src/traffic/NOTES-reference.md`).
- Traffic: two cars passing at a crawl in a sharp junction corner may touch and crash
  (east of the Baunach bridge; the narrow-part tests take drivers off 3 s after they're out)
  (`traffic/mod.rs`).
- Traffic: drivers don't signal into slip lanes (they leave under `SIGNAL_TURN`, 30°)
  (`src/traffic/NOTES-reference.md`).
- Cars, since the driver's mass ("The driver"; not retuned, user's call): the Merrow
  floored in third round `power_slide`'s left-hand circle spins with traction control
  too (caught in second); the Harlow on track springs and race tires locks a rear wheel
  and spins braking hard without ABS (`brakes_without_rear_lock_or_spinning` leaves it
  out); hands off at 100 km/h the Vireo's wheel swing grows with the base's damper on the
  middle setting (decay 1.16; it settles on the most, slower, and the
  Harlow's without a damper at 0.94 a cycle: `the_wheel_settles_hands_off_with_the_bases_damper`); the
  factory tire pressures are set for the car alone (up to 0.12 bar under the spec at the
  rear, `factory_pressures_suit_the_tires`).
- AI drivers: `passing_and_getting_back_hold_up` holds 49 of 53: `AtAWall` from 60 m
  (skill 0.84, with and without resets) and from 1200 m without resets fail (as they did
  without traction control's brake on a spinning wheel), and on the RING the Aldine
  (0.88) and Tessel (0.78) getting round a standing Vireo touch a house (one backed into
  it at (216, 2557); without the brake they get round: the launches differ a little and
  the backing and filling is chaotic).
- Cars: the bot's manual (`Drivetrain::auto_shift`) shifts by the throttle after traction
  control, so a cut can shift up early and kick down again once the gas is back (seen
  launching the strong hatch of `traction_control_brakes_a_spinning_wheel` while tuning
  the brake: its 0–50 km/h took 1.3 s longer).
- Cars: the Corwin dropped onto a slope with all four wheels braked hops on its live
  axle and creeps (the locked tires' fore-aft fight against the leaf wind-up); put down
  on the parking brake first it stands (`every_car_stands_on_its_wheels_and_pulls_away`).
- Map editing: faint shading seams between overlapping road ribbons' facets at junction
  middles ("Roads").
- Car models: the Bothy's cladding is `Trim` (near-black); a lighter grey tone would
  need a new tone in the model format ("Car models", `bothy.py`).
- Car models: unpainted bumpers (the Bothy's) carry a painted insert only because
  `painted_pieces_have_their_insides` wants paint on every painted piece ("Car models").
- Car models: the Merrow's windscreen frame reads dark and its sports bar as a thin post
  (`merrow.py`).
- Car models: the Aldine's boot looks short (`aldine.py`).
- Car models: the Vireo's fog lamps are lit as head lamps (lamp-tone faces in the front
  half, `Model::lamps`) (`vireo.py`).
- Car models: the Vireo's tail lamps are on the shell, not the hatch (`vireo.py`).
- Lamps: traffic's brake lamps come from its driver model (`Shifter::brakes`,
  `ENGINE_BRAKING` 0.6 m/s² guessed, not measured); traffic never reverses, so its
  reverse lamps never light (see "Lamps and night lights" in the `visuals` skill).
- Server: when a player's step offset moves back (`shadow`, inputs come late), steps
  already driven are driven again with their inputs, so a press in them (a shift, the
  parking brake, ignition, R) counts twice (seen in shots with `STEP`: the indicators
  toggled off at once, before they became counters, see "Server authority").
- Input: a saved `wheel.cfg` keeps its bindings, so actions added later (the
  indicators) start unbound for existing players (see "Wheel support").
- Lamps: indicators share the lamp glass (its outer third), no separate amber lenses
  or side repeaters; traffic's indicators don't tick (see "Lamps and night lights" in the
  `visuals` skill).
- Car models: the Vireo's eye sits 0.15 m further behind the front axle than the Tessel's
  (0.91 m behind its windscreen's foot, like the Aldine's; the view looks right). Moving it
  forward needs a cockpit dash that ends at the windscreen instead of 0.78 m ahead of the
  eye (`cockpit.rs`, `Chassis::eye`, "Car models").
- Cockpit: the Harlow's view shows the bay's insides (sparkling, a red bit) through the
  gap between the windscreen's foot and the dash; the interior's dash blocks end in gaps
  at the doors; the steering wheel's lower half is dark on the dark dash (`cockpit.rs`,
  `mechanicals.rs`' `cabin`, `harlow.py`).
- Car models: the rear glass shows facets (the script's loft stations across a curved pane)
  (`tools/models/`).

- Engine: the ECU's intake model (transient fuelling, see "Engine model") knows no
  compressor, so the D23T's tip-ins run up to 15 % rich for a step or two (λ 0.85 of
  what it means; NA engines within 7 %; the reference's "Injectors and knock: details").
- Scenery: a chunk takes ~8 ms to build (up to ~12 ms in a village), so a far move's
  first frame (the near ring, up to 4 chunks) is ~50 ms and driving frames that build one
  go past `BUILD_BUDGET`; building the meshes on a task pool (natively; the web build is
  single-threaded) would smooth both (`scenery.rs`'s header).
- Looks: the Skerry's air filter box (`mechanicals.rs`, placed at a third of the body's
  width beside the engine as in a road car's bay) pokes out of its left sidepod, on the
  2.0 and the 2.0S alike ("The Skerry").
- Shots: `CAM="distance,height"` panics in its first frames, before the car exists
  (`src/shot.rs`); `EYE` stands in (the `screenshots` skill's `recipes.md`).

## Not done yet

- Engine: heads flow as their shape lets them (`ports.rs`), but the model's cams are
  abstract (shorter than real ones), so a real head feeds less than it would: the K24 with
  the K20R head no longer out-powers the K20R until race pistons go in, and the built K20R
  makes 190 kW (real naturally aspirated race K20s ~210–225); the F47 is held to its
  numbers only by a heavy shroud (0.4). Real cam durations would need every factory cam
  retuned ("Heads and the burn" in `src/physics/engine/CLAUDE.md`).
- Engine: Woschni's gas speed in the gas exchange and burn could use the charge's intake
  speed (`Charge::motion`) as the burn does, instead of the piston speed alone.
- Engine: heads have no tumble or swirl of their own: the burn knows only the port speed,
  so small-valve heads (the B16, the F47) burn as quickly as pent roofs.

- Gadgets ("Gadgets: sensors, gauges, the laptop"): gauges are HUD only, not drawn in the
  cockpit or the car's model; no factory car has any (race cars could); no oil pressure
  or EGT gauges yet.
- Laptop tuning (`laptop.rs`): a tune taken mid-drive shows as a small correction (the
  game puts it on when the server's answer comes, the server at its step); the dyno's own
  cams and boost page isn't on the laptop.
- Open country (`tools/bake/src/country.rs`, see "Map editing"): rivers mapped with a
  water area get no bank trees (the lake's ring keeps them out; trees along the area's
  outline would do); field trees only in meadows (88 on Gerach); no seasons; no view
  distance for small trees on the web (+7 % objects triangles in an open-country chunk,
  so not needed yet).
- Wind (`src/wind.rs`, "Trees in the wind" in the `visuals` skill): hedges don't sway
  (they're fences, `FenceKind::Hedge`); one direction everywhere, gusts the same over the
  whole map (no gust fronts crossing it).
- Crops (`src/crops.rs`, "Crops" in the `visuals` skill): only ripe grain and green crop,
  one look each (maize and other kinds need a kind per field in the map format); no
  seasons or harvest; cars drive through without flattening them; edges are recovered
  from the 2 m cells (straightened, at a verge along roads), not the real field outlines
  (not shipped): corners come out rounded, an edge kinks a little where it crosses a
  chunk's border (points there aren't moved), short wobbles stay where a crossing would
  have to move past its cell's side; their rustle is heard whatever the "Crops" setting.
- Watching another player (`src/watching.rs`): no driver's view of their car (chase only),
  none of their round's bars, menus, gates or the drag tree (the watcher gets no event
  view: sending them the watched player's, `Rounds::view_sent`, would show it all), nor
  their round's helicopters (`ToClient::Heli`); markers stay dark for the watcher.
- Events: shops aren't shown from the server's data like events are (user's decision:
  later); see "The game's side: the generic event view" in `src/events/CLAUDE.md`.

- Drag races: never driven with a real wheel, clutch pedal and H-shifter (the design
  leaves the car free at the tree so a clutch launch works; the AI launches through the
  same clutch input; only the keys' way is tested end to end), nor by two real games at
  once (two test games are; the opponent seen in shots is the AI's car, dead reckoned),
  nor with "Other cars' motion" set to simulated, nor in a browser ("Drag races").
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
  30 m is left out, shorter ones lie on the ground (`PATH_BRIDGE`).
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
  `KEY_SLIP`, `KEY_FREE_SLIP` …) are picks from tests, to tune by driving; pads' sticks
  get no slip window ("Keys and buttons" in `src/input/CLAUDE.md`).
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
  courtesy after `PATIENCE` (`traffic/mod.rs`, `give_way`).
- Traffic: single-lane stretches over `LONG` (200 m) stay out of the network: the 246 m
  of the 1.35 km lane on the map (the rest is off it) has no traffic (`traffic/network.rs`).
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
- Map editing: tunnels, piers; junction middles as one mesh; the ground isn't cut under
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
- `src/terrain.rs` split into the file format, the test fixtures and the road ribbons
  (the user's call).
- Net tests place cars by `ToServer::Put` (trusted placements, `net/tests/mod.rs`'s
  `teleport`); moving them from the server side would test the production path (the
  user's call).
- Dog boxes ("Cars", dog boxes): worn dogs never jump out of gear; the ignition cut's
  crack in the exhaust isn't heard (the firings only drop out for the cut, as `fill`
  goes to 0); while the clutch pulls the engine down after an upshift it passes a
  little more than the gears' rating, a trace of overload wear each shift.

## To check / never tried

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
- Tests: the full run is CPU-bound (~505 CPU-s on 16 cores, ~41 s); the longest, the
  `events::ai` laps, take 3–5 times as long as alone beside the engine bakes that use
  every core (`store::bake_once`). Baking on fewer threads under `cfg(test)` never tried
  ("Sandbox workflow").
- Other cars driven on here ("Other cars driven on here"; the setting "Other cars'
  motion: Simulated", `net/remote.rs`) and the seated dead
  reckoning were only measured in tests (drawn against the server's car),
  never looked at: no screenshot or video, not in the browser. The web build's cost per
  car wasn't measured (natively 2–3.5 % of a core). With the user's eyes: is the body's
  lean coming late (dead reckoned) visible, is simulated worth its cost.
- Other cars driven on here: the server sends the input ten times a second with the
  whole state; sending it with every state (30 a second, to watchers only) might close
  the gap to dead reckoning in where the car is when its driver changes what they do
  (slalom alone: 3.2 cm off against 0.6 cm). Never tried.
- Water: the water's material and the cars' wet one (`wet.wesl`) only tried natively
  under `WGPU_SETTINGS_PRIO=webgl2`, never in a browser; their frame cost on the web not
  measured (visuals skill, "Water", "Wading: wake, wet cars").
- Water: lakes take the lidar's surface inside them as their level; a drained pond in the
  lidar sits low under its banks (`tools/bake/src/water.rs`). Gerach's biggest water
  (the Main and its gravel lakes) looks right; other maps' rivers mapped as areas not
  seen.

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
