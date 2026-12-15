"""The Linnet: a small, light open two-seater of the late eighties, shaped like the
1989-97 first-generation small Japanese roadster (proportions and silhouette: a short,
low nose with the head lamps hidden under pop-up lids, a small oval mouth in the bumper,
a short bonnet, the cockpit in the middle behind a raked windscreen, one level beltline
from nose to tail, round arches, a rear deck ending in a small ducktail over wide tail
lamps, the soft top folded behind the seats), with a nose, tail and lamps of its own.

    tools/models/build.sh linnet [--render DIR [--add-ons] [--views ...]]

Built as the Merrow is (see `merrow.py`): one loft of rings at stations from the nose's
tip to the tail's, the cockpit's rings running down the doors' inner walls into the tub.
The pop-up lids are closed (user's decision): their shut lines on the nose's top; the
lamps that light the road at night are the bumper's (the model's only `Lamp` faces in
front).

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `linnet()`), kept as they are.
LENGTH = 3.95
HALF = 1.675 / 2
FRONT_OVERHANG = 0.85
WHEELBASE = 2.265
TRACK = (1.41, 1.43)
RADIUS = (0.2888, 0.2888)  # 185/60 R14
TIRE_WIDTH = (0.185, 0.185)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.04
WELL_CLEARANCE = (0.15, 0.04)  # inside the wheels: the front ones steer
FLOOR = 0.12

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`): a round nose, a round tail. A slight waist along
# the doors.
NOSE, NOSE_TAPER = 0.75, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.85, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.22, 0.55
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.1, 0.28
WAIST, WAIST_AT, WAIST_LENGTH = 0.01, 2.1, 0.7

# Stations of the side view's corners.
BUMPER_TOPS = (0.12, 3.925)  # where the bumpers' tops meet the nose and the tail
LIDS = (0.26, 0.6)  # the pop-up lids' front and rear edges
BONNET = (0.62, 1.55)  # its front and rear edges
SCREEN = (1.62, 2.02)  # the windscreen's foot on the cowl (middle), its top
TUB = (1.66, 2.85)  # the cockpit: from behind the windscreen's foot to behind the seats
TOP_STOWED = (2.865, 2.955)  # the folded soft top behind the seats
BOOT = (2.98, 3.84)  # the boot lid's front and rear edges
DOOR = (1.58, 2.62)

# The centreline's top: bumper, the pop-up lids' panel, bonnet, cowl, the doors' tops
# through the cockpit, the rear deck and the boot lid's ducktail, the tail. The ends' tips
# are the bumpers' middles.
UP = car.Curve([
    (0.0, 0.33), (0.008, 0.39), (0.025, 0.44), (0.05, 0.485), (0.08, 0.52),
    (BUMPER_TOPS[0], 0.55), (0.17, 0.572), (0.3, 0.6), (0.42, 0.618), (0.55, 0.636),
    (0.75, 0.665), (1.0, 0.705), (1.25, 0.74), (BONNET[1], 0.78), (SCREEN[0], 0.79),
    (2.0, 0.805), (2.5, 0.817), (TUB[1], 0.827), (BOOT[0], 0.832), (3.3, 0.842),
    (3.6, 0.852), (3.78, 0.861), (BOOT[1], 0.862), (3.86, 0.85), (3.88, 0.81), (3.9, 0.76),
    (3.915, 0.7), (BUMPER_TOPS[1], 0.64), (3.938, 0.58), (3.945, 0.52), (3.948, 0.47),
    (LENGTH, 0.42),
])
# The underside: the chin, the floor, the rear valance.
LOW = car.Curve([
    (0.0, 0.33), (0.008, 0.29), (0.03, 0.245), (0.1, 0.2), (0.4, 0.16), (0.75, FLOOR),
    (2.95, FLOOR), (3.25, 0.16), (3.55, 0.23), (3.8, 0.3), (3.92, 0.37), (3.945, 0.4),
    (LENGTH, 0.42),
])
# The shoulder (the side's top edge): the wings' crowns a little over the lids and the
# bonnet's sides, the doors' tops through the cockpit, one level line rising gently to
# the tail.
SHOULDER = car.Curve([
    (0.3, 0.6), (0.6, 0.655), (1.0, 0.715), (1.35, 0.765), (SCREEN[0], 0.795),
    (2.0, 0.81), (2.5, 0.82), (TUB[1], 0.83), (3.3, 0.843), (3.6, 0.852), (BOOT[1], 0.858),
])
# The bumpers' top line along the sides.
CREASE = car.Curve([(0.4, 0.43), (3.6, 0.48)])

# The cockpit: the opening's half-width at the doors' inner walls, the tub's floor and the
# tunnel down its middle.
OPEN = 0.6
TUB_FLOOR = 0.15
TUNNEL = (0.09, 0.36)  # half its width at the top, its height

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
    """The arches' lips stand out a little."""
    out = 0.0
    for axle, (most, reach) in enumerate([(0.01, 0.45), (0.012, 0.5)]):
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
    """1 between the nose's top and the boot lid's rear edge, easing to 0 at the ends,
    where the shoulder runs into the nose's and tail's tops."""
    return smooth((s - 0.12) / 0.25) * (1 - smooth((s - 3.76) / 0.1))


def side_top(s):
    """The lower body's top edge at the side: the shoulder, the doors' tops through the
    cockpit."""
    if in_tub(s):
        return SHOULDER(s)
    end = UP(s) - 0.02 * fade(s)
    return max(lerp(end, SHOULDER(s), middle(s)), LOW(s))


# The deck's top points from the shoulder in, as parts of the half-width.
TOP_F = (0.86, 0.74, 0.62, 0.48, 0.34, 0.20, 0.08, 0.0)


def deck_points(s, w, top, up):
    """The bonnet's (and the rear deck's) top points: a gentle crown from the middle out
    to the shoulder, peaked a little in the middle (so its halves don't merge flat)."""
    points = []
    for f in TOP_F:
        g = f / 0.94
        points.append((f * w, lerp(up, top, g ** 1.3) - 0.015 * g * (1 - g)))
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
        (0.70, top - 0.008), (OPEN + 0.012, top - 0.024), (OPEN, top - 0.1),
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
    for z in (prev, max(0.28, z3 + 0.035), max(CREASE(s), z3 + 0.055), top - 0.09, top - 0.03, top):
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6, z7, z8 = sides
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (w + f if arch else w - 0.025 + 0.7 * f, z4), (w + 0.4 * f, z5), (w - 0.01, z6),
        (w - 0.028, z7), (0.94 * w, z8),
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
    xs = [0, 0.008, 0.025, 0.05, 0.08, 0.1, BUMPER_TOPS[0], 0.145, 0.17, 0.195, 0.22, LIDS[0], 0.3, 0.37, 0.42, 0.5, LIDS[1]]
    xs += [BONNET[0], 0.62, 1.25, 1.4, BONNET[1], DOOR[0], SCREEN[0]]
    xs += [TUB[0] - STEP, TUB[0], 1.8, 1.95, 2.1, 2.25, 2.4, DOOR[1], 2.73, TUB[1], TUB[1] + STEP]
    xs += [TOP_STOWED[1], BOOT[0], 3.5, 3.6, 3.7, 3.78, BOOT[1], 3.86, 3.88, 3.9, 3.915]
    xs += [BUMPER_TOPS[1], 3.938, 3.945, 3.948, LENGTH]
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
SCREEN_FOOT_HALF, SCREEN_TOP_HALF = 0.7, 0.6
SCREEN_TOP_Z = 1.12


def screen_point(t, g):
    """A point of the windscreen's glass: t from its foot (0) to its top (1), g from the
    middle (0) to its side (1)."""
    xf = SCREEN[0] + 0.08 * g * g
    af = g * SCREEN_FOOT_HALF
    zf = top_at(xf, af) + 0.004
    xt = SCREEN[1] + 0.06 * g * g
    at = g * SCREEN_TOP_HALF
    zt = SCREEN_TOP_Z - 0.03 * g * g
    # The glass bows out a little between foot and top.
    bow = 0.01 * math.sin(math.pi * t)
    return (lerp(xf, xt, t) - bow, lerp(af, at, t), lerp(zf, zt, t) + 0.6 * bow)


def screen(pieces):
    """The windscreen (single-sided glass), its frame (the pillars and the header, dark)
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
    pillar = [P(x + 0.004, a + 0.014, z) for x, a, z in pillar]
    pillar[0] = (pillar[0][0], pillar[0][1], pillar[0][2] - 0.02)
    tube(mesh, pillar, 0.04, 0.03, "Dark")
    # The header across the top, from the middle round to the pillar's top.
    header = [screen_point(1.0, j / cols) for j in range(cols + 1)]
    header = [P(x + 0.01, a, z + 0.01) for x, a, z in header]
    header[0] = (0.0, header[0][1], header[0][2])
    tube(mesh, header + [pillar[-1]], 0.035, 0.022, "Dark", up=(0.0, 0.6, 0.8))


def stowed_top(pieces):
    """The soft top folded behind the seats under its cover: a low, rounded roll across
    the deck from door to door, in the cabin's trim."""
    mesh = pieces.mesh("Shell")
    x0, x1 = TOP_STOWED
    rings = []
    for a in (0.0, 0.25, 0.45, 0.58, 0.66):
        z = top_at(x0, a) - 0.01
        lift = 0.085 * math.sqrt(max(0.0, 1 - (a / 0.7) ** 2)) + 0.015
        roll = [(x1 - x0, 0.0), (0.0, 0.0), (0.01, 0.7 * lift), (0.04, lift), (x1 - x0 - 0.01, 0.8 * lift)]
        rings.append(section(x0, a, z, roll))
    mesh.solid(rings, "Trim")


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP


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

    line = 0.007

    # The nose's top: the pop-up lids, closed, flush with the panel: their shut lines.
    a0, a1 = 0.3, 0.54
    lid = [(a0, side_y(LIDS[0] + 0.06)), (a1 - 0.03, side_y(LIDS[0] + 0.063)), (a1, side_y(LIDS[0] + 0.09)),
           (a1, side_y(LIDS[1] - 0.025)), (a1 - 0.02, side_y(LIDS[1] - 0.012)), (a0, side_y(LIDS[1] - 0.012))]
    for p, q in zip(lid, lid[1:] + lid[:1]):
        paint("Shell", strip([p, q], 0.006), TOP, "Dark", 0.002, 0.03)
    # Between them a small badge on the nose.
    badge = [(-a, z) for a, z in half_oval(0.505, 0.028, 0.02)]
    paint("Shell", badge, FRONT, "Metal", 0.005, 0.03)
    # The bumper: the small oval mouth low in its face, the number plate over its middle,
    # the parking and turn lamps at its corners (the lamps that light the road at night).
    mouth = half_oval(0.34, 0.34, 0.07, 18, 2.6)
    paint("FrontBumper", mouth, FRONT, "Dark", 0.003, 0.03)
    plate = [(0.0, 0.3), (-0.159, 0.3), (-0.165, 0.306), (-0.165, 0.384), (-0.159, 0.39), (0.0, 0.39)]
    paint("FrontBumper", plate, FRONT, "Inside", 0.008, 0.08)
    lamp = oval(-0.5, 0.42, 0.085, 0.024, 16, 3.0)
    paint("FrontBumper", oval(-0.5, 0.42, 0.095, 0.032, 16, 3.0), FRONT, "Dark", 0.003, 0.03)
    paint("FrontBumper", lamp, FRONT, "Lamp", 0.005, 0.03)

    # The tail: wide lamps across the tail panel under the ducktail, in dark housings,
    # a reversing lamp inboard in each; a badge between them.
    zt0, zt1 = 0.668, 0.8
    housing = [(0.14, zt0), (0.64, zt0), (0.67, zt0 + 0.02), (0.665, zt1 - 0.012), (0.64, zt1), (0.14, zt1)]
    paint("Shell", housing, REAR, "Dark", 0.003, 0.03)
    paint("Shell", [(0.36, zt0 + 0.008), (0.645, zt0 + 0.008), (0.655, zt0 + 0.022), (0.65, zt1 - 0.012), (0.36, zt1 - 0.008)], REAR, "TailLamp", 0.005, 0.03)
    paint("Shell", [(0.24, zt0 + 0.008), (0.35, zt0 + 0.008), (0.35, zt1 - 0.008), (0.24, zt1 - 0.008)], REAR, "Lamp", 0.005, 0.03)
    paint("Shell", [(0.15, zt0 + 0.008), (0.23, zt0 + 0.008), (0.23, zt1 - 0.008), (0.15, zt1 - 0.008)], REAR, "TailLamp", 0.005, 0.03)
    paint("Shell", half_oval(0.735, 0.04, 0.015, sign=1), REAR, "Metal", 0.006, 0.03)
    # The bumper: the number plate's recess, reflectors at its corners, a dark valance
    # along its foot.
    plate = [(0.0, 0.48), (0.25, 0.48), (0.258, 0.488), (0.258, 0.58), (0.25, 0.588), (0.0, 0.588)]
    paint("RearBumper", plate, REAR, "Inside", 0.004, 0.08)
    paint("RearBumper", [(0.5, 0.52), (0.62, 0.52), (0.62, 0.54), (0.5, 0.54)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.43), (0.52, 0.43), (0.56, 0.455), (0.0, 0.455)], REAR, "Dark", 0.003, 0.08)

    # A side marker on the wing behind the front wheel (glass: a lamp face in the front
    # half would count for the head lights' centres).
    marker = oval(side_y(ARCH_ENDS[0] + 0.1), 0.56, 0.03, 0.012, 12, 3.0)
    paint("Fender.R", marker, SIDE, "Glass", 0.004, 0.03)
    # The door's handle: a small dark recess under the door's top.
    x = DOOR[1] - 0.13
    paint("Door.R", [(side_y(x), 0.72), (side_y(x + 0.08), 0.72), (side_y(x + 0.08), 0.745), (side_y(x), 0.745)], SIDE, "Dark", 0.003, 0.03)

    # A cowl strip along the windscreen's foot, the wiper parked on it.
    cowl = [(0.0, side_y(BONNET[1] + 0.012)), (0.64, side_y(BONNET[1] + 0.012)), (0.64, side_y(SCREEN[0] - 0.006)), (0.0, side_y(SCREEN[0] - 0.006))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.06)
    paint("Shell", strip([(0.05, side_y(1.595)), (0.5, side_y(1.602))], 0.012), TOP, "Dark", 0.007, 0.1)

    # Shut lines: the doors' edges, the bumpers' tops along the sides, the bonnet's and
    # the boot lid's edges.
    for x, top in ((DOOR[0], side_top(DOOR[0]) - 0.004), (DOOR[1], side_top(DOOR[1]) - 0.004)):
        z0 = ring(x)[ROCKER][2] + 0.005
        paint("Door.R", strip([(side_y(x), z0), (side_y(x), top)], line), SIDE, "Dark", 0.002, 0.03)
    front = [(side_y(x), CREASE(x)) for x in (0.1, 0.2, 0.3, 0.4, ARCH_STARTS[0] + 0.01)]
    paint("FrontBumper", strip(front, line), SIDE, "Dark", 0.002, 0.03)
    back = [(side_y(x), CREASE(x)) for x in (ARCH_ENDS[1] - 0.01, 3.65, 3.78, 3.86)]
    paint("RearBumper", strip(back, line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(BONNET[0] + 0.012, BONNET[1], i / 14) for i in range(15)]
    edge = [(ring(x)[CUT][1], side_y(ring(x)[CUT][0])) for x in xs]
    paint("Bonnet", strip([(0.0, edge[0][1])] + edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    xs = [lerp(BOOT[0] + 0.01, BOOT[1] - 0.012, i / 12) for i in range(13)]
    edge = [(ring(x)[CUT][1], side_y(ring(x)[CUT][0])) for x in xs]
    paint("Hatch", strip([(0.0, edge[0][1])] + edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)


def mirror(pieces):
    """The door mirror: a small rounded pod on a dark stalk from the door's front corner
    just behind the windscreen's pillar, its glass facing back."""
    mesh = pieces.mesh("Mirror.R")
    x = SCREEN[0] + 0.16
    base = HALF - 0.08
    z = top_at(x, base) + 0.07

    def pod(s):
        hl, hh = 0.05 * (1 - 0.15 * s), 0.035 * (1 - 0.12 * s)
        return [(0.75 * hl, -hh), (-0.6 * hl, -hh), (-hl, -0.3 * hh), (-0.8 * hl, 0.6 * hh), (-0.3 * hl, hh), (0.75 * hl, hh)]

    tube(mesh, [P(x + 0.02, base - 0.02, z - 0.075), P(x + 0.01, base + 0.02, z - 0.025), P(x, base + 0.04, z)], 0.022, 0.018, "Dark")
    rings = [section(x, base + 0.03 + 0.1 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.75, dz * 0.7) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.14, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.04, base + 0.125
    back = x + 0.75 * 0.05 * 0.85 + 0.003
    glass = [P(back, a0, z - 0.025), P(back, a1, z - 0.022), P(back, a1, z + 0.022), P(back, a0, z + 0.025)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the chin standing out round the nose to the arches, a
    # raised edge along its front, dark underneath.
    z0 = LOW(0.06) - 0.01
    plan = [(0.0 + shift(0.0, f) - 0.04, f * (half_width(0.0) + 0.01)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) + 0.01) for s in (0.15, 0.27, 0.38, ARCH_STARTS[0] - 0.01)]
    plan += [(ARCH_STARTS[0] - 0.01, half_width(0.45) - 0.08), (0.25, half_width(0.25) - 0.12), (0.15, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    front = plan[:7]
    for p, q in zip(front, front[1:]):
        fence = [P(p[0], p[1], z0), P(q[0], q[1], z0), P(q[0], q[1], z0 + 0.018), P(p[0], p[1], z0 + 0.018)]
        pieces.face("FrontLip", fence, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a sill cover along the sill's foot between the arches.
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = []
    for x in xs:
        w = body_width(x)
        profile = [(-0.03, 0.1), (0.022, 0.1), (0.027, 0.12), (0.018, 0.25), (-0.015, 0.26)]
        rings.append([P(x, w + da, z) for da, z in profile])
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Boot spoiler: a taller ducktail lip along the boot lid's rear edge, following its
    # crown, rising to the back.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = BOOT[1] - 0.14, BOOT[1] - 0.01
    rings = []
    for f in [-1, -0.8, -0.55, -0.3, 0, 0.3, 0.55, 0.8, 1]:
        a = f * 0.62
        za, zb = top_at(x0, abs(a)), top_at(x1, abs(a))
        lip = [(x1 - x0, zb - za - 0.004), (0.0, -0.004), (0.0, 0.002), (x1 - x0 + 0.025, zb - za + 0.04)]
        rings.append([P(x0 + dx, a, za + dz) for dx, dz in lip])
    mesh.solid(rings, "Paint")
    # The wing: a slim aerofoil on two upright stands from the boot lid, with square end
    # plates.
    mesh = pieces.whole("RearWing")
    x0 = BOOT[1] - 0.15
    zt = top_at(x0, 0.35)
    span = 0.68
    chord, lift = 0.2, 0.17
    foil = [(chord, 0.018), (chord * 0.5, -0.005), (0.0, 0.0), (0.022, 0.02), (chord * 0.5, 0.024)]
    rings = [section(x0 - 0.06, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.4
        stand = [(0.07, -0.01), (-0.02, -0.01), (-0.02, lift + 0.01), (0.1, lift + 0.01)]
        mesh.solid([section(x0, a - 0.006, zt - 0.005, stand), section(x0, a + 0.006, zt - 0.005, stand)], "Dark")
        plate = [(chord + 0.03, -0.035), (-0.01, -0.035), (-0.01, 0.06), (chord + 0.03, 0.06)]
        mesh.solid([section(x0 - 0.06, side * span - 0.004, zt + lift, plate), section(x0 - 0.06, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with four dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.03, LENGTH - 0.03
    half = half_width(x1) - 0.16
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.03) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.3, -0.1, 0.1, 0.3):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.07), (0.05, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        mesh.solid([section(x0, a - 0.004, z0, strake), section(x0, a + 0.004, z0, strake)], "Dark")


def build():
    car.reset()
    pieces = car.Pieces()
    body(pieces)
    decals(pieces)
    screen(pieces)
    stowed_top(pieces)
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
