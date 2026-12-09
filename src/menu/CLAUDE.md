# Notes: Menus

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/menu/`; keep it up to date.

## Menus

Rules (user's decisions):
- Every menu must be fully usable with six buttons (up, down, left, right, choose, back)
  plus a menu button, so a gamepad or a wheel alone does everything (except typing:
  chat, name, server address, a run's name); the mouse keeps working. Shops, the dyno
  (ECU grids too) and events follow the same rules.
- Sizes don't follow the display scaling.
- One central menu (Esc, a pad's Start, or a wheel button bound to "Menu") holds what a
  driver needs, so someone who doesn't know the keys or lacks a button finds everything
  there. **No pause and no parking brake** while it's open (not even alone).
- Font: Ubuntu Regular and Medium (`assets/fonts`, Ubuntu Font Licence; egui's own Light
  is too thin).

`src/menu/`:
- `mod.rs`: `LookPlugin` (in `ui::UiPlugin`): egui's zoom so a point is a pixel in a
  1280×720 window and grows with the window (`pixels_per_point`: the smaller of
  height/720 and width/1280, times `Display::ui_size`, saved in `display.cfg`); fonts and
  style; selectable labels off (one took the focus and dropped it). `to_points` turns
  `Camera::world_to_viewport` positions into points (scenes' egui-painted screens, the
  shops' floating labels).
- `nav.rs`: `MenuInput` from every device: keyboard arrows/Enter/Esc; any pad's D-pad,
  South, East, Start unless the driving has them bound; the wheel's buttons bound to
  `Action::Menu(Nav::…)`. **No axes, not even the left stick** (pedals report as sticks:
  a clutch scrolled the menus; the map zooms with shoulders and triggers as buttons).
  Held directions repeat (0.4 s, then 0.08 s). Pad and wheel directions and choose go
  into egui as arrow keys and Enter (`hand_to_egui`), so **egui's own focus navigation**
  moves between widgets.
  - A menu calls `claim(ui, rank)` (the kit's `Panel` does): the highest rank shown keeps
    the focus in it (its first widget gets it); a text field being typed in elsewhere
    keeps it. `claim` keeps a focus asked for before its widget is drawn. Handing the
    focus in, `claim` eats that pass's Enter: egui focuses the first row at once, and
    the Enter that opened the menu (going into a shop) chose it. Shots only show this
    from a panel's second showing (the first is an invisible sizing pass).
  - The mouse: a widget of the menu holding the focus takes it when pressed
    (`take_pressed`, in `kit::allocate` and the text field's row), and egui's own
    drop-the-focus-on-a-click-elsewhere is off (`SurrenderFocusOn::Never`, set in
    `style`). Otherwise a click left the menu without a focus and `claim` gave it to the
    first row, scrolling the list to the top. Text fields end typing on a press outside
    themselves (`drop_on_press_outside`: the kit's, the chat). Widgets outside
    a claiming menu (the race bar) never take the focus: egui wants the keyboard while
    anything has it, and the shield would keep the keys from the driving.
  - Lists scroll to a newly focused widget from inside their scroll area
    (`follow_focus`: a scroll area ignores targets set before it); the focus ring is
    drawn at the end of the pass, clipped to what's in view, not while the mouse is in
    use.
  - While a menu has the focus, `ShieldPlugin` keeps keys from the game and `read_wheel`
    (which runs before the shield) takes nothing from keys or pad/wheel buttons, pedal
    actions included; axes and the shifter's gates go on.
  - "Back" and the menu button are taken in order (`MenuSet`: Top = central menu and
    quick start, Windows = shops, scenes, lobbies, the map, Open = a back nobody took
    opens the central menu).
- `kit.rs`: `Panel` (title, scrolling contents, prompt line naming the device's buttons;
  `Place::Center` or `Right`); rows `button`, `button_with`, `submenu`, `submenu_with`
  (showing its value), `toggle`, `option` (one of a few rows, a ring filled on the
  one picked; greyed where it can't be), `choice`, `pick` (any values), `slider` (left/right
  step), `swatches` (one widget the arrows pick in, for a picker screen of its own),
  `branch` (a tree's row with an explicit id, indented, open/closed arrow, a line of why
  under it; left/right kept for the caller: the fitting window's tree),
  `progress`, `section`, `note`, `info`, `warning`, `text_field`.
  - The events' menus are the server's, drawn on the kit by `events::menus` (rows by
    id, see "Events").
  - `choice` cuts a value too long for its row short (…) before the label.
  - Ranks (`rank::`): WINDOW 10, START (start menu) 20, CENTRAL 30, INTRO (quick start) 40.
  - Left/right on a toggle, choice or slider lock the horizontal arrows
    (`set_focus_lock_filter`). ECU tables are one focusable widget with a cursor
    (`ecu_ui::Mode`): browsing, the arrows move it and leave at the top and bottom
    edges (`move_focus`), choose starts a block; selecting, the arrows stretch it and
    choose closes it; editing, up/down raise/lower the block, choose keeps, back puts
    back (then selects again; back again drops the block). While the grid has back
    (`EcuPanel::takes_back`), the window hands it over (`EcuPanel::back`) and its prompt
    line says what it does (`back_label`).
  - Only Enter chooses (`hand_to_egui` drops egui's Space key events; typing a space is
    text).
  - Focusable widgets go through `kit::allocate`: a disabled one gets another id, since
    egui keeps an id among the arrows' targets while it's drawn, and a row disabled under
    the focus took it and dropped it, `claim` then sticking on the first row.
  - `text_field`: a row the arrows pass over; choose starts typing, Enter keeps, Esc
    throws away (the field takes Esc itself: egui would drop the focus and `claim` give
    it to the first row), focus back on the row; a pad's or wheel's back while typing is
    Esc.
- `src/laptop.rs` (`LaptopPlugin`, sandbox): "ECU tuning on the laptop" in In-game actions
  (shown with a laptop fitted, `items::Gadgets`) opens a right-hand window (rank WINDOW)
  with `ecu_ui::tuning` and `ecu_ui::knock` (`EcuPanel::laptop`: the readings only what the ECU reads,
  `ecu_readings`; "Correct VE" by a wideband sensor the ECU reads). It edits a draft ECU
  swapped into the car only while drawn, sent (`Connection::laptop_tune`) once it differs
  from the car's, no block is being edited and it's been left `SETTLE`; a refusal puts
  the draft back to the car's ECU. Back: the grid's while it has it, else closes; closes
  when away or the laptop is gone.
- Id scopes: rows that come and go (a warning, a status) shift egui's auto ids of every
  widget after them, so a focused widget below loses the focus. Put such parts in
  `kit::scoped` (an explicit id; `Ui::push_id` still counts on the parent's ids).
- `central.rs`: Main = In-game actions (reset, map, camera, the ECU log, pressed for the driver
  through `input::MenuPresses` as the wheel's next frame; "Look in the trunk", view only;
  the special rescue), Settings (Driving aids, Controls, Sound (`audio::SoundSettings`:
  on/off, volume, the ambience's volume, `sound.cfg`), Display (UI size, the driver's and chase view's vertical
  field of view (`Display::driver_fov`/`chase_fov`, degrees; `camera::apply_fov` puts
  them on the lens unless a shop's scene has it), fullscreen), Graphics (see the
  `visuals` skill)), an event round's rows from the server (`View::central`, drawn by
  `events::menus::rows_in`: what it is, a time trial's restart) and leaving (as
  `Rules::leave` calls it), "Stop watching NAME" first while watching another
  player, Money (what's in the wallet, while joined), Online ("Players (N)", a screen of
  its own: each a row choosing them to watch, disabled with the reason in a round, a
  shop or without a car: `watching::why_not`; alone or off a server "Join a server"
  instead, not on the web), help
  and credits, Quit (back to the start menu, `client::leave`; shown while on a server). No "Back to driving" row (the prompt line says how), no engine or
  parking brake rows, no fullscreen on Main (user's decisions). Controls: the profile in
  use (a choice), its name, its bindings (guided setup of the menu buttons, fill with the
  keyboard's defaults, clear; under Full power the submenu "Throttle on keys by gear":
  six sliders, back to the defaults, see "Keys and buttons" in `src/input/CLAUDE.md`),
  force feedback, the curves, "Stick steering" (see "Stick steering" there), the fixed
  keys.
  - Going into a screen starts at its first row; back focuses the row gone into (rows on
    different screens share egui's automatic ids: the push clears the focus).
- **Control profiles** (`input/mod.rs`): keys are bindings like pad inputs
  (`Input::Key`/`Input::Pad`); `WheelConfig::profiles` (4) and `active`. The first is
  `Profile::keyboard()` (WASD (no arrows: they're the menus'), Space, Q/E, I, R, C, B,
  M, L (ECU log), left Shift full power); the others start empty ("set one up for a gamepad, one for
  a wheel").
  - One input per action (user's decision): binding replaces what the action had (two
    `bind` lines for one in a `wheel.cfg`: the later). An input belongs to one action per
    profile, except an axis's two halves can go to two pedals (stick up throttle, down
    brake: `Binding::other_half`, same rest, opposite `full`; `Profile::labels` adds
    "up"/"down"). Binding an input another action has takes it from that one, and the
    row bound says so in a warning ("N was Horn's; Horn is now unbound": `input::Taken`,
    from `Profile::bind`'s return; kept until the next binding or leaving the bindings,
    drawn in a `kit::scoped` under each row so it doesn't move the focus).
  - Clearing a row: Left on it, or a right-click (not while binding).
  - Steering, the looks and pedals bind only on a clear push (`CLEAR_PUSH` 0.5 of an
    axis from where it was when the capture first saw it, and `CLEAR_RATIO` 2× as far as
    any other axis of that device), a pedal then once pushed through and released to
    under 15 %; a whole axis binds only to an axis, never a button. With the first axis
    past 0.15, a stick pushed left with a little up/down drift bound steering to the
    pedals' axis and took it from them (`one_stick_steers_and_works_both_pedals`). On a
    wheel base that's half its axis: 135° at the car's 540°, more if the game can't set
    the base's range.
  - Only the profile in use drives (`read_wheel` turns it into `WheelInput`; `drive`, the
    camera, reset and the map read only that).
  - Steering by keys or buttons is `Action::SteerLeft`/`SteerRight` (rate-limited), by an
    axis `Action::Steer`. Looking around by a stick: `Action::LookSide`/`LookUp`, whole
    axes like steering (`Action::whole_axis`; bound by pushing left/up, no keys),
    `WheelInput::look` (dead zone `LOOK_DEADZONE`); the camera adds the smoothed push to
    the mouse's look (driver: head turn up to 2.2 rad; chase: swings round the car up to
    π), back to the front when let go.
  - Fixed, never bindable: Esc (menu), H, T, 1, 2, F11, and the menus' arrows/Enter.
  - `wheel.cfg`: `active N`, `profile N name`, then its `bind` lines (`key:KeyW`,
    `axis:…`, `button:…`).
  - Keys and buttons bind when let go, and only one pressed during the binding (the
    Enter that began it isn't bound); bound on the press, it counted at once as what it
    was bound to. While a key is bound (and the frame after), egui gets no key events.
    The capture reads keys from the window's `KeyboardInput` messages, not
    `ButtonInput<KeyCode>`: the row has egui's focus while binding, so `ui::ShieldPlugin`
    resets the keys every frame, and a key let go a frame or more after it went down never
    read as released (headless shots and tests press and release in one frame, so they
    didn't catch it; `a_key_binds_though_the_menu_resets_the_keys`). Esc isn't in `KEYS`:
    it cancels.
  - A pad's standard buttons work the menus while one has the focus even if the profile
    drives with them; outside a menu only when it doesn't.
- The map (M) moves with the arrow keys: `map::take_arrows` takes them before
  `read_wheel`, so they don't steer while it's open.
- Scenes: `shops::SceneBack` hands "back" to the scene's window (back to the car);
  `shops::shop_window` is a right panel. The race bar while driving never claims (it
  would stop the driving); its buttons are for the mouse, the menu has the same.
- Flicker: egui's font atlas holds glyphs per exact size; text drawn in perspective made
  new sizes as the camera moved, filling the atlas until egui rebuilt it and re-sent the
  whole font texture (natively, panels and scene screens flickered in shops).
  `menu::scene_text` (a ladder of sizes) fixes it: **any text whose size follows the
  camera must go through it**. Under lavapipe the rebuilds show no gap, so shots can't
  catch it.
- Gotchas: under Xvfb the window never has focus, and egui's `Response::has_focus` asks
  for it: the kit uses `kit::focused` (egui's memory), so shots show the focus; egui's
  own sliders don't take arrows in shots. Shots press keys for egui with `TAPS` (window
  key events; see the `screenshots` skill).
