# Plan: traffic that drives the motorway properly

A plan while it's built (see "Where the rest of the notes are" in `/repo/CLAUDE.md`):
once done, what's worth knowing moves into `src/traffic/CLAUDE.md` and its
`NOTES-reference.md`, what's left open into `docs/backlog.md`, and this file is deleted.

Order (user's decision): starts only after `docs/traffic-drivers.md` and then
`docs/motorway.md` are done. It builds on both: drivers' temperaments, giving way and
overtaking (a sideways offset on top of the path) from the first; the hard shoulder and
merge/exit lanes in the lane layout from the second. Read what they left in the traffic
and map notes first; if the first already did its optional lane change left on one-way
roads, extend that rather than starting again.

## Where it starts (before the two plans above)

- On a one-way road a driver keeps to one lane (3-lane stretches: the middle); no lane
  changes except into turn lanes. Exit lanes aren't driven: OSM's slip roads leave from
  and join at the carriageway's centreline, so a ramp's lane runs straight into the
  through lane.
- Speed: the intelligent driver model towards the limit × the driver's share, the
  limits from the map (`network.rs`, every `LIMIT_STEP`).

## Decisions (user's)

- Drivers merge onto the motorway from the merge lane.
- They drive their preferred speed in the right lane.
- Stuck behind a slower driver, they overtake (in the lane to the left) and go back right.

## Assumptions (not stated by the user; keep unless they say otherwise)

- German rules: keep right (Rechtsfahrgebot); no overtaking on the right (a driver in
  the right lane doesn't pass a slower one on its left, it follows it; above 60 km/h
  it may go a little faster, as the law allows in a queue: leave it out at first);
  merging drivers give way to the carriageway's traffic; at the merge lane's end, if no
  gap, it slows and waits there (it never drives onto the shoulder).
- Preferred speed: where the map has no limit on the motorway (German default: none,
  130 km/h advised), drivers aim at about 130 km/h × their speed share, aggressive ones
  up to ~170; signed limits as now. Check what `network.rs` gives motorways today and
  change the untagged default only there.
- Lane changes follow MOBIL (Kesting, Treiber, Helbing 2007), built on the IDM already
  used: a change is safe if the new follower behind wouldn't need to brake harder than
  a limit, and worth it if the driver gains more acceleration than a threshold plus
  politeness × what it costs the others; keep-right as a bias towards the right lane.
  Politeness, the safe braking limit and the threshold come from the temperament
  (aggressive: little politeness, cut in closer; some misjudge and crash: fine, as with
  overtaking).
- Courtesy: a driver in the right lane coming up to a merge may move left to let
  mergers in if the left lane has room (polite temperaments only).
- Exits: a driver whose route leaves takes the right lane in time (from ~1 km, or as
  soon as it's on), then the exit lane once it's open, then the ramp.
- Players' cars count like traffic for the lane checks (place and velocity), but nobody
  counts on them giving way or keeping right.
- A lane change is the overtaking offset from the first plan between a one-way road's
  lanes (eased over a few seconds at speed, indicators on), not a rebuilt path; while
  changing, the driver looks for leaders in both lanes.

## Steps (each a commit or a few, `check.sh` green each time)

1. **Ramps join the merge lane** (and exits leave from the exit lane): the ramp's path
   connects to the merge/exit lane of the layout, not the centreline (the backlog's
   exit-lane item); if the motorway plan did this already, skip. Test: a driver taking
   a ramp is in the merge lane where it opens, and exits from the exit lane.
2. **Motorway speed**: the untagged motorway default, temperament spread at speed;
   spawn on the motorway at the driver's speed, not standing. Test: drivers on an open
   stretch settle at their preferred speeds.
3. **Lane changes** (MOBIL): keep right, overtake a slower leader, go back right with a
   gap; no passing on the right. Tests: a fast driver behind a slow one on a 2-lane
   stretch passes it on the left and returns right; nobody passes on the right; a calm
   driver doesn't cut in front of a faster one coming in the left lane.
4. **Merging and exits**: give way from the merge lane by the IDM's gap check against
   the right lane, wait at its end without a gap; courtesy moves left; exits taken from
   the right lane. Tests: a driver merges into a stream with gaps; with no gap it waits
   at the end and goes when one comes, nobody waits for good; a driver leaves at its
   exit.
5. **A long run** on the motorway with mixed temperaments: no gridlock, few crashes
   (count them, aggressive ones may), mean speeds per lane printed.

## Watch out for

- Cost: lane checks only for drivers on multi-lane one-way roads, only against cars
  within a few hundred metres on the same carriageway.
- Gerach's motorway is short (the carriageways leave the map within a few hundred
  metres of their ends): drivers spawned there leave quickly, so tests place drivers.
- The narrow parts, give-way and two-way overtaking from the first plan must keep
  working; reuse their mechanics.
