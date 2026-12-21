#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Rebuild time after an edit to the backend crate (touch its lib.rs), dependencies already built:
# release wasm32 cdylib (LTO link every time) and dev native. 5 runs each, load noted.
set -euo pipefail
runs=${RUNS:-5}
for c in s4-krilla s4-pdf-writer; do
  dir=with-${c#s4-}
  wasm="rustc --release --target wasm32-unknown-unknown -p $c --lib --crate-type cdylib"
  dev="build -p $c --lib"
  for cfg in "release-wasm32:$wasm" "dev-native:$dev"; do
    name=${cfg%%:*}; args=${cfg#*:}
    # shellcheck disable=SC2086
    cargo reapi --backend local -- $args -q >/dev/null 2>&1
    for i in $(seq 1 "$runs"); do
      touch "$dir/src/lib.rs"
      load=$(cut -d' ' -f1-3 /proc/loadavg)
      s=$(date +%s%N)
      # shellcheck disable=SC2086
      cargo reapi --backend local -- $args -q >/dev/null 2>&1
      e=$(date +%s%N)
      ms=$(( (e - s) / 1000000 ))
      printf "%s %s edit-rebuild run%d %d.%03d s load(1/5/15m) %s\n" "$c" "$name" "$i" $((ms / 1000)) $((ms % 1000)) "$load"
    done
  done
done
