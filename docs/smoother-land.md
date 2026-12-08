# Smoother land near roads

The user drives off the road's edge, onto verges and the slopes beside roads, and finds
the land bumpy and sometimes gets stuck on it.

**Where it comes from:**
- **The land:** flat-shaded triangles on a 2 m grid (8 m in chunks far from roads and
  buildings: `STEP_EMPTY` in `tools/bake/src/main.rs`).
  - The physics drives on exactly those planes (`Terrain::land`, `Terrain::triangle` in
    `src/terrain.rs`), so every edge is a crease.
  - Every quad is split along the same a–d diagonal. Driving at about 45° to the grid,
    across the other diagonal, crosses creases that alternate up and down: bumpy.
  - Where the slope changes over a few metres, one crease takes all of it, and the
    body sits on it with the wheels hanging.
- **The bake's filter:** the lidar is only box-filtered over 3×3 m (`height_at` in
  `bake`, `tools/bake/src/main.rs`) before the roads are fitted (cut and fill) and the
  ground beside them is cut to their edges (`src/terrain/cut.rs`).

## User's decisions

- Far from roads it matters little. Near roads, i.e. on the verges, embankments and
  slopes beside roads, the land should be smoother.
- **Now:** the cheap part only.
  1. a measurement
  2. a better diagonal per quad
  3. smoother lidar near roads
- **Not now:** a 1 m grid near roads. It would need the game's full-detail `heights`
  array stored per chunk (memory, the web build). Whether to do it is decided after the
  user has driven the result. Note it in `docs/backlog.md` when done.

## Assumptions (not the user's)

- Roads keep their own heights and profiles. Only the land and its cut edges change.
- Chunks at 8 m (`STEP_EMPTY`) keep their fixed diagonal. `on_coarse_grid` fills their
  full-detail heights flat within the coarse triangles, and a full-detail quad split
  the other way would cut across a coarse crease. The new rule applies to full-detail
  chunks only.
- The map file format stays unchanged if the diagonal can be decided from the decoded
  heights alone. If a stored bit per quad works clearly better, a format change (and a
  terrain version bump) is fine. Say why in the report.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

### 1. Measure

An `#[ignore]`d test in the game's terrain tests that reads `Terrain::baked` and prints
a table of creases. A crease is the angle between the normals of the two triangles
sharing an interior edge, measured on the surface the physics sees (`Terrain::sample`
near roads where the ground is cut, `land` elsewhere, as fits).

- Split the counts by:
  - full-detail chunks within about 20 m of a road's edge for cars
  - other full-detail chunks
  - 8 m chunks
- Report the counts over 5°, 10°, 15° and 20°, per km² or per km of road.
- Also report the worst breakover over a car's wheelbase (≈2.5 m): the largest change
  in slope between consecutive 1.25 m halves, sampled along lines at 0°, 45° and 90°
  to the grid near roads. That is closest to "getting stuck".
- Keep the numbers before and after each step for the report and the notes.

### 2. A better diagonal

- **Rule:** decide per full-detail quad which diagonal to split along, from heights
  alone. Suggested: estimate the quad's centre height from its 4×4 neighbourhood
  (e.g. Catmull-Rom), and split along the diagonal whose midpoint is nearer to it, so
  ridges and valleys run along the triangle edges instead of across them. Something
  simpler or better that the measurement favours is fine.
- **Where it applies:** every place that knows the split must use one shared function
  of the four (or sixteen) heights, so the physics sees exactly what is drawn:
  - `Terrain::triangle`
  - the height lookup beside it (around `src/terrain.rs:1480`, "split along its a-d
    diagonal")
  - the chunk meshes
  - `on_coarse_grid` (coarse chunks stay a–d, see the assumptions)
  - `src/terrain/cut.rs` (it cuts cells along their diagonals)
  - `src/terrain/water.rs` (its own triangle at `t`, "split along its low-to-high
    diagonal")
  - anything else found by grepping for the split
- **The bake:** if the bake relies on the triangles anywhere (fitting, water levels,
  checks), it must decide the same way from the same quantized heights the game
  decodes (centimetres, `u16` above the chunk's lowest point), or the two disagree by
  rounding.
- **Tests:** `every_chunk_is_cut` and the tests that compare the drawn surface with the
  physics' must pass. Add a test that a ridge along either diagonal comes out as an
  edge, not a zigzag.
- Measure again.

### 3. Smoother lidar near roads

- **Filter:** within about 25 m of roads for cars, fading back to today's 3×3 m box
  further out, filter the lidar more softly. Suggested: a Gaussian with σ ≈ 1.5–2 m,
  tuned by the measurement.
  - It goes before the roads are fitted, so embankments, cuts and ditches the bake
    makes stay as they are.
  - Real ditches beside roads should keep their shape: don't flatten more than the
    measurement shows is needed.
- **Optional:** a gentle crease limiter after the fitting, on full-detail land vertices
  near roads that the road fitting didn't set. Only if the filter alone leaves sharp
  creases.
- **Re-bake Gerach** (README, "The map and baking it": `../../map/gerach.osm 50.0118569
  10.8455963 9600x8448 ../../assets/gerach.terrain`) and commit the terrain file.
- **Tests that may shift:** with the land changed, tests that stand on it (the
  `events::ai` laps, seeded traffic, spots near the ground) may shift. Re-check them.
  Fix a test only where its expectation was tied to the old heights, never by loosening
  what it guards.
- Measure again.

### 4. Look and notes

- **Screenshots:** take one or two of a verge or roadside slope, before and after
  (`screenshots` skill; one shot at a time, in the scratchpad).
- **Notes:**
  - Put the rule (diagonal, filter, their numbers) in the terrain section of
    `src/editor/CLAUDE.md`, and the measured numbers in its `NOTES-reference.md`.
  - Add the 1 m grid near roads to `docs/backlog.md`.
  - Delete this plan.

## Constraints

- One build, test run or shot at a time (memory). Follow `/repo/CLAUDE.md`.
- Commit messages end with:

  ```
  Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_0133eJrCGAuYNtwhgNmsB13Z
  ```

## Done so far

- **Step 1:** the ignored `terrain::tests::land_creases` (about 20 s, `-- --ignored
  --nocapture`). "Near roads" is per cell (full-detail cells whose middle is within
  20 m of a road for cars' edge), not per chunk; cells within 1.5 m of any road's edge
  are left out. Breakovers use `land`, along 0°, 45° (along the a–d diagonals), 90° and
  135° (across them). The max is always ~90° (walls, cut edges): read p99.9/p99.99.
- **Step 2:** `split_bc` (4 × 4 heights, Catmull-Rom middle; b–c when its middle is
  nearer) decides; `Terrain::splits_bc(ix, iz)` reads a bit per cell computed once in
  `parse` (`quad_splits`; coarse chunks stay a–d). The shared helpers `cell_triangles`
  and `on_cell_triangles` are used by `Terrain::triangle`, `drawn_land`, `ground_mesh`,
  `on_coarse_grid` (a–d), `cut.rs` (untouched cells and the touched cells' diagonal
  constraint) and `water.rs` (`on_cell` for lake levels and shore distances, the lake
  cells' and the finer cells' triangles). The file format is unchanged; the bake
  doesn't depend on the split (its `Grid::at` only samples its own grids, a–d).
  - Found: the bake's `Grid::at` (`tools/bake/src/water.rs`) interpolates wrongly (it
    gives a + d − b at the far corner); the game's old `on_cell` had the same formula
    and now uses `on_cell_triangles`. Fixing the bake's changes the bake: do it with
    step 3's re-bake if wanted.
  - The Grubenholz-Schleife AI test counted the end of a run onto the grass that began
    at its hairpin as off the road; such a run now counts as at the hairpin until the
    car is back on the road.
- Numbers (creases per km²; breakover share of samples over 5° / 10°, and p99.99):

  | | km² | >5° | >10° | >15° | >20° |
  |---|---|---|---|---|---|
  | near roads, before | 18.5 | 78578 | 27766 | 11150 | 4616 |
  | near roads, step 2 | 18.5 | 56896 | 17136 | 6034 | 2257 |
  | farther, before | 41.7 | 35046 | 11316 | 4512 | 1922 |
  | farther, step 2 | 41.7 | 24424 | 6672 | 2350 | 940 |
  | coarse, before / step 2 | 16.8 | 8268 / 8294 | 3005 / 3019 | 1593 / 1604 | 749 / 756 |

  | breakover | 0° | 45° | 90° | 135° |
  |---|---|---|---|---|
  | before | 5.61 / 1.50 %, 36.4° | 4.85 / 1.21 %, 33.0° | 5.61 / 1.45 %, 35.4° | 7.14 / 1.81 %, 43.8° |
  | step 2 | 5.49 / 1.39 %, 35.2° | 5.58 / 1.37 %, 34.8° | 5.48 / 1.34 %, 33.9° | 5.31 / 1.26 %, 32.6° |

  The simpler rule "b–c when |b − c| < |a − d|" (along the contour) was measured too and
  is worse: near roads 65120 / 20482 / 7557 / 2960 creases, breakovers 5.5–5.7 % over 5°.
