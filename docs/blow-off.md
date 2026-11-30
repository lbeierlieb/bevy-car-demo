# Plan: the diverter valve's sound, and a vented blow-off valve

Asked for by the user: turbo cars make a sound when the throttle shuts on boost. Every
turbo gets the factory recirculating valve's quiet whoosh, and tuning shops sell a vented
blow-off valve, the loud "pssh".

## Where it stands now

- Physics: every turbo kit fits a diverter valve (`Turbo::diverter`, a `Diverter`: area,
  opening pressure and span; `TurboKit::fit`). `Engine::tract_inflow` works out the air it
  lets out each step (boost over manifold pressure opens it) and lets it back to the
  compressor's inlet. That flow isn't kept: nothing outside the step knows the valve is
  open. Superchargers have a bypass valve of their own (`Supercharger::bypass`).
- Sound: the turbo whistle follows the shaft speed (`EngineRun::turbo_speed`). There's no
  sound from the valve ("No diverter pssh" in the audio notes). `EngineRun` is what other
  cars' sounds are made from, sent over the network.
- Engine parts: car-side engine parts like the intercooler are slots in the parts list
  (`catalogue/parts.rs`, `needs_turbo`), kept with the car (`CAR_SLOTS`).

## Assumptions

1. **Two valves.** Stock: the recirculating diverter valve every turbo has now (the
   factory D23T's and every turbo kit's). Aftermarket: a vented blow-off valve, sold at
   tuning shops. No-valve compressor flutter is not part of this (backlog).
2. **A slot of its own**, "Diverter valve", next to the intercooler (`needs_turbo`, kept
   with the car, a workshop job). Its stock part is the recirculating valve. The vented
   valve is a part changing one thing: where the air goes.
3. **Physics:** the vented valve lets the air out to the open air instead of back to the
   compressor's inlet (a `Diverter` field). The difference to the engine is tiny, a
   little faster shaft spin-down. No rich stumble on lifting: the ECUs here meter by
   speed and density, not by an air-flow meter, and on such cars a vented valve doesn't
   upset the mixture.
4. **Superchargers keep their bypass** as it is, silent (recirculating, as real ones
   are). The new slot is turbo-only.
5. **The sound follows the air the valve lets out**, kept by the engine each step (a new
   state field, so it goes into the `snapshot!` list) and sent with the other engine
   readings (`EngineRun`), so other cars' valves are heard too. `PROTOCOL` bump.
   - Recirculating: a soft whoosh, low-passed noise, quiet, heard mostly inside the car.
   - Vented: a loud hiss, high-passed noise with a short sharp start, heard outside and by
     others, as loud as the exhaust at idle or more.
   - Both scale with the flow, so a big lift on high boost is loud and a small one is a
     puff. Twin turbos (the H50's turbo manifold) sound as one valve per turbo.
   - Not tuned by ear yet, like the rest of the sound: levels set by comparison with the
     whistle and the exhaust, rendered to WAV for the user.
6. **Wear and price:** no wear; 0 € like everything.
7. **Saved cars:** a new slot in the engine parts list must load old saved cars and
   fixtures with the stock valve (check how the intercooler slot's place is used;
   `saved.rs` version bump only if the tree's shape changes).
8. **Looks:** nothing drawn for the valve (the intercooler's piping isn't drawn either).

## Steps

1. **Physics and slot**: the `Diverter` field for venting, the "Diverter valve" slot with
   stock and vented parts, the vented flow kept per step (in the snapshot), tests: the
   vented valve lets out what the stock one does, the engine's numbers unchanged
   (fixtures fingerprint the same, no re-bake: the diverter is not in the maps'
   fingerprint), old saved cars load with the stock valve.
2. **Network**: the flow in `EngineRun` (and wherever traffic and the showroom fill it:
   none for them), `PROTOCOL` bump.
3. **Sound**: the whoosh and the hiss in `audio.rs`, from the flow and the valve kind (the
   kind in `ExhaustSound`, read from the built engine like the turbos), for the driver
   and for other cars. Tests: silent without a turbo, silent with the throttle open,
   louder vented than recirculating, louder with more flow. WAVs of a D23T lifting off
   on boost with each valve.
4. **Shops and notes**: the vented valve at tuning shops (`assets/shops.cfg`), the audio
   notes ("No diverter pssh" replaced), the catalogue notes (the new slot), backlog
   (compressor flutter without a valve); this plan deleted.
