"""The Vireo: a three-door hatch of the early nineties, shaped like the 1992-95 Civic EG
hatch (proportions and silhouette), with a nose, tail and lamps of its own.

    tools/models/build.sh vireo [--render DIR [--add-ons] [--views ...]]

The body is one loft: rings (cross-sections of the right half, the same points in each)
at stations along the car, from the nose's tip to the tail's. Each ring point follows its
own rule (heights from the profiles below, across from the plan), so the bands between
neighbouring ring points run the whole length (the floor, the sill, the crease, the belt,
the pillars, the roof) and the pieces are cut along bands and stations. Lamps, glass and
shut lines are decals cast onto it (`car.decal`).

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `vireo()`), kept as they are.
LENGTH = 4.07
HALF = 1.695 / 2
FRONT_OVERHANG = 0.85
WHEELBASE = 2.57
TRACK = (1.475, 1.465)
RADIUS = (0.289, 0.289)  # 185/60 R14
TIRE_WIDTH = (0.185, 0.185)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
FLOOR = 0.14

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`).
NOSE, NOSE_TAPER = 0.80, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.90, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.13, 0.45
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.07, 0.27

# Stations of the side view's corners.
SCREEN = (1.34, 2.12)  # windscreen: base, top (the roof's front)
REAR_GLASS = (3.62, 3.88)  # the roof's end, the glass's foot
BONNET = (0.145, 1.26)  # its front and rear edges
BUMPER_TOPS = (0.06, 3.99)  # where the bumpers' tops meet the nose and the tailgate
DOOR = (1.22, 2.45)
ROOF_HALF = 0.63  # half the roof's width at the glass's top
QUARTER_END = 3.48  # the side glass band ends here (the raked C pillar is drawn on it)

# The centreline's top: bumper, lamps, bonnet, windscreen, roof, rear glass, tailgate. The
# ends' tips are the bumpers' lower front edges, so their faces stand nearly upright.
UP = car.Curve([
    (0.0, 0.29), (0.004, 0.38), (0.012, 0.455), (0.03, 0.50), (0.06, 0.525),
    (0.085, 0.562), (0.115, 0.612), (0.145, 0.645), (0.19, 0.664), (0.35, 0.70),
    (0.6, 0.752), (0.9, 0.803), (1.15, 0.845), (1.30, 0.872), (SCREEN[0], 0.884),
    (1.6, 1.04), (1.85, 1.18), (2.0, 1.258), (SCREEN[1], 1.30), (2.3, 1.333),
    (2.6, 1.345), (3.0, 1.339), (3.3, 1.323), (3.5, 1.302), (REAR_GLASS[0], 1.285),
    (3.67, 1.22), (3.78, 1.075), (REAR_GLASS[1], 0.915), (3.92, 0.885),
    (3.95, 0.80), (3.975, 0.68), (BUMPER_TOPS[1], 0.605), (4.03, 0.59),
    (4.052, 0.57), (4.064, 0.53), (4.069, 0.43), (LENGTH, 0.33),
])
# The underside: the air dam, the floor, the rear valance.
LOW = car.Curve([
    (0.0, 0.29), (0.006, 0.255), (0.02, 0.238), (0.06, 0.228), (0.25, 0.215),
    (0.45, 0.20), (0.6, 0.17), (0.8, 0.145), (1.0, FLOOR), (3.3, FLOOR),
    (3.6, 0.20), (3.8, 0.245), (3.95, 0.262), (4.04, 0.27), (4.064, 0.285),
    (LENGTH, 0.33),
])
# The belt (the side glass's foot), rising a little to the rear, dipping into the tail.
BELT = car.Curve([
    (SCREEN[0], 0.86), (1.8, 0.895), (2.5, 0.918), (3.3, 0.933), (3.6, 0.934),
    (REAR_GLASS[1], 0.89),
])
# The side's crease and the bumpers' top line along the side.
CREASE = car.Curve([(0.5, 0.525), (3.8, 0.60)])


def P(x, a, z):
    """Blender's (X, Y, Z) of a point x behind the nose, a right of the middle, z up."""
    return (a, FRONT_OVERHANG + WHEELBASE / 2 - x, z)


def clamp(t):
    return min(max(t, 0.0), 1.0)


def lerp(a, b, t):
    return a + (b - a) * t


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
            out = max(out, 0.016 * (1 + math.cos(math.pi * d)) / 2)
    return out


def side_top(s):
    """The lower body's top edge at the side: the bonnet's and tailgate's edges, the belt
    along the greenhouse."""
    up = UP(s)
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        t = (s - SCREEN[0]) / (REAR_GLASS[1] - SCREEN[0])
        e0 = UP(SCREEN[0]) - 0.025 - BELT(SCREEN[0])
        e1 = UP(REAR_GLASS[1]) - 0.025 - BELT(REAR_GLASS[1])
        return BELT(s) + lerp(e0, e1, t)
    return max(up - 0.025 * fade(s), LOW(s))


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def deck_top(w):
    """The bonnet's (and tailgate's) top points from its edge in: (across, drop under the
    middle)."""
    return [(f * w, 0.03 * f * f) for f in (0.86, 0.80, 0.66, 0.51, 0.35, 0.18, 0.0)]


def roof_top(s, rear=False):
    rw = ROOF_HALF - 0.025 * clamp((s - 3.0) / 0.6)
    edge = 0.06 if rear else 0.03
    return [(rw, 0.07), (rw - edge, 0.04)] + [(f * rw, 0.03 * f * f) for f in (0.8, 0.6, 0.4, 0.2, 0.0)]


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
RING = 18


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
    for z in (prev, max(0.29, z3 + 0.035), max(CREASE(s), z3 + 0.055), top - 0.09, top - 0.028, top):
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6, z7, z8 = sides
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.025 + 0.7 * f, z4), (w + 0.3 * f, z5), (w - 0.022, z6),
        (w - 0.035, z7), (0.94 * w, z8),
    ]
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z8, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


def stations():
    xs = [0, 0.004, 0.01, 0.03, 0.045, BUMPER_TOPS[0], 0.085, 0.115, BONNET[0]]
    xs += [0.19, 0.26, 0.35, 0.43, DOOR[0], BONNET[1], 1.30]
    xs += [lerp(*SCREEN, i / 8) for i in range(9)]
    xs += [2.3, DOOR[1], 2.6, 2.85, 3.1, 3.3, 3.48]
    xs += [lerp(*REAR_GLASS, i / 8) for i in range(9)]
    xs += [3.91, 3.94, 3.97, BUMPER_TOPS[1], 4.02, 4.045, 4.058, 4.066, LENGTH]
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
    rings = [[P(*p) for p in ring(s)] for s in xs]
    for i in range(len(xs) - 1):
        xm = (xs[i] + xs[i + 1]) / 2
        a, b = rings[i], rings[i + 1]
        for k in range(RING - 1):
            quad = [a[k], a[k + 1], b[k + 1], b[k]]
            if car.normal(quad).length < 1e-9:
                continue
            name, tone, inside = classify(k, xm)
            mesh = pieces.mesh(name)
            mesh.both(quad, tone, inside)
    # The firewall, and a dashboard under the windscreen.
    fw = BONNET[1] + 0.03
    wall = [P(fw, 0, FLOOR), P(fw, 0.7, FLOOR), P(fw, 0.7, 0.8), P(fw, 0, 0.8)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.55, 0.36, 0.76), (0.72, 0.3, 0.16), "Trim")


def side_y(x):
    return P(x, 0, 0)[1]


def outline(x0, x1, lower, upper, steps=12):
    """A polygon in the side view (Blender Y, z) between stations x0 and x1, from the
    curves lower(x) and upper(x)."""
    xs = [lerp(x0, x1, i / steps) for i in range(steps + 1)]
    return [(side_y(x), lower(x)) for x in xs] + [(side_y(x), upper(x)) for x in reversed(xs)]


def strip(points, width):
    """A thin polygon along a 2D polyline."""
    left, right = [], []
    for i, p in enumerate(points):
        q0, q1 = points[max(i - 1, 0)], points[min(i + 1, len(points) - 1)]
        dx, dy = q1[0] - q0[0], q1[1] - q0[1]
        n = math.hypot(dx, dy) or 1.0
        ox, oy = -dy / n * width / 2, dx / n * width / 2
        left.append((p[0] + ox, p[1] + oy))
        right.append((p[0] - ox, p[1] - oy))
    return left + list(reversed(right))


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


# Views for decals: (origin, right, up) of the plane they're drawn in.
SIDE = ((0, 0, 0), (0, 1, 0), (0, 0, 1))  # from the right: (Blender Y, z)
FRONT = ((0, 0, 0), (-1, 0, 0), (0, 0, 1))  # from ahead: (-a, z)
REAR = ((0, 0, 0), (1, 0, 0), (0, 0, 1))  # from behind: (a, z)
TOP = ((0, 0, 0), (1, 0, 0), (0, 1, 0))  # from above: (a, Blender Y)


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # Side glass (the band itself is glass, single-sided, so it's seen through from the
    # cabin): a dark frame round it, a dark sail at its front (the mirror's foot), the
    # black B pillar, the quarter window ending in a raked C pillar (paint drawn over the
    # band's glass above the rake, glass drawn over the paint below it).
    c_top, c_foot = 3.30, 3.66  # the quarter window's rear edge, at its top and foot
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731

    def raked(x):
        if x <= c_top:
            return top(x)
        return min(top(x), lerp(top(c_top), belt(c_foot), (x - c_top) / (c_foot - c_top)))

    rim = 0.02
    paint("Shell", outline(c_top, QUARTER_END, raked, top, 8), SIDE, "Paint", 0.003, 0.1)
    paint("Shell", outline(QUARTER_END, c_foot - 0.01, belt, raked, 8), SIDE, "Glass", 0.003, 0.1)
    for piece, x0, x1 in (("Door.R", SCREEN[0] + 0.01, DOOR[1]), ("Shell", DOOR[1], c_foot)):
        paint(piece, outline(x0, x1, belt, lambda x: belt(x) + rim), SIDE, "Dark", 0.005, 0.1)
        paint(piece, outline(x0, min(x1, c_top), lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    rake = [(side_y(x), raked(x)) for x in [lerp(c_top, c_foot, i / 8) for i in range(9)]]
    paint("Shell", strip(rake, 2 * rim), SIDE, "Dark", 0.005, 0.1)
    paint("Door.R", outline(SCREEN[0] + 0.01, 1.52, belt, top, 6), SIDE, "Dark", 0.005, 0.1)
    paint("Door.R", outline(DOOR[1] - 0.045, DOOR[1], belt, top, 2), SIDE, "Dark", 0.005, 0.1)
    paint("Shell", outline(DOOR[1], DOOR[1] + 0.05, belt, top, 2), SIDE, "Dark", 0.005, 0.1)

    # The nose: slim, wide head lamps in dark housings under the bonnet's edge, their
    # outer ends rising round the corners, split into a main lamp and a narrow outer one;
    # between them a dark slot with a bar across and a small badge in its middle.
    housing = [(-0.225, 0.541), (-0.605, 0.543), (-0.655, 0.562), (-0.662, 0.604), (-0.625, 0.617), (-0.23, 0.617)]
    paint("Shell", housing, FRONT, "Dark", 0.003, 0.04)
    paint("Shell", [(-0.24, 0.548), (-0.555, 0.549), (-0.555, 0.611), (-0.245, 0.611)], FRONT, "Lamp", 0.005, 0.04)
    paint("Shell", [(-0.568, 0.551), (-0.60, 0.551), (-0.645, 0.567), (-0.65, 0.601), (-0.62, 0.61), (-0.568, 0.61)], FRONT, "Lamp", 0.005, 0.04)
    paint("Shell", [(0.0, 0.554), (-0.212, 0.554), (-0.212, 0.604), (0.0, 0.604)], FRONT, "Dark", 0.003, 0.05)
    paint("Shell", [(0.0, 0.576), (-0.205, 0.576), (-0.205, 0.583), (0.0, 0.583)], FRONT, "Paint", 0.005, 0.1)
    badge = [(0.0, 0.562), (-0.02, 0.568), (-0.03, 0.5795), (-0.02, 0.591), (0.0, 0.597)]
    paint("Shell", badge, FRONT, "Metal", 0.007, 0.05)
    # The bumper: a groove along it, the number plate's recess, a wide intake low under
    # it and dark vents in the corners with round-cornered fog lamps.
    paint("FrontBumper", strip([(0.0, 0.458), (-0.62, 0.458)], 0.01), FRONT, "Dark", 0.002, 0.1)
    paint("FrontBumper", [(0.0, 0.352), (-0.255, 0.352), (-0.26, 0.357), (-0.26, 0.437), (-0.255, 0.442), (0.0, 0.442)], FRONT, "Inside", 0.002, 0.08)
    paint("FrontBumper", [(0.0, 0.297), (-0.47, 0.297), (-0.43, 0.343), (0.0, 0.343)], FRONT, "Dark", 0.003, 0.06)
    paint("FrontBumper", [(-0.35, 0.36), (-0.57, 0.36), (-0.6, 0.437), (-0.35, 0.437)], FRONT, "Dark", 0.003, 0.05)
    paint("FrontBumper", [(-0.41, 0.378), (-0.52, 0.378), (-0.53, 0.388), (-0.53, 0.41), (-0.52, 0.42), (-0.41, 0.42)], FRONT, "Lamp", 0.005, 0.05)

    # The tail: the lamps wholly on the shell's corners (dark housings, two dark ribs
    # across, a white reversing bar along their foot); a black band across the tailgate
    # between them (on the hatch) with the glass panel low in it (the car's mark). The
    # bumper: a groove and the number plate's recess.
    hatch_edge = ring(3.93)[12][1]
    l0, l1 = hatch_edge + 0.008, 0.752
    paint("Shell", [(l0, 0.648), (l1, 0.636), (l1 + 0.004, 0.878), (l0, 0.878)], REAR, "Dark", 0.003, 0.04)
    paint("Shell", [(l0 + 0.008, 0.682), (l1 - 0.012, 0.672), (l1 - 0.008, 0.868), (l0 + 0.008, 0.868)], REAR, "TailLamp", 0.005, 0.04)
    paint("Shell", [(l0 + 0.008, 0.655), (l1 - 0.012, 0.645), (l1 - 0.012, 0.667), (l0 + 0.008, 0.677)], REAR, "Lamp", 0.005, 0.04)
    for z in (0.738, 0.805):
        paint("Shell", strip([(l0 + 0.008, z), (l1 - 0.01, z - 0.004)], 0.006), REAR, "Dark", 0.007, 0.05)
    paint("Hatch", [(0.0, 0.655), (hatch_edge - 0.008, 0.652), (hatch_edge - 0.008, 0.878), (0.0, 0.878)], REAR, "Dark", 0.003, 0.05)
    paint("Hatch", [(0.0, 0.69), (0.455, 0.69), (0.46, 0.695), (0.46, 0.84), (0.455, 0.845), (0.0, 0.845)], REAR, "Glass", 0.005, 0.05)
    paint("RearBumper", strip([(0.0, 0.535), (0.72, 0.535)], 0.01), REAR, "Dark", 0.002, 0.1)
    paint("RearBumper", [(0.0, 0.392), (0.255, 0.392), (0.26, 0.397), (0.26, 0.497), (0.255, 0.502), (0.0, 0.502)], REAR, "Inside", 0.002, 0.08)

    # Door handles: dark pulls under the belt near the door's rear edge.
    handle = [(side_y(2.385), 0.828), (side_y(2.265), 0.828), (side_y(2.26), 0.838), (side_y(2.265), 0.848), (side_y(2.385), 0.848)]
    paint("Door.R", handle, SIDE, "Dark", 0.003, 0.1)
    # The cowl's dark grille and the wipers parked at the windscreen's foot.
    cowl = [(0.0, side_y(1.272)), (0.6, side_y(1.272)), (0.6, side_y(1.316)), (0.0, side_y(1.318))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)
    for a0, a1, x0, x1 in ((0.06, 0.6, 1.375, 1.40),):
        paint("Shell", strip([(a0, side_y(x0)), (a1, side_y(x1))], 0.012), TOP, "Dark", 0.008, 0.1)

    # Shut lines: the doors' edges, the bumpers' tops along the sides, the bonnet's and the
    # hatch's edges.
    line = 0.007
    for x in DOOR:
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), CREASE(x)) for x in (0.12, 0.25, 0.4, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), CREASE(x)) for x in (ARCH_ENDS[1] - 0.01, 3.85, 3.93)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(BONNET[0] + 0.01, BONNET[1], i / 12) for i in range(13)]
    edge = [(ring(x)[PILLAR][1], side_y(ring(x)[PILLAR][0])) for x in xs]
    paint("Bonnet", strip(edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(REAR_GLASS[1], BUMPER_TOPS[1], i / 8) for i in range(9)]
    side = [(p[1], p[2]) for p in (ring(x)[12] for x in xs)]
    paint("Hatch", strip(side + [(0.0, side[-1][1])], line), REAR, "Dark", 0.002, 0.03)


def car_clip(polygon, value, keep_above):
    """`polygon` (2D) cut at s = value, the part beyond it (keep_above) or before."""
    return car._clip(polygon, 0, value, keep_above)


def section(x, a, z, profile):
    """A ring of Blender points across the car at `a`: `profile` as (along, up) offsets
    from (x, z), counter-clockwise seen from the right (+X: forward is right)."""
    return [P(x + dx, a, z + dz) for dx, dz in profile]


def mirror(pieces):
    """The door mirror: a rounded pod on a short dark stalk from the sail at the door
    glass's front corner, its glass facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = 1.475, side_top(1.43) + 0.058
    base = ring(1.43)[BELT_POINT][1]

    def pod(s):
        # Seen from the side: a rounded front, a flat back (the glass).
        hl, hh = 0.056 * (1 - 0.2 * s), 0.036 * (1 - 0.15 * s)
        return [(0.9 * hl, -hh), (-0.45 * hl, -hh), (-hl, -0.45 * hh), (-hl, 0.45 * hh), (-0.45 * hl, hh), (0.9 * hl, hh)]

    stalk = [(0.02, -0.012), (-0.03, -0.012), (-0.03, 0.006), (0.02, 0.006)]
    mesh.solid([section(x, base - 0.01, z - 0.03, stalk), section(x + 0.005, base + 0.045, z - 0.012, stalk)], "Dark")
    rings = [section(x, base + 0.03 + 0.12 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.7, dz * 0.6) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.165, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.04, base + 0.14
    back = x + 0.9 * 0.056 * 0.85 + 0.003
    glass = [P(back, a0, z - 0.029), P(back, a1, z - 0.026), P(back, a1, z + 0.026), P(back, a0, z + 0.029)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the bumper standing out round the nose to the arches,
    # its edge turned down a little, dark underneath.
    plan = [(0.0 + shift(0.0, f) - 0.035, f * (half_width(0.0) + 0.005)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) + 0.012) for s in (0.15, 0.25, 0.35, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.5) - 0.06), (0.25, half_width(0.25) - 0.1), (0.14, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], 0.232, 0.244, "Paint", "Dark")
    front = plan[:7]
    for p, q in zip(front, front[1:]):
        lip = [P(p[0], p[1], 0.232), P(q[0], q[1], 0.232), P(q[0], q[1], 0.212), P(p[0], p[1], 0.212)]
        pieces.face("FrontLip", lip, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a wedge along each sill between the arches, standing out and down.
    profile = [(-0.03, 0.135), (0.012, 0.13), (0.035, 0.16), (0.022, 0.255), (-0.01, 0.29)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, half_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Roof spoiler: a wedge along the roof's rear edge, following its crown, overhanging
    # the rear glass, its ends turned down.
    mesh = pieces.whole("RearSpoiler")
    rw = roof_top(REAR_GLASS[0])[1][0]
    rings = []
    for f in [-1, -0.9, -0.6, -0.3, 0, 0.3, 0.6, 0.9, 1]:
        a = f * rw
        drop = 0.03 * f * f + (0.02 if abs(f) == 1 else 0.0)
        front, back = REAR_GLASS[0] - 0.24, REAR_GLASS[0] + 0.07
        zf, zb = UP(front) - drop, UP(REAR_GLASS[0]) - drop
        wedge = [(back - front, -0.015), (0.0, -0.004), (0.02, 0.012), (back - front, 0.03)]
        rings.append([P(front + dx, a, zf + (zb - zf) * dx / (back - front) + dz) for dx, dz in wedge])
    mesh.solid(rings, "Paint")
    # The wing: an aerofoil on two stands from the tailgate's top, with end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = REAR_GLASS[1] + 0.005, UP(REAR_GLASS[1] + 0.005)
    span = 0.86 * half_width(x0)
    chord, lift = 0.24, 0.16
    foil = [(chord, 0.022), (chord * 0.5, -0.004), (0.0, 0.0), (0.03, 0.02), (chord * 0.5, 0.028)]
    rings = [section(x0 - 0.02, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.55 * span
        stand = [(0.05, 0.0), (-0.01, 0.0), (0.06, lift + 0.01), (0.11, lift + 0.01)]
        mesh.solid([section(x0, a - 0.006, zt - 0.01, stand), section(x0, a + 0.006, zt - 0.01, stand)], "Dark")
        plate = [(chord + 0.03, -0.03), (-0.02, -0.01), (-0.01, 0.06), (chord + 0.04, 0.09)]
        mesh.solid([section(x0 - 0.02, side * span - 0.004, zt + lift, plate), section(x0 - 0.02, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.03, LENGTH - 0.01
    half = half_width(x1) - 0.1
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.03) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.42, -0.21, 0.0, 0.21, 0.42):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.07), (0.04, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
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
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"])
