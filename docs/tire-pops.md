# Tires that pop

User's wish: a tire pops when its pressure gets too high or it's worn out completely.
Driving on a popped tire is somewhere between a good tire and a bare rim (bare rims
already exist), probably with a lot of rolling resistance.

Rules to read first: "Ribs, heat and pressure" in `src/sim/CLAUDE.md` (`tire.rs`: the
gas-law pressure from `inflation`, heat, wear), the bare rim in `src/physics/CLAUDE.md`
(`Rolls::Rim`, `Rim::params`, `RIM_GRIP`), "Server authority" in
`src/net/CLAUDE.md`.

## Assumptions (not the user's; numbers picked, to tune by driving)

- **When it pops:**
  - **Pressure:** the hot pressure goes over `BURST` (about 4.5 bar gauge) for a
    moment. Cold pressures go up to 3.5 bar (`chassis::PRESSURES`). A tire set to 3.5
    bar that gets very hot pops; one at a normal pressure never does, even cooked
    (check: 2.5 bar cold at the hottest a tire gets stays under `BURST`).
  - **Wear:** the tread is worn through (wear at its end). It pops once the cords are
    through (a short while on bare cords, not at once). Both are worked out in the
    simulation, so the server and the game's prediction agree.
- **What a popped tire does** (a third way of rolling, between the tire and the rim):
  - Rolls on its flattened carcass: the radius is about midway between the tire's and
    the rim flange's.
  - Grip about half the tire's own, never below the rim's `RIM_GRIP` 0.3.
  - A soft spring (the carcass), heavy rolling resistance (×8–10 a tire's), slow to
    build sideways force (long relaxation). A car with one pulls to that side.
  - No heat or further wear. It stays popped.
- **The moment it pops:** a bang (the audio's synthesis, like the crash sounds; for
  everyone near, not only inside), then a flapping rumble with speed while driven on
  it. The car drops on that corner. The rumble goes to the wheel's force feedback
  (`rumble.rs`) if it has a cheap place.
- **Looks:** the tire drawn flattened at the bottom (a lower, wider section), not
  shredded.
- **Ownership:** the popped tire is part of the car's state and its saved parts like
  wear, so it stays popped until a tire shop replaces it. A popped tire sells for
  nothing.
  - R doesn't fix it (R moves the car as it is).
  - The hints say it ("Flat tire at front left"), as for the other problems.
- **Who it applies to:** every simulated car (players' cars and AI racers). Traffic
  has no tire model and never pops.
- **The wire:** new state fields go into the `snapshot!` lists and the saved car;
  `PROTOCOL` bump.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Popping and rolling flat** in the simulation, with tests:
   - Over-pressure pops; a normal pressure doesn't, even cooked.
   - Worn through pops.
   - A popped tire's grip lies between the rim's and the tire's.
   - Its rolling resistance slows a coasting car much faster.
   - A car with one pulls to that side.
   - Snapshot and replay agree.
2. **Saved and sold:** the saved car keeps it; the tire shop replaces it. The hint.
3. **Sound:** the bang and the rumble.
4. **Looks:** the flattened tire.
5. **Screenshots** of a car on a flat (`screenshots` skill; there's `BARE` for a rim,
   so add a `FLAT` the same way if it's cheap).
6. **Notes:**
   - Rules and numbers in `src/sim/CLAUDE.md` / `src/physics/CLAUDE.md`, the sound
     in the audio notes, the shot variable in the screenshots skill.
   - Backlog: what's left (e.g. punctures from kerbs or debris, shredding).
   - Delete this plan.
