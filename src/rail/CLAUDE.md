# Notes: Railway

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when
working in `src/rail/`; keep it up to date.

## Railway

User's decisions: the railway Ebern–Bamberg on the map, its rails baked on the line;
level crossings without barriers, the rails flush with the road.

- **In the map file**: the line is OSM's train route (`type=route`, `route=train`,
  relation 2204601, Ebern to Bamberg) with its tracks on the map's chunks, added by
  `bake route` (README). Only that line's tracks are in the map file (the main lines
  through Breitengüßbach are not; to confirm, the backlog).
- **The bake** (`tools/bake/src/rails.rs`, its header has the rules): every
  `railway=rail` way not in a tunnel is a road of its own kind (`RoadKind::Ballast`,
  the bed, `rails::BED` wide; road flag 2, a path: `Road::rail`, never `for_cars`), so
  profile, cut and fill, the ground's cut and bridges are the roads' (a rail's bridge
  is always a bridge, with piers as a foot bridge's). A road outranks it where they
  overlap, so a level crossing is the road's surface. Each train route's member tracks
  are chained into a `terrain::RailLine` (points, the bed's heights, stops as distances
  along; terrain v34) for the trains.
- **The track** (`track.rs`): sleepers and two rails drawn on each bed's centreline on
  the ground as drawn (`Terrain::ground` from above: a bridge's deck, a road over it),
  in the scenery's objects mesh by chunk. Inside a road for cars
  (`Terrain::on_road_for_cars`) the rails lie flush and no sleepers show. Only drawn:
  the bed drives as gravel, the rails are no bump.
- `Terrain::level_crossings`: where roads for cars on the ground cross a line within
  a metre and a half of its height (bridges over it and under it aren't).
- Test: `rails_lie_along_the_line_to_ebern`.
