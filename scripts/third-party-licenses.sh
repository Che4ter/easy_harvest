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
# the crates' packages here, or from licenses/ for a package that holds none. Fails when a crate has
# neither.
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

# from_project <name>: the file in licenses/ for a crate, by the first matching line.
from_project() {
    local pattern file
    while read -r pattern file _; do
        # shellcheck disable=SC2053 # the list holds shell patterns
        if [[ -n $pattern && $pattern != '#'* && $1 == $pattern ]]; then
            printf 'licenses/%s\n' "$file"
            return
        fi
    done <licenses/sources.txt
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
    while IFS= read -r file; do
        keep "$file" "$crate"
        if (($(wc -c <"$file") >= MIN_TEXT_BYTES)); then found=1; fi
    done < <(find "$(dirname "$manifest")" -maxdepth 1 -type f \
        -iregex '.*/\(licen[cs]e\|unlicen[cs]e\|copying\|copyright\|notice\)[^/]*' | sort)
    if ((found == 0)); then
        file=$(from_project "$name")
        if [[ -z $file ]]; then
            echo "third-party-licenses: $crate ($license) has no license text; add it to licenses/sources.txt" >&2
            missing=1
            continue
        fi
        keep "$file" "$crate"
    fi
done <"$work/list"
if ((missing != 0)); then exit 1; fi

while IFS= read -r entry; do
    jq -r .text <<<"$entry" >"$work/text"
    keep "$work/text" "$(jq -r .crate <<<"$entry")"
done <"$work/below"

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
    echo "4. Crates: the license texts"
    heading "1. Easy Harvest: GPL-3.0-or-later. Source: https://github.com/Che4ter/easy_harvest/tree/v$version"
    cat LICENSE
    heading "2. Fonts: Inter Regular and Inter Medium, SIL Open Font License 1.1"
    cat assets/fonts/LICENSE-Inter.txt
    heading "3. Crates: the list, with the license each one names"
    cat "$work/crates"
    heading "4. Crates: the license texts"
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
