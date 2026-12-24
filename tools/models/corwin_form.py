"""The Corwin's shape, said by a few smooth curves (`corwin.py` lays its sheet onto it) with
the tools of `curves.py`:

- the *wall*: one upright section carried along the body's outline in plan (`PLAN`), which steps back
  beside the grille to the lamps: how far in from the plan it lies at each height (`SECTIONS`, blended
  along the line); the nose leans forward to the bonnet's lip, the tail back to the bumper,
- the *top*: by the height along the car's middle and along the wings' and haunches' ridge,
- the *cabin*: its leaning sides under one line from the windscreen over the roof to the deck,

their corners rounded where they meet, their valleys filled where they part. The drawn edges (the crease
and the cove along the side, the hollow face round grille and lamps, the hollow tail panel, the bonnet's
two folds) are folds laid on after (`Form.folded`). Coordinates as in `corwin.py`: x behind the front
bumper's face, a across, z up; functions take arrays."""

import numpy as np

from curves import Curve, Line, Shape, fall, into, join, meet, rounded, slope, smooth

# --- The wall ---------------------------------------------------------------------------------

PLAN = Line([(0.038, 0.0), (0.040, 0.15), (0.046, 0.28), (0.057, 0.39), (0.067, 0.450), (0.083, 0.487), (0.098, 0.520), (0.105, 0.565), (0.108, 0.64), (0.111, 0.705), (0.116, 0.760), (0.124, 0.797), (0.140, 0.823), (0.172, 0.840), (0.250, 0.850), (0.42, 0.858), (0.60, 0.863), (0.85, 0.866), (1.20, 0.866), (1.60, 0.866), (2.00, 0.866), (2.45, 0.866), (2.90, 0.866), (3.30, 0.868), (3.60, 0.868), (3.80, 0.865), (4.00, 0.857), (4.20, 0.843), (4.36, 0.826), (4.47, 0.808), (4.535, 0.790), (4.572, 0.762), (4.588, 0.715), (4.592, 0.62), (4.595, 0.45), (4.597, 0.22), (4.598, 0.0)])
END = PLAN.end


def at(x):
    """How far along the plan the side is at `x`."""
    p = PLAN.points
    half = (p[:, 1] > 0.60) & (p[:, 0] > 0.12) & (p[:, 0] < 4.585)
    return np.interp(x, p[half, 0], PLAN.along[half])


on_plan, outside = PLAN.on, PLAN.outside

# How far in from the plan, by height.
NOSE = [(0.20, 0.1350), (0.25, 0.0980), (0.29, 0.0520), (0.33, 0.0110), (0.36, 0.0000), (0.39, 0.0000), (0.43, 0.0040), (0.49, 0.0080), (0.525, 0.0080), (0.545, 0.0060), (0.565, -0.0025), (0.585, -0.0050), (0.605, 0.0100), (0.65, 0.0320), (0.72, 0.0160), (0.785, 0.0000), (0.90, -0.0250), (1.10, -0.0700)]
LAMP = [(0.20, 0.1270), (0.25, 0.1020), (0.29, 0.0800), (0.33, 0.0580), (0.38, 0.0310), (0.43, 0.0050), (0.49, -0.0160), (0.525, -0.0180), (0.545, -0.0160), (0.565, -0.0090), (0.585, 0.0090), (0.605, 0.0290), (0.65, 0.0290), (0.72, 0.0130), (0.785, 0.0000), (0.90, -0.0200), (1.10, -0.0600)]
CHEEK = [(0.20, 0.1300), (0.25, 0.1500), (0.29, 0.1150), (0.33, 0.0850), (0.38, 0.0550), (0.43, 0.0340), (0.49, 0.0185), (0.55, 0.0100), (0.60, 0.0065), (0.66, 0.0030), (0.72, 0.0010), (0.75, 0.0000), (0.785, 0.0040), (0.81, 0.0130), (0.83, 0.0260), (0.85, 0.0460), (0.90, 0.1150), (1.10, 0.5000)]
WHEEL = [(0.20, 0.110), (0.25, 0.063), (0.29, 0.043), (0.33, 0.036), (0.38, 0.030), (0.43, 0.0245), (0.49, 0.0190), (0.55, 0.0140), (0.60, 0.0100), (0.66, 0.0055), (0.71, 0.0018), (0.745, 0.0), (0.775, 0.0025), (0.80, 0.0085), (0.82, 0.0165), (0.84, 0.029), (0.86, 0.047), (0.88, 0.073), (0.90, 0.106), (1.10, 0.50)]
QUARTER = [(0.20, 0.115), (0.25, 0.068), (0.29, 0.047), (0.33, 0.035), (0.38, 0.026), (0.43, 0.019), (0.49, 0.0130), (0.55, 0.0085), (0.60, 0.0052), (0.66, 0.0018), (0.71, 0.0), (0.75, 0.0015), (0.79, 0.0065), (0.82, 0.0135), (0.85, 0.0250), (0.88, 0.0420), (0.90, 0.0580), (0.92, 0.0790), (0.94, 0.1050), (1.10, 0.40)]
BEHIND = [(0.20, 0.1400), (0.25, 0.1600), (0.29, 0.1220), (0.33, 0.0880), (0.38, 0.0570), (0.43, 0.0360), (0.49, 0.0205), (0.55, 0.0105), (0.60, 0.0050), (0.66, 0.0015), (0.71, 0.0000), (0.75, 0.0020), (0.79, 0.0075), (0.82, 0.0100), (0.85, 0.0180), (0.88, 0.0290), (0.90, 0.0390), (0.92, 0.0530), (0.94, 0.0720), (1.10, 0.3600)]
TAIL = [(0.20, 0.0900), (0.25, 0.1500), (0.29, 0.1230), (0.33, 0.0960), (0.38, 0.0730), (0.44, 0.0540), (0.49, 0.0430), (0.53, 0.0340), (0.56, 0.0180), (0.59, 0.0150), (0.63, 0.0210), (0.68, 0.0290), (0.73, 0.0370), (0.78, 0.0460), (0.83, 0.0560), (0.87, 0.0660), (0.92, 0.0800), (1.10, 0.1300)]
SECTIONS = [(0.0, NOSE), (0.40, NOSE), (0.60, LAMP), (float(at(0.122)), LAMP), (float(at(0.28)), CHEEK), (float(at(0.70)), WHEEL), (float(at(1.40)), WHEEL), (float(at(2.90)), WHEEL), (float(at(3.35)), QUARTER), (float(at(3.80)), QUARTER), (float(at(4.25)), BEHIND), (float(at(4.40)), BEHIND), (float(at(4.565)), TAIL), (END - 0.45, TAIL), (END, TAIL)]
_LEVELS = np.arange(0.19, 1.121, 0.0100)
_BLEND = np.eye(len(SECTIONS))


def _soft(table):
    """A typed table evened out: `_LEVELS` lie close enough that corners would show."""
    for _ in range(3):
        table[1:-1] += 0.5 * ((table[:-2] + table[2:]) / 2 - table[1:-1])
    return table


_WALLS = Curve(_LEVELS, _soft(np.stack([Curve(points)(_LEVELS) for _, points in SECTIONS], axis=-1)))


def _share(t):
    """Which sections count at `t`, and how much: from one to the next smoothly, never beyond them."""
    knots = np.array([s for s, _ in SECTIONS])
    t = np.clip(t, knots[0], knots[-1])
    i = np.clip(np.searchsorted(knots, t) - 1, 0, len(knots) - 2)
    s = (t - knots[i]) / (knots[i + 1] - knots[i])
    s = s * s * (3 - 2 * s)
    return _BLEND[i] * (1 - s)[..., None] + _BLEND[i + 1] * s[..., None]


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    return (_WALLS(z) * _share(np.asarray(t, float))).sum(-1)


# Under the rear bumper the tail leans forward: how far back it is, by height.
VALANCE = Curve([(0.18, 4.350), (0.22, 4.400), (0.26, 4.450), (0.30, 4.490), (0.33, 4.515), (0.36, 4.532), (0.40, 4.548), (0.44, 4.559), (0.48, 4.568), (0.52, 4.578), (0.60, 4.600), (0.90, 4.72), (1.40, 4.92)])


def valance(x, a, z):
    e = 1e-3
    slope = (VALANCE(z + e) - VALANCE(z - e)) / (2 * e)
    return (x - VALANCE(z) + 0.035 * np.abs(a) ** 3) / np.sqrt(1 + slope**2)


# --- The top ----------------------------------------------------------------------------------

# Along the middle: the bonnet, under the cabin, the deck.
MIDDLE = Curve([(-0.10, 0.690), (0.0, 0.762), (0.038, 0.787), (0.065, 0.802), (0.095, 0.816), (0.147, 0.836), (0.200, 0.850), (0.256, 0.861), (0.364, 0.878), (0.473, 0.891), (0.582, 0.900), (0.80, 0.912), (1.00, 0.921), (1.20, 0.928), (1.40, 0.933), (1.55, 0.936), (1.75, 0.930), (2.10, 0.905), (2.60, 0.895), (3.20, 0.897), (3.70, 0.899), (3.90, 0.898), (4.10, 0.894), (4.25, 0.888), (4.38, 0.880), (4.47, 0.871), (4.53, 0.862), (4.60, 0.850), (4.70, 0.83)])
# Along the ridge of the wings, the doors' shoulder and the haunches' ridge.
RIDGE = Curve([(-0.10, 0.690), (0.0, 0.738), (0.060, 0.766), (0.115, 0.789), (0.150, 0.803), (0.200, 0.818), (0.262, 0.831), (0.364, 0.847), (0.473, 0.859), (0.582, 0.867), (0.70, 0.873), (0.90, 0.879), (1.20, 0.881), (1.50, 0.882), (1.75, 0.885), (2.10, 0.888), (2.50, 0.891), (2.85, 0.893), (2.98, 0.897), (3.06, 0.905), (3.13, 0.917), (3.20, 0.927), (3.29, 0.933), (3.42, 0.934), (3.60, 0.931), (3.80, 0.925), (4.00, 0.917), (4.20, 0.909), (4.40, 0.900), (4.53, 0.893), (4.70, 0.88)])


def top(x, a):
    a = np.abs(a)
    ahead = join((a / 0.66) ** 2, np.ones(len(a)) if np.ndim(a) else 1.0, 0.42)  # (the bonnet crowned)
    behind = smooth((a - 0.44) / 0.33)  # (the deck level, rising to the haunches' ridges)
    back = smooth((x - 2.2) / 1.4)
    ahead = ahead + (behind - ahead) * back
    return MIDDLE(x) + (RIDGE(x) - MIDDLE(x)) * ahead


# --- The cabin --------------------------------------------------------------------------------

ROOF = Curve([(1.30, 0.755), (1.45, 0.858), (1.60, 0.962), (1.70, 1.031), (1.80, 1.099), (1.90, 1.166), (1.98, 1.216), (2.04, 1.247), (2.10, 1.267), (2.20, 1.289), (2.30, 1.302), (2.45, 1.309), (2.60, 1.304), (2.75, 1.288), (2.90, 1.262), (3.05, 1.226), (3.20, 1.183), (3.35, 1.135), (3.50, 1.083), (3.65, 1.028), (3.75, 0.990), (3.85, 0.952), (3.95, 0.913), (4.10, 0.855), (4.40, 0.74)])
BOW = Curve([(1.30, 0.32), (1.75, 0.32), (2.00, 0.29), (2.15, 0.17), (2.32, 0.05), (2.55, 0.0), (2.90, 0.0), (3.15, 0.06), (3.40, 0.04), (3.70, -0.10), (3.95, -0.30), (4.40, -0.35)], flat=True)  # (the glasses in plan)
ARCH = Curve([(1.30, 0.0), (1.70, 0.010), (2.00, 0.050), (2.25, 0.095), (2.60, 0.105), (3.10, 0.095), (3.50, 0.070), (3.90, 0.040), (4.40, 0.03)], flat=True)
FOOT = Curve([(1.30, 0.734), (1.70, 0.736), (2.20, 0.737), (2.70, 0.737), (2.90, 0.735), (3.05, 0.728), (3.20, 0.713), (3.35, 0.690), (3.50, 0.662), (3.65, 0.630), (3.80, 0.597), (3.95, 0.564), (4.10, 0.531), (4.40, 0.47)])  # half the cabin's width at 0.915 up
LEAN = 0.455


def roof(x, a):
    a = np.abs(a)
    return ROOF(x - BOW(x) * a * a) - ARCH(x) * a * a - 0.24 * smooth((x - 1.75) / 0.6) * a**4


def glass(x, z):
    """The cabin's half-width."""
    u = np.clip((z - 0.915) / 0.34, 0, 1)
    return FOOT(x) - LEAN * (z - 0.915) + 0.030 * u * (1 - u)


# --- The folds --------------------------------------------------------------------------------

OVER = 0.0125  # how wide a fold's steep part is


def drop(u, deep):
    """A fold that is over at a line: nothing before it, behind it `deep` in, sharply at first."""
    t = np.clip(u / OVER, 0, 1)
    return deep * t * (2 - t)


# The crease from the head lamp along the side, under it the cove, which ends in the scoop ahead of the
# rear wheel: its outline seen from the side (x, z, the corner's radius), the front end open.
CREASE = Curve([(0.10, 0.747), (0.50, 0.745), (0.90, 0.740), (1.30, 0.730), (1.70, 0.717), (2.10, 0.7015), (2.50, 0.6865), (2.80, 0.675), (3.00, 0.668), (3.20, 0.661)])
COVE_FOOT = 0.430
HOOK = [(3.145, float(CREASE(3.145)), 0.030), (3.072, COVE_FOOT, 0.055)]
COVE_DEEP = Curve([(0.18, 0.0), (0.32, 0.0), (0.55, 0.0085), (1.00, 0.0140), (1.40, 0.0185), (2.00, 0.0290), (2.60, 0.0400), (3.00, 0.0465), (3.20, 0.0470)], flat=True)


def _cove():
    back = rounded([(2.60, float(CREASE(2.60)), 0.001), *HOOK, (2.60, COVE_FOOT, 0.001)])
    back = back[7:-7]
    x = np.linspace(0.10, 2.95, 40)
    return np.concatenate([np.stack([x, CREASE(x)], axis=1), back, [(2.0, COVE_FOOT), (1.0, COVE_FOOT), (0.85, 0.05), (0.10, 0.05)]])


COVE = _cove()


def cove(x, z):
    """How far in the cove lies at a place on the side."""
    out = np.zeros(len(x))
    near = (x > 0.10) & (x < 3.18) & (z < 0.76)
    if near.any():
        x, z = x[near], z[near]
        u = into(COVE, x, z)
        out[near] = drop(u, COVE_DEEP(x))
    return out


# From ahead: the hollow face round grille and lamps under the bonnet's and wings' edge (across, height,
# its corners' radius), closed over the middle.
FACE = [(0, 0.7800, 0), (0.25, 0.7780, 0.6), (0.460, 0.7735, 0.20), (0.560, 0.7850, 0.20), (0.772, 0.7900, 0.062), (0.830, 0.692, 0.10), (0.785, 0.6030, 0.045), (0, 0.6040, 0)]
FACE_DEEP = Curve([(0.0, 0.048), (0.40, 0.046), (0.55, 0.040), (0.68, 0.042), (0.80, 0.042)], flat=True)
# From behind: the hollow panel of the lamps and the fuel cap.
PANEL = [(0, 0.8300, 0), (0.752, 0.8300, 0.036), (0.752, 0.580, 0.012), (0, 0.580, 0)]
PANEL_DEEP = 0.046


def _whole(outline):
    corners = outline[1:-1]
    return rounded([*corners, *[(-a, z, r) for a, z, r in corners[::-1]]])


FACE_LINE, PANEL_LINE = _whole(FACE), _whole(PANEL)

# The bonnet's folds beside its raised middle, short, near the nose: where (x, a), how high.
BROW = Curve([(0.05, 0.468), (0.20, 0.460), (0.40, 0.450), (0.60, 0.441), (0.90, 0.43)])
RAISED = Curve([(0.03, 0.0050), (0.12, 0.0075), (0.25, 0.0070), (0.40, 0.0040), (0.55, 0.0010), (0.62, 0.0), (1.0, 0.0)], flat=True)


def brow(x, a):
    u = np.abs(a) - BROW(x)
    return fall(u, RAISED(x), 0.012) * (1 - smooth((u - 0.02) / 0.16)) * (x < 0.8)


def folds(x, a, z):
    """The drawn edges, as more inset."""
    out = np.zeros(len(x))
    side = a > 0.60
    out[side] += cove(x[side], z[side])
    nose = (x < 0.40) & (z < 0.83)
    if nose.any():
        out[nose] += drop(into(FACE_LINE, a[nose], z[nose]), FACE_DEEP(a[nose]))
    tail = x > 4.30
    if tail.any():
        up = np.clip((z[tail] - 0.590) / 0.17, 0, 1)
        out[tail] += drop(into(PANEL_LINE, a[tail], z[tail]), PANEL_DEEP * up * (2 - up) * (1 - 0.55 * smooth((a[tail] - 0.60) / 0.14)))
    return out


# --- All together -----------------------------------------------------------------------------


class Form(Shape):
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        # How wide the corner between wall and top is rounded, along the plan.
        self.edge = Curve([(0.0, 0.014), (0.45, 0.014), (0.60, 0.016), (float(at(0.125)), 0.022), (float(at(0.20)), 0.046), (float(at(0.50)), 0.060), (float(at(1.00)), 0.050), (float(at(2.90)), 0.045), (float(at(3.30)), 0.060), (float(at(4.20)), 0.060), (float(at(4.45)), 0.030), (END - 0.70, 0.026), (END - 0.45, 0.024), (END, 0.024)], flat=True)

    def wall(self, p):
        x, a, z = p.T
        off, t = outside(x, a)
        e = 1e-3
        steep = (inset(t, z + e) - inset(t, z - e)) / (2 * e)
        return (off + inset(t, z)) / np.sqrt(1 + np.minimum(steep**2, 9)), t

    def body(self, p):
        x, a, z = p.T
        w, t = self.wall(p)
        w = np.where(x > 3.9, meet(w, valance(x, a, z), 0.055), w)
        return meet(w, (z - top(x, a)) / slope(top, x, np.abs(a)), self.edge(t))

    def cabin(self, p):
        x, a, z = p.T
        a = np.abs(a)
        side = (a - glass(x, z)) / slope(glass, x, z)
        over = (z - roof(x, a)) / slope(roof, x, a)
        up = meet(side, over, np.interp(x, (1.4, 1.9, 2.3, 3.0, 3.4, 3.6, 3.8, 4.1), (0.016, 0.022, 0.030, 0.034, 0.052, 0.082, 0.130, 0.160)))
        return np.maximum(np.maximum(up, np.maximum(1.40 - x, x - 4.35)), 0.80 - z)  # (its front end and its foot are inside the body)

    def __call__(self, p):
        x, a, z = p.T
        fill = np.interp(x, (1.4, 1.7, 2.6, 3.0, 3.3, 3.55, 3.8, 4.2), (0.010, 0.012, 0.014, 0.030, 0.056, 0.085, 0.110, 0.120))
        fill = 0.010 + (fill - 0.010) * smooth((z - 0.80) / 0.09)
        return join(self.body(p), self.cabin(p), fill)

    def folded(self, points, normals):
        """The sheet's points with the drawn edges folded in."""
        x, a, z = points.T
        _, t = outside(x, a)
        n = on_plan(t)[1]
        level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
        out = points.copy()
        out[:, :2] -= n * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1) * (folds(x, np.abs(a), z) * level)[:, None]
        out[:, 2] -= brow(x, a) * np.clip(2 * normals[:, 2] - 0.4, 0, 1)
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, found on the shape from outside."""
        x, z = np.broadcast_arrays(np.asarray(x, float), np.asarray(z, float))
        like, x, z = x.shape, x.ravel(), z.ravel()
        near, far = np.full(len(x), 0.93), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, half, z], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return ((near + far) / 2).reshape(like)
