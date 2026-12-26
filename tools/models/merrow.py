"""The Merrow: an open two-seater of the early nineties built round a V10, closely resembling the
American V10 roadster of 1992-95 (proportions from its published dimensions, a four-view picture and
photographs): a very long, low bonnet with a dome between high, round wing crowns, a low oval nose with
a wide mouth parted by a cross, teardrop head lamps let into the wings, deep vents behind the front
wheels, the pipes under finned covers along the sills, the cockpit far back behind a low, wrapped
windscreen, a broad fixed hoop behind the seats running out in sails over the deck, soft haunches, a
short tail with wide lamps. No badges, lettering or copied wheels.

    tools/models/build.sh merrow

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said by
formulas in `merrow_form.py` (change the shape there); the rows here only say where the sheet's lines
run. What one sees is drawn as lines in a view and cut into it (`Body`). The sheet
runs over the cockpit as a shelf at the doors' tops, up the hoop's front and down the rear window's
niche; the tub is a region of it pressed down (`tub`), the way through under the hoop a hole whose two
ends are joined by walls (`body`), so the skin stays closed. The windscreen stands on it.

Coordinates while building: x from the nose, a across to the right, z up; `P` turns them into
Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402

import carving  # noqa: E402
import merrow_form as form  # noqa: E402
import surface  # noqa: E402
from carving import across_car, followed  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/merrow/chassis.ron`).
LENGTH = 4.45
FRONT_OVERHANG = 0.875
WHEELBASE = 2.44
TRACK = (1.52, 1.54)
RADIUS = (0.3259, 0.3332)  # 275/40 R17, 335/35 R17
TIRE_WIDTH = (0.275, 0.335)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUBS = RADIUS
ARCH_R = (0.376, 0.383)
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer
# The flat floor the game hangs its pipes by: its height, how wide it is from front to back.
PAN = (0.120, [(0.55, 0.44), (1.25, 0.44), (1.30, 0.70), (2.86, 0.70), (2.91, 0.55), (3.50, 0.55)])
WALL = 1.841  # the engine room's rear wall

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Twenty-one columns from the middle (0) outwards: over the top to 8 on the shoulder, 9 to 20 down the
# side to the sill. The rows run round the nose, over the bonnet and the cockpit's shelf, as rays from
# a line inside the hoop up its front, over it and down the niche, over the deck and round the tail,
# their outer ends fanned into the wheels' openings.

COLUMNS = 21
AROUND = [0.0, 0.10, 0.20, 0.30, 0.40, 0.49, 0.575, 0.655, 0.73, 0.80, 0.865, 0.93, 0.99, 1.05, 1.11, 1.17, 1.23, 1.29, 1.35, 1.41, 1.47]  # shares of the way along the plan
SPOKE = 0.26  # the fans end this far from the wheels' middles
ACROSS_TOP = (0.0, 0.12, 0.25, 0.38, 0.50, 0.61, 0.70, 0.775, 0.835)  # columns 0 to 8
SILLS = (0.735, 0.700, 0.655, 0.600, 0.540, 0.470, 0.400, 0.345, 0.306, 0.265, 0.200, 0.122)


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return AXLES[axle] + reach * c, HUBS[axle] + reach * s


def round_end(shape, middle, corner, degrees, behind=False):
    """A row round the nose (or the tail), found on the shape from outside: from height `middle`
    over `corner` into the wheel's opening."""
    axle = 1 if behind else 0
    x1, z1 = spoke(axle, degrees)
    t1 = float(form.at(x1))
    t = np.array(AROUND) / AROUND[-1]
    first, last = (form.END, t1) if behind else (0.0, t1)
    t = first + (last - first) * t
    k = np.arange(COLUMNS)
    z = middle + (corner - middle) * form.smooth((k - 2) / 7.0)
    z = z + (z1 - z) * form.smooth((k - 8) / 12.0)
    p, n = form.on_plan(t)
    # (The first crossing from outside: steps, then halves.)
    where = lambda s: np.stack([p[:, 0] - n[:, 0] * s, p[:, 1] - n[:, 1] * s, z], axis=1)  # noqa: E731
    steps = np.linspace(-0.03, 0.72, 151)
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


def half_width(x):
    return float(form.on_plan(np.array([float(form.at(x))]))[0][0, 1])


def over(shape, x_middle, x_edge, degrees=None, axle=0, sill=None, ray=None):
    """A row over the car: along the middle at `x_middle`, at the shoulder at `x_edge` (or on the
    `ray` over the hoop, in degrees), then into the wheel's opening at `degrees`, or down to the
    sill at (x, z)."""
    out = np.zeros((COLUMNS, 3))
    scale = 1.0 if ray else min(1.0, (half_width(max(x_edge, 0.2)) - 0.075) / ACROSS_TOP[-1])
    a = np.array(ACROSS_TOP) * scale
    if ray:  # (the sails' insides stand between two columns)
        a += (np.array(HOOP_ACROSS) - a) * np.interp(ray, (20, 42, 112, 132), (0, 1, 1, 0))
    k = np.arange(9)
    if ray:
        out[:9] = shape.ray(PIVOT, ray, a)
    else:
        x = x_middle + (x_edge - x_middle) * (k / 8) ** 2.2
        out[:9] = np.stack([x, a, shape.height(x, a)], axis=1)
    x8, a8, z8 = out[8]
    if sill:
        z = np.minimum(SILLS, z8 - 0.02 * np.arange(1, 13))
        z[-1] = sill[1]
        x = x8 + (sill[0] - x8) * (z8 - z) / (z8 - sill[1])
    else:
        x1, z1 = spoke(axle, degrees)
        t = np.arange(1, 13) / 12
        x, z = x8 + (x1 - x8) * t, z8 + (z1 - z8) * t**0.92
    out[9:] = np.stack([x, np.maximum(shape.beside(x, z), a8 * 0.9), z], axis=1)
    return out


PIVOT = (3.25, 0.55)  # (x, z) of the line inside the hoop its rows spread from
RAYS = (137, 132.5, 128, 122, 116, 110.5, 105.5, 100.5, 96.5, 93.7, 91.2, 88.2, 85, 81.8, 79, 76.5, 73, 68, 62.5, 56.5, 50, 44, 38, 33, 28.5)
HOOP_ACROSS = (0.0, 0.14, 0.28, 0.41, 0.515, 0.574, 0.606, 0.665, 0.79)  # its columns there


def rows(shape):
    """The net: the nose, the bonnet, the cockpit's shelf, the hoop, the deck, the tail."""
    out = []
    nose = [0.100, 0.114, 0.129, 0.146, 0.164, 0.182, 0.200, 0.219, 0.240, 0.265, 0.300, 0.340, 0.380, 0.417, 0.452, 0.486, 0.518]
    for i, z in enumerate(nose):
        t = i / (len(nose) - 1)
        out.append(round_end(shape, z, z + 0.045 * float(form.fades(z, (0.15, 0.20, 0.24, 0.32))), 222 - 66 * t))
    for x, xe, deg in ((0.076, 0.350, 151), (0.110, 0.400, 147), (0.155, 0.450, 143), (0.210, 0.505, 138), (0.280, 0.565, 132), (0.360, 0.630, 125), (0.450, 0.695, 117), (0.550, 0.765, 108), (0.650, 0.835, 98), (0.760, 0.910, 87), (0.870, 0.985, 74), (0.980, 1.065, 59), (1.090, 1.145, 41), (1.200, 1.220, 16), (1.310, 1.290, -34)):
        out.append(over(shape, x, xe, deg))
    for x, x20 in ((1.420, 1.285), (1.530, 1.405), (1.640, 1.530), (1.750, 1.665), (1.870, 1.805), (2.000, 1.950), (2.140, 2.100), (2.280, 2.250), (2.420, 2.400), (2.550, 2.540), (2.660, 2.665), (2.770, 2.780), (2.870, 2.880)):
        out.append(over(shape, x, x - 0.03 * (2.4 - x), None, 0, (x20, 0.115)))
    spokes = lambda x: float(np.interp(x, (2.94, 3.00, 3.08, 3.20, 3.31, 3.42, 3.55, 3.70, 3.85, 4.00, 4.10), (214, 176, 150, 119, 93, 72, 54, 38, 26, 16, 10)))  # noqa: E731
    for ray in RAYS:
        x = PIVOT[0] + 0.28 / math.tan(math.radians(ray))
        out.append(over(shape, x, x, spokes(x), 1, None, ray))
    for x, xe in ((3.860, 3.835), (3.950, 3.910), (4.035, 3.975), (4.110, 4.030), (4.175, 4.075), (4.230, 4.110), (4.275, 4.140)):
        out.append(over(shape, x, xe, spokes(xe), 1))
    tail = [0.785, 0.758, 0.725, 0.690, 0.650, 0.610, 0.578, 0.556, 0.542, 0.530, 0.519, 0.507, 0.494, 0.476, 0.452, 0.425, 0.395, 0.365, 0.337, 0.312, 0.288, 0.264, 0.240]
    for i, z in enumerate(tail):
        t = i / (len(tail) - 1)
        out.append(round_end(shape, z, z - 0.03 * max(0.0, (z - 0.56) / 0.2) - 0.035 * min(1.0, max(0.0, (0.51 - z) / 0.22)) * min(1.0, (z - 0.19) / 0.10) - 0.02 * float(form.fades(z, (0.42, 0.48, 0.52, 0.58))), 8 - 44 * t, True))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net


NOSE_ROWS, TAIL_ROWS = 17, 23


def ease(net, shape, turns=6):
    """Evens the net out: every point towards the middle of its neighbours, on the shape, but for
    the rows of the rear bumper's shelf and of the hoop."""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    some[1:-1, 1:-1] = 1
    n = len(net)
    some[n - TAIL_ROWS + 5 : n - TAIL_ROWS + 13] = 0
    first = n - TAIL_ROWS - 7 - len(RAYS)
    some[first : first + 22, :8] = 0
    for _ in range(turns):
        middle = (net[:-2, 1:-1] + net[2:, 1:-1] + net[1:-1, :-2] + net[1:-1, 2:]) / 4
        net[1:-1, 1:-1] += 0.6 * some[1:-1, 1:-1] * (middle - net[1:-1, 1:-1])
        net = np.where(some > 0, shape.onto(net.reshape(-1, 3)).reshape(net.shape), net)
    return net


def laid(shape):
    net = shape.onto(rows(shape).reshape(-1, 3)).reshape(-1, COLUMNS, 3)
    net = ease(net, shape)
    return surface.Sheet(net, mods=[shape.folded], fit=3, form=lambda points, places: shape.onto(points))


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.26, 17.5)  # how fine the mesh is: metres and degrees from corner to corner
NOSE, TAIL = (-0.2, 0.85), (3.6, 4.6)
MIDDLE = (1.0, 3.2)
# From above (x, a): the front edge of the black round the windscreen; the cockpit's edge from there
# along the doors' tops, and over the hoop where its black face ends; the tub.
COWL = [(1.560, 0.0), (1.573, 0.15), (1.604, 0.30), (1.672, 0.44), (1.785, 0.575), (1.960, 0.690), (2.170, 0.742)]
RIM = [(2.170, 0.742, 0), (2.350, 0.738), (2.600, 0.738), (2.800, 0.748), (2.900, 0.757), (2.975, 0.763), (3.050, 0.766, 0), (3.084, 0.732), (3.112, 0.688), (3.134, 0.640), (3.148, 0.580), (3.155, 0.500), (3.160, 0.340), (3.162, 0.170), (3.162, 0.0, 0)]
TUB = [(1.860, 0.0, 0), (1.876, 0.330, 0.30), (2.030, 0.685, 0.07), (2.860, 0.690, 0.10), (2.885, 0.480, 0.12), (2.885, 0.0, 0)]
DOOR_INNER = (2.170, 2.740)  # the door between these on the inside
SILL_TOP, FLOOR, TUNNEL = 0.300, 0.165, (0.150, 0.190, 0.430)
# From ahead and from behind: the way through under the hoop.
WINDOW = ([(0.0, 1.032, 0), (0.500, 1.018, 0.060), (0.602, 0.866, 0.040), (0.0, 0.866, 0)], [(0.0, 1.012, 0), (0.528, 0.994, 0.040), (0.545, 0.884, 0.034), (0.0, 0.884, 0)])
# The niche's edge, from above: along the bar's rear, then along the sail's inner edge.
CREST = [(3.200, 0.0), (3.200, 0.20), (3.201, 0.40), (3.205, 0.540), (3.225, 0.604), (3.290, 0.628), (3.400, 0.636), (3.500, 0.642), (3.600, 0.655), (3.660, 0.666)]
BRINK = [(3.236, 0.0), (3.236, 0.20), (3.237, 0.40), (3.240, 0.520), (3.254, 0.568), (3.310, 0.594), (3.400, 0.598), (3.500, 0.604), (3.600, 0.615)]
BETWEEN = [(3.262, 0.598), (3.330, 0.610), (3.420, 0.614), (3.510, 0.620), (3.600, 0.632)]
# From the side: the sill's seam, the door's rear edge; how far behind the wing's edge its front edge
# runs (by the share of the edge's length).
SILL = form.SILL
DOOR_REAR = [(2.712, SILL), (2.755, 0.372), (2.830, 0.478), (2.905, 0.585), (2.975, 0.690), (3.020, 0.760), (3.046, 0.810)]
DOOR_BACK = ((0.0, 0.0), (0.07, 0.028), (0.16, 0.056), (0.30, 0.088), (0.45, 0.108), (0.60, 0.119), (0.80, 0.117), (0.95, 0.108))
SHOULDER = [(2.092, 0.742), (2.118, 0.772)]  # the seam from the vent's upper end to the cockpit
CLAM = [(1.235, 0.480), (1.330, 0.545), (1.460, 0.605), (1.620, 0.655), (1.780, 0.690), (1.930, 0.708)]  # where the bonnet's lid ends over the front wheel's rear
COVER = [(1.790, 0.194, 0.060), (1.835, 0.262, 0.045), (2.845, 0.262, 0.050), (2.885, 0.190, 0.060), (2.850, 0.128, 0.040), (1.870, 0.128, 0.060)]
# From ahead: the nose's seam between the head lamps, the lamps, the mouth's openings, the lip.
LID_FRONT = [(0.0, 0.600), (0.12, 0.600), (0.24, 0.602), (0.34, 0.606), (0.430, 0.612)]
LAMP = [(0.430, 0.612, 0.012), (0.550, 0.660, 0.30), (0.690, 0.700, 0.16), (0.806, 0.704, 0.050), (0.858, 0.640, 0.036), (0.750, 0.598, 0.12), (0.580, 0.590, 0.50)]
MOUTH = ([(0.030, 0.324, 0.012), (0.030, 0.392, 0.012), (0.300, 0.392, 0), (0.560, 0.378, 0.030), (0.548, 0.322, 0.024), (0.300, 0.324, 0)], [(0.030, 0.232, 0.012), (0.030, 0.297, 0.012), (0.300, 0.297, 0), (0.545, 0.296, 0.024), (0.520, 0.236, 0.024), (0.300, 0.232, 0)])
FOG = (0.768, 0.382, 0.072)
LIP = 0.226
# From behind: the tail lamps, the boot lid, the recess for the plate, the bumper's slots.
TAIL_LAMP = [(0.468, 0.624, 0.040), (0.470, 0.738, 0.046), (0.610, 0.744, 0.6), (0.810, 0.728, 0.062), (0.810, 0.630, 0.052), (0.620, 0.620, 0.5)]
LOW_LAMP = [(0.456, 0.546, 0.0200), (0.456, 0.588, 0.0200), (0.720, 0.591, 0.0200), (0.720, 0.549, 0.0200)]
BOOT = ([(3.800, 0.0), (3.798, 0.15), (3.792, 0.30), (3.782, 0.42), (3.785, 0.502), (3.830, 0.526), (3.950, 0.512), (4.080, 0.497), (4.200, 0.481)], [(0.464, 0.755), (0.450, 0.690), (0.436, 0.615), (0.424, 0.545)])
RECESS = [(0.0, 0.728), (0.140, 0.728), (0.262, 0.720), (0.290, 0.690), (0.290, 0.592), (0.262, 0.562), (0.140, 0.558), (0.0, 0.558)]
SLOTS = ([(0.0, 0.368), (0.268, 0.368), (0.283, 0.355), (0.283, 0.341), (0.268, 0.328), (0.0, 0.328)], [(0.352, 0.329, 0.012), (0.352, 0.369, 0.012), (0.600, 0.371, 0.019), (0.600, 0.331, 0.019)])
# Lines of corners along the wing's crown behind the wheel and beside the bonnet's lid's end.
WING = (
    [(0.620, 0.670), (0.780, 0.676), (0.950, 0.680), (1.120, 0.683), (1.280, 0.687), (1.440, 0.692), (1.600, 0.698), (1.760, 0.707), (1.920, 0.722)],
    [(0.800, 0.785), (0.950, 0.790), (1.100, 0.790), (1.250, 0.789), (1.400, 0.787), (1.560, 0.786), (1.720, 0.786), (1.880, 0.787), (1.990, 0.786)],
)
# Lines of corners along the haunch and the sails, from above.
HAUNCH = (
    [(3.292, 0.0), (3.292, 0.20), (3.292, 0.40), (3.294, 0.555)],
    [(3.330, 0.0), (3.330, 0.20), (3.332, 0.40), (3.338, 0.545), (3.430, 0.574), (3.530, 0.580), (3.630, 0.590)],
    [(3.390, 0.460), (3.480, 0.500), (3.580, 0.520), (3.690, 0.545)],
    [(3.150, 0.700), (3.260, 0.696), (3.370, 0.690), (3.470, 0.685)],
    [(3.075, 0.800), (3.200, 0.800), (3.330, 0.796), (3.460, 0.785), (3.580, 0.760), (3.700, 0.715), (3.820, 0.665)],
    [(2.300, 0.790), (2.500, 0.796), (2.700, 0.812), (2.880, 0.832), (3.040, 0.848), (3.200, 0.852), (3.360, 0.848), (3.520, 0.832), (3.680, 0.800), (3.830, 0.755), (3.980, 0.690)],
    [(3.090, 0.900), (3.250, 0.905), (3.400, 0.902), (3.550, 0.890), (3.700, 0.864), (3.850, 0.820)],
)
SCOOP = [(1.292, 0.455, 0.045), (1.420, 0.352, 0.09), (1.575, 0.360, 0.045), (1.580, 0.590, 0.050), (1.430, 0.545, 0.12)]
MOUTH_DEEP, LAMP_DEEP, TAIL_DEEP = 0.080, 0.036, 0.024
LAMP_IN, SCOOP_DEEP = np.array((0.72, -0.45, -0.40)), 0.055

ARCHES = ("arch0", "arch1")
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)
CORNER = ((-0.5, 0.8660, 0), (0, 0, 1), (0.8660, 0.5, 0))  # from behind, 30 degrees round


def around(sheet, points):
    """The sheet's places of points said by how far along the body's outline in plan they are and
    how high: each seen straight from outside, those on the middle found along it."""
    out = []
    n = sheet.shape[0] - 1.0
    for t, z in points:
        if min(t, form.END - t) < 1e-9:
            u = np.linspace(0, NOSE_ROWS + 3, 400) if t < 1 else np.linspace(n, n - TAIL_ROWS - 3, 400)
            out.append((float(np.interp(z, *zip(*sorted(zip(sheet(np.stack([u, 0 * u], axis=1))[:, 2], u))))), 0.0))
            continue
        (q,), (way,) = form.on_plan(np.array([t]))
        view = ((way[1], -way[0], 0), (0, 0, 1), (way[0], way[1], 0))
        out += sheet.trace(view, [(float(q[0] * way[1] - q[1] * way[0]), z)], (q[0] - 0.30, q[0] + 0.30))
    return out


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = carving.Skin(sheet, *(grid * g for g in GRID))
        cut, trace = skin.cut, sheet.trace

        def plain(*args):
            """A trace on the shape without its folds: beside a steep one it can't be led astray."""
            mods, sheet.mods = sheet.mods, []
            out = trace(*args)
            sheet.mods = mods
            return out

        true = lambda places, off=0.0030: followed(sheet, places, off)  # noqa: E731
        end = (float(sheet.shape[0] - 1), float(sheet.shape[1] - 1))
        at, last = lambda x: float(form.at(x)), form.END  # noqa: E731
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
            x, z = AXLES[axle], HUBS[axle]
            places = surface.arch(sheet, (x, z), ARCH_R[axle], off_by=0.0028)
            open_(places)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in sheet(places)]
            for out, every in ((0.016, 1), (0.046, 1), (0.095, 2)):
                ring = [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1:every] if z + ARCH_R[axle] * s > 0.34]
                rings.append(plain(SIDE, ring, (x - 0.7, x + 0.7)))

        # The cockpit: the black round the screen, the doors' tops, the hoop's black face, the tub.
        self.cowl = open_(true(trace(TOP, curve(COWL, STEP * 1.4), (1.3, 2.4))))
        self.rim = open_([self.cowl[-1], *true(trace(TOP, curve(RIM, STEP, turn=11), (2.0, 3.35)))[1:]])
        skin.region("cockpit", [*self.cowl, *self.rim[1:]])
        self.tub = filleted(TUB, STEP * 2.6, turn=22)
        for name, by in (("tub", 0.0), ("tub1", 0.012), ("tub2", 0.026), ("tub3", 0.036)):
            line = half_inset(self.tub, by)
            line[0], line[-1] = (line[0][0], 0.0), (line[-1][0], 0.0)
            skin.region(name, open_(trace(TOP, line, (1.7, 3.0))))
        for x in DOOR_INNER:
            edge = float(np.interp(x, [p[0] for p in RIM[:7]], [p[1] for p in RIM[:7]]))
            wall = 0.6865
            line = trace(TOP, [(x, a) for a in (edge, wall, wall - 0.012, wall - 0.026)], (1.7, 3.0))
            line[0] = nearest(self.rim, line[0])
            open_(line)
        for a in TUNNEL[:2]:
            open_(trace(TOP, [(x, a) for x in (1.905, 2.3, 2.6, 2.849)], (1.7, 3.0)))
        flat = lambda z: lambda points, places, normals: np.stack([points[:, 0], points[:, 1], np.full(len(points), z)], axis=1)  # noqa: E731
        skin.press("tub1", lambda points, places, normals: points - [0, 0, 0.022])
        skin.press("tub2", flat(SILL_TOP))
        skin.press("tub3", lambda points, places, normals: np.stack([points[:, 0], points[:, 1], np.interp(points[:, 1], TUNNEL[:2], (TUNNEL[2], FLOOR))], axis=1))

        # The hoop: the way through it (`body` joins its ends), the edges of the niche and the sails.
        for name, line, view, near in (("hole", WINDOW[0], FRONT, (2.85, 3.21)), ("hole behind", WINDOW[1], REAR, (3.2, 3.5))):
            skin.region(name, open_(trace(view, filleted(line, STEP * 1.8, turn=30), near)))
        for line in (CREST, BRINK, BETWEEN):
            open_(trace(TOP, curve(line, STEP * 1.25, turn=28), (3.1, 3.8)))

        # The side: the sill's seam, the wing's edge over its vent, the door.
        xs = (1.235, 1.30, 1.42, 1.54, 1.64, 1.7425, 1.768, 1.80, 1.845, 1.93, 2.02, 2.12, 2.25, 2.40, 2.56, 2.712, 2.77, 2.83, 2.88, 2.935)
        self.sill = off_arches(plain(SIDE, [(x, SILL) for x in xs], (0.9, 3.2)))
        share = [0.0, 0.05, 0.10, 0.16, 0.23, 0.30, 0.37, 0.44, 0.51, 0.58, 0.66, 0.74, 0.83, 0.905]
        foot = [float(np.interp(s, *zip(*DOOR_BACK))) for s in share]
        edge = plain(SIDE, form.off_edge(share, np.full(len(share), -0.0004)).tolist(), MIDDLE)
        wall = plain(SIDE, form.off_edge(share[1:], np.minimum(form.VENT_WALL + 0.0004, np.array(foot[1:]) * 0.5)).tolist(), MIDDLE)
        front = plain(SIDE, form.off_edge(share[1:], foot[1:]).tolist(), MIDDLE)
        edge[-1], wall[-1], front[-1] = (nearest(self.sill, q) for q in (edge[-1], wall[-1], front[-1]))
        self.edge, self.wall = open_(edge), open_([edge[0], *wall])
        up = [edge[0], *plain(SIDE, SHOULDER, MIDDLE), self.rim[0]]
        self.shoulder = open_(up)
        self.door_front = open_(true([edge[0], *front], 0.0018))
        back = plain(SIDE, curve(DOOR_REAR, STEP * 1.6), MIDDLE)
        back[0] = nearest(self.sill, back[0])
        back.append(nearest(self.rim[1:-1], trace(TOP, [RIM[6][:2]], (2.8, 3.3))[0]))
        self.door_rear = open_(true(back, 0.0022))
        i, j = self.sill.index(front[-1]), self.sill.index(back[0])
        # (Drawn from just over the sill: on its fold a strip would be laid the shelf's way.)
        above = lambda line: plain(SIDE, [(float(sheet([line[0]])[0][0] + 0.003), SILL + 0.008)], MIDDLE)[0]  # noqa: E731
        self.door_front_seam = [*self.door_front[:-1], above(self.door_front[::-1])]
        self.door_rear_seam = [above(self.door_rear), *self.door_rear[1:]]
        k = self.rim.index(back[-1])
        open_(self.sill)
        skin.region("door", [*self.shoulder[::-1], *self.door_front[1:], *self.sill[i + 1 : j], *self.door_rear, *self.rim[k - 1 : 0 : -1]])
        skin.region("vent", [*edge, *self.sill[self.sill.index(edge[-1]) + 1 : i], *self.door_front[:0:-1]])
        skin.region("vent wall", [*edge, *wall[::-1]])
        skin.region("sill", [*self.sill, (skin.unflat(skin.flat(self.sill[-1]))[0], end[1]), (self.sill[0][0], end[1])])
        self.cover = cut("cover", plain(SIDE, filleted(COVER, STEP * 3, True, 36), MIDDLE))
        clam = off_arches(plain(SIDE, CLAM, MIDDLE))
        self.clam = open_([*clam, edge[0]])
        self.arch_ends = [0.0, float(sheet([self.clam[0]])[0][2])]  # how high the front arch's edge changes hands

        # The nose: the lamps, the seam between them and out to the wheels, the mouth, the lip.
        line = filleted(LAMP, STEP * 1.4, True, 24)
        self.lamp = cut("lamp", trace(FRONT, line, NOSE))
        cut("lamp in", trace(FRONT, inset(line, 0.006), NOSE))
        skin.press("lamp in", pressed(LAMP_DEEP, LAMP_IN))
        lid = trace(FRONT, LID_FRONT, NOSE)
        lid[-1] = nearest(self.lamp, lid[-1])
        self.lid_front = open_(lid)
        out = trace(FRONT, [(0.848, 0.630)], NOSE)
        out[0] = nearest(self.lamp, out[0])
        x, _, z = sheet(out)[0]
        self.lid_side = open_(off_arches([out[0], *plain(SIDE, [(x + 0.04, z - 0.001), (x + 0.09, z - 0.003), (x + 0.16, z - 0.006), (x + 0.24, z - 0.01)], NOSE)]))
        self.arch_ends[0] = float(sheet([self.lid_side[-1]])[0][2])
        i, j = self.lamp.index(lid[-1]), self.lamp.index(out[0])
        ring = self.lamp[i:] + self.lamp[:i]
        ways = (ring[: ring.index(out[0]) + 1], [ring[0], *ring[:0:-1]][: len(ring) - ring.index(out[0]) + 1])
        low = min(ways, key=lambda way: sheet(way)[:, 2].mean())
        nose_low = [*self.lid_front, *low[1:], *self.lid_side[1:]]
        skin.region("front bumper", [*nose_low, (nose_low[-1][0], end[1]), (0.0, end[1]), (0.0, 0.0)])
        skin.region("bonnet", [*nose_low, (nose_low[-1][0], end[1]), (self.clam[0][0], end[1]), *self.clam, *self.shoulder[1:], *self.cowl[-2::-1]])
        for i, line in enumerate(MOUTH):
            line = filleted(line, STEP * 2.6, True, 45)
            cut(f"mouth{i}", trace(FRONT, line, NOSE))
            cut(f"mouth{i} in", trace(FRONT, inset(line, 0.005), NOSE))
            skin.press(f"mouth{i} in", pressed(MOUTH_DEEP, BEHIND))
        a, z, r = FOG
        cut("fog", trace(FRONT, surface.ellipse(a, z, r * 0.80, r, 0, 14), NOSE))
        cut("fog in", trace(FRONT, surface.ellipse(a, z, r * 0.80 - 0.006, r - 0.007, 0, 14), NOSE))
        skin.press("fog in", pressed(0.030, (0.86, -0.5, 0)))
        ts = (0.0, 0.14, 0.28, 0.42, 0.56, 0.68, 0.80, 0.90, 1.0)
        self.lip = open_(off_arches(around(sheet, [(t, LIP + 0.026 * float(form.smooth((t - 0.45) / 0.45))) for t in ts] + [(at(x), LIP + 0.026) for x in (0.42, 0.53)])))
        line = filleted(SCOOP, STEP * 2, True, 40)
        self.scoop = cut("scoop", trace(TOP, line, (1.1, 1.8)))
        cut("scoop in", trace(TOP, inset(line, 0.009), (1.1, 1.8)))
        skin.press("scoop in", lambda points, places, normals: points - np.outer(SCOOP_DEEP * form.smooth((points[:, 0] - 1.27) / 0.24), (0, 0, 1)))

        # The tail: the lamps, the boot lid, the bumper with its shelf and slots.
        for name, line in (("tail lamp", TAIL_LAMP), ("low lamp", LOW_LAMP)):
            line = filleted(line, STEP * 1.7, True, 26)
            cut(name, trace(REAR, line, TAIL))
            cut(f"{name} in", trace(REAR, inset(line, 0.005), TAIL))
            skin.press(f"{name} in", pressed(TAIL_DEEP, (-0.8, -0.6, 0)))
        ts = [at(x) for x in (3.66, 3.72, 3.80, 3.88, 3.96, 4.04, 4.11, 4.18, 4.24)] + [last - d for d in (0.68, 0.58, 0.47, 0.35, 0.23, 0.115, 0.0)]
        self.back_seam = open_(off_arches(around(sheet, [(t, float(form.SHELF(t)) + form.SHELF_HIGH) for t in ts])))
        boot = [*trace(TOP, BOOT[0], (3.6, 4.4)), *trace(REAR, BOOT[1], TAIL)]
        boot[-1] = nearest(self.back_seam, boot[-1])
        self.boot = open_(true(boot, 0.0018))
        skin.region("boot", [*self.boot, *self.back_seam[self.back_seam.index(boot[-1]) + 1 :]])
        skin.region("rear bumper", [*self.back_seam, (end[0], 0.0), end, (self.back_seam[0][0], end[1])])
        for name, by in (("recess", 0.0), ("recess in", 0.016)):
            skin.region(name, open_(trace(REAR, half_inset(RECESS, by), TAIL)))
        skin.press("recess in", pressed(-0.026, BEHIND))
        for i, line in enumerate(SLOTS):
            for name, by in ((f"slot{i}", 0.0), (f"slot{i} in", 0.006)):
                if i:
                    cut(name, trace(REAR, inset(filleted(line, STEP * 2, True, 40), by), TAIL))
                else:
                    skin.region(name, open_(trace(REAR, half_inset(line, by), TAIL)))
            skin.press(f"slot{i} in", pressed(-0.045, BEHIND))

        names = ("lamp", "mouth0", "mouth1", "fog", "tail lamp", "low lamp", "recess", "slot0", "slot1", "cockpit", "scoop", "cover", "vent", *ARCHES)
        self.free = []
        for line in rings:
            self.free += self.off(line, names[:-2])
        shelf = [around(sheet, [(t, float(form.SHELF(t)) + d) for t in ts[1:]]) for d in (-0.050, -0.022, 0.0, 0.014)]
        lips = [around(sheet, [(t, z) for t in (0.0, 0.14, 0.28, 0.42, 0.56, 0.68, 0.80, 0.90, 1.0)]) for z in (0.120, 0.148, 0.186, 0.470)]
        side = [plain(SIDE, [(x, z) for x in (1.36, 1.50, 1.64, 1.88, 2.04, 2.20, 2.38, 2.56, 2.74, 2.88)], MIDDLE) for z in (SILL - 0.024,)]
        crests = [trace(TOP, [(x, a) for x in (0.62, 0.78, 0.95, 1.12, 1.26)], (0.4, 1.8)) for a in (0.13, 0.27, 0.42, 0.56)]
        crests += [trace(TOP, line, (0.4, 2.3)) for line in WING]
        quarter = [around(sheet, [(at(x), z) for x in (3.74, 3.84, 3.93, 4.02, 4.10, 4.17)]) for z in (0.545, 0.600, 0.665)]
        flank = [plain(SIDE, [(x, z) for x in (1.98, 2.12, 2.28, 2.44, 2.60, 2.74)], MIDDLE) for z in (0.40, 0.49, 0.58, 0.665)]
        haunch = [trace(TOP, line, (2.1, 4.2)) for line in HAUNCH]
        # (The shading breaks at the lid's end: corners close by on either side keep it quiet.)
        beside = [off_arches(plain(SIDE, [(x - 0.35 * d, z + d) for x, z in CLAM], MIDDLE)) for d in (-0.040, 0.040)]
        for line in [*shelf, *lips, *side, *crests, *quarter, *flank, *haunch, *beside]:
            self.free += self.off(line, names)
        # (The sill's shelf under the vent.)
        self.free.append(plain(SIDE, [(x, SILL - 0.0048) for x in (1.756, 1.80, 1.85, 1.92, 1.99)], MIDDLE))
        for line in self.free:
            open_(line)
        for name in ("mouth0 in", "mouth1 in", "lamp in", "tail lamp in", "low lamp in", "fog in", "slot1 in", "tub3", "hole", "hole behind", "vent wall"):
            skin.plain(name)

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`; `HOLE` where the
        way through the hoop is."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        if within("arch0") or within("arch1"):
            return None
        if within("hole") or within("hole behind"):
            return HOLE
        if within("cockpit"):
            door = DOOR_INNER[0] < x < DOOR_INNER[1]
            if within("tub3"):
                return "Shell", "Carpet", None
            if within("tub"):
                return "Door.R" if door and a > 0.5 and not within("tub2") else "Shell", "Trim", None
            if x > DOOR_INNER[1] and z > 0.8 and not within("tub"):
                return "Shell", "Dark", None
            return ("Door.R", "Trim", None) if door and a > 0.6 else ("Shell", "Dark" if x < 2.4 else "Trim", None)
        if any(within(name) for name in ("tail lamp", "low lamp")):
            return "Shell", "Dark", None
        if within("lamp"):
            return "Shell", "Dark", None
        if within("scoop"):
            return "Bonnet", "Dark" if within("scoop in") else "Paint", "Inside"
        if within("front bumper"):
            hole = any(within(f"mouth{i} in") for i in (0, 1))
            return "FrontBumper", "Dark" if hole or within("fog") else "Paint", None if hole else "Inside"
        if within("sill"):
            return "Shell", "Dark" if within("cover") else "Paint", "Trim"
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("vent"):
            return "Fender.R", "Dark" if within("vent wall") else "Paint", "Inside"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("rear bumper"):
            hole = within("slot0") or within("slot1")
            return "RearBumper", "Dark" if hole else "Paint", None if hole else "Inside"
        if within("boot"):
            return "Hatch", "Paint", "Trim"
        if x < 2.2:
            return "Fender.R", "Paint", "Inside"
        return "Shell", "Paint", "Trim"


HOLE = ("", "", None)
# The pieces whose insides are laid with fewer corners than their outsides: how far off the skin, the tone.
INNER = {"FrontBumper": (0.090, "Inside"), "RearBumper": (0.030, "Inside"), "Bonnet": (0.014, "Inside"), "Door.R": (0.012, "Trim"), "Fender.R": (0.020, "Inside"), "Hatch": (0.020, "Trim"), ("Shell", "Trim"): (0.005, "Trim")}


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - AXLES[k], z - HUBS[k]) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    kept, ends, ours = [], ([], []), {name: [] for name in INNER}
    for t, kind in zip(tris, kinds):
        if kind and where[list(t), 1].max() > 0:  # (not what lies all on the middle)
            kept.append(t)
            if kind is HOLE:
                ends[int(where[list(t), 0].mean() > 3.2)].append(t)
                continue
            part = kind[0] if kind[0] in INNER else (kind[0], kind[2])
            mine = part in INNER and kind[2] is not None
            if mine:
                ours[part].append(t)
            # (Three corners in a line: left out, `weld` mends its neighbours.)
            p, q, r = np.round(where[list(t)], 3)
            if np.linalg.norm(np.cross(q - p, r - p)) >= 2 * car.GRAIN:
                pieces.mesh(kind[0]).face([P(*where[i]) for i in t], kind[1], None if mine else kind[2], skin=True)
    into = carving.inwards(where, kept)
    for name, (off, tone) in INNER.items():
        carving.inner_skin(pieces.mesh(name if isinstance(name, str) else name[0]), P, flat, where, ours[name], into, tone, off)
    through(pieces.mesh("Shell"), where, *(rim_of(where, end) for end in ends))
    openings = [((AXLES[k], HUBS[k]), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    # (The front arch's lip goes with what it is the edge of: the bumper, the bonnet's lid, the wing.)
    low = lambda p, q, z: max(p[2], q[2]) < z + 0.012  # noqa: E731
    lip = lambda p, q: pieces.mesh("FrontBumper" if max(p[0], q[0]) < AXLES[0] and low(p, q, made.arch_ends[0]) else "Fender.R" if min(p[0], q[0]) > AXLES[0] and low(p, q, made.arch_ends[1]) else "Bonnet")  # noqa: E731
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [lip, None], keep=True)
    walls(pieces, sheet)
    return made


def walls(pieces, sheet):
    """The engine room's rear wall up to the black round the windscreen, with what closes it out to the
    wings; the boot's front wall under the hoop, over the rear wells too."""
    shell = lambda points, way, front, back: pieces.face("Shell", [P(*p) for p in points], way, front, back)  # noqa: E731
    wide = 0.72
    across = (0.0, 0.25, 0.45, 0.60, wide)
    top = [(a, z - 0.005) for _, a, z in sheet(sheet.trace(TOP, [(WALL, a) for a in across], (1.3, 2.4)))]
    shell([(WALL, 0, 0.13), (WALL, wide, 0.13), *((WALL, a, z) for a, z in top[::-1])], (0, 1, 0), "Inside", "Trim")
    side = [(float(sheet(sheet.trace(SIDE, [(WALL, z)], MIDDLE))[0][1]) - 0.008, z) for z in (0.14, 0.30, 0.45, 0.60, 0.70)]
    shell([(WALL, wide, 0.13), *((WALL, a, z) for a, z in side), (WALL, wide, top[-1][1])], (0, 1, 0), "Carpet", "Carpet")
    back = 3.200
    shell([(back, 0, 0.13), (back, 0.555, 0.13), (back, 0.555, 0.72), (back, 0.80, 0.72), (back, 0.80, 0.800), (back, 0, 0.800)], (0, -1, 0), "Carpet", "Carpet")
    deck = [tuple(p - [0, 0, 0.003]) for p in sheet(sheet.trace(TOP, [(back + 0.11, a) for a in (0.0, 0.30, 0.55)], (3.1, 3.8)))]
    shell([(back, 0, 0.800), (back, 0.62, 0.800), (back + 0.11, 0.62, deck[-1][2]), *deck[::-1]], (0, 0, -1), "Carpet", "Carpet")


def rim_of(where, tris):
    """The edge of a hole's triangles, from its upper end on the middle round to the lower one."""
    edges = {(t[j], t[(j + 1) % 3]) for t in tris for j in range(3)}
    near = {}
    for a, b in edges:
        if (b, a) not in edges and not (where[a][1] < 1e-6 and where[b][1] < 1e-6):
            near.setdefault(a, []).append(b)
            near.setdefault(b, []).append(a)
    path = [max((i for i in near if where[i][1] < 1e-6), key=lambda i: where[i][2])]
    while True:
        on = [i for i in near[path[-1]] if i not in path]
        if not on:
            return path
        path.append(on[0])


def through(mesh, where, front, behind):
    """The walls of the way through under the hoop, from one hole's edge to the other's."""
    def far(path):
        s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(where[path], axis=0), axis=1))])
        return s / s[-1]

    s, t = far(front), far(behind)
    middle = np.array([0, 0, 0.95])
    i = j = 0
    while i < len(front) - 1 or j < len(behind) - 1:
        if j == len(behind) - 1 or (i < len(front) - 1 and s[i + 1] <= t[j + 1]):
            tri = [front[i], front[i + 1], behind[j]]
            i += 1
        else:
            tri = [front[i], behind[j + 1], behind[j]]
            j += 1
        p = where[tri]
        n = np.cross(p[1] - p[0], p[2] - p[0])
        inwards = (middle - p.mean(axis=0)) * [0, 1, 1]
        mesh.face([P(*q) for q in (p if n @ inwards * FLIP > 0 else p[::-1])], "Trim", None, skin=True)


FLIP = 1

# --- The windscreen --------------------------------------------------------------------------

# The screen's frame, half of it from the pillar's foot up to the corner and over to the middle: the
# glass's edge, then round the outside to the rear and back underneath (x, a, z).
_FOOT = ((2.085, 0.682, 0.758), (2.089, 0.704, 0.762), (2.107, 0.709, 0.764), (2.130, 0.697, 0.762), (2.129, 0.680, 0.758), (2.106, 0.672, 0.756))
_CORNER = ((2.350, 0.552, 1.052), (2.356, 0.570, 1.063), (2.374, 0.574, 1.064), (2.394, 0.561, 1.051), (2.393, 0.545, 1.038), (2.372, 0.541, 1.038))
_TURN = (0.010, 0.012, 0.022)  # from there to where pillar and header would meet, were the corner not round
_HEADER = tuple((x, 0.0, z) for x, z in ((2.238, 1.104), (2.248, 1.115), (2.274, 1.121), (2.300, 1.118), (2.298, 1.109), (2.266, 1.103)))
_SAG = (0.080, 0.018)  # how much further back and lower the header is at 0.50 across
GLASS_FOOT = [(1.715, 0.0), (1.727, 0.15), (1.764, 0.31), (1.830, 0.455), (1.932, 0.585), (2.085, 0.676)]


def frame_rings():
    """The frame's sections from the foot of the pillar to the middle."""
    foot, corner, head = (np.array(r) for r in (_FOOT, _CORNER, _HEADER))

    def pillar(t):
        ring = foot + (corner - foot) * t
        ring[:, 1] += 0.016 * math.sin(math.pi * t)  # (the pillars bow out a little)
        return ring

    def header(a):
        s = (a / 0.50) ** 2.2
        return head + np.array([_SAG[0] * s, a, -_SAG[1] * s])

    rings = [pillar(t) for t in (0.0, 0.28, 0.56, 0.84)]
    first, turn, last = pillar(0.84), corner + np.array(_TURN), header(0.42)
    for s in (0.22, 0.42, 0.6, 0.8):
        rings.append(first * (1 - s) ** 2 + turn * 2 * s * (1 - s) + last * s * s)
    return rings + [header(a) for a in (0.42, 0.29, 0.145, 0.0)]


CORNER_RING = 6  # the middle of the frame's bend


def glass(w):
    """Points of the screen's glass: `u` across (0 the middle, 1 the pillar), `t` upwards."""
    rings = np.array([r[0] for r in frame_rings()])
    sizes = lambda p: np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])  # noqa: E731
    side, head = rings[: CORNER_RING + 1], rings[CORNER_RING:][::-1]
    on = lambda p, t: np.array([np.interp(t * sizes(p)[-1], sizes(p), p[:, k]) for k in range(3)])  # noqa: E731
    foot = w.sheet(w.sheet.trace(TOP, curve(GLASS_FOOT, 0.03, turn=4), (1.4, 2.4))) - [0, 0, 0.004]
    foot[-1] = side[0]

    def at(u, t):
        # (Between its four edges, as a patch is spanned.)
        low, high, outer = on(foot, u), on(head, u), on(side, t)
        middle = foot[0] + (head[0] - foot[0]) * t
        across = middle + (outer - middle) * u
        up = low + (high - low) * t
        corners = (foot[0] * (1 - u) + foot[-1] * u) * (1 - t) + (head[0] * (1 - u) + head[-1] * u) * t
        out = up + across - corners
        out[0] -= 0.012 * math.sin(math.pi * t) * (1 - u * u)
        # (Its edges a little inside the frame.)
        return out + np.array([0.006, 0.012, 0.002]) * (u >= 1) + np.array([0.010, 0.0, 0.007]) * (t >= 1)

    return at


def windscreen(w):
    mesh = w.pieces.mesh("Shell")
    rings = [[Vector(P(*p)) for p in ring] for ring in frame_rings()]
    n = len(_FOOT)
    for p, q in zip(rings, rings[1:]):
        middle = (sum(p, Vector()) + sum(q, Vector())) / (2 * n)
        for i in range(n):
            j = (i + 1) % n
            quad = [p[i], p[j], q[j], q[i]]
            if car.normal(quad).dot(sum(quad, Vector()) / 4 - middle) < 0:
                quad.reverse()
            mesh.face(quad, "Dark")
    at = glass(w)
    us, ts = (0.0, 0.25, 0.5, 0.72, 0.88, 0.97, 1.0), (0.0, 0.06, 0.32, 0.58, 0.80, 0.965, 1.0)
    for i, (u0, u1) in enumerate(zip(us, us[1:])):
        for j, (t0, t1) in enumerate(zip(ts, ts[1:])):
            quad = [at(u0, t0), at(u1, t0), at(u1, t1), at(u0, t1)]
            edge = i == len(us) - 2 or j in (0, len(ts) - 2)
            w.face(mesh, quad, "Dark" if edge else "Glass", (-1, 0.2, 1))
            if j == 0:  # (from the seat the black edge at the pillar and the header would only take view)
                w.face(mesh, quad, "Dark", (1, -0.2, -1))


def hoop(w):
    """The rear window in its niche, the third brake lamp in the bar over it."""
    mesh = w.pieces.mesh("Shell")
    # (Wider than the way through behind it: it fills the niche between the sails, dark at its edge.)
    line = filleted([(0.0, 1.022, 0), (0.566, 1.004, 0.030), (0.552, 0.880, 0.045), (0.0, 0.880, 0)], 0.2, turn=30)
    for by, tone, lift in ((0.0, "Dark", 0.0025), (0.009, "Glass", 0.0045)):
        edge = half_inset(line, by) if by else line
        edge[0], edge[-1] = (0.0, edge[0][1]), (0.0, edge[-1][1])
        w.face(mesh, w.at(REAR, edge, (3.2, 3.5), BEHIND, lift), tone, BEHIND)
    for half, z0, z1, tone, lift in ((0.128, 1.0435, 1.0665, "Dark", 0.002), (0.120, 1.0465, 1.0635, "BrakeLamp", 0.0045)):
        points = w.at(REAR, [(0.0, z0), (half, z0 - 0.001), (half, z1 - 0.001), (0.0, z1)], (3.15, 3.4), BEHIND, lift)
        w.face(mesh, points, tone, BEHIND)


# --- Lamps and details ------------------------------------------------------------------------


def seams(w):
    """The shut lines."""
    b = w.made
    w.seam("Bonnet", b.lid_front, 0.006)
    w.seam("Bonnet", b.lid_side, 0.006)
    w.seam("Door.R", b.shoulder, 0.006, 0.0022)
    w.seam("Door.R", b.door_front_seam, 0.006, 0.0022)
    w.seam("Door.R", b.door_rear_seam, 0.006, 0.0042)
    w.seam("Shell", b.sill, 0.007, 0.0042)
    w.seam("Hatch", b.boot, 0.007, 0.0042)
    w.seam("RearBumper", b.back_seam, 0.006, 0.0025)
    w.seam("FrontBumper", b.lip, 0.004)
    # The fuel cap on the left haunch (few corners: the model's middle stays the car's).
    rings = []
    for radius in (0.0690, 0.0740):
        places = w.sheet.trace(TOP, surface.ellipse(3.700, 0.735, radius, radius * 0.96, 0, 7), (3.3, 4.1))
        rings.append([P(x, -a, z) for x, a, z in w.sheet(places) + w.sheet.normal(places) * 0.0050])
    for i in range(7):
        j = (i + 1) % 7
        face = [Vector(rings[0][i]), Vector(rings[1][i]), Vector(rings[1][j]), Vector(rings[0][j])]
        w.pieces.whole("Shell").face(face if car.normal(face).z > 0 else face[::-1], "Dark")


def front_lamps(w):
    """In each teardrop from its inner tip a dark ribbed field, the projector in its bright ring, the
    round outer reflector; the round lamp in the bumper: the fog lamp and the amber indicator."""
    mesh = w.pieces.mesh("Shell")
    out = np.array((-0.80, 0.42, 0.42))
    on = lambda outline, back: w.at(FRONT, outline, NOSE, LAMP_IN, back)  # noqa: E731
    # A dark grey floor with a bright strip along its foot, the ribs beside the lamps.
    field = [(0.600, 0.608), (0.700, 0.609), (0.812, 0.628), (0.828, 0.652), (0.796, 0.692), (0.696, 0.690), (0.600, 0.662)]
    w.face(mesh, on(field, 0.030), "Trim", out)
    w.face(mesh, on([(0.590, 0.606), (0.700, 0.608), (0.815, 0.630), (0.812, 0.637), (0.700, 0.617), (0.590, 0.614)], 0.022), "Metal", out)
    for a in (0.500, 0.535, 0.570):
        top = 0.612 + (a - 0.43) * 0.36
        w.face(mesh, on([(a, 0.606), (a + 0.018, 0.605), (a + 0.018, top), (a, top - 0.006)], 0.022), "Trim", out)
    side = (0.45, 0.85, 0.0)
    for spot, r, tone in (((0.684, 0.651), 0.0365, "HeadLamp"), ((0.784, 0.660), 0.0275, "HeadLamp")):
        middle = on([spot], 0.026)[0]
        w.bowl(mesh, middle, out, side, ((r * 1.18, -0.002, "Metal"), (r * 1.08, 0.018, "Metal"), (r * 0.78, 0.008, "Dark"), (r * 0.66, 0.014, "Metal")), 12, tone)
    bumper = w.pieces.mesh("FrontBumper")
    a, z, r = FOG
    # (One round lens, a little domed: amber towards the middle, clear outside.)
    way = np.array((0.86, -0.5, 0))
    ring = [(a + (r - 0.011) * 0.80 * math.cos(t), z + (r - 0.011) * math.sin(t)) for t in np.linspace(0.5 * math.pi, 2.5 * math.pi, 17)]
    half = [(a + 0.6 * (p - a), z + 0.6 * (q - z)) for p, q in ring]
    rows = [w.at(FRONT, line, NOSE, way, back) for line, back in ((ring, 0.010), (half, 0.003))]
    for i in range(16):
        w.face(bumper, [rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i]], "Indicator" if i < 8 else "FogLamp", tuple(-way))
    for i, tone in ((0, "Indicator"), (8, "FogLamp")):
        w.face(bumper, rows[1][i : i + 9], tone, tuple(-way))


def tail_lamps(w):
    """Each a wide oval of domed red glass in a thin dark frame; under it the slim lamp,
    amber outside and clear inside."""
    mesh = w.pieces.mesh("Shell")
    way, out = np.array((-0.8, -0.6, 0)), (0.8, 0.6, 0)
    line = filleted(TAIL_LAMP, 0.02, True, 12)
    lens_ = np.array(inset(line, 0.0065))
    rows = []
    for a in np.interp((0.0, 0.03, 0.10, 0.25, 0.50, 0.75, 0.90, 0.97, 1.0), (0, 1), (lens_[:, 0].min() + 0.006, lens_[:, 0].max() - 0.010)):
        ring = np.concatenate([lens_, lens_[:1]])
        cuts = sorted(p[1] + (q[1] - p[1]) * (a - p[0]) / (q[0] - p[0]) for p, q in zip(ring, ring[1:]) if (p[0] - a) * (q[0] - a) < 0)
        low, high = cuts[0], cuts[-1]
        split = low + 0.30 * (high - low)
        p = w.at(REAR, [(a, z) for z in (low, split, low + 0.68 * (high - low), high)], TAIL, way, 0.009)
        p[1:3] -= np.outer((0.005, 0.006), way) * min(1.0, 8 * (high - low))
        rows.append(p)
    for p, q in zip(rows, rows[1:]):
        for i, tone in enumerate(("TailLight", "TailBrake", "TailBrake")):
            w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], tone, out)
    columns = [(0.4615, 0.561, 0.573), (0.4660, 0.554, 0.580), (0.476, 0.5500, 0.5845), (0.546, 0.5505, 0.5855), (0.551, 0.5505, 0.5855), (0.626, 0.5513, 0.5865), (0.700, 0.5530, 0.5872), (0.710, 0.556, 0.584), (0.7145, 0.564, 0.577)]
    carving.lens(w, mesh, REAR, columns, TAIL, way, 0.004, ("ReverseLamp",) * 3 + ("Dark",) + ("Indicator",) * 4, out)


def lamp_carriers(w):
    """What holds a head lamp with the panels off: a plate behind its housing and a bracket back to
    the wheel well; behind the tail lamps a lining (seen with the lid off)."""
    shell = w.pieces.mesh("Shell")
    back = w.at(FRONT, inset([p[:2] for p in LAMP], 0.004), NOSE, LAMP_IN, LAMP_DEEP + 0.012)
    middle = back.mean(axis=0)
    for p, q in zip(back, [*back[1:], back[0]]):
        w.face(shell, [p, q, middle], "Trim", tuple(LAMP_IN))
    a = 0.72
    car.solid(shell, [section(0.36, a + d, 0.50, [(AXLES[0] - ARCH_R[0] + 0.03 - 0.36, 0.0), (0.0, 0.05), (0.02, 0.09), (AXLES[0] - ARCH_R[0] + 0.03 - 0.36, 0.05)]) for d in (-0.030, 0.030)], "Trim")
    line = [(0.455, 0.538), (0.722, 0.538), (0.822, 0.628), (0.822, 0.738), (0.610, 0.752), (0.460, 0.746)]
    way = (-0.8, -0.6, 0)
    wall = w.at(REAR, line, TAIL, way, TAIL_DEEP + 0.012)
    middle = wall.mean(axis=0)
    for p, q in zip(wall, [*wall[1:], wall[0]]):
        w.face(shell, [p, q, middle], "Trim", way)


def pill(x0, x1, z0, z1, n=4):
    r = (z1 - z0) / 2 - 1e-4
    return car.rounded(x0, x1, z0, z1, (r,) * 4, n)


def front_details(w):
    mesh = w.pieces.mesh("FrontBumper")
    # The plate, blank, before the mouth's upper lip.
    surface.plate(w.sheet, P, mesh, FRONT, 0.345, 0.455, 0.260, 0.014, NOSE)
    # The amber side lamps in the bumper's ends, the round repeaters on the wings.
    for outline, tone, lift in ((pill(0.352, 0.440, 0.448, 0.494, 3), "Dark", 0.0025), (pill(0.3555, 0.4365, 0.4515, 0.4905, 3), "Indicator", 0.0050)):
        w.lay(mesh, SIDE, outline, tone, lift, (0.0, 0.7))
    fender = w.pieces.mesh("Fender.R")
    p = w.sheet.trace(SIDE, [(1.500, 0.575)], (1.2, 1.7))
    w.bowl(fender, w.sheet(p)[0], tuple(w.sheet.normal(p)[0]), (0, 0, 1), ((0.026, -0.001, "Dark"), (0.0242, 0.004, "Indicator"), (0.015, 0.0085, "Indicator")), 10, "Indicator")
    # The wipers, parked at the glass's foot.
    shell = w.pieces.whole("Shell")
    at = glass(w)
    for line in (((-0.86, 0.070), (-0.40, 0.060), (-0.10, 0.020)), ((-0.04, 0.066), (0.42, 0.070), (0.74, 0.020))):
        half = car.Mesh()
        for (u0, t0), (u1, t1) in zip(line, line[1:]):
            points = []
            for u, t in ((u0, t0), (u0, t0 + 0.034), (u1, t1 + 0.044), (u1, t1)):
                q = at(abs(u), t) + [-0.012, 0, 0.012]
                points.append((q[0], math.copysign(q[1], u), q[2]))
            w.face(half, points, "Dark", (-1, 0, 1))
        for face in half.faces:
            shell.face([half.verts[i] for i in face], "Dark")


def side_pipes(w):
    """The ribs of the pipes' covers, up to where the game's pipes come out of them."""
    mesh = w.pieces.mesh("Shell")
    for i in range(5):
        z = 0.1490 + 0.0205 * i
        ends = (1.905 - 0.012 * abs(i - 2), 2.690)
        low, high = w.at(SIDE, [(x, z) for x in ends], MIDDLE, (0, 1, 0), 0.0), w.at(SIDE, [(x, z + 0.0095) for x in ends], MIDDLE, (0, 1, 0), 0.0)
        out = np.array((0, 0.0060, 0))
        w.face(mesh, [low[0] + out, low[1] + out, high[1] + out, high[0] + out], "Trim", (0, 1, 0))
        w.face(mesh, [high[0] + out, high[1] + out, high[1] + [0, 0, 0.002], high[0] + [0, 0, 0.002]], "Trim", (0, 0, 1))
        w.face(mesh, [low[0] + out, low[1] + out, low[1] - [0, 0, 0.002], low[0] - [0, 0, 0.002]], "Dark", (0, 0, -1))


def rear_details(w):
    half = w.pieces.mesh("RearBumper")
    surface.plate(w.sheet, P, w.pieces.mesh("Hatch"), REAR, 0.588, 0.698, 0.258, -0.012, TAIL)
    # The fog lamps in the bumper's outer slots.
    points = w.at(REAR, [(0.440, 0.336), (0.530, 0.337), (0.530, 0.363), (0.440, 0.362)], TAIL, BEHIND, -0.008)
    w.face(half, points, "RearFog", BEHIND)


def cabin(w):
    """The doors' pulls inside."""
    door = w.pieces.mesh("Door.R")
    ring = lambda x, d, z: [P(x, a, z + dz) for a, dz in ((0.668, 0.030 * d), (0.668 - 0.050 * d, 0.022 * d), (0.668 - 0.050 * d, -0.014 * d), (0.668, -0.032 * d))]  # noqa: E731
    car.solid(door, [ring(x, d, z) for x, d, z in ((2.220, 0.3, 0.620), (2.290, 0.9, 0.610), (2.480, 1.0, 0.590), (2.650, 1.0, 0.585), (2.710, 0.4, 0.585))], "Trim")


# The driver's eye (the chassis' `eye`): x, a, z; the driver sits on the left.
EYE = Vector((2.605, -0.36, 0.98))
DOOR_GLASS = (0.093, 0.054)
MIRROR_AT = (2.318, 0.868, 0.884)


def mirrors(w):
    pod = ((0.108, 0.26, 0.30), (0.098, 0.56, 0.58), (0.070, 0.88, 0.88), (0.030, 1.08, 1.08), (0.004, 1.11, 1.12), (-0.002, 1.08, 1.08))
    # The foot, painted too: ovals from the door's top out into the pod's back.
    foot = ((2.246, 0.736, 0.748, 0.090, 0.028), (2.256, 0.772, 0.790, 0.062, 0.023), (2.268, 0.808, 0.832, 0.046, 0.022), (2.276, 0.836, 0.862, 0.040, 0.022))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.30, 0.962), pod, None, 2.5, "Paint", 14)
        rings = [[P(x + long * math.cos(t), side * a, z + thick * math.sin(t) + 0.10 * long * math.cos(t)) for t in np.arange(10) * math.pi / 5] for x, a, z, long, thick in foot]
        car.solid(w.pieces.whole("Mirror.L" if side < 0 else "Mirror.R"), rings, "Paint")
    at = glass(w)
    line = np.array([at(0.0, t) for t in np.linspace(0, 1, 21)])
    up = lambda x: float(np.interp(x, line[:, 0], line[:, 2]))  # noqa: E731
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.440, Vector((4.10, 0.0, 0.93)), (0.098, 0.028), (0.012, 0.01, 0.01))


# --- The parts a stock car hasn't ------------------------------------------------------------


def add_ons(w):
    sheet = w.sheet
    # The front lip: a thin splitter under the chin, from arch to arch.
    rings = []
    for x, a, z in sheet([(0.0, float(v)) for v in (0, 2, 4, 6, 8, 10, 12, 14)]):
        _, n = form.on_plan(np.array([float(form.outside(np.array([x]), np.array([a]))[1][0])]))
        rings.append([P(x + n[0][0] * d, max(a + n[0][1] * d, 0) if a > 1e-6 else 0.0, z - 0.014 + e) for d, e in ((0.074, 0.0), (0.076, 0.011), (-0.02, 0.030), (-0.02, -0.004))])
    across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The lip on the boot lid: a low blade along its edge.
    rings = []
    for a in (0.0, 0.12, 0.24, 0.34, 0.42, 0.465):
        root = sheet(sheet.trace(TOP, [(4.120 - 0.16 * a * a, a)], (3.8, 4.4)))[0]
        edge = sheet(sheet.trace(REAR, [(a, 0.785 - 0.05 * a * a)], TAIL))[0]
        s = 1.0 if a < 0.36 else 0.75 if a < 0.45 else 0.30
        rings.append([P(*(q[0], a, q[2])) for q in (root - [0, 0, 0.004], root + [0.045, 0, 0.014 * s], np.array([edge[0] + 0.026 * s, a, edge[2] + 0.066 * s]), np.array([edge[0] + 0.032 * s, a, edge[2] + 0.057 * s]), edge + [0.002, 0, 0], edge - [0.02, 0, 0])])
    across_car(w.pieces.whole("RearSpoiler"), rings, "Paint")
    # The wing: an aerofoil on two stands from the boot lid.
    mesh = w.pieces.whole("RearWing")
    x0, zt, span, chord, lift = 4.03, 0.845, 0.76, 0.24, 0.170
    foil = [(chord, 0.022), (chord * 0.5, -0.006), (0.0, 0.0), (0.022, 0.022), (chord * 0.5, 0.030)]
    car.solid(mesh, [section(x0, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        stand = [(0.070, -0.020), (-0.060, 0.000), (0.020, lift * 0.5), (0.04, lift + 0.01), (0.11, lift + 0.012), (0.100, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.36 + d, zt, stand) for d in (-0.007, 0.007)], "Dark")
        end = [(chord + 0.03, -0.040), (-0.01, -0.03), (-0.01, 0.050), (chord + 0.03, 0.062)]
        car.solid(mesh, [section(x0, side * span + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.02, 4.270, 0.170, 0.262
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.46, 0.46)], "Paint")
    for a in (-0.40, -0.135, 0.135, 0.40):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.085), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # Blades under the sills, from arch to arch.
    rings = []
    for x in (1.275, 1.55, 1.90, 2.25, 2.60, 2.890):
        a = float(sheet(sheet.trace(SIDE, [(x, 0.135)], MIDDLE))[0][1])
        rings.append([P(x, a + da, z) for da, z in ((-0.050, 0.098), (0.034, 0.095), (0.044, 0.102), (0.040, 0.116), (0.004, 0.130), (-0.024, 0.130))])
    car.solid(w.pieces.mesh("SideSkirt.R"), rings, "Paint")


CONVEX = (25, 50)
PARTS = (seams, windscreen, hoop, front_lamps, lamp_carriers, tail_lamps, front_details, side_pipes, rear_details, cabin, mirrors, add_ons)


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
