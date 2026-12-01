# Plan: fuel injectors and knock sensors

The user's wish: injectors and knock sensors as real parts in the game.

## What the model has today

- **Fuel:** the ECU commands a fuel mass per cylinder and cycle, and the engine gets
  exactly that. There's no injector, so no limit.
- **Injectors in the logs:** the logs show an *implied* injector (`logs::implied_injector`,
  sized so the factory engine flat out runs 80 % duty, 0.9 ms dead time). It's only for
  display: a duty over 100 % shows red but doesn't starve the engine.
- **Knock:** `cycle.knock` is the spark advance past the knock limit (degrees). It
  damages the head gasket and pistons (see "Damage"). The ECU never hears it: the
  factory tunes simply stay under the limit, and a bad tune knocks until something
  breaks.
- **The knock limit** shifts with charge temperature, coolant and octane
  (`maps::knock_limit_shift`), not with the mixture.
- **Engine-side sensors** are a slot already: "Lambda sensor" (narrowband, wideband) in
  `catalogue/parts.rs`.

## Assumptions

### Injectors

1. **A slot, "Injectors",** on every engine: one part is a set for all cylinders, like a
   cam. Each set has a flow (cc/min at the rail's pressure) and a dead time.
   - **Factory sets:** one per engine version (`injectors.<code>`), at the size the logs
     imply today (B16 138 cc/min … D23T 625).
   - **Tuning shops** sell 240, 310, 440, 550, 750, 1000 and 1300 cc/min sets. Dead time
     grows a little with size (0.9 → 1.2 ms).
2. **The physics:** an injector can't stay open longer than one engine cycle (two
   revolutions). The fuel delivered is flow × (pulse − dead time), with the pulse capped
   at the cycle.
   - Past 100 % the engine gets less than the ECU asked for, so it runs lean: less
     power and a hotter exhaust.
   - The rail's pressure follows the boost (a boost-referenced regulator), so the flow
     doesn't drop under boost. The fuel pump's supply stays as it is (`fuel.rs`).
3. **The ECU's idea of the injectors:** the ECU works out each pulse from the fuel it
   wants and the injectors it *thinks* are fitted.
   - **A locked stock ECU** always thinks the factory set is fitted. Bigger injectors on
     a stock ECU run rich (by the ratio of the flows). The closed loop trims that out at
     part throttle, up to `Ecu::trim_limit`. At full throttle it stays rich.
   - **A programmable ECU** has "Injector flow" and "Dead time" in its tune (a dyno
     page, next to the rev limiter). The player types in what's on the box; the part's
     description says it. A wrong number puts the whole map off.
   - Tunes save it as an `injectors <cc/min> <ms>` line. Older tunes without it take the
     engine's factory set.
4. **The carburettor** doesn't use the slot.
   - The F47 comes with the slot empty.
   - Fitting the fuel injection conversion (`ecu.efi-8`) to an engine with no
     injectors is refused, with a message that it needs injectors ("Fit injectors
     first": tuning shops sell them), like the existing refusal of an ECU with too few
     cylinders.
   - A programmable ECU with no injectors won't start the engine.
5. **The logs** read the fitted set and the pulse the ECU commanded, instead of the
   implied injector. Duty over 100 % now really runs lean. The channel numbers stay as
   they are.

### The mixture and knock

6. **Rich mixtures resist knock** (fuel cooling the charge), lean ones knock sooner: the
   knock limit gains about 1.5° per 0.1 λ richer than 1, and loses the same leaner.
   - At λ = 1 nothing changes. The factory tunes run λ ≤ 1 at load, so they only gain
     margin and no factory engine knocks more than today.
   - Without this, injectors that run out would only cost power. With it, running out
     at boost knocks, as it does for real.
   - It's a universal curve, live, so no re-bake.
   - **This touches every engine, so it's its own commit, with the measured changes
     listed** (user's veto possible: drop it and lean only costs power and heat).

### Knock sensors

7. **A slot, "Knock sensor"** on every engine: none, or a piezo sensor on the block.
   - **Factory:** fitted on the engines whose stock ECU does knock control (the K
     family, the D and H families, the B16R). The B16 (an 80s eight-valve) and the
     carburetted F47 have none.
   - Tuning shops sell the sensor.
8. **What the sensor hears:** knock above a threshold. The threshold rises with rpm,
   because the engine's own mechanical noise grows: about 0.5° past the limit at
   2000 rpm, about 2° at 7000. Light knock at high rpm goes unheard. This is
   deterministic (no random noise), so replays stay exact.
9. **Knock control (the ECU):** when the sensor hears knock, the ECU pulls the spark
   back by a step (3°) at once. It then gives back 0.5° every 0.5 s while no knock is
   heard, up to its spark map, pulling at most 10°.
   - It's one retard for the whole engine, since the model is one mean cylinder.
   - The engine still knocks (and takes damage) during the event, until the retard
     brings it under.
   - It's new ECU state, so it goes into the engine's `snapshot!` list.
   - **A locked stock ECU** with a factory sensor does it with factory settings.
     Without a sensor, or with a sensor the ECU can't read (the B16's stock ECU, the
     carburettor), nothing happens.
   - **A programmable ECU** uses a fitted sensor. Its tune holds on/off, sensitivity,
     retard step, recovery and most retard.
     - Sensitivity moves the threshold: too sensitive and the engine's mechanical noise
       at high rpm counts as knock, so the ECU pulls spark for nothing. Too dull and real
       knock goes unheard. That's the trade-off the tuner sets.
10. **Where it shows:**
    - The dyno's readings show the knock retard next to the knock.
    - The logs get new channels "Knock retard" (°) and "Knock heard" (on or off), as
      new channel numbers (old logs still read).
    - The existing "Knock" channel stays the engine's true knock, as the dyno shows it.

### Everywhere

11. **Saved cars:** two new slots change the shape of the parts tree, so saved cars get
    a new `saved.rs` version. Older cars get their engine version's factory injectors and
    knock sensor in the new slots. The fixtures in `catalogue/testdata/saved` keep loading.
12. **`PROTOCOL`** is bumped. Prices stay 0 €.

## Phases

1. **Injectors:**
   - the slot, the factory and shop sets, the delivery cap in the engine;
   - the ECU's injector data (stock: factory; programmable: the tune's) and its page at
     the dyno;
   - the refusal rule for the EFI conversion, the logs reading the real set, the saved
     version.
   - Tests:
     - every factory engine is unchanged with its factory set (power within 0.5 %);
     - a B16T on the B16's injectors runs lean at full boost;
     - 440s on a stock K20 run rich at full throttle and are trimmed out at part throttle;
     - a programmable ECU told the right size matches the factory mixture;
     - an F47 can't take the conversion without injectors;
     - old saved cars load.
2. **The mixture in the knock limit.** Tests:
   - no factory engine knocks more than before;
   - lean at boost knocks.
   List the measured changes.
3. **Knock sensors and knock control:**
   - the slot, the threshold, the retard, the factory settings and the programmable
     page;
   - the dyno's readout and the logs' channels.
   - Tests:
     - an over-advanced K20 knocks, the sensor hears it, the retard brings it under
       within a second, then the spark creeps back;
     - the same engine without a sensor keeps knocking;
     - a too-sensitive setting pulls spark at high rpm without knock;
     - replays stay bit-identical.
4. **Notes, backlog, this plan deleted.** Shots: the injector page and the knock
   settings at the dyno, and a log of a knock event.

## Not in this plan (backlog)

- Short pulses not being linear (big injectors idling poorly), injector wear or
  clogging.
- Knock control per cylinder, fuel pressure as its own sensor and regulator part, a
  bigger fuel pump as a part.
- The carburettor's own limits (jets running out of flow at high boost: carburettors
  and boost don't meet in the game).
