"""The Vireo's shape, said by a few smooth curves (`vireo.py` lays its sheet onto it) with the
tools of `curves.py`:

- the *wall*: one upright section carried along the bumpers' and the sides' outline in plan
  (`PLAN`), from the nose's middle round the corner, along the side and round the tail: how far in
  from the plan it lies at each height (`SECTIONS`, blended along the line),
- the *face* over the front bumper: the panel of the lamps, leaning back from its foot (`BROW`) into
  the bonnet, under it the bumper's top as a shelf,
- the *top*: the bonnet, and beside the cabin the doors' and haunches' shoulder,
- the *cabin*: its rounded sides, the roof with the windscreen,
- the *back*: the tail panel with the lamps and, leaning forward over it, the hatch's glass; under it
  the rear bumper's top as a shelf,

their corners rounded where they meet, their valleys filled where they part. The drawn edges are
folds laid on after (`Form.folded`). Coordinates as in `vireo.py`: x behind the nose, a across, z
up; functions take arrays."""

import numpy as np

from curves import Curve, Line, fades, fall, join, meet, slope, smooth


# --- The wall ---------------------------------------------------------------------------------

PLAN = Line([(0.0, 0.0), (0.002, 0.10), (0.009, 0.205), (0.021, 0.308), (0.041, 0.41), (0.071, 0.513), (0.112, 0.60), (0.150, 0.66), (0.194, 0.71), (0.245, 0.75), (0.320, 0.784), (0.410, 0.810), (0.52, 0.829), (0.66, 0.838), (0.85, 0.841), (1.10, 0.840), (1.40, 0.839), (1.80, 0.840), (2.20, 0.841), (2.60, 0.842), (3.00, 0.844), (3.30, 0.846), (3.50, 0.845), (3.63, 0.840), (3.74, 0.827), (3.83, 0.804), (3.90, 0.770), (3.950, 0.725), (3.985, 0.675), (4.013, 0.61), (4.035, 0.513), (4.050, 0.41), (4.061, 0.29), (4.068, 0.15), (4.070, 0.0)])
END = PLAN.end


def at(x):
    """How far along the plan the side is at `x`."""
    p = PLAN.points
    half = (p[:, 1] > 0.5) & (p[:, 0] > 0.08) & (p[:, 0] < 4.03)
    return np.interp(x, p[half, 0], PLAN.along[half])


on_plan, outside = PLAN.on, PLAN.outside

# How far in from the plan, by height. (Wide stretches lean: an upright one mirrors the horizon
# somewhere, and shows every unevenness there.)
NOSE = [(0.15, 0.110), (0.19, 0.066), (0.215, 0.040), (0.24, 0.024), (0.27, 0.018), (0.31, 0.017), (0.36, 0.014), (0.42, 0.007), (0.47, 0.002), (0.51, 0.0), (0.55, 0.001), (0.62, 0.006), (0.75, 0.020), (0.92, 0.05)]
CHEEK = [(0.15, 0.080), (0.19, 0.058), (0.215, 0.044), (0.24, 0.033), (0.27, 0.026), (0.31, 0.020), (0.36, 0.014), (0.42, 0.007), (0.47, 0.002), (0.51, 0.0), (0.55, 0.001), (0.62, 0.005), (0.75, 0.025), (0.92, 0.09)]
SIDE = [(0.15, 0.072), (0.20, 0.054), (0.25, 0.038), (0.30, 0.025), (0.36, 0.013), (0.42, 0.005), (0.48, 0.001), (0.54, 0.0), (0.60, 0.002), (0.66, 0.006), (0.72, 0.012), (0.77, 0.019), (0.82, 0.030), (0.92, 0.062)]
QUARTER = [(0.15, 0.120), (0.20, 0.090), (0.25, 0.062), (0.30, 0.038), (0.36, 0.017), (0.42, 0.006), (0.48, 0.001), (0.54, 0.0), (0.60, 0.002), (0.66, 0.006), (0.72, 0.013), (0.77, 0.022), (0.82, 0.035), (0.92, 0.075)]
CORNER = [(0.15, 0.170), (0.20, 0.135), (0.25, 0.098), (0.30, 0.060), (0.34, 0.034), (0.39, 0.014), (0.45, 0.004), (0.50, 0.000), (0.55, 0.001), (0.60, 0.004), (0.66, 0.010), (0.72, 0.018), (0.80, 0.036), (0.92, 0.080)]
TAIL = [(0.15, 0.210), (0.20, 0.170), (0.25, 0.128), (0.30, 0.080), (0.34, 0.042), (0.39, 0.017), (0.45, 0.005), (0.50, 0.001), (0.55, 0.000), (0.60, 0.002), (0.70, 0.006), (0.80, 0.010), (0.92, 0.02)]
SECTIONS = [(0.0, NOSE), (0.40, NOSE), (float(at(0.20)), CHEEK), (float(at(0.50)), SIDE), (float(at(0.90)), SIDE), (float(at(2.00)), SIDE), (float(at(3.10)), SIDE), (float(at(3.55)), QUARTER), (float(at(3.88)), CORNER), (END - 0.45, TAIL), (END, TAIL)]
_LEVELS = np.arange(0.12, 0.961, 0.02)
_WALLS = Curve(_LEVELS, np.stack([Curve(points)(_LEVELS) for _, points in SECTIONS], axis=-1))
_BLEND = Curve([t for t, _ in SECTIONS], np.eye(len(SECTIONS)), flat=True)
# Round the rear corner the body stands back over the bumper: how far.
SHELF = 0.604
STEP = Curve([(float(at(3.44)), 0.0), (float(at(3.55)), 0.004), (float(at(3.64)), 0.010), (float(at(3.74)), 0.020), (float(at(3.84)), 0.034), (float(at(3.93)), 0.047), (END - 0.62, 0.052), (END, 0.052)], flat=True)


def ledge(z):
    """The rear bumper's top round the corner: 0 under it, 1 over it, sharper above."""
    u = np.clip((z - SHELF + 0.044) / 0.044, 0, 1)
    return 0.35 * u + 0.65 * u * u


def lean(z):
    """How much further the panel over it leans in, up to the lamps' middle: nearer upright its
    shading breaks up at the horizon."""
    return 0.12 * np.tanh(np.maximum(z - SHELF, 0) / 0.10)


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    return (_WALLS(z) * _BLEND(t)).sum(-1) + STEP(t) * (ledge(z) + lean(z))


# --- The face of the lamps, over the front bumper ---------------------------------------------

BROW = Line([(0.054, 0.0), (0.056, 0.10), (0.062, 0.21), (0.073, 0.32), (0.094, 0.43), (0.127, 0.53), (0.170, 0.61), (0.228, 0.68), (0.300, 0.735), (0.390, 0.779), (0.500, 0.822), (0.630, 0.872), (0.80, 0.930), (1.10, 1.03)], closed=False)
FOOT = 0.540  # its foot's height
LEAN = Curve([(0.0, 0.86), (0.30, 0.90), (0.50, 0.92), (0.70, 0.84), (0.82, 0.70), (0.94, 0.52), (1.10, 0.38), (1.30, 0.30)], flat=True)  # (along `BROW`: back by height)
BUMPER_TOP = 0.60  # how steeply the bumper's top falls ahead of it


def face(x, a, z):
    """How far outside the lamps' face a point is (times the face's slope)."""
    off, t = BROW.outside(x, a)
    u = z - FOOT
    lean = LEAN(t)
    out = off + lean * u - (1 / BUMPER_TOP - lean) * 0.006 * np.logaddexp(0, -u / 0.006)
    slope = np.sqrt(1 + np.where(u > 0, lean, 1 / BUMPER_TOP) ** 2)
    return out / slope, t


# --- The top ----------------------------------------------------------------------------------

# Along the middle: the bonnet, then beside the cabin the shoulder.
TOP = Curve([(0.0, 0.470), (0.05, 0.545), (0.08, 0.582), (0.11, 0.613), (0.15, 0.647), (0.20, 0.680), (0.30, 0.730), (0.40, 0.767), (0.50, 0.794), (0.60, 0.815), (0.70, 0.833), (0.80, 0.849), (0.90, 0.863), (1.00, 0.876), (1.08, 0.884), (1.16, 0.884), (1.25, 0.870), (1.40, 0.850), (1.60, 0.846), (2.00, 0.852), (2.60, 0.872), (3.00, 0.892), (3.30, 0.906), (3.50, 0.904), (3.70, 0.892), (4.10, 0.86)])
CROWN = Curve([(0.0, 0.080), (0.20, 0.120), (0.40, 0.118), (0.60, 0.108), (0.80, 0.096), (1.00, 0.078), (1.15, 0.060), (1.30, 0.034), (1.50, 0.012), (1.80, 0.004), (3.00, 0.004), (4.10, 0.004)], flat=True)
BROWS = Curve([(-0.40, 0.012), (-0.20, 0.004), (0.0, 0.0), (0.20, 0.004), (0.40, 0.012), (0.60, 0.022), (0.80, 0.03)])
# The bonnet's raised middle: where its edge runs (x, a), how high it stands there.
RIDGE = Curve([(0.15, 0.305), (0.30, 0.338), (0.50, 0.392), (0.70, 0.440), (0.90, 0.480), (1.12, 0.518), (1.30, 0.54)])
RAISED = Curve([(0.10, 0.0), (0.20, 0.001), (0.32, 0.005), (0.50, 0.011), (0.75, 0.016), (0.95, 0.017), (1.04, 0.014), (1.10, 0.006), (1.15, 0.0), (1.40, 0.0)], flat=True)


def lead(x, a):
    return x - BROWS(np.abs(a)) * (1 - smooth((x - 0.20) / 0.80))


def top(x, a):
    return TOP(lead(x, a)) - CROWN(x) * a * a


def ridge(x, a):
    """How far the bonnet falls beside its raised middle, folded along `RIDGE`."""
    u = np.abs(a) - RIDGE(x)
    return fall(u, RAISED(x), 0.030) * (1 - 0.8 * smooth((u - 0.02) / 0.18)) * (x > 0.1) * (x < 1.3)


# --- The cabin --------------------------------------------------------------------------------

ROOF = Curve([(0.95, 0.770), (1.05, 0.825), (1.15, 0.878), (1.25, 0.931), (1.35, 0.984), (1.45, 1.037), (1.55, 1.089), (1.65, 1.141), (1.75, 1.191), (1.85, 1.238), (1.93, 1.271), (2.00, 1.292), (2.10, 1.311), (2.20, 1.324), (2.30, 1.334), (2.45, 1.342), (2.60, 1.345), (2.75, 1.344), (2.90, 1.338), (3.10, 1.325), (3.30, 1.307), (3.50, 1.287), (3.70, 1.264), (3.90, 1.24)])
BOW = Curve([(1.00, 0.330), (1.25, 0.325), (1.50, 0.290), (1.75, 0.240), (1.95, 0.170), (2.10, 0.080), (2.30, 0.0), (3.00, 0.0)], flat=True)  # (the windscreen in plan)
ARCH = Curve([(1.00, 0.0), (1.30, 0.020), (1.60, 0.050), (1.90, 0.080), (2.20, 0.105), (2.60, 0.115), (3.20, 0.115), (3.70, 0.115)], flat=True)
SIDES = Curve([(0.80, 0.785), (0.85, 0.774), (0.90, 0.761), (0.95, 0.743), (1.00, 0.720), (1.05, 0.694), (1.10, 0.665), (1.15, 0.634), (1.20, 0.600), (1.25, 0.562), (1.30, 0.518), (1.36, 0.455)])  # half the cabin's width at its widest, by height
NARROW = Curve([(1.10, 0.055), (1.30, 0.032), (1.60, 0.014), (2.00, 0.003), (2.40, 0.0), (2.70, 0.0), (3.00, 0.007), (3.20, 0.019), (3.40, 0.036), (3.60, 0.055), (3.80, 0.072), (4.00, 0.086)])


def roof(x, a):
    a = np.abs(a)
    return ROOF(x - BOW(x) * a * a) - ARCH(x) * a * a - 0.20 * smooth((x - 1.4) / 0.6) * a**4


def glass(x, z):
    """The cabin's half-width."""
    return SIDES(z) - NARROW(x) * (1 - 0.75 * smooth((z - 0.80) / 0.50))


# The back along the middle (height, x), and how it falls away outwards, by height.
BACK = Curve([(0.50, 3.996), (0.62, 3.999), (0.70, 3.999), (0.77, 3.997), (0.83, 3.990), (0.875, 3.974), (0.915, 3.950), (0.96, 3.917), (1.02, 3.869), (1.10, 3.800), (1.18, 3.727), (1.26, 3.650), (1.34, 3.57)])
BACK_2 = Curve([(0.55, 0.115), (0.75, 0.118), (0.90, 0.145), (1.00, 0.150), (1.15, 0.140), (1.30, 0.10)], flat=True)
BACK_4 = Curve([(0.55, 0.220), (0.75, 0.240), (0.90, 0.440), (1.00, 0.500), (1.15, 0.460), (1.30, 0.32)], flat=True)
REAR_TOP = 0.55  # how steeply the rear bumper's top falls behind it


def back(a, z):
    a = np.abs(a)
    h = np.maximum(z, SHELF)
    out = 0.005 * np.logaddexp(0, (SHELF - z) / 0.005) / REAR_TOP
    return BACK(h) - BACK_2(h) * a * a - BACK_4(h) * a**4 + out


# --- The folds --------------------------------------------------------------------------------

# Along the side: under this line the body turns in (from the front bumper's end over the doors to the
# rear wheel).
WAIST = Curve([(0.30, 0.372), (0.60, 0.378), (1.20, 0.386), (2.00, 0.392), (3.00, 0.402), (3.60, 0.406)])


def folds(x, a, z):
    """The drawn edges, as more inset (`Form.folded`)."""
    u = WAIST(x) - z
    return fall(u, 0.0085 * fades(x, (0.30, 0.50, 3.00, 3.10)), 0.012) * (1 - 0.5 * smooth(u / 0.15)) * (a > 0.6)


# --- All together -----------------------------------------------------------------------------


class Form:
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        # How wide the corner between wall and top is rounded, along the plan.
        self.edge = Curve([(0.0, 0.030), (0.60, 0.050), (float(at(0.30)), 0.110), (float(at(0.60)), 0.170), (float(at(0.90)), 0.180), (float(at(1.30)), 0.130), (float(at(1.80)), 0.100), (float(at(2.70)), 0.110), (float(at(3.20)), 0.150), (float(at(3.60)), 0.180), (END, 0.180)], flat=True)

    def wall(self, p):
        x, a, z = p.T
        off, t = outside(x, a)
        e = 1e-3
        steep = (inset(t, z + e) - inset(t, z - e)) / (2 * e)
        return (off + inset(t, z)) / np.sqrt(1 + np.minimum(steep**2, 9)), t

    def body(self, p):
        x, a, z = p.T
        w, t = self.wall(p)
        ahead = x < 1.1
        if ahead.any():
            w = w.copy()
            f, s = face(x[ahead], a[ahead], z[ahead])
            w[ahead] = meet(w[ahead], f, np.interp(s, (0.0, 0.7, 1.0, 1.2, 1.5), (0.014, 0.016, 0.034, 0.060, 0.020)))
        return meet(w, (z - top(x, a)) / slope(top, x, np.abs(a)), self.edge(t))

    def cabin(self, p):
        x, a, z = p.T
        a = np.abs(a)
        side = (a - glass(x, z)) / slope(glass, x, z)
        over = (z - roof(x, a)) / slope(roof, x, a)
        up = meet(side, over, np.interp(x, (1.2, 1.6, 2.0, 3.0, 3.6), (0.020, 0.030, 0.045, 0.045, 0.045)))
        return np.maximum(np.maximum(up, 1.0 - x), 0.70 - z)  # (its front end and its foot are inside the body)

    def __call__(self, p):
        x, a, z = p.T
        fill = np.interp(x, (1.0, 1.2, 1.5, 2.6, 3.1, 3.5), (0.012, 0.016, 0.030, 0.035, 0.070, 0.16))
        out = join(self.body(p), self.cabin(p), fill)
        rear = x > 3.0
        if rear.any():
            out = out.copy()
            x, a, z = x[rear], np.abs(a[rear]), z[rear]
            behind = (x - back(a, z)) / slope(back, a, z)
            out[rear] = meet(out[rear], behind, np.interp(z, (0.56, 0.62, 0.70, 0.90, 1.05, 1.20), (0.018, 0.045, 0.080, 0.080, 0.045, 0.022)))
        return out

    def onto(self, p, times=8):
        """Points moved to the surface, straight along its slope."""
        p = p.copy()
        e, go = 2e-4, np.arange(len(p))
        for _ in range(times):
            q = p[go]
            v = self(q)
            g = np.stack([(self(q + d) - self(q - d)) / (2 * e) for d in np.eye(3) * e], axis=1)
            step = (v / np.maximum((g * g).sum(1), 0.2))[:, None] * g
            size = np.linalg.norm(step, axis=1)
            p[go] = q - step * np.minimum(1, 0.04 / np.maximum(size, 1e-9))[:, None]
            go = go[size > 1e-6]  # (each until it has arrived)
            if not len(go):
                break
        return p

    def folded(self, points, normals):
        """The sheet's points with the drawn edges folded in."""
        x, a, z = points.T
        _, t = outside(x, a)
        n = on_plan(t)[1]
        level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
        out = points.copy()
        out[:, :2] -= n * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1) * (folds(x, np.abs(a), z) * level)[:, None]
        out[:, 2] -= ridge(x, a) * np.clip(2 * normals[:, 2], 0, 1)
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, found on the shape from outside."""
        x, z = np.broadcast_arrays(np.asarray(x, float), np.asarray(z, float))
        like, x, z = x.shape, x.ravel(), z.ravel()
        near, far = np.full(len(x), 0.90), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, half, z], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return ((near + far) / 2).reshape(like)
