# Drag race (plan, being built)

A new event kind next to hunt/race/heist: a 1 vs 1 quarter mile with a lobby, a Christmas
tree and a timeslip. Deleted once built (what's worth knowing moves to
`src/events/CLAUDE.md`, what's open to `docs/backlog.md`).

## Decisions

- **Where**: the road out of Baunach north towards Reckenneusig (6.5 m wide, two lanes).
  The start line is at (−229.5, 2062.5), heading 350°: 70 m past the last roadside fence
  (they end near z 2131) and just past the end of the long bend out of town (the road
  turns 2–5° per 20 m up to z ≈ 2075, then runs dead straight at 350° for 400 m). The
  quarter mile rises 2 m (0.5 %); the finish is near (−300.5, 1668); the shutdown zone
  bends at most 0.6° per 20 m for its first 300 m. The marker is 25 m before the line on
  the right-hand lane.
- **In the events file**: `drag x z name`, under it `strip x z heading` (the start
  line's middle and the compass heading down the strip). The server follows the road
  from there (`Terrain::road_from`) and refuses a strip that's too short, too narrow or
  bends on the timed part.
- **Staging**: cars are placed staged by the server (front axle `ROLLOUT` before the
  start beam), held (`Car::hold`) only for `SETTLE` to settle; from then on nothing holds
  them but the driver (parking brake on as placed, any gas releases it), so a clutch
  launch works and a real jump start is one.
- **Tree**: sportsman: three ambers 0.5 s apart, green 0.5 s after the last; when it
  starts is a little random. Shown on the driver's own step timeline
  (`Connection::step_time`), so the round trip to the server doesn't count as reaction.
- **Timing**: the server's, per simulation step (`drag::Clock`, stepped in
  `step_shadows`), the front axle's place along the strip, crossings interpolated within
  the step. Reaction = leaving the start beam − green (negative: red light); 60 ft,
  330 ft, 1/8 mile (with speed), 1000 ft, 1/4 mile (with trap speed) from leaving the
  beam.
- **Winner**: a red light loses (both: the first to leave loses); else first over the
  line (reaction + ET); a lane that doesn't finish loses.
- **Lobby**: at most two players; alone the host can run solo or add one AI opponent
  (trim and difficulty); a second player joining takes the AI's place.

## Slices

1. [x] Rules, strip, timing maths (`events/drag.rs`), event kind, list syntax, server
   rounds (solo, AI opponent, two players), the AI driver (`events/dragster.rs`),
   protocol 125, tests. The repo's strip is not in `assets/events.cfg` yet (slice 2).
2. [ ] Client: lobby window, bar with the tree, timeslip, strip markings and the tree
   beside the start.
3. [x] AI opponent (server; its lobby rows come with slice 2).
4. [x] Two players (second replaces the AI), leaving mid-run (server, tests).
5. [ ] Notes, backlog, screenshots, delete this plan.
