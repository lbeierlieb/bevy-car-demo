"""The Vireo (three-door hatch, early nineties): a block-out from the chassis' outlines
(`catalogue/chassis.rs`), to prove the way from Blender to the game.

    tools/models/build.sh vireo [--render DIR [--add-ons]]
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `vireo()`): metres, x from the nose, y up.
LENGTH = 4.07
WIDTH = 1.69
FRONT_OVERHANG = 0.85
FLOOR = 0.14
WHEELBASE = 2.57
TRACK = (1.475, 1.465)
RADIUS = (0.289, 0.289)  # 185/60 R14
TIRE_WIDTH = (0.185, 0.185)
DECK = [(0.0, 0.42), (0.05, 0.56), (0.7, 0.68), (1.12, 0.8), (3.95, 0.92), (4.07, 0.8)]
CABIN = [(1.1, 0.8, 1), (1.85, 1.32, 1), (3.0, 1.34, 1), (3.5, 1.28, 2), (3.95, 0.95, 0)]
NOSE, TAIL, TUMBLEHOME = 0.8, 0.92, 0.8
DOOR = (1.22, 2.45)
BUMPERS = (0.3, 0.3)
BUMPER_TOP = 0.44

ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.17, 0.04)
UNDERCUT, UNDERCUT_LENGTH = 0.08, 0.35
DECK_WIDTH, CABIN_WIDTH = 0.88, 0.85


def Y(x):
    """Blender Y (forward) of a point x behind the nose."""
    return FRONT_OVERHANG + WHEELBASE / 2 - x


def line(points, x):
    if x <= points[0][0]:
        return points[0][1]
    for a, b in zip(points, points[1:]):
        if x <= b[0]:
            return a[1] + (b[1] - a[1]) * (x - a[0]) / max(b[0] - a[0], 1e-6)
    return points[-1][1]


def half_width(x):
    ease = lambda t: math.sin(min(max(t, 0.0), 1.0) * math.pi / 2)  # noqa: E731
    nose = NOSE + (1 - NOSE) * ease(x / 0.9)
    tail = TAIL + (1 - TAIL) * ease((LENGTH - x) / 0.8)
    return WIDTH / 2 * min(nose, tail)


AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)


def arch(x):
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        if abs(x - AXLES[axle]) < r:
            return axle
    return None


def section(x):
    """The right half cross-section at x as (X, Z) points, floor middle to deck middle."""
    w = half_width(x)
    ends = max(1 - x / UNDERCUT_LENGTH, 1 - (LENGTH - x) / UNDERCUT_LENGTH, 0)
    floor = FLOOR + UNDERCUT * ends
    top = line(DECK, x)
    axle = arch(x)
    if axle is not None:
        r = RADIUS[axle] + ARCH_CLEARANCE
        dx = x - AXLES[axle]
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        inner, bottom = min(wall, w - 0.02), max(over, floor)
    else:
        inner, bottom = 0.8 * w, floor
    shoulder = max(top - 0.05, bottom + 0.09)
    crease = min(max(BUMPER_TOP, bottom + 0.05), shoulder)
    return [
        (0, floor),
        (inner, floor),
        (inner, bottom),
        (w, bottom + 0.05),
        (w, crease),
        (w, shoulder),
        (DECK_WIDTH * w, max(top, shoulder - 0.03)),
        (0, top + 0.02),
    ]


def greenhouse():
    return CABIN[0][0], CABIN[-1][0]


def piece_at(x, z, across):
    """The piece a face centred at (x from the nose, height z, across) is on (the
    right-hand one of a pair): as `Body::piece_at`."""
    outer = abs(across) > 0.6 * half_width(x)
    start, end = greenhouse()
    if z < BUMPER_TOP and x < BUMPERS[0]:
        return "FrontBumper"
    if z < BUMPER_TOP and x > LENGTH - BUMPERS[1]:
        return "RearBumper"
    if outer and DOOR[0] <= x < DOOR[1]:
        return "Door.R"
    if outer and z > BUMPER_TOP and BUMPERS[0] < x < DOOR[0]:
        return "Fender.R"
    if not outer and z > BUMPER_TOP and x > end:
        return "Hatch"
    if not outer and z > BUMPER_TOP and BUMPERS[0] < x < start:
        return "Bonnet"
    return "Shell"


class Pieces:
    """The right half of every piece (mirrored when made into objects) and what's on the
    centreline, which isn't."""

    def __init__(self):
        self.halves = {}
        self.wholes = {}

    def mesh(self, name):
        return self.halves.setdefault(name, car.Mesh())

    def whole(self, name):
        return self.wholes.setdefault(name, car.Mesh())

    def face(self, name, points, out, tone, inside=None):
        """A face turned to face `out`, and its inside in `inside`'s tone if given."""
        a, b, c = (car.Vector(p) for p in points[:3])
        if (b - a).cross(c - a).dot(car.Vector(out)) < 0:
            points = list(reversed(points))
        mesh = self.mesh(name)
        if inside:
            mesh.both(points, tone, inside)
        else:
            mesh.face(points, tone)

    def objects(self):
        meshes = {}
        for name, half in self.halves.items():
            mirror = half.mirrored()
            if name.endswith(".R"):
                right, left = car.Mesh(), car.Mesh()
                n = len(half.faces)
                for k, (face, tone) in enumerate(zip(mirror.faces, mirror.tones)):
                    target = right if k < n else left
                    target.face([mirror.verts[i] for i in face], tone)
                meshes[name] = right
                meshes[name[:-2] + ".L"] = left
            else:
                meshes[name] = mirror
        for name, whole in self.wholes.items():
            mesh = meshes.setdefault(name, car.Mesh())
            for face, tone in zip(whole.faces, whole.tones):
                mesh.face([whole.verts[i] for i in face], tone)
        for name, mesh in meshes.items():
            mesh.object(name)


def stations():
    xs = {0.0, LENGTH, *BUMPERS, LENGTH - BUMPERS[1], *DOOR}
    xs.update(p[0] for p in DECK)
    xs.update(p[0] for p in CABIN)
    xs.update(i * LENGTH / 40 for i in range(41))
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        for i in range(17):
            xs.add(AXLES[axle] - r + 2 * r * i / 16)
        xs.update((AXLES[axle] - r - 0.001, AXLES[axle] + r + 0.001))
    xs.add(BUMPERS[0])
    xs.add(LENGTH - BUMPERS[1])
    return sorted(x for x in xs if 0 <= x <= LENGTH)


def lower_body(pieces):
    start, end = greenhouse()
    xs = stations()
    sections = [(x, section(x)) for x in xs]
    for (x0, s0), (x1, s1) in zip(sections, sections[1:]):
        xm = (x0 + x1) / 2
        in_cabin = start < xm < end
        for k in range(7):
            quad = [
                (s0[k][0], Y(x0), s0[k][1]),
                (s0[k + 1][0], Y(x0), s0[k + 1][1]),
                (s1[k + 1][0], Y(x1), s1[k + 1][1]),
                (s1[k][0], Y(x1), s1[k][1]),
            ]
            cx = sum(p[0] for p in quad) / 4
            cz = sum(p[2] for p in quad) / 4
            if k == 0:  # the floor
                pieces.face("Shell", quad, (0, 0, -1), "Dark", "Carpet")
            elif k in (1, 2):  # well wall and the arch's top, or the sill
                out = (1, 0, 0) if k == 1 else (0.3, 0, -1)
                pieces.face("Shell", quad, out, "Dark", "Trim" if in_cabin else "Dark")
            elif k == 6 and in_cabin:
                continue  # open to the greenhouse
            else:
                mid = (s0[0][1] + s0[-1][1]) / 2
                out = (cx, 0, cz - mid)
                name = piece_at(xm, cz, cx)
                pieces.face(name, quad, out, "Paint", "Trim" if in_cabin else "Inside")
    # The ends, strips across from each point of the section to the next.
    for x, s, out in [(0.0, sections[0][1], (0, 1, 0)), (LENGTH, sections[-1][1], (0, -1, 0))]:
        for k in range(7):
            (ax, az), (bx, bz) = s[k], s[k + 1]
            quad = [(ax, Y(x), az), (bx, Y(x), bz), (0, Y(x), bz), (0, Y(x), az)]
            if k == 0:
                continue
            name = piece_at(x, (az + bz) / 2, (ax + bx) / 2)
            pieces.face(name, quad, out, "Paint", "Inside")


def cabin_top(x):
    return line(CABIN, x)


def greenhouse_mesh(pieces):
    """The cabin over the deck: pillars and glass on the sides, the windscreen, the roof
    and the rear window (in the hatch)."""
    for a, b in zip(CABIN, CABIN[1:]):
        x0, x1 = a[0], b[0]
        glazed = a[2] == 1
        steps = max(1, round((x1 - x0) / 0.15))
        for i in range(steps):
            u0, u1 = x0 + (x1 - x0) * i / steps, x0 + (x1 - x0) * (i + 1) / steps
            ring = []
            for x in (u0, u1):
                base = line(DECK, x)
                top = max(cabin_top(x), base)
                bw = CABIN_WIDTH * half_width(x)
                ring.append((x, base, top, bw, bw * TUMBLEHOME))
            (xa, ba, ta, wa, ra), (xb, bb, tb, wb, rb) = ring
            side = [(wa, Y(xa), ba), (ra, Y(xa), ta), (rb, Y(xb), tb), (wb, Y(xb), bb)]
            xm = (u0 + u1) / 2
            door = "Door.R" if DOOR[0] <= xm < DOOR[1] else "Shell"
            if glazed:
                pieces.face(door, side, (1, 0, 0.2), "Glass", "Glass")
            else:
                pieces.face("Shell", side, (1, 0, 0.2), "Paint", "Trim")
            top = [(ra, Y(xa), ta), (0, Y(xa), ta), (0, Y(xb), tb), (rb, Y(xb), tb)]
            first, last = a is CABIN[0], b is CABIN[-1]
            if first:
                pieces.face("Shell", top, (0, 1, 1), "Glass", "Glass")
            elif last:
                pieces.face("Hatch", top, (0, -1, 1), "Glass", "Glass")
            else:
                pieces.face("Shell", top, (0, 0, 1), "Paint", "Headliner")


def details(pieces):
    def box(name, x, z, across, size, tone):
        """A box centred x from the nose, z up, `across` right (along, up, across): one
        on the centreline, else a pair."""
        mesh = pieces.whole(name) if across == 0 else pieces.mesh(name)
        mesh.box((across, Y(x), z), (size[2], size[0], size[1]), tone)

    nose_top, nose_w = line(DECK, 0.06), half_width(0.03)
    tail_top, tail_w = line(DECK, LENGTH - 0.1), half_width(LENGTH - 0.03)
    nose_bottom = FLOOR + UNDERCUT
    box("FrontBumper", 0.03, nose_top - 0.07, 0.68 * nose_w, (0.1, 0.08, 0.5 * nose_w), "Lamp")
    grille = (0.05, 0.45 * (nose_top - nose_bottom), 1.1 * nose_w)
    box("FrontBumper", 0.0, (nose_bottom + nose_top) / 2 - 0.05, 0, grille, "Dark")
    box("Hatch", LENGTH - 0.03, tail_top - 0.1, 0.7 * tail_w, (0.1, 0.09, 0.5 * tail_w), "TailLamp")
    box("Hatch", LENGTH, tail_top - 0.3, 0, (0.03, 0.1, 0.42), "Lamp")
    box("Hatch", 4.06, 0.72, 0, (0.03, 0.14, 1.1), "Glass")
    box("Door.R", 2.0, 0.5, 0.84, (1.6, 0.06, 0.03), "Dark")
    # Mirrors at the foot of the side glass.
    x = CABIN[0][0] + 0.3
    box("Mirror.R", x, line(DECK, x) + 0.07, CABIN_WIDTH * half_width(x) + 0.09, (0.09, 0.08, 0.16), "Paint")
    # The aero parts.
    box("FrontLip", BUMPERS[0] / 2 - 0.02, FLOOR + 0.55 * UNDERCUT, 0, (BUMPERS[0], 0.03, 1.84 * half_width(BUMPERS[0] / 2)), "Paint")
    a0 = AXLES[0] + RADIUS[0] + ARCH_CLEARANCE
    a1 = AXLES[1] - RADIUS[1] - ARCH_CLEARANCE
    xm = (a0 + a1) / 2
    box("SideSkirt.R", xm, FLOOR + 0.05, half_width(xm) + 0.008, (a1 - a0 - 0.04, 0.13, 0.05), "Paint")
    roof_x = CABIN[-2][0]
    box("RearSpoiler", roof_x + 0.04, CABIN[-2][1] + 0.035, 0, (0.26, 0.035, 2 * CABIN_WIDTH * half_width(roof_x) * TUMBLEHOME), "Paint")
    wx = LENGTH - 0.22
    top = line(DECK, wx)
    ww = 0.86 * half_width(wx)
    box("RearWing", wx, top + 0.15, 0.6 * ww, (0.12, 0.3, 0.02), "Dark")
    box("RearWing", wx + 0.02, top + 0.32, 0, (0.3, 0.025, 2 * ww), "Paint")
    box("RearWing", wx + 0.02, top + 0.3, ww, (0.34, 0.14, 0.012), "Paint")
    dx = LENGTH - BUMPERS[1] / 2
    box("Diffuser", dx, FLOOR + 0.5 * UNDERCUT, 0, (BUMPERS[1], 0.025, 1.6 * half_width(dx)), "Paint")


def build():
    car.reset()
    pieces = Pieces()
    lower_body(pieces)
    greenhouse_mesh(pieces)
    details(pieces)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"])
