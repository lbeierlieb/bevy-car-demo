# Plan: suspension geometry (kinematics and compliance)

Being built, phase by phase, one commit (or a few) per phase. When a phase is done, what's
worth knowing moves into the notes ("Cars" in `src/physics/CLAUDE.md`, "Handling" in
`src/sim/CLAUDE.md`) and its section here is cut down to "done". When all are done, open
items go to `docs/backlog.md` and this file is deleted.

## Where it stands

- `src/physics/suspension.rs`: one degree of freedom per corner (the lower arm's angle θ),
  integrated `SUBSTEPS` times per chassis step (`CHASSIS_HZ`) against a frozen chassis.
  The linkage (`ArmGeometry`, `pose_with`) is solved in the front view (`Vec2`
  hardpoints); the side view is caster (`ArmGeometry::caster`, `kingpin_z`) and the
  upright's pitch about a side-view centre (`side_swing`, `side_centre`).
- Forces reach the body by virtual work through the contact patch's path
  (`(to_local * tire_force).dot(d.contact)` in `Corner::step`), so any geometry that moves
  the patch gets its force effects with no new force code; the drive shaft's torque works
  through the upright's pitch (`d.pitch`).
- Toe changes with travel (bump and roll steer, `ArmGeometry::toe_gain`). The front
  wheels steer with Ackermann (`steering::wheel_steer`). The bushings give quasi-statically
  under the tire's force (`ArmGeometry::give`), with no degree of freedom of their own.
  The damper is linear, the same both ways. Springs are linear, with a hard `BUMP_STOP`
  past `TRAVEL_LIMIT`.

## Approach (user's decision)

Kinematics-and-compliance numbers per axle on top of the front-view linkage (as caster
was done), not a 3D hardpoint solve (iterative, and `pose` runs several times per
substep for finite differences). No control arms as bodies with joints: stiff joints
need a constraint solver or much smaller steps, and the arms' mass changes nothing one
feels; their mass goes into the corner's generalised inertia instead.

## Phases

1. **Side-view geometry: done** (see "Cars"). Left open: the numbers per chassis are
   Claude's, to tune by driving; the semi-trailing arm and the live axle keep their own
   side view; the arms' mass isn't in the corner's inertia (skipped: by estimate a few
   per cent of the unsprung mass, a wheel-hop frequency a per cent or two lower).
2. **Toe curves: done** (see "Cars"). Left open: the numbers per chassis are Claude's, to
   tune by driving; linear only (no curve), and the semi-trailing arm and the live axle
   keep their own.
3. **Ackermann: done** (see "Cars"). Left open: the numbers per chassis are Claude's,
   to tune by driving; the modified knuckles' none (parallel) too.
4. **Bushings (compliance): done** (see "Cars" and "Suspension bushings"). Left open:
   the numbers per chassis and the polyurethane factor are Claude's, to tune by driving
   (the compliance roughly doubled every road car's understeer gradient); later perhaps a
   real fore-aft compliance degree of freedom, so impacts are harsher and harder
   bushings pass more of them to the force feedback and the rumble (backlog).
5. **Dampers.** Bump and rebound rates and a digressive curve (a knee); coilover kits
   adjustable in clicks at the alignment shop. `AxleSetup::tune` keeps setting the base.
6. **Springs and bump stops.** Progressive rubber bump stops with a gap per kit instead of
   the hard stop; perhaps progressive springs on some kits.
7. **Adjustable caster and camber plates.** Caster within a range at the alignment shop
   on cars with plates; a camber plate part past the kits' camber range (the Drift's
   outside front upright at opposite lock). Changed caster changes the trail as on a
   real car (user's decision): the axis turns about its lower ball joint, so more caster
   means more trail, heavier steering and stronger self-centring. The factory caster
   keeps the factory trail (`steering::MECHANICAL_TRAIL`).

Order: 1 and 2 together (both pose kinematics, one re-check of every car's balance), then
3, 7, 4, 5, 6.

## Every phase

`PROTOCOL` bump, new chassis fields in `fields!` (`catalogue/wire.rs`, `net/protocol.rs`),
the fingerprint re-blessed, the wire bytes re-recorded; new alignment settings in
`CarBuild` re-record the saved fixtures. Re-check every trim's balance (`road_car_balance`,
`balance_by_speed`), the power slide, the drifts and the force feedback; a test bound
moved only with the reason in a comment and the user told.
