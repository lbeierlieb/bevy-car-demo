"""Spans lying within the spans named PARENT (any thread), summed: ms per PARENT span.

usage (dev shell): tracy-csvexport -u -s $'\\t' game.tracy | python3 -I inside.py PARENT [TOP] [FROM_FRAME TO_FRAME]
"""
import bisect
import sys

parent = sys.argv[1]
top = int(sys.argv[2]) if len(sys.argv) > 2 else 40
lo_f = int(sys.argv[3]) if len(sys.argv) > 3 else 151
hi_f = int(sys.argv[4]) if len(sys.argv) > 4 else 10**9
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {c: i for i, c in enumerate(header)}
parents, rows, frames = [], [], []
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    name = f[col["name"]]
    s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
    if name == "main app":
        frames.append(s)
    if name == parent:
        parents.append((s, s + d))
    else:
        if name.startswith("system{name="):
            name = name[13:-2].removeprefix("car_sim::")
        rows.append((name, s, d))
frames.sort()
lo, hi = frames[lo_f - 1], frames[min(hi_f, len(frames)) - 1]
parents = sorted(p for p in parents if lo <= p[0] <= hi)
starts = [p[0] for p in parents]
tot = {}
for name, s, d in rows:
    i = bisect.bisect_right(starts, s) - 1
    if i >= 0 and s + d <= parents[i][1]:
        tot[name] = tot.get(name, 0) + d
n = len(parents)
print(f"{n} {parent} spans, mean {sum(e - s for s, e in parents) / n / 1e6:.3f} ms")
for name in sorted(tot, key=lambda k: -tot[k])[:top]:
    print(f"{tot[name] / n / 1e6:8.3f} {name[:100]}")
