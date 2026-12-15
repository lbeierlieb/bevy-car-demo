"""Per-bucket (of BUCKET frames) mean ms a frame of the main app and of spans matching NAMES.

usage (dev shell): tracy-csvexport -u -s $'\\t' game.tracy | python3 -I buckets.py BUCKET NAME...
A name matches a span whose (shortened) name equals it, else contains it (summed).
"""
import bisect
import sys

bucket = int(sys.argv[1])
names = sys.argv[2:]
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {c: i for i, c in enumerate(header)}
frames, rows = [], []
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    name = f[col["name"]]
    s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
    if name == "main app":
        frames.append((s, d))
        continue
    if name.startswith("system{name="):
        name = name[13:-2].removeprefix("car_sim::")
    for k, n in enumerate(names):
        if name == n or (n.startswith("~") and n[1:] in name):
            rows.append((s, d, k))
            break
frames.sort()
starts = [s for s, _ in frames]
sums = [[0.0] * len(names) for _ in frames]
for s, d, k in rows:
    i = bisect.bisect_right(starts, s) - 1
    if i >= 0:
        sums[i][k] += d / 1e6
print("frames      main " + " ".join(f"{n[-14:]:>14}" for n in names))
for b in range(0, len(frames), bucket):
    fr = frames[b : b + bucket]
    m = sum(d for _, d in fr) / len(fr) / 1e6
    cols = [sum(sums[i][k] for i in range(b, b + len(fr))) / len(fr) for k in range(len(names))]
    print(f"{b + 1:5}-{b + len(fr):5} {m:5.1f} " + " ".join(f"{c:14.3f}" for c in cols))
