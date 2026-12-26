# Notes: Railway

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/rail/`; keep it up to date.

## Railway

User's decisions: the railway Ebern–Bamberg on the map, its rails baked on the line;
level crossings without barriers, the rails flush with the road.

- **In the map file**: the line is OSM's train route (`type=route`, `route=train`,
  relation 2204601, Ebern to Bamberg) with its tracks on the map's chunks, added by
  `bake route` ("The bake's commands" in `src/editor/NOTES-reference.md`). Only that
  line's tracks are in the map file (the main lines
  through Breitengüßbach are not; to confirm, the backlog).
- **The bake** (`tools/bake/src/rails.rs`, its header has the rules): every
  `railway=rail` way not in a tunnel is a road of its own kind (`RoadKind::Ballast`,
  the bed, `rails::BED` wide; road flag 2, a path: `Road::rail`, never `for_cars`), so
  profile, cut and fill, the ground's cut and bridges are the roads' (a rail's bridge
  is always a bridge, with piers as a foot bridge's). A road outranks it where they
  overlap, so a level crossing is the road's surface. Each train route's member tracks
  are chained into a `terrain::RailLine` (points, the bed's heights, stops as distances
  along) for the trains.
- **The track** (`track.rs`): sleepers and two rails drawn on each bed's centreline on
  the ground as drawn (`Terrain::ground` from above: a bridge's deck, a road over it),
  in the scenery's objects mesh by chunk. Inside a road for cars
  (`Terrain::on_road_for_cars`) the rails lie flush and no sleepers show. Only drawn:
  the bed drives as gravel, the rails are no bump.
- **The train** (`mod.rs`; user's decisions: back and forth on the line by the server's
  game clock, so everyone sees it in the same place; a made-up regional railcar in a
  made-up livery, `tools/models/train.py`): one per line, its place a pure function of
  the clock (`Timetable::pose`: out with a stand at every stop, `DWELL` s, a wait at
  the far end, back the same way; a whole number of rounds a game day, so midnight is
  no jump; a day too short for one round runs it faster). Real seconds count, not game
  ones: it goes `SPEED` however fast the clock runs. `Railway` (a resource on the
  server and in the game, from the map) has the timetables; `Railway::trains` places
  the trains at a time on the server's clock (`Train::body`: on the rails between its
  bogies). Keep `Timetable` to plain arithmetic: the server and every game must agree.
- **Nothing is sent but the clock**: `ToClient::Clock`'s `Reading` carries the server's
  time it was read at, so the game has the clock on the server's timeline
  (`Connection::server_clock`, `GameClock::read_off`) and places the train at the
  server's time of our car's step (`show::now_on_server`, as the remote cars), drawn
  `car::Ahead` past it as they are. What it
  looks like comes with the clock (`ToClient::Train`, `TrainLooks`: the model's
  fingerprint, asked for as any model, and its paint); the server has the model
  (`catalogue/models.rs`' `TRAINS`). `show.rs` draws it once the model has come.
- **Solid** (user's decision): an immovable moving box (`Train::hull`, its body with
  `MASS` and its velocity, never pushed), met by players' and AI drivers' cars alike in
  every realm: the server's `step_shadows` pushes each solid car off the trains at the
  step's end time with the traffic; the game pushes our car off them at the server's
  time of our step (`client::trains_at`, in `push_off_remote_cars` and `reconcile`), a
  step's length as the server (not the paced fixed step). Ghosts pass. Traffic doesn't
  meet it (it waits for it, see below). Nothing of it goes into the drafting wakes.
- **Heard** as a rumble: the ambience's traffic hum, from the train where it's louder
  than the roads (`TRAIN` in `audio/ambience.rs`); no horn (the backlog).
- **Traffic waits** at closed level crossings: see "Level crossings" in
  `src/traffic/CLAUDE.md`.
- `Terrain::level_crossings`: where roads for cars on the ground cross a line within
  a metre and a half of its height (bridges over it and under it aren't). Only traffic
  (the server's) uses them: a streamed map's `Railway` has those of the road grid here
  (`keep_railway` finds those of the segments a group came or went near again,
  `Terrain::segment_crossings`, `gather_crossings`:
  `level_crossings_follow_the_groups_as_found_all_at_once`), its trains run on the
  layer's lines anywhere.
- Tests: `a_car_driven_into_the_train_stops_at_it` (standing, passing, up to 60 m/s:
  never through it), `a_car_driven_into_the_train_stops_here_and_on_the_server` (no
  correction), `rails_lie_along_the_line_to_ebern`, `the_train_runs_there_and_back_by_the_clock`,
  `the_trains_model_reads_and_fits_its_box`, the train in
  `a_joining_player_is_told_the_servers_time_of_day`.
- Shots: `TRAINCAM="side,height,ahead"` looks at the train.
