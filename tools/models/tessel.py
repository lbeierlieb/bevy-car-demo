"""The Tessel: a roomy three-door hatch of the early two-thousands, closely resembling the
2001-03 seventh-generation Civic three-door, nose, tail and lamps included (proportions from
its published dimensions, a dimension drawing and photographs): a short, high bonnet running
almost in one line into a long, fast windscreen, a high roof, a tall, nearly upright tail over
a deep bumper, large side glass over a belt that rises to the rear, plain sides. No badges,
lettering or copied wheels.

    tools/models/build.sh tessel [--render DIR [--add-ons] [--views ...]]

The plain 2.0 is the body. The hot 2.0R has the same shell with pieces of its own on it: another
make of both bumpers (`SportFrontBumper`, `SportRearBumper`: `Sport` and what follows it, closing the
skin on the plain ones' edges), side skirts and a roof spoiler.

How it is made: one smooth sheet (`surface.py`, read its header first) through the rows of
`ROWS`, laid onto a few smooth curves where the panels are wide and calm (`shaped`,
`tessel_form.py`: change the shape there; the rows count for the bumpers, the windscreen and
its pillars, elsewhere they only say where the mesh runs). What one sees is drawn as lines in a
view and cut into it (`Body`), each region its piece and tone (`Body.kind`). Details are lifted
off it.

Coordinates while building: x from the nose, a across to the right, z up; `P` turns them
into Blender's. The drawing's car sits 15 mm lower (sport springs): the heights here are the
drawing's over the wheels' middles + 15 mm.
"""

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import car  # noqa: E402
import numpy as np  # noqa: E402

import carving  # noqa: E402
import surface  # noqa: E402
import tessel_form as form  # noqa: E402
from mathutils import Vector  # noqa: E402
from surface import FRONT, REAR, SIDE, TOP, curve, ellipse, half_inset, inset, pressed  # noqa: E402

SMOOTH = car.SMOOTH_ANGLE

# The chassis (`catalogue/tessel/chassis.ron`): wheelbase, track and wheels.
LENGTH = 4.135
FRONT_OVERHANG = 0.81
WHEELBASE = 2.57
TRACK = (1.48, 1.475)
RADIUS = (0.3075, 0.3075)  # 195/60 R15
TIRE_WIDTH = (0.195, 0.195)
AXLES = (FRONT_OVERHANG, FRONT_OVERHANG + WHEELBASE)
ARCH_R = (0.357, 0.357)
ARCH_UP = 0.003
SWELL = (0.368, 0.470)  # the arches' swelling, whole and gone at these radii
WELL_CLEARANCE = (0.17, 0.04)  # inside the wheels: the front ones steer

FRAME = car.Frame(FRONT_OVERHANG, WHEELBASE)
P, section = FRAME.P, FRAME.section

# --- The sheet's net -------------------------------------------------------------------
#
# Thirteen columns from the middle (0) outwards. Along the cabin: 3 the roof's edge (the
# windscreen's), 4 the side glass's top, 5 and 6 on it, 7 its foot (the belt), 8 the
# shoulder's soft edge, 10 the widest line, 12 the sill. Ahead 3 is the ridge round the
# bonnet's raised panel, 4 the foot of its step, 5 the wing's crest at the shut line, 7 the
# line from the head lamp to the belt.

# The bumpers in plan: how far behind the tip at each column, and across.
NOSE = [(0.0, 0.0), (0.007, 0.25), (0.037, 0.42), (0.071, 0.54), (0.115, 0.645), (0.164, 0.724), (0.215, 0.768), (0.277, 0.797), (0.361, 0.819), (0.455, 0.835), (0.580, 0.843), (0.690, 0.846), (0.790, 0.8475)]
TAIL = [(0.0, 0.0), (0.014, 0.24), (0.048, 0.44), (0.087, 0.585), (0.129, 0.668), (0.168, 0.725), (0.206, 0.761), (0.245, 0.787), (0.288, 0.806), (0.346, 0.824), (0.416, 0.837), (0.515, 0.843), (0.635, 0.845)]


def nose(back, middle, side, narrow=0.0, under=0.0):
    """A row round the front bumper: `back` behind the tip, from height `middle` under the
    intake to `side` at the corner and on to the wheel, its side `narrow` further in, its
    middle `under` further back."""
    out = []
    for i, (x, a) in enumerate(NOSE):
        t = car.smooth((a - 0.28) / 0.34)
        out.append((x + back * (1 - 0.6 * i / 12) + under * (1 - t), a - narrow * (a / 0.85) ** 4, car.lerp(middle, side, t) + 0.006 * (i / 12) ** 2))
    return out


def tail(back, z, outer=None, narrow=0.0):
    outer = z if outer is None else outer
    return [(LENGTH - x - back * (1 - 0.6 * i / 12), a - narrow * (a / 0.85) ** 4, z + (outer - z) * (i / 12) ** 2) for i, (x, a) in enumerate(TAIL)]


def cabin(x, up, top, belt, shoulder, low=((0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0))):
    """A row straight across the cabin at `x`: the roof's height in the middle, the side
    glass's upper and lower edge and the shoulder (across, height); `low`: how the
    points under it are moved (along, across, up) at the wheels."""
    glass = [(x, car.lerp(top[0], belt[0], t) + 0.009, car.lerp(top[1], belt[1], t)) for t in (0.36, 0.70)]
    under = [(shoulder[0] + 0.012, shoulder[1] - 0.064), (0.847, 0.645), (0.836, 0.350), (0.811, 0.195)]
    down = [(x + dx, a + da, z + dz) for (a, z), (dx, da, dz) in zip(under, low)]
    return [(x, 0, up), (x, 0.19, up - 0.003), (x, 0.36, up - 0.011), (x, 0.495, up - 0.025), (x, *top), *glass, (x, *belt), (x, *shoulder), *down]


ROWS = [
    # The front bumper, from its lower edge up.
    # (Its crease: from the wheel's opening level to the intake's corner and down round it.)
    nose(0.085, 0.205, 0.205, 0.014, 0.006),
    nose(0.050, 0.216, 0.248, 0.011, 0.024),
    nose(0.018, 0.232, 0.318, 0.006, 0.038),
    nose(0.004, 0.243, 0.339, 0.001, 0.040),
    nose(0.000, 0.251, 0.347, 0.0, 0.038),
    nose(0.003, 0.259, 0.355, 0.002, 0.033),
    nose(0.013, 0.276, 0.372, 0.008, 0.022),
    nose(0.016, 0.325, 0.408, 0.009, 0.010),
    nose(0.012, 0.400, 0.456, 0.006, 0.002),
    nose(0.006, 0.462, 0.496, 0.003),
    nose(0.007, 0.515, 0.527, 0.001),
    nose(0.028, 0.553, 0.557),
    # Over the bumper: the lamps' lower edge, up their faces, the bonnet's front edge.
    [(0.062, 0, 0.587), (0.068, 0.220, 0.588), (0.094, 0.385, 0.594), (0.131, 0.500, 0.597), (0.172, 0.600, 0.599), (0.238, 0.715, 0.601), (0.280, 0.764, 0.602), (0.330, 0.795, 0.604), (0.400, 0.817, 0.607), (0.500, 0.831, 0.610), (0.605, 0.840, 0.612), (0.700, 0.845, 0.608), (0.790, 0.846, 0.598)],
    [(0.103, 0, 0.632), (0.108, 0.200, 0.634), (0.127, 0.330, 0.636), (0.158, 0.455, 0.640), (0.196, 0.550, 0.644), (0.276, 0.706, 0.647), (0.315, 0.757, 0.648), (0.360, 0.790, 0.649), (0.425, 0.814, 0.650), (0.518, 0.829, 0.650), (0.615, 0.839, 0.644), (0.704, 0.845, 0.628), (0.788, 0.846, 0.606)],
    [(0.157, 0, 0.690), (0.160, 0.170, 0.690), (0.174, 0.290, 0.689), (0.200, 0.405, 0.687), (0.228, 0.470, 0.6905), (0.321, 0.700, 0.694), (0.354, 0.750, 0.695), (0.394, 0.785, 0.696), (0.454, 0.810, 0.694), (0.540, 0.826, 0.688), (0.628, 0.838, 0.674), (0.710, 0.845, 0.647), (0.787, 0.846, 0.612)],
    [(0.228, 0, 0.752), (0.234, 0.180, 0.750), (0.252, 0.310, 0.744), (0.300, 0.452, 0.731), (0.322, 0.504, 0.7351), (0.376, 0.700, 0.741), (0.403, 0.745, 0.739), (0.436, 0.777, 0.734), (0.490, 0.806, 0.731), (0.568, 0.824, 0.717), (0.645, 0.837, 0.693), (0.718, 0.845, 0.657), (0.789, 0.846, 0.616)],
    [(0.322, 0, 0.804), (0.328, 0.190, 0.801), (0.346, 0.335, 0.793), (0.388, 0.489, 0.760), (0.409, 0.542, 0.7688), (0.437, 0.700, 0.774), (0.459, 0.744, 0.768), (0.488, 0.774, 0.759), (0.537, 0.803, 0.752), (0.604, 0.822, 0.732), (0.671, 0.837, 0.701), (0.732, 0.845, 0.661), (0.793, 0.846, 0.618)],
    [(0.450, 0, 0.854), (0.455, 0.200, 0.850), (0.470, 0.355, 0.839), (0.502, 0.527, 0.802), (0.521, 0.580, 0.8072), (0.533, 0.700, 0.803), (0.549, 0.744, 0.793), (0.571, 0.774, 0.777), (0.608, 0.805, 0.768), (0.658, 0.824, 0.741), (0.706, 0.838, 0.704), (0.751, 0.845, 0.661), (0.798, 0.846, 0.618)],
    [(0.600, 0, 0.898), (0.604, 0.210, 0.894), (0.615, 0.375, 0.884), (0.640, 0.572, 0.845), (0.656, 0.625, 0.8496), (0.661, 0.702, 0.846), (0.673, 0.746, 0.832), (0.688, 0.774, 0.808), (0.713, 0.808, 0.783), (0.744, 0.827, 0.750), (0.773, 0.840, 0.708), (0.796, 0.845, 0.661), (0.816, 0.846, 0.618)],
    [(0.750, 0, 0.933), (0.754, 0.215, 0.929), (0.765, 0.390, 0.919), (0.788, 0.612, 0.881), (0.804, 0.665, 0.8835), (0.810, 0.706, 0.880), (0.819, 0.748, 0.859), (0.830, 0.776, 0.830), (0.843, 0.812, 0.798), (0.856, 0.830, 0.758), (0.863, 0.841, 0.710), (0.862, 0.845, 0.659), (0.852, 0.846, 0.612)],
    # The bonnet's rear edge, the cowl, the windscreen's foot.
    [(0.862, 0, 0.950), (0.867, 0.218, 0.946), (0.880, 0.398, 0.935), (0.912, 0.645, 0.909), (0.929, 0.696, 0.9034), (0.938, 0.712, 0.899), (0.948, 0.747, 0.876), (0.955, 0.777, 0.847), (0.960, 0.807, 0.811), (0.960, 0.832, 0.763), (0.950, 0.842, 0.708), (0.925, 0.845, 0.650), (0.892, 0.846, 0.596)],
    [(0.935, 0, 0.957), (0.941, 0.222, 0.952), (0.958, 0.405, 0.941), (0.992, 0.650, 0.921), (1.016, 0.704, 0.9132), (1.034, 0.716, 0.909), (1.045, 0.748, 0.889), (1.050, 0.777, 0.859), (1.050, 0.808, 0.819), (1.043, 0.834, 0.764), (1.020, 0.843, 0.700), (0.975, 0.845, 0.632), (0.920, 0.846, 0.570)],
    [(0.998, 0, 0.970), (1.005, 0.220, 0.965), (1.027, 0.410, 0.953), (1.066, 0.630, 0.945), (1.097, 0.690, 0.937), (1.114, 0.732, 0.925), (1.122, 0.750, 0.904), (1.124, 0.774, 0.873), (1.121, 0.808, 0.829), (1.108, 0.835, 0.764), (1.074, 0.844, 0.687), (1.012, 0.845, 0.602), (0.940, 0.845, 0.530)],
    [(1.095, 0, 1.017), (1.101, 0.215, 1.013), (1.122, 0.410, 1.003), (1.168, 0.630, 0.985), (1.192, 0.703, 0.972), (1.205, 0.738, 0.950), (1.213, 0.757, 0.922), (1.212, 0.770, 0.889), (1.207, 0.808, 0.837), (1.193, 0.829, 0.773), (1.150, 0.845, 0.666), (1.074, 0.844, 0.545), (0.985, 0.840, 0.380)],
    # Up the windscreen; the side from here on straight across.
    [(1.245, 0, 1.094), (1.250, 0.209, 1.090), (1.270, 0.408, 1.080), (1.312, 0.638, 1.060), (1.326, 0.719, 1.042), (1.332, 0.748, 1.003), (1.330, 0.763, 0.953), (1.322, 0.773, 0.901), (1.317, 0.811, 0.842), (1.303, 0.831, 0.778), (1.264, 0.846, 0.644), (1.200, 0.842, 0.430), (1.110, 0.822, 0.180)],
    [(1.415, 0, 1.180), (1.420, 0.204, 1.176), (1.438, 0.400, 1.165), (1.475, 0.622, 1.147), (1.486, 0.698, 1.134), (1.486, 0.735, 1.055), (1.478, 0.760, 0.980), (1.468, 0.778, 0.908), (1.463, 0.814, 0.848), (1.455, 0.830, 0.786), (1.440, 0.8465, 0.645), (1.405, 0.837, 0.366), (1.350, 0.812, 0.191)],
    [(1.590, 0, 1.264), (1.594, 0.200, 1.260), (1.609, 0.383, 1.249), (1.640, 0.583, 1.232), (1.647, 0.651, 1.219), (1.647, 0.699, 1.120), (1.641, 0.743, 1.018), (1.636, 0.779, 0.918), (1.633, 0.817, 0.855), (1.630, 0.831, 0.793), (1.625, 0.8465, 0.648), (1.612, 0.837, 0.352), (1.592, 0.811, 0.196)],
    [(1.745, 0, 1.335), (1.748, 0.197, 1.331), (1.759, 0.370, 1.320), (1.781, 0.545, 1.301), (1.787, 0.612, 1.284), (1.788, 0.680, 1.165), (1.787, 0.736, 1.043), (1.786, 0.777, 0.928), (1.785, 0.816, 0.863), (1.783, 0.830, 0.800), (1.781, 0.8465, 0.650), (1.777, 0.837, 0.350), (1.770, 0.811, 0.195)],
    [(1.890, 0, 1.383), (1.892, 0.195, 1.379), (1.898, 0.360, 1.369), (1.911, 0.514, 1.350), (1.917, 0.594, 1.327), (1.918, 0.670, 1.196), (1.918, 0.732, 1.062), (1.918, 0.775, 0.937), (1.918, 0.815, 0.871), (1.917, 0.830, 0.808), (1.916, 0.8465, 0.652), (1.915, 0.837, 0.350), (1.913, 0.811, 0.195)],
    cabin(2.060, 1.415, (0.584, 1.348), (0.774, 0.947), (0.817, 0.880)),
    cabin(2.250, 1.432, (0.576, 1.364), (0.772, 0.958), (0.815, 0.891)),
    cabin(2.500, 1.4385, (0.573, 1.371), (0.768, 0.972), (0.812, 0.906)),
    cabin(2.760, 1.435, (0.570, 1.366), (0.760, 0.986), (0.806, 0.920), ((0.0, 0.0, 0.0), (0.0, 0.0, 0.002), (0.004, 0, 0.005), (0.01, 0, 0.005))),
    cabin(2.990, 1.424, (0.568, 1.354), (0.746, 1.002), (0.797, 0.933), ((0.0, 0.0, 0.0), (0.0, -0.001, 0.015), (0.02, 0.002, 0.020), (0.045, 0.00, 0.000))),
    cabin(3.170, 1.409, (0.565, 1.336), (0.733, 1.017), (0.788, 0.943), ((0.0, 0.0, 0.0), (0.005, -0.002, 0.036), (0.02, 0.004, 0.165), (0.03, 0.01, 0.12))),
    cabin(3.330, 1.392, (0.560, 1.315), (0.720, 1.031), (0.779, 0.950), ((-0.003, 0.002, -0.010), (-0.010, -0.003, 0.056), (-0.020, 0.007, 0.275), (-0.025, 0.027, 0.36))),
    # The roof's rear edge, a small lip, and the rear glass in under it.
    [(3.465, 0, 1.377), (3.465, 0.190, 1.374), (3.464, 0.360, 1.365), (3.462, 0.488, 1.348), (3.460, 0.555, 1.293), (3.458, 0.625, 1.192), (3.456, 0.677, 1.100), (3.453, 0.711, 1.040), (3.448, 0.767, 0.955), (3.437, 0.823, 0.843), (3.420, 0.841, 0.724), (3.390, 0.845, 0.640), (3.350, 0.845, 0.570)],
    [(3.550, 0, 1.367), (3.549, 0.190, 1.364), (3.546, 0.360, 1.355), (3.540, 0.497, 1.337), (3.538, 0.560, 1.280), (3.538, 0.616, 1.177), (3.538, 0.667, 1.090), (3.536, 0.704, 1.034), (3.529, 0.761, 0.957), (3.513, 0.817, 0.850), (3.487, 0.840, 0.732), (3.445, 0.844, 0.645), (3.387, 0.845, 0.578)],
    [(3.5995, 0, 1.3585), (3.598, 0.190, 1.357), (3.596, 0.370, 1.347), (3.578, 0.516, 1.330), (3.580, 0.568, 1.268), (3.578, 0.621, 1.168), (3.577, 0.662, 1.080), (3.576, 0.700, 1.026), (3.567, 0.752, 0.955), (3.548, 0.813, 0.853), (3.517, 0.838, 0.736), (3.469, 0.844, 0.647), (3.402, 0.845, 0.578)],
    [(3.627, 0, 1.3365), (3.625, 0.190, 1.335), (3.623, 0.370, 1.325), (3.606, 0.520, 1.308), (3.594, 0.572, 1.244), (3.602, 0.622, 1.148), (3.609, 0.667, 1.067), (3.609, 0.698, 1.016), (3.600, 0.746, 0.952), (3.578, 0.807, 0.854), (3.543, 0.836, 0.738), (3.488, 0.844, 0.647), (3.414, 0.845, 0.576)],
    [(3.686, 0, 1.279), (3.683, 0.194, 1.277), (3.668, 0.372, 1.269), (3.652, 0.533, 1.250), (3.636, 0.584, 1.205), (3.645, 0.632, 1.120), (3.658, 0.676, 1.043), (3.658, 0.701, 1.000), (3.648, 0.739, 0.946), (3.622, 0.794, 0.854), (3.579, 0.834, 0.738), (3.514, 0.843, 0.644), (3.429, 0.845, 0.568)],
    [(3.810, 0, 1.187), (3.806, 0.203, 1.185), (3.782, 0.398, 1.178), (3.732, 0.562, 1.163), (3.703, 0.619, 1.125), (3.702, 0.662, 1.064), (3.706, 0.701, 1.008), (3.712, 0.728, 0.960), (3.700, 0.760, 0.905), (3.670, 0.797, 0.830), (3.618, 0.831, 0.734), (3.543, 0.842, 0.636), (3.446, 0.845, 0.555)],
    [(3.920, 0, 1.093), (3.915, 0.212, 1.091), (3.883, 0.420, 1.083), (3.822, 0.594, 1.069), (3.780, 0.648, 1.042), (3.768, 0.679, 1.003), (3.767, 0.702, 0.968), (3.762, 0.716, 0.945), (3.747, 0.742, 0.909), (3.710, 0.788, 0.833), (3.650, 0.829, 0.721), (3.566, 0.841, 0.622), (3.459, 0.845, 0.540)],
    # The tailgate, nearly upright under the glass, and the lamps beside it.
    [(4.005, 0, 1.020), (4.000, 0.218, 1.018), (3.963, 0.436, 1.010), (3.888, 0.628, 0.992), (3.846, 0.673, 0.974), (3.827, 0.695, 0.946), (3.818, 0.713, 0.924), (3.807, 0.731, 0.901), (3.787, 0.757, 0.867), (3.744, 0.794, 0.797), (3.675, 0.827, 0.697), (3.582, 0.840, 0.606), (3.468, 0.845, 0.526)],
    [(4.036, 0, 0.976), (4.031, 0.219, 0.974), (3.998, 0.436, 0.967), (3.916, 0.632, 0.951), (3.884, 0.671, 0.935), (3.865, 0.699, 0.916), (3.850, 0.720, 0.895), (3.834, 0.740, 0.871), (3.809, 0.766, 0.835), (3.761, 0.798, 0.767), (3.687, 0.827, 0.674), (3.590, 0.840, 0.591), (3.473, 0.845, 0.516)],
    [(4.047, 0, 0.912), (4.043, 0.219, 0.911), (4.013, 0.431, 0.907), (3.949, 0.598, 0.899), (3.915, 0.660, 0.889), (3.890, 0.697, 0.874), (3.868, 0.724, 0.854), (3.847, 0.747, 0.828), (3.818, 0.773, 0.791), (3.768, 0.802, 0.727), (3.692, 0.828, 0.643), (3.594, 0.840, 0.572), (3.476, 0.845, 0.504)],
    [(4.050, 0, 0.825), (4.046, 0.219, 0.825), (4.020, 0.426, 0.824), (3.968, 0.579, 0.820), (3.934, 0.648, 0.813), (3.905, 0.695, 0.801), (3.879, 0.728, 0.784), (3.854, 0.755, 0.761), (3.823, 0.780, 0.729), (3.772, 0.806, 0.676), (3.696, 0.829, 0.606), (3.598, 0.840, 0.548), (3.479, 0.845, 0.491)],
    [(4.050, 0, 0.742), (4.046, 0.219, 0.742), (4.022, 0.424, 0.742), (3.976, 0.570, 0.740), (3.943, 0.642, 0.736), (3.912, 0.693, 0.728), (3.883, 0.730, 0.716), (3.857, 0.759, 0.698), (3.825, 0.784, 0.673), (3.774, 0.809, 0.630), (3.698, 0.830, 0.573), (3.601, 0.841, 0.526), (3.482, 0.845, 0.478)],
    # The bumper's upper edge standing out, its face, its lower edge.
    [(4.050, 0, 0.692), (4.046, 0.221, 0.692), (4.025, 0.426, 0.692), (3.984, 0.570, 0.701), (3.952, 0.645, 0.703), (3.917, 0.698, 0.702), (3.886, 0.736, 0.697), (3.858, 0.765, 0.682), (3.831, 0.793, 0.639), (3.778, 0.815, 0.602), (3.701, 0.833, 0.553), (3.604, 0.842, 0.512), (3.484, 0.845, 0.472)],
    [(4.058, 0, 0.672), (4.054, 0.222, 0.672), (4.032, 0.428, 0.672), (3.992, 0.575, 0.678), (3.961, 0.650, 0.679), (3.928, 0.704, 0.676), (3.896, 0.742, 0.668), (3.866, 0.770, 0.652), (3.834, 0.795, 0.621), (3.780, 0.816, 0.586), (3.703, 0.834, 0.541), (3.605, 0.842, 0.504), (3.485, 0.845, 0.467)],
    [(4.098, 0, 0.636), (4.092, 0.232, 0.636), (4.063, 0.434, 0.636), (4.023, 0.580, 0.635), (3.988, 0.662, 0.633), (3.951, 0.717, 0.629), (3.914, 0.754, 0.621), (3.881, 0.780, 0.609), (3.841, 0.801, 0.590), (3.785, 0.820, 0.558), (3.706, 0.835, 0.520), (3.608, 0.842, 0.488), (3.487, 0.845, 0.461)],
    tail(0.014, 0.620, 0.456),
    tail(0.004, 0.604, 0.451),
    tail(0.000, 0.578, 0.446),
    tail(0.002, 0.525, 0.440),
    tail(0.012, 0.465, 0.430, 0.003),
    tail(0.016, 0.432, 0.418, 0.006),
    tail(0.013, 0.412, 0.404, 0.004),
    tail(0.009, 0.400, 0.394),
    tail(0.016, 0.388, 0.383, 0.001),
    tail(0.034, 0.352, 0.352, 0.005),
    tail(0.062, 0.312, 0.318, 0.012),
    tail(0.095, 0.285, 0.292, 0.022),
]


def swell(points, normals):
    """The arches grow out of the sides, gently from far off, to a narrow flat edge."""
    out = points.copy()
    for axle in (0, 1):
        r = np.hypot(points[:, 0] - AXLES[axle], points[:, 2] - RADIUS[axle] - ARCH_UP)
        t = np.clip((SWELL[1] - r) / (SWELL[1] - SWELL[0]), 0, 1)
        out[:, 1] += 0.013 * t * t * (3 - 2 * t) * np.clip(normals[:, 1], 0, 1) ** 2
    return out


def loose():
    """How far `surface.fair` may move each point of the net to take the ripples out (m):
    little where a bend is meant, more where rows turn round the corners."""
    centre = np.array([row[0][0] for row in ROWS])
    most = np.full((len(ROWS), len(ROWS[0])), 0.004)
    front, back = centre < 0.9, (centre > 3.65) & (centre < 4.049)
    most[front, 5:10] = 0.008
    most[back, 4:10] = 0.018
    most[front, 3:5] = 0.0015
    most[:12], most[-15:] = 0.0008, 0.0008
    most[(centre > 3.55) & (centre < 3.65), 4:10] = 0.014
    most[(centre > 3.55) & (centre < 3.65), :4] = 0.0010
    return most


def shaped(points, places):
    """The net laid onto the calm surfaces of `tessel_form.py`, all but the rear bumper,
    the windscreen and its pillars, running into them gently."""
    u, v = places.T
    ahead = 1 - form.smooth((u - 19.5) / 2)
    sides = form.smooth((u - 19.5) / 2) * (1 - form.smooth((u - 27.5) / 2)) * form.smooth((v - 6.4) / 1.6)
    behind = form.smooth((u - 27.5) / 2) * (1 - form.smooth((u - 47 - 2.5 * form.smooth((v - 5.5) / 2.5)) / 1.4))
    out = points.copy()
    for weight, shape in ((ahead, form.front), (sides, form.sides), (behind, form.rear)):
        some = weight > 0
        out[some] += weight[some, None] * (form.onto(shape, points[some]) - points[some])
    return out


# The creases, folded in after: the line over the sill, nearly straight, where the doors turn
# out (skirts begin under it), and the V round the bonnet's raised middle.
SILL_LINE = [(1.10, 0.345), (3.10, 0.354)]
RIDGE = [(x, float(form.RIDGE(x))) for x in np.linspace(0.13, 1.0, 30)]
FOLDS = [
    surface.Fold(SIDE, SILL_LINE, (0, 1, 0), 0.010, 0.080, 0.030, (0.96, 1.04, 3.10, 3.20)),
    surface.Fold(TOP, RIDGE, (0, 0, 1), 0.0075, 0.060, 0.050, (0.13, 0.24, 0.84, 0.98)),
]
SHEET = surface.Sheet(surface.fair(ROWS, loose(), 1.0), mods=[*FOLDS, swell], fit=3, form=shaped)

# --- The lines cut into it ---------------------------------------------------------------

STEP = 0.08  # the lines' corners about this far apart (what is nearly flat, twice as far)
# From the side: the side glass with its black frame, the middle of the black pillar behind
# the door, the door.
DAYLIGHT = [(1.186, 0.902, 0), (1.295, 1.012), (1.395, 1.087), (1.605, 1.207), (1.847, 1.314), (2.100, 1.358), (2.450, 1.372), (2.850, 1.362), (3.120, 1.340), (3.310, 1.314), (3.372, 1.284), (3.424, 1.232), (3.484, 1.145), (3.496, 1.102), (3.480, 1.064), (3.425, 1.044), (3.246, 1.025), (2.900, 0.995), (2.550, 0.975), (2.100, 0.951), (1.400, 0.907)]
PILLAR = ((2.602, 0.975), (2.566, 1.372))
PILLAR_HALF = 0.042
DOOR = [(1.186, 0.902, 0), (1.206, 0.780), (1.224, 0.600), (1.231, 0.400), (1.240, 0.300), (1.290, 0.264), (1.700, 0.262), (2.200, 0.264), (2.460, 0.276), (2.555, 0.330), (2.600, 0.450), (2.618, 0.650), (2.612, 0.840), (2.600, 0.978, 0)]
SILL_CUT = [(1.262, 0.273), (1.180, 0.268), (1.060, 0.262)]  # the wing's lower edge behind the wheel
# From above: the windscreen, the bonnet's sides (from the head lamps back) and rear edge.
SCREEN = [(1.000, 0, 0), (1.008, 0.20), (1.026, 0.40), (1.056, 0.57), (1.072, 0.660), (1.098, 0.702), (1.150, 0.713), (1.300, 0.689), (1.500, 0.644), (1.700, 0.589), (1.800, 0.557), (1.850, 0.520), (1.861, 0.46), (1.838, 0.25), (1.826, 0, 0)]
LID_SIDE = [(0.600, 0.738), (0.750, 0.732), (0.870, 0.719), (0.945, 0.704)]
LID_REAR = [(0.932, 0.600), (0.906, 0.420), (0.880, 0.220), (0.870, 0.0)]
# From behind: the rear glass.
REAR_GLASS = [(0, 1.004, 0), (0.30, 1.003), (0.56, 1.000), (0.640, 0.998), (0.659, 1.003), (0.655, 1.020), (0.615, 1.115), (0.565, 1.225), (0.540, 1.268), (0.510, 1.291), (0.44, 1.303), (0.30, 1.314), (0, 1.321, 0)]
# From ahead (across, height), the head lamp corner by corner: its foot from the inner end out,
# up the outer end, back along the top to where the bonnet's front edge meets it, and the tip.
LAMP_FOOT = [(0.408, 0.605), (0.480, 0.6015), (0.570, 0.600), (0.660, 0.599), (0.735, 0.599), (0.778, 0.601)]
LAMP_END = [(0.788, 0.614), (0.779, 0.690), (0.760, 0.764), (0.742, 0.786)]
LAMP_TOP = [(0.700, 0.796), (0.625, 0.789), (0.550, 0.760), (0.488, 0.716), (0.437, 0.670)]
LAMP_DEEP = 0.050  # how far back the housing's floor lies
LAMP_TIP = [(0.406, 0.632), (0.398, 0.614)]
LID_FRONT = [(0.375, 0.684), (0.250, 0.690), (0.120, 0.691), (0.0, 0.691)]  # on from the lamp
GRILLE = [(0, 0.684, 0), (0.350, 0.680, 0.0), (0.380, 0.668, 0.010), (0.352, 0.634, 0.03), (0.270, 0.608, 0.05), (0.130, 0.596, 0.1), (0, 0.594, 0)]
# The floor between the wheels: the chassis' `floor`, and how far out it's flat (x, a).
PAN = (0.150, [(0.52, 0.44), (1.18, 0.44), (1.23, 0.70), (2.96, 0.70), (3.01, 0.57), (3.29, 0.57)])
WALL = 1.015  # the engine room's rear wall
INTAKE = [(0, 0.398, 0), (0.300, 0.397, 0.1), (0.440, 0.388, 0.05), (0.500, 0.350, 0.020), (0.440, 0.300, 0.05), (0.300, 0.268, 0.1), (0, 0.264, 0)]
# From behind at an angle (along `QUARTER`'s right, height), the tail lamp: its foot from the
# hatch out, up its end on the side, back along the top, down beside the hatch.
QUARTER = ((-0.6, 0.8, 0), (0, 0, 1), (0.8, 0.6, 0))
TAIL_FOOT = [(-1.945, 0.704), (-1.850, 0.700), (-1.750, 0.698), (-1.672, 0.699)]
TAIL_END = [(-1.656, 0.716), (-1.640, 0.800), (-1.625, 0.884), (-1.638, 0.910)]
TAIL_TOP = [(-1.715, 0.934), (-1.800, 0.953)]
TAIL_IN = [(-1.822, 0.936), (-1.880, 0.850), (-1.940, 0.770), (-1.972, 0.722)]
LIP = next(i for i, row in enumerate(ROWS) if row[0][0] == 3.5995)  # the roof's rear edge
# Where the bumpers end besides, edges of the skin that both versions share: in front from the
# wheel's opening forward under the wing to the head lamp's foot, along it, and along the
# bonnet's front edge; behind from the opening back to the tail lamp's foot, along it, and
# along the hatch's lower edge (row `HATCH_EDGE` of the net). (x, z)
FRONT_SEAM = [(0.470, 0.519), (0.400, 0.519), (0.352, 0.526), (0.330, 0.560)]
REAR_SEAM = [(3.826, 0.665), (3.802, 0.638), (3.765, 0.624), (3.700, 0.620), (3.640, 0.620)]
HATCH_EDGE = 48.0
# The mesh's corners lie on these lines of the net (and on what is cut into it): rows close
# together where the bumpers and lips turn, columns on every edge along the car.
ROWS_OF_MESH = (1.5, 3, 4, 5, 6.5, 8.6, 10.6, *range(12, 49), 49, 50, 51.2, 53, 55.6, 57, 58, 59, 60.5)
ACROSS = (0.0, 1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 6.5, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0)
ALONG = [1.11 + 0.221 * i for i in range(10)]  # the mesh's stations along the doors
GRID = (0.20, 13.0)  # how fine the lines cut are: metres and degrees from corner to corner


class Body:
    """The skin with every line cut into it, and what each of its regions is. `sheet`: the
    version's; `shared`: the plain car's `Body`, whose lines another version takes."""

    def __init__(self, sheet, grid=1.0, shared=None):
        self.skin = skin = surface.Skin(sheet, *(grid * g for g in GRID))
        base = shared.skin.sheet if shared else sheet
        if shared:  # (the same places in the plane it is triangulated in)
            skin.U, skin.V = shared.skin.U, shared.skin.V
        trace, cut = base.trace, skin.cut
        rows, m = sheet.shape[0] - 1, sheet.shape[1] - 1

        def off_arches(line):
            for axle in (0, 1):
                line = skin.trim(line, f"arch{axle}", False, 0.014)
            return line

        for axle in (0, 1):
            x, z = AXLES[axle], RADIUS[axle] + ARCH_UP
            places = surface.arch(base, (x, z), ARCH_R[axle])
            cut("", places, closed=False)
            skin.region(f"arch{axle}", [*places, (axle * rows, m)])
            # (Lines round it, their corners beside the opening's: even strips over the swelling.)
            ways = [((p[0] - x) / ARCH_R[axle], (p[2] - z) / ARCH_R[axle]) for p in base(places)]
            for out in (0.040, 0.095):
                cut("", trace(SIDE, [(x + (ARCH_R[axle] + out) * c, z + (ARCH_R[axle] + out) * s) for c, s in ways[1:-1:2] if z + ARCH_R[axle] * s > 0.44], (x - 0.7, x + 0.7)), closed=False)

        # Windows: each with a black edge.
        side = (1.0, 3.7)
        day = curve(DAYLIGHT, STEP * 1.5, True)
        self.daylight = cut("daylight", trace(SIDE, day, side))
        cut("side glass", trace(SIDE, inset(day, 0.012), side))
        for dx in (-PILLAR_HALF, PILLAR_HALF):
            line = [(car.lerp(PILLAR[0][0], PILLAR[1][0], t) + dx, car.lerp(PILLAR[0][1], PILLAR[1][1], t)) for t in np.linspace(-0.1, 1.1, 5)]
            cut("", skin.trim(trace(SIDE, line, side), "side glass"), closed=False)
        for name, view, line, near, edge in (("screen", TOP, SCREEN, (0.9, 2.2), 0.012), ("rear glass", REAR, REAR_GLASS, (3.5, 4.1), 0.028)):
            line = curve(line, STEP * 1.3)
            places = cut(name, trace(view, line, near), closed=False)
            skin.region(name, places)
            cut("", trace(view, half_inset(line, edge), near), closed=False)
            skin.region(name + " in", trace(view, half_inset(line, edge), near))
            if name == "screen":
                foot = places[: 1 + max(range(len(places) // 2), key=lambda i: line[i][1])]
            else:
                sill = places[: 1 + max(range(len(places)), key=lambda i: line[i][0])]

        # The head lamps; the bonnet between them and back to the windscreen.
        nose = (0.0, 0.7)
        foot_, end, top, tip, front = (trace(FRONT, line, nose) for line in (LAMP_FOOT, LAMP_END, LAMP_TOP, LAMP_TIP, LID_FRONT))
        self.lamp = cut("lamp", [*foot_, *end, *top, *tip])
        outline = [*LAMP_FOOT, *LAMP_END, *LAMP_TOP, *LAMP_TIP]
        cut("lamp in", trace(FRONT, inset(outline, 0.0045), nose))
        self.lid = [*front[::-1], top[-1]]
        self.lid_side = [end[-1], *trace(TOP, LID_SIDE, (0.3, 1.1))]
        rear = trace(TOP, LID_REAR, (0.7, 1.1))
        for line in (self.lid, self.lid_side, [self.lid_side[-1], *rear], [self.lid_side[-1], foot[-2]]):
            cut("", line, closed=False)
        skin.region("bonnet", [*self.lid, *top[-2::-1], *self.lid_side, *rear])
        skin.region("cowl", [self.lid_side[-1], *rear, *foot[:-1]])

        # The door, the wing.
        self.door = trace(SIDE, curve(DOOR, STEP * 1.6), side)
        skin.region("door", self.door)
        cut("", skin.trim(self.door, "daylight", False), closed=False)
        shoulder = [self.lid_side[-1], *trace(SIDE, [(1.030, 0.892), (1.110, 0.898)], (0.8, 1.4)), self.door[0]]
        cut("", shoulder, closed=False)
        low = off_arches([self.door[4], *trace(SIDE, SILL_CUT[1:], (0.9, 1.5))])
        cut("", low, closed=False)
        self.wing_seam = off_arches([*trace(SIDE, FRONT_SEAM, (0.2, 0.6)), foot_[-1]])
        cut("", self.wing_seam, closed=False)
        skin.region("fender", [*self.wing_seam, *end, *self.lid_side[1:], *shoulder[1:], *self.door[1:5], *low[1:]])

        # The tail lamps; the hatch between them, the glass its upper half.
        tail_ = (3.5, 4.2)
        foot_t, end_t, top_t, in_t = (trace(QUARTER, line, tail_) for line in (TAIL_FOOT, TAIL_END, TAIL_TOP, TAIL_IN))
        cut("tail", [*foot_t, *end_t, *top_t, *in_t])
        cut("tail in", trace(QUARTER, inset([*TAIL_FOOT, *TAIL_END, *TAIL_TOP, *TAIL_IN], 0.0045), tail_))
        edge = [(HATCH_EDGE, float(v)) for v in (0, 1, 1.6, 2.1)]
        self.hatch = [*edge, foot_t[0]]
        self.hatch_side = [top_t[-1], sill[-1]]
        cut("", self.hatch, closed=False)
        cut("", self.hatch_side, closed=False)
        skin.region("hatch", [*edge, foot_t[0], *in_t[::-1], *self.hatch_side, *sill[-2::-1]])
        self.quarter_seam = off_arches([foot_t[-1], *trace(SIDE, REAR_SEAM, (3.55, 3.95))])
        cut("", self.quarter_seam, closed=False)

        # The bumpers, up to those lines, and their openings.
        skin.region("front bumper", [*self.wing_seam, *foot_[-2::-1], *tip[::-1], *self.lid[::-1], (0.0, 0.0), (0.0, m)])
        skin.region("rear bumper", [*edge, *foot_t, *self.quarter_seam[1:], (rows, m), (rows, 0.0)])
        self.openings(sheet)

        # What is folded, as edges with a line close on either side; the bumpers' creases.
        sills = [[(x, 0.345 + 0.0045 * (x - 1.10) + up) for x in ALONG] for up in (0.084, 0.034, 0.0, -0.026)]
        ridge = [[(x, float(form.RIDGE(x)) + out) for x in np.linspace(0.16, 0.92, 11)] for out in (-0.026, 0.0, 0.026)]
        for line in sills:
            cut("", off_arches(trace(SIDE, line, (1.0, 3.2))), closed=False)
        for line in ridge:
            cut("", skin.trim(skin.trim(trace(TOP, line, (0.0, 1.1)), "lamp", False, 0.012), "bonnet", True, 0.012), closed=False)
        for u in self.CREASES:
            cut("", off_arches([(u, float(v)) for v in ACROSS]), closed=False)

        def columns(u):
            """The net's columns, and halves of them where it bends more between two; not
            where a crease runs between them."""
            if u < 13.5:
                return [*range(m), 2.5, 3.5, 4.5, 5.5, 6.5]
            if u < 21.5:
                return [0, 1, 2, 5, 6, 7, 8, 9, 10, 11]
            if u < 35:
                return [0, 1, 2, 3, 3.5, 4, 5, 6, 7, 8, 8.5, 9, 9.5, 10, 10.5]
            return [*range(m), 3.5, 4.5, 5.5, 6.5]

        def wanted(uv):
            at = skin.flat(uv)
            if any(skin.within(name, at) for name in ("grille", "intake", "lamp in")):
                return False
            # (The glass is nearly flat.)
            glass = any(skin.within(name, at) for name in ("side glass", "screen in", "rear glass in"))
            return not glass or (uv[1] == int(uv[1]) and (int(uv[0]) + int(uv[1])) % 2 == 0)

        places = [(float(u), float(v)) for u in ROWS_OF_MESH if u not in self.COVERED for v in columns(u)]
        # (Under the shoulder the net's rows fan out to the arches: an even grid there instead.)
        places = [q for q in places if not (21.5 < q[0] < 36.5 and 8.2 < q[1] < 11.5)]
        grid = [(x, z) for x in ALONG for z in (0.525, 0.63, 0.73, 0.815)]
        grid = [q for q in grid if min(math.dist(q, (AXLES[k], RADIUS[k] + ARCH_UP)) - ARCH_R[k] for k in (0, 1)) > 0.125]
        places += [q for q in base.trace(SIDE, grid, (1.0, 3.3)) if not any(skin.within(f"arch{k}", skin.flat(q)) for k in (0, 1))]
        skin.lattice = [q for q in places if q[1] == 0 or wanted(q)]

    INTAKE = INTAKE
    CREASES = (4.0, 58.0, float(LIP))  # rows of the net that are edges of the mesh
    COVERED = ()  # rows of the mesh that another part hides

    def openings(self, sheet):
        skin, near = self.skin, (-0.1, 0.5)
        for name, line, depth in (("grille", GRILLE, 0.035), ("intake", self.INTAKE, 0.060)):
            line = surface.filleted(line, STEP)
            places = skin.cut(name, sheet.trace(FRONT, line, near), closed=False)
            skin.region(name, places)
            small = skin.cut("", sheet.trace(FRONT, half_inset(line, 0.007), near), closed=False)
            skin.region(name + " in", small)
            skin.press(name + " in", pressed(depth, (1, 0, 0)))
        # The head lamps are real housings (`head_lamps` fills them), the tail lamps' glass lies a
        # little in.
        skin.press("lamp in", pressed(LAMP_DEEP, (1, 0, 0)))
        skin.press("tail in", pressed(0.004, (-0.80, -0.6, 0)))

    def kind(self, c, p):
        """(piece, tone, inside) of the triangle whose middle is `c` (flat), `p`."""
        within = lambda name: self.skin.within(name, c)  # noqa: E731
        x, a, z = p
        cabin = "Trim" if x > WALL else "Inside"
        if within("arch0") or within("arch1"):
            return None
        if within("lamp"):
            return "Shell", ("Headliner" if within("lamp in") else "Metal"), None
        if within("tail"):
            return "Shell", ("TailBrake" if within("tail in") else "Dark"), None  # (`lamp_carriers` closes it behind)
        if within("front bumper"):
            # (Nobody sees the inside of the openings' floors.)
            deep = within("grille in") or within("intake in")
            return ("FrontBumper", "Dark", None) if within("grille") or within("intake") else ("FrontBumper", "Paint", None if deep else "Inside")
        if within("rear bumper"):
            return "RearBumper", "Paint", "Trim"  # (seen from the seats, over the boot's floor)
        if within("daylight"):
            t = (z - PILLAR[0][1]) / (PILLAR[1][1] - PILLAR[0][1])
            off = x - car.lerp(PILLAR[0][0], PILLAR[1][0], t)
            piece = "Door.R" if off < 0 else "Shell"
            return (piece, "Glass", None) if within("side glass") and abs(off) > PILLAR_HALF else (piece, "Dark", "Trim")
        # (The screen's black edges are on the glass: seen from inside there's the lining beside them.)
        for name, piece in (("screen", "Shell"), ("rear glass", "Hatch")):
            if within(name):
                return piece, "Glass" if within(name + " in") else "Dark", "Trim" if name == "rear glass" and not within(name + " in") else None
        if within("hatch"):
            return "Hatch", "Paint", "Trim"
        if within("bonnet"):
            return "Bonnet", "Paint", "Inside"
        if within("cowl"):
            return "Shell", "Dark", "Trim"
        if within("door"):
            return "Door.R", "Paint", "Trim"
        # (With what lies between its line and the arch's.)
        if within("fender") or (x < 1.0 and a > 0.8 and z < 0.72):
            return "Fender.R", "Paint", "Trim" if x > WALL - (0.25 if z > 0.80 else 0.10) and z > 0.60 else cabin
        if z > 1.2 and a < 0.58:
            return "Shell", "Paint", "Headliner"
        return "Shell", "Paint", cabin


# --- The 2.0R's own parts -----------------------------------------------------------------


def sport_bumpers(points, normals):
    """The 2.0R's bumpers under their own pieces (`blade`, `rear_skirt`): the plain car's, the
    lower edge behind raised in the middle."""
    x, a, z = points.T
    out = points.copy()
    out[:, 2] += (x > AXLES[1] + 0.40) * 0.030 * np.clip((0.365 - z) / 0.06, 0, 1) * np.interp(np.abs(a), (0.55, 0.72), (1.0, 0.0))
    return out


def band(mesh, stations, tones):
    """A strip along a bumper on both sides of the middle: `stations` on the right, each the
    section's corners (x, a, z) from the inner upper one on; `tones` of the faces between."""
    whole = [[(x, -a, z) for x, a, z in ring] for ring in stations[:0:-1]] + stations
    for p, q in zip(whole, whole[1:]):
        for i, tone in enumerate(tones):
            quad = [P(*p[i]), P(*q[i]), P(*q[i + 1]), P(*p[i + 1])]
            mesh.face(quad if p[0][0] < AXLES[0] else quad[::-1], tone)
    for ring in (whole[0], whole[-1]):  # (its clean ends at the wheels)
        end = [P(*c) for c in ring]
        if (car.normal(end).y > 0) == (ring[0][0] < AXLES[0]):
            end.reverse()
        mesh.face(end, "Paint")


def arch_edge(axle, z, ahead, gap=0.004):
    """Where a wheel's opening is at height `z`, on its side ahead or behind,
    `gap` short of it."""
    d = math.sqrt(max(ARCH_R[axle] ** 2 - (z - RADIUS[axle] - ARCH_UP) ** 2, 0.0))
    return AXLES[axle] - d - gap if ahead else AXLES[axle] + d + gap


def along_plan(line, n, end):
    """`n` stations along a bumper's plan (x, a) up to where its x is `end`: the point and the
    way out."""
    way = np.gradient(line, axis=0)
    way /= np.linalg.norm(way, axis=1)[:, None]
    s = np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(line, axis=0), axis=1))])
    first, last = np.interp(0.0, line[:, 1], s), np.interp(end, line[:, 0], s)
    # (Near together round the corner.)
    turned = np.concatenate([[0], np.cumsum(np.abs(np.diff(np.unwrap(np.arctan2(way[:, 1], way[:, 0])))))])
    size = (s - first) / 0.20 + (turned - np.interp(first, s, turned)) / 0.17
    at = np.interp(np.linspace(0, np.interp(last, s, size), n), size, s)
    return [(np.array([np.interp(t, s, line[:, k]) for k in (0, 1)]), np.array([-np.interp(t, s, way[:, 1]), np.interp(t, s, way[:, 0])])) for t in at]


def blade(mesh):
    """The front blade: a shape of its own from wheel to wheel, one hard upper edge standing
    out, a smooth face under it falling back a little, tucked in at the bottom."""
    stations = []
    count = 11
    for k, (p, out) in enumerate(along_plan(form.LINE, count, 0.462)):
        out = out if p[1] > 1e-6 else np.array([-1.0, 0.0])
        t = float(form.smooth((p[1] - 0.26) / 0.40))
        flush = float(form.smooth((p[0] - 0.15) / 0.30))  # (nearly so with the wing at the wheel)
        top = 0.246 + 0.068 * t
        ring = []
        for d, z in ((-0.030, top + 0.008), (0.022, top), (0.026, top - 0.022), (0.020, 0.196), (0.008, 0.184), (-0.060, 0.186)):
            q = p + out * (d if d < 0 else d * (1 - 0.70 * flush))
            x = arch_edge(0, z, True) if k == count - 1 else q[0]
            ring.append((float(x), float(q[1]), z))
        stations.append(ring)
    band(mesh, stations, ("Paint", "Paint", "Paint", "Paint", "Dark"))


def rear_skirt(mesh, sheet):
    """The lower part of the rear bumper: a sharp ledge standing out all round, an upright
    face under it, cut higher between the corners."""
    line = sheet([(57.0, float(v)) for v in np.linspace(0, 12, 200)])[:, :2]
    line = np.concatenate([[line[0] - [0, 0.1]], line[1:]])
    stations = []
    count = 11
    for k, (p, out) in enumerate(along_plan(line * [-1, 1], count, -(AXLES[1] + 0.352))):
        out = out if p[1] > 1e-6 else np.array([-1.0, 0.0])
        a = p[1]
        flush = float(form.smooth((-p[0] - AXLES[1] - 0.35) / -0.30 + 1))
        top = 0.432 - 0.030 * float(form.smooth((a - 0.60) / 0.22))
        low = 0.338 - 0.046 * float(form.smooth((a - 0.55) / 0.16))
        ring = []
        for d, z in ((-0.030, top + 0.010), (0.013, top), (0.016, top - 0.016), (0.010, low + 0.010), (0.000, low), (-0.050, low + 0.004)):
            q = p + out * (d if d < 0 else d * (1 - 0.60 * flush))
            x = arch_edge(1, z, False) if k == count - 1 else -q[0]
            ring.append((float(x), float(q[1]), z))
        stations.append(ring)
    band(mesh, stations, ("Paint", "Paint", "Paint", "Paint", "Dark"))


def sport_skirts(mesh):
    """Sills tucked in at the bottom, their crisp upper edge flaring up to close into the rear
    arch."""
    x0, x1 = arch_edge(0, 0.30, False, 0.014), arch_edge(1, 0.40, True, 0.014)
    rings = []
    stations = (x0, 1.45, 1.90, 2.35, 2.50, 2.58, 2.66, 2.84, x1)
    for k, x in enumerate(stations):
        top = float(np.interp(x, (2.50, 2.58, 2.66, 2.84, x1), (0.330, 0.372, 0.420, 0.456, 0.486)))
        at = lambda z: float(form.side(np.array(x), np.array(z)))  # noqa: E731, B023
        out = 0.018 + 0.010 * float(np.interp(x, (2.5, x1), (0, 1)))
        # (At the ends flat against the side: deeper in they would stand in the wheel's well.)
        in_ = 0.012 if k in (0, len(stations) - 1) else 0.055
        section_ = [(at(0.30) - in_, 0.182), (at(0.30) - 0.004, 0.180), (at(0.30) + 0.012, 0.196), (at(0.30) + out, 0.262), (at(top - 0.014) + out, top - 0.012), (at(top) - 0.012, top)]
        ring = []
        for a, z in section_:
            edge = arch_edge(0, z, False, 0.014) if k == 0 else arch_edge(1, z, True, 0.014) if k == len(stations) - 1 else x
            ring.append(P(edge, a, z))
        rings.append(ring)
    car.solid(mesh, rings, "Paint")


def sport_sheet():
    return surface.Sheet(surface.fair(ROWS, loose(), 1.0), mods=[*FOLDS, swell, sport_bumpers], fit=3, form=shaped)


class Sport(Body):
    INTAKE = [(0, 0.404, 0), (0.420, 0.404, 0.05), (0.535, 0.394, 0.020), (0.548, 0.345, 0.020), (0.470, 0.283, 0.05), (0.300, 0.264, 0.1), (0, 0.260, 0)]
    CREASES = (4.0, float(LIP))
    COVERED = (1.5, 3, 58, 59)

    def kind(self, c, p):
        """(What the blade and the rear skirt cover is dark: nobody sees it.)"""
        what = super().kind(c, p)
        if what and what[0] == "RearBumper" and p[2] < 0.380 and what[1] == "Paint":
            return what[0], "Dark", what[2]
        return what


def sport_details(pieces, sheet):
    near = (-0.1, 0.5)
    mesh = pieces.mesh("SportFrontBumper")
    # A mesh in the grille and in the intake, the bars between.
    for i in range(7):
        a = 0.010 + 0.048 * i
        lay(sheet, mesh, FRONT, [(a, 0.604 + 0.10 * max(a - 0.18, 0) + 0.12 * max(a - 0.25, 0)), (a + 0.004, 0.604 + 0.10 * max(a - 0.18, 0) + 0.12 * max(a - 0.25, 0)), (a + 0.004, 0.674), (a, 0.674)], "Trim", -0.022, near)
    for z, half in ((0.628, 0.27), (0.650, 0.325)):
        lay(sheet, mesh, FRONT, [(0.0, z), (half, z), (half, z + 0.004), (0.0, z + 0.004)], "Trim", -0.020, near)
    for z in (0.300, 0.330, 0.360):
        lay(sheet, mesh, FRONT, [(0.0, z), (0.45, z), (0.45, z + 0.004), (0.0, z + 0.004)], "Trim", -0.034, near)
    for i in range(8):
        a = 0.030 + 0.056 * i
        lay(sheet, mesh, FRONT, [(a, 0.282), (a + 0.004, 0.282), (a + 0.004, 0.392), (a, 0.392)], "Trim", -0.034, near)
    blade(pieces.whole("SportFrontBumper"))
    plate(sheet, mesh, FRONT, 0.412, 0.522, 0.260, 0.010, near)
    # Behind on the right a dark cut-out of the apron over the tailpipe (the game draws that).
    whole, dark = pieces.whole("SportRearBumper"), car.Mesh()
    lay(sheet, dark, REAR, [(0.330, 0.340), (0.358, 0.366), (0.410, 0.380), (0.460, 0.380), (0.512, 0.366), (0.540, 0.340)], "Dark", 0.026, (3.7, 4.2))
    for face in dark.faces:
        whole.face([dark.verts[i] for i in face], "Dark")
    rear_skirt(whole, sheet)
    sport_skirts(pieces.mesh("SideSkirt.R"))
    roof_spoiler(pieces, 0.205, -0.002)


def meshed(made, grid):
    """The skin's corners, its triangles and what each is."""
    skin = made.skin
    flat, where, tris = skin.triangles()
    where[np.abs(where[:, 1]) < 1e-6, 1] = 0.0
    kinds = [made.kind(tuple(sum(flat[i][k] for i in t) / 3 for k in (0, 1)), where[list(t)].mean(axis=0)) for t in tris]
    # (The wheels' openings and the sheet's edges stay where they are.)
    (last, side_), hold = (n - 1 for n in skin.sheet.shape), []
    for i, ((x, _, z), (u, v)) in enumerate(zip(where, skin.uv)):
        if u < 1e-6 or u > last - 1e-6 or v > side_ - 1e-6 or min(abs(math.hypot(x - AXLES[k], z - RADIUS[k] - ARCH_UP) - ARCH_R[k]) for k in (0, 1)) < 2e-3:
            hold.append(i)
    if grid >= 1:  # (a fine mesh, to judge the sheet by, stays as it is)
        where, tris, _ = skin.fit(flat, where, tris, [kind and kind[:2] for kind in kinds], SMOOTH, hold)
    keep = [i for i, kind in enumerate(kinds) if kind]
    return flat, where, [tris[i] for i in keep], [kinds[i] for i in keep]


BUMPERS = ("FrontBumper", "RearBumper")


# The insides laid with fewer corners than their outsides: piece and tone, how far off the skin.
INNER = {("FrontBumper", "Inside"): 0.050, ("RearBumper", "Trim"): 0.050, ("Bonnet", "Inside"): 0.014, ("Door.R", "Trim"): 0.012, ("Fender.R", "Inside"): 0.024, ("Hatch", "Trim"): 0.016, ("Shell", "Trim"): 0.015, ("Shell", "Headliner"): 0.015, ("FrontBumper", "Trim"): 0.030, ("Fender.R", "Trim"): 0.016}


def body(pieces, grid):
    """The skin, and the 2.0R's bumpers in it: their corners on the shared edges are the plain
    car's."""
    plain = Body(SHEET, grid)
    flat, where, tris, kinds = meshed(plain, grid)
    carving.lay_skin(pieces, P, flat, where, tris, kinds, INNER)
    ours = Sport(sport_sheet(), grid, plain)
    flat2, where2, tris2, kinds2 = meshed(ours, grid)
    # (The same places of the sheet: found by where they lie in it.)
    shell = {i for t, k in zip(tris, kinds) if k[0] not in BUMPERS for i in t}
    at = {(round(flat[i][0], 4), round(flat[i][1], 4)): i for i in shell}
    edge = {i for t, k in zip(tris2, kinds2) if k[0] not in BUMPERS for i in t} & {i for t, k in zip(tris2, kinds2) if k[0] in BUMPERS for i in t}
    for i in edge:
        q = flat2[i]
        j = at.get((round(q[0], 4), round(q[1], 4))) or min(shell, key=lambda k: math.dist(flat[k], q))
        if math.dist(flat[j], q) > 2e-3:
            sys.exit(f"the bumpers' edge has no corner of the shell at {where2[i]}")
        where2[i] = where[j]
    for name in BUMPERS:
        pieces.other_make("Sport" + name, name)
    carving.lay_skin(pieces, P, flat2, where2, tris2, kinds2, INNER, lambda piece: "Sport" + piece if piece in BUMPERS else None)
    openings = [((AXLES[k], RADIUS[k] + ARCH_UP), ARCH_R[k], TRACK[k] / 2 - TIRE_WIDTH[k] / 2 - WELL_CLEARANCE[k]) for k in (0, 1)]
    # (The floor ahead of the front wheels and behind the rear ones goes with the bumpers.)
    surface.underneath(pieces.mesh("Shell"), P, where, tris, openings, [pieces.mesh(name) for name in BUMPERS], PAN, [pieces.mesh("Fender.R"), None])
    surface.underneath(car.Mesh(), P, where2, tris2, openings, [pieces.mesh("Sport" + name) for name in BUMPERS], PAN, [car.Mesh(), None])
    # The engine room's rear wall, out to the wings, over the wheel wells; from its top a shelf up
    # to the windscreen's foot (what is seen over the dash).
    top = [(0, 0.900), (0.22, 0.897), (0.42, 0.888), (0.60, 0.870), (0.690, 0.856), (0.738, 0.835)]
    side_ = [(float(SHEET(SHEET.trace(SIDE, [(WALL, z)], (0.8, 1.3)))[0][1]) - 0.008, z) for z in (0.78, 0.70, 0.615)]
    wall = [(0, 0.25), (0.47, 0.25), (0.47, 0.615), *side_[::-1], *top[::-1]]
    pieces.face("Shell", [P(WALL, a, z) for a, z in wall], (0, 1, 0), "Inside", "Trim")
    foot = SHEET(SHEET.trace(TOP, [(0.945, 0.0), (0.950, 0.22), (0.965, 0.42), (0.990, 0.60), (1.012, 0.690), (1.006, 0.728)], (0.7, 1.3)))
    for (a0, z0), (a1, z1), p, q in zip(top, top[1:], foot, foot[1:]):
        shelf = [P(WALL, a0, z0), P(WALL, a1, z1), P(q[0], q[1], q[2] - 0.006), P(p[0], p[1], p[2] - 0.006)]
        pieces.face("Shell", shelf, (0, 0, 1), "Trim", "Inside")
    # The front wells' backs behind that wall, lined (seen from the seats beside the dash).
    r = ARCH_R[0] + 0.004
    arc = [(AXLES[0] + r * math.cos(t), RADIUS[0] + ARCH_UP + r * math.sin(t)) for t in np.linspace(math.acos((WALL - AXLES[0]) / r), -0.18, 4)]
    for (x0, z0), (x1, z1) in zip(arc, arc[1:]):
        pieces.face("Shell", [P(x0, 0.468, z0), P(x0, 0.836, z0), P(x1, 0.836, z1), P(x1, 0.468, z1)], (0, -1, 0), "Trim")
    pieces.face("Shell", [P(WALL, 0.468, 0.25), *(P(x, 0.468, z) for x, z in arc)], (-1, 0, 0), "Trim")
    return ours, plain


# --- Details lifted off the skin ----------------------------------------------------------


def lay(sheet, mesh, view, outline, tone, lift, near):
    surface.patch(sheet, P, mesh, view, outline, tone, lift, near)


def head_lamps(shell, plain):
    """What stands in the open housings: a big bright bowl cut off by the lamp's foot, its
    reflector fluted, a small one over it, and beyond a wall the indicator's little bulb. All
    concave: seen from the side their far walls show."""
    near = (0.0, 0.7)
    surface.seam(SHEET, P, shell, [*plain.lamp, plain.lamp[0]], 0.0045, 0.0014)

    def at(outline, back):
        points = SHEET(SHEET.trace(FRONT, outline, near))
        points[:, 0] += back
        return points

    def face(points, tone, way=(-1, 0, 0)):
        quad = [P(*p) for p in points]
        if car.normal(quad).dot(Vector(P(*way)) - Vector(P(0, 0, 0))) < 0:
            quad.reverse()
        shell.face(quad, tone)

    def bowl(a, z, steps, n, foot, outer):
        """Rings (radius, how far back, the tone of the band inwards from it, another every
        second facet)."""
        circle = lambda r: [(a + r * math.cos(2 * math.pi * i / n), max(z + r * math.sin(2 * math.pi * i / n), foot)) for i in range(n)]  # noqa: E731
        rings = [at(circle(r), back) for r, back, *_ in steps]
        for k, (p, q) in enumerate(zip(rings, rings[1:])):
            for i in range(n):
                j = (i + 1) % n
                face([p[i], p[j], q[j], q[i]], steps[k][2 + i % 2])
        face(rings[-1], steps[-1][2])
        wall = at(circle(steps[0][0]), LAMP_DEEP)
        for i in range(n):  # (its outside, down to the housing's floor)
            j = (i + 1) % n
            mid = (rings[0][i] + rings[0][j]) / 2
            if mid[2] > foot + 0.002:
                face([rings[0][i], rings[0][j], wall[j], wall[i]], outer, (0, mid[1] - a, mid[2] - z))

    bowl(0.572, 0.664, ((0.073, 0.004, "Metal", "Metal"), (0.042, 0.034, "HeadLamp", "HeadLamp"), (0.017, 0.043, "Trim", "Trim"), (0.012, 0.028, "Metal", "Metal")), 14, 0.6075, "Headliner")
    bowl(0.660, 0.742, ((0.030, 0.012, "Metal", "Metal"), (0.017, 0.030, "HeadLamp", "HeadLamp"), (0.006, 0.036, "Metal", "Metal")), 8, 0.0, "Headliner")
    wall = [(0.664, 0.606), (0.684, 0.690), (0.718, 0.776)]
    low, high = at(wall, LAMP_DEEP), at(wall, 0.012)
    for i in (0, 1):
        for way in (-1, 1):
            face([low[i], low[i + 1], high[i + 1], high[i]], "Metal", (0, way, 0))
    bulb = [(0.714, 0.668), (0.746, 0.666), (0.744, 0.700), (0.722, 0.704)]
    face(at(bulb, 0.040), "Indicator")
    for i in range(4):  # (its bowl)
        p, q = at([bulb[i], bulb[(i + 1) % 4]], 0.040), at([bulb[i], bulb[(i + 1) % 4]], 0.026)
        c = np.array([0.7315, 0.6845])
        for k in (0, 1):
            q[k][1:] = c + (q[k][1:] - c) * 1.35
        face([p[0], p[1], q[1], q[0]], "Metal")


def tail_lamps(shell):
    """In the red glass near the hatch a round clear lamp (reversing) in a bright ring, and
    beside it the indicator behind red glass of its own (`TailTurn`: red when off, it flashes
    red; an amber one would always show)."""
    near = (3.5, 4.2)
    on = lambda outline, tone, lift: lay(SHEET, shell, QUARTER, outline, tone, lift, near)  # noqa: E731
    on(ellipse(-1.842, 0.812, 0.036, 0.040, 0, 14), "Metal", 0.001)
    on(ellipse(-1.842, 0.812, 0.030, 0.034, 0, 14), "ReverseLamp", 0.003)
    for x0, x1, grow, tone, lift in ((-1.800, -1.668, 0.0025, "Dark", 0.0005), (-1.800, -1.668, 0.0, "TailTurn", 0.0025)):
        middle = (x0 + x1) / 2
        for p, q in ((x0 - grow, middle), (middle, x1 + grow)):
            on([(p, 0.782 - grow), (q, 0.782 - grow), (q, 0.842 + grow), (p, 0.842 + grow)], tone, lift)


def roof_edge(mesh, a_end, back, drop, thick, ends):
    """A lip along the roof's rear edge, `back` behind it, its ends turned down beside the
    glass (`ends`: (across, height) on)."""
    stations = []
    for a in (0.0, 0.20, 0.36, a_end):
        x, _, z = SHEET(SHEET.trace(TOP, [(3.580, a)], (3.3, 3.8)))[0]
        stations.append((x, a, z, 0.0, 1.0))
    for i, (a, z) in enumerate(ends):
        x = SHEET(SHEET.trace(REAR, [(a, z)], (3.4, 4.1)))[0][0]
        stations.append((x - 0.012, a, z, 60 + 20 * i, 0.62 - 0.30 * i))
    rings = []
    for side in (-1, 1):
        for x, a, z, turn, k in stations if side > 0 else stations[:0:-1]:
            up = (math.sin(math.radians(turn)), math.cos(math.radians(turn)))
            ring = [(-0.045, 0.0015), (back * 0.55, 0.004 - drop * 0.4), (back, -drop), (back * 0.97, -drop - 0.012), (0.012, -thick), (-0.045, -0.014)]
            rings.append([P(x + d * k, side * (a + up[0] * e * k), z + up[1] * e * k) for d, e in ring])
    lip = car.Mesh()
    car.solid(lip, rings, "Paint")
    for face in lip.faces:  # (dark underneath)
        points = [lip.verts[i] for i in face]
        n = car.normal(points).normalized()
        mesh.face(points, "Dark" if n.z < -0.30 or n.y > 0.5 else "Paint")


def plate(sheet, *args):
    surface.plate(sheet, P, *args)


def details(pieces, plain):
    """What both versions have."""
    shell, door, hatch, bonnet = (pieces.mesh(name) for name in ("Shell", "Door.R", "Hatch", "Bonnet"))
    seam = lambda mesh, places, width=0.006, lift=0.0016: surface.seam(SHEET, P, mesh, places, width, lift)  # noqa: E731
    head_lamps(shell, plain)
    tail_lamps(shell)
    seam(door, plain.skin.trim(plain.door, "daylight", False))
    seam(bonnet, plain.lid_side)
    seam(bonnet, plain.lid, 0.007)
    seam(pieces.mesh("Fender.R"), plain.wing_seam, 0.005)
    seam(shell, plain.quarter_seam, 0.005)
    seam(hatch, plain.hatch)
    seam(hatch, plain.hatch_side)
    # The handle, black as on the plainer cars.
    for grow, lift in ((0.0, 0.002), (-0.012, 0.012)):
        x0, x1, z0, z1 = 2.300 - grow, 2.485 + grow, 0.780 - grow * 1.3, 0.838 + grow * 1.0
        lay(SHEET, door, SIDE, car.rounded(x0, x1, z0, z1, ((z1 - z0) / 2.1,) * 4, 2), "Dark", lift, (2.1, 2.8))
    # The side indicators; the black triangle the mirror grows from.
    lay(SHEET, pieces.mesh("Fender.R"), SIDE, car.rounded(1.118, 1.178, 0.722, 0.750, (0.006,) * 4, 1), "Indicator", 0.005, (0.9, 1.4))
    lay(SHEET, door, SIDE, [(1.200, 0.911), (1.420, 0.918), (1.440, 1.090), (1.330, 1.022)], "Dark", 0.004, (1.0, 1.7))
    # The hatch: a dark bar over the plate, the third brake lamp under the roof's edge, the
    # wiper (on the left as it is parked).
    near = (3.5, 4.2)
    lay(SHEET, hatch, REAR, [(0.0, 0.878), (0.19, 0.878), (0.345, 0.880), (0.362, 0.900), (0.345, 0.922), (0.19, 0.928), (0.0, 0.930)], "Dark", 0.011, near)
    plate(SHEET, hatch, REAR, 0.748, 0.860, 0.260, 0.006, near)
    lay(SHEET, hatch, REAR, [(0.0, 1.270), (0.120, 1.268), (0.120, 1.288), (0.0, 1.290)], "BrakeLamp", 0.004, near)
    whole = pieces.whole("Hatch")
    arm = car.Mesh()
    lay(SHEET, arm, REAR, [(0.0, 1.030), (0.20, 1.048), (0.42, 1.060), (0.42, 1.074), (0.20, 1.070), (0.0, 1.062)], "Dark", 0.012, near)
    for face in arm.faces:
        whole.face([(-arm.verts[i].x, arm.verts[i].y, arm.verts[i].z) for i in reversed(face)], "Dark")
    roof_edge(whole, 0.480, 0.052, 0.010, 0.030, [(0.548, 1.268), (0.572, 1.215)])
    # The fuel flap, on the left. (Few corners: the model's middle has to stay the car's.)
    ring = car.Mesh()
    circle = ellipse(3.620, 0.800, 0.086, 0.086, 0, 8)
    surface.seam(SHEET, P, ring, SHEET.trace(SIDE, [*circle, circle[0]], (3.3, 3.9)), 0.005, 0.0016)
    for face in ring.faces:
        pieces.whole("Shell").face([(-ring.verts[i].x, ring.verts[i].y, ring.verts[i].z) for i in reversed(face)], "Dark")
    # The wipers, parked at the windscreen's foot.
    for a0, a1 in ((0.02, 0.50),):
        lay(SHEET, shell, TOP, [(1.030, a0), (1.052, a0), (1.080, a1), (1.068, a1)], "Dark", 0.012, (0.9, 1.3))


def front_details(pieces, sheet):
    """The plain car's grille (a broad painted bar across it) and plates."""
    mesh = pieces.mesh("FrontBumper")
    lay(sheet, mesh, FRONT, [(0.0, 0.614), (0.140, 0.617), (0.255, 0.629), (0.322, 0.656), (0.170, 0.662), (0.0, 0.662)], "Paint", -0.006, (-0.1, 0.5))
    plate(sheet, mesh, FRONT, 0.408, 0.518, 0.260, 0.010, (-0.1, 0.5))
    for z in (0.300, 0.345):  # (slats deep in the intake)
        face = [sheet(sheet.trace(FRONT, [(a, z)], (-0.1, 0.5)))[0][0] + 0.035 for a in (0.0, 0.20, 0.40)]
        for i, (a0, a1) in enumerate(((0.0, 0.20), (0.20, 0.40))):
            quad = [P(face[i], a0, z), P(face[i], a0, z + 0.010), P(face[i + 1], a1, z + 0.010), P(face[i + 1], a1, z)]
            mesh.face(quad, "Trim")


def lamp_carriers(shell):
    """What holds a head lamp with the panels off: a plate behind it and a leg to the frame rail.
    Behind the tail lamp a lining (seen with the hatch off)."""
    back = [Vector(P(*q)) for q in SHEET(SHEET.trace(QUARTER, inset([*TAIL_FOOT, *TAIL_END, *TAIL_TOP, *TAIL_IN], 0.002), (3.5, 4.2))) + np.array([-0.010, -0.008, 0])]
    way = Vector((-1, 1, 0))
    middle = sum(back, Vector()) / len(back)
    for p, q in zip(back, back[1:] + back[:1]):
        tri = [p, q, middle]
        shell.face(tri if car.normal(tri).dot(way) > 0 else tri[::-1], "Trim")
    plate_ = []
    for a in (0.42, 0.52, 0.62, 0.74):
        x = float(SHEET(SHEET.trace(FRONT, [(a, 0.650)], (0.0, 0.7)))[0][0]) + LAMP_DEEP + 0.030
        plate_.append(section(x, a, 0.575, [(0.018, 0), (0, 0), (0, 0.120), (0.018, 0.120)]))
    car.solid(shell, plate_, "Trim")
    car.solid(shell, [section(0.300, a, 0.400, [(0.20, 0), (0, 0.100), (0, 0.200), (0.20, 0.060)]) for a in (0.480, 0.530)], "Trim")


# The widebody flares (as `vireo.py`'s): their section, out from the arch's edge and from the body.
FLARE = [(0.110, -0.003), (0.078, 0.007), (0.046, 0.022), (0.018, 0.037), (0.0, 0.043), (-0.008, -0.004)]


def wide_body(pieces):
    """Flares for wider wheels, running out smoothly onto the body."""
    side_at = lambda x, z: float(SHEET(SHEET.trace(SIDE, [(x, z)], (x - 0.4, x + 0.4)))[0][1])  # noqa: E731
    for axle, mesh in ((0, pieces.stand_in("WideFender.R", "Fender.R")), (1, pieces.mesh("RearFlare.R"))):
        car.flare(mesh, P, side_at, (AXLES[axle], RADIUS[axle] + ARCH_UP), ARCH_R[axle] + 0.003, FLARE, 4, (0.27, 0.31)[axle], None, lambda t: car.smooth(min(t, 1 - t) / 0.30), 14)


# The driver's eye (the chassis' `eye`, from this nose): x, a, z; the driver sits on the left.
EYE = Vector((2.06, -0.37, 1.14))
CONVEX = (25, 50)
DOOR_GLASS = (0.085, 0.055)
MIRROR_AT = (1.480, 0.905, 1.012)


def mirrors(pieces):
    pod = ((0.128, 0.30, 0.34), (0.118, 0.62, 0.62), (0.085, 0.93, 0.92), (0.035, 1.09, 1.10), (0.004, 1.10, 1.12))
    foot = ((1.400, 0.745, 0.945, 0.070, 0.024), (1.415, 0.800, 0.950, 0.052, 0.018), (1.435, 0.852, 0.972, 0.042, 0.016))
    for side in (-1, 1):
        car.door_mirror(pieces, P, side, EYE, MIRROR_AT, DOOR_GLASS, CONVEX[side > 0], (AXLES[1], 0.86), pod, foot, power=4.5)
    up = lambda x: float(SHEET(SHEET.trace(TOP, [(x, 0.0)], (1.0, 3.5)))[0][2])  # noqa: E731
    behind = Vector((3.78, 0.0, 1.19))
    car.interior_mirror(pieces.whole("Shell"), P, up, EYE, EYE.x - 0.58, behind, (0.105, 0.027), (0.012, 0.01, 0.01))


def add_ons(pieces, sheet):
    # The front lip: a thin splitter under the bumper, from arch to arch.
    line = [sheet([(0.0, float(v))])[0] for v in (0, 2, 3, 4, 6, 8)]
    rings = []
    for side in (-1, 1):
        for x, a, z in line if side > 0 else line[:0:-1]:
            out = np.array([-1.0, 0.0]) if a < 0.5 else np.array([-0.7, 0.7]) if x < 0.3 else np.array([-0.15, 1.0])
            ring = [(0.030, 0.0), (0.034, 0.016), (-0.05, 0.022), (-0.05, -0.006)]
            rings.append([P(x + out[0] * d, side * (a + out[1] * d), z - 0.012 + e) for d, e in ring])
    car.solid(pieces.whole("FrontLip"), rings, "Paint")
    # The wing: an aerofoil on two stands from the hatch under the glass.
    mesh = pieces.whole("RearWing")
    x0, zt, span, chord, lift = 3.96, 1.00, 0.70, 0.22, 0.20
    foil = [(chord, 0.020), (chord * 0.5, -0.006), (0.0, 0.0), (0.025, 0.022), (chord * 0.5, 0.027)]
    car.solid(mesh, [section(x0 - 0.05, a, zt + lift, foil) for a in (-span, -span / 2, 0, span / 2, span)], "Paint")
    for side in (-1, 1):
        stand = [(0.085, -0.050), (0.035, -0.045), (0.035, lift * 0.5), (0.03, lift + 0.01), (0.09, lift + 0.012), (0.080, lift * 0.5)]
        car.solid(mesh, [section(x0, side * 0.36 + d, zt, stand) for d in (-0.006, 0.006)], "Dark")
        end = [(chord + 0.03, -0.035), (-0.01, -0.03), (-0.01, 0.05), (chord + 0.03, 0.06)]
        car.solid(mesh, [section(x0 - 0.05, side * span + d, zt + lift, end) for d in (-0.004, 0.004)], "Paint")
    # The diffuser: a panel rising to the tail under the bumper, with dark strakes.
    mesh = pieces.whole("Diffuser")
    x0, x1, z0, z1 = AXLES[1] + ARCH_R[1] + 0.05, LENGTH - 0.075, 0.238, 0.284
    car.solid(mesh, [section(x0, a, z0, [(x1 - x0, z1 - z0 - 0.012), (0, -0.010), (0, 0), (x1 - x0, z1 - z0)]) for a in (-0.42, 0.42)], "Paint")
    for a in (-0.36, -0.12, 0.12, 0.36):
        strake = [(x1 - x0 - 0.01, z1 - z0 - 0.075), (0.05, -0.012), (x1 - x0 - 0.01, z1 - z0 - 0.006)]
        car.solid(mesh, [section(x0, a + d, z0, strake) for d in (-0.004, 0.004)], "Dark")


def roof_spoiler(pieces, back, drop):
    roof_edge(pieces.whole("RearSpoiler"), 0.500, back, drop, 0.036, [(0.570, 1.262), (0.592, 1.205)])


def build(grid=1.0):
    car.reset()
    pieces = car.Pieces()
    ours, plain = body(pieces, grid)
    details(pieces, plain)
    front_details(pieces, SHEET)
    # The towing eye's cover, on the right of the plain rear bumper.
    ring = car.Mesh()
    lid = ellipse(0.500, 0.500, 0.036, 0.036, 0, 8)
    surface.seam(SHEET, P, ring, SHEET.trace(REAR, [*lid, lid[0]], (3.6, 4.3)), 0.005, 0.0024)
    for face in ring.faces:
        pieces.whole("RearBumper").face([tuple(ring.verts[i]) for i in face], "Dark")
    lamp_carriers(pieces.mesh("Shell"))
    sport_details(pieces, ours.skin.sheet)
    mirrors(pieces)
    wide_body(pieces)
    add_ons(pieces, SHEET)
    pieces.objects()
    car.preview_wheels(WHEELBASE, TRACK, RADIUS, TIRE_WIDTH)


if __name__ == "__main__":
    args = car.args()
    build(args["grid"])
    if args["out"]:
        car.export(args["out"], smooth=SMOOTH, convex=CONVEX)
    if args["render"]:
        car.render(args["render"], add_ons=args["add-ons"], views=args["views"], smooth=SMOOTH)
