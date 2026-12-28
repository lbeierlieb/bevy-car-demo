# Plan: AI cars in the car hunt and Infected

Deleted once built: what's worth knowing then goes into `src/events/CLAUDE.md`, what's left
open into the backlog.

## The user's decisions

- AI cars in both games: hunters and the hunted, clean and infected. One player and one AI
  car are enough to start.
- **One level only, as good as possible**: no difficulty setting in these games (easier ones
  only if they turn out really hard to beat). Races keep their three.
- The same physics as players, no rubber banding, no cheats. They know where everyone is, as
  players do from the map.
- They stay on roads and parking lots, and leave them only for the last few metres to reach
  someone. Crossing fields comes later, if at all.
- **Rounds of both games always start on parking lots**. Enforced with the games: step 2
  for Infected (its start falls back to lanes for a marker on no lot, `Area::lot_spots`,
  `src/events/list.rs`), step 3 for the hunt (takes a lane or a lot, whichever is nearer,
  `marker_spot`).
- Traffic is off while AI cars are in, as in races, until step 5.
- Up to 7 AI cars a round (the server's `--ai-cars` over all rounds stays). The host adds and
  removes them and chooses their cars, as in races.

## Steps

1. **Free driving** (built): a driver that goes from anywhere to anywhere on the roads (one-way
   roads and the event's fence minded), takes a new way at any time without a jolt or a
   stop, turns round where it must, and drives as fast as the car can. Lines are made off the
   server's step. No game uses it yet; "What the next steps need to know" below.
2. **Infected**: clean ones spread out, keep away from the infected and out of dead ends;
   infected ones chase, aim for where the other will be, and don't all pick the same one.
   The lobby's rows for them.
3. **Car hunt, AI hunters**: one follows, the others cut the hunted off on other roads; with
   "Stop them" they box it in.
4. **Car hunt, an AI hunted**: flees, prefers roads with several ways out, doubles back
   before it's cut off.
5. **Traffic with AI cars**, and the last tuning.

## What the next steps need to know

`ai::roam::Driver` ("AI drivers on their way at will" in `src/events/CLAUDE.md`):

- A brain calls `Driver::want` as often as it likes, only a changed want does anything:
  `Want::To` a place (`stop: false` for a car it's after: then follow it with a new place every
  half second or so, not every step), or `Want::Along` legs of the net's graph.
- What it can ask: `Driver::time_left`, `Driver::on`, `Driver::ahead`; for others' cars
  `Pace::time_along` along legs, `ToPlace::new` once per goal and then `ToPlace::from` for any
  number of starts. A `ToPlace` is a whole search: at the `Desk`, not in the step. `Net::near` finds the
  roads at a point; at bridges check `Net::is_at`.
- The server still has to: make the `Net` with the lines when events come on the map (one
  without a fence for the hunt, one per Infected area), keep one `Desk`, add a kind of `Bot` for it, and
  give `Sense` as for the races.
- `Driver::stranded` turns true after a bounded time without getting on: call the helicopter
  then (with `Sense::resets` it presses R itself).
- A goal is a point on the map without a height: where roads cross on two levels it may come to
  the other one.
- A place beside a road is driven to over the open ground, as far as there's a way for a car. That's
  made for a fixed goal: running down a moving car off the road is the brain's to add.
