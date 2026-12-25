"""The Merrow's shape, said by a few smooth curves (`merrow.py` lays its sheet onto it):

- the *wall*: one upright section carried along the car's outline in plan (`PLAN`), from the nose's
  middle round the corner, along the side and round the tail: how far in from the plan it lies at
  each height (`SECTIONS`, blended along the line), the rear bumper standing out under its line,
- the *top*: a table of heights (`TOP`, by station and across): the bonnet with its dome between the
  wings' crowns, the shelf the cockpit is cut into, the haunches and the deck,
- the *hoop*: the bar behind the seats with the sails running out from it over the deck, the rear
  window's niche taken out of it,

their corners rounded where they meet, their valleys filled where they part. The wing's edge over the
side vent and the sill's shelf are folds laid on after (`Form.folded`). Coordinates as in
`merrow.py`: x behind the nose, a across, z up; functions take arrays."""

import numpy as np

from curves import Curve, Line, Shape, fades, join, meet, smooth  # noqa: F401
from curves import slope as _slope

# --- The wall ---------------------------------------------------------------------------------

# The body in plan at its fullest, the bumpers' lips included.
PLAN = [(0.0, 0.0), (0.004, 0.10), (0.014, 0.20), (0.031, 0.30), (0.060, 0.42), (0.099, 0.53), (0.150, 0.638), (0.217, 0.729), (0.297, 0.797), (0.395, 0.853), (0.50, 0.889), (0.61, 0.911), (0.75, 0.924), (0.93, 0.928), (1.20, 0.920), (1.50, 0.903), (1.80, 0.887), (2.05, 0.880), (2.30, 0.891), (2.60, 0.920), (2.85, 0.945), (3.10, 0.958), (3.32, 0.960), (3.52, 0.950), (3.72, 0.925), (3.90, 0.884), (4.05, 0.832), (4.18, 0.768), (4.28, 0.695), (4.345, 0.620), (4.390, 0.530), (4.418, 0.42), (4.436, 0.28), (4.447, 0.14), (4.450, 0.0)]


LINE = Line(PLAN)
END, on_plan, outside = LINE.end, LINE.on, LINE.outside


def at(x):
    """How far along the plan the side is at `x`."""
    p = LINE.points
    half = (p[:, 1] > 0.5) & (p[:, 0] > 0.09) & (p[:, 0] < 4.39)
    return np.interp(x, p[half, 0], LINE.along[half])


# Sections: how far in from the plan, by height; each at its place along it. At the nose the body's
# tip and under it, behind the mouth's hollow, the spoiler's lip; along the doors the side turns in
# downwards to the sill, whose shelf and face are folded on (`folds`).
NOSE = [(0.08, 0.115), (0.105, 0.060), (0.125, 0.027), (0.147, 0.007), (0.168, 0.000), (0.189, 0.004), (0.208, 0.022), (0.228, 0.042), (0.25, 0.050), (0.29, 0.047), (0.33, 0.038), (0.37, 0.026), (0.41, 0.013), (0.445, 0.004), (0.475, 0.0), (0.51, 0.004), (0.56, 0.018), (0.66, 0.060), (0.80, 0.13), (1.0, 0.24)]
CHEEK = [(0.08, 0.105), (0.105, 0.052), (0.13, 0.021), (0.152, 0.006), (0.176, 0.000), (0.200, 0.002), (0.222, 0.012), (0.245, 0.026), (0.27, 0.032), (0.30, 0.030), (0.34, 0.023), (0.38, 0.015), (0.42, 0.007), (0.46, 0.002), (0.50, 0.0), (0.54, 0.003), (0.60, 0.018), (0.68, 0.050), (0.80, 0.12), (1.0, 0.25)]
BROW = [(0.08, 0.090), (0.105, 0.044), (0.13, 0.019), (0.155, 0.007), (0.185, 0.001), (0.218, 0.001), (0.245, 0.006), (0.265, 0.013), (0.285, 0.016), (0.32, 0.013), (0.36, 0.009), (0.40, 0.005), (0.45, 0.001), (0.50, 0.0), (0.55, 0.002), (0.60, 0.007), (0.66, 0.018), (0.74, 0.042), (0.84, 0.095), (1.0, 0.21)]
FRONT_WHEEL = [(0.10, 0.075), (0.15, 0.040), (0.20, 0.028), (0.26, 0.022), (0.32, 0.017), (0.38, 0.011), (0.44, 0.005), (0.50, 0.001), (0.55, 0.0), (0.60, 0.001), (0.66, 0.004), (0.72, 0.010), (0.80, 0.028), (0.90, 0.066), (1.0, 0.12)]
WING = [(0.10, 0.075), (0.15, 0.050), (0.20, 0.040), (0.26, 0.033), (0.32, 0.026), (0.38, 0.018), (0.44, 0.010), (0.50, 0.004), (0.56, 0.000), (0.61, 0.0), (0.66, 0.004), (0.72, 0.013), (0.80, 0.036), (0.90, 0.082), (1.0, 0.145)]
DOOR = [(0.10, 0.085), (0.15, 0.064), (0.20, 0.054), (0.26, 0.046), (0.32, 0.037), (0.38, 0.027), (0.44, 0.017), (0.50, 0.008), (0.56, 0.002), (0.61, 0.0), (0.66, 0.003), (0.72, 0.012), (0.80, 0.036), (0.90, 0.085), (1.0, 0.15)]
REAR_WHEEL = [(0.10, 0.080), (0.15, 0.050), (0.20, 0.037), (0.26, 0.029), (0.32, 0.022), (0.38, 0.014), (0.44, 0.007), (0.50, 0.002), (0.56, 0.0), (0.61, 0.001), (0.66, 0.004), (0.72, 0.012), (0.80, 0.040), (0.90, 0.092), (1.0, 0.16)]
QUARTER = [(0.10, 0.28), (0.15, 0.200), (0.18, 0.152), (0.21, 0.108), (0.235, 0.079), (0.26, 0.055), (0.29, 0.034), (0.32, 0.020), (0.35, 0.012), (0.40, 0.003), (0.44, 0.0), (0.50, 0.001), (0.56, 0.004), (0.61, 0.010), (0.66, 0.021), (0.72, 0.040), (0.80, 0.076), (0.90, 0.132), (1.0, 0.20)]
CORNER = [(0.10, 0.42), (0.15, 0.330), (0.18, 0.260), (0.21, 0.190), (0.235, 0.140), (0.26, 0.100), (0.285, 0.070), (0.31, 0.049), (0.34, 0.032), (0.37, 0.021), (0.41, 0.011), (0.45, 0.002), (0.48, 0.0), (0.54, 0.001), (0.60, 0.005), (0.66, 0.015), (0.72, 0.033), (0.80, 0.068), (0.90, 0.12), (1.0, 0.18)]
TAIL = [(0.10, 0.80), (0.15, 0.62), (0.18, 0.500), (0.21, 0.375), (0.235, 0.275), (0.26, 0.185), (0.28, 0.133), (0.30, 0.099), (0.33, 0.074), (0.37, 0.050), (0.41, 0.030), (0.45, 0.012), (0.485, 0.001), (0.51, 0.0), (0.54, 0.0), (0.60, 0.002), (0.66, 0.006), (0.72, 0.012), (0.80, 0.022), (0.90, 0.04), (1.0, 0.06)]
SECTIONS = [(0.0, NOSE), (0.36, NOSE), (float(at(0.20)), CHEEK), (float(at(0.48)), BROW), (float(at(0.875)), FRONT_WHEEL), (float(at(1.40)), WING), (float(at(1.95)), DOOR), (float(at(2.65)), DOOR), (float(at(3.31)), REAR_WHEEL), (float(at(3.80)), QUARTER), (float(at(4.20)), CORNER), (END - 0.42, TAIL), (END, TAIL)]
_LEVELS = np.arange(0.07, 1.001, 0.01)
_WALLS = Curve(_LEVELS, np.stack([Curve(points)(_LEVELS) for _, points in SECTIONS], axis=-1))
_BLEND = Curve([t for t, _ in SECTIONS], np.eye(len(SECTIONS)), flat=True)

# The rear bumper's upper edge (height), and how far the body stands back over it.
SHELF = Curve([(float(at(3.70)), 0.434), (float(at(3.90)), 0.450), (float(at(4.10)), 0.472), (float(at(4.25)), 0.490), (END - 0.52, 0.502), (END - 0.30, 0.511), (END, 0.514)], flat=True)
SHELF_IN = Curve([(float(at(3.62)), 0.0), (float(at(3.72)), 0.006), (float(at(3.90)), 0.017), (float(at(4.05)), 0.029), (float(at(4.18)), 0.044), (float(at(4.28)), 0.060), (END - 0.52, 0.076), (END - 0.30, 0.085), (END, 0.086)], flat=True)
SHELF_HIGH = 0.034


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    u = np.clip((z - SHELF(t)) / SHELF_HIGH, 0, 1)
    return (_WALLS(z) * _BLEND(t)).sum(-1) + SHELF_IN(t) * (0.45 * u + 0.55 * u * u)


# --- The top ----------------------------------------------------------------------------------

ACROSS = (0.0, 0.17, 0.34, 0.50, 0.64, 0.76, 0.90, 1.05)
TOP = [
    (-0.05, (0.405, 0.405, 0.405, 0.404, 0.402, 0.398, 0.385, 0.36)),
    (0.00, (0.468, 0.468, 0.468, 0.467, 0.465, 0.460, 0.447, 0.42)),
    (0.05, (0.522, 0.522, 0.522, 0.522, 0.520, 0.515, 0.502, 0.48)),
    (0.10, (0.565, 0.565, 0.565, 0.565, 0.563, 0.558, 0.545, 0.52)),
    (0.17, (0.609, 0.609, 0.609, 0.609, 0.608, 0.603, 0.589, 0.56)),
    (0.25, (0.647, 0.647, 0.648, 0.649, 0.648, 0.644, 0.630, 0.60)),
    (0.35, (0.686, 0.686, 0.688, 0.691, 0.693, 0.690, 0.671, 0.64)),
    (0.50, (0.730, 0.730, 0.732, 0.736, 0.741, 0.739, 0.716, 0.68)),
    (0.70, (0.772, 0.770, 0.765, 0.764, 0.778, 0.782, 0.757, 0.712)),
    (0.90, (0.803, 0.799, 0.788, 0.780, 0.796, 0.803, 0.783, 0.737)),
    (1.10, (0.826, 0.820, 0.800, 0.786, 0.802, 0.811, 0.797, 0.751)),
    (1.30, (0.843, 0.836, 0.809, 0.787, 0.802, 0.813, 0.799, 0.755)),
    (1.50, (0.853, 0.846, 0.815, 0.787, 0.799, 0.808, 0.795, 0.752)),
    (1.65, (0.855, 0.848, 0.818, 0.789, 0.794, 0.801, 0.787, 0.745)),
    (1.80, (0.847, 0.841, 0.817, 0.792, 0.789, 0.791, 0.777, 0.735)),
    (2.00, (0.812, 0.809, 0.801, 0.791, 0.783, 0.779, 0.764, 0.72)),
    (2.20, (0.780, 0.780, 0.779, 0.777, 0.774, 0.772, 0.757, 0.715)),
    (2.50, (0.786, 0.786, 0.786, 0.785, 0.784, 0.783, 0.768, 0.725)),
    (2.80, (0.815, 0.815, 0.815, 0.815, 0.815, 0.814, 0.799, 0.75)),
    (3.00, (0.834, 0.834, 0.834, 0.834, 0.834, 0.832, 0.817, 0.77)),
    (3.30, (0.852, 0.852, 0.852, 0.852, 0.851, 0.848, 0.831, 0.785)),
    (3.60, (0.862, 0.862, 0.861, 0.859, 0.856, 0.850, 0.828, 0.78)),
    (3.90, (0.866, 0.866, 0.864, 0.858, 0.850, 0.838, 0.807, 0.756)),
    (4.10, (0.852, 0.851, 0.847, 0.838, 0.826, 0.810, 0.773, 0.716)),
    (4.25, (0.826, 0.825, 0.820, 0.810, 0.795, 0.775, 0.735, 0.676)),
    (4.45, (0.767, 0.766, 0.762, 0.752, 0.735, 0.713, 0.67, 0.61)),
]
_TOP = Curve([x for x, _ in TOP], np.array([row for _, row in TOP]))
_KNOTS = np.concatenate([-np.array(ACROSS[:0:-1]), ACROSS])
_FOLD = np.concatenate([np.eye(len(ACROSS))[:0:-1], np.eye(len(ACROSS))])
_HERE = Curve(_KNOTS, _FOLD)
# How much further back the nose's top lies outwards.
BROWS = Curve([(-0.34, 0.001), (-0.17, 0.0), (0.0, 0.0), (0.17, 0.0), (0.34, 0.001), (0.45, 0.012), (0.53, 0.036), (0.62, 0.078), (0.72, 0.145), (0.80, 0.225), (0.90, 0.35), (1.05, 0.55)])


def top(x, a):
    a = np.abs(a)
    lead = x - BROWS(a) * (1 - smooth((x - 0.05) / 1.05))
    return (_TOP(lead) * _HERE(a)).sum(-1)


# --- The hoop ---------------------------------------------------------------------------------

# Its top along the middle (the sails run out behind it), how much lower outwards; its sides by
# height; its front along the middle by height and how far its ends reach forward.
BAR = Curve([(2.95, 1.050), (3.05, 1.082), (3.12, 1.094), (3.18, 1.093), (3.23, 1.079), (3.29, 1.058), (3.36, 1.030), (3.44, 0.994), (3.52, 0.955), (3.60, 0.913), (3.70, 0.856)])
SIDES = Curve([(0.66, 0.60), (0.72, 0.675), (0.76, 0.722), (0.80, 0.758), (0.84, 0.766), (0.88, 0.742), (0.93, 0.710), (0.98, 0.679), (1.03, 0.648), (1.10, 0.604)])
FRONT = Curve([(0.75, 2.955), (0.84, 3.000), (0.92, 3.042), (1.00, 3.080), (1.10, 3.122)])
# The niche of the rear window: its glass by height, how far out the sails' insides are.
NICHE = Curve([(0.80, 3.300), (0.86, 3.285), (0.95, 3.262), (1.03, 3.241), (1.10, 3.222)])
CHEEKS = Curve([(3.20, 0.590), (3.35, 0.590), (3.48, 0.597), (3.58, 0.625), (3.70, 0.69)])


def bar(x, a):
    a = np.abs(a)
    return BAR(x) - 0.05 * a * a - 0.09 * a**4


# --- The folds --------------------------------------------------------------------------------

# The wing's rear edge over the side vent, seen from the side, from the door's upper corner down to
# the sill: (x, z), how deep the body falls behind it, how far back it runs out.
VENT = [(2.075, 0.708), (2.000, 0.685), (1.930, 0.659), (1.868, 0.628), (1.812, 0.590), (1.765, 0.544), (1.733, 0.495), (1.718, 0.445), (1.718, 0.395), (1.728, 0.350), (1.744, 0.306), (1.765, 0.265)]
VENT_DEEP = (0.0, 0.022, 0.050, 0.077, 0.097, 0.108, 0.122, 0.126, 0.124, 0.119, 0.113, 0.108)
VENT_RUN = (0.05, 0.11, 0.17, 0.22, 0.255, 0.275, 0.285, 0.285, 0.28, 0.275, 0.27, 0.27)
VENT_WALL = 0.010  # the wall under the edge stands within this
_V = Curve(np.linspace(0, 1, len(VENT)), np.column_stack([VENT, VENT_DEEP, VENT_RUN]))(np.linspace(0, 1, 240))
EDGE = _V[:, :2]


def behind_edge(x, z):
    """How far a place on the side is behind the wing's edge (ahead of it: negative), and where
    along the edge is nearest (an index into `_V`)."""
    q = np.stack([x, z], axis=-1)
    a, way = EDGE[:-1], np.diff(EDGE, axis=0)
    d = q[:, None] - a[None]
    t = np.clip((d * way).sum(-1) / (way * way).sum(-1), 0, 1)
    off = d - t[..., None] * way
    far = np.linalg.norm(off, axis=2)
    k = far.argmin(axis=1)
    i = np.arange(len(q))
    side = way[k, 0] * d[i, k, 1] - way[k, 1] * d[i, k, 0]
    return far[i, k] * np.sign(side), k + t[i, k]


def off_edge(s, u):
    """The point `u` behind the edge at the share `s` of its length."""
    i = np.clip(np.atleast_1d(s) * (len(EDGE) - 1), 0, len(EDGE) - 1)
    j = np.arange(len(EDGE))
    way = np.gradient(EDGE, axis=0)
    way /= np.linalg.norm(way, axis=1)[:, None]
    p = np.stack([np.interp(i, j, EDGE[:, k]) for k in (0, 1)], axis=-1)
    n = np.stack([np.interp(i, j, -way[:, 1]), np.interp(i, j, way[:, 0])], axis=-1)
    return p + n * np.atleast_1d(u)[:, None]


# The sill: its line under the doors, how far its shelf stands out from the body there, and its face.
SILL = 0.312
SILL_OUT = Curve([(0.085, -0.030), (0.10, -0.010), (0.115, 0.012), (0.13, 0.022), (0.16, 0.027), (0.20, 0.029), (0.24, 0.028), (0.262, 0.024), (0.285, 0.015), (0.302, 0.006), (0.32, 0.0)], flat=True)
SILL_IN = (1.10, 1.24, 3.00, 3.10)


def folds(x, a, z):
    """The drawn edges, as more inset (`Form.folded`)."""
    out = np.zeros(len(x))
    side = (x > 0.95) & (x < 3.2) & (a > 0.6)
    if side.any():
        s, h = x[side], z[side]
        out[side] -= SILL_OUT(h) * np.where(h < SILL, 1, 0) * smooth((s - 1.0) / 0.12) * (1 - smooth((s - 3.06) / 0.12))
        u, k = behind_edge(s, h)
        deep, run = (np.interp(k, np.arange(len(_V)), _V[:, c]) for c in (2, 3))
        fall_ = np.clip(u / VENT_WALL, 0, 1) * np.clip(1 - np.maximum(u - VENT_WALL, 0) / run, 0, 1) ** 1.9
        above = np.clip((h - SILL + 0.004) / 0.004, 0, 1)
        out[side] += np.where((u > 0) & (k > 0) & (h < 0.75), deep * fall_, 0) * above
    return out


# --- All together -----------------------------------------------------------------------------


class Form(Shape):
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        # How wide the corner between wall and top is rounded, along the plan.
        self.edge = Curve([(0.0, 0.050), (0.30, 0.055), (float(at(0.12)), 0.070), (float(at(0.25)), 0.110), (float(at(0.45)), 0.200), (float(at(0.65)), 0.290), (float(at(0.90)), 0.290), (float(at(1.40)), 0.300), (float(at(1.90)), 0.240), (float(at(2.40)), 0.220), (float(at(2.80)), 0.250), (float(at(3.20)), 0.275), (float(at(3.60)), 0.310), (float(at(3.95)), 0.300), (float(at(4.20)), 0.220), (END - 0.52, 0.150), (END - 0.30, 0.125), (END, 0.120)], flat=True)

    def wall(self, p):
        x, a, z = p.T
        off, t = outside(x, a)
        e = 1e-3
        steep = (inset(t, z + e) - inset(t, z - e)) / (2 * e)
        return (off + inset(t, z)) / np.sqrt(1 + np.minimum(steep**2, 9)), t

    def body(self, p):
        x, a, z = p.T
        w, t = self.wall(p)
        return meet(w, (z - top(x, a)) / _slope(top, x, np.abs(a)), self.edge(t))

    def hoop(self, p):
        x, a, z = p.T
        a = np.abs(a)
        side = (a - SIDES(z)) * 0.86
        over = (z - bar(x, a)) / _slope(bar, x, a)
        front = (FRONT(z) - 0.075 * smooth((a - 0.45) / 0.35) - 0.05 * a**3 - x) * 0.90
        out = meet(side, over, np.interp(x, (3.13, 3.30), (0.095, 0.045)))
        out = meet(out, front, 0.035)
        niche = np.minimum(x - NICHE(z), CHEEKS(x) + 0.05 * (z - 0.95) - a)
        return np.maximum(meet(out, niche, 0.045), 0.60 - z)

    def __call__(self, p):
        x = p[:, 0]
        out = self.body(p)
        near = (x > 2.7) & (x < 3.95)
        if near.any():
            out = out.copy()
            out[near] = join(out[near], self.hoop(p[near]), np.interp(x[near], (2.9, 3.05, 3.2, 3.5, 3.7), (0.020, 0.025, 0.035, 0.060, 0.100)))
        return out

    def folded(self, points, normals):
        """The sheet's points with the drawn edges folded in."""
        x, a, z = points.T
        _, t = outside(x, a)
        n = on_plan(t)[1]
        level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
        out = points.copy()
        out[:, :2] -= n * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1) * (folds(x, np.abs(a), z) * level)[:, None]
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, found on the shape from outside."""
        x, z = np.broadcast_arrays(np.asarray(x, float), np.asarray(z, float))
        like, x, z = x.shape, x.ravel(), z.ravel()
        near, far = np.full(len(x), 1.02), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, half, z], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return ((near + far) / 2).reshape(like)

    def ray(self, pivot, degrees, a):
        """Where rays in planes along the car, from `pivot` (x, z) at `degrees`, leave the shape."""
        c, s = np.cos(np.radians(degrees)), np.sin(np.radians(degrees))
        a = np.asarray(a, float)
        where = lambda r: np.stack([pivot[0] + r * c, a, pivot[1] + r * s], axis=1)  # noqa: E731
        near, far = np.full(len(a), 0.02), np.full(len(a), 0.62)
        steps = np.linspace(0.62, 0.02, 121)
        out = np.stack([self(where(np.full(len(a), r))) for r in steps])
        for i in range(len(a)):
            k = np.flatnonzero(out[:, i] <= 0)
            k = max(k[0], 1) if len(k) else 1
            far[i], near[i] = steps[k - 1], steps[k]
        for _ in range(22):
            half = (near + far) / 2
            inside = self(where(half)) <= 0
            near, far = np.where(inside, half, near), np.where(inside, far, half)
        return where((near + far) / 2)

    def height(self, x, a):
        """The shape's height at places `x`, `a` (from above)."""
        x, a = (np.asarray(v, float) for v in np.broadcast_arrays(x, a))
        near, far = np.full(len(x), 1.3), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, a, half], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return (near + far) / 2
