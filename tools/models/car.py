"""Shared pieces of the car model scripts: materials (the game's tones), naming, building
meshes, writing the game's model file and rendering views for review.

Frame: Blender metres, X to the car's right, Y forward, Z up, the origin on the ground
midway between the axles (the game's design frame turned: game (x, y, z) = (X, Z, -Y)).
Objects named after a body piece are written to the file; others (names starting with
"_", e.g. the preview wheels) only show in renders.
"""

import bisect
import math
import os
import sys

import bmesh
import bpy
from mathutils import Vector, geometry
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
}
TONE_INDEX = {name: i for i, name in enumerate(TONES)}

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
        if name in ("Lamp", "TailLamp"):
            bsdf.inputs["Emission Color"].default_value = (*color, 1.0)
            bsdf.inputs["Emission Strength"].default_value = 0.3 if name == "Lamp" else 1.0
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

    def face(self, points, tone, inside=None):
        """A face through `points` (counter-clockwise seen from outside), with its inside
        in `inside`'s tone if given."""
        base = len(self.verts)
        self.verts.extend(Vector(p) for p in points)
        self.faces.append(list(range(base, base + len(points))))
        self.tones.append(tone)
        self.insides.append(inside)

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
        out.tones, out.insides = list(self.tones), list(self.insides)
        for face, tone, inside in zip(self.faces, self.tones, self.insides):
            out.face([(-self.verts[i].x, self.verts[i].y, self.verts[i].z) for i in reversed(face)], tone, inside)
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
        bm = bmesh.new()
        bm.from_mesh(mesh)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
        if flat > 0:
            bmesh.ops.dissolve_limit(
                bm, angle_limit=flat, use_dissolve_boundaries=False,
                verts=list(bm.verts), edges=list(bm.edges), delimit={"MATERIAL"},
            )
        # Triangles before the insides: a bent quad and its turned copy would be split
        # along different diagonals and cross.
        bmesh.ops.triangulate(bm, faces=list(bm.faces), quad_method="BEAUTY", ngon_method="BEAUTY")
        verts, faces, slots = [], [], []
        for f in bm.faces:
            tone, inside = pairs[f.material_index]
            loop = [tuple(v.co) for v in f.verts]
            # The inside 1.5 mm in, so the two never share a place (a ray tracer can't
            # tell which it hit).
            back = [tuple(v.co - f.normal * 0.0015) for v in reversed(f.verts)]
            for points, t in [(loop, tone), (back, inside)]:
                if t:
                    faces.append(list(range(len(verts), len(verts) + len(points))))
                    verts.extend(points)
                    slots.append(TONE_INDEX[t])
        bm.free()
        bpy.data.meshes.remove(mesh)
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(verts, [], faces)
        for tone in TONES:
            mesh.materials.append(material(tone))
        for polygon, k in zip(mesh.polygons, slots):
            polygon.material_index = k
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
        meshes = {}
        for name, half in self.halves.items():
            mirror = half.mirrored()
            if name.endswith(".R"):
                right, left = Mesh(), Mesh()
                n = len(half.faces)
                for k, (face, tone, inside) in enumerate(zip(mirror.faces, mirror.tones, mirror.insides)):
                    target = right if k < n else left
                    target.face([mirror.verts[i] for i in face], tone, inside)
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


def loft(pieces, rings, xs, classify):
    """The body's faces: the quads between neighbouring `rings` (Blender points, at stations
    `xs`), each band k (ring points k, k + 1) going to the piece `classify(k, xm)` says
    (piece, outside tone, inside tone; xm the station between)."""
    for i in range(len(xs) - 1):
        xm = (xs[i] + xs[i + 1]) / 2
        a, b = rings[i], rings[i + 1]
        for k in range(len(a) - 1):
            quad = [a[k], a[k + 1], b[k + 1], b[k]]
            if normal(quad).length < 1e-9:
                continue
            name, tone, inside = classify(k, xm)
            pieces.mesh(name).both(quad, tone, inside)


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


def export(path, smooth=0):
    """Writes every piece object (modifiers applied) to the game's model file: text,
    "carmodel 1", with `smooth` (whole degrees, a car made for it: `SMOOTH_ANGLE`) a line
    "smooth <degrees>" (the game shades it smooth as `shade_smooth` does; without, flat),
    then per piece "piece <name>", its vertices "v x y z" (the game's design frame,
    millimetres) and triangles "t a b c tone" (vertex numbers within the piece, the tone's
    place in `TONES`)."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    pieces = []
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH" or obj.name.startswith("_"):
            continue
        if obj.name not in PIECES:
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
    pieces.sort(key=lambda piece: PIECES.index(piece[0]))
    lines = [HEADER] + ([f"smooth {round(smooth)}"] if smooth else [])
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
    a,b (which views, see `render`), --smooth (render smooth shaded, `SMOOTH_ANGLE`)."""
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    out = {"out": None, "render": None, "add-ons": False, "wide": False, "views": None, "smooth": None}
    while argv:
        key = argv.pop(0).lstrip("-")
        out[key] = True if key in ("add-ons", "wide") else SMOOTH_ANGLE if key == "smooth" else argv.pop(0)
    if out["views"]:
        out["views"] = out["views"].split(",")
    return out
