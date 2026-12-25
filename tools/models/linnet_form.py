"""The Linnet's shape, said by a few smooth curves (`linnet.py` lays its sheet onto it):

- the *wall*: one upright section carried along the car's outline in plan (`PLAN`), from the nose's
  middle round the corner, along the side and round the tail: how far in from the plan it lies at
  each height (`SECTIONS`, blended along the line),
- the *top*: nose, bonnet, the shelf the cockpit is cut into, the boot,

their corner rounded by `Form.edge`. Soft all over: the few drawn edges (the line along the side, the
rear bumper's shelf, the boot lid's lip) are laid on after (`Form.folded`). Coordinates as in
`linnet.py`: x behind the nose, a across, z up; functions take arrays."""

import numpy as np

from curves import Curve, Line, Shape, fades, fall, meet, smooth
from curves import slope as _slope

# --- The wall ---------------------------------------------------------------------------------

# The body in plan, the bumpers at their fullest, the sides without the arches' lips.
PLAN = [(0.0, 0.0), (0.003, 0.10), (0.014, 0.20), (0.034, 0.30), (0.066, 0.40), (0.113, 0.50), (0.148, 0.55), (0.194, 0.60), (0.258, 0.65), (0.345, 0.702), (0.455, 0.750), (0.58, 0.788), (0.70, 0.808), (0.85, 0.816), (1.05, 0.815), (1.30, 0.811), (1.60, 0.811), (1.95, 0.813), (2.30, 0.815), (2.60, 0.819), (2.85, 0.823), (3.05, 0.824), (3.20, 0.818), (3.35, 0.804), (3.50, 0.779), (3.62, 0.750), (3.72, 0.713), (3.785, 0.672), (3.832, 0.617), (3.867, 0.55), (3.898, 0.45), (3.921, 0.33), (3.938, 0.18), (3.945, 0.0)]


LINE = Line(PLAN)
END, on_plan, outside = LINE.end, LINE.on, LINE.outside


def at(x):
    """How far along the plan the side is at `x`."""
    p = LINE.points
    half = (p[:, 1] > 0.5) & (p[:, 0] > 0.113) & (p[:, 0] < 3.89)
    return np.interp(x, p[half, 0], LINE.along[half])


# Sections: how far in from the plan, by height; each at its place along it. (No stretch stands
# upright for long: the sides are barrels, the bumpers' faces turn under.)
NOSE = [(0.15, 0.160), (0.20, 0.140), (0.23, 0.122), (0.26, 0.104), (0.30, 0.078), (0.34, 0.048), (0.38, 0.030), (0.42, 0.012), (0.46, 0.004), (0.495, 0.0), (0.55, 0.009), (0.61, 0.024), (0.68, 0.045), (0.78, 0.075), (0.90, 0.115)]
CHEEK = [(0.15, 0.175), (0.20, 0.136), (0.23, 0.106), (0.26, 0.077), (0.30, 0.047), (0.34, 0.026), (0.38, 0.016), (0.42, 0.007), (0.46, 0.002), (0.495, 0.0), (0.55, 0.011), (0.61, 0.031), (0.68, 0.068), (0.78, 0.140), (0.90, 0.250)]
BROW = [(0.15, 0.115), (0.20, 0.125), (0.23, 0.096), (0.26, 0.070), (0.30, 0.042), (0.34, 0.022), (0.38, 0.013), (0.42, 0.006), (0.46, 0.002), (0.495, 0.0), (0.55, 0.005), (0.61, 0.021), (0.68, 0.056), (0.78, 0.130), (0.90, 0.250)]
FRONT_WHEEL = [(0.15, 0.090), (0.22, 0.062), (0.29, 0.038), (0.36, 0.020), (0.43, 0.007), (0.50, 0.0), (0.56, 0.001), (0.62, 0.004), (0.67, 0.012), (0.72, 0.027), (0.77, 0.052), (0.83, 0.095), (0.92, 0.180)]
WING = [(0.15, 0.090), (0.22, 0.058), (0.29, 0.034), (0.36, 0.019), (0.43, 0.007), (0.50, 0.0), (0.56, 0.001), (0.62, 0.004), (0.67, 0.009), (0.72, 0.018), (0.77, 0.034), (0.83, 0.066), (0.92, 0.130)]
DOOR = [(0.15, 0.095), (0.22, 0.058), (0.29, 0.032), (0.36, 0.018), (0.43, 0.007), (0.50, 0.0), (0.56, 0.001), (0.62, 0.004), (0.67, 0.009), (0.72, 0.018), (0.77, 0.031), (0.83, 0.060), (0.92, 0.120)]
REAR_WHEEL = [(0.15, 0.090), (0.22, 0.062), (0.29, 0.038), (0.36, 0.020), (0.43, 0.007), (0.50, 0.0), (0.56, 0.001), (0.62, 0.004), (0.67, 0.011), (0.72, 0.024), (0.77, 0.046), (0.83, 0.085), (0.92, 0.160)]
QUARTER = [(0.15, 0.130), (0.20, 0.130), (0.24, 0.092), (0.28, 0.056), (0.33, 0.025), (0.38, 0.008), (0.43, 0.005), (0.47, 0.002), (0.505, 0.0), (0.545, 0.001), (0.59, 0.006), (0.64, 0.015), (0.70, 0.030), (0.77, 0.064), (0.83, 0.108), (0.92, 0.190)]
LAMP = [(0.15, 0.205), (0.20, 0.160), (0.24, 0.121), (0.28, 0.082), (0.33, 0.045), (0.38, 0.018), (0.43, 0.008), (0.47, 0.003), (0.505, 0.0), (0.545, 0.001), (0.59, 0.005), (0.64, 0.012), (0.70, 0.023), (0.77, 0.045), (0.83, 0.075), (0.92, 0.130)]
TAIL = [(0.15, 0.215), (0.20, 0.180), (0.24, 0.150), (0.28, 0.108), (0.33, 0.058), (0.38, 0.018), (0.43, 0.008), (0.47, 0.003), (0.505, 0.0), (0.545, 0.001), (0.59, 0.005), (0.64, 0.012), (0.70, 0.022), (0.77, 0.034), (0.83, 0.046), (0.92, 0.066)]
SECTIONS = [(0.0, NOSE), (0.30, NOSE), (float(at(0.20)), CHEEK), (float(at(0.46)), BROW), (float(at(0.82)), FRONT_WHEEL), (float(at(1.25)), WING), (float(at(1.60)), DOOR), (float(at(2.10)), DOOR), (float(at(2.55)), DOOR), (float(at(3.05)), REAR_WHEEL), (float(at(3.45)), QUARTER), (float(at(3.80)), LAMP), (END - 0.38, TAIL), (END, TAIL)]
_CURVES = [Curve(points) for _, points in SECTIONS]
_BLEND = Curve([t for t, _ in SECTIONS], np.eye(len(SECTIONS)), flat=True)


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    of = np.stack([curve(z) for curve in _CURVES], axis=-1)
    return (of * _BLEND(t)).sum(-1)


def beside_x(x, z):
    """The wall's half-width at `x` along the side and `z`."""
    t = at(x)
    return on_plan(t)[0][..., 1] - inset(np.ravel(t), np.ravel(z)).reshape(np.shape(x))


# --- The top ----------------------------------------------------------------------------------

# Along the middle: the nose, the bonnet (without its raised middle), the shelf of the cockpit, the
# boot. How much lower it is outwards.
TOP = Curve([(-0.06, 0.40), (-0.02, 0.475), (0.0, 0.507), (0.02, 0.535), (0.045, 0.562), (0.08, 0.590), (0.13, 0.620), (0.20, 0.655), (0.30, 0.697), (0.40, 0.730), (0.50, 0.756), (0.60, 0.777), (0.70, 0.796), (0.80, 0.813), (0.90, 0.827), (1.00, 0.838), (1.10, 0.847), (1.22, 0.853), (1.35, 0.848), (1.50, 0.832), (1.70, 0.818), (2.00, 0.814), (2.30, 0.817), (2.60, 0.829), (2.80, 0.842), (3.00, 0.860), (3.18, 0.872), (3.35, 0.868), (3.55, 0.853), (3.75, 0.832), (3.85, 0.820), (4.00, 0.800)])
CROWN = Curve([(0.0, 0.04), (0.20, 0.045), (0.40, 0.055), (0.60, 0.075), (0.80, 0.092), (1.00, 0.095), (1.20, 0.085), (1.40, 0.045), (1.60, 0.012), (2.30, 0.010), (2.70, 0.018), (3.00, 0.055), (3.25, 0.090), (3.50, 0.105), (3.80, 0.110)], flat=True)
# The nose's front edge in plan (across, how far back).
BROWS = Curve([(-0.30, 0.030), (-0.20, 0.013), (-0.10, 0.003), (0.0, 0.0), (0.10, 0.003), (0.20, 0.013), (0.30, 0.030), (0.40, 0.052), (0.50, 0.080), (0.60, 0.115), (0.70, 0.165), (0.80, 0.23)])
# The faint raised middle of the bonnet: its middle, half its size, its height.
BULGE = (1.14, 0.56, 0.30, 0.013)


def lead(x, a):
    """How far a place on the bonnet is behind the nose's front edge."""
    return x - BROWS(np.abs(a)) * (1 - smooth((x - 0.15) / 0.85))


def bulge(x, a):
    x0, long, wide, high = BULGE
    r = np.sqrt(((x - x0) / long) ** 2 + (a / wide) ** 2)
    return high * (1 - smooth((r - 0.40) / 0.60))


def top(x, a):
    return TOP(lead(x, a)) - CROWN(x) * a * a + bulge(x, a)


# --- The folds --------------------------------------------------------------------------------

# Along the side: the fine line between the wheels, on with the bumpers' seams.
LINE_UP = 0.496
# The rear bumper's shelf: where the body stands back over it, from here up to there; how far.
SHELF = (0.503, 0.546)
SHELF_IN = Curve([(float(at(3.36)), 0.0), (float(at(3.46)), 0.006), (float(at(3.60)), 0.020), (float(at(3.72)), 0.036), (float(at(3.80)), 0.050), (float(at(3.85)), 0.060), (END - 0.40, 0.070), (END - 0.20, 0.079), (END, 0.081)], flat=True)


def shelf(t, z):
    u = np.clip((z - SHELF[0]) / (SHELF[1] - SHELF[0]), 0, 1)
    return SHELF_IN(t) * (0.25 * u + 0.75 * u * u * (3 - 2 * u))


# The front bumper stands out a little under its seam; the hollow in the nose the lamp lies in (its
# middle across and up, half its size, how deep, how wide the slope round it).
BUMPER = 0.493
LEDGE = 0.005
HOLLOW = (0.472, 0.574, 0.146, 0.027, 0.009, 0.034)


def folds(x, a, z):
    """The drawn edges, as more inset (`Form.folded`)."""
    u = LINE_UP - z
    side = fades(x, (1.09, 1.13, 2.77, 2.81)) * (a > 0.6)
    out = fall(u, 0.0060, 0.004) * (1 - smooth((u - 0.02) / 0.20)) * side
    front = (1 - smooth((x - 0.34) / 0.12)) * (x < 0.6)
    out += LEDGE * smooth((z - BUMPER + 0.004) / 0.008) * (1 - smooth((z - BUMPER - 0.006) / 0.055)) * front
    a0, z0, long, high, deep, wide = HOLLOW
    off = np.hypot(np.maximum(np.abs(a - a0) - long + high, 0), z - z0) - high
    return out + deep * (1 - smooth(off / wide)) * (x < 0.45)


# --- All together -----------------------------------------------------------------------------


class Form(Shape):
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        self.edge = Curve([(0.0, 0.030), (0.35, 0.034), (float(at(0.16)), 0.060), (float(at(0.30)), 0.100), (float(at(0.60)), 0.130), (float(at(0.90)), 0.130), (float(at(1.40)), 0.105), (float(at(2.00)), 0.090), (float(at(2.60)), 0.095), (float(at(3.10)), 0.125), (float(at(3.50)), 0.125), (float(at(3.72)), 0.090), (END - 0.62, 0.060), (END - 0.40, 0.050), (END, 0.045)], flat=True)

    def wall(self, p):
        x, a, z = p.T
        off, t = outside(x, a)
        e = 1e-3
        steep = (inset(t, z + e) - inset(t, z - e)) / (2 * e)
        return (off + inset(t, z) + shelf(t, z)) / np.sqrt(1 + np.minimum(steep**2, 9)), t

    def __call__(self, p):
        x, a, z = p.T
        w, t = self.wall(p)
        return meet(w, (z - top(x, a)) / _slope(top, x, np.abs(a)), self.edge(t))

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
