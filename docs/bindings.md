# Plan: bindings by mode

Each control profile holds three modes, Driving, Menus and Map; one input per action per
mode (`Action::mode`, `Profile::bind` takes an input only from actions of the same mode).

- Actions: `Nav::Open` ("Open menu") and `Action::Map` ("Open map") are Driving's; new
  `Nav::Close` (Menus, default unbound) and the Map mode's `MapZoomIn`, `MapZoomOut`,
  `MapUp`/`Down`/`Left`/`Right`, `MapClose`. Driving's zoom is the chase camera's only.
- Layers in `read_wheel`: a menu with the focus: Menus (Driving keeps axes and gates, as
  now). The map open: Map's bindings first, and an input bound in Map does nothing in
  Driving; the rest drives. A Menus binding outside a menu works only when its input does
  nothing in the layers in use (the pads' standard buttons' rule). Edges on the raw held
  inputs, so a button switching layers doesn't press again in the new one.
- Lock-out: the keyboard's arrows, Enter and Esc always work the menus and the arrows the
  map (read natively; Menus bindings on them are skipped), shown as the keyboard
  profile's defaults; a pad's D-pad, South, East and Start as now.
- Close menu: `MenuInput` closing for some frames: every `take_back` says yes while
  something takes it; the central menu closes whole; nobody taking it ends it, and it
  never opens the central menu.
- `wheel.cfg`: a `modes 1` line. A file without it is from before: map zoom copied from
  the chase zoom, Close map from Open map, Close menu from Open menu.
- Menu: Controls → Bindings is a hub: Driving (five sections), Menus (with the guide),
  Map, Steering and pedals (throttle by gear, the wheel, curves, stick, countersteer
  help), then the whole profile's rows.
- Tests: per-mode uniqueness, map precedence and fall-through, close from depth and from
  windows, lock-out, migration (also the fake wheel's old file), the menus with the six
  buttons and the menu button, focus on the new screens.
