# Plan: a 60s pony car (first-generation-pony-car-like)

The user's wish: a 60s pony car after the Harlow. Shaped and specified like the
first-generation American pony car (1965–68 fastback 2+2), under made-up names (repo
rule: never a real car, business or brand). It's the game's first classic: a carburettor instead of
an ECU, a live rear axle, rear drums and narrow tires.

## Decided with the user

- **Rear axle**: first wishbones set up to act like an axle (no camber change, stiff), so
  the car drives early; then a real **live axle** (`Linkage::LiveAxle`) as its own phase,
  and the car moves onto it (user's decision).
- **Fuel system**: a **carburettor and distributor** as the factory "ECU" part: no tune
  at the dyno, only jets (mixture) and the distributor's advance (initial angle and a
  mechanical curve); richer, coarser, a little down on power against injection. Tuning
  shops swap it for injection with a programmable ECU (the restomod path) (user's
  decision).
- **Only the V8** (user's decision): no six. Two trims, the **4-speed manual** and the
  **3-speed automatic** (on the 10-speed automatic's converter physics, which is built
  first: this plan starts once it's on main).
- **Name**: not chosen by the user; **Corwin** (chassis) and **F-series V8** (engine
  family) until they say otherwise.

## Assumptions

1. **Era and body**: the 1965–66 **fastback 2+2**, the famous shape: long bonnet, short
   boot, a fastback roof with louvred rear quarters (no coupé or convertible). Its own
   grille, lamps and badges, as with the Harlow: no galloping horse, no tri-bar lamps.
2. **Chassis** (public dimensions): wheelbase 2.74 m, length 4.61 m, width 1.73 m,
   height 1.30 m, track 1.43 / 1.43 m, kerb mass ~1330 kg (~1360 with the automatic), ~56 %
   front, tank 61 l, longitudinal front bay, floor tunnel
   `Tunnel::Factory`. Front double wishbones (the real short-long arms with the spring
   over the upper arm). Low roll stiffness, soft springs, lots of body roll, as a 60s car
   has. No anti-roll bar at the rear.
3. **The engine** (net figures, about 20 % below the period's gross ratings, so it
   compares honestly with the modern cars): the **F-series V8** (`F47`, "4.7 V8"):
   101.6 × 72.9 mm (4.73 l), 10.0:1, pushrod OHV, 2 valves, one cam in the block,
   hydraulic lifters, a 4-barrel carburettor; ~135 kW at 4800, ~360 N·m at 3200,
   redline 5800, ~215 kg. Pushrod V8s exist in the engine model (the R80's pushrods,
   `Layout::V8` cross-plane). Targets within ~5 % on 95 RON, as for the others. A
   high-performance V8 (solid lifters, 6500 rpm, ~170 kW net) is made from **tuning
   parts** (a hot cam, bigger jets, headers), not a trim.
4. **Gearboxes**, both inline with the F-series bellhousing: a **4-speed manual**
   (2.78, 1.93, 1.36, 1.00, reverse 2.78, ~45 kg, rated ~500 N·m) and a **3-speed
   automatic** (2.46, 1.46, 1.00, reverse 2.20, ~70 kg) with a looser converter than the
   10-speed's (stall ~2200 rpm, no lock-up clutch, as in the 60s) and a calm shift logic
   (D shifts early, S holds; the same selector P R N D S, as built for the 10-speed).
   Car workshops sell both as replacements.
5. **Trims**: `corwin.4-7` (4-speed, 3.00 final drive, limited slip) and
   `corwin.4-7-auto` ("4.7 Automatic", 3-speed, 2.80 final drive, limited slip); both
   with front discs and rear drums, 205/70 R14. No power steering, no ABS, no traction
   control (the aids still switch on for keys and pads, as on every car).
6. **Tires**: modern-sized 14-inch radials standing in for the period's bias-plies, with
   less grip (a tire compound of their own: `~0.85 g` against the Harlow's ~1.0). A real
   bias-ply model is left for later.
7. **Brakes**: front discs (solid, small) and rear drums (rear drums exist). Brake fade
   isn't modelled (backlog).
8. **Steering**: a slow manual box, so full lock (about 30°) takes a lot of wheel on
   a pad or keys. On a wheel, the range covers full lock as on every car. Force feedback
   full scale stays the game's (power steering sized for the car), not a heavy manual
   wheel.
9. **Traffic**: weight 0.3 (rare, a classic). Prices 0 € like everything now.
10. **Sound**: the cross-plane V8 exists (check it at 5800 with its pushrod cam). A
    4-barrel's intake roar isn't modelled.

## Phases

1. **Engine**: the F-series V8 (pushrod heads), its cast manifolds (tube headers at
   tuning shops), baked maps, the targets held by a test (with the carburettor of phase 2
   as its factory part once that exists; until then a locked ECU stand-in).
2. **Fuel system**: the carburettor part (jets, advance curve),
   its map, the dyno's page for it (jets and advance instead of the ECU tune), and the
   swap to a programmable ECU at tuning shops.
3. **Chassis and trims**: the chassis with block-out outlines, the two gearboxes, both
   trims, the tire compound, the shops (car workshops, showroom, engine and tuning shops),
   traffic. Drivable on wishbones at the rear standing in for the axle. Tests: masses,
   0–100 km/h (~8 s manual, ~9 s automatic: period-correct), braking from 100 (~42 m),
   the fixtures for the new trims.
4. **The live axle**: `Linkage::LiveAxle`, both wheels on one
   beam in the physics (shared camber, a bump crossing to the other side, axle tramp and
   roll steer from the leaf springs). Tests: camber stays square to the road with roll,
   a one-sided bump tilts the other wheel, replays bit-identical. The car moves onto it.
5. **The body model** (`tools/models/<car>.py`): the fastback shape with the long bonnet,
   the side scoop, the louvred rear quarters, round headlamps and a grille of its own,
   chrome bumpers. Renders sent for review before the in-game screenshots.
6. **Sound and notes**: sound checks, notes, the backlog for what's left out, this plan
   deleted.

## Not in this plan (backlog)

- A real bias-ply tire model, brake fade.
- The six, other bodies (coupé, convertible) and a big-block trim.
- Period options: power steering, a factory air conditioner.
