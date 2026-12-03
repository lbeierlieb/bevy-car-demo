# Plan: watching another player

From the central menu's Online screen, pick a player and watch them drive: the camera
follows their car wherever and in whatever world (realm) they are, until you go back to
your own car.

## Decisions

User's decisions:
- **Only from the normal world**: whoever is in a round (any realm but `Realm::NORMAL`)
  can't watch; they play their game. Going into a round ends watching.
- **Any time, driving or not**: no need to stop first.
- **Your car isn't a ghost**: it stays in the normal world like any parked car, seen and
  run into as ever.
- **Players only** (no AI drivers), chosen from the Online menu.
- **The watched player is told**: a notice "NAME is watching you" (and when they stop).

Assumptions (mine; say if wrong):
1. **Real servers only**: the Online screen (Players) only exists there; alone there's
   nobody to watch.
2. **Anyone can be watched in any world**: a player in a race, drag run, heist or hunt
   can be watched, their realm and all (only the watcher must be in the normal world).
3. **Hands off while watching**: the game sends a hands-off input for your car: no gas,
   the clutch down (no stall), full brake, `park` (the parking brake goes on once it's
   slow, as at a marker). So a car watched from at speed brakes to a stop in its lane,
   and stays there. Not `away` (that makes a ghost). Going back you drive off as you
   left it; nothing moves it. Its prediction goes on as ever (`ToClient::Yours` comes
   whatever's sent around).
4. **The server says what you see**: you ask, the server checks (player there, not you,
   not a bot, has a car, you're in the normal world) and from then on sends you the cars
   around **their** car in **their** realm (interest management and realm filter centred
   on the watched car), and tells you which car is theirs. Nothing about any car
   changes. Your own car's neighbours then aren't sent (one centre): something running
   into a parked car far from the camera is resolved by the server, and your prediction
   just takes it up.
5. **What you see**: the chase camera on their car (look-around as ever; no driver's view
   for now), their engine heard as a remote car's, a bar at the top "Watching NAME —
   speed — ←/→ other player, back: your car". No event bars or timeslips of their round
   for now (a drag tree stays dark: it lights for our round only).
6. **Switching and ending**: left/right goes to the previous/next player; back
   (Esc/pad East/wheel's back) ends it (six-button rule). The central menu while
   watching has "Stop watching" at the top. It ends by itself (with a short notice) when
   the watched player leaves or loses their car, or we go into a round.
7. **Names**: "Watch" in the UI; in code `Follow`/`Following`, since `car::Spectating`
   (the server holding our car during a rescue) and `ToServer::Watch` (the cars driven
   on here) are taken.

## The watcher's timeline: shown late, never predicted

Driving, remote cars are carried to our car's timeline, a round trip plus the margin
ahead of the latest state (`meet_time`, `step_time`), dead reckoned up to 0.8 s: that's
where the corrections and snaps come from. Watching, nothing is predicted: **every car
is shown as it was a little before the latest state that can have come**
(`heard − delay`, between two states on the cubic `interpolate` already has, as scripted
cars are at `SCRIPTED_DELAY`). Then what's drawn is what the server simulated, never
corrected, and everything near the watched car is on the one timeline, so contacts look
as they were.

- The delay isn't a round trip: the way here is already behind us (`heard` is the
  server's clock as states come). It only has to cover the time between two states plus
  their arrival jitter: cars within 150 m of the watched one come at 30 Hz, so ~0.1 s
  plus the jitter seen (adaptive: the spread of recent states' lateness against the
  clock, between 0.1 and 0.3 s; bursty wifi wants the high end).
- Farther cars come at 10 and 3 Hz (`RATES`, now centred on the watched car): they're
  shown at the same time and carried on past their latest state for the little that's
  missing (at that distance it doesn't show). Same time for all, so nothing slides
  against anything.
- What's around is delayed alike (traffic, others, the helicopter, the map's cars): all
  of it goes through `meet_time`. The real body is shown, rotation and all, from the
  states (no `seat`, no driving it on here: `remote::Sim` stays off while watching), the
  wheels and steering from `Motion`, interpolated too.
- **Our own car** stays predicted for the server (its inputs go on), but isn't shown
  from the prediction: drawn like the others, from the server's states of it
  (`ToClient::Yours`, 10 Hz, enough at that delay), so the watched car passing it or
  hitting it looks right.
- Going back to our car: the camera cuts to it, which is predicted and drawn as ever
  from then on.

## Steps

1. **Protocol** (`protocol.rs`, bump `PROTOCOL`, `wire_bytes` samples):
   `ToServer::Follow { player: Option<PlayerId> }`;
   `ToClient::Following { player: Option<PlayerId>, car: Option<CarId>, why: Option<String> }`
   (accepted with their car's id, refused/ended with the reason);
   `ToClient::Watched { by: PlayerId, on: bool }` for the notice.
2. **Server** (`server.rs`): `Peer::following: Option<PlayerId>`, checked on receipt and
   each frame (followed gone or carless, we left the normal world → ended, told; the
   followed told on start and end). In `send`, the centre and realm a peer is sent
   for: the followed peer's state and realm when following, else its own (the map's
   `near` around the same centre). The followed car is a tagged car (in a round, or name
   tags on); with name tags off in the normal world its id still goes only to the
   follower (it chose that player by name).
3. **Game, state** (new `src/follow.rs`, `FollowPlugin` in the sandbox): the
   `Following { player, car }` resource from `ToClient::Following`; the hands-off input
   while it's on (where the driver's input is built, before `DriverInput::take`);
   whatever is measured from our car for what's around (`remote::NEAREST`/`RANGE`,
   `Drawn::stand`'s `SEAT_RANGE`, name tags' range, scenery streaming, the sound's
   listener) measured from the camera's target instead.
4. **Camera** (`camera.rs`): target = the followed `RemoteCar`'s drawn transform (after
   `car::Placed`) while following, chase mode; back to our car after.
5. **Menu** (`menu/central.rs`): Online screen: each other player's row becomes a button
   (disabled with the reason while we're in a round); choosing sends `Follow` and
   closes the menu. Main screen while following: "Stop watching" first.
6. **Bar, keys, notice**: the top bar (no `claim`, like the race bar); left/right/back
   through `MenuInput` while following. "NAME is watching you" / "… stopped watching"
   as a short notice for the watched player.
7. **Tests** (`net/tests/`): following gets the far player's cars and their realm;
   refused from a round; ends going into one and when the followed player leaves; the
   followed is told; the follower's car brakes to a stop, parks, and isn't a ghost.
   Screenshot of a follow (two-player session, `screenshots` skill).
8. Notes: Multiplayer (server side), Menus (the entry); this plan deleted.
