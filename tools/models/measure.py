"""Measures a built car model (`look.sh measure`): what the game's tests ask of it, where its
skin is uneven, what sticks through what, and the outlines the chassis' file needs.
Works on the `.model` file as `look.py` reads it; building coordinates (x behind the nose, a
to the right, z up, metres)."""

import ast
import math
import os
import re

import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

import car
import look

TONE = {name: i for i, name in enumerate(look.TONES)}
INSIDES = [TONE[t] for t in ("Inside", "Trim", "Carpet", "Headliner")]
SKIN_TONES = [TONE["Paint"], TONE["Glass"], TONE["Cladding"]]


# --- What the game says of the car ----------------------------------------------------------


def number(path, pattern):
    with open(os.path.join(look.REPO, path)) as f:
        return float(re.search(pattern, f.read())[1])


def chassis(name):
    """The car's numbers in its chassis' file (`catalogue/<car>/chassis.ron`: its `body` and eye)."""
    path = f"catalogue/{name}/chassis.ron"
    with open(os.path.join(look.REPO, path)) as f:
        text = re.sub(r"//[^\n]*", "", f.read())
    body = text[text.index("body: (") :]
    out = {}
    for key in ("deck", "cabin", "plan", "openings"):
        found = re.search(rf"\b{key}: (\[[^\]]*\])", body)
        out[key] = [tuple(p) for p in ast.literal_eval(found[1])] if found else []
    found = re.search(r"\bdash_depth: ([\d.]+)", body)
    out["dash_depth"] = float(found[1]) if found else None
    for key in ("length", "width", "front_overhang", "floor", "nose", "tail", "bumpers", "open_wheels"):
        value = re.search(rf"\b{key}: (\([^)]*\)|[\w.]+)", body)[1]
        out[key] = ast.literal_eval(value.capitalize() if value in ("true", "false") else value)
    out["eye"] = ast.literal_eval(re.search(r"\beye: (\([^)]*\))", text)[1])
    return out


def height(line, x):
    """`body::height`."""
    return float(np.interp(x, [p[0] for p in line], [p[1] for p in line]))


def half_width(c, x):
    """`Body::half_width`."""
    if c["plan"]:
        return height(c["plan"], x)
    ease = lambda t: math.sin(min(max(t, 0.0), 1.0) * math.pi / 2)  # noqa: E731
    nose = c["nose"] + (1 - c["nose"]) * ease(x / number("src/body.rs", r"const NOSE_TAPER: f32 = ([\d.]+)"))
    tail = c["tail"] + (1 - c["tail"]) * ease((c["length"] - x) / number("src/body.rs", r"const TAIL_TAPER: f32 = ([\d.]+)"))
    return c["width"] / 2 * min(nose, tail)


def stand_ins(model):
    """The game's own interior, roughly, as boxes (name, centre, size) from the chassis: the
    dashes of `cockpit.rs` and `mechanicals.rs`, the front seats, the radiator."""
    c = chassis(model.car)
    if c["open_wheels"]:
        return []
    ex, ez, ea = c["eye"]
    reach = number("src/cockpit.rs", r"DASH_REACH: f32 = ([\d.]+)")
    deep_dash = c["dash_depth"] or number("src/cockpit.rs", r"DASH_DEPTH: f32 = ([\d.]+)")
    cabin = number("src/body.rs", r"const CABIN_WIDTH: f32 = ([\d.]+)")
    start = c["cabin"][0][0] if len(c["cabin"]) > 2 else c["openings"][0][0]
    deep = min(max(ex - reach - 0.004 - start, 0.1), 0.4)
    nose = c["bumpers"][0] + 0.03
    cushion = min(c["floor"] + 0.28, ez - 0.68)
    boxes = [
        ("the cockpit's dash", (ex - reach - deep_dash / 2, 0, ez - 0.22), (deep_dash, 2 * cabin * half_width(c, ex), 0.10)),
        ("the dash block", (start + deep / 2, 0, height(c["deck"], start + 0.2) - 0.10), (deep, 2 * cabin * half_width(c, start + 0.3), 0.16)),
        ("the gauges", (ex - 0.465, -ea, ez - 0.15), (0.08, 0.36, 0.16)),
        ("the radiator", (nose, 0, c["floor"] + 0.30), (0.05, 1.5 * half_width(c, nose), 0.34)),
    ]
    for side in (-1, 1):
        boxes += [
            ("a front seat", (ex + 0.10, side * ea, cushion), (0.50, 0.48, 0.12)),
            ("a seat's back", (ex + 0.40, side * ea, cushion + 0.35), (0.22, 0.48, 0.60)),
            ("a headrest", (ex + 0.49, side * ea, cushion + 0.72), (0.12, 0.24, 0.16)),
        ]
    return boxes


# --- The model's sheets ---------------------------------------------------------------------


class Sheets:
    """The stock model's triangles in connected sheets (sharing corners at the file's
    millimetres, across pieces): the largest one is the skin."""

    def __init__(self, model):
        pick = model.picked()
        mirrors = np.isin(model.owner, [i for i, p in enumerate(model.pieces) if p.startswith("Mirror")])
        self.corners, self.tones, self.owner, self.faces, self.areas = (v[pick] for v in (model.corners, model.tones, model.owner, model.faces, model.areas))
        self.mirrors = mirrors[pick]
        places, ids = np.unique(np.round(self.corners.reshape(-1, 3) * 1000).astype(np.int64), axis=0, return_inverse=True)
        self.places, self.ids = places / 1000.0, ids.reshape(-1, 3)
        up = list(range(len(places)))

        def root(i):
            while up[i] != i:
                up[i] = up[up[i]]
                i = up[i]
            return i

        for a, b, c in self.ids:
            up[root(a)] = up[root(b)] = root(c)
        # (Joined by an edge's corners only within the outside or the inside: the insides of a
        # welded skin are a sheet of their own already.)
        self.sheet = np.array([root(i) for i in self.ids[:, 0]])
        names, which = np.unique(self.sheet, return_inverse=True)
        sizes = np.bincount(which, weights=self.areas * np.isin(self.tones, SKIN_TONES + [TONE["Dark"]]))
        self.skin = self.sheet == names[sizes.argmax()]
        self.sharp = math.radians(model.smooth or car.SMOOTH_ANGLE)

    def edges(self, pick):
        """The picked triangles by edge: {(low, high): [(triangle, running low to high)]}."""
        out = {}
        for t in np.flatnonzero(pick):
            for k in range(3):
                a, b = self.ids[t, k], self.ids[t, (k + 1) % 3]
                out.setdefault((min(a, b), max(a, b)), []).append((t, a < b))
        return out


def seams(sheets):
    """(open edges, T-junctions, edges in more than two triangles) of the skin, each as
    points."""
    edges = sheets.edges(sheets.skin)
    p = sheets.places
    open_ = [e for e, uses in edges.items() if len(uses) == 1]
    many = [p[list(e)].mean(0) for e, uses in edges.items() if len(uses) > 2]
    rim = np.unique(np.array(open_, dtype=int).reshape(-1))
    tees = []
    for a, b in open_:
        d = p[b] - p[a]
        t = (p[rim] - p[a]) @ d / max(d @ d, 1e-12)
        off = np.linalg.norm(p[a] + t[:, None] * d - p[rim], axis=1)
        tees += [tuple(p[i]) for i in rim[(t > 0.001) & (t < 0.999) & (off < 1.5e-3)]]
    return [p[list(e)].mean(0) for e in open_], sorted(set(tees)), many


def unevenness(sheets):
    """How far the skin's corners lie off the smooth surface through their neighbours (mm),
    and how far their shading turns off it (degrees): (places, off, turned). Neighbours
    are gathered over edges flatter than the smooth angle, two rings of them; corners by a
    fold or an opening, with too few, are left out."""
    pick = sheets.skin & np.isin(sheets.tones, SKIN_TONES)
    edges = sheets.edges(pick)
    near, folded = {}, set()
    for (a, b), uses in edges.items():
        if len(uses) == 2 and sheets.faces[uses[0][0]] @ sheets.faces[uses[1][0]] > math.cos(sheets.sharp):
            near.setdefault(a, set()).add(b)
            near.setdefault(b, set()).add(a)
        else:
            folded |= {a, b}
    normals = np.zeros((len(sheets.places), 3))
    for t in np.flatnonzero(pick):
        c = sheets.corners[t]
        for k in range(3):
            u, v = c[(k + 1) % 3] - c[k], c[(k + 2) % 3] - c[k]
            angle = math.acos(max(-1, min(1, u @ v / max(np.linalg.norm(u) * np.linalg.norm(v), 1e-12))))
            normals[sheets.ids[t, k]] += angle * sheets.faces[t]
    places, off, turned = [], [], []
    for v, ring in near.items():
        if v in folded or len(ring) < 3:
            continue
        around = set(ring)
        for u in ring:
            if u not in folded:
                around |= near[u]
        around.discard(v)
        if len(around) < 8:
            continue
        n = normals[v] / max(np.linalg.norm(normals[v]), 1e-12)
        x = np.cross(n, (0, 0, 1.0) if abs(n[2]) < 0.9 else (1.0, 0, 0))
        x /= np.linalg.norm(x)
        y = np.cross(n, x)
        d = sheets.places[list(around)] - sheets.places[v]
        u, w, z = d @ x, d @ y, d @ n
        size = np.sqrt((u**2 + w**2).mean())
        u, w = u / size, w / size
        weight = np.exp(-(u**2 + w**2) / 2)
        fit = np.linalg.lstsq(np.stack([np.ones_like(u), u, w, u * u, u * w, w * w], 1) * weight[:, None], z * weight, rcond=1e-6)[0]
        places.append(sheets.places[v])
        off.append(abs(fit[0]) * 1000)
        turned.append(math.degrees(math.atan(math.hypot(fit[1], fit[2]) / size)))
    return np.array(places), np.array(off), np.array(turned)


def spots(places, score, count, apart=0.12):
    """The highest scores' places, `apart` from each other, the car's right side only."""
    out = []
    for i in np.argsort(-score):
        if places[i][1] >= -1e-6 and all(np.linalg.norm(places[i] - places[j]) > apart for j in out):
            out.append(i)
            if len(out) == count:
                break
    return out


def worst(model, count=10):
    """The most uneven places, for the pictures' marks."""
    places, off, turned = unevenness(Sheets(model))
    return [places[i] for i in spots(places, off / 0.5 + turned / 3, count)]


def tree(corners):
    return BVHTree.FromPolygons([Vector(p) for p in corners.reshape(-1, 3)], np.arange(3 * len(corners)).reshape(-1, 3).tolist())


def within(skin, p):
    """Whether a point is inside the closed skin: by how often rays leave it."""
    votes = 0
    for d in ((0.02, 0.031, 1.0), (0.05, 1.0, 0.023), (0.031, -1.0, 0.052)):
        d = Vector(d).normalized()
        at, crossings = Vector(p), 0
        while crossings < 40:
            hit = skin.ray_cast(at, d)[0]
            if hit is None:
                break
            crossings += 1
            at = hit + d * 2e-4
        votes += crossings % 2
    return votes >= 2


def windows(model, sheets):
    """The hollows in the side windows' outlines (frame and all) as they show in the
    standard views: [(depth in mm, view, place)], the deepest of each. An outline bulges
    everywhere; a stretch running inside the straight line between its neighbours is a
    hollow (a raked rear edge or a kinked belt may be meant)."""
    dark = sheets.skin & np.isin(sheets.tones, [TONE["Glass"], TONE["Dark"]]) & (sheets.corners[..., 1].min(1) > 0.25)
    edges = sheets.edges(dark)
    up = {}

    def root(i):
        while up.setdefault(i, i) != i:
            i = up[i]
        return i

    for uses in edges.values():
        for t, _ in uses[1:]:
            up[root(t)] = root(uses[0][0])
    glass = (sheets.tones == TONE["Glass"]) & (np.abs(sheets.faces[:, 1]) > 0.55)
    size = {}
    for t in np.flatnonzero(dark):
        size[root(t)] = size.get(root(t), 0.0) + sheets.areas[t] * glass[t]
    out = []
    for opening in [r for r, s in size.items() if s > 0.03]:
        follow = {}
        for (a, b), uses in edges.items():
            if len(uses) == 1 and root(uses[0][0]) == opening:
                follow[a if uses[0][1] else b] = b if uses[0][1] else a
        loops = []
        while follow:
            loop = [next(iter(follow))]
            while loop[-1] in follow:
                loop.append(follow.pop(loop[-1]))
            loops.append(loop[:-1])
        loop = sheets.places[max(loops, key=len)]
        fine = np.concatenate([loop + (np.roll(loop, -1, 0) - loop) * t for t in (0.0, 0.25, 0.5, 0.75)])
        for name in ("side", "front34", "low34", "rear34", "lowrear34"):
            v = look.view(name, model, (4000, 2000))
            x, y, z = v.place(fine)
            p = np.stack([x, y], 1)
            metre = v.scale if v.ortho else v.scale * float(np.median(z))
            hull = [p[p[:, 0].argmin()]]  # (gift wrapping: few corners)
            while True:
                d = p - hull[-1]
                best = d[0]
                for e in d:
                    cross = best[0] * e[1] - best[1] * e[0]
                    if not best.any() or cross < 0 or (cross == 0 and e @ e > best @ best):
                        best = e
                at_ = hull[-1] + best
                if np.allclose(at_, hull[0]) or len(hull) > 400:
                    break
                hull.append(at_)
            a, b = np.array(hull), np.roll(hull, -1, 0)
            away = np.full(len(p), np.inf)
            for i, j in zip(a, b):
                e = j - i
                t = np.clip((p - i) @ e / max(e @ e, 1e-9), 0, 1)
                away = np.minimum(away, np.linalg.norm(i + t[:, None] * e - p, axis=1))
            i = int(away.argmax())
            out.append((1000 * away[i] / metre, name, fine[i]))
    return out


# --- Outlines -------------------------------------------------------------------------------


class Sections:
    """Heights and widths of the stock model as `models_follow_their_outlines` takes them."""

    def __init__(self, model):
        self.c = model.corners[model.picked()]
        self.tones = model.tones[model.picked()]
        mirror = [i for i, p in enumerate(model.pieces) if p.startswith("Mirror")]
        self.body = ~np.isin(model.owner[model.picked()], mirror)

    def top(self, x, a=0.0, tones=None):
        """The highest triangle over (x, a), and its tone."""
        c = self.c
        near = (c[..., 0].min(1) <= x) & (c[..., 0].max(1) >= x) & (c[..., 1].min(1) <= a + 1e-9) & (c[..., 1].max(1) >= a - 1e-9)
        if tones is not None:
            near &= np.isin(self.tones, tones)
        i = np.flatnonzero(near)
        p, q, r = c[i, 0], c[i, 1], c[i, 2]
        d = (q[:, 1] - p[:, 1]) * (r[:, 0] - p[:, 0]) - (r[:, 1] - p[:, 1]) * (q[:, 0] - p[:, 0])
        ok = np.abs(d) > 1e-9
        i, p, q, r, d = i[ok], p[ok], q[ok], r[ok], d[ok]
        u = ((a - p[:, 1]) * (r[:, 0] - p[:, 0]) - (r[:, 1] - p[:, 1]) * (x - p[:, 0])) / d
        v = ((q[:, 1] - p[:, 1]) * (x - p[:, 0]) - (a - p[:, 1]) * (q[:, 0] - p[:, 0])) / d
        ok = (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9)
        if not ok.any():
            return None, None
        z = (p[:, 2] + u * (q[:, 2] - p[:, 2]) + v * (r[:, 2] - p[:, 2]))[ok]
        return float(z.max()), int(self.tones[i[ok][z.argmax()]])

    def cut(self, x, pick=None):
        """(across, height) of the edges where the triangles cross station x."""
        c = self.c if pick is None else self.c[pick]
        out = []
        for j, k in ((0, 1), (1, 2), (2, 0)):
            a, b = c[:, j], c[:, k]
            ok = ((a[:, 0] - x) * (b[:, 0] - x) <= 0) & (a[:, 0] != b[:, 0])
            t = ((x - a[ok, 0]) / (b[ok, 0] - a[ok, 0]))[:, None]
            out.append((a[ok] + (b[ok] - a[ok]) * t)[:, 1:])
        return np.concatenate(out)

    def half(self, x, under):
        s = self.cut(x)
        s = s[s[:, 1] < under]
        return float(s[:, 0].max()) if len(s) else 0.0


def rims(sheets, of):
    """The connected parts of the triangles `of`, each with the points of its edges (n, 2, 3)."""
    edges = sheets.edges(of)
    up = {}

    def root(i):
        while up.setdefault(i, i) != i:
            i = up[i]
        return i

    for uses in edges.values():
        for t, _ in uses[1:]:
            up[root(t)] = root(uses[0][0])
    out = {}
    for (a, b), uses in edges.items():
        if len(uses) == 1:
            out.setdefault(root(uses[0][0]), []).append((sheets.places[a], sheets.places[b]))
    parts = {}
    for t in np.flatnonzero(of):
        parts.setdefault(root(t), []).append(t)
    return [(np.array(parts[k]), np.array(e)) for k, e in out.items()]


def pillars(sheets, heights=5):
    """The A pillar's width on the right: at some heights from its foot to its top, the way
    from the side window's front edge (its dark frame's) to the windscreen's glass, metres:
    [(height, width, place)]. Two outlines drawn in different views may nearly touch there."""
    glass = sheets.skin & (sheets.tones == TONE["Glass"]) & (sheets.corners[..., 0].min(1) > 0.9)  # (not a head lamp's)
    dark = sheets.skin & np.isin(sheets.tones, [TONE["Glass"], TONE["Dark"]]) & (sheets.corners[..., 1].min(1) > 0.25)
    middle = [(t, e) for t, e in rims(sheets, glass) if sheets.corners[t][..., 1].min() < 0.02 and sheets.areas[t].sum() > 0.05]
    beside = glass & (np.abs(sheets.faces[:, 1]) > 0.55)
    side = [(t, e) for t, e in rims(sheets, dark) if (sheets.areas[t] * beside[t]).sum() > 0.05]
    if not middle or not side:
        return []
    screen = min(middle, key=lambda m: m[1][..., 0].mean())[1]
    window = min(side, key=lambda m: m[1][..., 0].min())
    ahead = glass & (sheets.faces[:, 0] < -0.3) & (np.abs(sheets.faces[:, 1]) < 0.4)
    joined = (sheets.areas[window[0]] * ahead[window[0]]).sum() > 0.1  # (they touch: one opening)
    window = window[1]
    fine = lambda e: np.concatenate([e[:, 0] + (e[:, 1] - e[:, 0]) * t for t in np.linspace(0, 1, 12)])  # noqa: E731
    screen, window = fine(screen), fine(window)
    screen = screen[screen[:, 1] > 0.25]
    low = max(screen[screen[:, 1] > 0.8 * screen[:, 1].max(), 2].min(), window[:, 2].min())
    high = min(screen[:, 2].max(), window[:, 2].max())
    out = []
    for z in np.linspace(low, high, heights + 2)[1:-1]:
        near = window[np.abs(window[:, 2] - z) < 0.008]
        if len(near):
            way = np.linalg.norm(near[:, None] - screen[None], axis=2).min(axis=1)
            if way.min() > 0.3:  # (no pillar there)
                continue
            out.append((z, 0.0 if joined else float(way.min()), near[way.argmin()]))
    return out


def thinned(points, off):
    """The points a line needs to stay within `off` of them all (Douglas-Peucker, heights)."""
    if len(points) < 3:
        return points
    (x0, y0), (x1, y1) = points[0], points[-1]
    gap = [abs(y - (y0 + (y1 - y0) * (x - x0) / max(x1 - x0, 1e-9))) for x, y in points]
    i = int(np.argmax(gap))
    if gap[i] <= off:
        return [points[0], points[-1]]
    return thinned(points[: i + 1], off)[:-1] + thinned(points[i:], off)


def outlines(model):
    """The deck, cabin and plan the model has, as `Body` wants them; None for a cabin where
    the middle has no windscreen."""
    s, d = Sections(model), model.dims
    length = d["LENGTH"]
    ends = [0.004, 0.008, 0.015, 0.025, 0.04, 0.06, 0.08]
    xs = sorted({round(x, 3) for x in [*ends, *(length - e for e in ends), *np.arange(0.10, length - 0.09, 0.02)]})
    top = [(x, *s.top(x)) for x in xs]
    top = [(x, z, t) for x, z, t in top if z is not None]
    glass = [x for x, _, t in top if t == TONE["Glass"]]
    cabin = None
    deck = [(x, z) for x, z, _ in top]
    if glass:
        start = glass[0] - 0.01
        rear = [x for x in glass if x > glass[0] + 1.0]
        side = s.body & (s.tones == TONE["Glass"]) & (np.abs(s.c[..., 1].mean(1)) > 0.3)
        n = np.cross(s.c[:, 1] - s.c[:, 0], s.c[:, 2] - s.c[:, 0])
        side &= np.abs(n[:, 1]) > 0.55 * np.linalg.norm(n, axis=1)
        if rear:
            end = rear[-1] + 0.01
            cabin = thinned([(x, z) for x, z, _ in top if start <= x <= end], 0.003)
            # Under the greenhouse the deck is the belt: the side glass's foot.
            foot = []
            for x in np.arange(start + 0.02, end, 0.04):
                c = s.cut(x, side)
                # (Not where a pillar cuts the glass off higher up, nor behind the side glass.)
                if len(c) and (not foot or abs(c[:, 1].min() - foot[-1][1]) < 0.04):
                    foot.append((round(float(x), 3), float(c[:, 1].min())))
            ahead, behind = [p for p in deck if p[0] < start], [p for p in deck if p[0] > end]
            if foot:
                foot = [(start + 0.01, foot[0][1])] + foot + [(end - 0.005, foot[-1][1])]
            deck = thinned(ahead, 0.002) + thinned(foot, 0.004) + thinned(behind, 0.002)
        else:
            screen = [p for p in top if p[2] == TONE["Glass"]]
            last = next((i for i, (p, q) in enumerate(zip(screen, screen[1:])) if q[0] - p[0] > 0.05), len(screen) - 1)
            cabin = [screen[0][:2], screen[last][:2]]
            deck = thinned([p for p in deck if not cabin[0][0] < p[0] < cabin[1][0]], 0.002)
    else:
        deck = thinned(deck, 0.002)
    deck = [(0.0, deck[0][1]), *deck, (length, deck[-1][1])]
    plan = [(x, s.half(x, height(deck, x))) for x in xs]
    # Across a wheel's opening the body as it is on both sides of it.
    for axle, x0 in enumerate((d["FRONT_OVERHANG"], d["FRONT_OVERHANG"] + d["WHEELBASE"])):
        r = d["RADIUS"][axle] + 0.06
        a, b = (height(plan, x) for x in (x0 - r, x0 + r))
        plan = [(x, max(w, a + (b - a) * (x - x0 + r) / (2 * r)) if abs(x - x0) < r else w) for x, w in plan]
    plan = [(0.0, plan[0][1]), *thinned(plan, 0.004), (length, plan[-1][1])]
    return deck, cabin, plan


def ron(name, points):
    """An outline as the chassis' file has it."""
    pairs = [f"({round(x, 3)}, {round(y, 3)})," for x, y in points]
    return "\n".join([f"{name}: [", *("    " + " ".join(pairs[i : i + 5]) for i in range(0, len(pairs), 5)), "],"])


# --- The report -----------------------------------------------------------------------------


def at(p):
    return f"(x {p[0]:.2f}, a {p[1]:+.2f}, z {p[2]:.2f})"


def some(points, count=4):
    points = list(points)
    step = max(1, len(points) // count)
    return "; ".join(at(p) for p in points[::step][:count])


def report(model, print_outlines):
    c = chassis(model.car)
    line = lambda ok, text: print(("  ok    " if ok else "  LOOK  ") + text)  # noqa: E731
    print(f"{model.name}, building coordinates in metres (x behind the nose, a right, z up)\n\nTriangles")
    limit = int(number("src/body.rs", r"\(300\.\.(\d+)\)\.contains"))
    count = lambda **dress: int(model.picked(**dress).sum())  # noqa: E731
    stock = count()
    line(stock < limit, f"stock {stock}, limit {limit}")
    extra = f"  with add-ons {count(add_ons=True)}"
    if any(p in car.WIDE for p in model.pieces):
        extra += f", widebody {count(wide=True)}"
    if any(p in car.SPORT for p in model.pieces):
        extra += f", hot version {count(sport=True)}, with everything on {count(sport=True, add_ons=True, wide=True)}"
    print("      " + extra)
    per = {p: int((model.owner == i).sum()) for i, p in enumerate(model.pieces)}
    print("        " + ", ".join(f"{p} {n}" for p, n in sorted(per.items(), key=lambda e: -e[1])))

    print("\nThe skin (the largest connected sheet; `export` checks a welded one itself)")
    sheets = Sheets(model)
    open_, tees, many = seams(sheets)
    line(not open_, f"{len(open_)} open edges" + (f", e.g. {some(open_)}" if open_ else ""))
    line(not tees, f"{len(tees)} T-junctions" + (f", e.g. {some(tees)}" if tees else ""))
    line(not many, f"{len(many)} edges in more than two triangles" + (f", e.g. {some(many)}" if many else ""))
    skin = sheets.skin & np.isin(sheets.tones, SKIN_TONES)
    long = np.linalg.norm(np.roll(sheets.corners, -1, 1) - sheets.corners, axis=-1).max(1)
    slivers = np.flatnonzero(skin & (2 * sheets.areas / np.maximum(long, 1e-9) < 1.5e-3))
    line(len(slivers) < 40, f"{len(slivers)} slivers under 1.5 mm high" + (f", e.g. {some(sheets.corners[slivers].mean(1))}" if len(slivers) else ""))
    places, off, turned = unevenness(sheets)
    if len(places):
        print(f"        off the smooth surface through their neighbours: half the corners under {np.median(off):.2f} mm and {np.median(turned):.1f} degrees,")
        print(f"        1 in 20 over {np.quantile(off, 0.95):.2f} mm or {np.quantile(turned, 0.95):.1f} degrees; the worst (sheet --marks shows them):")
        for i in spots(places, off / 0.5 + turned / 3, 10):
            print(f"          {off[i]:5.2f} mm {turned[i]:5.1f} degrees {at(places[i])}")

    print("\nThe side windows' outlines")
    hollows = windows(model, sheets)
    if hollows:
        deep = max(hollows, key=lambda h: h[0])
        line(deep[0] < 4, f"hollow by {deep[0]:.0f} mm at most, in {deep[1]} at {at(deep[2])}: " + ", ".join(f"{name} {d:.0f}" for d, name, _ in hollows))
        print("        (a kinked belt or a raked rear edge may be meant; look with sheet --close)")
    else:
        print("        none found (glass on the skin's sides, framed by paint)")

    widths = pillars(sheets)
    if widths:
        print("The A pillar, from the side window's edge to the windscreen's glass")
        line(min(w for _, w, _ in widths) > 0.04, "from its foot up: " + ", ".join(f"{1000 * w:.0f} mm (z {z:.2f})" for z, w, _ in widths))

    print("\nLeft and right")
    pick = model.picked()
    mirrors = np.isin(model.owner, [i for i, p in enumerate(model.pieces) if p.startswith("Mirror")]) | (model.tones == TONE["Mirror"])
    inner = mirrors & (np.abs(model.corners[..., 1].mean(1)) < 0.2)
    if inner.any():  # (the interior mirror, turned to the driver, on its stem)
        middle = model.corners[inner].mean((0, 1))
        mirrors |= np.linalg.norm(model.corners.mean(1) - middle, axis=1) < 0.2
    keys = {tuple(k) for k in np.round(model.corners[pick & ~mirrors].reshape(-1, 3) * 1000).astype(int).tolist()}
    lone = [k for k in keys if not any((k[0] + i, -k[1] + j, k[2] + m) in keys for i in (0, -1, 1) for j in (0, -1, 1) for m in (0, -1, 1))]
    lone = [k for k in lone if abs(k[1]) > 1]
    line(not lone, f"{len(lone)} corners without their mirror image (mirrors aside)" + (f", e.g. {some([np.array(k) / 1000 for k in lone])}" if lone else ""))
    mean = float(model.corners[pick][..., 1].mean())
    line(abs(mean) < 1e-3, f"the corners' mean across {1000 * mean:+.2f} mm (the test allows 1)")

    print("\nThrough each other")
    skin_tree = tree(sheets.corners[sheets.skin])
    loose = np.unique(sheets.sheet[~sheets.skin & ~sheets.mirrors & ~np.isin(sheets.tones, INSIDES)])
    sunk, through = [], []
    for s in loose:
        pick_ = (sheets.sheet == s) & ~sheets.skin
        points = np.unique(np.concatenate([sheets.corners[pick_].reshape(-1, 3), sheets.corners[pick_].mean(1)]), axis=0)
        dist, side = [], []
        for p in points:
            hit, n, _, d = skin_tree.find_nearest(Vector(p))
            dist.append(d)
            side.append((Vector(p) - hit).dot(n))
        dist, side = np.array(dist), np.array(side)
        if dist.max() < 0.015:  # a detail lying on the skin
            if side.max() > 1e-3:  # (else it is inside, a mirror's foot on the glass)
                sunk += [tuple(p) for p in points[side < -1.1e-3]]
        else:
            out = np.array([not within(skin_tree, p) for p in points])
            if 0 < out.sum() < len(out):
                tone = look.TONES[np.bincount(sheets.tones[pick_]).argmax()]
                through.append((model.pieces[sheets.owner[pick_][0]], tone, int(out.sum()), len(out), points[out].mean(0)))
    line(len(sunk) < 20, f"{len(sunk)} points of details (lamps, lines) lie under the skin" + (f", e.g. {some(sunk)}" if sunk else ""))
    if through:
        print("        parts partly out of the skin (right for what's mounted in it; a box meant to be inside isn't):")
        for piece, tone, n, all_, p in sorted(through, key=lambda t: -t[2])[:12]:
            print(f"          {piece} {tone}: {n} of {all_} points out, about {at(p)}")
    boxes = stand_ins(model)
    if len(c["cabin"]) <= 2 or len(open_) > 300:
        why = "the car is open" if len(c["cabin"]) <= 2 else "the skin has too many gaps to tell in from out"
        print(f"        the game's dash and seats: not measured ({why}); see sheet --inside")
        boxes = []
    for name, centre, size in boxes:
        grid = np.array([(i, j, k) for i in range(7) for j in range(9) for k in range(4) if i in (0, 6) or j in (0, 8) or k in (0, 3)]) / (6, 8, 3) - 0.5
        points = np.array(centre) + grid * size
        out = [(p, skin_tree.find_nearest(Vector(p))[3]) for p in points if not within(skin_tree, p)]
        out = [(p, d) for p, d in out if d > 0.003]
        if out:
            p, d = max(out, key=lambda e: e[1])
            line(False, f"{name} (the game's, from chassis.ron) comes {1000 * d:.0f} mm out at {at(p)}")
        else:
            line(True, f"{name} (the game's) is inside")

    print("\nAgainst the outlines in chassis.ron (the test allows 40 mm)")
    s = Sections(model)
    bad = check = 0
    cabin = c["cabin"]
    start, end = (cabin[0][0], cabin[-1][0]) if len(cabin) > 2 else c["openings"][0][:2]
    rows = []
    for k in range(1, 10):
        x = c["bumpers"][0] + (start - c["bumpers"][0]) * k / 10
        rows.append(("bonnet", x, s.top(x)[0], height(c["deck"], x)))
        if len(cabin) > 2:
            x = start + (end - start) * k / 10
            rows.append(("roof", x, s.top(x)[0], height(cabin, x)))
        elif k > 1:
            x = end + (c["length"] - c["bumpers"][1] - end) * k / 10
            rows.append(("rear deck", x, s.top(x)[0], height(c["deck"], x)))
        x = c["length"] * k / 10
        rows.append(("half-width", x, s.half(x, height(c["deck"], x)), half_width(c, x)))
    for what in dict.fromkeys(r[0] for r in rows):
        gaps = [(1000 * ((is_ or 0) - said), x) for w, x, is_, said in rows if w == what]
        worst_ = max(gaps, key=lambda g: abs(g[0]))
        check += len(gaps)
        bad += sum(abs(g) >= 40 for g, _ in gaps)
        line(abs(worst_[0]) < 40, f"{what}: at most {worst_[0]:+.0f} mm (at x {worst_[1]:.2f}); " + " ".join(f"{g:+.0f}" for g, _ in gaps))
    if bad:
        print(f"        {bad} of the test's {check} places fail: `measure --outlines` prints the model's own")
    if print_outlines:
        deck, cab, plan = outlines(model)
        print("\nThe model's outlines, for chassis.ron (deck and cabin along the middle, the deck under the\ngreenhouse the side glass's foot; the plan's half-widths under the deck)")
        print(ron("deck", deck))
        print(ron("cabin", cab or []))
        print(ron("plan", plan))
