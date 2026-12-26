#!/usr/bin/env bash
# Installs what the Linux program is built with into the bare Ubuntu image of the release (job
# `build` of release.yml, job `linux-release` of ci.yml). Runs as root in that container only.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update
# curl and the certificates are for rustup, jq reads the version, and binutils of build-essential
# has strip and objdump (check-glibc.sh).
apt-get install -y --no-install-recommends \
    build-essential ca-certificates curl jq libdbus-1-dev libgtk-3-dev pkg-config
