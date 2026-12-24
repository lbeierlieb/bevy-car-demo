"""The Aldine's shape, said by a few smooth curves (`aldine.py` lays its sheet onto it) with
the tools of `curves.py`:

- the *wall*: one upright section carried along the bumpers' and the sides' outline in plan (`PLAN`):
  how far in from the plan it lies at each height (`SECTIONS`, blended along the line); behind it
  steps back over the bumper to the tail panel, which runs out again under the boot's lip,
- the *face* over the front bumper: the panel of grille and lamps, leaning back from its foot (`BROW`,
  which climbs towards the corners) into the bonnet, under it the bumper's top as a shelf,
- the *top*: the bonnet, beside the cabin the doors' shoulder, behind it the boot,
- the *cabin*: its rounded sides under one line from the windscreen over the roof to the rear glass,

their corners rounded where they meet, their valleys filled where they part. The drawn edges (the
crease along the side, the bonnet's two folds, the rear bumper's edge) are folds laid on after
(`Form.folded`). Coordinates as in `aldine.py`: x behind the nose, a across, z up; functions take
arrays."""

import numpy as np

from curves import Curve, Line, Shape, fades, fall, join, meet, slope, smooth

# --- The wall ---------------------------------------------------------------------------------

PLAN = Line([(0.0, 0.0), (0.002, 0.13), (0.008, 0.26), (0.021, 0.385), (0.046, 0.495), (0.092, 0.60), (0.156, 0.695), (0.218, 0.752), (0.305, 0.801), (0.42, 0.846), (0.55, 0.882), (0.70, 0.902), (0.90, 0.910), (1.10, 0.9105), (1.35, 0.908), (1.65, 0.906), (2.00, 0.9055), (2.40, 0.906), (2.80, 0.907), (3.15, 0.910), (3.50, 0.9135), (3.72, 0.914), (3.95, 0.899), (4.15, 0.879), (4.33, 0.849), (4.47, 0.812), (4.575, 0.765), (4.650, 0.705), (4.700, 0.635), (4.735, 0.55), (4.759, 0.44), (4.778, 0.31), (4.788, 0.16), (4.792, 0.0)])
END = PLAN.end


def at(x):
    """How far along the plan the side is at `x`."""
    p = PLAN.points
    half = (p[:, 1] > 0.55) & (p[:, 0] > 0.06) & (p[:, 0] < 4.74)
    return np.interp(x, p[half, 0], PLAN.along[half])


on_plan, outside = PLAN.on, PLAN.outside

# How far in from the plan, by height. (Under the crease the doors lean out upwards all the way, over
# it in: the change from ground to sky falls on the crease.)
NOSE = [(0.17, 0.125), (0.21, 0.085), (0.25, 0.052), (0.28, 0.033), (0.32, 0.020), (0.38, 0.009), (0.44, 0.003), (0.475, 0.003), (0.51, 0.010), (0.545, 0.024), (0.58, 0.036), (0.64, 0.050), (0.75, 0.070), (1.10, 0.13)]
CHEEK = [(0.17, 0.095), (0.21, 0.066), (0.25, 0.044), (0.30, 0.025), (0.36, 0.013), (0.43, 0.004), (0.49, 0.000), (0.54, 0.002), (0.58, 0.007), (0.62, 0.015), (0.66, 0.026), (0.72, 0.046), (0.80, 0.080), (1.10, 0.24)]
BROWS_END = [(0.17, 0.085), (0.21, 0.060), (0.25, 0.041), (0.30, 0.024), (0.38, 0.011), (0.46, 0.004), (0.54, 0.000), (0.60, 0.001), (0.65, 0.008), (0.70, 0.021), (0.76, 0.048), (0.82, 0.092), (0.88, 0.150), (1.10, 0.38)]
FRONT_WHEEL = [(0.17, 0.080), (0.21, 0.058), (0.25, 0.040), (0.30, 0.024), (0.38, 0.011), (0.46, 0.004), (0.55, 0.000), (0.64, 0.000), (0.70, 0.004), (0.75, 0.013), (0.80, 0.033), (0.85, 0.069), (0.90, 0.118), (1.10, 0.36)]
WING = [(0.17, 0.076), (0.21, 0.056), (0.25, 0.041), (0.30, 0.029), (0.38, 0.020), (0.46, 0.014), (0.55, 0.0085), (0.64, 0.004), (0.71, 0.001), (0.76, 0.001), (0.80, 0.011), (0.85, 0.036), (0.90, 0.073), (0.95, 0.120), (1.10, 0.29)]
DOOR = [(0.17, 0.082), (0.21, 0.062), (0.25, 0.048), (0.30, 0.0365), (0.38, 0.0265), (0.46, 0.0186), (0.55, 0.0118), (0.64, 0.0066), (0.72, 0.0026), (0.78, 0.0004), (0.812, 0.0012), (0.84, 0.0075), (0.87, 0.0185), (0.91, 0.040), (0.95, 0.070), (1.00, 0.115), (1.10, 0.23)]
MIDDLE = [(0.17, 0.082), (0.21, 0.062), (0.25, 0.048), (0.30, 0.0365), (0.38, 0.0265), (0.46, 0.0186), (0.55, 0.0118), (0.64, 0.0066), (0.72, 0.0032), (0.80, 0.0004), (0.838, 0.0010), (0.87, 0.0085), (0.90, 0.0205), (0.94, 0.044), (0.98, 0.076), (1.02, 0.115), (1.10, 0.215)]
REAR_DOOR = [(0.17, 0.082), (0.21, 0.062), (0.25, 0.048), (0.30, 0.0365), (0.38, 0.0265), (0.46, 0.0186), (0.55, 0.0120), (0.64, 0.0076), (0.72, 0.0045), (0.80, 0.0022), (0.86, 0.0024), (0.90, 0.0110), (0.94, 0.029), (0.98, 0.056), (1.02, 0.092), (1.10, 0.19)]
QUARTER = [(0.17, 0.095), (0.21, 0.068), (0.25, 0.046), (0.30, 0.0260), (0.38, 0.0115), (0.46, 0.0055), (0.55, 0.0018), (0.64, 0.0008), (0.72, 0.0042), (0.80, 0.0096), (0.88, 0.0185), (0.92, 0.0275), (0.96, 0.039), (1.00, 0.070), (1.04, 0.107), (1.10, 0.175)]
BEHIND = [(0.17, 0.135), (0.21, 0.098), (0.25, 0.066), (0.30, 0.0360), (0.36, 0.0170), (0.42, 0.0080), (0.48, 0.0005), (0.56, 0.0035), (0.64, 0.0088), (0.72, 0.0148), (0.80, 0.0232), (0.88, 0.0345), (0.93, 0.0505), (0.97, 0.0735), (1.01, 0.103), (1.10, 0.18)]
CORNER = [(0.17, 0.165), (0.21, 0.125), (0.25, 0.086), (0.30, 0.0440), (0.36, 0.0190), (0.42, 0.0065), (0.48, 0.0010), (0.56, 0.002), (0.64, 0.0065), (0.70, 0.0120), (0.76, 0.0205), (0.82, 0.0300), (0.88, 0.0400), (0.94, 0.048), (0.98, 0.053), (1.03, 0.065), (1.10, 0.087)]
TAIL = [(0.17, 0.190), (0.21, 0.145), (0.25, 0.103), (0.30, 0.056), (0.36, 0.0270), (0.41, 0.0110), (0.46, 0.0010), (0.50, 0.001), (0.58, 0.0060), (0.65, 0.0115), (0.70, 0.0170), (0.735, 0.0255), (0.765, 0.0420), (0.795, 0.0640), (0.84, 0.0760), (0.89, 0.0790), (0.935, 0.0750), (0.97, 0.0640), (1.01, 0.0560), (1.06, 0.0540), (1.10, 0.0550)]
SECTIONS = [(0.0, NOSE), (0.33, NOSE), (float(at(0.20)), CHEEK), (float(at(0.50)), BROWS_END), (float(at(0.95)), FRONT_WHEEL), (float(at(1.40)), WING), (float(at(2.00)), DOOR), (float(at(2.45)), MIDDLE), (float(at(3.20)), REAR_DOOR), (float(at(3.75)), QUARTER), (float(at(4.28)), BEHIND), (float(at(4.58)), CORNER), (END - 0.52, TAIL), (END, TAIL)]
_LEVELS = np.arange(0.16, 1.121, 0.0125)
_WALLS = Curve(_LEVELS, np.stack([Curve(points)(_LEVELS) for _, points in SECTIONS], axis=-1))
_BLEND = Curve([t for t, _ in SECTIONS], np.eye(len(SECTIONS)), flat=True)


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    return (_WALLS(z) * _BLEND(t)).sum(-1)


# --- The face of the grille and the lamps, over the front bumper --------------------------------

BROW = Line([(0.062, 0.0), (0.063, 0.12), (0.069, 0.25), (0.086, 0.38), (0.128, 0.50), (0.184, 0.60), (0.252, 0.70), (0.345, 0.782), (0.460, 0.835), (0.56, 0.882), (0.68, 0.945), (0.85, 1.04), (1.10, 1.18)], closed=False)
FOOT = Curve([(0.0, 0.562), (0.20, 0.572), (0.39, 0.595), (0.52, 0.614), (0.64, 0.630), (0.76, 0.646), (0.88, 0.663), (1.01, 0.682), (1.20, 0.705), (1.60, 0.74)], flat=True)  # its foot's height, along `BROW`
LEAN = Curve([(0.0, 0.33), (0.25, 0.36), (0.39, 0.46), (0.52, 0.60), (0.64, 0.74), (0.76, 0.92), (0.88, 1.12), (1.01, 1.20), (1.60, 1.20)], flat=True)  # back by height
BUMPER_TOP = 0.42  # how steeply the bumper's top falls ahead of it


def face(x, a, z):
    """How far outside the face a point is (times its slope), and where along `BROW`."""
    off, t = BROW.outside(x, a)
    u = z - FOOT(t)
    lean = LEAN(t)
    out = off + lean * u - (1 / BUMPER_TOP - lean) * 0.005 * np.logaddexp(0, -u / 0.005)
    slope = np.sqrt(1 + np.where(u > 0, lean, 1 / BUMPER_TOP) ** 2)
    return out / slope - 0.30 * smooth((t - 1.0) / 0.4), t  # (it ends with the lamps: the wings stand outside it)


# --- The top ----------------------------------------------------------------------------------

# Along the middle: the bonnet, then beside the cabin the shoulder, then the boot.
TOP = Curve([(0.0, 0.600), (0.05, 0.666), (0.10, 0.722), (0.15, 0.765), (0.20, 0.796), (0.25, 0.820), (0.30, 0.840), (0.40, 0.870), (0.50, 0.894), (0.60, 0.915), (0.70, 0.934), (0.80, 0.952), (0.90, 0.969), (1.00, 0.984), (1.08, 0.995), (1.15, 1.001), (1.23, 0.992), (1.32, 0.974), (1.45, 0.962), (1.65, 0.962), (2.00, 0.975), (2.50, 1.000), (3.00, 1.030), (3.40, 1.062), (3.70, 1.088), (3.95, 1.106), (4.15, 1.114), (4.30, 1.112), (4.45, 1.104), (4.60, 1.093), (4.72, 1.081), (4.90, 1.06)])
CROWN = Curve([(0.0, 0.0), (0.15, 0.005), (0.30, 0.026), (0.60, 0.040), (1.00, 0.046), (1.20, 0.050), (1.40, 0.022), (1.70, 0.008), (2.50, 0.006), (3.00, 0.022), (3.40, 0.045), (3.90, 0.062), (4.30, 0.064), (4.60, 0.050), (4.80, 0.045)], flat=True)
# How far back the bonnet's front runs, by how far out.
BROWS = Curve([(-0.40, 0.050), (-0.20, 0.007), (0.0, 0.0), (0.20, 0.007), (0.40, 0.050), (0.50, 0.090), (0.60, 0.138), (0.70, 0.205), (0.80, 0.285), (0.90, 0.37)])
# The bonnet's raised middle: where its edge runs (x, a), how high it stands there.
RIDGE = Curve([(0.05, 0.340), (0.15, 0.378), (0.30, 0.418), (0.45, 0.453), (0.60, 0.486), (0.80, 0.526), (1.00, 0.562), (1.19, 0.592), (1.40, 0.62)])
RAISED = Curve([(0.05, 0.0), (0.12, 0.0008), (0.22, 0.0025), (0.35, 0.0062), (0.48, 0.0098), (0.63, 0.0120), (0.78, 0.0106), (0.92, 0.0065), (1.04, 0.0022), (1.14, 0.0), (1.40, 0.0)], flat=True)


def lead(x, a):
    return x - BROWS(np.abs(a)) * (1 - smooth((x - 0.10) / 1.00))


def top(x, a):
    return TOP(np.where(x < 1.2, lead(x, a), x)) - CROWN(x) * a * a


def ridge(x, a):
    """How far the bonnet falls beside its raised middle, folded along `RIDGE`."""
    u = np.abs(a) - RIDGE(x)
    return fall(u, RAISED(x), 0.040) * (x > 0.05) * (x < 1.4)


# --- The cabin --------------------------------------------------------------------------------

ROOF = Curve([(1.00, 0.850), (1.10, 0.906), (1.20, 0.961), (1.30, 1.016), (1.45, 1.098), (1.60, 1.177), (1.75, 1.251), (1.90, 1.319), (2.03, 1.374), (2.12, 1.403), (2.22, 1.429), (2.35, 1.455), (2.50, 1.474), (2.65, 1.483), (2.80, 1.485), (2.95, 1.481), (3.10, 1.473), (3.25, 1.460), (3.40, 1.441), (3.50, 1.424), (3.60, 1.402), (3.70, 1.371), (3.80, 1.333), (3.90, 1.291), (4.00, 1.247), (4.15, 1.177), (4.28, 1.114), (4.40, 1.055), (4.60, 0.955), (4.80, 0.85)])
BOW = Curve([(1.00, 0.24), (1.30, 0.28), (1.60, 0.30), (1.85, 0.28), (2.05, 0.18), (2.25, 0.05), (2.45, 0.0), (3.10, 0.0), (3.35, -0.05), (3.55, -0.16), (3.80, -0.25), (4.10, -0.31), (4.35, -0.34), (4.80, -0.34)], flat=True)  # (the glasses in plan)
ARCH = Curve([(1.00, 0.0), (1.50, 0.010), (1.90, 0.030), (2.20, 0.060), (2.60, 0.072), (3.20, 0.072), (3.55, 0.070), (4.00, 0.060), (4.30, 0.050)], flat=True)
SIDES = Curve([(0.85, 0.862), (0.90, 0.842), (0.95, 0.819), (1.00, 0.795), (1.05, 0.7710), (1.10, 0.7490), (1.15, 0.7280), (1.20, 0.7065), (1.25, 0.6840), (1.30, 0.6600), (1.35, 0.6340), (1.40, 0.6050), (1.45, 0.573), (1.50, 0.535)])  # half the cabin's width at its widest, by height
NARROW = Curve([(1.20, 0.055), (1.40, 0.034), (1.60, 0.016), (1.80, 0.007), (2.10, 0.002), (2.50, 0.0), (3.00, 0.0), (3.30, 0.003), (3.55, 0.009), (3.75, 0.020), (3.95, 0.042), (4.15, 0.074), (4.40, 0.122), (4.80, 0.20)])


def roof(x, a):
    a = np.abs(a)
    return ROOF(x - BOW(x) * a * a) - ARCH(x) * a * a - 0.20 * smooth((x - 1.5) / 0.7) * a**4


def glass(x, z):
    """The cabin's half-width."""
    return SIDES(z) - NARROW(x) * (1 - 0.55 * smooth((z - 0.95) / 0.45))


# --- The folds --------------------------------------------------------------------------------

# The crease rising along the side, from over the front wheel to the tail lamps' upper edge: under it
# the body turns in.
CREASE = Curve([(0.90, 0.735), (1.10, 0.750), (1.44, 0.774), (1.80, 0.7995), (2.25, 0.830), (2.70, 0.857), (3.10, 0.879), (3.60, 0.9035), (4.00, 0.919), (4.30, 0.9285), (4.57, 0.935), (4.80, 0.937)])
CREASE_DEEP = Curve([(0.95, 0.0), (1.05, 0.0006), (1.30, 0.0070), (1.60, 0.0130), (3.45, 0.0130), (3.80, 0.0070), (4.15, 0.0045), (4.32, 0.0025), (4.46, 0.0), (4.80, 0.0)], flat=True)
# The rear bumper's edge low down, along the plan.
SKIRT = 0.462
SKIRT_DEEP = Curve([(float(at(4.06)), 0.0), (float(at(4.20)), 0.002), (float(at(4.33)), 0.010), (float(at(4.55)), 0.018), (END, 0.018)], flat=True)


def folds(x, a, z, t):
    """The drawn edges, as more inset (`Form.folded`)."""
    u = CREASE(x) - z
    v = SKIRT - z
    sill = 0.011 * smooth((0.324 - z) / 0.016) * fades(x, (1.38, 1.50, 3.02, 3.20)) * (a > 0.6)  # (stands out under the doors)
    side = fall(u, CREASE_DEEP(x), 0.080) * (1 - 0.5 * smooth((u - 0.33) / 0.33)) * (a > 0.55)
    return side - sill + fall(v, np.where(t > float(at(3.9)), SKIRT_DEEP(t), 0.0), 0.018) * (1 - 0.6 * smooth(v / 0.14))


# --- All together -----------------------------------------------------------------------------


class Form(Shape):
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        # How wide the corner between wall and top is rounded, along the plan.
        self.edge = Curve([(0.0, 0.020), (0.60, 0.030), (float(at(0.30)), 0.070), (float(at(0.60)), 0.130), (float(at(0.90)), 0.150), (float(at(1.40)), 0.110), (float(at(1.80)), 0.080), (float(at(2.70)), 0.080), (float(at(3.30)), 0.110), (float(at(3.80)), 0.130), (float(at(4.25)), 0.100), (float(at(4.55)), 0.060), (END - 0.50, 0.030), (END, 0.026)], flat=True)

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
            w[ahead] = meet(w[ahead], f, np.interp(s, (0.0, 0.5, 0.9, 1.1, 1.5), (0.012, 0.014, 0.030, 0.060, 0.030)))
        return meet(w, (z - top(x, a)) / slope(top, x, np.abs(a)), self.edge(t))

    def cabin(self, p):
        x, a, z = p.T
        a = np.abs(a)
        side = (a - glass(x, z)) / slope(glass, x, z)
        over = (z - roof(x, a)) / slope(roof, x, a)
        up = meet(side, over, np.interp(x, (1.3, 1.7, 2.1, 3.0, 3.5, 3.9, 4.2), (0.020, 0.034, 0.050, 0.055, 0.075, 0.095, 0.080)))
        return np.maximum(np.maximum(up, np.maximum(1.1 - x, x - 4.5)), 0.80 - z)  # (its front end and its foot are inside the body)

    def __call__(self, p):
        x, a, z = p.T
        a = np.abs(a)
        fill = np.interp(x, (1.1, 1.3, 1.6, 2.6, 3.2, 3.6, 4.0, 4.3), (0.012, 0.016, 0.030, 0.035, 0.055, 0.110, 0.160, 0.110))
        fill = 0.012 + (fill - 0.012) * np.where(x > 3.0, smooth((a - 0.48) / 0.20), 1.0)  # (the rear glass stands on the boot sharply)
        fill = 0.012 + (fill - 0.012) * smooth((z - 0.78) / 0.20)  # (it ends above the cabin's foot, or that shows in the side)
        return join(self.body(p), self.cabin(p), fill)

    def folded(self, points, normals):
        """The sheet's points with the drawn edges folded in."""
        x, a, z = points.T
        _, t = outside(x, a)
        n = on_plan(t)[1]
        level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
        out = points.copy()
        out[:, :2] -= n * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1) * (folds(x, np.abs(a), z, t) * level)[:, None]
        out[:, 2] -= ridge(x, a) * np.clip(2 * normals[:, 2], 0, 1)
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, found on the shape from outside."""
        x, z = np.broadcast_arrays(np.asarray(x, float), np.asarray(z, float))
        like, x, z = x.shape, x.ravel(), z.ravel()
        near, far = np.full(len(x), 0.97), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, half, z], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return ((near + far) / 2).reshape(like)
