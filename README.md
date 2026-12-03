# Car Sim

A multiplayer car simulation in Bevy: a server simulates every car from its players'
inputs (playing alone is a server of the game's own), on a real-world map with traffic,
shops, events and heists. What it's built from:

- **Rigid-body chassis**: a hand-written rigid body (force/torque accumulation,
  semi-implicit Euler, gyroscopic term) integrated at 120 Hz. No physics engine.
- **Suspension linkages, simulated per corner at 1.2 kHz.** A double A-arm corner is a
  four-bar linkage (chassis, lower arm, upright, upper arm) with one degree of
  freedom, the lower arm angle θ. The upper ball joint comes from a circle
  intersection, so camber gain, track change and roll centre come out of the arm
  geometry. Steering rotates the upright about the kingpin axis. θ is integrated
  with a generalised force from virtual work (tire force at the contact patch,
  coilover spring and damper, anti-roll bar, bump stops). Each chassis step, every
  corner runs 10 substeps against the chassis extrapolated at constant velocity, and
  the average force is applied to the chassis. MacPherson struts, trailing arms and a
  live axle on leaf springs (one beam for both wheels) are stepped the same way, each
  with its own geometry.
- **Tires**: five ribs across each tread, each sampling the ground under it and gripping
  by its own load, temperature and wear, summed on one Magic Formula curve; relaxation
  lengths, camber thrust, pressure from the carcass' heat, surface and core temperatures
  per rib, compounds (classic, touring, street, sport, race) and sizes like real ones.
- **Engines**: a mean-value engine model running live, with maps baked per build by a
  one-cylinder cycle simulation (valves, runners and headers as acoustic delay lines,
  Wiebe burn, Woschni heat transfer, a knock integral); an ECU that only sees sensors and
  drives actuators (speed-density fuelling, spark, cam switching and phasing, closed-loop
  λ, rev limiter, idle), tunable at a dyno, or a carburettor with jets and a distributor
  on the sixties V8; turbos, Roots and centrifugal superchargers; coolant and oil
  temperatures; knock, valve float, rod and turbo damage per cylinder; fuel with
  starvation in long corners.
- **Drivetrains made of parts**: clutches that slip and wear, gearboxes with synchros
  that wear and gears that wear past their torque rating, automatics with a torque
  converter, open, limited-slip and viscous differentials, a reactive
  all-wheel-drive coupling, drive and prop shafts that break, an automatic clutch without a
  clutch pedal, traction control and ABS as driver aids.
- **Seven cars, six engine families**: the Vireo hatch (B16, B20, B16R), the Merrow V10
  roadster (R80), the Tessel hatch (K20, K20R), the Aldine saloon (K20, K24), the Bothy
  box (K24, all-wheel drive), the Harlow coupé (D23T turbo four or H50 V8, manual or
  ten-speed automatic) and the Corwin, a sixties fastback (F47 pushrod V8 on a
  carburettor, four-speed or three-speed automatic, a live rear axle), each a chassis
  with a low-poly body in
  pieces. A car is a tree of parts the server owns: car dealers sell trims, workshops,
  tuning shops and tire shops fit parts (body panels, aero, suspension, brakes, wheels,
  the engine's bolt-ons, gearboxes, subframes, even the engine behind the seats), engine
  shops work inside long blocks; parts keep their wear, and weight, balance and aero
  follow from what's fitted where. Garages, a marketplace, used parts and used cars.
- **Synthesised engine sound** that follows the cylinder layout: each firing sends a
  pulse through its bank's exhaust resonances (uneven V8 and V10 firing, flat-four
  rumble, turbos, blower whine); sirens.
- **Real-world low-poly terrain**: a 9.6 × 8.4 km area of Upper Franconia, from Gerach
  (96161, Bavaria), Mauschendorf and Sendelbach in the north-west to Rattelsdorf and
  Ebing in the east and Baunach in the south, with Reckendorf, Laimbach, Höfen,
  Daschendorf, Freudeneck and more in between. Elevation comes from the Bavarian 1 m
  lidar terrain model. The map is split into 96 m chunks, each meshed at its own
  resolution: 2 m near buildings and paved roads, 4 m around farm tracks, 8 m elsewhere,
  with seams kept crack-free. Roads (with widths and surfaces from their OSM tags),
  streams, land use and buildings come from OpenStreetMap. Houses are boxes with gable
  roofs fitted to each footprint (city blocks split into flat-roofed pieces) and lit
  windows at night; forests are low-poly spruces
  and broadleaf trees on a jittered 7 m grid. Cars collide with houses, tree trunks,
  fences and guard rails.
- **Streamed meshes**: ground, roads, houses and trees are meshed per 96 m chunk as they
  come within view and freed once left behind.
- **Traffic and police**: drivers on the road network with engines and gears, crashing
  into loose bodies; police chasing a heist's robber, with roadblocks and a helicopter.
- **Looks**: a colour grade, a day and night cycle with lamps, tire smoke and dirt,
  shadows, bloom.
- A map of the whole area (M), a driver's view (C) from a low-poly cockpit, debug gizmos
  for the linkage and forces, and a telemetry panel.

## Running

```sh
nix develop               # toolchain + native libraries
cargo run                 # the sandbox: optimised build (release-dev profile) with fast rebuilds
cargo run --bin editor    # the map editor (native only)
cargo run --bin races     # the race editor (native only): a race's grid and checkpoints
cargo test --profile release-dev   # physics unit tests and headless driving tests (they need the optimisation)
```

The apps are built from the same library: the **game** (`src/main.rs`, with the developer
tools: gizmos and telemetry), the **map editor** (`src/bin/editor.rs`, no
cars; see "The map editor" below), the **race editor** (`src/bin/races.rs`, no cars;
see "The race editor") and the **server** (`src/bin/server.rs`). The game is the list of
plugins it adds to the shared `CorePlugin`. On
native, they read the baked map from `assets/gerach.terrain` at startup, so a fresh
bake shows up without recompiling (the copy built in is the fallback, and the web
build's map).

Or without entering the shell: `nix run` (the game alone, fully optimised; the server
is `nix build .#server`, the editors are run from the dev shell). The web build is served with
`nix run .#serve-wasm` at <http://localhost:8080>. `nix flake check` builds both
targets and runs clippy, rustfmt, nixfmt and deadnix. GitHub Actions runs it on every
pull request.

### Windows

`nix build .#windows` (on x86_64 Linux) cross-compiles the game for 64-bit Windows with
mingw: `result/bin/car-sim.exe` runs on its own (everything is compiled in, no DLLs), and
`result/car-sim-windows.zip` is that with a README and the font's licence, to hand out.
It has the wheel icon (`assets/icon/car-sim.ico`, drawn by `src/icon.rs` and put in by
`build.rs` with mingw's `windres`) and no console window. Settings go to
`%APPDATA%\car-sim`, the engine maps' cache to `%LOCALAPPDATA%\car-sim`. Force feedback
is Linux only; wheels and pedals still work as controls. It isn't part of `nix flake
check` (another full build of Bevy).

## Multiplayer

The game starts with a menu: **Play alone**, or **Join server** with your name, password
and the server's address (`host`, `host:port` or `https://host:port`; the port is 4433
unless said otherwise). The name and password are your account's on that server (its
admin makes accounts); without a password you join as a guest, if the server lets guests
in (nothing of a guest's is kept). The web version only asks for your name and password
and joins the server the page came from. **Play alone** (native only) starts a server of
the game's own in the background and joins it: the same map, traffic, shops and events as
on a server (`assets/shops.cfg`, `assets/events.cfg`), with nobody else there. Your car
(what it's built of, its tune, fuel and wear) is kept: playing alone in
`~/.local/share/car-sim/alone.db`, on a server with an account in its database; you start
in it next time; your ECU tunes are kept with your account too. The server simulates every
car from its players' inputs; your game drives yours at once and takes up the server's
word where it differs (force feedback, sound and the camera stay on your machine). You see
the others near you (within 600 m), with their names over the cars; the menu (Esc), under
the players online, has **Leave the server**.

The server puts **shops** on the map (M shows them): stop on a marker and press Enter (a pad's A, the wheel's choose button) to go straight in (back, Esc, comes out again). Gas
stations take the car up to a pump under their canopy, with 95, 98 and 102 octane
(pumped at 1 L/s; grades mix by volume in the tank, and the engine's knock limit follows); alignment shops put the car on an alignment lift with laser
heads on its wheels, to set camber, toe, tire pressures and the brakes against the
aligner's screen;
paint shops put the car in a spray booth and spray it, or any one body part, in a new paint;
car dealers sell trims (the old car goes into your garage or is traded in); car workshops,
tuning shops and tire shops put the car up on a lift in their workshop and fit what they
sell or what you bring (the old part goes into the trunk); engine shops do the same for
what's inside long blocks, rebore blocks, and swap in an engine they keep for you; and dyno shops put the car on a chassis dyno
in a room under the shop, for power runs, holding it at an rpm and throttle, ECU tuning,
cam timing and the wastegate. A car at a shop is a ghost: other cars drive through it.

It can also put **events** on the map: car hunts, races and time trials, drag races and
heists. The **car hunt** (red markers): stop
on its marker and press Enter to join the lobby there. The first player in is hunted, everyone after
that hunts. The hunted can hand that part to another player, sets the head start
(10 s), the time to get away (10 min), traffic (on), whether the hunters can reset
(R: the rescue helicopter carries them back to the road, which takes a while; the hunted
never can) and the cars (everyone
their own, or muscle vs rally: muscle cars for the hunters, a rally car for the hunted)
and how the hunters win ("Tag them", the default: touching the hunted's car, or keeping
it slow; "Stop them": only keeping it slow), and starts the hunt. It runs in a world of its own: its players see only each other and
the hunt's own traffic, all with names and on the map, and nobody outside sees them.
The hunters wait for the head start, and win once the hunted has been slower than
10 km/h for 10 s (or, tagging, once a hunter's car touches the hunted's); the hunted
wins when the time is up, and sees how far the nearest hunter is. A helicopter follows
the hunted 50 m up, and can't be shaken off: everyone in the hunt sees it from anywhere. Afterwards everyone is back at
the marker, in its lobby, with their own car. Other groups can start their own hunts at
the same marker meanwhile.

**Races** (blue markers) have routes of their own, loops or sprints, made in the race
editor, which needn't start at the marker. Stopped on its marker, press Enter and choose a **time
trial** (alone, against the clock) or a **race**: the first one in opens the lobby
there and sets the route, the laps (on a loop), traffic, whether the cars collide (if not, the other racers are
see-through and pass through each other; traffic still counts) and whether racers can
reset (R: the rescue helicopter carries the car back to the last gate passed, which
takes a while), and starts the race once someone else has joined (as many racers as the route has grid
spots). Everyone is put on the route's grid (pole is the spot nearest the first
checkpoint), held for a countdown, and drives through its checkpoints' gates in order:
a gate missed has to be gone back for. A sprint ends at its last checkpoint; a loop's
lap ends at its first (the first lap includes the way there from the grid). A bar at the top shows the lap,
the place, the time, lap times, the gap to the car ahead and where the next gate is; the
map (M) shows the route. Once the first racer is through, the others have a minute.
The results show in the lobby afterwards, with the best laps (a sprint's whole way) of
the time trials since the server started. A time trial can't reset but can be started
again.

The host can add **AI drivers** to a race (so a race starts with one player and one of
them): each in a car the host picks, at one difficulty for the lobby (easy, medium or
hard; no rubber banding), up to the route's grid spots and as many as the server allows
(`--ai-cars`). They drive the same physics as the players, with made-up names marked
"(AI)", and follow the race's settings. A race has AI drivers or traffic, not both.

A **drag strip** (yellow-green markers) is a quarter mile on a straight road, for two:
the host takes the left lane, alone as a solo run or against an AI opponent, until a
second player joins. Both cars are staged just before the start beam; nothing holds them
at the tree (three ambers half a second apart, then green), so a jump start is a red
light and loses. The server times each run: the reaction, 60 ft, 330 ft, the eighth
mile, 1000 ft and the quarter mile, with the speeds at the eighth and the finish, shown
as a timeslip afterwards. The first over the line wins.

A **heist** (gold markers, a bank) is for one player at a time: choose how much to take
(2 000 to 250 000 €; the more, the more police and the farther the way) and rob the bank.
The server picks an escape point; drive there through the traffic with the police after
you (more cars the more you took, then roadblocks and a helicopter of their own) and
stop on it: a helicopter carries the car to the nearest garage park and the loot goes
into your wallet. Slower than 10 km/h for 5 s with
a police car beside you, you're busted: the car is impounded, and nothing is paid. Giving
up pays nothing either. One heist every 10 minutes.

A server is a program of its own, run headless:

```sh
cargo run --bin server -- --cert fullchain.pem --key key.pem   # options: --port, --traffic, --max-players,
                                                               # --map-players, --map-near, --chat, --name-tags, --shops, --events,
                                                               # --ai-cars, --map, --spawn, --telegram-token-file with --telegram-chat-file,
                                                               # --database (or --database-file), --guests
```

With `--database` players log in to accounts and their cars are kept: an SQLite file
(`--database cars.db`, or `sqlite:///var/lib/car-sim/car-sim.db`), MySQL/MariaDB
(`mysql://user:password@host/db`) or PostgreSQL (`postgres://user:password@host/db`); the
tables are made and updated when the server starts. `--database-file` reads the URL from
a file (when it has a password). Several servers may share a MySQL or PostgreSQL
database: a player plays on one at a time. `--guests on` lets in players without an
account too (by a name that isn't an account's, without a password). The admin makes
accounts with the same program:

```sh
server --database cars.db user add Anna        # asks for the password (or reads a line on stdin)
server --database cars.db user password Anna   # a new password
server --database cars.db user remove Anna     # the account and everything it has
server --database cars.db user list
```

Without `--database` everyone plays by the name they give, and nothing is kept.

Who a player sees of the others on their map (M) is the server's choice:
`--map-players self` (nobody), `near` (within `--map-near` metres, 200 by default; the
default) or `all` (everyone, wherever they are). `--chat off` switches the chat off,
`--name-tags off` the names over the players' cars, `--ai-cars 24` is the most AI
drivers racing at once in all races (0: none; each costs the server about 2 % of a
core). `--shops shops.cfg` says where the
shops are (lines of kind, x, z and name; `assets/shops.cfg`, the repo's list, explains
them); without it there are none. `--events events.cfg` likewise says where the events
are (`assets/events.cfg`), and a race's routes, pasted under the race from the race
editor's export: `route loop NAME` or `route sprint NAME`, then the grid spots (`grid x
z heading`, compass degrees) and the checkpoints (`x z`), a line each. The server finds
the way along the roads between the checkpoints when it starts and refuses a checkpoint
more than 30 m from a road, a route turning back at one, or a lap under 500 m, saying
which. A bank has its escape points under it (`escape x z`), a drag strip its start
line (`strip x z heading`: a point on a road and the compass heading down it).
`--spawn "x z [heading]"` says where players start: the
paved road nearest that map point (x east, z south, in metres, as the gizmos (1) and the
map (M) show them), facing as close to the compass heading as the road allows; without
it, in Gerach (on another map: the paved road nearest its centre).

`--map other.terrain` runs another baked map (without it, Gerach). The shops,
events and spawn are points on that map. A player on another map gets the server's when
joining ("Downloading the map", about 10–16 MB, sent at up to 4 MiB/s shared by everyone
downloading) and keeps it for next time: natively in `~/.cache/car-sim/maps/` (on Windows
`%LOCALAPPDATA%\car-sim\maps\`), in the browser in its IndexedDB; the last three maps
used are kept. The native game starts on Gerach, built in (so joining a Gerach server,
or playing alone, needs no download); the web version has no map of its own and always
plays the server's.

```sh
cargo run --bin server -- --map ~/maps/other.terrain            # in the repo
CAR_SIM_INSECURE=1 cargo run                                    # join 127.0.0.1
```

Gerach is the only map in the repo (user's decision): other maps (Dresden and others)
are baked and kept outside it, each with its own shops, events and start (`--map
other.terrain --shops other-shops.cfg --events other-events.cfg --spawn "x z heading"`).
The repo's tests only check Gerach, and the bake isn't guaranteed to keep baking other
maps the same way.

It needs a real certificate for browsers to join (WebTransport). Without `--cert` and
`--key` it makes a throwaway one, which only the native game joins, with
`CAR_SIM_INSECURE=1 cargo run` (for development). The game and the server must be the
same version.

### A server on NixOS

The flake has the server as a NixOS module, which gets the certificate from Let's
Encrypt and can serve the web version at the same domain (whose **Join server** then
joins this server):

```nix
{
  inputs.car-sim.url = "github:<you>/bevy-car-demo";

  outputs = { nixpkgs, car-sim, ... }: {
    nixosConfigurations.vps = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        car-sim.nixosModules.server
        {
          security.acme = { acceptTerms = true; defaults.email = "you@example.org"; };
          services.car-sim = {
            enable = true;
            domain = "cars.example.org";  # a DNS record pointing at the machine
            openFirewall = true;          # UDP 4433, TCP 80 (and 443 with the web version)
            web.enable = true;            # https://cars.example.org: the game in the browser
            # port = 4433; traffic = 20; maxPlayers = 32;
            # mapPlayers = "near"; mapNear = 200;  # others on the map: "self", "near" or "all"
            # chat = true; nameTags = true;
            # aiCars = 24;  # the most AI drivers racing at once (0: none)
            # Accounts and saved cars (null: none, everyone by name), and guests:
            # database = "sqlite:///var/lib/car-sim/car-sim.db"; guests = false;
            # Where the shops are (null: none), e.g. the repo's list:
            # shops = "${car-sim}/assets/shops.cfg";
            # Where the events are (null: none), e.g. the repo's list:
            # events = "${car-sim}/assets/events.cfg";
            # The map (null: Gerach), e.g. one kept outside the repo, with its own shops,
            # events and start:
            # map = /var/lib/maps/other.terrain;
            # shops = /var/lib/maps/other-shops.cfg;
            # events = /var/lib/maps/other-events.cfg;
            # spawn = { x = 0; z = 0; heading = 90; };
            # Where players start (null: in Gerach, or the centre of another map):
            # spawn = { x = -2984.5; z = -2007.2; heading = 180; };
            # A Telegram bot says who joins and leaves (the token file e.g. from sops-nix):
            # telegram = {
            #   tokenFile = config.sops.secrets.car-sim-telegram-token.path;
            #   chatIdFile = config.sops.secrets.car-sim-telegram-chat.path;
            # };
          };
        }
      ];
    };
  };
}
```

The server runs as `car-sim.service` (`journalctl -u car-sim` shows who joins and
leaves) and takes up renewed certificates by itself, without dropping anyone. Players
log in to accounts, kept with their cars in an SQLite file under `/var/lib/car-sim`
(`database` can be a MySQL or PostgreSQL URL instead; `databaseFile` a file holding one,
read as a systemd credential); `sudo car-sim-user add NAME` makes an account (also
`password NAME`, `remove NAME`, `list`), and `guests = true` lets in players without
one. With
`telegram` set, a Telegram bot tells the chat when the server starts and who joins and
leaves (with how many are on). Make the bot with @BotFather and put its token in one
file and the chat id in another (nothing else in them; the service reads both as
systemd credentials, so they may stay root's). The chat id is yours once you've written
to the bot (it's in `https://api.telegram.org/bot<token>/getUpdates`), or a group's the
bot is in. The flake
also has the packages alone: `nix build .#server` and `nix build .#web`.

## Controls

The game starts with a quick start: the few keys needed to drive off (Esc or "Let's
drive" closes it, H brings it back). **Esc** (or a gamepad's Start, or a wheel button bound to it) opens the
menu: in-game actions (resetting the car, the map, the camera), settings (driving aids,
controls with four switchable profiles of bindings, force feedback, sound, display), the
players online, help. Every menu and shop works with the arrows, Enter and Esc, a gamepad's
D-pad, A and B, or a wheel's buttons bound to the menu, as well as with
the mouse; while a menu has the focus, no key or button reaches the car (pedals and a
wheel's steering do). A text field is a row like any other: choose starts typing, Enter
keeps it, Esc throws it away. Menus and text grow with the window, whatever the display's scaling (the menu
has a size setting on top). When
the car won't do what you seem to want, a hint over the road says why and what to
press: giving gas in neutral, asking for reverse while
rolling, bouncing off the rev limiter in first gear, a stalled or wrecked engine, an
empty tank, or a few seconds of gas without moving (stuck: R).

The keys below are the keyboard profile's defaults (Esc, H, T, 1, 2 and F11 are fixed).
The arrows don't drive (they work the menus and the map); bind them in a profile if you
like.

| Key | Action |
| --- | --- |
| W / S | Throttle; brake |
| Q / E | Shift down / up (R, N, 1 and up; reverse only at a standstill) |
| I | Start the engine after a stall (only with a clutch pedal) |
| A / D | Steer |
| Space | Parking brake: pressed standing it goes on, pressed again it comes off; while driving it brakes only while held. Any gas lets it off. Cars start with it on |
| R | Call the rescue helicopter: it lifts the car and sets it down on the nearest road (in its lane), as it is (fuel, tires and wear stay); about 10 s near a road |
| H | The quick start |
| Esc | The menu (everything else is in it) |
| 1 / 2 | Toggle gizmos (with the car's map coordinates) / telemetry panel |
| F11 | Fullscreen (the browser's on the web; all F keys go to the browser there) |
| T | Chat, on a server that has it on (Enter sends, Esc cancels) |
| C | Switch between chase and driver's view (facing forward) |
| B (hold) | Look back |
| M | Map of the whole area (drag, the arrows or a pad's stick to move, scroll, + - or the triggers to zoom; M or Esc closes) |
| Left-drag, scroll | Orbit and zoom the camera (driver's view: look around) |
| A stick (bind "Look left/right" and "Look up/down" in Controls) | Look around as far as it's pushed (chase view: swing round the car); back to the front when let go |

### Graphics

The menu's Settings, Graphics: shadows (off, low, high), antialiasing (off, FXAA,
MSAA 4×), view distance (near, far), the 3D view's render resolution (50, 75 or 100 %
of the window's pixels; the menus stay sharp), buildings (simple, detailed) and,
natively, vsync and a frame rate
limit. The web starts on the quick settings (low shadows, FXAA, near, 75 % on a
high-density display, simple buildings), native on the nice ones. They're saved to
`~/.config/car-sim/settings/graphics.cfg` (on the web, in the browser's local storage).

### Steering wheel and pedals

Wheels, pedals and shifters work through the system's gamepad support; the keyboard
works alongside as far as the profile in use binds keys. Bindings live in four
profiles: the first is the keyboard's defaults, the others start empty (set one up for a
gamepad, one for a wheel) and are switched in the menu (Esc, Settings, Controls,
"Profile in use"). Open "Bindings of …", choose a control's row, then press a key or move
the control: turn the wheel left, press a pedal fully and release it, press and release
a button or key (up to two inputs each; Left clears a row). "Set up the menu buttons, one by
one" binds the wheel's buttons for working the menus (menu, up, down, left, right,
choose, back), so the wheel alone does everything afterwards. Pedals can rest at either end of their axis. The
bindings and settings are saved to `~/.config/car-sim/wheel.cfg` (on the web, in the
browser's local storage). Switch to the keyboard profile to drive with the keyboard only.

The wheel steers the front wheels directly at a fixed ratio: either end of the
rotation range is full lock, and the steering wheel in the cockpit turns with yours.
On Linux with the [hid-fanatecff](https://github.com/gotzl/hid-fanatecff) driver,
the game sets Fanatec wheel bases to the range on the slider (540° by default) and
restores their own range on exit. Writing the range needs the driver's udev rules
(your user in the `games` group). If it can't, or on other systems, a base turning
farther than the slider gets a soft lock, like in BeamNG: the steering covers the
slider's range and force feedback holds the wheel at either end. The game reads the
base's range from hid-fanatecff; elsewhere, enter it in the menu (or set the base to
the slider's range by hand). The paddles shift like Q/E. Buttons can also be bound to resetting the car (like R), the camera view (like C), looking
back (like B, held) and the map (like M).

With a clutch pedal bound, you work the clutch: let it out to pull away, and press
it to change gear at once (without pressing it, the paddles still shift with the
automatic clutch). Drop it at low revs or stop in gear and the engine stalls; start
it again with the ignition button or I. Without a clutch pedal, the clutch works by
itself and the engine never stalls.

An H-shifter is bound gate by gate (move the lever into each). The gear follows the
lever, and the gearbox is in neutral whenever the lever is between gates; reverse
only goes in near a stop. With a clutch pedal bound, a gear only goes in with the
clutch pressed: move the lever without it and the gearbox stays in neutral until you
press the clutch. Without a clutch pedal, the automatic clutch changes gear. While
an H-shifter is bound and connected, the paddles and Q/E don't shift. The game only knows where a
control is once it has moved: if the lever is already in a gear when the game starts,
it notices at the first move (until then, the gearbox is in neutral).

**Force feedback** (Linux, through the kernel's evdev interface, e.g. with
hid-fanatecff) is what the front wheels do to the steering, worked out from the
suspension as it stands: their side force acts a few centimetres behind the steering
axes, pulling the wheel back towards where the car is going. That trail shrinks as the
tires start to slide, so the wheel goes light before the front lets go. On top come
braking and bumps through the scrub radius, the load through the inclined axes, and
with front- or all-wheel drive the driveshafts' torque: it tugs over bumps under
power, straightens the wheel as the body rolls, and pulls a little to one side behind
a transverse engine, whose shafts differ in length. Full force is about what the
car's front tires reach near the limit, so a light car's wheel is as alive as a heavy
one's. **Road feel** sets how strongly the quick part (bumps, tugs) comes through
against the steady pull (1: as the tires make it; 1.5 to start with). The force
starts at half strength, ramps in over a second, and drops
to zero while the window is in the background. It's rate-limited (full force takes
a fifteenth of a second), so kerbs and crashes don't jolt a direct-drive wheel. Click
**Test: push left** once: if the wheel turns right, tick **Reverse direction**.
Damping and friction come from the wheel base's own tuning menu (on Fanatec bases:
NDP, NFR, INT).

Gizmo colours: yellow for the arms, white for uprights, red for coilovers,
green for the line from each wheel's centre to its contact point, blue for tire normal
force, magenta for tire grip force, cyan for roll centres.

## Code map

| File | Contents |
| --- | --- |
| `src/lib.rs`, `src/main.rs` | The shared `WorldPlugin` and `CorePlugin`; the game app |
| `src/physics/` | Rigid body, suspension linkages, tires, drivetrain, brakes, fuel, collisions, the engine model (`engine/`: hardware, cycle simulation and baked maps, ECU, turbos, superchargers, damage) |
| `src/sim.rs`, `src/sim/`, `src/snapshot.rs` | Multi-rate loop, controls to wheel torques, driving tests; handling tests with a bot driver; a car's state between steps as bytes |
| `src/car.rs`, `src/chassis.rs`, `src/wheels.rs`, `src/spec.rs` | A car's setup from what it's built of, the driver's input; chassis, gearboxes and what fits; rims and tires; what a car is built of, as it goes to the server |
| `src/catalogue.rs`, `src/catalogue/` | The cars and parts there are (the server's catalogue): chassis, engine families, parts, trims, on the wire |
| `src/items.rs`, `src/fitting.rs`, `src/cargo.rs`, `src/owned.rs` | A car as a tree of parts; what shops may do to it (the server's rules); trunks; what a player owns |
| `src/net/`, `src/online.rs`, `src/bin/server.rs` | Multiplayer: protocol, server (cars driven from inputs, `shadow.rs`), prediction, WebTransport, accounts, the garage and marketplace; the start menu; the server app |
| `src/db.rs`, `src/saved.rs`, `src/tunes.rs`, `src/trade.rs` | The server's database (accounts, cars, parts, tunes, offers); a saved car as text; tunes; money and prices |
| `src/shops.rs`, `src/garage/`, `src/gas.rs`, `src/paint.rs`, `src/alignment.rs`, `src/dyno/`, `src/ecu_ui.rs`, `src/dealers.rs`, `src/trunk.rs` | Shops on the map and their scenes: showroom, workshops, garage park, gas station, paint booth, alignment lift, dyno and ECU tuning, used dealers, trunk and parts |
| `src/events/` | Events on the map: car hunts, races and time trials, drag races, heists; lobbies and rounds; AI drivers |
| `src/traffic.rs`, `src/traffic/` | Traffic on the road network, its engines and gears, the police |
| `src/heli/` | The rescue helicopter, the hunt's and the heist's helicopters |
| `src/workshop.rs`, `src/storage.rs` | The game's cache of engine maps the server sent; text files kept between runs (settings, caches) |
| `src/logs/` | Data logs of programmable ECUs: recorded by the server, saved, and their viewer |
| `src/chat.rs`, `src/name_tags.rs` | The chat; the names over other players' cars |
| `src/input.rs`, `src/input/`, `src/wheel_base.rs`, `src/rumble.rs` | Keys, wheels, pedals, shifters and pads; bindings and curves; force feedback (Linux); gamepad rumble on crashes |
| `src/audio.rs`, `src/audio/` | Synthesised engine sound, effects, sirens |
| `src/terrain.rs`, `src/terrain/`, `src/scenery.rs`, `src/buildings.rs`, `src/trees.rs`, `src/fences.rs`, `src/obstacles.rs`, `src/relief.rs`, `src/osm.rs` | Baked map, meshes, ground queries, spawns; streaming chunks; houses, trees, fences and their collision boxes; bumps in the roads; the map file |
| `src/body.rs`, `src/body/`, `src/mechanicals.rs`, `src/looks.rs`, `src/visuals.rs`, `src/livery.rs`, `src/blended.rs` | Car bodies in pieces (models made in Blender, `tools/models/`, sent by the server), what's under them, what's seen and heard of a car, drawing it, the police livery; half transparent meshes in the right order |
| `src/graphics.rs`, `src/grade.rs`, `src/night.rs`, `src/sky.rs`, `src/spray.rs`, `src/water.rs`, `src/wading.rs`, `src/wake.rs`, `src/shaders/` | Graphics settings, colour grade and day cycle, lamps, sky, tire smoke, the water's surface, wading cars' splashes, wet look and wake; the shaders (grade, water, wet) |
| `src/camera.rs`, `src/cockpit.rs`, `src/hud.rs`, `src/map.rs`, `src/help.rs`, `src/menu/`, `src/ui.rs`, `src/debug.rs` | Cameras, the driver's view, HUD, map, quick start and hints, menus, telemetry, gizmos |
| `src/editor/`, `src/race_editor/`, `src/bin/` | The map editor and the race editor; the apps besides the game (server, editors) |
| `src/shot.rs`, `src/icon.rs` | Headless screenshots for `tools/dev/shot.sh` (the `shot` feature); the game's icon |
| `tools/bake` | Separate crate that bakes `assets/*.terrain` from online data |

## The map and baking it

The map's roads, land use and buildings live in `map/gerach.osm`, an OpenStreetMap
file that is ours: it was imported from OpenStreetMap once and is edited from then on
in the map editor (below) or [JOSM](https://josm.openstreetmap.de/) (File → Open,
edit, File → Save). The file
says `upload='never'`, so JOSM won't upload it to OpenStreetMap. Elements keep their
OSM ids; JOSM gives new ones negative ids and keeps deleted ones in the file, marked
`action='delete'`, so a later import doesn't bring them back. The bake only reads the
tags it knows (see `road_style` and `land_class` in `tools/bake/src/main.rs`).

`tools/bake` has three commands. `import` adds what OpenStreetMap has in and around a
map rectangle to the map file (making it if needed), through a single Overpass API
query, keeping only the tags the bake might use. Whatever is already in the file stays
as it was edited, so a new area can be added next to an edited one. `retag` brings back
tags the first import didn't keep (sidewalks, cycle lanes, who may use a path, roof
shapes and colours: `RETAG` in `tools/bake/src/main.rs`) from a fresh extract of the
map's bounds (Overpass, or an OSM file given): it only adds keys an element lacks,
never changes a value, never touches a deleted element and never adds elements, and
prints how many tags it added per key. The bake reads the
map file and the lidar terrain model (DGM1) from the open data server of the region the
map's centre is in: Bavaria's surveying administration (1 km tiles, UTM zone 32) or
Saxony's GeoSN (2 km zipped tiles, UTM zone 33). Downloads are cached in
`tools/bake/cache` (delete it to fetch fresh data; names start with the region), so
re-baking doesn't load the servers again. The map frame is aligned with the region's
UTM zone, like its lidar tiles, and the baked file says its frame (the centre and the
zone). Elevation is box-filtered onto a 2 m grid and land use is rasterised per cell.

Roads are their own geometry (`tools/bake/src/roads.rs`). Each centreline is a
Catmull-Rom spline through the mapped points, sampled every metre, so roads still
meet where they share a point. Heights along all roads are solved at once as least
squares (`profile.rs`): close to the lidar (the median across the road's width, so a
centreline mapped onto a verge still finds the road), with changes of slope costing
enough to smooth out bumps shorter than 80 m on main roads down to 25 m on tracks.
Roads share their height where they meet and bend smoothly where one runs on into
another, and lidar heights far off the profile count less. Bridges get next to no
lidar weight, since lidar shows the ground under them, so their decks span smoothly
between the approaches, over the ground (lowered to below the slab where it would
come up through it). The game draws them as a slab with
parapets (which cars collide with), and its ground query has levels: something at
height y stands on the highest surface at most a metre above it, so cars on a deck
stay on it and roads under it pass beneath. The surface has a crown
(2.5 % on paved roads, 3 % on tracks), and the terrain is cut and filled to it: level
with the road's edge over a metre of shoulder (between two roads, sloping from one's
edge to the other's), then sloping at 0.6 to the natural ground. In the game, a road's
surface (blended where roads overlap, and roads meeting at a junction also over 2 m
past their edges, so where two roads at different grades part their edges meet at one
height: junctions have no steps) is both what is
drawn and what the tires drive on, and the ground is cut out under the roads and
joined to their edges vertex for vertex, so there's no gap under a road's edge and no
terrain coming up through it. At junctions the inside of each turn between two roads
is filled out to a curbed arc that touches both roads' edges as they're drawn (curved
roads and odd angles too); its surface runs smoothly between the roads' edge heights,
and the ground meets it along the arc.

Roads have small bumps on top (`src/relief.rs`), as uneven as their `smoothness` tag
says: `excellent`, `good` (ISO 8608 class A), `intermediate` (B), `bad` (C),
`very_bad` (D), `horrible` (E). Untagged asphalt is `good`, stones `intermediate`,
gravel between `intermediate` and `bad`, dirt between `bad` and `very_bad`. To make
an older stretch of road, split the way in JOSM and tag that part. The bumps are a sum
of waves 0.5 to 20 m long with ISO 8608's spectrum, fading out towards the edges. A
node on (or next to) a road tagged `traffic_calming=bump` (0.6 m long, 8 cm high),
`hump` (3.7 m, 7 cm) or `table` (8 m with 1 m ramps, 7 cm), or `hazard=pothole` (0.8 m
across, 6 cm deep), builds that into the road; `height`, `diameter` and `depth` in
metres change the sizes.

Mapped centrelines are often a metre or two off, and road widths are guesses where
`width` isn't tagged, so roads ran into houses. The bake moves each road sideways off
the building outlines (`tools/bake/src/clearance.rs`), by up to 2 m, tapering
smoothly along it, until its edges clear the walls by 30 cm. Points shared with
other roads stay put, so roads still meet. Bridges and tunnels aren't moved. On the
current map this moves 217 roads and clears 197 of the 303 overlaps. What's left
is written next to the map file as `map/gerach.conflicts.gpx` (not committed),
deepest first. Open it in JOSM (File → Open) as a layer of markers beside the map,
then move the way or tag a narrower `width`. Each marker says the way and the
building, how far the road reaches in, the room between the houses where that's
narrower than the road, and whether it's at a junction (where the road can't move).

Paths are baked like roads but flagged as paths: footways (2 m), cycleways (2.5 m),
paths and bridleways (1.5 m) and pedestrian streets (6 m; their areas are paved land),
a `width` tag winning; the surface by tag, untagged paths and bridleways earth (forest
trails), the rest asphalt. Steps aren't baked. A path's bridge or tunnel lies on the
ground if it's under 30 m long and is left out if longer. Cars can drive on them like on
any road, but they aren't roads for anything that looks for one: traffic, R, the AI
drivers' lines, race routes and the shops' markers keep to the roads
(`Road::for_cars`). Paths get no curbed corners, don't taper into roads and aren't
listed where a barrier crosses them. The map (M) draws them thin and light.

Roads tagged `sidewalk` (`both`, `left`, `right`, or `sidewalk:left` and so on) get a
sidewalk on that side, 1.5 m wide (`sidewalk:width` wins) of concrete slabs, and
`cycleway=track` (or `cycleway:left|right|both`) a 1.8 m red cycle track beyond it
(`tools/bake/src/sidewalks.rs`). They stand on a kerb 10 cm over the road's edge, real
in the physics (bevelled 3 cm at the top, so mounting one at an angle is a bump, and
two wheels up is fine), and run round the curbed corners where both roads have one.
Where a road or driveway meets them they stop with a lowered kerb (2 cm, 3 m long, with
a 1 m ramp), and they're lowered where a footpath crosses. Beside a house they narrow
to 0.8 m and then stop (listed in the conflicts file); roads aren't moved for them.
`cycleway=lane` isn't drawn yet.

Water is shallow everywhere a car can reach, at most 0.5 m, with banks no steeper than
12 % (`tools/bake/src/water.rs`), so a car wading through slows hard but always gets
out. Waterways (`waterway=river` 6 m wide, `stream` and `canal` 1.5 m, `drain` and
`ditch` 0.8 m; culverts left out) have a surface along the land on their centre line,
smoothed and never running uphill along the way (ways are drawn downstream), and a bed
carved under it: 0.25 m deep for a ditch up to 0.5 m for a river, flat across the
mapped width, then rising to the land. Lakes and ponds (`natural=water`,
`landuse=basin|reservoir`) are level at the lidar's water surface in them, but never
over the low tenth of their shore's heights (one more than 300 m across, a river mapped
as an area, falls along its length: the lidar's surface averaged within 40 m), the land
in them lowered or raised to a bed falling from 0.1 m over the level at the shore to
0.5 m under it. Roads are
fitted after, so a road crossing a stream without a bridge stays dry on top (a ford).

Houses get front gardens where their side facing the road is 1.5 to 15 m from it
(`tools/bake/src/gardens.rs`): a lawn with a bush or two and sometimes a small tree,
and along the road a hedge, a wooden or metal fence or a low wall, 0.5 m behind a
sidewalk or behind a 1.8 m verge, with a gate before the door and gaps at driveways
and paths; neighbours closer than 8 m get a hedge or fence between them. Farms (a barn
near) get a gravel yard instead. The fences are solid like the map's. Tag a building
`garden=no` where a garden looks wrong; none is made where the map has a barrier.

Buildings come from `building` ways and from multipolygon relations tagged `building`
(their outer rings, around their courtyards). The game builds every outline as the
rectangle around it, aligned with its longest edge, so the bake splits outlines that
fill their rectangle poorly (`tools/bake/src/split.rs`): courtyards are cut open along
one of their walls, then pieces are cut at inward corners along a wall until each fills
85 % of its own rectangle, with no piece narrower than 2.5 m or smaller than 12 m². Each
piece is its own house with a flat roof; untagged pieces all get the storeys the whole
outline would. On the current map 511 of the 7722 outlines are split.

What a house looks like follows from its tags where they say something and from rules
hashed from its OSM id where they don't (`src/buildings.rs`), so it looks the same every
time: its kind by `building` (garages low and flat, barns tall and boarded, sheds
small, churches with a tower and a spire or an onion dome, schools and shops plainer),
`roof:shape` (else mostly gabled, hipped on square-ish houses, some half-hipped, a few
mansards), `roof:colour` and `building:colour` (else clay reds, browns, anthracite;
whites, creams, pastels, sandstone), `building:levels`. Some houses near a church are
half-timbered. The bake says which way each house faces (its nearest road), where its
door goes. The graphics setting "Buildings" draws them simple or, near the camera,
detailed (window frames, shutters, window boxes, doors, chimneys, dormers, beams).

Fences come from `barrier` ways (`tools/bake/src/fences.rs`, drawn and made solid
in `src/fences.rs`). `barrier=fence` is wooden posts and rails, or thin metal ones for
`fence_type=chain_link`, `metal`, `railing`, `wire` and the like, or closed boards
for `panel`, `concrete` and `palisade`. `wall`, `hedge`, `guard_rail`, `railing` and
`jersey_barrier` are built too; `height` in metres overrides the default. A
`barrier=gate` (or `lift_gate`, `swing_gate`, `entrance`, `cattle_grid`…) node on
a barrier opens a gap 3.5 m wide, or `width` metres; gates are always open.
Barriers running along a road are moved out to 50 cm beyond its edge (mapped guard
rails are often a metre off, and road widths are guesses), and those along a
bridge are left out (its parapets stand in for them). Barriers still standing on a
road, mostly ones crossing it without a gate, are listed in the conflicts file too.
Every barrier is solid: cars stop at it like at a wall.

Two kinds of edits are ours, made in the map editor. `ele` on a node (metres above
sea level) pins the height of the roads through it: the profile passes through it
exactly and bends smoothly towards it. A closed way tagged `carsim:terrain` changes
the lidar terrain before the roads are fitted (`tools/bake/src/terrain.rs`):
`flatten` to `carsim:height` (above sea level), `raise` by `carsim:offset`
(negative lowers), `smooth` over `carsim:radius` metres (default 6), or `slope`, a
plane through the `ele` heights of its corners. Each fades in over `carsim:fade`
metres (default 5) inside its outline; its chunks get full detail.

Each 96 m chunk is then given a resolution. It gets 2 m within 20 m of a building
or 14 m of a road, and next to paved areas. Everything else gets 8 m, with each coarse vertex averaging the terrain around it. Along seams
between resolutions, the finer side's edge is bent onto the coarser side's straight
edge, so there are no cracks. Chunks are stored at their own resolution. The game
rebuilds the full 2 m height grid from them, with coarse areas lying exactly on
their coarse triangles, so physics still matches what's drawn.

The map is a rectangle centred on the given point, with both sides rounded to whole
chunks; give one size for a square. The output is written to a file that the game
embeds at compile time. Only Bavaria and Saxony have a lidar source (`Region` in
`tools/bake/src/main.rs`), so locations elsewhere would need another one.

```sh
nix develop
cd tools/bake
cargo build --release
./target/release/bake import <lat> <lon> <width_m>[x<height_m>] ../../map/<name>.osm
./target/release/bake retag ../../map/<name>.osm [<extract.osm>]
./target/release/bake ../../map/<name>.osm <lat> <lon> <width_m>[x<height_m>] \
    ../../assets/<name>.terrain
```

The map was imported with `import 50.0118569 10.8455963 9600x8448 ../../map/gerach.osm`
and is baked with `../../map/gerach.osm 50.0118569 10.8455963 9600x8448
../../assets/gerach.terrain` (about 40 seconds; the map editor runs the same with F5).
Other maps are kept outside the repo (user's decision); the bake takes Bavaria's or
Saxony's lidar, by the map's centre, but only Gerach is checked. The editors read what to bake a map with from its baked file (which
says its centre, zone and size), so a new map is baked by hand once, as above.
Where the cars start isn't part of the map: the server says it (`--spawn`), and the game's
own server (playing alone) starts in Gerach (`Spawn::DEFAULT` in `src/terrain.rs`). The
game itself has Gerach built in (`BAKED` and `TERRAIN_FILE` in `src/terrain.rs`); a
server can run another map (`--map`, see "Multiplayer"). To make the map bigger, import the bigger
rectangle into the same file and bake with the new size. The public Overpass server sometimes answers
that it's busy; the tool then retries every minute, up to five times. Only chunks near the camera are on the GPU, so map size is limited by
the size of the baked file, which is embedded in the program (zlib-compressed, with heights and road points as small differences: about 0.19 MB per km²
with the current mix of resolutions).

## The map editor

`cargo run --bin editor` (in `nix develop`, from the repo) flies over the baked map
with the map file drawn on top, coloured by kind: roads yellow, waterways blue,
buildings red, barriers purple, land use green, terrain areas orange. It opens Gerach;
`cargo run --bin editor -- NAME` opens another map by its name (or give its map file,
`map/NAME.osm`, or its baked file, `assets/NAME.terrain`: the two are paired by
name). It edits the map file (`map/gerach.osm`) directly, written the way JOSM writes it (new elements with negative
ids, changed ones marked `action='modify'`, deleted ones kept as `action='delete'`),
so JOSM and `bake import` still work with the file.

- **Flying**: hold the right mouse button to look around, WASD to move, Q/E down and
  up, Shift faster, the mouse wheel sets the speed. M opens the map; a click there
  flies to that spot.
- **Selecting** (tool 1): click a way or a node; the panel shows its id and tags, as
  rows of key and value (typed values are written when the field is left, one undo
  step; `…` offers values for keys like `highway`, `surface`, `smoothness`), with
  buttons adding common keys. Drag a node to move it, Ctrl+click on a way to add a
  node there, Delete removes the selected node (or way), X splits the selected way at
  the selected node.
- **Drawing** (tools 2–6: road, fence, building, land use, terrain area; the kind is
  picked in the panel): click to add points. Clicking a node joins it, clicking a way
  adds a shared node to it. Enter or a click on the last point finishes; a click on the
  first point closes an area. Backspace takes a point back, Escape cancels. A new
  terrain area gets the terrain's mean height (flatten), 1 m (raise), a 6 m radius
  (smooth) or its corners' heights (slope), all editable in the tag table.
- **Placing** (tool 7): speed bumps, humps, tables and potholes on a road (or where
  clicked), gates on a fence, and height pins on a road.
- **Heights**: Page Up/Down raise and lower the selected node's height pin by 10 cm
  (Shift: 1 m); it starts at the ground there. The pin shows as a cyan post to its
  height.
- **Conflicts**: the bake's list (`map/gerach.conflicts.gpx`, or the open map's) is shown as red posts with
  labels; Previous/Next fly to them, and buttons select the way and building one names.
- **File**: Ctrl+Z / Ctrl+Y undo and redo, Ctrl+S saves. F5 (or "Save and bake")
  saves, builds and runs the bake (about 20 s for Gerach, progress in the panel) into
  `assets/gerach.terrain` (the open map's baked file), with the centre and size that file
  says, and reloads the map in place.

## The race editor

`cargo run --bin races -- [MAP] [FILE]` (native only; MAP as for the map editor,
a name or `assets/NAME.terrain`, Gerach by default) flies over the map like the map editor
(right mouse button held to look, WASD, Q/E, Shift, the wheel for the speed, M for the
map) and makes one race route: its grid and its checkpoints.

- **Grid spots** (G): a click puts a box as big as the biggest car on the ground; it
  turns with the mouse until the next click (Esc calls it off). A click on a spot's
  disc or box turns it again, Shift+wheel turns the selected one a degree a notch (or
  type the heading in the window). Spots are numbered pole first (nearest the first
  checkpoint); overlapping boxes turn red. 16 at most.
- **Checkpoints** (C): each click adds the next one, each a gate. Ctrl+click puts one
  between the two around that place; a click on the first (green) makes the route a
  loop. The route is found along the roads the shortest way, as the server will, and
  drawn over the road with the gates as a race shows them (start green, finish yellow).
  Where it takes the wrong road, add a checkpoint.
- Drag any disc to move what it marks; Delete removes what's under the pointer;
  Ctrl+Z / Ctrl+Y undo and redo. The window says whether the server would take the
  route, and why not.
- **Export** asks for a file name (in the working directory) and the route's name, and
  writes the route with a commented `race` line (its marker at pole) to paste into the
  events file. **Open** (or the file on the command line) reads one back.

## Deliberate simplifications

Massless arms with a point unsprung mass; every car has double A-arms all round. The
cycle simulation is one cylinder, and friction is a correlation. Traffic and police
follow the roads kinematically and only become loose bodies when they crash. No render
interpolation between chassis steps. Bridges have no piers. Land use is coloured per
cell (2–8 m), so area edges are stepped, most visibly in coarse chunks.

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
