# Plan: corner-weight scales in the alignment shop

The user's wish: a scale in the alignment shop that shows the weight on each tire.

## What the physics gives today

- The car's masses (chassis, engine, gearbox, seats and other parts, fuel) sit along the
  car's length only (`CarSetup::spec` in `car.rs`): there is no driver mass and nothing
  off-centre. **Left and right always weigh the same.**
- The split between front and rear changes with the parts (an engine swap, lighter
  seats) and the fuel (the tank's place).
- `garage::static_loads` already works out the load per axle with half a tank, for the
  pressure spec.

## Phase 1: the driver's mass (user's decision)

- **Who:** every car carries a driver of 75 kg, at the driver's seat: along the car where
  the seat sits (`seat_at`), across the car at the driver's eyes' x (`chassis.eye`, the
  left seat in a left-hand drive car). Traffic and AI cars carry one too, since every
  moving car has someone in it. A car parked empty isn't a case today.
- **The physics:** the sprung masses get a sideways place as well as their place along
  the car. The centre of mass moves off the centre line, so the corners take unequal
  loads standing still. The roll inertia includes the driver.
  - Springs and ride height stay per axle, matched to the axle's average corner load,
    so the car leans a little towards the driver, as real cars do.
  - Whatever is worked out from "the car's mass" uses the mass with the driver: brakes,
    tire pressure spec, the server's view.
- **Kerb mass** (catalogue, brochure, the fixtures' masses) stays without the driver,
  as published figures are. Tests that check masses compare kerb mass. Tests of
  performance (0–100, braking, top speed, the handling limits) are re-measured.
  - Where a number drifts because of the 75 kg, the target in the test is moved and
    the change listed in the report. Cars aren't retuned to make up for it.
- **Replays and the server:** the setup is built the same from the build on both sides.
  It's still a physics change, so `PROTOCOL` is bumped and new state, if any, goes into
  `snapshot!`.
- **Tests:** standing on level ground, the driver's side carries more (about 35 kg
  more across the car in a 1300 kg car with the seat 0.35 m off centre). The sums of
  the corner loads equal the mass with the driver. The car stands still without
  creeping or turning. Replays stay bit-identical.

## Phase 2: the scales

### Assumptions

1. **Weighed, not measured live:** the scale shows the car standing level, worked out
   from the setup with the fuel actually in the tank: sprung mass per corner plus
   unsprung mass. It doesn't read the tire loads of the parked car. That car stands on
   the shop's marker, perhaps on a slope, and would give uneven numbers that only show
   the ground.
2. **Units:** kg per wheel, rounded to 1 kg, as real scales show.
3. **Readout:** per wheel, plus the total, front %, left % and cross weight % (front left plus
   rear right). With the driver on board, left and right differ, so the cross weight
   moves off 50 %.
4. **In the bay:**
   - four flat scale pads on the runways, one under each tire;
   - the car lifted by their height (about 4 cm);
   - a small readout box on a stand beside the lift with its own egui-painted screen,
     next to the alignment console, the way corner-weight scales come with their own
     box.
   The alignment screen has no room left for a fourth row per wheel.
5. **Live:** the numbers follow the car while the window changes it. Today nothing in
   that window changes weight. The fuel does, and so would future ballast.
6. **The window:** a line "Weight: 1334 kg, 56 % front" and an updated note, so the
   numbers are there without turning the camera.
7. **Server and game:** nothing new goes to the server, and `PROTOCOL` stays the same.
   It's a reading of the car the game already has.

### Steps

1. `garage::corner_weights(setup, litres) -> [f32; 4]` (kg), next to `static_loads`.
   Test: the four add up to `CarSetup::mass_with(litres)`, and the front share matches
   `front_weight_with`.
2. The pads and the box in `alignment.rs`'s `build_bay`, with the car raised.
3. The box's screen: a car outline from above, kg at each corner, and total / front % /
   cross % below.
4. The line in the window, the notes (`src/garage/CLAUDE.md`, "The shops"), a shot of the
   bay with the scales (the screenshots skill's recipe), and this plan deleted.

## Not in this plan (backlog)

- **Corner weighting:** spring perches per corner, so cross weight can be set. It needs
  ride height per corner instead of per axle, and the physics to carry an uneven car.
- **Ballast** to move weight around.
