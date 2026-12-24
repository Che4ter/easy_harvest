#!/usr/bin/env bash
# Pictures of all pages before and after a rebuild that must not change what is seen.
#
#   gallery.sh write <folder>            draws every page at 480 and 520 px with the places of its
#                                        parts (*.txt) and with the pointer on its buttons
#   gallery.sh compare <before> <after>  fails when a page is missing or any pixel or place differs;
#                                        with ImageMagick it writes <after>/different/<page>.png
#
# Compare only folders written on one computer: the fonts of the system fill in for missing signs.
set -euo pipefail

usage() {
    sed -n '4,7s/^# \{0,3\}//p' "$0" >&2
    exit 2
}

write() {
    mkdir -p "$1"
    [ -z "$(ls -A "$1")" ] || { echo "$1 is not empty" >&2; exit 2; }
    local target
    target=$(cd "$1" && pwd)
    cd "$(dirname "$0")/.."
    # Drawing without optimization takes ten times as long; the libraries are built for it once.
    EASY_HARVEST_GALLERY=$target cargo test --locked --config 'profile.dev.package."*".opt-level=2' \
        --lib gallery_ -- --ignored
    [ -n "$(ls -A "$target")" ] || { echo "no picture was written" >&2; exit 1; }
}

compare_folders() {
    local before=$1 after=$2 name n=0 status=0
    [ -n "$(ls "$before"/*.ppm 2>/dev/null)" ] || { echo "$before has no picture" >&2; exit 2; }
    rm -rf "$after/different"
    while IFS= read -r name; do
        n=$((n + 1))
        if [ ! -f "$before/$name" ] || [ ! -f "$after/$name" ]; then
            echo "only in one folder: $name"
            status=1
        elif ! cmp -s "$before/$name" "$after/$name"; then
            echo "different: $name"
            status=1
            case $name in
                *.txt) diff -U0 "$before/$name" "$after/$name" | tail -n +3 | head -n 6 || true ;;
                *) picture_of "$before/$name" "$after/$name" "$after/different" ;;
            esac
        fi
    done < <({ cd "$before" && ls; cd "$OLDPWD" && cd "$after" && ls; } | sort -u | grep -E '\.(ppm|txt)$')
    [ "$status" -ne 0 ] || echo "$n files, no difference"
    return "$status"
}

# picture_of <before> <after> <folder>: the two pictures with the different pixels in red.
picture_of() {
    command -v magick >/dev/null || return 0
    mkdir -p "$3"
    magick compare "$1" "$2" "$3/$(basename "$2" .ppm).png" 2>/dev/null || true
}

case "${1:-}/$#" in
    write/2) write "$2" ;;
    compare/3) compare_folders "$2" "$3" ;;
    *) usage ;;
esac
