# Notes: Traffic

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/traffic/`; keep it up to date.
Reference in `src/traffic/NOTES-reference.md`: how the network, the drivers, crashes and spawning, engines and gears work, with their numbers (read it before changing traffic).
The lane layout's rules are in the headers of `src/lanes.rs` and `network.rs`.

## Traffic

Code: `traffic/mod.rs`, `traffic/network.rs`, `traffic/junctions.rs`,
`traffic/overtaking.rs`, `traffic/motorway.rs`, `traffic/powertrain.rs`, `traffic/horns.rs`. User's decisions: no real
physics needed, following the roads matters, crashes at junctions are fine (a few),
0–60 cars, default 20 (the server's `--traffic`); gridlock or anyone waiting for good is
not.

- Network (`traffic/network.rs`), drivers on rails with an intelligent driver model,
  crashes and spawning, engines and gears (`traffic/powertrain.rs`): how each works,
  with its numbers, in the reference (read it before changing
  traffic). Any box contact with another car crashes it (a loose `RigidBody`).
- Each driver keeps its path, rebuilt only when the route changes (rebuilding every
  step cost 4× and a small server couldn't keep up). Only the server's `Motion`
  changes.

- Temperaments (user's decision): drivers from calm to keen and some aggressive ones
  (`Temperament`, rolled at spawn, `AGGRESSIVE` 12 %): faster, closer, quicker, harder in
  bends, later shifts with all the engine, shorter gaps at junctions, sometimes not
  looking at a give-way, passing eagerly and with less care (they may misjudge and crash:
  fine, user's decision). Numbers in the reference. The `blind` roll is a hash of the
  driver's generator state and the junction, not a number taken from its `Rng`: taking
  one changes the ways it picks (tests rely on the ways seeded drivers take).
- Right of way (`traffic/junctions.rs`, part of `Network`, so a pure function of the
  map): junction nodes joined by edges up to `CLUSTER` 12 m are one junction (Gerach's
  split junctions: nobody waits inside one); each leg in has a `Rule` (stop and give-way
  lines, then road class, right before left among equal classes from unclassified down,
  roads going through over those ending; motorways none); each pair of ways through
  from different legs that cross, merge or (one turning) pass within `NEAR_PASS` is a
  `Conflict` saying who gives way. German rules are an assumption, not the user's.
  No give-way at roundabout entries (user's decision; Gerach has no roundabout on the
  map).
- Giving way (`yielding`, `give_way`, `may_go`, each step before the drivers, like
  `admit`): every driver near a junction where its way meets others' is in it
  (`Driver::give`, a `Yielding`); held, it stops where it waits (`Entrance::wait`) as for
  a car standing there. Traffic gives way to players' cars whatever the rules (never
  counts on a player giving way). Each of the no-gridlock rules prevents a deadlock or
  starvation the tests hit without it: a held driver able to stop isn't coming; "going" means past
  the line or let go and unable to stop comfortably (one let go but standing in a queue,
  or still far, isn't); standing ones farther back than `STANDING_NEAR` don't count;
  after `PATIENCE` those who can still stop let the waiting one in; who's held longer
  decides first. Past its line (`COMMITTED`) a driver's give state moves on to the next
  junction; others see it going by where it is.
- Overtaking (`traffic/overtaking.rs`; user's decisions: every driver goes round
  something standing or crawling, a player's car or a wreck, so nothing holds traffic for
  good; calm ones only with a clear view and nothing coming): only on two-way roads with
  a lane each way. The offset goes on top of the path (`Driver::front`, the path isn't
  rebuilt), `ahead` follows along the offset line (oncoming cars too). A driver held up
  in a queue (`Driver::blocked`, sent as `Vehicle::queued`) isn't passed, so a queue
  behind a wreck goes round it one by one. On one-way and single-lane roads a wreck
  still holds the queue until it despawns, its hazards blinking (`TrafficCar::motion`).
- Drivers signal turns at junctions (`signal`, decided once per junction from
  `SIGNAL_TIME` ahead and kept until through it, `Driver::indicators`); a short lane
  between two close junctions is judged by where it leads; left pulling out to pass,
  right pulling back in (`Overtake::indicators`, over the junction's). Not pulling away
  from a stop. Traffic doesn't react to players' indicators (user's decision: not
  wanted, not a backlog item). Lamps themselves: "Lamps and night lights" in the `visuals` skill.
- Honking (`traffic/horns.rs`; user's decisions: by temperament, the aggressive the
  most, sometimes when made to stop or slow down; answering honks nearby, a player's too,
  but no loop; numbers are assumptions): occasions found in `drive`
  (`Honker::notice`), a chance per occasion by temperament (`horns::chance`), answers
  picked in `step` (`horns::answer`). No-loop rules (keep all three): an answer is never
  answered, a driver honks at most once in `COOLDOWN` (answers too), a honk is answered
  by at most one car. Rolls are hashes of the driver's seed (`Honker::roll`), never its
  `Rng`. Wrecks don't honk (no driver); AI racers and drag bots aren't traffic and never
  honk. Its horn kind is its trim's (see "Horns" in `src/catalogue/CLAUDE.md`). Numbers
  and tests in the reference.
- Lanes from the lane layout (`lanes.rs`; `network.rs`' header has the rules): on
  two-way roads with turn pockets the lane is the through lane (smoothed over
  `SMOOTH`), and legs with a turn lane open at their end have a second path
  (`Edge::turns`). A driver takes the turn lane where its route turns that way at the
  leg's end (`choices`, judged as `signal` does), moving over as it opens; `plan`
  plans past such legs so a leg's lane never changes once planned. No other lane
  changes but passing and on the motorway's carriageways (below). Following needs no lane ids: only what reaches into the driver's own path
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
  (`Network::legal`). Where one ends with nothing legal on (where the network ends short
  of the map's edge barricades, `network::EDGE_IN`; on Gerach the two carriageways
  leaving the map) the route ends and the car is removed there
  (`TrafficCar::gone`, despawned in `step`; no turning round on a one-way road, user's
  decision). Lane: the legal way's through lane (`Layout::through`: not a
  turn-only lane, not the motorway's hard shoulder nor a merge or exit lane in its place),
  the middle on one lane; their only turn lane is that merge or exit lane (below). Traffic ignores the shoulder: a car or
  wreck standing on it is beside the through lane and holds no one (R sets cars down there;
  one set down in a merge or exit lane in its place holds that lane's traffic as any car
  standing in its path). One-way single-lane roads (slip roads)
  are `Edge::single` but no narrow parts (spawns allowed, no join spots). Slip lanes
  drop the corner turn they replace at a junction of the same two roads within
  `SLIP_REACH` (`Network::dropped`; user's decision), so right-turners take the slip
  lane. No give-way at roundabout entries (user's decision; Gerach has no roundabout on
  the map). R on a one-way road faces its legal way (see "Beginner help").
- The motorway (`traffic/motorway.rs`, `network.rs`; user's decisions: drivers merge
  from the merge lane, drive their speed in the right lane, overtake a slower one in
  the lane to its left and go back right; German rules, MOBIL and the rest below are
  assumptions, not the user's):
  - Speed: carriageways (`Edge::carriageway`, the map's `Road::shoulder`) have no limit,
    drivers aim at the advised 130 km/h × their share (`network::MOTORWAY`; aggressive
    ones up to 175); they appear there at that speed with `SPAWN_TIME` of room, and
    judge its bends over `LONG_CHORD` (the map's 1–2° kinks aren't sharp bends).
  - Ramps: the merge or exit lane is a carriageway leg's turn lane to the right
    (`Edge::turns`, open at either end of the leg). `choices` takes it into a slip road
    (exit) and off one (merge, on in it to where it closes into the through lane; it
    needs the leg before the route, `Driver::came`). OSM's ramps meet the carriageway's
    middle: `network::join_ramps` bends the ramp's lane over to the exit lane's end or
    the merge lane's start (the map and paint stay as they are).
  - Lanes: on a carriageway a driver is in a lane (`motorway::Lanes`: -1 the merge or
    exit lane's path, 0 the right one, 1 and on to the left), an offset on top of its
    path (as overtaking's; `Driver::front`) worked out from the lanes beside the path at
    each point (`Path::beside`, from `network::Across`). Changes by MOBIL (Kesting et al.
    2007, asymmetric: keeping right a bias) with the IDM, every `LOOK`, eased over the
    temperament's time, signalling; numbers in the reference. No passing on the right
    above `V_CRIT` 60 km/h (`left_leader` in `drive`). Others are placed in lanes by
    where they are: ahead along the path, behind against the carriageway's lanes as far
    back as it looks (an arc guessed from the path ahead misplaced them by metres), a
    car changing lanes counts in the one it's moving to too (`Vehicle::changing`).
  - Merging: in the merge lane it floors it (`MERGE_ACCELERATION`,
    `Shifter::floored`), moves over once safe, and stops before the merge lane narrows
    if no gap comes (only once it would have to brake for that); the longer it waits,
    the harder it lets the new follower brake (nobody waits for good). Polite drivers in
    the right lane move left for one merging or coming up a ramp (`COURTESY`).
  - Exits: from `EXIT_REACH` (1 km) before its exit a driver keeps right and moves into
    the exit lane once it's open; at the last moment (`FORCE_EXIT`) whatever.
  - Players' cars count by place and velocity; nobody counts on them braking (a change
    in front of one only if it needn't brake more than 1 m/s²).
