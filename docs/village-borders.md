# Plan: the villages' borders, front gardens, drives and farmyards from the aerial data

While built; afterwards what's worth knowing moves into `src/editor/CLAUDE.md` ("Plots",
"Front gardens", "The open country"), the bake modules' headers and the backlog, and this
plan goes.

Today `surfaces.rs` reads the villages' ground (asphalt, pavers, gravel, lawn, soil at
half a metre) from the photo at the end of the bake, after the plots, their borders, the
front gardens and the drives, which are rules and hashes alone. The user approved:

1. **The photo's classes before the plots.** `surfaces.rs` is split: `surfaces::seen`
   (the roofs' lean, what hides the ground, the classes from the photo, cleaned) runs
   before `plots::plots` on every chunk with a house near (the crowns and hedges come
   from the canopy, loaded before); `surfaces::layers` at the end only takes the seen
   classes on village land and adds the rules (unseen cells, farms' gravel, drives'
   kinds). `Seen::at(p)` answers a point's class (or none: unseen, hidden, a road, a
   house). Deterministic, per chunk; bake time about as before.
2. **Side and rear borders check the ground along them** (`plots.rs`, after the borders
   are one per shared edge): per piece of about 3 m, strips either side: the same hard
   ground both sides (pavers, gravel, asphalt, a soil yard) → the piece goes (one yard);
   lawn one side, hard the other, their edge near and about parallel → the piece moves
   onto the edge (the border may come out a little crooked); lawn both sides or unseen →
   as now. Moved points keep every rule (`OFF_ROAD`, `OFF_EDGE`, `ROOM`, `CORNER_ROOM`,
   mapped barriers, drives, water); stubs under `SHORTEST` go; `one_border` and
   `attached` run after as now. Towards fields and roads unchanged.
3. **Front gardens follow the photo** (`gardens.rs`, `plots.rs`): a front seen hard is
   no lawn and has no front fence there; the fence stands only along stretches seen as
   lawn by the road (unseen stretches as their seen neighbours, a front unseen
   throughout as now). Drives: after a garage facing the road, a strip seen hard from
   the road's edge into the plot is the drive (its kind by what's seen: asphalt
   concrete, else pavers); where none is seen, today's rule. The path to the door stays.
4. **Farmyards from the photo** (`plots.rs`): a hard yard of `FARMYARD` m² at least
   that touches `FARMYARD_BUILDINGS` buildings is one farmyard: the plots of its
   buildings are farms (no borders, no drive, no front fence, the gravel rule); borders
   of neighbours crossing it go by rule 2.
5. **Walls and panel fences from the surface model**: the survey's narrow raised lines
   (`canopy.rs`' hedges) that aren't green in the colour infrared (NDVI read along the
   line at its top, laid along the roofs' lean) are walls or panel fences of their
   measured height; they replace the generated borders there (`country::yield_to`), the
   map's barriers still win. Watch for building edges, cars, eaves and roofs the map
   lacks (the canopy masks houses and planes).

Checks: `BAKE_SURFACES` windows draw the borders before (rules) and after over the photo
(Gerach, Baunach, a farm village, Rattelsdorf); counts in the bake's log (borders
dropped, moved, kept; front fences dropped; drives from the photo and by rule;
farmyards; walls and fences from the survey); Gerach re-baked; shots before and after;
all tests (`no_two_fences_run_alongside_each_other`, fences off roads, bots and events).
