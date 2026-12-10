#!/usr/bin/env bash
# Checks that the notes (and the README) still match the code: every backticked span in
# them that looks like a code reference (a Rust identifier or path, `Foo::bar`, `FOO_BAR`, a file
# such as `foo.rs` or `src/x/y.rs`) must exist. Paths are looked up relative to the repo,
# to the note's folder, or (a bare file name) anywhere in the repo; identifiers (the last
# segment of `a::b::C`) must occur as a word in the code (tracked or new files, not
# Markdown, not the map data). Spans that look like code but aren't go into
# tools/dev/notes-lint.allow.
# usage: notes-lint.sh   (prints `note:line: `span` not found` per miss; exit 1 on any)
set -uo pipefail

# The checkout this script is in (a git worktree checks itself, not the main one).
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$REPO" || exit 1
ALLOW=tools/dev/notes-lint.allow

ls_files() { git ls-files --cached --others --exclude-standard "$@"; }

mapfile -t notes < <(ls_files -- CLAUDE.md README.md 'src/**/CLAUDE.md' 'tools/**/CLAUDE.md' \
    'src/**/NOTES-reference.md' '.claude/skills/**/*.md' docs/backlog.md | sort -u)

# Every word in the code; every file and folder in the repo with every tail of its path
# (`engine/store.rs`, `store.rs` for src/physics/engine/store.rs).
declare -A word=() file=() allow=()
while read -r w; do word[$w]=1; done < <(
    ls_files -z -- . ':!*.md' ':!map/' ':!assets/' ':!*.maps' ':!Cargo.lock' |
        xargs -0 grep -I -h -o -E '\w+' 2>/dev/null | sort -u
)
while read -r f; do
    while [[ -n $f ]]; do
        t=$f
        while :; do
            file[$t]=1
            [[ $t == */* ]] || break
            t=${t#*/}
        done
        [[ $f == */* ]] && f=${f%/*} || f=
    done
done < <(ls_files)
# The allowlist: one span per line, `# reason` after it.
while read -r a; do allow[$a]=1; done < <(sed -E 's/[[:space:]]+#.*$//; /^[[:space:]]*(#|$)/d' "$ALLOW")

ID='[A-Za-z_][A-Za-z0-9_]*'
# Paths: a slash between path characters, or a file name with a known extension.
PATH_RE='^[A-Za-z0-9_.-]*[A-Za-z0-9_-]/[A-Za-z0-9_./-]*$|^[A-Za-z0-9_-][A-Za-z0-9_.-]*\.(rs|sh|md|toml|nix|wesl|wgsl|html|js|lock|terrain|maps|ogg|wav|png|svg|yml|yaml|allow)$'
# Identifiers: `a::b::C`, optionally with `()`, `!` or `::*`.
ID_RE="^(${ID}::)*${ID}(\(\)|!|::\*)?\$"

misses=0
miss() {
    printf '%s:%s: `%s` not found\n' "$1" "$2" "$3"
    misses=$((misses + 1))
}

# note<TAB>line<TAB>span for every backticked span outside fenced code blocks.
while IFS=$'\t' read -r note line span; do
    [[ -n ${allow[$span]:-} ]] && continue
    if [[ $span =~ $PATH_RE ]]; then
        p=${span%/}
        p=${p#./}
        [[ $p == target/* || $p == target ]] && continue # build output
        [[ -n ${file[$p]:-} ]] || miss "$note" "$line" "$span"
    elif [[ $span =~ $ID_RE ]]; then
        id=${span%"()"}
        id=${id%!}
        id=${id%::\*}
        last=${id##*::}
        # A single lowercase word (`drive`, `fps`) is too often a key, command or
        # setting: only snake_case, CamelCase, SCREAMING_CASE or a capitalised word
        # count unless it's part of a path (`car::drive`).
        [[ $id == "$last" && $last =~ ^[a-z][a-z0-9]*$ ]] && continue
        [[ -n ${word[$last]:-} ]] || miss "$note" "$line" "$span"
    fi
done < <(awk '
    FNR == 1 { fence = 0 }
    /^[[:space:]]*```/ { fence = !fence; next }
    fence { next }
    {
        s = $0
        while (match(s, /`[^`]+`/)) {
            printf "%s\t%d\t%s\n", FILENAME, FNR, substr(s, RSTART + 1, RLENGTH - 2)
            s = substr(s, RSTART + RLENGTH)
        }
    }' "${notes[@]}")

if [ "$misses" -gt 0 ]; then
    echo "$misses note reference(s) not found in the code: fix the note (the code is right)," \
        "or add the span to $ALLOW with a # reason if it isn't code." >&2
    exit 1
fi
