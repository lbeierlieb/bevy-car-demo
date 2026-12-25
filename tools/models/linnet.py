"""The Linnet: a small, light open two-seater, closely resembling the first small Japanese roadster
of 1989-93 in its European version (proportions from its published dimensions, dimension drawings
and photographs): a small, soft body without creases, a low nose with a smiling mouth under the
bumper, the head lamps under lids (kept shut: user's decision), an upright windscreen in a painted
frame, a level beltline, round arches, the soft top folded under its cover, wide oval lamps let into
a rounded tail. No badges, lettering or copied wheels.

    tools/models/build.sh linnet

How it is made: one smooth sheet (`surface.py`, read its header first) laid onto the shape said by
formulas in `linnet_form.py` (change the shape there); the rows here only say where the sheet's lines
run. What one sees is drawn as lines in a view and cut into it (`Body`). The sheet runs over the cockpit as a shelf at the doors' tops; the tub is a region of it pressed
down to the floor (`tub`), so the skin stays one closed piece. The windscreen with its frame, the
quarter windows and the folded top stand on it.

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
import linnet_form as form  # noqa: E402
import surface  # noqa: E402
from carving import across_car, followed, lens  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, filleted, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/linnet/chassis.ron`).
LENGTH = 3.945
FRONT_OVERHANG = 0.815
WHEELBASE = 2.265
TRACK = (1.41, 1.43)
RADIUS = (0.2888, 0.2888)  # 185/60 R14
TIRE_WIDTH = (0.185, 0.185)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
HUB = 0.2888
ARCH_R = (0.352, 0.350)
SWELL = (0.370, 0.455, 0.560)  # the arches' lips: whole at this radius, gone at these (towards the nose or tail, towards the doors)
LIP = 0.021  # and how far they stand out
WELL_CLEARANCE = (0.15, 0.04)  # inside the wheels: the front ones steer
# The flat floor the game hangs its pipes by: its height, how wide it is from front to back; behind the
# seats it rises to the tail.
PAN = (0.120, [(0.64, 0.44), (1.18, 0.44), (1.23, 0.64), (2.66, 0.64), (2.71, 0.56, 0.120), (3.00, 0.56, 0.121), (3.25, 0.56, 0.167), (3.55, 0.56, 0.237)])
WALL = 1.6215  # the engine room's rear wall

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Nineteen columns from the middle (0) outwards: over the top 6 lies along the bonnet's edge and the
# cockpit's rim, 8 on the shoulder, 13 and 14 over and under the line along the side, 18 the sill. The
# rows run round the nose, over the car and round the tail, their outer ends fanned into the wheels'
# openings.

COLUMNS = 19
AROUND = [0.0, 0.09, 0.18, 0.27, 0.36, 0.45, 0.53, 0.60, 0.67, 0.735, 0.80, 0.86, 0.92, 0.98, 1.04, 1.10, 1.16, 1.22, 1.28]  # metres along the plan
SPOKE = 0.24  # the fans end this far from the wheels' middles
ACROSS_TOP = (0.0, 0.10, 0.21, 0.33, 0.45, 0.56, 0.645, 0.705, 0.752)  # columns 0 to 8


def spoke(axle, degrees, reach=SPOKE):
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return AXLES[axle] + reach * c, HUB + reach * s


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
    z = middle + (corner - middle) * form.smooth((k - 2) / 6.0)
    z = z + (z1 - z) * form.smooth((k - 7) / 11.0)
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


def over(x_middle, x_edge, degrees=None, axle=0, sill=None, scale=1.0):
    """A row over the car: along the middle at `x_middle`, at the shoulder at `x_edge`, then into the
    wheel's opening at `degrees`, or down to the sill at (x, z). `scale`: of its places across."""
    out = np.zeros((COLUMNS, 3))
    for k, a in enumerate(ACROSS_TOP):
        a *= scale
        x = x_middle + (x_edge - x_middle) * (k / 8) ** 2.2
        out[k] = x, a, float(form.top(x, a)) - (0.0 if k < 7 else 0.006 if k == 7 else 0.016)
    x8, a8, z8 = out[8]
    if sill:
        for k, z in zip(range(9, 19), (0.770, 0.735, 0.685, 0.615, 0.545, 0.480, 0.410, 0.330, 0.240, sill[1])):
            z = min(z, z8 - 0.02 * (k - 8))
            x = x8 + (sill[0] - x8) * (z8 - z) / (z8 - sill[1])
            out[k] = x, float(form.beside_x(x, z)), z
        return out
    x1, z1 = spoke(axle, degrees, 0.30 if math.sin(math.radians(degrees)) < 0.1 else SPOKE)
    for k in range(9, 19):
        t = (k - 8) / 10
        x, z = x8 + (x1 - x8) * t, z8 + (z1 - z8) * t**0.92
        out[k] = x, max(float(form.beside_x(x, z)), a8 * 0.9), z
    return out


def rows(shape):
    """The net: the nose, the bonnet, the cockpit's shelf, the boot, the tail."""
    out = []
    nose = [0.205, 0.213, 0.224, 0.239, 0.258, 0.282, 0.312, 0.345, 0.378, 0.408, 0.436, 0.464, 0.490, 0.515, 0.538]
    for i, z in enumerate(nose):
        out.append(round_end(shape, z, z + 0.015 * max(0.0, (0.30 - z) / 0.095), 190 - 38 * i / (len(nose) - 1)))
    for x, xe, deg, scale in ((0.045, 0.300, 148, 0.86), (0.078, 0.345, 144, 0.88), (0.120, 0.395, 139, 0.90), (0.175, 0.450, 134, 0.92), (0.245, 0.510, 128, 0.94), (0.325, 0.575, 121, 0.96), (0.415, 0.640, 114, 0.98), (0.510, 0.710, 106, 1.0), (0.610, 0.785, 97, 1.0), (0.710, 0.860, 87, 1.0), (0.810, 0.935, 76, 1.0), (0.910, 1.010, 64, 1.0), (1.005, 1.085, 49, 1.0), (1.095, 1.160, 31, 1.0), (1.185, 1.235, 8, 1.0), (1.275, 1.310, -20, 1.0)):
        out.append(over(x, xe, deg, 0, None, scale))
    for x, x18 in ((1.375, 1.260), (1.485, 1.410), (1.600, 1.560), (1.720, 1.700), (1.850, 1.845), (1.990, 1.995), (2.130, 2.145), (2.270, 2.290), (2.400, 2.420), (2.520, 2.530), (2.630, 2.635)):
        out.append(over(x, x + 0.4 * (1.99 - x) * 0.12, None, 0, (x18, 0.165)))
    for x, xe, deg in ((2.725, 2.690, 200), (2.815, 2.765, 175), (2.905, 2.840, 151), (2.995, 2.920, 131), (3.085, 3.000, 115), (3.175, 3.080, 102), (3.265, 3.160, 90), (3.355, 3.240, 79), (3.445, 3.320, 69), (3.535, 3.400, 60), (3.620, 3.475, 52), (3.695, 3.540, 45), (3.755, 3.590, 40)):
        out.append(over(x, xe, deg, 1, None, 1.0 if x < 3.4 else 1.0 - 0.45 * (x - 3.4)))
    tail = [0.803, 0.780, 0.745, 0.705, 0.665, 0.625, 0.592, 0.568, 0.552, 0.541, 0.530, 0.518, 0.507, 0.496, 0.480, 0.452, 0.422, 0.390, 0.357, 0.325, 0.296, 0.272, 0.252]
    for i, z in enumerate(tail):
        out.append(round_end(shape, z, z - 0.03 * max(0.0, (z - 0.60) / 0.2), 36 - 44 * i / (len(tail) - 1), True))
    net = np.array(out)
    net[:, 0, 1] = 0.0
    net[:, 1:, 1] = np.maximum(net[:, 1:, 1], 0.0)
    return net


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


def ease(net, shape, turns=8):
    """Evens the net out: every point towards the middle of its neighbours, on the shape, but for
    the rows of the rear bumper's shelf."""
    net, some = net.copy(), np.zeros((*net.shape[:2], 1))
    some[1:-1, 1:-1] = 1
    some[61:70] = 0
    for _ in range(turns):
        middle = (net[:-2, 1:-1] + net[2:, 1:-1] + net[1:-1, :-2] + net[1:-1, 2:]) / 4
        net[1:-1, 1:-1] += 0.6 * some[1:-1, 1:-1] * (middle - net[1:-1, 1:-1])
        net = np.where(some > 0, shape.onto(net.reshape(-1, 3)).reshape(net.shape), net)
    return net


def laid(shape):
    net = shape.onto(rows(shape).reshape(-1, 3)).reshape(-1, COLUMNS, 3)
    net = ease(net, shape)
    return surface.Sheet(net, mods=[shape.folded, swell], fit=3, form=lambda points, places: shape.onto(points))


# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08
GRID = (0.165, 12.0)  # how fine the mesh is: metres and degrees from corner to corner
NOSE, TAIL = (-0.2, 0.95), (3.2, 4.1)
# From above (x, a): the bonnet's front edge, its sides, its rear edge; the lids of the head lamps in
# it; the windscreen's foot; the edge of all that is trimmed in black round the cockpit; the tub.
LID_FRONT = [(0.207, 0.0), (0.211, 0.12), (0.222, 0.25), (0.238, 0.36), (0.260, 0.48), (0.281, 0.588)]
LID_SIDE = [(0.281, 0.588), (0.400, 0.602), (0.535, 0.617), (0.700, 0.632), (0.900, 0.642), (1.100, 0.647), (1.300, 0.652), (1.478, 0.658)]
LID_REAR = [(1.236, 0.0), (1.243, 0.10), (1.265, 0.21), (1.300, 0.32), (1.345, 0.43), (1.400, 0.545), (1.440, 0.614), (1.478, 0.658)]
EYELID = [(0.238, 0.352, 0), (0.518, 0.360, 0.040), (0.535, 0.617, 0)]
FOOT = [(1.372, 0.0), (1.377, 0.13), (1.392, 0.27), (1.418, 0.41), (1.455, 0.54), (1.512, 0.660)]
RIM = [(1.512, 0.660, 0), (1.545, 0.690), (1.640, 0.692), (1.900, 0.694), (2.200, 0.695), (2.450, 0.697), (2.582, 0.700), (2.700, 0.700), (2.820, 0.686), (2.930, 0.650), (3.020, 0.590), (3.085, 0.505), (3.135, 0.395), (3.175, 0.270), (3.200, 0.135), (3.208, 0.0, 0)]
TUB = [(1.618, 0.0, 0), (1.628, 0.330, 0.30), (1.672, 0.655, 0.045), (2.640, 0.655, 0.16), (2.822, 0.500, 0.12), (2.822, 0.0, 0)]
DOOR_INNER = (1.740, 2.582)  # the door between these on the inside
SILL_TOP, FLOOR, TUNNEL = 0.300, 0.200, (0.095, 0.130, 0.400)
# From the side: the door, the seam between nose and wing.
SILL, DOOR_LOW = 0.280, 0.314  # the black under the body; the door's lower edge
DOOR = [(1.545, 0.808), (1.505, 0.792), (1.466, 0.762), (1.438, 0.715), (1.421, 0.650), (1.413, 0.575), (1.413, 0.496), (1.424, 0.430), (1.440, 0.366), (1.455, DOOR_LOW)]
DOOR_REAR = [(2.416, DOOR_LOW), (2.446, 0.340), (2.478, 0.384), (2.512, 0.440), (2.545, 0.502), (2.576, 0.580), (2.594, 0.660), (2.599, 0.735), (2.594, 0.785), (2.584, 0.812)]
WING_FRONT = ([(0.290, 0.612), (0.303, 0.640)], [(0.327, 0.572), (0.349, 0.526), (0.366, 0.494)])  # (from above, then from the side)
WAIST = tuple(form.LINE_UP + d for d in (0.016, 0.0015, -0.011, -0.055))  # lines of corners along the fold in the side
BUMPER = form.BUMPER  # the front bumper's seam
# From ahead: the mouth, the lamps, the chin under which all is black.
MOUTH = [(0.0, 0.402, 0), (0.316, 0.402, 0.045), (0.400, 0.357, 0.034), (0.326, 0.296, 0.10), (0.160, 0.272, 0.3), (0.0, 0.267, 0)]
LAMP = [(0.338, 0.600, 0.026), (0.500, 0.606, 0.5), (0.630, 0.596, 0.024), (0.634, 0.545, 0.024), (0.335, 0.545, 0.026)]
CHIN = [(0.0, 0.217), (0.15, 0.219), (0.28, 0.225), (0.40, 0.236), (0.52, 0.246), (0.62, 0.251), (0.70, 0.254), (0.745, 0.256)]
# From the corner behind (along `CORNER`'s right, height): the tail lamp; from behind the boot lid's
# edge between and over the lamps, the apron under the bumper; from above its front and sides.
CORNER = ((-0.7071, 0.7071, 0), (0, 0, 1), (0.7071, 0.7071, 0))
OUTWARDS = (0.7071, 0.7071, 0)
TAIL_LAMP = [(-2.476, 0.752, 0.068), (-2.390, 0.7506, 0), (-2.312, 0.7482, 0), (-2.220, 0.7455, 0), (-2.092, 0.742, 0.062), (-2.092, 0.600, 0.060), (-2.230, 0.599, 0), (-2.320, 0.599, 0), (-2.476, 0.600, 0.070)]
BOOT_SIDE = [(3.066, 0.536), (3.200, 0.535), (3.400, 0.532), (3.550, 0.528), (3.680, 0.522), (3.735, 0.519), (3.757, 0.516)]
BOOT_REAR = [(0.511, 0.763), (0.507, 0.748)]
BOOT_LOW = [(0.360, 0.738), (0.240, 0.738), (0.120, 0.738), (0.0, 0.738)]
APRON = 0.264
RECESS = [(0.0, 0.724), (0.14, 0.724), (0.297, 0.722), (0.297, 0.563), (0.14, 0.562), (0.0, 0.562)]  # round the plate
MOUTH_DEEP, LAMP_DEEP, TAIL_DEEP = 0.038, 0.026, 0.030

ARCHES = ("arch0", "arch1")
AHEAD, BEHIND = (-1, 0, 0), (1, 0, 0)


def around(sheet, points):
    """The sheet's places of points said by how far along the body's outline in plan they are and
    how high: each seen straight from outside."""
    out = []
    for t, z in points:
        (q,), (n,) = form.on_plan(np.array([t]))
        view = ((n[1], -n[0], 0), (0, 0, 1), (n[0], n[1], 0))
        out += sheet.trace(view, [(float(q[0] * n[1] - q[1] * n[0]), z)], (q[0] - 0.30, q[0] + 0.30))
    return out


class Body(carving.Body):
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, sheet, grid=1.0):
        self.skin = skin = carving.Skin(sheet, *(grid * g for g in GRID))
        trace, cut = sheet.trace, skin.cut
        true = lambda places, off=0.0028: followed(sheet, places, off)  # noqa: E731
        end = (float(sheet.shape[0] - 1), float(sheet.shape[1] - 1))
        at, last = lambda x: float(form.at(x)), form.END  # noqa: E731

        def off_arches(line):
            for name in ARCHES:
                line = skin.trim(line, name, False, 0.014)
            return line

        def open_(places):
            cut("", places, closed=False)
            return places

        rings, crossings, known = [], [], {}
        for axle in (0, 1):
            x, z = AXLES[axle], HUB
            places = surface.arch(sheet, (x, z), ARCH_R[axle], off_by=0.0028)
            open_(places)
            skin.region(f"arch{axle}", [*places, (axle * end[0], end[1])])
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in sheet(places)]
            for out, every in ((0.016, 1), (0.046, 1), (0.085, 2), (0.140, 2)):
                ring = [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1:every] if z + ARCH_R[axle] * s > 0.30]
                # (With corners where the lines along the waist and the bumper's seam cross it.)
                for level, way in [*((level, 1 - 2 * axle) for level in WAIST), ((BUMPER, form.SHELF[1])[axle], 2 * axle - 1)]:
                    q = (x + way * math.sqrt((ARCH_R[axle] + out) ** 2 - (level - z) ** 2), level)
                    ring = [c for c in ring if math.dist(c, q) > 0.35 * every * 0.045] + [q]
                    crossings.append(q)
                ring.sort(key=lambda c: (math.atan2(c[1] - z, c[0] - x) + math.pi / 2) % (2 * math.pi))
                line = trace(SIDE, ring, (x - 0.7, x + 0.7))
                known.update({c: q for c, q in zip(ring, line) if c in crossings})
                rings.append(line)

        # The cockpit: the windscreen's foot, the black edge round it, the tub, its walls in steps.
        lid = (0.1, 1.6)
        self.foot = open_(trace(TOP, curve(FOOT, STEP * 1.5), (1.2, 1.7)))
        self.rim = open_([self.foot[-1], *trace(TOP, curve(RIM, STEP * 1.6, turn=16), (1.4, 3.4))[1:]])
        skin.region("cockpit", [*self.foot, *self.rim[1:]])
        self.rear_rim = next(i for i, q in enumerate(self.rim) if sheet([q])[0][0] > 2.57)
        self.tub = filleted(TUB, STEP * 2.6, turn=22)
        for name, by in (("tub", 0.0), ("tub1", 0.012), ("tub2", 0.026), ("tub3", 0.036)):
            line = half_inset(self.tub, by)
            line[0], line[-1] = (line[0][0], 0.0), (line[-1][0], 0.0)
            skin.region(name, open_(trace(TOP, line, (1.4, 3.0))))
        for x in DOOR_INNER:
            edge = float(np.interp(x, [p[0] for p in RIM[:9]], [p[1] for p in RIM[:9]]))
            open_(trace(TOP, [(x, a) for a in (edge, 0.655, 0.643, 0.629)], (1.4, 3.0)))
        for a in TUNNEL[:2]:
            open_(trace(TOP, [(x, a) for x in (1.654, 2.0, 2.4, 2.786)], (1.4, 3.0)))
        flat = lambda z: lambda points, places, normals: np.stack([points[:, 0], points[:, 1], np.full(len(points), z)], axis=1)  # noqa: E731
        skin.press("tub1", lambda points, places, normals: points - [0, 0, 0.022])
        skin.press("tub2", flat(SILL_TOP))
        skin.press("tub3", lambda points, places, normals: np.stack([points[:, 0], points[:, 1], np.interp(points[:, 1], TUNNEL[:2], (TUNNEL[2], FLOOR))], axis=1))

        # The bonnet with the head lamps' lids, the scuttle.
        self.lid_rear = open_(true(trace(TOP, curve(LID_REAR, STEP * 1.2), lid)))
        self.lid_side = open_([*true(trace(TOP, curve(LID_SIDE, STEP * 1.2), lid))[:-1], self.lid_rear[-1]])
        self.lid_front = open_([*true(trace(TOP, curve(LID_FRONT, STEP * 1.2), lid))[:-1], self.lid_side[0]])
        open_([self.lid_rear[-1], self.foot[-1]])
        skin.region("cowl", [*self.lid_rear, self.foot[-1], *self.foot[-2::-1]])
        skin.region("bonnet", [*self.lid_front, *self.lid_side[1:], *self.lid_rear[-2::-1]])
        nearest = lambda line, q: min(line, key=lambda p: math.dist(skin.flat(p), skin.flat(q)))  # noqa: E731
        eyelid = trace(TOP, filleted(EYELID, STEP * 1.4, turn=30), lid)
        eyelid[0], eyelid[-1] = nearest(self.lid_front, eyelid[0]), nearest(self.lid_side, eyelid[-1])
        self.eyelid = open_(eyelid)
        i, j = self.lid_front.index(eyelid[0]), self.lid_side.index(eyelid[-1])
        skin.region("eyelid", [*eyelid, *self.lid_side[j - 1 :: -1], *self.lid_front[-2:i:-1]])

        # The door, the wing and the seam before it, the front bumper.
        side = (1.0, 3.0)
        door = trace(SIDE, crossed(curve(DOOR, STEP * 1.4, turn=26)[::-1], (0.016, 0.0015, -0.011))[::-1], side)
        door[0] = nearest(self.rim[1:-1], door[0])
        back = trace(SIDE, crossed(curve(DOOR_REAR, STEP * 1.4, turn=26), (0.016, 0.0015, -0.011)), side)
        back[-1] = nearest(self.rim[1:-1], trace(TOP, [(DOOR_INNER[1], 0.700)], side)[0])
        self.sill = off_arches(trace(SIDE, [(x, SILL) for x in (1.05, 1.18, 1.30, 1.455, 1.70, 1.93, 2.16, 2.416, 2.52, 2.65, 2.85)], (0.9, 3.0)))
        low = trace(SIDE, [(x, DOOR_LOW) for x in (1.455, 1.70, 1.93, 2.16, 2.416)], side)
        low[0], low[-1] = door[-1], back[0]
        self.door_low = open_(low)
        self.door = (open_(true(door)), open_(true(back)))
        open_(self.sill)
        a, b = (self.rim.index(q) for q in (door[0], back[-1]))
        i = self.sill.index(nearest(self.sill, door[-1]))
        open_([door[-1], self.sill[i]])
        skin.region("door", [*self.door[0], *low[1:-1], *self.door[1], *self.rim[b - 1 : a : -1]])
        skin.region("sill", [*self.sill, (skin.unflat(skin.flat(self.sill[-1]))[0], end[1]), (self.sill[0][0], end[1])])
        seam = [(t, BUMPER) for t in (0.0, 0.14, 0.28, 0.42, 0.54, 0.64, 0.74, 0.84, 0.94)]
        crossed_at = lambda level, sign: [known[c] for c in sorted(known, key=lambda c: sign * c[0]) if c[1] == level]  # noqa: E731
        self.front_seam = open_(off_arches([*around(sheet, seam), *crossed_at(BUMPER, 1), *around(sheet, [(at(0.53), BUMPER), (at(0.60), BUMPER)])]))
        foot = [*trace(TOP, WING_FRONT[0], lid), *trace(SIDE, WING_FRONT[1], NOSE)]
        foot[-1] = nearest(self.front_seam, foot[-1])
        # (Smoothly through all of them, in the sheet's own places.)
        way = np.array([self.lid_side[0], *foot])
        far = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(sheet(way), axis=0), axis=1))])
        way = form.Curve(far, way)(np.linspace(0, far[-1], 8))
        self.wing_seam = open_([self.lid_side[0], *map(tuple, way[1:-1].tolist()), foot[-1]])
        k = self.front_seam.index(foot[-1])
        skin.region("nose", [*self.lid_front, *self.wing_seam[1:], *self.front_seam[k - 1 :: -1]])
        skin.region("fender", [*self.wing_seam, *self.front_seam[k + 1 :], *self.sill[: i + 1], *self.door[0][::-1], *self.rim[a - 1 :: -1], *self.lid_side[-1:0:-1]])
        skin.region("front bumper", [*self.front_seam, (self.front_seam[-1][0], end[1]), (0.0, end[1]), (0.0, 0.0)])
        chin = off_arches(trace(FRONT, CHIN, NOSE))
        self.chin = open_(chin)
        skin.region("chin", [*chin, (chin[-1][0], end[1]), (0.0, end[1]), (0.0, 0.0)])

        # The nose's mouth and lamps.
        line = filleted(MOUTH, STEP * 1.6, turn=26)
        for name, by in (("mouth out", -0.013), ("mouth", 0.0), ("mouth in", 0.009)):
            drawn = half_inset(line, by)
            skin.region(name, open_(trace(FRONT, drawn, NOSE)))
        skin.press("mouth", pressed(0.009, (1, 0, 0)))  # (a rolled lip round it)
        skin.press("mouth in", pressed(MOUTH_DEEP, (1, 0, 0)))
        line = filleted(LAMP, STEP * 1.6, True, 26)
        self.lamp = cut("lamp", trace(FRONT, line, NOSE))
        cut("lamp in", trace(FRONT, inset(line, 0.005), NOSE))
        cut("lamp out", trace(FRONT, inset(line, -0.017), NOSE))
        skin.press("lamp in", pressed(LAMP_DEEP, (0.85, -0.45, -0.1)))

        # The tail: the lamps, the boot lid, the bumper with its shelf, the apron.
        line = filleted(TAIL_LAMP, STEP * 1.6, True, 24)
        self.tail = cut("tail lamp", trace(CORNER, line, TAIL))
        cut("tail lamp in", trace(CORNER, inset(line, 0.007), TAIL))
        skin.press("tail lamp in", pressed(-TAIL_DEEP, OUTWARDS))
        high = trace(REAR, BOOT_REAR, TAIL)
        high[-1] = nearest(self.tail, high[-1])
        low = trace(REAR, BOOT_LOW, TAIL)
        low[0] = nearest(self.tail, low[0])
        side = trace(TOP, BOOT_SIDE, (3.0, 3.9))
        side[0] = nearest(self.rim[self.rear_rim :], side[0])
        self.boot = open_(true([*side, *high], 0.002))
        self.boot_low = open_(low)
        i, j = self.tail.index(high[-1]), self.tail.index(low[0])
        ring = self.tail[i:] + self.tail[:i]
        way = ring[1 : ring.index(low[0])]
        other = [self.tail[i], *ring[:0:-1]]
        other = other[1 : other.index(low[0])]
        skin.region("boot", [*self.rim[: self.rim.index(side[0]) : -1], *self.boot, *(way if len(way) < len(other) else other), *low])
        back_ = [at(x) for x in (3.24, 3.32, 3.53, 3.59, 3.65, 3.71, 3.755, 3.795, 3.830)] + [last - d for d in (0.57, 0.50, 0.43, 0.36, 0.27, 0.18, 0.09, 0.0)]
        places = around(sheet, [(t, form.SHELF[1]) for t in back_])
        self.back_seam = open_(off_arches([*places[:2], *crossed_at(form.SHELF[1], 1), *places[2:]]))
        skin.region("rear bumper", [*self.back_seam, end[:1] + (0.0,), end, (self.back_seam[0][0], end[1])])
        for name, by in (("recess", 0.0), ("recess in", 0.020)):
            skin.region(name, open_(trace(REAR, half_inset(RECESS, by), TAIL)))
        skin.press("recess in", pressed(-0.024, BEHIND))
        apron = off_arches(around(sheet, [(t, APRON) for t in [at(3.42), at(3.475), *back_[2:]]]))
        self.apron = open_(apron)
        skin.region("apron", [*apron, (end[0], 0.0), end, (apron[0][0], end[1])])

        names = ("mouth out", "lamp out", "recess", "tail lamp", "cockpit", "cowl", *ARCHES)
        self.free = []
        for line in rings:
            self.free += self.off(line, names[:-2])
        shelf = [around(sheet, [(t, z) for t in back_[2:]]) for z in (form.SHELF[0] - 0.045, form.SHELF[0] - 0.017, form.SHELF[0], form.SHELF[0] + 0.017, form.SHELF[0] + 0.031)]
        raised = [trace(TOP, [(x, a) for x in (0.60, 0.72, 0.84, 0.96, 1.08, 1.18)], lid) for a in (0.11, 0.20, 0.32)]
        waist = []
        for level in WAIST:
            line = {x: trace(SIDE, [(x, level)], (0.9, 3.0))[0] for x in (1.33, 1.413, 1.60, 1.80, 2.00, 2.20, 2.40, 2.545)}
            line.update({c[0]: q for c, q in known.items() if c[1] == level})
            waist.append([line[x] for x in sorted(line)])
        lips = [around(sheet, [(t, z) for t, _ in seam[:-1]]) for z in (BUMPER - 0.042, BUMPER - 0.006, BUMPER + 0.006, BUMPER + 0.020)]
        for line in [*shelf, *waist, *lips, *raised]:
            self.free += self.off(line, names)
        for along, between, shares in BENDS:
            for line in self.bend(sheet, along, between, shares):
                self.free += self.off(line, names)
        for line in self.free:
            open_(line)
        for name in ("mouth in", "lamp in", "tail lamp in", "tub3"):
            skin.plain(name)

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        if within("arch0") or within("arch1"):
            return None
        if within("cockpit"):
            door = DOOR_INNER[0] < x < DOOR_INNER[1]
            if within("tub3"):
                return "Shell", "Carpet", None
            if within("tub"):
                return "Door.R" if door and a > 0.5 and not within("tub2") else "Shell", "Trim", None
            return "Door.R" if door and a > 0.6 else "Shell", "Trim", "Carpet" if x > DOOR_INNER[1] else None
        if within("cowl"):
            return "Shell", "Dark", None
        if within("tail lamp") or within("lamp"):
            return "Shell", "Dark", None
        if within("eyelid"):
            return "Shell", "Paint", "Inside"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("front bumper"):
            return "FrontBumper", "Dark" if within("mouth") else "Trim" if within("chin") else "Paint", None if within("mouth") else "Inside"
        if within("rear bumper"):
            return "RearBumper", "Dark" if within("apron") else "Paint", "Inside"
        if within("sill"):
            return "Shell", "Dark", "Trim"
        if within("nose"):
            return "Shell", "Paint", "Inside"
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if within("fender"):
            return "Fender.R", "Paint", "Inside"
        if within("boot"):
            return "Hatch", "Paint", "Trim"
        return "Shell", "Paint", "Trim"


# Tight bends: along which columns or rows; between which rows "u" or columns "v"; at which shares
# of the turn a line of corners lies.
BENDS = (
    ((0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0), ("u", (51.5, 58.5)), (0.2, 0.4, 0.6, 0.8)),
)


def crossed(line, beside):
    """A line seen from the side, rising, with corners where it crosses the fold along the side, and
    lines `beside` it."""
    out = [line[0]]
    for p, q in zip(line, line[1:]):
        cuts = sorted(t for t in ((form.LINE_UP + d - p[1]) / (q[1] - p[1]) if q[1] != p[1] else -1 for d in beside) if 0.08 < t < 0.92)
        out += [tuple(car.lerp(p[k], q[k], t) for k in (0, 1)) for t in cuts] + [q]
    return out


def body(pieces, sheet, grid):
    made = Body(sheet, grid)
    skin = made.skin
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - AXLES[k], z - HUB) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > COLUMNS - 1 - 1e-6 or u > sheet.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    kept, ours = [], {name: [] for name in INNER}
    for t, kind in zip(tris, kinds):
        if kind and where[list(t), 1].max() > 0:  # (not what lies all on the middle)
            kept.append(t)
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
    openings = [((AXLES[k], HUB), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    # (The front arch's lip goes with what it is the edge of: the bumper, the sill, the wing.)
    lip = lambda p, q: pieces.mesh("FrontBumper" if max(p[0], q[0]) < AXLES[0] and max(p[2], q[2]) < BUMPER + 0.012 else "Shell" if min(p[0], q[0]) > AXLES[0] and max(p[2], q[2]) < SILL + 0.012 else "Fender.R")  # noqa: E731
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [lip, None], keep=True)
    walls(pieces, sheet)
    return made


# The pieces whose insides are laid with fewer corners than their outsides (the shell's: the nose, the
# rear quarters with the sills, what the folded top lies on): how far off the skin, the tone.
INNER = {"FrontBumper": (0.060, "Inside"), "RearBumper": (0.030, "Inside"), "Bonnet": (0.014, "Inside"), "Door.R": (0.012, "Trim"), "Fender.R": (0.016, "Inside"), "Hatch": (0.016, "Trim"), ("Shell", "Inside"): (0.012, "Inside"), ("Shell", "Trim"): (0.012, "Trim"), ("Shell", "Carpet"): (0.012, "Carpet")}


def walls(pieces, sheet):
    """The engine room's rear wall up to the dashboard's shelf, the pillars the doors hang on beside it;
    the boot's front wall behind the seats, over the rear wells too."""
    shell = lambda points, way, front, back: pieces.face("Shell", [P(*p) for p in points], way, front, back)  # noqa: E731
    beside = lambda x, zs: [float(q[1]) - 0.008 for q in sheet(sheet.trace(SIDE, [(x, z) for z in zs], (0.9, 3.0)))]  # noqa: E731
    wide, low, post = 0.655, 0.125, 1.500
    top = [(a, z - 0.012) for _, a, z in sheet(sheet.trace(TOP, [(WALL - 0.010, a) for a in (0.0, 0.33, 0.60)], (1.3, 1.8)))]
    shell([(WALL, 0, low), (WALL, wide + 0.006, low), (WALL, wide + 0.006, top[-1][1]), *((WALL, a, z) for a, z in top[::-1])], (0, 1, 0), "Inside", "Trim")
    zs = (0.16, 0.30, 0.45, 0.60, 0.70, 0.765)
    side = list(zip(beside(post, zs), zs))
    shell([(WALL, wide, low), (post, wide, low), (post, wide, top[-1][1]), (WALL, wide, top[-1][1])], (0, 1, 0), "Carpet", "Carpet")
    shell([(post, wide, low), *((post, a, z) for a, z in side), (post, wide, top[-1][1])], (0, 1, 0), "Carpet", "Carpet")
    back, inner = BOOT_WALL, TRACK[1] / 2 - TIRE_WIDTH[1] / 2 - WELL_CLEARANCE[1] - 0.012
    deck = [(a, z - 0.006) for _, a, z in sheet(sheet.trace(TOP, [(back, a) for a in (0.0, 0.35, 0.62)], (2.6, 3.2)))]
    over = HUB + math.sqrt(ARCH_R[1] ** 2 - (AXLES[1] - back) ** 2) + 0.015
    zs = (over, 0.70, 0.76)
    shell([(back, 0, low), (back, inner, low), (back, inner, over), *((back, a, z) for a, z in zip(beside(back, zs), zs)), *((back, a, z) for a, z in deck[::-1])], (0, -1, 0), "Carpet", "Carpet")


BOOT_WALL = 2.850

# --- The windscreen, the quarter windows, the folded top ---------------------------------------

# The screen's frame, half of it from the pillar's foot up to the corner and over to the middle: the
# glass's edge, then round the outside to the rear and back underneath (x, a, z); the last two are
# the black seal the soft top meets.
_FOOT = ((1.508, 0.670, 0.785), (1.515, 0.690, 0.785), (1.533, 0.704, 0.785), (1.560, 0.705, 0.785), (1.573, 0.697, 0.785), (1.569, 0.680, 0.785), (1.541, 0.667, 0.785))
_CORNER = ((1.886, 0.558, 1.121), (1.895, 0.575, 1.128), (1.912, 0.586, 1.129), (1.946, 0.587, 1.123), (1.965, 0.577, 1.116), (1.961, 0.562, 1.106), (1.921, 0.551, 1.106))
_TURN = (0.022, -0.008, 0.022)  # from there to where pillar and header would meet, were the corner not round
_HEADER = tuple((x, 0.0, z) for x, z in ((1.862, 1.184), (1.872, 1.198), (1.893, 1.208), (1.936, 1.213), (1.956, 1.207), (1.951, 1.180), (1.898, 1.172)))
_SAG = (0.034, 0.043)  # how much further back and lower the header is at 0.50 across
FRAME_TONES = ("Paint", "Paint", "Paint", "Paint", "Dark", "Dark", "Dark")


def frame_rings():
    """The frame's sections from the foot of the pillar to the middle."""
    foot, corner, head = (np.array(r) for r in (_FOOT, _CORNER, _HEADER))

    def pillar(t):
        ring = foot + (corner - foot) * t
        ring[:, 1] += 0.012 * math.sin(math.pi * t)  # (the pillars bow out a little)
        return ring

    def header(a):
        s = (a / 0.50) ** 2.3
        return head + np.array([_SAG[0] * s, a, -_SAG[1] * s])

    rings = [pillar(t) for t in (0.0, 0.22, 0.44, 0.66, 0.86)]
    first, turn, last = pillar(0.86), corner + np.array(_TURN), header(0.42)
    for s in (0.22, 0.42, 0.6, 0.8):
        rings.append(first * (1 - s) ** 2 + turn * 2 * s * (1 - s) + last * s * s)
    return rings + [header(a) for a in (0.42, 0.29, 0.145, 0.0)]


def glass(w):
    """Points of the screen's glass: `u` across (0 the middle, 1 the pillar), `t` upwards."""
    rings = np.array([r[0] for r in frame_rings()])
    corner = 7  # (the middle of the bend)
    sizes = lambda p: np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])  # noqa: E731
    side, head = rings[: corner + 1], rings[corner:][::-1]
    on = lambda p, t: np.array([np.interp(t * sizes(p)[-1], sizes(p), p[:, k]) for k in range(3)])  # noqa: E731
    foot = np.array(form_points(w, [(x, min(a, 0.655)) for x, a in curve(FOOT, 0.03, turn=4)])) - [0, 0, 0.004]
    foot[-1] = side[0]

    def at(u, t):
        # (Between its four edges, as a patch is spanned.)
        low, high, middle, outer = on(foot, u), on(head, u), None, on(side, t)
        middle = foot[0] + (head[0] - foot[0]) * t
        across = middle + (outer - middle) * u
        up = low + (high - low) * t
        corners = (foot[0] * (1 - u) + foot[-1] * u) * (1 - t) + (head[0] * (1 - u) + head[-1] * u) * t
        out = up + across - corners
        out[0] -= 0.010 * math.sin(math.pi * t) * (1 - u * u)
        # (Its edges a little inside the frame.)
        return out + np.array([0.004, 0.008, 0.001]) * (u >= 1) + np.array([0.007, 0.0, 0.004]) * (t >= 1)

    return at


def form_points(w, line, near=(1.2, 1.8)):
    return w.sheet(w.sheet.trace(TOP, line, near))


def windscreen(w):
    mesh = w.pieces.mesh("Shell")
    rings = [[Vector(P(*p)) for p in ring] for ring in frame_rings()]
    n = len(FRAME_TONES)
    for p, q in zip(rings, rings[1:]):
        middle = (sum(p, Vector()) + sum(q, Vector())) / (2 * n)
        for i in range(n):
            j = (i + 1) % n
            quad = [p[i], p[j], q[j], q[i]]
            if car.normal(quad).dot(sum(quad, Vector()) / 4 - middle) < 0:
                quad.reverse()
            mesh.face(quad, FRAME_TONES[i])
    at = glass(w)
    us, ts = (0.0, 0.2, 0.4, 0.6, 0.78, 0.9, 0.97, 1.0), (0.0, 0.05, 0.3, 0.55, 0.75, 0.88, 0.965, 1.0)
    for i, (u0, u1) in enumerate(zip(us, us[1:])):
        for j, (t0, t1) in enumerate(zip(ts, ts[1:])):
            quad = [at(u0, t0), at(u1, t0), at(u1, t1), at(u0, t1)]
            edge = i == len(us) - 2 or j in (0, len(ts) - 2)
            w.face(mesh, quad, "Dark" if edge else "Glass", (-1, 0.2, 1))
            if edge:
                w.face(mesh, quad, "Dark", (1, -0.2, -1))


def bar(mesh, line, across, thick, tone):
    """A square bar along a line of points: `across` one way of its section, `thick` its size."""
    line = [Vector(p) for p in line]
    rings = []
    for i, p in enumerate(line):
        way = (line[min(i + 1, len(line) - 1)] - line[max(i - 1, 0)]).normalized()
        s = way.cross(Vector(across)).normalized() * thick[0] / 2
        t = s.cross(way).normalized() * thick[1] / 2
        rings.append([P(*(p + s * c + t * d)) for c, d in ((1, 1), (-1, 1), (-1, -1), (1, -1))])
    car.solid(mesh, rings, tone)


def quarter_windows(w):
    """The small fixed window in the door's front corner, its black post behind it."""
    mesh = w.pieces.mesh("Door.R")
    # (Along the frame's rear edge, up into its corner.)
    front = [ring[4] + [-0.003, -0.003, 0.0] for ring in frame_rings()[:7]]
    front[0] = front[0] + (front[1] - front[0]) * 0.4
    low = np.array((1.930, 0.6985, 0.812))
    high = front[-1] + [0.002, -0.008, -0.004]
    count = len(front) - 1
    post = [low + (high - low) * t + np.array([-0.010, 0.010, 0]) * math.sin(math.pi * t) for t in np.linspace(0, 1, count + 1)]
    for k in range(count - 1):  # (its last corner is behind the post)
        w.face(mesh, [front[k], post[k], post[k + 1], front[k + 1]], "Glass", (0, 1, 0.3))
    bar(mesh, post, (0, 1, 0), (0.016, 0.012), "Dark")
    bar(mesh, [front[0] + np.array([0, 0.002, -0.004]), post[0]], (0, 1, 0), (0.016, 0.018), "Dark")


# The folded top under its cover: along the middle how high it stands over the skin, by the share of
# the way from its front edge (over the seats' backs) to the seam behind it.
HUMP = form.Curve([(0.0, 0.020), (0.12, 0.052), (0.30, 0.066), (0.50, 0.064), (0.68, 0.052), (0.82, 0.032), (0.93, 0.013), (1.0, 0.001)])
COVER_FRONT = [(2.800, 0.0), (2.800, 0.20), (2.796, 0.38), (2.772, 0.50), (2.715, 0.590), (2.655, 0.640), (2.606, 0.664)]


def folded_top(w):
    mesh = w.pieces.mesh("Shell")
    sheet = w.sheet
    front = np.array(curve(COVER_FRONT, 0.075))
    back = np.array(RIM_BACK(len(front)))
    ts = (0.0, 0.05, 0.14, 0.27, 0.42, 0.57, 0.71, 0.84, 0.94, 1.0)
    rows = []
    for (x0, a0), (x1, a1) in zip(front, back):
        long = math.hypot(x1 - x0, a1 - a0)
        line = [(x0 + (x1 - x0) * t, a0 + (a1 - a0) * t) for t in ts]
        base = form_points(w, line, (2.3, 3.4))
        high = np.array([float(HUMP(t)) for t in ts]) * min(1.0, 0.35 + long / 0.62)
        # (Two soft folds of the cloth.)
        high += 0.0045 * np.sin(np.array(ts) * 4 * math.pi) * min(1.0, long / 0.3)
        rows.append(base + np.outer(high, (0, 0, 1)))
    for p, q in zip(rows, rows[1:]):
        for i in range(len(ts) - 1):
            w.face(mesh, [p[i], p[i + 1], q[i + 1], q[i]], "Trim", (0, 0, 1))
        w.face(mesh, [p[0], q[0], q[0] - [0, 0, 0.075], p[0] - [0, 0, 0.075]], "Trim", (-1, -0.3, 0))
    # The cover's edge: a cord along the seam.
    w.seam("Shell", w.made.rim[w.made.rear_rim :], 0.010, 0.0035, "Dark")


def RIM_BACK(count):
    """`count` points along the rear of the cockpit's edge, a little inside, from the middle out."""
    line = curve([p for p in RIM if p[0] > 2.57], 0.02)[::-1]
    p = np.array(line)
    s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
    t = np.linspace(0, s[-1], count)
    out = np.stack([np.interp(t, s, p[:, k]) for k in (0, 1)], axis=1)
    out[:, 1] = np.maximum(out[:, 1] - 0.004, 0)
    out[:, 0] -= 0.004 * (1 - out[:, 1] / 0.70)
    return out


# --- Lamps and details ------------------------------------------------------------------------

def seams(w):
    """The shut lines."""
    b = w.made
    w.seam("Bonnet", b.lid_front, 0.006)
    w.seam("Bonnet", b.lid_side)
    w.seam("Bonnet", b.eyelid, 0.0075)
    w.seam("Door.R", b.door[0])
    w.seam("Door.R", b.door[1])
    w.seam("Door.R", b.door_low, 0.0045)
    # The line pressed into the side, from arch to arch.
    line = lambda *xs: w.sheet.trace(SIDE, [(x, form.LINE_UP - 0.004) for x in xs], (0.9, 3.0))  # noqa: E731
    w.seam("Fender.R", line(1.118, 1.155, 1.20, 1.26, 1.33, 1.411), 0.0045, 0.0022, "Inside")
    w.seam("Door.R", line(1.416, 1.60, 1.80, 2.00, 2.20, 2.40, 2.540), 0.0045, 0.0022, "Inside")
    w.seam("Shell", line(2.547, 2.63, 2.69, 2.74, 2.777), 0.0045, 0.0022, "Inside")
    w.seam("Fender.R", b.wing_seam, 0.005)
    w.seam("FrontBumper", b.front_seam, 0.005, 0.0032)
    w.seam("Hatch", b.boot)
    w.seam("Hatch", b.boot_low, 0.007)
    w.seam("RearBumper", b.back_seam, 0.005, 0.0036)
    # Under each tail lamp down to the bumper.
    w.seam("Shell", w.sheet.trace(REAR, [(0.578, 0.600), (0.578, 0.572), (0.578, 0.549)], TAIL), 0.004)
    # The fuel flap on the left rear wing.
    rings = []
    for radius in (0.0605, 0.0650):
        places = w.sheet.trace(TOP, surface.ellipse(3.292, 0.632, radius, radius * 0.96, 0, 10), (3.0, 3.6))
        rings.append([P(x, -a, z) for x, a, z in w.sheet(places) + w.sheet.normal(places) * 0.0030])
    for i in range(10):
        j = (i + 1) % 10
        face = [Vector(rings[0][i]), Vector(rings[1][i]), Vector(rings[1][j]), Vector(rings[0][j])]
        w.pieces.whole("Shell").face(face if car.normal(face).z > 0 else face[::-1], "Dark")


def front_lamps(w):
    """The nose's lamps: a clear lens with the lamp inside and the amber indicator outside."""
    mesh = w.pieces.mesh("Shell")
    way, out = np.array((0.85, -0.45, -0.1)), (-0.85, 0.45, 0.1)
    ends = [(0.3425, 0.562, 0.584), (0.348, 0.553, 0.594), (0.361, 0.548, 0.5985), (0.420, 0.548, 0.6020), (0.474, 0.548, 0.6030), (0.500, 0.548, 0.6030), (0.548, 0.548, 0.6010), (0.606, 0.548, 0.5955), (0.619, 0.553, 0.5905), (0.6255, 0.562, 0.5810)]
    lens(w, mesh, FRONT, ends, NOSE, way, 0.0025, ("Metal", "HeadLamp", "HeadLamp", "HeadLamp", "Metal", "Indicator", "Metal", "Metal", "Metal"), out)


def tail_lamps(w):
    """Each a wide oval of smoked glass (black, or it is lost in red paint by day): a round reversing lamp in it
    near the middle of the car, the amber indicator outside, each in red glass that is tail and brake lamp."""
    mesh = w.pieces.mesh("Shell")
    way = -np.array(OUTWARDS)
    out = (1, 1, 0)
    ends = [(-2.467, 0.655, 0.697), (-2.460, 0.632, 0.720), (-2.446, 0.616, 0.736), (-2.424, 0.609, 0.7435), (-2.395, 0.608, 0.7435), (-2.350, 0.608, 0.742), (-2.270, 0.608, 0.739), (-2.180, 0.608, 0.736), (-2.142, 0.609, 0.733), (-2.120, 0.616, 0.724), (-2.106, 0.632, 0.708), (-2.100, 0.650, 0.690)]
    lens(w, mesh, CORNER, ends, TAIL, way, 0.003, ("Dark",) * 11, out)
    # In the glass the round lamp: red round the clear glass, which stands out a little.
    middle = w.at(CORNER, [(-2.412, 0.675)], TAIL, way, 0.003)[0]
    n = w.sheet.normal(w.sheet.trace(CORNER, [(-2.412, 0.675)], TAIL))[0]
    w.bowl(mesh, middle, tuple(n), (0, 0, 1), ((0.0590, 0.004, "TailBrake"), (0.0340, 0.0085, "Metal"), (0.0310, 0.0100, "Metal")), 14, "ReverseLamp")
    # The red field outside it with the indicator in its middle.
    field = filleted([(-2.342, 0.734, 0.034), (-2.113, 0.728, 0.046), (-2.113, 0.617, 0.046), (-2.342, 0.617, 0.034)], 0.05, True, 30)
    amber = filleted([(-2.303, 0.704, 0.028), (-2.166, 0.701, 0.030), (-2.166, 0.646, 0.030), (-2.303, 0.646, 0.028)], 0.05, True, 30)
    count = 20
    edge, face = (w.at(CORNER, evenly(line, count), TAIL, way, off) for line, off in ((field, -0.0012), (amber, -0.0030)))
    for i in range(count):
        j = (i + 1) % count
        w.face(mesh, [edge[i], edge[j], face[j], face[i]], "TailBrake", out)
    columns = [(-2.305, 0.662, 0.688), (-2.297, 0.650, 0.699), (-2.281, 0.645, 0.7045), (-2.237, 0.645, 0.7038), (-2.192, 0.645, 0.7022), (-2.174, 0.650, 0.6970), (-2.164, 0.661, 0.686)]
    lens(w, mesh, CORNER, columns, TAIL, way, -0.0044, ("Indicator",) * 6, out)


def evenly(line, count):
    """`count` points at even angles round the middle of a closed outline."""
    p = np.array([q[:2] for q in line], float)
    middle = (p.min(axis=0) + p.max(axis=0)) / 2
    size = (p.max(axis=0) - p.min(axis=0)) / 2
    q = np.concatenate([p, p[:1]])
    fine = np.concatenate([a + (b - a) * np.linspace(0, 1, 12, endpoint=False)[:, None] for a, b in zip(q, q[1:])])
    angle = np.arctan2(*((fine - middle) / size).T[::-1])
    return [tuple(fine[np.abs(np.angle(np.exp(1j * (angle - t)))).argmin()].tolist()) for t in np.arange(count) * 2 * math.pi / count]


def lamp_carriers(w):
    """What holds the nose's lamps and the shut lids over them with the bonnet off: a plate behind each
    lamp's housing and a slab back to the wheel well; behind the tail lamps a lining (seen from the boot)."""
    shell = w.pieces.mesh("Shell")
    for line, view, near, way, deep in ((LAMP, FRONT, NOSE, np.array((0.85, -0.45, -0.1)), LAMP_DEEP), (TAIL_LAMP, CORNER, TAIL, -np.array(OUTWARDS), TAIL_DEEP)):
        wall = w.at(view, filleted(line, 0.2, True, 60), near, way, deep + 0.010)
        middle = wall.mean(axis=0)
        for p, q in zip(wall, [*wall[1:], wall[0]]):
            w.face(shell, [p, q, middle], "Trim", tuple(way))
    x0, x1, a = 0.300, AXLES[0] - ARCH_R[0] + 0.03, 0.500
    lid = lambda x: float(w.sheet(w.sheet.trace(TOP, [(x, a)], (0.1, 1.6)))[0][2]) - 0.012  # noqa: E731
    car.solid(shell, [section(x0, a + d, 0.0, [(x1 - x0, 0.50), (0.0, 0.52), (0.0, lid(x0)), (x1 - x0, lid(x1))]) for d in (-0.012, 0.012)], "Trim")


def pill(x0, x1, z0, z1, n=4):
    r = (z1 - z0) / 2 - 1e-4
    return car.rounded(x0, x1, z0, z1, (r,) * 4, n)


def front_details(w):
    mesh = w.pieces.mesh("FrontBumper")
    # The plate, blank, over the mouth's upper lip; bars across the mouth.
    surface.plate(w.sheet, P, mesh, FRONT, 0.376, 0.486, 0.260, 0.012, NOSE)
    for z, half in ((0.352, 0.375), (0.318, 0.345)):
        quads = w.at(FRONT, [(a, z + dz) for dz in (0.0, 0.009) for a in (0.0, half * 0.55, half)], NOSE, BEHIND, 0.045)
        for i in (0, 1):
            w.face(mesh, [quads[i], quads[i + 1], quads[i + 4], quads[i + 3]], "Trim", AHEAD)
    # The amber side lamps in the bumper's ends, the round repeaters on the wings.
    for outline, tone, lift in ((pill(0.262, 0.424, 0.418, 0.474), "Dark", 0.0025), (pill(0.2655, 0.4205, 0.4215, 0.4705), "Indicator", 0.0050)):
        w.lay(mesh, SIDE, outline, tone, lift, (0.0, 0.7))
    fender = w.pieces.mesh("Fender.R")
    x, z = 1.297, 0.603
    p = w.sheet.trace(SIDE, [(x, z)], (0.9, 1.6))
    w.bowl(fender, w.sheet(p)[0], tuple(w.sheet.normal(p)[0]), (0, 0, 1), ((0.034, -0.001, "Dark"), (0.0322, 0.004, "Indicator"), (0.020, 0.0085, "Indicator")), 12, "Indicator")
    # The wipers, parked at the glass's foot.
    shell = w.pieces.whole("Shell")
    at = glass(w)
    for line in (((-0.90, 0.060), (-0.45, 0.052), (-0.14, 0.020)), ((-0.08, 0.055), (0.40, 0.060), (0.74, 0.020))):
        half = car.Mesh()
        for (u0, t0), (u1, t1) in zip(line, line[1:]):
            points = []
            for u, t in ((u0, t0), (u0, t0 + 0.034), (u1, t1 + 0.044), (u1, t1)):
                q = at(abs(u), t) + [-0.012, 0, 0.012]
                points.append((q[0], math.copysign(q[1], u), q[2]))
            w.face(half, points, "Dark", (-1, 0, 1))
        for face in half.faces:
            shell.face([half.verts[i] for i in face], "Dark")


def rear_details(w):
    whole, half = w.pieces.whole("RearBumper"), w.pieces.mesh("RearBumper")
    surface.plate(w.sheet, P, w.pieces.mesh("Shell"), REAR, 0.586, 0.698, 0.258, -0.010, TAIL)
    # The reflectors in the bumper's ends; the line under its shelf; the fog lamp hung under it (on an arm of
    # the shell's: the bumper's lower edge is its own).
    for outline, tone, lift in ((pill(3.500, 3.662, 0.418, 0.474), "Dark", 0.0025), (pill(3.5035, 3.6585, 0.4215, 0.4705), "TailLamp", 0.0050)):
        w.lay(half, SIDE, outline, tone, lift, (3.2, 3.9))
    last = form.END
    w.seam("RearBumper", around(w.sheet, [(t, 0.492) for t in [float(form.at(x)) for x in (3.41, 3.50, 3.58, 3.65, 3.71, 3.755, 3.795, 3.830)] + [last - d for d in (0.57, 0.50, 0.43, 0.36, 0.27, 0.18, 0.09, 0.0)]]), 0.004, 0.0030)
    fog = lambda x, a: [P(x, a, 0.215), P(x, a, 0.262)]  # noqa: E731
    shell = w.pieces.whole("Shell")
    car.solid(shell, [[*fog(3.790, a), *fog(3.835, a)[::-1]] for a in (-0.052, 0.052)], "Dark")
    car.solid(shell, [[P(3.560, a, 0.228), P(3.560, a, 0.242), P(3.792, a, 0.258), P(3.792, a, 0.244)] for a in (-0.020, 0.020)], "Dark")
    w.face(shell, [(3.838, a, z) for a, z in ((-0.046, 0.220), (0.046, 0.220), (0.046, 0.257), (-0.046, 0.257))], "RearFog", BEHIND)
    # The notch the exhaust comes out of.
    notch = [(0.427, 0.255), (0.429, 0.270), (0.441, 0.288), (0.461, 0.298), (0.491, 0.298), (0.511, 0.288), (0.523, 0.270), (0.525, 0.255)]
    w.lay(whole, REAR, notch, "Dark", 0.003, TAIL)


def handles(w):
    """The flush handle: a bright pill, its hollow, the lever in it."""
    door = w.pieces.mesh("Door.R")
    near = (2.1, 2.7)
    w.lay(door, SIDE, pill(2.360, 2.520, 0.684, 0.736), "Metal", 0.0015, near)
    w.lay(door, SIDE, pill(2.368, 2.482, 0.692, 0.728), "Dark", 0.0030, near)
    w.lay(door, SIDE, pill(2.400, 2.474, 0.699, 0.721, 3), "Metal", 0.0050, near)
    w.lay(door, SIDE, surface.ellipse(2.500, 0.710, 0.009, 0.009, 0, 8), "Dark", 0.0030, near)


def cabin(w):
    """The doors' pulls inside, the tunnel's console with the hand brake's side left plain."""
    door = w.pieces.mesh("Door.R")
    ring = lambda x, d, z: [P(x, a, z + dz) for a, dz in ((0.640, 0.030 * d), (0.640 - 0.052 * d, 0.022 * d), (0.640 - 0.052 * d, -0.014 * d), (0.640, -0.032 * d))]  # noqa: E731
    car.solid(door, [ring(x, d, z) for x, d, z in ((1.760, 0.3, 0.640), (1.830, 0.9, 0.630), (2.080, 1.0, 0.600), (2.330, 1.0, 0.590), (2.400, 0.4, 0.590))], "Trim")


# The driver's eye (the chassis' `eye`): x, a, z; the driver sits on the left.
EYE = Vector((2.365, -0.33, 0.98))
FOOT_FACES = 14
DOOR_GLASS = (0.081, 0.057)
MIRROR_AT = (1.940, 0.808, 0.890)


def mirrors(w):
    pod = ((0.088, 0.30, 0.32), (0.080, 0.60, 0.60), (0.057, 0.90, 0.89), (0.024, 1.08, 1.08), (0.004, 1.11, 1.12), (-0.002, 1.08, 1.08))
    foot = ((1.905, 0.700, 0.800, 0.046, 0.016), (1.898, 0.742, 0.814, 0.034, 0.016), (1.892, 0.780, 0.850, 0.028, 0.018))
    for side in (-1, 1):
        car.door_mirror(w.pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (3.05, 0.838), pod, foot, 2.3, "Paint", 18)
        # (Its foot, the last part made, is painted too.)
        tones = w.pieces.whole("Mirror.L" if side < 0 else "Mirror.R").tones
        tones[-FOOT_FACES:] = ["Paint"] * FOOT_FACES
    at = glass(w)
    line = np.array([at(0.0, t) for t in np.linspace(0, 1, 21)])
    up = lambda x: float(np.interp(x, line[:, 0], line[:, 2]))  # noqa: E731
    car.interior_mirror(w.pieces.whole("Shell"), P, up, EYE, EYE.x - 0.560, Vector((3.60, 0.0, 1.00)), (0.110, 0.029), (0.012, 0.01, 0.01))


# --- The parts a stock car hasn't ------------------------------------------------------------


def add_ons(w):
    sheet = w.sheet
    # The front lip: a thin splitter under the chin, from arch to arch.
    rings = []
    for x, a, z in sheet([(0.0, float(v)) for v in (0, 2, 4, 6, 8, 10, 12, 14)]):
        _, n = form.on_plan(np.array([float(form.outside(np.array([x]), np.array([a]))[1][0])]))
        rings.append([P(x + n[0][0] * d, max(a + n[0][1] * d, 0) if a > 1e-6 else 0.0, z - 0.014 + e) for d, e in ((0.034, 0.0), (0.036, 0.011), (-0.03, 0.030), (-0.03, -0.004))])
    across_car(w.pieces.whole("FrontLip"), rings, "Paint")
    # The lip on the boot lid: a low blade along its edge.
    rings = []
    for a in (0.0, 0.13, 0.26, 0.38, 0.47, 0.515):
        root = sheet(sheet.trace(TOP, [(3.705 - 0.10 * a * a, a)], (3.3, 3.95)))[0]
        edge = sheet(sheet.trace(REAR, [(a, 0.800 - 0.05 * a * a)], TAIL))[0]
        s = 1.0 if a < 0.4 else 0.75 if a < 0.5 else 0.30
        rings.append([P(*(q[0], a, q[2])) for q in (root - [0, 0, 0.004], root + [0.045, 0, 0.012 * s], np.array([edge[0] + 0.024 * s, a, edge[2] + 0.052 * s]), np.array([edge[0] + 0.030 * s, a, edge[2] + 0.044 * s]), edge + [0.002, 0, 0], edge - [0.02, 0, 0])])
    across_car(w.pieces.whole("RearSpoiler"), rings, "Paint")
    # The wing: an aerofoil on two stands from the boot lid.
    mesh = w.pieces.whole("RearWing")
    x0, zt, span, chord, lift = 3.62, 0.830, 0.62, 0.20, 0.150
    foil = [(chord, 0.020), (chord * 0.5, -0.006), (0.0, 0.0), (0.022, 0.020), (chord * 0.5, 0.026)]
    car.solid(mesh, [section(x0, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        stand = [(0.060, -0.010), (-0.060, 0.000), (0.020, lift * 0.5), (0.04, lift + 0.01), (0.10, lift + 0.012), (0.090, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.36 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.045), (chord + 0.03, 0.055)]
        car.solid(mesh, [section(x0, side * span + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = w.pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.02, 3.785, 0.200, 0.238
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.40, 0.40)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.060), (0.03, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")
    # Blades under the sills, from arch to arch.
    rings = []
    for x in (1.215, 1.50, 1.85, 2.20, 2.50, 2.690):
        a = float(sheet(sheet.trace(SIDE, [(x, 0.200)], (0.9, 3.0)))[0][1])
        rings.append([P(x, a + da, z) for da, z in ((-0.040, 0.140), (0.026, 0.137), (0.038, 0.146), (0.034, 0.170), (0.004, 0.198), (-0.020, 0.198))])
    car.solid(w.pieces.mesh("SideSkirt.R"), rings, "Paint")


CONVEX = (25, 50)
PARTS = (seams, windscreen, quarter_windows, folded_top, front_lamps, lamp_carriers, tail_lamps, front_details, rear_details, handles, cabin, mirrors, add_ons)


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
