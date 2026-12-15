"""Per-frame cost by span in a Tracy trace (the town-frames work).

usage (dev shell): tracy-csvexport -u -s $'\\t' game.tracy | python3 -I town.py [FROM] [TO] [TOP] [MATCH...]

Frames are the `main app` spans FROM..TO (default 151..end). For every span name (systems
`system{name=..}` shortened, custom spans as they are; every thread, nested ones counted
too, so nested names overlap their parents) its total over those frames, as ms a frame,
and its worst single span. Prints the main app's per-frame median / mean / p90 / p99,
then the TOP names by ms a frame, then any names containing a MATCH string.
"""
import bisect
import sys

a = sys.argv[1:]
start = int(a[0]) if len(a) > 0 else 151
end = int(a[1]) if len(a) > 1 else 10**9
top = int(a[2]) if len(a) > 2 else 40
match = a[3:]
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {c: i for i, c in enumerate(header)}
iname, istart, idur = col["name"], col["ns_since_start"], col["exec_time_ns"]
frames, rows = [], []
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    name = f[iname]
    s, d = int(f[istart]), int(f[idur])
    if name == "main app":
        frames.append((s, s + d))
        continue
    if name.startswith("system{name="):
        name = name[13:-2].removeprefix("car_sim::")
    rows.append((name, s, d))
frames.sort()
frames = frames[start - 1 : end]
n = len(frames)
starts = [fr[0] for fr in frames]
lo, hi = frames[0][0], frames[-1][1]
tot, worst, count = {}, {}, {}
for name, s, d in rows:
    if s < lo or s > hi:
        continue
    tot[name] = tot.get(name, 0) + d
    worst[name] = max(worst.get(name, 0), d)
    count[name] = count.get(name, 0) + 1
ms = sorted((e - s) / 1e6 for s, e in frames)
q = lambda p: ms[min(n - 1, int(p * n))]
print(f"frames {start}..{start + n - 1} ({n}): main app median {q(0.5):.1f} mean {sum(ms) / n:.1f} p90 {q(0.9):.1f} p99 {q(0.99):.1f} worst {ms[-1]:.1f} ms; wall {(hi - lo) / 1e9:.1f} s")
print(f"{'span':<70} {'ms/frame':>8} {'worst':>7} {'count':>7}")
for name in sorted(tot, key=lambda k: -tot[k])[:top]:
    print(f"{name[:70]:<70} {tot[name] / n / 1e6:8.3f} {worst[name] / 1e6:7.2f} {count[name]:7d}")
for m in match:
    for name in sorted(k for k in tot if m in k):
        print(f"* {name[:68]:<68} {tot[name] / n / 1e6:8.3f} {worst[name] / 1e6:7.2f} {count[name]:7d}")
