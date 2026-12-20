# Plan: quick travel by rocket

Quick travel no longer has the rescue helicopter carry the car: a rocket shell grows
round it, it launches, flies a fixed arc over a cloud sea drawn for this flight and comes
down under a parachute on the travel point (user's decisions: about 15 s, the same for
every trip; a white space rocket with red fins; the helicopter stays for the rescue, R).

## The script (server, `src/travel/flight.rs`)

A trip is a pure function of its clock (s since the server started it), the car's start
(centre of mass, rotation), the point (where `Car::place` puts the centre, the yaw) and
the shell's size (from the car's hull): `Trip::at(clock) -> (position, rotation)`, and the
cloud sea's base under the car. The server's `Shadow` has a `Trip` in place of the
rescue's cruise: each step after the simulation it sets the car's body on the path
(velocities from the path, as the rescue's carry does), and at the end `Car::place` (in
neutral, parking brake on, the engine as it was).

| phase | clock (s) | what |
|---|---|---|
| transform | 0–1.4 | petals fold up round the car from the ground; car stays put |
| rear up | 1.4–2.0 | the rocket swings nose up about its tail on the ground |
| launch | 2.0–3.0 | ignition, straight up, speeding up |
| arc | 3.0–10.5 | up through the clouds, along the top, down over the point |
| catch | 10.5–11.3 | the parachute opens, the fall stops above the cloud sea (**hold** here) |
| descent | 11.3–13.6 | down through the clouds, level under the chute; retro rockets last 0.6 s |
| open | 13.6–14.4 | on the ground; the petals open |
| away | 14.4–15.0 | the shell falls away and vanishes; `Car::place` at 15.0 |

- The cloud sea's base: the ground at each end plus `CLOUD_BASE`, lerped along the way;
  the cruise stays `ABOVE_CLOUDS` over its top and clears the highest ground and
  obstacles between by `CLEARANCE`.
- **Hold**: the clock stops at the catch's end until the player's game says it has the
  map round the point (`ToServer::TripReady`), at most `MOST_HOLD`; then it goes on (the
  game then holds the car as after any far move). Tests' players (whole map) say so at
  once.
- Refusals as now (`Shadow::travel`, `net::travel`); no cancelling; a server move ends
  the trip (as it lets go of a rescue).
- Interest and traffic: while travelling, the server centres what it sends the player
  and traffic's anchor on the nearer end of the trip (the start until half way, then the
  point), not on the car in the sky.
- The notice: "Flying to …" and "Landing in N s", or while held "Waiting for the ground
  below".

## The wire

- `CarState::rocket: Option<RocketState { clock, clouds, held }>` (a flag bit, 8 bytes),
  sent with every state of a travelling car (scripted); the helicopter's pose stays for
  rescues.
- `ToClient::Travel { points, rocket }`: the rocket model's fingerprint with the points;
  the game asks for the model (`ToServer::Model`) as for the train.
- `ToServer::TripReady`. `PROTOCOL` bumped, wire bytes re-recorded.

## The model (`tools/models/rocket.py`)

One shell for all cars, built round a reference box (`travel::shell`'s `REFERENCE`), the
game scales it to each car's hull (and wheels). Pieces: `Shell` (floor, tail, nozzle,
retro nozzles), `Petal.L`, `Petal.R` (lower sides, hinged on the floor's edges),
`Petal.TL`, `Petal.TR` (the top quarters, hinged on the lower petals' top edges), each
with its slice of the nose cone and a red fin; `Chute` (canopy in white and red gores, its
lines to one point). White paint, red fins (`TailLamp` tone), metal nozzle. Listed in
`catalogue/models.rs` (`ROCKETS`); `body::model::Part::Rocket` reads the piece names.

## The game (`src/travel/show.rs`, `clouds.rs`)

- Every remote car whose state has a rocket (ours too, drawn while spectated) gets a
  `Rocket` entity: the shell's pieces posed by the clock (interpolated between states
  as the scripted car is shown), the flame (a blended cone, its flicker by transform),
  retro flames, the chute, smoke through the spray (`spray::Plumes`, following the
  particles setting), a scorch mark at the launch spot fading by its shader's
  `globals.time` (material written once).
- Our own trip: the chase camera from behind along the trip's way, whatever view was on
  (`camera::TripView`), back to it after. The cloud sea (one plane following the camera,
  its shader's noise drifting by `globals.time`) at the state's `clouds`; a whiteout
  inside the layer (a sphere round the camera, materials by steps); above the layer's
  middle ("aloft") the map's chunks are hidden and the scenery's streaming waits (no
  builds, no drops), the map's fetcher's focus is the nearer end of the trip (no
  groups under the arc; the start's not dropped until half way), no boxes ahead.
- Sound (`audio/rocket.rs`, part of the effects): the roar of the burn, the retro
  rockets' hiss, the whirr of the petals, the chute's pop; the car's engine is hushed
  while it's shut in (heard again when the petals open). Every rocket on screen.

## Tests

- The script: the same 15 s from anywhere to anywhere (near, far, up and down hill);
  continuous (no jump between steps); clears the terrain and what stands on it between
  launch and landing; ends exactly where `Car::place` puts the car, facing the point's
  way, neutral, parking brake, engine as it was; holds without the ready word, at most
  `MOST_HOLD`.
- `net/tests/travel.rs`: the trip for everyone to see (Ben sees the rocket state, the
  shell's clock running), the refusals unchanged, the car placed as before; a streamed
  player's trip holds under the chute until the target's groups come.
- The rescue helicopter's tests unchanged.

## Screenshots

The shell growing round the Corwin, the launch, above the cloud sea, the parachute,
the petals opening, the car on the point; another player's view of a launch. The shots'
server can run the trip slower (`CAR_SIM_TRIP_PACE`, shots only, like
`CAR_SIM_TRUST_PLACEMENTS`) so phases can be caught on lavapipe.
