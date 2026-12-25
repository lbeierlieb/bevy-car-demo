"""The Pipit: a small three-door hatch, closely resembling the three-door supermini of 2020-23
that was built for rallying (proportions from its published dimensions, dimension drawings and
photographs): a short, high bonnet, a big wide mouth low in the nose with a black pocket at each
corner, the head lamps drawn back, the windscreen well forward, the roof falling to the rear over
a rising beltline, broad boxed-out haunches standing off a narrow cabin, a steep tailgate under a
visor of a spoiler, its lamps joined by a dark band, two pipes low in a black apron. No badges,
lettering or copied wheels.

    tools/models/build.sh pipit --out $PWD/target/look/pipit/pipit.model

One wide body for both trims (user's decision): no widebody pieces, no second version. The visor over
the rear glass is the `RearSpoiler`, a part of its own that both trims have.

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said
by formulas in `pipit_form.py` (change the shape there); the rows here only say where the sheet's
lines run. What one sees is drawn as lines in a view and cut into it (`Body`), as `harlow.py`
does, whose helpers for strips along bends and folds it uses.

The body is the real car's in width; `TRACK` is the 1.5's, the 1.6 R4's wheels are the pictures'
`--wide` ones.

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
import pipit_form as form  # noqa: E402
import surface  # noqa: E402
from carving import crossed, followed  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/pipit/chassis.ron`), but for its length, which is the real car's here (the
# chassis keeps 4.0, and `hull_overhang` its box).
LENGTH = 3.995
FRONT_OVERHANG = 0.85
WHEELBASE = 2.56
TRACK = (1.525, 1.555)  # the 1.5's
RADIUS = (0.3015, 0.3015)  # 185/60 R15
TIRE_WIDTH = (0.185, 0.185)
# The 1.6 R4's track and wheels (225/40 R18).
WIDE_TRACK = (1.54, 1.57)
WIDE_RADIUS = (0.3186, 0.3186)
WIDE_TIRE = (0.225, 0.225)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUB = 0.3186  # the arches are round the larger wheels' middles
ARCH_R = (0.366, 0.368)
SWELL = (0.372, 0.408, 0.450)  # the arches' lips: whole at this radius, gone at these (towards the nose or tail, towards the doors)
LIP = (0.899, 0.9045)  # and how far out they come
WELL_CLEARANCE = (0.188, 0.072)  # inside the wheels: the front ones steer, the 1.6 R4's are wider
PAN = (0.150, [(0.53, 0.44), (1.225, 0.44), (1.270, 0.70), (3.000, 0.70), (3.045, 0.57), (3.200, 0.57)])
WALL, BESIDE = 1.010, (0.740, 1.305)  # the engine room's rear wall; beside it the footwells reach on to here (across, back)

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards. Along the cabin: 4 the roof's edge, 5 the side
# glass's top, 7 its foot, 8 the shoulder, 10 and 11 over and under the door's crease and, further
# back, along the haunch's shelf, 14 to 16 the skirt, 18 the sill. On the bonnet 2 and 3 are beside
# its raised middle's edge, 7 the wings' crest. The rows run round the nose, over the car and round
# the tail, their outer ends fanned into the wheels' openings.

COLUMNS = 19
AROUND = [0.0, 0.10, 0.20, 0.30, 0.40, 0.49, 0.56, 0.63, 0.70, 0.76, 0.82, 0.88, 0.94, 1.00, 1.06, 1.11, 1.16, 1.21, 1.27]  # metres along the plan
SPOKE = 0.24  # the fans end this far from the wheels' middles
# Heights of the columns 7 to 12 along the car.
HEIGHTS = {
    7: form.Curve([(0.95, 0.99), (1.30, 0.988), (1.70, 0.984), (2.00, 0.990), (2.30, 1.008), (2.60, 1.043), (2.90, 1.095), (3.08, 1.120), (3.20, 1.112), (3.35, 1.075), (3.50, 1.040), (3.65, 1.010), (3.80, 1.000)], flat=True),
    8: form.Curve([(0.95, 0.955), (1.30, 0.950), (1.70, 0.945), (2.10, 0.945), (2.50, 0.960), (2.80, 0.985), (3.05, 1.000), (3.30, 0.995), (3.50, 0.980), (3.80, 0.960)], flat=True),
    9: form.Curve([(0.80, 0.900), (1.30, 0.910), (2.10, 0.890), (2.50, 0.885), (2.80, 0.900), (3.10, 0.915), (3.40, 0.915), (3.80, 0.900)], flat=True),
    10: form.Curve([(0.60, 0.830), (1.00, 0.870), (1.30, 0.876), (1.70, 0.863), (2.10, 0.846), (2.50, 0.828), (2.80, 0.835), (3.10, 0.850), (3.40, 0.850), (3.80, 0.840)], flat=True),
    11: form.Curve([(0.60, 0.765), (1.00, 0.835), (1.30, 0.846), (1.70, 0.833), (2.10, 0.816), (2.50, 0.782), (2.80, 0.778), (3.10, 0.788), (3.40, 0.790), (3.80, 0.785)], flat=True),
    12: form.Curve([(0.60, 0.710), (1.00, 0.785), (1.30, 0.790), (2.10, 0.755), (2.50, 0.725), (2.80, 0.720), (3.10, 0.736), (3.40, 0.740), (3.80, 0.735)], flat=True),
}


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return AXLES[axle] + reach * c, HUB + reach * s


def round_end(shape, middle, corner, degrees, behind=False, turn=(3, 5.0)):
    """A row round the nose (or the tail), found on the shape from outside: from height `middle`
    over `corner` into the wheel's opening."""
    axle = 1 if behind else 0
    x1, z1 = spoke(axle, degrees)
    t1 = float(form.at(x1))
    t = np.array(AROUND) / AROUND[-1]
    first, last = (form.END, t1) if behind else (0.0, t1)
    t = first + (last - first) * t
    k = np.arange(COLUMNS)
    z = middle + (corner - middle) * form.smooth((k - turn[0]) / turn[1])
    z = z + (z1 - z) * form.smooth((k - 7) / 11.0)
    p, n = form.on_plan(t)
    near, far = np.full(COLUMNS, -0.03), np.full(COLUMNS, 0.40)
    # (The first crossing from outside: steps, then halves.)
    where = lambda s: np.stack([p[:, 0] - n[:, 0] * s, p[:, 1] - n[:, 1] * s, z], axis=1)  # noqa: E731
    steps = np.linspace(-0.03, 0.40, 87)
    out = np.array([shape(where(np.full(COLUMNS, s))) for s in steps])
    for i in range(COLUMNS):
        hit = np.flatnonzero(out[:, i] <= 0)
        j = hit[0] if len(hit) else len(steps) - 1
        near[i], far[i] = steps[max(j - 1, 0)], steps[j]
    for _ in range(20):
        half = (near + far) / 2
        inside = shape(where(half)) <= 0
        near, far = np.where(inside, near, half), np.where(inside, half, far)
    return where((near + far) / 2)


def down(out, x8, degrees, axle, sill, shape, first=8):
    """The columns from `first` on: down the side at x `x8`, then into the wheel's opening at
    `degrees`, or down to the sill at (x, z)."""
    for k in range(first, 13):
        z = float(HEIGHTS[k](x8))
        out[k] = x8, float(shape.beside(x8, z)), z
    x12, z12 = out[12][0], out[12][2]
    if sill:
        skirt = float(form.SKIRT(x8))
        for k, z in ((13, 0.60), (14, 0.44), (15, skirt + 0.060), (16, skirt + 0.008), (17, skirt - 0.012)):
            x = x8 + (sill[0] - x8) * (z12 - z) / (z12 - sill[1])
            out[k] = x, float(shape.beside(x, z)), z
        out[18] = sill[0], float(shape.beside(*sill)), sill[1]
        return
    # (Beside the sills the fans end lower, so that the openings' feet are on the sheet.)
    beside = math.sin(math.radians(degrees)) < 0.1
    x1, z1 = spoke(axle, degrees, 0.30 if beside else SPOKE)
    for k in range(13, 19):
        t = (k - 12) / 6
        x, z = x12 + (x1 - x12) * t, z12 + (z1 - z12) * t
        out[k] = x, float(shape.beside(x, z)), z


def over_nose(x_middle, crest, degrees, shape):
    """A row over the bonnet: `crest`, column 7's place (x, a) on the wing."""
    out = np.zeros((COLUMNS, 3))
    xc, ac = crest
    ridge = float(form.RIDGE(x_middle + 0.05)) / ac
    for k, share in enumerate((0.0, 0.5 * ridge, ridge - 0.03, ridge + 0.06, 0.70, 0.80, 0.90, 1.0)):
        a = ac * share
        x = x_middle
        for _ in range(30):  # (as the bonnet's front edge runs in plan)
            x = x + (x_middle - form.lead(x, a)) * 0.7
        x = max(x, x_middle + (xc - x_middle) * share**2.5) if share > 0.5 else x
        out[k] = x, a, float(form.top(x, a))
    x8 = out[7][0] + 0.02
    high = out[7][2]
    x1, z1 = spoke(0, degrees)
    for k in range(8, 19):  # (falling over the lamp and the wing's side)
        t = (k - 7) / 11
        x, z = x8 + (x1 - x8) * t, high + (z1 - high) * t**0.9
        out[k] = x, float(shape.beside(max(x, 0.42), z)) if x > 0.42 else out[k - 1][1] + 0.02, z
    return out


def over_cabin(x_middle, xc, degrees, axle, sill, shape):
    """A row over the cabin: from the middle to where roof and side meet at `xc`, down the side."""
    out = np.zeros((COLUMNS, 3))
    lo, hi = 0.97, 1.44
    for _ in range(40):  # (where roof and side meet)
        z = (lo + hi) / 2
        lo, hi = (z, hi) if form.roof(xc, form.glass(xc, z)) > z else (lo, z)
    ze = max(lo, 1.0)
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
    """A row across the tailgate's glass at the height `high`, round its pillar at the height
    `corner`, then down the haunch at `xc`."""
    out = np.zeros((COLUMNS, 3))
    a = 0.6
    for _ in range(40):  # (where the glass and the side meet)
        a = float(form.glass(form.tailgate(a, corner), corner))
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        z = high + (corner - high) * share**2
        out[k] = float(form.tailgate((a - 0.02) * share, z)), (a - 0.02) * share, z
    out[4] = float(form.tailgate(a - 0.02, corner)), a - 0.02, corner
    x4, foot = out[4][0], min(float(HEIGHTS[7](xc)), corner - 0.02)
    for k, t in ((5, 0.12), (6, 0.50), (7, 1.0)):
        x, z = x4 + (xc - x4) * t, corner + (foot - corner) * t
        out[k] = x, float(form.glass(x, z)), z
    down(out, xc, degrees, 1, None, shape)
    out[8:, 2] = np.minimum(out[8:, 2], out[7, 2] - 0.012 * np.arange(1, 12))
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cabin, the tailgate, the tail."""
    out = []
    low = [(0.193, 0.193), (0.206, 0.206), (0.220, 0.220), (0.233, 0.233), (0.248, 0.248), (0.270, 0.270), (0.305, 0.305), (0.360, 0.360), (0.425, 0.425), (0.490, 0.490), (0.545, 0.540), (0.585, 0.575), (0.612, 0.602), (0.632, 0.625), (0.652, 0.648), (0.676, 0.674), (0.702, 0.708)]
    for i, (z, zc) in enumerate(low):
        out.append(round_end(shape, z, zc, 211 - 73 * (i / (len(low) - 1))))
    nose = [(0.066, 0.420, 0.590, 133), (0.088, 0.465, 0.625, 127), (0.125, 0.520, 0.655, 121), (0.180, 0.580, 0.685, 114), (0.255, 0.645, 0.710, 107), (0.345, 0.710, 0.727, 100), (0.445, 0.775, 0.735, 93), (0.555, 0.840, 0.738, 85), (0.665, 0.905, 0.736, 76), (0.765, 0.965, 0.728, 67), (0.850, 1.025, 0.722, 57), (0.920, 1.085, 0.722, 46)]
    for x, xc, ac, deg in nose:
        out.append(over_nose(x, (xc, ac), deg, shape))
    front = [(0.985, 1.155, 33), (1.050, 1.225, 18), (1.130, 1.300, 0), (1.230, 1.375, -22)]
    for x, xc, deg in front:
        out.append(over_cabin(x, xc, deg, 0, None, shape))
    sides = [(1.350, 1.460, 1.300, 0.206), (1.480, 1.560, 1.420, 0.206), (1.610, 1.670, 1.570, 0.206), (1.735, 1.780, 1.710, 0.206), (1.870, 1.900, 1.860, 0.206), (2.030, 2.040, 2.030, 0.206), (2.210, 2.200, 2.220, 0.206), (2.400, 2.370, 2.420, 0.206), (2.580, 2.530, 2.600, 0.206), (2.750, 2.670, 2.760, 0.206), (2.900, 2.790, 2.900, 0.206)]
    for x, xc, x18, z18 in sides:
        out.append(over_cabin(x, xc, None, 0, (x18, z18), shape))
    rear = [(3.040, 2.900, 202), (3.170, 3.010, 181), (3.290, 3.115, 158), (3.390, 3.210, 135)]
    for x, xc, deg in rear:
        out.append(over_cabin(x, xc, deg, 1, None, shape))
    gate = [(1.330, 1.325, 3.290, 117), (1.290, 1.280, 3.355, 104), (1.235, 1.230, 3.415, 93), (1.180, 1.180, 3.470, 83), (1.130, 1.135, 3.520, 74), (1.090, 1.100, 3.565, 66), (1.066, 1.076, 3.600, 59)]
    for z, zc, xc, deg in gate:
        out.append(over_gate(z, zc, xc, deg, shape))
    tail = [(1.048, 1.035, 50), (1.030, 1.015, 47), (0.990, 0.980, 44), (0.950, 0.945, 41), (0.925, 0.905, 37), (0.905, 0.875, 34), (0.880, 0.850, 31), (0.840, 0.820, 28), (0.790, 0.780, 25), (0.740, 0.738, 22), (0.695, 0.698, 18), (0.650, 0.655, 15), (0.617, 0.622, 12), (0.603, 0.605, 9), (0.588, 0.588, 6), (0.560, 0.560, 3), (0.510, 0.510, 0), (0.450, 0.450, -4), (0.390, 0.392, -7), (0.320, 0.345, -9), (0.255, 0.315, -11), (0.205, 0.290, -13)]
    for z, zc, deg in tail:
        out.append(round_end(shape, z, zc, deg, True, (3, 5.0) if z > 0.33 else (5, 3.0)))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net


def swell(points, normals):
    """The arches' lips stand out of the sides, each in one upright plane."""
    out = points.copy()
    for axle in (0, 1):
        r = np.hypot(points[:, 0] - AXLES[axle], points[:, 2] - HUB)
        whole, end, gone = SWELL
        inwards = (points[:, 0] - AXLES[axle]) * (1 - 2 * axle)
        gone = end + (gone - end) * form.smooth(0.5 + inwards / 0.7)
        t = np.clip((gone - r) / (gone - whole), 0, 1)
        high = form.smooth((points[:, 2] - 0.20) / 0.20) * (points[:, 1] > 0.75)
        out[:, 1] += np.maximum(LIP[axle] - out[:, 1], 0) * t * t * (3 - 2 * t) * high
    return out


# Where the net's rows and columns fan and bunch, and are evened out (`ease`): rows, columns, first
# and last. Not across the windscreen's foot and the tailgate's edge, where rows lie on two faces:
# the evened net would fold over itself there.
FANS = (((11, 28), (5, 17)), ((15, 20), (1, 4)), ((29, 31), (9, 17)), ((45, 51), (5, 17)), ((52, 55), (9, 17)), ((56, 68), (5, 17)))


def ease(net, shape, turns=6):
    """Evens the net out over `FANS`: every point towards the middle of its neighbours, on the
    shape. (A few turns: the more, the more it bunches in the hollows.)"""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    for (r0, r1), (c0, c1) in FANS:
        some[r0 : r1 + 1, c0 : c1 + 1] = 1
    for _ in range(turns):
        middle = (net[:-2, 1:-1] + net[2:, 1:-1] + net[1:-1, :-2] + net[1:-1, 2:]) / 4
        net[1:-1, 1:-1] += 0.7 * some[1:-1, 1:-1] * (middle - net[1:-1, 1:-1])
        net = np.where(some > 0, shape.onto(net.reshape(-1, 3)).reshape(net.shape), net)
    return net


def laid(shape):
    net = shape.onto(rows(shape).reshape(-1, 3)).reshape(-1, COLUMNS, 3)
    net = ease(net, shape)
    return surface.Sheet(net, mods=[shape.folded, swell], fit=3, form=lambda points, places: shape.onto(points))


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.29, 21.0)  # how fine the mesh is: metres and degrees from corner to corner
# From the side: the side glass with its black frame, the post behind the door.
DAYLIGHT = [(1.286, 0.996, 0), (1.332, 1.060), (1.402, 1.124), (1.512, 1.194), (1.676, 1.274), (1.844, 1.330), (2.020, 1.358), (2.200, 1.371), (2.360, 1.373), (2.520, 1.368), (2.700, 1.350), (2.880, 1.325), (3.010, 1.306), (3.058, 1.286), (3.108, 1.232), (3.126, 1.194), (3.114, 1.162), (3.070, 1.138), (2.900, 1.100), (2.640, 1.052), (2.400, 1.021), (2.200, 1.004), (1.950, 0.993), (1.700, 0.988), (1.500, 0.988)]
POST = ((2.532, 1.045), (2.578, 1.360))
POST_HALF = 0.026
# From above: the windscreen, the bonnet's rear edge.
SCREEN = [(1.000, 0, 0), (1.004, 0.20), (1.027, 0.42), (1.070, 0.585), (1.112, 0.678), (1.138, 0.706), (1.175, 0.708), (1.300, 0.686), (1.500, 0.649), (1.700, 0.611), (1.770, 0.591), (1.796, 0.553), (1.787, 0.480), (1.760, 0.30), (1.746, 0.10), (1.744, 0, 0)]
COWL = [(0.880, 0, 0), (0.882, 0.20), (0.900, 0.40), (0.930, 0.530), (0.970, 0.625), (1.000, 0.670), (1.030, 0.702)]
# From behind: the tailgate's glass; from above and the side, then from behind: all its black
# (its frame, the band with the tail lamps); its lower part's shut line.
REAR_GLASS = [(0, 1.300, 0), (0.470, 1.300, 0.04), (0.549, 1.282, 0.035), (0.604, 1.130, 0.06), (0.592, 1.092, 0.014), (0, 1.088, 0)]
BLACK_ROOF = [(3.288, 0.0), (3.289, 0.25), (3.296, 0.43), (3.310, 0.530)]
ROOF_RAIL = [(1.796, 0.553), (2.000, 0.560), (2.200, 0.561), (2.600, 0.559), (3.000, 0.549), (3.310, 0.530)]
BLACK_SIDE = [(3.360, 1.290), (3.405, 1.243), (3.440, 1.200), (3.475, 1.145), (3.508, 1.092), (3.440, 1.048), (3.372, 1.004), (3.348, 0.980), (3.368, 0.962), (3.480, 0.956), (3.590, 0.955), (3.650, 0.930), (3.705, 0.893)]
# (Its corners on the very curve the lid is folded under, close enough to follow it.)
BLACK_LOW = [(a, float(form.BAND_LOW(a))) for a in (0.700, 0.660, 0.610, 0.560, 0.515, 0.470, 0.425, 0.380, 0.330, 0.280, 0.230, 0.120, 0.0)]
LOW_CORNER = 3  # (where the lid's side meets it)
LID = [(0.560, BLACK_LOW[3][1]), (0.5565, BLACK_LOW[3][1] - 0.011), (0.5475, BLACK_LOW[3][1] - 0.040), (0.535, 0.795), (0.508, 0.730), (0.488, 0.690), (0.458, 0.650), (0.415, 0.626), (0.360, 0.617), (0.180, 0.616), (0.0, 0.616)]
LID_SPLIT = [(0.560, BLACK_LOW[3][1]), (0.548, 0.930), (0.545, 1.000), (0.548, 1.052), (0.578, 1.068)]

# The head lamp seen from the corner (along `CORNER`'s right, height): from its inner foot along
# its lower edge to the tip and back along the top.
CORNER = ((0.7071, 0.7071, 0), (0, 0, 1), (-0.7071, 0.7071, 0))
INWARDS = (0.7071, -0.7071, 0)
LAMP = [(0.474, 0.668, 0.004), (0.661, 0.683, 0.5), (0.790, 0.701, 0.3), (0.885, 0.726, 0.12), (0.960, 0.790, 0.15), (1.050, 0.842, 0.020), (1.063, 0.872, 0.012), (1.020, 0.896, 0.020), (0.916, 0.886, 0.5), (0.700, 0.843, 0.6), (0.4455, 0.753, 0.004)]
# The slit between the lamps (from ahead), its lower and upper edge.
SLIT_LOW = [(0.0, 0.668), (0.20, 0.668), (0.36, 0.668)]
SLIT_HIGH = [(0.0, 0.706), (0.20, 0.706), (0.300, 0.707), (0.350, 0.726)]
# The panels. From ahead: the bonnet's front edge, from the lamp's inner corner in; from above its
# sides, from the lamp's top to the scuttle.
LID_FRONT = [(0.370, 0.766), (0.300, 0.780), (0.200, 0.789), (0.100, 0.791), (0.0, 0.791)]
LID_SIDE = [(0.780, 0.728), (0.880, 0.738), (0.950, 0.735), (1.000, 0.718)]
# From the side: the front bumper's seam from the lamp to the wheel, the rear one's; the door; the
# wing's foot behind the wheel.
FRONT_SEAM = [(0.555, 0.680), (0.625, 0.614), (0.680, 0.560)]
REAR_SEAM = [(3.660, 0.785), (3.605, 0.655), (3.560, 0.550)]
DOOR = [(1.286, 0.996, 0), (1.280, 0.900), (1.277, 0.780), (1.281, 0.650), (1.299, 0.520), (1.316, 0.447), (1.350, 0.362), (1.390, 0.317), (1.445, 0.299), (1.550, 0.298), (2.000, 0.302), (2.240, 0.304), (2.325, 0.315), (2.395, 0.350), (2.455, 0.415), (2.512, 0.520), (2.556, 0.640), (2.585, 0.760), (2.595, 0.870), (2.586, 0.960), (2.566, 1.010), (2.536, 1.038, 0)]
WING_FOOT = [(1.350, 0.362), (1.270, 0.352), (1.190, 0.346), (1.10, 0.343)]
APRON = [(0.0, 0.487), (0.200, 0.487), (0.460, 0.487), (0.520, 0.468), (0.600, 0.402), (0.655, 0.358), (0.710, 0.341), (0.780, 0.339)]
APRON_SIDE = [(3.840, 0.339), (3.780, 0.339), (3.700, 0.339)]
# The tail lamp's edge (`Body.mixed`): from its inner foot out, forward along the side to its point
# and back above.
TAIL_LAMP = [(0.566, 0.872), (0.620, 0.878), (0.672, 0.895), ("x", 3.720, 0.912), ("x", 3.660, 0.940), ("x", 3.600, 0.965), ("x", 3.490, 0.970), ("x", 3.390, 0.977), ("x", 3.392, 0.988), ("x", 3.470, 1.020), ("x", 3.580, 1.040), ("x", 3.690, 1.044), (0.655, 1.042), (0.566, 1.038)]
MOUTH_DEEP, POCKET_DEEP, LAMP_DEEP, TAIL_DEEP = 0.060, 0.055, 0.050, 0.032

ARCHES = ("arch0", "arch1")


def spread(line, step):
    """A line with a corner every `step` at least."""
    out = [line[0]]
    for p, q in zip(line, line[1:]):
        n = max(1, math.ceil(math.dist(p, q) / step))
        out += [tuple(car.lerp(p[k], q[k], i / n) for k in (0, 1)) for i in range(1, n + 1)]
    return out


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = surface.Skin(sheet, *(grid * g for g in GRID))
        trace, cut = sheet.trace, skin.cut
        true = lambda places: followed(sheet, places)  # noqa: E731
        end = (float(sheet.shape[0] - 1), float(sheet.shape[1] - 1))

        def off_arches(line):
            for name in ARCHES:
                line = skin.trim(line, name, False, 0.014)
            return line

        def hold(name, places):
            """An open line, and the region it closes with the middle."""
            cut("", places, closed=False)
            skin.region(name, places)
            return places

        rings = []
        for axle in (0, 1):
            x, z = AXLES[axle], HUB
            places = surface.arch(sheet, (x, z), ARCH_R[axle], off_by=0.0032)
            cut("", places, closed=False)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in sheet(places)]
            for out, every in ((0.016, 2), (0.055, 3)):
                ring = [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1:every] if z + ARCH_R[axle] * s > 0.40]
                rings.append(trace(SIDE, ring, (x - 0.7, x + 0.7)))

        # Windows, each with a black edge; the scuttle between bonnet and windscreen.
        side = (0.9, 3.75)
        day = curve(DAYLIGHT, STEP * 2, True, 26)
        self.daylight = cut("daylight", trace(SIDE, day, side))
        cut("side glass", trace(SIDE, inset(day, 0.012), side))
        for dx in (-POST_HALF, POST_HALF):
            line = [(car.lerp(POST[0][0], POST[1][0], t) + dx, car.lerp(POST[0][1], POST[1][1], t)) for t in np.linspace(-0.15, 1.15, 6)]
            cut("", skin.trim(trace(SIDE, line, side), "daylight", snap=0.004), closed=False)
        line = curve(SCREEN, STEP * 2.2, turn=28)
        screen = hold("screen", trace(TOP, line, (0.9, 1.9)))
        hold("screen in", trace(TOP, half_inset(line, 0.015), (0.9, 1.9)))
        foot = screen[: 1 + max(range(len(screen) // 2), key=lambda i: sheet([screen[i]])[0][1])]
        self.scuttle = [*trace(TOP, curve(COWL, STEP * 2.2, turn=28), (0.75, 1.15)), foot[-1]]
        cut("", self.scuttle, closed=False)
        skin.region("cowl", [*self.scuttle, *foot[-2::-1]])

        # The tailgate: its glass, all its black, the painted lid under it.
        back = (3.2, 4.1)
        self.glass = hold("rear glass", trace(REAR, filleted(REAR_GLASS, STEP * 2, turn=30), back))
        low = trace(REAR, BLACK_LOW, back)
        black = [*trace(TOP, BLACK_ROOF, (3.0, 3.5)), *trace(SIDE, BLACK_SIDE, (3.0, 3.9)), *low]
        hold("black", black)
        # The roof's dark panel between its painted rails, from the windscreen to the black behind.
        first = min(range(len(screen)), key=lambda i: math.dist(sheet([screen[i]])[0][:2], ROOF_RAIL[0]))
        rail = [screen[first], *trace(TOP, ROOF_RAIL[1:-1], (1.7, 3.4)), black[len(BLACK_ROOF) - 1]]
        cut("", rail, closed=False)
        skin.region("roof", [*screen[:first:-1], *rail, *black[len(BLACK_ROOF) - 2 :: -1]])
        corner = low[LOW_CORNER]
        self.lid = true([corner, *trace(REAR, LID[1:], back)])
        cut("", self.lid, closed=False)
        skin.region("lid", [*self.lid, *low[:LOW_CORNER:-1]])
        pillar = black[len(BLACK_ROOF) + 4]
        self.split = true([corner, *trace(REAR, LID_SPLIT[1:], back), pillar])
        cut("", self.split, closed=False)
        skin.region("gate", [*self.split, *black[len(BLACK_ROOF) + 3 :: -1], *low[:LOW_CORNER - 1:-1]])

        # The tail lamps, open housings.
        rim = self.mixed(sheet, TAIL_LAMP)
        self.tail = cut("tail lamp", rim)
        cut("tail lamp in", [skin.unflat(q) for q in inset([skin.flat(q) for q in rim], 0.005)])
        skin.press("tail lamp in", lambda points, places, normals: points - normals * TAIL_DEEP)

        # The nose's openings with real depth, the lamps open housings.
        nose = (-0.2, 0.85)
        line = filleted(form.MOUTH, STEP * 1.8, turn=32)
        hold("mouth", trace(FRONT, line, nose))
        hold("mouth in", trace(FRONT, half_inset(line, 0.008), nose))
        skin.press("mouth in", pressed(MOUTH_DEEP, (1, 0, 0)))
        line = filleted(form.POCKET, STEP * 1.3, True, 32)
        cut("pocket", trace(FRONT, line, nose))
        cut("pocket in", trace(FRONT, inset(line, 0.006), nose))
        skin.press("pocket in", pressed(POCKET_DEEP, (0.8, -0.6, 0)))
        lamp = filleted(LAMP, STEP * 1.3, True, 32)
        self.lamp = cut("lamp", trace(CORNER, lamp, nose))
        cut("lamp in", trace(CORNER, inset(lamp, 0.006), nose))
        skin.press("lamp in", pressed(LAMP_DEEP, INWARDS))
        nearest = lambda line, q: min(range(len(line)), key=lambda i: math.dist(line[i][:2], q))  # noqa: E731
        foot_, inner, tip, joint, seam = (nearest(lamp, q[:2]) for q in (LAMP[0], LAMP[-1], LAMP[6], (0.995, 0.894), LAMP[3]))
        ring = lambda a, b: [self.lamp[i % len(lamp)] for i in range(a, (b if b >= a else b + len(lamp)) + 1)]  # noqa: E731
        slit = [*trace(FRONT, SLIT_HIGH, nose), *ring(inner, foot_), *trace(FRONT, SLIT_LOW[::-1], nose)]
        hold("slit", slit)

        # The bonnet between the lamps' tops and the scuttle; the door, the wing, the bumper.
        self.front = true([self.lamp[inner], *trace(FRONT, LID_FRONT, nose)])
        cut("", self.front, closed=False)
        self.flank = true([self.lamp[joint], *trace(TOP, LID_SIDE, (0.6, 1.1)), self.scuttle[-2]])
        cut("", self.flank, closed=False)
        skin.region("bonnet", [*self.front[::-1], *ring(joint, inner)[::-1][1:], *self.flank[1:], *self.scuttle[-3::-1]])
        self.door = true(trace(SIDE, crossed(curve(DOOR, STEP * 1.3, False, 30), form.CREASE, (0.0, -0.045)), side))
        skin.region("door", self.door)
        cut("", skin.trim(self.door, "daylight", False, 0.004), closed=False)
        shoulder = [self.scuttle[-2], *trace(SIDE, [(1.075, 1.003), (1.110, 1.006), (1.140, 1.006), (1.170, 1.005), (1.205, 1.003), (1.240, 1.001)], (0.95, 1.35)), self.door[0]]
        cut("", shoulder, closed=False)
        for line in ([(1.060, 0.974), (1.120, 0.977), (1.190, 0.974), (1.260, 0.968)], [(1.170, 1.028), (1.225, 1.034), (1.285, 1.034)]):  # (the windscreen's foot runs out into the wing)
            cut("", trace(SIDE, line, (0.95, 1.4)), closed=False)
        low = true(off_arches(trace(SIDE, spread(WING_FOOT, 0.022), side)))
        low[0] = min(self.door, key=lambda q: math.dist(q, low[0]))
        self.low = low
        cut("", low, closed=False)
        self.wing_seam = true(off_arches([self.lamp[seam], *trace(SIDE, FRONT_SEAM, (0.3, 0.8))]))
        cut("", self.wing_seam, closed=False)
        skin.region("fender", [*ring(seam, joint)[::-1], *self.wing_seam[1:], *low[::-1], *self.door[self.door.index(low[0]) - 1 :: -1], *shoulder[-2::-1], *self.flank[-2:0:-1]])
        skin.region("front bumper", [*self.wing_seam[::-1], *ring(inner, seam)[::-1][1:], *self.front[1:], (0.0, 0.0), (0.0, end[1])])

        # The rear bumper and its black apron.
        apron = true(off_arches([*trace(REAR, APRON, back), *trace(SIDE, APRON_SIDE, (3.5, 3.95))]))
        cut("", apron, closed=False)
        skin.region("apron", [*apron, end, (end[0], 0.0)])
        start = len(BLACK_ROOF) + len(BLACK_SIDE) - 1
        self.quarter_seam = true(off_arches([black[start], *trace(SIDE, REAR_SEAM, (3.4, 3.8))]))
        cut("", self.quarter_seam, closed=False)
        skin.region("rear bumper", [*self.lid[::-1], *black[start + 1 + LOW_CORNER : start : -1], *self.quarter_seam, end, (end[0], 0.0)])

        names = ("mouth", "pocket", "lamp", "slit", "black", "apron", "daylight", "cowl", *ARCHES)
        for line in rings:
            for piece in self.off(line, names[:-2]):
                cut("", piece, closed=False)
        for along, between, shares in BENDS:
            for line in self.bend(sheet, along, between, shares):
                for piece in self.off(line, names):
                    cut("", piece, closed=False)
        for line in self.bend(sheet, ACROSS[:8], ("u", (53.6, 57.2)), (0.42, 0.62, 0.88)):  # (the band's edge)
            for piece in self.off(true(line), ("rear glass", "daylight")):
                cut("", piece, closed=False)
        for along, between, far, values in FOLDS:
            for line in self.level(sheet, along, between, far, values):
                for piece in self.off(line, names):
                    cut("", true(piece), closed=False)
        for line in edges():
            for piece in self.off(around(sheet, line), names):
                cut("", true(piece), closed=False)
        # (Where the surface passes the upright, seen level and from a little above, it mirrors the
        # horizon: a line of corners there keeps the edge between light and dark clean.)
        for along, between, leans in UPRIGHT:
            for line in (line for lean in leans for line in self.leaning(sheet, along, between, lean)):
                for piece in self.off(line, names):
                    cut("", piece, closed=False)
        for line in STRIP:
            for piece in self.off(true(trace(FRONT, line, nose)), names):
                cut("", piece, closed=False)
        hollow = filleted(form.HOLLOW, STEP * 1.6, turn=30)
        for by in (0.0, 0.012):
            line = [q for q in half_inset(hollow, by) if q[1] < form.BAND_LOW(q[0]) - 0.013]
            for piece in self.off(true(trace(REAR, line, back)), ("black",)):
                cut("", piece, closed=False)
        for d, some in ((0.011, slice(1, None)), (0.040, slice(2, 6))):  # (the fold under the black band)
            line = trace(REAR, [(a, z - d) for a, z in BLACK_LOW[some]], back)
            for piece in self.off(line, ("black",)):
                cut("", piece, closed=False)
        for name in ("mouth in", "pocket in", "lamp in", "slit", "tail lamp in"):
            skin.plain(name)

    @staticmethod
    def leaning(sheet, along, between, lean):
        """Lines where the sheet's normal points up by `lean`: the first such place on each of the
        rows or columns `along`, in runs without a gap."""
        across, (first, last) = between
        q = np.linspace(first, last, 161)
        lines, line = [], []
        for w in along:
            uv = np.stack([q, np.full(161, w)] if across == "u" else [np.full(161, w), q], axis=1)
            f = sheet.normal(uv)[:, 2] - lean
            hit = np.flatnonzero(f[1:] * f[:-1] < 0)
            if len(hit) and across == "v":  # (not a hair beside the door's crease)
                x, _, z = sheet(uv[hit]).T
                hit = hit[np.abs(z - form.CREASE(x)) > 0.024]
            if len(hit):
                k = hit[0] if not line else min(hit, key=lambda i: abs(q[i] - before))
                before = q[k] + (q[k + 1] - q[k]) * f[k] / (f[k] - f[k + 1])
                if line and abs(before - (line[-1][0] if across == "u" else line[-1][1])) > 1.6:
                    lines.append(line)
                    line = []
                line.append((float(before), float(w)) if across == "u" else (float(w), float(before)))
            elif line:
                lines.append(line)
                line = []
        return [run for run in [*lines, line] if len(run) > 2]

    @staticmethod
    def mixed(sheet, line):
        """Places of a line round the tail's corner: each point from behind (across, height) or,
        with an "x" before it, from the side (along, height)."""
        return [(sheet.trace(SIDE, [q[1:]], (3.0, 3.9)) if q[0] == "x" else sheet.trace(REAR, [q], (3.2, 4.1)))[0] for q in line]

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if 1.05 < x < 3.7 else "Inside"
        if within("arch0") or within("arch1"):
            return None
        if within("daylight"):
            off = x - car.lerp(POST[0][0], POST[1][0], (z - POST[0][1]) / (POST[1][1] - POST[0][1]))
            piece = "Door.R" if off < -POST_HALF else "Shell"  # (the post stays when the door goes)
            return (piece, "Glass", None) if within("side glass") and abs(off) > POST_HALF else (piece, "Dark", "Trim")
        if within("screen"):
            return "Shell", "Glass" if within("screen in") else "Dark", None
        if within("rear glass"):
            return "Hatch", "Glass", None
        if within("black"):
            return "Hatch" if within("gate") else "Shell", "Dark", "Trim"
        if within("roof"):
            return "Shell", "Trim", "Headliner"  # (satin beside the gloss black behind it)
        # (Nobody sees the inside of the lamps' and openings' floors.)
        if within("lamp"):
            return "Shell", "Dark", None
        if within("lid"):
            return "Hatch", "Paint", "Trim"
        if within("front bumper"):
            dark = any(within(name) for name in ("mouth", "pocket", "slit"))
            return "FrontBumper", "Dark" if dark else "Paint", None if dark else "Inside"
        if within("rear bumper"):
            return ("RearBumper", "Dark", None) if within("apron") else ("RearBumper", "Paint", "Trim")
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("cowl"):
            return "Shell", "Dark", None  # (over the engine room's wall)
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("fender"):
            return "Fender.R", "Paint", "Trim"
        if z > 1.2 and c[1] < np.interp(4.5, range(len(self.skin.V)), self.skin.V) and 1.79 < x < 3.29:
            return "Shell", "Paint", "Headliner"
        return "Shell", "Paint", cabin


# Tight bends: along which columns or rows; between which rows "u" or columns "v"; at which shares
# of the turn a line of corners lies.
ACROSS = (0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.5, 11.0, 13.0, 15.0)
BENDS = (
    ((30.0, *range(31, 53)), ("v", (3.0, 5.6)), (0.18, 0.5, 0.82)),
    ((0.0, 2.0, 3.5, 5.0, 6.0, 7.0, 8.0, 9.2, 10.5, 12.0), ("u", (10.5, 16.8)), (0.22, 0.55, 0.88)),
)
# The folds: along which rows or columns, between which of the others, the distance from the
# fold's line (x, a, z) and at which of its values lines run.
SIDES = tuple(range(31, 45))
FOLDS = (
    (sorted((*ACROSS, 5.4, 6.4, 16.5)), ("u", (0.2, 8.0)), lambda x, a, z: z, (form.BLADE - 0.012, form.BLADE, form.BLADE + 0.022, form.BLADE + 0.055)),
    ((17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28), ("v", (0.9, 4.0)), lambda x, a, z: np.abs(a) - form.RIDGE(x), (0.0, 0.040)),
    (SIDES, ("v", (8.6, 13.0)), lambda x, a, z: form.CREASE(x) - z, (0.0, 0.045)),
)


def around(sheet, points):
    """The sheet's places of points said by how far along the body's outline in plan they are and
    how high: each seen straight from outside."""
    out = []
    for t, z in points:
        (q,), (n,) = form.on_plan(np.array([t]))
        view = ((n[1], -n[0], 0), (0, 0, 1), (n[0], n[1], 0))
        out += sheet.trace(view, [(float(q[0] * n[1] - q[1] * n[0]), z)], (q[0] - 0.30, q[0] + 0.30))
    return out


def edges():
    """The body's drawn edges as lines for `around`, with lines beside them where the surface goes
    on rounding, and level lines over the calm faces between them. The haunch's and the corner's
    edges turn by about the angle the shading takes for sharp: a line on them would be sharp here
    and soft there, ragged, so two lines run close beside each, a narrow bevel."""
    at, end = lambda x: float(form.at(x)), form.END  # noqa: E731
    shoulder = [*(at(x) for x in (2.76, 2.88, 3.00, 3.12, 3.25, 3.38, 3.51, 3.63, 3.74, 3.82)), at(3.862), *(end - d for d in (0.76, 0.67, 0.58, 0.50, 0.42))]
    corner = float(form.at(form.CORNER(0.6)))
    beside = [end - d for d in (0.0, 0.12, 0.24, 0.36, 0.47, 0.57, 0.67, 0.77)]
    round_ = [*beside, corner + 0.036, corner + 0.007, corner - 0.007, corner - 0.036, at(3.77)]
    out = [[(t, float(form.SHOULDER(t)) + d) for t in shoulder[2 if abs(d) < 0.02 else 1 :]] for d in (0.012, -0.012, 0.040, -0.040)]
    high = float(form.SHOULDER(corner))
    for d in (0.007, -0.007, 0.036, -0.036):
        out.append([(float(form.at(form.CORNER(z))) + d, z) for z in np.linspace(0.31, high - 0.010 - 0.7 * abs(d), 8)])
    out.append([(t, form.SHELF) for t in beside[:7]])
    for d in (0.0, 0.030):
        out.append([(end - t, form.LEVEL + d) for t in (0.0, 0.12, 0.24, 0.36, 0.47, 0.53, 0.59, 0.65, 0.71, 0.77)])
    out.append([(t, form.SHELF + 0.013) for t in beside[:7]])
    out += [[(t, z) for t in ts] for z, ts in ((0.648, round_), (0.705, [t for t in round_ if t < end - 0.42]))]
    out.append([(at(x), 0.862) for x in (2.98, 3.10, 3.215, 3.33, 3.44)])  # (over the haunch, under the fuel flap)
    skirt = (1.17, 1.24, 1.36, 1.52, 1.72, 1.92, 2.12, 2.28, 2.42, 2.55, 2.68, 2.80, 2.93)
    out += [[(at(x), float(line(x))) for x in skirt] for line in (form.SKIRT, form.SPEAR)]
    return out


# Where the body passes the upright (`Body.leaning`): the sides, the lid under the band.
UPRIGHT = (((30, 30.7, 31.4, 32, 32.7, 41.3, 42, 42.6, 43.3, 44, 45, 46, 47, 48), ("v", (8.6, 15.0)), (0.05,)),
           ((0.0, 1.0, 2.0, 2.5, 3.0, 3.4, 3.8, 4.2, 4.6, 5.0), ("u", (60.6, 64.5)), (0.0,)))

# On the strip between mouth and pocket, seen from ahead: the fin's edge, where it ends above and
# below, and lines over the calm rest.
STRIP = ([(0.602, 0.436), (0.640, 0.436), (0.675, 0.436), (0.712, 0.436)], [(0.625, 0.462), (0.660, 0.462), (0.712, 0.462)], [(0.600, 0.491), (0.650, 0.491), (0.708, 0.491)], [(0.600, 0.410), (0.650, 0.410), (0.712, 0.410)], [(0.599, 0.350), (0.655, 0.350), (0.712, 0.350)], [(0.575, 0.540), (0.640, 0.540), (0.706, 0.540)])


# The pieces whose insides are laid with fewer corners than their outsides: how far off the skin, the tone.
INNER = {"FrontBumper": (0.090, "Inside"), "RearBumper": (0.030, "Trim"), "Bonnet": (0.014, "Inside"), "Door.R": (0.012, "Trim"), "Fender.R": (0.020, "Trim"), "Hatch": (0.020, "Trim")}


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    # (Closer on the bumpers' corners, wider apart on roof and glass.)
    skin.rough = lambda uv: 1.5 if 57 < uv[0] < 71 and uv[1] < 6 else 0.55 if 57 < uv[0] < 71 and uv[1] < 14 else 0.80 if 44 < uv[0] <= 57 and 6 < uv[1] < 11 else 0.70 if 3 < uv[0] < 15 and 5.5 < uv[1] < 14 else 1.9 if 32 < uv[0] < 53 and uv[1] < 3.2 else 1.15 if 29 < uv[0] < 53 and uv[1] < 7 else 1.0
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - AXLES[k], z - HUB) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    glazed = lambda t: skin.within("daylight", tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)))  # noqa: E731
    kept, ours = [], {name: [] for name in INNER}
    for t, kind in zip(tris, kinds):
        if kind and where[list(t), 1].max() > 0:  # (not what lies all on the middle)
            kept.append(t)
            mine = kind[0] in INNER and not glazed(t) and kind[1] != "Glass"
            if mine:
                ours[kind[0]].append(t)
            # (Three corners in a line: left out, `weld` mends its neighbours.)
            p, q, r = np.round(where[list(t)], 3)
            if np.linalg.norm(np.cross(q - p, r - p)) >= 2 * car.GRAIN:
                pieces.mesh(kind[0]).face([P(*where[i]) for i in t], kind[1], None if mine else kind[2], skin=True)
    into = carving.inwards(where, kept)
    for name, (off, tone) in INNER.items():
        carving.inner_skin(pieces.mesh(name), P, flat, where, ours[name], into, tone, off)
    openings = [((AXLES[k], HUB), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    # (The arch's lip ahead of the wing's seam is the bumper's.)
    lip = lambda p, q: pieces.mesh("FrontBumper" if max(p[0], q[0]) < AXLES[0] and min(p[2], q[2]) < FRONT_SEAM[-1][1] - 0.01 else "Fender.R")  # noqa: E731
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [lip, None], keep=True)
    walls(pieces, sheet)
    return made


def walls(pieces, sheet):
    """The engine room's rear wall over the wheel wells with the footwells' sides behind it, and
    over it a shelf up to the windscreen's foot (what is seen over the dash)."""
    shell = lambda points, way, front, back=None: pieces.face("Shell", [P(*p) for p in points], way, front, back)  # noqa: E731
    wide, ahead = BESIDE
    inner, r = TRACK[0] / 2 - TIRE_WIDTH[0] / 2 - WELL_CLEARANCE[0] - 0.004, ARCH_R[0] + 0.004
    arc = [(AXLES[0] + r * math.cos(t), HUB + r * math.sin(t)) for t in np.linspace(math.acos((WALL - AXLES[0]) / r), -0.30, 5)]
    foot = sheet(sheet.trace(TOP, [(1.002, 0.0), (1.006, 0.20), (1.029, 0.42), (1.072, 0.585), (1.114, 0.672), (1.142, 0.730)], (0.9, 1.4)))
    top = [(float(a), min(0.935, float(z) - 0.030)) for _, a, z in foot[:-1]] + [(wide, 0.900)]
    shell([(WALL, a, z) for a, z in ((0, 0.20), (inner, 0.20), (inner, arc[0][1]), (wide, arc[0][1]), *top[::-1])], (0, 1, 0), "Inside", "Trim")
    for (a0, z0), (a1, z1), p, q in zip(top, top[1:], foot, foot[1:]):
        shell([(WALL, a0, z0), (WALL, a1, z1), (q[0], q[1], q[2] - 0.006), (p[0], p[1], p[2] - 0.006)], (0, -1, -1), "Trim", "Inside")
    # The wells' backs behind that wall, lined, and the sides over them, out to the door's front edge.
    for (x0, z0), (x1, z1) in zip(arc, arc[1:]):
        shell([(x0, inner, z0), (x0, wide, z0), (x1, wide, z1), (x1, inner, z1)], (0, -1, 0), "Trim")
    shell([(WALL, inner, 0.20), *((x, inner, z) for x, z in arc)], (-1, 0, 0), "Trim")
    high = 0.960
    shell([*((x, wide, z) for x, z in arc), (ahead, wide, 0.20), (ahead, wide, high), (WALL, wide, top[-1][1])], (1, 0, 0), "Trim", "Trim")
    side = lambda z: float(sheet(sheet.trace(SIDE, [(ahead, z)], (1.0, 1.6)))[0][1]) - 0.0005  # noqa: E731
    shell([(ahead, wide, 0.24), *((ahead, side(z), z) for z in (0.24, 0.34, 0.44, 0.56, 0.68, 0.78, 0.85, 0.89, 0.93, 0.95)), (ahead, wide, high)], (0, 1, 0), "Trim", "Trim")


# --- Details lifted off the skin -------------------------------------------------------------

NOSE, TAIL = (-0.2, 0.85), (3.2, 4.1)
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)


def visor(w):
    """The spoiler over the tailgate's glass: the roof carried on behind the glass, its ends
    coming down the pillars. A part of its own: without it the black above the glass runs smooth to
    the roof."""
    sheet = w.sheet
    over = lambda x, a: sheet(sheet.trace(TOP, [(x, a)], (3.0, 3.6)))[0]  # noqa: E731
    side = lambda x, z: sheet(sheet.trace(SIDE, [(x, z)], (3.0, 3.6)))[0]  # noqa: E731
    roots = [over(3.292, 0.0), over(3.292, 0.16), over(3.294, 0.32), over(3.302, 0.44), over(3.316, 0.52), side(3.368, 1.283), side(3.405, 1.242), side(3.436, 1.203)]
    tips = [(3.708, 0.0, 1.304), (3.706, 0.16, 1.304), (3.698, 0.32, 1.302), (3.681, 0.44, 1.295), (3.652, 0.512, 1.280), (3.598, 0.550, 1.256), (3.520, 0.579, 1.232), (3.452, 0.604, 1.202)]
    rings = []
    for k, (root, tip) in enumerate(zip(roots, tips)):
        root, tip = np.array(root), np.array(tip)
        out = np.array([0, 0, 1.0]) if k < 4 else np.array([0, 0.6, 0.8]) if k == 4 else np.array([0.05, 0.88, 0.47])
        size = np.linalg.norm(tip - root)
        thick = min(0.038, 0.30 * size)
        under = tip - out * thick - np.array([0.012, 0, 0]) * min(1, size / 0.1)
        z = max(under[2] - 0.006, 1.195)
        a = max(under[1] - 0.012, 0.0) if k else 0.0
        # (Its foot inside the glass, or inside the pillar beside it.)
        inner = sheet(sheet.trace(REAR, [(a, z)], (3.2, 4.1)))[0] - np.array([0.030, 0, 0])
        inner[0] = min(inner[0], under[0] - 0.010)
        middle = root + (tip - root) * 0.5 + out * (0.010 * min(1, size / 0.2) + 0.002)
        rings.append([P(*q) for q in (root - out * 0.006, root + out * 0.004, middle, tip, under, inner)])
    carving.across_car(w.pieces.whole("RearSpoiler"), rings, "Dark")


def fins(w):
    """The painted fin over the pocket, over the fog lamp's place: the sheet's own fold beside the
    mouth carried on across the hole, running out to a point."""
    sheet = w.sheet
    rings = []
    for a, up, down in ((0.7035, 0.055, 0.026), (0.722, 0.050, 0.024), (0.752, 0.036, 0.019), (0.776, 0.018, 0.011), (0.795, 0.003, 0.003)):
        z = form.FIN[1]
        face = sheet(sheet.trace(FRONT, [(a, z + up), (a, z + 0.47 * up), (a, z), (a, z - down)], (-0.2, 0.85)))
        deep = 0.045
        rings.append([P(*q) for q in (*face, face[3] + [deep, 0, 0], face[0] + [deep, 0, 0])])
    car.solid(w.pieces.mesh("FrontBumper"), rings, "Paint")


def seams(w):
    b, sheet = w.made, w.sheet
    w.seam("Bonnet", b.front, 0.006)
    w.seam("Bonnet", b.flank)
    w.seam("Door.R", b.skin.trim(b.door, "daylight", False, 0.004))
    w.seam("Fender.R", b.wing_seam, 0.005)
    w.seam("Fender.R", b.low, 0.004)
    w.seam("Hatch", b.lid, 0.006)
    w.seam("Shell", b.quarter_seam, 0.005, 0.0024)
    # The fuel flap, on the left (a flat ring of few corners: the model's middle must stay the
    # car's; the right wiper has some more for it).
    rings = []
    for radius in (0.0757, 0.0803):
        places = sheet.trace(SIDE, surface.ellipse(3.215, 0.898, radius, radius, 0, 8), (2.9, 3.5))
        rings.append([P(x, -a, z) for x, a, z in sheet(places) + sheet.normal(places) * 0.0080])
    for i in range(8):
        j = (i + 1) % 8
        face = [Vector(rings[0][i]), Vector(rings[1][i]), Vector(rings[1][j]), Vector(rings[0][j])]
        w.pieces.whole("Shell").face(face if car.normal(face).x < 0 else face[::-1], "Dark")


def head_lamps(w):
    """In each housing a band of light along its foot and up its outer end, the amber indicator
    in the tip, and three leaning bowls beside each other, each a clear lens deep in a bright
    frame."""
    mesh = w.pieces.mesh("Shell")
    out = np.array([-0.72, 0.62, 0.30])
    on = lambda outline, back: w.at(CORNER, outline, NOSE, INWARDS, back)  # noqa: E731
    outer = [(0.555, 0.688), (0.661, 0.696), (0.788, 0.714), (0.876, 0.738), (0.946, 0.798), (1.038, 0.853)]
    inner = [(0.572, 0.704), (0.664, 0.713), (0.780, 0.731), (0.858, 0.753), (0.922, 0.812), (1.006, 0.868)]
    a, b, deep = on(outer, 0.012), on(inner, 0.012), on([(r - 0.002, z + 0.003) for r, z in inner], LAMP_DEEP)
    for i in range(5):
        w.face(mesh, [a[i], a[i + 1], b[i + 1], b[i]], "Indicator" if i == 4 else "HeadLamp", out)
        w.face(mesh, [b[i], b[i + 1], deep[i + 1], deep[i]], "Metal", (-0.3, 0.1, 1))
    for corners in ([(0.600, 0.719), (0.666, 0.727), (0.698, 0.820), (0.636, 0.797)], [(0.676, 0.729), (0.760, 0.740), (0.798, 0.846), (0.710, 0.824)], [(0.770, 0.743), (0.850, 0.764), (0.908, 0.863), (0.810, 0.850)]):
        middle = np.mean(corners, axis=0)
        small = [tuple(middle + (np.array(q) - middle) * 0.84) for q in corners]
        glass = [tuple(middle + (np.array(q) - middle) * 0.62) for q in corners]
        rim, edge, lens, foot = on(corners, 0.018), on(small, 0.014), on(glass, 0.036), on(corners, LAMP_DEEP)
        for i in range(4):
            j = (i + 1) % 4
            w.face(mesh, [rim[i], rim[j], edge[j], edge[i]], "Metal", out)
            w.face(mesh, [edge[i], edge[j], lens[j], lens[i]], "Trim" if i in (2, 3) else "Metal", out)
        for i, way in ((0, (0, 0, -1)), (3, (-1, -1, 0))):
            w.face(mesh, [rim[i], rim[(i + 1) % 4], foot[(i + 1) % 4], foot[i]], "Trim", way)
        w.face(mesh, lens, "HeadLamp", out)


def lamp_carriers(w):
    """What holds a head lamp with the panels off: a plate behind its housing and a leg down to the
    frame rail."""
    shell = w.pieces.mesh("Shell")
    back = w.at(CORNER, inset([p[:2] for p in LAMP], 0.004), NOSE, INWARDS, LAMP_DEEP + 0.012)
    middle = back.mean(axis=0)
    for p, q in zip(back, [*back[1:], back[0]]):
        w.face(shell, [p, q, middle], "Trim", INWARDS)
    x, a, z = middle
    car.solid(shell, [section(x + 0.005, a + d, 0.400, [(0.030, 0), (0, 0), (0, z - 0.40), (0.030, z - 0.40)]) for d in (-0.030, 0.030)], "Trim")


def tail_lamps(w):
    """In each housing a red bow, open inwards, its two arms meeting in the point on the side;
    inside it the amber indicator over the clear reverse lamp."""
    mesh = w.pieces.mesh("Shell")
    outer = [(0.573, 1.031), (0.655, 1.035), ("x", 3.690, 1.037), ("x", 3.585, 1.032), ("x", 3.475, 1.012), ("x", 3.402, 0.984), ("x", 3.495, 0.977), ("x", 3.605, 0.972), ("x", 3.666, 0.948), ("x", 3.722, 0.921), (0.668, 0.904), (0.620, 0.887), (0.573, 0.881)]
    inner = [(0.573, 1.008), (0.648, 1.010), ("x", 3.725, 1.010), ("x", 3.640, 1.005), ("x", 3.560, 0.998), ("x", 3.520, 0.993), ("x", 3.570, 0.991), ("x", 3.660, 0.984), ("x", 3.704, 0.962), ("x", 3.745, 0.943), (0.655, 0.928), (0.616, 0.914), (0.573, 0.909)]
    a, b = (w.made.mixed(w.sheet, line) for line in (outer, inner))
    put = lambda places, back: w.sheet(places) - w.sheet.normal(places) * back  # noqa: E731
    front, edge, deep = put(a, 0.002), put(b, 0.007), put(b, TAIL_DEEP)
    ways = w.sheet.normal(a)
    middle = np.mean(edge, axis=0)
    for i in range(len(a) - 1):
        way = ways[i] + ways[i + 1]
        tone = "TailLight" if i < 5 else "TailBrake"
        w.face(mesh, [front[i], front[i + 1], edge[i + 1], edge[i]], tone, way)
        w.face(mesh, [edge[i], edge[i + 1], deep[i + 1], deep[i]], "TailLamp", middle - (edge[i] + edge[i + 1]) / 2)
    for i in (0, -1):  # (the arms' inner ends)
        foot = put([a[i]], TAIL_DEEP)[0]
        w.face(mesh, [front[i], edge[i], deep[i], foot], "TailLamp", (0, -1, 0))
    for low, high, tone in ((0.963, 0.996, "Indicator"), (0.922, 0.955, "ReverseLamp")):
        line = [(0.578, low), (0.612, low), (0.643, low), (0.646, high), (0.612, high), (0.578, high)]
        face, back = w.at(REAR, line, TAIL, BEHIND, -0.012), w.at(REAR, line, TAIL, BEHIND, -0.034)
        for p, q in ((0, 1), (1, 2)):
            w.face(mesh, [face[p], face[q], face[5 - q], face[5 - p]], tone, (1, 0.4, 0))
        w.face(mesh, [face[0], face[5], back[5], back[0]], "Metal", (0, -1, 0))
        w.face(mesh, [face[5], face[3], back[3], back[5]], "Metal", (0, 0, 1))


def fogs(w):
    """At each pocket's foot a round fog lamp in its ring."""
    mesh = w.pieces.mesh("FrontBumper")
    spot = w.at(FRONT, [(0.764, 0.338)], NOSE, (0.8, -0.6, 0), POCKET_DEEP - 0.012)[0]
    w.bowl(mesh, spot, (-0.93, 0.36, 0), (0.36, 0.93, 0), ((0.050, 0.0, "Trim"), (0.041, 0.024, "Metal"), (0.033, 0.012, "Metal")), 10, "FogLamp")


def grille(w):
    """In the mouth a bar across under a narrow slot, an upright duct in a frame at each end, and
    between them a mesh of wide six-cornered cells."""
    mesh = w.pieces.mesh("FrontBumper")
    on = lambda line, back: w.at(FRONT, line, NOSE, BEHIND, back)  # noqa: E731
    size, wide, width, back = 0.0285, 1.62, 0.0095, 0.024
    low, high, side = 0.262, 0.492, 0.498
    corner = lambda i, j, k: (wide * (1.5 * size * i + size * math.cos(math.radians(60 * k))), 0.372 + math.sqrt(3) * size * (j + (i % 2) / 2) + size * math.sin(math.radians(60 * k)))  # noqa: E731
    cells = set()
    for i in range(0, 9):
        for j in range(-3, 4):
            for k in range(6):
                p, q = (tuple(round(c, 4) for c in corner(i, j, n)) for n in (k, k + 1))
                cells.add((min(p, q), max(p, q)))
    # (Behind the mesh's middle the cooler, which shows it up.)
    rows = [on([(s, z) for s in (0.0, 0.2, 0.36, 0.44)], 0.046) for z in (0.292, 0.448)]
    for i in range(3):
        w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Headliner", AHEAD)
    keep = lambda q: low <= q[1] <= high and q[0] <= side  # noqa: E731
    for p, q in sorted(cells):
        p, q = np.array(p), np.array(q)
        if max(p[0], q[0]) < 1e-6:
            continue
        ends = []
        for a, b in ((p, q), (q, p)):  # (cut off at the frame)
            t = 0.0
            while t < 1 and not keep(a + (b - a) * t):
                t += 0.05
            ends.append(a + (b - a) * t)
        if np.linalg.norm(ends[1] - ends[0]) < 0.010 or (ends[1] - ends[0]) @ (q - p) < 0:
            continue
        n = np.array([-(q - p)[1], (q - p)[0]]) / np.linalg.norm(q - p) * width / 2
        quad = [(max(float(x), 0.0), float(z)) for x, z in (ends[0] - n, ends[1] - n, ends[1] + n, ends[0] + n)]
        w.face(mesh, on(quad, back), "Trim", AHEAD)
    for z0, z1, end, front in ((0.497, 0.556, 0.553, 0.008), (0.584, 0.593, 0.520, 0.018)):
        rows = [on([(end * s, z) for s in (0.0, 0.5, 0.8, 1.0)], d) for z, d in ((z0, front), (z1, front), (z1, front + 0.045))]
        for i in range(3):
            w.face(mesh, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Trim", AHEAD)
            if front < 0.02:
                w.face(mesh, [rows[1][i], rows[1][i + 1], rows[2][i + 1], rows[2][i]], "Dark", (0, 0, 1))
    ring = [(0.502, 0.272), (0.582, 0.278), (0.585, 0.468), (0.560, 0.488), (0.502, 0.488)]
    small = [(0.515, 0.292), (0.570, 0.294), (0.573, 0.462), (0.554, 0.474), (0.515, 0.474)]
    a, b, deep = on(ring, 0.010), on(small, 0.014), on(small, 0.056)
    for i in range(5):
        j = (i + 1) % 5
        w.face(mesh, [a[i], a[j], b[j], b[i]], "Trim", AHEAD)
        w.face(mesh, [b[i], b[j], deep[j], deep[i]], "Dark", (0, 0.5433 - (small[i][0] + small[j][0]) / 2, 0.383 - (small[i][1] + small[j][1]) / 2))


def front_details(w):
    # The slats between the lamps; the number plate, blank; the wipers.
    mesh = w.pieces.mesh("FrontBumper")
    w.lay(mesh, FRONT, [(0.0, 0.683), (0.330, 0.683), (0.330, 0.690), (0.0, 0.690)], "Trim", 0.004, NOSE)
    surface.plate(w.sheet, P, mesh, FRONT, 0.452, 0.562, 0.260, 0.014, NOSE)
    shell = w.pieces.whole("Shell")
    up = lambda x, a: float(w.sheet(w.sheet.trace(TOP, [(x, abs(a))], (0.8, 1.9)))[0][2]) + 0.014  # noqa: E731
    for line in (((-0.56, 1.150), (-0.25, 1.058), (0.02, 1.018)), ((0.06, 1.018), (0.30, 1.040), (0.36, 1.050), (0.42, 1.062), (0.47, 1.072), (0.53, 1.086), (0.58, 1.098))):
        half = car.Mesh()
        for (a0, x0), (a1, x1) in zip(line, line[1:]):
            points = [(x0, a0), (x0 + 0.014, a0), (x1 + 0.014, a1), (x1, a1)]
            w.face(half, [(x, a, up(x, a)) for x, a in points], "Dark", (0, 0, 1))
        for face in half.faces:
            shell.face([half.verts[i] for i in face], "Dark")


def rear_details(w):
    whole, half = w.pieces.whole("RearBumper"), w.pieces.mesh("RearBumper")
    # On the tailgate the plate, blank, and high behind its glass the third brake lamp.
    surface.plate(w.sheet, P, w.pieces.mesh("Hatch"), REAR, 0.722, 0.832, 0.260, 0.012, TAIL)
    w.lay("Hatch", REAR, [(0.0, 1.224), (0.100, 1.224), (0.100, 1.236), (0.0, 1.236)], "BrakeLamp", 0.003, TAIL)
    # In the apron the red fog lamp in the middle, two fins a side; the reflectors over its ends.
    # (The tailpipes are the game's.)
    w.lay(half, REAR, [(0.0, 0.378), (0.075, 0.378), (0.112, 0.408), (0.0, 0.408)], "RearFog", 0.004, TAIL)
    w.lay(half, REAR, [(0.082, 0.366), (0.150, 0.412), (0.142, 0.418), (0.0, 0.418), (0.0, 0.411), (0.122, 0.411), (0.077, 0.373)], "Trim", 0.006, TAIL)
    w.lay(half, REAR, [(0.652, 0.372), (0.690, 0.352), (0.775, 0.350), (0.772, 0.378)], "TailLamp", 0.004, TAIL)
    for side in (-1, 1):
        for a in (0.205, 0.345):
            x = float(w.sheet(w.sheet.trace(REAR, [(a, 0.33)], TAIL))[0][0])
            fin = [(0.004, 0.060), (0.016, -0.045), (-0.090, -0.075), (-0.050, 0.050)]
            car.solid(whole, [section(x, side * (a + d), 0.33, fin) for d in (-0.005, 0.005)], "Trim")


def handles(w):
    """The handle: a painted bow over a dark hollow."""
    door = w.pieces.mesh("Door.R")
    w.lay(door, SIDE, car.rounded(2.292, 2.420, 0.842, 0.926, (0.034,) * 4, 3), "Inside", 0.002, (2.1, 2.7))
    rings = []
    for x, out, half in ((2.232, 0.002, 0.014), (2.262, 0.024, 0.019), (2.360, 0.031, 0.021), (2.450, 0.025, 0.019), (2.482, 0.002, 0.014)):
        a = max(w.sheet(w.sheet.trace(SIDE, [(x, z)], (2.1, 2.7)))[0][1] for z in (0.876, 0.894))
        rings.append([P(x, a + o, 0.886 + dz) for o, dz in ((out - 0.012, half * 0.8), (out, half), (out + 0.003, 0), (out, -half), (out - 0.012, -half * 0.8))])
    car.solid(door, rings, "Paint")


# The driver's eye (the chassis' `eye`, by its place behind the front wheels): x, a, z; the driver
# sits on the left.
EYE = Vector((2.05, -0.36, 1.14))
CONVEX = (25, 50)
DOOR_GLASS = (0.104, 0.057)
MIRROR_AT = (1.478, 0.912, 1.098)


def mirrors(w):
    pod = ((0.180, 0.30, 0.22), (0.160, 0.66, 0.55), (0.110, 0.95, 0.88), (0.045, 1.09, 1.08), (0.004, 1.10, 1.12))
    foot = ((1.350, 0.770, 1.012, 0.064, 0.024), (1.370, 0.808, 1.024, 0.058, 0.021), (1.388, 0.840, 1.048, 0.054, 0.022))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.2, 0.905), pod, foot, 2.8, "Dark")
    up = lambda x: float(w.sheet(w.sheet.trace(TOP, [(x, 0.0)], (1.0, 3.2)))[0][2])  # noqa: E731
    behind = Vector((3.72, 0.0, 1.16))
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.58, behind, (0.105, 0.030), (0.012, 0.01, 0.01))


def roof_details(w):
    # The fin of the aerial.
    z = float(w.sheet(w.sheet.trace(TOP, [(3.12, 0.0)], (2.8, 3.4)))[0][2])
    rings = [[P(3.12 + dx, a, z + dz - 0.12 * dx) for dx, a, dz in ((front, 0, h), (0.4 * front + 0.05, half, h), (0.080, 0, h), (0.4 * front + 0.05, -half, h))] for h, front, half in ((-0.006, -0.100, 0.028), (0.026, -0.020, 0.013), (0.052, 0.045, 0.004))]
    car.solid(w.pieces.whole("Shell"), rings, "Dark")


# --- The parts a stock car hasn't ------------------------------------------------------------


def add_ons(w):
    sheet = w.sheet
    # The front lip: a thin splitter under the blade, from arch to arch.
    rings = []
    for x, a, z in sheet([(0.0, float(v)) for v in (0, 2, 4, 5, 6, 7, 8, 10, 12)]):
        _, n = form.on_plan(np.array([float(form.outside(np.array([x]), np.array([a]))[1][0])]))
        rings.append([P(x + n[0][0] * d, max(a + n[0][1] * d, 0) if a > 1e-6 else 0.0, z - 0.012 + e) for d, e in ((0.034, 0.0), (0.038, 0.014), (-0.04, 0.020), (-0.04, -0.006))])
    carving.across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The wing: an aerofoil on two stands from the visor's place.
    mesh = w.pieces.whole("RearWing")
    x0, zt, span, chord, lift = 3.45, 1.335, 0.62, 0.23, 0.16
    foil = [(chord, 0.020), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.027)]
    car.solid(mesh, [section(x0, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        stand = [(0.060, -0.100), (-0.060, -0.020), (0.020, lift * 0.5), (0.05, lift + 0.01), (0.11, lift + 0.012), (0.100, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.36 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.05), (chord + 0.03, 0.06)]
        car.solid(mesh, [section(x0, side * span + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.02, LENGTH - 0.075, 0.170, 0.212
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.42, 0.42)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.060), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # Blades under the sills, from arch to arch.
    rings = []
    for x in (1.235, 1.60, 2.00, 2.40, 2.78, 3.020):
        a = float(sheet(sheet.trace(SIDE, [(x, 0.215)], (1.0, 3.2)))[0][1])
        rings.append([P(x, a + da, z) for da, z in ((-0.040, 0.155), (0.022, 0.151), (0.034, 0.160), (0.030, 0.186), (0.002, 0.214), (-0.020, 0.214))])
    car.solid(w.pieces.mesh("SideSkirt.R"), rings, "Paint")


PARTS = (seams, head_lamps, lamp_carriers, tail_lamps, fogs, grille, front_details, fins, rear_details, handles, mirrors, roof_details, visor, add_ons)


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
