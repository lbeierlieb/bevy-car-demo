---
name: screenshots
description: How to render headless screenshots of the game, the editors, shops, scenes and two-player sessions with tools/dev/shot.sh (env vars, places, taps, cameras), with recipes per scene. Use before taking any screenshot or checking anything visually.
---

# Screenshots (`tools/dev`)

Recipes for particular scenes (shops, events, cars, parts, the rescue, the
editors) are in `recipes.md` next to this file: read the section you need.

The hook is `src/shot.rs`, in the apps only with the `shot` cargo feature (native only;
`check.sh` clippies it). `tools/dev/shot.sh out.png [frames] [keys]` builds the app (and
the server) with `--features shot` (the first shot after a plain build rebuilds the
crate) and renders headless, saving a screenshot (`BIN=editor` for the editor,
`BIN=races` for the race editor, `BIN=catalogue` for the catalogue viewer). `shot.sh` fetches Mesa and Xvfb from the pinned
nixpkgs on first use. A game shot of 150 frames takes about 2 min (some 10 s of it the
server starting), the first after a map change a minute more (the split).

**One shot at a time**, never beside `check.sh` or a test run (the memory limits are in
the root note's "Sandbox workflow"). Keep shots in the scratchpad and delete them after.

## Keys and taps

- Keys are pressed from a third of the frames until the shot (`m` opens the map, `2`
  shows the telemetry panel, `f` shows the gizmos (off by default), `c` the driver's
  view, `b` looks back; keys stay held through the shot's frame), so clicks on a window
  must come after that. The letters are `w a s d e c b m r`, `i` (the ignition: held, the starter), `f` the key 1, `2`–`6`
  themselves (the map editor's tools), `E` Enter, anything else Space (`key` in
  `src/shot.rs`). The keys argument only presses `ButtonInput` (the chat's T is a
  window key event: `TAPS`).
- `TAPS="ArrowDown*3@100;Enter@110;Escape@120"` sends window key events, which egui
  takes (menus, shop windows); `ArrowRight~40@160` holds the key 40 frames (the map). Leave it unset rather than empty (`TAPS=""` panics, and
  the shot is never saved).
- `CLICK="x,y,frame;x,y,frame…"` clicks into the 1280×720 window, e.g. on the map.
  Egui headers can't be clicked open in shots (change `default_open` for a shot).
- Under Xvfb the window never has focus: the menu kit shows the focus anyway
  (`kit::focused`), but egui's own sliders don't take arrows in shots.

## Where the shot plays

- The game has no server or map of its own: unless `JOIN` or `MENU=1`, `shot.sh` starts
  a server of the shot's own (`tools/dev/local-server.sh`: the map split once per map
  into `target/local-map`, served by python's `http.server`; the server on free ports
  with the repo's shops and events, `--map-players all --chat off`, `--alone` in the
  shot's data folder, `CAR_SIM_TRUST_PLACEMENTS=1`) and the game joins it as "Join
  server" does, streaming the map; both stop when the shot ends (its warnings and errors
  are printed with `server:`). `JOIN=127.0.0.1:port NAME=Anna` joins another server at
  once instead (`PASSWORD` for an account; with `CAR_SIM_INSECURE=1` for a throwaway
  certificate). `SAY="text@frame[;text@frame…]"` writes that in the chat then (not on the
  shot's own server: chat off).
- The map streams round the car and round the shot's places and cameras (`PLACE`, `EYE`
  and its target, `CAMAT`, `LINEUP`'s row: `map_stream::Lookouts`). Anything else far
  from those (`TRAINCAM`'s train) may stand on ground that isn't here.
- `CATALOGUE=dir`: the shot's server reads that catalogue in place of the repo's (a copy in the
  scratchpad with a part changed or added).
- `TRAFFIC=n`: the shot's server runs that many traffic cars (`--traffic`; without it the server's `traffic::DEFAULT_CARS`).
  `BREAKDOWNS`, `TRACTORS` reach the server (built with `shot` too) as they are.
- `PARKED=1`: a car to be looked at: no traffic (unless `TRAFFIC`; `LINEUP` likewise), and the car stands
  on the spawn point in the middle of the village street, its left side sunlit (put
  there as `PLACE` does, again whenever the server gives another car: `TRIM`, `CAR`).
  The car is the server's as ever: in neutral with the parking brake on, the shops'
  names float at the picture's edge.
- The start menu is closed in shots unless `MENU=1`, the quick start before it unless
  `INTRO=1`.
- Give a shot its own config dir (`XDG_CONFIG_HOME=<scratch>/cfg`) for fresh settings.
  Shots get a fresh `XDG_DATA_HOME` each (`DATA=dir` keeps one).
- `PLACE`, `FUEL` and `TOPPLE` work because the shot's server has `CAR_SIM_TRUST_PLACEMENTS=1`
  (the shot sends the changed car as `ToServer::Put`, which only such a server takes
  up). `PLACE="x,z,frame"` puts the driven car on the road nearest that map point, where
  R would (on the motorway the hard shoulder; several `;` apart, e.g. a race's grid then
  its first checkpoint); at frame 150 or later, or the join moves it (e.g. by a shop,
  `PLACE="-1476,-1180,150"`, 220 frames). It waits for the car and for the map round
  the point to be here, the frames counting on (a warning says when it came late). `PLACE_EXACT=1` puts it exactly at the point
  (events' markers); a fourth value faces it that way (degrees, 0 north, 90 west, as
  `car::heading`), a fifth sets it moving ahead at that speed (m/s, brake off), e.g.
  `PLACE="2478,2729,20,-62,11"`.
- `STEP="seconds"`: every frame moves the game on by exactly that (e.g. `STEP=0.05`);
  without it lavapipe's few frames a second make the game run on in jumps of up to
  0.25 s. The server runs on real time either way (rescues, races).
  Later steps from a frame on: `STEP="0.03,0.25@68"` (a minute in 240 frames); each
  takes hold at its frame (applied before bevy's time update), so time held still
  (`STEP="0.1,0@300"`) stops at the same moment in every shot.
- Shots draw everything as of the last simulation step, not carried on to the frame's
  time as the game does (`car::Ahead`), so a shot doesn't hang on the frames' overstep;
  `AHEAD=1` draws as the game does.
- `KEYSHELD="from,to"` holds the keys argument over those frames instead (e.g. let go
  of the throttle before a long wait).
- `GHOST=1`: the driven car is a ghost (as stopped at a shop: half transparent).
- **Never name a shot variable `STRIP`** (the dev shell exports it).

## Shops and events

Shops need `PLACE` by the shop, with a frame (`PLACE="-2603,-1736,150"`; without one
the shot panics); the car lands in the lane nearest that point, on the marker (the
points below are by the buildings; the markers' own are in `assets/shops.cfg`, and
`PLACE_EXACT=1` with one and its heading puts the car exactly there). Stopped on a marker it's
offered the shop ("Press Enter to go into …"); `Enter@190` goes straight into the shop's
scene (onto the lift, up to the pump…; the dealers: their window), and `Escape` there
leaves to the prompt. Points: gas `-2603,-1736`, car dealer `-1476,-1213`, alignment
`-1480,-1305`, paint `3500,-63`, car workshop `-1566,-1329`, tuning shop `-1950,-3160`,
tire shop `-2502,-1763`, fabrication shop `-1700,-1300`, engine shop `120,2700`, dyno `-2601,-3784`, garage park
`-2680,-1793`, used parts `-2560,-1700`, used cars
`-1380,-1150`, marketplace `100,2450`.

Events' markers need `PLACE_EXACT=1` and `Enter` too (the same prompt): the car hunt's
`PLACE="-87,2286,150"`, the race marker `-73,2290` (`TAPS="Enter@200"` opens the window,
whose first row is "Time trial", the second "Race", e.g. `Enter@200;ArrowDown@210;Enter@214`),
the drag strip `-222.8,2086.7` (a fourth value `10` faces it down
the strip; recipes in `recipes.md`, "Drag races").

## Cars and cameras

- `CAR="chassis[,engine]"` starts in that car (its place in the catalogue; bought from
  the server's showroom, `Buy`: the car given first goes into the garage); `CARAT=frame`
  buys it then. `TRIM="chassis,option"` makes the driven car
  any stock car (`TRIM=1,0` the Merrow), nothing going into the garage.
- `LINEUP="first,count"` parks that many cars one behind the other on a flat straight
  in open fields (the spawn is in a village, where walls and slopes block the view);
  `LINEUP` counts the server's stock cars (each chassis × factory engine). They're only
  drawn (as a showroom's cars: nothing to drive or sit in; the driven car stays at the
  spawn, its HUD in the picture).
- `CARCAM="side,height,along[,ahead]"` looks at the driven car (with `LINEUP` at the
  row) from that far to its right (negative: left, the sunlit side), up, and ahead (or
  `ahead` m ahead of its middle). Side views of five: `LINEUP=0,5 CARCAM="-21,2,0" bash
  tools/dev/shot.sh out.png 60`; one car close up: `LINEUP=3,1 CARCAM="-3.6,1.9,4.6"`.
  From a driver's seat: the cockpit recipe (`recipes.md`, "Cars").
- Dressing a car (the driven car, the lined-up cars): `UNFIT="Bonnet,Door"`,
  `FIT="RearSpoiler"` (the catalogue's first part of that panel), `FITPAINT=0`;
  `FITIDS="id,…"` puts parts by id into the first slot of their kind (manifold first;
  fills every mount; a fender goes on both sides, e.g. `shrike.fender.wide`; an engine whole by its assembly's id: `engine.b16r,ecu.b16r` in the Vireo;
  one of a family the car has no mounts for from the factory doesn't go in), as a
  shop does;
  a part put in comes empty, so list what goes on it after it (a manifold, then
  `lambda-sensor.narrowband`; an intake manifold, then `injectors.<code>`, the
  throttle body, then the filter), or the car doesn't resolve and the shot panics;
  `WING=12` the wing's angle. Taking parts off: `UNSLOT="Engine;Wheel, front left"`
  empties the slots of those names anywhere in the tree (`;` apart, as the shop's window
  names them), `BARE="Wheel, rear left"` takes the tire off that wheel (a bare rim).
  `FLAT="front left;rear right"` pops the tires at those corners (`items::CORNERS`'
  names) at frame `FLATAT` (default 160; sent as `ToServer::Put`, as `FUEL`). `TRIM` and the dressing go to the server as a whole car
  (`ToServer::PutSpec`, which only a server trusting placements takes, as `Put`): it
  builds the car, also one no shop would, and gives it like any car.
- `EYE="x,z,height,tx,tz[,1]"`: from (x, z), `height` m above the ground, looking at
  (tx, tz) 1.5 m up; a sixth value `1` moves the eye onto the nearest road's right-hand
  lane (a view down a street; recipes in `recipes.md`, "Villages"); a seventh value
  looks at (tx, tz) that high up instead (tall things; the sixth `0` then). Several `;`
  apart are looked from in turn, one shot run for many places: `EYETURNS="300,60"` is
  the frame the second takes over and how many each has from there, with
  `ALSO="299;359;…"` saving one picture each.
- `BUILDINGS="simple|detailed"` sets the houses' level of detail (the graphics setting,
  which is saved: pass it in every village shot).
- `PRESET="lowest|low|medium|high"` sets the graphics preset (before `BUILDINGS`, `WATER`).
  `FRAMETIMES=from` logs the frames' average and longest real time from that frame to the
  shot's (a warning line "FRAMETIMES …"), for comparing settings (see "Presets" in the
  `visuals` skill).
- `SMOKE="from,to"` logs the tire smoke's and dirt's particles, the quads drawn and the
  screens' worth of pixels the puffs cover over those frames (means a frame and the most;
  "SMOKE …", `spray::Figures`): what the GPU blends. Recipe: "Measuring tire smoke" in
  `recipes.md`.
- `DRIVE="speed,from;x,z;x,z…"` drives the car from that frame along the roads through
  those points (each put on the nearest road for cars; the shortest way, as a race's
  route) at that speed (m/s), in the right-hand half: put there every 10 frames, coasting
  between, waiting where the map isn't here yet. `SLOWFRAMES=ms` logs every frame whose
  main schedule (the CPU's work outside rendering) took longer ("SLOW frame …") and the
  longest at the shot's frame. Recipe: "Measuring a drive" in `recipes.md`.
- `TIME=day|dusk|night|hh:mm` holds that time of day from the start in place of the server's
  (the game has no setting for it); `TIME="night@100;17:30@120;server@128"` at those frames
  (`server`: the server's again). A time is the server's clock's (sunrise 6:00, sunset
  18:00), its look the cycle's then. `day` has the sun high in the south-east (a car facing
  north sunlit on its right), `dusk` low in the west. Without it the sky is the server's clock's.
- `WEATHER=<state>` runs the shot's server with `--weather` (`clear`, `cloudy`,
  `overcast`, `fog`, `drizzle`, `rain`, `heavy-rain`; without it the cycle, a new seed
  each shot): the forecast window and the sky alike. `SKY=<state>` (or `server`) holds
  that weather in the sky, the light and the fog alone, from the start or at frames
  (`SKY="fog@100;server@120"`, as `TIME`; the shown weather eases over a second or two;
  `weather::look::Held`).
- `GRAPHICS="post off@100;post on@108"` sets graphics settings at those frames, as the
  menu would (lines of `graphics.cfg`, `,` apart for several at once; a warning line
  "GRAPHICS …" each), and saves them as the menu does: give such a shot its own config
  dir, or every later shot has them. Recipe: "Graphics settings" in `recipes.md`.
- `LEAVE="leave,join[;leave,join…]"` leaves the server at the first frame (as the central
  menu's Quit) and joins the server (`JOIN`) again at the second; `CENSUS="frame[;frame…]"` logs the
  entities by kind at those frames (warning lines "CENSUS frame count kind"): diff two
  frames' lines to see what leaving left (see "Leaving" in `src/net/CLAUDE.md`).
- `MESHES="from,to"` counts the meshes marked changed each frame over those frames
  (what bevy extracts and prepares again, `prepared_mesh_producer` in a trace: a
  material written), by material, and the meshes moved (a part posed, or its car moved)
  that some view sees (extracted again too) and those none sees, and logs at `to` the
  means a frame and the most changed in one ("MESHES …", e.g. `MESHES=151,2000` on the
  Baunach drive); also the meshes some view sees a frame by the chunks' layer
  (`scenery::Layer`, a component on the chunks' meshes in shots), car parts (the cars'
  material) and the rest ("VISIBLE …"), and the draws a frame of the opaque, alpha-mask,
  blended and shadow phases ("DRAWS …": a binned phase's bins and unbatchable entities,
  each at least a draw; with `WEBGL=1` a bin splits where its uniforms cross a batch);
  and what the sun's cascades draw for the main camera ("CASTERS …": the meshes and
  triangles a frame by cascade, the triangles by houses, trees, cars).
- `PIPELINES=1` logs every frame that put new render pipelines into bevy's cache (on
  the web each is compiled at once, in that frame: a hitch), how many and which (label
  and fragment shader): "PIPELINES frame …". With `WEBGL=1` (the web's shader defs) a
  first drive (`DRIVE` through Baunach, day then night, the menus) has some 40: most
  at the start and when the world first shows, then single ones as something first
  comes into view (water, tire smoke, tire marks, blended things).
- `WEBGL=1` cuts the GPU's limits to WebGL 2's (no storage buffers, no compute), so
  bevy takes the browser's render paths (CPU batching into uniform buffers, a metadata
  slab per mesh) and logs every frame the metadata slabs and the mesh bind groups made
  ("WEBGL …"); with `PRESET=lowest` and `tools/dev/tracy/drive.sh` it measures the
  web's render systems' CPU cost (bevy's `WGPU_SETTINGS_PRIO=webgl2` drops the GPU
  features the `profile` feature needs). Lavapipe's bind groups cost more than a
  browser's: compare counts and before/after, not absolute times. `STEP`'s fixed step
  against the server's real time makes the prediction's replays long once frames take
  less than the step (main app p99 and worst there are the shot's, not the game's).
- `MESHBG="every[@frame][;kept@frame…]"` makes the mesh bind groups again every frame
  as upstream bevy does ("Bevy patched" in the `visuals` skill); `ALSO="frame[;frame…]"`
  takes shots at those frames too (`out-<frame>.png`). The check is within one shot: a
  fixed view with time held still, kept then `every` then kept again, e.g.
  `WEBGL=1 TRAFFIC=0 TIME=day STEP="0.1,0@300" CAMAT="600,2580,80,60"
  MESHBG="kept@1;every@420;kept@460" ALSO="400;440;480"`, 500 frames: all the same to
  the pixel (`magick compare -metric AE`, `nix shell nixpkgs#imagemagick`). Across two
  shots the coolant gauge differs (it follows the server's real time); a drive can't
  be compared at all: the car and the traffic follow the server's real time.
- `CAMAT="x,z,back,height"` looks at map point (x, z) from `back` m south and `height`
  m up.
- `TRAFFICCAM="back,height[,nth[,side]]"` follows the nth nearest traffic car from
  behind (a fourth number looks at it from that far to its right; negative: left), e.g.
  `TRAFFICCAM="9,2.2,1" bash tools/dev/shot.sh out.png 200 2`; with `BRAKING=1` only
  those braking.
- `TRAINCAM="side,height,ahead"` looks at the train from that far to its right
  (negative: left), up and ahead of its middle.
- `HELICAM="side,height,ahead"`: a camera at that offset from the car (turned with its
  heading; negative: behind) looking between the car and the nearest helicopter.
- `PROXYCAM="distance,height,bearing[,1]"` looks at the other player's car (a named remote
  car) from that far towards the bearing (degrees from north); with `1` the eye stays
  where it was first put (watching a car drive or a rocket fly away).

## Editors

The map editor (`BIN=editor`, hooked by `EditorShotPlugin`; the race editor `BIN=races`
too): `EDITCAM="x,z,height,yaw,pitch"` (degrees, the first 20 frames),
`CLICK="x,y,frame[,x2,y2]"` sets the window's cursor and holds the left button (a drag
with x2, y2), `UICLICK` is the window-event click for egui (the map, buttons; `x,y,frame,x2,y2[,r|m]`
drags, with the right or middle button),
`EDITKEYS="Digit2@25;ControlLeft+KeyS@60"` taps keys. Saving or baking in a shot writes
the real map and terrain files: `git checkout map assets`.

The catalogue viewer (`BIN=catalogue`, `ViewerShotPlugin`): `ARGS="vireo.bonnet"` opens at
something, `UICLICK` and `TAPS` work its panels, `DRAG="across,down,notches,frame"` turns and
zooms the picture (with the pointer put over it before, by a `UICLICK` there). What fits where
is there from some 100 frames on: 170 frames.

## Two players

Start a server of their own in the background (it builds the server with `shot`):
`nohup bash tools/dev/local-server.sh --traffic 0 > <scratch>/server.out 2>&1 &` (its
PID in `$!`); its first line says `JOIN=127.0.0.1:port` once it listens (some 10 s,
longer the first time). Then two shots with that `JOIN`, `CAR_SIM_INSECURE=1` and their
own config dirs, the second started a few seconds after the first, more frames for the
first (they take turns building). The second needs `PLACE` after it has joined, or the
join puts it elsewhere: Anna with `PLACE="-2986,-1954,150"` and many frames, Ben with
`PLACE="-2986,-1975,150"` sees her ahead, if she's been placed by Ben's shot (Anna 600
frames, Ben 300 started 25 s later: one run of three showed her). She comes and goes for a
minute at a time while both are slow: give Ben 420 frames and `ALSO="240;280;320;360"`. `kill` the script's PID afterwards: it stops
the server and the file server.

Waiting for a shot or a server: see the root note's rule on `pkill -f` and `pgrep -f`
("Cross-cutting rules"): wait for the output file or a PID.
