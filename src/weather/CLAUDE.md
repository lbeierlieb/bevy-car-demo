# Notes: Weather

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded
when working in `src/weather/`; keep it up to date.

## Weather

User's decisions: no snow or ice; rain about a tenth of the time; one season, the air
about 8–28 °C, coolest before dawn and warmest mid-afternoon, clouds narrowing the
swing, rain and fog cooling; a forecast in the central menu, a little uncertain and more
so further ahead, but deterministic; events choose their weather as they choose cars
("Current weather" or a state held, see "Parallel worlds" in `src/events/CLAUDE.md`).
Left out (the backlog): snow and ice, aquaplaning, wipers.

- **One weather per server, the server's** (`Timeline`): a pure function of a seed and
  the game time, as the game clock is (see "The game clock" in `src/net/CLAUDE.md`):
  nothing stepped or saved; every start takes a new seed (in the tests' servers clear
  weather held instead, `Server::first_weather`: a seed's rain made a car's test fail
  now and then; a test wanting weather sets it). The game time is the clock's
  unwrapped (`GameClock::game_seconds`: days on from the server's start), so the
  weather goes by game hours at the server's day speed.
- **The same bits everywhere**: the physics will read it (temperature, wet roads), so
  only `+ - * /`, `floor`, `rem_euclid` and `maths` (libm) in `mod.rs` and
  `forecast.rs`; `the_weather_has_the_same_bits_everywhere` (run under node by
  `check.sh`, as `sim::same_bits`) hashes a long sweep against `SWEEP`: a change to the
  timeline updates the constant.
- How it's made: one moisture value (value noise, octaves `MOIST`) sets the cover and
  the rain by bands (`M_CLEAR` … `M_HEAVY`); the rain's band lies above full cover, so
  rain only comes out of overcast and every change is smooth. Fog is a noise of its own
  (`FOGGY`) raised round dawn, only while it doesn't rain. `Conditions::kind` names a
  moment (`Kind`). The bands are set by the ignored `moisture_spread` (the spread of the
  values) and held by the tests: rain's share, every kind coming, states lasting tens of
  game minutes, smooth changes, the day's temperature curve.
- `Source`: the seed's timeline (`World`) or a state held (`Fixed`: cover, rain and fog
  per `Kind::held`, the temperature still following the day, the roads soaked from the
  start). The server's `--weather` (`cycle` or a state; `nix/module.nix`'s `weather`)
  sets the world's.
- **Each realm has a weather** (`Realms`, the server's): an event's round set to a state
  has it held (the round's start puts it in, its end takes it out); every other realm,
  "Current weather" rounds too, reads the world's very timeline (no copy). Whatever goes
  by the weather in a realm asks `Realms::in_realm`: the cars' climate
  (`server::step_shadows`), the traffic (see "Weather" in `src/traffic/CLAUDE.md`), what
  each player is told.
- On the wire: `ToClient::Weather` (`Told`: the seed, the world's source, the source of
  the world the player sees, `here`: its round's or the watched player's, and the game
  time at the server's time) to a player let in, with every clock reading, and at once
  when `here` changes (`Peer::weather_told`); the game keeps it as `Connection::weather`
  (`Known`: both timelines, the game time on our `Time<Real>` and on the server's
  timeline; `Known::apart` is the round's state when it isn't the world's).
- **The roads' wetness** (`Timeline::wetness`): closed form, never stepped. The rain is
  taken per `WET_CELL` of game time (aligned to the grid, at each cell's middle) and
  folded from dry `WET_CELLS` back: towards what the rain soaks the road to while it
  rains, drying exponentially after (quicker in sun and warmth, never slower than
  `DRY_SLOWEST`, which the look-back must cover). Across a cell's edge it runs on, but
  for what the look-back's far end drops. `the_roads_wetness_has_the_same_bits_everywhere`
  hashes a sweep (`WET_SWEEP`, under node too).
- **A car's climate** (`Climate`, in the car's state; see "Weather in the physics" in
  `src/physics/CLAUDE.md`): the timeline, the rate and the game time of the car's next
  step, run on by its steps, and the wetness as its cell began, folded on a cell at a
  time (`Climate::run`), so a step looks the weather up once (`Climate::now`: the cell's
  temperature and the wetness within it). Set from the closed form (`Climate::at`); the
  two agree but for the look-back's far end
  (`a_climate_carries_the_wetness_as_the_closed_form_has_it`).
- The forecast (`forecast.rs`, `Timeline::forecast`): the next `forecast::HOURS` whole
  hours from the timeline with an error added, a fixed noise of the seed scaled by the
  lead, so the same for everyone and an hour's forecast sharpens as it nears. The
  chance of rain is how far the hour's wettest moisture comes over the rain's band
  against the error then, in tenths. A fixed source forecasts itself.
- The forecast window: the central menu's "Weather" (on Main, its value the world's
  weather now; `menu::forecast`): the game time, now, the visibility, in a round with a
  weather of its own "This event" and that, then the hours (always the world's), each
  with a picture drawn by egui's painter (no font has the symbols).
- What it looks like (the sky, the light, the fog; the rain, wet roads, spray, the
  windscreen's drops: `rain.rs`, `wet.rs`, `screen.rs`, cosmetic, std maths allowed): "Weather's look" and "Rain and wet surfaces" in the `visuals`
  skill; how it sounds: "Ambience" in `src/audio/CLAUDE.md`. All of it follows the
  weather of the world the camera's car is in (`Known::here`: our own round's, the
  watched player's), easing over a moment into or out of a round as out of a shop. The
  look's roads' wetness (`look::Wet`) is `Timeline::wetness`, the physics' closed form,
  never a second model.
  Shots: `WEATHER=<state>` runs the shot's server with `--weather`, `SKY` holds a
  state in the sky alone (see the `screenshots` skill).
