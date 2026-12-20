"""The quick travel rocket (`src/travel/`): a white space rocket with red fins, one shell for
every car, built round a reference box (`travel::shell::REFERENCE`, the same numbers
here) and stretched by the game to each car's box. Not a catalogue car: its pieces are
drawn and moved one by one (`travel::show`).

    tools/models/build.sh rocket [--render DIR [--views ...]]

Pieces (`body::model::Part::Rocket`):
- `Shell`: the floor under the car, the tail cone, the nozzle and the retro rockets'
  nozzles under the floor (what never opens).
- `Petal.R`, `Petal.L`: the lower sides, hinged on the floor's edges; `Petal.TR`,
  `Petal.TL`: the top quarters, hinged on the lower petals' top edges. Each is a slice of
  the body and the nose cone round the axis, with a red fin at the tail.
- `Chute`: the parachute, its lines meeting at its origin (the game hangs it over the
  rocket, `shell::RISERS` over the box's middle).

Coordinates are Blender's (X right, Y forward, Z up, metres), the origin the box's
middle. The cross-section is a circle about `AXIS` of `RADIUS` cut flat by the floor.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# `travel::shell`'s numbers (the game's frame turned: its +z behind is -Y here).
HALF = (0.9, 2.2, 0.72)  # the reference box: across, along, up
TAIL = -3.25  # the nozzle's end
NOSE = 4.2  # the nose's tip
AXIS = 0.05
RADIUS = 1.25
FLOOR = -HALF[2]
LOWER_HINGE = math.asin((FLOOR - AXIS) / RADIUS)
UPPER_HINGE = math.radians(26.0)

# Along the body: the tail cone's foot, the body from there to the nose's foot.
BODY = (-2.45, 2.35)
THROAT = -2.75  # where the tail cone meets the nozzle
NOZZLE = (0.42, 0.62)  # the nozzle's throat and mouth radius
# A red band round the body near the nose, and the tip red.
BAND = (1.75, 1.95)
TIP_RED = 3.75
# The fins: their root along the body, their tip's (behind), how far out.
FIN_ROOT = (-2.45, -1.15)
FIN_TIP = (-2.95, -2.35)
FIN_SPAN = 0.85
FIN_HALF = 0.03
# The parachute: its skirt's radius and height over the lines' meeting point, its crown's
# height, the gores, the lines' half thickness.
CHUTE_RADIUS = 3.4
CHUTE_SKIRT = 5.0
CHUTE_CROWN = 6.7
GORES = 12
LINE = 0.012

PIECES = ["Shell", "Petal.L", "Petal.R", "Petal.TL", "Petal.TR", "Chute"]


def radius(y):
    """The body's radius at `y`: the cylinder, the nose an ellipse to its tip."""
    if y <= BODY[1]:
        return RADIUS
    t = min(1.0, (y - BODY[1]) / (NOSE - BODY[1]))
    return RADIUS * math.sqrt(max(0.0, 1.0 - t * t))


def point(y, angle, r=None):
    """The body's surface at `y`, `angle` round the axis (from +X, counter-clockwise seen
    from behind), cut flat by the floor."""
    r = radius(y) if r is None else r
    return (r * math.cos(angle), y, max(FLOOR, AXIS + r * math.sin(angle)))


def stations():
    """Where the rings go along the body and nose (Y)."""
    ys = [BODY[0], -1.15, 0.0, 1.0, BAND[0], BAND[1], BODY[1]]
    ys += [BODY[1] + (NOSE - BODY[1]) * k / 10 for k in range(1, 10)]
    ys.append(TIP_RED)
    return sorted(set(round(y, 4) for y in ys))


def arc(a0, a1, steps):
    return [a0 + (a1 - a0) * k / steps for k in range(steps + 1)]


def tone_at(y0, y1):
    if y0 >= BAND[0] - 1e-6 and y1 <= BAND[1] + 1e-6:
        return "TailLamp"
    if y0 >= TIP_RED - 1e-6:
        return "TailLamp"
    return "Paint"


def surface(mesh, angles):
    """The body's and nose's skin over `angles`, its inside in `Inside` (a red band's
    inside red too)."""
    ys = stations()
    for y0, y1 in zip(ys, ys[1:]):
        tone = tone_at(y0, y1)
        inside = "Inside" if tone == "Paint" else tone
        for a0, a1 in zip(angles, angles[1:]):
            quad = [point(y0, a1), point(y0, a0), point(y1, a0), point(y1, a1)]
            # (At the tip the ring is a point: a triangle.)
            if radius(y1) < 1e-6:
                quad = quad[:3]
            mesh.face(quad, tone, inside)
    # The tip closed: a small fan to the tip's point.
    tip = (0.0, NOSE, AXIS)
    for a0, a1 in zip(angles, angles[1:]):
        mesh.face([point(ys[-1], a1), point(ys[-1], a0), tip], "TailLamp", "TailLamp")


def fin(mesh, angle):
    """A red fin standing out from the body at `angle`, swept back past the tail."""
    out = Vector((math.cos(angle), 0.0, math.sin(angle)))
    side = Vector((-math.sin(angle), 0.0, math.cos(angle))) * FIN_HALF
    centre = Vector((0.0, 0.0, AXIS))
    corners = []
    for y, r in [(FIN_ROOT[0], RADIUS - 0.05), (FIN_ROOT[1], RADIUS - 0.05), (FIN_TIP[1], RADIUS + FIN_SPAN), (FIN_TIP[0], RADIUS + FIN_SPAN)]:
        p = centre + out * r + Vector((0.0, y, 0.0))
        corners.append((p + side, p - side))
    hull(mesh, [c for pair in corners for c in pair], "TailLamp")


def hull(mesh, corners, tone):
    """The convex hull of `corners` (Blender's frame) as faces in `tone`."""
    car.Hulls(lambda x, y, z: (x, y, z)).part(mesh, [tuple(c) for c in corners], tone)


def petal(name, a0, a1, fins):
    mesh = car.Mesh()
    surface(mesh, arc(a0, a1, 6))
    for angle in fins:
        fin(mesh, angle)
    mesh.object(name)


def shell():
    """The floor, the tail cone and the nozzle, the retro rockets' nozzles."""
    mesh = car.Mesh()
    # The floor and the body's bottom (under the nose, the arc between the petals).
    surface(mesh, arc(math.pi - LOWER_HINGE, 2 * math.pi + LOWER_HINGE, 6))
    # The tail cone: the whole section at the body's foot in to the nozzle's throat.
    ring = arc(0.0, 2 * math.pi, 24)
    for a0, a1 in zip(ring, ring[1:]):
        foot = [point(BODY[0], a1), point(BODY[0], a0)]
        throat = [point(THROAT, a0, NOZZLE[0]), point(THROAT, a1, NOZZLE[0])]
        mesh.face((foot + throat)[::-1], "Paint", "Inside")
        mouth = [point(TAIL, a0, NOZZLE[1]), point(TAIL, a1, NOZZLE[1])]
        # The bell: metal outside, dark inside.
        mesh.face([throat[1], throat[0], mouth[0], mouth[1]][::-1], "Metal", "Dark")
    # The retro rockets: dark discs under the floor near its corners.
    for x in (-0.55, 0.55):
        for y in (-1.6, 1.6):
            disc = [(x + 0.16 * math.cos(a), y + 0.16 * math.sin(a), FLOOR - 0.004) for a in arc(0.0, 2 * math.pi, 12)[:-1]]
            mesh.face(disc, "Dark")
    mesh.object("Shell")


def chute():
    """The parachute: gores of white and red from the skirt to the crown's vent, its
    lines from the skirt to the origin."""
    mesh = car.Mesh()
    rings = 5
    for g in range(GORES):
        a0, a1 = 2 * math.pi * g / GORES, 2 * math.pi * (g + 1) / GORES
        tone = "Paint" if g % 2 == 0 else "TailLamp"
        inside = "Inside" if g % 2 == 0 else "TailLamp"
        for k in range(rings):
            # From the skirt up to the vent: a quarter ellipse.
            def at(k, a):
                t = (k / rings) * 0.92
                r = CHUTE_RADIUS * math.cos(t * math.pi / 2)
                z = CHUTE_SKIRT + (CHUTE_CROWN - CHUTE_SKIRT) * math.sin(t * math.pi / 2)
                return (r * math.cos(a), r * math.sin(a), z)

            mesh.face([at(k, a0), at(k, a1), at(k + 1, a1), at(k + 1, a0)], tone, inside)
        # A line from the skirt's seam to the meeting point.
        seam = Vector((CHUTE_RADIUS * math.cos(a0), CHUTE_RADIUS * math.sin(a0), CHUTE_SKIRT))
        across = Vector((-math.sin(a0), math.cos(a0), 0.0)) * LINE
        up = Vector((0.0, 0.0, 1.0)) * LINE
        ends = [seam, Vector((0.0, 0.0, 0.0))]
        hull(mesh, [e + s * across + u * up for e in ends for s in (-1, 1) for u in (-1, 1)], "Trim")
    mesh.object("Chute")


def build():
    car.reset()
    shell()
    petal("Petal.R", LOWER_HINGE, UPPER_HINGE, [0.0])
    petal("Petal.TR", UPPER_HINGE, math.pi / 2, [math.radians(58)])
    petal("Petal.TL", math.pi / 2, math.pi - UPPER_HINGE, [math.radians(122)])
    petal("Petal.L", math.pi - UPPER_HINGE, math.pi - LOWER_HINGE, [math.pi])
    chute()


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"], smooth=35, pieces=PIECES)
    if args["render"]:
        # The parachute over the rocket, as the game hangs it.
        bpy = car.bpy
        bpy.data.objects["Chute"].location = (0.0, 0.0, 1.4)
        car.render(args["render"], views=args["views"], scale=12.0, target=(0.0, 0.0, 2.0), smooth=35)
