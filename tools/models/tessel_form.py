"""The Tessel's shape where its panels are calm and wide: the sides, the rear quarter and
tailgate, the bonnet and wings, each said by a few smooth curves instead of many net points
(`tessel.py` lays its sheet onto them: `Form`). Coordinates as there: x behind the nose, a
across, z up; all functions take arrays."""

import numpy as np


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * t * (t * (6 * t - 15) + 10)


class Curve:
    """A smooth line through few points (a natural cubic spline), straight on beyond them."""

    def __init__(self, points):
        x, y = np.array(points, float).T
        h = np.diff(x)
        n = len(x)
        a, b = np.eye(n), np.zeros(n)
        for i in range(1, n - 1):
            a[i, i - 1 : i + 2] = h[i - 1], 2 * (h[i - 1] + h[i]), h[i]
            b[i] = 6 * ((y[i + 1] - y[i]) / h[i] - (y[i] - y[i - 1]) / h[i - 1])
        self.x, self.y, self.h, self.m = x, y, h, np.linalg.solve(a, b)

    def __call__(self, q):
        q = np.asarray(q, float)
        i = np.clip(np.searchsorted(self.x, q) - 1, 0, len(self.h) - 1)
        x, y, h, m = self.x, self.y, self.h[i], self.m
        p = np.clip(q, x[0], x[-1])
        s, t = x[i + 1] - p, p - x[i]
        out = (m[i] * s**3 + m[i + 1] * t**3) / (6 * h) + (y[i] / h - m[i] * h / 6) * s + (y[i + 1] / h - m[i + 1] * h / 6) * t
        first = (y[1] - y[0]) / self.h[0] - self.h[0] * (2 * m[0] + m[1]) / 6
        last = (y[-1] - y[-2]) / self.h[-1] + self.h[-1] * (m[-2] + 2 * m[-1]) / 6
        return out + np.minimum(q - x[0], 0) * first + np.maximum(q - x[-1], 0) * last


def meet(f, g, k):
    """The larger of two distances, rounded over `k` where they cross: two surfaces' corner."""
    h = np.clip(1 - np.abs(f - g) / k, 0, 1)
    return np.maximum(f, g) + h**3 * k / 6


# --- The sides ------------------------------------------------------------------------------

# The shoulder's height along the car, and how the side narrows to the rear above it.
SHOULDER = Curve([(1.0, 0.800), (1.45, 0.838), (2.10, 0.884), (2.75, 0.920), (3.35, 0.948), (3.90, 0.965)])
NARROW = Curve([(2.35, 0.0), (2.75, 0.006), (3.05, 0.016), (3.33, 0.033), (3.60, 0.058), (3.90, 0.094)])


def side(x, z):
    """The side's half-width."""
    top = SHOULDER(x)
    t = (z - 0.645) / (top - 0.645)
    low = np.where(t > 1, 0.813 - 0.55 * (z - top), 0.8468 - 0.0338 * np.clip(t, 0, 1) ** 2.5)
    under = 0.8468 - 0.115 * np.clip(0.645 - z, 0, 1) ** 2
    low = np.where(t < 0, under, low)
    low = low - 0.9 * np.clip(0.345 - z, 0, 1) ** 2  # (in under the crease over the sill, which `tessel.py` folds)
    u = np.clip((z - 0.972) / 0.399, 0, 1)
    glass = 0.772 - 0.489 * (z - 0.972) + 0.040 * u * (1 - u)
    w = -meet(-low, -glass, 0.035)
    share = np.interp(z, [0.60, 0.70, 0.80, 0.90, 0.98, 1.10], [0.03, 0.10, 0.24, 0.50, 0.80, 1.0])
    return w - np.maximum(NARROW(x), 0) * (x > 2.35) * share


# --- The roof and the tail --------------------------------------------------------------------

ROOF = Curve([(1.95, 1.3985), (2.10, 1.4195), (2.30, 1.4345), (2.55, 1.4390), (2.85, 1.4320), (3.15, 1.4110), (3.40, 1.3850), (3.62, 1.3560)])
TAIL = Curve([(0.60, 4.050), (0.72, 4.050), (0.84, 4.049), (0.92, 4.043), (0.975, 4.028), (1.02, 3.998), (1.09, 3.924), (1.19, 3.806), (1.29, 3.683), (1.36, 3.597)])  # by height


def tail(a, z):
    """How far back the tailgate and its glass are."""
    a = np.abs(a)
    # (Low down it is squarer: the lamps' foot meets the bumper's corner.)
    return TAIL(z) - (0.50 + 0.08 * smooth((z - 0.66) / 0.34)) * a**3.55


def roof(x, a):
    return ROOF(x) - 0.214 * np.abs(a) ** 2.9


# --- The bonnet and the wings -------------------------------------------------------------------

BONNET = Curve([(0.040, 0.563), (0.070, 0.597), (0.110, 0.641), (0.160, 0.693), (0.228, 0.750), (0.322, 0.804), (0.450, 0.854), (0.600, 0.898), (0.750, 0.932), (0.900, 0.954), (1.00, 0.966)])
BACK = Curve([(-0.25, 0.008), (-0.12, 0.0015), (0.0, 0.0), (0.12, 0.0015), (0.25, 0.008), (0.42, 0.036), (0.54, 0.071), (0.645, 0.115), (0.724, 0.164), (0.768, 0.215), (0.797, 0.277), (0.819, 0.361), (0.835, 0.455), (0.846, 0.62)])  # the nose in plan, by the place across
RIDGE = Curve([(0.130, 0.372), (0.200, 0.437), (0.445, 0.538), (0.660, 0.611), (0.885, 0.680), (1.05, 0.722)])  # the V: the edge of the bonnet's raised middle (x, a)


def bonnet(x, a):
    a = np.abs(a)
    s = x - BACK(a)  # how far up from the nose, in its curved plan
    crown = 0.011 * np.clip(s / 0.25, 0, 1) * (a / 0.6) ** 2
    return BONNET(s) - crown - np.interp(s, [0.10, 0.20, 0.35, 0.55, 0.80, 1.0], [0.0, 0.07, 0.17, 0.21, 0.19, 0.15]) * np.maximum(a - RIDGE(x), 0)


# --- The front bumper ---------------------------------------------------------------------------

# The bumper in plan, from the middle round the corner to the wheel (x, a), and its section by the
# height over its crease (how far in from the plan): the rolled lip, the slightly hollow face.
PLAN = [(0.0, -0.12), (0.0, 0.0), (0.007, 0.25), (0.037, 0.42), (0.071, 0.54), (0.115, 0.645), (0.164, 0.724), (0.215, 0.768), (0.277, 0.797), (0.361, 0.820), (0.470, 0.836), (0.600, 0.844), (0.800, 0.847), (1.20, 0.847)]
OVER = Curve([(0.0, 0.0), (0.012, 0.0065), (0.030, 0.0125), (0.060, 0.0150), (0.110, 0.0110), (0.165, 0.0040), (0.230, 0.0), (0.50, 0.0)])
UNDER = Curve([(0.0, 0.0), (0.030, 0.014), (0.100, 0.050), (0.150, 0.085)])


def _plan():
    """`PLAN` as a dense smooth line (each coordinate a spline along it)."""
    p = np.array(PLAN)
    s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
    x, a = Curve(np.stack([s, p[:, 0]], 1)), Curve(np.stack([s, p[:, 1]], 1))
    q = np.linspace(0, s[-1], 220)
    return np.stack([x(q), a(q)], axis=1)


LINE = _plan()


def outside(x, a):
    """How far a point is outside the bumper's plan."""
    q = np.stack(np.broadcast_arrays(x, np.abs(a)), axis=-1)
    d = q[:, None] - LINE[None, :-1]
    way = np.diff(LINE, axis=0)
    t = np.clip((d * way).sum(-1) / (way * way).sum(-1), 0, 1)
    off = d - t[..., None] * way
    far = np.linalg.norm(off, axis=2)
    k = far.argmin(axis=1)
    i = np.arange(len(q))
    return far[i, k] * np.sign(way[k, 0] * off[i, k, 1] - way[k, 1] * off[i, k, 0])


def crease(a):
    """The height of the bumper's crease: level from the wheel, then down round the intake."""
    return 0.250 + 0.097 * smooth((np.abs(a) - 0.26) / 0.40)


def bumper(x, a, z):
    h = z - crease(a)
    d = np.where(h > 0, OVER(np.maximum(h, 0)), UNDER(np.maximum(-h, 0)))
    # (Under the intake the lip is set back.)
    back = 0.034 * smooth((0.42 - z) / 0.18) * (1 - smooth((np.abs(a) - 0.26) / 0.40))
    return outside(x, a) + d + back


def _far(f, p):
    """A function's value over its slope: the distance to its zero."""
    e = 1e-4
    v = f(*p.T)
    g = np.stack([(f(*(p + d).T) - f(*(p - d).T)) / (2 * e) for d in np.eye(3) * e], axis=1)
    return v / np.maximum(np.linalg.norm(g, axis=1), 0.2)


def rear(p):
    """The distance outside the cabin's sides, roof and tail."""
    s = _far(lambda x, a, z: np.abs(a) - side(x, z), p)
    r = _far(lambda x, a, z: z - roof(x, a), p)
    t = _far(lambda x, a, z: x - tail(a, z), p)
    # (The corner beside the glass is tight, lower down round the lamp it is wide.)
    k = np.interp(p[:, 2], [0.70, 0.88, 1.02, 1.20], [0.11, 0.10, 0.080, 0.070])
    return meet(meet(s, t, k), r, np.interp(p[:, 0], [3.50, 3.60], [0.034, 0.020]))


def sides(p):
    """The distance outside the sides alone."""
    return _far(lambda x, a, z: np.abs(a) - side(x, z), p)


def front(p):
    """The distance outside the bonnet, the wings and the sides."""
    s = _far(lambda x, a, z: np.abs(a) - side(x, z), p)
    b = _far(lambda x, a, z: z - bonnet(x, a), p)
    # (Low down the two run into each other: nothing to round.)
    up = meet(s, b, np.interp(p[:, 2], [0.62, 0.80], [0.010, 0.075]))
    return meet(_far(bumper, p), up, 0.045)


def onto(form, p, times=6):
    """Points moved to the form's surface, straight along its slope."""
    p = p.copy()
    e = 1e-4
    for _ in range(times):
        v = form(p)
        g = np.stack([(form(p + d) - form(p - d)) / (2 * e) for d in np.eye(3) * e], axis=1)
        p -= (v / np.maximum((g * g).sum(1), 0.05))[:, None] * g
    return p
