# Plan: narrow roads and one-way roads for traffic

Being built; once done, what's worth knowing moves into the notes ("Traffic" in
`src/physics/CLAUDE.md`, its reference's "Traffic: details", the headers of
`src/traffic/network.rs` and `src/traffic.rs`), open items into `docs/backlog.md`, and
this file is deleted.

## Why

- Roads tagged `lanes=1` bake 3.5 m wide (`tools/bake/src/main.rs`: lanes × 3 + 0.5), under
  traffic's `MIN_WIDTH` (4 m, `src/traffic/network.rs`), so they aren't in the network.
  Two-way ones are pinch points on through roads: Baunach's central bridge (Bahnhofstraße,
  BA 39, OSM ways 155425413, 24991310, 24991311: 60 m), Itzgrundstraße in Daschendorf
  (48407367, 53 m), Historische Leucherhofbrücke (19616220, 91 m), Talstraße BA 37
  (264057335, 311358577: 53 m), Sankt-Anna-Straße BA 37 (311270548, 32 m), a loop on
  Röderweg (1547189155, 1567836817: 2 × 13 m), and an unclassified lane of 1.35 km
  (585837362). Traffic reaching them turns round at the "dead end".
- All 21 motorway slip roads and 7 other slip roads (`*_link`, `lanes=1`, one-way) are left
  out the same way, and the map's only roundabout (416260068, Ebing Bahnhof, tertiary,
  `lanes=1`, radius ~11 m, its points counter-clockwise; arms: BA 32 from the NE and the
  NW, a track to the SW).
- Traffic ignores `oneway` everywhere: a lane each way on one-way roads, motorway
  carriageways included (they meet the rest only at the map's edge, so traffic turns round
  there and drives back on the same carriageway).

## Found in step 1 (the baked map is smaller than `map/gerach.osm`)

- The roundabout lies outside the baked map (139 m beyond its last road): nothing to do
  for it; `junction` isn't kept (no retag needed).
- Of the 1.35 km lane only 246 m are on the map: over `LONG`, so it stays out as decided.
- On the map: 11 motorway slip roads and 4 primary ones (not 21 and 7).
- Motorway carriageways bake `oneway` 0: step 4 must find out why and make
  `highway=motorway` one-way (implied in OSM) in the bake, or nothing changes there.
- The Röderweg loop and some slip-road stretches have junctions inside: a narrow part
  ends at a junction.
- Test: `traffic::network::tests::narrow_roads_and_the_dead_ends_they_leave`
  (`PINCHES_ARE_DEAD_ENDS` flips in step 2).

## Found in step 2

- One-way single-lane roads (the slip roads) stay out of the network until step 4:
  driven both ways, two drivers meeting on a ramp of up to 420 m stop head-on (7 m apart,
  middle to middle) and stay, which step 3's waiting (two-way stretches only) wouldn't
  fix. Step 4 lets them in (`single_lane` in `network.rs` drops `oneway != 0`).
- Single-lane edges: `Edge::single`; no spawns (`Spawner`) or join spots on them. Wider
  roads' through lanes run into the middle over `MERGE` (50 m, smoothstep) at joints
  (`smoothed`'s `narrow_ahead`/`narrow_behind`); across a junction the path's corner
  joins them. On Gerach 12 single-lane edges, 323 m; the Baunach chain is 3 edges
  between joints of two. The 2.4 m waiting line of step 3 lies within the merge.
- Tests: `traffic::tests::a_driver_crosses_the_baunach_bridge` (its route helper
  `the_baunach_bridge`, legs before/after ≥ 100 m, for step 3's tests).

## Found in step 3

- `Narrows` (`network.rs`, in `Network::narrows`): 9 narrow parts on Gerach, 21 waiting
  lines. Two ends had their merge cut short by a junction (the Baunach bridge's west end:
  a 28 m leg, lanes 1.3–1.9 m apart there; part 2's 16 m leg: 0.76 m, where one coming
  out would stop for the one waiting, a standoff): their lines are on the legs into that
  junction, 5 m before it, instead of "as far back as the leg allows". The 92 m bridge's
  wider road has lanes 2.2 m apart at most: lines where they're widest (~46 m before).
- Decisions in `traffic.rs`' `admit` (before the drivers each step), the stop in `drive`
  as an IDM leader standing at the line; arrival = the time held. Saturated, the sides
  alternate car by car (~15 s a car at the Baunach bridge, the line being 33 m back).
- Two cars passing at a crawl in a sharp junction corner may touch (east of the Baunach
  bridge, edges 65/1593): the tests take drivers off 3 s after they're out.
- Step 4 (one-way roads): `Narrows` takes only `Edge::single` edges, which are two-way;
  one-way single-lane roads need no waiting (one direction only) and must not become
  narrow parts. `Narrows::entry` and `waiting_lines` use `Network::next`: if it drops
  illegal legs, lines on legs into a narrow part against a one-way road go with them
  (fine). Spawn exclusion near narrow ends is in `Spawner::new`.
- Tests: `network::tests::narrow_parts_have_waiting_lines`; in `traffic.rs`
  `two_drivers_take_turns_at_the_baunach_bridge`, `a_convoy_follows_in_at_the_baunach_bridge`,
  `the_sides_take_turns_at_the_baunach_bridge`,
  `a_players_car_on_the_baunach_bridge_holds_traffic_at_the_line`,
  `nobody_waits_for_good_at_the_baunach_bridge` (helper `cross`).

## Found in step 4

- The bake already made motorways one-way (`roads::Facts::of`: `highway=motorway*`
  without `oneway` is one way; Gerach's carriageways are tagged `oneway=yes` anyway):
  step 1's "oneway 0" roads were `motorway_link`s tagged `oneway=no` (the two-way links
  between the ramps and the B road). No bake change, no re-bake. A fresh bake of the
  current code differs from `assets/gerach.terrain` in the open country (1002 fences,
  54 more plants): left alone, not this step's.
- The map doesn't keep `_link`: slip lanes are one-way single-lane edges (on Gerach all
  of those are links). 6 turns dropped (notes' reference, "One-way roads").
- Step 5 (R): `Network::legal` says a leg's legal way; a one-way road's lane is both ways'
  through lane of the legal way (`Edge::oneway`, `Road::oneway`: 1 along the
  points, -1 against). Two one-way dead ends at the map's edge: a car put near one drives
  off the map's road end.

## Found in step 5

- R: `Terrain::drive_spot_along` (so `drive_spot`: the rescue, `Shadow::recover`'s
  put-back, the test drivers' aim) faces a one-way road's legal way, in its through lane
  by `lanes::oneway_through` (the road's own lanes sharing its width equally; no lanes
  opening or borrowed, unlike the network's `RoadLanes`). Terrain still doesn't use the
  network. A 3-lane carriageway with an exit lane at the right (`lanes` 3, the right
  one turn-only) gets the middle lane, as traffic does.
- Also made legal: `road_spawns` and `paved_road_near` (so `shops::kerb`: garage exits,
  the special rescue to a shop, event markers without a network). Join and event spots
  (`online::lane_spots`) were already legal (`Network::legal`).
- Test: `heli::rescue::tests::a_rescue_on_a_one_way_road_faces_the_legal_way` (12
  carriageways, 4 one-lane one-way roads on Gerach, 16 seeds each, facing both ways).

## Decisions (user's)

- Single-lane two-way stretches join the network with one shared lane on the centreline;
  traffic waits before one while someone comes the other way inside, else goes.
- No direction has priority at a narrow part: first come, first served; the two sides
  take turns in groups (once someone waits at the far end, no more go in from this end).
- Traffic doesn't hold back for players: a player driving into a narrow part with traffic
  in it meets it head-on (traffic stops as for any leader). Players' (and AI racers') cars
  inside a narrow part do count as occupying it for traffic about to enter.
- Single-lane stretches longer than 200 m stay out of the network (only the 1.35 km lane).
- One-way roads are driven one way only (motorway carriageways, slip roads, one-way
  streets, the roundabout: `junction=roundabout` implies one-way in its points' order).
- On a one-way road traffic drives in the right-hand lane (the layout's through lane), or
  the middle if it has one lane.
- Where a one-way slip lane leads from road A into road B, the right turn from A into B at
  the main junction nearby is dropped, so right-turners take the slip lane (Reckendorf:
  203963634, 203963635; Laimbach: 221218363; B 4/BA 32: 203323970; motorway ramps alike).
  Left turns and straight on there stay.
- No give-way at the roundabout's entries (left out; into the backlog).
- Where a one-way road ends at the map's edge, drivers drive to the end and are removed
  there; no turning round on one-way roads. New drivers face the legal way.
- Turn lanes on one-way approaches (`turn:lanes` there) only if nearly free with the
  one-way work; else they stay in the backlog.
- Speeds unchanged (motorway carriageways 100 by width, slip roads 60 by width).
- R (rescue) on a one-way road faces the legal way.

## Steps

Each step: `bash tools/dev/check.sh` green, one commit (message ending with the
Co-Authored-By and Claude-Session lines), notes touched where the step changes what they
say. Subagents run one after another, in `/repo`, never in parallel.

1. **Find and pin.** A test over Gerach (`Terrain::baked`, the `Network`) listing (a)
   network dead ends where a road for cars (not service/track) goes on from the same
   point, and (b) every single-lane stretch (chain of car roads under `MIN_WIDTH` of class
   residential and up, through joints of two) with its length and whether it's one-way.
   Assert the Baunach bridge and Itzgrundstraße show up as dead ends now (the test is
   changed by step 2 to assert they don't). Before screenshots (screenshots skill): the
   Baunach bridge with traffic, Daschendorf, a motorway slip road, the roundabout. Plain
   `cargo test` printing is fine; keep the test cheap.
2. **Single-lane roads join the network.** Car roads of class residential and up (not
   service, track) narrower than `MIN_WIDTH` get edges with one lane on the centreline,
   both ways' `Lane` the same line (reversed). Two-way single-lane stretches longer than
   `LONG` 200 m stay out. The wider roads' lanes run into the middle smoothly at the joints
   (as `SMOOTH` does at tapers; extend `smoothed`'s reach to these joints). Speed limits
   as for any edge. `lanes.rs` already lays such roads out as one lane both ways
   (`Way::Both`); markings unchanged. The join and event spots (`online::lane_spots`)
   stay on roads of two lanes or more. Tests: the pinch points are no dead ends any more;
   a driver crosses the Baunach bridge. One-way single-lane roads (slip roads, the
   roundabout) join here too but are still driven both ways until step 4; if that makes a
   test flaky, leave one-way single-lane roads out until step 4 and say so.
3. **Wait or go at narrow parts.** `Narrows` built with the network: each two-way
   single-lane stretch (maximal chain through joints of two edges; a junction inside ends
   it), its edges, and a waiting line at each end where it meets a wider road: where the
   two ways' lanes are still at least 2.4 m apart (centre to centre), at least 5 m before
   the narrow part. A driver whose planned path enters a narrow part decides at the
   waiting line (stopping there with the IDM's stop as for a leader standing at the line):
   go if no car is inside going the other way (traffic drivers by their path; players' and
   AI racers' cars by being inside the narrow part's lane box, whatever their heading) and
   nobody waits at the other end since before this driver arrived; drivers going the same
   way follow each other in. Ties: the earlier arrival, then the lower id. Server-side
   state only (no message change, no `PROTOCOL` bump; if anything new lands in a
   `snapshot!` list or a message, say so). Tests: two drivers from both ends (one waits,
   the other passes, then the first goes), a convoy following in, taking turns, a player's
   car inside holding traffic at the line, nobody waits forever (a run of a few minutes
   at the Baunach bridge with several drivers: every driver gets through).
4. **One-way roads one way only.** Find why motorway carriageways bake `oneway` 0 and
   make the bake treat `highway=motorway` as one-way unless tagged otherwise (OSM's
   implication); re-bake `assets/gerach.terrain`. (The roundabout is off the map: skip
   it.)
   The network gives only the legal leg on one-way roads (`Network::next`, spawning,
   U-turns): no U-turn on a one-way road; at a one-way dead end (the map's edge) the
   driver's route ends there and it's removed at the end. Lanes on one-way roads: the
   lane layout's through lane (rightmost not only for turning), or the middle with one
   lane; smoothed at joints as in step 2. Slip lanes: where a one-way `*_link` edge runs
   from road A to road B and A and B also meet at a junction within 150 m, drop the turn
   from A into B at that junction whose side matches the slip lane's (judged by the turn's
   angle, as `signal` judges sides); keep the others. Turn lanes on one-way approaches only
   if nearly free (`RoadLanes::of` skips one-way roads now). Tests: no leg against a
   one-way road; motorway traffic on each carriageway all one way; a driver takes a
   motorway ramp; at Reckendorf no right turn at the main junction, the slip lane taken;
   (no roundabout on the map).
5. **R on one-way roads.** `Terrain::drive_spot_along` (and what calls it) faces the legal
   way on a one-way road, on its right-hand lane. Test.
6. **Notes, backlog, after screenshots.** Move what's worth knowing into the notes; take
   the backlog's one-way item off; add "give way at roundabout entries" and anything left
   open; after screenshots matching step 1's; delete this file.
