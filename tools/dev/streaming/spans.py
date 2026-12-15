"""Every system's share of the main app's longest frames in a Tracy trace (step 3b).

usage (in the dev shell): tracy-csvexport -u -s $'\\t' game.tracy | python3 -I spans.py [FROM_FRAME] [TOP]

Frames are the "main app" spans (one a frame; FROM_FRAME on, default 151). Every
`system{name=...}` span starting within a frame counts for it (on any thread: the
executor runs systems on its pool; a system's span nested in another, e.g. run_system_once,
counted once by the outer; the render sub-app's
left out: those whose commands are applied on its thread, the Render schedule's, and
those of the render world by name, `RENDER`).
Prints: each system's p99 a frame, worst a frame, total and
the frames it ran in, sorted by worst (the TOP, default 25), and for the TOP worst
frames their 6 longest systems. Rendering (lavapipe) is on the render thread, outside.
"""
import bisect
import sys

start_frame = int(sys.argv[1]) if len(sys.argv) > 1 else 151
top = int(sys.argv[2]) if len(sys.argv) > 2 else 25
frames, spans, commands, render_thread = [], [], [], None
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {c: i for i, c in enumerate(header)}
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    name = f[col["name"]]
    s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
    if name == "main app":
        frames.append((s, s + d))
    elif name == "schedule{name=Render}":
        render_thread = f[col["thread"]]
    elif name.startswith("system_commands{name="):
        commands.append((name[22:-2].removeprefix("car_sim::"), f[col["thread"]]))
    elif name.startswith("system{name="):
        spans.append((name[13:-2].removeprefix("car_sim::"), s, s + d, f[col["thread"]]))
frames.sort()
# The render sub-app's systems: their commands are applied on the render thread.
render = {name for name, th in commands if th == render_thread}
import re

# (Those without commands: by name. The render world's prepare, queue, batch and
# extract systems and the render graph.)
RENDER = re.compile(
    r"^bevy_render::(renderer|run_render|material_bind_groups|mesh::allocator|batching|"
    r"render_asset|erased_render_asset|view::window|texture|sync_world|diagnostic)"
    r"|^bevy_pbr::(render|prepass::prepare|cluster::gpu|light_probe|decal|atmosphere|"
    r"ssao|ssr|volumetric_fog|deferred|meshlet)"
    r"|^bevy_core_pipeline|^bevy_post_process|^bevy_anti_alias|::prepare_|::queue_|extract_"
)
render |= {name for name, *_ in spans if RENDER.search(name)}
frames = frames[start_frame - 1 :]
starts = [fr[0] for fr in frames]
n = len(frames)

spans.sort(key=lambda sp: (sp[1], -sp[2]))
per = {}
outer = {}
for name, s, e, th in spans:
    i = bisect.bisect_right(starts, s) - 1
    if i < 0 or s > frames[i][1]:
        continue
    if s < outer.get(th, -1) or name in render:
        continue
    outer[th] = e
    per.setdefault(name, [0.0] * n)[i] += (e - s) / 1e6


def p99(xs):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(0.99 * len(xs)))]


main_ms = [(e - s) / 1e6 for s, e in frames]
print(f"frames {start_frame}..{start_frame + n - 1} ({n}); main app worst {max(main_ms):.1f} ms, p99 {p99(main_ms):.1f}, mean {sum(main_ms) / n:.1f}")
print(f"{'system':<52} {'p99/frame':>9} {'worst':>8} {'total':>9} {'frames':>7}")
for name, xs in sorted(per.items(), key=lambda kv: -max(kv[1]))[:top]:
    print(f"{name[:52]:<52} {p99(xs):9.2f} {max(xs):8.2f} {sum(xs):9.1f} {sum(x > 0 for x in xs):7d}")
print(f"the {top} worst frames: main app ms, then its longest systems (ms)")
for i in sorted(range(n), key=lambda i: -main_ms[i])[:top]:
    worst = sorted(((xs[i], name) for name, xs in per.items() if xs[i] > 0), reverse=True)[:6]
    print(f"  frame {start_frame + i}: {main_ms[i]:.1f}: " + ", ".join(f"{name} {ms:.1f}" for ms, name in worst))
