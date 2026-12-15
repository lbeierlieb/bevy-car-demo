#!/usr/bin/env bash
# Builds a car model with Blender (headless): writes src/catalogue/models/<car>.model and,
# with --render DIR, review renders of it (--add-ons: with the parts a stock car hasn't;
# --smooth: smooth shaded with sharp edges, to judge the lines, where the game draws flat).
#   tools/models/build.sh vireo [--render DIR [--add-ons] [--smooth] [--views low34,under]]
set -euo pipefail
car=${1:?usage: build.sh <car> [--render DIR]}
shift
repo=$(cd "$(dirname "$0")/../.." && pwd)
export PYTHONDONTWRITEBYTECODE=1  # no __pycache__ next to the scripts
exec nix shell nixpkgs#blender -c blender -b --factory-startup --python-exit-code 1 \
    --python "$repo/tools/models/$car.py" -- --out "$repo/src/catalogue/models/$car.model" "$@"
