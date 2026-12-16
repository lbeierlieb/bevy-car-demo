"""The longest spans starting within frame N (1-based main app span), any thread.
usage: tracy-csvexport -u -s $'\\t' game.tracy | python3 -I inframe.py N"""
import sys
n = int(sys.argv[1])
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {h: i for i, h in enumerate(header)}
rows = []
frames = []
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
    if f[col["name"]] == "main app":
        frames.append((s, s + d))
    rows.append((s, d, f[col["name"]], f[col["thread"]]))
frames.sort()
lo, hi = frames[n - 1]
inside = [r for r in rows if lo <= r[0] <= hi]
inside.sort(key=lambda r: -r[1])
for s, d, name, t in inside[:40]:
    print(f"{d/1e6:8.2f} ms  +{(s-lo)/1e6:6.1f}  thread {t}  {name}")
