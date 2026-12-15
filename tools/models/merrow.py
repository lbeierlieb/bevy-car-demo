"""The Merrow: an open two-seater of the early nineties built round a V10, shaped like the
1992-95 Viper RT/10 roadster (proportions and silhouette: a very long, low bonnet with a
bulge down its middle between high wing crowns, the cockpit set far back behind a low,
raked windscreen, big haunches over the rear wheels, a short tail, side pipes under the
doors, no roof), with a nose, tail and lamps of its own.

    tools/models/build.sh merrow [--render DIR [--add-ons] [--views ...]]

Built as the Vireo is (see `vireo.py`): one loft of rings at stations from the nose's tip
to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, vents and shut lines cast on as decals (`car.decal`). Open: through the
cockpit the rings' top points run down the doors' inner walls into the tub (floor,
tunnel) instead of across a deck; the windscreen, its frame and the sports bar are
solids of their own.

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `merrow()`), kept as they are.
LENGTH = 4.45
HALF = 1.92 / 2
FRONT_OVERHANG = 0.95
WHEELBASE = 2.44
TRACK = (1.52, 1.54)
RADIUS = (0.3259, 0.3332)  # 275/40 R17, 335/35 R17
TIRE_WIDTH = (0.275, 0.335)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
FLOOR = 0.12

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`): a round nose, a round tail. The doors sit a little
# in from the wings and haunches (a waist).
NOSE, NOSE_TAPER = 0.76, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.90, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.22, 0.6
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.10, 0.32
WAIST, WAIST_AT, WAIST_LENGTH = 0.022, 2.3, 0.85

# Stations of the side view's corners.
BUMPER_TOPS = (0.14, 4.425)  # where the bumpers' tops meet the nose and the tail
BONNET = (0.44, 1.80)  # its front and rear edges
SCREEN = (1.88, 2.36)  # the windscreen's foot on the cowl (middle), its top
TUB = (1.92, 3.16)  # the cockpit: from behind the windscreen's foot to behind the seats
BAR = 3.215  # the sports bar
BOOT = (3.40, 4.335)  # the boot lid's front and rear edges
DOOR = (1.70, 2.84)

# The centreline's top: bumper, lamps, bonnet (its bulge's top), cowl, the doors' tops
# through the cockpit, the rear deck and boot lid, the tail. The ends' tips are the
# bumpers' lower edges.
UP = car.Curve([
    (0.0, 0.19), (0.008, 0.24), (0.025, 0.29), (0.05, 0.335), (0.09, 0.385),
    (BUMPER_TOPS[0], 0.43), (0.20, 0.478), (0.28, 0.53), (0.36, 0.568), (BONNET[0], 0.588),
    (0.55, 0.625), (0.8, 0.69), (1.1, 0.738), (1.4, 0.778),
    (1.65, 0.806), (BONNET[1], 0.82), (SCREEN[0], 0.828), (2.2, 0.835), (2.8, 0.85),
    (TUB[1], 0.875), (BOOT[0], 0.89), (3.8, 0.902), (4.1, 0.902), (4.22, 0.893),
    (4.29, 0.877), (BOOT[1], 0.852), (4.37, 0.815), (4.40, 0.75), (BUMPER_TOPS[1], 0.665),
    (4.438, 0.60), (4.446, 0.52), (4.449, 0.45), (LENGTH, 0.40),
])
# The underside: the chin, the floor, the rear valance.
LOW = car.Curve([
    (0.0, 0.19), (0.008, 0.162), (0.03, 0.148), (0.15, 0.138), (0.5, 0.13),
    (0.9, FLOOR), (3.45, FLOOR), (3.8, 0.17), (4.1, 0.25), (4.3, 0.31), (4.42, 0.35),
    (4.445, 0.38), (LENGTH, 0.40),
])
# The shoulder (the side's top edge): the wing crowns over the front wheels a little over
# the bonnet's middle, the doors' tops through the cockpit, the haunches rising high over
# the rear wheels and falling into the tail.
SHOULDER = car.Curve([
    (BONNET[0], 0.618), (0.6, 0.69), (0.95, 0.75), (1.3, 0.787), (1.6, 0.81),
    (SCREEN[0], 0.83), (2.3, 0.84), (2.75, 0.848), (2.95, 0.862), (3.15, 0.895),
    (3.35, 0.932), (3.55, 0.948), (3.8, 0.946), (4.05, 0.93), (4.22, 0.902),
    (BOOT[1], 0.856),
])
# The bumpers' top line along the sides.
CREASE = car.Curve([(0.5, 0.42), (4.0, 0.52)])

# The cockpit: the opening's half-width at the doors' inner walls, the tub's floor and the
# tunnel down its middle.
OPEN = 0.66
TUB_FLOOR = 0.15
TUNNEL = (0.10, 0.40)  # half its width at the top, its height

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
    """The side's half-width: `half_width` less the waist along the doors."""
    d = abs(s - WAIST_AT) / WAIST_LENGTH
    return half_width(s) - (WAIST * (1 + math.cos(math.pi * d)) / 2 if d < 1 else 0.0)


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
    """The arches' lips stand out, the rear ones more (the haunches)."""
    out = 0.0
    for axle, (most, reach) in enumerate([(0.014, 0.55), (0.02, 0.65)]):
        d = abs(s - AXLES[axle]) / reach
        if d < 1:
            out = max(out, most * (1 + math.cos(math.pi * d)) / 2)
    return out


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def in_tub(s):
    return TUB[0] <= s <= TUB[1]


def middle(s):
    """1 between the bonnet's front and the boot lid's rear edge, easing to 0 at the ends,
    where the shoulder runs into the nose's and tail's tops."""
    return smooth((s - 0.2) / 0.3) * (1 - smooth((s - 4.22) / 0.15))


def side_top(s):
    """The lower body's top edge at the side: the shoulder, the doors' tops through the
    cockpit."""
    if in_tub(s):
        return SHOULDER(s)
    end = UP(s) - 0.02 * fade(s)
    return max(lerp(end, SHOULDER(s), middle(s)), LOW(s))


# The deck's top points from the shoulder in, as parts of the half-width.
TOP_F = (0.86, 0.74, 0.62, 0.48, 0.34, 0.20, 0.08, 0.0)


def bulge_valley(s):
    """How deep the valleys either side of the bonnet's bulge are at s."""
    return 0.045 * smooth((s - 0.45) / 0.35) * (1 - smooth((s - 1.55) / 0.3))


def deck_points(s, w, top, up):
    """The bonnet's (and the rear deck's) top points: rising from the middle (the bulge's
    top on the bonnet) to the shoulder, with a valley either side of the bulge."""
    valley = bulge_valley(s)
    points = []
    for f in TOP_F:
        g = f / 0.94
        h = smooth((g - 0.3) / 0.7)
        dip = max(0.0, 1 - ((g - 0.48) / 0.2) ** 2)
        points.append((f * w, up + (top - up) * h - valley * dip))
    return points


def tub_points(s, top):
    """Through the cockpit: over the door's top, round its rim and down its inner wall to
    the tub's floor and over the tunnel. Over the rear wheels the wall's foot comes in
    round the wheel's well."""
    a_low, z_low = OPEN - 0.012, TUB_FLOOR + 0.06
    arch = arch_at(s)
    if arch and arch[0] == 1:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        well = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        a_low, z_low = min(a_low, well - 0.012), max(z_low, over + 0.015)
    return [
        (0.80, top - 0.008), (OPEN + 0.012, top - 0.026), (OPEN, top - 0.11),
        (a_low, z_low), (a_low - 0.04, TUB_FLOOR), (TUNNEL[0] + 0.05, TUB_FLOOR),
        (TUNNEL[0], TUNNEL[1]), (0.0, TUNNEL[1] + 0.012),
    ]


# Ring points (their places in a ring) and the bands between them (band k: points k, k+1).
WELL_TOP, ROCKER, CREASE_POINT, SHOULDER_POINT = 4, 6, 7, 10
CUT = 12  # the bonnet's and boot lid's edge (the wings' crowns outside it)
RIM = 12  # in the cockpit: the doors' rim, the inner wall from here in


def ring(s):
    """The right half's section at station s, (x, a, z) from the floor's middle round the
    side to the top's middle."""
    w = body_width(s)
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
    for z in (prev, max(0.30, z3 + 0.035), max(CREASE(s), z3 + 0.055), top - 0.10, top - 0.03, top):
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6, z7, z8 = sides
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.025 + 0.7 * f, z4), (w + 0.4 * f, z5), (w - 0.012, z6),
        (w - 0.03, z7), (0.94 * w, z8),
    ]
    if in_tub(s):
        points += tub_points(s, top)
    else:
        k = fade(s)
        for a, z in deck_points(s, w, top, up):
            points.append((a, max(lerp(up, z, k), lo, min(z8, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


STEP = 0.004  # the tub's front and rear walls: a ring just outside each end


def stations():
    xs = [0, 0.008, 0.025, 0.05, 0.09, BUMPER_TOPS[0], 0.20, 0.28, 0.36, BONNET[0]]
    xs += [0.5, 0.62, 0.75, 1.45, 1.6, 1.68, DOOR[0], BONNET[1], SCREEN[0]]
    xs += [TUB[0] - STEP, TUB[0], 2.05, 2.2, 2.35, 2.5, 2.65, DOOR[1], 2.95, TUB[1], TUB[1] + STEP]
    xs += [3.3, BOOT[0], 3.9, 4.0, 4.1, 4.18, 4.24, 4.29, BOOT[1], 4.37, 4.40]
    xs += [BUMPER_TOPS[1], 4.438, 4.446, 4.449, LENGTH]
    # Round the arches, but not crowding the stations above; their edges in pairs, one
    # just outside, one just in.
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        arch = [AXLES[axle] - (r - 1e-4) + 2 * (r - 1e-4) * i / 10 for i in range(11)]
        xs += [x for x in arch[1:-1] if min(abs(x - y) for y in xs) > 0.03]
        xs += [arch[0], arch[-1], AXLES[axle] - r - 1e-3, AXLES[axle] + r + 1e-3]
    return sorted(set(round(x, 5) for x in xs))


ARCH_ENDS = (AXLES[0] + RADIUS[0] + ARCH_CLEARANCE, AXLES[1] + RADIUS[1] + ARCH_CLEARANCE)
ARCH_STARTS = (AXLES[0] - RADIUS[0] - ARCH_CLEARANCE, AXLES[1] - RADIUS[1] - ARCH_CLEARANCE)


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k in (3, 4):
        return "Shell", "Dark", None  # the wells
    if TUB[0] - STEP < xm < TUB[0] and k >= RIM:
        return "Shell", "Trim", "Inside"  # the tub's front wall, the bay's behind it
    if TUB[1] < xm < TUB[1] + STEP and k >= RIM:
        return "Shell", "Trim", "Trim"  # the tub's rear wall
    if in_tub(xm):
        door = DOOR[0] <= xm < DOOR[1]
        if k >= RIM + 3:
            return "Shell", "Carpet", None  # the floor and tunnel
        if k >= RIM:
            # The inner walls: the door's down to its foot, the sill's under it.
            return ("Door.R" if door and k < RIM + 2 else "Shell"), "Trim", None
        if door and k >= ROCKER:
            return "Door.R", "Paint", "Trim"
        return "Shell", "Paint", "Trim"
    if xm < BUMPER_TOPS[0] or (xm < ARCH_STARTS[0] and k < CREASE_POINT):
        return "FrontBumper", "Paint", "Inside"
    if xm > BUMPER_TOPS[1] or (xm > ARCH_ENDS[1] and k < CREASE_POINT):
        return "RearBumper", "Paint", "Inside"
    if xm < BONNET[0] or xm > BOOT[1]:
        return "Shell", "Paint", "Inside"
    if k >= CUT and xm < BONNET[1]:
        return "Bonnet", "Paint", "Inside"
    if k >= CUT and BOOT[0] <= xm:
        return "Hatch", "Paint", "Trim"
    if DOOR[0] <= xm < DOOR[1] and ROCKER <= k < SHOULDER_POINT:
        return "Door.R", "Paint", "Trim"
    if xm < DOOR[0] and 5 <= k < CUT:
        return "Fender.R", "Paint", "Inside"
    return "Shell", "Paint", "Inside"


def body(pieces):
    xs = stations()
    car.loft(pieces, [[P(*p) for p in ring(s)] for s in xs], xs, classify)


def top_at(s, a):
    """The body's top at station s, a across (the deck, or the door's top in the
    cockpit), from the ring's points from the shoulder in."""
    points = ring(s)[SHOULDER_POINT:]
    for p, q in zip(points, points[1:]):
        if q[1] <= a <= p[1]:
            return lerp(p[2], q[2], (p[1] - a) / max(p[1] - q[1], 1e-9))
    return points[-1][2]


def tube(mesh, path, width, height, tone, up=(0.0, 0.0, 1.0)):
    """A solid of a rectangular section (`width` across the path's turn, `height` along
    `up` squared to it) along a polyline of Blender points, its ends capped."""
    from mathutils import Vector

    up = Vector(up)
    rings = []
    for i, p in enumerate(path):
        p = Vector(p)
        q0, q1 = Vector(path[max(i - 1, 0)]), Vector(path[min(i + 1, len(path) - 1)])
        t = (q1 - q0).normalized()
        side = t.cross(up)
        if side.length < 1e-6:
            side = t.cross(Vector((0.0, 1.0, 0.0)))
        side.normalize()
        n = side.cross(t).normalized()
        hw, hh = side * (width / 2), n * (height / 2)
        rings.append([tuple(p - hw - hh), tuple(p - hw + hh), tuple(p + hw + hh), tuple(p + hw - hh)])
    mesh.solid(rings, tone)


# The windscreen: its foot along the cowl and the doors' tops, its top edge, as (station,
# across, height) of their middles and ends.
SCREEN_FOOT_HALF, SCREEN_TOP_HALF = 0.78, 0.655
SCREEN_TOP_Z = 1.115


def screen_point(t, g):
    """A point of the windscreen's glass: t from its foot (0) to its top (1), g from the
    middle (0) to its side (1)."""
    xf = SCREEN[0] + 0.09 * g * g
    af = g * SCREEN_FOOT_HALF
    zf = top_at(xf, af) + 0.004
    xt = SCREEN[1] + 0.07 * g * g
    at = g * SCREEN_TOP_HALF
    zt = SCREEN_TOP_Z - 0.03 * g * g
    # The glass bows out a little between foot and top.
    bow = 0.012 * math.sin(math.pi * t)
    return (lerp(xf, xt, t) - bow, lerp(af, at, t), lerp(zf, zt, t) + 0.6 * bow)


def screen(pieces):
    """The windscreen (single-sided glass), its dark frame (the pillars and the header)
    and a seal along its foot."""
    rows, cols = 5, 7
    grid = [[screen_point(i / rows, j / cols) for j in range(cols + 1)] for i in range(rows + 1)]
    for i in range(rows):
        for j in range(cols):
            quad = [P(*grid[i][j]), P(*grid[i][j + 1]), P(*grid[i + 1][j + 1]), P(*grid[i + 1][j])]
            pieces.face("Shell", quad, (0, 1, 0.6), "Glass")
    mesh = pieces.mesh("Shell")
    # The pillar along the glass's side, a little out from it, from the door's top.
    pillar = [screen_point(i / rows, 1.0) for i in range(rows + 1)]
    pillar = [P(x + 0.004, a + 0.016, z) for x, a, z in pillar]
    pillar[0] = (pillar[0][0], pillar[0][1], pillar[0][2] - 0.02)
    tube(mesh, pillar, 0.045, 0.035, "Dark")
    # The header across the top, from the middle round to the pillar's top.
    header = [screen_point(1.0, j / cols) for j in range(cols + 1)]
    header = [P(x + 0.012, a, z + 0.012) for x, a, z in header]
    header[0] = (0.0, header[0][1], header[0][2])
    tube(mesh, header + [pillar[-1]], 0.04, 0.025, "Dark", up=(0.0, 0.6, 0.8))


def sports_bar(pieces):
    """The sports bar behind the seats: a broad hoop from the deck either side, its top
    over the headrests; in the paint, a dark pad along its top."""
    mesh = pieces.mesh("Shell")
    z0 = top_at(BAR, 0.62) - 0.02
    path = [(0.63, z0), (0.62, 0.92), (0.59, 1.0), (0.52, 1.045), (0.36, 1.06), (0.0, 1.065)]
    tube(mesh, [P(BAR, a, z) for a, z in path], 0.06, 0.15, "Paint", up=(0.0, 1.0, 0.0))
    pad = [(0.5, 1.072), (0.36, 1.087), (0.0, 1.092)]
    tube(mesh, [P(BAR + 0.01, a, z) for a, z in pad], 0.02, 0.1, "Dark", up=(0.0, 1.0, 0.0))


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP
# From ahead and above (the nose's sloping top, where the lamps are): (-a, along the slope).
NOSE_SLOPE = math.radians(55)
NOSE_VIEW = ((0, 0, 0), (-1, 0, 0), (0, -math.cos(NOSE_SLOPE), math.sin(NOSE_SLOPE)))


def nose_view(a, x):
    """A point a across and at station x of the nose's sloping top (its height on the
    middle's profile), in `NOSE_VIEW`'s plane."""
    return (-a, -math.cos(NOSE_SLOPE) * side_y(x) + math.sin(NOSE_SLOPE) * UP(x))


def oval(cx, cz, rx, rz, n=16, power=2.0):
    """A rounded shape (a superellipse: 2 an ellipse, more squarer)."""
    out = []
    for i in range(n):
        t = 2 * math.pi * i / n
        c, s = math.cos(t), math.sin(t)
        out.append((cx + rx * math.copysign(abs(c) ** (2 / power), c), cz + rz * math.copysign(abs(s) ** (2 / power), s)))
    return out


def half_oval(cz, rx, rz, n=12, power=2.0, sign=-1):
    """The right half of a rounded shape on the middle (`oval`), as a view has it: from
    its foot round its side (`sign` across) to its top."""
    out = []
    for i in range(n + 1):
        t = -math.pi / 2 + math.pi * i / n
        c, s = math.cos(t), math.sin(t)
        out.append((sign * rx * abs(c) ** (2 / power), cz + rz * math.copysign(abs(s) ** (2 / power), s)))
    return out


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    def nose(points):
        return [nose_view(a, x) for a, x in points]

    # The nose: long head lamps under clear covers in the nose's sloping top at its
    # corners, between the bumper and the bonnet's edge, narrow inboard and swept round
    # and back along the wing, in dark housings; two round lamps in each.
    lamp = [(0.25, 0.205), (0.36, 0.18), (0.50, 0.185), (0.60, 0.215), (0.655, 0.27), (0.65, 0.36), (0.615, 0.41), (0.53, 0.405), (0.40, 0.335), (0.28, 0.265)]

    def inset(points, by):
        ca, cx = 0.47, 0.29
        return [(ca + (a - ca) * (1 - by), cx + (x - cx) * (1 - by)) for a, x in points]

    paint("Shell", nose(lamp), NOSE_VIEW, "Dark", 0.003, 0.03)
    paint("Shell", nose(inset(lamp, 0.07)), NOSE_VIEW, "Glass", 0.0045, 0.03)
    paint("Shell", nose(inset(lamp, 0.2)), NOSE_VIEW, "Lamp", 0.006, 0.03)
    paint("Shell", nose(strip([(0.40, 0.24), (0.56, 0.36)], 0.012)), NOSE_VIEW, "Dark", 0.0075, 0.03)
    # Between them a slim dark slot over the bumper, a badge on the nose behind it.
    slot = [(0.0, 0.155), (0.17, 0.158), (0.195, 0.168), (0.17, 0.178), (0.0, 0.18)]
    paint("Shell", nose(slot), NOSE_VIEW, "Dark", 0.003, 0.04)
    badge = [(-a, x) for a, x in half_oval(0.25, 0.032, 0.026)]
    paint("Shell", nose(badge), NOSE_VIEW, "Metal", 0.006, 0.03)
    # The bumper: a wide, rounded mouth low in its face, a bar across it carrying the
    # number plate's recess, round turn lamps at its ends.
    mouth = half_oval(0.29, 0.6, 0.085, 20, 3.4)
    paint("FrontBumper", mouth, FRONT, "Dark", 0.003, 0.04)
    plate = [(0.0, 0.238), (-0.252, 0.238), (-0.258, 0.244), (-0.258, 0.324), (-0.252, 0.33), (0.0, 0.33)]
    paint("FrontBumper", plate, FRONT, "Inside", 0.008, 0.08)
    paint("FrontBumper", oval(-0.655, 0.335, 0.03, 0.026, 12), FRONT, "Dark", 0.003, 0.03)
    paint("FrontBumper", oval(-0.655, 0.335, 0.021, 0.018, 12), FRONT, "Lamp", 0.005, 0.03)

    # The wings: three long gills behind the front wheels, raked back, dark slots with
    # the paint between them.
    for i, z in enumerate((0.48, 0.535, 0.59)):
        x0, x1 = ARCH_ENDS[0] + 0.05 + 0.01 * i, DOOR[0] - 0.05 - 0.012 * i
        gill = [(side_y(x0), z - 0.012), (side_y(x1 - 0.03), z - 0.015), (side_y(x1), z + 0.004), (side_y(x1 - 0.035), z + 0.016), (side_y(x0 + 0.02), z + 0.014)]
        paint("Fender.R", gill, SIDE, "Dark", 0.003, 0.05)
    # The bonnet: a pair of dark louvred vents either side of the bulge over the engine.
    for j in range(4):
        y0 = side_y(1.12 + 0.07 * j)
        vent = [(0.20, y0), (0.37, y0 - 0.006), (0.37, y0 - 0.034), (0.20, y0 - 0.04)]
        paint("Bonnet", vent, TOP, "Dark", 0.004, 0.06)

    # The side pipes' place: a dark recess along the sill under the doors (the pipes,
    # `mechanicals.rs`, run in front of it) under a metal heat shield.
    pipe = (AXLES[1] - RADIUS[1] - 0.07 - 1.0, AXLES[1] - RADIUS[1] - 0.07 - 0.06)
    recess = [(side_y(pipe[0] - 0.04), 0.165), (side_y(pipe[1] + 0.02), 0.165), (side_y(pipe[1] + 0.02), 0.268), (side_y(pipe[0] - 0.04), 0.268)]
    paint("Shell", recess, SIDE, "Dark", 0.003, 0.1)
    shield = [(side_y(pipe[0] + 0.02), 0.272), (side_y(pipe[1]), 0.272), (side_y(pipe[1] - 0.02), 0.296), (side_y(pipe[0] + 0.05), 0.296)]
    paint("Shell", shield, SIDE, "Metal", 0.005, 0.1)

    # The tail: slim lamps across the tail's top corners under the boot lid's edge, in
    # dark housings, a reversing lamp in each inboard end; between them a dark panel with
    # a badge.
    zt0, zt1 = 0.705, 0.80
    housing = [(0.20, zt0), (0.70, zt0), (0.735, zt0 + 0.03), (0.725, zt1 - 0.012), (0.70, zt1), (0.20, zt1)]
    paint("Shell", housing, REAR, "Dark", 0.003, 0.03)
    paint("Shell", [(0.0, zt0 + 0.01), (0.2, zt0 + 0.01), (0.2, zt1 - 0.01), (0.0, zt1 - 0.01)], REAR, "Dark", 0.003, 0.05)
    for cx in (0.46, 0.63):
        paint("Shell", oval(cx, 0.752, 0.075, 0.034, 16, 3.0), REAR, "TailLamp", 0.005, 0.03)
    paint("Shell", oval(0.29, 0.752, 0.055, 0.03, 16, 3.0), REAR, "Lamp", 0.005, 0.03)
    paint("Shell", half_oval(0.752, 0.03, 0.017, sign=1), REAR, "Metal", 0.006, 0.03)
    # The bumper: the number plate's recess, reflectors at its corners, a dark valance
    # along its foot.
    plate = [(0.0, 0.47), (0.172, 0.47), (0.18, 0.478), (0.18, 0.592), (0.172, 0.60), (0.0, 0.60)]
    paint("RearBumper", plate, REAR, "Inside", 0.002, 0.08)
    paint("RearBumper", [(0.50, 0.55), (0.66, 0.55), (0.66, 0.572), (0.50, 0.572)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.405), (0.56, 0.405), (0.60, 0.43), (0.0, 0.43)], REAR, "Dark", 0.003, 0.08)

    # A cowl strip along the windscreen's foot, the wiper parked on it.
    cowl = [(0.0, side_y(BONNET[1] + 0.012)), (0.70, side_y(BONNET[1] + 0.012)), (0.70, side_y(SCREEN[0] - 0.006)), (0.0, side_y(SCREEN[0] - 0.006))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.08)
    paint("Shell", strip([(0.06, side_y(1.855)), (0.55, side_y(1.865))], 0.012), TOP, "Dark", 0.007, 0.1)

    # Shut lines: the doors' edges, the bumpers' tops along the sides, the bonnet's and
    # the boot lid's edges.
    line = 0.007
    for x, top in ((DOOR[0], side_top(DOOR[0]) - 0.004), (DOOR[1], side_top(DOOR[1]) - 0.004)):
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), top)], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), CREASE(x)) for x in (0.12, 0.2, 0.3, 0.45, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), CREASE(x)) for x in (ARCH_ENDS[1] - 0.01, 4.1, 4.25, 4.35)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(BONNET[0] + 0.012, BONNET[1], i / 16) for i in range(17)]
    edge = [(ring(x)[CUT][1], side_y(ring(x)[CUT][0])) for x in xs]
    paint("Bonnet", strip([(0.0, edge[0][1])] + edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(BOOT[0] + 0.01, BOOT[1] - 0.012, i / 12) for i in range(13)]
    edge = [(ring(x)[CUT][1], side_y(ring(x)[CUT][0])) for x in xs]
    paint("Hatch", strip([(0.0, edge[0][1])] + edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)


def mirror(pieces):
    """The door mirror: a rounded pod on a dark stalk from the door's top just behind the
    windscreen's pillar, its glass facing back."""
    mesh = pieces.mesh("Mirror.R")
    x = SCREEN[0] + 0.24
    base = 0.86
    z = top_at(x, base) + 0.085

    def pod(s):
        hl, hh = 0.06 * (1 - 0.15 * s), 0.04 * (1 - 0.12 * s)
        return [(0.75 * hl, -hh), (-0.6 * hl, -hh), (-hl, -0.3 * hh), (-0.8 * hl, 0.6 * hh), (-0.3 * hl, hh), (0.75 * hl, hh)]

    tube(mesh, [P(x + 0.02, base - 0.02, z - 0.09), P(x + 0.01, base + 0.03, z - 0.03), P(x, base + 0.05, z)], 0.025, 0.02, "Dark")
    rings = [section(x, base + 0.04 + 0.12 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.75, dz * 0.7) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.17, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.05, base + 0.15
    back = x + 0.75 * 0.06 * 0.85 + 0.003
    glass = [P(back, a0, z - 0.03), P(back, a1, z - 0.027), P(back, a1, z + 0.027), P(back, a0, z + 0.03)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the chin standing out round the nose to the arches, a
    # raised edge along its front, dark underneath.
    z0 = LOW(0.06) - 0.01
    plan = [(0.0 + shift(0.0, f) - 0.045, f * (half_width(0.0) + 0.01)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) + 0.012) for s in (0.18, 0.32, 0.45, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.55) - 0.08), (0.3, half_width(0.3) - 0.13), (0.17, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    front = plan[:7]
    for p, q in zip(front, front[1:]):
        fence = [P(p[0], p[1], z0), P(q[0], q[1], z0), P(q[0], q[1], z0 + 0.02), P(p[0], p[1], z0 + 0.02)]
        pieces.face("FrontLip", fence, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a blade along the sill's foot under the side pipes, rising to a full
    # sill cover ahead of them and just behind them, by the arches.
    pipe = (AXLES[1] - RADIUS[1] - 0.07 - 1.0, AXLES[1] - RADIUS[1] - 0.07 - 0.06)
    xs = [ARCH_ENDS[0] + 0.01, ARCH_ENDS[0] + 0.2, pipe[0] - 0.12, pipe[0] - 0.04]
    xs += [lerp(pipe[0] + 0.02, pipe[1] - 0.02, i / 4) for i in range(5)]
    xs += [pipe[1] + 0.02, ARCH_STARTS[1] - 0.01]
    rings = []
    for x in xs:
        tall = x < pipe[0] - 0.03 or x > pipe[1] + 0.01
        top = 0.30 if tall else 0.145
        w = body_width(x)
        profile = [(-0.03, 0.10), (0.025, 0.10), (0.03, 0.125), (0.02, top), (-0.015, top + 0.01)]
        rings.append([P(x, w + da, z) for da, z in profile])
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Boot spoiler: a ducktail lip along the boot lid's rear edge, following its crown,
    # rising to the back.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = BOOT[1] - 0.16, BOOT[1] - 0.012
    rings = []
    for f in [-1, -0.8, -0.55, -0.3, 0, 0.3, 0.55, 0.8, 1]:
        a = f * 0.72
        za, zb = top_at(x0, abs(a)), top_at(x1, abs(a))
        lip = [(x1 - x0, zb - za - 0.004), (0.0, -0.004), (0.0, 0.002), (x1 - x0 + 0.03, zb - za + 0.05)]
        rings.append([P(x0 + dx, a, za + dz) for dx, dz in lip])
    mesh.solid(rings, "Paint")
    # The wing: a broad aerofoil on two upright stands from the boot lid, with square end
    # plates.
    mesh = pieces.whole("RearWing")
    x0 = BOOT[1] - 0.17
    zt = top_at(x0, 0.4)
    span = 0.8
    chord, lift = 0.25, 0.2
    foil = [(chord, 0.02), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.024), (chord * 0.5, 0.028)]
    rings = [section(x0 - 0.08, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.45
        stand = [(0.08, -0.01), (-0.02, -0.01), (-0.02, lift + 0.01), (0.12, lift + 0.01)]
        mesh.solid([section(x0, a - 0.007, zt - 0.005, stand), section(x0, a + 0.007, zt - 0.005, stand)], "Dark")
        plate = [(chord + 0.04, -0.04), (-0.01, -0.04), (-0.01, 0.07), (chord + 0.04, 0.07)]
        mesh.solid([section(x0 - 0.08, side * span - 0.004, zt + lift, plate), section(x0 - 0.08, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with four dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.03, LENGTH - 0.03
    half = half_width(x1) - 0.18
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.03) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.09), (0.05, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        mesh.solid([section(x0, a - 0.004, z0, strake), section(x0, a + 0.004, z0, strake)], "Dark")


def build():
    car.reset()
    pieces = car.Pieces()
    body(pieces)
    decals(pieces)
    screen(pieces)
    sports_bar(pieces)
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
