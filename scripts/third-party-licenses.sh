#!/usr/bin/env bash
# Usage: third-party-licenses.sh <output-folder>
#
# Writes the license files of a release:
# - THIRD-PARTY-LICENSES.txt: the license of Easy Harvest, of its fonts and of every crate that is
#   built into one of the release's programs (about.toml), each with its text;
# - RUST-LIBRARY-LICENSES.html: the notices of the Rust standard library, as the toolchain ships them.
#
# cargo-about names the crates and fails for a license that about.toml does not accept. It puts a
# standard text without a copyright line where it recognizes no license file, so the texts come from
# the crates' packages here (license files at any depth, and the notices inside Wayland protocol
# files), or from licenses/ for a package that holds none. Fails when a crate has neither, and when
# a crate holds files under a copyleft license that licenses/copyleft-files.txt does not explain.
#
# Needs jq and cargo-about (cargo install cargo-about --version 0.9.3 --locked --features cli).
set -euo pipefail
export LC_ALL=C

if [[ $# -ne 1 ]]; then
    echo "usage: $0 <output-folder>" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."

# A shorter file only points to another one ("MIT OR Apache-2.0").
MIN_TEXT_BYTES=500

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/texts"

library=$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html
if [[ ! -s $library ]]; then
    echo "third-party-licenses: the toolchain has no $library" >&2
    exit 1
fi

version=$(cargo metadata --no-deps --locked --format-version 1 \
    | jq -er '.packages[] | select(.name == "easy_harvest") | .version')
cargo fetch --locked --quiet
cargo about generate --config about.toml --frozen --fail --format json --output-file "$work/about.json"

# keep <file> <crate>: files the text under its hash, so that equal texts are printed once.
keep() {
    local text hash
    text=$(sed -e 's/\r$//' -e 's/[[:space:]]*$//' "$1")
    hash=$(sha256sum <<<"$text" | cut -d' ' -f1)
    printf '%s\n' "$text" >"$work/texts/$hash"
    printf '%s\n' "$2" >>"$work/texts/$hash.crates"
}

# entry <list> <name>: the rest of the first line in licenses/<list> whose pattern fits the crate.
entry() {
    local pattern rest
    while read -r pattern rest; do
        # shellcheck disable=SC2053 # the list holds shell patterns
        if [[ -n $pattern && $pattern != '#'* && $2 == $pattern ]]; then
            printf '%s\n' "$rest"
            return
        fi
    done <"licenses/$1"
}

# is_text <file>: long enough to be a license.
is_text() { (($(wc -c <"$1") >= MIN_TEXT_BYTES)); }

# below <folder> <find tests…>: files at any depth, without those of tests, which no program holds.
below() {
    local folder=$1
    shift
    find "$folder" -mindepth 1 -type d \( -name tests -o -name test \) -prune -o -type f "$@" -print | sort
}

# Files, not pipes into the loops: a failing jq has to end the script.
jq -r '.crates | sort_by(.package.name, .package.version)[].package
    | [.name, .version, .license // "license file", .manifest_path] | @tsv' "$work/about.json" >"$work/list"
# Texts cargo-about recognized below a package's top folder, such as code taken over from others.
jq -c '.licenses[] | select(.source_path != null) | . as $found | .used_by[].crate
    | (.manifest_path | rtrimstr("Cargo.toml")) as $folder
    | select($found.source_path | ltrimstr($folder) | contains("/"))
    | {crate: "\(.name) \(.version)", text: $found.text}' "$work/about.json" >"$work/below"
if [[ ! -s $work/list ]]; then
    echo "third-party-licenses: cargo-about named no crate" >&2
    exit 1
fi

missing=0
while IFS=$'\t' read -r name crate_version license manifest; do
    crate="$name $crate_version"
    printf '%s (%s)\n' "$crate" "$license" >>"$work/crates"
    found=0
    folder=$(dirname "$manifest")
    # LICENSE-MIT, COPYING.LIB, Inter-LICENSE, THIRD_PARTY_NOTICES.md and all of a folder LICENSES.
    below "$folder" ! -name '*.rs' \( -ipath '*/licenses/*' \
        -o -iregex '.*/\([^/]*[-_]\)?\(licen[cs]e\|unlicen[cs]e\|copying\|copyright\|notice\|patents\|thirdpartynotice\)[^/]*' \) \
        >"$work/files"
    while IFS= read -r file; do
        keep "$file" "$crate"
        # A text further down is about a part; the crate's own lies at the top.
        if [[ $(dirname "$file") == "$folder" ]] && is_text "$file"; then found=1; fi
    done <"$work/files"
    if ((found == 0)); then
        read -r file _ < <(entry sources.txt "$name") || file=
        if [[ -z $file || ! -s licenses/$file ]] || ! is_text "licenses/$file"; then
            echo "third-party-licenses: $crate ($license) has no license text; add it to licenses/sources.txt" >&2
            missing=1
            continue
        fi
        keep "licenses/$file" "$crate"
    fi

    # The code made from a protocol file has the license in the file, which need not be the crate's.
    below "$folder" -name '*.xml' >"$work/files"
    while IFS= read -r file; do
        sed -n '/<copyright>/,/<\/copyright>/p' "$file" >"$work/notice"
        if [[ -s $work/notice ]]; then keep "$work/notice" "$crate"; fi
    done <"$work/files"

    source="https://crates.io/crates/$name/$crate_version"
    if [[ $license == *MPL* ]]; then
        printf '%s: %s, unchanged. Source: %s\n\n' "$crate" "$license" "$source" >>"$work/copyleft"
    fi
    grep -rlE 'SPDX-License-Identifier: *(A?GPL|LGPL|MPL)' "$folder" >"$work/files" || true
    if [[ -s $work/files ]]; then
        used=$(entry copyleft-files.txt "$name")
        if [[ -z $used ]]; then
            echo "third-party-licenses: $crate holds files under a copyleft license; explain them in licenses/copyleft-files.txt:" >&2
            cat "$work/files" >&2
            missing=1
            continue
        fi
        {
            printf '%s: the crate is under %s, but these files in it name another license. They are unchanged.\n%s\nSource: %s\n' \
                "$crate" "$license" "$used" "$source"
            sort "$work/files" | while IFS= read -r file; do
                printf '  %s: %s\n' "${file#"$folder"/}" "$(grep -ohE 'SPDX-License-Identifier: *[^ ]+' "$file" | head -n 1 | sed 's/.*: *//')"
            done
            echo
        } >>"$work/copyleft"
    fi
done <"$work/list"
if ((missing != 0)); then exit 1; fi

while IFS= read -r entry; do
    jq -r .text <<<"$entry" >"$work/text"
    keep "$work/text" "$(jq -r .crate <<<"$entry")"
done <"$work/below"

# The notice alone is not enough: these licenses ask for their text too. Its title is a line of its
# own; other licenses only mention it.
while IFS='|' read -r name title; do
    if grep -qE "(^|[^A-Z])$name-" "$work/copyleft" && ! grep -qE "^[[:space:]]*$title([ ,]|\$)" "$work"/texts/*; then
        echo "third-party-licenses: a part is under the $name, but its text was not found" >&2
        exit 1
    fi
done <<'TITLES'
GPL|GNU GENERAL PUBLIC LICENSE
LGPL|GNU LESSER GENERAL PUBLIC LICENSE
AGPL|GNU AFFERO GENERAL PUBLIC LICENSE
MPL|Mozilla Public License
TITLES

line=$(printf '=%.0s' {1..80})
heading() { printf '\n%s\n%s\n%s\n\n' "$line" "$1" "$line"; }
{
    echo "Licenses of Easy Harvest $version and of everything built into it"
    echo
    echo "One file for the programs for Linux, Windows and macOS; some crates are in one of them only."
    echo "The notices of the Rust standard library are in RUST-LIBRARY-LICENSES.html."
    echo
    echo "1. Easy Harvest"
    echo "2. Fonts"
    echo "3. Crates: the list"
    echo "4. Source code of the crates"
    echo "5. Crates: the license texts"
    heading "1. Easy Harvest: GPL-3.0-or-later. Source: https://github.com/Che4ter/easy_harvest/tree/v$version"
    cat LICENSE
    heading "2. Fonts: Inter Regular and Inter Medium, SIL Open Font License 1.1"
    cat assets/fonts/LICENSE-Inter.txt
    heading "3. Crates: the list, with the license each one names"
    cat "$work/crates"
    heading "4. Source code of the crates"
    echo "Every crate is used unchanged. The source code of each one is at"
    echo "https://crates.io/crates/<name>/<version>, with the name and version of the list above;"
    echo "https://static.crates.io/crates/<name>/<name>-<version>.crate is the package itself."
    echo
    echo "Crates and files under a license that asks for this notice:"
    echo
    cat "$work/copyleft"
    heading "5. Crates: the license texts"
    for text in "$work"/texts/*.crates; do
        # By the first crate that uses the text.
        printf '%s\t%s\n' "$(sort -u "$text" | head -n 1)" "$text"
    done | sort | cut -f2 | while IFS= read -r users; do
        printf '%s\nUsed by: %s\n\n' "$line" "$(sort -u "$users" | paste -sd, | sed 's/,/, /g')"
        cat "${users%.crates}"
        echo
    done
} >"$out/THIRD-PARTY-LICENSES.txt"
cp "$library" "$out/RUST-LIBRARY-LICENSES.html"
echo "third-party-licenses: $(wc -l <"$work/crates") crates, $(find "$work/texts" -name '*.crates' | wc -l) different texts"
