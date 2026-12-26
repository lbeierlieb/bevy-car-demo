"""Looks at built car models: see `look.sh` for the commands.

It draws the `.model` files themselves with a small rasteriser of its own (numpy, no ray
tracing): the triangles, tones and smooth normals are the game's (`shade`, as `shade` in
`src/body/model.rs`), so what looks wrong here looks wrong there. It has no shadows on the car
nor reflections of it in itself; `--fine` renders with Cycles instead.

Building coordinates as in the car scripts: x behind the nose, a to the right, z up.
"""

import argparse
import ast
import json
import math
import os
import re
import subprocess
import sys
import time
import warnings
from concurrent.futures import ThreadPoolExecutor

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import bpy  # noqa: E402
import car  # noqa: E402

warnings.filterwarnings("ignore", category=DeprecationWarning)
TONES = list(car.TONES)


def linear(color):
    """The game's tones are sRGB, the light here (and Cycles') is linear: without this the
    black trim looks grey and the red lenses pale."""
    c = np.array(color, float)
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


COLORS = linear([car.TONES[t] for t in TONES])
PAINTS = {"red": (0.42, 0.02, 0.018), "grey": (0.42, 0.42, 0.42), "blue": (0.03, 0.11, 0.33), "yellow": (0.75, 0.45, 0.01), "slate": (0.16, 0.19, 0.23)}
TYRE, RIM = len(TONES), len(TONES) + 1  # the preview wheels' tones
STAND_IN = len(TONES) + 2  # the game's interior (`--inside`)
MARK = len(TONES) + 3
EXTRA = np.array([(0.015, 0.015, 0.016), (0.42, 0.43, 0.45), (0.05, 0.55, 0.1), (1.0, 0.0, 0.9)])


# --- Models ---------------------------------------------------------------------------------


class Model:
    """A `.model` file: `corners` (n, 3, 3) in building coordinates, each triangle's tone
    and piece; `dims`, the chassis' numbers from the car's script."""

    def __init__(self, name):
        self.name = name
        path, _, revision = name.partition("@")
        if path.endswith(".model"):
            with open(os.path.join(os.environ.get("LOOK_FROM", "."), path)) as f:
                text = f.read()
            self.car = os.path.basename(path)[: -len(".model")].split("-")[0]  # (a version: tessel-2.0R)
        else:
            self.car = path
            file = f"src/catalogue/models/{path}.model"
            if revision:
                text = subprocess.run(["git", "-C", REPO, "show", f"{revision}:{file}"], check=True, capture_output=True, text=True).stdout
            else:
                with open(os.path.join(REPO, file)) as f:
                    text = f.read()
        self.dims = dims(self.car)
        self.smooth = 0.0
        pieces, corners, tones, owner, verts = [], [], [], [], []
        for line in text.splitlines():
            kind, *rest = line.split()
            if kind == "smooth":
                self.smooth = float(rest[0])
            elif kind == "piece":
                pieces.append(rest[0])
                verts = []
            elif kind == "v":
                x, y, z = (float(c) / 1000 for c in rest)
                verts.append((x, y, z))
            elif kind == "t":
                a, b, c, tone = map(int, rest)
                corners.append((verts[a], verts[b], verts[c]))
                tones.append(tone)
                owner.append(len(pieces) - 1)
        game = np.array(corners)
        middle = self.dims["FRONT_OVERHANG"] + self.dims["WHEELBASE"] / 2
        # (The game's frame: x right, y up, z back from midway between the axles.)
        self.corners = np.stack([game[..., 2] + middle, game[..., 0], game[..., 1]], axis=-1)
        self.tones, self.owner, self.pieces = np.array(tones), np.array(owner), pieces
        self.faces = np.cross(self.corners[:, 1] - self.corners[:, 0], self.corners[:, 2] - self.corners[:, 0])
        self.areas = np.linalg.norm(self.faces, axis=1) / 2
        self.faces /= np.maximum(2 * self.areas, 1e-12)[:, None]

    def picked(self, add_ons=False, wide=False, without=(), sport=False):
        """Which triangles a dress shows: the stock pieces, the add-ons or the widebody
        pieces with them; `sport`: as the hot version leaves the factory, with its own make of
        the bumpers, the skirts and the roof spoiler."""
        out = np.zeros(len(self.tones), bool)
        for i, piece in enumerate(self.pieces):
            show = True
            if piece in car.ADD_ONS:
                show = add_ons or (sport and piece.split(".")[0] in ("SideSkirt", "RearSpoiler"))
            elif piece in car.SPORT:
                show = sport
            elif sport and "Sport" + piece in self.pieces:
                show = False
            elif piece in car.WIDE:
                show = wide
            elif piece in car.REPLACES.values() and wide and "Wide" + piece in self.pieces:
                show = False
            if show and piece.split(".")[0] not in without:
                out |= self.owner == i
        return out


def dims(name):
    """The chassis' numbers a car's script starts with (LENGTH, WHEELBASE, TRACK...)."""
    out = {}
    path = os.path.join(HERE, f"{name}.py")
    if not os.path.exists(path):
        sys.exit(f"{name}: no script tools/models/{name}.py (a model file is named after its car: tessel.model)")
    with open(path) as f:
        for node in ast.parse(f.read()).body:
            if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
                try:
                    out[node.targets[0].id] = ast.literal_eval(node.value)
                except ValueError:
                    pass
    missing = [k for k in ("LENGTH", "FRONT_OVERHANG", "WHEELBASE", "TRACK", "RADIUS", "TIRE_WIDTH") if k not in out]
    if missing:
        sys.exit(f"{name}: tools/models/{name}.py has no plain {', '.join(missing)} (a rig? this is for the catalogue's cars)")
    return out


def shade(model, angle=None):
    """Each corner's normal as the game shades it (`model::shade`): within a piece, over
    edges flatter than the model's `smooth` angle (or `angle`) between faces of one tone."""
    n = len(model.tones)
    normals = np.repeat(model.faces[:, None], 3, axis=1)
    angle = model.smooth if angle is None else angle
    if angle <= 0:
        return normals
    keys = np.round(model.corners * 1000).astype(np.int64)
    ids = np.unique(np.concatenate([np.repeat(model.owner[:, None], 3, axis=1).reshape(-1, 1), keys.reshape(-1, 3)], axis=1), axis=0, return_inverse=True)[1].reshape(n, 3)
    edges = {}
    for t in range(n):
        for k in range(3):
            a, b = ids[t, k], ids[t, (k + 1) % 3]
            edges.setdefault((min(a, b), max(a, b)), []).append((t, k))
    fans = list(range(3 * n))

    def root(i):
        while fans[i] != i:
            fans[i] = fans[fans[i]]
            i = fans[i]
        return i

    cos = math.cos(math.radians(angle))
    for group in edges.values():
        if len(group) != 2:
            continue
        (s, i), (t, j) = group
        if ids[s, i] != ids[t, (j + 1) % 3] or model.tones[s] != model.tones[t] or model.faces[s] @ model.faces[t] <= cos:
            continue
        for k, m in ((i, (j + 1) % 3), ((i + 1) % 3, j)):
            fans[root(3 * s + k)] = root(3 * t + m)
    fans = np.array([root(i) for i in range(3 * n)])
    p = model.corners
    u, v = np.roll(p, -1, axis=1) - p, np.roll(p, 1, axis=1) - p
    cosine = (u * v).sum(-1) / np.maximum(np.linalg.norm(u, axis=-1) * np.linalg.norm(v, axis=-1), 1e-12)
    share = (np.arccos(np.clip(cosine, -1, 1))[..., None] * normals).reshape(-1, 3)
    sums = np.zeros((3 * n, 3))
    np.add.at(sums, fans, share)
    out = sums[fans]
    return (out / np.maximum(np.linalg.norm(out, axis=1), 1e-12)[:, None]).reshape(n, 3, 3)


def wheels(d, wide=False):
    """The preview wheels: a tyre and a plain rim disc each: (corners, tones)."""
    corners, tones = [], []
    track, radius, width = (d.get("WIDE_" + k, d[k2]) if wide else d[k2] for k, k2 in (("TRACK", "TRACK"), ("RADIUS", "RADIUS"), ("TIRE", "TIRE_WIDTH")))
    n, up = 32, d.get("WIDE_LOWERED", 0.0) if wide else 0.0  # (a lower body: its wheels sit higher in it)
    for axle, x in enumerate((d["FRONT_OVERHANG"], d["FRONT_OVERHANG"] + d["WHEELBASE"])):
        r, half = radius[axle], width[axle] / 2
        rim = r * 0.70
        # From the outside in: (out from the wheel's middle, radius, tone of the band to the next).
        profile = [(half - 0.05, 0.0, RIM), (half - 0.03, rim * 0.93, RIM), (half - 0.004, rim, TYRE), (half, (rim + r) / 2, TYRE), (half - 0.025, r, TYRE), (-half + 0.025, r, TYRE), (-half, rim, TYRE), (-half + 0.03, 0.0, TYRE)]
        for side in (1, -1):
            ring = lambda o, q: [(x + q * math.cos(2 * math.pi * i / n), side * (track[axle] / 2 + o), up + r + q * math.sin(2 * math.pi * i / n)) for i in range(n)]  # noqa: E731, B023
            rings = [ring(o, q) for o, q, _ in profile]
            for (_, _, tone), a, b in zip(profile, rings, rings[1:]):
                for i in range(n):
                    j = (i + 1) % n
                    dark = tone == RIM and i % 4 == 0  # (gaps, so its turn shows)
                    for tri in ((a[i], b[i], b[j]), (a[i], b[j], a[j])):
                        corners.append(tri if side < 0 else tri[::-1])
                        tones.append(TYRE if dark else tone)
    return np.array(corners), np.array(tones)


# --- The rasteriser -------------------------------------------------------------------------


class View:
    """A camera: `place(points)` -> (pixel x, pixel y, depth), `towards(points)` -> unit
    directions to the eye."""

    def __init__(self, size, eye=None, target=None, lens=50.0, right=None, up=None, out=None, scale=1.0, origin=(0, 0)):
        self.size, self.ortho = size, eye is None
        if self.ortho:
            # Pixels: origin + scale * (right, -up) of a point.
            self.right, self.up, self.out = (np.array(v, float) for v in (right, up, out))
            self.scale, self.origin = scale, origin
        else:
            self.eye = np.array(eye, float)
            self.out = self.eye - np.array(target, float)
            self.out /= np.linalg.norm(self.out)
            self.right = np.cross((0, 0, 1.0), self.out)
            self.right /= np.linalg.norm(self.right)
            self.up = np.cross(self.out, self.right)
            self.scale, self.origin = lens / 36 * size[0], (size[0] / 2, size[1] / 2)

    def bigger(self, k):
        out = object.__new__(View)
        out.__dict__.update(self.__dict__)
        out.size = (self.size[0] * k, self.size[1] * k)
        out.scale, out.origin = self.scale * k, (self.origin[0] * k, self.origin[1] * k)
        return out

    def place(self, p):
        d = p if self.ortho else p - self.eye
        x, y, z = d @ self.right, d @ self.up, d @ self.out
        if not self.ortho:
            z = 1 / np.maximum(-z, 1e-3)  # (one over the distance: straight across the picture)
            x, y = x * z, y * z
        return self.origin[0] + self.scale * x, self.origin[1] - self.scale * y, z

    def rays(self):
        """Each pixel's direction away from the eye."""
        w, h = self.size
        if self.ortho:
            return np.broadcast_to(-self.out, (h, w, 3))
        x, y = np.meshgrid((np.arange(w) + 0.5 - self.origin[0]) / self.scale, (self.origin[1] - np.arange(h) - 0.5) / self.scale)
        d = x[..., None] * self.right + y[..., None] * self.up - self.out
        return d / np.linalg.norm(d, axis=-1, keepdims=True)


def raster(view, corners, cull=True):
    """(which triangle each pixel shows or -1, its place in it (barycentric))."""
    w, h = view.size
    x, y, z = view.place(corners.reshape(-1, 3))
    x, y, z = x.reshape(-1, 3), y.reshape(-1, 3), z.reshape(-1, 3)
    area = (x[:, 1] - x[:, 0]) * (y[:, 2] - y[:, 0]) - (x[:, 2] - x[:, 0]) * (y[:, 1] - y[:, 0])
    x0, x1 = np.ceil(x.min(1) - 0.5).clip(0), np.floor(x.max(1) - 0.5).clip(max=w - 1)
    y0, y1 = np.ceil(y.min(1) - 0.5).clip(0), np.floor(y.max(1) - 0.5).clip(max=h - 1)
    ok = (x1 >= x0) & (y1 >= y0) & (np.abs(area) > 1e-9)
    if not view.ortho:
        ok &= z.max(1) < 100  # (not what reaches behind the eye, from the driver's seat)
    if cull:
        ok &= area < 0  # (counter-clockwise, y down)
    pick = np.flatnonzero(ok)
    shown, depth, where = np.full(w * h, -1, np.int64), np.full(w * h, -np.inf), np.zeros((w * h, 3))
    # In lots of about a million pixels to try.
    wide, high = (x1 - x0 + 1).astype(np.int64), (y1 - y0 + 1).astype(np.int64)
    lots = np.cumsum(wide[pick] * high[pick]) // 1_500_000
    for lot in np.unique(lots):
        t = pick[lots == lot]
        count = wide[t] * high[t]
        tri = np.repeat(t, count)
        k = np.arange(count.sum()) - np.repeat(np.cumsum(count) - count, count)
        px, py = x0[tri] + k % wide[tri] + 0.5, y0[tri] + k // wide[tri] + 0.5
        a = area[tri]
        b1 = ((px - x[tri, 0]) * (y[tri, 2] - y[tri, 0]) - (x[tri, 2] - x[tri, 0]) * (py - y[tri, 0])) / a
        b2 = ((x[tri, 1] - x[tri, 0]) * (py - y[tri, 0]) - (px - x[tri, 0]) * (y[tri, 1] - y[tri, 0])) / a
        inside = (b1 >= -1e-9) & (b2 >= -1e-9) & (b1 + b2 <= 1 + 1e-9)
        tri, px, py, b1, b2 = tri[inside], px[inside], py[inside], b1[inside], b2[inside]
        d = z[tri, 0] * (1 - b1 - b2) + z[tri, 1] * b1 + z[tri, 2] * b2
        pixel = py.astype(np.int64) * w + px.astype(np.int64)
        near = d > depth[pixel]
        tri, pixel, d, b1, b2 = tri[near], pixel[near], d[near], b1[near], b2[near]
        order = np.argsort(d, kind="stable")  # (the nearest written last)
        pixel, tri, b1, b2, d = pixel[order], tri[order], b1[order], b2[order], d[order]
        shown[pixel], depth[pixel] = tri, d
        where[pixel] = np.stack([1 - b1 - b2, b1, b2], axis=1)
    return shown.reshape(h, w), where.reshape(h, w, 3), depth.reshape(h, w)


SUN = np.array([-0.35, 0.45, 0.82]) / np.linalg.norm([-0.35, 0.45, 0.82])  # ahead, to the right


def sky(z):
    """What a surface mirrors by the height of the direction: a dark ground, a bright
    horizon, a blue sky."""
    marks = [-1, -0.05, 0.02, 0.18, 0.55, 1]
    colors = np.array([(0.10, 0.10, 0.11), (0.16, 0.16, 0.17), (0.95, 0.95, 0.93), (0.72, 0.79, 0.90), (0.36, 0.46, 0.66), (0.22, 0.32, 0.55)])
    return np.stack([np.interp(z, marks, colors[:, c]) for c in range(3)], axis=-1)


class Scene:
    """What is drawn: a model in a dress, its wheels, stand-ins and marks."""

    def __init__(self, model, how="paint", paint=None, add_ons=False, wide=False, inside=False, without=(), marks=(), boxes=(), sport=False):
        self.model, self.how = model, how
        pick = model.picked(add_ons, wide, without, sport)
        if inside:
            pick &= model.tones != TONES.index("Glass")
        w, t = wheels(model.dims, wide)
        # (Stripes on a flat model as if it were smooth: they show its shape, not its facets.)
        normals = shade(model, (model.smooth or car.SMOOTH_ANGLE) if how == "stripes" else None)
        parts = [(model.corners[pick], normals[pick], model.tones[pick], model.owner[pick]), (w, None, t, np.full(len(t), -1))]
        if len(boxes):
            tris = np.concatenate([box_faces(centre, size) for _, centre, size in boxes])
            parts.append((tris, None, np.full(len(tris), STAND_IN), np.full(len(tris), -2)))
        for p in marks:
            tris = box_faces(p, (0.028,) * 3)
            parts.append((tris, None, np.full(len(tris), MARK), np.full(len(tris), -3)))
        for i, (c, n, *_) in enumerate(parts):
            if n is None:
                f = np.cross(c[:, 1] - c[:, 0], c[:, 2] - c[:, 0])
                f /= np.maximum(np.linalg.norm(f, axis=1), 1e-12)[:, None]
                parts[i] = (c, np.repeat(f[:, None], 3, axis=1), *parts[i][2:])
        self.corners, self.normals, self.tones, self.owner = (np.concatenate([p[i] for p in parts]) for i in range(4))
        self.ground = model.dims.get("WIDE_LOWERED", 0.0) if wide else 0.0
        colors = np.concatenate([COLORS, EXTRA])
        base = PAINTS["grey"] if how != "paint" else PAINTS[paint or "red"]
        colors[TONES.index("Paint")] = base
        colors[TONES.index("Inside")] = np.array(base) * 0.6
        colors[TONES.index("Glass")] = (0.012, 0.014, 0.018)
        if how == "grey":  # (only the shape: one colour, the glass a little darker, openings dark)
            for i, name in enumerate(TONES):
                if name not in ("Paint", "Inside"):
                    colors[i] = (0.20, 0.21, 0.22) if name == "Glass" else (0.05, 0.05, 0.05) if name in ("Dark", "Trim") else (0.32, 0.32, 0.32)
        self.colors = colors

    def draw(self, view, ground=True, clear=False):
        """The picture (h, w, 3), sRGB; `clear`: no ground nor sky, and the mask of what
        is drawn too."""
        big = view.bigger(2)
        shown, where, depth = raster(big, self.corners)
        hit = shown >= 0
        t, b = shown[hit], where[hit]
        n = (self.normals[t] * b[..., None]).sum(1)
        n /= np.maximum(np.linalg.norm(n, axis=1), 1e-9)[:, None]
        rays = big.rays()
        ray = rays[hit]
        facing = -(ray * n).sum(1)
        mirror = ray + 2 * facing[:, None] * n
        tone = self.tones[t]
        color = self.colors[tone]
        light = 0.42 + 0.22 * n[:, 2:3] + 0.75 * np.clip(n @ SUN, 0, 1)[:, None]
        lit = color * light
        gloss = np.isin(tone, [TONES.index(x) for x in ("Paint", "Glass", "Lamp", "Metal", "Mirror")]) | (tone == RIM) | ((tone >= TONES.index("HeadLamp")) & (tone < len(TONES)))  # (the lenses: unlit, glossy, as `shaders/lamps.wesl` draws them off)
        if self.how == "grey":
            gloss &= tone == TONES.index("Paint")
        fresnel = 0.05 + 0.95 * (1 - np.clip(facing, 0, 1)) ** 5
        lit += (gloss * fresnel * (0.45 if self.how == "grey" else 0.85))[:, None] * sky(mirror[:, 2])
        lit += (gloss * 0.7 * np.clip(mirror @ SUN, 0, 1) ** 90)[:, None]
        lit[tone == MARK] = color[tone == MARK]
        if self.how == "stripes":
            bands = np.isin(tone, [TONES.index("Paint"), TONES.index("Glass"), TONES.index("Cladding")])
            # Even stripes by how high the mirrored direction points: straight, evenly
            # spreading lines on a clean surface.
            s = np.floor(np.degrees(np.arcsin(np.clip(mirror[bands][:, 2], -1, 1))) / 5) % 2
            shadeless = np.where(s[:, None] > 0, 0.92, 0.015)
            lit[bands] = shadeless * np.where(tone[bands] == TONES.index("Glass"), 0.6, 1.0)[:, None]
        h, w = shown.shape
        out = np.empty((h, w, 3))
        out[:] = 0.60 if view.ortho else 0
        if not view.ortho:
            out[:] = np.interp(rays[..., 2:3], (-0.001, 0.0, 0.35), (0.0, 0.62, 0.50))
            down = rays[..., 2] < -1e-3
            out[down] = 0.115
        if ground and not clear and (not view.ortho or abs(view.out[2]) < 0.5):
            # The shadow on the ground, straight along the sun's rays.
            flat = self.corners.copy()
            flat[..., 0] -= (flat[..., 2] - self.ground) * SUN[0] / SUN[2]
            flat[..., 1] -= (flat[..., 2] - self.ground) * SUN[1] / SUN[2]
            flat[..., 2] = self.ground
            if not view.ortho:
                out[(raster(big, flat, cull=False)[0] >= 0)] = 0.045
        out[hit] = lit
        out = out.reshape(h // 2, 2, w // 2, 2, 3).mean((1, 3))
        srgb = np.clip(out, 0, 1) ** (1 / 2.2)
        if not clear:
            return srgb
        return srgb, hit.reshape(h // 2, 2, w // 2, 2).mean((1, 3))

    def edges(self, view):
        """The model's lines in `view`, as a mask: its outline, where one part or tone
        meets another, and sharp folds."""
        shown, where, depth = raster(view, self.corners)
        hit = shown >= 0
        kind = np.where(hit, self.tones[shown] * 100 + np.maximum(self.owner[shown], -1), -9)
        n = np.where(hit[..., None], (self.normals[shown] * where[..., None]).sum(2), 0)
        depth = np.where(hit, depth, 0)
        out = np.zeros(shown.shape, bool)
        for axis in (0, 1):
            a, b = [slice(None)] * 2, [slice(None)] * 2
            a[axis], b[axis] = slice(None, -1), slice(1, None)
            a, b = tuple(a), tuple(b)
            fold = (n[a] * n[b]).sum(-1) < 0.75
            step = np.abs(depth[a] - depth[b]) > 0.06 if view.ortho else fold
            edge = (kind[a] != kind[b]) | ((fold | step) & (hit[a] | hit[b]))
            out[a] |= edge
        return out


def box_faces(centre, size):
    """A box's triangles (building coordinates: along, across, up), facing out."""
    c, h = np.array(centre, float), np.array(size, float) / 2
    out = []
    for axis in range(3):
        u, v = np.eye(3)[(axis + 1) % 3] * h, np.eye(3)[(axis + 2) % 3] * h
        for s in (1, -1):
            f = c + np.eye(3)[axis] * h * s
            q = [f - u - v, f + u - v, f + u + v, f - u + v]
            q = q if s > 0 else q[::-1]
            out += [(q[0], q[1], q[2]), (q[0], q[2], q[3])]
    return np.array(out)


# --- Views and pictures ---------------------------------------------------------------------

STRAIGHT = {
    # name: (the picture's right, up, towards the viewer) on (x back, a right, z up)
    "side": ((-1, 0, 0), (0, 0, 1), (0, 1, 0)),
    "left": ((1, 0, 0), (0, 0, 1), (0, -1, 0)),
    "front": ((0, -1, 0), (0, 0, 1), (-1, 0, 0)),
    "rear": ((0, 1, 0), (0, 0, 1), (1, 0, 0)),
    "top": ((-1, 0, 0), (0, -1, 0), (0, 0, 1)),
    "under": ((-1, 0, 0), (0, 1, 0), (0, 0, -1)),
}
ANGLED = {
    # name: (eye, target, lens): along ahead of the car's middle, to the right, up (m for a car 4.5 m
    # long, scaled to others)
    "front34": ((6.6, 4.6, 1.65), (0.0, 0.05, 0.60), 60),
    "rear34": ((-6.4, 4.8, 1.85), (-0.05, 0.05, 0.60), 60),
    "low34": ((6.4, 3.6, 0.55), (0.0, 0.05, 0.62), 56),
    "lowrear34": ((-6.2, 4.0, 0.70), (-0.1, 0.05, 0.62), 56),
    "nose": ((4.6, 1.7, 1.2), (1.75, 0.45, 0.55), 55),
    "tail": ((-5.0, 1.9, 1.35), (-1.7, 0.35, 0.65), 55),
    "haunch": ((-3.6, 3.2, 1.6), (-0.9, 0.5, 0.75), 45),
    "flank": ((0.5, 5.0, 1.5), (0.1, 0.0, 0.70), 38),
    "over": ((4.5, 1.2, 4.0), (0.2, 0.0, 0.7), 48),
}
# From the driver's seat, as the game opens (`DRIVER_FOV` in src/camera.rs): turned so far to the left
# and up (degrees). With --inside: nothing is drawn of the glass.
SEAT = {"seat": (0, 0), "seatleft": (38, -3), "seatright": (-38, 0), "seatback": (180, -3)}
SEAT_LENS = 18 / math.tan(0.95 / 2)  # (over the picture's shape)
SHEET = ["front34", "rear34", "low34", "lowrear34", "side", "top", "front", "rear"]


def view(name, model, size, close=None):
    """A standard view at `size` pixels; `close` (x, a, z, across): from the same side, but
    of the `across` metres round that point only."""
    d = model.dims
    if name in SEAT:
        import measure

        x, z, left = measure.chassis(model.car)["eye"]
        turn, up = np.radians(SEAT[name])
        eye = np.array((x, -left, z))
        way = np.array((-math.cos(turn) * math.cos(up), -math.sin(turn) * math.cos(up), math.sin(up)))
        return View(size, eye=eye, target=eye + way, lens=SEAT_LENS * size[1] / size[0])
    if close:
        *point, across = close
        if name in ANGLED:
            eye, target, _ = ANGLED[name]
            way = np.array((target[0] - eye[0], eye[1] - target[1], eye[2] - target[2]))
            return View(size, eye=np.array(point) + way / np.linalg.norm(way) * 4, target=point, lens=36 * 4 / across)
        right, up, out = STRAIGHT[name]
        scale = size[0] / across
        origin = (size[0] / 2 - scale * float(np.dot(point, right)), size[1] / 2 + scale * float(np.dot(point, up)))
        return View(size, right=right, up=up, out=out, scale=scale, origin=origin)
    length, middle = d["LENGTH"], d["LENGTH"] / 2
    if name in ANGLED:
        eye, target, lens = ANGLED[name]
        k = length / 4.52
        at = lambda p: (middle - p[0] * k, p[1] * k, p[2] * min(k, 1.05))  # noqa: E731
        return View(size, eye=at(eye), target=at(target), lens=lens)
    if name not in STRAIGHT:
        sys.exit(f"no view {name}: {', '.join([*STRAIGHT, *ANGLED, *SEAT])}")
    right, up, out = STRAIGHT[name]
    across = name in ("front", "rear")
    height = model.corners[..., 2].max()
    scale = size[1] / (height + 0.28) if across else size[0] / (length + 0.35)
    centre = np.array((middle, 0.0, height / 2 + 0.02))
    origin = (size[0] / 2 - scale * float(centre @ np.array(right, float)), size[1] / 2 + scale * float(centre @ np.array(up, float)))
    return View(size, right=right, up=up, out=out, scale=scale, origin=origin)


def load(path):
    """A picture as (h, w, 3) sRGB, 0 to 1."""
    image = bpy.data.images.load(os.path.abspath(path), check_existing=False)
    image.colorspace_settings.name = "Non-Color"
    w, h = image.size
    if not w:
        sys.exit(f"{path}: not a picture Blender reads (PNG, JPEG, WebP; an SVG first through rsvg-convert)")
    flat = np.empty(w * h * image.channels, np.float32)
    image.pixels.foreach_get(flat)
    p = flat.reshape(h, w, image.channels)[::-1]
    bpy.data.images.remove(image)
    if p.shape[2] == 4:  # (over white)
        return p[..., :3] * p[..., 3:] + 1 - p[..., 3:]
    return p[..., :3] if p.shape[2] >= 3 else np.repeat(p[..., :1], 3, axis=2)


def save(path, picture):
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    h, w = picture.shape[:2]
    image = bpy.data.images.new("out", w, h)
    image.colorspace_settings.name = "Non-Color"
    out = np.ones((h, w, 4), np.float32)
    out[..., :3] = np.clip(picture[::-1], 0, 1)
    image.pixels.foreach_set(out.ravel())
    image.filepath_raw, image.file_format = os.path.abspath(path), "PNG"
    image.save()
    bpy.data.images.remove(image)
    print(os.path.abspath(path))


def resized(picture, size):
    """`picture` at `size` (w, h): averaged when smaller, interpolated when larger."""
    h, w = picture.shape[:2]
    k = max(1, math.floor(min(w / size[0], h / size[1])))
    if k > 1:
        picture = picture[: h // k * k, : w // k * k].reshape(h // k, k, w // k, k, -1).mean((1, 3))
        h, w = picture.shape[:2]
    x = np.clip((np.arange(size[0]) + 0.5) * w / size[0] - 0.5, 0, w - 1)
    y = np.clip((np.arange(size[1]) + 0.5) * h / size[1] - 0.5, 0, h - 1)
    x0, y0 = x.astype(int), y.astype(int)
    x1, y1 = np.minimum(x0 + 1, w - 1), np.minimum(y0 + 1, h - 1)
    fx, fy = (x - x0)[None, :, None], (y - y0)[:, None, None]
    top = picture[y0][:, x0] * (1 - fx) + picture[y0][:, x1] * fx
    return top * (1 - fy) + (picture[y1][:, x0] * (1 - fx) + picture[y1][:, x1] * fx) * fy


def tiled(pictures, columns, gap=6):
    """Pictures in rows, each centred in its cell on white."""
    rows = []
    wide = [max(p.shape[1] for p in pictures[c::columns]) for c in range(min(columns, len(pictures)))]
    for i in range(0, len(pictures), columns):
        row = pictures[i : i + columns]
        high = max(p.shape[0] for p in row)
        cells = []
        for w, p in zip(wide, row + [np.ones((1, 1, 3))] * (len(wide) - len(row))):
            cell = np.ones((high, w + gap, 3))
            y, x = (high - p.shape[0]) // 2, (w - p.shape[1]) // 2
            cell[y : y + p.shape[0], x : x + p.shape[1]] = p
            cells.append(cell)
        rows += [np.concatenate(cells, axis=1)[:, :-gap], np.ones((gap, sum(wide) + gap * (len(wide) - 1), 3))]
    return np.concatenate(rows[:-1])


def cell(name, width):
    """A view's size in a sheet with cells `width` wide."""
    return (width, round(width * (0.5625 if name in SEAT else 0.52 if name in ANGLED else 0.62 if name in ("front", "rear") else 0.45)))


def out_path(args, model_car, name):
    return os.path.join(os.environ.get("LOOK_FROM", "."), args.o) if args.o else os.path.join(REPO, "target/look", model_car, name)


def draw_sheet(model, args, how=None):
    import measure

    boxes = measure.stand_ins(model) if getattr(args, "inside", False) else ()
    marks = measure.worst(model) if getattr(args, "marks", False) else ()
    scene = Scene(model, how or args.how, args.paint, args.add_ons, args.wide, getattr(args, "inside", False), args.without.split(",") if args.without else (), marks, boxes, args.sport)
    views = args.views.split(",") if args.views else SHEET
    with ThreadPoolExecutor(4) as pool:  # (numpy works beside itself in threads)
        return views, list(pool.map(lambda v: scene.draw(view(v, model, cell(v, args.size), args.close)), views))


# --- Cycles, for the last look --------------------------------------------------------------


def fine(model, args):
    """The sheet's views by Cycles, in a studio of a sky and a sun: slow, with shadows and
    reflections of the car in itself."""
    from mathutils import Vector

    car.reset()
    scene = bpy.context.scene
    d = model.dims
    middle = d["FRONT_OVERHANG"] + d["WHEELBASE"] / 2
    to = lambda c: np.stack([c[..., 1], middle - c[..., 0], c[..., 2]], axis=-1)  # noqa: E731
    pick = model.picked(args.add_ons, args.wide, args.without.split(",") if args.without else (), args.sport)
    for i, piece in enumerate(model.pieces):
        faces = np.flatnonzero(pick & (model.owner == i))
        if len(faces):
            add_mesh(piece, to(model.corners[faces]), [TONES[t] for t in model.tones[faces]])
    if model.smooth:
        car.shade_smooth(model.smooth)
    for name, color, rough, metal in (("Tyre", EXTRA[0], 0.7, 0), ("Rim", EXTRA[1], 0.3, 0.9), ("Ground", (0.10, 0.10, 0.105), 0.75, 0)):
        m = bpy.data.materials.new(name)
        m.use_nodes = True
        b = m.node_tree.nodes["Principled BSDF"]
        b.inputs["Base Color"].default_value = (*color, 1)
        b.inputs["Roughness"].default_value, b.inputs["Metallic"].default_value = rough, metal
    c, t = wheels(d, args.wide)
    add_mesh("_wheels", to(c), ["Rim" if k == RIM else "Tyre" for k in t])
    for name, color in zip(TONES, COLORS):
        inputs = bpy.data.materials[name].node_tree.nodes["Principled BSDF"].inputs
        inputs["Base Color"].default_value = (*color, 1)
        if name in ("Lamp", "TailLamp", *TONES[TONES.index("HeadLamp") : -1]):
            inputs["Emission Strength"].default_value, inputs["Roughness"].default_value = 0.0, 0.2
    paint = bpy.data.materials["Paint"].node_tree.nodes["Principled BSDF"].inputs
    paint["Base Color"].default_value = (*PAINTS[args.paint or "red"], 1)
    paint["Roughness"].default_value, paint["Specular IOR Level"].default_value = 0.3, 0.15
    paint["Coat Weight"].default_value, paint["Coat Roughness"].default_value = 0.8, 0.03
    glass = bpy.data.materials["Glass"].node_tree.nodes["Principled BSDF"].inputs
    glass["Base Color"].default_value, glass["Roughness"].default_value = (0.01, 0.012, 0.015, 1), 0.04
    scene.render.engine = "CYCLES"
    cycles = scene.cycles
    cycles.device, cycles.samples, cycles.max_bounces, cycles.transparent_max_bounces = "CPU", args.samples, 6, 12
    cycles.use_denoising, cycles.denoiser = True, "OPENIMAGEDENOISE"
    scene.render.use_persistent_data = True
    scene.render.threads_mode, scene.render.threads = "FIXED", 8
    scene.view_settings.view_transform, scene.view_settings.look, scene.view_settings.exposure = "Filmic", "Medium High Contrast", 0.1
    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    scene.world = world
    nodes, links = world.node_tree.nodes, world.node_tree.links
    split = nodes.new("ShaderNodeSeparateXYZ")
    links.new(nodes.new("ShaderNodeTexCoord").outputs["Generated"], split.inputs[0])
    span = nodes.new("ShaderNodeMapRange")
    span.inputs[1].default_value = -1
    ramp = nodes.new("ShaderNodeValToRGB")
    links.new(split.outputs[2], span.inputs[0])
    links.new(span.outputs[0], ramp.inputs[0])
    links.new(ramp.outputs[0], nodes["Background"].inputs[0])
    nodes["Background"].inputs[1].default_value = 0.55
    marks = ramp.color_ramp.elements
    marks[0].color, marks[1].color = (0.08, 0.08, 0.085, 1), (0.30, 0.45, 0.80, 1)
    for at, color in ((0.495, (0.09, 0.09, 0.095, 1)), (0.505, (0.95, 0.95, 0.93, 1)), (0.60, (0.80, 0.88, 1.0, 1)), (0.80, (0.45, 0.60, 0.92, 1))):
        marks.new(at).color = color
    sun = bpy.data.objects.new("_sun", bpy.data.lights.new("_sun", "SUN"))
    sun.data.energy, sun.data.angle = 3.0, math.radians(3)
    sun.rotation_euler = (math.radians(38), math.radians(22), math.radians(20))
    scene.collection.objects.link(sun)
    bpy.ops.mesh.primitive_plane_add(size=400)
    bpy.context.object.data.materials.append(bpy.data.materials["Ground"])
    camera = bpy.data.objects.new("_camera", bpy.data.cameras.new("_camera"))
    camera.data.clip_end = 200
    scene.collection.objects.link(camera)
    scene.camera = camera
    folder = os.path.join(os.environ.get("LOOK_FROM", "."), args.o) if args.o else os.path.join(REPO, "target/look", model.car, "fine")
    os.makedirs(folder, exist_ok=True)
    views = args.views.split(",") if args.views else SHEET
    for name in views:
        size = cell(name, args.size)
        v = view(name, model, size, args.close)
        if v.ortho:
            camera.data.type, camera.data.ortho_scale = "ORTHO", size[0] / v.scale
            centre = np.array(((size[0] / 2 - v.origin[0]) / v.scale, (v.origin[1] - size[1] / 2) / v.scale))
            eye = centre[0] * v.right + centre[1] * v.up + 15 * v.out
            turned = np.stack([v.right, v.up, v.out])
        else:
            camera.data.type, camera.data.lens = "PERSP", v.scale / size[0] * 36
            eye, turned = v.eye, np.stack([v.right, v.up, v.out])
        camera.location = Vector(to(np.array(eye)))
        axes = to(turned) - to(np.zeros(3))
        from mathutils import Matrix

        camera.rotation_euler = Matrix(axes.T.tolist()).to_euler()
        scene.render.resolution_x, scene.render.resolution_y = size
        scene.render.filepath = os.path.join(folder, f"{name}.png")
        bpy.ops.render.render(write_still=True)
    save(os.path.join(folder, "sheet.png"), tiled([load(os.path.join(folder, f"{v}.png")) for v in views], args.columns))


def add_mesh(name, corners, tones):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(corners.reshape(-1, 3).tolist(), [], np.arange(3 * len(corners)).reshape(-1, 3).tolist())
    slots = {}
    for polygon, tone in zip(mesh.polygons, tones):
        if tone not in slots:
            slots[tone] = len(slots)
            mesh.materials.append(bpy.data.materials[tone])
        polygon.material_index = slots[tone]
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)


# --- Commands -------------------------------------------------------------------------------


def sheet(args):
    model = Model(args.model)
    if args.fine:
        if args.how != "paint" or args.inside or args.marks:
            sys.exit("--fine renders the painted car only")
        return fine(model, args)
    _, pictures = draw_sheet(model, args)
    save(out_path(args, model.car, f"{args.how}.png"), tiled(pictures, args.columns))


def known_point(name, view_name, d, height, width):
    """A named point of the car in a straight view: (to the right in building terms,
    height), either None where it isn't known; see `overlay --help`."""
    front, rear = d["FRONT_OVERHANG"], d["FRONT_OVERHANG"] + d["WHEELBASE"]
    side = {
        "front wheel": (front, d["RADIUS"][0]), "rear wheel": (rear, d["RADIUS"][1]),
        "front ground": (front, 0.0), "rear ground": (rear, 0.0),
        "nose": (0.0, None), "tail": (d["LENGTH"], None), "roof": (None, height), "ground": (None, 0.0),
    }
    axle = 0 if view_name == "front" else 1
    foot = (d["TRACK"][axle] + d["TIRE_WIDTH"][axle]) / 2
    across = {
        "left tyre": (-foot, 0.0), "right tyre": (foot, 0.0), "left": (-width / 2, None), "right": (width / 2, None),
        "roof": (0.0, height), "ground": (None, 0.0), "middle": (0.0, None),
    }
    above = {"nose": (0.0, 0.0), "tail": (d["LENGTH"], 0.0), "front axle": (front, 0.0), "rear axle": (rear, 0.0)}
    named = side if view_name == "side" else above if view_name == "top" else across
    if isinstance(name, str):
        if name not in named:
            sys.exit(f"{view_name}: no point '{name}' ({', '.join(named)}, or [along or across, height] in metres)")
        return named[name]
    return tuple(name)


def fitted(name, spec, model, chassis):
    """The view that draws the car where a reference's picture has it, from two known
    points; at the crop's own pixels."""
    d = model.dims
    x0, y0, x1, y1 = spec["crop"]
    height, width = max(p[1] for p in chassis["cabin"] or chassis["deck"]), chassis["width"]
    pixels = np.array(spec["points"], float) - (x0, y0)
    if len(pixels) != 2 or len(spec.get("at", ())) != 2:
        sys.exit(f"{name}: give two 'points' (pixels of the whole picture) and what they are 'at'")
    world = [known_point(n, name, d, height, width) for n in spec["at"]]
    (h0, v0), (h1, v1) = world
    dp = pixels[1] - pixels[0]
    known_h, known_v = None not in (h0, h1) and h0 != h1, None not in (v0, v1) and v0 != v1
    if known_h and (not known_v or abs(h1 - h0) >= abs(v1 - v0)):
        scale = abs(dp[0] / (h1 - h0)) if not known_v else np.linalg.norm(dp) / math.dist(*world)
    elif known_v:
        scale = abs(dp[1] / (v1 - v0))
    else:
        sys.exit(f"{name}: the two points must differ in a known length or height")
    # Which way round the picture is: from the points, or 'mirror'.
    turn = -1.0 if name in ("side", "top") else 1.0  # (the nose to the right)
    if known_h:
        turn = math.copysign(1.0, dp[0] / (h1 - h0))
    elif spec.get("mirror"):
        turn = -turn
    # (h: along the car in the side and top views, to the picture's right in the others.)
    ox = [p[0] - scale * turn * w[0] for p, w in zip(pixels, world) if w[0] is not None]
    oy = [p[1] + scale * w[1] for p, w in zip(pixels, world) if w[1] is not None]
    if not ox or not oy:
        sys.exit(f"{name}: one of the points must say where the car is {'along' if not ox else 'in height'}")
    if name == "side":
        right, up, out = (turn, 0, 0), (0, 0, 1), (0, -turn, 0)
    elif name == "top":
        right, up, out = (turn, 0, 0), (0, turn, 0), (0, 0, 1)
    else:
        ahead = name == "front"
        right, up, out = (0, -1 if ahead else 1, 0), (0, 0, 1), (-1 if ahead else 1, 0, 0)
    k = min(1400, max(700, x1 - x0)) / (x1 - x0)
    size = (round((x1 - x0) * k), round((y1 - y0) * k))
    print(f"{name}: 1 pixel is {1000 / scale:.1f} mm")
    return View(size, right=right, up=up, out=out, scale=scale * k, origin=(np.mean(ox) * k, np.mean(oy) * k))


def overlay(args):
    import measure

    model = Model(args.model)
    path = os.path.join(os.environ.get("LOOK_FROM", "."), args.refs)
    with open(path) as f:
        specs = json.load(f)
    chassis = measure.chassis(model.car)
    scene = Scene(model, args.how, args.paint, args.add_ons, args.wide, without=args.without.split(",") if args.without else (), sport=args.sport)
    laid, beside = [], []
    for name in [v for v in ("side", "front", "top", "rear") if v in specs]:
        spec = specs[name]
        x0, y0, x1, y1 = spec["crop"]
        picture = load(os.path.join(os.path.dirname(path), spec["image"]))[y0:y1, x0:x1]
        v = fitted(name, spec, model, chassis)
        picture = resized(picture, v.size)
        drawn, mask = scene.draw(v, clear=True)
        drawn = np.where(mask[..., None] > 0, drawn, 0.88)
        lines = spec.get("lines", float(np.median(picture)) > 0.93)
        if lines:  # a drawing: its lines over the car
            ink = np.clip((1 - picture.min(-1)) * 1.6, 0, 1)[..., None]
            over = drawn * (1 - ink) + np.array((0.0, 0.85, 1.0)) * ink
        else:  # a photograph: the model's lines over it
            edge = scene.edges(v)
            edge |= np.roll(edge, 1, 0) | np.roll(edge, 1, 1)
            over = np.where(edge[..., None], (0.0, 0.95, 1.0), picture * 0.85)
        laid.append(over)
        beside += [picture, drawn]
    if not laid:
        sys.exit(f"{args.refs}: no view named side, front, top or rear")
    save(out_path(args, model.car, "overlay.png"), tiled(laid, 2))
    name = out_path(args, model.car, "overlay.png")
    save(name[: -len(".png")] + "-beside.png", tiled(beside, 2))


def camera(spec, size):
    """The view a photograph was taken from, from points of the car in it: its place, the
    way it looks, a little roll and its lens, by least squares. Returns it and how far off
    each point is (pixels, right and down)."""
    pixels, at = np.array(spec["points"], float), np.array(spec["at"], float)
    if len(pixels) < 5 or len(pixels) != len(at):
        sys.exit("give at least five 'points' (pixels) and as many places 'at' ([x, a, z])")

    def made(p):
        v = View(size, eye=p[:3], target=p[:3] + [math.cos(p[3]) * math.cos(p[4]), math.sin(p[3]) * math.cos(p[4]), math.sin(p[4])], lens=36.0)
        c, s = math.cos(p[5]), math.sin(p[5])
        v.right, v.up = v.right * c + v.up * s, v.up * c - v.right * s
        v.scale = math.exp(p[6])
        return v

    def off(p):
        x, y, _ = made(p).place(at)
        return np.concatenate([x - pixels[:, 0], y - pixels[:, 1]])

    best = None
    middle = at.mean(axis=0)
    for turn in range(0, 360, 30):  # (from all round: the nearest start leads there)
        for far in (5.0, 9.0):
            way = np.array([math.cos(math.radians(turn)), math.sin(math.radians(turn)), 0.12])
            eye = middle + way * far
            p = np.array([*eye, math.radians(turn) + math.pi, -0.12, 0.0, math.log(size[0] * far / 5)])
            grip = 1e-2
            e = off(p)
            for _ in range(150):
                j = np.stack([(off(p + d) - e) / 1e-5 for d in np.eye(7) * 1e-5], axis=1)
                a = j.T @ j
                step = np.linalg.solve(a + grip * np.diag(np.diag(a) + 1e-9), -j.T @ e)
                then = off(p + np.clip(step, -1, 1))
                if (then**2).sum() < (e**2).sum():
                    p, e, grip = p + np.clip(step, -1, 1), then, grip / 3
                else:
                    grip *= 4
                    if grip > 1e8:
                        break
            behind = ((at - p[:3]) @ made(p).out > 0).any()
            if not behind and (best is None or (e**2).sum() < (best[1] ** 2).sum()):
                best = p, e
    p, e = best
    return made(p), e.reshape(2, -1).T


def photos(args):
    """Photographs from any side beside the model from the same place, and the model's
    lines over them."""
    model = Model(args.model)
    path = os.path.join(os.environ.get("LOOK_FROM", "."), args.refs)
    with open(path) as f:
        specs = json.load(f)
    scene = Scene(model, args.how, args.paint, args.add_ons, args.wide, without=args.without.split(",") if args.without else (), sport=args.sport)
    rows = []
    for name in args.views.split(",") if args.views else specs:
        spec = specs[name]
        picture = load(os.path.join(os.path.dirname(path), spec["image"]))
        v, off = camera(spec, (picture.shape[1], picture.shape[0]))
        print(f"{name}: from {np.linalg.norm(v.eye - np.array(spec['at']).mean(0)):.1f} m, eye {np.round(v.eye, 2)}, the model's points off the photograph's (pixels right, down):", " ".join(f"{x:+.0f},{y:+.0f}" for x, y in off))
        x0, y0, x1, y1 = spec.get("crop", (0, 0, picture.shape[1], picture.shape[0]))
        k = args.size / (x1 - x0)
        v.origin = ((v.origin[0] - x0) * k, (v.origin[1] - y0) * k)
        v.scale, v.size = v.scale * k, (args.size, round((y1 - y0) * k / 2) * 2)
        picture = resized(picture[y0:y1, x0:x1], v.size)
        edge = scene.edges(v)
        edge |= np.roll(edge, 1, 1)
        rows += [picture, scene.draw(v), np.where(edge[..., None], (0.0, 0.95, 1.0), picture * 0.8)]
    save(out_path(args, model.car, "photos.png"), tiled(rows, 3))


def compare(args):
    """Before and after: two models (drawn as `sheet` does), or two folders or two
    pictures of renders."""
    from_ = os.environ.get("LOOK_FROM", ".")
    sides = [os.path.join(from_, p) for p in (args.before, args.after)]
    if all(os.path.isdir(p) for p in sides):
        names = [n for n in sorted(os.listdir(sides[0])) if n.endswith((".png", ".jpg")) and os.path.exists(os.path.join(sides[1], n)) and n != "sheet.png"]
        if not names:
            sys.exit("the folders have no pictures of the same name")
        pictures = [load(os.path.join(s, n)) for n in names for s in sides]
        print("rows:", ", ".join(names))
        name = "compare"
    elif all(p.endswith((".png", ".jpg")) for p in sides):
        pictures, name = [load(p) for p in sides], "compare"
    else:
        before, after = Model(args.before), Model(args.after)
        views, a = draw_sheet(before, args)
        _, b = draw_sheet(after, args)
        pictures = [p for pair in zip(a, b) for p in pair]
        print("rows:", ", ".join(views), "(left", args.before + ", right", args.after + ")")
        name = after.car
    pictures = [p if p.shape[1] <= args.size * 1.02 else resized(p, (args.size, round(p.shape[0] * args.size / p.shape[1]))) for p in pictures]
    save(out_path(args, name, "compare.png"), tiled(pictures, 2))


OVERLAY_HELP = """\
refs.json says where the views are in the reference's pictures (paths beside the file; keep
it and them out of the repo):

  {"side":  {"image": "drawing.png", "crop": [90, 60, 1180, 440],
             "points": [[354, 340], [911, 340]], "at": ["rear wheel", "front wheel"]},
   "front": {"image": "front.jpg", "crop": [0, 0, 960, 640],
             "points": [[301, 560], [655, 560]], "at": ["left tyre", "right tyre"]}, ...}

"crop" is the view's part of the picture: left, top, right, bottom, in pixels. "points" are two
points in the whole picture's pixels, "at" what they are: a name or [along or across, height]
in metres (null: not known). A side view may face either way: the points tell.
  side        front wheel, rear wheel (their middles), front ground, rear ground, nose, tail,
              roof, ground
  front, rear left tyre, right tyre (the outer edges on the ground, as the picture shows
              them), left, right (the body's widest), roof, ground, middle
  top         nose, tail, front axle, rear axle
A drawing's lines are laid over the car, a photograph gets the car's lines over it ("lines":
true or false overrules). A second sheet has each reference beside the model."""


PHOTOS_HELP = """\
refs.json names photographs and points of the car in each, from which the camera's place and
lens are worked out (perspective included):

  {"front34": {"image": "a.jpg", "crop": [20, 80, 960, 650],
               "points": [[607, 531], [907, 459], ...],
               "at": [[0.81, -0.82, 0.31], [3.38, -0.82, 0.31], ...]}, ...}

"points" are pixels of the whole picture (it must not be a crop of a larger one), "at" the
places there: x behind the nose, a across (right positive), z up, in metres. At least five,
better eight, spread over the car's length, width and height and all known from the
dimensions or the drawing: wheel middles (the rims' outer faces), the tyres' feet, the
windows' corners. A point many pixels off is a wrong place or a wrong pixel. Each row: the
photograph, the model, the model's lines over the photograph."""


def main():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(prog="look.sh")
    commands = parser.add_subparsers(dest="command", required=True)

    def dress(p, how="paint"):
        p.add_argument("-o", metavar="FILE", help="where the picture goes (--fine: a folder)")
        p.add_argument("--how", choices=["paint", "grey", "stripes"], default=how, help="painted, the plain grey shape, or reflection stripes")
        p.add_argument("--paint", choices=[c for c in PAINTS if c != "grey"], help="the paint's colour")
        p.add_argument("--add-ons", action="store_true", help="with lip, skirts, spoilers and diffuser")
        p.add_argument("--wide", action="store_true", help="with the widebody pieces")
        p.add_argument("--sport", action="store_true", help="the hot version: its own bumpers, skirts and roof spoiler")
        p.add_argument("--without", help="pieces left off, e.g. Bonnet,Hatch")

    def close(p):
        p.add_argument("--close", type=lambda s: [float(c) for c in s.split(",")], metavar="X,A,Z,ACROSS", help="only the ACROSS metres round a point (x behind the nose, a right, z up), seen from the same sides")

    p = commands.add_parser("sheet", help="the standard views on one sheet")
    p.add_argument("model")
    dress(p)
    p.add_argument("--views", help=f"of {','.join([*STRAIGHT, *ANGLED, *SEAT])}")
    p.add_argument("--size", type=int, default=560, help="a view's width in pixels")
    p.add_argument("--columns", type=int, default=2)
    close(p)
    p.add_argument("--inside", action="store_true", help="no glass, the game's own interior as green boxes")
    p.add_argument("--marks", action="store_true", help="pink marks on the most uneven places `measure` finds")
    p.add_argument("--fine", action="store_true", help="by Cycles, each view and the sheet into a folder (slow)")
    p.add_argument("--samples", type=int, default=32, help="with --fine")
    p.set_defaults(run=sheet)
    p = commands.add_parser("overlay", help="a reference over the straight views", epilog=OVERLAY_HELP, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("model")
    p.add_argument("refs", help="the JSON file described below")
    dress(p)
    p.set_defaults(run=overlay)
    p = commands.add_parser("photos", help="photographs from any side beside the model seen from the same place", epilog=PHOTOS_HELP, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("model")
    p.add_argument("refs", help="the JSON file described below")
    dress(p, "grey")
    p.add_argument("--views", help="which of the file's photographs")
    p.add_argument("--size", type=int, default=640, help="a picture's width in pixels (even)")
    p.set_defaults(run=photos)
    p = commands.add_parser("compare", help="two models, folders or pictures side by side")
    p.add_argument("before")
    p.add_argument("after")
    dress(p)
    p.add_argument("--views")
    close(p)
    p.add_argument("--size", type=int, default=700)
    p.set_defaults(run=compare)
    p = commands.add_parser("measure", help="triangles, seams, bends, symmetry, what pokes through, outlines")
    p.add_argument("model")
    p.add_argument("--outlines", action="store_true", help="print the deck, cabin and plan for chassis.ron")
    p.set_defaults(run=lambda args: __import__("measure").report(Model(args.model), args.outlines))
    args = parser.parse_args(argv)
    start = time.time()
    args.run(args)
    print(f"({time.time() - start:.1f} s)")


if __name__ == "__main__":
    sys.modules["look"] = sys.modules["__main__"]
    main()
