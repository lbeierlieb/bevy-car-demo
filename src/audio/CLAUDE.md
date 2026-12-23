# Notes: Audio

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/audio/`; keep it up to date.
Reference in `src/audio/NOTES-reference.md`: rendering sounds to WAV and measuring them, measured levels, the headless-browser audio check; read it when changing how anything sounds.

## Audio

Everything is synthesised; nothing is recorded. Constants are at the top of
`audio/mod.rs` and of each sound's own file. None are tuned by ear yet: the user judges
by ear, and levels are measured from renders (see "Listening offline").

**Who is heard.** Three synths share the sound setting and one `paths::Listener`
(`Listening`):

- The engines (`audio/mod.rs`): ours, and other cars' (`hear_others`: any car with
  `Looks` and `Motion` that isn't a `Car`, the nearest `VOICES` within `HEARING`).
- The effects (`audio/effects.rs`): the driven car's only (squeal, grinding, crashes and
  scrapes, the starter, the countdown trumpet, a flat tire's flapping, the wind's rush, the tyres' hiss on a wet road),
  since `Motion` has no slip.
  Heard from every car, ours and others', nothing sent for them: water
  (`audio/water.rs`, from `wading::Wade`), helicopters (`audio/heli.rs`, every `Heli` on
  screen), quick travel's rockets (`audio/rocket.rs`, every `travel::show::Rocket`: the roar, the
  retros, the petals' motors, the chute's pop), tires bursting (`audio/flats.rs`, from
  `Motion`'s wheels' `flat`) and horns
  (`audio/horns.rs`, from `Motion::lamps.horn`, the kind `items::Horn::of` the car's
  `Looks`; a rig honking is a lorry, heard as its air horn, `horns::Kind::Lorry`, no
  part in the catalogue). The sting (`audio/sting.rs`): a car newly tinted by an event's round
  (`looks::Tint`, an infected car), ours full wherever the camera is, others placed; a
  car first seen tinted doesn't sting, a tint going is silent.
- The ambience (`audio/ambience.rs`), see "Ambience".

Rules:

- **The game never synthesises** (see "Output"): it sets its synths' cues; every voice
  runs on the audio side, natively on rodio's thread, on the web in an AudioWorklet.
- **Sound off costs nothing** (`output::pause_when_off`): the settings' master volume goes
  to 0, and once every voice has glided out (`PAUSE_AFTER`) the output pauses (the
  player; on the web the page's AudioContext is suspended) and nothing is sent; on again
  it plays from where it was, the voices fading in by their volume glides. No skipping of
  single silent voices while it's on (user's rule on fast paths). Held by
  `sound_off_stops_stepping_the_voices` (the game's sending, the mixer, rodio's player).
- **Distance placing is `placing.rs`**, one rule for everything heard from the camera:
  `Reach` (volume and dullness by distance), `doppler`, `keep_slots` (a source keeps its
  slot while heard), `SOUND_SPEED`. Each sound's numbers are its own.
- Another car's engine comes from its latest state, delay and all, **never predicted**
  (user's decision: real sound is late too).
- `hear_others` runs in `PostUpdate` after transform propagation (shot cameras move in
  `PostUpdate`). Other cars' engines are placed by `Targets::place`.
- The effects, water, helicopters, bursts, horns and stings are **mixed in before the
  cabin**, so they're softer from the driver's seat like the rest.
- **The indicator relay is our car's only and heard from the driver's view only**
  (user's decision): `effects::relay` follows the lamps as `night` blinks them
  (`blink_lit`), added after the cabin. It follows outside too, so taking the seat
  doesn't click.
- Crashes come from `Car::knocks`, taken every frame by `effects::cue` (the gamepad
  rumble reads them before, see `rumble.rs`). A bare rim on the road scrapes
  (`RIM_SCRAPE`) and doesn't squeal.
- Grinding follows `Drivetrain::grinding`. An engine lacking a part only cranks; a car
  without an engine is silent (`Drivetrain::cranking` false).
- A car first seen with a flat doesn't bang.
- The trumpet is `racing::countdown` through `Effects::call`.
- **Cost** (the effects voice runs all the time, mostly with nothing to play): the
  cabin is read once a `BLOCK`; what's struck now and then (the relay's and the
  solenoid's rings, `Resonator::strike`; the glass's pings) rings out to rest and does
  no work at rest; scraping is panned only while it sounds. The noise generator still
  draws every sample whatever plays, so the rest sounds the same.
- **The wind's rush** (`audio/rush.rs`, user's decision): our car's only, from its speed
  and the air it met in its last step (`sim::AirMet`, see "Slipstream" in
  `src/sim/CLAUDE.md`); nothing sent. Steep with the airspeed (`rush::rush`): nothing in
  town, clear on the motorway, levelling off under the engine. In a tow it's heard at the
  speed times the drag's factor (more than the air really slows, so the tow is plain to
  hear): quieter and duller. Mixed before the cabin. Separate from the ambience's wind
  (the world's, around the camera).
- **The tyres' hiss on a wet road** (`audio/hiss.rs`): our car's only, from its speed and
  the wetness its own steps meet (`Car::climate`, the physics'), on paved ground under
  it (`hiss::hiss`); a band of noise rising with the speed over a low swish, mixed
  before the cabin.

**Engine pulses** (`audio/mod.rs`, `sound`).

- The layout (`families::Layout`) sets how many pulses a cycle has, how late each fires
  (`Sound::late`) and which bank's exhaust it goes down. Inline engines have one exhaust
  (no panning).
- Each pulse runs through three pipes as delay lines (`Tube`) before the broad
  resonances; each cylinder has a fixed strength and lateness (`CYLINDERS`: the lope).
- Loudness comes from the gas: a pulse's strength is displacement per cylinder
  (`EngineCharacter::displacement`) × fill (`Drivetrain::fill`, above 1 on boost, sent
  as `EngineRun::fill`). The receiver's tone load is `drivetrain::firing_load(fill)`;
  traffic and the showroom send `fill_for(load)`. `CYLINDER` leaves the big engines room
  under the limiter.
- The exhaust hardware colours it (`ExhaustSound::of`: silencer, cat, bore, header
  length, a turbine), compared with the stock parts for the engine's size. What's after a gap in the
  exhaust takes nothing out, and another's car is heard from there (`EngineCharacter::leaves`).
- Everything reads the built engine (`EngineCharacter::of`, traffic's powertrain), so a
  factory turbo whistles like a fitted one.
- Diverter valves (`EngineVoice::valve`) sound from the air the valves let out
  (`Engine::diverted`, sent as `EngineRun::diverted`; traffic and the showroom send
  none) and their kind (`ExhaustSound::vented`). Nothing with the throttle open, nothing
  without a turbo; a supercharger's bypass is silent.
- The valve is heard as a burst (`VALVE_DECAY`): the level can't stay above what the air
  rose by, dying however much still comes through, and is steep in the air
  (`VALVE_POWER`), with `VALVE_SHUT` as silence. The model's valve stays wide open
  whenever the throttle is shut (the manifold's vacuum opens it) and the still-spinning
  compressor keeps pumping air round it, coasting and idling, for seconds: heard as it
  comes, it would be a steady hiss off the gas: don't drive the sound from the air alone.
- Without a diverter valve (`ExhaustSound::surges`, `NO_DIVERTER`) a turbo flutters as
  the throttle shuts on boost (`EngineVoice::flutter`): beats of noise, quicker and
  louder the more boost it shut on. The boost is guessed from the fill (past 1), held
  at its most and bleeding away over `FLUTTER_DECAY`: the model's shaft spins down far
  slower than a surging one, so the shaft's speed can't say when the flutter ends.
- Dead cylinders (`Damage::dead`, sent as `EngineRun::dead`, a bit each) miss their
  firings: a puff (`MISSED`) in their place, the cylinders counted in firing order.
- A dog box's ignition cut (`Drivetrain::spark_cut`, sent as `EngineRun::cut`) misses
  every firing and bangs in the exhaust (`Bank::bang`: a burst over `BANG_DECAY`, down
  the bank's pipes): `CRACK` at its first firing, crackles by `CRACKLE_CHANCE` while it
  lasts, `CRACK_BACK` at the first firing with the spark back. Bangs are drawn by the
  voice's own generator (`EngineVoice::luck`), so the rest sounds the same with them.
- `EngineRun` goes packed on the wire with each car's state (`u16`s at the resolutions
  of `CarState`'s encoding; its bits, dead cylinders, running and cut, share one): a
  new field of it needs a resolution there (see "Encodings" in `src/net/CLAUDE.md`).
- Overrun pops only from a carburettor (`ExhaustSound::carburetted`; injection's fuel cut
  leaves nothing to burn): each firing with the cylinders barely filling (`POP_FILL`)
  pops by a chance growing with the revs (`POP_CHANCE`, `POP_REVS`), a bang as the cut's
  are. A carburettor's intake roar isn't modelled.
- A diesel (`ExhaustSound::diesel`: traffic's rigs; the catalogue's engines are all
  petrol) knocks at each firing it fires (`EngineVoice::clatter`): a short burst of noise
  ringing the block's tones (`KNOCK_TONES`), from the block, not down the pipes, so the
  silencer doesn't take it. The hardest at idle revs (`KNOCK_HIGH` from `KNOCK_REVS`
  up), more under load (`KNOCK_IDLE`), none on the overrun's fuel cut (`KNOCK_CUT`) or a
  missed firing. Its noise is drawn only for a diesel, so petrol engines sound the same.
- Dual exhausts: the right bank's pulses arrive `RIGHT_DELAY` later. That keeps a
  cross-plane V8's half orders (the burble) in the mono sum; it also puts a notch in the
  mono sum (measured in the reference).
- **Cost per sample** (on the web the AudioWorklet's thread synthesises every voice):
  what changes slowly (the listener's cabin, the exhaust's parts, the coefficients from
  them: the pipes' loss, a far car's dulling) is read and worked out once a `BLOCK`;
  timing (rpm, Doppler, firings) and gains glide per sample. No maths call per sample in
  the pulses, the mix or the panning: `approx` (`quarter_sine`, `tanh`, `decay_step`,
  within a few 10⁻⁷; the combustion noise and the bangs die by steps). A second bank
  nothing fires down isn't run (`Sound::two`). Keep big temporaries (new banks) out of
  the per-sample functions (`EngineVoice::relayout` is cold): a big stack frame is
  probed every call. Such changes leave renders −85 to −95 dB apart (moving any rounding
  does that). Measure with `sound_cost` (ignored test, natively or built for the web
  under node; numbers and how in the reference).

**Inside and outside** (`audio/paths.rs`). Outside, the exhaust gets the road's
reflection (`ground_delay`). From the driver's view (`ChaseCamera::driver`) every car
sound but the relay and the trumpet goes through `Cabin`, crossfaded.

- Our road reflection keeps its delay inside: dropping it clicks.
- Each car has its own cabin (`CabinShape::of`): modes from the cabin outline and body,
  how much comes through from `Chassis::insulation` (less without the sound deadening,
  `CarBuild::deadening`: see "Sound deadening" in `src/catalogue/CLAUDE.md`) and where the
  engine is (`CabinShape::of_bay`). Open cars get a fraction of the cabin.

### Ambience

`audio/ambience.rs` with `ambience/birds.rs`, `crickets.rs`, `bells.rs`: the world's own
sound around the camera. Client only, nothing sent.

- **Level**: its own volume `SoundSettings::ambience` (default 0.6, user's decision)
  times the master (`SoundSettings::ambience()`), `sound.cfg` key `ambience`. At 0, with
  the sound off, or with `EngineAudio::hushed` or `car::Away`, the synth does no work.
  Nothing ducks under the engine.
- What's around the camera is sampled by `around` (land classes, how open, height,
  buildings, the loudest busy road; every `SAMPLE_EVERY`, smoothed), and `layers` turns
  it into each layer's level: wind, leaves, birds, larks, crickets, the traffic hum. Day
  and night come from `grade::Darkness` (`DUSK`, `NIGHT`). A train near (the drawn
  ones, `rail::show::Shown`) is the hum's road where it's louder (`TRAIN`, by its speed):
  its only sound (no horn).
- `Places` (buildings, churches, points along busy roads): the churches and busy roads
  worked out per map, the houses following a streamed map's groups (kept by the
  building's `Terrain::id`, only new ones worked out:
  `the_places_follow_the_groups_as_found_all_at_once`). On a streamed map the houses are
  those here (enough for `VILLAGE`), the churches the layer's, all of them
  (`ambience::churches`: the bells carry farther than the groups here).
- **Rain** (the shown weather's rain, `weather::look::Shown`, as the sky shows it): a
  hiss all round with drops pattering near, mixed before the cabin like the rest; under
  a roof from the driver's seat it also drums on the roof (`ROOF`, `ROOF_TONES`), added
  after the cabin (`paths::CabinShape::enclosed` of it: none in an open car), so inside
  it's louder and lower than the rain outside comes through. Thunder now and then from
  `THUNDER_FROM` up, far off (a low rumble, no crack), drawn by the synth's own
  generator only in heavy rain, so the rest sounds the same. The birds and crickets fall
  quiet in rain (`layers_in`). No layer works a sample while dry (`rain_power` per block,
  no maths call per sample).
- Crops rustle (`CROP_RUSTLE`, `crops::crop_of`) whatever the "Crops" graphics setting.
- The wind's gust is the game's `wind::Wind` (the one the trees sway in), sent as a cue.
  Without it (offline renders, tests: the cue is NaN) the synth walks a gust of its own.
- **Bells ring by the local wall clock** (user's decision; `bells::local_time`, UTC if
  there's none), not the server's game clock (a day of that in two hours rang them every
  minute or so, at times that matched nothing, and a fresh server always began on the nine
  o'clock peal), whatever the sky shows. The nearest church within `RANGE`, quarters and
  hours by `peal`, silent at night (by that clock). `due` hands out the strikes between
  two times on a clock running at a rate, none if time went back or jumped; a peal keeps
  its pace in real time however fast the clock runs.
- From the driver's seat: `INSIDE` of the level, then the car's `paths::Cabin`.
- Cost: cues are read once per `BLOCK`, layers with nothing to do skip the block
  (`idle`). Measure a change with `ambience_cost` (ignored test; numbers in the
  reference).

### Listening offline

Ignored tests render to WAV, the same program every time, so renders before and after a
change compare: `write_engine_wavs`, `write_effects_wav`, `write_water_wav`,
`write_heli_wav`, `write_horn_wavs`, `write_blow_off_wavs`, `write_ambience_wavs`,
`write_rush_wav`, `write_sting_wav`, `write_misfire_wavs`, `write_pops_wavs`,
`write_flutter_wav`, `write_dog_box_wav` (in `sim/shifting.rs`, through
`audio::write_heard`), `write_rig_wavs` (the lorry's and the tractor's diesels, in
`traffic/tests/rig_sound.rs`). How to run and measure them, and the
levels to compare against: the reference.

### Output

The game side (`audio/output.rs`) and the audio side (`audio/mixer.rs`) share the synth
code and nothing else: the game sets each synth's cues (`Targets`, `effects::Cues`,
`ambience::Cues`, `paths::Listener`: atomics, as `mixer::Words` lists them) and once a
frame (`output::send`, `Last`) sends every synth whose words changed, all its words, and
adds and drops synths (our engine, the effects, the ambience, each `Voice`); the mixer
writes them into its own copies, which the voices read as they always did, and mixes a
`QUANTUM` at a time. Events are counters in their words, so the latest words carry them.

- A new cue field goes into its struct's `words!` list, or it never reaches the voice.
- Natively: rodio directly (`rodio::Player` on the default device, which resamples the
  synth's `SAMPLE_RATE` to the device's), the mixer as its source (`output::Stream`), the
  messages over a channel taken between blocks and handed back over another, to be
  filled again (a frame's message allocates nothing). No bevy_audio anywhere (its feature is
  off: on the web it would keep cpal refilling silence on the main thread).
- Web: `web/index.html` makes `carSimAudio`: an `AudioContext` at the synth's rate and an
  `AudioWorkletNode` running `web/audio.js`, handed the page's compiled module in its
  options; the game posts messages through it (`Uint32Array`s, transferred to the port)
  and pauses or plays it. The worklet instantiates the module (one more instance and its
  memory), whose `main` sees no window and returns, and calls the exports
  `audio_message` and `audio_render` (`main.rs`, `audio::web`), copying the block out of
  the module's memory. The worklet's scope has no `TextDecoder`/`TextEncoder`, which
  the glue makes as it loads: `web/audio-text.js` stands in, imported first. The
  worklet's files are copied by the flake's `wasm` package with the page's.
- Web: AudioWorklets need a secure context (https or localhost): elsewhere there's no
  sound. The browser creates the `AudioContext` suspended unless the page already had an
  input: the page resumes it on a pointer, key or touch event unless the game paused it.
- After changing the worklet, the page's sound or the messages, check the worklet
  against the native mixer in headless Chromium (`write_web_reference`; how: "Web audio,
  checked headless" in the reference).
