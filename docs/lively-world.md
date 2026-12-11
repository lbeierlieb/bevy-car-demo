# Plan: a livelier world

The user's wishes and decisions for Gerach's world. Built step by step (a commit each,
`check.sh` before each); once a step is built, what's worth knowing moves into the
topic notes and the step is struck from here. Model looks wait for the user's review.

## Decisions (user's)

- **Server game clock**: the server keeps one time of day, running faster than real
  time (a game day takes a server option's minutes). Traffic follows it. The players'
  sky gets an option to follow the server's clock (the default); Day/Dusk/Night/Cycle
  stay as the other choices.
- **Traffic density by place and time**: bigger roads get more traffic, small village
  streets much less; the motorway more. Today a lone country road can be busy while a
  village's many streets look empty: density must be per road (class, lanes), not per
  network area. Rush hours (morning, evening) busier, the night quiet, by the server's
  clock.
- **LKWs on the motorway**: lorries spawn only on the motorway's carriageways and never
  leave it (never take an exit; they leave the map at its ends). Slower, keep right.
  A model of their own (made-up, no brand).
- **Tractors, rare**: on roads (slow, other traffic overtakes them) and working fields:
  slowly up and down in strips across a field (fields and crops stay as they are;
  tractors drive through the crops), then leave by the field track. A model of their
  own (made-up, no brand).
- **Parked cars in driveways and yards**: in front of houses and in farm yards, off the
  road, solid (the server knows them). Never on parking lots and never on streets.
- **Parking lots** (`amenity=parking` areas, e.g. the REWE at Baunach): the bake turns
  them into smooth asphalt areas, finely meshed like roads (today partly road, partly
  terrain asphalt). Traffic never spawns on or routes through them (they are for
  drifting and meeting). No bay markings.
- **The railway Ebern–Bamberg**: rails baked on the line, a train driving back and
  forth on it (by the server's clock, everyone sees it in the same place). Solid. No
  barriers at level crossings; traffic waits for the train. Made-up livery.

## Order

Each step leaves the game working.

1. ~~Server game clock, sent to the players; the sky option "Server time".~~ Built: see
   "The game clock" in `src/net/CLAUDE.md`, the `daytime::Daytime` resource for the
   steps after.
2. ~~Traffic density per road and by the clock.~~ Built: see "How busy the roads are"
   in `src/traffic/CLAUDE.md`.
3. ~~Parking lots as asphalt areas in the bake; out of traffic's network and spawns.~~
   Built: see "Parking lots" in `src/editor/CLAUDE.md`.
4. ~~LKWs: model, motorway-only traffic.~~ Built: see "Lorries" in
   `src/traffic/CLAUDE.md`.
5. ~~Tractors: model, on roads, working fields.~~ Built: see "Tractors" in
   `src/traffic/CLAUDE.md`.
6. ~~Parked cars in driveways and yards.~~ Built: see "Parked cars" in
   `src/traffic/CLAUDE.md`.
7. Rails and the train.
