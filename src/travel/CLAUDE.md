# Notes: Quick travel

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/travel/`; keep it up to date.
Screenshot recipes: the `screenshots` skill's `recipes.md`.

## Quick travel

User's decisions: no teleport; a rocket flies the car (seen by everyone, a scripted car
as a rescue is); free, no cooldown, no cancelling once started; only to the server's
travel points, which aren't shown in the world (no marker, no label). The rescue (R)
stays the helicopter's (see "Helicopters" in `src/heli/CLAUDE.md`).

`src/travel/`: `mod.rs` the points, `flight.rs` the flight (the server's), `shell.rs` how
the shell is fitted round a car, `show.rs` the rockets drawn, `clouds.rs` our flight's
cloud sea (the game's, `TravelPlugin` in `CorePlugin`). Heard: `audio/rocket.rs`.

- **The points** are a list of the server's own, like the shops' (`server --travel
  FILE`, `services.car-sim.travel`; none without one), sent after the events
  (`ToClient::Travel`, with the rocket model's fingerprint). The repo's is
  `assets/travel.cfg` (its header gives the format, `x z heading name`; `mod.rs` reads
  it), one per village on the map, named by the village (real names: the made-up rule is
  for cars, shops and events). A point is exactly where the list puts it, facing its
  heading (compass degrees, as the gizmos show them): place one by driving there,
  stopping facing the way out, pressing 1 and copying x, z and heading.
  `every_travel_point_is_on_paved_ground` checks the repo's: inside the barricades, on a
  parking lot or a paved road for cars (no track) facing along it, `CLEAR` from anything
  standing (parked cars too) and `MARKER_CLEAR` from every shop's and event's marker (on
  one, the car would be offered it and a ghost).
- **The flight** (`flight::Trip`, the server's only): a pure function of the trip's clock,
  the same `flight::TRIP` from anywhere to anywhere (`flight.rs`' constants give the
  phases): the shell grows round the car (it stands, the engine as it is), the rocket
  rears up about its tail, launches straight up, flies a ballistic arc (no level
  stretch: up through a cloud sea to its apex, `flight::APEX` over the higher end's
  ground, and straight down over the point, its nose along the way it goes), opens its
  parachute over the clouds, sinks level through them, fires its retro rockets, lands,
  opens its shell, and `Car::place` sets the car on the point (neutral, parking brake
  on, the engine as it was). The cloud sea is `flight::CLOUD_BASE` over the ground at
  each end (lerped across), `CLOUD_THICKNESS` thick. The apex clears the land and what
  stands on it between (`every_trip_takes_the_same_time_and_clears_the_land` over the
  repo's points). Heights and the 15 s together make it fast (the climb near Mach 2,
  the drop under the chute some 150 m/s, the retros braking hard): cartoon physics,
  chosen to keep `TRIP`. The shadow flies it after each step (`Trip::fly`, as the
  rescue's carry), the car's body on the path, its velocities the path's; it holds on to
  the car while the driver's away.
- **Waiting for the map**: the clock holds at `flight::HOLD` (hanging under the
  parachute, above the clouds) until the player's game says it has the map round the
  point (`ToServer::TripReady`, sent once by `client::follow_trip` when the ground there
  is `settled`), at most `flight::MOST_HOLD`. The notice says so meanwhile. The game
  fetches the map round the point from the ask on (`Connection::trip`, a lookout of the
  fetcher) until refused or set down.
- **On the wire**: each `CarState` of a car on a trip carries a `RocketState` (the clock,
  the cloud sea's base, whether it holds), so every game can draw the rocket by the
  clock. The server's interest and the traffic round a travelling player centre on the
  trip's nearer end (`Shadow::interest`), never on the sky. A car on a trip is sent to
  everyone near at the full rate (`RATES`' lower ones by distance would make it jump),
  and goes (`ToClient::Gone`) beyond `NEAR`, as any car.
- **The server decides** (`src/net/travel.rs`, `Shadow::travel`): `ToServer::Travel`
  names a point by its place in the list; refused with the reason
  (`ToClient::TravelRefused`, shown as `Connection::refusal`) in an event (lobby or
  round, so the hunted too), while watching another player, without a car, for a car
  moving faster than `TRAVEL_STOPPED`, one the server has already (rescued, travelling,
  held), in a shop's scene or on a dyno. The notice (`Yours::notice`) says "Flying to …"
  and the seconds left.
- **What everyone sees** (`show.rs`): every remote car whose states carry a rocket gets the
  shell round it (`Fit` from its `Looks`), posed by the clock as of when the car is shown
  (`RemoteCar::rocket_at`): growing, the base (floor, tail cone) rises out of the ground
  with the shell's two halves open beside the car, and they close over it like a
  clamshell's (each side's two petals turned as one: folded apart they read as two
  bodies), then it rears up; the flame, the parachute, the retros, the halves opening and
  the shell sinking into the ground. Its meshes end in the fog as a car's do (`graphics::EndsInFog`), so others
  see it climb into the haze and go. Our own trip is drawn the same way (the remote copy
  of our car is what's seen while the server has it). Smoke goes into the tires' particles (`spray::Plumes`), so it
  follows the particles setting; a scorch mark is left where it took off, fading by
  stepped materials' handles (no material written). The car's engine is heard faintly
  while it's shut in (`show::ShutIn`).
- **Above the clouds nothing heavy is drawn or built** (`clouds.rs`): the cloud sea is
  drawn only for our own flight (its top and underside following the camera, white round
  the eye inside it). Above its middle (`clouds::Aloft`) the main camera sees only the
  render layer `show::ALOFT` (the sky dome, the sun, the clouds, the rockets and the car
  in one, by `Propagate`), and the scenery's chunks aren't streamed but within reach of
  the point (`Aloft::builds`: hanging there under the chute they're built, so the ground
  is there as it sinks through the clouds). Up there the camera's far plane is
  `clouds::ALOFT_FAR` (the sky dome scales with the far plane, `sky::follow_camera`), the
  fog the high air's haze (`clouds::ALOFT_FOG`, in `weather::look`), the sheets `SPAN`
  wide with a mipmapped texture: the sea fades into the haze towards the horizon. The
  map's fetcher
  centres on the trip's nearer end, with no boxes looked for ahead, and keeps the start
  as a lookout (`Connection::trip_from`), so nothing is fetched or dropped under the
  flight. The camera is the chase view from behind along the course while we fly
  (`camera::TripView`); the driver's view comes back after landing.
- **Screenshots**: `CAR_SIM_TRIP_PACE` (0.01 to 1, where the server is made:
  `Server::trip_pace`) slows the rocket's clock, so lavapipe's slow frames catch each
  phase.
- **The model** (`tools/models/rocket.py`, `src/catalogue/models/rocket.model`, listed in
  `catalogue/models.rs`' `ROCKETS`): one shell for every car, built round
  `shell::REFERENCE` and stretched to each car's box (`shell::Fit`); its pieces are
  `body::model::ROCKET_PIECES` besides the `Shell`.
- The window is `src/menu/travel.rs` (see "Menus"). Tests: `flight.rs`' (the path, the
  hold, the engine), `src/net/tests/travel.rs` (the server's word, what others see),
  `a_quick_travel_holds_under_the_parachute_until_the_map_is_here` (streamed).
