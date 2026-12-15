"""The main thread's streaming work per frame in a Tracy trace of the game (smooth-streaming plan).

usage (in the dev shell): tracy-csvexport -u -s $'\\t' game.tracy | python3 -I frames.py [FROM_FRAME]

Frames are the "main app" spans (the main world's schedule, one a frame; the render
sub-app runs on its own thread, so lavapipe isn't in them). The main thread is the one
"main app" runs on. A frame's streaming work is the sum of the STREAMING systems' spans
that start within it, on whichever thread the schedule ran them, outermost only
(`parked::park` run inside `stream_map` counts once). Custom spans count in the table
only where they lie inside such a system span (on the frame); "map: …" spans elsewhere
are the native background change (off the frame), listed apart. Frames before FROM_FRAME (default 151: the shot's join and
DRIVE's route search at frame 150) are left out. Prints: the worst frames (main app, and
main app less `shot::drive`, the shot's own corrections), the 99th percentile and the
worst of the streaming work a frame, and each system's and custom span's p99 / worst /
total over those frames.
"""
import sys

STREAMING = [
    "car_sim::net::map_stream::stream_map",  # fetching, put_changed (old map dropped, parked put back)
    "car_sim::scenery::reload",  # the scenery's parts again after a revision
    "car_sim::scenery::stream",  # chunk builds asked for, chunks spawned
    "car_sim::terrain::edge::draw_barricades",
    "car_sim::traffic::parked::park",
    "car_sim::traffic::parked::show_parked",
    "car_sim::crops::stream_tufts",
    "car_sim::shops::place",
    "car_sim::events::place",
    "car_sim::events::objects::objects",
    "car_sim::things::tall::respawn",
    "car_sim::things::wires::respawn",
    "car_sim::rail::keep_railway",
    "car_sim::lanterns::light_nearest",
    "car_sim::audio::ambience::cue",
]
SYSTEMS = {f'system{{name="{s}"}}': s.removeprefix("car_sim::") for s in STREAMING}
CUSTOM = ("map: ", "scenery's parts again", "chunk spawned")
DRIVE = 'system{name="car_sim::shot::drive"}'

start_frame = int(sys.argv[1]) if len(sys.argv) > 1 else 151
frames = []  # (start, end, thread)
spans = []  # (name, start, end, thread)
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {c: i for i, c in enumerate(header)}
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    name = f[col["name"]]
    if name == "main app":
        s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
        frames.append((s, s + d, f[col["thread"]]))
    elif name in SYSTEMS or name == DRIVE or name.startswith(CUSTOM):
        s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
        spans.append((name, s, s + d, f[col["thread"]]))
frames.sort()
main = frames[0][2]
spans.sort(key=lambda sp: (sp[1], -sp[2]))
frames = frames[start_frame - 1 :]
lo = frames[0][0]
spans = [sp for sp in spans if sp[1] >= lo]

import bisect

starts = [fr[0] for fr in frames]
n = len(frames)
work = [0.0] * n
drive = [0.0] * n
per = {}  # label -> per-frame list
outer_end = {}  # thread -> end of the last counted system span there (nesting)
off = {}  # custom spans off the frame's systems: label -> (count, total ms, worst ms)
for name, s, e, th in spans:
    i = bisect.bisect_right(starts, s) - 1
    if i < 0 or s > frames[i][1]:
        continue
    ms = (e - s) / 1e6
    if name == DRIVE:
        drive[i] += ms
        continue
    label = SYSTEMS.get(name, name)
    inside = s < outer_end.get(th, -1)
    if name not in SYSTEMS and not inside:
        c, t, wst = off.get(label, (0, 0.0, 0.0))
        off[label] = (c + 1, t + ms, max(wst, ms))
        continue
    per.setdefault(label, [0.0] * n)[i] += ms
    if name in SYSTEMS and not inside:
        outer_end[th] = e
        work[i] += ms


def p99(xs):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(0.99 * len(xs)))]


main_ms = [(fr[1] - fr[0]) / 1e6 for fr in frames]
less = [m - d for m, d in zip(main_ms, drive)]
w = max(range(n), key=lambda i: main_ms[i])
wl = max(range(n), key=lambda i: less[i])
ws = max(range(n), key=lambda i: work[i])
print(f"frames {start_frame}..{start_frame + n - 1} ({n}), main thread {main}")
print(f"main app: worst {main_ms[w]:.1f} ms (frame {start_frame + w}, streaming {work[w]:.1f}, shot::drive {drive[w]:.1f}), p99 {p99(main_ms):.1f}, mean {sum(main_ms) / n:.1f}")
print(f"main app less shot::drive: worst {less[wl]:.1f} ms (frame {start_frame + wl}, streaming {work[wl]:.1f}), p99 {p99(less):.1f}")
print(f"streaming work a frame: p99 {p99(work):.2f} ms, worst {work[ws]:.1f} ms (frame {start_frame + ws}), mean {sum(work) / n:.3f}, frames over 2 ms {sum(x > 2 for x in work)}, over 8 ms {sum(x > 8 for x in work)}")
print(f"{'span (main thread)':<44} {'p99/frame':>9} {'worst':>8} {'total':>9} {'frames>0':>8}")
for label, xs in sorted(per.items(), key=lambda kv: -max(kv[1])):
    print(f"{label[:44]:<44} {p99(xs):9.2f} {max(xs):8.2f} {sum(xs):9.1f} {sum(x > 0 for x in xs):8d}")
print("off the frame (custom spans outside those systems: the native background change):")
for label, (c, t, wst) in sorted(off.items(), key=lambda kv: -kv[1][2]):
    print(f"  {label[:42]:<42} count {c:5d} worst {wst:7.2f} ms total {t:8.1f} ms")
print("the 5 worst frames (main app ms, streaming ms, shot::drive ms):")
for i in sorted(range(n), key=lambda i: -main_ms[i])[:5]:
    print(f"  frame {start_frame + i}: {main_ms[i]:.1f}, {work[i]:.1f}, {drive[i]:.1f}")
