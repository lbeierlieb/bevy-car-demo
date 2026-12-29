# Plan: AI cars in the car hunt and Infected that are a real danger

Deleted once built: what's worth knowing then goes into `src/events/CLAUDE.md`, what's left
open into the backlog.

## The user's decisions

- An AI car as good as yours gains on you: "good driving cars that can catch up to you already
  would be a much greater danger". Engaging AI cars are a big part of why these games are played
  again, in many modes: they're to be really good.
- Traffic mustn't hold them up more than it does a player. It's on in these games unless the
  host turns it off, so everything is measured with it as well as without.
- Rounds differ: another way out, other ways, other places where the hunters cut in.
- Collisions may stop you: one hunter hits hard and loses its engine by it, the others catch up
  and block. Working together, but not overdone.
- The same physics as players, no rubber banding, no difficulty in these games. The race's
  bots stay as they are; what makes the driving better is to be usable by them later.
- The user plays after every step.

## Steps

Each is measured before and after, against AI cars and against an opponent that drives as a good
player does (AI against AI alone said it was good enough, and it wasn't).

1. **Variety** (built): a round has a seed; the hunted's start and its ways, and the places the hunters
   cut off, are drawn by it among those nearly as good as the best.
2. **Driving** (begun, paused: "Where it stands"): nearer the limit where there's room for a mistake, slides caught from what the
   car does; through traffic at speed; getting away, turning round and junction exits quicker;
   the hunted flat out much sooner. Measured against the same car driven as well as it goes.
3. **The attack**: the last metres by a short look ahead instead of one aim: the choice of wheel
   and pedals that leaves the other the least room, whichever way it goes; by "Tag them" at full
   speed.
4. **Stopping**: a hard hit on purpose while another hunter is near enough to use it; alone,
   pushing at the same speed.
5. **Together, lightly**: head-on one after the other, turning round early to match speed.
6. **The hunted**: braking late, feints, turning off at the last moment, by the same look ahead.

## Where it stands

Paused (the user's decision: the graphics first). On the branch `car-models`, not on `main`.

**Done**: step 1. Of step 2: drivers ask more of their tires (`PUSH`, `roam.rs`), slow moves are
quicker, a turn the car gives up in is done by moves from then on, the rescue is asked for sooner
(`MIRED`), the hunted hurries at a greater distance (`CALM`). In traffic it keeps its line where nobody is
met, makes room on its line for those that come (`Lane::Room`), thinks of falling in behind each of the next
`PASTS` cars and still while it's beside one, and tries finer slower ways (`SLOWER`). The race's bots
don't use any of it; `measure_routes` wasn't run again to prove it.

**Measured** (before: the driving as it was; one run each):

- Clear road against the same car at its best (`measure_against_the_best`): +6.2 % before, +3.1 % now over the 11 ways measured both times (25 ways now: +3.5 %). What's
  left is mostly bends, then braking. On the ways below nearly every one is some 3 % quicker, but on way
  14 it hangs on a crest much longer.
- Traffic (`measure_time_among_traffic`): +20.1 % (median 18.7) before, 29 of 32 ways reached; now
  +14.3 % (median 15.7), 31 reached. On the 28 ways reached by both: +17.7 % and +13.9 %. The goal, well
  under half the old loss, isn't reached. Hits went from 5 to 10. Most of what's left is getting back the speed lost
  behind others, then following; keeping its lane costs nothing by itself.
- Against the test opponent, **only before** (16 rounds each; clear, then with traffic). It as the hunted got away
  from 1 hunter in 6 and 5, from 3 in 2 and 1, from 7 in 1 and 0, by "Stop them" from 3 in 3 and 3. As the
  only hunter it lost the AI car in 14 and 3: in traffic it caught it 12 times. (The opponent's own pace, `rival::PACE`, is on
  top of the drivers' share: change `PUSH` and it needs setting again.) The driving as it is now
  was never measured in whole hunts, nor what a step costs.

**Tried and dropped**:

- closing in on slower cars faster and later (0.6 to 1.2 and more, with less time gap): no better;
- less room beside others: hardly any gain, more hits;
- moving across the road faster: slower overall;
- counting the speed at the end of what's played forward: a better median, a worse sum;
- a dearer way off its line, on top of closing in faster: a better median, a worse sum, more hits;
- narrow village lanes cheaper for the hunted: caught more often.

A single run is noisy (which ways are reached changes the sum): compare the ways both reached.

**Red** (`events::ai`; green before the driving part, left as they are, the causes not looked for):
`tours_come_to_every_place` (the Merrow stuck where it starts by a forest track, not there),
`it_goes_elsewhere_at_any_moment` (the Merrow touches something, the Harlow stuck in one place for half a minute),
`inside_a_fence_it_keeps_to_the_roads_there` (the Vireo touches something for a moment). The first to look at: the
quicker slow moves, the gas they come in with (`MORE_GAS`, `Driver::pushed`), `WIDER`, and `PUSH` by close walls.

**Open, next**:

- The red tests, before anything else.
- The corner crash: making room or keeping a lane through a tight turn at a junction it cuts the inside
  by up to 3 m and hits the corner (way 30 before the last changes). A place across the road counted from
  the road's middle means little where a junction widens it. Keep to the line in tight turns.
- The worst ways: 11 and 23 (long ways round after a road counted as shut; 23 not reached), 7 (stands behind one that
  turns on a narrow road), 14 (hangs on a crest). `ONE=k TRACE=1` shows them.
- It changes its mind on the way past others, and brakes for a car joining far ahead.
- The whole hunts, with and without traffic, against `base` numbers above; `measure_infected`; the
  race's routes; a step's cost with seven AI cars.
- With traffic, when the test opponent is hunted (`measure_hunted`), it ends its round by itself in
  about 6 of 16 hunts (5 without traffic, in the runs with one hunter): why, isn't known. Until it is, "away" says less than it seems.

**Running the measurements**: ignored tests, run as `src/events/NOTES-reference.md` has it, with
`-- --ignored --nocapture <name>`:

- `measure_against_the_best` (`ai/roam/tests/yardstick.rs`; `WAYS`, `WAY`), and `trace_a_way` (`WAY=k`);
- `measure_time_among_traffic` (`ONE=k`, `TRACE=1`);
- `measure_hunted` with `HUNT_PREY=rival`, or `HUNT_BY=rival` (`HUNT_CARS`, `HUNT_RULE`,
  `HUNT_PACE=equal`), and `TAG_TRAFFIC=30` for traffic.
- On the machine it was built on, `target/scratch/ai-driving/keep` has scripts for these and the logs of the numbers above.

## The user's feedback, 2026-12-29

Not begun.

- Infected: clean cars often drive into dead ends, and that's usually their end. They mustn't.
- AI cars are reluctant to use small paths or cross grass: a shortcut of a few metres through grass
  by the player can send them hundreds of metres round.
- Sometimes they go off the track, though.
- On the Autobahn the user got behind the hunters and they just drove on, never considering turning
  back. Chasing cars have to be more lenient about following roads.
