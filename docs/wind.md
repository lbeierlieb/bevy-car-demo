# Trees in the wind (plan, being built)

1. Trees (forest, scrub, the bake's plants) in a per-chunk `trees` mesh of their own,
   split off `objects`; each vertex carries its height on the tree (0 trunk foot, 1 crown
   top), a phase per tree and how far it sways (by kind). Hedges, houses, fences don't
   move.
2. A sway material (`ExtendedMaterial<StandardMaterial, Sway>`) with a vertex shader, in
   the prepass and shadow pass too: bent downwind by height², a shake on top, crown tops
   up to ~0.25 m in a full gust; trunk feet never move.
3. One `wind::Wind` (from the west-south-west, a gust walk over seconds), uploaded to
   the material each frame; the ambience reads the same gust. Local, nothing sent.
4. Graphics setting "Trees in the wind" on/off (on by default everywhere).
5. Tests: the split keeps every triangle, the weights, the ambience's gust, the setting.
6. Shots a second apart, native and WebGL 2; the frame cost.
7. Notes: visuals skill, map editing, audio, backlog.
