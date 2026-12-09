# Car Sim

A multiplayer car simulation in Bevy, on a real-world low-poly map of a corner of
Upper Franconia around Gerach (Bavaria).

- **Simulation from scratch**: no physics engine. Suspension linkages simulated per
  corner, tires that grip, heat up and wear, engines from a cycle simulation with an ECU
  you can tune, and drivetrains made of parts that slip, wear and break.
- **Multiplayer**: a server simulates every car from its players' inputs; your game
  predicts your own car. Playing alone is a server of the game's own. There's traffic,
  chat, and accounts that keep your cars.
- **Shops** on the map: car dealers, workshops, tuning and engine shops, tire,
  paint, alignment and dyno shops, gas stations, garages and a marketplace. A car is a
  tree of parts, and what's fitted decides how it drives.
- **Events** on the map: car hunts, races and time trials (with AI drivers), drag
  races.
- **Steering wheels and pedals**, with force feedback on Linux; synthesised engine sound;
  day and night.

## Running

```sh
nix develop                        # toolchain and native libraries
cargo run                          # the game (optimised build with fast rebuilds)
cargo run --bin editor             # the map editor
cargo run --bin races              # the race editor: a race's grid and checkpoints
cargo test --profile release-dev   # the tests (they need the optimisation)
```

Without the dev shell: `nix run` runs the game, `nix run .#serve-wasm` serves the web
build at <http://localhost:8080>, `nix build .#windows` cross-compiles a Windows build,
and `nix flake check` builds and lints everything (as CI does on pull requests).

In the game, the quick start shows the keys you need to drive off, and Esc opens the menu
with the rest: settings, controls and bindings for wheels and pads, force feedback, help.

## Running a server

```sh
cargo run --bin server -- --cert fullchain.pem --key key.pem \
    --database cars.db --shops assets/shops.cfg --events assets/events.cfg
server --database cars.db user add NAME    # make an account
```

Run it with a wrong option to see all of them. Without a certificate, the server makes
a throwaway one that only the native game accepts (`CAR_SIM_INSECURE=1 cargo run`).
Browsers need a real certificate. The game and the server must be the same version.

On NixOS, the flake has a module that gets the certificate from Let's Encrypt and can
also serve the web version (its options are described in `nix/module.nix`):

```nix
imports = [ car-sim.nixosModules.server ];
services.car-sim = {
  enable = true;
  domain = "cars.example.org";
  openFirewall = true;
  web.enable = true;
};
```

## The map and baking it

The map's roads, buildings and land use are in `map/gerach.osm`, an OpenStreetMap
file that is ours: imported once and edited since in the map editor or
[JOSM](https://josm.openstreetmap.de/) (it won't be uploaded to OSM). Which parts of the
country are on the map is the chunk list `map/gerach.chunks` (chosen in the map editor's
chunk view, C). `tools/bake` turns the map file and the lidar terrain model into
`assets/gerach.terrain`:

```sh
cd tools/bake && cargo build --release
./target/release/bake import <lat> <lon> <map.chunks>|<width_m>[x<height_m>] ../../map/<name>.osm
./target/release/bake retag ../../map/<name>.osm [<extract.osm>]
./target/release/bake retag ../../map/<name>.osm <lat> <lon> <map.chunks>
./target/release/bake ../../map/<name>.osm <lat> <lon> <map.chunks>|<width_m>[x<height_m>] ../../assets/<name>.terrain
```

With a chunk list, `import` fetches OpenStreetMap for the listed chunks the map file has
nothing for yet and the bake bakes exactly the listed chunks; with a size, both take a
rectangle round the centre. Gerach is baked with `../../map/gerach.osm 50.0118569
10.8455963 ../../map/gerach.chunks ../../assets/gerach.terrain` (the map editor does the
same on F5; its chunk view's "Import and bake" imports first). Only Bavaria and Saxony
have a lidar source.

## Data attribution

- Map data © [OpenStreetMap](https://www.openstreetmap.org/copyright)
  contributors, available under the Open Database License (ODbL). `map/*.osm` is
  derived from it (with our edits) and is available under the ODbL too.
- Elevation: Digitales Geländemodell 1 m (DGM1) © Bayerische
  Vermessungsverwaltung, [geodaten.bayern.de](https://geodaten.bayern.de/opengeodata/),
  licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- Elevation of maps baked in Saxony (none in the repo): Digitales Geländemodell 1 m
  (DGM1), Quelle: GeoSN, [dl-de/by-2-0](https://www.govdata.de/dl-de/by-2-0)
  ([geodaten.sachsen.de](https://www.geodaten.sachsen.de/)); the heights were changed
  (filtered, and cut and filled to the roads) by the bake.
