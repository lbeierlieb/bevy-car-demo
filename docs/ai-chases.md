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
- Traffic is off while AI cars are in, as in races, until step 5.
- Up to 7 AI cars a round (the server's `--ai-cars` over all rounds stays). The host adds and
  removes them and chooses their cars, as in races.

## Steps

1. **Free driving**: a driver that goes from anywhere to anywhere on the roads (one-way
   roads and the event's fence minded), takes a new way at any time without a jolt or a
   stop, turns round where it must, and drives as fast as the car can. Lines prepared in
   advance or off the server's step, so it never stutters. No game uses it yet; tests and a
   measuring run do.
2. **Infected**: clean ones spread out, keep away from the infected and out of dead ends;
   infected ones chase, aim for where the other will be, and don't all pick the same one.
   The lobby's rows for them.
3. **Car hunt, AI hunters**: one follows, the others cut the hunted off on other roads; with
   "Stop them" they box it in.
4. **Car hunt, an AI hunted**: flees, prefers roads with several ways out, doubles back
   before it's cut off.
5. **Traffic with AI cars**, and the last tuning.
