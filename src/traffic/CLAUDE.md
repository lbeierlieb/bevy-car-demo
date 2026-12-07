# Notes: Traffic

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/traffic/`; keep it up to date.
Reference in `src/traffic/NOTES-reference.md`: how the network, the drivers, crashes and spawning, engines and gears work, with their numbers (read it before changing traffic).
The lane layout's rules are in the headers of `src/lanes.rs` and `network.rs`.

## Traffic

Code: `traffic/mod.rs`, `traffic/network.rs`, `traffic/powertrain.rs`. User's decisions: no real
physics needed, following the roads matters, crashes at junctions are fine, 0–60 cars,
default 20 (the server's `--traffic`).

- Network (`traffic/network.rs`), drivers on rails with an intelligent driver model,
  crashes and spawning, engines and gears (`traffic/powertrain.rs`): how each works,
  with its numbers, in the reference (read it before changing
  traffic). Any box contact with another car crashes it (a loose `RigidBody`).
- Each driver keeps its path, rebuilt only when the route changes (rebuilding every
  step cost 4× and a small server couldn't keep up). Only the server's `Motion`
  changes.

- No right of way or overtaking (but at narrow parts, below); a wreck blocking a lane holds the queue behind it
  until it despawns, its hazards blinking (`TrafficCar::motion`).
- Drivers signal turns at junctions (`signal`, decided once per junction from
  `SIGNAL_TIME` ahead and kept until through it, `Driver::indicators`); a short lane
  between two close junctions is judged by where it leads. Not pulling away from a
  stop. Lamps themselves: "Lamps and night lights" in the `visuals` skill.
- Lanes from the lane layout (`lanes.rs`; `network.rs`' header has the rules): on
  two-way roads with turn pockets the lane is the through lane (smoothed over
  `SMOOTH`), and legs with a turn lane open at their end have a second path
  (`Edge::turns`). A driver takes the turn lane where its route turns that way at the
  leg's end (`choices`, judged as `signal` does), moving over as it opens; `plan`
  plans past such legs so a leg's lane never changes once planned. No other lane
  changes. Following needs no lane ids: only what reaches into the driver's own path
  counts (a car waiting in the turn lane is a lane width beside the through path).
  Players build the same `Network` (join and event spots, `online::lane_spots`, on
  through lanes), so it must stay a pure function of the map.
- Two-way single-lane roads (under `MIN_WIDTH`, residential and up, up to `LONG` 200 m;
  longer stretches stay out, user's decision) are in the network with one lane on the centreline both ways (`Edge::single`); no
  spawns or join spots on them. Each chain of them is a narrow part (`Narrows`) with
  waiting lines; drivers wait or go there (`admit`, user's decisions: first come
  first served, no side has priority, a group from one side goes until someone waits
  at the other end; players' cars and wrecks inside hold traffic at the line, but
  traffic doesn't hold back for a player driving in). Details in the reference.
- One-way roads (`Edge::oneway`, the map's `oneway`; motorways one way unless tagged
  otherwise, in the bake) are driven their way only (user's decision): `Network::next` gives only legal
  legs, no U-turn onto one (`turn_back`); spawns and join spots face the legal way
  (`Network::legal`). Where one ends with nothing legal on (on Gerach the two
  carriageways leaving the map) the route ends and the car is removed there
  (`TrafficCar::gone`, despawned in `step`; no turning round on a one-way road, user's
  decision). Lane: the legal way's through lane, the
  middle on one lane; no turn lanes on them. One-way single-lane roads (slip roads)
  are `Edge::single` but no narrow parts (spawns allowed, no join spots). Slip lanes
  drop the corner turn they replace at a junction of the same two roads within
  `SLIP_REACH` (`Network::dropped`; user's decision), so right-turners take the slip
  lane. No give-way at roundabout entries (user's decision; Gerach has no roundabout on
  the map). R on a one-way road faces its legal way (see "Beginner help").

