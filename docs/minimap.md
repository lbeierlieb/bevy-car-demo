# The minimap: directions still to build

A small map in the bottom left corner while driving, asked for by the user's friends: where am I,
how do I get there. On by default.

What it is (user's decisions): the direction of travel up (the setting can switch to north up), our
car an arrow a little below the middle, more of the road ahead shown; the zoom follows the speed
slowly, some 200 m ahead in a village and 800 m on the motorway. It shows what the map (M) shows (the
ground, roads, houses when close in, shops, events, a race's route, the other players), without
labels, from the same lists, so whatever hides something there hides it here. The chat stands above
it while it's shown. Hidden while the map, a menu or a shop's scene is open.

The steps (1 and 2 are built: `src/map/minimap.rs`, the notes in `src/menu/CLAUDE.md`):

1. **The minimap**: drawn from the map's layers, with a grid of what is near each place, so a frame
   costs the same few tenths of a millisecond at most wherever one is (target: under 0.2 ms with egui's
   tessellation); the settings (off, turning, north up; its size) on the Display screen.
2. **Arrows at its edge**: what matters but is out of its view (a race's next gate, whom an event's bar
   points at) as a small arrow at the edge, pointing there. No shops: nothing lets a player choose one.
3. **Directions**: a click on the map (M) sets a destination; both maps draw the way there along the
   roads, worked out again after a wrong turn. The destination is one more of step 2's arrows
   (`MapTargets`), the way one more line of both maps (`MapLines`), each under a key of its own.

Built, what's worth knowing moves to `src/menu/CLAUDE.md` and this file goes.
