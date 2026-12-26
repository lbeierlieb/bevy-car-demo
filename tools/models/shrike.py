"""The Shrike: a rear-engined 2+2 sports coupé of the twenty-twenties, of the character of
the rear-engined coupé of 2020 (proportions from published dimensions and photographs): a
low nose whose lid dips between raised wings, upright oval lamps on the wings' fronts, a
roof peaking over the driver and falling in one line to the tail, teardrop side glass, a
waist between the wheels and wide haunches, one light bar across the tail, big wheels
filling their openings. No badges, lettering or real car's details: its lamps' light (a
slot under a long arc), intakes, dark lower tail and wheels are its own.

    tools/models/build.sh shrike [--render DIR [--add-ons] [--wide] [--views ...]]  (renders smooth always)

How it is made: unlike the lofted cars, the whole outer skin is one smooth sheet draped
over the car (`surface.py`, read its header first): `ROWS` is its net. What one sees on it
is drawn as lines in the side, top, front or rear view (`Body`), cut into the sheet as
edges of its mesh, and each region gets its piece and tone (`Body.kind`). Openings are
regions pressed in, the lamps' glasses regions pressed out. `surface.underneath` closes the skin
with the wheel wells and the floor. Shut lines, slats, fins and the lamps' insides are
details lifted off it (`details`).

To change its shape, move points of `ROWS` (a row's corners in the wheels' openings are
never seen, but the rows must keep their order there, or the sheet folds); to change what
is drawn on it, the outlines (`DAYLIGHT`, `SCREEN`, `LID`...). `GRID` is how fine the mesh
is.

Coordinates while building: x from the nose (the front bumper's face), a across to the
right, z up; `P` turns them into Blender's.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402
from mathutils import Vector  # noqa: E402

import surface  # noqa: E402
import carving  # noqa: E402
from carving import Skin  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, ellipse, inset  # noqa: E402

# Shaded smooth in the game and the renders (the file's "smooth" line): sharp where faces
# meet at more than this (degrees) or two tones meet.
SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/chassis.rs`, `shrike()`): the 3.6's staggered wheels.
LENGTH = 4.52
FRONT_OVERHANG = 1.00
WHEELBASE = 2.45
TRACK = (1.59, 1.56)
RADIUS = (0.3353, 0.3455)  # 235/40 R19, 305/30 R20
TIRE_WIDTH = (0.235, 0.305)
# The wide trims' wheels (for the renders with --wide).
WIDE_TRACK = (1.61, 1.61)
WIDE_RADIUS = (0.3433, 0.3515)
WIDE_TIRE = (0.255, 0.325)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_R = (RADIUS[0] + 0.030, RADIUS[1] + 0.030)  # the openings, close round the tires
ARCH_UP = 0.006  # their middle this far over the wheels'
WELL_CLEARANCE = (0.14, 0.03)  # inside the wheels: the front ones steer
# The floor between the wheels: the chassis' `floor`, and how far out it's flat (x, a).
PAN = (0.120, [(0.72, 0.42), (1.34, 0.42), (1.42, 0.72), (3.02, 0.72), (3.07, 0.56), (3.46, 0.56)])

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section
lerp, solid = car.lerp, car.solid

# --- The sheet's net -------------------------------------------------------------------
#
# Thirteen columns from the middle (0) outwards. Over the front lid: 3, 4 the valley
# between lid and wing, 6 the wing's crest, 8 to 10 the wing's side; along the cabin: 3 the
# screens' edge, 4 the side glass's top, 7 its foot (the belt), 8 the shoulder, 10 the widest
# line, 12 the sill. The front rows run round the nose into the front wheel's opening, the
# last ones round the tail into the rear wheel's.


def level(x, points):
    """A row straight across at station `x`."""
    return [(x, a, z) for a, z in points]


# The nose and the tail in plan: how far behind the tip at each column, and across.
NOSE = [(0.0, 0.0), (0.013, 0.22), (0.052, 0.42), (0.102, 0.56), (0.158, 0.66), (0.225, 0.74), (0.305, 0.80), (0.395, 0.845), (0.49, 0.875), (0.585, 0.895), (0.67, 0.908), (0.74, 0.915), (0.80, 0.917)]
TAIL = [(0.000, 0.000), (0.018, 0.240), (0.070, 0.450), (0.130, 0.590), (0.200, 0.690), (0.284, 0.770), (0.374, 0.830), (0.474, 0.872), (0.575, 0.900), (0.672, 0.918), (0.755, 0.928), (0.830, 0.932), (0.880, 0.932)]


def round_nose(back, z, rise=0.0, narrow=0.0):
    """A row round the nose: `back` behind the tip, at height `z`, `rise` higher (and
    `narrow` further in) at its outer end."""
    return [(x + back * (1 - 0.6 * i / 12), a - narrow * (a / 0.917) ** 4, z + rise * (i / 12) ** 2) for i, (x, a) in enumerate(NOSE)]


def round_tail(back, z, rise=0.0, narrow=0.0):
    return [(LENGTH - x - back * (1 - 0.6 * i / 12), a - narrow * (a / 0.932) ** 4, z + rise * (i / 12) ** 2) for i, (x, a) in enumerate(TAIL)]


ROWS = [
    # The front bumper, from its lower edge up.
    round_nose(0.062, 0.136, 0.02, 0.020),
    round_nose(0.014, 0.150, 0.02, 0.004),
    round_nose(0.030, 0.195, 0.03),
    round_nose(0.034, 0.260, 0.04),
    round_nose(0.016, 0.345, 0.05),
    round_nose(0.0, 0.425, 0.05),
    round_nose(0.012, 0.492, 0.03),
    round_nose(0.047, 0.546, 0.014),
    # Under the lamps, the lid's front edge.
    [(0.130, 0, 0.584), (0.142, 0.210, 0.584), (0.178, 0.400, 0.583), (0.222, 0.530, 0.584), (0.268, 0.630, 0.587), (0.334, 0.715, 0.588), (0.412, 0.778, 0.588), (0.490, 0.827, 0.587), (0.570, 0.863, 0.586), (0.645, 0.889, 0.585), (0.720, 0.905, 0.584), (0.790, 0.914, 0.584), (0.860, 0.918, 0.586)],
    # Over the lamps: the wing rising out of the nose.
    [(0.268, 0, 0.627), (0.278, 0.200, 0.626), (0.302, 0.380, 0.625), (0.328, 0.505, 0.634), (0.356, 0.605, 0.664), (0.402, 0.690, 0.671), (0.460, 0.758, 0.665), (0.528, 0.813, 0.654), (0.602, 0.856, 0.640), (0.677, 0.886, 0.624), (0.752, 0.904, 0.612), (0.826, 0.915, 0.606), (0.900, 0.919, 0.605)],
    [(0.430, 0, 0.685), (0.438, 0.200, 0.683), (0.454, 0.375, 0.679), (0.468, 0.490, 0.690), (0.488, 0.580, 0.738), (0.522, 0.660, 0.760), (0.570, 0.732, 0.756), (0.627, 0.793, 0.738), (0.690, 0.842, 0.709), (0.755, 0.878, 0.676), (0.819, 0.902, 0.646), (0.880, 0.914, 0.626), (0.940, 0.919, 0.616)],
    [(0.610, 0, 0.736), (0.615, 0.200, 0.734), (0.628, 0.372, 0.727), (0.642, 0.485, 0.740), (0.655, 0.570, 0.792), (0.677, 0.650, 0.824), (0.707, 0.724, 0.823), (0.744, 0.788, 0.799), (0.787, 0.840, 0.758), (0.835, 0.878, 0.714), (0.884, 0.902, 0.672), (0.930, 0.915, 0.638), (0.975, 0.920, 0.616)],
    [(0.820, 0, 0.784), (0.823, 0.200, 0.782), (0.832, 0.370, 0.773), (0.842, 0.485, 0.787), (0.853, 0.572, 0.828), (0.866, 0.650, 0.853), (0.882, 0.722, 0.852), (0.900, 0.788, 0.830), (0.920, 0.841, 0.790), (0.940, 0.880, 0.740), (0.962, 0.904, 0.692), (0.983, 0.916, 0.650), (1.000, 0.921, 0.615)],
    [(1.040, 0, 0.831), (1.040, 0.200, 0.829), (1.043, 0.375, 0.819), (1.046, 0.495, 0.826), (1.050, 0.582, 0.856), (1.052, 0.657, 0.876), (1.053, 0.724, 0.875), (1.053, 0.788, 0.854), (1.052, 0.842, 0.812), (1.050, 0.881, 0.757), (1.046, 0.906, 0.704), (1.041, 0.918, 0.654), (1.035, 0.921, 0.610)],
    [(1.215, 0, 0.866), (1.220, 0.200, 0.864), (1.238, 0.385, 0.855), (1.255, 0.515, 0.857), (1.265, 0.602, 0.877), (1.268, 0.672, 0.892), (1.264, 0.732, 0.890), (1.253, 0.791, 0.869), (1.234, 0.843, 0.827), (1.207, 0.881, 0.767), (1.170, 0.905, 0.706), (1.126, 0.916, 0.648), (1.078, 0.920, 0.592)],
    # The lid's rear edge and the windscreen's foot, swept back to the sides.
    [(1.325, 0, 0.888), (1.340, 0.200, 0.886), (1.392, 0.400, 0.879), (1.445, 0.560, 0.881), (1.465, 0.632, 0.897), (1.463, 0.688, 0.905), (1.450, 0.737, 0.902), (1.428, 0.791, 0.882), (1.396, 0.842, 0.840), (1.352, 0.878, 0.775), (1.292, 0.898, 0.700), (1.218, 0.909, 0.615), (1.135, 0.914, 0.530)],
    [(1.380, 0, 0.903), (1.400, 0.200, 0.900), (1.463, 0.410, 0.895), (1.540, 0.596, 0.901), (1.575, 0.662, 0.914), (1.575, 0.704, 0.916), (1.562, 0.740, 0.909), (1.540, 0.790, 0.886), (1.510, 0.840, 0.844), (1.468, 0.874, 0.772), (1.402, 0.892, 0.672), (1.310, 0.901, 0.545), (1.195, 0.905, 0.390)],
    [(1.440, 0, 0.938), (1.462, 0.200, 0.935), (1.530, 0.420, 0.928), (1.620, 0.607, 0.930), (1.700, 0.680, 0.965), (1.715, 0.712, 0.950), (1.712, 0.739, 0.920), (1.700, 0.767, 0.888), (1.642, 0.838, 0.842), (1.608, 0.870, 0.768), (1.552, 0.886, 0.646), (1.450, 0.890, 0.455), (1.290, 0.884, 0.205)],
    # Up the windscreen; the side from here on straight across.
    [(1.610, 0, 1.043), (1.630, 0.195, 1.037), (1.690, 0.405, 1.017), (1.760, 0.600, 1.000), (1.795, 0.680, 0.982), (1.805, 0.708, 0.950), (1.805, 0.732, 0.918), (1.800, 0.756, 0.884), (1.795, 0.824, 0.840), (1.783, 0.862, 0.766), (1.755, 0.881, 0.644), (1.700, 0.878, 0.442), (1.615, 0.866, 0.152)],
    [(1.820, 0, 1.153), (1.836, 0.190, 1.146), (1.880, 0.390, 1.122), (1.930, 0.560, 1.085), (1.950, 0.640, 1.050), (1.955, 0.676, 0.998), (1.955, 0.712, 0.941), (1.955, 0.746, 0.884), (1.955, 0.814, 0.840), (1.950, 0.854, 0.765), (1.942, 0.877, 0.638), (1.922, 0.871, 0.434), (1.895, 0.859, 0.150)],
    [(2.020, 0, 1.236), (2.032, 0.193, 1.229), (2.062, 0.384, 1.213), (2.095, 0.528, 1.190), (2.110, 0.600, 1.145), (2.110, 0.662, 1.056), (2.110, 0.702, 0.967), (2.110, 0.741, 0.886), (2.110, 0.814, 0.842), (2.110, 0.853, 0.763), (2.110, 0.877, 0.636), (2.110, 0.870, 0.432), (2.110, 0.858, 0.150)],
    [(2.220, 0, 1.277), (2.225, 0.191, 1.272), (2.240, 0.378, 1.258), (2.255, 0.519, 1.238), (2.260, 0.592, 1.186), (2.260, 0.653, 1.084), (2.260, 0.695, 0.981), (2.260, 0.737, 0.888), (2.260, 0.812, 0.845), (2.260, 0.851, 0.762), (2.260, 0.875, 0.634), (2.260, 0.868, 0.430), (2.260, 0.856, 0.150)],
    [(2.460, 0, 1.290), (2.460, 0.191, 1.285), (2.460, 0.376, 1.271), (2.460, 0.515, 1.250), (2.460, 0.587, 1.198), (2.460, 0.648, 1.094), (2.460, 0.691, 0.988), (2.460, 0.735, 0.893), (2.460, 0.810, 0.848), (2.460, 0.850, 0.763), (2.460, 0.875, 0.633), (2.460, 0.868, 0.430), (2.460, 0.855, 0.150)],
    [(2.700, 0, 1.279), (2.700, 0.191, 1.274), (2.700, 0.374, 1.260), (2.700, 0.513, 1.237), (2.700, 0.586, 1.183), (2.700, 0.646, 1.084), (2.700, 0.688, 0.988), (2.700, 0.733, 0.903), (2.700, 0.810, 0.856), (2.700, 0.856, 0.768), (2.700, 0.883, 0.634), (2.700, 0.874, 0.430), (2.700, 0.858, 0.150)],
    [(2.930, 0, 1.249), (2.930, 0.190, 1.244), (2.930, 0.370, 1.229), (2.930, 0.507, 1.204), (2.930, 0.580, 1.149), (2.930, 0.639, 1.058), (2.930, 0.680, 0.981), (2.930, 0.730, 0.914), (2.930, 0.810, 0.866), (2.930, 0.869, 0.778), (2.930, 0.901, 0.640), (2.930, 0.892, 0.432), (2.930, 0.871, 0.150)],
    [(3.150, 0, 1.204), (3.150, 0.189, 1.198), (3.150, 0.363, 1.179), (3.150, 0.493, 1.147), (3.150, 0.567, 1.093), (3.150, 0.628, 1.021), (3.150, 0.670, 0.968), (3.150, 0.729, 0.924), (3.150, 0.817, 0.880), (3.152, 0.888, 0.797), (3.158, 0.924, 0.664), (3.172, 0.918, 0.450), (3.200, 0.904, 0.160)],
    [(3.360, 0, 1.145), (3.360, 0.189, 1.138), (3.360, 0.356, 1.114), (3.360, 0.476, 1.074), (3.360, 0.551, 1.024), (3.360, 0.615, 0.975), (3.360, 0.666, 0.944), (3.360, 0.736, 0.920), (3.360, 0.826, 0.887), (3.360, 0.901, 0.814), (3.362, 0.937, 0.713), (3.366, 0.938, 0.580), (3.372, 0.932, 0.430)],
    [(3.570, 0, 1.088), (3.570, 0.190, 1.080), (3.570, 0.353, 1.055), (3.570, 0.471, 1.016), (3.570, 0.549, 0.972), (3.570, 0.616, 0.935), (3.570, 0.673, 0.913), (3.570, 0.747, 0.894), (3.566, 0.832, 0.865), (3.558, 0.905, 0.804), (3.542, 0.937, 0.724), (3.515, 0.940, 0.638), (3.470, 0.936, 0.560)],
    [(3.780, 0, 1.024), (3.780, 0.191, 1.015), (3.780, 0.354, 0.992), (3.780, 0.473, 0.957), (3.780, 0.553, 0.924), (3.778, 0.622, 0.899), (3.774, 0.686, 0.882), (3.765, 0.760, 0.863), (3.748, 0.836, 0.832), (3.720, 0.899, 0.778), (3.640, 0.930, 0.724), (3.595, 0.938, 0.655), (3.530, 0.937, 0.598)],
    [(3.985, 0, 0.955), (3.982, 0.193, 0.948), (3.974, 0.360, 0.928), (3.963, 0.480, 0.904), (3.950, 0.562, 0.883), (3.934, 0.633, 0.866), (3.914, 0.700, 0.853), (3.885, 0.773, 0.838), (3.845, 0.838, 0.812), (3.793, 0.891, 0.768), (3.700, 0.923, 0.722), (3.640, 0.936, 0.660), (3.565, 0.938, 0.612)],
    [(4.180, 0, 0.888), (4.172, 0.197, 0.885), (4.150, 0.370, 0.878), (4.121, 0.497, 0.870), (4.089, 0.582, 0.862), (4.052, 0.655, 0.853), (4.007, 0.722, 0.844), (3.951, 0.784, 0.832), (3.889, 0.841, 0.806), (3.821, 0.884, 0.764), (3.737, 0.913, 0.714), (3.668, 0.932, 0.657), (3.590, 0.938, 0.617)],
    # The engine lid's lip: a small duck's tail, and the light bar's band under it.
    [(4.325, 0, 0.852), (4.314, 0.210, 0.850), (4.278, 0.395, 0.846), (4.233, 0.525, 0.842), (4.184, 0.613, 0.838), (4.125, 0.690, 0.834), (4.056, 0.755, 0.829), (3.983, 0.810, 0.819), (3.912, 0.855, 0.799), (3.838, 0.890, 0.757), (3.762, 0.916, 0.704), (3.688, 0.932, 0.652), (3.607, 0.937, 0.617)],
    [(4.405, 0, 0.832), (4.390, 0.222, 0.830), (4.346, 0.420, 0.825), (4.290, 0.555, 0.819), (4.227, 0.648, 0.813), (4.154, 0.726, 0.807), (4.072, 0.788, 0.800), (3.989, 0.836, 0.790), (3.920, 0.872, 0.772), (3.848, 0.900, 0.741), (3.778, 0.920, 0.690), (3.700, 0.932, 0.643), (3.617, 0.936, 0.610)],
    [(4.425, 0, 0.777), (4.409, 0.228, 0.776), (4.361, 0.432, 0.772), (4.303, 0.569, 0.767), (4.236, 0.664, 0.762), (4.158, 0.743, 0.756), (4.074, 0.804, 0.749), (3.989, 0.850, 0.739), (3.922, 0.883, 0.720), (3.852, 0.908, 0.692), (3.785, 0.924, 0.655), (3.703, 0.933, 0.620), (3.622, 0.936, 0.588)],
    round_tail(0.052, 0.690, -0.12),
    round_tail(0.022, 0.595, -0.085),
    round_tail(0.014, 0.525, -0.07),
    round_tail(0.0, 0.462, -0.05),
    round_tail(0.012, 0.385, -0.025, 0.004),
    round_tail(0.055, 0.285, 0.01, 0.016),
    round_tail(0.135, 0.205, 0.03, 0.034),
]


def lips(points, normals):
    """The wheel openings' lips: the side swells out a little round each arch."""
    out = points.copy()
    for axle in (0, 1):
        r = np.hypot(points[:, 0] - AXLES[axle], points[:, 2] - RADIUS[axle] - ARCH_UP)
        swell = 0.010 * np.exp(-(((r - ARCH_R[axle]) / 0.055) ** 2)) * np.clip(normals[:, 1], 0, 1) ** 2
        out[:, 1] += swell
    return out


def corners(points, normals):
    """The tail's corners a touch fuller, clear of the turbo's charge pipes as `space.py` measures."""
    far = ((points - (4.36, 0.62, 0.60)) ** 2).sum(axis=1)
    return points + normals * (0.0045 * np.exp(-far / 0.18**2))[:, None]


SHEET = surface.Sheet(surface.fair(ROWS, 0.003), mods=[lips, corners])

# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.11  # the lines' corners about this far apart

# From the side: the side glass with its frame, the B pillar, the door.
# (Its front edge, along the windscreen's pillar, bends one way only, down into the corner.)
DAYLIGHT = [(1.692, 0.901, 0), (1.782, 0.962), (1.862, 1.014), (1.944, 1.063), (2.028, 1.108), (2.108, 1.142), (2.186, 1.166), (2.270, 1.181), (2.360, 1.188), (2.460, 1.188), (2.580, 1.180), (2.690, 1.169), (2.900, 1.126), (3.090, 1.066), (3.240, 1.006), (3.325, 0.968), (3.338, 0.950), (3.310, 0.938), (3.100, 0.926), (2.800, 0.914), (2.400, 0.903), (2.000, 0.900)]
PILLAR = ((2.800, 0.85), (2.738, 1.25))  # its middle, foot to top
DOOR = [(1.548, 0.902, 0), (1.534, 0.70), (1.530, 0.45), (1.543, 0.32), (1.605, 0.262), (1.800, 0.250), (2.300, 0.252), (2.500, 0.282), (2.660, 0.375), (2.768, 0.510), (2.820, 0.680), (2.816, 0.800), (2.794, 0.94, 0)]
# From above: the windscreen, the rear glass, the lids.
FOOT = (1.622, 0.648)  # the windscreen's lower corner
SCREEN = [(1.412, 0, 0), (1.434, 0.20), (1.496, 0.40), (1.572, 0.565), (1.608, 0.632), (1.636, 0.655), (1.690, 0.654), (1.880, 0.612), (1.985, 0.586), (2.044, 0.562), (2.082, 0.505), (2.094, 0.40), (2.088, 0.20), (2.082, 0, 0)]
REAR_GLASS = [(2.955, 0, 0), (2.958, 0.20), (2.968, 0.345), (2.998, 0.420), (3.062, 0.450), (3.160, 0.458), (3.300, 0.459), (3.600, 0.454), (3.730, 0.450), (3.790, 0.415), (3.803, 0.20), (3.803, 0, 0)]
# (The lid's side: ahead of it the lid ends at the bumper's edge.)
LID = [(0.200, 0.424), (0.300, 0.447), (0.450, 0.474), (0.650, 0.503), (0.900, 0.540), (1.200, 0.590), (1.460, 0.642, 0), (1.400, 0.420), (1.344, 0.20), (1.328, 0, 0)]
GRILLE = [(3.822, 0, 0.0), (3.818, 0.445, 0.030), (3.990, 0.445, 0.045), (4.002, 0, 0.0)]
# From ahead: the intakes. From behind: the plate's recess, the dark lower part's edge.
# (corners and their rounding)
INTAKE = [(0, 0.213, 0), (0.402, 0.215, 0.035), (0.345, 0.356, 0.030), (0, 0.362, 0)]
SIDE_INTAKE = [(0.472, 0.220, 0.035), (0.775, 0.236, 0.050), (0.830, 0.452, 0.035), (0.388, 0.430, 0.028)]
PLATE = [(0, 0.482, 0), (0.270, 0.482, 0.012), (0.270, 0.604, 0.012), (0, 0.604, 0)]
# The dark lower part: from the middle's top out to the corner's vent, in under it, and
# down to the lower edge beside the diffuser.
VALANCE = [(0, 0.420, 0), (0.520, 0.424, 0.10), (0.842, 0.440, 0.030), (0.800, 0.290, 0.035), (0.570, 0.268, 0.04), (0.530, 0.150, 0)]
# Rows of the net: the front bumper's upper edge, the engine lid's rear edge, the light
# bar's lower edge.
BUMPER, LIP, BAR = 7.15, 31.85, 33.05
LIP_BEND = (30.0, 30.6, 31.1)  # (where the wing bends over into the lip)
CHIN = 2.0  # the chin is dark below this row
SILL = 0.192  # the sills are dark below this
GRID = (0.165, 11.2)  # how fine the mesh is: metres and degrees from corner to corner


# The head lamps, round from ahead (so ovals lying back along the wings from beside): their
# middle (a, z), half width and height, and the way their glass bulges.
LAMP = ((0.690, 0.690), 0.116, 0.116)
LAMP_OUT = np.array([-0.80, 0.14, 0.58])
WING_FRONT = (0.1, 0.78)  # where they are along the car


def in_lamp(k=1.0, n=26):
    """An oval in the lamps, `k` of their size, seen from ahead."""
    (a, z), rx, ry = LAMP
    return ellipse(a, z, rx * k, ry * k, 0, n)


def arch(axle):
    """The wheel's opening on the sheet."""
    return surface.arch(SHEET, (AXLES[axle], RADIUS[axle] + ARCH_UP), ARCH_R[axle])


def push(d, way=None):
    """How to press a region: `d` in along the sheet's normal, or along `way`."""
    return lambda points, places, normals: points + (-normals if way is None else np.array(way, float)) * d


class Body:
    """The skin with every line cut into it, and what each of its regions is."""

    def __init__(self, grid=1.0):
        self.skin = skin = Skin(SHEET, GRID[0] * grid, GRID[1] * grid)
        trace, cut = SHEET.trace, skin.cut
        m = SHEET.shape[1] - 1
        for axle in (0, 1):
            places = arch(axle)
            cut("", places, closed=False)
            skin.region(f"arch{axle}", [*places, (axle * (SHEET.shape[0] - 1), m)])

        def off_arches(places):
            return skin.trim(skin.trim(places, "arch0", False), "arch1", False)

        day = curve(DAYLIGHT, STEP, True)
        side = (1.5, 3.6)
        cut("daylight", trace(SIDE, day, side))
        cut("side glass", trace(SIDE, inset(day, 0.015), side))
        for name, dx in (("pillar0", -0.019), ("pillar1", 0.019)):
            line = curve([(x + dx, z) for x, z in PILLAR], STEP)
            cut(name, skin.trim(trace(SIDE, line, side), "side glass"), closed=False)
        door = trace(SIDE, curve(DOOR, STEP), side)
        # The door below the glass; its line runs on along the belt ahead of the glass.
        skin.region("door", door)
        self.door = skin.trim(door, "daylight", False)
        cut("", self.door, closed=False)
        self.sail = skin.trim(trace(SIDE, [(1.548 + 0.05 * i, 0.902) for i in range(5)], side), "daylight", False)
        cut("", self.sail, closed=False)
        for name, line, near in (("screen", SCREEN, (1.2, 2.4)), ("rear glass", REAR_GLASS, (2.6, 4.1))):
            places = cut(name, trace(TOP, curve(line, STEP), near))
            if name == "screen":
                foot = min(places, key=lambda p: math.dist(SHEET([p])[0][:2], FOOT))
        cut("grille", trace(TOP, surface.filleted(GRILLE, STEP * 1.4), (3.6, 4.2)))
        # The front lid, from its corner at the bumper's edge back and across, and the cowl
        # between it and the windscreen, closed at its outer end.
        lid = curve(LID, STEP * 1.2)
        corner = max(range(len(lid)), key=lambda i: lid[i][1])
        places = trace(TOP, lid, (0.1, 1.6))
        # (Round the corner where the side's line would meet the bumper's edge.)
        (u0, v0), (u1, v1) = places[:2]
        tip = (BUMPER, v0 - (v1 - v0) / (u1 - u0) * (u0 - BUMPER))
        a, b = (BUMPER, tip[1] - 0.30), tuple(lerp(p, q, 0.45) for p, q in zip(tip, places[0]))
        round_ = [tuple(lerp(lerp(p, q, t), lerp(q, r, t), t) for p, q, r in zip(a, tip, b)) for t in (0, 0.25, 0.5, 0.75, 1)]
        places = [*round_, *places]
        corner += 5
        self.lid = places[: corner + 1]
        cut("", places, closed=False)
        skin.region("lid", [(BUMPER, 0.0), *places])
        cut("", [places[corner], foot], closed=False)
        skin.region("cowl", [*places[corner:], (18.0, 0.0), foot])
        # The bumpers' and the engine lid's edges, along the net.
        span = np.linspace(0, m, 97)
        self.front_seam = skin.thin(off_arches([(BUMPER, float(v)) for v in span]))
        cut("", self.front_seam, closed=False)
        # The engine lid: from the rear glass's corners out to its lip.
        side = trace(TOP, curve([(3.740, 0.446), (3.95, 0.475), (4.12, 0.515), (4.30, 0.575)], STEP * 1.4), (3.6, 4.4))
        side = [p for p in side if p[0] < LIP - 0.25]
        (u0, v0), (u1, v1) = side[-2:]
        v = v1 + (v1 - v0) / (u1 - u0) * (LIP - u1)
        self.lid_side = [*side, (LIP, v)]
        self.lip = skin.thin([(LIP, float(x)) for x in np.linspace(0, v, 40)])
        cut("hatch", [(26.0, 0.0), (26.0, side[0][1]), *self.lid_side, *reversed(self.lip[:-1])], closed=False)
        skin.region("hatch", [(25.0, 0.0), side[0], *self.lid_side, *reversed(self.lip[:-1])])
        # The light bar: a dark groove right across under the lip, round the corners.
        def band(u0, u1, v1, v2, drop=0.50):
            """A band along the net's rows out to `v1` along the top, `v2` along its lower
            edge, which is `drop` lower towards the outer end."""
            top = [(u0, float(v)) for v in np.linspace(0, v1, 65)]
            low = [(u1 + drop * car.smooth((v - 4.0) / 3.0), float(v)) for v in np.linspace(0, v2, 65)]
            return skin.thin(top) + skin.thin(low)[::-1]

        cut("bar", band(LIP + 0.25, BAR, 9.05, 8.70))
        cut("bar in", band(LIP + 0.36, BAR - 0.07, 8.93, 8.59))
        skin.press("bar in", push(0.014))
        skin.plain("bar in")
        cut("strip", band(LIP + 0.50, LIP + 0.76, 8.80, 8.72, 0.10))

        def block(u0, u1, v0, v1):
            across = [float(x) for x in np.linspace(v0, v1, 4)]
            return [(u0, x) for x in across] + [(u1, x) for x in across[::-1]]

        cut("reverse", block(LIP + 1.10, LIP + 1.38, 5.85, 6.75))
        cut("rear turn", block(LIP + 1.10, LIP + 1.38, 6.85, 8.45))
        # The rear bumper begins at the bar's lower edge, and on from its end.
        self.rear_seam = skin.thin(off_arches([(BAR + 0.50, float(v)) for v in np.linspace(8.70, m, 41)]))
        cut("", self.rear_seam, closed=False)
        # (The hollow over the rear bumper's crest, a line of the net.)
        cut("", skin.thin(off_arches([(36.8, float(v)) for v in np.linspace(0, m, 97)]), 1.1), closed=False)
        # The bumpers' openings: real recesses.
        ahead = (-0.1, 0.8)
        for name, line, loop, depth in (("intake", INTAKE, False, 0.05), ("side intake", SIDE_INTAKE, True, 0.045)):
            line = surface.filleted(line, STEP * 1.3, loop)
            cut(name, trace(FRONT, line, ahead))
            small = [(max(a, 0.0), z) for a, z in inset(line, 0.010)]
            if not loop:
                small[0], small[-1] = (0.0, small[0][1]), (0.0, small[-1][1])
            cut(name + " in", trace(FRONT, small, ahead))
            skin.press(name + " in", push(depth, (1, 0, 0)))
            skin.plain(name + " in")
        behind = (3.6, 4.6)
        plate = surface.filleted(PLATE, STEP * 1.8)
        cut("plate", trace(REAR, plate, behind))
        small = [(max(a, 0.0), z) for a, z in inset(plate, 0.016)]
        small[0], small[-1] = (0.0, small[0][1]), (0.0, small[-1][1])
        cut("plate in", trace(REAR, small, behind))
        skin.press("plate in", push(0.018, (-1, 0, 0)))
        skin.plain("plate in")
        end = SHEET.shape[0] - 1
        dark = surface.filleted(VALANCE, STEP * 1.6)
        for name, by in (("valance", 0.0), ("valance in", 0.010)):
            line = [(max(a, 0.0), z) for a, z in inset(dark, by)] if by else dark
            line[0], line[-1] = (0.0, line[0][1]), (line[-1][0], dark[-1][1])
            places = [p for p in trace(REAR, line, behind) if p[0] < end - 0.05]
            places.append((end, places[-1][1]))
            cut("", places, closed=False)
            skin.region(name, [*places, (end + 0.0, 0.0)])
        skin.press("valance in", push(0.026, (-1, 0, 0)))
        skin.plain("valance in")
        # Along the sides, level rows of corners side by side: single ones strewn over so upright a
        # panel make its reflections ragged.
        for v in (9.3, 10.0, 10.6, 11.25):
            line = off_arches([(float(u), v) for u in np.arange(17.0, 29.01, 0.5)])
            at = SHEET(line)
            clear = lambda p: min(np.linalg.norm(edge - p, axis=1).min() for edge in edges) > 0.022  # noqa: E731
            edges = [SHEET([tuple(lerp(p, q, t) for p, q in zip(a, b)) for a, b in zip(door, door[1:]) for t in (0, 0.25, 0.5, 0.75)])]
            cut("", [q for i, (q, p) in enumerate(zip(line, at)) if i in (0, len(line) - 1) or clear(p)], closed=False)
        # Over the light bar's ends the wing bends down into the lip: corners side by side along the
        # bend, or its highlight is torn.
        start = self.lid_side[-1][1]
        for u in LIP_BEND:
            cut("", [(u, float(v)) for v in np.arange(start + 0.35, 10.0, 0.5)], closed=False)
        # The chin and the sills: dark below.

        def rough(uv):
            """Finer where a wide smooth surface mirrors much, coarser on the dark chin."""
            if uv[0] < CHIN:
                return 99.0
            if 20 < uv[0] < 26 and uv[1] < 6.6:
                return 1.45  # (the glass and the roof)
            if 26 < uv[0] < LIP and 5.5 < uv[1] < 9.3:
                return 0.80  # (the hips' crest)
            return 0.8 if uv[0] > BAR else 1.0

        skin.rough = rough
        # (The chin's edge, sharp: a line of the net.)
        cut("", skin.thin(off_arches([(1.0, float(v)) for v in span]), 1.2), closed=False)
        chin = skin.thin(off_arches([(CHIN, float(v)) for v in span]))
        cut("", chin, closed=False)
        sill = trace(SIDE, [(x, SILL) for x in np.linspace(1.25, 3.20, 28)], (1.2, 3.3))
        cut("", skin.thin(off_arches(sill)), closed=False)
        # The head lamps: a dark gap round a domed glass.
        cut("lamp", trace(FRONT, in_lamp(), WING_FRONT))
        cut("lens", trace(FRONT, in_lamp(0.93), WING_FRONT))
        skin.press("lens", self.dome)

    def dome(self, points, places=None, normals=None):
        """The lamps' glass: bulging out of the wing, its edge a little in."""
        points = np.array(points)
        (a, z), rx, ry = LAMP
        e = ((points[:, 1] - a) / rx) ** 2 + ((points[:, 2] - z) / ry) ** 2
        return points + LAMP_OUT * (0.016 * np.clip(1 - e, 0, 1) - 0.003)[:, None]

    def kind(self, c, uv, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `uv`, `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        u = uv[0]
        cabin = "Trim" if x < 3.52 else "Inside"
        if z > 0.90 and 1.55 < x < 3.84:
            cabin = "Headliner"
        if within("arch0") or within("arch1"):
            return None
        if within("lamp"):
            return ("Shell", "Glass", None) if within("lens") else ("Shell", "Dark", None)
        if u < BUMPER:
            if within("side intake") or within("intake"):
                return "FrontBumper", "Dark", None
            if u < CHIN:
                return "FrontBumper", "Dark", None
            return "FrontBumper", "Paint", "Inside"
        if within("daylight"):
            back = z - PILLAR[0][1]
            mid = PILLAR[0][0] + back * (PILLAR[1][0] - PILLAR[0][0]) / (PILLAR[1][1] - PILLAR[0][1])
            piece = "Door.R" if x < mid + 0.019 else "Shell"
            if not within("side glass") or abs(x - mid) < 0.019:
                return piece, "Dark", "Trim"
            return piece, "Glass", None
        if within("screen"):
            return "Shell", "Glass", None
        if within("rear glass"):
            return "Shell", "Glass", None
        if within("lid"):
            return "Bonnet", "Paint", "Inside"
        if within("cowl"):
            return "Shell", "Dark", "Trim"
        if u > BAR + 0.50 * car.smooth((uv[1] - 4.0) / 3.0) and not within("bar"):
            if within("plate") or within("valance"):
                return "RearBumper", "Dark", None
            return "RearBumper", "Paint", "Inside"
        if within("bar"):
            for name, tone in (("strip", "TailBrake"), ("reverse", "ReverseLamp"), ("rear turn", "Indicator")):
                if within(name):
                    return "Shell", tone, None
            return "Shell", "Dark", None
        if within("grille"):
            return "Hatch", "Dark", "Trim"
        if within("hatch"):
            return "Hatch", "Paint", "Inside"
        if AXLES[0] < x < AXLES[1] and z < SILL:
            return "Shell", "Dark", cabin
        if within("door"):
            return "Door.R", "Paint", "Trim"
        if u < 22 and x < 1.56 and z < 0.93:
            return "Fender.R", "Paint", "Trim" if x > 1.24 else "Inside"
        return "Shell", "Paint", cabin




# The insides laid with fewer corners than their outsides: piece and tone, how far off the skin.
INNER = {("FrontBumper", "Inside"): 0.050, ("RearBumper", "Inside"): 0.050, ("Bonnet", "Inside"): 0.014, ("Door.R", "Trim"): 0.012, ("Fender.R", "Inside"): 0.024, ("Hatch", "Trim"): 0.016, ("Shell", "Trim"): 0.015, ("Shell", "Headliner"): 0.015, ("Shell", "Inside"): 0.012, ("Hatch", "Inside"): 0.014, ("FrontBumper", "Trim"): 0.030, ("Fender.R", "Trim"): 0.016, ("RearBumper", "Trim"): 0.025}


def body(pieces, grid):
    made = Body(grid)
    skin = made.skin
    skin.relax()
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = []
    for t in tris:
        c = tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1))
        kinds.append(made.kind(c, skin.unflat(c), where[list(t)].mean(axis=0)))
    # (The openings' and the sheet's edges stay where they are.)
    hold = [i for i, (x, _, z) in enumerate(where) if min(abs(math.hypot(x - AXLES[k], z - RADIUS[k] - ARCH_UP) - ARCH_R[k]) for k in (0, 1)) < 2e-3]
    hold += [i for i, (u, v) in enumerate(skin.uv) if u < 1e-6 or v > SHEET.shape[1] - 1 - 1e-6 or u > SHEET.shape[0] - 1 - 1e-6]
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    made.where = where
    kept, kinds = zip(*[(t, kind) for t, kind in zip(tris, kinds) if kind])
    carving.lay_skin(pieces, P, flat, where, kept, kinds, INNER)
    openings = [((AXLES[k], RADIUS[k] + ARCH_UP), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    surface.underneath(pieces.mesh("Shell"), P, where, kept, openings, [pieces.mesh(name) for name in ("FrontBumper", "RearBumper")], PAN, [pieces.mesh("Fender.R"), None])
    # The front trunk's rear wall, out to the wings, a filler under the windscreen ahead of the
    # game's dashboard, and the cabin's rear wall, the engine's bay behind it.
    x = 1.40
    wall = [(0, 0.122), (0.70, 0.122), (0.80, 0.20), (0.868, 0.35), (0.872, 0.68), (0.835, 0.81), (0.74, 0.886), (0.70, 0.890), (0.64, 0.880), (0.55, 0.867), (0.47, 0.866), (0.30, 0.878), (0.20, 0.888), (0, 0.904)]
    pieces.face("Shell", [P(x, a, z) for a, z in wall], (0, 1, 0), "Inside", "Trim")
    pieces.mesh("Shell").box(P(1.60, 0.31, 0.83), (0.62, 0.32, 0.10), "Trim")
    wall = [P(3.40, 0, 0.12), P(3.40, 0.57, 0.12), P(3.40, 0.57, 0.93), P(3.40, 0, 0.95)]
    pieces.face("Shell", wall, (0, 1, 0), "Trim", "Inside")
    # Beside it over the wheel's well, and what hangs from the rear glass's foot: the engine's bay isn't
    # seen from the cabin. (`Carpet`: `space.py` takes a `Trim` wall for the bulkhead.)
    wall = [(0.57, 0.73), (0.90, 0.73), (0.893, 0.80), (0.82, 0.872), (0.73, 0.905), (0.62, 0.952), (0.57, 0.975)]
    pieces.face("Shell", [P(3.40, a, z) for a, z in wall], (0, 1, 0), "Carpet", "Inside")
    wall = [(0, 0.880), (0.45, 0.880), (0.45, 0.940), (0.35, 0.970), (0.20, 0.993), (0, 1.002)]
    pieces.face("Shell", [P(3.806, a, z) for a, z in wall], (0, 1, 0), "Carpet", "Inside")
    return made


# --- Details lifted off the skin ----------------------------------------------------------


def seam(mesh, places, width=0.006, lift=0.0016, tone="Dark"):
    """A shut line: a thin strip along a line on the sheet."""
    surface.seam(SHEET, P, mesh, places, width, lift, tone)


def patch(mesh, view, outline_, tone, lift, near, over=None):
    """A flat-lying detail drawn in `view` (`surface.patch`)."""
    surface.patch(SHEET, P, mesh, view, outline_, tone, lift, near, over)


def lamp_bowls(shell):
    """The dark bowl behind each head lamp's glass, closed behind too (seen with the wing off), and the
    leg that holds it."""
    n = 12
    rims = []
    for k, deep in ((0.93, 0.004), (0.74, 0.055)):
        p = SHEET(SHEET.trace(FRONT, in_lamp(k, n), WING_FRONT))
        rims.append([P(*(q - LAMP_OUT * deep)) for q in p])
    out = Vector(P(*LAMP_OUT)) - Vector(P(0, 0, 0))

    def face(points, tone, way):
        shell.face(points if car.normal(points).dot(way) > 0 else points[::-1], tone)

    (outer, inner), middle = rims, sum((Vector(q) for q in rims[1]), Vector()) / n
    for i in range(n):
        j = (i + 1) % n
        quad = [outer[i], outer[j], inner[j], inner[i]]
        way = (Vector(inner[i]) + Vector(inner[j])) / 2 - middle
        face(quad, "Dark", -way)
        face(quad, "Trim", way)
    face(inner, "Dark", out)
    face(inner, "Trim", -out)
    (a, _), x = LAMP[0], 0.500
    solid(shell, [section(x, a + d, 0.300, [(0.03, 0), (0, 0), (0, 0.330), (0.03, 0.330)]) for d in (-0.03, 0.03)], "Trim")


def bar_back(shell):
    """What stands behind the light bar, seen with the engine lid off."""
    rows = []
    for u in (LIP + 0.20, BAR + 0.05):
        uv = [(u + (0.5 * car.smooth((v - 4.0) / 3.0) if u > BAR else 0.0), v) for v in (0.0, 1.5, 3.0, 4.2, 5.4, 6.6, 7.8, 8.9)]
        rows.append([P(*q) for q in SHEET(uv) - SHEET.normal(uv) * 0.022])
    for a, b, c, d in zip(rows[0], rows[0][1:], rows[1][1:], rows[1]):
        quad = [a, b, c, d]
        shell.face(quad if car.normal(quad).y > 0 else quad[::-1], "Inside")


def head_lamps(shell, made):
    """What is behind the lamps' glass: a slim slot of light, and a long arc over it
    along the glass's edge."""
    (a, z), rx, ry = LAMP
    lay = lambda points, tone, lift: patch(shell, FRONT, points, tone, lift, WING_FRONT, made.dome)  # noqa: E731
    for tone, grow, lift in (("Metal", 0.004, 0.003), ("HeadLamp", 0.0, 0.005)):
        # (In two halves, each nearly flat on the bent glass.)
        for x0, x1, radii in ((-0.055 - grow, 0.0, (1, 0, 0, 1)), (0.0, 0.055 + grow, (0, 1, 1, 0))):
            lay(car.rounded(a + x0, a + x1, z - 0.024 - grow, z - 0.004 + grow, [0.009 * r for r in radii], 2), tone, lift)
    on = lambda degrees, k: (a + rx * k * math.cos(math.radians(degrees)), z + ry * k * math.sin(math.radians(degrees)))  # noqa: E731
    for i in range(13):
        t0, t1 = -20 + 187 / 13 * i, -20 + 187 / 13 * (i + 1)
        lay([on(t0, 0.72), on(t0, 0.80), on(t1, 0.80), on(t1, 0.72)], "HeadLamp", 0.0045)


def details(pieces, made):
    shell = pieces.mesh("Shell")
    lamp_bowls(shell)
    bar_back(shell)
    head_lamps(shell, made)
    # Shut lines.
    door, bonnet, hatch = pieces.mesh("Door.R"), pieces.mesh("Bonnet"), pieces.mesh("Hatch")
    seam(door, made.door)
    seam(door, made.sail)
    seam(bonnet, made.lid)
    seam(pieces.mesh("FrontBumper"), made.front_seam, 0.005)
    seam(pieces.mesh("RearBumper"), made.rear_seam, 0.005)
    seam(hatch, made.lid_side)
    seam(shell, made.lip, 0.005)
    front_details(pieces)
    rear_details(pieces, made)
    # The door's flush handle: a pull in a shallow dark bowl.
    for tone, grow, lift in (("Dark", 0.005, 0.0015), ("Paint", -0.002, 0.007)):
        x0, x1, z0, z1 = 2.555 - grow, 2.735 + grow, 0.740 - grow, 0.762 + grow
        patch(door, SIDE, car.rounded(x0, x1, z0, z1, ((z1 - z0) / 2.05,) * 4, 2), tone, lift, (2.3, 2.9))
    # The side indicators, on the wings behind the arches.
    for tone, grow, lift in (("Dark", 0.004, 0.002), ("Indicator", 0.0, 0.005)):
        x0, x1, z0, z1 = 1.425 - grow, 1.480 + grow, 0.664 - grow, 0.677 + grow
        patch(pieces.mesh("Fender.R"), SIDE, car.rounded(x0, x1, z0, z1, (0.005,) * 4, 1), tone, lift, (1.2, 1.7))


def bar(mesh, view, a0, a1, z0, z1, tone, back, slant=0.0, n=4):
    """A slat across an opening, `back` behind the bumper's face (`view`: `FRONT` or
    `REAR`) and bent as it is, rising by `slant` outwards."""
    way = 1 if view is FRONT else -1
    near = (-0.1, 0.8) if view is FRONT else (3.7, 4.7)
    across = [lerp(a0, a1, i / n) for i in range(n + 1)]
    rise = [slant * (a - a0) for a in across]
    face = [p[0] + way * back for p in SHEET(SHEET.trace(view, [(a, (z0 + z1) / 2 + r) for a, r in zip(across, rise)], near))]
    lo, hi, far = ([P(x + way * d, a, z + r) for x, a, r in zip(face, across, rise)] for d, z in ((0, z0), (0, z1), (0.03, z1)))
    for i in range(n):
        for quad in ([hi[i], hi[i + 1], lo[i + 1], lo[i]], [far[i], far[i + 1], hi[i + 1], hi[i]]):
            mesh.face(quad if way > 0 else quad[::-1], tone)


def front_details(pieces):
    """Slats deep in the bumper's openings, and a slim lamp along the top of each side
    one: fog light, the outer end the indicator's."""
    mesh = pieces.mesh("FrontBumper")
    for z in (0.262, 0.310):
        bar(mesh, FRONT, 0.0, 0.405 - 0.45 * (z - 0.215), z, z + 0.009, "Trim", 0.020, 0.0, 3)
    for z in (0.285, 0.340):
        bar(mesh, FRONT, 0.462 - 0.4 * (z - 0.236), 0.812, z, z + 0.011, "Trim", 0.018, 0.04, 5)
    bar(mesh, FRONT, 0.425, 0.735, 0.395, 0.408, "FogLamp", 0.004, 0.045, 4)
    bar(mesh, FRONT, 0.742, 0.808, 0.4093, 0.4223, "Indicator", 0.004, 0.045, 1)


def rear_details(pieces, made):
    """The engine lid's fins, the exhausts, the third brake lamp."""
    hatch = pieces.mesh("Hatch")
    for i in range(11):
        a = 0.050 + 0.0345 * i
        x0, x1 = 3.832, 3.988 - 0.008 * (a / 0.42) ** 4
        patch(hatch, TOP, [(x0, a - 0.0035), (x1, a - 0.0035), (x1, a + 0.0035), (x0, a + 0.0035)], "Metal", 0.004, (3.6, 4.2))
    patch(hatch, TOP, [(3.835, 0.0), (3.985, 0.0), (3.985, 0.020), (3.835, 0.020)], "BrakeLamp", 0.006, (3.6, 4.2))
    # (The exhausts are the game's.) The fins of the diffuser between them, and a vent's slats out
    # at the corner.
    mesh = pieces.mesh("RearBumper")
    for a in (0.10, 0.215, 0.33):
        low = SHEET(SHEET.trace(REAR, [(a, z) for z in (0.225, 0.27, 0.35)], (3.7, 4.7)))[:, 0]
        fin = [(low[0] - 0.06, 0.192), (low[0] - 0.004, 0.204), (low[1] - 0.010, 0.265), (low[2] - 0.024, 0.345), (low[2] - 0.05, 0.345)]
        solid(mesh, [[P(x, a + d, z) for x, z in reversed(fin)] for d in (-0.005, 0.005)], "Trim")
    for z in (0.325, 0.365):
        bar(mesh, REAR, 0.615, 0.800, z, z + 0.010, "Trim", 0.014, 0.03, 2)
    # Behind on the left the rear fog lamp, a reflector like it on the right.
    lamp = car.Mesh()
    bar(lamp, REAR, 0.625, 0.805, 0.402, 0.416, "RearFog", 0.006, 0.05, 2)
    whole = pieces.whole("RearBumper")
    for face in lamp.faces:
        points = [lamp.verts[i] for i in face]
        whole.face(points, "TailLamp")
        whole.face([(-p.x, p.y, p.z) for p in reversed(points)], "RearFog")


# The driver's eye (the chassis' `eye`): x, a, z; the driver sits on the left. The mirrors
# are aimed for it (see "Mirrors" in CLAUDE.md).
EYE = Vector((2.38, -0.37, 1.06))
CONVEX = (25, 50)


DOOR_GLASS = (0.082, 0.049)  # the door mirrors' glass: half width and height
MIRROR_AT = (1.640, 0.918, 0.985)  # its middle


def door_mirror(pieces, side):
    """A door mirror (`side` -1 the left, 1 the right): `car.door_mirror` on a short foot that
    grows out of the glass's front corner."""
    pod = ((0.150, 0.10, 0.10), (0.143, 0.40, 0.37), (0.120, 0.70, 0.65), (0.080, 0.94, 0.89), (0.035, 1.08, 1.06), (0.004, 1.10, 1.10))
    foot = ((1.602, 0.772, 0.893, 0.046, 0.014), (1.590, 0.795, 0.905, 0.040, 0.016), (1.578, 0.850, 0.935, 0.036, 0.014), (1.570, 0.893, 0.965, 0.034, 0.014))
    car.door_mirror(pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (AXLES[1], 0.945), pod, foot, n=10)


def mirrors(pieces):
    door_mirror(pieces, -1)
    door_mirror(pieces, 1)
    up = lambda x: float(SHEET(SHEET.trace(TOP, [(x, 0.0)], (1.3, 4.2)))[0][2])  # noqa: E731
    behind = Vector((3.36, 0.0, up(3.36)))
    car.interior_mirror(pieces.whole("Shell"), P, up, EYE, EYE.x - 0.58, behind, (0.105, 0.027), (0.012, 0.01, 0.01))


def side_at(s, z):
    """How far out the side is at station `s`, height `z`."""
    return float(SHEET(SHEET.trace(SIDE, [(s, z)], (s - 0.4, s + 0.4)))[0][1])


# The widebody flares: smooth painted arches (`car.flare`'s section).
FLARE = [(0.100, -0.010), (0.062, 0.013), (0.024, 0.036), (0.0, 0.045), (0.001, -0.012)]


def wide(pieces):
    """The widebody pieces: the stock fender's skin with a flare on its arch, and the same
    flare over the shell's rear arch."""
    for name, axle in (("WideFender.R", 0), ("RearFlare.R", 1)):
        mesh = pieces.stand_in(name, "Fender.R") if axle == 0 else pieces.mesh(name)
        car.flare(mesh, P, side_at, (AXLES[axle], RADIUS[axle] + ARCH_UP), ARCH_R[axle] - 0.007, FLARE, 3, 0.26, None, lambda t: car.smooth(min(t, 1 - t) / 0.30), 18)


# The wide trims' air intake ahead of each rear wheel, between the door and the flare: its front and rear
# edge from the side, foot to top.
SCOOP = ([(2.880, 0.545), (2.884, 0.610), (2.898, 0.670), (2.925, 0.725), (2.965, 0.765)], [(2.972, 0.520), (3.002, 0.590), (3.035, 0.655), (3.072, 0.712), (3.108, 0.758)])


def scoops(pieces):
    """The intakes come with the rear flares: a dark mouth in a paler edge, slats down it."""
    mesh = pieces.mesh("RearFlare.R")

    def strip(share, tone, lift, grow=0.0):
        """The mouth's part from `share[0]` to `share[1]` of the way back."""
        front, back = (np.array(line) for line in SCOOP)
        wide = back - front
        size = np.linalg.norm(wide, axis=1)[:, None]
        edges = [front + wide * (t + s * grow / size) for t, s in zip(share, (-1, 1))]
        if grow:
            for edge in edges:
                edge[0, 1] -= grow
                edge[-1, 1] += grow
        cells = [edges[0], (edges[0] + edges[1]) / 2, edges[1]] if share[1] - share[0] > 0.5 else edges
        lines = []
        for line in cells:
            uv = SHEET.trace(SIDE, [tuple(q) for q in line], (2.6, 3.4))
            lines.append(SHEET(uv) + SHEET.normal(uv) * lift)
        for a, b in zip(lines, lines[1:]):
            for i in range(len(a) - 1):
                quad = [P(*a[i]), P(*b[i]), P(*b[i + 1]), P(*a[i + 1])]
                mesh.face(quad if car.normal(quad).x > 0 else quad[::-1], tone)

    strip((0, 1), "Inside", 0.0025, 0.009)
    strip((0, 1), "Dark", 0.0045)
    for t in (0.30, 0.62):
        strip((t, t + 0.09), "Trim", 0.0070)


def add_ons(pieces):
    """The parts a stock car hasn't: lip, skirts, spoiler, wing, diffuser."""
    top = lambda x, a: float(SHEET(SHEET.trace(TOP, [(x, a)], (x - 0.5, x + 0.5)))[0][2])  # noqa: E731
    # A splitter under the bumper, round the nose to the arches.
    front = [(x + 0.055, a + 0.004) for x, a in NOSE if x < 0.60]
    plan = [*front, (0.60, 0.70), (0.30, 0.55), (0.24, 0.0)]
    pieces.mesh("FrontLip").slab([P(x, a, 0)[:2] for x, a in plan], 0.128, 0.146, "Paint", "Dark")
    # A blade along each sill.
    profile = [(-0.06, 0.118), (0.004, 0.113), (0.026, 0.128), (0.004, 0.175), (-0.03, 0.19)]
    xs = [lerp(AXLES[0] + ARCH_R[0] + 0.02, AXLES[1] - ARCH_R[1] - 0.02, i / 8) for i in range(9)]
    pieces.mesh("SideSkirt.R").solid([[P(x, side_at(x, 0.19) + da, z) for da, z in profile] for x in xs], "Paint")
    # A duck's tail along the engine lid's lip.
    mesh = pieces.whole("RearSpoiler")
    rings = []
    for f in (-1, -0.92, -0.6, -0.3, 0, 0.3, 0.6, 0.92, 1):
        a = f * 0.60
        lip = LENGTH - float(np.interp(abs(a), [t[1] for t in TAIL], [t[0] for t in TAIL])) - 0.125
        z0, z1 = top(lip - 0.24, abs(a)), top(lip - 0.02, abs(a))
        up = 0.012 if abs(f) == 1 else 0.052
        rings.append([P(x, a, z) for x, z in ((lip + 0.004, z1 - 0.012), (lip - 0.24, z0 - 0.004), (lip - 0.22, z0 + 0.004), (lip - 0.08, lerp(z0, z1, 0.75) + up * 0.45), (lip + 0.010, z1 + up))])
    mesh.solid(rings, "Paint")  # wound outwards as it is (`solid` judges by the thin end)
    # The wing on two stands.
    mesh = pieces.whole("RearWing")
    xw, zw = 4.15, top(4.20, 0.36)
    span, chord, lift = 0.76, 0.27, 0.27
    foil = [(chord, 0.03), (chord * 0.5, -0.004), (0.0, 0.0), (0.03, 0.022), (chord * 0.5, 0.034)]
    solid(mesh, [section(xw, a, zw + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        stand = [(0.10, -0.05), (0.02, -0.03), (0.06, lift + 0.004), (0.15, lift + 0.012)]
        solid(mesh, [section(xw, side * 0.36 + d, zw, stand) for d in (-0.007, 0.007)], "Dark")
        plate = [(chord + 0.02, -0.035), (-0.01, -0.02), (0.0, 0.035), (chord + 0.03, 0.06)]
        solid(mesh, [section(xw, side * span + d, zw + lift, plate) for d in (-0.005, 0.005)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.06, LENGTH - 0.075, 0.140, 0.205
    solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.31, 0.31)], "Paint")
    for a in (-0.27, -0.09, 0.09, 0.27):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.08), (0.04, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")


def build(wide_wheels=False, grid=1.0):
    car.reset()
    pieces = car.Pieces()
    pieces.flat = 0  # (its triangles are laid out for smooth shading: none merged)
    made = body(pieces, grid)
    details(pieces, made)
    wide(pieces)
    scoops(pieces)
    mirrors(pieces)
    add_ons(pieces)
    pieces.objects()
    if wide_wheels:
        car.preview_wheels(WHEELBASE, WIDE_TRACK, WIDE_RADIUS, WIDE_TIRE)
    else:
        car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build(args["wide"], args["grid"])
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], wide=args["wide"], smooth=SMOOTH)
