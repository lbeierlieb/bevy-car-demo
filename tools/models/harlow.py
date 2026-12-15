"""The Harlow: a modern front-engine, rear-drive 2+2 fastback coupé, shaped like the
sixth-generation American pony car of 2015-23 (proportions and silhouette: a long bonnet
with a raised middle, a shark nose leaning forward over a low, wide grille, the cabin set
well back, a fastback roof running into a short boot lid with a lip, strong haunches over
the rear wheels, two long doors), with a nose, tail, lamps and grille of its own.

    tools/models/build.sh harlow [--render DIR [--add-ons] [--views ...]]

Built as the Aldine is (see `aldine.py`): one loft of rings at stations from the nose's
tip to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, glass frames and shut lines cast or painted on as decals. A fastback:
the rear glass is the shell's, wide sail panels beside it run down to the deck; the boot
lid (the `Hatch`) runs from the glass's foot over the short boot and down the tail panel
to the bumper. The shark nose: the nose's tip is high (the bonnet's leading edge), the
grille's face leans back under its lip (the underside's profile): the shell's at the top
with the head lamps (painted round the corners onto the wings), the bumper's below.

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `harlow()`): the factory's V8 wheels.
LENGTH = 4.78
HALF = 1.92 / 2
FRONT_OVERHANG = 0.94
WHEELBASE = 2.72
TRACK = (1.58, 1.65)
RADIUS = (0.3433, 0.3513)  # 255/40 R19, 275/40 R19
TIRE_WIDTH = (0.255, 0.275)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.045
WELL_CLEARANCE = (0.15, 0.03)  # inside the wheels: the front ones steer
FLOOR = 0.14

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`): a blunt, wide nose, a squarer tail. The doors sit
# in from the front wings and much further from the haunches (a waist), so the haunches
# are the widest of the car.
NOSE, NOSE_TAPER = 0.86, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.86, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.18, 0.6
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.14, 0.42
# Each axle's bulge out of the waist: (most, where, reach).
BULGES = ((0.035, AXLES[0], 0.8), (0.051, AXLES[1] - 0.05, 0.95))
WAIST = 0.06
# How far the side's upper points (over the crease, under the belt) sit in from the side
# along the doors; over the rear wheels they stand out (`haunch`): the shoulders.
SHOULDER = (0.03, 0.06)

# Stations of the side view's corners.
BONNET = (0.0, 1.84)  # its front edge is the nose's tip, overhanging the face
FACE_SPLIT = 0.13  # the face's upper part (the lip's underside, the lamps) is the shell's
NOSE_FACE = 0.25  # the face below it, down to the chin, is the bumper's
LAMP_END = 0.44  # the head lamps' rear tips: the shell's under the bonnet's edge, the wings behind
SCREEN = (1.90, 2.72)  # windscreen: base, top (the roof's front)
REAR_GLASS = (3.40, 4.20)  # the roof's end, the glass's foot
TAIL_TOP = 4.70  # the boot lid's rear edge (the lip)
BUMPER_BACK = 4.758  # where the rear bumper's top meets the tail panel
DOOR = (1.88, 3.10)
ROOF_HALF = 0.56  # half the roof's width at the glass's top
QUARTER_END = 3.62  # the side glass's pointed rear end
SAIL = 2.2  # how far the sails reach in over the rear glass's foot (places along the ring)

# The centreline's top: the nose's leading edge, bonnet, windscreen, roof, rear glass,
# boot lid, tail panel, bumper. The ends' tips are the nose's top and the bumper's foot.
UP = car.Curve([
    (0.0, 0.675), (0.006, 0.70), (0.02, 0.718), (0.05, 0.736), (0.10, 0.752),
    (0.15, 0.766), (0.25, 0.79), (0.45, 0.824), (0.7, 0.858), (1.0, 0.89),
    (1.3, 0.917), (1.6, 0.938), (BONNET[1], 0.952), (SCREEN[0], 0.958),
    (2.0, 1.006), (2.1, 1.055), (2.2, 1.103), (2.3, 1.15), (2.4, 1.195), (2.5, 1.238),
    (2.6, 1.282), (SCREEN[1], 1.33), (2.85, 1.362), (3.0, 1.378), (3.15, 1.376),
    (3.28, 1.362), (REAR_GLASS[0], 1.34), (3.5, 1.312), (3.6, 1.278), (3.7, 1.24),
    (3.8, 1.2), (3.9, 1.16), (4.0, 1.12), (4.1, 1.083), (REAR_GLASS[1], 1.058),
    (4.3, 1.046), (4.42, 1.041), (4.55, 1.042), (4.63, 1.048), (4.675, 1.057),
    (TAIL_TOP, 1.06), (4.708, 1.04), (4.716, 1.0), (4.726, 0.94), (4.737, 0.88),
    (4.748, 0.82), (BUMPER_BACK, 0.76), (4.766, 0.70), (4.773, 0.63), (4.778, 0.565),
    (LENGTH, 0.50),
])
# The underside: the grille's face leaning back under the nose's top, the chin, the floor,
# the rear valance.
LOW = car.Curve([
    (0.0, 0.675), (0.004, 0.658), (0.015, 0.645), (0.035, 0.636), (0.06, 0.60),
    (0.10, 0.53), (0.14, 0.455), (0.18, 0.375), (0.22, 0.295), (NOSE_FACE, 0.24),
    (0.29, 0.208), (0.4, 0.19), (0.6, 0.172), (0.85, 0.153), (1.05, FLOOR), (3.35, FLOOR),
    (3.6, 0.19), (3.9, 0.25), (4.1, 0.30), (4.25, 0.355), (4.45, 0.395), (4.6, 0.42),
    (4.7, 0.44), (4.74, 0.455), (4.765, 0.47), (4.776, 0.485), (LENGTH, 0.50),
])
# The belt (the side glass's foot), rising to the rear and meeting the boot lid.
BELT = car.Curve([
    (SCREEN[0], 0.945), (2.5, 0.962), (3.0, 0.98), (3.5, 1.0), (REAR_GLASS[1], 1.033),
])
# The flank's line: from over the front wheel back along the doors, rising into the
# haunch; and the bumpers' top line along the side.
CREASE = car.Curve([(0.45, 0.72), (2.0, 0.745), (3.2, 0.80), (4.70, 0.86)])
BUMPER_LINE = car.Curve([(0.5, 0.55), (4.1, 0.62), (4.7, 0.66)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, side_y, outline, section = FRAME.P, FRAME.side_y, FRAME.outline, FRAME.section
clamp, lerp, strip = car.clamp, car.lerp, car.strip


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


def half_width(s):
    ease = lambda t: math.sin(clamp(t) * math.pi / 2)  # noqa: E731
    nose = NOSE + (1 - NOSE) * ease(s / NOSE_TAPER)
    tail = TAIL + (1 - TAIL) * ease((LENGTH - s) / TAIL_TAPER)
    return HALF * min(nose, tail)


def bulge(s):
    """How far the wings and haunches stand out of the waist at s (the rear's the most)."""
    out = 0.0
    for most, at, reach in BULGES:
        d = abs(s - at) / reach
        if d < 1:
            out = max(out, most * (1 + math.cos(math.pi * d)) / 2)
    return out


def haunch(s):
    """1 over the rear wheel, falling to 0 along the door and towards the tail."""
    most, at, reach = BULGES[1]
    d = abs(s - at) / reach
    return (1 + math.cos(math.pi * d)) / 2 if d < 1 else 0.0


def body_width(s):
    """The side's half-width: `half_width` less the waist, the haunches filling it."""
    return half_width(s) - WAIST + bulge(s)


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
    """The arches' lips stand out a little."""
    out = 0.0
    for axle in (0, 1):
        d = abs(s - AXLES[axle]) / 0.5
        if d < 1:
            out = max(out, 0.01 * (1 + math.cos(math.pi * d)) / 2)
    return out


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def hollow(s):
    """How deep the flank under the crease is, 1 along the doors, fading towards the ends."""
    return clamp((s - 0.6) / 0.5) * clamp((4.2 - s) / 0.6)


def side_top(s):
    """The lower body's top edge at the side: the bonnet's and boot's edges, the belt along
    the greenhouse."""
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        t = (s - SCREEN[0]) / (REAR_GLASS[1] - SCREEN[0])
        e0 = UP(SCREEN[0]) - 0.025 - BELT(SCREEN[0])
        e1 = UP(REAR_GLASS[1]) - 0.025 - BELT(REAR_GLASS[1])
        return BELT(s) + lerp(e0, e1, t)
    return max(UP(s) - 0.025 * fade(s), LOW(s))


def dome(s):
    """How far the bonnet's raised middle stands over its sides at s."""
    return 0.03 * smooth((s - 0.12) / 0.35) * (1 - smooth((s - 1.55) / 0.27))


# The deck's top points from its edge in, as parts of the half-width; the raised middle's
# flanks between DOME_F[0] and DOME_F[1].
DECK_F = (0.86, 0.80, 0.68, 0.55, 0.42, 0.33, 0.16, 0.0)
DOME_F = (0.40, 0.31)


def deck_top(w, s):
    """The bonnet's (and boot's) top points from its edge in: (across, drop under the
    middle). The bonnet's middle stands up over its sides (`dome`)."""
    d = dome(s)
    out = []
    for f in DECK_F:
        rise = smooth((DOME_F[0] - f) / (DOME_F[0] - DOME_F[1]))
        # A little peaked in the middle, so the halves never merge into one face across
        # it (an n-gon triangulated unevenly: the body no longer mirrored).
        out.append((f * w, 0.03 * f**1.5 + d * (1 - rise)))
    return out


def roof_top(s, rear=False):
    rw = ROOF_HALF - 0.04 * clamp((s - 3.0) / 0.4)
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
ROOF = PILLAR + 1  # the top's bands from here: glass, roof, bonnet's and boot's tops


def ring(s):
    """The right half's section at station s, (x, a, z) from the floor's middle round the
    side to the top's middle."""
    w = body_width(s)
    lo, up, top = LOW(s), UP(s), side_top(s)
    f = flare(s)
    h = hollow(s)
    hs = haunch(s)
    # Behind the rear wheels the bumper's foot turns in under it (its corners round off).
    tuck = 0.05 * smooth((s - 4.1) / 0.45)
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
        lows = (max(0.28, z3 + 0.035), max(0.44, z3 + 0.06), max(BUMPER_LINE(s), z3 + 0.08))
    sides, prev = [], min(z3, top)
    for z in (z3,) + lows:
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6 = sides
    # Where the side is too low for the crease (the nose, the tail), the points above the
    # bumper's line spread out to the top rather than gathering under it.
    z8 = min(crease, z6 + 0.65 * (top - z6))
    z7 = z8 - min(0.035, 0.4 * (z8 - z6))
    z9 = z8 + max(top - 0.06 - 0.05 * hs - z8, 0.45 * (top - z8))
    z10 = top - min(0.02 + 0.01 * hs, 0.25 * (top - z8))
    z11 = top
    shoulder = w - SHOULDER[1] + 0.01 * hs
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.03 - 0.6 * tuck + 0.7 * f, z4),
        (w - 0.006 - 0.2 * tuck + 0.8 * f, z5), (w - 0.014 * h + 0.6 * f, z6), (w - 0.03 * h + 0.4 * f, z7),
        (w + 0.3 * f, z8), (w - SHOULDER[0] * (1 - hs), z9), (shoulder, z10), (shoulder - 0.03 - 0.03 * hs, z11),
    ]
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z11, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


def stations():
    xs = [0, 0.006, 0.02, 0.035, 0.06, 0.085, FACE_SPLIT, 0.15, 0.2, NOSE_FACE, 0.31]
    xs += [0.38, LAMP_END, 0.55, 0.75, 1.0, 1.25, 1.5, BONNET[1], DOOR[0]]
    xs += [lerp(*SCREEN, i / 7) for i in range(8)]
    xs += [2.85, 3.0, DOOR[1], 3.2]
    xs += [lerp(*REAR_GLASS, i / 7) for i in range(8)]
    xs += [QUARTER_END, 4.3, 4.42, 4.55, 4.63, 4.675, TAIL_TOP, 4.708, 4.716, 4.726, 4.737]
    xs += [4.748, BUMPER_BACK, 4.766, 4.773, 4.778, LENGTH]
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
    if xm < FACE_SPLIT and k < PILLAR:
        return "Shell", "Paint", "Inside"  # the lip's underside and the lamps' corners
    if xm < NOSE_FACE and k <= 4:
        return "FrontBumper", "Paint", "Inside"  # the grille's face under the nose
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
    if xm < ARCH_STARTS[0] and k < BUMPER_POINT:
        return "FrontBumper", "Paint", "Inside"
    if xm > BUMPER_BACK or (xm > ARCH_ENDS[1] and k < BUMPER_POINT):
        return "RearBumper", "Paint", "Inside"
    if xm < LAMP_END and k < PILLAR:
        return "Shell", "Paint", "Inside"
    if k >= PILLAR and xm < BONNET[1]:
        return "Bonnet", "Paint", "Inside"
    if k >= ROOF and xm >= REAR_GLASS[1]:
        return "Hatch", "Paint", "Trim"
    if door and ROCKER <= k <= BELT_POINT:
        return door, "Paint", "Trim"
    if xm < DOOR[0] and 5 <= k <= BELT_POINT:
        return "Fender.R", "Paint", inside
    return "Shell", "Paint", inside


def body(pieces):
    xs = stations()
    car.loft(pieces, [[P(*p) for p in ring(s)] for s in xs], xs, classify)
    # The firewall, and a dashboard under the windscreen.
    fw = BONNET[1] + 0.03
    wall = [P(fw, 0, FLOOR), P(fw, 0.78, FLOOR), P(fw, 0.78, 0.9), P(fw, 0, 0.9)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(2.12, 0.40, 0.88), (0.45, 0.3, 0.12), "Trim")


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP
HATCH_EDGE = 0.645  # across, where the boot lid's sides meet the shell on the tail panel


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


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # Side glass: one frameless window in the door, a fixed quarter light behind it whose
    # rear end runs to a point at the belt over the rear wheel (paint over the band's
    # glass above its raked edge), a dark rim round both.
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731
    c_top, c_foot = 3.05, QUARTER_END - 0.01

    def raked(x):
        if x <= c_top:
            return top(x)
        t = (x - c_top) / (c_foot - c_top)
        return min(top(x), lerp(top(c_top), belt(c_foot), t**0.8))

    rim = 0.018
    paint("Shell", outline(max(c_top, DOOR[1]), QUARTER_END, raked, top, 10), SIDE, "Paint", 0.003, 0.1)
    paint("Door.R", outline(c_top, DOOR[1], raked, top, 4), SIDE, "Paint", 0.003, 0.1)
    for piece, x0, x1 in (("Door.R", SCREEN[0] + 0.01, DOOR[1]), ("Shell", DOOR[1], c_foot)):
        paint(piece, outline(x0, x1, belt, lambda x: belt(x) + rim), SIDE, "Dark", 0.005, 0.1)
    paint("Door.R", outline(SCREEN[0] + 0.01, c_top, lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    rake = [(side_y(x), raked(x)) for x in [lerp(c_top, c_foot, i / 12) for i in range(13)]]
    for piece, lo_, hi_ in (("Door.R", None, DOOR[1]), ("Shell", DOOR[1], None)):
        part = strip(rake, 2 * rim)
        if lo_ is not None:
            part = car._clip(part, 0, side_y(lo_), False)
        if hi_ is not None:
            part = car._clip(part, 0, side_y(hi_), True)
        if len(part) >= 3:
            paint(piece, part, SIDE, "Dark", 0.005, 0.1)
    # The door's rear edge through the glass: a slim dark post.
    paint("Shell", outline(DOOR[1], DOOR[1] + 0.03, belt, raked, 2), SIDE, "Dark", 0.005, 0.1)

    # The rear glass between broad sails: the C pillars' paint over its sides, narrowing
    # it towards its foot, in a dark rim.
    sail = [(REAR_GLASS[0] + 0.02, ROOF), (REAR_GLASS[1], ROOF), (REAR_GLASS[1], ROOF + SAIL), (4.0, ROOF + 0.8 * SAIL), (3.75, ROOF + 0.55 * SAIL), (3.6, ROOF + 1.05), (3.47, ROOF + 0.55)]
    on_body(pieces.mesh("Shell"), sail, "Paint", 0.003, (0.05, 0.25))
    rim_ = [(REAR_GLASS[1] - 0.006, ROOF + SAIL), (4.0, ROOF + 0.8 * SAIL), (3.75, ROOF + 0.55 * SAIL), (3.6, ROOF + 1.05), (3.47, ROOF + 0.55), (REAR_GLASS[0] + 0.02, ROOF)]
    rim_ = rim_ + [(x - 0.02, u + 0.12) for x, u in reversed(rim_)]
    on_body(pieces.mesh("Shell"), rim_, "Dark", 0.0045, (0.05, 0.25))
    on_body(pieces.mesh("Shell"), [(REAR_GLASS[1] - 0.025, ROOF + SAIL - 0.1), (REAR_GLASS[1] - 0.006, ROOF + SAIL - 0.1), (REAR_GLASS[1] - 0.006, ROOF + 6), (REAR_GLASS[1] - 0.025, ROOF + 6)], "Dark", 0.0045, (0.05, 0.5))

    # The head lamps: wide and tall in the face's upper corners under the bonnet's lip,
    # wrapping round the corners onto the wings to a point (painted on the loft's faces):
    # a dark housing, the glass, a lit strip along its foot all the way round and a lit
    # block in the face. The face's height is the station, the side's the ring's place.
    def lamp(d):
        """The lamp's outline in (station, place along the ring), `d` in from its edge."""
        top_s, foot_s = 0.042 + d, FACE_SPLIT - 0.003 - d
        side = [0.15, 0.2, 0.25, 0.31, 0.38]
        tip = LAMP_END - 0.01 - 3 * d
        foot = [(s, min(11.6, max(u_at(s, lerp(0.57, 0.66, (s - 0.15) / 0.25)), BUMPER_POINT + 0.05) + 10 * d)) for s in side]
        return (
            [(top_s, 2.0 + 8 * d), (top_s, 12.1 - 8 * d)]
            + [(s, 12.1 - 8 * d) for s in side]
            + [(tip, 11.8 - 8 * d)]
            + list(reversed(foot))
            + [(foot_s, BUMPER_POINT + 0.05 + 10 * d), (foot_s, 5.0), (foot_s, 2.8 + 8 * d)]
        )

    shell = pieces.mesh("Shell")
    on_body(shell, lamp(0.0), "Dark", 0.003, (0.05, 1.0))
    on_body(shell, lamp(0.006), "Glass", 0.0045, (0.05, 1.0))
    drl = [(FACE_SPLIT - 0.024, 2.9), (FACE_SPLIT - 0.024, 5.0)]
    drl += [(s, min(11.2, max(u_at(s, lerp(0.57, 0.66, (s - 0.15) / 0.25)), BUMPER_POINT + 0.05) + 0.45)) for s in (0.15, 0.2, 0.25, 0.31)]
    drl += [(LAMP_END - 0.05, 11.4)]
    drl += [(s, u - 0.32) for s, u in reversed(drl[2:-1])] + [(FACE_SPLIT - 0.013, 5.0), (FACE_SPLIT - 0.013, 3.0)]
    on_body(shell, drl, "Lamp", 0.006, (0.05, 1.0))
    block = [(0.055, 2.4), (0.055, 4.6), (0.09, 4.6), (0.09, 2.75)]
    on_body(shell, block, "Lamp", 0.006, (0.05, 1.0))
    on_body(shell, [(0.055, 4.75), (0.055, 5.0), (0.09, 5.0), (0.09, 4.75)], "Metal", 0.006, (0.05, 1.0))

    # The grille: a big trapezoid mouth leaning back under the lip, wider at its foot, its
    # corners cut, filling the face between the lamps; fine dark bars across it. Its top is
    # on the shell (above the face's split), the rest on the bumper.
    split = LOW(FACE_SPLIT)

    def face(polygon, tone, lift, cell=0.03):
        for piece, keep in (("Shell", True), ("FrontBumper", False)):
            part = car._clip(polygon, 1, split, keep)
            if len(part) >= 3:
                paint(piece, part, FRONT, tone, lift, cell)

    grille = [(0.0, 0.618), (-0.40, 0.618), (-0.445, 0.595), (-0.60, 0.31), (-0.575, 0.272), (0.0, 0.272)]
    face(grille, "Dark", 0.003)
    for z in (0.33, 0.39, 0.45, 0.51, 0.57):
        half = 0.40 + (0.618 - z) / (0.618 - 0.31) * 0.17
        face(strip([(0.0, z), (-half, z)], 0.007), "Trim", 0.005, 0.05)
    plate = [(0.0, 0.30), (-0.24, 0.30), (-0.245, 0.305), (-0.245, 0.37), (-0.24, 0.375), (0.0, 0.375)]
    face(plate, "Inside", 0.0065, 0.08)
    # Under the lamps, slim upright ducts at the corners.
    duct = [(-0.65, 0.30), (-0.70, 0.30), (-0.735, 0.34), (-0.735, 0.46), (-0.70, 0.48), (-0.67, 0.46)]
    face(duct, "Dark", 0.003)
    # A vent in the bonnet either side of its raised middle (the right one, mirrored).
    x0, x1 = 0.55, 0.85
    vent = [(0.40, side_y(x0)), (0.52, side_y(x0 + 0.03)), (0.53, side_y(x1)), (0.41, side_y(x1 - 0.02))]
    paint("Bonnet", vent, TOP, "Dark", 0.003, 0.04)
    for k in range(1, 4):
        y = lerp(x0 + 0.02, x1 - 0.02, k / 4)
        paint("Bonnet", strip([(0.405, side_y(y)), (0.525, side_y(y + 0.01))], 0.008), TOP, "Trim", 0.005, 0.05)

    # The tail: a dark panel across it between the lamps, the lamps slim bars along its
    # top running round the corners, each with a short lit strip turning down at its inner
    # end; the plate on the bumper. The lid's edge at a = HATCH_EDGE splits them.
    def tail(polygon, tone, lift):
        for piece, keep in (("Hatch", False), ("Shell", True)):
            part = car._clip(polygon, 0, HATCH_EDGE, keep)
            if len(part) >= 3:
                paint(piece, part, REAR, tone, lift, 0.03)

    tail([(0.0, 0.80), (0.64, 0.80), (0.68, 0.82), (0.695, 0.85), (0.695, 0.975), (0.0, 0.975)], "Dark", 0.003)
    lamp = [(0.68, 0.965), (0.30, 0.965), (0.25, 0.885), (0.29, 0.885), (0.33, 0.912), (0.675, 0.912), (0.69, 0.93), (0.688, 0.958)]
    tail(lamp, "TailLamp", 0.005)
    tail([(0.55, 0.865), (0.65, 0.865), (0.65, 0.885), (0.55, 0.885)], "Lamp", 0.005)
    plate = [(0.0, 0.59), (0.25, 0.59), (0.255, 0.595), (0.255, 0.69), (0.25, 0.695), (0.0, 0.695)]
    paint("RearBumper", plate, REAR, "Inside", 0.0045, 0.08)
    paint("RearBumper", [(0.62, 0.56), (0.74, 0.56), (0.74, 0.58), (0.62, 0.58)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.43), (0.66, 0.43), (0.70, 0.46), (0.0, 0.46)], REAR, "Dark", 0.003, 0.08)

    # Door handles: dark pulls under the belt near the door's rear edge.
    x1 = DOOR[1] - 0.06
    x0 = x1 - 0.16
    zh = BELT(x0) - 0.08
    handle = [(side_y(x1), zh - 0.012), (side_y(x0), zh - 0.012), (side_y(x0 - 0.005), zh), (side_y(x0), zh + 0.012), (side_y(x1), zh + 0.012)]
    paint("Door.R", handle, SIDE, "Dark", 0.003, 0.1)
    # The cowl's dark grille and a wiper parked at the windscreen's foot.
    cowl = [(0.0, side_y(BONNET[1] + 0.008)), (0.70, side_y(BONNET[1] + 0.008)), (0.68, side_y(SCREEN[0] + 0.012)), (0.0, side_y(SCREEN[0] + 0.012))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)

    # Shut lines: the door's edges, the bumpers' tops along the sides, the bonnet's and the
    # boot lid's edges.
    line = 0.007
    for x in DOOR:
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), BUMPER_LINE(x)) for x in (0.3, 0.42, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), BUMPER_LINE(x)) for x in (ARCH_ENDS[1] - 0.01, 4.4, 4.68)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(LAMP_END + 0.01, BONNET[1], i / 12) for i in range(13)]
    edge = [(ring(x)[PILLAR][1], side_y(ring(x)[PILLAR][0])) for x in xs]
    paint("Bonnet", strip(edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(REAR_GLASS[1] + 0.01, TAIL_TOP - 0.01, i / 8) for i in range(9)]
    edge = [(ring(x)[ROOF][1], side_y(ring(x)[ROOF][0])) for x in xs]
    paint("Hatch", strip([(0.0, edge[0][1])] + edge, line), TOP, "Dark", 0.002, 0.05)


def mirror(pieces):
    """The door mirror: a rounded pod on a dark sail at the door's front corner, its glass
    facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = DOOR[0] + 0.17, side_top(DOOR[0] + 0.15) + 0.06
    base = ring(DOOR[0] + 0.15)[BELT_POINT][1]

    def pod(s):
        hl, hh = 0.055 * (1 - 0.2 * s), 0.045 * (1 - 0.15 * s)
        return [(0.8 * hl, -hh), (-0.6 * hl, -hh), (-hl, -0.4 * hh), (-0.85 * hl, 0.6 * hh), (-0.35 * hl, hh), (0.8 * hl, hh)]

    sail = [(0.09, -0.08), (-0.05, -0.08), (-0.03, -0.04), (0.06, -0.04)]
    mesh.solid([section(x - 0.02, base - 0.012, z, sail), section(x - 0.01, base + 0.05, z + 0.015, sail)], "Dark")
    rings = [section(x, base + 0.035 + 0.13 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.75, dz * 0.7) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.175, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.045, base + 0.155
    back = x + 0.8 * 0.055 * 0.8 + 0.003
    glass = [P(back, a0, z - 0.036), P(back, a1, z - 0.031), P(back, a1, z + 0.031), P(back, a0, z + 0.036)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the chin standing out round the nose to the arches,
    # dark underneath.
    z0 = LOW(NOSE_FACE + 0.02) - 0.01
    x_front = 0.15
    plan = [(x_front + shift(x_front, f) - 0.03, f * (half_width(x_front) - 0.02)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) - 0.01) for s in (0.3, 0.42, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.5) - 0.08), (0.32, half_width(0.32) - 0.12), (0.26, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    # Side skirts: a sill extension between the arches, flat underneath, its face sloping
    # out to a sharp lower edge.
    profile = [(-0.04, 0.12), (0.02, 0.12), (0.026, 0.14), (0.004, 0.24), (-0.01, 0.29)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, body_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Boot lid spoiler: a taller lip along the lid's rear edge, rising to the back,
    # following its crown.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = 4.60, TAIL_TOP
    edge = 0.80 * half_width(x1)
    rings = []
    for f in [-1, -0.8, -0.5, -0.2, 0, 0.2, 0.5, 0.8, 1]:
        a = f * edge
        drop = 0.03 * (abs(a) / half_width(x1)) ** 1.5
        z_0, z_1 = UP(x0) - drop, UP(x1) - drop
        lip = [(x1 - x0, -0.006), (0.0, -0.004), (0.0, 0.004), (x1 - x0 + 0.01, 0.05)]
        rings.append([P(x0 + dx, a, lerp(z_0, z_1, dx / (x1 - x0)) + dz) for dx, dz in lip])
    mesh.solid(rings, "Paint")
    # The wing: an aerofoil on two stands from the boot lid, with end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = 4.60, UP(4.60)
    span = 0.86 * half_width(x0)
    chord, lift = 0.24, 0.16
    foil = [(chord, 0.018), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.026)]
    rings = [section(x0 - 0.08, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.55 * span
        stand = [(0.08, 0.0), (-0.02, 0.0), (-0.02, lift * 0.4), (0.02, lift + 0.01), (0.10, lift + 0.01), (0.06, lift * 0.4)]
        mesh.solid([section(x0 - 0.06, a - 0.006, zt - 0.01, stand), section(x0 - 0.06, a + 0.006, zt - 0.01, stand)], "Dark")
        plate = [(chord + 0.03, -0.04), (-0.01, -0.04), (-0.01, 0.06), (chord + 0.03, 0.06)]
        mesh.solid([section(x0 - 0.08, side * span - 0.004, zt + lift, plate), section(x0 - 0.08, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with four dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.05, LENGTH - 0.015
    half = half_width(x1) - 0.16
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.03) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.08), (0.05, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        mesh.solid([section(x0, a - 0.004, z0, strake), section(x0, a + 0.004, z0, strake)], "Dark")


def build():
    car.reset()
    pieces = car.Pieces()
    body(pieces)
    decals(pieces)
    mirror(pieces)
    add_ons(pieces)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], smooth=args["smooth"])
