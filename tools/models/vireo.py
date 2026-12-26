"""The Vireo: a low three-door hatch, closely resembling the small Japanese hatch of 1992-95 in its
European version (proportions from its published dimensions, its maker's dimension drawing and
photographs): a smooth, rounded nose without a grille, slim lamps wrapping round its corners with the
indicators at their outer ends, a low bonnet with a raised middle, the windscreen far forward, a big
glasshouse on thin pillars over a low beltline, long side windows, the rear one's rear corner round,
a short upright tail with low, wide lamps, its glass and its gate opening apart, bumpers flush with the
body, a rub strip along the doors. No badges, lettering or copied wheels.

    tools/models/build.sh vireo

The plain 1.6 is the body; what the hot trims have more (the lip under the nose, the visor over the
rear glass, the sills' blades) and the parts to buy are pieces of their own.

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said by
formulas in `vireo_form.py` (change the shape there); the rows here only say where the sheet's lines
run. What one sees is drawn as lines in a view and cut into it (`Body`), with the tools of
`carving.py`.

Coordinates while building: x from the nose, a across to the right, z up; `P` turns them into
Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import carving  # noqa: E402
import numpy as np  # noqa: E402

import surface  # noqa: E402
import vireo_form as form  # noqa: E402
from mathutils import Vector  # noqa: E402
from carving import Skin, followed, span, strip  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/vireo/chassis.ron`): the factory's wheels.
LENGTH = 4.07
FRONT_OVERHANG = 0.811
WHEELBASE = 2.57
TRACK = (1.475, 1.465)
RADIUS = (0.2888, 0.2888)  # 185/60 R14
TIRE_WIDTH = (0.185, 0.185)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUB = 0.2888
ARCH_R = (0.340, 0.340)
SWELL = (0.351, 0.407, 0.417)  # the arches' lips: whole at this radius, gone at these (towards the nose or tail, towards the doors)
LIP = 0.005  # and how far they stand out
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards. Along the cabin: 4 the roof's edge, 5 the side
# glass's top, 7 its foot, 8 the shoulder, 14 and 15 over and under the crease low in the side, 18 the
# sill. On the bonnet 2 and 3 are beside its raised middle's edge, 7 the wings' crest. The rows run
# round the nose, over the car and round the tail, their outer ends fanned into the wheels' openings.

COLUMNS = 19
AROUND = [0.0, 0.10, 0.20, 0.30, 0.395, 0.48, 0.56, 0.63, 0.695, 0.755, 0.815, 0.87, 0.925, 0.98, 1.035, 1.09, 1.145, 1.20, 1.26]  # metres along the plan
WIDE = [0.0, 0.19, 0.37, 0.52, 0.62, 0.68, 0.755, 0.84, 0.91, 0.965, 1.015, 1.065, 1.105, 1.145, 1.175, 1.205, 1.23, 1.245, 1.26]  # (as the hatch's rows lie)
SPOKE = 0.24  # the fans end this far from the wheels' middles
# Heights of the columns 7 to 12 along the car.
HEIGHTS = {
    7: form.Curve([(1.10, 0.868), (1.30, 0.856), (1.60, 0.846), (2.00, 0.855), (2.60, 0.876), (3.00, 0.906), (3.30, 0.930), (3.50, 0.935), (3.70, 0.915)], flat=True),
    8: form.Curve([(1.10, 0.838), (1.30, 0.822), (1.60, 0.812), (2.00, 0.820), (2.60, 0.836), (3.00, 0.858), (3.30, 0.872), (3.50, 0.876), (3.70, 0.870)], flat=True),
    9: form.Curve([(1.10, 0.795), (1.60, 0.768), (2.60, 0.784), (3.00, 0.800), (3.30, 0.812), (3.70, 0.812)], flat=True),
    10: form.Curve([(1.10, 0.740), (1.60, 0.718), (2.60, 0.728), (3.00, 0.742), (3.30, 0.752), (3.70, 0.752)], flat=True),
    11: form.Curve([(1.10, 0.680), (1.60, 0.662), (2.60, 0.668), (3.30, 0.690), (3.70, 0.690)], flat=True),
    12: form.Curve([(1.10, 0.618), (1.60, 0.602), (2.60, 0.605), (3.30, 0.628), (3.70, 0.628)], flat=True),
}


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return AXLES[axle] + reach * c, HUB + reach * s


def round_end(shape, middle, corner, degrees, behind=False, wide=0.0):
    """A row round the nose (or the tail), found on the shape from outside: from height `middle`
    over `corner` into the wheel's opening; `wide`: how much its columns lie as the hatch's."""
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
        for k, z in ((13, 0.535), (14, 0.460), (15, 0.390), (16, 0.325), (17, 0.262)):
            out[k] = x8 + (sill[0] - x8) * (z12 - z) / (z12 - sill[1]), 0, z
        out[18] = sill[0], 0, sill[1]
        out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])
        return
    # (Beside the sills the fans end lower, so that the openings' feet are on the sheet.)
    beside = math.sin(math.radians(degrees)) < 0.1
    x1, z1 = spoke(axle, degrees, 0.30 if beside else SPOKE)
    for k in range(13, 19):
        t = (k - 12) / 6
        out[k] = x12 + (x1 - x12) * t, 0, z12 + (z1 - z12) * t
    out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])


def over_nose(x_middle, crest, degrees, shape):
    """A row over the bonnet: `crest`, column 7's place (x, a) on the wing."""
    out = np.zeros((COLUMNS, 3))
    xc, ac = crest
    ridge = float(form.RIDGE(x_middle + 0.05)) / ac
    for k, share in enumerate((0.0, 0.5 * ridge, ridge - 0.04, *(ridge + (1 - ridge) * t for t in (0.16, 0.38, 0.60, 0.81)), 1.0)):
        a = ac * share
        x = x_middle + (xc - x_middle) * share**2.5
        out[k] = x, a, float(form.top(x, a))
    x8, high = out[7][0] + 0.02, out[7][2]
    x1, z1 = spoke(0, degrees)
    for k in range(8, 19):  # (falling over the lamp and the wing's side)
        t = (k - 7) / 11
        out[k] = x8 + (x1 - x8) * t, 0, high + (z1 - high) * t**0.9
    out[8:, 1] = shape.beside(np.maximum(out[8:, 0], 0.42), out[8:, 2])
    return out


def over_cabin(x_middle, xc, degrees, axle, sill, shape):
    """A row over the cabin: from the middle to where roof and side meet at `xc`, down the side."""
    out = np.zeros((COLUMNS, 3))
    lo, hi = 0.80, 1.40
    for _ in range(40):  # (where roof and side meet)
        z = (lo + hi) / 2
        lo, hi = (z, hi) if form.roof(xc, form.glass(xc, z)) > z else (lo, z)
    ze = max(lo, float(HEIGHTS[7](xc)) + 0.012)
    ae = float(form.glass(xc, ze))
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        a = (ae - 0.02) * share
        x = x_middle + (xc - x_middle) * share**2
        out[k] = x, a, max(float(form.roof(x, a)), float(form.top(x, a)))
    a = ae - 0.022
    out[4] = xc, a, max(float(form.roof(xc, a)), float(form.top(xc, a)))
    foot = float(HEIGHTS[7](xc))
    for k, t in ((5, 0.12), (6, 0.50), (7, 1.0)):
        z = ze + (min(foot, ze - 0.012) - ze) * t
        out[k] = xc, float(form.glass(xc, z)), z
    down(out, xc, degrees, axle, sill, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def over_gate(high, corner, xc, degrees, shape):
    """A row across the hatch's glass at the height `high`, round its pillar at the height `corner`,
    then down the haunch at `xc`."""
    out = np.zeros((COLUMNS, 3))
    a = 0.6
    for _ in range(40):  # (where the glass and the side meet)
        a = float(form.glass(float(form.back(a, corner)), corner))
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        z = high + (corner - high) * share**2
        out[k] = float(form.back((a - 0.02) * share, z)), (a - 0.02) * share, z
    out[4] = float(form.back(a - 0.02, corner)), a - 0.02, corner
    x4, foot = out[4][0], min(float(HEIGHTS[7](xc)), corner - 0.02)
    for k, t in ((5, 0.12), (6, 0.50), (7, 1.0)):
        x, z = x4 + (xc - x4) * t, corner + (foot - corner) * t
        out[k] = x, float(form.glass(x, z)), z
    down(out, xc, degrees, 1, None, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cabin, the hatch, the tail."""
    out, parts = [], {}
    low = [0.203, 0.212, 0.223, 0.238, 0.256, 0.280, 0.310, 0.345, 0.382, 0.420, 0.456, 0.486, 0.508, 0.522, 0.532, 0.542, 0.554, 0.570, 0.590]
    for i, z in enumerate(low):
        out.append(round_end(shape, z, z, 203 - 69 * (i / (len(low) - 1))))
    parts["bonnet"] = len(out)
    nose = [(0.122, 0.470, 0.700, 128), (0.150, 0.505, 0.708, 122), (0.190, 0.550, 0.715, 116), (0.245, 0.600, 0.722, 109), (0.315, 0.655, 0.728, 102), (0.400, 0.715, 0.733, 95), (0.495, 0.775, 0.737, 87), (0.595, 0.840, 0.740, 78), (0.695, 0.905, 0.742, 69), (0.790, 0.970, 0.742, 59), (0.880, 1.035, 0.742, 47), (0.960, 1.095, 0.741, 34)]
    for x, xc, ac, deg in nose:
        out.append(over_nose(x, (xc, ac), deg, shape))
    parts["cabin"] = len(out)
    front = [(1.030, 1.160, 20), (1.090, 1.225, 4), (1.160, 1.290, -20)]
    for x, xc, deg in front:
        out.append(over_cabin(x, xc, deg, 0, None, shape))
    sides = [(1.250, 1.370, 1.215), (1.360, 1.460, 1.320), (1.480, 1.560, 1.450), (1.610, 1.670, 1.590), (1.740, 1.785, 1.735), (1.850, 1.890, 1.870), (1.950, 1.985, 1.985), (2.060, 2.080, 2.090), (2.200, 2.200, 2.210), (2.370, 2.350, 2.360), (2.550, 2.510, 2.520), (2.730, 2.670, 2.680), (2.890, 2.810, 2.820), (3.020, 2.925, 2.935)]
    for x, xc, x18 in sides:
        out.append(over_cabin(x, xc, None, 0, (x18, 0.200), shape))
    for x, xc, deg in [(3.140, 3.030, 200), (3.250, 3.130, 178), (3.355, 3.225, 156), (3.450, 3.310, 135), (3.530, 3.380, 118)]:
        out.append(over_cabin(x, xc, deg, 1, None, shape))
    parts["gate"] = len(out)
    gate = [(1.236, 1.222, 3.440, 106), (1.200, 1.185, 3.490, 95), (1.150, 1.135, 3.535, 85), (1.095, 1.080, 3.575, 76), (1.040, 1.028, 3.612, 68), (0.990, 0.982, 3.645, 61)]
    for z, zc, xc, deg in gate:
        out.append(over_gate(z, zc, xc, deg, shape))
    parts["tail"] = len(out)
    tail = [(0.950, 0.945, 56), (0.920, 0.912, 53), (0.892, 0.882, 51), (0.862, 0.850, 48), (0.825, 0.812, 45), (0.780, 0.770, 42), (0.732, 0.726, 40), (0.688, 0.684, 37), (0.650, 0.650, 34), (0.624, 0.624, 31), (0.608, 0.608, 29), (0.597, 0.597, 26), (0.586, 0.586, 23), (0.574, 0.574, 20), (0.559, 0.559, 18), (0.538, 0.538, 15), (0.505, 0.505, 12), (0.462, 0.462, 9), (0.418, 0.418, 7), (0.380, 0.380, 4), (0.350, 0.350, 1), (0.325, 0.325, -2), (0.302, 0.302, -4), (0.282, 0.282, -7)]
    for z, zc, deg in tail:
        out.append(round_end(shape, z, zc, deg, True, float(form.smooth((z - 0.62) / 0.33))))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net, parts


def swell(points, normals):
    """The arches' lips stand out of the sides."""
    out = points.copy()
    for axle in (0, 1):
        r = np.hypot(points[:, 0] - AXLES[axle], points[:, 2] - HUB)
        whole, end, gone = SWELL
        inwards = (points[:, 0] - AXLES[axle]) * (1 - 2 * axle)
        gone = end + (gone - end) * form.smooth(0.5 + inwards / 0.7)
        t = np.clip((gone - r) / (gone - whole), 0, 1)
        high = form.smooth((points[:, 2] - 0.25) / 0.20) * form.smooth((points[:, 1] - 0.66) / 0.08)
        out[:, 1] += LIP * form.smooth(t) * high
    return out


def ease(net, shape, parts, turns=8):
    """Evens the net out: every point towards the middle of its neighbours, on the shape, but where
    rows lie along an edge (the bumpers' shelves, the windscreen's foot, the hatch's edge): the
    evened net would fold over itself there."""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    b, c, g, t = (parts[k] for k in ("bonnet", "cabin", "gate", "tail"))
    for (r0, r1), (c0, c1) in (((b - 4, c + 5), (5, 17)), ((b, b + 5), (1, 4)), ((c + 15, g - 1), (9, 17)), ((g - 3, t + 8), (5, 17)), ((t - 2, t + 6), (1, 5))):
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
    sheet = surface.Sheet(net, mods=[shape.folded, swell], fit=3, form=lambda points, places: shape.onto(points))
    sheet.parts = parts
    return sheet


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.200, 14.2)  # how fine the mesh is: metres and degrees from corner to corner
NOSE, TAIL = (-0.2, 0.85), (3.2, 4.2)
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)
# From the side: the side glass with its black frame, the post behind the door, the front edge of its
# glass behind the mirror's foot.
DAYLIGHT = [(1.362, 0.838, 0), (1.400, 0.878), (1.500, 0.948), (1.600, 1.008), (1.700, 1.065), (1.800, 1.120), (1.900, 1.174), (2.000, 1.215), (2.120, 1.244), (2.260, 1.261), (2.420, 1.270), (2.600, 1.273), (2.800, 1.270), (3.000, 1.261), (3.200, 1.246), (3.340, 1.232), (3.420, 1.218), (3.462, 1.190), (3.477, 1.140), (3.479, 1.060), (3.470, 0.995), (3.448, 0.958), (3.395, 0.938), (3.200, 0.923), (3.000, 0.908), (2.800, 0.895), (2.600, 0.878), (2.400, 0.867), (2.100, 0.858), (1.800, 0.849), (1.550, 0.842)]
POST = ((2.565, 0.878), (2.635, 1.273))
POST_HALF = 0.030
SAIL = ((1.497, 0.835), (1.560, 1.005))
# From above: the windscreen, the bonnet's rear edge, the gutters along the roof.
SCREEN = [(1.120, 0, 0), (1.130, 0.20), (1.150, 0.35), (1.187, 0.50), (1.232, 0.605), (1.290, 0.690), (1.340, 0.692), (1.420, 0.676), (1.520, 0.650), (1.620, 0.623), (1.720, 0.594), (1.820, 0.558), (1.900, 0.525), (1.942, 0.492), (1.943, 0.440), (1.930, 0.36), (1.908, 0.18), (1.904, 0, 0)]
COWL = [(1.066, 0, 0), (1.072, 0.15), (1.089, 0.28), (1.111, 0.40), (1.143, 0.52), (1.175, 0.605), (1.207, 0.658), (1.245, 0.690)]
GUTTER = [(1.955, 0.480), (2.02, 0.474), (2.08, 0.469), (2.15, 0.466), (2.25, 0.464), (2.40, 0.462), (2.80, 0.458), (3.20, 0.448), (3.59, 0.432)]
# The hatch's glass: from above its front edge, from behind its side and its foot;
# the gate under it.
HATCH_TOP = [(3.614, 0.0), (3.612, 0.20), (3.604, 0.36), (3.598, 0.44)]
HATCH_SIDE = [(0.490, 1.232), (0.518, 1.207), (0.546, 1.162), (0.580, 1.105), (0.615, 1.043), (0.644, 0.985), (0.656, 0.952), (0.658, 0.934), (0.648, 0.917), (0.622, 0.909)]
HATCH_LOW = [(0.588, 0.907), (0.45, 0.906), (0.30, 0.906), (0.15, 0.905), (0.0, 0.905)]
GATE = [(0.588, 0.907), (0.587, 0.850), (0.583, 0.790), (0.567, 0.700), (0.553, 0.655), (0.525, 0.629), (0.450, 0.625), (0.200, 0.625), (0.0, 0.625)]
# The lamps seen from the corner (along the right, height), closed.
CORNER = ((0.7071, 0.7071, 0), (0, 0, 1), (-0.7071, 0.7071, 0))
INWARDS = (0.7071, -0.7071, 0)
LAMP = [(0.318, 0.560), (0.328, 0.592), (0.358, 0.619), (0.430, 0.641), (0.530, 0.654), (0.620, 0.659), (0.700, 0.659), (0.770, 0.652), (0.825, 0.636), (0.850, 0.612), (0.862, 0.575), (0.861, 0.556), (0.846, 0.546), (0.760, 0.543), (0.665, 0.541), (0.530, 0.537), (0.410, 0.533), (0.345, 0.533), (0.323, 0.542)]
LAMP_SPLIT = ((0.627, 0.545), (0.657, 0.656))
# (From behind, or with an "x" from the side.)
TAIL_LAMP = [(0.369, 0.740), (0.371, 0.785), (0.381, 0.812), (0.403, 0.829), (0.440, 0.833), (0.530, 0.834), (0.620, 0.833), ("x", 3.860, 0.833), ("x", 3.800, 0.818), ("x", 3.762, 0.788), ("x", 3.740, 0.748), ("x", 3.738, 0.712), ("x", 3.757, 0.692), ("x", 3.810, 0.687), ("x", 3.870, 0.686), (0.640, 0.686), (0.530, 0.686), (0.420, 0.686), (0.388, 0.690), (0.373, 0.706)]
# From ahead: the bonnet's front edge from the lamp's inner end, the intakes; from above the bonnet's
# side, from the lamp's top.
LID_FRONT = [(0.340, 0.592), (0.270, 0.587), (0.180, 0.586), (0.090, 0.585), (0.0, 0.585)]
LID_SIDE = [(0.312, 0.605), (0.380, 0.634), (0.470, 0.657), (0.600, 0.677), (0.780, 0.690), (0.960, 0.696), (1.050, 0.698), (1.100, 0.698), (1.135, 0.698), (1.170, 0.697), (1.205, 0.695)]
INTAKE = [(0.0, 0.420, 0), (0.402, 0.418, 0.022), (0.352, 0.297, 0.030), (0.0, 0.292, 0)]
POCKET = [(0.440, 0.414, 0.018), (0.665, 0.411, 0.036), (0.640, 0.328, 0.030), (0.452, 0.322, 0.022)]
CHIN, FOOT, SILL = 0.236, 0.314, 0.262  # under these the nose, the tail and the sides are black
# From the side: the bumpers' seams, the door.
FRONT_SEAM = [(0.460, 0.569), (0.530, 0.569), (0.600, 0.569)]
BACK_SEAM = 0.611
DOOR = [(1.362, 0.838, 0), (1.325, 0.812), (1.299, 0.768), (1.285, 0.700), (1.278, 0.610), (1.277, 0.500), (1.285, 0.415), (1.297, 0.345), (1.316, SILL + 0.018)]
DOOR_LOW = [(1.316, SILL + 0.018), (1.60, SILL + 0.018), (1.90, SILL + 0.018), (2.20, SILL + 0.018), (2.543, SILL + 0.018)]
DOOR_REAR = [(2.543, SILL + 0.018), (2.568, 0.330), (2.588, 0.410), (2.601, 0.520), (2.608, 0.640), (2.608, 0.750), (2.602, 0.840), (2.597, 0.878, 0)]
# From behind: the hollow round the number plate.
RECESS = [(0.0, 0.852, 0), (0.278, 0.850, 0.045), (0.272, 0.665, 0.045), (0.0, 0.662, 0)]
# The floor between the wheels: the chassis' `floor`, and how far out it's flat (x, a).
PAN = (0.140, [(0.52, 0.44), (1.17, 0.44), (1.22, 0.70), (2.97, 0.70), (3.02, 0.57), (3.135, 0.57)])
INTAKE_DEEP, POCKET_DEEP, LAMP_DEEP, TAIL_DEEP, RECESS_DEEP = 0.070, 0.040, 0.028, 0.022, 0.020

ARCHES = ("arch0", "arch1")


def around(sheet, points):
    """The sheet's places of points said by how far along the body's outline in plan they are and
    how high: each seen straight from outside."""
    out = []
    for t, z in points:
        (q,), (n,) = form.on_plan(np.array([t]))
        view = ((n[1], -n[0], 0), (0, 0, 1), (n[0], n[1], 0))
        out += sheet.trace(view, [(float(q[0] * n[1] - q[1] * n[0]), z)], (q[0] - 0.30, q[0] + 0.30))
    return out


at = lambda x: float(form.at(x))  # noqa: E731
FRONT_WAY = [0.0, 0.12, 0.24, 0.35, 0.45, 0.54, 0.62, 0.70, 0.79, 0.88, 0.98, at(0.50), at(0.57)]  # places round the front bumper, along the plan
BACK_WAY = [at(3.62), at(3.69), at(3.75), at(3.805), at(3.855), *(form.END - d for d in (0.74, 0.66, 0.58, 0.48, 0.37, 0.25, 0.12, 0.0))]


FLANK = (0.0, 0.12, 0.26, 0.43, 0.62, 0.81)  # rows of corners along the sides, from belt to crease
FLANK_AT = (1.20, 1.38, 1.56, 1.74, 1.92, 2.10, 2.28, 2.46, 2.64, 2.82, 3.00, 3.16, 3.32, 3.48, 3.62)


def lens_line():
    """The head lamp's outline, smooth."""
    return curve(LAMP, 0.055, True, 20)


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = Skin(sheet, *(grid * g for g in GRID))
        trace, cut = sheet.trace, skin.cut
        true = lambda places, off=0.0028: followed(sheet, places, off)  # noqa: E731
        end = (float(sheet.shape[0] - 1), float(sheet.shape[1] - 1))
        nearest = lambda line, q: min(line, key=lambda p: math.dist(skin.flat(p), skin.flat(q)))  # noqa: E731

        def off_arches(line):
            for name in ARCHES:
                line = skin.trim(line, name, False, 0.014)
            return line

        def open_(places):
            cut("", places, closed=False)
            return places

        rings = []
        for axle in (0, 1):
            x, z = AXLES[axle], HUB
            places = surface.arch(sheet, (x, z), ARCH_R[axle], off_by=0.0030)
            open_(places)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in sheet(places)]
            for out, every in ((0.016, 1), (0.056, 1)):
                ring = [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1:every] if z + ARCH_R[axle] * s > 0.36]
                rings.append(trace(SIDE, ring, (x - 0.7, x + 0.7)))

        # Windows, each with a black edge; the scuttle between bonnet and windscreen.
        side = (0.9, 3.75)
        day = curve(DAYLIGHT, STEP * 2, True, 24)
        self.daylight = cut("daylight", trace(SIDE, day, side))
        cut("side glass", trace(SIDE, inset(day, 0.016), side))
        for (low, high), shifts in ((POST, (-POST_HALF, POST_HALF)), (SAIL, (0.0,))):
            for dx in shifts:
                line = [(car.lerp(low[0], high[0], t) + dx, car.lerp(low[1], high[1], t)) for t in np.linspace(-0.15, 1.15, 6)]
                open_(skin.trim(trace(SIDE, line, side), "side glass"))
        # (The post's middle, where the door ends.)
        line = [(car.lerp(POST[0][0], POST[1][0], t), car.lerp(POST[0][1], POST[1][1], t)) for t in np.linspace(-0.15, 1.15, 6)]
        open_(skin.trim(trace(SIDE, line, side), "daylight"))
        line = curve(SCREEN, STEP * 2, turn=26)
        screen = open_(trace(TOP, line, (0.9, 2.1)))
        skin.region("screen", screen)
        skin.region("screen in", open_(trace(TOP, half_inset(line, 0.024), (0.9, 2.1))))
        foot = screen[: 1 + max(range(len(screen) // 2), key=lambda i: sheet([screen[i]])[0][1])]
        self.scuttle = open_([*trace(TOP, curve(COWL, STEP * 2, turn=24), (0.75, 1.30)), foot[-1]])
        skin.region("cowl", [*self.scuttle, *foot[-2::-1]])

        # The tail: the hatch's glass with its black edge, the gate, the lamps, the plate's hollow.
        low = trace(REAR, HATCH_LOW, TAIL)
        self.hatch = [*trace(TOP, HATCH_TOP, (3.3, 3.8)), *trace(REAR, HATCH_SIDE, TAIL), *low]
        open_(self.hatch)
        skin.region("hatch", self.hatch)
        inner = [skin.unflat(q) for q in half_inset([skin.flat(q) for q in self.hatch], 0.026)]
        self.glass = open_([(u, 0.0 if i in (0, len(inner) - 1) else v) for i, (u, v) in enumerate(inner)])
        skin.region("rear glass", self.glass)
        rim = self.mixed(sheet, TAIL_LAMP)
        self.tail = cut("tail lamp", rim)
        cut("tail lamp in", [skin.unflat(q) for q in inset([skin.flat(q) for q in rim], 0.004)])
        skin.press("tail lamp in", lambda points, places, normals: points - normals * TAIL_DEEP)
        gate = [low[0], *trace(REAR, GATE[1:], TAIL)]
        self.gate = true(gate, 0.002)
        skin.region("gate", [*self.gate, *low[:0:-1]])
        for part in self.off(self.gate, ("tail lamp",)):
            open_(part)
        line = filleted(RECESS, STEP * 2, turn=30)
        for name, by in (("recess", 0.0), ("recess in", 0.017)):
            skin.region(name, open_(trace(REAR, half_inset(line, by), TAIL)))
        skin.press("recess in", pressed(-RECESS_DEEP, BEHIND))

        # The nose's lamps, open housings, and intakes.
        lamp = lens_line()
        self.lamp = cut("lamp", trace(CORNER, lamp, NOSE))
        cut("lamp in", trace(CORNER, inset(lamp, 0.004), NOSE))
        skin.press("lamp in", pressed(LAMP_DEEP, INWARDS))
        line = filleted(INTAKE, STEP * 1.8, turn=30)
        for name, by in (("intake", 0.0), ("intake in", 0.009)):
            skin.region(name, open_(trace(FRONT, half_inset(line, by), NOSE)))
        skin.press("intake in", pressed(INTAKE_DEEP, (1, 0, 0)))
        line = filleted(POCKET, STEP * 1.6, True, 30)
        cut("pocket", trace(FRONT, line, NOSE))
        cut("pocket in", trace(FRONT, inset(line, 0.010), NOSE))
        skin.press("pocket in", pressed(POCKET_DEEP, (0.9, -0.4, 0)))

        # The bonnet between the lamps and the scuttle.
        lamp_at = lambda q: self.lamp.index(nearest(self.lamp, trace(CORNER, [q], NOSE)[0]))  # noqa: E731
        inner, joint, outer = lamp_at(LAMP[1]), lamp_at((0.665, 0.660)), lamp_at((0.862, 0.570))
        self.front = open_(true([self.lamp[inner], *trace(FRONT, LID_FRONT[1:], NOSE)]))
        corner = -2  # (the scuttle's place where the bonnet's side ends)
        self.flank = open_(true([self.lamp[joint], *trace(TOP, LID_SIDE[1:], (0.2, 1.3)), self.scuttle[corner]]))
        skin.region("bonnet", [*self.front[::-1], *self.lamp[inner + 1 : joint], *self.flank, *self.scuttle[corner - 1 :: -1]])

        # The door, the wing, the front bumper, the black under them.
        sill = off_arches(trace(SIDE, [(x, SILL) for x in (1.05, 1.16, 1.24, 1.316, 1.60, 1.90, 2.20, 2.543, 2.68, 2.85, 2.96, 3.10)], side))
        self.sill = open_(sill)
        skin.region("sill", [*sill, (sill[-1][0], end[1]), (sill[0][0], end[1])])
        waist = lambda line: trace(SIDE, crossed(line), side)  # noqa: E731
        front, low, back = waist(curve(DOOR, STEP * 1.5, turn=26)), trace(SIDE, DOOR_LOW, side), waist(curve(DOOR_REAR, STEP * 1.5, turn=26))
        front[0] = nearest(self.daylight, front[0])
        back[-1] = nearest(self.daylight, back[-1])
        self.door = (open_(true(front)), open_([front[-1], *low[1:-1], back[0]]), open_(true(back)))
        a, b = self.daylight.index(front[0]), self.daylight.index(back[-1])
        ring = self.daylight[a:] + self.daylight[:a]
        k = ring.index(back[-1])
        under = [ring[0], *ring[:k:-1]] if len(ring) - k < k else ring[:k]
        skin.region("door", [*self.door[0], *low[1:-1], *self.door[2], *under[:0:-1]])
        s = self.sill.index(nearest(self.sill, front[-1]))
        open_([front[-1], self.sill[s]])
        shoulder = [self.scuttle[corner], *trace(SIDE, [(1.265, 0.855), (1.310, 0.846)], (0.95, 1.45)), front[0]]
        open_(shoulder)
        self.front_seam = open_(true(off_arches([self.lamp[outer], *trace(SIDE, FRONT_SEAM, (0.3, 0.8))])))
        skin.region("fender", [*self.lamp[joint : outer + 1], *self.front_seam[1:], *self.sill[: s + 1], *self.door[0][::-1], *shoulder[-2:0:-1], *self.flank[::-1]])
        way = self.lamp[outer:] + self.lamp[: inner + 1]
        skin.region("front bumper", [*self.front_seam[::-1], *way[1:], *self.front[1:], (0.0, 0.0), (0.0, end[1]), (self.front_seam[-1][0], end[1])])
        self.chin = open_(off_arches(around(sheet, [(t, CHIN) for t in FRONT_WAY])))
        skin.region("chin", [*self.chin, (self.chin[-1][0], end[1]), (0.0, end[1]), (0.0, 0.0)])

        # The rear bumper and its black foot. (Its seam turns with the corner: twice the places there.)
        seam_way = [BACK_WAY[0], *(t for p, q in zip(BACK_WAY, BACK_WAY[1:9]) for t in ((p + q) / 2, q)), *BACK_WAY[9:]]
        self.back_seam = open_(true(off_arches(around(sheet, [(t, BACK_SEAM) for t in seam_way]))))
        skin.region("rear bumper", [*self.back_seam, (end[0], 0.0), end, (self.back_seam[0][0], end[1])])
        self.foot = open_(off_arches(around(sheet, [(t, FOOT) for t in BACK_WAY])))
        skin.region("foot", [*self.foot, (end[0], 0.0), end, (self.foot[0][0], end[1])])

        names = ("lamp", "tail lamp", "hatch", "intake", "pocket", "recess", "daylight", "cowl", "screen", *ARCHES)
        for line in rings:
            for part in self.off(line, names[:-2]):
                open_(part)
        edges = [around(sheet, [(t, z) for t in FRONT_WAY[:-1]]) for z in (0.496, 0.514)]
        edges += [around(sheet, [(t, z) for t in FRONT_WAY[:11]]) for z in (0.268, 0.455, 0.528, 0.556)]
        edges += [around(sheet, [(t, z) for t in BACK_WAY[1:]]) for z in (0.385, 0.440, 0.500, 0.545, 0.565, 0.588)]
        edges += [around(sheet, [(t, z) for t in (*(at(x) for x in (3.70, 3.75, 3.79, 3.825, 3.86, 3.89)), *BACK_WAY[5:])]) for z in (0.626, 0.652)]
        # (Along the sides, even rows of corners: the light runs level there.)
        for share in FLANK:
            line = [(x, car.lerp(float(HEIGHTS[7](x)) - 0.028, float(form.WAIST(x)) + 0.030, share)) for x in FLANK_AT]
            edges.append(trace(SIDE, line, (0.9, 3.8)))
        for line in edges:
            for part in self.off(line, names):
                open_(part)
        for along, between, shares in BENDS:
            for line in self.bend(sheet, along, between, shares):
                for part in self.off(line, names):
                    open_(part)
        for along, between, far, values in FOLDS:
            for line in self.level(sheet, along, between, far, values):
                for part in self.off(line, names):
                    open_(true(part))
        for name in ("intake in", "pocket in", "lamp in", "tail lamp in"):
            skin.plain(name)

    @staticmethod
    def mixed(sheet, line):
        """Places of a line round the tail's corner: each point from behind (across, height) or,
        with an "x" before it, from the side (along, height)."""
        return [(sheet.trace(SIDE, [q[1:]], (3.5, 4.2)) if q[0] == "x" else sheet.trace(REAR, [q], TAIL))[0] for q in line]

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if x > 1.2 else "Inside"
        if within("arch0") or within("arch1"):
            return None
        if within("daylight"):
            off = x - car.lerp(POST[0][0], POST[1][0], (z - POST[0][1]) / (POST[1][1] - POST[0][1]))
            ahead = x < car.lerp(SAIL[0][0], SAIL[1][0], (z - SAIL[0][1]) / (SAIL[1][1] - SAIL[0][1]))
            piece = "Door.R" if off < 0 else "Shell"
            return (piece, "Glass", None) if within("side glass") and abs(off) > POST_HALF and not ahead else (piece, "Dark", "Trim")
        if within("screen"):
            return "Shell", "Glass" if within("screen in") else "Dark", None
        if within("hatch"):
            return "Hatch", "Glass" if within("rear glass") else "Dark", None
        # (Nobody sees the inside of the lamps' and openings' floors.)
        if within("tail lamp"):
            return ("Hatch", "Dark", None) if within("gate") else ("Shell", "Dark", "Trim")  # (seen with the hatch off)
        if within("lamp"):
            return "Shell", "Dark", None
        if within("gate"):
            return "Hatch", "Paint", "Trim"
        if within("front bumper"):
            deep = within("intake") or within("pocket")
            dark = within("intake in") or within("pocket in")
            # (The chin isn't `Dark`: `space.py` would take it for an opening.)
            return "FrontBumper", "Dark" if dark else "Trim" if within("chin") else "Paint", None if deep else "Inside"
        if within("rear bumper"):
            return "RearBumper", "Dark" if within("foot") else "Paint", "Inside"
        if within("sill"):
            return "Shell", "Trim", "Trim"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("cowl"):
            return "Shell", "Dark", None  # (over the engine room's wall)
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("fender"):
            return "Fender.R", "Paint", "Inside"
        if z > 1.2 and a < 0.60:
            return "Shell", "Paint", "Headliner"
        return "Shell", "Paint", cabin


# Tight bends: along which columns or rows; between which rows "u" or columns "v"; at which shares
# of the turn a line of corners lies.
ACROSS = (0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0)
BENDS = (
    (tuple(range(37, 51)), ("v", (3.0, 5.4)), (0.18, 0.5, 0.82)),
    (tuple(range(51, 60)), ("v", (4.4, 10.0)), (0.12, 0.31, 0.50, 0.69, 0.88)),  # (the haunch beside the hatch)
)
# The folds: along which rows or columns, between which of the others, the distance from the
# fold's line (x, a, z) and at which of its values lines run.
FOLDS = (
    ((20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30), ("v", (0.9, 4.0)), lambda x, a, z: np.abs(a) - form.RIDGE(x), (-0.024, 0.024, 0.085)),
    (tuple(range(34, 49)), ("v", (12.0, 16.5)), lambda x, a, z: form.WAIST(x) - z, (0.0, 0.026, 0.070)),
)


def crossed(line):
    """A line seen from the side with corners where it crosses the crease low in the side."""
    out = [line[0]]
    for p, q in zip(line, line[1:]):
        f, g = (float(r[1] - form.WAIST(r[0])) for r in (p, q))
        if f * g < 0 and 0.08 < f / (f - g) < 0.92:
            out.append(tuple(car.lerp(p[k], q[k], f / (f - g)) for k in (0, 1)))
        out.append(q)
    return out


def rough(uv):
    """How far apart the corners lie: wider on roof and glass, closer on the wings' crowns, beside the
    hatch and on the bumpers' corners."""
    u, v = uv
    if v < 3.2 and 34 < u < 58:
        return 1.6
    if 4 < v < 6.6 and 37 < u < 52:  # (the side glass)
        return 1.35
    if (19 < u < 35 and 5 < v < 13) or (50 < u < 72 and 4 < v < 14) or (3 < u < 12 and 5 < v < 12):
        return 0.68 if u < 50 else 0.68
    return 1.0


# The insides laid with fewer corners than their outsides: piece and tone, how far off the skin.
INNER = {("FrontBumper", "Inside"): 0.050, ("RearBumper", "Inside"): 0.025, ("Bonnet", "Inside"): 0.014, ("Door.R", "Trim"): 0.012, ("Fender.R", "Inside"): 0.024, ("Hatch", "Trim"): 0.016, ("Shell", "Trim"): 0.015, ("Shell", "Headliner"): 0.015}


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    skin.rough = rough
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - AXLES[k], z - HUB) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    kept = [(t, kind) for t, kind in zip(tris, kinds) if kind and where[list(t), 1].max() > 0]  # (not what lies all on the middle)
    kept, kinds = zip(*kept)
    carving.lay_skin(pieces, P, flat, where, kept, kinds, INNER)
    openings = [((AXLES[k], HUB), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [pieces.mesh("Fender.R"), None])
    # The engine room's rear wall.
    pieces.face("Shell", [P(1.20, 0, 0.25), P(1.20, 0.75, 0.25), P(1.20, 0.75, 0.80), P(1.20, 0, 0.865)], (0, 1, 0), "Inside", "Trim")
    return made


# --- Details -----------------------------------------------------------------------------------


def seams(w):
    b, trace = w.made, w.sheet.trace
    w.seam("Bonnet", b.front, 0.009)
    w.seam("Bonnet", b.flank)
    for line in b.door:
        w.seam("Door.R", line)
    w.seam("Fender.R", b.front_seam, 0.005)
    w.seam("Hatch", b.off(b.gate, ("tail lamp",))[0], 0.006)
    w.seam("Hatch", b.off(b.gate, ("tail lamp",))[-1], 0.006)
    w.seam("RearBumper", b.back_seam, 0.006, 0.0024)
    w.seam("Shell", trace(SIDE, [(3.792, 0.688), (3.792, 0.662), (3.794, 0.636), (3.797, 0.613)], (3.5, 4.1)), 0.005)
    # The black strips over the roof's gutters, from the windscreen to the hatch.
    w.seam("Shell", trace(TOP, GUTTER, (1.9, 3.7)), 0.013, 0.0030)
    # The fuel flap on the left, the towing eye's cap on the right of the rear bumper. (Few corners:
    # the model's middle has to stay the car's.)
    cap(w, "Shell", SIDE, car.rounded(3.482, 3.648, 0.742, 0.868, (0.040,) * 4, 2), 0.0050, (3.2, 3.9), -1)
    cap(w, "RearBumper", REAR, car.rounded(0.480, 0.545, 0.405, 0.470, (0.012,) * 4, 2), 0.0040, TAIL, 1)


def cap(w, piece, view, line, width, near, side):
    """A lid's outline on one side of the car only (`side` -1 the left)."""
    rings = []
    for outline in (line, inset(line, width)):
        places = w.sheet.trace(view, outline, near)
        rings.append([P(x, side * a, z) for x, a, z in w.sheet(places) + w.sheet.normal(places) * 0.0030])
    out = Vector(P(*((0, side, 0) if view is SIDE else (1, 0, 0)))) - Vector(P(0, 0, 0))
    for i in range(len(line)):
        j = (i + 1) % len(line)
        face = [Vector(rings[0][i]), Vector(rings[1][i]), Vector(rings[1][j]), Vector(rings[0][j])]
        w.pieces.whole(piece).face(face if car.normal(face).dot(out) > 0 else face[::-1], "Dark")


def rub_strips(w):
    """The black strips along the doors and round both bumpers."""
    height = lambda x: car.lerp(0.501, 0.515, (x - 1.185) / 1.83)  # noqa: E731
    for piece, xs, ends in (("Fender.R", (1.187, 1.200, 1.273), (True, False)), ("Door.R", (1.282, 1.60, 1.95, 2.30, 2.597), (False, False)), ("Shell", (2.611, 2.80, 2.997, 3.010), (False, True))):
        strip(w, piece, w.sheet.trace(SIDE, [(x, height(x)) for x in xs], (0.9, 3.4)), 0.0165, 0.010, ends)
    strip(w, "FrontBumper", around(w.sheet, [(t, 0.499) for t in (*FRONT_WAY[:-1], at(0.462), at(0.475))]), 0.0140, 0.008, (None, True))
    strip(w, "RearBumper", around(w.sheet, [(t, 0.548) for t in (at(3.712), at(3.727), *BACK_WAY[3:])]), 0.0165, 0.008, (True, None))


def head_lamps(w):
    """One clear lens a side: the lamp before its bright bowl, the amber indicator round the corner."""
    mesh = w.pieces.mesh("Shell")
    edge = inset(lens_line(), 0.0055)
    split = lambda d: (LAMP_SPLIT[0][0] + d, LAMP_SPLIT[1][0] + d)  # noqa: E731
    first, last = min(r for r, _ in edge), max(r for r, _ in edge)
    # (In the middle; above and below it a rim of the bright bowl shows.)
    bands = (
        ("Metal", ((first + 0.0015,) * 2, (first + 0.010,) * 2, (first + 0.030,) * 2, (0.392, 0.398))),
        ("HeadLamp", ((0.392, 0.398), (0.440, 0.450), (0.486, 0.499))),
        ("Metal", ((0.486, 0.499), (0.498, 0.511))),
        ("HeadLamp", ((0.498, 0.511), (0.560, 0.582), split(-0.026))),
        ("Metal", (split(-0.026), split(-0.004))),
        ("Indicator", (split(0.004), (0.690, 0.710), (0.745, 0.756), (0.790, 0.794), (0.822, 0.822))),
        ("Metal", ((0.822, 0.822), (0.838, 0.838), (last - 0.0015,) * 2)),
    )
    for tone, columns in bands:
        rows = []
        for low, high in columns:
            z0, z1 = span(edge, low)[0], span(edge, high)[1]
            line = [(car.lerp(low, high, t), car.lerp(z0, z1, t)) for t in (0.0, 0.13, 0.87, 1.0)]
            p = w.at(CORNER, line, NOSE, INWARDS, 0.0035)
            p[1:3] -= np.array(INWARDS) * 0.0025
            rows.append(p)
        for p, q in zip(rows, rows[1:]):
            for i in range(3):
                w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], tone if i == 1 else "Metal", (-0.7, 0.7, 0.2))


def lamp_carriers(w):
    """What holds a head lamp with the panels off: a plate behind it and a leg to the frame rail."""
    mesh = w.pieces.mesh("Shell")
    plate = []
    for a in (0.345, 0.45, 0.56, 0.67, 0.77):
        x = float(w.sheet(w.sheet.trace(FRONT, [(a, 0.600)], NOSE))[0][0]) + 0.045
        plate.append(section(x, a, 0.485, [(0.018, 0), (0, 0), (0, 0.140), (0.018, 0.140)]))
    car.solid(mesh, plate, "Trim")
    x = float(w.sheet(w.sheet.trace(FRONT, [(0.505, 0.600)], NOSE))[0][0]) + 0.063
    car.solid(mesh, [section(x, a, 0.400, [(0.32, 0), (0, 0.085), (0, 0.170), (0.32, 0.060)]) for a in (0.480, 0.530)], "Trim")


def tail_lamps(w):
    """Each lamp in two halves, on the gate and beside it: the clear reversing lamp over the
    red fog lamp inside, the amber indicator over the red tail and brake lamp outside."""

    def turned(places):
        """Places as (how far round from the middle behind, height)."""
        x, a, z = w.sheet(places).T
        return list(zip((form.END - form.outside(x, a)[1]).tolist(), z.tolist()))

    edge = inset(turned(w.made.tail), 0.0055)
    gate = sorted(turned(w.made.gate), key=lambda q: q[1])
    seam = lambda up: float(np.interp(up, [q[1] for q in gate], [q[0] for q in gate]))  # noqa: E731
    first, last = min(q[0] for q in edge) + 0.0015, max(q[0] for q in edge) - 0.0015
    low, high = min(q[1] for q in edge), max(q[1] for q in edge)
    # (How far across its half; the block's top and foot there, as shares of the height from above;
    # the tones from this column on: above, in, and under the block.)
    red, fog = "TailBrake", "RearFog"
    halves = (
        ("Hatch", lambda up: (first, seam(up) - 0.0035), ((0.0, 0.40, 0.46, red, red), (0.05, 0.24, 0.52, red, fog), (0.10, 0.12, 0.54, "ReverseLamp", fog), (0.18, 0.085, 0.55, "ReverseLamp", fog), (0.50, 0.08, 0.55, "ReverseLamp", fog), (0.91, 0.08, 0.55, "ReverseLamp", fog), (0.95, 0.12, 0.52, red, red), (1.0, 0.12, 0.52, None, None))),
        ("Shell", lambda up: (seam(up) + 0.0035, last), ((0.0, 0.10, 0.52, red, red), (0.045, 0.085, 0.55, "Indicator", red), (0.250, 0.08, 0.55, "Indicator", red), (0.45, 0.085, 0.55, "Indicator", red), (0.66, 0.10, 0.55, "Indicator", red), (0.80, 0.14, 0.55, "Indicator", red), (0.89, 0.24, 0.54, red, red), (0.94, 0.33, 0.54, red, red), (1.0, 0.42, 0.55, None, None))),
    )
    for piece, between, columns in halves:
        mesh = w.pieces.mesh(piece)
        rows = []
        for share, s0, s1, _, _ in columns:
            line = []
            for s in (0.0, s0, s1, 0.78, 1.0):
                up = car.lerp(high, low, s)
                for _ in range(3):  # (as high as the lamp is there)
                    v = min(max(car.lerp(*between(up), share), first), last)
                    z0, z1 = span(edge, v)
                    up = car.lerp(z1, z0, s)
                line.append((form.END - v, up))
            places = around(w.sheet, line)
            p, n = w.sheet(places), w.sheet.normal(places)
            rows.append((p - n * np.array([0.004, 0.0015, 0.0010, 0.0015, 0.004])[:, None], n))
        for (p, n), (q, _), (_, _, _, mid, foot) in zip(rows, rows[1:], columns):
            for i, tone in enumerate((red, mid, foot, red)):
                w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], tone, n[i])


def front_details(w):
    mesh = w.pieces.mesh("FrontBumper")
    on = lambda line, back: w.at(FRONT, line, NOSE, BEHIND, back)  # noqa: E731
    # The intake's bars, across and upright; one bar in each pocket.
    for z, half in ((0.386, 0.383), (0.352, 0.371), (0.320, 0.356)):
        rows = [on([(half * s, z + dz) for s in (0.0, 0.35, 0.7, 1.0)], 0.030) for dz in (-0.005, 0.005)]
        for i in range(3):
            w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Trim", AHEAD)
    for a in (0.085, 0.250):
        w.face(mesh, on([(a - 0.004, 0.300), (a + 0.004, 0.300), (a + 0.004, 0.412), (a - 0.004, 0.412)], 0.036), "Trim", AHEAD)
    for z in (0.352, 0.384):
        rows = [on([(a, z + dz) for a in (0.464, 0.545, 0.626)], 0.016) for dz in (-0.006, 0.006)]
        for i in range(2):
            w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Trim", (-1, 0.4, 0))
    # The number plate, blank, hung before the intake's upper half; the wipers.
    surface.plate(w.sheet, P, mesh, FRONT, 0.388, 0.498, 0.260, 0.014, NOSE)
    shell = w.pieces.whole("Shell")
    on_glass = lambda x, a: float(w.sheet(w.sheet.trace(TOP, [(x, abs(a))], (0.9, 1.9)))[0][2]) + 0.010  # noqa: E731
    for line in (((-0.560, 1.245), (-0.36, 1.186), (-0.14, 1.163), (0.06, 1.158)), ((0.10, 1.150), (0.30, 1.168), (0.45, 1.196), (0.60, 1.262))):
        half = car.Mesh()
        for (a0, x0), (a1, x1) in zip(line, line[1:]):
            points = [(x0, a0), (x0 + 0.016, a0), (x1 + 0.016, a1), (x1, a1)]
            w.face(half, [(x, a, on_glass(x, a)) for x, a in points], "Dark", (0, 0, 1))
        for face in half.faces:
            shell.face([half.verts[i] for i in face], "Dark")
    # The amber repeaters on the wings.
    fender = w.pieces.mesh("Fender.R")
    for by, tone, lift in ((0.0, "Dark", 0.0020), (0.004, "Indicator", 0.0050)):
        w.lay(fender, SIDE, car.rounded(1.188 + by, 1.250 - by, 0.574 + by, 0.608 - by, (0.012 - by / 2,) * 4, 2), tone, lift, (0.9, 1.6))


def rear_details(w):
    # The plate in its hollow, blank; high behind the glass the third brake lamp; the wiper.
    surface.plate(w.sheet, P, w.pieces.mesh("Hatch"), REAR, 0.703, 0.813, 0.260, -0.010, TAIL)
    w.lay("Hatch", REAR, [(0.0, 1.196), (0.095, 1.195), (0.095, 1.214), (0.0, 1.215)], "BrakeLamp", 0.0025, TAIL)
    hatch = w.pieces.whole("Hatch")
    on_glass = lambda a, z, d: w.sheet(w.sheet.trace(REAR, [(abs(a), z)], TAIL))[0] * [1, math.copysign(1, a) if a else 1, 1] + [d, 0, d * 0.7]  # noqa: E731
    line = ((0.150, 0.944, 0.030), (0.085, 0.958, 0.020), (0.0, 0.966, 0.013), (-0.120, 0.970, 0.010), (-0.260, 0.970, 0.010))
    for (a0, z0, h0), (a1, z1, h1) in zip(line, line[1:]):
        face = [P(*on_glass(a, z + dz * h, 0.007)) for a, z, h, dz in ((a0, z0, h0, 0), (a0, z0, h0, 1), (a1, z1, h1, 1), (a1, z1, h1, 0))]
        hatch.face(face if car.normal(face).y * P(1, 0, 0)[1] - P(0, 0, 0)[1] * car.normal(face).y > 0 else face[::-1], "Dark")


def handles(w):
    """The handle: a black oval, hollow, its lever in it."""
    door, near = w.pieces.mesh("Door.R"), (2.1, 2.6)
    w.lay(door, SIDE, car.rounded(2.322, 2.478, 0.758, 0.814, (0.026,) * 4, 3), "Dark", 0.0020, near)
    rings = []
    for x, out, half in ((2.345, 0.004, 0.017), (2.362, 0.013, 0.021), (2.400, 0.016, 0.022), (2.428, 0.013, 0.021)):
        a = float(w.sheet(w.sheet.trace(SIDE, [(x, 0.786)], near))[0][1])
        rings.append([P(x, a + o, 0.786 + dz) for o, dz in ((-0.004, half), (out - 0.003, half), (out, half * 0.6), (out, -half * 0.6), (out - 0.003, -half), (-0.004, -half))])
    car.solid(door, rings, "Trim")


# The driver's eye (the chassis' `eye`): x, a, z; the driver sits on the left.
EYE = Vector((2.211, -0.36, 1.08))
CONVEX = (20, 50)
DOOR_GLASS = (0.082, 0.054)
MIRROR_AT = (1.462, 0.864, 0.930)


def mirrors(w):
    pod = ((0.140, 0.30, 0.26), (0.126, 0.62, 0.55), (0.088, 0.92, 0.87), (0.036, 1.08, 1.07), (0.004, 1.10, 1.12), (-0.003, 1.07, 1.08))
    foot = ((1.425, 0.722, 0.868, 0.055, 0.032), (1.408, 0.760, 0.880, 0.048, 0.027), (1.395, 0.800, 0.902, 0.044, 0.026))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.2, 0.850), pod, foot, 2.6, "Dark", 12)
    up = lambda x: float(w.sheet(w.sheet.trace(TOP, [(x, 0.0)], (1.0, 3.2)))[0][2])  # noqa: E731
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.56, Vector((3.85, 0.0, 1.06)), (0.110, 0.030), (0.012, 0.01, 0.01))


# --- The parts a stock car hasn't ------------------------------------------------------------


def visor(w):
    """The small spoiler over the hatch's glass: the roof carried on behind it, its ends running
    down the pillars."""
    sheet = w.sheet
    over = lambda x, a: sheet(sheet.trace(TOP, [(x, a)], (3.3, 3.8)))[0]  # noqa: E731
    side = lambda x, z: sheet(sheet.trace(SIDE, [(x, z)], (3.3, 3.9)))[0]  # noqa: E731
    roots = [over(3.585, 0.0), over(3.584, 0.15), over(3.580, 0.29), over(3.574, 0.40), over(3.568, 0.465), side(3.583, 1.226), side(3.603, 1.178), side(3.628, 1.128)]
    tips = [(3.752, 0.0, 1.252), (3.750, 0.15, 1.251), (3.742, 0.29, 1.248), (3.726, 0.40, 1.240), (3.708, 0.470, 1.226), (3.692, 0.520, 1.200), (3.676, 0.560, 1.160), (3.652, 0.606, 1.122)]
    rings = []
    for k, (root, tip) in enumerate(zip(roots, tips)):
        root, tip = np.array(root), np.array(tip)
        out = np.array([0, 0, 1.0]) if k < 4 else np.array([0, 0.45, 0.89]) if k == 4 else np.array([0.05, 0.80, 0.60])
        size = np.linalg.norm(tip - root)
        thick = min(0.024, 0.24 * size)
        under = tip - out * thick - np.array([0.010, 0, 0]) * min(1, size / 0.1)
        z = under[2] - 0.008
        a = max(under[1] - 0.012, 0.0) if k else 0.0
        inner = sheet(sheet.trace(REAR, [(a, z)], (3.2, 4.1)))[0] - np.array([0.020, 0, 0])  # (its foot inside the glass)
        inner[0] = min(inner[0], under[0] - 0.008)
        middle = root + (tip - root) * 0.5 + out * (0.007 * min(1, size / 0.2) + 0.002)
        rings.append([P(*q) for q in (root - out * 0.006, root + out * 0.003, middle, tip, under, inner)])
    carving.across_car(w.pieces.whole("RearSpoiler"), rings, "Paint")


# The widebody flares (as `shrike.py`'s): their section, out from the arch's edge and from the body.
FLARE = [(0.110, -0.003), (0.078, 0.007), (0.046, 0.022), (0.018, 0.037), (0.0, 0.043), (-0.008, -0.004)]


def wide_body(w):
    """Flares for wider wheels, running out smoothly onto the body."""

    def side_at(x, z):
        side = float(w.sheet(w.sheet.trace(SIDE, [(x, z)], (x - 0.4, x + 0.4)))[0][1])
        # (Behind the wheel it ends inside the tail's black foot.)
        return side - (min(max(FOOT + 0.03 - z, 0.0), 0.05) if x > AXLES[1] else 0.0)

    for axle, mesh in ((0, w.pieces.stand_in("WideFender.R", "Fender.R")), (1, w.pieces.mesh("RearFlare.R"))):
        car.flare(mesh, P, side_at, (AXLES[axle], HUB), ARCH_R[axle] + 0.003, FLARE, 4, (0.26, 0.285)[axle], None, lambda t: car.smooth(min(t, 1 - t) / 0.30))


def add_ons(w):
    sheet = w.sheet
    # The front lip: the bumper carried on downwards in a thin blade, from arch to arch.
    rings = []
    for t in (*FRONT_WAY[:-2], at(0.455), at(0.475)):
        (x, a), (n0, n1) = (q[0] for q in form.on_plan(np.array([t])))
        side = float(form.inset(np.array([t]), np.array([0.245]))[0])
        s = 1.0 if t < at(0.45) else 0.6
        rings.append([P(x + n0 * (d - side), max(a + n1 * (d - side), 0) if t else 0.0, z) for d, z in ((-0.012, 0.264), (0.006, 0.257), (0.022 * s, 0.204), (-0.05, 0.200))])
    carving.across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The wing: an aerofoil on two stands from the gate under the glass, with end plates.
    mesh = w.pieces.whole("RearWing")
    x0, zt, span_, chord, lift = 3.945, 0.890, 0.62, 0.24, 0.200
    foil = [(chord, 0.020), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.027)]
    car.solid(mesh, [section(x0 - 0.09, a, zt + lift, foil) for a in (-span_, -span_ / 2, 0, span_ / 2, span_)], "Paint")
    for side in (-1, 1):
        stand = [(0.028, -0.015), (-0.005, -0.015), (-0.020, lift + 0.010), (0.050, lift + 0.010)]
        car.solid(mesh, [section(x0, side * 0.34 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.05), (chord + 0.03, 0.06)]
        car.solid(mesh, [section(x0 - 0.09, side * span_ + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.02, 3.985, 0.205, 0.262
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.35, 0.35)], "Paint")
    for a in (-0.31, -0.105, 0.105, 0.31):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.070), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # Blades under the sills, from arch to arch.
    rings = []
    for x in (1.175, 1.40, 1.75, 2.10, 2.45, 2.80, 3.010):
        a = float(sheet(sheet.trace(SIDE, [(x, 0.262)], (0.9, 3.3)))[0][1])
        rings.append([P(x, a + da, z) for da, z in ((-0.060, 0.176), (0.004, 0.172), (0.018, 0.182), (0.014, 0.225), (0.001, 0.268), (-0.020, 0.268))])
    car.solid(w.pieces.mesh("SideSkirt.R"), rings, "Paint")


PARTS = (seams, rub_strips, head_lamps, lamp_carriers, tail_lamps, front_details, rear_details, handles, mirrors, visor, wide_body, add_ons)


def build(grid=1.0):
    car.reset()
    pieces = car.Pieces()
    pieces.flat = 0  # (its triangles are laid out for smooth shading: none merged)
    w = carving.Work(pieces, body(pieces, laid(form.Form()), grid), P)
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
