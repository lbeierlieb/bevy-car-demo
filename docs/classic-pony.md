# Plan: a 60s pony car (first-generation-pony-car-like)

The user's wish: a 60s pony car after the Harlow. Shaped and specified like the
first-generation American pony car (1965–68 fastback 2+2), under made-up names (repo
rule: never a real car, business or brand). It's the game's first classic: no ECU in the
modern sense, a live rear axle, drum brakes and narrow tires.

## Open questions (decide before building)

1. **The rear axle.** The real car has a live axle on leaf springs; the game has only
   independent rears (wishbone, strut, trailing arm).
   - (a) A real **live axle**: both rear wheels on one beam. Camber doesn't change
     with roll, a bump on one side tilts the other, the axle can hop under hard launches
     (axle tramp), and leaf springs locate it (roll steer). This is a new linkage in the
     suspension physics, and the biggest piece of work here.
   - (b) **Wishbones set up to act like an axle**: no camber change, stiff. Quick, but it
     won't feel like a 60s car on bumps or in a launch.
   - Recommendation: (a), as its own phase after a drivable car on (b). The live axle
     is then also there for later cars (trucks, old saloons).
2. **The fuel system.** The game's engines are fuel-injected, with an ECU.
   - (a) A **carburettor and distributor** as the "ECU" part: no tune at the dyno, only
     jets (mixture) and the distributor's advance (an initial angle and a mechanical
     curve). It's richer, coarser and a little down on power against injection, and
     needs no new physics beyond a fixed map made from those two settings.
   - (b) A locked ECU like the factory ones, called "carburettor".
   - Recommendation: (a). The carburettor would be swappable for a programmable ECU with
     injection (the restomod path) at tuning shops.
3. **Name.** Made up, in the style of the others (Vireo, Harlow, Merrow, Tessel, Aldine,
   Bothy). Suggestions: **Corwin**, **Danby** or **Wexley**. Engine families: an
   **E-series six** and an **F-series V8**, unless you prefer other letters.

## Assumptions

1. **Era and body**: the 1965–66 **fastback 2+2**, the famous shape: long bonnet, short
   boot, a fastback roof with louvred rear quarters (no coupé or convertible). Its own
   grille, lamps and badges, as with the Harlow: no galloping horse, no tri-bar lamps.
2. **Chassis** (public dimensions): wheelbase 2.74 m, length 4.61 m, width 1.73 m,
   height 1.30 m, track 1.43 / 1.43 m, kerb mass ~1250 kg (six) / ~1330 kg (V8), ~54 %
   front (six) / ~56 % (V8), tank 61 l, longitudinal front bay, floor tunnel
   `Tunnel::Factory`. Front double wishbones (the real short-long arms with the spring
   over the upper arm). Low roll stiffness, soft springs, lots of body roll, as a 60s car
   has. No anti-roll bar at the rear.
3. **Engines** (net figures, about 20 % below the period's gross ratings, so they compare
   honestly with the modern cars):

   | | E-series six (3.3) | F-series V8 (4.7, 4-barrel) |
   |---|---|---|
   | Bore × stroke | 93.5 × 79.4 mm (3.27 l) | 101.6 × 72.9 mm (4.73 l) |
   | Compression | 8.8 | 10.0 |
   | Head | pushrod OHV, 2 valves, one cam in the block | pushrod OHV, 2 valves, one cam in the block |
   | Fuel | 1-barrel carburettor | 4-barrel carburettor |
   | Power | ~72 kW at 4400 | ~135 kW at 4800 |
   | Torque | ~230 N·m at 2400 | ~360 N·m at 3200 |
   | Redline | 4800 | 5800 |
   | Mass | ~200 kg (cast-iron six) | ~215 kg |

   Pushrod V8s and inline sixes already exist in the engine model (the R80's pushrods,
   `Layout::Inline6`). Targets within ~5 % on 95 RON, as for the others. A
   high-performance V8 (solid lifters, 6500 rpm, ~170 kW net) is sold as **tuning parts**
   (a hot cam, the 4-barrel's bigger jets, headers), not as a trim.
4. **Gearboxes**: a 3-speed manual for the six (2.99, 1.75, 1.00), a 4-speed manual for
   the V8 (2.78, 1.93, 1.36, 1.00), both inline with the E/F bellhousing, both without
   synchro wear tricks beyond today's. The 3-speed automatic (2.46, 1.46, 1.00) comes as
   a trim option once the 10-speed automatic is built: same converter physics, other
   ratios and a calmer shift logic. Not part of this plan's first car.
5. **Trims**: `<car>.3-3` (the six, 3-speed, 3.20 final drive, open differential, drums
   all round, 195/75 R14) and `<car>.4-7` (the V8, 4-speed, 3.00, limited slip, front
   discs and rear drums, 205/70 R14). No power steering, no ABS, no traction control on
   either (the aids still switch on for keys and pads, as on every car).
6. **Tires**: modern-sized 14-inch radials standing in for the period's bias-plies, with
   less grip (a tire compound of their own: `~0.85 g` against the Harlow's ~1.0). A real
   bias-ply model is left for later.
7. **Brakes**: drums (rear drums exist; front drums new: a fade-prone, weaker part, the
   six's). Front discs on the V8. Brake fade isn't modelled (backlog).
8. **Steering**: a slow manual box, so full lock (about 30°) takes a lot of wheel on
   a pad or keys. On a wheel, the range covers full lock as on every car. Force feedback
   full scale stays the game's (power steering sized for the car), not a heavy manual
   wheel.
9. **Traffic**: weight 0.3 (rare, a classic). Prices 0 € like everything now.
10. **Sound**: the cross-plane V8 exists; the inline six has its own firing order already
    (check it sounds right). A 4-barrel's intake roar isn't modelled.

## Phases

1. **Engines**: the E-series six and F-series V8 (pushrod heads, carburettor as the
   factory "ECU" per question 2), their cast manifolds (the V8's log manifolds, tube
   headers at tuning shops), baked maps, the targets held by a test.
2. **Fuel system** (if question 2 is (a)): the carburettor part (jets, advance curve),
   its map, the dyno's page for it (jets and advance instead of the ECU tune), and the
   swap to a programmable ECU at tuning shops.
3. **Chassis and trims**: the chassis with block-out outlines, gearboxes, trims,
   front drums, the tire compound, the shops (car workshops, showroom, engine and tuning
   shops), traffic. Drivable on wishbones at the rear standing in for the axle (question
   1). Tests: masses, 0–100 km/h (six ~13 s, V8 ~8 s: period-correct), braking from 100
   (~45 m with drums), the fixtures for the new trims.
4. **The live axle** (if question 1 is (a)): `Linkage::LiveAxle`, both wheels on one
   beam in the physics (shared camber, a bump crossing to the other side, axle tramp and
   roll steer from the leaf springs). Tests: camber stays square to the road with roll,
   a one-sided bump tilts the other wheel, replays bit-identical. The car moves onto it.
5. **The body model** (`tools/models/<car>.py`): the fastback shape with the long bonnet,
   the side scoop, the louvred rear quarters, round headlamps and a grille of its own,
   chrome bumpers. Renders sent for review before the in-game screenshots.
6. **Sound and notes**: sound checks, notes, the backlog for what's left out, this plan
   deleted.

## Not in this plan (backlog)

- The 3-speed automatic (after the 10-speed automatic lands).
- A real bias-ply tire model, brake fade.
- Other bodies (coupé, convertible) and a big-block trim.
- Period options: power steering, a factory air conditioner.
