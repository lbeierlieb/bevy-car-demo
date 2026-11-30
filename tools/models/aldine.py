"""The Aldine: a long four-door saloon of the early two-thousands, shaped like the 2003-07
Accord saloon of the European kind (proportions and silhouette: a long bonnet, a rounded
greenhouse whose C pillar slopes into a short, high boot, a crease rising from the front
wheel to the tail lamps), with a nose, tail and lamps of its own.

    tools/models/build.sh aldine [--render DIR [--add-ons] [--views ...]]

Built as the Vireo is (see `vireo.py`): one loft of rings at stations from the nose's tip
to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, glass frames and shut lines cast on as decals (`car.decal`). A saloon:
the rear glass is the shell's, the boot lid (the `Hatch`) runs from its foot over the
boot and down the tail to the bumper.

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import bisect
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `aldine()`), kept as they are.
LENGTH = 4.80
HALF = 1.82 / 2
FRONT_OVERHANG = 0.95
WHEELBASE = 2.74
TRACK = (1.56, 1.56)
RADIUS = (0.3262, 0.3262)  # 205/60 R16
TIRE_WIDTH = (0.205, 0.205)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
FLOOR = 0.15

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`): a pointed, swept nose, a rounder tail.
NOSE, NOSE_TAPER = 0.82, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.90, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.22, 0.62
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.11, 0.36

# Stations of the side view's corners.
SCREEN = (1.40, 2.25)  # windscreen: base, top (the roof's front)
REAR_GLASS = (3.55, 4.14)  # the roof's end, the glass's foot
BONNET = (0.32, 1.33)  # its front and rear edges
LAMP_END = 0.46  # the head lamps' rear tips: the shell's under the bonnet's edge, the wings behind
BUMPER_TOPS = (0.085, 4.783)  # where the bumpers' tops meet the nose and the boot lid
DOOR = (1.36, 2.60)
REAR_DOOR = (2.60, 3.45)
ROOF_HALF = 0.62  # half the roof's width at the glass's top
QUARTER_END = REAR_DOOR[1]  # the side glass band ends with the rear door

# The centreline's top: bumper, lamps, bonnet, windscreen, roof, rear glass, boot, tail.
# The ends' tips are the bumpers' lower edges.
UP = car.Curve([
    (0.0, 0.36), (0.004, 0.43), (0.015, 0.51), (0.035, 0.575), (0.06, 0.612),
    (BUMPER_TOPS[0], 0.635), (0.13, 0.672), (0.19, 0.705), (0.26, 0.732),
    (BONNET[0], 0.748), (0.4, 0.766), (0.6, 0.80), (0.8, 0.833), (1.0, 0.864), (1.2, 0.893),
    (BONNET[1], 0.91), (SCREEN[0], 0.925), (1.55, 1.006), (1.70, 1.086),
    (1.85, 1.166), (2.0, 1.245), (2.12, 1.31), (SCREEN[1], 1.37), (2.4, 1.415),
    (2.6, 1.443), (2.85, 1.456), (3.1, 1.455), (3.3, 1.445), (3.45, 1.428),
    (REAR_GLASS[0], 1.405), (3.63, 1.36), (3.73, 1.30), (3.83, 1.24), (3.93, 1.18),
    (4.03, 1.12), (REAR_GLASS[1], 1.062), (4.22, 1.058), (4.35, 1.062), (4.5, 1.066),
    (4.62, 1.066), (4.69, 1.058), (4.73, 1.04), (4.755, 1.005), (4.77, 0.95),
    (4.778, 0.88), (BUMPER_TOPS[1], 0.80), (4.788, 0.775), (4.794, 0.74),
    (4.798, 0.66), (4.7995, 0.56), (LENGTH, 0.46),
])
# The underside: the air dam, the floor, the rear valance.
LOW = car.Curve([
    (0.0, 0.36), (0.006, 0.318), (0.02, 0.29), (0.06, 0.272), (0.25, 0.258),
    (0.45, 0.24), (0.6, 0.205), (0.8, 0.172), (1.0, FLOOR), (3.3, FLOOR),
    (3.6, 0.21), (3.9, 0.262), (4.2, 0.29), (4.5, 0.31), (4.65, 0.33), (4.72, 0.35), (4.76, 0.37),
    (4.785, 0.40), (4.796, 0.43), (LENGTH, 0.46),
])
# The belt (the side glass's foot), rising to the rear and meeting the boot.
BELT = car.Curve([
    (SCREEN[0], 0.90), (2.0, 0.93), (2.6, 0.958), (3.2, 0.985), (3.7, 1.008),
    (REAR_GLASS[1], 1.037),
])
# The wedge: the crease rising from over the front wheel to the tail lamps, and the
# bumpers' top line along the side.
CREASE = car.Curve([(0.40, 0.745), (4.70, 0.93)])
BUMPER_LINE = car.Curve([(0.5, 0.60), (3.9, 0.70)])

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


def hollow(s):
    """How deep the flank under the crease is, 1 along the side, fading towards the ends."""
    return clamp((s - 0.35) / 0.3) * clamp((4.72 - s) / 0.2)


def side_top(s):
    """The lower body's top edge at the side: the bonnet's and boot's edges, the belt along
    the greenhouse."""
    if SCREEN[0] <= s <= REAR_GLASS[1]:
        t = (s - SCREEN[0]) / (REAR_GLASS[1] - SCREEN[0])
        e0 = UP(SCREEN[0]) - 0.025 - BELT(SCREEN[0])
        e1 = UP(REAR_GLASS[1]) - 0.025 - BELT(REAR_GLASS[1])
        return BELT(s) + lerp(e0, e1, t)
    return max(UP(s) - 0.025 * fade(s), LOW(s))


def deck_top(w):
    """The bonnet's (and boot's) top points from its edge in: (across, drop under the
    middle)."""
    # A little peaked in the middle, so the halves never merge into one face across it
    # (an n-gon triangulated unevenly: the body no longer mirrored).
    return [(f * w, 0.035 * f**1.5) for f in (0.86, 0.80, 0.66, 0.51, 0.35, 0.18, 0.0)]


def roof_top(s, rear=False):
    rw = ROOF_HALF - 0.03 * clamp((s - 3.0) / 0.55)
    edge = 0.05 if rear else 0.035
    return [(rw, 0.075), (rw - edge, 0.042)] + [(f * rw, 0.035 * f * f) for f in (0.8, 0.6, 0.4, 0.2, 0.0)]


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
WELL_TOP, ROCKER, BUMPER_POINT, CREASE_POINT, BELT_POINT, PILLAR = 4, 6, 8, 10, 13, 14
ROOF = PILLAR + 1  # the top's bands from here: glass, roof, bonnet's and boot's tops


def ring(s):
    """The right half's section at station s, (x, a, z) from the floor's middle round the
    side to the top's middle."""
    w = half_width(s)
    lo, up, top = LOW(s), UP(s), side_top(s)
    f = flare(s)
    h = hollow(s)
    arch = arch_at(s)
    crease = CREASE(s)
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        wi, z2, z3, a3 = wall, over, over, w + f - 0.008  # the lip rolled in
        lows = (z3 + 0.025, z3 + 0.031, z3 + 0.037)
    else:
        wi, z2, z3, a3 = 0.8 * w, lo, lo + 0.03 * fade(s), w - 0.03 + f
        lows = (max(0.30, z3 + 0.035), max(0.46, z3 + 0.06), max(BUMPER_LINE(s), z3 + 0.08))
    sides, prev = [], min(z3, top)
    for z in (z3,) + lows:
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6 = sides
    # Where the side is too low for the crease (the nose, the tail), the points above the
    # bumper's line spread out to the top rather than gathering under it, so the lamps
    # painted round the corners (`on_body`) aren't squeezed.
    z8 = min(crease, z6 + 0.65 * (top - z6))
    z7 = z8 - min(0.035, 0.4 * (z8 - z6))
    z9 = z8 + max(top - 0.05 - z8, 0.45 * (top - z8))
    z10 = top - min(0.018, 0.25 * (top - z8))
    z11 = top
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.025 + 0.7 * f, z4),
        (w - 0.004 + 0.8 * f, z5), (w - 0.012 * h + 0.6 * f, z6), (w - 0.034 * h + 0.4 * f, z7),
        (w + 0.3 * f, z8), (w - 0.03, z9), (w - 0.036, z10), (0.94 * w, z11),
    ]
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z11, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


def stations():
    xs = [0, 0.004, 0.01, 0.022, 0.04, 0.06, BUMPER_TOPS[0], 0.13, 0.19, 0.26, BONNET[0]]
    xs += [0.39, LAMP_END, 0.55, 0.75, 1.0, BONNET[1], DOOR[0]]
    xs += [lerp(*SCREEN, i / 10) for i in range(11)]
    xs += [2.4, DOOR[1], 2.8, 3.0, 3.15, 3.3, REAR_DOOR[1]]
    xs += [lerp(*REAR_GLASS, i / 8) for i in range(9)]
    xs += [4.22, 4.35, 4.5, 4.62, 4.69, 4.73, 4.755, 4.77, 4.778, BUMPER_TOPS[1], 4.788, 4.794, 4.798, 4.7995, LENGTH]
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


def door_at(xm):
    if DOOR[0] <= xm < DOOR[1]:
        return "Door.R"
    if REAR_DOOR[0] <= xm < REAR_DOOR[1]:
        return "RearDoor.R"
    return None


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    cabin = SCREEN[0] - 0.04 < xm < REAR_GLASS[1] + 0.02
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k in (3, 4):
        return "Shell", "Dark", None  # the wells
    inside = "Trim" if cabin else "Inside"
    door = door_at(xm)
    if k == BELT_POINT and SCREEN[0] <= xm < QUARTER_END:  # the side glass
        return (door or "Shell"), "Glass", None
    if k >= ROOF and SCREEN[0] <= xm < SCREEN[1]:
        return "Shell", "Glass", None
    if k >= ROOF and REAR_GLASS[0] <= xm < REAR_GLASS[1]:
        return "Shell", "Glass", None
    if k >= ROOF and SCREEN[1] <= xm < REAR_GLASS[0]:
        return "Shell", "Paint", "Headliner"
    if xm < BUMPER_TOPS[0] or (xm < ARCH_STARTS[0] and k < BUMPER_POINT):
        return "FrontBumper", "Paint", "Inside"
    if xm > BUMPER_TOPS[1] or (xm > ARCH_ENDS[1] and k < BUMPER_POINT):
        return "RearBumper", "Paint", "Inside"
    if xm < BONNET[0] or (xm < LAMP_END and k < PILLAR):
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
    wall = [P(fw, 0, FLOOR), P(fw, 0.75, FLOOR), P(fw, 0.75, 0.87), P(fw, 0, 0.87)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.66, 0.38, 0.84), (0.5, 0.3, 0.14), "Trim")


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP


_RINGS = {}


def surface(x, u):
    """The loft's point at station x and place u along the ring (between ring points
    floor(u) and the next), in Blender's frame: on its faces, between the stations
    around x."""
    if not _RINGS:
        _RINGS["xs"] = stations()
        _RINGS["rings"] = [ring(s) for s in _RINGS["xs"]]
    xs, rings = _RINGS["xs"], _RINGS["rings"]
    j = max(1, min(bisect.bisect_right(xs, x), len(xs) - 1))
    s = clamp((x - xs[j - 1]) / (xs[j] - xs[j - 1]))
    i = max(0, min(int(u), len(rings[0]) - 2))
    t = u - i
    corner = lambda r, k: car.Vector(P(*r[k]))  # noqa: E731
    a = corner(rings[j - 1], i).lerp(corner(rings[j - 1], i + 1), t)
    b = corner(rings[j], i).lerp(corner(rings[j], i + 1), t)
    return a.lerp(b, s)


def _cuts(lo, hi, fixed, most):
    """Cut places from lo to hi: the `fixed` ones between, and more where they're further
    apart than `most`."""
    marks = [lo] + [v for v in fixed if lo < v < hi] + [hi]
    out = []
    for p, q in zip(marks, marks[1:]):
        n = max(1, math.ceil((q - p) / most - 1e-9))
        out += [lerp(p, q, k / n) for k in range(n)]
    return out + [hi]


def on_body(mesh, polygon, tone, lift=0.005, cell=(0.05, 1.0)):
    """Paints `polygon`, given as (station, place along the ring) points, straight onto the
    loft's faces: unlike `car.decal` it follows the surface round a corner (the nose's,
    the tail's) without stretching. Cut along the loft's stations and ring points (and
    `cell` apart at most), lifted `lift` along the surface's normal."""
    xs, us = [p[0] for p in polygon], [p[1] for p in polygon]
    memo = {}

    def lifted(x, u):
        key = (round(x, 6), round(u, 6))
        if key not in memo:
            e = 1e-4
            du = surface(x, u + e) - surface(x, u - e)
            dx = surface(x + e, u) - surface(x - e, u)
            n = du.cross(dx)
            n = n.normalized() if n.length > 1e-14 else car.Vector((0, 0, 1))
            memo[key] = (surface(x, u) + n * lift, n)
        return memo[key]

    surface(0, 0)
    xcuts = _cuts(min(xs), max(xs), _RINGS["xs"], cell[0])
    ucuts = _cuts(min(us), max(us), range(len(_RINGS["rings"][0])), cell[1])
    for x0, x1 in zip(xcuts, xcuts[1:]):
        for u0, u1 in zip(ucuts, ucuts[1:]):
            piece = list(polygon)
            for axis, value, above in [(0, x0, True), (0, x1, False), (1, u0, True), (1, u1, False)]:
                piece = car._clip(piece, axis, value, above)
                if len(piece) < 3:
                    break
            if len(piece) < 3:
                continue
            flat = [car.Vector((p[0], p[1], 0.0)) for p in piece]
            for tri in car.geometry.tessellate_polygon([flat]):
                points = [lifted(*piece[k]) for k in tri]
                corners = [p for p, _ in points]
                out = sum((n for _, n in points), car.Vector((0, 0, 0)))
                if car.normal(corners).dot(out) < 0:
                    corners.reverse()
                if car.normal(corners).length > 1e-10:
                    mesh.face(corners, tone)


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # Side glass (the band itself is glass, so it's seen through from the cabin): a dark
    # frame round it, the black B pillar between the doors, a divider in the rear door
    # with a small fixed light behind it whose rear edge curves down along the C pillar
    # into the belt (paint over the band's glass above the curve).
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731
    c_top, c_foot = 3.10, REAR_DOOR[1] - 0.012  # where the window's rear end leaves the top, meets the belt

    def raked(x):
        if x <= c_top:
            return top(x)
        t = (x - c_top) / (c_foot - c_top)
        # Rounded: leaving the top gently, steeper at its foot.
        return min(top(x), lerp(top(c_top), belt(c_foot), t ** 1.5))

    rim = 0.02
    paint("RearDoor.R", outline(c_top, REAR_DOOR[1], raked, top, 10), SIDE, "Paint", 0.003, 0.1)
    frames = (("Door.R", SCREEN[0] + 0.01, DOOR[1]), ("RearDoor.R", REAR_DOOR[0], c_foot))
    for piece, x0, x1 in frames:
        paint(piece, outline(x0, x1, belt, lambda x: belt(x) + rim), SIDE, "Dark", 0.005, 0.1)
        paint(piece, outline(x0, min(x1, c_top), lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    rake = [(side_y(x), raked(x)) for x in [lerp(c_top, c_foot, i / 10) for i in range(11)]]
    paint("RearDoor.R", strip(rake, 2 * rim), SIDE, "Dark", 0.005, 0.1)
    # The B pillar, the rear door's divider (raked a little).
    paint("Door.R", outline(DOOR[1] - 0.045, DOOR[1], belt, top, 2), SIDE, "Dark", 0.005, 0.1)
    paint("RearDoor.R", outline(REAR_DOOR[0], REAR_DOOR[0] + 0.045, belt, top, 2), SIDE, "Dark", 0.005, 0.1)
    d0, d1 = 3.13, 3.09
    divider = [(side_y(d0), belt(d0)), (side_y(d0 + 0.022), belt(d0)), (side_y(d1 + 0.022), top(d1)), (side_y(d1), top(d1))]
    paint("RearDoor.R", divider, SIDE, "Dark", 0.005, 0.05)

    # The rear glass narrows to rounded corners at its foot (the C pillars' paint over
    # its sides), in a dark rim.
    sail = [(REAR_GLASS[0] + 0.02, ROOF), (REAR_GLASS[1], ROOF), (REAR_GLASS[1], ROOF + 0.75), (4.08, ROOF + 0.55), (3.95, ROOF + 0.3), (3.75, ROOF + 0.08)]
    on_body(pieces.mesh("Shell"), sail, "Paint", 0.003, (0.05, 0.25))
    rim_ = [(REAR_GLASS[1] - 0.006, ROOF + 0.75), (4.08, ROOF + 0.55), (3.95, ROOF + 0.3), (3.75, ROOF + 0.08), (REAR_GLASS[0] + 0.02, ROOF)]
    rim_ = rim_ + [(x - 0.02, u + 0.12) for x, u in reversed(rim_)]
    on_body(pieces.mesh("Shell"), rim_, "Dark", 0.0045, (0.05, 0.25))
    on_body(pieces.mesh("Shell"), [(REAR_GLASS[1] - 0.025, ROOF + 0.7), (REAR_GLASS[1] - 0.006, ROOF + 0.7), (REAR_GLASS[1] - 0.006, ROOF + 6), (REAR_GLASS[1] - 0.025, ROOF + 6)], "Dark", 0.0045, (0.05, 0.5))

    # The nose: big lamps swept from beside the grille round the corners and back along
    # the wings under the bonnet's edge, in dark housings, pointed at the back.
    housing = [
        (0.088, 18.6), (0.094, 13.0), (0.108, 8.8), (0.18, 7.9), (0.29, 8.3), (0.39, 9.5),
        (LAMP_END - 0.004, 11.4), (LAMP_END - 0.004, 13.85), (BONNET[0] - 0.004, 13.85),
        (0.275, 15.9), (0.20, 17.7), (0.15, 18.6),
    ]
    on_body(pieces.mesh("Shell"), housing, "Dark", 0.003)
    lens = [
        (0.10, 18.25), (0.106, 13.0), (0.12, 9.15), (0.18, 8.35), (0.285, 8.75), (0.38, 9.85),
        (LAMP_END - 0.02, 11.7), (LAMP_END - 0.02, 13.6), (BONNET[0] - 0.014, 13.6),
        (0.265, 15.6), (0.198, 17.35), (0.15, 18.25),
    ]
    on_body(pieces.mesh("Shell"), lens, "Lamp", 0.005)
    # Two round projectors in the lens and an amber-less turn lamp strip under them.
    for cx, cu in ((0.13, 16.8), (0.17, 15.0)):
        for k, (r, tone, lift) in enumerate(((1.0, "Metal", 0.0065), (0.7, "Glass", 0.007))):
            disc = [(cx + 0.026 * r * math.cos(i * math.pi / 6), cu + 0.55 * r * math.sin(i * math.pi / 6)) for i in range(12)]
            on_body(pieces.mesh("Shell"), disc, tone, lift, (0.02, 0.5))
    on_body(pieces.mesh("Shell"), [(0.13, 9.4), (0.18, 8.7), (0.27, 9.0), (0.25, 9.6), (0.18, 9.4), (0.135, 9.9)], "Dark", 0.0065)
    # Between the lamps a wide grille with a bright bar along its top and a badge.
    grille = [(0.0, 0.638), (-0.29, 0.638), (-0.296, 0.65), (-0.292, 0.695), (-0.28, 0.705), (0.0, 0.708)]
    paint("Shell", grille, FRONT, "Dark", 0.003, 0.04)
    paint("Shell", [(0.0, 0.69), (-0.285, 0.69), (-0.29, 0.70), (0.0, 0.70)], FRONT, "Metal", 0.005, 0.1)
    for z in (0.655, 0.672):
        paint("Shell", strip([(0.0, z), (-0.285, z)], 0.004), FRONT, "Trim", 0.005, 0.1)
    badge = [(0.0, 0.66), (-0.028, 0.664), (-0.04, 0.673), (-0.028, 0.682), (0.0, 0.686)]
    paint("Shell", badge, FRONT, "Metal", 0.007, 0.05)
    # The bumper: the number plate's recess, a wide intake under it, fog lamps in dark
    # slots at its ends.
    plate = [(0.0, 0.47), (-0.252, 0.47), (-0.258, 0.476), (-0.258, 0.555), (-0.252, 0.561), (0.0, 0.561)]
    paint("FrontBumper", plate, FRONT, "Inside", 0.002, 0.08)
    intake = [(0.0, 0.33), (-0.40, 0.33), (-0.43, 0.345), (-0.42, 0.43), (-0.39, 0.44), (0.0, 0.44)]
    paint("FrontBumper", intake, FRONT, "Dark", 0.003, 0.05)
    paint("FrontBumper", [(0.0, 0.378), (-0.415, 0.378), (-0.413, 0.39), (0.0, 0.39)], FRONT, "Trim", 0.005, 0.1)
    pod = [(-0.48, 0.355), (-0.62, 0.36), (-0.645, 0.38), (-0.632, 0.43), (-0.60, 0.44), (-0.49, 0.435), (-0.47, 0.41)]
    paint("FrontBumper", pod, FRONT, "Dark", 0.003, 0.03)
    fog = [(-0.495, 0.375), (-0.60, 0.378), (-0.618, 0.395), (-0.605, 0.422), (-0.50, 0.42), (-0.488, 0.40)]
    paint("FrontBumper", fog, FRONT, "Lamp", 0.005, 0.03)

    # The tail: lamps on the corners, their tops along the boot's edge, from round the
    # side (pointed forward under the crease) to the lid's edge; their inner parts on the
    # lid, a white reversing lamp in each.
    lamp = [(4.56, 10.5), (4.68, 9.3), (4.772, 8.9), (4.781, 12.0), (4.781, 15.0), (4.742, 15.0), (4.70, 13.6), (4.63, 12.0)]
    on_body(pieces.mesh("Shell"), lamp, "Dark", 0.003)
    lens = [(4.585, 10.45), (4.68, 9.45), (4.767, 9.02), (4.776, 12.0), (4.777, 14.85), (4.748, 14.85), (4.705, 13.55), (4.64, 12.0)]
    on_body(pieces.mesh("Shell"), lens, "TailLamp", 0.005)
    inner = [(4.742, 15.0), (4.781, 15.0), (4.781, 16.75), (4.752, 16.75)]
    on_body(pieces.mesh("Hatch"), inner, "Dark", 0.003)
    on_body(pieces.mesh("Hatch"), [(4.748, 15.05), (4.777, 15.05), (4.777, 16.6), (4.756, 16.6)], "TailLamp", 0.005)
    on_body(pieces.mesh("Hatch"), [(4.7655, 15.6), (4.775, 15.6), (4.775, 16.5), (4.767, 16.5)], "Lamp", 0.007)
    # The boot lid: a bright strip between the lamps over the plate's recess, a badge.
    paint("Hatch", [(0.0, 0.93), (0.33, 0.93), (0.332, 0.945), (0.0, 0.945)], REAR, "Metal", 0.004, 0.06)
    badge = [(0.0, 0.955), (0.03, 0.96), (0.042, 0.968), (0.03, 0.976), (0.0, 0.981)]
    paint("Hatch", badge, REAR, "Metal", 0.006, 0.05)
    plate = [(0.0, 0.81), (0.255, 0.81), (0.262, 0.817), (0.262, 0.908), (0.255, 0.915), (0.0, 0.915)]
    paint("Hatch", plate, REAR, "Inside", 0.002, 0.08)
    # The bumper: reflectors at its corners and a dark valance along its foot.
    paint("RearBumper", [(0.58, 0.55), (0.72, 0.55), (0.72, 0.572), (0.58, 0.572)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.47), (0.62, 0.475), (0.66, 0.505), (0.0, 0.505)], REAR, "Dark", 0.003, 0.08)

    # Door handles: dark pulls under the crease near each door's rear edge.
    for piece, x1 in (("Door.R", DOOR[1]), ("RearDoor.R", REAR_DOOR[1] - 0.06)):
        x0 = x1 - 0.17
        zh = CREASE(x0 + 0.06) - 0.05
        handle = [(side_y(x1 - 0.04), zh - 0.012), (side_y(x0), zh - 0.012), (side_y(x0 - 0.005), zh), (side_y(x0), zh + 0.012), (side_y(x1 - 0.04), zh + 0.012)]
        paint(piece, handle, SIDE, "Dark", 0.003, 0.1)
    # The cowl's dark grille and the wipers parked at the windscreen's foot (the left one
    # the right one's mirror image).
    cowl = [(0.0, side_y(BONNET[1] + 0.008)), (0.66, side_y(BONNET[1] + 0.008)), (0.64, side_y(SCREEN[0] + 0.012)), (0.0, side_y(SCREEN[0] + 0.012))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)
    paint("Shell", strip([(0.04, side_y(1.45)), (0.55, side_y(1.48))], 0.012), TOP, "Dark", 0.008, 0.1)

    # Shut lines: the doors' edges, the bumpers' tops along the sides, the bonnet's and the
    # boot lid's edges.
    line = 0.007
    for piece, edges in (("Door.R", DOOR), ("RearDoor.R", REAR_DOOR)):
        for x in edges:
            z0 = ring(x)[ROCKER][2] + 0.005
            paint(piece, strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), BUMPER_LINE(x)) for x in (0.12, 0.26, 0.4, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), BUMPER_LINE(x)) for x in (ARCH_ENDS[1] - 0.01, 4.4, 4.72)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(BONNET[0] + 0.01, BONNET[1], i / 12) for i in range(13)]
    edge = [(ring(x)[PILLAR][1], side_y(ring(x)[PILLAR][0])) for x in xs]
    paint("Bonnet", strip(edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(REAR_GLASS[1] + 0.01, 4.70, i / 8) for i in range(9)]
    edge = [(ring(x)[ROOF][1], side_y(ring(x)[ROOF][0])) for x in xs]
    paint("Hatch", strip([(0.0, edge[0][1])] + edge, line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(4.70, BUMPER_TOPS[1], i / 6) for i in range(7)]
    side = [(p[1], p[2]) for p in (ring(x)[ROOF] for x in xs)]
    paint("Hatch", strip(side + [(0.0, side[-1][1])], line), REAR, "Dark", 0.002, 0.03)


def mirror(pieces):
    """The door mirror: a rounded pod on a dark sail at the door's front corner, its glass
    facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = DOOR[0] + 0.15, side_top(DOOR[0] + 0.13) + 0.058
    base = ring(DOOR[0] + 0.13)[BELT_POINT][1]

    def pod(s):
        # Seen from the side: a rounded front, a flat back (the glass), a little wider at
        # the bottom.
        hl, hh = 0.05 * (1 - 0.2 * s), 0.045 * (1 - 0.15 * s)
        return [(0.8 * hl, -hh), (-0.6 * hl, -hh), (-hl, -0.4 * hh), (-0.85 * hl, 0.6 * hh), (-0.35 * hl, hh), (0.8 * hl, hh)]

    sail = [(0.09, -0.08), (-0.05, -0.08), (-0.03, -0.04), (0.06, -0.04)]
    mesh.solid([section(x - 0.02, base - 0.012, z, sail), section(x - 0.01, base + 0.05, z + 0.015, sail)], "Dark")
    rings = [section(x, base + 0.035 + 0.13 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.75, dz * 0.7) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.175, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.045, base + 0.155
    back = x + 0.8 * 0.05 * 0.8 + 0.003
    glass = [P(back, a0, z - 0.036), P(back, a1, z - 0.031), P(back, a1, z + 0.031), P(back, a0, z + 0.036)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the bumper standing out round the nose to the arches,
    # a raised edge along its front, dark underneath.
    z0 = LOW(0.06) - 0.012
    plan = [(0.0 + shift(0.0, f) - 0.035, f * (half_width(0.0) + 0.01)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) + 0.012) for s in (0.15, 0.28, 0.4, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.5) - 0.07), (0.28, half_width(0.28) - 0.12), (0.16, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    front = plan[:7]
    for p, q in zip(front, front[1:]):
        fence = [P(p[0], p[1], z0), P(q[0], q[1], z0), P(q[0], q[1], z0 + 0.02), P(p[0], p[1], z0 + 0.02)]
        pieces.face("FrontLip", fence, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a sill extension between the arches, flat underneath, its face sloping
    # out to a sharp lower edge.
    profile = [(-0.04, 0.13), (0.02, 0.13), (0.026, 0.15), (0.004, 0.25), (-0.01, 0.30)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, half_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Boot lid spoiler: a lip along the lid's rear edge, rising to the back, following its
    # crown.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = 4.60, 4.725
    edge = 0.78 * half_width(x1)
    rings = []
    for f in [-1, -0.8, -0.5, -0.2, 0, 0.2, 0.5, 0.8, 1]:
        a = f * edge
        drop = 0.035 * (abs(a) / half_width(x1)) ** 2
        z_0, z_1 = UP(x0) - drop, UP(x1) - drop
        lip = [(x1 - x0, -0.006), (0.0, -0.004), (0.0, 0.004), (x1 - x0, 0.045)]
        rings.append([P(x0 + dx, a, lerp(z_0, z_1, dx / (x1 - x0)) + dz) for dx, dz in lip])
    mesh.solid(rings, "Paint")
    # The wing: an aerofoil on two stands from the boot lid, with end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = 4.62, UP(4.62)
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
    half = half_width(x1) - 0.14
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
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"])
