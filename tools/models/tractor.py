"""The tractor: a made-up, unbranded farm tractor of about 130 hp (a long bonnet, a glass
cab between big rear wheels, small steered front wheels), in one paint (the rig's) with
dark running gear and a grey cab frame. Traffic's only (`traffic::tractor`): not a
catalogue car, drawn whole as the `Shell` (no body parts, no insides), its wheels drawn
by the game (`Rig::axles`, the numbers below).

    tools/models/build.sh tractor [--render DIR [--views ...]]

`tractor_cultivator.py` builds the same tractor carrying a cultivator (the field
tractors'). Every part is the convex hull of its corners (`car.Hulls`). Coordinates while
building: s back from the front weights, a across to the right, z up; `P` turns them
into Blender's (the origin on the ground midway between the axles, as a car's).
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# The rig (`traffic/tractor.rs` has the same): the axles (s), the wheels' radius, width
# and track.
FRONT = 1.25
REAR = 3.85
ORIGIN = (FRONT + REAR) / 2
FRONT_RADIUS, FRONT_WIDTH = 0.62, 0.42
REAR_RADIUS, REAR_WIDTH = 0.85, 0.58
TRACK = 1.85
# The tractor's back (the linkage's end), and the cultivator's.
BACK = 4.6
IMPLEMENT = (4.75, 6.6)

# The bonnet, the cab.
BONNET = (0.18, 2.55)
BONNET_HALF = 0.46
BONNET_TOP = 1.72
CAB = (2.5, 4.25)
CAB_LOW_HALF = 0.6
CAB_HALF = 0.95
CAB_SILL = 1.78
ROOF = 2.9


def P(s, a, z):
    """Building coordinates to Blender's."""
    return (a, ORIGIN - s, z)


HULLS = car.Hulls(P)
part, block, both = HULLS.part, HULLS.block, HULLS.both


def bonnet(mesh):
    # The bonnet, sloping down a little to the grille, with a dark grille and head lamps
    # in its front, louvres along its sides.
    corners = []
    for a in (-1, 1):
        corners += [
            (BONNET[0], a * (BONNET_HALF - 0.04), 0.85),
            (BONNET[0], a * (BONNET_HALF - 0.08), BONNET_TOP - 0.12),
            (BONNET[0] + 0.25, a * (BONNET_HALF - 0.02), BONNET_TOP - 0.03),
            (BONNET[1], a * BONNET_HALF, BONNET_TOP),
            (BONNET[1], a * BONNET_HALF, 0.85),
        ]
    part(mesh, corners, "Paint")
    block(mesh, (BONNET[0] - 0.012, BONNET[0] + 0.02), (-0.34, 0.34), (0.95, 1.5), "Dark")
    for a, tone in (((0.12, 0.24), "HeadLamp"), ((0.24, 0.3), "Indicator")):
        both(mesh, (BONNET[0] - 0.02, BONNET[0] + 0.02), a, (1.52, 1.6), tone)
    for k in range(5):
        s = 0.7 + 0.25 * k
        both(mesh, (s, s + 0.12), (BONNET_HALF, BONNET_HALF + 0.006), (1.2, 1.5), "Dark")
    # The frame under it with the front weights, the front axle's beam.
    block(mesh, (0.15, 3.0), (-0.36, 0.36), (0.45, 0.86), "Dark")
    block(mesh, (0.0, 0.3), (-0.42, 0.42), (0.5, 0.95), "Dark")
    for k in range(4):
        z = 0.58 + 0.09 * k
        block(mesh, (-0.012, 0.0), (-0.4, 0.4), (z, z + 0.04), "Metal")
    block(mesh, (FRONT - 0.1, FRONT + 0.1), (-0.8, 0.8), (FRONT_RADIUS - 0.08, FRONT_RADIUS + 0.08),
          "Dark")
    # The front mudguards over the wheels on their arms.
    for a in (-1, 1):
        x = a * TRACK / 2
        corners = []
        for t in range(5):
            angle = math.radians(35 + 27.5 * t)
            r = FRONT_RADIUS + 0.1
            s = FRONT + r * math.cos(angle)
            z = FRONT_RADIUS + r * math.sin(angle)
            for w in (-0.25, 0.25):
                for d in (0.0, 0.015):
                    corners.append((s, x + w, z + d))
        for k in range(4):
            part(mesh, corners[4 * k : 4 * k + 8], "Paint")
        block(mesh, (FRONT - 0.04, FRONT + 0.04), sorted((a * 0.4, a * (TRACK / 2 - 0.22))),
              (FRONT_RADIUS + 0.45, FRONT_RADIUS + 0.5), "Dark")
    # The exhaust up beside the cab's front pillar, and the air intake on the other side.
    block(mesh, (2.3, 2.4), (0.5, 0.6), (BONNET_TOP, ROOF + 0.25), "Metal")
    block(mesh, (2.3, 2.42), (-0.6, -0.48), (BONNET_TOP, 2.6), "Dark")


def cab(mesh):
    # Its foot between the rear wheels, its glasshouse over them, the roof.
    block(mesh, (CAB[0], CAB[1]), (-CAB_LOW_HALF, CAB_LOW_HALF), (0.95, CAB_SILL), "Dark")
    corners = []
    for a in (-1, 1):
        corners += [
            (CAB[0] + 0.05, a * (CAB_HALF - 0.08), CAB_SILL),
            (CAB[0], a * CAB_HALF, ROOF - 0.08),
            (CAB[1], a * CAB_HALF, ROOF - 0.08),
            (CAB[1] - 0.05, a * (CAB_HALF - 0.04), CAB_SILL),
        ]
    part(mesh, corners, "Glass")
    # The pillars, a little proud of the glass, and the door's frame.
    for s in (CAB[0], CAB[1] - 0.08):
        for a in (-1, 1):
            block(mesh, (s - 0.01, s + 0.09), sorted((a * (CAB_HALF - 0.1), a * (CAB_HALF + 0.012))),
                  (CAB_SILL, ROOF - 0.05), "Metal")
    both(mesh, (3.3, 3.36), (CAB_HALF - 0.02, CAB_HALF + 0.008), (CAB_SILL, ROOF - 0.08), "Metal")
    both(mesh, (CAB[0], CAB[1]), (CAB_HALF - 0.1, CAB_HALF + 0.01), (CAB_SILL - 0.06, CAB_SILL + 0.02),
         "Metal")
    block(mesh, (CAB[0] - 0.08, CAB[1] + 0.08), (-CAB_HALF - 0.06, CAB_HALF + 0.06), (ROOF - 0.1, ROOF),
          "Paint")
    # The roof's work lamps (unlit), a beacon on it, the mirrors on their arms.
    for a in (-1, 1):
        block(mesh, (CAB[0] - 0.1, CAB[0] - 0.04), sorted((a * 0.35, a * 0.6)), (ROOF - 0.08, ROOF - 0.02),
              "Metal")
    block(mesh, (3.9, 4.1), (-0.55, -0.35), (ROOF, ROOF + 0.12), "Metal")
    both(mesh, (CAB[0] + 0.05, CAB[0] + 0.1), (CAB_HALF, CAB_HALF + 0.28), (2.55, 2.6), "Dark")
    both(mesh, (CAB[0] + 0.02, CAB[0] + 0.1), (CAB_HALF + 0.22, CAB_HALF + 0.3), (2.2, 2.6), "Dark")
    # The steps up to the door, ahead of the rear wheel.
    for k in range(3):
        z = 0.45 + 0.42 * k
        both(mesh, (REAR - REAR_RADIUS - 0.4, REAR - REAR_RADIUS - 0.08), (0.6, 0.85), (z, z + 0.05), "Dark")
    both(mesh, (REAR - REAR_RADIUS - 0.45, REAR - REAR_RADIUS - 0.4), (0.6, 0.85), (0.45, CAB_SILL), "Dark")


def rear(mesh, tail_lamps):
    # The rear mudguards: a band round the top of each wheel, wider than the tire.
    inner, outer = TRACK / 2 - REAR_WIDTH / 2 - 0.04, TRACK / 2 + REAR_WIDTH / 2 + 0.06
    r = REAR_RADIUS + 0.1
    for k in range(6):
        a0, a1 = math.radians(25 + 22 * k), math.radians(25 + 22 * (k + 1))
        corners = []
        for angle in (a0, a1):
            for d in (0.0, 0.02):
                s = REAR - (r + d) * math.cos(angle)
                z = REAR_RADIUS + (r + d) * math.sin(angle)
                corners += [(s, inner, z), (s, outer, z)]
        part(mesh, corners, "Paint")
        part(mesh, [(s, -a, z) for s, a, z in corners], "Paint")
    # The rear axle's housing, the linkage's arms and the top link.
    block(mesh, (REAR - 0.18, REAR + 0.18), (-inner, inner), (REAR_RADIUS - 0.15, REAR_RADIUS + 0.2), "Dark")
    block(mesh, (REAR, BACK), (-0.3, 0.3), (0.55, 1.05), "Dark")
    both(mesh, (REAR + 0.2, BACK), (0.38, 0.46), (0.45, 0.6), "Dark")
    block(mesh, (REAR + 0.3, BACK), (-0.05, 0.05), (1.1, 1.18), "Dark")
    if tail_lamps:
        # The tail lamps on brackets behind the mudguards.
        both(mesh, (REAR + 0.85, REAR + 0.9), (0.683, 0.95), (1.25, 1.35), "Dark")
        for a, tone in (((0.683, 0.75), "ReverseLamp"), ((0.75, 0.883), "TailBrake"), ((0.883, 0.95), "Indicator")):
            both(mesh, (REAR + 0.9, REAR + 0.912), a, (1.22, 1.38), tone)


def cultivator(mesh):
    """A cultivator on the linkage, raised: a frame 3 m wide, two rows of tines under it,
    a packer roller behind, a lamp board on its back."""
    s0, s1 = IMPLEMENT
    block(mesh, (BACK, s0 + 0.15), (-0.35, 0.35), (0.6, 1.3), "Metal")
    for s in (s0 + 0.1, s0 + 0.75):
        block(mesh, (s, s + 0.12), (-1.5, 1.5), (0.75, 0.88), "Metal")
    both(mesh, (s0 + 0.1, s1 - 0.3), (1.38, 1.5), (0.75, 0.88), "Metal")
    block(mesh, (s0 + 0.1, s1 - 0.3), (-0.06, 0.06), (0.75, 0.9), "Metal")
    for row, s in enumerate((s0 + 0.12, s0 + 0.77)):
        for k in range(6):
            a = -1.25 + 0.5 * k + (0.25 if row else 0.0)
            if abs(a) > 1.4:
                continue
            block(mesh, (s, s + 0.06), (a - 0.03, a + 0.03), (0.3, 0.76), "Dark")
            block(mesh, (s - 0.1, s + 0.06), (a - 0.04, a + 0.04), (0.28, 0.34), "Dark")
    # The packer: a roller on arms.
    both(mesh, (s0 + 0.8, s1 - 0.25), (1.38, 1.45), (0.5, 0.8), "Metal")
    centre, radius = s1 - 0.3, 0.27
    ring = [(centre + radius * math.cos(t * math.pi / 5), 0.5 + radius * math.sin(t * math.pi / 5))
            for t in range(10)]
    part(mesh, [(s, a, z) for s, z in ring for a in (-1.4, 1.4)], "Dark")
    # The lamp board with the tail lamps.
    block(mesh, (s1 - 0.05, s1), (-1.5, 1.5), (0.95, 1.12), "Metal")
    for a, tone in (((0.983, 1.1), "ReverseLamp"), ((1.1, 1.333), "TailBrake"), ((1.333, 1.45), "Indicator")):
        both(mesh, (s1, s1 + 0.012), a, (0.98, 1.09), tone)


def build(implement=False):
    car.reset()
    mesh = car.Mesh()
    bonnet(mesh)
    cab(mesh)
    rear(mesh, tail_lamps=not implement)
    if implement:
        cultivator(mesh)
    mesh.object("Shell")
    wheels = []
    for side in (1, -1):
        wheels.append((FRONT, side * TRACK / 2, FRONT_RADIUS, FRONT_WIDTH))
        wheels.append((REAR, side * TRACK / 2, REAR_RADIUS, REAR_WIDTH))
    car.rig_wheels(P, wheels)


def main(implement=False):
    args = car.args()
    build(implement)
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        length = IMPLEMENT[1] if implement else BACK
        mid = Vector(P(length / 2, 0.0, 1.4))
        car.render(args["render"], views=args["views"], scale=length + 2.5, target=tuple(mid), smooth=args["smooth"])


if __name__ == "__main__":
    main()
