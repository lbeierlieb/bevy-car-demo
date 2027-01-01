# Screenshot recipes

Per-scene recipes for `tools/dev/shot.sh` (mechanics in `SKILL.md`). Frame numbers are
at lavapipe's pace; the shot's server runs on real time, so anything it does
(rescues, races) needs frames counted from when it starts.

## Cars

`PARKED=1` (see `SKILL.md`): the car stands on the spawn point with no traffic; the car
`TRIM` and the dressing ask for is there by frame ~30 (one with an engine the server
must bake maps for a few seconds later).

- The driver's view (cockpit) of any stock car: `PARKED=1 TRIM="chassis,0"`, 120
  frames, keys `c` with `KEYSHELD=80,121` (a menu holds the focus for some 70 frames
  after the start, and pressed before that `c` does nothing); `LOOK="yaw,pitch"` turns the head (degrees, yaw to the left, e.g.
  `LOOK=-40,-12` towards the passenger's side, `0,-25` down at the gauges). Chassis 0
  Vireo, 1 Merrow, 2 Tessel, 3 Aldine, 4 Bothy, 5 Harlow, 6 Corwin, 7 Skerry, 8 Linnet,
  9 Pipit, 10 Shrike.
  (`TRIM`'s second number is the engine: an automatic trim isn't reachable that way.)
- The instrument cluster (see "Instrument clusters" in `src/catalogue/CLAUDE.md`): the
  cockpit recipe with `LOOK=0,-12` and keys `cw` (revving in neutral: the rev counter's
  needle moves); by night `TIME=night`; any cluster in any car: `FITIDS="cluster.race-display.320-9000-7500"`;
  an indicator arrow lit: `STEP=0.05 TAPS="Period@40"` (right; `Comma`
  left) with `ALSO="110;112;114;116;118"`, and pick a frame it's lit in (8 of each 14).
  Another engine with the car's old cluster (the red band stale, the needle at the
  stop): `TRIM=0,0 FITIDS="engine.b16r,ecu.b16r"
  KEYSHELD=80,141`, 140 frames, keys `cw`.
- The cockpit far from the origin (the motorway, where layered parts flicker first, see
  `tools/models/CLAUDE.md`): without `PARKED`, `TRIM=1,0 PLACE="11023,-8900,70;11023,-8900,95"
  LOOK=0,-25 KEYSHELD=100,141`, 140 frames, keys `c` (placed twice: once alone it can
  come before the trimmed car does).
- A car's model as the game draws it, driving (not `PARKED`): `CARCAM="-4.2,1.8,3.2"`
  (front three-quarter), 150 frames in the start car (the Vireo), 170 with `CAR=n`, the
  chassis as above (`CAR=1` the Merrow, `CAR=2` the Tessel, `CAR=3` the Aldine, `CAR=4`
  the Bothy, `CAR=5` the Harlow, `CAR=6` the Corwin, `CAR=7` the Skerry, `CAR=8` the
  Linnet, `CAR=9` the Pipit); keys `c` for the driver's view. Checking a changed model: with a fresh
  `XDG_CACHE_HOME` (see `tools/models/CLAUDE.md`).
- Any stock car side on in the village: `PARKED=1 TRIM="chassis,option"
  CARCAM="-6,1.3,0"` (`TRIM=1,0` the Merrow).
- The Pipit, both trims (the 1.6 R4 on its wider track):
  `PARKED=1 TRIM=9,0` and `TRIM=9,1`, `CARCAM="-4.2,1.6,3.2"` (front three-quarter),
  `"-4.2,1.6,-3.6"` (rear), `"-6,1.3,0"` (side), `"-0.3,0.9,6"` (head on: the wheels
  under the arches), 90 frames.
- The Shrike: `PARKED=1 TRIM=10,0` (the 3.6; `10,1` the 4.0 R, wide and winged; `10,2`
  the 3.7 TT, wide), the Pipit's `CARCAM`s; its lamps with the "Lamps" recipes.
- The Vireo's bay: `PARKED=1 TRIM="0,2" UNFIT="Bonnet" CARCAM="-0.9,1.9,1.5,1.5"`
  (`TRIM` 0,0 the B16, 0,1 the B20, 0,2 the B16R; 2,0 the Tessel; 1,0 the Merrow; 3,1
  the Aldine with `CARCAM="-1.0,2.0,1.9,1.7"`; 4,0 the Bothy with
  `CARCAM="-1.0,2.4,1.9,1.6"`; 5,0 the Harlow 2.3T, 5,1 the 5.0, with
  `CARCAM="-1.0,2.2,2.0,1.6"`).
- The Harlow side on: `PARKED=1 TRIM=5,0` (2.3T; 5,1 the 5.0) `CARCAM="-6,1.3,0"`; in
  the game `CAR=5`.
- The Corwin: `PARKED=1 TRIM=6,0`, `CARCAM="-4.6,1.7,3.6"` (front three-quarter),
  `"-4.4,1.8,-3.8"` (rear), `"-6,1.3,0"` (side); in the game `CAR=6`.
  The rear glass's frame from the driver's seat: the cockpit recipe with keys `cb` (looking
  back); the vent post `LOOK=35,-2`.
- All cars in a row on a country road (each chassis with each factory engine, `LINEUP`'s first and count):
  `TRAFFIC=0 LINEUP=0,24 CARCAM="-9,3.2,34"`, 300 frames. Traffic close up in the village:
  `STEP=0.05 TRAFFIC=60 TRAFFICCAM="9,2.2,-4"`, 140 to 420 frames, several with `ALSO`: which cars come is chance.
- The Linnet: `PARKED=1 TRIM=8,0`, `CARCAM="-4.2,1.6,3.2"` (front three-quarter),
  `"-4.2,1.8,-3.6"` (rear), `"-1.6,1.3,2.6,1.9"` (the nose close), its bay `UNFIT=Bonnet
  CARCAM="-1.0,1.9,1.4,1.3"`; in the game `CAR=8`.
- The K cars: `PARKED=1 TRIM=2,0` (Tessel 2.0; 2,1 the 2.0R; 3,x the Aldine; 4,0 the
  Bothy) `CARCAM="-6.5,1.3,0"`.
- Steering lock from above (the wheels turned by holding `a`): `PARKED=1 TRIM=5,1
  FITIDS=harlow.knuckle.front-modified UNFIT="Bonnet,Fender,FrontBumper" CARCAM="-0.3,4.5,2.6,1.4"`,
  90 frames, keys `a` (FITIDS puts a knuckle into both front corners).
- A car's wheels from the front corner: `PARKED=1 TRIM=9,1 TIME=day CARCAM="-3.0,1.0,3.0,0.7"`,
  130 frames.
- Brakes behind the spokes: `PARKED=1 TIME=day WEATHER=clear TRIM=10,1
  CARCAM="-2.4,0.5,1.35,1.25"` (the Shrike 4.0 R's red calipers), 90 frames; with the wheel off
  `TRIM=5,1 UNSLOT="Wheel, front left"`, 240 frames. The booster and the master cylinder: a
  bay's recipe above.
- A brake at the car workshop: `TRIM=0,0 PLACE="-1566,-1329,150"`, taps `Enter@200;Enter@210`, 70
  `ArrowDown`s 3 frames apart from 216 (the 2.0's front caliper in the parts list), `Enter@429`,
  `ArrowRight@438;ArrowRight@442` (both at the front): its dialog, 460 frames; `ArrowDown@448;Enter@456`
  fits it with its disc and pads. Refused by the rim, in red: the same with a `CATALOGUE` that has
  `src/catalogue/testdata/parts/vireo/brake/front-big` in `vireo/brake/`, then `Enter@486`, 506 frames.
- Struts and springs: `PARKED=1 TIME=day TRIM=5,1 UNFIT="Bonnet,Fender" CARCAM="-1.7,1.05,2.0,1.4"`
  (the Harlow 5.0's, 100 frames; a well with its fender on is dark, `UNSLOT="Wheel, front left"`
  lets the corner down). One alone: the viewer at `corwin.spring.rear`.
- From below: the car on its roof, `PARKED=1 TIME=day TRIM=5,1 TOPPLE="0,60" CARCAM="-1.5,4.2,0.1"`, 130
  frames (the Harlow 5.0's gearbox, prop shaft and axle drive; `TRIM=9,1` the Pipit R4's
  all-wheel drive). A drive shaft behind its brake: `TRIM=0,1 UNSLOT="Wheel, front left"
  UNFIT="Fender,FrontBumper" CARCAM="-1.25,0.32,1.75,1.25"`, 240 frames.
- A gearbox at the car workshop: `TRIM=5,1 PLACE="-1566,-1329,150"`, `Enter@200;Enter@210`, 38
  `ArrowDown`s 3 frames apart from 216, `Enter` (the automatic's dialog, which offers it with its
  converter). Which row a part is: the ignored `rows_of_the_parts_list`.
- Tube at the fabrication shop: `TRIM=0,0 PLACE="-1700.5,-1300.2,150,94.5" PLACE_EXACT=1`,
  `Enter@200;ArrowDown*2@210;Enter@222` (the front pipe; `ArrowDown*1` the header), 300 frames;
  `ArrowDown*3@280;ArrowRight*12@292` then moves its bend up (red where it hits), 370 frames. With a
  swapped engine: a `CATALOGUE` with `src/catalogue/testdata/parts/vireo/engine-mounts/k-series.ron` in
  `vireo/engine-mounts/` and `FITIDS="vireo.engine-mounts.k-series,engine.k20,ecu.k20"`.
- Cooling: a nose bare, `PARKED=1 TIME=day TRIM=5,0 UNFIT="Bonnet,FrontBumper"
  CARCAM="-1.3,0.7,3.2,2.0"`, 100 frames (the Harlow 2.3T's radiator and front intercooler). At the car
  workshop, `TRIM=5,0 PLACE="-1566,-1329,150"`: `Enter@200`, one `ArrowDown` more from 216 than the
  ignored `rows_of_the_tree` says for the radiator or the fuel tank, `Enter`.
- The fuel pump's and the injectors' figures at the dyno: `TRIM=5,0 STEP=0.05
  PLACE="-2601,-3784,150" TAPS="Enter@190;ArrowRight@236;ArrowRight@240;ArrowRight@244"`, 300 frames.
- A shaft too short, refused in red: `TRIM=9,0`, the same with 75 `ArrowDown`s (the wide front
  subframe), then two more and `Enter`, 25 frames after it.
- A spring at the car workshop: `TRIM=5,1 PLACE="-1566,-1329,150"`, `Enter@200`, 18 `ArrowDown`s 3
  frames apart from 216 (the front right's), `Enter@276;ArrowDown*2@284;Enter@292` (a coilover
  spring's dialog, which says it doesn't go on the strut there); `ArrowDown*2@298;Enter@306` asks for
  it, and it's refused.
- The coilovers' perches at the alignment shop: `TRIM=7,0 PLACE="-1480,-1305,150" TAPS="Enter@190"`,
  260 frames.
- The brakes' balance at the alignment shop (only a car with a valve has it): `TRIM=7,0
  PLACE="-1480,-1305,150"`, `Enter@190`, nine `ArrowDown`s 4 frames apart from 215, 290 frames.
- The tire shop with the Vireo 2.0, a new wheel's rim, tire and figures: `TRIM=0,1
  PLACE="-2502,-1763,150" TAPS="Enter@200;ArrowDown*16@220;Enter@265;ArrowDown*3@275;Enter@290"`,
  360 frames; refused because it hits the well at full lock (205/55 R15 on all four): then
  `;ArrowDown*3@300;ArrowRight*3@312;ArrowDown*3@324;Enter@336`, 420 frames.
- **Burnouts, tire marks and donuts on the keys argument no longer work as written** (the next two
  and "Measuring tire smoke"): `settings/aids.cfg` counts for a steering wheel only, and Safe spins no
  wheels. In the mode Drift (`driving_mode drift` in the shot's `wheel.cfg`) the Merrow drove off the
  lot instead, into a tree or on to the brook. The fake wheel (the `fake-wheel` skill) wasn't tried.
- A burnout (tire smoke): the Merrow with traction control off in the shot's config
  (`settings/aids.cfg`: `traction_control false`), `TRIM=1,0 STEP=0.02 PARKED=1
  TAPS="KeyE@30"`, keys `w`, 120 frames (`CARCAM="-7,1.8,3"` from the side); the Vireo
  floored from the spawn without `STEP` runs onto a meadow by frame 150. A car comes with
  its engine running: don't hold `i` (pressed, it switches the engine off).
- Tire marks (arcs on REWE Baunach's lot), the Merrow as above: `TRIM=1,0 STEP=0.03
  PLACE_EXACT=1 PLACE="-102,2272,150,0" TAPS="KeyE@240" KEYSHELD="200,470"
  CARCAM="-9,7,0"`, keys `wa`, 470 frames: first gear goes in at frame 240, the car
  spins up and slides round, off the lot onto the meadow by the shot.
- A flat tire (popped: drawn flat, the car down on that corner): `PARKED=1 STEP=0.05
  FLAT="front left" CARCAM="-3.2,0.5,0,1.3"`, 260 frames (it pops at frame 160).

### Car glass

The Corwin parked, 100 frames, `WEATHER=clear` (else the server's weather cycle):
`PARKED=1 TRIM=6,0 TIME=day CARCAM=…` with `"-4.6,1.7,3.6"` (front three-quarter, the
sky in the windscreen and side glass), `"2.1,3.4,-4.7"` (from behind and above: the
sun's glint on the rear window beside the roof's broad sheen; the sun's direction is
fixed, `sky::SUN`, so this view is where it mirrors), `"-4.4,1.8,-3.8"` (rear, the side
glass at a grazing angle); the same with `TIME=dusk`, `TIME=night`, `WEATHER=overcast`,
and the cockpit recipe above (the view out must stay clear).
- Aero parts, bolt-on flares, the bucket seat (the tests' parts): a `CATALOGUE` that is a copy of
  `catalogue/` with `src/catalogue/testdata/parts` over it, `PARKED=1 TIME=day TRIM=0,1`, 90 frames:
  `FITIDS=vireo.rear-spoiler.wing CARCAM="-3.4,1.7,-3.6"` (`WING=12` its angle),
  `FITIDS=vireo.front-lip,vireo.canards CARCAM="-2.6,0.9,3.6"`,
  `FITIDS=vireo.diffuser CARCAM="-1.4,0.35,-3.6"`, the swan neck wing `TRIM=10,1
  FITIDS=shrike.rear-spoiler.swan-neck`. Flares want wider wheels than the car has: edit the copy's trim.
  From the bucket: the cockpit recipe with `FITIDS=vireo.seat-bracket,seat.carbon-bucket LOOK=0,-5`.
- "Seat and mirrors": `PARKED=1 STEP=0.05`, keys `c`,
  `TAPS="Escape@100;Enter@106;ArrowDown*5@110;Enter@122"`, 150 frames; `ArrowRight*10@160` the right
  mirror, the head turned to it (240 frames).

## The central menu

The menu opens on its first row and each screen gone into starts at its first row, so
arrows count rows; back focuses the row gone into. Controls, Bindings, Driving
(`XDG_CONFIG_HOME` fresh for the keyboard profile's rows): `TRAFFIC=0
TAPS="Escape@100;ArrowDown@110;Enter@115;Enter@130;ArrowDown@140;Enter@145;Enter@160"
bash tools/dev/shot.sh out.png 200`. The hub's rows are Driving, Menus, Map, Steering
and pedals: all four in one shot with `ALSO`, back and down between them, e.g.
`ALSO="200;265;330"` and `Escape@210;ArrowDown@220;Enter@225;Escape@275;ArrowDown@285;Enter@290;Escape@340;ArrowDown@350;Enter@355`
(the last screen at 395). `BINDLOG=every` logs the map's middle and scale, the car's
speed, what the bindings ask for and whether the central menu is open ("BINDLOG …");
the keys argument's `+` and `-` are + and - of a German keyboard (the zoom keys).
Close menu: bind it in a config of the shot's own (a `bind menu_close key:KeyQ 0 1`
line in its `wheel.cfg`) and tap `KeyQ`.

## Shops

`TAPS="Enter@190"` goes into the scene (points in `SKILL.md`).

- Gas station: "Pump" is the second row (`ArrowDown@236;Enter@240`); `FUEL=12` empties
  the tank to 12 L at frame 160 (`FUEL=12,0.85`: of E85). E85 is only where the shops file says so:
  `PLACE="43,2416,150"` (Tankstelle Baunach), the grade `ArrowRight*3@236`.
- The Vireo 1.6 TX: `TRIM=0,3`; its bay with the "Cars" recipe.
- Alignment shop with the scales: `PLACE="-1480,-1305,150" TAPS="Enter@190"`, 260
  frames (`CAR=5`: `Enter@200`, 280): the console's screen, the scales' readout box and
  the front left wheel on its pad are all in the first view.
- Paint shop: use `STEP=0.05` (60 frames to the thickest mist).
- Showroom rows: the car (`ArrowRight` the next; the Merrow is the second), the trim,
  "Buy it and drive it", the trade-in, "Start it".
- Dyno: the page is the first row (`ArrowRight` steps it: runs, ECU tune, cams and boost, injectors and
  knock), "Hold" the third; a hold needs ~200 frames more to settle.
- The ECU page with an aftermarket ECU's sensor and boost settings: a `CATALOGUE` with the tests'
  `ecu/` and `map-sensor/` (`src/catalogue/testdata/parts`) added, `TRIM=5,0
  STEP=0.05 PLACE="-2601,-3784,150" FITIDS="map-sensor.3-bar,boost-control.solenoid,ecu.programmable-4"
  TAPS="Enter@230;ArrowRight@300;ArrowDown*10@310"`, 390 frames.
- Direct injection: `TRIM=5,0` at the dyno as above, `TAPS="Enter@230;ArrowRight@300;ArrowRight@306;
  ArrowRight@312"`, 390 frames (rail pressure, the pump, the injectors). An ECU sharing the fuel out
  between both kinds: the tests' `d-series/` parts added to the `CATALOGUE` too, and first in `FITIDS`
  `d-series.intake-manifold.d23t-bosses,d-series.throttle-body.d23t,d-series.injectors.630-cc-min`;
  its table "Direct fuel %": `ArrowDown*15@306;ArrowRight*6@350` after the first two, 400 frames.
- Flex fuel at the dyno: `TRIM=0,3 FUEL=40,0.4 TAPS="Enter@230;ArrowRight@300;ArrowDown*10@310;ArrowRight*7@340"`,
  400 frames (the last map is "More spark on E85"); a whole run (`Enter@230;ArrowDown@300;Enter@310`) takes
  1100.
- The dyno waiting for the server's maps of a cam change: `STEP=0.05
  PLACE="-2601,-3784,150" TAPS="Enter@190;ArrowRight@236;ArrowRight@240"
  LOGS="cams=5@246"`, 249 frames ("Working out the engine… 0 s"; 262 frames: "Fitted.").
  The bake is ~1 s of real time, and maps once fetched are cached: give the shot an
  empty `XDG_CACHE_HOME` each time, or it fits at once.
- What doesn't fit, in red on the lift: no shipped part does that, so with a catalogue of the shot's
  own (`CATALOGUE`): a copy with `src/catalogue/testdata/parts/tessel/engine-mounts/h-series.ron` in
  `tessel/engine-mounts/`, then `TRIM=2,0
  FITIDS="tessel.engine-mounts.h-series,engine.h50,ecu.h50" PLACE="-1566,-1329,150"
  TAPS="Enter@200"`, 240 frames (a V8 across the hatch). Before it's asked for: only the mounts in `FITIDS`, 31 `ArrowDown`s
  3 frames apart from 216 (the engine's row in the tree), `Enter`, `Enter` 16 frames on (the V8's
  dialog, which says and shows what it would hit), 80 frames more.
- A part looked at closer, how a tube runs: the tree's row (the ignored `rows_of_the_tree` says how
  many presses down), then `Enter` and 50 frames for the camera to get there. `TRIM=5,1
  PLACE="-1566,-1329,150"`: the prop shaft 34 presses, the silencer 37 (36 in the Vireo; a place taken empty shows the rest of the line), the
  front right spring 18; `TRIM=0,0`: the engine 31, the front bar 26.
- An exhaust's tips from behind: `PARKED=1 WEATHER=clear TRIM=5,1 CARCAM="-1.0,0.3,-5.5"`, 90 frames. A gap:
  `UNSLOT="Catalyst"` on the lift, 34 presses to the front pipe.
- A coilover with its springs: `TRIM=5,1 PLACE="-1566,-1329,150"`, `Enter@200;Enter@210`, 58
  `ArrowDown`s 3 frames apart from 216 (the front coilover strut in the parts list), `Enter`, three
  `ArrowRight`s 8 frames apart (both at the front).
- Engine shop: `PLACE="120,2700,150"`, `TAPS="Enter@200;Enter@210"`, 235 frames: what it
  sells for the car's engine (the crankshaft, the pistons, the heads…). The engine itself is in
  the tree (below).
- The fitting window's first row is "Parts sold here" (the parts list: `Enter@210`
  after `Enter@200`; its first row the "Only what fits now" toggle, then the entries by
  group, sections not counted). The Linnet's list at the tuning shop: `TRIM=8,0
  PLACE="-1950,-3160,150" TAPS="Enter@200;Enter@210"`, 230 frames. The list's order:
  print `fit::parts_list` in a test (entries in the tree's slot order, what fits now
  first in each group).
- A tuning shop's dialog ("Buy it", "Where it goes" with the ship-to choice): the
  Linnet's N16: `TRIM=8,0 PLACE="-1950,-3160,150"`, taps `Enter@200;Enter@210`,
  `ArrowDown`s 3 frames apart from 216 to its row, `Enter`, some 255 frames: it doesn't
  fit the Linnet's trunk, so "To" shows the nearest car workshop.
- The tree (below the list's row) is in the shell's slot order (body
  panels, seats, corners, bars, drive shafts, front subframe → engine mounts → engine,
  …). Its rows need taps a few frames apart (`ArrowDown*10@206` moves only ~4): build
  them in a loop, `T="Enter@200"; f=206; for i in $(seq 37); do
  T="$T;ArrowDown@$f"; f=$((f+3)); done`. The start car's (Vireo 1.6) engine is the
  38th row (37 downs, the parts list's row first) at the car workshop: `ArrowRight` then opens it (its parts below),
  `Enter` goes to its screen (Take it off, Replace with new, "On it": intake manifold,
  exhaust manifold, …, then the wares). `UNSLOT="Engine"`: the same row, marked "No
  engine". Other cars' slots: count them from `the_tree_shows_the_engine_and_marks_what_is_missing`'s
  `tree_rows` (print `row.path` and `row.slot.name`).
- Garage park: `CARAT=frame` buys the `CAR` then (so the first car goes into the
  garage); `PLACE="-2680,-1793,150"`, `TAPS="Enter@200"` into the hall.
- Dealers (300 frames): `PLACE="-2560,-1700,150"` (used parts), `"-1380,-1150,150"`
  (used cars), `"100,2450,150"` (marketplace).
- The parents' house ("Get a free car") and the garage park's hall without a car: no
  recipe, nothing in the game leaves a player without a car now (see "Without a car").

## ECU logs

The catalogue has no programmable ECU: the recipes that fit one need a `CATALOGUE` with the tests'
`ecu/` (`src/catalogue/testdata/parts`) added, and fit it with `FITIDS` (as "The ECU page with an
aftermarket ECU" above).

Hooks (`src/shot.rs`, `logs`): `ECU="id@frame;id@frame"` fits parts by id, each into the
first slot of its kind (an ECU, injectors, a knock sensor; the car `PLACE`d at a shop
selling them: the tuning shop `-1950,-3160`); `LOGS="start@F;up@F;stop@F;save=note@F;
view=N@F;view=dyno-N@F;dyno@F;dynostop@F;delete=N@F;spark=D@F"` (N counts the saved logs
from the newest; `view=99` the list; `spark=12` advances the dyno copy's spark maps 12°).
Keep one `DATA` folder: the car with its parts and the logs stay in `alone.db` there
(the shot's server's `--alone`) from shot to shot.

- A programmable ECU: `PLACE="-1950,-3160,150" ECU="ecu.programmable-4@175"`.
- Driving: **no `STEP`** (the server runs on real time; with `STEP` the game's
  inputs come too slowly, the server drives its car on guesses and the log is nonsense):
  `LOGS="start@158;up@166;up@174;up@186;up@204;stop@330;save=…@335"`, 480 frames, keys
  `we`.
- A dyno pull (the server runs its car in real time; the copy on the rollers that's
  shown and logged is the game's, on the game's time: `STEP` is fine): `STEP=0.05
  PLACE="-2601,-3784,150" TAPS="Enter@190;ArrowDown@236;Enter@240"
  LOGS="dyno@230;dynostop@860;save=…@880"`, 900 frames.
- Injectors and knock: a Tessel K20 (`CAR=2`, its knock sensor from the factory) at the
  tuning shop with `ECU="injectors.440-cc-min@175;ecu.programmable-4@185"`, 230 frames;
  then at the dyno `STEP=0.05 TAPS="Enter@190;ArrowRight@236;ArrowRight@240;
  ArrowRight@244"` (the "Injectors and knock" page: fitted 440s, the ECU still thinking
  242), 270 frames; ten `ArrowDown`s four frames apart from 250 scroll to the knock
  control settings. A knock event: the K20 with only the programmable ECU, a dyno pull
  with `LOGS="dyno@230;spark=12@232;dynostop@860;save=…@880"`, then the viewer
  (`view=0`; knock and the retard are plotted by default): `TAPS="ArrowRight*26@200;
  Enter@240;Enter@250"` zooms into the tip-in into fourth at 0:08.
- The viewer: `LOGS="view=N@150" TAPS="ArrowRight*25@200"` (the graph has the focus;
  each press moves the cursor 1 % of the view), 290 frames; from the dyno's room
  `TAPS="Enter@190;…" LOGS="view=dyno-N@215"`, then `ArrowDown@300;ArrowDown@305;
  ArrowDown@310;Enter@316` is "Show this point in the ECU grids" (keep the right
  arrows done before, or they turn the dyno's rows).
- The REC on the HUD: `LOGS="start@170"`, 260 frames; the save panel: `LOGS="start@170;
  stop@230"`, 280 frames.

## Water

`PARKED=1`, 90 frames; the time of day by `TIME` (see "Lamps"), `WATER=simple`
or `detailed` (the graphics setting, saved: pass it each time).
- A stream through a village: `EYE="2687,-4030,7,2687,-4055"`; close up along it
  `EYE="2680,-4042,2.5,2700,-4058"`; from above `EYE="2687,-4040,25,2687,-4048"`.
- A pond in the forest: `EYE="-1555,-1860,10,-1555,-1901"`; from above (its shore)
  `EYE="-1555,-1870,35,-1555,-1885"`.
- Streams meeting: in the village above, from above `EYE="2687,-4045,20,2687,-4054"`;
  a ditch falling into another (a weir: foam), from above `EYE="2395,727,25,2395,737"`,
  low `EYE="2392,746,4,2398,737"`.
- A stream running into a lake: from above `EYE="652,2982,30,652,2990"`, low
  `EYE="664,2978,3,650,2992"`; one falling into the Main between steep banks
  `EYE="4578,1607,8,4578,1617"`.
- A forest brook (bends, steep banks): `EYE="-2904,-404,18,-2904,-414"`.
- The biggest gravel lake (0.45 km²): `EYE="3276,1627,12,3181,1722"`.
- The Main (the biggest water, mapped as an area): `EYE="2497,2675,12,2518,2725"`.
- A car wading in the stream: `STEP=0.03 TAPS="KeyE@22" PLACE_EXACT=1
  PLACE="2700,-4058,20" CARCAM="-6,1.6,0"`, 70 frames, keys `w`.
- Into that stream at 45 km/h across the road (bow wave, splash, spray): `STEP=0.03
  TAPS="KeyE@22" PLACE_EXACT=1 PLACE="2702.7,-4049.7,20,23,10" CARCAM="-4.5,1.2,5"`,
  47 frames (the front wheels just in; out the far side by ~62), keys `w`. Just out, wet
  (sunlit side): the same with `KEYSHELD="21,64" CARCAM="4.5,1.3,1.5"`, 68 frames; a
  minute later, dry: `STEP="0.03,0.25@68"`, 308 frames.
- A wake on the Main, along its shallow shore at 45 km/h: `STEP=0.03 TAPS="KeyE@22"
  PLACE_EXACT=1 PLACE="2478,2729,20,-62,11" CARCAM="-2,7,-13,-5"`, 110 frames, keys `w`.
- A ghost car in the Main with the water behind it (blended things over water):
  `GHOST=1 PLACE_EXACT=1 PLACE="2478,2729,150,-62" CARCAM="8,3,0"` (from the lake) or
  `"0,3,9"`, 230 frames. A name tag over it: two players (the `screenshots`
  skill), Anna with that `PLACE`, Ben with `PLACE="2462,2700,150"` (the server only
  sends cars nearby) and `PROXYCAM="9,3,62"`, 420 frames (Anna 750).
- Depths around a point as a text map (finding a shallow line to drive along): the
  ignored test `probe_depths` in `wading.rs`, `PROBE="x,z,half,step"` (one digit per
  10 cm).
- WebGL 2's limits: `WGPU_SETTINGS_PRIO=webgl2` with `view near` in the config (see the
  `visuals` skill), e.g. the pond.

## Weather

`WEATHER=<state>` (the shot's server holds it, so the roads are as wet as that state
soaks them; `SKY` alone holds the sky but not the roads' wetness, which is the told
timeline's), a config dir of its own, `BUILDINGS=detailed`:
- A village street in rain: `WEATHER=rain TIME=day STEP=0.05 TRAFFIC=6
  EYE="1953.9,769.8,1.8,1959.2,841.0,1"`, 140 frames (`TIME=dusk`, `WEATHER=clear` for
  the dry road to compare, `heavy-rain`).
- The cockpit in heavy rain (drops on the windscreen): `WEATHER=heavy-rain PARKED=1
  TRIM=1,0 KEYSHELD=80,121`, 120 frames, keys `c`.
- Traffic spraying on the motorway: `WEATHER=heavy-rain STEP=0.05 TRAFFIC=60
  PLACE="4695.18,1486.42,150" TRAFFICCAM="11,2.0,0,-3"`, 260 frames.
- Fog at dusk with the lamps on, a car coming: `WEATHER=fog TIME=dusk STEP=0.05
  TRAFFIC=40 TRAFFICCAM="-14,2.0,0,-2"`, 240 frames.
- WebGL 2: `WEBGL=1 PRESET=low` with the street's, `MESHES=100,160` (the rain is one
  blended draw).
- Frame costs in rain: "Measuring a drive" with `WEATHER=heavy-rain` (`FRAMES=800`).

## The sun over the day

A clear sky, `STEP=0.05 TRAFFIC=20`, a config dir of its own; several times in one shot:
`TIME="06:45;12:00@160;16:00@190;17:30@220;00:00@250" SKY=clear ALSO="158;188;218;248"`, 278
frames:
- Open country with trees, the evening sun over the hill:
  `EYE="-1750,1300,1.6,-2200,1050,1"` (long shadows over the road, the sky's glow, crops).
- Driving into the evening sun: `PLACE="-3440,-2792,200,68,15"` (the same again at each time's
  frame), the driver's view with keys `c`, `KEYSHELD=80,121`.
- A village street: Reckendorf's ("Villages"). Over the big lake (the glint):
  `EYE="3276,1627,8,3080,1560"`.
- The sun and the moon changing over: `17:45`, `17:55`, `18:08`, `18:20`, `18:50`.
- With `GRAPHICS="post off@1"`, and `WEBGL=1 PRESET=low` (one cascade).
- What the cascades draw in a town: `PLACE="645,2572,100" TRAFFIC=30 MESHES=200,230`.

## Trees

- The levels' ranges, a road along a wood: `STEP=0.05 TRAFFIC=0 PLACE="2565.7,-2869,150,-1"
  EYE="2565.8,-2861.0,2.4,2565.8,-2895.0,1,2.2"`; a village's edge with fruit trees, a tall hedge
  and firs: `EYE="1960.8,971.1,2.0,1952.0,1030.4,0,3.5"`; in a wood:
  `EYE="9057.0,-5630.0,1.8,9019.4,-5643.7,0,4.5"`. With `PRESET=low|medium|high`, or
  `GRAPHICS="trees simple@400"` to change them in one shot (some 40 frames until the chunks
  are there again).

## Trees in the wind

- A pair a second apart (the wind is seeded, so `STEP` makes it repeatable): `STEP=0.05
  EYE="-1555,-1880,3,-1580,-1905"` (broadleaves and spruces over the forest pond, their
  shadows on the bank), 100 and 120 frames; diff the two (Pillow:
  `nix shell --impure --expr 'with import (builtins.getFlake "nixpkgs") {};
  python3.withPackages (p: [p.pillow])'`): crowns' and shadows' edges change, trunk feet
  don't. WebGL 2: the same with `WGPU_SETTINGS_PRIO=webgl2` and `view near`.

## Graphics settings

Every setting off and on again while the game draws: a rendering error quits the game
("Quitting on a … rendering error", see "Graphics settings" in the `visuals` skill), so
a toggle that can't be drawn shows in the log and the shot is never saved. With a fresh
config dir (the High preset), `PARKED=1 STEP=0.05`, 480 frames, `GRAPHICS` 8 frames apart
from 100: `post off`, `post on` (twice), `contact off`, `contact on`, `car_reflections off|on`, `shadows off|low|medium|high`, `antialiasing
off|fxaa|msaa`, `view near|far`, `resolution 50|display|100`, `particles off|low|high`,
`buildings simple|detailed`, `water simple|detailed`, `trees simple|detailed|leafy`, `trees_sway off|on`, `crops
off|canopy|tufts`, `mirrors off|rear-view|all`, `mirror_resolution low|high|medium`, `mirror_limit off|on`
(in the Corwin's seat: `TRIM=6,0`, keys `c`, `KEYSHELD=80,121`), `motion_blur high`, `post off`, `antialiasing fxaa`, `post on`,
`motion_blur low|off`, `antialiasing msaa`, `fps on|off`, `vsync off|on`, `frame_cap
30|off`; beside it `TIME="night@…;server@…"`. Lavapipe is Vulkan:
WebGL 2's limits aren't tried.

## Contact shading

Off and on in one shot with time held still, then the two pictures' difference (ImageMagick:
`-compose difference -composite -evaluate multiply 4`) shows what it does and nothing else:
`PARKED=1 TIME=12:00 SKY=clear STEP="0.05,0@120" GRAPHICS="contact off@126" ALSO=125`, 131
frames, a config dir of its own. The cabin: `TRIM=6,0 KEYSHELD=80,121`, keys `c`, time held from
135 on. Streets with parked cars: `EYE` of "Villages", held once their chunks are here (200).

## Foliage

The setting is `foliage on|off` in the shot's own `graphics.cfg` (or `GRAPHICS`; switching makes
all chunks again, so give it some 100 frames). The chase view and with key `c` the driver's: a
meadow by a road `PLACE="-951.7,-3003.8,150,53"`, 340 frames. By `EYE` at 1.2 to 1.6 m: a wood's edge
`"-2483.2,1604.2,1.6,-2454.1,1606.1,0,1.0"`, a village's lawns `"1775.5,-4050.6,1.6,1781.2,-4080,0,1"`, a
slope `"2300.9,-2697.4,1.9,2304,-2727,1,1.5"`, a stream's bank `"2392,746,2,2398,737,0,1"`. An error in
the shader shows only in the shot's log ("failed to process shader").

## Car reflections

Off and on in one shot, time held still: `STEP="0.05,0@110" GRAPHICS="car_reflections off@1;car_reflections
on@121" ALSO=119`, 128 frames, a config dir of its own. Cars from the side in open country:
`LINEUP=6,2 CARCAM="-6.5,1.3,0" TIME=12:00 SKY=clear`, held from 210 on (the row comes late); dark and light ones by a `CATALOGUE` copy with
other `paint`s in the cars' `trim/` files.

## Profiling (Tracy)

The `profile` feature (native only) makes the game a Tracy client: bevy's spans (every
system, render graph nodes, the GPU's passes by timestamp queries where the driver has
them, a frame mark per presented frame) and ours (`profile_span!`, e.g. the parts of a
chunk's build, a car step, the prediction's replay). Without the feature the spans are
nothing, so add them freely in heavy code.

- The GUI must speak the client's protocol: `tracy-client-sys` is pinned in
  `Cargo.toml` to the release `nix/tracy.nix` builds (`nix run .#tracy`, with
  `tracy-capture` and `tracy-csvexport` in the package). Change both together (the
  sources the package needs are listed in that release's cmake/vendor.cmake).
- For the user: in the dev shell `cargo run --features profile` (the release-dev
  profile; on a server of one's own `FEATURES=profile bash tools/dev/run-local.sh`),
  and `nix run .#tracy` beside it, Connect (localhost), drive where it
  stutters, stop, then File, Save trace (a `.tracy` file to send). Headless:
  `tracy-capture -o out.tracy -s 20` while the game runs.
- In the sandbox: `FEATURES=shot,profile bash tools/dev/shot.sh …` with `tracy-capture`
  beside it (the recipe "Measuring a drive" below);
  `tracy-csvexport -s $'\t'` gives each zone's count, mean and longest (`-e` self
  times, `-u` every one with its time, to line them up with long frames). Lavapipe's
  frames take hundreds of ms, so only the CPU spans mean anything.
- Never ship `profile`: it costs a little every frame and streams to whoever connects
  on Tracy's port.
- Allocations: `profile` brings `allocs` (`src/allocs.rs`, also alone and on the web): a
  counting global allocator, Tracy plots a frame, and "ALLOCS" warning lines (allocations
  and bytes a frame: mean, median, p99, most); `CAR_SIM_TRACY_ALLOCS=depth` gives Tracy every
  allocation with its call stack (slow).

## Measuring a drive

Baunach towards Breitengüßbach in the normal world, profiled (see "Profiling (Tracy)"
above): `FEATURES=shot,profile TRAFFIC=30 STEP=0.1 SLOWFRAMES=50
DRIVE="20,150;645,2572;2600,4360"`, 2000 frames (some 3.5 km; half an hour on lavapipe
with the High preset). The shot's server is built with `profile` too and takes Tracy's
port first: the game listens on the next (`ss -ltnp`, then `tracy-capture -p port -f`).
The motorway: `DRIVE="30,150;2359,4398;5482,678"` (the sprint "Autobahn Kurz", 2100
frames). `tools/dev/tracy/drive.sh OUTDIR [baunach|motorway]` runs either with the
capture beside it (a fresh config folder, the default preset; `MESHES` and the like pass
through). Afterwards build the server again with plain features (a shot leaves a
`shot,profile` one in `target/sandbox`).
- Summaries (`tools/dev/tracy/`, each script's header says what it prints; in the dev
  shell, `tracy-csvexport -u -s $'\t' game.tracy | python3 -I <script>`, piped, never
  written whole to the RAM-backed disk: gigabytes): `spans.py` every main-app system's
  p99 and worst a frame and the worst frames' longest systems (the render world's left
  out); `frames.py` the main thread's streaming work a frame (the systems that follow
  the map's groups, its list `STREAMING`: add a new one there) and the worst frames
  less the shot's own `shot::drive`; `town.py` ms a frame and worst by span over a range
  of frames; `spawns.py` frames by the chunks spawned in them, with what new meshes cost
  and their upload; `inframe.py` the longest spans within one frame. Frames from 151 on:
  the join and `DRIVE`'s route search at frame 150 are the shot's own. Delete the trace
  once summarised.
- Streaming is judged by its worst frames, not averages (user's decision): the worst
  `main app` frame and the streaming work's p99 and worst a frame. Lavapipe's load
  stretches everything: a run where untouched systems (egui, the car step) are slower
  than usual was on a loaded host; run it again.
- Frame costs in town (the rule in the root note's cross-cutting rules): this drive, with
  its traffic and the parked cars drawn. Frames about 200–700 are Baunach, 1450–1900
  Breitengüßbach, 900–1300 open country between: compare a span's ms a frame over those
  ranges (`town.py FROM TO`) and the main app's per-frame median. 800 frames cover
  Baunach; at night with `TIME="night@100"` (the lanterns' lights).
- The sandbox's main app is mostly `STEP`'s twelve physics steps a frame and its town
  difference small; real hardware shows more (frames there are the user's traces).
- Allocations a frame: `FEATURES=shot,allocs` (no Tracy needed), the same drive, 800
  frames: the "ALLOCS" lines in the shot's log, each over `allocs::WINDOW` frames.
- Headless, without rendering: `a_streamed_drive_through_baunach_has_no_long_frames` and
  `a_streamed_drive_along_the_motorway_has_no_long_frames` (ignored, each run alone)
  print the longest frame of a streamed player along those drives and fail on a long one.

## Measuring tire smoke

(Needs a new way to drive, see the burnout's recipe in "Cars".) Donuts on REWE Baunach's lot (the
tire marks' recipe, chase camera): a fresh config dir
with `settings/aids.cfg` saying `traction_control false`, `PRESET=high TRIM=1,0 STEP=0.03
TRAFFIC=0 PLACE_EXACT=1 PLACE="-102,2272,150,0" TAPS="KeyE@240" KEYSHELD="200,460"
SMOKE=300,450`, keys `wa`, 460 frames: thick smoke from about frame 300 until the car
leaves the lot at 450. Two runs of one build don't repeat to the pixel (the slide and
the smoke differ a little, as much as across a change): compare `SMOKE`'s figures. With `FEATURES=shot,profile` and `tracy-capture` beside it (as in
"Measuring a drive"), `town.py 300 450`: the spray's systems are its CPU cost; on
lavapipe the blending is CPU work too, in `render_system` (compare with
`GRAPHICS="particles off@150"` in place of `PRESET`, which would set them again every
frame).

## Motion blur

A config dir whose `graphics.cfg` says `motion_blur low` (or `high`, `off` to compare),
on the motorway at 120 km/h, coasting: `STEP=0.03 TRAFFIC=0
PLACE="4695.18,1486.42,100,0,33"`, 140 frames (placed earlier, the car isn't there yet):
the guard rail and the lane dashes blur, the car stays sharp. Frame times without
`STEP`, with `PRESET` and `FRAMETIMES`.

## Mirrors

What the mirrors show (see "Mirrors" in the `visuals` skill), in the Corwin's seat:
the cockpit recipe (`PARKED=1 TRIM=6,0 KEYSHELD=80,121`, keys `c`), `LOOK=-35,8` the
interior mirror and the right door mirror. Closer: a config dir whose
`display.cfg` (in its settings folder) says `driver_fov 30` (the least). A car behind: two
players (`SKILL.md`), Anna in the Corwin's seat at `PLACE="-2986,-1954,150"`, Ben at
`"-2986,-1975,150"` behind her; `TIME=night` for his lamps. The setting off: `GRAPHICS="mirrors
off@100"` with a config dir of its own. To see what a mirror's camera sees, copy its
transform and projection onto the main camera for a shot (a scratch change, not kept).

## Crops

- Ripe grain both sides of a track: `STEP=0.05 EYE="1604,-1052,2.5,1640,-1064,1"`, 100
  frames (the edges along the verge, tufts in front; the foot on the soil close up:
  `EYE="1610,-1050,1.3,1625,-1040,1"`); waves from 6 m up, a pair a second
  apart: `EYE="1604,-1052,6,1660,-1020"`, 100 and 120 frames (diff them as in "Trees in
  the wind"); from above `EYE="1560,-1100,70,1660,-1000"` (the waves' bands on several
  fields). Green crop: `EYE="4357,-1422,2.5,4350,-1380,1"`. More spots: the ignored
  `crops::tests::crop_costs` prints roads through each crop and a coarse chunk half
  crop (a coarse field from above: `EYE="4752,-260,70,4752,-144"`).
- Settings from the config dir (its car-sim/settings/graphics.cfg): `crops off|canopy|tufts`;
  dusk `TIME=dusk`; WebGL 2 `WGPU_SETTINGS_PRIO=webgl2` with `view near`
  and `crops canopy` (the web's).
- Frame cost: "Show frame rate" (`fps on`) shows `STEP`'s time under `STEP`: leave
  `STEP` out to read lavapipe's.

## Lamps

The time of day: `TIME=night` (or `day`, `dusk`; see `TIME` in `SKILL.md`), with
post-processing on (the default preset's).
- Braking from behind: `PARKED=1 CARCAM="0,1.6,-7"`, 60 frames, keys `s`.
- Reversing: `TAPS="KeyQ@40"` (the car stands in neutral: Q is R; after `TRIM`'s car
  is there, by frame ~30);
  each chassis from behind `PARKED=1 TRIM="c,0" CARCAM="0,1.5,-5.5"`, 60 frames; at
  night with `CARCAM="-3,2.2,-7"` the ground behind shows lit.
- Our car's indicator: `PARKED=1 CARCAM="0,1.6,-7" STEP=0.05 TAPS="Period@40"` (right;
  `Comma` left, `Backslash` the hazards), about 70 frames; the blink is 14 frames at
  `STEP=0.05`, 6 of them dark: if it's dark, a few frames more or less.
- Traffic braking: `BRAKING=1 TRAFFICCAM="9,2.6,0"`, 240 frames (follows the nearest
  traffic car with its brake lamps lit).
- Traffic signalling: `SIGNALLING=1 TRAFFICCAM="9,2.4,0"`, 240 frames (the nearest car
  with an indicator on: by day the roadster turning right at the junction by the
  stream); the shot may fall in the blink's dark part (0.3 of 0.7 s): try a few frames
  more with `STEP=0.05`.
- Traffic's hazards: a car broken down on the motorway's shoulder at night:
  `TRAFFIC=60 BREAKDOWNS=1 HAZARDS=1 STEP=0.05 PLACE="4695.18,1486.42,150"
  TRAFFICCAM="9,2.6,0,-5"`, 650 frames (`TIME=night`; `BREAKDOWNS=1` breaks one down
  some 300 m off a few seconds after the car is on the motorway, in real time, so it
  needs the frames; `HAZARDS=1` keeps `TRAFFICCAM` to cars with both indicators on).
- A car drawn while a ghost (bought on the dealer's marker), then driven off it:
  `CAR=5 CARAT=185 PLACE="-1476,-1213,150;-1476,-1180,240" CARCAM="0,1.6,-7"`, 320
  frames, keys `s` or `TAPS="KeyQ@290;KeyQ@300"`.

## Rescue helicopter

The rescue runs on the shot's server in real time (not `STEP`), so tap R and shoot
soon after: `TAPS="KeyR@30" HELICAM="-40,12,-30" bash tools/dev/shot.sh out.png 44` (the
server has the car from frame ~30 to ~54). `TOPPLE="side,frame"` (car onto its roof off
the road) is sent as a `Put`, which the shot's server takes.

## Quick travel

The window (the central menu's third row; its list starts at the first point):
`TRAFFIC=0 TAPS="Escape@100;ArrowDown*2@110;Enter@116" bash tools/dev/shot.sh out.png 170`.
The rocket's flight (see "Quick travel" in `src/travel/CLAUDE.md`): the server flies it
in real time, so slow its clock with `CAR_SIM_TRIP_PACE` (0.1: the 15 s trip takes 150 s,
some 600 frames) and take a shot every few frames with `ALSO`; choose the point after
`PARKED`'s placing: `CAR_SIM_TRIP_PACE=0.1 PARKED=1 TRIM=6,0 CARCAM="-9,3.5,7"
TAPS="Escape@170;ArrowDown*2@180;Enter@186;Enter@200" ALSO="205;215;…"` (the shell
growing round the Corwin, the launch from beside it; at a pace of 0.05 `ALSO` every 3
frames from 200 catches the shell closing); without `PARKED` and `CARCAM` the chase view
follows it over the clouds and down under the chute (`TRAFFIC=0`, a pace of 0.2: about
700 frames to the landing, the descent through the clouds near frame 550). Another
player watching it go (see "Two players"; the server started with `CAR_SIM_TRIP_PACE=0.1`
in its environment): Anna `PLACE="-2986,-1954,150"`
`TAPS="Escape@260;ArrowDown*2@270;Enter@276;Enter@290"`, 900 frames; Ben 25 s later
`PLACE="-2986,-1975,150,180" PROXYCAM="70,12,200,1"`, `ALSO` every frame from 330 to
420 (the rocket climbing away from a fixed eye, fading into the haze). A travel point from a car standing
on it: `PLACE="x,z,150,yaw" PLACE_EXACT=1` with the list's x, z and minus its heading
(`PLACE`'s angle is `car::heading`'s, not the compass), 230 frames.

## Races

Shoot a few frames after the start (the server runs on real time while a shot renders
slowly); the marker waits for choose, so `Enter@194;` comes first in `TAPS`; the lobby
opens with the focus on "Leave".

- The Hillclimb: `PLACE_EXACT=1 PLACE="-73,2290,150"`, `CAMAT="-2467,-2412,22,14"` over
  the first corner,
  `TAPS="Enter@194;ArrowDown@200;Enter@204;ArrowDown@216;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowRight@234;ArrowDown@236;ArrowDown@238;ArrowDown@240;ArrowDown@242;ArrowDown@244;ArrowDown@246;ArrowLeft@250"`
  then `ArrowUp` every 2 frames 252–270 and `Enter@274` (two AI drivers, hard, collide
  off, start), 348 frames.
- The lobby's grid order (two AI drivers added, the focus on the second's arrow):
  `PLACE_EXACT=1 PLACE="-73,2290,150"
  TAPS="Enter@194;ArrowDown@200;Enter@204;ArrowDown@216;ArrowDown@220;Enter@224;Enter@228;ArrowUp@234;ArrowUp@238;ArrowUp@242"`,
  260 frames. With AI drivers in, the racers' arrows are stops of their own for the
  arrow keys: recount the taps of the recipes here that go on past "Add AI driver".
- The RING (with the RING race added to `assets/events.cfg`, not committed):
  `PLACE_EXACT=1 PLACE="-62,2280,150" CARCAM="-7,4,6,-8"
  TAPS="Enter@194;ArrowDown@200;Enter@204;ArrowDown@216;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowDown@234;ArrowRight@236;ArrowDown@240;ArrowRight@242;ArrowRight@244;ArrowRight@246;ArrowUp@250;ArrowUp@252;ArrowUp@254;ArrowUp@256;Enter@258"`,
  266 frames: two AI drivers at hard on the grid behind the player;
  `CARCAM="-5,6,-12,2"`, 360 frames: one goes by the player's car on pole.
- Barriers (only while our round runs): a time trial on the Grubenholz-Schleife (the
  chooser's focus starts on "Time trial", the trial's lobby on "Start"):
  `PLACE_EXACT=1 PLACE="-73,2290,150"
  TAPS="Enter@194;Enter@200;ArrowDown@204;ArrowDown@206;ArrowDown@208;ArrowRight@210;ArrowUp@212;ArrowUp@214;ArrowUp@216;Enter@220"`
  (the lobby's rows: Start, Leave, "You drive", Route), 250 frames. The trial's car
  choice: `TAPS="Enter@194;Enter@200;ArrowDown@206;ArrowDown@208;ArrowRight@212"`, 240
  frames (the first trim, with the note on lending); the barrier at (−2942, −1938) from the route's road
  `EYE="-2958,-1935,2,-2942,-1938.4"` (close: `EYE="-2949,-1934,1.6,-2942,-1938.4"`),
  at night with `TIME=night`; the map with `;KeyM@236` added to
  `TAPS` (the keys argument `m` opens it too early: the marker then takes no Enter). In
  the race editor: the route copied from `assets/events.cfg` into a file, `BIN=races
  ARGS=<file> EDITCAM="-2968,-1930,18,-100,-30"`, 90 frames; with
  `EDITKEYS="KeyB@25" CLICK="265,450,40;395,200,55"` the barrier tool takes the found
  barrier at the left away (a cross and "Open") and puts one by hand on that side road
  further up (pink disc, "Barrier", outlined as selected).

## Car hunt

`PLACE_EXACT=1 PLACE="-87,2286,150" TAPS="Enter@194"` opens the lobby alone (focus on
"Leave"), 230 frames. The cars row is six rows down: `ArrowDown*6@200` then
`ArrowRight@210` and so on choose a trim (one per press, 4 frames apart), 250 frames.
With three AI hunters: `TAPS="Enter@194;ArrowDown@200;Enter@204;Enter@212;Enter@220"`, 250
frames. A hunt with two of them after the car, looked back at: the taps after the second `Enter@212` go on
with `ArrowUp` every 2 frames 216–230 (each of them has three rows) and `Enter@234`,
`DRIVE="14,240;-97,2344;-87,3200" KEYSHELD="246,560"` and the keys `b`; 345 frames with `ALSO`
every 5 from 248 (how near they are when differs from run to run), `TRAFFIC=60` for plenty of
traffic among them. The lobby with one of them and the rules (Traffic) in sight:
`TAPS="Enter@194;ArrowDown@200;Enter@204"` and five more `ArrowDown`, 4 frames apart from 210,
250 frames.
An AI car hunted: `TAPS="Enter@194;ArrowDown@200;Enter@204;ArrowUp@212;ArrowUp@216;Enter@222"`
(the lobby, 240 frames), with `Enter@230` it starts. Seen from behind some 50 m on:
`DRIVE="30,258;-76,2372;4,2399;177,2531"`, 268 frames with `ALSO` each from 259 (when it comes by
differs from run to run; put on the road before it does, the player makes it turn round).

## Infected

`PLACE_EXACT=1 PLACE="-2727.8,-2225,150" TAPS="Enter@194"` opens the lobby alone (focus
on "Leave"), 230 frames. A round needs two: a player and an AI car the host adds do.
With two AI cars: `TAPS="Enter@194;ArrowDown@200;Enter@204;Enter@212"`, 240 frames; and
started, the AI cars driving off the lot: the taps go on with `ArrowUp` every 2 frames 216–226
and `Enter@230`, `EYE="-2742,-2252,4,-2727,-2222"`, 262 frames.
The fence south-east of the hall: `EYE="-2712,-2280,2.5,-2695,-2314"`.

## Drag races

`PLACE_EXACT=1 PLACE="-222.8,2086.7,150,10"` puts the car on the marker facing down the
strip (the start line and the tree show only once a run starts). `TAPS="Enter@200"` opens the lobby (focus on
"Run alone"); `AI="Enter@200;ArrowDown@206;ArrowDown@208;ArrowRight@210;ArrowUp@214;ArrowUp@216"`
turns the AI opponent on and goes back to the start row, `TAPS="$AI;Enter@220"` starts.
The run is on the server's real time, about 3 frames a second: staged a few frames
after the start, the green 14–20 frames after it; keys `ew` with `KEYSHELD="238,700"`
put first in and floor it about at the green (earlier: a red light), nothing steers or
shifts up (the hint about the rev limiter shows). The timeslip in the lobby: 520
frames with `KEYSHELD="262,330"` (the AI finishes, the round closes 20 s later). At
night: `TIME=night`.

## Villages

Views down a street (`EYE` with the road snap; 90 frames), houses `BUILDINGS=detailed`
or `simple`:
- Reckendorf towards its church (spire): `EYE="-1256.4,-944.0,1.8,-1315.1,-901.1,1"`.
- The village with the onion dome: `EYE="-2872.2,-2219.5,1.8,-2945.0,-2209.8,1"`.
- A village street east: `EYE="1953.9,769.8,1.8,1959.2,841.0,1"`.
- Sidewalks both sides, kerbs and a lowered kerb: `EYE="2991,-252.8,1.7,3033.4,-267.7,1"`.
- A cycleway: `EYE="-2213.4,-2287.5,1.7,-2252.5,-2295.9"`; forest paths:
  `EYE="3735.9,-3668.65,1.7,3761.5,-3680.0"`, `EYE="-2453.7,2622.5,1.7,-2477.5,2637.2"`.
- Shops and workshops (`BUILDINGS=detailed`, one far from the last needs some 200 frames):
  Reckendorf's supermarket over its lot `EYE="-1412,-1230,1.7,-1446,-1221"`, its car dealer
  `EYE="-1390,-1085,1.7,-1366,-1110"` and down the street to it
  `EYE="-1388,-1170,1.7,-1376,-1110,1"`, a big shop with a flat roof
  `EYE="2730,4324,1.7,2748,4353"`, a workshop `EYE="3292,-4,1.7,3312,-25"`.
- Works' halls: a metalworker's big one `EYE="2639,4038,1.7,2652,4076"` (its other end
  `EYE="2680,4046,1.7,2652,4076"`), a plastered one with five doors
  `EYE="2401,-4059,1.7,2370,-4043"`, among several `EYE="668,2044,1.7,700,2140"`, one lit at
  night `EYE="3562,4,1.7,3535,7"`. Village shops: Reckendorf's baker
  `EYE="-1253,-961,1.7,-1245,-952"`, one with a band down its street
  `EYE="2986,4538,1.7,2993,4560"`.
- Map points of OSM nodes: the frame is UTM 32 rounded to whole metres at Gerach's
  centre (`osm::Frame`); an awk port of `osm::utm` gets them within centimetres.

## Houses

The survey's shapes (see "Houses" in the `visuals` skill's night.md), `TRAFFIC=0`, 150
frames, `BUILDINGS=detailed` (or `simple`); before and after a change to the houses:
the old asset gives the box houses with the same binary (the shot's server reads
`assets/gerach.terrain` at its start, the game streams it: copy the old file in, shoot, copy back).
- Reckendorf's old core (half-timbered houses, the church's real tower) from above:
  `EYE="-1225,-985,45,-1285,-925"`; along its street `EYE="-1256.4,-944.0,1.8,-1315.1,-901.1,1"`,
  close to a gable `EYE="-1262,-934,1.8,-1290,-926"`.
- An L-shaped farmhouse and its yard from above: `EYE="2545,-4020,30,2572,-4050"`.
- Lit windows at night: `TIME=night`, `EYE="2991,-252.8,1.7,3033.4,-267.7,1"`.
- Rooftop panels on a survey roof: as in "Solar parks".
- The onion-dome village's street: `EYE="-2872.2,-2219.5,1.8,-2945.0,-2209.8,1"`.
- More: find shapes by kind or footprint in `Terrain::shapes` (`Shape::building`,
  `ShapePart::footprint`) in a test.

## Objects by the way

90 frames, `BUILDINGS=detailed` (the small pieces; `simple` for the shapes):
- A sandstone wayside cross by a country road: `EYE="2209,-456,1.7,2216.5,-466.2"`.
- A bus stop with a wooden shelter and its "H" sign in Reckendorf:
  `EYE="-1356,-864,1.8,-1368.5,-875"`; a glass one with a bench beyond the sidewalk:
  `EYE="-1060,692,1.7,-1066.5,701"`.
- An open hunting stand at a wood's edge: `EYE="-1061,2843,2.2,-1073.8,2834.6"`.
- A Bildstock in a village: `EYE="467.5,3053,1.6,462.9,3048"`.
- More: list `terrain.things` of kinds from `format::thing::GARDEN` on (kind, variant,
  place, angle) in a throwaway ignored test; a thing's front faces its axis's `perp`
  (angle a: front (-sin a, cos a)), so put the eye a few metres that way.

## Tall things

150 frames (the first shot after a build shows "Starting" longer), `TRAFFIC=0
BUILDINGS=detailed`; `EYE`'s seventh value aims up at them:
- A lattice mast across a field: `EYE="-488,219,1.7,-643.7,374.5,0,15"`; near,
  `EYE="-600,330,1.7,-643.7,374.5,0,18"`.
- A telecom tower over a wood: `EYE="-2071,-6080,25,-2071,-6189.6,0,40"`.
- An old transformer tower in Reckendorf: `EYE="-1051,-834,1.7,-1065,-842.5,0,4"`; a
  kiosk by the railway: `EYE="-733,133,1.6,-736.6,142.1,0,1.5"`.
- More: list the things of kinds from `format::thing::TALL` on as in "Objects by the
  way".

## Power lines

150 frames, `TRAFFIC=0 BUILDINGS=detailed`; `EYE`'s seventh value aims up:
- A 110 kV line of Donau towers across a field: `EYE="-4110,-4060,1.7,-4224.8,-3975.5,0,16"`;
  near, `EYE="-4190,-4010,1.7,-4224.8,-3975.5,0,18"`; from 380 m, the tower a fogged
  silhouette and the wires faint: `EYE="-3919,-4201,2,-4224.8,-3975.5,0,15"` (from 500 m
  the fog's end hides it all, as any tall thing).
- Wooden A-frames at a line's end by an old transformer tower in a village, the wires
  over the street: `EYE="-4255,-7735,1.7,-4293.8,-7740.5,1,6"`.
- A wooden A-frame at an angle: `EYE="2400,-3040,1.7,2415.3,-3062.3,0,6"`.
- A line leaving the map: its next tower beyond the chunks (drawn, not solid) over the
  hill: `EYE="10870,-9150,1.7,10458,-8655.4,0,20"`.
- A line's corridor through a wood, from 35 m up a tower: `EYE="-3890,-6770,35,-4072.1,-7148.5"`.
- More: list `terrain.power.supports` (kind, variant, placed, place, angle, height) in a
  throwaway ignored test.

## Pitches and cemeteries

120 frames, `TRAFFIC=0 BUILDINGS=detailed`:
- Reckendorf's soccer pitch, a goal from the penalty area:
  `EYE="-1600,-900,1.8,-1609,-878.7"`; along the pitch from behind the other goal,
  `EYE="-1620,-870,4,-1620.7,-926.7"`.
- A clay tennis court from behind its baseline: `EYE="-1663,-838,3,-1667.5,-859.2"`.
- A running track round a soccer pitch: `EYE="3200,-77,8,3150,-111"`.
- Reckendorf's cemetery among its graves and paths: `EYE="-1410,-1045,2.5,-1440,-1060"`;
  over its wall from the road: `EYE="-1460,-1020,1.7,-1430,-1055,1"`.
- More: `gerachs_pitches_are_painted_furnished_and_drivable` and
  `gerachs_graves_stand_in_their_cemeteries_and_are_solid` list them with
  `--nocapture`; the things as in "Objects by the way" (kinds from `format::thing::SPORT`).

## Solar parks

150 frames, `TRAFFIC=0 BUILDINGS=detailed` (`simple`: the tables' slabs on end posts).
The tables face south: look from the south (a larger z) to see the panels, from the
north their backs.
- Mapped rows from the track south of a park in the south-west:
  `EYE="-5462,-7921,1.7,-5435,-7952"`.
- The town's park behind its generated fence and kiosk, from the road:
  `EYE="450,2060,1.7,520,2020"`.
- The south-west's parks from 30 m up, a filled block's rows stepping along its slanted
  edge: `EYE="-5250,-7640,30,-5350,-7950"`.
- Rooftop panels (a pitched roof's south side, rows on a flat roof) over a village:
  `EYE="2835,-300,14,2840,-365,0,4"`; the other mapped roofs are at
  `2907,-183` and `3151,4458`.
- More: list the things of kinds from `format::thing::SOLAR` on as in "Objects by the
  way"; the roofs are the buildings with `solar` over 0.

## Plots, borders and drives

The plots (see "Plots" in `src/editor/CLAUDE.md`), `TRAFFIC=0 BUILDINGS=detailed`, 150
frames (fewer and the first shot after a build still shows "Starting"), from above
(`EYE` 45 m up, looking down onto a block) and along the street:
- Gerach's middle from above: `EYE="-3035,-1955,45,-2984,-2005"`.
- Reckendorf: `EYE="-1225,-985,45,-1285,-925"`, street `EYE="-1256.4,-944.0,1.8,-1315.1,-901.1,1"`.
- The onion-dome village: `EYE="-2855,-2265,45,-2910,-2215"`, street
  `EYE="-2872.2,-2219.5,1.8,-2945.0,-2209.8,1"`.
- The village east: `EYE="1915,735,45,1957,800"`, street `EYE="1953.9,769.8,1.8,1959.2,841.0,1"`.
- Sidewalks both sides: `EYE="2991,-252.8,1.7,3033.4,-267.7,1"`.
- Street lanterns at night: `TIME=night`, `EYE="2991,-252.8,1.7,
  3033.4,-267.7,1"`; `CAR_SIM_NO_STREET_LIGHTS=1` leaves the pool of lights out, with
  `FRAMETIMES=100` to compare.
- A back garden with a patio, shed, trampolines, a washing line and firewood (the
  things in the gardens), from 9 m: `EYE="-2768,-1752,9,-2767,-1774"`. Low eyes in a
  garden often stand in a house: find a garden's things in `Terrain::things` and look
  from the side away from the house.
For before and after, shoot the same list at the commit before (`git stash`, the old
`assets/gerach.terrain` comes with it) and after.

## Traffic at a narrow part

A single-lane stretch (see "Traffic" in `src/traffic/CLAUDE.md`), e.g. Itzgrundstraße in
Daschendorf (54 m round 2078, 787), from above with the car parked out of the view:
`TRAFFIC=60 STEP=0.1 BUILDINGS=simple`, `PLACE` and `CAMAT` near it, 400–800 frames. Whether
someone is waiting at a line in the shot's frame is luck; the tests (`cross` in
`traffic/tests/bridge.rs`) are what show the waiting. (Baunach's bridge has two lanes on our
map: `CAMAT="547,2600,70,55"`.)

## Traffic on slip roads

`TRAFFIC=60 STEP=0.1 BUILDINGS=simple`, 500 frames: the motorway interchange and its
B-road junction from above, `PLACE="3350,3700,20" CAMAT="3080,3720,160,190"`;
Reckendorf's slip lanes off the B 279, `PLACE="-1450,-2050,20"
CAMAT="-1535,-2385,70,75"`. Cars in the frame are luck.

## Lorries

On the motorway with traffic, the nearest lorry from behind on its left:
`XDG_CACHE_HOME=<fresh> TRAFFIC=60 STEP=0.05 PLACE="4695.18,1486.42,20" LORRY=1
TRAFFICCAM="16,4,0,-9"`, 300 frames (`LORRY=1` keeps `TRAFFICCAM` to lorries; a fresh
cache, so the model comes from the shot's server).

Tractors: `TRACTORS=1` makes every car that may be a tractor on a country road one and
starts a field tractor round the player at once (out of sight, 260–550 m off);
`TRACTOR=1` keeps `TRAFFICCAM` to tractors, `TRACTOR=field` to those with the
cultivator (field tractors, also once on the road). On a country road from behind:
`XDG_CACHE_HOME=<fresh> TRAFFIC=30 TRACTORS=1 TRACTOR=1 STEP=0.05 PLACE="2781,-445,150"
TRAFFICCAM="10,3.5,0,-7"`, 500 frames. In a field: the same with `TRACTOR=field
PLACE="2838,1414,150" TRAFFICCAM="14,6,0,-12"`, 600 frames (in a stubble field).

## Roundabouts and traffic lights

A roundabout from above (Gerach's busiest, in the east), the car parked on a road off
it: `TRAFFIC=60 PLACE="11250,-9480,150" EYE="11050,-9430,30,11095,-9484"`, 500 frames:
queues wait at the entries while the ring flows. The busiest signalled junction (and a
second one 25 m off its east leg): `PLACE="3150,4450,150" EYE="2955,4440,14,2990,4405"`
(lights from close: `EYE="2962,4385,7,2992,4414"`); cars in the frame are luck, `BRAKING=1
TRAFFICCAM="11,3.5,0"` follows one braking (often for a light). At night with `TIME=night`.

## Road markings

90 frames each; day or night by `TIME` (see "Lamps"). Driver's height `EYE`
with the lane snap, chase view `PLACE`:
- A country road (primary, a crossing with mouth dashes):
  `EYE="2999.59,1025.69,1.3,2985,1080,1"`, `PLACE="2999.59,1025.69,20"`.
- A village junction (centre line 3/6 m, give-way blocks on the side streets): from
  above `CAMAT="199,2545,8,35"`; down the side street `EYE="204.4,2516.6,1.3,198,2548,1"`,
  `PLACE_EXACT=1 PLACE="203.2,2516.4,20,168"` (`BUILDINGS=detailed`).
- The motorway: `EYE="4695.18,1486.42,1.3,4667.6,1542.2,1"`, `PLACE="4695.18,1486.42,20"`
  (eye and car on the hard shoulder, as R sets cars down). Near a ramp (`TRAFFIC=0 PLACE="3350,3700,20"`, from
  above): the merge lane south of the interchange (the ramp joining, broad dashes, the
  exit lane on the other carriageway) `CAMAT="2775,3712,45,40"`; where it turns back into
  the shoulder (the edge line swinging in) `CAMAT="2560,3915,22,22"`.
- B 279 turn pockets (`TRAFFIC=0`), a junction with a pocket each side at (2824, 2575):
  from above `CAMAT="2825,2610,55,40"`; the junction close `CAMAT="2825,2590,12,45"`
  (arrows, lines stopping short); the taper south of it (the turn lane opening, the
  Leitlinie leaving the solid centre line) `CAMAT="2826,2650,12,45"`; driving up to it
  `EYE="2810,2515,1.3,2822,2580,1"`. Back-to-back pockets, the centre line swinging
  across at their joint: `CAMAT="3118,3715,12,40"`.
- Dashes running on across a `runs_into` joint (primary, a bridge): `TRAFFIC=0
  CAMAT="3247,62,22,14"` (the joint at (3245.6, 61.8)).
- Solid centre line for want of sight: a sharp bend and the 240 m straight after it
  (`TRAFFIC=0 CAMAT="1960,-450,45,55"`).
- Gerach's only zebra (2 bars on an asphalt track's mouth, a path crossing):
  `TRAFFIC=0 CAMAT="-1536,3869,10,12"`. No cycle lane is painted on Gerach.

## Open country

The survey's trees, bushes and hedges (`TRAFFIC=0`, 90 frames each, 110 for `CAMAT`,
else the "Starting" box may still cover it): a road through fields with a row of real
trees along it from above `CAMAT="4250,-1250,200,60"`; a road with trees of every height
and width and conifers `EYE="-1750,1300,1.6,-2200,1300,1"`; a bare stretch (no avenue
there in reality) `EYE="4100,-1180,1.6,3700,-1000,1"`; a field hedge by the railway,
wide, with conifers beside it, `CAMAT="3517,3247,30,25"` (the bake's log names the
longest hedge's middle); a village street with its hedges and garden conifers
`EYE="1953.9,769.8,1.8,1959.2,841.0,1"`; Reckendorf's front gardens
`EYE="-1256.4,-944.0,1.8,-1315.1,-901.1,1"` and its gardens' trees from above
`EYE="-1256,-944,40,-1330,-890"`. From higher than ~100 m the fog hides most of it.
`bake canopy` draws what the boil-down finds in a survey tile (see "The survey's trees
and hedges" in `src/editor/NOTES-reference.md`).

## Ground from the photo

The fields' classes and the ground's tint from the aerial photo (see "Fields" in
`src/editor/CLAUDE.md`), `TRAFFIC=0`, 120 frames (fewer leave the "Starting" box), each
also with `CAR_SIM_TINT=off` to compare; before and after a bake change: the old asset
as in "Houses". Farmland from above `EYE="1560,-1100,70,1660,-1000"`; a split polygon's
strips from higher `EYE="3850,-1550,90,4100,-1300"`; a road through fields at eye height
`EYE="4100,-1180,1.6,3700,-1000,1"` (dusk: `TIME=dusk`);
gardens at a village's edge `EYE="-1150,-1060,40,-1260,-950"`. The bake draws the photo
beside the classes for any window (`BAKE_FIELDS`, "Fields").

## Villages' ground

The villages' ground at half a metre ("The villages' ground" in the `visuals` skill),
`TRAFFIC=0 BUILDINGS=detailed`, 200 frames, `TIME=day` and `dusk`, each also with
`WEBGL=1 PRESET=lowest MESHES=180,200` (the draws): Gerach from above
`EYE="-3035,-1955,45,-2984,-2005"`, a farmyard and gardens from 10 m
`EYE="-2925,-1985,10,-2905,-1960"`, a back garden's pavers from a street
`EYE="-3010,-1975,1.8,-2970,-2010,1"`, Baunach's old town `EYE="640,2800,50,540,2930"`.

## Delineator posts

A primary road south of a crossroads (`TRAFFIC=0`, posts every 50 m both sides): one
close by day `EYE="2978.5,1094,1.0,2975.85,1100.69"` (60 frames; its rectangle faces
southbound traffic); at night (`TIME=night`) in the chase view with
the next posts' reflectors ahead `PLACE="2982,1125,150"`, 220 frames.

## Bridges

60 frames each, `PARKED=1`: the motorway under a road bridge (Bad Staffelstein)
`EYE="11436,-10140,1.6,11410,-10070,1"`, under a secondary road's bridge
`EYE="11782,-11120,1.6,11797,-11190"`; the foot bridge over the motorway beside a road
bridge, with its piers, `EYE="8497,-5395,1.6,8530,-5460,1"`, from above
`CAMAT="8526,-5462,45,12"`. (Lane-snapped eyes near junctions may land on a slip road:
drop the `,1` and give a point on the carriageway.)

## Another map in the game

Other maps live outside the repo (user's decision). The shot's server plays the file at
`assets/gerach.terrain`: copy the other map's baked file over it, shoot (the first shot
splits it, and the split of Gerach goes: it's made again after), then `git checkout
assets/gerach.terrain`. Higher than ~100 m the haze hides most of a map. Or a server on
it: `bash tools/dev/local-server.sh --map <file>.terrain` (a path from the repo's root;
it splits and serves that map) in the background, then a shot with its `JOIN` and
`CAR_SIM_INSECURE=1` (see "Two players" in `SKILL.md`).

## Editors

- The catalogue viewer: `BIN=catalogue ARGS=<page>`, 150 frames: a part's id, a car, `engines`, a
  trim's bay (`ARGS=harlow.5-0/bay`), an engine in a car's bay (`ARGS=k24/tessel`, 200 frames: once
  what fits where is worked out).
- Another map: `ARGS=<name>` (passed to the app: `editor <name>`, `races <name>`).
- Map editor, a village road: `BIN=editor EDITCAM="-2986,-1954,45,0,-70"`, the road at
  (1000, 381).
- Race editor: `BIN=races` (the `shot` feature adds `EditorShotPlugin`; keys `KeyG`/`KeyC`/`KeyB` in `EDITKEYS`); a road at a village:
  `EDITCAM="-2965,-1972,28,-153,-62"` runs up the screen through x 600–660
  (`CLICK="600,520,30;600,380,40"` places a spot facing up it).
- Map editor's chunk view: `BIN=editor EDITKEYS="KeyC@40"`, 200 frames (the baked map
  is drawn on a thread; give it more frames for the land).
- The bigger Gerach (the chunk list): the Autobahn corridor `PLACE="11400,-10050,150"`
  (240 frames, on the hard shoulder); its end's barricades
  `EYE="11985,-11640,4,12010,-11760,1"`; the map `TAPS="KeyM@150"`, 200 frames.
