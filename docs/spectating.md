# Plan: watching another player

From the central menu's Online screen, pick a player and watch them drive: the camera
follows their car wherever and in whatever world (realm) they are, until you go back to
your own car.

## Assumptions (to confirm)

1. **Online only, not alone**: the entry is on the Online screen (Players), which only a
   real server has; alone there's nobody to watch.
2. **Your car stays where it is**: watching is like being in a shop's room. Your car is
   left standing (parking brake on, `park`), `away` (a ghost to others, unrecognisable as
   ever), and you can only start watching while (nearly) stopped, not in an event's
   round or lobby, not in a shop. Going back puts you in your car as you left it; nothing
   moves it.
3. **The server says what you see**: you ask `ToServer::Watch`-like `Spectate { player }`;
   the server checks it (player there, not you, not a bot, rule below) and from then on
   sends you the cars around **their** car in **their** realm (interest management and
   realm filter centred on the watched car instead of yours), and tells you which car
   is theirs. Nothing about any car changes.
4. **Car hunts**: a hunt is about hiding in traffic, so a player in a hunt can't be
   watched (refused, the row disabled with the reason), and watching ends when the
   watched player enters one. Other rounds (races, drag runs, heists) can be watched,
   their realm and all.
5. **What you see**: the chase camera on their car (the mouse/stick look-around as ever;
   no driver's view in v1), their engine heard as a remote car's, a small bar at the top
   "Watching NAME — speed — ←/→ other player, back: your car". No event bars/timeslips of
   their round in v1 (only what the world shows: a drag tree lights for its own round
   only, so it stays dark: backlog).
6. **Switching and ending**: left/right goes to the previous/next watchable player;
   back (Esc/pad East/wheel's back) ends it (the menu's prompt rules: six buttons). The
   central menu while watching has "Stop watching" at the top. It ends by itself when
   the watched player leaves, loses their car or becomes unwatchable (a short notice).
7. **Name**: "Watch" in the UI (`Spectating` is already taken in code: `car::Spectating`
   is the server holding our car during a rescue); in code `Watching`/`ToServer::Follow`,
   to keep apart from `ToServer::Watch` (the "other cars driven on here" list).

## Steps

1. **Protocol** (`protocol.rs`, bump `PROTOCOL`, `wire_bytes` samples):
   `ToServer::Follow { player: Option<PlayerId> }`;
   `ToClient::Following { player: Option<PlayerId>, car: Option<CarId>, why: Option<String> }`
   (accepted with their car's id, refused/ended with the reason).
2. **Server** (`server.rs`): `Peer::following: Option<PlayerId>`, checked on receipt and
   each frame (gone, carless, hunt → ended, told). In `send`, the centre and realm a peer
   is sent for: the followed peer's state and realm when following, else its own (map
   `--map-players near` around the same centre). The follower's own car: `away` from
   the game's input as in a shop, so `haunt` makes it a ghost, `predict` leaves it. The
   followed car's whole state may be watched (`Peer::watching`) like any tagged car.
3. **Game, state** (`net/client.rs` or a new `src/follow.rs`, `FollowPlugin` in the
   sandbox): `Following { player, car }` resource from `ToClient::Following`; the input
   sends `away` + `park` while it's on; remote cars' `RANGE`/`SEAT_RANGE`/scenery and
   name tag ranges measured from the camera's target rather than our car where they
   use our car (check `remote::NEAREST`, `name_tags`, scenery streaming, sound's
   listener, `Drawn::stand`'s range).
4. **Camera** (`camera.rs`): target = the followed `RemoteCar`'s drawn transform (after
   `car::Placed`) while following, chase mode; back to our car after.
5. **Menu** (`menu/central.rs`): Online screen: each other player's row becomes a
   button (disabled with the reason when unwatchable); choosing sends `Follow` and
   closes the menu. Main screen while following: "Stop watching" first.
6. **Bar and keys**: the top bar (no `claim`, like the race bar), left/right/back read
   through `MenuInput` while following (driving keys do nothing: the car is away).
7. **Tests** (`net/tests/`): following gets the far player's cars and realm, refuses a
   hunter/hunted, ends when the followed player leaves; the follower's car stays put
   and is a ghost. Screenshot of a follow (two-player session, `screenshots` skill).
8. Notes: Multiplayer (server side), Menus (the entry), this plan deleted.

## Open questions

- Should watching be allowed while driving (car keeps rolling and stops on its own), or
  only stopped as assumed?
- Watch AI drivers too (a race's bots), or only players?
- Should the watched player be told (a notice "NAME is watching you"), or see nothing?
