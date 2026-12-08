# Calmer hard crashes

User's report: in really hard collisions a car sometimes flies off and tumbles very
fast, and further collisions make it faster still. The user's wish: limits on speed and
spin that apply only in such fast, chaotic collisions, so the simulation doesn't blow
up.

Rules to read first: "Collisions" in `src/physics/CLAUDE.md` and "Collisions: details"
in its `NOTES-reference.md` (`physics/collision.rs`, `obstacles.rs`,
`sim::collide_cars`). The guard against a state that is no longer finite is
`Shadow::recover` (`net/shadow.rs`).

## Assumptions (not the user's)

- **Find where the energy comes from before capping anything.** A collision should
  never leave two bodies with more kinetic energy than before. Likely sources:
  - pushing boxes apart (penetration resolved as velocity);
  - impulses applied at several contact points one after another without
    accounting for each other;
  - a box wedged between the ground and a house or another car;
  - a large angular velocity carried into the next contact.
  Fix the source where it's clear: e.g. separate positions without adding velocity,
  cap how fast boxes are pushed apart, restitution only on the closing speed.
- **The caps, as a safety net only:**
  - **No energy from a contact:** after a car's contacts in a step, its kinetic
    energy (linear and rotational, relative to what it hit for a car) is no more than
    before. If it is, scale the change down.
  - **Spin limit after a hard hit:** after a contact with a speed change over
    `HARD_HIT` (about 8 m/s), the body's angular velocity is held under `MAX_SPIN`
    (about 2 turns a second, 12.5 rad/s) for as long as it's in the air or in
    contact. A real car tumbling at speed turns about 1–2 times a second.
  - **Never in normal driving:** handling, jumps, kerbs and rolling over slowly are
    untouched. Existing physics tests must pass unchanged.
- **Determinism:** the caps are part of the simulation, so the game's prediction and
  the server agree. Any state they need (e.g. "after a hard hit") goes into the
  `snapshot!` list; `PROTOCOL` bump if the wire changes.
- **Traffic's wrecks** (a loose `RigidBody` in `traffic/`) get the same caps if they
  use the same contact code. Say so either way.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Reproduce in tests:**
   - A car into a house at 150 km/h, a head-on between two cars at a combined
     250 km/h, a car landing on its roof against a wall, and a car wedged between
     two others.
   - Log the kinetic energy and spin before and after each contact step.
   - Find the steps that add energy and why.
2. **Fix the source(s)**, with the tests asserting no energy gained beyond a small
   tolerance.
3. **The safety caps**, with tests:
   - The caps hold in the chaotic cases.
   - They never act in normal driving (a test driving the existing handling cases
     with a counter of cap activations at zero).
4. **Screenshots or a short sequence** of a hard crash before and after, if a shot can
   stage one cheaply (`PLACE` with a speed into a house).
5. **Notes:**
   - The rule and constants in "Collisions" (`src/physics/CLAUDE.md`), the numbers in
     the reference.
   - Delete this plan.
