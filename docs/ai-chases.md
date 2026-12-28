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
- **Rounds of both games always start on parking lots**. Enforced with the games: Infected
  refuses a marker on no lot (`Area::resolve`); step 3 for the hunt (takes a lane or a lot,
  whichever is nearer, `marker_spot`).
- Traffic is off while AI cars are in, as in races, until step 5.
- Up to 7 AI cars a round (the server's `--ai-cars` over all rounds stays). The host adds and
  removes them and chooses their cars, as in races.

## Steps

1. **Free driving** (built): a driver that goes from anywhere to anywhere on the roads (one-way
   roads and the event's fence minded), takes a new way at any time without a jolt or a
   stop, turns round where it must, and drives as fast as the car can. Lines are made off the
   server's step.
2. **Infected** (built, "How AI cars play Infected" in `src/events/CLAUDE.md`): clean ones
   spread out, keep away from the infected and out of dead ends; infected ones chase, aim for where the other will be, and don't all pick the same one.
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
- The server still has to make a `Net` without a fence for the hunt (the whole map's, once) beside
  the areas' in `build_lines`; the `Desk` is there (`Lines`). A hunt's mind can be made, stepped and
  asked as Infected's (`Lines::mind`, `Rounds::mind_in`, `server::think`, `Bot::Infected`).
- The lobby's rows, their acts and limits are shared (`race::shown::menus`: `ai_rows`,
  `add_ai_rows`, `ai_act`, `why_no_more`; `race::clamp_ai`). Names in texts go through `marked`.
- From Infected's brain (`ai::infected`), for both steps: `net::Reach` (how soon a car is
  everywhere, the way there), `Board::flight` (the safest way from several chasers: the hunted's
  too), `Board::chase` (each hunter against the way that's left with the others after it: for one
  hunted car every hunter falls to it, `SHARED` then doesn't matter), `Player::ram` (the touch; a hunt
  won by stopping the car needs boxing in instead). On the whole map a `Reach` takes much longer than in the
  village (the net is far bigger): bound it by time through its `keep`.
- `placed` puts a car on the roads for these searches, with what turning round costs it.
- `Driver::stranded` turns true after a bounded time without getting on: call the helicopter
  then (with `Sense::resets` it presses R itself).
- A goal is a point on the map without a height: where roads cross on two levels it may come to
  the other one.
- A place beside a road is driven to over the open ground, as far as there's a way for a car. That's
  made for a fixed goal: running down a moving car off the road is the brain's to add.
