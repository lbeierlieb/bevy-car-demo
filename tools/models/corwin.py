"""The Corwin: a sixties front-engine, rear-drive 2+2 fastback, shaped like the
first-generation American pony car's fastback of 1965-66 (proportions and silhouette: a
long, low bonnet, a wide mouth with round lamps at its ends, the cabin set well back, a
long fastback roof running down to a short boot lid with a little lip, louvred rear
quarters in place of side glass, a scoop ahead of the rear wheel, slim chrome bumpers),
with a nose, tail, lamps and grille of its own.

    tools/models/build.sh corwin [--render DIR [--add-ons] [--views ...]]

Built as the Harlow is (see `harlow.py`): one loft of rings at stations from the nose's
tip to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, glass frames and shut lines cast on as decals. A fastback: the rear glass
is the shell's; the boot lid (the `Hatch`) runs from the glass's foot over the short deck
and down the tail panel to the bumper. The front: the bonnet's leading edge over an
upright face, the mouth (the grille) in it between the wings' round lamps; the bumper a
chrome blade across the mouth's foot over a painted valance.

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `corwin()`): the factory's wheels.
LENGTH = 4.61
HALF = 1.73 / 2
FRONT_OVERHANG = 0.97
WHEELBASE = 2.74
TRACK = (1.43, 1.43)
RADIUS = (0.3213, 0.3213)  # 205/70 R14
TIRE_WIDTH = (0.205, 0.205)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.12, 0.03)  # inside the wheels: the front ones steer
FLOOR = 0.15

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back a little at the corners (`shift`): a square nose and tail, flat sides.
NOSE, NOSE_TAPER = 0.9, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.92, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.08, 0.35
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.05, 0.3
# How far the side's upper points (over the crease, under the belt) sit in from the side.
SHOULDER = (0.02, 0.045)

# Stations of the side view's corners.
BONNET = (0.0, 1.86)  # its front edge is the nose's tip, over the face
FACE_SPLIT = 0.03  # the face (the mouth, the lamps) is the shell's down to the bumper's top
NOSE_FACE = 0.12  # the valance under it, down to the chin, is the bumper's
SCREEN = (1.92, 2.62)  # windscreen: base, top (the roof's front)
REAR_GLASS = (3.05, 3.92)  # the roof's end, the glass's foot
TAIL_TOP = 4.52  # the boot lid's rear edge (the lip)
BUMPER_BACK = 4.56  # where the rear bumper's top meets the tail panel
DOOR = (1.90, 3.04)
ROOF_HALF = 0.53  # half the roof's width at the glass's top
QUARTER_END = DOOR[1]  # no quarter glass: the louvred quarters are paint
LOUVRES = (3.10, 3.58)  # the louvred panel on the rear quarter, its stations

# The centreline's top: the nose's leading edge, bonnet, windscreen, roof, the long rear
# glass, boot lid with its lip, tail panel, bumper. The ends' tips are the nose's top and
# the bumper's foot.
UP = car.Curve([
    (0.0, 0.745), (0.008, 0.765), (0.025, 0.778), (0.06, 0.786), (0.15, 0.794),
    (0.35, 0.806), (0.6, 0.82), (0.9, 0.836), (1.2, 0.852), (1.5, 0.868),
    (BONNET[1], 0.885), (SCREEN[0], 0.895), (2.0, 0.952), (2.1, 1.018), (2.2, 1.082),
    (2.3, 1.14), (2.4, 1.19), (2.5, 1.232), (SCREEN[1], 1.268), (2.75, 1.29),
    (2.88, 1.298), (2.97, 1.295), (REAR_GLASS[0], 1.287), (3.15, 1.262), (3.3, 1.231),
    (3.45, 1.196), (3.6, 1.158), (3.75, 1.12), (REAR_GLASS[1], 1.078), (4.05, 1.052),
    (4.2, 1.03), (4.35, 1.012), (4.45, 1.004), (4.5, 1.003), (TAIL_TOP, 1.004),
    (4.528, 0.99), (4.535, 0.96), (4.542, 0.90), (4.55, 0.84), (BUMPER_BACK, 0.78),
    (4.575, 0.72), (4.59, 0.66), (4.6, 0.60), (4.607, 0.55), (LENGTH, 0.50),
])
# The underside: the upright face under the nose's top, the bumper's chin, the floor, the
# rear valance.
LOW = car.Curve([
    (0.0, 0.745), (0.006, 0.715), (0.014, 0.66), (0.022, 0.58), (FACE_SPLIT, 0.52),
    (0.045, 0.45), (0.07, 0.38), (0.10, 0.33), (NOSE_FACE, 0.30), (0.2, 0.25),
    (0.35, 0.215), (0.6, 0.19), (0.85, 0.17), (1.05, FLOOR), (3.35, FLOOR),
    (3.55, 0.19), (3.85, 0.25), (4.1, 0.30), (4.3, 0.34), (4.45, 0.37), (4.53, 0.39),
    (4.57, 0.41), (4.595, 0.44), (4.605, 0.47), (LENGTH, 0.50),
])
# The belt (the side glass's foot), level, rising a little at the rear to the deck.
BELT = car.Curve([
    (SCREEN[0], 0.902), (2.5, 0.912), (3.1, 0.93), (3.5, 0.96), (REAR_GLASS[1], 1.03),
])
# The side's sculpture: from over the front wheel back along the doors, rising into the
# scoop ahead of the rear wheel; and the bumpers' top line along the side.
CREASE = car.Curve([(0.4, 0.70), (1.8, 0.715), (3.0, 0.735), (3.3, 0.76), (4.5, 0.78)])
BUMPER_LINE = car.Curve([(0.3, 0.46), (0.6, 0.47), (4.1, 0.54), (4.5, 0.56)])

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


def body_width(s):
    """The side's half-width (flat sides: no waist)."""
    return half_width(s)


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
        d = abs(s - AXLES[axle]) / 0.45
        if d < 1:
            out = max(out, 0.008 * (1 + math.cos(math.pi * d)) / 2)
    return out


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def hollow(s):
    """How deep the cove under the sculpture is, 1 along the doors, fading towards the
    ends (deepest leading into the scoop)."""
    return clamp((s - 0.7) / 0.5) * clamp((3.45 - s) / 0.3)


def side_top(s):
    """The lower body's top edge at the side: the bonnet's and boot's edges, the belt along
    the greenhouse."""
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        t = (s - SCREEN[0]) / (REAR_GLASS[1] - SCREEN[0])
        e0 = UP(SCREEN[0]) - 0.02 - BELT(SCREEN[0])
        e1 = UP(REAR_GLASS[1]) - 0.02 - BELT(REAR_GLASS[1])
        return BELT(s) + lerp(e0, e1, t)
    return max(UP(s) - 0.02 * fade(s), LOW(s))


def dome(s):
    """How far the bonnet's middle stands over its sides at s (a low ridge)."""
    return 0.012 * smooth((s - 0.1) / 0.3) * (1 - smooth((s - 1.6) / 0.25))


# The deck's top points from its edge in, as parts of the half-width; the bonnet's ridge
# between DOME_F[0] and DOME_F[1].
DECK_F = (0.86, 0.80, 0.68, 0.55, 0.42, 0.33, 0.16, 0.0)
DOME_F = (0.30, 0.22)


def deck_top(w, s):
    """The bonnet's (and boot's) top points from its edge in: (across, drop under the
    middle)."""
    d = dome(s)
    out = []
    for f in DECK_F:
        rise = smooth((DOME_F[0] - f) / (DOME_F[0] - DOME_F[1]))
        # A little peaked in the middle, so the halves never merge into one face across
        # it (an n-gon triangulated unevenly: the body no longer mirrored).
        out.append((f * w, 0.025 * f**1.5 + d * (1 - rise)))
    return out


def roof_top(s, rear=False):
    rw = ROOF_HALF - 0.03 * clamp((s - 2.9) / 0.3)
    edge = 0.045 if rear else 0.035
    return [(rw, 0.07), (rw - edge, 0.04)] + [(f * rw, 0.03 * f**1.5) for f in (0.8, 0.65, 0.5, 0.35, 0.18, 0.0)]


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
    # Behind the rear wheels the bumper's foot turns in under it (its corners round off).
    tuck = 0.04 * smooth((s - 4.15) / 0.4)
    arch = arch_at(s)
    crease = CREASE(s)
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        wi, z2, z3, a3 = wall, over, over, w + f - 0.008  # the lip rolled in
        lows = (z3 + 0.025, z3 + 0.031, z3 + 0.037)
    else:
        wi, z2, z3, a3 = 0.8 * w, lo, lo + 0.03 * fade(s), w - 0.03 - tuck + f
        lows = (max(0.27, z3 + 0.035), max(0.40, z3 + 0.06), max(BUMPER_LINE(s), z3 + 0.08))
    sides, prev = [], min(z3, top)
    for z in (z3,) + lows:
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6 = sides
    # Where the side is too low for the crease (the nose, the tail), the points above the
    # bumper's line spread out to the top rather than gathering under it.
    z8 = min(crease, z6 + 0.65 * (top - z6))
    z7 = z8 - min(0.03, 0.4 * (z8 - z6))
    z9 = z8 + max(top - 0.05 - z8, 0.45 * (top - z8))
    z10 = top - min(0.018, 0.25 * (top - z8))
    z11 = top
    shoulder = w - SHOULDER[1]
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.025 - 0.6 * tuck + 0.7 * f, z4),
        (w - 0.005 - 0.2 * tuck + 0.8 * f, z5), (w - 0.012 * h + 0.6 * f, z6), (w - 0.022 * h + 0.4 * f, z7),
        (w + 0.3 * f, z8), (w - SHOULDER[0], z9), (shoulder, z10), (shoulder - 0.03, z11),
    ]
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z11, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


def stations():
    xs = [0, 0.008, 0.016, FACE_SPLIT, 0.045, 0.07, 0.095, NOSE_FACE, 0.16, 0.22, 0.3]
    xs += [0.4, 0.55, 0.75, 1.0, 1.25, 1.5, BONNET[1], DOOR[0]]
    xs += [lerp(*SCREEN, i / 7) for i in range(8)]
    xs += [2.75, 2.88, 2.97, DOOR[1]]
    xs += [lerp(*REAR_GLASS, i / 7) for i in range(8)]
    xs += list(LOUVRES)
    xs += [4.05, 4.2, 4.35, 4.45, 4.5, TAIL_TOP, 4.528, 4.535, 4.542, 4.55]
    xs += [BUMPER_BACK, 4.575, 4.59, 4.6, 4.607, LENGTH]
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
        return "Shell", "Paint", "Inside"  # the face: the mouth and the lamps
    if xm < NOSE_FACE and k <= 4:
        return "FrontBumper", "Paint", "Inside"  # the valance under the mouth
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k in (3, 4):
        return "Shell", "Dark", None  # the wells
    inside = "Trim" if cabin else "Inside"
    door = "Door.R" if DOOR[0] <= xm < DOOR[1] else None
    if k == BELT_POINT and SCREEN[0] <= xm < QUARTER_END:  # the door's glass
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
    wall = [P(fw, 0, FLOOR), P(fw, 0.72, FLOOR), P(fw, 0.72, 0.86), P(fw, 0, 0.86)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(2.12, 0.38, 0.84), (0.42, 0.28, 0.1), "Trim")


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP
HATCH_EDGE = 0.66  # across, where the boot lid's sides meet the shell on the tail panel


WRAP = car.Wrap(P, lambda: (stations(), [ring(s) for s in stations()]))
surface, on_body = WRAP.surface, WRAP.paint


def circle(cx, cz, r, n=16):
    return [(cx + r * math.cos(2 * math.pi * i / n), cz + r * math.sin(2 * math.pi * i / n)) for i in range(n)]


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # The door's glass: a vent wing at its front, the window behind, framed in chrome.
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731
    rim = 0.014
    x0, x1 = SCREEN[0] + 0.01, DOOR[1] - 0.01
    paint("Door.R", outline(x0, x1, belt, lambda x: belt(x) + rim), SIDE, "Metal", 0.005, 0.1)
    paint("Door.R", outline(x0, x1, lambda x: top(x) - rim, top), SIDE, "Metal", 0.005, 0.1)
    paint("Door.R", outline(DOOR[1] - 0.025, DOOR[1] - 0.005, belt, top, 2), SIDE, "Metal", 0.005, 0.1)
    vent = SCREEN[0] + 0.32
    paint("Door.R", outline(vent - 0.012, vent + 0.004, belt, top, 2), SIDE, "Metal", 0.005, 0.1)

    # The louvred rear quarter: a dark panel with slats raked like the roof, behind the
    # door's glass.
    q0, q1 = LOUVRES
    qtop = lambda x: min(top(x), lerp(top(q0), belt(q1) + 0.03, (x - q0) / (q1 - q0)))  # noqa: E731
    paint("Shell", outline(q0, q1, lambda x: belt(x) + 0.02, qtop, 8), SIDE, "Dark", 0.004, 0.1)
    for i in range(5):
        x = lerp(q0 + 0.06, q1 - 0.12, i / 4)
        z0, z1 = belt(x + 0.07) + 0.03, qtop(x) - 0.012
        if z1 > z0 + 0.02:
            paint("Shell", strip([(side_y(x + 0.07), z0), (side_y(x), z1)], 0.012), SIDE, "Paint", 0.006, 0.05)

    # The face: a wide mouth with rounded ends, dark behind a fine mesh, a bar across it
    # with a ring in the middle (no badge); the round head lamps at its ends in chrome
    # rings.
    def face(polygon, tone, lift, cell=0.03):
        paint("Shell", polygon, FRONT, tone, lift, cell)

    mouth = [(0.0, 0.705), (-0.50, 0.705)] + [(-0.50 - 0.09 * math.sin(math.pi * i / 8), 0.615 + 0.09 * math.cos(math.pi * i / 8)) for i in range(1, 8)] + [(-0.50, 0.525), (0.0, 0.525)]
    # A slim chrome surround round the mouth.
    surround = [(0.0, 0.715), (-0.50, 0.715)] + [(-0.50 - 0.10 * math.sin(math.pi * i / 8), 0.615 + 0.10 * math.cos(math.pi * i / 8)) for i in range(1, 8)] + [(-0.50, 0.515), (0.0, 0.515)]
    face(surround, "Metal", 0.002)
    face(mouth, "Dark", 0.003)
    for z in (0.56, 0.60, 0.64, 0.68):
        face(strip([(0.0, z), (-0.55, z)], 0.004), "Trim", 0.005, 0.05)
    face(strip([(0.0, 0.615), (-0.48, 0.615)], 0.01), "Metal", 0.006, 0.05)
    face(circle(0.0, 0.615, 0.045), "Metal", 0.007)
    face(circle(0.0, 0.615, 0.03), "Dark", 0.008)
    for tone, r, lift in (("Metal", 0.095, 0.005), ("Lamp", 0.08, 0.007)):
        face(circle(-0.70, 0.66, r), tone, lift)

    # The tail: a dark panel across between the lamps, the lamps wide rounded oblongs at
    # its ends with a chrome bezel, a round reversing lamp under each; the plate on the
    # bumper. The lid's edge at a = HATCH_EDGE splits them.
    def tail(polygon, tone, lift):
        for piece, keep in (("Hatch", False), ("Shell", True)):
            part = car._clip(polygon, 0, HATCH_EDGE, keep)
            if len(part) >= 3:
                paint(piece, part, REAR, tone, lift, 0.03)

    tail([(0.0, 0.80), (0.70, 0.80), (0.72, 0.82), (0.72, 0.95), (0.0, 0.95)], "Dark", 0.003)

    def oblong(c, w, h):
        r = h / 2
        left = [(c - w / 2 + r - r * math.sin(math.pi * i / 8), 0.875 + r * math.cos(math.pi * i / 8)) for i in range(9)]
        right = [(c + w / 2 - r + r * math.sin(math.pi * i / 8), 0.875 - r * math.cos(math.pi * i / 8)) for i in range(9)]
        return left + right

    tail(oblong(0.53, 0.30, 0.12), "Metal", 0.005)
    tail(oblong(0.53, 0.28, 0.10), "TailLamp", 0.006)
    plate = [(0.0, 0.83), (0.16, 0.83), (0.165, 0.835), (0.165, 0.92), (0.16, 0.925), (0.0, 0.925)]
    paint("Hatch", plate, REAR, "Inside", 0.0045, 0.08)
    # The chrome bumpers: blades across the face's foot and the tail.
    blade = [(0.0, 0.515), (-0.68, 0.515), (-0.72, 0.49), (-0.68, 0.455), (0.0, 0.455)]
    paint("FrontBumper", blade, FRONT, "Metal", 0.005, 0.05)
    blade = [(0.0, 0.70), (0.70, 0.70), (0.74, 0.66), (0.70, 0.62), (0.0, 0.62)]
    paint("RearBumper", blade, REAR, "Metal", 0.005, 0.05)

    # The fastback's rear glass between broad sails: the roof's paint over its sides,
    # widening down to its foot, in a chrome rim.
    shell = pieces.mesh("Shell")
    g0, g1 = REAR_GLASS
    sail = [(g0 + 0.02, ROOF), (g1, ROOF), (g1, ROOF + 2.4), (3.7, ROOF + 1.7), (3.4, ROOF + 1.0), (g0 + 0.06, ROOF + 0.45)]
    on_body(shell, sail, "Paint", 0.003, (0.05, 0.25))
    edge = sail[2:] + [(x - 0.015, u + 0.1) for x, u in reversed(sail[2:])]
    on_body(shell, edge, "Metal", 0.0045, (0.05, 0.25))

    # The scoop ahead of the rear wheel at the end of the side's sculpture: a dark mouth
    # facing forward under a chrome lip.
    sx0, sx1 = DOOR[1] + 0.05, ARCH_STARTS[1] - 0.02
    scoop = [(side_y(sx0), 0.71), (side_y(sx1), 0.755), (side_y(sx1), 0.62), (side_y(sx0 + 0.05), 0.665)]
    paint("Shell", scoop, SIDE, "Dark", 0.004, 0.04)
    paint("Shell", strip([(side_y(sx0), 0.712), (side_y(sx1), 0.757)], 0.012), SIDE, "Metal", 0.005, 0.04)

    # Door handles: chrome pulls under the belt near the door's rear edge.
    x1 = DOOR[1] - 0.08
    x0 = x1 - 0.14
    zh = BELT(x0) - 0.07
    handle = [(side_y(x1), zh - 0.01), (side_y(x0), zh - 0.01), (side_y(x0 - 0.005), zh), (side_y(x0), zh + 0.01), (side_y(x1), zh + 0.01)]
    paint("Door.R", handle, SIDE, "Metal", 0.003, 0.1)
    # The cowl's dark grille.
    cowl = [(0.0, side_y(BONNET[1] + 0.008)), (0.66, side_y(BONNET[1] + 0.008)), (0.64, side_y(SCREEN[0] + 0.012)), (0.0, side_y(SCREEN[0] + 0.012))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)

    # Shut lines: the door's edges, the bonnet's and the boot lid's edges.
    line = 0.006
    for x in DOOR:
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(0.05, BONNET[1], i / 12) for i in range(13)]
    edge = [(ring(x)[PILLAR][1], side_y(ring(x)[PILLAR][0])) for x in xs]
    paint("Bonnet", strip(edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(REAR_GLASS[1] + 0.01, TAIL_TOP - 0.01, i / 8) for i in range(9)]
    edge = [(ring(x)[ROOF][1], side_y(ring(x)[ROOF][0])) for x in xs]
    paint("Hatch", strip([(0.0, edge[0][1])] + edge, line), TOP, "Dark", 0.002, 0.05)


def mirror(pieces):
    """The door mirror: a small round chrome pod on a stalk at the door's front corner,
    its glass facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = DOOR[0] + 0.2, side_top(DOOR[0] + 0.18) + 0.06
    base = ring(DOOR[0] + 0.18)[BELT_POINT][1]

    def pod(s):
        r = 0.045 * (1 - 0.15 * s)
        return [(r * math.cos(2 * math.pi * i / 8), r * math.sin(2 * math.pi * i / 8)) for i in range(8)]

    stalk = [(0.02, -0.08), (-0.02, -0.08), (-0.015, -0.04), (0.015, -0.04)]
    mesh.solid([section(x, base - 0.012, z, stalk), section(x, base + 0.07, z + 0.02, stalk)], "Metal")
    rings = [section(x, base + 0.06 + 0.06 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    mesh.solid(rings, "Paint")
    back = x + 0.045 + 0.003
    a0, a1 = base + 0.07, base + 0.11
    glass = [P(back, a0, z - 0.03), P(back, a1, z - 0.03), P(back, a1, z + 0.03), P(back, a0, z + 0.03)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a chin spoiler under the valance from arch to arch, dark underneath.
    z0 = LOW(NOSE_FACE + 0.02) - 0.01
    x_front = 0.08
    plan = [(x_front + shift(x_front, f) - 0.02, f * (half_width(x_front) - 0.02)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) - 0.01) for s in (0.25, 0.4, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.5) - 0.08), (0.25, half_width(0.25) - 0.12), (0.18, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    # Side skirts: a sill extension between the arches.
    profile = [(-0.04, 0.13), (0.02, 0.13), (0.026, 0.15), (0.004, 0.25), (-0.01, 0.30)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, body_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Boot lid spoiler: a taller ducktail along the lid's rear edge, following its crown.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = 4.42, TAIL_TOP
    edge = 0.86 * half_width(x1)
    rings = []
    for f in [-1, -0.8, -0.5, -0.2, 0, 0.2, 0.5, 0.8, 1]:
        a = f * edge
        drop = 0.025 * (abs(a) / half_width(x1)) ** 1.5
        z_0, z_1 = UP(x0) - drop, UP(x1) - drop
        lip = [(x1 - x0, -0.006), (0.0, -0.004), (0.0, 0.004), (x1 - x0 + 0.01, 0.05)]
        rings.append([P(x0 + dx, a, lerp(z_0, z_1, dx / (x1 - x0)) + dz) for dx, dz in lip])
    mesh.solid(rings, "Paint")
    # The wing: an aerofoil on two stands from the boot lid, with end plates.
    mesh = pieces.whole("RearWing")
    x0 = 4.42
    zt = UP(x0)
    span = 0.86 * half_width(x0)
    chord, lift = 0.22, 0.15
    foil = [(chord, 0.018), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.026)]
    rings = [section(x0 - 0.06, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.55 * span
        stand = [(0.08, 0.0), (-0.02, 0.0), (-0.02, lift * 0.4), (0.02, lift + 0.01), (0.10, lift + 0.01), (0.06, lift * 0.4)]
        mesh.solid([section(x0 - 0.04, a - 0.006, zt - 0.01, stand), section(x0 - 0.04, a + 0.006, zt - 0.01, stand)], "Dark")
        plate = [(chord + 0.03, -0.04), (-0.01, -0.04), (-0.01, 0.06), (chord + 0.03, 0.06)]
        mesh.solid([section(x0 - 0.06, side * span - 0.004, zt + lift, plate), section(x0 - 0.06, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.05, LENGTH - 0.03
    half = half_width(x1) - 0.18
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.03) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.32, -0.11, 0.11, 0.32):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.07), (0.05, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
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
