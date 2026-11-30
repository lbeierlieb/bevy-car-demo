# Plan: a second map, Dresden

Gerach stays. Dresden is added as a second map, baked from Saxony's open DGM1 and
OpenStreetMap the same way as Gerach. Each server runs one map, and playing alone lets
you pick one.

## Assumptions (to confirm or correct)

1. **Data.** GeoSN (Landesamt für Geobasisinformation Sachsen) provides DGM1 for free
   through its "Offene Geodaten" portal. It has 1 m grid spacing, comes as GeoTIFF (or
   XYZ text) in 1×1 km or 2×2 km tiles, uses ETRS89 / UTM zone 33 (EPSG:25833), and is
   licensed under Datenlizenz Deutschland – Namensnennung 2.0 (credit "© GeoSN" /
   "Geodaten Sachsen"). This isn't verified yet. The exact per-tile download URL, whether
   tiles come zipped, and the pixel type (float32 like Bavaria's?) are unknown, so
   step 1 checks them before any code is written. One catalogue entry is marked
   "non_open", which is probably a harvesting error, but the license has to be checked
   on GeoSN's own page.
2. **UTM zone 33.** Dresden (13.7° E) lies in zone 33. Today everything assumes zone 32
   (`osm::utm32`, the bake's tile lookup, the editor's frame). In zone 32 the tiles would
   be rotated by about 3.7° against the map grid, so the Dresden map's frame should be
   aligned with zone 33. The zone becomes part of each map's description.
3. **One map per server.** A server runs one map, given by `--map` (and a matching
   option in the NixOS module), with its own shops, events, spawn and database. Players
   don't switch maps inside one server. Playing alone: the start menu asks which map.
4. **The client has both maps.** Natively, both `.terrain` files ship in `assets/`, and
   the game loads the one the server names. The server doesn't stream the map. Only
   Gerach stays embedded in the binary (as the fallback, and for the tests). On the web,
   the page fetches the Dresden file next to the wasm when needed, so the download only
   grows for people who play Dresden.
5. **Area.** About 7 × 6 km centred near 51.053° N, 13.78° E: Altstadt, Neustadt,
   Johannstadt, Striesen, Blasewitz, Loschwitz and Weißer Hirsch, including the Elbe
   meadows and bridges (Albertbrücke, Waldschlößchenbrücke, Blaues Wunder) and the climbs
   up the Elbhang (about 140 m height difference). The final size depends on the trial
   bake's file size (see step 3).
6. **Tests stay on Gerach.** `Terrain::baked` stays Gerach, so the hundreds of existing
   tests don't change. Dresden gets a few tests of its own (parses, the road network is
   connected, its race routes and heist escapes are valid).
7. **Names.** Place names are real (as Gerach's are). Shops, banks and events get
   made-up names, as the cross-cutting rule says.

## Steps

1. **Check the data source.** Find GeoSN's per-tile download (URL pattern, 1 km or 2 km
   tiles, zip or plain, GeoTIFF pixel type, EPSG:25833), download one Dresden tile into
   the scratchpad and decode it with the bake's TIFF reader. Confirm the license and the
   exact credit wording. If GeoSN only offers interactive downloads, fall back to the
   INSPIRE ATOM feed (it's listed as a service), or ask the user to download the tiles
   into `tools/bake/cache` by hand.
2. **Bake: regions and zones.** Generalise `osm::utm32` to any zone (only the central
   meridian changes), and let `Frame` carry its zone. Turn `Dgm1` into an elevation
   source per region: Bavaria (zone 32, bayernwolke URL, 1 km tiles) and Saxony
   (zone 33, GeoSN, its tile size, zipped if need be). The bake picks the region from a
   `--region` argument or from where the centre is. Cache file names get the region so
   tiles don't collide. Gerach must bake byte-identical afterwards (compare against the
   committed file).
3. **Trial bake.** Import and bake 2 × 2 km of the Altstadt/Neustadt around
   Albertbrücke. Measure the file size per km² (Gerach: 0.19 MB/km²; a dense city will
   be mostly 2 m chunks, so I expect 2–4× that), the bake time, the number of buildings
   and fences, and the conflict count. Look at it in the editor and take screenshots
   (bridges over the Elbe, the river itself, cobbled streets, dual carriageways, the
   tram lines). Then choose the final size; the full map at 0.5 MB/km² would be about
   20 MB. The Overpass import is one query, which may be too big for a city. If so,
   import in tiles (the import already merges into an existing file).
4. **Maps as data.** One table of maps: name, OSM file, terrain file, centre, size,
   zone, region, default spawn, shops and events files, attribution text. It replaces
   `BAKED`/`TERRAIN_FILE`/`Spawn::DEFAULT` (`src/terrain.rs`) and
   `MAP_FILE`/`CENTER`/`SIZE` (`src/editor/mod.rs`). The editor and race editor take a
   map name (`cargo run --bin editor -- dresden`; Gerach by default), and F5 bakes the
   open map.
5. **Choosing the map in the game.**
   - Server: `--map gerach|dresden` (default gerach) loads that terrain and refuses
     shops, events and spawn points that aren't on it (which the route checks largely do
     already). NixOS module option `map`.
   - Protocol: the client currently sends its map's fingerprint in `Hello`, and a
     different one is refused. Instead, the server first says which map it runs (name +
     fingerprint), and the client loads that one if it has it. Otherwise it's refused
     with "this game doesn't have the map X". `PROTOCOL` bump.
   - Playing alone: the start menu gets a map choice. The game's own server
     (`net/local.rs`) takes that map's shops, events and spawn.
   - Web: the page fetches `dresden.terrain` when it's chosen (to check: how the server
     serves the page's files today).
   - Per-map details: the about text (`menu/central.rs`), the map view (M), traffic and
     police (built from the roads, so presumably fine), the rescue helicopter.
6. **Dresden content.** A spawn, `assets/dresden/shops.cfg` (one of each kind, made-up
   names), `assets/dresden/events.cfg`: a car hunt, a heist with escape points, and
   races made with the race editor (for example a loop through the Altstadt and a sprint
   up the Elbhang). The user's ideas take precedence here.
7. **City-specific problems** found in step 3, fixed or put in the backlog:
   - The Elbe: is a 100 m wide `natural=water` area just coloured ground today? What
     happens when a car drives into it (the lidar has the water surface)? It needs at
     least a surface that stops or wrecks cars, or the banks closed off.
   - Building density: draw calls, collision obstacles and memory with tens of thousands
     of houses. Measure the frame time in the screenshot tool, both near the centre and
     on the bridges.
   - Tunnels and underpasses (e.g. at the Hauptbahnhof): check how the bake handles
     `tunnel=yes`.
   - Tram tracks in the streets aren't drawn (accepted), and one-way streets for traffic
     (check whether traffic obeys `oneway`).
   - The number of road-into-building conflicts: the editor fixes them, and that's a
     lot of hand work in a city. Only the worst ones get fixed.
8. **Notes and docs.** README "The map and baking it" (two regions, zones, commands for
   both maps), "Data attribution" (GeoSN, dl-de/by-2-0), `CLAUDE.md` (Apps, Sandbox
   workflow: the Dresden bake command), `src/editor/CLAUDE.md`, `src/net/CLAUDE.md` (map
   choice in the handshake). Then delete this plan.

Each step is its own commit. Steps 1–3 come first and decide the size, and whether
Dresden is worth it.

## Open questions for the user

- The area: is the eastern Elbe valley right (Altstadt to Loschwitz/Weißer Hirsch), or
  do you want something else, e.g. more of the south (Südvorstadt, Plauen, the climbs to
  Coschütz) or the Dresdner Heide's forest roads?
- Does Dresden need to work on the web from the start, or native first?
- Should a server be able to switch maps later (a map vote, several maps on one
  server)? That plan doesn't cover it.
