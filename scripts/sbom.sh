#!/usr/bin/env bash
# Usage: sbom.sh <output-folder>
#
# Writes one CycloneDX SBOM (JSON, specification 1.6) per program of a release, named after it:
# easy_harvest-<platform>.cdx.json. It lists the crates of Cargo.lock that the program can be built
# from on that platform, with version, checksum and license. The tool reads the lockfile and not
# the program, so a few of these crates may be optional ones that are not built in.
#
# Needs jq and cargo-cyclonedx (cargo install cargo-cyclonedx --version 0.5.10 --locked).
set -euo pipefail

if [[ $# -ne 1 ]]; then
    echo "usage: $0 <output-folder>" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."

# The tool has no --locked flag; this fails on a Cargo.lock that does not fit.
cargo metadata --locked --format-version 1 >/dev/null

# The tool writes this file beside the manifest and nowhere else.
written=easy_harvest_bin.cdx.json
trap 'rm -f "$written"' EXIT

# sbom <target> <name>
sbom() {
    # Quiet: it warns about each crate that writes its license in the old form "MIT/Apache-2.0".
    cargo cyclonedx --quiet --quiet --format json --spec-version 1.6 --describe binaries \
        --no-build-deps --target "$1"
    # A list without the parts everybody expects is a broken one.
    jq -e '[.components[].name] | index("iced") and index("reqwest") and length > 100' \
        "$written" >/dev/null
    mv "$written" "$out/$2.cdx.json"
    echo "sbom: $2.cdx.json, $(jq '.components | length' "$out/$2.cdx.json") crates"
}

sbom x86_64-unknown-linux-gnu easy_harvest-linux-x86_64
sbom x86_64-pc-windows-msvc easy_harvest-windows-x86_64
sbom aarch64-apple-darwin easy_harvest-macos-aarch64
