# Notes: The catalogue viewer

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/viewer/`; keep it up to date.

An app beside the editors (`src/bin/catalogue.rs`, `editors` feature, native only, no map and
no `CorePlugin`; the user isn't a CAD person and looks at it to judge parts, so it stays
simple). `cargo run --bin catalogue [-- NAME]` opens it (at a part's id, a car, an engine or
`engines`, the table), `--catalogue DIR` on another folder, `--report` prints what fits where as
text without a window. It only reads: nothing's edited in it.

- **Nothing here knows a rule**: what goes where is what the shops' bench says
  (`fits.rs`: `fitting::Bench` at `swaps::shop_of_everything`, then the geometric check as the
  server does it (`geometry::fit`: "goes there, but hits something"), then
  `items::engine_lacks` and `items::driveline` for "goes on, but"), engines in cars are `swaps::swapped_if`
  with that check, which `fitting::tests::every_swap_drives` tests without it (`swapped`). A new refusal in the shops shows by itself.
  Each engine's places are tried in a trim that has it; a car's leave the engine's own out. A
  swap is only checked to run and be connected, not driven (the test does that).
- **All of it is worked out once a load** on threads (`fits::all`, a few seconds), never in a
  frame; `Fits::tried` finds a part's tries. The reading thread (`library::watch`) looks at the
  files' times, reads them as the server does (`catalogue::open`, the same way as
  `catalogue::load`), and tells the app by `News`. A mistake is only told: `Viewer::library`
  keeps the last good one. Pages are ids, so they outlive a load. The body models and engine
  maps are compiled in: a change of those needs a build.
- **Pictures are the game's own drawing** (`subject.rs` says which, `stage.rs` draws them): cars
  by `visuals` from their `Looks`, panels as pieces of the car's model (`Model::panel_mesh`),
  wheels by `visuals::wheel_alone` (their figures by `owned::facts`, as the shops and trunks),
  calipers and discs by `rims`, springs and dampers by `springs`, exhaust parts by
  `mechanicals::exhaust_alone`, engines by `mechanicals::engine_alone`,
  gearboxes, clutches, axle drives, shafts and engine mounts by the solids they're drawn of (`Subject::Drive`). What the game has no
  drawing of is shown by the room it takes if it has a geometry (`Subject::Room`), else says so
  (`subject::undrawn`): no stand-ins. When a kind gets a drawing, change its line there.
- **Figures** are read from the file's text (`figures.rs`), with the comment beside each; a unit
  the files don't say is in `figures::unit` (a new kind's go there).
- egui is on a camera of its own; the 3D camera's viewport is the space between the panels
  (`Stage::rect`).
- **Geometry** (`src/geometry/CLAUDE.md`): a part's page has a section with its points and the room
  it takes, a trim's a "Bay" tab, a cell of the table "Show it in the bay" (`Subject::Bay`: the
  body's walls blue, the parts' room yellow, what hits something red). Straight there:
  `catalogue -- vireo.1-6/bay`, `catalogue -- k24/tessel`.
- Screenshots: `BIN=catalogue` ("Editors" in the `screenshots` skill).
