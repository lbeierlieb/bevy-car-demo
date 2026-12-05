# Plan: laptop tuning, sensors and gauges, map editing

Being built; once done, what's worth knowing moves into the notes ("Menus", "ECUs",
"Shops", "Server authority"), what's left open into the backlog, and this file goes.

## 1. Map editing as states (`ecu_ui.rs`, dyno and laptop alike)

| State     | Arrows                                   | Choose                    | Back                     |
|-----------|------------------------------------------|---------------------------|--------------------------|
| Browse    | move the cursor; up/down off the edge leave | start a selection      | the menu's usual         |
| Selecting | stretch the block                        | close it → Editing        | drop the selection       |
| Editing   | up/down raise/lower all selected by a step (preview); left/right nothing | apply → Selecting | discard preview → Selecting |

While Selecting or Editing the grid keeps the focus (a grab like the curve editor's,
`CentralMenu::grabbed`/`cancel_grab`), the prompt line says what choose and back do.
Mouse: click starts, click closes, wheel or up/down edit, click/Enter apply,
right-click/Esc cancel; double-click picks a value; Raise/Lower/Set rows stay and act on
the closed selection without losing it.

## 1b. Injectors on the ECU page

The injector flow and dead time sit on the dyno's "Injectors and knock" tab, where
players miss them (swapped injectors ran rich, fixed by editing VE). The ECU page gets an
"Injectors" section: fitted vs what the ECU thinks, a warning when they differ, a
"Use the fitted injectors' figures" row, and the flow/dead time sliders (shared with the
injector page).

## 2. Sensors and gauges

Parts at tuning shops, none on factory cars, display only (no simulation, no snapshot):
- Tire temperature sensor: four optional chassis slots, one per corner.
- Gauges, one optional dashboard slot per kind on every chassis:
  - tire temperature gauge: the HUD's tire panel (temperatures, wear, pressure), corners
    without a sensor a grey outline; without the gauge no tire panel (coolant and fuel
    stay, the car's own);
  - lambda gauge: wideband λ with a rich/lean bar; needs the wideband sensor;
  - knock light: flashes (~0.2 s held) when the knock sensor hears knock; needs it.

## 3. Laptop

- `Laptop` kind, optional slot "Laptop" on every chassis, tuning shops.
- Central menu, In-game actions: "ECU tuning (laptop)" with a laptop fitted (a reason
  shown with a locked ECU or a carburettor); a right-hand panel, driving goes on.
- Same `ecu_ui::tuning` as the dyno (maps, settings, saved tunes, injectors, knock
  control); readings only what the ECU reads.
- `ToServer::LaptopTune(Ecu)`: the server checks laptop, programmable matching ECU, a
  rate limit; sets the ECU, sends it back as a move. Maps sent on apply, sliders once
  settled. `PROTOCOL` bump.
- The dyno needs no laptop.

## Order

1, 1b, 2, 3; commits each, `check.sh` green.
