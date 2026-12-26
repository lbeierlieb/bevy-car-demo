"""Frames by the number of chunks taken in (some of their meshes, up to a frame's share) in them, and what new meshes cost.

usage (dev shell): tracy-csvexport -u -s $'\\t' game.tracy | python3 -I spawns.py [FROM] [TO]

Frames are the `main app` spans FROM..TO (default 1..end: the join's fill included). A
frame's chunks are the `chunk landing` spans starting within it (the last of a chunk's
frames also spawns it: `chunk spawned`). Main world:
`scenery::stream` (taking in the builder's arrays and spawning), the systems new meshes
make work (`MAIN`, by start within the frame). Render world (`UPLOAD`: the meshes'
upload into the GPU's buffers; under lavapipe a memcpy on the render thread): a span
counts for the last frame whose `main app` ended before it started (the frame it
extracted). Prints, by chunks taken in in a frame: the frames, and mean / worst ms of
the main app, `scenery::stream`, `MAIN` together and `UPLOAD` together; then the frames
with the most chunks taken in and the frames with the longest upload, each with its
figures.
"""
import bisect
import sys

a = sys.argv[1:]
lo_f = int(a[0]) if len(a) > 0 else 1
hi_f = int(a[1]) if len(a) > 1 else 10**9
MAIN = (
    "bevy_pbr::material::check_entities_needing_specialization",
    "bevy_camera::visibility::calculate_bounds",
    "bevy_mesh::components::mark_3d_meshes_as_changed_if_their_assets_changed",
)
UPLOAD = (
    "bevy_render::mesh::allocator::allocate_and_free_meshes",
    "bevy_render::render_asset::prepare_assets<bevy_render::mesh::RenderMesh>",
    "bevy_render::render_asset::extract_render_asset<bevy_render::mesh::RenderMesh>",
)
STREAM = "car_sim::scenery::stream"
CARS = "car_sim::visuals::add_car_meshes"
header = sys.stdin.readline().rstrip("\n").split("\t")
col = {c: i for i, c in enumerate(header)}
frames, spawned, main, upload, stream, cars = [], [], [], [], [], []
for line in sys.stdin:
    f = line.rstrip("\n").split("\t")
    name = f[col["name"]]
    s, d = int(f[col["ns_since_start"]]), int(f[col["exec_time_ns"]])
    if name == "main app":
        frames.append((s, s + d))
    elif name == "chunk landing":
        spawned.append(s)
    elif name.startswith("system{name="):
        sys_name = name[13:-2]
        if sys_name == STREAM:
            stream.append((s, d))
        elif sys_name == CARS:
            cars.append((s, d))
        elif sys_name.startswith(MAIN):
            main.append((s, d))
        elif sys_name.startswith(UPLOAD):
            upload.append((s, d))
frames.sort()
starts = [s for s, _ in frames]
ends = [e for _, e in frames]
n = len(frames)
count = [0] * n
by = {k: [0.0] * n for k in ("stream", "main", "upload", "cars")}


def within(s):
    i = bisect.bisect_right(starts, s) - 1
    return i if i >= 0 and s <= frames[i][1] else None


for s in spawned:
    i = within(s)
    if i is not None:
        count[i] += 1
for key, rows in (("stream", stream), ("main", main), ("cars", cars)):
    for s, d in rows:
        i = within(s)
        if i is not None:
            by[key][i] += d / 1e6
for s, d in upload:
    i = bisect.bisect_right(ends, s) - 1
    if i >= 0:
        by["upload"][i] += d / 1e6
idx = range(max(lo_f, 1) - 1, min(hi_f, n))
ms = [(e - s) / 1e6 for s, e in frames]
print(f"frames {idx.start + 1}..{idx.stop} ({len(idx)}), chunks taken in {sum(count[i] for i in idx)}")
p99 = sorted(ms[i] for i in idx)[int(len(idx) * 0.99)]
print(f"main app p99 {p99:.1f} ms")
print("chunks a frame  frames   main app mean/worst   stream mean/worst   "
      "new meshes' systems mean/worst   upload mean/worst   cars' meshes worst  over p99")
groups = {}
for i in idx:
    groups.setdefault(min(count[i], 4), []).append(i)
for k in sorted(groups):
    g = groups[k]

    def mw(v):
        return f"{sum(v[i] for i in g) / len(g):6.2f} /{max(v[i] for i in g):6.2f}"

    print(f"{k if k < 4 else '4+':>14} {len(g):7}   {mw(ms)}        {mw(by['stream'])}      "
          f"{mw(by['main'])}                {mw(by['upload'])}   {max(by['cars'][i] for i in g):6.2f}  {sum(ms[i] > p99 for i in g):8}")


def show(i):
    print(f"  frame {i + 1}: {count[i]} chunks, main app {ms[i]:.1f}, stream {by['stream'][i]:.2f}, "
          f"new meshes' systems {by['main'][i]:.2f}, upload {by['upload'][i]:.2f}, "
          f"cars' meshes {by['cars'][i]:.2f} ms")


print("the frames with the most chunks taken in:")
for i in sorted(idx, key=lambda i: (-count[i], -ms[i]))[:15]:
    show(i)
print("the frames with the longest upload:")
for i in sorted(idx, key=lambda i: -by["upload"][i])[:10]:
    show(i)
print("the frames with the longest new meshes' systems:")
for i in sorted(idx, key=lambda i: -by["main"][i])[:10]:
    show(i)
