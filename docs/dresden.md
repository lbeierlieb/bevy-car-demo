# Plan: a second map, Dresden

Gerach stays. Dresden is added as a second map, baked from Saxony's open DGM1 and
OpenStreetMap the same way as Gerach. A server runs one map, set when it starts
(user's decision: no switching without a full restart), and sends it to clients that
don't have it.

## Decided (user's decisions)

- **The server sends its map.** A client that doesn't have the server's map (by
  fingerprint) downloads it from the server and caches it, keyed by the fingerprint.
- **Web clients have no map built in.** They always get it from the server (the web only
  joins the server the page came from) and cache it in the browser.
- **The native game starts on Gerach as now**: Gerach stays built in, and there's no map
  choice in the game. A native client joining a Dresden server downloads and caches
  Dresden like a web client.
- **One map per server.** It's set at startup (`--map FILE`, and the NixOS module's
  `map`), along with that map's shops, events and spawn. Changing it means restarting
  the server.
- **Area:** Südvorstadt is included. To the south the map reaches at least Nürnberger
  Straße and the Nossener Brücke. The river and its bridges are wanted. Neustadt
  matters less.
- **The rectangle:** 13.701–13.783 E, 51.029–51.0695 N, imported and baked as
  `51.0493 13.742 5760x4512` (see assumption 3).
- **Buildings:** outlines that fill their rectangle poorly are split by the bake into
  rectangle-like pieces, each built as a house with a flat roof (no gables). Building
  true outlines in the game is in the backlog, if the boxes look too blocky.

## Assumptions (to confirm or correct)

1. **Data (confirmed, step 1).** GeoSN (Landesamt für Geobasisinformation Sachsen)
   offers DGM1 for free download, without a login, in 2×2 km tiles named by their
   south-west corner in UTM kilometres (both even):
   `https://geocloud.landesvermessung.sachsen.de/public.php/dav/files/JCcXyifaNdLDnxZ/dgm1_33<E>_<N>_2_sn_tiff.zip`
   (e.g. `dgm1_33410_5656_2_sn_tiff.zip` for 410–412 km E, 5656–5658 km N; about 13 MB).
   The pattern and the share id are in the batch download page's script
   (geodaten.sachsen.de, "Batch-Download", product `DGM1_TIFF_2km`), which also lists
   the few tiles that don't exist. Each zip holds `dgm1_33<E>_<N>_2_sn.tif` (2000×2000
   float32, LZW, rows north to south, no-data -9999, as Bavaria's tiles but twice the
   size), a `.tfw`, a `.tif.aux.xml` and an `_akt.csv` with the survey date (Dresden
   tile: 2024-11-30). CRS ETRS89 / UTM zone 33N (EPSG:25833), heights DHHN2016. License
   (GeoSN's "Allgemeine Nutzungsbedingungen" for the online data, under the Sächsische
   Geodatennutzungsverordnung): Datenlizenz Deutschland – Namensnennung – Version 2.0;
   credit "Quelle: GeoSN, dl-de/by-2-0" (electronic media; the dataset's URI optional),
   and since the bake changes the heights, a note that the data was changed.
2. **UTM zone 33 (done, step 2).** Dresden (13.7° E) lies in zone 33. `osm::utm` takes
   any zone, `Frame` carries its centre and zone, and the bake takes the zone of the
   region it takes the lidar from (`Region` in `tools/bake`: Bavaria zone 32, Saxony
   zone 33, picked from the centre). The baked file (version 17) says its frame after
   the header's base height, and `Terrain::frame` has it. Gerach was re-baked: all but
   the header is byte for byte the same. The editor still uses its own `CENTER` (step 4).
3. **The rectangle (confirmed by the user).** From real
   coordinates (Overpass): the Nossener Brücke runs 13.706–13.715 E, 51.037–51.042 N
   (partly `highway=construction`: it's being rebuilt, so that part isn't a road in the
   bake); Nürnberger Straße 51.030–51.036 N, 13.717–13.730 E; the Waldschlößchenbrücke
   13.777 E, 51.061–51.067 N (Bautzner Straße at its north end 51.067); Albertplatz
   (Innere Neustadt) 51.063 N; the Wiener Platz tunnel 51.041 N, 13.733 E; the Großer
   Garten's Hauptallee to 13.771 E. The rectangle the plan guessed (to 51.066 N) would
   cut the Waldschlößchenbrücke's north end. Proposed: 13.701–13.783 E,
   51.029–51.0695 N, i.e. `bake import 51.0493 13.742 5760x4512` (60 × 47 chunks,
   26 km²), roads stopping 30 m inside the rim. At the trial's 0.35 MB/km² that is about
   9 MB (8–10 MB: the Großer Garten and the Elbe meadows are cheaper, Südvorstadt and
   Johannstadt about as dense; building relations and split pieces add about 4 %). The import is
   about 6× the trial's (8 MB of XML): about 50 MB in one Overpass query, which the
   public server should take (Gerach's 81 km² went in one); if it's busy, import in two
   halves (the import merges).
4. **Map transfer.** Messages are at most 1 MiB (`MAX_MESSAGE` in `net/quic.rs`), so the
   map is sent in pieces over the reliable stream, after the hello and before the car
   arrives. The client shows progress. The client checks the result against the
   fingerprint (the file's FNV hash, as now). Natively it's cached as a file in the
   game's storage folder. On the web it's cached in IndexedDB, because `localStorage`
   (what `storage.rs` uses there) holds only about 5 MB, and the map is
   tens of MB. The server sends pieces at a limited rate so a download doesn't starve
   the other players' state updates.
5. **Tests stay on Gerach.** `Terrain::baked` stays Gerach (embedded for the native
   build and the tests, not for wasm), so the existing tests don't change. Dresden gets a
   few tests of its own, reading the file from `assets/`: it parses, the road network
   is connected, and its race routes and heist escapes are valid.
6. **Names.** Place names are real (as Gerach's are). Shops, banks and events get
   made-up names, as the cross-cutting rule says.

## Steps

1. **Check the data source.** Done: see assumption 1.
2. **Bake: regions and zones.** Done: see assumption 2.
3. **Trial bake.** Done: 2016 m square around 51.053 N, 13.745 E (Altstadt, Augustus-,
   Carola-, Albertbrücke), in the scratchpad (not committed: the real import of the
   chosen rectangle brings the same data). The import took 36 s (8 MB of XML, 54 584
   nodes, 9 688 ways); the bake 9.5 s once the four GeoSN tiles were cached, 200 MB of
   memory. 1 429 KiB for 4.06 km² = 0.35 MB/km² (1.8× Gerach); 409 chunks at 2 m, 32 at
   8 m. 1 432 roads (with waterways), 815 buildings, 441 barriers, 1 709 areas, relief
   58 m; 93 roads moved off buildings, 80 still in one and 34 barriers on roads (114
   conflict markers). Seen in the game (the trial file put in place of
   `assets/gerach.terrain`, a shot with `PLACE` and `CAMAT`):
   - The Elbe (a `natural=water` multipolygon) is a blue ground area at the lidar's
     water surface, drivable; the `waterway=river` centreline adds a 6 m water strip.
   - Bridges (Augustusbrücke, Albertbrücke, Marienbrücke) span the river as flat decks
     with parapets. The Carolabrücke isn't in OSM as a road any more (collapsed), so
     it's missing, as decided.
   - Building multipolygons weren't baked (88 relations in the trial: the Zwinger,
     Residenzschloss, Landtag, Neues Rathaus, Neumarkt quarters…), and 48 % of the
     footprint area was in outlines filling less than 80 % of the rectangle the game
     builds on them (courtyards covered, corners in the street). Done: relations are
     baked, and poorly filling outlines are split into flat-roofed pieces (README,
     "The map and baking it"). Trial after that: 892 outlines, 317 split, 1 936 houses;
     rectangles 1.13× the outlines' area (was 1.45×), 7 % of it under 80 % fill;
     1 480 KiB.
   - `tunnel=yes` roads are baked on the surface like any road (only kept from being
     moved): the Wiener Platz tunnel (outside the trial) would lie across the square.
     Most of the trial's tunnels are underground car parks (`service`, `layer=-1`).
   - Tram tracks (`railway=tram`) aren't imported; tram streets are ordinary roads.
     Surfaces: 965 `sett` and 1 498 `paving_stones` ways (cobbles) next to 1 548 asphalt.
   - The road profile solver's last two rounds stopped at their 400-sweep limit without
     settling (Gerach: 30–43): something in the city (bridges, tunnels or the many
     short ways) keeps it moving. Results still look right (median 0.01 m off the
     lidar, max 5.5 m), but check before the real bake.
   - `barrier=retaining_wall` (136 ways) isn't built; `city_wall` and `wall` are, as
     1.5 m walls along the Terrassenufer.
   Full map (step 3b). Done: `bake import 51.0493 13.742 5760x4512 ../../map/dresden.osm`
   in one Overpass query, 41 s: `map/dresden.osm` 36 MB (247 460 nodes, 52 262 ways, 380
   relations). Bake to `assets/dresden.terrain`: 143 s with the six new GeoSN tiles
   downloaded (about 1 GB of memory at its peak; most of the time in the profile solve,
   ~50 s, which never settles: see below), the same bytes again from the cache; 9 713 KiB
   (9.9 MB, 0.37 MB/km²), 60 × 47 chunks (2 615 at 2 m, 205 at 8 m), relief 90 m. 8 733
   roads (with waterways), 10 168 building outlines of which 2 142 split, 14 636 houses,
   2 967 barriers, 5 768 areas, 10 795 curbed corners, 178 708 tie places. 1 049 roads
   moved off buildings, 813 still in one and 262 barriers on roads (1 075 conflict
   markers in `map/dresden.conflicts.gpx`). Profiles: median 0.01 m off the lidar, 95 %
   0.09 m, 99 % 0.19 m, max 6.3 m; all four rounds at 400 sweeps. Why: networks of bridge
   ways (the Marienbrücke, whose northern approach is tied to a parallel road, and the
   bridges and ramps around the Hauptbahnhof's west side) hang almost free of the lidar
   and couple from road to road only at shared nodes, so the block sweeps crawl (~1 mm a
   sweep at the end). Over-relaxation 1.5–1.93 and conjugate gradients with the sweeps as
   preconditioner didn't settle either; left as it is, in the backlog.
4. **Maps as files.** Done: `editor [MAP]`, `races [MAP] [ROUTE]` (Gerach by default; a
   name, `map/<name>.osm` or `assets/<name>.terrain`, paired by name: `MapFiles` in
   `src/editor/mod.rs`). Centre, size and zone come from the baked file (it has the frame
   and the size), so a new map is baked by hand once. F5 bakes the open map into its
   baked file; the conflicts file follows the map file's name.
5. **The server's map.** Done: `server --map assets/dresden.terrain` (default
   `Terrain::load`, Gerach), NixOS `services.car-sim.map`; shops, events (routes) and
   the spawn are on that map. Without `--spawn`, `Spawn::for_map`: `Spawn::DEFAULT` on
   Gerach (by the frame's centre), else the paved road nearest the map's centre (in
   Dresden at (11, −40), about 260 m east of the Altmarkt: a quiet street between
   lawns and blocks; good enough until step 7 stores a spawn). Tests in
   `src/terrain/dresden.rs` read the file from disk (parse, zone 33, the spawn, 99 % of
   the road length in one network: 8 699 roads, 515 km, 51 networks). Stopgap until step
   6: play Dresden natively by starting the game from a directory whose
   `assets/gerach.terrain` is the Dresden file (README, "Multiplayer").
   Checked: a server with `--map assets/dresden.terrain` let in a game started on the
   Dresden file (a joined shot, traffic round it). Shots (Dresden in place of
   `assets/gerach.terrain`, `PLACE` and `CAMAT`): the Altstadt (boxes, no dome on the
   Frauenkirche; the Neumarkt cobbled, other squares grass by land use), Südvorstadt
   (blocks and gables look right), the Waldschlößchenbrücke (deck over the Elbe, both
   carriageways), the Nossener Brücke area. Seen wrong: by the Hauptbahnhof one huge
   gabled box over the Wiener Platz (a big outline built as one house; its roof and walls
   tower over the square), saw-tooth dark pieces along the Waldschlößchenbrücke's north
   end, and long dark wall-like strips across the Elbe meadows and next to the Nossener
   Brücke (barriers or `highway=construction`? not looked into). Frame time can't be
   measured here (lavapipe renders on the CPU): still open for step 8. Playing alone on
   the Dresden file uses the repo's Gerach shops and events and Gerach's spawn (the
   game's own server has no map of its own), so its markers sit at the rim.
6. **Sending the map.** Change the handshake: instead of refusing a different
   fingerprint, the server answers the hello with its map's fingerprint and size. A
   client without that map asks for it, receives it in pieces with progress shown,
   checks it, caches it and loads it, then joins as usual. Native: a file per
   fingerprint in the storage folder. Web: IndexedDB. The wasm build drops the embedded
   map. Old caches are cleaned up (keep the last few maps). `PROTOCOL` bump. Joining
   stays possible for a native client on a server running Gerach without any download.
   Design:
   - **Handshake.** `Hello` keeps its layout (protocol, the map the game is on, name,
     password), so an old page's hello is still read and refused with the Ctrl+F5 hint,
     now only for an older `PROTOCOL` (a different map no longer means a stale page).
     A hello on another map isn't refused: the server answers `ToClient::MapIs {
     fingerprint, size, piece }` and leaves the player waiting, not counted as present.
     The game finds the map (natively the built-in Gerach, then the cache; on the web
     the cache) or downloads it, loads it, and says hello again on it; that hello is let
     in as before. The game is always on one map, and the server lets in only a hello on
     its own, so prediction and replays run on the server's map.
   - **Transfer.** The game asks for pieces by number (`ToServer::MapPiece`), at most 4
     in flight; the server answers each with `ToClient::MapPiece { index, bytes }` on the
     reliable stream, 256 KiB each (well under `MAX_MESSAGE`), from all downloads
     together at most `MAP_RATE` (4 MiB/s) a second, so a download can't crowd out the
     states other players are sent, and one slow player can't pile up more than 1 MiB.
     The piece size is the server's (in `MapIs`), so tests use tiny pieces. Pieces come
     in order; one out of order or of the wrong length, or a whole file whose FNV hash
     isn't the fingerprint, ends the join ("The map from the server was damaged"),
     nothing cached. A server without its map file (tests) still refuses another map.
   - **Loading at run time.** The driving app's map-bound state is few things, built
     once from `Terrain`: the obstacles in it (`obstacles::build`), the road network
     (`Network`), the scenery's builders (already rebuilt on `scenery::Reload`, the
     editor's re-bake), the map view's layers (`MapView::rebuild`), and the camera's
     view before there's a car. Shops, events and the car come from the server after the
     welcome, so they're placed on the new map anyway. So the map is switched in place
     while joining, before there's a car: parse, obstacles and network are built off
     the main thread natively (a thread; inline on the web, which has none), then one
     exclusive step puts the new `Terrain` and `Network` in, sends `Reload`, rebuilds
     the map view, points `Spawn` at the new map and drops our car (the server gives
     one, placed by it). Restarting the app (natively) was rejected: the game can't
     restart a Bevy app from inside without losing the window, and the web can't at all;
     building the world only after the download was rejected because the native game
     shows Gerach before joining, and "Play alone" after a Dresden server would need it
     again. Same path back: "Play alone" is joining the game's own server on Gerach, so
     the game on Dresden is told `MapIs` and loads its built-in Gerach (a second or two,
     no download). The web build starts on a small empty placeholder (`Terrain::empty`)
     until the server's map is loaded.
   - **Caches.** Natively `~/.cache/car-sim/maps/<fingerprint>.terrain` (written to a
     `.part` file and renamed once checked, so a broken download leaves nothing; a
     cached file is checked by its hash when read, and deleted if it doesn't match); the
     last 3 used are kept (by modification time, touched on use). On the web an
     IndexedDB database `car-sim-maps` (stores `maps` and `used`), the same 3 kept;
     written in one transaction.
   - **Progress.** The joining panel says "Looking for the map", "Downloading the map"
     (a bar with MB of MB), "Loading the map"; Cancel drops the connection and whatever
     was downloaded.
   Done (`net/map_file.rs`, PROTOCOL 103; notes in `src/net/CLAUDE.md`, "The server's
   map"). Checked natively against `server --map assets/dresden.terrain` (shots): a
   fresh cache downloaded the 9.9 MB in 3–8 s under lavapipe (the game asks for pieces
   once a frame, and the headless game runs a few frames a second; at a normal frame rate
   the server's 4 MiB/s sets it, ~2.5 s), then read it in 1.65–1.9 s on its thread (the
   file 1.3–1.5 s, obstacles 0.24 s, road network 0.1 s), joined and drove; joining again
   used the cache. Gerach's built-in file reads in about the same. The wasm binary
   is 16.2 MB smaller without the map (a `release-dev` wasm build: 132.2 → 116.0 MB;
   the Nix `web` package's fat-LTO link was killed for memory in the sandbox, so its
   size wasn't measured: ~43.9 MB before, so ~27.7 MB expected). Not tried in a browser
   here (none with WebTransport and a trusted certificate in the sandbox): see the
   backlog.
7. **Dresden content.** Done but the races (the user makes those in the race editor).
   Spawn `-1789 922 34`: Zwickauer Straße in front of the climbing gym's lot, facing
   north-east (`dresden_spawns_on_zwickauer_strasse`). `assets/dresden/shops.cfg`: one
   shop of every kind, all on the gym's lot for now (user's decision), about 10 m apart
   along its lanes, each selling its whole category (user's decision;
   `dresden_shops_sell_their_whole_category` proves it both ways). `assets/dresden/events.cfg`:
   "Car Hunt Zwickauer Straße" (−1732, 923) and the heist "Kreditkasse am Altmarkt"
   (−349, 5) with escapes at 1.6 km (Hübnerstraße), 2.3 km (Oederaner Straße, over the
   Nossener Brücke's open carriageway) and 3.4 km (the Waldschlößchenbrücke's north end)
   (`dresden_heist_escapes_are_on_the_banks_roads`). Tests in `src/terrain/dresden.rs`.
8. **City-specific problems** found in step 3 (see there), fixed or put in the backlog
   (also: the profile solver's sweeps, `highway=construction`; buildings are done):
   - The Elbe: a 100 m wide `natural=water` area is only coloured ground today, and
     the lidar holds the water surface. Cars need something that stops or wrecks them
     there, or closed-off banks.
   - Building density: draw calls, collision obstacles and memory with tens of
     thousands of houses. Measure frame time near the centre and on the bridges.
   - Tunnels and underpasses (Wiener Platz at the Hauptbahnhof): check `tunnel=yes`.
   - Tram tracks aren't drawn (accepted). Check whether traffic obeys `oneway`.
   - Road-into-building conflicts: fix only the worst by hand.
9. **Notes and docs.** README "The map and baking it" (two regions, zones, commands for
   both maps), "Multiplayer" (`--map`, the download), "Data attribution" (GeoSN,
   dl-de/by-2-0). The about text in `menu/central.rs` names the current map's sources.
   Also update `CLAUDE.md` (Sandbox workflow), `src/editor/CLAUDE.md` and
   `src/net/CLAUDE.md` (map transfer, caches). Then delete this plan.

Each step is its own commit. Steps 1–3 come first, and decide the rectangle and whether
Dresden is worth it before the network work (step 6) starts.
