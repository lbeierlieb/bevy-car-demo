# Plan: working mirrors

Side mirrors and the interior rear-view mirror that show the world, in the driver's view
only (the user agreed to this plan and its assumptions). Local and cosmetic: nothing goes
to the server.

## How a mirror is drawn

- **Planar mirror done right**: each mirror is a camera at the driver's eye reflected in
  the mirror's plane, looking through the mirror (forward the plane's normal), with an
  off-axis frustum fitted to the glass's outline: a custom projection
  (`Projection::custom`, bevy's `CameraProjection`), infinite reverse-Z like bevy's
  perspective, its near plane just in front of the glass (what's behind the glass, the
  housing and the door, is clipped), its far (for culling) `mirrors::FAR`. It renders
  into an image the glass shows: the glass's faces get UVs from their place in the
  outline's rectangle (fixed per model), so the picture lands as a mirror shows it (the
  flip comes from the geometry: the line from the reflected eye to a point crosses the
  plane where the line from the eye to the point's reflection does). The view follows
  the eye (looking back moves it).
- **Side mirrors slightly wide-angle** (imitating convex mirrors): the camera's window is
  widened by a factor per car and side while the glass's UVs still span the outline, so
  the glass shows a wider, smaller picture. The factor is the model's: a line
  `convex <left %> <right %>` after the header (written by `car.export(convex=…)`; an old
  game can't read it, nor the new tone: `PROTOCOL` bump, as for the lamp tones).
- **Aim**: fixed per car design, in the model (the glass's plane), set for the chassis'
  eye (`corwin.py` aims each glass by its own normal: halfway between the eye and the
  view wanted: the rear glass's middle; behind and a little out, the car's flank at the
  inner edge). Adjusting in the game: later (backlog).
- **Colours**: the mirror cameras render linear HDR (`Hdr`, `Tonemapping::None`, an
  `Rgba16Float` image, no bloom, no grade, no AA, no motion blur); the glass is unlit,
  so the main view's tonemapping and grade (or the in-shader tonemapping without
  post-processing) treat the reflection exactly as the world seen directly. Lamps at
  night stay over 1 (no bloom in the mirror's own picture; the main view's bloom takes
  them as any bright pixel).
- **No shadows in mirrors**: bevy gives every active `Camera3d` the sun's cascades (a
  shadow pass each, a pass over every caster on the CPU); there's no opt-out per camera
  without patching bevy (not allowed). The projection's frustum corners for the cascades
  (`get_frustum_corners`) are a small box far above the camera, so the cascades hold
  nothing: the shadow passes draw nothing and the mirror's world is lit throughout.
  Judged on screenshots; alternative if it looks wrong: real corners near the car.
- **Left out of mirrors**: the main camera gets a second render layer
  (`mirrors::MAIN_ONLY`), the chunks' `Fine` layer and the crops (canopy, tufts) are on
  it alone; the mirror cameras only see layer 0. The editors' camera sees it too.
- **Mirror cameras never confuse the rest**: every `With<Camera3d>` query of the game's
  (sky dome, scenery streaming, sounds, crops, …) gets `Without<mirrors::MirrorCamera>`.

## Model

- A new tone `Mirror` at the end of `car.TONES` (other models' files byte-identical,
  rebuilt to prove it): the reflecting surface. The game finds the mirrors from it: on
  `Mirror.L`/`.R` the side mirrors, on the `Shell` the interior one. Its own colour (a
  dull silver) where no view is drawn.
- The Corwin: both door mirrors made per side (`pieces.whole`, not mirrored: each aimed
  for the driver on the left), round chrome cups with a round glass; an interior mirror
  on the shell (housing, stem to the roof, glass). Near the triangle limit: few faces.
- The cockpit's grey block stays for models without an interior mirror; hidden for
  those with one.
- The Corwin's rear bench is already drawn (`mechanicals::cabin`); a parcel shelf from
  the bench's back to the rear glass's foot is added for a car with mirrors in its
  model (the remade ones), so the mirror doesn't show an empty shell.

## Settings (`graphics.rs`)

- "Mirrors": Off / Rear-view only / All. "Mirror resolution": Low / Medium / High (256 /
  512 / 1024 px along the glass's longer side).
- Presets: Lowest and Low off (so the web's default, Low, is off); Medium all at low;
  High all at medium. Saved like the rest (`mirrors`, `mirror_resolution`).
- On the web it can be switched on (WebGL 2 renders to a float texture with
  `EXT_color_buffer_float`, as bevy's HDR does).

## Cost

- A mirror camera is spawned only for our car's fitted mirrors that the setting
  includes; a missing `Panel::Mirror` has no camera, no image, nothing a frame.
- Active only in the driver's view (not watching, not in a shop's scene, not with the
  map open), with the eye in front of the glass and the glass in the main camera's
  frustum; otherwise `is_active` is false and bevy skips it entirely. Every active
  mirror is drawn every frame (predictable costs, user's rule).
- Measured: CPU spans in town with traffic, cockpit view, mirrors off vs on (the
  screenshots skill's "Measuring a drive").

## Tests

- The reflected camera's pose and frustum: a point seen in the mirror lands on the glass
  where geometry says (the eye's line to its reflection), with and without widening; a
  point behind the glass is clipped; left and right as a mirror shows them.
- Settings read back, presets set them, the web's default is off.
- Cameras inactive outside the cockpit view; a missing mirror panel gives no camera.

## Screenshots

From the Corwin's seat by day with a car behind, at night with lamps behind, each mirror
close, and the setting off; checked for left/right, a level horizon, the flank in the
side mirrors.
