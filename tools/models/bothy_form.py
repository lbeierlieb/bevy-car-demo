"""The Bothy's shape, said by a few smooth curves (`bothy.py` lays its sheet onto it), after
`vireo_form.py` (`curves.py` has the curves):

- the *wall*: one upright section carried along the bumpers' and the sides' outline in plan (`PLAN`),
  from the sills right up over the windows to the roof (the glass stands flush): how far in from the
  plan it lies at each height (`SECTIONS`, blended along the line),
- the *face* over the front bumper: the upright panel of grille and lamps, set back from it,
- the *heights*: the bonnet, and the windscreen with the roof,
- the *back*: the upright tail over the rear bumper's step,

their corners rounded where they meet. What stands out of it with an edge of its own (the cladding, the
arches' broad lips, the sills, the front bumper's ends, the middle of the nose) is laid on after
(`proud`), as functions of the distance from a line. Coordinates as in `bothy.py`: x behind the nose,
a across, z up; functions take arrays."""

import numpy as np

from curves import Curve, Line, Shape, fall, join, meet, slope, smooth

# --- The wall ---------------------------------------------------------------------------------

PLAN = Line([(0.0, 0.0), (0.001, 0.20), (0.005, 0.36), (0.014, 0.46), (0.036, 0.545), (0.076, 0.615), (0.126, 0.675), (0.182, 0.725), (0.250, 0.768), (0.335, 0.805), (0.43, 0.833), (0.55, 0.854), (0.70, 0.866), (0.90, 0.872), (1.20, 0.874), (1.60, 0.875), (2.20, 0.876), (2.80, 0.876), (3.30, 0.875), (3.60, 0.871), (3.80, 0.862), (3.95, 0.846), (4.06, 0.822), (4.140, 0.785), (4.198, 0.732), (4.235, 0.670), (4.260, 0.59), (4.278, 0.47), (4.291, 0.30), (4.298, 0.15), (4.300, 0.0)])
END = PLAN.end


def at(x):
    """How far along the plan the side is at `x`."""
    p = PLAN.points
    half = (p[:, 1] > 0.55) & (p[:, 0] > 0.045) & (p[:, 0] < 4.25)
    return np.interp(x, p[half, 0], PLAN.along[half])


on_plan, outside = PLAN.on, PLAN.outside

# How far in from the plan, by height. (The doors lean out upwards, a little, up to 0.9 m, and in over
# it: the change from ground to sky falls on one level line.)
NOSE = [(0.20, 0.120), (0.25, 0.060), (0.285, 0.029), (0.32, 0.013), (0.37, 0.004), (0.43, 0.0), (0.50, 0.001), (0.56, 0.006), (0.62, 0.014), (0.70, 0.030), (0.80, 0.040), (1.00, 0.060), (1.20, 0.09), (1.50, 0.15), (1.80, 0.25)]
CHEEK = [(0.20, 0.100), (0.25, 0.055), (0.285, 0.029), (0.32, 0.015), (0.37, 0.006), (0.43, 0.002), (0.50, 0.0), (0.56, 0.001), (0.62, 0.004), (0.70, 0.010), (0.80, 0.018), (0.90, 0.034), (1.00, 0.078), (1.20, 0.17), (1.50, 0.30), (1.80, 0.45)]
WING = [(0.20, 0.090), (0.25, 0.052), (0.285, 0.030), (0.32, 0.019), (0.37, 0.013), (0.43, 0.010), (0.50, 0.007), (0.60, 0.004), (0.70, 0.001), (0.80, 0.0), (0.88, 0.0025), (0.95, 0.0125), (1.00, 0.027), (1.05, 0.050), (1.10, 0.080), (1.20, 0.125), (1.50, 0.21), (1.80, 0.30)]
DOOR = [(0.20, 0.090), (0.25, 0.052), (0.285, 0.030), (0.32, 0.021), (0.37, 0.0165), (0.43, 0.0135), (0.50, 0.0100), (0.60, 0.0058), (0.70, 0.0025), (0.80, 0.0005), (0.88, 0.0010), (0.95, 0.0065), (1.00, 0.0145), (1.05, 0.0275), (1.10, 0.0455), (1.15, 0.0660), (1.20, 0.0850), (1.30, 0.1115), (1.40, 0.1300), (1.50, 0.1490), (1.60, 0.1690), (1.70, 0.1910), (1.80, 0.2160)]
QUARTER = [(0.20, 0.110), (0.25, 0.075), (0.285, 0.048), (0.32, 0.024), (0.37, 0.009), (0.43, 0.0055), (0.50, 0.0050), (0.60, 0.0040), (0.70, 0.0020), (0.80, 0.0008), (0.88, 0.0020), (0.95, 0.0080), (1.00, 0.0160), (1.05, 0.0285), (1.10, 0.0460), (1.15, 0.0660), (1.20, 0.0850), (1.30, 0.1115), (1.40, 0.1300), (1.50, 0.1490), (1.60, 0.1690), (1.70, 0.1910), (1.80, 0.2160)]
TAIL = [(0.20, 0.200), (0.25, 0.150), (0.285, 0.110), (0.32, 0.066), (0.355, 0.028), (0.385, 0.008), (0.42, 0.0005), (0.46, 0.0005), (0.50, 0.0015), (0.515, 0.009), (0.53, 0.0335), (0.545, 0.0360), (0.62, 0.0328), (0.80, 0.0290), (0.88, 0.0295), (1.00, 0.033), (1.80, 0.050)]
SECTIONS = [(0.0, NOSE), (0.42, NOSE), (float(at(0.22)), CHEEK), (float(at(0.62)), WING), (float(at(0.95)), WING), (float(at(1.32)), DOOR), (float(at(2.20)), DOOR), (float(at(3.00)), DOOR), (float(at(3.75)), QUARTER), (float(at(4.02)), QUARTER), (END - 0.55, TAIL), (END, TAIL)]
_LEVELS = np.arange(0.20, 1.801, 0.0125)
_WALLS = Curve(_LEVELS, np.stack([Curve(points)(_LEVELS) for _, points in SECTIONS], axis=-1))
_BLEND = Curve([t for t, _ in SECTIONS], np.eye(len(SECTIONS)), flat=True)


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    return (_WALLS(z) * _BLEND(t)).sum(-1)


def glass(x, z):
    """The side's half-width (away from the ends)."""
    t = at(x)
    return on_plan(t)[0][..., 1] - inset(t, z)


# --- The face of the grille and the lamps, over the front bumper ------------------------------------

BROW = Line([(0.050, 0.0), (0.051, 0.15), (0.055, 0.30), (0.066, 0.43), (0.090, 0.535), (0.130, 0.620), (0.182, 0.690), (0.245, 0.742), (0.320, 0.796), (0.40, 0.858), (0.50, 0.925), (0.70, 1.045), (0.95, 1.19)], closed=False)
FOOT = 0.640
LEAN = Curve([(0.0, 0.165), (0.40, 0.175), (0.60, 0.215), (0.80, 0.27), (1.00, 0.30), (1.40, 0.30)], flat=True)  # back by height
BUMPER_TOP = 0.40  # how steeply the bumper's top falls ahead of it


def face(x, a, z):
    """How far outside the face a point is, and where along `BROW`."""
    off, t = BROW.outside(x, a)
    u = z - FOOT
    lean = LEAN(t)
    out = off + lean * u - (1 / BUMPER_TOP - lean) * 0.004 * np.logaddexp(0, -u / 0.004)
    slope = np.sqrt(1 + np.where(u > 0, lean, 1 / BUMPER_TOP) ** 2)
    return out / slope - 0.30 * smooth((t - 1.02) / 0.4), t  # (it ends behind the lamps)


# --- The heights --------------------------------------------------------------------------------

BONNET = Curve([(0.02, 0.780), (0.05, 0.845), (0.075, 0.888), (0.10, 0.920), (0.13, 0.947), (0.17, 0.972), (0.25, 1.004), (0.345, 1.033), (0.49, 1.069), (0.635, 1.098), (0.78, 1.120), (0.90, 1.133), (1.00, 1.139), (1.20, 1.140), (1.40, 1.130)])
CROWN = Curve([(0.0, 0.010), (0.30, 0.030), (0.60, 0.034), (0.90, 0.030), (1.10, 0.025), (1.40, 0.02)], flat=True)
BROWS = Curve([(-0.40, 0.024), (-0.20, 0.004), (0.0, 0.0), (0.20, 0.004), (0.40, 0.024), (0.55, 0.066), (0.66, 0.118), (0.74, 0.178), (0.80, 0.24), (0.90, 0.36)])  # how far back its front runs, by how far out
# The bonnet's raised middle: where its edge runs (x, a), how high it stands there.
RIDGE = Curve([(0.10, 0.400), (0.17, 0.411), (0.30, 0.430), (0.50, 0.456), (0.70, 0.480), (0.82, 0.494), (1.00, 0.51)])
RAISED = Curve([(0.12, 0.0), (0.20, 0.0008), (0.35, 0.0045), (0.55, 0.0090), (0.75, 0.0125), (0.90, 0.0130)], flat=True)
COWL = Curve([(0.0, 0.902), (0.20, 0.914), (0.42, 0.952), (0.58, 0.998), (0.68, 1.040), (0.73, 1.075), (0.90, 1.20)])  # where it ends before the scuttle, by how far out

ROOF = Curve([(0.80, 0.958), (0.90, 1.053), (0.98, 1.1285), (1.10, 1.242), (1.25, 1.383), (1.37, 1.494), (1.43, 1.545), (1.485, 1.581), (1.55, 1.610), (1.65, 1.643), (1.77, 1.674), (1.92, 1.702), (2.08, 1.722), (2.38, 1.740), (2.82, 1.746), (3.155, 1.740), (3.55, 1.720), (3.87, 1.695), (4.00, 1.682), (4.20, 1.660)])
BOW = Curve([(0.80, 0.31), (1.15, 0.29), (1.50, 0.205), (1.80, 0.10), (2.10, 0.02), (2.40, 0.0), (4.20, 0.0)], flat=True)  # (the windscreen in plan)
ARCH = Curve([(0.90, 0.0), (1.30, 0.010), (1.60, 0.030), (2.00, 0.040), (3.00, 0.042), (4.00, 0.042)], flat=True)
# The roof's unpainted sides stand higher than its middle: their inner edge (x, a).
GUTTER = [(1.575, 0.618), (1.620, 0.583), (1.680, 0.562), (1.800, 0.545), (2.10, 0.530), (2.60, 0.521), (3.20, 0.514), (3.75, 0.508), (3.96, 0.506)]
RAIL = (0.010, 0.006)  # how high, how wide the slope


def lead(x, a):
    return x - BROWS(np.abs(a)) * (1 - smooth((x - 0.10) / 0.95))


def top(x, a):
    return BONNET(lead(x, a)) - CROWN(x) * a * a


def ridge(x, a):
    """How far the bonnet falls beside its raised middle."""
    u = np.abs(a) - RIDGE(x)
    beside = fall(u, RAISED(x), 0.036) * (1 - 0.75 * smooth((u - 0.02) / 0.22))
    ends = COWL(np.abs(a)) - 0.36  # (gone at the scuttle's black)
    return beside * (x > 0.10) * (1 - smooth((x - ends) / 0.36))


def roof(x, a):
    return ROOF(x - BOW(x) * a * a) - ARCH(x) * a * a


# --- The back -----------------------------------------------------------------------------------

# (Like the sides it leans out upwards, a little, to 0.8 m.)
BACK = Curve([(0.40, 4.214), (0.52, 4.2095), (0.65, 4.2115), (0.79, 4.2148), (0.88, 4.2095), (0.95, 4.195), (1.034, 4.174), (1.11, 4.149), (1.19, 4.1225), (1.30, 4.101), (1.45, 4.074), (1.62, 4.043), (1.70, 4.028), (1.80, 4.01)])
SHELF = 0.522  # the rear bumper's top
REAR_TOP = 0.10  # how steeply it falls behind


def back(a, z):
    a = np.abs(a)
    h = np.maximum(z, SHELF)
    out = 0.004 * np.logaddexp(0, (SHELF - z) / 0.004) / REAR_TOP
    return BACK(h) - 0.085 * a * a - 0.060 * a**4 + out


# --- What stands out of it ------------------------------------------------------------------------

AXLES = (0.804, 3.379)
HUB = 0.3537
CLAD_TOP = Curve([(0.10, 0.930), (0.30, 0.9475), (0.60, 0.9535), (1.268, 0.968), (2.20, 0.990), (3.04, 1.0135), (3.60, 1.021), (4.20, 1.024)])  # the cladding's upper edge along the sides
GATE_LINE, GATE_HALF = 0.886, 0.668  # on the tailgate: its height, how far out that reaches
# The doors' outline from the side (both, without the parting between), from the windscreen's pillar
# down the front, along the foot, up the rear and back along the roof; smooth but for nothing.
DOORS = [(1.284, 1.222), (1.270, 1.120), (1.268, 1.000), (1.268, 0.860), (1.270, 0.735), (1.288, 0.650), (1.328, 0.560), (1.366, 0.475), (1.384, 0.444), (1.420, 0.4255), (1.480, 0.4235), (1.80, 0.4235), (2.20, 0.4235), (2.60, 0.4235), (2.672, 0.4260), (2.712, 0.4470), (2.760, 0.500), (2.815, 0.588), (2.872, 0.690), (2.930, 0.785), (2.985, 0.868), (3.018, 0.945), (3.032, 1.030), (3.036, 1.160), (3.036, 1.300), (3.036, 1.440), (3.034, 1.550), (3.018, 1.600), (2.980, 1.632), (2.920, 1.6445), (2.70, 1.649), (2.367, 1.643), (2.10, 1.627), (1.90, 1.603), (1.75, 1.572), (1.636, 1.539), (1.543, 1.498), (1.456, 1.436), (1.374, 1.360), (1.314, 1.291)]
RISER = 0.0045  # how wide the dark gap before the cladding is, its face rising
CLAD_OUT = 0.0070
LIP_IN, LIP_EDGE = 0.440, 0.530  # the arches' lips: whole at this radius, gone at this one
LIP_OUT = 0.034


_FIELD = None  # `_from_doors` on a grid (it is asked for often)
_ORIGIN, _CELL, _COUNT = np.array([0.90, 0.20]), 0.005, (510, 330)


def _from_doors(q):
    from surface import curve  # (needs Blender's Python)

    a = np.array(curve(DOORS, 0.02, True, 6))
    b = np.roll(a, -1, axis=0)
    way = b - a
    out = np.empty(len(q))
    for k in range(0, len(q), 4000):
        p = q[k : k + 4000]
        d = p[:, None] - a[None]
        t = np.clip((d * way).sum(-1) / (way * way).sum(-1), 0, 1)
        far = np.linalg.norm(d - t[..., None] * way, axis=2).min(axis=1)
        up = (a[None, :, 1] > p[:, None, 1]) != (b[None, :, 1] > p[:, None, 1])
        cross = p[:, None, 0] < a[None, :, 0] + d[..., 1] / np.where(way[:, 1] == 0, 1, way[:, 1]) * way[None, :, 0]
        out[k : k + 4000] = far * np.where((up & cross).sum(1) % 2, -1, 1)
    return out


def from_doors(x, z):
    """How far outside the doors' outline a point is, seen from the side (inside: negative)."""
    global _FIELD
    if _FIELD is None:
        i, j = np.meshgrid(*(np.arange(n) for n in _COUNT), indexing="ij")
        _FIELD = _from_doors(_ORIGIN + _CELL * np.stack([i.ravel(), j.ravel()], axis=1)).reshape(_COUNT)
    q = np.clip((np.stack([x, z], axis=-1) - _ORIGIN) / _CELL, 0, np.array(_COUNT) - 1.001)
    i, j = np.floor(q).astype(int).T
    s, t = (q - np.floor(q)).T
    f = _FIELD
    return (f[i, j] * (1 - t) + f[i, j + 1] * t) * (1 - s) + (f[i + 1, j] * (1 - t) + f[i + 1, j + 1] * t) * s


def cladding(x, a, z):
    """How far inside the cladding a point of the lower body is (outside: negative)."""
    a = np.abs(a)
    side = np.minimum(from_doors(x, z), CLAD_TOP(x) - z)
    # (Beside the tailgate's paint its shut line lies between.)
    side = np.where(x > 3.95, np.minimum(side, np.maximum(a - GATE_HALF, GATE_LINE - z)), side)
    return np.where((x > 3.95) & (a < GATE_HALF), GATE_LINE - z, side)


def lip(x, z):
    """How far the arches' lips stand out, 0 to 1."""
    out = np.zeros(np.shape(x))
    for axle in AXLES:
        dz = np.maximum(z - HUB, 0)
        r = np.hypot(x - axle, dz)
        t = np.clip((LIP_EDGE - r) / (LIP_EDGE - LIP_IN), 0, 1)
        out = np.maximum(out, 1 - (1 - t) ** 3.4)
    return out * (0.30 + 0.70 * smooth(from_doors(x, z) / 0.15))  # (they flow into the doors)


SILL = (0.4215, 0.401)  # the doors' foot; under this the sill stands out whole
POD = (0.268, 0.624, 0.050, 0.010)  # the front bumper's ends: how far back, how high, their corner, the edge's width
POD_OUT = 0.014
# Between them, over the bright panel, the bumper lies back: (how far out along the plan, its foot, how
# high it begins to run into the face, where it has; the edges' width), how deep.
DEEP = (0.402, 0.484, 0.624, 0.642, 0.012)
DEEP_BY = 0.040
# The rear bumper's ends stand out too: from this x on.
BLOCK = (4.045, 0.012)
BLOCK_OUT = 0.013
# The bright bar across the front, standing out of all: how far across, its foot and its top, how wide
# its edges, above and below, are.
BAR = (0.412, 0.303, 0.484, 0.012, 0.022)
BAR_OUT = 0.020
NUB = ((0.372, 0.925), (0.398, 0.690), 0.690, 0.014)  # the nose's middle: its side (a, z) at the top and the foot, its lower end, the slope's width
NUB_OUT = 0.013


def pod(t, z):
    """How far inside the front bumper's raised part a place is (along the plan, height)."""
    u, v = float(at(POD[0])) - t, POD[1] - z
    r = POD[2]
    return np.where((u < r) & (v < r), r - np.hypot(np.minimum(u - r, 0), np.minimum(v - r, 0)), np.minimum(u, v))


def nub(a, z):
    """How far inside the nose's raised middle."""
    (a1, z1), (a0, z0), foot, _ = NUB
    side = a0 + (a1 - a0) * (z - z0) / (z1 - z0) - np.abs(a)
    return np.minimum(side, z - foot)


def proud(points, normals):
    """The cladding, the arches' lips, the sills and the front bumper's ends stand out."""
    x, a, z = points.T
    b = np.abs(a)
    _, t = outside(x, a)
    n = on_plan(t)[1] * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1)
    level = np.clip(3 * np.hypot(normals[:, 0], normals[:, 1]) - 0.5, 0, 1)
    into = cladding(x, a, z)
    whole = np.clip(into / RISER, 0, 1)
    fade = smooth((x - 0.10) / 0.18)  # (none on the nose)
    sill = 0.021 * np.clip((SILL[0] - z) / (SILL[0] - SILL[1]), 0, 1) * smooth((x - 1.15) / 0.12) * (1 - smooth((x - 2.88) / 0.12))
    out = CLAD_OUT * whole * fade
    beside = (b > 0.60) * whole * (z < 1.02)
    front = x < 0.6
    out += np.where(front, POD_OUT * np.clip(pod(t, z) / POD[3], 0, 1) * np.maximum(np.clip((t - DEEP[0]) / DEEP[4] + 1, 0, 1), z < DEEP[1]), 0)
    out += np.where(x > 3.9, BLOCK_OUT * np.clip((t - float(at(BLOCK[0]))) / BLOCK[1], 0, 1) * np.clip((SHELF + 0.003 - z) / 0.004, 0, 1), 0)
    moved = points.copy()
    moved[:, :2] += n * (out * level)[:, None]
    # (Straight sideways, so that the openings stay round.)
    moved[:, 1] += np.sign(a) * np.maximum(LIP_OUT * lip(x, z), sill) * beside * level
    deep = np.clip((DEEP[0] - t) / DEEP[4], 0, 1) * np.clip((z - DEEP[1]) / DEEP[4], 0, 1) * (1 - smooth((z - DEEP[2]) / (DEEP[3] - DEEP[2])))
    moved[:, 0] += np.where(front, DEEP_BY * deep, 0)
    bar = np.clip((BAR[0] - b) / BAR[3], 0, 1) * np.clip((BAR[2] - z) / BAR[4], 0, 1) * np.clip((z - BAR[1]) / BAR[4], 0, 1)
    moved[:, 0] -= np.where(front, BAR_OUT * bar, 0)
    moved[:, 0] -= np.where(front, NUB_OUT * np.clip(nub(a, z) / NUB[3], 0, 1) * level * (z > 0.6), 0)
    # The roof's sides, lying lower at the windscreen and the tailgate.
    rail = np.clip((b - np.interp(x, *zip(*GUTTER))) / RAIL[1], 0, 1) * smooth((x - 1.56) / 0.25) * smooth((4.02 - x) / 0.10) * (z > 1.4)
    rail *= np.where(x > 3.2, smooth((z - 1.61) / 0.03), 1)  # (not at the eaves)
    moved[:, 2] += RAIL[0] * rail * np.clip(normals[:, 2], 0, 1)
    moved[b < 1e-9, 1] = 0.0
    return moved


# --- All together -------------------------------------------------------------------------------


class Form(Shape):
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        # How wide the corner between wall and heights is rounded, along the plan.
        self.edge = Curve([(0.0, 0.020), (0.50, 0.030), (float(at(0.25)), 0.030), (float(at(0.45)), 0.055), (float(at(0.80)), 0.095), (float(at(1.20)), 0.085), (float(at(1.70)), 0.075), (float(at(2.60)), 0.078), (float(at(3.80)), 0.080), (END, 0.080)], flat=True)

    def wall(self, p):
        x, a, z = p.T
        off, t = outside(x, a)
        e = 1e-3
        steep = (inset(t, z + e) - inset(t, z - e)) / (2 * e)
        return (off + inset(t, z)) / np.sqrt(1 + np.minimum(steep**2, 9)), t

    def __call__(self, p):
        x, a, z = p.T
        a = np.abs(a)
        w, t = self.wall(p)
        ahead = x < 1.1
        if ahead.any():
            w = w.copy()
            f, s = face(x[ahead], a[ahead], z[ahead])
            w[ahead] = meet(w[ahead], f, np.interp(s, (0.0, 0.7, 0.95, 1.1, 1.5), (0.012, 0.014, 0.024, 0.040, 0.020)))
        under = (z - top(x, a)) / slope(top, x, a)
        over = np.maximum((z - roof(x, a)) / slope(roof, x, a), 0.80 - x)
        out = meet(w, join(under, over, 0.014), self.edge(t))
        rear = x > 3.4
        if rear.any():
            out = out.copy()
            x, a, z = x[rear], a[rear], z[rear]
            behind = (x - back(a, z)) / slope(back, a, z)
            out[rear] = meet(out[rear], behind, np.interp(z, (0.505, 0.530, 0.64, 1.10, 1.50, 1.62, 1.70), (0.020, 0.147, 0.150, 0.160, 0.150, 0.110, 0.070)))
        return out

    def folded(self, points, normals):
        """The sheet's points with the bonnet's edges folded in."""
        x, a, z = points.T
        out = points.copy()
        out[:, 2] -= np.where(z > 0.8, ridge(x, a), 0) * np.clip(2 * normals[:, 2], 0, 1)
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, found on the shape from outside."""
        x, z = np.broadcast_arrays(np.asarray(x, float), np.asarray(z, float))
        like, x, z = x.shape, x.ravel(), z.ravel()
        near, far = np.full(len(x), 0.95), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, half, z], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return ((near + far) / 2).reshape(like)
