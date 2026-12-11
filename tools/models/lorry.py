"""The lorry: a made-up, unbranded articulated lorry of the kind on German motorways (a
cab-over tractor unit with a box semi-trailer, 16.5 m long, 2.55 m wide, 4 m high), in
one neutral paint (the rig's) with dark running gear. Traffic's only (`traffic::lorry`):
not a catalogue car, drawn whole as the `Shell` (no body parts, no insides), its wheels
drawn by the game (`Rig::axles`, the numbers below).

    tools/models/build.sh lorry [--render DIR [--views ...]]

Every part is the convex hull of its corners (`part`), lamps and windows thin slabs a
few mm proud of what they're on. Coordinates while building: s back from the front
bumper, a across to the right, z up; `P` turns them into Blender's (the origin on the
ground at the middle of its length: the game drives it as one rigid body, its front
axle the steered one and its rear one as far behind the middle, `traffic/lorry.rs`).
"""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bmesh  # noqa: E402
import bpy  # noqa: E402
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# The rig (`traffic/lorry.rs` has the same): the steered axle and the trailer's axles
# (s), the tractor's driven axle, the wheels' radius and track.
STEERED = 1.4
DRIVEN = 5.1
TRAILER = (10.9, 12.2, 13.5)
LENGTH = 16.5
ORIGIN = LENGTH / 2
RADIUS = 0.52
TRACKS = {STEERED: 2.05, DRIVEN: 1.84, **{s: 2.04 for s in TRAILER}}
WIDTHS = {STEERED: 0.315, DRIVEN: 0.3, **{s: 0.385 for s in TRAILER}}
TWIN = {DRIVEN}

# The cab, the trailer's box.
CAB = (0.1, 2.3)
CAB_HALF = 1.24
CAB_FLOOR = 1.05
ROOF = 3.5
BOX = (2.9, LENGTH)
BOX_HALF = 1.275
BOX_FLOOR = 1.35
BOX_TOP = 4.0


def P(s, a, z):
    """Building coordinates to Blender's."""
    return (a, ORIGIN - s, z)


def part(mesh, corners, tone):
    """The convex hull of `corners` (s, a, z) as faces in `tone`, pointing out."""
    bm = bmesh.new()
    for c in corners:
        bm.verts.new(P(*c))
    bmesh.ops.convex_hull(bm, input=list(bm.verts))
    # (What the hull left inside isn't part of it.)
    loose = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=loose, context="VERTS")
    bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
    for f in bm.faces:
        mesh.face([tuple(v.co) for v in f.verts], tone)
    bm.free()


def block(mesh, s, a, z, tone):
    """A box from s[0] to s[1], a[0] to a[1], z[0] to z[1]."""
    part(mesh, [(x, y, w) for x in s for y in a for w in z], tone)


def both(mesh, s, a, z, tone):
    """A box on each side: `a` the right one's (both positive)."""
    block(mesh, s, a, z, tone)
    block(mesh, s, (-a[1], -a[0]), z, tone)


def front_s(z):
    """The cab's front face (raked back towards the roof): its s at height z."""
    return CAB[0] + (z - CAB_FLOOR) * 0.25 / (3.3 - CAB_FLOOR)


def on_front(mesh, a, z, tone, proud=0.006, thick=0.01):
    """A slab on the cab's front face, across `a`, from z[0] to z[1]."""
    corners = []
    for w in z:
        for x in a:
            for d in (proud, proud + thick):
                corners.append((front_s(w) - d, x, w))
    part(mesh, corners, tone)


def cab(mesh):
    a0, a1 = CAB_HALF, CAB_HALF - 0.06
    corners = []
    for a in (-1, 1):
        corners += [
            (CAB[0], a * a0, CAB_FLOOR),
            (front_s(3.3), a * a0, 3.3),
            (CAB[0] + 0.4, a * a1, ROOF),
            (CAB[1], a * a1, ROOF),
            (CAB[1], a * a0, 3.3),
            (CAB[1], a * a0, CAB_FLOOR),
        ]
    part(mesh, corners, "Paint")
    # The air deflector on the roof, up to the box's height.
    part(mesh, [
        (CAB[0] + 0.9, -1.0, ROOF - 0.01), (CAB[0] + 0.9, 1.0, ROOF - 0.01),
        (CAB[1] - 0.05, -1.18, BOX_TOP - 0.05), (CAB[1] - 0.05, 1.18, BOX_TOP - 0.05),
        (CAB[1], -1.18, ROOF - 0.01), (CAB[1], 1.18, ROOF - 0.01),
        (CAB[1], -1.18, BOX_TOP - 0.05), (CAB[1], 1.18, BOX_TOP - 0.05),
    ], "Paint")
    # The windscreen, the grille under it with its slats, a dark band between.
    on_front(mesh, (-1.12, 1.12), (2.3, 3.18), "Glass")
    on_front(mesh, (-0.86, 0.86), (1.28, 2.05), "Dark")
    for z in (1.45, 1.65, 1.85):
        on_front(mesh, (-0.8, 0.8), (z, z + 0.05), "Metal", proud=0.017, thick=0.006)
    on_front(mesh, (-1.2, 1.2), (2.12, 2.24), "Dark")
    # The side windows and the doors' shut lines behind them.
    for a in (-1, 1):
        x = a * (CAB_HALF + 0.004)
        block(mesh, (CAB[0] + 0.45, 1.55), (x, x + a * 0.01), (2.3, 3.15), "Glass")
        block(mesh, (1.62, 1.66), (x, x + a * 0.008), (1.12, 3.2), "Dark")
    # The bumper with its head lamps; the steps under the doors behind the wheels.
    block(mesh, (0.0, 0.48), (-CAB_HALF, CAB_HALF), (0.42, CAB_FLOOR + 0.02), "Dark")
    for a in (-1, 1):
        block(mesh, (-0.012, -0.002), sorted((a * 0.72, a * 1.16)), (0.72, 0.9), "Lamp")
    both(mesh, (1.98, 2.3), (0.95, CAB_HALF - 0.02), (0.45, CAB_FLOOR), "Dark")
    # The mirrors: an arm out and a head.
    both(mesh, (0.42, 0.5), (CAB_HALF - 0.02, 1.42), (2.88, 2.94), "Dark")
    both(mesh, (0.38, 0.5), (1.36, 1.46), (2.25, 2.95), "Dark")
    # The arch over the front wheels.
    both(mesh, (STEERED - 0.56, STEERED + 0.56), (0.8, CAB_HALF - 0.02), (1.06, 1.1), "Dark")


def running_gear(mesh):
    # The tractor's frame and its rear mudguards, the tank and the battery box.
    both(mesh, (0.45, 6.1), (0.36, 0.48), (0.72, 1.05), "Dark")
    both(mesh, (DRIVEN - 0.65, DRIVEN + 0.65), (0.55, 1.24), (1.1, 1.16), "Dark")
    both(mesh, (DRIVEN + 0.62, DRIVEN + 0.66), (0.55, 1.24), (0.4, 1.16), "Dark")
    block(mesh, (2.4, 3.95), (0.55, 1.15), (0.5, 1.02), "Metal")
    block(mesh, (2.5, 3.6), (-1.1, -0.55), (0.55, 1.02), "Dark")
    # The fifth wheel under the trailer's front.
    block(mesh, (4.3, 5.3), (-0.6, 0.6), (1.05, 1.2), "Dark")


def trailer(mesh):
    block(mesh, BOX, (-BOX_HALF, BOX_HALF), (BOX_FLOOR, BOX_TOP), "Paint")
    # A dark rail along the box's foot, corner posts at its ends, the floor under it.
    both(mesh, BOX, (BOX_HALF, BOX_HALF + 0.008), (BOX_FLOOR, BOX_FLOOR + 0.1), "Dark")
    for s in ((BOX[0], BOX[0] + 0.08), (BOX[1] - 0.08, BOX[1])):
        both(mesh, s, (BOX_HALF, BOX_HALF + 0.006), (BOX_FLOOR, BOX_TOP), "Metal")
    block(mesh, (BOX[0] + 0.05, BOX[1] - 0.05), (-1.2, 1.2), (1.2, BOX_FLOOR), "Dark")
    # The landing legs, the side guards between the tractor and the trailer's wheels.
    both(mesh, (5.85, 6.0), (0.8, 0.95), (0.35, 1.2), "Dark")
    both(mesh, (6.2, 10.15), (1.17, 1.23), (0.55, 0.68), "Metal")
    both(mesh, (6.2, 10.15), (1.17, 1.23), (0.95, 1.05), "Metal")
    for s in (6.3, 8.2, 10.0):
        both(mesh, (s, s + 0.06), (1.12, 1.17), (0.55, 1.2), "Dark")
    # The mudguards over the trailer's axles.
    both(mesh, (TRAILER[0] - 0.65, TRAILER[2] + 0.65), (0.78, 1.25), (1.1, 1.2), "Dark")
    # The rear: the doors' seam and locking bars, the lamp bar with the tail lamps, the
    # underrun bar on its posts.
    end = BOX[1]
    block(mesh, (end, end + 0.006), (-0.012, 0.012), (BOX_FLOOR + 0.05, BOX_TOP - 0.05), "Dark")
    for a in (-0.95, -0.35, 0.35, 0.95):
        block(mesh, (end, end + 0.03), (a - 0.02, a + 0.02), (BOX_FLOOR + 0.1, BOX_TOP - 0.1), "Metal")
    block(mesh, (end - 0.25, end), (-BOX_HALF + 0.02, BOX_HALF - 0.02), (0.95, 1.2), "Dark")
    for a in (-1, 1):
        block(mesh, (end, end + 0.012), sorted((a * 0.7, a * 1.2)), (1.0, 1.15), "TailLamp")
    block(mesh, (end - 0.2, end - 0.05), (-1.15, 1.15), (0.42, 0.56), "Dark")
    both(mesh, (end - 0.35, end - 0.2), (0.55, 0.65), (0.5, 0.95), "Dark")


def preview_wheels():
    """The wheels for the renders (not written; the game draws its own)."""
    for s in (STEERED, DRIVEN, *TRAILER):
        tires = (-0.17, 0.17) if s in TWIN else (0.0,)
        for side in (1, -1):
            for off in tires:
                a = side * (TRACKS[s] / 2 + off)
                bpy.ops.mesh.primitive_cylinder_add(
                    vertices=24, radius=RADIUS, depth=WIDTHS[s] - 0.02,
                    location=P(s, a, RADIUS), rotation=(0, 1.5708, 0),
                )
                wheel = bpy.context.object
                wheel.name = f"_wheel{s}{side}{off}"
                wheel.data.materials.append(car.material("Dark"))


def build():
    car.reset()
    mesh = car.Mesh()
    cab(mesh)
    running_gear(mesh)
    trailer(mesh)
    mesh.object("Shell")
    preview_wheels()


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        mid = Vector(P(LENGTH / 2, 0.0, 2.0))
        car.render(args["render"], views=args["views"], scale=19.0, target=tuple(mid))
