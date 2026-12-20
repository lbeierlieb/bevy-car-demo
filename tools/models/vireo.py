"""The Vireo: a three-door hatch of the early nineties, shaped like the 1992-95 Civic EG
hatch (proportions and silhouette, from its four-view drawing: a low nose with slim lamps
round its corners, a windscreen set far forward and curved in plan, a long glasshouse with
a quarter window round-cornered at its rear, a steep glass hatch over a short upright tail,
soft shoulders all round), with a nose, tail and lamps of its own.

    tools/models/build.sh vireo [--render DIR [--add-ons] [--views ...]]  (renders smooth always)

How it is made (the Corwin's blueprint, `corwin.py`): one loft of rings (the right half's
section) at stations from the nose to the tail. Every ring has the same points, each with
its own rule:

    0-3    the floor: the middle, a point between, its edge, the wheel well's top
    4-8    the lower side: the sill (an arch's lip), the roll under, up to the bumpers'
           top line (the body's widest)
    9-12   the upper side: the ledge behind a bumper's top, up to the shoulder
    13-17  the side glass: its foot (the belt), its frame's inner edges with the glass's
           middle between, its top (the roof's rail); over the bonnet the fender's
           rounded top
    18-24  the top: the pillar's middle (the hatch's edge), the screens' edge (the
           bonnet's), their frame's inner edge, on to the middle

The ends (`End`): the rings there are bowed in plan (each point sits behind its station
by the bow at its place across), so a bumper's face keeps its section across the car, and
beyond the bow's reach the rings are cut to the plan's outline, round the corner. Each end
has two outlines, the bumper's and the body's over it (the lamps' panel), with the ledge
of the bumper's top between them; the tail's upper outline is much the rounder. The rings
shrink to a line across the car at the bumpers' faces, top and bottom meeting. The
windscreen's foot is curved in plan the same way (`sweep`), the bonnet's rear edge with it.

The loft is one welded skin (`car.loft`'s `weld`, see "Welded skins" in `car.py`): glass,
pillars, frames and every piece meet on shared corners. Pillars and window frames are
bands of the loft (`frames`); what crosses the bands is a patch (`patches`): the rounded
corners of the windscreen, the rear glass and the quarter window, the raked B pillar.
Decals are only details lifted off it (lamps, shut lines, handles).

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

# The chassis (`catalogue/chassis.rs`, `vireo()`): the factory's wheels.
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

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, side_y, outline, section = FRAME.P, FRAME.side_y, FRAME.outline, FRAME.section
clamp, lerp, strip = car.clamp, car.lerp, car.strip


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


ARCH_R = tuple(r + ARCH_CLEARANCE for r in RADIUS)
ARCH_STARTS = (AXLES[0] - ARCH_R[0], AXLES[1] - ARCH_R[1])
ARCH_ENDS = (AXLES[0] + ARCH_R[0], AXLES[1] + ARCH_R[1])
ARCH_N = 10  # an arch's stations: its half circle in this many steps


def arch_station(axle, i):
    """The i-th station of an arch (0 its front edge, `ARCH_N` its rear)."""
    return round(AXLES[axle] - (ARCH_R[axle] - 1e-4) * math.cos(math.pi * i / ARCH_N), 5)


class End:
    """An end of the car in plan (see the head): `low` and `top`, the outlines of the
    bumper and of the body over it (how far behind the tip the outline is at a across; the
    top's starts `ledge` behind, the bumper's top between), each followed by the rings' bow
    out to `a0`; beyond, the bow goes on at `slope` and the rings are cut to the outline.
    The bow fades out over `reach` behind the ledge's station. Top points change from the
    bumper's bow to the body's over the bumper's top, from `blend` behind the tip."""

    def __init__(self, low, top, ledge, blend, reach):
        self.ledge, self.blend = ledge, blend
        self.levels = []
        for (points, a0, slope), far in zip((low, top), reach):
            plan = car.Curve(points)
            self.levels.append((plan, a0, slope, far, self._outline(plan, a0, slope, far)))

    def _bow(self, level, a):
        plan, a0, slope, _, _ = self.levels[level][:5]
        return plan(min(a, a0)) - plan(0.0) + slope * max(a - a0, 0.0)

    def fade(self, level, d):
        far = self.levels[level][3]
        return 1.0 if d <= self.ledge else clamp(1 - (d - self.ledge) / far) ** 2

    def _outline(self, plan, a0, slope, far):
        """(behind the tip, half-width) of the rings' cut, from a0 out."""
        bow = lambda a: plan(min(a, a0)) - plan(0.0) + slope * max(a - a0, 0.0)  # noqa: E731
        fade = lambda d: 1.0 if d <= self.ledge else clamp(1 - (d - self.ledge) / far) ** 2  # noqa: E731
        table = []
        for i in range(201):
            a = lerp(a0, HALF, i / 200)
            lo, hi = 0.0, 3.0
            for _ in range(60):
                mid = (lo + hi) / 2
                lo, hi = (mid, hi) if mid + bow(a) * fade(mid) < plan(a) else (lo, mid)
            table.append((max(lo, table[-1][0] if table else 0.0), a))
        return table

    def half(self, level, d):
        """The half-width of the rings' cut at `d` behind the tip."""
        table = self.levels[level][4]
        if d <= table[0][0]:
            return table[0][1]
        for (d0, a0), (d1, a1) in zip(table, table[1:]):
            if d <= d1:
                return a0 if d1 <= d0 else lerp(a0, a1, (d - d0) / (d1 - d0))
        return HALF

    def shear(self, level, d, a):
        """How far behind its station a side point at `a` across sits."""
        return self._bow(level, a) * self.fade(level, d)

    def lam(self, d):
        """0 on the bumper's face and top, 1 from the ledge's inner edge."""
        return smooth((d - self.blend) / (self.ledge - self.blend))

    def top_half(self, d):
        """The half-width the top's points span."""
        if d >= self.ledge:
            return self.half(1, d)
        return lerp(self.half(0, d), self.levels[1][1], self.lam(d))

    def top_shear(self, d, a):
        """As `shear`, for the top's points."""
        if d >= self.ledge:
            return self.shear(1, d, a)
        return lerp(self._bow(0, a), self._bow(1, a), self.lam(d))

    def plan(self, level, a):
        """How far behind the tip the outline is at `a` across."""
        return self.levels[level][0](a)


# The ends' reaches stop short of the arches (the lower side's) and of where the bumper
# is flush with the side again (the upper side's), so the arches stay where the axles are.
NOSE = End(
    low=([(0.0, 0.0), (0.28, 0.003), (0.40, 0.027), (0.50, 0.063), (0.62, 0.115), (0.70, 0.165), (0.75, 0.215), (0.795, 0.315), (0.825, 0.415), (0.840, 0.51), (HALF, 0.62)], 0.70, 0.35),
    top=([(0.0, 0.035), (0.28, 0.038), (0.40, 0.064), (0.50, 0.103), (0.62, 0.165), (0.70, 0.22), (0.75, 0.275), (0.795, 0.375), (0.825, 0.47), (HALF, 0.62)], 0.70, 0.35),
    ledge=0.035, blend=0.015, reach=(0.42, 0.585),
)
TAIL = End(
    low=([(0.0, 0.0), (0.30, 0.004), (0.50, 0.022), (0.64, 0.05), (0.73, 0.10), (0.775, 0.15), (0.815, 0.25), (0.84, 0.35), (HALF, 0.47)], 0.64, 0.4),
    top=([(0.0, 0.07), (0.30, 0.076), (0.50, 0.10), (0.60, 0.135), (0.68, 0.185), (0.72, 0.225), (0.74, 0.25), (0.79, 0.34), (0.825, 0.44), (HALF, 0.56)], 0.72, 0.6),
    ledge=0.07, blend=0.045, reach=(0.28, 0.49),
)

RIM = 0.02  # the dark frames round the side glass
FRAME = 0.012  # and round the windscreen and the rear glass: a thin line

# Stations of the side view's corners.
BONNET = (0.115, 1.288)  # its lip, its rear edge (at the sides; the middle is swept ahead)
SCREEN = (1.30, 1.93)  # the windscreen: its foot at the sides, its top
DOOR = (SCREEN[0] + FRAME, 2.60)  # (its front edge the station of the windscreen frame's foot)
SAIL = 1.44  # the door glass starts here: ahead of it the dark sail the mirror stands on
QUARTER = 3.475  # the quarter window's rear edge
HATCH_TOP = 3.675  # the hatch's top edge, on the roof
REAR = (3.71, LENGTH - 0.079)  # the rear glass: top, foot
PANEL = LENGTH - TAIL.ledge  # the tail panel's foot, behind the bumper's top
FENDER = round(ARCH_STARTS[0] - 1e-3, 5)  # the fenders start at the arches: ahead the shell's nose, the lamps on it
CHIN = 0.22  # the front bumper's underside ends here

# The centreline's top: the bumper's face, its top, the lamps' panel, the bonnet, the
# windscreen, the roof, the rear glass, the tail panel, the bumper.
UP = car.Curve([
    (0.0, 0.43), (0.001, 0.497), (0.004, 0.503), (NOSE.ledge, 0.5135),
    (0.075, 0.548), (0.115, 0.580), (0.15, 0.612), (0.2, 0.648), (0.25, 0.672),
    (0.3, 0.692), (0.4, 0.726), (0.5, 0.753), (0.6, 0.777), (0.7, 0.798), (0.8, 0.818),
    (0.9, 0.836), (1.0, 0.852), (1.065, 0.861), (1.12, 0.868), (1.2, 0.910), (1.3, 0.967),
    (1.4, 1.024), (1.5, 1.080), (1.6, 1.133), (1.7, 1.185), (1.8, 1.232), (1.88, 1.268),
    (1.95, 1.292), (2.0, 1.305), (2.1, 1.322), (2.2, 1.333), (2.3, 1.340), (2.4, 1.344),
    (2.5, 1.345), (2.7, 1.3445), (3.0, 1.338), (3.3, 1.317), (3.5, 1.297), (3.6, 1.283),
    (3.66, 1.268), (REAR[0], 1.243), (3.80, 1.152), (3.90, 1.050), (3.94, 1.005),
    (3.975, 0.950), (REAR[1], 0.905), (LENGTH - 0.075, 0.85), (LENGTH - 0.072, 0.70),
    (PANEL, 0.586), (LENGTH - 0.004, 0.566), (LENGTH - 0.001, 0.558), (LENGTH, 0.48),
])
# The underside: the air dam, the floor, the rear valance. (The bumpers' faces follow the
# side's points, see `ring`, so they keep their section round the corners.)
LOW = car.Curve([
    (0.0, 0.43), (0.001, 0.40), (0.008, 0.30), (NOSE.ledge, 0.243), (0.06, 0.215), (0.1, 0.195),
    (0.2, 0.178), (0.45, 0.165), (0.7, 0.15), (0.9, FLOOR), (3.2, FLOOR), (3.5, 0.19),
    (3.75, 0.27), (3.9, 0.30), (LENGTH - 0.05, 0.31), (LENGTH - 0.03, 0.345),
    (LENGTH - 0.008, 0.36), (LENGTH - 0.001, 0.40), (LENGTH, 0.48),
])
# The bumpers' top line, the side's widest between them.
BZ = car.Curve([(0.0, 0.503), (0.5, 0.503), (1.2, 0.51), (3.0, 0.52), (3.7, 0.560), (LENGTH, 0.565)])
# The bonnet's side edge (across), by station.
BONNET_EDGE = car.Curve([(0.115, 0.60), (0.3, 0.655), (0.5, 0.685), (1.0, 0.715), (1.3, 0.725)])
# The roof's rail: how far the side glass's top lies under the middle.
RAIL_DROP = car.Curve([(SCREEN[1], 0.048), (2.6, 0.05), (3.0, 0.06), (3.4, 0.078), (REAR[0], 0.085)])
ROOF_HALF = 0.525  # the side glass's top, across
SWEEP = (0.18, 0.05)  # how far ahead of its ends the windscreen's middle is: foot, top

# Ring points.
G, EDGE, WELL, SILL, L1, L2, L3, BUMP, LEDGE, U1, U2, SH = range(1, 13)
FOOT, FOOT_RIM, GMID, TOP_RIM, GTOP, PM, RAIL, SCREEN_RIM, T1, T2, T3, MID = range(13, 25)
TOP = MID - FOOT + 1  # how many points the top has


def sweep(s, a):
    """How far behind its station a top point sits, for the windscreen's curve in plan
    (ahead: negative): the bonnet's rear and the roof's front follow it, fading out."""
    if s <= SCREEN[0]:
        if a >= 0.72:
            return 0.0
        return -SWEEP[0] * smooth((s - 0.55) / (SCREEN[0] - 0.55)) * (1 - (a / 0.72) ** 2.6)
    if a >= 0.5:
        return 0.0
    return -SWEEP[1] * (1 - smooth((s - SCREEN[1]) / 0.4)) * (1 - (a / 0.5) ** 2)


def top_x(s, a):
    return s + NOSE.top_shear(s, a) - TAIL.top_shear(LENGTH - s, a) + sweep(s, a)


def tip(s):
    """0 on the bumpers and their tops, 1 from the bonnet's lip on."""
    return smooth((s - NOSE.ledge) / (BONNET[0] - NOSE.ledge))


def tumble(s):
    """How much of its lean in the upper side has (none on the bumpers' corners)."""
    return smooth((s - NOSE.ledge) / 0.25) * smooth((LENGTH - s - TAIL.ledge) / 0.25)


def cabin(s):
    """0 over the bonnet, 1 from the windscreen's foot."""
    return smooth((s - 0.95) / (SCREEN[0] - 0.95))


COWL = SCREEN[0] - SWEEP[0]  # the windscreen's foot in the middle


def bonnet_up(p):
    """The bonnet's height along the middle, carried on past the cowl at its slope there:
    what the bonnet's sides and the windscreen's foot beside the middle go by (the
    centreline climbs the windscreen from the cowl), so the foot's line across the car is
    flat, a little higher in the middle."""
    return UP(p) if p <= COWL else UP(COWL) + 0.1 * (p - COWL)


def spread(a_foot, a_edge, fractions):
    return [lerp(a_foot, a_edge, u) for u in fractions]


def hood(s):
    """The top's points over the nose and the bonnet: (x, a, z). From the fender's rounded
    top (the side glass's points) to the bonnet's edge (the screens'), and in to the
    middle; heights from the centreline's where the point is (the lamps' panel and the
    bumper by station)."""
    wt = NOSE.top_half(s)
    k, t = cabin(s), tip(s)
    edge = min(BONNET_EDGE(s), 0.83 * wt)
    foot = wt - lerp(0.02, 0.045, k) * tumble(s)
    drop = lerp(0.05, 0.03, k) * t  # the shoulder's round, down from the bonnet's edge
    crown = 0.022 * (edge / 0.7) ** 2 * t
    us = [0.0] + [lerp(u, v, k) for u, v in zip((0.12, 0.27, 0.45, 0.65, 0.83), (0.11, 0.22, 0.33, 0.45, 0.72))] + [1.0]
    points = []
    for u in us:
        a = lerp(foot, edge, u)
        points.append((a, crown + drop * (1 - u) ** 2.2))
    points.append(points[-1])
    points += [(f * edge, 0.022 * (f * edge / 0.7) ** 2 * t) for f in (0.62, 0.38, 0.17, 0.0)]
    out = []
    for a, under in points:
        p = s + sweep(s, a) + t * NOSE.top_shear(s, a)
        out.append((top_x(s, a), a, bonnet_up(p) - under))
    return out


def roof(s):
    """The top's points over the roof, from the side glass's top in."""
    d = RAIL_DROP(s)
    rail = 0.488
    points = [(ROOF_HALF, d)] * 5 + [(ROOF_HALF - 0.014, 0.65 * d), (rail, 0.33 * d), (rail, 0.33 * d)]
    points += [(0.74 * rail, 0.13 * d), (0.5 * rail, 0.05 * d), (0.25 * rail, 0.012 * d), (0.0, 0.0)]
    return [(top_x(s, a), a, UP(s + sweep(s, a)) - under) for a, under in points]


def tail(s):
    """The top's points from the rear glass's foot back: the tail panel (the lamps' corners,
    the hatch between them from the side glass's top point in), the bumper's top and face."""
    d = LENGTH - s
    wt = TAIL.top_half(d)
    z = UP(s)
    foot = wt - 0.045 * tumble(s)
    # The hatch's edge: one straight line from the glass's foot down the panel.
    hatch = min(lerp(0.685, 0.60, min(max((UP(REAR[1]) - z) / (UP(REAR[1]) - UP(PANEL)), 0.0), 1.0)), 0.97 * foot)
    rail = hatch - 0.02
    across = spread(foot, hatch, (0.0, 0.25, 0.5, 0.75, 1.0)) + [hatch - 0.015, rail, rail, 0.62 * rail, 0.38 * rail, 0.17 * rail, 0.0]
    return [(top_x(s, a), a, z) for a in across]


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


BELT = car.Curve([
    (SCREEN[0], hood(SCREEN[0])[0][2]), (1.38, 0.828), (1.5, 0.832), (2.0, 0.845), (2.4, 0.86),
    (2.6, 0.868), (3.0, 0.903), (3.3, 0.935), (3.45, 0.95), (REAR[0], 0.942), (3.86, 0.915),
    (REAR[1], UP(REAR[1]) - 0.035),
])
_LAYOUTS = {}


def layout(name):
    if name not in _LAYOUTS:
        _LAYOUTS[name] = {"foot": lambda: hood(SCREEN[0]), "head": lambda: roof(SCREEN[1]), "rear": lambda: roof(REAR[0]), "tail": lambda: tail(REAR[1])}[name]()
    return _LAYOUTS[name]


def top_points(s):
    """The top's points at station s: (x, a, z), `FOOT` to `MID`."""
    if s <= SCREEN[0]:
        return hood(s)
    if s >= REAR[1]:
        return tail(s)
    if s < SCREEN[1]:
        t = (s - SCREEN[0]) / (SCREEN[1] - SCREEN[0])
        points = between(s, *SCREEN, layout("foot"), layout("head"), s - lerp(*SWEEP, t))
    elif s <= REAR[0]:
        points = roof(s)
    else:
        points = between(s, *REAR, layout("rear"), layout("tail"), s)
    # The glass's foot stands on the belt, a little inside the side.
    wu = min(NOSE.half(1, s), TAIL.half(1, LENGTH - s))
    a = wu - 0.045 * tumble(s)
    points[0] = (top_x(s, a), a, BELT(s))
    return points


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
    if SCREEN[0] - 1e-9 <= s <= REAR[1] + 1e-9:
        foot, top = points[FOOT], points[GTOP]
        if SAIL - 1e-9 <= s <= QUARTER + 1e-9:
            out[FOOT_RIM], out[TOP_RIM] = inset(foot, top, RIM, 0.45), inset(top, foot, RIM, 0.45)
        else:
            out[FOOT_RIM], out[TOP_RIM] = foot, top
        out[GMID] = tuple(lerp(u, v, 0.5) for u, v in zip(out[FOOT_RIM], out[TOP_RIM]))
        if s > QUARTER - 0.1:
            # The C pillar: round across, standing out of the straight between the belt
            # and the hatch's edge (a ruled strip from the leaning glass to the tail
            # panel's shoulder is a saddle, and reads as a dent). The round starts under
            # the quarter window's rear end, so no fold shows behind it.
            da, dz = foot[1] - top[1], top[2] - foot[2]
            n = math.hypot(da, dz) or 1.0
            bulge = min(0.03 * smooth((s - QUARTER + 0.1) / 0.2), 0.15 * n)
            places = {FOOT_RIM: 0.25, GMID: 0.5, TOP_RIM: 0.75}
            if s <= QUARTER + 1e-9:
                places = {k: math.dist(foot, out[k]) / max(math.dist(foot, top), 1e-9) for k in places}
            for k, f in places.items():
                x, a, z = (lerp(u, v, f) for u, v in zip(foot, top))
                b = bulge * math.sin(math.pi * f)
                out[k] = (x, a + b * dz / n, z + b * da / n)
            # The rail over the side glass is a step up to the roof: on the pillar it
            # would run on down beside the hatch's edge as a hollow line, so the edge
            # comes up onto the straight between its neighbours there.
            w = smooth((s - QUARTER + 0.1) / 0.2)
            flat = tuple(lerp(u, v, 0.5) for u, v in zip(out[TOP_RIM], points[PM]))
            out[GTOP] = tuple(lerp(u, v, w) for u, v in zip(points[GTOP], flat))
    glass = SCREEN[0] - 1e-9 <= s <= SCREEN[1] + 1e-9 or REAR[0] - 1e-9 <= s <= REAR[1] + 1e-9
    out[SCREEN_RIM] = inset(points[RAIL], points[T1], FRAME, 0.8) if glass else points[RAIL]
    return out


def ring(s):
    """The right half's section at station s: (x, a, z) from the floor's middle round the
    side to the top's middle."""
    d = LENGTH - s
    lo = LOW(s)
    wb = min(NOSE.half(0, s), TAIL.half(0, d))
    wu = min(NOSE.top_half(s), TAIL.top_half(d))
    top = [(x, a, max(z, lo)) for x, a, z in top_points(s)]
    z_top = top[0][2]
    arch = arch_at(s)
    floor_edge = wb - 0.05
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        low = [(min(0.45, wall), lo), (wall, lo), (wall, over), (wb - 0.02, over), (wb, over + 0.008), (wb, 0.30)]
    else:
        low = [(min(0.45, 0.6 * floor_edge), lo)] + [(floor_edge, lo)] * 3 + [(wb - 0.03, lo + 0.035), (wb - 0.008, 0.30)]
    bz = BZ(s)
    side = low[3:] + [(wb, 0.40), (wb, bz)]
    fixed, prev = [], lo
    for a, z in side:
        prev = min(max(z, prev), z_top)
        fixed.append((a, prev))
    z_in = min(max(bz + 0.3 * (wb - wu), prev), z_top)
    k, lean = cabin(s), tumble(s)
    upper = [(wu, z_in)]
    for t, hood_in, cabin_in in ((0.35, 0.0, 0.002), (0.68, 0.0, 0.013), (0.88, 0.005, 0.03)):
        upper.append((wu - lerp(hood_in, cabin_in, k) * lean, lerp(z_in, z_top, t)))
    out = [(s, 0.0, lo)]
    for a, z in low[:3] + fixed:
        out.append((s + NOSE.shear(0, s, a) - TAIL.shear(0, d, a), a, z))
    for a, z in upper:
        out.append((s + NOSE.top_shear(s, a) - TAIL.top_shear(d, a), a, z))
    if UP(s) - lo < 1e-9:
        # A tip: the ring is a line (bowed), the lower points on it where the top's are, so
        # the two sides of the line share its corners.
        out = [top[max(TOP - 1 - j, 0)] for j in range(FOOT)]
    return frames(s, out + top)


def stations():
    xs = [0.0, 0.001, 0.004, 0.008, NOSE.ledge, 0.075, BONNET[0], 0.16, 0.22, 0.30, 0.38]
    xs += [BONNET[1], SCREEN[0], DOOR[0], 1.38, SAIL, 1.70, SCREEN[1] - 0.07, SCREEN[1]]
    xs += [2.03, 2.15, 2.32, 2.54, DOOR[1], 2.68, 2.85]
    xs += [REAR[0], 3.78, 3.86, 3.93, 3.965, REAR[1], LENGTH - 0.075, LENGTH - 0.072, PANEL]
    xs += [LENGTH - 0.05, LENGTH - 0.03, LENGTH - 0.008, LENGTH - 0.004, LENGTH - 0.001, LENGTH]
    # Round the arches (the quarter window's and the hatch's stations stay among the rear
    # one's).
    for axle in (0, 1):
        xs = [x for x in xs if not ARCH_STARTS[axle] - 0.03 < x < ARCH_ENDS[axle] + 1e-4]
        xs += [arch_station(axle, i) for i in range(ARCH_N + 1)]
        xs += [AXLES[axle] - ARCH_R[axle] - 1e-3, AXLES[axle] + ARCH_R[axle] + 1e-3]
    xs += [QUARTER, HATCH_TOP, REAR[0]]
    return sorted(set(round(x, 5) for x in xs))


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    if xm < NOSE.ledge:
        return "FrontBumper", "Paint", "Inside"
    if xm > PANEL:
        return "RearBumper", "Paint", "Inside"
    front, rear = xm < ARCH_STARTS[0], xm > ARCH_ENDS[1]
    if k < EDGE:
        if xm < CHIN:
            return "FrontBumper", "Paint", "Inside"  # the air dam's underside
        if xm > 3.86:
            return "RearBumper", "Paint", "Inside"
        return "Shell", "Dark", "Carpet"
    if k < SILL:
        return "Shell", "Dark", None  # the wells
    if k < LEDGE and (front or rear):
        return ("FrontBumper" if front else "RearBumper"), "Paint", "Inside"
    cabin_ = SCREEN[0] - 0.04 < xm
    inside = "Trim" if cabin_ else "Inside"
    door = DOOR[0] <= xm < DOOR[1]
    if k < FOOT:
        if xm < FENDER:
            return "Shell", "Paint", "Inside"  # the nose's corners, where the lamps are
        if xm < DOOR[0]:
            return "Fender.R", "Paint", inside
        if door and k >= L2:
            return "Door.R", "Paint", "Trim"
        return "Shell", "Paint", inside
    if k < GTOP:
        if xm < BONNET[0]:
            return "Shell", "Paint", "Inside"
        if xm < SCREEN[0]:
            return ("Fender.R" if xm >= FENDER else "Shell"), "Paint", "Inside"
        if xm < DOOR[0]:
            return "Shell", "Paint", "Trim"  # the A pillar's foot
        if xm < SAIL:
            return "Door.R", "Dark", "Trim"  # the sail
        if xm < QUARTER:
            piece = "Door.R" if door else "Shell"
            return (piece, "Glass", None) if k in (FOOT_RIM, GMID) else (piece, "Dark", "Trim")
        return "Shell", "Paint", "Trim"  # the C pillar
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
        # (Its frame across the foot is the band up to the door's station.)
        return ("Shell", "Dark", "Trim") if k == RAIL or xm < DOOR[0] else ("Shell", "Glass", None)
    if xm < HATCH_TOP:
        return "Shell", "Paint", "Headliner"
    # The hatch: from the roof's rail in (its edge along a line the eye takes for one).
    if xm < REAR[0]:
        return "Hatch", "Paint", "Trim"
    if xm < REAR[1]:
        if k < RAIL:
            return "Hatch", "Paint", "Trim"
        return ("Hatch", "Dark", "Trim") if k == RAIL else ("Hatch", "Glass", None)
    return "Hatch", "Paint", "Trim"


XS = stations()
RINGS = [ring(s) for s in XS]
WRAP = car.Wrap(P, lambda: (XS, RINGS))


def before(x):
    """The last station at or before x."""
    return max(s for s in XS if s <= x + 1e-9)


def after(x):
    return min(s for s in XS if s >= x - 1e-9)


# The B pillar, raked: the door glass's rear edge, the door's (the dark upright between is
# the door frame's), the quarter glass's front edge; at the belt, and how far back at the top.
PILLAR = (2.545, DOOR[1], DOOR[1] + 0.012)
PILLAR_RAKE = 0.055


def patches():
    """What crosses the loft's bands (see "Patches" in `car.py`): the rounded corners of
    the windscreen's top (with its frame across it), of the rear glass and of the
    quarter window's rear end; the raked B pillar between the door's glass and the
    quarter's."""
    dark, glass, paint = "Dark", "Glass", "Paint"
    out = []

    def corner(piece, x, u, sx, su, rx, rd, far, u_far, wx, fill, rim=RIM):
        layers = [((wx, rim), (piece, dark, "Trim")), (None, (piece, glass, None))]
        out.append(car.rounded_corner(WRAP.surface, x, u, sx, su, rx, rd, far, u_far, layers, (fill, paint, "Trim"), n=6))

    corner("Shell", SCREEN[1], RAIL, -1, 1, 0.035, 0.04, before(SCREEN[1] - 0.035), MID, FRAME, "Shell", FRAME)
    corner("Hatch", REAR[0], RAIL, 1, 1, 0.0323, 0.05, after(REAR[0] + 0.03), MID, FRAME, "Hatch", FRAME)
    corner("Hatch", REAR[1], RAIL, -1, 1, 0.018, 0.03, before(REAR[1] - 0.018), MID, 0.008, "Hatch", FRAME)
    far = before(QUARTER - 0.07)
    corner("Shell", QUARTER, GTOP, -1, -1, 0.07, 0.07, far, GMID, RIM, "Shell")
    corner("Shell", QUARTER, FOOT, -1, 1, 0.06, 0.06, far, GMID, RIM, "Shell")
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
                tone, inside = dark, "Trim"  # the frame along the belt and the rail
            a, b = edges[j], edges[j + 1]
            tiles.append(([(a[i], u), (a[i + 1], u), (b[i + 1], u + 1), (b[i], u + 1)], piece, tone, inside))
    out.append(car.Patch(x0, x1, FOOT, GTOP, tiles))
    return out


def body(pieces):
    car.loft(pieces, [[P(*p) for p in r] for r in RINGS], XS, classify, weld=True, patches=patches())
    # The firewall, and a dashboard under the windscreen.
    fw = 1.10
    wall = [P(fw, 0, FLOOR), P(fw, 0.7, FLOOR), P(fw, 0.7, 0.78), P(fw, 0, 0.8)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.50, 0.35, 0.76), (0.70, 0.3, 0.14), "Trim")


def at(s, k):
    """Ring point k at station s: (x, a, z)."""
    return ring(s)[k]


def u_at(s, z, k0=LEDGE, k1=FOOT):
    """The place along the ring of the side's point at height z, station s."""
    points = ring(s)
    for k in range(k0, k1):
        z0, z1 = points[k][2], points[k + 1][2]
        if z0 <= z <= z1 and z1 > z0:
            return k + (z - z0) / (z1 - z0)
    return float(k0 if z < points[k0][2] else k1)


def u_across(s, a):
    """The place along the ring of the top's point `a` across, station s."""
    points = ring(s)
    for k in range(FOOT, MID):
        a0, a1 = points[k][1], points[k + 1][1]
        if a1 <= a <= a0 and a0 > a1:
            return k + (a0 - a) / (a0 - a1)
    return float(FOOT if a > points[FOOT][1] else MID)


FRONT, REAR_VIEW, SIDE = car.FRONT, car.REAR, car.SIDE


def rounded(x0, x1, z0, z1, radii, n=4):
    """A rectangle in a view's plane with rounded corners: `radii` at (x0, z0), (x1, z0),
    (x1, z1), (x0, z1); counter-clockwise."""
    out = []
    corners = ((x0, z0, 1, 1, 180), (x1, z0, -1, 1, 270), (x1, z1, -1, -1, 0), (x0, z1, 1, -1, 90))
    for (x, z, sx, sz, start), r in zip(corners, radii):
        if r <= 0:
            out.append((x, z))
            continue
        cx, cz = x + sx * r, z + sz * r
        for i in range(n + 1):
            t = math.radians(start + 90 * i / n)
            out.append((cx + r * math.cos(t), cz + r * math.sin(t)))
    return out


def cut(polygon, p, q, left):
    """`polygon` (2D) cut along the line from p to q: its part on the line's left (seen
    going from p to q), or on its right."""
    side = lambda m: ((q[0] - p[0]) * (m[1] - p[1]) - (q[1] - p[1]) * (m[0] - p[0])) * (1 if left else -1)  # noqa: E731
    out = []
    for m, n in zip(polygon, polygon[1:] + polygon[:1]):
        dm, dn = side(m), side(n)
        if dm >= 0:
            out.append(m)
        if (dm >= 0) != (dn >= 0):
            t = dm / (dm - dn)
            out.append((m[0] + t * (n[0] - m[0]), m[1] + t * (n[1] - m[1])))
    return out


def decals(pieces):
    bvh = pieces.bvh()
    on = WRAP.paint

    def paint(name, polygon, view, tone, lift=0.004, cell=0.04):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    def left_only(name, polygon, view, tone, other, lift, cell):
        """A decal in `tone` on the left half only and in `other` on the right (on a whole
        piece): cast on the right, where the BVH is, and mirrored."""
        cast = car.Mesh()
        car.decal(cast, bvh, polygon, *view, tone, cell=cell, lift=lift)
        for face in cast.faces:
            pieces.whole(name).face([cast.verts[i] for i in face], other)
            pieces.whole(name).face([(-cast.verts[i].x, cast.verts[i].y, cast.verts[i].z) for i in reversed(face)], tone)

    shell, hatch = pieces.mesh("Shell"), pieces.mesh("Hatch")

    # The lamps, each lens in the tone of its job (see "Lamps" in CLAUDE.md), on a dark
    # housing lifted less.
    # The head lamps: slim, on the panel under the bonnet's lip, and on round the corners
    # as the amber indicators.
    s0, s1 = NOSE.ledge + 0.006, BONNET[0] - 0.006
    for tone, grow, lift in (("Dark", 0.0, 0.003), ("HeadLamp", -0.008, 0.006)):
        t0, t1 = s0 - grow * 0.6, s1 + grow * 0.6
        inner = 0.31 - grow
        outer = FOOT if tone == "Dark" else FOOT + 0.12
        on(shell, [(t0, u_across(t0, inner)), (t0, outer), (t1, outer), (t1, u_across(t1, inner + 0.03))], tone, lift, (0.03, 1.0))
        # Round the corner: on the side, from under the fender's round down to the bumper.
        c1 = 0.24 + grow
        up = lambda s: lerp(FOOT - 0.25, SH - 0.2, smooth((s - s1) / (c1 - s1)))  # noqa: E731
        low = LEDGE + (0.12 if grow else 0.04)
        xs = [lerp(t0, c1, i / 6) for i in range(7)]
        top = lambda x: (FOOT if x <= t1 else up(x)) - (0.12 if grow else 0.0)  # noqa: E731
        on(shell, [(x, low) for x in xs] + [(x, top(x)) for x in reversed(xs)], "Indicator" if grow else tone, lift, (0.03, 1.0))
    # The slot between the lamps: a dark mouth with a body-coloured bar, and a small badge.
    on(shell, [(s0 + 0.012, u_across(s0, 0.27)), (s1 - 0.014, u_across(s1, 0.27)), (s1 - 0.014, MID), (s0 + 0.012, MID)], "Dark", 0.003, (0.03, 1.0))
    paint("Shell", [(0.0, 0.535), (-0.022, 0.541), (-0.03, 0.550), (-0.022, 0.559), (0.0, 0.565)], FRONT, "Metal", 0.008)
    paint("Shell", strip([(-0.045, 0.550), (-0.25, 0.551)], 0.006), FRONT, "Trim", 0.006, 0.12)
    # The front bumper: the plate's recess; a wide intake low in it, sunk behind a shadowed
    # lip, with a grid of slats; a fog lamp each side in a housing of its own.
    paint("FrontBumper", [(0.0, 0.40), (-0.255, 0.40), (-0.26, 0.405), (-0.26, 0.485), (-0.255, 0.49), (0.0, 0.49)], FRONT, "Inside", 0.003)
    paint("FrontBumper", rounded(-0.335, 0.0, 0.297, 0.393, (0.03, 0.0, 0.0, 0.03)), FRONT, "Inside", 0.003, 0.09)
    paint("FrontBumper", rounded(-0.325, 0.0, 0.303, 0.383, (0.024, 0.0, 0.0, 0.024)), FRONT, "Dark", 0.005, 0.09)
    for z in (0.330, 0.357):
        paint("FrontBumper", strip([(0.0, z), (-0.318, z)], 0.007), FRONT, "Trim", 0.007, 0.11)
    for a in (0.0, 0.105, 0.21):
        paint("FrontBumper", [(-a - 0.004, 0.306), (-a + (0.004 if a else 0.0), 0.306), (-a + (0.004 if a else 0.0), 0.381), (-a - 0.004, 0.381)], FRONT, "Trim", 0.008, 0.2)
    paint("FrontBumper", rounded(-0.565, -0.39, 0.303, 0.387, (0.03, 0.012, 0.012, 0.03)), FRONT, "Dark", 0.004, 0.06)
    paint("FrontBumper", rounded(-0.545, -0.445, 0.318, 0.372, (0.022, 0.008, 0.008, 0.022)), FRONT, "Metal", 0.006, 0.06)
    paint("FrontBumper", rounded(-0.538, -0.452, 0.324, 0.366, (0.018, 0.005, 0.005, 0.018)), FRONT, "FogLamp", 0.008, 0.06)
    # A side repeater on each front fender, behind the arch.
    fender = pieces.mesh("Fender.R")
    for tone, grow, lift in (("Dark", 0.004, 0.003), ("Indicator", 0.0, 0.006)):
        r0, r1 = 1.235 - grow, 1.275 + grow
        on(fender, [(r0, u_at(r0, 0.588 - grow)), (r1, u_at(r1, 0.588 - grow)), (r1, u_at(r1, 0.608 + grow)), (r0, u_at(r0, 0.608 + grow))], tone, lift, (0.3, 1.0))

    # The tail clusters: a rounded unit across each corner, on the hatch's end and on round
    # onto the side, split by the hatch's edge. On the side the tail and brake lamp over an
    # amber indicator; on the hatch the same red, and the reverse lamp inside it.
    def panel_at(z):
        """The station on the tail panel at height z (the panel's stations are heights)."""
        lo, hi = REAR[1], PANEL
        for _ in range(50):
            mid = (lo + hi) / 2
            lo, hi = (mid, hi) if UP(mid) > z else (lo, mid)
        return lo

    def seam(z):
        """The hatch's edge on the tail panel at height z: where across, and where in the
        corner's view."""
        x, a, _ = at(panel_at(z), GTOP)
        return a, corner_s(x, a)

    def corner_s(x, a):
        return (a + FRONT_OVERHANG + WHEELBASE / 2 - x) / math.sqrt(2)

    # Seen from the rear corner, half way between the rear's view and the side's, so the
    # lens lies round the corner in one piece with clean edges.
    corner = ((0, 0, 0), (1 / math.sqrt(2), 1 / math.sqrt(2), 0), (0, 0, 1))
    z0, z1 = 0.672, 0.838
    (a0, s0), (a1, s1) = seam(z0), seam(z1)
    far = corner_s(3.79, at(3.79, SH)[1])
    split, inner, band, gap = 0.505, 0.385, z0 + 0.058, 0.004
    for tone, grow, lift in (("Dark", 0.0, 0.003), (None, -0.007, 0.006)):
        g = gap - grow
        # On the hatch: in to the plate, its inner end rounded.
        unit = rounded(inner - grow, a1 + 0.05, z0 - grow, z1 + grow, (0.035 + grow, 0.0, 0.0, 0.035 + grow))
        unit = cut(unit, (a0 - g, z0), (a1 - g, z1), True)
        if tone:
            paint("Hatch", unit, REAR_VIEW, tone, lift, 0.05)
        else:
            paint("Hatch", car._clip(unit, 0, split - g / 2, False), REAR_VIEW, "ReverseLamp", lift, 0.05)
            paint("Hatch", car._clip(unit, 0, split + g / 2, True), REAR_VIEW, "TailBrake", lift, 0.05)
        # On the shell: round the corner onto the side, its outer end rounded.
        unit = rounded(s0 - 0.05, far + grow, z0 - grow, z1 + grow, (0.0, 0.03 + grow, 0.065 + grow, 0.0))
        unit = cut(unit, (s0 + g, z0), (s1 + g, z1), False)
        if tone:
            paint("Shell", unit, corner, tone, lift, 0.025)
        else:
            paint("Shell", car._clip(unit, 1, band - g / 2, False), corner, "Indicator", lift, 0.025)
            paint("Shell", car._clip(unit, 1, band + g / 2, True), corner, "TailBrake", lift, 0.025)
    # The third brake lamp: a strip inside the rear glass's top edge.
    for tone, grow, lift in (("Dark", 0.004, 0.003), ("BrakeLamp", 0.0, 0.006)):
        b0, b1 = REAR[0] + 0.022 - grow, REAR[0] + 0.044 + grow
        on(hatch, [(b0, u_across(b0, 0.15 + grow)), (b1, u_across(b1, 0.15 + grow)), (b1, MID), (b0, MID)], tone, lift, (0.3, 1.0))
    # The rear fog lamp: one, low in the bumper on the driver's side (the left), and a
    # reflector like it on the other (`TailLamp`: only a colour here).
    fog = lambda grow: rounded(0.40 - grow, 0.52 + grow, 0.405 - grow, 0.45 + grow, (0.012,) * 4)  # noqa: E731
    paint("RearBumper", fog(0.006), REAR_VIEW, "Dark", 0.003, 0.03)
    left_only("RearBumper", fog(0.0), REAR_VIEW, "RearFog", "TailLamp", 0.008, 0.03)
    # The plate's recess in the hatch.
    paint("Hatch", [(0.0, 0.64), (0.255, 0.64), (0.26, 0.645), (0.26, 0.765), (0.255, 0.77), (0.0, 0.77)], REAR_VIEW, "Inside", 0.003)

    # Shut lines: the doors', the bonnet's, the hatch's.
    door = pieces.mesh("Door.R")
    for x in DOOR:
        on(door, [(x - 0.003, L2), (x + 0.003, L2), (x + 0.003, FOOT), (x - 0.003, FOOT)], "Dark", 0.002, (0.3, 1.0))
    on(door, [(DOOR[0], L2), (DOOR[1], L2), (DOOR[1], L2 + 0.06), (DOOR[0], L2 + 0.06)], "Dark", 0.002, (0.3, 1.0))
    bonnet = pieces.mesh("Bonnet")
    on(bonnet, [(BONNET[0], RAIL), (BONNET[1], RAIL), (BONNET[1], RAIL + 0.06), (BONNET[0], RAIL + 0.06)], "Dark", 0.002, (0.3, 1.0))
    on(bonnet, [(BONNET[0], RAIL), (BONNET[0] + 0.006, RAIL), (BONNET[0] + 0.006, MID), (BONNET[0], MID)], "Dark", 0.002, (0.3, 1.0))
    on(hatch, [(HATCH_TOP, GTOP), (HATCH_TOP + 0.006, GTOP), (HATCH_TOP + 0.006, MID), (HATCH_TOP, MID)], "Dark", 0.002, (0.3, 1.0))
    on(hatch, [(HATCH_TOP, GTOP), (PANEL, GTOP), (PANEL, GTOP + 0.15), (HATCH_TOP, GTOP + 0.15)], "Dark", 0.002, (0.02, 1.0))
    # The rub strip along the doors and the quarters.
    for mesh, x0, x1 in ((pieces.mesh("Fender.R"), ARCH_ENDS[0] + 0.04, DOOR[0]), (door, DOOR[0], DOOR[1]), (shell, DOOR[1], ARCH_STARTS[1] - 0.04)):
        on(mesh, [(x0, BUMP - 0.45), (x1, BUMP - 0.45), (x1, BUMP), (x0, BUMP)], "Dark", 0.004, (0.3, 1.0))
    # The door handle: a dark pull under the belt.
    hx = DOOR[1] - 0.2
    on(door, [(hx, SH - 0.55), (hx + 0.13, SH - 0.55), (hx + 0.13, SH - 0.15), (hx, SH - 0.15)], "Dark", 0.004, (0.3, 1.0))


# The driver's eye (the chassis' `eye`, `catalogue/chassis.rs`): x, a, z; the driver sits
# on the left. The mirrors are aimed for it (see "Mirrors" in CLAUDE.md).
EYE = Vector((2.25, -0.36, 1.08))
# The door mirrors: the glass's half width and height, and how much wider each (left,
# right) shows than flat glass would (convex mirrors; the file's "convex" line).
DOOR_GLASS = (0.078, 0.046)
CONVEX = (20, 50)


solid = car.solid


def aimed(m, view):
    """The normal of glass at `m` that shows the eye what lies along `view` from it."""
    return car.aimed(EYE, m, view)


across = car.across


def glass_face(mesh, points, n, tone):
    """A face through `points` (build coordinates) turned to face `n`."""
    car.glass_face(P, mesh, points, n, tone)


def oblong(c, v, w, half_w, half_h, cut):
    """An oblong with its corners cut, round its middle `c` in the plane of `v` (up) and
    `w` (across)."""
    hw, hh = half_w, half_h
    corners = [(hw, cut - hh), (hw, hh - cut), (hw - cut, hh), (cut - hw, hh), (-hw, hh - cut), (-hw, cut - hh), (cut - hw, -hh), (hw - cut, -hh)]
    return [c + w * a + v * b for a, b in corners]


def door_mirror(pieces, side):
    """A door mirror (`side` -1 the left, 1 the right): a body-coloured pod on a foot from
    the sail at the door glass's front corner, swept back, its glass aimed for the driver:
    behind and a little out, the car's flank just in view at its inner edge."""
    mesh = pieces.whole("Mirror.L" if side < 0 else "Mirror.R")
    hw, hh = DOOR_GLASS
    _, base, foot = at(SAIL - 0.04, FOOT)
    m = Vector((SAIL + 0.04, side * (base + 0.135), foot + 0.062))
    # The view's half-width (rad) as the eye sees it, widened, and the flank behind (in).
    half = (1 + CONVEX[side > 0] / 100) * hw / (m - EYE).length
    flank = math.atan2(abs(m.y) - HALF, 3.9 - m.x)
    out, down = 0.85 * half - flank, -0.02
    view = Vector((math.cos(out) * math.cos(down), side * math.sin(out) * math.cos(down), math.sin(down)))
    n = aimed(m, view)
    v, w = across(n)
    inboard = Vector((0.0, -side, 0.0))
    # The pod: round the glass, narrowing forwards and in towards the door.
    pod = [
        oblong(m - n * 0.098 + inboard * 0.036, v, w, 0.42 * hw, 0.5 * hh, 0.012),
        oblong(m - n * 0.072 + inboard * 0.02, v, w, 0.8 * hw, 0.85 * hh, 0.016),
        oblong(m - n * 0.036 + inboard * 0.006, v, w, hw + 0.006, hh + 0.006, 0.016),
        oblong(m - n * 0.004, v, w, hw + 0.008, hh + 0.008, 0.014),
    ]
    solid(mesh, [[P(*p) for p in ring] for ring in pod], "Paint")
    # The foot: out of the sail (its root sunk into it) to the pod's inner end, ahead of
    # the glass, so from the seat nothing stands before it.
    arm = [(0.028, -0.02), (-0.034, -0.02), (-0.04, -0.008), (-0.034, 0.014), (0.022, 0.014), (0.03, 0.0)]
    solid(mesh, [section(SAIL - 0.045, side * (base - 0.02), foot + 0.036, arm), section(m.x - 0.07, side * (base + 0.07), m.z - 0.004, arm)], "Paint")
    glass_face(mesh, oblong(m - n * 0.002, v, w, hw + 0.004, hh + 0.004, 0.012), n, "Dark")
    glass_face(mesh, oblong(m, v, w, hw, hh, 0.01), n, "Mirror")


def interior_mirror(pieces):
    """The rear-view mirror under the roof's front edge: a dark housing on a stem, its
    glass aimed for the driver at the rear glass's middle."""
    mesh = pieces.whole("Shell")
    x = SCREEN[1] - 0.01
    top = UP(x)
    m = Vector((x, 0.0, top - 0.10))
    n = aimed(m, Vector(((REAR[0] + REAR[1]) / 2, 0.0, (UP(REAR[0]) + UP(REAR[1])) / 2)) - m)
    v, w = across(n)
    housing = [oblong(m - n * 0.004, v, w, 0.118, 0.034, 0.012), oblong(m - n * 0.028, v, w, 0.108, 0.027, 0.01)]
    solid(mesh, [[P(*p) for p in ring] for ring in housing], "Dark")
    foot = m - n * 0.018 + v * 0.026

    def square(c):
        return [c + Vector((dx, da, 0.0)) for dx, da in ((0.006, 0.006), (-0.006, 0.006), (-0.006, -0.006), (0.006, -0.006))]

    solid(mesh, [[P(*p) for p in square(foot)], [P(*p) for p in square(Vector((x - 0.02, 0.0, UP(x - 0.02) - 0.004)))]], "Dark")
    glass_face(mesh, oblong(m, v, w, 0.111, 0.027, 0.01), n, "Mirror")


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


# The widebody flares: bolt-on, as tuned hatches of the nineties wore them, a lip round
# each arch standing out for wider tires, its flange screwed to the body. The section (out
# from the arch's edge, out from the body), round from the flange's top edge on the body
# to the lip and back under it; the flange's foot sits a little inside the body, so no gap
# shows.
FLARE = [(0.058, -0.004), (0.054, 0.008), (0.032, 0.028), (0.012, 0.042), (0.0, 0.045), (-0.008, 0.040), (-0.008, -0.004)]
FLARE_UNDER = 4  # the bands from this point on face the wheel: dark
FLARE_FOOT = 0.23  # the flares run down to here at the arch's ends
FLARE_SCREWS = 9


def flare(mesh, axle):
    """A bolt-on flare round `axle`'s arch (a solid on its own, see `FLARE`), with dark
    screw heads along its flange."""
    car.flare(mesh, P, side_at, (AXLES[axle], RADIUS[axle]), ARCH_R[axle] + 0.004, FLARE, FLARE_UNDER, FLARE_FOOT, (FLARE_SCREWS, 0.047, 0.016, 0.008, "Dark"))


def wide(pieces):
    """The widebody pieces: the widebody fender is the stock fender's welded skin as it is
    (`Pieces.stand_in`, so swapping fenders never opens a seam) with a bolt-on flare on
    its arch; the rear flares are the same flares on their own, over the shell's rear
    arches. Made after the decals, so none is cast onto them."""
    flare(pieces.stand_in("WideFender.R", "Fender.R"), 0)
    flare(pieces.mesh("RearFlare.R"), 1)


def low_outline(s):
    """The bumpers' and the sills' outline in plan at station s: (x, a)."""
    a = min(NOSE.half(0, s), TAIL.half(0, LENGTH - s))
    return s + NOSE.shear(0, s, a) - TAIL.shear(0, LENGTH - s, a), a


def add_ons(pieces):
    # Front lip: a splitter under the bumper standing out round the nose to the arches,
    # its edge turned down a little, dark underneath.
    front = [(NOSE.plan(0, a) - 0.03, a + (0.01 if a else 0.0)) for a in (0.0, 0.3, 0.42, 0.52, 0.62, 0.70)]
    for s in (0.06, 0.16, 0.26, 0.36, ARCH_STARTS[0] - 0.01):
        x, a = low_outline(s)
        front.append((x - 0.012 * clamp((0.4 - s) / 0.3), a + 0.014))
    plan = front + [(ARCH_STARTS[0] - 0.01, HALF - 0.09), (0.28, 0.62), (0.16, 0.0)]
    z = LOW(0.1) - 0.004
    mesh = pieces.mesh("FrontLip")
    mesh.slab([P(x, a, 0)[:2] for x, a in plan], z - 0.012, z, "Paint", "Dark")
    edge = front[:8]
    for p, q in zip(edge, edge[1:]):
        lip = [P(p[0], p[1], z - 0.012), P(q[0], q[1], z - 0.012), P(q[0], q[1], z - 0.032), P(p[0], p[1], z - 0.032)]
        pieces.face("FrontLip", lip, (0, 1, 0), "Paint", "Dark")
    # Side skirts: a wedge along each sill between the arches, standing out and down.
    profile = [(-0.03, 0.135), (0.012, 0.13), (0.035, 0.16), (0.022, 0.255), (-0.01, 0.29)]
    xs = [ARCH_ENDS[0] + 0.01 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.02) * i / 6 for i in range(7)]
    rings = [[P(x, HALF + da, z) for da, z in profile] for x in xs]
    pieces.mesh("SideSkirt.R").solid(rings, "Paint")
    # Roof spoiler: a wedge along the roof's rear edge, following its crown, overhanging
    # the rear glass, its ends turned down.
    mesh = pieces.whole("RearSpoiler")
    front_, back = REAR[0] - 0.22, REAR[0] + 0.07
    half = 0.49
    rings = []
    for f in [-1, -0.9, -0.6, -0.3, 0, 0.3, 0.6, 0.9, 1]:
        a = f * half
        drop = lambda s: RAIL_DROP(s) * 0.45 * abs(f) ** 2.5 + (0.02 if abs(f) == 1 else 0.0)  # noqa: E731
        zf, zb = UP(front_) - drop(front_), UP(REAR[0]) - drop(REAR[0])
        wedge = [(back - front_, -0.012), (0.0, -0.004), (0.02, 0.012), (back - front_, 0.034)]
        rings.append([P(front_ + dx, a, zf + (zb - zf) * dx / (back - front_) + dz) for dx, dz in wedge])
    mesh.solid(rings, "Paint")
    # The wing: an aerofoil on two stands from the hatch under the glass, with end plates.
    mesh = pieces.whole("RearWing")
    x0, zt = REAR[1] - 0.05, UP(REAR[1])
    span = 0.62
    chord, lift = 0.24, 0.19
    foil = [(chord, 0.022), (chord * 0.5, -0.004), (0.0, 0.0), (0.03, 0.02), (chord * 0.5, 0.028)]
    rings = [section(x0 - 0.02, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        a = side * 0.55 * span
        stand = [(0.06, -0.02), (0.035, -0.02), (0.06, lift + 0.01), (0.11, lift + 0.01)]
        mesh.solid([section(x0, a - 0.006, zt - 0.01, stand), section(x0, a + 0.006, zt - 0.01, stand)], "Dark")
        plate = [(chord + 0.03, -0.03), (-0.02, -0.01), (-0.01, 0.06), (chord + 0.04, 0.09)]
        mesh.solid([section(x0 - 0.02, side * span - 0.004, zt + lift, plate), section(x0 - 0.02, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear bumper rising to the tail, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.03, LENGTH - 0.03
    half = 0.5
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
    wide(pieces)
    mirror(pieces)
    add_ons(pieces)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], wide=args["wide"], smooth=SMOOTH)
