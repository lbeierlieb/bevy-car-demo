# Plan: a wider motorway with a hard shoulder that becomes the merge lanes

A plan while it's built (see "Where the rest of the notes are" in `/repo/CLAUDE.md`):
once done, what's worth knowing moves into the topic notes ("Map editing", "Road
markings" in `src/editor/CLAUDE.md`, "Traffic"), what's left open into
`docs/backlog.md`, and this file is deleted.

Waits for `docs/traffic-drivers.md` to be done: both touch `lanes.rs` and
`traffic/network.rs`, and a re-bake changes what the traffic tests drive on.

## Where it starts

- Road widths are baked (`tools/bake/src/main.rs`, `road_style`): `width` tag, else
  `lanes` × 3 m + 0.5, else the class default (motorway 7 m). A 2-lane carriageway is
  6.5 m, a 3-lane one 9.5 m (real German ones are ~11 m and ~14.5 m with the shoulder).
  The terrain is levelled and cut to that width in the bake, so a change needs a re-bake
  of `assets/gerach.terrain` (commit it).
- Roads are symmetric about their OSM centreline (`Road::width_at`); everything that
  keeps off roads (houses, trees, fences, barriers, crops, bridges' ends) uses that.
- The lane layout (`lanes.rs`) splits the width equally among the lanes; lanes that open
  or close (merge and exit lanes: 3-lane stretches of the carriageway) open from nothing
  over `OPEN` 25 m with a smoothstep; motorway lines are wider (`markings.rs`,
  `MOTORWAY_EDGE` 0.25 m, `MOTORWAY_LANE` 0.15 m).
- Traffic on a one-way road keeps to the through lane (3-lane stretches: the middle);
  exit lanes aren't driven, because OSM's slip roads leave from the carriageway's
  centreline (backlog).

## Decisions (user's)

- The motorway is wider and has a hard shoulder (emergency lane) on the right.
- Where a merge or exit lane is, the shoulder turns smoothly into it (and back after).

## Assumptions (not stated by the user; keep unless they say otherwise)

- Only the motorway's carriageways (class `Motorway`, one way) get it; links and trunk
  roads stay as they are. A two-way motorway way (rare on Gerach) gets none.
- German cross-section (RQ 31-like): lanes 3.75 m (the leftmost 3.5 m), left edge strip
  0.75 m, hard shoulder 2.5 m: a 2-lane carriageway about 10.5 m, 3-lane (lanes that way,
  shoulder included) about 14 m. Explicit `width` tags on motorway ways are ignored (they
  rarely include the shoulder consistently).
- The shoulder is a lane in the layout that nobody drives along (a lane kind
  "shoulder": not a traffic lane, not counted for `lanes`), at the right edge.
- Where a merge/exit lane opens, it opens in the shoulder's place: the shoulder narrows
  to nothing over the same stretch the merge lane opens (constant total width), and
  where the merge lane closes the shoulder reopens. So a 3-lane stretch (2 + merge) is as
  wide as 2 lanes + shoulder plus the difference between a lane and a shoulder (~1.25 m),
  tapering, not a step.
- Lines: broad solid edge line between the lane and the shoulder (`MOTORWAY_EDGE`); none
  at the shoulder's outer edge; between the merge lane and the through lane a broad
  dashed line (German "Breitstrich", 0.25–0.30 m, 6 m dash / 6 m gap) where it was a
  lane line before.
- The road stays symmetric about the OSM line (the lanes shift left of it by half the
  shoulder) unless step 1 shows that pushes the two carriageways into each other; then
  the road gets an offset to its right (`Road` field, baked) for the motorway only.
- Traffic ignores the shoulder: a player's car or a wreck standing on it holds no one.
  R (the rescue) on a motorway may put the car on the shoulder (nice, optional).

## Steps (each a commit or a few, `check.sh` green each time)

1. **Survey** (an ignored test that prints, nothing changed): each motorway way's
   lanes, width tag, length, and the distance to the other carriageway's centreline
   along it (min, median); where 3-lane stretches start and end and which ramp joins;
   bridges over and under it, houses/trees/fences within 8 m of today's edge. Decide
   from it: symmetric or offset, and whether anything collides.
2. **Width** (bake): motorway carriageway widths by the cross-section above, re-bake,
   check the terrain still conforms (bridge ends, cuts, the median), trees/houses/fences
   kept off, and the baked-map tests (`the_baked_map_knows_…`, markings, traffic
   network counts) still hold or are updated with reasons.
3. **Shoulder in the lane layout** (`lanes.rs`): the shoulder lane, its width, and the
   swap with merge/exit lanes (one smoothstep for both); the layout's tests: total width
   constant across the swap, lines continuous across joints, no lane narrower than it
   should be where both are partly open.
4. **Markings** (`markings.rs`): edge line beside the shoulder, nothing outside it,
   broad dashes by merge/exit lanes. Screenshot the motorway near a ramp by day (the
   `screenshots` skill; add the recipe to its `recipes.md`).
5. **Traffic** (`traffic/network.rs`): the through lanes' offsets from the new layout
   (the shoulder isn't a lane); the motorway tests (`motorway_drivers_keep_to_their_carriageway`,
   `a_driver_takes_a_motorway_ramp`) still pass. Optional: ramps joining at the merge
   lane instead of the centreline (the backlog's exit-lane item), and R onto the
   shoulder.

## Survey (step 1, `lanes::survey::motorway_survey`)

- 23 carriageway roads (`lanes` 2 or 3, one way), 2-lane ones 6.5 m, 3-lane 9.5 m. Every
  3-lane stretch is 2 lanes + a merge or exit lane: they start or end at a ramp's node
  (the 2-lane way going on there too, three roads: no `runs_into`) or run into a 2-lane
  way (tapered 24 m on the 2-lane one); the 3-lane ways have `turn:lanes`
  `none|none|merge_to_left|slight_right` or `change:lanes=yes|not_right|no`.
- Centreline to the other carriageway's centreline: min 9.7 m, 5 % 10.2, median 11.2,
  95 % 11.9. Symmetric 10.5 m (11.75 m) carriageways would overlap in places (the gap
  is the distance less the width): **offset**. The OSM line is taken as the line between
  the left and the second lane (strip 0.75 + 3.5 m to the left edge): the median then
  is 1.2–3.4 m.
- Bridges: the motorway's four (3-lane, ~50–60 m) over a primary road and tracks; none
  over it. No houses or plants within 8 m of today's edges; guard rails 0.4–4.7 m off.

## Watch out for

- A re-bake changes the terrain everything is tested on: run the whole `check.sh`,
  and look at the traffic and AI lap tests' numbers, not just pass/fail.
- Players build the same `Network` from the map: it must stay a pure function of it.
- The maps' fingerprint (engine maps) doesn't include the terrain; no engine re-bake.
