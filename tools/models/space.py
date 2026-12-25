#!/usr/bin/env python3
"""Measures the room in and under a car's body off its model, for the server's check of what fits
(`src/geometry/fit.rs`): writes catalogue/<car>/space.ron. Run it again when a body model changes
(the test `every_space_is_its_models` says so), from the repo's root, in the dev shell:

    python3 -I tools/models/space.py [car...]        (all of them without one)

Measured: the wheel wells and the wings' lips over the wheels (stock, and the wide pieces' where the
car has them), the firewall (a rear engine's bulkhead), the undersides of the bonnet
or engine lid and of the bodywork beside it, the floor from below, the front bumper's openings,
the wing's feet, and the edges parts from other makers go on (`edges`: the front bumper's lower lip,
its corners where canards go, the rear bumper's lower edge, the wheel arches). What a body model hasn't got is stated in `CARS`, placed by what's measured: the
tunnel, the steering rack, the front subframe's crossmember; the strut towers stand on the wells,
the rails run along their inner faces. (The radiator's support and the crash bar are the chassis'
file's: `src/geometry/cooling.rs`.)

The frame is the model's: x right, y up, z back, the origin on the ground between the axles."""
import copy
import math
import os
import re
import sys

MODELS = "src/catalogue/models"
CATALOGUE = "catalogue"
# The model's tones (`car.TONES`).
INSIDE, DARK, METAL, TRIM, CARPET = 1, 2, 6, 7, 8
ADD_ONS = {"RearWing", "RearSpoiler", "FrontLip", "Diffuser", "SideSkirt.L", "SideSkirt.R",
           "WideFender.L", "WideFender.R", "RearFlare.L", "RearFlare.R"}
# A hot version's bumpers, measured as the plain ones are, as parts of their own (".sport").
SPORT = {"SportFrontBumper", "SportRearBumper"}

# What the models haven't got (m).
# engine: where the bay is. rack: the steering rack's middle behind the front axle and over the
# floor. crossmember: the front subframe's from, to behind the front axle, and its height over the
# floor. tunnel: from the firewall back, how far, half its width and its height over the floor.
ACROSS = dict(engine="front", rack=(0.17, 0.2), crossmember=(0.16, 0.28, 0.06), tunnel=[])
ALONG = dict(engine="front", rack=(-0.15, 0.13), crossmember=(-0.1, 0.04, 0.08),
             tunnel=[(0.5, 0.14, 0.42), (9.0, 0.09, 0.27)])
# (tips: where the tailpipes come out through a rear apron made for them, across and up; else they
# come out under the rear bumper's lower edge. sides: where a car's side pipes come out of the right
# sill, and which way they point. loose: tones of the shell that are no wall of the bay:
# the Skerry's suspension; stands: the tone of the wing's stands, if not dark; heads: how far back
# from the bulkhead and how high up a formula car's flanks and pods' tops are left out: a flat six's
# heads and turbos, which goes in too, stand out through them. 0 measures all of it, for laying the
# pipes of its own engines.)
CARS = {
    "vireo": ACROSS,
    "tessel": ACROSS,
    "aldine": ACROSS,
    "bothy": dict(ACROSS, tunnel=[(9.0, 0.08, 0.21)]),
    "pipit": dict(ACROSS, tips=(0.495, 0.278)),
    "merrow": dict(ALONG, sides=((0.912, 0.188, 0.711), (0.936, 0.0, 0.351))),
    "harlow": dict(ALONG, tips=(0.59, 0.305)),
    "corwin": ALONG,
    "linnet": dict(ALONG, tips=(0.475, 0.245)),
    "shrike": dict(engine="rear", rack=(-0.12, 0.12), crossmember=(-0.08, 0.08, 0.07),
                   tunnel=[(9.0, 0.17, 0.42)]),
    "skerry": dict(engine="middle", rack=(-0.08, 0.2), crossmember=None, tunnel=[],
                   loose={METAL}, stands=METAL, heads=(0.51, 0.44)),
}
# How near the bonnet and the walls anything may come: an engine rocks on its mounts.
MARGIN = 0.01
# How high a strut tower stands over its well at most, and how far it stays under the bonnet.
TOWER, UNDER_BONNET = 0.18, 0.03


class Model:
    def __init__(self, path, loose=()):
        text = open(path, "rb").read()
        self.fingerprint = 0xCBF29CE484222325
        for byte in text:
            self.fingerprint = ((self.fingerprint ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
        self.faces = []  # (piece, tone, corners)
        piece, corners = None, []
        for line in text.decode().splitlines():
            words = line.split()
            if words and words[0] == "piece":
                piece, corners = line[6:].strip(), []
            elif words and words[0] == "v":
                corners.append(tuple(int(w) / 1000 for w in words[1:]))
            elif words and words[0] == "t":
                self.faces.append((piece, int(words[4]), [corners[int(w)] for w in words[1:4]]))
        self.sport = [face for face in self.faces if face[0] in SPORT]
        self.faces = [face for face in self.faces if face[0] not in SPORT]
        self.body = [face for face in self.faces if face[0] not in ADD_ONS and face[1] not in loose]
        # The body's faces by which way a ray goes: x, y or z.
        self.sorted = {axis: self.table(axis) for axis in range(3)}

    def hot(self):
        """The model with the hot version's bumpers in the plain ones' place."""
        out = copy.copy(self)
        faces = [face for face in self.faces if "Sport" + face[0] not in SPORT]
        out.faces = faces + [(piece[len("Sport"):], tone, c) for piece, tone, c in self.sport]
        out.body = [face for face in out.faces if face[0] not in ADD_ONS]
        out.sorted = {axis: out.table(axis) for axis in range(3)}
        return out

    def table(self, axis):
        """Every face with its box across `axis`, for rays along it."""
        u, v = [k for k in range(3) if k != axis]
        out = []
        for piece, tone, c in self.body:
            us, vs = [p[u] for p in c], [p[v] for p in c]
            out.append((min(us), max(us), min(vs), max(vs), piece, tone, c))
        return out

    def ray(self, axis, sign, start, across, level=False):
        """The nearest face from `start` along `axis` (`sign` its way) at `across` (the other two
        axes): how far along it is, its piece. `level`: only the ones more across it than along."""
        u, v = [k for k in range(3) if k != axis]
        a, b = across
        best = None
        for u0, u1, v0, v1, piece, tone, (p, q, r) in self.sorted[axis]:
            if not (u0 <= a <= u1 and v0 <= b <= v1):
                continue
            area = (q[u] - p[u]) * (r[v] - p[v]) - (q[v] - p[v]) * (r[u] - p[u])
            if abs(area) < 1e-9:
                continue
            s = ((a - p[u]) * (r[v] - p[v]) - (b - p[v]) * (r[u] - p[u])) / area
            t = ((q[u] - p[u]) * (b - p[v]) - (q[v] - p[v]) * (a - p[u])) / area
            if s < -1e-6 or t < -1e-6 or s + t > 1 + 1e-6:
                continue
            if level and abs(normal((p, q, r))[axis]) < 0.6:
                continue
            at = p[axis] + s * (q[axis] - p[axis]) + t * (r[axis] - p[axis])
            if sign * (at - start) > 0 and (best is None or sign * (at - best[0]) < 0):
                best = (at, piece)
        return best

    def lip(self, pieces, axle, track):
        """How far out the lip of the wing over the wheel's middle is, made of `pieces`: the least
        over ten degrees either way of the top, each the first face met from outside going up from
        the tire."""
        faces = [c for piece, _, c in self.faces if piece in pieces]
        xs = []
        for degrees in (-10, -5, 0, 5, 10):
            turn = math.radians(degrees)
            r = 0.27
            while r < 0.6:
                hit = self.outside(faces, 0.31 + r * math.cos(turn), axle + r * math.sin(turn))
                if hit and hit > track / 2 - 0.02:
                    xs.append(hit)
                    break
                r += 0.002
        return min(xs) if len(xs) == 5 else None

    def arch(self, axle, track):
        """The edge of the right wheel arch from its front foot over the top to its rear one, in steps
        of 15 degrees: each the first face met from outside, going out from the tire. Shorter where the
        body has none so far down."""
        faces = [c for _, _, c in self.body]
        path = []
        for degrees in range(-90, 91, 15):
            turn = math.radians(degrees)
            r = 0.27
            while r < 0.6:
                y, z = 0.31 + r * math.cos(turn), axle + r * math.sin(turn)
                hit = self.outside(faces, y, z)
                if hit and hit > track / 2 - 0.02:
                    path.append((hit, y, z))
                    break
                r += 0.002
        return path

    @staticmethod
    def outside(faces, y, z):
        """How far out (x) the furthest of `faces` is at (y, z)."""
        best = None
        for p, q, r in faces:
            area = (q[1] - p[1]) * (r[2] - p[2]) - (q[2] - p[2]) * (r[1] - p[1])
            if abs(area) < 1e-9:
                continue
            s = ((y - p[1]) * (r[2] - p[2]) - (z - p[2]) * (r[1] - p[1])) / area
            t = ((q[1] - p[1]) * (z - p[2]) - (q[2] - p[2]) * (y - p[1])) / area
            if s < -1e-6 or t < -1e-6 or s + t > 1 + 1e-6:
                continue
            x = p[0] + s * (q[0] - p[0]) + t * (r[0] - p[0])
            if best is None or x > best:
                best = x
        return best

    def planes(self, axis, tones, least):
        """The shell's flat faces across `axis` in `tones`, together at one place (to 5 mm) at
        least `least` m² of them: (place, low corner, high corner)."""
        found = []
        for piece, tone, c in self.faces:
            at = [p[axis] for p in c]
            if piece != "Shell" or tone not in tones or abs(normal(c)[axis]) < 0.999:
                continue
            u, v = [k for k in range(3) if k != axis]
            p, q, r = c
            area = abs((q[u] - p[u]) * (r[v] - p[v]) - (q[v] - p[v]) * (r[u] - p[u])) / 2
            for plane in found:
                if abs(plane["at"] - at[0]) < 0.006:
                    plane["area"] += area
                    plane["corners"] += c
                    break
            else:
                found.append({"at": at[0], "area": area, "corners": list(c)})
        out = []
        for plane in found:
            if plane["area"] >= least:
                low = [min(p[k] for p in plane["corners"]) for k in range(3)]
                high = [max(p[k] for p in plane["corners"]) for k in range(3)]
                out.append((plane["at"], low, high))
        return sorted(out)


def num(x):
    x = round(x, 3)
    return "0.0" if x == 0 else repr(float(x))


def tup(values):
    return "(" + ", ".join(num(x) for x in values) + ")"


def box(name, low, high, margin=0.0):
    at = [(a + b) / 2 for a, b in zip(low, high)]
    size = [b - a for a, b in zip(low, high)]
    return shape(name, f"Box(at: {tup(at)}, size: {tup(size)})", margin)


def wall(name, at, to, size, up=None, margin=MARGIN):
    up = f", up: {tup(up)}" if up else ""
    return shape(name, f"Wall(at: {tup(at)}, to: {tup(to)}, size: {tup(size)}{up})", margin)


def shape(name, solid, margin):
    margin = f", margin: {num(margin)}" if margin else ""
    return f'(name: "{name}", solid: {solid}{margin})'


def point(name, at, to=(0, -1, 0), opening=None):
    up = ", up: (0.0, 0.0, 1.0)" if abs(to[1]) > 0.9 else ""
    opening = f", opening: {tup(opening)}" if opening else ""
    return f'(name: "{name}", at: {tup(at)}, to: {tup(to)}{up}{opening})'


def edge(name, path):
    return f'(name: "{name}", path: [{", ".join(tup(p) for p in path)}])'


def spread(low, high, most):
    """`low` to `high` in equal steps of at most `most`."""
    n = max(1, int((high - low) / most + 0.999))
    return [low + (high - low) * k / n for k in range(n + 1)]


def surface(rays, z0, z1):
    """The plane, sloping along z alone, that touches the points (z, y) of `rays` from the free
    side (`rays` the nearest at each z): its height at each end."""
    zs = sorted({z for z, _ in rays})
    low = [min(y for at, y in rays if at == z) for z in zs]
    mz, my = sum(zs) / len(zs), sum(low) / len(low)
    spare = sum((z - mz) ** 2 for z in zs)
    slope = sum((z - mz) * (y - my) for z, y in zip(zs, low)) / spare if spare else 0.0
    slope = max(-1.0, min(1.0, slope))
    base = min(y - slope * z for z, y in zip(zs, low))
    return base + slope * z0, base + slope * z1


def tile(name, x0, x1, z0, z1, y0, y1, facing):
    """A wall `facing` down (-1) or up (1) over x0 to x1 and z0 to z1, its height from y0 to y1."""
    long = ((z1 - z0) ** 2 + (y1 - y0) ** 2) ** 0.5
    slope = (y1 - y0) / long, (z1 - z0) / long
    to = (0, facing * slope[1], -facing * slope[0])
    at = ((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2)
    # (High is along `up`: here back along the car.)
    return wall(name, at, to, (x1 - x0, long), up=(0, slope[0], slope[1]),
                margin=MARGIN if facing < 0 else 0.0)


def number(text, field, nth=0):
    return float(re.findall(rf"\b{field}: \(?(-?[\d.]+)", text)[nth])


def measure(car):
    stated = CARS[car]
    model = Model(f"{MODELS}/{car}.model", stated.get("loose", ()))
    text = open(f"{CATALOGUE}/{car}/chassis.ron").read()
    wheelbase = number(text, "wheelbase")
    body = text[text.index("body: ("):]
    floor, overhang, length = [number(body, field) for field in ("floor", "front_overhang", "length")]
    bumpers = [float(x) for x in re.search(r"bumpers: \(([\d.]+), ([\d.]+)\)", text).groups()]
    side_pipes = "side_pipes: true" in text
    front, rear = -wheelbase / 2, wheelbase / 2
    nose = front - overhang
    tail = nose + length
    shell, lid, crossmember, wing = [], [], [], []
    points = []

    # The wheel wells: their inner faces, front and back ends and tops.
    wells = {}
    for at, low, high in model.planes(0, {DARK}, 0.15):
        for which, axle in (("front", front), ("rear", rear)):
            if at > 0 and low[2] < axle < high[2]:
                wells[which] = (at, low[2], high[2], high[1])
    outside = number(body, "width") / 2
    for which, (inner, z0, z1, top) in wells.items():
        for side in (-1, 1):
            low, high = sorted((side * inner, side * (outside - 0.03)))
            shell.append(box(f"{which} wheel well", (low, floor, z0), (high, top, z1), MARGIN))

    # The wings' lips over the wheels: the front ones the fenders', the rear ones the shell's, or
    # further out the widebody's and the flares'.
    tracks = [number(text, "track"), float(re.search(r"track: \([\d.]+, ([\d.]+)\)", text).group(1))]
    arches = {}
    # (A clamshell's lid carries the wing over the wheel: that lip counts as the fender's.)
    for part, pieces, which in ((f"{car}.fender", {"Fender.R", "Bonnet"}, 0), (car, {"Shell"}, 1),
                                (f"{car}.fender.wide", {"WideFender.R"}, 0),
                                (f"{car}.flares.rear", {"RearFlare.R"}, 1)):
        made = f"{CATALOGUE}/{part.replace('.', '/')}.ron"
        if part != car and not os.path.exists(made):
            continue
        lip = model.lip(pieces, (front, rear)[which], tracks[which])
        if lip:
            arches[part] = [f"(axle: {('Front', 'Rear')[which]}, lip: {num(lip)})"]

    # The walls across the car: the firewall, and a rear engine's bulkhead.
    across = [(z, low, high) for z, low, high in model.planes(2, {INSIDE, TRIM}, 0.2)
              if high[0] - low[0] > 0.45 and high[1] - low[1] > 0.4]
    bay = stated["engine"]
    if bay == "front":
        fire, low, high = min(across)
    elif bay == "rear":
        fire, low, high = [plane for plane in across if plane[0] > 0][0]
    else:
        fire, low, high = [plane for plane in across if plane[0] > -0.3][0]
    facing = -1 if bay == "front" else 1
    name = "firewall" if bay == "front" else "bulkhead"
    half = max(-low[0], high[0])
    base, top = floor, high[1]
    tunnel = stated["tunnel"]
    if tunnel:
        _, wide, tall = tunnel[0]
        for side in (-1, 1):
            shell.append(wall(name, (side * (wide + half) / 2, (base + top) / 2, fire),
                              (0, 0, facing), (half - wide, top - base)))
        shell.append(wall(name, (0, (base + tall + top) / 2, fire), (0, 0, facing),
                          (2 * wide, top - base - tall)))
    else:
        shell.append(wall(name, (0, (base + top) / 2, fire), (0, 0, facing),
                          (2 * half, top - base)))

    # The bay from the radiator (where the game draws it) to the firewall, or from the bulkhead to
    # the tail; the bonnet's or lid's underside over it, and the bodywork's.
    radiator = nose + bumpers[0] + 0.03
    ends = {"front": (radiator, fire), "rear": (fire, tail - 0.1), "middle": (fire + 0.07, tail - 0.26)}[bay]
    # (A formula car's flanks, and past them the pods' tops, are measured below.)
    columns = [-0.62, -0.36, -0.15, 0.15, 0.36, 0.62]
    if bay == "middle":
        columns = [-0.1, 0.1, 0.18, 0.32, 0.4, 0.54]
    along = spread(*ends, 0.05 if bay == "middle" else 0.16)
    # (The sides alike: the right one's measured, the left one is its mirror image.)
    tops = {}
    for x0, x1 in zip(columns, columns[1:]):
        if x1 < 0 or bay == "middle" and x0 == 0.18:
            continue
        heads = stated.get("heads", (0, 0))
        for z0, z1 in zip(along, along[1:]):
            if bay == "middle" and x0 > 0.27 and z0 < fire + heads[0]:
                continue
            rays, on = [], []
            for k in range(5):
                z = z0 + (z1 - z0) * (0.02 + 0.24 * k)
                for j in range(4):
                    x = max(x0, 0.004) + (x1 - max(x0, 0.004)) * (0.02 + 0.32 * j)
                    # (Under a pod's top: its walls are measured below.)
                    pod = bay == "middle" and x0 > 0.27
                    start = floor + (0.03 if pod else 0.33)
                    for inner, w0, w1, over in wells.values():
                        if x > inner - 0.001 and w0 - 0.01 < z < w1 + 0.01:
                            start = over + 0.005
                    hit = model.ray(1, 1, start, (x, z), pod)
                    if hit:
                        rays.append((z, hit[0]))
                        on.append(hit[1])
            if len(rays) < 10:
                continue
            piece = max(sorted(set(on)), key=on.count)
            y0, y1 = surface(rays, z0, z1)
            tops.setdefault((x0, x1), []).append((z0, z1, y0, y1))
            is_lid = piece in ("Bonnet", "Hatch")
            named = {"Bonnet": "engine cover" if bay == "middle" else "bonnet",
                     "Hatch": "engine lid"}.get(piece, "bodywork")
            sides = [(x0, x1)] if x0 < 0 else [(x0, x1), (-x1, -x0)]
            for a, b in sides:
                (lid if is_lid else shell).append(tile(named, a, b, z0, z1, y0, y1, -1))

    # A formula car's body beside the engine: the pods' walls, over them the engine cover's.
    if bay == "middle":
        level = None  # The stretch being drawn out while the side goes straight.
        for y0, y1 in ((floor + 0.05, 0.2), (0.2, 0.25), (0.25, 0.3), (0.3, 0.33), (0.33, 0.355), (0.355, 0.38), (0.38, 0.44),
                       (0.44, 0.5), (0.5, 0.56), (0.56, 0.59), (0.59, 0.62)):
            for z0, z1 in zip(along, along[1:]):
                if 0.25 <= y0 < heads[1] and z0 < fire + heads[0]:
                    continue
                hits = [model.ray(0, 1, 0.02, (y0 + (y1 - y0) * j / 3, z0 + (z1 - z0) * (k + 0.2) / 3.4))
                        for j in range(4) for k in range(4)]
                hits = [hit for hit in hits if hit]
                if len(hits) < 12:
                    continue
                x = min(at for at, _ in hits)
                on = [piece for _, piece in hits]
                into = lid if max(sorted(set(on)), key=on.count) == "Bonnet" else shell
                named = "engine cover" if into is lid else "bodywork"
                if level and level[1:] == (z0, y0, round(x, 2), named):
                    z0 = level[0]
                    del into[-2:]
                level = (z0, z1, y0, round(x, 2), named)
                for side in (-1, 1):
                    middle = (side * x, (y0 + y1) / 2, (z0 + z1) / 2)
                    if z0 > tail - 0.83:
                        # (By the rear suspension, which stands beside it: no thicker than it is.)
                        a, b = sorted((side * x, side * (x + 0.02)))
                        into.append(box(named, (a, y0, z0), (b, y1, z1), MARGIN))
                    else:
                        into.append(wall(named, middle, (-side, 0, 0), (z1 - z0, y1 - y0)))

    # The strut towers over the wells at the engine's end, up to under the bonnet; the rails along
    # the wells' inner faces.
    which = "front" if bay == "front" else "rear"
    if which in wells:
        inner, z0, z1, over = wells[which]
        axle = front if bay == "front" else rear
        roof = [y0 + (y1 - y0) * (axle - a) / (b - a)
                for (x0, x1), rows in tops.items() if x0 < inner + 0.1 < x1
                for a, b, y0, y1 in rows if a <= axle <= b]
        top = min([over + TOWER] + [y - UNDER_BONNET for y in roof])
        rail = (radiator, fire) if bay == "front" else (fire, tail - bumpers[1])
        for side in (-1, 1):
            if top > over + 0.02:
                low, high = sorted((side * inner, side * (inner + 0.2)))
                shell.append(box("strut tower", (low, over, axle - 0.12), (high, top, axle + 0.12),
                                 MARGIN))
            low, high = sorted((side * inner, side * (inner + 0.06)))
            shell.append(box("frame rail", (low, floor + 0.2, rail[0]), (high, floor + 0.32, rail[1]),
                             MARGIN))

    back, over = stated["rack"]
    reach = wells["front"][0] if "front" in wells else 0.2
    shell.append(shape("steering rack", f"Tube(path: [{tup((-reach, floor + over, front + back))}, "
                       f"{tup((reach, floor + over, front + back))}], radius: 0.03)", 0.0))
    if stated["crossmember"]:
        z0, z1, high = stated["crossmember"]
        reach = wells["front"][0] - 0.02
        crossmember.append(box("front subframe", (-reach, floor, front + z0),
                               (reach, floor + high, front + z1)))

    # The floor from below, behind the firewall (a rear engine's: ahead of its bulkhead), with the
    # tunnel left open.
    if bay != "middle":
        stretch = spread(fire, tail - bumpers[1], 0.3) if bay == "front" else spread(-0.8, fire, 0.4)
        flat = None  # The stretch being drawn out while the floor stays level.
        for z0, z1 in zip(stretch, stretch[1:]):
            past, wide, tall = 0.0, 0.0, 0.0
            for how_far, w, t in tunnel:
                past += how_far
                if z0 - fire < past - 0.01 or bay == "rear":
                    wide, tall = w, t
                    break
            rays = [(z, hit[0]) for z in (z0 + 0.01, (z0 + z1) / 2, z1 - 0.01)
                    for x in (0.02, 0.2, 0.4)
                    for hit in [model.ray(1, 1, 0.0, (x, z))] if hit]
            y0, y1 = surface(rays, z0, z1)
            reach = 0.55
            if abs(y1 - y0) < 0.002 and flat and flat[1:] == (wide, tall, round(y0, 3)):
                z0 = flat[0]
                del shell[-(3 if wide else 1):]
            flat = (z0, wide, tall, round(y0, 3)) if abs(y1 - y0) < 0.002 else None
            if wide:
                for side in (-1, 1):
                    a, b = sorted((side * wide, side * reach))
                    shell.append(tile("floor", a, b, z0, z1, y0, y1, -1))
                shell.append(tile("floor's tunnel", -wide, wide, z0, z1, y0 + tall, y1 + tall, -1))
            else:
                shell.append(tile("floor", -reach, reach, z0, z1, y0, y1, -1))

    # Where the exhaust hangs: ahead of the rear axle, behind it, and by the silencer.
    # (A car with side pipes: along the sills.)
    if "sides" in stated:
        for n, (x, z) in enumerate((x, z) for z in (-0.25, 0.25) for x in (-0.66, 0.66)):
            points.append(point(f"exhaust hanger {n + 1}", (x, model.ray(1, 1, 0.0, (x, z))[0], z)))
    elif bay == "front":
        for n, (x, z) in enumerate(((0.1, 0.0), (0.3, rear - 0.45), (0.3, rear + 0.4),
                                    (0.3, tail - 0.12))):
            hit = model.ray(1, 1, 0.0, (x, z))
            points.append(point(f"exhaust hanger {n + 1}", (x, hit[0], z)))
    elif bay == "rear":
        for n, x in enumerate((-0.35, 0.35)):
            hit = model.ray(1, 1, 0.0, (x, tail - 0.3))
            points.append(point(f"exhaust hanger {n + 1}", (x, hit[0], tail - 0.3)))

    def bumper_places(model, make):
        """The openings of `model`'s front bumper (the dark faces that face forwards, by height) and
        the room for tips under the rear one's lower edge (side pipes come out under the sills);
        their edges go into `edges`, as the parts' that `make` says (none: the plain ones)."""
        bumper, behind = [], []
        dark = []
        for piece, tone, c in model.faces:
            if piece != "FrontBumper" or tone not in (DARK, INSIDE):
                continue
            n = normal(c)
            if tone == DARK and n[2] < -0.5 and max(p[2] for p in c) < nose + 0.4:
                dark.append(c)
        for k, (low, high) in enumerate(clusters(dark)):
            size = (high[0] - low[0], high[1] - low[1])
            at = [(a + b) / 2 for a, b in zip(low, high)]
            bumper.append(point(f"opening {k + 1}", at, (0, 0, -1), size))
        if bay != "middle" and not side_pipes:
            lower = min((p[1] for piece, _, c in model.faces if piece == "RearBumper" for p in c
                         if p[2] > tail - 0.12), default=floor + 0.1)
            across, up = stated.get("tips", (0.4, lower - 0.05))
            for side, x in (("left", -across), ("right", across)):
                behind.append(point(f"exhaust {side}", (x, up, tail - 0.02), (0, 0, 1),
                                    (0.24, 0.1)))

        if "front" in wells and "rear" in wells:
            for which, piece, start, sign, limit in (
                    ("front", "FrontBumper", nose - 0.2, 1, wells["front"][1] - 0.02),
                    ("rear", "RearBumper", tail + 0.2, -1, wells["rear"][2] + 0.02)):
                near = [p for name, _, c in model.faces if name == piece for p in c
                        if abs(p[2] - (nose if sign > 0 else tail)) < 0.25]
                if not near:
                    continue
                lower = min(p[1] for p in near)
                path, x = [], 0.004
                while x < outside:
                    hit = model.ray(2, sign, start, (x, lower + 0.02))
                    if not hit or sign * (limit - hit[0]) < 0:
                        break
                    path.append((x, lower, hit[0]))
                    x += 0.01
                # (Six of them, evenly.)
                path = [path[round(k * (len(path) - 1) / 5)] for k in range(6)]
                edges.setdefault(f"{car}.{which}-bumper{make}", []).append(edge("lower edge", path))
                if which == "front":
                    top = number(body, "bumper_top")
                    for k, share in enumerate((0.35, 0.7)):
                        y, path = lower + (top - lower) * share, []
                        for z in spread(nose + 0.16, min(nose + 0.46, limit - 0.03), 0.075):
                            hit = model.ray(0, -1, outside + 0.4, (y, z))
                            if hit:
                                path.append((hit[0], y, z))
                        edges[f"{car}.front-bumper{make}"].append(edge(f"corner {k + 1}", path))
        return bumper, behind

    # The edges other makers' parts go on, of the right side (the left one is its mirror image): along
    # the bumpers' lower edges from the middle out to the wheel wells, round the front bumper's corner
    # at two heights, and round the wheel arches. (A hot version's bumpers the same way.)
    edges = {}
    if side_pipes:
        for side, x in (("left", -1), ("right", 1)):
            (across, up, along), (out, over, back) = stated.get("sides", ((outside, floor + 0.05, 0.0), (1, 0, 0)))
            points.append(point(f"exhaust {side}", (x * across, up, along), (x * out, over, back),
                                (0.3, 0.12)))
    ends_of = {"": bumper_places(model, "")}
    if model.sport:
        ends_of[".sport"] = bumper_places(model.hot(), ".sport")
    if "front" in wells and "rear" in wells:
        for part, axle, track in ((f"{car}.fender", front, tracks[0]), (car, rear, tracks[1])):
            edges.setdefault(part, []).append(edge("wheel arch", model.arch(axle, track)))

    # Where a wing's stands go: their feet on the model's wing (not a painted blade that comes with it).
    wings = [(tone, c) for piece, tone, c in model.faces if piece == "RearWing"]
    dark = [c for tone, c in wings if tone == stated.get("stands", DARK)]
    feet = [p for c in dark or [c for _, c in wings] for p in c if p[0] > 0.02]
    if feet:
        lowest = min(p[1] for p in feet)
        foot = [p for p in feet if p[1] < lowest + 0.012]
        at = [sum(p[k] for p in foot) / len(foot) for k in range(3)]
        for side, x in (("left", -1), ("right", 1)):
            wing.append(point(f"wing mount {side}", (x * at[0], at[1], at[2]), (0, 1, 0)))

    def part(name, points, shapes, rooms=()):
        out = f'        "{name}": (\n'
        lips = arches.pop(name, [])
        along = edges.pop(name, [])
        for field, rows in (("points", points), ("shapes", shapes), ("wells", rooms),
                            ("arches", lips), ("edges", along)):
            if rows:
                out += f"            {field}: [\n" + "".join(f"                {r},\n" for r in rows)
                out += "            ],\n"
        return out + "        ),\n"

    rooms = [f"(axle: {which.capitalize()}, inner: {num(inner)}, ends: {tup((z0, z1))})"
             for which, (inner, z0, z1, _) in sorted(wells.items())]
    parts = part(car, points + (wing if car == "skerry" else []), shell, rooms)
    lid_part = "hatch" if bay == "rear" else "bonnet"
    parts += part(f"{car}.{lid_part}", wing if lid_part == "hatch" else [], lid)
    for make, (bumper, _) in ends_of.items():
        if bumper:
            parts += part(f"{car}.front-bumper{make}", bumper, [])
    if crossmember:
        for made in ("front-subframe", "front-subframe/wide"):
            if os.path.exists(f"{CATALOGUE}/{car}/{made}.ron"):
                parts += part(f"{car}.{made.replace('/', '.')}", [], crossmember)
    if wing and lid_part != "hatch" and car != "skerry":
        parts += part(f"{car}.hatch", wing, [])
    for make, (_, behind) in ends_of.items():
        if behind:
            parts += part(f"{car}.rear-bumper{make}", behind, [])
    for rest in list(arches) + [name for name in edges if name not in arches]:
        parts += part(rest, [], [])
    with open(f"{CATALOGUE}/{car}/space.ron", "w") as out:
        out.write(f"""// The room in and under the {car.capitalize()}'s body, measured off its model by
// tools/models/space.py: change that or the model and run it again, not this file. A part whose
// own file has a geometry says it there instead (another bonnet, with a scoop).
Space(
    model: "{model.fingerprint:016x}",
    parts: {{
{parts}    }},
)
""")
    print(f"{car}: {bay}, wells {wells}, {name} at {fire}, {len(shell)} shapes, lid {len(lid)}, "
          f"openings {len(ends_of[''][0])}, wing {len(wing)}")


def normal(c):
    a, b = [c[1][k] - c[0][k] for k in range(3)], [c[2][k] - c[0][k] for k in range(3)]
    n = (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])
    long = sum(x * x for x in n) ** 0.5 or 1.0
    return [x / long for x in n]


def clusters(faces):
    """The boxes round the groups of `faces` whose boxes touch, but slivers."""
    boxes = [[[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]
             for c in faces]
    merged = True
    while merged:
        merged = False
        for i in range(len(boxes)):
            for j in range(i + 1, len(boxes)):
                a, b = boxes[i], boxes[j]
                if all(a[0][k] <= b[1][k] + 0.004 and b[0][k] <= a[1][k] + 0.004 for k in range(3)):
                    boxes[i] = [[min(a[0][k], b[0][k]) for k in range(3)],
                                [max(a[1][k], b[1][k]) for k in range(3)]]
                    del boxes[j]
                    merged = True
                    break
            if merged:
                break
    big = [b for b in boxes if b[1][0] - b[0][0] > 0.12 and b[1][1] - b[0][1] > 0.03]
    return sorted(big, key=lambda b: (b[0][1], b[0][0]))


if __name__ == "__main__":
    for car in sys.argv[1:] or CARS:
        measure(car)
