# Reference: audio

Reference for the notes in `src/audio/CLAUDE.md`, read when a task needs it: rendering
engines and effects to WAV files and measuring them (when changing how anything
sounds), measured levels to compare against, and how web audio was checked in a
headless browser.

## Measured levels

- R80 at 2500 rpm: mono order 2.5 is 14 dB over order 5, order 7.5 +5.5 dB; peak 0.93
  outside, 0.98 inside.
- A-weighted at full throttle: three −27.5 dB, 1.6 four −24.2, V8 −22.6/−21.3, V10/V12
  −20.
- Turbo whistle ~34 dB under the exhaust at 4000 rpm.
- H50 (cross-plane V8, 7500 rpm), `write_engine_wavs`: pull peak 0.85, nothing over 0.9.
  Mono, order 4 ~55 dB to 6000 rpm, 35–43 at 6700–7100 (near 500 Hz: about 9 dB of the
  dip is `RIGHT_DELAY`'s notch, the rest the pipes); orders 1.5 and 2.5 ~50 dB all the
  way (without the delay, 10–20 dB less in mono).
- F47 (cross-plane V8, pushrods, 5800 rpm), `write_engine_wavs`: clean to its redline,
  peak 0.83, nothing over 0.9; the pull's RMS 0.23–0.34 (outside).
- D23T: the whistle's band rises with the shaft over the pull (1.6, 2.3, 2.9 kHz at
  3500, 5000, 6100 rpm), 12–18 dB over the 1.2–6 kHz band's median.
- D23T diverter valves at full level (`VALVE_FLOW`) as a burst starts, against its
  exhaust idling outside (RMS 0.028; `a_blow_off_valve_is_as_loud_as_the_idle` prints
  them): vented hiss +9.4 dB, recirculating whoosh −7.9 dB (−7.2 inside), the whistle at
  the shaft's limit −8.4 dB. In `write_blow_off_wavs`' render (RMS over idle, outside):
  the pull's end +15.8 dB; the first 0.2 s after lifting at 5500 rpm +12.7 vented, +3.5
  recirculating (the overrun exhaust dominates; the whoosh ~10 dB under it); inside the
  two differ by under 0.5 dB (the cabin's low-pass).
- The valves alone (`a_diverter_valve_bursts_and_falls_silent_while_coasting` prints
  them, RMS over 0.1 s): lifting after a pull at 4000 rpm (0.28 kg/s) the burst 0.085
  vented, 0.0074 recirculating; from a second after it, still coasting at 3000 rpm with
  the valve open, 31–35 dB under that; idling and after a 0.2 s blip silent.
- Diesel clatter (`rigs_clatter_as_diesels` prints, outside): the lorry idling RMS
  0.2045 against 0.2026 as petrol (the clatter ~17 dB under the exhaust unweighted, near
  it A-weighted: the exhaust's ~60 Hz loses ~20 dB), its second differences (above
  ~2 kHz) 35–130× petrol's; at 1300 rpm near full load 0.739 (0.741). The tractor idling
  0.0845 (0.0825), second differences 50×.
- Dual exhausts: `RIGHT_DELAY`'s notch is at 500 Hz in the mono sum (half as deep per
  ear), where the firing order sits at the redline of the H50 (7500 rpm, 8 cylinders)
  and the R80 (6000, 10).
- Effects, RMS outside unless said. Water (`write_water_wav`): a full splash 0.13 over
  0.6 s, peak 0.69; the rush 0.01 (2 m/s, 15 cm deep) to 0.10 (16 m/s, 50 cm).
  Helicopter (`write_heli_wav`): hovering at 20 m 0.17 (peak 0.88), the hunt's at 50 m
  0.07, a pass at 40 m/s 30 m off 0.055, at 800 m 0.004; slapping hard the peaks reach 1
  (the effects' `tanh`). A tire bursting 0.12 over 0.5 s, peak 1.0; a flat flapping
  0.058 at 20 m/s, 0.003 at 3. Horns at 6 m (`write_horn_wavs`): single 0.21, dual 0.20,
  low dual 0.19, classic 0.24, air 0.34, the lorry's air horn 0.40. The relay: peak ~0.1, 0.008 over 50 ms. The
  wind's rush (`write_rush_wav`, per second): 0.005 at 50 km/h, 0.028 at 130 (0.017 from
  the default cabin), 0.042 at 150, 0.08 at 250; at 150 km/h with a quarter of the drag
  saved 0.019 (−7 dB; 15 % saved: −3.8 dB).
- Ambience (`write_ambience_wavs`, 20 s each at the ambience's full volume; the default
  0.6 is 4.4 dB under): RMS / peak / A-weighted dBFS / spectral centroid —
  forest by day 0.0052 / 0.049 / −45.4 / 5.8 kHz (birds and leaves, 65 % of the energy
  3–6 kHz); fields by day 0.0123 / 0.071 / −40.3 / 960 Hz (wind 69 % at 200–1000 Hz,
  larks); meadow at night 0.0101 / 0.055 / −43.0 / 700 Hz (wind, crickets); the village
  at 15:00, the church 205 m away 0.0081 / 0.062 / −46.2 / 475 Hz; by the motorway
  0.0219 / 0.163 / −41.6 / 215 Hz (72 % under 200 Hz); the fields from the driver's seat
  0.0024 / 0.011 / −59.8 / 280 Hz. Single layers at full (unit tests): wind in the open
  0.008–0.013 over 10 s (the gusts), forest leaves 0.006, six forest birds 0.004
  (peak 0.035), larks 0.003, eight crickets 0.0012, the hum 0.023–0.027, an hour strike
  at 100 m 0.016 over 3 s (peak 0.08), at 800 m 0.003. Against the engine (`ambience_cost`,
  a 1.6 L four from the chase camera): idling 0.048, cruising at 2500 rpm 0.19, a pull
  0.23–0.34 (and −24 dB A-weighted at full throttle): the fields by day at the default
  volume (0.0074) are 16 dB under the idle, 28 dB under the cruise.
- Ambience cost (`ambience_cost`, native release-dev, per second of audio): all layers at
  once (wind, leaves, six birds, larks, crickets, hum, a strike every 2 s) 9.2 ms, nothing
  to play 1.9 ms, off 0.2 ms; one engine voice idling or cruising 7.6 ms. Per layer
  over the 1.0 ms floor: wind 0.7, leaves 0.2, forest birds 0.6, larks 1.7 (they warble
  without pause), crickets 0.9, hum 0.6, a peal's strikes ringing 1.9. A usual scene
  (fields: wind and larks ~3.4 ms; forest ~1.9 ms) is under half an engine voice. The web
  wasn't measured; wasm is usually 1.5–2.5× slower, so a usual scene ~5–9 ms a second.
- Town cost (`sound_cost`, native release-dev, median second, µs per second of audio):
  our engine cruising 3700, each other car's 3900–4100 (an inline four), 4400 (the rig's
  six), 5400 (a V8, two banks), the six others 25 700, the effects with nothing happening
  4600 (6800 before resting what rings now and then), the ambience's town 3100; 37 ms a
  second in all (77 ms before the engines' per-sample savings). The web's profile put the
  sound at about 190–200 ms a second of the main thread then, rodio's wrappers and
  resampling per voice included.
  On the web (`sound_cost` built for wasm under node, as `check.sh web` runs
  `sim::same_bits`; noisier, take the lower runs): about 50 ms a second in all (79 ms
  before), our engine 5100, an inline four 5200–5400, the V8 6900, effects 7100,
  ambience 4300.

## Listening offline

`ENGINE_WAV=dir ENGINES=R80,B16 cargo test --profile release-dev
write_engine_wavs -- --ignored --nocapture` renders each factory engine (all without
`ENGINES`) to `dir/<code>.wav` (23 s; idle, three blips, full-throttle pull from 2000 rpm
to the redline, lift-off, cruise, pass-by at 90 km/h from 8 m via the remote-car path),
plus `<code>-inside.wav` and `<code>-switch.wav`. Raw levels, same program every time,
so renders before and after a change compare. The program's fill stops at 0.9 (no
boost): a turbo engine plays louder in the game on boost than in its render. Measured with numpy (order levels over
the pull, envelope modulation at half orders).

`write_effects_wav` (ignored, `EFFECTS_WAV=path`) renders the sound effects.

`write_water_wav` (ignored, `WATER_WAV=path`) renders the water: splashes from a roll-in
at 2 m/s to a plunge at 16, wading at four speeds and depths, and a stream crossed at
36 km/h. `write_heli_wav` (ignored, `HELI_WAV=path`) renders the helicopter.
`write_rush_wav` (ignored, `RUSH_WAV=path`) renders the wind's rush: 30 to 250 km/h,
then at 150 into a tow and out, outside and then from the default cabin.
`write_rig_wavs` (ignored, `RIG_WAV=dir`, default `rig-wav`) renders the lorry's and
the tractor's diesels (lorry.wav, tractor.wav) and the same engines as petrol
(-petrol.wav): the lorry idling, pulling through two gears, cruising, idling; the
tractor idling, working at 1800 rpm, on the road at 2000.
`write_horn_wavs` (ignored, `HORN_WAVS=dir`) renders `horn-<kind>.wav`: a toot and a
long honk, at 15 m and 60 m.

`write_ambience_wavs` (ignored, `AMBIENCE_WAV=dir`, default `ambience-wav`) renders the
ambience as the game cues it at six Gerach places (forest-day, fields-day, meadow-night,
village-15h with the peal, motorway, fields-inside), 20 s each after 3 s settling, and
prints each one's RMS, peak and what's around; `ambience_cost` (ignored, `--nocapture`)
prints the timings and the engine's levels. Spectra and A-weighting were measured with
numpy (`nix shell --impure --expr 'with import (builtins.getFlake "nixpkgs") {};
python3.withPackages (p: [p.numpy])'`).

`write_blow_off_wavs` (ignored, `BLOW_OFF_WAV=dir`) drives the D23T's engine model
(harlow.2-3t) through a program (idle, full throttle 2500→5500 rpm, lift there, idle, a
1.2 s stab of boost at 3500, lift, idle; 14 s) with each diverter valve and renders
d23t-recirculating.wav, d23t-vented.wav and each one's -inside.wav.

## Web audio, checked headless

The worklet against the native mixer: `write_web_reference` (ignored, `WEB_AUDIO_REF=dir`)
writes one message as the game sends it (our engine, another car's, the effects, the
ambience) and the native mixer's first 3 s of it. Build the game for the web as the
flake's `wasm` steps do but with `--profile release-dev` (a `wasm-release` build runs out
of memory here) and `wasm-bindgen --target web` into the same folder, copy
`web/audio.js` and `web/audio-text.js` beside it with a page that compiles the module,
runs `audio.js` in an `OfflineAudioContext` (44.1 kHz, stereo), posts the message to the
node's port before `startRendering` and compares the output with the reference. Serve it
from 127.0.0.1 (`python3 -m http.server`: a worklet needs a secure context) and open it
in headless Chromium (`nix shell nixpkgs#chromium`, `--headless=new
--enable-logging=stderr`, the page's `console.log` comes out as `CONSOLE` lines). It
matched at once (no offset: the messages arrive before the module is up), 3.6·10⁻⁶ RMS
apart over 0.22 (−96 dB; wasm's float maths isn't the native C library's), max 1.8·10⁻⁵.
The page as shipped (`web/index.html` with a hook counting `carSimAudio.post`,
`--use-angle=swiftshader --enable-unsafe-swiftshader
--autoplay-policy=no-user-gesture-required`) ran the worklet with the game posting a
message a frame and no errors. A browser with a real output device (Firefox above all)
was not tried here.
