# Notes: Menus

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/menu/`; keep it up to date.

## Menus

Rules (user's decisions):

- Every menu must be fully usable with six buttons (up, down, left, right, choose, back)
  plus a menu button, so a gamepad or a wheel alone does everything (except typing:
  chat, name, server address, a run's name); the mouse keeps working. Shops, the dyno
  (ECU grids too) and events follow the same rules.
- Sizes don't follow the display scaling: egui's zoom (`mod.rs`, `scale`) comes from the
  display's pixels (`graphics::display_pixels`), so on the web, where a render resolution
  below 100 % gives the canvas fewer, the menus keep their size on the screen (softer).
- One central menu (Esc, a pad's Start, or a button bound to "Open menu") holds what a
  driver needs, so someone who doesn't know the keys or lacks a button finds everything
  there. **No pause and no parking brake** while it's open (not even alone).
- Font: Ubuntu Regular and Medium (`assets/fonts`, Ubuntu Font Licence; egui's own Light
  is too thin).

Where things are (`src/menu/`): `mod.rs` (`LookPlugin`: zoom, fonts, style, `to_points`,
`scene_text`), `nav.rs` (`MenuInput`, the focus), `kit.rs` (`Panel` and the rows),
`central.rs` (the central menu), `curve.rs` (the curve editor), `travel.rs` (the quick
travel window, below). The control profiles and their binding are in "Control
profiles" in `src/input/CLAUDE.md`.

The laptop (`src/laptop.rs`, `LaptopPlugin`; the part is in "Gadgets: sensors, gauges,
the laptop" in `src/catalogue/CLAUDE.md`): ECU tuning while driving, a window with
`ecu_ui::tuning` and `ecu_ui::knock` showing only what the ECU reads
(`EcuPanel::laptop`). It edits a draft ECU, swapped into the car only while drawn and
sent (`Connection::laptop_tune`) once it differs from the car's, no block is being
edited and it has been left alone for `SETTLE`; a refusal puts the draft back to the
car's ECU.

"Seat and mirrors" (`src/adjust.rs`, `AdjustPlugin`; opened from the central menu, so by whatever drives
it): a window low over the dash (`Place::Low`) in the driver's view, a slider each way for the seat or
one mirror, "Reset" back to as made. Picking a mirror out of the picture turns the head to it. It keeps a draft until the server's word is on the car, asks at most
every `GAP`, and closes once the car goes faster than a crawl through a village; the seat only moves
standing. What the seat and mirrors are: "Seats and mirrors" in `src/catalogue/CLAUDE.md`.

### Navigation (`nav.rs`)

- `MenuInput` comes from every device: the keyboard's arrows, Enter and Esc; any pad's
  D-pad, South, East and Start; the buttons bound in the profile's Menus mode and its
  "Open menu" (Driving's; which count when is `read_wheel`'s, see "Control profiles" in
  `src/input/CLAUDE.md`). A pad's standard buttons work the menus while one is shown
  even if the profile drives with them; outside a menu only when it doesn't
  (`Profile::drives_with`, the map's bindings counting while it's open).
- Directions from pads and bindings go to egui as arrows (`MenuInput::pushed`, repeating),
  the keyboard's own arrows are egui's already (`pressed` and `held` have both).
- **No axes, not even the left stick**: pedals report as sticks, and a clutch would
  scroll the menus.
- Pad and wheel directions and choose go into egui as arrow keys and Enter
  (`hand_to_egui`), so egui's own focus navigation moves between widgets. Only Enter
  chooses: `hand_to_egui` drops egui's Space key events.
- A menu calls `claim(ui, rank)` (the kit's `Panel` does): the highest rank shown keeps
  the focus in it (`kit::rank`); a text field being typed in elsewhere keeps it.
- Handing the focus in, `claim` eats that pass's Enter; otherwise the Enter that opened
  the menu (going into a shop) chooses its first row.
- The mouse: a widget of the menu holding the focus takes it when pressed
  (`take_pressed`, in `kit::allocate` and the text field's row). egui's own dropping of
  the focus on a click elsewhere is off (`SurrenderFocusOn::Never`): a menu left without
  a focus has `claim` give it to the first row, which scrolls the list to the top.
- Text fields end typing on a press outside themselves (`drop_on_press_outside`).
- Widgets outside a claiming menu never take the focus (watching's bar while driving: its
  buttons are for the mouse, the menu has the same). egui wants the keyboard while
  anything has the focus, and the shield would then keep the keys from the driving.
- **Nothing outside a claiming menu is focusable**: egui's arrows pick the nearest
  widget in the pressed direction among every layer's focusable widgets, drawn or
  covered: one under a menu's row (a bar's buttons under the central menu) takes
  the focus from the menu's rows and the arrows stop working the menu. Buttons there are
  `kit::mouse_button`, clicks and drags `kit::MOUSE_ONLY` (egui's `Sense::click()` and
  `drag()` are focusable); `kit::tests::the_arrows_walk_every_row_beside_the_race_bar`.
  Should one slip through, `claim` gives the focus back to the row it came from (stuck
  there, not thrown to the top).
- Lists scroll to a newly focused widget from inside their scroll area (`follow_focus`:
  a scroll area ignores targets set before it).
- While a menu has the focus, `ShieldPlugin` keeps keys from the game. While one is
  shown (`MenuFocus::active`: any menu that claimed in the last pass, **focused or not**;
  a screen with nothing focusable, the central menu's Weather, still takes back),
  `read_wheel` (which runs before the shield) takes nothing from keys or pad and wheel
  buttons, pedal actions included. Axes and the shifter's gates go on.
- "Back" and the menu button are taken in order (`MenuSet`): `Top` (the central menu,
  the quick start), `Windows` (shops, scenes, lobbies, the map), `Open` (a back nobody
  took opens the central menu). In a scene `shops::SceneBack` hands back to the scene's
  window.
- **"Close menu"** (`Nav::Close`, unbound by default; user's decision) closes whatever is
  open, fully: `MenuInput::closing` makes every `take_back` say yes, frame after frame,
  while something takes it (at most `CLOSE_FRAMES`; `nav::end_closing` ends it once
  nothing did), the central menu closes whole from any screen (`closed_one`), and it never
  opens the central menu. Something that isn't a menu takes only a pressed back
  (`take_pressed_back`: watching a player).
- The map (M, "Open map"; closed by "Close map", also M, or back) moves with the arrow
  keys, which `map::take_arrows` takes before `read_wheel` (what it takes is gone from
  `ButtonInput` though still down, so it follows what's held by the key events themselves), and with
  the Map mode's move buttons; its zoom buttons zoom it (`WheelInput::map_move`, `map_zoom_in`/`out`).
- It opens with the car in the middle, at the zoom it was left at (the first time, and on another
  map, at `map::FIRST_SCALE`).
- The map's ground is an image of the land use colours at `map::PIXEL` metres a pixel
  (roads, water and houses are drawn over it as lines), so Gerach's fits WebGL 2's 2048
  texture: a finer pixel passes it and four times the memory, barely sharper zoomed in.
- Each pixel is a byte first (`map::image_byte`: its land class, whether steep; 0 off
  the map), coloured by `pixel_color`: a streamed map's layer carries the whole map's
  bytes (`Overview::image`), and its houses (`map::houses`), so the map shows all of
  it whatever chunks are here.
- Roads are drawn simplified: each at a few Douglas–Peucker tolerances
  (`map::TOLERANCES`), built a few roads a frame after the ground image, the coarsest
  level off by at most half a screen point drawn (`OFF_BY`; closer in, the road's own
  points), and only the pieces on screen, points under `MIN_STEP` apart skipped
  (`cut_line`, also the apps' `MapLines`). Never draw every point of every road on
  screen: zoomed out that is over a million points, far too much of egui's
  tessellation for a frame (`map_view_cost`, ignored, times it on the streamed layer).
- The minimap (`src/map/minimap.rs`; bottom left while driving, or round the watched car) draws
  the map's own layers and lists (`MapMarks`, `MapLines`, `MapCars`), without labels: something
  new on the map goes into those, never into one of the two alone, so what an event or the
  server hides on the map is hidden there too.
  - It asks a grid (`src/map/near.rs`, built with the layers in their budget) for the pieces of
    roads and the houses near, never all of them: under 0.2 ms a frame with egui's
    tessellation wherever one is (`map_view_cost` has its rows).
  - egui clips only to rectangles: at the rounded corners lines and polygons are cut by hand
    (`Window`), the frame drawn over their ends.
  - What's up is the car's heading, eased (`Up`), not the way it moves: reversing, standing and
    sliding leave it calm, a spin turns it no faster than `FASTEST_TURN`. Our car is where its
    entity is drawn (`car::Ahead`).
  - What the driver is pointed at (`MapTargets`: where an event's bar has an arrow, so a race's
    next gate and a hunt's hunted, `events::bar`'s `point`) is an arrow at its edge while it's
    out of view. Only what the bar gives the direction of (a hunted player is told how near the
    hunters are, not where), and the destination.
  - Hidden while the map, a menu (`MenuFocus::active`), a shop's scene (`Away`) or the dyno's room
    is open. Whatever else goes in the bottom left corner stands above it, by `Room` (the chat).
  - Its settings are on the Display screen, kept in `display.cfg`; its place is held clear of
    the gauges, the marker's offer and the upper half at every window and menu size
    (`it_keeps_to_its_corner`).
  - "Map data © OpenStreetMap contributors" stays on the map (M), a key away; the minimap has no
    room for it.
- Directions (`src/map/directions.rs`, the game's): a click on the map, or "Set destination" at the
  cross in its middle, sets the destination (a mark near it: that one, with its name); setting it
  again there or the x beside its name clears it, as do arriving and leaving the server. The
  client's alone, no message.
  - The way is the quickest along the roads (`Times`: `traffic::network::speed` where the traffic
    drives, slower on tracks and service roads), one-way roads their way only, turning round and
    hairpins costing time, so it sets off the way the car heads. Nothing leads over the edge's
    barricades. It's worked out again once the car has been off it for a moment; the old one
    stays until then.
  - It runs on the roads' graph and search shared with the races (`src/road_graph.rs`, with
    each its own `Weigh`), not on the traffic's `Network`: that one lacks tracks and narrow roads, and
    the game has none once joined.
  - The graph is made when the first destination is set, kept for that map. It and each search are
    on a thread of their own, on the web in `BUDGET` a frame: a new step in them must be small
    (a road, a node), never a pass over all the roads' points.
  - Following looks only at the way near where the car was on it (`Route::follow`), and a `MapLine`
    is drawn only where its boxes are in view: a way across the whole map costs a frame what a
    short one does.
  - Hidden (kept, not followed, no click taken) while an event has something of its own on the map
    or the car is in a private round; not followed on a trip by rocket.

### The kit (`kit.rs`)

Menus are built from `kit::Panel` and its rows; read `kit.rs` for the list. The events'
menus are the server's, drawn on the kit by `events::menus` (see "Events").

- Focusable widgets go through `kit::allocate`: a disabled one gets another id. egui
  keeps an id among the arrows' targets while it's drawn, so a row disabled under the
  focus would take it and drop it.
- Rows that come and go (a warning, a status) shift egui's automatic ids of every widget
  after them, and a focused widget below loses the focus. Put such parts in
  `kit::scoped` (an explicit id; `Ui::push_id` still counts on the parent's ids).
- Left and right on a toggle, choice or slider lock the horizontal arrows
  (`set_focus_lock_filter`).
- `text_field` takes Esc itself (egui would drop the focus); a pad's or wheel's back
  while typing is Esc.
- Selectable labels are off: one took the focus and dropped it.
- ECU tables are one focusable widget with a cursor (`ecu_ui::Mode`). While the grid has
  back (`EcuPanel::takes_back`), the window hands it over (`EcuPanel::back`) and its
  prompt line says what it does (`back_label`).
- **Any text whose size follows the camera goes through `menu::scene_text`** (a ladder of
  sizes). egui's font atlas holds glyphs per exact size, so text in perspective fills it
  until egui rebuilds it and panels flicker. Under lavapipe the rebuilds show no gap, so
  shots can't catch it.
- Every app adding `EguiPlugin` adds `ui::GlyphsInTimePlugin` beside it: it orders
  bevy_egui's font texture writes before `AssetEventSystems`, else new glyphs (a size or
  letter not drawn before) reach the GPU a frame late and new text is blank for a frame.
- Under Xvfb the window never has focus, and egui's `Response::has_focus` asks for it:
  the kit uses `kit::focused` (egui's memory), so shots show the focus. egui's own
  sliders don't take arrows in shots. A panel's first showing is an invisible sizing
  pass. Shots press keys for egui with `TAPS` (see the `screenshots` skill).

### The central menu (`central.rs`)

- No "Back to driving" row (the prompt line says how), no engine or parking brake rows,
  no fullscreen on Main (user's decisions).
- In-game actions (reset, map, camera, the ECU log) are pressed for the driver through
  `input::MenuPresses`, as the wheel's next frame.
- Going into a screen starts at its first row; back focuses the row gone into (rows on
  different screens share egui's automatic ids).
- An event round's rows are the server's (`View::central`, drawn by
  `events::menus::rows_in`).
- Main's parts that come and go (watching, quick travel, the weather, the round's rows)
  and everything after them are each in a `kit::scoped` of their own, so no row's id
  depends on what's shown above it.
- Settings are saved by their own resources: sound in `audio::SoundSettings`
  (`sound.cfg`), display in `Display` (`display.cfg`; `camera::apply_fov` puts the
  fields of view on the lens unless a shop's scene has it), graphics in the `visuals`
  skill. No time of day among them: the game always shows the server's (user's
  decision; "Server time" in the `visuals` skill).
- The Graphics screen: "Mirrors" and "Mirror resolution" come after the crops (what they do: "Mirrors"
  in the `visuals` skill). A row whose setting only matters with another (the mirrors'
  resolution) stays shown, so the screen's rows don't move.
- "Wider with speed (chase)" (Display, beside the fields of view; user's decision on
  the place): the chase view widens from town to motorway speed (`camera::widening`),
  following the followed car's speed with a lag (`WIDEN_RATE`), so no frame's change
  counts as a cut for motion blur (`skip_cuts` looks only at the camera's place and
  turn) or smears. The driver's view never widens. On by default at
  `camera::SPEED_FOV` (user's decision).
- Controls → "Bindings of …" (user's decision on the structure) is a hub: a screen per
  mode (`Screen::Mode`; its rows by `sections`, Driving's in five: driving, brake and
  gears, camera, car, other; the Menus screen ends with the guide, "Set up the menu
  buttons, one by one", `Nav::GUIDE`), "Steering and pedals" (`Screen::Pedals`: the
  throttle by gear, the curves, the stick's screen, the countersteer help's choice, the
  pedals' dead zone and the wheel base; see "Keys and buttons" in `src/input/CLAUDE.md`),
  and the whole profile's rows (the keyboard's defaults, the Xbox controller's, clearing). What a binding took is
  said under its row (scoped) until the mode's screen is left.
- Whom one may watch is `watching::why_not`; Quit is `client::leave`.
- "Quick travel" (Main, under the two submenus; only where the server has travel points
  and not in an event's round) opens the quick travel window and closes the menu.

### The quick travel window (`travel.rs`)

The trip itself is the server's (see "Quick travel" in `src/travel/CLAUDE.md`).

- The map fills the screen left of the kit's panel (`Place::Right`), drawn by
  `MapView::paint_land` (the map's own layers, built from startup), dragged and zoomed
  with the mouse only; the travel points are dots with their names. It opens fitting
  all the points and the car, then keeps where it was.
- The panel lists a button per point (its distance on the right): with keys, a pad or a
  wheel the list is the way (user's decision: the list is enough; the map isn't
  worked by the menu buttons). The point whose button has the focus is drawn picked on the map.
- A click on a point or a button asks the server (`Connection::travel_to`); what stops
  it here (no car, in a shop, carried already, in an event) shows instead and the ask
  isn't sent, the rest is the server's refusal, shown in the panel. The window closes
  once the server has the car (`Spectating`'s notice), and back closes it.
