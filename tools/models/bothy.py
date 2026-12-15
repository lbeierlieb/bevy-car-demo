"""The Bothy: a tall, square four-door box of the early two-thousands, shaped like the
2003-06 Element (proportions and silhouette: a blunt upright nose under a short bonnet, a
flat roof stepping up over the rear seats, flat sides, an upright tail with a split
tailgate, unpainted cladding all round), with a nose, tail and lamps of its own.

    tools/models/build.sh bothy [--render DIR [--add-ons] [--views ...]]

Built as the Vireo is (see `vireo.py`): one loft of rings at stations from the nose's tip
to the tail's, each ring point following its own rule, the pieces cut along bands and
stations, lamps, glass frames and shut lines cast on as decals (`car.decal`). The
cladding is the loft's own: the bands under the sides' paint (bumpers, the flares round
the square-topped arches, the strip along the doors) are `Trim` and stand out of the
paint by a step. The tailgate is one piece (the `Hatch`): the upper glass and the lower
gate, split by a seam at the glass's foot; the tail lamps stand up the D pillars beside
the glass (painted onto the loft, `car.Wrap`). Rear-hinged rear doors without a B pillar
and without outer handles.

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `bothy()`), kept as they are.
LENGTH = 4.30
HALF = 1.82 / 2
FRONT_OVERHANG = 0.88
WHEELBASE = 2.575
TRACK = (1.565, 1.565)
RADIUS = (0.3537, 0.3537)  # 215/70 R16
TIRE_WIDTH = (0.215, 0.215)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
FLOOR = 0.20

# Plan: the half-width eases in towards the ends (as `Body::half_width`), and the ends
# curve back at the corners (`shift`) only a little: a blunt nose, a square tail.
NOSE, NOSE_TAPER = 0.86, 0.9  # as `Body::half_width` (its NOSE_TAPER)
TAIL, TAIL_TAPER = 0.96, 0.8  # as `Body::half_width` (its TAIL_TAPER)
NOSE_ROUND, NOSE_ROUND_LENGTH = 0.07, 0.35
TAIL_ROUND, TAIL_ROUND_LENGTH = 0.03, 0.15

# Stations of the side view's corners.
SCREEN = (1.05, 1.58)  # windscreen: base, top (the roof's front)
REAR_GLASS = (4.19, 4.255)  # the roof's end, the upper tailgate glass's foot
BONNET = (0.12, 1.0)  # its front and rear edges
BUMPER_TOPS = (0.04, 4.268)  # where the bumpers' tops meet the nose and the tailgate
DOOR = (1.29, 2.36)
REAR_DOOR = (2.36, 3.03)
ROOF_STEP = (2.40, 2.62)  # the roof steps up over the rear seats
QUARTER_END = 3.93  # the side glass band ends here (the D pillar behind)
ROOF_HALF = 0.78  # half the roof's width at the glass's top
D_PILLAR = 0.17  # the D pillars' faces beside the tailgate's glass (across)
CLAD = 0.46  # the cladding's top along the doors
CLAD_STEP = 0.018  # how far the cladding stands out of the paint
FLARE = 0.09  # how far the flares reach round the arches

# The centreline's top: bumper, nose, bonnet, windscreen, roof (stepping up), the upper
# glass, the lower gate, the rear bumper's step. The ends' tips are the bumpers' lower
# edges.
UP = car.Curve([
    (0.0, 0.32), (0.004, 0.40), (0.012, 0.48), (0.025, 0.535), (BUMPER_TOPS[0], 0.56),
    (0.045, 0.572), (0.055, 0.63), (0.07, 0.74), (0.085, 0.83), (0.10, 0.89),
    (BONNET[0], 0.918), (0.16, 0.935), (0.3, 0.955), (0.5, 0.977), (0.7, 1.0),
    (0.9, 1.025), (BONNET[1], 1.04), (SCREEN[0], 1.055), (1.2, 1.23), (1.35, 1.405),
    (1.5, 1.578), (SCREEN[1], 1.67), (1.64, 1.695), (1.7, 1.715), (1.85, 1.728),
    (2.1, 1.735), (ROOF_STEP[0], 1.738), (2.47, 1.748), (2.55, 1.775),
    (ROOF_STEP[1], 1.79), (3.0, 1.795), (3.6, 1.795), (4.0, 1.792), (4.12, 1.788),
    (4.16, 1.78), (4.18, 1.77), (REAR_GLASS[0], 1.758), (4.2, 1.70), (4.215, 1.56),
    (4.23, 1.42), (4.245, 1.26), (REAR_GLASS[1], 1.12), (4.26, 1.0), (4.264, 0.85),
    (BUMPER_TOPS[1], 0.64), (4.272, 0.626), (4.285, 0.615), (4.293, 0.60),
    (4.298, 0.55), (4.2995, 0.46), (LENGTH, 0.36),
])
# The underside: the air dam, the floor, the rear valance.
LOW = car.Curve([
    (0.0, 0.32), (0.006, 0.29), (0.02, 0.275), (0.1, 0.265), (0.35, 0.255),
    (0.6, 0.235), (0.85, 0.215), (1.1, FLOOR), (3.15, FLOOR), (3.5, 0.24),
    (3.85, 0.27), (4.1, 0.29), (4.22, 0.30), (4.27, 0.315), (4.29, 0.33),
    (4.298, 0.345), (LENGTH, 0.36),
])
# The belt (the side glass's foot), high, nearly level; the rear doors' and the quarter
# windows' feet are higher still (paint over the band, `KICK`).
BELT = car.Curve([
    (SCREEN[0], 1.03), (1.6, 1.04), (2.4, 1.055), (3.2, 1.07), (3.9, 1.085),
    (REAR_GLASS[1], 1.095),
])
KICK = 0.085
# The bumpers' top line along the sides (the cladding's top there).
BUMPER_LINE = (0.60, 0.62)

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


def squircle(t, n=3.0):
    """A square-shouldered arch's height at t of its half-width (1 at the middle, 0 at the
    ends): flat on top, steep at the sides."""
    return (1 - min(abs(t), 1.0) ** n) ** (1 / n)


def arch_at(s):
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        if abs(s - AXLES[axle]) < r:
            return axle, s - AXLES[axle], r
    return None


def opening(axle, dx):
    """The arch's opening's height at dx from the axle: square-shouldered round the wheel."""
    r = RADIUS[axle] + ARCH_CLEARANCE
    return RADIUS[axle] + r * squircle(dx / r)


def flare(s):
    """How far the cladding bulges out round the arches."""
    out = 0.0
    for axle in (0, 1):
        d = abs(s - AXLES[axle]) / (RADIUS[axle] + ARCH_CLEARANCE + FLARE)
        if d < 1:
            out = max(out, 0.016 * squircle(d, 4.0))
    return out


def clad_top(s):
    """The cladding's top along the side: the bumpers' line, the flares round the arches,
    the strip along the doors."""
    z = CLAD
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE + FLARE
        dx = s - AXLES[axle]
        if abs(dx) < r:
            z = max(z, RADIUS[axle] + r * squircle(dx / r, 4.0))
    if s < AXLES[0] - RADIUS[0] - ARCH_CLEARANCE:
        z = max(z, BUMPER_LINE[0])
    if s > AXLES[1] + RADIUS[1] + ARCH_CLEARANCE:
        z = max(z, BUMPER_LINE[1])
    return z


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
    """The bonnet's top points from its edge in: (across, drop under the middle), a little
    peaked in the middle so its halves never merge into one face across it."""
    return [(f * w, 0.03 * f**1.5) for f in (0.86, 0.80, 0.66, 0.51, 0.35, 0.18, 0.0)]


def roof_edge(s):
    """How far in from the roof's edge its top begins: the D pillars widen into the roof's
    rear corners."""
    return lerp(0.03, D_PILLAR, clamp((s - (REAR_GLASS[0] - 0.25)) / 0.25))


def roof_top(s):
    rw = ROOF_HALF - 0.015 * clamp((s - 3.4) / 0.8)
    inner = rw - roof_edge(s)
    return [(rw, 0.06), (inner, 0.028)] + [(f * inner, 0.02 * f**1.5) for f in (0.8, 0.6, 0.4, 0.2, 0.0)]


def tail_top():
    """The tailgate's top points (under the glass): the corner beside the D pillar's face,
    then the gate, a little crowned."""
    rw = ROOF_HALF - 0.015
    inner = rw - D_PILLAR
    return [(rw, 0.012), (inner, 0.02)] + [(f * inner, 0.02 + 0.012 * f**1.5) for f in (0.8, 0.6, 0.4, 0.2, 0.0)]


def top_points(s, w):
    if s < SCREEN[0]:
        return deck_top(w)
    if s > REAR_GLASS[1]:
        return tail_top()
    if s < SCREEN[1]:
        t = (s - SCREEN[0]) / (SCREEN[1] - SCREEN[0])
        a, b = deck_top(w), roof_top(SCREEN[1])
    elif s <= REAR_GLASS[0]:
        return roof_top(s)
    else:
        t = 1 - (s - REAR_GLASS[0]) / (REAR_GLASS[1] - REAR_GLASS[0])
        a, b = tail_top(), roof_top(REAR_GLASS[0])
    return [(lerp(p[0], q[0], t), lerp(p[1], q[1], t)) for p, q in zip(a, b)]


# Ring points (their places in a ring) and the bands between them (band k: points k, k+1).
# Bands 5-7 are the cladding (its rounded foot, its face, the step up into the paint).
WELL_TOP, ROCKER, BUMPER_POINT, BELT_POINT, PILLAR = 4, 6, 8, 11, 12
ROOF = PILLAR + 1  # the top's bands from here: glass, roof, bonnet's and tailgate's tops


def ring(s):
    """The right half's section at station s, (x, a, z) from the floor's middle round the
    side to the top's middle."""
    w = half_width(s)
    lo, up, top = LOW(s), UP(s), side_top(s)
    wc = w + flare(s)  # the cladding's face
    wp = w - CLAD_STEP  # the paint's
    arch = arch_at(s)
    if arch:
        axle, dx, r = arch
        over = opening(axle, dx)
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        wi, z2, z3, a3 = wall, over, over, wc - 0.014  # the lip rolled in
        z4 = z3 + 0.025
    else:
        wi, z2, z3, a3 = 0.8 * w, lo, lo + 0.03 * fade(s), wc - 0.03
        z4 = max(0.29, z3 + 0.04)
    sides, prev = [], min(z3, top)
    for z in (z3, z4, clad_top(s), clad_top(s) + 0.004):
        prev = min(max(z, prev), top)
        sides.append(prev)
    z3, z4, z5, z6 = sides
    z9 = top
    z8 = top - min(0.025, 0.3 * (top - z6))
    z7 = lerp(z6, z8, 0.5)
    points = [
        (0.0, lo), (0.35 * wi, lo), (0.7 * wi, lo), (wi, lo), (wi, z2),
        (a3, z3), (wc, z4), (wc, z5), (wp, z6), (wp + 0.003, z7), (wp - 0.004, z8),
        (wp - 0.018, z9),
    ]
    k = fade(s)
    for a, drop in top_points(s, w):
        points.append((a, max(up - drop * k, lo, min(z9, up))))
    return [(s + shift(s, a / w), a, z) for a, z in points]


ARCH_ENDS = (AXLES[0] + RADIUS[0] + ARCH_CLEARANCE, AXLES[1] + RADIUS[1] + ARCH_CLEARANCE)
ARCH_STARTS = (AXLES[0] - RADIUS[0] - ARCH_CLEARANCE, AXLES[1] - RADIUS[1] - ARCH_CLEARANCE)


def stations():
    xs = [0, 0.004, 0.012, 0.025, BUMPER_TOPS[0], 0.045, 0.055, 0.07, 0.085, 0.10, BONNET[0]]
    xs += [0.2, 0.32, BONNET[1], DOOR[0]]
    xs += [lerp(*SCREEN, i / 6) for i in range(7)]
    xs += [1.8, 2.05, ROOF_STEP[0], 2.47, 2.55, ROOF_STEP[1], DOOR[1], REAR_DOOR[1]]
    xs += [3.3, 3.6, QUARTER_END, 4.05, 4.12, 4.16, 4.18]
    xs += [lerp(*REAR_GLASS, i / 6) for i in range(7)]
    xs += [4.26, 4.264, BUMPER_TOPS[1], 4.272, 4.285, 4.293, 4.298, 4.2995, LENGTH]
    # Round the arches and their flares, but not crowding the stations above; the
    # arches' edges in pairs, one just outside, one just in.
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        arch = [AXLES[axle] + (r - 1e-4) * math.sin(math.pi / 2 * (i - 5) / 5) for i in range(11)]
        xs += [x for x in arch[1:-1] if min(abs(x - y) for y in xs) > 0.03]
        xs += [arch[0], arch[-1], AXLES[axle] - r - 1e-3, AXLES[axle] + r + 1e-3]
        for d in (0.035, FLARE):
            xs += [x for x in (AXLES[axle] - r - d, AXLES[axle] + r + d) if min(abs(x - y) for y in xs) > 0.015]
    return sorted(set(round(x, 5) for x in xs))


def door_at(xm):
    if DOOR[0] <= xm < DOOR[1]:
        return "Door.R"
    if REAR_DOOR[0] <= xm < REAR_DOOR[1]:
        return "RearDoor.R"
    return None


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    cabin = SCREEN[0] - 0.04 < xm < LENGTH - 0.03
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k in (3, 4):
        return "Shell", "Dark", None  # the wells
    inside = "Trim" if cabin else "Inside"
    door = door_at(xm)
    clad = 5 <= k < BUMPER_POINT
    if k == BELT_POINT and SCREEN[0] <= xm < QUARTER_END:  # the side glass
        return (door or "Shell"), "Glass", None
    if k >= ROOF and SCREEN[0] <= xm < SCREEN[1]:
        return "Shell", "Glass", None
    if k >= ROOF and REAR_GLASS[0] <= xm < REAR_GLASS[1]:
        return "Hatch", "Glass", None
    if k >= ROOF and SCREEN[1] <= xm < REAR_GLASS[0]:
        return "Shell", "Paint", "Headliner"
    # The bumpers are unpainted all over (a painted insert is a decal).
    if xm < BUMPER_TOPS[0] or (xm < ARCH_STARTS[0] and k < BUMPER_POINT):
        return "FrontBumper", "Trim", "Inside"
    if xm > BUMPER_TOPS[1] or (xm > ARCH_ENDS[1] and k < BUMPER_POINT):
        return "RearBumper", "Trim", "Inside"
    if xm < BONNET[0]:
        return "Shell", "Paint", "Inside"
    if k >= PILLAR and xm < BONNET[1]:
        return "Bonnet", "Paint", "Inside"
    if k >= ROOF and xm >= REAR_GLASS[1]:
        return "Hatch", "Paint", "Trim"
    tone = "Trim" if clad else "Paint"
    if door and ROCKER <= k <= BELT_POINT:
        return door, tone, "Trim"
    if xm < DOOR[0] and 5 <= k <= BELT_POINT:
        return "Fender.R", tone, inside
    return "Shell", tone, inside


def body(pieces):
    xs = stations()
    car.loft(pieces, [[P(*p) for p in ring(s)] for s in xs], xs, classify)
    # The firewall, and a dashboard under the windscreen.
    fw = BONNET[1] + 0.03
    wall = [P(fw, 0, FLOOR), P(fw, 0.8, FLOOR), P(fw, 0.8, 0.97), P(fw, 0, 0.97)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.25, 0.4, 0.98), (0.4, 0.3, 0.14), "Trim")


def glass_top(s):
    """Height of the side glass's top edge (the pillars' outer edge) at station s."""
    return ring(s)[PILLAR][2]


SIDE, FRONT, REAR, TOP = car.SIDE, car.FRONT, car.REAR, car.TOP

WRAP = car.Wrap(P, lambda: (stations(), [ring(s) for s in stations()]))
on_body = WRAP.paint


def decals(pieces):
    bvh = pieces.bvh()

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    def split(name_before, name_after, polygon, x, view, tone, lift=0.004, cell=0.06):
        """A side-view polygon split at station x between two pieces."""
        y = side_y(x)
        before = car._clip(polygon, 0, y, True)
        after = car._clip(polygon, 0, y, False)
        if len(before) >= 3:
            paint(name_before, before, view, tone, lift, cell)
        if len(after) >= 3:
            paint(name_after, after, view, tone, lift, cell)

    # Side glass (the band itself is glass, so it's seen through from the cabin): a dark
    # frame round it; no B pillar, only the two doors' frames meeting; the rear doors' and
    # the quarter windows' feet higher than the front doors' (paint over the band's glass
    # up to the kick), a black pillar between them.
    belt = lambda x: side_top(x) + 0.004  # noqa: E731
    top = lambda x: glass_top(x) - 0.004  # noqa: E731
    k0, k1 = DOOR[1] + 0.012, DOOR[1] + 0.09  # the rear window's foot rising, slanted

    def kick(x):
        return belt(x) + KICK * clamp((x - k0) / (k1 - k0))

    rim = 0.022
    split("RearDoor.R", "Shell", outline(k0, QUARTER_END, belt, kick, 14), REAR_DOOR[1], SIDE, "Paint", 0.003, 0.1)
    for piece, x0, x1, lower in (
        ("Door.R", SCREEN[0] + 0.01, DOOR[1], belt),
        ("RearDoor.R", DOOR[1], REAR_DOOR[1], kick),
        ("Shell", REAR_DOOR[1], QUARTER_END - 0.005, kick),
    ):
        paint(piece, outline(x0, x1, lower, lambda x: lower(x) + rim), SIDE, "Dark", 0.005, 0.1)
        paint(piece, outline(x0, x1, lambda x: top(x) - rim, top), SIDE, "Dark", 0.005, 0.1)
    slant = [(side_y(k0), belt(k0)), (side_y(k1), kick(k1))]
    paint("RearDoor.R", strip(slant, 2 * rim), SIDE, "Dark", 0.005, 0.05)
    # The door frames meeting where a B pillar would be, the black pillar between the
    # rear door's window and the quarter window, the quarter window's rear frame, and the
    # quarter light's frame ahead of the front door's glass.
    paint("Door.R", outline(DOOR[1] - 0.03, DOOR[1], belt, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("RearDoor.R", outline(DOOR[1], DOOR[1] + 0.03, kick, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("RearDoor.R", outline(REAR_DOOR[1] - 0.04, REAR_DOOR[1], kick, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("Shell", outline(REAR_DOOR[1], REAR_DOOR[1] + 0.02, kick, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("Shell", outline(QUARTER_END - 0.03, QUARTER_END - 0.005, kick, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("Shell", outline(DOOR[0] - 0.03, DOOR[0], belt, top, 2), SIDE, "Dark", 0.005, 0.05)
    paint("Door.R", outline(DOOR[0], DOOR[0] + 0.02, belt, top, 2), SIDE, "Dark", 0.005, 0.05)

    # The nose: big square head lamps in dark housings at the corners between the bumper
    # and the bonnet's edge, each a round projector inboard of a block lamp; between them
    # a broad unpainted grille with three dark slots and a badge on its middle bar.
    xl0, xl1 = 0.43, 0.725  # across: the lamps' inner and outer edges
    zl0, zl1 = 0.665, 0.885  # their foot and top
    housing = [(-xl0, zl0), (-xl1 + 0.025, zl0), (-xl1, zl0 + 0.025), (-xl1, zl1), (-xl0 - 0.012, zl1 + 0.005), (-xl0, zl1 - 0.012)]
    paint("Shell", housing, FRONT, "Dark", 0.003, 0.04)
    lens = [(-xl0 - 0.012, zl0 + 0.012), (-xl1 + 0.03, zl0 + 0.012), (-xl1 + 0.012, zl0 + 0.03), (-xl1 + 0.012, zl1 - 0.012), (-xl0 - 0.016, zl1 - 0.008), (-xl0 - 0.012, zl1 - 0.02)]
    paint("Shell", lens, FRONT, "Lamp", 0.005, 0.04)
    cx, cz = -(xl0 + 0.08), 0.775
    for r, tone, lift in ((0.06, "Metal", 0.0065), (0.042, "Glass", 0.0075)):
        disc = [(cx + r * math.cos(i * math.pi / 8), cz + r * math.sin(i * math.pi / 8)) for i in range(16)]
        paint("Shell", disc, FRONT, tone, lift, 0.03)
    block = [(-xl0 - 0.175, zl0 + 0.035), (-xl1 + 0.035, zl0 + 0.035), (-xl1 + 0.035, zl1 - 0.035), (-xl0 - 0.175, zl1 - 0.035)]
    paint("Shell", block, FRONT, "Metal", 0.0065, 0.04)
    block = [(x + (0.01 if i in (0, 3) else -0.01), z + (0.01 if i < 2 else -0.01)) for i, (x, z) in enumerate(block)]
    paint("Shell", block, FRONT, "Lamp", 0.0075, 0.04)
    paint("Shell", strip([(-xl0 - 0.02, zl0 + 0.02), (-xl1 + 0.03, zl0 + 0.02)], 0.012), FRONT, "Dark", 0.0075, 0.05)
    grille = [(0.0, 0.645), (-xl0 + 0.025, 0.645), (-xl0 + 0.008, 0.66), (-xl0 + 0.008, 0.875), (-xl0 + 0.025, 0.89), (0.0, 0.89)]
    paint("Shell", grille, FRONT, "Trim", 0.003, 0.04)
    for z0, z1 in ((0.67, 0.73), (0.755, 0.79), (0.815, 0.865)):
        paint("Shell", [(0.0, z0), (-xl0 + 0.035, z0), (-xl0 + 0.035, z1), (0.0, z1)], FRONT, "Dark", 0.005, 0.06)
    badge = [(0.0, 0.757), (-0.035, 0.76), (-0.052, 0.7725), (-0.035, 0.785), (0.0, 0.788)]
    paint("Shell", badge, FRONT, "Metal", 0.007, 0.05)
    # The bumper (unpainted): a painted insert across its top, the number plate's recess,
    # a wide intake under it with a bar, round fog lamps in dark pods at its corners.
    insert = [(0.0, 0.49), (-0.52, 0.49), (-0.535, 0.505), (-0.535, 0.535), (0.0, 0.535)]
    paint("FrontBumper", insert, FRONT, "Paint", 0.003, 0.05)
    plate = [(0.0, 0.39), (-0.252, 0.39), (-0.258, 0.396), (-0.258, 0.475), (-0.252, 0.481), (0.0, 0.481)]
    paint("FrontBumper", plate, FRONT, "Dark", 0.003, 0.08)
    intake = [(0.0, 0.30), (-0.42, 0.30), (-0.44, 0.315), (-0.43, 0.37), (-0.40, 0.378), (-0.28, 0.378), (-0.27, 0.36), (0.0, 0.36)]
    paint("FrontBumper", intake, FRONT, "Dark", 0.003, 0.05)
    pod = [(-0.52, 0.33), (-0.63, 0.33), (-0.66, 0.36), (-0.655, 0.43), (-0.625, 0.45), (-0.525, 0.445), (-0.505, 0.42), (-0.505, 0.35)]
    paint("FrontBumper", pod, FRONT, "Dark", 0.003, 0.03)
    fog = [(-0.58 - 0.035 * math.cos(i * math.pi / 6), 0.39 + 0.035 * math.sin(i * math.pi / 6)) for i in range(12)]
    paint("FrontBumper", fog, FRONT, "Lamp", 0.005, 0.03)

    # The tail: tall lamps up the D pillars' faces beside the glass, from the gate's top to
    # near the roof, a white reversing lamp at their foot and a dark rim round them.
    u0, u1 = PILLAR + 0.12, PILLAR + 0.9
    x_top, x_foot = REAR_GLASS[0] + 0.006, 4.258
    rim_ = [(x_top - 0.004, u0 - 0.08), (x_top - 0.004, u1 + 0.06), (x_foot + 0.003, u1 + 0.06), (x_foot + 0.003, u0 - 0.08)]
    on_body(pieces.mesh("Shell"), rim_, "Dark", 0.003, (0.05, 0.25))
    on_body(pieces.mesh("Shell"), [(x_top, u0), (x_top, u1), (4.2515, u1), (4.2515, u0)], "TailLamp", 0.005, (0.05, 0.25))
    on_body(pieces.mesh("Shell"), [(4.2525, u0), (4.2525, u1), (x_foot, u1), (x_foot, u0)], "Lamp", 0.005, (0.05, 0.25))
    for x in (4.215, 4.235):
        on_body(pieces.mesh("Shell"), [(x, u0), (x, u1), (x + 0.0015, u1), (x + 0.0015, u0)], "Dark", 0.007, (0.05, 0.25))
    # The tailgate: a dark frame round the upper glass, the seam where the glass hatch
    # meets the lower gate, the gate's handle and badge over the plate's recess, a wiper.
    gate = tail_top()[1][0]  # the gate's half-width
    glass = roof_top(REAR_GLASS[0])[1][0]
    zf = UP(REAR_GLASS[1]) + 0.0
    paint("Hatch", [(0.0, zf - 0.02), (gate - 0.012, zf - 0.02), (gate - 0.012, zf + 0.035), (0.0, zf + 0.035)], REAR, "Dark", 0.004, 0.05)
    for side in (glass - 0.035, ):
        paint("Hatch", [(side, zf), (glass - 0.002, zf), (glass - 0.002, 1.70), (side, 1.70)], REAR, "Dark", 0.004, 0.05)
    paint("Hatch", [(0.0, 1.67), (glass - 0.002, 1.67), (glass - 0.002, 1.705), (0.0, 1.705)], REAR, "Dark", 0.004, 0.05)
    paint("Hatch", strip([(0.0, zf - 0.025), (gate - 0.01, zf - 0.025)], 0.008), REAR, "Dark", 0.006, 0.1)
    paint("Hatch", [(0.0, 0.985), (0.13, 0.985), (0.135, 0.99), (0.135, 1.035), (0.13, 1.04), (0.0, 1.04)], REAR, "Dark", 0.004, 0.05)
    paint("Hatch", [(0.0, 0.997), (0.11, 0.997), (0.11, 1.028), (0.0, 1.028)], REAR, "Metal", 0.006, 0.05)
    plate = [(0.0, 0.79), (0.255, 0.79), (0.262, 0.797), (0.262, 0.888), (0.255, 0.895), (0.0, 0.895)]
    paint("Hatch", plate, REAR, "Inside", 0.002, 0.08)
    badge = [(0.0, 0.915), (0.03, 0.918), (0.045, 0.928), (0.03, 0.938), (0.0, 0.941)]
    paint("Hatch", badge, REAR, "Metal", 0.006, 0.05)
    # One wiper, parked from the middle of the glass's foot to the right (the whole
    # tailgate's, not mirrored).
    wiper = strip([(0.0, zf + 0.05), (0.46, zf + 0.085)], 0.014)
    car.decal(pieces.whole("Hatch"), bvh, wiper, *REAR, "Dark", cell=0.1, lift=0.008)
    # The rear bumper (unpainted): a painted insert, a ribbed step pad on its top,
    # reflectors at its corners, a dark valance along its foot.
    paint("RearBumper", [(0.0, 0.545), (0.6, 0.545), (0.6, 0.575), (0.0, 0.575)], REAR, "Paint", 0.003, 0.05)
    for a in (0.08, 0.2, 0.32, 0.44):
        pad = [(a - 0.04, side_y(4.276)), (a + 0.04, side_y(4.276)), (a + 0.04, side_y(4.288)), (a - 0.04, side_y(4.288))]
        paint("RearBumper", pad, TOP, "Dark", 0.003, 0.05)
    paint("RearBumper", [(0.66, 0.47), (0.78, 0.47), (0.78, 0.495), (0.66, 0.495)], REAR, "TailLamp", 0.004, 0.05)
    paint("RearBumper", [(0.0, 0.37), (0.68, 0.375), (0.70, 0.405), (0.0, 0.405)], REAR, "Dark", 0.003, 0.08)

    # A door handle on the front doors only (the rear ones open from inside the front
    # doors' frames), dark, under the belt near the door's rear edge.
    zh = side_top(2.2) - 0.08
    handle = [(side_y(2.30), zh - 0.014), (side_y(2.16), zh - 0.014), (side_y(2.155), zh), (side_y(2.16), zh + 0.014), (side_y(2.30), zh + 0.014)]
    paint("Door.R", handle, SIDE, "Dark", 0.003, 0.1)
    # The cowl's dark grille and the wipers parked at the windscreen's foot (the left one
    # the right one's mirror image).
    cowl = [(0.0, side_y(BONNET[1] + 0.008)), (0.72, side_y(BONNET[1] + 0.008)), (0.70, side_y(SCREEN[0] + 0.01)), (0.0, side_y(SCREEN[0] + 0.01))]
    paint("Shell", cowl, TOP, "Dark", 0.003, 0.1)
    paint("Shell", strip([(0.04, side_y(1.09)), (0.6, side_y(1.115))], 0.012), TOP, "Dark", 0.008, 0.1)

    # Shut lines: the doors' edges, the bonnet's edge, the tailgate's sides.
    line = 0.007
    for piece, edges in (("Door.R", DOOR), ("RearDoor.R", REAR_DOOR)):
        for x in edges:
            z0 = ring(x)[ROCKER][2] + 0.005
            paint(piece, strip([(side_y(x), z0), (side_y(x), side_top(x))], line), SIDE, "Dark", 0.002, 0.03)
    xs = [lerp(BONNET[0] + 0.01, BONNET[1], i / 12) for i in range(13)]
    edge = [(ring(x)[PILLAR][1], side_y(ring(x)[PILLAR][0])) for x in xs]
    paint("Bonnet", strip(edge + [(0.0, edge[-1][1])], line), TOP, "Dark", 0.002, 0.05)
    paint("Hatch", strip([(gate + 0.004, BUMPER_LINE[1] + 0.02), (gate + 0.004, zf), (glass + 0.003, zf + 0.03), (glass + 0.003, 1.735)], line), REAR, "Dark", 0.002, 0.03)
    paint("Hatch", strip([(0.0, BUMPER_LINE[1] + 0.025), (gate + 0.004, BUMPER_LINE[1] + 0.025)], line), REAR, "Dark", 0.002, 0.05)


def mirror(pieces):
    """The door mirror: a big square pod on a dark sail at the window's front corner, its
    glass facing back."""
    mesh = pieces.mesh("Mirror.R")
    x, z = DOOR[0] + 0.11, side_top(DOOR[0] + 0.09) + 0.085
    base = ring(DOOR[0] + 0.09)[BELT_POINT][1]

    def pod(s):
        # Seen from the side: a rounded front, a flat back (the glass), square.
        hl, hh = 0.06 * (1 - 0.15 * s), 0.075 * (1 - 0.08 * s)
        return [(0.8 * hl, -hh), (-0.6 * hl, -hh), (-hl, -0.5 * hh), (-hl, 0.6 * hh), (-0.5 * hl, hh), (0.8 * hl, hh)]

    sail = [(0.09, -0.10), (-0.07, -0.10), (-0.04, -0.06), (0.06, -0.06)]
    mesh.solid([section(x - 0.02, base - 0.012, z, sail), section(x - 0.01, base + 0.05, z + 0.02, sail)], "Dark")
    rings = [section(x, base + 0.04 + 0.17 * s, z, pod(s)) for s in (0.0, 0.5, 1.0)]
    tip = [(dx * 0.8, dz * 0.8) for dx, dz in pod(1.0)]
    rings.append(section(x + 0.004, base + 0.225, z, tip))
    mesh.solid(rings, "Paint")
    a0, a1 = base + 0.05, base + 0.205
    back = x + 0.8 * 0.06 * 0.85 + 0.003
    glass = [P(back, a0, z - 0.064), P(back, a1, z - 0.06), P(back, a1, z + 0.06), P(back, a0, z + 0.064)]
    pieces.face("Mirror.R", glass, (0, -1, 0), "Glass")


def add_ons(pieces):
    # Front lip: a splitter under the bumper standing out round the nose to the arches,
    # a raised edge along its front, dark underneath.
    z0 = LOW(0.06) - 0.012
    plan = [(0.0 + shift(0.0, f) - 0.035, f * (half_width(0.0) + 0.01)) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)]
    plan += [(s + shift(s, 1.0), half_width(s) + 0.012) for s in (0.15, 0.28, ARCH_STARTS[0] - 0.08)]
    plan += [(ARCH_STARTS[0] - 0.08, half_width(0.4) - 0.07), (0.25, half_width(0.25) - 0.12), (0.16, 0.0)]
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.012, z0, "Paint", "Dark")
    front = plan[:7]
    for p, q in zip(front, front[1:]):
        fence = [P(p[0], p[1], z0), P(q[0], q[1], z0), P(q[0], q[1], z0 + 0.025), P(p[0], p[1], z0 + 0.025)]
        pieces.face("FrontLip", fence, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a chunky sill box between the flares, its face square with a step.
    profile = [(-0.05, 0.165), (0.03, 0.165), (0.036, 0.20), (0.026, 0.215), (0.028, 0.27), (0.005, 0.30)]
    x0, x1 = ARCH_ENDS[0] + FLARE + 0.005, ARCH_STARTS[1] - FLARE - 0.005
    xs = [lerp(x0, x1, i / 6) for i in range(7)]
    rings = [[P(x, half_width(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Roof spoiler: a wedge over the tailgate's glass from the roof's rear edge, following
    # its crown, between the D pillars' tops.
    mesh = pieces.whole("RearSpoiler")
    rw = ROOF_HALF - 0.015 - 0.01
    rings = []
    for f in [-1, -0.9, -0.6, -0.3, 0, 0.3, 0.6, 0.9, 1]:
        a = f * rw
        drop = 0.02 * abs(f) ** 1.5 + (0.03 if abs(f) == 1 else 0.0)
        front, back = REAR_GLASS[0] - 0.22, REAR_GLASS[0] + 0.07
        zf, zb = UP(front) - drop, UP(REAR_GLASS[0] - 0.01) - drop
        wedge = [(back - front, -0.035), (0.0, -0.004), (0.02, 0.012), (back - front, 0.018)]
        rings.append([P(front + dx, a, zf + (zb - zf) * dx / (back - front) + dz) for dx, dz in wedge])
    mesh.solid(rings, "Paint")
    # The wing: an aerofoil over the roof's rear edge on two stands from the glass
    # hatch's top frame, with square end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = REAR_GLASS[0] - 0.05, UP(REAR_GLASS[0]) + 0.10
    span = 0.82 * half_width(x0)
    chord = 0.24
    foil = [(chord, 0.018), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.026)]
    rings = [section(x0 - 0.12, a, zt, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.5 * span
        # From the glass's top frame (on the tailgate's face) up and forward to the wing.
        stand = [(0.125, -0.16), (0.10, -0.16), (0.06, 0.005), (0.10, 0.005)]
        mesh.solid([section(x0 - 0.05, a - 0.007, zt, stand), section(x0 - 0.05, a + 0.007, zt, stand)], "Dark")
        plate = [(chord + 0.02, -0.025), (-0.01, -0.025), (-0.01, 0.05), (chord + 0.02, 0.05)]
        mesh.solid([section(x0 - 0.12, side * span - 0.004, zt, plate), section(x0 - 0.12, side * span + 0.004, zt, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with four dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + FLARE, LENGTH - 0.01
    half = half_width(x1) - 0.16
    z0, z1 = LOW(x0) - 0.012, LOW(x1 - 0.02) - 0.006
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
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
