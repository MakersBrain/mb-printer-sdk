#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds one wasm32 module per candidate (and a baseline with no engine), then wasm-opt, and
# prints raw and gzip -9 sizes and build wall times.
#   release: opt-level "z", fat LTO, wasm-opt -Oz -> wasm/<name>.wasm
#   speed:   opt-level 3,   fat LTO, wasm-opt -O3 -> wasm/<name>-o3.wasm
# The crate is rlib + cdylib so the native tools can link it; cargo then drops -C lto for the
# library, so the wasm is built with `cargo rustc --crate-type cdylib`, which keeps LTO.
# S2_WASM_NAMES limits the builds (default: baseline rb parley parley-shy cosmic).
# Run inside: nix develop "path:$HOME/projects-caddy/nix-dev-shells/default"
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p wasm
flags="--enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals"
for profile in release speed; do
  for name in ${S2_WASM_NAMES:-baseline rb parley parley-shy cosmic}; do
    [ "$profile" = speed ] && [ "$name" = baseline ] && continue
    features=""
    [ "$name" != baseline ] && features="--features $name"
    rm -rf target/wasm32-unknown-unknown
    start=$(date +%s.%N)
    # shellcheck disable=SC2086
    cargo reapi -- rustc --profile "$profile" --target wasm32-unknown-unknown -p s2-textlayout --lib --crate-type cdylib $features >/dev/null 2>"build-$profile-$name.log"
    end=$(date +%s.%N)
    src="target/wasm32-unknown-unknown/$profile/s2_textlayout.wasm"
    if [ "$profile" = release ]; then out="wasm/$name.wasm"; opt=-Oz; else out="wasm/$name-o3.wasm"; opt=-O3; fi
    cp "$src" "${out%.wasm}.raw.wasm"
    # shellcheck disable=SC2086
    wasm-opt $opt $flags "$src" -o "$out"
    raw=$(stat -c %s "$src")
    size=$(stat -c %s "$out")
    gz=$(gzip -9 -c "$out" | wc -c)
    lto=$(grep -c -- '-C lto' "build-$profile-$name.log" || true)
    printf '%-7s %-9s build %6.1f s  raw %8d  wasm-opt %8d  gzip %7d  (load %s)\n' "$profile" "$name" "$(echo "$end - $start" | bc)" "$raw" "$size" "$gz" "$(cut -d' ' -f1-3 /proc/loadavg)"
  done
done
