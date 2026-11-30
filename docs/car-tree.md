# Plan: cars as trees of mounted parts

Rework how a car is represented so swaps and modifications come from data, not from code
that knows each layout. Asked for by the user: hierarchies instead of side-by-side parts
with constraints (a mirror is mounted on a door, not "needs a door"); engines always on
subframes, through engine mounts that suit the subframe on one side and the engine on the
other; fenders limit the wheels (widebody fenders, wider subframes); a chassis shop that
welds parts into the shell for good (a tunnel, rear flares). Leads into the suspension types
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
├─ welded: floor tunnel, rear flares (offer the rear arches' room)
├─ seats, ECU, exhaust from the catalyst back (hung on the body, ported to the manifold)
├─ front subframe ─ arms ─ knuckle ─ hub ─ brake, wheel
│               ├─ spring, damper (top on the tower), anti-roll bar
│               └─ engine mounts ─ long block (the engine) ─ head ─ intake, exhaust manifold ─ turbo
│                                              ├─ internals (engine shop)
│                                              ├─ clutch (on the flywheel)
│                                              └─ transverse gearbox (bellhousing) ─ final drive, centre
├─ transmission mount ─ inline gearbox (ported to the engine's bellhousing; adapter plate on it)
├─ rear subframe ─ arms … wheel, brake; differential mount ─ differential; drive shafts (ported)
│               ├─ transaxle (ported to the engine through a torque tube or shaft)
│               └─ (engine subframe: engine mounts ─ engine …, as the front)
└─ prop shaft (ported gearbox ↔ differential; needs the shell's tunnel)
```

- **Where the gearbox hangs is the gearbox's data**, not a rule in code: a transverse
  gearbox mounts on the engine's bellhousing (one unit, out with the engine on a swap);
  an inline gearbox mounts on a transmission mount (on the shell's tunnel crossmember)
  and a transaxle on the rear subframe, each joined to the engine by a **bellhousing
  port** (an adapter plate on the gearbox changes its pattern, as now). So with a
  longitudinal engine the gearbox stays in the car when the engine comes out, and an
  engine swap only has to match the port. The clutch sits on the engine's flywheel and
  goes with the engine.

- The `Kind::Engine` container goes: the long block is the engine, bolt-ons hang on it
  (intake on the head, throttle body on the intake, air filter on the throttle body).
  "Engines come out whole" becomes "taking the block off takes what's mounted on it".
  Which shop works where becomes a property of the slot (below), not of `Kind`.
- Per axle in the simulation, per corner in the tree, as now (the left one counts).

### Shops by slot

`SlotDef` says which shop kinds work on it (body, car workshop, tuning, engine shop
inside the block, chassis shop for the shell). `fits_into`'s `Kind` matching goes.

### Welded parts (the chassis shop)

Body work is parts too, bought like any other and brought to the chassis shop, which
welds them into **welded slots** on the shell (`SlotDef::welded`): only the chassis shop
fits them, nobody takes them off, they're never swapped, sold or carried again. No shell
variants, so welded parts combine freely (a tunnel and wide rear arches). Paint stays: a
welded part takes the car's paint. Uses:

- **Floor tunnel** (`<chassis>.tunnel`, today's tunnel kit): provides `TUNNEL`, on chassis
  whose floor can take one (Tessel, Aldine; `Tunnel::Kit`). Factory-tunnel shells provide
  it themselves.
- **Rear flares** (`<chassis>.flares.rear`): welded on the rear quarters, they offer the
  rear arches' room (wider) in place of the shell's.
- Later: seam welding, a roll cage.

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
3. **Chassis shop and welded slots.** `SlotDef::welded`, a `chassis` shop kind and one
   place on the map for it (Claude's pick: near a car workshop, on a
   road traffic uses); the tunnel kit becomes the welded floor tunnel (only the chassis
   shop fits it; saved cars keep theirs, now welded). The Vireo still takes no AWD parts
   (user's decision).
4. **Subframes and engine mounts.** A required "Front subframe" on every shell; engine
   mounts on subframes (`<chassis>.engine-mounts.<family>`: the subframe's pattern on one
   side, the family's on the other; factory ones in the trims, others at tuning shops);
   transverse gearboxes onto the engine's bellhousing, inline ones onto a transmission
   mount and joined to the engine by the bellhousing port (the first port, so ports'
   basics come here, phase 5 extends them), the clutch onto the flywheel; the engine
   subframe offers the same mounts at
   the rear. Room: the compartment's box from the shell, the rear one from the engine
   subframe; `bay_problem`, `Chassis::bay`, `CarBuild::rear_bay`, "needs a swap subframe"
   go. Factory gearbox and engines move into the trims only.
5. **Ports.** Drive and exhaust as connections; `driveline` walks ports;
   `drivetrain_misfit`'s special cases become open or mismatched ports. The exhaust
   belongs to the car from the catalyst back (user's decision): the manifold (and
   anything before the catalyst) goes with the engine, the rest stays with the car.
6. **Suspension on subframes** (changes physics; update the fingerprint test). The
   linkage moves from `ArmGeometry::default` to the subframe: `Linkage { Wishbone, Strut,
   Arm }` behind one `pose`, its points per chassis; arms as an optional slot that changes
   lengths and pivot heights; unsprung masses from subframe, arms and knuckle; a readout
   (roll centre, camber gain, type). Conversions are subframes of another type (a
   wishbone front subframe for a strut car). `TRAVEL_LIMIT` in metres of wheel travel.
   See "Suspension" below.
7. **Arches.** Wheel room from the fenders (front) and the shell or its welded rear
   flares (rear); the wheel's position from the linkage's track (and later rim offset)
   checked against the arch's inner and outer limits; widebody fenders and rear flares
   as parts (need model pieces in the Blender models, see "Car models").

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

## Decided (user's decisions)

- A transverse gearbox mounts on the engine and comes out with it on a swap; an inline
  gearbox or a transaxle stays in the car, joined to the engine by the bellhousing port.
- The exhaust belongs to the car from the catalyst back.
- The chassis shop's place is Claude's pick; welded parts take the car's paint.
- Rear widening is chassis shop work: rear flares are a part, welded on. The tunnel is a
  part too, welded in.
- Engine mounts per subframe × engine family.

## Risks

- Saved cars: phases 1, 2, 4 reshape trees; each needs an old-text reader and a test that
  every trim saved in the old format loads as the new trim.
- Shop UI depth: deeper trees need navigation (a part's own slots under it) without
  getting slower to use than today's grouped list.
- `resolve` and `assemble` (`CarBuild`/`Parts` back into a tree) are the most rewritten
  code; `assemble` may become simpler if shops send works on the tree only.

## Progress

- Phase 0 done: `catalogue/fixtures.rs` (fingerprint, version 1 saved cars).
- Phases 1 and 2 done together (one save format bump): mounts (`SlotDef::mount`,
  `PartDef::mounts`, `SlotDef::takes`), shops by slot (`SlotDef::trades`), the engine
  container gone (the long block is the engine; bolt-ons on the block and head; intake →
  throttle body → air filter; lambda sensor on the manifold), mirrors/lip/spoiler/diffuser
  under their parents; `fits`, `engines`, `SlotDef::needs` gone; saved `version 2`
  (older trees load by adopting orphans). `Catalogue::bolting` stays until phase 4
  (the bellhousing port replaces it there).
- Phase 3 done: shop kind `chassis` ("Karosseriebau Knockäcker", beside the Reckendorf
  car workshop), welded slots (`SlotDef::welded` = trades `CHASSIS`), the tunnel kit is
  the welded floor tunnel `<id>.tunnel` (`RENAMED` from `<id>.tunnel-kit`).
- Phase 4 done: front subframes, engine mounts per chassis × bellhousing pattern, the
  engine on them; transverse gearboxes on the engine's bellhousing, the clutch on the
  flywheel; the Merrow's inline gearbox on the shell, joined by the bellhousing rule
  (`Catalogue::bolting` stays as that rule). Saved `version 3` (carriers added for older
  trees). Kept on purpose: `Chassis::bay` is the shell's compartment room and the engine
  subframe's bay its own (`CarBuild::rear_bay` says which); `Chassis::gearbox`/`engines`
  still name the factory's (traffic, factory builds).
- Phase 6 done (physics changed for the Tessel's front and the Bothy's rear only; the
  fingerprint re-blessed, every other car the same): `Linkage { Wishbone, Strut, Arm }`
  on the subframes, `ArmGeometry::character` readout in the shop window, the Tessel's
  wishbone conversion subframe, `TRAVEL_LIMIT` in metres. Not done: arms as their own
  slot, unsprung masses from subframe and arms (still `Chassis::hub`).
- Phase 7 done in part: `items::wheel_room` from widebody fenders and welded rear flares
  (`Does::Arch`); no model pieces yet, no rim offset (backlog).
