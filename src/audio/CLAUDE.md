# Notes: Audio

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/audio/`; keep it up to date.
Reference in `src/audio/NOTES-reference.md`: rendering sounds to WAV and measuring them, measured levels, the headless-browser audio check; read it when changing how anything sounds.

## Audio

All constants are at the top of `audio.rs`; none are tuned by ear yet (the user judges by
ear; levels are measured from the renders, see "Listening offline").

**Engine pulses.** The layout (`families::Layout`) sets how many pulses a cycle has and
which bank's exhaust each goes down (`audio.rs`, `sound`): a cross-plane V8's banks fire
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
by 343/(343 − closing speed), closing speed smoothed 0.1 s, capped 100 m/s). Runs in
PostUpdate after transform propagation (shot cameras move in PostUpdate). The engine
comes from the car's latest state, delay and all, never predicted (user's decision:
real sound is late too).

**Sirens** (heists): a police car seen (`Looks::police`, not driven here) gets a
`Siren` (`wail`, before `hear_others`), sounding while it has moved within `SIREN_QUIET`
(20 s): a roadblock's cars never move, so they only flash. Nothing sent. Through the
car's own voice: `Targets::siren` (`SIREN` × the engine's distance volume),
`EngineVoice::siren` two tones in turn (`SIREN_TONES` 440/587 Hz, `SIREN_HOLD` 0.65 s,
20 ms slide; fundamental plus 2nd and 3rd harmonics) added after the engine's `tanh`.
Test `a_siren_wails_in_two_tones`.

**Sound effects** (`audio/effects.rs`, a second synth with the same sound setting), all
but the water's for the driven car only (`Motion` has no slip, so no other cars' squeal
or crashes):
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
  hardest, glass from 0.45; knocks kept up while moving scrape
- the starter while cranking (motor geared 12:1; spins down over ~0.5 s when let go)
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

`write_effects_wav` (ignored) renders them all (see the reference); `write_water_wav`
(ignored, `WATER_WAV=path`) the water's: splashes from a roll-in at 2 m/s to a plunge at
16, wading at four speeds and depths, and a stream crossed at 36 km/h.

**Inside and outside** (`audio/paths.rs`): outside, the road's reflection of the exhaust
(`ground_delay` from car and camera places, ~0.6 ms behind our car), scaled so the lows
keep their level. From the driver's view (`ChaseCamera::driver`) every car sound but the
trumpet goes through `Cabin` (body transmission two-pole at 450 Hz plus a 15 % leak,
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
