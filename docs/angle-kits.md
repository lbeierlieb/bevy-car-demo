# Plan: steering knuckles for more steering lock

More steering lock for drifting, as a part: a steering knuckle at each front corner, next
to the brake (the knuckle is what the caliper bolts to on a real car). Standard knuckles
give the chassis' lock as today; modified ones (the steering arm's tie-rod pickup moved
closer to the steering axis) turn the wheels further for the same rack travel.

## Decided (user's decisions)

- **Keep it simple:** one new slot per front corner beside the brake, "Steering knuckle",
  and two parts: standard and modified. No new arms on the subframe and no steering
  rack slot for now (both are ideas in the backlog, see the end).
- **Drifting is for the steering wheel.** Keyboard and gamepad steering are tested
  briefly with the modified knuckles but not tuned for them. If they can't handle the
  extra lock, that's accepted: those players shouldn't fit the parts. Nothing stops them;
  the part's description says it's made for steering wheels.

## How steering works now

- Lock is one number per chassis, `Chassis::max_steer` (`src/catalogue/chassis.rs`),
  copied into `CarSetup::max_steer` (`car.rs`); the Harlow has 0.52 rad (about 30°),
  the others 0.50–0.58.
- Both front wheels turn by the same angle (`sim.rs`: `c.steer * setup.max_steer`, plus
  static toe): parallel steer, no Ackermann. The upright turns about the kingpin axis
  through its ball joints (`suspension.rs`, `Geometry::pose`), so steering lifts the car.
- The steering wheel's whole rotation (`WheelConfig::range`) is the car's full lock: the
  ratio is the range over the lock. More lock in the same rotation is a quicker ratio,
  which is what a shorter steering arm does on a real car. So nothing changes on the
  input side.
- `max_steer` is read by the AI drivers (`events/ai.rs`), the handling tests
  (`sim/handling.rs`), the step's controls (`sim.rs`) and the fixtures (`fixtures.rs`).
  All of them follow a different value without changes.

## The parts

| Part | id | Lock | Sold by |
|---|---|---|---|
| Standard steering knuckle | `knuckle.standard` | the chassis' `max_steer` | car workshops |
| Modified steering knuckle | `knuckle.modified` | the chassis' × 1.5 (Harlow about 45°) | tuning shops |

- They fit any car (no mount), as a factor on the chassis' own lock. Real modified knuckles
  are made per car, but one factor keeps every car's character.
- A small mass each (standard 3 kg, modified 3.5 kg), counted at the corner like the brakes'.
  No wear.
- Both front corners take the same kind: the per-axle rule is "the left one counts", so
  a car with one modified knuckle is refused (`fitting::finish`, like the big brake kit's
  rim check) or the shop fits them as a pair. Copy whatever the brakes do.
- Factory cars get standard ones. Saved cars without the slot get the standard knuckles
  when loaded, as the diverter valve did (a new required slot is filled with its first
  part; no `saved.rs` bump).

## Steps

1. **Catalogue.**
   - Add `Kind::Knuckle` and `Does::Knuckle { lock: f32 }` (a factor).
   - Add the "Steering knuckle, front left/right" slots beside the front brakes in the
     shell's slots (`catalogue/items.rs`, the loop over `items::CORNERS`).
   - Give trims standard knuckles in their trees.
   - `CarSetup::max_steer` = chassis lock × the left front knuckle's factor (where the
     setup is built from the item tree, `items.rs`).
   - Wire format (`catalogue/wire.rs`) and the catalogue's hash, if they list kinds.
   - Bump `PROTOCOL` if a message's content changes.
   - Tests: a Harlow with modified knuckles has 1.5× lock; a mixed pair is refused;
     a saved car without the slot loads with standard knuckles.
2. **Shops.** Car workshops sell `knuckle.standard`, tuning shops `knuckle.modified`:
   Gerach's lists (`assets/shops.cfg`) and Dresden's (`assets/dresden/shops.cfg`). Also
   update `dresden_shops_sell_their_whole_category` so it still proves each shop sells
   its whole category. Shops' fitting screens show the part like any corner part (check
   the bay view, `garage/bay.rs`, draws nothing odd for a new corner slot).
3. **Physics at 45°.**
   - Check the suspension pose and the steering moments (`sim/steering.rs`) at full
     modified lock: the car's lift from kingpin inclination, the force feedback's sign
     and size, nothing jumping at the ends.
   - Tests:
     - Parking-lot full lock at walking pace, both ways: the car turns tighter by about
       the expected radius and stays on its wheels.
     - The Harlow's power slide (`sim/handling.rs`'s `power_slide` driver) with modified
       knuckles catches a deeper slide than with standard ones.
     - Replays stay deterministic (the setup comes from parts on both sides, so no new
       snapshot state; confirm).
   - Keyboard and gamepad: try once (a shot or a test with key steering at speed) and
     write down what happens. Don't tune for them.
4. **Force feedback weight (optional, try last).** A shorter steering arm makes the real
   wheel heavier (less leverage). Try scaling the force feedback by the knuckle's factor
   and see if it feels right in the user's wheel. Leave it out unless it's clearly better
   (the user tests: say what to compare).
5. **Notes.**
   - `src/catalogue/CLAUDE.md`: the slot, the parts, the lock rule.
   - `src/physics/CLAUDE.md`: lock now comes from the knuckles × the chassis.
   - README's parts list, if it lists corner parts.
   - Backlog: full angle kits as new arms on the front subframe (a "Front arms" slot,
     per linkage, more caster: `MECHANICAL_TRAIL` per car), and a steering rack slot (lock
     spacers, steering ratio). Then delete this plan.

Each step is its own commit. Run `bash tools/dev/check.sh` before each. Step 2 touches
`assets/dresden/shops.cfg`, so it waits until Dresden's shop list is on `main`.
