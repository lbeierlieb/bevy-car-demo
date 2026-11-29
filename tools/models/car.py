"""Shared pieces of the car model scripts: materials (the game's tones), naming, building
meshes, writing the game's model file and rendering views for review.

Frame: Blender metres, X to the car's right, Y forward, Z up, the origin on the ground
midway between the axles (the game's design frame turned: game (x, y, z) = (X, Z, -Y)).
Objects named after a body piece are written to the file; others (names starting with
"_", e.g. the preview wheels) only show in renders.
"""

import math
import os
import sys

import bmesh
import bpy
from mathutils import Vector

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
            bsdf.inputs["Emission Strength"].default_value = 0.3


def material(name):
    return bpy.data.materials[name]


class Mesh:
    """Collects faces (vertex lists, each with a tone) for one object."""

    def __init__(self):
        self.verts = []
        self.faces = []
        self.tones = []

    def face(self, points, tone):
        """A face through `points` (counter-clockwise seen from outside)."""
        base = len(self.verts)
        self.verts.extend(Vector(p) for p in points)
        self.faces.append(list(range(base, base + len(points))))
        self.tones.append(tone)

    def both(self, points, outside, inside):
        """A face and its inside (the same face turned), in their tones."""
        self.face(points, outside)
        self.face(list(reversed(points)), inside)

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
        out.verts, out.faces, out.tones = list(self.verts), list(self.faces), list(self.tones)
        for face, tone in zip(self.faces, self.tones):
            out.face([(-self.verts[i].x, self.verts[i].y, self.verts[i].z) for i in reversed(face)], tone)
        return out

    def object(self, name):
        """A Blender object of these faces, with doubled vertices merged."""
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata([tuple(v) for v in self.verts], [], self.faces)
        for tone in TONES:
            mesh.materials.append(material(tone))
        for polygon, tone in zip(mesh.polygons, self.tones):
            polygon.material_index = TONE_INDEX[tone]
        bm = bmesh.new()
        bm.from_mesh(mesh)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
        bm.to_mesh(mesh)
        bm.free()
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        return obj


def export(path):
    """Writes every piece object (modifiers applied) to the game's model file: text,
    "carmodel 1", then per piece "piece <name>", its vertices "v x y z" (the game's
    design frame, millimetres) and triangles "t a b c tone" (vertex numbers within the
    piece, the tone's place in `TONES`)."""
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
    lines = [HEADER]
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


VIEWS = {
    # name: camera direction from the car (X right, Y forward, Z up)
    "front34": (0.75, 1.0, 0.35),
    "rear34": (-0.75, -1.0, 0.35),
    "side": (1.0, 0.0, 0.05),
    "front": (0.0, 1.0, 0.08),
    "rear": (0.0, -1.0, 0.08),
    "top": (0.0, 0.001, 1.0),
}


# The body parts a stock car hasn't got (hidden in renders unless asked for).
ADD_ONS = ["FrontLip", "SideSkirt.L", "SideSkirt.R", "RearSpoiler", "RearWing", "Diffuser"]


def render(folder, size=(960, 540), samples=24, add_ons=False):
    """Renders the model from each of `VIEWS` into `folder` (Cycles, on the CPU), the
    stock pieces only unless `add_ons`."""
    scene = bpy.context.scene
    for name in ADD_ONS:
        if name in bpy.data.objects:
            bpy.data.objects[name].hide_render = not add_ons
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
    camera.data.ortho_scale = 5.2
    scene.collection.objects.link(camera)
    scene.camera = camera
    target = Vector((0.0, 0.0, 0.65))
    os.makedirs(folder, exist_ok=True)
    for name, direction in VIEWS.items():
        direction = Vector(direction).normalized()
        camera.location = target + direction * 12.0
        camera.rotation_euler = (-direction).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = os.path.join(folder, f"{name}.png")
        bpy.ops.render.render(write_still=True)
    print(f"rendered {len(VIEWS)} views into {folder}")


def args():
    """The script's own arguments (after Blender's "--"): --out FILE, --render DIR,
    --add-ons (render the add-on parts too)."""
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    out = {"out": None, "render": None, "add-ons": False}
    while argv:
        key = argv.pop(0).lstrip("-")
        out[key] = True if key == "add-ons" else argv.pop(0)
    return out
