# Notes: Audio

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/audio/`; keep it up to date.
Reference in `src/audio/NOTES-reference.md`: rendering sounds to WAV and measuring them, measured levels, the headless-browser audio check; read it when changing how anything sounds.

## Audio

All constants are at the top of `audio/mod.rs` (the effects', water's, helicopters' and ambience's at the
top of their files); none are tuned by ear yet (the user judges by
ear; levels are measured from the renders, see "Listening offline").

**Engine pulses.** The layout (`families::Layout`) sets how many pulses a cycle has and
which bank's exhaust each goes down (`audio/mod.rs`, `sound`): a cross-plane V8's banks fire
unevenly, a flat four's pulses bunch up through unequal headers, the odd-fire V10
(`Layout::OddFireV10`, the R-series, common crank pins) fires 54° and 90° apart in turn
(`Sound::late`: each firing's lateness in firing intervals); the rest fire evenly.
Inline engines have one exhaust (no panning). Measured levels to compare: the reference.

- A pulse lasts a crank angle (20° up, 70° down); each cylinder has a fixed strength and
  lateness (`CYLINDERS`: the lope); the pulse runs through three pipes as delay lines
  (`Tube`: header, front pipe, tailpipe; inverted reflections from the muffling, losses
  above `PIPE_LOSS`) before the broad resonances. The front sharpens with load (20° to
  4°), and what's above 1 kHz bypasses the broad resonances (`BRIGHT`, set by the
  muffling; the stock exhaust counts as ~0.89 muffled).
- Tried and dropped: steepening in the header as a pressure-dependent delay (skipped
  samples lost the pulse's peak).
- Loudness from the gas: each pulse's strength is displacement per cylinder
  (`EngineCharacter::displacement`, in `Looks`) × fill (`Drivetrain::fill`, air per cycle
  over displacement, above 1 on boost; sent as `EngineRun::fill`; the 0–1 tone load is
  `drivetrain::firing_load(fill)` on the receiver; traffic and the showroom send
  `fill_for(load)`). `CYLINDER` (0.5 L at full fill = strength 1) leaves the big engines
  room under the limiter.
- The exhaust hardware colours it (`ExhaustSound::of`, parts compared with the stock ones
  for the engine's size): silencer and cat muffle (level, upper resonances; straight pipe
  loud and rasping), bore (deeper, louder), header length (a quarter-wave resonance), a
  turbine (smeared, quieter pulses).
- Turbo whistle: band-passed noise (Q 4) centred at 1 Hz per shaft rev/s, level ∝ share
  of its limit², more under load. No overrun pops (fuel cut leaves nothing to burn).
  Everything reads the built engine (`EngineCharacter::of`, traffic's powertrain), so a
  factory turbo (the D23T's) whistles like a fitted one (`a_factory_turbo_whistles`).
- Diverter valves (`EngineVoice::valve`): from the air the turbos' valves let out
  (`Engine::diverted`, sent as `EngineRun::diverted`; traffic and the showroom send
  none) and their kind (`ExhaustSound::vented`, from the built engine). Level ∝ (air per
  valve / `VALVE_FLOW` 0.2 kg/s)², capped at 1.5: the D23T lifting at 1 bar dumps
  ~0.28 kg/s, falling to 0.1 within half a second as the shaft spins down (the
  compressor keeps pumping round the open valve), so a sharp start that dies. One
  uncorrelated valve per turbo (two √2 as loud). Recirculating (stock): a broad noise
  band at 450 Hz (Q 0.6), `WHOOSH`, rising over 30 ms, 0.4 of it outside the car (it
  blows back into the intake), all of it from the driver's seat; other cars' at the
  outside share. Vented blow-off: a band at 4 kHz (Q 0.8), `HISS`, rising over 3 ms with
  a crack (twice as loud at the start, dying over 30 ms); the cabin's low-pass keeps
  most of it out inside. Both die over 80 ms. Nothing without a turbo, nothing with the
  throttle open (the valve is shut: `the_diverter_lets_the_boost_out_on_lifting`); a
  supercharger's bypass is silent. Levels against the exhaust and the whistle: the
  reference; WAVs: `write_blow_off_wavs`.
- Dual exhausts: the right bank's pulses arrive `RIGHT_DELAY` (1 ms) later, which is
  what keeps a cross-plane V8's half orders (the burble) in the mono sum; it also notches
  500 Hz there (half as deep per ear), where the firing order sits at the redline of the
  H50 (7500, 8 cylinders) and the R80 (6000, 10): measured in the reference.
- The F47 (the Corwin's pushrod V8 on its carburettor) is the same cross-plane V8 voice,
  checked clean to its 5800 redline (reference); a 4-barrel's intake roar isn't modelled.

**Other cars** (`hear_others`): any car with `Looks` and `Motion` that isn't a `Car`,
the nearest `VOICES` (6) within `HEARING` (150 m; heard from 135 m so one at the edge
doesn't flicker), each an `AudioPlayer` on a `Voice` entity (fading out over 0.2 s when
dropped). Same synth, placed by `Targets::place`: mono, panned from the camera (constant
power), as loud as our own at 6 m falling with 1/distance (faded out over the last
fifth), low-pass from 10 kHz at 6 m falling with √distance, Doppler (engine time scaled
by 343/(343 − closing speed), closing speed smoothed 0.1 s, capped 100 m/s; the rule by
distance of everything heard from the camera is `placing.rs`: `Reach`, `doppler`,
`keep_slots`, each sound's numbers its own). Runs in
PostUpdate after transform propagation (shot cameras move in PostUpdate). The engine
comes from the car's latest state, delay and all, never predicted (user's decision:
real sound is late too).

**Sound effects** (`audio/effects.rs`, a second synth with the same sound setting), all
but the water's, the helicopters', tires bursting and horns for the driven car only (`Motion` has no slip, so
no other cars' squeal or crashes):
- tire squeal per wheel (noise band ~780 Hz, two overtones, wobble and flutter, pitch
  rising past the peak) from combined slip relative to the peak (from 0.55, full at
  1.4), tread sliding speed, load, surface (asphalt; cobbles half, unpaved none); half
  level, swelling over 0.25 s (scuff first)
- gear grinding while an H-shifter's lever is in a gate whose gear can't go in
  (`Drivetrain::grinding`) and 0.3 s on a refused reverse by key
- the race countdown trumpet (`racing::countdown`: G4 at 3, 2, 1, C major at the green;
  `Effects::call`)
- crashes from `Car::knocks` (body speed change from houses, trees, fences, cars, the
  ground; taken every frame by `effects::cue`): 1 m/s in a frame is a crash, 15 the
  hardest, glass from 0.45; knocks kept up while moving scrape; so does a bare rim on
  the road (`RIM_SCRAPE` of a full scrape at `SCRAPE_SPEED` and its nominal load, the
  louder of it and the body's), which doesn't squeal
- the starter while cranking (motor geared 12:1; spins down over ~0.5 s when let go);
  an engine lacking a part only cranks (compressions, never firing), a car without one
  is silent (`Drivetrain::cranking` false)
- water (`audio/water.rs`, mixed in before the cabin): unlike the rest, every wading car
  heard (from `wading::Wade`, so other players' and AI too; nothing sent), within
  `HEARD` 80 m, as loud as ours within 6 m, falling with 1/distance, panned. A splash per
  wheel going in (`Wade`'s splash × the distance's volume; six at once, the quietest
  replaced): a noise band falling 2.4 kHz → 450 Hz over 0.22 s, dying over 0.05–0.25 s,
  a plunge (sine 150 → 55 Hz), then 3–12 bubbles (sines rising half their pitch while
  they ring 12–45 ms; lower for big splashes) and drops over 0.6 s. The rush of the
  nearest three wading cars (`rush`: the wheels' mean `wake`^0.7): a swash band at
  380 Hz and a hiss rising 1.4 → 3.2 kHz with the speed, surging (2.5 Hz random walk,
  ±55 %), gurgling bubbles. Levels (`write_water_wav`, outside): full splash RMS 0.13
  over 0.6 s, peak 0.69; rush 0.01 (2 m/s, 15 cm) to 0.10 (16 m/s, 50 cm); a pulling
  engine is 0.23–0.34. Tests `a_splash_sounds_once_harder_the_stronger_and_dies`,
  `the_water_rushes_louder_the_faster_and_deeper`.
- helicopters (`audio/heli.rs`, mixed in before the cabin): every `Heli` on screen
  (rescues, the hunt's; nothing sent), the nearest `SLOTS` (3) within
  `HEARD` 1.5 km, each kept in its slot while heard; one shrunk by `keep_in_view` is put
  back on its line of sight. As loud as at `NEAR` 20 m within it, 1/distance beyond,
  low-pass 12 kHz × (20/d)^0.7, Doppler and closing speed as the engines', panned.
  Rotors keep their speed (`heli::ROTOR_RATE`, `TAIL_ROTOR_RATE`, shared with the
  model): per blade passing (4 blades, ~26 Hz; strengths `BLADES` differ, so the turn
  is heard) a raised-cosine wop with a 550 Hz noise swish; blade slap (a 0.4 ms
  derivative-of-Gaussian crack each pass) from `slap`: 0.15 always, up to +0.7
  descending (3 m/s), +0.35 pushing (6 m/s², from the smoothed velocity), +0.3 speed
  (50 m/s), +0.15 with a car on the cable. Tail rotor buzz (2 blades, ~60 Hz, six
  harmonics), turbine whine (5.8 and 3.9 kHz) and hiss (2.3 kHz), exhaust roar (noise
  under 140 Hz). Levels (`write_heli_wav`, `HELI_WAV=path`): hovering at 20 m RMS 0.17
  (peak 0.88), the hunt's at 50 m 0.07, a pass at 40 m/s 30 m off 0.055, at 800 m
  0.004; slapping hard the peaks reach 1 (the effects' `tanh`). Tests
  `a_helicopter_is_heard_louder_near_and_duller_far`,
  `its_blades_beat_at_their_rate_and_slap_when_it_descends`.

- tires bursting (`audio/flats.rs`, mixed in before the cabin): every car's, ours and
  others' (from `Motion`'s wheels' `flat`, sent as a bit each beside the lamps' bits; a car
  first seen flat doesn't bang), within `HEARD` 200 m, as loud as ours within 6 m,
  falling with 1/distance, panned, three at once: a 1.5 ms crack of noise (`CRACK`), a
  boom 110 → 45 Hz dying over 0.09 s (`BOOM`), a hiss at 3 kHz dying over 0.35 s
  (`HISS`); RMS 0.12 over 0.5 s, peak 1.0. Our car driven on a flat flaps (the loudest
  flat): a thump (85 Hz) and a slap (420 Hz) rung by a 4 ms click once a wheel turn, a
  rumble under 160 Hz, full from 15 m/s (`FLAP` 0.25: RMS 0.058 at 20 m/s, 0.003 at 3).
  A gamepad rumbles at our burst as at a crash of 0.6 (`rumble.rs`). Test
  `a_tire_bursts_with_a_bang_and_a_flat_flaps_with_speed`.
- horns (`audio/horns.rs`, mixed in before the cabin, so softer from the driver's seat
  as the rest): every car honking (`Motion::lamps.horn`, our car too; its kind
  `items::Horn::of` its `Looks`' tree, none silent), the nearest `SLOTS` (4) within
  `HEARD` 200 m, each kept in its slot while it honks; as loud as ours within 6 m,
  1/distance beyond (faded over the last fifth), low-pass 12 kHz × √(6/d), panned; no
  Doppler. A tone per horn pitch: a sine driven into `tanh` (`Voice::drive`, more is
  raspier) through the horn's resonance (`Voice::resonance`), drifting 0.4 % (`DRIFT`),
  level roughness (`ROUGH`), the tones adding in power; attack 12 ms, release 40 ms.
  Kinds (`voice`): single 500 Hz (resonance 2.4 kHz); dual 410 + 510 (2.1 kHz); low dual
  350 + 440 (1.3 kHz); classic 330, rising from 0.55 of it over 0.3 s, buzzing at half
  its pitch (`buzz`); air 330 + 415 + 494, a major chord, 1.5× louder. `LEVEL` 0.6: RMS
  at 6 m single 0.21, dual 0.20, low dual 0.19, classic 0.24, air 0.34. Not tuned by ear.
  Tests `each_horn_sounds_its_tones_only_while_it_honks` (Goertzel at the tones against
  below them and 4 % off; silent after the release),
  `a_horn_far_off_is_quieter_and_duller`; WAVs: `write_horn_wavs` (ignored,
  `HORN_WAVS=dir`: `horn-<kind>.wav`, a toot, a long honk, at 15 m and 60 m).
- the indicator relay (our car only, from the driver's view only: user's decision):
  `effects::relay` follows the lamps as `night` blinks them (`blink_lit` on our car's
  `Motion::lamps`), a tick (`RELAY_TICK`: 2.3, 4.7, 0.9 kHz rung) as they light, a tock
  (`RELAY_TOCK`: 1.5, 3.4, 0.65 kHz) as they go dark; it follows outside too, so taking
  the seat doesn't click. Added after the cabin, a little left (the dash): `RELAY`
  0.025, peak ~0.1, RMS over 50 ms ~0.008. Test
  `the_relay_clicks_with_the_blink_only_from_the_drivers_seat`.

`write_effects_wav` (ignored) renders them all (see the reference); `write_water_wav`
(ignored, `WATER_WAV=path`) the water's: splashes from a roll-in at 2 m/s to a plunge at
16, wading at four speeds and depths, and a stream crossed at 36 km/h.

**Ambience** (`audio/ambience.rs` and `ambience/birds.rs`, `crickets.rs`, `bells.rs`): a
third synth, the world's own sound around the camera; client only, nothing sent. Its own
volume `SoundSettings::ambience` (default 0.6, user's decision) times the master
(`SoundSettings::ambience()`), slider "Ambience" in the menu's sound settings, `sound.cfg`
key `ambience`; 0 (or the sound off, or `EngineAudio::hushed`/`car::Away`) skips the
synth's work. Not tuned by ear (levels: the reference; WAVs: `write_ambience_wavs`).
- What's around (`around`, twice a second, smoothed over 3 s: `SAMPLE_EVERY`,
  `SMOOTHING`): land classes on a 10 m grid within 60 m (`NEAR`: forest 8, scrub 7, field
  2–5, meadow 6 and unmapped 0, water 9, the rest built), how open within 200 m (`OPEN`:
  forest 0, scrub/residential 0.4, open land 1), the camera's height over that grid's
  mean ground (`HIGH` 40 m: up to 1.6× wind), buildings within 80 m (`VILLAGE`, 12 a full
  village), and the loudest busy road. `Places` (every building's and church's middle,
  points every 8 m along motorway/trunk/primary roads) is rebuilt when `Terrain`
  changes (a server's map).
- What picks each layer (`layers`; darkness from `grade::Darkness`, 0 without it): wind
  (0.25 + 0.75 open) × (1 − 0.8 woods) × (1 − 0.5 village) × height; leaves = woods
  (forest + ½ scrub) + `CROP_RUSTLE` (0.35) × crop × (1 − woods), crop being the share of
  fields with a crop standing (`crops::crop_of`: classes 2 and 5, as drawn; heard
  whatever the "Crops" setting), so gusts rustle over wheat; birds = (woods + 0.4
  built) × day; larks = (field + meadow) × not woods × not village × day; crickets = (meadow + 0.6 field) × not woods × not
  village × night; hum = the busy road's loudness, half at night (`QUIET_NIGHT`). Day
  fades out over darkness 0.25–0.6 (`DUSK`), night in over 0.4–0.8 (`NIGHT`).
- Wind: pink noise per ear through a band 330→620 Hz (Q 0.8) as the gust rises
  (`WIND_BAND`), level 0.3→1 (`LULL`); the gust is the game's `wind::Wind` (the one
  the trees sway in, sent as a cue each frame; an Ornstein-Uhlenbeck walk over 6 s,
  deviation 0.25, `wind::GUSTS`); without it (offline renders, tests: the cue is NaN)
  the synth walks the same way on its own; a whistle (Q 10, 750→1300 Hz) above gust 0.65. Leaves:
  white noise 1.5–5 kHz (`LEAVES_BAND`) rustling with the gust and a quicker walk.
  Level at full `WIND` 0.02, `LEAVES` 0.008.
- Birds (`birds.rs`): up to `FOREST_BIRDS` 6 singing (the first n slots, n = birds × 6 +
  0.4), each a song of its own (chirps 2.5–5 kHz sweeps of 50–200 ms, trills of 10–20
  notes a second, two- or three-note whistles 1.8–3.5 kHz on `STEPS`) for 6–20 calls
  (`CALLS`), 1.5–7 s apart, 12–60 m away (gain 10 m/distance, low-pass 14 kHz × √(10/d));
  then another bird takes the slot. A call under way is finished. Two larks (`LARKS`):
  a warble of 60–250 quick notes 35–90 m up, 6–25 s apart.
- Crickets (`crickets.rs`): up to `CRICKETS` 8, each its tone 4–5.2 kHz, 3–5 pulses of
  16 ms every 34 ms, a chirp every 0.35–0.8 s (each wandering 6 %), 3–20 m away.
- Bells (`bells.rs`): the nearest church (`BuildingKind::Church`) within `RANGE` 1.2 km,
  as loud as at 60 m falling with 1/distance (faded over the last fifth), low-pass
  9 kHz × √(60/d), struck late by distance/343 s (`heard`). By the local wall clock
  (user's decision; `local_time`: `localtime_r` natively, `_localtime64_s` on Windows,
  the browser's `Date` on the web; UTC if none): `peal` gives 1–4 quarters on the high bell (392 Hz)
  at :15/:30/:45/:00, at the full hour the hours (1–12) on the low bell (262 Hz) after
  them, 2.5 s apart (4 s before the hours); silent 22–7 h. `due` hands out the strikes
  between two times, none if time went back or jumped over 10 s. Strikes are 10 decaying
  partials (two beating hums at 0.5, 1, 1.2, 1.5, 2, 2.52, 2.67, 3.01 and a 4.18 clang;
  hum 4 s, the rest shorter), 12 ringing at most.
- Traffic hum: low-passed pink noise (250→1100 Hz as the road gets louder), swelling
  (walk over 3 s), `HUM` 0.06 at full: as loud as within 40 m of a motorway (`BUSY`
  motorway 1, trunk 0.7, primary 0.35), falling with 1/distance to `HUM_RANGE` 1 km;
  only the loudest point, panned towards it.
- From the driver's seat: half the level in (`INSIDE`), then the car's `paths::Cabin`
  (as the engines'): wind about −13 dB, birds −25 dB. Nothing ducks under the engine.
- Cost: cues are read once per 64-sample block (`BLOCK`), birds and crickets with
  nothing to do in a block skip it (`idle`), silent layers and dead bell partials aren't
  worked out, tones use a quick sine (`sine`, 0.1 %). Measured: the reference.
- Tests: `ambience::tests` (layers, map shares at Gerach spots, crops rustling, no
  clicks, silence when off, cabin), `bells::tests` (15:00 three hours and four
  quarters, 14:30 two, nothing at 23:00), `birds::tests`, `crickets::tests`; ignored `write_ambience_wavs`,
  `ambience_cost`.

**Inside and outside** (`audio/paths.rs`): outside, the road's reflection of the exhaust
(`ground_delay` from car and camera places, ~0.6 ms behind our car), scaled so the lows
keep their level. From the driver's view (`ChaseCamera::driver`) every car sound but
the indicator relay (only heard there) and the trumpet goes through `Cabin` (body transmission two-pole at 450 Hz plus a 15 % leak,
three cabin modes, four early reflections per ear, narrow stereo), crossfading over
0.3 s on an S-curve; our road reflection keeps its delay inside (dropping it clicked).
Each car its own cabin (`CabinShape::of`): modes from the cabin outline's run, body
width and roof height; how much comes through and how bright from
`Chassis::insulation` (0 stripped/open to 1 the saloon) and the engine's distance from
the eyes (`CabinShape::of_bay`: an engine behind the seats comes through brighter); open
cars (cabin outline of ≤ 2 points) get a third of the cabin. One `paths::Listener`
shared by every synth (`Listening` resource). Synthetic, no recorded IR.

**Listening offline**: `write_engine_wavs` (ignored) renders every factory engine to WAV files, the same program every time, so renders before and after a change compare (how to run and measure: the reference).

**Output gotchas**
- The engine sound goes through bevy_audio, which can't set the output buffer size.
  Opening the output with rodio/cpal directly gave no sound at all in the wasm build: if
  tried again, keep the bevy_audio path on wasm.
- Web: the browser creates the `AudioContext` suspended unless the page already had an
  input, and cpal resumes it only once, at startup; `web/index.html` resumes every
  context on the first pointer/key/touch event (checked in headless Chromium, see the
  reference).
