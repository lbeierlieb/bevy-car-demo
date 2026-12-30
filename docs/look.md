# Plan: the look of the game

Deleted once built: what's worth knowing then goes into the `visuals` skill, what's left open
into the backlog.

## The user's decisions

- The style stays: flat colours, calculated patterns, no photo textures. No pedestrians.
- All but the sun are options that cost nothing when off: Lowest and Low as today, Medium new
  trees and ground detail, High foliage too.
- The CPU is the limit, the GPU has room: nothing per tree or tuft on the CPU, foliage placed
  by the GPU in a patch round the eye, detailed trees only near, no foliage in mirrors.
- The sun's path is a late spring day's at the map's latitude, all year (no seasons), fitted to
  the game clock's sunrise, noon and sunset. Its glare is mild.
- The user decides by pictures of the same places, before and after.

## Steps

1. **Moving sun**: built, see "The sun and the moon" in the `visuals` skill. To be judged on
   the user's machine: the shadows' edges as the sun steps, the glare, the frame times.
2. **Nicer trees**: built, see "Trees" in the `visuals` skill. To be judged on the user's
   machine: the change between the levels while driving, the frame times, the GPU's time at 4K.
3. **Ground detail** by land use (the user chose the strong version): built, see "The ground's
   detail" in the `visuals` skill. To be judged on the user's machine: patterns fading while
   driving, the frame times, the GPU's time at 4K.
4. **Foliage** near the eye.
5. **Contact shading** (ambient occlusion): built, see "Contact shading" in the `visuals` skill.
   To be judged on the user's machine: its strength, the GPU's time at 4K.
6. **Simple car reflections**: built, see "Car reflections" in the `visuals` skill. To be
   judged on the user's machine: how strong they are, driving.
