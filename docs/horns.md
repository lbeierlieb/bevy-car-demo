# Horns

The user's wishes:
- **A horn slot** on every car but the race car (the Skerry). Several kinds of horn;
  each stock car comes with one (some share a kind), and others can be swapped in.
- **Players get a button** to honk.
- **Traffic honks** with a likelihood matching its temperament (aggressive the most):
  sometimes when something makes it stop or slow down.
- **Answering:** when someone honks nearby, other cars may honk back. Not
  player-specific, but no feedback loop of traffic honking at each other for good.

Read first: "Owning cars and parts" and "Gadgets" in `src/catalogue/CLAUDE.md` (slots,
parts, the catalogue), "Audio" (`src/audio/CLAUDE.md`: synthesis, inside and outside),
the input actions (`src/input/mod.rs`, `src/input/CLAUDE.md`), "Traffic" and its
reference (temperaments, `Shifter::brakes`, waiting, `Driver::blocked`), "Server
authority" (`src/net/CLAUDE.md`). If `docs/player-indicators.md` is done by then, the
horn follows the same path for a control that others see.

## Assumptions (not the user's; names and numbers picked)

### The parts

- **The slot:** a "Horn" slot on every chassis but the Skerry. No mount: any horn fits
  any horn slot.
  - An empty slot is allowed (parts are optional): the button then does nothing.
  - Price 0 € like the other parts for now; a mass of about 0.5 kg.
- **The kinds**, made up, no brands:
  - **Single tone:** one disc horn, about 500 Hz, bright. Vireo, Tessel, Linnet.
  - **Dual tone:** two discs, about 410 and 510 Hz, the usual European car horn.
    Merrow, Aldine, Bothy.
  - **Low dual tone:** two trumpets, about 350 and 440 Hz, fuller. Harlow.
  - **Classic:** an electro-mechanical vibrator horn, raspy, rising at the start.
    Corwin.
  - **Air horn:** three trumpets, loud, a chord. Not on any stock car, only to swap in.
- **Fitting:** at the car workshop like other parts. The parts list offers every
  horn.

### Honking

- **The button:** a new bindable action "Horn", held to honk (the sound lasts while
  held). Default key `N` (free on the keyboard profile; `H` is the quick start).
  Bindable to a wheel button. Listed with the keys, not in the quick start.
- **Server authority:** the horn is part of the player's controls (`snapshot!`), so
  the server knows it. It goes out to everyone in the car's `Motion` (a bit beside the
  lamps' in `Lamps::bits`, which has room), so all players nearby hear it.
- **The sound:** synthesised like the other sounds. Each kind's tones, a quick attack
  and release, a little detune and roughness. Positional, the same propagation as the
  rest, loud (heard about 150 m off), softer in our own cabin as other sounds there.
  The horn kind goes with the car's looks or build, whatever already reaches other
  games.

### Traffic

- **When it honks:** traffic has no parts. Each traffic car gets a horn kind hashed
  from its id (not the air horn; a few aggressive ones might). It may honk when:
  - it has to brake hard (well over comfortable, e.g. over 4 m/s²) because of
    another car or a player;
  - it has waited behind a standing car or player for more than a few seconds
    (`Driver::blocked`, a held give-way past `PATIENCE`), once per wait;
  - someone took its right of way at a junction (it had to brake for a car that
    should have given way).
- **The chance per occasion,** by temperament: calm about 5 %, keen 20 %, aggressive
  60 %. A short toot (0.2–0.4 s); aggressive ones sometimes a long one (1 s) or two
  toots.
- **Answering a honk:** a traffic car within about 40 m that hears a honk that isn't
  itself an answer may honk back once. The chance is half its occasion chance, after
  0.5–1.5 s.
- **No loops:**
  - A honk made as an answer is never answered.
  - A traffic car honks at most once in 20 s.
  - A honk is answered by at most one car.
  So a player's honk gets at most one reply, and traffic's own honks at most one
  reply each.
- **The wire:** traffic's honks go to the games in `Vehicle` like its indicators, the
  kind by the id hash; `PROTOCOL` bump.
- **Who else:** AI racers and the drag strip's bots never honk. Wrecks don't honk.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **The parts:**
   - The slot on every chassis but the Skerry, the five kinds, the stock cars' horns.
   - Tests: every chassis but the Skerry has a horn slot and its stock horn; any horn
     fits any slot; the parts list offers them.
2. **The player's horn:**
   - The action, the control, the `Motion` bit; `PROTOCOL` bump.
   - Tests: held means honking on the server and in another game's view of the car;
     an empty slot is silent.
3. **The sound:** the five kinds, positional, the cabin.
   - Tests: each kind's pitch (the spectrum's peaks near the tones), only while
     honking, gone after the release.
4. **Traffic honking and answering**, with tests:
   - Honks only on the occasions and at the temperament's rate (seeded).
   - Never more often than the cooldown.
   - An answer isn't answered.
   - A crowd of traffic around one honk produces at most one answer: no loop over a
     long run with many cars.
5. **Screenshots** aren't much use for sound. Instead, an ignored test that writes a
   WAV of each kind into the scratchpad, for the user to listen to.
6. **Notes:**
   - The parts in the catalogue notes, the sound in the audio notes, traffic's rules
     and numbers in the traffic notes and reference, the key in the input notes.
   - Backlog: tuning by ear.
   - Delete this plan.
