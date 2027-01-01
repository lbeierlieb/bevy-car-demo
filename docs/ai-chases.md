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
3. **The attack** (built, "The attack"): the last metres by a short look ahead instead of one aim: the choice of wheel
   and pedals that leaves the other the least room, whichever way it goes; by "Tag them" at full
   speed.
4. **Stopping** (built, "Stopping you"): a hard hit on purpose while another hunter is near enough to use it; alone,
   pushing at the same speed.
5. **Together, lightly** (built, "Getting near, and from the front"): head-on one after the other. Turning round early and
   other ways of getting near were tried and dropped.
6. **The hunted** (built, "The hunted near a hunter"; the user is to play it): swerving late, feints and braking by the same look ahead, and off
   the lot the way it means to go.

## Where it stands

**Done**: step 1. Step 2: drivers ask more of their tires (`PUSH`, `roam.rs`), slow moves are
quicker and brake for the ground they're on, a turn the car gives up in is done by moves from then on, the
rescue is asked for sooner (`MIRED`), the hunted hurries at a greater distance (`CALM`), and a car that
wants back turns round where it first can. In traffic it keeps its line where nobody is
met and in tight turns, makes room on its line for those that come (`Lane::Room`), thinks of falling in behind
each of the next `PASTS` cars and still while it's beside one, and tries finer slower ways (`SLOWER`). The
race's bots use none of it (`measure_routes`: the same to the last digit on all routes with two cars).

**Measured** (before: the old driving on the same base, with the same opponent):

- Clear road against the same car at its best (`measure_against_the_best`): +6.2 % before, +3.1 % with the
  new driving over the 11 ways measured both times. What's left is mostly bends, then braking.
- What it's after suddenly behind it (`measure_turning_back`, 24 places): the Vireo is back after 28 s instead of
  33, the Bothy after 27 instead of 31, up to 16 s sooner in one place; the Merrow and the Harlow as before.
- Traffic (`measure_time_among_traffic`): +20.1 % before, 29 of 32 ways reached, 5 hits; now +18.9 %,
  all reached, 6 hits. On the 29 reached by both +20.1 and +17.7 %, 3 % less time in all. Little of that is sure: runs
  of the new driving that differ only in small things came to between +14 and +17 % on the same ways. The goal, well under half the old loss, isn't
  reached. Most of what's left is getting back the speed lost behind others, then following.
- Wanting elsewhere all the time (`measure_restless`, 192 drives): 168 without trouble, 169 before, with 9 touches
  instead of 13, but 10 instead of 3 that stood for 20 s or longer (till the helicopter comes, in a game).
- Against the test opponent, 32 rounds each (16 with seven hunters). It as the hunted: caught (tagged or boxed in)
  / got away / ended its round by itself, before and now:

  | | clear, before | clear, now | traffic, before | traffic, now |
  |---|---|---|---|---|
  | 1 hunter, "Tag them" | 11 / 14 / 7 | 15 / 14 / 3 | 17 / 11 / 4 | 20 / 7 / 5 |
  | 3 hunters, "Tag them" | 16 / 8 / 8 | 21 / 9 / 2 | 19 / 4 / 9 | 27 / 2 / 3 |
  | 7 hunters, "Tag them" | 12 / 1 / 3 | 13 / 2 / 1 | 13 / 1 / 2 | 14 / 2 / 0 |
  | 3 hunters, "Stop them" | 13 / 11 / 8 | 11 / 20 / 1 | 17 / 8 / 7 | 16 / 13 / 3 |

  It as the only hunter: the AI car got away from it in 28 before and 27 now, in traffic in 7 before and 15 now.
  So by "Tag them" they catch more often (63 before and 83 now of 128 with one and three
  hunters, more than chance), by "Stop them" they don't, and the hunted holds out far better in traffic. The
  opponent drives with the same `Driver`, so it became better too: a person doesn't.
- What a step costs with seven hunters: the same as before (a median of 0.04 ms clear, 0.06 ms in traffic).

**Why it still gets away**: by "Tag them" the hunters are some 300 m behind for most of the rounds it does
get away in, and in 17 of 23 never come within 30 m. With an equal car a head start can only be made up by
cutting it off, not by driving. By "Stop them" they reached it (within 5 m in 14 of 20) and couldn't hold
it: step 4 was for that.

**The three tests that were red** (`tours_come_to_every_place`, `it_goes_elsewhere_at_any_moment`,
`inside_a_fence_it_keeps_to_the_roads_there`) are green: the slow moves' `HURRY` had the car run on past
its moves' ends on grass, up a bank or off a kerb, where it hung on its belly. They look at a few drives only and
any change may turn one red by chance: `measure_restless` says more.

**The test opponent ending its own round**: it stood, in a dead end or level with its hunter at the start, since
its reckoning found no way it was safely ahead on. Now it runs for it. What's left (some 3 of 32) is mostly
in traffic, and wasn't looked into.

**Tried and dropped**:

- closing in on slower cars faster and later (0.6 to 1.2 and more, with less time gap): no better;
- less room beside others: hardly any gain, more hits;
- moving across the road faster: slower overall;
- counting the speed at the end of what's played forward: a better median, a worse sum;
- a dearer way off its line, on top of closing in faster: a better median, a worse sum, more hits;
- narrow village lanes cheaper for the hunted: caught more often;
- faster round the arcs of its slow moves (`SIDEWAYS`): nothing gained, twice the touches.

A single run is noisy (which ways are reached changes the sum): compare the ways both reached.

**Open, next**:

- Low cars hang on a crest or a kerb with their belly, one driven wheel in the air (way 14, turning off onto a
  steep road): the old driving did as well. It's the plan's word where a car gets over
  (`manoeuvre.rs`), or the helicopter's.
- The worst ways: 11 (not reached, before neither), 23 and 15. `ONE=k TRACE=1` shows them.
- It changes its mind on the way past others, and brakes for a car joining far ahead.

**Running the measurements**: ignored tests, run as `src/events/NOTES-reference.md` has it, with
`-- --ignored --nocapture <name>`:

- `measure_against_the_best` (`ai/roam/tests/yardstick.rs`; `WAYS`, `WAY`), and `trace_a_way` (`WAY=k`);
- `measure_time_among_traffic` (`ONE=k`, `TRACE=1`);
- `measure_hunted` with `HUNT_PREY=rival`, or `HUNT_BY=rival` (`HUNT_CARS`, `HUNT_RULE`,
  `HUNT_PACE=equal`), and `TAG_TRAFFIC=30` for traffic.
- On the machine it was built on, `target/scratch/ai-driving/keep` has scripts for these and the logs of the numbers above.

## The attack

Built (`ai/attack.rs`); the user is to play it. Before: the same tests with the old last metres in the same binary.

- **The last metres alone** (`measure_attack`: 8 scenes, 9 ways to dodge, 24 places each, 1728 in all; places are few, so a scene's
  numbers are good to some 10 points). Touched within 12 s, and within 3 s, before and now:

  | | ever | in 3 s |
  |---|---|---|
  | close behind | 65 → 72 % | 34 → 34 % |
  | 20 m behind, faster | 70 → 87 % | 6 → 30 % |
  | beside | 64 → 86 % | 63 → 85 % |
  | head-on, narrow road | 99 → 100 % | 90 → 100 % |
  | head-on, wide road | 95 → 100 % | 39 → 86 % |
  | head-on, wide and fast | 99 → 100 % | 34 → 54 % |
  | out of a side road | 39 → 65 % | 21 → 57 % |
  | on a lot | 52 → 68 % | 0 → 0 % |
  | **all** | 73 → 85 % | 36 → 56 % |

  The chaser touches at 81 km/h on average, 54 before. By trying, it crashed in 6.1 % before and 3.7 % now, fell far
  behind in 13.7 and 7.4 %, left the road in 5.0 and 8.6 % (nearly all on lots and out of side roads). One that
  steers out of its way head-on on a wide road, watching it: 71 → 96 %. Its wheel goes from side to side as
  seldom as before.
- **Whole hunts** by "Tag them", 32 rounds of each: one and three hunters, clear and with traffic.
  Against the test opponent as it was 81 of 128 caught, 71 before. Against one that also steers out of the way late
  (`HUNT_PREY=dodges`) 82, 75 before; of the times a hunter came within 25 m of it, it got away (60 m) from 15 of 94,
  30 of 110 before. With seven hunters (16 rounds) about the same. So once near it they are more dangerous, sure in the scenes
  and likely in the hunts; over a whole hunt it's little, within what chance does.
- **Infected**, 16 rounds each: with four cars 34 caught, 30 before, with eight 99, 95 before; the clean won 9 and 5 rounds,
  as before. Of the times one went at a clean car 64 % ended in a catch, 42 % before. More engines are cut by touches at full
  speed: 130 in all, 84 before.
- **What it costs**: a look 0.3 ms, at most 0.9, at the desk, ten a second for each car near the other. A step with at
  least five of seven hunters near, that work in it: a mean of 2.0 ms, 3.0 before (the desk's other work is most of it); its median 0.04 ms, 0.02 before.
- **Tried and dropped**: other weights for the worst case (a quarter, two and a half times) and for keeping a choice (a third):
  no difference.

**Open**:

- Why hunts hardly end more often: the hunters are seldom near ("Getting near, and from the front").
- A quicker car driving straight on in front isn't caught, as with any player.
- The hunters touch an equal car that brakes or dodges soon; out of a side road they are often still too late.
- In Infected a hard touch leaves cars with their engine off for a moment.

## Stopping you

Built (`Board::hits`, `Aim` in `ai/attack.rs`, `ai/hold.rs`); the user is to play it. By "Stop them" only: "Tag them"
and Infected play as before (`measure_attack`, hunts with three and seven and Infected came out the same to the digit).

- **In short scenes** (`measure_stopping`: hunters near one that drives on, dodges late or pushes its way out, on six
  kinds of places, 30 s each; 576 scenes, 144 for each number of hunters, so good to some 5 to 8 points), before and now:

  | | stopped | caught (10 s) | held the longest | got 60 m away |
  |---|---|---|---|---|
  | 1 hunter | 25 → 48 % | 19 → 26 % | 4.4 → 4.9 s | 47 → 42 % |
  | 2 hunters | 45 → 65 % | 24 → 47 % | 4.6 → 6.2 s | 41 → 28 % |
  | 3 hunters | 44 → 78 % | 31 → 65 % | 5.1 → 8.0 s | 37 → 14 % |
  | 5 hunters | 56 → 85 % | 44 → 74 % | 6.5 → 8.6 s | 34 → 12 % |
  | **all** | 43 → 69 % | 30 → 53 % | 5.1 → 6.9 s | 40 → 24 % |

  Before, the commonest way out was that the hunters left it: braking to a stop 10 m off, driving past, turning away, or
  waiting on the road as it stood beside it (163 times, 62 now). Now it's out forwards, along its side.
- **The hard hit** is worth about 12 points of the caught (54 % without it, 66 with it, 216 scenes with two and more hunters); a
  hunter loses its engine by it in a bit more than every third scene (every fourth before).
- **Alone**: the push at the same speed changes nothing measurable (31 % with it, 32 without, 72 scenes); what helps alone
  is staying at it once it's slow.
- **Whole hunts** by "Stop them", 16 rounds each: boxed in / got away / ended its round by itself, before and now:

  | | test opponent, before | now | one that pushes, before | now |
  |---|---|---|---|---|
  | 1 hunter, clear | 2 / 12 / 2 | 5 / 10 / 1 | 2 / 12 / 2 | 4 / 11 / 1 |
  | 3 hunters, clear | 7 / 6 / 3 | 8 / 7 / 1 | 7 / 7 / 2 | 8 / 7 / 1 |
  | 7 hunters, clear | 10 / 5 / 1 | 9 / 5 / 2 | 8 / 6 / 2 | 9 / 6 / 1 |
  | 1 hunter, traffic | 5 / 10 / 1 | 9 / 6 / 1 | 8 / 6 / 2 | 8 / 6 / 2 |
  | 3 hunters, traffic | 10 / 2 / 4 | 10 / 2 / 4 | 11 / 3 / 2 | 11 / 4 / 1 |
  | 7 hunters, traffic | 11 / 3 / 2 | 12 / 2 / 2 | 9 / 4 / 3 | 9 / 3 / 4 |

  So one hunter alone catches more often (26 of 64, 17 before: likely, not sure). With three and seven it's no more than
  before (76 of 128, 73 before): once one of them had come within 6 m, these opponents were mostly caught in the end before
  too (71 of 89, now 75 of 90), and in the rest nobody gets there. What the scenes show is that it takes fewer
  tries; against a player, who gets out better than these do, that should count for more, but it isn't measured.
- **What it costs**: a step with at least five of seven near by "Stop them", the desk's work in it: a mean of 2.1 ms, 2.3
  before, its median 0.07 ms, 0.06 before. A hold's look 0.11 ms, at most 0.4, at the desk, ten a second for each car there.
- **Tried and dropped**: closing up at the speed of the one that's creeping off, and reckoning farther ahead where it'll be
  (`GETS_ON`): no better, rather worse.

**Open**:

- Alone it still can't stop a good driver often, and by speed it gets away on fast roads.
- One that pushes gets out forwards beside the car in front of it, a bit at a time.
- Whether a car that's caught feels like a pile: only a test by itself says no, not a player.

## Getting near, and from the front

Built is one thing (`ai/front.rs`): two hunters that come from the front come one behind the other, on different
sides of the road; the user is to play it. The rest is what was measured and what didn't help.

**Where the time goes** ("Tag them", an equal car that dodges, 32 rounds each):

| hunters | caught, clear | in traffic | first within 60 m after, clear | in traffic |
|---|---|---|---|---|
| 1 | 19 of 32 | 20 | 72 s | 12 s |
| 3 | 20 | 23 | 27 s | 18 s |
| 7 | 27 | 26 | 13 s | 12 s |

- One is within 60 m for 3 to 10 % of the time. Once one has come within 25 m after the start, it's nearly always caught: what's
  missing is getting there.
- They trail it by 8 to 28 s for most of a round, at the same speed. The head start is part of it; leaving the lot costs another
  10 to 28 s, as they turn round and queue in its exit (three seconds less for the last of seven since: "Leaving the lot").
- Most places gone to for cutting it off are given up on the way, as it went elsewhere: the hunters don't know its way, and
  mustn't. Had they known it from then on, they could have met it within a minute only 27 % of the times asked.
- Coming at it head-on on the same road within 25 m is rare: one to three times in 32 rounds.

**Two from the front** (`measure_from_the_front`, 72 scenes for each rule, two that begin beside each other): with
some 40 m between them as the first is there, 4 to 6 m before, 2 m apart across the road. By "Stop them" caught in 68 %, 62 before, with half
an engine cut each instead of one; by "Tag them" 98 % both times. So it's no more dangerous, measured: what changes is that it's two goes, and
that they no longer lose their engines on each other's crash.

`measure_attack` and the race's routes came out the same to the digit, `measure_stopping` within a point (53 % caught
both times). Infected: with four cars the same, with eight 97 caught, 99 before. Whole hunts by "Tag them" (32 rounds each, three hunters
clear and in traffic, seven clear) ended as in the table above: it happens too seldom to show there. By "Stop them" whole hunts weren't played again.

**What a step costs** with five of seven near, the desk's work in it, twice each: "Tag them" a mean of 2.8 ms, its slowest 1 % 31 to 34 ms, before and
now; "Stop them" 1.9 ms and 19 ms. The slowest 1 % by "Stop them" went up from 13 with the stopping (the step before this one),
again and again, not by chance; but the mean is the same. The scenes went another way since: 10 948 steps with
five near in place of 16 728, so a few heavy ones weigh more. The work itself isn't slower, nor is it done in the server's step.

**Tried and dropped**:

- *Judging each way to set out on by how it comes out whichever way the hunted goes* (in place of the one best place), with turns it's
  too near for at its speed left out: by "Tag them" 79 of 91 caught with three hunters, 71 of 88 before, the same with
  one (56 of 90, 54 of 87), by "Stop them" 35 of 60 and 31 of 59. All that may be chance; and in the
  short scenes with three and five hunters it held the other less often (63 to 65 % caught in three versions, 69 before), with
  `three_hold_one_that_pushes_its_way_out` red.
- *On the lot keeping to the way out it set out for*: no difference (64 rounds with three and with seven).
- *Turning round early to be as fast as it as it comes by*: worse on every kind of road. Going at it touches it in 9 of 10
  scenes even where the road is over 7.5 m wide; turning round it was caught in 22 % of those in place of 37 (59 scenes),
  over all in 22 in place of 34 (144). Turning takes 9 s and more, and pulling away from there as long again: it's by before that.

**Open**:

- Getting near is no better than it was. What's left to win is at the start (the lot) and in guessing better, not in the choice of place.
- These opponents dodge a car coming at them worse than a good player may: then turning round early could be worth another look.

## Leaving the lot

Eight lots, four rounds each (`measure_leaving`), when each hunter is out of it after they may go:

| hunters | before | now |
|---|---|---|
| 1 | 7.5 s | 7.5 |
| 3 | 6.7, 8.6, 11.6 | 6.7, 8.0, 10.5 |
| 7 | 6.1, 8.0, 11.0, 12.4, 15.4, 17.8, 19.7 | 6.3, 8.0, 9.6, 11.8, 12.9, 14.7, 16.4 |

- What was wasted was waiting: each stood till it was 1.2 s behind the one before it (`BEHIND`, `hunt.rs`; now half that). Half of
  that again has them stand in each other's way, and is no quicker.
- None of them touches anything but each other, at walking pace, with seven about as often as before (2304 steps in all, 2367 before), with three
  more (668 and 458, nearly all of it in one lot, where they jam either way).
- **The spots cost the rest**: where they face away from the exit each turns round in three moves (up to 15 s for one alone), and the
  exit's corner is taken at 4 m/s, one at a time.
- Tried and dropped: waiting for the moves it's planning before taking a new plan (the last of three out after 21 s);
  driving its slow moves with less care at gates and walls (no difference); letting them go on sooner behind one that stands (no better).

## The hunted near a hunter

**Off the lot the wrong way** was the worst of it, found in whole hunts: from standing it planned its moves onto the first leg of
its way alone. Where that leg was too short to come out on, it came out on any other road, in one lot round a block and back to
the hunters within 20 s. Now it comes out on any of its next `ONTO` legs, where that gets it on soonest.

**Close by** (`ai/dodge.rs`): the attack's look ahead turned round. It plays 18 things it can do (to a side, to one side and then the other,
braking, each now or a little later) against three a chaser may do, and does one only if it's clearly better than driving on, to its
end. `measure_fleeing`, 1296 short scenes, each the same before and now:

| touched, % | before | now |
|---|---|---|
| all | 69 | 62 |
| by an AI hunter, the test opponent, a `Person` | 80, 61, 65 | 77, 56, 54 |
| head-on: narrow, wide, fast | 88, 77, 63 | 81, 68, 51 |
| beside it | 74 | 55 |
| crossing | 59 | 59 |
| close behind, behind | 70, 68 | 67, 65 |
| at a junction: close, behind | 62, 58 | 59, 54 |

135 scenes ended in a touch only before, 51 only now: no chance. It pays for it: in 3 % of the scenes it runs into something or loses
its engine (1 before), at speed head-on in 10, and it leaves the road in 10 % (6 before).

**Whole hunts** by "Tag them" (`measure_hunted`, equal cars), how often it got away:

| hunters | clear (of 32): before | now | in traffic (of 16): before | now |
|---|---|---|---|---|
| one, the test opponent | 28 | 30 | 7 | 6 |
| three, the test opponent | 30 | 30 | 2 | 5 |
| one, AI | 25 | 28 | 4 | 6 |
| three, AI | 17 | 21 | 3 | 6 |

In all 100 of 128 before and 109 now clear, 16 of 64 and 23 in traffic: six of the eight better, one the same, one worse by a hunt, none of them sure by itself. Nearly all of it comes from
getting off the lot; with the dodging alone it was 101 and 16. The rounds are from eight lots, four times each, so one lot put right
counts for much. Infected, 16 rounds each: the clean ones won 6 and 7 with eight cars, 9 and 11 with four (34 caught before, 25 now).

The hunters near somebody are the same to the digit (`measure_attack`, `measure_stopping`, `measure_from_the_front`, fewer places
each), the race's bots too (`measure_routes`, the Vireo). That goes as long as only those getting away come out on a later leg: given to
the test's own prey as well, three hunters held one that pushes its way out in 4 of 10 scenes in place of at least 6. A step with
seven chasers near one costs the same: a mean of 2.8 ms, 3.0 before, the slowest 1 % 29 ms and 34, the desk's work in it.

**What the numbers don't show**: the test opponents chase where the car is and don't guess; a person who waits for the swerve, or comes from two
sides with a friend, will get it more often. One straight behind in an equal car isn't shaken off by any of this: braking, swerving and both, done
at 0.5 and at 0.9 s before the touch, all ended as driving on does.

**Tried and dropped**:

- *Deciding anew each time it looks*: it began to swerve, went back, and was touched as often as without (68 %).
- *Keeping its line till the last second* in place of making room early (`EVADES_FOR`) for one coming at it: worse on wide roads.
- *Turning off where a hunter right behind would be too fast for the turn*: liking such turns half as much again changed nothing, as it takes
  them already where they're worth it. A turn-off sooner than its driver brakes for isn't to be had at a speed the turn takes.
- *The short ways over open ground* (`links.rs`) for the hunted, by the chasers' rules: the same in the short scenes; three
  of the test opponent caught it in 6 of 32 hunts in place of 2, the nearest 341 m off on average in place of 454. They may come
  the same way, and it's slow on them. Infected's clean cars weren't tried with them, then.

**Open**:

- By "Stop them" it doesn't dodge: there a touch is nothing, and being hit hard is another reckoning.
- In traffic it's caught far more often than on clear roads, as before.
- Where it starts close to hunters that are out at once it can still be caught within seconds.

## The user's feedback, 2026-12-29

Built; the user is to play it. Before: the driving of step 2, with the same instruments. Rounds and hunts are
16 of a kind unless said, so a few more or fewer mean nothing.

- **Clean cars in dead ends** (Infected): eight cars went into one 32 times in 16 rounds before and were
  caught there every time (of 106 caught); now 10 to 17 times and 10 to 14 there (of 89 to 107), over four runs that
  differ in small things. With four cars 12 times and 7, now 5 or 6 and 2 or 3.
  They get away as the hunted of a hunt does now. The hunted of a hunt itself, before three AI hunters: 2
  dead ends in 16 hunts instead of 5, caught in none of them.
- **Turning back on the Autobahn**: what stopped them was that every reckoning took a one-way road for shut the
  wrong way, so there was no way back but by the next exit. After somebody 80 m behind it a chaser is
  back after 25 to 34 s at every one of 14 places with each of four cars, where none was within two minutes. It
  turns round and comes back against the traffic, no faster than `AGAINST_SPEED`; the barrier in the median is
  real, so it doesn't cross that. In dense traffic from standing (`measure_back_against_the_traffic`, 24 places,
  300 m back): 22 back, 59 s on average, 8 touches, nearly all at walking pace; before it let those by who
  come (`LETS_BY`) 19, most of them hit by cars at speed.
- **Short ways over open ground** (`ai/links.rs`): some 475 on the whole map, 25 m long on average,
  14 m of it off the road. 56 drives from one side of one to the other, with and without them: the Vireo 29 and
  42 s, the Merrow 32 and 51, the Harlow 31 and 42, the Bothy 29 and 47. The Bothy can take
  three times as many as a Shrike. Some drives got slower by one.
- **Off the track by themselves**: with eight cars in Infected 14 times in 16 rounds, 3 to 6 now, no slower for it
  (3.5 % over their best, as before). Most ran wide on the gas at full lock. What's left on clear roads are rare
  slides at speed; the other times a car is off the road it's pushed, rams, or passes over the verge on purpose.
- **Are they more dangerous?** Against the test opponent, no: caught (of 16 each) with 1, 3 and 7 hunters by "Tag
  them", then 3 by "Stop them", clear: 10, 11, 14 and 5 before, 9, 9, 14 and 5 now; in traffic 13, 13, 15 and
  10 before, 11, 13, 16 and 12 now. It
  keeps to the roads and never turns back on a one-way road, so it doesn't try what's new. Against a player who does
  they should be: only the single drives above show it, no whole hunt.
- What a step costs with seven hunters is the same (a median of 0.03 ms clear, 0.05 in traffic). Finding the links
  takes some seconds more as the server starts.

**Open**:

- The hunted doesn't take the links itself (tried, "The hunted near a hunter"); it does reckon with hunters coming over them.
- Links go straight from road to road, up to `FAR`: no way along a field's edge, none over a whole field.
- Somebody the car is after is followed over a link only where there is one: where it is beside the road for the last
  metres is still `Player::straight_at`.
