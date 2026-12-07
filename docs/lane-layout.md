# Plan: lanes from the map (turn lanes drawn and driven)

Steps 1 to 5 done; next step 6.

What the user wants: where the B 279 (and other roads) widen for a left-turn lane at a
junction, lane lines that follow the road smoothly and say which lane is which, and
traffic that uses the turn lane.

## What we have now

- A road knows only its class, `lanes` and `oneway` (`Facts` in `tools/bake/src/roads.rs`,
  `Road::lanes` in `src/terrain.rs`). `lanes=3` makes the bake widen the road to
  3 × 3 m + 0.5 (`tools/bake/src/main.rs`, 9.5 m against a primary's 7), and the narrower
  road it runs into widens at its end towards it (`taper`, `Road::width_at`).
- `markings.rs` paints a two-way road tagged `lanes ≥ 3` as that many equal lanes across
  its width, so the pocket's lines start and stop at the way's ends: three lines that
  switch to two at once, not following the taper, and nothing says which lane is the
  turn lane.
- Traffic (`traffic/network.rs`) has one lane each way per edge, at `lane_offset(width)`
  (a quarter of the width, clamped): the lane jumps outward at the pocket's ends, and
  nobody uses a turn lane. Drivers plan their route `LOOKAHEAD` (200 m) ahead, so they
  know their turn before the pocket starts.

## What the map data has

OSM tags every turn pocket. The bake's import keeps only `osm::KEEP`'s tags, so
`map/gerach.osm` lost them, but the retag extract in `tools/bake/cache/` has them. **Every
two-way road on Gerach tagged with 3 lanes has them** (62 ways: B 279 23, B 4 26, BA 16 8,
BA 37, St 2197, Gewerbepark). A typical B 279 pocket way:

```
lanes=3  lanes:forward=2  lanes:backward=1
turn:lanes:forward=left|through          (or left|through;right)
change:lanes:forward=not_left|yes        change:lanes:backward=no
```

- `lanes:forward` / `lanes:backward`: how many lanes each way (along the way's points /
  against them). Which side has the pocket.
- `turn:lanes:*`: per lane from left to right, where it goes (`left`, `through`, `right`,
  `;` joined). The turn lane is the leftmost one, by the centre line.
- `change:lanes:*`: per lane, whether one may cross its line to the left or right (`no`,
  `not_left`, …). `not_left` on the turn lane and `no` on the single lane back: the centre
  line is solid along the pocket; `yes` on the through lane: the line between turn and
  through lane is dashed.
- 17 one-way ways have `turn:lanes` too (approaches on dual carriageways and in town).
- Not in the data: where exactly the pocket starts inside the way (the way is the
  pocket's length; the widening is the taper on the road before it) or any hatched
  island. `destination:lanes` and the like aren't needed.

## Steps

1. **Done.** **Data in the map file.** Add `lanes:forward`, `lanes:backward`, `turn:lanes`,
   `turn:lanes:forward`, `turn:lanes:backward`, `change:lanes`, `change:lanes:forward`,
   `change:lanes:backward` to `osm::KEEP`; run `bake retag map/gerach.osm` against the
   cached extract. Check that retag only adds tags to ways already there (the user's
   edits in the editor and JOSM untouched), and that the editor keeps the tags. Commit
   the map file.
2. **Done.** **Bake.** `Facts` and the game's `Road` gain lanes per direction and per lane its
   turns and changes (compact: at most 8 lanes, a few bits each). For a tapered end,
   record the road it runs into (which end, its layout there), so markings and traffic
   can carry lines across the joint. Terrain format bumped, `assets/gerach.terrain`
   re-baked and committed. Untagged roads keep today's rules.
3. **Done** (`src/lanes.rs`, its header has the rules). **A lane layout per road** (shared by markings and traffic, in the game, so rules
   change without a re-bake): for any point along a road, its lanes in order across it
   (offsets of every line from the centreline, each lane's direction and turns, each
   line solid or dashed). Along a taper (the end of the road running into the pocket)
   the lines move smoothly from the narrow road's place to the wide one's: the lines
   either side stay at the edges, the centre line shifts, and the turn lane opens from
   nothing between them. Tests: the line offsets are continuous along a road and across
   every joint on Gerach; each pocket's lanes match its tags.
4. **Done** (`markings.rs`' header has the rules). **Markings** from the layout: lane lines that follow the taper, a solid centre line
   along the pocket where `change:lanes` says so, the dashed line between turn and through
   lanes (shorter dashes near the junction, German style), turn arrows on the lanes from
   `turn:lanes` (left, through, through-right), also on the one-way roads that have them.
   Shots of a B 279 pocket before and after (the `screenshots` skill).
5. **Done** (`traffic/network.rs`' header has the rules). **Traffic.** Each leg's lane follows the layout (no outward jump at the pocket's
   ends: drivers going through stay in the through lane, which shifts with it). A leg
   with a turn lane has a second path; a driver whose route turns left at the end
   junction takes the turn lane, moving over along the taper. Following counts only cars
   in the same lane (a car waiting in the turn lane doesn't hold up the through traffic).
   Tests: through drivers stay in the through lane, left-turners use the turn lane, no
   kinks in the paths (the existing traffic tests stay green).
6. **Notes**: the layout's rules and the tags into the notes (`markings.rs`' header,
   `traffic/network.rs`, the bake's section in the README only if a command changes);
   open items into the backlog; this plan deleted.

## What steps 1–2 found (for steps 3–5)

- Retag added 424 tags: `lanes:forward`/`backward` on 70 two-way ways, `turn:lanes:*` on
  34 forward and 30 backward lists, plain `turn:lanes` on 17 one-way motorway ways,
  `change:lanes` on 81 (77 of them two-way roads with `lanes=2` and `no|no`: a solid
  centre line, read as one lane each way with change `no`).
- The data's values: turns `left`, `through`, `right`, `slight_right`, `merge_to_left`,
  `none`; changes `yes`, `no`, `not_left`, `not_right`. Pockets are on either side:
  about as many `lanes:backward=2` as `lanes:forward=2`, and the pocket side's turns
  are `left|through`, `left|through;right` or, on some, `through|right` (a right-turn
  lane, the 2-lane side's right one).
- How pockets lie (36 primary-road pockets on Gerach, `Road::runs_into`):
  the pocket way is full width (9.5 m) along its whole length; one end is the junction
  node (several roads, so no neighbour). At its other end, in half of them, the 2-lane
  road before it widens into it over its last 24 m (shorter when that road is short:
  half its length, down to ~5 m) — the widening lies entirely **before** the pocket way,
  on the neighbour. The others start at a node where another road or a path also ends
  (no neighbour, no taper: the width steps out), behind a bridge (a neighbour but no
  taper), or behind another 3-lane way: chained pockets (the same pocket split in two
  ways) and back-to-back pockets between two junctions, where the centre lane switches
  from one way's turn lane to the other's in the middle (e.g. two 87 m ways at
  (3076, 3643)–(3117, 3719)), with no taper between them.

## Assumptions

- Gerach only (the repo's one map); other maps get the tags if their own retag runs.
- Traffic doesn't wait for oncoming cars before turning left today; that stays out of
  scope (backlog), as do hatched islands, which the data doesn't have.
- The players' AI drivers in events follow their own racing lines and don't change.

## What step 3 found (for steps 4–5)

- `lanes::Layouts::new(&terrain)` (a few ms), `get(r)`: per road a `Layout` with a fixed
  lane list (`lanes`, across from the left edge as seen along the points; `driving(way)`
  gives one direction's in driving order), `section(road, along)` (every lane's width,
  `open` and middle; every line's offset, kind and style), `pieces()` (stretches where
  the same lanes are open), `centre()`, `to_junction(way, along)` (through the roads
  running on, `beyond`).
- A lane that opens has width 0 before it: traffic should treat a lane with `open` 0 as
  not there, and drivers moving into a turn lane do so where it's open (on the taper road
  for half of the pockets: its lane is `borrowed`, the same lane as the pocket's).
- Pockets that open at a junction node or at a joint without a taper open inside the
  pocket way over `OPEN` (25 m), back-to-back pockets over `SWING` (15 m) each side;
  short pocket ways carry the opening on into the way beyond (`carry`). Where a pocket way
  starts at a junction node but the road straight on across it already has the lane
  (pockets split at a path's node), nothing opens (`straight_on`).
- Lines across those node joints aren't tested (only `runs_into` joints are).

## What step 5 found (for step 6)

- Network edges never span roads (every road end is a node), so each edge is part of one
  road (`Edge::road`, `along`). Only two-way roads with a layout of more than a lane a
  way or a borrowed lane get layout lanes; one-way roads keep the old single lane each
  way (traffic ignores one-way altogether: backlog).
- Following the layout's middle exactly made through drivers brake from 80 to 50 km/h
  at every taper (a 1.4 m shift over 24 m is an S-bend of ~70 m radius; the old jump at
  the pocket's end cost about as much). The through lanes are averaged over 30 m either
  way (`SMOOTH`), along joints into neighbouring roads too, so they run on across width
  steps; drivers stay 0.4 m inside the lines and don't brake.
- Turners move over as the turn lane opens (over the taper, 24 m): a sharper move than
  the through lane's, but they're braking for the turn by then anyway.
- Following needed no lane ids: the leader search already counts only what reaches into
  the driver's own path, and the lanes are a lane width apart.
- Players build the same `Network` (join and event spots on through lanes); nothing is
  sent, no `PROTOCOL` change.
- Tests: `through_drivers_keep_to_the_through_lane_in_a_pocket`,
  `left_turners_take_the_turn_lane`, `a_car_waiting_to_turn_holds_up_only_the_turners`
  (`traffic.rs`), `lanes_run_on_across_joints_by_turn_lanes` (`network.rs`).

## Open for the user

- Through lanes by turn pockets follow the lane layout averaged over 30 m either way
  (not its exact middle), so drivers don't brake for the taper's shift; they're up to
  0.35 m off the middle at the taper's ends.

- The 77 two-way roads tagged `lanes=2` with `change:lanes=no|no` now have a solid centre
  line all along (as tagged; before: dashed). Where a line has a lane on one side that
  may not cross it and one that may, it's painted solid (no one-sided line).
- Turn arrows are painted on every lane with `turn:lanes`, also on one-way motorway ways
  near their end (German motorways rarely have arrows); easy to leave out by class.
- Main roads' lines still run through junctions with less important roads, except where
  a turn lane ends there (then they stop short, as at a road as important).
