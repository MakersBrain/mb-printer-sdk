#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Clean compile times, 5 runs each, with no compile cache (cargo-reapi's local backend).
# Run from spikes/s4 inside the default dev shell. Prints the machine load before each run.
set -euo pipefail
runs=${RUNS:-5}
for c in s4-krilla s4-pdf-writer s4-baseline; do
  for cfg in "dev-native:build -p $c --lib" "release-wasm32:rustc --release --target wasm32-unknown-unknown -p $c --lib --crate-type cdylib"; do
    [ -n "${ONLY_WASM:-}" ] && [ "${cfg%%:*}" = dev-native ] && continue
    name=${cfg%%:*}; args=${cfg#*:}
    for i in $(seq 1 "$runs"); do
      cargo clean -q
      load=$(cut -d' ' -f1-3 /proc/loadavg)
      s=$(date +%s%N)
      # shellcheck disable=SC2086
      cargo reapi --backend local -- $args -q >/dev/null 2>&1
      e=$(date +%s%N)
      ms=$(( (e - s) / 1000000 ))
      printf "%s %s run%d %d.%03d s load(1/5/15m) %s\n" "$c" "$name" "$i" $((ms / 1000)) $((ms % 1000)) "$load"
    done
  done
done
