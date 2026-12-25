"""Shared pieces of the car model scripts: materials (the game's tones), naming, building
meshes, writing the game's model file and rendering views for review.

Frame: Blender metres, X to the car's right, Y forward, Z up, the origin on the ground
midway between the axles (the game's design frame turned: game (x, y, z) = (X, Z, -Y)).
Objects named after a body piece are written to the file; others (names starting with
"_", e.g. the preview wheels) only show in renders.
"""

import bisect
import copy
import math
import os
import sys

import bmesh
import bpy
from mathutils import Vector, geometry, kdtree
from mathutils.bvhtree import BVHTree

# The model file's tones, in their order in the file (`src/body/model.rs`, `color`).
# Colours here are only the renders'; the game picks its own.
TONES = {
    "Paint": (0.55, 0.05, 0.04),
    "Inside": (0.35, 0.03, 0.03),  # a painted piece's inside (the engine bay)
    "Dark": (0.035, 0.035, 0.04),
    "Glass": (0.07, 0.09, 0.12),
    "Lamp": (0.95, 0.93, 0.8),
    "TailLamp": (0.75, 0.04, 0.03),
    "Metal": (0.6, 0.62, 0.65),
    "Trim": (0.1, 0.1, 0.11),
    "Carpet": (0.06, 0.06, 0.065),
    "Headliner": (0.42, 0.42, 0.4),
    # The lamps, one tone per job (see "Lamps" in CLAUDE.md): a model with any of these
    # has its lenses where they are; one with none has `Lamp` and `TailLamp` cut by the
    # game (the older models).
    "HeadLamp": (0.95, 0.93, 0.8),
    "TailLight": (0.6, 0.03, 0.03),  # lit at night only
    "BrakeLamp": (0.75, 0.04, 0.03),  # lit braking only (e.g. high up in the middle)
    "TailBrake": (0.75, 0.04, 0.03),  # one lens: tail, brighter braking
    "TailTurn": (0.75, 0.04, 0.03),  # one lens: tail, brake and indicator (flashing red)
    "Indicator": (1.0, 0.45, 0.03),  # amber; front, rear or on the side (a repeater)
    "ReverseLamp": (0.92, 0.92, 0.9),
    "FogLamp": (0.95, 0.93, 0.7),  # in front, lit in fog
    "RearFog": (0.75, 0.04, 0.03),  # behind, lit in fog
    # A mirror's reflecting glass (see "Mirrors" in CLAUDE.md): the game finds the mirrors
    # by it (on `Mirror.L`/`.R` the door mirrors, on the `Shell` the interior one) and
    # shows what each sees on it.
    "Mirror": (0.55, 0.58, 0.62),
    # Unpainted body panels (the Bothy's): paler than `Trim`, so their shapes show. (The game has
    # to learn it with the first model that comes into the catalogue with it.)
    "Cladding": (0.255, 0.255, 0.265),
}
TONE_INDEX = {name: i for i, name in enumerate(TONES)}
# The tones that glow in the renders (how much).
GLOWING = {"Lamp": 0.3, "TailLamp": 1.0, "HeadLamp": 0.3, "FogLamp": 0.3, "Indicator": 0.5, "ReverseLamp": 0.2}
GLOWING.update((t, 1.0) for t in ("TailLight", "BrakeLamp", "TailBrake", "TailTurn", "RearFog"))

# The pieces a model has: the shell and the body parts (`items::Panel`), paired ones
# with ".L"/".R". "RearSpoiler" is the lip on the roof's edge, "RearWing" the wing on
# stands (both the rear spoiler part, `Dress::wing` picks one).
PIECES = (
    ["Shell", "FrontBumper", "FrontLip", "Bonnet", "Hatch"]
    + ["RearSpoiler", "RearWing", "RearBumper", "Diffuser"]
    + [
        f"{panel}.{side}"
        for panel in ["Fender", "Door", "RearDoor", "Mirror", "SideSkirt"]
        for side in "LR"
    ]
    # The widebody pieces, where a model has them: the fender as a widebody one, the rear
    # flares welded onto the shell.
    + [f"{panel}.{side}" for panel in ["WideFender", "RearFlare"] for side in "LR"]
    # Another make of the bumpers, where a model has them (a hot version's own).
    + ["SportFrontBumper", "SportRearBumper"]
)

HEADER = "carmodel 1"


def reset():
    """An empty scene with the tones' materials."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for name, color in TONES.items():
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        bsdf = material.node_tree.nodes["Principled BSDF"]
        bsdf.inputs["Base Color"].default_value = (*color, 1.0)
        bsdf.inputs["Roughness"].default_value = 0.1 if name == "Glass" else 0.5
        if name in GLOWING:
            bsdf.inputs["Emission Color"].default_value = (*color, 1.0)
            bsdf.inputs["Emission Strength"].default_value = GLOWING[name]
        # Back faces invisible, as in the game (a panel and its inside share a place).
        nodes, links = material.node_tree.nodes, material.node_tree.links
        mix = nodes.new("ShaderNodeMixShader")
        links.new(nodes.new("ShaderNodeNewGeometry").outputs["Backfacing"], mix.inputs[0])
        links.new(bsdf.outputs[0], mix.inputs[1])
        links.new(nodes.new("ShaderNodeBsdfTransparent").outputs[0], mix.inputs[2])
        links.new(mix.outputs[0], nodes["Material Output"].inputs["Surface"])


def material(name):
    return bpy.data.materials[name]


class Curve:
    """A smooth curve y(x) through points (x, y), x rising: monotone cubic (Fritsch-Carlson),
    so it never overshoots between points (a kink is two points close together). Flat
    beyond the ends."""

    def __init__(self, points):
        self.x = [p[0] for p in points]
        self.y = [p[1] for p in points]
        n = len(points)
        d = [(self.y[i + 1] - self.y[i]) / (self.x[i + 1] - self.x[i]) for i in range(n - 1)]
        m = [d[0]] + [0.0 if d[i - 1] * d[i] <= 0 else (d[i - 1] + d[i]) / 2 for i in range(1, n - 1)] + [d[-1]]
        for i in range(n - 1):
            if d[i] == 0:
                m[i] = m[i + 1] = 0.0
                continue
            a, b = m[i] / d[i], m[i + 1] / d[i]
            s = a * a + b * b
            if s > 9:
                t = 3 / math.sqrt(s)
                m[i], m[i + 1] = t * a * d[i], t * b * d[i]
        self.m = m

    def __call__(self, x):
        xs, ys = self.x, self.y
        if x <= xs[0]:
            return ys[0]
        if x >= xs[-1]:
            return ys[-1]
        lo, hi = 0, len(xs) - 1
        while hi - lo > 1:
            mid = (lo + hi) // 2
            lo, hi = (mid, hi) if xs[mid] <= x else (lo, mid)
        h = xs[hi] - xs[lo]
        t = (x - xs[lo]) / h
        h00, h10 = 2 * t**3 - 3 * t**2 + 1, t**3 - 2 * t**2 + t
        h01, h11 = -2 * t**3 + 3 * t**2, t**3 - t**2
        return h00 * ys[lo] + h10 * h * self.m[lo] + h01 * ys[hi] + h11 * h * self.m[hi]


def normal(points):
    """A polygon's normal (Newell's method: right for any polygon, degenerate corners too),
    not normalised; counter-clockwise seen from where it points."""
    n = Vector((0.0, 0.0, 0.0))
    for p, q in zip(points, points[1:] + points[:1]):
        n.x += (p[1] - q[1]) * (p[2] + q[2])
        n.y += (p[2] - q[2]) * (p[0] + q[0])
        n.z += (p[0] - q[0]) * (p[1] + q[1])
    return n


class Mesh:
    """Collects faces (vertex lists, each with a tone and, for a panel, the tone of its
    inside: the same face turned) for one object."""

    def __init__(self):
        self.verts = []
        self.faces = []
        self.tones = []
        self.insides = []
        # Per face: part of a welded skin (see "Welded skins"); per skin corner, where its
        # inside goes (a position and the direction to move it in; `weld` sets them).
        self.skins = []
        self.offsets = []

    def face(self, points, tone, inside=None, skin=False):
        """A face through `points` (counter-clockwise seen from outside), with its inside
        in `inside`'s tone if given; `skin`: part of a welded skin."""
        base = len(self.verts)
        self.verts.extend(Vector(p) for p in points)
        self.faces.append(list(range(base, base + len(points))))
        self.tones.append(tone)
        self.insides.append(inside)
        self.skins.append(skin)

    def both(self, points, outside, inside):
        """A face and its inside (the same face turned), in their tones."""
        self.face(points, outside, inside)

    def box(self, centre, size, tone):
        """A box: centre (X, Y, Z) and size along X, Y, Z."""
        cx, cy, cz = centre
        hx, hy, hz = (s / 2 for s in size)
        c = [
            (cx + sx * hx, cy + sy * hy, cz + sz * hz)
            for sz in (-1, 1)
            for sy in (-1, 1)
            for sx in (-1, 1)
        ]
        for quad in [
            (0, 2, 3, 1),
            (4, 5, 7, 6),
            (0, 1, 5, 4),
            (2, 6, 7, 3),
            (0, 4, 6, 2),
            (1, 3, 7, 5),
        ]:
            self.face([c[i] for i in quad], tone)

    def mirrored(self):
        """This mesh with its mirror image across X = 0 added."""
        out = Mesh()
        out.verts, out.faces = list(self.verts), list(self.faces)
        out.tones, out.insides, out.skins = list(self.tones), list(self.insides), list(self.skins)
        for face, tone, inside, skin in zip(self.faces, self.tones, self.insides, self.skins):
            out.face([(-self.verts[i].x, self.verts[i].y, self.verts[i].z) for i in reversed(face)], tone, inside, skin)
        flip = lambda v: Vector((-v.x, v.y, v.z))  # noqa: E731
        out.offsets = self.offsets + [(flip(p), flip(n)) for p, n in self.offsets]
        return out

    def object(self, name, flat=math.radians(0.5)):
        """A Blender object of these faces: doubled vertices merged, neighbouring faces of
        the same tones that meet flatter than `flat` (radians; 0: never) merged into one
        (cheaper, the same look when flat shaded), then the insides added."""
        pairs = sorted(set(zip(self.tones, (i or "" for i in self.insides))))
        slot = {pair: k for k, pair in enumerate(pairs)}
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata([tuple(v) for v in self.verts], [], self.faces)
        for polygon, tone, inside in zip(mesh.polygons, self.tones, self.insides):
            polygon.material_index = slot[(tone, inside or "")]
        welded = any(self.skins)
        if welded:
            mesh.attributes.new("skin", "INT", "FACE").data.foreach_set("value", [int(s) for s in self.skins])
        bm = bmesh.new()
        bm.from_mesh(mesh)
        skin = bm.faces.layers.int.get("skin")
        on_skin = (lambda f: f[skin] == 1) if welded else (lambda f: False)  # noqa: E731
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
        if flat > 0:
            # (A welded skin is triangles already, its T-junctions mended: left as it is.)
            bmesh.ops.dissolve_limit(
                bm, angle_limit=flat, use_dissolve_boundaries=False,
                verts=[v for v in bm.verts if not any(on_skin(f) for f in v.link_faces)],
                edges=[e for e in bm.edges if not any(on_skin(f) for f in e.link_faces)],
                delimit={"MATERIAL"},
            )
        # Triangles before the insides: a bent quad and its turned copy would be split
        # along different diagonals and cross.
        bmesh.ops.triangulate(bm, faces=list(bm.faces), quad_method="BEAUTY", ngon_method="BEAUTY")
        if welded:
            offsets = kdtree.KDTree(len(self.offsets))
            for k, (p, _) in enumerate(self.offsets):
                offsets.insert(p, k)
            offsets.balance()

        def offset(v):
            """Where a skin corner's inside goes: the direction `weld` worked out for it."""
            _, k, distance = offsets.find(v.co)
            if k is None or distance > 1e-5:
                sys.exit(f"{name}: a skin corner at {tuple(v.co)} has no inside's offset")
            return self.offsets[k][1]

        verts, faces, slots, kinds = [], [], [], []
        for f in bm.faces:
            tone, inside = pairs[f.material_index]
            loop = [tuple(v.co) for v in f.verts]
            # The inside 1.5 mm in, so the two never share a place (a ray tracer can't
            # tell which it hit). A welded skin's insides are welded too: each corner
            # moved along its own direction, the same in every face round it.
            if on_skin(f):
                back = [tuple(v.co - offset(v) * 0.0015) for v in reversed(f.verts)]
            else:
                back = [tuple(v.co - f.normal * 0.0015) for v in reversed(f.verts)]
            for points, t, kind in [(loop, tone, 1), (back, inside, 2)]:
                if t:
                    faces.append(list(range(len(verts), len(verts) + len(points))))
                    verts.extend(points)
                    slots.append(TONE_INDEX[t])
                    kinds.append(kind if on_skin(f) else 0)
        bm.free()
        bpy.data.meshes.remove(mesh)
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(verts, [], faces)
        for tone in TONES:
            mesh.materials.append(material(tone))
        for polygon, k in zip(mesh.polygons, slots):
            polygon.material_index = k
        if welded:
            # For `check_skin`: 1 the skin, 2 its inside (right after its face).
            mesh.attributes.new("skin", "INT", "FACE").data.foreach_set("value", kinds)
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        return obj

    def slab(self, outline, z0, z1, tone, bottom=None):
        """A flat plate: the polygon `outline` (X, Y) from z0 to z1, its underside in
        `bottom`'s tone (else `tone`)."""
        pts = [tuple(p) for p in outline]
        if normal([(p[0], p[1], 0.0) for p in pts]).z < 0:
            pts.reverse()
        flat = [Vector((p[0], p[1], 0.0)) for p in pts]
        for tri in geometry.tessellate_polygon([flat]):
            top = [(pts[i][0], pts[i][1], z1) for i in tri]
            if normal(top).z < 0:
                top.reverse()
            self.face(top, tone)
            self.face([(p[0], p[1], z0) for p in reversed(top)], bottom or tone)
        for p, q in zip(pts, pts[1:] + pts[:1]):
            self.face([(p[0], p[1], z0), (q[0], q[1], z0), (q[0], q[1], z1), (p[0], p[1], z1)], tone)
        return self

    def solid(self, rings, tone, caps=True):
        """A closed solid lofted through `rings` (each the same number of points, going
        round the same way), its ends capped."""
        for a, b in zip(rings, rings[1:]):
            for i in range(len(a)):
                j = (i + 1) % len(a)
                self.face([a[i], a[j], b[j], b[i]], tone)
        if caps:
            self.face(list(reversed(rings[0])), tone)
            self.face(list(rings[-1]), tone)
        return self


class Pieces:
    """The right half (+X) of every piece, mirrored when made into objects, and what's
    whole (on the centreline, not mirrored). A ".R" piece's mirror image becomes its ".L"."""

    def __init__(self):
        self.halves = {}
        self.wholes = {}
        self.stand_ins = {}
        self.others = {}
        self.flat = math.radians(0.5)  # `weld` merges the skin's faces flatter than this

    def mesh(self, name):
        return self.halves.setdefault(name, Mesh())

    def whole(self, name):
        return self.wholes.setdefault(name, Mesh())

    def face(self, name, points, out, tone, inside=None):
        """A face turned to face `out` (a direction), and its inside in `inside`'s tone if
        given."""
        if normal(points).dot(Vector(out)) < 0:
            points = list(reversed(points))
        mesh = self.mesh(name)
        if inside:
            mesh.both(points, tone, inside)
        else:
            mesh.face(points, tone)

    def stand_in(self, name, of):
        """`name` (a ".R" half) is drawn in `of`'s place (a widebody fender in the fender's,
        see `REPLACES`): it starts as `of` is once welded, its skin's faces and insides the
        same, so it fits the welded skin as `of` does, and its own faces (`mesh(name)`:
        flares, details) go on top."""
        self.stand_ins[name] = of
        return self.mesh(name)

    def other_make(self, name, of):
        """`name` is another make of `of` (the 2.0R's bumper): drawn in its place (see
        `REPLACES`), with a skin of its own that closes the welded one along `of`'s edges, corner
        on corner."""
        self.others[name] = of
        return self.mesh(name)

    def _weld_others(self, others, before):
        """Welds the other makes: in their pieces' places in the skin as it was `before` the
        weld. Along the edges their insides lie where the welded skin's do."""
        weld({**{name: half for name, half in before.items() if name not in self.others.values()}, **others}, self.flat)
        key = lambda p: tuple(round(c * 1000) for c in p)  # noqa: E731
        fixed = {key(p): n for name, half in self.halves.items() if name not in self.others.values() for p, n in half.offsets}
        for name, half in others.items():
            half.offsets = [(p, fixed.get(key(p), n)) for p, n in half.offsets]
            self.halves[name] = half

    def bvh(self, names=None):
        """A BVH tree of the right halves (of `names`, else all), for `decal`."""
        verts, polys = [], []
        for name, mesh in self.halves.items():
            if names is not None and name not in names:
                continue
            base = len(verts)
            verts.extend(mesh.verts)
            polys.extend([base + i for i in face] for face in mesh.faces)
        return BVHTree.FromPolygons(verts, polys)

    def objects(self):
        stand_ins = {name: self.halves.pop(name) for name in self.stand_ins}
        others = {name: self.halves.pop(name) for name in self.others}
        before = copy.deepcopy(self.halves) if others else {}
        if any(any(half.skins) for half in self.halves.values()):
            weld(self.halves, self.flat)
        if others:
            self._weld_others(others, before)
        for name, own in stand_ins.items():
            of = self.halves[self.stand_ins[name]]
            half = Mesh()
            half.verts, half.faces = list(of.verts), list(of.faces)
            half.tones, half.insides, half.skins = list(of.tones), list(of.insides), list(of.skins)
            half.offsets = list(of.offsets)
            for face, tone, inside in zip(own.faces, own.tones, own.insides):
                half.face([own.verts[i] for i in face], tone, inside)
            self.halves[name] = half
        meshes = {}
        for name, half in self.halves.items():
            mirror = half.mirrored()
            if name.endswith(".R"):
                right, left = Mesh(), Mesh()
                n = len(half.faces)
                for k, (face, tone, inside, skin) in enumerate(zip(mirror.faces, mirror.tones, mirror.insides, mirror.skins)):
                    target = right if k < n else left
                    target.face([mirror.verts[i] for i in face], tone, inside, skin)
                right.offsets = left.offsets = mirror.offsets
                meshes[name] = right
                meshes[name[:-2] + ".L"] = left
            else:
                meshes[name] = mirror
        for name, whole in self.wholes.items():
            mesh = meshes.setdefault(name, Mesh())
            for face, tone, inside in zip(whole.faces, whole.tones, whole.insides):
                mesh.face([whole.verts[i] for i in face], tone, inside)
        for name, mesh in meshes.items():
            mesh.object(name)


def clamp(t):
    return min(max(t, 0.0), 1.0)


def lerp(a, b, t):
    return a + (b - a) * t


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


def strip(points, width):
    """A thin polygon along a 2D polyline."""
    left, right = [], []
    for i, p in enumerate(points):
        q0, q1 = points[max(i - 1, 0)], points[min(i + 1, len(points) - 1)]
        dx, dy = q1[0] - q0[0], q1[1] - q0[1]
        n = math.hypot(dx, dy) or 1.0
        ox, oy = -dy / n * width / 2, dx / n * width / 2
        left.append((p[0] + ox, p[1] + oy))
        right.append((p[0] - ox, p[1] - oy))
    return left + list(reversed(right))


class Frame:
    """The building frame of a car's script: x behind the nose (a station), a across to the
    right, z up; `P` turns a point into Blender's (the origin midway between the axles)."""

    def __init__(self, front_overhang, wheelbase):
        self.front_overhang, self.wheelbase = front_overhang, wheelbase

    def P(self, x, a, z):
        """Blender's (X, Y, Z) of a point x behind the nose, a right of the middle, z up."""
        return (a, self.front_overhang + self.wheelbase / 2 - x, z)

    def side_y(self, x):
        return self.P(x, 0, 0)[1]

    def outline(self, x0, x1, lower, upper, steps=12):
        """A polygon in the side view (Blender Y, z) between stations x0 and x1, from the
        curves lower(x) and upper(x)."""
        xs = [lerp(x0, x1, i / steps) for i in range(steps + 1)]
        return [(self.side_y(x), lower(x)) for x in xs] + [(self.side_y(x), upper(x)) for x in reversed(xs)]

    def section(self, x, a, z, profile):
        """A ring of Blender points across the car at `a`: `profile` as (along, up) offsets
        from (x, z), counter-clockwise seen from the right (+X: forward is right)."""
        return [self.P(x + dx, a, z + dz) for dx, dz in profile]


def solid(mesh, rings, tone):
    """`Mesh.solid`, the rings turned so its faces point out."""
    centre = [sum(p[i] for r in rings for p in r) / sum(len(r) for r in rings) for i in range(3)]
    a, b = rings[0], rings[1]
    quad = [a[0], a[1], b[1], b[0]]
    mid = [sum(p[i] for p in quad) / 4 for i in range(3)]
    n = normal(quad)
    if sum(n[i] * (mid[i] - centre[i]) for i in range(3)) < 0:
        rings = [list(reversed(r)) for r in rings]
    mesh.solid(rings, tone)


def aimed(eye, m, view):
    """The normal of a mirror's glass at `m` that shows `eye` what lies along `view` from
    it (building coordinates; see "Mirrors" in CLAUDE.md)."""
    return ((eye - m).normalized() + view.normalized()).normalized()


def across(n):
    """Two directions in a glass facing `n`: up it, and across it."""
    v = (Vector((0.0, 0.0, 1.0)) - n * n.z).normalized()
    return v, n.cross(v)


def glass_face(P, mesh, points, n, tone):
    """A face through `points` (building coordinates, `P` turning them into Blender's)
    turned to face `n`."""
    points = [P(*p) for p in points]
    if normal(points).dot(Vector(P(*n)) - Vector(P(0, 0, 0))) < 0:
        points = list(reversed(points))
    mesh.face(points, tone)


def cut_oblong(c, v, w, half_w, half_h, cut):
    """An oblong with its corners cut, round its middle `c` in the plane of `v` (up) and
    `w` (across)."""
    hw, hh = half_w, half_h
    corners = [(hw, cut - hh), (hw, hh - cut), (hw - cut, hh), (cut - hw, hh), (-hw, hh - cut), (-hw, cut - hh), (cut - hw, -hh), (hw - cut, -hh)]
    return [c + w * a + v * b for a, b in corners]


def oval(c, v, w, half_w, half_h, n=12, power=2.6):
    """A (super)ellipse round `c` in the plane of `v` (up) and `w` (across)."""
    out = []
    for i in range(n):
        t = 2 * math.pi * i / n
        x = half_w * math.copysign(abs(math.cos(t)) ** (2 / power), math.cos(t))
        y = half_h * math.copysign(abs(math.sin(t)) ** (2 / power), math.sin(t))
        out.append(c + w * x + v * y)
    return out


def door_mirror(pieces, P, side, eye, at, glass, convex, flank_at, pod, foot, power=2.6, tone="Paint", n=12, foot_tone="Dark"):
    """A door mirror (`side` -1 the left, 1 the right): a rounded pod drawn out forwards on a
    foot, its glass aimed for the driver: behind and a little out, the car's flank just in
    view at its inner edge. `at` the glass's middle (building coordinates: along, across, up),
    `glass` its half width and height, `convex` in %, `flank_at` where the flank is widest
    (along, across), `pod`: (ahead of the glass, share of its width, of its height), from the
    front, `power` how square, `tone` its colour; `foot`: (along, across, up, half length, half thickness), from the door;
    `n`: how many corners go round the pod; `foot_tone`: the foot's colour."""
    mesh = pieces.whole("Mirror.L" if side < 0 else "Mirror.R")
    hw, hh = glass
    x, a, z = at
    m = Vector((x, side * a, z))
    half = (1 + convex / 100) * hw / (m - eye).length
    flank = math.atan2(abs(m.y) - flank_at[1], flank_at[0] - m.x)
    turn, down = 0.85 * half - flank, -0.025
    count, n = n, aimed(eye, m, Vector((math.cos(turn) * math.cos(down), side * math.sin(turn) * math.cos(down), math.sin(down))))
    v, w = across(n)
    ahead = Vector((-1.0, -0.10 * side, -0.06))  # the pod points down the road, not off its glass
    solid(mesh, [[P(*p) for p in oval(m + ahead * d, v, w, hw * sw, hh * sh, count, power)] for d, sw, sh in pod], tone)
    glass_face(P, mesh, oval(m + n * 0.002, v, w, hw * 1.04, hh * 1.05, count, power), n, "Dark")
    glass_face(P, mesh, oval(m + n * 0.004, v, w, hw, hh, count, power), n, "Mirror")
    if not foot:  # (the car makes one of its own)
        return
    rings = []
    for x, a, z, long, thick in foot:
        rings.append([P(x + long * dx, side * a, z + thick * dz + long * dx * 0.10) for dx, dz in ((1, 0), (0.55, -0.8), (-0.5, -1), (-1, -0.2), (-0.6, 0.8), (0.4, 1))])
    solid(mesh, rings, foot_tone)


def interior_mirror(mesh, P, up, eye, x, target, glass, cuts):
    """The rear-view mirror hung from the windscreen's upper glass on the `mesh` (the
    `Shell`): a dark housing on a stem from a pad stuck to the glass's inside, its glass
    (half width and height `glass`, its middle at station `x` in the middle of the car)
    aimed for `eye` at `target`; `cuts`: its housing's corners cut, outer and inner, and
    the glass's. `up(x)`: the windscreen's height in the middle. The mirror hangs as high
    as its housing goes a gap under the glass. Its station is the car's: far enough ahead
    of the eye that the whole mirror shows in the driver's view at the default field of
    view (`camera::DRIVER_FOV`, a 16:9 window)."""
    hw, hh = glass
    z = up(x)
    while True:
        m = Vector((x, 0.0, z))
        n = aimed(eye, m, target - m)
        v, w = across(n)
        housing = [cut_oblong(m - n * 0.004, v, w, hw + 0.007, hh + 0.007, cuts[0]), cut_oblong(m - n * 0.028, v, w, hw - 0.003, hh, cuts[1])]
        if all(p.z <= up(p.x) - 0.018 for ring in housing for p in ring):
            break
        z -= 0.001
    solid(mesh, [[P(*p) for p in ring] for ring in housing], "Dark")
    # The stem: from the housing's back near its top straight up to the glass (across
    # it), to a pad whose top lies just under the glass.
    foot = m - n * 0.018 + v * 0.016
    slope = (up(foot.x + 0.05) - up(foot.x - 0.05)) / 0.1
    off = Vector((-slope, 0.0, 1.0)).normalized()  # off the glass, into it
    along = Vector((1.0, 0.0, slope)).normalized()  # up the glass
    t = 0.0
    while (foot + off * t).z < up((foot + off * t).x) - 0.012:
        t += 0.001
    pad = foot + off * t
    car_across = Vector((0.0, 1.0, 0.0))

    def ring(c, d):
        return [c + along * (sa * d[0]) + car_across * (sb * d[1]) for sa, sb in ((1, 1), (-1, 1), (-1, -1), (1, -1))]

    solid(mesh, [[P(*p) for p in ring(foot, (0.006, 0.006))], [P(*p) for p in ring(pad, (0.006, 0.006))]], "Dark")
    plate = ring(pad, (0.025, 0.017))
    solid(mesh, [[P(p.x, p.y, up(p.x) - under) for p in plate] for under in (0.012, 0.006)], "Dark")
    glass_face(P, mesh, cut_oblong(m, v, w, hw, hh, cuts[2]), n, "Mirror")


def flare(mesh, P, side_at, centre, r, section, under, foot, rivets, ends=1.0, steps=24):
    """A widebody flare round a wheel arch (see "Widebody pieces" in CLAUDE.md): a solid of
    its own lofted round the arch of radius `r` about `centre` (station, height), down to
    height `foot` at its ends. `section`: (out from the arch's edge, out from the body)
    points round from the flange's top edge on the body to the lip and back under it, the
    bands from point `under` on dark (they face the wheel); `side_at(s, z)`: how far out
    the body's side is there. `rivets`: (how many, out from the arch's edge, out from the
    body, size, tone) of the heads along a bolt-on one's flange, or None (a factory one,
    its section running out flat onto the body). `ends`: how far it stands out at its feet
    (a share of the section's), so a factory one fades into the sill below the axle; or a
    function of the way round (0 to 1) giving the share there, for one that fades softly
    (where it's 0 the section lies just inside the body). `steps`: how many pieces the arch has."""
    cx, cz = centre
    # Its path round the arch (station, height, out from the arch's middle), front foot to
    # rear foot.
    path = [(cx - r, foot, (-1.0, 0.0))]
    for i in range(steps + 1):
        t = math.pi * (1 - i / steps)
        path.append((cx + r * math.cos(t), cz + r * math.sin(t), (math.cos(t), math.sin(t))))
    path.append((cx + r, foot, (1.0, 0.0)))

    def point(s, z, n, out, side):
        ps, pz = s + n[0] * out, z + n[1] * out
        return P(ps, side_at(ps, pz) + side, pz)

    last = len(path) - 1
    if callable(ends):
        shares = [ends(i / last) for i in range(last + 1)]
        rings = [[point(s, z, n, out, side * k - 0.004 * (1 - k)) for out, side in section] for (s, z, n), k in zip(path, shares)]
        # (Which way its faces point is judged where it stands out in full, by the band up
        # to the lip: the first ones lie nearly flat.)
        full = [[point(s, z, n, out, side) for out, side in section] for s, z, n in path]
    else:
        full = rings = [[point(s, z, n, out, side * (ends if i in (0, last) else 1.0)) for out, side in section] for i, (s, z, n) in enumerate(path)]
    for a, b, full_a, full_b in zip(rings, rings[1:], full, full[1:]):
        middle = Vector([sum(p[i] for p in full_a + full_b) / (2 * len(a)) for i in range(3)])
        for k in range(len(section)):
            j = (k + 1) % len(section)
            quad = [a[k], a[j], b[j], b[k]]
            i = under - 1 if callable(ends) else k
            j = (i + 1) % len(section)
            whole = [full_a[i], full_a[j], full_b[j], full_b[i]]
            centre_ = Vector([sum(p[i] for p in whole) / 4 for i in range(3)])
            if normal(whole).dot(centre_ - middle) < 0:
                quad.reverse()
            mesh.face(quad, "Dark" if k >= under else "Paint")
    for ring_, ahead in ((rings[0], rings[1]), (rings[-1], rings[-2])):
        cap = list(ring_)
        if normal(cap).dot(Vector(cap[0]) - Vector(ahead[0])) < 0:
            cap.reverse()
        mesh.face(cap, "Paint")
    count, out, side, size, tone = rivets or (0, 0.0, 0.0, 0.0, None)
    for i in range(count):
        t = math.pi * (0.04 + 0.92 * i / (count - 1))
        n = (-math.cos(t), math.sin(t))
        s, z = cx + r * n[0], cz + r * n[1]
        mesh.box(point(s, z, n, out, side), (size, size, size), tone)


class End:
    """An end of the car in plan (as `corwin.py`'s): `low` and `top`, the outlines of the
    bumper and of the body over it (how far behind the tip the outline is at a across; the
    top's starts `ledge` behind, the bumper's top between), each followed by the rings' bow
    out to `a0`; beyond, the bow goes on at `slope` and the rings are cut to the outline, out to `half`
    (the body's half-width there).
    The bow fades out over `reach` behind the ledge's station. Top points change from the
    bumper's bow to the body's over the bumper's top, from `blend` behind the tip."""

    def __init__(self, low, top, ledge, blend, reach, half):
        self.ledge, self.blend, self.width = ledge, blend, half
        self.levels = []
        for (points, a0, slope), far in zip((low, top), reach):
            plan = Curve(points)
            self.levels.append((plan, a0, slope, far, self._outline(plan, a0, slope, far)))

    def _bow(self, level, a):
        plan, a0, slope, _, _ = self.levels[level][:5]
        return plan(min(a, a0)) - plan(0.0) + slope * max(a - a0, 0.0)

    def fade(self, level, d):
        far = self.levels[level][3]
        return 1.0 if d <= self.ledge else clamp(1 - (d - self.ledge) / far) ** 2

    def _outline(self, plan, a0, slope, far):
        """(behind the tip, half-width) of the rings' cut, from a0 out."""
        bow = lambda a: plan(min(a, a0)) - plan(0.0) + slope * max(a - a0, 0.0)  # noqa: E731
        fade = lambda d: 1.0 if d <= self.ledge else clamp(1 - (d - self.ledge) / far) ** 2  # noqa: E731
        table = []
        for i in range(201):
            a = lerp(a0, self.width, i / 200)
            lo, hi = 0.0, 3.0
            for _ in range(60):
                mid = (lo + hi) / 2
                lo, hi = (mid, hi) if mid + bow(a) * fade(mid) < plan(a) else (lo, mid)
            table.append((max(lo, table[-1][0] if table else 0.0), a))
        return table

    def half(self, level, d):
        """The half-width of the rings' cut at `d` behind the tip."""
        table = self.levels[level][4]
        if d <= table[0][0]:
            return table[0][1]
        for (d0, a0), (d1, a1) in zip(table, table[1:]):
            if d <= d1:
                return a0 if d1 <= d0 else lerp(a0, a1, (d - d0) / (d1 - d0))
        return self.width

    def shear(self, level, d, a):
        """How far behind its station a side point at `a` across sits."""
        return self._bow(level, a) * self.fade(level, d)

    def lam(self, d):
        """0 on the bumper's face and top, 1 from the ledge's inner edge."""
        return smooth((d - self.blend) / (self.ledge - self.blend))

    def top_half(self, d):
        """The half-width the top's points span."""
        if d >= self.ledge:
            return self.half(1, d)
        return lerp(self.half(0, d), self.levels[1][1], self.lam(d))

    def top_shear(self, d, a):
        """As `shear`, for the top's points."""
        if d >= self.ledge:
            return self.shear(1, d, a)
        return lerp(self._bow(0, a), self._bow(1, a), self.lam(d))

    def plan(self, level, a):
        """How far behind the tip the outline is at `a` across."""
        return self.levels[level][0](a)


def rounded(x0, x1, z0, z1, radii, n=4):
    """A rectangle in a view's plane with rounded corners: `radii` at (x0, z0), (x1, z0),
    (x1, z1), (x0, z1); counter-clockwise."""
    out = []
    corners = ((x0, z0, 1, 1, 180), (x1, z0, -1, 1, 270), (x1, z1, -1, -1, 0), (x0, z1, 1, -1, 90))
    for (x, z, sx, sz, start), r in zip(corners, radii):
        if r <= 0:
            out.append((x, z))
            continue
        cx, cz = x + sx * r, z + sz * r
        for i in range(n + 1):
            t = math.radians(start + 90 * i / n)
            out.append((cx + r * math.cos(t), cz + r * math.sin(t)))
    return out


def cut(polygon, p, q, left):
    """`polygon` (2D) cut along the line from p to q: its part on the line's left (seen
    going from p to q), or on its right."""
    side = lambda m: ((q[0] - p[0]) * (m[1] - p[1]) - (q[1] - p[1]) * (m[0] - p[0])) * (1 if left else -1)  # noqa: E731
    out = []
    for m, n in zip(polygon, polygon[1:] + polygon[:1]):
        dm, dn = side(m), side(n)
        if dm >= 0:
            out.append(m)
        if (dm >= 0) != (dn >= 0):
            t = dm / (dm - dn)
            out.append((m[0] + t * (n[0] - m[0]), m[1] + t * (n[1] - m[1])))
    return out


def left_only(pieces, bvh, name, polygon, view, tone, other, lift, cell):
    """A decal in `tone` on the left half only and in `other` on the right, on the whole
    piece `name` (a lamp on one side, see "Lamps" in CLAUDE.md): cast on the right, where
    the BVH is, and mirrored, so the model stays mirrored."""
    cast = Mesh()
    decal(cast, bvh, polygon, *view, tone, cell=cell, lift=lift)
    for face in cast.faces:
        pieces.whole(name).face([cast.verts[i] for i in face], other)
        pieces.whole(name).face([(-cast.verts[i].x, cast.verts[i].y, cast.verts[i].z) for i in reversed(face)], tone)


def loft(pieces, rings, xs, classify, weld=False, patches=()):
    """The body's faces: the quads between neighbouring `rings` (Blender points, at stations
    `xs`), each band k (ring points k, k + 1) going to the piece `classify(k, xm)` says
    (piece, outside tone, inside tone; xm the station between). `weld`: the faces are one
    welded skin (see "Welded skins"). `patches` (`Patch`): parts of the loft drawn as tiles
    of their own in place of the quads (a window's rounded corner, a raked post)."""
    for patch in patches:
        # (On the stations, which a script may have rounded.)
        for end in ("x0", "x1"):
            x = min(xs, key=lambda s: abs(s - getattr(patch, end)))
            if abs(x - getattr(patch, end)) > 1e-6:
                sys.exit(f"a patch's end {getattr(patch, end)} must be a station of the loft")
            setattr(patch, end, x)
    for i in range(len(xs) - 1):
        xm = (xs[i] + xs[i + 1]) / 2
        a, b = rings[i], rings[i + 1]
        for k in range(len(a) - 1):
            patch = next((p for p in patches if p.x0 < xm < p.x1 and p.u0 <= k < p.u1), None)
            if patch:
                patch.cell(pieces, a, b, xs[i], xs[i + 1], k, weld)
                continue
            quad = [a[k], a[k + 1], b[k + 1], b[k]]
            if normal(quad).length < 1e-9:
                continue
            name, tone, inside = classify(k, xm)
            pieces.mesh(name).face(quad, tone, inside, skin=weld)


# Patches: shapes that cross a loft's bands
#
# A loft's pieces and tones change only along its stations and ring points, so its window
# frames are bands with straight ends. A round-cornered window, a raked post or anything
# else whose edge runs across the bands is a `Patch`: a region of the loft between two
# stations (x0, x1) and two ring points (u0, u1), tiled in the loft's own coordinates
# (x the station, u the place along the ring: between ring points floor(u) and the next).
# `loft` cuts every tile to each of the region's cells and puts the pieces on the cell's
# bilinear surface, so they lie on the loft as its quads do, and a tile's corner on a
# cell's edge lies on that edge exactly: a welded skin takes them as it takes the quads
# (`weld` mends the T-junctions with the cells round the region). Tiles go on as skin
# faces of their own piece and tones, an inside's tone too (a frame's dark trim seen from
# the cabin), so the shape is part of the body seen from inside as well, never a decal
# over glass. `rounded_corner` makes the tiles of a window's rounded corner.


class Patch:
    """A region of a loft (stations x0 < x1, both stations of the loft; ring points
    u0 < u1, whole numbers) drawn as `tiles` instead of its quads: each (polygon of (x, u)
    points, piece, tone, inside tone or None), convex, together covering the region
    exactly (see "Patches")."""

    def __init__(self, x0, x1, u0, u1, tiles):
        self.x0, self.x1, self.u0, self.u1, self.tiles = x0, x1, u0, u1, tiles

    def cell(self, pieces, a, b, x0, x1, k, weld):
        """The tiles' parts in the cell between rings a (at station x0) and b (at x1),
        ring points k and k + 1, as faces on the cell's bilinear surface."""

        def at(x, u):
            s, t = (x - x0) / (x1 - x0), u - k
            p = Vector(a[k]).lerp(Vector(a[k + 1]), t)
            q = Vector(b[k]).lerp(Vector(b[k + 1]), t)
            return tuple(p.lerp(q, s))

        for polygon, name, tone, inside in self.tiles:
            piece = list(polygon)
            for axis, value, above in [(0, x0, True), (0, x1, False), (1, k, True), (1, k + 1, False)]:
                piece = _clip(piece, axis, value, above)
                if len(piece) < 3:
                    break
            piece = [p for j, p in enumerate(piece) if abs(p[0] - piece[j - 1][0]) + abs(p[1] - piece[j - 1][1]) > 1e-9]
            if len(piece) < 3:
                continue
            # Round as the loft's quads go: clockwise in (x, u).
            area = sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(piece, piece[1:] + piece[:1]))
            if area > 0:
                piece.reverse()
            points = [at(*p) for p in piece]
            if normal(points).length < 1e-9:
                continue
            pieces.mesh(name).face(points, tone, inside, skin=weld)


def rounded_corner(surface, x, u, sx, su, rx, rd, x_far, u_far, layers, fill, n=8):
    """The `Patch` of an opening's rounded corner (a window's glass in its frame) on a
    loft. The opening's straight edges meet at the corner (station x, ring point u); it
    lies towards `sx` (+1 or -1: on along the stations, or back) and `su` (along the ring,
    up or down its points). The corner is rounded as a quarter ellipse, `rx` along the
    stations and `rd` along the ring (metres on the surface). The patch reaches on to the
    station `x_far` (at least `rx` on) and along the ring to the ring point `u_far`
    (further than `rd`), the bands carried on straight, so the round's ends need no
    station or ring point of their own (a station costs a whole ring of faces).
    `layers`, from the edge in: ((width along the stations, width along the ring),
    (piece, tone, inside)) for each band round the opening (the frame), the last
    (None, (piece, tone, inside)) the opening's middle (the glass); `fill` (piece, tone,
    inside) the body's surface the rounding takes from the corner. `surface(x, u)`: the
    loft's point (a `Wrap`'s `surface`), for measuring along the ring. Beyond the patch
    the bands are the loft's own: a ring point on the frame's inner edge along the ring
    (its width in from the edge, so the two meet), the frame across the opening's other
    ends another patch or a station."""

    def along(xx, d):
        """The place along the ring d metres from u at station xx."""
        if d <= 0:
            return float(u)
        walked, j = 0.0, 0
        while True:
            p, q = surface(xx, u + su * j), surface(xx, u + su * (j + 1))
            step = (q - p).length
            if walked + step >= d and step > 0:
                return u + su * (j + (d - walked) / step)
            walked += step
            j += 1
            if j >= abs(u_far - u):
                sys.exit(f"rounded_corner: {rd} m along the ring at {xx} is past its point {u_far}")

    def place(X, D):
        """(x, u) of a point X along the stations and D along the ring into the opening."""
        xx = x + sx * X
        return (xx, float(u_far) if D is None else along(xx, D))

    widths = [w for w, _ in layers[:-1]]
    cum = [(0.0, 0.0)]
    for wx, wd in widths:
        cum.append((cum[-1][0] + wx, cum[-1][1] + wd))
    if cum[-1][0] >= rx or cum[-1][1] >= rd:
        sys.exit("rounded_corner: the bands are wider than the corner's round")
    angles = [math.pi / 2 * i / n for i in range(n + 1)]
    arcs = [[place(rx - (rx - cx) * math.cos(t), rd - (rd - cd) * math.sin(t)) for t in angles] for cx, cd in cum]
    tiles = []
    k = place(0.0, 0.0)
    tiles += [([k, p, q], *fill) for p, q in zip(arcs[0], arcs[0][1:])]
    for (_, kind), outer, inner in zip(layers, arcs, arcs[1:]):
        tiles += [([p, q, s, r], *kind) for p, q, r, s in zip(outer, outer[1:], inner, inner[1:])]
    centre = place(rx, rd)
    tiles += [([centre, p, q], *layers[-1][1]) for p, q in zip(arcs[-1], arcs[-1][1:])]
    # Beyond the round, on along the ring to u_far: each band straight across.
    edges = [c[0] for c in cum] + [rx]
    for (_, kind), e0, e1 in zip(layers, edges, edges[1:]):
        tiles.append(([place(e0, rd), place(e1, rd), place(e1, None), place(e0, None)], *kind))
    # And on along the stations to x_far: each band straight along.
    reach = abs(x_far - x)
    if reach < rx - 1e-9:
        sys.exit(f"rounded_corner: the station {x_far} is short of the round's end")
    if reach > rx + 1e-9:
        edges = [c[1] for c in cum] + [None]
        for j, ((_, kind), e0, e1) in enumerate(zip(layers, edges, edges[1:])):
            tile = [place(rx, e0), place(reach, e0), place(reach, e1), place(rx, e1)]
            if e1 is None:
                tile.append(place(rx, rd))  # (the round's centre, a corner of its tiles)
            tiles.append((tile, *kind))
    return Patch(min(x, x_far), max(x, x_far), min(u, u_far), max(u, u_far), tiles)


# Welded skins
#
# A loft's bands go to different pieces (shell, doors, bonnet...) and tones (paint, glass,
# chrome frames), each piece its own object. Made with `loft(..., weld=True)` they are one
# skin all the same, closed over the whole car, so no light shows through anywhere:
#
# - Every corner is a ring point, shared by the faces round it whatever piece or tone they
#   are: two pieces meet on the same corners, never edge to edge on corners of their own.
#   Where a band narrows to nothing (two ring points at one place, e.g. a frame's band
#   where there's no glass) its faces are left out; its neighbours share the points.
# - No T-junctions: where one side of an edge has a corner the other hasn't (the ends,
#   where a ring shrinks to a line and the top's and the floor's points lie on it at
#   different places), `weld` puts that corner into the other side's face too.
# - The skin is cut into triangles by `weld` (`triangulate`: never a sliver of three
#   corners in a line, which the game drops), and `Mesh.object` leaves them as they are
#   (no merging of flat faces over a skin).
# - Insides are welded too: each corner's inside is moved in along that corner's own
#   direction (the angle-weighted normal of the skin round it, across pieces, on the
#   centreline straight in), the same in every face, so an inside never cracks where its
#   faces bend (with each face moved along its own normal, a bent quad's two triangles
#   part along their diagonal, and the sky shows through from the cabin).
# - `export` checks it (`check_skin`): the skin closed (every edge between exactly two
#   faces, wound alike), insides meeting their neighbours', at the file's millimetres.
#
# Decals stay what they are, details lifted off the skin (lamps, shut lines, a vent post
# on the glass); anything the eye sees as part of the body's surface (a pillar, a window's
# frame) is a band of the loft instead, with ring points or stations on its edges.


# Twice the least area (m²) a triangle on the millimetres' grid can have, halved: a
# triangle (or a corner's cross product) under it has its corners in a line. (mathutils
# works in single precision, so a test against nought would see noise.)
GRAIN = 5e-7


def triangulate(points):
    """Triangles (corner numbers) of a polygon (Blender points, counter-clockwise seen from
    outside, perhaps bent, perhaps with corners in a line along an edge): cut off the
    roundest ear each time, never one of three corners in a line or one holding another
    corner."""
    n = normal(points)
    if len(points) < 3 or n.length < GRAIN:
        return []
    n.normalize()
    left = list(range(len(points)))
    out = []

    def roundness(a, b, c):
        """The ear's smallest angle, or None if it isn't one."""
        p, q, r = (Vector(points[i]) for i in (a, b, c))
        if (q - p).cross(r - q).dot(n) <= GRAIN:
            return None  # a hollow corner, or three in a line
        for i in left:
            if i in (a, b, c):
                continue
            # (On the cut's edge counts as inside: it would be a T-junction.)
            x = Vector(points[i])
            if all((v - u).cross(x - u).dot(n) >= -GRAIN for u, v in ((p, q), (q, r), (r, p))):
                return None
        angles = [(q - p).angle(r - p, 0.0), (p - q).angle(r - q, 0.0), (p - r).angle(q - r, 0.0)]
        return min(angles)

    while len(left) > 3:
        best = None
        for j in range(len(left)):
            a, b, c = left[j - 1], left[j], left[(j + 1) % len(left)]
            q = roundness(a, b, c)
            if q is not None and (best is None or q > best[0]):
                best = (q, j)
        if best is None:
            sys.exit(f"triangulate: no ear in {[tuple(points[i]) for i in left]}")
        j = best[1]
        out.append((left[j - 1], left[j], left[(j + 1) % len(left)]))
        del left[j]
    a, b, c = left
    p, q, r = (Vector(points[i]) for i in left)
    if (q - p).cross(r - q).length > GRAIN:
        out.append((a, b, c))
    return out


def _merge_flat(polygons, places, flat):
    """`polygons` (mesh, face number, corner ids, tone, inside) with neighbours of one
    mesh and tones that lie within `flat` (radians) of a first one merged into one polygon
    (cheaper; corners inside such a patch go, those on its edge all stay, so its
    neighbours keep theirs). A patch that would have a hole or touch itself at a corner
    stays as it was. Returns the polygons, merged ones in their first's place (the
    others' corner lists empty)."""
    normals = []
    for _, _, loop, _, _ in polygons:
        n = normal([places[v] for v in loop])
        normals.append(n.normalized() if n.length > GRAIN else None)
    owner = {}
    for i, (_, _, loop, _, _) in enumerate(polygons):
        for j in range(len(loop)):
            owner[(loop[j - 1], loop[j])] = i
    group = lambda i: (id(polygons[i][0]), polygons[i][3], polygons[i][4])  # noqa: E731
    cos = math.cos(flat)
    done = [False] * len(polygons)
    out = [list(p) for p in polygons]
    for seed in range(len(polygons)):
        if done[seed] or normals[seed] is None:
            continue
        patch, todo = [seed], [seed]
        done[seed] = True
        while todo:
            i = todo.pop()
            loop = polygons[i][2]
            for j in range(len(loop)):
                other = owner.get((loop[j], loop[j - 1]))
                if (
                    other is None or done[other] or normals[other] is None
                    or group(other) != group(seed) or normals[other].dot(normals[i]) < cos
                ):
                    continue
                done[other] = True
                patch.append(other)
                todo.append(other)
        if len(patch) == 1:
            continue
        # The patch's edge: the edges not shared within it, one loop round it.
        edges = {(polygons[i][2][j - 1], polygons[i][2][j]) for i in patch for j in range(len(polygons[i][2]))}
        rim = {a: b for a, b in edges if (b, a) not in edges}
        rim_count = sum(1 for a, b in edges if (b, a) not in edges)
        start = next(iter(rim))
        loop, v = [start], rim[start]
        while v != start and len(loop) <= len(rim):
            loop.append(v)
            v = rim.get(v)
        if rim_count != len(rim) or len(loop) != len(rim) or v != start:
            for i in patch[1:]:
                done[i] = False  # (a hole or a pinch: left as they are, seeds of their own)
            continue
        out[seed][2] = loop
        for i in patch[1:]:
            out[i][2] = []
    # Corners on a straight edge between two patches (two neighbours, in a line within
    # `flat`) go, from both sides at once.
    neighbours, uses = {}, {}
    for i, (_, _, loop, _, _) in enumerate(out):
        for j in range(len(loop)):
            a, b = loop[j - 1], loop[j]
            neighbours.setdefault(a, set()).add(b)
            neighbours.setdefault(b, set()).add(a)
            uses.setdefault(b, []).append(i)
    for v in sorted(neighbours):
        if len(neighbours[v]) != 2:
            continue
        u, w = sorted(neighbours[v])
        if (places[v] - places[u]).angle(places[w] - places[v], math.pi) > flat:
            continue
        if any(normal([places[c] for c in out[i][2] if c != v]).length < GRAIN for i in uses[v]):
            continue  # (it would leave a face of three corners in a line)
        for i in uses[v]:
            out[i][2].remove(v)
        for a, b in ((u, w), (w, u)):
            neighbours[a].discard(v)
            neighbours[a].add(b)
    return out


def weld(halves, flat=math.radians(0.5)):
    """Makes the skin faces of `halves` (a `Pieces`' right halves) one welded skin: the
    T-junctions mended, faces of one piece and tones that lie flatter than `flat` merged
    (as `Mesh.object` does for the rest), cut into triangles, each corner's inside
    direction worked out (see "Welded skins")."""
    # The corners, numbered by place, put on the file's millimetres (`export`'s): corners
    # nearer than that are one in the file, so they must be one here, with one inside.
    ids, places = {}, []

    def vid(p):
        key = tuple(round(c * 1000) for c in p)
        if key not in ids:
            ids[key] = len(places)
            places.append(Vector(key) / 1000)
        return ids[key]

    polygons = []  # (mesh, face number, corner ids)
    for mesh in halves.values():
        for k, (face, skin) in enumerate(zip(mesh.faces, mesh.skins)):
            if skin:
                loop = [vid(mesh.verts[i]) for i in face]
                loop = [v for j, v in enumerate(loop) if v != loop[j - 1]]
                if len(loop) < 3:
                    continue
                polygons.append((mesh, k, loop, mesh.tones[k], mesh.insides[k]))
    # T-junctions: a corner on another face's edge goes into that face. The corners in
    # cells of a grid, so each edge looks at those near it only.
    cell = 0.05
    grid = {}
    for i, p in enumerate(places):
        grid.setdefault(tuple(math.floor(c / cell) for c in p), []).append(i)
    tolerance = 1e-3  # (the millimetres' rounding moves corners off a straight edge)
    while True:
        edges = {(loop[j - 1], loop[j]) for _, _, loop, _, _ in polygons for j in range(len(loop))}
        changed = False
        for _, _, loop, _, _ in polygons:
            for j in reversed(range(len(loop))):
                a, b = loop[j - 1], loop[j]
                if (b, a) in edges:
                    continue
                p, q = places[a], places[b]
                d = q - p
                length2 = d.length_squared
                lo = [math.floor((min(p[c], q[c]) - tolerance) / cell) for c in range(3)]
                hi = [math.floor((max(p[c], q[c]) + tolerance) / cell) for c in range(3)]
                on = []
                for x in range(lo[0], hi[0] + 1):
                    for y in range(lo[1], hi[1] + 1):
                        for z in range(lo[2], hi[2] + 1):
                            for i in grid.get((x, y, z), ()):
                                if i in (a, b):
                                    continue
                                t = (places[i] - p).dot(d) / length2
                                if 1e-6 < t < 1 - 1e-6 and (p + d * t - places[i]).length < tolerance:
                                    on.append((t, i))
                if on:
                    loop[j:j] = [i for _, i in sorted(on)]
                    changed = True
        if not changed:
            break
    # Triangles, and each corner's direction in: the angle-weighted normals of the
    # triangles round it, whatever their piece (on the centreline the mirror's cancel
    # across).
    if flat > 0:
        polygons = _merge_flat(polygons, places, flat)
    sums = [Vector((0.0, 0.0, 0.0)) for _ in places]
    cut = {}
    for mesh, k, loop, _, _ in polygons:
        triangles = [[loop[i] for i in tri] for tri in triangulate([places[v] for v in loop])]
        cut[(id(mesh), k)] = triangles
        for tri in triangles:
            p = [places[v] for v in tri]
            n = (p[1] - p[0]).cross(p[2] - p[0]).normalized()
            for c in range(3):
                sums[tri[c]] += n * (p[(c + 1) % 3] - p[c]).angle(p[(c + 2) % 3] - p[c], 0.0)
    for v, s in enumerate(sums):
        if abs(places[v].x) < 1e-9:
            s.x = 0.0
    # Each half again: its own faces as they were, its skin's as the triangles.
    for mesh in halves.values():
        if not any(mesh.skins):
            continue
        old = (list(mesh.verts), list(mesh.faces), list(mesh.tones), list(mesh.insides), list(mesh.skins))
        mesh.verts, mesh.faces, mesh.tones, mesh.insides, mesh.skins = [], [], [], [], []
        used = set()
        for k, (face, tone, inside, skin) in enumerate(zip(*old[1:])):
            if not skin:
                mesh.face([old[0][i] for i in face], tone, inside)
                continue
            for tri in cut.get((id(mesh), k), []):
                mesh.face([places[v] for v in tri], tone, inside, skin=True)
                used.update(tri)
        mesh.offsets = [(places[v], sums[v].normalized() if sums[v].length > 1e-9 else Vector((0.0, 0.0, 0.0))) for v in sorted(used)]


def check_skin():
    """Checks the welded skin of every piece object (`Mesh.object`'s "skin" attribute) as
    `export` writes it (millimetres, triangles of one place dropped, and those of three
    corners in a line, which the game drops): every edge of the skin between exactly two
    triangles, wound alike (none open, no T-junction, none shared by more); where two
    triangles with insides meet, their insides meet on the same corners. Exits with the
    flaws found."""
    stand_ins = {name for name in REPLACES if name in bpy.data.objects and "skin" in bpy.data.objects[name].data.attributes}
    _check_skin(set(stand_ins), "")
    if stand_ins:
        # And with the stand-ins in their pieces' places.
        _check_skin({REPLACES[name] for name in stand_ins}, f" (with {', '.join(sorted(stand_ins))})")


# The pieces drawn in another's place (the game's `Part`): with a welded skin, the skin is
# checked with each.
REPLACES = {
    "WideFender.L": "Fender.L",
    "WideFender.R": "Fender.R",
    "SportFrontBumper": "FrontBumper",
    "SportRearBumper": "RearBumper",
}


def _check_skin(leave_out, variant):
    tris = []  # (piece, skin corners, inside corners or None)
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH" or obj.name.startswith("_") or "skin" not in obj.data.attributes:
            continue
        if obj.name in leave_out:
            continue
        kinds = [a.value for a in obj.data.attributes["skin"].data]
        mm = lambda v: tuple(round(c * 1000) for c in obj.matrix_world @ obj.data.vertices[v].co)  # noqa: E731
        polygons = list(obj.data.polygons)
        for k, polygon in enumerate(polygons):
            if kinds[k] != 1:
                continue
            inner = None
            if k + 1 < len(polygons) and kinds[k + 1] == 2:
                # (The inside runs the other way round: its corners turned back.)
                inner = [mm(v) for v in reversed(polygons[k + 1].vertices)]
            tris.append((obj.name, [mm(v) for v in polygon.vertices], inner))
    if not tris:
        return

    def flat(c):
        (ax, ay, az), (bx, by, bz), (cx, cy, cz) = c
        u, v = (bx - ax, by - ay, bz - az), (cx - ax, cy - ay, cz - az)
        return (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]) == (0, 0, 0)

    flaws = []
    edges = {}
    for t, (name, corners, _) in enumerate(tris):
        if len(set(corners)) < 3:
            continue
        if flat(corners):
            flaws.append(f"{name}: three corners in a line at {corners[0]} mm")
            continue
        for j in range(3):
            edges.setdefault((corners[j], corners[(j + 1) % 3]), []).append((t, j))
    for (a, b), uses in edges.items():
        back = edges.get((b, a), [])
        if len(uses) > 1:
            flaws.append(f"{tris[uses[0][0]][0]}: an edge {a}-{b} mm in {len(uses)} triangles wound alike")
        elif not back:
            flaws.append(f"{tris[uses[0][0]][0]}: an open edge {a}-{b} mm")
        elif len(back) == 1 and a < b:
            (s, i), (t, j) = uses[0], back[0]
            inner_s, inner_t = tris[s][2], tris[t][2]
            if inner_s and inner_t and {inner_s[i], inner_s[(i + 1) % 3]} != {inner_t[j], inner_t[(j + 1) % 3]}:
                flaws.append(f"{tris[s][0]}/{tris[t][0]}: insides apart along {a}-{b} mm")
    if flaws:
        print("\n".join(flaws[:40]))
        sys.exit(f"the welded skin{variant} has {len(flaws)} flaws (see above; Blender's frame, mm)")
    print(f"welded skin{variant}: {len(tris)} triangles, closed, insides welded")


# Views for decals: (origin, right, up) of the plane they're drawn in.
SIDE = ((0, 0, 0), (0, 1, 0), (0, 0, 1))  # from the right: (Blender Y, z)
FRONT = ((0, 0, 0), (-1, 0, 0), (0, 0, 1))  # from ahead: (-a, z)
REAR = ((0, 0, 0), (1, 0, 0), (0, 0, 1))  # from behind: (a, z)
TOP = ((0, 0, 0), (1, 0, 0), (0, 1, 0))  # from above: (a, Blender Y)


def _clip(polygon, axis, value, keep_above):
    """Sutherland-Hodgman: `polygon` (2D) clipped to one side of the line axis = value."""
    out = []
    for p, q in zip(polygon, polygon[1:] + polygon[:1]):
        pin = (p[axis] >= value) == keep_above
        qin = (q[axis] >= value) == keep_above
        if pin:
            out.append(p)
        if pin != qin:
            t = (value - p[axis]) / (q[axis] - p[axis])
            out.append((p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])))
    return out


def decal(mesh, bvh, polygon, origin, u, v, tone, cell=0.06, lift=0.004):
    """Paints `polygon` onto a surface: its 2D points (s, t) are the points origin + s u + t v
    of a plane, cast along u x v (so u, v are the decal's right and up seen from where it's
    looked at) onto the surface in `bvh` and lifted `lift` back towards the viewer. Cut
    into cells of `cell` so it follows the surface's curve. Triangles whose rays miss are
    left out, so keep the polygon inside the surface's outline."""
    origin, u, v = Vector(origin), Vector(u), Vector(v)
    direction = u.cross(v).normalized() * -1  # from the viewer into the surface
    xs = [p[0] for p in polygon]
    ys = [p[1] for p in polygon]
    hits = {}

    def project(s, t):
        key = (round(s, 6), round(t, 6))
        if key not in hits:
            start = origin + s * u + t * v - direction * 5.0
            hit = bvh.ray_cast(start, direction, 10.0)[0]
            hits[key] = None if hit is None else hit - direction * lift
        return hits[key]

    nx = max(1, math.ceil((max(xs) - min(xs)) / cell))
    ny = max(1, math.ceil((max(ys) - min(ys)) / cell))
    for i in range(nx):
        for j in range(ny):
            x0 = min(xs) + (max(xs) - min(xs)) * i / nx
            x1 = min(xs) + (max(xs) - min(xs)) * (i + 1) / nx
            y0 = min(ys) + (max(ys) - min(ys)) * j / ny
            y1 = min(ys) + (max(ys) - min(ys)) * (j + 1) / ny
            piece = list(polygon)
            for axis, value, above in [(0, x0, True), (0, x1, False), (1, y0, True), (1, y1, False)]:
                piece = _clip(piece, axis, value, above)
                if len(piece) < 3:
                    break
            if len(piece) < 3:
                continue
            flat = [Vector((p[0], p[1], 0.0)) for p in piece]
            for tri in geometry.tessellate_polygon([flat]):
                points = [project(*piece[k]) for k in tri]
                if any(p is None for p in points):
                    continue
                if normal(points).dot(direction) > 0:
                    points.reverse()
                if normal(points).length > 1e-10:
                    mesh.face(points, tone)


def _cuts(lo, hi, fixed, most):
    """Cut places from lo to hi: the `fixed` ones between, and more where they're further
    apart than `most`."""
    marks = [lo] + [v for v in fixed if lo < v < hi] + [hi]
    out = []
    for p, q in zip(marks, marks[1:]):
        n = max(1, math.ceil((q - p) / most - 1e-9))
        out += [lerp(p, q, k / n) for k in range(n)]
    return out + [hi]


class Wrap:
    """Painting straight onto a loft's faces: the rings (building points (x, a, z), the
    same count each) at stations `xs`, `P` turning a building point into Blender's. Made
    on first use by `make()` (xs, rings)."""

    def __init__(self, P, make):
        self.P, self.make = P, make
        self.xs = self.rings = None

    def surface(self, x, u):
        """The loft's point at station x and place u along the ring (between ring points
        floor(u) and the next), in Blender's frame: on its faces, between the stations
        around x."""
        if self.xs is None:
            self.xs, self.rings = self.make()
        xs, rings = self.xs, self.rings
        j = max(1, min(bisect.bisect_right(xs, x), len(xs) - 1))
        s = clamp((x - xs[j - 1]) / (xs[j] - xs[j - 1]))
        i = max(0, min(int(u), len(rings[0]) - 2))
        t = u - i
        corner = lambda r, k: Vector(self.P(*r[k]))  # noqa: E731
        a = corner(rings[j - 1], i).lerp(corner(rings[j - 1], i + 1), t)
        b = corner(rings[j], i).lerp(corner(rings[j], i + 1), t)
        return a.lerp(b, s)

    def paint(self, mesh, polygon, tone, lift=0.005, cell=(0.05, 1.0)):
        """Paints `polygon`, given as (station, place along the ring) points, straight onto
        the loft's faces: unlike `decal` it follows the surface round a corner (the nose's,
        the tail's) without stretching. Cut along the loft's stations and ring points (and
        `cell` apart at most), lifted `lift` along the surface's normal."""
        xs, us = [p[0] for p in polygon], [p[1] for p in polygon]
        memo = {}
        surface = self.surface

        def lifted(x, u):
            key = (round(x, 6), round(u, 6))
            if key not in memo:
                e = 1e-4
                du = surface(x, u + e) - surface(x, u - e)
                dx = surface(x + e, u) - surface(x - e, u)
                n = du.cross(dx)
                n = n.normalized() if n.length > 1e-14 else Vector((0, 0, 1))
                memo[key] = (surface(x, u) + n * lift, n)
            return memo[key]

        surface(0, 0)
        xcuts = _cuts(min(xs), max(xs), self.xs, cell[0])
        ucuts = _cuts(min(us), max(us), range(len(self.rings[0])), cell[1])
        for x0, x1 in zip(xcuts, xcuts[1:]):
            for u0, u1 in zip(ucuts, ucuts[1:]):
                piece = list(polygon)
                for axis, value, above in [(0, x0, True), (0, x1, False), (1, u0, True), (1, u1, False)]:
                    piece = _clip(piece, axis, value, above)
                    if len(piece) < 3:
                        break
                if len(piece) < 3:
                    continue
                flat = [Vector((p[0], p[1], 0.0)) for p in piece]
                for tri in geometry.tessellate_polygon([flat]):
                    points = [lifted(*piece[k]) for k in tri]
                    corners = [p for p, _ in points]
                    out = sum((n for _, n in points), Vector((0, 0, 0)))
                    if normal(corners).dot(out) < 0:
                        corners.reverse()
                    if normal(corners).length > 1e-10:
                        mesh.face(corners, tone)


def export(path, smooth=0, convex=None, pieces=PIECES):
    """Writes every piece object (modifiers applied) to the game's model file: text,
    "carmodel 1", with `smooth` (whole degrees, a car made for it: `SMOOTH_ANGLE`) a line
    "smooth <degrees>" (the game shades it smooth as `shade_smooth` does; without, flat),
    with `convex` (left, right: whole percent) a line "convex <left> <right>" (how much
    wider the door mirrors show than flat glass of their outline would, see "Mirrors" in
    CLAUDE.md), then per piece "piece <name>", its vertices "v x y z" (the game's design frame,
    millimetres) and triangles "t a b c tone" (vertex numbers within the piece, the tone's
    place in `TONES`). `pieces`: the names a piece may have, in the file's order (a car's
    `PIECES`; the rocket has its own)."""
    check_skin()
    names = pieces
    depsgraph = bpy.context.evaluated_depsgraph_get()
    pieces = []
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH" or obj.name.startswith("_"):
            continue
        if obj.name not in names:
            sys.exit(f"{obj.name}: not a piece (start helper objects' names with _)")
        evaluated = obj.evaluated_get(depsgraph)
        mesh = evaluated.to_mesh()
        mesh.calc_loop_triangles()
        matrix = obj.matrix_world
        verts, index, triangles = [], {}, []
        for tri in mesh.loop_triangles:
            tone = mesh.materials[tri.material_index].name.split(".")[0]
            if tone not in TONE_INDEX:
                sys.exit(f"{obj.name}: material {tone} is not a tone")
            corners = []
            for v in tri.vertices:
                p = matrix @ mesh.vertices[v].co
                key = (round(p.x * 1000), round(p.z * 1000), round(-p.y * 1000))
                if key not in index:
                    index[key] = len(verts)
                    verts.append(key)
                corners.append(index[key])
            if len(set(corners)) == 3:
                triangles.append((*corners, TONE_INDEX[tone]))
        evaluated.to_mesh_clear()
        pieces.append((obj.name, verts, triangles))
    pieces.sort(key=lambda piece: names.index(piece[0]))
    lines = [HEADER] + ([f"smooth {round(smooth)}"] if smooth else [])
    lines += [f"convex {round(convex[0])} {round(convex[1])}"] if convex else []
    for name, verts, triangles in pieces:
        lines.append(f"piece {name}")
        lines.extend("v %d %d %d" % v for v in verts)
        lines.extend("t %d %d %d %d" % t for t in triangles)
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "w") as f:
        f.write("\n".join(lines) + "\n")
    count = sum(len(t) for _, _, t in pieces)
    size = os.path.getsize(path)
    print(f"wrote {path}: {len(pieces)} pieces, {count} triangles, {size // 1024} KiB")


class Hulls:
    """Parts made as convex hulls of their corners, for the rigs (`lorry.py`,
    `tractor.py`): corners in a script's own building coordinates, turned into Blender's
    by `to_blender`."""

    def __init__(self, to_blender):
        self.to_blender = to_blender

    def part(self, mesh, corners, tone):
        """The convex hull of `corners` as faces in `tone`, pointing out."""
        bm = bmesh.new()
        for c in corners:
            bm.verts.new(self.to_blender(*c))
        bmesh.ops.convex_hull(bm, input=list(bm.verts))
        # (What the hull left inside isn't part of it.)
        loose = [v for v in bm.verts if not v.link_faces]
        bmesh.ops.delete(bm, geom=loose, context="VERTS")
        bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
        for f in bm.faces:
            mesh.face([tuple(v.co) for v in f.verts], tone)
        bm.free()

    def block(self, mesh, s, a, z, tone):
        """A box from s[0] to s[1], a[0] to a[1], z[0] to z[1]."""
        self.part(mesh, [(x, y, w) for x in s for y in a for w in z], tone)

    def both(self, mesh, s, a, z, tone):
        """A box on each side: `a` the right one's (both positive)."""
        self.block(mesh, s, a, z, tone)
        self.block(mesh, s, (-a[1], -a[0]), z, tone)


def rig_wheels(to_blender, wheels):
    """A rig's wheels for the renders (not written; the game draws its own): each (s,
    across, radius, width) in the script's building coordinates."""
    for i, (s, a, radius, width) in enumerate(wheels):
        bpy.ops.mesh.primitive_cylinder_add(
            vertices=24, radius=radius, depth=width - 0.02,
            location=to_blender(s, a, radius), rotation=(0, 1.5708, 0),
        )
        wheel = bpy.context.object
        wheel.name = f"_wheel{i}"
        wheel.data.materials.append(material("Dark"))


def preview_wheels(wheelbase, track, radius, width):
    """Dark wheels for the renders (not written): front and rear (track, radius, width)."""
    for axle, y in enumerate([wheelbase / 2, -wheelbase / 2]):
        for side in (1, -1):
            bpy.ops.mesh.primitive_cylinder_add(
                vertices=24,
                radius=radius[axle],
                depth=width[axle],
                location=(side * track[axle] / 2, y, radius[axle]),
                rotation=(0, math.pi / 2, 0),
            )
            wheel = bpy.context.object
            wheel.name = f"_wheel{axle}{side}"
            wheel.data.materials.append(material("Dark"))
            # The rim, a disc on the outside.
            bpy.ops.mesh.primitive_cylinder_add(
                vertices=24,
                radius=0.62 * radius[axle],
                depth=0.01,
                location=(side * (track[axle] / 2 + width[axle] / 2 - 0.01), y, radius[axle]),
                rotation=(0, math.pi / 2, 0),
            )
            rim = bpy.context.object
            rim.name = f"_rim{axle}{side}"
            rim.data.materials.append(material("Metal"))


VIEWS = {
    # name: camera direction from the car (X right, Y forward, Z up)
    "front34": (0.75, 1.0, 0.35),
    "rear34": (-0.75, -1.0, 0.35),
    "side": (1.0, 0.0, 0.05),
    "front": (0.0, 1.0, 0.08),
    "rear": (0.0, -1.0, 0.08),
    "top": (0.0, 0.001, 1.0),
}

# Views rendered only when asked for (--views), to judge a shape.
EXTRA_VIEWS = {
    "low34": (0.85, 1.0, 0.1),
    "lowrear34": (-0.85, -1.0, 0.1),
    "side_left": (-1.0, 0.0, 0.05),
    "under": (0.0, 0.001, -1.0),
}


# The body parts a stock car hasn't got (hidden in renders unless asked for).
ADD_ONS = ["FrontLip", "SideSkirt.L", "SideSkirt.R", "RearSpoiler", "RearWing", "Diffuser"]
# The widebody pieces: shown instead of the stock fenders, and over the shell, with
# `render`'s `wide`.
WIDE = ["WideFender.L", "WideFender.R", "RearFlare.L", "RearFlare.R"]
# Another make of a piece, drawn in its place (hidden in renders; `look.py`'s `--sport`).
SPORT = ["SportFrontBumper", "SportRearBumper"]


# Smooth renders' default: sharp where faces meet at more than this (degrees).
SMOOTH_ANGLE = 30.0


def shade_smooth(angle):
    """For the renders only: every piece smooth shaded, sharp where its faces meet at more
    than `angle` degrees or two tones meet (frames, lamps, glass). Works on copies of the
    meshes, so what `export` writes stays as built (it merges the decals' and lofts'
    touching corners, which the file keeps apart)."""
    for obj in bpy.data.objects:
        if obj.type != "MESH" or obj.name.startswith("_"):
            continue
        obj.data = obj.data.copy()
        bm = bmesh.new()
        bm.from_mesh(obj.data)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=2e-4)
        bm.to_mesh(obj.data)
        bm.free()
        obj.data.shade_smooth()
        obj.data.set_sharp_from_angle(angle=math.radians(angle))
        bm = bmesh.new()
        bm.from_mesh(obj.data)
        for e in bm.edges:
            if len({f.material_index for f in e.link_faces}) > 1:
                e.smooth = False
        bm.to_mesh(obj.data)
        bm.free()


def render(folder, size=(960, 540), samples=24, add_ons=False, views=None, scale=5.2, target=(0.0, 0.0, 0.65), wide=False, smooth=None):
    """Renders the model from each of `views` (names in `VIEWS` or `EXTRA_VIEWS`; all of
    `VIEWS` if none) into `folder` (Cycles, on the CPU), the stock pieces only unless
    `add_ons`; with `wide` the widebody pieces (`WIDE`) in the stock fenders' place.
    `scale`: the width the orthographic views show (m), round `target`. Flat shaded as
    the game draws it, or with `smooth` (an angle, see `shade_smooth`) smooth shaded with
    sharp edges, to judge a shape's lines. Call it after `export` (it may be called again
    for more views)."""
    scene = bpy.context.scene
    if smooth:
        shade_smooth(smooth)
    for name in ADD_ONS:
        if name in bpy.data.objects:
            bpy.data.objects[name].hide_render = not add_ons
    for name in SPORT:
        if name in bpy.data.objects:
            bpy.data.objects[name].hide_render = True
    for name in WIDE + ["Fender.L", "Fender.R"]:
        if name in bpy.data.objects and "WideFender.R" in bpy.data.objects:
            bpy.data.objects[name].hide_render = (name in WIDE) != wide
    scene.render.engine = "CYCLES"
    scene.cycles.samples = samples
    scene.cycles.device = "CPU"
    scene.render.resolution_x, scene.render.resolution_y = size
    scene.render.film_transparent = False
    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs["Color"].default_value = (0.6, 0.65, 0.7, 1)
    world.node_tree.nodes["Background"].inputs["Strength"].default_value = 0.8
    scene.world = world
    sun = bpy.data.objects.new("_sun", bpy.data.lights.new("_sun", "SUN"))
    sun.data.energy = 3.0
    sun.rotation_euler = (math.radians(40), math.radians(15), math.radians(30))
    scene.collection.objects.link(sun)
    bpy.ops.mesh.primitive_plane_add(size=40)
    ground = bpy.context.object
    ground.name = "_ground"
    mat = bpy.data.materials.new("_ground")
    mat.use_nodes = True
    mat.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.3, 0.3, 0.3, 1)
    ground.data.materials.append(mat)
    camera = bpy.data.objects.new("_camera", bpy.data.cameras.new("_camera"))
    camera.data.type = "ORTHO"
    camera.data.ortho_scale = scale
    scene.collection.objects.link(camera)
    scene.camera = camera
    target = Vector(target)
    os.makedirs(folder, exist_ok=True)
    all_views = {**VIEWS, **EXTRA_VIEWS}
    names = views or list(VIEWS)
    for name in names:
        direction = Vector(all_views[name]).normalized()
        ground.hide_render = direction.z < 0
        camera.location = target + direction * 12.0
        if abs(direction.z) > 0.99:  # straight down or up: the car lengthwise, nose right
            camera.rotation_euler = (0, 0, math.pi / 2) if direction.z > 0 else (math.pi, 0, math.pi / 2)
        else:
            camera.rotation_euler = (-direction).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = os.path.join(folder, f"{name}.png")
        bpy.ops.render.render(write_still=True)
    print(f"rendered {len(names)} views into {folder}")


def args():
    """The script's own arguments (after Blender's "--"): --out FILE, --render DIR,
    --add-ons (render the add-on parts too), --wide (render the widebody pieces), --views
    a,b (which views, see `render`), --smooth (render smooth shaded, `SMOOTH_ANGLE`),
    --grid K (a sheet's mesh K times as coarse: 0.35 shows the sheet's own shape, where a
    script passes it on)."""
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    out = {"out": None, "render": None, "add-ons": False, "wide": False, "views": None, "smooth": None, "grid": 1.0}
    while argv:
        key = argv.pop(0).lstrip("-")
        out[key] = True if key in ("add-ons", "wide") else SMOOTH_ANGLE if key == "smooth" else argv.pop(0)
    if out["views"]:
        out["views"] = out["views"].split(",")
    out["grid"] = float(out["grid"])
    return out
