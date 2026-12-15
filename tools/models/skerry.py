"""The Skerry: a single-seat formula car of the early nineties, the size of the junior
series (proportions of the period's cars of its kind, no one car's: a raised nose over a
low front wing on endplates, a narrow tub with the cockpit set back, flat-topped sidepods,
an airbox over the roll hoop behind the driver's head, the engine cover tapering to the
gearbox, a two-element rear wing on endplates and a diffuser under the gearbox), with
details of its own.

    tools/models/build.sh skerry [--render DIR [--add-ons] [--views ...]]

Not one loft like the road cars: the nose, the tub, the sidepods and the engine cover are
lofts of their own (rings of the same points at stations), the wings, mirrors and
diffuser solids. The wheels stand free outside the body (`Body::open_wheels`).

Coordinates while building: x from the nose (station), a across to the right, z up;
`P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# The chassis (`catalogue/chassis.rs`, `skerry()`), kept as they are.
LENGTH = 4.2
FRONT_OVERHANG = 0.9
WHEELBASE = 2.75
TRACK = (1.56, 1.5)
RADIUS = (0.259, 0.2978)  # 235/40 R13, 295/45 R13
TIRE_WIDTH = (0.235, 0.295)
FLOOR = 0.1
FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P = FRAME.P

# The outlines, as the chassis has them: the centreline's top (`Body::deck`) and the
# plan's half-width (`Body::plan`).
DECK = [
    (0.0, 0.24), (0.05, 0.29), (0.2, 0.33), (0.5, 0.39), (0.9, 0.45), (1.3, 0.52),
    (1.55, 0.6), (1.62, 0.64), (2.0, 0.62), (2.45, 0.62), (2.5, 0.8), (2.6, 0.98),
    (2.75, 1.0), (3.0, 0.93), (3.3, 0.8), (3.6, 0.64), (3.9, 0.52), (4.05, 0.46),
    (4.2, 0.4),
]
PLAN = [
    (0.0, 0.1), (0.3, 0.13), (0.9, 0.18), (1.3, 0.24), (1.6, 0.3), (1.85, 0.3),
    (1.95, 0.44), (2.2, 0.46), (2.9, 0.46), (3.1, 0.4), (3.25, 0.31), (3.5, 0.26),
    (3.8, 0.2), (4.2, 0.16),
]

# Stations.
NOSE_END = 0.9  # where the nose cone meets the tub (at the front axle)
COCKPIT = (1.62, 2.48)  # the opening (`Body::openings`)
OPENING = 0.24  # its half-width
PODS = (1.95, 3.25)  # the sidepods' intakes and where they end in the engine cover
COVER = (2.48, 3.95)  # the engine cover: from behind the driver to the gearbox
TUB_WIDTH = 0.3  # the tub's half-width beside the cockpit and under the cover
POD_TOP = 0.46
KEEL = 1.35  # where the tub's underside has come down from the nose to the floor


def linear(points, x):
    """The outline `points` at x, interpolated linearly (as `Body`'s outlines are)."""
    if x <= points[0][0]:
        return points[0][1]
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        if x <= x1:
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0)
    return points[-1][1]


def deck(x):
    return linear(DECK, x)


def plan(x):
    return linear(PLAN, x)


def smooth(t):
    t = car.clamp(t)
    return t * t * (3 - 2 * t)


def spread(x0, x1, n):
    return [car.lerp(x0, x1, i / n) for i in range(n + 1)]


def loft(pieces, name, rings, xs, classify, centre):
    """Faces between neighbouring rings (each a list of (a, z) on the right half, the
    same number of points) at stations `xs`, band k of segment i going to
    `classify(k, xm)` = (tone, inside tone or None), turned to face away from
    `centre(x)` = (a, z)."""
    for i in range(len(xs) - 1):
        xm = (xs[i] + xs[i + 1]) / 2
        ca, cz = centre(xm)
        for k in range(len(rings[i]) - 1):
            pts = [
                (xs[i], *rings[i][k]),
                (xs[i], *rings[i][k + 1]),
                (xs[i + 1], *rings[i + 1][k + 1]),
                (xs[i + 1], *rings[i + 1][k]),
            ]
            quad = [P(*p) for p in pts]
            if car.normal(quad).length < 1e-9:
                continue
            tone, inside = classify(k, xm)
            if tone is None:
                continue
            am = sum(p[1] for p in pts) / 4
            zm = sum(p[2] for p in pts) / 4
            out = classify_out(classify, k, xm, am - ca, zm - cz)
            pieces.face(name, quad, (out[0], 0.0, out[1]), tone, inside)


def classify_out(classify, k, xm, da, dz):
    """Which way a band faces: away from the centre, or towards it for an inner wall (a
    classify that returns a third value, its own direction)."""
    turned = getattr(classify, "out", None)
    if turned is not None:
        given = turned(k, xm)
        if given is not None:
            return given
    return (da, dz)


def oval(w, bottom, top, n=8, power=2.6):
    """A right half-ring from the bottom's middle round to the top's: a superellipse of
    half-width w between bottom and top."""
    mid, half = (bottom + top) / 2, (top - bottom) / 2
    out = []
    for i in range(n + 1):
        t = -math.pi / 2 + math.pi * i / n
        c, s = math.cos(t), math.sin(t)
        a = w * math.copysign(abs(c) ** (2 / power), c)
        z = mid + half * math.copysign(abs(s) ** (2 / power), s)
        out.append((max(a, 0.0), z))
    out[0] = (0.0, bottom)
    out[-1] = (0.0, top)
    return out


def nose_bottom(x):
    """The nose cone's underside, and the tub's coming down to the floor behind it."""
    if x <= NOSE_END:
        return car.lerp(0.18, 0.22, x / NOSE_END)
    return car.lerp(0.22, FLOOR, smooth((x - NOSE_END) / (KEEL - NOSE_END)))


def nose(pieces):
    """The nose cone: an oval tapering to a blunt tip, hollow (its inside the bay's)."""
    xs = [0.0, 0.02, 0.06, 0.12, 0.2, 0.32, 0.45, 0.6, 0.75, NOSE_END]
    rings = [oval(plan(x), nose_bottom(x), deck(x)) for x in xs]
    loft(pieces, "FrontBumper", rings, xs, lambda k, xm: ("Paint", "Inside"), lambda x: (0.0, 0.3))
    # The tip's face.
    tip = [P(0.0, a, z) for a, z in rings[0]]
    pieces.face("FrontBumper", tip, (0, 1, 0), "Paint", "Inside")


def tub_front(pieces):
    """The tub from the nose to the cockpit: closed on top, its underside coming down to
    the floor; inside, the bay's colour."""
    xs = spread(NOSE_END, COCKPIT[0], 8)
    rings = []
    for x in xs:
        bottom = nose_bottom(x)
        rings.append(oval(plan(x), bottom, deck(x), power=3.5))

    def classify(k, xm):
        # The underside in the floor's colour, the rest painted.
        return ("Trim", None) if k < 2 else ("Paint", "Inside")

    loft(pieces, "Shell", rings, xs, classify, lambda x: (0.0, 0.35))
    # The cockpit's front wall (the dash's bulkhead), from the opening's floor up to the
    # tub's top.
    ring = rings[-1]
    mid = (ring[0][1] + ring[-1][1]) / 2
    top = [(a, z) for a, z in ring if a <= OPENING and z > mid]
    wall = [P(COCKPIT[0], 0.0, FLOOR + 0.04), P(COCKPIT[0], OPENING, FLOOR + 0.04)]
    wall += [P(COCKPIT[0], a, z) for a, z in top]
    pieces.face("Shell", wall, (0, -1, 0), "Trim")


def rim(x):
    """The cockpit rim's height."""
    return deck(x)


def cockpit(pieces):
    """The tub beside the cockpit: the outer wall up to the rim, over it and down the
    inner wall (trim) to the cockpit's floor (carpet)."""
    xs = spread(COCKPIT[0], COCKPIT[1], 6)
    rings = []
    for x in xs:
        w, r = plan(x), rim(x)
        rings.append([
            (0.0, FLOOR),
            (w - 0.03, FLOOR),
            (w, FLOOR + 0.04),
            (w, r - 0.08),
            (w - 0.015, r - 0.015),
            (w - 0.04, r),
            (OPENING + 0.01, r - 0.005),
            (OPENING, r - 0.03),
            (OPENING, FLOOR + 0.04),
            (0.0, FLOOR + 0.04),
        ])
    tones = ["Trim", "Trim", "Paint", "Paint", "Paint", "Paint", "Trim", "Trim", "Carpet"]

    def classify(k, xm):
        tone = tones[k]
        return (tone, "Inside") if tone == "Paint" else (tone, None)

    def out(k, xm):
        # The inner wall faces the cockpit, its floor up.
        if k in (6, 7):
            return (-1.0, 0.0)
        if k == 8:
            return (0.0, 1.0)
        return None

    classify.out = out
    loft(pieces, "Shell", rings, xs, classify, lambda x: (0.0, 0.35))
    # The cockpit's back (the tank's bulkhead behind the seat), up to the rim.
    x = COCKPIT[1]
    wall = [P(x, 0.0, FLOOR + 0.04), P(x, OPENING, FLOOR + 0.04), P(x, OPENING, rim(x) - 0.03)]
    wall += [P(x, 0.0, rim(x) - 0.03)]
    pieces.face("Shell", wall, (0, 1, 0), "Trim")


def sidepods(pieces):
    """The sidepods: flat-topped boxes on the tub's sides, dark intakes at their fronts,
    tapering in plan and height into the engine cover."""
    xs = [PODS[0], PODS[0] + 0.04, 2.2, 2.6, 2.9, 3.0, 3.1, 3.18, PODS[1]]
    inner = TUB_WIDTH - 0.02
    rings = []
    for x in xs:
        w = plan(x)
        top = car.lerp(POD_TOP, 0.3, smooth((x - 2.9) / (PODS[1] - 2.9)))
        # The intake's lip is lower than the top behind it.
        if x < PODS[0] + 0.01:
            top -= 0.03
        rings.append([
            (inner, FLOOR),
            (w - 0.04, FLOOR),
            (w, FLOOR + 0.05),
            (w, top - 0.05),
            (w - 0.05, top),
            (inner, top),
        ])

    def classify(k, xm):
        return ("Paint", "Inside")

    loft(pieces, "Shell", rings, xs, classify, lambda x: (TUB_WIDTH, 0.25))
    # The intake: a dark opening in the front face.
    front = [P(xs[0], a, z) for a, z in rings[0]]
    pieces.face("Shell", front, (0, 1, 0), "Dark")
    return rings, xs


def cover_base(x):
    """Where the engine cover's sides come down to: the sidepods' tops, and behind them
    the floor's edge."""
    if x <= 2.9:
        return POD_TOP
    if x <= PODS[1]:
        return car.lerp(POD_TOP, 0.3, smooth((x - 2.9) / (PODS[1] - 2.9)))
    return car.lerp(0.3, FLOOR + 0.04, smooth((x - PODS[1]) / 0.2))


def cover_width(x):
    return TUB_WIDTH if x <= PODS[1] else plan(x)


def cover_ring(x):
    """The engine cover's right half-ring: up its side to the shoulder, round it, and up
    the airbox (over the roll hoop: narrow and tall; elsewhere it lies flat on the
    shoulder) to the top's middle."""
    w, base, top = cover_width(x), cover_base(x), deck(x)
    shoulder = min(top - 0.02, max(base + 0.06, 0.62 - 0.6 * max(x - 3.0, 0.0)))
    r = min(0.06, (shoulder - base) * 0.5, w * 0.3)
    tall = smooth((top - shoulder - 0.04) / 0.12)
    air = car.lerp(w - r - 0.005, 0.13, tall)
    return [
        (w, base),
        (w, shoulder - r),
        (w - 0.3 * r, shoulder - 0.3 * r),
        (w - r, shoulder),
        (air, shoulder + 0.01 * tall),
        (air * 0.97, car.lerp(shoulder + 0.005, top - 0.06, tall)),
        (air * 0.6, top - 0.012),
        (0.0, top),
    ]


def engine_cover(pieces):
    """The engine cover with the airbox: hollow (the bay's colour inside), its mouth dark
    over the driver's head, its end open over the gearbox."""
    xs = [COVER[0], 2.5, 2.56, 2.62, 2.7, 2.8, 2.9, 3.0, 3.1, 3.2, PODS[1], 3.32, 3.4, 3.5,
          3.6, 3.7, 3.8, 3.88, COVER[1]]
    rings = [cover_ring(x) for x in xs]
    loft(pieces, "Bonnet", rings, xs, lambda k, xm: ("Paint", "Inside"), lambda x: (0.0, 0.3))
    # The front: the airbox's mouth (dark) above the roll hoop, painted below it.
    front = rings[0]
    face = [P(COVER[0], 0.0, cover_base(COVER[0]))] + [P(COVER[0], a, z) for a, z in front]
    pieces.face("Bonnet", face, (0, 1, 0), "Paint", "Inside")
    mouth = rings[3]
    x = xs[3] - 0.003
    pts = [P(x, a * 0.8, z) for a, z in mouth[4:]] + [P(x, 0.0, mouth[4][1])]
    pieces.face("Bonnet", pts, (0, 1, 0), "Dark")
    # The end over the gearbox: dark (the exhaust's way out).
    back = rings[-1]
    face = [P(COVER[1], 0.0, cover_base(COVER[1]))] + [P(COVER[1], a, z) for a, z in back]
    pieces.face("Bonnet", face, (0, -1, 0), "Dark")


def bay(pieces):
    """Under the engine cover: the bay's walls beside the engine (the cover's base down to
    the floor where it's off the sidepods) in the bay's colour."""
    xs = [x for x in spread(PODS[1] - 0.05, COVER[1], 8)]
    for x0, x1 in zip(xs, xs[1:]):
        quad = [
            P(x0, cover_width(x0), FLOOR + 0.02), P(x1, cover_width(x1), FLOOR + 0.02),
            P(x1, cover_width(x1), cover_base(x1)), P(x0, cover_width(x0), cover_base(x0)),
        ]
        if car.normal(quad).length > 1e-9:
            pieces.face("Shell", quad, (-1, 0, 0), "Inside")


def floor(pieces):
    """The flat floor under the tub and sidepods, out to the plan's edge, the bay's floor
    on top behind the cockpit."""
    xs = [KEEL] + [x for x, _ in PLAN if KEEL < x < COVER[1]] + [COVER[1]]
    outline = [P(x, plan(x) - 0.005, 0)[:2] for x in xs]
    outline += [P(x, 0.0, 0)[:2] for x in reversed(xs)]
    mesh = pieces.mesh("Shell")
    plate = car.Mesh().slab(outline, FLOOR, FLOOR + 0.015, "Trim")
    for face, tone in zip(plate.faces, plate.tones):
        mesh.face([plate.verts[i] for i in face], tone)


def gearbox(pieces):
    """Behind the cover: the gearbox's fairing and the crash box (dark), the rain light
    on its back."""
    xs = [COVER[1] - 0.02, 4.05, 4.15, LENGTH]
    rings = []
    for x in xs:
        w, top = plan(x) - 0.01, deck(x) - 0.005
        rings.append([(0.0, 0.16), (w - 0.03, 0.16), (w, 0.19), (w, top - 0.03), (w - 0.03, top), (0.0, top)])
    loft(pieces, "Shell", rings, xs, lambda k, xm: ("Trim", None), lambda x: (0.0, 0.3))
    back = [P(LENGTH, a, z) for a, z in rings[-1]]
    pieces.face("Shell", back, (0, -1, 0), "Trim")
    # The rain light, a lamp each side of the middle.
    x = LENGTH + 0.004
    lamp = [P(x, 0.02, 0.27), P(x, 0.075, 0.27), P(x, 0.075, 0.31), P(x, 0.02, 0.31)]
    pieces.face("Shell", lamp, (0, -1, 0), "TailLamp")


def mirror(pieces):
    """A mirror on a short stalk from the cockpit's side."""
    x, a, z = 1.72, 0.37, 0.7
    mesh = pieces.mesh("Mirror.R")
    pod = [(0.08, -0.03), (0.0, -0.035), (0.0, 0.035), (0.08, 0.03)]
    mesh.solid([FRAME.section(x, aa, z, pod) for aa in (a - 0.05, a + 0.05)], "Paint")
    mesh.face([P(x + 0.081, a - 0.045, z - 0.025), P(x + 0.081, a + 0.045, z - 0.025),
               P(x + 0.081, a + 0.045, z + 0.025), P(x + 0.081, a - 0.045, z + 0.025)], "Glass")
    stalk = [(0.05, -0.01), (0.03, -0.01), (0.03, 0.01), (0.05, 0.01)]
    mesh.solid([FRAME.section(x, aa, z - 0.04, stalk) for aa in (plan(x) - 0.02, a - 0.04)], "Dark")


def foil(chord, thick, camber=0.0):
    """An aerofoil section (along, up) from the leading edge, counter-clockwise seen
    from the right."""
    return [
        (chord, camber),
        (chord * 0.55, camber * 0.4 - thick * 0.25),
        (0.0, 0.0),
        (chord * 0.06, thick * 0.9),
        (chord * 0.4, thick + camber * 0.5),
    ]


def plate(mesh, a, x0, x1, z0, z1, tone="Paint", t=0.006):
    """An endplate across the car at a: from x0 to x1, z0 to z1."""
    rect = [(x1 - x0, z0), (0.0, z0), (0.0, z1), (x1 - x0, z1)]
    mesh.solid([FRAME.section(x0, a - t / 2, 0.0, rect), FRAME.section(x0, a + t / 2, 0.0, rect)], tone)


def front_wing(pieces):
    """The front wing under the nose: a main plane and a flap across the car between
    endplates, on two pylons from the nose."""
    mesh = pieces.whole("FrontLip")
    span = 0.66
    spans = [-span, -0.35, 0.0, 0.35, span]
    main = foil(0.3, 0.025, -0.02)
    mesh.solid([FRAME.section(0.02, a, 0.09, main) for a in spans], "Paint")
    flap = foil(0.14, 0.015, -0.03)
    rings = []
    for a in spans:
        # The flap rises towards the ends, clear of the nose in the middle.
        lift = 0.035 + 0.02 * (abs(a) / span)
        rings.append([P(0.24 + dx, a, 0.11 + lift + dz - 0.4 * dx) for dx, dz in flap])
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        plate(mesh, side * (span + 0.003), -0.01, 0.4, 0.075, 0.24)
        # A pylon from the nose's underside down to the main plane.
        pylon = [(0.2, 0.0), (0.0, 0.0), (0.04, nose_bottom(0.15) - 0.1), (0.24, nose_bottom(0.3) - 0.1)]
        a = side * 0.06
        mesh.solid([FRAME.section(0.08, a - 0.005, 0.105, pylon), FRAME.section(0.08, a + 0.005, 0.105, pylon)], "Dark")


def rear_wing(pieces):
    """The rear wing: two elements between tall endplates, over the gearbox on a central
    pylon."""
    mesh = pieces.whole("RearWing")
    span = 0.48
    spans = [-span, -0.24, 0.0, 0.24, span]
    x0, z0 = 3.98, 0.82
    main = foil(0.26, 0.03, -0.015)
    mesh.solid([FRAME.section(x0, a, z0, main) for a in spans], "Paint")
    flap = foil(0.14, 0.018, -0.02)
    rings = [[P(x0 + 0.22 + dx, a, z0 + 0.06 + dz - 0.55 * dx) for dx, dz in flap] for a in spans]
    mesh.solid(rings, "Paint")
    for side in (-1, 1):
        plate(mesh, side * (span + 0.003), x0 - 0.03, x0 + 0.4, 0.64, z0 + 0.15)
    for side in (-1, 1):
        a = side * 0.03
        pylon = [(0.16, 0.0), (0.0, 0.0), (0.04, z0 - deck(4.1) + 0.01), (0.2, z0 - deck(4.1) + 0.01)]
        mesh.solid([FRAME.section(x0 + 0.04, a - 0.005, deck(4.1) - 0.02, pylon),
                    FRAME.section(x0 + 0.04, a + 0.005, deck(4.1) - 0.02, pylon)], "Dark")


def diffuser(pieces):
    """The diffuser: the floor's last part rising behind the rear axle to the gearbox's
    end, with strakes."""
    mesh = pieces.whole("Diffuser")
    x0, x1 = WHEELBASE + FRONT_OVERHANG - 0.1, LENGTH - 0.04
    half = 0.32
    z0, z1 = FLOOR - 0.005, 0.26
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    mesh.solid([FRAME.section(x0, a, z0, panel) for a in (-half, half)], "Paint")
    for a in (-0.3, -0.15, 0.0, 0.15, 0.3):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.12), (0.06, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        mesh.solid([FRAME.section(x0, a - 0.004, z0, strake), FRAME.section(x0, a + 0.004, z0, strake)], "Dark")


def build():
    car.reset()
    pieces = car.Pieces()
    nose(pieces)
    tub_front(pieces)
    cockpit(pieces)
    sidepods(pieces)
    engine_cover(pieces)
    bay(pieces)
    floor(pieces)
    gearbox(pieces)
    mirror(pieces)
    front_wing(pieces)
    rear_wing(pieces)
    diffuser(pieces)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"])
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], smooth=args["smooth"])
