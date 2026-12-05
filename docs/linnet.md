# Plan: the Linnet (a first-generation small roadster)

Shaped like the 1989–97 first-generation small Japanese roadster, under a made-up name
(user's decisions: name "Linnet", a new N-series engine, pop-up lamps drawn closed).
Class "Roadster", chassis place 8, always open (top folded behind the seats), two
seats, a boot lid, no rear bench.

## Targets (the real car's published numbers)

- Chassis: 2.265 m wheelbase, track 1.41 / 1.43, 3.95 × 1.675 m, ~1.23 m tall with the
  top up; ~950 kg kerb, ~52 % front; 45 L tank; double wishbones all round; 185/60 R14
  on 5.5" alloys; vented front discs, solid rear; open differential; drag area ~0.7 m²
  (top down).
- Engine N16 (`N-series four`, its own bellhousing, longitudinal): 78.0 × 83.6
  (1.6 l), 9.4:1, DOHC 16 valves, fixed cams, ~85 kW at 6500, ~136 N·m at ~5500,
  rev limit 7200.
- Gearbox "5-speed (inline, N pattern)": 3.136, 1.888, 1.330, 1.000, 0.814, reverse
  3.76; final drive 4.30.
- Performance: 0–100 km/h ~9 s, ~195 km/h, 100–0 ~40 m (the bot may be a bit slower).
- Traffic weight ~0.5.

## Steps (a commit each)

1. The N series: family, N16, manifolds, injectors, stock ECU, baked maps, a test that
   it makes its numbers; shops sell it.
2. The Linnet: gearbox, chassis (outlines first borrowed from the Merrow, scaled),
   layout, brakes, rear parts, shafts, trim `linnet.1-6`, shops, fixtures (fingerprint,
   saved car), `PROTOCOL`; tests that it is what the plan says and goes and stops in
   its time; power slides checked.
3. The body model `tools/models/linnet.py` (the Merrow's way through the cockpit): oval
   mouth, closed pop-ups, round arches, a beltline nose to tail, a ducktail boot lid,
   full-width tail lamps; outlines copied into the chassis; renders and screenshots
   for review.
4. Notes and backlog (working pop-ups, the 1.8, limited slip, hard top); this plan
   deleted.
