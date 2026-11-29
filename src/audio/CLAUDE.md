# Notes: Audio

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/audio/`; keep it up to date.

## Audio

All constants are at the top of `audio.rs`; none are tuned by ear yet (the user judges by
ear; levels are measured from the renders, see "Listening offline").

**Engine pulses.** The layout (`families::Layout`) sets how many pulses a cycle has and
which bank's exhaust each goes down (`audio.rs`, `sound`): a cross-plane V8's banks fire
unevenly, a flat four's pulses bunch up through unequal headers, the odd-fire V10
(`Layout::OddFireV10`, the R-series, common crank pins) fires 54° and 90° apart in turn
(`Sound::late`: each firing's lateness in firing intervals); the rest fire evenly.
Inline engines have one exhaust (no panning). R80 at 2500 rpm for reference: mono order
2.5 is 14 dB over order 5, order 7.5 +5.5 dB; peak 0.93 outside, 0.98 inside.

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
  room under the limiter. A-weighted at full throttle: three −27.5 dB, 1.6 four −24.2,
  V8 −22.6/−21.3, V10/V12 −20.
- The exhaust hardware colours it (`ExhaustSound::of`, parts compared with the stock ones
  for the engine's size): silencer and cat muffle (level, upper resonances; straight pipe
  loud and rasping), bore (deeper, louder), header length (a quarter-wave resonance), a
  turbine (smeared, quieter pulses).
- Turbo whistle: band-passed noise (Q 4) centred at 1 Hz per shaft rev/s, level ∝ share
  of its limit², more under load (~34 dB under the exhaust at 4000 rpm). No diverter
  "pssh" or overrun pops (fuel cut leaves nothing to burn).

**Other cars** (`hear_others`): any car with `Looks` and `Motion` that isn't a `Car`,
the nearest `VOICES` (6) within `HEARING` (150 m; heard from 135 m so one at the edge
doesn't flicker), each an `AudioPlayer` on a `Voice` entity (fading out over 0.2 s when
dropped). Same synth, placed by `Targets::place`: mono, panned from the camera (constant
power), as loud as our own at 6 m falling with 1/distance (faded out over the last
fifth), low-pass from 10 kHz at 6 m falling with √distance, Doppler (engine time scaled
by 343/(343 − closing speed), closing speed smoothed 0.1 s, capped 100 m/s). Runs in
PostUpdate after transform propagation (shot cameras move in PostUpdate). The engine
comes from the car's latest state, delay and all, never predicted (user's decision:
real sound is late too). Not done: propagation delay, occlusion; 6 voices on wasm
untried (a slow page could lower `VOICES`).

**Sirens** (heists): a police car seen (`Looks::police`, not driven here) gets a
`Siren` (`wail`, before `hear_others`), sounding while it has moved within `SIREN_QUIET`
(20 s): a roadblock's cars never move, so they only flash. Nothing sent. Through the
car's own voice: `Targets::siren` (`SIREN` × the engine's distance volume),
`EngineVoice::siren` two tones in turn (`SIREN_TONES` 440/587 Hz, `SIREN_HOLD` 0.65 s,
20 ms slide; fundamental plus 2nd and 3rd harmonics) added after the engine's `tanh`.
Test `a_siren_wails_in_two_tones`.

**Sound effects** (`audio/effects.rs`, a second synth with the same sound setting), all
for the driven car only (`Motion` has no slip, so no other cars' squeal or crashes):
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

`write_effects_wav` (ignored, `EFFECTS_WAV=path`) renders them all.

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

**Listening offline**: `ENGINE_WAV=dir ENGINES=M50,B16 cargo test --profile release-dev
write_engine_wavs -- --ignored --nocapture` renders each factory engine (all without
`ENGINES`) to `dir/<code>.wav` (23 s; idle, three blips, full-throttle pull from 2000 rpm
to the redline, lift-off, cruise, pass-by at 90 km/h from 8 m via the remote-car path),
plus `<code>-inside.wav` and `<code>-switch.wav`. Raw levels, same program every time,
so renders before and after a change compare. Measured with numpy (order levels over
the pull, envelope modulation at half orders).

**Output gotchas**
- The engine sound goes through bevy_audio, which can't set the output buffer size.
  Opening the output with rodio/cpal directly gave no sound at all in the wasm build: if
  tried again, keep the bevy_audio path on wasm.
- Web: the browser creates the `AudioContext` suspended unless the page already had an
  input, and cpal resumes it only once, at startup; `web/index.html` resumes every
  context on the first pointer/key/touch event. Checked in headless Chromium (pinned
  nixpkgs, `--use-angle=swiftshader --enable-unsafe-swiftshader`) with a script hooking
  `AudioContext` and `AudioBuffer.copyToChannel` (cpal copies every buffer through it)
  reporting state and RMS, clicks via DevTools `Input.dispatchMouseEvent`.
