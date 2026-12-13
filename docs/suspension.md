# Plan: suspension geometry (kinematics and compliance)

Being built, phase by phase, one commit (or a few) per phase. When a phase is done, what's
worth knowing moves into the notes ("Cars" in `src/physics/CLAUDE.md`, "Handling" in
`src/sim/CLAUDE.md`) and its section here is cut down to "done". When all are done, open
items go to `docs/backlog.md` and this file is deleted.

## Where it stands

- `src/physics/suspension.rs`: one degree of freedom per corner (the lower arm's angle θ),
  integrated `SUBSTEPS` times per chassis step (`CHASSIS_HZ`) against a frozen chassis.
  The linkage (`ArmGeometry`, `pose_with`) is solved in the front view only (`Vec2`
  hardpoints); caster (`ArmGeometry::caster`, `kingpin_z`) is the one side-view addition.
- Forces reach the body by virtual work through the contact patch's path
  (`(to_local * tire_force).dot(d.contact)` in `Corner::step`), so any geometry that moves
  the patch gets its force effects with no new force code.
- The whole tire force goes into the body at the patch: right for outboard brakes, not
  for drive through driveshafts (reacted at the hub). With no fore-aft patch motion that
  makes no difference today; with phase 1 it does.
- Toe is fixed (`static_toe`); roll steer only on the live axle. Steering is parallel. The
  joints are rigid. The damper is linear, the same both ways. Springs are linear, with a
  hard `BUMP_STOP` past `TRAVEL_LIMIT`.

## Approach (user's decision)

Kinematics-and-compliance numbers per axle on top of the front-view linkage (as caster
was done), not a 3D hardpoint solve (iterative, and `pose` runs several times per
substep for finite differences). No control arms as bodies with joints: stiff joints
need a constraint solver or much smaller steps, and the arms' mass changes nothing one
feels; their mass goes into the corner's generalised inertia instead.

## Phases

1. **Side-view geometry: anti-dive, anti-squat, anti-lift.** A side-view angle per axle
   (the line from the patch to the side-view instant centre): the hub moves fore and aft
   with travel. Drive torque through driveshafts acts on the body along the hub's path,
   brakes (outboard) along the patch's; the live axle keeps its leaf wind-up. Caster then
   changes with travel. The arms' mass into the generalised inertia. Numbers per chassis
   modest and real-world-like (front anti-dive 10–30 %, rear anti-squat on rear-drive
   cars), picked by Claude, to tune by driving.
2. **Toe curves: bump steer and roll steer.** A toe change per metre of travel per axle,
   in the pose's steer, no state. Rear toe-in in bump as a stability lever; a little
   front bump steer.
3. **Ackermann.** A per-chassis percentage; the steer split per front corner in
   `sim/mod.rs`; the rack takes each front wheel's own sweep rate. Little or none (or
   reverse) with the modified knuckles / on the Drift trim.
4. **Bushings (compliance).** Quasi-static: toe, camber and fore-aft offset as small
   coefficients times the last substep's tire force, through a short first-order lag (a
   state or two per corner, in `snapshot!`). A polyurethane bushings part (less give,
   harsher). Later perhaps a real fore-aft compliance degree of freedom for impact
   harshness.
5. **Dampers.** Bump and rebound rates and a digressive curve (a knee); coilover kits
   adjustable in clicks at the alignment shop. `AxleSetup::tune` keeps setting the base.
6. **Springs and bump stops.** Progressive rubber bump stops with a gap per kit instead of
   the hard stop; perhaps progressive springs on some kits.
7. **Adjustable caster and camber plates.** Caster within a range at the alignment shop
   on cars with plates; a camber plate part past the kits' camber range (the Drift's
   outside front upright at opposite lock). Whether more caster also adds trail (today
   the trail is the same on every car) is for the user to decide.

Order: 1 and 2 together (both pose kinematics, one re-check of every car's balance), then
3, 7, 4, 5, 6.

## Every phase

`PROTOCOL` bump, new chassis fields in `fields!` (`catalogue/wire.rs`, `net/protocol.rs`),
the fingerprint re-blessed, the wire bytes re-recorded; new alignment settings in
`CarBuild` re-record the saved fixtures. Re-check every trim's balance (`road_car_balance`,
`balance_by_speed`), the power slide, the drifts and the force feedback; a test bound
moved only with the reason in a comment and the user told.
