# Notes: Weather

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded
when working in `src/weather/`; keep it up to date. The phases still to build are in
`docs/weather.md`.

## Weather

User's decisions: no snow or ice; rain about a tenth of the time; one season, the air
about 8–28 °C, coolest before dawn and warmest mid-afternoon, clouds narrowing the
swing, rain and fog cooling; a forecast in the central menu, a little uncertain and more
so further ahead, but deterministic.

- **One weather per server, the server's** (`Timeline`): a pure function of a seed and
  the game time, as the game clock is (see "The game clock" in `src/net/CLAUDE.md`):
  nothing stepped or saved; every start takes a new seed. The game time is the clock's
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
  per `Kind::held`, the temperature still following the day). The server's
  `--weather` (`cycle` or a state; `nix/module.nix`'s `weather`) sets the world's.
- On the wire: `ToClient::Weather` (`Told`: the seed, the source and the game time at
  the server's time) to a player let in and with every clock reading; the game keeps it
  as `Connection::weather` (`Known`: the game time on our `Time<Real>` and on the
  server's timeline).
- The forecast (`forecast.rs`, `Timeline::forecast`): the next `forecast::HOURS` whole
  hours from the timeline with an error added, a fixed noise of the seed scaled by the
  lead, so the same for everyone and an hour's forecast sharpens as it nears. The
  chance of rain is how far the hour's wettest moisture comes over the rain's band
  against the error then, in tenths. A fixed source forecasts itself.
- The forecast window: the central menu's "Weather" (on Main, its value the weather
  now; `menu::forecast`): the game time, now, the visibility, then the hours, each with
  a picture drawn by egui's painter (no font has the symbols).
- What it looks like (the sky, the light, the fog): "Weather's look" in the `visuals`
  skill. Shots: `WEATHER=<state>` runs the shot's server with `--weather`, `SKY` holds a
  state in the sky alone (see the `screenshots` skill).
