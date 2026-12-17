#!/usr/bin/env bash
# Usage: check-release-version.sh <tag> <package-version>
#
# Succeeds only when <tag>, minus its leading "v", equals <package-version>. The release
# workflow runs it so a pushed tag cannot differ from the version the binary reports:
# a beta tag needs X.Y.Z-beta.N in Cargo.toml, a stable tag needs X.Y.Z.
set -euo pipefail

if [[ $# -ne 2 || -z $2 ]]; then
    echo "usage: $0 <tag> <package-version>" >&2
    exit 2
fi
tag=$1
version=$2

if [[ $tag != "v$version" ]]; then
    echo "tag '$tag' does not match the workspace version '$version' in Cargo.toml" >&2
    exit 1
fi
