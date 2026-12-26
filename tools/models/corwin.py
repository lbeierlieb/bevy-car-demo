"""The Corwin: a sixties front-engine, rear-drive 2+2 fastback, closely resembling the first-generation
American pony car's fastback of the model year 1965 (proportions from its published dimensions, dimension
drawings and photographs): a long bonnet, its lip leaning forward over a hollow face, a wide mouth in a
bright surround with a bar across it, round head lamps at the ends with three gills beside each, slim
chrome bumpers standing off the body, a crease from the lamp along the side over a cove that ends in a
scoop ahead of the rear wheel, the roof falling in one line to a short deck, louvres in its rear pillars, a
hollow tail panel with lamps of three upright bars. No badges, lettering or copied wheels.

    tools/models/build.sh corwin

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said by
formulas in `corwin_form.py` (change the shape there); the rows here only say where the sheet's lines
run. What one sees is drawn as lines in a view and cut into it (`Body`). The chrome
(bumpers, overriders, the mouth's surround, the windows' frames, gutters, mirrors) is solids of its own
standing on it.

Coordinates while building: x from the nose (the front bumper's face), a across to the right, z up; `P`
turns them into Blender's.
"""

import copy
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import carving  # noqa: E402
import numpy as np  # noqa: E402

import corwin_form as form  # noqa: E402
import surface  # noqa: E402
from mathutils import Vector  # noqa: E402
from carving import Skin, across_car, followed, strip  # noqa: E402
from curves import rounded  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/corwin/chassis.ron`): the factory's wheels.
LENGTH = 4.61
FRONT_OVERHANG = 0.81
WHEELBASE = 2.74
TRACK = (1.43, 1.43)
RADIUS = (0.3213, 0.3213)  # 205/70 R14
TIRE_WIDTH = (0.205, 0.205)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUB = 0.3213
ARCH_AT = (AXLES[0] + 0.010, AXLES[1] + 0.012)  # the openings' middles
ARCH_R = (0.371, 0.371)
LIP = (0.0105, 0.0105)  # how far the arches' lips stand out, front and rear
SWELL = (0.026, 0.036)  # whole up to so far outside the opening, gone at this
WELL_CLEARANCE = (0.12, 0.03)  # inside the wheels: the front ones steer
# The floor between the wheels: the chassis' `floor`, and how far out it's flat (x, a).
PAN = (0.150, [(0.62, 0.44), (1.19, 0.44), (1.24, 0.70), (3.14, 0.70), (3.19, 0.56), (3.24, 0.56)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards. Along the cabin: 4 the roof's edge, 5 the side
# glass's top, 7 its foot, 8 the shoulder, 11 and 12 over and under the side's crease, 18 the sill. On the
# bonnet and the deck 7 is the wings' ridge. The rows run round the nose, over the car and round the tail,
# their outer ends fanned into the wheels' openings.

COLUMNS = 19
AROUND = [0.0, 0.11, 0.22, 0.33, 0.43, 0.485, 0.54, 0.60, 0.67, 0.735, 0.79, 0.84, 0.89, 0.945, 1.00, 1.06, 1.125, 1.19, 1.26]  # metres along the plan
WIDE = [0.0, 0.19, 0.36, 0.50, 0.61, 0.665, 0.715, 0.765, 0.815, 0.865, 0.915, 0.965, 1.015, 1.065, 1.11, 1.15, 1.19, 1.225, 1.26]  # (as the deck's rows lie)
SPOKE = 0.24  # the fans end this far from the wheels' middles
# Heights of the columns 7 and 8 along the car; 10 to 12 follow the crease.
FEET = form.Curve([(1.40, 0.907), (1.70, 0.909), (2.20, 0.912), (2.70, 0.915), (2.95, 0.920), (3.10, 0.936), (3.25, 0.958), (3.45, 0.966), (3.70, 0.956), (4.00, 0.935)], flat=True)


def height(k, x):
    """The height of column `k`, 7 to 12, at `x` along the side."""
    foot, ridge, crease = float(FEET(x)), float(form.RIDGE(x)), float(form.CREASE(x))
    if k == 7:
        return foot
    return (ridge - 0.012, car.lerp(ridge - 0.012, crease + 0.020, 0.52), crease + 0.020, crease - 0.020, crease - 0.110)[k - 8]


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return ARCH_AT[axle] + reach * c, HUB + reach * s


def round_end(shape, middle, corner, degrees, behind=False, wide=0.0):
    """A row round the nose (or the tail), found on the shape from outside: from height `middle`
    over `corner` into the wheel's opening; `wide`: how much its columns lie as the deck's."""
    axle = 1 if behind else 0
    x1, z1 = spoke(axle, degrees)
    t1 = float(form.at(x1))
    t = (np.array(AROUND) * (1 - wide) + np.array(WIDE) * wide) / AROUND[-1]
    first, last = (form.END, t1) if behind else (0.0, t1)
    t = first + (last - first) * t
    k = np.arange(COLUMNS)
    z = middle + (corner - middle) * form.smooth((k - 3) / 5.0)
    z = z + (z1 - z) * form.smooth((k - 9) / 9.0)
    p, n = form.on_plan(t)
    if behind:  # (its foot leans far forward: seen from a place inside, or the corner's rays would miss it)
        way = p - np.stack([np.minimum(3.90, p[:, 0] - 0.15), 0.6 * p[:, 1]], axis=1)
        n = n + (way / np.linalg.norm(way, axis=1)[:, None] - n) * form.smooth((0.56 - z) / 0.16)[:, None]
        n = n / np.linalg.norm(n, axis=1)[:, None]
    # (The first crossing from outside: steps, then halves.)
    where = lambda s: np.stack([p[:, 0] - n[:, 0] * s, p[:, 1] - n[:, 1] * s, z], axis=1)  # noqa: E731
    steps = np.linspace(-0.06, 0.45, 103)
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
        for k, z in ((13, 0.500), (14, 0.440), (15, 0.385), (16, 0.330), (17, 0.280)):
            out[k] = x8 + (sill[0] - x8) * (z12 - z) / (z12 - sill[1]), 0, z
        out[18] = sill[0], 0, sill[1]
        out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])
        return
    # (Beside the sills the fans end lower, so that the openings' feet are on the sheet.)
    beside = math.sin(math.radians(degrees)) < 0.1
    x1, z1 = spoke(axle, degrees, 0.31 if beside else SPOKE)
    for k in range(13, 19):
        t = (k - 12) / 6
        out[k] = x12 + (x1 - x12) * t, 0, z12 + (z1 - z12) * t
    out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])


def over_end(x_middle, crest, degrees, shape, behind=None):
    """A row over the bonnet (or the deck, `behind`: how far on to the tail, whose rows fall otherwise):
    `crest`, column 7's place (x, a) on the ridge."""
    out = np.zeros((COLUMNS, 3))
    xc, ac = crest
    fold = float(form.BROW(x_middle + 0.05)) / ac
    shares = (0.0, 0.25, 0.47, 0.65, 0.80, 0.87, 0.935, 1.0) if behind is not None else (0.0, 0.5 * fold, fold - 0.03, *(fold + (1 - fold) * t for t in (0.10, 0.34, 0.58, 0.80)), 1.0)
    for k, share in enumerate(shares):
        a = ac * share
        x = x_middle + (xc - x_middle) * share**2.2
        out[k] = x, a, float(form.top(x, a))
    x8, high = out[7][0] + (0.012 if behind is None else -0.012), out[7][2]
    x1, z1 = spoke(0 if behind is None else 1, degrees)
    for k in range(8, 19):  # (falling over the wing's side)
        t = (k - 7) / 11
        out[k] = x8 + (x1 - x8) * t ** (1 - 0.30 * (behind or 0.0)), 0, high + (z1 - high) * car.lerp(t**0.95, float(form.smooth((k - 7.5) / 10.5)), behind or 0.0)
    out[8:, 1] = shape.beside(np.clip(out[8:, 0], 0.30, 4.46), out[8:, 2])
    return out


def over_cabin(x_middle, xc, degrees, axle, sill, shape):
    """A row over the cabin: from the middle to where roof and side meet at `xc`, down the side."""
    out = np.zeros((COLUMNS, 3))
    lo, hi = 0.80, 1.40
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
    a = ae - 0.018
    out[4] = xc, a, max(float(form.roof(xc, a)), float(form.top(xc, a)))
    for k, t in ((5, 0.10), (6, 0.50), (7, 1.0)):
        z = ze + (min(foot, ze - 0.012) - ze) * t
        out[k] = xc, float(form.glass(xc, z)), z
    down(out, xc, degrees, axle, sill, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cabin, the deck, the tail."""
    out, parts = [], {}
    low = [(0.328, 0.370), (0.343, 0.383), (0.362, 0.397), (0.384, 0.414), (0.411, 0.432), (0.440, 0.451), (0.470, 0.478), (0.500, 0.505), (0.525, 0.528), (0.545, 0.547), (0.560, 0.562), (0.575, 0.577), (0.592, 0.593), (0.612, 0.613), (0.636, 0.636), (0.664, 0.664), (0.694, 0.694), (0.722, 0.722), (0.746, 0.747), (0.764, 0.765), (0.776, 0.778)]
    for i, (z, corner) in enumerate(low):
        out.append(round_end(shape, z, corner, 187 - 62 * (i / (len(low) - 1))))
    parts["bonnet"] = len(out)
    nose = [(0.050, 0.150, 0.735, 120), (0.066, 0.172, 0.752, 116), (0.092, 0.205, 0.762, 112), (0.130, 0.250, 0.769, 107), (0.180, 0.305, 0.773, 101), (0.245, 0.370, 0.775, 95), (0.330, 0.450, 0.777, 88), (0.430, 0.545, 0.777, 81), (0.545, 0.650, 0.777, 74), (0.670, 0.765, 0.777, 67), (0.800, 0.885, 0.777, 59), (0.930, 1.005, 0.777, 51), (1.060, 1.120, 0.777, 43), (1.185, 1.235, 0.777, 34), (1.305, 1.345, 0.777, 24), (1.415, 1.450, 0.777, 11)]
    for x, xc, ac, deg in nose:
        out.append(over_end(x, (xc, ac), deg, shape))
    parts["cabin"] = len(out)
    front = [(1.510, 1.545, -4), (1.570, 1.630, -18)]
    for x, xc, deg in front:
        out.append(over_cabin(x, xc, deg, 0, None, shape))
    sides = [(1.625, 1.705, 1.300), (1.690, 1.780, 1.440), (1.775, 1.860, 1.600), (1.870, 1.945, 1.760), (1.960, 2.030, 1.910), (2.030, 2.100, 2.040), (2.090, 2.160, 2.140), (2.165, 2.220, 2.220), (2.270, 2.310, 2.315), (2.410, 2.430, 2.430), (2.560, 2.560, 2.550), (2.700, 2.690, 2.670), (2.830, 2.815, 2.780), (2.950, 2.930, 2.880), (3.060, 3.030, 2.970), (3.150, 3.115, 3.060), (3.230, 3.190, 3.120)]
    for x, xc, x18 in sides:
        out.append(over_cabin(x, xc, None, 0, (x18, 0.227), shape))
    for x, xc, deg in [(3.310, 3.265, 198), (3.390, 3.340, 176), (3.470, 3.415, 154), (3.555, 3.490, 134), (3.640, 3.565, 118), (3.725, 3.640, 105), (3.805, 3.715, 94), (3.880, 3.790, 84), (3.945, 3.860, 75)]:
        out.append(over_cabin(x, xc, deg, 1, None, shape))
    parts["boot"] = len(out)
    boot = [(4.005, 3.930, 0.763, 68), (4.080, 4.015, 0.764, 62), (4.165, 4.110, 0.764, 57), (4.255, 4.210, 0.763, 53), (4.340, 4.310, 0.760, 50), (4.410, 4.395, 0.756, 48), (4.460, 4.455, 0.752, 46.5), (4.495, 4.492, 0.749, 45)]
    for i, (x, xc, ac, deg) in enumerate(boot):
        out.append(over_end(x, (xc, ac), deg, shape, i / (len(boot) - 1)))
    parts["tail"] = len(out)
    tail = [(0.852, 0.880, 43.5), (0.842, 0.866, 42.5), (0.830, 0.850, 41.5), (0.815, 0.830, 40), (0.795, 0.806, 38), (0.770, 0.778, 36), (0.742, 0.747, 33.5), (0.710, 0.713, 31), (0.676, 0.678, 28), (0.642, 0.643, 25), (0.612, 0.612, 22), (0.588, 0.588, 19.5), (0.567, 0.567, 17), (0.545, 0.545, 14.5), (0.520, 0.520, 12), (0.492, 0.492, 9), (0.464, 0.464, 7), (0.436, 0.436, 5), (0.410, 0.410, 3), (0.386, 0.386, 1), (0.370, 0.372, -0.7), (0.357, 0.361, -2.2), (0.346, 0.352, -3.5)]
    for z, zc, deg in tail:
        out.append(round_end(shape, z, zc, deg, True, float(form.smooth((z - 0.60) / 0.22))))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net, parts


def swell(points, normals):
    """The arches' lips stand out of the sides."""
    out = points.copy()
    for axle in (0, 1):
        r = np.hypot(points[:, 0] - ARCH_AT[axle], points[:, 2] - HUB) - ARCH_R[axle]
        t = np.clip((SWELL[1] - r) / (SWELL[1] - SWELL[0]), 0, 1)
        lean = 1 - 0.55 * np.clip((SWELL[0] - r) / SWELL[0], 0, 1) ** 2  # (its edge rolls in)
        high = form.smooth((points[:, 2] - 0.22) / 0.16) * form.smooth((points[:, 1] - 0.62) / 0.12)
        out[:, 1] += LIP[axle] * form.smooth(t) * lean * high
    return out


def ease(net, shape, parts, turns=8):
    """Evens the net out: every point towards the middle of its neighbours, on the shape, but where
    rows lie along an edge (the bumpers' shelves, the windscreen's foot, the deck's edge): the evened
    net would fold over itself there."""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    b, c, g, t = (parts[k] for k in ("bonnet", "cabin", "boot", "tail"))
    for (r0, r1), (c0, c1) in (((b - 6, c + 5), (8, 17)), ((c + 17, g - 1), (9, 17)), ((g - 7, g + 2), (2, 10)), ((g - 6, t + 6), (8, 17))):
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
    plain = surface.Sheet(net, fit=3, form=lambda points, places: shape.onto(points))
    plain.parts = parts
    # (Lines are traced on the sheet before the folds: on a steep one a ray goes astray.)
    whole = copy.copy(plain)
    whole.mods = [shape.folded, swell]
    whole.points, whole.normals = whole(whole.table), whole.normal(whole.table)
    whole.plain = plain
    return whole


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.420, 28.0)  # how fine the mesh is: metres and degrees from corner to corner
NOSE, TAIL = (-0.1, 0.60), (4.2, 4.75)
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)
# From the side: the side glass with its frame, the bar behind its little front window.
DAYLIGHT = [(1.728, 0.9125, 0), (1.798, 0.962), (1.891, 1.034), (1.982, 1.104), (2.060, 1.159), (2.122, 1.189), (2.215, 1.2075), (2.330, 1.216), (2.450, 1.219), (2.600, 1.214), (2.750, 1.201), (2.860, 1.183), (2.925, 1.163), (2.962, 1.136), (2.975, 1.100), (2.970, 1.055), (2.952, 0.990), (2.925, 0.9190, 0), (2.70, 0.9175), (2.40, 0.9160), (2.10, 0.9145)]
FRAME_WIDE = 0.014
BAR = (((1.996, 0.900), (2.118, 1.190)), ((2.012, 0.900), (2.134, 1.190)))
# From above: the windscreen, the rear glass, the bonnet's rear edge and side, the boot lid.
SCREEN = [(1.598, 0, 0), (1.606, 0.20), (1.632, 0.40), (1.660, 0.54), (1.684, 0.628), (1.708, 0.672), (1.752, 0.690), (1.830, 0.672), (1.930, 0.637), (2.025, 0.602), (2.078, 0.576), (2.098, 0.542), (2.092, 0.47), (2.070, 0.30), (2.054, 0.15), (2.048, 0, 0)]
BACKLIGHT = [(3.138, 0, 0), (3.143, 0.18), (3.154, 0.36), (3.166, 0.480), (3.180, 0.520), (3.215, 0.538), (3.350, 0.543), (3.520, 0.544), (3.650, 0.540), (3.745, 0.522), (3.802, 0.475), (3.827, 0.40), (3.840, 0.27), (3.850, 0.13), (3.853, 0, 0)]
COWL = [(1.447, 0, 0), (1.450, 0.16), (1.462, 0.34), (1.484, 0.52), (1.502, 0.637)]
LID_AT = 0.526  # (where the lid's side meets the hollow face's edge)
LID_SIDE = [(0.106, 0.5285), (0.113, 0.5320), (0.119, 0.5350), (0.127, 0.5380), (0.136, 0.5405), (0.165, 0.5455), (0.200, 0.549), (0.320, 0.557), (0.480, 0.567), (0.660, 0.578), (0.850, 0.591), (1.050, 0.605), (1.250, 0.619), (1.400, 0.6300), (1.430, 0.6321), (1.455, 0.6338), (1.475, 0.6352), (1.490, 0.6362), (1.502, 0.637)]
WING_TOP = [(1.502, 0.637), (1.520, 0.656), (1.540, 0.674), (1.560, 0.690), (1.590, 0.712), (1.625, 0.733), (1.655, 0.748), (1.690, 0.760)]  # beside the scuttle, to the door
BOOT = [(4.052, 0.0), (4.048, 0.18), (4.036, 0.38), (4.020, 0.54), (4.006, 0.660)]
BOOT_SIDE = [(4.006, 0.660), (4.130, 0.672), (4.260, 0.678), (4.380, 0.680), (4.440, 0.680), (4.478, 0.680)]
# From ahead and behind: the grille's opening, the head lamp; the tail lamp.
GRILLE = [(0.0, 0.7630, 0), (0.25, 0.7605, 0.6), (0.503, 0.7540, 0.016), (0.524, 0.700, 0.10), (0.492, 0.6260, 0.040), (0.28, 0.6170, 0.6), (0.0, 0.6150, 0)]
LAMP_AT, LAMP_R = (0.708, 0.6985), 0.0870
FOG_AT = (0.420, 0.694)  # in the grille's ends
TAIL_LAMP = [(0.540, 0.648, 0.013), (0.540, 0.776, 0.013), (0.720, 0.776, 0.017), (0.720, 0.648, 0.017)]
GRILLE_DEEP, LAMP_FLOOR, TAIL_DEEP = 0.064, 0.214, 0.022
# From the side: the front bumper's seam from the face's lower corner, the rear one's from the tail
# panel's, the doors.
FRONT_SEAM = [(0.180, 0.588), (0.222, 0.560), (0.258, 0.520), (0.274, 0.460), (0.284, 0.400), (0.290, 0.360), (0.291, 0.300)]
BACK_SEAM = [(4.525, 0.545), (4.505, 0.500), (4.475, 0.450), (4.440, 0.405), (4.400, 0.365), (4.360, 0.330)]
DOOR = [("x", 1.711, 0.8970), ("t", 1.7085, 0.762), ("t", 1.7060, 0.786), ("x", 1.7030, 0.830), ("x", 1.6960, 0.780), ("x", 1.6900, 0.705), ("x", 1.6865, 0.610), ("x", 1.6880, 0.520), ("x", 1.6970, 0.430), ("x", 1.7170, 0.346)]
DOOR_LOW = [(1.717, 0.346), (1.95, 0.346), (2.18, 0.346), (2.40, 0.346), (2.62, 0.346), (2.832, 0.346)]
DOOR_REAR = [("x", 2.832, 0.346), ("x", 2.850, 0.430), ("x", 2.870, 0.520), ("x", 2.884, 0.610), ("x", 2.895, 0.700), ("x", 2.903, 0.780), ("x", 2.9085, 0.840), ("t", 2.913, 0.786), ("t", 2.918, 0.760), ("x", 2.921, 0.9030)]
SILL = 0.262  # under it the sills are black
VENT = [(3.054, 0.976, 0.022), (3.112, 1.118, 0.014), (3.205, 1.100, 0.03), (3.480, 0.996, 0.018), (3.466, 0.967, 0.016)]  # the louvres in the rear pillar
VENT_DEEP = 0.016

ARCHES = ("arch0", "arch1")
RINGS = (0.025, 0.038)  # lines round the openings, so far outside them (metres): at the lip's edge, beyond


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
    """Places of points seen from the side ("x", along, height), from above ("t", along, across),
    from ahead ("f") or behind ("r": across, height)."""
    views = {"x": (SIDE, (0.0, 4.7)), "t": (TOP, (-0.1, 4.7)), "f": (FRONT, NOSE), "r": (REAR, TAIL)}
    return [sheet.trace(views[k][0], [q], views[k][1] if k in "fr" else (q[0] - 0.4, q[0] + 0.4))[0] for k, *q in line]


at = lambda x: float(form.at(x))  # noqa: E731
FRONT_WAY = [0.0, 0.22, 0.42, 0.56, 0.68, 0.76, 0.82, 0.88, 0.95]  # places round the front bumper, along the plan
BACK_WAY = [at(4.05), at(4.22), at(4.36), at(4.45), *(form.END - d for d in (0.92, 0.860, 0.800, 0.73, 0.55, 0.28, 0.0))]


# Rows of corners along the sides, by the height at x: over the crease, close round it, and close round the
# cove's foot. All the lines there have their corners on them, so that the light runs level.
CREASE, FOOT_OF_COVE = form.CREASE, form.COVE_FOOT
BESIDE = (0.0004, form.OVER + 0.0004)  # how far inside the cove its lines run
HOOK_FROM = 2.955
FLANK_AT = (0.195, 0.310, 0.46, 0.64, 0.82, 1.00, 1.18, 1.36, 1.54, 1.92, 2.16, 2.40, 2.64, HOOK_FROM)
WIDEST = form.Curve([(0.0, 0.760), (1.5, 0.756), (2.6, 0.746), (3.1, 0.746), (3.7, 0.746), (4.0, 0.728), (4.6, 0.711)])
FLANK = (
    lambda x: car.lerp(float(form.RIDGE(x)) - 0.022, WIDEST(x), 0.50),
    *(lambda x, by=by: float(CREASE(x)) - by for by in BESIDE),
    lambda x: FOOT_OF_COVE + 0.045,  # (the light on the cove's foot, which fades out, stays under it)
    *(lambda x, by=by: FOOT_OF_COVE + by for by in BESIDE[::-1]),
    lambda x: WIDEST(x),  # (where the side stands upright: the horizon's line in it)
)
LAST = len(BESIDE)  # (of the rows beside the crease)
COVE_ROWS = range(LAST + 1, 2 * LAST + 2)  # (these begin behind the front wheel)


def hook(by):
    """The cove's rear end, `by` inside it, from `HOOK_FROM` over and back to it."""
    (x1, z1, r1), (x2, z2, r2) = form.HOOK
    x0 = HOOK_FROM - 0.5
    corners = inset([(x0, float(CREASE(HOOK_FROM)) + (z1 - float(CREASE(HOOK_FROM))) / (x1 - HOOK_FROM) * -0.5), (x1, z1), (x2, z2), (x0, z2)], by)
    top_, a, b, low = corners
    slope = (a[1] - top_[1]) / (a[0] - top_[0])
    line = rounded([(HOOK_FROM, a[1] - slope * (a[0] - HOOK_FROM), 0.0005), (*a, max(r1 - by, 0.004)), (*b, max(r2 - by, 0.004)), (HOOK_FROM, b[1], 0.0005)])
    line = [tuple(map(float, q)) for q in line[7:-7]]
    keep = line[::2]
    return [(HOOK_FROM, float(CREASE(HOOK_FROM)) - by), *keep[:4], tuple(car.lerp(keep[3][k], keep[4][k], 0.5) for k in (0, 1)), *keep[4:], (HOOK_FROM, FOOT_OF_COVE + by)]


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
        for k in range(1, int(far / 0.10) + 1):
            i = int(car.lerp(a[0], b[0], k / (int(far / 0.10) + 1)))
            out.append((i, dense[i]))
        out.append(b)
    return [q for _, q in out]


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = Skin(sheet, *(grid * g for g in GRID))
        self.plain = plain = sheet.plain
        trace, cut = plain.trace, skin.cut
        true = lambda places, off=0.0024: followed(sheet, places, off)  # noqa: E731
        end = (float(sheet.shape[0] - 1), float(sheet.shape[1] - 1))
        nearest = lambda line, q: min(line, key=lambda p: math.dist(skin.flat(p), skin.flat(q)))  # noqa: E731
        side = (0.05, 4.60)

        def off_arches(line):
            for name in ARCHES:
                line = skin.trim(line, name, False, 0.012)
            return line

        def open_(places):
            cut("", places, closed=False)
            return places

        def slanted(line):
            (x0, z0), (x1, z1) = line
            return [(car.lerp(x0, x1, t), car.lerp(z0, z1, t)) for t in np.linspace(-0.05, 1.10, 6)]

        rings = []
        for axle in (0, 1):
            x, z = ARCH_AT[axle], HUB
            places = surface.arch(plain, (x, z), ARCH_R[axle], off_by=0.0042)
            open_(places)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in plain(places)]
            for out in RINGS:
                ring = trace(SIDE, [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1] if z + ARCH_R[axle] * s > 0.265], (x - 0.7, x + 0.7))
                rings.append(ring)
            skin.region(f"ring{axle}", [*ring, ring[-1], ring[0]])

        # Windows, each with a dark edge under its frame.
        day = curve(DAYLIGHT, STEP * 2.2, True, 24)
        self.frame = day
        self.daylight = cut("daylight", trace(SIDE, day, (1.5, 3.2)))
        cut("side glass", trace(SIDE, inset(day, FRAME_WIDE), (1.5, 3.2)))
        for line in BAR:
            open_(skin.trim(trace(SIDE, slanted(line), (1.5, 3.2)), "side glass"))
        self.screen_line = line = curve(SCREEN, STEP * 2, turn=26)
        self.screen = open_(trace(TOP, line, (1.4, 2.3)))
        skin.region("screen", self.screen)
        skin.region("screen in", open_(trace(TOP, half_inset(line, 0.014), (1.4, 2.3))))
        self.backlight_line = line = curve(BACKLIGHT, STEP * 2, turn=26)
        self.backlight = open_(trace(TOP, line, (2.9, 4.1)))
        skin.region("rear glass", self.backlight)
        skin.region("rear glass in", open_(trace(TOP, half_inset(line, 0.014), (2.9, 4.1))))
        line = filleted(VENT, STEP, True, 30)
        self.vent = cut("vent", trace(SIDE, line, (2.8, 3.8)))
        cut("vent in", trace(SIDE, inset(line, 0.006), (2.8, 3.8)))
        skin.press("vent in", pressed(VENT_DEEP, (0, -0.91, -0.41)))

        # The hollow face, the grille's opening and the head lamp's in it.
        face = filleted(form.FACE, STEP * 1.6, turn=24)
        i = next(i for i, q in enumerate(face) if q[0] > LID_AT)  # (a corner where the bonnet's side meets it)
        t = (LID_AT - face[i - 1][0]) / (face[i][0] - face[i - 1][0])
        face.insert(i, (LID_AT, car.lerp(face[i - 1][1], face[i][1], t)))
        # (The bonnet's rows start in its edge, or the light fans out from the few points there.)
        for across in BONNET_ACROSS[1:]:
            k = next(k for k, q in enumerate(face) if q[0] > across)
            if min(abs(q[0] - across) for q in face[k - 1 : k + 1]) > 0.02:
                t = (across - face[k - 1][0]) / (face[k][0] - face[k - 1][0])
                face.insert(k, (across, car.lerp(face[k - 1][1], face[k][1], t)))
                i += 1
        self.face = open_(trace(FRONT, face, NOSE))
        skin.region("face", self.face)
        for by in (form.OVER + 0.0004,):
            open_(trace(FRONT, half_inset(face, by), NOSE))
        line = filleted(GRILLE, 0.30, turn=32)
        self.grille_line = line
        skin.region("grille", open_(trace(FRONT, line, NOSE)))
        skin.region("grille in", open_(trace(FRONT, half_inset(line, 0.0045), NOSE)))
        skin.press("grille in", pressed(GRILLE_DEEP, (1, 0, 0)))
        ring = lambda r, n=14: [(LAMP_AT[0] + 0.006 + r * math.cos(2 * math.pi * i / n), LAMP_AT[1] + r * math.sin(2 * math.pi * i / n)) for i in range(n)]  # noqa: E731
        cut("lamp", trace(FRONT, ring(LAMP_R - 0.003), NOSE))
        cut("lamp in", trace(FRONT, ring(LAMP_R - 0.008), NOSE))
        skin.press("lamp in", lambda points, places, normals: np.where(np.array([True, False, False]), LAMP_FLOOR, points))

        # The tail: the hollow panel, the lamps in it, the boot lid.
        panel = filleted(form.PANEL, STEP * 2, turn=24)
        self.panel = open_(trace(REAR, panel, TAIL))
        skin.region("panel", self.panel)
        for by in (form.OVER + 0.0004,):
            open_(trace(REAR, half_inset(panel, by), TAIL))
        line = filleted(TAIL_LAMP, STEP * 2, True, 45)
        cut("tail lamp", trace(REAR, line, TAIL))
        cut("tail lamp in", trace(REAR, inset(line, 0.004), TAIL))
        skin.press("tail lamp in", pressed(-TAIL_DEEP, BEHIND))
        lid = curve(BOOT, STEP * 2, turn=26)
        self.lid_front = open_(trace(TOP, lid, (3.8, 4.3)))
        foot_ = trace(REAR, [(0.680, form.PANEL[1][1])], TAIL)[0]
        flank = trace(TOP, [*curve(BOOT_SIDE, STEP * 1.5, turn=26)[1:], *((x, 0.680) for x in (4.483, 4.488, 4.493, 4.498, 4.503, 4.508))], (3.8, 4.7))
        self.lid = open_(true([self.lid_front[-1], *flank, *trace(REAR, [(0.680, z) for z in (0.880, 0.874, 0.868, 0.861, 0.854, 0.847, 0.840, 0.835)], TAIL), foot_], 0.0024))
        skin.region("lid", [*self.lid_front, *self.lid[1:], (foot_[0], 0.0)])

        # The bonnet from the face's edge to the scuttle.
        joint = i
        self.scuttle = open_(trace(TOP, curve(COWL, STEP * 2, turn=24), (1.3, 1.65)))
        self.flank = open_(true([self.face[joint], *trace(TOP, LID_SIDE[:-1], (0.0, 1.6)), self.scuttle[-1]], 0.0024))
        skin.region("bonnet", [*self.face[: joint + 1], *self.flank[1:], *self.scuttle[-2::-1]])

        # The door, the wing, the front bumper, the black under it.
        hits = {}  # (where the seams cross the flank's rows)

        def waist(line):
            """A door's seam: its part on the side with its corners on the rows there."""
            low = [q[1:] for q in line if q[0] == "x" and q[2] < 0.85]
            fine = crossed(curve(low, STEP, turn=26), hits)
            first = [q for q in line[: next(i for i, q in enumerate(line) if q[0] == "x" and q[2] < 0.85)]]
            last = [q for q in line[len(first) + len(low) :]]
            return [*mixed(plain, first), *trace(SIDE, fine, side), *mixed(plain, last)]

        front, rear = [None, *waist(DOOR)], [*waist(DOOR_REAR), None]
        front[0] = nearest(self.daylight, trace(SIDE, [DAYLIGHT[0][:2]], side)[0])
        rear[-1] = nearest(self.daylight, trace(SIDE, [DAYLIGHT[17][:2]], side)[0])
        low = trace(SIDE, DOOR_LOW, side)
        low[0], low[-1] = front[-1], rear[0]
        self.door = open_(front), open_(low), open_(rear)
        ring_ = self.daylight
        a, b = ring_.index(front[0]), ring_.index(rear[-1])
        ring_ = ring_[a:] + ring_[:a]
        b = (b - a) % len(ring_)  # (along the frame, from the front corner over the top to the rear)
        skin.region("door", [*front, *low[1:-1], *rear[:-1], *ring_[b:0:-1]])
        skin.region("doors top", ring_)
        gap = trace(SIDE, [(1.717, 0.346), (1.717, 0.300), (1.717, 0.236)], side)
        gap[0] = front[-1]
        self.sill = open_(gap)
        self.shoulder = open_(true([self.scuttle[-1], *trace(TOP, WING_TOP[1:], (1.3, 2.0)), front[2]], 0.0024))
        corner = self.face.index(nearest(self.face, trace(FRONT, [(0.781, 0.622)], NOSE)[0]))
        self.front_seam = open_(true([self.face[corner], *trace(SIDE, curve(FRONT_SEAM, STEP, turn=26), (0.0, 0.6))]))
        skin.region("fender", [*self.face[joint : corner + 1], *self.front_seam[1:], (self.front_seam[-1][0], end[1]), (gap[-1][0], end[1]), *gap[::-1], *front[-2:1:-1], *self.shoulder[-2::-1], *self.flank[-2:0:-1]])
        skin.region("front bumper", [*self.front_seam[::-1], *self.face[corner + 1 :], (0.0, 0.0), (0.0, end[1]), (self.front_seam[-1][0], end[1])])

        # The rear bumper under the panel; the black under the sills.
        low_corner = min(range(len(self.panel)), key=lambda i: math.dist(plain([self.panel[i]])[0][1:], (0.752, 0.585)))
        self.back_seam = open_(off_arches(true([self.panel[low_corner], *mixed(plain, [("r", 0.768, 0.578)]), *trace(SIDE, curve(BACK_SEAM, STEP, turn=26), (3.8, 4.7))])))
        skin.region("rear bumper", [*self.back_seam[::-1], *self.panel[low_corner + 1 :], (end[0], 0.0), end, (self.back_seam[-1][0], end[1])])
        self.under = open_(off_arches(trace(SIDE, [(x, SILL) for x in (1.05, 1.20, 1.40, 1.717, 1.95, 2.18, 2.40, 2.62, 2.832, 3.00, 3.20, 3.35)], (0.9, 3.6))))
        skin.region("under", [*self.under, (self.under[-1][0], end[1]), (self.under[0][0], end[1])])

        names = ("face", "panel", "daylight", "screen", "rear glass", "vent", *ARCHES)
        for ring_ in rings:
            for part in self.off(ring_, names):
                open_(part)
        names += ("ring0", "ring1")
        edges = [around(plain, [(t, z) for t in (*FRONT_WAY, at(0.42), at(0.50))]) for z in (0.440, 0.552)]
        edges.append(around(plain, [(t, 0.645) for t in (0.945, at(0.34), at(0.42), at(0.50))]))
        edges += [around(plain, [(t, z) for t in BACK_WAY[1:]]) for z in (0.440, 0.530)]
        edges += [around(plain, [(t, z) for t in BACK_WAY[:7]]) for z in (0.590,)]
        for k, row in enumerate(FLANK):
            first = 1.10 if k in COVE_ROWS else 1.60 if k == len(FLANK) - 1 else 0.18
            mine = [q for q in hits.get(k, []) if q[0] < HOOK_FROM]
            mine += [(x, row(x)) for x in FLANK_AT if x > first and all(abs(x - q[0]) > 0.05 for q in mine)]
            if k in (0, len(FLANK) - 1):
                mine += [(x, row(x)) for x in (3.12, 3.30, 3.48, 3.66, 3.86, 4.06, 4.26, 4.42)]
            if k == LAST + 1:
                mine += [(3.03, row(3.03))]
            mine = sorted(mine)
            if k in (0, LAST + 1, len(FLANK) - 1):
                edges.append(trace(SIDE, mine, side))
            else:
                edges.append(trace(SIDE, mine, side)[:-1])
        for i, by in enumerate(BESIDE):
            edges.append(trace(SIDE, hook(by), side))
            for k in (1 + i, 2 * LAST + 1 - i):  # (the rows go on into the hook's ends)
                last = trace(SIDE, [max((q for q in hits.get(k, []) + [(x, FLANK[k](x)) for x in FLANK_AT] if q[0] < HOOK_FROM - 0.01), key=lambda q: q[0])], side)[0]
                edges.append([last, edges[-1][0] if k <= LAST else edges[-1][-1]] if k == 1 + i else [last, edges[-2][-1]])
        for line in edges:
            for part in self.off(line, names):
                open_(part)
        for off in FOLDS:
            for part in self.off(trace(TOP, [(x, float(form.BROW(x)) + off) for x in FOLD_AT], (0.0, 0.9)), names):
                open_(part)
        across = [[(x, a) for x in BONNET_AT] for a in BONNET_ACROSS[1:]]
        across += [[(0.66, float(form.BROW(0.62)) - 0.004), *((x, 0.436) for x in BONNET_AT[5:])]]
        across += [[(x, a + (0.030 if x < 0.3 else 0.0) * (0.69 - a) / 0.075) for x in WING_AT] for a in WING_ACROSS]
        across += [[(x, a) for a in DECK_ACROSS] for x in DECK_AT]
        across += [[(x, a) for a in BONNET_ACROSS] for x in BONNET_AT[:3]]
        lines = [trace(TOP, line, (0.0, 4.7)) for line in across]
        lines += [trace(REAR, [(a, z) for a in PANEL_ACROSS], TAIL) for z in PANEL_AT]
        lines.append(trace(SIDE, [(x, float(form.RIDGE(x)) - 0.022) for x in SHOULDER_AT], side))
        tail = float(sheet.parts["tail"])
        lines += self.bend(plain, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0], ("u", (tail - 2, tail + 3)), (0.2, 0.8))
        # (The roof's edge; the valley between the rear pillar's foot and the haunch.)
        first, last = sheet.parts["cabin"], sheet.parts["boot"]
        edge = self.bend(plain, [float(u) for u in range(first + 5, last - 1, 3)], ("v", (3.0, 5.0)), (0.2, 0.8))
        skin.region("lining", [*edge[1], (edge[1][-1][0], 0.0), (edge[1][0][0], 0.0)])
        lines += edge
        lines += self.bend(plain, [float(u) for u in range(last - 11, last - 1, 2)], ("v", (6.0, 8.0)), (0.5,))
        for line in lines:
            for part in self.off(line, [n for n in names if n != "panel"] if line in lines[len(across) : len(across) + 3] else names):
                open_(part)
        for name in ("grille in", "lamp in", "tail lamp in", "vent in"):
            skin.plain(name)

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if x > 1.59 else "Inside"
        if within("arch0") or within("arch1"):
            return None
        if within("daylight"):
            beside = lambda line: x - car.lerp(line[0][0], line[1][0], (z - line[0][1]) / (line[1][1] - line[0][1]))  # noqa: E731
            bar = beside(BAR[0]) > 0 > beside(BAR[1])
            return ("Door.R", "Glass", None) if within("side glass") and not bar else ("Door.R", "Dark", "Trim")
        for name in ("screen", "rear glass"):
            if within(name):
                return "Shell", "Glass" if within(f"{name} in") else "Dark", None
        if within("vent"):
            return "Shell", "Dark" if within("vent in") else "Paint", "Trim"
        # (Behind the nose's face and the tail's panel, their lamps and openings, a plain wall: `linings`.)
        if within("lamp"):
            return "Shell", "Dark", None
        if within("tail lamp"):
            return "Shell", "Dark", None
        if within("face"):
            return "Shell", "Dark" if within("grille") else "Paint", None
        if within("panel"):
            return "Shell", "Paint", None
        if within("lid"):
            return "Hatch", "Paint", "Trim"
        if within("front bumper"):
            return "FrontBumper", "Paint", "Inside"
        if within("rear bumper"):
            return "RearBumper", "Paint", "Trim"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("fender"):
            return "Fender.R", "Dark" if within("under") else "Paint", cabin
        if within("under"):
            return "Shell", "Dark", cabin
        if x < 3.86 and within("lining"):
            return "Shell", "Paint", "Headliner"
        return "Shell", "Paint", cabin


FOLD_AT = (0.075, 0.13, 0.20, 0.29, 0.40, 0.52)
FOLDS = (-0.012, 0.0005, 0.016)
# The rows over bonnet and wings, from above: across at each x (from the middle, beside the folds, on the
# wings), so that the light on them runs even.
BONNET_AT = (0.062, 0.135, 0.26, 0.50, 0.76, 1.02, 1.26)
BONNET_ACROSS = (0.0, 0.12, 0.24, 0.35)
WING_AT = (0.26, 0.44, 0.66, 0.92, 1.18, 1.44)
WING_ACROSS = (0.690, 0.765)
SHOULDER_AT = (0.24, 0.36, 0.52, 0.72, 0.94, 1.18, 1.44, 1.92, 2.20, 2.50, 2.78, 3.04, 3.24, 3.44, 3.66, 3.90, 4.12, 4.30, 4.44)  # along the wings' and haunches' edges
DECK_AT = (4.20, 4.36)
DECK_ACROSS = (0.0, 0.20, 0.40, 0.58)
PANEL_AT = (0.775, 0.705, 0.635)  # across the tail panel
PANEL_ACROSS = (0.0, 0.17, 0.34, 0.50)


def rough(parts):
    """How far apart the corners lie: wider on roof and glass."""
    first, last = parts["cabin"] + 2, parts["boot"] + 1
    return lambda uv: 2.0 if uv[1] < 6.6 and first < uv[0] < last else 1.0


# The insides laid with fewer corners than their outsides: piece and tone, how far off the skin.
INNER = {("FrontBumper", "Inside"): 0.050, ("RearBumper", "Inside"): 0.050, ("Bonnet", "Inside"): 0.014, ("Fender.R", "Inside"): 0.024, ("Hatch", "Trim"): 0.016}


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    skin.rough = rough(sheet.parts)
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - ARCH_AT[k], z - HUB) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    kept = [(t, kind) for t, kind in zip(tris, kinds) if kind and where[list(t), 1].max() > 0]  # (not what lies all on the middle)
    kept, kinds = zip(*kept)
    carving.lay_skin(pieces, P, flat, where, kept, kinds, INNER)
    openings = [((ARCH_AT[k], HUB), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [pieces.mesh("Fender.R"), None])
    linings(pieces)
    # The engine room's rear wall.
    pieces.face("Shell", [P(1.59, 0, 0.152), P(1.59, 0.70, 0.152), P(1.59, 0.74, 0.86), P(1.59, 0, 0.925)], (0, 1, 0), "Inside", "Trim")
    return made


def linings(pieces):
    """Plain walls behind the nose's face and the tail's panel: what one sees of them from the engine
    room and the boot."""
    shell = pieces.mesh("Shell")
    for line, z0, z1, way, tone in (
        ([(0.165, 0.0), (0.172, 0.46), (0.232, 0.58), (0.236, 0.800)], 0.606, 0.782, -1, "Inside"),
        ([(4.500, 0.0), (4.500, 0.55), (4.490, 0.775)], 0.572, 0.836, 1, "Trim"),
    ):
        for (x0, a0), (x1, a1) in zip(line, line[1:]):
            quad = [P(x0, a0, z0), P(x1, a1, z0), P(x1, a1, z1), P(x0, a0, z1)]
            if car.normal(quad).dot(Vector(P(-way, 0, 0)) - Vector(P(0, 0, 0))) < 0:
                quad.reverse()
            shell.face(quad, tone)


# --- Details -----------------------------------------------------------------------------------


def bead(w, piece, places, width=0.012, high=0.007, tone="Metal", near=0.002, ends=1.0):
    """A bright moulding lying along a line on the skin: two faces meeting in a ridge, or (`high` 0) a flat
    one; `ends`: how much of it is left at its two ends."""
    uv = np.array(places)
    p, n = w.sheet(uv), w.sheet.normal(uv)
    along = np.gradient(p, axis=0)
    along /= np.maximum(np.linalg.norm(along, axis=1), 1e-9)[:, None]
    share = np.array([ends, *[1.0] * (len(p) - 2), ends])[:, None]
    side = np.cross(n, along) * width / 2 * share
    a, b, c = p + side + n * near, p + n * high * share, p - side + n * near
    for line in (a, b, c):
        line[:, 1] = np.maximum(line[:, 1], 0)
    mesh = w.pieces.mesh(piece)
    for i in range(len(p) - 1):
        if not high:
            w.face(mesh, [a[i], c[i], c[i + 1], a[i + 1]], tone, n[i])
            continue
        w.face(mesh, [a[i], b[i], b[i + 1], a[i + 1]], tone, n[i] + side[i] / width)
        w.face(mesh, [c[i], b[i], b[i + 1], c[i + 1]], tone, n[i] - side[i] / width)


def rail(w, mesh, line, profile, tone="Metal", whole=True):
    """A bright rail in plan, from the middle out: `line`: places (x, a, z, its height's share of the
    `profile`'s upper and lower half), `profile`: (out, up) corners round it."""
    p = np.array([q[:2] for q in line])
    way = np.gradient(p, axis=0)
    way /= np.linalg.norm(way, axis=1)[:, None]
    n = np.stack([-way[:, 1], way[:, 0]], axis=1)
    if n[0, 0] * (1 if p[0, 0] > 2 else -1) < 0:
        n = -n
    n[0] = (math.copysign(1.0, n[0, 0]), 0.0)
    rings = []
    for (x, a, z, over, under), (nx, na) in zip(line, n):
        rings.append([P(x + nx * out, a + na * out, z + up * (over if up > 0 else under)) for out, up in profile])
    (across_car if whole else car.solid)(mesh, rings, tone)


def full(w, line):
    """A shut line with a corner wherever another line of the mesh crosses it, or its strip sinks in."""
    skin = w.made.skin
    flat = np.array([skin.flat(q) for q in skin.uv])
    out = [tuple(line[0])]
    for p, q in zip(line, line[1:]):
        a, b = np.array(skin.flat(p)), np.array(skin.flat(q))
        way = b - a
        size = float(way @ way)
        if size > 1e-10:
            t = (flat - a) @ way / size
            near = np.linalg.norm(flat - a - t[:, None] * way, axis=1) < 1.5e-3
            out += [tuple(skin.uv[i]) for i in sorted(np.flatnonzero(near & (t > 0.06) & (t < 0.94)), key=lambda i: t[i])]
        out.append(tuple(q))
    return out


def seams(w):
    b, trace = w.made, w.sheet.trace
    names = ("tail lamp", "face")
    w.seam("Bonnet", full(w, b.scuttle), 0.007, 0.0026)
    w.seam("Bonnet", full(w, b.flank))
    for line in b.door:
        w.seam("Door.R", full(w, line))
    w.seam("Fender.R", full(w, b.front_seam), 0.005)
    w.seam("Fender.R", full(w, b.sill), 0.005)
    w.seam("Fender.R", full(w, b.shoulder), 0.004)
    w.seam("Hatch", full(w, b.lid_front), 0.0052, 0.0028)
    for line in b.off(b.lid, names):
        w.seam("Hatch", full(w, line), 0.0048)
    w.seam("Shell", trace(REAR, [(a, form.PANEL[1][1] + 0.004) for a in (0.0, 0.17, 0.34, 0.51, 0.680)], TAIL), 0.0045)
    w.seam("RearBumper", full(w, b.back_seam), 0.005)
    # The bright frames of windscreen and rear glass, the side window's, the gutter over it.
    bead(w, "Shell", [*trace(TOP, half_inset(b.screen_line, 0.006), (1.4, 2.3))], 0.014, 0, near=0.004)
    bead(w, "Shell", [*trace(TOP, half_inset(b.backlight_line, 0.006), (2.9, 4.1))], 0.014, 0, near=0.004)
    line = inset(b.frame, 0.007)
    bead(w, "Door.R", trace(SIDE, [*line, line[0]], (1.5, 3.2)), 0.014, 0.008)
    gutter = [(1.772, 0.968), (1.868, 1.042), (1.968, 1.118), (2.055, 1.178), (2.175, 1.2115), (2.330, 1.2305), (2.450, 1.2335), (2.600, 1.2285), (2.750, 1.2155), (2.870, 1.1975), (2.945, 1.176), (2.990, 1.146), (3.002, 1.105)]
    bead(w, "Shell", trace(SIDE, gutter, (1.5, 3.3)), 0.012, 0.011, ends=0.25)
    for line in BAR[:1]:
        (x0, z0), (x1, z1) = line
        bead(w, "Door.R", trace(SIDE, [(car.lerp(x0, x1, t) + 0.008, car.lerp(z0, z1, t)) for t in (0.06, 0.5, 0.945)], (1.5, 3.2)), 0.013, 0.010)
    # The rocker's bright moulding.
    for piece, xs, ends in (("Fender.R", (1.205, 1.40, 1.60, 1.708), (True, None)), ("Shell", (1.724, 2.0, 2.3, 2.6, 2.9, 3.180), (None, True))):
        strip(w, piece, trace(SIDE, [(x, 0.302) for x in xs], (0.9, 3.5)), 0.0200, 0.0100, ends, "Metal")


FRONT_BAR = [(0.0000, 0.0, 0.530, 1, 1), (0.0030, 0.20, 0.530, 1, 1), (0.0140, 0.53, 0.532, 1, 1), (0.0360, 0.700, 0.533, 1, 1), (0.0660, 0.780, 0.534, 1, 1), (0.1120, 0.832, 0.534, 1, 1), (0.1800, 0.857, 0.534, 0.95, 0.95), (0.2600, 0.867, 0.533, 0.80, 0.80), (0.3400, 0.869, 0.532, 0.62, 0.62), (0.3950, 0.865, 0.531, 0.44, 0.44), (0.4200, 0.855, 0.531, 0.20, 0.20)]
REAR_BAR = [(4.6100, 0.0, 0.551, 1, 0.35), (4.6095, 0.150, 0.551, 1, 0.35), (4.6090, 0.190, 0.551, 1, 1), (4.6020, 0.520, 0.551, 1.0, 1), (4.5900, 0.680, 0.551, 1.05, 1), (4.5720, 0.750, 0.551, 1.35, 0.97), (4.5470, 0.790, 0.551, 1.95, 0.85), (4.5100, 0.812, 0.551, 2.55, 0.62), (4.4780, 0.818, 0.551, 2.75, 0.40), (4.4620, 0.812, 0.551, 2.55, 0.20)]
BAR_PROFILE = [(-0.024, 0.029), (-0.007, 0.029), (0.0, 0.008), (-0.006, -0.027), (-0.024, -0.029)]


def bumpers(w):
    """The slim bright bumpers standing off the body, the overriders under them."""
    for piece, line in (("FrontBumper", FRONT_BAR), ("RearBumper", REAR_BAR)):
        rail(w, w.pieces.whole(piece), line, BAR_PROFILE)
    # (Down from the bumper along the apron: at each height where its face is, how wide it is.)
    front = ((0.512, 0.0200, 0.0125), (0.494, 0.0030, 0.0135), (0.420, 0.0480, 0.0125), (0.350, 0.0680, 0.0080))
    rear = ((0.530, 4.5880, 0.0125), (0.508, 4.6050, 0.0135), (0.420, 4.5880, 0.0125), (0.352, 4.5620, 0.0080))
    for piece, a, rows, way in (("FrontBumper", 0.440, front, 1), ("RearBumper", 0.478, rear, -1)):
        rings = [[P(x + way * back, a + da * half, z - 0.10 * back) for back, da in ((0.0, 0.0), (0.013, 1), (0.040, 1), (0.040, -1), (0.013, -1))] for z, x, half in rows]
        car.solid(w.pieces.mesh(piece), rings, "Metal")


def head_lamps(w):
    """Round lamps deep in the hollow face: a bright ring, sunk in it the fluted glass, bowed out; beside
    each the three upright gills."""
    mesh = w.pieces.mesh("Shell")
    spot, way, across = Vector((0.180, *LAMP_AT)), Vector((-1.0, 0.045, -0.01)).normalized(), (0, 1.0, 0)
    r = LAMP_R - 0.0005
    glass = r - 0.0165
    w.bowl(mesh, spot, way, across, ((r, -0.012, "Metal"), (r - 0.0030, 0.0255, "Metal"), (r - 0.0110, 0.0235, "Metal"), (r - 0.0135, 0.002, "Dark"), (glass, 0.0000, "Dark")), 14, "Dark")
    # (The glass: upright flutes, in and out, each column of its corners at one place across.)
    columns = []
    for k in range(9):
        a = glass * math.sin(math.radians(-80 + 20 * k)) / math.sin(math.radians(80))
        high = math.sqrt(max(1.04 * glass**2 - a * a, 0.0))
        bow = lambda z: 0.0020 + 0.0090 * (1 - (a * a + z * z) / glass**2) + (0.0045 if k % 2 else 0.0)  # noqa: B023, E731
        columns.append([spot + way * bow(z) + Vector((0, a, z)) for z in (-high, -0.45 * high, 0.45 * high, high)])
    for p, q in zip(columns, columns[1:]):
        for i in range(3):
            w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], "HeadLamp", AHEAD)
    on = lambda line, back: w.at(FRONT, line, NOSE, BEHIND, back)  # noqa: E731
    for a in (0.5440, 0.5665, 0.5890):
        z0, z1 = 0.655, 0.745
        rows = [on([(a - 0.0092, z), (a, z), (a + 0.0092, z)], 0.0010) for z in (z0, z0 + 0.008, z1 - 0.008, z1)]
        for k in (1, 2):
            rows[k][1] += np.array([-0.0200, 0, 0])
        for p, q in zip(rows, rows[1:]):
            w.face(mesh, [p[0], p[1], q[1], q[0]], "Paint", (-1, -1, 0))
            w.face(mesh, [p[1], p[2], q[2], q[1]], "Paint", (-1, 1, 0))
    # The amber lamps in the front bumper's apron.
    bumper = w.pieces.mesh("FrontBumper")
    p = on([(0.722, 0.444)], 0.0)[0]
    w.bowl(bumper, p, (-0.92, 0.33, -0.20), (0.33, 0.94, 0), ((0.0470, -0.022, "Metal"), (0.0450, 0.020, "Metal"), (0.0375, 0.010, "Indicator"), (0.0200, 0.017, "Indicator")), 10, "Indicator")


def lamp_carriers(w):
    """What holds the face with the panels off: an arm a side from behind the lamp to the wheel's well."""
    car.solid(w.pieces.mesh("Shell"), [section(0.232, a, 0.560, [(0.270, 0.0), (0.0, 0.040), (0.0, 0.180), (0.270, 0.100)]) for a in (0.575, 0.600)], "Trim")


def tail_lamps(w):
    """Three upright red bars in a bright frame a side, one glass each for tail, brake and indicator (red,
    as on American cars of the time); the round reversing lamps under the bumper."""
    mesh = w.pieces.mesh("Shell")
    on = lambda line, out: w.at(REAR, line, TAIL, BEHIND, out)  # noqa: E731
    outer = filleted(TAIL_LAMP, STEP * 2, True, 45)
    rings = [on(inset(outer, by), out) for by, out in ((-0.0035, -0.002), (0.0005, 0.0125), (0.0050, 0.0115), (0.0068, -0.012))]
    for p, q, way in zip(rings, rings[1:], (1, 0, -1)):
        middle = p.mean(axis=0)
        for i in range(len(p)):
            j = (i + 1) % len(p)
            side = (p[i] + p[j]) / 2 - middle
            w.face(mesh, [p[i], p[j], q[j], q[i]], "Metal", side * way + np.array([0.02 if way else 1.0, 0, 0]))
    (a0, z0, _), (a1, z1) = TAIL_LAMP[0], TAIL_LAMP[2][:2]
    a0, a1, z0, z1 = a0 + 0.0120, a1 - 0.0120, z0 + 0.0110, z1 - 0.0110
    post = 0.0190
    wide = (a1 - a0 - 2 * post) / 3
    for k in range(3):
        left = a0 + k * (wide + post)
        rows = [on([(left + s * wide, z) for z in (z0, z0 + 0.012, z1 - 0.012, z1)], 0.0) for s in (0.0, 0.5, 1.0)]
        for row, out in zip(rows, ((-0.012, -0.0045, -0.0045, -0.012), (-0.010, 0.0035, 0.0035, -0.010), (-0.012, -0.0045, -0.0045, -0.012))):
            row[:, 0] += out
        for p, q in zip(rows, rows[1:]):
            for i in range(3):
                w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], "TailTurn", BEHIND)
        if k < 2:  # (the posts between them: bright, in dark gaps)
            b0 = left + wide
            columns = [on([(b0 + d, z) for z in (z0 - 0.008, z1 + 0.008)], out) for d, out in ((0.0040, -0.016), (0.0055, 0.0085), (0.0135, 0.0085), (0.0150, -0.016))]
            for i, (p, q) in enumerate(zip(columns, columns[1:])):
                w.face(mesh, [p[0], q[0], q[1], p[1]], "Metal", (1, i - 1, 0))
    # The fuel cap in the panel's middle, plain; the lid's lock over it.
    p = w.sheet(w.sheet.trace(REAR, [(0.0, 0.705)], TAIL))[0]
    w.bowl(w.pieces.whole("Shell"), p, (1, 0, 0.02), (0, 1, 0), ((0.0540, -0.004, "Metal"), (0.0540, 0.018, "Metal"), (0.0480, 0.024, "Metal"), (0.0360, 0.018, "Dark"), (0.0160, 0.016, "Metal")), 12, "Metal")
    p = w.sheet(w.sheet.trace(REAR, [(0.0, 0.8505)], TAIL))[0]
    w.bowl(w.pieces.whole("Hatch"), p, (0.95, 0, 0.25), (0, 1, 0), ((0.0150, -0.003, "Metal"), (0.0140, 0.009, "Metal"), (0.0090, 0.006, "Metal")), 8, "Metal")
    p = on([(0.642, 0.448)], 0.0)[0]
    w.bowl(w.pieces.mesh("RearBumper"), p, (0.94, 0.16, -0.20), (0, 1, 0), ((0.0460, -0.008, "Metal"), (0.0440, 0.020, "Metal"), (0.0370, 0.010, "ReverseLamp"), (0.0200, 0.016, "ReverseLamp")), 10, "ReverseLamp")


def front_details(w):
    mesh = w.pieces.mesh("Shell")
    on = lambda line, back: w.at(FRONT, line, NOSE, BEHIND, back)  # noqa: E731
    # The mouth's bright surround.
    line = w.made.grille_line
    # (The opening was cut before the folds moved it: the surround goes where it went.)
    on_cut = lambda q, back: w.sheet(w.made.plain.trace(FRONT, [q], NOSE))[0] + np.array(BEHIND) * back  # noqa: E731
    rows = []
    for q, r, s in zip(half_inset(line, -0.0050), half_inset(line, 0.0045), half_inset(line, 0.0110)):
        ring = [on_cut(q, 0.004), on_cut([car.lerp(q[k], r[k], 0.35) for k in (0, 1)], -0.0140), on_cut(r, -0.0145), on_cut(s, 0.012)]
        rows.append(ring)
    for ring in (rows[0], rows[-1]):
        for p in ring:
            p[1] = 0.0
    across_car(w.pieces.whole("Shell"), [[P(*q) for q in ring] for ring in rows], "Metal")
    # In it the net's dark lines, the bright bar from side to side, in its middle a plain empty frame.
    edge = lambda z: max(q[0] + (r[0] - q[0]) * (z - q[1]) / (r[1] - q[1]) for q, r in zip(line, line[1:]) if (q[1] - z) * (r[1] - z) < 0)  # noqa: E731
    floor = float(w.sheet(w.sheet.trace(FRONT, [(0.2, 0.695)], NOSE))[0][0]) + GRILLE_DEEP
    for z in (0.650, 0.672, 0.718, 0.738):
        half = edge(z) - 0.022
        for a0, a1 in ((0.0, half / 2), (half / 2, half)):
            w.face(mesh, [(floor - 0.012, a, z + dz) for a, dz in ((a0, -0.0022), (a1, -0.0022), (a1, 0.0022), (a0, 0.0022))], "Trim", AHEAD)
    for k in range(1, 9):
        a = 0.055 * k
        w.face(mesh, [(floor - 0.010, a + da, z) for da, z in ((-0.0018, 0.634), (0.0018, 0.634), (0.0018, 0.750), (-0.0018, 0.750))], "Trim", AHEAD)
    x = floor - 0.050
    car.solid(mesh, [[P(x + dx, a, 0.695 + dz) for dx, dz in ((0.014, 0.0060), (0.0, 0.0030), (0.0, -0.0030), (0.014, -0.0060))] for a in (0.115, 0.25, FOG_AT[0] - 0.040)], "Metal")
    # The round fog lamps at its ends.
    w.bowl(mesh, (floor - 0.034, *FOG_AT), (-1, 0, 0), (0, 1, 0), ((0.0480, -0.030, "Metal"), (0.0465, 0.020, "Metal"), (0.0400, 0.018, "Metal"), (0.0385, 0.006, "FogLamp"), (0.0200, 0.013, "FogLamp")), 10, "FogLamp")
    for z0, z1 in ((0.736, 0.752), (0.628, 0.654)):
        w.face(mesh, [(x + 0.004, a, z) for a, z in ((0.0, z0), (0.0040, z0), (0.0040, z1), (0.0, z1))], "Metal", AHEAD)
    outline = car.rounded(-0.122, 0.122, 0.652, 0.738, (0.024,) * 4, 3)
    whole = w.pieces.whole("Shell")
    rings = [[(x + back, *q) for q in inset(outline, by)] for by, back in ((0.0, 0.020), (0.0010, -0.006), (0.0105, -0.006), (0.0125, 0.010))]
    for k, (p, q) in enumerate(zip(rings, rings[1:])):
        for i in range(len(p)):
            j = (i + 1) % len(p)
            side = np.array([0, p[i][1] + p[j][1], p[i][2] + p[j][2] - 2 * 0.695])
            w.face(whole, [p[i], p[j], q[j], q[i]], "Metal", side + np.array([-0.05, 0, 0]) if k < 2 else np.array([-0.05, 0, 0]) - side)
    w.face(whole, rings[-1], "Trim", AHEAD)
    # The number plate, blank, under the bumper; the wipers.
    surface.plate(w.sheet, P, w.pieces.mesh("FrontBumper"), FRONT, 0.360, 0.500, 0.155, 0.014, NOSE)
    on_glass = lambda x, a: float(w.sheet(w.sheet.trace(TOP, [(x, abs(a))], (1.4, 2.3)))[0][2]) + 0.012  # noqa: E731
    for line in (((-0.600, 1.712), (-0.46, 1.674), (-0.24, 1.642), (-0.02, 1.630)), ((0.040, 1.630), (0.28, 1.646), (0.52, 1.690))):
        half = car.Mesh()
        for (a0, x0), (a1, x1) in zip(line, line[1:]):
            points = [(x0, a0), (x0 + 0.013, a0), (x1 + 0.013, a1), (x1, a1)]
            w.face(half, [(x, a, on_glass(x, a)) for x, a in points], "Metal", (0, 0, 1))
        for face in half.faces:
            whole.face([half.verts[i] for i in face], "Metal")


def rear_details(w):
    # The plate under the bumper, blank.
    mesh = w.pieces.mesh("RearBumper")
    surface.plate(w.sheet, P, mesh, REAR, 0.395, 0.535, 0.155, 0.012, TAIL)
    # The louvres in the rear pillar: five leaning blades, the front edge of each out, the rear one in.
    shell = w.pieces.mesh("Shell")
    line = inset(filleted(VENT, STEP, True, 30), 0.006)

    def on_lean(s):
        """The slanting line through share `s` of the opening: its places at foot and head."""
        foot, head = (car.lerp(3.050, 3.486, s), 0.966), (car.lerp(3.108, 3.544, s), 1.120)
        hits = []
        for p, q in zip(line, [*line[1:], line[0]]):
            d = lambda r: (r[0] - foot[0]) * (head[1] - foot[1]) - (r[1] - foot[1]) * (head[0] - foot[0])  # noqa: B023, E731
            if d(p) * d(q) < 0:
                hits.append(tuple(car.lerp(p[k], q[k], d(p) / (d(p) - d(q))) for k in (0, 1)))
        hits.sort(key=lambda r: r[1])
        return hits[0], hits[-1]

    def deep(places, back):
        p = w.made.plain(w.made.plain.trace(SIDE, places, (2.8, 3.8)))
        return p + np.array([0, -0.91, -0.41]) * back

    for k in range(5):
        a, b = 0.045 + 0.188 * k, 0.045 + 0.188 * k + 0.125
        front, rear = on_lean(a), on_lean(b)
        out, back, inner = deep(front, -0.0010), deep(rear, 0.0060), deep(front, VENT_DEEP)
        behind = deep(rear, VENT_DEEP)
        w.face(shell, [out[0], back[0], back[1], out[1]], "Paint", (0, 0.9, 0.4))
        w.face(shell, [inner[0], out[0], out[1], inner[1]], "Paint", (-1, 0.2, 0))
        w.face(shell, [back[0], behind[0], behind[1], back[1]], "Paint", (1, 0.2, 0))


def handles(w):
    """The doors' handles: a bright bow with a button under it."""
    door = w.pieces.mesh("Door.R")
    rings = []
    for dx, out, half in ((0.0, 0.006, 0.0070), (0.018, 0.026, 0.0125), (0.126, 0.028, 0.0095), (0.148, 0.005, 0.0060)):
        x, z = 2.715 + dx, 0.832
        a = float(w.sheet(w.sheet.trace(SIDE, [(x, z)], (2.4, 3.1)))[0][1])
        rings.append([P(x, a + o, z + dz) for o, dz in ((out - 0.013, half * 0.8), (out - 0.002, half), (out + 0.002, 0), (out - 0.002, -half), (out - 0.013, -half * 0.8))])
    car.solid(door, rings, "Metal")
    place = w.sheet.trace(SIDE, [(2.800, 0.782)], (2.4, 3.1))
    w.bowl(door, w.sheet(place)[0], tuple(w.sheet.normal(place)[0]), (1, 0, 0), ((0.0125, -0.002, "Metal"), (0.0110, 0.006, "Metal")), 7, "Metal")


# The driver's eye (the chassis' `eye`, by its place behind the front wheels): x, a, z; the driver
# sits on the left.
EYE = Vector((2.64, -0.36, 1.05))
CONVEX = (35, 70)
DOOR_GLASS = (0.060, 0.060)
MIRROR_AT = (1.930, 0.885, 0.965)


def mirrors(w):
    """Round bright mirrors on a slim stalk on the doors."""
    pod = ((0.048, 0.20, 0.20), (0.032, 0.80, 0.80), (0.000, 1.10, 1.10))
    foot = ((1.905, 0.782, 0.886, 0.030, 0.010), (1.900, 0.798, 0.904, 0.013, 0.009), (1.892, 0.832, 0.936, 0.010, 0.008), (1.890, 0.868, 0.958, 0.010, 0.008))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.10, 0.868), pod, foot, 2.0, "Metal", 11, "Metal")
    up = lambda x: float(w.sheet(w.sheet.trace(TOP, [(x, 0.0)], (1.4, 2.8)))[0][2])  # noqa: E731
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, 2.030, Vector((3.50, 0.0, 1.10)), (0.115, 0.030), (0.014, 0.012, 0.012))


# --- The parts a stock car hasn't ------------------------------------------------------------


def boot_lip(w):
    """A small spoiler on the boot lid's edge, turned up like a duck's tail."""
    rings = []
    for a, high in ((0.0, 0.040), (0.30, 0.039), (0.50, 0.035), (0.61, 0.026), (0.655, 0.014)):
        edge = w.sheet(w.sheet.trace(REAR, [(a, 0.858)], TAIL))[0]
        on = lambda d: w.sheet(w.sheet.trace(TOP, [(edge[0] - d, a)], (3.9, 4.75)))[0]  # noqa: B023, E731
        front, mid = on(0.120), on(0.055)
        rings.append([P(*q) for q in (front - (0, 0, 0.004), front + (0, 0, 0.001), mid + (0, 0, 0.42 * high), (edge[0] + 0.010, a, mid[2] + high), (edge[0] + 0.018, a, mid[2] + high - 0.006), (edge[0] + 0.0030, a, 0.852), (edge[0] - 0.012, a, 0.850))])
    across_car(w.pieces.whole("RearSpoiler"), rings, "Paint")


# The widebody flares, bolted on: their section, out from the arch's edge and from the body.
FLARE = [(0.062, -0.004), (0.053, 0.012), (0.0, 0.046), (-0.008, -0.004)]
RIVETS = (4, 0.050, 0.018, 0.009, "Metal")


def wide_body(w):
    """Flares for wider wheels, screwed on, the screws' heads bare."""

    def side_at(x, z):
        return float(w.sheet(w.sheet.trace(SIDE, [(x, max(z, 0.30))], (x - 0.4, x + 0.4)))[0][1])

    for axle, mesh in ((0, w.pieces.stand_in("WideFender.R", "Fender.R")), (1, w.pieces.mesh("RearFlare.R"))):
        car.flare(mesh, P, side_at, (ARCH_AT[axle], HUB), ARCH_R[axle] + 0.003, FLARE, 2, 0.300, RIVETS, steps=12)


def add_ons(w):
    sheet = w.sheet
    # The front lip: the apron carried on downwards in a thin blade.
    rings = []
    for v in (0.0, 3.0, 5.5, 7.5, 9.5, 12.0):
        x, a, z = sheet([(0.0, v)])[0]
        (n0, n1) = form.on_plan(form.outside(np.array([x]), np.array([a]))[1])[1][0]
        s = car.lerp(1.0, 0.35, float(form.smooth((v - 6.0) / 6.0)))  # (thinner to its ends)
        rings.append([P(x + n0 * d, max(a + n1 * d, 0) if v else 0.0, h) for d, h in ((-0.010, z + 0.004), (0.006, z + 0.006), (0.030 * s, z - 0.062 * s), (-0.05, z - 0.066 * s))])
    across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The wing: an aerofoil on two stands on the boot lid.
    mesh = w.pieces.whole("RearWing")
    x0, zt, span_, chord, lift = 4.270, 0.885, 0.66, 0.24, 0.190
    foil = [(chord, 0.024), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.028)]
    car.solid(mesh, [section(x0, a, zt + lift, foil) for a in (-span_, -span_ / 2, 0, span_ / 2, span_)], "Paint")
    for side in (-1, 1):
        stand = [(0.140, -0.010), (0.0, -0.005), (0.030, lift * 0.5), (0.05, lift + 0.01), (0.11, lift + 0.012), (0.120, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.42 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.05), (chord + 0.03, 0.06)]
        car.solid(mesh, [section(x0, side * span_ + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.03, 4.470, 0.215, 0.318
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.44, 0.44)], "Paint")
    for a in (-0.39, -0.13, 0.13, 0.39):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.080), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # Blades under the sills, from arch to arch.
    rings = []
    for x in (1.200, 1.50, 1.85, 2.20, 2.55, 2.90, 3.180):
        a = float(sheet(sheet.trace(SIDE, [(x, 0.262)], (1.0, 3.7)))[0][1])
        rings.append([P(x, a + da, z) for da, z in ((-0.060, 0.176), (0.012, 0.172), (0.034, 0.182), (0.030, 0.224), (0.012, 0.272), (-0.020, 0.272))])
    car.solid(w.pieces.mesh("SideSkirt.R"), rings, "Paint")


PARTS = (seams, bumpers, head_lamps, lamp_carriers, tail_lamps, front_details, rear_details, handles, mirrors, boot_lip, wide_body, add_ons)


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
