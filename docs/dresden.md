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

## Assumptions (to confirm or correct)

1. **Data.** GeoSN (Landesamt für Geobasisinformation Sachsen) provides DGM1 for free
   through its "Offene Geodaten" portal. It has 1 m grid spacing, comes as GeoTIFF (or
   XYZ text) in 1×1 km or 2×2 km tiles, uses ETRS89 / UTM zone 33 (EPSG:25833), and is
   licensed under Datenlizenz Deutschland – Namensnennung 2.0 (credit "© GeoSN" /
   "Geodaten Sachsen"). This isn't verified yet. The exact per-tile download URL, whether
   tiles come zipped, and the pixel type are unknown, so step 1 checks them first. One
   catalogue entry is marked "non_open", which is probably a harvesting error, but the
   license has to be checked on GeoSN's own page.
2. **UTM zone 33.** Dresden (13.7° E) lies in zone 33. Today everything assumes zone 32
   (`osm::utm32`, the bake's tile lookup, the editor's frame). In zone 32 the tiles would
   be rotated by about 3.7° against the map grid, so the Dresden map's frame is aligned
   with zone 33. The baked file has to say its frame (centre and zone) so the game and
   editor don't need to know it from elsewhere. This is a format change, and Gerach's
   file gets re-baked once with the new header.
3. **The rectangle**, roughly 5.8 × 4.2 km, centred near 51.048° N, 13.742° E. From
   west to east, it runs from just west of the Nossener Brücke (about 13.70° E) to past
   the Großer Garten and Johannstadt (about 13.78° E, which takes in the
   Waldschlößchenbrücke). From south to north, it runs from just south of Nürnberger
   Straße (about 51.030° N) to the Innere Neustadt north of the Elbe (about 51.066° N).
   That covers Südvorstadt, the Altstadt, Seevorstadt, Friedrichstadt, the Großer Garten,
   Johannstadt, the Elbe meadows, and the Marienbrücke, Augustusbrücke, Carolabrücke
   (partly collapsed in 2024: the map has whatever OSM shows), Albertbrücke and
   Waldschlößchenbrücke. Loschwitz and the Blaues Wunder are left out. The coordinates
   are from memory: step 3 checks the edges on the imported map, and the trial bake's
   size per km² may shrink the rectangle.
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

1. **Check the data source.** Find GeoSN's per-tile download (URL pattern, tile size,
   zip or plain, GeoTIFF pixel type, EPSG:25833), download one tile into the scratchpad
   and decode it with the bake's TIFF reader. Confirm the license and the exact credit
   wording. If GeoSN only offers interactive downloads, fall back to its INSPIRE ATOM
   feed, or ask the user to put the tiles into `tools/bake/cache` by hand.
2. **Bake: regions and zones.** Generalise `osm::utm32` to any zone, and let `Frame`
   carry it. Turn `Dgm1` into an elevation source per region: Bavaria (zone 32,
   bayernwolke, 1 km tiles) and Saxony (zone 33, GeoSN, zipped if need be), picked from
   where the centre is. Cache names get the region. Write the frame into the baked
   file's header. Gerach's heights, roads and chunks must come out unchanged (compare
   everything after the header with the committed file).
3. **Trial bake.** Import and bake 2 × 2 km around the Altstadt and the Carolabrücke.
   Measure the size per km² (Gerach: 0.19 MB/km²; I expect 2–4× that for a city), the
   bake time, building and fence counts, and conflicts. Look at it in the editor and on
   screenshots: the bridges, the river, cobbles, dual carriageways and tram streets.
   Then fix the rectangle. If one Overpass query is too big for the city, import in
   tiles (the import merges into the existing file).
4. **Maps as files.** The editor and race editor take an OSM file (Gerach by default),
   and read centre, size and zone from it or from the baked file. This replaces
   `CENTER`/`SIZE`/`MAP_FILE` in `src/editor/mod.rs`. F5 bakes the open map.
5. **The server's map.** `--map assets/dresden.terrain` (default: the built-in Gerach),
   with `--shops`, `--events` and `--spawn` as today (these are already files and
   arguments). Add the NixOS module option `map`. Also check `Spawn::DEFAULT`: without
   `--spawn`, the server should take a spawn stored for that map, or the map's centre.
6. **Sending the map.** Change the handshake: instead of refusing a different
   fingerprint, the server answers the hello with its map's fingerprint and size. A
   client without that map asks for it, receives it in pieces with progress shown,
   checks it, caches it and loads it, then joins as usual. Native: a file per
   fingerprint in the storage folder. Web: IndexedDB. The wasm build drops the embedded
   map. Old caches are cleaned up (keep the last few maps). `PROTOCOL` bump. Joining
   stays possible for a native client on a server running Gerach without any download.
7. **Dresden content.** A spawn point, `assets/dresden/shops.cfg` (one shop of each
   kind, made-up names) and `assets/dresden/events.cfg`: a car hunt, a heist with escape
   points, and races made with the race editor (for example a loop through the Altstadt
   over two bridges, and a sprint through Südvorstadt). The user's ideas take precedence.
8. **City-specific problems** found in step 3, fixed or put in the backlog:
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
