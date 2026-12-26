"""Smooth curves and corners a body's shape is said with (`<car>_form.py`; see "A body of
one sheet" in CLAUDE.md). Functions take arrays."""

import numpy as np


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * t * (t * (6 * t - 15) + 10)


def spline(x, y):
    """The second derivatives of a natural cubic spline through `y` (by row) at `x`."""
    h, n = np.diff(x), len(x)
    a, b = np.eye(n), np.zeros_like(y)
    for i in range(1, n - 1):
        a[i, i - 1 : i + 2] = h[i - 1], 2 * (h[i - 1] + h[i]), h[i]
        b[i] = 6 * ((y[i + 1] - y[i]) / h[i] - (y[i] - y[i - 1]) / h[i - 1])
    return np.linalg.solve(a, b)


class Curve:
    """A smooth line through few points (a natural cubic spline), straight on beyond them, or
    level (`flat`). With rows of values, several at once."""

    def __init__(self, points, values=None, flat=False):
        if values is None:
            x, y = np.array(points, float).T
        else:
            x, y = np.array(points, float), np.array(values, float)
        self.x, self.y, self.flat = x, y, flat
        self.h, self.m = np.diff(x), spline(x, y)

    def __call__(self, q):
        q = np.asarray(q, float)
        i = np.clip(np.searchsorted(self.x, q) - 1, 0, len(self.h) - 1)
        x, y, m = self.x, self.y, self.m
        some = (slice(None),) * q.ndim + (None,) * (y.ndim - 1)
        h = self.h[i][some]
        p = np.clip(q, x[0], x[-1])
        s, t = (x[i + 1] - p)[some], (p - x[i])[some]
        out = (m[i] * s**3 + m[i + 1] * t**3) / (6 * h) + (y[i] / h - m[i] * h / 6) * s + (y[i + 1] / h - m[i + 1] * h / 6) * t
        if self.flat:
            return out
        first = (y[1] - y[0]) / self.h[0] - self.h[0] * (2 * m[0] + m[1]) / 6
        last = (y[-1] - y[-2]) / self.h[-1] + self.h[-1] * (m[-2] + 2 * m[-1]) / 6
        return out + np.minimum(q - x[0], 0)[some] * first + np.maximum(q - x[-1], 0)[some] * last


def meet(f, g, k):
    """The larger of two distances, rounded over `k` where they cross: two surfaces' corner."""
    h = np.clip(1 - np.abs(f - g) / k, 0, 1)
    return np.maximum(f, g) + h**3 * k / 6


def join(f, g, k):
    """The smaller of two distances, the valley between filled over `k`."""
    return -meet(-f, -g, k)


def fades(x, ends):
    a, b, c, d = ends
    return smooth((x - a) / (b - a)) * (1 - smooth((x - c) / (d - c)))


def fall(u, deep, over):
    """A fold: nothing before the line, behind it `deep` in, sharply at first."""
    return np.where(u > 0, deep * (1 - np.exp(-np.maximum(u, 0) / over)), 0.0)


def into(outline, a, z):
    """How far a place on the nose, seen from ahead, is inside a closed outline (outside:
    negative)."""
    line = np.array(outline)[:, :2]
    line = np.concatenate([line, line[:1]])
    q = np.stack([a, z], axis=-1)
    d, way = q[:, None] - line[None, :-1], np.diff(line, axis=0)
    t = np.clip((d * way).sum(-1) / (way * way).sum(-1), 0, 1)
    off = np.linalg.norm(d - t[..., None] * way, axis=2).min(axis=1)
    y0, y1, x0, x1 = line[:-1, 1], line[1:, 1], line[:-1, 0], line[1:, 0]
    level = (y0 > z[:, None]) != (y1 > z[:, None])
    beyond = a[:, None] < x0 + (z[:, None] - y0) / np.where(y1 == y0, 1, y1 - y0) * (x1 - x0)
    return off * np.where((level & beyond).sum(1) % 2, 1.0, -1.0)


def rounded(points):
    """An outline of corners (x, y, radius) as a fine closed line."""
    out, n = [], len(points)
    for i, (x, y, r) in enumerate(points):
        p = np.array((x, y))
        a, b = (np.array(points[k % n][:2]) - p for k in (i - 1, i + 1))
        a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
        half = np.arccos(np.clip(a @ b, -1, 1)) / 2
        m = p + (a + b) / np.linalg.norm(a + b) * r / np.sin(half)
        s, e = p + a * r / np.tan(half) - m, p + b * r / np.tan(half) - m
        w = np.pi - 2 * half
        out += [m + (s * np.sin(w - t) + e * np.sin(t)) / np.sin(w) for t in np.linspace(0, w, 7)]
    return np.array(out)


def slope(f, x, q):
    """What a height over a plane must be divided by to be a distance."""
    e = 1e-3
    return np.sqrt(1 + ((f(x + e, q) - f(x - e, q)) / (2 * e)) ** 2 + ((f(x, q + e) - f(x, q - e)) / (2 * e)) ** 2)


class Line:
    """A smooth line in plan from the car's middle ahead to its middle behind (`closed`), or to
    where it ends."""

    def __init__(self, points, closed=True, count=900):
        p = np.array(points, float)
        tail = [p[-2:-4:-1] * [1, -1]] if closed else []
        p = np.concatenate([p[2:0:-1] * [1, -1], p, *tail])
        s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])
        self.points = p = Curve(s, p)(np.linspace(s[2], s[-3] if closed else s[-1], count))
        self.way = np.diff(p, axis=0)
        self.size = np.linalg.norm(self.way, axis=1)
        self.along = np.concatenate([[0], np.cumsum(self.size)])
        out = np.gradient(p, axis=0)
        out /= np.linalg.norm(out, axis=1)[:, None]
        self.out = np.stack([-out[:, 1], out[:, 0]], axis=1)
        self.end = float(self.along[-1])

    def on(self, t):
        """The line's point `t` metres along it, and the way out there."""
        return tuple(np.stack([np.interp(t, self.along, v[:, k]) for k in (0, 1)], axis=-1) for v in (self.points, self.out))

    def at(self, x, out, ends):
        """How far along the line the side is at `x`: where it is further out than `out`, between
        two `ends`."""
        p = self.points
        side = (p[:, 1] > out) & (p[:, 0] > ends[0]) & (p[:, 0] < ends[1])
        return np.interp(x, p[side, 0], self.along[side])

    def outside(self, x, a):
        """How far a point is outside the line, and where along it is nearest."""
        q = np.stack(np.broadcast_arrays(x, np.abs(a)), axis=-1)
        coarse = np.linalg.norm(q[:, None] - self.points[None, ::12], axis=2).argmin(axis=1) * 12
        near = np.clip(coarse[:, None] + np.arange(-14, 14), 0, len(self.way) - 1)
        d = q[:, None] - self.points[near]
        way = self.way[near]
        t = np.clip((d * way).sum(-1) / self.size[near] ** 2, 0, 1)
        far = np.linalg.norm(d - t[..., None] * way, axis=2)
        k = far.argmin(axis=1)
        i = np.arange(len(q))
        n = near[i, k]
        off = (d - t[..., None] * way)[i, k]
        sign = np.sign(self.way[n, 0] * off[:, 1] - self.way[n, 1] * off[:, 0])
        return far[i, k] * sign, self.along[n] + t[i, k] * self.size[n]


def leaning(inset, off, t, z):
    """How far outside a wall is a point `off` outside the plan at `t`, `z` high: the wall stands
    `inset(t, z)` inside the plan, so it leans."""
    e = 1e-3
    steep = (inset(t, z + e) - inset(t, z - e)) / (2 * e)
    return (off + inset(t, z)) / np.sqrt(1 + np.minimum(steep**2, 9))


def raked(off, lean, u, low, over):
    """How far outside a face is a point `off` outside its foot's line and `u` over it: the face goes
    `lean` in for each metre up, below its foot `low`, rounded over `over`."""
    out = off + lean * u - (low - lean) * over * np.logaddexp(0, -u / over)
    return out / np.sqrt(1 + np.where(u > 0, lean, low) ** 2)


def folded(points, normals, way, deep, down=0.0):
    """The sheet's points moved `deep` in against the way out in plan (`way`, for the right side) where
    the sheet stands upright, and `down` where it lies."""
    a = points[:, 1]
    level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
    out = points.copy()
    out[:, :2] -= way * np.stack([np.ones(len(a)), np.where(a < 0, -1, 1)], 1) * (deep * level)[:, None]
    out[:, 2] -= down
    out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
    return out


class Shape:
    """A body's shape: a car's own is a function of points (x, a, z), their distance outside it."""

    WIDEST = 1.0  # further out than the car is anywhere (m)

    def beside(self, x, z):
        """The side's half-width at `x` and `z`, found on the shape from outside."""
        x, z = np.broadcast_arrays(np.asarray(x, float), np.asarray(z, float))
        like, x, z = x.shape, x.ravel(), z.ravel()
        near, far = np.full(len(x), self.WIDEST), np.full(len(x), 0.30)
        for _ in range(26):
            half = (near + far) / 2
            inside = self(np.stack([x, half, z], axis=1)) <= 0
            near, far = np.where(inside, near, half), np.where(inside, half, far)
        return ((near + far) / 2).reshape(like)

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
