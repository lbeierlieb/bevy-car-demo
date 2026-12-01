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
- D23T diverter valves at full level (`VALVE_FLOW`), against its exhaust idling outside
  (RMS 0.028; `a_blow_off_valve_is_as_loud_as_the_idle` prints them): vented hiss
  +8.7 dB, recirculating whoosh −7.5 dB (−8.6 inside), the whistle at the shaft's limit
  −8.4 dB. In `write_blow_off_wavs`' render (RMS over idle, outside): the pull's end
  +15.6 dB; the first 0.2 s after lifting at 5500 rpm +15.1 vented, +6.0 recirculating
  (the overrun exhaust dominates; the whoosh ~10 dB under it); inside the two differ by
  under 0.5 dB (the cabin's low-pass).

## Listening offline

**Listening offline**: `ENGINE_WAV=dir ENGINES=M50,B16 cargo test --profile release-dev
write_engine_wavs -- --ignored --nocapture` renders each factory engine (all without
`ENGINES`) to `dir/<code>.wav` (23 s; idle, three blips, full-throttle pull from 2000 rpm
to the redline, lift-off, cruise, pass-by at 90 km/h from 8 m via the remote-car path),
plus `<code>-inside.wav` and `<code>-switch.wav`. Raw levels, same program every time,
so renders before and after a change compare. The program's fill stops at 0.9 (no
boost): a turbo engine plays louder in the game on boost than in its render. Measured with numpy (order levels over
the pull, envelope modulation at half orders).

`write_effects_wav` (ignored, `EFFECTS_WAV=path`) renders the sound effects.

`write_blow_off_wavs` (ignored, `BLOW_OFF_WAV=dir`) drives the D23T's engine model
(harlow.2-3t) through a program (idle, full throttle 2500→5500 rpm, lift there, idle, a
1.2 s stab of boost at 3500, lift, idle; 14 s) with each diverter valve and renders
d23t-recirculating.wav, d23t-vented.wav and each one's -inside.wav.

## Web audio, checked headless

Checked in headless Chromium (pinned nixpkgs, `--use-angle=swiftshader
--enable-unsafe-swiftshader`) with a script hooking `AudioContext` and
`AudioBuffer.copyToChannel` (cpal copies every buffer through it) reporting state and
RMS, clicks via DevTools `Input.dispatchMouseEvent`.
