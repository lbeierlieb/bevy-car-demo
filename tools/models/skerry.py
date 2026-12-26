"""The Skerry: a single-seat formula car of the junior series, 1995, shaped after the best-known
one of its time (its shape: `skerry_form.py`): a slim nose high over the front axle and pointed
low over a gull-winged front wing, a tub that swells to the cockpit, low separate sidepods, an open
roll hoop, a louvred spine ending in an outlet over the gearbox, a wing of two elements between
endplates over a beam that carries the rain light. No badges, numbers or lettering.

    tools/models/build.sh skerry

Not one skin as the road cars' are: a few smooth sheets (regular grids of corners, their rows
running from end to end, `sheet`) that meet in seams or run into each other: the core (nose, tub,
engine cover), the sidepods; wings, hoop, mirrors and the rest are solids. The wheels stand free
(`Body::open_wheels`). The game draws the wheels, uprights, wishbones, coilovers, steering wheel,
instruments, seat, engine and exhaust; the wishbones' inner ends hang free of a body as narrow as
this one, so `suspension` carries them on to the tub (see "Suspension" there).

`--arms 1` adds what the game draws of the suspension, for pictures only (never exported to the
game's place).

Coordinates while building: x from the nose, a to the right, z up; `P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402
import skerry_form as form  # noqa: E402
from mathutils import Vector  # noqa: E402

# The chassis (`catalogue/skerry/chassis.ron`), kept as they are.
LENGTH = 4.2
FRONT_OVERHANG = 0.9
WHEELBASE = 2.75
TRACK = (1.56, 1.5)
RADIUS = (0.259, 0.2978)  # 235/40 R13, 295/45 R13
TIRE_WIDTH = (0.235, 0.295)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
FLOOR = form.FLOOR
SMOOTH = 34
# The driver's eye: x, a, z (the chassis' `eye`).
EYE = Vector((2.33, 0.0, 0.86))
CONVEX = (45, 45)
P = car.Frame(FRONT_OVERHANG, WHEELBASE).P

# The corners' rows round a section: up the lower side, up the upper one (shares of the way to
# its end: the top, or the opening's edge), and the row the nose's lid ends on.
LOW = (0.0, 0.20, 0.40, 0.60, 0.80, 1.0)
UP = (0.13, 0.26, 0.40, 0.54, 0.68, 0.84, 1.0)
LID = len(LOW) + 1  # (the row of `UP[0]`; the middle of the underside is row 0)
NOSE_SEAM, LID_END = 0.92, 1.42
NOSE = (0.012, 0.018, 0.030, 0.050, 0.085, 0.14, 0.21, 0.30, 0.41, 0.53, 0.66, 0.79, NOSE_SEAM)
TUB = (NOSE_SEAM, 1.05, 1.18, 1.30, LID_END, 1.53, 1.60, 1.605, 1.618, 1.64, 1.675, 1.725, 1.80, 1.90, 2.02, 2.14, 2.24, 2.32, 2.38, 2.43, 2.48)
SPINE = (2.48, 2.56, 2.67, 2.80, 2.93, 3.06, 3.18, form.STEP)
TAIL = (form.STEP, 3.41, 3.53, 3.63, 3.70, 3.74, 3.755, form.OUTLET, 3.85, form.END)


def tri(mesh, points, tone):
    mesh.face([P(*p) for p in points], tone)


def sheet(mesh, grid, tone, inside=None, out=1, every=2, depth=0.003):
    """A sheet through `grid` (stations of points (x, a, z), rows running along them), two
    triangles a cell, facing out where the rows go up the right side and the stations back (`out`
    -1: the other way). `inside`: its inside's tone, from every second corner only (nobody sees
    how it runs), `depth` in. `tone`: a name, or a function of (station, row)."""
    grid = np.array(grid, float)
    n, m, _ = grid.shape

    def cells(corners, tone_at, turn):
        for i in range(corners.shape[0] - 1):
            for j in range(corners.shape[1] - 1):
                t = tone_at(i, j)
                if t is None:
                    continue
                q = [corners[i, j], corners[i, j + 1], corners[i + 1, j + 1], corners[i + 1, j]]
                if turn < 0:
                    q.reverse()
                k = 0 if np.linalg.norm(q[0] - q[2]) <= np.linalg.norm(q[1] - q[3]) + 1e-6 else 1
                for a, b, c in ((k, k + 1, k + 2), (k, k + 2, k + 3)):
                    p = [q[a % 4], q[b % 4], q[c % 4]]
                    if np.linalg.norm(np.cross(p[1] - p[0], p[2] - p[0])) > 1e-7:
                        tri(mesh, p, t)

    cells(grid, tone if callable(tone) else lambda i, j: tone, out)
    if inside:
        du = np.gradient(grid, axis=0)
        dv = np.gradient(grid, axis=1)
        normal = np.cross(dv, du) * out
        normal /= np.maximum(np.linalg.norm(normal, axis=-1), 1e-9)[..., None]
        pick = lambda k: sorted({*range(0, k, every), k - 1})  # noqa: E731
        inner = (grid - normal * depth)[pick(n)][:, pick(m)]
        inner[..., 1] = np.maximum(inner[..., 1], 0.0)
        cells(inner, lambda i, j: inside, -out)


def ring(x, mode):
    """A section's corners, from the middle of the underside to its end. `mode`: "tub" (to the
    cockpit's edge), "spine" (the engine cover's upper part) or "tail" (to the outlet's edge)."""
    tail = mode == "tail"
    out = [(x, 0.0, form.curve("under", x))]
    out += [(x, *form.lower(x, s)) for s in LOW]
    if mode == "spine":
        # (From the hoop's foot to the outlet's edge: the tail's corners go on from its end.)
        k = (x - form.COCKPIT[1]) / (form.STEP - form.COCKPIT[1])
        end = form.share(x, form.opening(form.COCKPIT[1]) * (1 - k) + form.outlet(form.STEP) * k)
    else:
        end = form.share(x, form.outlet(x) if tail else form.gather(x), tail)
    # (The rows draw together more near their end: the ones far below it stay as level as they can.)
    k = min(0.6 * (1 - end), 0.7 * end)
    out += [(x, *form.upper(x, s * end + k * s * (1 - s), tail)) for s in UP]
    if mode == "tub":
        out.append((x, *form.upper(x, form.share(x, form.opening(x)))))
    if mode == "spine":
        out += [(x, *form.upper(x, (1 + end) / 2)), (x, *form.upper(x, 1.0))]
    if mode != "tub":
        flat = 0.0 if mode == "spine" else min(form.outlet(x), form.upper(x, 1.0, True)[0])
        out.append((x, flat, form.top(x, tail) + (0.004 if mode == "spine" else 0.0)))
    return out


def over_the_pod(row):
    """The engine cover's section `row` without what lies inside the pod, drawn together at its top: the
    bay goes on into the pods (the coolers and their pipes are there)."""
    x = row[0][0]
    low = form.POD_TOP(x) - 0.015
    if x > form.POD[-1][0]:
        return row
    return [p if p[2] > low else (x, form.side(x, low, x > form.STEP), low) for p in row]


def core(pieces):
    """The nose with its lid, the tub and the engine cover."""
    nose, shell, cover = (pieces.mesh(k) for k in ("FrontBumper", "Shell", "Bonnet"))
    grid = [ring(x, "tub") for x in NOSE]
    sheet(nose, grid, "Paint", "Trim")
    # Its tip, rounded.
    end = np.array((0.005, 0.0, form.curve("waist", NOSE[0])))
    cap = [[tuple(end + (np.array(p) - end) * (along, r, r)) for p in grid[0]] for along, r in ((0.14, 0.42), (0.48, 0.78), (1.0, 1.0))]
    sheet(nose, cap, "Paint")
    for p, q in zip(cap[0], cap[0][1:]):
        tri(nose, [tuple(end), q, p], "Paint")
    grid = [ring(x, "tub") for x in TUB]
    lid = TUB.index(LID_END)
    sheet(nose, [r[LID:] for r in grid[: lid + 1]], "Paint", "Trim")
    # (From where the floor lies under it the underside isn't drawn.)
    sheet(shell, [r[: LID + 1] for r in grid[: lid + 1]], lambda i, j: None if j == 0 and TUB[i] > 1.2 else "Paint", "Trim")
    sheet(shell, [r[1:] for r in grid[lid:]], "Paint", "Trim")
    grid = [ring(x, "spine") for x in SPINE]
    sheet(cover, [over_the_pod(r[2:]) for r in grid], "Paint", "Inside")
    front = grid[-1][-4:]
    grid = [ring(x, "tail") for x in TAIL]
    rows = [over_the_pod(r[2:]) for r in grid]
    # (Its belly round the gearbox, down in the diffuser, is dark as that.)
    low = lambda i, j: max(rows[k][n][2] - form.tunnel(rows[k][n][0]) for k in (i, i + 1) for n in (j, j + 1)) < 0.03  # noqa: E731
    sheet(cover, rows, lambda i, j: "Trim" if low(i, j) else "Paint", "Inside")
    # The spine's end over the outlet: its edge, then dark a little in.
    edge = [(x + 0.001, a, z - 0.007) for x, a, z in front]
    sheet(cover, [front, edge], "Paint")
    deep = [(x - 0.05, a, z) for x, a, z in edge]
    sheet(cover, [edge, deep], "Dark", out=-1)
    sheet(cover, [deep, [(x, a, 0.50) for x, a, z in deep]], "Dark")
    # The outlet's edge, turned in.
    rim = [r[-2] for r in grid if r[0][0] <= form.OUTLET]
    deep = [(x, max(a - 0.004, 0.0), z - 0.034) for x, a, z in rim]
    sheet(cover, [rim, deep], "Dark", out=-1)
    # (It is no hole: the deck's outline, which the game goes by, would fall to the floor there.)
    sheet(cover, [[p, (p[0], 0.0, p[2])] for p in deep], "Dark")
    # The end over the gearbox: a lip and the dark behind it.
    end = grid[-1][2:]
    middle = np.array([form.END, 0.0, 0.33])
    lip = [tuple(np.array(p) + (middle - p) * 0.05) for p in end]
    sheet(cover, [end, lip], "Paint")
    deep = [(x - 0.10, a, z) for x, a, z in lip]
    sheet(cover, [lip, deep], "Dark", out=-1)
    sheet(cover, [deep, [(x, 0.0, z) for x, a, z in deep]], "Dark")


def cockpit(pieces):
    """The opening's padded edge, the tub inside it, the driver's back, the binnacle."""
    mesh = pieces.mesh("Shell")
    xs = [x for x in TUB if x >= form.COCKPIT[0]]
    edge = [ring(x, "tub")[-1] for x in xs]
    # The pad: a bead over the edge.
    rings = []
    for x, a, z in edge:
        # (Fading out behind, against the roll hoop's foot.)
        r = 0.011
        rings.append([(x, max(a + dx * r, 0.0), z + dz * r) for dx, dz in ((1.3, -0.7), (0.9, 0.5), (0.0, 1.0), (-0.9, 0.5), (-1.1, -0.8))])
    sheet(mesh, rings, "Dark")
    inner = [(x, max(a - 0.010, 0.0), z - 0.004) for x, a, z in edge]
    deep = [[p, (p[0], p[1], 0.42), (p[0], p[1] * 0.96, 0.15)] for p in inner]
    sheet(mesh, deep, "Trim")
    foot = [d[-1] for d in deep]
    sheet(mesh, [foot, [(x, 0.0, z) for x, _, z in foot]], "Carpet")
    # Behind the driver: the wall under the hoop, a pad for the head on it.
    x = form.COCKPIT[1] - 0.001
    section = [(x, a, z) for _, a, z in ring(form.COCKPIT[1], "spine")[-4:]]
    down = [(x, a, 0.46) for _, a, _ in section]
    sheet(mesh, [section, down], "Paint", out=-1)
    sheet(mesh, [down, [(x, a, 0.15) for _, a, _ in section]], "Trim", out=-1)
    # And its back, before the engine (seen with the cover off), a little in: the pipes need the room.
    whole = [(x - 0.014, max(a - 0.004, 0.0), z) for _, a, z in ring(form.COCKPIT[1], "spine")[1:]]
    sheet(mesh, [whole, [(px, 0.0, z) for px, _, z in whole]], "Trim")
    pad = [(0.084, 0.590), (0.100, 0.606), (0.098, 0.700), (0.080, 0.730), (0.0, 0.734), (0.0, 0.588)]
    solid(mesh, [[P(x - d, max(a - i * (a > 0), 0), z + i * (1 if z < 0.66 else -1)) for a, z in pad] for d, i in ((0.0, 0.0), (0.030, 0.002), (0.038, 0.010))], "Dark")
    # The binnacle the game's instruments stand in front of, under the scuttle's edge.
    top = [(1.79, 0.668), (1.835, 0.728), (1.88, 0.764), (1.948, 0.772)]
    rings = []
    for x, z in top:
        half = min(0.134, form.opening(x) - 0.020)
        rings.append([(x, half, 0.55), (x, half, z - 0.045), (x, half - 0.014, z - 0.014), (x, half - 0.045, z), (x, 0.0, z + 0.003)])
    sheet(mesh, rings, "Trim")
    # (Its back leans as they do, `SLOT` and `GAUGE_TILT` in the game's `cockpit.rs`, just behind them.)
    leaning = lambda z: EYE[0] - 0.392 - 0.016 + (EYE[1] - 0.155 - z) * 0.365  # noqa: E731
    back = [(leaning(z), a, z) for _, a, z in rings[-1]]
    sheet(mesh, [rings[-1], back], "Trim")
    sheet(mesh, [back, [(leaning(0.55), a, 0.55) for _, a, _ in back]], "Dark")


def screen(pieces):
    """The low windscreen round the opening's front."""
    mesh = pieces.mesh("Shell")
    rows = []
    last = 1.90
    for x in (1.60, 1.605, 1.618, 1.64, 1.675, 1.725, 1.80, 1.86, last):
        _, a, z = ring(x, "tub")[-1]
        h = 0.044 * math.sqrt(max(1 - ((x - 1.60) / (last - 1.60)) ** 2, 0.0)) + 0.006
        rows.append([(x - 0.010 + h * k * 0.55, max(a + 0.013 - h * k * 0.22, 0.0) if a > 1e-4 else 0.0, z + 0.004 + h * k) for k in (0.0, 0.5, 0.93, 1.0)])
    sheet(mesh, [r[:3] for r in rows], "Glass")
    sheet(mesh, [r[2:] for r in rows], "Dark")
    sheet(mesh, [r[2:] for r in rows], "Dark", out=-1)


def hoop(pieces):
    """The roll hoop: two legs meeting in a narrow arch, deep at the foot."""
    mesh = pieces.mesh("Shell")
    path = [(0.134, 0.752), (0.124, 0.800), (0.098, 0.865), (0.070, 0.930), (0.054, 0.966), (0.042, 0.986), (0.024, 1.000), (0.0, 1.005)]
    rings = []
    for i, (a, z) in enumerate(path):
        (a0, z0), (a1, z1) = path[max(i - 1, 0)], path[min(i + 1, len(path) - 1)]  # (along it)
        d = math.hypot(a1 - a0, z1 - z0)
        out = (z1 - z0) / d, -(a1 - a0) / d  # out of the arch
        if i == len(path) - 1:
            out = (0.0, 1.0)
        k = (z - 0.752) / (1.005 - 0.752)
        x0, x1 = 2.483 + 0.019 * k, 2.484 + 0.165 - 0.075 * k
        thick, r = 0.022 - 0.006 * k, 0.008
        ring_ = []
        for x, t in ((x0 + r, thick), (x1 - r, thick), (x1, thick - r), (x1, r - thick), (x1 - r, -thick), (x0 + r, -thick), (x0, r - thick), (x0, thick - r), (x0 + r, thick)):
            ring_.append((x, max(a + out[0] * t, 0.0), z + out[1] * t))
        if i == 0:  # its foot runs out into the bulkhead
            flare = [(x + (0.022 if x > (x0 + x1) / 2 else 0.0), a + (0.009 if a > path[0][0] else -0.009)) for x, a, z in ring_]
            sunk = [(x, a, form.upper(max(x, 2.48), form.share(max(x, 2.48), a))[1] - 0.008) for x, a in flare]
            # (Under the cover a web carries it to the bulkhead.)
            rings += [[(x0 + (x - x0) * 0.15, path[0][0] + (a - path[0][0]) * 0.4, 0.56) for x, a, _ in sunk], sunk]
            ring_ = [(x + (0.006 if x > (x0 + x1) / 2 else 0.0), a, z + 0.012) for x, a, z in ring_]
        rings.append(ring_)
    sheet(mesh, rings, "Paint", out=-1)


# --- Sidepods and floor ----------------------------------------------------------------------


def pod_places():
    """The pod's outline (x, a), its direction out, the tub's station for each of its places."""
    n = len(form.POD)
    along = [form.Spline([(i, p[k]) for i, p in enumerate(form.POD)]) for k in range(3)]
    ts = [0, 1, 2, 3, 3.5, 4, 4.5, 5, 5.5, 6, 7, *range(8, n)]
    out = []
    for t in ts:
        x, a, at = (f(t) for f in along)
        dx, da = (f(min(t + 0.05, n - 1)) - f(max(t - 0.05, 0)) for f in along[:2])
        d = math.hypot(dx, da)
        out.append((x, a, (-da / d, dx / d), at, t))
    return out


def sidepods(pieces):
    mesh = pieces.mesh("Shell")
    top, wall = [], []
    for x, a, n, at, t in pod_places():
        edge, inner = form.pod_edge(x), form.POD_TOP(at)
        r = min(0.018, 0.32 * (edge - FLOOR))
        if t <= form.INLET:
            r = 0.014
        q = [(x - n[0] * r * (1 - math.cos(f)), a - n[1] * r * (1 - math.cos(f)), edge - r + r * math.sin(f)) for f in (0.0, math.pi / 6, math.pi / 3, math.pi / 2)]
        i = (at, form.side(at, inner) - 0.002, inner)
        e = q[-1]
        rows = [tuple(e[k] + (i[k] - e[k]) * w for k in (0, 1)) + (edge + (inner - edge) * (1 - (1 - w) ** 1.15),) for w in (0.16, 0.40, 0.70, 1.0)]
        top.append(q + rows)
        # The wall: leaning in a little towards the floor, tucked under at its foot.
        foot = FLOOR + 0.012
        high = edge - r - foot
        wall.append([(x - n[0] * d, a - n[1] * d, foot + high * k) for d, k in ((0.022, 0.0), (0.008, 0.10), (0.004, 0.45), (0.0, 1.0))])
    sheet(mesh, top, "Paint", "Trim")
    first = next(k for k, p in enumerate(pod_places()) if p[4] >= form.INLET)
    sheet(mesh, wall[first:], "Paint", "Trim")
    # The inlet: the lip's underside and the duct's outer wall, dark, back to the radiator.
    lip = [t[0] for t in top[: first + 1]]
    under = [(x + 0.012, a - 0.006, z - 0.004) for x, a, z in lip]
    sheet(mesh, [lip, under], "Paint")
    sheet(mesh, [under, [(x + 0.62, a, 0.33) for x, a, z in under]], "Trim")
    x, a, _ = lip[-1]
    post = [(x + 0.022, a - 0.008, FLOOR + 0.012), (x + 0.002, a - 0.004, FLOOR + 0.035), wall[first][2], wall[first][3]]
    side = [(x + 0.022, a - 0.018, z) for _, _, z in post]
    sheet(mesh, [side, wall[first]], "Paint")
    sheet(mesh, [[(x + 0.64, a - 0.002, z) for _, _, z in post], side], "Trim")


def floor(pieces):
    """The flat floor: a tongue under the driver's legs, out to the pods' edge and straight back to
    the rear wheels, narrow under the gearbox."""
    mesh = pieces.mesh("Shell")
    outline = [(1.20, 0.05), (1.24, 0.10), (1.34, 0.15), (1.50, 0.205), (1.55, 0.300), (1.56, 0.470), (1.605, 0.560), (1.68, 0.618), (1.80, 0.650), (2.00, 0.660), (3.28, 0.660), (3.335, 0.640), (3.345, 0.600), (3.36, 0.150), (3.50, 0.146), (3.65, 0.142), (3.80, 0.136), (3.94, 0.130)]
    low, high = FLOOR, FLOOR + 0.013
    under = lambda x: form.tunnel(x) + (0.013 if x > 3.4 else 0.0)  # noqa: E731  (over the diffuser)
    for tone, z, out in (("Trim", 0.013, -1), ("Dark", 0.0, 1)):
        sheet(mesh, [[(x, 0.0, under(x) + z), (x, a, under(x) + z)] for x, a in outline], tone, out=out)
    sheet(mesh, [[(x, a, under(x)), (x, a, under(x) + 0.013)] for x, a in outline], "Dark")
    x, a = outline[0]
    sheet(mesh, [[(x, 0.0, low), (x, 0.0, high)], [(x, a, low), (x, a, high)]], "Dark")


# --- Solids ----------------------------------------------------------------------------------


def solid(mesh, rings, tone):
    """`Mesh.solid`, turned to face out by the room it takes (`car.solid` goes by one face and the
    middle: wrong for a hollowed, thin or bent part)."""
    rings = [[Vector(p) for p in r] for r in rings]
    o, room = rings[0][0], 0.0
    for a, b in zip(rings, rings[1:]):
        for i in range(len(a)):
            j = (i + 1) % len(a)
            for p, q, r in ((a[i], a[j], b[j]), (a[i], b[j], b[i])):
                room += (p - o).dot((q - o).cross(r - o))
    for ring_, way in ((rings[0], -1), (rings[-1], 1)):
        for p, q in zip(ring_[1:], ring_[2:]):
            room += way * (ring_[0] - o).dot((p - o).cross(q - o))
    if room < 0:
        rings = [r[::-1] for r in rings]
    mesh.solid(rings, tone)


def tube(mesh, points, r, tone, n=6):
    """A round bar along `points` (building coordinates), `r` thick at each."""
    points = [Vector(p) for p in points]
    rs = r if isinstance(r, (list, tuple)) else [r] * len(points)
    up = Vector((0.0, 0.0, 1.0))
    rings = []
    for i, p in enumerate(points):
        d = (points[min(i + 1, len(points) - 1)] - points[max(i - 1, 0)]).normalized()
        u = d.cross(up if abs(d.z) < 0.9 else Vector((1.0, 0.0, 0.0))).normalized()
        v = d.cross(u)
        rings.append([P(*(p + (u * math.cos(t) + v * math.sin(t)) * rs[i])) for t in (2 * math.pi * k / n for k in range(n))])
    solid(mesh, rings, tone)


def foil(chord, thick, camber, n=5):
    """A wing's section upside down (it presses down), from the leading edge at (0, 0): (along, up),
    its hollow side up; the trailing edge `camber` above the chord's middle."""
    top, low = [], []
    for i in range(n + 1):
        t = (1 - math.cos(math.pi * i / n)) / 2
        half = thick * (1.48 * math.sqrt(t) - 0.63 * t - 1.76 * t**2 + 1.42 * t**3 - 0.42 * t**4)
        bend = -camber * 4 * t * (1 - t)
        top.append((t * chord, bend + half * 0.75))
        low.append((t * chord, bend - half * 1.25))
    return top[::-1] + low[1:-1]


def turned(section, angle):
    c, s = math.cos(angle), math.sin(angle)
    return [(x * c - z * s, x * s + z * c) for x, z in section]


def wing(mesh, places, tone="Paint"):
    """A wing through `places`: (a, x, z, section)."""
    solid(mesh, [[P(x + dx, a, z + dz) for dx, dz in s] for a, x, z, s in places], tone)


def plate(mesh, a, outline, thick, tone="Paint", lean=0.0):
    """A plate across the car at `a`: `outline` (x, z), its edges a little rounded off."""
    middle = [sum(p[k] for p in outline) / len(outline) for k in (0, 1)]
    rings = []
    for d, k in ((-0.5, 0.988), (-0.25, 1.0), (0.25, 1.0), (0.5, 0.988)):
        rings.append([P(middle[0] + (x - middle[0]) * k, a + d * thick + lean * (z - middle[1]), middle[1] + (z - middle[1]) * k) for x, z in outline])
    solid(mesh, rings, tone)


def bolts(mesh, a, places, side, r=0.008, tone="Dark"):
    for x, z in places:
        rings = [[P(x + r * k * math.cos(t), a + side * d, z + r * k * math.sin(t)) for t in (math.pi * i / 3 for i in range(6))] for d, k in ((-0.002, 1.0), (0.003, 0.7))]
        solid(mesh, rings, tone)


def front_wing(pieces):
    """The front wing: the main plane drops from the nose's flanks to the ground and runs out flat to
    the endplates, a flap over its outer half."""
    mesh = pieces.mesh("FrontLip")
    span = 0.652
    places = []
    for a, x, z, chord in ((0.055, 0.148, 0.224, 0.300), (0.150, 0.120, 0.186, 0.310), (0.300, 0.080, 0.126, 0.325), (0.335, 0.072, 0.115, 0.325), (0.375, 0.062, 0.112, 0.325), (span, 0.035, 0.112, 0.325)):
        places.append((a, x, z, turned(foil(chord, 0.034, 0.014), 0.075)))
    wing(mesh, places)
    flap = turned(foil(0.175, 0.022, 0.014), 0.42)
    wing(mesh, [(a, x, 0.168, flap) for a, x in ((0.362, 0.352), (0.50, 0.342), (span, 0.332))])
    plate(mesh, 0.360, [(0.300, 0.128), (0.500, 0.150), (0.545, 0.262), (0.500, 0.268), (0.350, 0.200)], 0.007)
    outline = [(-0.020, 0.090), (0.560, 0.086), (0.568, 0.094), (0.568, 0.322), (0.556, 0.334), (0.452, 0.334), (0.405, 0.300), (0.350, 0.262), (0.260, 0.224), (0.140, 0.190), (0.040, 0.165), (-0.010, 0.146), (-0.028, 0.120)]
    plate(mesh, span + 0.004, outline, 0.009)
    bolts(mesh, span + 0.0085, [(0.030, 0.120), (0.095, 0.128), (0.230, 0.136), (0.330, 0.180), (0.480, 0.262)], 1)


def rear_wing(pieces):
    """The rear wing: two elements high between the endplates, the beam low between them on two
    plates off the gearbox."""
    mesh = pieces.mesh("RearWing")
    span = 0.470
    for x, z, section in (
        (3.930, 0.800, turned(foil(0.200, 0.028, 0.020), 0.16)),
        (4.112, 0.851, turned(foil(0.115, 0.018, 0.014), 0.62)),
        (3.945, 0.492, turned(foil(0.190, 0.026, 0.016), 0.10)),
    ):
        wing(mesh, [(a, x, z, section) for a in (0.0, span / 2, span)])
    outline = [(3.900, 0.440), (3.925, 0.415), (4.150, 0.405), (4.190, 0.425), (4.203, 0.465), (4.203, 0.905), (4.180, 0.925), (3.945, 0.925), (3.910, 0.905), (3.900, 0.875)]
    plate(mesh, span + 0.004, outline, 0.010)
    bolts(mesh, span + 0.009, [(3.965, 0.812), (4.035, 0.850), (4.145, 0.880), (3.975, 0.488), (4.035, 0.494), (4.095, 0.500)], 1)
    # A thin rib holds the two elements' gap in the middle.
    plate(pieces.whole("RearWing"), 0.0, [(3.950, 0.785), (4.050, 0.782), (4.130, 0.822), (4.205, 0.905), (4.170, 0.915), (4.080, 0.866), (3.940, 0.818)], 0.006, "Metal")
    plate(mesh, 0.047, [(3.935, 0.285), (4.105, 0.215), (4.130, 0.240), (4.125, 0.495), (3.955, 0.485)], 0.007, "Metal")


def diffuser(pieces):
    """The diffuser: from the floor's end up between the rear wheels, fences down it, a tall one at
    each side."""
    mesh = pieces.mesh("Diffuser")
    (x0, x1, z1), height = form.DIFFUSER, form.tunnel
    xs = np.linspace(x0, x1, 6)
    for z, tone, out in ((0.0, "Dark", 1), (0.012, "Trim", -1)):
        sheet(mesh, [[(x, a, height(x) + z) for a in (0.0, 0.36)] for x in xs], tone, out=out)
    sheet(mesh, [[(x1, 0.0, z1), (x1, 0.0, z1 + 0.012)], [(x1, 0.36, z1), (x1, 0.36, z1 + 0.012)]], "Dark", out=-1)
    fence = [(x, height(x) + 0.030) for x in xs[::-1]] + [(x0 + 0.05, FLOOR - 0.004), (x1 - 0.10, FLOOR + 0.020), (x1 + 0.010, FLOOR + 0.055)]
    plate(mesh, 0.362, fence, 0.008, "Trim")
    for a in (0.12, 0.24):
        plate(mesh, a, [(x, height(x) + 0.002) for x in xs[::-1]] + [(x0 + 0.10, FLOOR + 0.002), (x1 - 0.12, FLOOR + 0.045), (x1, FLOOR + 0.085)], 0.006, "Dark")


def gearbox(pieces):
    """The gearbox's end and the crash box, and on a stalk the rain light in its fairing."""
    mesh = pieces.mesh("Shell")
    xs = [(3.80, 0.095, 0.165, 0.352), (3.98, 0.085, 0.170, 0.345), (4.10, 0.070, 0.180, 0.330), (4.165, 0.060, 0.190, 0.315)]
    rings = [[(x, 0.0, z0), (x, w - 0.02, z0), (x, w, z0 + 0.02), (x, w, z1 - 0.02), (x, w - 0.02, z1), (x, 0.0, z1)] for x, w, z0, z1 in xs]
    sheet(mesh, rings, "Trim")
    x, w, z0, z1 = xs[-1]
    end = [(x, 0.0, z1), (x, w - 0.02, z1), (x, w, z1 - 0.02), (x, w, z0 + 0.02), (x, w - 0.02, z0), (x, 0.0, z0)]
    for p, q in zip(end, end[1:]):
        tri(mesh, [(x, 0.0, 0.25), q, p], "Trim")
    whole = pieces.whole("Shell")
    # (Of its own, not off the beam: the car runs without its wing too.)
    stalk = [(3.990, 0.320), (4.040, 0.320), (4.075, 0.520), (4.030, 0.520)]
    solid(whole, [[P(px, a, pz) for px, pz in stalk] for a in (-0.009, 0.009)], "Trim")
    # The fairing: rounded in front, flat behind, the light set into it.
    rows = []
    for x, w, h in ((3.990, 0.006, 0.010), (4.000, 0.026, 0.040), (4.022, 0.040, 0.066), (4.060, 0.049, 0.084), (4.118, 0.052, 0.090)):
        rows.append([(x, 0.0, 0.512), (x, w, 0.512), (x, w, 0.512 + h * 0.62), (x, w * 0.86, 0.512 + h * 0.88), (x, w * 0.5, 0.512 + h), (x, 0.0, 0.512 + h)])
    sheet(mesh, rows, "Paint")
    for p, q in zip(rows[0], rows[0][1:]):
        tri(mesh, [(rows[0][0][0], 0.0, 0.516), q, p], "Paint")
    rim = rows[-1]
    middle = np.array((4.118, 0.0, 0.556))
    lip = [tuple(np.array(p) + (middle - p) * 0.10) if p[1] > 0 else (p[0], 0.0, p[2] + (middle[2] - p[2]) * 0.10) for p in rim]
    sheet(mesh, [rim, lip], "Dark")
    sunk = [(x - 0.012, a, z) for x, a, z in lip]
    sheet(mesh, [lip, sunk], "Dark")
    for p, q in zip(sunk, sunk[1:]):
        tri(mesh, [(4.106, 0.0, 0.556), p, q], "Dark")
    # Its lenses: the lower half burns with the car's lights and brightens braking (its upper bars
    # are the indicators too), the upper is the rain light proper; each two bars of prisms, standing
    # out in the middle.
    for z0, z1, tone in ((0.523, 0.537, "TailBrake"), (0.540, 0.554, "TailTurn"), (0.557, 0.571, "RearFog"), (0.574, 0.588, "RearFog")):
        for a0, a1 in ((0.002, 0.0205), (0.0235, 0.041)):
            a1 = min(a1, 0.034) if z1 > 0.58 else a1
            m = ((a0 + a1) / 2, (z0 + z1) / 2)
            corners = [(a0, z0), (a1, z0), (a1, z1), (a0, z1)]
            for (a, z), (b, y) in zip(corners, corners[1:] + corners[:1]):
                tri(mesh, [(4.1125, *m), (4.110, b, y), (4.110, a, z)][::-1], tone)
    # The reversing lamp, small, in the crash box's end.
    sheet(mesh, [[(4.1665, a, z) for a in (0.0, 0.026)] for z in (0.256, 0.240)], "Dark")
    sheet(mesh, [[(4.168, a, z) for a in (0.002, 0.022)] for z in (0.253, 0.243)], "ReverseLamp")


def mirrors(pieces):
    pod = ((0.0965, 0.05, 0.05), (0.091, 0.38, 0.36), (0.077, 0.70, 0.68), (0.050, 0.95, 0.94), (0.020, 1.08, 1.12), (0.004, 1.09, 1.14))
    at = (1.700, 0.328, 0.684)
    root = form.upper(1.64, form.share(1.64, 0.235))[1] - 0.006
    foot = ((1.640, 0.215, root - 0.004, 0.018, 0.012), (1.641, 0.240, root + 0.003, 0.014, 0.009))
    for side in (-1, 1):
        car.door_mirror(pieces, P, side, EYE, at, (0.060, 0.028), CONVEX[0], (3.6, 0.70), pod, foot, 3.0, "Paint", 14)
        mesh = pieces.whole("Mirror.L" if side < 0 else "Mirror.R")
        tube(mesh, [(px, side * a, z) for px, a, z in ((1.641, 0.225, root), (1.650, 0.268, root + 0.016), (1.660, 0.300, root + 0.030), (1.668, 0.318, root + 0.048), (1.672, 0.323, 0.672))], 0.0075, "Dark")


# --- Suspension ------------------------------------------------------------------------------

# Where the game's wishbones end (`ArmGeometry::default`, moved to each axle's track and wheel in
# `CarSetup::new`; `ARM_SPREAD` in `visuals.rs`): from the wheel's middle, in and up.
PIVOTS = dict(lower=(-0.54, -0.13), upper=(-0.42, 0.12), spring=(-0.29, 0.29))
# (The outer ends are the knuckles' `joints`, `catalogue/skerry/knuckle/`.)
JOINTS = (dict(lower_ball=(-0.055, -0.10), upper_ball=(-0.06, 0.10)), dict(lower_ball=(-0.06, -0.10), upper_ball=(-0.06, 0.10)))
SPREAD = 0.18
BESIDE = (0.0, 0.095)  # how far behind the axle its dampers stand (their files' `beside`)


def pivot(axle, name):
    out, up = {**PIVOTS, **JOINTS[axle]}[name]
    return TRACK[axle] / 2 + out, RADIUS[axle] + up


def suspension(pieces, lay):
    """What carries the game's suspension to the body: each wishbone's legs go on in their own line
    from where the game's end to the tub, through a dark slot in it, and an outrigger holds each
    coilover's top. (They don't move: the game's pivots are fixed to the body too.)"""
    mesh = pieces.mesh("Shell")
    for axle, x in enumerate(AXLES):
        tail = axle == 1
        ends = []
        for arm in ("lower", "upper"):
            (a0, z0), (a1, z1) = pivot(axle, arm), pivot(axle, arm + "_ball")
            for way in (-1, 1):
                line = lambda t: (x + way * SPREAD * t, a1 + (a0 - a1) * t, z1 + (z0 - z1) * t)  # noqa: E731, B023
                ends.append((line, 0.0135))
        top, foot = pivot(axle, "spring"), (0.12, 0.47 if axle == 0 else 0.44)
        ends.append((lambda t, x=x, axle=axle, top=top, foot=foot: (x + BESIDE[axle] + 0.02 * (t - 1), top[0] + (foot[0] - top[0]) * (t - 1), top[1] + (foot[1] - top[1]) * (t - 1)), 0.015))
        for line, r in ends:
            t = 1.0
            while t < 2.6:
                px, a, z = line(t)
                if a <= form.side(px, min(max(z, 0.13), form.top(px, tail) - 0.02), tail) + 0.002:
                    break
                t += 0.004
            # (Hardly into the tail: the exhaust runs there.)
            tube(mesh, [line(0.985), line(t + (0.03 if tail else 0.10))], r, "Metal")
            lay.oval(line(t), 0.034, 0.024)


def preview_arms(pieces):
    """What the game draws of the suspension (bars and coilovers), for pictures."""
    mesh = pieces.mesh("Shell")
    for axle, x in enumerate(AXLES):
        for arm in ("lower", "upper"):
            p, b = pivot(axle, arm), pivot(axle, arm + "_ball")
            for way in (-1, 1):
                tube(mesh, [(x + way * SPREAD, *p), (x, *b)], 0.0165, "Metal", 4)
        tube(mesh, [(x, *pivot(axle, "lower_ball")), (x, *pivot(axle, "upper_ball"))], 0.026, "Metal", 4)
        (a0, z0), (a1, z1) = pivot(axle, "lower"), pivot(axle, "lower_ball")
        foot, top = Vector((x + BESIDE[axle], a0 + 0.7 * (a1 - a0), z0 + 0.7 * (z1 - z0))), Vector((x + BESIDE[axle], *pivot(axle, "spring")))
        tube(mesh, [foot, foot.lerp(top, 0.5)], 0.022, "Dark", 8)
        tube(mesh, [foot.lerp(top, 0.5), top], 0.010, "Metal", 6)
        for k in range(7):
            m = foot.lerp(top, 0.34 + 0.085 * k)
            tube(mesh, [m, m + (top - foot).normalized() * 0.013], 0.034, "TailLamp", 8)


# --- Lines and patches on the sheets ---------------------------------------------------------


class Lay:
    """Lays details on the sheets as they were meshed."""

    def __init__(self, pieces):
        self.pieces = pieces
        self.trees = {}

    def tree(self, name):
        if name not in self.trees:
            self.trees[name] = self.pieces.bvh([name])
        return self.trees[name]

    def near(self, name, p):
        """The nearest place on a piece to a place, and the way out there."""
        hit, normal, _, _ = self.tree(name).find_nearest(Vector(P(*p)))
        return hit, normal

    def owner(self, p):
        return min(("Shell", "FrontBumper", "Bonnet"), key=lambda n: self.tree(n).find_nearest(Vector(P(*p)))[3])

    def faces(self, mesh, points, normal, tone):
        points = [tuple(p) for p in points]
        if car.normal(points).dot(normal) < 0:
            points.reverse()
        mesh.face(points, tone)

    def line(self, name, places, width=0.005, tone="Dark", lift=0.003, on=None, step=0.03):
        """A thin line along `places` on the piece `on` (else `name`, whose mesh it joins)."""
        on = on or name
        # (Between them too: a line has to follow the sheet's bends.)
        places = [np.array(p, float) for p in places]
        fine = [places[0]]
        for p, q in zip(places, places[1:]):
            n = max(1, round(float(np.linalg.norm(q - p)) / step))
            fine += [p + (q - p) * k / n for k in range(1, n + 1)]
        found = [self.near(on, p) for p in fine]
        rows = []
        for i, (p, n) in enumerate(found):
            along = (found[min(i + 1, len(found) - 1)][0] - found[max(i - 1, 0)][0]).normalized()
            across = n.cross(along).normalized() * width / 2
            row = []
            for q in (p - across, p + across):
                hit, m, _, _ = self.tree(on).find_nearest(q)
                q = hit + m * lift
                q.x = max(q.x, 0.0)
                row.append(q)
            rows.append((row, n))
        mesh = self.pieces.mesh(name)
        for (r, n), (s, _) in zip(rows, rows[1:]):
            self.faces(mesh, [r[0], r[1], s[1], s[0]], n, tone)

    def oval(self, p, long, high, tone="Dark", lift=0.002, n=10):
        """An oval patch round `p` on the piece nearest it, `long` along the car."""
        name = self.owner(p)
        c, normal = self.near(name, p)
        u = Vector((0.0, 1.0, 0.0))
        u = (u - normal * u.dot(normal)).normalized()
        v = normal.cross(u)
        points = []
        for i in range(n):
            t = 2 * math.pi * i / n
            q = c + u * long * math.cos(t) + v * high * math.sin(t)
            hit, m, _, _ = self.tree(name).find_nearest(q)
            points.append(hit + m * lift)
        for i in range(n):
            self.faces(self.pieces.mesh(name), [c + normal * lift, points[i], points[(i + 1) % n]], normal, tone)


    def duct(self, name, x, z, long, high):
        """A sunk inlet's mouth: narrow in front, wide behind, a lip along its end."""
        shape = [(0.0, 0.02), (0.25, 0.11), (0.45, 0.23), (0.62, 0.38), (0.80, 0.48), (1.0, 0.50)]
        tail = lambda px: px > form.STEP  # noqa: E731
        on = lambda px, pz: self.near(name, (px, form.side(px, pz, tail(px)), pz))  # noqa: E731
        mesh = self.pieces.mesh(name)
        rows = []
        for k, h in shape:
            px = x + long * k
            rows.append([on(px, z + high * h * w) for w in (-1, 0, 1)])
        for k, (r, q) in enumerate(zip(rows, rows[1:])):
            for i in (0, 1):
                n = r[i][1]
                self.faces(mesh, [p + m * 0.002 for p, m in (r[i], r[i + 1], q[i + 1], q[i])], n, "Inside" if k < 3 else "Dark")
        lip = [p for p, _ in rows[-1]]
        n = rows[-1][1][1]
        front = [p + n * 0.007 for p in lip]
        back = [on(x + long + 0.03, z + high * w * 0.5)[0] + n * 0.0005 for w in (-1, 0, 1)]
        for i in (0, 1):
            self.faces(mesh, [front[i], front[i + 1], back[i + 1], back[i]], n, "Paint")
            self.faces(mesh, [lip[i], lip[i + 1], front[i + 1], front[i]], Vector((0.0, 1.0, 0.0)), "Dark")


def seams(pieces, lay):
    grid = [ring(x, "tub") for x in TUB]
    lid = TUB.index(LID_END)
    # Round the nose, up to its lid; along the lid; over the scuttle.
    lay.line("Shell", ring(NOSE_SEAM, "tub")[: LID + 1])
    lay.line("Shell", [r[LID] for r in grid[: lid + 1]])
    lay.line("Shell", grid[lid][LID:])
    # Forwards along the lid's line, and round over the nose's top.
    _, a, z0 = ring(NOSE_SEAM, "tub")[LID]
    path = []
    front, high = 0.300, form.top(0.300)
    for k in (0.0, 0.12, 0.25, 0.38, 0.50, 0.61, 0.71, 0.80, 0.87, 0.93, 0.97, 0.99, 1.0):
        x = NOSE_SEAM + (front - NOSE_SEAM) * k
        z = z0 + (high - z0) * k**1.5
        path.append((x, form.side(x, min(z, form.top(x))) if k < 1 else 0.0, z))
    lay.line("FrontBumper", path)
    # The engine cover's front edge, and its foot along the tub's side.
    lay.line("Shell", ring(2.48, "tub")[2:])
    # The panels in the tub's side beside the driver and in the engine cover's.
    lay.line("Bonnet", [ring(x, "spine")[LID - 1] for x in SPINE] + [ring(x, "tail")[LID - 1] for x in TAIL[1:]])


def louvres(pieces, lay):
    """The spine's louvres: dark slots, each behind a lip that stands a little proud."""
    mesh = pieces.mesh("Bonnet")
    up = lambda x: form.top(x) + 0.004  # noqa: E731
    for x in (2.985, 3.040, 3.095, 3.150, 3.205):
        half = 0.052 - 0.010 * (x - 2.985) / 0.22
        lip = 0.006
        a, b, c = x, x + 0.030, x + 0.050
        sheet(mesh, [[(a, half, up(a) - 0.001), (a, 0.0, up(a) + 0.001)], [(b, half, up(b) + lip), (b, 0.0, up(b) + lip)]], "Paint")
        tri(mesh, [(a, half, up(a) - 0.001), (b, half, up(b) + lip), (b, half, up(b) - 0.003)], "Paint")
        sheet(mesh, [[(b, half, up(b) + lip), (b, 0.0, up(b) + lip)], [(b, half, up(b) - 0.001), (b, 0.0, up(b) - 0.001)]], "Dark")
        sheet(mesh, [[(b, half, up(b) + 0.0015), (b, 0.0, up(b) + 0.002)], [(c, half, up(c) + 0.0015), (c, 0.0, up(c) + 0.002)]], "Dark")


def scoop(pieces):
    """The engine's intake: a low scoop on the spine under the roll hoop."""
    mesh = pieces.mesh("Bonnet")
    rows = []
    for x, w, h in ((2.600, 0.070, 0.041), (2.606, 0.074, 0.045), (2.660, 0.077, 0.043), (2.740, 0.076, 0.034), (2.830, 0.068, 0.019), (2.910, 0.052, 0.005), (2.960, 0.034, -0.005)):
        z = form.top(x) - 0.004
        rows.append([(x, w + 0.012, z), (x, w, z + h * 0.45 + 0.002), (x, w * 0.86, z + h * 0.80 + 0.003), (x, w * 0.55, z + h * 0.97 + 0.004), (x, 0.0, z + h + 0.004)])
    sheet(mesh, rows, "Paint", "Inside")
    mouth = rows[0]
    inner = [(x + 0.004, a * 0.88, z - 0.006 * (i > 0)) for i, (x, a, z) in enumerate(mouth)]
    sheet(mesh, [inner, mouth], "Paint")
    sheet(mesh, [[(x + 0.10, a * 0.8, z - 0.004) for x, a, z in inner], inner], "Dark")
    back = [(2.70, a, z) for _, a, z in inner]
    for p, q in zip(back, back[1:]):
        tri(mesh, [(2.70, 0.0, form.top(2.70)), p, q][::-1], "Dark")


def details(pieces, lay):
    # The drive shafts' holes in the tail, the fuel's cap, the tow loop's slot, the pods' fasteners.
    lay.oval((AXLES[1], form.side(AXLES[1], RADIUS[1], True), RADIUS[1]), 0.048, 0.042)
    lay.oval((2.400, form.side(2.400, 0.60), 0.60), 0.028, 0.028, "Trim", 0.002)
    lay.oval((2.400, form.side(2.400, 0.60), 0.60), 0.019, 0.019, "Metal", 0.004)
    # The ducts in the engine cover's flanks.
    for x, z, long, high in ((2.560, 0.534, 0.200, 0.072), (3.120, 0.530, 0.120, 0.052)):
        lay.duct("Bonnet", x, z, long, high)
    lay.oval((0.105, 0.05, form.top(0.105)), 0.014, 0.009)


PARTS = (core, cockpit, screen, hoop, sidepods, floor, front_wing, rear_wing, diffuser, gearbox, scoop, mirrors)
LAID = (seams, louvres, details, suspension)


def build(arms=False):
    car.reset()
    pieces = car.Pieces()
    for part in PARTS[:1] + PARTS[4:5]:
        part(pieces)
    lay = Lay(pieces)
    for name in ("Shell", "FrontBumper", "Bonnet"):
        lay.tree(name)  # (the sheets alone)
    for part in PARTS[1:4] + PARTS[5:]:
        part(pieces)
    for part in LAID:
        part(pieces, lay)
    if arms:
        preview_arms(pieces)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    if args["grid"] != 1:
        sys.exit("the skerry has no sheet to mesh finer: --grid isn't for it")
    build(bool(args.get("arms")))
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], smooth=SMOOTH)
