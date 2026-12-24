"""The Aldine: a four-door saloon of the early two-thousands, closely resembling the European and Japanese
saloon of 2003-05, before its facelift (proportions from its maker's dimension drawing, its published
dimensions and photographs, all 1.026 times larger: the chassis' wheelbase is): a taut wedge with a
crease rising along the side to the tail lamps, a wide chrome-framed grille, clear angular lamps swept
back round the corners with round elements in them, a bonnet with two folds, a rounded greenhouse in a
chrome line, a short, high boot with a lip, wedge-shaped tail lamps round the corners. No badges,
lettering or copied wheels.

    tools/models/build.sh aldine [--render DIR [--add-ons] [--views ...]]

The plain car is the body; what the sporting trims have more (the lip under the nose, the sills'
blades, the boot's spoiler) and the parts to buy are pieces of their own.

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said by
formulas in `aldine_form.py` (change the shape there); the rows here only say where the sheet's lines
run. What one sees is drawn as lines in a view and cut into it (`Body`, `carving.py`).

Coordinates while building: x from the nose, a across to the right, z up; `P` turns them into
Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402

import aldine_form as form  # noqa: E402
import surface  # noqa: E402
import carving  # noqa: E402
from carving import Skin, across_car, followed, span, strip  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/aldine/chassis.ron`): the factory's wheels.
LENGTH = 4.80
FRONT_OVERHANG = 0.986
WHEELBASE = 2.74
TRACK = (1.56, 1.56)
RADIUS = (0.3262, 0.3262)  # 205/60 R16
TIRE_WIDTH = (0.205, 0.205)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUB = 0.3262
ARCH_R = (0.376, 0.376)
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
# The floor between the wheels: the chassis' `floor`, and how far out it's flat (x, a).
PAN = (0.150, [(0.66, 0.44), (1.37, 0.44), (1.42, 0.70), (3.29, 0.70), (3.34, 0.57), (3.38, 0.57)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards. Along the cabin: 4 the roof's edge, 5 the side
# glass's top, 7 its foot, 8 the shoulder, 9 and 10 over and under the side's crease, 18 the sill. On
# the bonnet 2 and 3 are beside its fold, 7 the wings' crest, on the boot 4 is the lid's edge. The rows
# run round the nose, over the car and round the tail, their outer ends fanned into the wheels' openings.

COLUMNS = 19
AROUND = [0.0, 0.10, 0.20, 0.30, 0.395, 0.48, 0.56, 0.635, 0.705, 0.77, 0.83, 0.885, 0.94, 0.995, 1.05, 1.10, 1.155, 1.21, 1.26]  # metres along the plan
WIDE = [0.0, 0.20, 0.38, 0.525, 0.645, 0.70, 0.755, 0.81, 0.87, 0.925, 0.98, 1.035, 1.085, 1.13, 1.165, 1.195, 1.22, 1.24, 1.26]  # (as the boot's rows lie)
SPOKE = 0.26  # the fans end this far from the wheels' middles
# Heights of the columns 7 and 8 along the car; 9 to 12 follow the crease.
FEET = form.Curve([(1.20, 0.972), (1.35, 0.958), (1.50, 0.950), (1.80, 0.960), (2.20, 0.985), (2.60, 1.006), (3.00, 1.026), (3.40, 1.042), (3.70, 1.054), (4.00, 1.066), (4.30, 1.070)], flat=True)


def height(k, x):
    """The height of column `k`, 7 to 12, at `x` along the side."""
    foot, crease = float(FEET(x)), float(form.CREASE(x))
    if k < 9:
        return foot - (k - 7) * 0.048
    return (crease + 0.42 * (foot - 0.048 - crease), crease - 0.010, crease - 0.105, crease - 0.200)[k - 9]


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
        out[k] = x8, 0, height(k, x8)
    x12, z12 = out[12][0], out[12][2]
    if sill:
        for k, z in ((13, 0.520), (14, 0.450), (15, 0.385), (16, 0.325), (17, 0.268)):
            out[k] = x8 + (sill[0] - x8) * (z12 - z) / (z12 - sill[1]), 0, z
        out[18] = sill[0], 0, sill[1]
        out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])
        return
    # (Beside the sills the fans end lower, so that the openings' feet are on the sheet.)
    beside = math.sin(math.radians(degrees)) < 0.1
    x1, z1 = spoke(axle, degrees, 0.33 if beside else SPOKE)
    for k in range(13, 19):
        t = (k - 12) / 6
        out[k] = x12 + (x1 - x12) * t, 0, z12 + (z1 - z12) * t
    out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])


def over_end(x_middle, crest, degrees, shape, behind=None):
    """A row over the bonnet (or the boot, `behind`: how far on to the tail, whose rows fall otherwise):
    `crest`, column 7's place (x, a) on the shoulder."""
    out = np.zeros((COLUMNS, 3))
    xc, ac = crest
    ridge = float(form.RIDGE(x_middle + 0.05)) / ac
    shares = (0.0, 0.27, 0.51, 0.70, 0.84, 0.90, 0.95, 1.0) if behind is not None else (0.0, 0.5 * ridge, ridge - 0.04, *(ridge + (1 - ridge) * t for t in (0.10, 0.32, 0.56, 0.80)), 1.0)
    for k, share in enumerate(shares):
        a = ac * share
        x = x_middle + (xc - x_middle) * share**2.5
        out[k] = x, a, float(form.top(x, a))
    x8, high = out[7][0] + (0.02 if behind is None else -0.02), out[7][2]
    x1, z1 = spoke(0 if behind is None else 1, degrees)
    for k in range(8, 19):  # (falling over the lamp and the wing's side)
        t = (k - 7) / 11
        out[k] = x8 + (x1 - x8) * t ** (1 - 0.38 * (behind or 0.0)), 0, high + (z1 - high) * car.lerp(t**0.9, float(form.smooth((k - 7.5) / 10.5)), behind or 0.0)
    out[8:, 1] = shape.beside(np.clip(out[8:, 0], 0.50, 4.52), out[8:, 2])
    return out


def over_cabin(x_middle, xc, degrees, axle, sill, shape):
    """A row over the cabin: from the middle to where roof and side meet at `xc`, down the side."""
    out = np.zeros((COLUMNS, 3))
    lo, hi = 0.90, 1.52
    for _ in range(40):  # (where roof and side meet)
        z = (lo + hi) / 2
        lo, hi = (z, hi) if form.roof(xc, form.glass(xc, z)) > z else (lo, z)
    foot = float(FEET(xc))
    ze = max(lo, foot + 0.030)
    ae = float(form.glass(xc, ze))
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        a = (ae - 0.02) * share
        x = x_middle + (xc - x_middle) * share**2
        out[k] = x, a, max(float(form.roof(x, a)), float(form.top(x, a)))
    a = ae - 0.022
    out[4] = xc, a, max(float(form.roof(xc, a)), float(form.top(xc, a)))
    for k, t in ((5, 0.12), (6, 0.50), (7, 1.0)):
        z = ze + (min(foot, ze - 0.012) - ze) * t
        out[k] = xc, float(form.glass(xc, z)), z
    down(out, xc, degrees, axle, sill, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cabin, the boot, the tail."""
    out, parts = [], {}
    low = [(0.215, 0.212), (0.228, 0.222), (0.245, 0.236), (0.264, 0.254), (0.286, 0.276), (0.312, 0.302), (0.342, 0.334), (0.376, 0.370), (0.412, 0.410), (0.446, 0.450), (0.476, 0.488), (0.502, 0.526), (0.522, 0.562), (0.537, 0.592), (0.549, 0.617), (0.558, 0.636), (0.566, 0.650), (0.577, 0.662), (0.596, 0.676), (0.623, 0.692), (0.653, 0.708), (0.683, 0.724), (0.710, 0.739)]
    for i, (z, corner) in enumerate(low):
        out.append(round_end(shape, z, corner, 203 - 73 * (i / (len(low) - 1))))
    parts["bonnet"] = len(out)
    nose = [(0.122, 0.375, 0.735, 124), (0.142, 0.415, 0.752, 119), (0.172, 0.460, 0.765, 114), (0.215, 0.515, 0.775, 108), (0.275, 0.580, 0.783, 101), (0.350, 0.650, 0.789, 94), (0.440, 0.725, 0.794, 86), (0.540, 0.805, 0.798, 78), (0.645, 0.885, 0.801, 69), (0.750, 0.965, 0.804, 60), (0.855, 1.045, 0.806, 51), (0.955, 1.120, 0.807, 42), (1.040, 1.190, 0.808, 34), (1.105, 1.250, 0.808, 27)]
    for x, xc, ac, deg in nose:
        out.append(over_end(x, (xc, ac), deg, shape))
    parts["cabin"] = len(out)
    front = [(1.165, 1.315, 17), (1.225, 1.380, 4), (1.295, 1.445, -16)]
    for x, xc, deg in front:
        out.append(over_cabin(x, xc, deg, 0, None, shape))
    sides = [(1.390, 1.530, 1.415), (1.500, 1.625, 1.515), (1.620, 1.730, 1.640), (1.750, 1.840, 1.770), (1.870, 1.940, 1.895), (1.975, 2.030, 2.010), (2.070, 2.115, 2.115), (2.180, 2.215, 2.225), (2.320, 2.340, 2.350), (2.490, 2.490, 2.490), (2.660, 2.650, 2.640), (2.830, 2.810, 2.790), (2.990, 2.960, 2.930), (3.130, 3.090, 3.055), (3.260, 3.205, 3.170), (3.370, 3.305, 3.275)]
    for x, xc, x18 in sides:
        out.append(over_cabin(x, xc, None, 0, (x18, 0.205), shape))
    for x, xc, deg in [(3.470, 3.395, 198), (3.560, 3.475, 178), (3.650, 3.550, 158), (3.750, 3.630, 139), (3.850, 3.710, 122), (3.950, 3.790, 108), (4.045, 3.870, 96), (4.135, 3.950, 86), (4.215, 4.025, 78)]:
        out.append(over_cabin(x, xc, deg, 1, None, shape))
    parts["boot"] = len(out)
    boot = [(4.290, 4.095, 0.772, 71), (4.340, 4.160, 0.764, 66), (4.405, 4.230, 0.752, 61), (4.480, 4.305, 0.738, 57), (4.560, 4.380, 0.722, 53), (4.630, 4.440, 0.708, 50), (4.680, 4.485, 0.697, 48)]
    for i, (x, xc, ac, deg) in enumerate(boot):
        out.append(over_end(x, (xc, ac), deg, shape, i / (len(boot) - 1)))
    parts["tail"] = len(out)
    tail = [(1.066, 0.996, 44), (1.045, 0.972, 42), (1.018, 0.952, 40.5), (0.985, 0.930, 38.5), (0.950, 0.906, 36), (0.915, 0.880, 34), (0.880, 0.853, 32), (0.846, 0.827, 30), (0.816, 0.803, 28), (0.792, 0.783, 26), (0.773, 0.766, 24.5), (0.757, 0.751, 23), (0.742, 0.737, 21.5), (0.726, 0.722, 20), (0.706, 0.703, 18), (0.680, 0.678, 16), (0.646, 0.645, 14), (0.608, 0.608, 12), (0.566, 0.566, 10), (0.526, 0.526, 8), (0.494, 0.494, 6), (0.470, 0.470, 4.5), (0.452, 0.452, 3), (0.430, 0.430, 1.5), (0.408, 0.408, 0.5), (0.388, 0.388, -0.5), (0.369, 0.369, -1.5), (0.352, 0.352, -2.5)]
    for z, zc, deg in tail:
        out.append(round_end(shape, z, zc, deg, True, float(form.smooth((z - 0.70) / 0.30))))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net, parts


def ease(net, shape, parts, turns=8):
    """Evens the net out: every point towards the middle of its neighbours, on the shape, but where
    rows lie along an edge (the bumpers' shelves, the windscreen's foot, the boot's lip): the evened
    net would fold over itself there."""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    b, c, g, t = (parts[k] for k in ("bonnet", "cabin", "boot", "tail"))
    for (r0, r1), (c0, c1) in (((b - 4, c + 5), (5, 17)), ((b, b + 5), (1, 4)), ((c + 17, g - 1), (9, 17)), ((g - 6, t + 6), (5, 17)), ((t - 2, t + 6), (1, 5))):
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
    return sheet


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.280, 19.0)  # how fine the mesh is: metres and degrees from corner to corner
NOSE, TAIL = (-0.2, 0.95), (4.2, 4.95)
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)
# From the side: the side glass with its black frame and chrome line, the pillar between the doors (its
# glass's edges), the bar before the rear door's little window, the glass's front edge behind the
# mirror's foot.
DAYLIGHT = [(1.470, 0.940, 0), (1.507, 0.967), (1.620, 1.052), (1.770, 1.148), (1.970, 1.260), (2.185, 1.340), (2.400, 1.382), (2.600, 1.403), (2.800, 1.404), (3.100, 1.386), (3.300, 1.350), (3.450, 1.301), (3.600, 1.212), (3.695, 1.133), (3.728, 1.092), (3.732, 1.066), (3.712, 1.050), (3.660, 1.045), (3.200, 1.031), (2.800, 1.013), (2.500, 0.998), (2.200, 0.980), (1.800, 0.955)]
FRAME_WIDE = 0.020  # the chrome and the black beside it
PILLAR = (((2.608, 1.000), (2.686, 1.390)), ((2.752, 1.000), (2.796, 1.390)))
BAR = (((3.4060, 1.040), (3.4400, 1.300)), ((3.4300, 1.040), (3.4640, 1.300)))
SAIL = ((1.545, 0.950), (1.615, 1.055))
PARTING = ((2.655, 1.000), (2.741, 1.392))  # between the doors, on the pillar
# From above: the windscreen, the bonnet's rear edge, the rear glass, the boot lid's front edge and side.
SCREEN = [(1.234, 0, 0), (1.239, 0.20), (1.257, 0.40), (1.284, 0.55), (1.315, 0.650), (1.352, 0.716), (1.410, 0.717), (1.520, 0.697), (1.700, 0.659), (1.900, 0.617), (2.040, 0.586), (2.094, 0.560), (2.098, 0.505), (2.078, 0.36), (2.053, 0.18), (2.045, 0, 0)]
COWL = [(1.137, 0, 0), (1.141, 0.20), (1.156, 0.40), (1.181, 0.53), (1.213, 0.625), (1.258, 0.692), (1.300, 0.722), (1.345, 0.741)]
BACKLIGHT = [(3.592, 0, 0), (3.588, 0.18), (3.574, 0.35), (3.552, 0.465), (3.556, 0.515), (3.600, 0.548), (3.720, 0.578), (3.860, 0.602), (4.000, 0.618), (4.100, 0.626), (4.158, 0.622), (4.190, 0.590), (4.228, 0.48), (4.262, 0.32), (4.282, 0.16), (4.288, 0, 0)]
LID_FRONT = [(4.320, 0.0), (4.314, 0.16), (4.294, 0.33), (4.260, 0.49), (4.218, 0.605), (4.196, 0.645)]
LID_FLANK = [(4.196, 0.645), (4.330, 0.638), (4.460, 0.625), (4.560, 0.612), (4.630, 0.601)]
# From behind: the lid's edge down between the lamps' halves to its foot; the hollow round the plate.
LID_REAR = [*((0.5615 + 0.147 * (z - 0.812), float(z)) for z in (1.034, 1.015, 0.998, 0.982, 0.965, 0.950, 0.935, 0.915, 0.895, 0.875, 0.850, 0.825, 0.800)), (0.5570, 0.782), (0.5460, 0.768), (0.5250, 0.759), (0.480, 0.7555), (0.32, 0.754), (0.16, 0.754), (0.0, 0.754)]
RECESS = [(0.0, 0.984, 0), (0.232, 0.984, 0.030), (0.345, 0.782, 0.026), (0.0, 0.776, 0)]
# (From behind, or with an "x" from the side.)
TAIL_LAMP = [(0.302, 0.921), (0.350, 0.826), (0.366, 0.813), (0.450, 0.811), (0.560, 0.810), ("x", 4.650, 0.809), ("x", 4.560, 0.809), ("x", 4.450, 0.809), ("x", 4.365, 0.8115), ("x", 4.358, 0.820), ("x", 4.405, 0.861), ("x", 4.445, 0.893), ("x", 4.490, 0.915), ("x", 4.550, 0.924), ("x", 4.620, 0.926), (0.600, 0.928), (0.450, 0.928), (0.320, 0.928)]
# The head lamp seen from the corner (along the right, height), closed.
CORNER = ((0.7071, 0.7071, 0), (0, 0, 1), (-0.7071, 0.7071, 0))
INWARDS = (0.7071, -0.7071, 0)
LAMP = [(0.338, 0.604, 0), (0.390, 0.668), (0.442, 0.730, 0), (0.600, 0.7395), (0.760, 0.7495), (0.900, 0.7610), (0.962, 0.7660), (0.982, 0.7590), (0.983, 0.7450), (0.976, 0.7020), (0.962, 0.6890), (0.900, 0.6800), (0.800, 0.6665), (0.672, 0.6490), (0.559, 0.6340), (0.4525, 0.6200)]
# From ahead: the grille's frame, the bonnet's front edge between the lamps, the intakes; from above
# the bonnet's side, from the lamp's top.
GRILLE = [(0.0, 0.7325, 0), (0.335, 0.7315, 0.018), (0.291, 0.630, 0.030), (0.0, 0.577, 0)]
GRILLE_FRAME = 0.017
LID_EDGE = [(0.430, 0.7360), (0.34, 0.7360), (0.20, 0.7370), (0.0, 0.7375)]
LID_SIDE = [(0.290, 0.652), (0.450, 0.670), (0.600, 0.684), (0.800, 0.702), (1.000, 0.718), (1.150, 0.727), (1.245, 0.7275), (1.345, 0.741)]
INTAKE = [(0.0, 0.454, 0), (0.402, 0.452, 0.016), (0.355, 0.324, 0.024), (0.0, 0.319, 0)]
POCKET = [(0.412, 0.326, 0.018), (0.458, 0.452, 0.022), (0.682, 0.452, 0.030), (0.708, 0.326, 0.026)]
CHIN, FOOT, SILL = (0.250, 0.228), 0.372, 0.308  # under these the nose (in the middle, at its ends) and the tail are black; the doors' foot
# From the side: the bumpers' seams, the doors.
FRONT_SEAM = [(0.545, 0.665), (0.575, 0.646), (0.630, 0.644), (0.720, 0.648), (0.830, 0.650)]
BACK_SEAM = [(4.300, 0.7790), (4.240, 0.7300), (4.185, 0.6850), (4.150, 0.6640), (4.110, 0.6570), (4.020, 0.6560), (3.880, 0.6560)]
DOOR = [(1.470, 0.940, 0), (1.460, 0.905), (1.456, 0.850), (1.447, 0.770), (1.445, 0.670), (1.450, 0.560), (1.461, 0.450), (1.475, 0.370), (1.489, SILL)]
DOOR_LOW = [(1.489, SILL), (1.70, SILL), (1.95, SILL), (2.20, SILL), (2.42, SILL), (2.640, SILL)]
BETWEEN = [(2.640, SILL), (2.630, 0.400), (2.624, 0.520), (2.623, 0.650), (2.629, 0.800), (2.641, 0.920), (2.655, 1.000, 0)]
REAR_LOW = [(2.640, SILL), (2.80, SILL), (2.96, SILL), (3.090, SILL + 0.002)]
REAR_DOOR = [(3.090, SILL + 0.002), (3.150, 0.324), (3.205, 0.372), (3.272, 0.452), (3.345, 0.540), (3.425, 0.632), (3.505, 0.722), (3.575, 0.805), (3.640, 0.900), (3.690, 0.990), (3.7285, 1.064, 0)]
INTAKE_DEEP, POCKET_DEEP, LAMP_DEEP, TAIL_DEEP, RECESS_DEEP, GRILLE_DEEP = 0.070, 0.045, 0.050, 0.026, 0.016, 0.055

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
FRONT_WAY = [0.0, 0.14, 0.28, 0.41, 0.53, 0.64, 0.74, 0.84, 0.94, 1.05, 1.17]  # places round the front bumper, along the plan
BACK_WAY = [at(4.12), at(4.22), at(4.31), at(4.39), at(4.46), *(form.END - d for d in (0.85, 0.76, 0.67, 0.57, 0.45, 0.30, 0.15, 0.0))]


def chin(t):
    """The height of the front bumper's foot, `t` along the plan."""
    return car.lerp(*CHIN, float(form.smooth((t - 0.45) / 0.35)))


# Rows of corners along the sides, by the height at x: from the shoulder down to the crease, close
# round it, and down to the doors' foot. All the lines there have their corners on them, so that the
# light runs level.
CREASE = form.CREASE
FLANK_AT = (1.10, 1.23, 1.36, 1.58, 1.80, 2.04, 2.28, 2.50, 2.80, 3.04, 3.26, 3.46, 3.66, 3.86, 4.05, 4.20, 4.34)
FLANK = (
    *(lambda x, share=share: car.lerp(float(FEET(x)) - 0.030, float(CREASE(x)) + 0.012, share) for share in (0.10, 0.55)),
    *(lambda x, up=up: float(CREASE(x)) + up for up in (0.012, -0.0005, -0.016, -0.060)),
    *(lambda x, share=share: car.lerp(float(CREASE(x)) - 0.060, SILL + 0.025, share) for share in (0.33, 0.67, 1.0)),
)
FLANK_TO = (4.3, 4.3, 5, 5, 5, 5, 4.25, 4.1, 3.4)  # and how far back each goes


def lens_line():
    """The head lamp's outline, smooth but for its inner end."""
    return curve(LAMP, 0.08, True, 27)


def crossed(line, hits):
    """A seam seen from the side with its corners where it crosses the flank's rows (and further
    ones only where it goes on without); `hits`: gets each row's places so found."""
    dense = [tuple(car.lerp(p[k], q[k], t) for k in (0, 1)) for p, q in zip(line, line[1:]) for t in np.linspace(0, 1, 24, endpoint=False)] + [line[-1]]
    fixed = [(0, dense[0]), (len(dense) - 1, dense[-1])]
    for k_, row in enumerate(FLANK):
        off = [z - row(x) for x, z in dense]
        for i, (f, g) in enumerate(zip(off, off[1:])):
            if f * g < 0:
                spot = tuple(car.lerp(dense[i][k], dense[i + 1][k], f / (f - g)) for k in (0, 1))
                fixed.append((i + 0.5, spot))
                hits.setdefault(k_, []).append(spot)
                break
    fixed.sort()
    out = [fixed[0]]
    for a, b in zip(fixed, fixed[1:]):
        far = math.dist(a[1], b[1])
        if far < 0.010 and b[0] != fixed[-1][0]:
            continue
        for k in range(1, int(far / 0.11) + 1):
            i = int(car.lerp(a[0], b[0], k / (int(far / 0.11) + 1)))
            out.append((i, dense[i]))
        out.append(b)
    return [q for _, q in out]


def split_at(line, spot):
    """A closed line with a corner more, where it passes nearest `spot`."""
    best = None
    for i, (p, q) in enumerate(zip(line, [*line[1:], line[0]])):
        p, q = np.array(p[:2], float), np.array(q[:2], float)
        t = float(np.clip((np.array(spot[:2]) - p) @ (q - p) / ((q - p) @ (q - p)), 0.0, 1.0))
        near = p + (q - p) * t
        far = math.dist(near, spot[:2])
        if best is None or far < best[0]:
            best = far, i, tuple(map(float, near))
    return [*line[: best[1] + 1], best[2], *line[best[1] + 1 :]]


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

        def slanted(line, shift=0.0):
            (x0, z0), (x1, z1) = line
            return [(car.lerp(x0, x1, t) + shift, car.lerp(z0, z1, t)) for t in np.linspace(-0.15, 1.15, 6)]

        for axle in (0, 1):
            x, z = AXLES[axle], HUB
            places = surface.arch(sheet, (x, z), ARCH_R[axle], off_by=0.0030)
            open_(places)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])

        # Windows, each with a black edge; the scuttle between bonnet and windscreen.
        side = (0.9, 3.95)
        day = split_at(curve(DAYLIGHT, STEP * 2.2, True, 24), BETWEEN[-1])
        self.daylight = cut("daylight", trace(SIDE, day, side))
        self.frame = day
        cut("side glass", trace(SIDE, inset(day, FRAME_WIDE), side))
        for line in (*PILLAR, *BAR, SAIL):
            open_(skin.trim(trace(SIDE, slanted(line), side), "side glass"))
        open_(skin.trim(trace(SIDE, slanted(PARTING), side), "daylight"))
        line = curve(SCREEN, STEP * 2, turn=26)
        screen = open_(trace(TOP, line, (0.9, 2.3)))
        skin.region("screen", screen)
        skin.region("screen in", open_(trace(TOP, half_inset(line, 0.015), (0.9, 2.3))))
        foot = screen[: 1 + max(range(len(screen) // 2), key=lambda i: sheet([screen[i]])[0][1])]
        self.scuttle = open_([*trace(TOP, curve(COWL, STEP * 2, turn=24), (0.85, 1.50)), foot[-1]])
        skin.region("cowl", [*self.scuttle, *foot[-2::-1]])
        line = curve(BACKLIGHT, STEP * 2, turn=26)
        skin.region("rear glass", open_(trace(TOP, line, (3.3, 4.5))))
        skin.region("rear glass in", open_(trace(TOP, half_inset(line, 0.028), (3.3, 4.5))))

        # The tail: the lamps, the boot lid with the plate's hollow.
        rim = self.mixed(sheet, TAIL_LAMP)
        self.tail = cut("tail lamp", rim)
        cut("tail lamp in", [skin.unflat(q) for q in inset([skin.flat(q) for q in rim], 0.004)])
        skin.press("tail lamp in", lambda points, places, normals: points - normals * TAIL_DEEP)
        lid = curve(LID_FRONT, STEP * 2, turn=26)
        self.lid_front = open_(trace(TOP, lid, (4.0, 4.6)))
        flank = trace(TOP, LID_FLANK[1:], (4.0, 4.75))
        self.lid = true([self.lid_front[-1], *flank, *trace(REAR, LID_REAR, TAIL)], 0.002)
        skin.region("lid", [*self.lid_front, *self.lid[1:]])
        for part in self.off(self.lid, ("tail lamp",)):
            open_(part)
        line = filleted(RECESS, STEP * 2, turn=30)
        for name, by in (("recess", 0.0), ("recess in", 0.012)):
            skin.region(name, open_(trace(REAR, half_inset(line, by), TAIL)))
        skin.press("recess in", pressed(-RECESS_DEEP, BEHIND))

        # The nose's lamps, open housings, the grille and the intakes.
        lamp = lens_line()
        self.lamp = cut("lamp", trace(CORNER, lamp, NOSE))
        cut("lamp in", trace(CORNER, inset(lamp, 0.0045), NOSE))
        skin.press("lamp in", pressed(LAMP_DEEP, INWARDS))
        for name, corners, by, deep in (("grille", GRILLE, GRILLE_FRAME, GRILLE_DEEP), ("intake", INTAKE, 0.010, INTAKE_DEEP)):
            line = filleted(corners, STEP * 1.8, turn=30)
            skin.region(name, open_(trace(FRONT, line, NOSE)))
            skin.region(f"{name} in", open_(trace(FRONT, half_inset(line, by), NOSE)))
            skin.press(f"{name} in", pressed(deep, (1, 0, 0)))
        line = filleted(POCKET, STEP * 1.6, True, 30)
        cut("pocket", trace(FRONT, line, NOSE))
        cut("pocket in", trace(FRONT, inset(line, 0.010), NOSE))
        skin.press("pocket in", pressed(POCKET_DEEP, (0.9, -0.4, 0)))

        # The bonnet between the lamps, the grille and the scuttle.
        lamp_at = lambda q: self.lamp.index(nearest(self.lamp, trace(CORNER, [q], NOSE)[0]))  # noqa: E731
        inner, joint, outer = lamp_at(LAMP[2]), lamp_at((0.662, 0.7435)), lamp_at((0.955, 0.695))
        self.front = open_(true([self.lamp[inner], *trace(FRONT, LID_EDGE[1:], NOSE)]))
        corner = -2  # (the scuttle's place where the bonnet's side ends)
        self.flank = open_(true([self.lamp[joint], *trace(TOP, LID_SIDE[1:-1], (0.2, 1.45)), self.scuttle[corner]]))
        skin.region("bonnet", [*self.front[::-1], *self.lamp[inner + 1 : joint], *self.flank, *self.scuttle[corner - 1 :: -1]])

        # The doors, the wing, the front bumper, the black under it.
        hits = {}  # (where the seams cross the flank's rows)
        waist = lambda line: trace(SIDE, crossed(line, hits), side)  # noqa: E731
        smoothed = lambda line: curve(line, STEP * 1.6, turn=26)  # noqa: E731
        front, between, rear = waist(smoothed(DOOR)), waist(smoothed(BETWEEN)), waist(smoothed(REAR_DOOR))
        low, low2 = trace(SIDE, DOOR_LOW, side), trace(SIDE, REAR_LOW, side)
        front[0] = nearest(self.daylight, front[0])
        between[-1] = nearest(self.daylight, between[-1])
        rear[-1] = nearest(self.daylight, rear[-1])
        between[0] = low[-1] = low2[0]
        low[0], low2[-1] = front[-1], rear[0]
        self.door, self.rear_door = (open_(front), open_(low), open_(between)), (open_(low2), open_(rear))
        ring = self.daylight
        a, b, c = (ring.index(q) for q in (front[0], between[-1], rear[-1]))
        ring = ring[a:] + ring[:a]
        b, c = (b - a) % len(ring), (c - a) % len(ring)  # (along the frame: from the front corner over the top to the rear, back along the foot)
        skin.region("door", [*self.door[0], *low[1:-1], *self.door[2], *ring[b + 1 :], ring[0]])
        skin.region("rear door", [*low2, *self.rear_door[1][1:], *ring[c + 1 : b + 1], *self.door[2][-2:0:-1]])
        gap = trace(SIDE, [(1.489, SILL), (1.470, SILL - 0.045), (1.452, 0.215)], side)
        gap[0] = front[-1]
        self.sill = open_(gap)
        shoulder = [self.scuttle[corner], *trace(SIDE, [(1.405, 0.958), (1.438, 0.949)], (1.2, 1.6)), front[0]]
        self.shoulder = open_(shoulder)
        self.front_seam = open_(off_arches([self.lamp[outer], *trace(SIDE, curve(FRONT_SEAM, STEP, turn=26)[1:], (0.3, 0.9))]))
        skin.region("fender", [*self.lamp[joint : outer + 1], *self.front_seam[1:], (self.front_seam[-1][0], end[1]), (gap[-1][0], end[1]), *gap[::-1], *self.door[0][::-1][1:], *shoulder[-2:0:-1], *self.flank[::-1]])
        way = self.lamp[outer:] + self.lamp[: inner + 1]
        skin.region("front bumper", [*self.front_seam[::-1], *way[1:], *self.front[1:], (0.0, 0.0), (0.0, end[1]), (self.front_seam[-1][0], end[1])])
        self.chin = open_(off_arches(around(sheet, [(t, chin(t)) for t in FRONT_WAY])))
        skin.region("chin", [*self.chin, (self.chin[-1][0], end[1]), (0.0, end[1]), (0.0, 0.0)])

        # The rear bumper from the lamp's tip and under it, and its black foot.
        tip = self.tail.index(nearest(self.tail, trace(SIDE, [(4.358, 0.815)], (4.1, 4.6))[0]))
        self.back_seam = open_(off_arches([self.tail[tip], *trace(SIDE, crossed(curve(BACK_SEAM, STEP * 1.6, turn=26), {}), (3.6, 4.6))]))
        cross = [part for part in self.off(self.lid, ("tail lamp",))][-1]  # (the lid's edge under the lamps)
        self.lid_foot = cross
        low_end = self.tail.index(nearest(self.tail, cross[0]))
        under = [self.tail[(tip - k) % len(self.tail)] for k in range((tip - low_end) % len(self.tail) + 1)]
        skin.region("rear bumper", [*self.back_seam[::-1], *under[1:], *cross[1:], (end[0], 0.0), end, (self.back_seam[-1][0], end[1])])
        self.foot = open_(off_arches(around(sheet, [(t, FOOT) for t in BACK_WAY])))
        skin.region("foot", [*self.foot, (end[0], 0.0), end, (self.foot[0][0], end[1])])

        names = ("lamp", "tail lamp", "grille", "intake", "pocket", "recess", "daylight", "cowl", "screen", "rear glass", *ARCHES)
        edges = [around(sheet, [(t, z) for t in FRONT_WAY[:-1]]) for z in (0.312, 0.484)]
        edges.append(around(sheet, [(t, 0.565) for t in FRONT_WAY[4:]]))
        edges += [around(sheet, [(t, z) for t in BACK_WAY[1:]]) for z in (0.456, 0.464, 0.560)]
        edges += [around(sheet, [(t, z) for t in BACK_WAY[3:]]) for z in (0.660, 0.752)]
        edges += [around(sheet, [(t, z) for t in BACK_WAY[4:]]) for z in (0.965,)]  # (behind the lamp)
        for k, (row, last) in enumerate(zip(FLANK, FLANK_TO)):
            mine = [q for q in hits.get(k, []) if q[0] < last]
            mine += [(x, row(x)) for x in FLANK_AT if x < last and all(abs(x - q[0]) > 0.05 for q in mine)]
            edges.append(trace(SIDE, sorted(mine), (0.9, 4.6)))
        edges += [trace(SIDE, row, (3.4, 4.4)) for row in PILLAR_FOOT]
        for line in edges:
            for part in self.off(line, names):
                open_(part)
        for along, between_, shares in BENDS:
            for line in self.bend(sheet, along, between_, shares):
                for part in self.off(line, names):
                    open_(part)
        for off in FOLDS:
            for part in self.off(trace(TOP, [(x, float(form.RIDGE(x)) + off) for x in FOLD_AT], (0.0, 1.5)), names):
                open_(true(part))
        for part in self.off(trace(TOP, [(x, float(form.RIDGE(x)) + 0.095) for x in FOLD_AT[3:-1]], (0.0, 1.5)), names):
            open_(part)
        for name in ("intake in", "pocket in", "lamp in", "tail lamp in", "grille in"):
            skin.plain(name)

    @staticmethod
    def mixed(sheet, line):
        """Places of a line round the tail's corner: each point from behind (across, height) or,
        with an "x" before it, from the side (along, height)."""
        return [(sheet.trace(SIDE, [q[1:]], (4.0, 4.9)) if q[0] == "x" else sheet.trace(REAR, [q], TAIL))[0] for q in line]

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if x > 1.22 else "Inside"
        if within("arch0") or within("arch1"):
            return None
        if within("daylight"):
            beside = lambda line: x - car.lerp(line[0][0], line[1][0], (z - line[0][1]) / (line[1][1] - line[0][1]))  # noqa: E731
            piece = "Door.R" if beside(PARTING) < 0 else "RearDoor.R"
            bar = beside(PILLAR[0]) > 0 > beside(PILLAR[1]) or beside(BAR[0]) > 0 > beside(BAR[1]) or beside(SAIL) < 0
            return (piece, "Glass", None) if within("side glass") and not bar else (piece, "Dark", "Trim")
        for name in ("screen", "rear glass"):
            if within(name):
                return "Shell", "Glass" if within(f"{name} in") else "Dark", None
        # (Nobody sees the inside of the lamps' and openings' floors.)
        if within("tail lamp"):
            return "Hatch" if within("lid") else "Shell", "Dark", "Trim"  # (seen from the boot)
        if within("lamp"):
            return "Shell", "Trim" if within("lamp in") else "Dark", None
        if within("lid"):
            return "Hatch", "Paint", "Trim"
        if within("front bumper"):
            if within("grille"):
                return "FrontBumper", "Dark", None
            deep = within("intake") or within("pocket")
            dark = within("intake in") or within("pocket in")
            return "FrontBumper", "Dark" if dark else "Trim" if within("chin") else "Paint", None if deep else "Inside"
        if within("rear bumper"):
            return "RearBumper", "Trim" if within("foot") else "Paint", "Inside"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("cowl"):
            return "Shell", "Dark", "Trim"
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("rear door"):
            return "RearDoor.R", "Paint", "Trim"
        if within("fender"):
            return "Fender.R", "Paint", "Trim" if x > 1.22 else "Inside"  # (beside the cabin's foot)
        if z > 1.25 and a < 0.62:
            return "Shell", "Paint", "Headliner"
        return "Shell", "Paint", cabin


# Tight bends: along which columns or rows; between which rows "u" or columns "v"; at which shares
# of the turn a line of corners lies.
# Rows of corners (from the side) over the C pillar's foot, which turns into the wing there.
PILLAR_FOOT = (
    ((3.80, 1.045), (3.90, 1.050), (4.00, 1.054), (4.10, 1.056)),
    ((3.79, 1.105), (3.88, 1.110), (3.97, 1.113), (4.06, 1.115)),
    ((3.76, 1.170), (3.84, 1.176), (3.92, 1.180)),
)
BENDS = (
    (tuple(range(40, 62, 2)), ("v", (3.0, 5.4)), (0.18, 0.5, 0.82)),
    ((0.0, 1.4, 2.8, 4.2, 5.6, 7.0, 8.2, 9.4), ("u", (69.0, 77.0)), (0.22, 0.5, 0.78)),
)
# Rows of corners along the bonnet's folds: at these x, so far beside the fold; and one more half way
# to the bonnet's outer edge.
FOLD_AT = (0.17, 0.27, 0.40, 0.52, 0.66, 0.80, 0.94, 1.06)
FOLDS = (-0.014, 0.001, 0.030)


def rough(uv):
    """How far apart the corners lie: wider on roof and glass, closer on the bumpers' corners."""
    u, v = uv
    if v < 3.2 and 37 < u < 72:
        return 2.2
    if 4 < v < 6.6 and 39 < u < 62:  # (the side glass)
        return 2.2
    if (2 < u < 24 and 5 < v < 13) or (62 < u < 100 and 4 < v < 14):
        return 0.9
    return 1.0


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
    kept = []
    for t, kind in zip(tris, kinds):
        if kind and where[list(t), 1].max() > 0:  # (not what lies all on the middle)
            kept.append(t)
            # (Three corners in a line: left out, `weld` mends its neighbours.)
            p, q, r = np.round(where[list(t)], 3)
            if np.linalg.norm(np.cross(q - p, r - p)) >= 2 * car.GRAIN:
                pieces.mesh(kind[0]).face([P(*where[i]) for i in t], kind[1], kind[2], skin=True)
    openings = [((AXLES[k], HUB), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [pieces.mesh("Fender.R"), None])
    # The engine room's rear wall, and from it the shelf under the windscreen's foot.
    x, high = 1.396, 0.900
    pieces.face("Shell", [P(x, 0, 0.152), P(x, 0.69, 0.152), P(x, 0.80, 0.235), P(x, 0.865, 0.45), P(x, 0.865, 0.74), P(x, 0.80, high), P(x, 0, high)], (0, 1, 0), "Inside", "Trim")
    foot = [(1.242, 0.0, 0.984), (1.263, 0.40, 0.972), (1.297, 0.58, 0.955), (1.352, 0.74, 0.920)]
    back = [(x, 0.0, high), (x, 0.40, high), (x, 0.58, high), (x, 0.80, high)]
    for p, q, r, s in zip(foot, foot[1:], back[1:], back):
        pieces.face("Shell", [P(*c) for c in (p, q, r, s)], (0, 0, -1), "Inside", "Trim")
    return made


# --- Details -----------------------------------------------------------------------------------


REAR_CORNER = ((-0.7071, 0.7071, 0), (0, 0, 1), (0.7071, 0.7071, 0))


def seams(w):
    b, trace = w.made, w.sheet.trace
    names = ("tail lamp",)
    w.seam("Bonnet", b.front, 0.007)
    w.seam("Bonnet", b.flank)
    for line in b.door:
        w.seam("Door.R", line)
    for line in b.rear_door:
        w.seam("RearDoor.R", line)
    w.seam("Fender.R", b.front_seam, 0.005)
    w.seam("Fender.R", b.sill, 0.005)
    w.seam("Fender.R", b.shoulder, 0.004)
    w.seam("Hatch", b.lid_front, 0.006)
    for line in b.off(b.lid, names):
        w.seam("Hatch", line, 0.006)
    w.seam("RearBumper", b.back_seam, 0.005)
    # The gutters along the roof, from the windscreen to the rear glass.
    w.seam("Shell", trace(TOP, curve([(2.076, 0.584), (2.300, 0.574), (2.700, 0.568), (3.100, 0.560), (3.420, 0.547), (3.560, 0.535)], 0.18), (1.9, 3.7)), 0.007, 0.0018)
    # The chrome line round the side windows, on the doors' frames.
    ring = [q for p, r in zip(b.frame, [*b.frame[1:], b.frame[0]]) for q in ((p, tuple(car.lerp(p[k], r[k], 0.5) for k in (0, 1))) if math.dist(p, r) > 0.13 else (p,))]
    line = inset(ring, 0.0070)
    beside = lambda q: q[0] - car.lerp(PARTING[0][0], PARTING[1][0], (q[1] - PARTING[0][1]) / (PARTING[1][1] - PARTING[0][1]))  # noqa: E731
    for piece, way in (("Door.R", -1), ("RearDoor.R", 1)):
        mine = [way * beside(q) > 0 for q in line]
        first = next(i for i in range(len(line)) if mine[i] and not mine[i - 1])
        run = []
        for i in range(len(line)):
            q = line[(first + i) % len(line)]
            if way * beside(q) <= 0:
                break
            run.append(q)
        for end, step in ((0, line[first - 1]), (len(run), line[(first + len(run)) % len(line)])):
            q = run[0] if not end else run[-1]
            t = (way * 0.002 - beside(q)) / (beside(step) - beside(q))
            run.insert(end, tuple(car.lerp(q[k], step[k], t) for k in (0, 1)))
        w.seam(piece, trace(SIDE, run, (0.9, 3.95)), 0.0125, 0.0042, "Metal")
    # The fuel flap on the left, the towing eye's cap on the right of the rear bumper. (Few corners:
    # the model's middle has to stay the car's.)
    cap(w, "Shell", SIDE, car.rounded(3.955, 4.120, 0.800, 0.930, (0.028,) * 4, 1), (3.7, 4.4), -1)
    cap(w, "RearBumper", REAR, car.rounded(0.505, 0.570, 0.475, 0.540, (0.012,) * 4, 1), TAIL, 1)


def cap(w, piece, view, line, near, side):
    """A lid's outline on one side of the car only (`side` -1 the left)."""
    rings = []
    for outline in (line, inset(line, 0.0045)):
        places = w.sheet.trace(view, outline, near)
        rings.append([P(x, side * a, z) for x, a, z in w.sheet(places) + w.sheet.normal(places) * 0.0020])
    out = Vector(P(0, side, 0)) - Vector(P(0, 0, 0)) if view is SIDE else Vector(P(1, 0, 0)) - Vector(P(0, 0, 0))
    for i in range(len(line)):
        j = (i + 1) % len(line)
        face = [Vector(rings[0][i]), Vector(rings[1][i]), Vector(rings[1][j]), Vector(rings[0][j])]
        w.pieces.whole(piece).face(face if car.normal(face).dot(out) > 0 else face[::-1], "Dark")


def head_lamps(w):
    """In each swept-back housing of bright metal, from its dark inner tip: the main beam's round
    bowl, a small amber lamp, the projector in its ring, the ribbed clear side lamp round the corner."""
    mesh = w.pieces.mesh("Shell")
    out = np.array((-0.72, 0.66, 0.16))
    on = lambda outline, back: w.at(CORNER, outline, NOSE, INWARDS, back)  # noqa: E731
    edge = inset(lens_line(), 0.0045)
    upright = lambda r: span(edge, r)  # noqa: E731
    # The housing's bright floor, high at its foot and top, hollow between.
    columns = (0.440, 0.500, 0.580, 0.660, 0.740, 0.800)
    rows = []
    for r in columns:
        low, high = upright(r)
        line = [(r, car.lerp(low, high, t)) for t in (0.0, 0.16, 0.86, 1.0)]
        rows.append([on([q], back)[0] for q, back in zip(line, (0.016, 0.034, 0.034, 0.014))])
    for p, q in zip(rows, rows[1:]):
        for i in range(3):
            w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], "Metal", out)
    low, high, tip = on([(0.4400, 0.625), (0.4400, 0.721), (0.351, 0.609)], 0.016)
    deep = on([(0.4400, 0.668)], 0.034)[0]
    for face in ([low, deep, tip], [deep, high, tip]):
        w.face(mesh, face, "Metal", out)
    side = (0.66, 0.72, 0.0)
    for spot, r, steps, tone in (
        ((0.543, 0.683), 0.0445, ((1.0, 0.0, "Metal"), (1.0, 0.018, "Metal"), (0.90, 0.020, "Metal"), (0.50, 0.002, "Metal")), "HeadLamp"),
        ((0.633, 0.690), 0.0340, ((1.0, 0.002, "Metal"), (0.97, 0.014, "Metal"), (0.86, 0.010, "Metal")), "Indicator"),
        ((0.722, 0.704), 0.0410, ((1.0, 0.0, "Metal"), (1.0, 0.020, "Metal"), (0.88, 0.022, "Trim"), (0.76, 0.008, "Trim")), "HeadLamp"),
    ):
        middle = on([spot], 0.027)[0]
        w.bowl(mesh, middle, out, side, tuple((r * share, ahead, tone_) for share, ahead, tone_ in steps), 10 if r > 0.0345 else 9, tone)
    # The side lamp: clear bars between bright ribs.
    ribs = [0.780, 0.848, 0.914, 0.966]
    for k in range(4):
        a, b = 2 * k / 8, (2 * k + 1.10) / 8
        for r0, r1 in zip(ribs, ribs[1:]):
            quads = []
            for r in (r0, r1):
                low, high = upright(r)
                quads.append(on([(r, car.lerp(low, high, 0.05 + 0.92 * s)) for s in (a, b, (2 * k + 2) / 8)], 0.008))
                quads[-1][2] -= -np.array(INWARDS) * 0.010
            w.face(mesh, [quads[0][0], quads[1][0], quads[1][1], quads[0][1]], "HeadLamp", out)
            w.face(mesh, [quads[0][1], quads[1][1], quads[1][2], quads[0][2]], "Metal", out)
    low, high = upright(0.780)
    w.face(mesh, [*on([(0.780, low + 0.002), (0.780, high - 0.002)], 0.006), *on([(0.772, high), (0.772, low)], 0.040)], "Metal", (-1, -0.6, 0))


def lamp_carriers(w):
    """What holds a head lamp with the panels off: a plate behind it and a leg down to the frame rail."""
    mesh = w.pieces.mesh("Shell")
    plate = []
    for a in (0.36, 0.48, 0.60, 0.71, 0.80):
        x = float(w.sheet(w.sheet.trace(FRONT, [(a, 0.690)], NOSE))[0][0]) + 0.070
        plate.append(section(x, a, 0.600, [(0.018, 0), (0, 0), (0, 0.110), (0.018, 0.110)]))
    car.solid(mesh, plate, "Trim")
    x = float(w.sheet(w.sheet.trace(FRONT, [(0.530, 0.690)], NOSE))[0][0]) + 0.088
    car.solid(mesh, [section(x, a, 0.440, [(0.024, 0), (0, 0), (0, 0.240), (0.024, 0.240)]) for a in (0.505, 0.555)], "Trim")


def tail_lamps(w):
    """Each lamp in two halves, on the lid and beside it, red glass sunk in a dark frame, round lamps
    standing in it: innermost the reversing lamp on the right, the fog lamp on the left, tail and brake
    lamps, the amber indicator by the tip."""

    def turned(places):
        """Places as (how far round from the middle behind, height)."""
        x, a, z = w.sheet(places).T
        return list(zip((form.END - form.outside(x, a)[1]).tolist(), z.tolist()))

    edge = inset(turned(w.made.tail), 0.0060)
    lid = sorted(turned(w.made.lid), key=lambda q: q[1])
    seam = lambda up: float(np.interp(up, [q[1] for q in lid], [q[0] for q in lid]))  # noqa: E731
    first, last = min(q[0] for q in edge) + 0.0015, max(q[0] for q in edge) - 0.0015
    low, high = min(q[1] for q in edge), max(q[1] for q in edge)
    halves = (
        ("Hatch", lambda up: (first, seam(up) - 0.0040), (0.0, 0.10, 0.26, 0.55, 0.96, 1.0), ("TailLight",) * 5),
        ("Shell", lambda up: (seam(up) + 0.0040, last), (0.0, 0.03, 0.18, 0.34, 0.50, 0.64, 0.80, 1.0), ("TailLight",) * 3 + ("Indicator",) * 2 + ("TailLamp",) * 2),
    )
    for piece, between, columns, tones in halves:
        mesh = w.pieces.mesh(piece)
        rows = []
        for share in columns:
            line = []
            for s in (0.0, 0.16, 0.84, 1.0):
                up = car.lerp(high, low, s)
                for _ in range(3):  # (as high as the lamp is there)
                    v = min(max(car.lerp(*between(up), share), first), last)
                    z0, z1 = span(edge, v)
                    up = car.lerp(z1, z0, s)
                line.append((form.END - v, up))
            places = around(w.sheet, line)
            p, n = w.sheet(places), w.sheet.normal(places)
            rows.append((p - n * np.array([0.010, 0.0045, 0.0110, 0.012])[:, None], n))
        for (p, n), (q, _), tone in zip(rows, rows[1:], tones):
            for i in range(3):
                w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], tone if i == 1 or tone == "Indicator" else "TailLamp", n[i])

    def lamp(mesh, d, up, r, steps, tone, side=1):
        (place,) = around(w.sheet, [(form.END - d, up)])
        p, n = w.sheet([place])[0] * (1, side, 1), w.sheet.normal([place])[0] * (1, side, 1)
        w.bowl(mesh, p, n, np.cross(n, (0, 0, 1.0)), tuple((r * share, ahead, tone_) for share, ahead, tone_ in steps), 10, tone)

    ringed = ((1.0, -0.010, "Metal"), (0.97, 0.004, "Metal"), (0.80, 0.0015, "Metal"))
    plain = ((1.0, -0.010, "TailLamp"), (0.96, 0.004, "TailLamp"), (0.78, 0.0015, "TailLamp"))
    whole, shell, hatch = w.pieces.whole("Hatch"), w.pieces.mesh("Shell"), w.pieces.mesh("Hatch")
    for side, tone in ((1, "ReverseLamp"), (-1, "RearFog")):
        lamp(whole, 0.418, 0.869, 0.046, ringed, tone, side)
    lamp(hatch, 0.518, 0.869, 0.044, plain, "TailBrake")
    lamp(shell, 0.645, 0.868, 0.046, plain, "TailBrake")


def bar(w, rows, tone, whole):
    """A closed bar across the car: at each place a ring of points round it."""
    across_car(w.pieces.whole(whole), [[P(*q) for q in ring] for ring in rows], tone)


def front_details(w):
    mesh = w.pieces.mesh("FrontBumper")
    on = lambda line, back: w.at(FRONT, line, NOSE, BEHIND, back)  # noqa: E731
    # The grille's bright frame: a broad bar over it, a narrow one down round its point.
    line = filleted(GRILLE, 0.17, turn=45)
    split = min(range(len(line)), key=lambda i: math.dist(line[i], (0.331, 0.722)))
    for part, wide, stand in ((line[: split + 1], 0.029, 0.010), (line[: split - 1 : -1], 0.0145, 0.006)):
        inner = half_inset(line, wide)
        inner = inner[: split + 1] if part[0] == line[0] else inner[: split - 1 : -1]
        rows = []
        for q, r in zip(part, inner):
            mid = [car.lerp(q[k], r[k], 0.5) for k in (0, 1)]
            ring = [on([q], 0.004)[0], on([[car.lerp(q[k], mid[k], 0.4) for k in (0, 1)]], -stand)[0], on([[car.lerp(r[k], mid[k], 0.4) for k in (0, 1)]], -stand)[0], on([r], 0.010)[0]]
            if q[0] < 1e-6:
                ring = [np.array((x, 0.0, z)) for x, _, z in ring]
            rows.append(ring)
        bar(w, rows, "Metal", "FrontBumper")
    # Its slats, each a broad face looking up and a narrow one down.
    shape = half_inset(line, 0.012)
    for z in (0.692, 0.662, 0.632):
        half = max(q[0] + (r[0] - q[0]) * (z - q[1]) / (r[1] - q[1]) for q, r in zip(shape, shape[1:]) if (q[1] - z) * (r[1] - z) < 0)
        rows = [on([(half * s, z + dz) for s in (0.0, 0.34, 0.67, 1.0)], back) for dz, back in ((0.012, 0.034), (-0.004, 0.014), (-0.008, 0.030))]
        for i in range(3):
            w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Trim", (-1, 0, 1))
            w.face(mesh, [rows[1][i], rows[1][i + 1], rows[2][i + 1], rows[2][i]], "Trim", (-1, 0, -1))
    # The bars in the intake, the fog lamps in their pockets.
    for z, half in ((0.388, 0.318), (0.352, 0.306)):
        rows = [on([(half * s, z + dz) for s in (0.0, 0.5, 1.0)], 0.030) for dz in (-0.006, 0.006)]
        for i in range(2):
            w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Trim", AHEAD)
    for a in (0.115, 0.235):
        w.face(mesh, on([(a - 0.005, 0.330), (a + 0.005, 0.330), (a + 0.005, 0.440), (a - 0.005, 0.440)], 0.036), "Trim", AHEAD)
    middle = w.at(FRONT, [(0.583, 0.392)], NOSE, (0.9, -0.4, 0), 0.034)[0]
    w.bowl(mesh, middle, (-0.94, 0.34, 0), (0.34, 0.94, 0), ((0.047, -0.008, "Trim"), (0.043, 0.020, "Metal"), (0.037, 0.022, "Metal"), (0.029, 0.008, "Metal")), 9, "FogLamp")
    # The number plate, blank, hung before the intake's upper edge; the wipers.
    surface.plate(w.sheet, P, mesh, FRONT, 0.404, 0.514, 0.260, 0.014, NOSE)
    shell = w.pieces.whole("Shell")
    on_glass = lambda x, a: float(w.sheet(w.sheet.trace(TOP, [(x, abs(a))], (0.9, 2.1)))[0][2]) + 0.010  # noqa: E731
    for line in (((-0.590, 1.375), (-0.42, 1.302), (-0.20, 1.265), (0.05, 1.252)), ((0.09, 1.240), (0.33, 1.258), (0.55, 1.335))):
        half = car.Mesh()
        for (a0, x0), (a1, x1) in zip(line, line[1:]):
            points = [(x0, a0), (x0 + 0.017, a0), (x1 + 0.017, a1), (x1, a1)]
            w.face(half, [(x, a, on_glass(x, a)) for x, a in points], "Dark", (0, 0, 1))
        for face in half.faces:
            shell.face([half.verts[i] for i in face], "Dark")


def rear_details(w):
    # The plate in its hollow, blank; behind the glass's foot the third brake lamp; the reflectors.
    surface.plate(w.sheet, P, w.pieces.mesh("Hatch"), REAR, 0.806, 0.916, 0.260, -0.008, TAIL)
    w.lay("Shell", TOP, [(4.226, 0.0), (4.224, 0.130), (4.246, 0.130), (4.248, 0.0)], "BrakeLamp", 0.0030, (4.0, 4.4))
    strip(w, "RearBumper", w.sheet.trace(REAR, [(a, 0.422) for a in (0.330, 0.345, 0.390, 0.440, 0.480, 0.495)], TAIL), 0.0120, 0.0050, tone="TailLamp")


def handles(w):
    """The handles: a bright bow over a dark hollow, on the crease."""
    for piece, x0, z0, slope, near in (("Door.R", 2.318, 0.904, 0.045, (2.0, 2.65)), ("RearDoor.R", 3.330, 0.956, 0.035, (2.9, 3.8))):
        door = w.pieces.mesh(piece)
        hollow = [(x, z + slope * (x - x0)) for x, z in car.rounded(x0 + 0.070, x0 + 0.185, z0 - 0.028, z0 + 0.027, (0.027,) * 4, 3)]
        w.lay(door, SIDE, hollow, "Dark", 0.0020, near)
        rings = []
        for dx, out, half in ((0.0, 0.004, 0.0060), (0.022, 0.022, 0.0165), (0.125, 0.031, 0.0195), (0.228, 0.024, 0.0165), (0.252, 0.004, 0.0060)):
            x, z = x0 + dx, z0 + slope * dx
            a = float(w.sheet(w.sheet.trace(SIDE, [(x, z)], near))[0][1])
            rings.append([P(x, a + o, z + dz) for o, dz in ((out - 0.014, half * 0.8), (out - 0.002, half), (out + 0.003, 0), (out - 0.002, -half), (out - 0.014, -half * 0.8))])
        car.solid(door, rings, "Metal")


# The driver's eye (the chassis' `eye`, by its place behind the front wheels): x, a, z; the driver
# sits on the left.
EYE = Vector((2.336, -0.38, 1.12))
CONVEX = (25, 50)
DOOR_GLASS = (0.092, 0.056)
MIRROR_AT = (1.630, 0.920, 1.040)


def mirrors(w):
    pod = ((0.124, 0.10, 0.10), (0.114, 0.60, 0.58), (0.076, 0.94, 0.90), (0.034, 1.08, 1.07), (0.000, 1.10, 1.10))
    foot = ((1.520, 0.775, 0.975, 0.046, 0.024), (1.545, 0.822, 0.985, 0.042, 0.020), (1.575, 0.862, 1.008, 0.038, 0.020))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.725, 0.905), pod, foot, 3.3, "Paint", 10)
    up = lambda x: float(w.sheet(w.sheet.trace(TOP, [(x, 0.0)], (1.2, 3.2)))[0][2])  # noqa: E731
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.58, Vector((3.93, 0.0, 1.19)), (0.110, 0.030), (0.012, 0.01, 0.01))


# --- The parts a stock car hasn't ------------------------------------------------------------


def boot_lip(w):
    """The small spoiler on the boot lid's edge (the 2.4's sporting look): the lid carried on a
    little upwards."""
    rings = []
    for a, high in ((0.0, 0.034), (0.22, 0.034), (0.40, 0.031), (0.50, 0.027), (0.555, 0.020), (0.582, 0.010)):
        edge = w.sheet(w.sheet.trace(REAR, [(a, 1.040)], TAIL))[0]
        on = lambda d: w.sheet(w.sheet.trace(TOP, [(edge[0] - d, a)], (4.1, 4.9)))[0]  # noqa: B023, E731
        front, mid = on(0.100), on(0.045)
        rings.append([P(*q) for q in (front - (0, 0, 0.004), front + (0, 0, 0.001), mid + (0, 0, 0.45 * high), (edge[0] + 0.002, a, mid[2] + high), (edge[0] + 0.012, a, mid[2] + high - 0.006), (edge[0] + 0.0045, a, 1.036), (edge[0] - 0.012, a, 1.030))])
    across_car(w.pieces.whole("RearSpoiler"), rings, "Paint")


# The widebody flares (as `shrike.py`'s): their section, out from the arch's edge and from the body.
FLARE = [(0.110, -0.003), (0.066, 0.011), (0.022, 0.036), (0.0, 0.043), (-0.008, -0.004)]


def wide_body(w):
    """Flares for wider wheels, running out smoothly onto the body."""

    def side_at(x, z):
        side = float(w.sheet(w.sheet.trace(SIDE, [(x, z)], (x - 0.4, x + 0.4)))[0][1])
        # (Behind the wheel it ends inside the tail's black foot.)
        return side - (min(max(FOOT + 0.03 - z, 0.0), 0.05) if x > AXLES[1] else 0.0)

    for axle, mesh in ((0, w.pieces.stand_in("WideFender.R", "Fender.R")), (1, w.pieces.mesh("RearFlare.R"))):
        car.flare(mesh, P, side_at, (AXLES[axle], HUB), ARCH_R[axle] + 0.003, FLARE, 3, (0.265, 0.350)[axle], None, lambda t: car.smooth(min(t, 1 - t) / 0.30), 16)


def add_ons(w):
    sheet = w.sheet
    # The front lip: the bumper carried on downwards in a thin blade, from arch to arch.
    rings = []
    for t in (*FRONT_WAY[:-2], at(0.50), at(0.565)):
        (x, a), (n0, n1) = (q[0] for q in form.on_plan(np.array([t])))
        top = chin(t)
        side = float(form.inset(np.array([t]), np.array([top - 0.03]))[0])
        s = 1.0 if t < at(0.45) else 0.6
        rings.append([P(x + n0 * (d - side), max(a + n1 * (d - side), 0) if t else 0.0, z) for d, z in ((-0.008, top + 0.004), (0.012, top - 0.004), (0.030 * s, 0.196), (-0.05, 0.192))])
    across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The wing: an aerofoil on two stands on the boot lid.
    mesh = w.pieces.whole("RearWing")
    x0, zt, span_, chord, lift = 4.480, 1.070, 0.64, 0.24, 0.190
    foil = [(chord, 0.024), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.028)]
    car.solid(mesh, [section(x0, a, zt + lift, foil) for a in (-span_, -span_ / 2, 0, span_ / 2, span_)], "Paint")
    for side in (-1, 1):
        stand = [(0.140, -0.020), (0.0, -0.020), (0.030, lift * 0.5), (0.05, lift + 0.01), (0.11, lift + 0.012), (0.120, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.42 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.05), (chord + 0.03, 0.06)]
        car.solid(mesh, [section(x0, side * span_ + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.02, 4.755, 0.235, 0.376
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.44, 0.44)], "Paint")
    for a in (-0.39, -0.13, 0.13, 0.39):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.080), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # Blades under the sills, from arch to arch.
    rings = []
    for x in (1.392, 1.60, 1.95, 2.30, 2.65, 3.00, 3.322):
        a = float(sheet(sheet.trace(SIDE, [(x, 0.262)], (1.0, 3.7)))[0][1])
        rings.append([P(x, a + da, z) for da, z in ((-0.060, 0.176), (0.004, 0.172), (0.022, 0.182), (0.018, 0.228), (0.003, 0.274), (-0.020, 0.274))])
    car.solid(w.pieces.mesh("SideSkirt.R"), rings, "Paint")


PARTS = (seams, head_lamps, lamp_carriers, tail_lamps, front_details, rear_details, handles, mirrors, boot_lip, wide_body, add_ons)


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
