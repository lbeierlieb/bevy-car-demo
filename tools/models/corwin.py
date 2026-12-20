"""The Corwin: a sixties front-engine, rear-drive 2+2 fastback, shaped like the
first-generation American pony car's fastback of 1965-66 (proportions and silhouette: a
long bonnet over a shark nose, the mouth wide with round lamps at its ends, the cabin set
well back, a long fastback roof running down to a short boot lid, louvred rear quarters
in place of side glass, a cove along the doors ending in a scoop ahead of the rear wheel,
slim chrome bumpers), with a face, lamps, grille and tail of its own.

    tools/models/build.sh corwin [--render DIR [--add-ons] [--wide] [--views ...]]  (renders smooth always)

How it is made: one loft of rings (the right half's section) at stations from the nose
to the tail. Every ring has the same points, each with its own rule:

    0-4    the floor: the middle, the grille opening's edge (twice: its wall), the
           floor's edge, the wheel well's top
    5-11   the side: the sill, the rocker, the lower line, the cove's two edges, the
           crease, a narrow band over it (the crease's crisp edge)
    12     the shoulder: the crisp edge of the fenders' and quarters' tops
    13-24  the top: the side glass's foot, its frame's inner edges (two), its top, the
           roof's rail (the windscreen's edge), the windscreen frame's inner edge, the
           rear glass's edge, its frame's inner edge, on to the middle

The ends are the same loft: the rings shrink to a line across the car (the bonnet's
leading edge, the tail panel's foot), top and bottom meeting, so the leaning face is the
floor's bands and the tail panel the top's. The rings are sheared in plan (`shear`): a
shallow V at the nose, the tail's corners a little forward. The grille's opening is real:
the face's middle points sit back between two doubled stations and a doubled ring point,
so its walls are square. The bumpers are solid chrome blades standing off the body; the
cuts between pieces lie under them, on flat faces or along crisp edges, so no piece's
edge crosses a rounded corner.

The loft is one welded skin (`car.loft`'s `weld`, see "Welded skins" in `car.py`): the
glass, the A pillar, the window frames and every piece meet on shared corners, and the
insides are welded too, so no light shows through from the cabin. The window frames are
bands of the loft, not decals: ring points on their inner edges (`frames`; where there's
no frame they lie on the glass's edge, and the band is left out) and stations at their
ends (`FRAME_ENDS`, `REAR_ENDS`). What crosses the bands is a patch of the loft (`car.Patch`,
see "Patches" in `car.py`): the rear glass's rounded corners (`car.rounded_corner`) and the
vent wing's raked post on the door glass (`patches`). Decals are only details lifted off
it (lamps, grille, shut lines, louvres).

Edges meant to be crisp meet at more than `SMOOTH` (`car.SMOOTH_ANGLE`), soft ones at
well under: the game shades it smooth at that angle (the file's "smooth" line), and its
renders are smooth too, as the game draws it.

Coordinates while building: x from the nose (the front bumper's face), a across to the
right, z up; `P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
from mathutils import Vector  # noqa: E402

# Shaded smooth in the game and the renders (the file's "smooth" line): sharp where faces
# meet at more than this (degrees) or two tones meet.
SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/chassis.rs`, `corwin()`): the factory's wheels.
LENGTH = 4.61
HALF = 1.71 / 2
FRONT_OVERHANG = 0.81
WHEELBASE = 2.74
TRACK = (1.43, 1.43)
RADIUS = (0.3213, 0.3213)  # 205/70 R14
TIRE_WIDTH = (0.205, 0.205)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_CLEARANCE = 0.05
WELL_CLEARANCE = (0.12, 0.03)  # inside the wheels: the front ones steer
FLOOR = 0.15

X0, X1 = 0.0, 4.59  # the body's ends: the bonnet's lip, the tail panel's foot
NOSE_SWEEP, NOSE_L = 0.085, 0.43  # the nose's V in plan: how far back at 0.8 m out
TAIL_SWEEP, TAIL_L, TAIL_KNOT, TAIL_V = 0.03, 0.35, 0.62, 0.008

# The face: a plane leaning back under the bonnet's lip (a shark nose), the lip rounded
# (radius RHO) into the bonnet, which leaves it rising LIP_SLOPE.
FACE_LEAN = 0.40  # m back per m down
Z_NOSE = 0.785  # the lip's foremost point
RHO, LIP_SLOPE = 0.03, 0.30
R_CORNER = 0.07  # the face's corners in plan
S_SEAM = 0.09  # the shell's nose (face, lip, corners) ends here, on flat faces
_n = math.hypot(1.0, FACE_LEAN)
T1 = (X0 + RHO * (1 - 1 / _n), Z_NOSE - RHO * FACE_LEAN / _n)  # where the lip's round meets the face
_n = math.hypot(1.0, LIP_SLOPE)
T2 = (X0 + RHO * (1 - LIP_SLOPE / _n), Z_NOSE + RHO / _n)  # and where it meets the bonnet
Z_C0 = T2[1] - LIP_SLOPE * (T2[0] - X0)  # the bonnet's line carried on to the tip


def lip_drop(d):
    """How far the top sits under the bonnet's line, `d` in from the outline of the nose
    (the lip's round)."""
    d = max(d, 0.0)
    if d >= T2[0] - X0:
        return 0.0
    return Z_C0 + LIP_SLOPE * d - (Z_NOSE + math.sqrt(max(RHO**2 - (d - RHO) ** 2, 0.0)))


def face_s(z):
    return T1[0] + (T1[1] - z) * FACE_LEAN


GRILLE = (0.47, 0.612, 0.76)  # the opening: half-width, foot, top
RECESS = 0.08
EPS = 0.003
S_A, S_B = face_s(GRILLE[2]), face_s(GRILLE[1])
S_FACE = face_s(0.52)  # the face's foot, behind the bumper's blade
S_CHIN = 0.21
BUMPER_Z = (0.49, 0.53)

BONNET_END = 1.56
SCREEN = (1.62, 2.07)
REAR_GLASS = (3.08, 4.05)  # the roof's end, the break where the fastback meets the deck
GLASS_FOOT = 3.82  # the rear glass's foot (its frame's); paint from there to the break
TAIL_TOP = 4.52
PANEL = 4.527  # the tail panel's top
DOOR = (1.66, 2.88)
LOUVRES = (2.96, 3.56)
SCOOP = (3.04, 3.12)

UP = car.Curve([
    # (Without the lip's round, which `lip_drop` takes off.)
    (X0, Z_C0), (0.105, Z_C0 + LIP_SLOPE * 0.105), (0.14, 0.847),
    (0.17, 0.857), (0.22, 0.870), (0.3, 0.888), (0.45, 0.901), (0.6, 0.909), (0.8, 0.916),
    (1.0, 0.923), (1.2, 0.929), (1.4, 0.934), (BONNET_END, 0.937), (SCREEN[0], 0.942),
    (1.7, 1.004), (1.8, 1.074), (1.9, 1.145), (2.0, 1.218), (SCREEN[1], 1.254),
    (2.2, 1.290), (2.3, 1.301), (2.4, 1.303), (2.5, 1.301), (2.6, 1.293), (2.7, 1.282),
    (2.8, 1.267), (2.9, 1.249), (3.0, 1.228), (REAR_GLASS[0], 1.205), (3.3, 1.132),
    (3.5, 1.065), (3.7, 0.998), (3.85, 0.948), (3.95, 0.914), (REAR_GLASS[1], 0.880),
    (4.15, 0.872), (4.3, 0.862), (4.42, 0.855), (4.49, 0.852), (4.515, 0.857), (TAIL_TOP, 0.857),
    (PANEL, 0.835), (4.56, 0.67), (X1, 0.52),
])
LOW = car.Curve([
    (X0, Z_NOSE), T1, (S_A, GRILLE[2]), (S_B, GRILLE[1]), (S_FACE, 0.52), (face_s(0.47), 0.47),
    (0.145, 0.41), (0.17, 0.36), (S_CHIN, 0.304), (0.35, 0.261), (0.55, 0.223),
    (0.75, 0.185), (0.9, FLOOR), (3.2, FLOOR), (3.4, 0.199), (3.7, 0.237), (3.95, 0.257),
    (4.2, 0.266), (4.37, 0.276), (4.45, 0.30), (4.5, 0.335), (4.54, 0.39), (4.57, 0.45),
    (X1, 0.52),
])
# The shoulder (the fenders' and quarters' crisp top edge), the crease along the side,
# and the lower line (the bumpers' line at the ends, the cove's foot between).
SZ = car.Curve([(0.0, 0.868), (1.3, 0.868), (1.75, 0.85), (2.9, 0.85), (3.6, 0.86), (4.05, 0.866), (4.5, 0.842)])
CREASE = car.Curve([(0.1, 0.725), (1.8, 0.715), (2.95, 0.705), (3.15, 0.727), (4.5, 0.76)])
LOWLINE = car.Curve([(0.2, 0.47), (0.44, 0.47), (1.3, 0.40), (3.0, 0.40), (3.9, 0.50), (4.6, 0.50)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, side_y, outline, section = FRAME.P, FRAME.side_y, FRAME.outline, FRAME.section
clamp, lerp, strip = car.clamp, car.lerp, car.strip

# Ring points.
G_IN, G_OUT, EDGE, WELL, SILL, TURN, ROCKER, LOWER, COVE0, COVE1, CREASE_P, CREASE_TOP, SHOULDER = range(1, 14)
# The side glass's foot, its frame's inner edges (foot, top), its top; the roof's rail (the
# windscreen's edge), the windscreen frame's inner edge; the rear glass's edge, its frame's
# inner edge.
FOOT, FOOT_RIM, TOP_RIM, GTOP, RAIL, SCREEN_RIM, GLASS, GLASS_RIM = range(14, 22)
MID = 25

# The window frames (chrome, bands of the loft): their width across, and at their ends.
FRAME = 0.016  # the door glass's frame at its foot and top, the windscreen's at its sides
FRAME_FRONT, FRAME_REAR = 0.016, 0.022  # the door glass's frame at its front and rear
SCREEN_FRAME = 0.018  # the windscreen's frame at its foot and top (along the car)
FRAME_ENDS = [DOOR[0] + FRAME_FRONT, DOOR[1] - FRAME_REAR, SCREEN[0] + SCREEN_FRAME, SCREEN[1] - SCREEN_FRAME]
# The rear glass's frame (from its top at the roof's end to its foot): its width, and its
# corners' round (along the car, across on the glass). Its top and foot are patches
# reaching across the glass (`patches`), so they need no stations of their own.
REAR_FRAME = 0.016
REAR_ROUND = (0.10, 0.09)
# The vent wing's post on the door glass: its front edge at the foot and the top (it leans
# back), and its width.
VENT = (DOOR[0] + 0.344, DOOR[0] + 0.356)
VENT_POST = 0.016


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


def W(s):
    """The side's half-width (at the crease)."""
    nose = 0.80 + (HALF - 0.80) * math.sin(clamp(s / 0.9) * math.pi / 2)
    return min(nose, lerp(HALF, 0.823, smooth((s - 3.65) / 0.94)))


def tumble(s):
    """How far in the shoulder's edge sits from the side."""
    # (none at the tail, so the tail panel's corners are square)
    return lerp(0.035, 0.06, smooth((s - 0.1) / 0.7)) - 0.012 * smooth((s - 3.6) / 0.6) - 0.034 * smooth((s - 4.15) / 0.35)


def floor_mid(s):
    """The floor's middle point: the grille opening's edge at the nose, the tail's knot
    at the tail."""
    return lerp(GRILLE[0], TAIL_KNOT, smooth((s - 1.0) / 2.5))


def shear(s, a):
    """How far behind its station a point `a` out sits."""
    out = 0.0
    if s < NOSE_L:
        out += NOSE_SWEEP * a / 0.8 * (1 - (s - X0) / (NOSE_L - X0)) ** 2
    if s > X1 - TAIL_L:
        # (A touch of V in the middle too: flat across it, the halves would merge.)
        out -= (TAIL_V * min(a, TAIL_KNOT) / TAIL_KNOT + TAIL_SWEEP * clamp((a - TAIL_KNOT) / 0.2)) * (1 - (X1 - s) / TAIL_L) ** 2
    return out


def arch_at(s):
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        if abs(s - AXLES[axle]) < r:
            return axle, s - AXLES[axle], r
    return None


ARCH_ENDS = (AXLES[0] + RADIUS[0] + ARCH_CLEARANCE, AXLES[1] + RADIUS[1] + ARCH_CLEARANCE)
ARCH_STARTS = (AXLES[0] - RADIUS[0] - ARCH_CLEARANCE, AXLES[1] - RADIUS[1] - ARCH_CLEARANCE)


def fade(s):
    """1, falling to 0 at the ends' tips (where top and bottom meet)."""
    return clamp((UP(s) - LOW(s)) / 0.12)


def hollow(s):
    """The cove along the doors (1: full depth), ending in the scoop."""
    return smooth((s - 1.2) / 0.5) * (1 - clamp((s - SCOOP[0]) / (SCOOP[1] - SCOOP[0])))


def lip_k(s):
    """0 at the nose's tip (where every top point is on the lip's edge), 1 behind the
    lip's round."""
    return clamp((s - X0) / (T2[0] - X0))


def shoulder(s):
    """The shoulder's edge: (across, height)."""
    z = max(min(SZ(s), UP(s) - 0.010 * (lip_k(s) if s < 2 else fade(s))), LOW(s))
    return W(s) - tumble(s), z


def bonnet(s):
    """The top's points over the bonnet: (across, height), from just inside the fender's
    edge to the middle; a low ridge along the middle."""
    a_s, z_s = shoulder(s)
    up = UP(s)
    d = up - z_s
    return [(f * a_s, up - d * f**2.5 - (0.006 * lip_k(s) if f else 0.0)) for f in (0.90, 0.87, 0.845, 0.68, 0.5, 0.3, 0.11, 0.0)]


ROOF = [(0.0, 0.0), (0.60, 0.105), (0.565, 0.080), (0.52, 0.055), (0.40, 0.020), (0.27, 0.008), (0.13, 0.002), (0.0, 0.0)]


def roof(s):
    up = UP(s)
    return [(a, up - drop) for a, drop in ROOF]


def deck(s):
    """The top's points over the boot: the quarters' tops, the lid with its edges a
    little raised (a bead), a slight crown."""
    a_s, _ = shoulder(s)
    up, k = UP(s), fade(s)
    points = [(a_s - 0.05, 0.006), (0.69, 0.003), (0.655, 0.002), (TAIL_KNOT, -0.004), (0.58, 0.010), (0.38, 0.006), (0.18, 0.003), (0.0, 0.0)]
    return [(a, up - drop * k) for a, drop in points]


def blend(a, b, sa, sb, s):
    """Between two layouts: across straight, the heights as their drops under the middle."""
    t = (s - sa) / (sb - sa)
    up = UP(s)
    return [(lerp(p[0], q[0], t), up - lerp(UP(sa) - p[1], UP(sb) - q[1], t)) for p, q in zip(a, b)]


BELT = car.Curve([
    (SCREEN[0], bonnet(SCREEN[0])[0][1]), (1.8, 0.885), (2.9, 0.885), (3.5, 0.893),
    (REAR_GLASS[1], deck(REAR_GLASS[1])[0][1]),
])


def top_points(s):
    if s <= SCREEN[0]:
        return bonnet(s)
    if s >= REAR_GLASS[1]:
        return deck(s)
    if s < SCREEN[1]:
        points = blend(bonnet(SCREEN[0]), roof(SCREEN[1]), *SCREEN, s)
    elif s <= REAR_GLASS[0]:
        points = roof(s)
    else:
        points = blend(roof(REAR_GLASS[0]), deck(REAR_GLASS[1]), *REAR_GLASS, s)
    # The glass's foot stands inside the shoulder, on the belt.
    a_s, _ = shoulder(s)
    ledge = lerp(0.1 * a_s, 0.05, smooth((s - 3.0) / (REAR_GLASS[1] - 3.0)))
    points[0] = (a_s - ledge, BELT(s))
    return points


def framed(top):
    """The top's points (`top_points`) with the frames' (placed by `frames`) put in."""
    foot, gtop, rail, glass = top[0], top[1], top[2], top[3]
    return [foot, foot, gtop, gtop, rail, rail, glass, glass] + top[4:]


def frames(s, points):
    """The frames' inner edges at station s, on the straight between the glass's edges: a
    frame's width in from each edge, or on the edge itself where the glass has no frame
    (the band left out)."""
    def inset(p, q, width, most):
        """The point `width` from p towards q (at most `most` of the way)."""
        (_, a0, z0), (_, a1, z1) = p, q
        t = min(width / max(math.hypot(a1 - a0, z1 - z0), 1e-9), most)
        return tuple(lerp(u, v, t) for u, v in zip(p, q))

    out = list(points)
    foot, top = points[FOOT], points[GTOP]
    if DOOR[0] - 1e-9 <= s <= DOOR[1] + 1e-9:
        out[FOOT_RIM], out[TOP_RIM] = inset(foot, top, FRAME, 0.45), inset(top, foot, FRAME, 0.45)
    else:
        out[FOOT_RIM], out[TOP_RIM] = foot, top
    rail, glass = points[RAIL], points[GLASS]
    out[SCREEN_RIM] = inset(rail, glass, FRAME, 0.8) if SCREEN[0] - 1e-9 <= s <= SCREEN[1] + 1e-9 else rail
    rear = REAR_GLASS[0] - 1e-9 <= s <= GLASS_FOOT + 1e-9
    out[GLASS_RIM] = inset(glass, points[GLASS_RIM + 1], REAR_FRAME, 0.8) if rear else glass
    return out


def ring(s):
    """The right half's section at station s: (x, a, z) from the floor's middle round the
    side to the top's middle."""
    w, lo, up = W(s), LOW(s), UP(s)
    a_s, z_s = shoulder(s)
    q = clamp((LOWLINE(s) - lo) / 0.12)  # the side rolls in under the lower line
    g = floor_mid(s)
    arch = arch_at(s)
    if arch:
        axle, dx, r = arch
        over = RADIUS[axle] + math.sqrt(max(r * r - dx * dx, 0.0))
        wall = TRACK[axle] / 2 - TIRE_WIDTH[axle] / 2 - WELL_CLEARANCE[axle]
        g = min(g, wall)
        low = [(wall, lo), (wall, over), (w - 0.015, over), (w, over + 0.015)]
    elif s < ARCH_STARTS[0]:
        # The nose's corner rounded in plan (a quarter turn EDGE to ROCKER; on the leaning
        # face that is a rise along the ring), widening into the roll under the bumper.
        rr = lerp(R_CORNER, 0.09, q)
        e = 1e-4
        m = min(max((LOW(s - e) - LOW(s + e)) / (2 * e), 0.5), 1 / FACE_LEAN)
        low = [(w - rr + rr * math.sin(t), lo + rr * (1 - math.cos(t)) * m) for t in (math.pi / 8 * i for i in range(5))]
    else:
        low = [(w - 0.10 * q, lo), (w - 0.10 * q, lo), (w - 0.045 * q, lo + 0.015 * q), (w - 0.045 * q, lo + 0.015 * q), (w - 0.008 * q, lo + 0.07 * q)]
    if arch:
        low.insert(3, low[2])
    h = hollow(s)
    line, crease = LOWLINE(s), CREASE(s)
    if not arch and s < ARCH_STARTS[0]:
        line = max(line, low[4][1] + 0.02)  # a flat strip over the corner's round
    side = low[2:] + [(w, line), (w - 0.016 * h, line + 0.06), (w - 0.022 * h, crease - 0.045), (w, crease), (w - 0.014, crease + 0.02)]
    fixed, prev = [], None
    for a, z in side:
        z = z if prev is None else max(z, prev + 0.002)
        prev = z
        fixed.append((a, max(min(z, z_s), lo)))
    # The floor a shallow V, so its halves never merge into faces across the middle.
    keel = lo - 0.006 * fade(s) * clamp((lo - 0.1) / 0.05) * clamp((s - X0) / 0.01)
    points = [(0.0, keel), (g, lo), (g, lo)] + low[:2] + fixed + [(a_s, z_s)]
    points += framed([(a, max(z, lo)) for a, z in top_points(s)])
    if s < 0.2:
        points = nose(s, points)
    out = []
    for i, (a, z) in enumerate(points):
        x = s + shear(s, a)
        if i <= G_IN and S_A + EPS / 2 < s < S_B - EPS / 2:
            x += RECESS
        out.append((x, a, z))
    return frames(s, out)


def outline_half(s):
    """The nose's outline in plan: the half-width at station s (the corner's round)."""
    d = s - X0
    return W(s) - R_CORNER + math.sqrt(max(R_CORNER**2 - (R_CORNER - min(d, R_CORNER)) ** 2, 0.0))


def inside(s, a):
    """How far a point is inside the nose's outline in plan."""
    d, c = s - X0, W(s) - R_CORNER
    if a <= c:
        return d
    if d >= R_CORNER:
        return W(s) - a
    return R_CORNER - math.hypot(a - c, R_CORNER - d)


def nose(s, points):
    """The ring at the nose: cut to the outline's rounded corner, and the top rounded
    down to it all the way round (the lip's round), so the face flows into the bonnet and
    the fenders. Round the corner the shoulder's and the next two top points sample the
    round; behind it they ease back to their own places."""
    lo = LOW(s)
    am = outline_half(s)
    t = smooth((s - X0 - 0.02) / 0.16)
    _, z_s = points[SHOULDER]
    cap = z_s - lip_drop(0.0)
    out = list(points)
    for i in range(EDGE, CREASE_TOP + 1):
        a, z = points[i]
        out[i] = (min(a, am), max(min(z, cap), lo))
    a, z = out[CREASE_TOP]
    out[CREASE_TOP] = (lerp(am, a, t), lerp(max(cap, lo), z, t))
    for i, inset in ((SHOULDER, 0.005), (FOOT, 0.011), (GTOP, T2[0] - X0)):
        a, z = points[i]
        a = lerp(am - inset, a, t)
        out[i] = (a, max(z - lip_drop(inside(s, a)), lo))
    for i in range(GTOP + 1, len(points)):
        a, z = points[i]
        out[i] = (a, max(z - lip_drop(inside(s, a)), lo))
    return out


def stations():
    xs = [X0, T1[0], 0.005, S_A, S_A + EPS, T2[0], 0.03, 0.04, 0.055, S_B - EPS, S_B, 0.075, S_SEAM, S_FACE, face_s(0.47), 0.145, 0.17, S_CHIN, 0.28, 0.36]
    xs += [0.52, 0.6, 0.7, 0.8, 1.0, 1.2, 1.4, BONNET_END, DOOR[0], 1.45]
    xs += [lerp(*SCREEN, i / 4) for i in range(5)]
    xs += [2.2, 2.3, 2.4, 2.5, 2.6, 2.7, 2.8, DOOR[1], 3.0]
    xs += [lerp(*REAR_GLASS, i / 6) for i in range(7)] + [GLASS_FOOT]
    xs += list(LOUVRES) + list(SCOOP) + [2.96] + FRAME_ENDS
    xs += [4.15, 4.3, 4.42, 4.49, 4.515, TAIL_TOP, PANEL, 4.54, 4.56, 4.575, X1]
    # The rear glass's foot lies over the rear arch: its station stays, the arch's nearer
    # than a centimetre goes.
    keep = [GLASS_FOOT]
    for axle in (0, 1):
        r = RADIUS[axle] + ARCH_CLEARANCE
        arch = [AXLES[axle] - (r - 1e-4) * math.cos(math.pi * i / 12) for i in range(13)]
        xs = [x for x in xs if not (arch[0] - 0.03 < x < arch[-1] + 0.03) or x in keep]
        xs += [x for x in arch if min(abs(x - k) for k in keep) > 0.01]
        xs += [AXLES[axle] - r - 1e-3, AXLES[axle] + r + 1e-3]
    return sorted(set(round(x, 5) for x in xs))


def classify(k, xm):
    """(piece, outside tone, inside tone) of band k between stations around xm."""
    cabin = SCREEN[0] - 0.04 < xm < REAR_GLASS[1] + 0.02
    front, rear = xm < ARCH_STARTS[0], xm > ARCH_ENDS[1]
    if xm < S_SEAM or (xm < S_FACE and k < LOWER):
        if k == 0 and S_A + EPS < xm < S_B - EPS:
            return "Shell", "Dark", "Inside"  # the grille
        return "Shell", "Paint", "Inside"  # the nose: the face, the lip, the corners
    if xm < S_CHIN and k <= WELL:
        return "FrontBumper", "Paint", "Inside"  # the valance
    if xm > 4.42 and k <= WELL:
        return "RearBumper", "Paint", "Inside"
    if k <= 2:
        return "Shell", "Dark", "Carpet"
    if k < ROCKER and S_FACE < xm and front:
        return "FrontBumper", "Paint", "Inside"
    if k < ROCKER and rear:
        return "RearBumper", "Paint", "Inside"
    if k in (EDGE, WELL):
        return "Shell", "Dark", None
    if k == ROCKER and (front and xm > S_FACE or rear):
        return ("FrontBumper" if front else "RearBumper"), "Paint", "Inside"
    inside = "Trim" if cabin else "Inside"
    door = "Door.R" if DOOR[0] <= xm < DOOR[1] else None
    if FOOT <= k < GTOP and SCREEN[0] <= xm < DOOR[1]:
        if not door:
            return "Shell", "Paint", "Trim"  # the A pillar's foot, ahead of the glass's point
        rim = k != FOOT_RIM or xm < FRAME_ENDS[0] or xm > FRAME_ENDS[1]
        return (door, "Metal", "Trim") if rim else (door, "Glass", None)
    if k >= RAIL and SCREEN[0] <= xm < SCREEN[1]:
        rim = k == RAIL or xm < FRAME_ENDS[2] or xm > FRAME_ENDS[3]
        return ("Shell", "Metal", "Trim") if rim else ("Shell", "Glass", None)
    if k >= GLASS and REAR_GLASS[0] <= xm < GLASS_FOOT:
        return ("Shell", "Metal", "Trim") if k == GLASS else ("Shell", "Glass", None)
    if k >= GTOP and SCREEN[1] <= xm < REAR_GLASS[0]:
        return "Shell", "Paint", "Headliner"
    if k >= GTOP and xm < BONNET_END:
        return "Bonnet", "Paint", "Inside"
    if k >= GLASS and REAR_GLASS[1] <= xm < TAIL_TOP:
        return "Hatch", "Paint", "Trim"
    if door and ROCKER <= k <= SHOULDER:
        return door, "Paint", "Trim"
    if xm < DOOR[0] and SILL <= k < GTOP:
        return "Fender.R", "Paint", inside
    return "Shell", "Paint", inside


XS = stations()
RINGS = [ring(s) for s in XS]
WRAP = car.Wrap(P, lambda: (XS, RINGS))


def solid(mesh, rings, tone):
    """`Mesh.solid`, the rings turned so its faces point out."""
    centre = [sum(p[i] for r in rings for p in r) / sum(len(r) for r in rings) for i in range(3)]
    a, b = rings[0], rings[1]
    quad = [a[0], a[1], b[1], b[0]]
    mid = [sum(p[i] for p in quad) / 4 for i in range(3)]
    n = car.normal(quad)
    if sum(n[i] * (mid[i] - centre[i]) for i in range(3)) < 0:
        rings = [list(reversed(r)) for r in rings]
    mesh.solid(rings, tone)


def fillet(a, c, b, r, n=6):
    """The corner c of the plan path a, c, b rounded with radius r: its points."""
    def unit(p, q):
        d = (q[0] - p[0], q[1] - p[1])
        length = math.hypot(*d)
        return d[0] / length, d[1] / length

    u, v = unit(c, a), unit(c, b)
    half = math.acos(max(-1.0, min(1.0, u[0] * v[0] + u[1] * v[1]))) / 2
    t = r / math.tan(half)
    p, q = (c[0] + u[0] * t, c[1] + u[1] * t), (c[0] + v[0] * t, c[1] + v[1] * t)
    bis = unit((0, 0), (u[0] + v[0], u[1] + v[1]))
    m = (c[0] + bis[0] * r / math.sin(half), c[1] + bis[1] * r / math.sin(half))
    a0 = math.atan2(p[1] - m[1], p[0] - m[0])
    a1 = math.atan2(q[1] - m[1], q[0] - m[0])
    d = (a1 - a0 + math.pi) % (2 * math.pi) - math.pi
    return [(m[0] + r * math.cos(a0 + d * i / n), m[1] + r * math.sin(a0 + d * i / n)) for i in range(n + 1)]


def blade(mesh, path, z, out):
    """A chrome bumper blade along `path` ((x, a) in plan, the right half from the
    middle), mirrored into one solid; `out`: -1 the front's (forward is out), 1 the
    rear's."""
    profile = [(-0.03, -0.040), (0.012, -0.036), (0.02, -0.014), (0.02, 0.014), (0.012, 0.036), (-0.03, 0.040)]
    full = [(x, -a) for x, a in reversed(path[1:])] + list(path)
    rings = []
    for i, (x, a) in enumerate(full):
        p0, p1 = full[max(i - 1, 0)], full[min(i + 1, len(full) - 1)]
        tx, ta = p1[0] - p0[0], p1[1] - p0[1]
        n = math.hypot(tx, ta)
        nx, na = out * ta / n, -out * tx / n
        rings.append([P(x + d * nx, a + d * na, z + dz) for d, dz in profile])
    solid(mesh, rings, "Metal")


def patches():
    """What crosses the loft's bands (see "Patches" in `car.py`): the rear glass's top and
    foot, each from the station at its edge to the first beyond its corner's round, the
    frame round the glass and the corners rounded off with the body's paint; the vent
    wing's raked post on the door glass, between its frames, from the station before it
    to the one after."""
    frame, glass = ("Shell", "Metal", "Trim"), ("Shell", "Glass", None)
    layers = [((REAR_FRAME, REAR_FRAME), frame), (None, glass)]
    top, foot = REAR_GLASS[0], GLASS_FOOT
    out = [
        car.rounded_corner(WRAP.surface, x, GLASS, sx, 1, *REAR_ROUND, far, MID, layers, ("Shell", "Paint", "Trim"))
        for x, sx, far in (
            (top, 1, min(s for s in XS if s >= top + REAR_ROUND[0] - 1e-9)),
            (foot, -1, max(s for s in XS if s <= foot - REAR_ROUND[0] + 1e-9)),
        )
    ]
    (f0, t0), (f1, t1) = VENT, (VENT[0] + VENT_POST, VENT[1] + VENT_POST)
    x0, x1 = max(s for s in XS if s <= f0), min(s for s in XS if s >= t1)
    door, post = ("Door.R", "Glass", None), ("Door.R", "Metal", "Trim")
    f, t = FOOT_RIM, TOP_RIM
    out.append(car.Patch(x0, x1, f, t, [
        ([(x0, f), (f0, f), (t0, t), (x0, t)], *door),
        ([(f0, f), (f1, f), (t1, t), (t0, t)], *post),
        ([(f1, f), (x1, f), (x1, t), (t1, t)], *door),
    ]))
    return out


def body(pieces):
    car.loft(pieces, [[P(*p) for p in r] for r in RINGS], XS, classify, weld=True, patches=patches())
    # The firewall, and a dashboard under the windscreen.
    fw = BONNET_END + 0.03
    wall = [P(fw, 0, FLOOR), P(fw, 0.70, FLOOR), P(fw, 0.70, 0.88), P(fw, 0, 0.9)]
    pieces.face("Shell", wall, (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(SCREEN[0] + 0.2, 0.38, 0.82), (0.42, 0.28, 0.1), "Trim")
    # The bumpers: chrome blades round the corners.
    corner = (0.03 + NOSE_SWEEP * 0.812 / 0.8, 0.812)
    path = [(0.03, 0.0), (0.03 + NOSE_SWEEP * 0.4 / 0.8, 0.4)] + fillet((0.03, 0.0), corner, (0.38, 0.835), 0.07) + [(0.38, 0.835)]
    blade(pieces.whole("FrontBumper"), path, BUMPER_Z[0], -1)
    path = [(4.59, 0.0), (4.59, 0.5)] + fillet((4.59, 0.0), (4.59, 0.823), (4.34, 0.831), 0.07) + [(4.34, 0.831)]
    blade(pieces.whole("RearBumper"), path, BUMPER_Z[1], 1)


FRONT, REAR, SIDE = car.FRONT, car.REAR, car.SIDE


def circle(cx, cz, r, n=20):
    return [(cx + r * math.cos(2 * math.pi * i / n), cz + r * math.sin(2 * math.pi * i / n)) for i in range(n)]


def oblong(cx, cz, w, h, n=8):
    r = h / 2
    left = [(cx - w / 2 + r - r * math.sin(math.pi * i / n), cz + r * math.cos(math.pi * i / n)) for i in range(n + 1)]
    right = [(cx + w / 2 - r + r * math.sin(math.pi * i / n), cz - r * math.cos(math.pi * i / n)) for i in range(n + 1)]
    return left + right


def at(s, k):
    """Ring point k at station s: (x, a, z)."""
    return ring(s)[k]


def u_at(s, z):
    """The place along the ring of the side's point at height z, station s."""
    points = ring(s)
    for k in range(SILL, SHOULDER):
        z0, z1 = points[k][2], points[k + 1][2]
        if z0 <= z <= z1 and z1 > z0:
            return k + (z - z0) / (z1 - z0)
    return float(SHOULDER)


def decals(pieces):
    bvh = pieces.bvh()
    on = WRAP.paint

    def paint(name, polygon, view, tone, lift=0.004, cell=0.06):
        car.decal(pieces.mesh(name), bvh, polygon, *view, tone, cell=cell, lift=lift)

    shell = pieces.mesh("Shell")
    # The grille: fine bright bars across the dark opening, two uprights and a diamond in
    # the middle (no badge).
    g, z0, z1 = GRILLE
    zm = (z0 + z1) / 2
    for i in range(1, 6):
        z = lerp(z0, z1, i / 6)
        paint("Shell", strip([(0.0, z), (-(g - 0.012), z)], 0.005), FRONT, "Metal", 0.004, 0.25)
    for a in (0.16, 0.32):
        paint("Shell", strip([(-a, z0 + 0.012), (-a, z1 - 0.012)], 0.008), FRONT, "Trim", 0.006, 0.25)
    paint("Shell", [(0.0, zm + 0.04), (-0.065, zm), (0.0, zm - 0.04)], FRONT, "Metal", 0.008, 0.25)
    paint("Shell", [(0.0, zm + 0.024), (-0.04, zm), (0.0, zm - 0.024)], FRONT, "Dark", 0.010, 0.25)
    # The lamps, each lens in the tone of its job (see "Lamps" in CLAUDE.md).
    # The head lamps: round, in bright rings, on the pods either side of the opening.
    lamp = (-0.636, 0.680)
    paint("Shell", circle(*lamp, 0.088), FRONT, "Metal", 0.004, 0.25)
    paint("Shell", circle(*lamp, 0.073), FRONT, "HeadLamp", 0.007, 0.25)
    # Fog lamps at the grille's outer ends, small and round in bright rings, over its bars.
    fog = (-0.405, 0.686)
    paint("Shell", circle(*fog, 0.046), FRONT, "Metal", 0.008, 0.25)
    paint("Shell", circle(*fog, 0.036), FRONT, "FogLamp", 0.011, 0.25)
    # The indicators: amber oblongs in bright bezels in the valance, under the bumper.
    paint("FrontBumper", oblong(-0.58, 0.39, 0.15, 0.058), FRONT, "Metal", 0.004, 0.25)
    paint("FrontBumper", oblong(-0.58, 0.39, 0.13, 0.042), FRONT, "Indicator", 0.007, 0.25)

    # The tail: one long lamp each side in a bright bezel, split by two bright bars, red
    # for tail, brake and indicator alike (flashing red, as American cars of the time
    # had them); round reverse lamps between it and the plate's recess in the middle.
    for tone, grow, lift in (("Metal", 0.012, 0.004), ("TailTurn", 0.0, 0.007)):
        paint("Shell", oblong(0.545, 0.70, 0.27 + 2 * grow, 0.095 + 2 * grow), REAR, tone, lift, 0.25)
    for a in (0.50, 0.59):
        paint("Shell", strip([(a, 0.657), (a, 0.743)], 0.008), REAR, "Metal", 0.009, 0.25)
    paint("Shell", [(0.0, 0.64), (0.17, 0.64), (0.17, 0.75), (0.0, 0.75)], REAR, "Inside", 0.004, 0.25)
    paint("Shell", circle(0.30, 0.70, 0.040), REAR, "Metal", 0.004, 0.25)
    paint("Shell", circle(0.30, 0.70, 0.031), REAR, "ReverseLamp", 0.007, 0.25)

    door = pieces.mesh("Door.R")
    f, t = FOOT_RIM, TOP_RIM

    # The louvred rear quarter: a dark panel with raked body-coloured slats. (Behind the
    # door there's no frame: the band FOOT_RIM to TOP_RIM is the side's whole height.)
    q0, q1 = LOUVRES
    on(shell, [(q0, f + 0.14), (q1, f + 0.2), (q1, t - 0.2), (q0, t - 0.1)], "Dark", 0.003, (0.3, 1.0))
    for i in range(5):
        x = lerp(q0 + 0.055, q1 - 0.07, i / 4)
        on(shell, [(x + 0.03, f + 0.16), (x + 0.055, f + 0.16), (x - 0.02, t - 0.14), (x - 0.045, t - 0.14)], "Paint", 0.007, (0.3, 1.0))

    # The scoop at the cove's end, ahead of the rear wheel: a dark mouth, a bright lip.
    s0, s1 = SCOOP
    f0, f1 = s0 - 0.035, s1 - 0.003
    mouth = [(f0, u_at(f0, 0.615)), (f1, u_at(f1, 0.545)), (f1, u_at(f1, 0.70)), (f0, u_at(f0, 0.685))]
    on(shell, mouth, "Dark", 0.003, (0.3, 1.0))
    on(shell, [(f1, mouth[1][1]), (f1 + 0.012, u_at(f1 + 0.012, 0.535)), (f1 + 0.012, u_at(f1 + 0.012, 0.708)), (f1, mouth[2][1])], "Metal", 0.004, (0.3, 1.0))

    # The cowl's dark grille.
    on(shell, [(BONNET_END + 0.012, GTOP + 0.3), (SCREEN[0] - 0.012, GTOP + 0.3), (SCREEN[0] - 0.012, MID), (BONNET_END + 0.012, MID)], "Dark", 0.003, (0.3, 1.0))

    # Shut lines: the doors', the bonnet's, the boot lid's.
    for x in DOOR:
        on(door, [(x - 0.003, ROCKER), (x + 0.003, ROCKER), (x + 0.003, FOOT), (x - 0.003, FOOT)], "Dark", 0.002, (0.3, 1.0))
    bonnet_ = pieces.mesh("Bonnet")
    on(bonnet_, [(0.2, GTOP), (BONNET_END, GTOP), (BONNET_END, GTOP + 0.3), (0.2, GTOP + 0.3)], "Dark", 0.002, (0.3, 1.0))
    on(bonnet_, [(BONNET_END - 0.006, GTOP), (BONNET_END, GTOP), (BONNET_END, MID), (BONNET_END - 0.006, MID)], "Dark", 0.002, (0.3, 1.0))
    hatch = pieces.mesh("Hatch")
    on(hatch, [(REAR_GLASS[1], GLASS_RIM), (TAIL_TOP - 0.01, GLASS_RIM), (TAIL_TOP - 0.01, GLASS_RIM + 0.15), (REAR_GLASS[1], GLASS_RIM + 0.15)], "Dark", 0.002, (0.3, 1.0))
    on(hatch, [(TAIL_TOP - 0.016, GLASS_RIM), (TAIL_TOP - 0.01, GLASS_RIM), (TAIL_TOP - 0.01, MID), (TAIL_TOP - 0.016, MID)], "Dark", 0.002, (0.3, 1.0))

    # The door handle: a bright pull under the belt.
    centre = WRAP.surface(DOOR[1] - 0.15, CREASE_TOP + 0.72)
    door.box((centre.x + 0.008, centre.y, centre.z), (0.022, 0.13, 0.022), "Metal")


# The driver's eye (the chassis' `eye`, `catalogue/chassis.rs`): x, a, z; the driver sits
# on the left. The mirrors are aimed for it (see "Mirrors" in CLAUDE.md).
EYE = Vector((2.64, -0.36, 1.05))
# The door mirrors: the glass's radius, and how much wider each (left, right) shows than flat
# glass would (convex mirrors; the file's "convex" line).
DOOR_GLASS = 0.06
CONVEX = (35, 70)


def aimed(m, view):
    """The normal of glass at `m` that shows the eye what lies along `view` from it."""
    return ((EYE - m).normalized() + view.normalized()).normalized()


def across(n):
    """Two directions in a glass facing `n`: up it, and across it."""
    v = (Vector((0.0, 0.0, 1.0)) - n * n.z).normalized()
    return v, n.cross(v)


def glass_face(mesh, points, n, tone):
    """A face through `points` (build coordinates) turned to face `n`."""
    points = [P(*p) for p in points]
    if car.normal(points).dot(Vector(P(*n)) - Vector(P(0, 0, 0))) < 0:
        points = list(reversed(points))
    mesh.face(points, tone)


def door_mirror(pieces, side):
    """A door mirror (`side` -1 the left, 1 the right): a round chrome cup on a stalk at
    the door's front corner, its round glass aimed for the driver: behind and a little out,
    the car's flank just in view at its inner edge."""
    mesh = pieces.whole("Mirror.L" if side < 0 else "Mirror.R")
    x = DOOR[0] + 0.24
    _, base, foot = at(x, FOOT)
    m = Vector((x, side * (base + 0.2), foot + 0.085))
    # The view's half-width (rad) as the eye sees it, widened, and the flank behind (in).
    half = (1 + CONVEX[side > 0] / 100) * DOOR_GLASS / (m - EYE).length
    flank = math.atan2(abs(m.y) - HALF, 4.0 - x)
    out, down = 0.7 * half - flank, -0.02
    view = Vector((math.cos(out) * math.cos(down), side * math.sin(out) * math.cos(down), math.sin(down)))
    n = aimed(m, view)
    v, w = across(n)

    def disc(c, r, k=12):
        return [c + (w * math.cos(2 * math.pi * i / k) + v * math.sin(2 * math.pi * i / k)) * r for i in range(k)]

    # The stalk meets the cup's back, ahead of the glass: from the seat it stays out of the
    # glass's way (under the glass it hid the flank's view). It rises out of the door's
    # top, its root sunk into the paint under the glass's foot, so it's bolted on rather
    # than hanging beside the glass.
    stalk = [(0.012, -0.03), (-0.012, -0.03), (-0.01, 0.0), (0.01, 0.0)]
    xs = m.x - n.x * 0.05
    solid(mesh, [section(xs, side * (base - 0.01), foot - 0.005, stalk), section(xs, side * (base + 0.16), m.z, stalk)], "Metal")
    cup = [disc(m - n * 0.004, DOOR_GLASS + 0.007), disc(m - n * 0.035, DOOR_GLASS + 0.002), disc(m - n * 0.06, 0.035)]
    solid(mesh, [[P(*p) for p in ring] for ring in cup], "Metal")
    glass_face(mesh, disc(m, DOOR_GLASS), n, "Mirror")


def interior_mirror(pieces):
    """The rear-view mirror under the roof's front edge: a dark housing on a stem, its
    glass aimed for the driver at the rear glass's middle as seen from it (its upper
    half: the fastback's glass slopes far)."""
    mesh = pieces.whole("Shell")
    x = SCREEN[1] + 0.09
    top = UP(x)
    m = Vector((x, 0.0, top - 0.115))
    n = aimed(m, Vector((3.5, 0.0, UP(3.5) + 0.04)) - m)
    v, w = across(n)

    def rounded(c, half_w, half_h, cut):
        """An oblong with its corners cut, round its middle `c` in the glass's plane."""
        hw, hh = half_w, half_h
        corners = [(hw, cut - hh), (hw, hh - cut), (hw - cut, hh), (cut - hw, hh), (-hw, hh - cut), (-hw, cut - hh), (cut - hw, -hh), (hw - cut, -hh)]
        return [c + w * a + v * b for a, b in corners]

    housing = [rounded(m - n * 0.004, 0.122, 0.037, 0.014), rounded(m - n * 0.03, 0.112, 0.03, 0.012)]
    solid(mesh, [[P(*p) for p in ring] for ring in housing], "Dark")
    foot = m - n * 0.02 + v * 0.03

    def square(c):
        return [c + Vector((dx, da, 0.0)) for dx, da in ((0.006, 0.006), (-0.006, 0.006), (-0.006, -0.006), (0.006, -0.006))]

    solid(mesh, [[P(*p) for p in square(foot)], [P(*p) for p in square(Vector((x - 0.01, 0.0, top + 0.004)))]], "Dark")
    glass_face(mesh, rounded(m, 0.115, 0.03, 0.012), n, "Mirror")


def mirror(pieces):
    """The mirrors (`Mirror` their glass): a door mirror each side and the interior one."""
    door_mirror(pieces, -1)
    door_mirror(pieces, 1)
    interior_mirror(pieces)


def side_at(s, z):
    """How far out the side is at station s, height z (on the ring's side points)."""
    points = [(a, zz) for _, a, zz in ring(s)[SILL : SHOULDER + 1]]
    if z <= points[0][1]:
        return points[0][0]
    for (a0, z0), (a1, z1) in zip(points, points[1:]):
        if z0 <= z <= z1 and z1 > z0:
            return lerp(a0, a1, (z - z0) / (z1 - z0))
    return points[-1][0]


# The widebody flares: bolt-on, as racing pony cars of the late sixties wore them, a lip
# round each arch standing out for wider tires, its flange screwed to the body. The
# section (out from the arch's edge, out from the body), round from the flange's top
# edge on the body to the lip and back under it; the flange's foot sits a little inside
# the body, so no gap shows.
FLARE = [(0.062, -0.004), (0.058, 0.009), (0.034, 0.030), (0.012, 0.044), (0.0, 0.047), (-0.008, 0.042), (-0.008, -0.004)]
FLARE_UNDER = 4  # the bands from this point on face the wheel: dark
FLARE_FOOT = 0.25  # the flares run down to here at the arch's ends
FLARE_RIVETS = 11


def flare(mesh, axle):
    """A bolt-on flare round `axle`'s arch (a solid on its own, see `FLARE`), with bright
    rivets along its flange."""
    r = RADIUS[axle] + ARCH_CLEARANCE + 0.004
    cx, cz = AXLES[axle], RADIUS[axle]
    # Its path round the arch (station, height, out from the arch's middle), front foot to
    # rear foot.
    path = [(cx - r, FLARE_FOOT, (-1.0, 0.0))]
    for i in range(25):
        t = math.pi * (1 - i / 24)
        path.append((cx + r * math.cos(t), cz + r * math.sin(t), (math.cos(t), math.sin(t))))
    path.append((cx + r, FLARE_FOOT, (1.0, 0.0)))

    def point(s, z, n, out, side):
        ps, pz = s + n[0] * out, z + n[1] * out
        return P(ps, side_at(ps, pz) + side, pz)

    rings = [[point(s, z, n, out, side) for out, side in FLARE] for s, z, n in path]
    for a, b in zip(rings, rings[1:]):
        middle = Vector([sum(p[i] for p in a + b) / (2 * len(a)) for i in range(3)])
        for k in range(len(FLARE)):
            j = (k + 1) % len(FLARE)
            quad = [a[k], a[j], b[j], b[k]]
            centre = Vector([sum(p[i] for p in quad) / 4 for i in range(3)])
            if car.normal(quad).dot(centre - middle) < 0:
                quad.reverse()
            mesh.face(quad, "Dark" if k >= FLARE_UNDER else "Paint")
    for ring_, ahead in ((rings[0], rings[1]), (rings[-1], rings[-2])):
        cap = list(ring_)
        if car.normal(cap).dot(Vector(cap[0]) - Vector(ahead[0])) < 0:
            cap.reverse()
        mesh.face(cap, "Paint")
    # The rivets: small bright heads along the flange.
    for i in range(FLARE_RIVETS):
        t = math.pi * (0.04 + 0.92 * i / (FLARE_RIVETS - 1))
        n = (-math.cos(t), math.sin(t))
        s, z = cx + r * n[0], cz + r * n[1]
        head = point(s, z, n, 0.05, 0.018)
        mesh.box(head, (0.009, 0.009, 0.009), "Metal")


def wide(pieces):
    """The widebody pieces: the widebody fender is the stock fender's welded skin as it is
    (`Pieces.stand_in`, so swapping fenders never opens a seam) with a bolt-on flare on
    its arch; the rear flares are the same flares on their own, over the shell's rear
    arches. Made after the decals, so none is cast onto them."""
    flare(pieces.stand_in("WideFender.R", "Fender.R"), 0)
    flare(pieces.mesh("RearFlare.R"), 1)


def add_ons(pieces):
    # Front lip: a chin spoiler under the valance from arch to arch, dark underneath.
    z0 = LOW(S_CHIN) - 0.008
    front = [(0.17 + NOSE_SWEEP * a / 0.8 * 0.5, a) for a in (0.0, 0.3, 0.55, 0.72)]
    plan = front + [(0.25, 0.80), (0.33, 0.815), (ARCH_STARTS[0] - 0.01, 0.825)]
    plan += [(ARCH_STARTS[0] - 0.01, 0.74), (0.30, 0.66), (0.26, 0.0)]
    pieces.mesh("FrontLip").slab([P(x, a, 0)[:2] for x, a in plan], z0 - 0.014, z0, "Paint", "Dark")
    # Side skirts: a sill extension between the arches.
    profile = [(-0.05, 0.125), (0.012, 0.125), (0.02, 0.145), (0.004, 0.24), (-0.012, 0.27)]
    xs = [ARCH_ENDS[0] + 0.012 + (ARCH_STARTS[1] - ARCH_ENDS[0] - 0.024) * i / 6 for i in range(7)]
    solid(pieces.mesh("SideSkirt.R"), [[P(x, W(x) + da, z) for da, z in profile] for x in xs], "Paint")
    # Boot lid spoiler: a ducktail along the lid's rear edge.
    x0, x1 = 4.36, TAIL_TOP
    rings = []
    for a in (-0.61, -0.45, -0.2, 0.0, 0.2, 0.45, 0.61):
        drop = 0.008 * (abs(a) / 0.6) ** 2
        z_0, z_1 = UP(x0) - drop, UP(x1) - drop
        lip = [(x1 - x0, -0.008), (0.0, -0.004), (0.0, 0.004), (x1 - x0 + 0.012, 0.055)]
        rings.append([P(x0 + dx, a, lerp(z_0, z_1, clamp(dx / (x1 - x0))) + dz) for dx, dz in lip])
    solid(pieces.whole("RearSpoiler"), rings, "Paint")
    # The wing: an aerofoil on two stands from the boot lid, with end plates.
    mesh = pieces.whole("RearWing")
    zt = UP(x0)
    span, chord, lift = 0.70, 0.22, 0.15
    foil = [(chord, 0.018), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.026)]
    solid(mesh, [section(x0 - 0.06, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        a = side * 0.4
        stand = [(0.08, 0.0), (-0.02, 0.0), (-0.02, lift * 0.4), (0.02, lift + 0.01), (0.10, lift + 0.01), (0.06, lift * 0.4)]
        solid(mesh, [section(x0 - 0.04, a - 0.006, zt - 0.012, stand), section(x0 - 0.04, a + 0.006, zt - 0.012, stand)], "Dark")
        plate = [(chord + 0.03, -0.04), (-0.01, -0.04), (-0.01, 0.06), (chord + 0.03, 0.06)]
        solid(mesh, [section(x0 - 0.06, side * span - 0.004, zt + lift, plate), section(x0 - 0.06, side * span + 0.004, zt + lift, plate)], "Paint")
    # Diffuser: a panel under the rear valance rising to the tail, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1 = ARCH_ENDS[1] + 0.05, 4.5
    z0, z1 = LOW(x0) - 0.012, LOW(x1) - 0.012
    panel = [(x1 - x0, z1 - z0 - 0.008), (0.0, -0.008), (0.0, 0.0), (x1 - x0, z1 - z0)]
    solid(mesh, [section(x0, a, z0, panel) for a in (-0.6, 0.6)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.07), (0.05, -0.006), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        solid(mesh, [section(x0, a - 0.004, z0, strake), section(x0, a + 0.004, z0, strake)], "Dark")


def build():
    car.reset()
    pieces = car.Pieces()
    body(pieces)
    decals(pieces)
    wide(pieces)
    mirror(pieces)
    add_ons(pieces)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build()
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], wide=args["wide"], smooth=SMOOTH)
