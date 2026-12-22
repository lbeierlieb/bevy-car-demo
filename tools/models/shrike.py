"""The Shrike: a rear-engined 2+2 sports coupé of the twenty-twenties, shaped like the
rear-engined coupé of 2019 (proportions and silhouette, from its four-view drawing: a
teardrop roof peaking over the driver and falling in one ever-steeper sweep over the long
rear glass and the engine lid to a low tail, a short low front lid dipping between wings
that stand up round the wheels, a short steep windscreen swept far round in plan, a
greenhouse pinched to the rear over wide hips, long doors, small side windows whose
quarter glass tapers to a point, a nose and a tail rounded far in plan), with a face, tail
and lamps of its own: slim lamps across the nose's corners, a low wide intake, slim tail
lamps in the tail's corners with a louvred grille on the engine lid between them.

    tools/models/build.sh shrike [--render DIR [--add-ons] [--wide] [--views ...]]  (renders smooth always)

How it is made (the Corwin's blueprint as the Vireo has it, `vireo.py`): one loft of rings
(the right half's section) at stations from the nose to the tail. Every ring has the same
points, each with its own rule:

    0-3    the floor: the middle, two points between (in an arch the well's wall and
           top), its edge
    4-8    the lower side: the sill, tucked in under the side, up to the side's widest
           line (the bumpers' top line at the ends)
    9-13   the shoulder: the side's widest line again (no ledge: the point is kept for
           the pieces' cuts), then a round (`shoulder`) up and in to the top's first
           point
    14-18  the side glass: its foot (the belt), its frame's inner edges with the glass's
           middle between, its top; over the nose the wing's crest and its inner slope
    19-25  the top: the roof's edge, the screens' edge (over the nose the valley between
           wing and lid: the lid's edge), their frame's inner edge, on to the middle

The ends (`car.End`): the rings are bowed in plan, so a bumper's face keeps its section
round the nose, and cut to the plan's outline beyond the bow's reach. Bumper and body
share one outline: a bumper's top edge is a crease across the middle (the lamps' panel
and the tail's slope start there) and runs out into the shoulders' round at the corners.
The windscreen's
foot is swept far forward in the middle (`sweep`), the front lid's rear edge with it.

The top's points go by what the car is there. Over the nose (`hood`) the wing's crest
stands over the lid between a valley each side; the heights go by where a point is along
the car (`top_z`), so the wings rise round the nose's corners. From the windscreen's top
back (`rear`) they follow lines drawn along the car: the belt, the side glass's top, which
comes down to the belt at the quarter window's point and runs on as the crease between
the hips' tops and the cabin's flank, and the screens' edge, which that crease joins on
the engine lid.

The loft is one welded skin (`car.loft`'s `weld`, see "Welded skins" in `car.py`): glass,
pillars, frames and every piece meet on shared corners. Pillars and window frames are
bands of the loft (`frames`); what crosses the bands is a patch (`patches`): the rounded
corners of the windscreen and the rear glass, the raked B pillar. Decals are only details
lifted off it (lamps, intakes, the grille, shut lines).

Edges meant to be crisp meet at more than `SMOOTH` (`car.SMOOTH_ANGLE`) or between two
tones, soft ones at well under: the game shades it smooth at that angle (the file's
"smooth" line), and its renders are smooth too.

Coordinates while building: x from the nose (the front bumper's face), a across to the
right, z up; `P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# Shaded smooth in the game and the renders (the file's "smooth" line): sharp where faces
# meet at more than this (degrees) or two tones meet.
SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/shrike/chassis.ron`): the 3.6's staggered wheels.
LENGTH = 4.52
FRONT_OVERHANG = 1.00
WHEELBASE = 2.45
TRACK = (1.59, 1.56)
RADIUS = (0.3353, 0.3455)  # 235/40 R19, 305/30 R20
TIRE_WIDTH = (0.235, 0.305)
# The wide trims' wheels (for the renders with --wide).
WIDE_TRACK = (1.61, 1.61)
WIDE_RADIUS = (0.3433, 0.3515)
WIDE_TIRE = (0.255, 0.325)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.045
WELL_CLEARANCE = (0.14, 0.03)  # inside the wheels: the front ones steer
FLOOR = 0.12
# The body's half-width: at the front wings, and at the hips (over the rear tires' outer
# faces, a little more than the chassis' width says).
HALF_FRONT, HALF_REAR = 0.918, 0.933

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, side_y, outline, section = FRAME.P, FRAME.side_y, FRAME.outline, FRAME.section
clamp, lerp, strip, smooth = car.clamp, car.lerp, car.strip, car.smooth

ARCH_R = tuple(r + ARCH_CLEARANCE for r in RADIUS)
ARCH_STARTS = (AXLES[0] - ARCH_R[0], AXLES[1] - ARCH_R[1])
ARCH_ENDS = (AXLES[0] + ARCH_R[0], AXLES[1] + ARCH_R[1])
ARCH_N = 10  # an arch's stations: its half circle in this many steps


def arch_station(axle, i):
    """The i-th station of an arch (0 its front edge, `ARCH_N` its rear)."""
    return round(AXLES[axle] - (ARCH_R[axle] - 1e-4) * math.cos(math.pi * i / ARCH_N), 5)


# The ends in plan: both rounded far round, the tail the more. One outline each for the
# bumper and the body over it (no ledge between: the bumper's top edge runs out into the
# round of the shoulders at the corners). The reaches stop short of the arches.
NOSE_PLAN = ([(0.0, 0.0), (0.2, 0.012), (0.365, 0.055), (0.548, 0.13), (0.671, 0.205), (0.766, 0.285), (0.814, 0.36), (0.844, 0.44), (0.872, 0.52), (0.895, 0.59), (0.91, 0.65), (HALF_FRONT, 0.72)], 0.58, 0.35)
TAIL_PLAN = ([(0.0, 0.0), (0.25, 0.012), (0.469, 0.07), (0.614, 0.15), (0.698, 0.23), (0.761, 0.31), (0.804, 0.39), (0.84, 0.47), (0.873, 0.53), (0.90, 0.58), (0.922, 0.64), (HALF_REAR, 0.72)], 0.60, 0.35)
NOSE = car.End(low=NOSE_PLAN, top=NOSE_PLAN, ledge=0.03, blend=0.012, reach=(0.55, 0.55), half=HALF_FRONT)
TAIL = car.End(low=TAIL_PLAN, top=TAIL_PLAN, ledge=0.03, blend=0.012, reach=(0.53, 0.53), half=HALF_REAR)
# The side between the ends: the front wings, a waist along the doors, the hips.
WAIST = car.Curve([(0.7, HALF_FRONT), (1.3, 0.916), (1.7, 0.897), (2.0, 0.888), (2.5, 0.886), (2.8, 0.889), (2.95, 0.905), (3.1, 0.925), (3.25, HALF_REAR), (4.0, HALF_REAR)])

RIM = 0.018  # the dark frames round the side glass
FRAME = 0.012  # and round the windscreen and the rear glass: a thin line

# Stations of the side view's corners.
BONNET = (0.14, 1.52)  # the front lid: its lip, its rear edge (at the sides; the middle is swept ahead)
SCREEN = (1.62, 2.06)  # the windscreen: its foot at the sides, its top
SCREEN_FOOT = SCREEN[0] + 0.016  # its frame across the foot ends here
DOOR = (1.56, 2.787)
SAIL = (1.70, 1.716)  # the door glass starts here, and its frame's front end
REAR = (arch_station(1, 2), arch_station(1, 8))  # the rear glass: top, foot (stations of the rear arch)
TIP = arch_station(1, 5)  # the quarter window's point
BULKHEAD = 3.40  # the cabin's rear wall: behind it the engine's bay
LIP = 4.375  # the engine lid's rear edge
PANEL = 4.415  # the rear bumper's top edge on the tail's slope (the tail lamps over it)
FENDER = round(ARCH_STARTS[0] - 1e-3, 5)  # the fenders start at the arches: ahead the shell's nose, the lamps on it
CHIN = (0.22, 4.2)  # the bumpers' undersides end here

# The centreline's top: the bumper's face and top, the lamps' panel, the front lid, the
# windscreen, the roof, the rear glass, the engine lid, the tail panel, the bumper.
UP = car.Curve([
    (0.0, 0.47), (0.001, 0.545), (0.004, 0.560), (0.012, 0.568), (NOSE.ledge, 0.578),
    (0.06, 0.598), (0.10, 0.625), (BONNET[0], 0.648), (0.2, 0.668), (0.3, 0.698), (0.4, 0.727),
    (0.5, 0.754), (0.6, 0.779), (0.8, 0.826), (1.0, 0.866), (1.2, 0.899), (1.36, 0.925),
    (1.40, 0.950), (1.48, 0.999), (1.56, 1.045), (1.64, 1.087), (1.72, 1.128), (1.80, 1.165),
    (1.88, 1.200), (1.96, 1.230), (2.0, 1.242), (2.04, 1.253), (2.08, 1.263), (2.12, 1.272),
    (2.2, 1.281), (2.3, 1.287), (2.4, 1.290), (2.5, 1.290), (2.6, 1.287), (2.7, 1.281),
    (2.8, 1.273), (2.9, 1.259), (3.0, 1.246), (3.1, 1.225), (3.2, 1.204), (3.3, 1.181),
    (3.4, 1.157), (3.5, 1.131), (3.6, 1.105), (3.7, 1.077), (3.8, 1.048), (3.9, 1.019),
    (4.0, 0.989), (4.1, 0.958), (4.2, 0.927), (4.3, 0.893), (4.36, 0.868), (LIP, 0.860),
    (4.378, 0.853), (4.385, 0.843), (PANEL, 0.802), (4.44, 0.770), (4.48, 0.716),
    (4.505, 0.678), (LENGTH - 0.004, 0.648), (LENGTH - 0.001, 0.635), (LENGTH, 0.50),
])
COWL = 1.36  # the windscreen's foot in the middle
SWEEP = (SCREEN[0] - COWL, 0.06)  # how far ahead of its ends the windscreen's middle is: foot, top
# The underside: the chin, the floor, the rear valance. (The bumpers' faces follow the
# side's points, see `ring`, so they keep their section round the corners.)
LOW = car.Curve([
    (0.0, 0.47), (0.001, 0.43), (0.008, 0.30), (NOSE.ledge, 0.235), (0.06, 0.205), (0.1, 0.19),
    (0.2, 0.175), (0.45, 0.16), (0.7, 0.14), (0.9, FLOOR), (3.6, FLOOR), (3.9, 0.165),
    (4.15, 0.225), (4.35, 0.265), (LENGTH - 0.05, 0.285), (LENGTH - 0.03, 0.31),
    (LENGTH - 0.008, 0.34), (LENGTH - 0.001, 0.42), (LENGTH, 0.50),
])
# The side's widest line: the bumpers' top line at the ends.
BZ = car.Curve([(0.0, 0.578), (0.5, 0.585), (1.2, 0.62), (3.0, 0.62), (3.9, 0.645), (LENGTH, 0.648)])
# The front wings' crests (from where they leave the lid's height).
ZW = car.Curve([
    (BONNET[0], UP(BONNET[0])), (0.2, 0.679), (0.3, 0.730), (0.4, 0.775), (0.5, 0.820), (0.6, 0.860),
    (0.7, 0.883), (0.8, 0.895), (1.0, 0.910), (1.2, 0.927), (1.3, 0.931), (1.45, 0.930), (SCREEN[0], 0.922),
])
CREST = 0.705  # the crests' place across, running into the A pillars' feet
VALLEY = (0.16, 0.37, 0.645)  # the valley between wing and lid: across at this station, and at the windscreen's foot
LID_CROWN = 0.028  # the valley lies this far under the lid's middle

# The lines along the cabin and the tail, by station: (across, height).
# The belt: the side glass's foot, from the A pillar's foot to the quarter window's point.
BELT_A = car.Curve([(SCREEN[0], CREST), (2.0, 0.735), (2.5, 0.735), (2.76, 0.725), (2.92, 0.708), (3.08, 0.69), (3.24, 0.665), (3.32, 0.648), (3.40, 0.622), (TIP, 0.60)])
BELT = car.Curve([(SCREEN[0], ZW(SCREEN[0])), (1.8, 0.915), (2.04, 0.920), (2.4, 0.930), (2.8, 0.942), (3.0, 0.950), (3.2, 0.959), (3.4, 0.967), (TIP, 0.972)])
# The side glass's top, down to the point, then the crease between the hips' tops and the
# cabin's flank, until it meets the engine lid's edge.
GT_A = car.Curve([(SCREEN[1], 0.585), (2.12, 0.582), (2.2, 0.578), (2.28, 0.565), (2.36, 0.557), (2.44, 0.552), (2.6, 0.55), (2.9, 0.55), (3.16, 0.56), (3.32, 0.572), (TIP, 0.60), (3.64, 0.587), (3.8, 0.558), (3.96, 0.53), (4.12, 0.506), (4.2, 0.49), (4.3, 0.46)])
GT_Z = car.Curve([(SCREEN[1], 1.150), (2.12, 1.171), (2.2, 1.194), (2.3, 1.211), (2.4, 1.220), (2.5, 1.219), (2.6, 1.214), (2.8, 1.191), (3.0, 1.153), (3.2, 1.101), (3.3, 1.068), (3.4, 1.022), (TIP, 0.972), (3.6, 0.951), (3.8, 0.940), (4.0, 0.922), (4.2, 0.915), (4.4, 0.90)])
# The screens' edge (along the roof the line between them), and how far it lies under the
# middle.
RAIL_A = car.Curve([(SCREEN[1], 0.525), (2.3, 0.50), (2.6, 0.485), (REAR[0], 0.49), (REAR[1], 0.49), (4.0, 0.485), (4.2, 0.47), (LIP, 0.45), (LENGTH, 0.40)])
RAIL_DROP = car.Curve([(SCREEN[1], 0.055), (2.4, 0.036), (2.8, 0.034), (3.2, 0.040), (3.5, 0.048), (REAR[1], 0.042), (4.0, 0.030), (4.2, 0.016), (LIP, 0.010), (LENGTH, 0.006)])

# Ring points.
G, EDGE, WELL, SILL, L1, L2, L3, BUMP, LEDGE, U1, U2, U3, SH = range(1, 14)
FOOT, FOOT_RIM, GMID, TOP_RIM, GTOP, PM, RAIL, SCREEN_RIM, T1, T2, T3, MID = range(14, 26)
TOP = MID - FOOT + 1  # how many points the top has


def low_half(s):
    """The half-width of the lower side (the bumpers', the sills')."""
    nose = NOSE.half(0, s) if s < 0.9 else 9.0
    tail = TAIL.half(0, LENGTH - s) if s > 3.5 else 9.0
    return min(nose, tail, WAIST(s))


def sweep(s, a):
    """How far behind its station a top point sits, for the windscreen's curve in plan
    (ahead: negative): the lid's rear and the roof's front follow it, fading out."""
    if s <= SCREEN[0]:
        if a >= CREST:
            return 0.0
        return -SWEEP[0] * smooth((s - 0.55) / (SCREEN[0] - 0.55)) * (1 - (a / CREST) ** 2.2)
    if a >= 0.5:
        return 0.0
    return -SWEEP[1] * (1 - smooth((s - SCREEN[1]) / 0.4)) * (1 - (a / 0.5) ** 2)


def top_x(s, a):
    return s + NOSE.top_shear(s, a) - TAIL.top_shear(LENGTH - s, a) + sweep(s, a)


def tip(s):
    """0 on the bumper and its top, 1 from the lid's lip on."""
    return smooth((s - NOSE.ledge) / (BONNET[0] - NOSE.ledge))


def cabin(s):
    """0 over the lid, 1 at the windscreen's foot."""
    return smooth((s - 1.25) / (SCREEN[0] - 1.25))


def lid_up(p):
    """The lid's height along the middle, carried on level past the cowl: what the lid's
    sides and the windscreen's foot beside the middle go by (the centreline climbs the
    windscreen from the cowl)."""
    return UP(min(p, COWL))


def valley(s):
    return lerp(VALLEY[1], VALLEY[2], clamp((s - VALLEY[0]) / (SCREEN[0] - VALLEY[0])))


def top_z(p, a, ac, av, t):
    """The nose's top at `p` along the car and `a` across: the lid, a little crowned, in
    to the valley `av`; from there the wing's inner slope up to its crest at `ac`."""
    zc = lid_up(p)
    zv = zc - LID_CROWN * t
    if a <= av:
        return zc - LID_CROWN * t * (a / av) ** 2
    zw = zv + max(ZW(p) - zv, 0.0) * t if p > BONNET[0] else zc
    # Steep out of the valley, rounding over to the crest: the wing stands up beside the
    # lid, the valley a crease along the lid's edge.
    return zv + (zw - zv) * (1 - (1 - clamp((a - av) / max(ac - av, 1e-6))) ** 2)


FLOOR_EDGE = 0.05  # the floor's edge lies this far inside the side (more under the doors)
FLOOR_POINTS = (0.5, 0.8)  # the floor's points between its middle and its edge


def tip_across(s):
    """The top's points across at a tip (`FOOT` to `MID`): where the lower side's points
    are across on the bumper's face (see `ring`: the floor's points, the side's at its
    end), so the face's bands run straight up and down it from the tip's line."""
    wb = low_half(s)
    edge = wb - FLOOR_EDGE
    return [wb] * 5 + [wb - 0.008] + [edge] * 3 + [f * edge for f in reversed(FLOOR_POINTS)] + [0.0]


def tip_blend(s):
    """0 at the tips and on the bumpers' faces (the top's points as `tip_across`), 1 from
    a little behind them (the top's own layout). Over a longer way at the tail, whose top
    falls steeply to it: swung round over a short one, the top's points sheared the
    bumper's corner into a crease under the tail lamps."""
    if s > LENGTH / 2:
        return smooth((LENGTH - s - 0.004) / 0.10)
    return smooth((s - 0.004) / 0.05)


def hood(s):
    """The top's points over the nose and the lid: (x, a, z). The wing's crest (the side
    glass's foot point), its inner slope down to the valley (the screens' edge point: the
    lid's edge), and in to the middle. Near the windscreen the slope's points gather at
    the crest: the A pillar's foot."""
    wt = low_half(s)
    k, t = cabin(s), tip(s)
    ac = min(CREST, wt - 0.21 * smooth(s / 0.5))
    av = min(valley(s), ac - 0.06)
    us = [0.0] + [lerp(u, v, k) for u, v in zip((1 / 6, 2 / 6, 3 / 6, 4 / 6, 5 / 6), (0.03, 0.06, 0.09, 0.12, 0.55))] + [1.0]
    across = [lerp(ac, av, u) for u in us] + [av] + [f * av for f in (0.72, 0.46, 0.22, 0.0)]
    across = [lerp(u, v, tip_blend(s)) for u, v in zip(tip_across(s), across)]
    out = []
    for a in across:
        p = s + sweep(s, a) + t * NOSE.top_shear(s, a)
        out.append((top_x(s, a), a, top_z(p, a, ac, av, t)))
    return out


def rear(s):
    """The top's points from the windscreen's top back to the tail's tip, by the lines
    along the car: the belt (to the quarter window's point), the side glass's top and
    the crease it runs on as, the screens' edge, and in to the middle."""
    ar, drop = RAIL_A(s), RAIL_DROP(s)

    def z(a):
        return UP(s + sweep(s, a)) - drop * (a / ar) ** 2

    rail = (ar, z(ar))
    gt = (GT_A(s), GT_Z(s))
    if gt[0] <= ar + 1e-4 or gt[1] >= rail[1] - 1e-4 or s > 4.3:
        gt = rail  # the crease has joined the lid's edge
    foot = (BELT_A(s), BELT(s)) if s < TIP else gt
    # Between the glass's top and the roof: rounded out; behind the point the cabin's
    # flank is hollow, rising out of the hip's top.
    da, dz = gt[0] - rail[0], rail[1] - gt[1]
    bulge = lerp(0.08, -0.12, smooth((s - 3.2) / 0.4))
    pm = ((gt[0] + rail[0]) / 2 + bulge * dz, (gt[1] + rail[1]) / 2 + bulge * da)
    points = [foot] * 4 + [gt, pm, rail, rail] + [(f * ar, z(f * ar)) for f in (0.74, 0.5, 0.25, 0.0)]
    if tip_blend(s) < 1:
        across = [lerp(u, v[0], tip_blend(s)) for u, v in zip(tip_across(s), points)]
        points = [(a, z(a)) for a in across]
    return [(top_x(s, a), a, zz) for a, zz in points]


def between(s, s0, s1, a, b, centre):
    """The top's points between two layouts (a at station s0, b at s1): straight from each
    point to its like, the heights as their drops under the middle, which follows the
    centreline (`centre`: the middle's x at s)."""
    t = (s - s0) / (s1 - s0)
    up = UP(centre)
    out = []
    for p, q in zip(a, b):
        under = lerp(a[-1][2] - p[2], b[-1][2] - q[2], t)
        out.append((s + lerp(p[0] - s0, q[0] - s1, t), lerp(p[1], q[1], t), up - under))
    return out


_LAYOUTS = {}


def layout(name):
    if name not in _LAYOUTS:
        _LAYOUTS[name] = {"foot": lambda: hood(SCREEN[0]), "head": lambda: rear(SCREEN[1])}[name]()
    return _LAYOUTS[name]


def top_points(s):
    """The top's points at station s: (x, a, z), `FOOT` to `MID`."""
    if s <= SCREEN[0]:
        return hood(s)
    if s >= SCREEN[1]:
        return rear(s)
    t = (s - SCREEN[0]) / (SCREEN[1] - SCREEN[0])
    points = between(s, *SCREEN, layout("foot"), layout("head"), s - lerp(*SWEEP, t))
    # The glass's foot stands on the belt.
    a = BELT_A(s)
    points[0] = (top_x(s, a), a, BELT(s))
    return points


def shoulder(b, f, n=2.6):
    """The round between the side and the top: four points (across, height) between `b`
    (the side's top, where it stands upright) and `f` (where the top begins, lying nearly
    flat), on a superellipse of power `n`, where it has turned by a fifth, two, three and
    four fifths of the quarter turn, so the faces between meet at well under `SMOOTH`."""
    (a0, z0), (a1, z1) = b, f
    wide, high = a0 - a1, z1 - z0
    if wide < 1e-6 or high < 1e-6:
        return [(lerp(a0, a1, i / 5), lerp(z0, z1, i / 5)) for i in range(1, 5)]
    e = 2 / n
    out = []
    for turn in (18, 36, 54, 72):
        t = math.atan((high / wide * math.tan(math.radians(turn))) ** (1 / (2 - e)))
        out.append((a1 + wide * math.cos(t) ** e, z0 + high * math.sin(t) ** e))
    return out


def arch_at(s):
    for axle in (0, 1):
        if abs(s - AXLES[axle]) < ARCH_R[axle]:
            return axle, s - AXLES[axle], ARCH_R[axle]
    return None


def frames(s, points):
    """The frames' inner edges at station s, on the straight between the glass's edges: a
    frame's width in from each edge, or on the edge itself where the glass has no frame
    (the band left out); the side glass's middle between its two."""

    def inset(p, q, width, most):
        """The point `width` from p towards q (at most `most` of the way)."""
        t = min(width / max(math.dist(p, q), 1e-9), most)
        return tuple(lerp(u, v, t) for u, v in zip(p, q))

    out = list(points)
    if s >= SCREEN[0] - 1e-9:
        foot, top = points[FOOT], points[GTOP]
        if SAIL[0] - 1e-9 <= s <= TIP + 1e-9:
            out[FOOT_RIM], out[TOP_RIM] = inset(foot, top, RIM, 0.45), inset(top, foot, RIM, 0.45)
        else:
            out[FOOT_RIM], out[TOP_RIM] = foot, top
        out[GMID] = tuple(lerp(u, v, 0.5) for u, v in zip(out[FOOT_RIM], out[TOP_RIM]))
    glass = SCREEN[0] - 1e-9 <= s <= SCREEN[1] + 1e-9 or REAR[0] - 1e-9 <= s <= REAR[1] + 1e-9
    out[SCREEN_RIM] = inset(points[RAIL], points[T1], FRAME, 0.8) if glass else points[RAIL]
    return out


def tuck(s):
    """How much of its tuck under the side's widest line the lower side has: none round
    the arches (their lips stand in the side's plane) and at the ends."""
    near = min(abs(s - e) for e in ARCH_STARTS + ARCH_ENDS)
    inside = any(a < s < b for a, b in zip(ARCH_STARTS, ARCH_ENDS))
    return 0.0 if inside else smooth(near / 0.3) * smooth(s / 0.3) * smooth((LENGTH - s) / 0.3)


def ring(s):
    """The right half's section at station s: (x, a, z) from the floor's middle round the
    side to the top's middle."""
    d = LENGTH - s
    lo = LOW(s)
    wb = low_half(s)
    top = [(x, a, max(z, lo)) for x, a, z in top_points(s)]
    z_top = top[0][2]
    arch = arch_at(s)
    tk = tuck(s)
    floor_edge = wb - FLOOR_EDGE - 0.03 * tk
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        low = [(min(0.45, wall), lo), (wall, lo), (wall, over), (wb - 0.02, over), (wb, over + 0.008), (wb, 0.30)]
    else:
        low = [(f * floor_edge, lo) for f in FLOOR_POINTS] + [(floor_edge, lo), (floor_edge, lo), (wb - 0.03 - 0.025 * tk, lo + 0.035), (wb - 0.008 - 0.022 * tk, max(0.30, lo + 0.095))]
    bz = BZ(s)
    side = low[3:] + [(wb - 0.008 * tk, max(0.44, lo + 0.19)), (wb, bz)]
    fixed, prev = [], lo
    for a, z in side:
        prev = min(max(z, prev), z_top)
        fixed.append((a, prev))
    upper = [(wb, prev)] + shoulder((wb, prev), (top[0][1], z_top))
    out = [(s, 0.0, lo)]
    for a, z in low[:3] + fixed:
        out.append((s + NOSE.shear(0, s, a) - TAIL.shear(0, d, a), a, z))
    for a, z in upper:
        out.append((s + NOSE.top_shear(s, a) - TAIL.top_shear(d, a), a, z))
    if UP(s) - lo < 1e-9:
        # A tip: the ring is a line (bowed), the lower points on it where the top's are, so
        # the two sides of the line share its corners (and the top's are there where the
        # lower side's are on the next rings, see `tip_across`).
        out = [top[max(TOP - 1 - j, 0)] for j in range(FOOT)]
    return frames(s, out + top)


# The B pillar, raked: the door glass's rear edge, the door's (the dark upright between is
# the door frame's), the quarter glass's front edge; at the belt, and how far back at the top.
PILLAR = (DOOR[1] - 0.04, DOOR[1], DOOR[1] + 0.012)
PILLAR_RAKE = 0.05


def stations():
    xs = [0.0, 0.004, 0.012, NOSE.ledge, 0.06, 0.10, BONNET[0], 0.20, 0.30, 0.42, 0.53]
    xs += [1.45, BONNET[1], DOOR[0], SCREEN[0], SCREEN_FOOT, *SAIL, 1.84, SCREEN[1] - 0.06, SCREEN[1]]
    xs += [2.14, 2.26, 2.42, 2.58, PILLAR[0] - 0.005, PILLAR[2] + PILLAR_RAKE + 0.005, 2.95]
    xs += [3.93, 4.05, 4.17, 4.29, LIP, 4.378, 4.385, PANEL]
    xs += [4.44, 4.48, 4.505, LENGTH - 0.004, LENGTH]
    for axle in (0, 1):
        xs = [x for x in xs if not ARCH_STARTS[axle] - 0.03 < x < ARCH_ENDS[axle] + 0.03]
        xs += [arch_station(axle, i) for i in range(ARCH_N + 1)]
        xs += [AXLES[axle] - ARCH_R[axle] - 1e-3, AXLES[axle] + ARCH_R[axle] + 1e-3]
    return sorted(set(round(x, 5) for x in xs))


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    if xm < NOSE.ledge:
        return "FrontBumper", "Paint", "Inside"
    if xm > PANEL:
        return "RearBumper", "Paint", "Inside"
    front, rear_ = xm < ARCH_STARTS[0], xm > ARCH_ENDS[1]
    if k < SILL:
        if k >= EDGE and any(a < xm < b for a, b in zip(ARCH_STARTS, ARCH_ENDS)):
            return "Shell", "Dark", None  # the wells
        if xm < CHIN[0]:
            return "FrontBumper", "Paint", "Inside"  # the chin's underside
        if xm > CHIN[1]:
            return "RearBumper", "Paint", "Inside"
        return "Shell", "Dark", "Carpet"
    if k < LEDGE and (front or rear_):
        return ("FrontBumper" if front else "RearBumper"), "Paint", "Inside"
    inside = "Trim" if SCREEN[0] - 0.04 < xm < BULKHEAD else "Inside"
    door = DOOR[0] <= xm < DOOR[1]
    if k < FOOT:
        if xm < FENDER:
            return "Shell", "Paint", "Inside"  # the nose's corners, where the lamps are
        if xm < DOOR[0]:
            return "Fender.R", "Paint", inside
        if door and k >= L1:
            return "Door.R", "Paint", "Trim"
        return "Shell", "Paint", inside
    if k < GTOP:
        if xm < SCREEN[0]:
            return ("Fender.R" if xm >= FENDER else "Shell"), "Paint", "Inside"  # the wing's inner slope
        if xm < SAIL[0]:
            return "Shell", "Paint", "Trim"  # the A pillar's foot
        if xm < TIP:
            piece = "Door.R" if door else "Shell"
            if xm < SAIL[1]:
                return piece, "Dark", "Trim"  # the frame's front end
            return (piece, "Glass", None) if k in (FOOT_RIM, GMID) else (piece, "Dark", "Trim")
        return "Shell", "Paint", inside
    # The top.
    if xm < BONNET[0]:
        return "Shell", "Paint", "Inside"  # the lamps' panel
    if xm < BONNET[1]:
        if k >= RAIL:
            return "Bonnet", "Paint", "Inside"
        return ("Fender.R" if xm >= FENDER else "Shell"), "Paint", "Inside"
    if xm < SCREEN[0]:
        return ("Shell", "Dark", "Inside") if k >= RAIL else ("Fender.R", "Paint", "Inside")  # the cowl
    if xm < SCREEN[1]:
        if k < RAIL:
            return "Shell", "Paint", "Trim"  # the A pillar
        return ("Shell", "Dark", "Trim") if k == RAIL or xm < SCREEN_FOOT else ("Shell", "Glass", None)
    if xm < REAR[0]:
        return "Shell", "Paint", "Headliner"
    if xm < REAR[1]:
        if k < RAIL:
            return "Shell", "Paint", inside  # the cabin's flank
        return ("Shell", "Dark", "Trim") if k == RAIL else ("Shell", "Glass", None)
    if xm < LIP and k >= RAIL:
        return "Hatch", "Paint", "Inside"  # the engine lid
    return "Shell", "Paint", "Inside"


XS = stations()
RINGS = [ring(s) for s in XS]
WRAP = car.Wrap(P, lambda: (XS, RINGS))


def before(x):
    """The last station at or before x."""
    return max(s for s in XS if s <= x + 1e-9)


def after(x):
    return min(s for s in XS if s >= x - 1e-9)


def patches():
    """What crosses the loft's bands (see "Patches" in `car.py`): the rounded corners of
    the windscreen's top (with its frame across it) and of the rear glass; the raked B
    pillar between the door's glass and the quarter's."""
    dark, glass, paint = "Dark", "Glass", "Paint"
    out = []

    def corner(x, sx, rx, rd):
        layers = [((FRAME, FRAME), ("Shell", dark, "Trim")), (None, ("Shell", glass, None))]
        far = before(x - rx) if sx < 0 else after(x + rx)
        out.append(car.rounded_corner(WRAP.surface, x, RAIL, sx, 1, rx, rd, far, MID, layers, ("Shell", paint, "Trim"), n=6))

    corner(SCREEN[1], -1, 0.04, 0.045)
    corner(REAR[0], 1, 0.06, 0.07)
    corner(REAR[1], -1, 0.06, 0.07)
    # The B pillar: its edges at each ring point of the glass, by how high that is.
    x0, x1 = before(PILLAR[0]), after(PILLAR[2] + PILLAR_RAKE)
    mid = (PILLAR[0] + PILLAR[2] + PILLAR_RAKE) / 2
    levels = [WRAP.surface(mid, u).z for u in range(FOOT, GTOP + 1)]
    edges = []
    for z in levels:
        back = PILLAR_RAKE * (z - levels[0]) / (levels[-1] - levels[0])
        edges.append([x0] + [x + back for x in PILLAR] + [x1])
    kinds = [("Door.R", glass, None), ("Door.R", dark, "Trim"), ("Shell", dark, "Trim"), ("Shell", glass, None)]
    tiles = []
    for j in range(GTOP - FOOT):
        u = FOOT + j
        for i, (piece, tone, inside) in enumerate(kinds):
            if tone == glass and u in (FOOT, TOP_RIM):
                tone, inside = dark, "Trim"  # the frame along the belt and the top
            a, b = edges[j], edges[j + 1]
            tiles.append(([(a[i], u), (a[i + 1], u), (b[i + 1], u + 1), (b[i], u + 1)], piece, tone, inside))
    out.append(car.Patch(x0, x1, FOOT, GTOP, tiles))
    return out


def body(pieces):
    car.loft(pieces, [[P(*p) for p in r] for r in RINGS], XS, classify, weld=True, patches=patches())
    # The front trunk's rear wall, and a filler under the windscreen ahead of the game's
    # dashboard; the cabin's rear wall, the engine's bay behind it.
    wall = [P(1.40, 0, FLOOR), P(1.40, 0.66, FLOOR), P(1.40, 0.66, 0.86), P(1.40, 0, 0.88)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.60, 0.31, 0.83), (0.62, 0.32, 0.10), "Trim")
    wall = [P(BULKHEAD, 0, FLOOR), P(BULKHEAD, 0.57, FLOOR), P(BULKHEAD, 0.57, 0.93), P(BULKHEAD, 0, 0.95)]
    pieces.face("Shell", wall, (0, 1, 0), "Trim", "Inside")


def at(s, k):
    """Ring point k at station s: (x, a, z)."""
    return ring(s)[k]


def u_at(s, z, k0=SILL, k1=FOOT):
    """The place along the ring of the side's point at height z, station s."""
    points = ring(s)
    for k in range(k0, k1):
        z0, z1 = points[k][2], points[k + 1][2]
        if z0 <= z <= z1 and z1 > z0:
            return k + (z - z0) / (z1 - z0)
    return float(k0 if z < points[k0][2] else k1)


def u_across(s, a, k0=FOOT):
    """The place along the ring of the top's point `a` across, station s."""
    points = ring(s)
    for k in range(k0, MID):
        a0, a1 = points[k][1], points[k + 1][1]
        if a1 <= a <= a0 and a0 > a1:
            return k + (a0 - a) / (a0 - a1)
    return float(k0 if a > points[k0][1] else MID)


REAR_VIEW = car.REAR


def lens(on, mesh, polygon, cut_at, tones, lift, cell):
    """A lens painted onto the loft in two parts, split along a line with a gap: `cut_at`
    (from, to, gap), the line's ends as (station, place along the ring) and the gap's
    half each side of it in places; `tones` the part on the line's right (lower places
    along the ring) and on its left."""
    p, q, gap = cut_at
    for left, tone in zip((False, True), tones):
        shift = gap if left else -gap
        part = car.cut(polygon, (p[0], p[1] + shift), (q[0], q[1] + shift), left)
        if len(part) >= 3:
            on(mesh, part, tone, lift, cell)


def decals(pieces):
    """The details, lifted off the skin: the lamps, each lens in the tone of its job (see
    "Lamps" in CLAUDE.md) on a dark housing lifted less, the intakes, the engine lid's
    grille, shut lines, handles."""
    on = WRAP.paint
    bvh = pieces.bvh()
    shell, bumper = pieces.mesh("Shell"), pieces.mesh("FrontBumper")

    def paint(name, polygon, view, tone, lift=0.004, cell=0.04):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    # The head lamps: slim, across the nose's corners on the panel under the lid's lip,
    # their inner ends cut aslant; the outer end, round the corner, the amber indicator.
    s0, s1 = 0.062, 0.128
    for tone, grow, lift in (("Dark", 0.0, 0.003), (None, -0.007, 0.006)):
        t0, t1 = s0 - grow, s1 + grow
        inner = (u_across(t0, 0.30 - grow), u_across(t1, 0.42 - grow))
        outer = (U1 + 0.6 - 8 * grow, U3 + 0.2 + 8 * grow)
        unit = [(t0, inner[0]), (t0, outer[0]), (t1, outer[1]), (t1, inner[1])]
        if tone:
            on(shell, unit, tone, lift, (0.05, 3.0))
        else:
            split = ((t0, u_across(t0, 0.665)), (t1, u_across(t1, 0.625)), 0.12)
            lens(on, shell, unit, split, ("Indicator", "HeadLamp"), lift, (0.05, 3.0))
    # The low wide intake in the bumper's face, round the nose: a recess (its wall in the
    # body's darker colour round a dark mouth) with two bars across and slats down it; a
    # small fog lamp in each of its outer ends.
    lo, hi, end = 0.0125, 0.0022, 2.75
    on(bumper, [(hi - 0.0007, 0.0), (hi - 0.0007, end + 0.12), (lo + 0.0008, end - 0.08), (lo + 0.0008, 0.0)], "Inside", 0.002, (0.05, 3.0))
    on(bumper, [(hi, 0.0), (hi, end), (lo, end - 0.2), (lo, 0.0)], "Dark", 0.003, (0.05, 3.0))
    fog = (2.1, 2.55)  # the fog lamps' places along the ring
    for s in (0.0052, 0.0088):
        on(bumper, [(s, 0.0), (s, fog[0] - 0.06), (s + 0.0006, fog[0] - 0.06), (s + 0.0006, 0.0)], "Trim", 0.006, (0.05, 3.0))
    for u in (0.0, 0.7, 1.4, fog[0] - 0.1):
        w = 0.015 if u else 0.0  # (the middle one is mirrored onto the left half)
        on(bumper, [(hi + 0.0003, u - w), (hi + 0.0003, u + 0.015), (lo - 0.0003, u + 0.015), (lo - 0.0003, u - w)], "Trim", 0.006, (0.05, 3.0))
    for tone, grow, lift in (("Metal", 0.0, 0.005), ("FogLamp", -0.0006, 0.007)):
        on(bumper, [(0.0045 - grow, fog[0] - 6 * grow), (0.0045 - grow, fog[1] + 6 * grow), (0.0098 + grow, fog[1] + 6 * grow), (0.0098 + grow, fog[0] - 6 * grow)], tone, lift, (0.05, 3.0))
    # A side repeater on each front wing, behind the arch.
    fender = pieces.mesh("Fender.R")
    for tone, grow, lift in (("Dark", 0.004, 0.003), ("Indicator", 0.0, 0.006)):
        r0, r1 = 1.43 - grow, 1.48 + grow
        on(fender, [(r0, u_at(r0, 0.70 - grow)), (r1, u_at(r1, 0.706 - grow)), (r1, u_at(r1, 0.716 + grow)), (r0, u_at(r0, 0.712 + grow))], tone, lift, (0.3, 1.0))

    # The tail lamps: slim, in the tail's corners under the lid's edge, from the panel round
    # onto the side, tapering there: tail and brake lamp in the middle, the amber indicator
    # round the corner, the reverse lamp at the inner end.
    s0, s1 = LIP + 0.005, PANEL - 0.002
    for tone, grow, lift in (("Dark", 0.0, 0.003), (None, -0.0025, 0.006)):
        t0, t1 = s0 - grow, s1 + grow
        g = -grow * 12
        unit = [(t0, U2 + 0.3 + g), (t1, U1 + 0.5 + g), (t1, T1 + 0.4 - g), (t0, T1 + 0.4 - g)]
        if tone:
            on(shell, unit, tone, lift, (0.05, 3.0))
            continue
        corner, inner = U3 + 0.45, T1 - 0.45
        for part, tone_ in (
            (car._clip(unit, 1, corner - 0.06, False), "Indicator"),
            (car._clip(car._clip(unit, 1, corner + 0.06, True), 1, inner - 0.06, False), "TailBrake"),
            (car._clip(unit, 1, inner + 0.06, True), "ReverseLamp"),
        ):
            on(shell, part, tone_, lift, (0.05, 3.0))
    # The third brake lamp: a strip inside the rear glass's top edge.
    for tone, grow, lift in (("Dark", 0.004, 0.003), ("BrakeLamp", 0.0, 0.006)):
        b0, b1 = REAR[0] + 0.02 - grow, REAR[0] + 0.04 + grow
        on(shell, [(b0, u_across(b0, 0.17 + grow)), (b1, u_across(b1, 0.17 + grow)), (b1, MID), (b0, MID)], tone, lift, (0.3, 1.0))
    # The rear bumper: the plate's recess; one rear fog lamp low on the driver's side (the
    # left), a reflector like it on the other (`TailLamp`: only a colour here).
    paint("RearBumper", [(0.0, 0.445), (0.255, 0.445), (0.26, 0.45), (0.26, 0.565), (0.255, 0.57), (0.0, 0.57)], REAR_VIEW, "Inside", 0.003, 0.3)
    fog = lambda grow: car.rounded(0.30 - grow, 0.45 + grow, 0.372 - grow, 0.398 + grow, (0.01,) * 4)  # noqa: E731
    paint("RearBumper", fog(0.005), REAR_VIEW, "Dark", 0.003, 0.2)
    car.left_only(pieces, bvh, "RearBumper", fog(0.0), REAR_VIEW, "RearFog", "TailLamp", 0.006, 0.2)
    # The engine lid's grille between them: dark, with body-coloured louvres across.
    hatch = pieces.mesh("Hatch")
    g0, g1 = 3.95, 4.31
    edge = lambda s: u_across(s, 0.40, RAIL + 1)  # noqa: E731
    on(hatch, [(g0, edge(g0)), (g1, edge(g1)), (g1, MID), (g0, MID)], "Dark", 0.003, (0.05, 1.0))
    for i in range(1, 8):
        s = lerp(g0, g1, i / 8)
        on(hatch, [(s - 0.008, edge(s) + 0.12), (s + 0.008, edge(s) + 0.12), (s + 0.008, MID), (s - 0.008, MID)], "Paint", 0.007, (0.05, 1.0))


    # The air intake ahead of each rear wheel, in the hip's front: a recess (its wall in
    # the body's darker colour) round a dark mouth with two slats along it.
    i0, i1 = 2.90, 3.02
    edge = lambda s, z0, z1, t: u_at(s, lerp(z0, z1, t))  # noqa: E731
    for tone, grow, lift in (("Inside", 0.008, 0.002), ("Dark", 0.0, 0.003)):
        a0, a1 = i0 - grow, i1 + grow
        on(shell, [(a0, u_at(a0, 0.56 - grow)), (a1, u_at(a1, 0.50 - grow)), (a1, u_at(a1, 0.76 + grow)), (a0, u_at(a0, 0.70 + grow))], tone, lift, (0.04, 1.0))
    for t in (0.36, 0.68):
        on(shell, [(i0, edge(i0, 0.56, 0.70, t)), (i1, edge(i1, 0.50, 0.76, t)), (i1, edge(i1, 0.50, 0.76, t + 0.05)), (i0, edge(i0, 0.56, 0.70, t + 0.05))], "Trim", 0.005, (0.04, 1.0))

    # Shut lines: the doors', the front lid's, the engine lid's.
    door = pieces.mesh("Door.R")
    for x in DOOR:
        on(door, [(x - 0.003, L1), (x + 0.003, L1), (x + 0.003, FOOT), (x - 0.003, FOOT)], "Dark", 0.002, (0.3, 1.0))
    on(door, [(DOOR[0], L1), (DOOR[1], L1), (DOOR[1], L1 + 0.08), (DOOR[0], L1 + 0.08)], "Dark", 0.002, (0.3, 1.0))
    bonnet = pieces.mesh("Bonnet")
    on(bonnet, [(BONNET[0], RAIL), (BONNET[1], RAIL), (BONNET[1], RAIL + 1), (BONNET[0], RAIL + 1)], "Dark", 0.002, (0.3, 1.0))
    on(bonnet, [(BONNET[0], SCREEN_RIM), (BONNET[1], SCREEN_RIM), (BONNET[1], SCREEN_RIM + 0.05), (BONNET[0], SCREEN_RIM + 0.05)], "Dark", 0.002, (0.3, 1.0))
    on(bonnet, [(BONNET[0], SCREEN_RIM), (BONNET[0] + 0.006, SCREEN_RIM), (BONNET[0] + 0.006, MID), (BONNET[0], MID)], "Dark", 0.002, (0.3, 1.0))
    on(hatch, [(REAR[1], SCREEN_RIM), (LIP, SCREEN_RIM), (LIP, SCREEN_RIM + 0.05), (REAR[1], SCREEN_RIM + 0.05)], "Dark", 0.002, (0.3, 1.0))
    on(hatch, [(LIP - 0.006, SCREEN_RIM), (LIP, SCREEN_RIM), (LIP, MID), (LIP - 0.006, MID)], "Dark", 0.002, (0.3, 1.0))
    # The bumpers' seams: along the side's widest line to the arches, and across the
    # nose and the tail.
    for s0, s1 in ((NOSE.ledge, ARCH_STARTS[0]), (ARCH_ENDS[1], PANEL)):
        on(shell, [(s0, LEDGE), (s1, LEDGE), (s1, LEDGE + 0.08), (s0, LEDGE + 0.08)], "Dark", 0.002, (0.3, 1.0))
    for s0, s1 in ((NOSE.ledge, NOSE.ledge + 0.003), (PANEL - 0.004, PANEL)):
        on(shell, [(s0, LEDGE), (s1, LEDGE), (s1, MID), (s0, MID)], "Dark", 0.002, (0.3, 1.0))
    # The door handle: a flush dark pull under the shoulder.
    hx = DOOR[1] - 0.27
    on(door, [(hx, u_at(hx, 0.775)), (hx + 0.16, u_at(hx + 0.16, 0.78)), (hx + 0.16, u_at(hx + 0.16, 0.805)), (hx, u_at(hx, 0.80))], "Dark", 0.004, (0.3, 1.0))


solid = car.solid


# The driver's eye (the chassis' `eye`, `catalogue/shrike/chassis.ron`): x, a, z; the driver sits
# on the left. The mirrors are aimed for it (see "Mirrors" in CLAUDE.md).
EYE = Vector((2.38, -0.37, 1.06))
# The door mirrors: the glass's half width and height, and how much wider each (left,
# right) shows than flat glass would (convex mirrors; the file's "convex" line).
DOOR_GLASS = (0.072, 0.042)
CONVEX = (25, 50)
# Where the left one's glass is (x, out from the belt, up from it): ahead on the sail, far
# enough forward and out that the driver sees all of it through the side glass, under the
# A pillar, at the default field of view.
MIRROR_AT = (1.625, 0.205, 0.058)


def door_mirror(pieces, side):
    """A door mirror (`side` -1 the left, 1 the right): a slim body-coloured pod on a
    swept stem out of the sail ahead of the door glass, its glass aimed for the driver:
    behind and a little out, the car's flank just in view at its inner edge."""
    mesh = pieces.whole("Mirror.L" if side < 0 else "Mirror.R")
    hw, hh = DOOR_GLASS
    x, out, up = MIRROR_AT
    _, base, foot = at(x, FOOT)
    m = Vector((x, side * (base + out), foot + up))
    # The view's half-width (rad) as the eye sees it, widened, and the flank behind (in):
    # the hips', over the rear wheels.
    half = (1 + CONVEX[side > 0] / 100) * hw / (m - EYE).length
    flank = math.atan2(abs(m.y) - HALF_REAR, AXLES[1] - m.x)
    turn, down = 0.85 * half - flank, -0.025
    view = Vector((math.cos(turn) * math.cos(down), side * math.sin(turn) * math.cos(down), math.sin(down)))
    n = car.aimed(EYE, m, view)
    v, w = car.across(n)
    inboard = Vector((0.0, -side, 0.0))
    oblong = car.cut_oblong
    # The pod: round the glass, tapering forwards and in to the stem, its nose low.
    pod = [
        oblong(m - n * 0.10 + inboard * 0.03 - v * 0.006, v, w, 0.36 * hw, 0.45 * hh, 0.01),
        oblong(m - n * 0.074 + inboard * 0.016 - v * 0.003, v, w, 0.76 * hw, 0.82 * hh, 0.016),
        oblong(m - n * 0.036 + inboard * 0.004, v, w, hw + 0.006, hh + 0.006, 0.018),
        oblong(m - n * 0.004, v, w, hw + 0.008, hh + 0.008, 0.016),
    ]
    solid(mesh, [[P(*p) for p in ring] for ring in pod], "Paint")
    # The stem: out of the sail (its root sunk into it), swept forward and up to the pod's
    # inner end, ahead of the glass, so from the seat nothing stands before it.
    stem = [(0.03, -0.01), (-0.04, -0.01), (-0.046, -0.003), (-0.038, 0.008), (0.024, 0.008), (0.032, 0.0)]
    root = at(x + 0.05, FOOT)
    solid(mesh, [section(x + 0.05, side * (root[1] - 0.02), root[2] + 0.012, stem), section(m.x - 0.075, side * (abs(m.y) - 0.045), m.z - 0.012, stem)], "Paint")
    car.glass_face(P, mesh, oblong(m - n * 0.002, v, w, hw + 0.004, hh + 0.004, 0.012), n, "Dark")
    car.glass_face(P, mesh, oblong(m, v, w, hw, hh, 0.01), n, "Mirror")


def interior_mirror(pieces):
    """The rear-view mirror hung from the windscreen, its glass aimed for the driver at
    the rear glass's middle."""
    rear = Vector(((REAR[0] + REAR[1]) / 2, 0.0, (UP(REAR[0]) + UP(REAR[1])) / 2))
    car.interior_mirror(pieces.whole("Shell"), P, UP, EYE, EYE.x - 0.58, rear, (0.105, 0.027), (0.012, 0.01, 0.01))


def mirror(pieces):
    """The mirrors (`Mirror` their glass): a door mirror each side and the interior one."""
    door_mirror(pieces, -1)
    door_mirror(pieces, 1)
    interior_mirror(pieces)


def side_at(s, z):
    """How far out the side is at station s, height z (on the ring's side points)."""
    points = [(a, zz) for _, a, zz in ring(s)[SILL : FOOT + 1]]
    if z <= points[0][1]:
        return points[0][0]
    for (a0, z0), (a1, z1) in zip(points, points[1:]):
        if z0 <= z <= z1 and z1 > z0:
            return lerp(a0, a1, (z - z0) / (z1 - z0))
    return points[-1][0]


# The widebody flares: built in, as the factory widens the wide trims, smooth painted
# arches blended into the body for the wider track and tires. The section (out from the
# arch's edge, out from the body), from far out on the body, rising gently (so it runs
# out flat onto the body with no flange), round over to the lip and back under it; its
# foot a little inside the body, so no gap shows. Below the axle it fades into the sill.
FLARE = [(0.09, -0.003), (0.07, 0.007), (0.048, 0.021), (0.027, 0.037), (0.01, 0.048), (0.0, 0.052), (-0.008, 0.046), (-0.008, -0.004)]
FLARE_UNDER = 5  # the bands from this point on face the wheel: dark
FLARE_FOOT = 0.24  # the flares run down to here at the arch's ends
FLARE_ENDS = 0.0  # and stand out this share there


def flare(mesh, axle):
    """A flare round `axle`'s arch (a solid on its own, see `FLARE`)."""
    car.flare(mesh, P, side_at, (AXLES[axle], RADIUS[axle]), ARCH_R[axle] + 0.004, FLARE, FLARE_UNDER, FLARE_FOOT, None, FLARE_ENDS)


def wide(pieces):
    """The widebody pieces: the widebody fender is the stock fender's welded skin as it is
    (`Pieces.stand_in`, so swapping fenders never opens a seam) with a flare on its arch;
    the rear flares are the same flares on their own, over the shell's rear arches. Made
    after the decals, so none is cast onto them."""
    flare(pieces.stand_in("WideFender.R", "Fender.R"), 0)
    flare(pieces.mesh("RearFlare.R"), 1)


def low_outline(s):
    """The bumpers' and the sills' outline in plan at station s: (x, a)."""
    a = low_half(s)
    return s + NOSE.shear(0, s, a) - TAIL.shear(0, LENGTH - s, a), a


def add_ons(pieces):
    # Front lip: a splitter under the bumper standing out round the nose to the arches,
    # dark underneath.
    front = [(NOSE.plan(0, a) - 0.025, a + (0.008 if a else 0.0)) for a in (0.0, 0.2, 0.365, 0.47, 0.548)]
    for s in (0.03, 0.10, 0.20, 0.30, 0.42, ARCH_STARTS[0] - 0.01):
        x, a = low_outline(s)
        front.append((x - 0.014 * clamp((0.5 - s) / 0.4), a + 0.012))
    plan = front + [(ARCH_STARTS[0] - 0.01, HALF_FRONT - 0.12), (0.34, 0.60), (0.20, 0.0)]
    z = LOW(0.1) - 0.004
    pieces.mesh("FrontLip").slab([P(x, a, 0)[:2] for x, a in plan], z - 0.012, z, "Paint", "Dark")
    # Side skirts: a blade along each sill between the arches, standing out and down.
    profile = [(-0.06, 0.115), (-0.012, 0.11), (0.012, 0.135), (0.0, 0.215), (-0.03, 0.24)]
    xs = [ARCH_ENDS[0] + 0.012 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.024) * i / 8 for i in range(9)]
    rings = [[P(x, low_half(x) + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")

    def lid(x, a):
        """The engine lid's surface: (station along the bowed rings, across) to a point."""
        return x - TAIL.top_shear(LENGTH - x, abs(a)), a, UP(x) - RAIL_DROP(x) * (a / RAIL_A(x)) ** 2

    # The spoiler: a ducktail along the engine lid's rear edge, following its bow.
    mesh = pieces.whole("RearSpoiler")
    x0, x1 = LIP - 0.20, LIP + 0.012
    rings = []
    for f in (-1, -0.92, -0.6, -0.3, 0, 0.3, 0.6, 0.92, 1):
        a = f * 0.46
        end = 0.02 if abs(f) == 1 else 0.0
        fx, _, fz = lid(x0, a)
        bx, _, bz = lid(LIP, a)
        slope = (bz - fz) / (bx - fx)
        wedge = [(bx + 0.012, bz + 0.012 * slope - 0.006), (fx, fz - 0.004), (fx + 0.02, fz + 0.02 * slope + 0.008), (bx + 0.012, bz + 0.058 - end)]
        rings.append([P(x, a, z) for x, z in wedge])
    mesh.solid(rings, "Paint")  # wound outwards as it is (`solid` judges by its first band, the thin end)
    # The wing: an aerofoil high over the engine lid on two stands, with end plates.
    mesh = pieces.whole("RearWing")
    xw, zw = 4.19, UP(4.19)
    span, chord, lift = 0.74, 0.27, 0.27
    foil = [(chord, 0.03), (chord * 0.5, -0.004), (0.0, 0.0), (0.03, 0.022), (chord * 0.5, 0.034)]
    solid(mesh, [section(xw, a, zw + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        a = side * 0.36
        stand = [(0.10, -0.05), (0.02, -0.03), (0.06, lift + 0.004), (0.15, lift + 0.012)]
        solid(mesh, [section(xw, a - 0.007, zw, stand), section(xw, a + 0.007, zw, stand)], "Dark")
        plate = [(chord + 0.03, -0.05), (-0.02, -0.03), (-0.01, 0.07), (chord + 0.04, 0.10)]
        solid(mesh, [section(xw, side * span - 0.005, zw + lift, plate), section(xw, side * span + 0.005, zw + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.04, LENGTH - 0.07
    half = 0.5
    z0, z1 = LOW(x0) - 0.012, LOW(x1) - 0.008
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    solid(mesh, [section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.42, -0.21, 0.0, 0.21, 0.42):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.07), (0.04, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        solid(mesh, [section(x0, a - 0.004, z0, strake), section(x0, a + 0.004, z0, strake)], "Dark")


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
    build(wide_wheels=args["wide"])
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], wide=args["wide"], smooth=SMOOTH)
