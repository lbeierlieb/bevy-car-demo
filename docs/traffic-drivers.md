# Plan: traffic that gives way, overtakes, and drives in different temperaments

A plan while it's built (see "Where the rest of the notes are" in `/repo/CLAUDE.md`):
once done, what's worth knowing moves into `src/traffic/CLAUDE.md` and its
`NOTES-reference.md`, what's left open into `docs/backlog.md`, and this file is deleted.

## Where it starts

- Drivers on rails (`traffic/mod.rs`, `drive`): the front axle follows the path of the
  route's lanes; an intelligent driver model (IDM) sets the speed towards
  `keen` × limit (`KEEN` 0.88–1.1) and the bends ahead, with a leader: anything reaching
  into the lane ahead (`ahead`). `TIME_GAP`, `ACCELERATION`, `COMFORT_BRAKING`,
  `CORNERING` are the same for everyone; keenness also sets the `Shifter`'s shift points
  and throttle (`traffic/powertrain.rs`).
- No right of way at junctions (cars drive through each other's corners; any box contact
  crashes, which is fine, user's decision). The one exception: narrow parts
  (`network::Narrows`, `approaching`, `admit`): a waiting line, held drivers stop at it as
  for a car standing there, `COMMITTED` past it they go whatever.
- No lane changes except into turn lanes (`Edge::turns`, moving over as they open). A
  player's car or a wreck standing in a lane holds the queue behind it for good.
- The map has stop and give-way lines (`Terrain::junction_lines`, ≥ 200 on Gerach, from
  OSM `highway=stop|give_way`) and each road's `RoadClass`; no traffic lights.
- Traffic is server-side; `Driver` isn't in a snapshot or a message, so none of this
  needs a `PROTOCOL` bump unless a message changes. `Network` must stay a pure function
  of the map (players build it too).

## Decisions (user's)

- Drivers come in temperaments, from calm to keen as now, plus aggressive ones: faster
  than usual, closer gaps, sometimes ignoring give-way, overtaking eagerly.
- How carefully a driver checks before overtaking varies with its temperament.
  Aggressive drivers may misjudge, overtake anyway and crash: that's fine.
- Every driver overtakes something standing or crawling in its lane: a player's car
  blocking the lane (and a wreck) must not hold traffic for good; traffic goes round it
  and moves along. Calm drivers only do so with a clear view and nothing coming.
- Crashes stay acceptable (earlier decision); no roundabout give-way (earlier decision).

## Assumptions (not stated by the user; keep unless they say otherwise)

- German rules: the map's stop / give-way lines decide first; otherwise the higher
  `RoadClass` has priority; between equal classes from `Unclassified` down, right before
  left; a driver turning left gives way to oncoming traffic going straight or right.
- Traffic gives way to players' cars (by their place and velocity, like `ahead` sees
  them) but never counts on a player giving way.
- Aggressive drivers are a share of the normal traffic (~12 %, a constant), not a mode.
- No traffic lights (none in the data). No overtaking where a narrow part, a junction
  or a one-way road's end is within the distance needed. The map has no no-overtaking
  lines, so drivers judge by the road's shape (sight distance from the path's bends).
- One-way multi-lane roads (motorway): overtaking there is a lane change left, last and
  optional (Gerach's motorway is short).

## Steps (each a commit or a few, `check.sh` green each time)

1. **Temperament.** Replace `Driver::keen` with a profile (`Temperament` or similar):
   speed share, time gap, acceleration, comfortable braking, cornering (sideways m/s²),
   shifter keenness, accepted gap at junctions, chance to roll through a give-way, and
   overtaking: willingness (how slow the leader must be, how long it's followed) and
   care (the safety margin on the oncoming check; aggressive ones may shave it below
   what's safe). Calm to keen keep today's numbers; aggressive about: 1.15–1.35 × the
   limit, 0.8 s gap, ~2× acceleration, 3 m/s² braking, 3.5–4 m/s² cornering, late
   shifts and full throttle. Rolled from the driver's `Rng` at spawn.
2. **Priorities and conflicts** (`traffic/network.rs`, pure function of the map): for
   each leg into a junction whether it stops, gives way or has priority (lines, then
   class, then right before left); for each pair of turns through a junction whether
   their corners cross or merge, and where (distance along each). Gerach has many
   split junctions (nodes a few metres apart, "stubs"): treat a cluster as one junction
   so nobody waits inside it. Tests on known junctions of the map (a side road with a
   give-way line, a right-before-left crossing in a village, a stub pair).
3. **Giving way** (`traffic/mod.rs`): a driver that must give way, near the junction
   (as `approaching` does for narrow parts), checks the vehicles (traffic and players)
   on conflicting turns with priority: it goes only if it's through the conflict point
   its accepted gap before they reach it; else it stops at the line (the narrow parts'
   held-at-the-line leader). Stop: stands still first. Past the line it goes whatever
   (as `COMMITTED`). Right before left with all sides waiting: who waited longest goes
   (ties: lower id), so there's no gridlock. Aggressive drivers accept shorter gaps and
   sometimes go without looking. Keep it cheap (60 cars on a small server): only
   drivers near a junction check, only against cars near it. Tests: a side road waits
   for a passing stream and then goes; a left turner waits for oncoming; nobody waits
   for good at a busy junction; fewer junction crashes over a long run than today.
4. **Overtaking** (two-way roads with a lane each way, not single-lane ones): a
   sideways offset of the path (state on the driver, eased over like moving into a turn
   lane) into the oncoming lane. Starts when the leader is slower by the temperament's
   margin (or standing: any driver), the road ahead is straight enough to see the
   distance needed, no junction / narrow part / one-way end within it, and nothing
   coming within it at both speeds plus the temperament's margin (aggressive: may be
   negative, so some misjudge and crash). While out it follows in both lanes, drops back
   if something appears and there's room, tucks back in past the leader with a gap.
   Going round a standing player's car or wreck: the same, at low speed, the offset only
   as far as needed. Tests: a driver passes a slow driver on a straight; nobody passes
   into a bend or with someone coming (calm); a queue behind a player's car standing in
   the lane gets past it; aggressive drivers do pass where calm ones don't.
5. Optional: lane change left on one-way multi-lane roads.

## Watch out for

- The narrow parts' rules and tests (`admit`, the Baunach bridge tests) must keep
  working; reuse their mechanics rather than duplicating them.
- Path rebuilding is expensive (`Driver` keeps its path; rebuilding every step cost 4×):
  the overtaking offset goes on top of the path, not into a rebuilt one.
- Brake lamps and indicators: signal left/right when pulling out and back in.
- Tests share expensive fixtures (`Terrain::baked`); long runs are split into a test each.
