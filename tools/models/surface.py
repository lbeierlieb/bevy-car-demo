"""A body as one smooth sheet draped over the car, cut along drawn lines: for a car whose
looks are its surfaces (the Shrike).

The other scripts loft straight-edged bands; here the right half is a bicubic B-spline
through a net of points (`Sheet`): rows across the car (the first along the front bumper's
lower edge, on over the bonnet and roof, the last along the rear bumper's lower edge),
columns from the middle outwards and down to the sill. Its curvature is continuous
everywhere, so highlights run clean over wings, haunches and roof. At the car's corners the
rows fan into the wheel openings, where the cuts hide the net's folded corners.

Every edge one sees (glass, shut lines, arches, lamps, intakes) is a line drawn in a view
(`Sheet.trace`), put onto the sheet and made an edge of the mesh (`Skin.cut`): the sheet is
triangulated with all the lines as constraints (`Skin.triangles`), each region going to the
piece and tone the car's script says. A region may be sunk or raised (`Skin.press`), so
intakes and lamps have real depth. The corners are shared by all pieces, as `car.weld`
wants its skin.

Building coordinates as in the car scripts: (x behind the nose, a across to the right, z up).
"""

import math
import sys

import car
import numpy as np
from mathutils import Vector, geometry, kdtree


def curve(points, step, closed=False, turn=19):
    """A smooth line through 2D `points` (centripetal Catmull-Rom), resampled at most
    `step` apart, nearer where it bends (`turn` degrees from corner to corner). A point
    given as (x, y, 0) is a corner: the line breaks there."""
    corner = [len(p) > 2 for p in points]
    pts = [np.array(p[:2], float) for p in points]
    n = len(pts)
    runs = []
    if closed:
        marks = [i for i in range(n) if corner[i]]
        if not marks:
            runs.append((pts + [pts[0]], True))
        else:
            for a, b in zip(marks, marks[1:] + [marks[0] + n]):
                runs.append(([pts[i % n] for i in range(a, b + 1)], False))
    else:
        marks = [0] + [i for i in range(1, n - 1) if corner[i]] + [n - 1]
        runs = [(pts[a : b + 1], False) for a, b in zip(marks, marks[1:])]
    out = []
    for run, loop in runs:
        if loop:
            run = [run[-2]] + run + [run[1]]
        else:
            run = [2 * run[0] - run[1]] + run + [2 * run[-1] - run[-2]]
        dense = []
        for i in range(1, len(run) - 2):
            p = run[i - 1 : i + 3]
            t = [0.0]
            for q, r in zip(p, p[1:]):
                t.append(t[-1] + max(np.linalg.norm(r - q), 1e-9) ** 0.5)
            for k in range(24):
                s = t[1] + (t[2] - t[1]) * k / 24
                a = [((t[j + 1] - s) * p[j] + (s - t[j]) * p[j + 1]) / (t[j + 1] - t[j]) for j in range(3)]
                b = [((t[j + 2] - s) * a[j] + (s - t[j]) * a[j + 1]) / (t[j + 2] - t[j]) for j in range(2)]
                dense.append(((t[2] - s) * b[0] + (s - t[1]) * b[1]) / (t[2] - t[1]))
        dense.append(run[-2])
        dense = np.array(dense)
        along = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(dense, axis=0), axis=1))])
        # Spacing by length and bend together.
        way = np.diff(dense, axis=0)
        bend = np.zeros(len(dense))
        a, b = way[:-1], way[1:]
        bend[1:-1] = np.degrees(np.abs(np.arctan2(a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0], (a * b).sum(axis=1))))
        size = along / step + np.cumsum(bend) / turn
        m = max(1, round(size[-1]))
        at = np.interp(np.linspace(0, size[-1], m + 1), size, along)
        even = np.stack([np.interp(at, along, dense[:, c]) for c in (0, 1)], axis=1)
        out += [tuple(p) for p in (even if not out else even[1:])]
    if closed:
        out.pop()
    return out


def filleted(points, step, closed=False, turn=20):
    """A polygon's outline with round corners: `points` (x, y, radius); sampled as `curve`
    does, about `step` apart on the straights, `turn` degrees round the corners."""
    n = len(points)
    out = []
    for i, (x, y, r) in enumerate(points):
        p = np.array((x, y), float)
        if r <= 0 or (not closed and i in (0, n - 1)):
            out.append(tuple(p))
            continue
        a, b = (np.array(points[k % n][:2], float) - p for k in (i - 1, i + 1))
        a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
        half = math.acos(max(-1, min(1, float(a @ b)))) / 2
        middle = p + (a + b) / np.linalg.norm(a + b) * r / math.sin(half)
        start, end = p + a * r / math.tan(half) - middle, p + b * r / math.tan(half) - middle
        whole = math.pi - 2 * half
        m = max(2, round(math.degrees(whole) / turn))
        for j in range(m + 1):  # (along the arc, between its ends' directions)
            t = whole * j / m
            out.append(tuple(middle + (start * math.sin(whole - t) + end * math.sin(t)) / math.sin(whole)))
    ends = out + ([out[0]] if closed else [])
    even = []
    for p, q in zip(ends, ends[1:]):
        k = max(1, round(math.dist(p, q) / step))
        even += [(lerp(p[0], q[0], j / k), lerp(p[1], q[1], j / k)) for j in range(k)]
    return even if closed else [*even, out[-1]]


def lerp(a, b, t):
    return a + (b - a) * t


def ellipse(cx, cy, rx, ry, turn=0.0, n=24, power=2.0):
    """A (super)ellipse turned by `turn` degrees."""
    out = []
    c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
    for i in range(n):
        t = 2 * math.pi * i / n
        u = rx * math.copysign(abs(math.cos(t)) ** (2 / power), math.cos(t))
        v = ry * math.copysign(abs(math.sin(t)) ** (2 / power), math.sin(t))
        out.append((cx + u * c - v * s, cy + u * s + v * c))
    return out


def inset(polygon, d):
    """A closed 2D polygon's outline moved in by `d` (out if negative), corner by corner."""
    n = len(polygon)
    area = sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(polygon, polygon[1:] + polygon[:1]))
    sign = 1 if area > 0 else -1
    out = []
    for i in range(n):
        p, q, r = (np.array(polygon[k % n][:2], float) for k in (i - 1, i, i + 1))
        e, f = (q - p) / max(np.linalg.norm(q - p), 1e-9), (r - q) / max(np.linalg.norm(r - q), 1e-9)
        ne, nf = np.array([-e[1], e[0]]) * sign, np.array([-f[1], f[0]]) * sign
        m = ne + nf
        out.append(tuple(q + m * d / max(m.dot(ne), 0.35)))
    return out


def pressed(depth, way):
    """How to press a region: `depth` along `way`."""
    return lambda points, places, normals: points + np.array(way, float) * depth


def half_inset(line, by):
    """An open outline whose ends lie on the middle, drawn in by `by`."""
    k = 0 if line[0][0] == line[-1][0] == 0 else 1  # (which coordinate runs across)
    whole = [tuple(p[:2]) for p in line]
    mirror = [(-x, y) if k == 0 else (x, -y) for x, y in whole[-2:0:-1]]
    return inset(whole + mirror, by)[: len(whole)]


def fair(rows, most=0.004, strength=0.5):
    """The net `rows` with its small unevenness taken out: moved to where the third
    differences along and across it are least, no point (much) further than `most` metres
    (one for all, or an array by row and column) from its place, so the shape and its meant bends stay. For a net typed from
    measurements, whose errors of a few mm would ripple."""
    want = np.array(rows, float)
    n, m = want.shape[:2]
    at = lambda i, j: i * m + j  # noqa: E731
    step = (-1.0, 3.0, -3.0, 1.0)
    out = np.empty_like(want)
    weight = np.ones((n, m))
    for _ in range(12):
        for c in range(3):
            lines = []
            for i in range(n):
                for j in range(-2, m - 3):  # (mirrored across the middle)
                    line = np.zeros(n * m)
                    for k, w in enumerate(step):
                        line[at(i, abs(j + k))] += w * (-1 if c == 1 and j + k < 0 else 1)
                    lines.append(line)
            for j in range(m):
                for i in range(n - 3):
                    line = np.zeros(n * m)
                    for k, w in enumerate(step):
                        line[at(i + k, j)] += w
                    lines.append(line)
            a = np.array(lines)
            hold = weight.ravel() + (1e6 * (np.arange(n * m) % m == 0) if c == 1 else 0)
            out[..., c] = np.linalg.solve(strength * a.T @ a + np.diag(hold), hold * want[..., c].ravel()).reshape(n, m)
        off = np.linalg.norm(out - want, axis=2) / most
        if off.max() < 1.1:
            break
        weight *= np.clip(off, 1, 4) ** 1.5
    return out


def inside(polygon, p):
    x, y = p
    hit = False
    for (x0, y0), (x1, y1) in zip(polygon, polygon[1:] + polygon[:1]):
        if (y0 > y) != (y1 > y) and x < x0 + (y - y0) / (y1 - y0) * (x1 - x0):
            hit = not hit
    return hit


# Views to draw lines in: (right, up, towards the viewer), each on (x, a, z).
SIDE = ((1, 0, 0), (0, 0, 1), (0, 1, 0))  # (x, z)
TOP = ((1, 0, 0), (0, 1, 0), (0, 0, 1))  # (x, a)
FRONT = ((0, 1, 0), (0, 0, 1), (-1, 0, 0))  # (a, z)
REAR = ((0, 1, 0), (0, 0, 1), (1, 0, 0))  # (a, z)


class Sheet:
    def __init__(self, rows, mods=(), fit=1, form=None, fine=3):
        """`rows`: the net, each row the same count of (x, a, z), the first point on the
        middle. The sheet passes through them but for a little rounding (`fit` times
        drawn closer). `mods`: functions (points, normals) -> points bending it after.
        `form` (points, places) -> points lays the net, `fine` times as close, onto a shape
        said by formulas (`vireo_form.py`): the rows then only say where its lines run.
        Places go on counting the rows given."""
        self.net = np.array(rows, float)
        self.fine = 1
        given = self.net.shape[:2]
        if form:
            base = Sheet(rows, fit=fit)
            u, v = (np.linspace(0, k - 1, (k - 1) * fine + 1) for k in given)
            places = np.array([(a, b) for a in u for b in v])
            self.net = form(base(places), places).reshape(len(u), len(v), 3)
            self.net[:, 0, 1] = 0.0
            self.fine = fine
        self.mods = list(mods)
        self.shape = self.net.shape[:2]
        target = self.net.copy()
        grid = np.array([(i, j) for i in range(self.shape[0]) for j in range(self.shape[1])], float)
        for _ in range(fit):
            self._pad()
            self.net += target - self._raw(grid).reshape(target.shape)
        self._pad()
        self.within, self.shape = self.shape, given
        n, m = given
        self.us, self.vs = np.linspace(0, n - 1, (n - 1) * 8 + 1), np.linspace(0, m - 1, (m - 1) * 8 + 1)
        self.table = np.array([(u, v) for u in self.us for v in self.vs])
        self.points = self(self.table)
        self.normals = self.normal(self.table)

    def _pad(self):
        p = self.net
        left = p[:, 1:2] * np.array([1, -1, 1])  # mirrored across the middle
        p = np.concatenate([left, p, 2 * p[:, -1:] - p[:, -2:-1]], axis=1)
        self.padded = np.concatenate([2 * p[:1] - p[1:2], p, 2 * p[-1:] - p[-2:-1]], axis=0)

    def _raw(self, uv):
        uv = uv * self.fine if hasattr(self, "within") else uv  # (while fitting: the net's own)
        n, m = getattr(self, "within", self.shape)
        out = np.zeros((len(uv), 3))
        iu = np.clip(np.floor(uv[:, 0]).astype(int), 0, n - 2)
        iv = np.clip(np.floor(uv[:, 1]).astype(int), 0, m - 2)
        basis = lambda t: ((1 - t) ** 3 / 6, (3 * t**3 - 6 * t**2 + 4) / 6, (-3 * t**3 + 3 * t**2 + 3 * t + 1) / 6, t**3 / 6)  # noqa: E731
        bu, bv = basis(uv[:, 0] - iu), basis(uv[:, 1] - iv)
        for i in range(4):
            for j in range(4):
                out += (bu[i] * bv[j])[:, None] * self.padded[iu + i, iv + j]
        return out

    def _raw_normal(self, uv, f):
        e = 1e-3
        n = np.cross(f(uv + [e, 0]) - f(uv - [e, 0]), f(uv + [0, e]) - f(uv - [0, e]))
        # (x runs back, a right, z up: this order points out.)
        return n / np.maximum(np.linalg.norm(n, axis=1), 1e-12)[:, None]

    def __call__(self, uv):
        uv = np.atleast_2d(np.array(uv, float))
        p = self._raw(uv)
        if self.mods:
            n = self._raw_normal(uv, self._raw)
            for mod in self.mods:
                p = mod(p, n)
        return p

    def normal(self, uv):
        return self._raw_normal(np.atleast_2d(np.array(uv, float)), self)

    def trace(self, view, line, near=None):
        """The sheet's (u, v) places of the points of `line`, drawn in `view`: where a ray
        from the viewer meets the sheet's side facing it (the outermost); `near` (x range)
        keeps to a part of the car."""
        r, up, out = (np.array(d, float) for d in view)
        flat = np.stack([self.points @ r, self.points @ up], axis=1)
        deep = self.points @ out
        ok = self.normals @ out > 0.02
        if near:
            ok &= (self.points[:, 0] > near[0]) & (self.points[:, 0] < near[1])
        top = np.array(self.shape) - 1.0
        want = np.array([q[:2] for q in line], float)
        uv = np.empty((len(want), 2))
        for i, q in enumerate(want):
            d = np.linalg.norm(flat - q, axis=1) + np.where(ok, 0, 9)
            # Among the samples near the ray, the outermost.
            close = d < d.min() + 0.03
            uv[i] = self.table[np.where(close, d - 0.3 * (deep - deep[close].max()), 99).argmin()]
        # (All together, each until it has arrived.)
        e, go = 1e-4, np.arange(len(want))
        for _ in range(30):
            at = uv[go]
            s = self(np.concatenate([at, at + [e, 0], at + [0, e]])).reshape(3, len(go), 3)
            seen = np.stack([s @ r, s @ up], axis=-1)
            f = seen[0] - want[go]
            j = np.stack([(seen[1] - seen[0]) / e, (seen[2] - seen[0]) / e], axis=-1)
            step = (np.linalg.pinv(j) @ -f[..., None])[..., 0]
            size = np.abs(step).max(axis=1)
            uv[go] = np.clip(at + step * np.minimum(1, 0.6 / np.maximum(size, 1e-9))[:, None], 0, top)
            go = go[size >= 1e-7]
            if not len(go):
                break
        # (On the middle exactly: a hair off it leaves a sliver there.)
        return [(float(u), float(v) if v > 1e-3 else 0.0) for u, v in uv]


class Fold:
    """A `mods` entry: the sheet pushed out along a line drawn in `view`, so that it folds
    there. The B-spline alone rounds everything over some two spaces of its net: an edge
    that turns within a centimetre or two needs this, or rows that close together."""

    def __init__(self, view, line, way, height, above, below, ends):
        """`line`: points in the view, from left to right. `way`: the push, `height` far on
        the line, falling to nothing `above` and `below` it. `ends`: along the view's right,
        where it begins, is whole, and fades out again."""
        self.view = tuple(np.array(d, float) for d in view)
        self.line, self.way = np.array(line, float), np.array(way, float)
        self.height, self.above, self.below, self.ends = height, above, below, ends

    def __call__(self, points, normals):
        right, up, out = self.view
        along = points @ right
        off = points @ up - np.interp(along, self.line[:, 0], self.line[:, 1])
        near = np.clip(1 - np.where(off > 0, off / self.above, -off / self.below), 0, 1) ** 2
        near *= np.interp(along, self.ends, (0, 1, 1, 0)) * np.clip(2 * (normals @ out), 0, 1)
        return points + self.height * near[:, None] * self.way


class Step:
    """A `mods` entry: a region raised (or sunk) behind an edge of its own, a bonnet's panel
    say: from the line `foot` to the line `ridge` inside it, both drawn in `view`, open or
    not, the sheet rises along its normal, and further in the rise fades out within `fade`
    metres (0: the whole region is raised)."""

    def __init__(self, view, foot, ridge, height, fade=0.0):
        """`height`: metres, or (place along the view's right, metres) to interpolate."""
        self.view = tuple(np.array(d, float) for d in view)
        self.foot, self.ridge = (np.array(curve(line, 0.02)) for line in (foot, ridge))
        self.height, self.fade = height, fade

    @staticmethod
    def _off(line, q):
        """How far each point is from the line, and whether it is on its right hand."""
        a, way = line[:-1], np.diff(line, axis=0)
        d = q[:, None] - a[None]
        t = np.clip((d * way).sum(-1) / (way * way).sum(-1), 0, 1)
        far = np.linalg.norm(d - t[..., None] * way, axis=2)
        near = far.argmin(axis=1)
        rows = np.arange(len(q))
        side = way[near, 0] * d[rows, near, 1] - way[near, 1] * d[rows, near, 0]
        return far[rows, near], side

    def __call__(self, points, normals):
        right, up, out = self.view
        q = np.stack([points @ right, points @ up], axis=1)
        q[:, 1] = np.abs(q[:, 1]) if abs(up[1]) else q[:, 1]
        f, side = self._off(self.foot, q)
        g, beyond = self._off(self.ridge, q)
        turn = np.sign(self._off(self.foot, self.ridge[len(self.ridge) // 2][None])[1][0])  # (inwards)
        t = np.where(beyond * turn > 0, 1.0, f / np.maximum(f + g, 1e-9))
        t = np.where(side * turn > 0, t, 0.0)
        t = 0.7 * t + 0.3 * t * t * (3 - 2 * t)  # (nearly straight: it folds at both lines)
        if self.fade:
            t = t * np.where(beyond * turn > 0, np.clip(1 - g / self.fade, 0, 1) ** 2, 1.0)
        high = self.height if np.isscalar(self.height) else np.interp(q[:, 0], *np.array(self.height, float).T)
        return points + (high * t * np.clip(2 * (normals @ out) + 0.6, 0, 1))[:, None] * normals


class Skin:
    """The sheet's mesh: lines cut into it (`cut`), regions pressed in or out (`press`)."""

    def __init__(self, sheet, most, turn):
        """`most`, `turn`: how fine the mesh is, two corners' distance on the flat (metres)
        and the sheet's turn between them (degrees)."""
        self.sheet, self.most, self.turn = sheet, most, turn
        self.lines = []  # (places, closed)
        self.regions = {}
        self.presses = []
        self.bare = []
        self.rough = lambda uv: 1.0
        self.lattice = None  # places all taken as corners (but by a line), instead of thinned ones
        n, m = sheet.shape
        # The plane it is triangulated in: the sheet's (u, v) stretched to about its size.
        p = sheet(np.array([(u, v) for u in range(n) for v in range(m)])).reshape(n, m, 3)
        du = np.linalg.norm(np.diff(p, axis=0), axis=2)
        dv = np.linalg.norm(np.diff(p, axis=1), axis=2)
        self.U = np.concatenate([[0], np.cumsum(du[:, : m * 2 // 3].mean(axis=1))])
        self.V = np.concatenate([[0], np.cumsum(dv.mean(axis=0))])

    def flat(self, uv):
        n, m = self.sheet.shape
        return (float(np.interp(uv[0], range(n), self.U)), float(np.interp(uv[1], range(m), self.V)))

    def unflat(self, p):
        n, m = self.sheet.shape
        return (float(np.interp(p[0], self.U, range(n))), float(np.interp(p[1], self.V, range(m))))

    def cut(self, name, places, closed=True):
        """A line (sheet places) made an edge of the mesh; a closed one's region is
        `name`'s for `within`."""
        self.lines.append((list(places), closed))
        if closed:
            self.regions[name] = [self.flat(p) for p in places]
        return places

    def trim(self, places, name, keep_inside=True, snap=0.0):
        """The part of an open line inside region `name` (or outside it), its ends exactly
        on the region's edge, on its next corner where that is within `snap` (metres: two
        corners a hair apart make a sliver)."""
        ring = self.regions[name]
        out = []
        pts = [self.flat(p) for p in places]
        for p, q in zip(pts, pts[1:]):
            hits = []
            for r, s in zip(ring, ring[1:] + ring[:1]):
                d = (q[0] - p[0]) * (s[1] - r[1]) - (q[1] - p[1]) * (s[0] - r[0])
                if abs(d) < 1e-12:
                    continue
                t = ((r[0] - p[0]) * (s[1] - r[1]) - (r[1] - p[1]) * (s[0] - r[0])) / d
                w = ((r[0] - p[0]) * (q[1] - p[1]) - (r[1] - p[1]) * (q[0] - p[0])) / d
                if 0 <= t <= 1 and 0 <= w <= 1:
                    size = math.dist(r, s)
                    w = 0.0 if w * size < snap else 1.0 if (1 - w) * size < snap else w
                    if w in (0.0, 1.0):
                        hits.append((*(r if w == 0.0 else s), t))
                        continue
                    hits.append((p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1]), t))
            if inside(ring, p) == keep_inside:
                out.append(p)
            out += [h[:2] for h in sorted(hits, key=lambda h: h[2])]
        if inside(ring, pts[-1]) == keep_inside:
            out.append(pts[-1])
        return [self.unflat(p) for p in out]

    def region(self, name, places):
        """A region with no line of its own (its edges are other lines')."""
        self.regions[name] = [self.flat(p) for p in places]

    def within(self, name, p):
        return inside(self.regions[name], p)

    def plain(self, name):
        """Region `name` gets no corners of its own (a recess's dark floor)."""
        self.bare.append(self.regions[name])

    def press(self, name, how):
        """Moves the mesh's corners in region `name` (its edge too) by `how(points, places,
        normals)` -> points."""
        self.presses.append((self.regions[name], how))

    def spots(self, places):
        """Places as points whose distances are measured in neighbours: 1 at `most` metres
        or `turn` degrees."""
        uv = np.array(places, float)
        return np.concatenate([self.sheet(uv) / self.most, self.sheet.normal(uv) * (math.degrees(1) / self.turn)], axis=1)

    def thin(self, places, space=0.8):
        """Those of a fine line's places it needs to follow the sheet, its ends kept."""
        at = self.spots(places)
        out = [0]
        for i in range(1, len(places) - 1):
            if np.linalg.norm(at[i] - at[out[-1]]) > space and np.linalg.norm(at[-1] - at[i]) > 0.6 * space:
                out.append(i)
        return [tuple(places[i]) for i in out] + [tuple(places[-1])]

    def triangles(self, keep=0.62, clear=0.5):
        """The mesh: corners (sheet places, points) and triangles, cut along the lines. Its
        corners between them lie on the net's lines and their quarters, as thinly as the
        sheet's bend allows: two are neighbours at `most` metres on the flat, or where the
        sheet turns by `turn` degrees (so along a round sill they lie far apart, across it
        near); `keep` of that at least between any two, `clear` of it from the lines."""
        sheet, most, spots = self.sheet, self.most, self.spots
        n, m = sheet.shape

        even = lambda places: self.thin(places, 1.3)[:-1]  # noqa: E731
        fine = lambda k: [i / 4 for i in range(4 * (k - 1) + 1)]  # noqa: E731
        us, vs = fine(n), fine(m)
        middle = even([(u, 0.0) for u in reversed(us)])
        if self.lattice:  # (its rows end on the border)
            middle = [(n - 1.0, 0.0)] + sorted((p for p in self.lattice if p[1] == 0 and 0 < p[0] < n - 1), reverse=True)
            self.lattice = [p for p in self.lattice if p[1] > 0]
        border = even([(0.0, v) for v in vs]) + even([(u, m - 1.0) for u in us]) + even([(n - 1.0, v) for v in reversed(vs)]) + middle
        lines = [*self.lines, (border, True)]
        verts, edges, on_line = [], [], []
        for k, (places, closed) in enumerate(lines):
            base = len(verts)
            verts += [Vector(self.flat(p)) for p in places]
            count = len(places)
            for i in range(count if closed else count - 1):
                edges.append((base + i, base + (i + 1) % count))
            ring = [np.array(p, float) for p in list(places) + ([places[0]] if closed else [])]
            for a, b in zip(ring, ring[1:]):
                on_line += [a + (b - a) * t for t in (0, 0.25, 0.5, 0.75)]
        # Coarse places first, their halves, their quarters: a finer one only where needed.
        rank = lambda c: 0 if c == int(c) else 1 if 2 * c == int(2 * c) else 2  # noqa: E731
        grid = sorted(((u, v) for u in us[1:-1] for v in vs[1:-1]), key=lambda p: (max(rank(p[0]), rank(p[1])), rank(p[0]) + rank(p[1]), p))
        fixed_spots, at = spots(on_line), spots(grid)
        # (A line bars its surroundings by distance alone: the bend along it is its own.)
        free = np.ones(len(grid), bool)
        if self.lattice:
            # (Even rows of corners shade evenly: only what lies on a line, or on another, goes.)
            grid = sorted(self.lattice)
            at = spots(grid)
            free = np.array([np.linalg.norm((fixed_spots - p)[:, :3], axis=1).min() > (0.008 if q[1] else 0.004) / most for p, q in zip(at, grid)])
            keep = 0.0
        for i in range(len(grid) if not self.lattice else 0):
            d = fixed_spots - at[i]
            if any(inside(region, self.flat(grid[i])) for region in self.bare):
                free[i] = False
                continue
            free[i] = (d**2).sum(axis=1).min() > clear**2 and (d[:, :3] ** 2).sum(axis=1).min() > (0.012 / most) ** 2
        taken = np.empty((0, 6))
        for i in np.flatnonzero(free):
            if len(taken) and (((taken - at[i]) ** 2).sum(axis=1).min() < (keep * self.rough(grid[i])) ** 2 or (self.lattice and ((taken - at[i])[:, :3] ** 2).sum(axis=1).min() < (0.007 / most) ** 2)):
                continue
            taken = np.vstack([taken, at[i]])
            verts.append(Vector(self.flat(grid[i])))
        flat, out_edges, faces, _, from_edges, _ = geometry.delaunay_2d_cdt(verts, edges, [], 0, 1e-5)
        fixed = {tuple(sorted(e)) for e, f in zip(out_edges, from_edges) if f}
        uv = np.array([self.unflat(p) for p in flat])
        where = sheet(uv)
        tris = []
        for f in faces:
            a, b, c = (flat[i] for i in f)
            area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)
            if abs(area) > 1e-9:
                tris.append(tuple(f) if area > 0 else (f[0], f[2], f[1]))
        tris = self._flip(tris, flat, uv, where, fixed)
        normals = sheet.normal(uv)
        for region, how in self.presses:
            grown = inset(region, -2e-4)
            pick = [i for i, p in enumerate(flat) if inside(grown, p)]
            if pick:
                where[pick] = how(where[pick], uv[pick], normals[pick])
        self.fixed, self.uv, self.normals = fixed, uv, normals
        return [tuple(p) for p in flat], where, tris

    def relax(self, rounds=8, space=0.030, **how):
        """Evens out the corners `triangles` (its options: `how`) would put between the lines, for
        well-shaped triangles: each to the middle of its neighbours, a few times over, those that
        come nearer a line than `space` metres (or `space / 2` another) left out. They become the
        `lattice`."""
        flat, _, tris = self.triangles(**how)
        lines = {i for e in self.fixed for i in e}
        point, uv = np.array(flat), self.uv.copy()
        n, m = self.sheet.shape
        free = np.array([i for i in range(len(flat)) if i not in lines and min(uv[i][0], uv[i][1], n - 1 - uv[i][0], m - 1 - uv[i][1]) > 1e-6])
        rim = [i for i in range(len(flat)) if uv[i][1] < 1e-6 and 1e-6 < uv[i][0] < n - 1 - 1e-6 and i not in lines]
        middle = [i for i in range(len(flat)) if uv[i][1] < 1e-6 and 1e-6 < uv[i][0] < n - 1 - 1e-6]
        near = [set() for _ in flat]
        for t in tris:
            for k in range(3):
                near[t[k]] |= {t[k - 1], t[k - 2]}
        near = [sorted(s) for s in near]
        for _ in range(rounds):
            point[free] = [0.4 * point[i] + 0.6 * point[near[i]].mean(axis=0) for i in free]
        places = np.array([self.unflat(p) for p in point[free]])
        dense = []
        for line, closed in self.lines:
            ring = np.array([*line, line[0]] if closed else line)
            for a, b in zip(ring, ring[1:]):
                dense += [a + (b - a) * t for t in (0, 0.2, 0.4, 0.6, 0.8)]
        dense, at = self.sheet(np.array(dense)), self.sheet(places)
        kept, taken = [], np.empty((0, 3))
        for q, p in zip(places, at):
            if np.linalg.norm(dense - p, axis=1).min() < space or (len(taken) and np.linalg.norm(taken - p, axis=1).min() < space / 2):
                continue
            kept.append((float(q[0]), float(q[1])))
            taken = np.vstack([taken, p])
        self.lattice = kept + [(float(uv[i][0]), 0.0) for i in sorted({*rim, *middle})]

    def polish(self, flat, where, tris, groups):
        """Turns edges so that the smooth shading comes nearer the sheet's own normals:
        `groups[i]` is what triangle `i` is shaded with (its piece and tone), as the game
        works a corner's normal out from the triangles of its group round it, weighted by
        their angles. Returns the triangles and the shading's error (degrees) by corner."""
        tris = [list(t) for t in tris]
        moved = {i for region, _ in self.presses for i, p in enumerate(flat) if inside(inset(region, -2e-4), p)}
        cross = lambda a, b, c: (flat[b][0] - flat[a][0]) * (flat[c][1] - flat[a][1]) - (flat[c][0] - flat[a][0]) * (flat[b][1] - flat[a][1])  # noqa: E731
        point = [Vector(p) for p in np.round(where, 3)]
        want = [Vector(n) for n in self.normals]
        parts = {}

        def part(t):
            """A triangle's share in each corner's normal, by the corner."""
            t = tuple(t)
            if t not in parts:
                p = [point[v] for v in t]
                n = (p[1] - p[0]).cross(p[2] - p[0])
                n = n.normalized() if n.length > 1e-9 else Vector((0, 0, 0))
                parts[t] = {t[c]: n * (p[(c + 1) % 3] - p[c]).angle(p[(c + 2) % 3] - p[c], 0.0) for c in range(3)}
            return parts[t]

        sums = {}
        for t, g in zip(tris, groups):
            for v, share in part(t).items():
                sums[(v, g)] = sums.get((v, g), Vector((0, 0, 0))) + share

        def error(v, total):
            return 0.0 if v in moved else total.angle(want[v], 0.0) ** 2

        def slim(t):
            p = [point[v] for v in t]
            sides = sorted((p[c] - p[c - 1]).length for c in range(3))
            area = (p[1] - p[0]).cross(p[2] - p[0]).length
            return area / max(sides[2] ** 2, 1e-12)

        for _ in range(10):
            owner = {(t[j], t[(j + 1) % 3]): i for i, t in enumerate(tris) for j in range(3)}
            touched, turned = set(), 0
            for (a, b), i in list(owner.items()):
                k = owner.get((b, a))
                if k is None or a > b or (a, b) in self.fixed or i in touched or k in touched or groups[i] != groups[k]:
                    continue
                c = next(v for v in tris[i] if v not in (a, b))
                d = next(v for v in tris[k] if v not in (a, b))
                if cross(c, a, d) < 1e-6 or cross(d, b, c) < 1e-6:
                    continue
                new = ([c, a, d], [d, b, c])
                if min(slim(t) for t in new) < 0.12:
                    continue
                g = groups[i]
                change = {v: sums[(v, g)].copy() for v in (a, b, c, d)}
                before = sum(error(v, s) for v, s in change.items())
                for t, sign in ((tris[i], -1), (tris[k], -1), (new[0], 1), (new[1], 1)):
                    for v, share in part(t).items():
                        change[v] += share * sign
                if sum(error(v, s) for v, s in change.items()) < before - 2e-6:
                    tris[i], tris[k] = new
                    for v, s in change.items():
                        sums[(v, g)] = s
                    touched |= {i, k}
                    turned += 1
            if not turned:
                break
        off = {}
        for (v, g), s in sums.items():
            off[(v, g)] = math.degrees(error(v, s) ** 0.5)
        return [tuple(t) for t in tris], off

    def fit(self, flat, where, tris, groups, angle, hold=(), inwards=2.5, outwards=0.8):
        """What `polish` does, for a sheet with folds: turns edges, and moves corners along the
        sheet's normal (up to so many mm in or out), until each triangle's corner is shaded as
        the sheet is just inside that triangle, by the game's rule: averaged with its
        neighbours of one group over edges bent less than `angle` degrees only. (`polish`
        averages over a fold, and spoils the mesh beside it.) `hold`: corners that stay.
        Returns the corners, the triangles and the shading's mean error by corner (degrees)."""
        cos = math.cos(math.radians(angle))
        tris = [tuple(t) for t in tris]
        point = [tuple(p) for p in np.round(where, 3)]
        middle = {i for i, p in enumerate(point) if p[1] == 0.0}  # (mirrored across it)
        pressed_ = {i for region, _ in self.presses for i, p in enumerate(flat) if inside(inset(region, -2e-4), p)}
        around = [set() for _ in point]
        for i, t in enumerate(tris):
            for v in t:
                around[v].add(i)
        # (The walls down into a recess aren't the sheet's.)
        walls = [any(v in pressed_ for v in t) for t in tris]
        wanted, facts = {}, {}

        def want(triangles):
            """The sheet's normals a little inside the triangles, at each corner."""
            new = [(t, v) for t in {tuple(sorted(t)) for t in triangles} if (t, t[0]) not in wanted for v in t]
            if new:
                uv = np.array([0.92 * self.uv[v] + 0.08 * self.uv[list(t)].mean(axis=0) for t, v in new])
                wanted.update(zip(new, map(tuple, self.sheet.normal(uv))))

        def fact(t):
            """A triangle's normal, its angle at each corner and its size's root."""
            key = (t, point[t[0]], point[t[1]], point[t[2]])
            if key not in facts:
                p = key[1:]
                side = [tuple(p[(k + 1) % 3][c] - p[k][c] for c in range(3)) for k in range(3)]
                u, w = side[0], side[1]
                n = (u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0])
                size = math.sqrt(n[0] ** 2 + n[1] ** 2 + n[2] ** 2)
                long = [max(math.sqrt(q[0] ** 2 + q[1] ** 2 + q[2] ** 2), 1e-9) for q in side]
                angles = {}
                for k in range(3):
                    a, b = side[k], side[k - 1]
                    angles[t[k]] = math.acos(max(-1.0, min(1.0, -(a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / (long[k] * long[k - 1]))))
                n = tuple(c / size for c in n) if size > 1e-9 else (0.0, 0.0, 0.0)
                facts[key] = (n, angles, math.sqrt(size))
            return facts[key]

        def error(v, plain=False):
            """How far the shading round a corner is from what it should be."""
            if v in pressed_:
                return 0.0
            mine = [(i, tris[i], fact(tris[i])) for i in around[v] if groups[i] and not walls[i]]
            fan = {i: i for i, _, _ in mine}

            def root(i):
                while fan[i] != i:
                    i = fan[i]
                return i

            beside = {}
            for i, t, f in mine:
                for w in t:
                    if w != v:
                        if (w, groups[i]) in beside:
                            k, g = beside[(w, groups[i])]
                            if f[0][0] * g[0][0] + f[0][1] * g[0][1] + f[0][2] * g[0][2] > cos:
                                fan[root(i)] = root(k)
                        else:
                            beside[(w, groups[i])] = (i, f)
            sums = {}
            for i, _, f in mine:
                s, share = sums.setdefault(root(i), [0.0, 0.0, 0.0]), f[1][v]
                for c in range(3):
                    s[c] += f[0][c] * share
            total = weight = 0.0
            for i, t, f in mine:
                s, n = sums[root(i)], wanted[(tuple(sorted(t)), v)]
                if v in middle:
                    s, n = (s[0], 0.0, s[2]), (n[0], 0.0, n[2])
                size = math.sqrt((s[0] ** 2 + s[1] ** 2 + s[2] ** 2) * (n[0] ** 2 + n[1] ** 2 + n[2] ** 2))
                off = math.acos(max(-1.0, min(1.0, (s[0] * n[0] + s[1] * n[1] + s[2] * n[2]) / size))) if size > 1e-9 else 0.0
                share = f[1][v] * f[2]
                total, weight = total + (off if plain else off * off) * share, weight + share
            return total / max(weight, 1e-12) if plain else total

        cross = lambda a, b, c: (flat[b][0] - flat[a][0]) * (flat[c][1] - flat[a][1]) - (flat[c][0] - flat[a][0]) * (flat[b][1] - flat[a][1])  # noqa: E731

        def slim(t):
            p = [np.array(point[v]) for v in t]
            long = max(np.linalg.norm(p[c] - p[c - 1]) for c in range(3))
            return float(np.linalg.norm(np.cross(p[1] - p[0], p[2] - p[0]))) / max(long**2, 1e-12)

        def turn():
            owner = {(t[j], t[(j + 1) % 3]): i for i, t in enumerate(tris) for j in range(3)}
            swaps = []
            for (a, b), i in owner.items():
                k = owner.get((b, a))
                if k is None or a > b or (a, b) in self.fixed or groups[i] != groups[k] or not groups[i] or walls[i] or walls[k]:
                    continue
                c, d = (next(v for v in tris[j] if v not in (a, b)) for j in (i, k))
                new = ((c, a, d), (d, b, c))
                if cross(*new[0]) > 1e-6 and cross(*new[1]) > 1e-6 and min(map(slim, new)) > 0.10:
                    swaps.append((i, k, new))
            want([t for *_, new in swaps for t in new])
            touched, count = set(), 0
            for i, k, new in swaps:
                if i in touched or k in touched:
                    continue
                old, four = (tris[i], tris[k]), set(tris[i]) | set(tris[k])
                before = sum(map(error, four))
                put(i, new[0])
                put(k, new[1])
                if sum(map(error, four)) < before * 0.995 - 1e-7:
                    touched |= {i, k}
                    count += 1
                else:
                    put(i, old[0])
                    put(k, old[1])
            return count

        def put(i, t):
            for v in tris[i]:
                around[v].discard(i)
            tris[i] = t
            for v in t:
                around[v].add(i)

        home, held = list(point), pressed_ | set(hold)

        def shift():
            count = 0
            for v in range(len(point)):
                if v in held or not around[v]:
                    continue
                near = {w for i in around[v] for w in tris[i]}
                n = self.normals[v] * ((1, 0, 1) if v in middle else 1)
                best, least = point[v], sum(map(error, near))
                start = least
                for k in np.arange(-inwards, outwards + 0.01, 0.5):
                    q = tuple(np.round(np.array(home[v]) + n * k * 1e-3, 3))
                    if q == best:
                        continue
                    was, point[v] = point[v], q
                    now = sum(map(error, near))
                    if now < least * 0.99 - 1e-7:
                        best, least = q, now
                    point[v] = was
                point[v] = best
                count += least < start
            return count

        want(tris)
        for _ in range(5):
            for _ in range(8):
                if not turn():
                    break
            if not shift():
                break
        turn()
        used = [v for v in range(len(point)) if around[v]]
        return np.array(point), tris, {v: math.degrees(error(v, True)) for v in used}

    def _flip(self, tris, flat, uv, where, fixed):
        """Turns edges between two triangles where the other diagonal lies nearer the
        sheet, or (both near it) makes them rounder."""
        tris = [list(t) for t in tris]
        cross = lambda a, b, c: (flat[b][0] - flat[a][0]) * (flat[c][1] - flat[a][1]) - (flat[c][0] - flat[a][0]) * (flat[b][1] - flat[a][1])  # noqa: E731

        def angle(p, q, r):
            u, v = where[q] - where[p], where[r] - where[p]
            return math.acos(max(-1, min(1, float(u @ v) / max(float(np.linalg.norm(u) * np.linalg.norm(v)), 1e-12))))

        def slim(t):
            """How high a triangle stands on its longest side, as a share of it."""
            p = [where[v] for v in t]
            long = max(np.linalg.norm(p[c] - p[c - 1]) for c in range(3))
            return float(np.linalg.norm(np.cross(p[1] - p[0], p[2] - p[0]))) / max(long**2, 1e-12)

        off = {}

        def measure(pairs):
            """How far each edge's middle lies off the sheet."""
            new = [e for e in pairs if e not in off]
            if new:
                a, b = np.array(new).T
                middle = np.array([self.unflat(((flat[i][0] + flat[j][0]) / 2, (flat[i][1] + flat[j][1]) / 2)) for i, j in new])
                off.update(zip(new, np.linalg.norm(self.sheet(middle) - (where[a] + where[b]) / 2, axis=1)))

        key = lambda a, b: (a, b) if a < b else (b, a)  # noqa: E731
        for _ in range(14):
            owner = {(t[j], t[(j + 1) % 3]): i for i, t in enumerate(tris) for j in range(3)}
            swaps = []
            for (a, b), i in owner.items():
                k = owner.get((b, a))
                if k is None or a > b or (a, b) in fixed:
                    continue
                c = next(v for v in tris[i] if v not in (a, b))
                d = next(v for v in tris[k] if v not in (a, b))
                if cross(c, a, d) > 1e-6 and cross(d, b, c) > 1e-6:
                    swaps.append((a, b, c, d, i, k))
            measure({key(a, b) for a, b, *_ in swaps} | {key(c, d) for _, _, c, d, _, _ in swaps})
            touched, turned = set(), 0
            for a, b, c, d, i, k in swaps:
                if i in touched or k in touched:
                    continue
                now, then = off[key(a, b)], off[key(c, d)]
                thin = min(slim((a, b, c)), slim((a, b, d)))
                thinner = min(slim((c, a, d)), slim((d, b, c)))
                if thin < 0.1 or thinner < 0.1:
                    # (A sliver along a line would bend its corners' shading.)
                    if thinner <= 1.2 * thin:
                        continue
                elif max(now, then) < 4e-4 or abs(now - then) < 0.15 * max(now, then):
                    if angle(c, a, b) + angle(d, a, b) <= math.pi + 0.05:
                        continue
                elif then >= now:
                    continue
                tris[i], tris[k] = [c, a, d], [d, b, c]
                touched |= {i, k}
                turned += 1
            if not turned:
                break
        return [tuple(t) for t in tris]


def arch(sheet, centre, radius, n=22, off_by=0.0022):
    """A wheel's opening on the sheet, a circle seen from the side round `centre` (x, z):
    from the sheet's lower edge over the wheel and down to it again, its corners as far apart as
    the straight edges between them stay within `off_by` (m) of it."""
    (cx, cz), near = centre, (centre[0] - 0.7, centre[0] + 0.7)

    def place(t):
        q = (cx + radius * math.cos(t), cz + radius * math.sin(t))
        uv = sheet.trace(SIDE, [q], near)[0]
        p = sheet([uv])[0]
        return uv, math.hypot(p[0] - q[0], p[2] - q[1]) < 1e-5

    ends = []
    for t, out in ((0.0, -1.2), (math.pi, math.pi + 1.2)):
        for _ in range(30):  # (where the circle leaves the sheet)
            mid = (t + out) / 2
            t, out = (mid, out) if place(mid)[1] else (t, mid)
        ends.append(t)
    fine = [place(lerp(*ends, i / (6 * n)))[0] for i in range(6 * n + 1)]

    def off(p, q):
        """How far the mesh's edge from p to q runs off the circle."""
        between = sheet([tuple(lerp(u, v, t) for u, v in zip(p, q)) for t in (0.25, 0.5, 0.75)])
        return np.abs(np.hypot(between[:, 0] - cx, between[:, 2] - cz) - radius).max()

    # (More corners where the net's rows crowd together: the edge would cut across.)
    out, i = [fine[0]], 0
    while i < 6 * n:
        j = next((j for j in range(min(i + 6, 6 * n), i + 1, -1) if off(fine[i], fine[j]) < off_by), i + 1)
        out.append(fine[j])
        i = j
    return out


def underneath(shell, P, where, tris, openings, ends=None, pan=None, lips=None, keep=False, liner=None, lined=True):
    """Closes the skin below: the wheel wells and the floor, from the sheet's edge.
    `openings`: each wheel's (middle (x, z), radius, the well's inner wall across). `ends`:
    the meshes the floor ahead of the first opening and behind the last one goes to. `pan`:
    (height, [(x, half width) from front to back]) of the flat floor hanging lower than the
    sheet's edge: the chassis' `floor`, what the game hangs its pipes and engines by; a point with
    a third figure is at that height instead, a fold across the floor there. `lips`: per opening the mesh the first 15 mm of
    its well go to (the wing's own lip: with the wing off, the shell stays behind it; or what says it for a piece from a point to the next) or None.
    `keep`: the floor between the wheels stays the shell's (without it, it goes with the front bumper,
    as on the five cars made before that was seen: see the backlog). `liner`: (radius, how far behind the
    lip): the wells narrower than their openings, a ring round behind the lips closing the gap, in `Trim` (`space.py` takes the `Dark` for the well). `lined`: the last wells have an
    inside of their own (else the car lays something simpler before them, and the lips' insides are the cabin's)."""
    follow = {}
    edges = {(t[j], t[(j + 1) % 3]) for t in tris for j in range(3)}
    for a, b in edges:
        if (b, a) not in edges and not (where[a][1] < 1e-6 and where[b][1] < 1e-6):
            follow[a] = b
    start = next(a for a in follow if a not in follow.values())
    path = [start]
    while path[-1] in follow:
        path.append(follow.pop(path[-1]))
    if follow:
        sys.exit(f"the skin has {len(follow)} open edges beside its lower one, e.g. at {where[next(iter(follow))]}")
    floor, corners = [], []
    axle_of = lambda p: next((k for k, ((x, z), r, _) in enumerate(openings) if abs(math.hypot(p[0] - x, p[2] - z) - r) < 0.012), None)  # noqa: E731
    i = 0
    while i < len(path):
        p = where[path[i]]
        k = axle_of(p)
        if k is None:
            floor.append(tuple(p))
            i += 1
            continue
        run = [p]
        while i + len(run) < len(path) and axle_of(where[path[i + len(run)]]) == k:
            run.append(where[path[i + len(run)]])
        i += len(run)
        wall = openings[k][2]
        lining = "Trim" if lined and k == len(openings) - 1 else None  # (the rear ones are seen from the boot)
        inner = [(q[0], wall, q[2]) for q in run]
        rim = run
        if lips and lips[k]:
            rim = [(q[0], q[1] - 0.015, q[2]) for q in run]
            if liner:
                (cx, cz), r, _ = openings[k]
                rim = [(cx + (q[0] - cx) * liner[0] / r, q[1] - liner[1], cz + max(q[2] - cz, 0) * liner[0] / r + min(q[2] - cz, 0)) for q in run]
                inner = [(q[0], wall, q[2]) for q in rim]
            for p0, p1, q0, q1 in zip(run, run[1:], rim, rim[1:]):
                (lips[k](p0, p1) if callable(lips[k]) else lips[k]).face([P(*p1), P(*p0), P(*q0), P(*q1)], "Trim" if liner else "Dark", "Inside" if lined else "Trim", skin=True)
        for p0, p1, q0, q1 in zip(rim, rim[1:], inner, inner[1:]):
            shell.face([P(*p1), P(*p0), P(*q0), P(*q1)], "Dark", lining, skin=True)
        n = len(inner)
        for a, b, c in geometry.tessellate_polygon([[Vector((q[0], q[2], 0)) for q in inner]]):
            tri = [P(*inner[j]) for j in (a, b, c)]
            if car.normal(tri).x < 0:
                tri.reverse()
            shell.face(tri, "Dark", lining, skin=True)
        lip_ = ([tuple(rim[0])], [tuple(rim[-1])]) if rim is not run else ([], [])
        floor += [tuple(run[0]), *lip_[0], inner[0], inner[n - 1], *lip_[1], tuple(run[-1])]
        corners += [len(floor) - 3 - len(lip_[1]), len(floor) - 2 - len(lip_[1])]
    plan = [Vector((p[0], p[1])) for p in floor]
    count = len(plan)
    edges, ring = [(j, (j + 1) % count) for j in range(count)], [tuple(p) for p in plan]
    if ends:  # (cut straight across at the openings' outer ends)
        edges.pop()
        if keep and floor[corners[0]][0] > floor[corners[-1]][0]:  # (the edge runs from the tail)
            corners.reverse()
        front, back = floor[corners[0]], floor[corners[-1]]
        rises = pan and len(pan[1][-1]) > 2  # (behind a pan that rises the floor is as high at the cut)
        for q, z in ((back, pan[1][-1][2] if rises else back[2]), (front, front[2])):
            floor.append((q[0], 0.0, z))
            plan.append(Vector((q[0], 0.0)))
        edges += [(count - 1, count), (count, count + 1), (count + 1, 0), (corners[0], count + 1)]
        if rises:
            _, half, z = pan[1][-1]
            floor.append((back[0], half, z))
            plan.append(Vector((back[0], half)))
            edges += [(corners[-1], count + 2), (count + 2, count)]
        else:
            edges.append((corners[-1], count))
    if pan:
        height, line = pan
        line = [(line[0][0], 0.0, *line[0][2:]), *line, (line[-1][0], 0.0, *line[-1][2:])]
        edges += [(len(plan) + j, len(plan) + j + 1) for j in range(len(line) - 1)]
        for j in range(2, len(line) - 2):  # (the folds)
            if len(line[j]) > 2:
                edges.append((len(plan) + j, len(plan) + len(line)))
                line.append((line[j][0], 0.0, line[j][2]))
        floor += [(q[0], q[1], q[2] if len(q) > 2 else height) for q in line]
        plan += [Vector(q[:2]) for q in line]
    out, _, faces, orig, _, _ = geometry.delaunay_2d_cdt(plan, edges, [], 0, 1e-6)
    for f in faces:
        c = [sum(out[j][k] for j in f) / 3 for k in (0, 1)]
        if inside(ring, c):
            tri = [P(*floor[orig[j][0]]) for j in f]
            if car.normal(tri).z > 0:
                tri.reverse()
            mesh = shell if not ends or front[0] < c[0] < back[0] else ends[0] if c[0] < front[0] else ends[1]
            mesh.face(tri, "Dark", "Carpet", skin=True)


def seam(sheet, P, mesh, places, width=0.006, lift=0.0016, tone="Dark"):
    """A shut line: a thin strip along a line on the sheet."""
    uv = np.array(places)
    p, n = sheet(uv), sheet.normal(uv)
    along = np.gradient(p, axis=0)
    along /= np.maximum(np.linalg.norm(along, axis=1), 1e-9)[:, None]
    side = np.cross(n, along) * width / 2
    up = n * lift
    left, right = p + side + up, p - side + up
    for a, b in ((left, right),):
        a[:, 1], b[:, 1] = np.maximum(a[:, 1], 0), np.maximum(b[:, 1], 0)
    for i in range(len(p) - 1):
        quad = [P(*left[i]), P(*right[i]), P(*right[i + 1]), P(*left[i + 1])]
        if car.normal(quad).dot(Vector(P(*n[i])) - Vector(P(0, 0, 0))) < 0:
            quad.reverse()
        mesh.face(quad, tone)


def patch(sheet, P, mesh, view, outline_, tone, lift, near, over=None):
    """A flat-lying detail: a polygon drawn in `view`, laid on the sheet (bent by `over`),
    lifted."""
    places = sheet.trace(view, outline_, near)
    uv = np.array(places)
    p, n = sheet(uv), sheet.normal(uv)
    if over:
        p = over(p)
    p = p + n * lift
    r, up, out = (np.array(d, float) for d in view)
    for tri in geometry.tessellate_polygon([[Vector((q[0], q[1], 0)) for q in outline_]]):
        points = [P(*p[i]) for i in tri]
        if car.normal(points).dot(Vector(P(*out)) - Vector(P(0, 0, 0))) < 0:
            points.reverse()
        mesh.face(points, tone)


def plate(sheet, P, mesh, view, z0, z1, half, stand, near):
    """A blank number plate standing off the body."""
    way = -1 if view is FRONT else 1
    xs = [sheet(sheet.trace(view, [(a, z)], near))[0][0] for a in (0.0, half) for z in (z0, z1)]
    low, high = ((max if way > 0 else min)(xs[i], xs[i + 2]) + way * stand for i in (0, 1))
    ring = lambda a: [P(low, a, z0), P(high, a, z1), P(high - way * 0.02, a, z1), P(low - way * 0.02, a, z0)]  # noqa: E731
    front = [P(low, 0, z0), P(low, half, z0), P(high, half, z1), P(high, 0, z1)]
    mesh.face(front if way > 0 else front[::-1], "Metal")
    for i in ((1, 2), (3, 0)):
        quad = [ring(0)[i[0]], ring(half)[i[0]], ring(half)[i[1]], ring(0)[i[1]]]
        mesh.face(quad if way < 0 else quad[::-1], "Dark")
    end = ring(half)
    mesh.face(end if way < 0 else end[::-1], "Dark")


def tube(P, mesh, x0, x1, a, z, r, n=10, tone="Metal"):
    """A tailpipe with its dark inside, open to the rear at `x1`."""
    ring = lambda x, q: [P(x, a + q * math.cos(2 * math.pi * i / n), z + q * math.sin(2 * math.pi * i / n)) for i in range(n)]  # noqa: E731
    steps = [ring(x0, r), ring(x1, r), ring(x1, r * 0.86), ring(x1 - 0.05, r * 0.82)]
    for k, (p, q) in enumerate(zip(steps, steps[1:])):
        for i in range(n):
            j = (i + 1) % n
            mesh.face([p[i], p[j], q[j], q[i]], tone if k < 2 else "Dark")
    mesh.face(steps[-1], "Dark")
