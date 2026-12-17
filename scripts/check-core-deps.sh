#!/usr/bin/env bash
# The dependency boundary of easy_harvest_core (RSDESIGN-03, RSDESIGN-05, ADR-0006), on the host
# and on the Windows target (target-specific dependencies differ per target):
# - its normal dependency tree holds no runtime, I/O, GUI or OS crate, and its direct normal
#   dependencies are exactly serde and jiff;
# - its dev dependency tree (`-e dev`, with the normal dependencies of each dev dependency) holds
#   no tempfile: core tests use in-memory data only, file-system tests belong to the store.
set -euo pipefail
cd "$(dirname "$0")/.."

CORE=easy_harvest_core
FORBIDDEN=(tokio reqwest iced keyring dirs gtk tray-icon windows-sys winreg)
DIRECT=(jiff serde)
TARGETS=("" x86_64-pc-windows-gnu)

# names <cargo tree args…>: the package names of the tree, sorted and unique.
names() {
    cargo tree --locked -p "$CORE" --prefix none --format '{p}' "$@" \
        | sed -E 's/ .*//' | LC_ALL=C sort -u
}

fail=0
for target in "${TARGETS[@]}"; do
    args=() label=host
    if [[ -n $target ]]; then args=(--target "$target"); label=$target; fi

    normal=$(names -e normal "${args[@]}")
    for crate in "${FORBIDDEN[@]}"; do
        if grep -Fxq "$crate" <<<"$normal"; then
            echo "check-core-deps ($label): $CORE depends on $crate (RSDESIGN-03)" >&2
            fail=1
        fi
    done

    direct=$(names -e normal --depth 1 "${args[@]}" | grep -Fxv "$CORE" || true)
    expected=$(printf '%s\n' "${DIRECT[@]}" | LC_ALL=C sort)
    if [[ $direct != "$expected" ]]; then
        echo "check-core-deps ($label): direct normal dependencies of $CORE are [${direct//$'\n'/ }]," \
            "expected [${expected//$'\n'/ }] (ADR-0006)" >&2
        fail=1
    fi

    dev=$(names -e normal,dev "${args[@]}")
    if grep -Fxq tempfile <<<"$dev"; then
        echo "check-core-deps ($label): $CORE has tempfile among its dev dependencies (RSDESIGN-05)" >&2
        fail=1
    fi
done
(( fail == 0 )) || exit 1
echo "check-core-deps: $CORE depends on ${DIRECT[*]} only, without tempfile, on host and ${TARGETS[1]}"
