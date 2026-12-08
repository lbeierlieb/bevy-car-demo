# Graphics presets, one way to show other cars, Quit to the start, the Windows download

**Done already:** the Windows download (commit 6444116: `services.car-sim.web.windows`, the web start menu's button). Skip its parts below (step 4), except a line in the notes if missing.

The user's wishes:
- **Graphics presets** Lowest, Low, Medium, High. Lowest has everything off and renders
  at 50 %. Native defaults to High.
- **Other cars:** drop the "Simulated" choice for other cars; "Carried on" works well.
- **Windows download:** the web server that serves the web version also offers the
  Windows build's zip, and the web version's start menu has "Download the Windows
  build".
- **Quit:** in the in-game menu it goes back to the start menu with the server
  selection, natively and on the web. Today natively it closes the game.

Read first: `src/graphics.rs` (settings, `Graphics::NICEST`, the web defaults), "Menus"
(`src/menu/CLAUDE.md`, `menu/central.rs`'s Quit), "Multiplayer" (`src/net/CLAUDE.md`,
the game's own server for playing alone), the `windows-build` skill, `nix/module.nix`
(`web.enable`, nginx) and `flake.nix` (the `web` and Windows zip packages).

## Assumptions (not the user's)

### Presets

- **Where:** a "Preset" row at the top of the graphics settings: Lowest, Low, Medium,
  High, and "Custom", shown when any setting differs from all four. Picking one sets
  every setting it covers. Changing a setting afterwards shows "Custom".
- **What a preset covers:** everything that costs frames. Shadows, antialiasing, view
  distance, resolution, post-processing, particles, buildings, water, crops, trees
  swaying.
  - **Not covered:** vsync, frame cap, show FPS, day/night, time of day, day length
    (taste, not cost).
  - Lowest: shadows off, no antialiasing, the nearest view, 50 %, post off, particles
    off (or lowest), simple houses and water, crops lowest, no sway.
  - High: today's `Graphics::NICEST`.
  - Low and Medium in between. Their settings are picked by measuring frame time at a
    village spot natively, and are listed in the notes.
- **Defaults:** native defaults to High (as now, `NICEST`). The web defaults to Low:
  close to today's web defaults, resolution by the screen's pixel density as now
  (`settle_resolution`) unless the player picks a preset. Saved settings files keep
  working: a file without a preset just shows whatever it matches, or Custom.
- **Simulated other cars removed:** the "Other cars' motion" setting goes, as does
  the code that simulates other players' cars on our side (`net/remote.rs`, `NEAREST`,
  `driven_here`, their tests). All other cars are carried on (dead reckoning). An old
  settings file's `other_cars` line is ignored. The backlog items about it go too.

### Quit to the start menu

- **In-game:** the central menu's "Quit" (natively and on the web) leaves the server
  and goes back to the start menu with the server list, as at startup.
  - Playing alone, the game's own server thread is stopped.
  - Everything of that session goes: cars, traffic, event views, the HUD, name tags,
    the map if the server sent another one (back to Gerach).
  - Joining again (the same or another server) works without a restart.
- **The start menu natively:** gets "Quit game", which closes the window (today's
  native Quit, moved). The web has none.
- **Leaving cleanly:** this tears everything down in one go. It must follow the rule
  from the crash fix (`docs/round-end-crash.md`): no commands on despawned entities.
  The test is leaving and joining again several times in a row, playing alone and
  against a server in `net/tests`.

### The Windows download

- **Served by nginx:** the NixOS module's web site serves the Windows zip
  (`car-sim-windows.zip`) beside `index.html`.
  - A module option for its package defaults to the flake's Windows zip package, and
    can be switched off. Its link is relative (`car-sim-windows.zip`).
  - The zip is built with the web package's deploy (a mingw cross build; check it
    builds with `nix build .#<windows zip>`; the web build itself can't be built here,
    see "Sandbox workflow").
- **In the game:** the web start menu shows "Download the Windows build". It opens the
  zip's URL relative to the page (a download in the browser, via `web-sys`), so it
  works on any domain.
  - If the server offers none (the option off), the button gets a 404. Not checked
    ahead (no request on startup).
  - Native builds don't show it.
- **The README:** a line that the web version's page offers the Windows build.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Remove Simulated other cars** (setting, code, tests, notes, backlog items).
2. **Presets:** measure, define the four, the row and Custom, the defaults, tests
   (a preset sets what it covers; a saved file reads back as the right preset or
   Custom).
3. **Quit to the start menu,** with tests (leave and join several times, alone and
   against a server; nothing of the old session left: count the entities by kind).
   "Quit game" in the native start menu.
4. **The Windows download:** module, flake if needed, the web start menu's button.
   Check `nix eval` of the module and a build of the zip package.
5. **Screenshots:** the graphics menu with the presets, the start menu (native and the
   web's button if a shot can show the web layout, else natively behind a flag), and
   Lowest against High from the same spot.
6. **Notes:**
   - Graphics in the `visuals` skill, the menus in `src/menu/CLAUDE.md`, the module
     in its own comments and `nix/module.nix` options.
   - Delete this plan.
