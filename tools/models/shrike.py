"""The Shrike: a rear-engined 2+2 sports coupé, a flat six hung out behind the rear axle,
of the kind of the long-running German rear-engined coupé (proportions and silhouette,
the teardrop: a short, low front lid over the front trunk dipping between front wings
that stand up round the wheels, a short steep windscreen, the roof peaking over the
driver and held on over the rear seats, then falling in one smooth sweep, ever steeper,
over a long rear glass and the engine lid to a low ducktail edge and rounding down into
the bumper, no deck; a greenhouse pinched to the
rear over wide hips that stand up either side of the engine lid; two long doors, small
side windows), with a nose, tail, lamps and details of its own: slim angular head lamps
across the nose's corners under the front lid's edge, a low wide intake in the bumper,
slim tail lamps in the tail's corners with a dark louvred engine-air grille between them
on the engine lid's rear, a quarter window tapering to a point under the falling roof, an
air intake ahead of each rear wheel.

    tools/models/build.sh shrike [--render DIR [--add-ons] [--wide] [--views ...]]

Built as the Harlow is (see `harlow.py`): one loft of rings at stations from the nose's
tip to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, glass frames and shut lines cast or painted on as decals. The front lid
(the `Bonnet`) covers the trunk between the wings' tops, the trunk's floor (`Carpet`) and
the cowl's wall under it; the engine lid (the `Hatch`) runs from the rear glass's foot
over the engine and down the tail between the lamps to the bumper, the ducktail lip (the
`RearSpoiler`) on its rear edge. The side's half-width follows its own plan (`PLAN`): a
nose tapering to the front wings, a waist along the doors, the rear hips the widest. The
widebody pieces (as the Pipit's, `pipit.py`): the arches lofted again, standing further out
for the wide trims' wheels, `WideFender` in the fender's place, `RearFlare` a skin over the
shell's rear arch.

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `shrike()`): the base 3.6's wheels.
LENGTH = 4.52
HALF = 1.852 / 2
FRONT_OVERHANG = 1.00
WHEELBASE = 2.45
TRACK = (1.59, 1.56)
RADIUS = (0.3353, 0.3455)  # 235/40 R19, 305/30 R20
TIRE_WIDTH = (0.235, 0.305)
# The wide trims' track (the wide-track subframes) and wheels (255/35 R20, 325/30 R20),
# for the renders of the widebody pieces.
WIDE_TRACK = (1.61, 1.61)
WIDE_RADIUS = (0.3433, 0.3515)
WIDE_TIRE = (0.255, 0.325)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.04
WELL_CLEARANCE = (0.14, 0.03)  # inside the wheels: the front ones steer
FLOOR = 0.12
# The widebody arches: how far their lips stand out past the stock ones (front, rear),
# how far along from the axle they reach (ahead, behind) and how far the rear's skin
# stands off the shell.
WIDE_OUT = (0.034, 0.052)
WIDE_REACH = ((0.38, 0.6), (0.6, 0.5))
SKIN = 0.003

# The side's half-width (without the arches' lips): the nose tapering to the front wings,
# a waist along the doors, the rear hips bulging out the widest (over the rear tires'
# outer faces), the tail drawn in.
PLAN = car.Curve([
    (0.0, 0.66), (0.1, 0.745), (0.25, 0.815), (0.45, 0.862), (0.7, 0.893), (1.0, 0.905),
    (1.3, 0.893), (1.6, 0.872), (2.0, 0.858), (2.4, 0.86), (2.75, 0.876), (3.05, 0.905),
    (3.3, 0.925), (3.5, 0.93), (3.75, 0.922), (4.0, 0.9), (4.2, 0.868), (4.35, 0.83),
    (4.45, 0.795), (LENGTH, 0.75),
])
# The ends' corners curve back (forward at the tail): a rounded nose, a rounded tail.
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.30, 0.7
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.20, 0.5
# Over the rear wheels the hips stand out under the shoulders: (where, reach).
HIP = (AXLES[1] + 0.02, 0.95)
SHOULDER = (0.03, 0.07)

# Stations of the side view's corners.
BUMPER_TOP = 0.06  # the front bumper's top on the nose; the lamps' band behind it
NOSE_FACE = 0.12  # the face under the nose's tip, down to the chin, is the bumper's
LID = (0.20, 1.50)  # the front lid's front and rear edges
LAMP_END = 0.36  # the head lamps' outer tips round the corners (the shell's ahead)
SCREEN = (1.62, 2.30)  # windscreen: base, top (the roof's front)
REAR_GLASS = (3.00, 3.65)  # the roof's end, the glass's foot
TAIL_TOP = 4.38  # the engine lid's rear edge (the ducktail's place)
BUMPER_BACK = 4.492  # where the rear bumper's top meets the tail
DOOR = (1.62, 2.80)
ROOF_HALF = 0.565  # half the roof's width at the glass's top, narrowing to the rear
ROOF_PINCH = 0.09  # how much narrower it is at the rear glass's top
QUARTER_END = 3.38  # the side glass's pointed rear end
SAIL = 1.7  # how far the sails reach in over the rear glass's foot (places along the ring)

# The centreline's top: the bumper's nose, the lamps' band, the short front lid falling
# low between the wings, a short steep windscreen, the roof peaking over the driver and held
# on over the rear seats, then one sweep falling ever steeper (never flattening into a
# deck) over the long rear glass and the engine lid to the ducktail's edge, the tail
# rounding down into the bumper. The ends' tips are the bumpers'.
UP = car.Curve([
    (0.0, 0.45), (0.005, 0.49), (0.016, 0.525), (0.035, 0.555), (BUMPER_TOP, 0.58),
    (0.09, 0.603), (0.12, 0.622), (0.15, 0.638), (0.18, 0.651), (LID[0], 0.659),
    (0.28, 0.683), (0.4, 0.712), (0.6, 0.75), (0.8, 0.782), (1.0, 0.81), (1.2, 0.836),
    (1.4, 0.861), (LID[1], 0.874), (1.56, 0.893), (SCREEN[0], 0.912), (1.7, 0.958),
    (1.8, 1.014), (1.9, 1.068), (2.0, 1.12), (2.1, 1.168), (2.2, 1.21),
    (SCREEN[1], 1.248), (2.4, 1.272), (2.5, 1.286), (2.6, 1.29), (2.7, 1.288),
    (DOOR[1], 1.282), (2.9, 1.272), (REAR_GLASS[0], 1.257), (3.1, 1.237), (3.2, 1.212),
    (3.3, 1.183), (QUARTER_END, 1.157), (3.45, 1.133), (3.55, 1.096), (REAR_GLASS[1], 1.057),
    (3.75, 1.017), (3.85, 0.977), (3.95, 0.937), (4.05, 0.896), (4.15, 0.855), (4.25, 0.812),
    (4.32, 0.78), (TAIL_TOP, 0.75), (4.41, 0.732), (4.435, 0.713), (4.455, 0.694),
    (4.47, 0.676), (4.482, 0.657), (BUMPER_BACK, 0.635), (4.502, 0.60), (4.51, 0.57),
    (4.516, 0.535), (LENGTH, 0.50),
])
# The underside: the bumper's face leaning back under the nose's tip, the chin, the floor,
# the rear valance under the engine.
LOW = car.Curve([
    (0.0, 0.45), (0.004, 0.425), (0.012, 0.40), (0.025, 0.37), (0.045, 0.33),
    (0.07, 0.285), (0.095, 0.243), (NOSE_FACE, 0.21), (0.16, 0.192), (0.3, 0.178),
    (0.5, 0.165), (0.75, 0.14), (0.95, FLOOR), (3.25, FLOOR), (3.5, 0.16), (3.8, 0.20),
    (4.05, 0.24), (4.25, 0.29), (4.38, 0.33), (4.45, 0.37), (4.49, 0.40), (4.51, 0.43),
    (4.518, 0.46), (LENGTH, 0.50),
])
# The belt (the side glass's foot), rising to the rear glass's foot.
BELT = car.Curve([
    (SCREEN[0], 0.887), (2.0, 0.905), (2.5, 0.93), (3.0, 0.965), (3.3, 1.0),
    (REAR_GLASS[1], 1.06),
])
# The hips' tops behind the rear glass: standing over the engine lid either side of it,
# falling to the tail.
HIPLINE = car.Curve([
    (REAR_GLASS[1], 1.06), (3.8, 1.03), (4.0, 0.96), (4.2, 0.87), (4.35, 0.79),
    (4.45, 0.71), (LENGTH, 0.60),
])
# How far the front wings' tops stand over the front lid's edges, round the front wheels.
WING = 0.08
# The flank's line: from over the front wheel back along the doors, rising onto the hips;
# and the bumpers' top line along the side.
CREASE = car.Curve([(0.35, 0.62), (2.0, 0.65), (3.0, 0.70), (4.42, 0.70)])
BUMPER_LINE = car.Curve([(0.3, 0.49), (0.6, 0.51), (3.85, 0.56), (4.45, 0.60)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, side_y, outline, section = FRAME.P, FRAME.side_y, FRAME.outline, FRAME.section
clamp, lerp, strip = car.clamp, car.lerp, car.strip


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


def half_width(s):
    """The side's half-width at s (the plan, without the arches' lips)."""
    return PLAN(s)


def haunch(s):
    """1 over the rear wheel, falling to 0 along the door and towards the tail."""
    at, reach = HIP
    d = abs(s - at) / reach
    return (1 + math.cos(math.pi * d)) / 2 if d < 1 else 0.0


def shift(s, f):
    """How far a point `f` of the half-width out sits behind its station: the ends' corners
    curve back (forward at the tail)."""
    front = NOSE_ROUND * f * f * clamp(1 - s / NOSE_ROUND_LENGTH) ** 2
    rear = TAIL_ROUND * f * f * clamp(1 - (LENGTH - s) / TAIL_ROUND_LENGTH) ** 2
    return front - rear


def arch_at(s):
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        if abs(s - AXLES[axle]) < r:
            return axle, s - AXLES[axle], r
    return None


def flare(s):
    """The arches' lips stand out a little (the front's more: the rear's are the hips)."""
    out = 0.0
    for axle, most in ((0, 0.008), (1, 0.005)):
        d = abs(s - AXLES[axle]) / 0.5
        if d < 1:
            out = max(out, most * (1 + math.cos(math.pi * d)) / 2)
    return out


def wider(s, axle):
    """How far a widebody arch of `axle` stands out past the stock body at station s."""
    ahead, behind = WIDE_REACH[axle]
    d = (AXLES[axle] - s) / ahead if s < AXLES[axle] else (s - AXLES[axle]) / behind
    return WIDE_OUT[axle] * (1 + math.cos(math.pi * d)) / 2 if d < 1 else 0.0


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def hollow(s):
    """How deep the flank under the crease is, 1 along the doors, fading towards the ends."""
    return clamp((s - 0.9) / 0.5) * clamp((3.0 - s) / 0.5)


def side_top(s):
    """The lower body's top edge at the side: the front wings' tops, the belt along the
    greenhouse, the hips' tops over the engine lid."""
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        t = (s - SCREEN[0]) / (REAR_GLASS[1] - SCREEN[0])
        e0 = UP(SCREEN[0]) - 0.025 - BELT(SCREEN[0])
        e1 = 0.0
        return BELT(s) + lerp(e0, e1, t)
    if s > REAR_GLASS[1]:
        return max(UP(s) + (HIPLINE(s) - UP(s)) * fade(s), LOW(s))
    return max(UP(s) - (0.025 - wing(s)) * fade(s), LOW(s))


def wing(s):
    """How far the front wings' tops stand over the front lid's edges at s: up round the
    front wheel, falling away to the nose and to the cowl."""
    return WING * smooth((s - 0.2) / 0.6) * (1 - smooth((s - 1.2) / 0.38))


def lift(s):
    """How far the side's top stands over the deck's crown at its edge (the wings', the
    hips')."""
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        return 0.0
    return max(0.0, side_top(s) - (UP(s) - 0.025 * fade(s)))


# The deck's top points from its edge in, as parts of the half-width: the front lid's
# edges at DECK_F[1], the engine lid's at DECK_F[2].
DECK_F = (0.84, 0.77, 0.64, 0.50, 0.37, 0.25, 0.12, 0.0)


def deck_drop(f, s):
    """How far the deck's top is under the middle's at `f` of the half-width out at s: a
    crown, its edges rising onto the wings' and the hips' tops (the lids dip between
    them)."""
    return 0.035 * f**1.5 - lift(s) * smooth((f - 0.5) / 0.34)


def deck_top(w, s):
    """The lids' top points from the edge in: (across, drop under the middle), a little
    peaked in the middle, so the halves never merge into one face across it (an n-gon
    triangulated unevenly: the body no longer mirrored)."""
    return [(f * w, deck_drop(f, s)) for f in DECK_F]


def roof_top(s, rear=False):
    rw = ROOF_HALF - ROOF_PINCH * smooth((s - 2.4) / (REAR_GLASS[0] - 2.4))
    edge = 0.05 if rear else 0.035
    return [(rw, 0.075), (rw - edge, 0.042)] + [(f * rw, 0.032 * f**1.5) for f in (0.8, 0.65, 0.5, 0.35, 0.18, 0.0)]


def top_points(s, w):
    if s < SCREEN[0] or s > REAR_GLASS[1]:
        return deck_top(w, s)
    if s < SCREEN[1]:
        t = (s - SCREEN[0]) / (SCREEN[1] - SCREEN[0])
        a, b = deck_top(w, s), roof_top(SCREEN[1])
    elif s <= REAR_GLASS[0]:
        return roof_top(s)
    else:
        t = 1 - (s - REAR_GLASS[0]) / (REAR_GLASS[1] - REAR_GLASS[0])
        a, b = deck_top(w, s), roof_top(REAR_GLASS[0], rear=True)
    return [(lerp(p[0], q[0], t), lerp(p[1], q[1], t)) for p, q in zip(a, b)]


# Ring points (their places in a ring) and the bands between them (band k: points k, k+1).
WELL_TOP, ROCKER, BUMPER_POINT, CREASE_POINT, BELT_POINT, PILLAR = 4, 6, 8, 10, 13, 14
ROOF = PILLAR + 1  # the top's bands from here: glass, roof, the lids' tops
WIDE_POINTS = {5: 1.0, 6: 1.0, 7: 1.0, 8: 1.0, 9: 1.0, 10: 0.5}  # pushed out by `wider`


def ring(s, wide=None):
    """The right half's section at station s, (x, a, z) from the floor's middle round the
    side to the top's middle; with the widebody arch of axle `wide` standing out (its lip
    and the side up to the crease), if given."""
    w = half_width(s)
    lo, up, top = LOW(s), UP(s), side_top(s)
    f = flare(s)
    h = hollow(s)
    hs = haunch(s)
    # Behind the rear wheels the bumper's foot turns in under it (its corners round off).
    tuck = 0.05 * smooth((s - 3.95) / 0.5)
    arch = arch_at(s)
    crease = CREASE(s)
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        wi, z2, z3, a3 = wall, over, over, w + f - 0.008  # the lip rolled in
        lows = (z3 + 0.025, z3 + 0.031, z3 + 0.037)
    else:
        wi, z2, z3, a3 = 0.8 * w, lo, lo + 0.03 * fade(s), w - 0.035 - tuck + f
        lows = (max(0.26, z3 + 0.035), max(0.40, z3 + 0.06), max(BUMPER_LINE(s), z3 + 0.08))
    sides, prev = [], min(z3, top)
    for z in (z3,) + lows:
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6 = sides
    # Where the side is too low for the crease (the nose, the tail), the points above the
    # bumper's line spread out to the top rather than gathering under it.
    # (Over the arches the crease rides above the lip.)
    z8 = min(max(crease, z6 + 0.3 * (top - z6)), z6 + 0.65 * (top - z6))
    z7 = z8 - min(0.035, 0.4 * (z8 - z6))
    z9 = z8 + max(top - 0.07 - 0.05 * hs - z8, 0.45 * (top - z8))
    z10 = top - min(0.025 + 0.015 * hs, 0.25 * (top - z8))
    z11 = top
    shoulder = w - SHOULDER[1] + 0.012 * hs
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.03 - 0.6 * tuck + 0.7 * f, z4),
        (w - 0.006 - 0.2 * tuck + 0.8 * f, z5), (w - 0.006 * h + 0.6 * f, z6), (w - 0.012 * h + 0.4 * f, z7),
        (w + 0.3 * f, z8), (w - SHOULDER[0] * (1 - hs), z9), (shoulder, z10), (shoulder - 0.03 - 0.025 * hs, z11),
    ]
    if wide is not None:
        out = wider(s, wide)
        for i, part in WIDE_POINTS.items():
            points[i] = (points[i][0] + out * part, points[i][1])
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z11, up) - 0.04)))
    return [(s + shift(s, min(a, w) / w), a, z) for a, z in points]


def stations():
    xs = [0, 0.005, 0.016, 0.035, BUMPER_TOP, 0.09, NOSE_FACE, 0.15, 0.18, LID[0], 0.27]
    xs += [LAMP_END, 0.45, 0.6, 0.8, 1.0, 1.2, 1.4, LID[1], 1.56, DOOR[0]]
    xs += [lerp(*SCREEN, i / 6) for i in range(7)]
    xs += [2.45, 2.6, DOOR[1]]
    xs += [lerp(*REAR_GLASS, i / 6) for i in range(7)]
    xs += [QUARTER_END, 3.75, 3.95, 4.15, TAIL_TOP, 4.41, 4.435, 4.455, 4.47]
    xs += [4.482, BUMPER_BACK, 4.502, 4.51, 4.516, LENGTH]
    # Round the arches, but not crowding the stations above; their edges in pairs, one
    # just outside, one just in.
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        arch = [AXLES[axle] - (r - 1e-4) + 2 * (r - 1e-4) * i / 9 for i in range(10)]
        xs += [x for x in arch[1:-1] if min(abs(x - y) for y in xs) > 0.03]
        xs += [arch[0], arch[-1], AXLES[axle] - r - 1e-3, AXLES[axle] + r + 1e-3]
    return sorted(set(round(x, 5) for x in xs))


ARCH_ENDS = (AXLES[0] + RADIUS[0] + ARCH_CLEARANCE, AXLES[1] + RADIUS[1] + ARCH_CLEARANCE)
ARCH_STARTS = (AXLES[0] - RADIUS[0] - ARCH_CLEARANCE, AXLES[1] - RADIUS[1] - ARCH_CLEARANCE)


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    cabin = SCREEN[0] - 0.04 < xm < REAR_GLASS[1] + 0.02
    if xm < NOSE_FACE and k <= 4:
        return "FrontBumper", "Paint", "Inside"  # the face under the nose's tip
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k in (3, 4):
        return "Shell", "Dark", None  # the wells
    inside = "Trim" if cabin else "Inside"
    door = "Door.R" if DOOR[0] <= xm < DOOR[1] else None
    if k == BELT_POINT and SCREEN[0] <= xm < QUARTER_END:  # the side glass
        return (door or "Shell"), "Glass", None
    if k >= ROOF and SCREEN[0] <= xm < SCREEN[1]:
        return "Shell", "Glass", None
    if k >= ROOF and REAR_GLASS[0] <= xm < REAR_GLASS[1]:
        return "Shell", "Glass", None
    if k >= ROOF and SCREEN[1] <= xm < REAR_GLASS[0]:
        return "Shell", "Paint", "Headliner"
    if xm < BUMPER_TOP or (xm < ARCH_STARTS[0] and k < BUMPER_POINT):
        return "FrontBumper", "Paint", "Inside"
    if xm > BUMPER_BACK or (xm > ARCH_ENDS[1] and k < BUMPER_POINT):
        return "RearBumper", "Paint", "Inside"
    if xm < LID[0] or (xm < LAMP_END and k <= PILLAR):
        return "Shell", "Paint", "Inside"  # the lamps' band and corners
    if k >= ROOF and xm < LID[1]:
        return "Bonnet", "Paint", "Inside"
    if k >= ROOF + 1 and xm >= REAR_GLASS[1]:
        return "Hatch", "Paint", "Inside"
    if door and ROCKER <= k <= BELT_POINT:
        return door, "Paint", "Trim"
    if xm < DOOR[0] and 5 <= k <= PILLAR:
        return "Fender.R", "Paint", inside
    return "Shell", "Paint", inside


# The front trunk's floor (under the lid, over the tank) and the bulkhead between the
# rear seats and the engine.
TRUNK = (0.28, 1.47, 0.25, 0.53)  # from, to, height, half-width
BULKHEAD = 3.38


def body(pieces):
    xs = stations()
    car.loft(pieces, [[P(*p) for p in ring(s)] for s in xs], xs, classify)
    shell = pieces.whole("Shell")
    x0, x1, z, half = TRUNK
    floor = [P(x, a, 0)[:2] for x, a in ((x0, -half), (x0, half), (x1, half), (x1, -half))]
    shell.slab(floor, z - 0.012, z, "Carpet", "Dark")
    # The trunk's rear wall (the cowl's), and a dashboard under the windscreen.
    fw = LID[1] + 0.03
    wall = [P(fw, 0, z), P(fw, 0.72, z), P(fw, 0.72, 0.82), P(fw, 0, 0.82)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.78, 0.40, 0.83), (0.28, 0.28, 0.1), "Trim")
    # The bulkhead behind the rear seats, its bay side the engine's.
    wall = [P(BULKHEAD, 0, FLOOR), P(BULKHEAD, 0.60, FLOOR), P(BULKHEAD, 0.60, 0.95), P(BULKHEAD, 0, 0.95)]
    pieces.face("Shell", wall, (0, 1, 0), "Trim", "Inside")


def wide(pieces):
    """The widebody pieces: the arches lofted again, standing out (`wider`). The front one
    is the fender's faces so, with the strip from the well's edge out to its lip; the
    rear one a skin of the arch's faces from the lip up past the crease, a little off the
    shell (and the rear bumper's end) all round."""
    for axle, name in ((0, "WideFender.R"), (1, "RearFlare.R")):
        ahead, behind = WIDE_REACH[axle]
        xs = [x for x in stations() if AXLES[axle] - ahead - 0.02 < x < AXLES[axle] + behind + 0.02] if axle else stations()
        stock = [ring(s) for s in xs]
        out = [ring(s, axle) for s in xs]
        for i in range(len(xs) - 1):
            xm = (xs[i] + xs[i + 1]) / 2
            a, b = out[i], out[i + 1]
            for k in range(len(a) - 1):
                piece, tone, inside = classify(k, xm)
                if axle == 0 and piece != "Fender.R":
                    continue
                if axle == 1 and not (5 <= k <= 10 and tone == "Paint"):
                    continue
                skin = SKIN if axle else 0.0
                quad = [P(p[0], p[1] + skin, p[2]) for p in (a[k], a[k + 1], b[k + 1], b[k])]
                if car.normal(quad).length < 1e-9:
                    continue
                pieces.mesh(name).both(quad, tone, None if axle else inside)
            # Under the lip: from the stock arch's edge out to the wide one's.
            if arch_at(xm) and arch_at(xm)[0] == axle:
                lip = [stock[i][5], stock[i + 1][5], b[5], a[5]]
                lip = [P(*p) for p in lip]
                if car.normal(lip).length > 1e-9:
                    pieces.face(name, lip, (0, 0, -1), "Dark")


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP

WRAP = car.Wrap(P, lambda: (stations(), [ring(s) for s in stations()]))
surface, on_body = WRAP.surface, WRAP.paint


def u_at(s, z):
    """The place along the ring (on the side, from the arch's lip to the belt) at height z
    at station s."""
    r = ring(s)
    for k in range(5, 13):
        z0, z1 = r[k][2], r[k + 1][2]
        if z0 <= z <= z1 and z1 > z0:
            return k + (z - z0) / (z1 - z0)
    return 5.0 if z < r[5][2] else 13.0


def u_across(s, a):
    """The place along the ring over the top (from the side's top in) at `a` across at
    station s."""
    r = ring(s)
    for k in range(BELT_POINT, len(r) - 1):
        a0, a1 = r[k][1], r[k + 1][1]
        if a1 <= a <= a0 and a0 > a1:
            return k + (a0 - a) / (a0 - a1)
    return float(len(r) - 1) if a < r[-1][1] else float(BELT_POINT)


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # Side glass: one frameless window in the door, a small fixed quarter light behind it
    # tapering to a point at the belt over the rear wheel, its top following the falling
    # roof down (paint over the band's glass above it), a dark rim round both.
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731
    c_top, c_foot = 2.86, QUARTER_END - 0.01

    def raked(x):
        if x <= c_top:
            return top(x)
        t = (x - c_top) / (c_foot - c_top)
        return min(top(x), lerp(top(c_top), belt(c_foot), t**1.25))

    rim = 0.016
    paint("Shell", outline(max(c_top, DOOR[1]), QUARTER_END, raked, top, 10), SIDE, "Paint", 0.003, 0.1)
    for piece, x0, x1 in (("Door.R", SCREEN[0] + 0.01, DOOR[1]), ("Shell", DOOR[1], c_foot)):
        paint(piece, outline(x0, x1, belt, lambda x: belt(x) + rim), SIDE, "Dark", 0.005, 0.1)
    paint("Door.R", outline(SCREEN[0] + 0.01, DOOR[1], lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    paint("Shell", outline(DOOR[1], c_top, lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    rake = [(side_y(x), raked(x)) for x in [lerp(c_top, c_foot, i / 6) for i in range(7)]]
    paint("Shell", strip(rake, 2 * rim), SIDE, "Dark", 0.005, 0.1)
    # The door's rear edge through the glass: a slim dark post.
    paint("Shell", outline(DOOR[1], DOOR[1] + 0.035, belt, top, 2), SIDE, "Dark", 0.005, 0.1)

    # The rear glass between broad sails: the C pillars' paint over its sides, narrowing
    # it towards its foot, in a dark rim.
    g0, g = REAR_GLASS[0], REAR_GLASS[1] - REAR_GLASS[0]
    sail = [(g0 + 0.02, ROOF), (REAR_GLASS[1], ROOF), (REAR_GLASS[1], ROOF + SAIL), (g0 + 0.6 * g, ROOF + 0.75 * SAIL), (g0 + 0.33 * g, ROOF + 0.45 * SAIL), (g0 + 0.15 * g, ROOF + 0.7)]
    on_body(pieces.mesh("Shell"), sail, "Paint", 0.003, (0.04, 0.25))
    rim_ = [(REAR_GLASS[1] - 0.006, ROOF + SAIL), (g0 + 0.6 * g, ROOF + 0.75 * SAIL), (g0 + 0.33 * g, ROOF + 0.45 * SAIL), (g0 + 0.15 * g, ROOF + 0.7), (g0 + 0.02, ROOF)]
    rim_ = rim_ + [(x - 0.02, u + 0.12) for x, u in reversed(rim_)]
    on_body(pieces.mesh("Shell"), rim_, "Dark", 0.0045, (0.04, 0.25))
    foot = [(REAR_GLASS[1] - 0.022, ROOF + SAIL - 0.1), (REAR_GLASS[1] - 0.004, ROOF + SAIL - 0.1), (REAR_GLASS[1] - 0.004, ROOF + 7), (REAR_GLASS[1] - 0.022, ROOF + 7)]
    on_body(pieces.mesh("Shell"), foot, "Dark", 0.0045, (0.04, 0.5))

    # The head lamps: slim angular blades across the nose's corners under the front lid's
    # edge, their inner ends cut on a slant, their outer ends wrapping round onto the
    # wings to a point (painted on the loft's faces): a dark housing, the lens, a lit
    # strip along its top edge. Given as (station, across) on the top and (station,
    # height) on the side.
    shell = pieces.mesh("Shell")

    def across(points):
        return [(s, u_across(s, a)) for s, a in points]

    def lamp(d):
        return across([
            (0.105 + d, 0.36 + 4 * d), (0.075 + d, 0.45), (0.072 + d, 0.58), (0.09 + d, 0.66 - d),
            (0.135, 0.71 - 2 * d), (0.19 - d, 0.70 - 2 * d), (0.175 - d, 0.60), (0.16 - d, 0.48),
            (0.152 - d, 0.42 + 4 * d),
        ])

    on_body(shell, lamp(0.0), "Dark", 0.003, (0.04, 1.0))
    on_body(shell, lamp(0.007), "Glass", 0.0045, (0.04, 1.0))
    # A lit strip along the lens's front edge, a lit block in its middle.
    drl = across([(0.106, 0.40), (0.088, 0.46), (0.085, 0.58), (0.101, 0.655), (0.113, 0.655), (0.098, 0.58), (0.101, 0.46), (0.118, 0.415)])
    on_body(shell, drl, "Lamp", 0.006, (0.04, 1.0))
    main = across([(0.118, 0.49), (0.114, 0.60), (0.152, 0.60), (0.156, 0.49)])
    on_body(shell, main, "Lamp", 0.006, (0.04, 1.0))

    # The bumper: a low, wide intake across its face, wider at its foot, its corners cut,
    # three dark bars across it; the number plate's recess above it; a slim upright
    # intake at each corner.
    intake = [(0.0, 0.385), (-0.50, 0.385), (-0.56, 0.36), (-0.62, 0.27), (-0.60, 0.245), (0.0, 0.245)]
    paint("FrontBumper", intake, FRONT, "Dark", 0.004, 0.05)
    for z in (0.285, 0.325, 0.355):
        half = 0.50 + (0.385 - z) / (0.385 - 0.27) * 0.11
        paint("FrontBumper", strip([(0.0, z), (-half, z)], 0.008), FRONT, "Trim", 0.0065, 0.1)
    plate = [(0.0, 0.398), (-0.24, 0.398), (-0.245, 0.403), (-0.245, 0.462), (-0.24, 0.467), (0.0, 0.467)]
    paint("FrontBumper", plate, FRONT, "Inside", 0.006, 0.08)
    duct = [(-0.635, 0.30), (-0.665, 0.30), (-0.69, 0.33), (-0.685, 0.44), (-0.655, 0.46), (-0.64, 0.42)]
    paint("FrontBumper", duct, FRONT, "Dark", 0.003, 0.04)

    # The tail: slim angular lamps in the corners of the tail panel (on the shell beside
    # the engine lid), wrapping a little round onto the hips; between them the engine
    # lid's dark louvred grille; the plate on the bumper, reflectors at its corners, a
    # dark valance along its foot.
    e = ring(4.465)[ROOF + 1][1]  # the engine lid's edge on the tail

    def tail(polygon, tone, lift):
        for piece, keep in (("Hatch", False), ("Shell", True)):
            part = car._clip(polygon, 0, e, keep)
            if len(part) >= 3:
                paint(piece, part, REAR, tone, lift, 0.02)

    dz = -0.14
    lamp = [(0.40, 0.872), (0.43, 0.908), (0.64, 0.914), (0.688, 0.899), (0.683, 0.866), (0.62, 0.85), (0.44, 0.85)]
    tail([(a, z + dz) for a, z in lamp], "Dark", 0.003)
    lens = [(0.412, 0.873), (0.436, 0.901), (0.638, 0.907), (0.679, 0.895), (0.675, 0.871), (0.618, 0.857), (0.446, 0.857)]
    tail([(a, z + dz) for a, z in lens], "TailLamp", 0.005)
    tail([(0.45, 0.8585 + dz), (0.53, 0.8585 + dz), (0.53, 0.872 + dz), (0.45, 0.872 + dz)], "Lamp", 0.006)
    grille = [(0.0, 0.68), (0.33, 0.68), (0.355, 0.695), (0.355, 0.77), (0.33, 0.788), (0.0, 0.788)]
    paint("Hatch", grille, REAR, "Dark", 0.003, 0.03)
    for z in (0.694, 0.713, 0.732, 0.751, 0.77):
        paint("Hatch", strip([(0.0, z), (0.345, z)], 0.007), REAR, "Trim", 0.005, 0.05)
    plate = [(0.0, 0.52), (0.25, 0.52), (0.255, 0.525), (0.255, 0.62), (0.25, 0.625), (0.0, 0.625)]
    paint("RearBumper", plate, REAR, "Inside", 0.0045, 0.08)
    paint("RearBumper", [(0.58, 0.55), (0.70, 0.55), (0.70, 0.57), (0.58, 0.57)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.42), (0.58, 0.42), (0.64, 0.48), (0.0, 0.48)], REAR, "Dark", 0.003, 0.08)

    # An intake ahead of each rear wheel, on the hip under the quarter window: a slim dark
    # slot, its ends raked back, its top following the crease's rise.
    x0, x1 = DOOR[1] + 0.05, ARCH_STARTS[1] - 0.01
    z0, z1 = CREASE(x0) + 0.045, CREASE(x1) + 0.06
    slot = [(side_y(x0 + 0.04), z0), (side_y(x1), z1), (side_y(x1 - 0.035), z1 - 0.05), (side_y(x0), z0 - 0.04)]
    paint("Shell", slot, SIDE, "Dark", 0.003, 0.04)
    # Door handles: dark pulls under the belt near the door's rear edge.
    x1 = DOOR[1] - 0.07
    x0 = x1 - 0.15
    zh = BELT(x0) - 0.07
    handle = [(side_y(x1), zh - 0.011), (side_y(x0), zh - 0.011), (side_y(x0 - 0.005), zh), (side_y(x0), zh + 0.011), (side_y(x1), zh + 0.011)]
    paint("Door.R", handle, SIDE, "Dark", 0.003, 0.1)
    # The cowl's dark grille at the windscreen's foot.
    cowl = [(0.0, side_y(LID[1] + 0.008)), (0.68, side_y(LID[1] + 0.008)), (0.66, side_y(SCREEN[0] + 0.01)), (0.0, side_y(SCREEN[0] + 0.01))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)

    # Shut lines: the door's edges, the bumpers' tops along the sides, the lids' edges.
    line = 0.007
    for x in DOOR:
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), BUMPER_LINE(x)) for x in (LAMP_END + 0.03, 0.45, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), BUMPER_LINE(x)) for x in (ARCH_ENDS[1] - 0.01, 4.1, 4.3)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(LID[0] + 0.01, LID[1], i / 14) for i in range(15)]
    edge = [(ring(x)[ROOF][1], side_y(ring(x)[ROOF][0])) for x in xs]
    paint("Bonnet", strip([(0.0, edge[0][1])] + edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.04)
    xs = [lerp(REAR_GLASS[1] + 0.01, TAIL_TOP, i / 8) for i in range(9)]
    edge = [(ring(x)[ROOF + 1][1], side_y(ring(x)[ROOF + 1][0])) for x in xs]
    paint("Hatch", strip([(0.0, edge[0][1])] + edge, line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(TAIL_TOP, BUMPER_BACK, i / 6) for i in range(7)]
    side = [(p[1], p[2]) for p in (ring(x)[ROOF + 1] for x in xs)]
    paint("Hatch", strip(side + [(0.0, side[-1][1])], line), REAR, "Dark", 0.002, 0.03)


def mirror(pieces):
    """The door mirror: a slim pod on a dark arm from the door's front corner, its glass
    facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = DOOR[0] + 0.20, side_top(DOOR[0] + 0.15) + 0.07
    base = ring(DOOR[0] + 0.15)[BELT_POINT][1]

    def pod(s):
        hl, hh = 0.06 * (1 - 0.2 * s), 0.04 * (1 - 0.15 * s)
        return [(0.8 * hl, -hh), (-0.6 * hl, -hh), (-hl, -0.3 * hh), (-0.8 * hl, 0.6 * hh), (-0.3 * hl, hh), (0.8 * hl, hh)]

    arm = [(0.06, -0.075), (-0.04, -0.075), (-0.02, -0.05), (0.05, -0.05)]
    mesh.solid([section(x - 0.02, base - 0.012, z, arm), section(x - 0.01, base + 0.06, z + 0.02, arm)], "Dark")
    rings = [section(x, base + 0.04 + 0.13 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.75, dz * 0.7) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.18, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.05, base + 0.16
    back = x + 0.8 * 0.06 * 0.8 + 0.003
    glass = [P(back, a0, z - 0.032), P(back, a1, z - 0.028), P(back, a1, z + 0.028), P(back, a0, z + 0.032)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the chin standing out round the nose to the arches,
    # dark underneath.
    z0 = LOW(NOSE_FACE + 0.02) - 0.01
    x_front = 0.08
    plan = [(x_front + shift(x_front, f) - 0.05, f * (half_width(x_front) - 0.02)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) - 0.01) for s in (0.25, 0.4, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.5) - 0.08), (0.26, half_width(0.26) - 0.12), (0.18, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    # Side skirts: a sill extension between the arches, flat underneath, its face sloping
    # out to a sharp lower edge.
    profile = [(-0.04, 0.10), (0.018, 0.10), (0.022, 0.115), (0.0, 0.19), (-0.012, 0.22)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, half_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # The ducktail: a lip along the engine lid's rear edge, rising to the back, following
    # its crown, as wide as the lid.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = 4.20, TAIL_TOP
    edge = DECK_F[2] * half_width(x1)
    rings = []
    for f in [-1, -0.8, -0.5, -0.2, 0, 0.2, 0.5, 0.8, 1]:
        a = f * edge
        on = lambda x: UP(x) - deck_drop(abs(a) / half_width(x), x)  # noqa: E731
        lip = [(x1 - x0, -0.006), (0.0, -0.004), (0.0, 0.004), (x1 - x0 + 0.015, 0.055)]
        rings.append([P(x0 + dx, a, on(min(x0 + dx, x1)) + dz) for dx, dz in lip])
    mesh.solid(rings, "Paint")
    # The wing: a big aerofoil on two stands from the engine lid, with end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = 4.12, UP(4.12)
    span = 0.88 * half_width(x0)
    chord, lift = 0.30, 0.24
    foil = [(chord, 0.022), (chord * 0.5, -0.008), (0.0, 0.0), (0.03, 0.026), (chord * 0.5, 0.032)]
    rings = [section(x0 - 0.10, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.38
        stand = [(0.10, 0.0), (-0.02, 0.0), (-0.02, lift * 0.4), (0.04, lift + 0.01), (0.14, lift + 0.01), (0.08, lift * 0.4)]
        mesh.solid([section(x0 - 0.06, a - 0.007, zt - 0.01, stand), section(x0 - 0.06, a + 0.007, zt - 0.01, stand)], "Dark")
        plate = [(chord + 0.04, -0.06), (-0.02, -0.06), (-0.02, 0.08), (chord + 0.04, 0.08)]
        mesh.solid([section(x0 - 0.10, side * span - 0.004, zt + lift, plate), section(x0 - 0.10, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with four dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.05, LENGTH - 0.015
    half = half_width(x1) - 0.14
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.03) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.08), (0.05, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        mesh.solid([section(x0, a - 0.004, z0, strake), section(x0, a + 0.004, z0, strake)], "Dark")


def build(wide_wheels=False):
    car.reset()
    pieces = car.Pieces()
    body(pieces)
    decals(pieces)
    wide(pieces)
    mirror(pieces)
    add_ons(pieces)
    pieces.objects()
    if wide_wheels:
        car.preview_wheels(WHEELBASE, WIDE_TRACK, WIDE_RADIUS, WIDE_TIRE)
    else:
        car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build(args["wide"])
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], wide=args["wide"], smooth=args["smooth"])
