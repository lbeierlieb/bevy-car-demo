"""The Pipit's shape, said by a few smooth curves (`pipit.py` lays its sheet onto it), after
`harlow_form.py`:

- the *wall*: the body's upright faces, from the nose's middle round the corner, along the side
  and round the tail. Given by its outline in plan at a dozen heights (`LEVELS`), as one reads
  them off a drawing seen from above; between them a smooth line for every place along `PLAN`,
- the *top*: the bonnet, and under the cabin a shelf nobody sees,
- the *cabin*: its leaning sides, the roof with the windscreen, the steep tailgate's glass,
- the *band* under that glass, from lamp to lamp, standing out behind it,

their corners rounded where they meet, their valleys filled where they part. The drawn edges are
folds laid on after (`Form.folded`). Coordinates as in `pipit.py`: x behind the nose, a across, z
up; functions take arrays."""

import numpy as np

from curves import Curve, fades, fall, into, join, meet, rounded, smooth

# --- The wall ---------------------------------------------------------------------------------

# The outermost outline in plan (the bumpers', the arches'), from the nose's middle to the tail's.
PLAN = [(0.0, 0.0), (0.003, 0.10), (0.011, 0.20), (0.028, 0.32), (0.057, 0.44), (0.098, 0.54), (0.142, 0.61), (0.196, 0.68), (0.255, 0.75), (0.330, 0.815), (0.42, 0.860), (0.52, 0.884), (0.64, 0.893), (0.85, 0.896), (1.10, 0.890), (1.35, 0.878), (1.70, 0.870), (2.10, 0.870), (2.45, 0.874), (2.72, 0.886), (2.95, 0.899), (3.20, 0.903), (3.45, 0.904), (3.62, 0.902), (3.73, 0.893), (3.81, 0.870), (3.87, 0.830), (3.915, 0.775), (3.95, 0.69), (3.975, 0.58), (3.988, 0.44), (3.994, 0.24), (3.995, 0.0)]

# The body in plan at each height.
SIDE_X = (0.60, 0.70, 0.85, 1.00, 1.20, 1.45, 1.70, 2.05, 2.45, 2.62, 2.75, 2.84, 2.92, 3.10, 3.40, 3.62, 3.70)
LEVELS = [
    (0.18, [(0.050, 0), (0.052, 0.10), (0.060, 0.20), (0.075, 0.32), (0.102, 0.44), (0.142, 0.54), (0.186, 0.61), (0.24, 0.68), (0.30, 0.745), (0.375, 0.80), (0.47, 0.838)],
     (0.862, 0.866, 0.866, 0.860, 0.850, 0.828, 0.814, 0.811, 0.814, 0.828, 0.831, 0.837, 0.842, 0.846, 0.850, 0.846, 0.838),
     [(3.78, 0.810), (3.835, 0.765), (3.875, 0.70), (3.905, 0.60), (3.92, 0.45), (3.93, 0.25), (3.93, 0)]),
    (0.27, [(0.030, 0), (0.033, 0.10), (0.041, 0.20), (0.057, 0.32), (0.085, 0.44), (0.125, 0.54), (0.168, 0.61), (0.222, 0.68), (0.28, 0.75), (0.355, 0.81), (0.45, 0.852)],
     (0.876, 0.881, 0.882, 0.875, 0.861, 0.836, 0.821, 0.818, 0.821, 0.835, 0.841, 0.852, 0.861, 0.866, 0.870, 0.866, 0.858),
     [(3.785, 0.832), (3.845, 0.787), (3.89, 0.72), (3.922, 0.62), (3.945, 0.46), (3.955, 0.25), (3.956, 0)]),
    (0.36, [(0.018, 0), (0.021, 0.10), (0.029, 0.20), (0.046, 0.32), (0.075, 0.44), (0.115, 0.54), (0.158, 0.61), (0.212, 0.68), (0.27, 0.75), (0.345, 0.813), (0.44, 0.857)],
     (0.883, 0.888, 0.889, 0.883, 0.868, 0.841, 0.827, 0.824, 0.826, 0.838, 0.846, 0.866, 0.880, 0.884, 0.886, 0.882, 0.874),
     [(3.80, 0.853), (3.864, 0.818), (3.905, 0.746), (3.936, 0.64), (3.966, 0.47), (3.978, 0.25), (3.98, 0)]),
    (0.46, [(0.010, 0), (0.013, 0.10), (0.021, 0.20), (0.038, 0.32), (0.067, 0.44), (0.108, 0.54), (0.152, 0.61), (0.206, 0.68), (0.265, 0.75), (0.34, 0.815), (0.43, 0.860)],
     (0.889, 0.892, 0.892, 0.886, 0.868, 0.846, 0.833, 0.831, 0.832, 0.840, 0.848, 0.875, 0.892, 0.896, 0.896, 0.893, 0.885),
     [(3.80, 0.868), (3.864, 0.832), (3.910, 0.764), (3.944, 0.67), (3.973, 0.53), (3.985, 0.30), (3.987, 0)]),
    (0.55, [(0.004, 0), (0.007, 0.10), (0.015, 0.20), (0.032, 0.32), (0.061, 0.44), (0.102, 0.54), (0.146, 0.61), (0.200, 0.68), (0.26, 0.75), (0.335, 0.815), (0.425, 0.860)],
     (0.892, 0.894, 0.894, 0.888, 0.871, 0.850, 0.839, 0.837, 0.837, 0.843, 0.850, 0.877, 0.896, 0.902, 0.902, 0.900, 0.892),
     [(3.81, 0.872), (3.865, 0.837), (3.914, 0.773), (3.949, 0.688), (3.974, 0.578), (3.987, 0.44), (3.993, 0.24), (3.994, 0)]),
    (0.61, [(0.000, 0), (0.004, 0.10), (0.013, 0.20), (0.032, 0.32), (0.064, 0.44), (0.110, 0.54), (0.160, 0.61), (0.222, 0.68), (0.29, 0.745), (0.37, 0.803), (0.46, 0.852)],
     (0.888, 0.894, 0.895, 0.889, 0.871, 0.853, 0.843, 0.841, 0.841, 0.846, 0.850, 0.874, 0.894, 0.901, 0.903, 0.901, 0.893),
     [(3.805, 0.874), (3.860, 0.838), (3.907, 0.772), (3.941, 0.688), (3.966, 0.575), (3.979, 0.44), (3.985, 0.24), (3.986, 0)]),
    (0.67, [(0.042, 0), (0.046, 0.10), (0.057, 0.20), (0.079, 0.32), (0.108, 0.42), (0.145, 0.50), (0.20, 0.572), (0.28, 0.648), (0.37, 0.725), (0.46, 0.803), (0.53, 0.852)],
     (0.880, 0.892, 0.894, 0.888, 0.869, 0.856, 0.848, 0.846, 0.846, 0.848, 0.850, 0.866, 0.886, 0.897, 0.903, 0.901, 0.891),
     [(3.80, 0.872), (3.850, 0.836), (3.891, 0.762), (3.917, 0.675), (3.934, 0.570), (3.943, 0.44), (3.948, 0.24), (3.949, 0)]),
    (0.72, [(0.060, 0), (0.065, 0.10), (0.079, 0.20), (0.107, 0.32), (0.145, 0.42), (0.193, 0.50), (0.255, 0.565), (0.33, 0.630), (0.41, 0.690), (0.49, 0.742), (0.54, 0.780)],
     (0.820, 0.868, 0.888, 0.882, 0.866, 0.858, 0.852, 0.850, 0.850, 0.850, 0.849, 0.857, 0.871, 0.888, 0.895, 0.892, 0.878),
     [(3.79, 0.855), (3.842, 0.818), (3.876, 0.738), (3.898, 0.645), (3.910, 0.545), (3.916, 0.43), (3.920, 0.24), (3.921, 0)]),
    (0.77, [(0.090, 0), (0.095, 0.10), (0.110, 0.20), (0.140, 0.32), (0.182, 0.42), (0.235, 0.50), (0.30, 0.560), (0.37, 0.615), (0.44, 0.665), (0.50, 0.708), (0.55, 0.742)],
     (0.770, 0.818, 0.850, 0.861, 0.862, 0.860, 0.856, 0.855, 0.854, 0.850, 0.846, 0.846, 0.850, 0.856, 0.856, 0.850, 0.830),
     [(3.78, 0.812), (3.833, 0.783), (3.862, 0.702), (3.882, 0.610), (3.893, 0.520), (3.899, 0.40), (3.902, 0.24), (3.903, 0)]),
    (0.83, [(0.13, 0), (0.135, 0.10), (0.15, 0.20), (0.18, 0.31), (0.225, 0.40), (0.28, 0.470), (0.34, 0.530), (0.40, 0.585), (0.46, 0.632), (0.51, 0.670), (0.56, 0.703)],
     (0.730, 0.778, 0.822, 0.843, 0.854, 0.859, 0.859, 0.858, 0.856, 0.851, 0.843, 0.835, 0.826, 0.808, 0.787, 0.773, 0.760),
     [(3.75, 0.742), (3.795, 0.695), (3.832, 0.632), (3.855, 0.575), (3.868, 0.490), (3.877, 0.38), (3.883, 0.22), (3.885, 0)]),
    (0.90, [(0.19, 0), (0.195, 0.10), (0.21, 0.19), (0.24, 0.29), (0.285, 0.37), (0.34, 0.440), (0.40, 0.500), (0.45, 0.550), (0.50, 0.594), (0.54, 0.626), (0.57, 0.650)],
     (0.675, 0.728, 0.783, 0.812, 0.828, 0.836, 0.838, 0.838, 0.836, 0.831, 0.823, 0.814, 0.803, 0.780, 0.751, 0.729, 0.716),
     [(3.73, 0.700), (3.755, 0.665), (3.780, 0.615), (3.808, 0.550), (3.836, 0.460), (3.856, 0.36), (3.867, 0.20), (3.870, 0)]),
    (0.98, [(0.25, 0), (0.255, 0.10), (0.27, 0.18), (0.30, 0.27), (0.34, 0.34), (0.39, 0.410), (0.44, 0.465), (0.49, 0.515), (0.53, 0.553), (0.56, 0.580), (0.58, 0.597)],
     (0.614, 0.670, 0.720, 0.755, 0.780, 0.792, 0.794, 0.793, 0.788, 0.782, 0.775, 0.768, 0.761, 0.745, 0.719, 0.694, 0.680),
     [(3.72, 0.660), (3.740, 0.625), (3.760, 0.575), (3.778, 0.510), (3.790, 0.430), (3.800, 0.33), (3.805, 0.18), (3.806, 0)]),
]


def _outline(points, count=900):
    """A smooth line in plan through `points`, level across the middle at both ends."""
    p = np.array(points, float)
    p = np.concatenate([p[2:0:-1] * [1, -1], p, p[-2:-4:-1] * [1, -1]])
    s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
    return Curve(s, p)(np.linspace(s[2], s[-3], count))


LINE = _outline(PLAN)
_WAY = np.diff(LINE, axis=0)
_SIZE = np.linalg.norm(_WAY, axis=1)
ALONG = np.concatenate([[0], np.cumsum(_SIZE)])
_OUT = np.gradient(LINE, axis=0)
_OUT /= np.linalg.norm(_OUT, axis=1)[:, None]
_OUT = np.stack([-_OUT[:, 1], _OUT[:, 0]], axis=1)
END = float(ALONG[-1])


def on_plan(t):
    """The plan's point `t` metres along it, and the way out there."""
    p = np.stack([np.interp(t, ALONG, LINE[:, k]) for k in (0, 1)], axis=-1)
    n = np.stack([np.interp(t, ALONG, _OUT[:, k]) for k in (0, 1)], axis=-1)
    return p, n


def at(x):
    """How far along the plan the side is at `x`."""
    half = (LINE[:, 1] > 0.5) & (LINE[:, 0] > 0.09) & (LINE[:, 0] < 3.97)
    return np.interp(x, LINE[half, 0], ALONG[half])


def outside(x, a):
    """How far a point is outside the plan, and where along it is nearest."""
    q = np.stack(np.broadcast_arrays(x, np.abs(a)), axis=-1)
    coarse = np.linalg.norm(q[:, None] - LINE[None, ::12], axis=2).argmin(axis=1) * 12
    near = np.clip(coarse[:, None] + np.arange(-14, 14), 0, len(_WAY) - 1)
    d = q[:, None] - LINE[near]
    way = _WAY[near]
    t = np.clip((d * way).sum(-1) / _SIZE[near] ** 2, 0, 1)
    off = d - t[..., None] * way
    far = np.linalg.norm(off, axis=2)
    k = far.argmin(axis=1)
    i = np.arange(len(q))
    n = near[i, k]
    sign = np.sign(_WAY[n, 0] * off[i, k, 1] - _WAY[n, 1] * off[i, k, 0])
    return far[i, k] * sign, ALONG[n] + t[i, k] * _SIZE[n]


def _table():
    """How far in from the plan the wall is: a column for each of `LEVELS`, a row for each of
    `LINE`'s points (evened out a little along it)."""
    out = []
    for _, nose, side, tail in LEVELS:
        line = _outline([*nose, *zip(SIDE_X, side), *tail], 1400)
        off, t = outside(*line.T)
        order = np.argsort(t)
        deep = np.interp(ALONG, t[order], -off[order])
        size = 0.04  # (metres: the lines through the points wave a little between them)
        k = np.exp(-0.5 * ((ALONG[:, None] - ALONG[None]) / size) ** 2) + np.exp(-0.5 * ((ALONG[:, None] + ALONG[None]) / size) ** 2) + np.exp(-0.5 * ((ALONG[:, None] + ALONG[None] - 2 * END) / size) ** 2)
        out.append((k @ deep) / k.sum(1))
    return _fair(np.stack(out, axis=1))


def _fair(table, most=0.0035):
    """The table without the unevenness of numbers read off a drawing: every value within about
    `most` metres of its own, their third differences along the car and by height the least (a
    bend stays, a waver goes)."""
    nodes = np.linspace(0, END, 108)
    want = np.stack([np.interp(nodes, ALONG, row) for row in table.T], axis=1)
    n, m = want.shape
    z = np.array([z for z, *_ in LEVELS])
    lines = []
    for i in range(-2, n - 1):  # (mirrored across the middle at both ends)
        for j in range(m):
            line = np.zeros(n * m)
            for k, w in enumerate((-1.0, 3.0, -3.0, 1.0)):
                r = abs(i + k)
                r = r if r < n else 2 * (n - 1) - r
                line[r * m + j] += w
            lines.append(line)
    for j in range(m - 3):
        h = z[j : j + 4]
        w = np.array([1 / np.prod([h[a] - h[b] for b in range(4) if b != a]) for a in range(4)]) * (h[3] - h[0]) ** 3 / 4.5
        for i in range(n):
            line = np.zeros(n * m)
            line[i * m + j : i * m + j + 4] = 0.8 * w
            lines.append(line)
    rough = np.array(lines)
    rough = rough.T @ rough
    weight = np.ones(n * m)
    for _ in range(14):
        got = np.linalg.solve(3.0 * rough + np.diag(weight), weight * want.ravel())
        off = np.abs(got - want.ravel()) / most
        if off.max() < 1.15:
            break
        weight *= np.clip(off, 1, 4) ** 1.5
    line = Curve(nodes, got.reshape(n, m))
    return line(ALONG)


_BY_HEIGHT = Curve([z for z, *_ in LEVELS], _table().T)  # (values: a row for each height)


def inset(t, z):
    """How far in from the plan the wall is, `t` along it at the height `z`."""
    c = _BY_HEIGHT
    t, z = np.atleast_1d(np.asarray(t, float)), np.atleast_1d(np.asarray(z, float))
    i = np.clip(np.searchsorted(c.x, z) - 1, 0, len(c.h) - 1)
    f = np.clip(np.interp(t, ALONG, np.arange(len(ALONG))), 0, len(ALONG) - 1.000001)
    j = f.astype(int)
    f -= j
    y = lambda table, i: table[i, j] * (1 - f) + table[i, j + 1] * f  # noqa: E731
    h, p = c.h[i], np.clip(z, c.x[0], c.x[-1])
    y0, y1, m0, m1 = y(c.y, i), y(c.y, i + 1), y(c.m, i), y(c.m, i + 1)
    s, u = c.x[i + 1] - p, p - c.x[i]
    out = (m0 * s**3 + m1 * u**3) / (6 * h) + (y0 / h - m0 * h / 6) * s + (y1 / h - m1 * h / 6) * u
    last = (y1 - y0) / h + h * (m0 + 2 * m1) / 6
    first = (y1 - y0) / h - h * (2 * m0 + m1) / 6
    return out + np.maximum(z - c.x[-1], 0) * last + np.minimum(z - c.x[0], 0) * first


# --- The top ----------------------------------------------------------------------------------

# Along the middle: the bonnet, then the shelf inside the cabin.
TOP = Curve([(0.0, 0.56), (0.030, 0.650), (0.045, 0.692), (0.060, 0.725), (0.080, 0.758), (0.105, 0.783), (0.14, 0.805), (0.20, 0.837), (0.30, 0.880), (0.40, 0.915), (0.50, 0.945), (0.60, 0.971), (0.70, 0.993), (0.80, 1.009), (0.88, 1.016), (0.96, 1.013), (1.05, 0.998), (1.20, 0.978), (1.50, 0.972), (2.10, 0.975), (2.60, 0.990), (3.00, 0.998), (3.40, 0.990), (3.70, 0.950), (3.95, 0.880)])
CROWN = Curve([(0.0, 0.05), (0.30, 0.065), (0.60, 0.085), (0.85, 0.105), (1.00, 0.070), (1.20, 0.03), (1.60, 0.0), (4.0, 0.0)], flat=True)
# The bonnet's front edge in plan (across, how far back).
BROWS = Curve([(-0.32, 0.036), (-0.20, 0.015), (-0.10, 0.004), (0.0, 0.0), (0.10, 0.004), (0.20, 0.015), (0.32, 0.036), (0.42, 0.066), (0.51, 0.108), (0.60, 0.165), (0.70, 0.245), (0.80, 0.34)])
# Its raised middle: where its edge runs (x, a), and how high it stands there.
RIDGE = Curve([(0.18, 0.300), (0.40, 0.350), (0.60, 0.380), (0.86, 0.405), (1.05, 0.415)])
RAISED = Curve([(0.16, 0.0), (0.30, 0.003), (0.50, 0.007), (0.72, 0.009), (0.90, 0.007), (1.00, 0.0), (1.20, 0.0)], flat=True)


def lead(x, a):
    """How far a place on the bonnet is behind its front edge."""
    return x - BROWS(np.abs(a)) * (1 - smooth((x - 0.20) / 0.80))


def top(x, a):
    return TOP(lead(x, a)) - CROWN(x) * a * a


def ridge(x, a):
    """How far the bonnet falls beside its raised middle, folded along `RIDGE`."""
    u = np.abs(a) - RIDGE(x)
    return fall(u, RAISED(x), 0.024) * (1 - 0.7 * smooth((u - 0.03) / 0.24)) * (x > 0.12) * (x < 1.1)


# --- The cabin --------------------------------------------------------------------------------

ROOF = Curve([(0.85, 0.915), (0.95, 0.975), (1.00, 1.004), (1.10, 1.062), (1.20, 1.118), (1.30, 1.173), (1.40, 1.226), (1.50, 1.277), (1.60, 1.324), (1.70, 1.366), (1.80, 1.400), (1.90, 1.423), (2.00, 1.438), (2.15, 1.451), (2.30, 1.455), (2.45, 1.452), (2.60, 1.443), (2.80, 1.422), (3.00, 1.395), (3.20, 1.366), (3.35, 1.346), (3.50, 1.328), (3.70, 1.300)])
BOW = Curve([(1.00, 0.275), (1.30, 0.235), (1.60, 0.165), (1.80, 0.120), (2.00, 0.04), (2.20, 0.0), (3.00, 0.0)], flat=True)  # (the windscreen in plan)
ARCH = Curve([(1.00, 0.0), (1.40, 0.020), (1.75, 0.036), (2.10, 0.046), (2.60, 0.050), (3.20, 0.055), (3.60, 0.06)], flat=True)
WAIST = 1.0  # the height `FOOT` is given at
FOOT = Curve([(1.00, 0.765), (1.25, 0.784), (1.60, 0.790), (2.00, 0.785), (2.40, 0.768), (2.70, 0.753), (3.00, 0.738), (3.25, 0.722), (3.50, 0.699), (3.70, 0.674), (3.85, 0.650)])
LEAN = Curve([(1.00, 0.44), (1.50, 0.425), (2.00, 0.415), (2.50, 0.420), (2.90, 0.455), (3.20, 0.525), (3.50, 0.585), (3.80, 0.61)])
# The tailgate's glass along the middle (height, x), and in plan.
GLASS = Curve([(0.80, 3.88), (0.95, 3.87), (1.02, 3.853), (1.06, 3.823), (1.12, 3.752), (1.18, 3.678), (1.25, 3.585), (1.32, 3.485), (1.42, 3.33)])


def roof(x, a):
    a = np.abs(a)
    return ROOF(x - BOW(x) * a * a) - ARCH(x) * a * a - 0.16 * smooth((x - 1.5) / 0.5) * a**4


def glass(x, z):
    """The cabin's half-width."""
    u = np.clip((z - WAIST) / 0.38, 0, 1)
    return FOOT(x) - LEAN(x) * np.maximum(z - WAIST, 0) + 0.020 * (1 - np.exp(np.minimum(z - WAIST, 0) / 0.05)) + 0.050 * u * (1 - u)


def tailgate(a, z):
    a = np.abs(a)
    return GLASS(z) - 0.16 * a * a - 0.25 * a**4


# The band from lamp to lamp under the glass: its upper face (across), its rear face in plan, its
# lower edge seen from behind (across, height), its section.
BAND_TOP = Curve([(-0.2, 1.054), (0.0, 1.054), (0.30, 1.055), (0.52, 1.058), (0.64, 1.055), (0.75, 1.04)])
BAND = Curve([(-0.30, 3.904), (-0.15, 3.916), (0.0, 3.920), (0.15, 3.916), (0.30, 3.904), (0.45, 3.882), (0.54, 3.860), (0.62, 3.826), (0.68, 3.785), (0.72, 3.738), (0.76, 3.66)])
BAND_LEAN = Curve([(0.78, 0.030), (0.86, 0.012), (0.93, 0.002), (0.98, 0.0), (1.02, 0.006), (1.05, 0.020), (1.08, 0.045)])


# Its lower edge, seen from behind, and how far the lid falls back under it.
BAND_LOW = Curve([(-0.25, 0.921), (-0.12, 0.922), (0.0, 0.922), (0.12, 0.922), (0.25, 0.921), (0.33, 0.908), (0.42, 0.876), (0.50, 0.859), (0.56, 0.856), (0.63, 0.869), (0.71, 0.892), (0.80, 0.93)])


def band(a, z):
    """(Under its lower edge the face turns in to meet the lid soon: one narrow shadow, no wide
    face near the upright.)"""
    a = np.abs(a)
    under = 0.010 * np.logaddexp(0, (BAND_LOW(a) - z) / 0.010) * (1 - smooth((a - 0.52) / 0.12))
    return BAND(a) - BAND_LEAN(z) - 0.9 * under


# --- The folds --------------------------------------------------------------------------------

# Along the side: the door's crease, from the head lamp's tip to the haunch; the skirt: from its
# line on the body a shelf slants out to the blade's edge under it, the two parting into a facet
# and meeting in a point before the rear wheel; how far out the blade stands.
CREASE = Curve([(0.70, 0.876), (1.00, 0.874), (1.30, 0.868), (1.70, 0.855), (2.10, 0.838), (2.57, 0.808), (2.80, 0.79)])
SKIRT = Curve([(1.10, 0.262), (1.40, 0.266), (1.80, 0.271), (2.15, 0.277), (2.35, 0.288), (2.50, 0.305), (2.65, 0.323), (2.80, 0.337), (2.95, 0.347), (3.10, 0.355)])
SPEAR = Curve([(1.10, 0.232), (1.40, 0.235), (1.80, 0.238), (2.15, 0.242), (2.35, 0.247), (2.50, 0.258), (2.65, 0.280), (2.80, 0.309), (2.95, 0.340), (3.10, 0.355)])
SKIRT_OUT = Curve([(1.10, 0.026), (1.40, 0.034), (1.80, 0.040), (2.35, 0.042), (2.65, 0.034), (2.80, 0.021), (2.94, 0.004), (3.10, 0.0)], flat=True)
# The front bumper's blade: its upper edge's height, and how far out it stands, by the place along
# the plan: its corners under the mouth's reach furthest forward.
BLADE = 0.232
BLADE_OUT = Curve([(0.0, 0.020), (0.15, 0.020), (0.30, 0.018), (0.46, 0.020), (0.54, 0.036), (0.605, 0.074), (0.67, 0.068), (0.78, 0.056), (0.92, 0.046), (1.05, 0.034), (1.20, 0.018), (1.40, 0.004), (1.60, 0.0)], flat=True)
# The mouth, seen from ahead (across, height, its corners' radius): wide above, wider still below,
# where a black duct stands at each end.
MOUTH = [(0, 0.624, 0), (0.505, 0.622, 0.035), (0.566, 0.560, 0.030), (0.567, 0.512, 0.020), (0.598, 0.468, 0.025), (0.598, 0.268, 0.025), (0.552, 0.246, 0.030), (0.430, 0.266, 0.10), (0, 0.268, 0)]
# The pocket at the bumper's corner: a bar like a brow running out to the wheel, under it the
# upright duct with the fog lamp at its foot.
POCKET = [(0.632, 0.578, 0.004), (0.750, 0.602, 0.30), (0.866, 0.612, 0.010), (0.826, 0.545, 0.030), (0.822, 0.272, 0.014), (0.708, 0.284, 0.014), (0.704, 0.545, 0.040)]
# The box of the rear corner: the haunch's shoulder, one edge from behind the door round the corner
# to under the lamp (places along the plan, height), and the upright edge falling from it (height,
# x on the outline in plan).
SHOULDER = Curve([(float(at(2.60)), 0.62), (float(at(2.80)), 0.690), (float(at(3.00)), 0.726), (float(at(3.25)), 0.750), (float(at(3.50)), 0.762), (float(at(3.70)), 0.768), (float(at(3.84)), 0.774), (float(at(3.90)), 0.790), (END - 0.62, 0.812), (END - 0.52, 0.826), (END - 0.42, 0.838), (END - 0.30, 0.848)])
SHOULDER_OUT = Curve([(float(at(2.70)), 0.0), (float(at(2.95)), 0.014), (float(at(3.20)), 0.027), (float(at(3.60)), 0.034), (float(at(3.86)), 0.032), (END - 0.66, 0.020), (END - 0.52, 0.008), (END - 0.42, 0.0)], flat=True)
CORNER = Curve([(0.30, 3.872), (0.45, 3.868), (0.60, 3.862), (0.70, 3.856), (0.80, 3.850)])
# The rear bumper's edge under the tailgate (height).
SHELF = 0.598
# The height at which its face is furthest back.
LEVEL = 0.532
# The plate's hollow in the tailgate's lid, half of it, open upwards into the band: across, height,
# the corner's radius.
HOLLOW = [(0.0, 0.960, 0.0), (0.478, 0.950, 0.01), (0.396, 0.688, 0.055), (0.0, 0.684, 0.0)]
# The fin in the pocket at the front: where it begins on the strip beside the mouth (across), its
# height.
FIN = (0.602, 0.436)


FINE_HOLLOW = rounded([*HOLLOW[1:-1], *((-b, h, r) for b, h, r in HOLLOW[-2:0:-1])])


def edge(u, over, radius):
    """An edge both of whose sides fall away from it to nothing within `over`, itself rounded a
    little: 1 on it."""
    near = lambda u: np.clip(1 - np.sqrt(u * u + radius * radius) / over, 0, 1) ** 2  # noqa: E731
    return near(u) / near(np.zeros(1))


def corner(u, over, radius):
    """`edge` where the outlines already turn, but roundly: it takes as much off the round as it
    adds on the edge, so both sides come out flat and the edge stays near its place."""
    return edge(u, over, radius) - 0.55 * np.exp(-((u / (0.62 * over)) ** 2))


def folds(t, x, a, z):
    """The drawn edges, as more inset (`Form.folded`)."""
    out = np.zeros(len(x))
    side = (x > 0.95) & (x < 3.2) & (a > 0.6)
    if side.any():
        s, h = x[side], z[side]
        u = CREASE(s) - h
        out[side] += fall(u, 0.006 * fades(s, (0.95, 1.40, 2.30, 2.66)), 0.030) * (1 - smooth((u - 0.10) / 0.60))
        out[side] -= SKIRT_OUT(s) * np.clip((SKIRT(s) - h) / np.maximum(SKIRT(s) - SPEAR(s), 0.006), 0, 1)
    nose = x < 0.75
    if nose.any():
        b, h = a[nose], z[nose]
        # (The bumper's face sweeps out to the blade's edge, under which it is upright.)
        out[nose] -= BLADE_OUT(t[nose]) * np.clip((BLADE + 0.085 - h) / 0.085, 0, 1) ** 2.2
        # (The fin: growing out of the strip beside the mouth, its upper face long, its lower short.)
        u = h - FIN[1]
        out[nose] -= 0.030 * smooth((b - FIN[0]) / 0.085) * (1 - smooth((b - 0.79) / 0.03)) * np.where(u > 0, np.clip(1 - u / 0.055, 0, 1) ** 1.5, np.clip(1 + u / 0.026, 0, 1)) * (h < 0.56)
    tail = x > 2.5
    if tail.any():
        s, b, h = t[tail], a[tail], z[tail]
        out[tail] -= SHOULDER_OUT(s) * corner(h - SHOULDER(s), 0.120, 0.016)
        out[tail] -= 0.040 * corner(s - at(CORNER(h)), 0.18, 0.007) * smooth((SHOULDER(s) - h) / 0.130) * smooth((h - 0.26) / 0.1)
        # (The face turns from up to down on one level line, not anywhere over a hand's breadth.)
        out[tail] -= 0.0035 * edge(h - LEVEL, 0.10, 0.016) * smooth((s - at(CORNER(h))) / 0.08) * (x[tail] > 3.7)
        u = h - SHELF
        out[tail] += fall(u, 0.016 * (1 - smooth((b - 0.40) / 0.30)) * (x[tail] > 3.7), 0.012) * (1 - smooth((u - 0.04) / 0.16))
        u = into(FINE_HOLLOW, b, h)
        out[tail] += fall(u, 0.008 * smooth((x[tail] - 3.7) / 0.1) * (1 - np.exp(-np.maximum(BAND_LOW(b) - h, 0) / 0.0035)), 0.0045)
        u = BAND_LOW(b) - h
        out[tail] += fall(u, (0.014 + 0.009 * smooth((b - 0.48) / 0.12)) * (1 - smooth((b - 0.60) / 0.10)) * smooth((x[tail] - 3.70) / 0.12), 0.0035) * (1 - smooth((u - 0.02) / 0.24))
    return out


# --- All together -----------------------------------------------------------------------------


def _slope(f, x, q):
    """What a height over a plane must be divided by to be a distance."""
    e = 1e-3
    return np.sqrt(1 + ((f(x + e, q) - f(x - e, q)) / (2 * e)) ** 2 + ((f(x, q + e) - f(x, q - e)) / (2 * e)) ** 2)


class Form:
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        self.edge = Curve([(0.0, 0.030), (0.45, 0.034), (0.60, 0.045), (float(at(0.30)), 0.055), (float(at(0.60)), 0.075), (float(at(0.90)), 0.110), (float(at(1.20)), 0.080), (float(at(1.60)), 0.040), (float(at(3.60)), 0.040), (END, 0.040)], flat=True)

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

    def cabin(self, p):
        x, a, z = p.T
        a = np.abs(a)
        side = (a - glass(x, z)) / _slope(glass, x, z)
        over = (z - roof(x, a)) / _slope(roof, x, a)
        back = (x - tailgate(a, z)) / _slope(tailgate, a, z)
        up = meet(side, over, np.interp(x, (1.1, 1.5, 2.0, 3.0, 3.4), (0.030, 0.045, 0.070, 0.070, 0.055)))
        up = meet(up, back, 0.045)
        return np.maximum(np.maximum(up, 0.85 - x), np.interp(x, (1.2, 1.5, 3.5, 3.7), (0.93, 0.82, 0.80, 0.90)) - z)  # (its front end and its foot are inside the body)

    def band(self, p):
        x, a, z = p.T
        a = np.abs(a)
        back = (x - band(a, z)) / _slope(band, a, z)
        side = a - glass(x, z) - 0.004
        out = meet(back, side, 0.060)
        out = meet(out, z - BAND_TOP(a), np.interp(a, (0.42, 0.64), (0.016, 0.055)))
        return np.maximum(np.maximum(out, 0.72 - z), 3.30 - x)

    def __call__(self, p):
        x = p[:, 0]
        fill = np.interp(x, (0.9, 1.2, 1.5, 2.6, 3.0, 3.6), (0.015, 0.02, 0.05, 0.05, 0.06, 0.05))
        out = join(self.body(p), self.cabin(p), fill)
        rear = x > 3.05
        if rear.any():
            out = out.copy()
            out[rear] = join(out[rear], self.band(p[rear]), 0.012)
        return out

    def onto(self, p, times=7):
        """Points moved to the surface, straight along its slope."""
        p = p.copy()
        e = 2e-4
        for _ in range(times):
            v = self(p)
            g = np.stack([(self(p + d) - self(p - d)) / (2 * e) for d in np.eye(3) * e], axis=1)
            step = (v / np.maximum((g * g).sum(1), 0.2))[:, None] * g
            size = np.linalg.norm(step, axis=1)
            p -= step * np.minimum(1, 0.04 / np.maximum(size, 1e-9))[:, None]
        return p

    def folded(self, points, normals):
        """The sheet's points with the drawn edges folded in."""
        x, a, z = points.T
        _, t = outside(x, a)
        n = on_plan(t)[1]
        level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
        out = points.copy()
        out[:, :2] -= n * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1) * (folds(t, x, np.abs(a), z) * level)[:, None]
        out[:, 2] -= ridge(x, a) * np.clip(2 * normals[:, 2], 0, 1)
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, body or cabin, whichever is further out."""
        x, z = (np.asarray(v, float) for v in np.broadcast_arrays(x, z))
        t = at(x)
        q, n = on_plan(t)
        body = q[..., 1] - inset(np.ravel(t), np.ravel(z)).reshape(np.shape(x))
        return np.where(z > 1.0, glass(x, z), np.maximum(body, np.where(z > 0.9, glass(x, z), 0)))

    def round(self, t, z):
        """The wall's points `t` along the plan at the heights `z`."""
        q, n = on_plan(t)
        p = q - n * inset(t, z)[:, None]
        return np.stack([p[:, 0], p[:, 1], z], axis=1)
