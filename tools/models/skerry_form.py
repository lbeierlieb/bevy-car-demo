"""The Skerry's shape: every section of its body by a few numbers along the car, each a smooth
curve through its places (`CURVES`), measured off drawings and photographs of its real model.

A section's right half: from the middle of the underside out to `foot`, a rounded lower side up
to the widest place (`wide` at the height `waist`), a rounded upper side to the flat of the top
(`flat` wide, at the height `top`). `core` is the one body from the nose's tip to the gearbox
(nose cone, tub and engine cover are cut out of it), `pod` a sidepod's.

x from the nose's tip, a to the right, z up, metres.
"""

import math

import numpy as np

COCKPIT = (1.60, 2.48)  # the opening: from its tip to the driver's back
STEP = 3.30  # where the louvred spine ends, and the outlet behind it begins
OUTLET = 3.76  # where that ends
END = 3.94  # the engine cover's end


class Spline:
    """A natural cubic spline through (x, y): even in its bends, unlike `car.Curve`."""

    def __init__(self, points):
        self.x, self.y = (np.array(c, float) for c in zip(*points))
        n = len(self.x)
        h, d = np.diff(self.x), np.diff(self.y) / np.diff(self.x)
        m = np.eye(n)
        r = np.zeros(n)
        for i in range(1, n - 1):
            m[i, i - 1 : i + 2] = h[i - 1], 2 * (h[i - 1] + h[i]), h[i]
            r[i] = 6 * (d[i] - d[i - 1])
        self.bend = np.linalg.solve(m, r)

    def __call__(self, x):
        x = min(max(float(x), self.x[0]), self.x[-1])
        i = int(np.clip(np.searchsorted(self.x, x) - 1, 0, len(self.x) - 2))
        h = self.x[i + 1] - self.x[i]
        a, b = (self.x[i + 1] - x) / h, (x - self.x[i]) / h
        m0, m1 = self.bend[i], self.bend[i + 1]
        return float(a * self.y[i] + b * self.y[i + 1] + ((a**3 - a) * m0 + (b**3 - b) * m1) * h * h / 6)


# The nose's outlines are drawn over the root of the way from the tip: round there, not a point.
ROOTED = ("wide", "top", "under", "foot")
TIP = 0.012


CURVES = {
    # The widest half-width, and how high it is.
    "wide": [(0.012, 0.020), (0.03, 0.045), (0.06, 0.066), (0.11, 0.089), (0.20, 0.117), (0.32, 0.144), (0.56, 0.178), (0.90, 0.200), (1.22, 0.208), (1.42, 0.234), (1.60, 0.268), (1.80, 0.298), (2.05, 0.308), (2.40, 0.304), (2.68, 0.345), (2.95, 0.334), (3.06, 0.321), (3.20, 0.290), (3.38, 0.243), (3.60, 0.198), (3.94, 0.158)],
    "waist": [(0.012, 0.206), (0.10, 0.222), (0.32, 0.272), (0.60, 0.335), (0.90, 0.385), (1.25, 0.420), (1.60, 0.450), (2.00, 0.470), (2.50, 0.485), (2.90, 0.492), (3.10, 0.470), (3.50, 0.420), (3.94, 0.395)],
    # The top's height, but for the engine cover's.
    "top": [(0.012, 0.217), (0.03, 0.238), (0.06, 0.267), (0.11, 0.309), (0.20, 0.374), (0.32, 0.442), (0.44, 0.495), (0.56, 0.538), (0.74, 0.586), (0.90, 0.614), (1.07, 0.637), (1.25, 0.654), (1.43, 0.669), (1.60, 0.680), (1.80, 0.684), (2.05, 0.678), (2.25, 0.688), (2.38, 0.728), (2.48, 0.775), (2.58, 0.790)],
    "under": [(0.012, 0.193), (0.03, 0.184), (0.06, 0.178), (0.11, 0.171), (0.32, 0.151), (0.56, 0.130), (0.90, 0.117), (1.25, 0.112), (2.60, 0.112), (3.25, 0.112), (3.50, 0.114), (3.74, 0.126), (3.94, 0.250)],
    "foot": [(0.012, 0.004), (0.03, 0.014), (0.06, 0.024), (0.11, 0.036), (0.32, 0.070), (0.60, 0.092), (0.90, 0.106), (1.25, 0.130), (1.60, 0.185), (2.00, 0.240), (2.50, 0.245), (3.00, 0.215), (3.50, 0.172), (3.74, 0.155), (3.94, 0.142)],
    # The engine cover's top: the louvred spine's (to `STEP`), and the lower one's behind it.
    "spine": [(2.48, 0.775), (2.58, 0.785), (2.80, 0.772), (3.05, 0.742), (3.30, 0.703)],
    "tail": [(3.30, 0.703), (3.50, 0.661), (3.76, 0.605), (3.94, 0.566)],
    # How square the sides are, below and above the waist; the top's flat.
    "low": [(0.012, 2.0), (0.30, 2.5), (0.90, 2.8), (1.80, 2.9), (2.60, 2.8), (3.94, 2.6)],
    "high": [(0.012, 2.0), (0.40, 2.1), (0.90, 2.3), (1.60, 2.5), (2.20, 2.55), (2.48, 1.85), (2.72, 2.15), (3.00, 2.75), (3.20, 2.45), (3.45, 2.0), (3.70, 1.95), (3.94, 2.2)],
    "flat": [(0.012, 0.0), (1.90, 0.0), (2.30, 0.008), (2.48, 0.060), (2.80, 0.072), (3.30, 0.060), (3.94, 0.020)],
}
CURVES = {name: Spline(points) for name, points in CURVES.items()}
# (In the root of the way from the tip, a blunt end is a straight line.)
for name in ROOTED:
    old = CURVES[name]
    CURVES[name] = Spline([(math.sqrt(x - TIP), y) for x, y in zip(old.x, old.y)])


def curve(name, x):
    return CURVES[name](math.sqrt(max(x - TIP, 0.0)) if name in ROOTED else x)


def top(x, tail=False):
    """The top's height in the middle."""
    if x <= COCKPIT[1]:
        return curve("top", x)
    return curve("tail" if tail or x > STEP + 1e-6 else "spine", x)


def lower(x, s):
    """The lower side, from the foot (s 0) to the waist (1): (a, z)."""
    foot, wide, under, waist, n = (curve(k, x) for k in ("foot", "wide", "under", "waist", "low"))
    t = s * math.pi / 2
    return foot + (wide - foot) * math.sin(t) ** (2 / n), waist - (waist - under) * math.cos(t) ** (2 / n)


def upper(x, s, tail=False):
    """The upper side, from the waist (s 0) to the top's flat (1): (a, z)."""
    flat, wide, waist, n = (curve(k, x) for k in ("flat", "wide", "waist", "high"))
    flat = max(flat, 0.0) if x > 2.0 else 0.0
    t = s * math.pi / 2
    c, d = max(math.cos(t), 0.0), math.sin(t)
    return flat + (wide - flat) * c ** (2 / n), waist + (top(x, tail) - waist) * d ** (2 / n)


def share(x, a, tail=False):
    """How far up the upper side it is `a` out."""
    lo, hi = 0.0, 1.0
    if a <= upper(x, 1.0, tail)[0] + 1e-9:
        return 1.0
    for _ in range(40):
        mid = (lo + hi) / 2
        lo, hi = (mid, hi) if upper(x, mid, tail)[0] > a else (lo, mid)
    return (lo + hi) / 2


def side(x, z, tail=False):
    """The half-width at the height z."""
    f, lo, hi = (lower, 0.0, 1.0) if z < curve("waist", x) else (lambda x, s: upper(x, s, tail), 0.0, 1.0)
    for _ in range(40):
        mid = (lo + hi) / 2
        lo, hi = (mid, hi) if f(x, mid)[1] < z else (lo, mid)
    return f(x, (lo + hi) / 2)[0]


# The cockpit's opening from above: its half-width (over the root of the way from its tip: round
# there), drawn in behind to the roll hoop's foot.
OPENING = Spline([(math.sqrt(x - COCKPIT[0]), y) for x, y in ((1.60, 0.0), (1.61, 0.046), (1.64, 0.092), (1.70, 0.140), (1.80, 0.184), (1.95, 0.220), (2.12, 0.240), (2.28, 0.241), (2.40, 0.224), (2.48, 0.150))])
OUTLET_HALF = Spline([(math.sqrt(OUTLET - x), y) for x, y in ((3.76, 0.0), (3.75, 0.030), (3.72, 0.052), (3.62, 0.080), (3.46, 0.098), (3.30, 0.106))])


def opening(x):
    return OPENING(math.sqrt(max(x - COCKPIT[0], 0.0)))


def gather(x):
    """How far from the middle the core's rows end: along the opening, and before its round tip
    drawn in gently (rows that followed the tip itself would pinch the scuttle)."""
    if x >= 1.64:
        return opening(x)
    t = min(max((x - 1.20) / 0.44, 0.0), 1.0)
    return opening(1.64) * t * t * (3 - 2 * t) * 0.4 + opening(1.64) * t**3 * 0.6


def outlet(x):
    return OUTLET_HALF(math.sqrt(max(OUTLET - x, 0.0)))


# --- The sidepods ----------------------------------------------------------------------------

# Their outline from above, from the inlet's inner corner round the front corner and along the
# side into the tail, and the places on the tub each of its places belongs to (stations).
INLET = 3  # how many of the places are the inlet's lip
POD = [  # x, a, the station on the tub, how steep the front corner is
    (1.545, 0.225, 1.62), (1.548, 0.335, 1.645), (1.556, 0.430, 1.672), (1.566, 0.492, 1.70),
    (1.588, 0.543, 1.735), (1.632, 0.590, 1.78), (1.700, 0.621, 1.84), (1.800, 0.640, 1.91), (1.960, 0.649, 2.02),
    (2.160, 0.648, 2.17), (2.360, 0.638, 2.34), (2.560, 0.613, 2.52), (2.740, 0.570, 2.70), (2.910, 0.534, 2.87),
    (3.070, 0.476, 3.04), (3.210, 0.378, 3.20), (3.330, 0.276, 3.34), (3.440, 0.190, 3.46),
]
POD_TOP = Spline([(1.54, 0.352), (1.66, 0.374), (1.90, 0.392), (2.20, 0.399), (2.50, 0.387), (2.75, 0.357), (3.00, 0.302), (3.20, 0.236), (3.36, 0.184), (3.48, 0.165)])
FLOOR = 0.1
DIFFUSER = (3.345, 4.06, 0.262)  # from, to, how high there


def tunnel(x):
    """How high the diffuser's underside is."""
    return FLOOR + (DIFFUSER[2] - FLOOR) * max((x - DIFFUSER[0]) / (DIFFUSER[1] - DIFFUSER[0]), 0.0) ** 1.35


def pod_edge(x):
    """How high the pod's outer edge is."""
    ramp = lambda a, b: min(max((x - a) / (b - a), 0.0), 1.0)  # noqa: E731
    return POD_TOP(x) - 0.032 - 0.036 * ramp(1.8, 2.4) - 0.013 * min(max((x - 1.545) / 0.2, 0.0), 1.0) + 0.022 * min(max((x - 2.5) / 0.8, 0.0), 1.0)
