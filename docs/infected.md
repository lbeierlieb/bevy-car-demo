# Plan: Infected (an event)

A new kind of event, `infected`. Everyone starts together at the marker; nobody is
infected while they spread out; then one player, picked at random, is infected. An
infected car touching a clean one infects it. When the time is up the clean ones win;
everyone infected, the infected win. The round is fenced in to an area.

## Rules (user's decisions where marked)

- Lobby like the hunt's: the first one in is the host and sets the options; at least two
  players; no late joining.
- Everyone starts at the marker's lane spots (Gerach: the Laimbachtalhalle's parking
  lot), nobody held. **The spread period is an option**; when it's over the server picks
  one player at random as the first infected (user's decision). Contacts before then do
  nothing.
- Infection: the server's own contact (`net::server::Contacts`) between an infected and
  a clean car. Infected stay infected.
- End: time up (the clean win); nobody clean left (the infected win, early); every
  infected leaves (the clean win); every clean one leaves (the infected win). Before the
  pick, fewer than two players left ends it.
- Options: spread time, time (after the spread), traffic, R allowed, own cars or a lent
  stock trim (`race::Cars`).
- R: the rescue helicopter to a road spot inside the area (never outside the fence).
- Traffic: off by default; it drives through the fence where roads cross it (barriers are
  solid for players only, as in races).

## The area

- Under the event in `events.cfg`: `area x z` lines, a polygon (at least three, in order).
  The server refuses an area without one, with the marker outside, or self-crossing.
- The fence: the race's road-works `Barrier`s along the outline, each segment short and
  overlapping its neighbours at the joints, so no gap (user's decision: road barriers do).
  Sent as view objects while the round runs (solid for our predicted car through
  `lobby::barriers`), and solid on the server (`Shadow::barriers` from any round running in
  the realm, not only a race's).
- A car whose middle is outside the area anyway (rolled over the fence) is put back on a
  road spot inside.
- Map: the outline as a line.

## What players see

- The bar: the role ("Stay clean!" / "You're infected: catch them!"), how many are
  infected, the spread countdown, then the time left; the nearest infected (to the clean)
  or the nearest clean car (to the infected); who infected whom, for a few seconds.
- Map: infected cars red, clean ones green (`MapMark::Cars`).
- **Client change** (user's decision: good): a car's name tag can have a colour, the
  server's (`ToClient::Tag` carries it): infected red, clean green. `PROTOCOL` bump.
- The lobby after: who stayed clean, or when the last one was caught and by whom; who
  infected the most.

## Gerach

- Marker on the Laimbachtalhalle's parking lot (about -2725, -2232).
- The area: Gerach's built-up area (its OSM residential outline, about 850 × 770 m),
  simplified and run through the fields just outside the gardens; checked against
  buildings and with screenshots.

## Steps

1. Client: coloured name tags (`ToClient::Tag`), `PROTOCOL` bump, wire sample.
2. `infected` kind, `area` lines, the fence (built, checked, its barriers solid on the
   server), the game itself (`infected.rs`, `round.rs`, `rounds.rs`, `views.rs`), tests.
3. The Gerach event in `assets/events.cfg`, its area; screenshots.
4. Notes: an "Infected" section in `src/events/CLAUDE.md`; this plan deleted.
