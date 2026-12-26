---
name: car-modelling
description: How to make or remake a car's body model in tools/models so it looks right, covering references, the stages from silhouette to details and what must be right at each, the tools (tools/models/look.sh for preview sheets, a reference laid over the model, reflection stripes, before and after, measurements), the reviews, and what went wrong before. Use before working on any car's shape, lamps, windows or details.
---

# Car modelling

The process. The technical rules (names, tones, welding, limits, the two ways to make a
skin) are in `tools/models/CLAUDE.md`: read it first, then the script nearest your car.
Take the sheet method, laid on formulas (`surface.py`, "A body of one sheet" there;
`vireo.py`, a hatch, `corwin.py`, a fastback with chrome, and `aldine.py`, a saloon, are the examples;
`shrike.py`, a rear-engined coupé, is a sheet typed row by row).

Work by looking. Build, look at the picture, name the worst thing about it, fix that, look
again, and compare with the picture before so nothing gets worse. Big things first: a
wrong proportion can't be saved by a good lamp, and every change of shape moves the
details drawn on it.

## The tools

`tools/models/look.sh <command> --help` says every option. A model is a car's name, a name
at a revision (`vireo@HEAD`) or a `.model` file. They read the built `.model`, what the
game draws; `--build` runs `build.sh` first (a loft some 3 s, a sheet some 15 to 80 s). A car
whose old body stays in the catalogue until the new one is done is built beside it: name
a `.model` file (`look.sh sheet target/look/new/vireo.model --build`).
Pictures go to `target/look/<car>/` (`-o` elsewhere).

| When | Command | Look for |
|---|---|---|
| every change | `look.sh sheet tessel --build` (8 views, 3 to 7 s; `--size 300`: 1 s) | the worst thing |
| proportions | `look.sh overlay tessel refs.json --how grey` | the model's lines off the reference's; the second picture (`-beside`) for the character |
| surfaces | `look.sh sheet tessel --how stripes --size 900` | below |
| real shapes | `look.sh photos tessel photos.json` (3 to 5 s a photograph) | the photograph, the model seen from the same place, its lines over it: what is blank, soft or too wide beside the real one |
| the sheet itself | `build.sh tessel --grid 0.35 --out target/look/fine/tessel.model`, then its stripes | the shape apart from the mesh: a ripple there is in the net, one only in the normal build is the mesh's |
| one place | `… --close 1.85,0.70,0.98,0.75` (x behind the nose, a right, z up, metres across) | corners, edges, seams; `--without Mirror` for what is behind |
| the driver's view | `look.sh sheet tessel --views seat,seatleft,seatright,seatback` | thick pillars, a windscreen's foot hiding the bonnet, holes, mirrors out of the picture |
| a step done | `look.sh compare tessel@HEAD tessel` with the same options | anything that got worse |
| numbers | `look.sh measure tessel` | every line marked LOOK: fix it or know why it is so |
| the last look | `look.sh sheet tessel --fine` (Cycles: shadows, true reflections, some 10 s) | the whole, as a stranger would see it |

- The quick sheet has no shadows on the car and no reflections of it in itself: judge
  highlights on the stripes and with `--fine`. Larger or cleaner `--fine` pictures cost
  much more (`--size 1400 --samples 64`: minutes): only at the end.
- Stripes: every stripe is one height of the mirrored surroundings. On a good surface they
  run evenly, and pass a shut line without a step. A wiggle is a ripple, a closed ring on a
  side a dent or a bump, a corner in a stripe a kink (right on a drawn crease only), a
  place where many crowd a tight bend. A jagged edge with teeth a triangle long is the mesh
  being coarse there, not the shape: it shows in the paint only where the surroundings
  change sharply. A flat-shaded model is striped as if it were
  smooth. Crowded stripes flicker at small sizes: go nearer before believing them.
- `measure` lists the most uneven places (`sheet --marks` shows them in pink); tight
  bends (a nose's tip, a sill) are among them by nature. It also finds hollows in the side
  windows' outlines, parts that stick out of the skin, and what the game's tests ask; and
  `--outlines` prints the `deck`, `cabin` and `plan` for `catalogue/<car>/chassis.ron`.
- One Blender at a time, under `systemd-run --user --scope -q -p MemoryMax=2500M` when
  another agent works beside you.

## References

- The published dimensions first: length, wheelbase, width, height, both overhangs, tracks,
  tyre sizes. Compare them with the chassis (which stays): a chassis 2 cm longer is fine,
  a drawing scaled to the wrong length isn't.
- Best: a dimension drawing with side, front, rear and top at one scale, without
  perspective (e.g. dimensions.com; an SVG through `rsvg-convert -w 1800 -b white`). Next:
  photographs from far away with a long lens, straight on, at the height of the wheel hubs;
  the wheels' ellipses show how straight. Near photographs mislead: the nearer end is
  larger, the roof hides behind its edge.
- Beside these, three-quarter photographs, high and low, of the same version of the car:
  they show how the surfaces run, which no drawing does. Look at them for every stage.
- Check the version (facelift, body style, doors) on every picture. Drawings are often of
  the sport version: its lower springs, skirts, bumper corners and wing aren't the plain
  car's (compare the published heights, look at photographs of the plain one).
- A drawing's views may disagree with each other and with its own numbers by a few per
  cent: measure each view's width and height against the published ones and scale the
  crops to them, or the overlay argues against itself.
- A side view whose wheelbase is too long for its length (compare the published ratio) was
  drawn from a near photograph: its nose and tail lie wrong. A small picture without
  perspective is better than a large one with it: enlarged, its edges still tell a centimetre.
- Finding them: a search engine's picture search with curl gives the pictures' addresses
  (drawings under "blueprint", press photographs under the model year and "3-door");
  Wikimedia Commons answers its API for file searches.
- Read the drawing's lines off a grid in the car's metres laid over an enlarged crop
  (ImageMagick), before typing the net: the first overlay then fits within 2 cm.
- They stay out of the repo (the scratchpad, a folder of their own), and requests for them
  say nothing about the user or the project. No badges, lettering or copied wheels, and
  never a downloaded 3D model to trace ("Shapes" in `tools/models/CLAUDE.md`, which also
  says how near each car may come to its real one).
- `overlay` lays them over the model: `refs.json` gives each view's crop and two known
  points (`look.sh overlay --help`). Take points far apart: the wheel centres in the side
  view, the tyres' outer feet from ahead and behind, the ends from above. A few pixels
  checked by a second pair (the roof's height) tell whether the scale is right.

## The stages

Each must be right before the next begins. Commit each.

1. **Silhouette**, in side, front, rear and top views, the plain grey shape without
   details. Wheels and arches first, then roofline, bonnet, glass line, overhangs, the
   sills' height, then the widths: cabin, shoulders, haunches, the ends' rounding in plan.
   Right when the overlay is within 2 cm everywhere but where you chose otherwise, and the
   grey three-quarter views have the car's character beside `photos`. Front and rear views as carefully as
   the side: the width of the cabin and the slope of its sides only show there.
2. **Surfaces**: how the shapes flow into each other. Right when the stripes run evenly over
   bonnet, sides, haunches and roof, with creases only where they are meant.
3. **The user's look at the grey shape**: `overlay … --how grey` and a grey `sheet`, beside
   the three-quarter photographs (`compare photo.jpg view.png`). Lamps and details begin
   after their yes (working alone overnight: note it, go on).
4. **Openings and lamps**: windows with their frames, arches, lids, lamps, grilles and
   intakes. They make the face, so their place and size come from the overlay too. Right
   when each outline runs clean in every view, not only the one it is drawn in.
5. **Details**: shut lines, handles, mirrors, slats, plate, tailpipes, the lamps' insides.
   The last details that make it look real are dark gaps and recesses with real depth, not
   more lines.
6. **Everything else of the model**: widebody pieces (`--wide`), add-ons (`--add-ons`), the
   interior through the glass (`--inside`: the game's dash and seats as green boxes, from
   the outlines in `chassis.ron`), pieces taken off (`--without Bonnet`), the mirrors seen
   from the driver's eye. `measure` clean.
7. **The review** (below), and its worst points fixed.
8. **The game**: "Bringing a draft into the game" below.

## Bringing a draft into the game

A draft (a branch with a built car nobody has seen in the game) goes in like this, as all twelve did. An open single-seater: read
"An open single-seater" below too.

1. **Take the files over**, don't merge: only the car's own `<car>.py` and `<car>_form.py`, and what
   its shared tools have that ours haven't. What a draft imports from another car's script goes into
   `curves.py` or `carving.py` first. Then the built `.model` must be the draft's but for
   what our shared tools do better since (say what: e.g. the lined rear wells), and every other remade
   car's byte for byte ours (`build.sh <car> --out FILE`, `cmp`). Its
   paragraphs in the notes come with it.
2. **Sit in it** before anything else, old and new: the four seat views side by side. An A pillar drawn from outside
   comes out twice as thick from the seat; moving it later moves the glass, the door and the wipers. The
   firewall must reach the fenders' insides, with a shelf over it to the glass's foot (`Trim`, 1 to 2 cm
   under the glass), or the paint's back shows as a ragged edge beside the dash.
   Look at the bonnet from ahead and above with the sun behind it too (another player's car in the game shows it): a
   soft fold whose angle passes through the smooth angle on its way looks crumpled; well under it (the Bothy's
   `RAISED`) or well over it all along.
   Then the bonnet and the flanks as `stripes`: what the form itself has wrong (a hollow beside a fold that
   comes back up) no net cures.
   And count (stock, every bolt-on, widebody and bolt-ons together, the hot version's too): the widebody
   adds some 800 to 1,000. What pays for it, unseen: rows of corners another part covers, the insides of lamps'
   and grilles' floors and of the glass's black edges, a plain lining behind the tail lamps for their insides.
   Insides laid coarse (`INNER`, `carving.lay_skin`) are quick savings, but look from the seat after each: the
   paint's back comes through where the skin bends hard beside a window.
   How open the windscreen is, told exactly: cast rays from the eye at the old and the new model, up in the
   middle and to both sides at a few heights, and compare the angles where the frame begins and ends; the
   pictures only show that something is thick.
   When the pillar is made thinner, look at it from above too: drawn in two views, its paint can vanish
   where the outlines meet, and from the seat that shows only as a bulge.
3. **What the parts need of the model**, changed in the script, before measuring anything:
   - no tailpipe (the game draws the exhaust's), no mechanicals;
   - the floor flat at the chassis' `floor` (`PAN`), wells as `Dark` boxes no larger than the old
     ones unless the car is meant to take larger tires (`ARCH_R`: old `space.ron`'s well over two), and `PAN` rising
     behind no later than the old floor did, or the pipes come too near the road;
     nothing else `Dark` in the nose but the openings (a black chin is `Trim`);
   - nothing of the shell (a lamp's leg) under the bonnet behind the radiator: `space.py` takes the first
     thing over the bay for the bonnet, and the airbox "hits the bonnet" (a leg as a thin upright slab is safe);
   - a lamp whose glass is `Glass` wants a dark bowl behind it: the game's glass is half transparent, and one
     sees the wing's inside through it (the sheets draw it opaque);
   - the engine room's and boot's sides as `carving.inner_skin` and the floor between the wheels by `underneath`'s
     `keep`: a draft's insides laid as fine as its paint cost thousands of triangles;
   - an open car: doors lower than the game's dash (it goes down with them, `Body::low_dash`; before that its ends
     stood out over the sills and only the first shot showed it), and a boot closed off from the cockpit;
   - side pipes: `sides` of the car in `space.py` and in `geometry/exhaust/cars.rs`. A silencer's corner through the
     sill's cover is found by no test: look at the sill from the side, enlarged. A slimmer, taller one of the
     same section goes in without a change to the engine;
   - twin tailpipes far out in the apron: `tips` of the car in `space.py`, and lay the exhausts anew
     (`LAY=<car>`), which keeps their flow to the bit if their lengths and bends come out as before: read
     its report;
   - a widebody's flares as skins of their own over the plain sheet (`flared` in `harlow.py`): a second sheet for
     the wide body is not needed;
   - a thin line of paint seen from the seat along the window's foot: the skin's corner there pokes through the
     lining, which has fewer corners. Find what a line is by casting rays from the eye at the model before mending
     (a slit with its lining a few mm behind is a back face, which `look.py` draws and the game doesn't);
   - `way` in `pieces.face` is in Blender's frame (forward is +y): a panel seen from the seat faces (0, -1, 0);
   - with the engine behind: the bulkhead where the old model had it, walls beside it over the wells in
     `Carpet` (`space.py` minds `Inside` and `Trim`), one hanging from the rear glass's foot, something
     behind the light bar; the tail's skin clear of the charge pipes. `space.py` lays one plane under each
     stretch of the tail, so at a round corner a few mm of shape move its wall by cm, either way:
     try a push of some mm there (`corners` in `shrike.py`) before touching a pipe;
   - plates of one's own beside the firewall (door pillars, a boot's front wall) in `Carpet`, a chin or anything
     dark that faces forward in `Trim`: `space.py` takes flat `Inside` and `Trim` for the firewall, and
     forward-facing `Dark` in the bumper for a cooling opening. What hangs from the nose down (a fog lamp) belongs to the
     `Shell`, or the bumper's lower edge comes out wrong;
   - a flare's lip a few mm below the arch's own edge, or `space.py` takes the stock lip for it;
   - the nose's skin ahead of the crash bar the game draws (`cooling` in `chassis.ron`: its corners are
     `front_overhang` + `radiator` - `support`'s last - 0.05 behind the nose, and it must also lie behind the mouth's grille and lower lip, or it stands out of a
     low mouth; push the radiator back and the mouth's floor forward until it does), the bumpers' lower edges down
     to the old heights: the rear one's, in the last 12 cm, says where the tailpipes may come out;
   - the front fenders' own lips (`lips`), a wing that stands on the `Hatch`, `CONVEX` as before,
     the interior mirror in the driver's picture;
   - few corners on one-sided details (a fuel flap): the model's mean across has to stay at 0;
   - what is seen with panels off: head lamps held by the shell (`lamp_carriers`), insides behind the
     tail lamps, the door's rear edge cut as a line along the pillar (a piece's
     border where no line of the mesh runs leaves teeth). Look at `sheet --without
     Bonnet,Fender,FrontBumper,Door` and `--without Hatch,RearBumper`.
     Look back from the seat and into the boot with the lid off as well: ground or sky seen beside a tail lamp's lining or
     over a rear wheel's box is a hole (the box must cover the whole opening, not only a narrower well);
   - a flare on stepped cladding: its feet stay a little proud, or they fade under the steps in rags.
4. **The chassis' figures** (`chassis.ron`): the script's `FRONT_OVERHANG` and `EYE` first (if they are the
   chassis' already, nothing of the rest of this paragraph is needed). The eye
   moves with the overhang, or the seats' weight moves; make `eye -
   overhang` come out the same number in f32 (another digit at the overhang's end does it), or every drive's hash changes. The box it collides
   with moves with the nose: where a test of a crash or a scrape can't take that, `hull_overhang`
   keeps the old one. Then `look.sh measure
   <car> --outlines` into `deck`, `cabin` and `plan` (smooth out what a rub strip or a wiper does to
   them, keep the cabin's top at its old height, both glass slopes steeper than 0.2 to their very ends or
   the roof lining follows them), and `hold`'s `from`. Pipes held under a nose that moved further than
   the box: `hung_overhang` keeps them where they hung.
   A wider track on the chassis: take the same off the wide subframes, spelt so that the hot version's
   fingerprint stays to the last digit, and give the drive shafts' `reach` the new length.
5. **Build, then measure**: `build.sh <car>`, `space.py <car>`, in this order after every change of the
   script. Read the diff of `space.ron`: wells, lips, openings, firewall and wing feet should have
   moved by what the shape did. `space.ron` holds the model's hash: a server built with another model refuses
   the catalogue ("measured off another body model"), so rebuild the binaries before the next shot. In a script, let the shots follow
   the build in one command: waiting for a line in the build's log finds the last build's.
6. **Tests**: `cargo test --profile release-dev -- body:: geometry:: catalogue:: mechanicals:: car::
   adjust:: cargo:: items:: sim:: wire_bytes storage::` (the last: all models packed have a bound). Expected to change: `fingerprint.txt` (`CAR_SIM_BLESS=1`; read its diff:
   a stock car must not be in it), `wire_bytes.txt` (`write_wire_bytes`; the game's data only), tests that state how far the old wing reached, and the lists of remade cars in tests (lamps,
   mirrors, widebody pieces, plan outlines), where the car joins.
   A part that goes away because another took its place: `REPLACED` in `src/saved.rs`, and the trim's old saved
   car stays as it is, the proof that old cars load. Print the driving figures of the old car before the
   first change (`balance_by_speed`, `road_car_balance`, `coast_turn_ins`, `pedal_steps`).
   `every_swap_that_drives_goes_in` belongs to the room as much as `every_factory_car_fits`: run both right after
   the first `space.py`, before laying a pipe, as the room must take the family's other engines too.
   Anything else is the model's fault: mend the script. What it was the last times: details on one side only
   move the model's middle (a round fuel flap with many corners: balance it with a towing eye's cover);
   a sliver by an arch counted as the shell's; the floor rising ahead of where the exhaust does (`PAN`);
   a painted piece with too few inside faces, or an unpainted bumper without any (a painted edge on its back). A trim with new parts of its own needs its saved car anew:
   empty `testdata/saved/<trim>.car`, then `write_saved_cars`. New parts that mustn't change how it drives take
   their mass out of the panel they hang on (another `made` of it, `like`), so each place weighs what it did.
7. **Pipes** stay as they are while the tests say they fit, even with the tip a few cm further under
   the bumper: laying them anew (`LAY=<car>`, `lay_the_factory_exhausts`, `lay_the_factory_intakes`)
   finds other bores too, and the engine's figures change with them. Only if one hits, or its tip isn't in
   the bumper's opening for it: then turn it round where the pipe settles somewhere near and cut the opening there,
   as the opening moves more easily than the pipe.
   - The game's own things under a lower skin (`mechanicals.rs`: the battery in the front left corner, the front strut towers' lids, the rear bench's
     back, the dash) come through as dark specks or wedges (the dash at the windscreen's
     lower corners: `measure`'s "dash block"; begin `cabin` some cm further back; or the cockpit's
     own dash above it: `dash_depth` in `chassis.ron`): no sheet and no test shows them, the first shots do.
8. **Look, in the game** (the `screenshots` skill), old and new with the same cameras: the old
   game, server and `catalogue` are what `target/sandbox/release-dev` holds before the first change (if newer
   than the sources): copy them away (new ones too, by `mv` over the old: a running server's file is busy), and take the whole old set while modelling, as it doesn't change. First three or four pictures (front and rear
   three-quarter, the seat) and the model mended; the whole set only once the tests pass (fifty shots take
   one to two hours: pick, don't take all), as one script in `nix develop -c` (outside it `python3` is missing and
   every shot fails). Day, dusk and night from both three-quarters, the
   cockpit, every panel off, the add-ons, the lamps on. If the model changes after the set, retake only what shows the change and some ten
   standard ones (both three-quarters in day, low sun and night, side, seat, widebody, panels off), and say
   which pictures are of the earlier model; the old car's are never taken twice. Two-player pictures cost the
   most, minutes each: one round, with several frames each (`ALSO`), as the other's car comes and goes when the VM is slow. Judge lamps here, not in the sheets. Red tail glass is lost in
   red paint by day without a wide black field round it: look at the car in red. Blinking lamps need
   three frames 0.2 s apart: two may both fall into the dark half.
   The sheets look from the chassis' `eye`: after the overhang moved, change `chassis.ron` before judging the seat views.
9. Commit the tools, the model with its figures, and the refits apart; `check.sh host` at the end.

### An open single-seater

As the Skerry. What doesn't apply: pillars, glass, doors, wipers, wheel wells and arches, a widebody, the crash
bar and its nose, the interior mirror, head lamps. In their place:

- **The seat**: the scuttle, the mirrors, the front wheels and the hoop; nothing of the tub's rim higher than before.
  The binnacle's back leans as the instruments do (`GAUGE_TILT` in `cockpit.rs`), or it cuts off their tops.
- **The room** is the engine cover and the pods (`middle` in `space.py`). A slim cover is the hard part: compare
  its half-widths with the engine's bounds (plenum, compressor, a flat engine's heads) before anything is laid, and
  widen it there first, running out over half a metre: a bulge that ends sooner has a pale band of
  sky down it in the game, which no sheet shows. End the cover's flanks at the pods' tops, so that the bay goes on into them. A
  wall is 40 cm thick outwards in the check: beside the rear suspension it must be a thin box.
- **Coolers** lie back under the pods' tops (`leans`, `side_leans` in `cooling`), the battery behind one.
- **Pipes** can't stay where they are: nothing fits by chance in so narrow a tail. Lay the exhaust, then
  the intake, then look at both together (each is in the other's way). A tight charge pipe is laid by one
  luck after another (`laid` in `intake/laying.rs`), minutes long; its printed `charge` goes into the engine's
  own block file, or it drives otherwise.
- **The suspension's inner ends**, which the game doesn't draw, are the model's (`suspension` in `skerry.py`).
- **`width` and `plan` grow with the pods**: look for what reads them as the tub's (`half_width(`, `body.width`).
- **Low pods' tops count as facing inwards** in `faces_point_outwards` where they are flat: let them fall outwards
  by some 15 degrees.

## The review

After stages 2 and 6, have a fresh agent look: it gets the pictures (`sheet`, `sheet --how
stripes`, `overlay`, a few `--close`) and the references, nothing about what was done or is
thought to be weak, and one question: the five worst things about this car, in order,
beside its references, each with the picture and the place. Fix or answer each; don't
argue with it in the prompt. Then the user sees `--fine` pictures of all standard views,
the overlay, and before beside after.

## What went wrong before, and how not to

- **Proportions judged by eye and from near photographs.** The Shrike's cabin was 5 cm too
  narrow a side, so it looked like a bubble; nobody could say why until a drawing lay over
  it. Overlay in the first hour, all four views.
- **A big blank area is a line in the wrong place.** The Shrike's bumper looked tall and
  plain because its bonnet ended 20 cm too far back; the cure was the bonnet's front edge,
  not more grilles.
- **Outlines checked only in the view they were drawn in.** The side glass's front corner
  was fine from the side and hollow in the three-quarter views: the outline swung in, and
  the surface under it turned flat besides. Check window outlines (and lamps) for hollows,
  pinches and S-curves in `front34`, `rear34` and `low34`, close up and without the mirror;
  an edge that should be convex bends one way only, right into its corner. Fix the outline
  and the surface: either alone may be the cause.
- **Two outlines drawn in different views** meet round a curve: the pillar between side
  glass and windscreen came out pinched, twice. `measure` gives its width at five heights.
  Give the net a column on each of its edges: a pillar between two columns' lines lands
  where the sheet happens to run.
- **Lamps**: from ahead they are what they are in the drawing, but lying on a sloping wing
  they look different from everywhere else. White rings in black glass look like staring
  eyes, small bright blocks like teeth: judge the inner graphics small, from ahead and in
  `low34`, as a face.
- **Everything a little soft**: a sheet rounds what a real car folds. Look for the edges in
  the photographs (the shoulder, the bonnet's edge, a bumper's lower lip, the arches' lips)
  and give each its own edge: a B-spline rounds everything over some two spaces of its net,
  so either rows a centimetre or two apart (a bumper's crease), or a push along a line after
  it (`surface.Fold`, and `surface.Step` for a panel standing out of its surroundings, as a
  bonnet's), or two sheets. The mesh's corners must lie on the edge, or it's soft again:
  draw it along a column or row of the net.
- **A pinched, lumpy corner that patching never cured** (the Tessel's rear quarter, two
  rounds): too many hand-typed points on one calm surface. Say the surface by a few smooth
  curves and lay the sheet onto it; that also straightened the sides,
  the tail and the bonnet at once. Print how far the old points lie from the curves first:
  within 2 cm everywhere, or the curves are wrong.
- **Lamps like stickers**: flat shapes on a flat pale ground with a thick black edge. The
  Tessel's cure: press the whole lamp some 5 cm back as an open
  housing in a duller tone, stand concave bowls in it (rim, bright cone, lens, bulb), cut
  the big one off by the lamp's foot, a wall before the indicator, and only a shut line's
  thin seam round it. The mesh needs no corners on the housing's floor.
- **A colour judged on the wrong picture**: before calling a trim too grey or a lens too
  pale, check that the picture draws the tone as the game does (`look.py`'s `linear`; the
  lenses' own colours are in `src/night.rs`). `TailTurn` is the red indicator that
  vanishes when off, `Indicator` is amber always.
- **Blotches on a bumper's corner**: one section carried along one smooth line in plan
  stays calm where rows typed by hand never did.
- **A blade or skirt melted out of the bumper**: a hard edge standing out is a shape of its
  own laid over it, ending just short of the wheel's opening.
- **Teeth and flecks along a bend**: the mesh's corners lie irregularly there. Lay strips:
  two or three lines along the bend with their corners side by side, rather than a finer mesh everywhere. `Skin.lattice` takes the corners in
  even rows and columns of the net: fewer triangles for the same evenness, but each column
  begun or ended between two rows shows as a streak.
- **A photograph's camera from too few points**: with points on the cabin and wheels only,
  `photos` put the Tessel's nose 4 to 8 cm off, which looked like a fault of its corners.
  Give it points at both ends of the car too (the lamps' corners), then judge.
- **An outline closed on the middle** drawn in as if it ended there folds over the middle
  (a dark wedge down the windscreen): mirror it first (`surface.half_inset`).
- **Rules only the game's tests know**: run them in mind before the end: each painted piece's
  inside at least 0.8 of its paint (a thick lip on a hatch breaks that: dark underneath).
- **Trims with other bumpers**: settle where the bumpers and skirts end first, on lines all
  versions share, and cut them into the skin (the Tessel's seams). They go into one model as "another
  make of the bumpers" (`tools/models/CLAUDE.md`).
- **Rows typed by hand at all**: with the body said by formulas from the start (the Harlow) the first build already lay within 2 cm of the drawing, and each fault
  had one curve to change. What went wrong instead: the rows' fans crossing at the car's
  corners, and lumps wherever the mesh's corners didn't follow a bend (`carving.Body.bend`:
  strips by the share of the turn done, not by the net's rows).
- **A crease that reads as a line drawn on**: both its sides fell away alike, a groove. A fold
  is one-sided: nothing above the line, below it deep at once and running out over 20 cm, its
  depth (not its width) fading at the ends (`curves.fall`). The same function
  made the nose's scoops, the mouth's lip and the bumper's shelf.
- **Ragged dark blotches on a calm, upright panel**: the surface goes through the vertical
  there, so it mirrors the horizon, light on one side and dark on the other, and a degree of
  unevenness in the mesh moves the edge by centimetres. No mesh cures it cheaply: let the panel
  lean in by a few mm all the way up (the form's sections), so that the change
  falls on a fold.
- **Teeth that no change of the shape cures**: draw the mesh's edges over the place before
  moving anything; lines a hair apart and lines ending in nothing show at once.
- **A dark speck or a knot of slivers beside a corner of the car**: the net folds over itself
  there. Evening it out for long makes it worse where rows lie on two faces (the windscreen's
  foot). Look for cells of the net whose normal points against the shape's, before touching the
  mesh.
- **Lumps on a calm panel of the tail**: single corners strewn over it. Level lines across it at a
  few heights shade calmly for the same triangles.
- **A bonnet's lip with few points** (the sheet method): the light fans out from them like dents, seen
  only against the light. The rows over the bonnet start in points of the lip, with rows across
  just behind it; look at `--views over --how stripes`, near the nose.
- **Net points out of order** (the sheet method) where rows crowd together make ripples and
  folds: when stripes ripple, print the rows there and look for heights or places that go
  back and forth.
- **Thinning the mesh last.** Budget the triangles early: a corner on a piece's edge costs
  about six (both pieces, their insides, the shut line), a corner on the open surface four.
  So thin the lines first, the dark and hidden parts next, and the open painted surfaces
  last; compare stripes before and after. Slivers along an edge spoil the shading more than
  too few triangles do.
- **The outlines in the game forgotten**: a lower bonnet lets the game's dash through until
  `chassis.ron` follows. `measure` says so.
- **Stale pictures**: a render that fails or runs into a timeout leaves the old file. The
  tools print each picture they write; look only at those.
