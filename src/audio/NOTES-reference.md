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

## Listening offline

**Listening offline**: `ENGINE_WAV=dir ENGINES=M50,B16 cargo test --profile release-dev
write_engine_wavs -- --ignored --nocapture` renders each factory engine (all without
`ENGINES`) to `dir/<code>.wav` (23 s; idle, three blips, full-throttle pull from 2000 rpm
to the redline, lift-off, cruise, pass-by at 90 km/h from 8 m via the remote-car path),
plus `<code>-inside.wav` and `<code>-switch.wav`. Raw levels, same program every time,
so renders before and after a change compare. Measured with numpy (order levels over
the pull, envelope modulation at half orders).

`write_effects_wav` (ignored, `EFFECTS_WAV=path`) renders the sound effects.

## Web audio, checked headless

Checked in headless Chromium (pinned nixpkgs, `--use-angle=swiftshader
--enable-unsafe-swiftshader`) with a script hooking `AudioContext` and
`AudioBuffer.copyToChannel` (cpal copies every buffer through it) reporting state and
RMS, clicks via DevTools `Input.dispatchMouseEvent`.
