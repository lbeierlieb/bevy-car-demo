"""The Bothy: a tall, square four-door of the early two-thousands, closely resembling the American and
Japanese one of 2003-06, before its facelift (proportions from its maker's dimension drawing, its
published dimensions and photographs): a box with the edges taken off, its side one calm convex
surface from the sills to the roof with the glass flush in it, a short high bonnet, big unpainted
panels standing out of the paint (the nose, wings and rear quarters up to one level line, sills,
bumpers, the tailgate's foot, the roof's sides) with broad lips round the arches, square lamps in the
nose's corners, a flat trapeze of a grille between them, doors that open against each other without a
post between, one split tailgate. No badges, lettering or copied wheels.

    tools/models/build.sh bothy [--render DIR [--add-ons] [--views ...]]

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said by
formulas in `bothy_form.py` (change the shape there); the rows here only say where the sheet's lines
run. The unpainted panels stand out of it by `form.proud`: a gap's width beside each of their edges
the sheet rises, so every edge is two lines of the mesh with a dark strip between: the gap, or the
shadow under the edge. What one sees is drawn as lines in a view and cut into it (`Body`), as
`aldine.py` does.

Coordinates while building: x from the nose, a across to the right, z up; `P` turns them into
Blender's.
"""

import copy
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402

import bothy_form as form  # noqa: E402
import carving  # noqa: E402
import surface  # noqa: E402
from carving import Skin, across_car, followed, span, split_at  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE
CLAD = "Cladding"  # the unpainted panels' tone

# The chassis (`catalogue/bothy/chassis.ron`): the factory's wheels.
LENGTH = 4.30
FRONT_OVERHANG = 0.804
WHEELBASE = 2.575
TRACK = (1.565, 1.565)
RADIUS = (0.3537, 0.3537)  # 215/70 R16
TIRE_WIDTH = (0.215, 0.215)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUB = 0.3537
ARCH_R = (0.428, 0.428)
WELL = 0.4035  # the wells behind the openings, narrower: what the tires have room in
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
# The floor between the wheels: the chassis' `floor`, how far out it's flat (x, a), rising behind.
PAN = (0.200, [(0.45, 0.44), (1.26, 0.44), (1.31, 0.70), (2.93, 0.70), (2.98, 0.57), (3.03, 0.57, 0.200), (3.33, 0.57, 0.220), (3.63, 0.57, 0.257), (3.93, 0.57, 0.284)])
WALL = 0.954  # the engine room's rear wall

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards. Along the cabin: 4 the roof's edge, 5 the side
# glass's top, 7 its foot, 18 the sill. The rows run round the nose, over the car and round the tail,
# their outer ends fanned into the wheels' openings.

COLUMNS = 19
AROUND = [0.0, 0.11, 0.22, 0.33, 0.43, 0.52, 0.60, 0.675, 0.745, 0.81, 0.87, 0.925, 0.98, 1.035, 1.09, 1.14, 1.19, 1.24, 1.29]  # metres along the plan
WIDE = [0.0, 0.21, 0.40, 0.56, 0.68, 0.76, 0.83, 0.885, 0.925, 0.955, 0.98, 1.00, 1.025, 1.065, 1.11, 1.155, 1.20, 1.245, 1.29]  # (as the tailgate's rows lie)
SPOKE = 0.31  # the fans end this far from the wheels' middles
HEIGHTS = {k: form.Curve([(0.9, z - 0.012), (4.2, z + 0.022)], flat=True) for k, z in ((7, 1.160), (8, 1.085), (9, 1.010), (10, 0.920), (11, 0.825), (12, 0.725))}


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return AXLES[axle] + reach * c, HUB + reach * s


def round_end(shape, middle, corner, degrees, behind=False, wide=0.0):
    """A row round the nose (or the tail), found on the shape from outside: from height `middle`
    over `corner` into the wheel's opening; `wide`: how much its columns lie as the tailgate's."""
    axle = 1 if behind else 0
    x1, z1 = spoke(axle, degrees)
    t1 = float(form.at(x1))
    t = (np.array(AROUND) * (1 - wide) + np.array(WIDE) * wide) / AROUND[-1]
    first, last = (form.END, t1) if behind else (0.0, t1)
    t = first + (last - first) * t
    k = np.arange(COLUMNS)
    z = middle + (corner - middle) * form.smooth((k - 3) / 5.0)
    z = z + (z1 - z) * form.smooth((k - 8) / 10.0)
    p, n = form.on_plan(t)
    # (The first crossing from outside: steps, then halves.)
    where = lambda s: np.stack([p[:, 0] - n[:, 0] * s, p[:, 1] - n[:, 1] * s, z], axis=1)  # noqa: E731
    steps = np.linspace(-0.03, 0.40, 87)
    out = np.array([shape(where(np.full(COLUMNS, s))) for s in steps])
    near, far = np.empty(COLUMNS), np.empty(COLUMNS)
    for i in range(COLUMNS):
        hit = np.flatnonzero(out[:, i] <= 0)
        j = hit[0] if len(hit) else len(steps) - 1
        near[i], far[i] = steps[max(j - 1, 0)], steps[j]
    for _ in range(20):
        half = (near + far) / 2
        inside = shape(where(half)) <= 0
        near, far = np.where(inside, near, half), np.where(inside, half, far)
    return where((near + far) / 2)


def down(out, x8, degrees, axle, sill, shape):
    """The columns from the eighth on: down the side at x `x8`, then into the wheel's opening at
    `degrees`, or down to the sill at (x, z)."""
    for k in range(8, 13):
        out[k] = x8, 0, float(HEIGHTS[k](x8))
    x12, z12 = out[12][0], out[12][2]
    if sill:
        for k, z in ((13, 0.620), (14, 0.530), (15, 0.450), (16, 0.385), (17, 0.320)):
            out[k] = x8 + (sill[0] - x8) * (z12 - z) / (z12 - sill[1]), 0, z
        out[18] = sill[0], 0, sill[1]
        out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])
        return
    # (Beside the sills the fans end lower, so that the openings' feet are on the sheet.)
    beside = math.sin(math.radians(degrees)) < 0.1
    x1, z1 = spoke(axle, degrees, 0.38 if beside else SPOKE)
    for k in range(13, 19):
        t = (k - 12) / 6
        out[k] = x12 + (x1 - x12) * t, 0, z12 + (z1 - z12) * t
    out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])


def over_bonnet(x_middle, crest, degrees, shape):
    """A row over the bonnet: `crest`, column 7's place (x, a) on the wing."""
    out = np.zeros((COLUMNS, 3))
    xc, ac = crest
    ridge = float(form.RIDGE(x_middle + 0.04)) / ac
    for k, share in enumerate((0.0, 0.5 * ridge, ridge - 0.04, *(ridge + (1 - ridge) * t for t in (0.13, 0.36, 0.60, 0.82)), 1.0)):
        a = ac * share
        x = x_middle + (xc - x_middle) * share**2.5
        out[k] = x, a, float(form.top(x, a))
    x8, high = out[7][0] + 0.02, out[7][2]
    x1, z1 = spoke(0, degrees)
    for k in range(8, 19):  # (falling over the wing's side)
        t = (k - 7) / 11
        out[k] = x8 + (x1 - x8) * t, 0, high + (z1 - high) * t**0.9
    out[8:, 1] = shape.beside(np.maximum(out[8:, 0], 0.50), out[8:, 2])
    return out


def over_cabin(x_middle, xc, degrees, axle, sill, shape):
    """A row over the cabin: from the middle to where roof and side meet at `xc`, down the side."""
    out = np.zeros((COLUMNS, 3))
    lo, hi = 0.95, 1.76
    for _ in range(40):  # (where roof and side meet)
        z = (lo + hi) / 2
        lo, hi = (z, hi) if form.roof(xc, form.glass(xc, z)) > z else (lo, z)
    foot = float(HEIGHTS[7](xc))
    ze = max(lo, foot + 0.030)
    ae = float(form.glass(xc, ze))
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        a = (ae - 0.03) * share
        x = x_middle + (xc - x_middle) * share**2
        out[k] = x, a, max(float(form.roof(x, a)), float(form.top(x, a)))
    a = ae - 0.035
    out[4] = xc, a, max(float(form.roof(xc, a)), float(form.top(xc, a)))
    for k, t in ((5, 0.14), (6, 0.55), (7, 1.0)):
        z = ze + (min(foot, ze - 0.012) - ze) * t
        out[k] = xc, float(form.glass(xc, z)), z
    down(out, xc, degrees, axle, sill, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def over_gate(high, corner, xc, degrees, shape):
    """A row across the tailgate's glass at the height `high`, round its pillar at the height `corner`,
    then down the side at `xc`."""
    out = np.zeros((COLUMNS, 3))
    a = 0.7
    for _ in range(40):  # (where the glass and the side meet)
        a = float(form.glass(float(form.back(a, corner)), corner))
    a -= 0.035
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        z = high + (corner - high) * share**2
        out[k] = float(form.back(a * share, z)), a * share, z
    out[4] = float(form.back(a, corner)), a, corner
    x4, foot = out[4][0], min(float(HEIGHTS[7](xc)), corner - 0.02)
    for k, t in ((5, 0.16), (6, 0.55), (7, 1.0)):
        x, z = x4 + (xc - x4) * t, corner + (foot - corner) * t
        out[k] = x, float(form.glass(x, z)), z
    down(out, xc, degrees, 1, None, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cabin, the tailgate, the tail."""
    out, parts = [], {}
    low = [0.298, 0.301, 0.305, 0.311, 0.325, 0.350, 0.384, 0.424, 0.466, 0.508, 0.546, 0.578, 0.602, 0.618, 0.629, 0.638, 0.650, 0.670, 0.705, 0.750, 0.795, 0.838]
    for i, z in enumerate(low):
        out.append(round_end(shape, z, z + 0.05 * max(z - 0.7, 0) / 0.14, 203 - 73 * (i / (len(low) - 1))))
    parts["bonnet"] = len(out)
    nose = [(0.082, 0.325, 0.775, 126), (0.100, 0.350, 0.782, 122), (0.128, 0.385, 0.787, 117), (0.170, 0.430, 0.791, 111), (0.225, 0.485, 0.794, 104), (0.295, 0.550, 0.796, 96), (0.380, 0.625, 0.797, 88), (0.475, 0.705, 0.797, 79), (0.575, 0.785, 0.796, 70), (0.670, 0.865, 0.795, 61), (0.755, 0.940, 0.793, 52), (0.825, 1.005, 0.790, 44)]
    for x, xc, ac, deg in nose:
        out.append(over_bonnet(x, (xc, ac), deg, shape))
    parts["cabin"] = len(out)
    front = [(0.890, 1.070, 34), (0.945, 1.125, 21), (1.010, 1.180, 6), (1.080, 1.235, -12)]
    for x, xc, deg in front:
        out.append(over_cabin(x, xc, deg, 0, None, shape))
    sides = [(1.160, 1.300, 1.285), (1.245, 1.370, 1.350), (1.330, 1.440, 1.425), (1.405, 1.505, 1.505), (1.470, 1.570, 1.585), (1.545, 1.645, 1.670), (1.640, 1.735, 1.765), (1.770, 1.845, 1.870), (1.920, 1.970, 1.985), (2.080, 2.105, 2.110), (2.240, 2.245, 2.240), (2.400, 2.390, 2.380), (2.560, 2.535, 2.520), (2.710, 2.670, 2.650), (2.840, 2.790, 2.765), (2.950, 2.895, 2.865)]
    for x, xc, x18 in sides:
        out.append(over_cabin(x, xc, None, 0, (x18, 0.270), shape))
    for x, xc, deg in [(3.055, 2.990, 196), (3.160, 3.090, 177), (3.270, 3.195, 158), (3.385, 3.305, 138), (3.500, 3.415, 119), (3.610, 3.520, 102), (3.715, 3.615, 88), (3.810, 3.700, 76), (3.890, 3.775, 67), (3.950, 3.835, 60)]:
        out.append(over_cabin(x, xc, deg, 1, None, shape))
    parts["gate"] = len(out)
    gate = [(1.650, 1.640, 3.860, 57), (1.615, 1.605, 3.872, 55), (1.560, 1.550, 3.881, 53), (1.480, 1.470, 3.888, 51.5), (1.390, 1.380, 3.894, 50), (1.300, 1.290, 3.899, 48.5), (1.225, 1.215, 3.903, 47), (1.155, 1.145, 3.907, 45.5), (1.085, 1.080, 3.911, 44)]
    for z, zc, xc, deg in gate:
        out.append(over_gate(z, zc, xc, deg, shape))
    parts["tail"] = len(out)
    tail = [(1.020, 37), (0.955, 33), (0.900, 29), (0.850, 25.5), (0.795, 21.5), (0.735, 17), (0.675, 14.5), (0.622, 12), (0.582, 10), (0.556, 8.5), (0.540, 7.5), (0.529, 6.5), (0.519, 5.5), (0.508, 4.5), (0.492, 3), (0.470, 1.5), (0.442, 0), (0.412, -2), (0.386, -4), (0.364, -6), (0.352, -8), (0.345, -10), (0.339, -12), (0.334, -14)]
    for z, deg in tail:
        out.append(round_end(shape, z, z, deg, True, float(form.smooth((z - 0.60) / 0.40))))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net, parts


def ease(net, shape, parts, turns=8):
    """Evens the net out: every point towards the middle of its neighbours, on the shape, but where
    rows lie along an edge (the bumpers' shelves, the windscreen's foot, the roof's end): the evened
    net would fold over itself there."""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    b, c, g, t = (parts[k] for k in ("bonnet", "cabin", "gate", "tail"))
    for (r0, r1), (c0, c1) in (((b - 4, c + 5), (6, 17)), ((b, b + 5), (1, 4)), ((c + 18, g - 1), (9, 17)), ((g - 3, t + 8), (5, 17)), ((t - 2, t + 6), (1, 5))):
        some[r0 : r1 + 1, c0 : c1 + 1] = 1
    for _ in range(turns):
        middle = (net[:-2, 1:-1] + net[2:, 1:-1] + net[1:-1, :-2] + net[1:-1, 2:]) / 4
        net[1:-1, 1:-1] += 0.6 * some[1:-1, 1:-1] * (middle - net[1:-1, 1:-1])
        net = np.where(some > 0, shape.onto(net.reshape(-1, 3)).reshape(net.shape), net)
    return net


def laid(shape):
    net, parts = rows(shape)
    net = shape.onto(net.reshape(-1, 3)).reshape(net.shape)
    net = ease(net, shape, parts)
    sheet = surface.Sheet(net, mods=[shape.folded], fit=3, form=lambda points, places: shape.onto(points))
    sheet.parts = parts
    # (Lines are traced on the sheet before the cladding stands out of it: on its steep edges a ray
    # goes astray.)
    whole = copy.copy(sheet)
    whole.mods = [shape.folded, form.proud]
    whole.points, whole.normals = whole(whole.table), whole.normal(whole.table)
    whole.plain = sheet
    return whole


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.10
GRID = (0.370, 25.0)  # how fine the mesh is: metres and degrees from corner to corner
NOSE, TAIL = (-0.2, 0.80), (3.7, 4.5)
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)
GAP = form.RISER
# From the side: the front door's window, the rear one's; each with a black edge.
WINDOW = [(1.345, 1.148, 0.030), (2.206, 1.160, 0.045), (2.300, 1.290, 0.055), (2.300, 1.578, 0.035), (1.680, 1.560, 0.160), (1.546, 1.511, 0.260), (1.328, 1.214, 0.040)]
REAR_WINDOW = [(2.612, 1.168, 0.045), (2.955, 1.174, 0.022), (2.955, 1.580, 0.032), (2.462, 1.582, 0.032), (2.462, 1.300, 0.055)]
EDGE = 0.020
PARTING = 2.367  # between the doors
SAIL = ((1.468, 1.140), (1.488, 1.330))  # the front window's black corner the mirror stands on: its rear edge
# Across the car behind the doors: the glass's foot and its top, all round to the tailgate; its front
# edge behind the pillar; how far round one sees through.
BELT = form.Curve([(3.00, 1.166), (3.60, 1.180), (4.20, 1.191)])
EAVES = 1.603
PILLAR = 3.122
# From above: the windscreen, the bonnet's rear edge and side, the gutters beside the roof's middle.
SCREEN = [(0.958, 0, 0), (0.970, 0.20), (1.008, 0.42), (1.054, 0.58), (1.094, 0.685), (1.120, 0.735), (1.150, 0.751), (1.225, 0.743), (1.340, 0.723), (1.460, 0.700), (1.555, 0.679), (1.584, 0.640), (1.570, 0.54), (1.543, 0.40), (1.519, 0.20), (1.513, 0, 0)]
COWL = [(float(form.COWL(a)), a) for a in (0, 0.20, 0.42, 0.58, 0.68, 0.73)]
LID_SIDE = [(0.300, 0.7000), (0.420, 0.7250), (0.560, 0.7310), (0.700, 0.7330), (0.840, 0.7340), (0.940, 0.7332), (0.985, 0.7328), (1.020, 0.7322), (1.050, 0.7314), (1.075, 0.7300)]
GUTTER = form.GUTTER
# From ahead: the bonnet's front edge, the grille with its frame, the intake, the bright panel under it.
LID_EDGE = [(0.0, 0.9100), (0.20, 0.9110), (0.38, 0.9145), (0.52, 0.9200), (0.62, 0.9260)]
LID_CORNER = [(0.573, 0.9260), (0.640, 0.9320), (0.700, 0.9380), (0.760, 0.9440)]  # (going on, seen from the corner)
FRAME_OUT = [(0.0, 0.900, 0), (0.362, 0.900, 0.012), (0.306, 0.738, 0.022), (0.0, 0.738, 0)]
GRILLE = [(0.0, 0.888, 0), (0.310, 0.888, 0.012), (0.264, 0.772, 0.020), (0.0, 0.772, 0)]
INTAKE = [(0.0, 0.612, 0), (0.383, 0.612, 0.010), (0.383, 0.499, 0.010), (0.0, 0.499, 0)]
BLADE = form.BAR[0]
# The head lamp seen from the corner (along the right, height).
CORNER = ((0.7071, 0.7071, 0), (0, 0, 1), (-0.7071, 0.7071, 0))
INWARDS = (0.7071, -0.7071, 0)
LAMP = [(0.402, 0.886, 0.022), (0.590, 0.888, 0), (0.772, 0.888, 0.028), (0.762, 0.810, 0.05), (0.700, 0.696, 0.050), (0.398, 0.690, 0.022)]
FOG = (0.516, 0.492, 0.072)
# (From behind, or with an "x" from the side.)
TAIL_LAMP = [(form.GATE_HALF + GAP, 1.0225, 0), (form.GATE_HALF + GAP, 0.95), (form.GATE_HALF + GAP, form.GATE_LINE), (form.GATE_HALF + GAP, 0.81), (form.GATE_HALF + GAP, 0.737, 0), ("x", 4.04, 0.738), ("x", 3.980, 0.742, 0), ("x", 3.935, 0.785), ("x", 3.885, 0.838, 0), ("x", 3.883, 0.925)]  # (from under the cladding's edge on)
HATCH = [(0.0, EAVES), (0.20, EAVES), (0.42, EAVES), (0.505, EAVES), (0.572, EAVES), (0.602, EAVES), (0.622, EAVES), (0.636, 1.500), (0.649, 1.380), (0.660, 1.270), (0.665, 1.190), (0.668, 1.110), (0.668, 1.010), (0.668, 0.886), (0.668, 0.8815), (0.668, 0.735), (0.668, 0.670), (0.668, 0.610), (0.668, 0.565), (0.655, 0.546), (0.630, 0.541), (0.42, 0.541), (0.20, 0.541), (0.0, 0.541)]
BACKLIGHT = [(0.0, 1.570, 0), (0.575, 1.570, 0.060), (0.613, 1.212, 0.040), (0.0, 1.212, 0)]
RECESS = [(0.0, 0.798, 0), (0.336, 0.798, 0.030), (0.358, 0.580, 0.030), (0.0, 0.580, 0)]
FRONT_SEAM = [(0.407, 0.945), (0.407, 0.870), (0.408, 0.815), (0.420, 0.788), (0.470, 0.735), (0.530, 0.672), (0.60, 0.61)]
BUMPER_SEAM = 0.531
CHIN, FOOT, UNDER = 0.306, 0.350, 0.284  # under these nose, tail and sides are black
INTAKE_DEEP, FOG_DEEP, LAMP_DEEP, TAIL_DEEP, RECESS_DEEP, GRILLE_DEEP = 0.060, 0.045, 0.062, 0.030, 0.016, 0.045
ARCHES = ("arch0", "arch1")
RINGS = (0.042, 0.082, 0.102)  # lines round the openings over their lips, so far outside them (metres)

at = lambda x: float(form.at(x))  # noqa: E731
FRONT_WAY = [0.0, 0.22, 0.42, 0.54, 0.66, 0.79, at(0.262)]  # places round the front bumper, along the plan
BACK_WAY = [at(3.86), at(3.95), at(4.03), at(4.10), at(4.16), *(form.END - d for d in (0.78, 0.71, 0.58, 0.30, 0.0))]
# Rows of corners along the sides, by their height.
FLANK = (0.520, 0.660, 0.790, 0.890, 1.060, 1.110)


def around(sheet, points):
    """The sheet's places of points said by how far along the body's outline in plan they are and
    how high: each seen straight from outside."""
    out = []
    for t, z in points:
        (q,), (n,) = form.on_plan(np.array([t]))
        view = ((n[1], -n[0], 0), (0, 0, 1), (n[0], n[1], 0))
        out += sheet.trace(view, [(float(q[0] * n[1] - q[1] * n[0]), z)], (q[0] - 0.35, q[0] + 0.35))
    return out


def mixed(sheet, line):
    """Places of a line round the tail's corner: each point from behind (across, height) or, with an
    "x" before it, from the side (along, height)."""
    return [(sheet.trace(SIDE, [q[1:3]], (3.6, 4.4)) if q[0] == "x" else sheet.trace(REAR, [q[:2]], TAIL))[0] for q in line]


def drawn(sheet, traced, fine, off=0.0008, sag=0.0035):
    """Which places of a finely traced line (`fine`) it needs, so that between them it runs true: on the
    net it goes straight, which isn't straight in the view, and the mesh's edge cuts across a bend.
    `traced`: places that must be kept."""
    p = sheet(fine)
    keep, i, must = [0], 0, set(traced)
    while i < len(fine) - 1:
        best = i + 1
        for j in range(i + 2, len(fine)):
            t = np.linspace(0, 1, j - i + 1)[1:-1, None]
            on = sheet(np.array(fine[i]) * (1 - t) + np.array(fine[j]) * t)
            way = p[j] - p[i]
            size = np.linalg.norm(way)
            line = p[i : j + 1]
            # (How far the net's straight run is from the line: across the way, so to its nearest stretch.)
            gap = np.linalg.norm(on[:, None] - line[None], axis=2).min(axis=1)
            step = np.linalg.norm(np.diff(line, axis=0), axis=1).max()
            true = np.sqrt(np.maximum(gap**2 - (step / 2) ** 2, 0)).max()
            bow = np.linalg.norm(np.cross(line - p[i], way), axis=1).max() / max(size, 1e-9)
            if true > off or bow > sag or size > 0.32:
                break
            best = j
            if j in must:
                break
        i = best
        keep.append(i)
    return [fine[k] for k in keep], keep


def cut_at(line, heights):
    """A line from the side with a corner at each of the `heights` it crosses."""
    out = [line[0]]
    for p, q in zip(line, line[1:]):
        hits = sorted((z - p[1]) / (q[1] - p[1]) for z in heights if (p[1] - z) * (q[1] - z) < 0)
        out += [tuple(car.lerp(p[k], q[k], t) for k in (0, 1)) for t in hits if 0.1 < t < 0.9] + [q]
    return out


def door_line():
    """The doors' outline, its corners also where the rows along the sides cross it."""
    line = curve(form.DOORS, STEP * 1.5, True, 17)
    line = cut_at([*line, line[0]], (*FLANK[:4],))[:-1]
    for x, z in ((PARTING, 0.4235), (PARTING, 1.6440)):
        line = split_at(line, (x, z))
    return line


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = Skin(sheet, *(grid * g for g in GRID))
        self.plain = plain = sheet.plain
        trace, cut = plain.trace, skin.cut
        end = (float(sheet.shape[0] - 1), float(sheet.shape[1] - 1))
        nearest = lambda line, q: min(line, key=lambda p: math.dist(skin.flat(p), skin.flat(q)))  # noqa: E731
        true = lambda places, off=0.0035: followed(plain, places, off)  # noqa: E731
        side = (0.6, 4.02)

        def open_(places):
            cut("", places, closed=False)
            return places

        def off_arches(line):
            for name in ARCHES:
                line = skin.trim(line, name, False, 0.012)
            return line

        # The arches, and rows over their lips.
        rings = []
        for axle in (0, 1):
            x, z = AXLES[axle], HUB
            places = surface.arch(plain, (x, z), ARCH_R[axle], off_by=0.0035)
            open_(places)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in plain(places)]
            for by in RINGS:
                r = ARCH_R[axle] + by
                line = [(x + r * (c if s > 0 else math.copysign(1, c)), z + r * s if s > 0 else z + ARCH_R[axle] * s) for c, s in ways[1:-1]]
                rings.append(trace(SIDE, [q for q in line if q[1] > (0.32 if q[0] > x else 0.35)], (x - 0.75, x + 0.75)))

        # The doors with the gap round them, their parting, their windows.
        line = door_line()
        self.doors = cut("doors", trace(SIDE, line, side))
        cut("doors out", trace(SIDE, inset(line, -GAP), side))
        foot, head = (min(self.doors, key=lambda q: math.dist(plain([q])[0][[0, 2]], p)) for p in ((PARTING, 0.4235), (PARTING, 1.644)))
        self.parting = open_([foot, *trace(SIDE, [(PARTING, z) for z in (*FLANK[:4], 0.990, *FLANK[4:], 1.20, 1.32, 1.45, 1.56)], side), head])
        self.windows = []
        for name, corners in (("window", WINDOW), ("rear window", REAR_WINDOW)):
            line = filleted(corners, 0.17, True, 24)
            self.windows.append((line, cut(name, trace(SIDE, line, side))))
            cut(name + " in", trace(SIDE, inset(line, EDGE), side))
        open_(skin.trim(trace(SIDE, [(car.lerp(SAIL[0][0], SAIL[1][0], t), car.lerp(SAIL[0][1], SAIL[1][1], t)) for t in np.linspace(-0.2, 1.6, 8)], side), "window in"))

        # The windscreen, the scuttle, the roof's gutters.
        line = curve(SCREEN, STEP * 2, turn=30)
        screen = open_(trace(TOP, line, (0.7, 1.8)))
        skin.region("screen", screen)
        skin.region("screen in", open_(trace(TOP, half_inset(line, 0.020), (0.7, 1.8))))
        foot = screen[: 1 + max(range(len(screen) // 2), key=lambda i: plain([screen[i]])[0][1])]
        self.scuttle = open_([*trace(TOP, curve(COWL, STEP * 2, turn=24), (0.7, 1.4)), foot[-1]])
        skin.region("cowl", [*self.scuttle, *foot[-2::-1]])
        self.gutter = trace(TOP, GUTTER, (1.3, 4.1))
        self.gutter[0] = nearest(screen, self.gutter[0])
        beside = trace(TOP, [(x, a + form.RAIL[1]) for x, a in GUTTER[1:]], (1.3, 4.1))
        open_([self.gutter[0], *beside])
        skin.region("rail", [*self.gutter, *beside[::-1]])

        # The tail: the tailgate, the glass all round, the lamps, the plate's hollow.
        self.hatch = open_(trace(REAR, HATCH, TAIL))
        skin.region("hatch", self.hatch)
        eaves = self.hatch[HATCH.index((0.622, EAVES))]
        belt = self.hatch[HATCH.index((0.665, 1.190))]
        self.gutter = open_([*self.gutter, *trace(REAR, [(0.505, 1.640)], TAIL), *trace(REAR, [(0.505, EAVES)], TAIL)])
        across = [0.56, 0.42, 0.20, 0.0]
        for height, start, last in ((lambda x: float(BELT(x)), 3.0405, belt), (lambda x: EAVES, 3.026, eaves)):
            fine = [*trace(SIDE, [(x, height(x)) for x in np.linspace(start, 3.82, 36)], side), *around(plain, [(t, height(4.05)) for t in np.linspace(at(3.84), at(4.12), 16)])]
            fine = [q for q in fine if math.dist(skin.flat(q), skin.flat(last)) > 0.012] + [last]
            pillar = 1 + int(np.argmin(np.abs(plain(fine[1:20])[:, 0] - PILLAR)))
            line, _ = drawn(plain, (pillar,), fine)
            open_(line)
        open_(trace(REAR, [(0.665, 1.190), *((a, 1.191) for a in across)], TAIL))
        open_(trace(SIDE, [(PILLAR, float(BELT(PILLAR)) - 1e-4), (PILLAR, 1.31), (PILLAR, 1.46), (PILLAR, EAVES)], side))
        glass = filleted([(3.150, 1.198, 0.03), (3.895, 1.212, 0.05), (3.872, 1.582, 0.05), (3.150, 1.582, 0.03)], 0.17, True, 30)
        cut("quarter glass", trace(SIDE, glass, side))
        skin.region("backlight", open_(trace(REAR, filleted(BACKLIGHT, 0.17, turn=30), TAIL)))
        for z in (form.GATE_LINE, form.GATE_LINE - GAP):
            open_(trace(REAR, [(0.668, z), (0.42, z), (0.20, z), (0.0, z)], TAIL))
        line = filleted(RECESS, STEP * 2, turn=30)
        for name, by in (("recess", 0.0), ("recess in", 0.014)):
            skin.region(name, open_(trace(REAR, half_inset(line, by), TAIL)))
        skin.press("recess in", pressed(-RECESS_DEEP, BEHIND))

        # The cladding's upper edge, from the bonnet's front edge round the nose to the front door, and
        # behind the rear one to the lamp.
        front = lambda by: [  # noqa: E731
            *trace(FRONT, [(a, float(np.interp(a, *zip(*LID_EDGE))) - by) for a in np.linspace(0, 0.62, 32)], NOSE),
            *trace(CORNER, [(q, float(np.interp(q, *zip(*LID_CORNER))) - by) for q in np.linspace(LID_CORNER[0][0], LID_CORNER[-1][0], 14)[1:]], NOSE),
            *trace(SIDE, [(x, float(form.CLAD_TOP(x)) - by) for x in (*np.linspace(0.36, 0.407, 4), *np.linspace(0.42, 1.2682 - by, 44))], (0.1, 1.5)),
        ]
        fine = front(0.0)
        joint = 32 + int(np.argmin(np.abs(plain(fine[32:44])[:, 1] - LID_SIDE[0][1])))  # (where the bonnet's side begins)
        self.lid_edge, keep = drawn(plain, (joint, 31 + 13 + 4), fine)
        open_(self.lid_edge)
        self.joint, self.wing_at = keep.index(joint), keep.index(31 + 13 + 4)
        low = front(GAP)
        low = [low[k] for k in keep[self.joint + 1 :]]  # (only over the wing the cladding rises from a gap)
        open_([self.lid_edge[self.joint], *low])
        skin.region("gap0", [*self.lid_edge[self.joint :], *low[::-1]])
        rear = lambda by: [  # noqa: E731
            *trace(SIDE, [(x, float(form.CLAD_TOP(x)) - by) for x in np.linspace(3.0275 + by, 3.880, 40)], side),
            *around(plain, [(t, float(form.CLAD_TOP(3.88)) - by) for t in np.linspace(at(3.885), at(4.12), 14)]),
            *trace(REAR, [(form.GATE_HALF, float(form.CLAD_TOP(3.88)) - by)], TAIL),
        ]
        fine = rear(0.0)
        low = rear(GAP)
        self.quarter, keep = drawn(plain, (39,), fine)
        open_(self.quarter)
        low = [low[k] for k in keep if k <= 39]
        corner = keep.index(39)
        open_([*low, self.quarter[corner]])
        skin.region("gap1", [*self.quarter[: corner + 1], *low[:-1][::-1]])
        # The tail lamp: its upper edge is the cladding's, its inner one the tailgate's shut line.
        rim = [*self.quarter[corner:-1], *mixed(plain, TAIL_LAMP)]
        self.tail = cut("tail lamp", rim)
        cut("tail lamp in", [skin.unflat(q) for q in inset([skin.flat(q) for q in rim], 0.0045)])
        skin.press("tail lamp in", lambda points, places, normals: points - normals * TAIL_DEEP)

        # The nose: lamps, grille, intake, the bumper's ends with their fog lamps, the bright panel.
        lamp = filleted(LAMP, 0.13, True, 24)
        self.lamp = cut("lamp", trace(CORNER, lamp, NOSE))
        cut("lamp in", trace(CORNER, inset(lamp, 0.0045), NOSE))
        skin.press("lamp in", pressed(LAMP_DEEP, INWARDS))
        skin.region("frame", open_(trace(FRONT, filleted(FRAME_OUT, STEP * 1.8, turn=30), NOSE)))
        for name, corners, by, deep in (("grille", GRILLE, 0.006, GRILLE_DEEP), ("intake", INTAKE, 0.010, INTAKE_DEEP)):
            line = filleted(corners, STEP * 1.8, turn=30)
            skin.region(name, open_(trace(FRONT, line, NOSE)))
            skin.region(f"{name} in", open_(trace(FRONT, half_inset(line, by), NOSE)))
            skin.press(f"{name} in", pressed(deep, (1, 0, 0)))
        (a1, z1), (a0, z0), low, wide = form.NUB
        beside = lambda z, by: (a0 + (a1 - a0) * (z - z0) / (z1 - z0) - by, z)  # noqa: E731
        for by in (0.0, wide):
            down_ = [beside(z, by) for z in (0.905, 0.85, 0.79, 0.73, low + by)]
            open_(trace(FRONT, [*down_, (0.20, low + by), (0.0, low + by)], NOSE))
        fog = surface.ellipse(FOG[0], FOG[1], FOG[2], FOG[2] * 1.02, n=12)
        cut("fog", trace(CORNER, fog, NOSE))
        cut("fog in", trace(CORNER, surface.ellipse(FOG[0], FOG[1], 0.044, 0.045, n=12), NOSE))
        skin.press("fog in", pressed(FOG_DEEP, (0.85, -0.52, 0)))
        s, high, r, wide = form.POD
        for by in (0.0, wide):
            t0, z0 = at(s) - by, high - by
            line = [(t0, z) for z in (0.303, 0.316, 0.350, 0.42, 0.49, 0.555)]
            line += [(t0 - r + r * math.cos(w), z0 - r + r * math.sin(w)) for w in np.radians((18, 45, 72))]
            line += [(t, z0) for t in FRONT_WAY[-2::-1]]
            open_(around(plain, line))
        d0, foot_, high, end_, wide = form.DEEP
        for by in (0.0, wide):
            open_(around(plain, [*((d0 - by, z) for z in (end_, high, 0.56, foot_ + by)), (0.20, foot_ + by), (0.0, foot_ + by)]))
        open_(around(plain, [(t, 0.640) for t in (at(0.225), *FRONT_WAY[-2::-1])]))
        low, high, side_, wide = form.BAR[1:]
        for by in (0.0, side_):
            open_(trace(FRONT, [(BLADE - by, z) for z in (high, high - wide, 0.395, low + wide, 0.306)], NOSE))
        for z in (high - wide, low + wide):
            open_(trace(FRONT, [(BLADE, z), (BLADE - side_, z), (0.20, z), (0.0, z)], NOSE))

        # The bonnet's side, the wing's seam to the bumper, its foot to the sill.
        self.flank = open_(true([self.lid_edge[self.joint], *trace(TOP, LID_SIDE[1:-1], (0.2, 1.3)), self.scuttle[-2]]))
        skin.region("bonnet", [*self.lid_edge[: self.joint + 1], *self.flank[1:], *self.scuttle[-3::-1]])
        seam = trace(SIDE, curve(FRONT_SEAM, STEP, turn=26), (0.1, 0.9))
        seam[0] = self.lid_edge[self.wing_at]
        self.front_seam = open_(off_arches(seam))
        self.sill_seams = [open_(off_arches(trace(SIDE, line, side))) for line in ([(1.15, 0.476), (1.25, 0.4785), (1.310, 0.480), (1.3595, 0.481)], [(2.7475, 0.4785), (2.83, 0.478), (2.95, 0.4765), (3.05, 0.474)])]
        # The pillar's foot on the wing.
        self.pillar = open_([foot[-1], *trace(SIDE, [(1.210, 1.153), (1.2745, 1.165)], (0.9, 1.6))])

        # The rear bumper, its bright panel; all that is black underneath.
        self.back_seam = open_(off_arches(around(plain, [(at(3.72), BUMPER_SEAM), *((t, BUMPER_SEAM) for t in BACK_WAY)])))
        open_(trace(REAR, [(0.655, z) for z in (0.5245, 0.519, 0.508, 0.490, 0.390, FOOT + 0.002)], TAIL))
        for by in (0.0, form.BLOCK[1]):
            open_(around(plain, [(at(form.BLOCK[0]) + by, z) for z in (0.526, 0.519, 0.508, 0.490, 0.390, 0.360)]))
        self.chin = open_(off_arches(around(plain, [(t, CHIN) for t in (*FRONT_WAY, at(0.33), at(0.42))])))
        self.under = open_(off_arches(trace(SIDE, [(x, UNDER) for x in (1.15, 1.26, 1.36, 1.50, 1.80, 2.08, PARTING, 2.60, 2.80, 2.92, 3.05)], side)))
        self.foot = open_(off_arches(around(plain, [(at(3.72), 0.308), (at(3.86), 0.321), (at(3.95), 0.334), (at(4.03), 0.344), *((t, FOOT) for t in BACK_WAY[3:])])))
        self.ends = (self.chin[-1], self.foot[0])

        names = ("lamp", "tail lamp", "grille", "intake", "fog", "recess", "window", "rear window", "cowl", "screen", "quarter glass", "backlight", *ARCHES)
        for k, line in enumerate(rings):
            for part in self.off(line, (*names[:-2], "doors out")):
                open_(part)
            skin.region(f"ring{k // len(RINGS)}", line)
        names += ("ring0", "ring1")
        edges = [around(plain, [(t, z) for t in FRONT_WAY[:-1]]) for z in (0.365, 0.592)]
        edges += [around(plain, [(t, z) for t in BACK_WAY[1:]]) for z in (0.390, 0.490, 0.508, 0.519, 0.5245)]
        edges += [around(plain, [(t, z) for t in BACK_WAY[1:]]) for z in (0.565, 0.610, 0.670)]
        edges += [around(plain, [(at(x), z) for x in (0.30, 0.36, 0.43, 0.50)]) for z in (0.690, 0.760, 0.840)]
        edges += [around(plain, [(t, z) for t in FRONT_WAY[2:]]) for z in (0.658,)]
        edges.append(trace(SIDE, [(3.80, 0.73), (3.87, 0.73)], side))
        edges.append(trace(SIDE, [(x, 0.335) for x in (1.34, 1.50, 1.80, 2.08, PARTING, 2.60, 2.80)], side))
        edges.append(trace(SIDE, [(x, form.SILL[1]) for x in (1.36, 1.50, 1.80, 2.08, PARTING, 2.60, 2.78)], side))
        for z in FLANK:
            edges.append(trace(SIDE, [(x, z) for x in (0.55, 0.75, 0.95, 1.12, 1.24)], (0.4, 1.5)) if z in FLANK[2:] else [])
            edges.append(trace(SIDE, [(x, z) for x in (1.30, 1.45, 1.70, 1.95, 2.17, PARTING, 2.60, 2.80, 2.98)], side))
            edges.append(trace(SIDE, [(x, z) for x in (3.06, 3.20, 3.38, 3.56, 3.74, 3.86)], side) if z in FLANK[2:] else [])
        for line in edges:
            if line:
                for part in self.off(line, names):
                    open_(part)
        for along, between_, shares in BENDS:
            for line in self.bend(plain, along, between_, shares):
                for part in self.off(line, names):
                    open_(part)
        for off in FOLDS:
            for part in self.off(trace(TOP, [(x, float(form.RIDGE(x)) + off) for x in FOLD_AT], (0.0, 1.1)), names):
                open_(true(part))
        # (Rows across it, so that its triangles lie alike.)
        for x in FOLD_AT:
            fold = float(form.RIDGE(x))
            for part in self.off(trace(TOP, [(x, a) for a in (0.0, fold / 2, *(fold + off for off in FOLDS), 0.60, 0.68)], (0.0, 1.1)), names):
                open_(part)
        for x0 in (1.10, 1.26):
            open_(trace(TOP, [(x0 + float(form.BOW(x0)) * a * a, a) for a in (0.0, 0.2, 0.4, 0.55, 0.635)], (0.9, 1.6)))
        open_(trace(REAR, [(a, 1.39) for a in (0.0, 0.2, 0.4, 0.52)], TAIL))
        edges = [trace(REAR, [(a, z) for a in (0.0, 0.2, 0.42, 0.57, 0.64)], TAIL) for z in (1.09, 0.985, 0.932)]
        for line in edges:
            open_(line)
        for name in ("intake in", "fog in", "lamp in", "tail lamp in", "grille in"):
            skin.plain(name)

    def kinds(self, middles):
        """(piece, tone, inside) of the triangles whose middles (flat) these are."""
        base = self.plain(np.array([self.skin.unflat(c) for c in middles]))
        x, a, z = base.T
        t = form.outside(x, a)[1]
        facts = zip(middles, base, t, form.cladding(x, a, z))
        return [self.kind(*fact) for fact in facts]

    def kind(self, c, p, t, into):
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if WALL < x < 4.2 else "Inside"
        if within("arch0") or within("arch1"):
            return None
        # (Nobody sees the inside of the lamps' and openings' floors.)
        if within("lamp") or within("tail lamp"):
            return "Shell", "Dark", None
        if within("doors out"):
            piece = "Door.R" if x < PARTING else "RearDoor.R"
            if not within("doors"):
                return ("Shell" if z > 1.0 and x > 1.3 or z < 0.48 or x > PARTING else "Fender.R"), "Dark", cabin
            for name in ("window", "rear window"):
                if within(name):
                    beside = x - car.lerp(SAIL[0][0], SAIL[1][0], (z - SAIL[0][1]) / (SAIL[1][1] - SAIL[0][1]))
                    see = within(name + " in") and (name != "window" or beside > 0)
                    return piece, "Glass" if see else "Dark", None  # (its black edge is on the glass)
            return piece, "Paint", "Trim"
        if within("screen"):
            return "Shell", *(("Glass", None) if within("screen in") else ("Dark", "Trim" if x < 1.10 else None))
        if within("cowl"):
            return "Shell", "Dark", "Trim"  # (over the engine room's wall)
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("hatch"):
            if z > 1.191:
                return ("Hatch", "Glass", None) if within("backlight") else ("Hatch", "Dark", "Trim")
            return "Hatch", "Paint" if z > form.GATE_LINE else "Dark" if z > form.GATE_LINE - GAP else CLAD, "Trim"
        if x > 3.6 and z < BUMPER_SEAM:
            blade = a < 0.655 and FOOT < z < 0.5245 and x > 4.1
            foot = z < np.interp(x, (3.72, 3.86, 3.95, 4.03, 4.09), (0.308, 0.321, 0.334, 0.344, FOOT))
            return "RearBumper", "Dark" if foot else "Metal" if blade else CLAD, None
        if x < 0.6 and self.ahead(x, z):
            if within("grille in") or within("intake in") or within("fog in") or (x < 0.45 and z < CHIN):
                return "FrontBumper", "Dark", None
            if within("grille") or within("frame"):
                return "FrontBumper", "Metal", None
            if a < BLADE and z < 0.484 and not within("intake"):
                return "FrontBumper", "Metal", None
            if within("gap0"):
                return "Fender.R", "Dark", cabin
            if z > 0.90 and a > 0.60 and into < GAP / 2:
                return "Fender.R", "Paint", cabin
            return "FrontBumper", CLAD, None
        if 0.4 < x < 1.32 and (z > 0.479 or x < AXLES[0]) and self.wing(x, a, z):
            return "Fender.R", "Dark" if within("gap0") else "Paint" if into < GAP / 2 else CLAD, cabin
        if x > 3.0 and z > 1.02:
            if z > EAVES:
                return "Shell", "Dark" if within("rail") else CLAD if a > np.interp(x, *zip(*GUTTER)) else "Paint", "Headliner" if a < np.interp(x, *zip(*GUTTER)) else "Trim"
            if z > (float(BELT(x)) if x < 4.0 else 1.191):
                if x < PILLAR:
                    return "Shell", CLAD, "Trim"
                return ("Shell", "Glass", None) if within("quarter glass") else ("Shell", "Dark", "Trim")
        if z > 1.13 and x > 1.1 and (x < 3.0 or z > EAVES):
            return "Shell", "Dark" if within("rail") else CLAD if a > np.interp(x, *zip(*GUTTER)) else "Paint", "Headliner" if a < np.interp(x, *zip(*GUTTER)) and x > 1.5 else "Trim"
        if z < UNDER:
            return "Shell", "Dark", None
        if z < 0.42 and 1.2 < x < 3.0:
            cabin = None  # (the sills: closed underneath)
        return "Shell", "Dark" if within("gap1") or form.GATE_HALF < a < form.GATE_HALF + GAP and x > 3.95 and z < 1.02 else "Paint" if into < GAP / 2 else CLAD, cabin

    @staticmethod
    def ahead(x, z):
        """Whether a place is ahead of the wing's seam."""
        line = FRONT_SEAM[::-1]
        return x < np.interp(z, [q[1] for q in line], [q[0] for q in line])

    @staticmethod
    def wing(x, a, z):
        """Whether it is under the pillar's foot."""
        return z < np.interp(x, (1.150, 1.210, 1.2745), (1.139, 1.153, 1.165)) or x < 1.14


# Tight bends: along which columns or rows; between which rows "u" or columns "v"; at which shares
# of the turn a line of corners lies.
BENDS = (
    (tuple(range(40, 65, 2)), ("v", (3.0, 5.4)), (0.18, 0.5, 0.82)),
    ((0, 1, 2, 3, 4, 4.6), ("u", (60.0, 66.0)), (0.15, 0.5, 0.85)),  # the roof's rear edge
    ((0, 1, 2, 3, 4), ("u", (20.0, 27.0)), (0.35, 0.8)),  # the bonnet's front one
)
# Rows of corners along the bonnet's folds: at these x, so far beside the fold.
FOLD_AT = (0.19, 0.31, 0.45, 0.60, 0.75, 0.88)
FOLDS = (-0.026, 0.001, 0.034)


def rough(uv):
    """How far apart the corners lie."""
    u, v = uv
    if v < 3.2 and 38 < u < 66:
        return 2.2
    return 1.0


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    skin.rough = rough
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = made.kinds([tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)) for t in tris])
    # (The openings' and the sheet's edges stay where they are.)
    base = sheet.plain(skin.uv)
    hold = [i for i, (x, _, z) in enumerate(base) if min(abs(math.hypot(x - AXLES[k], z - HUB) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    kept = [(t, kind) for t, kind in zip(tris, kinds) if kind and where[list(t), 1].max() > 0]  # (not what lies all on the middle)
    kept, kinds = zip(*kept)
    carving.lay_skin(pieces, P, flat, where, kept, kinds, INNER)
    openings = [((AXLES[k], HUB), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    # (The front arch's lip goes with what it is the edge of: the bumper, the sill, the wing.)
    seam = lambda z: np.interp(z, [q[1] for q in FRONT_SEAM[::-1]], [q[0] for q in FRONT_SEAM[::-1]])  # noqa: E731
    lip = lambda p, q: pieces.mesh("FrontBumper" if max(p[0], q[0]) < AXLES[0] and max(p[2], q[2]) < 0.67 and min(p[0], q[0]) < seam(0.62) else "Shell" if min(p[0], q[0]) > AXLES[0] and max(p[2], q[2]) < 0.49 else "Fender.R")  # noqa: E731
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [lip, pieces.mesh("Shell")], keep=True, liner=(WELL, 0.004), lined=False)
    # The bumpers' backs, coarse: nobody sees them but where a piece is missing. (The bumpers are unpainted
    # plastic: what paint they carry is on the edge they hang by, seen with the bonnet or the tailgate off.)
    for piece, by, ways, heights in (("FrontBumper", (0.095,) * 4, (0.0, 0.40, 0.66, at(0.262), at(0.36)), (0.32, 0.64, 0.86, 0.90)), ("RearBumper", (0.035, 0.105, 0.030), (at(3.86), at(4.04), form.END - 0.78, form.END - 0.55, form.END), (0.287, 0.500, 0.555))):
        grid_ = np.array([[sheet.plain(p := around(sheet.plain, [(t, z)]))[0] - sheet.plain.normal(p)[0] * back for z, back in zip(heights, by)] for t in ways])
        for i in range(len(ways) - 1):
            for j in range(len(heights) - 1):
                quad = [P(*q) for q in (grid_[i, j], grid_[i + 1, j], grid_[i + 1, j + 1], grid_[i, j + 1])]
                away = P(*(grid_[i, j] - sheet.plain.normal(around(sheet.plain, [(ways[i], heights[j])]))[0]))
                if car.normal(quad).dot(Vector(away) - Vector(P(*grid_[i, j]))) < 0:
                    quad.reverse()
                lining = "Trim" if piece == "RearBumper" else "Inside"
                pieces.mesh(piece).face(quad, *(("Paint", "Inside") if j == len(heights) - 2 else (lining,)))
    walls(pieces, sheet)
    return made


# The pieces whose insides are laid with fewer corners than their outsides: piece and tone, how far
# off the skin.
INNER = {("Bonnet", "Inside"): 0.014, ("Door.R", "Trim"): 0.018, ("RearDoor.R", "Trim"): 0.018, ("Fender.R", "Inside"): 0.020, ("Fender.R", "Trim"): 0.016, ("Hatch", "Trim"): 0.016, ("Shell", "Inside"): 0.016, ("Shell", "Trim"): 0.015, ("Shell", "Headliner"): 0.015}


def walls(pieces, sheet):
    """The engine room's rear wall, over it a shelf up to the windscreen's foot."""
    shell = lambda points, way, front, back=None: pieces.face("Shell", [P(*p) for p in points], way, front, back)  # noqa: E731
    top = [(0.0, 1.085), (0.10, 1.085), (0.20, 1.085), (0.31, 1.080), (0.42, 1.075), (0.58, 1.060), (0.838, 1.000)]
    well, inner = HUB + WELL + 0.006, 0.499
    shell([(WALL, 0, 0.202), (WALL, 0.435, 0.202), (WALL, inner, 0.300), (WALL, inner, well), (WALL, 0.900, well), (WALL, 0.900, 0.80), (WALL, 0.872, 0.90), (WALL, 0.838, 1.000), *((WALL, a, z) for a, z in top[-2::-1])], (0, 1, 0), "Inside", "Trim")
    foot = [(x, a, z - 0.005) for x, a, z in sheet(sheet.plain.trace(TOP, [(0.956, 0.0), (0.960, 0.10), (0.968, 0.20), (0.983, 0.31), (1.006, 0.42), (1.052, 0.58), (1.122, 0.735)], (0.7, 1.6)))]
    back = [(WALL, a, z) for a, z in top]
    for p, q, r, s in zip(foot, foot[1:], back[1:], back):
        shell([p, q, r, s], (0, 1, 1), "Inside", "Trim")
    # What the cabin has before the wells: the front ones' rears in the footwells, boxes over the rear ones.
    end = AXLES[0] + WELL + 0.008
    shell([(WALL, inner, 0.21), (end, inner, 0.21), (end, inner, well), (WALL, inner, well)], (-1, 0, 0), "Carpet")
    shell([(WALL, inner, well), (end, inner, well), (end, 0.850, well), (WALL, 0.850, well)], (0, 0, 1), "Carpet")
    shell([(end, inner, 0.21), (end, 0.850, 0.30), (end, 0.850, well), (end, inner, well)], (0, -1, 0), "Carpet")
    first, last, wall, sides = AXLES[1] - WELL - 0.008, AXLES[1] + WELL + 0.008, TRACK[1] / 2 - TIRE_WIDTH[1] / 2 - WELL_CLEARANCE[1] - 0.008, 0.862
    over = HUB + ARCH_R[1] + 0.010  # (over the opening, not only the narrower well: that has no inside)
    shell([(first, wall, 0.21), (last, wall, 0.21), (last, wall, over), (first, wall, over)], (-1, 0, 0), "Trim")
    shell([(first, wall, over), (last, wall, over), (last, sides, over), (AXLES[1], 0.900, over), (first, sides, over)], (0, 0, 1), "Trim")
    shell([(first, wall, 0.21), (first, sides, 0.30), (first, sides, over), (first, wall, over)], (0, 1, 0), "Trim")
    shell([(last, wall, 0.30), (last, sides, 0.36), (last, sides, over), (last, wall, over)], (0, -1, 0), "Trim")
    corner = AXLES[1] + 0.66  # (the bumper's corner: with it off one sees into the boot)
    shell([(last, wall, 0.27), (corner, wall, 0.29), (corner, wall, 0.62), (last, wall, 0.62)], (-1, 0, 0), "Trim", "Trim")
    shell([(last, wall, 0.62), (corner, wall, 0.62), (corner, 0.812, 0.62), (last, sides, 0.62)], (0, 0, 1), "Trim", "Trim")


# --- Details -----------------------------------------------------------------------------------


def close(line, by=4):
    """A line's places with more of them between, where it runs over a lip."""
    return [tuple(car.lerp(p[k], q[k], i / by) for k in (0, 1)) for p, q in zip(line, line[1:]) for i in range(by)] + [tuple(line[-1])]


def seams(w):
    b, trace = w.made, w.plain.trace
    w.seam("Bonnet", b.lid_edge[: b.joint + 1], 0.009, 0.0035)
    w.seam("Bonnet", b.flank)
    w.seam("Door.R", b.parting, 0.006)
    w.seam("Fender.R", close(b.front_seam), 0.005)
    for line in b.sill_seams:
        w.seam("Shell", close(line), 0.005)
    w.seam("RearBumper", close(b.back_seam[:3]), 0.007)
    w.seam("RearBumper", b.back_seam[2:], 0.007)
    edge = [q for q in b.hatch if w.plain([q])[0][2] < 1.20]
    for line in b.off(edge, ("tail lamp",)):
        w.seam("Hatch", line, 0.006)
    # (Beside the glass it shows as a paler line in the black.)
    w.seam("Hatch", [q for q in b.hatch if w.plain([q])[0][2] > 1.18 and w.plain([q])[0][1] > 0.60], 0.007, tone="Trim")
    # The fuel flap, on the left.
    outline = surface.ellipse(3.722, 0.864, 0.080, 0.080, 0, 9)
    rings = []
    for line in (outline, inset(outline, 0.005)):
        places = trace(SIDE, line, (3.5, 4.0))
        rings.append([P(x, -a, z) for x, a, z in w.sheet(places) + w.sheet.normal(places) * 0.0025])
    for i in range(len(outline)):
        j = (i + 1) % len(outline)
        face = [Vector(q) for q in (rings[0][i], rings[1][i], rings[1][j], rings[0][j])]
        w.pieces.whole("Shell").face(face if car.normal(face).x < 0 else face[::-1], "Dark")


def head_lamps(w):
    """In each housing of bright metal the lamp's big round bowl, outside it the amber indicator."""
    mesh = w.pieces.mesh("Shell")
    out = np.array((-0.72, 0.68, 0.05))
    on = lambda outline, back: w.at(CORNER, outline, NOSE, INWARDS, back)  # noqa: E731
    edge = inset(filleted(LAMP, 0.13, True, 24), 0.0055)
    first, last = min(q[0] for q in edge) + 0.001, max(q[0] for q in edge) - 0.001
    # The housing's bright floor, rising to a rim under the glass.
    rows = []
    for r in (first, first + 0.018, 0.500, 0.590, AMBER, AMBER + 0.012):
        low, high = span(edge, r)
        rows.append([on([(r, car.lerp(low, high, t))], back)[0] for t, back in ((0.0, 0.006), (0.07, 0.044), (0.93, 0.044), (1.0, 0.006))])
    rows[0] = [p - np.array(INWARDS) * 0.036 if i in (1, 2) else p for i, p in enumerate(rows[0])]
    for p, q in zip(rows, rows[1:]):
        for i in range(3):
            w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], "Metal", out)
    middle = on([(0.512, 0.7925)], 0.036)[0]
    w.bowl(mesh, middle, out, (0.68, 0.72, 0.0), ((0.097, -0.004, "Metal"), (0.095, 0.020, "Metal"), (0.066, 0.010, "HeadLamp"), (0.040, 0.004, "Metal"), (0.029, 0.011, "Metal")), 12, "HeadLamp")
    # The indicator: its lens behind the clear glass, a bright edge towards the lamp.
    columns = (AMBER + 0.012, 0.672, 0.716, 0.748, last)
    rows = []
    for r in columns:
        low, high = span(edge, r)
        rows.append(on([(r, car.lerp(low, high, t)) for t in (0.0, 0.08, 0.92, 1.0)], 0.007))
    for p, q in zip(rows, rows[1:]):
        for i in range(3):
            w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], "Indicator" if i == 1 else "Metal", out)
    low, high = span(edge, columns[0])
    w.face(mesh, [*on([(columns[0], low), (columns[0], high)], 0.007), *on([(columns[0], high), (columns[0], low)], 0.044)], "Metal", (-1, -1, 0))


AMBER = 0.612  # where the head lamp's bright part ends, seen from the corner


def tail_lamps(w):
    """Red lamps round the corners: in their upper part, behind clear glass, the reversing lamp and
    the amber indicator; below it the round tail and brake lamp, inside it the fog lamp."""
    mesh = w.pieces.mesh("Shell")

    def turned(places):
        """Places as (how far round from the middle behind, height)."""
        x, a, z = w.plain(places).T
        return list(zip((form.END - form.outside(x, a)[1]).tolist(), z.tolist()))

    edge = inset(turned(w.made.tail), 0.0060)
    gate = sorted(turned(w.made.hatch), key=lambda q: q[1])
    first = lambda up: float(np.interp(up, [q[1] for q in gate], [q[0] for q in gate])) + GAP + 0.0065  # noqa: E731
    last = max(q[0] for q in edge) - 0.0012

    def on(v, up, back):
        places = around(w.plain, [(form.END - v, up)])
        return (w.plain(places) - w.plain.normal(places) * back)[0], w.plain.normal(places)[0]

    # (Across: the shares of the width; down: heights of the clear part's top and foot.)
    red = "TailLight"
    columns = (0.0, 0.04, 0.34, 0.39, 0.74, 0.80, 0.93, 1.0)
    upper = (red, "ReverseLamp", "TailLamp", "Indicator", red, red, red)
    rows = []
    for share in columns:
        low, high = span(edge, max(car.lerp(first(0.86), last, share), max(first(0.75), first(1.0)) + 0.002))
        high = span(edge, car.lerp(first(0.86), last, min(max(share, 0.2), 0.95)))[1]  # (its inner side leans)
        line = [on(car.lerp(first(up), last, share), up, back) for up, back in ((high - 0.003, 0.004), (min(0.998, high - 0.007), 0.003), (0.914, 0.004), (0.900, 0.004), (max(low + 0.010, 0.752), 0.005), (low, 0.008))]
        rows.append(line)
    for (p, q), tone in zip(zip(rows, rows[1:]), upper):
        for i, mine in enumerate((red, tone, "TailLamp", "TailBrake", red)):
            w.face(mesh, [p[i][0], q[i][0], q[i + 1][0], p[i + 1][0]], mine, p[i][1])
    for share, up, r, tone in ((0.60, 0.818, 0.065, "TailBrake"), (0.20, 0.825, 0.037, "RearFog")):
        p, n = on(car.lerp(first(up), last, share), up, 0.005)
        w.bowl(mesh, p, n, np.cross(n, (0, 0, 1.0)), ((r, -0.004, "TailLamp"), (r * 0.94, 0.003, "TailLamp"), (r * 0.80, 0.001, tone), (r * 0.40, 0.001, "TailLamp")), 12 if r > 0.05 else 9, tone)


def lamp_carriers(w):
    """What holds a head lamp with the panels off: a plate behind it and a leg to the frame rail; behind
    the tail lamp a lining (seen from the boot)."""
    shell = w.pieces.mesh("Shell")
    line = [(0.396, 0.690), (0.396, 0.886), (0.772, 0.886), (0.772, 0.780), (0.700, 0.690)]
    middle, away = np.array(INWARDS), np.array((0.024, 0.0, 0.0))
    front = [w.plain(w.plain.trace(CORNER, [q], NOSE))[0] + middle * (LAMP_DEEP + 0.008) for q in line]
    back = [q + away for q in front]
    w.face(shell, front, "Trim", AHEAD)
    w.face(shell, back, "Trim", BEHIND)
    centre = np.mean(front, axis=0)
    for i in range(len(line)):
        j = (i + 1) % len(line)
        w.face(shell, [front[i], front[j], back[j], back[i]], "Trim", (front[i] + front[j]) / 2 - centre)
    x = float(front[0][0]) + 0.026
    car.solid(shell, [section(x, a, 0.440, [(0.024, 0), (0, 0), (0, 0.330), (0.024, 0.330)]) for a in (0.402, 0.440)], "Trim")
    ends = [around(w.plain, [(form.END - v, z)])[0] for z in (0.700, 1.035) for v in (0.655, 0.84, form.END - at(3.865))]
    out = [around(w.plain, [(form.END - v, z)])[0] for z in (0.700, 1.050) for v in (0.655, 0.84, form.END - at(3.825))]
    p = [w.plain([q])[0] - w.plain.normal([q])[0] * (TAIL_DEEP + 0.012) for q in ends]
    q = [w.plain([o])[0] - w.plain.normal([o])[0] * 0.003 for o in out]
    for i in range(2):
        w.face(shell, [p[i], p[i + 1], p[i + 4], p[i + 3]], "Trim", (-1, -1, 0))
        w.face(shell, [p[i + 3], p[i + 4], q[i + 4], q[i + 3]], "Trim", (-1, -1, 1))
    w.face(shell, [p[2], p[5], q[5], q[2]], "Trim", (-1, -1, 0))


def whole_of(w, piece, half):
    """A detail that isn't mirrored: a mesh's faces put on a whole piece."""
    whole = w.pieces.whole(piece)
    for face, tone in zip(half.faces, half.tones):
        whole.face([half.verts[i] for i in face], tone)


def wiper(w, piece, view, line, near, wide=0.021, stand=0.012):
    """A wiper lying on a glass along a line drawn in `view`, on both halves of the car."""
    k = 1 if view is TOP else 0  # (which coordinate runs across)
    points = []
    for q in line:
        side = -1 if q[k] < 0 else 1
        mine = [(q[0], abs(q[1])) if k else (abs(q[0]), q[1])]
        mine.append((mine[0][0] + wide, mine[0][1]) if k else (mine[0][0], mine[0][1] + wide))
        places = w.plain.trace(view, mine, near)
        points.append((w.plain(places) + w.plain.normal(places) * stand) * (1, side, 1))
    half = car.Mesh()
    for p, q in zip(points, points[1:]):
        w.face(half, [p[0], q[0], q[1], p[1]], "Dark", (0, 0, 1) if k else BEHIND)
    whole_of(w, piece, half)


def front_details(w):
    mesh = w.pieces.mesh("FrontBumper")
    on = lambda line, back: w.at(FRONT, line, NOSE, BEHIND, back)  # noqa: E731
    # The grille's wire mesh.
    line = half_inset(filleted(GRILLE, 0.2, turn=45), 0.011)
    z0, z1 = min(q[1] for q in line), max(q[1] for q in line)
    inner = lambda z: max(p[0] + (q[0] - p[0]) * (z - p[1]) / (q[1] - p[1]) for p, q in zip(line, line[1:]) if (p[1] - z) * (q[1] - z) <= 0 and p[1] != q[1])  # noqa: E731
    step, half = 0.056, 0.0028
    for way in (-1, 1):
        for i in range(-4, 13):
            at_ = lambda z, a0=i * step + (step / 2 if way > 0 else 0): a0 + way * (z - z0) * 0.9  # noqa: B023, E731
            zs = [z for z in np.linspace(z0 + 0.001, z1 - 0.001, 41) if 0 <= at_(z) <= inner(z)]
            if len(zs) > 6:
                quad = [(at_(z) + d, z) for z, d in ((zs[0], -half), (zs[0], half), (zs[-1], half), (zs[-1], -half))]
                w.face(mesh, on([(max(a, 0.0), z) for a, z in quad], 0.026), "Trim", AHEAD)
    # Before the radiator in the intake: its frame's uprights and ribs, one bar across.
    for a in (0.064, 0.192, 0.320):
        w.face(mesh, on([(a - 0.006, 0.503), (a + 0.006, 0.503), (a + 0.006, 0.605), (a - 0.006, 0.605)], 0.040), "Trim", AHEAD)
    for z in (0.515, 0.533, 0.573, 0.592):
        w.face(mesh, on([(0.0, z - 0.0035), (0.372, z - 0.0035), (0.372, z + 0.0035), (0.0, z + 0.0035)], 0.046), "Trim", AHEAD)
    rows = [on([(a, 0.549 + dz) for a in (0.0, 0.20, 0.388)], back) for dz, back in ((-0.007, 0.022), (0.0, 0.008), (0.007, 0.022))]
    for p, q in zip(rows, rows[1:]):
        for i in (0, 1):
            w.face(mesh, [p[i], p[i + 1], q[i + 1], q[i]], CLAD, AHEAD)
    # The fog lamps deep in their round wells.
    spot = w.at(CORNER, [(FOG[0], FOG[1])], NOSE, (0.85, -0.52, 0), 0.040)[0]
    w.bowl(mesh, spot, (-0.96, 0.28, 0), (0.28, 0.96, 0), ((0.043, -0.004, "Trim"), (0.041, 0.014, "Metal"), (0.036, 0.010, "Metal")), 9, "FogLamp")
    # The number plate, blank, on the bright panel; the side lamps on the wings; the wipers.
    surface.plate(w.plain, P, mesh, FRONT, 0.340, 0.450, 0.260, 0.041, NOSE)
    w.lay(mesh, FRONT, [(0.0, 0.333), (0.267, 0.333), (0.267, 0.457), (0.0, 0.457)], "Dark", 0.0035, NOSE)
    flank = [(0.458, 0.921), (0.560, 0.921), (0.560, 0.900), (0.488, 0.848), (0.458, 0.848)]
    w.lay("Fender.R", SIDE, flank, "Dark", 0.0020, (0.1, 1.0))
    w.lay("Fender.R", SIDE, inset(flank, 0.0045), "Indicator", 0.0045, (0.1, 1.0))
    for line in (((1.075, -0.625), (1.018, -0.40), (0.996, -0.18), (0.990, 0.02)), ((0.992, 0.05), (1.012, 0.30), (1.060, 0.55))):
        wiper(w, "Shell", TOP, line, (0.7, 1.8))


def cover(w, piece, view, across, high, near, r=0.026):
    """A round flap's outline on the right bumper only."""
    half = car.Mesh()
    rings = []
    for line in (surface.ellipse(across, high, r, r, 0, 8), surface.ellipse(across, high, r - 0.004, r - 0.004, 0, 8)):
        places = w.plain.trace(view, line, near)
        rings.append(w.sheet(places) + w.plain.normal(places) * 0.0025)
    way = w.plain.normal(w.plain.trace(view, [(across, high)], near))[0]
    for i in range(8):
        j = (i + 1) % 8
        w.face(half, [rings[0][i], rings[1][i], rings[1][j], rings[0][j]], "Dark", way)
    whole_of(w, piece, half)


def rear_details(w):
    # The plate in its hollow, blank; the third brake lamp in the glass's black upper edge; the
    # handle's notch in the edge under the paint, right of the middle; the wiper.
    surface.plate(w.plain, P, w.pieces.mesh("Hatch"), REAR, 0.636, 0.746, 0.260, -0.004, TAIL)
    w.lay("Hatch", REAR, [(0.0, 1.577), (0.140, 1.577), (0.140, 1.595), (0.0, 1.595)], "BrakeLamp", 0.0030, TAIL)
    half = car.Mesh()
    top = form.GATE_LINE + 0.001
    w.lay(half, REAR, [(0.262, top), (0.452, top), (0.446, top - 0.018), (0.424, top - 0.034), (0.290, top - 0.034), (0.268, top - 0.018)], "Dark", 0.0030, TAIL)
    whole_of(w, "Hatch", half)
    w.lay("Hatch", REAR, [(0.0, 1.203), (0.030, 1.203), (0.030, 1.226), (0.018, 1.238), (0.0, 1.238)], "Dark", 0.010, TAIL)
    wiper(w, "Hatch", REAR, ((0.035, 1.224), (-0.02, 1.226), (-0.20, 1.232), (-0.40, 1.222)), TAIL)
    # The towing eyes' covers, right of the middle.
    cover(w, "RearBumper", REAR, 0.560, 0.440, TAIL)
    cover(w, "FrontBumper", CORNER, 0.640, 0.390, NOSE)
    # The aerial on the roof.
    x, a = 3.76, -0.462
    z = float(w.sheet(w.plain.trace(TOP, [(x, -a)], (3.5, 4.1)))[0][2])
    rings = []
    for back, high, r in ((-0.045, -0.004, 0.022), (0.0, 0.022, 0.014), (0.022, 0.034, 0.0055), (0.150, 0.190, 0.0035)):
        rings.append([P(x + back + r * dx, a + r * 0.7 * da, z + high) for dx, da in ((-1, 0), (0.5, 0.87), (0.5, -0.87))])
    car.solid(w.pieces.whole("Shell"), rings, "Dark")


def slab(w, piece, view, outline, stand, tone, near, side=None):
    """A low raised plate on the skin: an outline drawn in `view`, its top `stand` high."""
    sheet = w.plain
    places = sheet.trace(view, outline, near)
    p, n = w.sheet(places), sheet.normal(places)
    mesh = w.pieces.mesh(piece)
    w.lay(mesh, view, inset(outline, min(stand, 0.004)), tone, stand, near)
    inner = sheet.trace(view, inset(outline, min(stand, 0.004)), near)
    q = w.sheet(inner) + sheet.normal(inner) * stand
    middle = p.mean(axis=0)
    for i in range(len(p)):
        j = (i + 1) % len(p)
        w.face(mesh, [p[i], p[j], q[j], q[i]], side or tone, (p[i] + p[j]) / 2 - middle)


def side_details(w):
    # The handles: one black oval over the doors' parting; in the front door's a hollow with its pull.
    near = (1.8, 2.8)
    r, z0, z1, gap = 0.050, 0.925, 1.058, 0.0003
    front = [(PARTING - gap, z0), (PARTING - gap, z1), (2.180, z1), (2.180 - r * 0.75, z1 - r * 0.45), (2.130, z1 - r), (2.130, z0 + r), (2.180 - r * 0.75, z0 + r * 0.45), (2.180, z0)]
    rear = [(PARTING + gap, z1), (PARTING + gap, z0), (2.410, z0), (2.410 + r * 0.75, z0 + r * 0.45), (2.458, z0 + r), (2.458, z1 - r), (2.410 + r * 0.75, z1 - r * 0.45), (2.410, z1)]
    slab(w, "Door.R", SIDE, front, 0.005, "Trim", near)
    slab(w, "RearDoor.R", SIDE, rear, 0.005, "Trim", near)
    w.lay("Door.R", SIDE, car.rounded(2.148, 2.262, z0 + 0.016, z1 - 0.016, (0.045,) * 4, 3), "Dark", 0.0065, near)
    rings = []
    for x, out, half in ((2.140, 0.004, 0.010), (2.165, 0.026, 0.017), (2.250, 0.032, 0.020), (2.335, 0.027, 0.020), (2.360, 0.004, 0.015)):
        a = float(w.sheet(w.plain.trace(SIDE, [(x, 0.992)], near))[0][1])
        rings.append([P(x, a + o, 0.992 + dz) for o, dz in ((out - 0.014, half * 0.8), (out - 0.002, half), (out + 0.003, 0), (out - 0.002, -half), (out - 0.014, -half * 0.8))])
    car.solid(w.pieces.mesh("Door.R"), rings, "Trim")
    # The belt's box on the pillar behind the doors, with its black corner on the glass.
    slab(w, "Shell", SIDE, [(3.050, 1.190), (3.118, 1.190), (3.118, 1.320), (3.050, 1.320)], 0.022, "Dark", near=(2.8, 3.4))
    # The pressed ribs along the roof.
    for a0, a1 in ((0.080, 0.166), (0.350, 0.436)):
        mesh = w.pieces.mesh("Shell")
        rows = []
        for x, high in ((1.600, 0.0), (1.640, 0.007), (1.80, 0.007), (2.05, 0.007), (2.40, 0.007), (2.955, 0.007), (2.995, 0.0)):
            line = [(x + (0.09 * (a0 + a1) ** 2 / 4 if x < 1.7 else 0), a) for a in (a0, a0 + 0.012, a1 - 0.012, a1)]
            p = w.sheet(w.plain.trace(TOP, line, (1.2, 3.4)))
            p[1:3, 2] += max(high, 0.0006)
            p[(0, 3), 2] -= 0.002 if high else -0.0005
            rows.append(p)
        for p, q in zip(rows, rows[1:]):
            for i in range(3):
                w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], "Paint", (0, 0, 1))


# The driver's eye (the chassis' `eye`, by its place behind the front wheels): x, a, z; the driver
# sits on the left.
EYE = Vector((1.974, -0.40, 1.42))
CONVEX = (25, 50)
DOOR_GLASS = (0.090, 0.066)
MIRROR_AT = (1.470, 0.950, 1.212)


def mirrors(w):
    pod = ((0.108, 0.55, 0.60), (0.098, 0.90, 0.92), (0.050, 1.06, 1.07), (0.000, 1.09, 1.10))
    foot = ((1.462, 0.770, 1.196, 0.050, 0.034), (1.452, 0.815, 1.200, 0.044, 0.028), (1.440, 0.885, 1.206, 0.040, 0.026))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.379, 0.905), pod, foot, 4.5, "Trim", 12)
    up = lambda x: float(w.plain(w.plain.trace(TOP, [(x, 0.0)], (1.0, 3.0)))[0][2])  # noqa: E731
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.64, Vector((4.06, 0.0, 1.36)), (0.110, 0.030), (0.012, 0.01, 0.01))


# --- The parts a stock car hasn't ------------------------------------------------------------


def roof_spoiler(w):
    """The dealer's spoiler: the roof carried on over the tailgate's glass."""
    rings = []
    for a, out, foot in ((0.0, 0.150, 0.024), (0.32, 0.147, 0.025), (0.50, 0.140, 0.030), (0.548, 0.120, 0.034)):
        near = lambda x: float(form.roof(x, a))  # noqa: B023, E731
        x0 = 3.915 - 0.06 * a * a
        edge = float(form.back(a, 1.63))
        z = near(x0) + 0.004
        rings.append([P(*q) for q in ((x0, a, z - 0.006), (edge - 0.02, a, z - 0.010), (edge + out - 0.012, a, z - 0.024), (edge + out, a, z - 0.032), (edge + out - 0.012, a, z - 0.044), (edge + 0.012, a, z - 0.040 - foot), (edge - 0.020, a, z - 0.040 - foot))])
    across_car(w.pieces.whole("RearSpoiler"), rings, "Paint")


# The widebody flares (as `shrike.py`'s): their section, out from the arch's edge and from the body.
FLARE = [(0.120, -0.003), (0.075, 0.012), (0.026, 0.036), (0.0, 0.042), (-0.008, -0.004)]


def wide_body(w):
    """Flares for wider wheels, in paint on the unpainted wings. (Their feet stay a little proud: faded
    out they lie partly under the cladding, in rags.)"""
    side_at = lambda x, z: float(w.sheet(w.plain.trace(SIDE, [(x, z)], (x - 0.4, x + 0.4)))[0][1])  # noqa: E731
    for axle, mesh in ((0, w.pieces.stand_in("WideFender.R", "Fender.R")), (1, w.pieces.mesh("RearFlare.R"))):
        car.flare(mesh, P, side_at, (AXLES[axle], HUB), ARCH_R[axle] + 0.003, FLARE, 3, (0.325, 0.325)[axle], None, lambda t: 0.45 + 0.55 * car.smooth(min(t, 1 - t) / 0.30))


def add_ons(w):
    # The front lip: a thin blade under the bumper, from arch to arch.
    rings = []
    for t in (0.0, *FRONT_WAY[2:3], *FRONT_WAY[4:], at(0.31)):
        (x, a), (n0, n1) = (q[0] for q in form.on_plan(np.array([t])))
        side = float(form.inset(np.array([t]), np.array([0.29]))[0])
        s = 1.0 if t < at(0.26) else 0.1
        rings.append([P(x + n0 * (d - side), max(a + n1 * (d - side), 0) if t else 0.0, z) for d, z in ((-0.012, 0.300), (0.010, 0.296), (0.038 * s, 0.262), (-0.05, 0.258))])
    across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The wing: an aerofoil on two stands on the roof's end.
    mesh = w.pieces.whole("RearWing")
    x0, zt, wide, chord, lift = 3.860, 1.690, 0.56, 0.24, 0.130
    foil = [(chord, 0.024), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.028)]
    car.solid(mesh, [section(x0, a, zt + lift, foil) for a in (-wide, 0, wide)], "Paint")
    for side in (-1, 1):
        stand = [(0.130, -0.030), (0.0, -0.020), (0.030, lift * 0.5), (0.05, lift + 0.01), (0.11, lift + 0.012), (0.120, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.36 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.05), (chord + 0.03, 0.06)]
        car.solid(mesh, [section(x0, side * wide + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.02, 4.235, 0.235, 0.335
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.44, 0.44)], "Paint")
    for a in (-0.39, -0.13, 0.13, 0.39):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.050), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # The steps along the sills: a bright tube with its black tread.
    rings, tread = [], []
    for x, out in ((1.330, 0.0), (1.365, 0.055), (1.44, 0.082), (1.90, 0.086), (2.35, 0.086), (2.70, 0.082), (2.775, 0.055), (2.810, 0.0)):
        a = 0.880 + out
        rings.append([P(x, a + da, 0.268 + dz) for da, dz in ((-0.060, -0.022), (-0.010, -0.034), (0.026, -0.018), (0.030, 0.008), (0.010, 0.024), (-0.060, 0.026))])
        tread.append([(x, a + da, 0.268 + 0.0275) for da in (-0.055, 0.008)])
    mesh = w.pieces.mesh("SideSkirt.R")
    car.solid(mesh, rings, "Metal")
    for p, q in zip(tread[1:-1], tread[2:-1]):
        w.face(mesh, [p[0], q[0], q[1], p[1]], "Dark", (0, 0, 1))


PARTS = (seams, head_lamps, lamp_carriers, tail_lamps, front_details, rear_details, side_details, mirrors, roof_spoiler, wide_body, add_ons)


class Work(carving.Work):
    """`carving.Work`, but lines are traced on the sheet before the cladding stands out of it (a ray
    goes astray on its steep edges), and points taken on the sheet with it."""

    def __init__(self, pieces, made):
        super().__init__(pieces, made, P)
        self.plain = made.plain

    def lay(self, piece, view, outline, tone, lift, near):
        both = Traced(self.sheet, self.plain)
        surface.patch(both, P, self.pieces.mesh(piece) if isinstance(piece, str) else piece, view, outline, tone, lift, near)

    def at(self, view, outline, near, way, back):
        return self.sheet(self.plain.trace(view, outline, near)) + np.array(way) * back


class Traced:
    """The whole sheet, traced on the plain one."""

    def __init__(self, sheet, plain):
        self.sheet, self.trace, self.normal = sheet, plain.trace, plain.normal

    def __call__(self, places):
        return self.sheet(places)


def build(grid=1.0):
    car.reset()
    pieces = car.Pieces()
    pieces.flat = 0  # (its triangles are laid out for smooth shading: none merged)
    w = Work(pieces, body(pieces, laid(form.Form()), grid))
    for part in PARTS:
        part(w)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build(args["grid"])
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], smooth=SMOOTH)
