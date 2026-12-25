"""The Harlow's shape, said by a few smooth curves (`harlow.py` lays its sheet onto it):

- the *wall*, one upright section carried along one line in plan (`PLAN`), from the nose's
  middle round the corner, along the side and round the tail to its middle: how far in from
  the plan it lies at each height (`SECTIONS`, blended along the line),
- the *top*, the bonnet, the shelf under the side glass and the haunches', the deck,
- the *cabin*, its leaning sides under one line from the windscreen's foot to the deck,

their corners rounded where they meet, their valleys filled where they part. Coordinates as in
`harlow.py`: x behind the nose, a across, z up; functions take arrays."""

import numpy as np

from curves import Curve, Line, Shape, fades, fall, into, join, meet, rounded, slope, smooth


# --- The wall ---------------------------------------------------------------------------------

# The body in plan, from the nose's middle to the tail's (x, a).
PLAN = Line([(0.0, 0.0), (0.004, 0.15), (0.014, 0.30), (0.034, 0.45), (0.062, 0.54), (0.105, 0.62), (0.165, 0.695), (0.248, 0.772), (0.345, 0.838), (0.44, 0.882), (0.54, 0.915), (0.66, 0.940), (0.80, 0.953), (0.97, 0.957), (1.20, 0.954), (1.52, 0.939), (1.93, 0.930), (2.34, 0.927), (2.75, 0.923), (2.95, 0.925), (3.12, 0.932), (3.26, 0.943), (3.42, 0.954), (3.62, 0.961), (3.80, 0.960), (3.97, 0.949), (4.14, 0.920), (4.315, 0.870), (4.465, 0.810), (4.574, 0.732), (4.656, 0.620), (4.724, 0.42), (4.762, 0.22), (4.78, 0.0)])


END = PLAN.end
on_plan, outside = PLAN.on, PLAN.outside


def at(x):
    """How far along the plan the side is at `x`."""
    p = PLAN.points
    half = (p[:, 1] > 0.5) & (p[:, 0] > 0.045) & (p[:, 0] < 4.70)
    return np.interp(x, p[half, 0], PLAN.along[half])


# Sections: how far in from the plan, by height; each at its place along it. (Wide stretches lean
# in a little upwards: an upright one mirrors the horizon somewhere, and every half degree of the
# mesh shows as a ragged edge between light and dark.)
NOSE = [(0.17, 0.070), (0.19, 0.045), (0.21, 0.012), (0.23, 0.002), (0.255, 0.003), (0.29, 0.004), (0.34, 0.002), (0.385, 0.000), (0.42, 0.002), (0.46, 0.005), (0.50, 0.009), (0.54, 0.014), (0.60, 0.020), (0.66, 0.024), (0.70, 0.025), (0.735, 0.026), (0.77, 0.026), (0.85, 0.030)]
CHEEK = [(0.17, 0.055), (0.20, 0.026), (0.225, 0.008), (0.265, 0.002), (0.32, 0.000), (0.38, 0.001), (0.45, 0.004), (0.50, 0.010), (0.56, 0.022), (0.62, 0.038), (0.70, 0.060), (0.76, 0.082), (0.82, 0.112), (0.90, 0.170)]
BROW = [(0.17, 0.050), (0.22, 0.024), (0.27, 0.005), (0.32, 0.000), (0.40, 0.002), (0.48, 0.005), (0.58, 0.011), (0.66, 0.020), (0.74, 0.040), (0.80, 0.070), (0.86, 0.110), (0.92, 0.165)]
FRONT_WHEEL = [(0.17, 0.050), (0.22, 0.028), (0.28, 0.008), (0.34, 0.000), (0.42, 0.001), (0.50, 0.003), (0.60, 0.006), (0.68, 0.010), (0.75, 0.018), (0.80, 0.030), (0.85, 0.050), (0.90, 0.085), (0.95, 0.135), (1.00, 0.200)]
WING = [(0.17, 0.051), (0.22, 0.029), (0.28, 0.010), (0.34, 0.003), (0.42, 0.003), (0.50, 0.005), (0.60, 0.008), (0.68, 0.0105), (0.75, 0.014), (0.80, 0.019), (0.85, 0.033), (0.90, 0.056), (0.95, 0.095), (1.00, 0.155)]
DOOR = [(0.17, 0.052), (0.22, 0.030), (0.30, 0.012), (0.40, 0.006), (0.50, 0.007), (0.60, 0.008), (0.70, 0.006), (0.76, 0.002), (0.80, 0.001), (0.84, 0.010), (0.88, 0.025), (0.92, 0.047), (0.95, 0.072), (1.00, 0.130)]
REAR_WHEEL = [(0.17, 0.050), (0.22, 0.033), (0.30, 0.009), (0.38, 0.000), (0.44, 0.000), (0.50, 0.002), (0.60, 0.005), (0.68, 0.010), (0.75, 0.019), (0.80, 0.033), (0.85, 0.055), (0.90, 0.087), (0.95, 0.127), (1.00, 0.175)]
QUARTER = [(0.17, 0.060), (0.22, 0.045), (0.30, 0.026), (0.38, 0.010), (0.44, 0.000), (0.50, 0.004), (0.60, 0.018), (0.68, 0.030), (0.75, 0.043), (0.80, 0.055), (0.85, 0.070), (0.90, 0.088), (0.95, 0.110), (1.00, 0.140)]
LAMP = [(0.17, 0.130), (0.22, 0.100), (0.30, 0.055), (0.36, 0.022), (0.41, 0.002), (0.45, 0.000), (0.52, 0.006), (0.60, 0.019), (0.668, 0.033), (0.70, 0.043), (0.75, 0.071), (0.80, 0.100), (0.86, 0.128), (0.92, 0.146), (0.96, 0.150), (1.00, 0.158)]
TAIL = [(0.17, 0.200), (0.21, 0.165), (0.30, 0.070), (0.36, 0.024), (0.41, 0.003), (0.45, 0.000), (0.52, 0.006), (0.60, 0.020), (0.668, 0.035), (0.70, 0.050), (0.75, 0.084), (0.80, 0.115), (0.86, 0.153), (0.92, 0.180), (0.96, 0.165), (1.00, 0.165)]
SECTIONS = [(0.0, NOSE), (0.46, NOSE), (float(at(0.20)), CHEEK), (float(at(0.50)), BROW), (float(at(0.94)), FRONT_WHEEL), (float(at(1.28)), WING), (float(at(1.62)), DOOR), (float(at(2.2)), DOOR), (float(at(2.85)), DOOR), (float(at(3.62)), REAR_WHEEL), (float(at(4.22)), QUARTER), (float(at(4.60)), LAMP), (END - 0.30, TAIL), (END, TAIL)]
_CURVES = [Curve(points, flat=False) for _, points in SECTIONS]
_BLEND = Curve([t for t, _ in SECTIONS], np.eye(len(SECTIONS)), flat=True)

# Along the side: the crease under the glass, stepped in below it, and the ledge over the sill,
# where the doors come out again.
CREASE = Curve([(0.50, 0.700), (0.75, 0.735), (1.00, 0.768), (1.25, 0.784), (1.60, 0.789), (2.00, 0.797), (2.60, 0.806), (3.00, 0.812), (3.30, 0.817), (3.80, 0.812), (4.30, 0.808)])
LEDGE = Curve([(1.35, 0.340), (1.70, 0.355), (2.10, 0.370), (2.60, 0.388), (3.00, 0.400), (3.25, 0.404)])


# The mouth, seen from ahead (across, height, its corners' radius), and how wide the lip round it
# is, folded inwards.
MOUTH = [(0, 0.731, 0), (0.25, 0.727, 0.5), (0.464, 0.706, 0.035), (0.580, 0.582, 0.030), (0.540, 0.525, 0.030), (0.30, 0.516, 0.5), (0, 0.513, 0)]
MOUTH_LIP = 0.016
# The scoop round a fog lamp (across, height; round corners): over it a brow, beside it the
# intake's frame, under it the blade, its upper face a shelf falling forward to a sharp edge.
SCOOP = [(0.532, 0.452, 0.020), (0.700, 0.470, 0.25), (0.838, 0.452, 0.045), (0.922, 0.270, 0.010), (0.700, 0.250, 0.4), (0.480, 0.247, 0.006), (0.538, 0.372, 0.030)]
# The black splitter's upper edge, and how far out it stands.
SPLITTER = (0.220, 0.020)
# The rear bumper's shelf (height): over it the bumper leans in all the way to the tail panel (an
# upright or hollow stretch shows every unevenness).
SHELF = 0.462


# The number plate's place in the bumper: hollow at its top, running out below.
PLATE = [(0, 0.638, 0), (0.275, 0.638, 0.020), (0.400, 0.482, 0.012), (0, 0.482, 0)]


def folds(t, x, a, z):
    """The drawn edges, as more inset: too sharp for the sheet's net, so they are laid on its
    points after (`Form.folded`), and lines of the mesh run along them."""
    out = np.zeros(len(x))
    side = (x > 0.9) & (x < 3.5)
    if side.any():
        u = CREASE(x[side]) - z[side]
        out[side] += fall(u, 0.017 * fades(x[side], (1.02, 1.70, 2.85, 3.36)), 0.017) * (1 - smooth((u - 0.03) / 0.23))
        u = z[side] - LEDGE(x[side])
        out[side] += fall(u, 0.031 * fades(x[side], (1.34, 1.90, 2.62, 3.22)), 0.034) * (1 - smooth((u - 0.07) / 0.32))
    nose = (x < 0.75) & (z < 0.80)
    if nose.any():
        b, h = a[nose], z[nose]
        whole = MOUTH + [(-b_, z_, r) for b_, z_, r in MOUTH[-2:0:-1]]
        out[nose] += 0.012 * np.clip(1 + into(whole, b, h) / MOUTH_LIP, 0, 1)
        u = into(FINE_SCOOP, b, h)
        out[nose] += fall(u, 0.036, 0.016)
        # (The blade: from the shelf's edge down it stands out.)
        out[nose] -= 0.010 * smooth((b - 0.44) / 0.05) * (1 - smooth((x[nose] - 0.36) / 0.20)) * np.where(u > 0, np.exp(-np.maximum(u, 0) / 0.012), 1 - smooth((-u - 0.012) / 0.03) * (h > 0.25)) * smooth((h - 0.195) / 0.02) * (h < 0.32)
    # (The black splitter under it all, further out.)
    out[nose] -= SPLITTER[1] * np.clip((SPLITTER[0] + 0.004 - z[nose]) / 0.010, 0, 1) * (1 - smooth((x[nose] - 0.36) / 0.16))
    tail = x > 4.1
    if tail.any():
        h = z[tail]
        u = h - SHELF
        out[tail] += fall(u, 0.015 * smooth((x[tail] - 4.08) / 0.44), 0.016) * (1 - smooth((u - 0.10) / 0.42))
        whole = PLATE[1:-1] + [(-b_, z_, r) for b_, z_, r in PLATE[-2:0:-1]]
        u = into(whole, a[tail], h)
        out[tail] += fall(u, 0.024, 0.006) * np.clip((h - PLATE[-1][1]) / 0.12, 0, 1)
    return out


FINE_SCOOP = rounded(SCOOP)


def inset(t, x, z):
    """How far in from the plan the wall is, `t` along it."""
    of = np.stack([curve(z) for curve in _CURVES], axis=-1)
    return (of * _BLEND(t)).sum(-1)


# --- The top ----------------------------------------------------------------------------------

# Along the middle: the bonnet, the shelf under the glass, the haunches and the deck.
TOP = Curve([(-0.03, 0.690), (0.0, 0.724), (0.025, 0.747), (0.05, 0.766), (0.10, 0.793), (0.20, 0.834), (0.30, 0.868), (0.40, 0.895), (0.50, 0.917), (0.60, 0.935), (0.70, 0.949), (0.80, 0.960), (1.00, 0.975), (1.20, 0.984), (1.40, 0.986), (1.50, 0.978), (1.62, 0.958), (1.80, 0.950), (2.20, 0.950), (2.70, 0.958), (3.00, 0.970), (3.30, 0.985), (3.60, 0.997), (3.90, 1.004), (4.10, 1.010), (4.25, 1.009), (4.40, 0.999), (4.50, 0.993), (4.58, 0.993), (4.63, 0.996), (4.70, 0.999)])
CROWN = Curve([(0.0, 0.050), (0.60, 0.060), (1.20, 0.062), (1.45, 0.050), (1.70, 0.012), (2.20, 0.010), (2.80, 0.018), (3.20, 0.050), (3.60, 0.070), (4.00, 0.082), (4.30, 0.085), (4.60, 0.070)])
# The bonnet's front edge in plan, over grille and lamps (across, how far back).
BROWS = Curve([(-0.30, 0.012), (-0.15, 0.003), (0.0, 0.0), (0.15, 0.003), (0.30, 0.012), (0.45, 0.044), (0.52, 0.088), (0.59, 0.160), (0.70, 0.285), (0.80, 0.415), (0.90, 0.560), (1.00, 0.72)])
# Its raised middle: where its edge runs (x, a), and how high it stands there.
RIDGE = Curve([(0.30, 0.270), (0.60, 0.305), (0.90, 0.345), (1.20, 0.382), (1.47, 0.412), (1.70, 0.43)])
RAISED = Curve([(0.20, 0.0), (0.38, 0.002), (0.60, 0.013), (0.90, 0.028), (1.20, 0.035), (1.47, 0.037), (1.56, 0.016), (1.64, 0.0), (1.90, 0.0)], flat=True)


def lead(x, a):
    """How far a place on the bonnet is behind its front edge (the whole car's nose, further back)."""
    return x - BROWS(np.abs(a)) * (1 - smooth((x - 0.25) / 1.0))


def top(x, a):
    return TOP(lead(x, a)) - CROWN(x) * a * a


def ridge(x, a):
    """How far the bonnet falls beside its raised middle, folded along `RIDGE`."""
    u = np.abs(a) - RIDGE(x)
    return fall(u, RAISED(x), 0.015) * (1 - 0.5 * smooth((u - 0.04) / 0.30)) * (x > 0.2) * (x < 1.95)


# --- The cabin --------------------------------------------------------------------------------

ROOF = Curve([(1.40, 0.900), (1.50, 0.955), (1.60, 1.008), (1.80, 1.110), (2.00, 1.208), (2.10, 1.254), (2.20, 1.294), (2.30, 1.327), (2.40, 1.351), (2.55, 1.372), (2.70, 1.379), (2.85, 1.375), (3.00, 1.362), (3.20, 1.329), (3.35, 1.295), (3.50, 1.255), (3.70, 1.196), (3.90, 1.134), (4.10, 1.071), (4.20, 1.040), (4.35, 0.995), (4.60, 0.92)])
BOW = Curve([(1.50, 0.300), (1.70, 0.290), (1.95, 0.170), (2.20, 0.055), (2.45, 0.0), (3.00, 0.0)], flat=True)  # (the windscreen in plan)
ARCH = Curve([(1.50, 0.0), (1.70, 0.012), (2.00, 0.055), (2.30, 0.085), (2.60, 0.095), (3.10, 0.090), (3.40, 0.085), (3.80, 0.095), (4.20, 0.11)], flat=True)
FOOT = Curve([(1.55, 0.795), (1.80, 0.806), (2.20, 0.810), (2.75, 0.806), (3.02, 0.783), (3.29, 0.744), (3.56, 0.692), (3.80, 0.655), (3.97, 0.634), (4.20, 0.612), (4.50, 0.59)])  # the sides at 0.965 up
LEAN = Curve([(1.55, 0.50), (2.00, 0.52), (2.80, 0.52), (3.20, 0.47), (3.56, 0.38), (4.00, 0.33), (4.50, 0.33)])


def roof(x, a):
    a = np.abs(a)
    return ROOF(x - BOW(x) * a * a) - ARCH(x) * a * a - 0.20 * smooth((x - 1.7) / 0.6) * a**4


def glass(x, z):
    """The cabin's half-width."""
    u = np.clip((z - 0.965) / 0.36, 0, 1)
    return FOOT(x) - LEAN(x) * np.maximum(z - 0.965, 0) - 0.3 * np.maximum(0.965 - z, 0) + 0.048 * u * (1 - u)


# --- All together -----------------------------------------------------------------------------


def brink(x, a, z):
    """0 along the deck's sharp rear edge, over it negative, down the face behind positive (m)."""
    off, t = outside(x, a)
    return off + inset(t, x, z) - (z - top(x, np.abs(a)))


class Form(Shape):
    """The distance outside the car (points (x, a, z))."""

    def __init__(self):
        self.edge = Curve([(0.0, 0.028), (0.35, 0.030), (0.50, 0.048), (float(at(0.10)), 0.058), (float(at(0.30)), 0.060), (float(at(0.60)), 0.085), (float(at(0.94)), 0.100), (float(at(1.60)), 0.060), (float(at(2.80)), 0.046), (float(at(3.60)), 0.042), (float(at(4.20)), 0.042), (float(at(4.46)), 0.034), (END - 0.70, 0.024), (END - 0.50, 0.018), (END, 0.016)], flat=True)

    def wall(self, p):
        x, a, z = p.T
        off, t = outside(x, a)
        e = 1e-3
        steep = (inset(t, x, z + e) - inset(t, x, z - e)) / (2 * e)
        return (off + inset(t, x, z)) / np.sqrt(1 + np.minimum(steep**2, 9)), t

    def body(self, p):
        x, a, z = p.T
        w, t = self.wall(p)
        return meet(w, (z - top(x, a)) / slope(top, x, np.abs(a)), self.edge(t))

    def cabin(self, p):
        x, a, z = p.T
        side = (np.abs(a) - glass(x, z)) / slope(glass, x, z)
        over = (z - roof(x, a)) / slope(roof, x, np.abs(a))
        up = meet(side, over, np.interp(x, (1.7, 2.1, 2.6, 3.3, 3.9), (0.035, 0.055, 0.070, 0.060, 0.050)))
        return np.maximum(up, np.maximum(1.35 - x, x - 4.44))  # (its ends are inside the body)

    def __call__(self, p):
        fill = np.interp(p[:, 0], (1.6, 1.9, 2.9, 3.3, 3.8, 4.2), (0.02, 0.025, 0.03, 0.040, 0.060, 0.12))
        return join(self.body(p), self.cabin(p), fill)

    def folded(self, points, normals):
        """The sheet's points with the drawn edges folded in, the deck's rear one sharp."""
        x, a, z = points.T
        off, t = outside(x, a)
        n = on_plan(t)[1]
        level = np.clip(2 * np.hypot(normals[:, 0], normals[:, 1]), 0, 1)
        out = points.copy()
        out[:, :2] -= n * (folds(t, x, np.abs(a), z) * level)[:, None]
        out[:, 2] -= ridge(x, a) * np.clip(2 * normals[:, 2], 0, 1)
        lid = (x > 4.35) & (z > 0.90) & (np.abs(a) < 0.76)
        if lid.any():
            wall, over = off[lid] + inset(t[lid], x[lid], z[lid]), z[lid] - top(x[lid], a[lid])
            some = (1 - smooth((np.abs(a[lid]) - 0.56) / 0.18)) * smooth((x[lid] - 4.38) / 0.1)
            # (Out to the face, up to the deck; within the rounding to both the more the nearer
            # its middle is, which goes into the very corner: else the sheet jumps over it.)
            part = np.clip(1 - np.abs(wall - over) / self.edge(t[lid]), 0, 1)
            out[lid, :2] -= n[lid] * (np.where(wall > over, 1, part) * wall * some)[:, None]
            out[lid, 2] -= np.where(wall > over, part, 1) * over * some
        out[np.abs(a) < 1e-9, 1] = 0.0  # (the middle stays the middle)
        return out

    def beside(self, x, z):
        """The wall's half-width at `x` along the side and `z`."""
        t = at(x)
        q, n = on_plan(t)
        return q[..., 1] - inset(np.atleast_1d(t), np.atleast_1d(x), np.atleast_1d(z)).reshape(np.shape(x))

    def round(self, t, z):
        """The wall's points `t` along the plan at the heights `z`."""
        q, n = on_plan(t)
        d = inset(t, q[:, 0], z)[:, None]
        p = q - n * d
        return np.stack([p[:, 0], p[:, 1], z], axis=1)
