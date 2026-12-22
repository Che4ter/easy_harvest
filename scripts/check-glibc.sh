#!/usr/bin/env bash
# Usage: check-glibc.sh <binary> <max-version>
#
# Fails if a Linux binary needs a newer glibc than <max-version> (for example 2.35). Such a binary
# does not start on an older distribution, and the self-update would replace a working install with
# it. Exits 1 if the binary needs more, 2 on wrong use or if no glibc version can be read.
set -euo pipefail

if [[ $# -ne 2 || ! -f $1 || ! $2 =~ ^[0-9]+\.[0-9]+$ ]]; then
    echo "usage: $0 <binary> MAJOR.MINOR" >&2
    exit 2
fi

needed=$(objdump -T "$1" | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | cut -d_ -f2 | sort -uV | tail -n 1) || {
    echo "$1: no glibc version found" >&2
    exit 2
}
newest=$(printf '%s\n%s\n' "$needed" "$2" | sort -V | tail -n 1)
if [[ $newest != "$2" ]]; then
    echo "$1 needs glibc $needed, allowed is at most $2" >&2
    exit 1
fi
echo "$1 needs glibc $needed (at most $2)"
