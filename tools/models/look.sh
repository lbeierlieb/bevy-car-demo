#!/usr/bin/env bash
# Looks at car models (see the car-modelling skill): quick preview sheets, a reference laid
# over them, reflection stripes, before and after, and measurements. Reads the built
# `.model` file (what the game draws), not the script: `--build` runs build.sh first.
#   tools/models/look.sh sheet tessel --build            all standard views on one sheet
#   tools/models/look.sh sheet tessel --how stripes      dents, kinks and ripples
#   tools/models/look.sh sheet tessel --how grey --views side,front
#   tools/models/look.sh sheet tessel --fine             Cycles, for the last look
#   tools/models/look.sh overlay tessel refs.json        a reference over the straight views
#   tools/models/look.sh photos tessel photos.json       photographs beside the same views
#   tools/models/look.sh compare tessel@HEAD tessel      before and after (models or pictures)
#   tools/models/look.sh measure tessel                  triangles, seams, bends, outlines
#   tools/models/look.sh sheet target/look/new/tessel.model --build   a draft, built there
# A model is a car's name, a name at a git revision (`tessel@HEAD~2`) or a `.model` file.
# Pictures go to target/look/<car>/ unless `-o`. All options: look.sh <command> --help.
set -euo pipefail
repo=$(cd "$(dirname "$0")/../.." && pwd)
export PYTHONDONTWRITEBYTECODE=1 LOOK_FROM="$PWD"
build=
args=()
for a in "$@"; do if [[ $a == --build ]]; then build=1; else args+=("$a"); fi; done
if [[ -n $build ]]; then
    # (The last model named: in a comparison, the after. A `.model` file is built there.)
    out=()
    for a in "${args[@]:1}"; do
        if [[ $a == *.model ]]; then car=$(basename "$a" .model) car=${car%%-*} out=(--out "$(realpath -m "$a")"); elif [[ -f $repo/tools/models/$a.py ]]; then car=$a out=(); fi
    done
    if said=$(nice -n 19 bash "$repo/tools/models/build.sh" "${car:?--build needs a car name}" "${out[@]}" 2>&1); then
        grep -E '^(wrote|welded skin:)' <<<"$said"
    else
        grep -v ALSOFT <<<"$said" | tail -45 >&2
        exit 1
    fi
fi
exec nix shell nixpkgs#blender -c nice -n 19 blender -b --factory-startup --python-exit-code 1 \
    --python "$repo/tools/models/look.py" -- "${args[@]}" 2> >(grep -v -E 'ALSOFT|Warning: Git tree|^warning:' >&2) |
    grep -v -E '^(Blender |Fra:|Saved:|Time:| Time:|$)|^[0-9:. ]+ (render|cycles|blend) '
