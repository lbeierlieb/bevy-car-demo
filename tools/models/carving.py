"""What cutting lines into a sheet (`surface.py`) and laying details on it take, for every car made
that way: a skin without slivers at the middle (`Skin`), lines along bends and folds (`Body`), the
details' tools (`Work`), strips across the car and along it."""

import math

import car
import numpy as np
import surface
from curves import smooth
from mathutils import Vector, geometry


class Skin(surface.Skin):
    """The mesh, but for corners on the car's middle beside a line's end there: they'd leave
    slivers, and a sliver's normal shows as a stray mark."""

    def thin(self, places, space=0.8):
        out = super().thin(places, space)
        if any(v for _, v in places):
            return out
        ends = self.sheet([q for line, _ in self.lines for q in line if q[1] < 1e-6])
        clear = [np.linalg.norm(ends - self.sheet([q])[0], axis=1).min() > 0.022 for q in out]
        return [q for i, q in enumerate(out) if clear[i] or i in (0, len(out) - 1)]


def followed(sheet, places, off=0.0028):
    """An open line with more corners where the sheet bends under it: where the straight edge
    between two of them would leave the sheet by more than `off` (m), a shut line crossing a fold
    say."""
    out = [tuple(places[0])]
    for p, q in zip(places, places[1:]):
        todo = [(np.array(p, float), np.array(q, float), 0)]
        while todo:
            a, b, deep = todo.pop()
            t = np.linspace(0, 1, 9)[:, None]
            line = sheet(a + (b - a) * t)
            chord = line[0] + (line[-1] - line[0]) * t
            far = np.linalg.norm(line - chord, axis=1)
            size = np.linalg.norm(line[-1] - line[0])
            if far.max() > off and deep < 4 and size > 0.016:
                k = min(max(int(far.argmax()), 2), 6)
                middle = a + (b - a) * t[k]
                todo += [(middle, b, deep + 1), (a, middle, deep + 1)]
            else:
                out.append(tuple(map(float, b)))
    return out


def crossed(line, curve, beside):
    """A line seen from the side with corners where it crosses `curve` (a fold), and lines `beside`
    it: between corners a line runs straight on the sheet, which isn't quite straight in the view
    where the sheet folds."""
    out = [line[0]]
    for p, q in zip(line, line[1:]):
        f0, f1 = ([float(r[1] - curve(r[0])) - d for d in beside] for r in (p, q))
        cuts = sorted(a / (a - b) for a, b in zip(f0, f1) if a * b < 0)
        out += [tuple(car.lerp(p[k], q[k], t) for k in (0, 1)) for t in cuts if 0.08 < t < 0.92] + [q]
    return out


def split_at(line, spot):
    """A closed line with a corner more, where it passes nearest `spot`."""
    best = None
    for i, (p, q) in enumerate(zip(line, [*line[1:], line[0]])):
        p, q = np.array(p[:2], float), np.array(q[:2], float)
        t = float(np.clip((np.array(spot[:2]) - p) @ (q - p) / ((q - p) @ (q - p)), 0.0, 1.0))
        near = p + (q - p) * t
        far = math.dist(near, spot[:2])
        if best is None or far < best[0]:
            best = far, i, tuple(map(float, near))
    return [*line[: best[1] + 1], best[2], *line[best[1] + 1 :]]


def from_outside(shape, p, n, z, steps):
    """Where the lines from the plan's points `p` (heights `z`) inwards, against `n`, first meet the
    shape: `steps` along them, then halves."""
    where = lambda s: np.stack([p[:, 0] - n[:, 0] * s, p[:, 1] - n[:, 1] * s, z], axis=1)  # noqa: E731
    out = np.array([shape(where(np.full(len(z), s))) for s in steps])
    near, far = np.empty(len(z)), np.empty(len(z))
    for i in range(len(z)):
        hit = np.flatnonzero(out[:, i] <= 0)
        j = hit[0] if len(hit) else len(steps) - 1
        near[i], far[i] = steps[max(j - 1, 0)], steps[j]
    for _ in range(20):
        half = (near + far) / 2
        inside = shape(where(half)) <= 0
        near, far = np.where(inside, near, half), np.where(inside, half, far)
    return where((near + far) / 2)


def cabin_top(form, out, x_middle, xc, between, foot, least, inset, shares):
    """A row's first eight columns over a cabin: from the middle (at `x_middle`) to where roof and side
    meet at `xc` (a height `between` two, or `least`), down the side's glass to `foot`. `inset`: how far
    inside that edge the roof's columns end, and the last of them; `shares` of the way down the glass."""
    lo, hi = between
    for _ in range(40):  # (where roof and side meet)
        z = (lo + hi) / 2
        lo, hi = (z, hi) if form.roof(xc, form.glass(xc, z)) > z else (lo, z)
    ze = max(lo, least)
    ae = float(form.glass(xc, ze))
    for k, share in enumerate((0.0, 0.30, 0.58, 0.82)):
        a = (ae - inset[0]) * share
        x = x_middle + (xc - x_middle) * share**2
        out[k] = x, a, max(float(form.roof(x, a)), float(form.top(x, a)))
    a = ae - inset[1]
    out[4] = xc, a, max(float(form.roof(xc, a)), float(form.top(xc, a)))
    for k, t in zip((5, 6, 7), (*shares, 1.0)):
        z = ze + (min(foot, ze - 0.012) - ze) * t
        out[k] = xc, float(form.glass(xc, z)), z


def side_down(out, x8, height, sill, levels, end, shape):
    """A row's columns from the eighth on: down the side at x `x8` (each at its `height(k, x)`), then to
    the sill at (x, z), by `levels`, or (no `sill`) to `end` in a wheel's opening."""
    for k in range(8, 13):
        out[k] = x8, 0, height(k, x8)
    x12, z12 = out[12][0], out[12][2]
    if sill:
        for k, z in zip(range(13, 18), levels):
            out[k] = x8 + (sill[0] - x8) * (z12 - z) / (z12 - sill[1]), 0, z
        out[18] = sill[0], 0, sill[1]
    else:
        for k in range(13, 19):
            t = (k - 12) / 6
            out[k] = x12 + (end[0] - x12) * t, 0, z12 + (end[1] - z12) * t
    out[8:, 1] = shape.beside(out[8:, 0], out[8:, 2])


def evened(net, shape, some, turns, share=0.6):
    """The net evened out where `some` is 1: every point `share` of the way towards the middle of its
    neighbours, on the shape, `turns` times."""
    net, some = net.copy(), some[..., None]
    for _ in range(turns):
        middle = (net[:-2, 1:-1] + net[2:, 1:-1] + net[1:-1, :-2] + net[1:-1, 2:]) / 4
        net[1:-1, 1:-1] += share * some[1:-1, 1:-1] * (middle - net[1:-1, 1:-1])
        net = np.where(some > 0, shape.onto(net.reshape(-1, 3)).reshape(net.shape), net)
    return net


def arch_lips(points, middles, reach, out):
    """The arches' lips standing `out` of the sides, round each opening's middle (x, z). `reach`: how far
    from it they stand whole, and where they end, away from the car's middle and towards it."""
    moved = points.copy()
    whole, end, gone = reach
    for axle, (x, z) in enumerate(middles):
        r = np.hypot(points[:, 0] - x, points[:, 2] - z)
        inwards = (points[:, 0] - x) * (1 - 2 * axle)
        last = end + (gone - end) * smooth(0.5 + inwards / 0.7)
        t = np.clip((last - r) / (last - whole), 0, 1)
        high = smooth((points[:, 2] - 0.25) / 0.20) * smooth((points[:, 1] - 0.66) / 0.08)
        moved[:, 1] += out * smooth(t) * high
    return moved


def around(sheet, on_plan, points, near=0.30):
    """The sheet's places of points said by how far along the body's outline in plan (`on_plan`) they are
    and how high: each seen straight from outside, `near` its x."""
    out = []
    for t, z in points:
        (q,), (n,) = on_plan(np.array([t]))
        view = ((n[1], -n[0], 0), (0, 0, 1), (n[0], n[1], 0))
        out += sheet.trace(view, [(float(q[0] * n[1] - q[1] * n[0]), z)], (q[0] - near, q[0] + near))
    return out


def across_rows(line, rows, hits, space, least=0.0):
    """A seam seen from the side with its corners where it crosses the flank's `rows` (functions of x),
    and further ones, `space` apart, only where it goes on without; none nearer the last than `least`.
    `hits`: gets each row's places so found."""
    dense = [tuple(car.lerp(p[k], q[k], t) for k in (0, 1)) for p, q in zip(line, line[1:]) for t in np.linspace(0, 1, 24, endpoint=False)] + [line[-1]]
    fixed = [(0, dense[0]), (len(dense) - 1, dense[-1])]
    for k_, row in enumerate(rows):
        off = [z - row(x) for x, z in dense]
        for i, (f, g) in enumerate(zip(off, off[1:])):
            if f * g < 0:
                spot = tuple(car.lerp(dense[i][k], dense[i + 1][k], f / (f - g)) for k in (0, 1))
                fixed.append((i + 0.5, spot))
                hits.setdefault(k_, []).append(spot)
                break
    fixed.sort()
    out = [fixed[0]]
    for a, b in zip(fixed, fixed[1:]):
        far = math.dist(a[1], b[1])
        if far < least and b[0] != fixed[-1][0]:
            continue
        for k in range(1, int(far / space) + 1):
            i = int(car.lerp(a[0], b[0], k / (int(far / space) + 1)))
            out.append((i, dense[i]))
        out.append(b)
    return [q for _, q in out]


class Body:
    """The skin with every line cut into it, and what each of its regions is: a car's own builds
    `skin` and says each triangle's piece, tone and inside (`kind`)."""

    SNAP = 0.014  # how near a corner of an arch a line ends on it (m)

    def off_arches(self, line):
        """The part of a line outside the wheels' openings."""
        for name in ("arch0", "arch1"):
            line = self.skin.trim(line, name, False, self.SNAP)
        return line

    @staticmethod
    def bend(sheet, along, between, shares):
        """Lines along a bend of the sheet: at each place `along` (columns, or rows where
        `between` says so) where a share of the turn between two rows (or columns) is done."""
        across, (first, last) = between
        q = np.linspace(first, last, 61)
        lines = [[] for _ in shares]
        for w in along:
            uv = np.stack([q, np.full(61, w)] if across == "u" else [np.full(61, w), q], axis=1)
            n, p = sheet.normal(uv), sheet(uv)
            turn = np.arccos(np.clip((n[1:] * n[:-1]).sum(1), -1, 1)) + np.linalg.norm(np.diff(p, axis=0), axis=1) * 1.5
            done = np.concatenate([[0], np.cumsum(turn)])
            for line, share in zip(lines, shares):
                at = float(np.interp(share * done[-1], done, q))
                line.append((at, float(w)) if across == "u" else (float(w), at))
        return lines

    @staticmethod
    def level(sheet, along, between, far, at):
        """Lines where `far` of the sheet's points (x, a, z) has the values `at`: one place on
        each row (or column) `along`, between two of the others; none where it hasn't."""
        across, (first, last) = between
        q = np.linspace(first, last, 241)
        lines = [[] for _ in at]
        for w in along:
            uv = np.stack([q, np.full(len(q), w)] if across == "u" else [np.full(len(q), w), q], axis=1)
            f = far(*sheet(uv).T)
            for line, value in zip(lines, at):
                hit = np.flatnonzero((f[1:] - value) * (f[:-1] - value) <= 0)
                if len(hit):
                    k = hit[0]
                    k = float(np.interp(0, *zip(*sorted(((f[k] - value, q[k]), (f[k + 1] - value, q[k + 1]))))))
                    line.append((k, float(w)) if across == "u" else (float(w), k))
        return [line for line in lines if len(line) > 1]

    def off(self, line, names):
        """The parts of a line outside the regions `names`."""
        parts, now = [], []
        for p, q in zip(line, line[1:]):
            runs = [[p, q]]
            for name in names:
                cut_ = []
                for run in runs:
                    got = self.skin.trim(run, name, False, 0.012)
                    cut_ += [got[i : i + 2] for i in range(0, len(got) - 1, 2)]
                runs = cut_
            for run in runs:
                if now and math.dist(now[-1], run[0]) > 1e-6:
                    parts.append(now)
                    now = []
                now = [*(now or [run[0]]), run[1]]
            if not runs and now:
                parts.append(now)
                now = []
        return [part for part in [*parts, now] if len(part) > 1 and math.dist(self.skin.flat(part[0]), self.skin.flat(part[-1])) > 0.02]


def inwards(where, tris):
    """Where each corner's inside lies from it, as `car.weld` and `car.Mesh.object` lay it: 1.5 mm in
    against the angle-weighted normal (on the middle the mirror's is the same)."""
    out = np.zeros_like(where)
    for t in tris:
        p = where[list(t)]
        n = np.cross(p[1] - p[0], p[2] - p[0])
        n /= max(np.linalg.norm(n), 1e-12)
        for k in range(3):
            u, v = p[(k + 1) % 3] - p[k], p[(k + 2) % 3] - p[k]
            out[t[k]] -= n * math.acos(np.clip(u @ v / max(np.linalg.norm(u) * np.linalg.norm(v), 1e-12), -1, 1))
    out[where[:, 1] < 1e-6, 1] = 0.0
    return out * 0.0015 / np.maximum(np.linalg.norm(out, axis=1), 1e-12)[:, None]


def inner_skin(mesh, P, flat, where, tris, into, tone, off=0.012):
    """The inside of a piece of skin (`tris` of the corners `flat` on the net and `where` in space) with
    far fewer triangles than its outside: all of the corners round it, so that it meets its neighbours', and
    between them only as many as keep it within `off` (m) of the skin. It faces inwards, so where
    it stands out of the skin nobody sees it. (Those triangles have no inside of their own then.)
    `into`: `inwards` of the whole skin."""
    edges = {(t[j], t[(j + 1) % 3]) for t in tris for j in range(3)}
    rim = [e for e in edges if e[::-1] not in edges]
    # (On the car's middle, where the mirror goes on, only the two ends have to stay.)
    middle = sorted({i for e in rim for i in e if max(where[j][1] for j in e) < 1e-6}, key=lambda i: tuple(flat[i][:2]))
    rim = [e for e in rim if max(where[j][1] for j in e) > 1e-6]
    corners = sorted({i for e in rim for i in e} | set(middle[:1] + middle[-1:]))
    rest = sorted({i for t in tris for i in t} - set(corners))
    flat2 = np.array([flat[i][:2] for i in range(len(flat))], float)
    a, b, c = (flat2[[t[k] for t in tris]] for k in range(3))
    cross = lambda u, v: u[..., 0] * v[..., 1] - u[..., 1] * v[..., 0]  # noqa: E731
    ours = lambda q: bool(np.any((cross(b - a, q - a) >= 0) & (cross(c - b, q - b) >= 0) & (cross(a - c, q - c) >= 0) | (cross(b - a, q - a) <= 0) & (cross(c - b, q - b) <= 0) & (cross(a - c, q - c) <= 0)))  # noqa: E731
    while True:
        at = {i: k for k, i in enumerate(corners)}
        along = [i for i in middle if i in at]
        got = geometry.delaunay_2d_cdt([Vector(flat2[i]) for i in corners], [(at[i], at[j]) for i, j in [*rim, *zip(along, along[1:])]], [], 0, 1e-9)
        found = [[corners[got[3][k][0]] for k in f] for f in got[2] if all(got[3][k] for k in f)]
        found = [t for t in found if ours(flat2[t].mean(axis=0))]
        worst = {}
        for t in found:  # (of each triangle the corner furthest off it)
            (p, q, r), (u, v, w) = where[t], flat2[t]
            area = cross(v - u, w - u)
            n = np.cross(q - p, r - p)
            size = np.linalg.norm(n)
            if abs(area) < 1e-12 or size < 1e-9:
                continue
            for i in rest:
                s_, t_ = cross(flat2[i] - u, w - u) / area, cross(v - u, flat2[i] - u) / area
                if s_ > -1e-9 and t_ > -1e-9 and s_ + t_ < 1 + 1e-9:
                    far = np.linalg.norm(p + (q - p) * s_ + (r - p) * t_ - where[i])
                    if far > max(off, worst.get(tuple(t), (0, 0))[0]):
                        worst[tuple(t)] = (far, i)
        more = {i for _, i in worst.values()} - set(corners)
        if not more:
            break
        corners += sorted(more)
        rest = [i for i in rest if i not in more]
    turn = np.sign(sum(cross(q - p, r - p) for p, q, r in (flat2[list(t)] for t in tris)))
    for t in found:
        same = np.sign(cross(flat2[t[1]] - flat2[t[0]], flat2[t[2]] - flat2[t[0]])) == turn
        t = t[::-1] if same else t
        p, q, r = where[t]
        n, mean = np.cross(q - p, r - p), into[t].sum(axis=0)
        if n @ mean > 0.35 * np.linalg.norm(n) * np.linalg.norm(mean):  # (not one turned aside, over an opening's walls)
            mesh.face([P(*(where[i] + into[i])) for i in t], tone)
    return len(found)


def lay_skin(pieces, P, flat, where, tris, kinds, inner, called=lambda piece: piece):
    """The skin's triangles as faces of the pieces, by their `kinds` (piece, tone, inside); the insides
    named in `inner`, (piece, tone) to how far off the skin (m), by `inner_skin` instead of their
    outsides' turned copies. `called`: a piece's name, or None for one left out."""
    ours = {part: [] for part in inner}
    for t, (piece, tone, inside) in zip(tris, kinds):
        mine = (piece, inside) in inner
        if mine:
            ours[piece, inside].append(t)
        # (Three corners in a line: left out, `weld` mends its neighbours.)
        p, q, r = np.round(where[list(t)], 3)
        if called(piece) and np.linalg.norm(np.cross(q - p, r - p)) >= 2 * car.GRAIN:
            pieces.mesh(called(piece)).face([P(*where[i]) for i in t], tone, None if mine else inside, skin=True)
    into = inwards(where, tris)
    for (piece, tone), off in inner.items():
        if ours[piece, tone] and called(piece):
            inner_skin(pieces.mesh(called(piece)), P, flat, where, ours[piece, tone], into, tone, off)


class Work:
    """What the details are made with: the pieces and the sheet they lie on."""

    def __init__(self, pieces, made, P):
        self.pieces, self.made, self.sheet, self.P = pieces, made, made.skin.sheet, P

    def lay(self, piece, view, outline, tone, lift, near):
        mesh = self.pieces.mesh(piece) if isinstance(piece, str) else piece
        surface.patch(self.sheet, self.P, mesh, view, outline, tone, lift, near)

    def seam(self, piece, places, width=0.0055, lift=0.0014, tone="Dark"):
        surface.seam(self.sheet, self.P, self.pieces.mesh(piece), places, width, lift, tone)

    def at(self, view, outline, near, way, back):
        """Points of an outline drawn on the skin, `back` along `way` behind it."""
        return self.sheet(self.sheet.trace(view, outline, near)) + np.array(way) * back

    def face(self, mesh, points, tone, way):
        """A face turned to face `way` (building directions)."""
        quad = [self.P(*p) for p in points]
        if car.normal(quad).dot(Vector(self.P(*way)) - Vector(self.P(0, 0, 0))) < 0:
            quad.reverse()
        mesh.face(quad, tone)

    def bowl(self, mesh, spot, facing, side, steps, n, tone_in):
        """A round lamp: rings of `n` corners round `spot` (radius, how far ahead, the tone of
        the band inwards), its last ring filled with `tone_in`. `facing`: the way it looks,
        `side`: a direction across it."""
        f, u = Vector(facing).normalized(), Vector(side).normalized()
        w = f.cross(u)
        ring = lambda r, ahead: [Vector(spot) + f * ahead + u * (r * math.cos(2 * math.pi * i / n)) + w * (r * math.sin(2 * math.pi * i / n)) for i in range(n)]  # noqa: E731
        rings = [ring(r, ahead) for r, ahead, _ in steps]
        for k, (p, q) in enumerate(zip(rings, rings[1:])):
            for i in range(n):
                j = (i + 1) % n
                out = (p[i] + p[j]) / 2 - Vector(spot)
                self.face(mesh, [p[i], p[j], q[j], q[i]], steps[k][2], f if steps[k][0] > steps[k + 1][0] else out)
        self.face(mesh, rings[-1], tone_in, f)


def lens(w, mesh, view, columns, near, way, back, tones, facing):
    """A lens lying in a pressed housing: upright columns (across, low, high), `back` behind the
    skin, the bands between them in `tones`, a little fuller in the middle."""
    rows = []
    for a, low, high in columns:
        p = w.at(view, [(a, low), (a, low + (high - low) * 0.3), (a, low + (high - low) * 0.7), (a, high)], near, way, back)
        p[1:3] -= np.array(way) * 0.003
        rows.append(p)
    for p, q, tone in zip(rows, rows[1:], tones):
        for i in range(3):
            w.face(mesh, [p[i], q[i], q[i + 1], p[i + 1]], tone, facing)
    return rows


def across_car(mesh, rings, tone):
    """A closed strip across the whole car through `rings` from the middle out, mirrored. (It
    bends, so which way its faces point is told in its middle, by the ring there alone:
    `car.solid` goes by one end and the whole part's middle.)"""
    rings = [[(-x, y, z) for x, y, z in ring] for ring in rings[:0:-1]] + rings
    k = len(rings) // 2
    a, b = rings[k], rings[k + 1]
    centre = Vector([sum(p[i] for p in a + b) / (2 * len(a)) for i in range(3)])
    out = 0.0
    for i in range(len(a)):
        quad = [Vector(p) for p in (a[i], a[(i + 1) % len(a)], b[(i + 1) % len(a)], b[i])]
        out += car.normal(quad).dot(sum(quad, Vector((0, 0, 0))) / 4 - centre)
    mesh.solid(rings if out > 0 else [ring[::-1] for ring in rings], tone)


def strip(w, piece, places, half, out, ends=(True, True), tone="Trim"):
    """A rubbing strip lying along a line on the skin, `half` its height, standing `out`; its `ends`
    round, cut off, or (None) going on in the middle."""
    p, n = w.sheet(places), w.sheet.normal(places)
    n[:, 2] = 0.0  # (its face stands upright)
    n /= np.linalg.norm(n, axis=1)[:, None]
    up = np.array([0, 0, 1.0])
    size = np.ones(len(p))
    if ends[0]:
        size[0] = 0.45
    if ends[1]:
        size[-1] = 0.45
    root = lambda q, k, s: q + up * half * k * s - n_ * 0.0055  # noqa: E731
    rings = []
    for q, n_, s in zip(p, n, size):
        rings.append([root(q, -1, s), q - up * half * 0.72 * s + n_ * out * s, q + up * half * 0.72 * s + n_ * out * s, root(q, 1, s)])
    mesh = w.pieces.mesh(piece)
    for r, q, n_ in zip(rings, rings[1:], n):
        for k, way in ((0, n_ - up), (1, n_), (2, n_ + up)):
            w.face(mesh, [r[k], q[k], q[k + 1], r[k + 1]], tone, way)
    for r, q, some in ((rings[0], rings[1], ends[0]), (rings[-1], rings[-2], ends[1])):
        if some is not None:
            w.face(mesh, r, tone, r[1] - q[1])


def span(outline, r):
    """Where the upright through `r` enters and leaves a closed outline."""
    hits = [p[1] + (q[1] - p[1]) * (r - p[0]) / (q[0] - p[0]) for p, q in zip(outline, [*outline[1:], outline[0]]) if (p[0] - r) * (q[0] - r) < 0]
    return min(hits), max(hits)
