"""The Harlow: a modern front-engine, rear-drive 2+2 fastback coupé, closely resembling the
2015-17 sixth-generation American pony car (proportions from its published dimensions,
dimension drawings and photographs): a long bonnet with a raised middle, a shark nose leaning
forward over a wide trapezoid mouth, the head lamps drawn back under the bonnet's edge, the
cabin set well back, one line from the windscreen over the roof into a short deck, strong
haunches, a crease along the side falling to the front, a hollow, upright tail panel. No
badges, lettering or copied wheels.

    tools/models/build.sh harlow

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said
by formulas in `harlow_form.py` (change the shape there); the rows here only say where the
sheet's lines run. What one sees is drawn as lines in a view and cut into it (`Body`).

Its black trim, panels and lamps' housings are cut into the skin (`Body`), the rest lifted off
it (`Work` and the functions after it). The low blade on the boot lid is the `RearSpoiler`, a part of
its own. The 5.0 Drift is this same car with parts of its own: `wide_body`'s flares over it, and
the add-ons (lip, skirts, diffuser, wing).

Coordinates while building: x from the nose, a across to the right, z up; `P` turns them
into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402

import carving  # noqa: E402
import harlow_form as form  # noqa: E402
import surface  # noqa: E402
from carving import across_car  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, ellipse, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/chassis.rs`, `harlow()`): the factory's V8 wheels.
LENGTH = 4.78
FRONT_OVERHANG = 0.94
WHEELBASE = 2.72
TRACK = (1.58, 1.65)
RADIUS = (0.3433, 0.3513)  # 255/40 R19, 275/40 R19
TIRE_WIDTH = (0.255, 0.275)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_R = (0.380, 0.384)
ARCH_UP = 0.0
SWELL = (0.400, 0.470, 0.590)  # the arches' flares, whole at this radius and gone at these (towards the nose or tail, towards the doors)
RIM = (0.404, 0.424, (0.004, 0.002))  # the narrow lip on them: its edge's radii, how high
SPLITTER = 2.0  # the net's row along the black splitter's upper edge
LIP = (0.955, 0.949)  # and how far out they come, over the tyres
WELL_CLEARANCE = (0.15, 0.032)  # inside the wheels: the front ones steer
# The floor, flat at the chassis' height, behind it rising over the silencers.
PAN = (0.140, [(0.63, 0.48), (1.34, 0.48), (1.40, 0.72), (3.20, 0.72), (3.26, 0.60, 0.140), (3.97, 0.60, 0.315)])
WALL, BESIDE = 1.870, (0.800, 1.620)  # the engine room's rear wall; beside it the footwells reach on to here (across, back)
VALANCE = 0.400  # behind the rear apron the floor is this high

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section


# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards. Along the cabin: 4 the roof's edge, 5 the side
# glass's top, 7 its foot, 8 the shoulder, 9 to 12 close together over and under the crease,
# 14 to 16 the ledge, 18 the sill. On the bonnet 2 and 3 are beside its raised middle's edge, 8
# the wings' crest. The rows run round the nose, over the car and round the tail, their outer
# ends fanned into the wheels' openings.

COLUMNS = 19
AROUND = [0.0, 0.13, 0.26, 0.38, 0.48, 0.565, 0.65, 0.74, 0.83, 0.90, 0.97, 1.04, 1.11, 1.18, 1.25, 1.32, 1.39, 1.46, 1.53]  # metres along the plan
SPOKE = 0.24  # the fans end this far from the wheels' middles


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return AXLES[axle] + reach * c, RADIUS[axle] + reach * s


def round_end(shape, middle, corner, degrees, behind=False):
    """A row round the nose (or the tail): from height `middle` over `corner` into the
    wheel's opening."""
    axle = 1 if behind else 0
    x1, z1 = spoke(axle, degrees)
    t1 = float(form.at(x1))
    t = np.array(AROUND) / AROUND[-1]
    first, last = (form.END, t1) if behind else (0.0, t1)
    t = first + (last - first) * t
    k = np.arange(COLUMNS)
    z = middle + (corner - middle) * form.smooth((k - 2) / 5.0)
    z = z + (z1 - z) * form.smooth((k - 6) / 12.0)
    return shape.round(t, z)


def over(x_middle, crest, crease_x, degrees=None, axle=0, sill=None, cabin=False, shape=None):
    """A row over the car. `x_middle`: on the middle; `crest`: (x, a) of column 8;
    `crease_x`: columns 9 to 12's x at the crease; then to the wheel at `degrees`, or down to
    the sill at (x, z) `sill`."""
    out = np.zeros((COLUMNS, 3))
    xc, ac = crest
    lean = lambda s: x_middle + (xc - x_middle) * s  # noqa: E731
    if cabin:
        # Where roof and side meet on this row, the glass's foot.
        foot = float(form.glass(xc, 0.965))
        lo, hi = 0.96, 1.40
        for _ in range(40):
            z = (lo + hi) / 2
            lo, hi = (z, hi) if form.roof(xc, form.glass(xc, z)) > z else (lo, z)
        ze = max(lo, 1.0)
        ae = float(form.glass(xc, ze))
        for k, share in enumerate((0.0, 0.30, 0.60, 0.84)):
            a = (ae - 0.02) * share
            x = lean(share**2)
            out[k] = x, a, max(float(form.roof(x, a)), float(form.top(x, a)))
        a = ae - 0.022
        out[4] = xc, a, max(float(form.roof(xc, a)), float(form.top(xc, a)))
        for k, t in ((5, 0.14), (6, 0.55), (7, 0.97)):
            z = ze + (0.965 - ze) * t
            out[k] = xc, float(form.glass(xc, z)), z
        out[7, 1] = foot
    else:
        ridge = float(form.RIDGE(x_middle)) / ac if axle == 0 else 0.40
        for k, share in enumerate((0.0, 0.5 * ridge, ridge - 0.005, ridge + 0.055, 0.58, 0.69, 0.80, 0.90)):
            a = ac * share
            # (As the bonnet's front edge or the deck's rear one runs in plan.)
            if axle == 0:
                x = x_middle
                for _ in range(30):
                    x = x + (x_middle - form.lead(x, a)) * 0.7
            else:
                x = lean(share**2.2)
            out[k] = x, a, float(form.top(x, a))
    high = float(form.CREASE(crease_x))
    top = float(form.top(xc, ac))
    out[8] = xc, ac, top
    for k, dz in ((9, 0.042), (10, 0.007), (11, -0.013), (12, -0.046)):
        z = high + dz
        x = xc + (crease_x - xc) * (k - 8) / 2 if k < 10 else crease_x
        out[k] = x, float(shape.beside(x, z)), z
    x12, z12 = out[12][0], out[12][2]
    if sill:
        ledge = float(form.LEDGE(crease_x))
        for k, z in ((13, 0.60), (14, ledge + 0.082), (15, ledge + 0.035), (16, ledge + 0.001), (17, ledge - 0.055)):
            x = crease_x + (sill[0] - crease_x) * (z12 - z) / (z12 - sill[1])
            out[k] = x, float(shape.beside(x, z)), z
        out[18] = sill[0], float(shape.beside(sill[0], sill[1])), sill[1]
    else:
        # (Beside the sills the fans end lower, so that the openings' feet are on the sheet.)
        beside = math.sin(math.radians(degrees)) < 0.1
        x1, z1 = spoke(axle, degrees, 0.31 if beside else SPOKE)
        for k in range(13, 19):
            t = ((k - 12) / 6) ** 1.0
            x, z = x12 + (x1 - x12) * t, z12 + (z1 - z12) * t
            out[k] = x, float(shape.beside(x, z)), z
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cabin, the deck, the tail."""
    out = []
    low = [0.192, 0.208, 0.222, 0.240, 0.265, 0.300, 0.345, 0.382, 0.415, 0.460, 0.500, 0.530, 0.575, 0.630, 0.685, 0.725]
    for i, z in enumerate(low):
        out.append(round_end(shape, z, z + 0.002, 222 - 92 * (i / (len(low) - 1))))
    nose = [(0.028, 0.560, 0.868, 0.600), (0.060, 0.590, 0.868, 0.640), (0.110, 0.625, 0.868, 0.690), (0.180, 0.668, 0.868, 0.740), (0.270, 0.722, 0.867, 0.795), (0.380, 0.785, 0.866, 0.850), (0.500, 0.852, 0.866, 0.905), (0.630, 0.925, 0.866, 0.965), (0.770, 1.005, 0.866, 1.030), (0.920, 1.095, 0.866, 1.105), (1.070, 1.190, 0.866, 1.190), (1.220, 1.300, 0.866, 1.300), (1.360, 1.415, 0.866, 1.415)]
    for i, (x, xc, ac, cx) in enumerate(nose):
        out.append(over(x, (xc, ac), cx, (124, 114, 104, 95, 86, 76, 66, 55, 43, 30, 15, -8, -33)[i], 0, shape=shape))
    cabin = [(1.450, 1.530, 1.390, 0.170), (1.505, 1.640, 1.560, 0.170), (1.580, 1.750, 1.730, 0.170), (1.700, 1.870, 1.860, 0.172), (1.850, 2.000, 2.000, 0.174), (2.020, 2.150, 2.150, 0.176), (2.210, 2.310, 2.310, 0.179), (2.400, 2.470, 2.470, 0.182), (2.600, 2.640, 2.640, 0.185), (2.800, 2.810, 2.810, 0.189), (2.980, 2.970, 2.990, 0.193), (3.130, 3.110, 3.150, 0.198)]
    for x, xc, cx, zs in cabin:
        out.append(over(x, (xc, 0.862), xc, None, 0, (cx, zs), True, shape))
    rear = [(3.270, 3.250, 0.864, 3.240, 211), (3.410, 3.390, 0.868, 3.390, 180), (3.550, 3.530, 0.870, 3.530, 146), (3.690, 3.670, 0.870, 3.670, 116), (3.830, 3.800, 0.868, 3.800, 92), (3.970, 3.920, 0.862, 3.920, 78), (4.110, 4.035, 0.850, 4.030, 66)]
    for x, xc, ac, cx, deg in rear:
        out.append(over(x, (xc, ac), cx, deg, 1, None, True, shape))
    deck = [(4.235, 4.135, 0.828, 4.125, 56), (4.345, 4.220, 0.803, 4.205, 48), (4.445, 4.295, 0.778, 4.275, 41), (4.530, 4.355, 0.756, 4.330, 35), (4.590, 4.400, 0.738, 4.370, 30)]
    for x, xc, ac, cx, deg in deck:
        out.append(over(x, (xc, ac), cx, deg, 1, None, False, shape))
    tail = [(0.978, 0.925), (0.955, 0.905), (0.925, 0.880), (0.885, 0.845), (0.840, 0.808), (0.790, 0.766), (0.740, 0.724), (0.700, 0.690), (0.675, 0.668), (0.650, 0.645), (0.610, 0.607), (0.560, 0.558), (0.515, 0.514), (0.480, 0.480), (0.450, 0.450), (0.425, 0.425), (0.390, 0.390), (0.335, 0.335), (0.275, 0.280), (0.215, 0.225)]
    for i, (z, zc) in enumerate(tail):
        out.append(round_end(shape, z, zc, 24 - 66 * i / (len(tail) - 1), True))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net


def ease(net, shape, first, last, column, held=()):
    """Evens the net out between two rows, from `column` outwards, where the fans round a
    corner meet the rows over the car: every point to the middle of its neighbours, on the
    shape. `held`: rows whose first few columns stay, on an edge."""
    net = net.copy()
    part = (slice(first, last + 1), slice(column, COLUMNS - 1))
    for turn in range(120):
        middle = (net[first - 1 : last, part[1]] + net[first + 1 : last + 2, part[1]]) / 2
        across = (net[part[0], column - 1 : COLUMNS - 2] + net[part[0], column + 1 : COLUMNS]) / 2
        kept = [net[row, column : column + 3].copy() for row in held]
        net[part] += 0.8 * (0.5 * middle + 0.5 * across - net[part])
        for row, points in zip(held, kept):
            net[row, column : column + 3] = points
        if turn % 20 == 19:
            net[part] = shape.onto(net[part].reshape(-1, 3)).reshape(net[part].shape)
    return net


def swell(points, normals):
    """The arches' lips stand out of the sides, each in one upright plane."""
    out = points.copy()
    for axle in (0, 1):
        r = np.hypot(points[:, 0] - AXLES[axle], points[:, 2] - RADIUS[axle] - ARCH_UP)
        whole, end, gone = SWELL
        inwards = (points[:, 0] - AXLES[axle]) * (1 - 2 * axle)
        gone = end + (gone - end) * form.smooth(0.5 + inwards / 0.7)
        t = np.clip((gone - r) / (gone - whole), 0, 1)
        high = form.smooth((points[:, 2] - 0.16) / 0.34) * (points[:, 1] > 0.8)
        out[:, 1] += np.maximum(LIP[axle] - out[:, 1], -0.004) * t * t * (3 - 2 * t) * high
        out[:, 1] += RIM[2][axle] * np.interp(r, RIM[:2], (1, 0)) * high
    return out


def laid(shape):
    net = shape.onto(rows(shape).reshape(-1, 3)).reshape(-1, COLUMNS, 3)
    net = ease(ease(net, shape, 9, 23, 6), shape, 45, 63, 6, (51, 52, 53, 54))
    return surface.Sheet(net, mods=[shape.folded, swell], fit=3, form=lambda points, places: shape.onto(points))


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.185, 12.6)  # how fine the mesh is: metres and degrees from corner to corner
# From the side: the side glass, the post behind the door.
DAYLIGHT = [(1.800, 0.962, 0), (1.905, 1.045), (2.010, 1.105), (2.150, 1.172), (2.300, 1.222), (2.480, 1.254), (2.680, 1.266), (2.880, 1.256), (3.100, 1.218), (3.300, 1.166), (3.480, 1.112), (3.548, 1.090), (3.562, 1.074), (3.540, 1.042), (3.500, 1.012), (3.440, 0.998), (3.250, 0.986), (3.000, 0.975), (2.600, 0.965), (2.200, 0.960)]
POST = ((3.035, 0.965), (3.122, 1.225))
POST_HALF = 0.040
SCREEN_FOOT = [(1.600, 0.0), (1.622, 0.30), (1.668, 0.55), (1.720, 0.70)]  # just behind its lower edge
SCREEN = [(1.585, 0, 0), (1.592, 0.20), (1.622, 0.42), (1.668, 0.61), (1.705, 0.735), (1.728, 0.757), (1.765, 0.752), (1.900, 0.716), (2.060, 0.672), (2.190, 0.634), (2.236, 0.612), (2.250, 0.575), (2.245, 0.40), (2.236, 0.20), (2.234, 0, 0)]
COWL = [(1.478, 0, 0), (1.480, 0.20), (1.476, 0.40), (1.470, 0.47), (1.500, 0.57), (1.570, 0.68), (1.655, 0.765), (1.690, 0.782)]
REAR_GLASS = [(3.350, 0, 0), (3.342, 0.25), (3.312, 0.48), (3.308, 0.548), (3.335, 0.560), (3.600, 0.548), (3.900, 0.532), (4.000, 0.520), (4.060, 0.485), (4.130, 0.390), (4.180, 0.240), (4.200, 0.10), (4.203, 0, 0)]


# The nose's openings seen from ahead (across, height), half of each: corners with their radius.
INTAKE = [(0, 0.391, 0), (0.505, 0.389, 0.010), (0.447, 0.268, 0.030), (0.25, 0.251, 0.4), (0, 0.247, 0)]
FOG = [(0.572, 0.436, 0.014), (0.700, 0.446, 0.25), (0.815, 0.434, 0.022), (0.868, 0.300, 0.010), (0.700, 0.286, 0.4), (0.560, 0.286, 0.014), (0.572, 0.360, 0.030)]
# The head lamp seen from the corner (along `CORNER`'s right, height): from its inner tip along
# the foot to the outer tip and back along the top.
CORNER = ((0.7071, 0.7071, 0), (0, 0, 1), (-0.7071, 0.7071, 0))
INWARDS = (0.7071, -0.7071, 0)
LAMP = [(0.528, 0.713, 0.004), (0.606, 0.624, 0.020), (0.820, 0.616, 0.20), (0.945, 0.654, 0.10), (1.062, 0.748, 0.006), (0.800, 0.738, 0.5)]
# Seen from behind: the hollow panel between the tail lamps, with them; the dark apron's edge.
# (With a corner wherever another line meets it: between two the edge is a chord, some mm off.)
PANEL = [(0, 0.927, 0), (0.384, 0.9202, 0), (0.45, 0.919, 0), (0.632, 0.9075, 0), (0.704, 0.903, 0.050), (0.776, 0.850, 0.040), (0.776, 0.766, 0.045), (0.704, 0.709, 0.050), (0.384, 0.7069, 0), (0, 0.705, 0)]
APRON = [(0.0, 0.432), (0.30, 0.431), (0.625, 0.425), (0.665, 0.400), (0.735, 0.330), (0.805, 0.264), (0.850, 0.246)]
APRON_SIDE = [(4.250, 0.243), (4.140, 0.238), (4.030, 0.236)]
# In the panel a bay for each tail lamp, and where the boot lid's middle part of it ends.
BAY = [(0.394, 0.910, 0.008), (0.699, 0.893, 0.045), (0.764, 0.845, 0.038), (0.764, 0.771, 0.040), (0.699, 0.719, 0.045), (0.394, 0.716, 0.008)]
LID_PANEL = 0.384
MOUTH_DEEP, INTAKE_DEEP, FOG_DEEP, LAMP_DEEP, PANEL_DEEP, BAY_DEEP = 0.085, 0.070, 0.070, 0.048, 0.010, 0.036

# The panels. From ahead (across, height): the bonnet's front edge, from the lamp's inner tip in;
# from above: its sides, from the lamp's top (`LAMP_JOINT`, along the lamp) to the scuttle.
LID_FRONT = [(0.548, 0.722), (0.470, 0.754), (0.350, 0.784), (0.180, 0.800), (0.0, 0.804)]
LAMP_JOINT = (0.820, 0.739)
LID_SIDE = [(0.500, 0.771), (0.600, 0.784), (0.900, 0.783), (1.240, 0.790), (1.500, 0.795)]
# From the side: the front bumper's seam from the lamp's tip to the wheel, the rear one's from the
# panel's end; the door; the line under the wing behind the wheel; the black sill's upper edge.
FRONT_SEAM = [(0.655, 0.722), (0.700, 0.686), (0.760, 0.640)]
REAR_SEAM = [(4.400, 0.700), (4.330, 0.634), (4.265, 0.607), (4.150, 0.604), (4.070, 0.603), (4.035, 0.603), (4.010, 0.603), (3.985, 0.603), (3.965, 0.603), (3.930, 0.603)]
DOOR = [(1.800, 0.962, 0), (1.722, 0.925), (1.668, 0.860), (1.646, 0.780), (1.645, 0.660), (1.660, 0.500), (1.674, 0.360), (1.690, 0.286), (1.735, 0.250), (1.830, 0.242), (2.300, 0.244), (2.600, 0.250), (2.740, 0.268), (2.835, 0.315), (2.915, 0.425), (2.990, 0.580), (3.032, 0.720), (3.042, 0.850), (3.036, 0.976, 0)]
WING_FOOT = [(1.735, 0.250), (1.500, 0.243), (1.300, 0.240), (1.200, 0.240)]
SILL = [(1.200, 0.205), (2.250, 0.208), (3.450, 0.214)]
# The boot lid's side, from the glass's corner to the tail's edge (from above), then down to the
# panel (from behind).
TRUNK_SIDE = [(4.105, 0.516), (4.220, 0.568), (4.350, 0.606), (4.400, 0.617), (4.425, 0.621)]
TRUNK_DOWN = [(0.630, 0.945), (0.631, 0.925), (0.632, 0.9075)]

# The mesh's corners lie on these places of the net: on the body's middle, round the corners
# (from column 6 outwards, where the net's rows fan) and along the cabin.
FANNED = (6.4, 7.2, 8.0, 8.8, 9.7, 10.7, 11.8, 13.0, 14.3, 15.6)


def places_of_mesh():
    nose, tail = (1, 2, 3, 4.5, 6.5, 8, 9, 10.3, 12, 14, 15, 15.5, 16, 16.6, 17.5), (52, 52.5, 53, 54.5, 56, 58, 60, 68, 70, 71.3)
    out = [(u, v) for u in (*nose, *tail) for v in (0, 1.5, 3, 4, 5)]
    out += [(u, v) for u in (18.5, 20, 21.5, 23, 24.5, 26, 27, 28) for v in (0, 1, 2, 4, 5)]
    out += [(u, v) for u in (*range(1, 5, 2), 14.5, 16, 17.5, 19, 20.5, 22, 23.5, 25, *(44 + 1.4 * i for i in range(12)), 69, 71) for v in FANNED]
    out += [(u, v) for u in (26, 27, 28) for v in (6, 7, 8, 9, 13, 15, 17)]
    out += [(u, v) for u in (29, 30, 31, 32) for v in (8, 13, 15, 17)]
    out += [(u, v) for u in range(29, 52) for v in ((0, 1, 2, 3, 4, 5) if u % 2 else (0, 3.5, 4.5))]
    out += [(u, 17) for u in range(33, 42)]
    out += [(u, v) for u in (30, 31, 31.5, 32, 32.5, 33.5) for v in (4, 4.6, 5.3, 6.2, 7)]  # (the windscreen pillar's foot)
    out += [(u, v) for u in (42, 43) for v in (6, 7, 8.4, 9.2, 10, 11, 12, 13, 14, 15, 16, 17)]
    return out


# Tight bends (along which columns or rows; between which rows "u" or columns "v"; at which
# shares of the turn a line of corners lies): the splitter, the nose's lip, the deck's edge, the
# rear bumper, the shoulder.
ACROSS = (0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.5, 11.0, 13.0, 15.0)
BENDS = (
    ((0.0, 1.0, 2.0, 3.0, 3.6), ("u", (14.6, 16.8)), (0.12, 0.5, 0.88)),
    ((31.5, *range(32, 52)), ("v", (7.3, 9.4)), (0.15, 0.5, 0.85)),
)
# The folds: along which rows or columns, between which of the others, the distance from the
# fold's line (x, a, z) and at which of its values lines run.
SIDES = (*range(33, 41), 41, 41.5, 42, 42.5)
FOLDS = (
    ((*ACROSS, 17.0), ("u", (0.5, 5.0)), lambda x, a, z: z - form.SPLITTER[0], (0.005,)),
    ((24.5, 25.2, 26, 26.5, 27, 27.5, *range(28, 33), *SIDES), ("v", (8.6, 13.0)), lambda x, a, z: form.CREASE(x) - z, (0.0, 0.014, 0.040)),
    ((24.0, 24.5, 25.2, 26, 27, 28, 29, 30), ("v", (8.6, 14.0)), lambda x, a, z: form.CREASE(x) - z, (0.085,)),
    ((29, 30, 31, 32, *range(33, 42)), ("v", (12.4, 18.0)), lambda x, a, z: z - form.LEDGE(x), (0.0, 0.028, 0.080)),
    ((17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 28.6), ("v", (1.2, 3.9)), lambda x, a, z: np.abs(a) - form.RIDGE(x), (0.0, 0.016, 0.050)),
    ((*ACROSS, 16.0), ("u", (55.0, 71.0)), lambda x, a, z: z - form.SHELF, (0.0, 0.018, 0.055, 0.100)),
    (ACROSS[:8], ("u", (55.0, 71.0)), lambda x, a, z: z - form.SHELF, (0.155,)),
    ((0.0, 1.0, 2.0, 3.0, 4.0, 4.6, 5.2, 5.8, 6.5, 7.2, 8.0), ("u", (50.5, 55.0)), form.brink, (0.0, -0.030, 0.032)),
    # Round the front corner, where the bumper is widest and mirrors the ground's edge.
    ((6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.5, 15.0, 16.5), ("u", (3.0, 16.0)), lambda x, a, z: z, (0.400, 0.480, 0.570)),
)


def folded_line(line):
    """A line in the side view with corners where it crosses the drawn folds, to bend with them."""
    out = [line[0]]
    for p, q in zip(line, line[1:]):
        hits = []
        for far, values in ((lambda x, z: float(form.CREASE(x)) - z, (0.0, 0.014, 0.040)), (lambda x, z: z - float(form.LEDGE(x)), (0.0, 0.028))):
            f, g = far(*p[:2]), far(*q[:2])
            hits += [(v - f) / (g - f) for v in values if (f - v) * (g - v) < 0]
        out += [tuple(car.lerp(a, b, t) for a, b in zip(p[:2], q[:2])) for t in sorted(hits) if 0.04 < t < 0.96]
        out.append(q)
    return out


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = surface.Skin(sheet, *(grid * g for g in GRID))
        trace, cut = sheet.trace, skin.cut
        end = (sheet.shape[0] - 1, sheet.shape[1] - 1)

        def off_arches(line):
            for axle in (0, 1):
                line = skin.trim(line, f"arch{axle}", False, 0.014)
            return line

        rings = []
        for axle in (0, 1):
            x, z = AXLES[axle], RADIUS[axle] + ARCH_UP
            places = surface.arch(sheet, (x, z), ARCH_R[axle], off_by=0.0042)
            cut("", places, closed=False)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            # (Lines round it, their corners beside the opening's: even strips over its lip.)
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in sheet(places)]
            for out in (0.022, 0.046, 0.110):
                ring = [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1:2] if z + ARCH_R[axle] * s > (0.42 if out > 0.1 else 0.27)]
                # (The outermost not over the front wing's crease.)
                parts = [[q for q in ring if (q[0] < x) == ahead and q[1] < 0.72] for ahead in (True, False)] if out > 0.1 and not axle else [ring]
                rings += [trace(SIDE, part, (x - 0.7, x + 0.7)) for part in parts]

        # Windows, each with a black edge; the scuttle between bonnet and windscreen.
        side = (1.0, 4.6)
        day = curve(DAYLIGHT, STEP * 2, True, 26)
        self.daylight = cut("daylight", trace(SIDE, day, side))
        cut("side glass", trace(SIDE, inset(day, 0.013), side))
        for dx in (-POST_HALF, POST_HALF):
            line = [(car.lerp(POST[0][0], POST[1][0], t) + dx, car.lerp(POST[0][1], POST[1][1], t)) for t in np.linspace(-0.15, 1.15, 6)]
            cut("", skin.trim(trace(SIDE, line, side), "side glass"), closed=False)
        for name, line, near, edge in (("screen", SCREEN, (1.5, 2.4), 0.022), ("rear glass", REAR_GLASS, (3.2, 4.3), 0.024)):
            line = curve(line, STEP * 2.2, turn=28)
            places = trace(TOP, line, near)
            cut("", places, closed=False)
            skin.region(name, places)
            small = trace(TOP, half_inset(line, edge), near)
            cut("", small, closed=False)
            skin.region(name + " in", small)
            if name == "screen":
                screen = places
        foot = screen[: 1 + max(range(len(screen) // 2), key=lambda i: sheet([screen[i]])[0][1])]
        glass = places
        self.scuttle = [*trace(TOP, curve(COWL, STEP * 2.2, turn=28), (1.3, 1.8)), foot[-1]]
        cut("", self.scuttle, closed=False)
        skin.region("cowl", [*self.scuttle, *foot[-2::-1]])

        # The nose's openings with real depth, the lamps open housings.
        nose = (-0.1, 0.75)
        back = (4.0, 4.9)
        for name, view, line, near, depth, way in (
            ("mouth", FRONT, form.MOUTH, nose, MOUTH_DEEP, (1, 0, 0)),
            ("intake", FRONT, INTAKE, nose, INTAKE_DEEP, (1, 0, 0)),
            ("panel", REAR, PANEL, back, PANEL_DEEP, (-1, 0, 0)),
        ):
            line = filleted(line, STEP * 1.8, turn=32)
            places = trace(view, line, near)
            cut("", places, closed=False)
            skin.region(name, places)
            if name == "panel":
                self.panel, outline = places, line
            small = trace(view, half_inset(line, 0.006), near)
            cut("", small, closed=False)
            skin.region(name + " in", small)
            skin.press(name + " in", pressed(depth, way))
        # (The lip round the mouth, the scoop's edge.)
        cut("", trace(FRONT, half_inset(filleted(form.MOUTH, STEP * 1.8, turn=32), -form.MOUTH_LIP), nose), closed=False)
        scoop = filleted(form.SCOOP, STEP * 1.2, True, 32)
        cut("scoop", trace(FRONT, scoop, nose))
        for name, view, line, near, depth, way in (("fog", FRONT, FOG, nose, FOG_DEEP, (0.85, -0.5, 0)), ("lamp", CORNER, LAMP, nose, LAMP_DEEP, INWARDS), ("bay", REAR, BAY, back, BAY_DEEP, (-1, 0, 0))):
            line = filleted(line, STEP * 1.3, True, 32)
            places = cut(name, trace(view, line, near))
            if name == "lamp":
                self.lamp, lamp_line = places, line
            cut(name + " in", trace(view, inset(line, 0.005), near))
            skin.press(name + " in", pressed(depth, way))
        apron = off_arches([*trace(REAR, APRON, back), *trace(SIDE, APRON_SIDE, (3.95, 4.5))])
        cut("", apron, closed=False)
        skin.region("apron", [*apron, (float(end[0]), float(end[1])), (float(end[0]), 0.0)])
        plate = trace(REAR, filleted(form.PLATE, STEP * 1.5, turn=32), back)
        cut("", plate, closed=False)
        skin.region("plate", plate)
        cut("", trace(REAR, half_inset(filleted(form.PLATE, STEP * 1.5, turn=32), 0.014), back), closed=False)

        # The bonnet, between the lamps' tops and the scuttle.
        near_ = lambda line, q: min(range(len(line)), key=lambda i: math.dist(line[i][:2], q))  # noqa: E731
        inner, tip, joint = near_(lamp_line, (0.528, 0.713)), near_(lamp_line, (1.060, 0.747)), near_(lamp_line, LAMP_JOINT)
        around = [self.lamp[(inner + i) % len(self.lamp)] for i in range(len(self.lamp))]  # (along the foot, back along the top)
        tip, joint = ((i - inner) % len(around) for i in (tip, joint))
        self.lid = [around[0], *trace(FRONT, LID_FRONT, nose)]
        side_ = trace(TOP, LID_SIDE, (0.3, 1.75))
        between = [tuple(car.lerp(p, q, t) for p, q in zip(around[joint], side_[0])) for t in (0.33, 0.67)]
        self.lid_side = [around[joint], *between, *side_, self.scuttle[-2]]
        cut("", self.lid, closed=False)
        cut("", self.lid_side, closed=False)
        skin.region("bonnet", [*self.lid[::-1], *around[:joint - 1:-1], *self.lid_side[1:], *self.scuttle[-3::-1]])
        # The door, the wing.
        self.door = trace(SIDE, folded_line(curve(DOOR, STEP * 2.2, False, 30)), side)
        skin.region("door", self.door)
        cut("", skin.trim(self.door, "daylight", False, 0.004), closed=False)
        shoulder = [self.scuttle[-2], self.scuttle[-1], *trace(SIDE, [(1.775, 0.957)], side), self.door[0]]
        cut("", shoulder[1:], closed=False)
        low = off_arches(trace(SIDE, WING_FOOT, side))
        low[0] = min(self.door, key=lambda q: math.dist(q, low[0]))
        cut("", low, closed=False)
        self.wing_seam = off_arches([around[tip], *trace(SIDE, FRONT_SEAM, (0.3, 1.0))])
        cut("", self.wing_seam, closed=False)
        skin.region("fender", [*around[joint : tip - 1 : -1], *self.wing_seam[1:], *low[::-1], *self.door[self.door.index(low[0]) - 1 :: -1], *shoulder[-2::-1], *self.lid_side[-2::-1]])
        sill = off_arches(trace(SIDE, SILL, side))
        cut("", sill, closed=False)
        skin.region("sill", [*sill, (41.6, float(end[1])), (28.4, float(end[1]))])
        self.low = [(SPLITTER, float(v)) for v in (0, 1, 2, 3, 4, 5, 6, 7, 8, 9.5, 11, 13, 15, 17, 18)]
        cut("", off_arches(self.low), closed=False)
        skin.region("front bumper", [*self.wing_seam[::-1], *around[tip - 1 :: -1], *self.lid[1:], (0.0, 0.0), (0.0, float(end[1]))])

        # The boot lid between the lamps, down the middle of the panel; the rear bumper.
        corner = near_([tuple(sheet([q])[0][:2]) for q in glass], (4.060, 0.485))
        # (With a corner on the deck's sharp edge, down to the panel's edge.)
        over = self.level(sheet, np.linspace(5.6, 7.4, 37), ("u", (50.5, 55.0)), form.brink, (0.0,))[0]
        self.brink = over[int(np.abs(sheet(over)[:, 1] - 0.629).argmin())]
        self.trunk = [glass[corner], *trace(TOP, TRUNK_SIDE, (4.0, 4.6)), self.brink, *trace(REAR, TRUNK_DOWN[:-1], back), self.panel[near_(outline, TRUNK_DOWN[-1])]]
        cut("", self.trunk, closed=False)
        top_edge = [q for q, p in zip(self.panel, outline) if p[1] > 0.88 and p[0] < 0.63]
        skin.region("trunk", [*glass[corner:][::-1], *self.trunk[1:], *top_edge[::-1]])
        self.split = skin.trim(trace(REAR, [(LID_PANEL, 0.98), (LID_PANEL, 0.80), (LID_PANEL, 0.65)], back), "panel", True, 0.010)
        cut("", self.split, closed=False)
        start = near_(outline, (0.770, 0.748))
        self.quarter_seam = off_arches([self.panel[start], *trace(SIDE, REAR_SEAM, (3.8, 4.7))])
        cut("", self.quarter_seam, closed=False)
        skin.region("rear bumper", [*self.panel[:start - 1:-1], *self.quarter_seam[1:], (float(end[0]), float(end[1])), (float(end[0]), 0.0)])

        # Strips along every tight bend, the lines a few degrees of it apart.
        names = ("mouth", "scoop", "intake", "fog", "lamp", "panel", "plate", "apron", "daylight", "cowl", "arch0", "arch1")
        for line in rings:
            for piece in self.off(line, ("scoop", "apron", "lamp")):
                cut("", piece, closed=False)
        for along, between, shares in BENDS:
            for line in self.bend(sheet, along, between, shares):
                for piece in self.off(line, names):
                    cut("", piece, closed=False)
        for along, between, far, at in FOLDS:
            if far is form.brink:
                along = sorted([v for v in along if abs(v - self.brink[1]) > 0.35] + [self.brink[1]])
            for line in self.level(sheet, along, between, far, at):
                for piece in self.off(line, names):
                    cut("", piece, closed=False)

        inside = ("mouth in", "intake in", "panel in", "fog in", "lamp in", "bay in")

        def wanted(uv):
            at = skin.flat(uv)
            if any(skin.within(name, at) for name in (*inside, "arch0", "arch1")):
                return False
            # (The glass is nearly flat.)
            glass = any(skin.within(name, at) for name in ("side glass", "screen in", "rear glass in"))
            return not glass or (uv[1] == int(uv[1]) and (int(uv[0]) % 2 == 1 or uv[1] in (0, 2)))

        dense = []
        for line, closed in skin.lines:
            ring = np.array([*line, line[0]] if closed else line)
            for a, b in zip(ring, ring[1:]):
                dense += [a + (b - a) * t for t in (0, 0.2, 0.4, 0.6, 0.8)]
        dense = sheet(np.array(dense))
        places = np.array([q for q in ((float(u), float(v)) for u, v in places_of_mesh()) if q[1] == 0 or wanted(q)])
        far = np.array([np.linalg.norm(dense - q, axis=1).min() for q in sheet(places)])
        # (Behind the front wheel the wing is all but upright: few corners, wide apart, or the
        # file's millimetres show as facets.)
        wing = [q for q in trace(SIDE, [(x, z) for x in (1.38, 1.49, 1.58) for z in (0.48, 0.60)], (1.0, 2.0))]
        at_ = sheet(places)
        far[(at_[:, 0] > 1.28) & (at_[:, 0] < 1.66) & (at_[:, 2] > 0.28) & (at_[:, 2] < 0.72)] = 0
        skin.lattice = wing + [tuple(q) for q, d in zip(places, far) if d > (0.026 if q[1] else 0.012)]

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if x > 1.50 else "Inside"
        if within("arch0") or within("arch1"):
            return None
        if within("daylight"):
            off = x - car.lerp(POST[0][0], POST[1][0], (z - POST[0][1]) / (POST[1][1] - POST[0][1]))
            piece = "Door.R" if off < 0 else "Shell"
            return (piece, "Glass", None) if within("side glass") and abs(off) > POST_HALF else (piece, "Dark", "Trim")
        for name in ("screen", "rear glass"):
            if within(name):
                return "Shell", "Glass" if within(name + " in") else "Dark", None
        # (Nobody sees the inside of the lamps' and openings' floors: the engine and the boot's
        # lining stand before them.)
        if within("lamp"):
            return "Shell", "Dark", None
        if within("panel"):
            return "Hatch" if a < LID_PANEL else "Shell", "Dark", None
        if within("front bumper"):
            dark = any(within(name) for name in ("mouth", "intake", "fog"))
            if c[0] < np.interp(SPLITTER, range(len(self.skin.U)), self.skin.U) - 1e-6:
                return "FrontBumper", "Trim", None  # (the splitter: `Dark` would be an opening)
            return "FrontBumper", "Dark" if dark else "Paint", None if dark else "Inside"
        if within("rear bumper"):
            return ("RearBumper", "Dark", None) if within("apron") else ("RearBumper", "Paint", "Trim")
        if within("trunk"):
            return "Hatch", "Paint", "Trim"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("cowl"):
            return "Shell", "Dark", None  # (over the engine room's wall)
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("fender"):
            return "Fender.R", "Paint", "Inside"
        if z > 1.1 and c[1] < np.interp(4.5, range(len(self.skin.V)), self.skin.V):
            return "Shell", "Paint", "Headliner"
        if within("sill"):
            return "Shell", "Dark", None  # (beside the floor)
        return "Shell", "Paint", cabin


# The pieces whose insides are laid with fewer corners than their outsides: how far off the skin, the tone.
INNER = {"FrontBumper": (0.090, "Inside"), "RearBumper": (0.030, "Trim"), "Bonnet": (0.014, "Inside"), "Door.R": (0.012, "Trim"), "Fender.R": (0.020, "Trim"), "Hatch": (0.020, "Trim")}


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - AXLES[k], z - RADIUS[k] - ARCH_UP) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    daylight = lambda t: made.skin.within("daylight", tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)))  # noqa: E731
    kept, ours = [], {name: [] for name in INNER}
    for t, kind in zip(tris, kinds):
        if kind and where[list(t), 1].max() > 0:  # (not what lies all on the middle)
            kept.append(t)
            mine = kind[0] in INNER and not daylight(t)
            if mine:
                ours[kind[0]].append(t)
            # (Three corners in a line: left out, `weld` mends its neighbours.)
            p, q, r = np.round(where[list(t)], 3)
            if np.linalg.norm(np.cross(q - p, r - p)) >= 2 * car.GRAIN:
                pieces.mesh(kind[0]).face([P(*where[i]) for i in t], kind[1], None if mine else kind[2], skin=True)
    into = carving.inwards(where, kept)
    for name, (off, tone) in INNER.items():
        carving.inner_skin(pieces.mesh(name), P, flat, where, ours[name], into, tone, off)
    openings = [((AXLES[k], RADIUS[k] + ARCH_UP), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    # (Behind the rear apron's lower edge its back, up to the floor.)
    rear = pieces.mesh("RearBumper")
    edges = {(t[j], t[(j + 1) % 3]) for t in kept for j in range(3)}
    low = {a: b for a, b in edges if (b, a) not in edges and min(where[a][0], where[b][0]) > AXLES[1] + 0.2 and max(where[a][2], where[b][2]) < 0.30 and max(where[a][1], where[b][1]) > 1e-6}
    path = [next(a for a in low if a not in low.values())]
    while path[-1] in low:
        path.append(low[path[-1]])
    top, points = [], list(where)
    for i in path:
        x, a, z = where[i]
        off = abs(math.hypot(x - AXLES[1], z - RADIUS[1]) - ARCH_R[1])
        if off < 2e-3:  # (on the arch's edge: it stays)
            top.append(i)
            continue
        top.append(len(points))
        points.append(np.array([max(x - 0.075 * float(form.smooth((x - 4.1) / 0.3)), AXLES[1] + ARCH_R[1] + 0.025), a * 0.965, VALANCE]))
    for i, j, p, q in zip(path, path[1:], top, top[1:]):
        for t in ((j, i, p), (j, p, q)):
            if len(set(t)) == 3:
                kept.append(t)
                rear.face([P(*points[k]) for k in t], "Dark", None, skin=True)
    # (The arch's lip ahead of the wing's seam is the bumper's.)
    lip = lambda p, q: pieces.mesh("FrontBumper" if max(p[0], q[0]) < AXLES[0] and min(p[2], q[2]) < FRONT_SEAM[-1][1] - 0.01 else "Fender.R")  # noqa: E731
    surface.underneath(pieces.mesh("Shell"), P, np.array(points), kept, openings, [pieces.mesh("FrontBumper"), rear], PAN, [lip, None], keep=True)
    walls(pieces, sheet)
    return made


def walls(pieces, sheet):
    """The engine room's rear wall with the footwells beside it, over it a shelf up to the
    windscreen's foot; linings behind the tail (what the boot shows with its lid off)."""
    shell = lambda points, way, front, back=None: pieces.face("Shell", [P(*p) for p in points], way, front, back)  # noqa: E731
    wide, ahead = BESIDE
    top = [(0.0, 0.925), (0.30, 0.922), (0.55, 0.912), (0.70, 0.900), (wide, 0.885)]
    shell([(WALL, 0, 0.20), (WALL, wide, 0.20), *((WALL, a, z) for a, z in top[::-1])], (0, 1, 0), "Inside", "Trim")
    foot = [*SCREEN_FOOT, (1.722, wide)]
    foot = [(x, a, z - 0.007) for x, a, z in sheet(sheet.trace(TOP, foot, (1.3, 2.0)))]
    for (a0, z0), (a1, z1), p, q in zip(top, top[1:], foot, foot[1:]):
        shell([(WALL, a0, z0), (WALL, a1, z1), q, p], (0, 0, 1), "Trim", "Inside")
    side = lambda x, z: float(sheet(sheet.trace(SIDE, [(x, z)], (1.0, 2.4)))[0][1]) - 0.008  # noqa: E731
    shell([(WALL, wide, 0.20), (ahead, wide, 0.20), (ahead, wide, 0.93), (WALL, wide, 0.885)], (1, 0, 0), "Carpet", "Carpet")
    shell([(ahead, wide, 0.24), *((ahead, side(ahead, z), z) for z in (0.24, 0.50, 0.80, 0.90)), (ahead, wide, 0.93)], (0, 1, 0), "Carpet", "Carpet")


# --- Details lifted off the skin -------------------------------------------------------------


NOSE, TAIL = (-0.1, 0.75), (4.0, 4.9)
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)


def seams(w):
    b, sheet = w.made, w.sheet
    w.seam("Bonnet", b.lid, 0.007)
    w.seam("Bonnet", b.lid_side)
    w.seam("Door.R", b.skin.trim(b.door, "daylight", False, 0.004))
    w.seam("Fender.R", b.wing_seam, 0.005)
    w.seam("Hatch", b.trunk)
    w.seam("Hatch", b.split, 0.004)
    w.seam("Shell", b.quarter_seam, 0.005)
    w.seam("Shell", [*b.lamp, b.lamp[0]], 0.0045)
    # The fuel flap, on the left.
    ring = car.Mesh()
    circle = ellipse(4.108, 0.822, 0.073, 0.073, 0, 7)  # (few corners: the model's middle stays the car's)
    surface.seam(sheet, P, ring, sheet.trace(SIDE, [*circle, circle[0]], (3.8, 4.4)), 0.0045, 0.0020)
    for face in ring.faces:
        w.pieces.whole("Shell").face([(-ring.verts[i].x, ring.verts[i].y, ring.verts[i].z) for i in reversed(face)], "Dark")


def head_lamps(w):
    """In each housing from the inner end three slanting bars of light, then the projector in
    its bright open ring, and in the outer tip the amber side lamp, a bright sill under all."""
    mesh = w.pieces.mesh("Shell")
    out = np.array([-0.72, 0.62, 0.30])
    on = lambda outline, back: w.at(CORNER, outline, NOSE, INWARDS, back)  # noqa: E731
    for r in (0.596, 0.646, 0.696):
        low, high = 0.637, 0.7225
        front = on([(r + 0.030, low), (r + 0.062, low), (r + 0.004, high), (r - 0.028, high)], 0.010)
        deep = on([(r + 0.030, low - 0.004), (r + 0.062, low - 0.004), (r + 0.004, high + 0.002), (r - 0.028, high + 0.002)], LAMP_DEEP)
        # (Clear glass by day, a bright line along its outer side.)
        share = [tuple(car.lerp(p, q, 0.36) for p, q in zip(front[i], front[j])) for i, j in ((1, 0), (2, 3))]
        w.face(mesh, [front[0], share[0], share[1], front[3]], "Metal", out)
        w.face(mesh, [share[0], front[1], front[2], share[1]], "HeadLamp", out)
        for i, way in ((0, (0, 0, -1)), (1, (1, 1, 0)), (3, (-1, -1, 0))):
            w.face(mesh, [front[i], front[(i + 1) % 4], deep[(i + 1) % 4], deep[i]], "Trim", way)
    spot = on([(0.852, 0.683)], 0.034)[0]
    w.bowl(mesh, spot, (-0.80, 0.55, 0.05), (0.55, 0.80, 0), ((0.050, -0.010, "Metal"), (0.049, 0.020, "Metal"), (0.040, 0.016, "Trim"), (0.022, 0.002, "Trim")), 12, "HeadLamp")
    amber = [(0.918, 0.655), (0.966, 0.676), (1.030, 0.731), (0.975, 0.734), (0.908, 0.732), (0.928, 0.694)]
    face = on(amber, 0.012)
    w.face(mesh, face, "Indicator", out)
    inner = on([(a - 0.006, z) for a, z in (amber[4], amber[5], amber[0])], LAMP_DEEP)
    for i, (p, q) in enumerate(((4, 5), (5, 0))):
        w.face(mesh, [face[p], face[q], inner[i + 1], inner[i]], "Metal", (-1, -1, 0))
    sill = [(0.612, 0.631), (0.820, 0.623), (0.934, 0.655)]
    a, b = on(sill, 0.006), on([(x, z + 0.006) for x, z in sill], 0.020)
    for i in (0, 1):
        w.face(mesh, [a[i], a[i + 1], b[i + 1], b[i]], "Metal", (-0.5, 0.5, 1))


def fogs(w):
    """In each scoop under the brow a clear strip, and a round fog lamp."""
    mesh = w.pieces.mesh("FrontBumper")
    way = (0.85, -0.5, 0)
    strip = [(0.590, 0.429), (0.700, 0.437), (0.808, 0.427), (0.822, 0.399), (0.700, 0.406), (0.594, 0.402)]
    face, deep = w.at(FRONT, strip, NOSE, way, 0.010), w.at(FRONT, strip, NOSE, way, FOG_DEEP)
    for p, q in ((0, 1), (1, 2)):
        w.face(mesh, [face[p], face[q], face[5 - q], face[5 - p]], "Metal", AHEAD)
        w.face(mesh, [face[5 - q], face[5 - p], deep[5 - p], deep[5 - q]], "Trim", (0, 0, -1))
    spot = w.at(FRONT, [(0.706, 0.344)], NOSE, way, FOG_DEEP - 0.014)[0]
    w.bowl(mesh, spot, (-0.93, 0.36, 0), (0.36, 0.93, 0), ((0.054, 0.0, "Trim"), (0.045, 0.026, "Metal"), (0.036, 0.014, "Metal")), 10, "FogLamp")


def grille(w):
    """A mesh of six-cornered cells in the mouth between two slanting struts, slats below."""
    mesh = w.pieces.mesh("FrontBumper")
    back = 0.060
    size, width = 0.040, 0.0070
    high, low = 0.708, 0.536
    corner = lambda i, j, k: (1.5 * size * i + size * math.cos(math.radians(60 * k)), 0.622 + math.sqrt(3) * size * (j + (i % 2) / 2) + size * math.sin(math.radians(60 * k)))  # noqa: E731
    edges = set()
    for i in range(0, 8):
        for j in range(-3, 4):
            for k in range(6):
                p, q = (tuple(round(c, 4) for c in corner(i, j, n)) for n in (k, k + 1))
                edges.add((min(p, q), max(p, q)))
    strut = lambda z: 0.452 - 0.26 * (z - low)  # noqa: E731
    for p, q in sorted(edges):
        p, q = np.array(p), np.array(q)
        if max(p[0], q[0]) < 1e-6 or max(p[1], q[1]) > high + 0.02 or min(p[1], q[1]) < low - 0.02:
            continue
        ends = []
        for a, b in ((p, q), (q, p)):  # (cut off at the frame)
            t = 0.0
            while t < 1 and not (low <= (a + (b - a) * t)[1] <= high and (a + (b - a) * t)[0] <= strut((a + (b - a) * t)[1])):
                t += 0.05
            ends.append(a + (b - a) * t)
        if np.linalg.norm(ends[1] - ends[0]) < 0.010 or (ends[1] - ends[0]) @ (q - p) < 0:
            continue
        n = np.array([-(q - p)[1], (q - p)[0]]) / np.linalg.norm(q - p) * width / 2
        quad = [ends[0] - n, ends[1] - n, ends[1] + n, ends[0] + n]
        quad = [(max(float(x), 0.0), float(z)) for x, z in quad]
        w.face(mesh, w.at(FRONT, quad, NOSE, BEHIND, back), "Trim", AHEAD)
    for a0, a1, tone in ((0.0, 0.034, "Trim"),):
        w.face(mesh, w.at(FRONT, [(strut(low) + a0, low - 0.012), (strut(low) + a1, low - 0.010), (strut(high) + a1, high), (strut(high) + a0, high)], NOSE, BEHIND, back - 0.018), tone, AHEAD)
    for z, half in ((0.352, 0.485), (0.316, 0.470), (0.281, 0.455)):
        quads = w.at(FRONT, [(a, z + dz) for dz in (0.0, 0.010) for a in (0.0, half * 0.55, half)], NOSE, BEHIND, 0.046)
        for i in (0, 1):
            w.face(mesh, [quads[i], quads[i + 1], quads[i + 4], quads[i + 3]], "Trim", AHEAD)


def tail_lamps(w):
    """In each bay three broad upright bars of red glass, close together, each with a face and
    slanting sides: tail and brake lamps, but the outer bar's outer side, which is the amber
    indicator (as on the car's European version, the user's decision)."""
    mesh = w.pieces.mesh("Shell")
    for a, low, high, lean in ((0.450, 0.728, 0.897, 0.005), (0.562, 0.729, 0.891, 0.008), (0.672, 0.735, 0.879, 0.011)):
        ring = [(-0.045, BAY_DEEP), (-0.030, 0.003), (0.012, 0.001), (0.042, 0.022), (0.043, BAY_DEEP)]
        beside = "Indicator" if a > 0.65 else "TailLamp"
        rows = []
        for z, turn in ((low, lean), (high, -lean)):
            row = []
            middle = w.sheet(w.sheet.trace(REAR, [(a + turn, z)], TAIL))[0][0]
            for d, back in ring:  # (each half as slanting as the panel there)
                x = (w.sheet(w.sheet.trace(REAR, [(a + d + turn, z)], TAIL))[0][0] + middle) / 2
                row.append((x - PANEL_DEEP - back, a + d + turn, z))
            rows.append(row)
        for i, tone, way in ((0, "TailLamp", (1, -1, 0)), (1, "TailBrake", BEHIND), (2, beside, (1, 1, 0)), (3, beside, (0, 1, 0))):
            w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], tone, way)
        w.face(mesh, rows[1], "TailBrake", (0, 0, 1))
        w.face(mesh, rows[0], "TailBrake", (0, 0, -1))


def lamp_carriers(w):
    """What holds a head lamp with the panels off: a plate behind its housing and a leg down to the
    frame rail; behind the tail lamps and the panel between them a lining (seen with the lid off)."""
    shell = w.pieces.mesh("Shell")
    out = [(r, z) for r, z in inset([p[:2] for p in LAMP], 0.004)]
    back = w.at(CORNER, out, NOSE, INWARDS, LAMP_DEEP + 0.012)
    middle = back.mean(axis=0)
    for p, q in zip(back, [*back[1:], back[0]]):
        w.face(shell, [p, q, middle], "Trim", INWARDS)
    x, a, z = middle
    car.solid(shell, [section(x + 0.02, a + d, 0.400, [(0.20, 0), (0.03, 0.16), (0.0, z - 0.42), (0.03, z - 0.39), (0.20, 0.09)]) for d in (-0.030, 0.030)], "Trim")
    line = [q for q in inset([p[:2] for p in PANEL[1:-1]], 0.004) if q[0] > LID_PANEL - 0.03]
    wall = w.at(REAR, line, TAIL, AHEAD, PANEL_DEEP + BAY_DEEP + 0.012)
    middle = wall[[0, -1]].mean(axis=0)
    for p, q in zip(wall, wall[1:]):
        w.face(shell, [p, q, middle], "Trim", AHEAD)


def rear_details(w):
    whole = w.pieces.whole("RearBumper")
    half = w.pieces.mesh("RearBumper")
    # The number plate, blank; reflectors; between them low down the clear and the red lamp.
    surface.plate(w.sheet, P, half, REAR, 0.496, 0.606, 0.260, 0.020, TAIL)
    w.lay(half, SIDE, car.rounded(4.215, 4.365, 0.424, 0.446, (0.006,) * 4, 1), "TailLamp", 0.003, (4.0, 4.6))
    depth = lambda a, z: float(w.sheet(w.sheet.trace(REAR, [(a, z)], TAIL))[0][0])  # noqa: E731
    for a0, a1, tone in ((0.0, 0.052, "RearFog"), (0.056, 0.130, "ReverseLamp")):
        w.lay(half, REAR, [(a0, 0.348), (a1, 0.348), (a1, 0.386), (a0, 0.386)], tone, 0.010, TAIL)
    w.lay(half, REAR, [(0.455, 0.402), (0.612, 0.398), (0.612, 0.414), (0.455, 0.418)], "TailLamp", 0.004, TAIL)
    # The painted part of the apron, a slim band: low in the middle, rising to either side, two
    # fins standing out under it.
    line = [(0.0, 0.330), (0.135, 0.332), (0.200, 0.368), (0.300, 0.388), (0.420, 0.384), (0.474, 0.354), (0.512, 0.290)]
    rings = []
    for a, z in line:
        x = depth(a, z) + 0.022
        rings.append([P(x - 0.020, a, z + 0.002), P(x, a, z), P(x - 0.006, a, z - 0.050), P(x - 0.022, a, z - 0.056)])
    across_car(whole, rings, "Paint")
    for side in (-1, 1):
        fin = [(0.026, 0.004), (0.034, -0.090), (-0.080, -0.105), (-0.020, 0.0)]
        x, z = depth(0.33, 0.35), 0.352
        car.solid(whole, [section(x, side * (0.33 + d), z, fin) for d in (-0.010, 0.010)], "Paint")


def handles(w):
    """The handle: a painted bow over a dark hollow, on the crease."""
    door = w.pieces.mesh("Door.R")
    w.lay(door, SIDE, car.rounded(2.760, 2.922, 0.770, 0.852, (0.034,) * 4, 3), "Dark", 0.002, (2.5, 3.2))
    rings = []
    for x, out, half in ((2.718, 0.002, 0.012), (2.750, 0.026, 0.018), (2.850, 0.034, 0.020), (2.930, 0.026, 0.018), (2.966, 0.002, 0.012)):
        a = max(w.sheet(w.sheet.trace(SIDE, [(x, z)], (2.5, 3.2)))[0][1] for z in (0.80, 0.82))
        rings.append([P(x, a + o, 0.812 + dz) for o, dz in ((out - 0.012, half * 0.8), (out, half), (out + 0.003, 0), (out, -half), (out - 0.012, -half * 0.8))])
    bow = car.Mesh()
    car.solid(bow, rings, "Paint")
    for face in bow.faces:  # (not its back)
        points = [bow.verts[i] for i in face]
        if car.normal(points).normalized().x > -0.2:
            door.face(points, "Paint")
    # Under the glass the skin runs out over the shoulder, and the door's lining cuts that corner: a
    # strip before it, or the driver sees a line of paint there.
    top, low = [(2.28, 0.804, 0.963), (2.60, 0.806, 0.963), (2.82, 0.804, 0.963), (3.02, 0.798, 0.961)], (0.007, -0.026)
    for p, q in zip(top, top[1:]):
        w.pieces.face("Door.R", [P(*p), P(*q), P(q[0], q[1] + low[0], q[2] + low[1]), P(p[0], p[1] + low[0], p[2] + low[1])], (-1, 0, 0), "Trim")


def bonnet_details(w):
    # A vent on either side of the raised middle; the wipers under the bonnet's edge.
    bonnet = w.pieces.mesh("Bonnet")
    w.lay(bonnet, TOP, [(0.592, 0.456), (0.632, 0.462), (0.624, 0.500), (0.614, 0.540), (0.604, 0.580), (0.574, 0.570), (0.581, 0.532), (0.587, 0.494)], "Dark", 0.004, (0.3, 1.2))
    shell = w.pieces.whole("Shell")
    up = lambda x, a: float(w.sheet(w.sheet.trace(TOP, [(x, abs(a))], (1.3, 2.4)))[0][2]) + 0.014  # noqa: E731
    for line in (((-0.50, 1.625), (0.06, 1.545)), ((0.10, 1.548), (0.24, 1.560), (0.38, 1.580), (0.50, 1.606), (0.62, 1.640))):
        half = car.Mesh()
        for (a0, x0), (a1, x1) in zip(line, line[1:]):
            points = [(x0, a0), (x0 + 0.014, a0), (x1 + 0.014, a1), (x1, a1)]
            w.face(half, [(x, a, up(x, a)) for x, a in points], "Dark", (0, 0, 1))
        for face in half.faces:
            shell.face([half.verts[i] for i in face], "Dark")
    # The third brake lamp behind the rear glass's upper edge.
    w.lay("Shell", TOP, [(3.382, 0.0), (3.380, 0.115), (3.398, 0.115), (3.400, 0.0)], "BrakeLamp", 0.003, (3.2, 3.6))


# The driver's eye (the chassis' `eye`, from this nose): x, a, z; the driver sits on the left.
EYE = Vector((2.75, -0.37, 1.07))
CONVEX = (25, 50)
DOOR_GLASS = (0.088, 0.054)
MIRROR_AT = (2.075, 0.962, 1.012)


def mirrors(w):
    pod = ((0.150, 0.20, 0.30), (0.140, 0.52, 0.60), (0.105, 0.88, 0.90), (0.045, 1.07, 1.09), (0.004, 1.10, 1.12))
    foot = ((1.955, 0.848, 0.938, 0.060, 0.020), (1.975, 0.892, 0.946, 0.050, 0.015), (1.990, 0.925, 0.968, 0.044, 0.014))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (AXLES[1], 0.965), pod, foot, power=3.2)
    up = lambda x: float(w.sheet(w.sheet.trace(TOP, [(x, 0.0)], (1.5, 3.3)))[0][2])  # noqa: E731
    behind = Vector((3.75, 0.0, 1.13))
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.58, behind, (0.105, 0.027), (0.012, 0.01, 0.01))


# The wide body's flares, wings drawn out over the wheels (the 5.0 Drift's; skins laid over the plain
# car's fender, shell and bumpers). How much further out each one's lip stands, by the way there from
# the opening's middle (degrees: 0 towards the other axle, 90 up, 180 towards the car's end); where
# from the middle, on the way there, that is all gone.
FLARES = [form.Curve(line, flat=True) for line in ([(0, 0.062), (60, 0.066), (100, 0.066), (131, 0.061), (180, 0.060)], [(0, 0.075), (60, 0.083), (120, 0.083), (180, 0.076)])]
REACH = [form.Curve(line, flat=True) for line in ([(-50, 0.66), (0, 0.690), (25, 0.675), (45, 0.610), (60, 0.555), (90, 0.515), (112, 0.496), (131, 0.482), (150, 0.510), (180, 0.530), (200, 0.505), (220, 0.50)], [(-50, 0.70), (0, 0.735), (25, 0.690), (45, 0.620), (60, 0.570), (90, 0.532), (125, 0.550), (155, 0.600), (180, 0.590), (200, 0.500), (230, 0.48)])]
FLARE_LIP = 0.068  # their bands are flat this far,
FLARE_STEEP = 0.72  # then they fall, steeper at first the smaller this is
FLARE_HOLLOW = 0.12  # and draw the panel round them in a little, so that the bands stand out
FLARE_STEPS = 15
FLARE_FOOT = 0.214  # how low they come: the black sill's upper edge


def around(x, z, axle):
    """How far from an opening's middle, which way (see `FLARES`); there, where a flare's flat lip
    ends and where the flare does."""
    way, up = (x - AXLES[axle]) * (1 - 2 * axle), z - RADIUS[axle] - ARCH_UP
    way, r = (np.degrees(np.arctan2(up, way)) + 90) % 360 - 90, np.hypot(way, up)
    reach = REACH[axle](way)
    return r, way, ARCH_R[axle] + np.minimum(FLARE_LIP, 0.42 * (reach - ARCH_R[axle])), reach


def flared(points):
    """The points of the plain car's side as the flares draw them out."""
    out = np.array(points, float)
    for axle in (0, 1):
        r, way, first, reach = around(out[:, 0], out[:, 2], axle)
        share = np.clip((r - first) / (reach - first), 0, 1)
        t = share**FLARE_STEEP
        hollow = FLARE_HOLLOW * np.clip(np.sin(np.radians(way)), 0, 1) ** 2  # (over the wheel only)
        high = form.smooth((out[:, 2] - 0.09) / 0.12) * form.smooth((out[:, 1] - 0.60) / 0.22)
        out[:, 1] += FLARES[axle](way) * (1 - t * t * (3 - 2 * t) - hollow * 6.75 * share**2 * (1 - share)) * high
    return out


def wide_body(w):
    """The flares: rings round each arch from under the plain lip out over the flare's own and off to
    where it is gone, its edge just over the plain skin; closed at their feet."""
    side_at = lambda x, z: w.sheet(w.sheet.trace(SIDE, [(x, z)], (x - 0.4, x + 0.4)))[0]  # noqa: E731
    shares = (0.0, 0.32, 0.68, 1.0)
    for axle, mesh in ((0, w.pieces.stand_in("WideFender.R", "Fender.R")), (1, w.pieces.mesh("RearFlare.R"))):
        middle, drop = (AXLES[axle], RADIUS[axle] + ARCH_UP), RADIUS[axle] + ARCH_UP - FLARE_FOOT
        near = ARCH_R[axle] - 0.006  # (under the plain lip, or `space.py` takes that for it)

        def place(share, t):
            """(x, z) of the ring at `share` (None: the lip), `t` of the way round."""
            r = near
            for _ in range(8):
                foot = math.degrees(math.asin(drop / r))
                way = car.lerp(-foot, 180 + foot, t)
                if share is not None:
                    reach = float(REACH[axle](way))
                    first = ARCH_R[axle] + min(FLARE_LIP, 0.42 * (reach - ARCH_R[axle]))
                    r = first + share * (reach - first)
            c, s = math.cos(math.radians(way)), math.sin(math.radians(way))
            return middle[0] + (1 - 2 * axle) * r * c, middle[1] + r * s

        columns = []
        for i in range(FLARE_STEPS + 1):
            t = i / FLARE_STEPS
            at = [place(share, t) for share in (None, *shares)]
            plain = np.array([side_at(*q) for q in at])
            wide = flared(plain)
            # (A little proud of the plain skin's flat triangles to its edge.)
            wide[1:, 1] = np.maximum(wide[1:, 1], plain[1:, 1] + 0.003)
            columns.append(([(wide[0, 0], plain[0, 1] - 0.012, wide[0, 2]), *map(tuple, wide)], plain))
        for (a, _), (b, _) in zip(columns, columns[1:]):
            for k in range(len(a) - 1):
                quad = [P(*q) for q in (a[k], a[k + 1], b[k + 1], b[k])]
                # (Outwards; the hem to the opening's middle.)
                x, z = (a[k][0] + b[k][0]) / 2 - middle[0], (a[k][2] + b[k][2]) / 2 - middle[1]
                n = car.normal(quad)
                out = n.x if k else n.y * x - n.z * z
                mesh.face(quad if out > 0 else quad[::-1], "Paint" if k else "Dark")
        for wide, plain in (columns[0], columns[-1]):
            for k in range(1, len(wide) - 1):
                low = [(*p[:1], p[1] - 0.004, p[2]) for p in (plain[k - 1], plain[k])]
                quad = [P(*q) for q in (wide[k], wide[k + 1], low[1], low[0])]
                mesh.face(quad if car.normal(quad).z < 0 else quad[::-1], "Dark")


# --- The parts a stock car hasn't ------------------------------------------------------------


def deck_spoiler(w, mesh, gap=0.022):
    """The low blade along the tail's edge from side to side, a gap under its middle (none: it
    grows out of the lid), its tips settling onto the wings."""
    edge = []
    for t in np.linspace(form.END, form.END - 1.1, 120):  # (the edge in plan, from the middle out)
        q, n = (v[0] for v in form.on_plan(np.array([t])))
        edge.append(q - n * float(form.inset(np.array([t]), q[:1], np.array([0.985]))[0]))
    edge = np.array(edge)
    top = lambda x, a: float(w.sheet(w.sheet.trace(TOP, [(x, a)], (4.0, 4.75)))[0][2])  # noqa: E731
    at = lambda a: float(np.interp(a, edge[:, 1], edge[:, 0]))  # noqa: E731
    rings = []
    for a in (0.0, 0.25, 0.45, 0.58, 0.66, 0.710):
        x, ends = at(a), float(form.smooth((a - 0.52) / 0.20))
        z, lift, chord = top(x - 0.045, a), gap * (1 - ends), 0.105 - 0.035 * ends
        rise = 0.034 * (1 - (0.75 if gap else 1.0) * ends)
        foil = [(-chord, lift - 0.004), (-0.004, rise + 0.3 * lift), (0.012, rise + 0.004 + 0.4 * lift), (0.012, rise - 0.006 + 0.4 * lift), (-0.020, lift + 0.002 - 0.022 * ends), (-chord * 0.75, lift - 0.008)]
        if not gap:
            x, z = x - 0.040 * ends, z - 0.005 * ends
            foil[3:5] = [(0.012, -0.012), (-0.020, -0.010)]
        rings.append([P(x + d, a, z + e) for d, e in foil[::-1]])
    across_car(mesh, rings, "Paint")
    for side in (-1, 1) if gap else ():  # (two feet under it, well forward)
        x = at(0.33) - 0.075
        z = top(x, 0.33)
        car.solid(mesh, [section(x, side * (0.33 + d), z, [(0.018, -0.006), (0.018, 0.022), (-0.018, 0.016), (-0.018, -0.006)]) for d in (-0.012, 0.012)], "Paint")


def add_ons(w):
    """The low blade; the 5.0 Drift's own: a deep splitter, skirts and a diffuser out to its wide
    arches (`flared`), a tall wing with a blade that grows out of the lid."""
    sheet = w.sheet
    deck_spoiler(w, w.pieces.whole("RearSpoiler"))
    wing = w.pieces.whole("RearWing")
    deck_spoiler(w, wing, 0)
    # The front lip, black: a chin under the bumper from arch to arch and a plate standing well out
    # from its foot; at its ends an upright fin before each wheel.
    places = [(SPLITTER, v) for v in (0, 2.5, 4.4, 5.7, 7, 8.5, 10.5, 12.5, 14.5)]
    plain, ways = sheet(places), sheet.normal(np.array(places, float)) * [1, 1, 0]
    foot = flared(plain)
    ways /= np.linalg.norm(ways, axis=1)[:, None]
    ways[0] = (-1, 0, 0)
    lip = w.pieces.whole("FrontLip")
    rings = []
    for k, (p, q, n) in enumerate(zip(foot, plain, ways)):  # (its back stays under the plain bumper)
        far = 1 if k < 5 else 1 - 0.11 * (k - 4)  # (nearer the bumper along the sides)
        ring = ((-0.045, 0.216), (0.004, 0.214), (-0.014, 0.152), (0.080 * far, 0.146), (0.084 * far, 0.128), (-0.045, 0.126))
        rings.append([P(*((q if d == -0.045 else p)[:2] + n[:2] * d), z) for d, z in ring])
    across_car(lip, rings, "Dark")
    for side in (-1, 1):
        fin = []
        for x, low, high in ((0.400, 0.130, 0.150), (0.490, 0.130, 0.235), (0.552, 0.130, 0.330)):
            a = max(float(q[1]) for q in flared(sheet(sheet.trace(SIDE, [(x, z) for z in (0.24, 0.29)], (0.2, 0.8))))) + 0.022
            fin.append([P(x, side * (a + d), z) for d, z in ((0, low), (0.009, low), (-0.001, high), (-0.010, high))])
        car.solid(lip, fin, "Dark")
    # The skirts, black: over the body's black sills, out with the arches at both ends, a blade
    # standing out of their foot.
    ends = [AXLES[k] + (1 - 2 * k) * (math.sqrt(ARCH_R[k] ** 2 - (RADIUS[k] + ARCH_UP - 0.20) ** 2) + 0.012) for k in (0, 1)]
    spans = [ends[0], ends[0] + 0.07, ends[0] + 0.14, ends[0] + 0.25, 1.80, 2.10, 2.40, 2.70, ends[1] - 0.26, ends[1] - 0.15, ends[1] - 0.07, ends[1]]
    rings = []
    plain = sheet(sheet.trace(SIDE, [(x, 0.222) for x in spans], (1.0, 3.6)))
    for k, (x, q, p) in enumerate(zip(spans, flared(plain), plain)):
        out = (0.024, 0.036, 0.046)[k] if k < 3 else 0.050
        ring = ((-0.050, 0.236), (0.024, 0.218), (0.022, 0.158), (out, 0.152), (out + 0.004, 0.134), (-0.060, 0.130))
        rings.append([P(x, float((p if d < 0 else q)[1]) + d, z) for d, z in ring])
    skirt = w.pieces.mesh("SideSkirt.R")
    car.solid(skirt, rings, "Dark")
    fin = []  # (kicked up before the rear wheel)
    for x, high in ((ends[1] - 0.17, 0.150), (ends[1] - 0.07, 0.185), (ends[1], 0.235)):
        a = float(flared(sheet(sheet.trace(SIDE, [(x, 0.235)], (1.0, 3.6))))[0][1]) + 0.022
        fin.append([P(x, a + d, z) for d, z in ((0, 0.140), (0.012, 0.140), (0.002, high), (-0.010, high))])
    car.solid(skirt, fin, "Dark")
    # The diffuser: a black floor rising from under the axle to the bumper's black foot, closed by
    # a plate at each side, four strakes under it.
    tray = w.pieces.whole("Diffuser")
    x0, x1 = 4.08, 4.720
    rise = lambda x: float(np.interp(x, (x0, 4.30, x1), (0.190, 0.196, 0.236)))  # noqa: E731
    half = lambda x: float(np.interp(x, (x0, 4.30, x1), (0.74, 0.74, 0.62)))  # noqa: E731
    car.solid(tray, [[P(x, a, rise(x) + d) for a, d in ((-half(x), 0), (half(x), 0), (half(x), 0.012), (-half(x), 0.012))] for x in (x0, 4.30, x1)], "Dark")
    for a in (0.20, 0.42):
        strake = [(x1 - 0.004, rise(x1) + 0.004), (4.30, rise(4.30) + 0.004), (4.30, 0.180), (4.44, 0.156), (x1 + 0.006, 0.164)]
        for side in (-1, 1):
            car.solid(tray, [section(0, side * a + d, 0, strake) for d in (-0.006, 0.006)], "Dark")
    for side in (-1, 1):
        plate = []
        for x, low, high in ((4.20, 0.180, 0.200), (4.44, 0.156, 0.224), (x1 + 0.006, 0.164, 0.246)):
            plate.append([P(x, side * (half(x) - 0.006) + d, z) for d, z in ((0, low), (0.012, low), (0.012, high), (0, high))])
        car.solid(tray, plate, "Dark")
    # The wing: a broad aerofoil high over the boot lid on two raked stands, its ends upright plates.
    x0, z0, span, chord = 4.44, 1.300, 0.80, 0.285
    foil = [(0.0, 0.0), (chord * 0.35, -0.014), (chord, 0.040), (chord, 0.058), (chord * 0.55, 0.026), (chord * 0.18, 0.026)]
    car.solid(wing, [section(x0, a, z0, foil[::-1]) for a in (-span, 0, span)], "Paint")
    top = lambda x: float(sheet(sheet.trace(TOP, [(x, 0.44)], (4.0, 4.75)))[0][2])  # noqa: E731
    for side in (-1, 1):
        stand = [(4.335, top(4.335) + 0.004), (4.455, top(4.455) + 0.004), (4.565, z0 + 0.002), (4.475, z0 - 0.004)]
        car.solid(wing, [section(0, side * 0.44 + d, 0, stand) for d in (-0.010, 0.010)], "Dark")
        foot = [(x, top(x) + d) for x, d in ((4.315, -0.006), (4.475, -0.006), (4.475, 0.014), (4.315, 0.014))]
        car.solid(wing, [section(0, side * 0.44 + d, 0, foot) for d in (-0.026, 0.026)], "Dark")
        end = [(-0.015, -0.055), (chord + 0.025, -0.040), (chord + 0.035, 0.095), (0.050, 0.075), (-0.015, 0.030)]
        car.solid(wing, [section(x0, side * span + d, z0, end) for d in (-0.005, 0.005)], "Paint")


def build(grid=1.0):
    car.reset()
    pieces = car.Pieces()
    pieces.flat = 0  # (its triangles are laid out for smooth shading: none merged)
    sheet = laid(form.Form())
    w = carving.Work(pieces, body(pieces, sheet, grid), P)
    for part in (seams, head_lamps, fogs, grille, tail_lamps, lamp_carriers, rear_details, handles, bonnet_details, mirrors, wide_body, add_ons):
        part(w)
    surface.plate(sheet, P, pieces.mesh("FrontBumper"), FRONT, 0.392, 0.502, 0.260, 0.012, NOSE)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build(args["grid"])
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], smooth=SMOOTH)
