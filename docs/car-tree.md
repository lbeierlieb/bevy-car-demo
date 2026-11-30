# Plan: cars as trees of mounted parts

Rework how a car is represented so swaps and modifications come from data, not from code
that knows each layout. Asked for by the user: hierarchies instead of side-by-side parts
with constraints (a mirror is mounted on a door, not "needs a door"); engines always on
subframes, through engine mounts that suit the subframe on one side and the engine on the
other; fenders limit the wheels (widebody fenders, wider subframes); a chassis shop that
welds a shell into another (the tunnel), one way only. Leads into the suspension types
(strut, wishbones, trailing arms; see "Suspension" below).

## Where it stands now

- A car is an `Item` tree (`src/items.rs`): every slot has a `Kind`, a part fits a slot
  of its kind. Which part fits where is decided by several mechanisms side by side:
  `PartDef::fits` (chassis names), `PartDef::engines` (family or version), sibling
  `SlotDef::needs` (mirror → door, lip → bumper, spoiler → lid, diffuser → rear bumper),
  `needs`/`provides` tags (prop shaft → `TUNNEL`, Roots blower → `BONNET_CUT_OUT`),
  bellhousing patterns and adapters (`Catalogue::bolting`), the bay size check
  (`Chassis::fit_in`), wheel room (`Chassis::room`), and rules in code (`bay_problem`,
  `drivetrain_misfit`, `driveline`'s walk, `fits_into` matching on `Kind`).
- Most of the tree hangs flat off the shell: wheels, brakes, springs, dampers, bars,
  gearbox, clutch, ECU, engine, exhaust after the manifold, the CAR_SLOTS engine parts.
  The engine is a container (`Kind::Engine`) holding the long block and bolt-ons.
- `Chassis` mixes the shell (mass, body, wheelbase, tank, hold, eye) with what parts
  should own: the bay, track, wheel room, hub masses, roll bars, camber, the tunnel, the
  factory gearbox and engines.
- `Item::resolve` turns the tree into `CarBuild` + `Parts` for the simulation, finding
  parts by kind at fixed places (`nth(Kind::Wheel, 2 * axle)`, the gearbox in the car or
  the engine subframe).

## The model

Two relations between parts, and nothing else decides what goes where:

1. **Mounted on** (the tree): every part hangs on exactly one parent, which carries it.
   Taking a part off takes everything mounted on it. A slot says which **mount** it offers
   (a pattern name, like the bellhousing names today); a part says which mounts it goes
   on. A part goes into a slot iff its kind and one of its mounts match. A part with no
   mount pattern for its kind goes on any slot of the kind (today's generic engine parts,
   seats, ECUs). This replaces `fits`, `engines`, `SlotDef::needs` and the bellhousing
   rule; an adapter is just a part that goes on mount A and offers mount B (adapter
   plates, engine mounts, later hub adapters).
2. **Connected to** (ports): things that join across branches without carrying each
   other: drive (gearbox output → drive shaft → hub; transfer output → prop shaft →
   differential), exhaust (manifold outlet → downpipe chain hung on the body), later
   coolant and charge pipes. A port has a type and a pattern; `Driveline` becomes a walk
   over connected ports instead of named places. A required port left open is a misfit
   ("the prop shaft has nothing to turn it").

Plus two generic checks for what isn't parent/child:

- **Room**: a part offers a space (an engine compartment's box with header room; a
  wheel arch's diameter and outer and inner limits), parts that sit in it take space;
  checked generically per room type (a small closed set in code: bay, arch; the tunnel
  stays a tag). Replaces `Chassis::bay`, `Chassis::room` and the engine subframe's bay.
- **Tags** (`needs`/`provides`) stay only for what really is neither: the blower through
  the bonnet's cut-out.

What the code still knows: `Does` (what a part does for the simulation) and the handful
of room types. `resolve` finds parts by what they do and where they hang, not by slot
places, and still produces `CarBuild` + `Parts`, so the simulation doesn't change in
phases 1–5.

### The tree, physically

```
shell (welded body: mass, body model, tank, hold; offers the engine compartment's room)
├─ doors ─ mirrors           ├─ front bumper ─ lip      ├─ lid ─ spoiler
├─ rear bumper ─ diffuser    ├─ fenders (offer the front arches' room)
├─ seats, ECU, exhaust chain from the downpipe back (hung on the body, ported to the manifold)
├─ front subframe ─ arms ─ knuckle ─ hub ─ brake, wheel
│               ├─ spring, damper (top on the tower), anti-roll bar
│               └─ engine mounts ─ long block (the engine) ─ head ─ intake, exhaust manifold ─ turbo
│                                              ├─ internals (engine shop)
│                                              └─ gearbox (bellhousing; adapter plate between) ─ clutch, final drive, centre
├─ rear subframe ─ arms … wheel, brake; differential mount ─ differential; drive shafts (ported)
│               └─ (engine subframe: engine mounts ─ engine …, as the front)
└─ prop shaft (ported gearbox ↔ differential; needs the shell's tunnel)
```

- The `Kind::Engine` container goes: the long block is the engine, bolt-ons hang on it
  (intake on the head, throttle body on the intake, air filter on the throttle body).
  "Engines come out whole" becomes "taking the block off takes what's mounted on it".
  Which shop works where becomes a property of the slot (below), not of `Kind`.
- Per axle in the simulation, per corner in the tree, as now (the left one counts).

### Shops by slot

`SlotDef` says which shop kinds work on it (body, car workshop, tuning, engine shop
inside the block, chassis shop for the shell). `fits_into`'s `Kind` matching goes.

### One-way conversions

`PartDef::becomes: [(def, shop kind)]`: the chassis shop turns an item into another
definition in place, keeping paint, wear and what's fitted (the new definition has every
slot the old one had, by name, plus more). Never back. First use: `<chassis>` shell →
`<chassis>.shell.tunnel` (provides `TUNNEL`); the tunnel kit part and `Tunnel::Kit` go.
Later uses: a widened rear (rear arches' room), seam welding, a cut-out bonnet.

## Phases

Each phase ends with the game working, `check.sh` green and a commit; saved cars convert
(`saved.rs` `VERSION` bump with a reader for the old text where the tree's shape changes);
`PROTOCOL` bumps with the catalogue's content.

**Invariant for phases 1–5**: every trim resolves to the same `CarBuild` and `Parts` as
before. Before starting, add a test that records each trim's resolved build and parts
(a fingerprint) and keeps it equal through these phases; update it only in phases that
mean to change physics.

1. **Mounts.** `SlotDef::mount`, `PartDef::mounts`; generate the patterns in
   `catalogue/items.rs` (`vireo.door.left`, `B-series bellhousing`, …). Mirrors onto
   doors, lip onto bumper, spoiler onto lid, diffuser onto rear bumper. `fits`,
   `engines`, `SlotDef::needs`, `Catalogue::bolting` go (adapter plates as mount
   adapters). Shop UI: the tree a level deeper (a fitted part's own slots under it).
2. **Shops by slot** and the engine container going: bolt-ons onto the block, head
   chain as above. Engine shop's scope and "engines come out whole" by slot.
3. **Chassis shop and conversions.** `becomes`, `Work::Convert`, a `chassis` shop kind
   and one place on the map for it (the user picks it); tunnel shells for the Tessel and
   Aldine (the Vireo still takes no AWD parts, user's decision); saved cars with a tunnel
   kit get the tunnel shell.
4. **Subframes and engine mounts.** A required "Front subframe" on every shell; engine
   mounts on subframes (`<chassis>.engine-mounts.<family>`: the subframe's pattern on one
   side, the family's on the other; factory ones in the trims, others at tuning shops);
   gearbox onto the engine's bellhousing; the engine subframe offers the same mounts at
   the rear. Room: the compartment's box from the shell, the rear one from the engine
   subframe; `bay_problem`, `Chassis::bay`, `CarBuild::rear_bay`, "needs a swap subframe"
   go. Factory gearbox and engines move into the trims only.
5. **Ports.** Drive and exhaust as connections; `driveline` walks ports;
   `drivetrain_misfit`'s special cases become open or mismatched ports. Exhaust after
   the manifold stays with the car on an engine swap, as now.
6. **Suspension on subframes** (changes physics; update the fingerprint test). The
   linkage moves from `ArmGeometry::default` to the subframe: `Linkage { Wishbone, Strut,
   Arm }` behind one `pose`, its points per chassis; arms as an optional slot that changes
   lengths and pivot heights; unsprung masses from subframe, arms and knuckle; a readout
   (roll centre, camber gain, type). Conversions are subframes of another type (a
   wishbone front subframe for a strut car). `TRAVEL_LIMIT` in metres of wheel travel.
   See "Suspension" below.
7. **Arches.** Wheel room from fenders (front) and the shell or a widened shell (rear);
   the wheel's position from the linkage's track (and later rim offset) checked against
   the arch's inner and outer limits; widebody fenders as parts (need model pieces per
   fender in the Blender models, see "Car models").

Phases 1–5 are the representation; 6–7 are what it is for. 1 and 4 are the big ones.

## Suspension (summary of the discussion)

- Every corner keeps one degree of freedom (θ); the dynamics only need `pose(θ, steer)`
  and its derivatives, so independent types cost only their kinematics.
- Types: double wishbone (now; multi-link is one with virtual points), MacPherson strut
  (lower arm + strut through a fixed top mount), single-pivot arm about a 3D axis
  (trailing, semi-trailing, swing axle; brings anti-squat/anti-dive), twist beam (two
  trailing arms plus the beam as roll stiffness on the `bar_force` path, camber following
  roll). Solid axles (two degrees of freedom per axle, new snapshot state) left out.
- Springs stay tuned to the chassis' ride frequency through the motion ratio, so a
  geometry change doesn't make a car soft or hard by accident.

## Decisions for the user

- Gearbox on the engine (comes out with it on a swap, as most real swaps do), or on its
  own mount on the subframe (stays with the car, as now)? The plan assumes on the engine.
- Exhaust after the manifold: hung on the body and ported to the manifold, so it stays
  with the car (as now)?
- Where the chassis shop is, and whether a conversion keeps the paint.
- Rear widening: a chassis shop conversion (rear quarters are welded) or bolt-on flares
  on the shell?
- Engine mounts per subframe × family (a handful of definitions), or per subframe ×
  version?

## Risks

- Saved cars: phases 1, 2, 4 reshape trees; each needs an old-text reader and a test that
  every trim saved in the old format loads as the new trim.
- Shop UI depth: deeper trees need navigation (a part's own slots under it) without
  getting slower to use than today's grouped list.
- `resolve` and `assemble` (`CarBuild`/`Parts` back into a tree) are the most rewritten
  code; `assemble` may become simpler if shops send works on the tree only.
