# Plan: weather

Weather decided by the server, the same for the server and the game's prediction, shown
in the sky, the light and the fog, felt in the tyres, brakes, engines and the grip, with
a forecast in the central menu. Built in phases; this plan stays until all are done.

User's decisions: no snow or ice. Rain about 10 % of the time. Wet grip realistic. The
air temperature follows the day and the weather (coolest before dawn, warmest mid
afternoon; clouds narrow the swing; rain and fog cool); one season, about 8–28 °C. A
forecast window in the central menu: the game time, the weather and temperature now,
then hour by hour the next six game hours (a picture and a word, the temperature, the
chance of rain), a little uncertain and more so further ahead, but deterministic.
Events choose their weather as they choose cars: "current weather" or a fixed state.

## The timeline (phase 1, built: see "Weather" in `src/weather/CLAUDE.md`)

- States (`weather::Kind`): clear, cloudy, overcast, fog, drizzle, rain, heavy rain.
- The world's weather is a pure function of a seed and the game time (game seconds since
  the server's start of day 0, unwrapped: `GameClock::game_seconds`), like the game
  clock: nothing stepped or saved; a restart takes a new seed and starts anew. Game hours
  follow the server's day speed (`--day-minutes`).
- One slow "moisture" value (value noise over a few octaves, the longest days long, the
  shortest a couple of hours, the knots hashed from the seed) sets the cloud cover and
  the rain: cover rises through cloudy and overcast before any rain starts, so rain only
  ever comes out of overcast, and every change is smooth over game minutes. Bands are
  set so a state lasts tens of game minutes and rain (drizzle and up) is about 10 % of a
  long span. Fog is a second noise favoured round dawn, only while it doesn't rain.
- What a moment's weather is (`weather::Conditions`): cover, darkness of the clouds,
  rain (0..1), fog (0..1), visibility, the air temperature and its `Kind`.
- Temperature: a slowly wandering mean (days long), plus the day's swing (lowest before
  dawn, highest mid-afternoon; smaller under cloud), less under rain and fog, kept in
  8–28 °C.
- Wetness of the roads (phase 4, designed now): computed in closed form from the
  timeline, never integrated step by step: the rain is taken per fixed cell of game time
  (a few game minutes, aligned to the cell grid), and the wetness at a time folds a
  bounded look-back of cells (rising towards wet while it rains, drying exponentially
  after, quicker in sun and warmth), each cell's change exact. The same time gives the
  same bits on the server and in the prediction.
- All maths beyond `+ - * /` through `maths` (libm): the physics will read it. A test
  hashes a long sweep of conditions and checks one constant natively and on the web (its
  name has `same_bits`, so `check.sh` runs it under node).
- Sources (`weather::Source`): `World` (the seed's timeline) or `Fixed(Kind)`
  (cover, rain and fog per the state, temperature still following the time of day). The
  world's is the server's `--weather` (the cycle by default, or a state). Each realm has
  a source; the normal realm is always the world's, an event's round "current weather"
  reads the very same timeline (phase 6).
- On the wire: `ToClient::Weather` (the seed, the source, and a reading of the game time
  on the server's timeline) when a player is let in and with every clock reading;
  `PROTOCOL` bump. The game keeps it on its own clock and on the server's timeline
  (`Connection::weather`), as it keeps the game clock.
- Forecast (`weather::forecast`): for each of the next six whole game hours, the kind,
  temperature and chance of rain from the timeline with an error added that grows with
  the lead time: a fixed noise field of the seed scaled by the lead, so the forecast for
  an hour sharpens smoothly as it nears and is the same for everyone. A fixed source
  forecasts itself.
- The window: "Weather" on the central menu's main screen (its value the weather now),
  a screen with the game time, now (picture, word, temperature) and the hours (picture,
  word, temperature, chance of rain). The pictures are drawn with egui's painter (no
  font needed).
- Shots: `WEATHER=clear|cloudy|…|heavy rain` holds that state for the visuals (as
  `TIME`), `WEATHER="fog@100;server@120"` at frames.
- Server option `--weather cycle|<state>`, in `nix/module.nix`; `run-local.sh` passes it
  on.

## Sky, light and fog (phase 2, built: see "Sky" and "Weather's look" in the `visuals` skill)

- Visuals follow the realm of the camera's car (our own or the watched one); until the
  realms' sources come (phase 6) that's the world's weather as told.
- Clouds: the sky's texture keeps the clear sky's colour in RGB and the cloud noise in
  alpha; a sky material of its own shades the clouds from that noise with the cover and
  darkness as uniforms (one mesh, so written when they change; eased by time in the
  shader is not needed for one mesh). Overcast greys the whole dome and the haze.
  WebGL 2: one texture and a uniform.
- Light: cloud and rain weaken the sun and soften the shadows (its share of the light
  moves to the ambient), blended with `grade::Look`'s time of day; the haze and the fog
  go grey.
- Fog: `DistanceFog` ends at the lesser of the view distance's and the weather's
  visibility (fog days 150–400 m, rain shortens it a little), written only when it
  changes.
- Frame costs: no per-frame material writes on shared materials, no allocations a
  frame; measured before and after (CPU spans, allocations, WebGL draws).

## Temperature in tyres, brakes and engines (phase 3)

- The car's step takes the air temperature (from the realm's timeline at the step's
  time, on the server and in the prediction alike): tyres (`tire::AMBIENT` becomes the
  air's: cooling, cold pressures, warm-up), brakes (`AMBIENT_TEMPERATURE`), the coolant
  and oil's surroundings.
- Engines: the shipped maps stay as they are (never baked for the weather); an
  air-density correction (temperature, and the humidity of rain) scales the air mass
  and so the torque, with the intercooler's and knock's margins following the intake
  temperature.
- Cars start at the air's temperature (cold tyres colder on a cold morning).
- The car's state keeps what's new in its `snapshot!` lists; `sim::same_bits` covers it.

## Wet roads and wet grip (phase 4)

- Wetness per the closed form above, per realm; puddles left out at first.
- Grip per surface (asphalt, concrete, cobbles, gravel, grass, dirt) wet against dry,
  and per tyre compound (street tyres keep more of their grip than slicks; slicks
  aquaplane early), realistic (user's decision); a film of water's depth with speed for
  aquaplaning. Heat: wet roads cool the tyres.
- AI and traffic read the same grip (phase 6 adapts their speeds).

## Rain to see and hear, the wet look (phase 5)

- Rain particles round the camera (cheap, GPU-drawn, WebGL 2), drops on the windscreen
  in the driver's view, wipers if the cockpit has them.
- Sound: rain on the roof and the road, tyres hissing on wet roads, louder with speed.
- Spray behind cars on wet roads (`spray`), the roads' wet sheen and darker colour
  (the ground's and roads' materials, eased like the wind's `Told`), tire marks fading.

## Traffic, bots and events (phase 6)

- Traffic and the AI racers slow down and brake earlier with less grip and less
  visibility; head lights on in rain and fog.
- Each event's lobby offers a weather choice like the car choice: "current weather"
  (the world's timeline) or a fixed state; the round's realm takes that source, and the
  server tells its players the realm's weather on entering and leaving.
