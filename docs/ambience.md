# Plan: ambient sound

The world is silent except for cars, sirens, water and the helicopter. This plan adds a
background that follows where the camera is and the time of day:

- wind over open land
- birds in forests and over fields by day
- crickets in meadows at night
- church bells striking the hours
- (later) a distant motorway's hum

## Assumptions

- **Synthesised, like every sound in the game.** No recordings: no assets, no licences,
  nothing added to the ~28 MB wasm. It works as `audio/water.rs` and
  `audio/effects.rs` do: a `Decodable` synth with atomic cues that the game sets and the
  synth glides towards.
- **Only in the game, no server.** Nothing is sent, no `PROTOCOL` bump, no physics. It
  runs in the sandbox app only (not the editors, not the server).
- **What's around is sampled from the map:**
  - `Terrain::land_class` on a grid around the camera gives the shares of forest, field,
    meadow and water within ~60 m, and how open the land is within ~200 m;
  - houses nearby (`Terrain::buildings`) mark villages;
  - churches are `BuildingKind::Church`.
  Sampled twice a second, smoothed over ~3 s.
- **Day and night come from `grade::Darkness`.** With the time of day off (or
  post-processing off) it's always day: birds, no crickets.
- **Bells strike by the local wall clock** (the hours, with the quarters on a higher
  bell, as many Franconian churches do), not by the day cycle. A cycled day is a few
  minutes long, which would make the bells ring constantly. User's call: tie them to
  the cycle instead, or ring only at noon and evening.
  - Heard from the nearest church within ~1.2 km, placed and dulled with distance like
    other cars' voices.
  - Not at night (22–7 h), as is common.
- **Inside the car (the driver's view)** everything goes through a cabin low-pass and
  about −12 dB, like the other outside sounds. Nothing ducks under the engine: it masks
  the ambience as it would.
- **Its own volume** under the master volume: a new `SoundSettings::ambience` (0–1,
  default 0.6), with a slider in the central menu's sound section, kept in `sound.cfg`.
  0 turns the synth's work off.
- **Not tuned by ear by me:** levels are measured from renders (as in
  `src/audio/NOTES-reference.md`); the user tunes by ear.

## The layers

1. **Wind:**
   - pink noise, band-passed around 300–600 Hz;
   - slow gusts: a random walk over 3–10 s;
   - a whistle band added in strong gusts;
   - level rises with openness and height above the surroundings, drops in forest (where
     a leaf rustle replaces it: high-passed noise gated by the gusts);
   - stereo from two uncorrelated noises.
2. **Forest birds** (day, by forest share): calls from a small procedural repertoire:
   - FM chirps (2–6 kHz sweeps of 50–200 ms);
   - trills (a note repeated 10–20 times a second);
   - two- or three-note whistles.
   Each call gets a random bird position (pan, distance gain and low-pass) and a random
   pause. At most 6 at once. A bird keeps its song for a while, so it sounds like a few
   birds, not noise.
3. **Field birds** (day, by field and meadow share): a high, long warbling song from
   above (lark-like), one or two at a time, rare.
4. **Crickets** (night, by meadow and field share): pulses around 4–5 kHz in chirps of
   3–5. Several crickets slightly detuned and out of step, more the more meadow there is.
   None in forest or villages.
5. **Church bells:** additive bell partials (hum, prime, minor third, fifth, nominal at
   about 0.5, 1, 1.2, 1.5 and 2× with their own decays, the hum longest). One strike per
   hour on the low bell, quarter strikes on a higher one, ~2.5 s apart, ringing over
   each other.
6. **(Later) traffic hum:** low-passed noise near motorways and primary roads. This needs
   the road class in the map file, which the road-markings plan adds.

## Steps (one commit each)

1. **`src/audio/ambience.rs` with the synth and its cues;** wind only, sampled from the
   map. The `SoundSettings::ambience` setting and its slider.
2. **Birds** (forest, then field).
3. **Crickets,** with `grade::Darkness`.
4. **Church bells,** placed at the nearest church.
5. **Cabin filtering** for the driver's view (reuse what `hear_others` uses).
6. **Notes:** an "Ambience" section in `src/audio/CLAUDE.md` (cues, constants, what
   picks each layer). Renders and levels go into its `NOTES-reference.md`. The backlog's
   water item (no lapping) stays, and could join this synth later.

## Tests

- Unit:
  - the land shares around a known Gerach spot (in the forest: forest share > 0.8);
  - the bells strike 3 times at 15:00 and 2 quarters at 14:30;
  - nothing strikes at 23:00;
  - with `Darkness` 1 there are no birds, and crickets in a meadow;
  - with ambience 0 or sound off, all samples are silent;
  - no sample-to-sample jump larger than a threshold when cues change suddenly (no
    clicks).
- An ignored `write_ambience_wavs` renders 20 s per place and time (forest day, field
  day, meadow night, village at a full hour, in the cabin) for the user to listen to,
  with their levels written into the reference.
- Cost: synth time per second of audio, natively and estimated for the web, next to the
  engine synth's (in the reference). Budget: well under the engine's.

## Risks

- Synthesised birds can sound like toys. The repertoire is small on purpose and easy to
  swap; recordings remain the fallback if the user wants them (a licence and wasm size
  question).
- Too loud or too busy over a long drive. Ambience stays well below the engine, the
  default volume is 0.6, and the slider is there.
- The web's audio worklet budget: measure there before adding layers past wind and
  birds.
