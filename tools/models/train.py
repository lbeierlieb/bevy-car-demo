"""The train: a made-up regional railcar (a single-car diesel multiple unit of the kind on
German branch lines: 25 m long, 2.9 m wide, a cab at each end, low floor between its
bogies), in a made-up livery: the lower body in the paint the server gives
(`rail::show`), a light grey band round the windows, a grey roof, dark skirts and
bogies. No operator, no brand. The railway's only (`src/rail/`): not a catalogue car,
drawn whole as the `Shell`, its bogies and wheels part of it (the game turns none).

    tools/models/build.sh train [--render DIR [--views ...]]

Every part is the convex hull of its corners (`car.Hulls`), windows and lamps thin slabs
a few mm proud of the body. Coordinates while building: s back from the front end, a
across to the right, z up from the rails' top; `P` turns them into Blender's (the origin
on the rails at the middle of its length, as `rail::Train::body` places it). It is the
same both ways round.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# `src/rail/mod.rs` has the same: its length, width, height, the bogies' centres apart.
LENGTH = 25.0
HALF = 1.45
HEIGHT = 4.0
BOGIES = 17.5
ORIGIN = LENGTH / 2
WHEEL = 0.38
GAUGE = 1.5

# The body's heights: the skirt's foot, the waist (paint below, the band above), the
# windows, the eaves, the roof.
FOOT = 0.42
WAIST = 1.15
SILL = 1.3
HEAD = 2.35
EAVES = 3.4
ROOF = 3.72
# The nose: how far its foot and its windscreen's top are set back at each end.
NOSE = 1.6


def P(s, a, z):
    """Building coordinates to Blender's."""
    return (a, ORIGIN - s, z)


HULLS = car.Hulls(P)
part, block, both = HULLS.part, HULLS.block, HULLS.both


def ends(s0, s1):
    """`s0`–`s1` at the front and mirrored at the rear (s measured from either end)."""
    return [(s0, s1), (LENGTH - s1, LENGTH - s0)]


def nose_s(z):
    """How far back from its end the nose's face is at height z: upright below the
    waist, raked back over the windscreen, rounded into the roof."""
    if z <= WAIST:
        return 0.12 * (WAIST - z) / WAIST
    if z <= EAVES:
        return 0.55 * (z - WAIST) / (EAVES - WAIST)
    return 0.55 + 0.5 * (z - EAVES) / (ROOF - EAVES)


def section(s, z_lo, z_hi, half, step=0.08):
    """The corners of a slice of the body at s from z_lo to z_hi, `half` wide."""
    return [(s, a, z) for a in (-half, half) for z in (z_lo, z_hi)]


def body(mesh):
    # Between the noses: the paint below the waist, the band to the eaves, the roof.
    mid = (NOSE, LENGTH - NOSE)
    block(mesh, mid, (-HALF, HALF), (FOOT, WAIST), "Paint")
    block(mesh, mid, (-HALF, HALF), (WAIST, EAVES), "Headliner")
    # The roof: rounded in to its crown.
    part(mesh, [
        (s, a, z) for s in mid
        for (a, z) in ((-HALF, EAVES), (HALF, EAVES), (-HALF + 0.35, ROOF), (HALF - 0.35, ROOF))
    ], "Metal")
    for front in (True, False):
        nose(mesh, front)


def at_end(s, front):
    """s from the front end, or from the rear end when building the rear."""
    return s if front else LENGTH - s


def nose(mesh, front):
    e = lambda s: at_end(s, front)  # noqa: E731
    # The paint up to the waist, with the nose's foot slightly in.
    part(mesh, [
        (e(nose_s(z) + d), a, z) for z in (FOOT, WAIST) for a in (-HALF + 0.08, HALF - 0.08)
        for d in (0.0,)
    ] + [(e(NOSE), a, z) for a in (-HALF, HALF) for z in (FOOT, WAIST)], "Paint")
    # The band and the windscreen's frame up to the eaves, raked.
    part(mesh, [
        (e(nose_s(z)), a, z) for z in (WAIST, EAVES) for a in (-HALF + 0.1, HALF - 0.1)
    ] + [(e(NOSE), a, z) for a in (-HALF, HALF) for z in (WAIST, EAVES)], "Headliner")
    # The roof's end, rounded down.
    part(mesh, [
        (e(nose_s(EAVES)), a, EAVES) for a in (-HALF + 0.1, HALF - 0.1)
    ] + [(e(nose_s(ROOF)), a, ROOF) for a in (-HALF + 0.5, HALF - 0.5)]
      + [(e(NOSE), a, z) for (a, z) in ((-HALF, EAVES), (HALF, EAVES), (-HALF + 0.35, ROOF), (HALF - 0.35, ROOF))],
      "Metal")
    # The windscreen: a slab on the raked face, a dark band round it; the lamps under it.
    screen = []
    for z in (SILL + 0.15, EAVES - 0.2):
        for a in (-HALF + 0.3, HALF - 0.3):
            for d in (-0.006, -0.016):
                screen.append((e(nose_s(z) + d if front else nose_s(z) + d), a, z))
    part(mesh, [(s if front else s, a, z) for (s, a, z) in screen], "Glass")
    for a0, a1 in ((-HALF + 0.22, -HALF + 0.62), (HALF - 0.62, HALF - 0.22)):
        lamp = "Lamp" if front else "TailLamp"
        z0, z1 = 0.75, 0.92
        part(mesh, [(e(nose_s(z) - d), a, z) for z in (z0, z1) for a in (a0, a1) for d in (0.006, 0.016)], lamp)
        # Each end has both: the other lamp beside it.
        other = "TailLamp" if front else "Lamp"
        b0, b1 = (a0 + 0.42, a0 + 0.52) if a0 < 0 else (a1 - 0.52, a1 - 0.42)
        part(mesh, [(e(nose_s(z) - d), a, z) for z in (z0, z1) for a in (b0, b1) for d in (0.006, 0.016)], other)
    # The coupler and the buffer beam under the nose.
    block(mesh, sorted((e(0.0), e(0.35))), (-HALF + 0.1, HALF - 0.1), (0.3, FOOT + 0.02), "Dark")
    block(mesh, sorted((e(-0.35), e(0.05))), (-0.14, 0.14), (0.55, 0.75), "Dark")


def windows(mesh):
    """Side windows between the noses with dark pillars, and the doors."""
    for side in (-1, 1):
        x0 = side * (HALF + 0.004)
        x1 = side * (HALF + 0.014)
        a = tuple(sorted((x0, x1)))
        block(mesh, (NOSE + 0.2, LENGTH - NOSE - 0.2), a, (SILL, HEAD), "Glass")
        # Pillars every 1.6 m.
        s = NOSE + 1.2
        while s < LENGTH - NOSE - 0.5:
            block(mesh, (s, s + 0.12), tuple(sorted((side * (HALF + 0.015), side * (HALF + 0.022)))), (SILL, HEAD), "Dark")
            s += 1.6
        # The cab's side window.
        for s0, s1 in ends(0.75, NOSE - 0.05):
            block(mesh, (s0, s1), a, (SILL + 0.1, HEAD + 0.15), "Glass")
        # Two double doors each side, near the bogies' inner ends, the floor low there.
        for centre in (ORIGIN - 4.6, ORIGIN + 4.6):
            d = (centre - 0.68, centre + 0.68)
            block(mesh, d, tuple(sorted((side * (HALF + 0.006), side * (HALF + 0.03)))), (0.48, HEAD + 0.12), "Inside")
            block(mesh, d, tuple(sorted((side * (HALF + 0.03), side * (HALF + 0.036)))), (1.25, HEAD), "Glass")
            block(mesh, (centre - 0.015, centre + 0.015), tuple(sorted((side * (HALF + 0.03), side * (HALF + 0.04)))), (0.48, HEAD + 0.12), "Dark")
        # A dark line along the waist.
        block(mesh, (NOSE, LENGTH - NOSE), tuple(sorted((side * (HALF + 0.002), side * (HALF + 0.012)))), (WAIST - 0.03, WAIST + 0.03), "Dark")


def roof_gear(mesh):
    """What stands on the roof: the cooling and air-conditioning boxes, the exhaust."""
    for s0, s1 in ((3.0, 6.5), (LENGTH - 6.5, LENGTH - 3.0)):
        block(mesh, (s0, s1), (-0.95, 0.95), (ROOF - 0.05, HEIGHT - 0.05), "Metal")
        block(mesh, (s0 + 0.2, s1 - 0.2), (-0.8, 0.8), (HEIGHT - 0.05, HEIGHT), "Dark")
    block(mesh, (ORIGIN - 0.3, ORIGIN + 0.3), (0.45, 0.65), (ROOF - 0.05, HEIGHT - 0.1), "Dark")


def underframe(mesh):
    """The skirts between the bogies, the engine and tanks under the floor, the bogies
    with their wheels."""
    inner = (ORIGIN - BOGIES / 2 + 1.7, ORIGIN + BOGIES / 2 - 1.7)
    block(mesh, inner, (-HALF + 0.05, HALF - 0.05), (0.25, FOOT + 0.02), "Dark")
    for centre in (ORIGIN - BOGIES / 2, ORIGIN + BOGIES / 2):
        # The frame, the springs, the brake boxes.
        block(mesh, (centre - 1.45, centre + 1.45), (-1.05, 1.05), (0.42, 0.72), "Dark")
        both(mesh, (centre - 1.3, centre + 1.3), (0.9, 1.12), (0.2, 0.62), "Dark")
        for axle in (centre - 1.1, centre + 1.1):
            both(mesh, (axle - 0.15, axle + 0.15), (1.12, 1.2), (0.32, 0.5), "Metal")
            for side in (-1, 1):
                wheel(mesh, axle, side * GAUGE / 2)


def wheel(mesh, s, a):
    """A wheel on the rails: an octagonal disc 0.12 m thick, `a` its middle."""
    corners = []
    for k in range(8):
        angle = (k + 0.5) * math.pi / 4
        ds, dz = WHEEL * math.cos(angle), WHEEL + WHEEL * math.sin(angle)
        for x in (a - 0.06, a + 0.06):
            corners.append((s + ds, x, dz))
    part(mesh, corners, "Dark")


def build():
    car.reset()
    mesh = car.Mesh()
    body(mesh)
    windows(mesh)
    roof_gear(mesh)
    underframe(mesh)
    mesh.object("Shell")


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        mid = Vector(P(LENGTH / 2, 0.0, 2.0))
        car.render(args["render"], views=args["views"], scale=28.0, target=tuple(mid), smooth=args["smooth"])
