"""The Tessel: a roomy three-door hatch of the early two-thousands, shaped like the 2001-05
Civic EP hatch (proportions and silhouette: a short, high bonnet running into a long,
steeply raked windscreen, a high roof, a tall upright tail), with a nose, tail and lamps of
its own.

    tools/models/build.sh tessel [--render DIR [--add-ons] [--views ...]]

Built as the Vireo is (see `vireo.py`): one loft of rings at stations from the nose's tip
to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, glass frames and shut lines cast on as decals (`car.decal`).

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `tessel()`), kept as they are.
LENGTH = 4.15
HALF = 1.70 / 2
FRONT_OVERHANG = 0.87
WHEELBASE = 2.57
TRACK = (1.48, 1.475)
RADIUS = (0.3075, 0.3075)  # 195/60 R15
TIRE_WIDTH = (0.195, 0.195)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
FLOOR = 0.15

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`): a round nose, a flat tail.
NOSE, NOSE_TAPER = 0.80, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.90, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.17, 0.55
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.06, 0.25

# Stations of the side view's corners.
SCREEN = (1.10, 2.04)  # windscreen: base, top (the roof's front)
REAR_GLASS = (3.62, 3.94)  # the roof's end, the glass's foot
BONNET = (0.235, 1.045)  # its front and rear edges
BUMPER_TOPS = (0.07, 4.075)  # where the bumpers' tops meet the nose and the tailgate
DOOR = (1.27, 2.53)
ROOF_HALF = 0.60  # half the roof's width at the glass's top
QUARTER_END = 3.40  # the side glass band ends here (the raked D pillar is drawn on it)

# The centreline's top: bumper, lamps, bonnet, windscreen, roof, rear glass, tailgate. The
# ends' tips are the bumpers' lower edges.
UP = car.Curve([
    (0.0, 0.30), (0.005, 0.40), (0.016, 0.48), (0.04, 0.54), (BUMPER_TOPS[0], 0.575),
    (0.10, 0.617), (0.14, 0.668), (0.18, 0.70), (BONNET[0], 0.7255), (0.35, 0.762),
    (0.55, 0.811), (0.75, 0.857), (0.92, 0.896), (BONNET[1], 0.925), (SCREEN[0], 0.94),
    (1.30, 1.048), (1.50, 1.154), (1.70, 1.255), (1.86, 1.326), (1.96, 1.362),
    (SCREEN[1], 1.382), (2.2, 1.41), (2.5, 1.432), (2.85, 1.44), (3.2, 1.434),
    (3.45, 1.42), (REAR_GLASS[0], 1.40), (3.66, 1.352), (3.76, 1.228), (3.86, 1.097),
    (REAR_GLASS[1], 0.99), (3.97, 0.955), (4.01, 0.862), (4.045, 0.755),
    (BUMPER_TOPS[1], 0.665), (4.11, 0.648), (4.135, 0.627), (4.146, 0.575),
    (4.149, 0.465), (LENGTH, 0.34),
])
# The underside: the air dam, the floor, the rear valance.
LOW = car.Curve([
    (0.0, 0.30), (0.006, 0.268), (0.02, 0.248), (0.06, 0.236), (0.25, 0.222),
    (0.45, 0.21), (0.6, 0.182), (0.8, 0.16), (1.0, FLOOR), (3.25, FLOOR),
    (3.55, 0.21), (3.8, 0.258), (4.0, 0.282), (4.1, 0.292), (4.14, 0.31),
    (LENGTH, 0.34),
])
# The belt (the side glass's foot), high and rising to the rear, dipping into the tail.
BELT = car.Curve([
    (SCREEN[0], 0.915), (1.6, 0.94), (2.2, 0.965), (2.8, 0.99), (3.3, 1.008),
    (3.6, 1.018), (REAR_GLASS[1], 0.99),
])
# The side's crease and the bumpers' top line along the side.
CREASE = car.Curve([(0.5, 0.60), (3.9, 0.665)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, side_y, outline, section = FRAME.P, FRAME.side_y, FRAME.outline, FRAME.section
clamp, lerp, strip = car.clamp, car.lerp, car.strip


def half_width(s):
    ease = lambda t: math.sin(clamp(t) * math.pi / 2)  # noqa: E731
    nose = NOSE + (1 - NOSE) * ease(s / NOSE_TAPER)
    tail = TAIL + (1 - TAIL) * ease((LENGTH - s) / TAIL_TAPER)
    return HALF * min(nose, tail)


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
        d = abs(s - AXLES[axle]) / 0.55
        if d < 1:
            out = max(out, 0.014 * (1 + math.cos(math.pi * d)) / 2)
    return out


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def side_top(s):
    """The lower body's top edge at the side: the bonnet's and tailgate's edges, the belt
    along the greenhouse."""
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        t = (s - SCREEN[0]) / (REAR_GLASS[1] - SCREEN[0])
        e0 = UP(SCREEN[0]) - 0.025 - BELT(SCREEN[0])
        e1 = UP(REAR_GLASS[1]) - 0.025 - BELT(REAR_GLASS[1])
        return BELT(s) + lerp(e0, e1, t)
    return max(UP(s) - 0.025 * fade(s), LOW(s))


def deck_top(w):
    """The bonnet's (and tailgate's) top points from its edge in: (across, drop under the
    middle)."""
    return [(f * w, 0.035 * f * f) for f in (0.86, 0.80, 0.66, 0.51, 0.35, 0.18, 0.0)]


def roof_top(s, rear=False):
    rw = ROOF_HALF - 0.02 * clamp((s - 3.0) / 0.6)
    edge = 0.06 if rear else 0.035
    return [(rw, 0.075), (rw - edge, 0.04)] + [(f * rw, 0.03 * f * f) for f in (0.8, 0.6, 0.4, 0.2, 0.0)]


def top_points(s, w):
    if s < SCREEN[0] or s > REAR_GLASS[1]:
        return deck_top(w)
    if s < SCREEN[1]:
        t = (s - SCREEN[0]) / (SCREEN[1] - SCREEN[0])
        a, b = deck_top(w), roof_top(SCREEN[1])
    elif s <= REAR_GLASS[0]:
        return roof_top(s)
    else:
        t = 1 - (s - REAR_GLASS[0]) / (REAR_GLASS[1] - REAR_GLASS[0])
        a, b = deck_top(w), roof_top(REAR_GLASS[0], rear=True)
    return [(lerp(p[0], q[0], t), lerp(p[1], q[1], t)) for p, q in zip(a, b)]


# Ring points (their places in a ring) and the bands between them (band k: points k, k+1).
WELL_TOP, ROCKER, CREASE_POINT, BELT_POINT, PILLAR = 4, 6, 7, 10, 11


def ring(s):
    """The right half's section at station s, (x, a, z) from the floor's middle round the
    side to the top's middle."""
    w = half_width(s)
    lo, up, top = LOW(s), UP(s), side_top(s)
    f = flare(s)
    arch = arch_at(s)
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        wi, z2, z3, a3 = wall, over, over, w + f - 0.008  # the lip rolled in
    else:
        wi, z2, z3, a3 = 0.8 * w, lo, lo + 0.03 * fade(s), w - 0.03 + f
    sides = []
    prev = min(z3, top)
    for z in (prev, max(0.30, z3 + 0.035), max(CREASE(s), z3 + 0.055), top - 0.09, top - 0.028, top):
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6, z7, z8 = sides
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.025 + 0.7 * f, z4), (w + 0.3 * f, z5), (w - 0.02, z6),
        (w - 0.034, z7), (0.94 * w, z8),
    ]
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z8, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


def stations():
    xs = [0, 0.005, 0.012, 0.025, 0.045, BUMPER_TOPS[0], 0.10, 0.14, BONNET[0]]
    xs += [0.18, 0.29, 0.36, 0.43, 0.5, BONNET[1], DOOR[0]]
    xs += [lerp(*SCREEN, i / 10) for i in range(11)]
    xs += [2.2, 2.38, DOOR[1], 2.7, 2.9, 3.1, 3.25, QUARTER_END, 3.5]
    xs += [lerp(*REAR_GLASS, i / 8) for i in range(9)]
    xs += [3.97, 4.01, 4.045, BUMPER_TOPS[1], 4.10, 4.125, 4.14, 4.147, LENGTH]
    # Round the arches, but not crowding the stations above; their edges in pairs, one
    # just outside, one just in.
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        arch = [AXLES[axle] - (r - 1e-4) + 2 * (r - 1e-4) * i / 8 for i in range(9)]
        xs += [x for x in arch[1:-1] if min(abs(x - y) for y in xs) > 0.03]
        xs += [arch[0], arch[-1], AXLES[axle] - r - 1e-3, AXLES[axle] + r + 1e-3]
    return sorted(set(round(x, 5) for x in xs))


ARCH_ENDS = (AXLES[0] + RADIUS[0] + ARCH_CLEARANCE, AXLES[1] + RADIUS[1] + ARCH_CLEARANCE)
ARCH_STARTS = (AXLES[0] - RADIUS[0] - ARCH_CLEARANCE, AXLES[1] - RADIUS[1] - ARCH_CLEARANCE)


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    cabin = SCREEN[0] - 0.04 < xm < LENGTH - 0.1
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k in (3, 4):
        return "Shell", "Dark", None  # the wells
    inside = "Trim" if cabin else "Inside"
    if k == BELT_POINT and SCREEN[0] <= xm < QUARTER_END:  # the side glass
        return ("Door.R" if DOOR[0] <= xm < DOOR[1] else "Shell"), "Glass", None
    if k >= 12 and SCREEN[0] <= xm < SCREEN[1]:
        return "Shell", "Glass", None
    if k >= 12 and REAR_GLASS[0] <= xm < REAR_GLASS[1]:
        return "Hatch", "Glass", None
    if k >= 12 and SCREEN[1] <= xm < REAR_GLASS[0]:
        return "Shell", "Paint", "Headliner"
    if xm < BUMPER_TOPS[0] or (xm < ARCH_STARTS[0] and k < CREASE_POINT):
        return "FrontBumper", "Paint", "Inside"
    if xm > BUMPER_TOPS[1] or (xm > ARCH_ENDS[1] and k < CREASE_POINT):
        return "RearBumper", "Paint", "Inside"
    if xm < BONNET[0]:
        return "Shell", "Paint", "Inside"
    if k >= PILLAR and xm < BONNET[1]:
        return "Bonnet", "Paint", "Inside"
    if k >= 12 and xm >= REAR_GLASS[1]:
        return "Hatch", "Paint", "Trim"
    if DOOR[0] <= xm < DOOR[1] and ROCKER <= k <= BELT_POINT:
        return "Door.R", "Paint", "Trim"
    if xm < DOOR[0] and 5 <= k <= BELT_POINT:
        return "Fender.R", "Paint", inside
    return "Shell", "Paint", inside


def body(pieces):
    xs = stations()
    car.loft(pieces, [[P(*p) for p in ring(s)] for s in xs], xs, classify)
    # The firewall, and a dashboard under the windscreen.
    fw = BONNET[1] + 0.03
    wall = [P(fw, 0, FLOOR), P(fw, 0.7, FLOOR), P(fw, 0.7, 0.88), P(fw, 0, 0.88)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.40, 0.36, 0.83), (0.5, 0.3, 0.16), "Trim")


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # Side glass (the band itself is glass, so it's seen through from the cabin): a dark
    # frame round it; a small fixed quarter light ahead of the door glass; the black B
    # pillar; the quarter window's foot kicking up to its point under the D pillar, its
    # rear edge raked forward (paint drawn over the band's glass above the rake and under
    # the kick, glass over the paint below the rake).
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731
    c_top, c_foot = 3.18, 3.56  # the quarter window's rear edge, at its top and foot
    k0, k_rise = 2.9, 0.1  # where its foot starts kicking up, and how far

    def kick(x):
        return belt(x) + k_rise * clamp((x - k0) / (c_foot - k0)) ** 1.6

    def raked(x):
        if x <= c_top:
            return top(x)
        return min(top(x), lerp(top(c_top), kick(c_foot), (x - c_top) / (c_foot - c_top)))

    rim = 0.02
    paint("Shell", outline(c_top, QUARTER_END, raked, top, 8), SIDE, "Paint", 0.003, 0.1)
    paint("Shell", outline(k0, QUARTER_END, belt, kick, 8), SIDE, "Paint", 0.003, 0.1)
    paint("Shell", outline(QUARTER_END, c_foot - 0.01, kick, raked, 8), SIDE, "Glass", 0.003, 0.1)
    frames = (("Shell", SCREEN[0] + 0.01, DOOR[0]), ("Door.R", DOOR[0], DOOR[1]), ("Shell", DOOR[1], c_foot))
    for piece, x0, x1 in frames:
        lower = kick if piece == "Shell" and x0 > 2 else belt
        paint(piece, outline(x0, x1, lower, lambda x: lower(x) + rim), SIDE, "Dark", 0.005, 0.1)
        paint(piece, outline(x0, min(x1, c_top), lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    rake = [(side_y(x), raked(x)) for x in [lerp(c_top, c_foot, i / 8) for i in range(9)]]
    paint("Shell", strip(rake, 2 * rim), SIDE, "Dark", 0.005, 0.1)
    # The quarter light's frame and the door glass's front edge, the B pillar.
    paint("Shell", outline(DOOR[0] - 0.03, DOOR[0], belt, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("Door.R", outline(DOOR[0], DOOR[0] + 0.02, belt, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("Door.R", outline(DOOR[1] - 0.05, DOOR[1], belt, top, 2), SIDE, "Dark", 0.005, 0.1)
    paint("Shell", outline(DOOR[1], DOOR[1] + 0.05, kick, top, 2), SIDE, "Dark", 0.005, 0.1)

    # The nose: big head lamps on the corners between the bumper and the bonnet's edge,
    # narrow inboard and growing taller as they sweep round the corners and back along
    # the wings, in dark housings.
    housing = [
        (-0.245, 0.60), (-0.30, 0.587), (-0.61, 0.588), (-0.655, 0.60), (-0.675, 0.632),
        (-0.672, 0.672), (-0.635, 0.69), (-0.42, 0.697), (-0.29, 0.675), (-0.248, 0.635),
    ]
    paint("Shell", housing, FRONT, "Dark", 0.003, 0.04)
    lens = [
        (-0.258, 0.603), (-0.305, 0.595), (-0.605, 0.596), (-0.648, 0.606), (-0.665, 0.634),
        (-0.663, 0.666), (-0.63, 0.682), (-0.42, 0.689), (-0.295, 0.668), (-0.26, 0.634),
    ]
    paint("Shell", lens, FRONT, "Lamp", 0.005, 0.04)
    # Between the lamps a slim dark grille with a bar across and a badge in its middle.
    grille = [(0.0, 0.598), (-0.228, 0.598), (-0.238, 0.61), (-0.238, 0.632), (-0.225, 0.655), (0.0, 0.66)]
    paint("Shell", grille, FRONT, "Dark", 0.003, 0.04)
    paint("Shell", [(0.0, 0.625), (-0.232, 0.625), (-0.232, 0.632), (0.0, 0.632)], FRONT, "Metal", 0.005, 0.1)
    badge = [(0.0, 0.608), (-0.022, 0.616), (-0.03, 0.629), (-0.022, 0.642), (0.0, 0.65)]
    paint("Shell", badge, FRONT, "Metal", 0.007, 0.05)
    # The bumper: the number plate's recess, a wide intake under
    # it with a bar across, round fog lamps in dark pods at its ends.
    plate = [(0.0, 0.432), (-0.252, 0.432), (-0.258, 0.438), (-0.258, 0.517), (-0.252, 0.523), (0.0, 0.523)]
    paint("FrontBumper", plate, FRONT, "Inside", 0.002, 0.08)
    intake = [(0.0, 0.315), (-0.44, 0.315), (-0.47, 0.33), (-0.455, 0.405), (-0.42, 0.415), (0.0, 0.415)]
    paint("FrontBumper", intake, FRONT, "Dark", 0.003, 0.05)
    paint("FrontBumper", [(0.0, 0.348), (-0.455, 0.348), (-0.452, 0.36), (0.0, 0.36)], FRONT, "Paint", 0.005, 0.1)
    pod = [(-0.505, 0.33), (-0.6, 0.335), (-0.625, 0.36), (-0.62, 0.42), (-0.6, 0.435), (-0.51, 0.43), (-0.495, 0.405), (-0.495, 0.35)]
    paint("FrontBumper", pod, FRONT, "Dark", 0.003, 0.03)
    fog = [(-0.56 - 0.03 * math.cos(i * math.pi / 6), 0.383 + 0.03 * math.sin(i * math.pi / 6)) for i in range(12)]
    paint("FrontBumper", fog, FRONT, "Lamp", 0.005, 0.03)

    # The tail: tall lamps up the corners from the bumper to the D pillars beside the rear
    # glass, in dark housings, a white reversing lamp in their foot.
    tail = [(0.648, 0.674), (0.775, 0.674), (0.778, 0.86), (0.755, 0.955), (0.705, 1.035), (0.66, 1.105), (0.622, 1.105), (0.636, 1.03), (0.648, 0.96)]
    paint("Shell", tail, REAR, "Dark", 0.003, 0.03)
    lens = [(0.658, 0.74), (0.765, 0.74), (0.768, 0.858), (0.746, 0.948), (0.698, 1.027), (0.66, 1.092), (0.634, 1.092), (0.646, 1.03), (0.658, 0.962)]
    paint("Shell", lens, REAR, "TailLamp", 0.005, 0.03)
    paint("Shell", [(0.658, 0.684), (0.765, 0.684), (0.765, 0.73), (0.658, 0.73)], REAR, "Lamp", 0.005, 0.03)
    # Round the corner onto the side.
    wrap = [(side_y(3.99), 0.69), (side_y(4.035), 0.69), (side_y(4.0), 0.93), (side_y(3.975), 0.93)]
    paint("Shell", wrap, SIDE, "Dark", 0.003, 0.03)
    wrap = [(side_y(3.997), 0.745), (side_y(4.04), 0.745), (side_y(4.006), 0.92), (side_y(3.983), 0.92)]
    paint("Shell", wrap, SIDE, "TailLamp", 0.005, 0.03)
    for z in (0.80, 0.87):
        paint("Shell", strip([(0.66, z), (0.766, z)], 0.006), REAR, "Dark", 0.007, 0.03)
    # The tailgate: a dark garnish under the glass with a badge, the number plate's recess
    # under it; a wiper on the glass. The bumper: a seam, reflectors at its corners and a
    # dark valance along its foot.
    hatch_edge = ring(3.99)[12][1]
    paint("Hatch", [(0.0, 0.885), (hatch_edge - 0.01, 0.885), (hatch_edge - 0.012, 0.925), (0.0, 0.928)], REAR, "Dark", 0.003, 0.05)
    badge = [(0.0, 0.895), (0.025, 0.9), (0.035, 0.906), (0.025, 0.912), (0.0, 0.917)]
    paint("Hatch", badge, REAR, "Metal", 0.006, 0.05)
    plate = [(0.0, 0.72), (0.255, 0.72), (0.262, 0.727), (0.262, 0.818), (0.255, 0.825), (0.0, 0.825)]
    paint("Hatch", plate, REAR, "Inside", 0.002, 0.08)
    paint("Hatch", strip([(0.03, 1.005), (0.42, 1.04)], 0.012), REAR, "Dark", 0.006, 0.1)
    paint("RearBumper", strip([(0.0, 0.56), (0.74, 0.56)], 0.008), REAR, "Dark", 0.002, 0.1)
    paint("RearBumper", [(0.56, 0.47), (0.70, 0.47), (0.70, 0.495), (0.56, 0.495)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.305), (0.66, 0.31), (0.68, 0.345), (0.0, 0.345)], REAR, "Dark", 0.003, 0.08)

    # Door handles: dark pulls under the belt near the door's rear edge.
    zh = side_top(2.4) - 0.075
    handle = [(side_y(2.46), zh - 0.012), (side_y(2.33), zh - 0.012), (side_y(2.325), zh), (side_y(2.33), zh + 0.012), (side_y(2.46), zh + 0.012)]
    paint("Door.R", handle, SIDE, "Dark", 0.003, 0.1)
    # The cowl's dark grille and the wipers parked at the windscreen's foot (the left one
    # the right one's mirror image).
    cowl = [(0.0, side_y(BONNET[1] + 0.008)), (0.62, side_y(BONNET[1] + 0.008)), (0.6, side_y(SCREEN[0] + 0.012)), (0.0, side_y(SCREEN[0] + 0.012))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)
    paint("Shell", strip([(0.04, side_y(1.16)), (0.5, side_y(1.19))], 0.012), TOP, "Dark", 0.008, 0.1)

    # Shut lines: the doors' edges, the bumpers' tops along the sides, the bonnet's and the
    # hatch's edges.
    line = 0.007
    for x in DOOR:
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), CREASE(x)) for x in (0.14, 0.26, 0.4, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), CREASE(x)) for x in (ARCH_ENDS[1] - 0.01, 3.95, 4.04)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(BONNET[0] + 0.01, BONNET[1], i / 12) for i in range(13)]
    edge = [(ring(x)[PILLAR][1], side_y(ring(x)[PILLAR][0])) for x in xs]
    paint("Bonnet", strip(edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(REAR_GLASS[1], BUMPER_TOPS[1], i / 8) for i in range(9)]
    side = [(p[1], p[2]) for p in (ring(x)[12] for x in xs)]
    paint("Hatch", strip(side + [(0.0, side[-1][1])], line), REAR, "Dark", 0.002, 0.03)


def mirror(pieces):
    """The door mirror: a squarish pod on a flat dark foot at the door's front corner,
    behind the quarter light, its glass facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = DOOR[0] + 0.07, side_top(DOOR[0] + 0.05) + 0.075
    base = ring(DOOR[0] + 0.05)[BELT_POINT][1]

    def pod(s):
        # Seen from the side: a raked, rounded front, a flat back (the glass), wider at the
        # bottom.
        hl, hh = 0.062 * (1 - 0.15 * s), 0.045 * (1 - 0.1 * s)
        return [(0.8 * hl, -hh), (-0.7 * hl, -hh), (-hl, -0.5 * hh), (-0.75 * hl, 0.7 * hh), (-0.3 * hl, hh), (0.8 * hl, hh)]

    foot = [(0.06, -0.06), (-0.04, -0.06), (-0.04, -0.035), (0.06, -0.035)]
    mesh.solid([section(x - 0.01, base - 0.012, z, foot), section(x - 0.005, base + 0.05, z + 0.02, foot)], "Dark")
    rings = [section(x, base + 0.035 + 0.13 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.75, dz * 0.7) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.18, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.045, base + 0.155
    back = x + 0.8 * 0.062 * 0.85 + 0.003
    glass = [P(back, a0, z - 0.036), P(back, a1, z - 0.033), P(back, a1, z + 0.033), P(back, a0, z + 0.036)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the bumper standing out round the nose to the arches,
    # a raised edge along its front, dark underneath.
    z0 = LOW(0.06) - 0.012
    plan = [(0.0 + shift(0.0, f) - 0.04, f * (half_width(0.0) + 0.01)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) + 0.012) for s in (0.15, 0.28, 0.4, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.5) - 0.07), (0.28, half_width(0.28) - 0.12), (0.16, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    front = plan[:7]
    for p, q in zip(front, front[1:]):
        fence = [P(p[0], p[1], z0), P(q[0], q[1], z0), P(q[0], q[1], z0 + 0.025), P(p[0], p[1], z0 + 0.025)]
        pieces.face("FrontLip", fence, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a flat-bottomed sill extension between the arches with a step in its
    # face.
    profile = [(-0.035, 0.125), (0.018, 0.125), (0.022, 0.175), (0.008, 0.19), (0.01, 0.27), (-0.012, 0.305)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, half_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Roof spoiler: a deep wedge over the rear glass from the roof's edge, following its
    # crown, with fins turned down along the glass's sides.
    mesh = pieces.whole("RearSpoiler")
    rw = roof_top(REAR_GLASS[0])[1][0]
    rings = []
    for f in [-1, -0.9, -0.6, -0.3, 0, 0.3, 0.6, 0.9, 1]:
        a = f * rw
        drop = 0.03 * f * f + (0.05 if abs(f) == 1 else 0.0)
        front, back = REAR_GLASS[0] - 0.2, REAR_GLASS[0] + 0.11
        zf, zb = UP(front) - drop, UP(REAR_GLASS[0]) - drop
        wedge = [(back - front, -0.03), (0.0, -0.004), (0.02, 0.012), (back - front, 0.02)]
        rings.append([P(front + dx, a, zf + (zb - zf) * dx / (back - front) + dz) for dx, dz in wedge])
    mesh.solid(rings, "Paint")
    # The wing: a flat-topped aerofoil on two swan-neck stands from the tailgate under the
    # glass, with square end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = REAR_GLASS[1] + 0.03, UP(REAR_GLASS[1] + 0.03)
    span = 0.84 * half_width(x0)
    chord, lift = 0.22, 0.17
    foil = [(chord, 0.018), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.026)]
    rings = [section(x0 - 0.06, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.5 * span
        stand = [(0.04, 0.0), (-0.01, 0.0), (-0.03, lift * 0.6), (0.0, lift + 0.01), (0.06, lift + 0.01), (0.02, lift * 0.6)]
        mesh.solid([section(x0, a - 0.006, zt - 0.01, stand), section(x0, a + 0.006, zt - 0.01, stand)], "Dark")
        plate = [(chord + 0.03, -0.035), (-0.01, -0.035), (-0.01, 0.065), (chord + 0.03, 0.065)]
        mesh.solid([section(x0 - 0.06, side * span - 0.004, zt + lift, plate), section(x0 - 0.06, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with four dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.03, LENGTH - 0.012
    half = half_width(x1) - 0.12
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
