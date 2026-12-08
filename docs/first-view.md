# No hitch on a far move

From the backlog: after a far move, `scenery::stream` builds the whole new view in one
frame. Far moves are a race's start, a join, or a shot's `PLACE`. The new view is
108–112 chunks: 0.47–0.55 s in the sandbox, about 0.3 s at startup. So there is a
visible hitch at every race start.

## Assumptions (not the user's)

- **What "fixed" means:** no single frame much over about 50 ms natively after a far
  move. Today it is 300–550 ms.
- **Nothing visible missing:** a few frames with the far distance still filling in is
  fine; holes in the ground under or near the car are not.
  - The ring the camera can see up close (about 150 m, to be measured against the view)
    is built at once, nearest first, as today's first view.
  - The rest is built nearest first over the next frames, with a larger budget while
    the view is still filling (e.g. 12 ms, against `BUILD_BUDGET`'s 4 ms when driving).
- **No threads in this step.** Building meshes on a task pool would also smooth normal
  driving, but the web build is single-threaded, and spawning stays on the main
  thread. Note it in the backlog as a next step if the measurement shows chunk building
  is still the biggest cost.
- **The server isn't affected:** its physics doesn't use the scenery, so a car standing
  on the grid doesn't care what's drawn.
- **Fog and the far view:** fog (`graphics.rs`) already hides the edge. Chunks
  arriving at the far edge over a few frames should look like normal streaming.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Measure:**
   - Log or time the first-view build and the frames after a far move (a shot's `PLACE`
     to the far side of the map, or a test with the scenery plugin if one is cheap).
   - Record the worst frame, how many chunks, and how long until the view is complete.
2. **Spread it:**
   - Replace `first_view`'s "everything at once" with: everything within the near
     ring at once (nearest first), then a filling budget until nothing within the load
     distance is missing, then `BUILD_BUDGET` again.
   - Keep the "at least one chunk a frame" rule.
3. **Check:**
   - Measure again.
   - Take screenshots right after a far move (the race start, `PLACE`) at about the
     frame the move lands and a few frames later: no holes near the car.
4. **Notes:**
   - Put the rule and its numbers where the scenery's streaming is described
     (`scenery.rs` header, and the `visuals` skill or the topic notes that mention
     `BUILD_BUDGET`).
   - Delete the backlog item ("Scenery: a far move …") and this plan.
