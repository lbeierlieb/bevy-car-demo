# Backlog

Open items that would otherwise get lost between sessions: known bugs, things not done
yet, things never tried, and ideas. One line each (two at most), with a pointer to the
topic note or code. Add an item when the user mentions something for later or a known
limitation is left in; delete it when it's done.

## To confirm with the user

Picked by Claude while the user was away; true now and described in the notes, but not
settled with the user.

- The moving sun (Claude's choices, `src/sun.rs`): its hours run faster or slower than the
  sky's so that it rises and sets by the game clock; the light never comes from lower than
  `LOWEST`; the shade a little lighter than real, under a low sun (`Daylight::sky_gain`) and
  a high one (`Look::bounced`);
  the moon always full, high in the south and there every night; the start menu's sun moves
  too, shops' and editors' doesn't.
- Contact shading (Claude's choices, `src/contact.rs`): its strength and reach, on in Medium and
  High, none in the cabin, over sunlit surfaces as over shaded ones.
- Car reflections (Claude's choices, `src/shaders/wet.wesl`): how strong on paint and glass, the
  trees' line, rims, chrome and lamps without, a shop's room the same in every shop.
- Foliage (Claude's choices, `src/shaders/foliage.wesl`): how high and dense the grass is, how many
  flowers, ferns and brush in patches, sparse tufts on lawns, the mown strip along roads as short
  as the ground draws it, on in High only.
- The look of the game, to be judged on the user's machine while driving: the shadows' edges as
  the sun steps and its glare, the change between the trees' levels, the ground's patterns fading,
  the foliage thinning out and swaying, how strong contact shading and car reflections are, and
  the frame times of each.
- AI drivers (Claude's choices): a driver takes `NOTICES` to turn the ignition after a crash
  cut its engine; those who finished a sprint pull up abreast at its run-out's end.
- Autobahn Lang's finish is some 16 m before the map's edge barricade, where a full grid
  hardly fits (all eight get in, side by side): move it back?
- Quick travel by rocket (Claude's choices): the trip's phases (15 s: the arc 5.4 s, the
  landing 5.2 s from the chute opening); the apex 1.5 km over the higher end's ground
  (at least 300 m over the land between, 400 m over the clouds); the cloud sea's base
  400 m over the ground at each end, 120 m thick, the chute opening 80 m over its top
  and the hold above it, the drop through it at some 150 m/s before the retros (cartoon
  physics to keep 15 s); hanging level under the chute (not nose up: it lands on its
  floor); the shell grows by its base rising from the ground and its halves closing over
  the car as a clamshell; the engine left running inside, heard faintly; the hold for
  the map at most 60 s, then it lands anyway; the travel notes in a topic note of their
  own (`src/travel/CLAUDE.md`, not the helicopters'); see "Quick travel".
- A hard crash switching the engine off (Claude's choices): the velocity it takes
  (`impact::LOST`: a wall at about 30 km/h, a standing car or head-on at about 50); landing
  hard on the belly counts; a car rammed into a wall counts as crashing there; ghosts lose
  theirs at walls too; "Collisions" in `src/physics/CLAUDE.md`.
- Directions on the map (Claude's choices): violet; hidden in events with something of
  their own on the map; the distance on a small panel over the minimap, no time; "Set
  destination" on G and the pad's Select; a turn round costs 25 s, tracks and service roads
  20 km/h; worked out again 30 m off the way for 1 s; see "Directions" in `src/menu/CLAUDE.md`.
- Automatics' S and M (Claude's choices): S's down point is `S_SPAN` of its up point
  for the pedal (at most `S_DOWN_MOST` of the redline, as floored before), and a
  downshift for more stays `S_ROOM` under the up point; M on a converter locks up from
  second gear by S's pedal rules; the Shrike's 0-100 target is timed in S (D took the
  3.6 7.7 s, the R 6.5, the TT 4.1); "Automatic gearboxes" in "Cars".

- Driving mode Drift: tuned by measuring (`drift_runs`), the user is still to drive it: how deep
  (`ANGLES`), how fast a gas key grows it (`GROWS`), where the stick starts one (`OVER`), the
  speed up to which it starts one (`STARTS_BELOW`). On keys any arrow held on the gas in a bend
  below that is a drift; all-wheel drive hardly drifts on dry roads.
- Bindings by mode (Claude's choices): a Menus binding works outside a menu only where
  its input does nothing else; the open map's arrows stay fixed keys like the menus';
  back (Esc) still closes the map; an old `wheel.cfg`'s menu button also gets Close menu
  (it toggled the menu); Close menu also stops nothing that isn't a menu (watching), ends
  after `CLOSE_FRAMES`; the guide binds Open menu and the six, not Close; Steering and
  pedals has the pedal dead zone and the wheel base ("Control profiles", "Navigation").
- Fitting rework (every part optional, the tree in the shop, tuning shops that only
  sell, the fitting dialog's defaults, engine swaps and the gearbox, engine states in
  shops, cars lacking parts): "Shops" (the fitting window, "The parts list", "The
  fitting dialog"), "Fitting at shops" and "Missing parts" in "Owning cars and parts",
  "Corners lacking parts" in "Cars".
- Lanes (traffic's smoothed through lanes by turn pockets, solid centre lines as tagged,
  turn arrows on every lane with `turn:lanes`, main roads' lines running on through
  lesser junctions): "Road markings", the headers of `src/lanes.rs`, `markings.rs`,
  `traffic/network.rs`.
- Side-draft ("Slipstream"): a few percent of the drag at close quarters
  (`SIDE_MOST`), so held straight two cars side by side drift only centimetres
  together; the car in front pulled at its tail, half as much.
- Tire smoke's bound on the GPU: `COVERAGE` screens a frame on each setting, picked from
  shots on lavapipe and judged loosely by eye, not measured on a real GPU; heavier smoke
  is thinned past it, a little coarser ("Tire smoke and dirt" in the `visuals` skill).
- Mirrors (Claude's choices): no shadows in them (bevy can't keep a camera out of the
  sun's cascades); presets (Low off, Medium all at low, High all at medium); drawn to
  `mirrors::FAR` without the chunks' fine layer and the crops; each model's
  aims ("Mirrors" in the `visuals` skill, in `tools/models/CLAUDE.md`).
- Infected's start on the parking lot: rows along the lot's longest side, all facing its
  end nearer a road, `LOT_ROWS` by `LOT_COLUMNS` apart (`terrain/lots.rs`, "Infected").
- Instrument clusters (Claude's choices): one required slot on every shell, the
  Skerry's too; weighing nothing; car workshops sell every cluster, tuning shops none;
  trade value 180 €; the speedometer's top the first 20 km/h at or above the top speed;
  the Shrike's red band straight up in every trim, the Aldine's rev counter larger than its
  speedometer; the designs' details and colours as built; night colours come on with the lamps, so
  in rain and fog by day too ("Instrument clusters").
- Instrument clusters: shift lights don't blink at the limit, and nothing warns of hot coolant but its gauge
  ("Instrument clusters").
- Infected's tint: a yellowish lime mixed in at 60 % (`INFECTED_TINT`), while the clean
  ones' name tags are green ("Infected").
- Infected's sting: its sound and level by ear (a falling tritone stab over a thump,
  `audio/sting.rs`).
- Engine troubles heard, all levels by ear: a dead cylinder's firing is a puff `MISSED`
  of a firing's; a dog box's ignition cut cracks as it starts and as the spark comes back
  with a few crackles between (`CRACK`, `CRACKLE_CHANCE`, `CRACK_BACK`); a carburettor
  pops on the overrun at high revs (`POP_CHANCE`, `POP`, `POP_REVS`); a turbo without a
  diverter valve flutters lifting off boost (`FLUTTER`, `FLUTTER_RATE`, `FLUTTER_DECAY`);
  heard from other cars too (`EngineRun::dead`, `EngineRun::cut`,
  `ExhaustSound::carburetted`, `ExhaustSound::surges`; "Engine pulses" in "Audio").
- Time trials in a lent trim: best times are kept per driver and car on one list per
  route and traffic (not a list per car), an own car shows as "own car" (not its model),
  and a restart keeps the lent car as it is (not refuelled) ("Races and time trials").
- Diesel clatter (traffic's lorries and tractors): its level, tones and how it follows
  revs and load, by ear (`KNOCK`, `KNOCK_TONES`, `KNOCK_HIGH`, `KNOCK_IDLE`; "Engine
  pulses" in "Audio"; `write_rig_wavs`).
- Lorries honk and answer honks as traffic does, with the calmest driver's chance, by an
  air horn of their own (two trumpets at 175 and 220 Hz, louder than any car's,
  `horns::Kind::Lorry`); tractors never honk ("Lorries" in the traffic notes,
  `write_horn_wavs`).
- The wind's rush: its level by ear, and that a tow is heard at the speed times the
  drag's factor (more than the air really slows) so it's plain (`audio/rush.rs`).
- Tire marks: tied to the tire smoke and dirt setting (off: none; low and high: how
  many), fading from 60 s to gone at 120 s, darkest at 55 % (`FADE`, `DARKEST`,
  `BLOCKS` in `tire_marks.rs`; "Tire marks" in the `visuals` skill).
- Street space and yards by the parcel map (`map/gerach.parcels`, `tools/bake/src/yards.rs`):
  a woodpile or the like on a lawn becomes an oval of paving (the photo's classes),
  and dried-up beds count as lawn (or gravel), so gardens have hardly any soil (beds
  aren't told from sandpits, sheds and tracks).
- Closed farmyards (`tools/bake/src/closed_yards.rs`): where walls stand is a guess from
  the gaps between old homes and barns, no picture shows them from the street; how many
  there are, the shut gates' share and the walls' looks wait for the user's judgement.
  The village of Gerach has none: its gaps are too narrow, too near the road, beside a shop or grass.
- The villages' ground at half a metre (`tools/bake/src/surfaces.rs`): asphalt against
  pavers is a guess (alike from above at 40 cm), soil against gravel in farmyards too;
  cells hidden or unseen in the photo are filled by rule (neighbours, else a farm's
  gravel, else lawn); a small village's west edge has a gap without a layer.
- Villages' borders, front gardens, drives and farmyards from the photo (`plots.rs`'
  `follow_ground`, `seen_drive`, `farmyards`; `gardens.rs`' `along_lawn`): most ground
  by the borders is hidden (roofs' lean, crowns), so the rules still decide most of
  them; borders rarely move (the edge must be seen straight along 6 m); soil isn't
  hard ground (dried lawns look alike), so bare-earth yards don't count; farmyards not
  mapped as `landuse=farmyard` need a barn of 200 m² and a yard enclosed by buildings
  (tuned on four windows only); a farmyard's plots still cut through it (no borders,
  but things and lawns follow the cut). Walls and panel fences from the surface model
  (`country::wall`) are few: narrow walls barely show in the DOM20, those under the
  canopy's 1 m aren't found at all; panel against wall is told by colour alone.
- Road markings' looks wait for the user's judgement (a country road, a village
  junction, the motorway, day and night).
- The survey's trees and hedges (`canopy.rs`, `country.rs`): forest outlines in the
  map differ from the data (woods the map lacks get the survey's trees as single
  crowns, mapped forest the survey shows bare still grows the game's); low hedges
  under about 1.5 m are mostly too blurred in the DOM20 to be found; sheds and halls
  the map lacks are masked by the survey's footprints (LoD2), others only left out when
  their roofs are smooth; species from the top's shape only (photo colour, phase 8); trees solid by
  the road's edge (`ROAD_EDGE`) wait for the user's judgement (`recipes.md`, "Open
  country").
- Villages: front gardens' fences stand farther off roads without a sidewalk than
  planned, so AI drivers keep room to pass (`gardens.rs`, `OFF_ROAD`).
- Things in the gardens: which kinds, how many per
  back garden (`PICKS`), their looks and sizes (`format::thing::BOX`), farms' few things
  (only a handful of plots are farms) (`tools/bake/src/things.rs`, `src/things.rs`).
- Street lanterns: one side of each village road every 30–40 m (`SPACING`), also on
  roads through industrial land with a building near; the pool's size, brightness and
  fade (`POOL`, `LIGHT`, `FADE` in `src/lanterns.rs`); lanterns on house walls where a
  house stands at the verge; a few gaps up to about 80 m where houses, drives and gates
  leave no room (`tools/bake/src/lanterns.rs`).
- Objects by the way (`tools/bake/src/wayside.rs`, `src/things/wayside.rs`): their looks
  and sizes; untagged shrines as chapels by a hash (`CHAPEL_SHARE`), untagged stops'
  shelters (`SHELTER_SHARE`), crosses' and shrines' untagged materials hashed; the
  "H" sign drawn as the real Zeichen 224 (yellow disc, green ring and H); shrines on
  trees, plaques and things on walls left out; hunting stands face the most open land.
- Signs and village places (`tools/bake/src/signs.rs`, `places.rs`,
  `src/things/signs.rs`, `village.rs`): their looks; how many by rule (`CABINETS_APART`,
  `CROSS_SHARE`, `PRIORITY_APART`, `DEAD_END`, `HYDRANTS_APART`); drain covers' spacing
  (`src/markings/drains.rs`); side streets with no mapped line have no sign though traffic
  gives way there by class; two mapped give-way lines nearer the other end of their short
  leg (by (3325, 4441) and (-3532, -6147)) are unknown to the traffic, which drives on there
  as on the road with priority, so they have no sign (`rules` in
  `src/traffic/junctions.rs`); an entrance whose road leaves the map names no next place.
- Tall things (`tools/bake/src/tall.rs`, `src/things/tall.rs`): their looks; untagged
  masts' and communication towers' construction and heights hashed, untagged
  `man_made=tower` an observation tower, a share of village stations old towers
  (`TOWER_SHARE`); the turbine's red marks, its lights' blink (`BLINK`), its rotor's
  speed; buildings tagged `power=substation` or `transformer_tower` drawn windowless.
- Power lines (`tools/bake/src/power.rs`, `src/things/power.rs`, `wires.rs`): their
  looks; untagged towers' designs (by `cables`) and heights, poles' heights hashed; the
  poles the bake adds in minor lines' spans over `LONGEST_MINOR` (the map misses them);
  supports raised for the clearance (some towers by up to about 19 m).
- Pitches and cemeteries (`tools/bake/src/sport.rs`, `cemetery.rs`, `src/things/sport.rs`,
  `graves.rs`): untagged surfaces by sport, the soccer field's margin and youth and mini
  goals by its size, floodlights on 40 % of full pitches (`FLOODLIT`), artificial turf's
  grip (`Surface::Turf`); the graves' layout (`BLOCK`, `SLOT`, the shares), looks and
  colours, the cemetery's lawn colour.
- Solar parks (`tools/bake/src/solar.rs`, `src/things/solar.rs`): the tables' looks
  (sizes, tilt range, the panels' colour and sheen), the rows' gap (`ROW_GAP`), the
  share of filled parks with three-module tables, mapped rows following their mapping
  rather than true south; rooftop panels are only where mapped (5 roofs on Gerach): a
  hashed share of south-facing roofs would be a guess, not the map (user's call).
- WebGL 2's limits natively (`WGPU_SETTINGS_PRIO=webgl2`) can't be shot here: the game
  quits on a 306 MB "general mesh slab" (over WebGL 2's 256 MB buffer), the same before
  the garden things and lanterns, with `view near` and simple houses (night.md, "Street
  lanterns"); the lanterns' cost there is unmeasured.
- The Pipit: the 1.6 R4 weighs about 70 kg less than the 1,280 kg planned (only its
  parts' weights set it apart, as the Harlow's trims); its rear linkages (trailing
  arms, wishbones under the wide subframe), the wide subframes' and its gearboxes'
  figures, its traffic share and the dealers selling it are Claude's picks (`catalogue/pipit/chassis.ron`).
- The Shrike: the targets it was built to (3.6 about 260 kW and 390 N·m, the R about
  385 kW at 8500 and 465 N·m, the TT about 470 kW and 800 N·m), the 8- and 7-speed
  dual-clutches and the 6-speed manual, the 3.6 on sport tires with a limited slip (its
  lift-off oversteer), its springs, bars and camber, its traffic share, its model
  (`tools/models/shrike.py`) and the light sound deadening's share are Claude's picks
  ("Shrike" in `src/catalogue/NOTES-reference.md`).
- The Shrike R and TT's forgiving setup (the wide trims' 245/345 stagger, the large
  brakes' balance, the TT's controlled coupling) is Claude's, from the probes in
  `sim/spins.rs`, not tuned by driving. Left there: the 3.6 still spins on a full stick
  turning in off the gas at 120 km/h and slides braking in a bend at 150 km/h; the R on
  keys cooks its rear tires holding 250 km/h on the motorway and then spins (`roads`).
- Wide-track subframes are made only for the Pipit and the Shrike ("Parts with physics").
- The Corwin's name and the F-series V8's are Claude's placeholders (`catalogue/corwin/chassis.ron`,
  `catalogue/f-series/block/f47.ron`).
- The Vireo's collision box still stands where its old body did, 4 cm ahead of the drawn one
  (`hull_overhang` in `catalogue/vireo/chassis.ron`): moved with the body, a car hitting a joined guard
  rail at 20 degrees gets 1.53 m less far than along its pieces
  (`a_car_slides_along_a_joined_guard_rail_as_along_its_pieces` allows 1.5). Find out why first.
- The Aldine's collision box, too, stands where its old body did, 4 cm behind the drawn one
  (`hull_overhang` in `catalogue/aldine/chassis.ron`): whether it can move with the body wasn't tried.
- The Aldine's new body, still weak: the A pillar hides more from the driver's seat than the old body's; the
  bonnet's two folds are faint and a little uneven against low light; the scuttle's box shows its square ends
  with bonnet and fenders off; never seen in traffic from near.
- The Shrike's new body, still weak: the light along the lower sides and the bumpers' corners is a little ragged
  seen from near; the wide trims' flares keep a fine edge where they meet the wing; the side windows' rear
  points are a centimetre hollow seen from low ahead; with everything on it stands a few triangles under the
  limit; never seen in traffic from near.
- The Tessel's collision box, too, stands where its old body did, 6 cm ahead of the drawn nose and 4.5 cm short
  of the drawn tail (`hull_overhang` in `catalogue/tessel/chassis.ron`): whether it can move wasn't tried.
- The Harlow's new body, still weak: the bumpers' corners are a little ragged against low light; with the
  rear bumper off the silencers hang in the open. The low blade on the boot lid it was drawn with
  (`RearSpoiler` in `tools/models/harlow.py`) is no product, as no trim has one: does the 5.0 get it?
- The Pipit's collision box, too, stands where its old body did, 5 cm short of the drawn nose and 4.5 cm
  past the drawn tail (`hull_overhang` in `catalogue/pipit/chassis.ron`), and what hangs at its ends counts
  its mass there (`hung_overhang`), so that the 1.6 R4 drives to the bit as it did.
- The Pipit's tailpipe is one, on the right; the car it resembles has one a side: twin ends of one silencer
  aren't laid by `lay_the_factory_exhausts` yet.
- The Pipit's new body, still weak: the A pillar hides more from the driver's seat than its old body's
  did (`SCREEN`, `DAYLIGHT` in `tools/models/pipit.py`; as the Vireo's), and the light over the rear bumper's
  corner is a little blotchy.
- The Vireo's A pillar hides more from the driver's seat than its old body's did; from outside it is
  already as slim as paint and both glasses' black edges allow (`SCREEN`, `DAYLIGHT` in
  `tools/models/vireo.py`), so slimmer means other edges, not only other outlines.
- The Tessel, still weak: the front bumper's crease is a little ragged at its corners; the fuel flap has eight
  corners; the 2.0R with every part on is just under the 12,000 triangles, so nothing can be added.
- The Harlow 5.0 Drift's wide body was drawn for 285/35 and 315/35 R19 on tracks of 1.735 and 1.755 m; on its
  present wheels the tires stand 11 cm inside the front lips and 7 cm inside the rear ones. Wider wheels
  barely change how it drifts, but the front ones then touch the well at full lock: the user's decision, as are its wing's height and its black skirts.
- The Merrow's new body, still weak: its windscreen's top edge begins 2° lower from the seat than the old one's (it is thinner),
  the windscreen's frame and the hoop show their corners from near, the interior mirror's right end is cut off in
  the driver's picture, and wider wheels stand out of the front wings sooner than before.
- The Linnet's new body, still weak: its left windscreen pillar stands nearer the middle of the view from the seat than the
  old one's and has the quarter window's post beside it (as on the real car; the pillar itself is thinner), and
  its drawn nose is 3.5 cm behind the box it collides with (`hull_overhang`).
- The Bothy's new body, still weak: from the seat its left windscreen pillar takes about twice the angle the old one's
  did, and the windscreen's upper edge sits lower; the cladding's patches at the rear bumper's corners are a
  little uneven under a low sun; the bumper box starts 7.6 cm ahead of the drawn nose and ends as far
  short of the drawn tail (`hull_overhang` in `catalogue/bothy/chassis.ron`): whether it can move wasn't tried.
- The Bothy's bumpers are cladding and bright metal: painting one (the paint shop, a spare of another colour) shows
  only on its towing eye's cover and its inner edge.
- The Drift's wing, lip and diffuser do nothing to the air yet, and its flares and skirts weigh nothing.
- Car models: the user's review of the Merrow; night lamps and mechanicals
  checked on every model.
- The Corwin's new body, still weak: the head lamps' ribs only show from near; a radiator support's
  corners come within millimetres of the nose's skin behind the bumper (`cooling` in
  `catalogue/corwin/chassis.ron`: the factory's airbox leaves the radiator no room to go back).
- Tests on engines no car has (`EngineSetup::default()`, `EngineBuild::new`, the W20,
  `EngineHardware::turbo`): moving them to factory engines means
  re-pinning many numbers (the user's call).
- Events: `run_rounds` (`events/rounds.rs`) as a dispatcher over a per-game state enum
  (`Live` holds every game's fields flat); medium risk in server logic (the user's call).
- Motion blur's Low and High strengths (`graphics::Blur`).
- FOV with speed (Display): off by default (a taste, and sims don't widen by default);
  the chase view only, never the driver's (its FOV is set to the screen's geometry);
  50 to 200 km/h, up to 15° ("Settings" in "The central menu", `camera::widening`).
- Delineator posts: one-way roads (motorway carriageways, ramps) get them on the right
  only; white reflectors both sides; at night every reflector glows, lit or not, within
  `delineators::RANGE` (see "Delineator posts" in the `visuals` skill).
- Parking lots (`tools/bake/src/lots.rs`): a lot's surface follows its `surface` tag
  (gravel and paved-stone lots stay so; untagged ones, most, asphalt); the levelling's
  width and band are Claude's picks; lots reaching off the map's chunks stay plain paved
  land use as before; the land use beneath a lot shows in the cells its outline cuts. Every
  road, street and path over a lot looks and grips as the lot does there, whatever its own
  surface ("A lot is of one look" in `src/editor/CLAUDE.md`).
- Junctions (`tools/bake/src/junctions.rs`): which road goes through (class, then straight
  on, then width; motorway ramps after numbered roads) and keeps its height and crossfall;
  the corners at junctions drawn as road, with its cracks and wet look.
- Traffic overtakes across solid centre lines (`traffic/overtaking.rs`; the paint is
  looks only); making calm drivers respect them is the user's call.
- The game clock: a day in 120 real minutes from 9:00 by default (`net::daytime`);
  birds and crickets go by the sky's darkness.
- Traffic density: the cars per km by kind of road (`traffic::DENSITY`), the day's
  curve and rush hours (`DAY_LEVELS`, `RUSH`), and `DEFAULT_CARS` as the most round a
  player, high enough for a busy motorway ("How busy the roads are").
- Traffic overtaking's view (`overtaking::RoadAhead`, "Overtaking" in
  `src/traffic/NOTES-reference.md`): eyes and what's seen 1.2 m over the road; seen
  across bends only over fields, meadows, water and paved land; anyone unseen counted on
  as coming at 110% of the road ahead's highest limit, plus the driver's care; the view
  ends at a junction with no way on within 45° of straight; a pass needs bends allowing
  18 km/h more than what it passes. Behind tractors most cars get past within a
  minute or two; hills, woods and villages hold them longer.
- Traffic passing: up to 10% over the limit while out (`overtaking::PASS_SHARE`), and
  stopping `ROUND_GAP` back behind a player's car or wreck standing where it might go
  round it (also behind a player waiting in a queue mid-street) are assumptions.
- Lorries (`traffic/lorry.rs`, "Lorries" in the traffic notes): 85 km/h at most
  (`LORRY_SPEED`), 15% of the motorway's cars day and night (`LORRY_SHARE`), never
  passing (not even moving left for one merging), gentle acceleration and braking, 30 t;
  the model (`tools/models/lorry.py`: a cab-over tractor with a box trailer, one paint
  out of six neutral ones) waits for the user's review.
- Tractors (`traffic/tractor.rs`, `traffic/fields.rs`, "Tractors" in the traffic
  notes): 32 km/h at most on the road (`TRACTOR_SPEED`); on roads 5% of the cars
  appearing on secondary, tertiary and unclassified roads with fields beside them
  (`TRACTOR_SHARE`), at most one round a player (`ROAD_TRACTORS`); a field tractor
  round a player in 35% of 10-minute windows (`fields::FIELD_CHANCE`), 7:00–20:00 by
  the server's clock, at 10 km/h in strips 3 m apart (a 3 m cultivator, which it keeps
  on on the road), bulb turns in 14 m headlands; the models (`tools/models/tractor.py`,
  `tractor_cultivator.py`: about a 130 hp tractor, six farm paints) wait for the user's
  review.
- Traffic's hazard lights at a motorway slowdown's tail (`traffic/hazards.rs`): from
  over 100 km/h braking harder than comfortable for a car under 60 km/h in its lane, on
  at least 3 s and off 2 s after it's settled; the numbers wait for tuning by eye.
- Broken-down cars on the motorway's shoulder (`traffic/breakdown.rs`, "Broken-down
  cars" in the traffic notes): in 60% of 15-minute windows, one a window round a player
  near the motorway, standing until left behind; drivers in the right lane move left for
  it or pass at 80 km/h at most; no bonnet up, warning triangle or driver beside it (the
  bonnet is a body part, not a pose); to tune by eye.
- Parked cars (`traffic/parked.rs`, "Parked cars" in the traffic notes): static, like a
  house (nothing pushes them, no damage), chosen as the safe way with server authority;
  `HOUSE_SHARE` of the houses with a drive, the car on the drive, and `FARM_SHARE` of
  the farm buildings with room in their yard, beside or in front of the building;
  `NOSE_IN` of them nose in; factory paints only, lamps dark at night.
- Railway ("Railway" in `src/rail/CLAUDE.md`): only the Ebern–Bamberg line's tracks
  are on the map (OSM's route Ebern to Bamberg, one track through Breitengüßbach); the
  main lines beside it there and elsewhere are left out; the bed 4.4 m of grey ballast.
- The train (`src/rail/`): one railcar on the line, 60 km/h at most, 40 s at each stop,
  at least 2 min at each end, its round fitted a whole number of times into a game day
  (by real time, not the game clock's pace); its model and livery (red under a light
  grey band, `tools/models/train.py`) wait for the user's review.
- Traffic keeps off the motorway's rest areas: their branches in are stranded
  (`Network::stranded`, "Lanes, narrow parts and one-way roads"), rather than routed
  through the service roads and back; cars still come out of their exits, giving way
  where one joins with no merge lane mapped (`motorway::join`).
- A house over `BIG_HOUSE` (`tools/bake/src/plots.rs`: a block of flats) gets a plot without a drive.

## Known bugs

- Autobahn corridor, the map: the carriageways come under 1 m apart at one spot; the
  paint lies under the ground at two vertices; one two-way `highway=motorway` piece;
  short carriageway pieces fade a lane in fast ("Map editing").
- Bake: road profiles are solved over the whole network (`profile::SETTLED`), so adding
  roads anywhere moves heights everywhere a little ("Map editing").
- Map's edge: a lake or stream reaching the edge has no face of its own; a road clipped
  at a slant pokes its ribbon's corner past `EDGE_CLIP` ("The map's edge").
- Idle: revs falling back to idle with the throttle shut undershoot it for about a
  second (`ecu.rs`'s `IDLE_P`, `IDLE_I`). Never stalls; `sim/shifting.rs` allows for it.
- Net: a remote car drawn on the ground (`client::seat`) lifts its body a little early
  where one tire is over a kerb its wheel hasn't met yet in the state
  (`how_far_off_a_watched_car_is_drawn`). The plane through the other three tires was
  tried and was worse.
- AI drivers: the ignored `passing_and_getting_back_hold_up` fails 8 of its 74 cases: a
  car set down in a field, boxed in without resets; round a car on pole on the
  Rattelsdorf-Ebing-Sprint and the Rattelsdorfer Runde (out of gear on a slope, it rolls
  back into the bot behind it) and on the Gerach-Rattelsdorf-Sprint (a grid lane between
  fences, with hardly room beside it).
- AI drivers: in a full field on Autobahn Lang now and then one grazes a fence passing at
  speed, and one stands against another pulling up just past the finish and is rescued once.
- Races: a rescue sets a car down at the last gate even if another stands there
  (`Course::reset_spot`, `ResetRule::Spot`), players' too.
- Water: where another land use area overlaps a lake, its bed still follows the cells'
  staircase; a drained pond in the lidar sits low under its banks
  (`tools/bake/src/water.rs`).
- Water: blended things under the surface aren't tinted by it; the wake and the spray
  are drawn in the order of their quads' middles (visuals skill, "Blended things").
- Water: where a waterway falls into a lake its mouth is a shapeless flat pool; foam
  patches show the fine cells' straight edges (visuals skill, "Water").
- Houses: dormers' and porches' small roofs don't hang over (`surface::SMALL`).
- Houses: an outline split into boxes the survey tells no roof of has flat roofs in its
  roof's colour, and a church so split a tower on every piece (`House::tower`; Baunach's).
- Buildings' purposes (`purpose.rs`): a barn made into a home the survey still has as a
  business looks like a barn; an inn without an address of its own too; shops in the old
  towns without a tag are homes.
- Roofs' tones (`roofs.rs`): one tone a part, so a roof with a red and a grey side is one
  of them; under trees or panels the neighbours decide.
- Villages: the narrow strip between a sidewalk and a wall on the property line changes
  between lawn and paving every few metres (Reckendorf's cemetery wall).
- Villages: where the ground at half a metre ends, a big paved yard's edge runs in steps of
  the cells (the south of Baunach, right of the lane up to the hill).
- Villages: sidewalks run round curbed corners without a crossing; a long path bridge is
  left out unless it's a foot bridge over a road for cars (`PATH_BRIDGE`), as the tracks
  under its ends can't be cleared ("Roads", Paths); a road over a path in a tunnel has
  no sidewalk on its deck (bridges get none).
- Traffic lights: two of Gerach's signals are no junction's and stand as always-green
  poles ("Traffic lights" in `src/traffic/CLAUDE.md`).
- Traffic: on very narrow streets a car leaving a junction can touch one standing at
  its line on the leg it turns into (`junctions.rs`, `NEAR_PASS`).
- Traffic: at a busy right-before-left crossing waits get long; the side with the
  busiest road on its right gets in only by the courtesy after `PATIENCE`
  (`traffic/yielding.rs`, `give_way`).
- Traffic on the motorway: a car standing in a lane (a player's, a broken-down one) is
  run into: with one standing mid-carriageway in `motorway_run` about ten crashed in
  three minutes; one behind a car that moves over at the last moment can't stop in time
  (`traffic/motorway.rs`, `FOLLOW_RANGE`).
- Traffic on the motorway: a driver learns of its exit late (routes are planned only
  `LOOKAHEAD` ahead, so it may force over at `FORCE_EXIT`) (`traffic/motorway.rs`).
- Traffic at lights: a driver can still end up standing in a junction's box when the
  queue in its way out stops after it went in (the room rule judges only cars already
  standing, and only a car length past the junction's middle), e.g. queues reaching
  back from the next lights at Gerach's busiest signalled junction; it clears with the
  next green, but `traffic_lights_hold_drivers_on_red`'s slowest takes over two cycles
  (`traffic/yielding.rs`, `may_go`).
- Pedal clutch: a locked clutch drags the engine down to a stall when spinning wheels
  catch grip while traction control has the gas shut ("Cars").
- The Corwin's automatic held in first, floored, without traction control spins the car
  round (`factory_cars_keep_their_shafts`).
- Superchargers: on a stock ECU (its maps end just over ambient, its pressure sensor reads no
  boost) a blown engine runs lean and knocks
  until retuned by hand at a dyno; past the redline with floating valves a Roots blower
  piles the intake up to the model's pressure limit
  (`supercharged_cars_through_the_gears`; "Parts with physics").
- Dyno: what's changed on the copy while a run is under way shows on the copy only; the
  server's car runs the tune the run started with (`dyno::start`, `Shadow::roll`).
- The Skerry is dark at night (no head lamps) and scrapes on Gerach's village roads
  ("The cars and engines", Skerry).
- A flat six in the Skerry stands out through its pods' tops and the engine cover's foot, and no check
  says so (`heads` in `tools/models/space.py`; "Geometry and fit").

## Not done yet, limitations

Quick travel's rocket (see "Quick travel" in `src/travel/CLAUDE.md`):

- Its sounds (`audio/rocket.rs`) aren't tuned by ear yet, and have no WAV render test.
- The cloud sea doesn't drift; the petals shear a little on a car far from the reference
  box (their hinges turn inside the shell's stretch).
- Others see another player's rocket climb into a clear sky (the cloud sea is drawn only
  for the one flying) and go in the fog at the view distance's end (pale against the
  blue first, as anything in the fog is); it isn't shrunk to stay in view as a far
  helicopter is.

Streaming, networking and tools (limitations left after the map streams; not yet
decided with the user):

- Far moves aren't announced before the server makes them (a round's start, the end of
  a rescue, watching another player): a streamed game holds the car there until its
  groups come; telling the place first would let it prefetch ("The fetcher").
- On the web each render pipeline compiles in the frame it's first needed (WebGL 2): a
  first drive's some 40 (`PIPELINES=1` in the `screenshots` skill) are mostly at the start
  and when the world first shows, but a few come later, one at a time (the water, tire
  smoke, tire marks, some blended and opaque variants). Not warmed up during the join:
  bevy has no way but drawing something of each kind once; never measured in a browser.
- The web's join never ran in a browser here (WebTransport needs a real certificate):
  only the page starting (the game, the Worker connected) and the Worker on its own
  (headless Chromium from nixpkgs: the layer, groups and chunks built and handed back)
  were tried; the web's frame costs of a batch (`map_stream::STEP_BUDGET`) are estimated
  from native (the same steps on the main thread). Try a join on the deployed server.
- On the web the layer's read (`Loaded::streamed`, about 0.55 s natively, 1–1.4 s in
  wasm) holds the page up once while joining (the screen says "Loading"); the Worker
  reads it too. Its peak (146 MiB, `find_meetings` and `join_ends` over every road
  point; the layer could carry `meets` and `joins`) stays in both wasm heaps.
- Joining takes about 1 s longer since the groups' collision boxes come from the
  builder, which reads the layer first ("The fetcher"); the builder could make its
  `Parts::new` after the first boxes (`Parts::again` of no groups isn't `Parts::new`).
  Not critical (user's decision).
- After a far move the near ring comes from the builder a few frames later (asked for
  first; no frame waits for it, user's decision): a hole for those frames where the
  groups were already here ("The map's chunks" in the `visuals` skill).
- After a far move the view fills about one chunk a frame, the near ring first, then the
  nearest (`scenery::FILL_UPLOAD`; while driving a chunk takes a few frames, `UPLOAD`):
  about as many frames as chunks, under two seconds at 60 fps. For the user to judge in the game ("The map's chunks" in the
  `visuals` skill).
- The catch-up caps (`client::MOST_FRAME`, `predict::MOST_REPLAYED`; "No catch-up
  spiral" in `src/net/CLAUDE.md`): below 10 fps the server corrects our car every
  frame; to be felt on the web after a deploy, and the Chromium recording of a drive
  through Baunach (DevTools, Performance) repeated to see the spiral gone. The replay's
  cap can't go lower without the bad-network tests failing (its doc says why).
- Local play for players (user's decision): bundles
  shipping the server binary, a small web server for the map's layer and groups, and a
  launcher script starting both, then the game pointed at localhost; the dev shell has
  this as `tools/dev/run-local.sh` (python's `http.server`, `CAR_SIM_JOIN`).
- A server stopped (SIGTERM, Ctrl+C) doesn't save its players' cars first (they're
  saved every `SAVE_EVERY` and on leaving; the local scripts wait for the player to
  have left).
- Our own car's state (`ToClient::Yours`, a whole snapshot) is over `MAX_DATAGRAM`, so
  it goes on the reliable stream ten times a second, behind anything else there, not
  as a datagram (`what_the_states_cost` in `src/net/NOTES-reference.md`).
- Screenshots: `TRAINCAM` may look at ground that isn't streamed ("Where the shot plays"
  in the `screenshots` skill).

Map, water, scenery:

- Ground from the aerial photo ("Fields"): unmapped land the photo shows as fields stays
  grass (only meadows looking ploughed are marked in the conflicts file); tracks across
  fields aren't a class (only the tint shows them); the crops' canopy isn't tinted
  (one colour per crop); conifers vs broadleaves and dead trees from the photo's crown
  colour (`country::CONIFER_DROP`) not tried.
- The ground's detail (`src/terrain/ways.rs`): strips of one crop side by side without a road between
  them are one field, worked one way (the photo's tint could part them).
- The bake's fields the photo tells too little of have two rules for their colour, one by
  the place in the map file's first import (`Area::first`), one by id: by id alone is simpler, but needs a
  re-bake and changes how some fields look.
- The only working wind turbine (OSM node 12660891537) stands about 1.5 km north of
  Gerach's chunks: none on the map until chunks are added there; a substation's yard
  (fence, transformers, gantries) is only tried in a bake test, none on Gerach's chunks
  (`tools/bake/src/tall.rs`).
- Power lines: a line ending at a station stops at an end pole beside it (no wires
  into the building, `power=terminal`); pole transformers aren't drawn (the map tags
  none); an anchor tower's wires end at its middle, not at its strain strings' ends;
  supports beyond the lidar's reach stand on a neighbour's ground; village streets have
  few poles (OSM maps no low-voltage lines) (`tools/bake/src/power.rs`).
- Tall things and their aviation lights aren't drawn beyond the sky dome (900 m): a
  turbine's lights would be seen for kilometres at night (`src/things/tall.rs`).
- Pitches: floodlights aren't lit at night; no ball-stop nets behind goals unless mapped
  as barriers; no mowing stripes; pitches and cemeteries mapped as multipolygons aren't
  read (Gerach has none); the map (M) shows neither their ground nor graves
  (`tools/bake/src/sport.rs`, `src/things/sport.rs`).
- Cemeteries: one main path from the gate along an axis of the fitted rectangle (an
  odd-shaped cemetery keeps lawn where it doesn't reach); no hedges along the paths; a
  Jewish cemetery's graves look like the others (`tools/bake/src/cemetery.rs`).
- Solar parks: tables stand at fixed heights on any slope (no terracing); no cable
  trenches, cameras or sheep; panels on roofs lie only on a long side (a hipped roof's ends, east and west sides
  both, aren't used); the map (M) doesn't show the tables (`src/things/solar.rs`,
  `src/buildings.rs`).

- Bus shelters mapped as buildings (`amenity=shelter` + `building`) are drawn as plain
  buildings, and some mapped bus shelters stand at railway platforms, away from a road
  (`tools/bake/src/wayside.rs`).
- Road markings: no text, hatched areas, parking bays, one-sided lines; no
  retroreflection at night; wet paint isn't slippery (the physics doesn't know where
  paint lies: the game draws it from the lane layout; the server would need the same
  markings to the bit, looked up per tire patch); a dual carriageway mapped as one
  line is painted as one road; a stop or give-way node on a junction's own point gets no
  line ("Road markings" in `src/editor/CLAUDE.md`).
- Weather in the physics: no aquaplaning and no puddles (a water film's depth against
  speed, slicks first); an AI racer's wet grip is fixed as its race starts; the wet and
  cold numbers (the surfaces' and compounds' wet grip, the tires' wet cooling, the intake
  following the air) aren't tuned by driving ("Weather in the physics" in
  `src/physics/CLAUDE.md`).
- Rain's look (`src/weather/`, "Rain and wet surfaces" in the `visuals` skill): no
  wipers moving (the models' are part of the shell); the rain falls under bridges and into
  underpasses; puddles are a noise, not the ground's low spots; tire marks don't fade
  on wet roads; no splashes where drops hit the ground; streaks don't lean with the
  car's speed; rigs (lorries, tractors) throw no spray, smoke or tire marks: they have
  no `Looks`, and `spray::follow_wheels` and `emit` follow only cars with one (they'd
  need a rig's axles as wheels); the sound's levels (rain, roof, thunder, hiss) not
  tuned by ear.
- Weather and traffic (`Temperament::within`, "Weather" in `src/traffic/CLAUDE.md`):
  how much slower and further apart drivers go in the wet and fog are guesses
  (`WET_SLOWER`, `SIGHT_BRAKING`); a driver spawning sets off at its dry speed and
  slows from there; a round's weather is held all through (no change of state within a
  round).
- Villages: Gerach's only cycle lanes aren't painted (too narrow); steps aren't baked.
- Parking lots: Gerach's map file was imported before the import kept `parking` tags;
  `bake retag` would bring them (underground and multi-storey ones then stop being lots).
- Houses: the old core (barns' make, whose barns are whose) is only "near a church";
  villages without a mapped church have none (`houses::cores`; homes go by their age).
- Houses: which old ones are half-timbered is by chance (`ages::timbered`); the state's
  list of monuments would tell, if its licence allows. No winter gardens (`style.rs`):
  they'd need to be solid.
- Traffic: a conflict of two turns has one point (`junctions::Conflict`): two left-turners
  facing each other where two legs leave a junction at a narrow angle (Gerach's lights at
  (2985, 4410)) can touch beyond it, by chance (seen in `traffic_lights_hold_drivers_on_red`
  on a map laid slightly otherwise).
- Roads: `rays_at_many_junctions` (ignored) still finds a few junctions where a ray at a
  flat angle passes under the drawn ground's edge (e.g. (984, -4212), (-2987, -8395)).
- Roads: on a steep road that bends sharply the ground has steps of a centimetre or two at
  the centreline's points, away from its middle (`Terrain::ground` takes the nearest
  segment; the ribbon is mitred): most of what still bumps at junctions, e.g. 12 m from
  (-2909, -2222).
- Roads: a road that ends on its own middle (a loop with a tail, e.g. at (-2385, 1276)) is no
  side road to itself there: it still bumps a little (`junctions::through`).
- Map editing: real tunnels (longer than `UNDERPASS`; none on Gerach, see "Roads",
  Underpasses); piers under road bridges (only foot bridges have them,
  `Terrain::piers`); junction middles as one mesh; the ground isn't cut under bridges
  and waterways ("Roads").
- Terrain: a finer grid near roads (smoother verges); needs the full-detail `heights`
  per chunk (memory, the web build); the user decides after driving the current land
  ("The land" in `src/editor/CLAUDE.md`).
- Sun (`visuals` skill, "The sun and the moon"): hills throw no shadow (the ground is lit
  by its slope alone), and shadows end with the cascades (some 120 m), so a far hillside
  in a hill's shade is still sunlit; under a low sun the flat-shaded ground's triangles
  show, and shadows lying along a slope the light grazes have ragged edges in the far
  cascade.
- Water: no reflections of the land, houses or cars (sky only), no lamp reflections at
  night (visuals skill, "Water").
- Mirrors: no parcel shelf in the Corwin (the interior mirror sees the bench's back and
  the boot's floor through the gap); other players' cars show the glass's flat tone.
- Ready-made trees (`src/trees/made.rs`): right at the eye a fir's boughs are large flat faces;
  a leaf's card seen from its edge is a line of leaves; far off a hedge is its plain body.
- Foliage (`src/scenery/foliage.rs`): none beyond some 60 m, none in mirrors; no plant casts a shadow;
  only our own car presses it down, the others have it through their floors where they leave the
  road; where a car drove it stands up again at once.
- Cars mirror calculated surroundings (`surroundings` in `wet.wesl`): the same trees in a
  village as in open country (no houses), no other cars or clouds, and the sky also inside
  tunnels or under bridges; with the setting off the glass one colour of sky.
- Water: the wading drag pushes the body only, nothing brakes the wheels' own turning
  (physics notes, "Wading").
- Wading: the wake lies flat where it was left, isn't cut at the shore nor carried by a
  stream; a car's body doesn't push water (visuals skill, "Wading: wake, wet cars").
- Wading: the wet look is one line per car, the windows and lamps never get wet, no
  drips while drying.
- Tire smoke and dirt: soft particles (a puff is cut off hard where it meets the ground),
  dirt left on the cars (`visuals` skill).
- Tire smoke: drawn at the full render resolution with the scene's MSAA; a
  lower-resolution pass for blended particles never tried (`visuals` skill, "Tire smoke
  and dirt").
- Tire marks: only on asphalt and cobbles, no ruts or tracks left on grass, gravel or
  dirt (`tire_marks.rs`).
- Widebody fenders and rear flares: the Merrow, Linnet, Pipit and Skerry have no pieces for them; a widebody fender is
  drawn as the stock one there, flares not at all ("The chassis shop"; "Widebody pieces" in `tools/models/CLAUDE.md`).

Sound:

- Audio: propagation delay and occlusion for other cars; no four-barrel intake roar; a
  turbo without a diverter valve flutters from the boost the sound guesses from the
  fill, not the model's compressor (its shaft spins down far slower than a surging one)
  ("Audio").
- Ambience: the traffic hum is the loudest busy road only, from the map's classes; no
  echo for the bells; nothing in tunnels or under bridges; in a shop's scene it plays
  what the map has there; the birds are a small synthesised repertoire ("Ambience").
- Water: nothing sounds from standing water (no lapping; `Around::water` is read
  already) (`audio/water.rs`).
- Tires that pop: the flapping isn't felt in the force feedback nor heard from other
  cars; horns have no Doppler ("Audio").

Engines and parts:

- The Vireo 1.6 TX's speedometer goes to 220 km/h, its top speed on petrol
  (`factory_clusters_read_their_trims`); on E85 it does a little more.
- A trim's `year` and `price` (its file's) are sent to the game but shown nowhere, and the
  years are Claude's pick; what a car is worth is still guessed by its parts ("A car's files").
- Wheels ("Knuckles, hubs, wheels" in `src/catalogue/CLAUDE.md`): a steel rim weighs as much as a cast one of its size
  (`wheels::Material`: the factory cars' unsprung masses were to stay); every factory tire's
  construction is 1; no economy tire but the classic, and no semi-slick; most of the tires' sizes
  have no rim made for them until aftermarket wheels come.
- The room for a wheel ("A wheel's room" in `src/geometry/CLAUDE.md`): the wells' tops are as high
  as the tallest tires come, not the models' (which are too low), several models' front wells are
  too narrow for their own
  cars' full lock, and where the struts, their feet and the uprights are is guessed.
- Suspension's looks and room ("What a car rides on" in `src/geometry/CLAUDE.md`): a coil and its
  damper always lie together, as the simulation has them; the anti-roll bars run where the engines
  leave room, not where a real one would; no links, bushes nor boots; a driven axle's shock
  absorbers stand 7 to 10 cm off it, for the drive shaft (`springs::Damper::beside`, a guess); the front's sheet metal over
  the struts is the game's (`mechanicals`), as the models have none.
- The speed index's heat (`tire::STANDING_WAVE`) and what an overloaded tire takes are Claude's
  numbers, to tune by driving; the wheels' looks (`rims::RimLook`) are Claude's too.
- Cars nobody drives (the showroom's, the garage park's, traffic's) are drawn at the design height
  (`scene::at_rest`), a hot trim too, which stands lower once it's driven.
- A knuckle taken off takes the hub and the wheel along as one piece into the trunk
  ("Knuckles, hubs, wheels" in `src/catalogue/CLAUDE.md`).
- Brakes ("Brakes" in `src/catalogue/CLAUDE.md`): the parts' looks, boosters, pistons and
  frictions are Claude's numbers, found so that every trim brakes as before; discs don't wear, a
  heavier one doesn't turn harder, a pad has no grip of its own cold; no hoses, no dust shields, no
  studs drawn on a bare hub. A proportioning valve moves the balance both ways, not only off the
  rears. For step 6: the valve for road cars and brake ducts (tests' parts now; the Shrike 4.0 R's
  and the Skerry's real kinds have ducts from the factory).
- Parts the catalogue's reset took out, to come back as data (step 6, `docs/parts.md`; "Items" in
  `src/catalogue/CLAUDE.md`; their fitting code and tests are in git before the reset):
- The hatchbacks' rear subframe with an engine bay (Vireo, Tessel, Aldine, Pipit), the car
  workshop moving the engine behind the seats (`Does::EngineSubframe`, "The rear-engine subframe").
- Camber and caster plates and modified knuckles for other cars: only the Harlow 5.0 Drift's
  factory ones are made, and go on it alone ("Top mounts, camber and caster
  plates", "Parts with physics").
- Geometry: the bodies' models have no tunnel wide enough for a gearbox, no steering rack, no
  crossmember and no strut towers: `CARS` in `tools/models/space.py` states them by guess ("Geometry
  and fit").
- The drive's shapes ("The drive" in `src/geometry/CLAUDE.md`) are Claude's guesses: the gearboxes'
  cases (most of a kind alike), axle drives, joints, and where the mounts' bolts are (where the factory
  gearbox comes to). Not modelled: how steep a joint may stand, a bearing halfway along a long prop
  shaft, a shaft's intermediate one, the engine rocking its shafts, clutches inside their bellhousing but for the diameter.
- The factory exhausts' layouts are Claude's guesses (one line or two, where they run, the crossovers, the
  silencers' places: `src/geometry/exhaust/cars.rs`), and so are the parts' masses, the same for every car. The Shrike's silencers still show
  below its bumper: its model's underside is flat there, so they can't go higher without hitting it
  (not looked at again since it has its new body).
- Exhausts: how a crossover sounds, a leak at a joint, heat on what a pipe goes by, pipes swinging on
  their hangers, wear; the volume (`Line::volume`) is worked out and used by nothing.
- The factory intakes' layouts are Claude's guesses too (`src/geometry/intake/laying.rs` lays them): where a
  car's boxes are, where outside air gets into its bay (`fresh` in its `chassis.ron`), the bores, how
  big a compressor's housing is and which way its outlet points, the parts' masses (the same for every
  car), at what boost couplers let go. The Shrike TT's intercoolers stand behind its rear wheels, the Skerry's in its left pod.
- The Merrow's crash bar leans with its radiator (`geometry::cooling::support`), so it lies over it, under the
  bonnet, like a board, instead of ahead of it: it isn't drawn there, but the check has it.
- Aero parts and flares ("Panels and aero parts" in `src/catalogue/CLAUDE.md`): their downforce, drag and
  masses are worked out of their size by rules of thumb, never set against a real part; they're plain shapes;
  the skirts seal nothing, a wing doesn't stall however steep, a splitter doesn't care how low the car
  rides beyond the usual ground share; the formula car takes none. Factory lips, spoilers and wings keep
  stated figures.
- Without its bumper or bonnet a car drags more by one figure a panel (`Panel::missing_drag`), the
  same for every car; its doors, wings and lid off change no cooling.
- Seats and mirrors ("Seats and mirrors" in `src/catalogue/CLAUDE.md`): a bucket looks as the car's own seat
  does and isn't checked for room (a tall driver under a low roof neither); the seat drawn follows neither
  the sliders nor the passenger's setting; the window has no key of its own; the race car's
  seat can be adjusted like a road car's. How far a mirror and a seat go is guessed.
  From a low bucket the steering wheel, which stays, hides some of the road and the dials (the steering wheel
  is no part yet). The catalogue viewer has no picture of a seat.
- For step 6: buckets with brackets for the other cars, and panels in carbon, fibreglass and aluminium
  (the tests' own now: `src/catalogue/testdata/parts/vireo`, `testdata/parts/seat`).
- Parts, never built: parts inserted into a pipe at the fabrication shop (a cat or
  a resonator between two cut ends), drive and prop shafts made to measure there, models made in Blender for single parts
  (wheels, seats, superchargers: all are drawn by code), the sound of gaps in the exhaust and intake where they are.
- ABS and traction control as components of the car, which has them from the factory or not, instead
  of the menu's switches (the user's wish, with the tuning parts: `docs/parts.md`, "ABS and traction
  control").
- Shots of tire smoke, tire marks and donuts have no working recipe: on keys nothing spins the wheels on
  purpose any more (`recipes.md` of the `screenshots` skill, the burnout).
- Driving mode Safe: the gas swings slowly with some automatics ("Safe: measured" in
  `src/input/NOTES-reference.md`); its feel is liked and isn't to be retuned (user's decision).
- Parts nobody has made yet, for step 6 (`docs/parts.md`) or later: wheel spacers and bolt-pattern adapters, wheels
  from other makers; adjustable anti-roll bars, camber and toe arms; an oil cooler; a steering wheel (only
  a look), a roll cage (weight), lighter windows.
- What's in a gearbox as parts, for a gearbox workshop: gear sets (other ratios, stronger straight-cut
  gears), a ring and pinion, a dog-ring conversion ("Drivetrains made of parts").
- Tires: winter ones, treadwear texts, age and heat cycles, directional tread ("Handling").
- An engine without shipped maps baked by the server (kept on disk) instead of refused
  (`load::shipped`), and body models read from the catalogue's folder instead of compiled in
  (`src/catalogue/models.rs`); traffic then needs the server's maps too.
- Makers show only in the catalogue viewer, no shop names them; no logos.
- Intakes: unfiltered air wears nothing; a pipe near the exhaust isn't warmed by it; heat soak of the charge pipes;
  a hiss from a gap or a pipe come off, a cone's or an open inlet's louder roar; a coupler lets go all at once,
  never by age.
- Made of tube ("Made of tube" in `src/garage/CLAUDE.md`): one already made can't be changed, only made
  anew; bends are moved by sliders, not dragged on the car; no primary is laid on its own, so they
  aren't of equal length where the ports are far apart; no headers for an engine that's out of the
  car, no mounts for a turbo, no bosses in the pipes after a header, no shafts to measure. Not tried by a person yet, nor
  priced (`Prices::tube`).
- A clutch and a flywheel weigh nothing of their own in a whole car (the engine's mass has them), and a
  flywheel's inertia is with its crankshaft's.
- A part that didn't fit the car already goes back where it was only until the player leaves the game:
  which misfits a car has had is in memory (`Fitting::known`).
- The fitting dialogs' sets (a brake, a clutch, an engine's crank) don't say what they cost, only the
  part alone does: all is free now.
- How high an engine a bay takes is its own `height` for `Chassis::fit_in`, beside what the geometry
  says of the bonnet: the two could be one.
- A dialog that fits a part with what goes with it (a brake, an engine on its mounts, a coilover with
  its springs, a clutch) says what the part alone would hit, not what the set would: that's refused
  when it's asked for (`Connection::try_out` tries one thing at a time).
- Engine mounts for engine families the factory doesn't put in a car (swap mounts): back as
  mount kits, one at a time, in step 6 of `docs/parts.md`. The old ones, a file for each family
  that fits each bay, are the tests' (`src/catalogue/testdata/parts/<car>/engine-mounts/`);
  `IMPOSSIBLE` in `every_swap_drives` says which give no car that drives.
- Adapter plates joining a gearbox to another family's bellhousing (K-to-R; K-to-N, the N
  gearbox taking a K four within its 200 N·m: user's decisions); `K_ALONG` in `every_swap_drives`.
- The Roots blower on its blower manifold, needing a bonnet with a cut-out (`BONNET_CUT_OUT`);
  its physics is tested in `sim/blown.rs` ("Parts with physics").
- The wishbone front-subframe conversion for the strut cars ("Parts with physics").
- All-wheel-drive conversions (the Tessel's and the Aldine's subframe with a differential
  mount, prop and rear shafts, floor tunnel; open and viscous centre couplings) ("Drivetrains made of parts").
- Uprated and race drive and prop shafts, and shafts made to measure for swaps between engine
  families (the tests' own now: `tuning::shafts`) ("Drive shafts").
- Other final drives (they were set as the gearbox was fitted, any ratio from 2.5 to 5.5: now each gearbox
  and axle drive has its factory's), limited slips for the cars whose factory has none (the Linnet,
  the Bothy's rear, the Pipit's), and clutch-type and helical ones, whose physics is there and
  tested (`Slip::Plates`, `Slip::Helical`) ("Drivetrains made of parts").
- Programmable ECUs (ECU logs and the laptop's tuning need one) and injection for the
  carburetted engines ("ECUs", "ECU logs"). Until one is sold, only a dyno changes a tune and
  nobody can log or tune from the laptop.
- Port injection added to an engine with direct injection: a manifold with injector bosses (or a
  spacer with them) and a set of port injectors, sold with an ECU that drives both; bigger direct
  injectors and high-pressure pumps (the tests' own now: `d23t-bosses.ron` and the port sets of
  the T, D, H and S families) ("ECUs").
- Intake pressure sensors for more boost (3 and 4 bar, the tests' own now:
  `testdata/parts/map-sensor`) ("ECUs").
- An ECU for other cars that drives the boost control solenoid ("ECUs").
- An ECU for other cars that reads the flex fuel sensor, and injectors, fuel pumps and high-pressure
  pumps for E85 ("ECUs").
- Launch control and the flat-shift cut: features an ECU can have (`EcuModel::launch`,
  `EcuModel::flat_shift`) without a function or a product yet.
- The other tuning parts, whose data stays in the tests' parts (`src/catalogue/testdata/parts`,
  the engines' in `src/catalogue/tuning.rs`; `catalogue::with_every_variant` has them all): aero (lips, skirts, wings, splitters, canards, diffusers, the Skerry's
  low-drag wing), panels in other sheets, bolt-on flares, wider arches for every car, lowering springs, sport and track
  dampers and coilovers for the cars without, coilover springs in many sizes, anti-roll bars in
  other sizes (each car had five an axle), big brakes and other discs and
  drums beyond the trims' (whole sets: caliper, disc, pads), a brake
  proportioning valve and brake ducts, stiffer bushings, sport and race clutches, the touring tire, the air horn, the
  close-ratio transverse gearbox, light sound deadening, and the engine's (cams, pistons,
  cranks, rods, turbos, manifolds, intercoolers, radiators, intake and exhaust parts).
- Injectors: short pulses aren't linear, no wear or clogging; the dyno's injector flow
  only steps on the arrows; knock control is one retard for the engine; fuel pressure
  as a sensor and regulator part, a baffled or surge tank, a
  fuel cell ("Engine model").
- Fuel system: the pumps' flows, the tanks' masses and shapes are guesses (the Shrike's stands over its front axle, but
  its fuel still weighs lower down); the Corwin has an electric
  pump and a regulator where a car like it had a mechanical one; what a tank taken off held is gone
  ("The fuel system" in `src/catalogue/CLAUDE.md`).
- Fuels: ethanol's vapour takes no air's place in the ports, no hard cold starts on E85, the fuel in the
  lines isn't kept apart, octane mixes linearly by volume; the ethanol figures marked as estimates
  in `src/physics/engine/NOTES-reference.md`, "Fuels".
- Carburettors: no choke or cold start, no accelerator pump, no altitude or temperature
  richening; the ECU's idle control and rev limiter stand in for an idle screw and the
  valves' own limit; never meets boost ("Engine model").
- Engine: anti-lag; a boost knob for superchargers at the dyno, supercharger wear ("Parts with physics").
- Engines: with direct injection the T16T, D23T and S37T make up to a tenth more power than
  planned and the first two a tenth less torque: their springs hold the boost to the top, where
  the real ones' falls off with the revs. Boost control from the factory (a solenoid and targets by
  rpm) would give them both. The T16T's boost
  ripples a little where the wastegate just opens ("The cars and engines",
  `the_triples_make_their_numbers`).
- The factory turbos are due to be matched again (turbine areas, wastegates; the D23T's setup with
  them): they were matched to hotter gas than the manifolds let reach them, so they spool later than
  meant (the B16T, the T16T, the D23T, the Harlow 2.3 T automatic in D), and the R80's single turbo on
  the 10-into-1 runs past its limit. It changes how these cars drive; their tests hold what they do now.
- A knife-edge handling test that flips on any small change in the engines: the Vireo 2.0 off the
  edge held on keys snaps back 7-13° by the speed (bound 9°). Make the scene or the car decide
  clearly, as the Harlow's lift-off does (`lift_off_margins`).
- Traffic drawn after a long hiccup: a car that changed lanes while it was carried on is
  corrected a long way sideways and wobbles while it is (`traffic_drawn_after_a_hiccup`
  allows up to 8 times the calm jitter).
- The Shrike 3.7 TT's chassis: tune it to really forgive cold-tyre coasting turn-ins on
  the full stick: it spins there at several speeds around 120 km/h (it did before the
  exhaust bake too), so `the_wide_shrikes_forgive_a_person_as_the_3_6_does` excuses those
  two turn-ins for it.
- Engine shop: bore wear; selling internals loose; a lower bake priority on non-Linux; a
  bare block of another stroke offered with a crank for it; the crank-with-rods window
  never seen in a screenshot ("The engine's insides").
- No bake on the game's side: the ECU's factory calibration (`Ecu::calibrated`) still
  runs in the game; a trial wish isn't dropped on the server when the player leaves the
  dyno; the scenes' systems aren't run in a test (`cars_only_looked_at_bake_nothing`)
  ("Engine model"; "Trial bakes" in "Server authority").
- Catalogue: engine parts' masses are placeholders, one per kind (in their files),
  so `car::lacking_mass` splits roughly; what's in a gearbox isn't counted ("Parts with
  physics").
- Car tree: ports for the drive (`items::driveline` walks known places), arms
  as a slot, unsprung masses from subframes and arms (`Chassis::arms`), factory gearbox and engines only in the trims ("Owning cars and parts").
- Fitting: the bay's rack and engine stand showing what's picked; removing the "None"
  parts ("Fitting at shops").
- Cooling: every opening but the Merrow's is a guess, as are the cores, the fans and which factory
  turbo car has its intercooler where; the front intercooler doesn't warm the radiator's air, the
  coolant in a bigger radiator isn't counted in the warm-up, a radiator's stated kW are on the engine
  model's scale, whose engines give the coolant several times as much heat as real ones, and a
  side-mount intercooler weighs at the nose; top-mount intercoolers and a scooped bonnet are only the tests' (step 6 of `docs/parts.md`)
  ("Cooling" in `src/catalogue/CLAUDE.md`).
- ECU logs: oil and fuel pressure sensors as parts; logging on stock ECUs with a plug-in
  logger; CSV export, two logs over each other, sharing logs; a dyno log samples only
  while the rollers run; the dyno's log is recorded by the game and uploaded
  (`LogAsk::Upload`) where the server could record its own car ("ECU logs").

Cars and handling:

- Cars: other suspension types; gearbox and clutch
  damage (they only wear); body damage; hollow anti-roll bars; ballast; a car parked
  without a driver ("Cars", "The driver").
- Shops: corner weighting at the alignment shop (needs ride height per corner instead of
  `AxleSetup`'s per axle); cargo isn't on the scales (`corner_loads`) ("Shops").
- Steering: angle kits as front arms, a steering rack slot, modified knuckles drawn ("Parts with physics", "Handling").
- Drifting: a hydraulic handbrake and a locking or welded differential (the Harlow 5.0
  Drift has only the limited slip); a drift test in a bigger, faster circle, where the
  front's grip rather than the lock limits it ("The cars and engines", "Handling").
- Tires: no semi-slick is made (the category is there), and economy is only the classic; a real bias-ply model (the Corwin's "Classic" compound stands in); rim width
  affecting the sidewall; brake heat into the rim and the tire's air ("Handling").
- Tires that pop: no punctures, shredding or slow leaks; a flat's carcass doesn't bottom
  out on the rim ("Tires that pop" in "Handling").
- Brakes: the Corwin's drums fade like the other brakes ("Parts with physics").
- Cars: axle tramp doesn't emerge from the live axle's leaf wind-up (`LEAF_WINDUP`) ("Cars").
- Automatic gearbox: no high-stall converters, no transmission temperature, no launch
  control or line lock on a converter; only the Harlow and the Corwin have one; S could
  hold its gear off the pedal for longer than `LIFT_HOLD` (it climbs to the top coasting);
  one converter for both Harlows stalls the D23T too low off boost ("Cars").
- Dog boxes: worn dogs never jump out of gear ("Cars", dog boxes).
- Drive shafts: `SHAFT_WEAR` isn't tuned to the pedal clutch (a clutch dump wears them
  little) ("Drive shafts").
- Harlow: slower to 100 km/h than the real cars; the gap is accepted (user's decision),
  it's the test bot's launch. No performance-pack variants, active exhaust or line lock;
  its suspension stands in for the real one's ("The cars and engines", Harlow).
- The Corwin: quicker to 100 km/h than its period targets; other bodies, the six, a
  big-block trim, period options (`catalogue/corwin/chassis.ron`).
- The Linnet: pop-up lamps drawn closed (user's decision for now); working ones, a 1.8
  trim, a limited-slip trim, a hard top, the top up ("The cars and engines", Linnet).
- The Skerry: no hint that its grip grows with speed, a road car's gauges, no circuit to
  show it on ("The cars and engines", Skerry; `sim/aero.rs`).

Traffic, events, the rest:

- Parked cars (`traffic/parked.rs`): on the generated drives only, none on the map's
  own driveways (`service=driveway` is a road, so they keep off it); a drive too short,
  too steep or by a road has none; the drawn car's box is the chassis', but a spot
  keeps room for any car; drawn within `SHOW` of the camera only.
- Railway: the rails are drawn only (no bump driving over them); paths mapped through
  underpasses under the tracks at Breitengüßbach lie on the ground (as every short path
  tunnel) and so cross the tracks on the level; roads and paths beside a track whose
  edge overlaps its bed are tied to its height there (`tie_overlaps`).
- The train has no sound of its own: it rumbles as the ambience's traffic hum (no horn
  before crossings, no clatter over rail joints, no head lamps lit at night).
- Level crossings: AI racers and the events' drivers don't wait for the train; traffic
  held at a stop sign within a car's length past the rails stands on them, and one
  that can't stop comfortably any more goes on whatever is ahead ("Level crossings" in
  `src/traffic/CLAUDE.md`).
- Lorries: tractor and trailer are one rigid box (no articulation: on the motorway's
  bends the trailer swings out a few cm less than a real one's); their wheels are the
  game's plain wheels on the rig's axles; their engine is a car's synth set to a big six
  with a diesel's clatter added; a player can't drive one ("Lorries" in
  `src/traffic/CLAUDE.md`).
- Field tractors (`traffic/fields.rs`): they work only fields beside two-way roads in
  traffic's network and come out across the field's edge onto the road, not along a
  field track (single-lane tracks are narrow parts, and long ones aren't in the network
  at all); a plot is a rectangle along the road, not the field's own outline; they
  appear mid-work out of sight, never drive to a field; the following gaps take a
  tractor's box (longer with the cultivator) as centred midway between its axles; plain
  wheels without lugs; no horn.
- Traffic overtaking: the view ignores lone trees and rows along roads, buildings on
  open land classes and the vehicle it passes; side roads beyond the passing distance
  aren't looked into (`overtaking::RoadAhead`).
- Traffic reverses only out of a pass gone wrong (`traffic/backing.rs`): one stopped
  closer than `ROUND_GAP` behind something standing turns out on the spot to go round it
  (`overtaking::CREEP`).
- Traffic backing out of a pass goes back no farther than the last junction or change to a
  single-lane or one-way road: with no gap in its lane up to there it waits until one
  opens (`traffic/backing.rs`, `reach_back`).
- Traffic: single-lane stretches over `LONG` stay out of the network
  (`traffic/network.rs`); a ring of several lanes is driven in its outer lane only.
- Traffic on the motorway: drivers come off the loop ramps at 40-60 km/h (their bends at
  `CORNERING`) and may wait at the merge lane's end in a dense stream; lane 1 doesn't
  ease off for a merger (only polite ones move left); no faster queue on the right; a
  lane that ends is left without a look (`traffic/motorway.rs`).
- Traffic lights: fixed cycles, phases by direction only, no stop line painted, players
  may run a red unpunished, not on the map (M), poles not solid, a leg with no roadside
  ground near (`lights::SEEK`) without a head (`traffic/lights.rs`).
- Drag races: the tree is only drawn (cars pass through); no foul for leaving the lane;
  no best times list; R does nothing during a run; an automatic's AI differs by
  difficulty only in its reaction (`dragster.rs`; "Drag races").
- Events: a car hunt's own chat lines ("Car Hunt"); races: saving best times, rolling
  starts ("Races and time trials").
- Infected: never played by people (balance of the spread time and duration, and how hard AI
  cars are to beat, untried); with 8 cars the default spread time hardly empties the lot, so some
  are caught within seconds of the pick; low cars can hang on a crest in a junction, till the
  helicopter comes;
  traffic drives through the fence ("Infected").
- Car hunt with AI hunters: too weak for the user: they don't keep up and don't really attack, and
  head-on they can always be dodged; they
  don't expect a hunted that turns off across fields, nor herd it anywhere; one hunter can't hold a
  car that's stopped for long ("How AI cars hunt").
- AI chases: a car standing a few metres up a steep bank: the hunter turning off to it from the road
  spins its wheels, gives up and comes again from the other side, a long way round
  (`HUNT_PREY=stands HUNT_CARS=1 HUNT_PLACE=6` of `measure_hunts`; `ai/roam.rs`).
- Infected: its AI cars all leave the lot at once and can still hold each other up in its exit till
  the helicopter comes; the
  hunt's queue (`Board::queue`) made it worse there: fewer were out in the spread time.
- AI cars of the hunt and Infected cutting across fields: later, if at all (user's decision).
- Car hunt with an AI hunted: too easy for the user, who caught one in as good a car alone; between seven
  hunters it's caught more often than not; started inside a pocket of the map with one way in it
  sometimes stays there going round until it's caught.
- AI hunters: one as quick that drives far without turning back isn't caught once it's out of reach
  (`HUNT_PREY=far` of `measure_hunts`); foreseeing it on the quickest ways to wherever it goes (less
  likely round about) caught a few more of those, but fewer of the ones that flee.
- AI cars among traffic take a good deal longer over the same ways than without
  (`measure_time_among_traffic`): most of it goes on keeping a lane more slowly than their line,
  nobody ahead (`IN_BENDS`, and only some of the road), then on following. Now and then one shunts to
  and fro by slow moves for minutes, till the helicopter comes.
- AI cars among traffic: they still run into it now and then, mostly at
  walking pace where a traffic car stands or turns close by, seldom so hard that their engine goes
  off; a road shut by two broken cars with no ground beside it they keep coming back to
  (`ai/traffic.rs`, `Driver::finds_shut`).
- AI drivers at will: out of the Baunach supermarket lot's exit onto the street they crawl round
  the corner far slower than a player would (`ai/roam.rs`).
- AI drivers at will: on the forest tracks' tight, steep junctions and ditches two-wheel
  drive cars get stuck now and then, and some brush the railings of the narrow lane bridges
  right behind a turn (near 2330, 1013 and 1997, 1645); `measure_tours` lists them.
- AI drivers at will: off gardens, walls and banks they often don't get away by themselves (they
  say so, `Driver::stranded`): the tires don't hold, or there's no gap (`measure_odd_starts`).
- AI drivers: the grip shares aren't retuned, and `events::ai::Grip` doesn't count on
  downforce (user's decision: later) (`ai.rs`).
- AI drivers' line off the road: chosen for one reference car, not per car; least
  curvature in the room given, not solved for time; no verge at speed ("AI drivers").
- AI drivers: a cut straight across open ground was never driven (slower as modelled,
  by grass's grip); whether a player gains by one isn't measured ("AI drivers").
- Money: prices at shops (all 0 now), earning it other than by selling, special parts
  only from events ("Owning cars and parts").
- Without a car: nothing leaves a player without one now; the garage park's hall and the
  parents' gift wait for something that does ("Without a car").
- Dealers: scenes for them (window-only now); shipping straight to the marketplace
  ("Trading").
- Menus: no default driving bindings for gamepads; typing on a controller ("Menus").
- Net: checking a client's inputs (rates); rate limits on what a player sends beyond
  chat ("Server authority").
- Wheel: force feedback runs at the frame rate, so the hands-off swing grows at 60 fps
  (`wheel_in_the_loop`); would need the wheel read and the force sent off the frame
  ("Wheel support").
- Builds: switch the packages back to `release` (codegen-units 1) once deploys are rare
  (user's decision) (`packageProfile` in `flake.nix`, "Apps").
- Web package: brotli instead of gzip for the wasm (8.4 MB at level 6, 7.2 MB at 11,
  against gzip's 10.2 MB for the size-optimised build) once deploys are rare and
  players many (user's decision); the page would need a brotli decoder where the
  browser's `DecompressionStream` has none (the `wasm` package's install step in
  `flake.nix`, `web/index.html`).

- Lamps not yet modelled: side marker lamps (late-sixties American cars had them), a
  switch for the fog lamps (they light in fog only), each side's head lamps one beam.

## To check / never tried

- The test `a_used_car_dealer_sells_worn_cars` fails now and then: the server's used cars come from
  `random_seed`, and now and then none costs `START_MONEY` or less.
- Car reflections: the GPU's time on a real card; in a browser (only WebGL 2's limits on
  lavapipe).
- Foliage, the moving sun, the trees and the ground's detail: the GPU's time on a real card, above
  all at 4K with MSAA.
- Contact shading: the GPU's time on a real card, above all at 4K with MSAA (only the CPU's is
  measured); on the web without MSAA (not offered there).
- Directions on the web: the graph and the searches in steps a frame (`map::directions`) are only
  timed natively (`directions_cost`), never run in a browser.
- The central menu in a round on the user's wheel (Nav buttons) and a real screen size:
  only checked headless with the arrow keys and in `kit`'s tests (see "Navigation" in
  `src/menu/CLAUDE.md`). Shops' windows not audited row by row for rows that come and go
  above focusable ones while they're open (`kit::scoped`).
- Fewer draw calls on the web (WebGL 2: every chunk mesh is a draw; look at the
  per-layer counts the shots give first): chunk layers sharing a material merged
  (simple houses into `Objects`; `Objects`, `Small` into one main-pass mesh with a
  shadow-only copy; `Posts` and `Fine` one range; `Reflectors` into `Windows`; ground,
  roads and paint lifted instead of `depth_bias`), chunks wholly in the fog hidden, a
  range on `Paint` (`scenery.rs` `build_meshes`, `spawn_chunk`). Each changes the look:
  with the user's eyes.
- The trees', crops' and water's materials all written on the same `wind::TOLD_EVERY`
  frame: every chunk's trees prepared again at once (a periodic spike?); measure, then
  maybe stagger them (a frame's shift).
- The server's shadows stepped in parallel (`net::server` `step_shadows`; same results,
  less wall time a step): `Send`, logging, the bake threads' priority to check.
- `Terrain::land` normalises the normal for height-only lookups too (the ribs off roads):
  a height-only plane solve changes the last bit (a physics change, `PROTOCOL`).
- Display settings are written to disk on every frame of a slider drag
  (`menu::save_display`, likewise `graphics.rs`, `online.rs`): save on release or when
  the menu closes? (the user's call).
- Shop and event labels are painted in two passes, so a near shop label can be under a
  far event label: one sorted pass (changes the look).
- Stale reference tables: the engines' heads and peaks
  (`src/physics/engine/NOTES-reference.md`, missing T15, T16T, S36, S40, S37T): refresh,
  or drop them for the printers.
- A quicker full check: the whole-map tests (`scenery`, `terrain::stream`, `crops`, `rail`,
  `ambience`) share fixtures and split, none over some 30 s; or run only when the map can have changed.
- The cost tests (`sound_cost`, `ground_in_a_car_step`) under node aren't measured as
  deployed: cargo's fat-LTO `wasm-release` build runs out of the VM's memory (the
  package itself builds with `nix build`, on the host).

- The web's car step (`ground_in_a_car_step` under node): never tried with
  `simd128` (the waves would sum four at once, same bits; drops browsers before it).
  The body's box (`ground_contacts`) still searches the road grid per lookup (see "Roads").

Performance:

- A soak test: the game run for an hour (idle, and a scripted drive) with memory,
  entities, cache sizes and frame times logged each minute, for leaks and slow growth.
- Frame pacing: frame-to-frame variance and the steps a frame takes (one, two, three)
  rather than averages, and how the web's frames line up with requestAnimationFrame
  (the 1 % lows the user saw).
- Power on laptops: little or nothing drawn while the tab is hidden or the window
  minimised, a lower rate with a menu open, an optional frame cap.
- Performance regression tests: a fixed benchmark scene and the cost tests against a
  recorded baseline, warning when something got slower.
- Threads on the web (SharedArrayBuffer, the COOP/COEP headers on the server): the
  simulation or the rendering off the main thread; bevy's support is limited.
- Input latency: frames between the wheel or keys and the picture (pipelining, vsync's
  buffering).
- Development speed: `check.sh`'s and the tests' durations, crates rebuilt needlessly,
  the slowest tests split.
- `check.sh web`: its two builds make some 30 libraries again each time (what's built ahead for
  them doesn't fit, `flake.nix`); to mend when the web's checks go back into the regular one.
- Road waves (`relief.rs` `cos_turns`, `sin_cos_turns`) multiplied by reciprocals
  instead of divided: a good share of the web's car step, but other bits (`PROTOCOL`,
  `sim::same_bits`, the to-the-bit ground tests).
- Our car's state (`Yours`), a large share of a player's download: compressed each time
  (`miniz_oxide`, maybe against the last one), or sent only when the game's predicted
  state's hash differs from the server's (a fast path, against "predictable costs": the
  user's call).
- The server built for a newer CPU level (`target-cpu`): the same bits to confirm with
  `sim::same_bits`; the VPS must have it.
- Far cars drawn as one simple mesh past some distance (the wheels stop turning there):
  changes the look.
- Remote cars skipped in our car's collisions beyond a conservative distance (the same
  results; "Server authority" has no spatial cuts there so far).
- A remote car's dead reckoning: a one-off spare of a player's step offset after a
  hiccup taken back faster (`shadow.rs` `WINDOW`, `SLACK`, `SHRINK`), against the bursty
  wifi the slow take-back was tuned for.
- The ECU log's compare of the whole `CarSpec` every step while recording
  (`net/logging.rs`), and the server's per-frame spec compare for looks
  (`net/server.rs`): a revision number instead, if every place the spec changes bumps it.

On real hardware, by ear, by eye:

- Wheel: "Test: push left" (turn on "Reverse direction" if it pushes right); the
  defaults with the base's damper up; whether the game can set the rotation range, and
  the soft lock where it can't ("Wheel support", `src/input/NOTES-reference.md`).
- Wheel: modified steering knuckles: whether the force feedback should weigh more with
  them (`items::steering`), and the pull into the lock at walking pace ("Handling").
- Never driven with a real wheel, clutch pedal and H-shifter: the pedal clutch, drag
  race launches, the automatics; drag races never by two real games at once nor in a
  browser ("Cars", "Drag races").
- The AWD Bothy's reactive coupling: its preload and limit are guesses; a stiffer
  coupling needs it applied implicitly ("Cars").
- To tune by driving: tires (heating, temperature windows, wear, camber and pressure;
  `BURST`, `CORDS`), the keys' ramps (`KEY_GAS_RISE`, `KEY_STEER_HALF`, `KEY_SLIP`),
  gamepad rumble (`rumble.rs`), tire smoke and dirt ("Handling", "Keys and buttons").
- To tune by ear: everything in `audio/mod.rs`, the ambience (`write_ambience_wavs`),
  horns (`write_horn_wavs`), the water's sounds; traffic's honking by watching ("Audio").
- The Corwin's live axle over bumps and kerbs was only checked by geometry ("Cars").
- The Corwin's live axle held on its brakes on a slope settles with its leaves wound, how
  far depending on how it landed (with a little front anti-dive the rear stood 4 cm
  down, so its front has no side view): `every_car_stands_on_its_wheels_and_pulls_away`.
- To tune by driving: the side view's anti-dive, anti-lift and anti-squat, the bump
  steer and the bushings' compliance per chassis (`Chassis::side_angle`, `side_arm`,
  `bump_toe`, `compliance_steer` and the rest; printer `anti_geometry`) ("Cars"). The
  compliance roughly doubled every road car's understeer gradient at half grip (realistic
  magnitudes, but a big change in feel).
- To tune by driving: the dampers' numbers (valving and clicks, the bump
  rubbers' lengths, `BUMPER_SOLID`), each chassis' Ackermann and the plates' camber and
  caster (the cars' `chassis.ron`, "Cars").
- Suspension, not done: bump steer is linear (no curve); the semi-trailing arm and the
  live axle keep their own side view and toe; the arms' mass isn't in the corner's
  inertia; springs are linear (no progressive ones), and a short one hanging past its free length
  pulls the wheel up instead of coming loose ("Cars").
- A new engine changes the ride height, as it should, and nothing says so before the swap: the
  engine shop's dialogs could ("Springs and dampers" in `src/catalogue/CLAUDE.md`).
- How the bodies stand: on their springs every factory car sits up to 6 mm under its design height
  (the linkage's coarse angles near it, "Cars").
- The Pipit 1.6 R4's front shafts: floored on grass without traction control, its shift
  into second peaks at 885 N·m or anywhere up to 1480 by chance, against the 1500 they
  take (`factory_cars_keep_their_shafts` holds them only to that there).
- Bushings: stiffer ones (none in the catalogue now) pass no more bump harshness to the force feedback or
  the rumble (no fore-aft degree of freedom, the give's rate isn't a slip; a real one
  would be one) ("Cars").
- The seated dead reckoning of other cars was only measured in tests, never looked at:
  is the body's lean coming late visible?
- Map's edge: from inside, the face of earth isn't seen ("The map's edge").
- Shops: the parents' house scene at night (`garage/gift.rs`).
- Editors: the map editor and the race editor were only tried headless.
- Graphics presets were picked by frame times on lavapipe, never on a real GPU or in a
  browser ("Graphics settings" in the `visuals` skill).
- Motion blur: only seen in shots on lavapipe, never on a real GPU or in a browser
  (WebGL 2 without MSAA); its strengths (`Blur::motion_blur`) wait for the user's eye
  ("Graphics settings" in the `visuals` skill).

In a browser, on other systems:

- Web: the browser's WebTransport path (`net/web.rs`), Safari; quitting to the start
  menu and joining again, also against a real server.
- Web: only tried natively under `WGPU_SETTINGS_PRIO=webgl2`, never in a browser: the
  water's and wet cars' materials, Detailed houses (abrupt ranges), render resolution
  below 100 %; frame times in a village not measured there (`visuals` skill).
- Web: the trees' and crops' shaders declare bevy's `globals` themselves in the prepass
  and the shadows' pass (`sway.wesl`, `crop.wesl`; "Trees in the wind" in the `visuals`
  skill): never tried under WebGL 2, natively or in a browser.
- Races' grid order: until the host moves someone, a player coming after AI drivers
  were added stands ahead of them (the order there always was); the host leaving hands
  the lobby to the earliest-joined, not the next on the grid; with the menu's buttons
  down goes along the racers' up arrows ("Races and time trials", "The game's side").
- Web: the ambience's cost in an audio worklet; the voices of other cars on wasm (a slow
  page could lower `VOICES`).
- Windows: never run on real Windows; the ambience's local time (`bells.rs`) never run
  (`windows-build` skill).
- ECU logs: the `logs` table's blob on MySQL and PostgreSQL (`on_another_database`,
  ignored).

Never measured:

- Events: the view is sent whole on every change (`run_rounds`); never measured with a
  full grid ("The server's side: what each game shows"). A race lobby's menu with a
  sixteen-spot grid full of AI drivers and the last results may pass `MOST_ROWS` (two
  rows per AI driver), and a client refuses such a view: never tried.
- Tests: baking on fewer threads under `cfg(test)`, so the long `events::ai` laps don't
  share the cores with the engine bakes (`store::bake_once`).
- The Shrike: the S flat six goes into no other car (its only gearbox is the Shrike's
  transaxle, `S_PATTERN`); the TT tops out near 360 km/h, past its kind's 330 (its drag
  is the body's); lifting off at 0.95 of the grip near 100 km/h the R's tail
  still swings out some 13° (the TT's 8°) before it's caught: its short gearing's engine
  braking on the rears (`balance_by_speed`).

## Ideas and wishes

- Buildings that aren't homes, looking like what they are (the user wants all four, later):
  supermarkets and big shops (glass front to the parking lot, sign band, delivery door),
  car dealers and workshops (showroom windows, roller doors), industrial and commercial
  halls (high windows, roller doors, an office corner), small village shops (a house with a
  shop window). No names or logos. OpenStreetMap has the shops (`shop`, `craft`, `office`,
  `amenity`, mostly nodes inside a building tagged only `building=yes`), but the bake
  doesn't fetch them (`fetch_osm_box`) and `houses::kind` doesn't read them; the survey says only
  "business" (`lod2::Purpose`). Reckendorf's supermarket (way 136083541) is a `House` now.
- EGT probes per cylinder (one in each primary), to spot a dead or lean cylinder: the
  probe now reads the collector's gas, one for the engine ("Engine model").
- A programmable digital instrument cluster to buy as a replacement (user's idea, for
  later): a cluster whose scales or look are set at a shop
  ("Instrument clusters").

- A WebGPU web build beside the WebGL 2 one (user's idea, for when Firefox and Chrome on
  Linux ship WebGPU by default): bevy's main path (storage buffers, few mesh slabs), the
  page picking the build by `navigator.gpu`; two web builds to build, deploy and test.
  Most of the per-draw overhead would go (Firefox's WebGL thread); check first which
  browsers and machines have WebGPU without flags.

- The Shrike: rear-wheel steering (user's decision: left out for now); a full race trim without sound deadening
  (user's idea).

- Harlow 5.0: spins its rears on the power too easily (second gear above all, driving
  with a controller); the user has a fix in mind, to come (`road_car_balance`).
- Traffic: a "thank you" double blink of the hazards from a car that merged in front of
  another closely (not built: each game blinks indicators at a phase of its own,
  `night::blink_lit`, so a short on would show one or two blinks by luck; it needs the
  blink's start in `Motion` or a lamp state of its own, a `PROTOCOL` bump).
- Events: heists were removed (user's decision: hard to balance once prices come, the
  police AI no real threat); they're in git history if they come back.
- Buildings' real shapes (`shapes.rs`, `buildings/shaped.rs`): OSM buildings the survey
  lacks (about 1 in 10), those whose shape a road runs into and those whose shape reaches
  past their OSM outline near a road (another 1 in 10: the roadside was laid out by the
  OSM outline) keep the fitted box, most with the survey's roof (`boxes.rs`: of a house
  with wings the main one's alone, eaves of two heights as their mean, no mansards); the
  survey's buildings the map lacks are left out (add them to the map to get them);
  garden things, lanterns and the open country's trees keep off the OSM outlines, not
  the survey's walls; no clock faces or louvres on the survey's church towers; a few
  footprints with walls at many angles get coarser collision boxes.
- Cars: a top-class formula car with an engine family of its own, after the Skerry
  (user's decision: later; "The cars and engines", Skerry).
- Drafting, what's left ("Slipstream"): AI drivers seeking the tow (a first try
  wasn't kept: "AI drivers: how a bot drives", tried and dropped); buffeting in a wake; the intercooler losing effect with less airflow (no airflow input to
  `Intercooler`); traffic feeling the tow. Net tests not written: a traffic car ahead towing, a ghost
  ahead not.
- Water: lapping at lakes and streams near the camera in the ambience's synth
  ("Ambience").
- Code, considered and deferred: the car's two axles as an array instead of pairs of
  front/rear fields (`CarSetup`, `Corner::front`).
- Code, considered and deferred: one interface for the turbo and the supercharger
  (`src/physics/engine/mod.rs`).
- Code, considered and deferred: the bake's `bake()` (`tools/bake/src/main.rs`) split
  into stages.
- Code: what the bake and the game each have, not alike enough to share without changing
  one (`src/terrain/format.rs` has what's shared): the chunk list's parser (`parse_list`;
  the editor's `Chunks::parse`: cells and a whole-cell check vs `f32` metres, other
  errors), `distance_out` (`tools/bake/src/chunks.rs`, `src/terrain/grid.rs`: corners
  from whole cells and `hypot` vs `f32` sums and `length`), `goes_on` (OSM nodes vs
  points 1 cm apart, the game's also checks `shoulder` and `runs_into`).
